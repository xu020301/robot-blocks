//! RobotBlocks 全 Rust 原生版 v0.26
//! 积木三种形态：语句块（上下拼接）、C形块（内部嵌套）、表达式块（嵌入参数槽）。
//! egui 自研绘制，无网页、无 Blockly。

use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const BLOCK_H: f32 = 40.0;
const EXPR_H: f32 = 32.0;
const INDENT: f32 = 24.0;
const BOTTOM_BAR: f32 = 16.0;
const EMPTY_BODY_H: f32 = 36.0;
const SLOT_H: f32 = 28.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape { Statement, CBlock, Expr }

#[derive(Clone, Serialize, Deserialize, Debug)]
struct Block {
    kind: String,
    label: String,
    colour: [u8; 3],
    value: String,
    #[serde(default)]
    var_name: String, // 变量块绑定的变量名（var_set/var_change/var_get）
    x: f32,
    y: f32,
    next: Option<Box<Block>>,  // 下方拼接的语句链
    body: Option<Box<Block>>,  // C形块内部嵌套的语句链
    input: Option<Box<Block>>, // 参数槽里嵌入的表达式块（比较块为左值）
    #[serde(default)]
    input2: Option<Box<Block>>, // 比较块右值嵌入的表达式块
    #[serde(default)]
    left_text: String,  // 比较块左值文本（未嵌入表达式时）
    #[serde(default)]
    right_text: String, // 比较块右值文本（未嵌入表达式时）
}

impl Block {
    fn new(kind: &str, label: &str, colour: [u8; 3], value: &str) -> Self {
        Self { kind: kind.into(), label: label.into(), colour, value: value.into(),
               var_name: String::new(),
               x: 0.0, y: 0.0, next: None, body: None, input: None,
               input2: None, left_text: String::new(), right_text: String::new() }
    }
    fn var_block(kind: &str, label: String, colour: [u8; 3], value: &str, var: &str) -> Self {
        let mut b = Self::new(kind, &label, colour, value);
        b.var_name = var.into();
        b
    }
    /// 绑定的变量名；旧块为空时回退 A
    fn var(&self) -> &str {
        if self.var_name.is_empty() { "A" } else { &self.var_name }
    }
    /// 表达式显示文本：变量块标签已含变量名，不再拼 value，避免「变量 啊 啊」
    fn expr_text(&self) -> String {
        if self.kind == "compare" {
            format!("{} {} {}", self.left_text, self.cmp_op(), self.right_text)
        } else if self.kind == "math_number" {
            self.value.clone()
        } else if self.kind == "var_get" || self.value.is_empty() {
            self.label.clone()
        } else {
            format!("{} {}", self.label, self.value)
        }
    }
    fn shape(&self) -> Shape {
        match self.kind.as_str() {
            "repeat" | "if" | "while" | "module_def" => Shape::CBlock,
            "math_number" | "var_get" | "compare" | "ultrasonic" | "line_sensor"
            | "light_sensor" | "button_sensor" => Shape::Expr,
            _ => Shape::Statement,
        }
    }
    fn has_param(&self) -> bool {
        !matches!(self.kind.as_str(), "motor_stop" | "module_def" | "module_call")
    }
    fn text_w(text: &str) -> f32 {
        text.chars().map(|c| if c.is_ascii() { 8.0 } else { 15.0 }).sum()
    }
    fn slot_w(&self) -> f32 {
        match &self.input {
            Some(e) => e.width(),
            None => {
                // 输入框不能丢：空值也保留可见参数槽，条件槽更宽
                let min_w = if matches!(self.kind.as_str(), "if" | "while") {
                    110.0
                } else { 64.0 };
                (Self::text_w(&self.value) + 30.0).clamp(min_w, 170.0)
            }
        }
    }
    /// 前缀标签（输入框之前）：按 kind 归一化，保证顺序为 前缀【输入框】后缀，
    /// 如 等待【】毫秒、重复【】次、当【】时重复，旧积木标签也不会错位
    fn prefix_label(&self) -> String {
        match self.kind.as_str() {
            "time_wait" => "等待".into(),
            "repeat" => "重复".into(),
            "while" => "当".into(),
            "if" => "如果".into(),
            "text_print" => "输出".into(),
            "var_set" => format!("设 {} 为", self.var()),
            "var_change" => format!("{} 增加", self.var()),
            "var_get" => format!("变量 {}", self.var()),
            "module_def" => format!("定义 {}", self.var()),
            "module_call" => format!("调用 {}", self.var()),
            _ => self.label.clone(),
        }
    }
    fn slot_x(&self) -> f32 { 14.0 + Self::text_w(&self.prefix_label()) + 12.0 }
    fn header_w(&self) -> f32 {
        if self.has_param() {
            self.slot_x() + self.slot_w() + 10.0
                + if self.suffix().is_empty() { 0.0 }
                  else { Self::text_w(self.suffix()) + 8.0 }
        }
        else { Self::text_w(&self.prefix_label()) + 28.0 }
    }
    fn cmp_op(&self) -> &str {
        if self.value.trim().is_empty() { "<" } else { self.value.trim() }
    }
    fn cmp_slot_w(text: &str, input: &Option<Box<Block>>) -> f32 {
        match input {
            Some(e) => e.width().max(56.0),
            None => (Self::text_w(text) + 24.0).clamp(56.0, 120.0),
        }
    }
    fn cmp_left_w(&self) -> f32 { Self::cmp_slot_w(&self.left_text, &self.input) }
    fn cmp_right_w(&self) -> f32 { Self::cmp_slot_w(&self.right_text, &self.input2) }
    fn cmp_left_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(origin + egui::vec2(10.0, 2.0),
            egui::vec2(self.cmp_left_w(), EXPR_H - 4.0))
    }
    fn cmp_right_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(
            origin + egui::vec2(10.0 + self.cmp_left_w() + 40.0, 2.0),
            egui::vec2(self.cmp_right_w(), EXPR_H - 4.0))
    }
    fn suffix(&self) -> &'static str {
        match self.kind.as_str() {
            "time_wait" => "毫秒",
            "repeat" => "次",
            "while" => "时重复",
            _ => "",
        }
    }
    fn width(&self) -> f32 {
        if self.kind == "compare" {
            return 10.0 + self.cmp_left_w() + 40.0 + self.cmp_right_w() + 10.0;
        }
        match self.shape() {
            Shape::Expr => (Self::text_w(&self.expr_text()) + 30.0).max(76.0),
            Shape::Statement => self.header_w().max(140.0),
            Shape::CBlock => {
                let body_w = self.body.as_ref()
                    .map(|b| INDENT + b.chain_width() + 10.0)
                    .unwrap_or(INDENT + 150.0);
                self.header_w().max(body_w).max(180.0)
            }
        }
    }
    fn chain_width(&self) -> f32 {
        self.width().max(self.next.as_ref().map(|n| n.chain_width()).unwrap_or(0.0))
    }
    fn slot_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(
            origin + egui::vec2(self.slot_x(), (BLOCK_H - SLOT_H) / 2.0),
            egui::vec2(self.slot_w(), SLOT_H))
    }
    fn height(&self) -> f32 {
        match self.shape() {
            Shape::Expr => EXPR_H,
            Shape::Statement => BLOCK_H,
            Shape::CBlock => BLOCK_H
                + self.body.as_ref().map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H)
                + BOTTOM_BAR,
        }
    }
    fn chain_height(&self) -> f32 {
        self.height() + self.next.as_ref().map(|n| n.chain_height()).unwrap_or(0.0)
    }
    /// 参数槽代码：优先嵌入的表达式块，否则 value；空/不完整参数生成 None 占位
    fn param(&self) -> String {
        match &self.input {
            Some(e) => e.expr_code(),
            None => {
                let v = self.value.trim();
                if v.is_empty() { return "None".into(); }
                // if/while 条件不完整（如只有运算符、缺一侧）同样占位
                if matches!(self.kind.as_str(), "if" | "while") && !cond_complete(v) {
                    return "None".into();
                }
                v.to_string()
            }
        }
    }
    fn expr_code(&self) -> String {
        match self.kind.as_str() {
            "math_number" => {
                let v = self.value.trim();
                if v.is_empty() { "None".into() } else { v.to_string() }
            }
            "var_get" => self.var().to_string(),
            "compare" => {
                let l = match &self.input {
                    Some(e) => e.expr_code(),
                    None if self.left_text.trim().is_empty() => "None".into(),
                    None => self.left_text.trim().to_string(),
                };
                let r = match &self.input2 {
                    Some(e) => e.expr_code(),
                    None if self.right_text.trim().is_empty() => "None".into(),
                    None => self.right_text.trim().to_string(),
                };
                if l == "None" || r == "None" { "None".into() }
                else { format!("{l} {} {r}", self.cmp_op()) }
            }
            "ultrasonic" => "ultrasonic.distance()".into(),
            "line_sensor" => "line_sensor.read()".into(),
            "light_sensor" => "light_sensor.read()".into(),
            "button_sensor" => "button.is_pressed()".into(),
            _ => {
                let v = self.value.trim();
                if v.is_empty() { "None".into() } else { v.to_string() }
            }
        }
    }
    fn code(&self, indent: usize) -> String {
        let pad = "  ".repeat(indent);
        let mut out = String::new();
        match self.kind.as_str() {
            "repeat" => {
                out += &format!("{pad}for _ in range({}):\n", self.param());
                out += &self.body_code(indent);
            }
            "if" => {
                out += &format!("{pad}if {}:\n", self.param());
                out += &self.body_code(indent);
            }
            "while" => {
                out += &format!("{pad}while {}:\n", self.param());
                out += &self.body_code(indent);
            }
            "module_def" => {
                out += &format!("{pad}def {}():\n", self.var());
                out += &self.body_code(indent);
            }
            _ => {
                let p = self.param();
                let line = match self.kind.as_str() {
                    "motor_forward" => format!("car.forward({p})"),
                    "motor_backward" => format!("car.backward({p})"),
                    "motor_turn_left" => format!("car.turn_left({p})"),
                    "motor_turn_right" => format!("car.turn_right({p})"),
                    "motor_stop" => "car.stop()".into(),
                    "servo_angle" => format!("servo[0].angle({p})"),
                    "time_wait" => format!("time.sleep_ms({p})"),
                    "text_print" => format!("print({p})"),
                    "var_set" => format!("{} = {p}", self.var()),
                    "var_change" => format!("{} += {p}", self.var()),
                    "module_call" => format!("{}()", self.var()),
                    _ => format!("# {}", self.label),
                };
                out += &format!("{pad}{line}\n");
            }
        }
        if let Some(next) = &self.next {
            out += &next.code(indent);
        }
        out
    }
    fn body_code(&self, indent: usize) -> String {
        match &self.body {
            Some(b) => b.code(indent + 1),
            None => format!("{}pass\n", "  ".repeat(indent + 1)),
        }
    }
    /// 求表达式/参数的数值；变量未赋值返回 None（空值）
    fn eval_param(&self, vars: &HashMap<String, f64>) -> Option<f64> {
        match &self.input {
            Some(e) => e.eval_expr(vars),
            None => parse_val(&self.value, vars),
        }
    }
    fn eval_expr(&self, vars: &HashMap<String, f64>) -> Option<f64> {
        match self.kind.as_str() {
            "math_number" => self.value.parse().ok(),
            "var_get" => vars.get(self.var()).copied(),
            "compare" => self.eval_compare(vars)
                .map(|b| if b { 1.0 } else { 0.0 }),
            // 传感器模拟值（试运行标注）
            "ultrasonic" => Some(30.0),
            "line_sensor" => Some(0.0),
            "light_sensor" => Some(500.0),
            "button_sensor" => Some(0.0),
            _ => parse_val(&self.value, vars),
        }
    }
    /// 比较块求值：左右任一空值返回 None，真报错不当假
    fn eval_compare(&self, vars: &HashMap<String, f64>) -> Option<bool> {
        let lv = match &self.input {
            Some(e) => e.eval_expr(vars)?,
            None => parse_val(&self.left_text, vars)?,
        };
        let rv = match &self.input2 {
            Some(e) => e.eval_expr(vars)?,
            None => parse_val(&self.right_text, vars)?,
        };
        Some(match self.cmp_op() {
            "==" => lv == rv, "!=" => lv != rv,
            "<=" => lv <= rv, ">=" => lv >= rv,
            ">" => lv > rv, _ => lv < rv,
        })
    }
    /// 条件求值：空/不完整/空值返回 None，试运行据此真报错，不当假处理
    fn cond_opt(&self, vars: &HashMap<String, f64>) -> Option<bool> {
        match &self.input {
            Some(e) if e.kind == "compare" => e.eval_compare(vars),
            Some(e) => e.eval_expr(vars).map(|v| v != 0.0),
            None => eval_cond_opt(&self.value, vars),
        }
    }
    /// 试运行真执行：变量/循环/条件真跑，硬件调用模拟并标注
    fn run(&self, vars: &mut HashMap<String, f64>, out: &mut Vec<String>,
           modules: &HashMap<String, Block>, depth: usize) {
        match self.kind.as_str() {
            "repeat" => match self.eval_param(vars) {
                Some(v) => {
                    for _ in 0..(v as i64).max(0) {
                        if let Some(b) = &self.body { b.run(vars, out, modules, depth); }
                    }
                }
                None => out.push("错误：空值：重复次数未填写".into()),
            },
            "if" => match self.cond_opt(vars) {
                Some(true) => {
                    if let Some(b) = &self.body { b.run(vars, out, modules, depth); }
                }
                Some(false) => {}
                None => out.push("错误：空值：如果条件未填写完整".into()),
            },
            "while" => {
                let mut guard = 0;
                loop {
                    match self.cond_opt(vars) {
                        Some(true) if guard < 1000 => {
                            if let Some(b) = &self.body { b.run(vars, out, modules, depth); }
                            guard += 1;
                        }
                        Some(true) => {
                            out.push("错误：while 循环超过 1000 次，已停止（可能死循环）".into());
                            break;
                        }
                        Some(false) => break,
                        None => {
                            out.push("错误：空值：当循环条件未填写完整".into());
                            break;
                        }
                    }
                }
            }
            "module_def" => {} // 定义本身不执行，调用时才跑 body
            "module_call" => {
                if depth >= 50 {
                    out.push(format!("错误：模块 {} 递归调用过深，已停止", self.var()));
                } else if let Some(def) = modules.get(self.var()) {
                    if let Some(body) = &def.body {
                        body.run(vars, out, modules, depth + 1);
                    }
                } else {
                    out.push(format!("错误：模块 {} 未定义", self.var()));
                }
            }
            "motor_forward" | "motor_backward" | "motor_turn_left"
            | "motor_turn_right" | "servo_angle" | "time_wait" => {
                if self.eval_param(vars).is_none() {
                    out.push(format!("错误：空值：{}参数未填写", self.label));
                }
            }
            "motor_stop" => {}
            "text_print" => match self.eval_param(vars) {
                Some(v) => out.push(fmt_num(Some(v))),
                None => out.push("错误：空值：输出内容未填写或变量未赋值".into()),
            },
            "var_set" => {
                if let Some(v) = self.eval_param(vars) { vars.insert(self.var().to_string(), v); }
                else { out.push("错误：空值：赋值未填写或来源未赋值".into()); }
            }
            "var_change" => {
                match (vars.get(self.var()).copied(), self.eval_param(vars)) {
                    (Some(cur), Some(delta)) => {
                        vars.insert(self.var().to_string(), cur + delta);
                    }
                    _ => out.push(format!(
                        "错误：空值：变量 {} 未赋值或增加量未填写", self.var())),
                }
            }
            _ => {}
        }
        if let Some(next) = &self.next {
            next.run(vars, out, modules, depth);
        }
    }
    fn get_path(&self, path: &[u8]) -> Option<&Block> {
        if path.is_empty() { return Some(self); }
        match path[0] {
            0 => self.next.as_ref().and_then(|n| n.get_path(&path[1..])),
            1 => self.body.as_ref().and_then(|b| b.get_path(&path[1..])),
            2 => self.input.as_ref().and_then(|e| e.get_path(&path[1..])),
            3 => self.input2.as_ref().and_then(|e| e.get_path(&path[1..])),
            _ => None,
        }
    }
    fn get_mut_path(&mut self, path: &[u8]) -> Option<&mut Block> {
        if path.is_empty() { return Some(self); }
        match path[0] {
            0 => self.next.as_mut().and_then(|n| n.get_mut_path(&path[1..])),
            1 => self.body.as_mut().and_then(|b| b.get_mut_path(&path[1..])),
            2 => self.input.as_mut().and_then(|e| e.get_mut_path(&path[1..])),
            3 => self.input2.as_mut().and_then(|e| e.get_mut_path(&path[1..])),
            _ => None,
        }
    }
}

