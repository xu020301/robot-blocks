//! 内核后端：积木编译为字节码，经串口发给板端
//! Rust 内核固件（kernel/esp32s3，esp-idf-hal）解释执行。
//! 电脑端零工具链：固件第一次烧进板子后，下载程序只是
//! 传几 KB 字节码，完全离线。
//!
//! 协议帧：magic "RBK1" + u32 小端 payload 长度 +
//! payload + u16 CRC16-CCITT(payload)。payload =
//! u16 变量槽数 + 字节码。板端回行：RBK READY /
//! RBK OK / RBK OUT <输出> / RBK ERR <错误> / RBK DONE。
//! 操作码与 kernel/esp32s3/src/vm.rs 保持一致，改一处改两处。

use crate::*;
use std::io::Read;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub(crate) mod op {
    pub const HALT: u8 = 0;
    pub const PUSH: u8 = 1; // f64 小端
    pub const LOAD: u8 = 2; // u16 槽
    pub const STORE: u8 = 3;
    pub const ADD: u8 = 4;
    pub const SUB: u8 = 5;
    pub const MUL: u8 = 6;
    pub const DIV: u8 = 7;
    pub const MOD: u8 = 8;
    pub const POW: u8 = 9;
    pub const NEG: u8 = 10;
    pub const EQ: u8 = 11;
    pub const NE: u8 = 12;
    pub const LT: u8 = 13;
    pub const LE: u8 = 14;
    pub const GT: u8 = 15;
    pub const GE: u8 = 16;
    pub const AND: u8 = 17;
    pub const OR: u8 = 18;
    pub const NOT: u8 = 19;
    pub const JMP: u8 = 20; // u32 目标
    pub const JZ: u8 = 21;
    pub const POP: u8 = 22;
    pub const OUT: u8 = 23;
    pub const DELAY_MS: u8 = 24;
    pub const GPIO_MODE: u8 = 25; // 栈: pin, mode(0输入1输出2上拉3下拉)
    pub const DIGITAL_WRITE: u8 = 26; // 栈: pin, level
    pub const DIGITAL_READ: u8 = 27; // 栈: pin -> level
    pub const ANALOG_READ: u8 = 28;
    pub const PWM_WRITE: u8 = 29; // 栈: pin, duty0-255
    pub const LED_COLOR: u8 = 30; // imm: pin,r,g,b
    pub const LED_BRIGHTNESS: u8 = 31; // 栈: pin, value
    pub const LED_ON: u8 = 32; // imm: pin
    pub const LED_OFF: u8 = 33;
    pub const MILLIS: u8 = 34;
    pub const RANDOM: u8 = 35; // 栈: lo, hi -> 值
    pub const DUP: u8 = 36;
    pub const ABS: u8 = 37;
    pub const FLOOR: u8 = 38;
    pub const ROUND: u8 = 39;
}

struct Compiler {
    code: Vec<u8>,
    vars: Vec<String>,
    errors: Vec<String>,
    loops: Vec<(Vec<usize>, Vec<usize>)>, // break/continue 跳转回填位
}

impl Compiler {
    fn slot(&mut self, name: &str) -> u16 {
        if let Some(i) = self.vars.iter().position(|v| v == name) {
            return i as u16;
        }
        self.vars.push(name.to_string());
        (self.vars.len() - 1) as u16
    }
    fn emit(&mut self, b: u8) { self.code.push(b); }
    fn push_num(&mut self, v: f64) {
        self.emit(op::PUSH);
        self.code.extend_from_slice(&v.to_le_bytes());
    }
    fn jump(&mut self, opcode: u8) -> usize {
        self.emit(opcode);
        let at = self.code.len();
        self.code.extend_from_slice(&[0; 4]);
        at
    }
    fn patch(&mut self, at: usize) {
        let target = self.code.len() as u32;
        self.code[at..at + 4].copy_from_slice(&target.to_le_bytes());
    }
    fn err(&mut self, block: &Block, msg: impl Into<String>) {
        self.errors.push(format!("「{}」{}", block.label, msg.into()));
    }
    fn unsupported(&mut self, block: &Block) {
        self.errors.push(format!(
            "「{}」积木 内核暂不支持，请删除或换积木",
            block.label));
    }

