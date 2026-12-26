//! ESP32 板端内核后端：积木编译为字节码，经串口发给
//! 板端内核（kernel/esp32，ESP-IDF 固件）解释执行。
//! 电脑端零工具链：内核固件第一次烧进板子后，下载
//! 程序只是传几 KB 字节码，完全离线。
//!
//! 协议帧：magic "RBK1" + u32 小端 payload 长度 +
//! payload + u16 CRC16-CCITT(payload)。payload =
//! u16 变量槽数 + 字节码。板端回行：RBK READY /
//! RBK OK / RBK OUT <输出> / RBK ERR <错误> / RBK DONE。
//! 指令集与 kernel/esp32/main/vm.c 的 opcode 一一对应，
//! 改一处必须同步另一处。

use crate::*;
use std::io::{Read, Write};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub(crate) mod op {
    pub(crate) const HALT: u8 = 0x00;
    pub(crate) const PUSH_NUM: u8 = 0x01; // + f64 小端
    pub(crate) const PUSH_STR: u8 = 0x02; // + u16 长度 + utf8
    pub(crate) const LOAD_VAR: u8 = 0x03; // + u16 槽号
    pub(crate) const STORE_VAR: u8 = 0x04;
    pub(crate) const ADD: u8 = 0x05;
    pub(crate) const SUB: u8 = 0x06;
    pub(crate) const MUL: u8 = 0x07;
    pub(crate) const DIV: u8 = 0x08;
    pub(crate) const MOD: u8 = 0x09;
    pub(crate) const EQ: u8 = 0x0A;
    pub(crate) const NE: u8 = 0x0B;
    pub(crate) const LT: u8 = 0x0C;
    pub(crate) const LE: u8 = 0x0D;
    pub(crate) const GT: u8 = 0x0E;
    pub(crate) const GE: u8 = 0x0F;
    pub(crate) const AND: u8 = 0x10;
    pub(crate) const OR: u8 = 0x11;
    pub(crate) const NOT: u8 = 0x12;
    pub(crate) const NEG: u8 = 0x13;
    pub(crate) const JMP: u8 = 0x14; // + u32 代码内偏移
    pub(crate) const JMP_IF_FALSE: u8 = 0x15;
    pub(crate) const PRINT: u8 = 0x16;
    pub(crate) const DELAY_MS: u8 = 0x17;
    pub(crate) const GPIO_MODE: u8 = 0x18; // 栈: pin, mode(0入1出2上拉3下拉)
    pub(crate) const GPIO_WRITE: u8 = 0x19; // 栈: pin, level
    pub(crate) const GPIO_READ: u8 = 0x1A; // 栈: pin -> level
    pub(crate) const PWM_WRITE: u8 = 0x1B; // 栈: pin, duty 0-255
    pub(crate) const LED_COLOR: u8 = 0x1C; // 栈: pin, r, g, b
    pub(crate) const LED_BRIGHTNESS: u8 = 0x1D; // 栈: pin, 0-255
    pub(crate) const LED_OFF: u8 = 0x1E; // 栈: pin
    pub(crate) const LED_ON: u8 = 0x1F; // 栈: pin
    pub(crate) const MILLIS: u8 = 0x20;
    pub(crate) const POP: u8 = 0x21;
    pub(crate) const RANDOM: u8 = 0x22; // 栈: lo, hi -> 值
}