fn fmt_num(v: Option<f64>) -> String {
    match v {
        Some(n) if n.fract() == 0.0 => format!("{}", n as i64),
        Some(n) => format!("{n}"),
        None => "空值".into(),
    }
}
fn parse_val(s: &str, vars: &HashMap<String, f64>) -> Option<f64> {
    if let Ok(v) = s.trim().parse::<f64>() { return Some(v); }
    vars.get(s.trim()).copied()
}
/// 条件表达式是否完整：非空，且带运算符时左右两侧都非空
fn cond_complete(expr: &str) -> bool {
    let expr = expr.trim();
    if expr.is_empty() { return false; }
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((l, r)) = expr.split_once(op) {
            return !l.trim().is_empty() && !r.trim().is_empty();
        }
    }
    true
}
/// 条件求值：空/不完整/任一侧空值返回 None，不拿 0 冒充
fn eval_cond_opt(expr: &str, vars: &HashMap<String, f64>) -> Option<bool> {
    if !cond_complete(expr) { return None; }
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((l, r)) = expr.split_once(op) {
            let lv = parse_val(l, vars)?;
            let rv = parse_val(r, vars)?;
            return Some(match op {
                "==" => lv == rv, "!=" => lv != rv,
                "<=" => lv <= rv, ">=" => lv >= rv,
                "<" => lv < rv, _ => lv > rv,
            });
        }
    }
    parse_val(expr, vars).map(|v| v != 0.0)
}

/// 拆比较表达式为 (左, 运算符, 右)，无运算符时默认 <
fn split_compare(expr: &str) -> (String, String, String) {
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((l, r)) = expr.split_once(op) {
            return (l.trim().to_string(), op.to_string(), r.trim().to_string());
        }
    }
    (expr.trim().to_string(), "<".to_string(), String::new())
}
fn with_compare_op(expr: &str, op: &str) -> String {
    let (l, _, r) = split_compare(expr);
    match (l.is_empty(), r.is_empty()) {
        (true, true) => op.to_string(),
        (true, false) => format!("{op} {r}"),
        (false, true) => format!("{l} {op}"),
        (false, false) => format!("{l} {op} {r}"),
    }
}
/// 收集画布上所有模块定义（递归 next/body）
fn collect_modules(block: &Block, map: &mut HashMap<String, Block>) {
    if block.kind == "module_def" {
        map.insert(block.var().to_string(), block.clone());
    }
    if let Some(body) = &block.body { collect_modules(body, map); }
    if let Some(next) = &block.next { collect_modules(next, map); }
}

struct Section { title: &'static str, blocks: Vec<Block> }
struct Category { name: &'static str, colour: [u8; 3], sections: Vec<Section> }

fn categories() -> Vec<Category> {
    let m = [10,132,255]; let s = [100,210,255]; let l = [255,159,10];
    let r = [94,92,230]; let g = [48,209,88];
    vec![
        Category { name: "硬件", colour: m, sections: vec![] },
        Category { name: "感知", colour: s, sections: vec![] },
        Category { name: "逻辑", colour: l, sections: vec![
            Section { title: "条件判断", blocks: vec![
                Block::new("if", "如果", l, ""),
            ]},
            Section { title: "输出与等待", blocks: vec![
                Block::new("text_print", "输出", l, ""),
                Block::new("time_wait", "等待", l, ""),
            ]},
            // 「变量」节由变量列表动态生成（见子功能面板）
        ]},
        Category { name: "循环", colour: r, sections: vec![
            Section { title: "循环", blocks: vec![
                Block::new("repeat", "重复", r, ""),
                Block::new("while", "当", r, ""),
            ]},
        ]},
        Category { name: "数学", colour: g, sections: vec![
            Section { title: "数值与比较", blocks: vec![
                Block::new("math_number", "数字", g, "50"),
                Block::new("compare", "比较", g, "<"),
            ]},
        ]},
    ]
}

/// 某变量的三个积木：设为 / 增加 / 变量表达式
fn variable_blocks(name: &str) -> Vec<Block> {
    let v = [255,55,95];
    vec![
        Block::var_block("var_set", format!("设 {name} 为"), v, "", name),
        Block::var_block("var_change", format!("{name} 增加"), v, "", name),
        Block::var_block("var_get", format!("变量 {name}"), v, "", name),
    ]
}

/// 某模块的两个积木：定义（C形打包）/ 调用（语句）
fn module_blocks(name: &str) -> Vec<Block> {
    let c = [0, 168, 150];
    vec![
        Block::var_block("module_def", format!("定义 {name}"), c, "", name),
        Block::var_block("module_call", format!("调用 {name}"), c, "", name),
    ]
}

// ---------- 吸附目标收集 ----------
#[derive(Clone, Copy, PartialEq)]
enum SnapKind { Next, Body, Input, Input2 }
#[derive(Clone)]
struct SnapTarget { head: usize, path: Vec<u8>, kind: SnapKind, rect: egui::Rect }

/// 收集一个链上所有可吸附位置（画布坐标，未缩放）
fn collect_targets(block: &Block, origin: egui::Pos2, head: usize,
                   path: &mut Vec<u8>, out: &mut Vec<SnapTarget>) {
    // 比较块左右值槽
    if block.kind == "compare" {
        let mut lp = path.clone(); lp.push(2);
        out.push(SnapTarget { head, path: lp, kind: SnapKind::Input,
            rect: block.cmp_left_rect(origin) });
        let mut rp = path.clone(); rp.push(3);
        out.push(SnapTarget { head, path: rp, kind: SnapKind::Input2,
            rect: block.cmp_right_rect(origin) });
    }
    // 参数槽（语句/C形头部右侧）
    if block.shape() != Shape::Expr && block.has_param() {
        let slot = block.slot_rect(origin);
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Input, rect: slot });
    }
    // C形内部
    if block.shape() == Shape::CBlock {
        let inner_h = block.body.as_ref().map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H);
        let inner = egui::Rect::from_min_size(
            origin + egui::vec2(INDENT, BLOCK_H), egui::vec2(block.width() - INDENT, inner_h));
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Body, rect: inner });
        if let Some(body) = &block.body {
            path.push(1);
            collect_targets(body, origin + egui::vec2(INDENT, BLOCK_H), head, path, out);
            path.pop();
        }
    }
    if let Some(e) = &block.input {
        let eorigin = if block.kind == "compare" {
            block.cmp_left_rect(origin).min
        } else { block.slot_rect(origin).min };
        path.push(2);
        collect_targets(e, eorigin, head, path, out);
        path.pop();
    }
    if let Some(e) = &block.input2 {
        path.push(3);
        collect_targets(e, block.cmp_right_rect(origin).min, head, path, out);
        path.pop();
    }
    // 链尾底部（next）
    match &block.next {
        Some(next) => {
            path.push(0);
            collect_targets(next, origin + egui::vec2(0.0, block.height()), head, path, out);
            path.pop();
        }
        None => {
            if block.shape() != Shape::Expr {
                let tail = egui::Rect::from_min_size(
                    origin + egui::vec2(0.0, block.height() - 16.0),
                    egui::vec2(block.width(), 48.0));
                out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Next, rect: tail });
            }
        }
    }
}