    /// 文本表达式：数字/变量/四则/比较/逻辑/括号
    fn text_expr(&mut self, block: &Block, text: &str, what: &str) {
        let t = text.trim();
        if t.is_empty() {
            self.err(block, format!("{what}为空，先填数值再下载"));
            self.push_num(0.0);
            return;
        }
        let toks = tokenize(t);
        let mut p = Parser { toks, pos: 0 };
        if !self.parse_or(block, &mut p) || p.pos != p.toks.len() {
            self.err(block, format!("{what}「{t}」不合法"));
        }
    }
    fn parse_or(&mut self, b: &Block, p: &mut Parser) -> bool {
        if !self.parse_and(b, p) { return false; }
        while p.eat("or") || p.eat("||") {
            if !self.parse_and(b, p) { return false; }
            self.emit(op::OR);
        }
        true
    }
    fn parse_and(&mut self, b: &Block, p: &mut Parser) -> bool {
        if !self.parse_cmp(b, p) { return false; }
        while p.eat("and") || p.eat("&&") {
            if !self.parse_cmp(b, p) { return false; }
            self.emit(op::AND);
        }
        true
    }
    fn parse_cmp(&mut self, b: &Block, p: &mut Parser) -> bool {
        if !self.parse_add(b, p) { return false; }
        for (tok, opcode) in [("==", op::EQ), ("!=", op::NE),
                              ("<=", op::LE), (">=", op::GE),
                              ("<", op::LT), (">", op::GT)] {
            if p.eat(tok) {
                if !self.parse_add(b, p) { return false; }
                self.emit(opcode);
                break;
            }
        }
        true
    }
    fn parse_add(&mut self, b: &Block, p: &mut Parser) -> bool {
        if !self.parse_mul(b, p) { return false; }
        loop {
            if p.eat("+") {
                if !self.parse_mul(b, p) { return false; }
                self.emit(op::ADD);
            } else if p.eat("-") {
                if !self.parse_mul(b, p) { return false; }
                self.emit(op::SUB);
            } else { break; }
        }
        true
    }
    fn parse_mul(&mut self, b: &Block, p: &mut Parser) -> bool {
        if !self.parse_unary(b, p) { return false; }
        loop {
            if p.eat("*") {
                if !self.parse_unary(b, p) { return false; }
                self.emit(op::MUL);
            } else if p.eat("/") {
                if !self.parse_unary(b, p) { return false; }
                self.emit(op::DIV);
            } else if p.eat("%") {
                if !self.parse_unary(b, p) { return false; }
                self.emit(op::MOD);
            } else { break; }
        }
        true
    }
    fn parse_unary(&mut self, b: &Block, p: &mut Parser) -> bool {
        if p.eat("-") {
            if !self.parse_unary(b, p) { return false; }
            self.emit(op::NEG);
            return true;
        }
        if p.eat("not") || p.eat("!") {
            if !self.parse_unary(b, p) { return false; }
            self.emit(op::NOT);
            return true;
        }
        self.parse_atom(b, p)
    }
    fn parse_atom(&mut self, _b: &Block, p: &mut Parser) -> bool {
        let Some(tok) = p.next() else { return false };
        if tok == "(" {
            if !self.parse_or(_b, p) { return false; }
            return p.eat(")");
        }
        if let Ok(v) = tok.parse::<f64>() {
            self.push_num(v);
            return true;
        }
        match tok.as_str() {
            "true" | "真" => { self.push_num(1.0); true }
            "false" | "假" => { self.push_num(0.0); true }
            _ if tok.chars().next().map(|c| c.is_alphabetic() || c == '_')
                .unwrap_or(false) => {
                let slot = self.slot(&tok);
                self.emit(op::LOAD);
                self.code.extend_from_slice(&slot.to_le_bytes());
                true
            }
            _ => false,
        }
    }

    /// 参数：嵌入表达式块优先，否则文本
    fn param(&mut self, block: &Block, what: &str) {
        if let Some(e) = &block.input {
            let e = (**e).clone();
            self.expr(&e);
        } else {
            let v = block.value.clone();
            self.text_expr(block, &v, what);
        }
    }
    fn side(&mut self, block: &Block, left: bool) {
        let embedded = if left { &block.input } else { &block.input2 };
        if let Some(e) = embedded {
            let e = (**e).clone();
            self.expr(&e);
        } else {
            let v = if left { block.left_text.clone() }
                    else { block.right_text.clone() };
            self.text_expr(block, &v, "参数");
        }
    }

