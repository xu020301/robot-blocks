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

/// 内核种类：按芯片家族分固件，同芯片板子共用一份。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum KernelKind {
    Esp32,
    Stm32,
}

impl KernelKind {
    pub(crate) fn for_platform(platform: &str) -> Option<Self> {
        match platform {
            "espressif32" => Some(KernelKind::Esp32),
            "ststm32" => Some(KernelKind::Stm32),
            _ => None,
        }
    }
    fn label(&self) -> &'static str {
        match self {
            KernelKind::Esp32 => "ESP32",
            KernelKind::Stm32 => "STM32",
        }
    }
    fn file_name(&self) -> &'static str {
        match self {
            KernelKind::Esp32 => "kernel-esp32s3.bin",
            KernelKind::Stm32 => "kernel-stm32.bin",
        }
    }
    fn embedded(&self) -> &'static [u8] {
        match self {
            KernelKind::Esp32 => FIRMWARE_ESP32S3,
            KernelKind::Stm32 => FIRMWARE_STM32,
        }
    }
}

// 固件在构建时由 build.rs 探测 assets/kernel-*.bin 是否存在，
// 存在才置 cfg 并 include_bytes! 嵌进 exe；不存在嵌空切片，
// 运行时改找 exe 旁文件，都没有就真报错（见 load_firmware）。
#[cfg(rb_kernel_esp32s3)]
const FIRMWARE_ESP32S3: &[u8] =
    include_bytes!("../assets/kernel-esp32s3.bin");
#[cfg(not(rb_kernel_esp32s3))]
const FIRMWARE_ESP32S3: &[u8] = &[];
#[cfg(rb_kernel_stm32)]
const FIRMWARE_STM32: &[u8] =
    include_bytes!("../assets/kernel-stm32.bin");
#[cfg(not(rb_kernel_stm32))]
const FIRMWARE_STM32: &[u8] = &[];

/// 固件合法性校验：ESP32 合并镜像以 0xE9 魔数开头；
/// STM32 向量表首字是初始栈顶，必须落在 SRAM 0x2000_0000
/// 段。拿错文件/空文件在烧录前就点名，不写进板子。
pub(crate) fn validate_firmware(kind: KernelKind, bytes: &[u8])
    -> Result<(), String> {
    if bytes.is_empty() {
        return Err(format!("{} 内核固件为空", kind.label()));
    }
    match kind {
        KernelKind::Esp32 => {
            if bytes[0] != 0xE9 {
                return Err("ESP32-S3 内核固件不合法：不是合并镜像\
                    （首字节应为 0xE9），确认 assets/kernel-esp32s3.bin \
                    是 espflash save-image --merge 产出的文件".into());
            }
        }
        KernelKind::Stm32 => {
            if bytes.len() > 64 * 1024 {
                return Err(format!(
                    "STM32 内核固件 {} 字节，超过 F103 的 64KB Flash",
                    bytes.len()));
            }
            if bytes.len() < 8 {
                return Err("STM32 内核固件不合法：文件太小".into());
            }
            let sp = u32::from_le_bytes(
                [bytes[0], bytes[1], bytes[2], bytes[3]]);
            if !(0x2000_0000..0x2001_0000).contains(&sp) {
                return Err("STM32 内核固件不合法：初始栈顶不在 \
                    SRAM 段，确认 assets/kernel-stm32.bin 是 \
                    objcopy -O binary 产出的文件".into());
            }
        }
    }
    Ok(())
}

/// 取内核固件：优先构建时嵌入的；没有则找 exe 旁
/// assets/、exe 同目录、当前目录 assets/、
/// ~/.robotblocks/kernel/。都没有真报错并说明去哪拿，
/// 不假装烧录。
pub(crate) fn load_firmware(kind: KernelKind)
    -> Result<Vec<u8>, String> {
    let embedded = kind.embedded();
    if !embedded.is_empty() {
        validate_firmware(kind, embedded)?;
        return Ok(embedded.to_vec());
    }
    let name = kind.file_name();
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join(name));
            candidates.push(dir.join(name));
        }
    }
    candidates.push(
        std::path::PathBuf::from("assets").join(name));
    if let Some(home) = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME")) {
        candidates.push(std::path::PathBuf::from(home)
            .join(".robotblocks").join("kernel").join(name));
    }
    for path in &candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if !bytes.is_empty() {
                validate_firmware(kind, &bytes).map_err(|e| {
                    format!("{e}（文件：{}）", path.display())
                })?;
                return Ok(bytes);
            }
        }
    }
    Err(format!(
        "未找到 {} 内核固件 {name}：软件构建时未嵌入，\
         exe 旁也没有。把 GitHub Actions「Kernel」工作流产出的 \
         {name} 放到 exe 同目录或 assets/ 下再点下载",
        kind.label()))
}

enum KernelSend {
    Done(String),
    /// 5 秒没收到 RBK OK 且没见过 READY：帧未被确认。
    /// 携带实际收到的行（旧实现只回未排空的半行，
    /// 整行被 drain 后 seen 恒为空，误导排查）
    NoResponse(String),
    /// 见过 RBK READY 但帧没被确认：内核在，只是帧没被
    /// 处理（启动期丢帧/卡在半帧），等半帧超时后重发
    ReadyNoOk(String),
    Failed(String),
}

fn diag_preview(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let clean: String = text.chars().map(|c| if c.is_control() && c != '\n' { '.' } else { c }).collect();
    let clean = clean.trim().replace('\n', " | ");
    if clean.chars().count() > 120 { format!("{}…", clean.chars().take(120).collect::<String>()) } else { clean }
}