fn append_next(block: &mut Block, new: Block) {
    if let Some(next) = &mut block.next {
        append_next(next, new);
    } else {
        block.next = Some(Box::new(new));
    }
}

/// 递归命中测试：返回被按下的具体子积木路径（0=next, 1=body, 2=input），
/// 深层优先（参数槽表达式 > C形内部 > 下方链 > 本体）。
/// origin/point 均为画布坐标（未缩放）。
fn hit_path(block: &Block, origin: egui::Pos2, point: egui::Pos2,
            path: &mut Vec<u8>) -> Option<Vec<u8>> {
    if block.kind == "compare" {
        if block.input.is_some() && block.cmp_left_rect(origin).contains(point) {
            let mut p = path.clone(); p.push(2); return Some(p);
        }
        if block.input2.is_some() && block.cmp_right_rect(origin).contains(point) {
            let mut p = path.clone(); p.push(3); return Some(p);
        }
    }
    if block.shape() != Shape::Expr && block.has_param() && block.input.is_some()
        && block.slot_rect(origin).contains(point) {
        let mut p = path.clone();
        p.push(2);
        return Some(p);
    }
    if block.shape() == Shape::CBlock {
        if let Some(body) = &block.body {
            path.push(1);
            let hit = hit_path(body, origin + egui::vec2(INDENT, BLOCK_H), point, path);
            path.pop();
            if hit.is_some() { return hit; }
        }
    }
    if let Some(next) = &block.next {
        path.push(0);
        let hit = hit_path(next, origin + egui::vec2(0.0, block.height()), point, path);
        path.pop();
        if hit.is_some() { return hit; }
    }
    if egui::Rect::from_min_size(origin, egui::vec2(block.width(), block.height()))
        .contains(point) {
        return Some(path.clone());
    }
    None
}

/// 递归查找被点击的可填参数槽：返回 (子积木路径, 字段)。
/// 语句/C形参数槽、比较块左右框、数字块本体都可直接点击填值；
/// 已嵌入表达式的槽不编辑文本（改去编辑嵌入块自身的槽）。
fn find_slot(block: &Block, origin: egui::Pos2, point: egui::Pos2,
             path: &mut Vec<u8>) -> Option<(Vec<u8>, EditField)> {
    // 先查子级（深层优先）
    if let Some(e) = &block.input {
        let eo = if block.kind == "compare" {
            block.cmp_left_rect(origin).min
        } else { block.slot_rect(origin).min };
        path.push(2);
        let hit = find_slot(e, eo, point, path);
        path.pop();
        if hit.is_some() { return hit; }
    }
    if let Some(e) = &block.input2 {
        path.push(3);
        let hit = find_slot(e, block.cmp_right_rect(origin).min, point, path);
        path.pop();
        if hit.is_some() { return hit; }
    }
    if block.shape() == Shape::CBlock {
        if let Some(body) = &block.body {
            path.push(1);
            let hit = find_slot(body, origin + egui::vec2(INDENT, BLOCK_H), point, path);
            path.pop();
            if hit.is_some() { return hit; }
        }
    }
    if let Some(next) = &block.next {
        path.push(0);
        let hit = find_slot(next, origin + egui::vec2(0.0, block.height()), point, path);
        path.pop();
        if hit.is_some() { return hit; }
    }
    // 本体槽
    if block.kind == "compare" {
        if block.input.is_none() && block.cmp_left_rect(origin).contains(point) {
            return Some((path.clone(), EditField::Left));
        }
        if block.input2.is_none() && block.cmp_right_rect(origin).contains(point) {
            return Some((path.clone(), EditField::Right));
        }
    } else if block.kind == "math_number" {
        if egui::Rect::from_min_size(origin,
            egui::vec2(block.width(), EXPR_H)).contains(point) {
            return Some((path.clone(), EditField::Value));
        }
    } else if block.shape() != Shape::Expr && block.has_param()
        && block.input.is_none() && block.slot_rect(origin).contains(point) {
        return Some((path.clone(), EditField::Value));
    }
    None
}

/// 沿路径计算子积木相对链头原点的偏移（画布坐标）
fn path_origin(block: &Block, path: &[u8]) -> egui::Pos2 {
    if path.is_empty() { return egui::Pos2::ZERO; }
    match path[0] {
        0 => match &block.next {
            Some(next) => egui::pos2(0.0, block.height())
                + path_origin(next, &path[1..]).to_vec2(),
            None => egui::Pos2::ZERO,
        },
        1 => match &block.body {
            Some(body) => egui::pos2(INDENT, BLOCK_H)
                + path_origin(body, &path[1..]).to_vec2(),
            None => egui::Pos2::ZERO,
        },
        3 => block.cmp_right_rect(egui::Pos2::ZERO).min
            + match &block.input2 {
                Some(e) => path_origin(e, &path[1..]).to_vec2(),
                None => egui::Vec2::ZERO,
            },
        _ => (if block.kind == "compare" {
                block.cmp_left_rect(egui::Pos2::ZERO).min
            } else { block.slot_rect(egui::Pos2::ZERO).min })
            + match &block.input {
                Some(e) => path_origin(e, &path[1..]).to_vec2(),
                None => egui::Vec2::ZERO,
            },
    }
}

// ---------- 绘制 ----------
// 组合式轮廓（圆角矩形+梯形凸口+凹口阴影），避免凹多边形填充问题
fn darken(c: [u8;3], f: f32) -> egui::Color32 {
    egui::Color32::from_rgb((c[0] as f32*f) as u8, (c[1] as f32*f) as u8, (c[2] as f32*f) as u8)
}
fn tab_points(origin: egui::Pos2, y: f32, zoom: f32) -> Vec<egui::Pos2> {
    vec![
        origin + egui::vec2(18.0*zoom, y),
        origin + egui::vec2(48.0*zoom, y),
        origin + egui::vec2(43.0*zoom, y + 7.0*zoom),
        origin + egui::vec2(23.0*zoom, y + 7.0*zoom),
    ]
}

// ---------- SVG 矢量积木轮廓（resvg 渲染 + 纹理缓存） ----------
type TexCache = HashMap<String, egui::TextureHandle>;

fn hex(c: [u8;3], f: f32) -> String {
    format!("#{:02x}{:02x}{:02x}", (c[0] as f32*f) as u8, (c[1] as f32*f) as u8, (c[2] as f32*f) as u8)
}

/// 生成积木轮廓 SVG：贝塞尔凹口/凸口，Scratch 风格
fn block_svg(block: &Block) -> (String, f32, f32) {
    let w = block.width();
    let fill = hex(block.colour, 1.0);
    let stroke = hex(block.colour, 0.68);
    let path = match block.shape() {
        Shape::Expr => {
            let h = EXPR_H;
            format!("M {r} 1 H {x} A {r} {r} 0 0 1 {x} {h1} H {r} A {r} {r} 0 0 1 {r} 1 Z",
                r = h/2.0, x = w - h/2.0, h1 = h - 1.0)
        }
        Shape::Statement => {
            let h = BLOCK_H;
            format!("M 9 1 H 20 L 25 7 H 45 L 50 1 H {wr} Q {w1} 1 {w1} 9 V {hb} \
                     Q {w1} {h1} {wr} {h1} H 50 L 45 {hp} H 25 L 20 {h1} H 9 \
                     Q 1 {h1} 1 {hb} V 9 Q 1 1 9 1 Z",
                wr = w - 9.0, w1 = w - 1.0, hb = h - 9.0, h1 = h - 1.0, hp = h + 5.0)
        }
        Shape::CBlock => {
            let inner = block.body.as_ref().map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H);
            let total = BLOCK_H + inner + BOTTOM_BAR;
            let y1 = BLOCK_H; let y2 = BLOCK_H + inner;
            format!("M 9 1 H 20 L 25 7 H 45 L 50 1 H {wr} Q {w1} 1 {w1} 9 V {y1a} \
                     Q {w1} {y1} {wr} {y1} H {ind} V {y2} H {wr} Q {w1} {y2} {w1} {y2b} \
                     V {tb} Q {w1} {t1} {wr} {t1} H 50 L 45 {tp} H 25 L 20 {t1} H 9 \
                     Q 1 {t1} 1 {tb} V 9 Q 1 1 9 1 Z",
                wr = w - 9.0, w1 = w - 1.0, y1a = y1 - 9.0, ind = INDENT + 4.0,
                y2b = y2 + 9.0, tb = total - 9.0, t1 = total - 1.0, tp = total + 5.0)
        }
    };
    let h = match block.shape() {
        Shape::Expr => EXPR_H,
        Shape::Statement => BLOCK_H + 6.0,
        Shape::CBlock => block.height() + 6.0,
    };
    (format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' \
               viewBox='0 0 {w} {h}'><path d='{path}' fill='{fill}' \
               stroke='{stroke}' stroke-width='1.4' stroke-linejoin='round'/></svg>"),
     w, h)
}