    fn expr(&mut self, block: &Block) {
        match block.kind.as_str() {
            "math_number" => {
                let v = block.value.clone();
                self.text_expr(block, &v, "数字");
            }
            "var_get" => {
                let slot = self.slot(block.var());
                self.emit(op::LOAD);
                self.code.extend_from_slice(&slot.to_le_bytes());
            }
            "logic_true" => self.push_num(1.0),
            "logic_false" => self.push_num(0.0),
            "logic_bool" => self.push_num(
                if block.value.trim() == "假" { 0.0 } else { 1.0 }),
            "compare" => {
                self.side(block, true);
                self.side(block, false);
                self.emit(match block.value.trim() {
                    "==" | "=" => op::EQ, "!=" => op::NE,
                    "<" => op::LT, "<=" => op::LE,
                    ">" => op::GT, ">=" => op::GE,
                    _ => op::EQ,
                });
            }
            "logic_and" => { self.side(block, true); self.side(block, false); self.emit(op::AND); }
            "logic_or" => { self.side(block, true); self.side(block, false); self.emit(op::OR); }
            "logic_op" => {
                self.side(block, true); self.side(block, false);
                self.emit(if block.value.contains("或") { op::OR } else { op::AND });
            }
            "logic_not" => { self.param(block, "条件"); self.emit(op::NOT); }
            "math_add" => { self.side(block, true); self.side(block, false); self.emit(op::ADD); }
            "math_sub" => { self.side(block, true); self.side(block, false); self.emit(op::SUB); }
            "math_mul" => { self.side(block, true); self.side(block, false); self.emit(op::MUL); }
            "math_div" => { self.side(block, true); self.side(block, false); self.emit(op::DIV); }
            "math_mod" => { self.side(block, true); self.side(block, false); self.emit(op::MOD); }
            "math_arith" => {
                self.side(block, true); self.side(block, false);
                self.emit(match block.value.trim() {
                    "-" => op::SUB, "*" | "×" => op::MUL,
                    "/" | "÷" => op::DIV, "%" => op::MOD,
                    "^" | "**" => op::POW, _ => op::ADD,
                });
            }
            "math_abs" => { self.param(block, "数值"); self.emit(op::ABS); }
            "math_floor" => { self.param(block, "数值"); self.emit(op::FLOOR); }
            "math_round" => { self.param(block, "数值"); self.emit(op::ROUND); }
            "random" => {
                self.side(block, true); self.side(block, false);
                self.emit(op::RANDOM);
            }
            "hw_digital_read" => { self.pin_text(block, &block.left_text.clone()); self.emit(op::DIGITAL_READ); }
            "hw_analog_read" => { self.pin_text(block, &block.left_text.clone()); self.emit(op::ANALOG_READ); }
            "hw_millis" => self.emit(op::MILLIS),
            _ => { self.unsupported(block); self.push_num(0.0); }
        }
    }

    /// 引脚文本 D13/A0/48 -> 数字
    fn pin_text(&mut self, block: &Block, text: &str) {
        let t = text.trim().trim_start_matches(['D', 'd', 'A', 'a']);
        match t.parse::<f64>() {
            Ok(v) if (0.0..=48.0).contains(&v) => self.push_num(v),
            _ => {
                self.err(block, format!("引脚「{}」不合法", text.trim()));
                self.push_num(0.0);
            }
        }
    }
    fn pin_imm(&mut self, block: &Block) -> u8 {
        let t = block.ext_pin();
        let s = t.trim().trim_start_matches(['D', 'd', 'A', 'a']);
        match s.parse::<u8>() {
            Ok(v) if v <= 48 => v,
            _ => {
                self.err(block, format!("引脚「{t}」不合法"));
                0
            }
        }
    }

    fn chain(&mut self, first: &Option<Box<Block>>) {
        let mut cur = first.as_deref();
        while let Some(b) = cur {
            self.stmt(b);
            cur = b.next.as_deref();
        }
    }