pub(crate) fn crc16(data: &[u8]) -> u16 {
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

/// 字节码 payload 打成协议帧
pub(crate) fn kernel_frame(payload: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(payload.len() + 10);
    f.extend_from_slice(b"RBK1");
    f.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    f.extend_from_slice(payload);
    f.extend_from_slice(&crc16(payload).to_le_bytes());
    f
}

struct Compiler {
    code: Vec<u8>,
    vars: Vec<String>,
    errors: Vec<String>,
    // 循环上下文：(continue 目标, break 待回填位置列表)
    loops: Vec<(usize, Vec<usize>)>,
    repeat_counter: usize,
}

impl Compiler {
    fn var_slot(&mut self, name: &str) -> u16 {
        if let Some(i) = self.vars.iter().position(|v| v == name) {
            return i as u16;
        }
        self.vars.push(name.to_string());
        (self.vars.len() - 1) as u16
    }
    fn err(&mut self, block: &Block, msg: &str) {
        self.errors.push(format!("「{}」{}", block.label, msg));
    }
    fn emit(&mut self, opcode: u8) { self.code.push(opcode); }
    fn emit_num(&mut self, v: f64) {
        self.emit(op::PUSH_NUM);
        self.code.extend_from_slice(&v.to_le_bytes());
    }
    fn emit_str(&mut self, s: &str) {
        self.emit(op::PUSH_STR);
        self.code.extend_from_slice(&(s.len() as u16).to_le_bytes());
        self.code.extend_from_slice(s.as_bytes());
    }
    fn emit_jump(&mut self, opcode: u8) -> usize {
        self.emit(opcode);
        let at = self.code.len();
        self.code.extend_from_slice(&0u32.to_le_bytes());
        at
    }
    fn patch(&mut self, at: usize, target: usize) {
        self.code[at..at + 4]
            .copy_from_slice(&(target as u32).to_le_bytes());
    }

    /// 参数槽表达式：嵌入块优先，否则解析文本
    /// （数字/带引号文本/已定义变量），空值真报错
    fn param(&mut self, block: &Block, what: &str) {
        if let Some(input) = &block.input {
            self.expr(input);
            return;
        }
        self.text_value(block, &block.value, what);
    }
    fn text_value(&mut self, block: &Block, text: &str, what: &str) {
        let t = text.trim();
        if t.is_empty() {
            self.err(block, &format!("{what}未填写"));
            self.emit_num(0.0);
            return;
        }
        if let Some(n) = py_number_value(t) {
            self.emit_num(n);
            return;
        }
        if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
            || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
        {
            self.emit_str(&t[1..t.len() - 1]);
            return;
        }
        if t == "True" || t == "true" { self.emit_num(1.0); return; }
        if t == "False" || t == "false" { self.emit_num(0.0); return; }
        if self.vars.iter().any(|v| v == t) {
            let slot = self.var_slot(t);
            self.emit(op::LOAD_VAR);
            self.code.extend_from_slice(&slot.to_le_bytes());
            return;
        }
        self.err(block, &format!(
            "{what}「{t}」不是数字、文本或已定义变量"));
        self.emit_num(0.0);
    }

    /// 引脚文本：数字或 D 前缀；A 口在 ESP32 上无统一
    /// 编号，真报错不猜
    fn pin(&mut self, block: &Block, text: &str) {
        let t = text.trim();
        let num = t.strip_prefix('D').or_else(|| t.strip_prefix('d'))
            .unwrap_or(t);
        match num.parse::<i64>() {
            Ok(n) if (0..=48).contains(&n) => self.emit_num(n as f64),
            _ => {
                self.err(block, &format!(
                    "引脚「{t}」不是 ESP32 引脚号（填数字，如 8、48）"));
                self.emit_num(0.0);
            }
        }
    }

    fn expr(&mut self, block: &Block) {
        match block.kind.as_str() {
            "math_number" => self.text_value(block, &block.value, "数字"),
            "var_get" => {
                let slot = self.var_slot(block.var());
                self.emit(op::LOAD_VAR);
                self.code.extend_from_slice(&slot.to_le_bytes());
            }
            "logic_true" => self.emit_num(1.0),
            "logic_false" => self.emit_num(0.0),
            "text" => self.emit_str(block.value.trim()),
            "logic_not" => { self.side(block, true); self.emit(op::NOT); }
            "math_abs" | "math_floor" | "math_round" => {
                // 内核最小版无数学函数指令：绝对值用条件展开
                // 太绕，真报错点名，不假装支持
                self.err(block, "ESP32 内核暂不支持数学函数积木");
                self.emit_num(0.0);
            }
            "compare" | "logic_and" | "logic_or" | "logic_op"
            | "math_add" | "math_sub" | "math_mul" | "math_div"
            | "math_mod" | "math_arith" | "random" => {
                self.side(block, true);
                self.side(block, false);
                let opcode = match block.kind.as_str() {
                    "logic_and" => op::AND,
                    "logic_or" => op::OR,
                    "math_add" => op::ADD,
                    "math_sub" => op::SUB,
                    "math_mul" => op::MUL,
                    "math_div" => op::DIV,
                    "math_mod" => op::MOD,
                    "random" => op::RANDOM,
                    "compare" | "logic_op" => match block.value.trim() {
                        "==" | "=" => op::EQ,
                        "!=" | "≠" => op::NE,
                        "<" => op::LT,
                        "<=" | "≤" => op::LE,
                        ">" => op::GT,
                        ">=" | "≥" => op::GE,
                        other => {
                            self.err(block, &format!(
                                "比较符「{other}」内核不支持"));
                            op::EQ
                        }
                    },
                    _ => match block.value.trim() {
                        "+" => op::ADD, "-" => op::SUB,
                        "*" | "×" => op::MUL, "/" | "÷" => op::DIV,
                        "%" => op::MOD,
                        other => {
                            self.err(block, &format!(
                                "运算符「{other}」内核不支持"));
                            op::ADD
                        }
                    },
                };
                self.emit(opcode);
            }
            "hw_digital_read" => {
                self.pin(block, &block.left_text);
                self.emit(op::GPIO_READ);
            }
            "hw_millis" => self.emit(op::MILLIS),
            _ => {
                self.err(block, "ESP32 内核暂不支持这个积木");
                self.emit_num(0.0);
            }
        }
    }

    /// 双槽表达式的一侧：嵌入块优先，否则左/右文本
    fn side(&mut self, block: &Block, left: bool) {
        let input = if left { &block.input } else { &block.input2 };
        if let Some(input) = input {
            self.expr(input);
            return;
        }
        let text = if left { &block.left_text } else { &block.right_text };
        // 单槽块（logic_not 等）值在 value 里
        let text = if text.trim().is_empty() && left {
            &block.value
        } else { text };
        self.text_value(block, text, "参数");
    }

    fn chain(&mut self, mut cur: Option<&Block>) {
        while let Some(block) = cur {
            self.stmt(block);
            cur = block.next.as_deref();
        }
    }

    fn stmt(&mut self, block: &Block) {
        match block.kind.as_str() {
            "program_start" | "comment" => {}
            "repeat" => {
                // 次数存隐藏变量，只算一次
                self.repeat_counter += 1;
                let n = self.var_slot(&format!("\0rep{}", self.repeat_counter));
                let i = self.var_slot(&format!("\0idx{}", self.repeat_counter));
                self.param(block, "重复次数");
                self.emit(op::STORE_VAR);
                self.code.extend_from_slice(&n.to_le_bytes());
                self.emit_num(0.0);
                self.emit(op::STORE_VAR);
                self.code.extend_from_slice(&i.to_le_bytes());
                let start = self.code.len();
                self.emit(op::LOAD_VAR);
                self.code.extend_from_slice(&i.to_le_bytes());
                self.emit(op::LOAD_VAR);
                self.code.extend_from_slice(&n.to_le_bytes());
                self.emit(op::LT);
                let exit = self.emit_jump(op::JMP_IF_FALSE);
                self.loops.push((start, Vec::new()));
                self.chain(block.body.as_deref());
                // continue 跳到计数自增处
                let inc = self.code.len();
                if let Some((cont, _)) = self.loops.last_mut() {
                    *cont = inc;
                }
                self.emit(op::LOAD_VAR);
                self.code.extend_from_slice(&i.to_le_bytes());
                self.emit_num(1.0);
                self.emit(op::ADD);
                self.emit(op::STORE_VAR);
                self.code.extend_from_slice(&i.to_le_bytes());
                let back = self.emit_jump(op::JMP);
                self.patch(back, start);
                let end = self.code.len();
                self.patch(exit, end);
                if let Some((_, breaks)) = self.loops.pop() {
                    for b in breaks { self.patch(b, end); }
                }
            }
            "while" | "repeat_until" => {
                let start = self.code.len();
                self.param(block, "条件");
                self.emit(op::NOT); // 条件为真时停
                let exit = self.emit_jump(op::JMP_IF_FALSE);
                self.loops.push((start, Vec::new()));
                self.chain(block.body.as_deref());
                let back = self.emit_jump(op::JMP);
                self.patch(back, start);
                let end = self.code.len();
                self.patch(exit, end);
                if let Some((_, breaks)) = self.loops.pop() {
                    for b in breaks { self.patch(b, end); }
                }
            }
            "if" => {
                self.param(block, "条件");
                let exit = self.emit_jump(op::JMP_IF_FALSE);
                self.chain(block.body.as_deref());
                let end = self.code.len();
                self.patch(exit, end);
            }
            "if_else" => {
                self.param(block, "条件");
                let else_at = self.emit_jump(op::JMP_IF_FALSE);
                self.chain(block.body.as_deref());
                let end_at = self.emit_jump(op::JMP);
                let else_start = self.code.len();
                self.patch(else_at, else_start);
                // 否则分支里可能是 elif 链，按语句链编译
                self.chain(block.body2.as_deref());
                let end = self.code.len();
                self.patch(end_at, end);
            }
            "elif" => {
                self.param(block, "条件");
                let exit = self.emit_jump(op::JMP_IF_FALSE);
                self.chain(block.body.as_deref());
                let end = self.code.len();
                self.patch(exit, end);
            }
            "break" => {
                if self.loops.is_empty() {
                    self.err(block, "跳出循环只能放在循环里面");
                } else {
                    let at = self.emit_jump(op::JMP);
                    self.loops.last_mut().unwrap().1.push(at);
                }
            }
            "continue" => {
                match self.loops.last() {
                    Some((cont, _)) => {
                        let target = *cont;
                        let at = self.emit_jump(op::JMP);
                        self.patch(at, target);
                    }
                    None => self.err(block, "继续只能放在循环里面"),
                }
            }
            "time_wait" | "hw_delay_ms" => {
                self.param(block, "延时毫秒");
                self.emit(op::DELAY_MS);
            }
            "text_print" => {
                if block.input.is_some() {
                    self.param(block, "输出内容");
                } else {
                    let t = block.value.trim();
                    // 输出裸文本按字符串，数字/变量按值
                    if py_number_value(t).is_some()
                        || self.vars.iter().any(|v| v == t)
                        || t.starts_with('"') || t.starts_with('\'') {
                        self.text_value(block, t, "输出内容");
                    } else if t.is_empty() {
                        self.err(block, "输出内容未填写");
                        self.emit_str("");
                    } else {
                        self.emit_str(t);
                    }
                }
                self.emit(op::PRINT);
            }
            "var_set" => {
                self.param(block, "变量值");
                let slot = self.var_slot(block.var());
                self.emit(op::STORE_VAR);
                self.code.extend_from_slice(&slot.to_le_bytes());
            }
            "var_change" => {
                let slot = self.var_slot(block.var());
                self.emit(op::LOAD_VAR);
                self.code.extend_from_slice(&slot.to_le_bytes());
                self.param(block, "增加量");
                self.emit(op::ADD);
                self.emit(op::STORE_VAR);
                self.code.extend_from_slice(&slot.to_le_bytes());
            }
            "hw_pin_mode" => {
                self.pin(block, &block.left_text);
                let mode = match block.value.trim() {
                    "输入" | "input" => 0.0,
                    "输出" | "output" => 1.0,
                    "上拉输入" | "pullup" => 2.0,
                    "下拉输入" | "pulldown" => 3.0,
                    other => {
                        self.err(block, &format!(
                            "引脚模式「{other}」内核不支持"));
                        1.0
                    }
                };
                self.emit_num(mode);
                self.emit(op::GPIO_MODE);
            }
            "hw_digital_write" => {
                self.pin(block, &block.left_text);
                match block.value.trim() {
                    "高电平" | "high" | "1" => self.emit_num(1.0),
                    "低电平" | "low" | "0" => self.emit_num(0.0),
                    _ => self.param(block, "电平"),
                }
                self.emit(op::GPIO_WRITE);
            }
            "hw_pin_toggle" => {
                self.pin(block, &block.value);
                self.pin(block, &block.value);
                self.emit(op::GPIO_READ);
                self.emit(op::NOT);
                self.emit(op::GPIO_WRITE);
            }
            "hw_pwm_write" => {
                self.pin(block, &block.left_text);
                self.param(block, "PWM 值");
                self.emit(op::PWM_WRITE);
            }
            "ext_led_on" => {
                self.pin(block, &block.led_pin());
                self.emit(op::LED_ON);
            }
            "ext_led_off" => {
                self.pin(block, &block.led_pin());
                self.emit(op::LED_OFF);
            }
            "ext_led_color" => {
                self.pin(block, &block.led_pin());
                match parse_led_color_strict(&block.value) {
                    Some([r, g, b]) => {
                        self.emit_num(r as f64);
                        self.emit_num(g as f64);
                        self.emit_num(b as f64);
                    }
                    None => {
                        self.err(block, &format!(
                            "色值「{}」不是 #RRGGBB", block.value));
                        self.emit_num(255.0);
                        self.emit_num(0.0);
                        self.emit_num(0.0);
                    }
                }
                self.emit(op::LED_COLOR);
            }
            "ext_led_set_brightness" => {
                self.pin(block, &block.led_pin());
                self.param(block, "亮度");
                self.emit(op::LED_BRIGHTNESS);
            }
            _ => {
                self.err(block, "ESP32 内核暂不支持这个积木");
            }
        }
    }
}

/// 积木 -> 字节码 payload（u16 变量槽数 + 代码）。
/// 不支持的积木全部收集点名，不生成假程序。
pub(crate) fn kernel_compile(canvas: &[Block])
    -> Result<Vec<u8>, String> {
    let mut c = Compiler {
        code: Vec::new(), vars: Vec::new(),
        errors: Vec::new(), loops: Vec::new(), repeat_counter: 0,
    };
    // 有程序开始帽子只编它那条链，否则编所有顶层链
    let hat = canvas.iter().find(|b| b.kind == "program_start");
    match hat {
        Some(h) => c.chain(Some(h)),
        None => for b in canvas { c.chain(Some(b)); },
    }
    c.emit(op::HALT);
    if !c.errors.is_empty() {
        return Err(format!(
            "以下积木不能下载到 ESP32 内核：{}",
            c.errors.join("；")));
    }
    let mut payload = Vec::with_capacity(c.code.len() + 2);
    payload.extend_from_slice(&(c.vars.len() as u16).to_le_bytes());
    payload.extend_from_slice(&c.code);
    Ok(payload)
}

/// 内核固件烧录入口（占位，未实现）：固件由 CI 用
/// ESP-IDF 编译 kernel/esp32 后打包，烧录走 espflash
/// 串口协议。当前版本没有内置固件，点烧录真报错说明，
/// 不假装已烧录。
pub(crate) fn kernel_flash_firmware() -> Result<String, String> {
    Err("内核固件烧录尚未实现：固件需先由 CI 编译 \
         kernel/esp32 打包进软件，再用 espflash 协议烧录。\
         当前请用 ESP-IDF 手动烧录 kernel/esp32 工程一次，\
         之后下载程序走字节码，不用再烧。".into())
}

/// 串口发字节码帧，等板端回 RBK DONE/ERR。
/// 输出行经进度状态回传界面。
pub(crate) fn kernel_download(
    port_name: &str, baud: u32, payload: &[u8],
    tx: &Sender<DownloadEvent>,
    existing: Option<Box<dyn serialport::SerialPort>>,
) -> (Result<String, String>,
      Option<Box<dyn serialport::SerialPort>>, u32) {
    let mut port = match existing {
        Some(p) => p,
        None => match open_serial(port_name, baud) {
            Ok(p) => p,
            Err(e) => return (Err(e), None, baud),
        },
    };
    // 内核固定 115200，不跟随串口监视的波特率设置
    let _ = port.set_baud_rate(115200);
    let _ = port.set_timeout(Duration::from_millis(100));
    // 复位板子打断正在跑的程序，等内核重新就绪
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_request_to_send(false);
    std::thread::sleep(Duration::from_millis(500));
    send_progress(tx, 30, "发送字节码到 ESP32 内核");
    if let Err(e) = write_all(&mut port, &kernel_frame(payload)) {
        return (Err(e), Some(port), baud);
    }
    // 等执行完成：程序可能跑很久（循环延时），上限 60 秒，
    // 超时不算失败——程序可能还在板上跑，连接还给监视
    let start = Instant::now();
    let deadline = start + Duration::from_secs(60);
    let mut buf = String::new();
    let mut chunk = [0u8; 512];
    let mut got_ok = false;
    while Instant::now() < deadline {
        // 5 秒没收到 OK 就报错，不干等 60 秒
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
                            "ESP32 内核执行错误：{}", e.trim())),
                            Some(port), baud);
                    } else if line == "RBK DONE" {
                        return (Ok(format!(
                            "程序已下载到 ESP32 内核（字节码 {} 字节，执行完成）",
                            payload.len())), Some(port), baud);
                    }
                }
            }
            Ok(_) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) if serial_read_is_timeout(e.kind()) => {}
            Err(e) => return (Err(format!("串口读取失败：{e}")),
                              Some(port), baud),
        }
    }
    if got_ok {
        (Ok(format!("程序已下载到 ESP32 内核（字节码 {} 字节，板上执行中）",
                    payload.len())), Some(port), baud)
    } else {
        (Err(format!("ESP32 内核无响应：确认板子已烧内核固件、\
              端口和波特率（115200）正确；收到：{}", buf.trim())),
         Some(port), baud)
    }
}