fn block_texture(ctx: &egui::Context, cache: &mut TexCache, block: &Block, zoom: f32)
    -> Option<(egui::TextureHandle, egui::Vec2)> {
    // 缩放量化到 0.25 档，动画/缩放过程命中缓存，不逐帧重渲染 SVG
    let scale = ((zoom * 2.0).clamp(0.5, 4.0) * 4.0).round() / 4.0;
    let key = format!("{:?}-{}x{}-{:?}-{:.2}", block.shape(),
        block.width() as i32, block.height() as i32, block.colour, scale);
    if let Some(t) = cache.get(&key) {
        return Some((t.clone(), t.size_vec2() / scale));
    }
    let (svg, w, h) = block_svg(block);
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&svg, &opt).ok()?;
    let pw = (w * scale).ceil() as u32;
    let ph = (h * scale).ceil() as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pw, ph)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = (((*c as u32) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([pw as usize, ph as usize], &rgba);
    let tex = ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
    let size = tex.size_vec2() / scale;
    cache.insert(key, tex.clone());
    Some((tex, size))
}

fn draw_block(ctx: &egui::Context, cache: &mut TexCache, painter: &egui::Painter,
              block: &Block, origin: egui::Pos2, zoom: f32) {
    if let Some(next) = &block.next {
        draw_block(ctx, cache, painter, next,
            origin + egui::vec2(0.0, block.height()*zoom), zoom);
    }
    if let Some((tex, size)) = block_texture(ctx, cache, block, zoom) {
        let rect = egui::Rect::from_min_size(origin, size * zoom);
        let uv = egui::Rect::from_min_max(egui::pos2(0.0,0.0), egui::pos2(1.0,1.0));
        painter.image(tex.id(), rect.translate(egui::vec2(2.0, 3.0)*zoom), uv,
            egui::Color32::from_rgba_unmultiplied(0,0,0,40));
        painter.image(tex.id(), rect, uv, egui::Color32::WHITE);
    }
    match block.shape() {
        Shape::Expr => {
            if block.kind == "compare" {
                // 三段：左值框 | 运算符 | 右值框
                for (rect0, text, input) in [
                    (block.cmp_left_rect(egui::Pos2::ZERO), &block.left_text, &block.input),
                    (block.cmp_right_rect(egui::Pos2::ZERO), &block.right_text, &block.input2),
                ] {
                    let slot = egui::Rect::from_min_size(
                        origin + rect0.min.to_vec2()*zoom, rect0.size()*zoom);
                    match input {
                        Some(e) => {
                            let ec = egui::Color32::from_rgb(
                                e.colour[0], e.colour[1], e.colour[2]);
                            painter.rect_filled(slot, SLOT_H*zoom/2.0, ec);
                            painter.rect_stroke(slot, SLOT_H*zoom/2.0,
                                egui::Stroke::new(1.2, darken(e.colour, 0.72)));
                            painter.text(slot.center(), egui::Align2::CENTER_CENTER,
                                e.expr_text(),
                                egui::FontId::proportional(13.0*zoom),
                                egui::Color32::WHITE);
                        }
                        None => {
                            painter.rect_filled(slot, SLOT_H*zoom/2.0,
                                egui::Color32::from_rgba_unmultiplied(0,0,0,55));
                            painter.text(slot.center(), egui::Align2::CENTER_CENTER,
                                text, egui::FontId::proportional(14.0*zoom),
                                egui::Color32::WHITE);
                        }
                    }
                }
                let op_center = origin + egui::vec2(
                    (10.0 + block.cmp_left_w() + 20.0)*zoom, EXPR_H*zoom/2.0);
                painter.text(op_center, egui::Align2::CENTER_CENTER, block.cmp_op(),
                    egui::FontId::proportional(15.0*zoom), egui::Color32::WHITE);
            } else {
                let rect = egui::Rect::from_min_size(origin,
                    egui::vec2(block.width()*zoom, EXPR_H*zoom));
                let text = block.expr_text();
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, text,
                    egui::FontId::proportional(14.0*zoom), egui::Color32::WHITE);
            }
        }
        Shape::Statement | Shape::CBlock => {
            painter.text(origin + egui::vec2(14.0*zoom, BLOCK_H*zoom/2.0),
                egui::Align2::LEFT_CENTER, block.prefix_label(),
                egui::FontId::proportional(15.0*zoom), egui::Color32::WHITE);
            if block.has_param() {
                let slot0 = block.slot_rect(egui::Pos2::ZERO);
                let slot = egui::Rect::from_min_size(
                    origin + slot0.min.to_vec2()*zoom, slot0.size()*zoom);
                match &block.input {
                    Some(e) => {
                        let ec = egui::Color32::from_rgb(e.colour[0], e.colour[1], e.colour[2]);
                        painter.rect_filled(slot, SLOT_H*zoom/2.0, ec);
                        painter.rect_stroke(slot, SLOT_H*zoom/2.0,
                            egui::Stroke::new(1.2, darken(e.colour, 0.72)));
                        let text = e.expr_text();
                        painter.text(slot.center(), egui::Align2::CENTER_CENTER, text,
                            egui::FontId::proportional(13.0*zoom), egui::Color32::WHITE);
                    }
                    None => {
                        painter.rect_filled(slot, SLOT_H*zoom/2.0,
                            egui::Color32::from_rgba_unmultiplied(0,0,0,55));
                        painter.rect_stroke(slot, SLOT_H*zoom/2.0,
                            egui::Stroke::new(1.0,
                                egui::Color32::from_rgba_unmultiplied(255,255,255,90)));
                        painter.text(slot.center(), egui::Align2::CENTER_CENTER, &block.value,
                            egui::FontId::proportional(14.0*zoom), egui::Color32::WHITE);
                    }
                }
            }
            if !block.suffix().is_empty() && block.has_param() {
                let sx = block.slot_x() + block.slot_w() + 6.0;
                painter.text(origin + egui::vec2(sx*zoom, BLOCK_H*zoom/2.0),
                    egui::Align2::LEFT_CENTER, block.suffix(),
                    egui::FontId::proportional(15.0*zoom), egui::Color32::WHITE);
            }
            if block.shape() == Shape::CBlock {
                match &block.body {
                    Some(body) => draw_block(ctx, cache, painter, body,
                        origin + egui::vec2(INDENT*zoom, BLOCK_H*zoom), zoom),
                    None => {}
                }
            }
        }
    }
}



// ---------- 弹簧动效工具 ----------
#[derive(Clone)]
struct Spring { value: f32, velocity: f32, target: f32 }
impl Spring {
    fn new(value: f32) -> Self { Self { value, velocity: 0.0, target: value } }
    fn step(&mut self, dt: f32) {
        // stiffness 280 / damping 18 / mass 0.3，子步积分保稳定
        let sub = 4;
        let h = dt.min(0.05) / sub as f32;
        for _ in 0..sub {
            let accel = ((self.target - self.value) * 280.0 - 18.0 * self.velocity) / 0.3;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
    }
    fn active(&self) -> bool {
        (self.value - self.target).abs() > 0.001 || self.velocity.abs() > 0.01
    }
}
fn ease_out_cubic(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); 1.0 - (1.0 - t).powi(3) }

/// 带按压反馈的按钮：悬停 1.03、按下 0.97，弹簧过渡
fn spring_button(ui: &mut egui::Ui, springs: &mut HashMap<String, Spring>,
                 label: &str, dt: f32) -> bool {
    let font = egui::FontId::proportional(14.0);
    let text_w = label.chars().map(|c| if (c as u32) > 127 { 14.0 } else { 8.0 }).sum::<f32>();
    let size = egui::vec2(text_w + 20.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let spring = springs.entry(label.to_string()).or_insert_with(|| Spring::new(1.0));
    spring.target = if resp.is_pointer_button_down_on() { 0.97 }
        else if resp.hovered() { 1.03 } else { 1.0 };
    spring.step(dt);
    let scale = spring.value;
    let draw = egui::Rect::from_center_size(rect.center(), size * scale);
    let painter = ui.painter();
    let fill = if ui.visuals().dark_mode {
        egui::Color32::from_rgb(58, 58, 62)
    } else {
        egui::Color32::from_rgb(232, 232, 236)
    };
    painter.rect_filled(draw, 8.0, fill);
    painter.text(draw.center(), egui::Align2::CENTER_CENTER, label, font,
        ui.visuals().text_color());
    resp.clicked()
}


/// 子功能面板分节标题 + 分割线
fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(title).size(12.0)
        .color(ui.visuals().weak_text_color()));
    ui.separator();
    ui.add_space(4.0);
}

enum FlyoutAction { None, Clicked, DragStarted(egui::Vec2) }

/// 面板里一块积木预览（错峰入场）：点击生成，或按住拖出生成
fn flyout_block(ui: &mut egui::Ui, ctx: &egui::Context, cache: &mut TexCache,
                b: &Block, bi: usize, now: f64, open_time: f64) -> FlyoutAction {
    let t = ((now - open_time) as f32 - bi as f32 * 0.04) / 0.22;
    let prog = ease_out_cubic(t);
    if prog < 1.0 { ctx.request_repaint(); }
    let scale = (212.0 / b.width()).min(0.92);
    let size = egui::vec2(b.width()*scale, b.height()*scale + 8.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect.expand(16.0));
    let offset = egui::vec2(-(1.0 - prog) * 28.0, (1.0 - prog) * 10.0);
    // 入场只做位移不改缩放，避免每帧纹理缓存失效重渲染 SVG（掉帧主因）
    draw_block(ctx, cache, &painter, b, rect.min + offset, scale);
    if resp.hovered() {
        painter.rect_stroke(rect.expand(2.0), 10.0,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(255,179,64)));
    }
    ui.add_space(8.0);
    if resp.drag_started() {
        // 抓取点在积木坐标系中的偏移，拖影/落点换算用
        let pointer = ctx.pointer_latest_pos().unwrap_or(rect.min);
        FlyoutAction::DragStarted((pointer - rect.min) / scale)
    } else if resp.clicked() {
        FlyoutAction::Clicked
    } else {
        FlyoutAction::None
    }
}

// ---------- 应用 ----------
struct App {
    cats: Vec<Category>,
    selected_cat: Option<usize>,
    canvas: Vec<Block>,
    output: Vec<String>,
    dark: bool,
    undo_stack: Vec<Vec<Block>>,
    term_input: String,
    tex_cache: TexCache,
    selected: Option<usize>,
    zoom: f32,
    pan: egui::Vec2,
    cat_springs: Vec<Spring>,
    flyout_spring: Spring,
    flyout_cat: Option<usize>,
    flyout_open_time: f64,
    snap_scale: Spring,
    snap_chain: Option<usize>,
    snap_flash: f32,
    press_springs: HashMap<String, Spring>,
    trash_spring: Spring,
    variables: Vec<String>,
    new_var_input: String,
    var_msg: String,
    theme_manual: bool,
    copy_msg: String,
    modules: Vec<String>,
    new_module_input: String,
    module_msg: String,
    flyout_drag: Option<(Block, egui::Vec2)>, // 面板拖出的积木 + 抓取偏移（积木坐标）
    detach_drag: Option<usize>, // 拆卸后手动跟随鼠标的独立链下标
    detach_grab: egui::Vec2,    // 抓取点相对拆卸链原点的偏移（画布坐标）
    // 右键菜单：(链下标, 子积木路径, 屏幕位置)
    context_menu: Option<(usize, Vec<u8>, egui::Pos2)>,
    canvas_rect: Option<egui::Rect>,
    drag_chain: Option<usize>, // 正在拖拽的链（松手判定删除/吸附，不依赖 drag_stopped）
    inline_edit: Option<InlineEdit>, // 点击参数槽的内联编辑
}

/// 内联编辑字段：普通参数 / 比较左值 / 比较右值
#[derive(Clone, Copy, PartialEq)]
enum EditField { Value, Left, Right }
struct InlineEdit {
    head: usize,
    path: Vec<u8>,
    field: EditField,
    text: String,
    focused: bool,
}