    fn stmt(&mut self, block: &Block) {
        match block.kind.as_str() {
            "program_start" | "comment" => {}
            "repeat" => {
                // 计数存隐藏槽，次数只算一次
                let counter = self.slot(&format!("\0rep{}", self.vars.len()));
                self.param(block, "重复次数");
                self.emit(op::STORE);
                self.code.extend_from_slice(&counter.to_le_bytes());
                let top = self.code.len();
                self.emit(op::LOAD);
                self.code.extend_from_slice(&counter.to_le_bytes());
                self.push_num(0.0);
                self.emit(op::GT);
                let exit = self.jump(op::JZ);
                self.loops.push((Vec::new(), Vec::new()));
                self.chain(&block.body);
                let (breaks, continues) = self.loops.pop().unwrap();
                for at in continues { self.patch(at); }
                self.emit(op::LOAD);
                self.code.extend_from_slice(&counter.to_le_bytes());
                self.push_num(1.0);
                self.emit(op::SUB);
                self.emit(op::STORE);
                self.code.extend_from_slice(&counter.to_le_bytes());
                let back = self.jump(op::JMP);
                self.code[back..back + 4]
                    .copy_from_slice(&(top as u32).to_le_bytes());
                self.patch(exit);
                for at in breaks { self.patch(at); }
            }
            "while" | "repeat_until" => {
                let top = self.code.len();
                self.param(block, "条件");
                self.emit(op::NOT);
                let exit = self.jump(op::JZ);
                self.loops.push((Vec::new(), Vec::new()));
                self.chain(&block.body);
                let (breaks, continues) = self.loops.pop().unwrap();
                for at in continues {
                    self.code[at..at + 4]
                        .copy_from_slice(&(top as u32).to_le_bytes());
                }
                let back = self.jump(op::JMP);
                self.code[back..back + 4]
                    .copy_from_slice(&(top as u32).to_le_bytes());
                self.patch(exit);
                for at in breaks { self.patch(at); }
            }
            "if" => {
                self.param(block, "条件");
                let exit = self.jump(op::JZ);
                self.chain(&block.body);
                self.patch(exit);
            }
            "if_else" => {
                self.param(block, "条件");
                let else_at = self.jump(op::JZ);
                self.chain(&block.body);
                let end = self.jump(op::JMP);
                self.patch(else_at);
                // 否则分支：body2，elif 链在其中
                self.else_chain(&block.body2);
                self.patch(end);
            }
            "break" => {
                let at = self.jump(op::JMP);
                match self.loops.last_mut() {
                    Some((breaks, _)) => breaks.push(at),
                    None => self.err(block, "跳出循环只能放在循环里面"),
                }
            }
            "continue" => {
                let at = self.jump(op::JMP);
                match self.loops.last_mut() {
                    Some((_, continues)) => continues.push(at),
                    None => self.err(block, "继续只能放在循环里面"),
                }
            }
            "time_wait" | "hw_delay_ms" => {
                self.param(block, "等待时间");
                if block.delay_is_seconds() {
                    self.push_num(1000.0);
                    self.emit(op::MUL);
                }
                self.emit(op::DELAY_MS);
            }
            "text_print" => {
                if block.input.is_none()
                    && parse_quoted(&block.value).is_some() {
                    // 纯文本输出：逐字 OUT 不现实，内核只输出数值，
                    // 文本走 OUT 前先报错点名不蒙混
                    self.err(block, "内核输出只支持数值，请改输出变量或数字");
                    self.push_num(0.0);
                } else {
                    self.param(block, "输出内容");
                }
                self.emit(op::OUT);
            }
            "var_set" => {
                self.param(block, "变量值");
                let slot = self.slot(block.var());
                self.emit(op::STORE);
                self.code.extend_from_slice(&slot.to_le_bytes());
            }
            "var_change" => {
                let slot = self.slot(block.var());
                self.emit(op::LOAD);
                self.code.extend_from_slice(&slot.to_le_bytes());
                self.param(block, "增加量");
                self.emit(op::ADD);
                self.emit(op::STORE);
                self.code.extend_from_slice(&slot.to_le_bytes());
            }
            "hw_pin_mode" => {
                self.pin_text(block, &block.left_text.clone());
                self.push_num(match block.value.trim() {
                    "输出" | "output" => 1.0,
                    "上拉输入" | "input_pullup" => 2.0,
                    "下拉输入" | "input_pulldown" => 3.0,
                    _ => 0.0,
                });
                self.emit(op::GPIO_MODE);
            }
            "hw_digital_write" => {
                self.pin_text(block, &block.left_text.clone());
                if block.input.is_some() {
                    self.param(block, "电平");
                } else {
                    self.push_num(match block.value.trim() {
                        "高电平" | "high" | "1" => 1.0,
                        _ => 0.0,
                    });
                }
                self.emit(op::DIGITAL_WRITE);
            }
            "hw_pin_toggle" => {
                self.pin_text(block, &block.left_text.clone());
                self.emit(op::DUP);
                self.emit(op::DIGITAL_READ);
                self.emit(op::NOT);
                self.emit(op::DIGITAL_WRITE);
            }
            "hw_pwm_write" => {
                self.pin_text(block, &block.left_text.clone());
                self.param(block, "占空比");
                self.emit(op::PWM_WRITE);
            }
            "ext_led_on" => { let p = self.pin_imm(block); self.emit(op::LED_ON); self.emit(p); }
            "ext_led_off" => { let p = self.pin_imm(block); self.emit(op::LED_OFF); self.emit(p); }
            "ext_led_color" => {
                let p = self.pin_imm(block);
                match parse_led_color_strict(&block.value) {
                    Some([r, g, b]) => {
                        self.emit(op::LED_COLOR);
                        self.code.extend_from_slice(&[p, r, g, b]);
                    }
                    None => self.err(block, format!(
                        "色值「{}」不合法，要 #RRGGBB", block.value.trim())),
                }
            }
            "ext_led_set_brightness" => {
                let p = self.pin_imm(block);
                self.push_num(p as f64);
                self.param(block, "亮度");
                self.emit(op::LED_BRIGHTNESS);
            }
            "return" => self.emit(op::HALT),
            _ => {
                self.unsupported(block);
                if let Some(e) = &block.input {
                    let e = (**e).clone();
                    self.expr(&e);
                    self.emit(op::POP);
                }
                self.chain(&block.body);
                self.chain(&block.body2);
            }
        }
    }