/// 发一帧字节码等执行结果。send_pct/exec_pct 是进度条位置
/// （首次发送与烧录后重发在进度条上占不同段）。
fn kernel_send_once(
    port: &mut Box<dyn serialport::SerialPort>,
    payload: &[u8], tx: &Sender<DownloadEvent>,
    send_pct: u8, exec_pct: u8, diag: &mut Vec<String>,
) -> KernelSend {
    let _ = port.set_baud_rate(115200);
    let _ = port.set_timeout(Duration::from_millis(100));
    send_progress(tx, send_pct, "发送字节码到 内核");
    if let Err(e) = write_all(port, &kernel_frame(payload)) {
        return KernelSend::Failed(e);
    }
    // 等执行完成：程序可能跑很久，上限 60 秒；
    // 5 秒没收到 OK 就判定无内核，不干等
    let start = Instant::now();
    let deadline = start + Duration::from_secs(60);
    let mut buf = String::new();
    let mut seen_lines: Vec<String> = Vec::new();
    let mut saw_ready = false;
    let mut chunk = [0u8; 512];
    let mut got_ok = false;
    let mut raw: Vec<u8> = Vec::new();
    while Instant::now() < deadline {
        if !got_ok && start.elapsed() > Duration::from_secs(5) {
            break;
        }
        match port.read(&mut chunk) {
            Ok(n) if n > 0 => {
                raw.extend_from_slice(&chunk[..n]);
                buf.push_str(&String::from_utf8_lossy(&chunk[..n]));
                while let Some(pos) = buf.find('\n') {
                    let line: String = buf.drain(..=pos).collect();
                    let line = line.trim();
                    if !line.is_empty() {
                        if line == "RBK READY" { saw_ready = true; }
                        seen_lines.push(line.to_string());
                        if seen_lines.len() > 5 {
                            seen_lines.remove(0);
                        }
                    }
                    if let Some(out) = line.strip_prefix("RBK OUT ") {
                        send_progress(tx, exec_pct, out.to_string());
                    } else if line == "RBK OK" {
                        got_ok = true;
                        send_progress(tx, exec_pct, "内核已接收，执行中");
                    } else if let Some(e) = line.strip_prefix("RBK ERR") {
                        return KernelSend::Failed(format!(
                            "内核执行错误：{}", e.trim()));
                    } else if line == "RBK DONE" {
                        return KernelSend::Done(format!(
                            "程序已下载到 内核（字节码 {} 字节，执行完成）",
                            payload.len()));
                    }
                }
            }
            Ok(_) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return KernelSend::Failed(
                format!("串口读取失败：{e}")),
        }
    }
    diag.push(format!("发帧阶段收到 {} 字节：{}", raw.len(), diag_preview(&raw)));
    if got_ok {
        KernelSend::Done(format!(
            "程序已下载到 内核（字节码 {} 字节，板上执行中）",
            payload.len()))
    } else {
        let mut seen = seen_lines.join(" | ");
        let tail = buf.trim();
        if !tail.is_empty() {
            if !seen.is_empty() { seen.push_str(" | "); }
            seen.push_str(tail);
        }
        if saw_ready {
            KernelSend::ReadyNoOk(seen)
        } else {
            KernelSend::NoResponse(seen)
        }
    }
}

/// host 期望的内核协议版本，与 kernel/*/src/main.rs 的
/// KERNEL_VERSION 同步。探测查到低于此值（或旧内核根本
/// 不回版本行）就自动重烧新固件，不用用户手动处理
const KERNEL_VERSION: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProbeResult {
    /// 内核在且版本达标
    Current,
    /// 内核在但版本旧（或不回版本行）：自动重烧
    Old,
    /// 无响应
    None,
}