impl Default for App {
    fn default() -> Self {
        Self { cats: categories(), selected_cat: None, canvas: vec![],
               output: vec!["RobotBlocks v0.26 就绪".into()], dark: false,
               undo_stack: vec![], term_input: String::new(), tex_cache: HashMap::new(),
               selected: None, zoom: 1.0, pan: egui::Vec2::ZERO,
               cat_springs: vec![Spring::new(1.0); 5],
               flyout_spring: Spring::new(0.0), flyout_cat: None,
               flyout_open_time: 0.0, snap_scale: Spring::new(1.0),
               snap_chain: None, snap_flash: 0.0,
               press_springs: HashMap::new(), trash_spring: Spring::new(1.0),
               variables: vec!["A".into()], new_var_input: String::new(),
               var_msg: String::new(), theme_manual: false, copy_msg: String::new(),
               modules: vec![], new_module_input: String::new(),
               module_msg: String::new(), flyout_drag: None, canvas_rect: None,
               detach_drag: None, detach_grab: egui::Vec2::ZERO, context_menu: None,
               drag_chain: None, inline_edit: None }
    }
}

impl App {
    fn snapshot(&mut self) {
        self.undo_stack.push(self.canvas.clone());
        if self.undo_stack.len() > 100 { self.undo_stack.remove(0); }
    }
    fn generated_code(&self) -> String {
        let mut code = String::from("from robot import car, servo\nimport time\n\n");
        // 模块定义先生成，保证调用在定义之后
        for b in &self.canvas {
            if b.kind == "module_def" { code += &b.code(0); code += "\n"; }
        }
        for b in &self.canvas {
            if b.shape() != Shape::Expr && b.kind != "module_def" {
                code += &b.code(0);
            }
        }
        code
    }
    fn trial_run(&mut self) {
        let mut vars = HashMap::new();
        let blocks = self.canvas.clone();
        let mut modules = HashMap::new();
        for b in &blocks { collect_modules(b, &mut modules); }
        for b in &blocks {
            // module_def 本身不执行 body，但其下方拼接的 next 要正常跑
            if b.shape() != Shape::Expr {
                b.run(&mut vars, &mut self.output, &modules, 0);
            }
        }
        if self.output.is_empty() || !self.output.iter().any(|l| l.contains("错误")) {
            // 无报错不刷屏
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.theme_manual {
            if let Some(theme) = ctx.system_theme() {
                self.dark = theme == egui::Theme::Dark;
            }
        }
        ctx.set_visuals(if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
        let now = ctx.input(|i| i.time);
        self.flyout_spring.step(dt);
        self.snap_scale.step(dt);
        self.trash_spring.step(dt);
        if self.snap_flash > 0.0 { self.snap_flash = (self.snap_flash - dt * 6.0).max(0.0); }
        let animating = self.flyout_spring.active() || self.snap_scale.active()
            || self.trash_spring.active() || self.snap_flash > 0.0
            || self.cat_springs.iter().any(|sp| sp.active())
            || self.press_springs.values().any(|sp| sp.active());
        if animating { ctx.request_repaint(); }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
            if let Some(prev) = self.undo_stack.pop() { self.canvas = prev; }
        }

        // 顶栏：文件 / 设置 / 串口（试运行/撤回已移到右侧终端区）
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("RobotBlocks");
                ui.label("v0.26");
                ui.separator();
                ui.menu_button("文件", |ui| {
                    if ui.button("新建（未实现）").clicked() {
                        self.output.push("文件-新建：未实现（占位）".into());
                        ui.close_menu();
                    }
                    if ui.button("打开（未实现）").clicked() {
                        self.output.push("文件-打开：未实现（占位）".into());
                        ui.close_menu();
                    }
                    if ui.button("保存（未实现）").clicked() {
                        self.output.push("文件-保存：未实现（占位）".into());
                        ui.close_menu();
                    }
                });
                ui.menu_button("设置", |ui| {
                    let theme_label = if self.theme_manual {
                        if self.dark { "深色（手动）" } else { "浅色（手动）" }
                    } else if self.dark { "深色（跟随系统）" }
                    else { "浅色（跟随系统）" };
                    if ui.button(theme_label).clicked() {
                        self.dark = !self.dark;
                        self.theme_manual = true;
                    }
                    if self.theme_manual && ui.button("跟随系统").clicked() {
                        self.theme_manual = false;
                    }
                    ui.separator();
                    if ui.button("画布放大").clicked() {
                        self.zoom = (self.zoom * 1.15).min(2.5);
                    }
                    if ui.button("画布缩小").clicked() {
                        self.zoom = (self.zoom / 1.15).max(0.4);
                    }
                    if ui.button("画布复位").clicked() {
                        self.zoom = 1.0; self.pan = egui::Vec2::ZERO;
                    }
                });
                ui.menu_button("串口", |ui| {
                    if ui.button("连接串口（未实现）").clicked() {
                        self.output.push("串口-连接：未实现（占位）".into());
                        ui.close_menu();
                    }
                    if ui.button("选择端口（未实现）").clicked() {
                        self.output.push("串口-端口：未实现（占位）".into());
                        ui.close_menu();
                    }
                    if ui.button("下载程序（未实现）").clicked() {
                        self.output.push("串口-下载：未实现（占位）".into());
                        ui.close_menu();
                    }
                });
                if let Some(i) = self.selected {
                    if i < self.canvas.len() {
                        ui.separator();
                        if ui.button("复制积木").clicked() {
                            self.snapshot();
                            let mut copy = self.canvas[i].clone();
                            copy.x += 32.0; copy.y += 32.0;
                            self.canvas.push(copy);
                        }
                        if ui.button("删除积木").clicked() {
                            self.snapshot();
                            self.canvas.remove(i);
                            self.selected = None;
                        }
                        if self.selected.map(|j| j < self.canvas.len()).unwrap_or(false) {
                            let j = self.selected.unwrap();
                            if self.canvas[j].kind == "compare" {
                                // 比较块：左值 / 运算符下拉 / 右值
                                ui.label("左值:");
                                ui.add(egui::TextEdit::singleline(
                                    &mut self.canvas[j].left_text).desired_width(56.0));
                                let cur_op = self.canvas[j].cmp_op().to_string();
                                let mut chosen: Option<&str> = None;
                                egui::ComboBox::from_id_salt("compare_op")
                                    .selected_text(cur_op.clone()).width(64.0)
                                    .show_ui(ui, |ui| {
                                        for op in ["<", ">", "<=", ">=", "==", "!="] {
                                            if ui.selectable_label(op == cur_op, op)
                                                .clicked() { chosen = Some(op); }
                                        }
                                    });
                                if let Some(op) = chosen {
                                    self.canvas[j].value = op.to_string();
                                }
                                ui.label("右值:");
                                ui.add(egui::TextEdit::singleline(
                                    &mut self.canvas[j].right_text).desired_width(56.0));
                            } else {
                                ui.label("参数:");
                                let mut val = self.canvas[j].value.clone();
                                if ui.add(egui::TextEdit::singleline(&mut val)
                                    .desired_width(90.0)).changed() {
                                    self.canvas[j].value = val;
                                }
                                // 参数槽里嵌比较块时，运算符下拉改其 value
                                let nested_op = match &self.canvas[j].input {
                                    Some(e) if e.kind == "compare" =>
                                        Some(e.cmp_op().to_string()),
                                    _ => None,
                                };
                                if let Some(cur_op) = nested_op {
                                    let mut chosen: Option<&str> = None;
                                    ui.label("运算符:");
                                    egui::ComboBox::from_id_salt("compare_op2")
                                        .selected_text(cur_op.clone()).width(64.0)
                                        .show_ui(ui, |ui| {
                                            for op in ["<", ">", "<=", ">=", "==", "!="] {
                                                if ui.selectable_label(op == cur_op, op)
                                                    .clicked() { chosen = Some(op); }
                                            }
                                        });
                                    if let (Some(op), Some(e)) =
                                        (chosen, &mut self.canvas[j].input) {
                                        e.value = op.to_string();
                                    }
                                }
                            }
                        }
                    }
                }
            });
            ui.add_space(4.0);
        });

        // 右侧代码预览 + 输出 + 真终端
        egui::SidePanel::right("code").exact_width(350.0).resizable(false).show(ctx, |ui| {
            ui.add_space(6.0);
            ui.heading("代码预览");
            let code = self.generated_code();
            egui::ScrollArea::vertical().id_salt("code").max_height(300.0).stick_to_bottom(true).show(ui, |ui| {
                ui.monospace(&code);
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.heading("输出");
                if ui.small_button("复制全部").clicked() {
                    ctx.copy_text(self.output.join("\n"));
                    self.copy_msg = "已复制全部输出".into();
                }
                if !self.copy_msg.is_empty() {
                    ui.label(egui::RichText::new(&self.copy_msg).size(12.0)
                        .color(egui::Color32::from_rgb(52, 199, 89)));
                }
            });
            ui.label(egui::RichText::new("右键某一行复制该行").size(11.0)
                .color(ui.visuals().weak_text_color()));
            let mut copy_line: Option<String> = None;
            egui::ScrollArea::vertical().id_salt("out").max_height(240.0).stick_to_bottom(true).show(ui, |ui| {
                for line in &self.output {
                    let resp = ui.add(egui::Label::new(line)
                        .sense(egui::Sense::click()));
                    if resp.secondary_clicked() {
                        copy_line = Some(line.clone());
                    }
                }
            });
            if let Some(line) = copy_line {
                ctx.copy_text(line);
                self.copy_msg = "已复制该行".into();
            }
            ui.separator();
            ui.horizontal(|ui| {
                if spring_button(ui, &mut self.press_springs, "试运行", dt) {
                    self.trial_run();
                }
                if spring_button(ui, &mut self.press_springs, "撤回", dt) {
                    if let Some(prev) = self.undo_stack.pop() { self.canvas = prev; }
                }
                if spring_button(ui, &mut self.press_springs, "清空输出", dt) {
                    self.output.clear();
                }
            });
            ui.separator();
            ui.label("终端（系统命令）");
            // 常用快捷指令
            let shortcuts: [(&str, &str); 8] = [
                ("目录", "dir"), ("当前路径", "cd"), ("Cargo版本", "cargo --version"),
                ("Rust版本", "rustc --version"), ("Git状态", "git status"),
                ("Git同步", "git pull"), ("串口列表", "mode"),
                ("清屏", "__clear__"),
            ];
            let mut run_cmd: Option<String> = None;
            ui.horizontal_wrapped(|ui| {
                for (label, cmd) in shortcuts {
                    if ui.small_button(label).clicked() {
                        run_cmd = Some(cmd.to_string());
                    }
                }
            });
            let resp = ui.text_edit_singleline(&mut self.term_input);
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                run_cmd = Some(self.term_input.trim().to_string());
                self.term_input.clear();
            }
            if let Some(cmd) = run_cmd {
                if cmd == "__clear__" {
                    self.output.clear();
                } else if !cmd.is_empty() {
                    self.output.push(format!("> {cmd}"));
                    let result = if cfg!(windows) {
                        std::process::Command::new("cmd").args(["/C", &cmd]).output()
                    } else {
                        std::process::Command::new("sh").args(["-c", &cmd]).output()
                    };
                    match result {
                        Ok(o) => {
                            // Windows cmd 输出是 GBK 编码，按 GBK 解码防乱码
                            let decode = |b: &[u8]| -> String {
                                if cfg!(windows) {
                                    encoding_rs::GBK.decode(b).0.into_owned()
                                } else {
                                    String::from_utf8_lossy(b).into_owned()
                                }
                            };
                            let text = decode(&o.stdout) + &decode(&o.stderr);
                            for line in text.lines() { self.output.push(line.to_string()); }
                        }
                        Err(e) => self.output.push(format!("执行失败：{e}")),
                    }
                }
            }
        });

        // 左侧分类栏（信号灯）
        egui::SidePanel::left("cats").exact_width(116.0).resizable(false).show(ctx, |ui| {
            ui.add_space(8.0);
            let cat_list: Vec<(&'static str, [u8; 3])> =
                self.cats.iter().map(|c| (c.name, c.colour)).collect();
            for (i, (cat_name, cat_colour)) in cat_list.into_iter().enumerate() {
                let selected = self.selected_cat == Some(i);
                let colour = egui::Color32::from_rgb(cat_colour[0], cat_colour[1], cat_colour[2]);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(100.0, 50.0), egui::Sense::click());
                if i >= self.cat_springs.len() { self.cat_springs.resize(i + 1, Spring::new(1.0)); }
                self.cat_springs[i].target = if resp.is_pointer_button_down_on() { 0.97 }
                    else if selected { 1.06 } else if resp.hovered() { 1.03 } else { 1.0 };
                self.cat_springs[i].step(dt);
                let scale = self.cat_springs[i].value;
                let painter = ui.painter();
                let draw_rect = egui::Rect::from_center_size(rect.center(), rect.size() * scale);
                painter.rect_filled(draw_rect, 14.0, colour);
                let lamp_pos = egui::pos2(draw_rect.left()+12.0, draw_rect.center().y);
                if selected {
                    painter.circle_filled(lamp_pos, 11.0,
                        egui::Color32::from_rgba_unmultiplied(255,179,64,36));
                    painter.circle_filled(lamp_pos, 7.0,
                        egui::Color32::from_rgba_unmultiplied(255,179,64,64));
                }
                let lamp = if selected { egui::Color32::from_rgb(255,179,64) }
                    else { egui::Color32::from_rgba_unmultiplied(0,0,0,70) };
                painter.circle_filled(lamp_pos, 3.5, lamp);
                painter.text(draw_rect.center() + egui::vec2(8.0, 0.0),
                    egui::Align2::CENTER_CENTER, cat_name,
                    egui::FontId::proportional(16.0), egui::Color32::WHITE);
                let _ = cat_name;
                if resp.clicked() {
                    if selected {
                        self.selected_cat = None;
                        self.flyout_spring.target = 0.0;
                    } else {
                        self.selected_cat = Some(i);
                        self.flyout_cat = Some(i);
                        self.flyout_open_time = now;
                        if self.flyout_spring.value < 0.5 { self.flyout_spring.value = 0.35; }
                        self.flyout_spring.target = 1.0;
                    }
                }
                ui.add_space(8.0);
            }
        });

        // 子功能面板（固定大小，不随画布缩放；分节标题+分割线）
        if let Some(ci) = self.flyout_cat {
          if self.flyout_spring.value > 0.02 {
            let panel_w = 232.0 * self.flyout_spring.value.clamp(0.05, 1.05);
            let is_logic = self.cats[ci].name == "逻辑";
            // 先克隆要渲染的数据，避免借用冲突；动作收集后统一执行
            let sections: Vec<(&'static str, Vec<Block>)> = self.cats[ci].sections.iter()
                .map(|sec| (sec.title, sec.blocks.clone())).collect();
            let cat_name = self.cats[ci].name;
            let variables = self.variables.clone();
            let modules = self.modules.clone();
            let mut add_block: Option<Block> = None;
            let mut drag_block: Option<(Block, egui::Vec2)> = None;
            let mut create_var = false;
            let mut delete_var: Option<String> = None;
            let mut create_module = false;
            let mut delete_module: Option<String> = None;
            egui::SidePanel::left("flyout").exact_width(panel_w).resizable(false).show(ctx, |ui| {
                ui.add_space(6.0);
                ui.heading(cat_name);
                egui::ScrollArea::vertical().id_salt("flyout_scroll").show(ui, |ui| {
                    if sections.is_empty() && !is_logic {
                        ui.add_space(12.0);
                        ui.label("暂无功能");
                    }
                    let mut bi = 0usize;
                    for (title, blocks) in &sections {
                        section_header(ui, title);
                        for b in blocks {
                            match flyout_block(ui, ctx, &mut self.tex_cache, b,
                                            bi, now, self.flyout_open_time) {
                                FlyoutAction::Clicked => add_block = Some(b.clone()),
                                FlyoutAction::DragStarted(off) =>
                                    drag_block = Some((b.clone(), off)),
                                FlyoutAction::None => {}
                            }
                            bi += 1;
                        }
                    }
                    if is_logic {
                        section_header(ui, "变量");
                        ui.horizontal(|ui| {
                            let resp = ui.add(egui::TextEdit::singleline(
                                &mut self.new_var_input)
                                .hint_text("变量名").desired_width(110.0));
                            if ui.button("新建变量").clicked() { create_var = true; }
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                create_var = true;
                            }
                        });
                        if !self.var_msg.is_empty() {
                            ui.label(egui::RichText::new(&self.var_msg).size(12.0)
                                .color(egui::Color32::from_rgb(255, 149, 0)));
                        }
                        for name in &variables {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(name).strong());
                                if ui.small_button("删除").clicked() {
                                    delete_var = Some(name.clone());
                                }
                            });
                            for b in variable_blocks(name) {
                                match flyout_block(ui, ctx, &mut self.tex_cache, &b,
                                                bi, now, self.flyout_open_time) {
                                    FlyoutAction::Clicked => add_block = Some(b.clone()),
                                    FlyoutAction::DragStarted(off) =>
                                        drag_block = Some((b.clone(), off)),
                                    FlyoutAction::None => {}
                                }
                                bi += 1;
                            }
                        }
                        section_header(ui, "模块");
                        ui.label(egui::RichText::new(
                            "创建模块后把积木拖进定义块打包，再用调用块直接调用")
                            .size(11.0).color(ui.visuals().weak_text_color()));
                        ui.horizontal(|ui| {
                            let resp = ui.add(egui::TextEdit::singleline(
                                &mut self.new_module_input)
                                .hint_text("模块名").desired_width(110.0));
                            if ui.button("创建模块").clicked() { create_module = true; }
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                create_module = true;
                            }
                        });
                        if !self.module_msg.is_empty() {
                            ui.label(egui::RichText::new(&self.module_msg).size(12.0)
                                .color(egui::Color32::from_rgb(255, 149, 0)));
                        }
                        for name in &modules {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(name).strong());
                                if ui.small_button("删除").clicked() {
                                    delete_module = Some(name.clone());
                                }
                            });
                            for b in module_blocks(name) {
                                match flyout_block(ui, ctx, &mut self.tex_cache, &b,
                                                bi, now, self.flyout_open_time) {
                                    FlyoutAction::Clicked => add_block = Some(b.clone()),
                                    FlyoutAction::DragStarted(off) =>
                                        drag_block = Some((b.clone(), off)),
                                    FlyoutAction::None => {}
                                }
                                bi += 1;
                            }
                        }
                    }
                });
            });
            if let Some(d) = drag_block {
                self.flyout_drag = Some(d);
            }
            if let Some(b) = add_block {
                self.snapshot();
                let mut nb = b;
                nb.x = 60.0;
                nb.y = 60.0 + self.canvas.len() as f32 * 56.0;
                self.canvas.push(nb);
                self.selected = Some(self.canvas.len() - 1);
            }
            if create_var {
                let name = self.new_var_input.trim().to_string();
                let valid = !name.is_empty()
                    && !name.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true)
                    && name.chars().all(|c| c.is_alphanumeric() || c == '_');
                if !valid {
                    self.var_msg = "变量名不合法：不能以数字开头，只能用字母/数字/下划线".into();
                } else if self.variables.contains(&name) {
                    self.var_msg = format!("变量 {name} 已存在");
                } else {
                    self.variables.push(name.clone());
                    self.new_var_input.clear();
                    self.var_msg = format!("已新建变量 {name}");
                }
            }
            if create_module {
                let name = self.new_module_input.trim().to_string();
                let valid = !name.is_empty()
                    && !name.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true)
                    && name.chars().all(|c| c.is_alphanumeric() || c == '_');
                if !valid {
                    self.module_msg = "模块名不合法：不能以数字开头，只能用字母/数字/下划线".into();
                } else if self.modules.contains(&name) {
                    self.module_msg = format!("模块 {name} 已存在");
                } else {
                    self.modules.push(name.clone());
                    self.new_module_input.clear();
                    self.module_msg = format!("已创建模块 {name}，把积木拖进定义块打包");
                    // 自动把定义块放到画布，方便直接打包
                    self.snapshot();
                    let mut def = module_blocks(&name).into_iter().next().unwrap();
                    def.x = 60.0;
                    def.y = 60.0 + self.canvas.len() as f32 * 56.0;
                    self.canvas.push(def);
                    self.selected = Some(self.canvas.len() - 1);
                }
            }
            if let Some(name) = delete_module {
                self.modules.retain(|m| m != &name);
                self.module_msg = format!("已删除模块 {name}（画布上的定义/调用块需手动删除）");
            }
            if let Some(name) = delete_var {
                if self.variables.len() <= 1 {
                    self.var_msg = "至少保留一个变量".into();
                } else {
                    self.variables.retain(|v| v != &name);
                    self.var_msg = format!("已删除变量 {name}（画布上引用它的积木试运行会报空值）");
                }
            }
          }
        }

        // 中央画布
        egui::CentralPanel::default().show(ctx, |ui| {
            let (canvas_rect, bg_resp) = ui.allocate_exact_size(
                ui.available_size(), egui::Sense::click_and_drag());
            self.canvas_rect = Some(canvas_rect);
            let bg_pan = if bg_resp.dragged() { bg_resp.drag_delta() } else { egui::Vec2::ZERO };
            if bg_resp.clicked() { self.selected = None; }
            let scroll = ctx.input(|i| i.raw_scroll_delta.y);
            if scroll != 0.0 && ui.rect_contains_pointer(canvas_rect) {
                self.zoom = (self.zoom * (1.0 + scroll * 0.001)).clamp(0.4, 2.5);
            }
            let painter = ui.painter_at(canvas_rect);
            // 网格
            let step = 24.0 * self.zoom;
            let grid = if self.dark { egui::Color32::from_rgba_unmultiplied(255,255,255,18) }
                else { egui::Color32::from_rgba_unmultiplied(0,0,0,16) };
            let mut gx = canvas_rect.left() + self.pan.x.rem_euclid(step);
            while gx < canvas_rect.right() {
                painter.line_segment([egui::pos2(gx, canvas_rect.top()),
                    egui::pos2(gx, canvas_rect.bottom())], egui::Stroke::new(1.0, grid));
                gx += step;
            }
            let mut gy = canvas_rect.top() + self.pan.y.rem_euclid(step);
            while gy < canvas_rect.bottom() {
                painter.line_segment([egui::pos2(canvas_rect.left(), gy),
                    egui::pos2(canvas_rect.right(), gy)], egui::Stroke::new(1.0, grid));
                gy += step;
            }
            // 垃圾桶
            let trash_base = egui::Rect::from_min_size(
                egui::pos2(canvas_rect.right() - 68.0, canvas_rect.bottom() - 68.0),
                egui::vec2(54.0, 54.0));
            let pointer_down = ctx.input(|i| i.pointer.primary_down());
            // 删除判定与显示大小完全一致：固定 54x54，不放大、不外扩
            let trash_rect = trash_base;
            let near_trash = pointer_down && ctx.pointer_latest_pos()
                .map(|p| trash_rect.contains(p)).unwrap_or(false);
            if near_trash {
                painter.circle_filled(trash_rect.center(), 44.0,
                    egui::Color32::from_rgba_unmultiplied(255, 59, 48, 36));
            }
            let trash_alpha = if near_trash { 130 } else { 45 };
            painter.rect_filled(trash_rect, 14.0,
                egui::Color32::from_rgba_unmultiplied(255, 59, 48, trash_alpha));
            painter.text(trash_rect.center(), egui::Align2::CENTER_CENTER, "删除",
                egui::FontId::proportional(20.0), egui::Color32::WHITE);

            // 先收集动作，遍历后执行（避免借用冲突）
            enum Action { Delete(usize), Snap(usize, SnapTarget) }
            let mut action: Option<Action> = None;
            let mut any_block_dragged = false;
            let mut dragging: Option<usize> = None;
            // 拆卸请求：(链下标, 子积木路径, 子积木画布原点, 抓取偏移)
            let mut detach_req: Option<(usize, Vec<u8>, egui::Pos2, egui::Vec2)> = None;
            let zoom = self.zoom;
            let pan = self.pan;
            if self.detach_drag.is_some() {
                any_block_dragged = true;
                dragging = self.detach_drag;
            }
            for i in 0..self.canvas.len() {
                let (bx, by, bw, bh) = {
                    let b = &self.canvas[i];
                    (b.x, b.y, b.chain_width(), b.chain_height())
                };
                let pos = canvas_rect.min + pan + egui::vec2(bx, by) * zoom;
                let rect = egui::Rect::from_min_size(pos, egui::vec2(bw * zoom, bh * zoom));
                let resp = ui.interact(rect, egui::Id::new(("block", i)),
                    egui::Sense::click_and_drag());
                if self.detach_drag.is_none() && (resp.clicked() || resp.drag_started()) {
                    self.selected = Some(i);
                }
                // 点击参数槽直接内联填值（比较左右框、数字块同样）
                if self.detach_drag.is_none() && resp.clicked() {
                    if let Some(press) = ctx.pointer_latest_pos() {
                        let point = ((press - canvas_rect.min - pan) / zoom).to_pos2();
                        if let Some((path, field)) = find_slot(&self.canvas[i],
                            egui::pos2(bx, by), point, &mut Vec::new()) {
                            if let Some(b) = self.canvas[i].get_path(&path) {
                                let text = match field {
                                    EditField::Value => b.value.clone(),
                                    EditField::Left => b.left_text.clone(),
                                    EditField::Right => b.right_text.clone(),
                                };
                                self.inline_edit = Some(InlineEdit {
                                    head: i, path, field, text, focused: false });
                                self.context_menu = None;
                            }
                        }
                    }
                }
                if self.detach_drag.is_none() && resp.drag_started() {
                    // 按下位置命中非头部子积木 -> 拆卸其及后续链
                    let press = ctx.input(|inp| inp.pointer.press_origin())
                        .or_else(|| ctx.pointer_latest_pos());
                    if let Some(press) = press {
                        let point = ((press - canvas_rect.min - pan) / zoom).to_pos2();
                        if let Some(path) = hit_path(&self.canvas[i],
                            egui::pos2(bx, by), point, &mut Vec::new()) {
                            if !path.is_empty() {
                                let sub = egui::pos2(bx, by)
                                    + path_origin(&self.canvas[i], &path).to_vec2();
                                detach_req = Some((i, path, sub, point - sub));
                            }
                        }
                    }
                }
                if self.detach_drag.is_none() && detach_req.is_none()
                    && (resp.drag_started() || resp.dragged()) {
                    dragging = Some(i);
                    self.drag_chain = Some(i);
                }
                if self.detach_drag.is_none() && detach_req.is_none() && resp.dragged() {
                    any_block_dragged = true;
                    self.canvas[i].x += resp.drag_delta().x / zoom;
                    self.canvas[i].y += resp.drag_delta().y / zoom;
                }
                if resp.secondary_clicked() && self.detach_drag.is_none() {
                    // 右键弹出功能菜单（不再直接删除）
                    if let Some(press) = ctx.pointer_latest_pos() {
                        let point = ((press - canvas_rect.min - pan) / zoom).to_pos2();
                        let path = hit_path(&self.canvas[i],
                            egui::pos2(bx, by), point, &mut Vec::new())
                            .unwrap_or_default();
                        self.selected = Some(i);
                        self.context_menu = Some((i, path, press));
                    }
                }
                if self.detach_drag.is_none() && self.drag_chain == Some(i)
                    && (resp.drag_stopped()
                        || ctx.input(|inp| inp.pointer.primary_released())) {
                    self.drag_chain = None;
                    if let Some(p) = ctx.pointer_latest_pos() {
                        if trash_rect.contains(p) {
                            action = Some(Action::Delete(i));
                        } else {
                            // 吸附判定（画布坐标）
                            let drag_shape = self.canvas[i].shape();
                            let drag_pos = egui::pos2(self.canvas[i].x, self.canvas[i].y);
                            let mut targets = Vec::new();
                            for (j, head) in self.canvas.iter().enumerate() {
                                if j == i { continue; }
                                collect_targets(head, egui::pos2(head.x, head.y),
                                                j, &mut Vec::new(), &mut targets);
                            }
                            // 优先级：表达式→参数槽；语句→C形内部；语句→链尾
                            let want: &[SnapKind] = if drag_shape == Shape::Expr {
                                &[SnapKind::Input, SnapKind::Input2]
                            } else {
                                &[SnapKind::Body, SnapKind::Next]
                            };
                            for kind in want {
                                if let Some(t) = targets.iter()
                                    .find(|t| t.kind == *kind
                                        && t.rect.expand(24.0).contains(drag_pos))
                                    .cloned() {
                                    action = Some(Action::Snap(i, t));
                                    break;
                                }
                            }
                        }
                    }
                }
                let _ = (pos, rect, bw, bh);
            }
            // 执行拆卸：子积木及后续链脱离父链，成为独立链手动跟随鼠标
            if let Some((head, path, sub, grab)) = detach_req.take() {
                self.snapshot();
                let (parent_path, last) = path.split_at(path.len() - 1);
                let taken = self.canvas[head].get_mut_path(parent_path).and_then(|parent| {
                    match last[0] {
                        0 => parent.next.take(),
                        1 => parent.body.take(),
                        3 => parent.input2.take(),
                        _ => parent.input.take(),
                    }
                });
                if let Some(mut block) = taken {
                    block.x = sub.x;
                    block.y = sub.y;
                    self.canvas.push(*block);
                    let idx = self.canvas.len() - 1;
                    self.selected = Some(idx);
                    self.detach_drag = Some(idx);
                    self.detach_grab = grab;
                    dragging = Some(idx);
                    any_block_dragged = true;
                    self.context_menu = None;
                }
            }
            // 拆卸链手动跟随；松手时判定垃圾桶/重新吸附/独立放置
            if let Some(idx) = self.detach_drag {
                if idx < self.canvas.len() {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        let point = ((pointer - canvas_rect.min - pan) / zoom).to_pos2();
                        self.canvas[idx].x = point.x - self.detach_grab.x;
                        self.canvas[idx].y = point.y - self.detach_grab.y;
                    }
                    ctx.request_repaint();
                    if ctx.input(|inp| inp.pointer.primary_released()) {
                        self.detach_drag = None;
                        if let Some(pointer) = ctx.pointer_latest_pos() {
                            if trash_rect.contains(pointer) {
                                action = Some(Action::Delete(idx));
                            } else {
                                let drag_shape = self.canvas[idx].shape();
                                let drag_pos = egui::pos2(
                                    self.canvas[idx].x, self.canvas[idx].y);
                                let mut targets = Vec::new();
                                for (j, head) in self.canvas.iter().enumerate() {
                                    if j == idx { continue; }
                                    collect_targets(head, egui::pos2(head.x, head.y),
                                                    j, &mut Vec::new(), &mut targets);
                                }
                                let want: &[SnapKind] = if drag_shape == Shape::Expr {
                                    &[SnapKind::Input, SnapKind::Input2]
                                } else {
                                    &[SnapKind::Body, SnapKind::Next]
                                };
                                for kind in want {
                                    if let Some(t) = targets.iter()
                                        .find(|t| t.kind == *kind
                                            && t.rect.expand(24.0).contains(drag_pos))
                                        .cloned() {
                                        action = Some(Action::Snap(idx, t));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                } else {
                    self.detach_drag = None;
                }
            }
            // 绘制顺序：拖拽中的链最后画，置于顶层不被遮挡
            let mut order: Vec<usize> = (0..self.canvas.len()).collect();
            if let Some(d) = dragging {
                order.retain(|&i| i != d);
                order.push(d);
            }
            for i in order {
                if Some(i) == dragging { continue; } // 拖拽链单独顶层绘制
                let (bx, by, bw, bh) = {
                    let b = &self.canvas[i];
                    (b.x, b.y, b.chain_width(), b.chain_height())
                };
                let pos = canvas_rect.min + pan + egui::vec2(bx, by) * zoom;
                let rect = egui::Rect::from_min_size(pos, egui::vec2(bw * zoom, bh * zoom));
                let block_clone = self.canvas[i].clone();
                let chain_scale = if self.snap_chain == Some(i) {
                    self.snap_scale.value
                } else { 1.0 };
                let draw_pos = pos - egui::vec2(bw, bh) * zoom * (chain_scale - 1.0) / 2.0;
                draw_block(ctx, &mut self.tex_cache, &painter, &block_clone,
                    draw_pos, zoom * chain_scale);
                if self.snap_chain == Some(i) && self.snap_flash > 0.0 {
                    painter.rect_stroke(rect.expand(5.0), 14.0, egui::Stroke::new(2.5,
                        egui::Color32::from_rgba_unmultiplied(255, 214, 100,
                            (self.snap_flash * 200.0) as u8)));
                }
                if self.selected == Some(i) {
                    painter.rect_stroke(rect.expand(3.0), 12.0,
                        egui::Stroke::new(3.0, egui::Color32::from_rgb(255, 179, 64)));
                }
            }

            // 拖拽中的链用 Foreground 图层绘制，永远置顶（包括拖向删除区时）
            if let Some(d) = dragging {
                if d < self.canvas.len() {
                    let fg = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Foreground, egui::Id::new("drag_top")));
                    let b = self.canvas[d].clone();
                    let pos = canvas_rect.min + pan
                        + egui::vec2(b.x, b.y) * zoom;
                    draw_block(ctx, &mut self.tex_cache, &fg, &b, pos, zoom);
                    let rect = egui::Rect::from_min_size(pos,
                        egui::vec2(b.chain_width() * zoom, b.chain_height() * zoom));
                    fg.rect_stroke(rect.expand(3.0), 12.0,
                        egui::Stroke::new(3.0, egui::Color32::from_rgb(255, 179, 64)));
                }
            }
            if !any_block_dragged && self.flyout_drag.is_none() { self.pan += bg_pan; }
            match action {
                Some(Action::Delete(i)) => {
                    self.snapshot();
                    self.canvas.remove(i);
                    self.selected = None;
                }
                Some(Action::Snap(drag, target)) => {
                    self.snapshot();
                    let dragged = self.canvas.remove(drag);
                    let t = if drag < target.head { target.head - 1 } else { target.head };
                    let mut evicted: Option<Block> = None;
                    // 比较块左右槽的 target.path 末尾带 2/3，host 应为比较块本身
                    let host_path: &[u8] = match target.kind {
                        SnapKind::Input2 => &target.path[..target.path.len() - 1],
                        SnapKind::Input
                            if target.path.last() == Some(&2)
                                && self.canvas[t].get_path(
                                    &target.path[..target.path.len() - 1])
                                    .map(|b| b.kind == "compare").unwrap_or(false) =>
                            &target.path[..target.path.len() - 1],
                        _ => &target.path,
                    };
                    if let Some(host) = self.canvas[t].get_mut_path(host_path) {
                        match target.kind {
                            SnapKind::Next => append_next(host, dragged),
                            SnapKind::Body => match &mut host.body {
                                Some(body) => append_next(body, dragged),
                                None => host.body = Some(Box::new(dragged)),
                            },
                            SnapKind::Input => {
                                // 比较块左槽 target.path 末尾为 2，host 已定位到比较块
                                evicted = host.input.take().map(|b| *b);
                                host.input = Some(Box::new(dragged));
                            }
                            SnapKind::Input2 => {
                                evicted = host.input2.take().map(|b| *b);
                                host.input2 = Some(Box::new(dragged));
                            }
                        }
                    }
                    if let Some(mut old) = evicted {
                        old.x = self.canvas[t].x + self.canvas[t].width() + 24.0;
                        old.y = self.canvas[t].y;
                        self.canvas.push(old);
                    }
                    self.selected = Some(t);
                    self.snap_chain = Some(t);
                    self.snap_scale.value = 1.0;
                    self.snap_scale.velocity = 1.35;
                    self.snap_scale.target = 1.0;
                    self.snap_flash = 1.0;
                }
                None => {}
            }

        });


        // 内联编辑浮层：盖在参数槽上直接填值，回车确认、Esc 取消、失焦确认
        if let Some(mut edit) = self.inline_edit.take() {
            let valid = edit.head < self.canvas.len()
                && self.canvas[edit.head].get_path(&edit.path).is_some()
                && self.canvas_rect.is_some();
            if valid {
                let canvas_rect = self.canvas_rect.unwrap();
                let head_block = &self.canvas[edit.head];
                let sub = egui::pos2(head_block.x, head_block.y)
                    + path_origin(head_block, &edit.path).to_vec2();
                let b = head_block.get_path(&edit.path).unwrap();
                let slot0 = match edit.field {
                    EditField::Left => b.cmp_left_rect(sub),
                    EditField::Right => b.cmp_right_rect(sub),
                    EditField::Value if b.kind == "math_number" =>
                        egui::Rect::from_min_size(sub,
                            egui::vec2(b.width(), EXPR_H)),
                    EditField::Value => b.slot_rect(sub),
                };
                let screen = egui::Rect::from_min_size(
                    canvas_rect.min + self.pan + slot0.min.to_vec2() * self.zoom,
                    slot0.size() * self.zoom);
                let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
                let mut confirm = false;
                let mut cancel = esc;
                egui::Area::new(egui::Id::new("inline_edit"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(screen.min)
                    .show(ctx, |ui| {
                        let resp = ui.add(egui::TextEdit::singleline(&mut edit.text)
                            .desired_width((screen.width() - 8.0).max(48.0))
                            .font(egui::FontId::proportional(
                                (14.0 * self.zoom).clamp(11.0, 20.0))));
                        if !edit.focused {
                            resp.request_focus();
                            edit.focused = true;
                        }
                        if resp.lost_focus() {
                            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                                confirm = true;
                            } else if !esc {
                                confirm = true; // 点别处失焦也确认
                            }
                        }
                    });
                if cancel {
                    // Esc 取消，不写回
                } else if confirm {
                    self.snapshot();
                    if let Some(b) = self.canvas[edit.head]
                        .get_mut_path(&edit.path) {
                        match edit.field {
                            EditField::Value => b.value = edit.text.trim().to_string(),
                            EditField::Left => b.left_text = edit.text.trim().to_string(),
                            EditField::Right => b.right_text = edit.text.trim().to_string(),
                        }
                    }
                } else {
                    self.inline_edit = Some(edit);
                }
            }
        }

        // 右键功能菜单（置顶层，点空白关闭）
        if let Some((head, path, pos)) = self.context_menu.clone() {
            if head >= self.canvas.len()
                || self.canvas[head].get_path(&path).is_none() {
                self.context_menu = None;
            } else {
                #[derive(Clone, Copy, PartialEq)]
                enum MenuAction { Copy, Delete, Detach }
                let mut menu_action: Option<MenuAction> = None;
                let mut close = false;
                let has_param = self.canvas[head].get_path(&path)
                    .map(|b| (b.has_param() || b.shape() == Shape::Expr) && b.kind != "var_get")
                    .unwrap_or(false);
                let area = egui::Area::new(egui::Id::new("block_context_menu"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.set_min_width(150.0);
                            if ui.button("复制积木").clicked() {
                                menu_action = Some(MenuAction::Copy);
                                close = true;
                            }
                            if ui.button("删除积木").clicked() {
                                menu_action = Some(MenuAction::Delete);
                                close = true;
                            }
                            if !path.is_empty() && ui.button("拆卸/分离").clicked() {
                                menu_action = Some(MenuAction::Detach);
                                close = true;
                            }
                            if has_param {
                                ui.separator();
                                ui.label("参数编辑");
                                if let Some(b) = self.canvas[head].get_mut_path(&path) {
                                    if b.kind == "compare" {
                                        ui.label("左值:");
                                        ui.text_edit_singleline(&mut b.left_text);
                                        let cur_op = b.cmp_op().to_string();
                                        let mut chosen: Option<&str> = None;
                                        egui::ComboBox::from_id_salt("menu_cmp_op")
                                            .selected_text(cur_op.clone()).width(64.0)
                                            .show_ui(ui, |ui| {
                                                for op in ["<", ">", "<=", ">=", "==", "!="] {
                                                    if ui.selectable_label(
                                                        op == cur_op, op).clicked() {
                                                        chosen = Some(op);
                                                    }
                                                }
                                            });
                                        if let Some(op) = chosen {
                                            b.value = op.to_string();
                                        }
                                        ui.label("右值:");
                                        ui.text_edit_singleline(&mut b.right_text);
                                    } else {
                                        ui.text_edit_singleline(&mut b.value);
                                    }
                                }
                            }
                        });
                    });
                // 点菜单外空白关闭
                if ctx.input(|i| i.pointer.primary_clicked()) {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        if !area.response.rect.contains(pointer) {
                            close = true;
                        }
                    }
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
                match menu_action {
                    Some(MenuAction::Copy) => {
                        self.snapshot();
                        if let Some(sub) = self.canvas[head].get_path(&path).cloned() {
                            let origin = egui::pos2(self.canvas[head].x, self.canvas[head].y)
                                + path_origin(&self.canvas[head], &path).to_vec2();
                            let mut copy = sub;
                            copy.x = origin.x + 30.0;
                            copy.y = origin.y + 30.0;
                            self.canvas.push(copy);
                            self.selected = Some(self.canvas.len() - 1);
                        }
                    }
                    Some(MenuAction::Delete) => {
                        self.snapshot();
                        if path.is_empty() {
                            self.canvas.remove(head);
                            self.selected = None;
                        } else {
                            let (parent_path, last) = path.split_at(path.len() - 1);
                            if let Some(parent) =
                                self.canvas[head].get_mut_path(parent_path) {
                                match last[0] {
                                    0 => { parent.next = None; }
                                    1 => { parent.body = None; }
                                    3 => { parent.input2 = None; }
                                    _ => { parent.input = None; }
                                }
                            }
                            self.selected = Some(head);
                        }
                    }
                    Some(MenuAction::Detach) => {
                        self.snapshot();
                        let origin = egui::pos2(self.canvas[head].x, self.canvas[head].y)
                            + path_origin(&self.canvas[head], &path).to_vec2();
                        let (parent_path, last) = path.split_at(path.len() - 1);
                        let taken = self.canvas[head].get_mut_path(parent_path)
                            .and_then(|parent| match last[0] {
                                0 => parent.next.take(),
                                1 => parent.body.take(),
                                3 => parent.input2.take(),
                                _ => parent.input.take(),
                            });
                        if let Some(mut block) = taken {
                            block.x = origin.x + 24.0;
                            block.y = origin.y + 24.0;
                            self.canvas.push(*block);
                            self.selected = Some(self.canvas.len() - 1);
                        }
                    }
                    None => {}
                }
                if close {
                    self.context_menu = None;
                }
            }
        }

        // 面板拖出生成：松手落在画布内才生成，面板内/画布外取消
        if self.flyout_drag.is_some() {
            let released = ctx.input(|i| i.pointer.primary_released());
            let pointer = ctx.pointer_latest_pos();
            if released {
                if let (Some((block, grab)), Some(p), Some(rect)) =
                    (self.flyout_drag.take(), pointer, self.canvas_rect) {
                    if rect.contains(p) {
                        let ghost_origin = p - grab * self.zoom;
                        let pos = (ghost_origin - rect.min - self.pan) / self.zoom;
                        self.snapshot();
                        let mut nb = block;
                        nb.x = pos.x;
                        nb.y = pos.y;
                        self.canvas.push(nb);
                        self.selected = Some(self.canvas.len() - 1);
                    }
                } else {
                    self.flyout_drag = None;
                }
            } else if let (Some((block, grab)), Some(p)) = (&self.flyout_drag, pointer) {
                // 拖影置顶层跟随鼠标
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground, egui::Id::new("flyout_drag")));
                let block = block.clone();
                let grab = *grab;
                draw_block(ctx, &mut self.tex_cache, &painter, &block,
                    p - grab * self.zoom, self.zoom);
                ctx.request_repaint();
            }
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1320.0, 820.0])
            .with_title("RobotBlocks - 图形化机器人编程"),
        ..Default::default()
    };
    eframe::run_native("RobotBlocks", options, Box::new(|cc| {
        // 加载系统中文字体（egui 默认字体不含中文）
        let mut fonts = egui::FontDefinitions::default();
        for path in [
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\simhei.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
            "/System/Library/Fonts/PingFang.ttc",
        ] {
            if let Ok(data) = std::fs::read(path) {
                fonts.font_data.insert("cjk".into(),
                    egui::FontData::from_owned(data).into());
                fonts.families.entry(egui::FontFamily::Proportional)
                    .or_default().insert(0, "cjk".into());
                fonts.families.entry(egui::FontFamily::Monospace)
                    .or_default().insert(0, "cjk".into());
                break;
            }
        }
        cc.egui_ctx.set_fonts(fonts);
        Ok(Box::new(App::default()))
    }))
}