    fn else_chain(&mut self, first: &Option<Box<Block>>) {
        let mut cur = first.as_deref();
        while let Some(b) = cur {
            if b.kind == "elif" {
                self.param(b, "条件");
                let next_at = self.jump(op::JZ);
                self.chain(&b.body);
                let end = self.jump(op::JMP);
                self.patch(next_at);
                self.else_chain(&b.body2);
                self.patch(end);
                // elif 之后的 next 是否则分支剩余
                self.chain(&b.next);
                return;
            }
            self.stmt(b);
            cur = b.next.as_deref();
        }
    }
}

fn parse_quoted(text: &str) -> Option<()> {
    let t = text.trim();
    if t.len() >= 2 && ((t.starts_with('"') && t.ends_with('"'))
        || (t.starts_with('\'') && t.ends_with('\''))) {
        Some(())
    } else { None }
}

struct Parser { toks: Vec<String>, pos: usize }
impl Parser {
    fn eat(&mut self, tok: &str) -> bool {
        if self.toks.get(self.pos).map(|t| t == tok).unwrap_or(false) {
            self.pos += 1;
            true
        } else { false }
    }
    fn next(&mut self) -> Option<String> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() { self.pos += 1; }
        t
    }
}

fn tokenize(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() { i += 1; continue; }
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1)
            .map(|n| n.is_ascii_digit()).unwrap_or(false)) {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            toks.push(chars[start..i].iter().collect());
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            toks.push(chars[start..i].iter().collect());
            continue;
        }
        let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
        if ["==", "!=", "<=", ">=", "&&", "||"].contains(&two.as_str()) {
            toks.push(two);
            i += 2;
            continue;
        }
        toks.push(c.to_string());
        i += 1;
    }
    toks
}

