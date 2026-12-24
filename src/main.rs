//! RobotBlocks 全 Rust 原生版 v0.35
//! 积木三种形态：语句块（上下拼接）、C形块（内部嵌套）、表达式块（嵌入参数槽）。
//! egui 自研绘制，无网页、无 Blockly。

use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const VERSION: &str = "0.34";
const BLOCK_H: f32 = 44.0;
const EXPR_H: f32 = 34.0;
const INDENT: f32 = 20.0; // C形内腔缩进，紧凑但层级可辨
const BOTTOM_BAR: f32 = 24.0; // 底栏随内容宽度走，不再薄长一条
const EMPTY_BODY_H: f32 = 40.0; // 空腔紧凑占位，放入积木才按内容撑开
const SLOT_H: f32 = 28.0;
const SLOT_W: f32 = 36.0; // 空输入框统一宽，有内容才变宽
const EXPR_MIN_W: f32 = 56.0; // 表达式胶囊统一最小宽（数字空/默认50同宽）
const ELSE_BAR: f32 = 34.0; // if-else 一体块中间「否则」横栏高度
const OP_W: f32 = 34.0; // 双槽表达式中间运算符区宽（中文运算符时按文字加宽）
/// 数学函数下拉（适合学生的 Scratch Operators 子集；三角函数用角度制）
const MATH_FUNCS: &[&str] = &["绝对值", "向下取整", "向上取整", "四舍五入",
    "平方根", "正弦", "余弦", "正切", "自然对数", "常用对数"];
/// 嵌入表达式在参数槽内的绘制缩放：槽高 28 / 表达式高 34，
/// 嵌入块完整绘制自身槽位（比较左右框等不消失），父槽宽按缩放后宽自适应
const EMBED_SCALE: f32 = (EXPR_H - 6.0) / EXPR_H;

/// 试运行控制流信号：break/continue 穿透嵌套传到最近循环
#[derive(Clone, PartialEq, Debug)]
enum Value { Num(f64), Bool(bool), Str(String), List(Vec<Value>) }
impl Value {
    fn as_num(&self) -> Option<f64> {
        match self { Value::Num(n) => Some(*n),
                     Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
                     _ => None }
    }
    fn display(&self) -> String {
        match self {
            Value::Num(n) => fmt_num(Some(*n)),
            Value::Bool(b) => if *b { "True".into() } else { "False".into() },
            Value::Str(t) => t.clone(),
            Value::List(items) => format!("[{}]",
                items.iter().map(|v| v.display()).collect::<Vec<_>>().join(", ")),
        }
    }
}