/// 探测内核在不在、版本够不够：发版本查询帧（0 个变量
/// 槽 + 0xFF），新内核回 RBK OK / RBK VER <n> / RBK DONE；
/// 旧内核不认 0xFF，只回 OK/DONE 或 ERR（见不到版本行
/// 即判旧）。内核 READY 只启动发几次，不靠监听心跳。
/// wait 内没等到响应返回 None；写失败/口失效早退。
fn kernel_probe(
    port: &mut Box<dyn serialport::SerialPort>,
    wait: Duration, diag: &mut Vec<String>, stage: &str,
) -> ProbeResult {
    let _ = port.set_baud_rate(115200);
    let _ = port.set_timeout(Duration::from_millis(100));
    // 清掉残留输入（旧 READY/启动日志），别把旧 OK
    // 误认成本次探测的响应
    let _ = port.clear(serialport::ClearBuffer::Input);
    let probe_payload = [0u8, 0, 0xFF];
    if let Err(e) = write_all(port, &kernel_frame(&probe_payload)) {
        diag.push(format!("{stage}探测帧写入失败：{e}"));
        return ProbeResult::None;
    }
    let deadline = Instant::now() + wait;
    let mut buf = String::new();
    let mut raw: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 256];
    let mut dead_reads = 0u32;
    while Instant::now() < deadline {
        match port.read(&mut chunk) {
            Ok(n) if n > 0 => {
                dead_reads = 0;
                raw.extend_from_slice(&chunk[..n]);
                buf.push_str(&String::from_utf8_lossy(&chunk[..n]));
                while let Some(pos) = buf.find('\n') {
                    let line: String = buf.drain(..=pos).collect();
                    let line = line.trim();
                    if let Some(v) = line.strip_prefix("RBK VER ") {
                        let ver: u32 = v.trim().parse().unwrap_or(0);
                        if ver >= KERNEL_VERSION {
                            diag.push(format!(
                                "{stage}探测：内核版本 {ver} 达标"));
                            return ProbeResult::Current;
                        }
                        diag.push(format!(
                            "{stage}探测：内核版本 {ver} 旧（需 {KERNEL_VERSION}），自动重烧"));
                        return ProbeResult::Old;
                    }
                    if line == "RBK DONE" || line.starts_with("RBK ERR") {
                        // 回了 DONE 却没版本行：旧内核
                        diag.push(format!(
                            "{stage}探测：内核无版本行（旧内核），自动重烧"));
                        return ProbeResult::Old;
                    }
                }
            }
            Ok(_) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut
                || e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5));
            }
            // 非超时读错误连续多次：口已失效（USB 重枚举后
            // 旧句柄），早退让上层扫描重开，不干等满时长
            Err(e) => {
                dead_reads += 1;
                if dead_reads >= 5 {
                    diag.push(format!(
                        "{stage}探测口失效早退（{e}），收到 {} 字节：{}",
                        raw.len(), diag_preview(&raw)));
                    return ProbeResult::None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    diag.push(format!("{stage}探测 {}ms 无响应，收到 {} 字节：{}",
        wait.as_millis(), raw.len(), diag_preview(&raw)));
    ProbeResult::None
}

/// 一体化下载：先发探测帧确认内核在跑，在就直接发字节码；
/// 不在才自动用内置固件烧录内核（ESP32 ROM SLIP 协议 /
/// STM32 AN3155 串口 bootloader），烧完探测确认再发字节码。
/// 用户不用装任何烧录软件。内核固定 115200，不跟随串口
/// 监视波特率。
pub(crate) fn kernel_download(
    kind: KernelKind, port_name: &str, baud: u32,
    payload: &[u8], tx: &Sender<DownloadEvent>,
    existing: Option<Box<dyn serialport::SerialPort>>,
) -> (Result<String, String>,
      Option<Box<dyn serialport::SerialPort>>, u32) {
    let mut port = match existing {
        Some(p) => Some(p),
        None => match open_serial(port_name, 115200) {
            Ok(p) => Some(p),
            Err(e) => return (Err(e), None, baud),
        },
    };
    // 开局不硬复位：USB Serial/JTAG 板复位会让 COM 口消失
    // 重枚举（COM 号还可能变），旧连接句柄失效、全程 0 字节。
    // 只释放 DTR/RTS（GPIO0/EN 回高，不产生复位边沿），
    // 发探测帧确认内核：READY 只启动发几次，监听心跳
    // 不可靠（也刷串口监视），探测帧等 OK 才是确认。
    // 探两轮：第一轮可能落在内核启动期被丢。
    let mut diag: Vec<String> = vec![format!(
        "端口 {port_name} 控制线：只释放DTR/RTS不复位")];
    let mut active_port = port_name.to_string();
    if let Some(p) = port.as_mut() {
        let _ = p.write_data_terminal_ready(false);
        let _ = p.write_request_to_send(false);
    }
    let mut alive = false;
    if let Some(p) = port.as_mut() {
        for round in 1..=2 {
            match kernel_probe(p, Duration::from_millis(1200),
                            &mut diag, &format!("首次第{round}轮")) {
                ProbeResult::Current => { alive = true; break; }
                // 旧内核：直接重烧，不再探第二轮
                ProbeResult::Old => break,
                ProbeResult::None => {}
            }
        }
    }
    if alive {
        match send_with_recovery(
            port.as_mut().unwrap(), payload, tx, 30, 60, &mut diag) {
            KernelSend::Done(msg) => return (Ok(msg), port, baud),
            KernelSend::Failed(e) => return (Err(e), port, baud),
            KernelSend::ReadyNoOk(seen) => return (Err(format!(
                "内核探测有响应（{port_name}）但字节码帧未被确认，                 重发仍失败；收到：{seen}；诊断：{}",
                diag.join("；"))), port, baud),
            // 探测后发帧又无任何响应：连接可能刚失效，
            // 落到下面烧录流程（进下载模式会重开串口）
            KernelSend::NoResponse(_) => {}
        }
    }
    // 探测无响应：板上没内核（或在 ROM 下载模式静默），
    // 走自动烧录
    send_progress(tx, 35, format!(
        "未检测到 {} 内核或版本旧，自动烧录固件", kind.label()));
    if let Err(e) = kernel_flash_firmware(
        kind, port_name, &mut port, tx) {
        return (Err(format!(
            "内核探测无响应，自动烧录失败：{e}；诊断：{}",
            diag.join("；"))), port, baud);
    }
    // 烧录后看门狗全复位进内核：原生 USB 口会消失重枚举，
    // 旧句柄失效、COM 号可能变。先在原连接发探测帧，
    // 探不到就扫描端口重开、逐个发探测帧认领新口，
    // 全程不再硬复位（复位只会再触发一次重枚举）
    if probe_after_flash(&mut port, port_name,
                      &mut active_port, &mut diag)
        == ProbeResult::Old {
        return (Err(format!(
            "内核固件已烧录，但板上仍是旧版本内核：固件文件过旧，             更新软件或换新 kernel 固件文件后重试；诊断：{}",
            diag.join("；"))), port, baud);
    }
    let Some(p) = port.as_mut() else {
        return (Err(format!(
            "内核固件已烧录，但串口重连失败：扫描端口未找到设备，             在串口菜单重新选端口后点下载；诊断：{}",
            diag.join("；"))), None, baud);
    };
    match send_with_recovery(p, payload, tx, 80, 90, &mut diag) {
        KernelSend::Done(msg) => (Ok(format!(
            "已自动烧录 {} 内核固件，{msg}", kind.label())),
            port, baud),
        KernelSend::Failed(e) => (Err(format!(
            "内核固件已烧录，但字节码下载失败：{e}；诊断：{}",
            diag.join("；"))), port, baud),
        KernelSend::ReadyNoOk(seen2) => (Err(format!(
            "内核固件已烧录且探测有响应（{active_port}），             但字节码帧未被确认，重发仍失败；             收到：{seen2}；诊断：{}", diag.join("；"))),
            port, baud),
        KernelSend::NoResponse(seen2) => (Err(format!(
            "内核固件已烧录，但内核仍无响应：端口 {active_port}、             波特率 115200；收到：{seen2}；诊断：{}",
            diag.join("；"))), port, baud),
    }
}

/// 烧录后探测内核：先用原连接反复发探测帧等 OK
/// （经典 UART 板口不变，内核启动要一点时间，探到
/// 5 秒截止）；探不到说明口已失效（原生 USB 重枚举，
/// 旧句柄读不到字节、COM 号可能已变），扫描端口逐个
/// 重开、发探测帧认领：原端口名优先，其次 USB 口，
/// 再次其余口；哪个口探测有响应就认领哪个
/// （active_port 同步新口名）。重枚举需要时间，扫描
/// 重试到 15 秒截止。重开只释放 DTR/RTS，不复位。
/// 始终探不到时保留最后一个能打开的口，让上层照常
/// 发帧尝试并带完整诊断报错。
fn probe_after_flash(
    port: &mut Option<Box<dyn serialport::SerialPort>>,
    port_name: &str, active_port: &mut String,
    diag: &mut Vec<String>,
) -> ProbeResult {
    if let Some(p) = port.as_mut() {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut round = 0;
        while Instant::now() < deadline {
            round += 1;
            match kernel_probe(p, Duration::from_millis(1000), diag,
                            &format!("烧录后原连接第{round}轮")) {
                ProbeResult::Current => return ProbeResult::Current,
                // 烧完还是旧版本：固件文件本身旧，停下来点名
                ProbeResult::Old => return ProbeResult::Old,
                ProbeResult::None => {}
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    diag.push("烧录后原连接探测无响应，扫描端口重开".into());
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let mut candidates: Vec<String> = Vec::new();
        if let Ok(ports) = serialport::available_ports() {
            // 原口名优先，然后 USB 口，最后其余口
            let mut usb: Vec<String> = Vec::new();
            let mut rest: Vec<String> = Vec::new();
            for info in &ports {
                if info.port_name == port_name {
                    candidates.push(info.port_name.clone());
                } else if matches!(info.port_type,
                    serialport::SerialPortType::UsbPort(_)) {
                    usb.push(info.port_name.clone());
                } else {
                    rest.push(info.port_name.clone());
                }
            }
            candidates.extend(usb);
            candidates.extend(rest);
        }
        if candidates.is_empty() {
            diag.push("扫描端口：暂无可用端口".into());
        }
        for name in &candidates {
            if Instant::now() >= deadline { break; }
            // 先关旧句柄再开新口：同名口不关开不了，
            // 失效句柄留着也没用
            drop(port.take());
            match open_serial(name, 115200) {
                Ok(mut p) => {
                    let _ = p.write_data_terminal_ready(false);
                    let _ = p.write_request_to_send(false);
                    let wait = Duration::from_millis(1200).min(
                        deadline.saturating_duration_since(
                            Instant::now()));
                    match kernel_probe(&mut p, wait, diag,
                                    &format!("扫描重开 {name}")) {
                        ProbeResult::Current => {
                            diag.push(format!(
                                "扫描认领端口 {name}（原 {port_name}）"));
                            *active_port = name.clone();
                            *port = Some(p);
                            return ProbeResult::Current;
                        }
                        ProbeResult::Old => {
                            *active_port = name.clone();
                            *port = Some(p);
                            return ProbeResult::Old;
                        }
                        ProbeResult::None => {}
                    }
                    // 没响应先留着这个口（可能是内核还没
                    // 起来），下一轮扫描会重开它
                    *active_port = name.clone();
                    *port = Some(p);
                }
                Err(e) => diag.push(format!("扫描重开 {name} 失败：{e}")),
            }
        }
        if Instant::now() >= deadline {
            diag.push("扫描端口 15 秒探测无响应".into());
            return ProbeResult::None;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// 正常复位一次（同 esptool hard_reset）：极性 true=置位，
/// 经典自动复位电路 DTR->GPIO0、RTS->EN 均经三极管反相，
/// 置位即拉低。顺序不能乱：先释放 DTR 让 GPIO0 回高电平，
/// 再 RTS 置位把 EN 拉低 200ms，释放 RTS 时 GPIO0 仍是
/// 高电平，芯片正常启动进内核；若释放 EN 时 GPIO0 还低，
/// 就进 ROM 下载模式静默等 SLIP，host 一个字节都收不到
/// （手动按 RST 却能看到 READY，正是这个差别）。
/// EN 拉低期间清掉输入缓冲，旧 SLIP/启动字节不混进
/// 后面的探测/发帧。解内核卡在半帧 read_byte 也靠它。
fn reset_normal(port: &mut Box<dyn serialport::SerialPort>) {
    let _ = port.write_data_terminal_ready(false); // GPIO0 高
    let _ = port.write_request_to_send(false); // EN 高
    std::thread::sleep(Duration::from_millis(50));
    let _ = port.write_request_to_send(true); // EN 拉低
    std::thread::sleep(Duration::from_millis(200));
    let _ = port.clear(serialport::ClearBuffer::Input);
    let _ = port.write_request_to_send(false); // EN 释放，正常启动
}

/// 发帧；无 OK 时不复位（复位触发 USB 口重枚举、句柄
/// 失效），等内核半帧超时（2 秒）后直接重发，最多三轮。
/// READY 只启动发几次，恢复不再等 READY。
fn send_with_recovery(
    port: &mut Box<dyn serialport::SerialPort>,
    payload: &[u8], tx: &Sender<DownloadEvent>,
    send_pct: u8, exec_pct: u8, diag: &mut Vec<String>,
) -> KernelSend {
    diag.push("发帧第1轮".into());
    let mut result = kernel_send_once(port, payload, tx, send_pct, exec_pct, diag);
    for round in 2..=3 {
        if !matches!(result,
            KernelSend::ReadyNoOk(_) | KernelSend::NoResponse(_)) {
            break;
        }
        diag.push(format!(
            "发帧第{round}轮：不复位，等内核半帧超时后重发"));
        // 排空残留输入并等内核帧体超时回帧头搜索，
        // 再重发才不会被当成上一帧的帧体吃掉
        let drain_until = Instant::now()
            + Duration::from_millis(2300);
        let mut chunk = [0u8; 256];
        let _ = port.set_timeout(Duration::from_millis(100));
        while Instant::now() < drain_until {
            match port.read(&mut chunk) {
                Ok(_) => {}
                Err(e) if e.kind()
                    == std::io::ErrorKind::TimedOut
                    || e.kind()
                        == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
        result = kernel_send_once(port, payload, tx, send_pct, exec_pct, diag);
    }
    result
}

/// 内置烧录内核固件。port 可能在烧录后被换成重连的新连接
/// （ESP32 原生 USB 重启后 COM 口消失再出现）。
pub(crate) fn kernel_flash_firmware(
    kind: KernelKind, port_name: &str,
    port: &mut Option<Box<dyn serialport::SerialPort>>,
    tx: &Sender<DownloadEvent>,
) -> Result<String, String> {
    let firmware = load_firmware(kind)?;
    match kind {
        KernelKind::Esp32 =>
            esp_flash(port_name, port, &firmware, tx),
        KernelKind::Stm32 =>
            stm32_flash(port_name, port, &firmware, tx),
    }
}

/// 烧录后重开串口：原生 USB 板重启时 COM 口会消失几秒，
/// 每 0.5 秒重试、最多约 15 秒，不阻塞界面（在下载线程里）。
fn reopen_serial(port_name: &str)
    -> Result<Box<dyn serialport::SerialPort>, String> {
    let mut last_err = String::new();
    for _ in 0..30 {
        match open_serial(port_name, 115200) {
            Ok(p) => return Ok(p),
            Err(e) => {
                last_err = e;
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
    Err(last_err)
}

// ---------- ESP32 ROM bootloader（SLIP 协议，同 esptool） ----------

const ESP_CMD_FLASH_BEGIN: u8 = 0x02;
const ESP_CMD_FLASH_DATA: u8 = 0x03;
const ESP_CMD_FLASH_END: u8 = 0x04;
const ESP_CMD_SYNC: u8 = 0x08;
const ESP_CMD_WRITE_REG: u8 = 0x09;
const ESP_CMD_READ_REG: u8 = 0x0A;
const ESP_CMD_SPI_SET_PARAMS: u8 = 0x0B;
const ESP_CMD_SPI_ATTACH: u8 = 0x0D;
#[allow(dead_code)]
const ESP_CMD_CHANGE_BAUDRATE: u8 = 0x0F;
const ESP_FLASH_BLOCK: usize = 0x400; // ROM 模式块大小

pub(crate) fn slip_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 2);
    out.push(0xC0);
    for &b in data {
        match b {
            0xC0 => out.extend_from_slice(&[0xDB, 0xDC]),
            0xDB => out.extend_from_slice(&[0xDB, 0xDD]),
            _ => out.push(b),
        }
    }
    out.push(0xC0);
    out
}

/// FLASH_DATA 校验：数据逐字节 XOR，种子 0xEF
pub(crate) fn esp_flash_checksum(data: &[u8]) -> u8 {
    data.iter().fold(0xEFu8, |acc, b| acc ^ b)
}

fn esp_packet(cmd: u8, data: &[u8], checksum: u32) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(data.len() + 8);
    pkt.push(0x00); // 方向：请求
    pkt.push(cmd);
    pkt.extend_from_slice(&(data.len() as u16).to_le_bytes());
    pkt.extend_from_slice(&checksum.to_le_bytes());
    pkt.extend_from_slice(data);
    slip_encode(&pkt)
}

/// ROM 响应读取器：必须跨命令保留未消费字节。
/// USB CDC 一次 read 常把多帧 SLIP 响应装进同一包
/// （SYNC 的重复响应 + 下一条命令的响应），旧实现读到
/// 第一帧就 return、同包剩余字节全丢，下一条命令
/// （SPI_ATTACH）响应被吞，表现为无响应。
struct EspRom {
    pending: std::collections::VecDeque<u8>,
    frame: Vec<u8>,
    in_frame: bool,
    escaped: bool,
}

impl EspRom {
    fn new() -> Self {
        Self { pending: Default::default(), frame: Vec::new(),
               in_frame: false, escaped: false }
    }

    /// 读一帧 SLIP 响应（帧外字节如启动日志直接丢弃）。
    /// 返回解码后的包：[0x01, cmd, size u16, value u32, data...]
    fn read_packet(&mut self,
                   port: &mut Box<dyn serialport::SerialPort>,
                   timeout: Duration) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + timeout;
        let mut chunk = [0u8; 512];
        loop {
            while let Some(b) = self.pending.pop_front() {
                if !self.in_frame {
                    if b == 0xC0 {
                        self.in_frame = true;
                        self.frame.clear();
                        self.escaped = false;
                    }
                    continue;
                }
                if self.escaped {
                    self.frame.push(match b {
                        0xDC => 0xC0,
                        0xDD => 0xDB,
                        other => other,
                    });
                    self.escaped = false;
                } else if b == 0xDB {
                    self.escaped = true;
                } else if b == 0xC0 {
                    self.in_frame = false;
                    if self.frame.len() >= 8 {
                        return Ok(std::mem::take(&mut self.frame));
                    }
                    self.frame.clear(); // 空帧/短帧，继续等
                } else {
                    self.frame.push(b);
                }
            }
            if Instant::now() >= deadline {
                return Err("timeout".into());
            }
            match port.read(&mut chunk) {
                Ok(n) if n > 0 => {
                    self.pending.extend(&chunk[..n]);
                }
                Ok(_) => std::thread::sleep(Duration::from_millis(2)),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => return Err(format!("串口读取失败：{e}")),
            }
        }
    }

    /// 发命令等同 cmd 的响应。ROM 响应数据尾部 4 字节
    /// 是状态区（status, reason, 保留, 保留），status
    /// 非 0 即 ROM 报错，带 reason 真报错。
    fn command(&mut self,
               port: &mut Box<dyn serialport::SerialPort>,
               cmd: u8, data: &[u8], checksum: u32,
               timeout: Duration) -> Result<Vec<u8>, String> {
        self.command_value(port, cmd, data, checksum, timeout)
            .map(|(_, body)| body)
    }

    /// 同 command，另返回响应包 value 字段（READ_REG 用）
    fn command_value(&mut self,
               port: &mut Box<dyn serialport::SerialPort>,
               cmd: u8, data: &[u8], checksum: u32,
               timeout: Duration) -> Result<(u32, Vec<u8>), String> {
        write_all(port, &esp_packet(cmd, data, checksum))?;
        let deadline = Instant::now() + timeout;
        loop {
            let remain = deadline.saturating_duration_since(Instant::now());
            if remain.is_zero() {
                return Err(format!("ESP32 ROM 命令 0x{cmd:02X} 无响应"));
            }
            let pkt = self.read_packet(port, remain).map_err(|e| {
                if e == "timeout" {
                    format!("ESP32 ROM 命令 0x{cmd:02X} 无响应")
                } else { e }
            })?;
            if pkt[0] != 0x01 || pkt[1] != cmd {
                continue; // 不是这条命令的响应（如 SYNC 重复响应）
            }
            let size = u16::from_le_bytes([pkt[2], pkt[3]]) as usize;
            let body = &pkt[8..(8 + size).min(pkt.len())];
            if body.len() >= 4 && body[body.len() - 4] != 0 {
                return Err(format!(
                    "ESP32 ROM 命令 0x{cmd:02X} 失败，错误码 0x{:02X}",
                    body[body.len() - 3]));
            }
            let value = u32::from_le_bytes(
                [pkt[4], pkt[5], pkt[6], pkt[7]]);
            return Ok((value, body.to_vec()));
        }
    }

    fn read_reg(&mut self, port: &mut Box<dyn serialport::SerialPort>,
                addr: u32) -> Result<u32, String> {
        self.command_value(port, ESP_CMD_READ_REG,
                           &addr.to_le_bytes(), 0,
                           Duration::from_secs(5))
            .map(|(value, _)| value)
    }

    fn write_reg(&mut self, port: &mut Box<dyn serialport::SerialPort>,
                 addr: u32, value: u32) -> Result<(), String> {
        // esptool write_reg 数据：地址、值、掩码、延时(us)
        let mut data = Vec::with_capacity(16);
        for v in [addr, value, 0xFFFF_FFFF, 0] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        self.command(port, ESP_CMD_WRITE_REG, &data, 0,
                     Duration::from_secs(5)).map(|_| ())
    }

    fn sync(&mut self, port: &mut Box<dyn serialport::SerialPort>)
        -> Result<(), String> {
        let mut data = vec![0x07, 0x07, 0x12, 0x20];
        data.extend_from_slice(&[0x55; 32]);
        self.command(port, ESP_CMD_SYNC, &data, 0,
                     Duration::from_millis(500)).map(|_| ())
    }
}

/// 看门狗全复位进内核（同 esptool --after watchdog-reset，
/// ESP32S3ROM.watchdog_reset）：USB Serial/JTAG 的 DTR/RTS
/// 硬复位只是 core reset，不重采样 GPIO0，下载模式采样到
/// 的低电平一直有效，reset_normal 怎么脉冲都回下载模式
/// 静默（esptool 官方 troubleshooting 明说）。改走 ROM
/// 写 RTC 看门狗寄存器触发 full system reset，强制重采样
/// strapping 引脚：先清 FORCE_DOWNLOAD_BOOT，再解锁 WDT、
/// 设超时、使能 stage0 系统复位。最后一写芯片可能在
/// 回响应前就复位，报错也算触发成功。
fn esp_watchdog_reset(rom: &mut EspRom,
                      port: &mut Box<dyn serialport::SerialPort>)
    -> Result<(), String> {
    const RTC_CNTL_WDTCONFIG0: u32 = 0x6000_8098;
    const RTC_CNTL_WDTCONFIG1: u32 = 0x6000_809C;
    const RTC_CNTL_WDTWPROTECT: u32 = 0x6000_80B0;
    const RTC_CNTL_OPTION1: u32 = 0x6000_812C;
    // GPIO0 高电平：全复位重采样时进 SPI 启动，不回下载模式
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(false);
    // 清强制下载启动位（update_reg：读-改-写，失败不拦）
    if let Ok(v) = rom.read_reg(port, RTC_CNTL_OPTION1) {
        let _ = rom.write_reg(port, RTC_CNTL_OPTION1, v & !1);
    }
    rom.write_reg(port, RTC_CNTL_WDTWPROTECT, 0x50D8_3AA1)?;
    rom.write_reg(port, RTC_CNTL_WDTCONFIG1, 2000)?;
    // 使能 WDT | stage0=系统复位 | 2us 超时刻度，立即触发
    let _ = rom.write_reg(port, RTC_CNTL_WDTCONFIG0,
                          (1 << 31) | (5 << 28) | (1 << 8) | 2);
    Ok(())
}

/// 经典自动复位电路（DTR->GPIO0、RTS->EN，均经三极管反相）
fn esp_reset_classic(port: &mut Box<dyn serialport::SerialPort>) {
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(true); // EN 拉低
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_data_terminal_ready(true); // GPIO0 拉低
    let _ = port.write_request_to_send(false); // EN 释放
    std::thread::sleep(Duration::from_millis(50));
    let _ = port.write_data_terminal_ready(false);
}

/// 原生 USB Serial/JTAG（ESP32-S3/C3/C6 直连 USB）复位时序
fn esp_reset_usb_jtag(port: &mut Box<dyn serialport::SerialPort>) {
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(false);
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_data_terminal_ready(true);
    let _ = port.write_request_to_send(false);
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(false);
}

fn esp_enter_download_mode(
    port_name: &str,
    port: &mut Option<Box<dyn serialport::SerialPort>>,
    rom: &mut EspRom,
) -> Result<(), String> {
    // 两种复位时序轮流试，每轮同步 3 次；原生 USB 板进
    // 下载模式时 COM 口可能消失重现，连接断了就重开再试
    for round in 0..4 {
        if port.is_none() {
            *port = Some(reopen_serial(port_name).map_err(|e| {
                format!("串口重连失败：{e}")
            })?);
        }
        let p = port.as_mut().unwrap();
        let _ = p.set_baud_rate(115200);
        let _ = p.set_timeout(Duration::from_millis(100));
        if round % 2 == 0 {
            esp_reset_usb_jtag(p);
        } else {
            esp_reset_classic(p);
        }
        std::thread::sleep(Duration::from_millis(200));
        let _ = p.clear(serialport::ClearBuffer::Input);
        rom.pending.clear();
        rom.frame.clear();
        rom.in_frame = false;
        rom.escaped = false;
        for _ in 0..3 {
            match rom.sync(p) {
                Ok(()) => return Ok(()),
                Err(e) if e.contains("串口读取失败")
                    || e.contains("串口写入失败") => {
                    *port = None; // 连接已断，外层重开
                    break;
                }
                Err(_) => {}
            }
        }
    }
    Err("ESP32 进不了下载模式：按住 BOOT 键、点按 RST、\
         松开 BOOT 后再点下载；确认端口选的是这块板".into())
}

/// ESP32 内置烧录：合并镜像（bootloader+分区表+内核）
/// 从 0x0 写入，ROM SLIP 协议，进度按真实写入字节。
fn esp_flash(port_name: &str,
             port: &mut Option<Box<dyn serialport::SerialPort>>,
             firmware: &[u8], tx: &Sender<DownloadEvent>)
    -> Result<String, String> {
    send_progress(tx, 38, "ESP32 进入下载模式");
    let mut rom = EspRom::new();
    esp_enter_download_mode(port_name, port, &mut rom)?;
    let p = port.as_mut().unwrap();
    // 不提速：ROM CHANGE_BAUDRATE 第二参数需旧波特率，
    // 填错会让后续命令无响应；USB CDC 提速无收益，
    // 115200 写修剪后的镜像足够快
    // 挂载 SPI Flash 并设参数（S3 等新芯片 ROM 必需）
    rom.command(p, ESP_CMD_SPI_ATTACH, &[0; 8], 0,
                Duration::from_secs(5))?;
    let total_size = ((firmware.len() as u32)
        .div_ceil(1024 * 1024) * 1024 * 1024).max(4 * 1024 * 1024);
    let mut params = Vec::new();
    for v in [0, total_size, 64 * 1024, 4 * 1024, 256, 0xFFFF] {
        params.extend_from_slice(&v.to_le_bytes());
    }
    rom.command(p, ESP_CMD_SPI_SET_PARAMS, &params, 0,
                Duration::from_secs(5))?;
    // 合并镜像尾部是 0xFF 填充（可达 4MB），修剪到扇区
    // 对齐的真实长度，擦除/写入都快得多
    let mut fw_len = firmware.len();
    while fw_len > 0 && firmware[fw_len - 1] == 0xFF {
        fw_len -= 1;
    }
    let fw_len = fw_len.div_ceil(4096) * 4096;
    let firmware = &firmware[..fw_len.min(firmware.len())];
    // FLASH_BEGIN 会擦除目标区，按大小给足超时
    let blocks = firmware.len().div_ceil(ESP_FLASH_BLOCK);
    let mut begin = Vec::new();
    for v in [firmware.len() as u32, blocks as u32,
              ESP_FLASH_BLOCK as u32, 0, 0] {
        begin.extend_from_slice(&v.to_le_bytes());
    }
    send_progress(tx, 40, "擦除并写入 ESP32-S3 内核固件");
    rom.command(p, ESP_CMD_FLASH_BEGIN, &begin, 0,
                Duration::from_secs(120))?;
    for seq in 0..blocks {
        let start = seq * ESP_FLASH_BLOCK;
        let end = (start + ESP_FLASH_BLOCK).min(firmware.len());
        let mut block = firmware[start..end].to_vec();
        block.resize(ESP_FLASH_BLOCK, 0xFF);
        let checksum = esp_flash_checksum(&block) as u32;
        let mut data = Vec::with_capacity(16 + ESP_FLASH_BLOCK);
        for v in [ESP_FLASH_BLOCK as u32, seq as u32, 0, 0] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        data.extend_from_slice(&block);
        rom.command(p, ESP_CMD_FLASH_DATA, &data, checksum,
                    Duration::from_secs(5)).map_err(|e| {
            format!("写入第 {}/{} 块失败：{e}", seq + 1, blocks)
        })?;
        let pct = 40 + ((seq + 1) * 35 / blocks) as u8;
        send_progress(tx, pct, format!(
            "写入 ESP32-S3 内核固件 {}/{} 字节", end, firmware.len()));
    }
    // FLASH_END 参数 1 = 烧完留在 ROM，不自行重启：参数 0
    // 重启时 GPIO0 电平不受控（残留置位的 DTR 把它拉低就
    // 进下载模式静默），且等 FLASH_END 响应的几秒里启动
    // 日志/READY 被 EspRom 当非 SLIP 字节全吞。留在 ROM
    // 拿到响应后走看门狗全复位进内核（见 esp_watchdog_reset：
    // USB Serial/JTAG 硬复位不重采样 GPIO0，是之前多版
    // 烧录成功却无响应的根因）。写寄存器失败（非 S3 ROM
    // 等）回退 reset_normal 硬复位，经典 UART 板照常。
    let _ = rom.command(p, ESP_CMD_FLASH_END,
                        &1u32.to_le_bytes(), 0,
                        Duration::from_secs(5));
    // 不关/重开串口：关开会翻转 DTR/RTS 把板子按在复位/
    // 下载模式。保持同一连接触发全复位；原生 USB 口消失
    // 时读会报错，后面的探测重试与发帧重试兜底
    let _ = port_name;
    if let Some(p) = port.as_mut() {
        if esp_watchdog_reset(&mut rom, p).is_err() {
            reset_normal(p);
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    Ok(format!("ESP32-S3 内核固件已烧录（{} 字节）", firmware.len()))
}

// ---------- STM32 串口 bootloader（AN3155） ----------

const STM32_ACK: u8 = 0x79;
const STM32_NACK: u8 = 0x1F;
const STM32_FLASH_ADDR: u32 = 0x0800_0000;

pub(crate) fn stm32_checksum(data: &[u8]) -> u8 {
    data.iter().fold(0u8, |acc, b| acc ^ b)
}

fn stm32_read_byte(port: &mut Box<dyn serialport::SerialPort>,
                   timeout: Duration) -> Result<u8, String> {
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 1];
    while Instant::now() < deadline {
        match port.read(&mut buf) {
            Ok(1) => return Ok(buf[0]),
            Ok(_) => std::thread::sleep(Duration::from_millis(2)),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(format!("串口读取失败：{e}")),
        }
    }
    Err("timeout".into())
}

fn stm32_wait_ack(port: &mut Box<dyn serialport::SerialPort>,
                  timeout: Duration, what: &str)
    -> Result<(), String> {
    // 跳过杂字节等 ACK/NACK
    let deadline = Instant::now() + timeout;
    loop {
        let remain = deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() {
            return Err(format!("STM32 bootloader {what}无响应"));
        }
        match stm32_read_byte(port, remain) {
            Ok(STM32_ACK) => return Ok(()),
            Ok(STM32_NACK) => return Err(
                format!("STM32 bootloader {what}被拒绝（NACK）")),
            Ok(_) => continue,
            Err(e) if e == "timeout" => return Err(
                format!("STM32 bootloader {what}无响应")),
            Err(e) => return Err(e),
        }
    }
}

fn stm32_command(port: &mut Box<dyn serialport::SerialPort>,
                 cmd: u8, what: &str) -> Result<(), String> {
    write_all(port, &[cmd, !cmd])?;
    stm32_wait_ack(port, Duration::from_secs(2), what)
}

fn stm32_send_addr(port: &mut Box<dyn serialport::SerialPort>,
                   addr: u32, what: &str) -> Result<(), String> {
    let bytes = addr.to_be_bytes();
    let mut data = bytes.to_vec();
    data.push(stm32_checksum(&bytes));
    write_all(port, &data)?;
    stm32_wait_ack(port, Duration::from_secs(2), what)
}

/// STM32 内置烧录：AN3155 串口 bootloader（115200 偶校验）。
/// 进 bootloader 需要 BOOT0 高电平复位：先试 DTR/RTS
/// （部分板子接了 BOOT0/NRST），不行就真报错让用户手动
/// 把 BOOT0 接高、按 RST。进度按真实写入字节。
fn stm32_flash(port_name: &str,
               port: &mut Option<Box<dyn serialport::SerialPort>>,
               firmware: &[u8], tx: &Sender<DownloadEvent>)
    -> Result<String, String> {
    if port.is_none() {
        *port = Some(reopen_serial(port_name)?);
    }
    let p = port.as_mut().unwrap();
    let result = stm32_flash_inner(p, firmware, tx);
    // 无论成败恢复串口参数，后续字节码走 115200 无校验
    let _ = p.set_parity(serialport::Parity::None);
    let _ = p.set_baud_rate(115200);
    let _ = p.write_data_terminal_ready(false);
    let _ = p.write_request_to_send(false);
    result
}

fn stm32_flash_inner(p: &mut Box<dyn serialport::SerialPort>,
                     firmware: &[u8], tx: &Sender<DownloadEvent>)
    -> Result<String, String> {
    send_progress(tx, 38, "STM32 进入串口 bootloader");
    let _ = p.set_baud_rate(115200);
    let _ = p.set_parity(serialport::Parity::Even);
    let _ = p.set_timeout(Duration::from_millis(100));
    // 试 DTR=BOOT0 高、RTS=NRST 复位（接了线的板子直接进）
    let _ = p.write_data_terminal_ready(true);
    let _ = p.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(100));
    let _ = p.write_request_to_send(false);
    std::thread::sleep(Duration::from_millis(200));
    let _ = p.clear(serialport::ClearBuffer::Input);
    let mut synced = false;
    for _ in 0..3 {
        write_all(p, &[0x7F])?;
        if stm32_wait_ack(p, Duration::from_millis(800),
                          "同步").is_ok() {
            synced = true;
            break;
        }
    }
    if !synced {
        return Err("STM32 进不了串口 bootloader：把 BOOT0 接高电平、\
            按 RST 后再点下载（烧完 BOOT0 接回低电平）；\
            确认串口接的是 USART1（PA9/PA10）".into());
    }
    // 整片擦除：F103 用 Erase(0x43) 0xFF 全擦；
    // 新芯片用 Extended Erase(0x44) 0xFFFF 全擦，先试后者
    send_progress(tx, 40, "擦除 STM32 Flash");
    let erased = (|| -> Result<(), String> {
        stm32_command(p, 0x44, "扩展擦除命令")?;
        write_all(p, &[0xFF, 0xFF, 0x00])?;
        stm32_wait_ack(p, Duration::from_secs(30), "整片擦除")
    })().or_else(|_| -> Result<(), String> {
        stm32_command(p, 0x43, "擦除命令")?;
        write_all(p, &[0xFF, 0x00])?;
        stm32_wait_ack(p, Duration::from_secs(30), "整片擦除")
    });
    erased?;
    // Write Memory(0x31)：每块最多 256 字节，4 字节对齐
    let chunks = firmware.len().div_ceil(256);
    for i in 0..chunks {
        let start = i * 256;
        let end = (start + 256).min(firmware.len());
        let mut block = firmware[start..end].to_vec();
        while block.len() % 4 != 0 { block.push(0xFF); }
        stm32_command(p, 0x31, "写命令")?;
        stm32_send_addr(p, STM32_FLASH_ADDR + start as u32,
                        "写地址")?;
        let mut data = Vec::with_capacity(block.len() + 2);
        data.push((block.len() - 1) as u8);
        data.extend_from_slice(&block);
        let checksum = stm32_checksum(&data);
        data.push(checksum);
        write_all(p, &data)?;
        stm32_wait_ack(p, Duration::from_secs(5), "写入")
            .map_err(|e| format!(
                "写入第 {}/{} 块失败：{e}", i + 1, chunks))?;
        let pct = 40 + ((i + 1) * 35 / chunks) as u8;
        send_progress(tx, pct, format!(
            "写入 STM32 内核固件 {}/{} 字节", end, firmware.len()));
    }
    // Go(0x21) 跳转到内核运行（BOOT0 还高着也不用再复位）
    stm32_command(p, 0x21, "跳转命令")?;
    stm32_send_addr(p, STM32_FLASH_ADDR, "跳转地址")?;
    Ok(format!("STM32 内核固件已烧录（{} 字节）", firmware.len()))
}