/// 积木 -> payload（u16 变量槽数 + 字节码）。
/// 程序开始链优先，否则全部顶层链。
pub(crate) fn kernel_compile(canvas: &[Block]) -> Result<Vec<u8>, String> {
    let mut c = Compiler {
        code: Vec::new(), vars: Vec::new(),
        errors: Vec::new(), loops: Vec::new(),
    };
    let starts: Vec<&Block> = canvas.iter()
        .filter(|b| b.kind == "program_start").collect();
    if starts.is_empty() {
        for b in canvas {
            let mut cur = Some(b);
            while let Some(x) = cur {
                c.stmt(x);
                cur = x.next.as_deref();
            }
        }
    } else {
        for s in starts {
            let mut cur = s.next.as_deref();
            while let Some(x) = cur {
                c.stmt(x);
                cur = x.next.as_deref();
            }
        }
    }
    c.emit(op::HALT);
    if !c.errors.is_empty() {
        return Err(c.errors.join("\n"));
    }
    let mut payload = Vec::new();
    payload.extend_from_slice(&(c.vars.len() as u16).to_le_bytes());
    payload.extend_from_slice(&c.code);
    Ok(payload)
}

pub(crate) fn kernel_crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else { crc << 1 };
        }
    }
    crc
}

pub(crate) fn kernel_frame(payload: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(payload.len() + 10);
    f.extend_from_slice(b"RBK1");
    f.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    f.extend_from_slice(payload);
    f.extend_from_slice(&kernel_crc16(payload).to_le_bytes());
    f
}

/// 串口发字节码帧，等板端回 RBK DONE/ERR。
/// 内核固定 115200，不跟随串口监视波特率。
pub(crate) fn kernel_download(
    port_name: &str, baud: u32, payload: &[u8],
    tx: &Sender<DownloadEvent>,
    existing: Option<Box<dyn serialport::SerialPort>>,
) -> (Result<String, String>,
      Option<Box<dyn serialport::SerialPort>>, u32) {
    let mut port = match existing {
        Some(p) => p,
        None => match open_serial(port_name, 115200) {
            Ok(p) => p,
            Err(e) => return (Err(e), None, baud),
        },
    };
    let _ = port.set_baud_rate(115200);
    let _ = port.set_timeout(Duration::from_millis(100));
    send_progress(tx, 30, "发送字节码到 内核");
    if let Err(e) = write_all(&mut port, &kernel_frame(payload)) {
        return (Err(e), Some(port), baud);
    }
    // 等执行完成：程序可能跑很久，上限 60 秒；
    // 5 秒没收到 OK 就报错，不干等
    let start = Instant::now();
    let deadline = start + Duration::from_secs(60);
    let mut buf = String::new();
    let mut chunk = [0u8; 512];
    let mut got_ok = false;
    while Instant::now() < deadline {
        if !got_ok && start.elapsed() > Duration::from_secs(5) {
            break;
        }
        match port.read(&mut chunk) {
            Ok(n) if n > 0 => {
                buf.push_str(&String::from_utf8_lossy(&chunk[..n]));
                while let Some(pos) = buf.find('\n') {
                    let line: String = buf.drain(..=pos).collect();
                    let line = line.trim();
                    if let Some(out) = line.strip_prefix("RBK OUT ") {
                        send_progress(tx, 80, out.to_string());
                    } else if line == "RBK OK" {
                        got_ok = true;
                        send_progress(tx, 60, "内核已接收，执行中");
                    } else if let Some(e) = line.strip_prefix("RBK ERR") {
                        return (Err(format!(
                            "内核执行错误：{}", e.trim())),
                            Some(port), baud);
                    } else if line == "RBK DONE" {
                        return (Ok(format!(
                            "程序已下载到 内核（字节码 {} 字节，执行完成）",
                            payload.len())), Some(port), baud);
                    }
                }
            }
            Ok(_) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return (Err(format!("串口读取失败：{e}")),
                              Some(port), baud),
        }
    }
    if got_ok {
        (Ok(format!("程序已下载到 内核（字节码 {} 字节，板上执行中）",
                    payload.len())), Some(port), baud)
    } else {
        (Err(format!("内核无响应：确认板子已烧内核固件、\
              端口和波特率（115200）正确；收到：{}", buf.trim())),
         Some(port), baud)
    }
}

/// 内置烧录内核固件：占位真报错，不假装烧录。
/// 固件打包进软件后在此实现 espflash/STM32 串口烧录。
pub(crate) fn kernel_flash_firmware() -> Result<String, String> {
    Err("内置烧录尚未打包固件：请先手动烧 kernel/esp32s3 \
         或 kernel/stm32 固件".into())
}