/// 试运行控制流信号：break/continue 穿透嵌套传到最近循环，
/// return 穿透循环/条件传回模块调用处
#[derive(Clone, PartialEq, Debug)]
enum Flow { Normal, Break, Continue, Return(Value) }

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
    #[serde(default)]
    body2: Option<Box<Block>>, // if-else 一体块「否则」分支的语句链（路径码 4）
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
               x: 0.0, y: 0.0, next: None, body: None, body2: None, input: None,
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
        if self.is_binary_expr() {
            let l = self.input.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.left_text.clone());
            let r = self.input2.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.right_text.clone());
            format!("{l} {} {r}", self.op_display())
        } else if self.is_unary_expr() {
            let inner = self.input.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.left_text.clone());
            format!("{} {inner}", self.unary_label())
        } else if self.kind == "logic_bool" {
            if self.value.trim() == "假" { "假".into() } else { "真".into() }
        } else if self.kind == "math_number" {
            self.value.clone()
        } else if self.kind == "list_create" {
            format!("[{}]", self.value)
        } else if self.kind == "text" {
            format!("\"{}\"", self.value)
        } else if self.kind == "input" {
            format!("输入 {}", self.value)
        } else if self.kind == "var_get" || self.value.is_empty() {
            self.label.clone()
        } else {
            format!("{} {}", self.label, self.value)
        }
    }
    fn shape(&self) -> Shape {
        match self.kind.as_str() {
            "repeat" | "if" | "if_else" | "elif" | "while" | "for_each"
            | "module_def" => Shape::CBlock,
            "math_number" | "var_get" | "compare" | "ultrasonic" | "line_sensor"
            | "light_sensor" | "button_sensor" | "logic_and" | "logic_or"
            | "logic_op" | "logic_not" | "logic_true" | "logic_false" | "logic_bool"
            | "math_add" | "math_sub" | "math_mul" | "math_div" | "math_mod"
            | "math_arith"
            | "list_create" | "list_get" | "list_len" | "text" | "input"
            | "range" | "random" | "math_abs" | "math_floor" | "math_func"
            | "text_join" | "text_char" | "text_len" | "text_contains"
            | "math_round"
            | "module_call_expr"
                => Shape::Expr,
            _ => Shape::Statement,
        }
    }
    /// 布尔表达式：六边形尖角形态，与数值胶囊形状互斥（Scratch 式类型提示）
    fn is_bool_expr(&self) -> bool {
        matches!(self.kind.as_str(), "compare" | "logic_and" | "logic_or"
            | "logic_op" | "logic_not" | "logic_true" | "logic_false"
            | "logic_bool" | "button_sensor" | "text_contains")
    }
    /// 条件槽：六边形空槽，只接受布尔块嵌入
    fn is_condition_slot(&self) -> bool {
        matches!(self.kind.as_str(), "if" | "if_else" | "elif" | "while")
    }
    /// 帽子入口块：顶部圆弧、无上接口，只能作脚本入口
    fn is_hat(&self) -> bool { self.kind == "program_start" }
    /// 双槽表达式：左框 | 运算符 | 右框（比较/逻辑与或/四则运算共用布局）
    fn is_binary_expr(&self) -> bool {
        matches!(self.kind.as_str(), "compare" | "logic_and" | "logic_or"
            | "logic_op" | "math_arith"
            | "math_add" | "math_sub" | "math_mul" | "math_div" | "math_mod"
            | "list_get" | "range" | "random"
            | "text_join" | "text_char" | "text_contains")
    }
    /// 运算符显示文本（逻辑用中文，代码生成另行映射 and/or）
    fn op_display(&self) -> &str {
        match self.kind.as_str() {
            "logic_and" => "与",
            "logic_or" => "或",
            "logic_op" => if self.value.trim() == "或" { "或" } else { "与" },
            "math_add" => "+",
            "math_sub" => "-",
            "math_mul" => "*",
            "math_div" => "/",
            "math_mod" => "%",
            "math_arith" => match self.value.trim() {
                "-" => "-", "*" => "*", "/" => "/", "%" => "%", _ => "+",
            },
            "list_get" | "text_char" => "第",
            "range" | "random" => "到",
            "text_join" => "连接",
            "text_contains" => "包含",
            _ => self.cmp_op(),
        }
    }
    fn has_param(&self) -> bool {
        !matches!(self.kind.as_str(), "motor_stop" | "program_start"
            | "break" | "continue" | "logic_true" | "logic_false" | "logic_bool")
    }
    /// 带「否则」第二腔的块（如果否则 / 否则如果）
    fn has_else_branch(&self) -> bool {
        matches!(self.kind.as_str(), "if_else" | "elif")
    }
    /// 双槽语句：前槽文本 + 后槽参数（遍历/列表添加）
    fn is_two_slot(&self) -> bool {
        matches!(self.kind.as_str(), "for_each" | "list_append")
    }
    /// 单槽表达式（非/长度/绝对值/取整/调用表达式）
    fn is_unary_expr(&self) -> bool {
        matches!(self.kind.as_str(), "logic_not" | "list_len" | "math_abs"
            | "math_floor" | "math_func" | "module_call_expr"
            | "text_len" | "math_round")
    }
    fn unary_label(&self) -> String {
        match self.kind.as_str() {
            "logic_not" => "非".into(),
            "list_len" => "长度".into(),
            "text_len" => "文本长度".into(),
            "math_round" => "四舍五入".into(),
            "math_abs" => "绝对值".into(),
            "math_floor" => "取整".into(),
            "math_func" => {
                let v = self.value.trim();
                if MATH_FUNCS.contains(&v) { v.to_string() }
                else { "绝对值".into() }
            }
            "module_call_expr" => format!("调用 {}", self.var()),
            _ => self.label.clone(),
        }
    }
    /// body 腔高度（空腔占位）
    fn body_h(&self) -> f32 {
        self.body.as_ref().map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H)
    }
    fn body2_h(&self) -> f32 {
        self.body2.as_ref().map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H)
    }
    /// 「否则」分支腔原点相对块原点的偏移
    fn body2_offset(&self) -> egui::Vec2 {
        egui::vec2(INDENT, BLOCK_H + self.body_h() + ELSE_BAR)
    }
    fn text_w(text: &str) -> f32 {
        text.chars().map(|c| if c.is_ascii() { 8.0 } else { 15.0 }).sum()
    }
    fn slot_w(&self) -> f32 {
        match &self.input {
            // 嵌入块按 EMBED_SCALE 完整绘制，槽宽随缩放后块宽自适应
            Some(e) => (e.width() * EMBED_SCALE).max(SLOT_W),
            // 空输入统一宽；条件槽为六边形略宽，内容超出才随内容变宽
            None => (Self::text_w(&self.value) + 28.0)
                .clamp(if self.is_condition_slot() { 64.0 } else { SLOT_W }, 190.0),
        }
    }
    /// 前缀标签（输入框之前）：按 kind 归一化，保证顺序为 前缀【输入框】后缀，
    /// 如 等待【】毫秒、重复【】次、当【】时重复，旧积木标签也不会错位
    fn prefix_label(&self) -> String {
        match self.kind.as_str() {
            "time_wait" => "等待".into(),
            "repeat" => "重复执行".into(),
            "while" => "当".into(),
            "if" | "if_else" => "如果".into(),
            "elif" => "否则如果".into(),
            "for_each" => "遍历".into(),
            "list_append" => "向".into(),
            "return" => "返回".into(),
            "comment" => "注释".into(),
            "break" => "跳出循环".into(),
            "continue" => "继续".into(),
            "text_print" => "输出".into(),
            "program_start" => "程序开始".into(),
            "var_set" => format!("设 {} 为", self.var()),
            "var_change" => format!("{} 增加", self.var()),
            "var_get" => format!("变量 {}", self.var()),
            "module_def" => format!("定义 {}", self.var()),
            "module_call" => format!("调用 {}", self.var()),
            _ => self.label.clone(),
        }
    }
    fn slot_x(&self) -> f32 { 14.0 + Self::text_w(&self.prefix_label()) + 8.0 }
    fn second_slot_x(&self) -> f32 {
        self.slot_x() + self.first_slot_w() + 6.0
            + Self::text_w(self.two_slot_mid()) + 6.0
    }
    fn header_w(&self) -> f32 {
        if self.is_two_slot() {
            self.second_slot_x() + self.slot_w() + 8.0
        } else if self.has_param() {
            self.slot_x() + self.slot_w() + 12.0
                + if self.suffix().is_empty() { 0.0 }
                  else { Self::text_w(self.suffix()) + 7.0 }
        }
        else { Self::text_w(&self.prefix_label()) + 22.0 }
    }
    fn cmp_op(&self) -> &str {
        if self.value.trim().is_empty() { "<" } else { self.value.trim() }
    }
    fn cmp_slot_w(text: &str, input: &Option<Box<Block>>) -> f32 {
        match input {
            Some(e) => (e.width() * EMBED_SCALE).max(SLOT_W),
            // 比较左右框空时与普通参数槽同为 40x26
            None => (Self::text_w(text) + 20.0).clamp(SLOT_W, 120.0),
        }
    }
    fn cmp_left_w(&self) -> f32 { Self::cmp_slot_w(&self.left_text, &self.input) }
    fn cmp_right_w(&self) -> f32 { Self::cmp_slot_w(&self.right_text, &self.input2) }
    /// 双槽表达式左侧标签宽（范围/随机带标签，其余为 0）
    fn binary_label_w(&self) -> f32 {
        match self.kind.as_str() {
            "range" | "random" => 40.0,
            _ => 0.0,
        }
    }
    fn expr_pad(&self) -> f32 { if self.is_bool_expr() { 16.0 } else { 10.0 } }
    fn cmp_left_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(
            origin + egui::vec2(self.expr_pad() + self.binary_label_w(), 3.0),
            egui::vec2(self.cmp_left_w(), EXPR_H - 6.0))
    }
    fn op_w(&self) -> f32 {
        OP_W.max(Self::text_w(self.op_display()) + 10.0)
    }
    fn binary_suffix(&self) -> &'static str {
        match self.kind.as_str() {
            "list_get" => "项",
            "text_char" => "个字符",
            _ => "",
        }
    }
    fn cmp_right_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(
            origin + egui::vec2(self.expr_pad() + self.binary_label_w()
                + self.cmp_left_w() + self.op_w(), 3.0),
            egui::vec2(self.cmp_right_w(), EXPR_H - 6.0))
    }
    /// 单槽表达式的槽（复用 left_text/input 存操作数）
    fn not_slot_w(&self) -> f32 { Self::cmp_slot_w(&self.left_text, &self.input) }
    fn unary_slot_x(&self) -> f32 { (if self.is_bool_expr() { 18.0 } else { 14.0 }) + Self::text_w(&self.unary_label()) + 8.0 }
    fn not_slot_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(origin + egui::vec2(self.unary_slot_x(), 3.0),
            egui::vec2(self.not_slot_w(), EXPR_H - 6.0))
    }
    /// 双槽语句前槽（遍历变量名 / 列表名，纯文本）
    fn first_slot_w(&self) -> f32 {
        (Self::text_w(&self.left_text) + 20.0).clamp(SLOT_W, 120.0)
    }
    fn first_slot_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(
            origin + egui::vec2(self.slot_x(), (BLOCK_H - SLOT_H) / 2.0),
            egui::vec2(self.first_slot_w(), SLOT_H))
    }
    fn two_slot_mid(&self) -> &'static str {
        match self.kind.as_str() { "for_each" => "在", _ => "添加" }
    }
    fn suffix(&self) -> &'static str {
        match self.kind.as_str() {
            "time_wait" => "毫秒",
            "repeat" => "次",
            "while" => "时重复执行",
            "if" | "if_else" | "elif" => "那么",
            _ => "",
        }
    }
    fn width(&self) -> f32 {
        if self.is_binary_expr() {
            let suffix = self.binary_suffix();
            let suffix_w = if suffix.is_empty() { 0.0 }
                else { Self::text_w(suffix) + 10.0 };
            return self.expr_pad() + self.binary_label_w() + self.cmp_left_w()
                + self.op_w() + self.cmp_right_w() + self.expr_pad() + suffix_w;
        }
        if self.is_unary_expr() {
            return self.unary_slot_x() + self.not_slot_w() + self.expr_pad();
        }
        match self.shape() {
            Shape::Expr => (Self::text_w(&self.expr_text()) + if self.is_bool_expr() { 40.0 } else { 28.0 }).max(EXPR_MIN_W),
            // 语句块宽贴合标签+槽，不设大最小宽留空白
            Shape::Statement => self.header_w().max(72.0),
            Shape::CBlock => {
                // 自适应：空腔时宽度只跟头部走（紧凑），放入积木才按
                // 最深层内容递归撑开，右侧留 10 内边距不溢出
                let empty_w = self.header_w().max(INDENT + 72.0);
                let body_w = self.body.as_ref()
                    .map(|b| INDENT + b.chain_width() + 10.0)
                    .unwrap_or(empty_w);
                let body2_w = if self.has_else_branch() {
                    self.body2.as_ref()
                        .map(|b| INDENT + b.chain_width() + 10.0)
                        .unwrap_or(empty_w)
                } else { 0.0 };
                self.header_w().max(body_w).max(body2_w)
            }
        }
    }
    fn chain_width(&self) -> f32 {
        self.width().max(self.next.as_ref().map(|n| n.chain_width()).unwrap_or(0.0))
    }
    fn slot_rect(&self, origin: egui::Pos2) -> egui::Rect {
        let x = if self.is_two_slot() { self.second_slot_x() } else { self.slot_x() };
        egui::Rect::from_min_size(
            origin + egui::vec2(x, (BLOCK_H - SLOT_H) / 2.0),
            egui::vec2(self.slot_w(), SLOT_H))
    }
    /// input 嵌入块的原点（双槽左/单槽/语句参数槽）
    fn input_origin(&self, origin: egui::Pos2) -> egui::Pos2 {
        let rect = if self.is_binary_expr() {
            self.cmp_left_rect(origin)
        } else if self.is_unary_expr() {
            self.not_slot_rect(origin)
        } else {
            self.slot_rect(origin)
        };
        // 嵌入块缩放绘制且在槽内居中，原点与绘制位置一致
        match &self.input {
            Some(e) => rect.min + egui::vec2(
                ((rect.width() - e.width() * EMBED_SCALE) / 2.0).max(0.0), 0.0),
            None => rect.min,
        }
    }
    fn height(&self) -> f32 {
        match self.shape() {
            Shape::Expr => EXPR_H,
            Shape::Statement => BLOCK_H,
            Shape::CBlock => BLOCK_H + self.body_h()
                + if self.has_else_branch() {
                    ELSE_BAR + self.body2_h()
                } else { 0.0 }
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
                if matches!(self.kind.as_str(), "if" | "if_else" | "elif" | "while")
                    && !cond_text_valid(v) {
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
            "logic_true" => "True".into(),
            "logic_false" => "False".into(),
            "logic_bool" => if self.value.trim() == "假" {
                "False".into()
            } else { "True".into() },
            _ if self.is_unary_expr() => {
                let inner = match &self.input {
                    Some(e) => e.expr_code(),
                    None if self.left_text.trim().is_empty() => "None".into(),
                    None => self.left_text.trim().to_string(),
                };
                if inner == "None" { "None".into() }
                else {
                    match self.kind.as_str() {
                        "logic_not" => format!("(not {inner})"),
                        "list_len" | "text_len" => format!("len({inner})"),
                        "math_round" => format!("round({inner})"),
                        "math_abs" => format!("abs({inner})"),
                        "math_floor" => format!("math.floor({inner})"),
                        "math_func" => math_func_code(self.value.trim(), &inner),
                        "module_call_expr" => format!("{}({inner})", self.var()),
                        _ => inner,
                    }
                }
            }
            "list_create" => format!("[{}]", self.value.trim()),
            "text" => format!("{:?}", self.value),
            "input" => format!("input({:?})", self.value),
            _ if self.is_binary_expr() => {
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
                else {
                    match self.kind.as_str() {
                        "compare" => format!("{l} {} {r}", self.cmp_op()),
                        "logic_and" => format!("({l} and {r})"),
                        "logic_or" => format!("({l} or {r})"),
                        "logic_op" => if self.value.trim() == "或" {
                            format!("({l} or {r})")
                        } else { format!("({l} and {r})") },
                        "list_get" => format!("{l}[{r} - 1]"),
                        "text_join" => format!("(str({l}) + str({r}))"),
                        "text_char" => format!("str({l})[{r} - 1]"),
                        "text_contains" => format!("(str({r}) in str({l}))"),
                        "range" => format!("range({l}, {r} + 1)"),
                        "random" => format!("random.randint({l}, {r})"),
                        _ => format!("({l} {} {r})", self.op_display()),
                    }
                }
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
            "program_start" => {} // 帽子入口：本身不生成代码，下方链照常生成
            "repeat" => {
                out += &format!("{pad}for _ in range({}):\n", self.param());
                out += &self.body_code(indent);
            }
            "if" => {
                out += &format!("{pad}if {}:\n", self.param());
                out += &self.body_code(indent);
            }
            "if_else" => {
                out += &format!("{pad}if {}:\n", self.param());
                out += &self.body_code(indent);
                out += &self.else_code(indent);
            }
            "elif" => {
                // 独立放置的否则如果：生成注释说明位置错误，试运行真报错
                out += &format!("{pad}# 错误：否则如果必须放在如果否则的否则分支里\n");
                out += &format!("{pad}if {}:\n", self.param());
                out += &self.body_code(indent);
                out += &self.else_code(indent);
            }
            "for_each" => {
                let var = if self.left_text.trim().is_empty() {
                    "item".to_string()
                } else { self.left_text.trim().to_string() };
                out += &format!("{pad}for {var} in {}:\n", self.param());
                out += &self.body_code(indent);
            }
            "while" => {
                out += &format!("{pad}while {}:\n", self.param());
                out += &self.body_code(indent);
            }
            "module_def" => {
                out += &format!("{pad}def {}({}):\n", self.var(), self.value.trim());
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
                    "module_call" => format!("{}({})", self.var(),
                        match &self.input {
                            Some(e) => e.expr_code(),
                            None => self.value.trim().to_string(),
                        }),
                    "return" => format!("return {p}"),
                    "comment" => format!("# {}", self.value.trim()),
                    "list_append" => format!("{}.append({p})",
                        if self.left_text.trim().is_empty() { "None" }
                        else { self.left_text.trim() }),
                    "break" => "break".into(),
                    "continue" => "continue".into(),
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
    /// 否则分支代码：body2 头部是否则如果时生成 elif 链，否则 else
    fn else_code(&self, indent: usize) -> String {
        let pad = "  ".repeat(indent);
        match &self.body2 {
            Some(b) if b.kind == "elif" => {
                let mut out = format!("{pad}elif {}:\n", b.param());
                out += &b.body_code(indent);
                out += &b.else_code(indent);
                if let Some(next) = &b.next {
                    out += &next.code(indent);
                }
                out
            }
            Some(b) => format!("{pad}else:\n") + &b.code(indent + 1),
            None => format!("{pad}else:\n{}pass\n", "  ".repeat(indent + 1)),
        }
    }
    /// 参数求值：嵌入表达式优先，否则解析 value 文本（数字/变量/字符串/布尔）
    fn eval_param(&self, vars: &mut HashMap<String, Value>, out: &mut Vec<String>,
                  modules: &HashMap<String, Block>, depth: usize)
        -> Result<Value, String> {
        match &self.input {
            Some(e) => e.eval_expr(vars, out, modules, depth),
            None => parse_value_text(&self.value, vars),
        }
    }
    fn eval_param_num(&self, vars: &mut HashMap<String, Value>,
                      out: &mut Vec<String>, modules: &HashMap<String, Block>,
                      depth: usize) -> Result<f64, String> {
        self.eval_param(vars, out, modules, depth)?
            .as_num().ok_or_else(|| "空值：参数不是数值".to_string())
    }
    /// 双槽左/右操作数求值
    fn eval_side(&self, left: bool, vars: &mut HashMap<String, Value>,
                 out: &mut Vec<String>, modules: &HashMap<String, Block>,
                 depth: usize) -> Result<Value, String> {
        let (input, text) = if left {
            (&self.input, &self.left_text)
        } else {
            (&self.input2, &self.right_text)
        };
        match input {
            Some(e) => e.eval_expr(vars, out, modules, depth),
            None => parse_value_text(text, vars),
        }
    }
    fn eval_expr(&self, vars: &mut HashMap<String, Value>, out: &mut Vec<String>,
                 modules: &HashMap<String, Block>, depth: usize)
        -> Result<Value, String> {
        match self.kind.as_str() {
            "math_number" => self.value.trim().parse::<f64>()
                .map(Value::Num)
                .map_err(|_| "空值：数字未填写".to_string()),
            "var_get" => vars.get(self.var()).cloned()
                .ok_or_else(|| format!("空值：变量 {} 未赋值", self.var())),
            "logic_true" => Ok(Value::Bool(true)),
            "logic_false" => Ok(Value::Bool(false)),
            "logic_bool" => Ok(Value::Bool(self.value.trim() != "假")),
            "compare" => self.eval_compare(vars, out, modules, depth).map(Value::Bool),
            "logic_and" | "logic_or" | "logic_op" => {
                // 短路求值：与的左假/或的左真时不求右（右空也不报错）
                let is_and = self.kind == "logic_and"
                    || (self.kind == "logic_op" && self.value.trim() != "或");
                let l = self.eval_bool_side(true, vars, out, modules, depth)?;
                if is_and && !l { return Ok(Value::Bool(false)); }
                if !is_and && l { return Ok(Value::Bool(true)); }
                self.eval_bool_side(false, vars, out, modules, depth).map(Value::Bool)
            }
            "logic_not" => Ok(Value::Bool(
                !self.eval_bool_operand(vars, out, modules, depth)?)),
            "math_add" | "math_sub" | "math_mul" | "math_div" | "math_mod"
            | "math_arith" => {
                let l = self.eval_side(true, vars, out, modules, depth)?;
                let r = self.eval_side(false, vars, out, modules, depth)?;
                if self.op_display() == "+" {
                    if let (Value::Str(a), Value::Str(b)) = (&l, &r) {
                        return Ok(Value::Str(format!("{a}{b}")));
                    }
                }
                let (a, b) = (l.as_num(), r.as_num());
                let (a, b) = match (a, b) {
                    (Some(a), Some(b)) => (a, b),
                    _ => return Err("空值：四则运算操作数不是数值".into()),
                };
                match self.op_display() {
                    "+" => Ok(Value::Num(a + b)),
                    "-" => Ok(Value::Num(a - b)),
                    "*" => Ok(Value::Num(a * b)),
                    "/" if b == 0.0 => Err("除零错误：除数不能为 0".into()),
                    "/" => Ok(Value::Num(a / b)),
                    "%" if b == 0.0 => Err("除零错误：取余的除数不能为 0".into()),
                    _ => Ok(Value::Num(a % b)),
                }
            }
            "math_abs" | "math_floor" | "math_func" | "math_round" => {
                let v = self.eval_operand(vars, out, modules, depth)?;
                let n = v.as_num()
                    .ok_or_else(|| "空值：操作数不是数值".to_string())?;
                let name = match self.kind.as_str() {
                    "math_abs" => "绝对值",
                    "math_floor" => "向下取整",
                    "math_round" => "四舍五入",
                    _ => self.value.trim(),
                };
                math_func_eval(name, n).map(Value::Num)
            }
            "text_join" => {
                let l = self.eval_side(true, vars, out, modules, depth)?;
                let r = self.eval_side(false, vars, out, modules, depth)?;
                Ok(Value::Str(format!("{}{}", l.display(), r.display())))
            }
            "text_char" => {
                let text = self.eval_side(true, vars, out, modules, depth)?
                    .display();
                let idx = self.eval_side(false, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：字符位置不是数值".to_string())?
                    as i64;
                let chars: Vec<char> = text.chars().collect();
                if idx < 1 || idx as usize > chars.len() {
                    Err(format!("下标越界：第 {idx} 个字符不存在（共 {} 个）",
                                chars.len()))
                } else {
                    Ok(Value::Str(chars[idx as usize - 1].to_string()))
                }
            }
            "text_contains" => {
                let text = self.eval_side(true, vars, out, modules, depth)?
                    .display();
                let part = self.eval_side(false, vars, out, modules, depth)?
                    .display();
                Ok(Value::Bool(text.contains(&part)))
            }
            "text_len" => {
                match self.eval_operand(vars, out, modules, depth)? {
                    Value::Str(t) => Ok(Value::Num(t.chars().count() as f64)),
                    Value::List(items) => Ok(Value::Num(items.len() as f64)),
                    v => Ok(Value::Num(v.display().chars().count() as f64)),
                }
            }
            "random" => {
                let l = self.eval_side(true, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：随机下限不是数值".to_string())? as i64;
                let r = self.eval_side(false, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：随机上限不是数值".to_string())? as i64;
                if r < l { return Err("随机数范围错误：上限小于下限".into()); }
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64).unwrap_or(0);
                let span = (r - l + 1) as u64;
                Ok(Value::Num((l + (seed % span) as i64) as f64))
            }
            "range" => {
                let l = self.eval_side(true, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：范围起点不是数值".to_string())? as i64;
                let r = self.eval_side(false, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：范围终点不是数值".to_string())? as i64;
                if (r - l).abs() > 10000 {
                    return Err("范围过大：最多 10000 个数".into());
                }
                let items: Vec<Value> = if l <= r {
                    (l..=r).map(|n| Value::Num(n as f64)).collect()
                } else {
                    (r..=l).rev().map(|n| Value::Num(n as f64)).collect()
                };
                Ok(Value::List(items))
            }
            "list_create" => {
                let mut items = Vec::new();
                for part in split_args(&self.value) {
                    items.push(parse_value_text(&part, vars)?);
                }
                Ok(Value::List(items))
            }
            "list_get" => {
                let list = self.eval_side(true, vars, out, modules, depth)?;
                let idx = self.eval_side(false, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：下标不是数值".to_string())? as i64;
                match list {
                    Value::List(items) => {
                        if idx < 1 || idx as usize > items.len() {
                            Err(format!("下标越界：第 {idx} 项不存在（共 {} 项）",
                                        items.len()))
                        } else {
                            Ok(items[idx as usize - 1].clone())
                        }
                    }
                    _ => Err("空值：取项对象不是列表".into()),
                }
            }
            "list_len" => {
                match self.eval_operand(vars, out, modules, depth)? {
                    Value::List(items) => Ok(Value::Num(items.len() as f64)),
                    Value::Str(t) => Ok(Value::Num(t.chars().count() as f64)),
                    _ => Err("空值：长度对象不是列表或文本".into()),
                }
            }
            "text" => Ok(Value::Str(self.value.clone())),
            "input" => Err("试运行无交互输入：输入块只能在真机/终端运行时填写".into()),
            "module_call_expr" => {
                let args = self.eval_call_args(vars, out, modules, depth)?;
                call_module(self.var(), args, vars, out, modules, depth)
            }
            // 传感器模拟值（感知分类暂无积木，旧块保留）
            "ultrasonic" => Ok(Value::Num(30.0)),
            "line_sensor" => Ok(Value::Num(0.0)),
            "light_sensor" => Ok(Value::Num(500.0)),
            "button_sensor" => Ok(Value::Bool(false)),
            _ => parse_value_text(&self.value, vars),
        }
    }
    /// 单槽操作数求值（left_text/input）
    fn eval_operand(&self, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>, modules: &HashMap<String, Block>,
                    depth: usize) -> Result<Value, String> {
        match &self.input {
            Some(e) => e.eval_expr(vars, out, modules, depth),
            None => parse_value_text(&self.left_text, vars),
        }
    }
    /// 布尔操作数：只接受比较/逻辑/真假/布尔变量，纯数字报错
    fn eval_bool_operand(&self, vars: &mut HashMap<String, Value>,
                         out: &mut Vec<String>, modules: &HashMap<String, Block>,
                         depth: usize) -> Result<bool, String> {
        match &self.input {
            Some(e) => e.eval_as_bool(vars, out, modules, depth),
            None => eval_cond_text(&self.left_text, vars),
        }
    }
    fn eval_bool_side(&self, left: bool, vars: &mut HashMap<String, Value>,
                      out: &mut Vec<String>, modules: &HashMap<String, Block>,
                      depth: usize) -> Result<bool, String> {
        let (input, text) = if left {
            (&self.input, &self.left_text)
        } else {
            (&self.input2, &self.right_text)
        };
        match input {
            Some(e) => e.eval_as_bool(vars, out, modules, depth),
            None => eval_cond_text(text, vars),
        }
    }
    /// 把表达式当条件求值：数值类表达式报错，须用比较/逻辑
    fn eval_as_bool(&self, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>, modules: &HashMap<String, Block>,
                    depth: usize) -> Result<bool, String> {
        match self.eval_expr(vars, out, modules, depth)? {
            Value::Bool(b) => Ok(b),
            Value::Num(_) => Err(
                "条件不能是纯数字/数值，须用比较或逻辑表达式".into()),
            _ => Err("条件不是布尔值，须用比较或逻辑表达式".into()),
        }
    }
    /// 比较求值：左右任一空值报错；文本只支持 ==/!= 与字典序
    fn eval_compare(&self, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>, modules: &HashMap<String, Block>,
                    depth: usize) -> Result<bool, String> {
        let lv = self.eval_side(true, vars, out, modules, depth)?;
        let rv = self.eval_side(false, vars, out, modules, depth)?;
        if let (Value::Str(a), Value::Str(b)) = (&lv, &rv) {
            return Ok(match self.cmp_op() {
                "==" => a == b, "!=" => a != b,
                "<=" => a <= b, ">=" => a >= b,
                ">" => a > b, _ => a < b,
            });
        }
        let (a, b) = match (lv.as_num(), rv.as_num()) {
            (Some(a), Some(b)) => (a, b),
            _ => return Err("空值：比较操作数不是数值".into()),
        };
        Ok(match self.cmp_op() {
            "==" => a == b, "!=" => a != b,
            "<=" => a <= b, ">=" => a >= b,
            ">" => a > b, _ => a < b,
        })
    }
    /// 条件求值：空/纯数字/不完整都报错说明，不当假处理
    fn cond_result(&self, vars: &mut HashMap<String, Value>,
                   out: &mut Vec<String>, modules: &HashMap<String, Block>,
                   depth: usize) -> Result<bool, String> {
        match &self.input {
            Some(e) => e.eval_as_bool(vars, out, modules, depth),
            None => eval_cond_text(&self.value, vars),
        }
    }
    /// 调用参数求值：嵌入表达式为单个参数，否则 value 按逗号拆
    fn eval_call_args(&self, vars: &mut HashMap<String, Value>,
                      out: &mut Vec<String>, modules: &HashMap<String, Block>,
                      depth: usize) -> Result<Vec<Value>, String> {
        // module_call 语句槽在 value/input；module_call_expr 槽在 left_text/input
        if let Some(e) = &self.input {
            return Ok(vec![e.eval_expr(vars, out, modules, depth)?]);
        }
        let text = if self.kind == "module_call_expr" {
            &self.left_text
        } else {
            &self.value
        };
        let mut args = Vec::new();
        for part in split_args(text) {
            args.push(parse_value_text(&part, vars)?);
        }
        Ok(args)
    }
    /// 试运行真执行。loop_depth/fn_depth 用于 break/continue/return 合法性校验，
    /// 信号穿透嵌套传到最近循环/模块调用处。
    fn run(&self, vars: &mut HashMap<String, Value>, out: &mut Vec<String>,
           modules: &HashMap<String, Block>, depth: usize,
           loop_depth: usize, fn_depth: usize) -> Flow {
        let flow = match self.kind.as_str() {
            "repeat" => match self.eval_param_num(vars, out, modules, depth) {
                Ok(v) => {
                    let mut flow = Flow::Normal;
                    for _ in 0..(v as i64).max(0) {
                        if let Some(b) = &self.body {
                            match b.run(vars, out, modules, depth,
                                        loop_depth + 1, fn_depth) {
                                Flow::Break => break,
                                Flow::Continue | Flow::Normal => {}
                                ret @ Flow::Return(_) => { flow = ret; break; }
                            }
                        }
                    }
                    flow
                }
                Err(e) => {
                    out.push(format!("错误：{e}（重复次数）"));
                    Flow::Normal
                }
            },
            "while" => {
                let mut guard = 0;
                let mut flow = Flow::Normal;
                loop {
                    match self.cond_result(vars, out, modules, depth) {
                        Ok(true) if guard < 1000 => {
                            guard += 1;
                            if let Some(b) = &self.body {
                                match b.run(vars, out, modules, depth,
                                            loop_depth + 1, fn_depth) {
                                    Flow::Break => break,
                                    Flow::Continue | Flow::Normal => {}
                                    ret @ Flow::Return(_) => { flow = ret; break; }
                                }
                            }
                        }
                        Ok(true) => {
                            out.push("错误：while 循环超过 1000 次，已停止（可能死循环）".into());
                            break;
                        }
                        Ok(false) => break,
                        Err(e) => {
                            out.push(format!("错误：{e}（当循环条件）"));
                            break;
                        }
                    }
                }
                flow
            }
            "for_each" => {
                let var = self.left_text.trim().to_string();
                if var.is_empty() {
                    out.push("错误：空值：遍历变量名未填写".into());
                    Flow::Normal
                } else {
                    match self.eval_param(vars, out, modules, depth) {
                        Ok(Value::List(items)) => {
                            let mut flow = Flow::Normal;
                            for item in items {
                                vars.insert(var.clone(), item);
                                if let Some(b) = &self.body {
                                    match b.run(vars, out, modules, depth,
                                                loop_depth + 1, fn_depth) {
                                        Flow::Break => break,
                                        Flow::Continue | Flow::Normal => {}
                                        ret @ Flow::Return(_) => {
                                            flow = ret; break;
                                        }
                                    }
                                }
                            }
                            flow
                        }
                        Ok(Value::Str(t)) => {
                            let mut flow = Flow::Normal;
                            for ch in t.chars() {
                                vars.insert(var.clone(),
                                            Value::Str(ch.to_string()));
                                if let Some(b) = &self.body {
                                    match b.run(vars, out, modules, depth,
                                                loop_depth + 1, fn_depth) {
                                        Flow::Break => break,
                                        Flow::Continue | Flow::Normal => {}
                                        ret @ Flow::Return(_) => {
                                            flow = ret; break;
                                        }
                                    }
                                }
                            }
                            flow
                        }
                        Ok(_) => {
                            out.push("错误：遍历对象不是列表/范围/文本".into());
                            Flow::Normal
                        }
                        Err(e) => {
                            out.push(format!("错误：{e}（遍历对象）"));
                            Flow::Normal
                        }
                    }
                }
            }
            "if" => match self.cond_result(vars, out, modules, depth) {
                Ok(true) => self.body.as_ref()
                    .map(|b| b.run(vars, out, modules, depth, loop_depth, fn_depth))
                    .unwrap_or(Flow::Normal),
                Ok(false) => Flow::Normal,
                Err(e) => {
                    out.push(format!("错误：{e}（如果条件）"));
                    Flow::Normal
                }
            },
            "if_else" => match self.cond_result(vars, out, modules, depth) {
                Ok(true) => self.body.as_ref()
                    .map(|b| b.run(vars, out, modules, depth, loop_depth, fn_depth))
                    .unwrap_or(Flow::Normal),
                Ok(false) => self.run_else(vars, out, modules, depth,
                                            loop_depth, fn_depth),
                Err(e) => {
                    out.push(format!("错误：{e}（如果条件）"));
                    Flow::Normal
                }
            },
            "elif" => {
                out.push("错误：否则如果必须放在如果否则的否则分支里".into());
                Flow::Normal
            }
            "break" => {
                if loop_depth == 0 {
                    out.push("错误：跳出循环只能用在循环里面".into());
                    Flow::Normal
                } else { Flow::Break }
            }
            "continue" => {
                if loop_depth == 0 {
                    out.push("错误：继续只能用在循环里面".into());
                    Flow::Normal
                } else { Flow::Continue }
            }
            "return" => {
                if fn_depth == 0 {
                    out.push("错误：返回只能用在模块定义里面".into());
                    Flow::Normal
                } else {
                    match self.eval_param(vars, out, modules, depth) {
                        Ok(v) => Flow::Return(v),
                        Err(e) => {
                            out.push(format!("错误：{e}（返回值）"));
                            Flow::Normal
                        }
                    }
                }
            }
            "module_def" => Flow::Normal, // 定义不执行，调用时才跑 body
            "module_call" => {
                match self.eval_call_args(vars, out, modules, depth) {
                    Ok(args) => {
                        match call_module(self.var(), args, vars, out, modules, depth) {
                            Ok(_) => Flow::Normal,
                            Err(e) => {
                                out.push(format!("错误：{e}"));
                                Flow::Normal
                            }
                        }
                    }
                    Err(e) => {
                        out.push(format!("错误：{e}（调用参数）"));
                        Flow::Normal
                    }
                }
            }
            "list_append" => {
                let name = self.left_text.trim().to_string();
                if name.is_empty() {
                    out.push("错误：空值：列表名未填写".into());
                } else {
                    match self.eval_param(vars, out, modules, depth) {
                        Ok(item) => match vars.get_mut(&name) {
                            Some(Value::List(items)) => items.push(item),
                            Some(_) => out.push(format!(
                                "错误：{name} 不是列表，不能添加")),
                            None => out.push(format!(
                                "错误：空值：列表 {name} 未创建")),
                        },
                        Err(e) => out.push(format!("错误：{e}（添加元素）")),
                    }
                }
                Flow::Normal
            }
            "motor_forward" | "motor_backward" | "motor_turn_left"
            | "motor_turn_right" | "servo_angle" | "time_wait" => {
                if let Err(e) = self.eval_param_num(vars, out, modules, depth) {
                    out.push(format!("错误：{e}（{}参数）", self.label));
                }
                Flow::Normal
            }
            "motor_stop" | "comment" => Flow::Normal,
            "text_print" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => out.push(v.display()),
                    Err(e) => out.push(format!("错误：{e}（输出内容）")),
                }
                Flow::Normal
            }
            "var_set" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => { vars.insert(self.var().to_string(), v); }
                    Err(e) => out.push(format!("错误：{e}（赋值）")),
                }
                Flow::Normal
            }
            "var_change" => {
                let cur = vars.get(self.var()).and_then(|v| v.as_num());
                match (cur, self.eval_param_num(vars, out, modules, depth)) {
                    (Some(cur), Ok(delta)) => {
                        vars.insert(self.var().to_string(),
                                    Value::Num(cur + delta));
                    }
                    (None, _) => out.push(format!(
                        "错误：空值：变量 {} 未赋值或不是数值", self.var())),
                    (_, Err(e)) => out.push(format!("错误：{e}（增加量）")),
                }
                Flow::Normal
            }
            _ => Flow::Normal,
        };
        // break/continue/return 信号穿透：不再执行下方拼接的语句
        if flow != Flow::Normal {
            return flow;
        }
        match &self.next {
            Some(next) => next.run(vars, out, modules, depth, loop_depth, fn_depth),
            None => Flow::Normal,
        }
    }
    /// 否则分支执行：头部是否则如果时按 elif 链判定
    fn run_else(&self, vars: &mut HashMap<String, Value>, out: &mut Vec<String>,
                modules: &HashMap<String, Block>, depth: usize,
                loop_depth: usize, fn_depth: usize) -> Flow {
        match &self.body2 {
            Some(b) if b.kind == "elif" => {
                let flow = match b.cond_result(vars, out, modules, depth) {
                    Ok(true) => b.body.as_ref()
                        .map(|body| body.run(vars, out, modules, depth,
                                             loop_depth, fn_depth))
                        .unwrap_or(Flow::Normal),
                    Ok(false) => b.run_else(vars, out, modules, depth,
                                            loop_depth, fn_depth),
                    Err(e) => {
                        out.push(format!("错误：{e}（否则如果条件）"));
                        Flow::Normal
                    }
                };
                if flow != Flow::Normal {
                    return flow;
                }
                match &b.next {
                    Some(next) => next.run(vars, out, modules, depth,
                                           loop_depth, fn_depth),
                    None => Flow::Normal,
                }
            }
            Some(b) => b.run(vars, out, modules, depth, loop_depth, fn_depth),
            None => Flow::Normal,
        }
    }
    fn get_path(&self, path: &[u8]) -> Option<&Block> {
        if path.is_empty() { return Some(self); }
        match path[0] {
            0 => self.next.as_ref().and_then(|n| n.get_path(&path[1..])),
            1 => self.body.as_ref().and_then(|b| b.get_path(&path[1..])),
            2 => self.input.as_ref().and_then(|e| e.get_path(&path[1..])),
            3 => self.input2.as_ref().and_then(|e| e.get_path(&path[1..])),
            4 => self.body2.as_ref().and_then(|b| b.get_path(&path[1..])),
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
            4 => self.body2.as_mut().and_then(|b| b.get_mut_path(&path[1..])),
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
fn parse_val(s: &str, vars: &HashMap<String, Value>) -> Option<f64> {
    if let Ok(v) = s.trim().parse::<f64>() { return Some(v); }
    vars.get(s.trim()).and_then(|v| v.as_num())
}
/// 解析参数文本为值：数字/布尔/带引号字符串/变量；空或未赋值报错
fn parse_value_text(s: &str, vars: &HashMap<String, Value>) -> Result<Value, String> {
    let t = s.trim();
    if t.is_empty() { return Err("空值：未填写".into()); }
    if let Ok(v) = t.parse::<f64>() { return Ok(Value::Num(v)); }
    match t {
        "True" | "真" => return Ok(Value::Bool(true)),
        "False" | "假" => return Ok(Value::Bool(false)),
        _ => {}
    }
    if t.len() >= 2 && ((t.starts_with('"') && t.ends_with('"'))
        || (t.starts_with('\'') && t.ends_with('\''))) {
        return Ok(Value::Str(t[1..t.len() - 1].to_string()));
    }
    vars.get(t).cloned()
        .ok_or_else(|| format!("空值：变量 {t} 未赋值"))
}
/// 按顶层逗号拆参数（括号/引号内不拆），空文本返回空 vec
fn split_args(s: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for c in s.chars() {
        match quote {
            Some(q) => {
                cur.push(c);
                if c == q { quote = None; }
            }
            None => match c {
                '"' | '\'' => { quote = Some(c); cur.push(c); }
                '(' | '[' => { depth += 1; cur.push(c); }
                ')' | ']' => { depth -= 1; cur.push(c); }
                ',' if depth == 0 => {
                    parts.push(cur.trim().to_string());
                    cur = String::new();
                }
                _ => cur.push(c),
            },
        }
    }
    if !cur.trim().is_empty() || !parts.is_empty() {
        parts.push(cur.trim().to_string());
    }
    parts.into_iter().filter(|p| !p.is_empty()).collect()
}
/// 条件文本是否合法完整：布尔/比较/逻辑组合；纯数字与裸变量不合法
fn cond_text_valid(expr: &str) -> bool {
    let expr = expr.trim();
    if expr.is_empty() { return false; }
    if matches!(expr, "True" | "False" | "真" | "假") { return true; }
    if expr.parse::<f64>().is_ok() { return false; }
    for kw in [" and ", " or "] {
        if let Some((l, r)) = expr.split_once(kw) {
            return cond_text_valid(l) && cond_text_valid(r);
        }
    }
    if let Some(rest) = expr.strip_prefix("not ") {
        return cond_text_valid(rest);
    }
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((l, r)) = expr.split_once(op) {
            return !l.trim().is_empty() && !r.trim().is_empty();
        }
    }
    false
}
/// 条件文本求值：空/纯数字/不完整报错说明；支持 and/or/not/比较/真假
fn eval_cond_text(expr: &str, vars: &HashMap<String, Value>) -> Result<bool, String> {
    let expr = expr.trim();
    if expr.is_empty() {
        return Err("空值：条件未填写".into());
    }
    if matches!(expr, "True" | "真") { return Ok(true); }
    if matches!(expr, "False" | "假") { return Ok(false); }
    if expr.parse::<f64>().is_ok() {
        return Err("条件不能是纯数字，须用比较或逻辑表达式".into());
    }
    // or 优先级低于 and，先拆 or（短路）
    if let Some((l, r)) = expr.split_once(" or ") {
        if eval_cond_text(l, vars)? { return Ok(true); }
        return eval_cond_text(r, vars);
    }
    if let Some((l, r)) = expr.split_once(" and ") {
        if !eval_cond_text(l, vars)? { return Ok(false); }
        return eval_cond_text(r, vars);
    }
    if let Some(rest) = expr.strip_prefix("not ") {
        return Ok(!eval_cond_text(rest, vars)?);
    }
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((l, r)) = expr.split_once(op) {
            if l.trim().is_empty() || r.trim().is_empty() {
                return Err("条件不完整：比较左右两侧都要填写".into());
            }
            let lv = parse_val(l, vars)
                .ok_or_else(|| format!("空值：{} 未赋值", l.trim()))?;
            let rv = parse_val(r, vars)
                .ok_or_else(|| format!("空值：{} 未赋值", r.trim()))?;
            return Ok(match op {
                "==" => lv == rv, "!=" => lv != rv,
                "<=" => lv <= rv, ">=" => lv >= rv,
                "<" => lv < rv, _ => lv > rv,
            });
        }
    }
    // 裸变量：布尔变量可用，数值变量报错
    match vars.get(expr) {
        Some(Value::Bool(b)) => Ok(*b),
        Some(Value::Num(_)) => Err(
            "条件不能是纯数值变量，须用比较或逻辑表达式".into()),
        Some(_) => Err("条件不是布尔值，须用比较或逻辑表达式".into()),
        None => Err(format!("条件不完整或变量 {expr} 未赋值")),
    }
}

/// 调用模块：绑定参数（保存/恢复同名变量），执行 body，返回 return 值。
/// 模块内 break/continue 不穿透到调用处循环（loop_depth 重置为 0）。
fn call_module(name: &str, args: Vec<Value>, vars: &mut HashMap<String, Value>,
               out: &mut Vec<String>, modules: &HashMap<String, Block>,
               depth: usize) -> Result<Value, String> {
    if depth >= 50 {
        return Err(format!("模块 {name} 递归调用过深，已停止"));
    }
    let def = modules.get(name)
        .ok_or_else(|| format!("模块 {name} 未定义"))?.clone();
    let params: Vec<String> = split_args(&def.value);
    if params.len() != args.len() {
        return Err(format!("模块 {name} 需要 {} 个参数，实际传入 {} 个",
                           params.len(), args.len()));
    }
    let mut saved: Vec<(String, Option<Value>)> = Vec::new();
    for (param, arg) in params.iter().zip(args) {
        saved.push((param.clone(), vars.get(param).cloned()));
        vars.insert(param.clone(), arg);
    }
    let flow = def.body.as_ref()
        .map(|b| b.run(vars, out, modules, depth + 1, 0, 1))
        .unwrap_or(Flow::Normal);
    for (param, old) in saved {
        match old {
            Some(v) => { vars.insert(param, v); }
            None => { vars.remove(&param); }
        }
    }
    match flow {
        Flow::Return(v) => Ok(v),
        _ => Ok(Value::Num(0.0)),
    }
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
/// 数学函数代码生成（三角函数角度制，与 Scratch 一致）
fn math_func_code(name: &str, inner: &str) -> String {
    match name {
        "向下取整" | "取整" => format!("math.floor({inner})"),
        "向上取整" => format!("math.ceil({inner})"),
        "四舍五入" => format!("round({inner})"),
        "平方根" => format!("math.sqrt({inner})"),
        "正弦" => format!("math.sin(math.radians({inner}))"),
        "余弦" => format!("math.cos(math.radians({inner}))"),
        "正切" => format!("math.tan(math.radians({inner}))"),
        "自然对数" => format!("math.log({inner})"),
        "常用对数" => format!("math.log10({inner})"),
        _ => format!("abs({inner})"),
    }
}
/// 数学函数试运行求值：定义域错误真报错，不装样子
fn math_func_eval(name: &str, n: f64) -> Result<f64, String> {
    Ok(match name {
        "向下取整" | "取整" => n.floor(),
        "向上取整" => n.ceil(),
        "四舍五入" => n.round(),
        "平方根" => {
            if n < 0.0 { return Err("定义域错误：负数不能开平方根".into()); }
            n.sqrt()
        }
        "正弦" => n.to_radians().sin(),
        "余弦" => n.to_radians().cos(),
        "正切" => n.to_radians().tan(),
        "自然对数" => {
            if n <= 0.0 { return Err("定义域错误：对数的真数必须大于 0".into()); }
            n.ln()
        }
        "常用对数" => {
            if n <= 0.0 { return Err("定义域错误：对数的真数必须大于 0".into()); }
            n.log10()
        }
        _ => n.abs(),
    })
}
/// 收集画布上所有模块定义（递归 next/body/body2）
fn collect_modules(block: &Block, map: &mut HashMap<String, Block>) {
    if block.kind == "module_def" {
        map.insert(block.var().to_string(), block.clone());
    }
    if let Some(body) = &block.body { collect_modules(body, map); }
    if let Some(body2) = &block.body2 { collect_modules(body2, map); }
    if let Some(next) = &block.next { collect_modules(next, map); }
}

struct Section { title: &'static str, blocks: Vec<Block> }
struct Category { name: &'static str, colour: [u8; 3], sections: Vec<Section> }

fn categories() -> Vec<Category> {
    let m = [10,132,255]; let s = [100,210,255]; let l = [255,159,10];
    let r = [94,92,230]; let g = [48,209,88]; let d = [175,82,222];
    vec![
        Category { name: "硬件", colour: m, sections: vec![] },
        Category { name: "感知", colour: s, sections: vec![] },
        Category { name: "逻辑", colour: l, sections: vec![
            Section { title: "程序入口", blocks: vec![
                Block::new("program_start", "程序开始", [255, 191, 0], ""),
            ]},
            Section { title: "条件判断", blocks: vec![
                Block::new("if", "如果", l, ""),
                Block::new("if_else", "如果否则", l, ""),
                Block::new("elif", "否则如果", l, ""),
            ]},
            Section { title: "逻辑运算", blocks: vec![
                Block::new("logic_op", "与或", l, "与"),
                Block::new("logic_not", "非", l, ""),
                Block::new("logic_bool", "真假", l, "真"),
            ]},
            Section { title: "输出与等待", blocks: vec![
                Block::new("text_print", "输出", l, ""),
                Block::new("time_wait", "等待", l, ""),
            ]},
            Section { title: "函数", blocks: vec![
                Block::new("return", "返回", l, ""),
            ]},
            Section { title: "注释", blocks: vec![
                Block::new("comment", "注释", l, ""),
            ]},
        ]},
        Category { name: "循环", colour: r, sections: vec![
            Section { title: "循环", blocks: vec![
                Block::new("repeat", "重复执行", r, ""),
                Block::new("while", "当", r, ""),
                Block::new("for_each", "遍历", r, ""),
                Block::new("range", "范围", r, ""),
            ]},
            Section { title: "循环控制", blocks: vec![
                Block::new("break", "跳出循环", r, ""),
                Block::new("continue", "继续", r, ""),
            ]},
        ]},
        Category { name: "数学", colour: g, sections: vec![
            Section { title: "数值与比较", blocks: vec![
                Block::new("math_number", "数字", g, "50"),
                Block::new("compare", "比较", g, "<"),
            ]},
            Section { title: "运算", blocks: vec![
                Block::new("math_arith", "运算", g, "+"),
                Block::new("math_round", "四舍五入", g, ""),
            ]},
            Section { title: "数学函数", blocks: vec![
                Block::new("random", "随机", g, ""),
                Block::new("math_func", "数学函数", g, "绝对值"),
            ]},
            Section { title: "文本运算", blocks: vec![
                Block::new("text_join", "连接", g, ""),
                Block::new("text_char", "文本字符", g, ""),
                Block::new("text_len", "文本长度", g, ""),
                Block::new("text_contains", "包含", g, ""),
            ]},
        ]},
        Category { name: "数据", colour: d, sections: vec![
            Section { title: "列表", blocks: vec![
                Block::new("list_create", "列表", d, ""),
                Block::new("list_append", "向", d, ""),
                Block::new("list_get", "取项", d, ""),
                Block::new("list_len", "长度", d, ""),
            ]},
            Section { title: "文本与输入", blocks: vec![
                Block::new("text", "文本", d, ""),
                Block::new("input", "输入", d, ""),
            ]},
        ]},
        // 变量/模块独立分类（内容由列表动态生成，见子功能面板）
        Category { name: "变量", colour: [255,55,95], sections: vec![] },
        Category { name: "模块", colour: [0,168,150], sections: vec![] },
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

/// 某模块的积木：定义（C形打包，参数槽填参数名）/ 调用语句（槽填实参）
/// / 调用表达式（可嵌入参数槽取返回值）
fn module_blocks(name: &str) -> Vec<Block> {
    let c = [0, 168, 150];
    vec![
        Block::var_block("module_def", format!("定义 {name}"), c, "", name),
        Block::var_block("module_call", format!("调用 {name}"), c, "", name),
        Block::var_block("module_call_expr", format!("调用 {name}"), c, "", name),
    ]
}

// ---------- 吸附目标收集 ----------
#[derive(Clone, Copy, PartialEq)]
enum SnapKind { Next, Body, Body2, Input, Input2 }
#[derive(Clone)]
struct SnapTarget { head: usize, path: Vec<u8>, kind: SnapKind, rect: egui::Rect, bool_slot: bool }

/// 收集一个链上所有可吸附位置（画布坐标，未缩放）
fn collect_targets(block: &Block, origin: egui::Pos2, head: usize,
                   path: &mut Vec<u8>, out: &mut Vec<SnapTarget>) {
    // 双槽表达式左右值槽（比较/逻辑/四则/取项/范围/随机）
    if block.is_binary_expr() {
        let mut lp = path.clone(); lp.push(2);
        let bool_slot = matches!(block.kind.as_str(),
            "logic_and" | "logic_or" | "logic_op");
        out.push(SnapTarget { head, path: lp, kind: SnapKind::Input,
            rect: block.cmp_left_rect(origin), bool_slot });
        let mut rp = path.clone(); rp.push(3);
        out.push(SnapTarget { head, path: rp, kind: SnapKind::Input2,
            rect: block.cmp_right_rect(origin), bool_slot });
    }
    // 单槽表达式槽（非/长度/绝对值/取整/调用表达式）
    if block.is_unary_expr() {
        let mut lp = path.clone(); lp.push(2);
        out.push(SnapTarget { head, path: lp, kind: SnapKind::Input,
            rect: block.not_slot_rect(origin),
            bool_slot: block.kind == "logic_not" });
    }
    // 参数槽（语句/C形头部右侧；模块定义参数名槽不吸附表达式）
    if block.shape() != Shape::Expr && block.has_param()
        && block.kind != "module_def" {
        let slot = block.slot_rect(origin);
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Input, rect: slot, bool_slot: block.is_condition_slot() });
    }
    // C形内部
    if block.shape() == Shape::CBlock {
        let inner_h = block.body.as_ref().map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H);
        let inner = egui::Rect::from_min_size(
            origin + egui::vec2(INDENT, BLOCK_H), egui::vec2(block.width() - INDENT, inner_h));
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Body, rect: inner, bool_slot: false });
        if let Some(body) = &block.body {
            path.push(1);
            collect_targets(body, origin + egui::vec2(INDENT, BLOCK_H), head, path, out);
            path.pop();
        }
        // if-else/elif 第二腔（否则分支）
        if block.has_else_branch() {
            let inner2 = egui::Rect::from_min_size(
                origin + block.body2_offset(),
                egui::vec2(block.width() - INDENT, block.body2_h()));
            out.push(SnapTarget { head, path: path.clone(),
                kind: SnapKind::Body2, rect: inner2, bool_slot: false });
            if let Some(body2) = &block.body2 {
                path.push(4);
                collect_targets(body2, origin + block.body2_offset(),
                                head, path, out);
                path.pop();
            }
        }
    }
    if let Some(e) = &block.input {
        let eorigin = block.input_origin(origin);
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
                out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Next, rect: tail, bool_slot: false });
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
    if block.is_binary_expr() {
        if block.input.is_some() && block.cmp_left_rect(origin).contains(point) {
            let mut p = path.clone(); p.push(2); return Some(p);
        }
        if block.input2.is_some() && block.cmp_right_rect(origin).contains(point) {
            let mut p = path.clone(); p.push(3); return Some(p);
        }
    }
    if block.is_unary_expr() && block.input.is_some()
        && block.not_slot_rect(origin).contains(point) {
        let mut p = path.clone(); p.push(2); return Some(p);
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
        if let Some(body2) = &block.body2 {
            path.push(4);
            let hit = hit_path(body2, origin + block.body2_offset(), point, path);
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
    // 先查子级（深层优先）；嵌入块按 EMBED_SCALE 缩放绘制，
    // 点击坐标逆变换回嵌入块坐标系，子槽可直接点填
    if let Some(e) = &block.input {
        let eo = block.input_origin(origin);
        let local = eo + (point - eo) / EMBED_SCALE;
        path.push(2);
        let hit = find_slot(e, eo, local, path);
        path.pop();
        if hit.is_some() { return hit; }
    }
    if let Some(e) = &block.input2 {
        let rect = block.cmp_right_rect(origin);
        let eo = rect.min + egui::vec2(
            ((rect.width() - e.width() * EMBED_SCALE) / 2.0).max(0.0), 0.0);
        let local = eo + (point - eo) / EMBED_SCALE;
        path.push(3);
        let hit = find_slot(e, eo, local, path);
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
        if let Some(body2) = &block.body2 {
            path.push(4);
            let hit = find_slot(body2, origin + block.body2_offset(), point, path);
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
    if block.is_binary_expr() {
        if block.input.is_none() && block.cmp_left_rect(origin).contains(point) {
            return Some((path.clone(), EditField::Left));
        }
        if block.input2.is_none() && block.cmp_right_rect(origin).contains(point) {
            return Some((path.clone(), EditField::Right));
        }
    } else if block.is_unary_expr() {
        if block.input.is_none() && block.not_slot_rect(origin).contains(point) {
            return Some((path.clone(), EditField::Left));
        }
    } else if block.is_two_slot()
        && block.first_slot_rect(origin).contains(point) {
        return Some((path.clone(), EditField::Left));
    } else if matches!(block.kind.as_str(),
                       "math_number" | "list_create" | "text" | "input") {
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
        4 => match &block.body2 {
            Some(body2) => egui::Pos2::ZERO + block.body2_offset()
                + path_origin(body2, &path[1..]).to_vec2(),
            None => egui::Pos2::ZERO,
        },
        3 => block.cmp_right_rect(egui::Pos2::ZERO).min
            + match &block.input2 {
                Some(e) => path_origin(e, &path[1..]).to_vec2(),
                None => egui::Vec2::ZERO,
            },
        _ => block.input_origin(egui::Pos2::ZERO)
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
/// 嵌套层级色阶：同色系逐层加深（每层 -8% 明度，下限 62%），
/// 同分类嵌套（如如果套如果）也能一眼分清层级
fn depth_factor(depth: usize) -> f32 {
    (1.0 - depth as f32 * 0.08).max(0.62)
}
fn tab_points(origin: egui::Pos2, y: f32, zoom: f32) -> Vec<egui::Pos2> {
    vec![
        origin + egui::vec2(18.0*zoom, y),
        origin + egui::vec2(44.0*zoom, y),
        origin + egui::vec2(39.0*zoom, y + 7.0*zoom),
        origin + egui::vec2(23.0*zoom, y + 7.0*zoom),
    ]
}

// ---------- SVG 矢量积木轮廓（resvg 渲染 + 纹理缓存） ----------
type TexCache = HashMap<String, egui::TextureHandle>;

fn hex(c: [u8;3], f: f32) -> String {
    format!("#{:02x}{:02x}{:02x}", (c[0] as f32*f) as u8, (c[1] as f32*f) as u8, (c[2] as f32*f) as u8)
}

/// 生成积木轮廓 SVG：贝塞尔凹口/凸口，Scratch 风格
fn block_svg(block: &Block, depth: usize) -> (String, f32, f32) {
    let w = block.width();
    let fill = hex(block.colour, depth_factor(depth));
    // 边框随层级加深加粗，内层轮廓更醒目
    let stroke = hex(block.colour, (0.68 - depth as f32 * 0.06).max(0.40));
    let stroke_w = 1.2 + depth as f32 * 0.3;
    // 凹口/凸口收窄（18..44），圆角 8，内腔四角圆润过渡
    let path = if block.is_bool_expr() {
        // 布尔六边形：两端尖角，与数值胶囊形状互斥
        let h = EXPR_H;
        let tip = h / 2.0;
        format!("M {tip} 1 H {x} L {w1} {mid} L {x} {h1} H {tip} L 1 {mid} Z",
            x = w - tip, w1 = w - 1.0, mid = h / 2.0, h1 = h - 1.0)
    } else if block.is_hat() {
        // 帽子入口：顶部大圆弧圆顶、无上凹口，下方凸口照常拼接
        let h = BLOCK_H;
        format!("M 1 {hb} Q 1 2 {dome} 2 H {wr} Q {w1} 2 {w1} 12 V {hb}                  Q {w1} {h1} {wr} {h1} H 44 L 39 {hp} H 23 L 18 {h1} H 11                  Q 1 {h1} 1 {hb} Z",
            dome = (w * 0.38).max(46.0), wr = w - 11.0, w1 = w - 1.0,
            hb = h - 11.0, h1 = h - 1.0, hp = h + 5.0)
    } else { match block.shape() {
        Shape::Expr => {
            let h = EXPR_H;
            format!("M {r} 1 H {x} A {r} {r} 0 0 1 {x} {h1} H {r} A {r} {r} 0 0 1 {r} 1 Z",
                r = h/2.0, x = w - h/2.0, h1 = h - 1.0)
        }
        Shape::Statement => {
            let h = BLOCK_H;
            format!("M 11 1 H 18 L 23 7 H 39 L 44 1 H {wr} Q {w1} 1 {w1} 11 V {hb} \
                     Q {w1} {h1} {wr} {h1} H 44 L 39 {hp} H 23 L 18 {h1} H 11 \
                     Q 1 {h1} 1 {hb} V 11 Q 1 1 11 1 Z",
                wr = w - 11.0, w1 = w - 1.0, hb = h - 11.0, h1 = h - 1.0, hp = h + 5.0)
        }
        Shape::CBlock => {
            let inner = block.body_h();
            let total = block.height();
            let y1 = BLOCK_H; let y2 = BLOCK_H + inner;
            if block.has_else_branch() {
                // 双腔：头部 / 第一腔 / 否则横栏 / 第二腔 / 底栏
                let y3 = y2 + ELSE_BAR;
                let y4 = y3 + block.body2_h();
                format!("M 9 1 H 18 L 23 7 H 39 L 44 1 H {wr} Q {w1} 1 {w1} 9 V {y1a} \
                         Q {w1} {y1} {wr} {y1} H {indr} Q {ind} {y1} {ind} {y1b} \
                         V {y2a} Q {ind} {y2} {indr} {y2} H {wr} Q {w1} {y2} {w1} {y2b} \
                         V {y3a} Q {w1} {y3} {wr} {y3} H {indr} Q {ind} {y3} {ind} {y3b} \
                         V {y4a} Q {ind} {y4} {indr} {y4} H {wr} \
                         Q {w1} {y4} {w1} {y4b} V {tb} Q {w1} {t1} {wr} {t1} H 44 \
                         L 39 {tp} H 23 L 18 {t1} H 9 Q 1 {t1} 1 {tb} V 9 Q 1 1 9 1 Z",
                    wr = w - 9.0, w1 = w - 1.0, y1a = y1 - 9.0,
                    ind = INDENT + 2.0, indr = INDENT + 10.0,
                    y1b = y1 + 8.0, y2a = y2 - 8.0, y2b = y2 + 9.0,
                    y3a = y3 - 9.0, y3b = y3 + 8.0, y4a = y4 - 8.0, y4b = y4 + 9.0,
                    tb = total - 9.0, t1 = total - 1.0, tp = total + 5.0)
            } else {
                format!("M 9 1 H 18 L 23 7 H 39 L 44 1 H {wr} Q {w1} 1 {w1} 9 V {y1a} \
                         Q {w1} {y1} {wr} {y1} H {indr} Q {ind} {y1} {ind} {y1b} \
                         V {y2a} Q {ind} {y2} {indr} {y2} H {wr} Q {w1} {y2} {w1} {y2b} \
                         V {tb} Q {w1} {t1} {wr} {t1} H 44 L 39 {tp} H 23 L 18 {t1} H 9 \
                         Q 1 {t1} 1 {tb} V 9 Q 1 1 9 1 Z",
                    wr = w - 9.0, w1 = w - 1.0, y1a = y1 - 9.0,
                    ind = INDENT + 2.0, indr = INDENT + 10.0,
                    y1b = y1 + 8.0, y2a = y2 - 8.0, y2b = y2 + 9.0,
                    tb = total - 9.0, t1 = total - 1.0, tp = total + 5.0)
            }
        }
    } };
    let h = match block.shape() {
        Shape::Expr => EXPR_H,
        Shape::Statement => BLOCK_H + 6.0,
        Shape::CBlock => block.height() + 6.0,
    };
    (format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' \
               viewBox='0 0 {w} {h}'><path d='{path}' fill='{fill}' \
               stroke='{stroke}' stroke-width='{stroke_w}' stroke-linejoin='round'/></svg>"),
     w, h)
}

fn block_texture(ctx: &egui::Context, cache: &mut TexCache, block: &Block,
                 zoom: f32, depth: usize)
    -> Option<(egui::TextureHandle, egui::Vec2)> {
    // 缩放量化到 0.25 档，动画/缩放过程命中缓存，不逐帧重渲染 SVG
    let scale = ((zoom * 2.0).clamp(0.5, 4.0) * 4.0).round() / 4.0;
    let key = format!("{}-{:?}-{}x{}-{:?}-d{}-{:.2}", block.kind, block.shape(),
        block.width() as i32, block.height() as i32, block.colour, depth, scale);
    if let Some(t) = cache.get(&key) {
        return Some((t.clone(), t.size_vec2() / scale));
    }
    let (svg, w, h) = block_svg(block, depth);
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

/// 白色粗体字：同字双绘微偏移模拟粗体（系统字体无独立粗体字重时也醒目）
fn bold_text(painter: &egui::Painter, pos: egui::Pos2, anchor: egui::Align2,
             text: &str, size: f32, zoom: f32) {
    let font = egui::FontId::proportional(size * zoom);
    painter.text(pos, anchor, text, font.clone(), egui::Color32::WHITE);
    painter.text(pos + egui::vec2(0.55 * zoom, 0.0), anchor, text, font,
        egui::Color32::WHITE);
}
/// 六边形点列（布尔块/条件槽）
fn hexagon_points(rect: egui::Rect) -> Vec<egui::Pos2> {
    let tip = (rect.height() / 2.0).min(rect.width() / 3.0);
    vec![
        egui::pos2(rect.left() + tip, rect.top()),
        egui::pos2(rect.right() - tip, rect.top()),
        egui::pos2(rect.right(), rect.center().y),
        egui::pos2(rect.right() - tip, rect.bottom()),
        egui::pos2(rect.left() + tip, rect.bottom()),
        egui::pos2(rect.left(), rect.center().y),
    ]
}
/// 参数槽绘制：空槽白色内嵌胶囊+深色字；嵌入布尔块画六边形；
/// 条件空槽画白色六边形，形状本身提示只能放布尔块
fn draw_slot(ctx: &egui::Context, cache: &mut TexCache,
             painter: &egui::Painter, slot: egui::Rect, zoom: f32, depth: usize,
             input: &Option<Box<Block>>, text: &str, bool_slot: bool) {
    match input {
        Some(e) => {
            // 嵌入块完整递归绘制自身槽位（比较左右框/运算左右框/逻辑双槽
            // 都在），按槽高缩放并居中，不再只画 expr_text 导致输入框消失
            let scale = slot.height() / e.height();
            let origin = slot.min + egui::vec2(
                ((slot.width() - e.width() * scale) / 2.0).max(0.0), 0.0);
            draw_block_depth(ctx, cache, painter, e, origin, scale, depth + 1);
        }
        None => {
            if bool_slot {
                painter.add(egui::Shape::convex_polygon(hexagon_points(slot),
                    egui::Color32::WHITE,
                    egui::Stroke::new(1.2,
                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 60))));
            } else {
                painter.rect_filled(slot, slot.height() / 2.0, egui::Color32::WHITE);
                painter.rect_stroke(slot, slot.height() / 2.0,
                    egui::Stroke::new(1.0,
                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 55)));
            }
            painter.text(slot.center(), egui::Align2::CENTER_CENTER, text,
                egui::FontId::proportional(14.0 * zoom),
                egui::Color32::from_rgb(51, 51, 51));
        }
    }
}
fn draw_block(ctx: &egui::Context, cache: &mut TexCache, painter: &egui::Painter,
              block: &Block, origin: egui::Pos2, zoom: f32) {
    draw_block_depth(ctx, cache, painter, block, origin, zoom, 0);
}

/// depth = C形嵌套层级（链头 0，body 内 +1，next 同级不变）。
/// 绘制顺序：先 next（凸口压凹口）→ 本体 → 内腔底色/引导线 → body，
/// 内层永远画在父框之上，不遮挡不溢出。
fn draw_block_depth(ctx: &egui::Context, cache: &mut TexCache, painter: &egui::Painter,
              block: &Block, origin: egui::Pos2, zoom: f32, depth: usize) {
    if let Some(next) = &block.next {
        draw_block_depth(ctx, cache, painter, next,
            origin + egui::vec2(0.0, block.height()*zoom), zoom, depth);
    }
    if let Some((tex, size)) = block_texture(ctx, cache, block, zoom, depth) {
        let rect = egui::Rect::from_min_size(origin, size * zoom);
        let uv = egui::Rect::from_min_max(egui::pos2(0.0,0.0), egui::pos2(1.0,1.0));
        // 柔和阴影随层级加深，内层浮起感更强
        let shadow_a = (22 + depth * 10).min(70) as u8;
        painter.image(tex.id(), rect.translate(egui::vec2(2.0, 3.5)*zoom), uv,
            egui::Color32::from_rgba_unmultiplied(0,0,0,shadow_a));
        painter.image(tex.id(), rect, uv, egui::Color32::WHITE);
    }
    match block.shape() {
        Shape::Expr => {
            if block.is_binary_expr() {
                if block.binary_label_w() > 0.0 {
                    bold_text(painter, origin + egui::vec2(12.0*zoom, EXPR_H*zoom/2.0),
                        egui::Align2::LEFT_CENTER, &block.label, 14.5, zoom);
                }
                let bool_slot = matches!(block.kind.as_str(),
                    "logic_and" | "logic_or" | "logic_op");
                for (rect0, text, input) in [
                    (block.cmp_left_rect(egui::Pos2::ZERO), &block.left_text, &block.input),
                    (block.cmp_right_rect(egui::Pos2::ZERO), &block.right_text, &block.input2),
                ] {
                    let slot = egui::Rect::from_min_size(
                        origin + rect0.min.to_vec2()*zoom, rect0.size()*zoom);
                    draw_slot(ctx, cache, painter, slot, zoom, depth, input, text, bool_slot);
                }
                let op_center = origin + egui::vec2(
                    (block.expr_pad() + block.binary_label_w() + block.cmp_left_w()
                        + block.op_w()/2.0)*zoom, EXPR_H*zoom/2.0);
                bold_text(painter, op_center, egui::Align2::CENTER_CENTER,
                    block.op_display(), 15.5, zoom);
                if !block.binary_suffix().is_empty() {
                    bold_text(painter, origin + egui::vec2(
                        (block.width() - block.expr_pad()
                            - Block::text_w(block.binary_suffix()) / 2.0 - 2.0)*zoom,
                        EXPR_H*zoom/2.0),
                        egui::Align2::CENTER_CENTER, block.binary_suffix(),
                        14.5, zoom);
                }
            } else if block.is_unary_expr() {
                let lx = if block.is_bool_expr() { 18.0 } else { 14.0 };
                bold_text(painter, origin + egui::vec2(lx*zoom, EXPR_H*zoom/2.0),
                    egui::Align2::LEFT_CENTER, &block.unary_label(), 14.5, zoom);
                let slot0 = block.not_slot_rect(egui::Pos2::ZERO);
                let slot = egui::Rect::from_min_size(
                    origin + slot0.min.to_vec2()*zoom, slot0.size()*zoom);
                draw_slot(ctx, cache, painter, slot, zoom, depth, &block.input,
                    &block.left_text, block.kind == "logic_not");
            } else {
                let rect = egui::Rect::from_min_size(origin,
                    egui::vec2(block.width()*zoom, EXPR_H*zoom));
                bold_text(painter, rect.center(), egui::Align2::CENTER_CENTER,
                    &block.expr_text(), 14.5, zoom);
            }
        }
        Shape::Statement | Shape::CBlock => {
            let label_y = if block.is_hat() { BLOCK_H*zoom/2.0 + 4.0*zoom }
                else { BLOCK_H*zoom/2.0 };
            bold_text(painter, origin + egui::vec2(14.0*zoom, label_y),
                egui::Align2::LEFT_CENTER, &block.prefix_label(), 15.5, zoom);
            if block.is_two_slot() {
                let first0 = block.first_slot_rect(egui::Pos2::ZERO);
                let first = egui::Rect::from_min_size(
                    origin + first0.min.to_vec2()*zoom, first0.size()*zoom);
                draw_slot(ctx, cache, painter, first, zoom, depth, &None,
                    &block.left_text, false);
                let mid_x = block.slot_x() + block.first_slot_w() + 6.0;
                bold_text(painter, origin + egui::vec2(mid_x*zoom, BLOCK_H*zoom/2.0),
                    egui::Align2::LEFT_CENTER, block.two_slot_mid(), 15.5, zoom);
            }
            if block.has_param() {
                let slot0 = block.slot_rect(egui::Pos2::ZERO);
                let slot = egui::Rect::from_min_size(
                    origin + slot0.min.to_vec2()*zoom, slot0.size()*zoom);
                draw_slot(ctx, cache, painter, slot, zoom, depth, &block.input,
                    &block.value, block.is_condition_slot());
            }
            if !block.suffix().is_empty() && block.has_param() {
                let sx = block.slot_x() + block.slot_w() + 7.0;
                bold_text(painter, origin + egui::vec2(sx*zoom, BLOCK_H*zoom/2.0),
                    egui::Align2::LEFT_CENTER, block.suffix(), 15.5, zoom);
            }
            if block.shape() == Shape::CBlock {
                let inner_h = block.body.as_ref()
                    .map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H);
                let cavity = egui::Rect::from_min_size(
                    origin + egui::vec2((INDENT + 2.0)*zoom, BLOCK_H*zoom),
                    egui::vec2((block.width() - INDENT - 8.0)*zoom, inner_h*zoom));
                let cavity_a = (14 + depth * 14).min(70) as u8;
                painter.rect_filled(cavity, 8.0*zoom,
                    egui::Color32::from_rgba_unmultiplied(0, 0, 0, cavity_a));
                let gx = origin.x + (INDENT - 8.0)*zoom;
                painter.line_segment(
                    [egui::pos2(gx, origin.y + BLOCK_H*zoom),
                     egui::pos2(gx, origin.y + (BLOCK_H + inner_h)*zoom)],
                    egui::Stroke::new((1.6 + depth as f32 * 0.5)*zoom,
                        darken(block.colour, (0.55 - depth as f32 * 0.06).max(0.32))));
                if let Some(body) = &block.body {
                    draw_block_depth(ctx, cache, painter, body,
                        origin + egui::vec2(INDENT*zoom, BLOCK_H*zoom), zoom, depth + 1);
                }
                if block.has_else_branch() {
                    let else_y = BLOCK_H + inner_h;
                    bold_text(painter,
                        origin + egui::vec2(14.0*zoom,
                            (else_y + ELSE_BAR / 2.0)*zoom),
                        egui::Align2::LEFT_CENTER, "否则", 15.5, zoom);
                    let cavity2 = egui::Rect::from_min_size(
                        origin + egui::vec2((INDENT + 2.0)*zoom,
                            (else_y + ELSE_BAR)*zoom),
                        egui::vec2((block.width() - INDENT - 8.0)*zoom,
                                   block.body2_h()*zoom));
                    painter.rect_filled(cavity2, 8.0*zoom,
                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, cavity_a));
                    painter.line_segment(
                        [egui::pos2(gx, origin.y + (else_y + ELSE_BAR)*zoom),
                         egui::pos2(gx, origin.y
                             + (else_y + ELSE_BAR + block.body2_h())*zoom)],
                        egui::Stroke::new((1.6 + depth as f32 * 0.5)*zoom,
                            darken(block.colour,
                                   (0.55 - depth as f32 * 0.06).max(0.32))));
                    if let Some(body2) = &block.body2 {
                        draw_block_depth(ctx, cache, painter, body2,
                            origin + block.body2_offset()*zoom, zoom, depth + 1);
                    }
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


/// 菜单内联下拉选项：选项就在菜单框内展开，不用独立弹出层。
/// 这样改属性时点击落在菜单内，菜单保持打开可连续改多个属性；
/// 点菜单外/右键/Esc 才关闭（见右键菜单关闭判定）。
fn menu_options(ui: &mut egui::Ui, options: &[&str], cur: &str) -> Option<String> {
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        for op in options {
            if ui.selectable_label(*op == cur, *op).clicked() {
                chosen = Some(op.to_string());
            }
        }
    });
    chosen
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
    // 一体化长列表只对前 12 块做错峰入场，后面大类不延迟
    let t = ((now - open_time) as f32 - bi.min(12) as f32 * 0.04) / 0.22;
    let prog = ease_out_cubic(t);
    if prog < 1.0 { ctx.request_repaint(); }
    let scale = (212.0 / b.width()).min(1.0);
    let size = egui::vec2(b.width()*scale, b.height()*scale + 8.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect.expand(16.0));
    let offset = egui::vec2(-(1.0 - prog) * 28.0, (1.0 - prog) * 10.0);
    // 长列表只绘制视口内积木，滚动不掉帧
    if rect.intersects(ui.clip_rect()) {
        // 入场只做位移不改缩放，避免每帧纹理缓存失效重渲染 SVG（掉帧主因）
        draw_block(ctx, cache, &painter, b, rect.min + offset, scale);
    }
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
/// 存档文件格式（JSON）
#[derive(Clone, Serialize, Deserialize)]
struct Project {
    version: String,
    canvas: Vec<Block>,
    variables: Vec<String>,
    modules: Vec<String>,
}

/// 代码生成目标语言
#[derive(Clone, Copy, PartialEq)]
enum TargetLang { Python, MicroPython }
impl TargetLang {
    fn name(&self) -> &'static str {
        match self { TargetLang::Python => "Python", TargetLang::MicroPython => "MicroPython" }
    }
}

fn autosave_path() -> std::path::PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(home).join(".robotblocks").join("autosave.json")
}

fn settings_path() -> std::path::PathBuf {
    autosave_path().with_file_name("settings.json")
}
fn load_auto_update() -> bool {
    std::fs::read_to_string(settings_path()).ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("auto_update").and_then(|b| b.as_bool()))
        .unwrap_or(false)
}
fn save_auto_update(on: bool) {
    let path = settings_path();
    if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
    let _ = std::fs::write(&path,
        serde_json::json!({ "auto_update": on }).to_string());
}
/// 解析版本号 "v0.31" / "0.31.1" 为数字段
fn parse_version(text: &str) -> Vec<u32> {
    text.trim().trim_start_matches('v').split('.')
        .map(|p| p.chars().take_while(|c| c.is_ascii_digit())
            .collect::<String>().parse::<u32>().unwrap_or(0))
        .collect()
}
fn version_newer(latest: &str, current: &str) -> bool {
    let (a, b) = (parse_version(latest), parse_version(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0),
                      b.get(i).copied().unwrap_or(0));
        if x != y { return x > y; }
    }
    false
}
/// 查询 GitHub Releases 最新版（阻塞调用，须在线程里跑）。
/// 只提示不下载安装；网络失败/无发布如实返回说明。
fn check_latest_version() -> String {
    let url = "https://api.github.com/repos/xu020301/robot-blocks/releases/latest";
    match ureq::get(url)
        .set("User-Agent", "RobotBlocks")
        .set("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(10))
        .call() {
        Ok(resp) => match resp.into_string() {
            Ok(text) => {
                let tag = serde_json::from_str::<serde_json::Value>(&text).ok()
                    .and_then(|v| v.get("tag_name")
                        .and_then(|t| t.as_str()).map(|t| t.to_string()));
                match tag {
                    Some(tag) if version_newer(&tag, VERSION) =>
                        format!("发现新版本 {tag}（当前 v{VERSION}），\
                                 请到 GitHub Releases 下载"),
                    Some(tag) =>
                        format!("已是最新版本（最新 {tag}，当前 v{VERSION}）"),
                    None => "检查更新失败：响应里没有版本号".into(),
                }
            }
            Err(e) => format!("检查更新失败：读取响应出错 {e}"),
        },
        Err(ureq::Error::Status(404, _)) =>
            "暂无正式发布版本（GitHub Releases 为空）".into(),
        Err(e) => format!("检查更新失败（网络）：{e}"),
    }
}

/// 递归重命名变量/模块引用
fn rename_in_block(b: &mut Block, old: &str, new: &str, is_module: bool) {
    if b.var_name == old {
        let is_mod_block = b.kind.starts_with("module_");
        if is_mod_block == is_module {
            b.var_name = new.to_string();
            b.label = b.label.replace(old, new);
        }
    }
    for child in [&mut b.next, &mut b.body, &mut b.body2, &mut b.input, &mut b.input2] {
        if let Some(c) = child { rename_in_block(c, old, new, is_module); }
    }
}

struct App {
    cats: Vec<Category>,
    selected_cat: Option<usize>,
    canvas: Vec<Block>,
    output: Vec<String>,
    dark: bool,
    undo_stack: Vec<Vec<Block>>,
    redo_stack: Vec<Vec<Block>>,
    term_input: String,
    tex_cache: TexCache,
    selected: Option<usize>,
    zoom: f32,
    pan: egui::Vec2,
    cat_springs: Vec<Spring>,
    flyout_spring: Spring,
    flyout_cat: Option<usize>,
    flyout_jump: Option<usize>, // 一体化面板滚动跳转目标分类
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
    workspace_menu: Option<egui::Pos2>, // 工作区空白右键菜单位置
    workspace_menu_just_opened: bool,
    confirm_delete_all: bool, // 删除全部二次确认
    context_menu_just_opened: bool, // 打开当帧跳过关闭判定，防右键/双击同帧误关
    canvas_rect: Option<egui::Rect>,
    drag_chain: Option<usize>, // 正在拖拽的链（松手判定删除/吸附，不依赖 drag_stopped）
    inline_edit: Option<InlineEdit>, // 点击参数槽的内联编辑
    project_path: Option<std::path::PathBuf>,
    dirty: bool,
    last_hash: u64,
    last_autosave: f64,
    pending_new: bool,
    target_lang: TargetLang,
    rename_input: String,
    serial_ports: Vec<String>,
    serial_selected: String,
    serial_baud: u32,
    serial_conn: Option<Box<dyn serialport::SerialPort>>,
    serial_log: Vec<String>,
    serial_send: String,
    serial_msg: String,
    auto_update: bool,
    update_status: String,
    update_rx: Option<std::sync::mpsc::Receiver<String>>,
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
        // 启动恢复自动保存
        let restored = std::fs::read_to_string(autosave_path()).ok()
            .and_then(|t| serde_json::from_str::<Project>(&t).ok());
        let (canvas0, variables0, modules0, restored_msg) = match restored {
            Some(pr) if !pr.canvas.is_empty() => {
                let n = pr.canvas.len();
                (pr.canvas, pr.variables, pr.modules,
                 format!("已恢复自动保存（{n} 条积木链）"))
            }
            _ => (vec![], vec!["A".into()], vec![], String::new()),
        };
        let auto_update0 = load_auto_update();
        let mut output0 = vec!["RobotBlocks v0.35 就绪".to_string()];
        if !restored_msg.is_empty() { output0.push(restored_msg); }
        let mut app = Self { cats: categories(), selected_cat: None, canvas: canvas0,
               output: output0, dark: false,
               undo_stack: vec![], redo_stack: vec![], term_input: String::new(), tex_cache: HashMap::new(),
               selected: None, zoom: 1.0, pan: egui::Vec2::ZERO,
               cat_springs: vec![Spring::new(1.0); 5],
               flyout_spring: Spring::new(0.0), flyout_cat: None,
               flyout_jump: None,
               flyout_open_time: 0.0, snap_scale: Spring::new(1.0),
               snap_chain: None, snap_flash: 0.0,
               press_springs: HashMap::new(), trash_spring: Spring::new(1.0),
               variables: variables0, new_var_input: String::new(),
               var_msg: String::new(), theme_manual: false, copy_msg: String::new(),
               modules: modules0, new_module_input: String::new(),
               module_msg: String::new(), flyout_drag: None, canvas_rect: None,
               detach_drag: None, detach_grab: egui::Vec2::ZERO, context_menu: None, context_menu_just_opened: false,
               workspace_menu: None, workspace_menu_just_opened: false,
               confirm_delete_all: false,
               drag_chain: None, inline_edit: None,
               project_path: None, dirty: false, last_hash: 0, last_autosave: 0.0,
               pending_new: false, target_lang: TargetLang::Python,
               rename_input: String::new(),
               serial_ports: vec![], serial_selected: String::new(),
               serial_baud: 115200, serial_conn: None, serial_log: vec![],
               serial_send: String::new(), serial_msg: String::new(),
               auto_update: auto_update0, update_status: String::new(),
               update_rx: None };
        if app.auto_update {
            app.start_update_check();
        }
        app
    }
}

impl App {
    /// 线程里查最新版，结果经 channel 回 UI，不卡界面、不自动下载
    fn start_update_check(&mut self) {
        if self.update_rx.is_some() { return; }
        self.update_status = "正在检查更新...".into();
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        self.update_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(check_latest_version());
        });
    }
    fn snapshot(&mut self) {
        self.undo_stack.push(self.canvas.clone());
        if self.undo_stack.len() > 100 { self.undo_stack.remove(0); }
        self.redo_stack.clear(); // 新操作后重做栈失效
    }
    fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.canvas.clone());
            self.canvas = prev;
            self.selected = None;
        }
    }
    fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.canvas.clone());
            self.canvas = next;
            self.selected = None;
        }
    }
    /// 整理积木：散落的链自动排成列，列满换下一列
    fn clean_up(&mut self) {
        self.snapshot();
        let (mut x, mut y, mut col_w) = (60.0f32, 60.0f32, 0.0f32);
        for b in &mut self.canvas {
            let (w, h) = (b.chain_width(), b.chain_height());
            if y > 60.0 && y + h > 820.0 {
                x += col_w + 48.0;
                y = 60.0;
                col_w = 0.0;
            }
            b.x = x;
            b.y = y;
            y += h + 30.0;
            col_w = col_w.max(w);
        }
        self.selected = None;
        self.output.push("已整理积木".into());
    }
    fn project(&self) -> Project {
        Project { version: VERSION.into(), canvas: self.canvas.clone(),
                  variables: self.variables.clone(), modules: self.modules.clone() }
    }
    fn apply_project(&mut self, pr: Project) {
        self.canvas = pr.canvas;
        self.variables = if pr.variables.is_empty() { vec!["A".into()] } else { pr.variables };
        self.modules = pr.modules;
        self.selected = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_hash = self.state_hash();
        self.dirty = false;
    }
    fn state_hash(&self) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let text = serde_json::to_string(&self.project()).unwrap_or_default();
        let mut h = DefaultHasher::new();
        text.hash(&mut h);
        h.finish()
    }
    fn save_to(&mut self, path: std::path::PathBuf) {
        match serde_json::to_string_pretty(&self.project()) {
            Ok(text) => match std::fs::write(&path, text) {
                Ok(()) => {
                    self.output.push(format!("已保存：{}", path.display()));
                    self.project_path = Some(path);
                    self.last_hash = self.state_hash();
                    self.dirty = false;
                }
                Err(e) => self.output.push(format!("错误：保存失败 {e}")),
            },
            Err(e) => self.output.push(format!("错误：序列化失败 {e}")),
        }
    }
    fn write_autosave(&mut self) {
        let path = autosave_path();
        if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
        if let Ok(text) = serde_json::to_string(&self.project()) {
            let _ = std::fs::write(&path, text);
        }
    }
    fn refresh_serial_ports(&mut self) {
        match serialport::available_ports() {
            Ok(ports) => {
                self.serial_ports = ports.iter().map(|p| p.port_name.clone()).collect();
                if self.serial_selected.is_empty() {
                    if let Some(first) = self.serial_ports.first() {
                        self.serial_selected = first.clone();
                    }
                }
                self.serial_msg = if self.serial_ports.is_empty() {
                    "未检测到串口设备".into()
                } else { format!("检测到 {} 个串口", self.serial_ports.len()) };
            }
            Err(e) => self.serial_msg = format!("串口枚举失败：{e}"),
        }
    }
    fn generated_code(&self) -> String {
        let mut code = match self.target_lang {
            TargetLang::Python => String::from(
                "# 目标：Python\nfrom robot import car, servo\nimport time\nimport math\nimport random\n\n"),
            TargetLang::MicroPython => String::from(
                "# 目标：MicroPython（语法子集；random 用 urandom，input/列表方法需板端支持）\nimport time\nimport math\nimport urandom as random\n# from robot import car, servo  # 按板端驱动启用\n\n"),
        };
        // 模块定义先生成，保证调用在定义之后
        for b in &self.canvas {
            if b.kind == "module_def" { code += &b.code(0); code += "\n"; }
        }
        let has_hat = self.canvas.iter().any(|b| b.is_hat());
        for b in &self.canvas {
            if b.shape() != Shape::Expr && b.kind != "module_def"
                && (!has_hat || b.is_hat()) {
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
        let has_hat = blocks.iter().any(|b| b.is_hat());
        if !has_hat {
            self.output.push(
                "提示：没有「程序开始」帽子块，本次执行所有积木链".into());
        }
        for b in &blocks {
            // 有帽子只从帽子链执行；无帽子执行所有链（module_def 的 next 照常跑）
            if b.shape() != Shape::Expr && (!has_hat || b.is_hat()) {
                b.run(&mut vars, &mut self.output, &modules, 0, 0, 0);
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
        // 更新检查结果回 UI
        if let Some(rx) = &self.update_rx {
            match rx.try_recv() {
                Ok(msg) => {
                    self.update_status = msg.clone();
                    self.output.push(msg);
                    self.update_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.update_status = "检查更新失败：线程异常结束".into();
                    self.update_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(
                        std::time::Duration::from_millis(200));
                }
            }
        }
        // 未保存修改检测 + 自动保存（每 5 秒）
        let hash = self.state_hash();
        if self.last_hash == 0 { self.last_hash = hash; }
        self.dirty = hash != self.last_hash;
        if self.dirty && now - self.last_autosave > 5.0 {
            self.last_autosave = now;
            self.write_autosave();
        }
        // 串口接收（非阻塞）
        if let Some(conn) = &mut self.serial_conn {
            let mut buf = [0u8; 1024];
            match conn.read(&mut buf) {
                Ok(n) if n > 0 => {
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    for line in text.lines() {
                        if !line.is_empty() { self.serial_log.push(line.to_string()); }
                    }
                    if self.serial_log.len() > 500 {
                        let excess = self.serial_log.len() - 500;
                        self.serial_log.drain(..excess);
                    }
                }
                _ => {}
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
            if ctx.input(|i| i.modifiers.shift) { self.redo(); } else { self.undo(); }
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y)) {
            self.redo();
        }

        // 顶栏：文件 / 设置 / 串口（试运行/撤回已移到右侧终端区）
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("RobotBlocks");
                ui.label(format!("v{VERSION}"));
                if self.dirty {
                    ui.label(egui::RichText::new("● 未保存")
                        .color(egui::Color32::from_rgb(255, 159, 10)));
                }
                ui.separator();
                ui.menu_button("文件", |ui| {
                    if ui.button("新建").clicked() {
                        if self.dirty && !self.pending_new {
                            self.pending_new = true;
                            self.output.push("有未保存修改，再点一次新建将清空（自动保存仍保留）".into());
                        } else {
                            self.snapshot();
                            self.canvas.clear();
                            self.variables = vec!["A".into()];
                            self.modules.clear();
                            self.project_path = None;
                            self.pending_new = false;
                            self.output.push("已新建空白项目".into());
                        }
                        ui.close_menu();
                    }
                    if ui.button("打开...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("RobotBlocks 项目", &["rblocks", "json"])
                            .pick_file() {
                            match std::fs::read_to_string(&path)
                                .map_err(|e| e.to_string())
                                .and_then(|t| serde_json::from_str::<Project>(&t)
                                    .map_err(|e| e.to_string())) {
                                Ok(pr) => {
                                    self.apply_project(pr);
                                    self.output.push(format!("已打开：{}", path.display()));
                                    self.project_path = Some(path);
                                }
                                Err(e) => self.output.push(format!("错误：打开失败 {e}")),
                            }
                        }
                        ui.close_menu();
                    }
                    if ui.button("保存").clicked() {
                        match self.project_path.clone() {
                            Some(path) => self.save_to(path),
                            None => {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("RobotBlocks 项目", &["rblocks"])
                                    .set_file_name("project.rblocks")
                                    .save_file() {
                                    self.save_to(path);
                                }
                            }
                        }
                        ui.close_menu();
                    }
                    if ui.button("另存为...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("RobotBlocks 项目", &["rblocks"])
                            .set_file_name("project.rblocks")
                            .save_file() {
                            self.save_to(path);
                        }
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.label(if self.dirty { "状态：有未保存修改" } else { "状态：已保存" });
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
                    ui.label("目标语言");
                    for lang in [TargetLang::Python, TargetLang::MicroPython] {
                        if ui.selectable_label(self.target_lang == lang, lang.name()).clicked() {
                            self.target_lang = lang;
                        }
                    }
                });
                ui.menu_button("串口", |ui| {
                    if ui.button("刷新端口").clicked() {
                        self.refresh_serial_ports();
                    }
                    if self.serial_ports.is_empty() {
                        ui.label("未检测到串口设备");
                    }
                    for port in self.serial_ports.clone() {
                        if ui.selectable_label(self.serial_selected == port, &port).clicked() {
                            self.serial_selected = port;
                        }
                    }
                    ui.separator();
                    ui.label("波特率");
                    for baud in [9600u32, 57600, 115200, 230400, 460800, 921600] {
                        if ui.selectable_label(self.serial_baud == baud,
                            baud.to_string()).clicked() {
                            self.serial_baud = baud;
                        }
                    }
                    ui.separator();
                    if self.serial_conn.is_some() {
                        ui.label(format!("已连接 {} @ {}", self.serial_selected, self.serial_baud));
                        if ui.button("断开").clicked() {
                            self.serial_conn = None;
                            self.serial_msg = "串口已断开".into();
                        }
                    } else if ui.button("连接").clicked() {
                        if self.serial_selected.is_empty() {
                            self.refresh_serial_ports();
                        }
                        if self.serial_selected.is_empty() {
                            self.serial_msg = "无可用串口，先接设备再刷新".into();
                        } else {
                            match serialport::new(&self.serial_selected, self.serial_baud)
                                .timeout(std::time::Duration::from_millis(10))
                                .open() {
                                Ok(conn) => {
                                    self.serial_msg = format!(
                                        "已连接 {} @ {}", self.serial_selected, self.serial_baud);
                                    self.serial_conn = Some(conn);
                                }
                                Err(e) => self.serial_msg = format!("连接失败：{e}"),
                            }
                        }
                    }
                    if !self.serial_msg.is_empty() {
                        ui.label(&self.serial_msg);
                    }
                });
                ui.menu_button("关于", |ui| {
                    ui.set_min_width(270.0);
                    ui.heading("RobotBlocks");
                    ui.label(format!("当前版本：v{VERSION}"));
                    ui.label("图形化机器人编程软件（全 Rust）");
                    ui.label("许可证：Apache-2.0");
                    ui.hyperlink_to("GitHub 仓库：xu020301/robot-blocks",
                        "https://github.com/xu020301/robot-blocks");
                    ui.separator();
                    if ui.checkbox(&mut self.auto_update,
                        "自动更新（启动时检查新版本）").changed() {
                        save_auto_update(self.auto_update);
                        if self.auto_update {
                            self.start_update_check();
                        } else {
                            self.update_status =
                                "自动更新已关闭，可手动检查".into();
                        }
                    }
                    ui.label(egui::RichText::new(
                        "只检查并提示，不自动下载安装")
                        .size(11.0).color(ui.visuals().weak_text_color()));
                    if ui.button("检查更新").clicked() {
                        self.start_update_check();
                    }
                    if !self.update_status.is_empty() {
                        ui.label(&self.update_status);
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
                        ui.label(egui::RichText::new("参数：点块上输入框填值，右键/双击改运算符与重命名")
                            .size(11.0).color(ui.visuals().weak_text_color()));
                    }
                }
            });
            ui.add_space(4.0);
        });

        // 右侧代码预览 + 输出 + 真终端
        egui::SidePanel::right("code").exact_width(350.0).resizable(false).show(ctx, |ui| {
            ui.add_space(6.0);
            ui.heading(format!("代码预览（{}）", self.target_lang.name()));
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
                    self.undo();
                }
                if spring_button(ui, &mut self.press_springs, "重做", dt) {
                    self.redo();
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

        // 串口监视（右侧面板底部由终端区下方承载时用独立窗口避免挤压）
        if self.serial_conn.is_some() || !self.serial_log.is_empty() {
            egui::Window::new("串口监视").default_width(360.0).show(ctx, |ui| {
                ui.label(format!("{} @ {}", self.serial_selected, self.serial_baud));
                egui::ScrollArea::vertical().id_salt("serial_log")
                    .max_height(200.0).stick_to_bottom(true).show(ui, |ui| {
                        for line in &self.serial_log { ui.monospace(line); }
                    });
                ui.horizontal(|ui| {
                    let resp = ui.text_edit_singleline(&mut self.serial_send);
                    let send = ui.button("发送").clicked()
                        || (resp.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    if send {
                        let text = format!("{}\r\n", self.serial_send);
                        self.serial_send.clear();
                        if let Some(conn) = &mut self.serial_conn {
                            match conn.write_all(text.as_bytes()) {
                                Ok(()) => self.serial_log.push(format!("> {}", text.trim())),
                                Err(e) => self.serial_msg = format!("发送失败：{e}"),
                            }
                        } else {
                            self.serial_msg = "串口未连接".into();
                        }
                    }
                    if ui.button("清空").clicked() { self.serial_log.clear(); }
                });
            });
        }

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
                    if selected && self.flyout_spring.target > 0.5 {
                        // 再点当前分类收起面板
                        self.selected_cat = None;
                        self.flyout_spring.target = 0.0;
                    } else {
                        // 一体化面板：点分类只滚动跳转到对应段落，不切换页面
                        let was_closed = self.flyout_spring.target < 0.5;
                        self.selected_cat = Some(i);
                        self.flyout_cat = Some(i);
                        self.flyout_jump = Some(i);
                        if was_closed {
                            self.flyout_open_time = now;
                            if self.flyout_spring.value < 0.5 {
                                self.flyout_spring.value = 0.35;
                            }
                        }
                        self.flyout_spring.target = 1.0;
                    }
                }
                ui.add_space(8.0);
            }
        });

        // 子功能面板一体化：全部大类单列长滚动依次衔接，分类标题+分割线；
        // 点左侧分类滚动跳转定位，可上下连续滚动到其他大类功能
        if self.flyout_cat.is_some() {
          if self.flyout_spring.value > 0.02 {
            let panel_w = 232.0 * self.flyout_spring.value.clamp(0.05, 1.05);
            // 先克隆要渲染的数据，避免借用冲突；动作收集后统一执行
            let all_cats: Vec<(&'static str, [u8; 3],
                Vec<(&'static str, Vec<Block>)>)> = self.cats.iter()
                .map(|cat| (cat.name, cat.colour, cat.sections.iter()
                    .map(|sec| (sec.title, sec.blocks.clone())).collect()))
                .collect();
            let jump = self.flyout_jump.take();
            let variables = self.variables.clone();
            let modules = self.modules.clone();
            let mut add_block: Option<Block> = None;
            let mut drag_block: Option<(Block, egui::Vec2)> = None;
            let mut create_var = false;
            let mut delete_var: Option<String> = None;
            let mut create_module = false;
            let mut delete_module: Option<String> = None;
            egui::SidePanel::left("flyout").exact_width(panel_w).resizable(false).show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("flyout_scroll").show(ui, |ui| {
                    let mut bi = 0usize;
                    for (ci, (cat_name, cat_colour, sections))
                        in all_cats.iter().enumerate() {
                    // 大类标题（颜色标记与左侧分类同色）+ 分割线
                    ui.add_space(10.0);
                    let head_resp = ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(
                            egui::vec2(14.0, 14.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 7.0,
                            egui::Color32::from_rgb(
                                cat_colour[0], cat_colour[1], cat_colour[2]));
                        ui.heading(*cat_name);
                    }).response;
                    if jump == Some(ci) {
                        head_resp.scroll_to_me(Some(egui::Align::TOP));
                    }
                    ui.separator();
                    if sections.is_empty() && *cat_name != "变量"
                        && *cat_name != "模块" {
                        ui.add_space(6.0);
                        ui.label("暂无功能");
                    }
                    for (title, blocks) in sections {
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
                    if *cat_name == "变量" {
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
                    }
                    if *cat_name == "模块" {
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
                    } // 全部大类依次衔接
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
            if bg_resp.secondary_clicked() {
                // 工作区空白右键菜单（点在积木上则走积木菜单，不开工作区菜单）
                if let Some(press) = ctx.pointer_latest_pos() {
                    let point = ((press - canvas_rect.min - self.pan)
                        / self.zoom).to_pos2();
                    let on_block = self.canvas.iter().any(|b|
                        hit_path(b, egui::pos2(b.x, b.y), point,
                                 &mut Vec::new()).is_some());
                    if !on_block {
                        if self.workspace_menu.is_some() {
                            self.workspace_menu = None;
                            self.confirm_delete_all = false;
                        } else {
                            self.workspace_menu = Some(press);
                            self.workspace_menu_just_opened = true;
                            self.confirm_delete_all = false;
                            self.context_menu = None;
                        }
                    }
                }
            }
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
            // 功能区 = 画布左侧分类栏+子功能面板区域，拖链松手在此删除
            let over_function_area = |p: egui::Pos2| {
                p.x < canvas_rect.min.x
                    && p.y >= canvas_rect.top() && p.y <= canvas_rect.bottom()
            };
            let near_trash = pointer_down && ctx.pointer_latest_pos()
                .map(|p| trash_rect.contains(p)).unwrap_or(false);
            if pointer_down && (self.drag_chain.is_some()
                || self.detach_drag.is_some()) {
                if let Some(p) = ctx.pointer_latest_pos() {
                    if over_function_area(p) {
                        // 功能区删除提示：左侧区域红色罩（顶层绘制）
                        let fg = ctx.layer_painter(egui::LayerId::new(
                            egui::Order::Foreground,
                            egui::Id::new("function_delete_hint")));
                        fg.rect_filled(egui::Rect::from_min_max(
                            egui::pos2(0.0, canvas_rect.top()),
                            egui::pos2(canvas_rect.min.x, canvas_rect.bottom())),
                            0.0, egui::Color32::from_rgba_unmultiplied(
                                255, 59, 48, 46));
                        fg.text(egui::pos2(canvas_rect.min.x / 2.0,
                                canvas_rect.center().y),
                            egui::Align2::CENTER_CENTER, "松手删除",
                            egui::FontId::proportional(20.0),
                            egui::Color32::from_rgb(255, 59, 48));
                    }
                }
            }
            if near_trash {
                painter.circle_filled(trash_rect.center(), 44.0,
                    egui::Color32::from_rgba_unmultiplied(255, 59, 48, 36));
            }
            let trash_alpha = if near_trash { 130 } else { 45 };
            painter.rect_filled(trash_rect, 14.0,
                egui::Color32::from_rgba_unmultiplied(255, 59, 48, trash_alpha));
            painter.text(trash_rect.center(), egui::Align2::CENTER_CENTER, "删除",
                egui::FontId::proportional(20.0), egui::Color32::WHITE);
            // 缩放按钮：删除区左侧
            let zb_y = canvas_rect.bottom() - 68.0;
            let mut zb_x = canvas_rect.right() - 68.0 - 8.0 - 54.0;
            for label in ["复位", "-", "+"] {
                let rect = egui::Rect::from_min_size(egui::pos2(zb_x, zb_y), egui::vec2(54.0, 54.0));
                let resp = ui.interact(rect, ui.id().with(("zoom_btn", label)), egui::Sense::click());
                let alpha = if resp.hovered() { 90 } else { 45 };
                painter.rect_filled(rect, 14.0,
                    egui::Color32::from_rgba_unmultiplied(120, 120, 128, alpha));
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, label,
                    egui::FontId::proportional(18.0), egui::Color32::WHITE);
                if resp.clicked() {
                    match label {
                        "+" => self.zoom = (self.zoom * 1.15).min(2.5),
                        "-" => self.zoom = (self.zoom / 1.15).max(0.4),
                        _ => { self.zoom = 1.0; self.pan = egui::Vec2::ZERO; }
                    }
                }
                zb_x -= 62.0;
            }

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
                if resp.double_clicked() && self.detach_drag.is_none() {
                    // 双击左键同样打开功能菜单（命中具体子积木）；
                    // 单击槽填值、双击开菜单：双击时取消刚打开的内联编辑
                    if let Some(press) = ctx.pointer_latest_pos() {
                        let point = ((press - canvas_rect.min - pan) / zoom).to_pos2();
                        let path = hit_path(&self.canvas[i],
                            egui::pos2(bx, by), point, &mut Vec::new())
                            .unwrap_or_default();
                        self.selected = Some(i);
                        self.inline_edit = None;
                        self.context_menu = Some((i, path, press));
                        self.context_menu_just_opened = true;
                    }
                }
                if resp.secondary_clicked() && self.detach_drag.is_none() {
                    if self.context_menu.is_some() {
                        // 菜单已打开时再右键 = 取消关闭，不切换目标
                        self.context_menu = None;
                    } else if let Some(press) = ctx.pointer_latest_pos() {
                        // 右键弹出功能菜单（不再直接删除）
                        let point = ((press - canvas_rect.min - pan) / zoom).to_pos2();
                        let path = hit_path(&self.canvas[i],
                            egui::pos2(bx, by), point, &mut Vec::new())
                            .unwrap_or_default();
                        self.selected = Some(i);
                        self.context_menu = Some((i, path, press));
                        self.context_menu_just_opened = true;
                    }
                }
                if self.detach_drag.is_none() && self.drag_chain == Some(i)
                    && (resp.drag_stopped()
                        || ctx.input(|inp| inp.pointer.primary_released())) {
                    self.drag_chain = None;
                    if let Some(p) = ctx.pointer_latest_pos() {
                        if trash_rect.contains(p) || over_function_area(p) {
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
                                &[SnapKind::Body, SnapKind::Body2, SnapKind::Next]
                            };
                            let drag_bool = self.canvas[i].is_bool_expr();
                            let drag_hat = self.canvas[i].is_hat();
                            let drag_flex = matches!(self.canvas[i].kind.as_str(),
                                "var_get" | "module_call_expr");
                            for kind in want {
                                if drag_hat { break; } // 帽子只能作入口，不吸附进任何块
                                if let Some(t) = targets.iter()
                                    .find(|t| t.kind == *kind
                                        && (drag_flex || drag_bool == t.bool_slot
                                            || matches!(t.kind, SnapKind::Body
                                                | SnapKind::Body2 | SnapKind::Next))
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
                        4 => parent.body2.take(),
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
                            if trash_rect.contains(pointer) || over_function_area(pointer) {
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
                                    &[SnapKind::Body, SnapKind::Body2, SnapKind::Next]
                                };
                                let drag_bool = self.canvas[idx].is_bool_expr();
                                let drag_hat = self.canvas[idx].is_hat();
                                let drag_flex = matches!(self.canvas[idx].kind.as_str(),
                                    "var_get" | "module_call_expr");
                                for kind in want {
                                    if drag_hat { break; }
                                    if let Some(t) = targets.iter()
                                        .find(|t| t.kind == *kind
                                            && (drag_flex || drag_bool == t.bool_slot
                                                || matches!(t.kind, SnapKind::Body
                                                    | SnapKind::Body2 | SnapKind::Next))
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
                                    .map(|b| b.is_binary_expr()
                                        || b.is_unary_expr()).unwrap_or(false) =>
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
                            SnapKind::Body2 => match &mut host.body2 {
                                Some(body2) => append_next(body2, dragged),
                                None => host.body2 = Some(Box::new(dragged)),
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
                    EditField::Left if b.is_unary_expr() => b.not_slot_rect(sub),
                    EditField::Left if b.is_two_slot() => b.first_slot_rect(sub),
                    EditField::Left => b.cmp_left_rect(sub),
                    EditField::Right => b.cmp_right_rect(sub),
                    EditField::Value if matches!(b.kind.as_str(),
                        "math_number" | "list_create" | "text" | "input") =>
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

        // 右键功能菜单（置顶层；改属性不关，右键/点菜单外/Esc 关闭）
        if let Some((head, path, pos)) = self.context_menu.clone() {
            if head >= self.canvas.len()
                || self.canvas[head].get_path(&path).is_none() {
                self.context_menu = None;
            } else {
                #[derive(Clone, Copy, PartialEq)]
                enum MenuAction { Copy, Delete, Detach, Rename }
                let mut menu_action: Option<MenuAction> = None;
                let mut close = false;
                let mut menu_pos = pos; // 标题栏拖动后的新位置
                // 归属编号：链号 + 子块路径 + 积木名，如 RB-02-内部>输入
                let menu_title = {
                    let path_name = if path.is_empty() {
                        "头部".to_string()
                    } else {
                        path.iter().map(|c| match c {
                            0 => "下方", 1 => "内部", 2 => "输入",
                            3 => "右输入", 4 => "否则分支", _ => "?",
                        }).collect::<Vec<_>>().join(">")
                    };
                    let block_name = self.canvas[head].get_path(&path)
                        .map(|b| b.prefix_label()).unwrap_or_default();
                    let head_name = self.canvas[head].prefix_label();
                    format!("RB-{:02} · 链「{}」{} · {}",
                            head + 1, head_name, path_name, block_name)
                };
                let has_param = self.canvas[head].get_path(&path)
                    .map(|b| (b.has_param() || b.kind == "logic_bool")
                        && b.kind != "var_get")
                    .unwrap_or(false);
                let area = egui::Area::new(egui::Id::new("block_context_menu"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.set_min_width(190.0);
                            // 标题栏：显示归属编号，按住可拖动属性框
                            let (title_rect, title_resp) = ui.allocate_exact_size(
                                egui::vec2(190.0, 24.0),
                                egui::Sense::click_and_drag());
                            let title_fill = if title_resp.hovered()
                                || title_resp.dragged() {
                                ui.visuals().widgets.hovered.bg_fill
                            } else {
                                ui.visuals().widgets.inactive.bg_fill
                            };
                            ui.painter().rect_filled(title_rect, 6.0, title_fill);
                            ui.painter().text(
                                title_rect.left_center() + egui::vec2(8.0, 0.0),
                                egui::Align2::LEFT_CENTER, &menu_title,
                                egui::FontId::proportional(12.0),
                                ui.visuals().text_color());
                            if title_resp.dragged() {
                                menu_pos += title_resp.drag_delta();
                            }
                            ui.separator();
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
                            // 变量/模块重命名（块身菜单内完成）
                            let rename_target = self.canvas[head].get_path(&path)
                                .and_then(|b| {
                                    if b.kind.starts_with("module_") {
                                        Some((b.var_name.clone(), true))
                                    } else if b.kind.starts_with("var_") {
                                        Some((b.var_name.clone(), false))
                                    } else { None }
                                });
                            if let Some((old_name, _)) = &rename_target {
                                ui.separator();
                                ui.label(format!("重命名 {old_name} 为:"));
                                ui.text_edit_singleline(&mut self.rename_input);
                                if ui.button("应用重命名").clicked() {
                                    menu_action = Some(MenuAction::Rename);
                                    close = true;
                                }
                            }
                            if has_param {
                                ui.separator();
                                ui.label("参数编辑");
                                if let Some(b) = self.canvas[head].get_mut_path(&path) {
                                    if b.is_binary_expr() {
                                        ui.label("左值:");
                                        ui.text_edit_singleline(&mut b.left_text);
                                        // 同类功能下拉切换：比较/四则/逻辑与或
                                        let op_options: &[&str] = match b.kind.as_str() {
                                            "compare" => &["<", ">", "<=", ">=", "==", "!="],
                                            "math_arith" => &["+", "-", "*", "/", "%"],
                                            "logic_op" => &["与", "或"],
                                            _ => &[],
                                        };
                                        if op_options.is_empty() {
                                            ui.label(format!("运算符: {}", b.op_display()));
                                        } else {
                                            let cur_op = if b.kind == "compare" {
                                                b.cmp_op().to_string()
                                            } else {
                                                b.op_display().to_string()
                                            };
                                            if let Some(op) = menu_options(
                                                ui, op_options, &cur_op) {
                                                b.value = op;
                                            }
                                        }
                                        ui.label("右值:");
                                        ui.text_edit_singleline(&mut b.right_text);
                                    } else if b.kind == "logic_bool" {
                                        let cur = b.expr_text();
                                        if let Some(op) = menu_options(
                                            ui, &["真", "假"], &cur) {
                                            b.value = op;
                                        }
                                    } else if b.is_unary_expr() {
                                        if b.kind == "math_func" {
                                            let cur = b.unary_label();
                                            if let Some(op) = menu_options(
                                                ui, MATH_FUNCS, &cur) {
                                                b.value = op;
                                            }
                                        }
                                        ui.label("操作数:");
                                        ui.text_edit_singleline(&mut b.left_text);
                                    } else if b.is_two_slot() {
                                        ui.label(if b.kind == "for_each" {
                                            "变量名:"
                                        } else { "列表名:" });
                                        ui.text_edit_singleline(&mut b.left_text);
                                        ui.label("参数:");
                                        ui.text_edit_singleline(&mut b.value);
                                    } else {
                                        ui.text_edit_singleline(&mut b.value);
                                    }
                                }
                            }
                        });
                    });
                // 关闭判定：改下拉/填参数都在菜单框内，不关闭，可连续改；
                // 右键点击（任意位置）或左键点菜单外（非属性框）才取消。
                if self.context_menu_just_opened {
                    self.context_menu_just_opened = false;
                } else {
                    if ctx.input(|i| i.pointer.secondary_clicked()) {
                        close = true;
                    }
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
                                    4 => { parent.body2 = None; }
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
                                4 => parent.body2.take(),
                                _ => parent.input.take(),
                            });
                        if let Some(mut block) = taken {
                            block.x = origin.x + 24.0;
                            block.y = origin.y + 24.0;
                            self.canvas.push(*block);
                            self.selected = Some(self.canvas.len() - 1);
                        }
                    }
                    Some(MenuAction::Rename) => {
                        let new_name = self.rename_input.trim().to_string();
                        let target = self.canvas[head].get_path(&path).and_then(|b| {
                            if b.kind.starts_with("module_") {
                                Some((b.var_name.clone(), true))
                            } else if b.kind.starts_with("var_") {
                                Some((b.var_name.clone(), false))
                            } else { None }
                        });
                        if let Some((old_name, is_module)) = target {
                            if !new_name.is_empty() && new_name != old_name {
                                self.snapshot();
                                for b in &mut self.canvas {
                                    rename_in_block(b, &old_name, &new_name, is_module);
                                }
                                let list = if is_module {
                                    &mut self.modules
                                } else { &mut self.variables };
                                for n in list.iter_mut() {
                                    if *n == old_name { *n = new_name.clone(); }
                                }
                                self.output.push(format!("已重命名 {old_name} -> {new_name}"));
                            }
                        }
                        self.rename_input.clear();
                    }
                    None => {}
                }
                if close {
                    self.context_menu = None;
                } else if menu_pos != pos {
                    // 拖动标题栏后更新属性框位置（下一帧生效）
                    self.context_menu = Some((head, path.clone(), menu_pos));
                    ctx.request_repaint();
                }
            }
        }

        // 工作区右键菜单：撤销/重做/整理积木/删除全部（计数+二次确认）
        if let Some(pos) = self.workspace_menu {
            #[derive(Clone, Copy, PartialEq)]
            enum WsAction { Undo, Redo, CleanUp, DeleteAll }
            let mut ws_action: Option<WsAction> = None;
            let mut close = false;
            let count = self.canvas.len();
            let area = egui::Area::new(egui::Id::new("workspace_menu"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(170.0);
                        if ui.add_enabled(!self.undo_stack.is_empty(),
                            egui::Button::new("撤销")).clicked() {
                            ws_action = Some(WsAction::Undo);
                            close = true;
                        }
                        if ui.add_enabled(!self.redo_stack.is_empty(),
                            egui::Button::new("重做")).clicked() {
                            ws_action = Some(WsAction::Redo);
                            close = true;
                        }
                        ui.separator();
                        if ui.add_enabled(count > 0,
                            egui::Button::new("整理积木")).clicked() {
                            ws_action = Some(WsAction::CleanUp);
                            close = true;
                        }
                        if self.confirm_delete_all {
                            ui.label(egui::RichText::new(format!(
                                "确定删除全部 {count} 条积木链？"))
                                .color(egui::Color32::from_rgb(255, 59, 48)));
                            ui.horizontal(|ui| {
                                if ui.button("确定删除").clicked() {
                                    ws_action = Some(WsAction::DeleteAll);
                                    close = true;
                                }
                                if ui.button("取消").clicked() {
                                    self.confirm_delete_all = false;
                                }
                            });
                        } else if ui.add_enabled(count > 0, egui::Button::new(
                            format!("删除全部（{count} 条链）"))).clicked() {
                            self.confirm_delete_all = true; // 先确认，不直接删
                        }
                    });
                });
            if self.workspace_menu_just_opened {
                self.workspace_menu_just_opened = false;
            } else {
                if ctx.input(|i| i.pointer.secondary_clicked()) { close = true; }
                if ctx.input(|i| i.pointer.primary_clicked()) {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        if !area.response.rect.contains(pointer) { close = true; }
                    }
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { close = true; }
            }
            match ws_action {
                Some(WsAction::Undo) => self.undo(),
                Some(WsAction::Redo) => self.redo(),
                Some(WsAction::CleanUp) => self.clean_up(),
                Some(WsAction::DeleteAll) => {
                    self.snapshot();
                    self.canvas.clear();
                    self.selected = None;
                    self.context_menu = None;
                    self.inline_edit = None;
                    self.output.push(format!("已删除全部 {count} 条积木链（可撤销）"));
                }
                None => {}
            }
            if close {
                self.workspace_menu = None;
                self.confirm_delete_all = false;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn cblock(kind: &str, label: &str, body: Block) -> Block {
        let mut b = Block::new(kind, label, [255, 159, 10], "");
        b.body = Some(Box::new(body));
        b
    }

    #[test]
    fn empty_slots_uniform() {
        for (kind, label) in [("if", "如果"), ("while", "当"),
                              ("time_wait", "等待"), ("text_print", "输出"),
                              ("repeat", "重复")] {
            assert_eq!(Block::new(kind, label, [0, 0, 0], "").slot_w(), SLOT_W);
        }
        let cmp = Block::new("compare", "比较", [48, 209, 88], "<");
        assert_eq!(cmp.cmp_left_w(), SLOT_W);
        assert_eq!(cmp.cmp_right_w(), SLOT_W);
        // 数字空值与默认 50 同宽
        assert_eq!(Block::new("math_number", "数字", [48, 209, 88], "").width(),
                   Block::new("math_number", "数字", [48, 209, 88], "50").width());
    }

    #[test]
    fn three_level_nesting_layout() {
        let out = Block::new("text_print", "输出", [255, 159, 10], "");
        let l3 = cblock("if", "如果", out);
        let l2 = cblock("repeat", "重复", l3.clone());
        let l1 = cblock("if", "如果", l2.clone());
        // 每层父框宽 >= 缩进 + 子链宽 + 右内边距 10，不溢出
        assert!(l3.width() >= INDENT + out.width() + 10.0);
        assert!(l2.width() >= INDENT + l3.width() + 10.0);
        assert!(l1.width() >= INDENT + l2.width() + 10.0);
        assert!(l1.width() > l2.width() && l2.width() > l3.width());
        // 高度逐层累加：头部 + 内层 + 底栏
        assert_eq!(l1.height(), BLOCK_H + l2.height() + BOTTOM_BAR);
        assert_eq!(l2.height(), BLOCK_H + l3.height() + BOTTOM_BAR);
    }

    #[test]
    fn depth_shading_steps() {
        assert!(depth_factor(0) > depth_factor(1));
        assert!(depth_factor(1) > depth_factor(2));
        assert!(depth_factor(2) > depth_factor(3));
        assert_eq!(depth_factor(20), 0.62);
    }
    fn run_block(b: &Block) -> (HashMap<String, Value>, Vec<String>) {
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        b.run(&mut vars, &mut out, &modules, 0, 0, 0);
        (vars, out)
    }

    #[test]
    fn if_else_elif_code_and_run() {
        let mut elif = Block::new("elif", "否则如果", [255,159,10], "A < 5");
        elif.body = Some(Box::new(Block::new("text_print", "输出", [255,159,10], "2")));
        let mut b = Block::new("if_else", "如果否则", [255,159,10], "A < 0");
        b.body = Some(Box::new(Block::new("text_print", "输出", [255,159,10], "1")));
        b.body2 = Some(Box::new(elif));
        let code = b.code(0);
        assert!(code.contains("if A < 0:"));
        assert!(code.contains("elif A < 5:"));
        // A 未赋值：条件报错不当假
        let (_, out) = run_block(&b);
        assert!(out.iter().any(|l| l.contains("错误")));
        // 纯数字条件报错
        let bad = Block::new("if", "如果", [255,159,10], "5");
        let (_, out) = run_block(&bad);
        assert!(out.iter().any(|l| l.contains("纯数字")));
    }

    #[test]
    fn logic_short_circuit_and_arith() {
        // 与：左假短路，右空不报错
        let mut and = Block::new("logic_and", "与", [255,159,10], "");
        and.left_text = "假".into();
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        assert_eq!(and.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Bool(false)));
        // 除零报错
        let mut div = Block::new("math_div", "除", [48,209,88], "");
        div.left_text = "1".into();
        div.right_text = "0".into();
        assert!(div.eval_expr(&mut vars, &mut out, &modules, 0).is_err());
    }

    #[test]
    fn break_continue_and_for_each() {
        // 遍历范围 1到5，跳过 3（continue），到 4 跳出
        let mut print = Block::new("text_print", "输出", [255,159,10], "i");
        let mut cont = Block::new("continue", "继续", [94,92,230], "");
        cont.next = Some(Box::new(print.clone()));
        let mut if3 = Block::new("if", "如果", [255,159,10], "i == 3");
        if3.body = Some(Box::new(cont));
        let mut brk = Block::new("break", "跳出循环", [94,92,230], "");
        brk.next = Some(Box::new(print));
        let mut if4 = Block::new("if", "如果", [255,159,10], "i == 4");
        if4.body = Some(Box::new(brk));
        if3.next = Some(Box::new(if4));
        let mut range = Block::new("range", "范围", [94,92,230], "");
        range.left_text = "1".into();
        range.right_text = "5".into();
        let mut fe = Block::new("for_each", "遍历", [94,92,230], "");
        fe.left_text = "i".into();
        fe.input = Some(Box::new(range));
        fe.body = Some(Box::new(if3));
        let (_, out) = run_block(&fe);
        assert_eq!(out, vec!["1".to_string(), "2".to_string()]);
        // 循环外 break 报错
        let (_, out) = run_block(&Block::new("break", "跳出循环", [94,92,230], ""));
        assert!(out.iter().any(|l| l.contains("只能用在循环")));
    }

    #[test]
    fn module_params_and_return() {
        // 定义 double(x): 返回 x+x（用变量块拼四则）
        let mut add = Block::new("math_add", "加", [48,209,88], "");
        add.left_text = "x".into();
        add.right_text = "x".into();
        let mut ret = Block::new("return", "返回", [255,159,10], "");
        ret.input = Some(Box::new(add));
        let mut def = Block::var_block("module_def", "定义 double".into(),
                                       [0,168,150], "x", "double");
        def.body = Some(Box::new(ret));
        let mut modules = HashMap::new();
        collect_modules(&def, &mut modules);
        let mut call = Block::var_block("module_call_expr", "调用 double".into(),
                                        [0,168,150], "", "double");
        call.left_text = "21".into();
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        assert_eq!(call.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(42.0)));
        assert!(def.code(0).contains("def double(x):"));
    }

    #[test]
    fn merged_dropdown_blocks() {
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        // 运算块下拉切运算符：7 % 3 = 1，代码同步
        let mut arith = Block::new("math_arith", "运算", [48,209,88], "%");
        arith.left_text = "7".into();
        arith.right_text = "3".into();
        assert_eq!(arith.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(1.0)));
        assert_eq!(arith.expr_code(), "(7 % 3)");
        arith.value = "/".into();
        arith.right_text = "0".into();
        assert!(arith.eval_expr(&mut vars, &mut out, &modules, 0).is_err());
        // 数学函数下拉：取整
        let mut func = Block::new("math_func", "数学函数", [48,209,88], "取整");
        func.left_text = "3.9".into();
        assert_eq!(func.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(3.0)));
        assert_eq!(func.expr_code(), "math.floor(3.9)");
        // 逻辑与或/真假下拉
        let mut op = Block::new("logic_op", "与或", [255,159,10], "或");
        op.left_text = "假".into();
        op.right_text = "真".into();
        assert_eq!(op.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Bool(true)));
        let bool_b = Block::new("logic_bool", "真假", [255,159,10], "假");
        assert_eq!(bool_b.expr_code(), "False");
        // 分类里同类只剩合并块
        let cats = categories();
        let math = cats.iter().find(|c| c.name == "数学").unwrap();
        let kinds: Vec<&str> = math.sections.iter()
            .flat_map(|sec| sec.blocks.iter().map(|b| b.kind.as_str()))
            .collect();
        assert!(kinds.contains(&"math_arith") && !kinds.contains(&"math_add"));
        assert!(kinds.contains(&"math_func") && !kinds.contains(&"math_abs"));
    }

    #[test]
    fn version_compare_and_cblock_proportions() {
        assert!(version_newer("v0.35", "0.33"));
        assert!(version_newer("v1.0", "0.32"));
        assert!(!version_newer("v0.32", "0.32"));
        assert!(!version_newer("v0.31", "0.32"));
        // C形空块自适应紧凑：空腔/底栏收缩，宽度只跟头部走
        let if_b = Block::new("if", "如果", [255,159,10], "");
        assert_eq!(if_b.height(), BLOCK_H + EMPTY_BODY_H + BOTTOM_BAR);
        assert!(if_b.width() <= 150.0, "空如果宽 {}", if_b.width());
        assert_eq!(if_b.slot_w(), 64.0); // 条件六边形槽
        let if_else = Block::new("if_else", "如果否则", [255,159,10], "");
        assert_eq!(if_else.height(),
                   BLOCK_H + EMPTY_BODY_H + ELSE_BAR + EMPTY_BODY_H + BOTTOM_BAR);
        assert!(if_else.width() <= 150.0);
        // 放入积木才撑开：腔高/宽随内容增长
        let mut filled = if_b.clone();
        filled.body = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "")));
        assert!(filled.height() > if_b.height());
        assert!(filled.width() > if_b.width());
        // 遍历双槽不过宽；无参语句贴合标签
        let fe = Block::new("for_each", "遍历", [94,92,230], "");
        assert!(fe.width() <= 200.0, "遍历宽 {}", fe.width());
        let cont = Block::new("continue", "继续", [94,92,230], "");
        assert!(cont.width() <= 90.0, "继续宽 {}", cont.width());
        let repeat = Block::new("repeat", "重复", [94,92,230], "");
        assert!(repeat.width() <= 180.0, "重复宽 {}", repeat.width());
    }

    #[test]
    fn scratch_labels_bool_and_hat() {
        // 学生化标签：如果【】那么 / 重复执行【】次 / 当【】时重复执行
        let if_b = Block::new("if", "如果", [255,159,10], "");
        assert_eq!(if_b.prefix_label(), "如果");
        assert_eq!(if_b.suffix(), "那么");
        let repeat = Block::new("repeat", "重复执行", [94,92,230], "");
        assert_eq!(repeat.prefix_label(), "重复执行");
        assert_eq!(repeat.suffix(), "次");
        let wh = Block::new("while", "当", [94,92,230], "");
        assert_eq!(wh.suffix(), "时重复执行");
        assert_eq!(Block::new("time_wait", "等待", [255,159,10], "").suffix(), "毫秒");
        // 布尔六边形 vs 数值胶囊形状互斥
        assert!(Block::new("compare", "比较", [48,209,88], "<").is_bool_expr());
        assert!(Block::new("logic_op", "与或", [255,159,10], "与").is_bool_expr());
        assert!(Block::new("logic_not", "非", [255,159,10], "").is_bool_expr());
        assert!(Block::new("logic_bool", "真假", [255,159,10], "真").is_bool_expr());
        assert!(!Block::new("math_number", "数字", [48,209,88], "50").is_bool_expr());
        assert!(if_b.is_condition_slot() && wh.is_condition_slot());
        // 帽子入口：无参数、代码只生成下方链
        let mut hat = Block::new("program_start", "程序开始", [255,191,0], "");
        assert!(hat.is_hat() && !hat.has_param());
        hat.next = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "1")));
        assert_eq!(hat.code(0), "print(1)\n");
        let (_, out) = run_block(&hat);
        assert_eq!(out, vec!["1".to_string()]);
    }

    #[test]
    fn operators_text_and_math_funcs() {
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        let mut eval = |b: &Block, vars: &mut HashMap<String, Value>| {
            b.eval_expr(vars, &mut out, &modules, 0)
        };
        // 连接文本
        let mut join = Block::new("text_join", "连接", [48,209,88], "");
        join.left_text = "\"你好\"".into();
        join.right_text = "\"世界\"".into();
        assert_eq!(eval(&join, &mut vars), Ok(Value::Str("你好世界".into())));
        assert!(join.expr_code().contains("str("));
        // 文本第 N 个字符（中文按字符数）+ 越界报错
        let mut ch = Block::new("text_char", "文本字符", [48,209,88], "");
        ch.left_text = "\"机器人\"".into();
        ch.right_text = "2".into();
        assert_eq!(eval(&ch, &mut vars), Ok(Value::Str("器".into())));
        ch.right_text = "9".into();
        assert!(eval(&ch, &mut vars).is_err());
        // 文本长度 / 包含（布尔六边形）
        let mut len = Block::new("text_len", "文本长度", [48,209,88], "");
        len.left_text = "\"机器人\"".into();
        assert_eq!(eval(&len, &mut vars), Ok(Value::Num(3.0)));
        let mut has = Block::new("text_contains", "包含", [48,209,88], "");
        has.left_text = "\"机器人编程\"".into();
        has.right_text = "\"编程\"".into();
        assert!(has.is_bool_expr());
        assert_eq!(eval(&has, &mut vars), Ok(Value::Bool(true)));
        // 空值报错
        let empty = Block::new("text_join", "连接", [48,209,88], "");
        assert!(eval(&empty, &mut vars).is_err());
        // 四舍五入 + 数学函数下拉扩展（角度制三角/平方根定义域）
        let mut round = Block::new("math_round", "四舍五入", [48,209,88], "");
        round.left_text = "3.6".into();
        assert_eq!(eval(&round, &mut vars), Ok(Value::Num(4.0)));
        let mut func = Block::new("math_func", "数学函数", [48,209,88], "平方根");
        func.left_text = "16".into();
        assert_eq!(eval(&func, &mut vars), Ok(Value::Num(4.0)));
        assert_eq!(func.expr_code(), "math.sqrt(16)");
        func.value = "正弦".into();
        func.left_text = "90".into();
        match eval(&func, &mut vars) {
            Ok(Value::Num(n)) => assert!((n - 1.0).abs() < 1e-9),
            other => panic!("正弦90应为1，实际 {other:?}"),
        }
        func.value = "平方根".into();
        func.left_text = "-1".into();
        assert!(eval(&func, &mut vars).is_err());
        // 变量/模块独立分类，逻辑里不再有变量/模块节
        let cats = categories();
        let names: Vec<&str> = cats.iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["硬件", "感知", "逻辑", "循环", "数学",
                                "数据", "变量", "模块"]);
        // 嵌入比较块父槽宽随缩放后块宽自适应（左右框完整绘制）
        let cmp = Block::new("compare", "比较", [48,209,88], ">=");
        let mut if_b = Block::new("if", "如果", [255,159,10], "");
        if_b.input = Some(Box::new(cmp.clone()));
        assert!((if_b.slot_w() - cmp.width() * EMBED_SCALE).abs() < 0.01);
        assert!(if_b.width() > Block::new("if", "如果", [255,159,10], "").width());
    }
}
