#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! RobotBlocks 全 Rust 原生版 v0.89
//! 积木三种形态：语句块（上下拼接）、C形块（内部嵌套）、表达式块（嵌入参数槽）。
//! egui 自研绘制，无网页、无 Blockly。

use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const VERSION: &str = "0.89";
/// 界面语言（中/英）：顶栏小地球图标切换，持久化 settings.json
/// 的 ui_language；积木绘制层无 App 引用，用全局标志同步，
/// App.lang_en 为真值源，启动/切换时写入。
static UI_ENGLISH: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
fn ui_en() -> bool {
    UI_ENGLISH.load(std::sync::atomic::Ordering::Relaxed)
}
fn set_ui_en(en: bool) {
    UI_ENGLISH.store(en, std::sync::atomic::Ordering::Relaxed);
}
/// 按当前界面语言选文案（绘制层/自由函数用）
fn tr<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if ui_en() { en } else { zh }
}
/// 代码反向生成示例：模块面板页签与右侧快速面板共用同一份
const CODE_REVERSE_EXAMPLE: &str =
    "total = 0\nfor i in range(5):\n    total += i\nif total >= 10:\n    print(total)\nelse:\n    print(\"small\")\n";
const BLOCK_H: f32 = 44.0;
const EXPR_H: f32 = 34.0;
const INDENT: f32 = 16.0; // C形左侧竖脊宽，Scratch 比例
const BOTTOM_BAR: f32 = 26.0; // 底栏约头部高 60%，不薄长
const EMPTY_BODY_H: f32 = 28.0; // 空腔约半块多高，放入才撑开
const SLOT_H: f32 = 28.0;
const SLOT_W: f32 = 36.0; // 空输入框统一宽，有内容才变宽
const EXPR_MIN_W: f32 = 56.0; // 表达式胶囊统一最小宽（数字空/默认50同宽）
const ELSE_BAR: f32 = 40.0; // 否则横栏接近头部高 // if-else 一体块中间「否则」横栏高度
const OP_W: f32 = 34.0; // 双槽表达式中间运算符区宽（中文运算符时按文字加宽）
/// 数学函数下拉（适合学生的 Scratch Operators 子集；三角函数用角度制）
const MATH_FUNCS: &[&str] = &["绝对值", "向下取整", "向上取整", "四舍五入",
    "平方根", "正弦", "余弦", "正切", "自然对数", "常用对数"];
/// 数学函数中文名 -> 英文显示名（value 仍存中文，逻辑不变）
fn math_func_en(zh: &str) -> &'static str {
    match zh {
        "绝对值" => "abs", "向下取整" => "floor", "向上取整" => "ceil",
        "四舍五入" => "round", "平方根" => "sqrt", "正弦" => "sin",
        "余弦" => "cos", "正切" => "tan", "自然对数" => "ln",
        "常用对数" => "log10", _ => "abs",
    }
}
/// 嵌入表达式在参数槽内的绘制缩放：槽高 28 / 表达式高 34，
/// 嵌入块完整绘制自身槽位（比较左右框等不消失），父槽宽按缩放后宽自适应
const EMBED_SCALE: f32 = (EXPR_H - 6.0) / EXPR_H;

/// 试运行控制流信号：break/continue 穿透嵌套传到最近循环
#[derive(Clone, PartialEq, Debug)]
enum Value { Num(f64), Bool(bool), Str(String), List(Vec<Value>),
             Tuple(Vec<Value>), Set(Vec<Value>),
             Dict(Vec<(Value, Value)>), None,
             // 类实例：类名 + 实例属性（self.x 赋值写入这里）
             Object(String, Vec<(String, Value)>) }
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
            Value::Tuple(items) => if items.len() == 1 {
                format!("({},)", items[0].display())
            } else {
                format!("({})", items.iter().map(|v| v.display())
                    .collect::<Vec<_>>().join(", "))
            },
            Value::Set(items) => if items.is_empty() {
                "set()".into()
            } else {
                format!("{{{}}}", items.iter().map(|v| v.display())
                    .collect::<Vec<_>>().join(", "))
            },
            Value::Dict(pairs) => format!("{{{}}}",
                pairs.iter().map(|(k, v)| format!("{}: {}",
                    match k { Value::Str(t) => format!("'{t}'"),
                              _ => k.display() }, v.display()))
                    .collect::<Vec<_>>().join(", ")),
            Value::None => "None".into(),
            Value::Object(class, fields) => {
                if class == "__cycle_ref" {
                    return match self.field("__cycle") {
                        Some(Value::Str(k)) if k == "list" => "[...]".into(),
                        Some(Value::Str(k)) if k == "dict" => "{...}".into(),
                        _ => "<...>".into(),
                    };
                }
                if class == "complex" {
                    let re = self.field("real").map(|v| v.display())
                        .unwrap_or_else(|| "0".into());
                    let im = self.field("imag").map(|v| v.display())
                        .unwrap_or_else(|| "0".into());
                    return format!("({re}+{im}j)");
                }
                // 异常对象显示消息；普通对象显示类名与属性（学生看得懂）
                if let Some((_, msg)) = fields.iter()
                    .find(|(k, _)| k == "__message") {
                    msg.display()
                } else if fields.is_empty() {
                    format!("<{class} 对象>")
                } else {
                    format!("<{class} {}>", fields.iter()
                        .map(|(k, v)| format!("{k}={}", v.display()))
                        .collect::<Vec<_>>().join(", "))
                }
            }
        }
    }
    /// 循环引用标记（d['self']=d / a.append(a)）：树形 Value 无法真成环，
    /// 用标记占位，读取时解析回父容器，显示 {...}/[...] 与 Python 一致
    fn is_cycle_ref(&self) -> bool {
        matches!(self, Value::Object(c, _) if c == "__cycle_ref")
    }
    fn cycle_marker_for(v: &Value) -> Value {
        let kind = match v {
            Value::Dict(_) => "dict",
            Value::List(_) | Value::Tuple(_) | Value::Set(_) => "list",
            _ => "object",
        };
        Value::Object("__cycle_ref".into(), vec![
            ("__cycle".into(), Value::Str(kind.into()))])
    }
    /// 对象属性读取（实例属性优先）
    fn field(&self, name: &str) -> Option<Value> {
        match self {
            Value::Object(_, fields) => fields.iter()
                .find(|(k, _)| k == name).map(|(_, v)| v.clone()),
            _ => None,
        }
    }
    /// 对象属性写入（已有覆盖、没有新增，保持插入顺序）
    fn set_field(&mut self, name: &str, value: Value) -> Result<(), String> {
        match self {
            Value::Object(_, fields) => {
                if let Some(slot) = fields.iter_mut()
                    .find(|(k, _)| k == name) {
                    slot.1 = value;
                } else {
                    fields.push((name.to_string(), value));
                }
                Ok(())
            }
            _ => Err(format!("{} 不是对象，不能设置属性 {name}",
                             self.display())),
        }
    }
}

/// 试运行控制流信号：break/continue 穿透嵌套传到最近循环，
/// return 穿透循环/条件传回模块调用处
#[derive(Clone, PartialEq, Debug)]
enum Flow { Normal, Break, Continue, Return(Value), Error }
/// 试运行全局步数预算计数（trial_run 开始时清零）
static RUN_STEPS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// 试运行交互输入：试运行在后台线程真执行，遇到 input 积木暂停，
/// 把提示和已产生输出发给界面弹窗，用户填写后回传继续执行
/// （循环里多次 input 就逐个弹窗）。取消回传 None，试运行报错停止。
enum TrialEvent {
    Input { prompt: String, output: Vec<String> },
    Done(Vec<String>),
}
thread_local! {
    static TRIAL_IO: std::cell::RefCell<Option<(
        std::sync::mpsc::Sender<TrialEvent>,
        std::sync::mpsc::Receiver<Option<String>>)>> =
        const { std::cell::RefCell::new(None) };
}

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
            if self.value.trim() == "假" { tr("假", "false").into() } else { tr("真", "true").into() }
        } else if self.kind == "math_number" {
            self.value.clone()
        } else if self.kind == "list_comp" {
            let cond = self.body.as_ref()
                .map(|c| format!(" if {}", c.expr_text())).unwrap_or_default();
            format!("[{} for {} in {}{}]", self.value, self.left_text,
                    self.right_text, cond)
        } else if self.kind == "list_slice" {
            let base = self.input.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.left_text.clone());
            format!("{base}[{}]", self.value)
        } else if self.kind == "py_ternary" {
            format!("{} if {} else {}", self.value, self.left_text, self.right_text)
        } else if self.kind == "dict_create" {
            format!("{{{}}}", self.value)
        } else if self.kind == "dict_comp" {
            format!("{{{} for {} in {}}}", self.value, self.left_text,
                    self.right_text)
        } else if self.kind == "py_none" {
            "None".into()
        } else if self.kind == "attr_get" {
            let base = self.input.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.left_text.clone());
            format!("{base}.{}", self.value)
        } else if self.kind == "py_call" {
            format!("{}({})", self.value, self.left_text)
        } else if self.kind == "py_walrus" {
            format!("{} := {}", self.var(), self.value)
        } else if self.kind == "py_map" {
            format!("{}({}, {})", self.label, self.value, self.right_text)
        } else if self.kind == "py_range" {
            format!("range({})", self.value)
        } else if self.kind == "py_zip" {
            format!("zip({})", self.value)
        } else if self.kind == "tuple_create" {
            format!("({})", self.value)
        } else if self.kind == "list_create" {
            format!("[{}]", self.value)
        } else if self.kind == "text" {
            format!("\"{}\"", self.value)
        } else if self.kind == "input" {
            format!("{} {}", tr("输入", "input"), self.value)
        } else if self.kind == "var_get" {
            format!("{} {}", tr("变量", "variable"), self.var())
        } else if self.value.is_empty() {
            self.label.clone()
        } else {
            format!("{} {}", self.label, self.value)
        }
    }
    /// 嵌入元素的显示名（属性框用）：变量 A / A <= 10 / 50 等
    fn embedded_name(&self) -> String {
        let t = self.expr_text();
        let t = t.trim();
        if t.is_empty() { self.prefix_label() } else { t.to_string() }
    }
    fn shape(&self) -> Shape {
        if let Some(def) = ext_block_def(&self.kind) {
            return if def.expr { Shape::Expr } else { Shape::Statement };
        }
        match self.kind.as_str() {
            "repeat" | "if" | "if_else" | "elif" | "while" | "repeat_until" | "for_each"
            | "module_def" | "class_def" | "method_def"
            | "py_try" | "py_with" => Shape::CBlock,
            "math_number" | "var_get" | "compare" | "ultrasonic" | "line_sensor"
            | "light_sensor" | "button_sensor" | "logic_and" | "logic_or"
            | "logic_op" | "logic_not" | "logic_true" | "logic_false" | "logic_bool"
            | "math_add" | "math_sub" | "math_mul" | "math_div" | "math_mod"
            | "math_arith"
            | "list_create" | "list_get" | "list_len" | "text" | "input"
            | "range" | "random" | "math_abs" | "math_floor" | "math_func"
            | "text_join" | "text_char" | "text_len" | "text_contains"
            | "math_round"
            | "module_call_expr" | "list_slice" | "list_comp" | "enumerate"
            | "py_convert" | "py_builtin" | "py_method" | "py_ternary"
            | "py_zip" | "py_range" | "dict_create" | "dict_comp" | "tuple_create"
            | "py_none" | "py_walrus" | "py_map" | "py_open" | "attr_get"
            | "py_call"
            | "hw_digital_read" | "hw_analog_read"
            | "hw_serial_available" | "hw_serial_read"
            | "hw_i2c_read" | "hw_i2c_scan" | "hw_spi_transfer"
            | "hw_interrupt_triggered" | "hw_timer_read"
            | "hw_millis" | "hw_micros"
                => Shape::Expr,
            _ => Shape::Statement,
        }
    }
    /// 布尔表达式：六边形尖角形态，与数值胶囊形状互斥（Scratch 式类型提示）
    fn is_bool_expr(&self) -> bool {
        if let Some(def) = ext_block_def(&self.kind) {
            return def.bool_expr;
        }
        matches!(self.kind.as_str(), "compare" | "logic_and" | "logic_or"
            | "logic_op" | "logic_not" | "logic_true" | "logic_false"
            | "logic_bool" | "button_sensor" | "text_contains"
            | "hw_digital_read" | "hw_interrupt_triggered")
    }
    /// 条件槽：六边形空槽，只接受布尔块嵌入
    fn is_condition_slot(&self) -> bool {
        matches!(self.kind.as_str(), "if" | "if_else" | "elif" | "while" | "repeat_until")
    }
    /// 帽子入口块：顶部圆弧、无上接口，只能作脚本入口
    fn is_hat(&self) -> bool { self.kind == "program_start" }
    /// 帽子外型：程序开始与模块定义同属帽子类型（顶部圆顶、无上凹口）。
    /// 定义仍是 C 形带腔（腔内装打包积木），但独立成链、不参与普通吸附；
    /// is_hat 只认程序开始，避免定义被当入口执行/生成 HatNext 目标。
    fn is_hat_shape(&self) -> bool {
        matches!(self.kind.as_str(), "program_start" | "module_def"
            | "class_def" | "method_def")
    }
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
            "logic_and" => tr("与", "and"),
            "logic_or" => tr("或", "or"),
            "logic_op" => if self.value.trim() == "或" {
                tr("或", "or") } else { tr("与", "and") },
            "math_add" => "+",
            "math_sub" => "-",
            "math_mul" => "*",
            "math_div" => "/",
            "math_mod" => "%",
            "math_arith" => match self.value.trim() {
                "-" => "-", "*" => "*", "/" => "/", "%" => "%",
                "**" => "**", "//" => "//", "&" => "&", "|" => "|",
                "^" => "^", "<<" => "<<", ">>" => ">>", _ => "+",
            },
            "list_get" | "text_char" => tr("第", "item"),
            "range" | "random" => "到",
            "text_join" => "连接",
            "text_contains" => "包含",
            _ => self.cmp_op(),
        }
    }
    fn has_param(&self) -> bool {
        if let Some(def) = ext_block_def(&self.kind) {
            return def.has_param;
        }
        !matches!(self.kind.as_str(), "motor_stop" | "program_start"
            | "break" | "continue" | "logic_true" | "logic_false" | "logic_bool"
            | "hw_millis" | "hw_micros")
    }
    /// 带「否则」第二腔的块（如果否则 / 否则如果）
    fn has_else_branch(&self) -> bool {
        matches!(self.kind.as_str(), "if_else" | "elif" | "py_try")
    }
    /// 双槽语句：前槽文本 + 后槽参数（遍历/列表添加）
    fn is_two_slot(&self) -> bool {
        matches!(self.kind.as_str(), "for_each" | "list_append")
    }
    /// 单槽表达式（非/长度/绝对值/取整/调用表达式）
    fn is_unary_expr(&self) -> bool {
        matches!(self.kind.as_str(), "logic_not" | "list_len" | "math_abs"
            | "math_floor" | "math_func" | "module_call_expr"
            | "text_len" | "math_round" | "list_slice" | "enumerate"
            | "py_convert" | "py_builtin" | "py_method"
            | "hw_digital_read" | "hw_analog_read"
            | "hw_serial_available" | "hw_serial_read"
            | "hw_i2c_read" | "hw_i2c_scan" | "hw_spi_transfer"
            | "hw_interrupt_triggered" | "hw_timer_read")
    }
    fn unary_label(&self) -> String {
        match self.kind.as_str() {
            "logic_not" => tr("非", "not").into(),
            "list_len" => tr("长度", "length of").into(),
            "text_len" => tr("文本长度", "length of text").into(),
            "math_round" => tr("四舍五入", "round").into(),
            "math_abs" => tr("绝对值", "abs").into(),
            "math_floor" => tr("取整", "floor").into(),
            "math_func" => {
                let v = self.value.trim();
                if MATH_FUNCS.contains(&v) {
                    // value 存中文函数名（代码生成/试运行按中文匹配），
                    // 英文界面只换显示名
                    if ui_en() { math_func_en(v).into() }
                    else { v.to_string() }
                } else { tr("绝对值", "abs").into() }
            }
            "module_call_expr" => format!("{} {}", tr("调用", "call"), self.var()),
            "list_slice" => format!("{}[{}]", tr("切片", "slice"), self.value),
            "enumerate" => tr("枚举", "enumerate").into(),
            "py_convert" | "py_builtin" => self.value.clone(),
            "py_method" => format!(".{}()", self.value),
            "hw_digital_read" => tr("数字读 引脚", "digital read pin").into(),
            "hw_analog_read" => tr("模拟读 引脚", "analog read pin").into(),
            "hw_serial_available" => tr("串口可用字节 端口", "serial available port").into(),
            "hw_serial_read" => tr("串口读取 端口", "serial read port").into(),
            "hw_i2c_read" => tr("I2C读寄存器 总线,地址,寄存器", "I2C read bus,addr,reg").into(),
            "hw_i2c_scan" => tr("I2C扫描 总线", "I2C scan bus").into(),
            "hw_spi_transfer" => tr("SPI传输 总线,数据", "SPI transfer bus,data").into(),
            "hw_interrupt_triggered" => tr("引脚中断已触发 引脚", "interrupt triggered pin").into(),
            "hw_timer_read" => tr("读取定时器 编号", "read timer id").into(),
            "py_range" => format!("range({})", self.value),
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
                .clamp(if self.is_condition_slot() { 52.0 } else { SLOT_W }, 190.0),
        }
    }
    /// 前缀标签（输入框之前）：按 kind 归一化，保证顺序为 前缀【输入框】后缀，
    /// 如 等待【】毫秒、重复执行【】次、重复执行直到【】，旧积木标签也不会错位
    fn prefix_label(&self) -> String {
        match self.kind.as_str() {
            "time_wait" => tr("等待", "wait").into(),
            "repeat" => tr("重复执行", "repeat").into(),
            // kind 仍为 while 兼容旧存档，语义已改为 until：重复执行直到【条件】
            "while" | "repeat_until" => tr("重复执行直到", "repeat until").into(),
            "if" | "if_else" => tr("如果", "if").into(),
            "elif" => tr("否则如果", "else if").into(),
            "for_each" => tr("遍历", "for each").into(),
            "list_append" => tr("向", "add to").into(),
            "return" => tr("返回", "return").into(),
            "comment" => tr("注释", "comment").into(),
            "break" => tr("跳出循环", "break").into(),
            "continue" => tr("继续", "continue").into(),
            "text_print" => tr("输出", "print").into(),
            "program_start" => tr("程序开始", "program start").into(),
            "var_set" => if ui_en() { format!("set {} to", self.var()) } else { format!("设 {} 为", self.var()) },
            "var_change" => if ui_en() { format!("change {} by", self.var()) } else { format!("{} 增加", self.var()) },
            "var_get" => format!("{} {}", tr("变量", "variable"), self.var()),
            "module_def" => format!("{} {}", tr("定义", "define"), self.var()),
            "class_def" => format!("{} {}", tr("类", "class"), self.var()),
            "method_def" => format!("{} {}", tr("方法", "method"), self.var()),
            "module_call" => format!("{} {}", tr("调用", "call"), self.var()),
            "method_call" => format!("{}.{}", self.left_text, self.var()),
            "attr_set" => if ui_en() { format!("set {}.{} to", self.left_text, self.var()) } else { format!("设 {}.{} 为", self.left_text, self.var()) },
            "list_set" => if ui_en() { format!("set {}[{}] to", self.left_text, self.value) } else { format!("设 {}[{}] 为", self.left_text, self.value) },
            "py_unpack" => if ui_en() { format!("unpack {} to", self.left_text) } else { format!("解包 {} 为", self.left_text) },
            "list_method" => format!("{}.{}()", self.left_text, self.value),
            "hw_pin_mode" => tr("设置引脚模式 引脚,模式", "pin mode pin,mode").into(),
            "hw_digital_write" => tr("数字写 引脚,电平", "digital write pin,level").into(),
            "hw_pin_toggle" => tr("翻转引脚 引脚", "toggle pin").into(),
            "hw_pwm_write" => tr("PWM输出 引脚,占空比", "PWM write pin,duty").into(),
            "hw_pwm_frequency" => tr("设置PWM频率 引脚,频率", "PWM frequency pin,Hz").into(),
            "hw_serial_init" => tr("串口初始化 端口,波特率", "serial init port,baud").into(),
            "hw_serial_write" => tr("串口发送 端口,数据", "serial write port,data").into(),
            "hw_i2c_init" => tr("I2C初始化 总线,频率", "I2C init bus,Hz").into(),
            "hw_i2c_write" => tr("I2C写寄存器 总线,地址,寄存器,值", "I2C write bus,addr,reg,value").into(),
            "hw_spi_init" => tr("SPI初始化 总线,频率", "SPI init bus,Hz").into(),
            "hw_spi_write" => tr("SPI发送 总线,数据", "SPI write bus,data").into(),
            "hw_delay_ms" => tr("延时", "delay").into(),
            "hw_delay_us" => tr("延时", "delay").into(),
            "hw_interrupt_enable" => tr("启用引脚中断 引脚,触发", "enable interrupt pin,trigger").into(),
            "hw_interrupt_disable" => tr("禁用引脚中断 引脚", "disable interrupt pin").into(),
            "hw_interrupt_clear" => tr("清除中断标志 引脚", "clear interrupt pin").into(),
            "hw_timer_start" => tr("启动定时器 编号,周期毫秒", "start timer id,period ms").into(),
            "hw_timer_stop" => tr("停止定时器 编号", "stop timer id").into(),
            "hw_millis" => tr("运行时间毫秒", "millis").into(),
            "hw_micros" => tr("运行时间微秒", "micros").into(),
            "py_try" => tr("尝试", "try").into(),
            "py_assert" => tr("断言", "assert").into(),
            "py_del" => format!("{} {}", tr("删除", "delete"), self.left_text),
            "py_raise" => tr("抛出错误", "raise").into(),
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
            "range" | "random" => if ui_en() { 56.0 } else { 40.0 },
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
            "list_get" => tr("项", ""),
            "text_char" => tr("个字符", "of text"),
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
        match self.kind.as_str() { "for_each" => tr("在", "in"), _ => tr("添加", "add") }
    }
    fn suffix(&self) -> &'static str {
        match self.kind.as_str() {
            "time_wait" | "hw_delay_ms" => tr("毫秒", "ms"),
            "hw_delay_us" => tr("微秒", "us"),
            "repeat" => tr("次", "times"),
            "if" | "if_else" | "elif" => tr("那么", "then"),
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
                let empty_w = self.header_w(); // 空时总宽只贴头部，底栏不超头部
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
    /// input2 嵌入块原点（双槽右框，缩放居中与绘制一致）
    fn input2_origin(&self, origin: egui::Pos2) -> egui::Pos2 {
        let rect = self.cmp_right_rect(origin);
        match &self.input2 {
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
                if matches!(self.kind.as_str(), "if" | "if_else" | "elif" | "while" | "repeat_until")
                    && !cond_text_valid(v) {
                    return "None".into();
                }
                v.to_string()
            }
        }
    }
    /// 通用硬件积木（不同开发板共用基础接口）：参数在单个槽里用逗号分隔，
    /// 如 设置引脚模式【13, 输出】。生成代码走 hw.* 通用接口占位，
    /// 将来导入开发板时由板级驱动把 hw.* 映射到该板 API；试运行只维护
    /// 模拟状态（引脚电平/串口队列/I2C 寄存器等），不接真机、明说模拟。
    /// 参数类型码：p 引脚/端口/总线/编号，m 模式，l 电平，n 数值，
    /// i 正整数，b 字节，a I2C 地址，t 文本数据，d SPI 字节数据，g 触发方式
    fn hw_spec(&self) -> Option<(&'static str, &'static str)> {
        Some(match self.kind.as_str() {
            "hw_pin_mode" => ("pin_mode", "pm"),
            "hw_digital_write" => ("digital_write", "pl"),
            "hw_pin_toggle" => ("pin_toggle", "p"),
            "hw_digital_read" => ("digital_read", "p"),
            "hw_analog_read" => ("analog_read", "p"),
            "hw_pwm_write" => ("pwm_write", "pn"),
            "hw_pwm_frequency" => ("pwm_frequency", "pi"),
            "hw_serial_init" => ("serial_init", "pi"),
            "hw_serial_write" => ("serial_write", "pt"),
            "hw_serial_available" => ("serial_available", "p"),
            "hw_serial_read" => ("serial_read", "p"),
            "hw_i2c_init" => ("i2c_init", "pi"),
            "hw_i2c_write" => ("i2c_write", "pabb"),
            "hw_i2c_read" => ("i2c_read", "pab"),
            "hw_i2c_scan" => ("i2c_scan", "p"),
            "hw_spi_init" => ("spi_init", "pi"),
            "hw_spi_write" => ("spi_write", "pd"),
            "hw_spi_transfer" => ("spi_transfer", "pd"),
            "hw_delay_ms" => ("delay_ms", "n"),
            "hw_delay_us" => ("delay_us", "n"),
            "hw_interrupt_enable" => ("interrupt_enable", "pg"),
            "hw_interrupt_disable" => ("interrupt_disable", "p"),
            "hw_interrupt_triggered" => ("interrupt_triggered", "p"),
            "hw_interrupt_clear" => ("interrupt_clear", "p"),
            "hw_timer_start" => ("timer_start", "pi"),
            "hw_timer_stop" => ("timer_stop", "p"),
            "hw_timer_read" => ("timer_read", "p"),
            "hw_millis" => ("millis", ""),
            "hw_micros" => ("micros", ""),
            _ => return None,
        })
    }
    fn hw_normalize_mode(text: &str) -> Option<&'static str> {
        match text.trim().trim_matches(|c| c == '"' || c == '\'')
            .to_lowercase().as_str() {
            "输入" | "in" | "input" => Some("input"),
            "输出" | "out" | "output" => Some("output"),
            "上拉" | "上拉输入" | "pull_up" | "pullup"
            | "input_pullup" => Some("input_pullup"),
            "下拉" | "下拉输入" | "pull_down" | "pulldown"
            | "input_pulldown" => Some("input_pulldown"),
            _ => None,
        }
    }
    fn hw_normalize_trigger(text: &str) -> Option<&'static str> {
        match text.trim().trim_matches(|c| c == '"' || c == '\'')
            .to_lowercase().as_str() {
            "上升沿" | "rising" | "rising_edge" => Some("rising"),
            "下降沿" | "falling" | "falling_edge" => Some("falling"),
            "双边沿" | "both" | "change" => Some("both"),
            "高电平" | "high" => Some("high"),
            "低电平" | "low" => Some("low"),
            _ => None,
        }
    }
    fn hw_normalize_level(text: &str) -> Option<f64> {
        match text.trim().trim_matches(|c| c == '"' || c == '\'')
            .to_lowercase().as_str() {
            "高" | "高电平" | "high" | "1" | "true" | "真" => Some(1.0),
            "低" | "低电平" | "low" | "0" | "false" | "假" => Some(0.0),
            _ => None,
        }
    }
    fn hw_code_arg(raw: &str, code: char) -> String {
        let t = raw.trim();
        if t.is_empty() { return "None".into(); }
        match code {
            'm' => match Self::hw_normalize_mode(t) {
                Some(m) => format!("\"{m}\""),
                None => format!("{:?}", t.trim_matches(|c| c == '"' || c == '\'')),
            },
            'g' => match Self::hw_normalize_trigger(t) {
                Some(g) => format!("\"{g}\""),
                None => format!("{:?}", t.trim_matches(|c| c == '"' || c == '\'')),
            },
            'l' => match Self::hw_normalize_level(t) {
                Some(v) => fmt_num(Some(v)),
                None => t.to_string(),
            },
            'p' | 't' => {
                if t.starts_with('"') || t.starts_with('\'')
                    || t.parse::<f64>().is_ok() || py_is_ident(t)
                    || t.contains(['+', '-', '*', '/', '%', '(', '[']) {
                    t.to_string()
                } else { format!("{t:?}") }
            }
            _ => t.to_string(),
        }
    }
    fn hw_code(&self) -> Option<String> {
        let (name, spec) = self.hw_spec()?;
        if spec.is_empty() { return Some(format!("hw.{name}()")); }
        if let Some(e) = &self.input {
            return Some(if spec.len() == 1 {
                format!("hw.{name}({})", e.expr_code())
            } else {
                format!("hw.{name}(*({}))", e.expr_code())
            });
        }
        let text = if self.shape() == Shape::Expr {
            &self.left_text
        } else { &self.value };
        let raw = split_args(text);
        let mut args: Vec<String> = Vec::new();
        for (i, code) in spec.chars().enumerate() {
            args.push(match raw.get(i) {
                Some(v) => Self::hw_code_arg(v, code),
                None => "None".into(),
            });
        }
        for extra in raw.iter().skip(spec.len()) {
            args.push(Self::hw_code_arg(extra, 'n'));
        }
        Some(format!("hw.{name}({})", args.join(", ")))
    }
    fn hw_eval_raw(&self, raw: &str, code: char,
                   vars: &mut HashMap<String, Value>,
                   out: &mut Vec<String>,
                   modules: &HashMap<String, Block>, depth: usize)
        -> Result<Value, String> {
        let t = raw.trim();
        if t.is_empty() { return Err("空值：硬件参数未填写".into()); }
        let generic = |vars: &mut HashMap<String, Value>,
                       out: &mut Vec<String>| -> Result<Value, String> {
            if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                if let Ok(v) = i64::from_str_radix(hex, 16) {
                    return Ok(Value::Num(v as f64));
                }
            }
            if let Ok(v) = t.parse::<f64>() { return Ok(Value::Num(v)); }
            match py_expr(t, 0) {
                Ok(b) => b.eval_expr(vars, out, modules, depth),
                Err(_) => parse_value_text(t, vars),
            }
        };
        match code {
            'm' => match Self::hw_normalize_mode(t) {
                Some(m) => Ok(Value::Str(m.into())),
                None if vars.contains_key(t) => generic(vars, out),
                None => Ok(Value::Str(
                    t.trim_matches(|c| c == '"' || c == '\'').into())),
            },
            'g' => match Self::hw_normalize_trigger(t) {
                Some(g) => Ok(Value::Str(g.into())),
                None if vars.contains_key(t) => generic(vars, out),
                None => Ok(Value::Str(
                    t.trim_matches(|c| c == '"' || c == '\'').into())),
            },
            'l' => match Self::hw_normalize_level(t) {
                Some(v) => Ok(Value::Num(v)),
                None => generic(vars, out),
            },
            'p' => {
                if t.parse::<f64>().is_ok() || t.starts_with('"')
                    || t.starts_with('\'') || vars.contains_key(t) {
                    generic(vars, out)
                } else { Ok(Value::Str(t.into())) }
            }
            't' => {
                if t.starts_with('"') || t.starts_with('\'')
                    || t.parse::<f64>().is_ok() || vars.contains_key(t)
                    || t.contains(['+', '*', '(', '[']) {
                    generic(vars, out)
                } else { Ok(Value::Str(t.into())) }
            }
            _ => generic(vars, out),
        }
    }
    fn hw_normalize_value(&self, value: Value, code: char)
        -> Result<Value, String> {
        let label = self.prefix_label();
        let int_in = |v: &Value, lo: f64, hi: f64, what: &str|
            -> Result<Value, String> {
            match v {
                Value::Num(n) if n.is_finite() && n.fract() == 0.0
                    && *n >= lo && *n <= hi => Ok(Value::Num(*n)),
                _ => Err(format!(
                    "{label}的{what}须为 {lo} 到 {hi} 的整数，实际 {}",
                    v.display())),
            }
        };
        match code {
            'p' => match &value {
                Value::Num(n) if n.is_finite() && n.fract() == 0.0
                    && *n >= 0.0 => Ok(Value::Str(fmt_num(Some(*n)))),
                Value::Str(t) if !t.trim().is_empty() =>
                    Ok(Value::Str(t.trim().into())),
                _ => Err(format!(
                    "{label}的引脚/端口/编号不合法：{}", value.display())),
            },
            'm' => match &value {
                Value::Str(t) => Self::hw_normalize_mode(t)
                    .map(|m| Value::Str(m.into()))
                    .ok_or_else(|| format!(
                        "{label}的模式须为 输入/输出/上拉输入/下拉输入，实际 {t}")),
                _ => Err(format!("{label}的模式不合法：{}", value.display())),
            },
            'g' => match &value {
                Value::Str(t) => Self::hw_normalize_trigger(t)
                    .map(|g| Value::Str(g.into()))
                    .ok_or_else(|| format!(
                        "{label}的触发须为 上升沿/下降沿/双边沿/高电平/低电平，实际 {t}")),
                _ => Err(format!("{label}的触发不合法：{}", value.display())),
            },
            'l' => match &value {
                Value::Bool(b) => Ok(Value::Num(if *b { 1.0 } else { 0.0 })),
                Value::Num(n) if *n == 0.0 || *n == 1.0 =>
                    Ok(Value::Num(*n)),
                Value::Str(t) => Self::hw_normalize_level(t)
                    .map(Value::Num)
                    .ok_or_else(|| format!(
                        "{label}的电平须为 高/低 或 1/0，实际 {t}")),
                _ => Err(format!("{label}的电平不合法：{}", value.display())),
            },
            'n' => match &value {
                Value::Num(n) if n.is_finite() => Ok(Value::Num(*n)),
                Value::Str(t) => t.trim().parse::<f64>().ok()
                    .filter(|n| n.is_finite()).map(Value::Num)
                    .ok_or_else(|| format!(
                        "{label}的参数不是数值：{}", value.display())),
                _ => Err(format!(
                    "{label}的参数不是数值：{}", value.display())),
            },
            'i' => int_in(&value, 1.0, 10_000_000.0, "参数"),
            'b' | 'd' => int_in(&value, 0.0, 255.0, "字节"),
            'a' => int_in(&value, 0.0, 127.0, "I2C地址"),
            't' => match &value {
                Value::None => Err(format!("{label}的数据为空值")),
                _ => Ok(Value::Str(value.display())),
            },
            _ => Ok(value),
        }
    }
    fn hw_eval(&self, vars: &mut HashMap<String, Value>,
               out: &mut Vec<String>,
               modules: &HashMap<String, Block>, depth: usize)
        -> Result<Value, String> {
        let (_, spec) = self.hw_spec()
            .ok_or_else(|| format!("未知硬件积木 {}", self.kind))?;
        let mut values: Vec<Value> = Vec::new();
        if let Some(e) = &self.input {
            let v = e.eval_expr(vars, out, modules, depth)?;
            match v {
                Value::Tuple(items) | Value::List(items)
                | Value::Set(items) => values = items,
                single => values.push(single),
            }
        } else if !spec.is_empty() {
            let text = if self.shape() == Shape::Expr {
                &self.left_text
            } else { &self.value };
            let raw = split_args(text);
            for (i, code) in spec.chars().enumerate() {
                match raw.get(i) {
                    Some(v) => values.push(
                        self.hw_eval_raw(v, code, vars, out, modules, depth)?),
                    None => break,
                }
            }
            for extra in raw.iter().skip(spec.len()) {
                values.push(self.hw_eval_raw(
                    extra, 'n', vars, out, modules, depth)?);
            }
        }
        if values.len() != spec.len() {
            return Err(format!("{}参数应为 {} 个（逗号分隔），实际 {} 个",
                               self.prefix_label(), spec.len(),
                               values.len()));
        }
        let mut args: Vec<Value> = Vec::new();
        for (v, code) in values.into_iter().zip(spec.chars()) {
            args.push(self.hw_normalize_value(v, code)?);
        }
        let key = args.first().map(|v| v.display()).unwrap_or_default();
        let num = |i: usize| args.get(i).and_then(|v| v.as_num())
            .unwrap_or(0.0);
        let now_ms = || std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0);
        // 试运行模拟状态：只记在本轮 vars 的 __hw_ 隐藏键里，非真机动作
        match self.kind.as_str() {
            "hw_pin_mode" => {
                vars.insert(format!("__hw_pin_{key}_mode"), args[1].clone());
                Ok(Value::None)
            }
            "hw_digital_write" => {
                vars.insert(format!("__hw_pin_{key}_level"), args[1].clone());
                Ok(Value::None)
            }
            "hw_pin_toggle" => {
                let cur = vars.get(&format!("__hw_pin_{key}_level"))
                    .and_then(|v| v.as_num()).unwrap_or(0.0);
                vars.insert(format!("__hw_pin_{key}_level"),
                            Value::Num(if cur == 0.0 { 1.0 } else { 0.0 }));
                Ok(Value::None)
            }
            "hw_digital_read" => Ok(Value::Bool(
                vars.get(&format!("__hw_pin_{key}_level"))
                    .and_then(|v| v.as_num()).unwrap_or(0.0) != 0.0)),
            "hw_analog_read" => Ok(Value::Num(
                vars.get(&format!("__hw_adc_{key}"))
                    .and_then(|v| v.as_num()).unwrap_or(0.0))),
            "hw_pwm_write" => {
                if !(0.0..=100.0).contains(&num(1)) {
                    return Err(format!(
                        "PWM占空比须为 0 到 100，实际 {}", num(1)));
                }
                vars.insert(format!("__hw_pin_{key}_pwm"), args[1].clone());
                Ok(Value::None)
            }
            "hw_pwm_frequency" => {
                vars.insert(format!("__hw_pin_{key}_pwm_hz"),
                            args[1].clone());
                Ok(Value::None)
            }
            "hw_serial_init" => {
                vars.insert(format!("__hw_serial_{key}_baud"),
                            args[1].clone());
                vars.entry(format!("__hw_serial_{key}_queue"))
                    .or_insert_with(|| Value::Str(String::new()));
                Ok(Value::None)
            }
            "hw_serial_write" => {
                let qkey = format!("__hw_serial_{key}_queue");
                let old = vars.get(&qkey).map(|v| v.display())
                    .unwrap_or_default();
                vars.insert(qkey, Value::Str(
                    format!("{old}{}", args[1].display())));
                Ok(Value::None)
            }
            "hw_serial_available" => Ok(Value::Num(
                vars.get(&format!("__hw_serial_{key}_queue"))
                    .map(|v| v.display().chars().count() as f64)
                    .unwrap_or(0.0))),
            "hw_serial_read" => {
                let qkey = format!("__hw_serial_{key}_queue");
                let old = vars.get(&qkey).map(|v| v.display())
                    .unwrap_or_default();
                vars.insert(qkey, Value::Str(String::new()));
                Ok(Value::Str(old))
            }
            "hw_i2c_init" => {
                vars.insert(format!("__hw_i2c_{key}_hz"), args[1].clone());
                Ok(Value::None)
            }
            "hw_i2c_write" => {
                vars.insert(format!("__hw_i2c_{key}_{}_{}",
                                    num(1), num(2)), args[3].clone());
                let akey = format!("__hw_i2c_{key}_addrs");
                let mut addrs = match vars.get(&akey) {
                    Some(Value::List(items)) => items.clone(),
                    _ => Vec::new(),
                };
                if !addrs.contains(&args[1]) { addrs.push(args[1].clone()); }
                vars.insert(akey, Value::List(addrs));
                Ok(Value::None)
            }
            "hw_i2c_read" => Ok(Value::Num(
                vars.get(&format!("__hw_i2c_{key}_{}_{}", num(1), num(2)))
                    .and_then(|v| v.as_num()).unwrap_or(0.0))),
            "hw_i2c_scan" => Ok(vars.get(&format!("__hw_i2c_{key}_addrs"))
                .cloned().unwrap_or_else(|| Value::List(Vec::new()))),
            "hw_spi_init" => {
                vars.insert(format!("__hw_spi_{key}_hz"), args[1].clone());
                Ok(Value::None)
            }
            "hw_spi_write" => {
                vars.insert(format!("__hw_spi_{key}_tx"), args[1].clone());
                Ok(Value::None)
            }
            // SPI 传输模拟接收字节固定 0（非真机数据）
            "hw_spi_transfer" => {
                vars.insert(format!("__hw_spi_{key}_tx"), args[1].clone());
                Ok(Value::Num(0.0))
            }
            "hw_delay_ms" | "hw_delay_us" => {
                if num(0) < 0.0 {
                    return Err(format!("延时不能为负数，实际 {}", num(0)));
                }
                Ok(Value::None)
            }
            "hw_interrupt_enable" => {
                vars.insert(format!("__hw_irq_{key}_trigger"),
                            args[1].clone());
                vars.insert(format!("__hw_irq_{key}_flag"),
                            Value::Bool(false));
                Ok(Value::None)
            }
            "hw_interrupt_disable" => {
                vars.remove(&format!("__hw_irq_{key}_trigger"));
                vars.remove(&format!("__hw_irq_{key}_flag"));
                Ok(Value::None)
            }
            "hw_interrupt_triggered" => Ok(Value::Bool(matches!(
                vars.get(&format!("__hw_irq_{key}_flag")),
                Some(Value::Bool(true))))),
            "hw_interrupt_clear" => {
                vars.insert(format!("__hw_irq_{key}_flag"),
                            Value::Bool(false));
                Ok(Value::None)
            }
            "hw_timer_start" => {
                vars.insert(format!("__hw_timer_{key}_period"),
                            args[1].clone());
                vars.insert(format!("__hw_timer_{key}_start"),
                            Value::Num(now_ms()));
                Ok(Value::None)
            }
            "hw_timer_stop" => {
                vars.remove(&format!("__hw_timer_{key}_start"));
                Ok(Value::None)
            }
            "hw_timer_read" => Ok(Value::Num(
                vars.get(&format!("__hw_timer_{key}_start"))
                    .and_then(|v| v.as_num())
                    .map(|start| (now_ms() - start).max(0.0))
                    .unwrap_or(0.0))),
            "hw_millis" | "hw_micros" => {
                let start = vars.entry("__hw_trial_start_ms".into())
                    .or_insert_with(|| Value::Num(now_ms()))
                    .as_num().unwrap_or_else(now_ms);
                let elapsed = (now_ms() - start).max(0.0);
                Ok(Value::Num(if self.kind == "hw_micros" {
                    elapsed * 1000.0
                } else { elapsed }))
            }
            _ => Err(format!("未知硬件积木 {}", self.kind)),
        }
    }
    fn expr_code(&self) -> String {
        if let Some(code) = self.hw_code() { return code; }
        if let Some(def) = ext_block_def(&self.kind) {
            let v = self.value.trim();
            return def.code.replace("{param}",
                if v.is_empty() { "None" } else { v });
        }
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
            "py_call" => format!("{}({})", self.value.trim(),
                                 self.left_text.trim()),
            "attr_get" => {
                let base = match &self.input {
                    Some(e) => e.expr_code(),
                    None => self.left_text.trim().to_string(),
                };
                format!("{base}.{}", self.value.trim())
            }
            _ if self.is_unary_expr() => {
                let inner = match &self.input {
                    Some(e) => e.expr_code(),
                    None if self.left_text.trim().is_empty() => "None".into(),
                    None => self.left_text.trim().to_string(),
                };
                if inner == "None"
                    && !self.value.trim().starts_with("sim:") {
                    "None".into()
                } else {
                    match self.kind.as_str() {
                        "logic_not" => format!("(not {inner})"),
                        "list_len" | "text_len" => format!("len({inner})"),
                        "math_round" => format!("round({inner})"),
                        "math_abs" => format!("abs({inner})"),
                        "math_floor" => format!("math.floor({inner})"),
                        "math_func" => math_func_code(self.value.trim(), &inner),
                        "module_call_expr" => if self.left_text.trim().is_empty() {
                            format!("{}()", self.var())
                        } else { format!("{}({inner})", self.var()) },
                        "list_slice" => format!("{inner}[{}]", self.value),
                        "enumerate" => if self.value.trim().is_empty() {
                            format!("enumerate({inner})")
                        } else {
                            format!("enumerate({inner}, {})", self.value.trim())
                        },
                        "py_convert" | "py_builtin" => {
                            let v = self.value.trim();
                            if let Some(ty) = v.strip_prefix("isinstance:") {
                                format!("isinstance({inner}, {ty})")
                            } else if v == "format" {
                                format!("format({inner}, {})",
                                        self.right_text.trim())
                            } else if v == "sorted:rev" {
                                format!("sorted({inner}, reverse=True)")
                            } else if v == "json_dumps" {
                                format!("json.dumps({inner})")
                            } else if v == "json_loads" {
                                format!("json.loads({inner})")
                            } else if v == "os_exists" {
                                format!("os.path.exists({inner})")
                            } else if v == "os_listdir" {
                                "os.listdir()".into()
                            } else if v == "os_getcwd" {
                                "os.getcwd()".into()
                            } else if v == "random_choice" {
                                format!("random.choice({inner})")
                            } else if let Some(call) =
                                v.strip_prefix("sim:") {
                                format!("{call}({})", self.left_text.trim())
                            } else if v == "counter" {
                                format!("Counter({inner})")
                            } else if v == "sum"
                                && !self.right_text.trim().is_empty() {
                                format!("sum({inner}, {})",
                                        self.right_text.trim())
                            } else {
                                format!("{v}({inner})")
                            }
                        }
                        "py_method" => if self.value.trim() == "round2" {
                            format!("round({inner}, {})", self.right_text.trim())
                        } else if self.right_text.trim().is_empty() {
                            format!("{inner}.{}()", self.value.trim())
                        } else {
                            format!("{inner}.{}({})", self.value.trim(),
                                    self.right_text.trim())
                        },
                        _ => inner,
                    }
                }
            }
            "list_comp" => {
                let elem = self.input.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.value.clone());
                let iter = self.input2.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.right_text.clone());
                let cond = self.body.as_ref()
                    .map(|c| format!(" if {}", c.expr_code()))
                    .unwrap_or_default();
                format!("[{elem} for {} in {iter}{cond}]", self.left_text)
            }
            "py_ternary" => {
                let a = self.input.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.value.clone());
                let b = self.input2.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.right_text.clone());
                let c = self.body.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.left_text.clone());
                format!("({a} if {c} else {b})")
            }
            "py_zip" => format!("zip({})", self.value.trim()),
            "dict_create" => format!("{{{}}}", self.value.trim()),
            "dict_comp" => {
                let iter = self.input2.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.right_text.clone());
                let cond = self.body.as_ref()
                    .map(|c| format!(" if {}", c.expr_code()))
                    .unwrap_or_default();
                format!("{{{} for {} in {iter}{cond}}}", self.value,
                        self.left_text)
            }
            "py_none" => "None".into(),
            "py_walrus" => format!("({} := {})", self.var(),
                self.input.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.value.clone())),
            "py_map" => format!("{}({}, {})", self.label, self.value,
                self.input.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.right_text.clone())),
            "py_range" => format!("range({})", self.value.trim()),
            "py_open" => format!("open({})", self.value.trim()),
            "tuple_create" => if self.value.trim().is_empty() {
                "()".into()
            } else if split_args(self.value.trim()).len() == 1 {
                format!("({},)", self.value.trim().trim_end_matches(','))
            } else { format!("({})", self.value.trim()) },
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
                        "list_get" => if self.value.trim() == "py" {
                            format!("{l}[{r}]")
                        } else { format!("{l}[{r} - 1]") },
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
            // 重复执行直到【条件】：kind=while 兼容旧存档，语义为 until
            "while" | "repeat_until" => {
                out += &format!("{pad}while not ({}):\n", self.param());
                out += &self.body_code(indent);
            }
            "py_try" => {
                out += &format!("{pad}try:\n");
                out += &self.body_code(indent);
                let exc = if self.value.trim().is_empty() {
                    "Exception".to_string()
                } else { self.value.trim().to_string() };
                out += &format!("{pad}except {exc}:\n");
                out += &match &self.body2 {
                    Some(b) => b.code(indent + 1),
                    None => format!("{}pass\n", "  ".repeat(indent + 1)),
                };
                if !self.right_text.trim().is_empty() {
                    for line in self.right_text.lines() {
                        out += &format!("{pad}{line}\n");
                    }
                }
                if let Some(els) = &self.input2 {
                    out += &format!("{pad}else:\n");
                    out += &els.code(indent + 1);
                }
                if let Some(fin) = &self.input {
                    out += &format!("{pad}finally:\n");
                    out += &fin.code(indent + 1);
                }
            }
            "py_with" => {
                out += &format!("{pad}with {}:\n", self.value.trim());
                out += &self.body_code(indent);
            }
            "module_def" | "method_def" => {
                out += &format!("{pad}def {}({}):\n", self.var(), self.value.trim());
                out += &self.body_code(indent);
            }
            "class_def" => {
                let bases = self.value.trim();
                if bases.is_empty() {
                    out += &format!("{pad}class {}:\n", self.var());
                } else {
                    out += &format!("{pad}class {}({bases}):\n", self.var());
                }
                out += &self.body_code(indent);
            }
            _ => {
                let p = self.param();
                let line = match self.kind.as_str() {
                    _ if self.hw_spec().is_some() =>
                        self.hw_code().unwrap_or_default(),
                    "motor_forward" => format!("car.forward({p})"),
                    "motor_backward" => format!("car.backward({p})"),
                    "motor_turn_left" => format!("car.turn_left({p})"),
                    "motor_turn_right" => format!("car.turn_right({p})"),
                    "motor_stop" => "car.stop()".into(),
                    "servo_angle" => format!("servo[0].angle({p})"),
                    "time_wait" => format!("time.sleep({p} / 1000)"),
                    "text_print" => format!("print({p})"),
                    "var_set" => format!("{} = {p}", self.var()),
                    "var_change" => format!("{} += {p}", self.var()),
                    "module_call" => format!("{}({})", self.var(),
                        match &self.input {
                            Some(e) => e.expr_code(),
                            None => self.value.trim().to_string(),
                        }),
                    "method_call" => format!("{}.{}({})",
                        self.left_text.trim(), self.var(),
                        match &self.input {
                            Some(e) => e.expr_code(),
                            None => self.value.trim().to_string(),
                        }),
                    "py_call" => format!("{}({})", self.value.trim(),
                                         self.left_text.trim()),
                    "attr_set" => format!("{}.{} = {p}",
                        self.left_text.trim(), self.var()),
                    "return" => format!("return {p}"),
                    "comment" => {
                        let v = self.value.trim();
                        // import 注释积木生成代码原样保留 import 行
                        if v.starts_with("import ")
                            || v.starts_with("from ") {
                            v.to_string()
                        } else {
                            format!("# {v}")
                        }
                    }
                    "list_set" => format!("{}[{}] = {p}",
                        self.left_text.trim(), self.value.trim()),
                    "py_unpack" => format!("{} = {p}", self.left_text.trim()),
                    "list_method" => {
                        // insert(下标, 值)/setdefault(键, 值)：首参在 right_text
                        if matches!(self.value.trim(),
                                    "insert" | "setdefault")
                            && !self.right_text.trim().is_empty() {
                            format!("{}.{}({}, {p})",
                                self.left_text.trim(), self.value.trim(),
                                self.right_text.trim())
                        } else if self.value.trim() == "sort"
                            && self.right_text.contains("reverse") {
                            format!("{}.sort({})", self.left_text.trim(),
                                    self.right_text.trim())
                        } else if self.input.is_some() {
                            format!("{}.{}({p})", self.left_text.trim(),
                                    self.value.trim())
                        } else {
                            format!("{}.{}()", self.left_text.trim(),
                                    self.value.trim())
                        }
                    }
                    "list_append" => format!("{}.append({p})",
                        if self.left_text.trim().is_empty() { "None" }
                        else { self.left_text.trim() }),
                    "py_assert" => if self.right_text.trim().is_empty() {
                        format!("assert {p}")
                    } else {
                        format!("assert {p}, {}", self.right_text.trim())
                    },
                    "py_del" => format!("del {}", self.left_text.trim()),
                    "py_raise" => format!("raise {}({p})",
                        if self.left_text.trim().is_empty() {
                            "Exception"
                        } else { self.left_text.trim() }),
                    "break" => "break".into(),
                    "continue" => "continue".into(),
                    _ if ext_block_def(&self.kind).is_some() => {
                        let def = ext_block_def(&self.kind).unwrap();
                        // 文本参数手填时自动加引号；嵌入表达式/已带引号不重复
                        let arg = if def.param_text && self.input.is_none()
                            && p != "None" && !p.starts_with('"')
                            && !p.starts_with('\'') {
                            format!("\"{}\"", p.replace('"', "\\\""))
                        } else { p.clone() };
                        def.code.replace("{param}", &arg)
                    }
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
        if self.hw_spec().is_some() {
            return self.hw_eval(vars, out, modules, depth);
        }
        if let Some(def) = ext_block_def(&self.kind) {
            return match def.sim {
                Some(v) if def.bool_expr => Ok(Value::Bool(v != 0.0)),
                Some(v) => Ok(Value::Num(v)),
                None => Err(format!(
                    "扩展积木「{}」没有模拟值，试运行无法求值", def.label)),
            };
        }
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
                    match (&l, &r) {
                        (Value::Str(a), Value::Str(b)) =>
                            return Ok(Value::Str(format!("{a}{b}"))),
                        (Value::List(a), Value::List(b)) => {
                            let mut v = a.clone(); v.extend(b.clone());
                            return Ok(Value::List(v));
                        }
                        _ => {}
                    }
                }
                if self.op_display() == "*" {
                    // 列表/文本重复：[True] * (n+1)、"ab" * 3
                    let rep = |items: &Vec<Value>, n: f64| {
                        let mut v = Vec::new();
                        for _ in 0..(n as i64).max(0) { v.extend(items.clone()); }
                        Value::List(v)
                    };
                    match (&l, &r) {
                        (Value::List(a), Value::Num(n)) => return Ok(rep(a, *n)),
                        (Value::Num(n), Value::List(a)) => return Ok(rep(a, *n)),
                        (Value::Str(a), Value::Num(n)) => return Ok(
                            Value::Str(a.repeat((*n as i64).max(0) as usize))),
                        (Value::Num(n), Value::Str(a)) => return Ok(
                            Value::Str(a.repeat((*n as i64).max(0) as usize))),
                        _ => {}
                    }
                }
                // 元组拼接/重复、集合运算、字符串 % 格式化
                match (self.op_display(), &l, &r) {
                    ("+", Value::Tuple(a), Value::Tuple(b)) => {
                        let mut v = a.clone(); v.extend(b.clone());
                        return Ok(Value::Tuple(v));
                    }
                    ("*", Value::Tuple(a), Value::Num(n))
                    | ("*", Value::Num(n), Value::Tuple(a)) => {
                        let mut v = Vec::new();
                        for _ in 0..(*n as i64).max(0) { v.extend(a.clone()); }
                        return Ok(Value::Tuple(v));
                    }
                    ("|", Value::Set(a), Value::Set(b)) => {
                        let mut v = a.clone();
                        for x in b { if !v.contains(x) { v.push(x.clone()); } }
                        return Ok(Value::Set(v));
                    }
                    ("&", Value::Set(a), Value::Set(b)) =>
                        return Ok(Value::Set(a.iter()
                            .filter(|x| b.contains(x)).cloned().collect())),
                    ("-", Value::Set(a), Value::Set(b)) =>
                        return Ok(Value::Set(a.iter()
                            .filter(|x| !b.contains(x)).cloned().collect())),
                    ("^", Value::Set(a), Value::Set(b)) => {
                        let mut v: Vec<Value> = a.iter()
                            .filter(|x| !b.contains(x)).cloned().collect();
                        v.extend(b.iter().filter(|x| !a.contains(x)).cloned());
                        return Ok(Value::Set(v));
                    }
                    ("%", Value::Str(fmt), _) =>
                        return py_percent_format(fmt, &r),
                    _ => {}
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
                    "%" => Ok(Value::Num(a - (a / b).floor() * b)),
                    "**" => Ok(Value::Num(a.powf(b))),
                    "//" if b == 0.0 => Err("除零错误：整除的除数不能为 0".into()),
                    "//" => Ok(Value::Num((a / b).floor())),
                    "&" => Ok(Value::Num(((a as i64) & (b as i64)) as f64)),
                    "|" => Ok(Value::Num(((a as i64) | (b as i64)) as f64)),
                    "^" => Ok(Value::Num(((a as i64) ^ (b as i64)) as f64)),
                    "<<" => Ok(Value::Num(((a as i64) << (b as i64).clamp(0, 62)) as f64)),
                    ">>" => Ok(Value::Num(((a as i64) >> (b as i64).clamp(0, 62)) as f64)),
                    _ => Ok(Value::Num(a.rem_euclid(b))),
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
                    Value::List(items) | Value::Tuple(items)
                    | Value::Set(items) =>
                        Ok(Value::Num(items.len() as f64)),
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
                // 与生成代码 range(l, r+1) 一致：起点大于终点为空
                let items: Vec<Value> = if l <= r {
                    (l..=r).map(|n| Value::Num(n as f64)).collect()
                } else { Vec::new() };
                Ok(Value::List(items))
            }
            "list_create" | "tuple_create" => {
                let mut items = Vec::new();
                for part in split_args(&self.value) {
                    if let Some(star) = part.trim().strip_prefix('*') {
                        let v = py_expr(star.trim(), 0)?
                            .eval_expr(vars, out, modules, depth)?;
                        items.extend(py_iter_items(v)?);
                        continue;
                    }
                    // 元素可为任意表达式（嵌套列表/运算/调用），简单值走原路
                    let v = match py_expr(&part, 0) {
                        Ok(b) => b.eval_expr(vars, out, modules, depth)?,
                        Err(_) => parse_value_text(&part, vars)?,
                    };
                    items.push(v);
                }
                if self.kind == "tuple_create" {
                    Ok(Value::Tuple(items))
                } else { Ok(Value::List(items)) }
            }
            "list_get" => {
                let list = self.eval_side(true, vars, out, modules, depth)?;
                let key = self.eval_side(false, vars, out, modules, depth)?;
                if let Value::Dict(pairs) = &list {
                    return pairs.iter().find(|(k, _)| *k == key)
                        .map(|(_, v)| if v.is_cycle_ref() {
                            list.clone()
                        } else { v.clone() })
                        .ok_or_else(|| format!("键不存在：{}", key.display()));
                }
                let idx = key.as_num()
                    .ok_or_else(|| "空值：下标不是数值".to_string())? as i64;
                let py = self.value.trim() == "py";
                match list {
                    Value::List(items) | Value::Tuple(items) => {
                        let i = if py {
                            if idx < 0 { idx + items.len() as i64 } else { idx }
                        } else { idx - 1 };
                        if i < 0 || i as usize >= items.len() {
                            Err(format!("下标越界：下标 {idx} 不存在（共 {} 项）",
                                        items.len()))
                        } else if items[i as usize].is_cycle_ref() {
                            Ok(Value::List(items.clone()))
                        } else {
                            Ok(items[i as usize].clone())
                        }
                    }
                    Value::Str(t) => {
                        let chars: Vec<char> = t.chars().collect();
                        let i = if py {
                            if idx < 0 { idx + chars.len() as i64 } else { idx }
                        } else { idx - 1 };
                        if i < 0 || i as usize >= chars.len() {
                            Err(format!("下标越界：下标 {idx} 不存在"))
                        } else {
                            Ok(Value::Str(chars[i as usize].to_string()))
                        }
                    }
                    _ => Err("空值：取项对象不是列表".into()),
                }
            }
            "list_len" => {
                let operand = self.eval_operand(vars, out, modules, depth)?;
                if let Value::Object(class, _) = &operand {
                    if find_method(class, "__len__", modules, 0).is_some() {
                        let (ret, _) = call_method(
                            operand.clone(), class, "__len__",
                            Vec::new(), vars, out, modules, depth)?;
                        return Ok(ret);
                    }
                }
                match operand {
                    Value::List(items) | Value::Tuple(items)
                    | Value::Set(items) =>
                        Ok(Value::Num(items.len() as f64)),
                    Value::Dict(pairs) => Ok(Value::Num(pairs.len() as f64)),
                    Value::Str(t) => Ok(Value::Num(t.chars().count() as f64)),
                    _ => Err("空值：长度对象不是列表或文本".into()),
                }
            }
            "py_open" => {
                let args = split_args(&self.value);
                if args.is_empty() || args.len() > 2 {
                    return Err("open 需要文件名和可选模式".into());
                }
                let path = py_expr(&args[0], 0)?
                    .eval_expr(vars, out, modules, depth)?.display();
                let mode = if args.len() == 2 {
                    py_expr(&args[1], 0)?
                        .eval_expr(vars, out, modules, depth)?.display()
                } else { "r".to_string() };
                py_open_virtual(&path, &mode)
            }
            "py_none" => Ok(Value::None),
            "py_walrus" => {
                let v = match &self.input {
                    Some(e) => e.eval_expr(vars, out, modules, depth)?,
                    None => py_expr(&self.value, 0)?
                        .eval_expr(vars, out, modules, depth)?,
                };
                vars.insert(self.var().to_string(), v.clone());
                Ok(v)
            }
            "dict_create" => {
                let mut pairs: Vec<(Value, Value)> = Vec::new();
                for part in split_args(&self.value) {
                    if let Some(star) = part.trim().strip_prefix("**") {
                        let other = py_expr(star.trim(), 0)?
                            .eval_expr(vars, out, modules, depth)?;
                        if let Value::Dict(more) = other {
                            for (k, v) in more {
                                if let Some(slot) = pairs.iter_mut()
                                    .find(|(ek, _)| *ek == k) {
                                    slot.1 = v;
                                } else { pairs.push((k, v)); }
                            }
                        } else {
                            return Err("字典展开对象不是字典".into());
                        }
                        continue;
                    }
                    let colon = py_find_top_char(&part, ':')
                        .ok_or("字典项缺少冒号")?;
                    let k = py_expr(part[..colon].trim(), 0)?
                        .eval_expr(vars, out, modules, depth)?;
                    let v = py_expr(part[colon + 1..].trim(), 0)?
                        .eval_expr(vars, out, modules, depth)?;
                    if let Some(slot) = pairs.iter_mut().find(|(ek, _)| *ek == k) {
                        slot.1 = v;
                    } else {
                        pairs.push((k, v));
                    }
                }
                Ok(Value::Dict(pairs))
            }
            "dict_comp" => {
                let iter = match &self.input2 {
                    Some(e) => e.eval_expr(vars, out, modules, depth)?,
                    None => py_expr(&self.right_text, 0)?
                        .eval_expr(vars, out, modules, depth)?,
                };
                let names: Vec<String> = split_args(&self.left_text);
                let saved: Vec<(String, Option<Value>)> = names.iter()
                    .map(|n| (n.clone(), vars.get(n).cloned())).collect();
                let colon = py_find_top_char(&self.value, ':')
                    .ok_or("字典推导缺少冒号")?;
                let (k_text, v_text) = (self.value[..colon].trim().to_string(),
                                        self.value[colon + 1..].trim().to_string());
                let mut pairs: Vec<(Value, Value)> = Vec::new();
                let mut comp_err: Option<String> = None;
                for item in py_iter_items(iter)? {
                    if let Err(e) = py_unpack_into(&names, item, vars) {
                        comp_err = Some(e); break;
                    }
                    if let Some(cond) = &self.body {
                        match cond.eval_as_bool(vars, out, modules, depth) {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(e) => { comp_err = Some(e); break; }
                        }
                    }
                    let kv = py_expr(&k_text, 0)
                        .and_then(|b| b.eval_expr(vars, out, modules, depth));
                    let vv = py_expr(&v_text, 0)
                        .and_then(|b| b.eval_expr(vars, out, modules, depth));
                    match (kv, vv) {
                        (Ok(k), Ok(v)) => {
                            if let Some(slot) = pairs.iter_mut()
                                .find(|(ek, _)| *ek == k) {
                                slot.1 = v;
                            } else { pairs.push((k, v)); }
                        }
                        (Err(e), _) | (_, Err(e)) => {
                            comp_err = Some(e); break;
                        }
                    }
                }
                for (n, old) in saved {
                    match old {
                        Some(v) => { vars.insert(n, v); }
                        None => { vars.remove(&n); }
                    }
                }
                match comp_err {
                    Some(e) => Err(e),
                    None => Ok(Value::Dict(pairs)),
                }
            }
            "py_map" => {
                let iter = match &self.input {
                    Some(e) => e.eval_expr(vars, out, modules, depth)?,
                    None => py_expr(&self.right_text, 0)?
                        .eval_expr(vars, out, modules, depth)?,
                };
                let mut result = Vec::new();
                for item in py_iter_items(iter)? {
                    let v = call_module(self.value.trim(), vec![(None, item.clone())],
                                        vars, out, modules, depth)?;
                    if self.label == "filter" {
                        if py_truthy(&v) { result.push(item); }
                    } else {
                        result.push(v);
                    }
                }
                Ok(Value::List(result))
            }
            "list_slice" => {
                let base = self.eval_operand(vars, out, modules, depth)?;
                let (start, stop, step) = py_slice_spec(&self.value,
                    vars, out, modules, depth)?;
                py_slice_value(base, start, stop, step)
            }
            "enumerate" => {
                let base = self.eval_operand(vars, out, modules, depth)?;
                let start = if self.value.trim().is_empty() { 0 } else {
                    py_expr(self.value.trim(), 0)?
                        .eval_expr(vars, out, modules, depth)?
                        .as_num().ok_or("空值：enumerate 起点不是数值")? as i64
                };
                let items = py_iter_items(base)?;
                Ok(Value::List(items.into_iter().enumerate().map(|(i, v)|
                    Value::List(vec![Value::Num((start + i as i64) as f64), v])
                ).collect()))
            }
            "py_zip" => {
                let mut cols: Vec<Vec<Value>> = Vec::new();
                for part in split_args(&self.value) {
                    let v = py_expr(&part, 0)?
                        .eval_expr(vars, out, modules, depth)?;
                    cols.push(py_iter_items(v)?);
                }
                let n = cols.iter().map(|c| c.len()).min().unwrap_or(0);
                Ok(Value::List((0..n).map(|i| Value::List(
                    cols.iter().map(|c| c[i].clone()).collect())).collect()))
            }
            "py_range" => {
                let mut nums = Vec::new();
                for part in split_args(&self.value) {
                    nums.push(py_expr(&part, 0)?
                        .eval_expr(vars, out, modules, depth)?
                        .as_num().ok_or("空值：range 参数不是数值")? as i64);
                }
                let (start, stop, step) = match nums.len() {
                    1 => (0, nums[0], 1),
                    2 => (nums[0], nums[1], 1),
                    3 => (nums[0], nums[1], nums[2]),
                    _ => return Err("range 参数个数不对".into()),
                };
                if step == 0 { return Err("range 步长不能为 0".into()); }
                let mut items = Vec::new();
                let mut i = start;
                while (step > 0 && i < stop) || (step < 0 && i > stop) {
                    items.push(Value::Num(i as f64));
                    i += step;
                    if items.len() > 10000 {
                        return Err("范围过大：最多 10000 个数".into());
                    }
                }
                Ok(Value::List(items))
            }
            "list_comp" => {
                let iter = match &self.input2 {
                    Some(e) => e.eval_expr(vars, out, modules, depth)?,
                    None => py_expr(&self.right_text, 0)?
                        .eval_expr(vars, out, modules, depth)?,
                };
                let names: Vec<String> = split_args(&self.left_text);
                // 保存同名旧变量，推导结束恢复（Python3 推导变量不外泄）
                let saved: Vec<(String, Option<Value>)> = names.iter()
                    .map(|n| (n.clone(), vars.get(n).cloned())).collect();
                let mut result = Vec::new();
                let mut comp_err: Option<String> = None;
                for item in py_iter_items(iter)? {
                    if let Err(e) = py_unpack_into(&names, item, vars) {
                        comp_err = Some(e); break;
                    }
                    if let Some(cond) = &self.body {
                        match cond.eval_as_bool(vars, out, modules, depth) {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(e) => { comp_err = Some(e); break; }
                        }
                    }
                    let v = match &self.input {
                        Some(e) => e.eval_expr(vars, out, modules, depth),
                        None => py_expr(&self.value, 0)
                            .and_then(|b| b.eval_expr(vars, out, modules, depth)),
                    };
                    match v {
                        Ok(v) => result.push(v),
                        Err(e) => { comp_err = Some(e); break; }
                    }
                    if result.len() > 10000 {
                        comp_err = Some("列表推导结果过大".into()); break;
                    }
                }
                for (n, old) in saved {
                    match old {
                        Some(v) => { vars.insert(n, v); }
                        None => { vars.remove(&n); }
                    }
                }
                match comp_err {
                    Some(e) => Err(e),
                    None => Ok(Value::List(result)),
                }
            }
            "py_ternary" => {
                let cond = match &self.body {
                    Some(c) => c.eval_as_bool(vars, out, modules, depth)?,
                    None => return Err("空值：三元条件缺失".into()),
                };
                let pick = if cond { &self.input } else { &self.input2 };
                match pick {
                    Some(e) => e.eval_expr(vars, out, modules, depth),
                    None => Err("空值：三元分支缺失".into()),
                }
            }
            "py_convert" => {
                let v = if self.input.is_none() {
                    Value::None
                } else {
                    self.eval_operand(vars, out, modules, depth)?
                };
                match self.value.trim() {
                    "int" => match &v {
                        Value::Str(t) => t.trim().parse::<f64>()
                            .map(|n| Value::Num(n.trunc()))
                            .map_err(|_| format!("无法把文本「{t}」转成整数")),
                        _ => v.as_num().map(|n| Value::Num(n.trunc()))
                            .ok_or_else(|| "空值：int 操作数不是数值".to_string()),
                    },
                    "float" => match &v {
                        Value::Str(t) => t.trim().parse::<f64>().map(Value::Num)
                            .map_err(|_| format!("无法把文本「{t}」转成小数")),
                        _ => v.as_num().map(Value::Num)
                            .ok_or_else(|| "空值：float 操作数不是数值".to_string()),
                    },
                    "str" => Ok(Value::Str(v.display())),
                    "bool" => Ok(Value::Bool(py_truthy(&v))),
                    "list" => Ok(Value::List(py_iter_items(v)?)),
                    "tuple" => Ok(Value::Tuple(py_iter_items(v)?)),
                    "set" => {
                        let mut uniq: Vec<Value> = Vec::new();
                        for it in py_iter_items(v)? {
                            if !uniq.contains(&it) { uniq.push(it); }
                        }
                        Ok(Value::Set(uniq))
                    }
                    "dict" => match &v {
                        Value::Dict(pairs) => Ok(Value::Dict(pairs.clone())),
                        _ => {
                            let mut pairs: Vec<(Value, Value)> = Vec::new();
                            for item in py_iter_items(v.clone())? {
                                let kv = py_iter_items(item)?;
                                if kv.len() != 2 {
                                    return Err("dict 键值对须为二元组".into());
                                }
                                pairs.push((kv[0].clone(), kv[1].clone()));
                            }
                            Ok(Value::Dict(pairs))
                        }
                    },
                    "chr" => {
                        let n = v.as_num()
                            .ok_or("空值：chr 操作数不是数值")? as u32;
                        char::from_u32(n).map(|c| Value::Str(c.to_string()))
                            .ok_or_else(|| "chr 编码不合法".to_string())
                    }
                    "ord" => match &v {
                        Value::Str(t) if t.chars().count() == 1 =>
                            Ok(Value::Num(t.chars().next().unwrap() as u32 as f64)),
                        _ => Err("ord 需要单个字符".into()),
                    },
                    "bin" | "hex" | "oct" => {
                        let n = v.as_num()
                            .ok_or("空值：进制转换操作数不是数值")? as i64;
                        Ok(Value::Str(match self.value.trim() {
                            "bin" => format!("{n:#b}"),
                            "hex" => format!("{n:#x}"),
                            _ => format!("{n:#o}"),
                        }))
                    }
                    "type" => Ok(Value::Str(format!("<class '{}'>",
                        match &v {
                            Value::Num(n) if n.fract() == 0.0 => "int",
                            Value::Num(_) => "float",
                            Value::Bool(_) => "bool",
                            Value::Str(_) => "str",
                            Value::List(_) => "list",
                            Value::Tuple(_) => "tuple",
                            Value::Set(_) => "set",
                            Value::Dict(_) => "dict",
                            Value::Object(class, _) => class.as_str(),
                            Value::None => "NoneType",
                        }))),
                    "repr" => Ok(Value::Str(match &v {
                        Value::Str(t) => format!("'{t}'"),
                        other => other.display(),
                    })),
                    "format" => {
                        let spec = self.right_text.trim()
                            .trim_matches(|c| c == '"' || c == '\'');
                        py_format_value(&v, spec).map(Value::Str)
                    }
                    other if other.starts_with("isinstance:") => {
                        let ty = other["isinstance:".len()..].trim()
                            .trim_matches(|c| c == '(' || c == ')');
                        let hit = ty.split(',').any(|t| match t.trim() {
                            "int" => matches!(&v, Value::Num(n)
                                if n.fract() == 0.0) || matches!(&v, Value::Bool(_)),
                            "float" => matches!(&v, Value::Num(_)),
                            "str" => matches!(&v, Value::Str(_)),
                            "bool" => matches!(&v, Value::Bool(_)),
                            "list" => matches!(&v, Value::List(_)),
                            "tuple" => matches!(&v, Value::Tuple(_)),
                            "set" => matches!(&v, Value::Set(_)),
                            "dict" => matches!(&v, Value::Dict(_)),
                            "object" => true,
                            other => match &v {
                                Value::Object(class, _) =>
                                    is_instance_of(class, other,
                                                   modules, 0),
                                _ => false,
                            },
                        });
                        Ok(Value::Bool(hit))
                    }
                    "json_dumps" => Ok(Value::Str(py_json_dumps(&v))),
                    "json_loads" => {
                        let t = v.display();
                        let py = t.replace("true", "True")
                            .replace("false", "False")
                            .replace("null", "None");
                        py_expr(&py, 0)
                            .and_then(|b| b.eval_expr(
                                vars, out, modules, depth))
                            .map_err(|e| format!("json 解析失败：{e}"))
                    }
                    "os_exists" => Ok(Value::Bool(VIRTUAL_FILES.with(|fs|
                        fs.borrow().contains_key(&v.display())))),
                    "os_listdir" => Ok(Value::List(VIRTUAL_FILES.with(|fs|
                        fs.borrow().keys()
                            .map(|k| Value::Str(k.clone())).collect()))),
                    "os_getcwd" => Ok(Value::Str(".".into())),
                    "random_choice" => {
                        let items = py_iter_items(v)?;
                        if items.is_empty() {
                            return Err("random.choice 空序列".into());
                        }
                        let seed = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_nanos() as usize).unwrap_or(0);
                        Ok(items[seed % items.len()].clone())
                    }
                    // 常见库调用模拟：返回首参，无参为 None
                    other if other.starts_with("sim:") => Ok(v),
                    "counter" => {
                        let mut pairs: Vec<(Value, Value)> = Vec::new();
                        for item in py_iter_items(v)? {
                            if let Some(slot) = pairs.iter_mut()
                                .find(|(k, _)| *k == item) {
                                if let Value::Num(n) = &mut slot.1 {
                                    *n += 1.0;
                                }
                            } else {
                                pairs.push((item, Value::Num(1.0)));
                            }
                        }
                        Ok(Value::Dict(pairs))
                    }
                    _ => Err(format!("转换 {} 暂不支持", self.value)),
                }
            }
            "py_builtin" => {
                let v = self.eval_operand(vars, out, modules, depth)?;
                let items = py_iter_items(v)?;
                match self.value.trim() {
                    "sum" => {
                        let mut total = if self.right_text.trim().is_empty() {
                            0.0
                        } else {
                            py_expr(self.right_text.trim(), 0)?
                                .eval_expr(vars, out, modules, depth)?
                                .as_num().ok_or("空值：sum 起点不是数值")?
                        };
                        for it in &items {
                            total += it.as_num()
                                .ok_or("空值：sum 元素不是数值")?;
                        }
                        Ok(Value::Num(total))
                    }
                    "min" | "max" => {
                        let mut best: Option<Value> = None;
                        for it in &items {
                            best = Some(match best {
                                None => it.clone(),
                                Some(b) => {
                                    let less = match (it.as_num(), b.as_num()) {
                                        (Some(x), Some(y)) => x < y,
                                        _ => it.display() < b.display(),
                                    };
                                    if (self.value.trim() == "min") == less {
                                        it.clone()
                                    } else { b }
                                }
                            });
                        }
                        best.ok_or_else(||
                            "空序列没有最小/最大值".to_string())
                    }
                    "sorted" | "sorted:rev" => {
                        let mut v = items;
                        v.sort_by(|a, b| match (a.as_num(), b.as_num()) {
                            (Some(x), Some(y)) => x.partial_cmp(&y)
                                .unwrap_or(std::cmp::Ordering::Equal),
                            _ => a.display().cmp(&b.display()),
                        });
                        if self.value.trim() == "sorted:rev" { v.reverse(); }
                        Ok(Value::List(v))
                    }
                    "reversed" => {
                        let mut v = items; v.reverse();
                        Ok(Value::List(v))
                    }
                    "any" => Ok(Value::Bool(items.iter().any(py_truthy))),
                    "all" => Ok(Value::Bool(items.iter().all(py_truthy))),
                    _ => Err(format!("内置函数 {} 暂不支持", self.value)),
                }
            }
            // 通用内置函数：id/deepcopy/getattr/divmod/pow/iter/next/
            // eval/exec/dir/vars/globals/callable/hash/ascii/bytearray/
            // bytes/complex/frozenset/slice/memoryview/issubclass 等
            "py_call" => {
                let fname = self.value.trim().to_string();
                let arg_texts = split_args(&self.left_text);
                // 用户定义优先于内置：def deep_copy(obj, memo=None) 后
                // deep_copy(v, memo) 走用户模块，不被内置别名截胡
                if modules.contains_key(&fname)
                    || modules.contains_key(&format!("class:{fname}")) {
                    let mut call_args: Vec<(Option<String>, Value)> =
                        Vec::new();
                    for part in &arg_texts {
                        let (kw, text) = match py_find_assign(part, "=") {
                            Some(i) if py_is_ident(part[..i].trim()) =>
                                (Some(part[..i].trim().to_string()),
                                 part[i + 1..].trim().to_string()),
                            _ => (None, part.clone()),
                        };
                        call_args.push((kw, py_expr(&text, 0)?
                            .eval_expr(vars, out, modules, depth)?));
                    }
                    return call_module(&fname, call_args, vars, out,
                                       modules, depth);
                }
                let mut eval_arg = |i: usize,
                                    vars: &mut HashMap<String, Value>,
                                    out: &mut Vec<String>|
                    -> Result<Value, String> {
                    py_expr(arg_texts[i].trim(), 0)?
                        .eval_expr(vars, out, modules, depth)
                };
                let need = |lo: usize, hi: usize|
                    -> Result<(), String> {
                    if arg_texts.len() >= lo && arg_texts.len() <= hi {
                        Ok(())
                    } else {
                        Err(format!("{fname} 需要 {lo}~{hi} 个参数，实际 {} 个",
                                    arg_texts.len()))
                    }
                };
                match fname.as_str() {
                    "id" => {
                        need(1, 1)?;
                        // 变量/路径按名字稳定编号（同一变量多次 id 相同），
                        // 字面量按内容编号
                        let key = arg_texts[0].trim().to_string();
                        // 身份键 + 内容：同一变量多次 id 相同，
                        // 递归参数 obj 换了值 id 不同（memo 才能区分），
                        // c['self'] 与 c 身份键相同 id 相同，
                        // 深拷贝副本与原值变量不同 id 不同
                        let val = eval_arg(0, vars, out)?;
                        let ident = py_expr(&key, 0).ok()
                            .and_then(|b| b.identity_key(
                                vars, out, modules, depth))
                            .unwrap_or_else(|| format!("expr:{key}"));
                        let seed = format!("{ident}|{}", val.display());
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::
                            DefaultHasher::new();
                        seed.hash(&mut h);
                        Ok(Value::Num((h.finish() % 1_000_000_000)
                                      as f64))
                    }
                    "hash" => {
                        need(1, 1)?;
                        let v = eval_arg(0, vars, out)?;
                        if matches!(v, Value::List(_) | Value::Dict(_)
                                    | Value::Set(_)) {
                            return Err("unhashable type：列表/字典/集合不能 hash".into());
                        }
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::
                            DefaultHasher::new();
                        v.display().hash(&mut h);
                        Ok(Value::Num((h.finish() % 1_000_000_000)
                                      as f64))
                    }
                    // deepcopy/copy：Value 本身深克隆，改副本不影响原值
                    "deepcopy" | "deep_copy" | "copy"
                    | "copy.deepcopy" | "copy.copy" => {
                        // deepcopy(x, memo) 双参形式也接受（memo 忽略，
                        // Value 深克隆本身不共享子结构）
                        need(1, 2)?;
                        Ok(eval_arg(0, vars, out)?.clone())
                    }
                    "getattr" => {
                        need(2, 3)?;
                        let obj = eval_arg(0, vars, out)?;
                        let attr = eval_arg(1, vars, out)?.display();
                        match obj.field(&attr) {
                            Some(v) => Ok(v),
                            None => {
                                if let Value::Object(class, _) = &obj {
                                    if let Some(v) = class_attr_value(
                                        class, &attr, vars, out,
                                        modules, depth) {
                                        return Ok(v);
                                    }
                                }
                                if arg_texts.len() == 3 {
                                    eval_arg(2, vars, out)
                                } else {
                                    Err(format!("对象没有属性 {attr}"))
                                }
                            }
                        }
                    }
                    "hasattr" => {
                        need(2, 2)?;
                        let obj = eval_arg(0, vars, out)?;
                        let attr = eval_arg(1, vars, out)?.display();
                        let hit = obj.field(&attr).is_some()
                            || match &obj {
                                Value::Object(class, _) =>
                                    class_attr_value(class, &attr, vars,
                                        out, modules, depth).is_some()
                                    || find_method(class, &attr,
                                        modules, 0).is_some(),
                                _ => false,
                            };
                        Ok(Value::Bool(hit))
                    }
                    "setattr" => {
                        need(3, 3)?;
                        let attr = eval_arg(1, vars, out)?.display();
                        let v = eval_arg(2, vars, out)?;
                        py_assign_path(
                            &format!("{}.{attr}",
                                     arg_texts[0].trim()),
                            v, vars, out, modules, depth)?;
                        Ok(Value::None)
                    }
                    "delattr" => {
                        need(2, 2)?;
                        let attr = eval_arg(1, vars, out)?.display();
                        let (root, segs) = py_path_segments(
                            arg_texts[0].trim(), vars, out, modules,
                            depth)?;
                        match py_container_mut(vars, &root, &segs)? {
                            Value::Object(_, fields) => {
                                fields.retain(|(k, _)| k != &attr);
                                Ok(Value::None)
                            }
                            _ => Err("delattr 需要对象".into()),
                        }
                    }
                    "callable" => {
                        need(1, 1)?;
                        let name = arg_texts[0].trim();
                        if py_is_ident(name) {
                            return Ok(Value::Bool(
                                modules.contains_key(name)
                                || modules.contains_key(
                                    &format!("class:{name}"))
                                || is_builtin_name(name)
                                || matches!(vars.get(name),
                                    Some(Value::Object(c, _))
                                    if find_method(c, "__call__",
                                        modules, 0).is_some())));
                        }
                        let v = eval_arg(0, vars, out)?;
                        Ok(Value::Bool(match &v {
                            Value::Object(c, _) => find_method(
                                c, "__call__", modules, 0).is_some(),
                            _ => false,
                        }))
                    }
                    "dir" => {
                        need(0, 1)?;
                        if arg_texts.is_empty() {
                            let mut names: Vec<Value> = vars.keys()
                                .filter(|k| !k.starts_with("__"))
                                .map(|k| Value::Str(k.clone()))
                                .collect();
                            names.sort_by(|a, b|
                                a.display().cmp(&b.display()));
                            return Ok(Value::List(names));
                        }
                        let obj = eval_arg(0, vars, out)?;
                        let mut names: Vec<String> = Vec::new();
                        if let Value::Object(class, fields) = &obj {
                            names.extend(fields.iter()
                                .map(|(k, _)| k.clone()));
                            let mut cls = vec![class.clone()];
                            cls.extend(class_bases(class, modules));
                            for c in cls {
                                for key in modules.keys() {
                                    if let Some(m) = key.strip_prefix(
                                        &format!("{c}.")) {
                                        names.push(m.to_string());
                                    }
                                }
                            }
                        }
                        names.sort();
                        names.dedup();
                        Ok(Value::List(names.into_iter()
                            .map(Value::Str).collect()))
                    }
                    "vars" | "globals" | "locals" => {
                        need(0, 1)?;
                        if fname == "vars" && arg_texts.len() == 1 {
                            let obj = eval_arg(0, vars, out)?;
                            return match obj {
                                Value::Object(_, fields) => Ok(
                                    Value::Dict(fields.into_iter()
                                        .map(|(k, v)|
                                            (Value::Str(k), v))
                                        .collect())),
                                _ => Err("vars 需要对象".into()),
                            };
                        }
                        let mut pairs: Vec<(Value, Value)> = vars.iter()
                            .filter(|(k, _)| !k.starts_with("__"))
                            .map(|(k, v)|
                                (Value::Str(k.clone()), v.clone()))
                            .collect();
                        pairs.sort_by(|a, b|
                            a.0.display().cmp(&b.0.display()));
                        Ok(Value::Dict(pairs))
                    }
                    "divmod" => {
                        need(2, 2)?;
                        let a = eval_arg(0, vars, out)?.as_num()
                            .ok_or("divmod 操作数不是数值")?;
                        let b = eval_arg(1, vars, out)?.as_num()
                            .ok_or("divmod 操作数不是数值")?;
                        if b == 0.0 {
                            return Err("divmod 除数不能为 0".into());
                        }
                        Ok(Value::Tuple(vec![
                            Value::Num((a / b).floor()),
                            Value::Num(a - (a / b).floor() * b)]))
                    }
                    "pow" => {
                        need(2, 3)?;
                        let a = eval_arg(0, vars, out)?.as_num()
                            .ok_or("pow 操作数不是数值")?;
                        let b = eval_arg(1, vars, out)?.as_num()
                            .ok_or("pow 操作数不是数值")?;
                        let r = a.powf(b);
                        if arg_texts.len() == 3 {
                            let m = eval_arg(2, vars, out)?.as_num()
                                .ok_or("pow 模数不是数值")?;
                            if m == 0.0 {
                                return Err("pow 模数不能为 0".into());
                            }
                            Ok(Value::Num(r % m))
                        } else {
                            Ok(Value::Num(r))
                        }
                    }
                    "ascii" => {
                        need(1, 1)?;
                        let v = eval_arg(0, vars, out)?;
                        let text = match &v {
                            Value::Str(t) => format!("'{t}'"),
                            _ => v.display(),
                        };
                        Ok(Value::Str(text.chars().map(|c|
                            if c.is_ascii() { c.to_string() }
                            else { format!("\\u{:04x}", c as u32) })
                            .collect()))
                    }
                    "bytearray" | "bytes" | "memoryview" => {
                        need(0, 2)?;
                        if arg_texts.is_empty() {
                            return Ok(Value::List(Vec::new()));
                        }
                        match eval_arg(0, vars, out)? {
                            Value::Str(t) => Ok(Value::List(
                                t.bytes().map(|b|
                                    Value::Num(b as f64)).collect())),
                            Value::Num(n) => Ok(Value::List(
                                vec![Value::Num(0.0);
                                     (n as usize).min(10000)])),
                            v => Ok(Value::List(py_iter_items(v)?)),
                        }
                    }
                    "complex" => {
                        need(0, 2)?;
                        let (re, im) = if arg_texts.is_empty() {
                            (0.0, 0.0)
                        } else if arg_texts.len() == 1 {
                            match eval_arg(0, vars, out)? {
                                Value::Num(n) => (n, 0.0),
                                Value::Str(t) => {
                                    let t = t.trim().trim_end_matches('j');
                                    match t.split_once('+') {
                                        Some((a, b)) => (
                                            a.trim().parse().unwrap_or(0.0),
                                            b.trim().parse().unwrap_or(0.0)),
                                        None => (t.parse().unwrap_or(0.0),
                                                 0.0),
                                    }
                                }
                                _ => return Err(
                                    "complex 参数不合法".into()),
                            }
                        } else {
                            (eval_arg(0, vars, out)?.as_num()
                                .ok_or("complex 实部不是数值")?,
                             eval_arg(1, vars, out)?.as_num()
                                .ok_or("complex 虚部不是数值")?)
                        };
                        Ok(Value::Object("complex".into(), vec![
                            ("real".into(), Value::Num(re)),
                            ("imag".into(), Value::Num(im))]))
                    }
                    "frozenset" => {
                        need(0, 1)?;
                        if arg_texts.is_empty() {
                            return Ok(Value::Set(Vec::new()));
                        }
                        let mut uniq: Vec<Value> = Vec::new();
                        for it in py_iter_items(
                            eval_arg(0, vars, out)?)? {
                            if !uniq.contains(&it) { uniq.push(it); }
                        }
                        Ok(Value::Set(uniq))
                    }
                    "slice" => {
                        need(1, 3)?;
                        let mut parts = Vec::new();
                        for i in 0..arg_texts.len() {
                            parts.push(eval_arg(i, vars, out)?);
                        }
                        Ok(Value::Tuple(parts))
                    }
                    "iter" => {
                        need(1, 1)?;
                        let items = py_iter_items(
                            eval_arg(0, vars, out)?)?;
                        Ok(Value::Object("__iterator".into(), vec![
                            ("items".into(), Value::List(items)),
                            ("index".into(), Value::Num(0.0))]))
                    }
                    "next" => {
                        need(1, 2)?;
                        let it = eval_arg(0, vars, out)?;
                        let (items, index) = match &it {
                            Value::Object(c, _) if c == "__iterator" => (
                                it.field("items").unwrap_or(
                                    Value::List(Vec::new())),
                                it.field("index")
                                    .and_then(|v| v.as_num())
                                    .unwrap_or(0.0) as usize),
                            _ => return Err(
                                "next 需要 iter() 得到的迭代器".into()),
                        };
                        let list = py_iter_items(items)?;
                        if index >= list.len() {
                            if arg_texts.len() == 2 {
                                return eval_arg(1, vars, out);
                            }
                            return Err("StopIteration：迭代器已取完"
                                .into());
                        }
                        let value = list[index].clone();
                        // 写回推进后的迭代器（变量路径时）
                        let mut new_it = it.clone();
                        let _ = new_it.set_field("index",
                            Value::Num((index + 1) as f64));
                        let _ = py_assign_path(
                            arg_texts[0].trim(), new_it, vars, out,
                            modules, depth);
                        Ok(value)
                    }
                    "eval" => {
                        need(1, 1)?;
                        let code = eval_arg(0, vars, out)?.display();
                        py_expr(code.trim(), 0)?
                            .eval_expr(vars, out, modules, depth)
                    }
                    "exec" => {
                        need(1, 1)?;
                        let code = eval_arg(0, vars, out)?.display();
                        let (chain, _, _) =
                            parse_python_to_blocks(&code)?;
                        let mut merged = modules.clone();
                        collect_modules(&chain, &mut merged);
                        chain.run(vars, out, &merged, depth, 0, 0);
                        Ok(Value::None)
                    }
                    "compile" => {
                        need(1, 3)?;
                        eval_arg(0, vars, out)
                    }
                    "help" => {
                        need(0, 1)?;
                        Ok(Value::Str(
                            "积木试运行内置函数：print/len/range/abs/round/\
                             int/float/str/list/dict/set/tuple/sum/min/max/\
                             sorted/reversed/enumerate/zip/map/filter/id/\
                             deepcopy/getattr/setattr/hasattr/divmod/pow/\
                             iter/next/eval/exec/dir/vars/callable/hash/\
                             ascii/bytearray/bytes/complex/frozenset/\
                             slice/isinstance/type/repr/format/chr/ord/\
                             bin/hex/oct/input/open".into()))
                    }
                    "breakpoint" => Ok(Value::None),
                    "issubclass" => {
                        need(2, 2)?;
                        let a = arg_texts[0].trim();
                        let b = arg_texts[1].trim()
                            .trim_matches(|c| c == '(' || c == ')');
                        Ok(Value::Bool(b.split(',').any(|t|
                            is_instance_of(a, t.trim(), modules, 0))))
                    }
                    "staticmethod" | "classmethod" | "property" => {
                        need(1, 1)?;
                        let name = arg_texts[0].trim();
                        if py_is_ident(name) {
                            Ok(Value::Str(name.to_string()))
                        } else {
                            eval_arg(0, vars, out)
                        }
                    }
                    "print" => {
                        let mut parts = Vec::new();
                        for i in 0..arg_texts.len() {
                            parts.push(eval_arg(i, vars, out)?
                                .display());
                        }
                        out.push(parts.join(" "));
                        Ok(Value::None)
                    }
                    "object" => {
                        need(0, 0)?;
                        Ok(Value::Object("object".into(), Vec::new()))
                    }
                    "__import__" => {
                        need(1, 1)?;
                        let name = eval_arg(0, vars, out)?.display();
                        if py_is_common_module(
                            name.split('.').next().unwrap_or("")) {
                            Ok(Value::Object(
                                format!("module:{name}"), Vec::new()))
                        } else {
                            Err(format!("模块 {name} 暂不支持导入"))
                        }
                    }
                    "aiter" | "anext" => Err(format!(
                        "{fname} 是异步内置，试运行暂不支持")),
                    _ => Err(format!("内置函数 {fname} 暂不支持")),
                }
            }
            "attr_get" => {
                let attr = self.value.trim().to_string();
                // 类名.属性：类属性（实例不存在时）
                let base_text = self.left_text.trim().to_string();
                if py_is_ident(&base_text)
                    && modules.contains_key(&format!("class:{base_text}"))
                    && !vars.contains_key(&base_text) {
                    return class_attr_value(&base_text, &attr, vars, out,
                                            modules, depth)
                        .ok_or_else(|| format!(
                            "类 {base_text} 没有属性 {attr}"));
                }
                let base = self.eval_operand(vars, out, modules, depth)?;
                match &base {
                    Value::Object(class, _) => {
                        if let Some(v) = base.field(&attr) {
                            if v.is_cycle_ref() { Ok(base.clone()) }
                            else { Ok(v) }
                        } else if let Some(v) = class_attr_value(
                            class, &attr, vars, out, modules, depth) {
                            Ok(v)
                        } else {
                            Err(format!("对象 {class} 没有属性 {attr}"))
                        }
                    }
                    Value::Dict(pairs) => pairs.iter()
                        .find(|(k, _)| k.display() == attr)
                        .map(|(_, v)| v.clone())
                        .ok_or_else(|| format!("字典没有键 {attr}")),
                    _ => Err(format!("{} 没有属性 {attr}",
                                     base.display())),
                }
            }
            "py_method" => {
                // super().方法(args)：调父类方法，self 写回当前 self 变量
                if self.left_text.trim() == "super()" {
                    let cur_class = vars.get("__current_class")
                        .map(|v| v.display()).unwrap_or_default();
                    let self_name = vars.get("__current_self")
                        .map(|v| v.display())
                        .unwrap_or_else(|| "self".into());
                    let obj = vars.get(&self_name).cloned()
                        .ok_or_else(|| "super() 只能在方法里用"
                            .to_string())?;
                    let parent = class_bases(&cur_class, modules)
                        .into_iter().next()
                        .ok_or_else(|| format!(
                            "类 {cur_class} 没有父类，不能用 super()"))?;
                    let mut margs: Vec<(Option<String>, Value)> =
                        Vec::new();
                    for part in split_args(&self.right_text) {
                        let (kw, text) = match py_find_assign(&part, "=") {
                            Some(i) if py_is_ident(part[..i].trim()) =>
                                (Some(part[..i].trim().to_string()),
                                 part[i + 1..].trim().to_string()),
                            _ => (None, part.clone()),
                        };
                        margs.push((kw, py_expr(&text, 0)?
                            .eval_expr(vars, out, modules, depth)?));
                    }
                    let (ret, new_obj) = call_method(
                        obj, &parent, self.value.trim(), margs,
                        vars, out, modules, depth)?;
                    vars.insert(self_name, new_obj);
                    return Ok(ret);
                }
                // 类名.方法(args)：静态/类方法，或显式传 self
                let base_text = self.left_text.trim().to_string();
                if py_is_ident(&base_text)
                    && modules.contains_key(&format!("class:{base_text}"))
                    && !vars.contains_key(&base_text)
                    && find_method(&base_text, self.value.trim(),
                                   modules, 0).is_some() {
                    let mut margs: Vec<(Option<String>, Value)> =
                        Vec::new();
                    for part in split_args(&self.right_text) {
                        let (kw, text) = match py_find_assign(&part, "=") {
                            Some(i) if py_is_ident(part[..i].trim()) =>
                                (Some(part[..i].trim().to_string()),
                                 part[i + 1..].trim().to_string()),
                            _ => (None, part.clone()),
                        };
                        margs.push((kw, py_expr(&text, 0)?
                            .eval_expr(vars, out, modules, depth)?));
                    }
                    // 首参是实例则按实例方法调，否则静态方法
                    if let Some((None, Value::Object(class, _))) =
                        margs.first().cloned() {
                        let obj = margs.remove(0).1;
                        let (ret, new_obj) = call_method(
                            obj, &class, self.value.trim(), margs,
                            vars, out, modules, depth)?;
                        let _ = new_obj;
                        return Ok(ret);
                    }
                    let dummy = Value::Object(base_text.clone(),
                                              Vec::new());
                    // 静态方法首参非 self 不绑实例；类方法 cls 绑占位对象
                    let (ret, _) = call_method(
                        dummy, &base_text, self.value.trim(), margs,
                        vars, out, modules, depth)?;
                    return Ok(ret);
                }
                let base = self.eval_operand(vars, out, modules, depth)?;
                // 对象方法：obj.方法(args)，修改后的 self 写回原路径
                if let Value::Object(class, _) = &base {
                    let class = class.clone();
                    if find_method(&class, self.value.trim(),
                                   modules, 0).is_some() {
                        let mut margs: Vec<(Option<String>, Value)> =
                            Vec::new();
                        for part in split_args(&self.right_text) {
                            let (kw, text) =
                                match py_find_assign(&part, "=") {
                                    Some(i) if py_is_ident(
                                        part[..i].trim()) =>
                                        (Some(part[..i].trim()
                                            .to_string()),
                                         part[i + 1..].trim()
                                            .to_string()),
                                    _ => (None, part.clone()),
                                };
                            margs.push((kw, py_expr(&text, 0)?
                                .eval_expr(vars, out, modules, depth)?));
                        }
                        let (ret, new_obj) = call_method(
                            base, &class, self.value.trim(), margs,
                            vars, out, modules, depth)?;
                        // 写回：base 是变量/属性/下标路径时真更新原对象
                        let _ = py_assign_path(&base_text, new_obj, vars,
                                               out, modules, depth);
                        return Ok(ret);
                    }
                }
                if self.value.trim() == "format" {
                    let mut positional = Vec::new();
                    let mut named: Vec<(String, Value)> = Vec::new();
                    for part in split_args(&self.right_text) {
                        match py_find_assign(&part, "=") {
                            Some(i) if py_is_ident(part[..i].trim()) => {
                                let v = py_expr(part[i + 1..].trim(), 0)?
                                    .eval_expr(vars, out, modules, depth)?;
                                named.push((part[..i].trim().to_string(), v));
                            }
                            _ => positional.push(py_expr(&part, 0)?
                                .eval_expr(vars, out, modules, depth)?),
                        }
                    }
                    return py_str_format(&base.display(), &positional, &named)
                        .map(Value::Str);
                }
                let mut args = Vec::new();
                for part in split_args(&self.right_text) {
                    // sort(reverse=True) 表达式形式
                    if self.value.trim() == "sort"
                        && part.trim().starts_with("reverse=") {
                        args.push(Value::Bool(
                            part.trim().ends_with("True")));
                        continue;
                    }
                    args.push(py_expr(&part, 0)?
                        .eval_expr(vars, out, modules, depth)?);
                }
                // 修改型方法表达式形式：x.append(v)/self.items.append((1,2))/
                // a[0].append(v)/嵌套 append， 按路径真改原容器，返回 None
                // （pop/setdefault 返回取出的值，与 Python 一致）
                if matches!(self.value.trim(), "append" | "extend"
                    | "insert" | "remove" | "pop" | "clear" | "sort"
                    | "reverse" | "add" | "discard" | "update"
                    | "setdefault") {
                    // a.append(a) 表达式形式：循环引用标记占位
                    let mut args = args.clone();
                    if self.value.trim() == "append"
                        && self.right_text.trim() == base_text
                        && args.len() == 1
                        && matches!(args[0], Value::List(_)
                            | Value::Dict(_) | Value::Object(_, _)) {
                        args[0] = Value::cycle_marker_for(&args[0].clone());
                    }
                    if let Ok((root, segs)) = py_path_segments(
                        &base_text, vars, out, modules, depth) {
                        let container =
                            py_container_mut(vars, &root, &segs)?;
                        return py_container_method(
                            self.value.trim(), container, args);
                    }
                }
                py_method_eval(&self.value, base, args)
            }
            "text" => Ok(Value::Str(self.value.clone())),
            "input" => {
                let prompt = self.value.clone();
                let reply = TRIAL_IO.with(|io| {
                    let mut io = io.borrow_mut();
                    let (tx, rx) = io.as_mut()?;
                    tx.send(TrialEvent::Input {
                        prompt: prompt.clone(), output: out.clone(),
                    }).ok()?;
                    rx.recv().ok()
                });
                match reply {
                    Some(Some(text)) => {
                        out.push(format!("{prompt}{text}"));
                        Ok(Value::Str(text))
                    }
                    Some(None) => Err("试运行已取消输入".into()),
                    None => Err("试运行输入通道已关闭".into()),
                }
            }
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
        if self.kind == "math_number" {
            return Err("条件不能是纯数字，须用比较或逻辑表达式".into());
        }
        // Python 真值：变量/列表/文本/字典按空与零判定
        Ok(py_truthy(&self.eval_expr(vars, out, modules, depth)?))
    }
    /// 身份键：变量（别名归一）/属性/下标路径的规范标识；
    /// 循环引用标记解析回父容器（c['self'] 的身份就是 c）
    fn identity_key(&self, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>,
                    modules: &HashMap<String, Block>, depth: usize)
        -> Option<String> {
        match self.kind.as_str() {
            "var_get" => Some(format!("var:{}",
                canonical_var(self.var(), vars))),
            "py_none" => Some("none".into()),
            "attr_get" => {
                let base = self.input.as_deref()?;
                if !matches!(base.kind.as_str(),
                             "var_get" | "attr_get" | "list_get") {
                    return None;
                }
                let base_val = base.eval_expr(vars, out, modules, depth)
                    .ok()?;
                if let Some(v) = base_val.field(self.value.trim()) {
                    if v.is_cycle_ref() {
                        return base.identity_key(vars, out, modules, depth);
                    }
                }
                Some(format!("{}.{}",
                    base.identity_key(vars, out, modules, depth)?,
                    self.value.trim()))
            }
            "list_get" => {
                let base = self.input.as_deref()?;
                let key_expr = self.input2.as_deref()?;
                if !matches!(base.kind.as_str(),
                             "var_get" | "attr_get" | "list_get") {
                    return None;
                }
                let base_val = base.eval_expr(vars, out, modules, depth)
                    .ok()?;
                let key = key_expr.eval_expr(vars, out, modules, depth)
                    .ok()?;
                let raw = match &base_val {
                    Value::Dict(pairs) => pairs.iter()
                        .find(|(k, _)| *k == key).map(|(_, v)| v.clone()),
                    Value::List(items) | Value::Tuple(items) => {
                        let idx = key.as_num()? as i64;
                        let i = if idx < 0 {
                            idx + items.len() as i64
                        } else { idx };
                        if i < 0 || i as usize >= items.len() {
                            None
                        } else {
                            Some(items[i as usize].clone())
                        }
                    }
                    _ => None,
                };
                if raw.map(|v| v.is_cycle_ref()).unwrap_or(false) {
                    return base.identity_key(vars, out, modules, depth);
                }
                Some(format!("{}[{}]",
                    base.identity_key(vars, out, modules, depth)?,
                    key.display()))
            }
            _ => None,
        }
    }
    /// 比较求值：左右任一空值报错；文本只支持 ==/!= 与字典序
    fn eval_compare(&self, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>, modules: &HashMap<String, Block>,
                    depth: usize) -> Result<bool, String> {
        let lv = self.eval_side(true, vars, out, modules, depth)?;
        let rv = self.eval_side(false, vars, out, modules, depth)?;
        if matches!(self.cmp_op(), "is" | "is not") {
            // 身份比较：同变量/别名/同路径/循环引用回父容器为同一对象；
            // 内容相等但不同变量的容器不是同一对象（c is not d）
            let left_owned;
            let left_expr: &Block = match &self.input {
                Some(e) => e,
                None => {
                    left_owned = py_expr(&self.left_text, 0)?;
                    &left_owned
                }
            };
            let right_owned;
            let right_expr: &Block = match &self.input2 {
                Some(e) => e,
                None => {
                    right_owned = py_expr(&self.right_text, 0)?;
                    &right_owned
                }
            };
            let lk = left_expr.identity_key(vars, out, modules, depth);
            let rk = right_expr.identity_key(vars, out, modules, depth);
            let same = match (&lk, &rk) {
                (Some(a), Some(b)) if a.starts_with("var:")
                    && b.starts_with("var:") => a == b,
                _ => match (&lv, &rv) {
                    (Value::None, Value::None) => true,
                    (Value::Bool(a), Value::Bool(b)) => a == b,
                    (Value::Num(a), Value::Num(b)) => a == b,
                    (Value::Str(a), Value::Str(b)) => a == b,
                    _ => false,
                },
            };
            return Ok(if self.cmp_op() == "is" { same } else { !same });
        }
        if matches!(self.cmp_op(), "in" | "not in") {
            let found = match &rv {
                Value::List(items) | Value::Tuple(items)
                | Value::Set(items) => items.contains(&lv),
                Value::Str(t) => t.contains(&lv.display()),
                Value::Dict(pairs) => pairs.iter().any(|(k, _)| *k == lv),
                _ => return Err("空值：in 右侧不是列表或文本".into()),
            };
            return Ok(if self.cmp_op() == "in" { found } else { !found });
        }
        if matches!(&lv, Value::None) || matches!(&rv, Value::None) {
            return Ok(match self.cmp_op() {
                "==" => lv == rv, "!=" => lv != rv,
                _ => return Err("None 只支持 ==/!= 比较".into()),
            });
        }
        if let (Value::Dict(a), Value::Dict(b)) = (&lv, &rv) {
            return Ok(match self.cmp_op() {
                "==" => a == b, "!=" => a != b,
                _ => return Err("字典只支持 ==/!= 比较".into()),
            });
        }
        if let (Value::Set(a), Value::Set(b)) = (&lv, &rv) {
            let sub = a.iter().all(|x| b.contains(x));
            let sup = b.iter().all(|x| a.contains(x));
            return Ok(match self.cmp_op() {
                "==" => sub && sup, "!=" => !(sub && sup),
                "<=" => sub, ">=" => sup,
                "<" => sub && !sup, ">" => sup && !sub,
                _ => return Err("集合只支持 ==/!=/子集比较".into()),
            });
        }
        if let (Value::Tuple(a), Value::Tuple(b)) = (&lv, &rv) {
            return Ok(match self.cmp_op() {
                "==" => a == b, "!=" => a != b,
                _ => return Err("元组只支持 ==/!= 比较".into()),
            });
        }
        if let (Value::List(a), Value::List(b)) = (&lv, &rv) {
            return Ok(match self.cmp_op() {
                "==" => a == b, "!=" => a != b,
                _ => return Err("列表只支持 ==/!= 比较".into()),
            });
        }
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
                      depth: usize)
        -> Result<Vec<(Option<String>, Value)>, String> {
        // module_call 语句槽在 value/input；module_call_expr 槽在 left_text/input
        if let Some(e) = &self.input {
            return Ok(vec![(None, e.eval_expr(vars, out, modules, depth)?)]);
        }
        let text = if self.kind == "module_call_expr" {
            &self.left_text
        } else {
            &self.value
        };
        let mut args = Vec::new();
        for part in split_args(text) {
            // 关键字参数 name=expr
            let (kw, expr_text) = match py_find_assign(&part, "=") {
                Some(i) if py_is_ident(part[..i].trim()) =>
                    (Some(part[..i].trim().to_string()),
                     part[i + 1..].trim().to_string()),
                _ => (None, part.clone()),
            };
            let v = match py_expr(&expr_text, 0) {
                Ok(b) => b.eval_expr(vars, out, modules, depth)?,
                Err(_) => parse_value_text(&expr_text, vars)?,
            };
            args.push((kw, v));
        }
        Ok(args)
    }
    /// 试运行真执行。loop_depth/fn_depth 用于 break/continue/return 合法性校验，
    /// 信号穿透嵌套传到最近循环/模块调用处。
    fn run(&self, vars: &mut HashMap<String, Value>, out: &mut Vec<String>,
           modules: &HashMap<String, Block>, depth: usize,
           loop_depth: usize, fn_depth: usize) -> Flow {
        // 全局步数预算：嵌套循环/递归再深也不会卡死界面
        let steps = RUN_STEPS.fetch_add(1,
            std::sync::atomic::Ordering::Relaxed);
        if steps > 200_000 {
            if steps == 200_001 {
                out.push("错误：试运行步数超过 200000，已停止（可能死循环）".into());
            }
            return Flow::Error;
        }
        let out_before = out.len();
        let flow = match self.kind.as_str() {
            "repeat" => match self.eval_param_num(vars, out, modules, depth) {
                Ok(v) if !v.is_finite() || v.fract() != 0.0 || v > 1000.0 => {
                    out.push(format!(
                        "错误：重复次数须为 0 到 1000 的整数，实际 {v}"));
                    Flow::Error
                }
                Ok(v) => {
                    let mut flow = Flow::Normal;
                    for _ in 0..(v as i64).max(0) {
                        if let Some(b) = &self.body {
                            match b.run(vars, out, modules, depth,
                                        loop_depth + 1, fn_depth) {
                                Flow::Break => break,
                                Flow::Continue | Flow::Normal => {}
                                ret @ (Flow::Return(_) | Flow::Error) => { flow = ret; break; }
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
            "while" | "repeat_until" => {
                // 重复执行直到【条件】：条件为真停止、为假执行 body
                let mut guard = 0;
                let mut flow = Flow::Normal;
                loop {
                    match self.cond_result(vars, out, modules, depth) {
                        Ok(true) => break,
                        Ok(false) if guard < 1000 => {
                            guard += 1;
                            if let Some(b) = &self.body {
                                match b.run(vars, out, modules, depth,
                                            loop_depth + 1, fn_depth) {
                                    Flow::Break => break,
                                    Flow::Continue | Flow::Normal => {}
                                    ret @ (Flow::Return(_) | Flow::Error) => { flow = ret; break; }
                                }
                            }
                        }
                        Ok(false) => {
                            out.push("错误：重复执行直到循环超过 1000 次，已停止（可能死循环）".into());
                            break;
                        }
                        Err(e) => {
                            out.push(format!("错误：{e}（重复执行直到条件）"));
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
                        Ok(Value::List(items) | Value::Tuple(items)
                        | Value::Set(items)) => {
                            let mut flow = Flow::Normal;
                            for item in items {
                                let names: Vec<String> = split_args(&var);
                                if let Err(e) = py_unpack_into(&names, item, vars) {
                                    out.push(format!("错误：{e}（遍历解包）"));
                                    flow = Flow::Error;
                                    break;
                                }
                                if let Some(b) = &self.body {
                                    match b.run(vars, out, modules, depth,
                                                loop_depth + 1, fn_depth) {
                                        Flow::Break => break,
                                        Flow::Continue | Flow::Normal => {}
                                        ret @ (Flow::Return(_) | Flow::Error) => {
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
                                        ret @ (Flow::Return(_) | Flow::Error) => {
                                            flow = ret; break;
                                        }
                                    }
                                }
                            }
                            flow
                        }
                        Ok(v) if py_file_path(&v).is_some() => {
                            let content = py_file_content(
                                &py_file_path(&v).unwrap());
                            let mut flow = Flow::Normal;
                            for line in content.lines() {
                                vars.insert(var.clone(), Value::Str(
                                    format!("{line}\n")));
                                if let Some(b) = &self.body {
                                    match b.run(vars, out, modules, depth,
                                                loop_depth + 1, fn_depth) {
                                        Flow::Break => break,
                                        Flow::Continue | Flow::Normal => {}
                                        ret @ (Flow::Return(_)
                                        | Flow::Error) => {
                                            flow = ret; break;
                                        }
                                    }
                                }
                            }
                            flow
                        }
                        Ok(Value::Dict(pairs)) => {
                            let mut flow = Flow::Normal;
                            for (k, _) in pairs {
                                let names: Vec<String> = split_args(&var);
                                if let Err(e) = py_unpack_into(&names, k, vars) {
                                    out.push(format!("错误：{e}（遍历解包）"));
                                    flow = Flow::Error;
                                    break;
                                }
                                if let Some(b) = &self.body {
                                    match b.run(vars, out, modules, depth,
                                                loop_depth + 1, fn_depth) {
                                        Flow::Break => break,
                                        Flow::Continue | Flow::Normal => {}
                                        ret @ (Flow::Return(_) | Flow::Error) => {
                                            flow = ret; break;
                                        }
                                    }
                                }
                            }
                            flow
                        }
                        Ok(_) => {
                            out.push("错误：遍历对象不是列表/范围/文本/字典".into());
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
            "py_call" => {
                // 内置函数作语句：真求值，返回值丢弃
                if let Err(e) = self.eval_expr(vars, out, modules, depth) {
                    out.push(format!("错误：{e}"));
                }
                Flow::Normal
            }
            "module_def" | "method_def" => Flow::Normal,
            // 类定义：类属性求值存档（实例化时作初始字段），方法不执行
            "class_def" => {
                let mut cur = self.body.as_deref();
                while let Some(b) = cur {
                    if b.kind == "var_set" {
                        match b.eval_param(vars, out, modules, depth) {
                            Ok(v) => {
                                vars.insert(format!(
                                    "__classattr_{}_{}",
                                    self.var(), b.var()), v);
                            }
                            Err(e) => out.push(format!(
                                "错误：{e}（类 {} 属性 {}）",
                                self.var(), b.var())),
                        }
                    } else if !matches!(b.kind.as_str(),
                        "method_def" | "comment" | "class_def") {
                        let mut single = b.clone();
                        single.next = None;
                        single.run(vars, out, modules, depth,
                                   loop_depth, fn_depth);
                    }
                    cur = b.next.as_deref();
                }
                Flow::Normal
            }
            // 属性赋值 obj.x = v / self.x = v / Class.x = v
            "attr_set" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => {
                        let base = self.left_text.trim().to_string();
                        // node.next = node / self.next = self：循环引用
                        let v = if matches!(&self.input,
                                Some(e) if e.kind == "var_get"
                                    && e.var() == base)
                            && matches!(v, Value::Object(_, _)
                                | Value::Dict(_) | Value::List(_)) {
                            Value::cycle_marker_for(&v)
                        } else { v };
                        if py_is_ident(&base)
                            && modules.contains_key(
                                &format!("class:{base}"))
                            && !vars.contains_key(&base) {
                            vars.insert(format!(
                                "__classattr_{base}_{}", self.var()), v);
                        } else if let Err(e) = py_assign_path(
                            &format!("{base}.{}", self.var()), v,
                            vars, out, modules, depth) {
                            out.push(format!("错误：{e}（属性赋值）"));
                        }
                    }
                    Err(e) => out.push(format!("错误：{e}（属性赋值）")),
                }
                Flow::Normal
            }
            // 方法调用语句 obj.方法(args) / super().方法(args)：
            // 走表达式求值（含 self 写回），返回值丢弃
            "method_call" => {
                let mut expr = Block::new("py_method", self.var(),
                                          self.colour, self.var());
                expr.left_text = self.left_text.clone();
                expr.right_text = match &self.input {
                    Some(e) => e.expr_code(),
                    None => self.value.clone(),
                };
                expr.input = py_expr(self.left_text.trim(), 0).ok()
                    .map(Box::new);
                if let Err(e) = expr.eval_expr(vars, out, modules, depth) {
                    out.push(format!("错误：{e}"));
                }
                Flow::Normal
            }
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
                // 向【列表】添加【元素】：列表可为变量/self.items/
                // a[0]/obj.tags 等路径，元素可为元组/嵌套列表/调用结果
                let name = self.left_text.trim().to_string();
                if name.is_empty() {
                    out.push("错误：空值：列表名未填写".into());
                } else {
                    match self.eval_param(vars, out, modules, depth) {
                        Ok(item) => {
                            // a.append(a)：循环引用标记占位
                            let item = if matches!(&self.input,
                                    Some(e) if e.kind == "var_get"
                                        && e.var() == name)
                                && matches!(item, Value::List(_)
                                    | Value::Dict(_)
                                    | Value::Object(_, _)) {
                                Value::cycle_marker_for(&item)
                            } else { item };
                            let path = py_path_segments(
                                &name, vars, out, modules, depth);
                            match path {
                                Ok((root, segs)) =>
                                    match py_container_mut(
                                        vars, &root, &segs) {
                                        Ok(Value::List(items)) =>
                                            items.push(item),
                                        Ok(_) => out.push(format!(
                                            "错误：{name} 不是列表，不能添加")),
                                        Err(e) => out.push(format!(
                                            "错误：{e}（添加元素）")),
                                    },
                                Err(e) => out.push(format!(
                                    "错误：{e}（添加元素）")),
                            }
                        }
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
            "motor_stop" | "comment" | "program_start" => Flow::Normal,
            _ if self.hw_spec().is_some() => {
                // 通用硬件语句试运行为模拟状态执行：真校验参数并维护
                // 模拟引脚/串口/I2C 状态，不装样子输出动作（提示见试运行头）
                if let Err(e) = self.hw_eval(vars, out, modules, depth) {
                    out.push(format!("错误：{e}"));
                }
                Flow::Normal
            }
            _ if ext_block_def(&self.kind).is_some() => {
                // 扩展语句试运行为模拟执行：只校验参数真报错，不装样子输出动作
                if self.has_param() {
                    let def = ext_block_def(&self.kind).unwrap();
                    // 文本参数（显示文本/WiFi名称/消息）按文本校验，空值真报错
                    let check = if def.param_text {
                        if self.input.is_none() && self.value.trim().is_empty() {
                            Err("空值：文本参数未填写".to_string())
                        } else {
                            self.eval_param(vars, out, modules, depth)
                                .map(|_| 0.0)
                        }
                    } else {
                        self.eval_param_num(vars, out, modules, depth)
                    };
                    if let Err(e) = check {
                        out.push(format!("错误：{e}（{}参数）", self.label));
                    }
                }
                Flow::Normal
            }
            "py_with" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(handle) => {
                        if !self.left_text.trim().is_empty() {
                            vars.insert(self.left_text.trim().to_string(),
                                        handle);
                        }
                        self.body.as_ref()
                            .map(|b| b.run(vars, out, modules, depth,
                                           loop_depth, fn_depth))
                            .unwrap_or(Flow::Normal)
                    }
                    Err(e) => {
                        out.push(format!("错误：{e}（打开文件）"));
                        Flow::Normal
                    }
                }
            }
            "py_try" => {
                let before = out.len();
                let flow = self.body.as_ref()
                    .map(|b| b.run(vars, out, modules, depth,
                                   loop_depth, fn_depth))
                    .unwrap_or(Flow::Normal);
                let flow = if flow == Flow::Error && self.body2.is_some() {
                    // 吞掉 try 内的错误行，执行 except 分支
                    out.truncate(before);
                    if !self.left_text.trim().is_empty() {
                        vars.insert(self.left_text.trim().to_string(),
                                    Value::Str("错误".into()));
                    }
                    self.body2.as_ref()
                        .map(|b| b.run(vars, out, modules, depth,
                                       loop_depth, fn_depth))
                        .unwrap_or(Flow::Normal)
                } else if flow == Flow::Normal {
                    // try-else：无异常才执行
                    match &self.input2 {
                        Some(els) => els.run(vars, out, modules, depth,
                                             loop_depth, fn_depth),
                        None => flow,
                    }
                } else { flow };
                if let Some(fin) = &self.input {
                    let fin_flow = fin.run(vars, out, modules, depth,
                                           loop_depth, fn_depth);
                    if fin_flow != Flow::Normal { fin_flow } else { flow }
                } else { flow }
            }
            "py_assert" => {
                match self.cond_result(vars, out, modules, depth) {
                    Ok(true) => {}
                    Ok(false) => out.push(if self.right_text.trim().is_empty() {
                        "错误：断言失败".into()
                    } else {
                        format!("错误：断言失败：{}",
                            self.right_text.trim()
                                .trim_matches(|c| c == '"' || c == '\''))
                    }),
                    Err(e) => out.push(format!("错误：{e}（断言）")),
                }
                Flow::Normal
            }
            "py_raise" => {
                let msg = self.eval_param(vars, out, modules, depth)
                    .map(|v| v.display())
                    .unwrap_or_else(|_| self.value.clone());
                out.push(format!("错误：{msg}"));
                Flow::Error
            }
            "py_del" => {
                let target = self.left_text.trim();
                if py_is_ident(target) {
                    if vars.remove(target).is_none() {
                        out.push(format!("错误：变量 {target} 不存在，无法删除"));
                    }
                } else if target.contains('.')
                    && !target.contains('[') {
                    // del obj.attr：按路径删对象字段
                    let (base, attr) = target.rsplit_once('.').unwrap();
                    let path = py_path_segments(
                        base.trim(), vars, out, modules, depth);
                    match path {
                        Ok((root, segs)) => match py_container_mut(
                            vars, &root, &segs) {
                            Ok(Value::Object(_, fields)) => {
                                let before = fields.len();
                                fields.retain(|(k, _)| k != attr.trim());
                                if fields.len() == before {
                                    out.push(format!(
                                        "错误：属性 {} 不存在，无法删除",
                                        attr.trim()));
                                }
                            }
                            _ => out.push(format!(
                                "错误：无法删除 {target}")),
                        },
                        Err(e) => out.push(format!("错误：{e}")),
                    }
                } else if let Some((base, inside)) = py_bracket_parts(target) {
                    let key = py_expr(inside, 0)
                        .and_then(|b| b.eval_expr(vars, out, modules, depth));
                    match (key, vars.get_mut(base)) {
                        (Ok(key), Some(Value::Dict(pairs))) => {
                            pairs.retain(|(k, _)| *k != key);
                        }
                        (Ok(key), Some(Value::List(items))) => {
                            if let Some(idx) = key.as_num() {
                                let i = if idx < 0.0 {
                                    idx as i64 + items.len() as i64
                                } else { idx as i64 };
                                if i >= 0 && (i as usize) < items.len() {
                                    items.remove(i as usize);
                                } else {
                                    out.push("错误：下标越界，无法删除".into());
                                }
                            }
                        }
                        _ => out.push(format!(
                            "错误：无法删除 {target}")),
                    }
                }
                Flow::Normal
            }
            "list_method" => {
                let name = self.left_text.trim().to_string();
                let arg = if self.input.is_some() {
                    match self.eval_param(vars, out, modules, depth) {
                        Ok(v) => Some(v),
                        Err(e) => {
                            out.push(format!("错误：{e}（列表方法参数）"));
                            None
                        }
                    }
                } else { None };
                let insert_idx = if self.value.trim() == "insert" {
                    py_expr(&self.right_text, 0)
                        .and_then(|b| b.eval_expr(vars, out, modules, depth))
                        .and_then(|n| n.as_num()
                            .ok_or_else(|| "空值：insert 下标不是数值".to_string()))
                        .map(|n| n as i64)
                } else { Ok(0) };
                // 容器路径：变量/self.items/a[0].tags 都按路径改原容器
                let (root, segs) = py_path_segments(
                    &name, vars, out, modules, depth)
                    .unwrap_or_else(|_| (name.clone(), Vec::new()));
                let mut handled = false;
                // 文件 write/writelines/close、集合 add/discard/*_update、
                // 字典 setdefault（变量类型分发）
                match self.value.trim() {
                    "write" | "writelines" => {
                        let path = py_expr(&name, 0)
                            .and_then(|b| b.eval_expr(
                                vars, out, modules, depth))
                            .ok().and_then(|v| py_file_path(&v));
                        match (path, arg.clone()) {
                            (Some(path), Some(v)) => {
                                let text = if self.value.trim() == "write" {
                                    v.display()
                                } else {
                                    py_iter_items(v).map(|items| items
                                        .iter().map(|x| x.display())
                                        .collect::<String>())
                                        .unwrap_or_default()
                                };
                                VIRTUAL_FILES.with(|fs| {
                                    fs.borrow_mut().entry(path)
                                        .or_default().push_str(&text);
                                });
                            }
                            _ => out.push(format!(
                                "错误：{name} 不是打开的文件，无法 write")),
                        }
                        handled = true;
                    }
                    "close" => { handled = true; }
                    "add" | "discard" => {
                        match (arg.clone(), py_container_mut(vars, &root, &segs).ok()) {
                            (Some(v), Some(Value::Set(items))) => {
                                if self.value.trim() == "add" {
                                    if !items.contains(&v) { items.push(v); }
                                } else {
                                    items.retain(|x| *x != v);
                                }
                            }
                            _ => out.push(format!(
                                "错误：{name} 不是集合，无法 {}",
                                self.value.trim())),
                        }
                        handled = true;
                    }
                    "intersection_update" | "difference_update"
                    | "symmetric_difference_update" => {
                        let other = arg.clone().and_then(|v|
                            py_iter_items(v).ok()).unwrap_or_default();
                        if let Some(Value::Set(items)) = py_container_mut(vars, &root, &segs).ok() {
                            match self.value.trim() {
                                "intersection_update" =>
                                    items.retain(|x| other.contains(x)),
                                "difference_update" =>
                                    items.retain(|x| !other.contains(x)),
                                _ => {
                                    let old = items.clone();
                                    items.retain(|x| !other.contains(x));
                                    for x in other {
                                        if !old.contains(&x) {
                                            items.push(x);
                                        }
                                    }
                                }
                            }
                        } else {
                            out.push(format!("错误：{name} 不是集合"));
                        }
                        handled = true;
                    }
                    "setdefault" => {
                        let key = py_expr(&self.right_text, 0)
                            .and_then(|b| b.eval_expr(
                                vars, out, modules, depth));
                        match (key, arg.clone(), py_container_mut(vars, &root, &segs).ok()) {
                            (Ok(k), Some(v), Some(Value::Dict(pairs))) => {
                                if !pairs.iter().any(|(ek, _)| *ek == k) {
                                    pairs.push((k, v));
                                }
                            }
                            _ => out.push(format!(
                                "错误：setdefault 需要字典 {name}")),
                        }
                        handled = true;
                    }
                    _ => {}
                }
                if !handled && self.value.trim() == "update" {
                    match (arg.clone(), py_container_mut(vars, &root, &segs).ok()) {
                        (Some(v), Some(Value::Dict(pairs)))
                            if py_dict_pairs(&v).is_some() => {
                            for (k, val) in py_dict_pairs(&v).unwrap() {
                                if let Some(slot) = pairs.iter_mut()
                                    .find(|(ek, _)| *ek == k) {
                                    slot.1 = val;
                                } else { pairs.push((k, val)); }
                            }
                        }
                        (Some(v), Some(Value::Set(items))) => {
                            if let Ok(more) = py_iter_items(v) {
                                for x in more {
                                    if !items.contains(&x) {
                                        items.push(x);
                                    }
                                }
                            }
                        }
                        _ => out.push(format!(
                            "错误：update 需要字典/集合且 {name} 类型匹配")),
                    }
                    handled = true;
                }
                if !handled { match py_container_mut(vars, &root, &segs).ok() {
                    Some(Value::Set(items))
                        if matches!(self.value.trim(),
                            "clear" | "remove" | "pop") => {
                        match self.value.trim() {
                            "clear" => items.clear(),
                            "pop" => { items.pop(); }
                            _ => match arg {
                                Some(v) => {
                                    if items.contains(&v) {
                                        items.retain(|x| *x != v);
                                    } else {
                                        out.push("错误：集合里没有这个元素，无法 remove".into());
                                    }
                                }
                                None => out.push(
                                    "错误：remove 需要参数".into()),
                            },
                        }
                    }
                    Some(Value::Dict(pairs))
                        if self.value.trim() == "clear" => pairs.clear(),
                    Some(Value::List(items)) => match self.value.trim() {
                        "sort" => {
                            items.sort_by(|a, b|
                                match (a.as_num(), b.as_num()) {
                                    (Some(x), Some(y)) => x.partial_cmp(&y)
                                        .unwrap_or(
                                            std::cmp::Ordering::Equal),
                                    _ => a.display().cmp(&b.display()),
                                });
                            if self.right_text.contains("True") {
                                items.reverse();
                            }
                        }
                        "reverse" => items.reverse(),
                        "clear" => items.clear(),
                        "pop" => { items.pop(); }
                        "extend" => match arg {
                            Some(v) => match py_iter_items(v) {
                                Ok(more) => items.extend(more),
                                Err(e) => out.push(format!("错误：{e}（extend）")),
                            },
                            None => out.push("错误：extend 需要参数".into()),
                        },
                        "insert" => match arg {
                            Some(v) => {
                                match insert_idx {
                                    Ok(idx) => {
                                        let i = if idx < 0 {
                                            (idx + items.len() as i64)
                                                .max(0) as usize
                                        } else {
                                            (idx as usize).min(items.len())
                                        };
                                        items.insert(i, v);
                                    }
                                    Err(e) => out.push(format!("错误：{e}")),
                                }
                            }
                            None => out.push("错误：insert 需要参数".into()),
                        },
                        "remove" => match arg {
                            Some(v) => match items.iter().position(|x| *x == v) {
                                Some(i) => { items.remove(i); }
                                None => out.push(
                                    "错误：列表里没有这个元素，无法 remove".into()),
                            },
                            None => out.push("错误：remove 需要参数".into()),
                        },
                        _ => out.push(format!(
                            "错误：列表方法 .{}() 暂不支持", self.value)),
                    },
                    _ => out.push(format!(
                        "错误：空值：列表 {name} 未创建或不是列表")),
                } }
                Flow::Normal
            }
            "py_unpack" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => {
                        let names: Vec<String> = split_args(&self.left_text);
                        if let Err(e) = py_unpack_into(&names, v, vars) {
                            out.push(format!("错误：{e}（解包赋值）"));
                        }
                    }
                    Err(e) => out.push(format!("错误：{e}（解包赋值）")),
                }
                Flow::Normal
            }
            "list_set" => {
                let name = self.left_text.trim().to_string();
                match self.eval_param(vars, out, modules, depth) {
                    Ok(rhs) => {
                        // d['self'] = d / a[0] = a：循环引用标记占位
                        let rhs = if !self.value.contains(':')
                            && matches!(&self.input,
                                Some(e) if e.kind == "var_get"
                                    && e.var() == name)
                            && matches!(vars.get(&name),
                                Some(Value::Dict(_)) | Some(Value::List(_))
                                | Some(Value::Object(_, _))) {
                            Value::cycle_marker_for(
                                vars.get(&name).unwrap())
                        } else { rhs };
                        if self.value.contains(':') {
                            // 切片赋值：步长 1 可改变长度，扩展切片须等长
                            match py_slice_spec(&self.value, vars, out, modules, depth) {
                                Ok((start, stop, step)) => {
                                    let new_items = match py_iter_items(rhs) {
                                        Ok(v) => v,
                                        Err(e) => {
                                            out.push(format!("错误：{e}（切片赋值）"));
                                            Vec::new()
                                        }
                                    };
                                    match vars.get_mut(&name) {
                                        Some(Value::List(items)) => {
                                            if step == 1 {
                                                let idx = py_slice_indices(
                                                    items.len(), start, stop, 1);
                                                let (a, b) = match (idx.first(), idx.last()) {
                                                    (Some(&a), Some(&b)) => (a, b + 1),
                                                    _ => {
                                                        let a = start.map(|v| {
                                                            let v = if v < 0 {
                                                                v + items.len() as i64
                                                            } else { v };
                                                            v.clamp(0, items.len() as i64)
                                                                as usize
                                                        }).unwrap_or(0);
                                                        (a, a)
                                                    }
                                                };
                                                items.splice(a..b, new_items);
                                            } else {
                                                let idx = py_slice_indices(
                                                    items.len(), start, stop, step);
                                                if idx.len() != new_items.len() {
                                                    out.push(format!(
                                                        "错误：扩展切片赋值个数不对：{} 个位置、{} 个值",
                                                        idx.len(), new_items.len()));
                                                } else {
                                                    for (i, v) in idx.into_iter()
                                                        .zip(new_items) {
                                                        items[i] = v;
                                                    }
                                                }
                                            }
                                        }
                                        _ => out.push(format!(
                                            "错误：空值：列表 {name} 未创建或不是列表")),
                                    }
                                }
                                Err(e) => out.push(format!("错误：{e}（切片赋值）")),
                            }
                        } else if matches!(vars.get(&name), Some(Value::Dict(_))) {
                            // 字典赋值 d[key] = value
                            let key = py_expr(self.value.trim(), 0)
                                .and_then(|b| b.eval_expr(vars, out, modules, depth));
                            match key {
                                Ok(key) => {
                                    if let Some(Value::Dict(pairs)) =
                                        vars.get_mut(&name) {
                                        if let Some(slot) = pairs.iter_mut()
                                            .find(|(k, _)| *k == key) {
                                            slot.1 = rhs;
                                        } else {
                                            pairs.push((key, rhs));
                                        }
                                    }
                                }
                                Err(e) => out.push(format!("错误：{e}（字典赋值）")),
                            }
                        } else {
                            // 单下标赋值（负下标从尾数）
                            let idx = py_expr(self.value.trim(), 0)
                                .and_then(|b| b.eval_expr(vars, out, modules, depth))
                                .and_then(|v| v.as_num()
                                    .ok_or_else(|| "空值：下标不是数值".to_string()))
                                .map(|n| n as i64);
                            match idx {
                                Ok(idx) => match vars.get_mut(&name) {
                                    Some(Value::List(items)) => {
                                        let i = if idx < 0 {
                                            idx + items.len() as i64
                                        } else { idx };
                                        if i < 0 || i as usize >= items.len() {
                                            out.push(format!(
                                                "错误：下标越界：下标 {idx} 不存在（共 {} 项）",
                                                items.len()));
                                        } else {
                                            items[i as usize] = rhs;
                                        }
                                    }
                                    _ => out.push(format!(
                                        "错误：空值：列表 {name} 未创建或不是列表")),
                                },
                                Err(e) => out.push(format!("错误：{e}（下标赋值）")),
                            }
                        }
                    }
                    Err(e) => out.push(format!("错误：{e}（下标/切片赋值）")),
                }
                Flow::Normal
            }
            "text_print" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => {
                        // print(obj) 走 __str__，没有再走 __repr__
                        let shown = if let Value::Object(class, _) = &v {
                            let m = ["__str__", "__repr__"].iter()
                                .find(|m| find_method(
                                    class, m, modules, 0).is_some());
                            match m {
                                Some(m) => call_method(
                                    v.clone(), class, m, Vec::new(),
                                    vars, out, modules, depth)
                                    .map(|(r, _)| r.display())
                                    .unwrap_or_else(|_| v.display()),
                                None => v.display(),
                            }
                        } else { v.display() };
                        out.push(shown);
                    }
                    Err(e) => out.push(format!("错误：{e}（输出内容）")),
                }
                Flow::Normal
            }
            "var_set" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => {
                        // 别名记录：b = a 时 b 与 a 同一对象（is/id 用）
                        let alias_key = format!("__alias_{}", self.var());
                        match &self.input {
                            Some(e) if e.kind == "var_get"
                                && matches!(v, Value::List(_)
                                    | Value::Dict(_) | Value::Set(_)
                                    | Value::Tuple(_)
                                    | Value::Object(_, _)) => {
                                let src = canonical_var(e.var(), vars);
                                if src != self.var() {
                                    vars.insert(alias_key,
                                                Value::Str(src));
                                } else {
                                    vars.remove(&alias_key);
                                }
                            }
                            _ => { vars.remove(&alias_key); }
                        }
                        vars.insert(self.var().to_string(), v);
                    }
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
            _ => {
                out.push(format!("错误：未知积木「{}」（{}），无法试运行",
                                 self.label, self.kind));
                Flow::Error
            }
        };
        // 出错即停：本块新增错误行则不再执行后续积木，循环内不刷屏
        let flow = if flow == Flow::Normal
            && out[out_before..].iter().any(|l| l.starts_with("错误")) {
            Flow::Error
        } else { flow };
        // break/continue/return/错误信号穿透：不再执行下方拼接的语句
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

/// Python 真值：0/空文本/空列表/False 为假
/// 变量别名归一：b = a 后 b 的身份键归到 a（var_set 时记录 __alias_b）
fn canonical_var(name: &str, vars: &HashMap<String, Value>) -> String {
    let mut cur = name.to_string();
    for _ in 0..20 {
        match vars.get(&format!("__alias_{cur}")) {
            Some(Value::Str(next)) if next != &cur => cur = next.clone(),
            _ => break,
        }
    }
    cur
}
fn py_truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0,
        Value::Str(t) => !t.is_empty(),
        Value::List(items) | Value::Tuple(items) | Value::Set(items) =>
            !items.is_empty(),
        Value::Dict(pairs) => !pairs.is_empty(),
        Value::Object(_, _) => true,
        Value::None => false,
    }
}
/// 可迭代值展开：列表原样、文本拆字符
fn py_iter_items(v: Value) -> Result<Vec<Value>, String> {
    match v {
        Value::List(items) | Value::Tuple(items) | Value::Set(items) =>
            Ok(items),
        Value::Str(t) => Ok(t.chars()
            .map(|c| Value::Str(c.to_string())).collect()),
        Value::Dict(pairs) => Ok(pairs.into_iter().map(|(k, _)| k).collect()),
        _ => Err("空值：对象不可迭代（不是列表/文本）".into()),
    }
}
/// dict.update 参数展开：字典本身或键值对可迭代
/// （生成器 (k, v) for ... 求值为元组列表）
fn py_dict_pairs(v: &Value) -> Option<Vec<(Value, Value)>> {
    match v {
        Value::Dict(pairs) => Some(pairs.clone()),
        Value::List(items) | Value::Tuple(items) | Value::Set(items) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    Value::List(kv) | Value::Tuple(kv)
                        if kv.len() == 2 => {
                        out.push((kv[0].clone(), kv[1].clone()));
                    }
                    _ => return None,
                }
            }
            Some(out)
        }
        _ => None,
    }
}
/// 解包赋值：names 与值个数须一致（单名直接赋值）
fn py_unpack_into(names: &[String], v: Value,
                  vars: &mut HashMap<String, Value>) -> Result<(), String> {
    if names.len() == 1 {
        vars.insert(names[0].clone(), v);
        return Ok(());
    }
    let items = py_iter_items(v)?;
    if let Some(star) = names.iter().position(|n| n.trim().starts_with('*')) {
        let tail = names.len() - star - 1;
        if items.len() < star + tail {
            return Err("解包个数不对：值太少".into());
        }
        for (i, n) in names.iter().enumerate() {
            let n = n.trim().trim_start_matches('*');
            if i < star {
                vars.insert(n.to_string(), items[i].clone());
            } else if i == star {
                vars.insert(n.to_string(), Value::List(
                    items[star..items.len() - tail].to_vec()));
            } else {
                vars.insert(n.to_string(),
                            items[items.len() - (names.len() - i)].clone());
            }
        }
        return Ok(());
    }
    if items.len() != names.len() {
        return Err(format!("解包个数不对：{} 个变量、{} 个值",
                           names.len(), items.len()));
    }
    for (n, it) in names.iter().zip(items) {
        vars.insert(n.clone(), it);
    }
    Ok(())
}
/// 切片规格 "a:b:c" 求值（空缺为 None）
fn py_slice_spec(spec: &str, vars: &mut HashMap<String, Value>,
                 out: &mut Vec<String>, modules: &HashMap<String, Block>,
                 depth: usize)
    -> Result<(Option<i64>, Option<i64>, i64), String> {
    let parts: Vec<&str> = spec.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return Err(format!("切片「{spec}」写法不对"));
    }
    let mut nums: Vec<Option<i64>> = Vec::new();
    for part in &parts {
        let part = part.trim();
        if part.is_empty() { nums.push(None); }
        else {
            nums.push(Some(py_expr(part, 0)?
                .eval_expr(vars, out, modules, depth)?
                .as_num().ok_or("空值：切片下标不是数值")? as i64));
        }
    }
    let step = nums.get(2).copied().flatten().unwrap_or(1);
    if step == 0 { return Err("切片步长不能为 0".into()); }
    Ok((nums[0], nums[1], step))
}
/// Python 切片下标序列（负下标/越界钳制/负步长）
fn py_slice_indices(len: usize, start: Option<i64>, stop: Option<i64>,
                    step: i64) -> Vec<usize> {
    let len = len as i64;
    let norm = |v: i64| if v < 0 { (v + len).max(if step > 0 { 0 } else { -1 }) }
                         else { v.min(if step > 0 { len } else { len - 1 }) };
    let mut i = match start {
        Some(v) => norm(v),
        None => if step > 0 { 0 } else { len - 1 },
    };
    let end = match stop {
        Some(v) => norm(v),
        None => if step > 0 { len } else { -1 },
    };
    let mut idx = Vec::new();
    while (step > 0 && i < end) || (step < 0 && i > end) {
        if i >= 0 && i < len { idx.push(i as usize); }
        i += step;
    }
    idx
}
fn py_slice_value(base: Value, start: Option<i64>, stop: Option<i64>,
                  step: i64) -> Result<Value, String> {
    match base {
        Value::List(items) => Ok(Value::List(
            py_slice_indices(items.len(), start, stop, step)
                .into_iter().map(|i| items[i].clone()).collect())),
        Value::Tuple(items) => Ok(Value::Tuple(
            py_slice_indices(items.len(), start, stop, step)
                .into_iter().map(|i| items[i].clone()).collect())),
        Value::Str(t) => {
            let chars: Vec<char> = t.chars().collect();
            Ok(Value::Str(py_slice_indices(chars.len(), start, stop, step)
                .into_iter().map(|i| chars[i]).collect()))
        }
        _ => Err("空值：切片对象不是列表或文本".into()),
    }
}

/// Python format 规格子集：[[fill]align][sign][0][width][,.prec][f/e/g/%/d/s/x/o/b]
fn py_format_value(v: &Value, spec: &str) -> Result<String, String> {
    let spec = spec.trim();
    if spec.is_empty() { return Ok(v.display()); }
    let chars: Vec<char> = spec.chars().collect();
    let mut i = 0usize;
    let (mut fill, mut align) = (' ', None::<char>);
    if chars.len() >= 2 && matches!(chars[1], '<' | '>' | '^' | '=') {
        fill = chars[0]; align = Some(chars[1]); i = 2;
    } else if !chars.is_empty() && matches!(chars[0], '<' | '>' | '^' | '=') {
        align = Some(chars[0]); i = 1;
    }
    let mut sign = "";
    if i < chars.len() && matches!(chars[i], '+' | '-' | ' ') {
        if chars[i] == '+' { sign = "+"; }
        i += 1;
    }
    let mut zero = false;
    if i < chars.len() && chars[i] == '0' { zero = true; i += 1; }
    let mut width = String::new();
    while i < chars.len() && chars[i].is_ascii_digit() {
        width.push(chars[i]); i += 1;
    }
    let width: usize = width.parse().unwrap_or(0);
    if i < chars.len() && chars[i] == ',' { i += 1; }
    let mut prec: Option<usize> = None;
    if i < chars.len() && chars[i] == '.' {
        i += 1;
        let mut p = String::new();
        while i < chars.len() && chars[i].is_ascii_digit() {
            p.push(chars[i]); i += 1;
        }
        prec = p.parse().ok();
    }
    let ty = if i < chars.len() { chars[i] } else { ' ' };
    let num = v.as_num();
    let mut body = match ty {
        'f' | 'F' => format!("{:.*}", prec.unwrap_or(6),
            num.ok_or("格式化对象不是数值")?),
        'e' | 'E' => format!("{:.*e}", prec.unwrap_or(6),
            num.ok_or("格式化对象不是数值")?),
        '%' => format!("{:.*}%", prec.unwrap_or(6),
            num.ok_or("格式化对象不是数值")? * 100.0),
        'd' | 'i' => format!("{}", num.ok_or("格式化对象不是数值")? as i64),
        'x' => format!("{:x}", num.ok_or("格式化对象不是数值")? as i64),
        'X' => format!("{:X}", num.ok_or("格式化对象不是数值")? as i64),
        'o' => format!("{:o}", num.ok_or("格式化对象不是数值")? as i64),
        'b' => format!("{:b}", num.ok_or("格式化对象不是数值")? as i64),
        's' => {
            let t = v.display();
            match prec {
                Some(p) => t.chars().take(p).collect(),
                None => t,
            }
        }
        'g' | 'G' | ' ' => match (num, prec) {
            (Some(n), Some(p)) => {
                let t = format!("{:.*}", p, n);
                t.trim_end_matches('0').trim_end_matches('.').to_string()
            }
            _ => v.display(),
        },
        _ => return Err(format!("format 规格「{spec}」暂不支持")),
    };
    if !sign.is_empty() && !body.starts_with('-') && num.is_some() {
        body = format!("{sign}{body}");
    }
    if body.chars().count() >= width { return Ok(body); }
    let pad = width - body.chars().count();
    let align = align.unwrap_or(if num.is_some() { '>' } else { '<' });
    Ok(match align {
        '<' => format!("{body}{}", fill.to_string().repeat(pad)),
        '^' => format!("{}{body}{}",
            fill.to_string().repeat(pad / 2),
            fill.to_string().repeat(pad - pad / 2)),
        '=' if zero || fill == '0' => {
            if let Some(rest) = body.strip_prefix('-') {
                format!("-{}{rest}", "0".repeat(pad))
            } else { format!("{}{body}", "0".repeat(pad)) }
        }
        _ if zero && num.is_some() => {
            if let Some(rest) = body.strip_prefix('-') {
                format!("-{}{rest}", "0".repeat(pad))
            } else { format!("{}{body}", "0".repeat(pad)) }
        }
        _ => format!("{}{body}", fill.to_string().repeat(pad)),
    })
}
/// 字符串 % 格式化："%s=%d %.2f" % (name, n, x) / % 单值 / %% 转义
fn py_percent_format(fmt: &str, arg: &Value) -> Result<Value, String> {
    let args: Vec<Value> = match arg {
        Value::Tuple(items) => items.clone(),
        other => vec![other.clone()],
    };
    let mut out = String::new();
    let mut ai = 0usize;
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '%' { out.push(chars[i]); i += 1; continue; }
        if i + 1 < chars.len() && chars[i + 1] == '%' {
            out.push('%'); i += 2; continue;
        }
        // 收集 % 后规格直到转换字符
        let mut j = i + 1;
        let mut spec = String::new();
        while j < chars.len()
            && !matches!(chars[j], 'd'|'i'|'s'|'f'|'e'|'g'|'x'|'X'|'o'|'c'|'r') {
            spec.push(chars[j]); j += 1;
        }
        if j >= chars.len() {
            return Err("字符串 % 格式化规格不完整".into());
        }
        let ty = chars[j];
        let v = args.get(ai)
            .ok_or("字符串 % 格式化参数不够")?.clone();
        ai += 1;
        let spec2 = format!("{spec}{}", if ty == 'r' { 's' } else { ty });
        out += &py_format_value(&v, &spec2)?;
        i = j + 1;
    }
    Ok(Value::Str(out))
}

fn py_json_dumps(v: &Value) -> String {
    match v {
        Value::Str(t) => format!("{:?}", t),
        Value::Bool(b) => if *b { "true".into() } else { "false".into() },
        Value::None => "null".into(),
        Value::List(items) | Value::Tuple(items) | Value::Set(items) =>
            format!("[{}]", items.iter().map(py_json_dumps)
                .collect::<Vec<_>>().join(", ")),
        Value::Dict(pairs) => format!("{{{}}}", pairs.iter()
            .map(|(k, x)| format!("{:?}: {}",
                k.display().trim_matches('\''), py_json_dumps(x)))
            .collect::<Vec<_>>().join(", ")),
        other => other.display(),
    }
}
/// str.format 占位：{} {0} {name}，可带 :规格（走 py_format_value）
fn py_str_format(fmt: &str, positional: &[Value],
                 named: &[(String, Value)]) -> Result<String, String> {
    let mut out = String::new();
    let mut auto = 0usize;
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '{' if i + 1 < chars.len() && chars[i + 1] == '{' => {
                out.push('{'); i += 2;
            }
            '}' if i + 1 < chars.len() && chars[i + 1] == '}' => {
                out.push('}'); i += 2;
            }
            '{' => {
                let mut j = i + 1;
                let mut inner = String::new();
                while j < chars.len() && chars[j] != '}' {
                    inner.push(chars[j]); j += 1;
                }
                if j >= chars.len() {
                    return Err("format 花括号不配对".into());
                }
                let (key, spec) = match inner.split_once(':') {
                    Some((k, sp)) => (k.trim(), sp),
                    None => (inner.trim(), ""),
                };
                let key = key.trim_end_matches("!r").trim_end_matches("!s");
                let v = if key.is_empty() {
                    let v = positional.get(auto)
                        .ok_or("format 参数不够")?.clone();
                    auto += 1; v
                } else if let Ok(idx) = key.parse::<usize>() {
                    positional.get(idx)
                        .ok_or("format 下标越界")?.clone()
                } else {
                    named.iter().find(|(n, _)| n == key)
                        .map(|(_, v)| v.clone())
                        .ok_or_else(|| format!("format 缺少参数 {key}"))?
                };
                out += &py_format_value(&v, spec)?;
                i = j + 1;
            }
            c => { out.push(c); i += 1; }
        }
    }
    Ok(out)
}

// 试运行虚拟文件系统：open/with/read/write 在应用内内存文件上真执行，
// 不写用户真实磁盘；生成代码仍是标准 Python 文件操作。
thread_local! {
    static VIRTUAL_FILES: std::cell::RefCell<
        std::collections::HashMap<String, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}
fn py_file_path(v: &Value) -> Option<String> {
    if let Value::Dict(pairs) = v {
        pairs.iter().find(|(k, _)| *k == Value::Str("__file__".into()))
            .and_then(|(_, x)| if let Value::Str(t) = x {
                Some(t.clone())
            } else { None })
    } else { None }
}
fn py_open_virtual(path: &str, mode: &str) -> Result<Value, String> {
    VIRTUAL_FILES.with(|fs| {
        let mut fs = fs.borrow_mut();
        if mode.contains('w') {
            fs.insert(path.to_string(), String::new());
        } else if mode.contains('a') {
            fs.entry(path.to_string()).or_default();
        } else if !fs.contains_key(path) {
            return Err(format!("文件不存在：{path}（试运行虚拟文件）"));
        }
        Ok(Value::Dict(vec![
            (Value::Str("__file__".into()), Value::Str(path.to_string())),
            (Value::Str("__mode__".into()), Value::Str(mode.to_string())),
        ]))
    })
}
fn py_file_content(path: &str) -> String {
    VIRTUAL_FILES.with(|fs| fs.borrow().get(path).cloned()
        .unwrap_or_default())
}
/// 常见方法试运行：列表/文本/字典方法

/// 修改型容器方法（append/extend/insert/remove/pop/clear/sort/reverse/
/// add/discard/update/setdefault）：直接改原容器，返回值同 Python
fn py_container_method(name: &str, container: &mut Value,
                       args: Vec<Value>) -> Result<Value, String> {
    let need = |n: usize| -> Result<(), String> {
        if args.len() == n { Ok(()) } else {
            Err(format!(".{name}() 需要 {n} 个参数，实际 {} 个",
                        args.len()))
        }
    };
    match (name, &mut *container) {
        ("append", Value::List(items)) => {
            need(1)?; items.push(args[0].clone()); Ok(Value::None)
        }
        ("extend", Value::List(items)) => {
            need(1)?;
            items.extend(py_iter_items(args[0].clone())?);
            Ok(Value::None)
        }
        ("insert", Value::List(items)) => {
            need(2)?;
            let idx = args[0].as_num()
                .ok_or_else(|| "insert 下标不是数值".to_string())? as i64;
            let i = if idx < 0 {
                (idx + items.len() as i64).max(0) as usize
            } else { (idx as usize).min(items.len()) };
            items.insert(i, args[1].clone());
            Ok(Value::None)
        }
        ("remove", Value::List(items)) => {
            need(1)?;
            match items.iter().position(|x| *x == args[0]) {
                Some(i) => { items.remove(i); Ok(Value::None) }
                None => Err("列表里没有这个元素，无法 remove".into()),
            }
        }
        ("pop", Value::List(items)) => {
            if args.len() > 1 {
                return Err(".pop() 最多 1 个参数".into());
            }
            let idx = args.first().and_then(|a| a.as_num())
                .map(|n| n as i64).unwrap_or(-1);
            let i = if idx < 0 { idx + items.len() as i64 } else { idx };
            if i < 0 || i as usize >= items.len() {
                Err("pop 下标越界（列表为空或下标不存在）".into())
            } else {
                Ok(items.remove(i as usize))
            }
        }
        ("clear", Value::List(items)) => {
            need(0)?; items.clear(); Ok(Value::None)
        }
        ("clear", Value::Dict(pairs)) => {
            need(0)?; pairs.clear(); Ok(Value::None)
        }
        ("clear", Value::Set(items)) => {
            need(0)?; items.clear(); Ok(Value::None)
        }
        ("sort", Value::List(items)) => {
            items.sort_by(|a, b| match (a.as_num(), b.as_num()) {
                (Some(x), Some(y)) => x.partial_cmp(&y)
                    .unwrap_or(std::cmp::Ordering::Equal),
                _ => a.display().cmp(&b.display()),
            });
            if matches!(args.first(), Some(Value::Bool(true))) {
                items.reverse();
            }
            Ok(Value::None)
        }
        ("reverse", Value::List(items)) => {
            need(0)?; items.reverse(); Ok(Value::None)
        }
        ("add", Value::Set(items)) => {
            need(1)?;
            if !items.contains(&args[0]) { items.push(args[0].clone()); }
            Ok(Value::None)
        }
        ("discard", Value::Set(items)) => {
            need(1)?;
            items.retain(|x| *x != args[0]);
            Ok(Value::None)
        }
        ("remove", Value::Set(items)) => {
            need(1)?;
            if items.contains(&args[0]) {
                items.retain(|x| *x != args[0]);
                Ok(Value::None)
            } else {
                Err("集合里没有这个元素，无法 remove".into())
            }
        }
        ("pop", Value::Set(items)) => {
            need(0)?;
            items.pop().ok_or_else(|| "pop 空集合".to_string())
        }
        ("update", Value::Dict(pairs)) => {
            need(1)?;
            match py_dict_pairs(&args[0]) {
                Some(more) => {
                    for (k, v) in more {
                        if let Some(slot) = pairs.iter_mut()
                            .find(|(ek, _)| *ek == k) {
                            slot.1 = v;
                        } else {
                            pairs.push((k, v));
                        }
                    }
                    Ok(Value::None)
                }
                None => Err("update 需要字典或键值对可迭代".into()),
            }
        }
        ("update", Value::Set(items)) => {
            need(1)?;
            for x in py_iter_items(args[0].clone())? {
                if !items.contains(&x) { items.push(x); }
            }
            Ok(Value::None)
        }
        ("setdefault", Value::Dict(pairs)) => {
            if args.is_empty() || args.len() > 2 {
                return Err(".setdefault() 需要 1~2 个参数".into());
            }
            if let Some((_, v)) = pairs.iter()
                .find(|(k, _)| *k == args[0]) {
                Ok(v.clone())
            } else {
                let v = args.get(1).cloned().unwrap_or(Value::None);
                pairs.push((args[0].clone(), v.clone()));
                Ok(v)
            }
        }
        _ => Err(format!("该值没有方法 .{name}() 或类型不匹配")),
    }
}

fn py_method_eval(name: &str, base: Value, args: Vec<Value>)
    -> Result<Value, String> {
    let arg = args.first().cloned();
    match (name.trim(), &base) {
        ("round2", _) => {
            let n = base.as_num().ok_or("空值：round 操作数不是数值")?;
            let d = arg.and_then(|a| a.as_num()).unwrap_or(0.0) as i32;
            let f = 10f64.powi(d);
            Ok(Value::Num((n * f).round() / f))
        }
        ("index", Value::List(items)) => {
            let a = arg.ok_or("index 需要参数")?;
            items.iter().position(|v| *v == a)
                .map(|i| Value::Num(i as f64))
                .ok_or_else(|| "列表里没有这个元素".to_string())
        }
        ("count", Value::List(items)) => {
            let a = arg.ok_or("count 需要参数")?;
            Ok(Value::Num(items.iter().filter(|v| **v == a).count() as f64))
        }
        ("count", Value::Str(t)) => {
            let a = arg.ok_or("count 需要参数")?.display();
            Ok(Value::Num(t.matches(&a).count() as f64))
        }
        ("get", Value::Dict(pairs)) => {
            let k = arg.ok_or("get 需要键")?;
            Ok(pairs.iter().find(|(ek, _)| *ek == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| args.get(1).cloned().unwrap_or(Value::None)))
        }
        ("keys", Value::Dict(pairs)) => Ok(Value::List(
            pairs.iter().map(|(k, _)| k.clone()).collect())),
        ("values", Value::Dict(pairs)) => Ok(Value::List(
            pairs.iter().map(|(_, v)| v.clone()).collect())),
        ("items", Value::Dict(pairs)) => Ok(Value::List(
            pairs.iter().map(|(k, v)|
                Value::List(vec![k.clone(), v.clone()])).collect())),
        ("upper", Value::Str(t)) => Ok(Value::Str(t.to_uppercase())),
        ("lower", Value::Str(t)) => Ok(Value::Str(t.to_lowercase())),
        ("title", Value::Str(t)) => Ok(Value::Str(t.split_whitespace()
            .map(|w| {
                let mut cs = w.chars();
                match cs.next() {
                    Some(c) => c.to_uppercase().collect::<String>()
                        + &cs.as_str().to_lowercase(),
                    None => String::new(),
                }
            }).collect::<Vec<_>>().join(" "))),
        ("capitalize", Value::Str(t)) => {
            let mut cs = t.chars();
            Ok(Value::Str(match cs.next() {
                Some(c) => c.to_uppercase().collect::<String>()
                    + &cs.as_str().to_lowercase(),
                None => String::new(),
            }))
        }
        ("strip" | "lstrip" | "rstrip", Value::Str(t)) => Ok(Value::Str(
            match name.trim() {
                "lstrip" => t.trim_start().to_string(),
                "rstrip" => t.trim_end().to_string(),
                _ => t.trim().to_string(),
            })),
        ("isdigit", Value::Str(t)) => Ok(Value::Bool(
            !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))),
        ("isalpha", Value::Str(t)) => Ok(Value::Bool(
            !t.is_empty() && t.chars().all(|c| c.is_alphabetic()))),
        ("isalnum", Value::Str(t)) => Ok(Value::Bool(
            !t.is_empty() && t.chars().all(|c| c.is_alphanumeric()))),
        ("find", Value::Str(t)) => {
            let a = arg.ok_or("find 需要参数")?.display();
            Ok(Value::Num(t.find(&a).map(|i| i as f64).unwrap_or(-1.0)))
        }
        ("split", Value::Str(t)) => {
            let parts: Vec<Value> = match &arg {
                Some(Value::Str(sep)) if !sep.is_empty() => t.split(sep.as_str())
                    .map(|x| Value::Str(x.to_string())).collect(),
                _ => t.split_whitespace()
                    .map(|x| Value::Str(x.to_string())).collect(),
            };
            Ok(Value::List(parts))
        }
        ("join", Value::Str(sep)) => {
            let items = py_iter_items(arg.ok_or("join 需要列表参数")?)?;
            Ok(Value::Str(items.iter().map(|v| v.display())
                .collect::<Vec<_>>().join(sep)))
        }
        ("startswith", Value::Str(t)) => Ok(Value::Bool(
            arg.map(|a| t.starts_with(&a.display())).unwrap_or(false))),
        ("endswith", Value::Str(t)) => Ok(Value::Bool(
            arg.map(|a| t.ends_with(&a.display())).unwrap_or(false))),
        ("replace", Value::Str(t)) => {
            if args.len() != 2 {
                return Err("replace 需要 2 个参数".into());
            }
            Ok(Value::Str(t.replace(&args[0].display(), &args[1].display())))
        }
        ("format", Value::Str(t)) => {
            let mut out = t.clone();
            for (i, a) in args.iter().enumerate() {
                out = out.replacen(&format!("{{{i}}}"), &a.display(), 1);
            }
            for a in &args {
                out = out.replacen("{}", &a.display(), 1);
            }
            Ok(Value::Str(out))
        }
        // 集合方法（集合以 Value::Set 表示）
        ("union", Value::Set(items)) => {
            let mut v = items.clone();
            for x in py_iter_items(arg.ok_or("union 需要参数")?)? {
                if !v.contains(&x) { v.push(x); }
            }
            Ok(Value::Set(v))
        }
        ("intersection", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("intersection 需要参数")?)?;
            Ok(Value::Set(items.iter()
                .filter(|x| other.contains(x)).cloned().collect()))
        }
        ("difference", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("difference 需要参数")?)?;
            Ok(Value::Set(items.iter()
                .filter(|x| !other.contains(x)).cloned().collect()))
        }
        ("symmetric_difference", Value::Set(items)) => {
            let other = py_iter_items(
                arg.ok_or("symmetric_difference 需要参数")?)?;
            let mut v: Vec<Value> = items.iter()
                .filter(|x| !other.contains(x)).cloned().collect();
            v.extend(other.iter().filter(|x| !items.contains(x)).cloned());
            Ok(Value::Set(v))
        }
        ("issubset", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("issubset 需要参数")?)?;
            Ok(Value::Bool(items.iter().all(|x| other.contains(x))))
        }
        ("issuperset", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("issuperset 需要参数")?)?;
            Ok(Value::Bool(other.iter().all(|x| items.contains(x))))
        }
        ("isdisjoint", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("isdisjoint 需要参数")?)?;
            Ok(Value::Bool(!items.iter().any(|x| other.contains(x))))
        }
        ("copy", _) => Ok(base.clone()),
        ("setdefault", Value::Dict(pairs)) => {
            let k = arg.ok_or("setdefault 需要键")?;
            Ok(pairs.iter().find(|(ek, _)| *ek == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| args.get(1).cloned()
                    .unwrap_or(Value::None)))
        }
        // 字符串补充方法
        ("removeprefix", Value::Str(t)) => {
            let a = arg.ok_or("removeprefix 需要参数")?.display();
            Ok(Value::Str(t.strip_prefix(&a).unwrap_or(t).to_string()))
        }
        ("removesuffix", Value::Str(t)) => {
            let a = arg.ok_or("removesuffix 需要参数")?.display();
            Ok(Value::Str(t.strip_suffix(&a).unwrap_or(t).to_string()))
        }
        ("zfill", Value::Str(t)) => {
            let w = arg.and_then(|a| a.as_num()).unwrap_or(0.0) as usize;
            if t.chars().count() >= w { Ok(Value::Str(t.clone())) }
            else if let Some(rest) = t.strip_prefix('-') {
                Ok(Value::Str(format!("-{}{rest}",
                    "0".repeat(w - t.chars().count()))))
            } else {
                Ok(Value::Str(format!("{}{t}",
                    "0".repeat(w - t.chars().count()))))
            }
        }
        ("center" | "ljust" | "rjust", Value::Str(t)) => {
            let w = arg.and_then(|a| a.as_num()).unwrap_or(0.0) as usize;
            let fill = args.get(1).map(|a| a.display())
                .and_then(|f| f.chars().next()).unwrap_or(' ');
            py_format_value(&Value::Str(t.clone()),
                &format!("{fill}{}{w}", match name.trim() {
                    "center" => '^', "ljust" => '<', _ => '>',
                })).map(Value::Str)
        }
        ("isupper", Value::Str(t)) =>
            Ok(Value::Bool(t.chars().any(|c| c.is_alphabetic())
                && t == &t.to_uppercase())),
        ("islower", Value::Str(t)) =>
            Ok(Value::Bool(t.chars().any(|c| c.is_alphabetic())
                && t == &t.to_lowercase())),
        ("isspace", Value::Str(t)) =>
            Ok(Value::Bool(!t.is_empty()
                && t.chars().all(|c| c.is_whitespace()))),
        ("swapcase", Value::Str(t)) => Ok(Value::Str(t.chars().map(|c|
            if c.is_uppercase() { c.to_lowercase().collect::<String>() }
            else { c.to_uppercase().collect::<String>() })
            .collect())),
        ("splitlines", Value::Str(t)) => Ok(Value::List(
            t.lines().map(|x| Value::Str(x.to_string())).collect())),
        ("partition" | "rpartition", Value::Str(t)) => {
            let sep = arg.ok_or("partition 需要参数")?.display();
            let found = if name.trim() == "partition" {
                t.find(&sep)
            } else { t.rfind(&sep) };
            Ok(Value::Tuple(match found {
                Some(i) => vec![
                    Value::Str(t[..i].to_string()),
                    Value::Str(sep.clone()),
                    Value::Str(t[i + sep.len()..].to_string())],
                None => vec![Value::Str(t.clone()),
                             Value::Str(String::new()),
                             Value::Str(String::new())],
            }))
        }
        ("read" | "readlines" | "readline", Value::Dict(_))
            if py_file_path(&base).is_some() => {
            let content = py_file_content(&py_file_path(&base).unwrap());
            Ok(match name.trim() {
                "read" => Value::Str(content),
                "readlines" => Value::List(content.lines()
                    .map(|l| Value::Str(format!("{l}\n"))).collect()),
                _ => Value::Str(content.lines().next()
                    .map(|l| format!("{l}\n")).unwrap_or_default()),
            })
        }
        ("pop", Value::List(_)) =>
            Err("pop() 会改列表，请单独写一行语句".into()),
        _ => Err(format!("方法 .{}() 暂不支持试运行", name.trim())),
    }
}
/// 解析参数文本为值：数字/布尔/带引号字符串/变量；空或未赋值报错
fn parse_value_text(s: &str, vars: &HashMap<String, Value>) -> Result<Value, String> {
    let t = s.trim();
    if t.is_empty() { return Err("空值：未填写".into()); }
    if let Ok(v) = t.parse::<f64>() { return Ok(Value::Num(v)); }
    match t {
        "None" => return Ok(Value::None),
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
    // 生成器表达式顶层 for 之后的逗号是循环变量分隔，不是参数分隔：
    // update((k, v) for k, v in d.items()) 整体是一个参数
    let mut in_generator = false;
    let chars: Vec<char> = s.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let c = *c;
        match quote {
            Some(q) => {
                cur.push(c);
                if c == q { quote = None; }
            }
            None => match c {
                '"' | '\'' => { quote = Some(c); cur.push(c); }
                '(' | '[' | '{' => { depth += 1; cur.push(c); }
                ')' | ']' | '}' => { depth -= 1; cur.push(c); }
                ',' if depth == 0 && !in_generator => {
                    parts.push(cur.trim().to_string());
                    cur = String::new();
                }
                _ => {
                    if depth == 0 && c == 'f'
                        && chars[i..].starts_with(&['f', 'o', 'r', ' '])
                        && (i == 0 || !chars[i - 1].is_alphanumeric()
                            && chars[i - 1] != '_') {
                        in_generator = true;
                    }
                    cur.push(c);
                }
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

// ---------- 类/对象/路径容器（class 支持） ----------
// 路径段：self.items、a[0].tags、obj.child.name 这类容器定位，
// append/方法/属性赋值都按路径真修改 vars 里的原容器，不改克隆副本
#[derive(Clone, Debug)]
enum PathSeg { Attr(String), Index(Value) }

/// 解析容器路径文本为 (根变量名, 段列表)，下标表达式先求值
fn py_path_segments(base: &str, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>,
                    modules: &HashMap<String, Block>, depth: usize)
    -> Result<(String, Vec<PathSeg>), String> {
    let t = base.trim();
    let mut i = 0usize;
    let bytes = t.as_bytes();
    while i < t.len() && (bytes[i].is_ascii_alphanumeric()
        || bytes[i] == b'_' || bytes[i] >= 0x80) {
        i += t[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    let root = t[..i].trim().to_string();
    if !py_is_ident(&root) {
        return Err(format!("容器「{base}」不是可修改的变量路径"));
    }
    let mut segs = Vec::new();
    while i < t.len() {
        match bytes[i] {
            b'.' => {
                i += 1;
                let start = i;
                while i < t.len() && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_' || bytes[i] >= 0x80) {
                    i += t[i..].chars().next()
                        .map(|c| c.len_utf8()).unwrap_or(1);
                }
                let attr = t[start..i].trim().to_string();
                if !py_is_ident(&attr) {
                    return Err(format!("属性名「{attr}」不合法"));
                }
                segs.push(PathSeg::Attr(attr));
            }
            b'[' => {
                // 找配对 ]（引号/嵌套括号内不算）
                let mut d = 0i32;
                let mut quote: Option<char> = None;
                let mut end = None;
                for (j, c) in t[i..].char_indices() {
                    match quote {
                        Some(q) => if c == q { quote = None; },
                        None => match c {
                            '"' | '\'' => quote = Some(c),
                            '[' | '(' | '{' => d += 1,
                            ']' | ')' | '}' => {
                                d -= 1;
                                if d == 0 { end = Some(i + j); break; }
                            }
                            _ => {}
                        },
                    }
                }
                let end = end.ok_or_else(||
                    format!("容器「{base}」下标括号不完整"))?;
                let inside = t[i + 1..end].trim();
                if inside.contains(':') {
                    return Err("切片容器不能直接 append/赋值".into());
                }
                let key = py_expr(inside, 0)?
                    .eval_expr(vars, out, modules, depth)?;
                segs.push(PathSeg::Index(key));
                i = end + 1;
            }
            b' ' | b'\t' => i += 1,
            _ => return Err(format!("容器「{base}」不是可修改的变量路径")),
        }
    }
    Ok((root, segs))
}

/// 按路径取可变容器引用（对象属性/列表下标/字典键逐层走）
fn py_container_mut<'a>(vars: &'a mut HashMap<String, Value>,
                        root: &str, segs: &[PathSeg])
    -> Result<&'a mut Value, String> {
    let mut cur = vars.get_mut(root)
        .ok_or_else(|| format!("空值：变量 {root} 未赋值"))?;
    for seg in segs {
        cur = match seg {
            PathSeg::Attr(attr) => match &mut *cur {
                Value::Object(_, fields) => fields.iter_mut()
                    .find(|(k, _)| k == attr).map(|(_, v)| v)
                    .ok_or_else(|| format!("属性 {attr} 不存在"))?,
                _ => return Err(format!("该值没有属性 {attr}")),
            },
            PathSeg::Index(key) => match &mut *cur {
                Value::List(items) => {
                    let idx = key.as_num()
                        .ok_or_else(|| "下标不是数值".to_string())? as i64;
                    let i = if idx < 0 { idx + items.len() as i64 }
                            else { idx };
                    if i < 0 || i as usize >= items.len() {
                        return Err(format!("下标越界：下标 {idx} 不存在"));
                    }
                    &mut items[i as usize]
                }
                Value::Dict(pairs) => pairs.iter_mut()
                    .find(|(k, _)| k == key).map(|(_, v)| v)
                    .ok_or_else(|| format!("键不存在：{}",
                                            key.display()))?,
                _ => return Err("该值不能用下标取项".into()),
            },
        };
    }
    Ok(cur)
}

/// 按路径文本写回值（方法调用后 self 写回、属性赋值、setattr 共用）
fn py_assign_path(base: &str, value: Value,
                  vars: &mut HashMap<String, Value>,
                  out: &mut Vec<String>,
                  modules: &HashMap<String, Block>, depth: usize)
    -> Result<(), String> {
    let (root, segs) = py_path_segments(base, vars, out, modules, depth)?;
    if segs.is_empty() {
        vars.insert(root, value);
        return Ok(());
    }
    let (last, parents) = segs.split_last().unwrap();
    let parent = py_container_mut(vars, &root, parents)?;
    match last {
        PathSeg::Attr(attr) => parent.set_field(attr, value),
        PathSeg::Index(key) => match &mut *parent {
            Value::List(items) => {
                let idx = key.as_num()
                    .ok_or_else(|| "下标不是数值".to_string())? as i64;
                let i = if idx < 0 { idx + items.len() as i64 }
                        else { idx };
                if i < 0 || i as usize >= items.len() {
                    Err(format!("下标越界：下标 {idx} 不存在"))
                } else {
                    items[i as usize] = value;
                    Ok(())
                }
            }
            Value::Dict(pairs) => {
                if let Some(slot) = pairs.iter_mut()
                    .find(|(k, _)| k == key) {
                    slot.1 = value;
                } else {
                    pairs.push((key.clone(), value));
                }
                Ok(())
            }
            _ => Err("该值不能用下标赋值".into()),
        },
    }
}

/// 类的基类名列表（class_def 的 value 存基类文本）
fn class_bases(class: &str, modules: &HashMap<String, Block>)
    -> Vec<String> {
    modules.get(&format!("class:{class}"))
        .map(|def| split_args(&def.value).into_iter()
            .map(|b| b.trim().split('.').last().unwrap_or("")
                .trim().to_string())
            .filter(|b| py_is_ident(b) && b != "object")
            .collect())
        .unwrap_or_default()
}

/// 查方法定义（含继承链），返回 (定义所在类, 方法块)
fn find_method(class: &str, method: &str,
               modules: &HashMap<String, Block>, depth: usize)
    -> Option<(String, Block)> {
    if depth > 20 { return None; }
    if let Some(def) = modules.get(&format!("{class}.{method}")) {
        return Some((class.to_string(), def.clone()));
    }
    for base in class_bases(class, modules) {
        if let Some(found) = find_method(&base, method, modules, depth + 1) {
            return Some(found);
        }
    }
    None
}

/// 类属性值：运行期改过的优先，其次类体赋值（含继承）
fn class_attr_value(class: &str, attr: &str,
                    vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>,
                    modules: &HashMap<String, Block>, depth: usize)
    -> Option<Value> {
    if let Some(v) = vars.get(&format!("__classattr_{class}_{attr}")) {
        return Some(v.clone());
    }
    if let Some(def) = modules.get(&format!("class:{class}")).cloned() {
        let mut cur = def.body.as_deref();
        while let Some(b) = cur {
            if b.kind == "var_set" && b.var() == attr {
                return b.eval_param(vars, out, modules, depth).ok();
            }
            cur = b.next.as_deref();
        }
    }
    for base in class_bases(class, modules) {
        if let Some(v) = class_attr_value(&base, attr, vars, out,
                                          modules, depth + 1) {
            return Some(v);
        }
    }
    None
}

/// 是否为某类或其子类实例（isinstance 用）
fn is_instance_of(class: &str, target: &str,
                  modules: &HashMap<String, Block>, depth: usize) -> bool {
    if class == target || target == "object" { return true; }
    if depth > 20 { return false; }
    class_bases(class, modules).iter()
        .any(|b| is_instance_of(b, target, modules, depth + 1))
}

/// 调用方法：绑定 self、执行、返回 (返回值, 修改后的 self)
fn call_method(obj: Value, class: &str, method: &str,
               args: Vec<(Option<String>, Value)>,
               vars: &mut HashMap<String, Value>,
               out: &mut Vec<String>,
               modules: &HashMap<String, Block>, depth: usize)
    -> Result<(Value, Value), String> {
    let (owner, def) = find_method(class, method, modules, 0)
        .ok_or_else(|| format!("类 {class} 没有方法 {method}"))?;
    let first_param = split_args(&def.value).first()
        .map(|p| p.split('=').next().unwrap_or(p)
            .split(':').next().unwrap_or(p).trim().to_string())
        .unwrap_or_default();
    // 首参 self/cls 才绑实例；无 self 的按静态方法调用
    let (full_args, self_name) =
        if matches!(first_param.as_str(), "self" | "cls") {
            let mut a = vec![(None, obj.clone())];
            a.extend(args);
            (a, Some(first_param))
        } else {
            (args, None)
        };
    // super() 上下文：当前类与 self 变量名
    let saved_class = vars.insert("__current_class".into(),
                                  Value::Str(owner.clone()));
    let saved_self = self_name.as_ref().map(|n|
        vars.insert("__current_self".into(), Value::Str(n.clone())));
    let result = call_module_inner(
        &format!("{owner}.{method}"), full_args, vars, out, modules,
        depth, self_name.as_deref());
    match saved_class {
        Some(v) => { vars.insert("__current_class".into(), v); }
        None => { vars.remove("__current_class"); }
    }
    if self_name.is_some() {
        match saved_self.flatten() {
            Some(v) => { vars.insert("__current_self".into(), v); }
            None => { vars.remove("__current_self"); }
        }
    }
    let (ret, new_self) = result?;
    Ok((ret, new_self.unwrap_or(obj)))
}

/// 实例化类：类属性作初始字段、跑 __init__（含继承），返回对象
fn instantiate_class(class: &str, args: Vec<(Option<String>, Value)>,
                     vars: &mut HashMap<String, Value>,
                     out: &mut Vec<String>,
                     modules: &HashMap<String, Block>, depth: usize)
    -> Result<Value, String> {
    if depth >= 50 {
        return Err(format!("类 {class} 实例化递归过深，已停止"));
    }
    if !modules.contains_key(&format!("class:{class}")) {
        return Err(format!("类 {class} 未定义"));
    }
    // 初始字段：基类类属性在前、本类在后（同名覆盖）
    let mut fields: Vec<(String, Value)> = Vec::new();
    let collect_attrs = |cls: &str,
                             vars: &mut HashMap<String, Value>,
                             out: &mut Vec<String>,
                             fields: &mut Vec<(String, Value)>| {
        if let Some(d) = modules.get(&format!("class:{cls}")).cloned() {
            let mut cur = d.body.as_deref();
            while let Some(b) = cur {
                if b.kind == "var_set" {
                    if let Ok(v) = b.eval_param(vars, out, modules, depth) {
                        if let Some(slot) = fields.iter_mut()
                            .find(|(k, _)| k == b.var()) {
                            slot.1 = v;
                        } else {
                            fields.push((b.var().to_string(), v));
                        }
                    }
                }
                cur = b.next.as_deref();
            }
        }
    };
    for base in class_bases(class, modules) {
        collect_attrs(&base, vars, out, &mut fields);
    }
    collect_attrs(class, vars, out, &mut fields);
    let obj = Value::Object(class.to_string(), fields);
    if find_method(class, "__init__", modules, 0).is_some() {
        let (_, new_obj) = call_method(obj, class, "__init__", args,
                                       vars, out, modules, depth)?;
        Ok(new_obj)
    } else if args.is_empty() {
        Ok(obj)
    } else {
        Err(format!("类 {class} 没有 __init__，不能传入 {} 个参数",
                    args.len()))
    }
}

fn call_module(name: &str, args: Vec<(Option<String>, Value)>, vars: &mut HashMap<String, Value>,
               out: &mut Vec<String>, modules: &HashMap<String, Block>,
               depth: usize) -> Result<Value, String> {
    // 类名调用即实例化；异常类名调用造异常对象；其余走模块/函数
    if modules.contains_key(&format!("class:{name}")) {
        return instantiate_class(name, args, vars, out, modules, depth);
    }
    if is_exception_name(name) && !modules.contains_key(name) {
        let msg = args.first().map(|(_, v)| v.display())
            .unwrap_or_default();
        return Ok(Value::Object(name.to_string(), vec![
            ("__message".into(), Value::Str(msg)),
            ("args".into(), Value::Tuple(
                args.into_iter().map(|(_, v)| v).collect())),
        ]));
    }
    if name == "object" && args.is_empty() {
        return Ok(Value::Object("object".into(), Vec::new()));
    }
    call_module_inner(name, args, vars, out, modules, depth, None)
        .map(|(v, _)| v)
}

/// 内置异常类名（ValueError("x") 等可直接造异常对象）
fn is_exception_name(name: &str) -> bool {
    matches!(name, "Exception" | "ValueError" | "TypeError" | "KeyError"
        | "IndexError" | "ZeroDivisionError" | "NameError"
        | "AttributeError" | "RuntimeError" | "StopIteration"
        | "FileNotFoundError" | "IOError" | "OSError" | "ImportError"
        | "AssertionError" | "NotImplementedError" | "OverflowError"
        | "RecursionError" | "ArithmeticError" | "LookupError")
}

fn call_module_inner(name: &str, args: Vec<(Option<String>, Value)>,
                     vars: &mut HashMap<String, Value>,
                     out: &mut Vec<String>,
                     modules: &HashMap<String, Block>, depth: usize,
                     self_param: Option<&str>)
    -> Result<(Value, Option<Value>), String> {
    if depth >= 50 {
        return Err(format!("模块 {name} 递归调用过深，已停止"));
    }
    let def = modules.get(name)
        .ok_or_else(|| format!("模块 {name} 未定义"))?.clone();
    let raw_params: Vec<String> = split_args(&def.value);
    let mut params: Vec<String> = Vec::new();
    let mut defaults: Vec<Option<String>> = Vec::new();
    for p in &raw_params {
        let (name_part, default) = match p.split_once('=') {
            Some((n, d)) => (n, Some(d.trim().to_string())),
            None => (p.as_str(), None),
        };
        params.push(name_part.split(':').next().unwrap_or(name_part)
            .trim().to_string());
        defaults.push(default);
    }
    // 组装位置参数 + 关键字参数
    let mut positional: Vec<Value> = Vec::new();
    let mut kwargs: Vec<(String, Value)> = Vec::new();
    for (k, v) in args {
        match k {
            Some(k) => kwargs.push((k, v)),
            None => positional.push(v),
        }
    }
    if positional.len() > params.len() {
        return Err(format!("模块 {name} 需要 {} 个参数，实际传入 {} 个",
                           params.len(), positional.len()));
    }
    let mut args = positional;
    for (k, v) in kwargs {
        match params.iter().position(|p| p == &k) {
            Some(pos) if pos >= args.len() => {
                while args.len() < pos {
                    match &defaults[args.len()] {
                        Some(d) => {
                            let dv = py_expr(d, 0).and_then(|b|
                                b.eval_expr(vars, out, modules, depth))?;
                            args.push(dv);
                        }
                        None => return Err(format!(
                            "模块 {name} 参数 {} 未传值", params[args.len()])),
                    }
                }
                args.push(v);
            }
            Some(_) => return Err(format!(
                "模块 {name} 参数 {k} 重复传值")),
            None => return Err(format!(
                "模块 {name} 没有参数 {k}")),
        }
    }
    while args.len() < params.len() {
        match &defaults[args.len()] {
            Some(d) => {
                let v = py_expr(d, 0)
                    .and_then(|b| b.eval_expr(vars, out, modules, depth))?;
                args.push(v);
            }
            None => return Err(format!(
                "模块 {name} 需要 {} 个参数，实际传入 {} 个",
                params.len(), args.len())),
        }
    }
    {
        let mut seen = std::collections::HashSet::new();
        if params.iter().any(|p| !seen.insert(p.clone())) {
            return Err(format!("模块 {name} 参数名重复"));
        }
    }
    let mut saved: Vec<(String, Option<Value>)> = Vec::new();
    let mut saved_alias: Vec<(String, Option<Value>)> = Vec::new();
    for (param, arg) in params.iter().zip(args) {
        saved.push((param.clone(), vars.get(param).cloned()));
        // 参数身份独立：清掉同名变量旧别名，恢复时还原
        let alias_key = format!("__alias_{param}");
        saved_alias.push((alias_key.clone(),
                          vars.remove(&alias_key)));
        vars.insert(param.clone(), arg);
    }
    let flow = def.body.as_ref()
        .map(|b| b.run(vars, out, modules, depth + 1, 0, 1))
        .unwrap_or(Flow::Normal);
    // 方法调用：恢复参数前取回修改后的 self（self.x 赋值/append 结果）
    let new_self = self_param.and_then(|n| vars.get(n).cloned());
    for (param, old) in saved.into_iter().rev() {
        match old {
            Some(v) => { vars.insert(param, v); }
            None => { vars.remove(&param); }
        }
    }
    for (alias_key, old) in saved_alias.into_iter().rev() {
        match old {
            Some(v) => { vars.insert(alias_key, v); }
            None => { vars.remove(&alias_key); }
        }
    }
    match flow {
        Flow::Return(v) => Ok((v, new_self)),
        Flow::Error => Err(format!("模块 {name} 执行已停止")),
        // 无 return 返回 None（与 Python 一致）
        _ => Ok((Value::None, new_self)),
    }
}

/// 拆比较表达式为 (左, 运算符, 右)，无运算符时默认 <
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
    if block.kind == "class_def" {
        map.insert(format!("class:{}", block.var()), block.clone());
    }
    if block.kind == "method_def" {
        // left_text 存所属类名，键为 类.方法
        let key = if block.left_text.trim().is_empty() {
            block.var().to_string()
        } else {
            format!("{}.{}", block.left_text.trim(), block.var())
        };
        map.insert(key, block.clone());
    }
    if let Some(body) = &block.body { collect_modules(body, map); }
    if let Some(body2) = &block.body2 { collect_modules(body2, map); }
    if let Some(next) = &block.next { collect_modules(next, map); }
}

struct Section { title: String, blocks: Vec<Block> }
struct Category { name: String, colour: [u8; 3], sections: Vec<Section> }

/// 分类按钮自适应宽度：贴合文字+信号灯，左右不留大片空白。
/// 中文按 16px/字、ASCII 按 9px/字估宽；信号灯区 24 + 右内边距 14。
fn cat_button_width(name: &str) -> f32 {
    let text_w: f32 = name.chars().map(|c| if c.is_ascii() { 9.0 } else { 16.0 }).sum();
    (24.0 + text_w + 14.0).clamp(68.0, 104.0)
}

/// 分类栏宽度 = 最宽分类按钮 + 左右边距，整体随内容收窄/放宽。
fn cat_panel_width(names: &[String]) -> f32 {
    let btn = names.iter().map(|n| cat_button_width(n)).fold(68.0_f32, f32::max);
    btn + 16.0
}

fn categories() -> Vec<Category> { categories_lang(false) }
/// 分类/分节/积木标签按界面语言生成；kind 与 value 内部值不变
/// （逻辑与/真/绝对值等 value 仍存中文，代码生成与试运行逻辑不变）
fn categories_lang(en: bool) -> Vec<Category> {
    let t = |zh: &'static str, en_text: &'static str| -> &'static str {
        if en { en_text } else { zh }
    };
    let m = [10,132,255]; let s = [100,210,255]; let l = [255,159,10];
    let r = [94,92,230]; let g = [48,209,88]; let d = [175,82,222];
    vec![
        // 硬件：不同开发板通用基础（引脚/串口/I2C/SPI/延时/中断/定时器）；
        // 板级专属功能以后靠外部导入开发板扩展添加，不写死在这里。
        // 多参数在单个槽里逗号分隔，如 设置引脚模式【13, 输出】，默认空填。
        Category { name: t("硬件", "Hardware").into(), colour: m, sections: vec![
            Section { title: t("引脚", "Pins").into(), blocks: vec![
                Block::new("hw_pin_mode", t("设置引脚模式 引脚,模式", "pin mode pin,mode"), m, ""),
                Block::new("hw_digital_write", t("数字写 引脚,电平", "digital write pin,level"), m, ""),
                Block::new("hw_pin_toggle", t("翻转引脚 引脚", "toggle pin"), m, ""),
                Block::new("hw_digital_read", t("数字读 引脚", "digital read pin"), m, ""),
                Block::new("hw_analog_read", t("模拟读 引脚", "analog read pin"), m, ""),
                Block::new("hw_pwm_write", t("PWM输出 引脚,占空比", "PWM write pin,duty"), m, ""),
                Block::new("hw_pwm_frequency", t("设置PWM频率 引脚,频率", "PWM frequency pin,Hz"), m, ""),
            ]},
            Section { title: t("串口", "Serial").into(), blocks: vec![
                Block::new("hw_serial_init", t("串口初始化 端口,波特率", "serial init port,baud"), m, ""),
                Block::new("hw_serial_write", t("串口发送 端口,数据", "serial write port,data"), m, ""),
                Block::new("hw_serial_available", t("串口可用字节 端口", "serial available port"), m, ""),
                Block::new("hw_serial_read", t("串口读取 端口", "serial read port"), m, ""),
            ]},
            Section { title: "I2C".into(), blocks: vec![
                Block::new("hw_i2c_init", t("I2C初始化 总线,频率", "I2C init bus,Hz"), m, ""),
                Block::new("hw_i2c_write", t("I2C写寄存器 总线,地址,寄存器,值", "I2C write bus,addr,reg,value"), m, ""),
                Block::new("hw_i2c_read", t("I2C读寄存器 总线,地址,寄存器", "I2C read bus,addr,reg"), m, ""),
                Block::new("hw_i2c_scan", t("I2C扫描 总线", "I2C scan bus"), m, ""),
            ]},
            Section { title: "SPI".into(), blocks: vec![
                Block::new("hw_spi_init", t("SPI初始化 总线,频率", "SPI init bus,Hz"), m, ""),
                Block::new("hw_spi_write", t("SPI发送 总线,数据", "SPI write bus,data"), m, ""),
                Block::new("hw_spi_transfer", t("SPI传输 总线,数据", "SPI transfer bus,data"), m, ""),
            ]},
            Section { title: t("延时与定时器", "Delay & timers").into(), blocks: vec![
                Block::new("hw_delay_ms", t("延时", "delay"), m, ""),
                Block::new("hw_delay_us", t("延时", "delay"), m, ""),
                Block::new("hw_millis", t("运行时间毫秒", "millis"), m, ""),
                Block::new("hw_micros", t("运行时间微秒", "micros"), m, ""),
                Block::new("hw_timer_start", t("启动定时器 编号,周期毫秒", "start timer id,period ms"), m, ""),
                Block::new("hw_timer_stop", t("停止定时器 编号", "stop timer id"), m, ""),
                Block::new("hw_timer_read", t("读取定时器 编号", "read timer id"), m, ""),
            ]},
            Section { title: t("中断", "Interrupts").into(), blocks: vec![
                Block::new("hw_interrupt_enable", t("启用引脚中断 引脚,触发", "enable interrupt pin,trigger"), m, ""),
                Block::new("hw_interrupt_disable", t("禁用引脚中断 引脚", "disable interrupt pin"), m, ""),
                Block::new("hw_interrupt_triggered", t("引脚中断已触发 引脚", "interrupt triggered pin"), m, ""),
                Block::new("hw_interrupt_clear", t("清除中断标志 引脚", "clear interrupt pin"), m, ""),
            ]},
        ]},
        Category { name: t("感知", "Sensing").into(), colour: s, sections: vec![] },
        Category { name: t("逻辑", "Logic").into(), colour: l, sections: vec![
            Section { title: t("程序入口", "Program").into(), blocks: vec![
                Block::new("program_start", t("程序开始", "program start"), [255, 191, 0], ""),
            ]},
            Section { title: t("条件判断", "Conditions").into(), blocks: vec![
                Block::new("if", t("如果", "if"), l, ""),
                Block::new("if_else", t("如果否则", "if else"), l, ""),
                Block::new("elif", t("否则如果", "else if"), l, ""),
            ]},
            Section { title: t("逻辑运算", "Boolean").into(), blocks: vec![
                Block::new("logic_op", t("与或", "and/or"), l, "与"),
                Block::new("logic_not", t("非", "not"), l, ""),
                Block::new("logic_bool", t("真假", "true/false"), l, "真"),
            ]},
            Section { title: t("输出与等待", "Output & wait").into(), blocks: vec![
                Block::new("text_print", t("输出", "print"), l, ""),
                Block::new("time_wait", t("等待", "wait"), l, ""),
            ]},
            Section { title: t("函数", "Functions").into(), blocks: vec![
                Block::new("return", t("返回", "return"), l, ""),
            ]},
            Section { title: t("注释", "comment").into(), blocks: vec![
                Block::new("comment", t("注释", "comment"), l, ""),
            ]},
        ]},
        Category { name: t("循环", "Loops").into(), colour: r, sections: vec![
            Section { title: t("循环", "Loops").into(), blocks: vec![
                Block::new("repeat", t("重复执行", "repeat"), r, ""),
                Block::new("while", t("重复执行直到", "repeat until"), r, ""),
                Block::new("for_each", t("遍历", "for each"), r, ""),
            ]},
            Section { title: t("循环控制", "Loop control").into(), blocks: vec![
                Block::new("break", t("跳出循环", "break"), r, ""),
                Block::new("continue", t("继续", "continue"), r, ""),
            ]},
        ]},
        Category { name: t("数学", "Math").into(), colour: g, sections: vec![
            Section { title: t("数值与比较", "Numbers & compare").into(), blocks: vec![
                Block::new("math_number", t("数字", "number"), g, "50"),
                Block::new("compare", t("比较", "compare"), g, "<"),
                Block::new("range", t("范围", "range"), g, ""),
            ]},
            Section { title: t("运算", "Operators").into(), blocks: vec![
                Block::new("math_arith", t("运算", "Operators"), g, "+"),
                Block::new("math_round", t("四舍五入", "round"), g, ""),
            ]},
            Section { title: t("数学函数", "Math functions").into(), blocks: vec![
                Block::new("random", t("随机", "random"), g, ""),
                Block::new("math_func", t("数学函数", "Math functions"), g, "绝对值"),
            ]},
            Section { title: t("文本运算", "Text").into(), blocks: vec![
                Block::new("text_join", t("连接", "join"), g, ""),
                Block::new("text_char", t("文本字符", "letter of text"), g, ""),
                Block::new("text_len", t("文本长度", "length of text"), g, ""),
                Block::new("text_contains", t("包含", "contains"), g, ""),
            ]},
        ]},
        Category { name: t("数据", "Data").into(), colour: d, sections: vec![
            Section { title: t("列表", "Lists").into(), blocks: vec![
                Block::new("list_create", t("列表", "Lists"), d, ""),
                Block::new("list_append", t("向", "add to"), d, ""),
                Block::new("list_get", t("取项", "item"), d, ""),
                Block::new("list_len", t("长度", "length of"), d, ""),
            ]},
            Section { title: t("文本与输入", "Text & input").into(), blocks: vec![
                Block::new("text", t("文本", "text"), d, ""),
                Block::new("input", t("输入", "input"), d, ""),
            ]},
        ]},
        // 变量/模块独立分类（内容由列表动态生成，见子功能面板）
        Category { name: t("变量", "Variables").into(), colour: [255,55,95], sections: vec![] },
        Category { name: t("模块", "Modules").into(), colour: [0,168,150], sections: vec![] },
    ]
}

/// 某变量的三个积木：设为 / 增加 / 变量表达式
fn variable_blocks(name: &str) -> Vec<Block> {
    variable_blocks_lang(name, ui_en())
}
fn variable_blocks_lang(name: &str, en: bool) -> Vec<Block> {
    let v = [255,55,95];
    if en {
        vec![
            Block::var_block("var_set", format!("set {name} to"), v, "", name),
            Block::var_block("var_change", format!("change {name} by"), v, "", name),
            Block::var_block("var_get", format!("variable {name}"), v, "", name),
        ]
    } else {
        vec![
            Block::var_block("var_set", format!("设 {name} 为"), v, "", name),
            Block::var_block("var_change", format!("{name} 增加"), v, "", name),
            Block::var_block("var_get", format!("变量 {name}"), v, "", name),
        ]
    }
}

/// 某模块的积木：定义（C形打包，参数槽填参数名）/ 调用语句（槽填实参）
/// / 调用表达式（可嵌入参数槽取返回值）
fn module_blocks(name: &str) -> Vec<Block> {
    module_blocks_lang(name, ui_en())
}
fn module_blocks_lang(name: &str, en: bool) -> Vec<Block> {
    let c = [0, 168, 150];
    let (def, call) = if en { ("define", "call") } else { ("定义", "调用") };
    vec![
        Block::var_block("module_def", format!("{def} {name}"), c, "", name),
        Block::var_block("module_call", format!("{call} {name}"), c, "", name),
        Block::var_block("module_call_expr", format!("{call} {name}"), c, "", name),
    ]
}

// ---------- 扩展系统（导入开发板/硬件平台，自研） ----------
// 方向：扩展 = 导入一块开发板/硬件平台（OpenMV/K230/ESP32 等），
// 而非 Scratch 式功能插件。开发板目前未开通（available=false，
// 卡片仅展示规划、不可启用）；已有功能扩展保留为已开通示例，
// 启用/注入/代码生成/试运行逻辑保留给将来开发板开通时复用。
// 数据结构即 JSON 接口：Extension/ExtensionSection/ExtensionBlock 均可
// serde 序列化。以后外部扩展只需把同结构 JSON 读入 all_extensions()
// 并注册积木定义，分类注入/代码生成/试运行全部走同一条路，无需改代码。
// 代码模板中的 {param} 会被参数槽内容替换；sim 为试运行模拟值
// （明说模拟：传感器类积木试运行时返回 sim，非真机数据）。

#[derive(Clone, Serialize, Deserialize, Debug)]
struct ExtensionBlock {
    kind: String,              // 全局唯一，如 ext_car_forward
    label: String,             // 积木显示文字（参数名写在标签里）
    #[serde(default)]
    default_value: String,     // 参数槽默认值（空 = 空值，试运行真报错）
    #[serde(default = "default_true")]
    has_param: bool,
    #[serde(default)]
    expr: bool,                // true = 表达式胶囊，false = 语句块
    #[serde(default)]
    bool_expr: bool,           // true = 布尔六边形（只能嵌条件槽）
    #[serde(default)]
    code: String,              // 代码模板，{param} 占位
    #[serde(default)]
    sim: Option<f64>,          // 试运行模拟值（表达式块）
    #[serde(default)]
    param_text: bool,          // true = 文本参数（代码生成自动加引号）
    #[serde(default)]
    extension_id: String,      // 注册时回填所属扩展
}
fn default_true() -> bool { true }
impl ExtensionBlock {
    fn stmt(kind: &str, label: &str, code: &str) -> Self {
        Self { kind: kind.into(), label: label.into(), default_value: String::new(),
               has_param: true, expr: false, bool_expr: false,
               code: code.into(), sim: None, param_text: false, extension_id: String::new() }
    }
    fn stmt_text(kind: &str, label: &str, code: &str) -> Self {
        let mut b = Self::stmt(kind, label, code);
        b.param_text = true;
        b
    }
    fn stmt_no_param(kind: &str, label: &str, code: &str) -> Self {
        let mut b = Self::stmt(kind, label, code);
        b.has_param = false;
        b
    }
    fn sensor(kind: &str, label: &str, code: &str, sim: f64) -> Self {
        Self { kind: kind.into(), label: label.into(), default_value: String::new(),
               has_param: false, expr: true, bool_expr: false,
               code: code.into(), sim: Some(sim), param_text: false, extension_id: String::new() }
    }
    fn bool_sensor(kind: &str, label: &str, code: &str, sim: bool) -> Self {
        let mut b = Self::sensor(kind, label, code, if sim { 1.0 } else { 0.0 });
        b.bool_expr = true;
        b
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
struct ExtensionSection { title: String, blocks: Vec<ExtensionBlock> }

#[derive(Clone, Serialize, Deserialize, Debug)]
struct Extension {
    id: String,                // 全局唯一，如 smart_car
    name: String,              // 分类显示名，如 智能小车
    #[serde(default)]
    description: String,
    #[serde(default)]
    category: String,          // 扩展库分类筛选，如 声光显示
    #[serde(default)]
    icon: String,              // 卡片色块图标文字（中文短字，防豆腐块）
    #[serde(default)]
    tags: String,              // 搜索关键词
    #[serde(default = "default_true")]
    available: bool,           // false = 未开通（开发板规划中，不可启用）
    colour: [u8; 3],
    sections: Vec<ExtensionSection>,
}
impl Extension {
    fn block_count(&self) -> usize {
        self.sections.iter().map(|s| s.blocks.len()).sum()
    }
    /// 启用后以新分类注入一体化功能列表
    fn to_category(&self) -> Category {
        Category { name: self.name.clone(), colour: self.colour,
            sections: self.sections.iter().map(|sec| Section {
                title: sec.title.clone(),
                blocks: sec.blocks.iter().map(|b| Block::new(
                    &b.kind, &b.label, self.colour, &b.default_value)).collect(),
            }).collect() }
    }
}

/// 未开通开发板卡片：仅展示规划（无积木、不可启用），
/// 将来开通时填 sections 并置 available=true 即可复用全部逻辑。
fn board_extension(id: &str, name: &str, description: &str,
                   category: &str, icon: &str, tags: &str,
                   colour: [u8; 3]) -> Extension {
    Extension { id: id.into(), name: name.into(),
        description: description.into(), category: category.into(),
        icon: icon.into(), tags: tags.into(), available: false,
        colour, sections: Vec::new() }
}

/// 内置扩展：开发板/硬件平台（未开通）+ 已开通功能示例。
/// 已有智能小车/传感器等保留为已开通示例，不破坏旧存档与已启用状态；
/// 将来归入对应开发板时，积木 kind 不变即可平滑迁移。
fn builtin_extensions() -> Vec<Extension> {
    let mut exts = vec![
        board_extension("board_openmv", "OpenMV",
            "机器视觉开发板：摄像头、色块/线条识别（规划中）",
            "视觉开发板", "眼", "OpenMV 视觉 摄像头 机器视觉 开发板",
            [0, 121, 107]),
        board_extension("board_k230", "K230",
            "AI 视觉开发板：摄像头与模型推理（规划中）",
            "视觉开发板", "智", "K230 视觉 AI 摄像头 开发板 嘉楠",
            [106, 27, 154]),
        board_extension("board_esp32", "ESP32",
            "WiFi/蓝牙通用开发板：GPIO、传感器与物联网（规划中）",
            "通用开发板", "芯", "ESP32 WiFi 蓝牙 GPIO 开发板 乐鑫",
            [198, 40, 40]),
        board_extension("board_arduino", "Arduino",
            "通用开发板：数字/模拟引脚、串口与电机驱动（规划中）",
            "通用开发板", "板", "Arduino Uno Nano 引脚 开发板",
            [0, 137, 123]),
        board_extension("board_pico", "树莓派 Pico",
            "RP2040 开发板：GPIO、PWM 与传感器（规划中）",
            "通用开发板", "派", "树莓派 Pico RP2040 Raspberry 开发板",
            [173, 20, 87]),
        board_extension("board_smart_car", "智能小车主控",
            "智能小车主控板：电机、巡线、超声波一体（规划中）",
            "机器人主控", "车", "智能小车 主控 电机 巡线 超声波 开发板",
            [230, 81, 0]),
    ];
    exts.extend(vec![
        Extension { id: "smart_car".into(), name: "智能小车".into(),
            description: "小车移动控制（car 驱动）".into(), category: "运动控制".into(), icon: "车".into(), tags: "小车 移动 前进 转弯 car".into(),
            available: true, colour: [231, 76, 60], sections: vec![
            ExtensionSection { title: "移动".into(), blocks: vec![
                ExtensionBlock::stmt("ext_car_forward", "小车前进 速度", "car.forward({param})"),
                ExtensionBlock::stmt("ext_car_backward", "小车后退 速度", "car.backward({param})"),
                ExtensionBlock::stmt("ext_car_turn_left", "小车左转 角度", "car.turn_left({param})"),
                ExtensionBlock::stmt("ext_car_turn_right", "小车右转 角度", "car.turn_right({param})"),
                ExtensionBlock::stmt_no_param("ext_car_stop", "小车停止", "car.stop()"),
            ]},
            ExtensionSection { title: "速度".into(), blocks: vec![
                ExtensionBlock::stmt("ext_car_set_speed", "设置小车速度", "car.set_speed({param})"),
            ]},
        ]},
        Extension { id: "sensors".into(), name: "传感器".into(),
            description: "超声波/巡线/光线/按键/温度读数（试运行为模拟值）".into(), category: "感知输入".into(), icon: "感".into(), tags: "传感器 超声波 巡线 光线 温度 sensor".into(),
            available: true, colour: [0, 172, 193], sections: vec![
            ExtensionSection { title: "传感器读数".into(), blocks: vec![
                ExtensionBlock::sensor("ext_sensor_ultrasonic", "超声波距离",
                    "ultrasonic.distance_cm()", 30.0),
                ExtensionBlock::sensor("ext_sensor_line", "巡线传感器",
                    "line_sensor.read()", 0.0),
                ExtensionBlock::sensor("ext_sensor_light", "光线传感器",
                    "light_sensor.read()", 500.0),
                ExtensionBlock::sensor("ext_sensor_temperature", "温度",
                    "temperature.read()", 25.0),
                ExtensionBlock::bool_sensor("ext_sensor_button", "按键按下",
                    "button.is_pressed()", false),
            ]},
        ]},
        Extension { id: "servo".into(), name: "舵机".into(),
            description: "舵机角度与速度控制（servo 驱动）".into(), category: "运动控制".into(), icon: "舵".into(), tags: "舵机 角度 servo".into(),
            available: true, colour: [63, 81, 181], sections: vec![
            ExtensionSection { title: "舵机控制".into(), blocks: vec![
                ExtensionBlock::stmt("ext_servo_angle", "舵机转到 角度", "servo[0].angle({param})"),
                ExtensionBlock::stmt("ext_servo_speed", "设置舵机速度", "servo[0].speed({param})"),
                ExtensionBlock::stmt_no_param("ext_servo_stop", "舵机停止", "servo[0].stop()"),
                ExtensionBlock::sensor("ext_servo_read", "舵机当前角度",
                    "servo[0].angle()", 90.0),
            ]},
        ]},
        Extension { id: "led".into(), name: "LED灯".into(),
            description: "点亮、闪烁、呼吸灯与亮度控制".into(), category: "声光显示".into(), icon: "灯".into(), tags: "LED 灯 光 亮度 闪烁 呼吸".into(),
            available: true, colour: [255, 193, 7], sections: vec![
            ExtensionSection { title: "LED控制".into(), blocks: vec![
                ExtensionBlock::stmt("ext_led_on", "点亮LED 亮度", "led.on({param})"),
                ExtensionBlock::stmt_no_param("ext_led_off", "熄灭LED", "led.off()"),
                ExtensionBlock::stmt("ext_led_blink", "LED闪烁 次数", "led.blink({param})"),
                ExtensionBlock::stmt("ext_led_breathe", "LED呼吸灯 速度", "led.breathe({param})"),
                ExtensionBlock::stmt("ext_led_color", "设置LED颜色 色值", "led.set_color({param})"),
                ExtensionBlock::sensor("ext_led_brightness", "LED当前亮度", "led.brightness()", 80.0),
                ExtensionBlock::bool_sensor("ext_led_is_on", "LED已点亮", "led.is_on()", false),
            ]},
        ]},
        Extension { id: "buzzer".into(), name: "蜂鸣器/音乐".into(),
            description: "蜂鸣、音符、旋律与音量控制".into(), category: "声光显示".into(), icon: "音".into(), tags: "蜂鸣器 音乐 音符 旋律 声音 buzzer".into(),
            available: true, colour: [156, 39, 176], sections: vec![
            ExtensionSection { title: "声音控制".into(), blocks: vec![
                ExtensionBlock::stmt("ext_buzzer_beep", "蜂鸣 频率", "buzzer.beep({param})"),
                ExtensionBlock::stmt("ext_buzzer_note", "播放音符 音高", "buzzer.play_note({param})"),
                ExtensionBlock::stmt("ext_buzzer_melody", "播放旋律 编号", "buzzer.play_melody({param})"),
                ExtensionBlock::stmt("ext_buzzer_volume", "设置音量", "buzzer.set_volume({param})"),
                ExtensionBlock::stmt_no_param("ext_buzzer_stop", "停止声音", "buzzer.stop()"),
                ExtensionBlock::sensor("ext_buzzer_volume_read", "当前音量", "buzzer.volume()", 50.0),
            ]},
        ]},
        Extension { id: "motor".into(), name: "电机".into(),
            description: "直流电机转动、反转与编码器读数".into(), category: "运动控制".into(), icon: "电".into(), tags: "电机 马达 转动 编码器 motor".into(),
            available: true, colour: [121, 85, 72], sections: vec![
            ExtensionSection { title: "电机控制".into(), blocks: vec![
                ExtensionBlock::stmt("ext_motor_run", "电机转动 速度", "motor.run({param})"),
                ExtensionBlock::stmt("ext_motor_reverse", "电机反转 速度", "motor.reverse({param})"),
                ExtensionBlock::stmt("ext_motor_degrees", "电机转动 角度", "motor.rotate_degrees({param})"),
                ExtensionBlock::stmt_no_param("ext_motor_stop", "电机停止", "motor.stop()"),
                ExtensionBlock::sensor("ext_motor_encoder", "电机编码器读数", "motor.encoder()", 0.0),
                ExtensionBlock::bool_sensor("ext_motor_is_running", "电机转动中", "motor.is_running()", false),
            ]},
        ]},
        Extension { id: "display".into(), name: "显示屏".into(),
            description: "屏幕显示文本/数字、清屏与亮度".into(), category: "声光显示".into(), icon: "屏".into(), tags: "显示屏 屏幕 OLED LCD 文本 display".into(),
            available: true, colour: [0, 150, 136], sections: vec![
            ExtensionSection { title: "屏幕显示".into(), blocks: vec![
                ExtensionBlock::stmt_text("ext_display_text", "屏幕显示文本", "display.show_text({param})"),
                ExtensionBlock::stmt("ext_display_number", "屏幕显示数字", "display.show_number({param})"),
                ExtensionBlock::stmt("ext_display_brightness", "设置屏幕亮度", "display.set_brightness({param})"),
                ExtensionBlock::stmt_no_param("ext_display_clear", "清屏", "display.clear()"),
                ExtensionBlock::sensor("ext_display_width", "屏幕宽度", "display.width()", 128.0),
            ]},
        ]},
        Extension { id: "joystick".into(), name: "按键/摇杆".into(),
            description: "方向按键、摇杆轴向与按下检测（试运行为模拟值）".into(), category: "感知输入".into(), icon: "杆".into(), tags: "按键 摇杆 方向 手柄 joystick button".into(),
            available: true, colour: [255, 87, 34], sections: vec![
            ExtensionSection { title: "方向按键".into(), blocks: vec![
                ExtensionBlock::bool_sensor("ext_joy_up", "摇杆向上", "joystick.up()", false),
                ExtensionBlock::bool_sensor("ext_joy_down", "摇杆向下", "joystick.down()", false),
                ExtensionBlock::bool_sensor("ext_joy_left", "摇杆向左", "joystick.left()", false),
                ExtensionBlock::bool_sensor("ext_joy_right", "摇杆向右", "joystick.right()", false),
                ExtensionBlock::bool_sensor("ext_joy_pressed", "摇杆按下", "joystick.pressed()", false),
            ]},
            ExtensionSection { title: "摇杆轴向".into(), blocks: vec![
                ExtensionBlock::sensor("ext_joy_x", "摇杆X轴", "joystick.x()", 0.0),
                ExtensionBlock::sensor("ext_joy_y", "摇杆Y轴", "joystick.y()", 0.0),
            ]},
        ]},
        Extension { id: "wifi".into(), name: "WiFi/物联网".into(),
            description: "连接WiFi、发送消息与信号检测（试运行为模拟）".into(), category: "通信物联网".into(), icon: "网".into(), tags: "WiFi 物联网 网络 连接 消息 IoT".into(),
            available: true, colour: [33, 150, 243], sections: vec![
            ExtensionSection { title: "网络连接".into(), blocks: vec![
                ExtensionBlock::stmt_text("ext_wifi_connect", "连接WiFi 名称", "wifi.connect({param})"),
                ExtensionBlock::stmt_no_param("ext_wifi_disconnect", "断开WiFi", "wifi.disconnect()"),
                ExtensionBlock::bool_sensor("ext_wifi_connected", "WiFi已连接", "wifi.is_connected()", false),
                ExtensionBlock::sensor("ext_wifi_signal", "WiFi信号强度", "wifi.signal_strength()", -60.0),
            ]},
            ExtensionSection { title: "消息通信".into(), blocks: vec![
                ExtensionBlock::stmt_text("ext_wifi_send", "发送消息", "wifi.send({param})"),
                ExtensionBlock::sensor("ext_wifi_received_count", "收到消息数", "wifi.received_count()", 0.0),
            ]},
        ]},
    ]);
    exts
}

/// AI/外部导入的自定义扩展（动态注册，持久化在 settings.json）。
/// 与内置扩展合并出现在模块面板，积木定义进同一注册表。
fn custom_extensions_store()
    -> &'static std::sync::RwLock<Vec<Extension>> {
    use std::sync::{OnceLock, RwLock};
    static STORE: OnceLock<RwLock<Vec<Extension>>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(Vec::new()))
}

/// 全部扩展：内置（含未开通开发板）+ AI/外部导入的自定义扩展。
fn all_extensions() -> Vec<Extension> {
    let mut exts = builtin_extensions();
    if let Ok(custom) = custom_extensions_store().read() {
        exts.extend(custom.iter().cloned());
    }
    exts
}

/// 扩展积木注册表：kind -> 定义（含所属扩展 id）。
/// Block 的形状/代码生成/试运行都查这里，动态注册后立即生效，
/// 无需重启（已保存自定义扩展启动恢复即走这里）。
fn ext_registry()
    -> &'static std::sync::RwLock<HashMap<String, ExtensionBlock>> {
    use std::sync::{OnceLock, RwLock};
    static REGISTRY: OnceLock<RwLock<HashMap<String, ExtensionBlock>>> =
        OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut map = HashMap::new();
        for ext in builtin_extensions() {
            for sec in &ext.sections {
                for b in &sec.blocks {
                    let mut def = b.clone();
                    def.extension_id = ext.id.clone();
                    map.insert(def.kind.clone(), def);
                }
            }
        }
        RwLock::new(map)
    })
}

fn ext_block_def(kind: &str) -> Option<ExtensionBlock> {
    // 快速路径：核心积木不查表防掉帧；扩展 kind 约定以 ext_ 开头
    if !kind.starts_with("ext_") { return None; }
    ext_registry().read().ok()?.get(kind).cloned()
}

/// 动态注册一个已校验的扩展：积木定义进注册表、扩展进自定义表
/// （同 id 替换旧版）。调用方负责持久化与启用。
fn register_extension(ext: &Extension) {
    if let Ok(mut registry) = ext_registry().write() {
        for sec in &ext.sections {
            for b in &sec.blocks {
                let mut def = b.clone();
                def.extension_id = ext.id.clone();
                registry.insert(def.kind.clone(), def);
            }
        }
    }
    if let Ok(mut store) = custom_extensions_store().write() {
        store.retain(|e| e.id != ext.id);
        store.push(ext.clone());
    }
}

fn extension_name(id: &str) -> String {
    all_extensions().into_iter().find(|e| e.id == id)
        .map(|e| e.name).unwrap_or_else(|| id.to_string())
}

/// 扩展库筛选：搜索（名称/介绍/分类/标签/积木名）+ 分类/收藏/最近/已启用
fn extension_matches(ext: &Extension, query: &str, filter: &str,
                     favorites: &[String], recent: &[String],
                     enabled: &[String]) -> bool {
    let filter_ok = match filter {
        "全部" => true,
        "收藏" => favorites.contains(&ext.id),
        "最近使用" => recent.contains(&ext.id),
        "已启用" => ext.available && enabled.contains(&ext.id),
        "未开通" => !ext.available,
        cat => ext.category == cat,
    };
    if !filter_ok { return false; }
    let blocks: Vec<&str> = ext.sections.iter()
        .flat_map(|sec| sec.blocks.iter().map(|b| b.label.as_str())).collect();
    let hay = format!("{} {} {} {} {}", ext.name, ext.description,
                      ext.category, ext.tags, blocks.join(" ")).to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

/// 最近使用：置顶去重，最多保留 5 个
fn push_recent(recent: &mut Vec<String>, id: &str) {
    recent.retain(|x| x != id);
    recent.insert(0, id.to_string());
    recent.truncate(5);
}

/// 递归收集积木链里用到的扩展积木 kind（去重保序）
fn collect_ext_kinds(block: &Block, out: &mut Vec<String>) {
    if ext_block_def(&block.kind).is_some() && !out.contains(&block.kind) {
        out.push(block.kind.clone());
    }
    for child in [&block.next, &block.body, &block.body2,
                  &block.input, &block.input2] {
        if let Some(c) = child { collect_ext_kinds(c, out); }
    }
}
fn ext_kinds_in_canvas(canvas: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in canvas { collect_ext_kinds(b, &mut out); }
    out
}

/// 画布（含嵌套/嵌入）是否用到通用硬件积木：生成代码加 hw 占位说明、
/// 试运行加模拟提示的依据
fn block_has_hw(block: &Block) -> bool {
    block.kind.starts_with("hw_")
        || [&block.next, &block.body, &block.body2,
            &block.input, &block.input2]
            .iter().any(|c| c.as_ref().map(|b| block_has_hw(b))
                           .unwrap_or(false))
}


/// 模块面板拖动区判定：标题栏（除关闭按钮）/空白区/左缘，
/// 控件区不在内，不抢按钮、输入框、列表滚动。
fn ext_panel_drag_zone(pointer: egui::Pos2, rect: egui::Rect,
                       blank: &[egui::Rect]) -> bool {
    if !rect.contains(pointer) { return false; }
    // 标题栏可拖，但顶部 8px 是缩放带、右端是关闭按钮，都不抢拖动；
    // 左缘同理归缩放（旧版左缘拖动抢了左缩放手柄，左/上缩放失效）。
    let title = pointer.y > rect.top() + 8.0
        && pointer.y <= rect.top() + 30.0
        && pointer.x > rect.left() + 8.0
        && pointer.x <= rect.right() - 36.0;
    title || blank.iter().any(|r| r.contains(pointer))
}

/// 面板缩放方向位：左1 右2 上4 下8。指针落在边缘 8px 带内（含外侧 4px，
/// 画布已按 expand(8) 屏蔽，不会被画布抢走）即对应方向，角部双向。
fn ext_panel_resize_dirs(pointer: egui::Pos2, rect: egui::Rect) -> u8 {
    if !rect.expand(4.0).contains(pointer) { return 0; }
    let mut dirs = 0u8;
    if pointer.x <= rect.left() + 8.0 { dirs |= 1; }
    if pointer.x >= rect.right() - 8.0 { dirs |= 2; }
    if pointer.y <= rect.top() + 8.0 { dirs |= 4; }
    if pointer.y >= rect.bottom() - 8.0 { dirs |= 8; }
    dirs
}

/// 按起始矩形 + 指针总位移算缩放后矩形（绝对定位，不累增量不丢帧）：
/// 左/上缩放同步移动左上，右/下只改尺寸；只钳最小 560x420。
/// 不再按屏幕尺寸封顶：旧版 size.min(screen) 在面板已接近屏高时
/// 往下拉边框被封顶卡住、不在鼠标上（上/左由 current_pos 锚定不受影响，
/// 故只有下边最明显）。边框 = 起始边 + 总位移，与鼠标抓取偏移恒定。
fn ext_panel_resized_rect(start: egui::Rect, dirs: u8,
                          delta: egui::Vec2) -> egui::Rect {
    panel_resized_rect(start, dirs, delta, egui::vec2(560.0, 420.0))
}

/// 同上，通用版：串口监视等小面板传自己的最小尺寸，
/// 缩放算法与模块面板完全一致（边框跟鼠标、不被屏幕封顶）。
fn panel_resized_rect(start: egui::Rect, dirs: u8,
                      delta: egui::Vec2, min_size: egui::Vec2)
                      -> egui::Rect {
    let (mut min, mut max) = (start.min, start.max);
    if dirs & 1 != 0 { min.x = (start.left() + delta.x)
        .min(start.right() - min_size.x); }
    if dirs & 2 != 0 { max.x = (start.right() + delta.x)
        .max(start.left() + min_size.x); }
    if dirs & 4 != 0 { min.y = (start.top() + delta.y)
        .min(start.bottom() - min_size.y); }
    if dirs & 8 != 0 { max.y = (start.bottom() + delta.y)
        .max(start.top() + min_size.y); }
    egui::Rect::from_min_max(min, max)
}

/// egui 0.29 的 Window::fixed_size 是内尺寸（不含 frame 边距），
/// 而 ext_panel_size / 缩放矩形是外框尺寸。旧版把外框尺寸直接喂
/// fixed_size，实际外框 = 设定值 + 边距，缩放一开始下边就跳到
/// 鼠标下方一截（纵向还叠加内容 min 高 panel-48 对标题栏的估算误差）。
/// 改为实测校准：chrome = 上帧实际外框 - 当帧 fixed_size，
/// 本帧 fixed_size = 目标外框 - chrome，外框即与目标一致、边框跟鼠标。
fn ext_panel_fixed_size(outer: egui::Vec2, chrome: egui::Vec2)
                        -> egui::Vec2 {
    egui::vec2((outer.x - chrome.x).max(200.0),
               (outer.y - chrome.y).max(160.0))
}
fn ext_panel_measure_chrome(rect_size: egui::Vec2,
                            fixed_used: egui::Vec2) -> egui::Vec2 {
    egui::vec2((rect_size.x - fixed_used.x).clamp(0.0, 80.0),
               (rect_size.y - fixed_used.y).clamp(0.0, 80.0))
}

/// 面板位置钳制：标题栏始终留在屏幕内可抓回，不丢面板。
fn clamp_ext_panel_pos(pos: egui::Pos2, size: egui::Vec2,
                       screen: egui::Rect) -> egui::Pos2 {
    egui::pos2(
        pos.x.clamp(screen.left() - size.x + 90.0, screen.right() - 90.0),
        pos.y.clamp(screen.top(), screen.bottom() - 42.0))
}

// ---------- 模块面板 / AI 扩展接口 / 代码反向生成 ----------
// 模块面板：开发板/模块列表，搜索/筛选/收藏，未开通禁用启用。

/// 校验 AI/外部导入的扩展定义：结构、id/kind 唯一与 ext_ 前缀、
/// 积木数/标签/代码模板/模拟值。任一不合格整段拒绝并说明原因，
/// 不注册半截扩展。available 强制 true（导入即已开通）。
fn validate_ai_extension(mut ext: Extension,
                         existing: &[Extension])
                         -> Result<Extension, String> {
    ext.id = ext.id.trim().to_string();
    ext.name = ext.name.trim().to_string();
    let id_ok = ext.id.len() >= 3 && ext.id.len() <= 40
        && ext.id.chars().next().map(|c| c.is_ascii_lowercase())
            .unwrap_or(false)
        && ext.id.chars().all(|c| c.is_ascii_lowercase()
            || c.is_ascii_digit() || c == '_');
    if !id_ok {
        return Err(format!(
            "扩展 id「{}」不合格：须 3-40 位小写字母/数字/下划线且字母开头",
            ext.id));
    }
    if existing.iter().any(|e| e.id == ext.id) {
        return Err(format!(
            "扩展 id「{}」已存在，请在预览里改个 id 再导入", ext.id));
    }
    if ext.name.is_empty() || ext.name.chars().count() > 24 {
        return Err("扩展 name 不能为空且不超过 24 字".into());
    }
    if ext.sections.is_empty() || ext.sections.len() > 8 {
        return Err("扩展 sections 须 1-8 个分节".into());
    }
    let total = ext.block_count();
    if total == 0 || total > 60 {
        return Err(format!("扩展积木总数须 1-60 个，当前 {total} 个"));
    }
    let mut kinds: Vec<String> = existing.iter()
        .flat_map(|e| e.sections.iter()
            .flat_map(|sec| sec.blocks.iter().map(|b| b.kind.clone())))
        .collect();
    for sec in &mut ext.sections {
        sec.title = sec.title.trim().to_string();
        if sec.title.is_empty() {
            return Err("有分节 title 为空".into());
        }
        if sec.blocks.is_empty() {
            return Err(format!("分节「{}」没有积木", sec.title));
        }
        for b in &mut sec.blocks {
            b.kind = b.kind.trim().to_string();
            b.label = b.label.trim().to_string();
            b.code = b.code.trim().to_string();
            let kind_ok = b.kind.starts_with("ext_")
                && b.kind.len() > 4 && b.kind.len() <= 48
                && b.kind.chars().all(|c| c.is_ascii_lowercase()
                    || c.is_ascii_digit() || c == '_');
            if !kind_ok {
                return Err(format!(
                    "积木 kind「{}」不合格：须 ext_ 前缀小写字母/数字/下划线",
                    b.kind));
            }
            if kinds.contains(&b.kind) {
                return Err(format!(
                    "积木 kind「{}」与已有积木重复，请改名", b.kind));
            }
            kinds.push(b.kind.clone());
            if b.label.is_empty() || b.label.chars().count() > 32 {
                return Err(format!("积木 {} 的 label 为空或超过 32 字",
                                   b.kind));
            }
            if b.code.is_empty() || b.code.contains('\n') {
                return Err(format!(
                    "积木 {} 的 code 须为非空单行代码模板", b.kind));
            }
            if b.has_param && !b.code.contains("{param}") {
                return Err(format!(
                    "积木 {} 有参数槽但 code 缺 {{param}} 占位", b.kind));
            }
            if !b.has_param && b.code.contains("{param}") {
                return Err(format!(
                    "积木 {} 无参数槽但 code 含 {{param}} 占位", b.kind));
            }
            if b.bool_expr && !b.expr {
                return Err(format!(
                    "积木 {} 是布尔块时 expr 必须为 true", b.kind));
            }
            if b.expr {
                match b.sim {
                    Some(v) if v.is_finite() => {
                        if b.bool_expr {
                            b.sim = Some(if v != 0.0 { 1.0 } else { 0.0 });
                        }
                    }
                    _ => return Err(format!(
                        "表达式积木 {} 须给有限数值 sim（试运行模拟值）",
                        b.kind)),
                }
            }
            b.extension_id = ext.id.clone();
        }
    }
    ext.available = true;
    if ext.category.trim().is_empty() { ext.category = "AI生成".into(); }
    if ext.icon.trim().is_empty() { ext.icon = "智".into(); }
    if ext.tags.trim().is_empty() { ext.tags = "AI 自定义".into(); }
    Ok(ext)
}

/// 从 AI 回复里提取 Extension JSON 并校验：容忍 markdown 代码围栏
/// 与 JSON 前后说明文字，解析/校验失败把真实原因带出来。
#[allow(dead_code)] // 保留给已保存自定义扩展的校验/导入
fn parse_ai_extension(text: &str, existing: &[Extension])
                      -> Result<Extension, String> {
    let start = text.find('{')
        .ok_or_else(|| "AI 回复里没有 JSON 对象".to_string())?;
    let end = text.rfind('}')
        .ok_or_else(|| "AI 回复里没有完整的 JSON 对象".to_string())?;
    if end < start {
        return Err("AI 回复里的 JSON 不完整".into());
    }
    let ext: Extension = serde_json::from_str(&text[start..=end])
        .map_err(|e| format!("AI 生成的 JSON 解析失败：{e}"))?;
    validate_ai_extension(ext, existing)
}

// ----- 代码反向生成积木（基础版，真解析） -----
// 支持：print(单参数) / 赋值与 += -= / if-elif-else /
// for 变量 in range(...)·列表·变量·文本 / while / def+return /
// break / continue / pass / 注释 / time.sleep_ms / 列表.append；
// 表达式：数字/文本/真假/变量/比较/与或非/四则取模/括号/
// len·abs·round / 列表字面量 / 下标（自动换算 0 基->1 基）。
// 超出范围（import/class/try/with/lambda/字典/多参数 print/
// 等）整段拒绝并报行号，不生成半截积木链。

struct PyLine { no: usize, indent: usize, text: String }

fn py_err(line: usize, msg: &str) -> String {
    format!("第 {line} 行：{msg}。已支持 print 多参数/赋值与下标切片赋值/if/for/while/def/return/列表推导/enumerate/切片/幂运算等常见写法")
}

fn py_is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars().next().map(|c| c.is_alphabetic() || c == '_').unwrap_or(false)
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !matches!(s, "if" | "elif" | "else" | "for" | "while" | "def"
            | "return" | "break" | "continue" | "pass" | "import"
            | "class" | "try" | "with" | "lambda" | "and" | "or"
            | "not" | "in" | "True" | "False" | "None")
}

/// 去掉整行外层成对括号（括号内完整包住才去）
fn py_strip_parens(s: &str) -> &str {
    let s = s.trim();
    if s.len() >= 2 && s.starts_with('(') && s.ends_with(')') {
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, c) in s.char_indices() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => {
                        depth -= 1;
                        if depth == 0 && i != s.len() - 1 { return s; }
                    }
                    _ => {}
                },
            }
        }
        if depth == 0 { return py_strip_parens(&s[1..s.len() - 1]); }
    }
    s
}

/// 找顶层（括号/引号外）运算符位置，from_right 取最右（左结合）
fn py_find_top_op(s: &str, ops: &[&str], from_right: bool)
    -> Option<(usize, &'static str)> {
    let bytes: Vec<(usize, char)> = s.char_indices().collect();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut found: Option<(usize, &str)> = None;
    // 已匹配多字符运算符（//、**、<= 等）的后续字符不再参与匹配：
    // 否则 (lo+hi)//2 的第二个 / 会被当单 / 覆盖，左半截成 "(lo+hi)/"，
    // 右操作数为空报「表达式为空」；** 同理。
    let mut skip_until = 0usize;
    for (i, c) in &bytes {
        let i = *i;
        match quote {
            Some(q) => if *c == q { quote = None; },
            None => match c {
                '"' | '\'' => quote = Some(*c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ if depth == 0 && i >= skip_until => {
                    for op in ops {
                        if s[i..].starts_with(op) {
                            // 一元正负号不算二元：左侧为空或运算符/左括号时跳过
                            if matches!(*op, "+" | "-") {
                                let before = s[..i].trim_end();
                                if before.is_empty()
                                    || before.ends_with(|c| matches!(c,
                                        '(' | '[' | ',' | '+' | '-' | '*'
                                        | '/' | '%' | '=' | '<' | '>' | '!')) {
                                    continue;
                                }
                            }
                            // ** 与 // 是更高优先级整组：本组不拆，
                            // 且整组跳过，第二个 * / 不再误匹配
                            if matches!(*op, "*" | "/")
                                && (s[i..].starts_with("**")
                                    || s[i..].starts_with("//")) {
                                skip_until = i + 2;
                                break;
                            }
                            if !from_right {
                                return Some((i, leak_op(op)));
                            }
                            found = Some((i, op));
                            skip_until = i + op.len();
                            break;
                        }
                    }
                }
                _ => {}
            },
        }
    }
    found.map(|(i, op)| (i, leak_op(op)))
}
fn leak_op(op: &str) -> &'static str {
    match op {
        "==" => "==", "!=" => "!=", "<=" => "<=", ">=" => ">=",
        "<" => "<", ">" => ">", "+" => "+", "-" => "-",
        "*" => "*", "/" => "/", "%" => "%", "**" => "**",
        "//" => "//", "<<" => "<<", ">>" => ">>",
        "&" => "&", "|" => "|", "^" => "^", _ => "+",
    }
}

/// 找顶层关键词（and/or），要求词边界
fn py_find_top_keyword(s: &str, kw: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) => if c == q { quote = None; },
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ if depth == 0 && s[i..].starts_with(kw) => {
                    let before_ok = i == 0 || !s[..i].chars().last()
                        .map(|c| c.is_alphanumeric() || c == '_')
                        .unwrap_or(false);
                    let after = &s[i + kw.len()..];
                    let after_ok = after.is_empty() || !after.chars().next()
                        .map(|c| c.is_alphanumeric() || c == '_')
                        .unwrap_or(false);
                    if before_ok && after_ok { return Some(i); }
                }
                _ => {}
            },
        }
    }
    None
}

fn py_binary(kind: &str, label: &str, colour: [u8; 3], op: &str,
             left: &str, right: &str, line: usize) -> Result<Block, String> {
    let mut b = Block::new(kind, label, colour, op);
    b.left_text = left.trim().to_string();
    b.right_text = right.trim().to_string();
    b.input = Some(Box::new(py_expr(left, line)?));
    b.input2 = Some(Box::new(py_expr(right, line)?));
    Ok(b)
}


/// 顶层（括号/引号外）是否含某字符，返回位置
fn py_find_top_char(s: &str, target: char) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) => if c == q { quote = None; },
            None => {
                // 目标本身是括号（如找 '['）时必须先判，否则被深度分支吞掉
                if depth == 0 && c == target { return Some(i); }
                match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    _ => {}
                }
            }
        }
    }
    None
}
/// 下标/切片拆分：base[inside] 且右括号在末尾，返回 (base, inside)
fn py_bracket_parts(s: &str) -> Option<(&str, &str)> {
    if !s.ends_with(']') { return None; }
    // 逐个候选 '['：配对 ']' 恰在末尾的才是下标起点。
    // arr[0] 命中第一个；arr[i][j] 第一个配对在中间、第二个才命中，
    // base=arr[i] 递归解析；f(x)[0]、[1,2][0] 同理。
    for (open, c) in s.char_indices() {
        if c != '[' || open == 0 { continue; }
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        let mut matched_at_end = false;
        for (i, c2) in s[open..].char_indices() {
            match quote {
                Some(q) => if c2 == q { quote = None; },
                None => match c2 {
                    '"' | '\'' => quote = Some(c2),
                    '[' | '(' | '{' => depth += 1,
                    ']' | ')' | '}' => {
                        depth -= 1;
                        if depth == 0 {
                            matched_at_end = open + i == s.len() - 1;
                            break;
                        }
                        if depth < 0 { break; }
                    }
                    _ => {}
                },
            }
        }
        if matched_at_end {
            let base = s[..open].trim();
            if !base.is_empty() {
                return Some((base, s[open + 1..s.len() - 1].trim()));
            }
        }
    }
    None
}
/// 列表推导解析：elem for vars in iter [if cond]（单层 for）
fn py_list_comp(inner: &str, line: usize) -> Result<Block, String> {
    let for_i = py_find_top_keyword(inner, "for")
        .ok_or_else(|| py_err(line, "列表推导缺少 for"))?;
    let elem = inner[..for_i].trim();
    let rest = inner[for_i + 3..].trim();
    let in_i = py_find_top_keyword(rest, "in")
        .ok_or_else(|| py_err(line, "列表推导缺少 in"))?;
    let vars = rest[..in_i].trim();
    let after = rest[in_i + 2..].trim();
    if vars.is_empty() || !split_args(vars).iter()
        .all(|v| py_is_ident(v.trim())) {
        return Err(py_err(line, &format!("推导变量「{vars}」不合法")));
    }
    if py_find_top_keyword(after, "for").is_some() {
        return Err(py_err(line, "多层列表推导暂不支持，请拆成循环"));
    }
    let (iter, cond) = match py_find_top_keyword(after, "if") {
        Some(i) => (after[..i].trim(), Some(after[i + 2..].trim())),
        None => (after, None),
    };
    let mut b = Block::new("list_comp", "列表推导", [175,82,222], elem);
    b.left_text = vars.to_string();
    b.right_text = iter.to_string();
    b.input = Some(Box::new(py_expr(elem, line)?));
    b.input2 = Some(Box::new(py_expr(iter, line)?));
    if let Some(cond) = cond {
        // 条件可为布尔变量/元素真值：非比较式包一层 bool() 语义
        b.body = Some(Box::new(match py_expr(cond, line)? {
            c if c.is_bool_expr() => c,
            c => {
                let mut w = Block::new("py_convert", "bool",
                                       [255,159,10], "bool");
                w.left_text = cond.to_string();
                w.input = Some(Box::new(c));
                w
            }
        }));
    }
    Ok(b)
}
/// f-string 解析：f"文本{表达式}文本" -> 文本连接链
fn py_fstring(s: &str, line: usize) -> Result<Option<Block>, String> {
    let Some(rest) = s.strip_prefix('f').or_else(|| s.strip_prefix('F'))
    else { return Ok(None) };
    if rest.len() < 2 || !((rest.starts_with('"') && rest.ends_with('"'))
        || (rest.starts_with('\'') && rest.ends_with('\''))) {
        return Ok(None);
    }
    let inner = &rest[1..rest.len() - 1];
    let mut parts: Vec<Block> = Vec::new();
    let mut cur = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => { chars.next(); cur.push('{'); }
            '}' if chars.peek() == Some(&'}') => { chars.next(); cur.push('}'); }
            '{' => {
                if !cur.is_empty() {
                    parts.push(Block::new("text", "文本", [175,82,222], &cur));
                    cur.clear();
                }
                let mut expr = String::new();
                let mut depth = 1i32;
                for c2 in chars.by_ref() {
                    match c2 {
                        '{' => { depth += 1; expr.push(c2); }
                        '}' => { depth -= 1; if depth == 0 { break; } expr.push(c2); }
                        _ => expr.push(c2),
                    }
                }
                if depth != 0 {
                    return Err(py_err(line, "f-string 花括号不配对"));
                }
                // 格式规格 {x:.2f} / {x:>8} / {x!r}
                let (expr, spec) = match py_find_top_char(&expr, ':') {
                    Some(ci) => (expr[..ci].trim()
                        .trim_end_matches("!r").trim_end_matches("!s")
                        .trim_end_matches('=').to_string(),
                        Some(expr[ci + 1..].trim().to_string())),
                    None => (expr.trim().trim_end_matches("!r")
                        .trim_end_matches("!s")
                        .trim_end_matches('=').to_string(), None),
                };
                let inner_b = py_expr(&expr, line)?;
                parts.push(match spec {
                    Some(spec) if !spec.is_empty() => {
                        let mut b = Block::new("py_convert", "format",
                                               [175,82,222], "format");
                        b.left_text = expr.clone();
                        b.right_text = format!("\"{spec}\"");
                        b.input = Some(Box::new(inner_b));
                        b
                    }
                    _ => inner_b,
                });
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() || parts.is_empty() {
        parts.push(Block::new("text", "文本", [175,82,222], &cur));
    }
    let mut iter = parts.into_iter();
    let mut acc = iter.next().unwrap();
    for part in iter {
        let mut join = Block::new("text_join", "连接", [175,82,222], "");
        join.left_text = acc.expr_text();
        join.right_text = part.expr_text();
        join.input = Some(Box::new(acc));
        join.input2 = Some(Box::new(part));
        acc = join;
    }
    Ok(Some(acc))
}
/// 解析表达式为可嵌入的表达式积木；不支持的写法报错（带行号）
/// Python 内置函数名全表（callable 判定/语句分发共用）
fn is_builtin_name(name: &str) -> bool {
    matches!(name, "abs" | "aiter" | "all" | "anext" | "any" | "ascii"
        | "bin" | "bool" | "breakpoint" | "bytearray" | "bytes"
        | "callable" | "chr" | "classmethod" | "compile" | "complex"
        | "delattr" | "dict" | "dir" | "divmod" | "enumerate" | "eval"
        | "exec" | "filter" | "float" | "format" | "frozenset"
        | "getattr" | "globals" | "hasattr" | "hash" | "help" | "hex"
        | "id" | "input" | "int" | "isinstance" | "issubclass" | "iter"
        | "len" | "list" | "locals" | "map" | "max" | "memoryview"
        | "min" | "next" | "object" | "oct" | "open" | "ord" | "pow"
        | "print" | "property" | "range" | "repr" | "reversed"
        | "round" | "set" | "setattr" | "slice" | "sorted"
        | "staticmethod" | "str" | "sum" | "super" | "tuple" | "type"
        | "vars" | "zip" | "__import__"
        // copy 库常用（deepcopy 报错修复：模块 id/deep_copy 未定义）
        | "deepcopy" | "deep_copy" | "copy")
}

fn py_expr(src: &str, line: usize) -> Result<Block, String> {
    // 元组字面量 (1, 2) / (1,) / ()：外层括号包住整段且内含顶层逗号
    let raw = src.trim();
    if raw.starts_with('(') && raw.ends_with(')') && raw.len() >= 2 {
        let inner = py_strip_parens(&raw[1..raw.len() - 1]);
        let whole = py_strip_parens(raw) != raw
            || inner.trim().is_empty();
        if whole && (inner.trim().is_empty()
            || py_find_top_char(inner, ',').is_some()) {
            for part in split_args(inner) {
                py_expr(&part, line)?;
            }
            return Ok(Block::new("tuple_create", "元组",
                                 [175,82,222], inner.trim()));
        }
    }
    let s = py_strip_parens(src);
    if s.is_empty() { return Err(py_err(line, "表达式为空")); }
    if s.parse::<f64>().is_ok() {
        return Ok(Block::new("math_number", "数字", [48,209,88], s));
    }
    if s.contains("lambda") {
        return Err(py_err(line, "lambda 暂不支持，请改成 def 函数"));
    }
    // 三元表达式 a if cond else b（优先级最低）
    if let Some(i) = py_find_top_keyword(s, "if") {
        if let Some(j) = py_find_top_keyword(&s[i + 2..], "else") {
            let (a, cond, b) = (s[..i].trim(), s[i + 2..i + 2 + j].trim(),
                                 s[i + 2 + j + 4..].trim());
            if !a.is_empty() && !cond.is_empty() && !b.is_empty() {
                let mut blk = Block::new("py_ternary", "三元", [255,159,10], a);
                blk.left_text = cond.to_string();
                blk.right_text = b.to_string();
                blk.input = Some(Box::new(py_expr(a, line)?));
                blk.input2 = Some(Box::new(py_expr(b, line)?));
                blk.body = Some(Box::new(match py_expr(cond, line)? {
                    c if c.is_bool_expr() => c,
                    c => {
                        let mut w = Block::new("py_convert", "bool",
                                               [255,159,10], "bool");
                        w.left_text = cond.to_string();
                        w.input = Some(Box::new(c));
                        w
                    }
                }));
                return Ok(blk);
            }
        }
    }
    // 生成器表达式 (x for x in y)（外层括号已被剥掉）
    if py_find_top_keyword(s, "for").is_some()
        && !s.starts_with('[') {
        return py_list_comp(s, line);
    }
    // 逻辑或/与（优先级最低）
    for (kw, op) in [("or", "或"), ("and", "与")] {
        if let Some(i) = py_find_top_keyword(s, kw) {
            return py_binary("logic_op", "与或", [255,159,10], op,
                             &s[..i], &s[i + kw.len()..], line);
        }
    }
    if let Some(rest) = s.strip_prefix("not ") {
        let mut b = Block::new("logic_not", "非", [255,159,10], "");
        b.left_text = rest.trim().to_string();
        b.input = Some(Box::new(py_expr(rest, line)?));
        return Ok(b);
    }
    // 成员/身份比较 in / not in / is / is not
    for (kw, op) in [("not in", "not in"), ("in", "in"),
                     ("is not", "is not"), ("is", "is")] {
        // 多词关键词逐词定位：先找首词再核对后续
        let first = kw.split(' ').next().unwrap();
        let mut search_from = 0usize;
        while let Some(rel) = py_find_top_keyword(&s[search_from..], first) {
            let i = search_from + rel;
            if s[i..].starts_with(kw) {
                let after = &s[i + kw.len()..];
                if after.is_empty() || after.starts_with(char::is_whitespace) {
                    return py_binary("compare", "比较", [48,209,88], op,
                                     &s[..i], after, line);
                }
            }
            search_from = i + first.len();
            if search_from >= s.len() { break; }
        }
    }
    // 比较（支持链式 a < b < c -> a<b 与 b<c）
    if let Some((i, op)) = py_find_top_op(s,
        &["==", "!=", "<=", ">=", "<", ">"], false) {
        let right = &s[i + op.len()..];
        if let Some((j, op2)) = py_find_top_op(right,
            &["==", "!=", "<=", ">=", "<", ">"], false) {
            let mid = right[..j].trim();
            let left_cmp = py_binary("compare", "比较", [48,209,88], op,
                                     &s[..i], mid, line)?;
            let right_cmp = py_binary("compare", "比较", [48,209,88], op2,
                                      mid, &right[j + op2.len()..], line)?;
            let mut both = Block::new("logic_op", "与或", [255,159,10], "与");
            both.left_text = left_cmp.expr_text();
            both.right_text = right_cmp.expr_text();
            both.input = Some(Box::new(left_cmp));
            both.input2 = Some(Box::new(right_cmp));
            return Ok(both);
        }
        return py_binary("compare", "比较", [48,209,88], op,
                         &s[..i], right, line);
    }
    // 位运算（优先级低于加减、高于比较的近似处理）
    for ops in [&["|"][..], &["^"][..], &["&"][..], &["<<", ">>"][..]] {
        if let Some((i, op)) = py_find_top_op(s, ops, true) {
            return py_binary("math_arith", "运算", [48,209,88], op,
                             &s[..i], &s[i + op.len()..], line);
        }
    }
    // 加减 / 乘除取模整除
    for ops in [&["+", "-"][..], &["//", "*", "/", "%"][..]] {
        if let Some((i, op)) = py_find_top_op(s, ops, true) {
            return py_binary("math_arith", "运算", [48,209,88], op,
                             &s[..i], &s[i + op.len()..], line);
        }
    }
    // 幂运算 **（右结合，优先级最高）
    if let Some((i, op)) = py_find_top_op(s, &["**"], false) {
        return py_binary("math_arith", "运算", [48,209,88], op,
                         &s[..i], &s[i + op.len()..], line);
    }
    // 一元负号
    if let Some(rest) = s.strip_prefix('-') {
        let rest = rest.trim();
        if rest.parse::<f64>().is_ok() {
            return Ok(Block::new("math_number", "数字", [48,209,88], s));
        }
        return py_binary("math_arith", "运算", [48,209,88], "-",
                         "0", rest, line);
    }
    if let Some(rest) = s.strip_prefix('+') {
        return py_expr(rest, line);
    }
    // 字面量
    if s.parse::<f64>().is_ok() {
        return Ok(Block::new("math_number", "数字", [48,209,88], s));
    }
    if s == "True" || s == "False" {
        return Ok(Block::new("logic_bool", "真假", [255,159,10],
                             if s == "True" { "真" } else { "假" }));
    }
    if let Some(b) = py_fstring(s, line)? {
        return Ok(b);
    }
    if let Some(inner) = py_triple_string_content(s) {
        let decoded = inner.replace("\\n", "\n").replace("\\t", "\t")
            .replace("\\r", "\r").replace("\\\\", "\\");
        return Ok(Block::new("text", "文本", [175,82,222], &decoded));
    }
    if s.len() >= 2 && ((s.starts_with('"') && s.ends_with('"'))
        || (s.starts_with('\'') && s.ends_with('\''))) {
        let inner = &s[1..s.len() - 1];
        let decoded = inner.replace("\\n", "\n").replace("\\t", "\t")
            .replace("\\r", "\r").replace("\\\\", "\\")
            .replace("\\\"", "\"").replace("\\'", "'");
        return Ok(Block::new("text", "文本", [175,82,222], &decoded));
    }
    if s.starts_with('[') && s.ends_with(']') {
        let inner = &s[1..s.len() - 1];
        if py_find_top_keyword(inner, "for").is_some() {
            return py_list_comp(inner, line);
        }
        for part in split_args(inner) {
            let part = part.trim().strip_prefix('*')
                .map(|x| x.trim().to_string())
                .unwrap_or_else(|| part.trim().to_string());
            py_expr(&part, line)?; // 元素可为任意表达式/嵌套列表/星号展开
        }
        return Ok(Block::new("list_create", "列表", [175,82,222], inner.trim()));
    }
    // 下标/切片 base[idx]、base[a:b:c]（base 可为变量/调用/列表/文本）
    if let Some((base, inside)) = py_bracket_parts(s) {
        if py_find_top_char(inside, ':').is_some() {
            // 切片界限逐个校验可解析
            for part in inside.split(':') {
                if !part.trim().is_empty() { py_expr(part, line)?; }
            }
            let mut b = Block::new("list_slice", "切片", [175,82,222], inside);
            b.left_text = base.to_string();
            b.input = Some(Box::new(py_expr(base, line)?));
            return Ok(b);
        }
        let mut b = Block::new("list_get", "取项", [175,82,222], "py");
        b.left_text = base.to_string();
        b.right_text = inside.to_string();
        b.input = Some(Box::new(py_expr(base, line)?));
        b.input2 = Some(Box::new(py_expr(inside, line)?));
        return Ok(b);
    }
    if s == "None" {
        return Ok(Block::new("py_none", "None", [175,82,222], ""));
    }
    // 海象运算符 (x := expr)
    if let Some(i) = s.find(":=") {
        let (name, expr) = (s[..i].trim(), s[i + 2..].trim());
        if py_is_ident(name) {
            let mut b = Block::var_block("py_walrus", format!("{name} :="),
                                         [255,55,95], expr, name);
            b.input = Some(Box::new(py_expr(expr, line)?));
            return Ok(b);
        }
    }
    if s.starts_with('{') && s.ends_with('}') {
        let inner = s[1..s.len() - 1].trim();
        if inner.is_empty() {
            return Ok(Block::new("dict_create", "字典", [175,82,222], ""));
        }
        if py_find_top_keyword(inner, "for").is_some() {
            // 字典推导 {k: v for ...} / 集合推导 {x for ...}（按列表）
            let for_i = py_find_top_keyword(inner, "for").unwrap();
            let elem = inner[..for_i].trim();
            if py_find_top_char(elem, ':').is_some() {
                let rest = inner[for_i + 3..].trim();
                let in_i = py_find_top_keyword(rest, "in")
                    .ok_or_else(|| py_err(line, "字典推导缺少 in"))?;
                let vars = rest[..in_i].trim();
                let after = rest[in_i + 2..].trim();
                let (iter, cond) = match py_find_top_keyword(after, "if") {
                    Some(i) => (after[..i].trim(), Some(after[i + 2..].trim())),
                    None => (after, None),
                };
                let colon = py_find_top_char(elem, ':').unwrap();
                py_expr(elem[..colon].trim(), line)?;
                py_expr(elem[colon + 1..].trim(), line)?;
                let mut b = Block::new("dict_comp", "字典推导",
                                       [175,82,222], elem);
                b.left_text = vars.to_string();
                b.right_text = iter.to_string();
                b.input2 = Some(Box::new(py_expr(iter, line)?));
                if let Some(cond) = cond {
                    b.body = Some(Box::new(py_expr(cond, line)?));
                }
                return Ok(b);
            }
            // 集合推导 {x for ...}：列表推导后去重成集合
            let comp = py_list_comp(inner, line)?;
            let mut b = Block::new("py_convert", "set", [175,82,222], "set");
            b.left_text = format!("[{inner}]");
            b.input = Some(Box::new(comp));
            return Ok(b);
        }
        if py_find_top_char(inner, ':').is_some()
            || inner.trim_start().starts_with("**") {
            for part in split_args(inner) {
                if let Some(star) = part.trim().strip_prefix("**") {
                    py_expr(star.trim(), line)?;
                    continue;
                }
                let colon = py_find_top_char(&part, ':')
                    .ok_or_else(|| py_err(line, "字典项缺少冒号"))?;
                py_expr(part[..colon].trim(), line)?;
                py_expr(part[colon + 1..].trim(), line)?;
            }
            return Ok(Block::new("dict_create", "字典", [175,82,222], inner));
        }
        // 集合字面量 {1, 2, 3}：按去重列表处理
        for part in split_args(inner) { py_expr(&part, line)?; }
        let mut b = Block::new("py_convert", "set", [175,82,222], "set");
        b.left_text = format!("[{inner}]");
        b.input = Some(Box::new(py_expr(&format!("[{inner}]"), line)?));
        return Ok(b);
    }
    // 函数调用：仅 len/abs/round
    for (fname, kind, label, colour, value) in [
        ("len", "list_len", "长度", [175,82,222], ""),
        ("abs", "math_func", "数学函数", [48,209,88], "绝对值"),
        ("round", "math_round", "四舍五入", [48,209,88], ""),
    ] {
        if let Some(rest) = s.strip_prefix(fname) {
            let rest = rest.trim_start();
            if rest.starts_with('(') && rest.ends_with(')') {
                let arg = &rest[1..rest.len() - 1];
                if split_args(arg).len() != 1 {
                    return Err(py_err(line, &format!("{fname} 只支持单参数")));
                }
                let mut b = Block::new(kind, label, colour, value);
                b.left_text = arg.trim().to_string();
                b.input = Some(Box::new(py_expr(arg, line)?));
                return Ok(b);
            }
        }
    }
    // range(a,b) 表达式 -> 范围块（右开转含尾）；带步长用 py_range
    if let Some(args) = py_call_args(s, "range") {
        if args.len() == 3 && args[2].trim() != "1" {
            for a in &args { py_expr(a, line)?; }
            return Ok(Block::new("py_range", "范围", [48,209,88],
                                 &args.join(", ")));
        }
        let (start, end) = match args.len() {
            1 => ("0".to_string(), args[0].clone()),
            2 => (args[0].clone(), args[1].clone()),
            3 => (args[0].clone(), args[1].clone()),
            _ => return Err(py_err(line, "range 只支持 1~3 个参数")),
        };
        let mut b = Block::new("range", "范围", [48,209,88], "");
        b.left_text = start.clone();
        b.right_text = format!("{end} - 1");
        b.input = Some(Box::new(py_expr(&start, line)?));
        b.input2 = Some(Box::new(py_binary(
            "math_arith", "运算", [48,209,88], "-", &end, "1", line)?));
        return Ok(b);
    }
    if let Some(args) = py_call_args(s, "input") {
        if args.len() > 1 {
            return Err(py_err(line, "input 只支持单参数提示"));
        }
        let prompt = args.first().map(|a| {
            let a = a.trim();
            if a.len() >= 2 && ((a.starts_with('"') && a.ends_with('"'))
                || (a.starts_with('\'') && a.ends_with('\''))) {
                a[1..a.len() - 1].to_string()
            } else { a.to_string() }
        }).unwrap_or_default();
        return Ok(Block::new("input", "输入", [175,82,222], &prompt));
    }
    // map(func, iter) / filter(func, iter)
    for fname in ["map", "filter"] {
        if let Some(args) = py_call_args(s, fname) {
            if args.len() != 2 || !py_is_ident(args[0].trim()) {
                return Err(py_err(line, &format!(
                    "{fname} 只支持「{fname}(函数名, 列表)」，lambda 请先改成 def")));
            }
            let mut b = Block::new("py_map", fname, [175,82,222],
                                   args[0].trim());
            b.right_text = args[1].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[1], line)?));
            return Ok(b);
        }
    }
    // round(x, n) 双参数
    if let Some(args) = py_call_args(s, "round") {
        if args.len() == 2 {
            let mut b = Block::new("py_method", "round", [48,209,88], "round2");
            b.left_text = args[0].trim().to_string();
            b.right_text = args[1].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            py_expr(&args[1], line)?;
            return Ok(b);
        }
    }
    if let Some(args) = py_call_args(s, "sqrt") {
        if args.len() == 1 {
            let mut b = Block::new("math_func", "数学函数", [48,209,88], "平方根");
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
    }
    // enumerate(iter[, start]) / zip(a, b)
    if let Some(args) = py_call_args(s, "enumerate") {
        if args.is_empty() || args.len() > 2 {
            return Err(py_err(line, "enumerate 只支持 1~2 个参数"));
        }
        let mut b = Block::new("enumerate", "枚举", [175,82,222],
                               args.get(1).map(|a| a.trim()).unwrap_or(""));
        b.left_text = args[0].trim().to_string();
        b.input = Some(Box::new(py_expr(&args[0], line)?));
        if args.len() == 2 { py_expr(&args[1], line)?; }
        return Ok(b);
    }
    if let Some(args) = py_call_args(s, "zip") {
        if args.is_empty() {
            return Err(py_err(line, "zip 至少需要 1 个参数"));
        }
        for a in &args { py_expr(a, line)?; }
        return Ok(Block::new("py_zip", "zip", [175,82,222],
                             &args.join(", ")));
    }
    // 类型转换 int/float/str/bool/list/tuple/set（含零参默认值）
    for fname in ["int", "float", "str", "bool", "list", "tuple", "set"] {
        if let Some(args) = py_call_args(s, fname) {
            if args.len() > 1 {
                return Err(py_err(line, &format!("{fname} 只支持单参数")));
            }
            let arg = if args.is_empty() {
                match fname {
                    "int" => "0", "float" => "0.0", "str" => "\"\"",
                    "bool" => "False", "tuple" => "()", _ => "[]",
                }.to_string()
            } else { args[0].clone() };
            let mut b = Block::new("py_convert", fname, [175,82,222], fname);
            b.left_text = arg.trim().to_string();
            b.input = Some(Box::new(py_expr(&arg, line)?));
            return Ok(b);
        }
    }
    // dict() / dict(a=1) / dict(键值对列表)
    if let Some(args) = py_call_args(s, "dict") {
        if args.is_empty() {
            return Ok(Block::new("dict_create", "字典", [175,82,222], ""));
        }
        if args.iter().all(|a| py_find_assign(a, "=")
            .map(|i| py_is_ident(a[..i].trim())).unwrap_or(false)) {
            let inner = args.iter().map(|a| {
                let i = py_find_assign(a, "=").unwrap();
                format!("\"{}\": {}", a[..i].trim(), a[i + 1..].trim())
            }).collect::<Vec<_>>().join(", ");
            for a in &args {
                let i = py_find_assign(a, "=").unwrap();
                py_expr(a[i + 1..].trim(), line)?;
            }
            return Ok(Block::new("dict_create", "字典", [175,82,222], &inner));
        }
        if args.len() == 1 {
            let mut b = Block::new("py_convert", "dict", [175,82,222], "dict");
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
        return Err(py_err(line, "dict 参数写法暂不支持"));
    }
    // chr/ord/bin/hex/oct/type/repr 单参内置
    for fname in ["chr", "ord", "bin", "hex", "oct", "type", "repr"] {
        if let Some(args) = py_call_args(s, fname) {
            if args.len() != 1 {
                return Err(py_err(line, &format!("{fname} 只支持单参数")));
            }
            let mut b = Block::new("py_convert", fname, [175,82,222], fname);
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
    }
    // isinstance(x, int) / format(x, ".2f")
    if let Some(args) = py_call_args(s, "isinstance") {
        if args.len() != 2 {
            return Err(py_err(line, "isinstance 需要 2 个参数"));
        }
        let mut b = Block::new("py_convert", "isinstance", [175,82,222],
                               &format!("isinstance:{}", args[1].trim()));
        b.left_text = args[0].trim().to_string();
        b.input = Some(Box::new(py_expr(&args[0], line)?));
        return Ok(b);
    }
    if let Some(args) = py_call_args(s, "format") {
        if args.is_empty() || args.len() > 2 {
            return Err(py_err(line, "format 需要 1~2 个参数"));
        }
        let mut b = Block::new("py_convert", "format", [175,82,222], "format");
        b.left_text = args[0].trim().to_string();
        b.right_text = args.get(1).map(|a| a.trim().to_string())
            .unwrap_or_default();
        b.input = Some(Box::new(py_expr(&args[0], line)?));
        return Ok(b);
    }
    // 内置聚合 sum/min/max/sorted/reversed/any/all
    for fname in ["sum", "min", "max", "sorted", "reversed", "any", "all"] {
        if let Some(args) = py_call_args(s, fname) {
            // sorted(x, reverse=True) / sum(x, start) 特殊支持
            let mut value = fname.to_string();
            let mut positional: Vec<String> = Vec::new();
            for a in &args {
                let a = a.trim();
                if fname == "sorted" && a.starts_with("reverse=") {
                    if a["reverse=".len()..].trim() == "True" {
                        value = "sorted:rev".into();
                    }
                } else if a.contains('=') && !a.contains("==")
                    && py_find_assign(a, "=")
                        .map(|i| py_is_ident(a[..i].trim()))
                        .unwrap_or(false) {
                    return Err(py_err(line, &format!(
                        "{fname} 关键字参数（如 key=）暂不支持")));
                } else {
                    positional.push(a.to_string());
                }
            }
            let (arg, extra) = if positional.len() == 1 {
                (positional[0].clone(), String::new())
            } else if fname == "sum" && positional.len() == 2 {
                (positional[0].clone(), positional[1].clone())
            } else if matches!(fname, "min" | "max")
                && !positional.is_empty() {
                (format!("[{}]", positional.join(", ")), String::new())
            } else {
                return Err(py_err(line, &format!("{fname} 参数个数不对")));
            };
            let mut b = Block::new("py_builtin", fname, [175,82,222], &value);
            b.left_text = arg.trim().to_string();
            b.right_text = extra;
            b.input = Some(Box::new(py_expr(&arg, line)?));
            return Ok(b);
        }
    }
    // math.xxx / random.randint
    for (call, func) in [("math.sqrt", "平方根"), ("math.floor", "向下取整"),
                         ("math.ceil", "向上取整"), ("math.log10", "常用对数"),
                         ("math.log", "自然对数"), ("math.fabs", "绝对值"),
                         ("math.sin", "正弦"), ("math.cos", "余弦"),
                         ("math.tan", "正切"),
                         // from math import * 后的裸函数名
                         ("sqrt", "平方根"), ("floor", "向下取整"),
                         ("ceil", "向上取整"), ("log10", "常用对数"),
                         ("log", "自然对数"), ("fabs", "绝对值"),
                         ("sin", "正弦"), ("cos", "余弦"), ("tan", "正切")] {
        if let Some(args) = py_call_args(s, call) {
            if args.len() != 1 {
                return Err(py_err(line, &format!("{call} 只支持单参数")));
            }
            let mut b = Block::new("math_func", "数学函数", [48,209,88], func);
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
    }
    for fname in ["random.randint", "randint",
                  "random.uniform", "uniform"] {
        if let Some(args) = py_call_args(s, fname) {
            if args.len() != 2 {
                return Err(py_err(line, &format!("{fname} 需要 2 个参数")));
            }
            return py_binary("random", "随机", [48,209,88], "",
                             &args[0], &args[1], line);
        }
    }
    // math 常量 / json / os / sys / random 常用
    for (name, val) in [("math.pi", "3.141592653589793"),
                        ("math.e", "2.718281828459045"),
                        ("math.tau", "6.283185307179586"),
                        ("pi", "3.141592653589793")] {
        if s == name {
            return Ok(Block::new("math_number", "数字", [48,209,88], val));
        }
    }
    if s == "sys.argv" {
        return Ok(Block::new("list_create", "列表", [175,82,222], ""));
    }
    for (call, kind_val) in [("json.dumps", "json_dumps"),
                             ("json.loads", "json_loads"),
                             ("os.path.exists", "os_exists"),
                             ("random.choice", "random_choice"),
                             ("choice", "random_choice"),
                             ("deque", "list"),
                             ("collections.deque", "list"),
                             ("collections.Counter", "counter"),
                             ("Counter", "counter")] {
        if let Some(args) = py_call_args(s, call) {
            if args.len() != 1 {
                return Err(py_err(line, &format!("{call} 只支持单参数")));
            }
            let mut b = Block::new("py_convert", call, [175,82,222],
                                   kind_val);
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
    }
    if s == "random.random()" || s == "time.time()" {
        let mut b = Block::new("random", "随机", [48,209,88], "");
        b.left_text = "0".into();
        b.right_text = "1".into();
        b.input = Some(Box::new(py_expr("0", line)?));
        b.input2 = Some(Box::new(py_expr("1", line)?));
        return Ok(b);
    }
    if s == "os.listdir()" || s == "os.getcwd()" {
        return Ok(Block::new("py_convert", s, [175,82,222],
                             if s.starts_with("os.listdir") {
                                 "os_listdir"
                             } else { "os_getcwd" }));
    }
    // defaultdict(int) 模拟为空字典；deque 已在上方按 list 处理
    if py_call_args(s, "defaultdict").is_some() {
        return Ok(Block::new("dict_create", "字典", [175,82,222], ""));
    }
    // 通用内置函数 id/deepcopy/getattr/divmod/pow/iter/next/eval/
    // exec/dir/vars/callable/hash/ascii/bytearray/bytes/complex/
    // frozenset/slice/memoryview/issubclass/print 表达式等
    for fname in ["id", "hash", "deepcopy", "deep_copy", "copy",
                  "copy.deepcopy", "copy.copy", "getattr", "hasattr",
                  "setattr", "delattr", "callable", "dir", "vars",
                  "globals", "locals", "divmod", "pow", "ascii",
                  "bytearray", "bytes", "memoryview", "complex",
                  "frozenset", "slice", "iter", "next", "eval", "exec",
                  "compile", "help", "breakpoint", "issubclass",
                  "staticmethod", "classmethod", "property", "print",
                  "object", "__import__", "aiter", "anext"] {
        if let Some(args) = py_call_args(s, fname) {
            for a in &args {
                let a = match py_find_assign(a, "=") {
                    Some(i) if py_is_ident(a[..i].trim()) =>
                        a[i + 1..].trim(),
                    _ => a.trim(),
                };
                // callable/issubclass/staticmethod 的名字参数不求值校验
                if !a.is_empty()
                    && !matches!(fname, "callable" | "issubclass"
                                 | "staticmethod" | "classmethod"
                                 | "property") {
                    py_expr(a, line)?;
                }
            }
            let mut b = Block::new("py_call", fname, [175,82,222],
                                   fname);
            b.left_text = args.join(", ");
            return Ok(b);
        }
    }
    // 常见库模块调用模拟：np.array(x)/plt.figure()/datetime.now() 等
    // 试运行返回首参（无参返回 None），生成代码原样保留调用
    if s.ends_with(')') {
        if let Some(open) = s.find('(') {
            let call = s[..open].trim();
            let root = call.split('.').next().unwrap_or("");
            if call.contains('.')
                && (py_is_common_module(root)
                    || matches!(root, "np" | "pd" | "plt" | "date"
                                | "datetime" | "turtle" | "screen"))
                && call.split('.').all(py_is_ident) {
                let args = py_call_args(s, call).unwrap_or_default();
                for a in &args {
                    let a = match py_find_assign(a, "=") {
                        Some(i) if py_is_ident(a[..i].trim()) =>
                            a[i + 1..].trim(),
                        _ => a.trim(),
                    };
                    if !a.is_empty() { py_expr(a, line)?; }
                }
                let mut b = Block::new("py_convert", call, [175,82,222],
                                       &format!("sim:{call}"));
                b.left_text = args.join(", ");
                if let Some(first) = args.first() {
                    let first = match py_find_assign(first, "=") {
                        Some(i) if py_is_ident(first[..i].trim()) =>
                            first[i + 1..].trim(),
                        _ => first.trim(),
                    };
                    if !first.is_empty() {
                        b.input = Some(Box::new(py_expr(first, line)?));
                    }
                }
                return Ok(b);
            }
        }
    }
    // 方法调用 base.method(args)：列表/文本/字典常见方法，支持链式
    if s.ends_with(')') {
        // 找最后一个顶层点，使其后是完整 method(args)
        let mut dots = Vec::new();
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, c) in s.char_indices() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    '.' if depth == 0 => dots.push(i),
                    _ => {}
                },
            }
        }
        for dot in dots.into_iter().rev() {
            let (base, rest) = (s[..dot].trim(), s[dot + 1..].trim());
            if base.is_empty() || base.parse::<f64>().is_ok() { continue; }
            let Some(open) = rest.find('(') else { continue };
            let method = rest[..open].trim();
            if !py_is_ident(method) { continue; }
            if let Some(args) = py_call_args(rest, method) {
                for a in &args {
                    let a = match py_find_assign(a, "=") {
                        Some(i) if py_is_ident(a[..i].trim()) =>
                            a[i + 1..].trim(),
                        _ => a.trim(),
                    };
                    py_expr(a, line)?;
                }
                let mut b = Block::new("py_method", method,
                                       [175,82,222], method);
                b.left_text = base.to_string();
                b.right_text = args.join(", ");
                b.input = Some(Box::new(py_expr(base, line)?));
                return Ok(b);
            }
        }
    }
    // 属性读取 base.attr（self.x/obj.name/a.b.c/items[0].x）
    if !s.ends_with(')') {
        if let Some(dot) = s.rfind('.') {
            let (base, attr) = (s[..dot].trim(), s[dot + 1..].trim());
            if py_is_ident(attr) && !base.is_empty()
                && base.parse::<f64>().is_err()
                && !matches!(base, "math" | "random" | "os" | "sys"
                             | "time" | "json") {
                if let Ok(base_block) = py_expr(base, line) {
                    let mut b = Block::new("attr_get", attr,
                                           [255,55,95], attr);
                    b.left_text = base.to_string();
                    b.input = Some(Box::new(base_block));
                    return Ok(b);
                }
            }
        }
    }
    // open(path[, mode]) 文件（试运行虚拟文件）
    if let Some(args) = py_call_args(s, "open") {
        if args.is_empty() || args.len() > 2 {
            return Err(py_err(line, "open 需要文件名和可选模式"));
        }
        for a in &args { py_expr(a, line)?; }
        return Ok(Block::new("py_open", "打开文件", [175,82,222],
                             &args.join(", ")));
    }
    // 普通函数调用 -> 模块调用表达式（未定义时试运行真报错）
    if s.ends_with(')') {
        if let Some(open) = s.find('(') {
            let fname = s[..open].trim();
            if py_is_ident(fname) {
                if let Some(args) = py_call_args(s, fname) {
                    for a in &args {
                        let a = match py_find_assign(a, "=") {
                            Some(i) if py_is_ident(a[..i].trim()) =>
                                a[i + 1..].trim(),
                            _ => a.trim(),
                        };
                        py_expr(a, line)?;
                    }
                    let mut b = Block::var_block(
                        "module_call_expr", format!("调用 {fname}"),
                        [0,168,150], "", fname);
                    b.left_text = args.join(", ");
                    if args.len() == 1
                        && py_find_assign(&args[0], "=").is_none() {
                        b.input = Some(Box::new(py_expr(&args[0], line)?));
                    }
                    return Ok(b);
                }
            }
        }
    }
    if py_is_ident(s) {
        return Ok(Block::var_block("var_get", format!("变量 {s}"),
                                   [255,55,95], "", s));
    }
    Err(py_err(line, &format!("表达式「{s}」暂不支持")))
}

/// 给语句块参数槽填表达式（文本 + 嵌入表达式块，试运行真求值）
fn py_set_param(block: &mut Block, expr: &str, line: usize)
    -> Result<(), String> {
    // list_set 的 value 存下标/键、list_method 的 value 存方法名，
    // 不能被参数文本覆盖（否则 d['self']=d 把 d 当键、
    // copy.extend(生成器) 方法名丢失）；参数只进 input 槽
    if !matches!(block.kind.as_str(), "list_set" | "list_method") {
        block.value = expr.trim().to_string();
    }
    block.input = Some(Box::new(py_expr(expr, line)?));
    Ok(())
}

fn py_chain(blocks: Vec<Block>) -> Option<Block> {
    let mut iter = blocks.into_iter().rev();
    let mut chain: Option<Block> = None;
    for mut b in iter.by_ref() {
        // b 本身可能是链（交换/多赋值脱糖）：把后续链接到其尾部，不覆盖
        let mut tail = &mut b;
        while tail.next.is_some() {
            tail = tail.next.as_mut().unwrap();
        }
        tail.next = chain.map(Box::new);
        chain = Some(b);
    }
    chain
}

/// 解析缩进块体：消费 indent 大于 parent 的行，返回积木链
fn py_parse_body(lines: &[PyLine], idx: &mut usize, parent_indent: usize,
                 vars: &mut Vec<String>, modules: &mut Vec<String>)
    -> Result<Option<Block>, String> {
    let Some(first) = lines.get(*idx) else {
        return Err("代码块为空：冒号下一行需要缩进的语句".into());
    };
    if first.indent <= parent_indent {
        return Err(py_err(first.no, "代码块为空：冒号下一行需要缩进"));
    }
    let indent = first.indent;
    let mut blocks = Vec::new();
    while *idx < lines.len() && lines[*idx].indent == indent {
        if let Some(b) = py_parse_stmt(lines, idx, vars, modules)? {
            blocks.push(b);
        }
    }
    if *idx < lines.len() && lines[*idx].indent > indent {
        return Err(py_err(lines[*idx].no, "缩进不一致"));
    }
    Ok(py_chain(blocks))
}


/// 单个目标构造赋值块：变量/下标/切片/嵌套下标（脱糖临时变量）
fn py_make_assign(target: &str, rhs: &str, no: usize,
                  vars: &mut Vec<String>) -> Result<Block, String> {
    let target = target.trim()
        .trim_matches(|c| c == '(' || c == ')').trim();
    if py_is_ident(target) {
        if !vars.contains(&target.to_string()) {
            vars.push(target.to_string());
        }
        let mut b = Block::var_block("var_set", format!("设 {target} 为"),
                                     [255,55,95], "", target);
        py_set_param(&mut b, rhs, no)?;
        return Ok(b);
    }
    // 属性赋值 obj.x / self.x / a.b.c / items[0].x
    if let Some(dot) = target.rfind('.') {
        let (base, attr) = (target[..dot].trim(),
                            target[dot + 1..].trim());
        if py_is_ident(attr) && !base.is_empty()
            && base.parse::<f64>().is_err() {
            // base 须是合法表达式（变量/属性链/下标链）
            py_expr(base, no)?;
            let root = base.split(|c| c == '.' || c == '[')
                .next().unwrap_or("").trim();
            if py_is_ident(root) && !vars.contains(&root.to_string()) {
                vars.push(root.to_string());
            }
            let mut b = Block::var_block("attr_set",
                format!("设 {base}.{attr} 为"), [255,55,95], "", attr);
            b.left_text = base.to_string();
            py_set_param(&mut b, rhs, no)?;
            return Ok(b);
        }
    }
    if let Some((base, inside)) = py_bracket_parts(target) {
        if py_find_top_char(inside, ':').is_some() {
            for part in inside.split(':') {
                if !part.trim().is_empty() { py_expr(part, no)?; }
            }
        } else {
            py_expr(inside, no)?;
        }
        if py_is_ident(base) {
            if !vars.contains(&base.to_string()) {
                vars.push(base.to_string());
            }
            let mut b = Block::new("list_set", "下标赋值",
                                   [175,82,222], inside);
            b.left_text = base.to_string();
            py_set_param(&mut b, rhs, no)?;
            return Ok(b);
        }
        // 嵌套下标 arr[i][j] = v：临时变量取出内层、改完写回
        if py_bracket_parts(base).is_some() {
            let tmp = "__nested".to_string();
            if !vars.contains(&tmp) { vars.push(tmp.clone()); }
            let mut get = Block::var_block("var_set",
                format!("设 {tmp} 为"), [255,55,95], "", &tmp);
            py_set_param(&mut get, base, no)?;
            let set_inner = py_make_assign(
                &format!("{tmp}[{inside}]"), rhs, no, vars)?;
            let write_back = py_make_assign(base, &tmp, no, vars)?;
            return Ok(py_chain(vec![get, set_inner, write_back])
                .unwrap());
        }
    }
    Err(py_err(no, &format!(
        "赋值目标「{target}」暂不支持（支持变量/属性/列表[下标]/列表[切片]/解包）")))
}
/// 三引号字符串整体判定："""...""" / '''...'''（可带 r 前缀，
/// 内容可跨行）。整段恰为一个三引号字符串才返回内容，
/// """a""" + "b" 这类拼接不算文档字符串语句。
fn py_triple_string_content(t: &str) -> Option<String> {
    let t = t.trim();
    let body = t.strip_prefix('r').or_else(|| t.strip_prefix('R'))
        .unwrap_or(t);
    for delim in ["\"\"\"", "'''"] {
        if body.len() >= 6 && body.starts_with(delim)
            && body.ends_with(delim) {
            let inner = &body[3..body.len() - 3];
            if !inner.contains(delim) {
                return Some(inner.to_string());
            }
            return None;
        }
    }
    None
}

/// 行内未闭合三引号的定界符：行首（文档字符串）或 =/括号/逗号后
/// （赋值/参数里的多行字符串）出现三引号且本行无闭合时返回。
/// 单引号字符串里含三引号这类不触发，避免误吞后续行。
fn py_unclosed_triple(text: &str) -> Option<&'static str> {
    for delim in ["\"\"\"", "'''"] {
        let mut from = 0usize;
        while let Some(rel) = text[from..].find(delim) {
            let i = from + rel;
            let before = text[..i].trim_end();
            let head_ok = before.is_empty()
                || matches!(before, "r" | "R" | "f" | "F")
                || before.ends_with(['=', '(', '[', '{', ',', ':'])
                || before.ends_with("return");
            if head_ok {
                return if text[i + 3..].contains(delim) {
                    None
                } else {
                    Some(delim)
                };
            }
            from = i + 3;
        }
    }
    None
}

/// 常见库根模块：标准库 + 学生/机器人常用第三方与 MicroPython 库。
/// import 这些库无操作转注释积木（生成代码原样保留 import 行），
/// 常用调用在试运行时模拟；未知库仍报行号拒绝，不假装支持。
const PY_COMMON_MODULES: &[&str] = &[
    "math", "time", "random", "os", "sys", "json", "re", "collections",
    "datetime", "itertools", "functools", "heapq", "bisect", "string",
    "statistics", "typing", "pathlib", "io", "copy", "operator", "array",
    "queue", "threading", "calendar", "decimal", "fractions", "hashlib",
    "base64", "urllib", "csv", "sqlite3", "tkinter", "turtle", "pygame",
    "numpy", "pandas", "matplotlib", "requests", "cv2", "PIL", "sklearn",
    "scipy", "sympy", "flask", "serial", "machine", "utime", "urandom",
    "micropython", "esp32", "network", "bluetooth", "robot",
];

fn py_is_common_module(root: &str) -> bool {
    PY_COMMON_MODULES.contains(&root)
}

/// import 语句判定：import a, b.c as d / from a.b import x, y as z / *
/// 根模块在常见库名单内才算支持，返回 true。
fn py_is_supported_import(t: &str) -> bool {
    let valid_path = |p: &str| {
        !p.is_empty() && p.split('.').all(py_is_ident)
    };
    let valid_item = |item: &str| {
        let item = item.trim().trim_matches(|c| c == '(' || c == ')');
        match item.split_once(" as ") {
            Some((path, alias)) => valid_path(path.trim())
                && py_is_ident(alias.trim()),
            None => item == "*" || valid_path(item),
        }
    };
    if let Some(rest) = t.strip_prefix("import ") {
        return rest.split(',').all(|item| {
            let item = item.trim();
            let path = item.split_once(" as ")
                .map(|(p, _)| p.trim()).unwrap_or(item);
            valid_item(item)
                && py_is_common_module(path.split('.').next().unwrap_or(""))
        });
    }
    if let Some(rest) = t.strip_prefix("from ") {
        if let Some((module, names)) = rest.split_once(" import ") {
            let module = module.trim();
            return valid_path(module)
                && py_is_common_module(
                    module.split('.').next().unwrap_or(""))
                && names.split(',').all(valid_item);
        }
    }
    false
}

fn py_parse_stmt(lines: &[PyLine], idx: &mut usize,
                 vars: &mut Vec<String>, modules: &mut Vec<String>)
    -> Result<Option<Block>, String> {
    let line = &lines[*idx];
    let (no, indent, text) = (line.no, line.indent, line.text.clone());
    let t = text.trim();
    *idx += 1;
    if t == "pass" { return Ok(None); }
    if t == "break" {
        return Ok(Some(Block::new("break", "跳出循环", [94,92,230], "")));
    }
    if t == "continue" {
        return Ok(Some(Block::new("continue", "继续", [94,92,230], "")));
    }
    if let Some(comment) = t.strip_prefix('#') {
        return Ok(Some(Block::new("comment", "注释", [255,159,10],
                                  comment.trim())));
    }
    // 文档字符串语句（模块/函数开头三引号，单行或多行）：
    // 转注释积木，内容压成一行，试运行不输出、生成代码为 # 注释
    if let Some(doc) = py_triple_string_content(t) {
        let flat = doc.lines().map(|l| l.trim())
            .filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        return Ok(Some(Block::new("comment", "注释", [255,159,10],
                                  &flat)));
    }
    if t.starts_with('@') {
        return Ok(Some(Block::new("comment", "注释", [255,159,10],
                                  &format!("装饰器 {t}（已忽略）"))));
    }
    // 常见库 import 无操作：转注释积木，生成代码原样保留 import 行；
    // 库的常用调用在试运行时模拟（math/random/json 等真算，
    // 图形/硬件类调用无操作或返回首参）
    if py_is_supported_import(t)
        || t.starts_with("global ") || t.starts_with("nonlocal ") {
        return Ok(Some(Block::new("comment", "注释", [255,159,10], t)));
    }
    for kw in ["import ", "from ", "yield",
               "async ", "await "] {
        if t.starts_with(kw) {
            return Err(py_err(no, &format!("「{}」暂不支持",
                kw.trim())));
        }
    }
    if t == "try:" {
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        let mut except_body: Option<Block> = None;
        let mut else_body: Option<Block> = None;
        let mut finally_body: Option<Block> = None;
        let mut exc = String::new();
        let mut exc_var = String::new();
        // 额外 except 子句以代码文本保存在 right_text（生成时原样输出；
        // 试运行按第一个 except 处理，不区分异常类型）
        let mut extra_except = String::new();
        loop {
            let Some(next) = lines.get(*idx) else { break };
            if next.indent != indent { break; }
            let nt = next.text.trim().to_string();
            if nt.starts_with("except") && nt.ends_with(':') {
                let spec = nt["except".len()..nt.len() - 1].trim().to_string();
                let (ty, var) = match spec.split_once(" as ") {
                    Some((ty, var)) => (ty.trim().to_string(),
                                        var.trim().to_string()),
                    None => (spec.clone(), String::new()),
                };
                if !var.is_empty() && !vars.contains(&var) {
                    vars.push(var.clone());
                }
                *idx += 1;
                let clause_body =
                    py_parse_body(lines, idx, indent, vars, modules)?;
                if except_body.is_none() && extra_except.is_empty() {
                    exc = ty;
                    exc_var = var;
                    except_body = clause_body;
                } else {
                    let head = if var.is_empty() {
                        format!("except {ty}:")
                    } else {
                        format!("except {ty} as {var}:")
                    };
                    extra_except += &format!("{head}\n{}",
                        clause_body.as_ref()
                            .map(|b| b.code(1))
                            .unwrap_or_else(|| "  pass\n".into()));
                }
            } else if nt == "finally:" {
                *idx += 1;
                finally_body = py_parse_body(lines, idx, indent, vars, modules)?;
            } else if nt == "else:" {
                *idx += 1;
                else_body = py_parse_body(lines, idx, indent, vars, modules)?;
            } else { break; }
        }
        if except_body.is_none() && finally_body.is_none() {
            return Err(py_err(no, "try 后面需要 except 或 finally"));
        }
        let mut b = Block::new("py_try", "尝试", [255,159,10], &exc);
        b.left_text = exc_var;
        b.right_text = extra_except;
        b.body = body.map(Box::new);
        b.body2 = except_body.map(Box::new);
        b.input = finally_body.map(Box::new);
        b.input2 = else_body.map(Box::new);
        return Ok(Some(b));
    }
    if t.starts_with("except") || t == "finally:" {
        return Err(py_err(no, "except/finally 必须跟在 try 代码块之后"));
    }
    if let Some(rest) = t.strip_prefix("assert ") {
        let parts = split_args(rest);
        let cond = parts.first().cloned().unwrap_or_default();
        let mut b = Block::new("py_assert", "断言", [255,159,10], "");
        if parts.len() > 1 {
            b.right_text = parts[1].trim().to_string();
            py_expr(&parts[1], no)?;
        }
        py_set_param(&mut b, &cond, no)?;
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("del ") {
        let mut b = Block::new("py_del", "删除", [255,159,10], "");
        b.left_text = rest.trim().to_string();
        return Ok(Some(b));
    }
    if t == "raise" || t.starts_with("raise ") {
        let msg = t["raise".len()..].trim();
        let (ty, inner) = if msg.is_empty() {
            ("Exception".to_string(), "\"重新抛出\"".to_string())
        } else if let Some(open) = msg.find('(') {
            let name = msg[..open].trim();
            if py_is_ident(name) && msg.ends_with(')') {
                (name.to_string(),
                 msg[open + 1..msg.len() - 1].trim().to_string())
            } else {
                ("Exception".to_string(), msg.to_string())
            }
        } else if py_is_ident(msg) {
            (msg.to_string(), "\"\"".to_string())
        } else {
            ("Exception".to_string(), msg.to_string())
        };
        let mut b = Block::new("py_raise", "抛出错误", [255,159,10], "");
        b.left_text = ty;
        py_set_param(&mut b, if inner.is_empty() { "\"\"" } else { &inner },
                     no)?;
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("with ") {
        let head = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "with 行末需要冒号"))?.trim();
        let (expr, var) = match head.rsplit_once(" as ") {
            Some((e, v)) => (e.trim(), v.trim()),
            None => (head, ""),
        };
        if !var.is_empty() && !py_is_ident(var) {
            return Err(py_err(no, &format!("with 变量「{var}」不合法")));
        }
        if !var.is_empty() && !vars.contains(&var.to_string()) {
            vars.push(var.to_string());
        }
        let open_b = py_expr(expr, no)?;
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        let mut b = Block::new("py_with", "打开文件", [175,82,222], head);
        b.left_text = var.to_string();
        b.input = Some(Box::new(open_b));
        b.body = body.map(Box::new);
        return Ok(Some(b));
    }
    // if / elif / else（elif/else 由 if 分支内部消费，单独出现报错）
    if t.starts_with("elif ") || t == "else:" || t.starts_with("else ") {
        return Err(py_err(no, "elif/else 必须跟在 if 代码块之后"));
    }
    if let Some(rest) = t.strip_prefix("if ") {
        let cond = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "if 行末需要冒号"))?.trim();
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        // 收集 elif/else 链
        let mut else_body: Option<Block> = None;
        let mut has_else = false;
        loop {
            let Some(next) = lines.get(*idx) else { break };
            if next.indent != indent { break; }
            let nt = next.text.trim().to_string();
            if let Some(erest) = nt.strip_prefix("elif ") {
                let econd = erest.strip_suffix(':')
                    .ok_or_else(|| py_err(next.no, "elif 行末需要冒号"))?
                    .trim().to_string();
                let eno = next.no;
                *idx += 1;
                let ebody = py_parse_body(lines, idx, indent, vars, modules)?;
                let mut elif = Block::new("elif", "否则如果", [255,159,10], "");
                py_set_param(&mut elif, &econd, eno)?;
                elif.body = ebody.map(Box::new);
                // 后续 elif/else 挂到本 elif 的否则腔（递归收集在下方完成）
                let tail = py_parse_else_tail(lines, idx, indent, vars, modules)?;
                if tail.is_some() { elif.body2 = tail.map(Box::new); }
                else_body = Some(elif);
                has_else = true;
                break;
            } else if nt == "else:" {
                *idx += 1;
                else_body = py_parse_body(lines, idx, indent, vars, modules)?;
                has_else = true;
                break;
            } else { break; }
        }
        let mut b = Block::new(if has_else { "if_else" } else { "if" },
                               if has_else { "如果否则" } else { "如果" },
                               [255,159,10], "");
        py_set_param(&mut b, cond, no)?;
        b.body = body.map(Box::new);
        b.body2 = else_body.map(Box::new);
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("while ") {
        let cond = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "while 行末需要冒号"))?.trim();
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        // 积木 while 语义为「重复执行直到」，条件取非
        let mut b = Block::new("while", "重复执行直到", [94,92,230], "");
        b.value = format!("not ({cond})");
        let mut not_b = Block::new("logic_not", "非", [255,159,10], "");
        not_b.left_text = cond.to_string();
        not_b.input = Some(Box::new(py_expr(cond, no)?));
        b.input = Some(Box::new(not_b));
        b.body = body.map(Box::new);
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("for ") {
        let head = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "for 行末需要冒号"))?.trim();
        let in_i = py_find_top_keyword(head, "in")
            .ok_or_else(|| py_err(no, "for 需要「变量 in 对象」写法"))?;
        let (var, iterable) = (head[..in_i].trim(),
                               head[in_i + 2..].trim());
        let var = var.trim_matches(|c| c == '(' || c == ')').trim();
        let loop_vars = split_args(var);
        if loop_vars.is_empty()
            || !loop_vars.iter().all(|v| py_is_ident(v.trim())) {
            return Err(py_err(no, &format!("循环变量「{var}」不合法")));
        }
        for v in &loop_vars {
            if !vars.contains(&v.trim().to_string()) {
                vars.push(v.trim().to_string());
            }
        }
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        // for _ in range(n) -> 重复执行【n】次
        if var == "_" {
            if let Some(args) = py_call_args(iterable, "range") {
                if args.len() == 1 {
                    let mut b = Block::new("repeat", "重复执行",
                                           [94,92,230], "");
                    py_set_param(&mut b, &args[0], no)?;
                    b.body = body.map(Box::new);
                    return Ok(Some(b));
                }
            }
        }
        let mut b = Block::new("for_each", "遍历", [94,92,230], "");
        b.left_text = var.to_string();
        if let Some(args) = py_call_args(iterable, "range") {
            // range(a,b) 右开 -> 范围块 a 到 b-1（含）；步长仅支持 1
            if args.len() == 3 && args[2].trim() != "1" {
                // 带步长（含负步长倒序）：走 py_range 表达式
                py_set_param(&mut b, iterable, no)?;
                b.body = body.map(Box::new);
                return Ok(Some(b));
            }
            let (start, end) = match args.len() {
                1 => ("0".to_string(), args[0].clone()),
                2 => (args[0].clone(), args[1].clone()),
                3 => (args[0].clone(), args[1].clone()),
                _ => return Err(py_err(no, "range 只支持 1~3 个参数")),
            };
            let mut range_b = Block::new("range", "范围", [48,209,88], "");
            range_b.left_text = start.clone();
            range_b.right_text = format!("{end} - 1");
            range_b.input = Some(Box::new(py_expr(&start, no)?));
            range_b.input2 = Some(Box::new(py_binary(
                "math_arith", "运算", [48,209,88], "-", &end, "1", no)?));
            b.value = iterable.to_string();
            b.input = Some(Box::new(range_b));
        } else {
            py_set_param(&mut b, iterable, no)?;
        }
        b.body = body.map(Box::new);
        return Ok(Some(b));
    }
    // class 类名[(基类)]: 类体含方法 def/类属性/文档字符串/pass
    if let Some(rest) = t.strip_prefix("class ") {
        let head = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "class 行末需要冒号"))?.trim();
        let (name, bases) = match head.find('(') {
            Some(open) => {
                if !head.ends_with(')') {
                    return Err(py_err(no, "class 基类括号不完整"));
                }
                (head[..open].trim(),
                 head[open + 1..head.len() - 1].trim())
            }
            None => (head, ""),
        };
        if !py_is_ident(name) {
            return Err(py_err(no, &format!("类名「{name}」不合法")));
        }
        for base in split_args(bases) {
            let base = base.trim();
            if base.starts_with("metaclass=") {
                return Err(py_err(no, "class metaclass 暂不支持"));
            }
            if !base.split('.').all(py_is_ident) {
                return Err(py_err(no,
                    &format!("基类「{base}」不合法")));
            }
        }
        if !modules.contains(&name.to_string()) {
            modules.push(name.to_string());
        }
        // 类体逐条解析：def 转 method_def（left_text=类名），
        // 其余（类属性赋值/注释/pass/嵌套类）原样保留
        let Some(first) = lines.get(*idx) else {
            return Err(py_err(no, "class 类体为空"));
        };
        if first.indent <= indent {
            return Err(py_err(first.no, "class 类体需要缩进"));
        }
        let body_indent = first.indent;
        let mut blocks = Vec::new();
        while *idx < lines.len() && lines[*idx].indent == body_indent {
            if let Some(mut b) =
                py_parse_stmt(lines, idx, vars, modules)? {
                // 方法链头可能是装饰器注释链，逐个转换链上 def
                let mut cur = Some(&mut b);
                while let Some(block) = cur {
                    if block.kind == "module_def" {
                        block.kind = "method_def".into();
                        block.label = format!("方法 {}", block.var());
                        block.left_text = name.to_string();
                        let mname = format!("{name}.{}", block.var());
                        if !modules.contains(&mname) {
                            modules.push(mname);
                        }
                    }
                    cur = block.next.as_deref_mut();
                }
                blocks.push(b);
            }
        }
        if *idx < lines.len() && lines[*idx].indent > body_indent {
            return Err(py_err(lines[*idx].no, "缩进不一致"));
        }
        let mut b = Block::var_block("class_def",
            format!("类 {name}"), [94,92,230], bases, name);
        b.body = py_chain(blocks).map(Box::new);
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("def ") {
        // 行末冒号已在预处理自动补；此处再兜底容忍缺冒号/中文冒号
        let head = rest.strip_suffix(':')
            .or_else(|| rest.strip_suffix('：'))
            .unwrap_or(rest).trim();
        let open = head.find('(')
            .ok_or_else(|| py_err(no, "def 需要括号参数"))?;
        // 返回类型标注 def f(x) -> int: 去掉标注
        let head_owned: String = if head.ends_with(')') {
            head.to_string()
        } else {
            match head.rfind("->") {
                Some(arrow) => head[..arrow].trim().to_string(),
                None => return Err(py_err(no, "def 参数括号不完整")),
            }
        };
        if !head_owned.ends_with(')') {
            return Err(py_err(no, "def 参数括号不完整"));
        }
        let head = head_owned.as_str();
        let name = head[..open].trim();
        let params = head[open + 1..head.len() - 1].trim();
        if !py_is_ident(name) {
            return Err(py_err(no, &format!("函数名「{name}」不合法")));
        }
        for p in split_args(params) {
            let p = p.trim();
            if p.starts_with('*') {
                return Err(py_err(no, "def *args/**kwargs 暂不支持"));
            }
            // 支持默认值与类型标注：name=1 / name: int = 1
            let name_part = p.split('=').next().unwrap_or(p)
                .split(':').next().unwrap_or(p).trim();
            if !py_is_ident(name_part) {
                return Err(py_err(no, &format!("def 参数「{p}」不合法")));
            }
            if let Some((_, default)) = p.split_once('=') {
                py_expr(default.trim(), no)?;
            }
            if !vars.contains(&name_part.to_string()) {
                vars.push(name_part.to_string());
            }
        }
        if !modules.contains(&name.to_string()) {
            modules.push(name.to_string());
        }
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        let mut b = Block::var_block("module_def", format!("定义 {name}"),
                                     [0,168,150], params, name);
        b.body = body.map(Box::new);
        return Ok(Some(b));
    }
    if t == "return" || t.starts_with("return ") {
        let expr = t["return".len()..].trim();
        let mut b = Block::new("return", "返回", [255,159,10], "");
        if expr.is_empty() {
            b.value = "0".into();
            b.input = Some(Box::new(py_expr("0", no)?));
        } else if split_args(expr).len() > 1 {
            // return a, b -> 返回列表（解包赋值可接）
            py_set_param(&mut b, &format!("({expr})"), no)?;
        } else {
            py_set_param(&mut b, expr, no)?;
        }
        return Ok(Some(b));
    }
    if let Some(args) = py_call_args(t, "print") {
        // 多参数 print(a, b) 以空格连接；支持 sep=，end= 仅接受换行
        let mut sep = " ".to_string();
        let mut positional: Vec<String> = Vec::new();
        for a in &args {
            let a = a.trim();
            if let Some(v) = a.strip_prefix("sep=") {
                let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
                sep = v.to_string();
            } else if let Some(v) = a.strip_prefix("end=") {
                let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
                if v != "\\n" && !v.is_empty() {
                    return Err(py_err(no, "print end= 非换行暂不支持"));
                }
            } else {
                positional.push(a.to_string());
            }
        }
        let mut b = Block::new("text_print", "输出", [255,159,10], "");
        if positional.is_empty() {
            b.value = "\"\"".into();
            b.input = Some(Box::new(py_expr("\"\"", no)?));
        } else if positional.len() == 1 {
            py_set_param(&mut b, &positional[0], no)?;
        } else {
            let mut acc = py_expr(&positional[0], no)?;
            for part in &positional[1..] {
                if !sep.is_empty() {
                    let mut j = Block::new("text_join", "连接",
                                           [175,82,222], "");
                    j.left_text = acc.expr_text();
                    j.right_text = sep.clone();
                    j.input = Some(Box::new(acc));
                    j.input2 = Some(Box::new(Block::new(
                        "text", "文本", [175,82,222], &sep)));
                    acc = j;
                }
                let mut j = Block::new("text_join", "连接", [175,82,222], "");
                j.left_text = acc.expr_text();
                j.right_text = part.clone();
                j.input = Some(Box::new(acc));
                j.input2 = Some(Box::new(py_expr(part, no)?));
                acc = j;
            }
            b.value = positional.join(", ");
            b.input = Some(Box::new(acc));
        }
        return Ok(Some(b));
    }
    for (fname, factor) in [("time.sleep_ms", None), ("sleep_ms", None),
                            ("utime.sleep_ms", None),
                            ("time.sleep", Some(1000)),
                            ("utime.sleep", Some(1000)),
                            ("sleep", Some(1000))] {
        if let Some(args) = py_call_args(t, fname) {
            if args.len() != 1 {
                return Err(py_err(no, &format!("{fname} 只支持单参数")));
            }
            let mut b = Block::new("time_wait", "等待", [255,159,10], "");
            match factor {
                None => py_set_param(&mut b, &args[0], no)?,
                Some(f) => {
                    b.value = format!("{} * {f}", args[0]);
                    b.input = Some(Box::new(py_binary(
                        "math_arith", "运算", [48,209,88], "*",
                        &args[0], &f.to_string(), no)?));
                }
            }
            return Ok(Some(b));
        }
    }
    // 常见库调用语句无操作模拟：random.seed()/plt.show()/
    // turtle.forward(100)/pygame.init() 等转注释积木
    if t.ends_with(')') {
        if let Some(open) = t.find('(') {
            let call = t[..open].trim();
            let root = call.split('.').next().unwrap_or("");
            if call.contains('.')
                && (py_is_common_module(root)
                    || matches!(root, "np" | "pd" | "plt" | "screen"))
                && call.split('.').all(py_is_ident) {
                if let Some(args) = py_call_args(t, call) {
                    for a in &args {
                        let a = match py_find_assign(a, "=") {
                            Some(i) if py_is_ident(a[..i].trim()) =>
                                a[i + 1..].trim(),
                            _ => a.trim(),
                        };
                        if !a.is_empty() { py_expr(a, no)?; }
                    }
                    return Ok(Some(Block::new(
                        "comment", "注释", [255,159,10],
                        &format!("{t}（模拟）"))));
                }
            }
        }
    }
    // 普通函数调用语句 -> 模块调用（未定义时试运行真报错）
    if t.ends_with(')') && !t.contains('.') {
        if let Some(open) = t.find('(') {
            let fname = t[..open].trim();
            if py_is_ident(fname) {
                if let Some(args) = py_call_args(t, fname) {
                    for a in &args {
                        let a = match py_find_assign(a, "=") {
                            Some(i) if py_is_ident(a[..i].trim()) =>
                                a[i + 1..].trim(),
                            _ => a.trim(),
                        };
                        py_expr(a, no)?;
                    }
                    if is_builtin_name(fname) {
                        return Ok(Some(py_expr(t, no)?));
                    }
                    let mut b = Block::var_block(
                        "module_call", format!("调用 {fname}"),
                        [0,168,150], &args.join(", "), fname);
                    if args.len() == 1
                        && py_find_assign(&args[0], "=").is_none() {
                        b.input = Some(Box::new(py_expr(&args[0], no)?));
                    }
                    return Ok(Some(b));
                }
            }
        }
    }
    // 方法调用语句 base.方法(args)：base 可为变量/self.x/a[0]/
    // obj.child/super()，append 各种形式（元组/嵌套参数）都在这里
    if t.ends_with(')') && py_find_assign(t, "=").is_none() {
        // 找最后一个顶层点，其后是完整 方法(args)
        let mut dots = Vec::new();
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, c) in t.char_indices() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    '.' if depth == 0 => dots.push(i),
                    _ => {}
                },
            }
        }
        for dot in dots.into_iter().rev() {
            let (base, rest) = (t[..dot].trim(), t[dot + 1..].trim());
            if base.is_empty() || base.parse::<f64>().is_ok() {
                continue;
            }
            let Some(open) = rest.find('(') else { continue };
            let method = rest[..open].trim();
            if !py_is_ident(method) { continue; }
            let Some(args) = py_call_args(rest, method) else {
                continue;
            };
            // base 须合法表达式（super() 特殊放行）
            if base != "super()" && py_expr(base, no).is_err() {
                continue;
            }
            for a in &args {
                let a = match py_find_assign(a, "=") {
                    Some(i) if py_is_ident(a[..i].trim()) =>
                        a[i + 1..].trim(),
                    _ => a.trim(),
                };
                if !a.is_empty() { py_expr(a, no)?; }
            }
            let root = base.split(|c| c == '.' || c == '[' || c == '(')
                .next().unwrap_or("").trim();
            if py_is_ident(root) && root != "super"
                && !vars.contains(&root.to_string()) {
                vars.push(root.to_string());
            }
            if matches!(format!("{base}.{method}").as_str(),
                        "copy.deepcopy" | "copy.copy") {
                return Ok(Some(py_expr(t, no)?));
            }
            if method == "append" {
                if args.len() != 1 {
                    return Err(py_err(no,
                        "append 只支持单参数（元组请写 append((x, y))）"));
                }
                let mut b = Block::new("list_append", "向",
                                       [175,82,222], "");
                b.left_text = base.to_string();
                py_set_param(&mut b, &args[0], no)?;
                return Ok(Some(b));
            }
            if matches!(method, "sort" | "reverse" | "clear" | "pop"
                | "extend" | "remove" | "insert" | "update" | "add"
                | "discard" | "write" | "writelines" | "close"
                | "setdefault" | "intersection_update"
                | "difference_update" | "symmetric_difference_update") {
                let mut b = Block::new("list_method", method,
                                       [175,82,222], method);
                b.left_text = base.to_string();
                if !args.is_empty() {
                    if matches!(method, "insert" | "setdefault")
                        && args.len() == 2 {
                        b.right_text = args[0].trim().to_string();
                        py_set_param(&mut b, &args[1], no)?;
                    } else if method == "sort" && args.len() == 1
                        && args[0].trim().starts_with("reverse=") {
                        b.right_text = args[0].trim().to_string();
                    } else if args.len() == 1 {
                        if py_find_assign(&args[0], "=")
                            .map(|i| py_is_ident(args[0][..i].trim()))
                            .unwrap_or(false) {
                            return Err(py_err(no, &format!(
                                ".{method}() 关键字参数暂不支持")));
                        }
                        py_set_param(&mut b, &args[0], no)?;
                    } else {
                        return Err(py_err(no, &format!(
                            ".{method}() 参数个数不对")));
                    }
                }
                return Ok(Some(b));
            }
            // 普通对象方法调用语句
            let mut b = Block::var_block("method_call",
                format!("{base}.{method}"), [0,168,150],
                &args.join(", "), method);
            b.left_text = base.to_string();
            return Ok(Some(b));
        }
    }
    // 列表方法语句 name.sort()/reverse()/extend(x)/remove(x)/pop()/clear()
    for method in ["sort", "reverse", "clear", "pop", "extend", "remove",
                   "insert", "update", "add", "discard", "write",
                   "writelines", "close", "setdefault",
                   "intersection_update", "difference_update",
                   "symmetric_difference_update"] {
        if let Some(dot) = t.find(&format!(".{method}(")) {
            if t.ends_with(')') {
                let name = t[..dot].trim();
                let arg = t[dot + method.len() + 2..t.len() - 1].trim();
                if py_is_ident(name) {
                    if arg.contains('=') && !arg.contains("==")
                        && !(method == "sort"
                             && arg.trim().starts_with("reverse=")) {
                        return Err(py_err(no, &format!(
                            ".{method}() 关键字参数暂不支持")));
                    }
                    let mut b = Block::new("list_method", method,
                                           [175,82,222], method);
                    b.left_text = name.to_string();
                    if !arg.is_empty() {
                        let parts = split_args(arg);
                        if method == "insert" && parts.len() == 2 {
                            // insert(下标, 值)：下标存 right_text
                            py_expr(&parts[0], no)?;
                            b.right_text = parts[0].trim().to_string();
                            py_set_param(&mut b, &parts[1], no)?;
                        } else if method == "setdefault"
                            && parts.len() == 2 {
                            py_expr(&parts[0], no)?;
                            b.right_text = parts[0].trim().to_string();
                            py_set_param(&mut b, &parts[1], no)?;
                        } else if parts.len() != 1 {
                            return Err(py_err(no, &format!(
                                ".{method}() 参数个数不对")));
                        } else if method == "sort"
                            && arg.trim().starts_with("reverse=") {
                            b.right_text = arg.trim().to_string();
                        } else {
                            py_set_param(&mut b, arg, no)?;
                        }
                    }
                    return Ok(Some(b));
                }
            }
        }
    }
    // 列表添加 name.append(expr)
    if let Some(dot) = t.find(".append(") {
        if t.ends_with(')') {
            let name = t[..dot].trim();
            let arg = &t[dot + ".append(".len()..t.len() - 1];
            if py_is_ident(name) && split_args(arg).len() == 1 {
                let mut b = Block::new("list_append", "向", [175,82,222], "");
                b.left_text = name.to_string();
                py_set_param(&mut b, arg, no)?;
                return Ok(Some(b));
            }
        }
        return Err(py_err(no, "append 只支持「列表.append(单参数)」"));
    }
    // lambda 赋值 f = lambda x: x * 2 -> 模块定义
    if let Some(i) = py_find_assign(t, "=") {
        let (target, expr) = (t[..i].trim(), t[i + 1..].trim());
        if py_is_ident(target) {
            if let Some(rest) = expr.strip_prefix("lambda") {
                let rest = rest.trim();
                if let Some(colon) = py_find_top_char(rest, ':') {
                    let params = rest[..colon].trim();
                    let body_expr = rest[colon + 1..].trim();
                    for prm in split_args(params) {
                        if !py_is_ident(prm.trim()) {
                            return Err(py_err(no, "lambda 参数不合法"));
                        }
                        if !vars.contains(&prm.trim().to_string()) {
                            vars.push(prm.trim().to_string());
                        }
                    }
                    if !modules.contains(&target.to_string()) {
                        modules.push(target.to_string());
                    }
                    let mut ret = Block::new("return", "返回",
                                             [255,159,10], "");
                    py_set_param(&mut ret, body_expr, no)?;
                    let mut b = Block::var_block(
                        "module_def", format!("定义 {target}"),
                        [0,168,150], params, target);
                    b.body = Some(Box::new(ret));
                    return Ok(Some(b));
                }
            }
        }
    }
    // 赋值：普通/下标/切片/解包交换/链式/复合赋值
    for (op, aug) in [("**=", Some("**")), ("//=", Some("//")),
                      ("<<=", Some("<<")), (">>=", Some(">>")),
                      ("+=", Some("+")), ("-=", Some("-")),
                      ("*=", Some("*")), ("/=", Some("/")),
                      ("%=", Some("%")), ("|=", Some("|")),
                      ("&=", Some("&")), ("^=", Some("^")),
                      ("=", None)] {
        if let Some(i) = py_find_assign(t, op) {
            let (target, expr) = (t[..i].trim(), t[i + op.len()..].trim());
            if expr.is_empty() {
                return Err(py_err(no, "赋值右侧为空"));
            }
            let make_assign = |target: &str, rhs: &str,
                               vars: &mut Vec<String>|
                -> Result<Block, String> {
                py_make_assign(target, rhs, no, vars)
            };
            if let Some(aug_op) = aug {
                // 复合赋值脱糖：target = target op expr
                let rhs = format!("({target}) {aug_op} ({expr})");
                return Ok(Some(make_assign(target, &rhs, vars)?));
            }
            // 链式赋值 a = b = expr（右侧再找顶层 =）
            if let Some(j) = py_find_assign(expr, "=") {
                let (target2, expr2) = (expr[..j].trim(), expr[j + 1..].trim());
                if py_is_ident(target2)
                    || py_bracket_parts(target2).is_some() {
                    let first = make_assign(target, expr2, vars)?;
                    let second = make_assign(target2, expr2, vars)?;
                    return Ok(py_chain(vec![first, second]));
                }
            }
            let targets = split_args(target);
            if targets.len() > 1 {
                // 解包/交换：arr[j], arr[j+1] = arr[j+1], arr[j]
                // 先把右侧逐个存临时变量，再逐个赋值（交换不丢值）
                let values = split_args(expr);
                if values.len() == targets.len() {
                    let mut blocks = Vec::new();
                    for (k, v) in values.iter().enumerate() {
                        let tmp = format!("__swap{k}");
                        if !vars.contains(&tmp) { vars.push(tmp.clone()); }
                        let mut b = Block::var_block(
                            "var_set", format!("设 {tmp} 为"),
                            [255,55,95], "", &tmp);
                        py_set_param(&mut b, v, no)?;
                        blocks.push(b);
                    }
                    for (k, tg) in targets.iter().enumerate() {
                        blocks.push(make_assign(
                            tg, &format!("__swap{k}"), vars)?);
                    }
                    return Ok(py_chain(blocks));
                }
                // a, b = func() / a, b = [1, 2]：解包块
                if targets.iter().all(|tg|
                    py_is_ident(tg.trim().trim_start_matches('*'))) {
                    for tg in &targets {
                        let tg = tg.trim().trim_start_matches('*');
                        if !vars.contains(&tg.to_string()) {
                            vars.push(tg.to_string());
                        }
                    }
                    let mut b = Block::new("py_unpack", "解包",
                                           [255,55,95], "");
                    b.left_text = targets.join(", ");
                    py_set_param(&mut b, expr, no)?;
                    return Ok(Some(b));
                }
                return Err(py_err(no,
                    "解包赋值左右个数不一致或目标不支持"));
            }
            // 元组右侧 x = 1, 2 -> 列表
            let rhs = if split_args(expr).len() > 1 {
                format!("({expr})")
            } else { expr.to_string() };
            return Ok(Some(make_assign(target, &rhs, vars)?));
        }
    }
    Err(py_err(no, &format!("语句「{t}」暂不支持")))
}

/// elif 之后的 else/elif 尾巴（挂在 elif 的否则腔）
fn py_parse_else_tail(lines: &[PyLine], idx: &mut usize, indent: usize,
                      vars: &mut Vec<String>, modules: &mut Vec<String>)
    -> Result<Option<Block>, String> {
    let Some(next) = lines.get(*idx) else { return Ok(None) };
    if next.indent != indent { return Ok(None); }
    let nt = next.text.trim().to_string();
    if let Some(erest) = nt.strip_prefix("elif ") {
        let econd = erest.strip_suffix(':')
            .ok_or_else(|| py_err(next.no, "elif 行末需要冒号"))?
            .trim().to_string();
        let eno = next.no;
        *idx += 1;
        let ebody = py_parse_body(lines, idx, indent, vars, modules)?;
        let mut elif = Block::new("elif", "否则如果", [255,159,10], "");
        py_set_param(&mut elif, &econd, eno)?;
        elif.body = ebody.map(Box::new);
        elif.body2 = py_parse_else_tail(lines, idx, indent, vars, modules)?
            .map(Box::new);
        Ok(Some(elif))
    } else if nt == "else:" {
        *idx += 1;
        py_parse_body(lines, idx, indent, vars, modules)
    } else {
        Ok(None)
    }
}

/// 整行是否为 fname(...) 调用，返回参数列表
fn py_call_args(t: &str, fname: &str) -> Option<Vec<String>> {
    let rest = t.strip_prefix(fname)?.trim_start();
    if rest.starts_with('(') && rest.ends_with(')') {
        let inner = &rest[1..rest.len() - 1];
        // 确认右括号与左括号配对到行尾（避免 print(1) + 2 误判）
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, c) in rest.char_indices() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => {
                        depth -= 1;
                        if depth == 0 && i != rest.len() - 1 {
                            return None;
                        }
                    }
                    _ => {}
                },
            }
        }
        Some(split_args(inner))
    } else {
        None
    }
}

/// 找顶层赋值运算符（= 不与 == 混淆）
fn py_find_assign(t: &str, op: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (i, c) in t.char_indices() {
        match quote {
            Some(q) => if c == q { quote = None; },
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ if depth == 0 && t[i..].starts_with(op) => {
                    if op == "=" && (t[i..].starts_with("==")
                        || t[..i].ends_with(|c| matches!(c,
                            '<' | '>' | '!' | '+' | '-' | '*' | '/' | '%'))) {
                        continue;
                    }
                    return Some(i);
                }
                _ => {}
            },
        }
    }
    None
}

/// 缩进容错归一：tab/空格混用、2/4/8 空格混用、兄弟行宽度不一、
/// 整段粘贴带统一前导缩进时，按相对层级把原始宽度映射为 level*4，
/// 不再报「缩进不一致」。判定：上一行是复合语句头（冒号结尾）时
/// 更深的缩进是新层级；否则更深/略浅都按同层兄弟行收纳（记别名）；
/// 退格到已知宽度精确对齐，退到两层之间按最近层吸附。
/// else/elif/except/finally 强制对齐到上一层；注释行不参与层级判定。
fn py_normalize_indents(lines: &mut [PyLine]) {
    if lines.is_empty() { return; }
    let min_indent = lines.iter().map(|l| l.indent).min().unwrap_or(0);
    if min_indent > 0 {
        for l in lines.iter_mut() { l.indent -= min_indent; }
    }
    // 每层已见过的原始宽度别名（同层不同写法都收进来）
    let mut stack: Vec<Vec<usize>> = Vec::new();
    let mut prev_opens = false;
    let mut prev_level = 0usize;
    for line in lines.iter_mut() {
        let w = line.indent;
        let text = line.text.trim_start();
        if text.starts_with('#') {
            line.indent = if prev_opens {
                stack.len() * 4
            } else {
                prev_level * 4
            };
            continue;
        }
        let else_like = ["else:", "else :", "elif ", "except",
                         "finally:", "finally :"]
            .iter().any(|kw| text.starts_with(kw));
        let level = if stack.is_empty() {
            stack.push(vec![w]);
            0
        } else if else_like && stack.len() > 1 {
            // else 等与对应 if/try 同层：退一层（宽度写错也对齐）
            stack.truncate(stack.len() - 1);
            let lv = stack.len() - 1;
            if !stack[lv].contains(&w) { stack[lv].push(w); }
            lv
        } else if prev_opens {
            // 复合语句头下一行必是块体：无条件新层级，
            // 即使宽度与浅层别名撞上或比头还窄（风格混用）
            stack.push(vec![w]);
            stack.len() - 1
        } else if let Some(lv) = (0..stack.len()).rev()
            .find(|&lv| stack[lv].contains(&w)) {
            // 精确命中已知层级宽度：退格/同层
            stack.truncate(lv + 1);
            lv
        } else if w > *stack.last().unwrap().iter().min().unwrap() {
            // 简单语句后更深：同层兄弟的另一种写法
            let lv = stack.len() - 1;
            stack[lv].push(w);
            lv
        } else {
            // 退到两层之间：吸附到最近的已知层级（等距取深层，
            // 兄弟行写窄比退格写宽更常见），并记别名
            let mut best = 0usize;
            let mut best_dist = usize::MAX;
            for (lv, aliases) in stack.iter().enumerate() {
                for &a in aliases {
                    let d = a.abs_diff(w);
                    if d <= best_dist {
                        best_dist = d;
                        best = lv;
                    }
                }
            }
            stack.truncate(best + 1);
            if !stack[best].contains(&w) { stack[best].push(w); }
            best
        };
        line.indent = level * 4;
        prev_level = level;
        prev_opens = text.ends_with(':')
            && ["if ", "elif ", "for ", "while ", "def ", "class ",
                "else", "try", "except", "finally", "with "]
                .iter().any(|kw| text.starts_with(kw));
    }
}

/// 代码反向生成入口：整段解析成功才返回积木链 + 新变量/模块名，
/// 任一行不支持则报错（全有或全无，不生成半截链）
fn parse_python_to_blocks(code: &str)
    -> Result<(Block, Vec<String>, Vec<String>), String> {
    // 预处理：括号续行/反斜杠续行合并、去行尾注释、
    // 单行复合语句展开（if x: print(x)）、分号拆行
    let mut logical: Vec<(usize, usize, String)> = Vec::new();
    let mut pending: Option<(usize, usize, String)> = None;
    // 多行三引号（文档字符串/多行文本）：整段原样累积，
    // 内容里的 #/分号/空行都不当代码处理，闭合后作为一条逻辑行
    let mut triple_pending: Option<(usize, usize, String, &'static str)> =
        None;
    for (i, raw) in code.lines().enumerate() {
        // 行首 tab 按 4 列制表位展开，与 4 空格风格对齐；
        // 字符串内部的 tab 不动
        let mut expanded = String::with_capacity(raw.len());
        let mut col = 0usize;
        let mut chars = raw.chars().peekable();
        while matches!(chars.peek(), Some(' ') | Some('\t')) {
            match chars.next() {
                Some('\t') => {
                    let n = 4 - col % 4;
                    expanded.push_str(&" ".repeat(n));
                    col += n;
                }
                _ => { expanded.push(' '); col += 1; }
            }
        }
        expanded.push_str(&chars.collect::<String>());
        if let Some((no, ind, mut acc, delim)) = triple_pending.take() {
            acc.push('\n');
            acc.push_str(expanded.trim_end());
            if expanded.contains(delim) {
                logical.push((no, ind, acc.trim().to_string()));
            } else {
                triple_pending = Some((no, ind, acc, delim));
            }
            continue;
        }
        let trimmed = expanded.trim();
        if pending.is_none() && trimmed.is_empty() { continue; }
        let indent = expanded.len() - expanded.trim_start().len();
        // 去行尾注释（引号外 #，整行注释保留）
        let mut text = trimmed.to_string();
        if !text.starts_with('#') {
            if let Some(hash) = py_find_top_char(&text, '#') {
                text = text[..hash].trim_end().to_string();
            }
        }
        if text.is_empty() && pending.is_none() { continue; }
        if pending.is_none() {
            if let Some(delim) = py_unclosed_triple(&text) {
                triple_pending = Some((i + 1, indent, text, delim));
                continue;
            }
        }
        let (no, ind, acc) = match pending.take() {
            Some((no, ind, acc)) => (no, ind, format!("{acc} {text}")),
            None => (i + 1, indent, text),
        };
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for c in acc.chars() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    _ => {}
                },
            }
        }
        if depth > 0 || acc.ends_with('\\') {
            pending = Some((no, ind,
                            acc.trim_end_matches('\\').trim_end().to_string()));
        } else {
            logical.push((no, ind, acc));
        }
    }
    if let Some((no, _, _, _)) = triple_pending {
        return Err(py_err(no, "三引号字符串未闭合"));
    }
    if let Some((no, ind, acc)) = pending {
        logical.push((no, ind, acc));
    }
    let mut lines: Vec<PyLine> = Vec::new();
    for (no, indent, text) in logical {
        // 文档字符串整段直达，不做复合语句展开/分号拆行
        // （内容里可能有分号、冒号、撇号）
        if py_triple_string_content(&text).is_some() {
            lines.push(PyLine { no, indent, text });
            continue;
        }
        // 单行复合语句：if/for/while/def/else/try/except/finally 头: 语句
        let mut expanded_lines = vec![(indent, text.clone())];
        for kw in ["if ", "elif ", "for ", "while ", "def ", "class ",
                   "else:",
                   "try:", "except", "finally:"] {
            if text.starts_with(kw) {
                if let Some(colon) = py_find_top_char(&text, ':') {
                    let rest = text[colon + 1..].trim();
                    if !rest.is_empty() {
                        expanded_lines = vec![
                            (indent, text[..=colon].to_string()),
                            (indent + 4, rest.to_string()),
                        ];
                    }
                }
                break;
            }
        }
        for (ind, text) in expanded_lines {
            // 分号拆行（顶层）
            let mut rest = text.as_str();
            loop {
                match py_find_top_char(rest, ';') {
                    Some(semi) => {
                        let part = rest[..semi].trim();
                        if !part.is_empty() {
                            lines.push(PyLine { no, indent: ind,
                                                text: part.to_string() });
                        }
                        rest = rest[semi + 1..].trim();
                    }
                    None => {
                        if !rest.is_empty() {
                            lines.push(PyLine { no, indent: ind,
                                                text: rest.to_string() });
                        }
                        break;
                    }
                }
            }
        }
    }
    if lines.is_empty() {
        return Err("代码为空：粘贴 Python 代码后再生成".into());
    }
    // def 冒号容错：行末漏写冒号（或误写中文冒号）时自动补，
    // 须在缩进归一前补，否则下一行块体不被认作新层级。
    // 参数里的冒号（类型标注/字典默认值/lambda）不在行末，不受影响；
    // 文档字符串内容不处理。
    for line in lines.iter_mut() {
        let text = line.text.trim().to_string();
        if text.starts_with("def ")
            && py_triple_string_content(&text).is_none() {
            if let Some(head) = text.strip_suffix('：') {
                line.text = format!("{}:", head.trim_end());
            } else if !text.ends_with(':') {
                line.text = format!("{text}:");
            }
        }
    }
    py_normalize_indents(&mut lines);
    if lines[0].indent != 0 {
        return Err(py_err(lines[0].no, "第一行不能缩进"));
    }
    let mut vars: Vec<String> = Vec::new();
    let mut modules: Vec<String> = Vec::new();
    let mut idx = 0usize;
    let mut blocks = Vec::new();
    while idx < lines.len() {
        if lines[idx].indent != 0 {
            return Err(py_err(lines[idx].no, "缩进不一致"));
        }
        if let Some(b) = py_parse_stmt(&lines, &mut idx, &mut vars, &mut modules)? {
            blocks.push(b);
        }
    }
    match py_chain(blocks) {
        Some(chain) => Ok((chain, vars, modules)),
        None => Err("没有可生成的语句（只有 pass/空行）".into()),
    }
}

/// AI 生成代码：从回复提取 Python（容忍 ```python 围栏与围栏外说明文字）
fn extract_python_code(text: &str) -> String {
    let t = text.trim();
    if let Some(start) = t.find("```") {
        let rest = &t[start + 3..];
        let rest = rest.strip_prefix("python")
            .or_else(|| rest.strip_prefix("py"))
            .unwrap_or(rest);
        let rest = rest.strip_prefix('\n').unwrap_or(rest);
        if let Some(end) = rest.find("```") {
            return rest[..end].trim().to_string();
        }
        return rest.trim().to_string();
    }
    t.to_string()
}

/// 积木链总块数（含嵌套腔与嵌入表达式），预览确认时报给用户
fn count_blocks_recursive(block: &Block) -> usize {
    1 + [&block.next, &block.body, &block.body2,
         &block.input, &block.input2].iter()
        .filter_map(|b| b.as_deref())
        .map(count_blocks_recursive).sum::<usize>()
}

/// AI 生成代码提示词：只许输出反向解析器支持的受限 Python 子集，
/// 生成后走 parse_python_to_blocks 真解析，超范围整段拒绝报行号。
fn ai_blocks_messages(prompt: &str, context: &str)
    -> Vec<(String, String)> {
    let system = "你是 RobotBlocks 积木编程助教。根据需求只输出一段 Python 代码，它会被真解析成积木链。硬性规则：只输出代码本身，不要解释、不要 markdown 围栏；4 空格缩进；每行一条语句。可以使用：print 多参数、变量/下标/切片赋值、解包交换、复合赋值、if/elif/else、for（含 enumerate/zip/range 步长）、while、def（可带默认值）+return、break/continue/pass、# 注释、sleep_ms、列表方法、列表推导、字典、字符串方法、f-string、** 与 //、in 比较、三元表达式、try/except、len/int/str/sum/sorted 等常见内置函数。禁止：import 第三方库/class/with/async/未知硬件 API。需要传感器或电机时不要编造函数：用变量赋模拟值并加 # 注释说明，动作效果用 print 表示。变量名用英文小写加下划线。程序要能独立试运行，循环必须有退出条件。".to_string();
    let user = format!(
        "需求：{}\n\n当前程序上下文（仅供参考，默认生成新的独立积木链；只有需求明确说修改现有程序时才参考现有代码）：\n{}",
        prompt.trim(), context);
    vec![("system".into(), system), ("user".into(), user)]
}

// ---------- 吸附目标收集 ----------
#[derive(Clone, Copy, PartialEq)]
enum SnapKind { Next, Body, Body2, Input, Input2, Before, HeaderInput, AdoptInput, HatNext }
#[derive(Clone)]
struct SnapTarget { head: usize, path: Vec<u8>, kind: SnapKind, rect: egui::Rect, bool_slot: bool, capture: egui::Rect, flex: bool }

/// 收集一个链上所有可吸附位置（画布坐标，未缩放）
fn collect_targets(block: &Block, origin: egui::Pos2, head: usize,
                   path: &mut Vec<u8>, out: &mut Vec<SnapTarget>) {
    collect_targets_scaled(block, origin, head, path, out, 1.0);
}

/// scale 为嵌入缩放累积：嵌入块按 EMBED_SCALE 缩放绘制，
/// 其内部槽位坐标必须同步缩放，否则深层槽位判定位置与画面错位、吸不进去
fn collect_targets_scaled(block: &Block, origin: egui::Pos2, head: usize,
                          path: &mut Vec<u8>, out: &mut Vec<SnapTarget>,
                          scale: f32) {
    // 把未缩放 rect（以 origin 为基准算出）变换到实际绘制位置
    let sr = |rect: egui::Rect| egui::Rect::from_min_size(
        origin + (rect.min - origin) * scale, rect.size() * scale);
    // 插入到本块上方（自上往下拖到积木顶部吸附）：此前只有链尾/C腔/槽位，
    // 从上方接近积木顶部没有任何目标，只能自下往上接链尾，故方向不对称。
    // 帽子上方不可插入（帽子下方走 HatNext）；表达式不走语句插入。
    // 模块定义同属帽子类型：上方不生成插入目标，独立成链。
    if block.shape() != Shape::Expr && !block.is_hat()
        && !block.is_hat_shape() {
        let top = egui::Rect::from_min_size(origin,
            egui::vec2(block.width(), BLOCK_H) * scale);
        out.push(SnapTarget { head, path: path.clone(),
            kind: SnapKind::Before, rect: top, bool_slot: false , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
    }
    // 帽子下方宽捕获：语句自上而下压到「程序开始」上即接帽子下方，
    // 不必精确停在帽子底边下方；帽子已有链时由链头 Before 插入。
    if block.is_hat() && block.next.is_none() {
        let tail = egui::Rect::from_min_size(
            origin + egui::vec2(0.0, BLOCK_H - 8.0) * scale,
            egui::vec2(block.width(), 32.0) * scale);
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::HatNext,
            rect: tail, bool_slot: false,
            capture: sr(egui::Rect::from_min_size(origin,
                egui::vec2(block.width(), BLOCK_H))),
            flex: false });
    }
    // 独立表达式链头：语句自上而下压过来时把表达式收进语句参数槽，
    // 数学/数据/变量/模块调用表达式/传感器等表达式块也有吸附反应。
    if block.shape() == Shape::Expr && path.is_empty() && block.next.is_none() {
        let r = sr(egui::Rect::from_min_size(origin,
            egui::vec2(block.width(), block.height())));
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::AdoptInput,
            rect: r, bool_slot: block.is_bool_expr(), capture: r,
            flex: matches!(block.kind.as_str(), "var_get" | "module_call_expr") });
    }
    // 双槽表达式左右值槽（比较/逻辑/四则/取项/范围/随机）
    if block.is_binary_expr() {
        let mut lp = path.clone(); lp.push(2);
        let bool_slot = matches!(block.kind.as_str(),
            "logic_and" | "logic_or" | "logic_op");
        out.push(SnapTarget { head, path: lp, kind: SnapKind::Input,
            rect: sr(block.cmp_left_rect(origin)), bool_slot, capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        let mut rp = path.clone(); rp.push(3);
        out.push(SnapTarget { head, path: rp, kind: SnapKind::Input2,
            rect: sr(block.cmp_right_rect(origin)), bool_slot, capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        // 自上而下：表达式压到双槽块头部上方即入最近的槽，
        // 不必前端小点精确对准槽中心（数学/数据表达式此前无反应主因）
        let header = sr(egui::Rect::from_min_size(origin,
            egui::vec2(block.width(), EXPR_H)));
        let mut lp2 = path.clone(); lp2.push(2);
        out.push(SnapTarget { head, path: lp2, kind: SnapKind::HeaderInput,
            rect: sr(block.cmp_left_rect(origin)), bool_slot,
            capture: header, flex: false });
        let mut rp2 = path.clone(); rp2.push(3);
        out.push(SnapTarget { head, path: rp2, kind: SnapKind::HeaderInput,
            rect: sr(block.cmp_right_rect(origin)), bool_slot,
            capture: header, flex: false });
    }
    // 单槽表达式槽（非/长度/绝对值/取整/调用表达式）
    if block.is_unary_expr() {
        let mut lp = path.clone(); lp.push(2);
        out.push(SnapTarget { head, path: lp, kind: SnapKind::Input,
            rect: sr(block.not_slot_rect(origin)),
            bool_slot: block.kind == "logic_not" , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        let mut lp2 = path.clone(); lp2.push(2);
        out.push(SnapTarget { head, path: lp2, kind: SnapKind::HeaderInput,
            rect: sr(block.not_slot_rect(origin)),
            bool_slot: block.kind == "logic_not",
            capture: sr(egui::Rect::from_min_size(origin,
                egui::vec2(block.width(), EXPR_H))),
            flex: false });
    }
    // 参数槽（语句/C形头部右侧；模块定义参数名槽不吸附表达式）
    if block.shape() != Shape::Expr && block.has_param()
        && !block.is_hat_shape() {
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Input,
            rect: sr(block.slot_rect(origin)),
            bool_slot: block.is_condition_slot() , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        // 自上而下压到语句/C形头部上方即入参数槽（变量/模块/扩展语句同理）
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::HeaderInput,
            rect: sr(block.slot_rect(origin)),
            bool_slot: block.is_condition_slot(),
            capture: sr(egui::Rect::from_min_size(origin,
                egui::vec2(block.width(), BLOCK_H))),
            flex: false });
    }
    // C形内部
    if block.shape() == Shape::CBlock {
        // 腔内已有积木时吸附是接在腔内链尾下方，目标 rect 的 min
        // 必须落在实际落点（已有链底边），否则光圈画在腔顶与落点错位
        let body_taken = block.body.as_ref()
            .map(|b| b.chain_height()).unwrap_or(0.0);
        let inner = egui::Rect::from_min_size(
            origin + egui::vec2(INDENT, BLOCK_H + body_taken) * scale,
            egui::vec2(block.width() - INDENT, BLOCK_H) * scale);
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Body, rect: inner, bool_slot: false , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        if let Some(body) = &block.body {
            path.push(1);
            collect_targets_scaled(body,
                origin + egui::vec2(INDENT, BLOCK_H) * scale,
                head, path, out, scale);
            path.pop();
        }
        // if-else/elif 第二腔（否则分支）
        if block.has_else_branch() {
            let body2_taken = block.body2.as_ref()
                .map(|b| b.chain_height()).unwrap_or(0.0);
            let inner2 = egui::Rect::from_min_size(
                origin + (block.body2_offset()
                    + egui::vec2(0.0, body2_taken)) * scale,
                egui::vec2(block.width() - INDENT, BLOCK_H) * scale);
            out.push(SnapTarget { head, path: path.clone(),
                kind: SnapKind::Body2, rect: inner2, bool_slot: false , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
            if let Some(body2) = &block.body2 {
                path.push(4);
                collect_targets_scaled(body2, origin + block.body2_offset() * scale,
                                       head, path, out, scale);
                path.pop();
            }
        }
    }
    if let Some(e) = &block.input {
        let eo = origin + (block.input_origin(origin) - origin) * scale;
        path.push(2);
        collect_targets_scaled(e, eo, head, path, out, scale * EMBED_SCALE);
        path.pop();
    }
    if let Some(e) = &block.input2 {
        let eo = origin + (block.input2_origin(origin) - origin) * scale;
        path.push(3);
        collect_targets_scaled(e, eo, head, path, out, scale * EMBED_SCALE);
        path.pop();
    }
    // 链尾底部（next）：判定区收紧，只覆盖尾部下方一小条
    match &block.next {
        Some(next) => {
            path.push(0);
            collect_targets_scaled(next,
                origin + egui::vec2(0.0, block.height()) * scale,
                head, path, out, scale);
            path.pop();
        }
        None => {
            // 模块定义底栏无凸口：下方不生成链尾目标，不能往定义下接链
            if block.shape() != Shape::Expr && !block.is_hat_shape() {
                let tail = egui::Rect::from_min_size(
                    origin + egui::vec2(0.0, block.height() - 8.0) * scale,
                    egui::vec2(block.width(), 32.0) * scale);
                out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Next, rect: tail, bool_slot: false , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
            }
        }
    }
}

/// 吸附锚点按方向取对应边的中点，不用整块/几何中心判定：
/// 插入槽位取左缘中点（左侧居中）、向上插入取底边中点（下方居中）、
/// 向下接链/入腔取顶边中点（上方居中）、收纳表达式取底边中点。
/// 这样判定点就是实际贴合的那条边，横向拖偏时不会靠左上角误判。
fn snap_anchor_for(kind: SnapKind, drag: &Block,
                   drag_pos: egui::Pos2) -> egui::Pos2 {
    let w = drag.chain_width();
    let h = drag.chain_height();
    match kind {
        // 插入参数槽：左缘垂直居中
        SnapKind::Input | SnapKind::Input2 | SnapKind::HeaderInput =>
            drag_pos + egui::vec2(2.0, drag.height() / 2.0),
        // 插入到目标上方 / 压到表达式上方收纳：底边水平居中
        SnapKind::Before | SnapKind::AdoptInput =>
            drag_pos + egui::vec2(w / 2.0, h),
        // 接到链尾/帽子下方、进入 C 腔：顶边水平居中
        SnapKind::Next | SnapKind::HatNext
        | SnapKind::Body | SnapKind::Body2 =>
            drag_pos + egui::vec2(w / 2.0, 0.0),
    }
}

/// 吸附容差按大小等比缩放：大块插小目标容差等比减小（防大块
/// 一蹭就误吸），小块吸大目标容差等比放大（小块好对准）。
/// ratio = 目标尺寸 / 拖拽尺寸，钳制 0.7..1.15：只微调，
/// 不再把容差放大到老远就吸。
fn snap_size_ratio(target_size: egui::Vec2, drag: &Block) -> f32 {
    let dw = drag.chain_width().max(1.0);
    let dh = drag.chain_height().max(1.0);
    let rx = target_size.x.max(1.0) / dw;
    let ry = target_size.y.max(1.0) / dh;
    (rx * ry).sqrt().clamp(0.7, 1.15)
}

/// 在候选目标中选最近的一个吸附：前端小点到「理想对齐点」的距离判定，
/// 四方向对称（上/下/左/右接近同等容差）。
/// 旧版用小点到目标 rect 的距离：rect 与理想对齐点不对称
/// （链尾 rect 下缘只比理想点低 2px、上缘高 30px；C腔下缘只低 6px），
/// 自下往上松手时小点刚进 rect 就吸，自上往下则容易冲过下缘判定失效。
/// 改为小点与理想对齐点的欧氏距离，容差内最近优先；
/// 同距优先参数槽 > C腔 > 链尾。判定仍小范围，不吸到别处。
/// 排名严格就近：宽捕获区只决定资格（区内可吸），名次按锚点到
/// 理想落点的真实欧氏距离，远处宽捕获目标不得抢赢就近目标。
fn find_snap(targets: &[SnapTarget], drag: &Block,
             drag_pos: egui::Pos2) -> Option<SnapTarget> {
    find_snap_zoom(targets, drag, drag_pos, 1.0)
}
/// zoom 版：容差保持屏幕像素恒定（画布容差 = 屏幕容差 / zoom），
/// 缩小视图时不至于吸不上、放大时不误吸
fn find_snap_zoom(targets: &[SnapTarget], drag: &Block,
             drag_pos: egui::Pos2, zoom: f32) -> Option<SnapTarget> {
    snap_candidate(targets, drag, drag_pos, zoom, 1.0).map(|h| h.target)
}

/// 接近中的吸附候选（动感反馈用）：radius_factor > 1 时在真正吸附
/// 容差外就提前给出候选，strength 随距离 0→1，松手判定仍只认
/// find_snap_zoom 的 1.0 倍容差，提示不改变吸附结果。
struct SnapHint {
    target: SnapTarget,
    strength: f32, // 0 刚进入提示圈，1 已在吸附容差内
}
fn snap_candidate(targets: &[SnapTarget], drag: &Block,
             drag_pos: egui::Pos2, zoom: f32,
             radius_factor: f32) -> Option<SnapHint> {
    // 模块定义与「程序开始」同属帽子类型，独立成链、不参与普通吸附：
    // 拖定义到帽子下方/链头/中间/链尾/C腔都不吸附（腔内装积木是
    // 别人吸进定义 body，不受此限）；定义上方/下方目标 collect 已不生成。
    if drag.is_hat_shape() && !drag.is_hat() { return None; }
    // 帽子块此前被整体排除：拖「程序开始」到链上方永远不建链，
    // 视觉堆叠成假连接。帽子只允许插入链头上方（其底边接链头），
    // 不进 C腔/链尾/链中间。
    let is_expr = drag.shape() == Shape::Expr;
    let drag_bool = drag.is_bool_expr();
    let drag_flex = matches!(drag.kind.as_str(), "var_get" | "module_call_expr");
    let mut best: Option<(f32, SnapTarget, f32, f32)> = None;
    for t in targets {
        // 锚点随吸附方向取对应边中点（左/上/下居中）
        let anchor = snap_anchor_for(t.kind, drag, drag_pos);
        // 宽捕获区距离：锚点在区内为 0，区外为切比雪夫超出量
        let zone_dist = |zone: egui::Rect| {
            let dx = (zone.left() - anchor.x).max(anchor.x - zone.right()).max(0.0);
            let dy = (zone.top() - anchor.y).max(anchor.y - zone.bottom()).max(0.0);
            dx.max(dy)
        };
        let (limit, penalty, ideal, zone) = match t.kind {
            SnapKind::Input | SnapKind::Input2 => {
                if !is_expr { continue; }
                // 形状互斥：布尔槽只收布尔/灵活块，数值槽不收布尔块
                if t.bool_slot && !drag_bool && !drag_flex { continue; }
                if !t.bool_slot && drag_bool && !drag_flex { continue; }
                // 左缘中点锚点对准槽中心（左侧居中插入）
                (16.0, 0.0, t.rect.center(), None)
            }
            SnapKind::HeaderInput => {
                // 表达式自上而下压到头部上方即入槽：捕获区为头部上方
                // 一带（锚点略压入头部 10px 内仍算），不靠槽中心精确对准。
                // 数学/数据/变量/模块表达式/传感器此前只有精确判定，
                // 左对齐拖下来毫无反应，与逻辑语句块的宽判定不对称。
                if !is_expr { continue; }
                if t.bool_slot && !drag_bool && !drag_flex { continue; }
                if !t.bool_slot && drag_bool && !drag_flex { continue; }
                let zone = egui::Rect::from_min_max(
                    egui::pos2(t.capture.left() - 16.0,
                               t.capture.top() - EXPR_H - 8.0),
                    egui::pos2(t.capture.right() + 8.0,
                               t.capture.top()));
                // 双槽时离哪个槽中心近选哪个
                let near = ((anchor.x - t.rect.center().x).abs() / 16.0).min(8.0);
                (4.0, 6.0 + near, t.rect.center(),
                 Some(zone_dist(zone)))
            }
            SnapKind::HatNext => {
                // 所有语句/C形块（含模块调用、扩展语句；定义除外）自上而下
                // 压到帽子上即真接帽子下方，不必停在帽子底边下方窄区
                if is_expr || drag.is_hat() { continue; }
                let zone = egui::Rect::from_min_max(
                    egui::pos2(t.capture.left() - 16.0, t.capture.top() - 20.0),
                    egui::pos2(t.capture.right() + 8.0,
                               t.capture.bottom() + 4.0));
                // 横向不能用顶边中点锚点进帽子捕获区判定：多层嵌套
                // 链越宽，顶边中点越靠右，左缘已与帽子对齐时中点仍在
                // 帽子区外，导致大链吸不上帽子、反过来拖小帽子到大链
                // 上方却能吸。横向改按实际连接的左缘对齐判定（24px，
                // 与链尾/插入上方一致，/4 折算到本目标 6px 限额），
                // 纵向保留压到帽子上的宽捕获。
                let dy = (zone.top() - anchor.y)
                    .max(anchor.y - zone.bottom()).max(0.0);
                let dx = (drag_pos.x - t.capture.left()).abs() / 4.0;
                (6.0, 2.0,
                 egui::pos2(t.rect.min.x + drag.chain_width() / 2.0,
                            t.rect.min.y + 8.0),
                 Some(dx.max(dy)))
            }
            SnapKind::AdoptInput => {
                // 语句自上而下压到独立表达式上：表达式收进语句参数槽
                if is_expr || drag.is_hat() || drag.is_hat_shape()
                    || !drag.has_param() { continue; }
                if drag.is_condition_slot() && !t.bool_slot && !t.flex {
                    continue;
                }
                if !drag.is_condition_slot() && t.bool_slot && !t.flex {
                    continue;
                }
                let zone = egui::Rect::from_min_max(
                    egui::pos2(t.capture.left() - 16.0,
                               t.capture.top() - drag.chain_height() - 16.0),
                    egui::pos2(t.capture.right() + 8.0, t.capture.bottom()));
                (6.0, 6.0,
                 egui::pos2(t.capture.min.x + drag.chain_width() / 2.0,
                            t.capture.min.y),
                 Some(zone_dist(zone)))
            }
            SnapKind::Body | SnapKind::Body2 => {
                if is_expr || drag.is_hat() { continue; }
                (24.0, 4.0,
                 t.rect.min + egui::vec2(drag.chain_width() / 2.0, 0.0),
                 None)
            }
            SnapKind::Next => {
                if is_expr || drag.is_hat() { continue; }
                (24.0, 8.0,
                 egui::pos2(t.rect.min.x + drag.chain_width() / 2.0,
                            t.rect.min.y + 8.0), None)
            }
            SnapKind::Before => {
                if is_expr { continue; }
                if drag.is_hat() && !t.path.is_empty() { continue; }
                // 理想落位：拖拽链底边贴目标顶边、左缘对齐；
                // 锚点（左缘中点）理想位置随拖拽链高上移。
                // 基础容差 24px 贴近才吸，与 Body/Next 一致；
                // 旧版 48px 再等比放大老远就吸，手感差
                (24.0, 2.0,
                 egui::pos2(t.rect.min.x + drag.chain_width() / 2.0,
                            t.rect.min.y), None)
            }
        };
        // 大小等比：大插小容差减小、小吸大容差放大
        let target_size = match t.kind {
            SnapKind::Input | SnapKind::Input2 | SnapKind::HeaderInput =>
                t.rect.size(),
            SnapKind::AdoptInput => t.capture.size(),
            _ => egui::vec2(t.rect.width(), BLOCK_H),
        };
        let limit = limit * snap_size_ratio(target_size, drag)
            / zoom.max(0.1);
        // 资格判定：宽捕获区（HeaderInput/HatNext/AdoptInput）内为 0、
        // 其余切比雪夫距离（方形容差，四方向及斜向接近同等容差，
        // 欧氏圆形容差在斜向带横向偏移时提前失效）
        let d = anchor - ideal;
        let gate = zone.unwrap_or_else(|| d.x.abs().max(d.y.abs()));
        if gate > limit * radius_factor { continue; }
        // 就近排名：按锚点到理想落点的真实欧氏距离选最近，
        // 资格距离不参与排名——旧版宽捕获区内距离记 0、只剩低
        // penalty，远处目标会抢赢真正就近的槽位/链尾，表现为
        // 偶尔跳到远处吸附；切比雪夫排名同理会让斜向远目标
        // （dx=dy=35，真实 49.5）抢赢正向近目标（dx=40）。
        // penalty 只作同距附近的种类 tie-break（槽 > 腔 > 链尾），
        // 缩小到 1/4，不再压过几 px 的真实距离差。
        let dist = (d.x * d.x + d.y * d.y).sqrt();
        let score = dist + penalty * 0.25;
        if best.as_ref().map(|(bs, _, _, _)| score < *bs).unwrap_or(true) {
            best = Some((score, t.clone(), gate, limit));
        }
    }
    best.map(|(_, target, dist, limit)| SnapHint {
        target,
        strength: (1.0 - (dist - limit).max(0.0)
            / (limit * (radius_factor - 1.0)).max(1.0)).clamp(0.0, 1.0),
    })
}

/// 落点预览矩形（画布坐标）：与 apply_snap 后拖拽块实际占据位置一致，
/// 动态光圈/影子/成功闪光都以它为准，不再画在判定区 rect 上
///（判定区是捕获带：链尾在宿主底边上方 8px、Before 是宿主本体、
/// AdoptInput 是表达式本体，与落点天然错位）。
fn snap_landing_rect(hint: &SnapHint, drag: &Block,
                     drag_pos: egui::Pos2) -> egui::Rect {
    snap_landing_rect_target(&hint.target, drag, drag_pos)
}
fn snap_landing_rect_target(t: &SnapTarget, drag: &Block,
                            drag_pos: egui::Pos2) -> egui::Rect {
    match t.kind {
        SnapKind::Input | SnapKind::Input2 | SnapKind::HeaderInput => {
            // 嵌入后槽宽按缩放后块宽撑开、槽左缘不动，块在新槽内居中
            //（与 draw_slot 一致）；旧版以旧槽中心居中，宽块会左溢出槽
            let scale = t.rect.height() / drag.height().max(1.0);
            let emb_w = drag.width() * scale;
            let ancestor = scale / EMBED_SCALE; // 祖先嵌入累积缩放
            let slot_w = (SLOT_W * ancestor).max(emb_w);
            egui::Rect::from_min_size(
                egui::pos2(t.rect.min.x + (slot_w - emb_w) / 2.0,
                           t.rect.min.y),
                egui::vec2(emb_w, t.rect.height()))
        }
        SnapKind::Body | SnapKind::Body2 => egui::Rect::from_min_size(
            t.rect.min, egui::vec2(drag.chain_width(), drag.chain_height())),
        SnapKind::Next | SnapKind::HatNext => egui::Rect::from_min_size(
            t.rect.min + egui::vec2(0.0, 8.0),
            egui::vec2(drag.chain_width(), drag.chain_height())),
        // 收纳表达式：拖拽块原地不动、表达式进它的槽，落点就是拖拽块当前位置
        SnapKind::AdoptInput => egui::Rect::from_min_size(
            drag_pos, egui::vec2(drag.chain_width(), drag.chain_height())),
        // 链头上方插入：拖拽链在旧链头上方；链中插入：拖拽链占据
        // 目标原位置、目标被推到其下方，落点与目标 rect 重合
        SnapKind::Before => egui::Rect::from_min_size(
            if t.path.is_empty() {
                egui::pos2(t.rect.min.x,
                           t.rect.min.y - drag.chain_height())
            } else { t.rect.min },
            egui::vec2(drag.chain_width(), drag.chain_height())),
    }
}

/// 矩形周长上的点（流光沿边框行走用），frac 0..1
fn rect_perimeter_point(rect: egui::Rect, frac: f32) -> egui::Pos2 {
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    let mut d = frac.rem_euclid(1.0) * 2.0 * (w + h);
    if d < w { return egui::pos2(rect.left() + d, rect.top()); }
    d -= w;
    if d < h { return egui::pos2(rect.right(), rect.top() + d); }
    d -= h;
    if d < w { return egui::pos2(rect.right() - d, rect.bottom()); }
    egui::pos2(rect.left(), rect.bottom() - (d - w))
}

/// 吸附接近反馈：落点影子 + 紧贴落点的呼吸光圈/边框流光。克制：单金色、alpha 随接近程度，默认静态无此层。
/// origin = canvas_rect.min + pan（画布坐标→屏幕的平移），zoom 为画布缩放。
fn draw_snap_hint(painter: &egui::Painter, hint: &SnapHint, drag: &Block,
                  drag_pos: egui::Pos2,
                  origin: egui::Pos2, zoom: f32, spring: f32, now: f64) {
    let to_screen = |r: egui::Rect| egui::Rect::from_min_size(
        origin + r.min.to_vec2() * zoom, r.size() * zoom);
    let strength = hint.strength;
    let breathe = 0.5 + 0.5 * (now as f32 * 4.2).sin(); // 约 0.67Hz 呼吸
    let glow = spring.clamp(0.0, 1.15) * (0.35 + 0.65 * strength);
    // 落点影子：拖拽块自身颜色半透明，布尔块画六边形、表达式胶囊
    let land = to_screen(snap_landing_rect(hint, drag, drag_pos));
    let fill_a = (26.0 + 64.0 * strength * glow) as u8;
    let fill = egui::Color32::from_rgba_unmultiplied(
        drag.colour[0], drag.colour[1], drag.colour[2], fill_a);
    let edge = egui::Color32::from_rgba_unmultiplied(
        255, 214, 100, (90.0 + 140.0 * strength * glow) as u8);
    if drag.is_bool_expr() {
        painter.add(egui::Shape::convex_polygon(
            hexagon_points(land), fill, egui::Stroke::new(1.6_f32, edge)));
    } else {
        let radius = if drag.shape() == Shape::Expr {
            land.height() / 2.0 } else { 9.0 * zoom };
        painter.rect_filled(land, radius, fill);
        painter.rect_stroke(land, radius, egui::Stroke::new(1.6_f32, edge));
    }
    // 动态光圈：紧贴落点影子外扩呼吸，与吸附后实际贴合位置重合；
    // 不再描判定区（捕获带与落点错位，光圈看起来没贴上）
    let expand = (1.5 + 2.5 * breathe) * glow;
    let hl = land.expand(expand);
    let hl_a = ((70.0 + 110.0 * breathe) * glow) as u8;
    let radius = (hl.height() / 2.0).min(14.0 * zoom + expand);
    painter.rect_stroke(hl, radius, egui::Stroke::new(2.0_f32,
        egui::Color32::from_rgba_unmultiplied(255, 214, 100, hl_a)));
    // 边框流光：一段亮弧沿高亮框周长缓慢行走（约 3 秒一圈）
    if glow > 0.15 {
        let head = (now as f32 * 0.33).rem_euclid(1.0);
        let seg = 0.14;
        let steps = 10;
        let mut prev = rect_perimeter_point(hl, head);
        for k in 1..=steps {
            let pt = rect_perimeter_point(hl, head + seg * k as f32 / steps as f32);
            let fade = 1.0 - k as f32 / steps as f32;
            painter.line_segment([prev, pt], egui::Stroke::new(2.4_f32,
                egui::Color32::from_rgba_unmultiplied(255, 236, 170,
                    (200.0 * fade * glow) as u8)));
            prev = pt;
        }
    }
}

/// 槽位已有手填文本被表达式替换时，把旧值弹成一块积木放回画布：
/// 数字→数字块、真/假→真假块、变量名→变量块，其余→文本块。
fn evicted_text_block(text: &str) -> Option<Block> {
    let v = text.trim();
    if v.is_empty() { return None; }
    if v.parse::<f64>().is_ok() {
        Some(Block::new("math_number", "数字", [48, 209, 88], v))
    } else if matches!(v, "真" | "假" | "True" | "False") {
        Some(Block::new("logic_bool", "真假", [255, 159, 10],
                        if matches!(v, "假" | "False") { "假" } else { "真" }))
    } else if v.chars().next().map(|c| c.is_alphabetic() || c == '_'
            || ('\u{4e00}' <= c && c <= '\u{9fff}')).unwrap_or(false)
        && v.chars().all(|c| c.is_alphanumeric() || c == '_'
            || ('\u{4e00}' <= c && c <= '\u{9fff}')) {
        Some(Block::var_block("var_get", format!("变量 {v}"),
                              [255, 55, 95], "", v))
    } else {
        Some(Block::new("text", "文本", [191, 90, 242], v))
    }
}

/// 把 canvas[drag] 吸附进 target，返回宿主链新下标；被顶出的旧表达式放回画布
fn apply_snap(canvas: &mut Vec<Block>, drag: usize,
              target: &SnapTarget) -> Option<usize> {
    if drag >= canvas.len() || target.head >= canvas.len() || drag == target.head {
        return None;
    }
    if target.kind == SnapKind::AdoptInput {
        let mut dragged = canvas.remove(drag);
        let t = if drag < target.head { target.head - 1 } else { target.head };
        if t >= canvas.len() || canvas[t].next.is_some() {
            canvas.push(dragged);
            return None;
        }
        let expr = canvas.remove(t);
        let mut evicted = dragged.input.take().map(|b| *b);
        if evicted.is_none() {
            let old_text = std::mem::take(&mut dragged.value);
            evicted = evicted_text_block(&old_text);
        } else {
            dragged.value.clear();
        }
        dragged.input = Some(Box::new(expr));
        let at = drag.min(t).min(canvas.len());
        let (ex, ey) = (dragged.x + dragged.width() + 24.0, dragged.y);
        canvas.insert(at, dragged);
        if let Some(mut old) = evicted {
            old.x = ex; old.y = ey;
            canvas.push(old);
        }
        return Some(at);
    }
    let dragged = canvas.remove(drag);
    let t = if drag < target.head { target.head - 1 } else { target.head };
    // 插入到目标块上方：拖拽链尾接目标块，原位置由拖拽链占据
    if target.kind == SnapKind::Before {
        let mut dragged = dragged;
        if target.path.is_empty() {
            // 链头上方：新链头为拖拽链，旧链头接在其尾
            let old = canvas.remove(t);
            dragged.x = old.x;
            dragged.y = old.y - dragged.chain_height();
            append_next(&mut dragged, old);
            canvas.insert(t, dragged);
            return Some(t);
        }
        let (parent_path, last) = target.path.split_at(target.path.len() - 1);
        let slot = canvas[t].get_mut_path(parent_path).and_then(|parent| {
            match last[0] {
                0 => Some(&mut parent.next),
                1 => Some(&mut parent.body),
                4 => Some(&mut parent.body2),
                _ => None,
            }
        });
        return match slot {
            Some(slot) => match slot.take() {
                Some(old) => {
                    append_next(&mut dragged, *old);
                    *slot = Some(Box::new(dragged));
                    Some(t)
                }
                None => { canvas.push(dragged); None }
            },
            None => { canvas.push(dragged); None }
        };
    }
    let mut evicted: Option<Block> = None;
    // 比较块左右槽的 target.path 末尾带 2/3，host 应为比较块本身
    let host_path: Vec<u8> = match target.kind {
        SnapKind::Input2 => target.path[..target.path.len() - 1].to_vec(),
        SnapKind::HeaderInput
            if matches!(target.path.last(), Some(&2) | Some(&3))
                && canvas[t].get_path(&target.path[..target.path.len() - 1])
                    .map(|b| b.is_binary_expr() || b.is_unary_expr())
                    .unwrap_or(false) =>
            target.path[..target.path.len() - 1].to_vec(),
        SnapKind::Input
            if target.path.last() == Some(&2)
                && canvas[t].get_path(&target.path[..target.path.len() - 1])
                    .map(|b| b.is_binary_expr() || b.is_unary_expr())
                    .unwrap_or(false) =>
            target.path[..target.path.len() - 1].to_vec(),
        _ => target.path.clone(),
    };
    if let Some(host) = canvas[t].get_mut_path(&host_path) {
        match target.kind {
            SnapKind::Before | SnapKind::AdoptInput => unreachable!(), // 上方已处理
            SnapKind::Next | SnapKind::HatNext => append_next(host, dragged),
            SnapKind::Body => match &mut host.body {
                Some(body) => append_next(body, dragged),
                None => host.body = Some(Box::new(dragged)),
            },
            SnapKind::Body2 => match &mut host.body2 {
                Some(body2) => append_next(body2, dragged),
                None => host.body2 = Some(Box::new(dragged)),
            },
            SnapKind::Input | SnapKind::HeaderInput
                if target.kind == SnapKind::HeaderInput
                    && target.path.last() == Some(&3)
                    && (host.is_binary_expr()) => {
                // 头部捕获入双槽右框
                evicted = host.input2.take().map(|b| *b);
                if evicted.is_none() {
                    let old_text = std::mem::take(&mut host.right_text);
                    evicted = evicted_text_block(&old_text);
                } else {
                    host.right_text.clear();
                }
                host.input2 = Some(Box::new(dragged));
            }
            SnapKind::Input | SnapKind::HeaderInput => {
                evicted = host.input.take().map(|b| *b);
                if evicted.is_none() {
                    // 比较/单槽左值或语句参数槽已有手填值（如 10）：
                    // 替换时弹成旧块，不静默吞掉；槽文本清空防拆下后复活
                    let old_text = if host.is_binary_expr() || host.is_unary_expr() {
                        std::mem::take(&mut host.left_text)
                    } else {
                        std::mem::take(&mut host.value)
                    };
                    evicted = evicted_text_block(&old_text);
                } else if host.is_binary_expr() || host.is_unary_expr() {
                    host.left_text.clear();
                }
                host.input = Some(Box::new(dragged));
            }
            SnapKind::Input2 => {
                evicted = host.input2.take().map(|b| *b);
                if evicted.is_none() {
                    let old_text = std::mem::take(&mut host.right_text);
                    evicted = evicted_text_block(&old_text);
                } else {
                    host.right_text.clear();
                }
                host.input2 = Some(Box::new(dragged));
            }
        }
    } else {
        canvas.push(dragged); // 宿主路径失效时放回画布，不丢积木
        return None;
    }
    if let Some(mut old) = evicted {
        old.x = canvas[t].x + canvas[t].width() + 24.0;
        old.y = canvas[t].y;
        canvas.push(old);
    }
    Some(t)
}

fn append_next(block: &mut Block, new: Block) {
    if let Some(next) = &mut block.next {
        append_next(next, new);
    } else {
        block.next = Some(Box::new(new));
    }
}

/// 嵌入槽矩形（code=2 为 input，code=3 为 input2），与绘制 draw_slot 一致：
/// 双槽表达式左右框 / 单槽表达式槽 / 语句·C形头部参数槽，其余无嵌入槽
fn embedded_slot_rect(block: &Block, origin: egui::Pos2, code: u8)
    -> Option<egui::Rect> {
    match code {
        3 if block.is_binary_expr() => Some(block.cmp_right_rect(origin)),
        2 if block.is_binary_expr() => Some(block.cmp_left_rect(origin)),
        2 if block.is_unary_expr() => Some(block.not_slot_rect(origin)),
        2 if block.shape() != Shape::Expr && block.has_param() =>
            Some(block.slot_rect(origin)),
        _ => None,
    }
}

/// 递归命中测试：返回被按下的具体子积木路径（0=next, 1=body, 2=input,
/// 3=input2, 4=body2），统一最深层优先：
/// 嵌入表达式（递归其内层槽）> C形内部/否则腔 > 下方链 > 本体。
/// 拖拽拆卸、右键菜单、双击菜单、工作区空白判定共用此函数，
/// 保证点在最内层积木上时命中的就是它本身，不被外层参数槽截胡
/// （旧版父块先判 slot_rect 命中就返回整个嵌入块，如变量 A 嵌在
/// 比较块里、比较块嵌在如果条件槽里时，拉变量却拉出整个判断）。
/// 嵌入块按 EMBED_SCALE 缩放绘制，坐标逆变换回嵌入块坐标系再递归；
/// 点在槽内但嵌入块空白/运算符区时递归落到嵌入块本体，
/// 点在槽边距（嵌入块之外）时命中嵌入块整体。
/// origin/point 均为画布坐标（未缩放）。
fn hit_path(block: &Block, origin: egui::Pos2, point: egui::Pos2,
            path: &mut Vec<u8>) -> Option<Vec<u8>> {
    // 1) 最深层：嵌入表达式及其内层槽
    for code in [2u8, 3] {
        let embedded = if code == 2 { &block.input } else { &block.input2 };
        if let (Some(e), Some(slot)) =
            (embedded, embedded_slot_rect(block, origin, code)) {
            if slot.contains(point) {
                let eo = if code == 2 { block.input_origin(origin) }
                         else { block.input2_origin(origin) };
                let scale = slot.height() / e.height();
                let local = eo + (point - eo) / scale;
                path.push(code);
                let hit = hit_path(e, eo, local, path);
                path.pop();
                if hit.is_some() { return hit; }
                let mut p = path.clone(); p.push(code); return Some(p);
            }
        }
    }
    // 2) C形内部 / 否则腔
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
    // 3) 下方拼接链
    if let Some(next) = &block.next {
        path.push(0);
        let hit = hit_path(next, origin + egui::vec2(0.0, block.height()), point, path);
        path.pop();
        if hit.is_some() { return hit; }
    }
    // 4) 本体
    if egui::Rect::from_min_size(origin, egui::vec2(block.width(), block.height()))
        .contains(point) {
        return Some(path.clone());
    }
    None
}

/// 递归查找被点击的可填参数槽：返回 (子积木路径, 字段)。
/// 语句/C形参数槽、比较块左右框、数字块本体都可直接点击填值；
/// 已嵌入表达式的槽不编辑文本（改去编辑嵌入块自身的槽）。
/// 层级顺序与 hit_path 一致：嵌入内层 > C腔 > 下方链 > 本体槽。
fn find_slot(block: &Block, origin: egui::Pos2, point: egui::Pos2,
             path: &mut Vec<u8>) -> Option<(Vec<u8>, EditField)> {
    // 与 hit_path 同一最深层优先原则：先查嵌入表达式的内层槽。
    // 必须以槽矩形为门控再做缩放逆变换，否则点在标签/body/next 时
    // 逆变换坐标可能误落进内层槽；点在已嵌入槽内而内层无可填槽时
    // 直接返回 None（该槽已被嵌入元素占用，不填文本、不穿透外层）。
    for code in [2u8, 3] {
        let embedded = if code == 2 { &block.input } else { &block.input2 };
        if let (Some(e), Some(slot)) =
            (embedded, embedded_slot_rect(block, origin, code)) {
            if slot.contains(point) {
                let eo = if code == 2 { block.input_origin(origin) }
                         else { block.input2_origin(origin) };
                let scale = slot.height() / e.height();
                let local = eo + (point - eo) / scale;
                path.push(code);
                let hit = find_slot(e, eo, local, path);
                path.pop();
                return hit;
            }
        }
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

/// 沿路径计算子积木相对链头原点的偏移（画布坐标）。
/// 嵌入路径（2/3）下子积木按 EMBED_SCALE 缩放绘制，其内部偏移
/// 必须同步缩放，否则拆卸抓取点/内联编辑浮层与画面错位、积木跳位。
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
        3 => block.input2_origin(egui::Pos2::ZERO)
            + match &block.input2 {
                Some(e) => path_origin(e, &path[1..]).to_vec2() * EMBED_SCALE,
                None => egui::Vec2::ZERO,
            },
        _ => block.input_origin(egui::Pos2::ZERO)
            + match &block.input {
                Some(e) => path_origin(e, &path[1..]).to_vec2() * EMBED_SCALE,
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
    let stroke = hex(block.colour, (0.69 - depth as f32 * 0.06).max(0.40));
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
            if block.is_hat_shape() {
                // 定义帽子外型：与程序开始同款圆顶、无上凹口，保留 C 腔；
                // 底栏无下凸口，独立成链不接普通链
                format!("M 1 {hb} Q 1 2 {dome} 2 H {wr} Q {w1} 2 {w1} 12 \
                         V {y1a} Q {w1} {y1} {wr} {y1} H {indr} \
                         Q {ind} {y1} {ind} {y1b} V {y2a} Q {ind} {y2} {indr} {y2} \
                         H {wr} Q {w1} {y2} {w1} {y2b} V {tb} \
                         Q {w1} {t1} {wr} {t1} H 9 Q 1 {t1} 1 {tb} Z",
                    dome = (w * 0.38).max(46.0), hb = BLOCK_H - 11.0,
                    wr = w - 9.0, w1 = w - 1.0, y1a = y1 - 9.0,
                    ind = INDENT + 2.0, indr = INDENT + 10.0,
                    y1b = y1 + 8.0, y2a = y2 - 8.0, y2b = y2 + 9.0,
                    tb = total - 9.0, t1 = total - 1.0)
            } else if block.has_else_branch() {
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
        Shape::CBlock => block.height()
            + if block.is_hat_shape() { 0.0 } else { 6.0 },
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
    if cache.len() > 512 { cache.clear(); } // 防长期会话纹理只增不减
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
                    egui::Stroke::new(1.2_f32,
                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 60))));
            } else {
                painter.rect_filled(slot, slot.height() / 2.0, egui::Color32::WHITE);
                painter.rect_stroke(slot, slot.height() / 2.0,
                    egui::Stroke::new(1.0_f32,
                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 55)));
            }
            painter.with_clip_rect(slot).text(
                slot.center(), egui::Align2::CENTER_CENTER, text,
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
                        egui::Align2::LEFT_CENTER,
                        match block.kind.as_str() {
                            "range" => tr("范围", "range"),
                            "random" => tr("随机", "random"),
                            _ => &block.label,
                        }, 14.5, zoom);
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
            let label_y = if block.is_hat_shape() { BLOCK_H*zoom/2.0 + 4.0*zoom }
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
                let cavity_a = (26 + depth * 12).min(64) as u8;
                painter.rect_filled(cavity, 8.0*zoom,
                    egui::Color32::from_rgba_unmultiplied(
                        block.colour[0], block.colour[1], block.colour[2], cavity_a));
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
                        egui::Align2::LEFT_CENTER, tr("否则", "else"), 15.5, zoom);
                    let cavity2 = egui::Rect::from_min_size(
                        origin + egui::vec2((INDENT + 2.0)*zoom,
                            (else_y + ELSE_BAR)*zoom),
                        egui::vec2((block.width() - INDENT - 8.0)*zoom,
                                   block.body2_h()*zoom));
                    painter.rect_filled(cavity2, 8.0*zoom,
                        egui::Color32::from_rgba_unmultiplied(
                            block.colour[0], block.colour[1], block.colour[2], cavity_a));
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



// ---------- 选中描边：贴合积木真实轮廓 ----------
// 不再用包围盒粗黄框（圆角与积木不一致、胶囊块显得笨重）：
// 沿 block_svg 同一条轮廓路径描细金线 + 两层低透明微光，
// 胶囊/六边形/C形凹腔/帽子/语句凸凹口都贴合。
fn outline_quad(pts: &mut Vec<egui::Vec2>, ctrl: egui::Vec2, end: egui::Vec2) {
    let start = *pts.last().unwrap();
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        let a = start + (ctrl - start) * t;
        let b = ctrl + (end - ctrl) * t;
        pts.push(a + (b - a) * t);
    }
}
/// 积木轮廓点列（本地坐标，与 block_svg 路径一致）
fn block_outline_points(block: &Block) -> Vec<egui::Vec2> {
    let w = block.width();
    let mut pts: Vec<egui::Vec2> = Vec::new();
    let push = |pts: &mut Vec<egui::Vec2>, x: f32, y: f32| {
        pts.push(egui::vec2(x, y));
    };
    if block.is_bool_expr() {
        // 布尔六边形尖角
        let h = EXPR_H;
        let tip = h / 2.0;
        for (x, y) in [(tip, 1.0), (w - tip, 1.0), (w - 1.0, h / 2.0),
                       (w - tip, h - 1.0), (tip, h - 1.0), (1.0, h / 2.0)] {
            push(&mut pts, x, y);
        }
    } else if block.is_hat() {
        let h = BLOCK_H;
        let (wr, w1, hb, h1) = (w - 11.0, w - 1.0, h - 11.0, h - 1.0);
        push(&mut pts, 1.0, hb);
        outline_quad(&mut pts, egui::vec2(1.0, 2.0),
                     egui::vec2((w * 0.38).max(46.0), 2.0));
        push(&mut pts, wr, 2.0);
        outline_quad(&mut pts, egui::vec2(w1, 2.0), egui::vec2(w1, 12.0));
        push(&mut pts, w1, hb);
        outline_quad(&mut pts, egui::vec2(w1, h1), egui::vec2(wr, h1));
        for (x, y) in [(44.0, h1), (39.0, h + 5.0), (23.0, h + 5.0),
                       (18.0, h1), (11.0, h1)] {
            push(&mut pts, x, y);
        }
        outline_quad(&mut pts, egui::vec2(1.0, h1), egui::vec2(1.0, hb));
    } else { match block.shape() {
        Shape::Expr => {
            // 胶囊：左右半圆弧，圆角半径 = 半高，与本体一致
            let h = EXPR_H;
            let rad = (h - 2.0) / 2.0;
            let cy = h / 2.0;
            for (cx, a0) in [(w - rad - 1.0, -std::f32::consts::FRAC_PI_2),
                             (rad + 1.0, std::f32::consts::FRAC_PI_2)] {
                for i in 0..=10 {
                    let a = a0 + i as f32 / 10.0 * std::f32::consts::PI;
                    push(&mut pts, cx + rad * a.cos(), cy + rad * a.sin());
                }
            }
        }
        Shape::Statement => {
            let h = BLOCK_H;
            let (wr, w1, hb, h1) = (w - 11.0, w - 1.0, h - 11.0, h - 1.0);
            for (x, y) in [(11.0, 1.0), (18.0, 1.0), (23.0, 7.0),
                           (39.0, 7.0), (44.0, 1.0), (wr, 1.0)] {
                push(&mut pts, x, y);
            }
            outline_quad(&mut pts, egui::vec2(w1, 1.0), egui::vec2(w1, 11.0));
            push(&mut pts, w1, hb);
            outline_quad(&mut pts, egui::vec2(w1, h1), egui::vec2(wr, h1));
            for (x, y) in [(44.0, h1), (39.0, h + 5.0), (23.0, h + 5.0),
                           (18.0, h1), (11.0, h1)] {
                push(&mut pts, x, y);
            }
            outline_quad(&mut pts, egui::vec2(1.0, h1), egui::vec2(1.0, hb));
            push(&mut pts, 1.0, 11.0);
            outline_quad(&mut pts, egui::vec2(1.0, 1.0), egui::vec2(11.0, 1.0));
        }
        Shape::CBlock => {
            // C形：头部 -> 内凹腔（双腔含否则横栏）-> 底栏，凹口/凸口同本体
            let total = block.height();
            let (wr, w1) = (w - 9.0, w - 1.0);
            let (ind, indr) = (INDENT + 2.0, INDENT + 10.0);
            let y1 = BLOCK_H;
            let y2 = BLOCK_H + block.body_h();
            if block.is_hat_shape() {
                // 定义帽子圆顶（与程序开始同款），无上凹口
                push(&mut pts, 1.0, BLOCK_H - 11.0);
                outline_quad(&mut pts, egui::vec2(1.0, 2.0),
                             egui::vec2((w * 0.38).max(46.0), 2.0));
                push(&mut pts, wr, 2.0);
                outline_quad(&mut pts, egui::vec2(w1, 2.0),
                             egui::vec2(w1, 12.0));
            } else {
                for (x, y) in [(9.0, 1.0), (18.0, 1.0), (23.0, 7.0),
                               (39.0, 7.0), (44.0, 1.0), (wr, 1.0)] {
                    push(&mut pts, x, y);
                }
                outline_quad(&mut pts, egui::vec2(w1, 1.0),
                             egui::vec2(w1, 9.0));
            }
            push(&mut pts, w1, y1 - 9.0);
            outline_quad(&mut pts, egui::vec2(w1, y1), egui::vec2(wr, y1));
            push(&mut pts, indr, y1);
            outline_quad(&mut pts, egui::vec2(ind, y1), egui::vec2(ind, y1 + 8.0));
            push(&mut pts, ind, y2 - 8.0);
            outline_quad(&mut pts, egui::vec2(ind, y2), egui::vec2(indr, y2));
            push(&mut pts, wr, y2);
            outline_quad(&mut pts, egui::vec2(w1, y2), egui::vec2(w1, y2 + 9.0));
            if block.has_else_branch() {
                let y3 = y2 + ELSE_BAR;
                let y4 = y3 + block.body2_h();
                push(&mut pts, w1, y3 - 9.0);
                outline_quad(&mut pts, egui::vec2(w1, y3), egui::vec2(wr, y3));
                push(&mut pts, indr, y3);
                outline_quad(&mut pts, egui::vec2(ind, y3),
                             egui::vec2(ind, y3 + 8.0));
                push(&mut pts, ind, y4 - 8.0);
                outline_quad(&mut pts, egui::vec2(ind, y4),
                             egui::vec2(indr, y4));
                push(&mut pts, wr, y4);
                outline_quad(&mut pts, egui::vec2(w1, y4),
                             egui::vec2(w1, y4 + 9.0));
            }
            push(&mut pts, w1, total - 9.0);
            outline_quad(&mut pts, egui::vec2(w1, total - 1.0),
                         egui::vec2(wr, total - 1.0));
            if block.is_hat_shape() {
                // 定义底栏无下凸口，左侧直边回圆顶起点闭合
                push(&mut pts, 9.0, total - 1.0);
                outline_quad(&mut pts, egui::vec2(1.0, total - 1.0),
                             egui::vec2(1.0, total - 9.0));
            } else {
                for (x, y) in [(44.0, total - 1.0), (39.0, total + 5.0),
                               (23.0, total + 5.0), (18.0, total - 1.0),
                               (9.0, total - 1.0)] {
                    push(&mut pts, x, y);
                }
                outline_quad(&mut pts, egui::vec2(1.0, total - 1.0),
                             egui::vec2(1.0, total - 9.0));
                push(&mut pts, 1.0, 9.0);
                outline_quad(&mut pts, egui::vec2(1.0, 1.0),
                             egui::vec2(9.0, 1.0));
            }
        }
    } }
    pts
}
/// 选中描边：整条链逐块贴轮廓，细金线 + 柔和微光（克制，不抢本体）
fn draw_selection_outline(painter: &egui::Painter, block: &Block,
                          origin: egui::Pos2, zoom: f32) {
    if let Some(next) = &block.next {
        draw_selection_outline(painter, next,
            origin + egui::vec2(0.0, block.height() * zoom), zoom);
    }
    let mut pts: Vec<egui::Pos2> = block_outline_points(block).iter()
        .map(|p| origin + *p * zoom).collect();
    if let Some(first) = pts.first().copied() { pts.push(first); }
    // 微光两层低透明宽描边垫底，核心细线收尾
    for (width, alpha) in [(5.5_f32, 26_u8), (3.2, 52), (1.6, 235)] {
        painter.add(egui::Shape::line(pts.clone(), egui::Stroke::new(
            (width * zoom).max(1.0),
            egui::Color32::from_rgba_unmultiplied(255, 201, 92, alpha))));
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
fn menu_options(ui: &mut egui::Ui, options: &[&str], cur: &str)
    -> (Option<String>, egui::Rect) {
    let mut chosen = None;
    let resp = ui.horizontal_wrapped(|ui| {
        for op in options {
            if ui.selectable_label(*op == cur, *op).clicked() {
                chosen = Some(op.to_string());
            }
        }
    });
    (chosen, resp.response.rect)
}

/// 子功能面板分节标题 + 分割线
fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(title).size(12.0)
        .color(ui.visuals().weak_text_color()));
    ui.separator();
    ui.add_space(4.0);
}

/// 语言切换小地球图标：圆 + 经线椭圆 + 纬线，纯绘制无 emoji
/// （防豆腐块）；旁标当前语言 EN/中文，点击切换中/英。
fn globe_language_button(ui: &mut egui::Ui, en: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(58.0, 30.0), egui::Sense::click());
    let painter = ui.painter();
    let center = egui::pos2(rect.left() + 16.0, rect.center().y);
    let ink = if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.visuals().text_color()
    } else { ui.visuals().weak_text_color() };
    if resp.hovered() {
        painter.rect_filled(rect, 8.0,
            egui::Color32::from_rgba_unmultiplied(120, 170, 255, 28));
    }
    let stroke = egui::Stroke::new(1.5_f32, ink);
    let r = 10.0;
    painter.circle_stroke(center, r, stroke);
    // 经线：两条竖椭圆弧（用折线近似）
    for k in [-0.55_f32, 0.0, 0.55] {
        let pts: Vec<egui::Pos2> = (0..=20).map(|i| {
            let a = -std::f32::consts::FRAC_PI_2
                + i as f32 / 20.0 * std::f32::consts::PI;
            egui::pos2(center.x + k * r * a.cos(),
                       center.y + r * a.sin())
        }).collect();
        painter.add(egui::Shape::line(pts, stroke));
    }
    // 纬线：上下两条横弧 + 赤道
    for k in [-0.5_f32, 0.0, 0.5] {
        let y = center.y + k * r;
        let half = r * (1.0 - k * k).sqrt();
        let pts: Vec<egui::Pos2> = (0..=20).map(|i| {
            let t = i as f32 / 20.0 * 2.0 - 1.0;
            egui::pos2(center.x + t * half,
                       y + (1.0 - t * t) * 2.0 * k.signum())
        }).collect();
        painter.add(egui::Shape::line(pts, stroke));
    }
    painter.text(egui::pos2(rect.left() + 31.0, rect.center().y),
        egui::Align2::LEFT_CENTER, if en { "EN" } else { "中文" },
        egui::FontId::proportional(13.0), ink);
    resp.on_hover_text(if en { "Language: English (click for 中文)" }
                       else { "语言：中文（点击切换 English）" })
        .clicked()
}

/// 模块面板入口：底部无文字图标按钮（芯片图标 + 悬停提示），克制优雅
fn module_panel_entry(ui: &mut egui::Ui) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(46.0, 46.0), egui::Sense::click());
    let painter = ui.painter();
    let center = rect.center();
    let accent = egui::Color32::from_rgb(255, 179, 64);
    let base = ui.visuals().weak_text_color();
    let ink = if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.visuals().text_color()
    } else { base };
    // 悬停/按下：柔和圆形底 + 细环，默认完全静态无底
    if resp.is_pointer_button_down_on() {
        painter.circle_filled(center, 21.0,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64, 42));
    } else if resp.hovered() {
        painter.circle_filled(center, 21.0,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64, 26));
        painter.circle_stroke(center, 21.0, egui::Stroke::new(1.0_f32,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64, 110)));
    }
    // 芯片本体：圆角方框 + 内芯
    let chip = egui::Rect::from_center_size(center, egui::vec2(21.0, 21.0));
    painter.rect_stroke(chip, 5.0, egui::Stroke::new(1.6_f32, ink));
    let core = egui::Rect::from_center_size(center, egui::vec2(9.0, 9.0));
    painter.rect_filled(core, 2.5,
        egui::Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 90));
    // 引脚：四边各三根短线
    let pin = egui::Stroke::new(1.6_f32, ink);
    for off in [-6.0_f32, 0.0, 6.0] {
        painter.line_segment([egui::pos2(center.x + off, chip.top() - 4.5),
            egui::pos2(center.x + off, chip.top())], pin);
        painter.line_segment([egui::pos2(center.x + off, chip.bottom()),
            egui::pos2(center.x + off, chip.bottom() + 4.5)], pin);
        painter.line_segment([egui::pos2(chip.left() - 4.5, center.y + off),
            egui::pos2(chip.left(), center.y + off)], pin);
        painter.line_segment([egui::pos2(chip.right(), center.y + off),
            egui::pos2(chip.right() + 4.5, center.y + off)], pin);
    }
    // 右下小圆点：导入/添加的单强调色标记
    painter.circle_filled(egui::pos2(chip.right() + 3.0, chip.bottom() + 3.0),
        3.2, accent);
    let resp = resp.on_hover_text(tr("模块面板 · 导入开发板", "Modules · Import board"));
    resp.clicked()
}

enum FlyoutAction { None, Clicked, DragStarted(egui::Vec2) }

/// 面板内积木是否过长需截断（悬停浮层完整预览）
fn flyout_truncated(block_w: f32, avail_w: f32) -> bool { block_w > avail_w }

/// 面板里一块积木预览（错峰入场）：点击生成，或按住拖出生成
fn flyout_block(ui: &mut egui::Ui, ctx: &egui::Context, cache: &mut TexCache,
                b: &Block, bi: usize, now: f64, open_time: f64) -> FlyoutAction {
    // 一体化长列表只对前 12 块做错峰入场，后面大类不延迟
    let _ = (now, open_time, bi);
    let prog = 1.0; // 默认静态显示，无入场动画（学 Scratch）
    // 长积木学 Scratch：面板内按原大小截断显示（不缩小），
    // 悬停时浮层完整预览，拖出后拖影/落点本就完整
    let avail_w = ui.available_width().max(60.0);
    let truncated = flyout_truncated(b.width(), avail_w);
    let scale = 1.0;
    let size = egui::vec2(b.width().min(avail_w), b.height() + 8.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect.expand(16.0));
    let offset = egui::vec2(-(1.0 - prog) * 28.0, (1.0 - prog) * 10.0);
    // 长列表只绘制视口内积木，滚动不掉帧
    if rect.intersects(ui.clip_rect()) {
        // 入场只做位移不改缩放，避免每帧纹理缓存失效重渲染 SVG（掉帧主因）
        // 截断块用 rect 本身作裁剪区，超出面板部分不画
        let draw_painter = if truncated { ui.painter_at(rect) } else { painter.clone() };
        draw_block(ctx, cache, &draw_painter, b, rect.min + offset, scale);
        if truncated {
            // 右缘渐隐 + 省略号，提示后面还有内容
            for i in 0..4 {
                let x = rect.right() - 28.0 + i as f32 * 7.0;
                painter.rect_filled(
                    egui::Rect::from_min_size(egui::pos2(x, rect.top()),
                        egui::vec2(7.0, rect.height())),
                    0.0, { let bg = ui.visuals().panel_fill;
                        egui::Color32::from_rgba_unmultiplied(
                            bg.r(), bg.g(), bg.b(), 40 + i * 45) });
            }
            painter.text(egui::pos2(rect.right() - 12.0, rect.center().y),
                egui::Align2::CENTER_CENTER, "…",
                egui::FontId::proportional(18.0), egui::Color32::WHITE);
        }
    }
    if resp.hovered() && !truncated {
        draw_selection_outline(&painter, b, rect.min + offset, scale);
        if truncated && !resp.dragged() {
            // 悬停浮层：置顶完整预览 + 名称提示；纯绘制不拦截操作，
            // 鼠标移开即消失（下帧不再绘制）
            let screen = ctx.screen_rect();
            let pscale = ((screen.width() - 48.0) / b.width())
                .min((screen.height() - 96.0) / b.height()).min(1.0).max(0.3);
            let name = if b.label.is_empty() { b.kind.as_str() } else { b.label.as_str() };
            let inner_w = (b.width() * pscale).max(Block::text_w(name));
            let box_size = egui::vec2(inner_w + 24.0, b.height() * pscale + 48.0);
            let mut pos = egui::pos2(rect.right() + 14.0, rect.top());
            if pos.x + box_size.x > screen.right() - 8.0 {
                pos.x = rect.left() - 14.0 - box_size.x;
            }
            pos.x = pos.x.clamp(screen.left() + 8.0,
                (screen.right() - 8.0 - box_size.x).max(screen.left() + 8.0));
            pos.y = pos.y.clamp(screen.top() + 8.0,
                (screen.bottom() - 8.0 - box_size.y).max(screen.top() + 8.0));
            let fg = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground, egui::Id::new("flyout_hover_preview")));
            let box_rect = egui::Rect::from_min_size(pos, box_size);
            fg.rect_filled(box_rect, 12.0, ui.visuals().window_fill);
            fg.rect_stroke(box_rect, 12.0, ui.visuals().window_stroke);
            fg.text(pos + egui::vec2(12.0, 8.0), egui::Align2::LEFT_TOP,
                name, egui::FontId::proportional(14.0), ui.visuals().text_color());
            draw_block(ctx, cache, &fg, b, pos + egui::vec2(12.0, 36.0), pscale);
            ctx.request_repaint();
        }
    }
    ui.add_space(8.0);
    if resp.drag_started() {
        // 抓取点在积木坐标系中的偏移，拖影/落点换算用
        let pointer = ctx.input(|i| i.pointer.press_origin())
            .or_else(|| ctx.pointer_latest_pos()).unwrap_or(rect.min);
        FlyoutAction::DragStarted((pointer - rect.min) / scale)
    } else if resp.clicked() {
        FlyoutAction::Clicked
    } else {
        FlyoutAction::None
    }
}


/// 积木搜索别名：学生常用说法/英文名，补充标签本身没有的词
fn block_search_alias(kind: &str) -> &'static str {
    if kind.starts_with("hw_pin") || kind.starts_with("hw_digital")
        || kind.starts_with("hw_analog") || kind.starts_with("hw_pwm") {
        return "硬件 引脚 高电平 低电平 输入 输出 上拉 下拉 模拟 PWM 占空比 pin gpio adc";
    }
    if kind.starts_with("hw_serial") {
        return "硬件 串口 通信 波特率 发送 接收 serial uart";
    }
    if kind.starts_with("hw_i2c") { return "硬件 I2C 总线 地址 寄存器 扫描"; }
    if kind.starts_with("hw_spi") { return "硬件 SPI 总线 传输 片选"; }
    if kind.starts_with("hw_delay") || kind.starts_with("hw_millis")
        || kind.starts_with("hw_micros") || kind.starts_with("hw_timer") {
        return "硬件 延时 等待 定时器 毫秒 微秒 delay timer millis";
    }
    if kind.starts_with("hw_interrupt") {
        return "硬件 中断 触发 上升沿 下降沿 interrupt irq";
    }
    if kind.starts_with("ext_led") { return "LED 灯 光 亮度 闪烁"; }
    if kind.starts_with("ext_buzzer") { return "蜂鸣器 音乐 音符 旋律 声音"; }
    if kind.starts_with("ext_motor") { return "电机 马达 转动 编码器"; }
    if kind.starts_with("ext_display") { return "显示屏 屏幕 OLED 文本"; }
    if kind.starts_with("ext_joy") { return "摇杆 按键 方向 手柄"; }
    if kind.starts_with("ext_wifi") { return "WiFi 物联网 网络 连接 消息"; }
    if kind.starts_with("ext_car") { return "小车 移动 前进 转弯"; }
    if kind.starts_with("ext_sensor") { return "传感器 超声波 巡线 光线 温度"; }
    if kind.starts_with("ext_servo") { return "舵机 角度"; }
    match kind {
        "program_start" => "开始 入口 绿旗 start hat",
        "if" | "if_else" | "elif" => "条件判断 那么 否则 else elif 判断",
        "logic_op" | "logic_not" | "logic_bool" => "逻辑 与 或 非 真 假 and or not true false 布尔",
        "text_print" => "打印 显示 print 输出",
        "time_wait" => "延时 暂停 sleep wait 毫秒",
        "repeat" => "循环 次数 for 重复执行",
        "while" | "repeat_until" => "循环 条件 until while 重复执行直到 直到",
        "for_each" => "遍历 循环 for each",
        "range" => "范围 区间 range",
        "break" => "跳出 退出 break",
        "continue" => "继续 下一次 continue",
        "math_number" => "数字 数值 number",
        "compare" => "比较 大于 小于 等于 不等式 判断",
        "math_arith" => "运算 加 减 乘 除 取余 四则",
        "random" => "随机数 random",
        "math_func" | "math_round" => "数学函数 绝对值 取整 四舍五入 平方根 三角 对数",
        "text_join" | "text_char" | "text_len" | "text_contains" => "文本 字符串 连接 字符 长度 包含",
        "list_create" | "list_append" | "list_get" | "list_len" => "列表 数组 list 添加 取项 长度",
        "text" => "文本 字符串 string",
        "input" => "输入 input",
        "var_set" | "var_change" | "var_get" => "变量 赋值 增加 取值 variable",
        "module_def" | "module_call" | "module_call_expr" => "模块 函数 定义 调用 function",
        "class_def" | "method_def" | "method_call" | "attr_get"
        | "attr_set" => "类 对象 方法 属性 class object self 实例",
        "return" => "返回 return",
        "comment" => "注释 comment",
        k if k.starts_with("ext_car_") => "小车 智能小车 前进 后退 左转 右转 停止 速度 car 扩展",
        k if k.starts_with("ext_sensor_") => "传感器 超声波 巡线 光线 温度 按键 sensor 扩展",
        k if k.starts_with("ext_servo_") => "舵机 角度 速度 servo 扩展",
        _ => "",
    }
}

/// 搜索匹配：空格分多个关键词，全部命中才算（积木名/分类/分节/别名，中文子串）
fn block_matches_search(query: &str, cat: &str, section: &str, b: &Block) -> bool {
    let hay = format!("{} {} {} {} {}", b.label, cat, section, b.kind,
                       block_search_alias(&b.kind)).to_lowercase();
    query.to_lowercase().split_whitespace()
        .all(|kw| hay.contains(kw))
}

// ---------- 应用 ----------
/// 存档文件格式（JSON）
#[derive(Clone, Serialize, Deserialize)]
struct Project {
    #[serde(default)]
    version: String,
    #[serde(default)]
    canvas: Vec<Block>,
    #[serde(default)]
    variables: Vec<String>,
    #[serde(default)]
    modules: Vec<String>,
    #[serde(default)]
    extensions: Vec<String>, // 项目用到的已启用扩展 id
}

/// 原子写文件：先写临时文件再重命名，崩溃/断电不截断原存档
fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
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
/// AI 助手配置（参考 QwenPaw 模型导入）：服务商列表 + Base URL/API Key
/// + 拉取/手填模型列表 + 勾选启用模型 + 选默认模型。
/// AI 功能保留并显示在模块面板「AI 助手配置」页签，默认关闭不开启；
/// 不预置启用任何模型，
/// 未配置模型时只显示入口、不能对话。Key 只存本地 settings.json，
/// 界面密码框遮罩、不回显明文。
#[derive(Clone)]
struct AiProviderConfig {
    id: String,
    name: String,
    base_url: String,
    api_key: String,
    models: Vec<String>,
    enabled_models: Vec<String>,
    default_model: String,
}
impl AiProviderConfig {
    fn new(id: &str, name: &str, base_url: &str) -> Self {
        Self { id: id.into(), name: name.into(), base_url: base_url.into(),
               api_key: String::new(), models: vec![],
               enabled_models: vec![], default_model: String::new() }
    }
    fn validate_base(&self) -> Result<(), String> {
        let base = self.base_url.trim();
        if !(base.starts_with("https://") || base.starts_with("http://")) {
            return Err(format!("{} 的 Base URL 需以 http:// 或 https:// 开头",
                               self.name));
        }
        Ok(())
    }
    fn chat_endpoint(&self) -> String {
        ai_endpoint(&self.base_url, "chat/completions")
    }
    fn models_endpoint(&self) -> String {
        ai_endpoint(&self.base_url, "models")
    }
}
/// AI 助教默认人格（仓库根 SOUL.md，编译时内嵌；用户可在面板改/重置）
const DEFAULT_SOUL: &str = include_str!("../SOUL.md");

#[derive(Clone)]
struct AiSettings {
    assistant_on: bool, // 启动开关显示在模块面板，默认关闭；关时无悬浮助手
    soul: String,
    selected_provider: String,
    providers: Vec<AiProviderConfig>,
}
impl Default for AiSettings {
    fn default() -> Self {
        Self {
            assistant_on: false,
            soul: DEFAULT_SOUL.into(),
            selected_provider: "kilo".into(),
            providers: vec![
                AiProviderConfig::new("kilo", "Kilo Code",
                    "https://api.kilo.ai/api/gateway"),
                AiProviderConfig::new("deepseek", "DeepSeek",
                    "https://api.deepseek.com"),
                AiProviderConfig::new("qwen", "通义千问",
                    "https://dashscope.aliyuncs.com/compatible-mode/v1"),
                AiProviderConfig::new("openai", "OpenAI",
                    "https://api.openai.com/v1"),
                AiProviderConfig::new("ollama", "Ollama",
                    "http://localhost:11434/v1"),
                AiProviderConfig::new("custom", "自定义", ""),
            ],
        }
    }
}
impl AiSettings {
    fn provider(&self) -> Option<&AiProviderConfig> {
        self.providers.iter().find(|p| p.id == self.selected_provider)
            .or_else(|| self.providers.first())
    }
    fn provider_mut(&mut self) -> Option<&mut AiProviderConfig> {
        let id = self.selected_provider.clone();
        if self.providers.iter().any(|p| p.id == id) {
            self.providers.iter_mut().find(|p| p.id == id)
        } else {
            self.providers.first_mut()
        }
    }
    /// 当前真正用于对话的服务商 + 默认模型（必须已勾选启用）
    fn active(&self) -> Result<(AiProviderConfig, String), String> {
        let provider = self.provider()
            .ok_or_else(|| "没有可用服务商".to_string())?.clone();
        provider.validate_base()?;
        if provider.default_model.trim().is_empty() {
            return Err(format!("请先为 {} 拉取或手填模型，并选默认模型",
                               provider.name));
        }
        if !provider.enabled_models.contains(&provider.default_model) {
            return Err(format!("默认模型 {} 尚未勾选启用",
                               provider.default_model));
        }
        Ok((provider.clone(), provider.default_model.clone()))
    }
    fn validate(&self) -> Result<(), String> {
        self.active().map(|_| ())
    }
}
/// Base URL 拼接口路径：容忍用户填完整 chat/completions 或 /models 地址
fn ai_endpoint(base_url: &str, path: &str) -> String {
    let mut base = base_url.trim().trim_end_matches('/').to_string();
    for suffix in ["/chat/completions", "/models"] {
        if let Some(stripped) = base.strip_suffix(suffix) {
            base = stripped.trim_end_matches('/').to_string();
            break;
        }
    }
    format!("{base}/{path}")
}

fn load_settings() -> (bool, Vec<String>, Vec<String>, Vec<String>,
                        AiSettings, Vec<Extension>, bool) {
    let value = std::fs::read_to_string(settings_path()).ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let auto = value.as_ref()
        .and_then(|v| v.get("auto_update").and_then(|b| b.as_bool()))
        .unwrap_or(false);
    // 界面语言：默认中文，存 "en" 时英文
    let lang_en = value.as_ref()
        .and_then(|v| v.get("ui_language").and_then(|t| t.as_str()))
        == Some("en");
    let list = |key: &str| value.as_ref()
        .and_then(|v| v.get(key).and_then(|a| a.as_array()))
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|t| t.to_string()))
            .collect::<Vec<String>>())
        .unwrap_or_default();
    let ai_value = value.as_ref().and_then(|v| v.get("ai_assistant"));
    let mut ai = AiSettings::default();
    if let Some(ai_obj) = ai_value {
        // AI 默认关闭不开启：每次启动都关，旧配置存了开启也不自动开；
        // 入口与开关显示在模块面板，用户在面板里手动开启才生效。
        // 服务商/Key/SOUL 等配置照常读入保留。
        ai.assistant_on = false;
        if let Some(soul) = ai_obj.get("soul").and_then(|t| t.as_str()) {
            if !soul.trim().is_empty() { ai.soul = soul.to_string(); }
        }
        if let Some(id) = ai_obj.get("selected_provider")
            .and_then(|t| t.as_str()) {
            if ai.providers.iter().any(|p| p.id == id) {
                ai.selected_provider = id.to_string();
            }
        }
        let text_list = |obj: &serde_json::Value, key: &str| obj.get(key)
            .and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()
                .map(|t| t.to_string())).collect::<Vec<String>>())
            .unwrap_or_default();
        if let Some(saved) = ai_obj.get("providers")
            .and_then(|a| a.as_array()) {
            for item in saved {
                let Some(id) = item.get("id").and_then(|t| t.as_str())
                    else { continue };
                let Some(provider) = ai.providers.iter_mut()
                    .find(|p| p.id == id) else { continue };
                let text = |key: &str| item.get(key)
                    .and_then(|t| t.as_str()).unwrap_or_default().to_string();
                if !text("name").is_empty() { provider.name = text("name"); }
                provider.base_url = text("base_url");
                provider.api_key = text("api_key");
                provider.models = text_list(item, "models");
                provider.enabled_models = text_list(item, "enabled_models");
                provider.default_model = text("default_model");
            }
        } else if ai_obj.get("endpoint").is_some() {
            // 旧单配置格式迁移：preset/endpoint/model/key -> 对应服务商
            let preset = ai_obj.get("preset").and_then(|t| t.as_str())
                .unwrap_or_default();
            let id = if preset.contains("Kilo") { "kilo" }
                else if preset.contains("DeepSeek") { "deepseek" }
                else if preset.contains("通义") { "qwen" }
                else if preset.contains("Ollama") { "ollama" }
                else { "custom" };
            ai.selected_provider = id.into();
            if let Some(provider) = ai.provider_mut() {
                let endpoint = ai_obj.get("endpoint")
                    .and_then(|t| t.as_str()).unwrap_or_default();
                provider.base_url = endpoint.trim()
                    .trim_end_matches('/')
                    .strip_suffix("/chat/completions")
                    .unwrap_or(endpoint.trim().trim_end_matches('/'))
                    .to_string();
                provider.api_key = ai_obj.get("api_key")
                    .and_then(|t| t.as_str()).unwrap_or_default().into();
                let model = ai_obj.get("model").and_then(|t| t.as_str())
                    .unwrap_or_default().to_string();
                if !model.is_empty() {
                    provider.models = vec![model.clone()];
                    provider.enabled_models = vec![model.clone()];
                    provider.default_model = model;
                }
            }
        }
    }
    // AI/外部导入的自定义扩展：逐个校验后动态注册，坏数据跳过不崩
    let mut custom_ext: Vec<Extension> = Vec::new();
    if let Some(items) = value.as_ref()
        .and_then(|v| v.get("custom_extensions"))
        .and_then(|a| a.as_array()) {
        for item in items {
            let Ok(ext) = serde_json::from_value::<Extension>(item.clone())
                else { continue };
            let mut existing = builtin_extensions();
            existing.extend(custom_ext.iter().cloned());
            if let Ok(ext) = validate_ai_extension(ext, &existing) {
                register_extension(&ext);
                custom_ext.push(ext);
            }
        }
    }
    // 配置不完整不影响启动开关：悬浮入口照常显示，发送时再校验模型，
    // 不会误发请求。
    (auto, list("enabled_extensions"), list("favorite_extensions"),
     list("recent_extensions"), ai, custom_ext, lang_en)
}
fn save_settings(auto_update: bool, enabled_extensions: &[String],
                 favorite_extensions: &[String], recent_extensions: &[String],
                 ai: &AiSettings, custom_extensions: &[Extension],
                 lang_en: bool) {
    let path = settings_path();
    if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
    let _ = std::fs::write(&path, serde_json::json!({
        "auto_update": auto_update,
        "ui_language": if lang_en { "en" } else { "zh" },
        "enabled_extensions": enabled_extensions,
        "favorite_extensions": favorite_extensions,
        "recent_extensions": recent_extensions,
        "custom_extensions": custom_extensions,
        "ai_assistant": {
            "assistant_on": ai.assistant_on,
            "soul": ai.soul,
            "selected_provider": ai.selected_provider,
            "providers": ai.providers.iter().map(|p| serde_json::json!({
                "id": p.id,
                "name": p.name,
                "base_url": p.base_url,
                "api_key": p.api_key,
                "models": p.models,
                "enabled_models": p.enabled_models,
                "default_model": p.default_model,
            })).collect::<Vec<_>>(),
        },
    }).to_string());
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
enum UpdateEvent {
    Available { tag: String, url: String, size: u64 },
    Progress(u8),
    ReadyToRestart(std::path::PathBuf),
    UpToDate,
    Failed(&'static str, &'static str),
}
#[derive(Clone)]
enum UpdateStatus {
    Checking,
    UpToDate,
    Found(String),
    Downloading(u8),
    Restarting,
    Failed(&'static str, &'static str),
}
fn check_latest_version() -> UpdateEvent {
    let url = "https://api.github.com/repos/xu020301/robot-blocks/releases/latest";
    match ureq::get(url)
        .set("User-Agent", "RobotBlocks")
        .set("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .call() {
        Ok(resp) => match resp.into_string() {
            Ok(text) => {
                let v = serde_json::from_str::<serde_json::Value>(&text).ok();
                let tag = v.as_ref()
                    .and_then(|v| v.get("tag_name"))
                    .and_then(|t| t.as_str()).map(|t| t.to_string());
                match tag {
                    Some(tag) if version_newer(&tag, VERSION) => {
                        let asset = v.as_ref()
                            .and_then(|v| v.get("assets"))
                            .and_then(|a| a.as_array())
                            .and_then(|arr| arr.iter().find(|a|
                                a.get("name").and_then(|n| n.as_str())
                                    == Some("robot-blocks.exe"))
                                .or_else(|| arr.iter().find(|a|
                                    a.get("name").and_then(|n| n.as_str())
                                        .map(|n| n.ends_with(".exe"))
                                        .unwrap_or(false))));
                        match asset {
                            Some(a) => UpdateEvent::Available {
                                tag: tag.clone(),
                                url: a.get("browser_download_url")
                                    .and_then(|u| u.as_str())
                                    .unwrap_or("").to_string(),
                                size: a.get("size")
                                    .and_then(|n| n.as_u64()).unwrap_or(0),
                            },
                            None => UpdateEvent::Failed(
                                "检测失败：新版本没有可下载的程序",
                                "Check failed: no downloadable program in the new release"),
                        }
                    }
                    Some(_) => UpdateEvent::UpToDate,
                    None => UpdateEvent::Failed(
                        "检测失败：无法读取版本信息",
                        "Check failed: could not read version information"),
                }
            }
            Err(_) => UpdateEvent::Failed(
                "检测失败：无法读取版本信息",
                "Check failed: could not read version information"),
        },
        Err(_) => UpdateEvent::Failed(
            "检测失败：无法连接更新服务器",
            "Check failed: could not connect to the update server"),
    }
}
/// 更新包下载到系统临时目录，不落在 exe 旁（桌面不留 .new）。
fn update_tmp_path() -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos()).unwrap_or(0);
    std::env::temp_dir().join(format!(
        "robot-blocks-update-{}-{}.exe.new",
        std::process::id(), nanos))
}
fn download_update(url: &str, size: u64,
                   tx: &std::sync::mpsc::Sender<UpdateEvent>) {
    use std::io::{Read, Write};
    let tmp = update_tmp_path();
    let resp = match ureq::get(url)
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(600))
        .call() {
        Ok(r) => r,
        Err(_) => { let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：无法连接更新服务器",
            "Download failed: could not connect to the update server")); return; }
    };
    let mut reader = resp.into_reader();
    let mut file = match std::fs::File::create(&tmp) {
        Ok(f) => f,
        Err(_) => { let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：无法创建临时文件",
            "Download failed: could not create a temporary file")); return; }
    };
    let mut buf = [0u8; 65536];
    let mut done = 0u64;
    let mut last_pct = 0u8;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if file.write_all(&buf[..n]).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                    let _ = tx.send(UpdateEvent::Failed(
                        "下载更新失败：无法写入临时文件",
                        "Download failed: could not write the temporary file"));
                    return;
                }
                done += n as u64;
                if size > 0 {
                    let pct = ((done.saturating_mul(100) / size).min(100)) as u8;
                    if pct != last_pct {
                        last_pct = pct;
                        let _ = tx.send(UpdateEvent::Progress(pct));
                    }
                }
            }
            Err(_) => {
                let _ = std::fs::remove_file(&tmp);
                let _ = tx.send(UpdateEvent::Failed(
                    "下载更新失败：连接中断",
                    "Download failed: connection interrupted"));
                return;
            }
        }
    }
    if file.flush().is_err() {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：无法写入临时文件",
            "Download failed: could not write the temporary file")); return;
    }
    drop(file);
    if size > 0 && done != size {
        let _ = std::fs::remove_file(&tmp);
        let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：文件不完整",
            "Download failed: incomplete file"));
        return;
    }
    let head_ok = std::fs::read(&tmp)
        .map(|b| b.len() > 1_000_000 && &b[..2] == b"MZ")
        .unwrap_or(false);
    if !head_ok {
        let _ = std::fs::remove_file(&tmp);
        let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：文件无效",
            "Download failed: invalid file"));
        return;
    }
    let _ = tx.send(UpdateEvent::ReadyToRestart(tmp));
}
fn install_update(tmp: &std::path::Path) -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let old = exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    if std::fs::rename(&exe, &old).is_err() {
        let _ = std::fs::remove_file(tmp);
        return None;
    }
    // 临时目录与 exe 可能不同盘，rename 失败时改复制再删临时文件
    let moved = std::fs::rename(tmp, &exe).is_ok()
        || std::fs::copy(tmp, &exe).is_ok();
    let _ = std::fs::remove_file(tmp);
    if !moved {
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::rename(&old, &exe);
        return None;
    }
    Some(exe)
}
fn cleanup_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        // 清理旧版留在 exe 旁（桌面）的 .old 与 .new 残留
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
        let _ = std::fs::remove_file(exe.with_extension("exe.new"));
    }
    // 清理临时目录里超过一天的更新残留（不动正在下载的）
    if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("robot-blocks-update-")
                && name.ends_with(".exe.new") {
                let stale = entry.metadata()
                    .and_then(|m| m.modified()).ok()
                    .and_then(|t| t.elapsed().ok())
                    .map(|age| age > std::time::Duration::from_secs(86_400))
                    .unwrap_or(false);
                if stale {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}


/// AI 助手请求（默认关闭，模块面板开启后可用）：用户自选 OpenAI 兼容接口。
/// 内容会发送到用户配置的接口；第三方/免费模型可能用对话训练，
/// 界面里明示勿发隐私，失败/限流如实报错。

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars { return text.to_string(); }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push_str("\n…（上下文过长，已截断）");
    out
}

/// SOUL 请求时压缩：去 markdown 标题/空行，超长截断。
/// 推理模型上下文更贵，上限更严；用户自定义 SOUL 同样受限。
fn compact_soul(soul: &str, reasoning: bool) -> String {
    let cleaned: Vec<&str> = soul.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    truncate_chars(&cleaned.join("\n"), if reasoning { 700 } else { 1400 })
}

/// 上下文分级（省 token）：简单问题不带程序代码，
/// 概念问题只带轻量信息，涉及当前程序/报错才带全量上下文。
#[derive(Clone, Copy, PartialEq, Debug)]
enum AiContextLevel { None, Light, Full }

fn classify_ai_context(prompt: &str, has_canvas: bool) -> AiContextLevel {
    let q = prompt.trim();
    // 明确指当前程序/积木/报错：全量（画布为空则降级轻量，没代码可带）
    const FULL: &[&str] = &["积木", "代码", "程序", "报错", "错误", "查错",
        "当前", "选中", "这块", "这个", "运行", "输出", "试运行",
        "为什么不动", "为什么没", "帮我看", "解释我", "练习提示"];
    if FULL.iter().any(|k| q.contains(k)) {
        return if has_canvas { AiContextLevel::Full }
            else { AiContextLevel::Light };
    }
    // 概念/学习类：轻量（变量/模块/扩展名 + 选中标签，不带代码和输出）
    const LIGHT: &[&str] = &["循环", "判断", "条件", "重复", "如果",
        "等待", "传感器", "电机", "变量", "模块", "函数", "列表",
        "怎么", "如何", "什么是", "区别", "练习", "学习"];
    if LIGHT.iter().any(|k| q.contains(k)) {
        return AiContextLevel::Light;
    }
    // 寒暄/闲聊/短问题：不带任何程序上下文
    AiContextLevel::None
}

/// 内置常见问题库（打包在程序里）：学生高频问题先本地匹配，
/// 命中直接答、0 token 不发请求；未命中再走 AI。
/// 具体条目排在通用条目前面，评分相同时先到先得。
struct Faq {
    title: &'static str,
    core: &'static [&'static str], // 核心词：至少命中一个才算
    keys: &'static [&'static str], // 辅助词：加分排优先
    answer: &'static str,
}

const FAQ: &[Faq] = &[
    Faq { title: "删除变量", core: &["删除变量", "删掉变量"],
        keys: &["变量", "不要了"],
        answer: "在左侧「变量」分类的变量列表里删。注意：画布上还在用这个变量的积木，试运行会报空值，先把那些积木改掉或删掉。" },
    Faq { title: "变量命名", core: &["命名", "变量名", "名字怎么取"],
        keys: &["变量", "取名"],
        answer: "变量名要短、能看懂意思，如 速度、计数、score。不要用空格，也不要和积木名字重样；一个程序里同一个变量只用一个名字。" },
    Faq { title: "赋值与比较", core: &["赋值", "等号"],
        keys: &["比较", "区别", "=="],
        answer: "「设 A 为 5」是赋值，把 5 放进变量 A；「比较」积木里的 = 是判断两边是否相等，结果是真或假。判断相等要用比较积木，不要用设变量。" },
    Faq { title: "输入框填值", core: &["输入框", "填值", "嵌入"],
        keys: &["填", "数字", "变量放", "槽"],
        answer: "点一下输入框就能直接打字填数字；也可以把变量、数字、运算等表达式积木拖进框里嵌入。框里已有积木时，属性框会显示「已嵌入」，点分离可以拿出来。空框试运行会报空值。" },
    Faq { title: "积木吸附", core: &["吸附", "拼不上", "接不上", "拖不动", "吸不上"],
        keys: &["积木", "拼接", "连接"],
        answer: "把积木前端中间对准目标：语句积木对准上一块的底部、表达式积木对准输入框、条件积木（六边形）只能进条件框、数值积木（胶囊形）只能进数值框，形状对了才会吸。靠近时输入框会发光提示，松手即可。" },
    Faq { title: "嵌套积木", core: &["嵌套", "放进", "塞进", "腔"],
        keys: &["循环里", "如果里", "里面"],
        answer: "「如果」「重复执行」这类 C 形积木中间是空腔，把要执行的积木拖进空腔里松手，就会嵌套进去。嵌套的积木属于外层，条件成立/循环时才会执行。" },
    Faq { title: "删除积木", core: &["删除积木", "删积木", "怎么删"],
        keys: &["删除", "去掉"],
        answer: "三种删法：把积木拖回左侧功能区、拖到右下角垃圾桶、或右键积木选删除（选中后按 Delete 键也可以）。删错了按 Ctrl+Z 撤销。" },
    Faq { title: "复制积木", core: &["复制", "拷贝"],
        keys: &["积木", "一份"],
        answer: "右键（或双击）积木，在属性框里选复制，就会得到一份一样的积木链，拖到需要的位置再改参数。" },
    Faq { title: "撤销重做", core: &["撤销", "撤回", "重做", "恢复"],
        keys: &["删错", "后悔"],
        answer: "Ctrl+Z 撤销，Ctrl+Shift+Z 或 Ctrl+Y 重做，右侧终端区也有按钮。最多能撤 100 步。" },
    Faq { title: "保存打开", core: &["保存", "打开文件", "存档", "rblocks"],
        keys: &["文件", "丢了", "恢复程序"],
        answer: "顶栏「文件」里保存/打开，文件是 .rblocks 格式。软件还会自动保存，意外关闭后重新打开会恢复上次的积木；重要作品记得另存一份文件。" },
    Faq { title: "死循环", core: &["死循环", "停不下来", "一直运行", "一直重复"],
        keys: &["循环", "卡住"],
        answer: "多半是循环条件永远不变：检查循环里有没有让变量变化（如 A 增加 1），「重复执行直到」的条件能不能变真。试运行有保护，超过上限会自动停并报错，不会真卡死。" },
    Faq { title: "空值报错", core: &["空值", "空框", "没填"],
        keys: &["报错", "错误"],
        answer: "有输入框是空的。逐个检查积木上的框：填数字、拖入变量，或嵌入表达式积木。变量也要先「设 A 为」给个值再使用，不然也是空值。" },
    Faq { title: "程序没反应", core: &["没反应", "不动", "不执行", "没效果"],
        keys: &["为什么", "怎么办"],
        answer: "按顺序查：①积木是不是拼成一条链（散着的链有「程序开始」帽子时不会跑）；②输入框有没有空值；③「如果」的条件是不是真；④循环次数是不是 0。改完再试运行看输出。" },
    Faq { title: "试运行没输出", core: &["试运行", "没输出", "没有输出"],
        keys: &["运行", "结果", "输出"],
        answer: "试运行是真执行，但只显示「输出」积木的值和报错，不显示动作过程。没输出先看：有没有输出积木、输出积木在不在被执行的链上、条件/循环有没有真的走到它。" },
    Faq { title: "传感器模拟值", core: &["传感器", "模拟值", "超声波"],
        keys: &["固定", "试运行", "真机"],
        answer: "试运行时传感器返回的是模拟值（如超声波固定一个数），不是真机数据，所以每次一样。接真硬件后才会读真实数值；现在可以先把逻辑搭对。" },
    Faq { title: "串口连接", core: &["串口", "com口", "波特率"],
        keys: &["连接", "没找到", "监视"],
        answer: "顶栏「串口」里选端口和波特率再连接，监视窗口能看收发数据。列表里没有端口：检查 USB 线、驱动，以及端口有没有被别的软件占用。" },
    Faq { title: "开发板导入", core: &["开发板", "openmv", "k230", "esp32", "arduino", "下载到"],
        keys: &["导入", "硬件", "板子", "未开通"],
        answer: "开发板在分类栏底部的模块面板里导入，目前 OpenMV/K230/ESP32 等还是「未开通」，只能看不能装。已开通的功能扩展导入后，功能列表会新增分类，试运行是模拟值。" },
    Faq { title: "模块面板", core: &["模块面板", "扩展面板"],
        keys: &["打开", "在哪", "芯片"],
        answer: "点分类栏最底部的芯片图标打开模块面板，里面有模块面板、AI 助手配置、代码反向生成三个页签，面板可以拖动和缩放。AI 助手默认关闭，开关就在模块面板里，手动开启后右下角才出现悬浮助手。" },
    Faq { title: "AI 模型配置", core: &["模型配置", "配置ai", "配置模型", "连通测试", "闪电", "api key", "apikey"],
        keys: &["ai", "模型", "连接", "测试"],
        answer: "模块面板「AI 助手配置」页签：选服务商→拉取模型列表（或手填）→勾选启用→选默认模型。模型行尾的小闪电可以单独测这个模型通不通，显示延迟或失败原因。助教推荐非推理的免费模型。" },
    Faq { title: "AI 耗 token", core: &["token", "推理模型", "太慢", "耗额度"],
        keys: &["ai", "慢", "贵"],
        answer: "带「推理」标记的模型思考很耗 token 还容易空回复，助教换非推理模型（如 kilo-auto/free）更快。常见问题会先本地匹配直接答、0 token；相同问题也会走缓存。" },
    Faq { title: "SOUL 人格", core: &["soul", "人格"],
        keys: &["ai", "助教", "语气"],
        answer: "SOUL 是 AI 助教的人格说明，在模块面板「AI 助手配置」里可以改、单独保存，也能打开/导出 SOUL.md 文件，改乱了可以重置为默认。" },
    Faq { title: "AI 生成代码", core: &["生成代码模式", "ai生成代码", "生成积木模式", "描述生成"],
        keys: &["ai", "生成", "程序"],
        answer: "AI 生成代码在模块面板「AI 助手配置」页签里，默认关闭：先打开面板上方的启动开关并配置好模型，再描述需求生成，代码会自动写入代码反向框，检查后点「解析并生成积木」。" },
    Faq { title: "代码反向生成", core: &["反向生成", "代码变积木", "粘贴代码"],
        keys: &["python", "解析"],
        answer: "右侧「查看代码」旁点「反向生成」（或模块面板「代码反向生成」页签）粘贴 Python 代码，点解析就生成积木链。支持基础语法（print/赋值/if/for/while/def 等）、三引号文档字符串、常见库 import（无操作/模拟），超出范围会报行号、整段不生成，改掉那行再试。" },
    Faq { title: "目标语言", core: &["micropython", "python区别", "目标语言"],
        keys: &["代码", "区别"],
        answer: "设置里可以切换生成 Python 还是 MicroPython，点右侧「查看代码」打开独立面板会跟着变。积木逻辑一样，区别主要在导入库的写法，MicroPython 是给开发板用的精简版。" },
    Faq { title: "硬件通用积木", core: &["硬件分类", "引脚", "高电平", "低电平", "pwm", "i2c", "spi", "中断", "定时器"],
        keys: &["硬件", "开发板", "串口", "延时"],
        answer: "「硬件」分类是不同开发板通用的基础积木：引脚模式/数字读写/模拟读/PWM、串口、I2C、SPI、延时、中断、定时器。多参数在框里用逗号分隔，如设置引脚模式填「13, 输出」。生成代码走 hw.* 通用接口占位，试运行是模拟状态（非真机）；板级专属功能以后靠外部导入开发板添加。" },
    Faq { title: "跳出与继续", core: &["跳出循环", "跳出", "break", "continue"],
        keys: &["继续", "循环"],
        answer: "「跳出循环」立刻结束当前循环；「继续」跳过这一轮剩下的积木，直接进入下一轮。两个都只能放在循环里面。" },
    Faq { title: "遍历", core: &["遍历", "for循环", "for each"],
        keys: &["列表", "逐个", "每个"],
        answer: "「遍历」把列表（或范围）里的东西一个一个拿出来，腔里的积木对每个元素执行一次。适合逐个处理一串数据，如输出列表每一项。" },
    Faq { title: "重复执行直到", core: &["重复执行直到", "直到", "until", "while"],
        keys: &["循环", "条件", "区别"],
        answer: "「重复执行直到」：条件为假就一直执行腔里积木，条件变真就停。和「重复执行 N 次」的区别：一个看条件、一个数次数。记得在腔里让条件能变化，不然死循环。" },
    Faq { title: "重复执行", core: &["重复执行", "循环", "loop"],
        keys: &["次数", "几遍", "一直"],
        answer: "「重复执行 N 次」把腔里的积木做 N 遍。先想清楚要重复的是哪几块，把它们嵌进腔里，次数填在框里；想中途停用「跳出循环」。" },
    Faq { title: "否则如果", core: &["否则如果", "elif"],
        keys: &["如果", "条件"],
        answer: "多个条件依次判断用「否则如果」：把它嵌进「如果否则」的否则腔里，上一个条件不成立才看下一个，顺序从上到下。" },
    Faq { title: "如果否则", core: &["如果否则", "否则", "else"],
        keys: &["如果", "条件"],
        answer: "「如果否则」：条件为真执行上腔，为假执行否则腔，二选一。条件框里放比较/与或非这类六边形积木。" },
    Faq { title: "条件判断", core: &["如果", "条件判断", "判断", "if"],
        keys: &["条件", "成立"],
        answer: "「如果那么」：条件为真才执行腔里的积木。条件框放比较（如 A < 10）或与/或/非；只填一个数字不是条件，会报错。" },
    Faq { title: "比较大小", core: &["比较", "大于", "小于", "等于"],
        keys: &[">", "<", "大小", "运算符"],
        answer: "「比较」积木左右两个框填数值或变量，中间是运算符，双击积木在属性框里改 >、<、=、>=、<=、!=。比较结果是真/假，拖进「如果」的条件框用。" },
    Faq { title: "与或非", core: &["与或", "逻辑运算", "并且", "或者", "取反"],
        keys: &["与", "或", "非", "and", "or", "not"],
        answer: "「与」：两边都真才真；「或」：一边真就真；「非」：真变假、假变真。把多个比较积木组合起来放进条件框。" },
    Faq { title: "真与假", core: &["真假", "布尔", "true", "false"],
        keys: &["真", "假", "条件"],
        answer: "真/假是条件的结果：比较成立是真，不成立是假。「真假」积木可以直接给出真或假，常用来测试条件分支。" },
    Faq { title: "变量增加", core: &["变量增加", "增加", "计数器"],
        keys: &["变量", "+=", "加一"],
        answer: "「A 增加 1」等于 A = A + 1，计数常用。先「设 A 为 0」，循环里每次「A 增加 1」，就能数次数。增加的数也可以是负数，那就是减少。" },
    Faq { title: "设变量", core: &["设变量", "给变量赋值", "变量赋值"],
        keys: &["设", "为", "变量"],
        answer: "「设 A 为 5」把 5 存进变量 A，之后用「变量 A」积木就能取出这个值。变量用之前要先设值，不然试运行报空值。" },
    Faq { title: "变量", core: &["变量", "variable"],
        keys: &["是什么", "怎么用", "新建", "创建"],
        answer: "变量像一个带名字的盒子，能存一个会变的值。在「变量」分类新建后，有三块：设 A 为（存）、A 增加（改）、变量 A（取）。计数、速度、分数都适合用变量。" },
    Faq { title: "输出", core: &["输出", "print", "打印"],
        keys: &["显示", "结果"],
        answer: "「输出」积木把框里的值显示到右侧输出区，试运行只显示输出值和报错。调试时在关键位置加输出，就能看到变量变成了多少。" },
    Faq { title: "等待", core: &["等待", "延时", "sleep"],
        keys: &["毫秒", "停一下", "秒"],
        answer: "「等待 N 毫秒」让程序停 N 毫秒再继续，1000 毫秒 = 1 秒。动作之间加等待，效果才看得清。" },
    Faq { title: "程序开始", core: &["程序开始", "帽子", "入口"],
        keys: &["开始", "第一块"],
        answer: "「程序开始」是帽子块，放在链最上面。有帽子时试运行只跑帽子下面这条链，散着的其他链不跑；没有帽子则所有链都跑。" },
    Faq { title: "执行顺序", core: &["顺序", "先执行", "从上到下"],
        keys: &["执行", "流程"],
        answer: "积木从上到下依次执行；嵌在「如果/循环」腔里的，在条件成立/每轮循环时执行。想改变顺序就调整拼接位置。" },
    Faq { title: "列表", core: &["列表", "list", "数组"],
        keys: &["添加", "取项", "长度", "第几"],
        answer: "列表能存一串数据：「列表」创建、「向列表添加」加元素、「取项」按序号取（从 1 开始数）、「长度」数个数。配合遍历可以逐个处理。" },
    Faq { title: "文本运算", core: &["文本", "连接文本", "字符串"],
        keys: &["连接", "长度", "字符", "包含"],
        answer: "文本积木在数学/数据分类：连接把两段拼起来，文本长度数字符个数，文本字符取第几个字，包含判断有没有某段文字。" },
    Faq { title: "输入积木", core: &["输入积木", "input"],
        keys: &["输入", "键盘"],
        answer: "「输入」积木运行时让用户打字输入。试运行时会弹出输入框，填好点确定（或回车）就继续执行，取消则停止试运行；循环里多次输入会逐个弹窗。" },
    Faq { title: "模块与返回", core: &["模块", "函数", "自定义积木", "返回", "调用"],
        keys: &["定义", "打包", "参数"],
        answer: "把一组积木打包成模块：先在「模块」分类建模块，用「定义」腔装积木，之后「调用」就能重复用。定义和「程序开始」同属帽子类型、独立放画布，不用接进主链；调用接在程序开始下方。定义里放「返回」积木，调用表达式就能拿到结果值。" },
    Faq { title: "类与对象", core: &["class", "类与对象", "对象", "self"],
        keys: &["__init__", "方法", "实例", "属性", "继承"],
        answer: "代码反向生成支持 class：类里写 __init__ 初始化、self.属性 保存数据、方法定义行为，类名() 创建对象，对象.属性 读、对象.方法() 调用，支持继承和 super()。append 支持 self.列表.append(元素)、元组参数和嵌套列表。" },
    Faq { title: "随机数", core: &["随机", "random"],
        keys: &["抽奖", "任意"],
        answer: "「随机」积木在最小到最大之间随机取一个数（含两端），每次运行可能不同。做抽奖、随机方向都用它。" },
    Faq { title: "取余与运算", core: &["取余", "余数", "四则", "运算积木"],
        keys: &["加减乘除", "%", "模"],
        answer: "「运算」积木选 +、-、*、/ 或取余 %：取余是除法的余数，如 7 % 3 = 1，常用来判断奇偶。左右框可以嵌入变量或别的运算。" },
    Faq { title: "数学函数", core: &["数学函数", "绝对值", "平方根", "四舍五入"],
        keys: &["开方", "取整"],
        answer: "「数学函数」积木双击可选绝对值、向下/向上取整、平方根、三角函数等；「四舍五入」单独一块。框里填数值或变量。" },
    Faq { title: "范围", core: &["范围积木", "range"],
        keys: &["范围", "从几到几"],
        answer: "「范围」生成从起始到结束的一串数，常配「遍历」逐个取，如遍历范围 1 到 5 就是依次处理 1、2、3、4、5。" },
    Faq { title: "注释", core: &["注释"],
        keys: &["说明", "备注"],
        answer: "「注释」积木只写说明给人看，不执行。给复杂逻辑加注释，过段时间自己也看得懂。" },
    Faq { title: "搜索积木", core: &["搜索", "找不到积木", "找积木"],
        keys: &["积木", "在哪"],
        answer: "右侧面板上方有搜索框，输入名字或意思（如「延时」「大于」）就能找到积木，点一下创建、拖出来放画布，也可以定位到左侧列表。" },
    Faq { title: "画布缩放整理", core: &["缩放", "画布", "整理积木", "积木不见了"],
        keys: &["放大", "缩小", "平移", "找不到"],
        answer: "画布右下角 +、- 调缩放，复位把缩放回 1 并以全部积木的几何中心对齐画布中心，拖空白处平移。积木太乱时右键空白选「整理积木」自动排齐。" },
    Faq { title: "扩展导入", core: &["扩展", "导入功能"],
        keys: &["启用", "停用", "收藏"],
        answer: "模块面板里导入已开通的功能扩展，功能列表会新增对应分类；停用后分类消失，画布上残留的该扩展积木试运行会报错说明。常用扩展可以收藏。" },
    Faq { title: "练习建议", core: &["练习", "练什么", "题目"],
        keys: &["学习", "下一步"],
        answer: "可以按顺序练：①输出计数 1 到 10（变量+循环）；②判断分数及格（如果否则）；③猜数字（随机+重复执行直到）；④列表求和（遍历）。做完把程序发给我，我帮你看思路。" },
    Faq { title: "解释积木", core: &["积木什么意思", "积木作用", "解释积木"],
        keys: &["解释", "什么意思"],
        answer: "选中一块积木再问我，我能结合你的程序解释。通用规律：语句积木上下拼、表达式积木（胶囊）进数值框、条件积木（六边形）进条件框、C 形积木腔里装要执行的积木。" },
];

/// 本地 FAQ 匹配：核心词命中才算，辅助词加分；涉及当前程序/
/// 选中积木/查错/生成程序的提问不拦截，交给终端输出识别/AI。
fn faq_score_match(q: &str) -> Option<&'static Faq> {
    let mut best: Option<(&Faq, usize)> = None;
    for faq in FAQ {
        let core_hits = faq.core.iter().filter(|k| q.contains(*k)).count();
        if core_hits == 0 { continue; }
        let score = core_hits * 4
            + faq.keys.iter().filter(|k| q.contains(*k)).count();
        if best.map_or(true, |(_, s)| score > s) {
            best = Some((faq, score));
        }
    }
    best.map(|(faq, _)| faq)
}

fn normalize_faq_text(text: &str) -> String {
    text.trim().to_lowercase().chars()
        .filter(|c| !c.is_whitespace()
            && !"，。？！、；：,.?!;:\"'「」《》".contains(*c))
        .collect()
}

fn match_faq(prompt: &str) -> Option<&'static Faq> {
    let q = normalize_faq_text(prompt);
    if q.is_empty() { return None; }
    const CONTEXT_ONLY: &[&str] = &["当前", "选中", "这块", "这个积木",
        "我的程序", "我的积木", "帮我查错", "帮我看", "解释我",
        "帮我做", "帮我写", "做一个程序", "写一个程序", "生成一个"];
    if CONTEXT_ONLY.iter().any(|k| q.contains(k)) { return None; }
    faq_score_match(&q)
}

/// 悬浮助手只识别终端输出：用户问输出/报错/结果时，
/// 先拿最近终端输出去 FAQ 库里匹配对应条目（如空值/死循环），
/// 命中本地直答；未命中才把终端输出（不带积木代码）发给 AI 得出结果。
fn match_faq_terminal(prompt: &str, output: &[OutputLine])
    -> Option<&'static Faq> {
    const ASK_TERMINAL: &[&str] = &["终端", "输出", "报错", "错误",
        "结果", "看看", "分析", "什么意思", "为什么", "怎么回事",
        "没反应", "不动", "试运行", "运行"];
    if !ASK_TERMINAL.iter().any(|k| prompt.contains(k)) {
        return None;
    }
    let recent = output.iter().rev().take(12)
        .collect::<Vec<_>>().into_iter().rev()
        .map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    let q = normalize_faq_text(&recent);
    if q.is_empty() { return None; }
    faq_score_match(&q)
}

/// token 粗估：中文约 1 字 1 token，ASCII 约 4 字 1 token。
/// 只作用量估算展示，服务商返回 usage 时以真实值为准。
fn estimate_tokens(text: &str) -> usize {
    let mut ascii = 0usize;
    let mut wide = 0usize;
    for c in text.chars() {
        if c.is_ascii() { ascii += 1; } else { wide += 1; }
    }
    wide + ascii.div_ceil(4)
}

fn estimate_messages_tokens(messages: &[(String, String)]) -> usize {
    // 每条消息另加角色/分隔开销约 4 token
    messages.iter().map(|(_, c)| estimate_tokens(c) + 4).sum()
}

/// 历史摘要压缩：最近几轮原文保留，更早的在本地抽取式压成一段，
/// 不额外发请求做摘要（那反而耗 token）。只留问题要点和回答首句。
fn summarize_ai_history(older: &[(bool, String)]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (is_user, text) in older {
        let t = text.trim();
        if t.is_empty() { continue; }
        if *is_user {
            parts.push(format!("问：{}",
                truncate_chars(t, 40).replace('\n', " ")));
        } else {
            let first = t.split(['。', '\n']).next().unwrap_or(t);
            parts.push(format!("答：{}",
                truncate_chars(first, 60).replace('\n', " ")));
        }
    }
    truncate_chars(&parts.join("；"), 400)
}

/// 回答缓存键：模型 + 问题 + 上下文指纹。程序改了上下文变，
/// 键随之变，不会拿旧程序的答案糊弄；相同问题同上下文直接复用。
fn ai_cache_key(model: &str, prompt: &str, context: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    model.hash(&mut h);
    prompt.trim().hash(&mut h);
    context.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// max_tokens 自适应：简单问题小额度、查错解释大额度；
/// 推理模型另加思考余量防空正文，但不再一律拉满。
fn ai_adaptive_max_tokens(model: &str, level: AiContextLevel) -> u32 {
    let base = match level {
        AiContextLevel::None => 400,
        AiContextLevel::Light => 700,
        AiContextLevel::Full => 1000,
    };
    if model_is_reasoning(model) { base + 1800 } else { base }
}

/// 生成类（积木/扩展 JSON）额度：按描述长度估，封顶防失控。
fn ai_generation_max_tokens(model: &str, prompt: &str,
                            base: u32, cap: u32) -> u32 {
    let est = base + (prompt.chars().count() as u32) * 2;
    let est = est.min(cap);
    if model_is_reasoning(model) { (est + 1400).min(3200) } else { est }
}

/// AI 回复：正文 + 服务商真实 usage（有才有，没有用本地估算）
struct AiReply {
    text: String,
    usage: Option<(u64, u64, u64)>, // 输入/输出/总 token
}

fn parse_ai_usage(text: &str) -> Option<(u64, u64, u64)> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let u = value.get("usage")?;
    let get = |keys: &[&str]| keys.iter()
        .find_map(|k| u.get(k).and_then(|v| v.as_u64()));
    let input = get(&["prompt_tokens", "input_tokens"])?;
    let output = get(&["completion_tokens", "output_tokens"])
        .unwrap_or(0);
    let total = get(&["total_tokens"]).unwrap_or(input + output);
    Some((input, output, total))
}

/// 本次用量一行：优先服务商真实 usage，否则本地估算并明说估算。
fn format_ai_usage(input_est: usize, reply: &AiReply) -> String {
    match reply.usage {
        Some((input, output, total)) => format!(
            "本次用量：输入 {input} + 输出 {output} = {total} token（服务商返回）"),
        None => format!(
            "本次用量估算：输入约 {input_est} + 输出约 {} = 约 {} token",
            estimate_tokens(&reply.text),
            input_est + estimate_tokens(&reply.text)),
    }
}

fn ai_payload(model: &str, messages: &[(String, String)],
              max_tokens: u32) -> serde_json::Value {
    serde_json::json!({
        "model": model,
        "messages": messages.iter().map(|(role, content)| {
            serde_json::json!({"role": role, "content": content})
        }).collect::<Vec<_>>(),
        "temperature": 0.4,
        "max_tokens": max_tokens,
        "stream": false,
    })
}

/// 从字符串/分段数组/嵌套对象里提取文本，兼容各家 OpenAI 兼容格式：
/// content 字符串、[{type:"text",text}]、[{type:"output_text",text}]、
/// [{content:"..."}]、纯字符串数组。
fn ai_text_of(value: Option<&serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::String(t)) => t.trim().to_string(),
        Some(serde_json::Value::Array(parts)) => parts.iter()
            .map(|part| match part {
                serde_json::Value::String(t) => t.clone(),
                _ => ["text", "content", "output_text", "value"].iter()
                    .find_map(|k| {
                        let v = part.get(k)?;
                        let t = ai_text_of(Some(v));
                        (!t.is_empty()).then_some(t)
                    }).unwrap_or_default(),
            }).collect::<Vec<_>>().join("").trim().to_string(),
        Some(obj @ serde_json::Value::Object(_)) =>
            ["text", "content", "output_text", "value"].iter()
                .find_map(|k| {
                    let t = ai_text_of(obj.get(k));
                    (!t.is_empty()).then_some(t)
                }).unwrap_or_default(),
        _ => String::new(),
    }
}

/// 去掉推理模型混在正文里的 <think>...</think> 段。
fn strip_think_tags(text: &str) -> String {
    let mut out = text.to_string();
    while let Some(start) = out.find("<think>") {
        match out[start..].find("</think>") {
            Some(end) => {
                out.replace_range(start..start + end + "</think>".len(), "");
            }
            None => { out.truncate(start); break; }
        }
    }
    out.trim().to_string()
}

/// 解析 OpenAI 兼容响应。兼容：
/// - choices[0].message.content 字符串/分段数组
/// - 推理模型 content 为空、只有 reasoning_content/reasoning
/// - choices[0].text（旧 completions）、delta.content（流式残片）
/// - 顶层 output_text / response
/// 空内容时报错带 finish_reason 与响应摘要，方便排查，不装作答上了。
fn parse_ai_response(text: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("AI 响应不是有效 JSON：{e}；响应摘要：{}",
            truncate_chars(text.trim(), 300)))?;
    if let Some(err) = value.get("error") {
        if !err.is_null() {
            let msg = err.get("message").and_then(|m| m.as_str())
                .map(|m| m.to_string())
                .or_else(|| err.as_str().map(|m| m.to_string()))
                .unwrap_or_else(|| err.to_string());
            if !msg.trim().is_empty() {
                return Err(format!("AI 接口报错：{msg}"));
            }
        }
    }
    let choice = value.get("choices").and_then(|c| c.get(0));
    let message = choice.and_then(|c| c.get("message"))
        .or_else(|| choice.and_then(|c| c.get("delta")));
    let finish = choice.and_then(|c| c.get("finish_reason"))
        .and_then(|f| f.as_str()).unwrap_or("");
    // 正文优先：message.content → choice.text → 顶层 output_text/response
    let mut answer = ai_text_of(message.and_then(|m| m.get("content")));
    if answer.is_empty() {
        answer = ai_text_of(choice.and_then(|c| c.get("text")));
    }
    if answer.is_empty() {
        answer = ai_text_of(value.get("output_text"));
    }
    if answer.is_empty() {
        answer = ai_text_of(value.get("response"));
    }
    answer = strip_think_tags(&answer);
    if !answer.is_empty() {
        return Ok(answer);
    }
    // 正文为空：看推理字段。finish=length 说明思考耗尽输出额度，
    // 正文根本没生成，如实报错让用户换模型/重试，不拿思考过程冒充答案；
    // 正常结束却只有 reasoning 的服务商，把它当答案返回。
    let reasoning = ["reasoning_content", "reasoning", "reasoning_text"]
        .iter().find_map(|k| {
            let t = ai_text_of(message.and_then(|m| m.get(k)));
            (!t.is_empty()).then_some(t)
        }).unwrap_or_default();
    let summary = truncate_chars(text.trim(), 500);
    if !reasoning.is_empty() && finish != "length" {
        return Ok(strip_think_tags(&reasoning));
    }
    let hint = match finish {
        "length" => "模型输出被截断（finish_reason=length），                     多为推理模型思考耗尽额度，请重试或换非推理/免费模型",
        "content_filter" => "内容被服务商过滤（finish_reason=content_filter），请换个问法",
        "tool_calls" | "function_call" =>
            "模型只返回了工具调用、没有文字内容，请换模型重试",
        _ if !reasoning.is_empty() =>
            "模型只返回了推理过程、没有正文，请重试或换模型",
        _ => "响应里没有可用的文字内容，请检查模型名是否支持对话",
    };
    Err(format!("AI 没有返回内容：{hint}；响应摘要：{summary}"))
}

/// 阻塞调用，须在后台线程里跑，避免卡 UI。Key 非空才带 Authorization。
fn ai_chat(provider: AiProviderConfig, model: String,
           messages: Vec<(String, String)>, max_tokens: u32)
    -> Result<AiReply, String> {
    provider.validate_base()?;
    let body = ai_payload(model.trim(), &messages, max_tokens).to_string();
    let mut request = ureq::post(&provider.chat_endpoint())
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(60));
    if !provider.api_key.trim().is_empty() {
        request = request.set("Authorization",
            &format!("Bearer {}", provider.api_key.trim()));
    }
    match request.send_string(&body) {
        Ok(resp) => {
            let text = resp.into_string()
                .map_err(|e| format!("读取 AI 响应失败：{e}"))?;
            let usage = parse_ai_usage(&text);
            parse_ai_response(&text)
                .map(|answer| AiReply { text: answer, usage })
        }
        Err(ureq::Error::Status(code, resp)) => {
            let detail = resp.into_string().unwrap_or_default();
            let detail = truncate_chars(detail.trim(), 300);
            let hint = match code {
                401 | 403 => "，请检查 API Key 是否正确",
                404 => "，请检查 Base URL 和模型名",
                429 => "，已限流，请稍后再试",
                _ => "",
            };
            Err(format!("AI 请求失败（HTTP {code}）{hint}：{detail}"))
        }
        Err(e) => Err(format!("AI 请求失败（网络）：{e}")),
    }
}

/// 解析 /models 响应：OpenAI 兼容 data[].id，也兼容 models[] 字符串/对象。
/// 免费模型判定：Kilo/OpenRouter 命名惯例 xxx:free、kilo-auto/free、
/// beam-free、free-xxx 段；普通含 free 子串的名字（如 freedom）不算
fn model_is_free(model: &str) -> bool {
    let m = model.to_lowercase();
    m.contains(":free") || m.ends_with("/free")
        || m.contains("-free") || m.contains("/free-")
        || m.starts_with("free-") || m == "free"
}

/// 推理模型判定：按模型名标记 reasoning/thinking/reasoner/
/// deepseek-r1/o1/o3/o4/qwq 等段；普通含 r1/o1 子串的段
/// （如 turbo1、pro1）不误判。推理模型思考耗额度、
/// 正文易为空，助教推荐非推理。
fn model_is_reasoning(model: &str) -> bool {
    let m = model.to_lowercase();
    if m.contains("reasoning") || m.contains("thinking")
        || m.contains("reasoner") {
        return true;
    }
    m.split(|c: char| matches!(c, '/' | '-' | '_' | ':' | '.'))
        .any(|seg| matches!(seg,
            "r1" | "o1" | "o3" | "o4" | "qwq" | "think"))
}

/// 模型列表筛选（学 QwenPaw）：搜索子串（多关键词全命中）+
/// 只看免费 + 只看已启用 + 只看非推理，四者叠加
fn model_matches_filter(model: &str, query: &str,
                        free_only: bool, enabled_only: bool,
                        non_reasoning_only: bool,
                        enabled: &[String]) -> bool {
    if free_only && !model_is_free(model) { return false; }
    if non_reasoning_only && model_is_reasoning(model) {
        return false;
    }
    if enabled_only && !enabled.iter().any(|m| m == model) {
        return false;
    }
    let lower = model.to_lowercase();
    query.to_lowercase().split_whitespace()
        .all(|kw| lower.contains(kw))
}

fn parse_ai_models(text: &str) -> Result<Vec<String>, String> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("模型列表不是有效 JSON：{e}"))?;
    if let Some(err) = value.get("error") {
        let msg = err.get("message").and_then(|m| m.as_str())
            .map(|m| m.to_string()).unwrap_or_else(|| err.to_string());
        return Err(format!("拉取模型失败：{msg}"));
    }
    let items = value.get("data").and_then(|v| v.as_array())
        .or_else(|| value.get("models").and_then(|v| v.as_array()))
        .cloned().unwrap_or_default();
    let mut models: Vec<String> = items.iter().filter_map(|item| {
        item.as_str().map(|t| t.to_string())
            .or_else(|| item.get("id").and_then(|t| t.as_str())
                .map(|t| t.to_string()))
            .or_else(|| item.get("name").and_then(|t| t.as_str())
                .map(|t| t.to_string()))
    }).filter(|m| !m.trim().is_empty()).collect();
    models.sort();
    models.dedup();
    if models.is_empty() {
        Err("接口返回了空模型列表，可手填模型名添加".into())
    } else {
        Ok(models)
    }
}

/// 真拉取服务商 /models（阻塞，须后台线程）；失败真报错，可改手填。
fn fetch_ai_models(provider: AiProviderConfig)
    -> Result<(String, Vec<String>), String> {
    provider.validate_base()?;
    let mut request = ureq::get(&provider.models_endpoint())
        .set("Accept", "application/json")
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(30));
    if !provider.api_key.trim().is_empty() {
        request = request.set("Authorization",
            &format!("Bearer {}", provider.api_key.trim()));
    }
    match request.call() {
        Ok(resp) => {
            let text = resp.into_string()
                .map_err(|e| format!("读取模型列表失败：{e}"))?;
            parse_ai_models(&text).map(|models| (provider.id, models))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let detail = resp.into_string().unwrap_or_default();
            let detail = truncate_chars(detail.trim(), 300);
            let hint = match code {
                401 | 403 => "，请检查 API Key 是否正确",
                404 => "，该服务商可能不支持 /models，可手填模型名",
                429 => "，已限流，请稍后再试",
                _ => "",
            };
            Err(format!("拉取模型失败（HTTP {code}）{hint}：{detail}"))
        }
        Err(e) => Err(format!("拉取模型失败（网络）：{e}，可手填模型名")),
    }
}

/// 连通测试（学 QwenPaw，阻塞须后台线程）：真请求 /models，
/// 成功报延迟+模型数；/models 不支持(404)且已选默认模型时
/// 退回最小 chat 请求验证；失败报真实 HTTP/网络错误。
fn test_ai_connection(provider: AiProviderConfig) -> Result<String, String> {
    provider.validate_base()?;
    let start = std::time::Instant::now();
    let mut request = ureq::get(&provider.models_endpoint())
        .set("Accept", "application/json")
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(20));
    if !provider.api_key.trim().is_empty() {
        request = request.set("Authorization",
            &format!("Bearer {}", provider.api_key.trim()));
    }
    match request.call() {
        Ok(resp) => {
            let text = resp.into_string()
                .map_err(|e| format!("连通测试失败：读取响应失败：{e}"))?;
            let models = parse_ai_models(&text)
                .map_err(|e| format!("连通测试失败：{e}"))?;
            Ok(format!("连通成功：{} 延迟 {} ms，{} 个模型可用。",
                provider.name, start.elapsed().as_millis(), models.len()))
        }
        Err(ureq::Error::Status(404, _))
            if !provider.default_model.trim().is_empty() => {
            // /models 不支持：最小 chat 验证默认模型
            let body = serde_json::json!({
                "model": provider.default_model,
                "messages": [{"role": "user", "content": "ping"}],
                "max_tokens": 1,
            });
            let mut req = ureq::post(&provider.chat_endpoint())
                .set("Content-Type", "application/json")
                .set("User-Agent", "RobotBlocks")
                .timeout(std::time::Duration::from_secs(30));
            if !provider.api_key.trim().is_empty() {
                req = req.set("Authorization",
                    &format!("Bearer {}", provider.api_key.trim()));
            }
            match req.send_string(&body.to_string()) {
                Ok(_) => Ok(format!(
                    "连通成功：{} 不支持 /models，最小对话验证通过，延迟 {} ms，默认模型 {}。",
                    provider.name, start.elapsed().as_millis(),
                    provider.default_model)),
                Err(ureq::Error::Status(code, resp)) => {
                    let detail = truncate_chars(
                        resp.into_string().unwrap_or_default().trim(), 300);
                    Err(format!("连通测试失败（HTTP {code}）：{detail}"))
                }
                Err(e) => Err(format!("连通测试失败（网络）：{e}")),
            }
        }
        Err(ureq::Error::Status(code, resp)) => {
            let detail = truncate_chars(
                resp.into_string().unwrap_or_default().trim(), 300);
            let hint = match code {
                401 | 403 => "，请检查 API Key 是否正确",
                404 => "，该服务商可能不支持 /models，先选默认模型再测",
                429 => "，已限流，请稍后再试",
                _ => "",
            };
            Err(format!("连通测试失败（HTTP {code}）{hint}：{detail}"))
        }
        Err(e) => Err(format!("连通测试失败（网络）：{e}")),
    }
}

/// 单个模型连通测试（模型列表行尾小闪电，阻塞须后台线程）：
/// 对该模型发最小 chat 请求（只回复 OK，max_tokens=32），
/// 成功返回延迟 ms；HTTP/网络/空正文都如实报错，
/// 推理模型思考耗尽额度也会在这里暴露，方便选模型时避开。
fn test_ai_model(provider: AiProviderConfig, model: &str)
    -> Result<u128, String> {
    provider.validate_base()?;
    let start = std::time::Instant::now();
    let body = serde_json::json!({
        "model": model,
        "messages": [{"role": "user", "content": "只回复 OK"}],
        "temperature": 0.0,
        "max_tokens": 32,
        "stream": false,
    });
    let mut request = ureq::post(&provider.chat_endpoint())
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(30));
    if !provider.api_key.trim().is_empty() {
        request = request.set("Authorization",
            &format!("Bearer {}", provider.api_key.trim()));
    }
    match request.send_string(&body.to_string()) {
        Ok(resp) => {
            let text = resp.into_string()
                .map_err(|e| format!("读取响应失败：{e}"))?;
            parse_ai_response(&text)?;
            Ok(start.elapsed().as_millis())
        }
        Err(ureq::Error::Status(code, resp)) => {
            let detail = truncate_chars(
                resp.into_string().unwrap_or_default().trim(), 300);
            let hint = match code {
                401 | 403 => "，请检查 API Key 是否正确",
                404 => "，请检查 Base URL 和模型名",
                429 => "，已限流，请稍后再试",
                _ => "",
            };
            Err(format!("HTTP {code}{hint}：{detail}"))
        }
        Err(e) => Err(format!("网络错误：{e}")),
    }
}

/// 单测结果缓存键：服务商 + Base URL + 模型名。
/// 改了 Base URL 旧结果自动失效，不拿旧成功误导。
fn ai_model_test_key(provider: &AiProviderConfig, model: &str) -> String {
    format!("{}\n{}\n{}", provider.id, provider.base_url.trim(), model)
}

/// 延迟显示：<1s 显示 ms，>=1s 显示秒（一位小数）
fn format_latency(ms: u128) -> String {
    if ms < 1000 { format!("{ms} ms") }
    else { format!("{:.1} s", ms as f64 / 1000.0) }
}

/// 小闪电按钮（绘制图标，不用 emoji 防豆腐块）：
/// 简约细线条小闪电（约 6×11px），悬停淡底，测试中呼吸闪烁。
fn lightning_button(ui: &mut egui::Ui, enabled: bool, testing: bool,
                    tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(16.0, 16.0),
        if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if resp.hovered() && enabled {
            painter.rect_filled(rect, 4.0,
                ui.visuals().widgets.hovered.bg_fill);
        }
        // 测试中呼吸：alpha 随时间起伏，并持续重绘
        let alpha: u8 = if testing {
            let t = ui.input(|i| i.time);
            ui.ctx().request_repaint();
            (150.0 + 105.0 * (t * 6.0).sin().abs()) as u8
        } else if enabled { 230 } else { 80 };
        let color = egui::Color32::from_rgba_unmultiplied(
            245, 166, 35, alpha);
        let c = rect.center();
        // 细线条描边闪电轮廓，不填充，简约不抢眼
        let pt = |x: f32, y: f32| egui::pos2(c.x + x, c.y + y);
        let pts = vec![
            pt(1.2, -5.5), pt(-2.8, 0.8), pt(-0.3, 0.8),
            pt(-1.2, 5.5), pt(2.8, -0.8), pt(0.3, -0.8),
            pt(1.2, -5.5),
        ];
        painter.add(egui::Shape::line(
            pts, egui::Stroke::new(1.2_f32, color)));
    }
    resp.on_hover_text(tooltip)
}

/// 递归重命名变量/模块引用
/// 整词替换标识符：A 改名不误伤 A1，文本内容不替换
/// 标识符校验：字母/下划线开头、字母数字下划线、非 Python 关键字
fn valid_ident(name: &str) -> bool {
    const KW: &[&str] = &["False", "None", "True", "and", "as", "assert",
        "async", "await", "break", "class", "continue", "def", "del",
        "elif", "else", "except", "finally", "for", "from", "global",
        "if", "import", "in", "is", "lambda", "nonlocal", "not", "or",
        "pass", "raise", "return", "try", "while", "with", "yield"];
    !name.is_empty() && !KW.contains(&name)
        && name.chars().next().map(|c| c.is_alphabetic() || c == '_')
            .unwrap_or(false)
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}
fn replace_token(text: &str, old: &str, new: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            if word == old { out.push_str(new); } else { out.push_str(&word); }
            word.clear();
            out.push(c);
        }
    }
    if word == old { out.push_str(new); } else { out.push_str(&word); }
    out
}
fn rename_in_block(b: &mut Block, old: &str, new: &str, is_module: bool) {
    if b.var_name == old {
        let is_mod_block = b.kind.starts_with("module_");
        if is_mod_block == is_module {
            b.var_name = new.to_string();
            b.label = replace_token(&b.label, old, new);
        }
    }
    // 变量改名同步手填引用（输出 A、比较左值 A 等），
    // 否则试运行报旧变量未赋值；文本/注释/输入提示不替换
    if !is_module && !matches!(b.kind.as_str(), "text" | "comment" | "input") {
        b.value = replace_token(&b.value, old, new);
        b.left_text = replace_token(&b.left_text, old, new);
        b.right_text = replace_token(&b.right_text, old, new);
    }
    for child in [&mut b.next, &mut b.body, &mut b.body2, &mut b.input, &mut b.input2] {
        if let Some(c) = child { rename_in_block(c, old, new, is_module); }
    }
}

/// 三角删除探测：快速拖向垃圾桶时，判定区沿速度方向扩展为三角形。
/// 慢速（<900px/s）返回 None，判定与显示 54x54 完全一致。
/// 三角形：顶点在垃圾桶中心沿速度方向前方 reach 处（覆盖过冲），
/// 底边在中心后方（覆盖欠冲），底宽随速度增大；reach/half 均有上限防误判。
fn trash_triangle(pointer: egui::Pos2, trash: egui::Rect,
                  vel: egui::Vec2) -> Option<[egui::Pos2; 3]> {
    let speed = vel.length();
    if speed < 900.0 { return None; }
    let dir = vel / speed;
    let center = trash.center();
    let to_center = center - pointer;
    // 朝向校验：指针轨迹须对准垃圾桶（横向偏差小），
    // 且未远离（前方 460px 内，或已过冲到中心后方 reach 内）
    let along = to_center.dot(dir);
    let lateral = to_center.dot(egui::vec2(-dir.y, dir.x)).abs();
    let reach = (70.0 + (speed - 900.0) * 0.06).clamp(70.0, 180.0);
    if lateral > 110.0 || along > 460.0 || along < -reach { return None; }
    let half = (40.0 + (speed - 900.0) * 0.03).clamp(40.0, 95.0);
    let perp = egui::vec2(-dir.y, dir.x);
    let apex = center + dir * reach;
    let base = center - dir * (reach * 0.65);
    Some([apex, base + perp * half, base - perp * half])
}

fn point_in_triangle(p: egui::Pos2, tri: [egui::Pos2; 3]) -> bool {
    let sign = |a: egui::Pos2, b: egui::Pos2, c: egui::Pos2| {
        (a.x - c.x) * (b.y - c.y) - (b.x - c.x) * (a.y - c.y)
    };
    let d1 = sign(p, tri[0], tri[1]);
    let d2 = sign(p, tri[1], tri[2]);
    let d3 = sign(p, tri[2], tri[0]);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// 全部积木链包围盒并集的几何中心（画布坐标）；无积木返回 None。
fn blocks_geometric_center(blocks: &[Block]) -> Option<egui::Pos2> {
    let mut min = egui::pos2(f32::INFINITY, f32::INFINITY);
    let mut max = egui::pos2(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for b in blocks {
        min.x = min.x.min(b.x);
        min.y = min.y.min(b.y);
        max.x = max.x.max(b.x + b.chain_width());
        max.y = max.y.max(b.y + b.chain_height());
    }
    if blocks.is_empty() { None }
    else { Some(egui::pos2((min.x + max.x) / 2.0, (min.y + max.y) / 2.0)) }
}

/// 复位（zoom 回到 1.0）时的 pan：让积木几何中心落在画布中心，
/// 而不是把平移清零后积木偏在左上。无积木时 pan 归零。
/// 屏幕坐标 = canvas_rect.min + pan + 画布坐标 * zoom，
/// 故 pan = 画布中心 - canvas_rect.min - 几何中心（zoom=1）。
fn reset_view_pan(canvas_rect: egui::Rect, blocks: &[Block]) -> egui::Vec2 {
    match blocks_geometric_center(blocks) {
        Some(center) => canvas_rect.center() - canvas_rect.min - center.to_vec2(),
        None => egui::Vec2::ZERO,
    }
}

/// 拖拽链屏幕包围盒（删除判定以积木本体为准，不看鼠标）
fn block_screen_rect(b: &Block, canvas_rect: egui::Rect,
                     pan: egui::Vec2, zoom: f32) -> egui::Rect {
    let pos = canvas_rect.min + pan + egui::vec2(b.x, b.y) * zoom;
    egui::Rect::from_min_size(pos,
        egui::vec2(b.chain_width() * zoom, b.chain_height() * zoom))
}

/// 松手删除判定（积木本体）：拖拽链包围盒与垃圾桶判定区（72x72）
/// 重叠面积达到垃圾桶面积 18%，或积木中心进入判定区，即删除；
/// 鼠标在桶上但积木没碰到不删，积木碰到但鼠标在别处也删。
/// 快速拖动三角探测同样以积木中心/前端为准（三角隐形）。
fn block_in_trash_zone(block: egui::Rect, trash: egui::Rect,
                       vel: egui::Vec2) -> bool {
    let zone = trash.expand(9.0);
    let inter = block.intersect(zone);
    let overlap = if inter.is_positive() {
        inter.width() * inter.height() } else { 0.0 };
    if overlap >= trash.width() * trash.height() * 0.18
        || zone.contains(block.center()) {
        return true;
    }
    // 三角探测：以积木中心轨迹对准垃圾桶，中心或朝向前端进入三角区
    let center = block.center();
    if let Some(tri) = trash_triangle(center, trash, vel) {
        let front = center + vel.normalized() * (block.width() / 2.0);
        return point_in_triangle(center, tri)
            || point_in_triangle(front, tri)
            || [block.left_top(), block.right_top(),
                block.left_bottom(), block.right_bottom()]
                .iter().any(|c| point_in_triangle(*c, tri));
    }
    false
}

/// 功能区删除判定（积木本体）：包围盒进入左侧功能区的宽度
/// 达到自身宽度 35%（上限 48px），且纵向与画布重叠
fn block_over_function_area(block: egui::Rect, canvas_rect: egui::Rect) -> bool {
    let entered = canvas_rect.min.x - block.left();
    let need = (block.width() * 0.35).min(48.0);
    entered >= need
        && block.bottom() > canvas_rect.top()
        && block.top() < canvas_rect.bottom()
}

/// 输出行：报错行标红显眼，正常行保持默认色。
/// 试运行/保存/打开等内部报错以「错误：」开头自动识别；
/// 终端系统命令的 stderr 整段强制标红（见 OutputLine::error），
/// stdout 与普通提示不标，渲染时不设颜色即默认色。
#[derive(Clone)]
struct OutputLine {
    text: String,
    error: bool,
}
impl OutputLine {
    fn new(text: String) -> Self {
        let error = output_text_is_error(&text);
        Self { text, error }
    }
    /// 已知是报错的行（终端 stderr）直接标红，不看文本长相
    fn error(text: String) -> Self {
        Self { text, error: true }
    }
}
impl From<String> for OutputLine {
    fn from(text: String) -> Self { Self::new(text) }
}
fn output_text_is_error(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("错误") || t.starts_with("执行失败")
        || t.starts_with("Error:") || t.starts_with("error:")
}
/// 输出行渲染：报错红色加粗，正常不设颜色（默认色）
fn output_label(line: &OutputLine) -> egui::Label {
    if line.error {
        egui::Label::new(egui::RichText::new(&line.text)
            .color(egui::Color32::from_rgb(255, 59, 48)).strong())
    } else {
        egui::Label::new(&line.text)
    }
}

struct App {
    cats: Vec<Category>,
    selected_cat: Option<usize>,
    canvas: Vec<Block>,
    output: Vec<OutputLine>,
    dark: bool,
    lang_en: bool, // 界面语言：false 中文 / true English（小地球切换）
    // 快照含画布+变量+模块：只存画布时撤销恢复不了删掉的变量/模块
    undo_stack: Vec<(Vec<Block>, Vec<String>, Vec<String>)>,
    redo_stack: Vec<(Vec<Block>, Vec<String>, Vec<String>)>,
    term_input: String,
    search_query: String, // 右侧积木搜索关键词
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
    snap_flash_rect: Option<egui::Rect>, // 吸附成功闪光的槽位（画布坐标）
    snap_hint_spring: Spring, // 接近槽位时高亮放大弹簧（0 静止）
    press_springs: HashMap<String, Spring>,
    trash_spring: Spring,
    variables: Vec<String>,
    new_var_input: String,
    var_msg: String,
    theme_manual: bool,
    copy_msg: String,
    right_collapsed: bool,   // 右侧栏收缩到边栏（只留窄边，点开恢复）
    show_code_panel: bool,   // 代码预览独立展开面板
    show_reverse_panel: bool, // 代码反向生成快速面板（查看代码旁入口）
    show_output_panel: bool, // 输出独立展开面板
    code_panel_rect: Option<egui::Rect>,
    reverse_panel_rect: Option<egui::Rect>,
    output_panel_rect: Option<egui::Rect>,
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
    // 属性菜单打开前状态：菜单内直接改参数不经 snapshot，
    // 首次变更时把前置状态入撤销栈，改参数可撤销
    context_menu_pre: Option<((Vec<Block>, Vec<String>, Vec<String>), String)>,
    canvas_rect: Option<egui::Rect>,
    drag_chain: Option<usize>, // 正在拖拽的链（松手判定删除/吸附，不依赖 drag_stopped）
    drag_grab: egui::Vec2, // 整链抓取偏移（画布坐标）：绝对定位防增量丢帧假连接
    drag_last_pos: Option<egui::Pos2>, // 拖拽速度跟踪：上一帧指针位置
    drag_velocity: egui::Vec2, // 平滑后的拖拽速度向量（px/s），三角删除探测用
    inline_edit: Option<InlineEdit>, // 点击参数槽的内联编辑
    project_path: Option<std::path::PathBuf>,
    dirty: bool,
    last_hash: u64,
    last_autosave: f64,
    pending_new: bool,
    pending_open: bool,
    pending_hash: u64,
    target_lang: TargetLang,
    rename_input: String,
    serial_ports: Vec<String>,
    serial_selected: String,
    serial_baud: u32,
    // 波特率悬浮子菜单：悬停展开，安全三角内移动不收起，
    // 离开安全区后延迟收起（防斜向移动到子菜单时中途消失）
    serial_baud_hover_open: bool,
    serial_baud_close_at: f64, // 收起截止时间（ctx time），0=未计时
    serial_baud_last_seen: f64, // 上次串口菜单绘制时间，菜单关过则重置
    serial_baud_last_pointer: Option<egui::Pos2>, // 安全三角顶点
    serial_baud_submenu_rect: Option<egui::Rect>,
    serial_conn: Option<Box<dyn serialport::SerialPort>>,
    serial_connected_port: String, // 实际连接的端口（断开后保留作状态显示）
    serial_last_check: f64, // 上次枚举端口查断开的时间（ctx time）
    serial_missing_checks: u8, // 连续枚举不到已连接端口的次数，防瞬时枚举抖动误断
    serial_log: Vec<String>,
    serial_partial: String, // 未收到换行的半行（跨读包拼接，不提前断行）
    serial_rx_pending: Vec<u8>, // 跨读包被截断的多字节 UTF-8 尾巴
    serial_skip_lf: bool, // 上一包以 \r 结尾，吞掉下一包开头的 \n 防多空行
    serial_send: String,
    serial_msg: String,
    show_serial_monitor: bool, // 串口监视窗口开关（可关，串口菜单可重开）
    serial_monitor_rect: Option<egui::Rect>,
    serial_monitor_just_opened: bool, // 打开当帧跳过点外关闭，防菜单点击同帧误关
    // 串口监视与模块面板同一套自管拖动/八向缩放（原生 Window 缩放
    // 与内容固定高脱节：放大日志区不长、滑动条不贴右缘）
    serial_monitor_pos: Option<egui::Pos2>,
    serial_monitor_drag: Option<egui::Vec2>,
    serial_monitor_size: egui::Vec2,
    serial_monitor_chrome: egui::Vec2,
    serial_monitor_resize: Option<(u8, egui::Pos2, egui::Rect)>,
    serial_monitor_blank: Vec<egui::Rect>,
    auto_update: bool,
    extensions: Vec<Extension>,       // 全部可用扩展（内置 + 以后外部 JSON）
    enabled_extensions: Vec<String>,  // 已启用扩展 id（持久化 settings）
    show_extension_manager: bool,
    ext_panel_just_opened: bool, // 打开当帧跳过点外关闭，防入口点击同帧误关
    ext_panel_pos: Option<egui::Pos2>,       // 模块面板位置（自管，拖动绝对跟随）
    ext_panel_drag: Option<egui::Vec2>,      // 拖动抓取偏移（指针-面板左上）
    ext_panel_size: egui::Vec2,              // 面板外框尺寸（自管，目标外框）
    ext_panel_chrome: egui::Vec2,            // 实测外框-fixed_size 差（frame 边距等）
    ext_panel_resize: Option<(u8, egui::Pos2, egui::Rect)>, // 缩放：方向/起始指针/起始矩形
    ext_panel_rect: Option<egui::Rect>,      // 上帧面板矩形（空白区判定/画布屏蔽）
    ext_panel_blank: Vec<egui::Rect>,        // 上帧空白拖动区（拖动条/说明/分隔）
    ext_search: String,
    ext_filter: String,
    favorite_extensions: Vec<String>,
    recent_extensions: Vec<String>,
    ext_tab: String,              // modules 模块面板 / ai_config AI配置 / code 代码反向
    custom_extensions: Vec<Extension>, // 已保存自定义扩展（持久化 settings，启动恢复）
    code_reverse_input: String,
    code_reverse_msg: String,
    // AI 生成代码：描述 -> 受限 Python -> 自动写入代码反向输入框 -> 解析生成积木
    ai_blocks_prompt: String,
    ai_blocks_msg: String,
    ai_blocks_rx: Option<std::sync::mpsc::Receiver<Result<AiReply, String>>>,
    ai_blocks_pending_cache_key: Option<String>,
    ai_blocks_input_tokens: usize,
    trial_rx: Option<std::sync::mpsc::Receiver<TrialEvent>>,
    trial_reply_tx: Option<std::sync::mpsc::Sender<Option<String>>>,
    trial_prompt: Option<String>, // 试运行等待输入的提示（弹窗）
    trial_input_text: String,
    trial_input_focus: bool,
    trial_output_base: Vec<OutputLine>, // 本次试运行前的输出，事件快照拼在其后
    update_rx: Option<std::sync::mpsc::Receiver<UpdateEvent>>,
    update_status: Option<UpdateStatus>, // 仅手动检测更新时显示
    update_manual: bool,
    show_ai_assistant: bool,       // 右下角悬浮 AI 助手面板
    ai_input: String,
    ai_messages: Vec<(bool, String)>, // (是否用户, 内容)
    ai_rx: Option<std::sync::mpsc::Receiver<Result<AiReply, String>>>,
    ai_answer_cache: HashMap<String, String>, // 相同问题同上下文复用，0 token
    ai_pending_cache_key: Option<String>,
    ai_pending_input_tokens: usize,
    ai_last_usage: String, // 本次用量一行（真实 usage 或估算/缓存）
    ai_assistant_rect: Option<egui::Rect>, // 上帧矩形，画布屏蔽点击/缩放
    ai_settings: AiSettings,       // 默认关闭，开关在模块面板，用户自选接口/模型/Key
    ai_config_msg: String,
    ai_model_input: String,        // 手填模型名
    ai_model_search: String,       // 模型列表搜索（学 QwenPaw 筛选）
    ai_model_free_only: bool,      // 只看免费模型
    ai_model_enabled_only: bool,   // 只看已启用模型
    ai_model_non_reasoning_only: bool, // 只看非推理模型
    ai_models_rx: Option<std::sync::mpsc::Receiver<
        Result<(String, Vec<String>), String>>>,
    ai_test_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    ai_test_msg: String,
    // 模型行尾小闪电单测：一次测一个，结果按缓存键存行尾显示
    ai_model_test_rx: Option<std::sync::mpsc::Receiver<
        (String, Result<u128, String>)>>,
    ai_model_testing: Option<String>, // 正在测的缓存键
    ai_model_test_results: HashMap<String, Result<u128, String>>,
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

/// 已连接端口是否还在系统枚举里（设备拔掉后会消失）
fn serial_port_present(ports: &[String], connected: &str) -> bool {
    !connected.is_empty() && ports.iter().any(|p| p == connected)
}

/// 串口读超时/无数据不是断开；其余读错误（设备移除等）才判定断开
fn serial_read_is_timeout(kind: std::io::ErrorKind) -> bool {
    matches!(kind, std::io::ErrorKind::TimedOut
        | std::io::ErrorKind::WouldBlock
        | std::io::ErrorKind::Interrupted)
}

/// 把一包串口字节并入日志：此前每包直接 lines()，一行被拆到
/// 两包就断成两行、空行被丢、\r\n 跨包多出空行、多字节中文
/// 被截断成乱码。现半行留在 partial 等换行才入日志，空行保留，
/// \r / \n / \r\n 都只算一次换行，截断的 UTF-8 尾巴留到下一包。
fn serial_append_chunk(log: &mut Vec<String>, partial: &mut String,
                       pending: &mut Vec<u8>, skip_lf: &mut bool,
                       bytes: &[u8]) {
    pending.extend_from_slice(bytes);
    // 只解码完整 UTF-8 前缀，不完整的尾巴留 pending；
    // 真正的非法字节用替换符并跳过，防卡死后续数据
    let mut text = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(t) => { text.push_str(t); pending.clear(); break; }
            Err(e) => {
                let valid = e.valid_up_to();
                text.push_str(unsafe {
                    std::str::from_utf8_unchecked(&pending[..valid]) });
                match e.error_len() {
                    Some(n) => {
                        text.push('\u{fffd}');
                        pending.drain(..valid + n);
                    }
                    None => { pending.drain(..valid); break; }
                }
            }
        }
    }
    for ch in text.chars() {
        match ch {
            '\n' if *skip_lf => { *skip_lf = false; }
            '\n' => {
                log.push(std::mem::take(partial));
            }
            '\r' => {
                log.push(std::mem::take(partial));
                *skip_lf = true;
            }
            _ => {
                *skip_lf = false;
                partial.push(ch);
                // 无换行的长流也不能无限涨：超长半行先入日志，
                // 显示层自动折行，复制时仍是连续文本段
                if partial.chars().count() >= 4096 {
                    log.push(std::mem::take(partial));
                }
            }
        }
    }
    if log.len() > 500 {
        let excess = log.len() - 500;
        log.drain(..excess);
    }
}

/// 监视窗口的整段文本：已完成行 + 未换行的半行，
/// 一整块交给只读多行文本框，才能跨行拖选复制
fn serial_log_text(log: &[String], partial: &str) -> String {
    let mut text = log.join("\n");
    if !partial.is_empty() {
        if !text.is_empty() { text.push('\n'); }
        text.push_str(partial);
    }
    text
}

/// 点是否在三角形内（含边）
fn point_in_triangle(p: egui::Pos2, a: egui::Pos2,
                     b: egui::Pos2, c: egui::Pos2) -> bool {
    let sign = |p1: egui::Pos2, p2: egui::Pos2, p3: egui::Pos2| {
        (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y)
    };
    let d1 = sign(p, a, b);
    let d2 = sign(p, b, c);
    let d3 = sign(p, c, a);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// 波特率子菜单安全三角：顶点为指针最后停留在波特率行上的位置，
/// 底边为子菜单朝向行的一侧（右侧展开取左边缘，左侧展开取右边缘），
/// 底边上下各外扩 8px。指针斜向移往子菜单时只要还在三角内就不收起。
fn baud_safe_triangle_contains(pointer: egui::Pos2, apex: egui::Pos2,
                               submenu: egui::Rect, flipped: bool) -> bool {
    let edge_x = if flipped { submenu.right() } else { submenu.left() };
    point_in_triangle(pointer, apex,
        egui::pos2(edge_x, submenu.top() - 8.0),
        egui::pos2(edge_x, submenu.bottom() + 8.0))
}

impl Default for App {
    fn default() -> Self {
        // 启动恢复自动保存
        let restored = std::fs::read_to_string(autosave_path()).ok()
            .and_then(|t| serde_json::from_str::<Project>(&t).ok());
        let (canvas0, variables0, modules0, project_ext0, restored_msg) =
            match restored {
            Some(pr) => {
                let n = pr.canvas.len();
                let vars = if pr.variables.is_empty() {
                    vec!["A".into()] } else { pr.variables };
                (pr.canvas, vars, pr.modules, pr.extensions,
                 format!("已恢复自动保存（{n} 条积木链）"))
            }
            _ => (vec![], vec!["A".into()], vec![], vec![], String::new()),
        };
        let (auto_update0, mut enabled_ext0, favorite_ext0, recent_ext0,
             ai_settings0, custom_ext0, lang_en0) = load_settings();
        set_ui_en(lang_en0);
        for id in project_ext0 {
            if !enabled_ext0.contains(&id) { enabled_ext0.push(id); }
        }
        let mut output0 = vec![OutputLine::new(
            format!("RobotBlocks v{VERSION} 就绪"))];
        if !restored_msg.is_empty() { output0.push(restored_msg.into()); }
        let mut app = Self { cats: categories(), selected_cat: None, canvas: canvas0,
               output: output0, dark: false, lang_en: lang_en0,
               undo_stack: vec![], redo_stack: vec![], term_input: String::new(), search_query: String::new(), tex_cache: HashMap::new(),
               selected: None, zoom: 1.0, pan: egui::Vec2::ZERO,
               cat_springs: vec![Spring::new(1.0); 5],
               flyout_spring: Spring::new(0.0), flyout_cat: None,
               flyout_jump: None,
               flyout_open_time: 0.0, snap_scale: Spring::new(1.0),
               snap_chain: None, snap_flash: 0.0, snap_flash_rect: None,
               snap_hint_spring: Spring::new(0.0),
               press_springs: HashMap::new(), trash_spring: Spring::new(1.0),
               variables: variables0, new_var_input: String::new(),
               var_msg: String::new(), theme_manual: false, copy_msg: String::new(),
               right_collapsed: false, show_code_panel: false,
               show_reverse_panel: false, show_output_panel: false,
               code_panel_rect: None, reverse_panel_rect: None,
               output_panel_rect: None,
               modules: modules0, new_module_input: String::new(),
               module_msg: String::new(), flyout_drag: None, canvas_rect: None,
               detach_drag: None, detach_grab: egui::Vec2::ZERO, context_menu: None, context_menu_just_opened: false, context_menu_pre: None,
               workspace_menu: None, workspace_menu_just_opened: false,
               confirm_delete_all: false,
               drag_chain: None, drag_grab: egui::Vec2::ZERO, drag_last_pos: None,
               drag_velocity: egui::Vec2::ZERO, inline_edit: None,
               project_path: None, dirty: false, last_hash: 0, last_autosave: 0.0,
               pending_new: false, pending_open: false, pending_hash: 0, target_lang: TargetLang::Python,
               rename_input: String::new(),
               serial_ports: vec![], serial_selected: String::new(),
               serial_baud: 115200,
               serial_baud_hover_open: false, serial_baud_close_at: 0.0,
               serial_baud_last_seen: 0.0, serial_baud_last_pointer: None,
               serial_baud_submenu_rect: None,
               serial_conn: None,
               serial_connected_port: String::new(), serial_last_check: 0.0,
               serial_missing_checks: 0, serial_log: vec![],
               serial_partial: String::new(), serial_rx_pending: vec![],
               serial_skip_lf: false,
               serial_send: String::new(), serial_msg: String::new(),
               show_serial_monitor: true, serial_monitor_rect: None,
               serial_monitor_just_opened: false,
               serial_monitor_pos: None, serial_monitor_drag: None,
               serial_monitor_size: egui::vec2(420.0, 380.0),
               serial_monitor_chrome: egui::vec2(16.0, 16.0),
               serial_monitor_resize: None,
               serial_monitor_blank: Vec::new(),
               auto_update: auto_update0,
               extensions: all_extensions(),
               enabled_extensions: enabled_ext0,
               show_extension_manager: false, ext_panel_just_opened: false,
               ext_panel_pos: None, ext_panel_drag: None,
               ext_panel_size: egui::vec2(820.0, 700.0),
               ext_panel_chrome: egui::vec2(16.0, 16.0),
               ext_panel_resize: None,
               ext_panel_rect: None, ext_panel_blank: Vec::new(),
               ext_search: String::new(), ext_filter: "全部".into(),
               favorite_extensions: favorite_ext0,
               recent_extensions: recent_ext0,
               ext_tab: "modules".into(),
               custom_extensions: custom_ext0,
               code_reverse_input: String::new(),
               code_reverse_msg: String::new(),
               ai_blocks_prompt: String::new(),
               ai_blocks_msg: String::new(), ai_blocks_rx: None,
               ai_blocks_pending_cache_key: None, ai_blocks_input_tokens: 0,
               trial_rx: None, trial_reply_tx: None, trial_prompt: None,
               trial_input_text: String::new(), trial_input_focus: false,
               trial_output_base: Vec::new(),
               update_rx: None, update_status: None, update_manual: false,
               show_ai_assistant: false,
               ai_input: String::new(),
               ai_messages: Vec::new(),
               ai_rx: None,
               ai_answer_cache: HashMap::new(),
               ai_pending_cache_key: None,
               ai_pending_input_tokens: 0,
               ai_last_usage: String::new(),
               ai_assistant_rect: None,
               ai_settings: ai_settings0,
               ai_config_msg: String::new(),
               ai_model_input: String::new(),
               ai_model_search: String::new(),
               ai_model_free_only: false,
               ai_model_enabled_only: false,
               ai_model_non_reasoning_only: false,
               ai_models_rx: None, ai_test_rx: None,
               ai_test_msg: String::new(),
               ai_model_test_rx: None, ai_model_testing: None,
               ai_model_test_results: HashMap::new() };
        app.rebuild_cats();
        cleanup_old_exe();
        if app.auto_update {
            app.start_update_check(false);
        }
        app
    }
}

impl App {
    /// 界面文案按当前语言选（主要文案中/英）
    fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.lang_en { en } else { zh }
    }
    /// 小地球切换中/英：同步绘制层全局标志、重建分类标签、持久化
    fn toggle_language(&mut self) {
        self.lang_en = !self.lang_en;
        set_ui_en(self.lang_en);
        self.rebuild_cats();
        self.save_all_settings();
        self.output.push(if self.lang_en {
            "Language: English".into()
        } else { "界面语言：中文".into() }.into());
    }
    fn start_update_check(&mut self, manual: bool) {
        if self.update_rx.is_some() { return; }
        self.update_manual = manual;
        self.update_status = if manual {
            Some(UpdateStatus::Checking)
        } else { None };
        let (tx, rx) = std::sync::mpsc::channel::<UpdateEvent>();
        self.update_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(check_latest_version());
        });
    }
    fn start_update_download(&mut self, url: String, size: u64) {
        let (tx, rx) = std::sync::mpsc::channel::<UpdateEvent>();
        self.update_rx = Some(rx);
        std::thread::spawn(move || download_update(&url, size, &tx));
    }
    /// AI 上下文：当前生成代码 + 选中积木 + 最近输出（含报错），
    /// 只带学习相关内容，截断防超长。
    /// 程序上下文（压缩版）：推理模型自动减量——代码/输出截断更严、
    /// 输出行数更少。普通模型也比旧版收紧，省 token 更快。
    fn ai_context(&self, reasoning: bool) -> String {
        let (code_max, out_max, out_lines) =
            if reasoning { (1200, 400, 8) } else { (3000, 1000, 12) };
        let selected = self.selected
            .and_then(|i| self.canvas.get(i))
            .map(|b| format!("选中积木链：{}\n选中链代码：\n{}",
                             b.prefix_label(),
                             truncate_chars(&b.code(0), code_max / 2)))
            .unwrap_or_else(|| "当前没有选中积木。".into());
        let recent_output = self.output.iter().rev().take(out_lines)
            .collect::<Vec<_>>().into_iter().rev()
            .map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        let enabled: Vec<String> = self.extensions.iter()
            .filter(|e| self.enabled_extensions.contains(&e.id))
            .map(|e| e.name.clone()).collect();
        format!(
            "目标语言：{}\n变量：{}\n模块：{}\n已启用扩展：{}\n{}\n\
             当前积木生成的代码：\n{}\n最近输出/报错：\n{}",
            self.target_lang.name(),
            if self.variables.is_empty() { "无".into() }
                else { self.variables.join("、") },
            if self.modules.is_empty() { "无".into() }
                else { self.modules.join("、") },
            if enabled.is_empty() { "无".into() }
                else { enabled.join("、") },
            selected,
            truncate_chars(&self.generated_code(), code_max),
            if recent_output.is_empty() { "（暂无输出）".into() }
                else { truncate_chars(&recent_output, out_max) },
        )
    }
    /// 轻量上下文（概念问题用）：只报名称不带代码/输出，省 token。
    fn ai_context_light(&self) -> String {
        let enabled: Vec<String> = self.extensions.iter()
            .filter(|e| self.enabled_extensions.contains(&e.id))
            .map(|e| e.name.clone()).collect();
        let selected = self.selected
            .and_then(|i| self.canvas.get(i))
            .map(|b| b.prefix_label())
            .unwrap_or_else(|| "无".into());
        format!("目标语言：{}；变量：{}；模块：{}；已启用扩展：{}；选中积木：{}",
            self.target_lang.name(),
            if self.variables.is_empty() { "无".into() }
                else { self.variables.join("、") },
            if self.modules.is_empty() { "无".into() }
                else { self.modules.join("、") },
            if enabled.is_empty() { "无".into() }
                else { enabled.join("、") },
            selected)
    }
    /// 悬浮助手专用上下文：只带最近终端输出，不带积木/代码/选中链。
    fn ai_terminal_context(&self, reasoning: bool) -> String {
        let (out_max, out_lines) =
            if reasoning { (400, 8) } else { (1000, 12) };
        let recent = self.output.iter().rev().take(out_lines)
            .collect::<Vec<_>>().into_iter().rev()
            .map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        if recent.is_empty() {
            "终端输出：（暂无输出）".into()
        } else {
            format!("终端输出：\n{}", truncate_chars(&recent, out_max))
        }
    }
    /// AI 助手整体配置（模块面板「AI 助手配置」页签）：
    /// 服务商 / Base URL / API Key / 模型拉取与筛选 / 默认模型 /
    /// 连通测试 / SOUL。悬浮助手只保留聊天框，不再放配置区。
    fn ai_config_ui(&mut self, ui: &mut egui::Ui, width: f32) {
        // 旧布局以 panel_w 为基准算内宽（panel_w-68 等），
        // 这里 width 为配置区可用宽，换算保持原比例。
        let panel_w = width + 68.0;
                                    ui.add_space(6.0);
                                    egui::Frame::none()
                                        .fill(ui.visuals().faint_bg_color)
                                        .rounding(10.0)
                                        .inner_margin(egui::Margin::same(10.0))
                                        .show(ui, |ui| {
                                        ui.set_width(panel_w - 68.0);
                                        ui.strong("模型导入");
                                        ui.label(egui::RichText::new(
                                            "启动开关在本面板上方（默认关闭）。选服务商，填 Base URL + API Key，\
                                             拉取或手填模型，勾选启用并选默认模型后即可对话。")
                                            .size(11.0)
                                            .color(ui.visuals().weak_text_color()));
                                        if let Err(e) =
                                                self.ai_settings.validate() {
                                            ui.label(egui::RichText::new(
                                                format!("还不能对话：{e}"))
                                                .size(11.0)
                                                .color(egui::Color32::from_rgb(
                                                    255, 149, 0)));
                                        } else {
                                            ui.label(egui::RichText::new(
                                                "模型已就绪，可以开始对话。")
                                                .size(11.0)
                                                .color(egui::Color32::from_rgb(
                                                    52, 199, 89)));
                                        }
                                        ui.add_space(4.0);
                                        ui.label("服务商");
                                        let providers: Vec<(String, String,
                                            bool)> = self.ai_settings.providers
                                            .iter().map(|p| (p.id.clone(),
                                                p.name.clone(),
                                                !p.default_model.is_empty()
                                                && p.enabled_models
                                                    .contains(&p.default_model)))
                                            .collect();
                                        ui.horizontal_wrapped(|ui| {
                                            for (id, name, ready) in providers {
                                                let selected = self.ai_settings
                                                    .selected_provider == id;
                                                let label = if ready {
                                                    format!("{name} ✓")
                                                } else { name };
                                                if ui.selectable_label(
                                                        selected, label)
                                                    .clicked() {
                                                    self.ai_settings
                                                        .selected_provider = id;
                                                    self.ai_config_msg.clear();
                                                }
                                            }
                                        });
                                        ui.separator();
                                        let fetching =
                                            self.ai_models_rx.is_some();
                                        if let Some(provider) =
                                            self.ai_settings.provider_mut() {
                                            ui.label(format!("{} · Base URL",
                                                provider.name));
                                            ui.add(egui::TextEdit::singleline(
                                                    &mut provider.base_url)
                                                .hint_text("https://api.example.com/v1")
                                                .desired_width(panel_w - 68.0));
                                            ui.label("API Key（可空）");
                                            ui.add(egui::TextEdit::singleline(
                                                    &mut provider.api_key)
                                                .password(true)
                                                .hint_text("只存本地，不回显明文")
                                                .desired_width(panel_w - 68.0));
                                        }
                                        ui.horizontal(|ui| {
                                            if ui.add_enabled(!fetching,
                                                    egui::Button::new(
                                                        if fetching {
                                                            "拉取中..."
                                                        } else {
                                                            "拉取模型列表"
                                                        })).clicked() {
                                                if let Some(provider) =
                                                    self.ai_settings.provider()
                                                        .cloned() {
                                                    match provider
                                                        .validate_base() {
                                                        Ok(()) => {
                                                            let (tx, rx) =
                                                                std::sync::mpsc
                                                                    ::channel();
                                                            self.ai_models_rx =
                                                                Some(rx);
                                                            self.ai_config_msg =
                                                                format!("正在从 {} 拉取 /models...",
                                                                    provider.name);
                                                            std::thread::spawn(
                                                                move || {
                                                                let _ = tx.send(
                                                                    fetch_ai_models(
                                                                        provider));
                                                            });
                                                        }
                                                        Err(e) => {
                                                            self.ai_config_msg = e;
                                                        }
                                                    }
                                                }
                                            }
                                            let testing =
                                                self.ai_test_rx.is_some();
                                            if ui.add_enabled(!testing,
                                                    egui::Button::new(
                                                        if testing {
                                                            "测试中..."
                                                        } else {
                                                            "测试连接"
                                                        })).clicked() {
                                                if let Some(provider) =
                                                    self.ai_settings.provider()
                                                        .cloned() {
                                                    match provider
                                                        .validate_base() {
                                                        Ok(()) => {
                                                            let (tx, rx) =
                                                                std::sync::mpsc
                                                                    ::channel();
                                                            self.ai_test_rx =
                                                                Some(rx);
                                                            self.ai_test_msg =
                                                                format!("正在测试 {} 连接...",
                                                                    provider.name);
                                                            std::thread::spawn(
                                                                move || {
                                                                let _ = tx.send(
                                                                    test_ai_connection(
                                                                        provider));
                                                            });
                                                        }
                                                        Err(e) => {
                                                            self.ai_test_msg = e;
                                                        }
                                                    }
                                                }
                                            }
                                            if ui.button("保存配置").clicked() {
                                                self.save_all_settings();
                                                self.ai_config_msg =
                                                    match self.ai_settings
                                                        .validate() {
                                                        Ok(()) =>
                                                            "配置已保存到本地。".into(),
                                                        Err(e) => format!(
                                                            "配置已保存到本地（还不能对话：{e}）"),
                                                    };
                                            }
                                        });
                                        ui.label(egui::RichText::new(
                                            "拉取失败会显示真实错误，也可手填模型名。\
                                             Key 只保存在本机 settings.json，界面遮罩显示。")
                                            .size(11.0)
                                            .color(ui.visuals().weak_text_color()));
                                        if !self.ai_test_msg.is_empty() {
                                            let ok = self.ai_test_msg
                                                .starts_with("连通成功");
                                            ui.label(egui::RichText::new(
                                                &self.ai_test_msg).size(11.0)
                                                .color(if ok {
                                                    egui::Color32::from_rgb(
                                                        52, 199, 123)
                                                } else {
                                                    egui::Color32::from_rgb(
                                                        255, 99, 99)
                                                }));
                                        }
                                        ui.horizontal(|ui| {
                                            ui.add(egui::TextEdit::singleline(
                                                    &mut self.ai_model_input)
                                                .hint_text("手填模型名")
                                                .desired_width(panel_w - 150.0));
                                            if ui.button("添加模型").clicked() {
                                                let model = self.ai_model_input
                                                    .trim().to_string();
                                                if model.is_empty() {
                                                    self.ai_config_msg =
                                                        "先填模型名再添加。".into();
                                                } else if let Some(provider) =
                                                    self.ai_settings
                                                        .provider_mut() {
                                                    if !provider.models
                                                        .contains(&model) {
                                                        provider.models
                                                            .push(model.clone());
                                                        provider.models.sort();
                                                    }
                                                    if !provider.enabled_models
                                                        .contains(&model) {
                                                        provider.enabled_models
                                                            .push(model.clone());
                                                    }
                                                    if provider.default_model
                                                        .is_empty() {
                                                        provider.default_model =
                                                            model;
                                                    }
                                                    self.ai_model_input.clear();
                                                    self.ai_config_msg =
                                                        "已添加并启用该模型，记得保存配置。".into();
                                                }
                                            }
                                        });
                                        // 模型列表：勾选启用 + 单选默认
                                        let models = self.ai_settings
                                            .provider().map(|p| p.models.clone())
                                            .unwrap_or_default();
                                        if models.is_empty() {
                                            ui.label(egui::RichText::new(
                                                "暂无模型：点「拉取模型列表」，或手填添加。")
                                                .size(11.0)
                                                .color(ui.visuals()
                                                    .weak_text_color()));
                                        } else {
                                            ui.label("启用模型 / 默认模型");
                                            // 学 QwenPaw 筛选：搜索 + 只看免费/已启用，
                                            // 列表再长也只占限高滚动区
                                            ui.horizontal(|ui| {
                                                ui.add(egui::TextEdit::singleline(
                                                        &mut self.ai_model_search)
                                                    .hint_text("搜索模型，如 free、nemotron")
                                                    .desired_width(panel_w - 150.0));
                                                if !self.ai_model_search.is_empty()
                                                    && ui.button("清空").clicked() {
                                                    self.ai_model_search.clear();
                                                }
                                            });
                                            ui.horizontal(|ui| {
                                                ui.checkbox(
                                                    &mut self.ai_model_free_only,
                                                    "只看免费");
                                                ui.checkbox(
                                                    &mut self.ai_model_enabled_only,
                                                    "只看已启用");
                                                ui.checkbox(
                                                    &mut self.ai_model_non_reasoning_only,
                                                    "只看非推理");
                                            });
                                            ui.label(egui::RichText::new(
                                                "助教推荐非推理模型：回复快、不易空正文；带「推理」标记的模型思考耗额度。")
                                                .size(11.0)
                                                .color(ui.visuals()
                                                    .weak_text_color()));
                                            let provider_snapshot =
                                                self.ai_settings.provider()
                                                .cloned();
                                            let enabled_now = self.ai_settings
                                                .provider()
                                                .map(|p| p.enabled_models.clone())
                                                .unwrap_or_default();
                                            let shown_models: Vec<String> =
                                                models.iter()
                                                .filter(|m| model_matches_filter(
                                                    m, &self.ai_model_search,
                                                    self.ai_model_free_only,
                                                    self.ai_model_enabled_only,
                                                    self.ai_model_non_reasoning_only,
                                                    &enabled_now))
                                                .cloned().collect();
                                            ui.label(egui::RichText::new(format!(
                                                "显示 {} / {} 个模型（已启用 {}）",
                                                shown_models.len(), models.len(),
                                                enabled_now.len()))
                                                .size(11.0)
                                                .color(ui.visuals()
                                                    .weak_text_color()));
                                            if shown_models.is_empty() {
                                                ui.label(egui::RichText::new(
                                                    "没有符合筛选的模型，换个关键词或取消筛选。")
                                                    .size(11.0)
                                                    .color(ui.visuals()
                                                        .weak_text_color()));
                                            }
                                            egui::ScrollArea::vertical()
                                                .id_salt("ai_models")
                                                .max_height(168.0)
                                                .auto_shrink([false, true])
                                                .show(ui, |ui| {
                                                for model in shown_models {
                                                    ui.horizontal(|ui| {
                                                        let (mut on,
                                                             is_default) =
                                                            self.ai_settings
                                                            .provider()
                                                            .map(|p| (
                                                                p.enabled_models
                                                                    .contains(&model),
                                                                p.default_model
                                                                    == model))
                                                            .unwrap_or((false,
                                                                        false));
                                                        if ui.checkbox(&mut on, "")
                                                            .changed() {
                                                            if let Some(provider)
                                                                = self.ai_settings
                                                                    .provider_mut() {
                                                                if on {
                                                                    if !provider
                                                                        .enabled_models
                                                                        .contains(&model) {
                                                                        provider
                                                                            .enabled_models
                                                                            .push(model.clone());
                                                                    }
                                                                } else {
                                                                    provider
                                                                        .enabled_models
                                                                        .retain(|m| m != &model);
                                                                    if provider
                                                                        .default_model
                                                                        == model {
                                                                        provider
                                                                            .default_model
                                                                            .clear();
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        if ui.radio(is_default,
                                                                &model)
                                                            .clicked() {
                                                            if let Some(provider)
                                                                = self.ai_settings
                                                                    .provider_mut() {
                                                                if !provider
                                                                    .enabled_models
                                                                    .contains(&model) {
                                                                    provider
                                                                        .enabled_models
                                                                        .push(model.clone());
                                                                }
                                                                provider
                                                                    .default_model =
                                                                    model.clone();
                                                            }
                                                        }
                                                        if model_is_free(&model) {
                                                            ui.label(
                                                                egui::RichText::new("免费")
                                                                .size(11.0)
                                                                .color(egui::Color32::from_rgb(10, 132, 255)));
                                                        }
                                                        if model_is_reasoning(&model) {
                                                            ui.label(
                                                                egui::RichText::new("推理")
                                                                .size(11.0)
                                                                .color(egui::Color32::from_rgb(255, 149, 0)));
                                                        }
                                                        if is_default {
                                                            ui.label(
                                                                egui::RichText::new("默认")
                                                                .size(11.0)
                                                                .color(egui::Color32::from_rgb(52, 199, 89)));
                                                        }
                                                        // 行尾小闪电：单独测这个模型连通
                                                        if let Some(provider) =
                                                            &provider_snapshot {
                                                            let key =
                                                                ai_model_test_key(
                                                                    provider, &model);
                                                            let testing_this =
                                                                self.ai_model_testing
                                                                    .as_deref()
                                                                    == Some(&key);
                                                            let busy =
                                                                self.ai_model_testing
                                                                    .is_some();
                                                            let tip = if testing_this {
                                                                "正在测试这个模型..."
                                                            } else if busy {
                                                                "等当前模型测完再测"
                                                            } else {
                                                                "单独测试这个模型连通"
                                                            };
                                                            if lightning_button(
                                                                    ui, !busy,
                                                                    testing_this, tip)
                                                                .clicked() && !busy {
                                                                match provider
                                                                    .validate_base() {
                                                                    Ok(()) => {
                                                                        let (tx, rx) =
                                                                            std::sync::mpsc
                                                                                ::channel();
                                                                        self.ai_model_test_rx =
                                                                            Some(rx);
                                                                        self.ai_model_testing =
                                                                            Some(key.clone());
                                                                        self.ai_model_test_results
                                                                            .remove(&key);
                                                                        let provider =
                                                                            provider.clone();
                                                                        let model =
                                                                            model.clone();
                                                                        let key =
                                                                            key.clone();
                                                                        std::thread::spawn(
                                                                            move || {
                                                                            let result =
                                                                                test_ai_model(
                                                                                    provider,
                                                                                    &model);
                                                                            let _ = tx.send(
                                                                                (key, result));
                                                                        });
                                                                    }
                                                                    Err(e) => {
                                                                        self.ai_model_test_results
                                                                            .insert(key.clone(), Err(e));
                                                                    }
                                                                }
                                                            }
                                                            if testing_this {
                                                                ui.label(
                                                                    egui::RichText::new("测试中...")
                                                                    .size(11.0)
                                                                    .color(egui::Color32::from_rgb(255, 170, 0)));
                                                            } else if let Some(result) =
                                                                self.ai_model_test_results
                                                                    .get(&key).cloned() {
                                                                match result {
                                                                    Ok(ms) => {
                                                                        ui.label(
                                                                            egui::RichText::new(
                                                                                format_latency(ms))
                                                                            .size(11.0)
                                                                            .color(egui::Color32::from_rgb(52, 199, 89)))
                                                                            .on_hover_text(
                                                                                "连通成功，点击闪电可重测");
                                                                    }
                                                                    Err(err) => {
                                                                        ui.label(
                                                                            egui::RichText::new("失败")
                                                                            .size(11.0)
                                                                            .color(egui::Color32::from_rgb(255, 99, 99)))
                                                                            .on_hover_text(err);
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    });
                                                }
                                            });
                                        }
                                        ui.separator();
                                        ui.strong("助教人格（SOUL）");
                                        ui.label(egui::RichText::new(
                                            "默认人格来自仓库 SOUL.md，可直接改；单击「保存 SOUL」存到本地，也可打开/导出 SOUL 文件。")
                                            .size(11.0)
                                            .color(ui.visuals().weak_text_color()));
                                        ui.add(egui::TextEdit::multiline(
                                                &mut self.ai_settings.soul)
                                            .desired_rows(8)
                                            .desired_width(panel_w - 68.0));
                                        ui.horizontal_wrapped(|ui| {
                                            // 单独保存键：单击即持久化，不依赖上方保存配置
                                            if ui.button("保存 SOUL").clicked() {
                                                if self.ai_settings.soul
                                                    .trim().is_empty() {
                                                    self.ai_settings.soul =
                                                        DEFAULT_SOUL.into();
                                                }
                                                self.save_all_settings();
                                                self.ai_config_msg =
                                                    "SOUL 已保存到本地。".into();
                                            }
                                            // 打开文件：单击弹出选择框导入 SOUL.md
                                            if ui.button("打开 SOUL 文件...").clicked() {
                                                if let Some(path) = rfd::FileDialog::new()
                                                    .add_filter("SOUL 人格文件", &["md", "txt"])
                                                    .set_file_name("SOUL.md")
                                                    .pick_file() {
                                                    match std::fs::read_to_string(&path) {
                                                        Ok(text) if !text.trim().is_empty() => {
                                                            self.ai_settings.soul = text;
                                                            self.save_all_settings();
                                                            self.ai_config_msg = format!(
                                                                "已打开并保存 SOUL 文件：{}",
                                                                path.display());
                                                        }
                                                        Ok(_) => {
                                                            self.ai_config_msg =
                                                                "打开失败：SOUL 文件是空的，未修改当前人格。".into();
                                                        }
                                                        Err(e) => {
                                                            self.ai_config_msg = format!(
                                                                "打开 SOUL 文件失败：{e}");
                                                        }
                                                    }
                                                }
                                            }
                                            // 导出文件：单击弹出保存框写出 SOUL.md
                                            if ui.button("导出 SOUL 文件...").clicked() {
                                                if self.ai_settings.soul
                                                    .trim().is_empty() {
                                                    self.ai_settings.soul =
                                                        DEFAULT_SOUL.into();
                                                }
                                                if let Some(path) = rfd::FileDialog::new()
                                                    .add_filter("SOUL 人格文件", &["md", "txt"])
                                                    .set_file_name("SOUL.md")
                                                    .save_file() {
                                                    match std::fs::write(
                                                        &path, &self.ai_settings.soul) {
                                                        Ok(()) => {
                                                            self.save_all_settings();
                                                            self.ai_config_msg = format!(
                                                                "SOUL 已导出到文件：{}",
                                                                path.display());
                                                        }
                                                        Err(e) => {
                                                            self.ai_config_msg = format!(
                                                                "导出 SOUL 文件失败：{e}");
                                                        }
                                                    }
                                                }
                                            }
                                            if ui.button("重置为默认 SOUL")
                                                .clicked() {
                                                self.ai_settings.soul =
                                                    DEFAULT_SOUL.into();
                                                self.save_all_settings();
                                                self.ai_config_msg =
                                                    "已重置为默认 SOUL 并保存。".into();
                                            }
                                        });
                                        if !self.ai_config_msg.is_empty() {
                                            ui.label(egui::RichText::new(
                                                &self.ai_config_msg)
                                                .size(11.0)
                                                .color(egui::Color32::from_rgb(
                                                    255, 149, 0)));
                                        }
                                    });
    }
    /// 发送一轮 AI 对话：后台线程请求用户配置的接口，结果经 channel 回 UI。
    fn send_ai_message(&mut self, prompt: String) {
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() { return; }
        if !self.ai_settings.assistant_on {
            // 启动开关关闭时悬浮助手不显示，正常到不了这里
            return;
        }
        // 常见问题先本地匹配：先按提问、再按终端输出匹配 FAQ 库，
        // 命中直接答、0 token，未配置模型也能答；未命中再走 AI
        if let Some(faq) = match_faq(&prompt)
            .or_else(|| match_faq_terminal(&prompt, &self.output)) {
            self.ai_messages.push((true, prompt));
            self.ai_messages.push((false,
                format!("【常见问题 · {}】\n{}", faq.title, faq.answer)));
            self.ai_last_usage = format!(
                "本次用量：常见问题本地匹配「{}」，0 token（未发请求）",
                faq.title);
            return;
        }
        if self.ai_rx.is_some() { return; }
        if let Err(e) = self.ai_settings.validate() {
            self.ai_config_msg = format!("AI 配置不完整：{e}");
            self.show_extension_manager = true;
            self.ext_tab = "ai_config".into();
            return;
        }
        let (provider, model) = match self.ai_settings.active() {
            Ok(active) => active,
            Err(e) => {
                self.show_extension_manager = true;
                self.ext_tab = "ai_config".into();
                self.ai_config_msg = format!("AI 配置不完整：{e}");
                return;
            }
        };
        // 悬浮助手只识别终端输出：上下文只带最近终端输出，
        // 不带积木代码/选中链；生成代码只在模块面板代码反向页
        let reasoning = model_is_reasoning(&model);
        let level = classify_ai_context(&prompt, !self.canvas.is_empty());
        let context = self.ai_terminal_context(reasoning);
        // 缓存：相同问题 + 同模型 + 同上下文直接复用，0 token 不发请求
        let cache_key = ai_cache_key(&model, &prompt, &context);
        if let Some(cached) = self.ai_answer_cache.get(&cache_key).cloned() {
            self.ai_messages.push((true, prompt));
            self.ai_messages.push((false, cached));
            self.ai_last_usage =
                "本次用量：缓存命中，0 token（未发请求）".into();
            return;
        }
        self.ai_messages.push((true, prompt));
        // 历史：最近几轮原文，更早的本地摘要压缩成一段（不额外耗请求）
        let (hist_n, hist_max) = if reasoning { (4, 400) } else { (6, 800) };
        let total = self.ai_messages.len();
        let split = total.saturating_sub(hist_n);
        let summary = if split > 1 {
            // 跳过首条助手招呼语，只摘要真实对话
            summarize_ai_history(&self.ai_messages[1..split])
        } else { String::new() };
        let history: Vec<(String, String)> = self.ai_messages[split..]
            .iter()
            .map(|(is_user, text)| (
                if *is_user { "user".into() } else { "assistant".into() },
                truncate_chars(text, hist_max)))
            .collect();
        let soul_raw = if self.ai_settings.soul.trim().is_empty() {
            DEFAULT_SOUL.to_string()
        } else { self.ai_settings.soul.clone() };
        // 简单问题 SOUL 也压严：人格够用即可，不必整段陪跑
        let soul = compact_soul(&soul_raw,
            reasoning || level == AiContextLevel::None);
        let mut system = soul;
        system.push_str(&format!(
            "\n\n只根据下面终端输出得出结果或对应常见问题，不要生成代码：\n{context}"));
        if !summary.is_empty() {
            system.push_str(&format!("\n\n更早对话摘要：{summary}"));
        }
        let mut messages = vec![("system".into(), system)];
        messages.extend(history);
        self.ai_pending_input_tokens = estimate_messages_tokens(&messages);
        self.ai_pending_cache_key = Some(cache_key);
        let max_tokens = ai_adaptive_max_tokens(&model, level);
        let (tx, rx) = std::sync::mpsc::channel();
        self.ai_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(ai_chat(provider, model, messages, max_tokens));
        });
    }
    /// AI 生成代码：输入框在模块面板「AI 助手配置」页签，描述需求
    /// -> AI 生成受限 Python -> 写入代码反向输入框。
    /// 默认关闭：未开启/未配置/空描述如实报错，不发请求。
    fn start_ai_blocks_generation(&mut self, prompt: String) {
        if self.ai_blocks_rx.is_some() { return; }
        if !self.ai_settings.assistant_on {
            self.ai_blocks_msg =
                "错误：AI 助手默认关闭，请先打开模块面板上方的启动开关。".into();
            return;
        }
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            self.ai_blocks_msg = "错误：先描述想要的程序，如「重复 5 次输出计数」".into();
            return;
        }
        let (provider, model) = match self.ai_settings.active() {
            Ok(active) => active,
            Err(e) => {
                self.ai_blocks_msg = format!(
                    "错误：AI 模型未配置（{e}）。请先在模块面板「AI 助手配置」页签选服务商、拉取/手填模型、勾选启用并选默认模型。");
                return;
            }
        };
        // 省 token：默认生成新链不带现有代码；明确说修改/接着现有程序才带
        let wants_existing = ["修改", "现有", "当前程序", "接着", "在上面",
            "原来的", "改一下"].iter().any(|k| prompt.contains(k));
        let context = if wants_existing {
            self.ai_context(model_is_reasoning(&model))
        } else {
            "（生成新的独立积木链，未带现有代码）".into()
        };
        // 缓存：同描述同模型同上下文复用上次生成的代码，0 token
        let cache_key = ai_cache_key(&model,
            &format!("生成代码：{prompt}"), &context);
        if let Some(cached) =
                self.ai_answer_cache.get(&cache_key).cloned() {
            self.ai_last_usage =
                "本次用量：缓存命中，0 token（未发请求）".into();
            self.apply_ai_blocks_answer(&cached,
                "（缓存复用，未发请求）");
            return;
        }
        let messages = ai_blocks_messages(&prompt, &context);
        self.ai_blocks_input_tokens = estimate_messages_tokens(&messages);
        self.ai_blocks_pending_cache_key = Some(cache_key);
        let max_tokens = ai_generation_max_tokens(&model, &prompt, 700, 1600);
        self.ai_blocks_msg = format!(
            "正在用 {} / {} 生成代码…",
            provider.name, model);
        let (tx, rx) = std::sync::mpsc::channel();
        self.ai_blocks_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(ai_chat(provider, model, messages, max_tokens));
        });
    }
    /// AI 生成代码结果落地：提取代码写入反向输入框并真解析校验；
    /// 解析失败报行号，代码框里可手改。缓存命中与真请求共用。
    fn apply_ai_blocks_answer(&mut self, answer: &str, usage_note: &str) {
        // 生成的代码自动写入可粘贴的代码反向输入框，可直接改再解析
        self.code_reverse_input = extract_python_code(answer);
        self.code_reverse_msg.clear();
        match parse_python_to_blocks(&self.code_reverse_input) {
            Ok((chain, vars, modules)) => {
                self.ai_blocks_msg = format!(
                    "AI 已生成代码并自动写入代码反向框，解析通过：{} 块积木（新变量 {} 个、新模块 {} 个）。检查或修改代码后点「解析并生成积木」。{usage_note}",
                    count_blocks_recursive(&chain),
                    vars.len(), modules.len());
            }
            Err(e) => {
                self.ai_blocks_msg = format!(
                    "错误：AI 生成代码已写入代码反向框，但解析失败，{e}。可直接改代码框后点「解析并生成积木」，或重新生成。{usage_note}");
            }
        }
        self.output.push(self.ai_blocks_msg.clone().into());
        // 生成后自动切到代码反向页签看写入的代码
        self.ext_tab = "code".into();
        self.show_extension_manager = true;
        self.ext_panel_just_opened = true;
    }
    /// 代码反向解析并生成积木：模块面板页签与右侧快速面板共用。
    /// 成功返回 true（调用方关闭所在面板看画布）；失败报行号留面板改。
    fn apply_code_reverse(&mut self) -> bool {
        match parse_python_to_blocks(&self.code_reverse_input.clone()) {
            Ok((mut chain, new_vars, new_modules)) => {
                self.snapshot();
                let slot = self.canvas.len();
                chain.x = 80.0 + (slot % 4) as f32 * 48.0;
                chain.y = 80.0 + (slot % 3) as f32 * 40.0;
                for v in &new_vars {
                    if !self.variables.contains(v) {
                        self.variables.push(v.clone());
                    }
                }
                for m in &new_modules {
                    if !self.modules.contains(m) {
                        self.modules.push(m.clone());
                    }
                }
                let has_hat = self.canvas.iter().any(|b| b.is_hat());
                self.canvas.push(chain);
                self.selected = Some(self.canvas.len() - 1);
                self.code_reverse_msg = format!(
                    "已生成积木链（新变量 {} 个、新模块 {} 个）{}",
                    new_vars.len(), new_modules.len(),
                    if has_hat {
                        "；画布已有程序开始帽子，试运行只跑帽子链，请把新链拼到帽子下方"
                    } else { "" });
                self.output.push(self.code_reverse_msg.clone().into());
                true
            }
            Err(e) => {
                self.code_reverse_msg = format!("错误：{e}");
                self.output.push(self.code_reverse_msg.clone().into());
                false
            }
        }
    }
    fn snapshot(&mut self) {
        self.undo_stack.push((self.canvas.clone(),
                              self.variables.clone(), self.modules.clone()));
        if self.undo_stack.len() > 100 { self.undo_stack.remove(0); }
        self.redo_stack.clear(); // 新操作后重做栈失效
    }
    fn undo(&mut self) {
        if let Some((canvas, vars, mods)) = self.undo_stack.pop() {
            self.redo_stack.push((self.canvas.clone(),
                                  self.variables.clone(), self.modules.clone()));
            self.canvas = canvas;
            self.variables = vars;
            self.modules = mods;
            self.selected = None;
            self.context_menu = None;
            self.context_menu_pre = None;
            self.inline_edit = None;
            self.snap_chain = None;
            self.drag_chain = None;
            self.detach_drag = None;
        }
    }
    fn redo(&mut self) {
        if let Some((canvas, vars, mods)) = self.redo_stack.pop() {
            self.undo_stack.push((self.canvas.clone(),
                                  self.variables.clone(), self.modules.clone()));
            self.canvas = canvas;
            self.variables = vars;
            self.modules = mods;
            self.selected = None;
            self.context_menu = None;
            self.context_menu_pre = None;
            self.inline_edit = None;
            self.snap_chain = None;
            self.drag_chain = None;
            self.detach_drag = None;
        }
    }
    /// 点击生成的落点：当前画布可见区左上附近级联，避免平移/缩放后
    /// 新积木生成到屏幕外、或链数多时 y 无限下移找不回来
    fn spawn_pos(&self) -> (f32, f32) {
        let cascade = (self.canvas.len() % 8) as f32 * 28.0;
        match self.canvas_rect {
            Some(rect) => {
                let pos = (egui::vec2(70.0 + cascade, 70.0 + cascade)
                           - self.pan) / self.zoom;
                let _ = rect;
                (pos.x, pos.y)
            }
            None => (60.0 + cascade, 60.0 + cascade),
        }
    }
    /// 整理积木：散落的链自动排成列，列满换下一列
    fn clean_up(&mut self) {
        self.snapshot();
        // 按当前可见区排布（平移/缩放/窗口大小都算），不写死坐标
        let (ox, oy) = self.spawn_pos();
        let view_h = self.canvas_rect
            .map(|r| r.height() / self.zoom).unwrap_or(820.0);
        let (mut x, mut y, mut col_w) = (ox, oy, 0.0f32);
        for b in &mut self.canvas {
            let (w, h) = (b.chain_width(), b.chain_height());
            if y > oy && y + h > oy + view_h - 90.0 {
                x += col_w + 48.0;
                y = oy;
                col_w = 0.0;
            }
            b.x = x;
            b.y = y;
            y += h + 30.0;
            col_w = col_w.max(w);
        }
        self.selected = None;
        self.output.push("已整理积木".into().into());
    }
    /// 重建分类列表：基础大类 + 已启用扩展以新分类注入一体化列表
    fn rebuild_cats(&mut self) {
        self.cats = categories_lang(self.lang_en);
        for ext in &self.extensions {
            // 未开通开发板不可注入（即使 settings/存档里残留 id）
            if ext.available && self.enabled_extensions.contains(&ext.id) {
                self.cats.push(ext.to_category());
            }
        }
        if self.selected_cat.map(|i| i >= self.cats.len()).unwrap_or(false) {
            self.selected_cat = None;
        }
        if self.flyout_cat.map(|i| i >= self.cats.len()).unwrap_or(false) {
            self.flyout_cat = None;
        }
    }
    fn save_all_settings(&self) {
        save_settings(self.auto_update, &self.enabled_extensions,
                      &self.favorite_extensions, &self.recent_extensions,
                      &self.ai_settings, &self.custom_extensions,
                      self.lang_en);
    }
    fn set_extension_enabled(&mut self, id: &str, on: bool) {
        // 未开通开发板：拒绝启用（将来 available=true 后自动放行）
        if on && self.extensions.iter()
            .any(|e| e.id == id && !e.available) {
            self.output.push(format!(
                "扩展「{}」未开通，敬请期待，暂不可启用",
                extension_name(id)).into());
            return;
        }
        if on { push_recent(&mut self.recent_extensions, id); }
        if on {
            if !self.enabled_extensions.iter().any(|e| e == id) {
                self.enabled_extensions.push(id.to_string());
            }
        } else {
            self.enabled_extensions.retain(|e| e != id);
        }
        self.save_all_settings();
        self.rebuild_cats();
        self.write_autosave();
        self.output.push(if on {
            format!("已启用扩展「{}」，功能列表新增对应分类",
                    extension_name(id))
        } else {
            format!("已停用扩展「{}」（画布残留积木试运行会报错说明）",
                    extension_name(id))
        }.into());
    }
    fn project(&self) -> Project {
        Project { version: VERSION.into(), canvas: self.canvas.clone(),
                  variables: self.variables.clone(), modules: self.modules.clone(),
                  extensions: self.enabled_extensions.clone() }
    }
    fn apply_project(&mut self, pr: Project) {
        self.canvas = pr.canvas;
        self.variables = if pr.variables.is_empty() { vec!["A".into()] } else { pr.variables };
        self.modules = pr.modules;
        for id in pr.extensions {
            if !self.enabled_extensions.contains(&id) {
                self.enabled_extensions.push(id);
            }
        }
        self.save_all_settings();
        self.rebuild_cats();
        self.selected = None;
        self.context_menu = None;
        self.context_menu_pre = None;
        self.inline_edit = None;
        self.workspace_menu = None;
        self.confirm_delete_all = false;
        self.snap_chain = None;
        self.drag_chain = None;
        self.detach_drag = None;
        self.flyout_drag = None;
        self.rename_input.clear();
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
            Ok(text) => match write_atomic(&path, &text) {
                Ok(()) => {
                    self.output.push(format!("已保存：{}", path.display()).into());
                    self.project_path = Some(path);
                    self.last_hash = self.state_hash();
                    self.dirty = false;
                }
                Err(e) => self.output.push(format!("错误：保存失败 {e}").into()),
            },
            Err(e) => self.output.push(format!("错误：序列化失败 {e}").into()),
        }
    }
    fn write_autosave(&mut self) {
        let path = autosave_path();
        if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
        if let Ok(text) = serde_json::to_string(&self.project()) {
            let _ = write_atomic(&path, &text);
        }
    }
    /// 断开串口并把状态写到菜单/监视窗口：此前 serial_conn 只在手动
    /// 点「断开」时清除，设备拔掉后读错误被忽略、界面仍显示已连接。
    fn serial_disconnect(&mut self, reason: String) {
        if self.serial_conn.is_none() && self.serial_msg == reason {
            return;
        }
        self.serial_conn = None;
        self.serial_missing_checks = 0;
        self.serial_msg = reason.clone();
        if !self.serial_partial.is_empty() {
            let partial = std::mem::take(&mut self.serial_partial);
            self.serial_log.push(partial);
        }
        self.serial_rx_pending.clear();
        self.serial_skip_lf = false;
        self.serial_log.push(format!("[{reason}]"));
        if self.serial_log.len() > 500 {
            let excess = self.serial_log.len() - 500;
            self.serial_log.drain(..excess);
        }
    }
    /// 连接期间周期枚举端口查设备是否被拔掉：已连接端口从枚举中
    /// 消失即断开（Windows COM 口/Linux tty 设备拔掉都会消失）。
    /// 连续两次（约 1 秒）找不到才断，防驱动瞬时枚举抖动误报。
    fn poll_serial_connection(&mut self, now: f64) {
        if self.serial_conn.is_none()
            || self.serial_connected_port.is_empty()
            || now - self.serial_last_check < 0.5 {
            return;
        }
        self.serial_last_check = now;
        if let Ok(ports) = serialport::available_ports() {
            self.serial_ports =
                ports.iter().map(|p| p.port_name.clone()).collect();
            if serial_port_present(&self.serial_ports,
                                   &self.serial_connected_port) {
                self.serial_missing_checks = 0;
            } else {
                self.serial_missing_checks += 1;
                if self.serial_missing_checks >= 2 {
                    let port = self.serial_connected_port.clone();
                    self.serial_disconnect(format!("设备已断开：{port}"));
                }
            }
        }
    }
    fn refresh_serial_ports(&mut self) {
        match serialport::available_ports() {
            Ok(ports) => {
                self.serial_ports = ports.iter().map(|p| p.port_name.clone()).collect();
                // 手动刷新时已连接端口已消失：立即显示断开，
                // 不被下面的「检测到 N 个串口」覆盖
                if self.serial_conn.is_some()
                    && !serial_port_present(&self.serial_ports,
                                            &self.serial_connected_port) {
                    let port = self.serial_connected_port.clone();
                    self.serial_disconnect(format!("设备已断开：{port}"));
                    return;
                }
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
                "# 目标：MicroPython（语法子集；input/列表方法需板端支持）\nimport time\nimport math\nimport urandom\ndef _randint(a, b):\n    return a + urandom.getrandbits(16) % (b - a + 1)\n# from robot import car, servo  # 按板端驱动启用\n\n"),
        };
        if self.canvas.iter().any(block_has_hw) {
            code += "# 硬件通用接口 hw.*：占位接口，需由导入的开发板驱动提供映射后才能上真机\n\n";
        }
        // 停用扩展的残留积木：代码照常生成但加警告注释
        let disabled_ext: Vec<String> = ext_kinds_in_canvas(&self.canvas)
            .iter().filter_map(|k| ext_block_def(k))
            .filter(|d| !self.enabled_extensions.contains(&d.extension_id))
            .map(|d| extension_name(&d.extension_id)).collect();
        if !disabled_ext.is_empty() {
            let mut names = disabled_ext.clone();
            names.sort(); names.dedup();
            code += &format!("# 警告：扩展「{}」已停用，画布上仍有其积木\n\n",
                             names.join("、"));
        }
        // 模块定义先生成，保证调用在定义之后；定义后面挂的语句链
        // 不随定义提升，按原顺序在主流程生成（与试运行一致）
        for b in &self.canvas {
            if matches!(b.kind.as_str(), "module_def" | "class_def") {
                let mut def = b.clone();
                def.next = None;
                code += &def.code(0);
                code += "\n";
            }
        }
        let has_hat = self.canvas.iter().any(|b| b.is_hat());
        for b in &self.canvas {
            if b.shape() != Shape::Expr && (!has_hat || b.is_hat()) {
                if matches!(b.kind.as_str(), "module_def" | "class_def") {
                    if let Some(next) = &b.next { code += &next.code(0); }
                } else {
                    code += &b.code(0);
                }
            }
        }
        if self.target_lang == TargetLang::MicroPython {
            code = code.replace("random.randint(", "_randint(");
        }
        code
    }
    fn trial_run(&mut self) {
        if self.trial_rx.is_some() { return; } // 已在试运行（含等输入）
        if self.canvas.is_empty() {
            self.output.push("提示：画布上还没有积木，先拖一块进来再试运行".into().into());
            return;
        }
        let blocks = self.canvas.clone();
        // 扩展残留检查：停用扩展的积木在画布上，报错说明不装样子跑
        let ext_kinds = ext_kinds_in_canvas(&blocks);
        let disabled: Vec<String> = ext_kinds.iter()
            .filter_map(|k| ext_block_def(k))
            .filter(|d| !self.enabled_extensions.contains(&d.extension_id))
            .map(|d| format!("「{}」的{}", extension_name(&d.extension_id),
                             d.label))
            .collect();
        if !disabled.is_empty() {
            self.output.push(format!(
                "错误：扩展已停用，画布上残留积木 {}，请在扩展管理里启用或删除积木",
                disabled.join("、")).into());
            return;
        }
        let mut initial: Vec<String> = Vec::new();
        if blocks.iter().any(block_has_hw) {
            initial.push(
                "提示：硬件积木试运行为模拟状态（引脚/串口/I2C 等非真机动作，读数为模拟值）".into());
        }
        if !ext_kinds.is_empty() {
            let sims: Vec<String> = ext_kinds.iter()
                .filter_map(|k| ext_block_def(k))
                .filter_map(|d| d.sim.map(|v| format!("{}={}",
                    d.label, if d.bool_expr {
                        if v != 0.0 { "True".into() } else { "False".into() }
                    } else { fmt_num(Some(v)) })))
                .collect();
            initial.push(if sims.is_empty() {
                "提示：扩展积木试运行为模拟执行（非真机动作）".into()
            } else {
                format!("提示：扩展积木试运行使用模拟值（非真机数据）：{}",
                        sims.join("、"))
            });
        }
        let has_hat = blocks.iter().any(|b| b.is_hat());
        if !has_hat {
            initial.push(
                "提示：没有「程序开始」帽子块，本次执行所有积木链".into());
        }
        // 后台线程真执行：input 积木暂停等弹窗填写，界面不卡死
        self.trial_output_base = self.output.clone();
        self.output.extend(initial.iter().cloned().map(OutputLine::from));
        let (tx, rx) = std::sync::mpsc::channel::<TrialEvent>();
        let (reply_tx, reply_rx) =
            std::sync::mpsc::channel::<Option<String>>();
        self.trial_rx = Some(rx);
        self.trial_reply_tx = Some(reply_tx);
        std::thread::spawn(move || {
            TRIAL_IO.with(|io| *io.borrow_mut() = Some((tx.clone(), reply_rx)));
            RUN_STEPS.store(0, std::sync::atomic::Ordering::Relaxed);
            let mut out = initial;
            let result = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| {
                    let mut vars = HashMap::new();
                    let mut modules = HashMap::new();
                    for b in &blocks { collect_modules(b, &mut modules); }
                    for b in &blocks {
                        // 有帽子只从帽子链执行；无帽子执行所有链
                        if b.shape() != Shape::Expr
                            && (!has_hat || b.is_hat()) {
                            b.run(&mut vars, &mut out, &modules, 0, 0, 0);
                        }
                    }
                }));
            if result.is_err() {
                out.push("错误：试运行内部异常，已停止".into());
            }
            let _ = tx.send(TrialEvent::Done(out));
        });
    }
    /// 试运行事件轮询：input 请求弹窗、完成拼回输出
    fn poll_trial(&mut self, ctx: &egui::Context) {
        if self.trial_rx.is_none() { return; }
        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.trial_rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => events.push(ev),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true; break;
                    }
                }
            }
        }
        for ev in events {
            match ev {
                TrialEvent::Input { prompt, output } => {
                    self.output = self.trial_output_base.clone();
                    self.output.extend(output.into_iter().map(OutputLine::from));
                    self.trial_prompt = Some(prompt);
                    self.trial_input_text.clear();
                    self.trial_input_focus = true;
                }
                TrialEvent::Done(output) => {
                    self.output = self.trial_output_base.clone();
                    self.output.extend(output.into_iter().map(OutputLine::from));
                    self.trial_rx = None;
                    self.trial_reply_tx = None;
                    self.trial_prompt = None;
                }
            }
        }
        if disconnected && self.trial_rx.is_some() {
            self.trial_rx = None;
            self.trial_reply_tx = None;
            self.trial_prompt = None;
            self.output.push("错误：试运行已中断".into().into());
        }
        if self.trial_rx.is_some() {
            ctx.request_repaint_after(
                std::time::Duration::from_millis(100));
        }
    }
    fn trial_input_reply(&mut self, text: Option<String>) {
        if let Some(tx) = &self.trial_reply_tx {
            let _ = tx.send(text);
        }
        self.trial_prompt = None;
        self.trial_input_text.clear();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let en = self.lang_en;
        set_ui_en(en);
        if !self.theme_manual {
            if let Some(theme) = ctx.system_theme() {
                self.dark = theme == egui::Theme::Dark;
            }
        }
        ctx.set_visuals(if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
        let now = ctx.input(|i| i.time);
        self.poll_trial(ctx);
        self.flyout_spring.step(dt);
        self.snap_scale.step(dt);
        self.snap_hint_spring.step(dt);
        self.trash_spring.step(dt);
        if self.snap_flash > 0.0 { self.snap_flash = (self.snap_flash - dt * 6.0).max(0.0); }
        if self.snap_flash <= 0.0 { self.snap_flash_rect = None; }
        let animating = self.flyout_spring.active() || self.snap_scale.active()
            || self.snap_hint_spring.active()
            || self.trash_spring.active() || self.snap_flash > 0.0
            || self.cat_springs.iter().any(|sp| sp.active())
            || self.press_springs.values().any(|sp| sp.active());
        if animating { ctx.request_repaint(); }
        // Esc 分层关闭（统一入口）：内联编辑 > 属性框 > 工作区菜单 >
        // AI 助手 > 模块面板 > 串口监视 > 分类面板。
        // 各面板原有 Esc 判定见状态已关会自动跳过，不会同帧连关两层。
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.trial_prompt.is_some() {
                self.trial_input_reply(None); // 取消输入，试运行报错停止
            } else if self.inline_edit.is_some() {
                self.inline_edit = None; // 取消填值，不写回
            } else if self.context_menu.is_some() {
                self.context_menu = None;
                self.context_menu_pre = None;
            } else if self.workspace_menu.is_some() {
                self.workspace_menu = None;
                self.confirm_delete_all = false;
            } else if self.show_output_panel {
                self.show_output_panel = false;
                self.output_panel_rect = None;
            } else if self.show_reverse_panel {
                self.show_reverse_panel = false;
                self.reverse_panel_rect = None;
            } else if self.show_code_panel {
                self.show_code_panel = false;
                self.code_panel_rect = None;
            } else if self.show_ai_assistant {
                self.show_ai_assistant = false;
            } else if self.show_extension_manager {
                self.show_extension_manager = false;
                self.ext_panel_drag = None;
                self.ext_panel_resize = None;
                self.ext_panel_rect = None;
                self.ext_panel_blank.clear();
            } else if self.show_serial_monitor
                && (self.serial_conn.is_some() || !self.serial_log.is_empty() || !self.serial_connected_port.is_empty()) {
                self.show_serial_monitor = false;
                self.serial_monitor_drag = None;
                self.serial_monitor_resize = None;
                self.serial_monitor_rect = None;
                self.serial_monitor_blank.clear();
            } else if self.flyout_spring.target > 0.5 {
                self.selected_cat = None;
                self.flyout_spring.target = 0.0;
            }
        }
        if self.update_rx.is_some() {
            let mut events = Vec::new();
            let mut disconnected = false;
            if let Some(rx) = &self.update_rx {
                loop {
                    match rx.try_recv() {
                        Ok(ev) => events.push(ev),
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            disconnected = true; break;
                        }
                    }
                }
            }
            if events.is_empty() && !disconnected {
                ctx.request_repaint_after(
                    std::time::Duration::from_millis(200));
            }
            for ev in events {
                match ev {
                    UpdateEvent::Available { tag, url, size } => {
                        if self.update_manual {
                            self.update_status =
                                Some(UpdateStatus::Found(tag));
                        }
                        self.update_rx = None;
                        self.start_update_download(url, size);
                    }
                    UpdateEvent::Progress(pct) => {
                        if self.update_manual {
                            self.update_status =
                                Some(UpdateStatus::Downloading(pct));
                        }
                    }
                    UpdateEvent::ReadyToRestart(tmp) => {
                        self.update_rx = None;
                        if self.update_manual {
                            self.update_status =
                                Some(UpdateStatus::Restarting);
                        }
                        self.write_autosave();
                        if let Some(exe) = install_update(&tmp) {
                            if std::process::Command::new(&exe)
                                .spawn().is_ok() {
                                std::process::exit(0);
                            } else if self.update_manual {
                                self.update_status = Some(UpdateStatus::Failed(
                                    "更新失败：无法启动新版本，请手动重新打开",
                                    "Update failed: could not start the new version; reopen it manually"));
                            }
                        } else {
                            let _ = std::fs::remove_file(&tmp);
                            if self.update_manual {
                                self.update_status = Some(UpdateStatus::Failed(
                                    "更新失败：无法替换程序文件",
                                    "Update failed: could not replace the program file"));
                            }
                        }
                        self.update_manual = false;
                    }
                    UpdateEvent::UpToDate => {
                        self.update_rx = None;
                        if self.update_manual {
                            self.update_status = Some(UpdateStatus::UpToDate);
                        }
                        self.update_manual = false;
                    }
                    UpdateEvent::Failed(zh, en) => {
                        self.update_rx = None;
                        if self.update_manual {
                            self.update_status =
                                Some(UpdateStatus::Failed(zh, en));
                        }
                        self.update_manual = false;
                    }
                }
            }
            if disconnected && self.update_rx.is_some() {
                self.update_rx = None;
                if self.update_manual {
                    self.update_status = Some(UpdateStatus::Failed(
                        "检测失败：更新任务中断",
                        "Check failed: update task interrupted"));
                }
                self.update_manual = false;
            }
        }
        // AI 助手结果回 UI（后台线程请求，不卡界面）
        if let Some(rx) = &self.ai_rx {
            match rx.try_recv() {
                Ok(Ok(reply)) => {
                    self.ai_last_usage = format_ai_usage(
                        self.ai_pending_input_tokens, &reply);
                    if let Some(key) = self.ai_pending_cache_key.take() {
                        if self.ai_answer_cache.len() >= 50 {
                            self.ai_answer_cache.clear();
                        }
                        self.ai_answer_cache.insert(key, reply.text.clone());
                    }
                    self.ai_messages.push((false, reply.text));
                    self.ai_rx = None;
                }
                Ok(Err(err)) => {
                    self.ai_pending_cache_key = None;
                    self.ai_last_usage = format!(
                        "本次请求失败（发送估算约 {} token，未缓存）",
                        self.ai_pending_input_tokens);
                    self.ai_messages.push((false, format!("出错了：{err}")));
                    self.ai_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.ai_messages.push((false,
                        "出错了：AI 请求线程异常结束，请重试。".into()));
                    self.ai_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(
                        std::time::Duration::from_millis(200));
                }
            }
        }
        // 拉取模型列表结果回 UI
        if let Some(rx) = &self.ai_models_rx {
            match rx.try_recv() {
                Ok(Ok((provider_id, models))) => {
                    let count = models.len();
                    if let Some(provider) = self.ai_settings.providers
                        .iter_mut().find(|p| p.id == provider_id) {
                        // 合并：保留手填模型，启用/默认只保留仍存在的
                        for model in models {
                            if !provider.models.contains(&model) {
                                provider.models.push(model);
                            }
                        }
                        provider.models.sort();
                        provider.models.dedup();
                        let name = provider.name.clone();
                        self.ai_config_msg = format!(
                            "已从 {name} 拉取 {count} 个模型，勾选启用并选默认后保存。");
                    }
                    self.ai_models_rx = None;
                }
                Ok(Err(err)) => {
                    self.ai_config_msg = err;
                    self.ai_models_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.ai_config_msg =
                        "拉取模型失败：线程异常结束，可手填模型名。".into();
                    self.ai_models_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(
                        std::time::Duration::from_millis(200));
                }
            }
        }
        // 连通测试结果回 UI
        if let Some(rx) = &self.ai_test_rx {
            match rx.try_recv() {
                Ok(Ok(msg)) => { self.ai_test_msg = msg; self.ai_test_rx = None; }
                Ok(Err(err)) => { self.ai_test_msg = err; self.ai_test_rx = None; }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.ai_test_msg = "连通测试失败：线程异常结束。".into();
                    self.ai_test_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(
                        std::time::Duration::from_millis(200));
                }
            }
        }
        // 模型行尾小闪电单测结果回 UI
        if let Some(rx) = &self.ai_model_test_rx {
            match rx.try_recv() {
                Ok((key, result)) => {
                    self.ai_model_test_results.insert(key, result);
                    self.ai_model_testing = None;
                    self.ai_model_test_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if let Some(key) = self.ai_model_testing.take() {
                        self.ai_model_test_results.insert(key,
                            Err("测试线程异常结束，请重试".into()));
                    }
                    self.ai_model_test_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(
                        std::time::Duration::from_millis(200));
                }
            }
        }
        // AI 生成代码结果回 UI：提取受限 Python 写入反向输入框，真解析校验；
        // 解析失败报行号，预览代码保留可手改后重新确认
        if let Some(rx) = &self.ai_blocks_rx {
            match rx.try_recv() {
                Ok(Ok(reply)) => {
                    self.ai_last_usage = format_ai_usage(
                        self.ai_blocks_input_tokens, &reply);
                    if let Some(key) =
                            self.ai_blocks_pending_cache_key.take() {
                        if self.ai_answer_cache.len() >= 50 {
                            self.ai_answer_cache.clear();
                        }
                        self.ai_answer_cache
                            .insert(key, reply.text.clone());
                    }
                    let usage = format!("（{}）", self.ai_last_usage);
                    self.apply_ai_blocks_answer(&reply.text, &usage);
                    self.ai_blocks_rx = None;
                }
                Ok(Err(err)) => {
                    self.ai_blocks_pending_cache_key = None;
                    self.ai_blocks_msg = format!("错误：{err}");
                    self.ai_blocks_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.ai_blocks_msg =
                        "错误：AI 生成代码线程异常结束，请重试。".into();
                    self.ai_blocks_rx = None;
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
        // 警告后又编辑/保存：二次确认失效，下次重新警告
        if (self.pending_new || self.pending_open)
            && hash != self.pending_hash {
            self.pending_new = false;
            self.pending_open = false;
        }
        if self.dirty && now - self.last_autosave > 5.0 {
            self.last_autosave = now;
            self.write_autosave();
        }
        // 串口接收（非阻塞）+ 断开检测：非超时读错误立即断开，
        // 无数据时靠周期枚举端口发现设备被拔掉（此前读错误被
        // `_ => {}` 吞掉，拔掉设备界面仍显示已连接）
        let mut serial_read_error: Option<String> = None;
        if let Some(conn) = &mut self.serial_conn {
            let mut buf = [0u8; 1024];
            match conn.read(&mut buf) {
                Ok(n) if n > 0 => {
                    serial_append_chunk(&mut self.serial_log,
                        &mut self.serial_partial,
                        &mut self.serial_rx_pending,
                        &mut self.serial_skip_lf, &buf[..n]);
                }
                Ok(_) => {}
                Err(e) if serial_read_is_timeout(e.kind()) => {}
                Err(e) => serial_read_error = Some(e.to_string()),
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if let Some(e) = serial_read_error {
            let port = self.serial_connected_port.clone();
            self.serial_disconnect(format!("设备已断开：{port}（{e}）"));
        } else {
            self.poll_serial_connection(now);
        }
        // 快捷键避开文本输入：填值/终端/搜索里 Ctrl+Z、Delete 是编辑文本，
        // 不能误撤画布或删积木
        // 窗外松手事件丢失兜底：指针已抬起且无 released 事件时清拖拽状态，
        // 防积木跟随悬停、下一次松手凭空删除/生成
        if !ctx.input(|i| i.pointer.primary_down())
            && !ctx.input(|i| i.pointer.primary_released()) {
            self.flyout_drag = None;
            self.detach_drag = None;
            self.drag_chain = None;
        }
        let typing = ctx.memory(|m| m.focused().is_some())
            || self.inline_edit.is_some();
        if !typing && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
            if ctx.input(|i| i.modifiers.shift) { self.redo(); } else { self.undo(); }
        }
        if !typing && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y)) {
            self.redo();
        }
        if !typing && self.context_menu.is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Delete)
                             || i.key_pressed(egui::Key::Backspace)) {
            if let Some(i) = self.selected {
                if i < self.canvas.len() {
                    self.snapshot();
                    self.canvas.remove(i);
                    self.selected = None;
                    self.output.push("已删除选中积木（Delete）".into().into());
                }
            }
        }

        // 顶栏：文件 / 设置 / 串口（试运行/撤回已移到右侧终端区）
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("RobotBlocks");
                ui.label(format!("v{VERSION}"));
                if self.dirty {
                    ui.label(egui::RichText::new(if en { "● Unsaved" } else { "● 未保存" })
                        .color(egui::Color32::from_rgb(255, 159, 10)));
                }
                ui.separator();
                ui.menu_button(if en { "File" } else { "文件" }, |ui| {
                    if ui.button(if en { "New" } else { "新建" }).clicked() {
                        if self.dirty && !self.pending_new {
                            self.pending_new = true;
                            self.pending_hash = self.state_hash();
                            self.output.push("有未保存修改，再点一次新建将清空（自动保存仍保留）".into().into());
                        } else {
                            self.snapshot();
                            self.canvas.clear();
                            self.variables = vec!["A".into()];
                            self.modules.clear();
                            self.project_path = None;
                            self.pending_new = false;
                            self.write_autosave();
                            self.output.push("已新建空白项目".into().into());
                        }
                        ui.close_menu();
                    }
                    if ui.button(if en { "Open..." } else { "打开..." }).clicked() {
                        if self.dirty && !self.pending_open {
                            self.pending_open = true;
                            self.pending_hash = self.state_hash();
                            self.output.push("有未保存修改，再点一次打开将覆盖当前项目".into().into());
                        } else if let Some(path) = rfd::FileDialog::new()
                            .add_filter("RobotBlocks 项目", &["rblocks", "json"])
                            .pick_file() {
                            match std::fs::read_to_string(&path)
                                .map_err(|e| e.to_string())
                                .and_then(|t| serde_json::from_str::<Project>(&t)
                                    .map_err(|e| e.to_string())) {
                                Ok(pr) => {
                                    self.apply_project(pr);
                                    self.write_autosave();
                                    self.output.push(format!("已打开：{}", path.display()).into());
                                    self.project_path = Some(path);
                                    self.pending_open = false;
                                }
                                Err(e) => self.output.push(format!("错误：打开失败 {e}").into()),
                            }
                        }
                        ui.close_menu();
                    }
                    if ui.button(if en { "Save" } else { "保存" }).clicked() {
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
                    if ui.button(if en { "Save As..." } else { "另存为..." }).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("RobotBlocks 项目", &["rblocks"])
                            .set_file_name("project.rblocks")
                            .save_file() {
                            self.save_to(path);
                        }
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.label(if self.dirty { if en { "Unsaved changes" } else { "状态：有未保存修改" } } else if en { "Saved" } else { "状态：已保存" });
                });
                ui.menu_button(if en { "Settings" } else { "设置" }, |ui| {
                    let theme_label = if en {
                        if self.theme_manual {
                            if self.dark { "Dark (manual)" } else { "Light (manual)" }
                        } else if self.dark { "Dark (system)" }
                        else { "Light (system)" }
                    } else if self.theme_manual {
                        if self.dark { "深色（手动）" } else { "浅色（手动）" }
                    } else if self.dark { "深色（跟随系统）" }
                    else { "浅色（跟随系统）" };
                    if ui.button(theme_label).clicked() {
                        self.dark = !self.dark;
                        self.theme_manual = true;
                    }
                    if self.theme_manual && ui.button(if en { "Follow system" } else { "跟随系统" }).clicked() {
                        self.theme_manual = false;
                    }
                    ui.separator();
                    ui.label(if en { "Target language" } else { "目标语言" });
                    for lang in [TargetLang::Python, TargetLang::MicroPython] {
                        if ui.selectable_label(self.target_lang == lang, lang.name()).clicked() {
                            self.target_lang = lang;
                        }
                    }
                });
                ui.menu_button(if en { "Serial" } else { "串口" }, |ui| {
                    if ui.checkbox(&mut self.show_serial_monitor,
                        if en { "Serial monitor" } else { "串口监视窗口" }).changed()
                        && self.show_serial_monitor {
                        self.serial_monitor_just_opened = true;
                    }
                    ui.separator();
                    if ui.button(if en { "Refresh ports" } else { "刷新端口" }).clicked() {
                        self.refresh_serial_ports();
                    }
                    if self.serial_ports.is_empty() {
                        ui.label(if en { "No serial device" } else { "未检测到串口设备" });
                    }
                    for port in self.serial_ports.clone() {
                        // 连接期间不许改选端口/波特率，防状态显示与实际连接不一致
                        if ui.selectable_label(self.serial_selected == port, &port).clicked()
                            && self.serial_conn.is_none() {
                            self.serial_selected = port;
                        }
                    }
                    ui.separator();
                    // 波特率只占一行，悬停向侧边展开子菜单可选，
                    // 不再把串口菜单拉成长列表。安全三角+延迟收起：
                    // 斜向移往子菜单不中途消失，离开后 0.65 秒才收。
                    if now - self.serial_baud_last_seen > 0.25 {
                        self.serial_baud_hover_open = false;
                        self.serial_baud_close_at = 0.0;
                    }
                    self.serial_baud_last_seen = now;
                    let baud_row = ui.selectable_label(
                        self.serial_baud_hover_open,
                        format!("{} {}  >",
                            if en { "Baud rate" } else { "波特率" },
                            self.serial_baud));
                    let pointer = ui.ctx().input(|i| i.pointer.hover_pos());
                    if self.serial_conn.is_some() {
                        self.serial_baud_hover_open = false;
                        self.serial_baud_close_at = 0.0;
                    } else {
                        if baud_row.hovered() {
                            self.serial_baud_hover_open = true;
                            self.serial_baud_close_at = 0.0;
                            self.serial_baud_last_pointer = pointer;
                        }
                        if self.serial_baud_hover_open {
                            let screen = ui.ctx().screen_rect();
                            let sub_w = 118.0;
                            let flipped = baud_row.rect.right() + 4.0 + sub_w
                                > screen.right();
                            let sub_pos = if flipped {
                                egui::pos2(baud_row.rect.left() - 4.0 - sub_w,
                                           baud_row.rect.top())
                            } else {
                                egui::pos2(baud_row.rect.right() + 4.0,
                                           baud_row.rect.top())
                            };
                            let mut chosen_baud: Option<u32> = None;
                            let current_baud = self.serial_baud;
                            let area = egui::Area::new(
                                egui::Id::new("serial_baud_submenu"))
                                .order(egui::Order::Foreground)
                                .fixed_pos(sub_pos)
                                .show(ui.ctx(), |ui| {
                                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                                        ui.set_min_width(sub_w - 16.0);
                                        for baud in [9600u32, 57600, 115200,
                                                     230400, 460800, 921600] {
                                            if ui.selectable_label(
                                                current_baud == baud,
                                                baud.to_string()).clicked() {
                                                chosen_baud = Some(baud);
                                            }
                                        }
                                    });
                                });
                            self.serial_baud_submenu_rect =
                                Some(area.response.rect);
                            if let Some(baud) = chosen_baud {
                                self.serial_baud = baud;
                                self.serial_baud_hover_open = false;
                                self.serial_baud_close_at = 0.0;
                            } else {
                                // 安全区：行 / 子菜单 / 安全三角内不收起；
                                // 离开后延迟 0.65 秒收起（延迟给大一点）
                                let in_sub = pointer.map(|p|
                                    area.response.rect.expand(4.0).contains(p))
                                    .unwrap_or(false);
                                let in_tri = match (pointer,
                                    self.serial_baud_last_pointer) {
                                    (Some(p), Some(apex)) =>
                                        baud_safe_triangle_contains(p, apex,
                                            area.response.rect, flipped),
                                    _ => false,
                                };
                                if baud_row.hovered() || in_sub || in_tri {
                                    self.serial_baud_close_at = 0.0;
                                } else if self.serial_baud_close_at == 0.0 {
                                    self.serial_baud_close_at = now + 0.65;
                                } else if now >= self.serial_baud_close_at {
                                    self.serial_baud_hover_open = false;
                                    self.serial_baud_close_at = 0.0;
                                }
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                    ui.separator();
                    if self.serial_conn.is_some() {
                        ui.label(format!("{} {} @ {}", if en { "Connected" } else { "已连接" }, self.serial_connected_port, self.serial_baud));
                        if ui.button(if en { "Disconnect" } else { "断开" }).clicked() {
                            self.serial_disconnect("串口已断开".into());
                        }
                    } else if ui.button(if en { "Connect" } else { "连接" }).clicked() {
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
                                    self.serial_connected_port =
                                        self.serial_selected.clone();
                                    self.serial_missing_checks = 0;
                                    self.serial_last_check = now;
                                    self.serial_conn = Some(conn);
                                    self.show_serial_monitor = true;
                                    self.serial_monitor_just_opened = true;
                                }
                                Err(e) => self.serial_msg = format!("连接失败：{e}"),
                            }
                        }
                    }
                    if !self.serial_msg.is_empty() {
                        ui.label(&self.serial_msg);
                    }
                });
                ui.menu_button(if en { "About" } else { "关于" }, |ui| {
                    ui.set_min_width(270.0);
                    ui.heading("RobotBlocks");
                    ui.label(format!("{}: v{VERSION}", if en { "Version" } else { "当前版本" }));
                    ui.label(if en { "Graphical robot programming (pure Rust)" } else { "图形化机器人编程软件（全 Rust）" });
                    ui.label(if en { "License: Apache-2.0" } else { "许可证：Apache-2.0" });
                    ui.hyperlink_to(if en { "GitHub: xu020301/robot-blocks" } else { "GitHub 仓库：xu020301/robot-blocks" },
                        "https://github.com/xu020301/robot-blocks");
                    ui.separator();
                    if ui.checkbox(&mut self.auto_update,
                        if en { "Auto update" } else { "自动更新" }).changed() {
                        self.save_all_settings();
                        if self.auto_update {
                            self.start_update_check(false);
                        }
                    }
                    if ui.add_enabled(self.update_rx.is_none(),
                        egui::Button::new(if en { "Check for updates" }
                            else { "检测更新" })).clicked() {
                        self.start_update_check(true);
                    }
                    if let Some(status) = &self.update_status {
                        let text = match status {
                            UpdateStatus::Checking => if en {
                                "Checking for updates…".to_string()
                            } else { "正在检测更新…".to_string() },
                            UpdateStatus::UpToDate => if en {
                                format!("Already up to date (v{VERSION})")
                            } else { format!("已是最新版本（v{VERSION}）") },
                            UpdateStatus::Found(tag) => if en {
                                format!("New version {tag} found, downloading…")
                            } else { format!("发现新版本 {tag}，正在下载…") },
                            UpdateStatus::Downloading(pct) => if en {
                                format!("Downloading update… {pct}%")
                            } else { format!("正在下载更新… {pct}%") },
                            UpdateStatus::Restarting => if en {
                                "Download complete, restarting…".to_string()
                            } else { "下载完成，正在重启…".to_string() },
                            UpdateStatus::Failed(zh, en_text) =>
                                if en { en_text.to_string() }
                                else { zh.to_string() },
                        };
                        ui.label(egui::RichText::new(text).size(11.0)
                            .color(ui.visuals().weak_text_color()));
                    }
                });
                ui.separator();
                if globe_language_button(ui, en) {
                    self.toggle_language();
                }
                if let Some(i) = self.selected {
                    if i < self.canvas.len() {
                        ui.separator();
                        if ui.button(if en { "Duplicate" } else { "复制积木" }).clicked() {
                            self.snapshot();
                            let mut copy = self.canvas[i].clone();
                            copy.x += 32.0; copy.y += 32.0;
                            self.canvas.push(copy);
                        }
                        if ui.button(if en { "Delete block" } else { "删除积木" }).clicked() {
                            self.snapshot();
                            self.canvas.remove(i);
                            self.selected = None;
                        }
                        ui.label(egui::RichText::new(if en { "Click a slot to fill; right-click to edit" } else { "参数：点块上输入框填值，右键/双击改运算符与重命名" })
                            .size(11.0).color(ui.visuals().weak_text_color()));
                    }
                }
            });
            ui.add_space(4.0);
        });

        // 右侧搜索：按积木名/分类过滤（含变量/模块动态块），结果可点击/拖动生成、定位分类
        let search_q = self.search_query.trim().to_string();
        let mut search_results: Vec<(usize, String, String, Block)> = Vec::new();
        if !search_q.is_empty() {
            for (ci, cat) in self.cats.iter().enumerate() {
                for sec in &cat.sections {
                    for b in &sec.blocks {
                        if block_matches_search(&search_q, &cat.name, &sec.title, b) {
                            search_results.push((ci, cat.name.clone(), sec.title.clone(), b.clone()));
                        }
                    }
                }
                if cat.name == "变量" || cat.name == "Variables" {
                    for name in &self.variables {
                        for b in variable_blocks(name) {
                            if block_matches_search(&search_q, &cat.name, &cat.name, &b) {
                                search_results.push((ci, cat.name.clone(), cat.name.clone(), b));
                            }
                        }
                    }
                }
                if cat.name == "模块" || cat.name == "Modules" {
                    for name in &self.modules {
                        for b in module_blocks(name) {
                            if block_matches_search(&search_q, &cat.name, &cat.name, &b) {
                                search_results.push((ci, cat.name.clone(), cat.name.clone(), b));
                            }
                        }
                    }
                }
            }
        }
        let searching = !search_q.is_empty();
        let mut search_add: Option<Block> = None;
        let mut search_drag: Option<(Block, egui::Vec2)> = None;
        let mut search_locate: Option<usize> = None;

        // 右侧查看代码入口 + 输出 + 真终端（可收缩到边栏，只留窄边）
        let right_w = if self.right_collapsed { 38.0 } else { 350.0 };
        egui::SidePanel::right("code").exact_width(right_w).resizable(false).show(ctx, |ui| {
          if self.right_collapsed {
            ui.add_space(6.0);
            // 窄边竖排按钮：点开恢复右侧栏
            let btn = egui::Button::new(if en { "O\np\ne\nn" } else { "打\n开\n右\n侧\n栏" })
                .min_size(egui::vec2(26.0, 150.0));
            if ui.add(btn).on_hover_text(if en { "Expand panel" } else { "展开右侧栏" }).clicked() {
                self.right_collapsed = false;
            }
          } else {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(if en { "Search blocks" } else { "搜索积木" });
                if ui.small_button(if en { "Hide" } else { "收起" }).on_hover_text(if en { "Collapse panel" } else { "收缩右侧栏到边栏" }).clicked() {
                    self.right_collapsed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text(if en { "Block or category, e.g. if, loop" } else { "积木名/分类，如：如果、循环、变量" })
                    .desired_width(262.0));
                if !self.search_query.is_empty()
                    && ui.button(if en { "Clear" } else { "清空" }).clicked() {
                    self.search_query.clear();
                }
            });
            if searching {
                if search_results.is_empty() {
                    ui.label(egui::RichText::new(if en { "No matching blocks" } else { "无匹配积木，换个关键词试试" })
                        .size(12.0).color(ui.visuals().weak_text_color()));
                } else {
                    ui.label(egui::RichText::new(if en {
                        format!("{} found, click or drag", search_results.len())
                    } else {
                        format!("找到 {} 个，点击生成或拖到画布", search_results.len())
                    })
                        .size(12.0).color(ui.visuals().weak_text_color()));
                    egui::ScrollArea::vertical().id_salt("search_results")
                        .max_height(250.0).show(ui, |ui| {
                        for (bi, (ci, cat_name, sec_title, b))
                            in search_results.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(
                                    format!("{cat_name} · {sec_title}")).size(11.0)
                                    .color(ui.visuals().weak_text_color()));
                                if ui.small_button(if en { "Locate" } else { "定位" }).clicked() {
                                    search_locate = Some(*ci);
                                }
                            });
                            match flyout_block(ui, ctx, &mut self.tex_cache, b,
                                               bi, now, now - 10.0) {
                                FlyoutAction::Clicked => search_add = Some(b.clone()),
                                FlyoutAction::DragStarted(off) =>
                                    search_drag = Some((b.clone(), off)),
                                FlyoutAction::None => {}
                            }
                        }
                    });
                }
                ui.separator();
            }
            // 右侧不常驻代码预览框：查看代码与反向生成并排快速入口，
            // 各开独立面板；反向面板与模块面板页签共用同一代码框。
            ui.horizontal(|ui| {
                if ui.button(if self.show_code_panel {
                    if en { "Hide code" } else { "收起代码" }
                } else if en { "View code" } else { "查看代码" }).clicked() {
                    self.show_code_panel = !self.show_code_panel;
                    if !self.show_code_panel { self.code_panel_rect = None; }
                }
                if ui.button(if self.show_reverse_panel {
                    if en { "Hide" } else { "收起反向" }
                } else if en { "From code" } else { "反向生成" })
                    .on_hover_text(if en { "Paste Python, parse to blocks" } else { "粘贴 Python 代码，解析生成积木" })
                    .clicked() {
                    self.show_reverse_panel = !self.show_reverse_panel;
                    if !self.show_reverse_panel {
                        self.reverse_panel_rect = None;
                    }
                }
                ui.label(egui::RichText::new(self.target_lang.name())
                    .size(12.0).color(ui.visuals().weak_text_color()));
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.heading(if en { "Output" } else { "输出" });
                if ui.small_button(if self.show_output_panel {
                    if en { "Hide" } else { "收起" }
                } else if en { "Expand" } else { "展开" }).clicked() {
                    self.show_output_panel = !self.show_output_panel;
                    if !self.show_output_panel { self.output_panel_rect = None; }
                }
                if ui.small_button(if en { "Copy all" } else { "复制全部" }).clicked() {
                    ctx.copy_text(self.output.iter().map(|l| l.text.as_str())
                        .collect::<Vec<_>>().join("\n"));
                    self.copy_msg = if en { "Output copied".into() } else { "已复制全部输出".into() };
                }
                if !self.copy_msg.is_empty() {
                    ui.label(egui::RichText::new(&self.copy_msg).size(12.0)
                        .color(egui::Color32::from_rgb(52, 199, 89)));
                }
            });
            ui.label(egui::RichText::new(if en { "Right-click a line to copy" } else { "右键某一行复制该行" }).size(11.0)
                .color(ui.visuals().weak_text_color()));
            let mut copy_line: Option<String> = None;
            // 输出框固定高度：内容再多也只在框内滚动，
            // 不随行数长高把下方试运行/终端/AI 输入往下压。
            // auto_shrink 双关 + min/max 同高，空输出时也占满固定高。
            let out_h = if searching { 120.0 } else { 190.0 };
            egui::ScrollArea::vertical().id_salt("out")
                .auto_shrink([false, false])
                .min_scrolled_height(out_h)
                .max_height(out_h).stick_to_bottom(true).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for line in &self.output {
                    let resp = ui.add(output_label(line)
                        .sense(egui::Sense::click()));
                    if resp.secondary_clicked() {
                        copy_line = Some(line.text.clone());
                    }
                }
            });
            if let Some(line) = copy_line {
                ctx.copy_text(line);
                self.copy_msg = if en { "Line copied".into() } else { "已复制该行".into() };
            }
            ui.separator();
            ui.horizontal(|ui| {
                if spring_button(ui, &mut self.press_springs, if en { "Run" } else { "试运行" }, dt) {
                    self.trial_run();
                }
                if spring_button(ui, &mut self.press_springs, if en { "Undo" } else { "撤回" }, dt) {
                    self.undo();
                }
                if spring_button(ui, &mut self.press_springs, if en { "Redo" } else { "重做" }, dt) {
                    self.redo();
                }
                if spring_button(ui, &mut self.press_springs, if en { "Clear output" } else { "清空输出" }, dt) {
                    self.output.clear();
                }
            });
            ui.separator();
            ui.label(if en { "Terminal (system commands)" } else { "终端（系统命令）" });
            // 终端快捷只保留正式两项：串口列表（真枚举）/清屏
            ui.horizontal(|ui| {
                if ui.button(if en { "Serial ports" } else { "串口列表" }).clicked() {
                    self.refresh_serial_ports();
                    if self.serial_ports.is_empty() {
                        self.output.push(if en {
                            "No serial device".into()
                        } else { "未检测到串口设备".into() }.into());
                    } else {
                        let ports = self.serial_ports.join(", ");
                        self.output.push(if en {
                            format!("Serial ports: {ports}")
                        } else { format!("串口列表：{ports}") }.into());
                    }
                }
                if ui.button(if en { "Clear" } else { "清屏" }).clicked() {
                    self.output.clear();
                }
            });
            let mut run_cmd: Option<String> = None;
            let resp = ui.text_edit_singleline(&mut self.term_input);
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                run_cmd = Some(self.term_input.trim().to_string());
                self.term_input.clear();
            }
            if let Some(cmd) = run_cmd {
                if cmd == "__clear__" {
                    self.output.clear();
                } else if !cmd.is_empty() {
                    self.output.push(format!("> {cmd}").into());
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
                            let stdout_text = decode(&o.stdout);
                            for line in stdout_text.lines() {
                                self.output.push(line.to_string().into());
                            }
                            // stderr 是命令报错，整段标红显眼；
                            // stdout 正常输出保持默认色
                            let stderr_text = decode(&o.stderr);
                            for line in stderr_text.lines() {
                                self.output.push(OutputLine::error(
                                    line.to_string()));
                            }
                        }
                        Err(e) => self.output.push(format!("执行失败：{e}").into()),
                    }
                }
            }
          }
        });


        // 代码预览独立展开面板：可拖动缩放，完整内容双向滚动
        if self.show_code_panel {
            let mut open = true;
            let code_full = self.generated_code();
            let resp = egui::Window::new(format!(
                "{} ({})", if en { "Code preview" } else { "代码预览" },
                self.target_lang.name()))
                .id(egui::Id::new("code_full_panel"))
                .open(&mut open)
                .order(egui::Order::Foreground)
                .default_size([640.0, 520.0])
                .min_size([320.0, 240.0])
                .resizable(true).movable(true)
                .show(ctx, |ui| {
                    if ui.small_button(if en { "Copy all code" } else { "复制全部代码" }).clicked() {
                        ctx.copy_text(code_full.clone());
                        self.copy_msg = if en { "Code copied".into() } else { "已复制全部代码".into() };
                    }
                    egui::ScrollArea::both().id_salt("code_full")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.monospace(&code_full);
                        });
                });
            if let Some(resp) = resp {
                self.code_panel_rect = Some(resp.response.rect);
            }
            if !open {
                self.show_code_panel = false;
                self.code_panel_rect = None;
            }
        }
        // 代码反向生成快速面板：查看代码旁入口，代码框/示例/清空/解析
        // 与模块面板「代码反向生成」页签共用 code_reverse_input/msg，
        // 两处打开看到同一份代码，解析走同一 apply_code_reverse。
        if self.show_reverse_panel {
            let mut open = true;
            let mut reverse_generate = false;
            let resp = egui::Window::new(if en { "Code to blocks" } else { "代码反向生成" })
                .id(egui::Id::new("code_reverse_panel"))
                .open(&mut open)
                .order(egui::Order::Foreground)
                .default_size([640.0, 520.0])
                .min_size([420.0, 320.0])
                .resizable(true).movable(true)
                .show(ctx, |ui| {
                    ui.label(egui::RichText::new(
                        if en { "Paste Python code to parse into blocks." }
                        else { "粘贴 Python 代码，真解析生成积木链（全有或全无，超出范围报行号）。" })
                        .size(12.0).color(ui.visuals().weak_text_color()));
                    // 按钮顶部常驻：代码再长也顶不走「解析并生成积木」，
                    // 代码框只占剩余高度并在框内滚动。
                    ui.horizontal(|ui| {
                        if ui.button(if en { "Example" } else { "填入示例" }).clicked() {
                            self.code_reverse_input =
                                CODE_REVERSE_EXAMPLE.into();
                            self.code_reverse_msg.clear();
                        }
                        if ui.button(if en { "Clear" } else { "清空" }).clicked() {
                            self.code_reverse_input.clear();
                            self.code_reverse_msg.clear();
                        }
                        if ui.button(if en { "Parse to blocks" } else { "解析并生成积木" }).clicked() {
                            reverse_generate = true;
                        }
                    });
                    if !self.code_reverse_msg.is_empty() {
                        let is_err =
                            self.code_reverse_msg.starts_with("错误");
                        ui.label(egui::RichText::new(&self.code_reverse_msg)
                            .size(12.0)
                            .color(if is_err {
                                egui::Color32::from_rgb(255, 59, 48)
                            } else { ui.visuals().weak_text_color() }));
                    }
                    let fill_h = (ui.available_height() - 8.0).max(80.0);
                    // 常显滑动条：长代码拖右侧/底部滑动条滚动查看，
                    // 不靠滚轮猜；按钮在顶部始终可达。
                    egui::ScrollArea::both()
                        .id_salt("code_reverse_quick")
                        .auto_shrink([false, false])
                        .min_scrolled_height(fill_h)
                        .max_height(fill_h)
                        .scroll_bar_visibility(
                            egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
                        .show(ui, |ui| {
                            let rows = self.code_reverse_input
                                .lines().count().max(6) + 2;
                            // 按最长行给宽，长行不折行、靠底部滑动条横滚
                            let longest = self.code_reverse_input.lines()
                                .map(|l| l.chars().map(|c| {
                                    if c.is_ascii() { 1.0 } else { 2.0 }
                                }).sum::<f32>())
                                .fold(0.0_f32, f32::max);
                            let code_w = (longest * 7.5 + 24.0)
                                .max(ui.available_width());
                            ui.add(egui::TextEdit::multiline(
                                &mut self.code_reverse_input)
                                .hint_text(if en { "Paste Python, e.g. print(1 + 2)" } else { "粘贴 Python 代码，如 print(1 + 2)" })
                                .font(egui::TextStyle::Monospace)
                                .desired_rows(rows)
                                .desired_width(code_w));
                        });
                });
            if let Some(resp) = resp {
                self.reverse_panel_rect = Some(resp.response.rect);
            }
            if reverse_generate && self.apply_code_reverse() {
                // 成功关面板看画布新链；失败留在面板改代码
                open = false;
            }
            if !open {
                self.show_reverse_panel = false;
                self.reverse_panel_rect = None;
            }
        }
        // 输出独立展开面板：可拖动缩放，完整内容双向滚动，右键复制行
        if self.show_output_panel {
            let mut open = true;
            let mut copy_line_full: Option<String> = None;
            let resp = egui::Window::new(if en { "Output" } else { "输出" })
                .id(egui::Id::new("output_full_panel"))
                .open(&mut open)
                .order(egui::Order::Foreground)
                .default_size([640.0, 520.0])
                .min_size([320.0, 240.0])
                .resizable(true).movable(true)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.small_button(if en { "Copy all" } else { "复制全部" }).clicked() {
                            ctx.copy_text(self.output.iter().map(|l| l.text.as_str())
                        .collect::<Vec<_>>().join("\n"));
                            self.copy_msg = if en { "Output copied".into() } else { "已复制全部输出".into() };
                        }
                        ui.label(egui::RichText::new(if en { "Right-click a line to copy" } else { "右键某一行复制该行" })
                            .size(11.0).color(ui.visuals().weak_text_color()));
                        if !self.copy_msg.is_empty() {
                            ui.label(egui::RichText::new(&self.copy_msg)
                                .size(12.0)
                                .color(egui::Color32::from_rgb(52, 199, 89)));
                        }
                    });
                    egui::ScrollArea::both().id_salt("output_full")
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &self.output {
                                let r = ui.add(output_label(line)
                                    .sense(egui::Sense::click()));
                                if r.secondary_clicked() {
                                    copy_line_full = Some(line.text.clone());
                                }
                            }
                        });
                });
            if let Some(line) = copy_line_full {
                ctx.copy_text(line);
                self.copy_msg = if en { "Line copied".into() } else { "已复制该行".into() };
            }
            if let Some(resp) = resp {
                self.output_panel_rect = Some(resp.response.rect);
            }
            if !open {
                self.show_output_panel = false;
                self.output_panel_rect = None;
            }
        }

        // 搜索结果动作：定位到左侧分类 / 点击生成 / 拖出生成（拖影与落点走 flyout_drag）
        if let Some(ci) = search_locate {
            self.selected_cat = Some(ci);
            self.flyout_cat = Some(ci);
            self.flyout_jump = Some(ci);
            self.flyout_spring.target = 1.0;
            if self.flyout_spring.value < 0.5 {
                self.flyout_spring.value = 0.35;
                self.flyout_open_time = now;
            }
        }
        if let Some(d) = search_drag {
            self.flyout_drag = Some(d);
        }
        if let Some(b) = search_add {
            self.snapshot();
            let mut nb = b;
            let (sx, sy) = self.spawn_pos();
            nb.x = sx;
            nb.y = sy;
            self.canvas.push(nb);
            self.selected = Some(self.canvas.len() - 1);
        }

        // 串口监视：与模块面板同一套自管拖动/八向缩放。
        // 旧版原生 Window + 日志区固定高 200：放大窗口日志区不长、
        // 缩小内容溢出，ScrollArea 宽度随内容收缩、滑动条不贴右缘。
        // 现 fixed_size(实测 chrome 校准) 定外框，内容填满可用区，
        // 日志区吃剩余高度，滑动条常显并吸附右侧边栏。
        if self.show_serial_monitor
            && (self.serial_conn.is_some() || !self.serial_log.is_empty() || !self.serial_connected_port.is_empty()) {
            let screen = ctx.screen_rect();
            if self.serial_monitor_pos.is_none() {
                self.serial_monitor_pos = Some(egui::pos2(
                    (screen.center().x - self.serial_monitor_size.x / 2.0)
                        .max(screen.left() + 8.0),
                    (screen.center().y - self.serial_monitor_size.y / 2.0)
                        .max(screen.top() + 8.0)));
            }
            // 边缘缩放优先于拖动（同模块面板）：左/上缩放同步改位置，
            // current_pos 每帧覆盖使原生左/上缩放失效，故尺寸自管。
            if ctx.input(|i| i.pointer.primary_pressed()) {
                if let (Some(pointer), Some(rect)) = (
                    ctx.pointer_latest_pos(), self.serial_monitor_rect) {
                    let dirs = ext_panel_resize_dirs(pointer, rect);
                    if dirs != 0 {
                        self.serial_monitor_resize =
                            Some((dirs, pointer, rect));
                        self.serial_monitor_drag = None;
                    } else if ext_panel_drag_zone(
                        pointer, rect, &self.serial_monitor_blank) {
                        self.serial_monitor_drag =
                            Some(pointer - rect.min);
                    }
                }
            }
            if let Some((dirs, start_pointer, start_rect)) =
                self.serial_monitor_resize {
                if ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        let r = panel_resized_rect(start_rect, dirs,
                            pointer - start_pointer,
                            egui::vec2(340.0, 280.0));
                        self.serial_monitor_pos = Some(r.min);
                        self.serial_monitor_size = r.size();
                    }
                    ctx.request_repaint();
                }
                if ctx.input(|i| i.pointer.primary_released()) {
                    self.serial_monitor_resize = None;
                }
            }
            if let (Some(pointer), Some(rect)) =
                (ctx.pointer_latest_pos(), self.serial_monitor_rect) {
                let dirs = self.serial_monitor_resize.map(|(d, _, _)| d)
                    .unwrap_or_else(|| ext_panel_resize_dirs(pointer, rect));
                let icon = match dirs {
                    1 | 2 => Some(egui::CursorIcon::ResizeHorizontal),
                    4 | 8 => Some(egui::CursorIcon::ResizeVertical),
                    5 | 10 => Some(egui::CursorIcon::ResizeNwSe),
                    9 | 6 => Some(egui::CursorIcon::ResizeNeSw),
                    _ => None,
                };
                if let Some(icon) = icon { ctx.set_cursor_icon(icon); }
            }
            if let Some(grab) = self.serial_monitor_drag {
                if ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        let size = self.serial_monitor_rect
                            .map(|r| r.size())
                            .unwrap_or(self.serial_monitor_size);
                        self.serial_monitor_pos = Some(clamp_ext_panel_pos(
                            pointer - grab, size, screen));
                    }
                    ctx.request_repaint();
                }
                if ctx.input(|i| i.pointer.primary_released()) {
                    self.serial_monitor_drag = None;
                }
            }
            let panel_pos = self.serial_monitor_pos.unwrap();
            let panel_size = self.serial_monitor_size;
            let panel_fixed = ext_panel_fixed_size(
                panel_size, self.serial_monitor_chrome);
            let mut blank_rects: Vec<egui::Rect> = Vec::new();
            let mut serial_open = true;
            let serial_resp = egui::Window::new(if en { "Serial monitor" } else { "串口监视" })
                .id(egui::Id::new("serial_monitor_panel"))
                .open(&mut serial_open)
                .order(egui::Order::Foreground)
                .movable(false)
                .constrain(false) // 自管钳制，同模块面板
                .current_pos(panel_pos)
                .resizable(false)
                .fixed_size(panel_fixed)
                .show(ctx, |ui| {
                // 内容填满窗口可用区（同模块面板实测 available_size，
                // 不估算标题栏），日志区/滑动条随外框一起缩放。
                let avail = ui.available_size();
                ui.set_min_size(egui::vec2(
                    avail.x.clamp(200.0, panel_size.x),
                    avail.y.clamp(160.0, panel_size.y)));
                ui.set_max_width(avail.x.clamp(200.0, panel_size.x));
                blank_rects.push(ui.label(format!("{} {} @ {}",
                    if self.serial_conn.is_some() {
                        if en { "Connected" } else { "已连接" }
                    } else if en { "Disconnected" } else { "已断开" },
                    if self.serial_connected_port.is_empty() {
                        &self.serial_selected
                    } else { &self.serial_connected_port },
                    self.serial_baud)).rect);
                if self.serial_conn.is_none() && !self.serial_msg.is_empty() {
                    blank_rects.push(ui.label(&self.serial_msg).rect);
                }
                // 整段只读多行文本：可跨行拖选、Ctrl+C 复制；
                // interactive(false)=只读但可选中复制。
                // 日志区吃剩余高度（扣底部发送行），窗口放大日志跟着长；
                // 宽度锁满可用宽 + 滑动条常显，滑动条吸附右侧边栏，
                // 文本在滑动条左侧折行，不被滑动条压住。
                let mut serial_text =
                    serial_log_text(&self.serial_log, &self.serial_partial);
                let log_w = ui.available_width();
                let log_h = (ui.available_height() - 44.0).max(80.0);
                let log_rows = ((log_h / 18.0).ceil() as usize).max(3);
                egui::ScrollArea::vertical().id_salt("serial_log")
                    .auto_shrink([false, false])
                    .max_width(log_w)
                    .min_scrolled_height(log_h)
                    .max_height(log_h).stick_to_bottom(true)
                    .scroll_bar_visibility(
                        egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(egui::TextEdit::multiline(&mut serial_text)
                            .id(egui::Id::new("serial_log_text"))
                            .interactive(false)
                            .font(egui::TextStyle::Monospace)
                            .desired_rows(log_rows)
                            .desired_width(ui.available_width()));
                    });
                ui.horizontal(|ui| {
                    // 发送框吃剩余宽，按钮贴右，窗口缩放时整行跟随
                    let input_w = (ui.available_width() - 196.0).max(80.0);
                    let resp = ui.add(egui::TextEdit::singleline(
                        &mut self.serial_send).desired_width(input_w));
                    let send = ui.button(if en { "Send" } else { "发送" }).clicked()
                        || (resp.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    if send {
                        let text = format!("{}\r\n", self.serial_send);
                        self.serial_send.clear();
                        let mut write_error: Option<String> = None;
                        if let Some(conn) = &mut self.serial_conn {
                            match conn.write_all(text.as_bytes()) {
                                Ok(()) => {
                                    if !self.serial_partial.is_empty() {
                                        let partial = std::mem::take(
                                            &mut self.serial_partial);
                                        self.serial_log.push(partial);
                                    }
                                    self.serial_log.push(
                                        format!("> {}", text.trim()));
                                }
                                Err(e) => write_error = Some(e.to_string()),
                            }
                        } else {
                            self.serial_msg = "串口未连接".into();
                        }
                        if let Some(e) = write_error {
                            let port = self.serial_connected_port.clone();
                            self.serial_disconnect(
                                format!("设备已断开：{port}（发送失败：{e}）"));
                        }
                    }
                    if ui.button(if en { "Copy all" } else { "复制全部" }).clicked() {
                        ui.ctx().copy_text(serial_log_text(
                            &self.serial_log, &self.serial_partial));
                    }
                    if ui.button(if en { "Clear" } else { "清空" }).clicked() {
                        self.serial_log.clear();
                        self.serial_partial.clear();
                        self.serial_rx_pending.clear();
                        self.serial_skip_lf = false;
                    }
                });
            });
            if let Some(resp) = serial_resp {
                self.serial_monitor_chrome = ext_panel_measure_chrome(
                    resp.response.rect.size(), panel_fixed);
                self.serial_monitor_rect = Some(resp.response.rect);
                if self.serial_monitor_drag.is_none()
                    && self.serial_monitor_resize.is_none() {
                    self.serial_monitor_pos = Some(resp.response.rect.min);
                }
            }
            self.serial_monitor_blank = blank_rects;
            if self.serial_monitor_just_opened {
                self.serial_monitor_just_opened = false;
            } else if !serial_open {
                self.show_serial_monitor = false;
            } else if ctx.input(|i| i.pointer.primary_clicked()) {
                // 点窗口外关闭（按下也须在窗外，防窗内拖选文本拖出误关）
                let press_out = ctx.input(|i| i.pointer.press_origin())
                    .map(|p| !self.serial_monitor_rect
                        .map(|r| r.contains(p)).unwrap_or(false))
                    .unwrap_or(false);
                let release_out = ctx.pointer_latest_pos()
                    .map(|p| !self.serial_monitor_rect
                        .map(|r| r.contains(p)).unwrap_or(false))
                    .unwrap_or(false);
                if press_out && release_out {
                    self.show_serial_monitor = false;
                }
            }
            if !self.show_serial_monitor {
                self.serial_monitor_drag = None;
                self.serial_monitor_resize = None;
                self.serial_monitor_rect = None;
                self.serial_monitor_blank.clear();
            }
        } else {
            // 未显示时不留旧矩形屏蔽画布（位置/尺寸保留，重开恢复）
            self.serial_monitor_drag = None;
            self.serial_monitor_resize = None;
            self.serial_monitor_rect = None;
            self.serial_monitor_blank.clear();
        }

        // 左侧分类栏（信号灯）：宽度自适应最宽分类名，收窄给画布让空间
        let cat_names: Vec<String> = self.cats.iter().map(|c| c.name.clone()).collect();
        let cat_panel_w = cat_panel_width(&cat_names);
        let cat_btn_w = cat_panel_w - 16.0;
        egui::SidePanel::left("cats").exact_width(cat_panel_w).resizable(false).show(ctx, |ui| {
            ui.add_space(8.0);
            let cat_list: Vec<(String, [u8; 3])> =
                self.cats.iter().map(|c| (c.name.clone(), c.colour)).collect();
            for (i, (cat_name, cat_colour)) in cat_list.into_iter().enumerate() {
                let selected = self.selected_cat == Some(i);
                let colour = egui::Color32::from_rgb(cat_colour[0], cat_colour[1], cat_colour[2]);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(cat_btn_w, 50.0), egui::Sense::click());
                if i >= self.cat_springs.len() { self.cat_springs.resize(i + 1, Spring::new(1.0)); }
                self.cat_springs[i].target = if resp.is_pointer_button_down_on() { 0.97 }
                    else if selected { 1.06 } else if resp.hovered() { 1.03 } else { 1.0 };
                self.cat_springs[i].step(dt);
                let scale = self.cat_springs[i].value;
                let painter = ui.painter();
                let draw_rect = egui::Rect::from_center_size(rect.center(), rect.size() * scale);
                painter.rect_filled(draw_rect, 14.0, colour);
                let lamp_pos = egui::pos2(draw_rect.left()+11.0, draw_rect.center().y);
                if selected {
                    painter.circle_filled(lamp_pos, 11.0,
                        egui::Color32::from_rgba_unmultiplied(255,179,64,36));
                    painter.circle_filled(lamp_pos, 7.0,
                        egui::Color32::from_rgba_unmultiplied(255,179,64,64));
                }
                let lamp = if selected { egui::Color32::from_rgb(255,179,64) }
                    else { egui::Color32::from_rgba_unmultiplied(0,0,0,70) };
                painter.circle_filled(lamp_pos, 3.5, lamp);
                painter.text(draw_rect.center() + egui::vec2(7.0, 0.0),
                    egui::Align2::CENTER_CENTER, &cat_name,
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
            // 模块面板入口锚定分类栏底部：无文字芯片图标 + 悬停提示
            ui.add_space((ui.available_height() - 66.0).max(8.0));
            ui.separator();
            ui.add_space(6.0);
            let entry_clicked = ui.vertical_centered(|ui| {
                module_panel_entry(ui)
            }).inner;
            if entry_clicked {
                self.show_extension_manager = !self.show_extension_manager;
                if self.show_extension_manager {
                    self.ext_panel_just_opened = true;
                } else {
                    self.ext_panel_drag = None;
                    self.ext_panel_resize = None;
                    self.ext_panel_rect = None;
                    self.ext_panel_blank.clear();
                }
            }
            ui.add_space(6.0);
        });

        // 子功能面板一体化：全部大类单列长滚动依次衔接，分类标题+分割线；
        // 点左侧分类滚动跳转定位，可上下连续滚动到其他大类功能
        if self.flyout_cat.is_some() {
          if self.flyout_spring.value > 0.02 {
            let panel_w = 232.0 * self.flyout_spring.value.clamp(0.05, 1.05);
            // 先克隆要渲染的数据，避免借用冲突；动作收集后统一执行
            let all_cats: Vec<(String, [u8; 3],
                Vec<(String, Vec<Block>)>)> = self.cats.iter()
                .map(|cat| (cat.name.clone(), cat.colour, cat.sections.iter()
                    .map(|sec| (sec.title.clone(), sec.blocks.clone())).collect()))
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
            let flyout_ready = self.flyout_spring.value > 0.9;
            egui::SidePanel::left("flyout").exact_width(panel_w).resizable(false).show(ctx, |ui| {
                // 展开/收起动画期间面板不可交互，防截断积木误触生成
                if !flyout_ready { ui.disable(); }
                let scroll_h = ui.available_height().max(100.0);
                egui::ScrollArea::vertical().id_salt("flyout_scroll")
                    .max_height(scroll_h).show(ui, |ui| {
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
                        ui.heading(cat_name);
                    }).response;
                    if jump == Some(ci) {
                        head_resp.scroll_to_me(Some(egui::Align::TOP));
                    }
                    ui.separator();
                    if sections.is_empty() && cat_name != "变量"
                        && cat_name != "Variables" && cat_name != "模块"
                        && cat_name != "Modules" {
                        ui.add_space(6.0);
                        ui.label(if en { "No blocks yet" } else { "暂无功能" });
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
                    if cat_name == "变量" || cat_name == "Variables" {
                        section_header(ui, cat_name);
                        ui.horizontal(|ui| {
                            let resp = ui.add(egui::TextEdit::singleline(
                                &mut self.new_var_input)
                                .hint_text(if en { "Name" } else { "变量名" }).desired_width(110.0));
                            if ui.button(if en { "New variable" } else { "新建变量" }).clicked() { create_var = true; }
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
                                if ui.small_button(if en { "Delete" } else { "删除" }).clicked() {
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
                    if cat_name == "模块" || cat_name == "Modules" {
                        section_header(ui, cat_name);
                        ui.horizontal(|ui| {
                            let resp = ui.add(egui::TextEdit::singleline(
                                &mut self.new_module_input)
                                .hint_text(if en { "Name" } else { "模块名" }).desired_width(110.0));
                            if ui.button(if en { "Create module" } else { "创建模块" }).clicked() { create_module = true; }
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
                                if ui.small_button(if en { "Delete" } else { "删除" }).clicked() {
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
                let (sx, sy) = self.spawn_pos();
                nb.x = sx;
                nb.y = sy;
                self.canvas.push(nb);
                self.selected = Some(self.canvas.len() - 1);
            }
            if create_var {
                let name = self.new_var_input.trim().to_string();
                let valid = valid_ident(&name)
                    && !self.modules.contains(&name);
                if !valid {
                    self.var_msg = "变量名不合法：不能以数字开头，只能用字母/数字/下划线".into();
                } else if self.variables.contains(&name) {
                    self.var_msg = format!("变量 {name} 已存在");
                } else {
                    self.snapshot();
                    self.variables.push(name.clone());
                    self.new_var_input.clear();
                    self.var_msg = format!("已新建变量 {name}");
                }
            }
            if create_module {
                let name = self.new_module_input.trim().to_string();
                let valid = valid_ident(&name)
                    && !self.variables.contains(&name);
                if !valid {
                    self.module_msg = "模块名不合法：不能以数字开头，只能用字母/数字/下划线".into();
                } else if self.modules.contains(&name) {
                    self.module_msg = format!("模块 {name} 已存在");
                } else {
                    self.snapshot();
                    self.modules.push(name.clone());
                    self.new_module_input.clear();
                    self.module_msg = format!("已创建模块 {name}，把积木拖进定义块打包");
                    // 自动把定义块放到画布，方便直接打包
                    let mut def = module_blocks(&name).into_iter().next().unwrap();
                    let (sx, sy) = self.spawn_pos();
                    def.x = sx;
                    def.y = sy;
                    self.canvas.push(def);
                    self.selected = Some(self.canvas.len() - 1);
                }
            }
            if let Some(name) = delete_module {
                self.snapshot();
                self.modules.retain(|m| m != &name);
                self.module_msg = format!("已删除模块 {name}（画布上的定义/调用块需手动删除）");
            }
            if let Some(name) = delete_var {
                if self.variables.len() <= 1 {
                    self.var_msg = "至少保留一个变量".into();
                } else {
                    self.snapshot();
                    self.variables.retain(|v| v != &name);
                    self.var_msg = format!("已删除变量 {name}（画布上引用它的积木试运行会报空值）");
                }
            }
          }
        }

        // 模块面板（模块列表 / AI 助手配置 / 代码反向生成三页签）
        if self.ext_tab == "ai" { self.ext_tab = "code".into(); }
        if self.show_extension_manager {
            let ext_list = self.extensions.clone();
            let enabled = self.enabled_extensions.clone();
            let favorites = self.favorite_extensions.clone();
            let recent = self.recent_extensions.clone();
            let mut open = self.show_extension_manager;
            let mut toggles: Vec<(String, bool)> = Vec::new();
            let mut fav_toggles: Vec<String> = Vec::new();
            let mut code_reverse_generate = false;
            let mut ai_generate_request = false;
            let mut hover_preview: Option<Extension> = None;
            // 筛选选项：全部/收藏/最近/已启用 + 各扩展分类
            let mut filters: Vec<String> = vec!["全部".into(), "收藏".into(),
                "最近使用".into(), "已启用".into(), "未开通".into()];
            for ext in &ext_list {
                if !ext.category.is_empty() && !filters.contains(&ext.category) {
                    filters.push(ext.category.clone());
                }
            }
            // 最近使用排序靠前，其余保持原序
            let mut shown: Vec<Extension> = ext_list.iter()
                .filter(|e| extension_matches(e, &self.ext_search,
                    &self.ext_filter, &favorites, &recent, &enabled))
                .cloned().collect();
            if self.ext_filter == "最近使用" {
                shown.sort_by_key(|e| recent.iter().position(|id| id == &e.id)
                    .unwrap_or(usize::MAX));
            }
            // 面板拖动自管：原生 Window 标题拖动会被后绘制的中央画布
            // click_and_drag 抢走（面板不跟鼠标、画布反而平移）。
            // 改 movable(false)+current_pos，抓取偏移绝对定位 1:1 跟随，
            // 不用增量 delta（松手/快拖丢帧即偏移卡顿）。
            let screen = ctx.screen_rect();
            if self.ext_panel_pos.is_none() {
                self.ext_panel_pos = Some(egui::pos2(
                    (screen.center().x - 410.0).max(screen.left() + 8.0),
                    (screen.center().y - 350.0).max(screen.top() + 8.0)));
            }
            // 边缘缩放优先于拖动：左/上缩放要同步改位置，而 current_pos
            // 每帧覆盖位置使 egui 原生左/上缩放失效，故尺寸也自管。
            if ctx.input(|i| i.pointer.primary_pressed()) {
                if let (Some(pointer), Some(rect), Some(pos)) = (
                    ctx.pointer_latest_pos(), self.ext_panel_rect,
                    self.ext_panel_pos) {
                    let dirs = ext_panel_resize_dirs(pointer, rect);
                    if dirs != 0 {
                        self.ext_panel_resize = Some((dirs, pointer, rect));
                        self.ext_panel_drag = None;
                    } else if ext_panel_drag_zone(pointer, rect,
                                           &self.ext_panel_blank) {
                        let _ = pos; self.ext_panel_drag = Some(pointer - rect.min); // 偏移按实际窗口矩形，防标题栏/钳制造成的 Y 差一截
                    }
                }
            }
            if let Some((dirs, start_pointer, start_rect)) =
                self.ext_panel_resize {
                if ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        let r = ext_panel_resized_rect(start_rect, dirs,
                            pointer - start_pointer);
                        self.ext_panel_pos = Some(r.min);
                        self.ext_panel_size = r.size();
                    }
                    ctx.request_repaint();
                }
                if ctx.input(|i| i.pointer.primary_released()) {
                    self.ext_panel_resize = None;
                }
            }
            // 边缘悬停缩放光标（拖动/缩放中保持对应方向）
            if let (Some(pointer), Some(rect)) =
                (ctx.pointer_latest_pos(), self.ext_panel_rect) {
                let dirs = self.ext_panel_resize.map(|(d, _, _)| d)
                    .unwrap_or_else(|| ext_panel_resize_dirs(pointer, rect));
                let icon = match dirs {
                    1 | 2 => Some(egui::CursorIcon::ResizeHorizontal),
                    4 | 8 => Some(egui::CursorIcon::ResizeVertical),
                    5 | 10 => Some(egui::CursorIcon::ResizeNwSe),
                    9 | 6 => Some(egui::CursorIcon::ResizeNeSw),
                    _ => None,
                };
                if let Some(icon) = icon { ctx.set_cursor_icon(icon); }
            }
            if let Some(grab) = self.ext_panel_drag {
                if ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        let size = self.ext_panel_rect
                            .map(|r| r.size()).unwrap_or(egui::vec2(820.0, 700.0));
                        self.ext_panel_pos = Some(clamp_ext_panel_pos(
                            pointer - grab, size, screen));
                    }
                    ctx.request_repaint();
                }
                if ctx.input(|i| i.pointer.primary_released()) {
                    self.ext_panel_drag = None;
                }
            }
            let panel_pos = self.ext_panel_pos.unwrap();
            let panel_size = self.ext_panel_size;
            let panel_fixed = ext_panel_fixed_size(
                panel_size, self.ext_panel_chrome);
            let mut blank_rects: Vec<egui::Rect> = Vec::new();
            let win_resp = egui::Window::new(if en { "Modules" } else { "模块面板" }).open(&mut open)
                .order(egui::Order::Foreground)
                .movable(false)
                .constrain(false) // 自管钳制；egui 默认屏幕钳制会让上下拖动差一截
                .current_pos(panel_pos)
                // 尺寸自管：fixed_size 使三页签内容高低不再反撑窗口，
                // 缩放全靠上方八向边缘判定，上下左右一致。
                .resizable(false)
                .fixed_size(panel_fixed)
                .show(ctx, |ui| {
                    // 内容区强制填满窗口可用区：用实测 available_size，
                    // 不再用 panel-48 估算标题栏（估小了内容把外框撑高，
                    // 下边框偏离鼠标；估大了底部留白不填充）。
                    let avail = ui.available_size();
                    ui.set_min_size(egui::vec2(
                        avail.x.clamp(200.0, panel_size.x),
                        avail.y.clamp(160.0, panel_size.y)));
                    ui.set_max_width(avail.x.clamp(200.0, panel_size.x));
                    // 拖动条：空白区拖动入口（标题栏同样可拖）
                    let (bar_rect, bar_resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 18.0),
                        egui::Sense::click_and_drag());
                    let bar_resp = bar_resp
                        .on_hover_cursor(egui::CursorIcon::Grab);
                    blank_rects.push(bar_rect);
                    let bar_colour = if bar_resp.hovered()
                        || self.ext_panel_drag.is_some() {
                        ui.visuals().text_color()
                    } else { ui.visuals().weak_text_color() };
                    for k in -1..=1 {
                        ui.painter().circle_filled(
                            bar_rect.center() + egui::vec2(k as f32 * 12.0, 0.0),
                            2.2, bar_colour);
                    }
                    ui.horizontal(|ui| {
                        for (tab, label) in [("modules", if en { "Modules" } else { "模块面板" }),
                                             ("ai_config", if en { "AI settings" } else { "AI 助手配置" }),
                                             ("code", if en { "Code to blocks" } else { "代码反向生成" })] {
                            let selected = self.ext_tab == tab;
                            if ui.add_sized([132.0, 30.0],
                                egui::Button::new(label)
                                    .selected(selected)).clicked() {
                                self.ext_tab = tab.into();
                            }
                        }
                    });
                    // AI 启动开关常驻模块面板（默认关闭不开启）：
                    // 关时右下角无悬浮助手、AI 生成代码不可用，
                    // 配置保留在「AI 助手配置」页签。
                    ui.horizontal_wrapped(|ui| {
                        if ui.checkbox(&mut self.ai_settings.assistant_on,
                                       if en { "Enable AI assistant" } else { "启动 AI 助手" }).changed() {
                            if !self.ai_settings.assistant_on {
                                self.show_ai_assistant = false;
                            }
                            self.save_all_settings();
                        }
                        ui.label(egui::RichText::new(
                            if self.ai_settings.assistant_on {
                                "已开启：右下角显示悬浮助手；下次启动仍默认关闭。"
                            } else {
                                "默认关闭：不显示悬浮助手，AI 生成代码不可用；配置在「AI 助手配置」页签。"
                            }).size(12.0)
                            .color(ui.visuals().weak_text_color()));
                    });
                    blank_rects.push(ui.separator().rect);
                    if self.ext_tab == "modules" {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(if en { "Search" } else { "搜索" });
                        ui.add(egui::TextEdit::singleline(&mut self.ext_search)
                            .hint_text("开发板/积木名，如 OpenMV、K230、ESP32、灯")
                            .desired_width((ui.available_width() - 330.0).clamp(140.0, 320.0)));
                        if ui.button(if en { "Clear" } else { "清空" }).clicked() {
                            self.ext_search.clear();
                        }
                        ui.label(egui::RichText::new(format!(
                            "共 {} 个（已开通 {} · 未开通 {}），已启用 {} 个",
                            ext_list.len(),
                            ext_list.iter().filter(|e| e.available).count(),
                            ext_list.iter().filter(|e| !e.available).count(),
                            enabled.iter().filter(|id| ext_list.iter()
                                .any(|e| &e.id == *id && e.available))
                                .count()))
                            .size(12.0).color(ui.visuals().weak_text_color()));
                    });
                    ui.horizontal_wrapped(|ui| {
                        for f in &filters {
                            let selected = &self.ext_filter == f;
                            if ui.selectable_label(selected, f).clicked() {
                                self.ext_filter = f.clone();
                            }
                        }
                    });
                    blank_rects.push(ui.label(egui::RichText::new(
                        "开发板/模块列表：未开通的敬请期待、暂不可导入（可收藏）；已开通示例导入后功能列表新增分类，试运行模拟值非真机数据。")
                        .size(12.0).color(ui.visuals().weak_text_color())).rect);
                    }
                    blank_rects.push(ui.separator().rect);
                    if self.ext_tab == "ai_config" {
                        ui.label(egui::RichText::new(if en { "AI settings" } else { "AI 助手配置" }).strong().size(16.0));
                        ui.label(egui::RichText::new(
                            "服务商、模型、API Key、连通测试与助教人格（SOUL）都在这里配置；启动开关在本面板上方，默认关闭。开启后悬浮 AI 助手只识别终端输出并匹配常见问题；AI 生成代码也在本页签，直接调用这里配置的 API，生成后写入代码反向框。")
                            .size(12.0).color(ui.visuals().weak_text_color()));
                        ui.horizontal(|ui| {
                            ui.strong(if en { "AI generate code" } else { "AI 生成代码" });
                            ui.label(egui::RichText::new(
                                if self.ai_settings.assistant_on {
                                    "描述需求，生成后自动写入代码反向框"
                                } else { "默认关闭，先打开上方启动开关" })
                                .size(12.0)
                                .color(ui.visuals().weak_text_color()));
                        });
                        ui.add(egui::TextEdit::multiline(
                                &mut self.ai_blocks_prompt)
                            .hint_text("描述想要的程序，如：重复 5 次输出计数")
                            .desired_rows(2)
                            .desired_width(ui.available_width()));
                        ui.horizontal(|ui| {
                            let generating = self.ai_blocks_rx.is_some();
                            if ui.add_enabled(
                                    self.ai_settings.assistant_on
                                        && !generating,
                                    egui::Button::new(if generating {
                                        "生成中..."
                                    } else { "生成代码" })).clicked() {
                                ai_generate_request = true;
                            }
                            if !self.ai_blocks_msg.is_empty() {
                                let is_err = self.ai_blocks_msg
                                    .starts_with("错误");
                                ui.label(egui::RichText::new(
                                    &self.ai_blocks_msg).size(12.0)
                                    .color(if is_err {
                                        egui::Color32::from_rgb(255, 59, 48)
                                    } else {
                                        ui.visuals().weak_text_color()
                                    }));
                            }
                        });
                        let fill_h = (ui.available_height() - 8.0).max(80.0);
                        egui::ScrollArea::vertical().id_salt("ai_config")
                            .auto_shrink([false, false])
                            .min_scrolled_height(fill_h)
                            .max_height(fill_h)
                            .show(ui, |ui| {
                                let w = ui.available_width();
                                self.ai_config_ui(ui, w);
                            });
                    } else if self.ext_tab == "code" {
                        ui.label(egui::RichText::new(if en { "Code to blocks" } else { "代码反向生成积木" }).strong().size(16.0));
                        ui.label(egui::RichText::new(
                            "粘贴 Python 代码。真解析生成积木链（全有或全无）。支持 print 多参数/赋值与下标切片赋值/解包交换/if-elif-else/for/while/def+return/列表推导/enumerate/zip/切片/幂整除/字典/字符串方法/try 等常见写法；超出范围报行号且不生成半截链。")
                            .size(12.0).color(ui.visuals().weak_text_color()));
                        // 按钮顶部常驻：长代码只在下方框内滚动，
                        // 顶不走「解析并生成积木」。
                        ui.horizontal(|ui| {
                            if ui.button(if en { "Example" } else { "填入示例" }).clicked() {
                                self.code_reverse_input =
                                    CODE_REVERSE_EXAMPLE.into();
                                self.code_reverse_msg.clear();
                            }
                            if ui.button(if en { "Clear" } else { "清空" }).clicked() {
                                self.code_reverse_input.clear();
                                self.code_reverse_msg.clear();
                            }
                            if ui.button(if en { "Parse to blocks" } else { "解析并生成积木" }).clicked() {
                                code_reverse_generate = true;
                            }
                        });
                        if !self.code_reverse_msg.is_empty() {
                            let is_err = self.code_reverse_msg.starts_with("错误");
                            ui.label(egui::RichText::new(&self.code_reverse_msg)
                                .size(12.0)
                                .color(if is_err {
                                    egui::Color32::from_rgb(255, 59, 48)
                                } else { ui.visuals().weak_text_color() }));
                        }
                        let fill_h = (ui.available_height() - 8.0).max(80.0);
                        // 常显滑动条：长代码拖右侧/底部滑动条滚动查看，
                        // 按钮在顶部始终可达。
                        egui::ScrollArea::both()
                            .id_salt("code_reverse_tab")
                            .auto_shrink([false, false])
                            .min_scrolled_height(fill_h)
                            .max_height(fill_h)
                            .scroll_bar_visibility(
                                egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
                            .show(ui, |ui| {
                                let rows = self.code_reverse_input
                                    .lines().count().max(4) + 2;
                                let longest = self.code_reverse_input.lines()
                                    .map(|l| l.chars().map(|c| {
                                        if c.is_ascii() { 1.0 } else { 2.0 }
                                    }).sum::<f32>())
                                    .fold(0.0_f32, f32::max);
                                let code_w = (longest * 7.5 + 24.0)
                                    .max(ui.available_width());
                                ui.add(egui::TextEdit::multiline(
                                    &mut self.code_reverse_input)
                                    .hint_text(if en { "Paste Python, e.g. print(1 + 2)" } else { "粘贴 Python 代码，如 print(1 + 2)" })
                                    .font(egui::TextStyle::Monospace)
                                    .desired_rows(rows)
                                    .desired_width(code_w));
                            });
                    } else if shown.is_empty() {
                        ui.label("没有符合的开发板/模块，换个关键词或筛选试试");
                    } else {
                        // 模块面板：简约列表，一行一个开发板/模块
                        let fill_h = (ui.available_height() - 8.0).max(80.0);
                        egui::ScrollArea::vertical().id_salt("module_panel")
                            .auto_shrink([false, false])
                            .min_scrolled_height(fill_h)
                            .max_height(fill_h)
                            .show(ui, |ui| {
                            for ext in &shown {
                                let colour = egui::Color32::from_rgb(
                                    ext.colour[0], ext.colour[1], ext.colour[2]);
                                let on = ext.available && enabled.contains(&ext.id);
                                let fav = favorites.contains(&ext.id);
                                let frame = egui::Frame::none()
                                    .fill(ui.visuals().faint_bg_color)
                                    .rounding(10.0)
                                    .inner_margin(egui::Margin::same(10.0));
                                let resp = frame.show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        // 图标色块（单字，中性克制）
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(40.0, 40.0),
                                            egui::Sense::hover());
                                        let painter = ui.painter_at(rect);
                                        painter.rect_filled(rect, 10.0,
                                            if ext.available { colour }
                                            else { colour.linear_multiply(0.45) });
                                        painter.text(rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            if ext.icon.is_empty() { "模" }
                                            else { &ext.icon },
                                            egui::FontId::proportional(18.0),
                                            egui::Color32::WHITE);
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(&ext.name)
                                                    .strong().size(15.0));
                                                ui.label(egui::RichText::new(
                                                    if ext.available {
                                                        format!("{} · {} 个积木",
                                                            ext.category, ext.block_count())
                                                    } else {
                                                        format!("{} · 未开通", ext.category)
                                                    }).size(11.0)
                                                    .color(ui.visuals().weak_text_color()));
                                                if on {
                                                    ui.label(egui::RichText::new("已启用")
                                                        .size(11.0).color(colour));
                                                }
                                            });
                                            ui.label(egui::RichText::new(&ext.description)
                                                .size(12.0)
                                                .color(ui.visuals().weak_text_color()));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(
                                            egui::Align::Center), |ui| {
                                            if ext.available {
                                                if ui.button(if on { "停用" }
                                                             else { "导入" }).clicked() {
                                                    toggles.push((ext.id.clone(), !on));
                                                }
                                            } else {
                                                ui.add_enabled(false,
                                                    egui::Button::new("未开通"))
                                                    .on_disabled_hover_text(
                                                        "敬请期待：积木与驱动尚未接入");
                                            }
                                            if ui.button(if fav { "已收藏" }
                                                         else { "收藏" }).clicked() {
                                                fav_toggles.push(ext.id.clone());
                                            }
                                        });
                                    });
                                }).response;
                                if resp.hovered() {
                                    hover_preview = Some(ext.clone());
                                }
                                ui.add_space(6.0);
                            }
                        });
                    }
                    // 内容下方剩余空白整块作拖动区：子面板空白处也能拖，
                    // 不只标题栏/拖动条（控件都在其上方布局，不被抢）。
                    let rest = ui.available_size();
                    if rest.y > 4.0 {
                        let (rest_rect, _) = ui.allocate_exact_size(
                            egui::vec2(rest.x.max(0.0), rest.y),
                            egui::Sense::hover());
                        ui.painter().rect_filled(rest_rect, 8.0,
                            ui.visuals().faint_bg_color);
                        blank_rects.push(rest_rect);
                    }
                });
            if let Some(win) = win_resp {
                self.ext_panel_chrome = ext_panel_measure_chrome(
                    win.response.rect.size(), panel_fixed);
                self.ext_panel_rect = Some(win.response.rect);
                if self.ext_panel_drag.is_none()
                    && self.ext_panel_resize.is_none() {
                    self.ext_panel_pos = Some(win.response.rect.min);
                }
            }
            self.ext_panel_blank = blank_rects;
            // 悬停预览：置顶浮层列出该扩展全部积木，不注册交互不遮挡操作
            if let Some(ext) = hover_preview {
                if let Some(pointer) = ctx.pointer_latest_pos() {
                    let colour = egui::Color32::from_rgb(
                        ext.colour[0], ext.colour[1], ext.colour[2]);
                    egui::Area::new(egui::Id::new("ext_hover_preview"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(egui::pos2(
                            (pointer.x + 18.0).min(
                                ctx.screen_rect().right() - 300.0),
                            (pointer.y + 14.0).min(
                                ctx.screen_rect().bottom() - 320.0)
                                .max(ctx.screen_rect().top())))
                        .interactable(false)
                        .show(ctx, |ui| {
                            egui::Frame::popup(ui.style()).show(ui, |ui| {
                                ui.set_max_width(280.0);
                                ui.label(egui::RichText::new(
                                    if ext.available {
                                        format!("{} · {} 个积木", ext.name,
                                                ext.block_count())
                                    } else {
                                        format!("{} · 未开通", ext.name)
                                    }).strong().color(colour));
                                if !ext.available {
                                    ui.label(&ext.description);
                                    ui.label(egui::RichText::new(
                                        "敬请期待：积木与驱动尚未接入，暂不可启用，可先收藏。")
                                        .size(12.0)
                                        .color(ui.visuals().weak_text_color()));
                                }
                                for sec in &ext.sections {
                                    ui.label(egui::RichText::new(&sec.title)
                                        .size(11.0)
                                        .color(ui.visuals().weak_text_color()));
                                    for b in &sec.blocks {
                                        ui.label(format!("· {}", b.label));
                                    }
                                }
                            });
                        });
                }
            }
            self.show_extension_manager = open;
            if self.ext_panel_just_opened {
                self.ext_panel_just_opened = false;
            } else if open
                && ctx.input(|i| i.pointer.primary_clicked()) {
                let press_out = ctx.input(|i| i.pointer.press_origin())
                    .map(|p| !self.ext_panel_rect
                        .map(|r| r.contains(p)).unwrap_or(false))
                    .unwrap_or(false);
                let release_out = ctx.pointer_latest_pos()
                    .map(|p| !self.ext_panel_rect
                        .map(|r| r.contains(p)).unwrap_or(false))
                    .unwrap_or(false);
                if press_out && release_out {
                    self.show_extension_manager = false;
                    self.ext_panel_drag = None;
                    self.ext_panel_resize = None;
                    self.ext_panel_rect = None;
                    self.ext_panel_blank.clear();
                }
            }
            if !self.show_extension_manager {
                self.ext_panel_drag = None;
                self.ext_panel_resize = None;
                self.ext_panel_rect = None;
                self.ext_panel_blank.clear();
            }
            if code_reverse_generate && self.apply_code_reverse() {
                self.show_extension_manager = false;
            }
            if ai_generate_request {
                let prompt = self.ai_blocks_prompt.clone();
                self.start_ai_blocks_generation(prompt);
            }
            for id in fav_toggles {
                if self.favorite_extensions.contains(&id) {
                    self.favorite_extensions.retain(|x| x != &id);
                } else {
                    self.favorite_extensions.push(id);
                }
                self.save_all_settings();
            }
            for (id, on) in toggles {
                self.set_extension_enabled(&id, on);
            }
        }

        // 中央画布
        egui::CentralPanel::default().show(ctx, |ui| {
            let (canvas_rect, bg_resp) = ui.allocate_exact_size(
                ui.available_size(), egui::Sense::click_and_drag());
            self.canvas_rect = Some(canvas_rect);
            // 指针在模块面板/串口监视上或拖/缩放它们时，
            // 画布不平移不缩放不抢积木拖拽（缩放带在外框外 4px，
            // 屏蔽范围 expand(8) 覆盖）
            let pointer_over_panel = (self.show_extension_manager
                && (self.ext_panel_drag.is_some()
                    || self.ext_panel_resize.is_some()
                    || ctx.pointer_latest_pos().map(|pointer|
                        self.ext_panel_rect.map(|r| r.expand(8.0)
                            .contains(pointer))
                            .unwrap_or(false)).unwrap_or(false)))
                || (self.serial_monitor_drag.is_some()
                    || self.serial_monitor_resize.is_some()
                    || ctx.pointer_latest_pos().map(|pointer|
                        self.serial_monitor_rect.map(|r| r.expand(8.0)
                            .contains(pointer))
                            .unwrap_or(false)).unwrap_or(false))
                || ctx.pointer_latest_pos().map(|pointer|
                    self.ai_assistant_rect.map(|r| r.contains(pointer))
                        .unwrap_or(false)
                    || self.code_panel_rect.map(|r| r.contains(pointer))
                        .unwrap_or(false)
                    || self.reverse_panel_rect.map(|r| r.contains(pointer))
                        .unwrap_or(false)
                    || self.output_panel_rect.map(|r| r.contains(pointer))
                        .unwrap_or(false)).unwrap_or(false);
            let bg_pan = if bg_resp.dragged() && !pointer_over_panel {
                bg_resp.drag_delta()
            } else { egui::Vec2::ZERO };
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
            let pinch = ctx.input(|i| i.zoom_delta());
            if pinch != 1.0 && !pointer_over_panel
                && ui.rect_contains_pointer(canvas_rect) {
                if let Some(pointer) = ctx.pointer_latest_pos() {
                    let before = (pointer - canvas_rect.min - self.pan) / self.zoom;
                    self.zoom = (self.zoom * pinch).clamp(0.4, 2.5);
                    self.pan = pointer - canvas_rect.min - before * self.zoom;
                }
            }
            if scroll != 0.0 && !pointer_over_panel
                && ui.rect_contains_pointer(canvas_rect) {
                // 以鼠标为锚点缩放：指针下的画布点保持不动，不跳位
                if let Some(pointer) = ctx.pointer_latest_pos() {
                    let before = (pointer - canvas_rect.min - self.pan) / self.zoom;
                    self.zoom = (self.zoom * (1.0 + scroll * 0.001)).clamp(0.4, 2.5);
                    self.pan = pointer - canvas_rect.min - before * self.zoom;
                }
            }
            let painter = ui.painter_at(canvas_rect);
            // 网格
            let step = 24.0 * self.zoom;
            let grid = if self.dark { egui::Color32::from_rgba_unmultiplied(255,255,255,18) }
                else { egui::Color32::from_rgba_unmultiplied(0,0,0,16) };
            let mut gx = canvas_rect.left() + self.pan.x.rem_euclid(step);
            while gx < canvas_rect.right() {
                painter.line_segment([egui::pos2(gx, canvas_rect.top()),
                    egui::pos2(gx, canvas_rect.bottom())], egui::Stroke::new(1.0_f32, grid));
                gx += step;
            }
            let mut gy = canvas_rect.top() + self.pan.y.rem_euclid(step);
            while gy < canvas_rect.bottom() {
                painter.line_segment([egui::pos2(canvas_rect.left(), gy),
                    egui::pos2(canvas_rect.right(), gy)], egui::Stroke::new(1.0_f32, grid));
                gy += step;
            }
            // 垃圾桶
            let trash_base = egui::Rect::from_min_size(
                egui::pos2(canvas_rect.right() - 68.0, canvas_rect.bottom() - 68.0),
                egui::vec2(54.0, 54.0));
            let pointer_down = ctx.input(|i| i.pointer.primary_down());
            // 删除显示固定 54x54；默认判定在 in_trash_zone 扩大为 72x72
            let trash_rect = trash_base;
            // 功能区 = 画布左侧分类栏+子功能面板区域，拖链松手在此删除
            // 拖拽速度跟踪（指数平滑，停住时快速衰减防误判）
            let dragging_now = self.drag_chain.is_some()
                || self.detach_drag.is_some();
            let drag_idx = self.drag_chain.or(self.detach_drag);
            let drag_block_rect = drag_idx
                .and_then(|i| self.canvas.get(i))
                .map(|b| block_screen_rect(b, canvas_rect, self.pan, self.zoom));
            if pointer_down && dragging_now {
                // 速度以积木中心为准，不看鼠标
                if let Some(p) = drag_block_rect.map(|r| r.center()) {
                    let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
                    if let Some(last) = self.drag_last_pos {
                        let inst = (p - last) / dt;
                        let alpha = 1.0 - (-dt * 18.0).exp();
                        self.drag_velocity += (inst - self.drag_velocity) * alpha;
                    }
                    self.drag_last_pos = Some(p);
                    if self.drag_velocity.length() > 600.0 {
                        ctx.request_repaint();
                    }
                }
            } else if !ctx.input(|i| i.pointer.primary_released()) {
                self.drag_last_pos = None;
                self.drag_velocity = egui::Vec2::ZERO;
            }
            // 三角扩展区（快速拖向垃圾桶时）；慢速为 None
            let trash_tri = if dragging_now {
                drag_block_rect
                    .and_then(|r| trash_triangle(r.center(), trash_rect,
                                                 self.drag_velocity))
            } else { None };
            let near_trash = pointer_down && drag_block_rect
                .map(|r| block_in_trash_zone(r, trash_rect, self.drag_velocity))
                .unwrap_or(false);
            if pointer_down && (self.drag_chain.is_some()
                || self.detach_drag.is_some()) {
                if let Some(r) = drag_block_rect {
                    if block_over_function_area(r, canvas_rect) {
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
                            egui::Align2::CENTER_CENTER, if en { "Release to delete" } else { "松手删除" },
                            egui::FontId::proportional(20.0),
                            egui::Color32::from_rgb(255, 59, 48));
                    }
                }
            }
            let _ = trash_tri; // 三角探测隐形，不绘制
            if near_trash {
                painter.circle_filled(trash_rect.center(), 44.0,
                    egui::Color32::from_rgba_unmultiplied(255, 59, 48, 36));
            }
            let trash_alpha = if near_trash { 130 } else { 45 };
            painter.rect_filled(trash_rect, 14.0,
                egui::Color32::from_rgba_unmultiplied(255, 59, 48, trash_alpha));
            painter.text(trash_rect.center(), egui::Align2::CENTER_CENTER, if en { "Delete" } else { "删除" },
                egui::FontId::proportional(20.0), egui::Color32::WHITE);
            // 缩放按钮：删除区左侧
            let zb_y = canvas_rect.bottom() - 68.0;
            let mut zb_x = canvas_rect.right() - 68.0 - 8.0 - 54.0;
            for label in [if en { "Reset" } else { "复位" }, "-", "+"] {
                let rect = egui::Rect::from_min_size(egui::pos2(zb_x, zb_y), egui::vec2(54.0, 54.0));
                let resp = ui.interact(rect, ui.id().with(("zoom_btn", label)), egui::Sense::click());
                let alpha = if resp.hovered() { 90 } else { 45 };
                painter.rect_filled(rect, 14.0,
                    egui::Color32::from_rgba_unmultiplied(120, 120, 128, alpha));
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, label,
                    egui::FontId::proportional(18.0), egui::Color32::WHITE);
                if resp.clicked() {
                    // +/- 以画布中心为锚点，内容不向左上角跳
                    let center = canvas_rect.center();
                    let before = (center - canvas_rect.min - self.pan) / self.zoom;
                    match label {
                        "+" => self.zoom = (self.zoom * 1.15).min(2.5),
                        "-" => self.zoom = (self.zoom / 1.15).max(0.4),
                        // 复位：缩放回 1.0，并以全部积木的几何中心
                        // 对齐画布中心（无积木时平移归零）
                        _ => { self.zoom = 1.0;
                               self.pan = reset_view_pan(canvas_rect, &self.canvas); }
                    }
                    if label != "复位" && label != "Reset" {
                        self.pan = center - canvas_rect.min - before * self.zoom;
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
            // 链包围盒不抢占：只有指针真正命中积木的最上层链才注册
            // click_and_drag，其余链只 hover。否则上层链包围盒的空白区
            // （C腔右侧/宽窄链错位处）会挡住下层积木的点击拖拽右键。
            let hit_top: Option<usize> = if pointer_over_panel { None } else {
                ctx.input(|inp| inp.pointer.press_origin())
                .or_else(|| ctx.pointer_latest_pos())
                .and_then(|press| {
                    let point = ((press - canvas_rect.min - pan) / zoom).to_pos2();
                    self.canvas.iter().enumerate().rev()
                        .find(|(_, b)| hit_path(b, egui::pos2(b.x, b.y),
                                                point, &mut Vec::new()).is_some())
                        .map(|(i, _)| i)
                })
            };
            for i in 0..self.canvas.len() {
                let (bx, by, bw, bh) = {
                    let b = &self.canvas[i];
                    (b.x, b.y, b.chain_width(), b.chain_height())
                };
                let pos = canvas_rect.min + pan + egui::vec2(bx, by) * zoom;
                let rect = egui::Rect::from_min_size(pos, egui::vec2(bw * zoom, bh * zoom));
                let sense = if hit_top == Some(i)
                    || dragging == Some(i) || self.drag_chain == Some(i) {
                    egui::Sense::click_and_drag()
                } else { egui::Sense::hover() };
                let resp = ui.interact(rect, egui::Id::new(("block", i)), sense);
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
                                // 切换槽位先提交旧编辑，不静默丢弃
                                if let Some(old) = self.inline_edit.take() {
                                    if old.head != i || old.path != path
                                        || old.field != field {
                                        self.snapshot();
                                        if old.head < self.canvas.len() {
                                            if let Some(ob) = self.canvas[old.head]
                                                .get_mut_path(&old.path) {
                                                match old.field {
                                                    EditField::Value =>
                                                        ob.value = old.text.trim().to_string(),
                                                    EditField::Left =>
                                                        ob.left_text = old.text.trim().to_string(),
                                                    EditField::Right =>
                                                        ob.right_text = old.text.trim().to_string(),
                                                }
                                            }
                                        }
                                    }
                                }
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
                    && resp.drag_started() {
                    // 移动整链前快照：否则撤销会跳过移动、误撤上一步操作
                    self.snapshot();
                    if let Some(press) = ctx.input(|inp| inp.pointer.press_origin())
                        .or_else(|| ctx.pointer_latest_pos()) {
                        let point = ((press - canvas_rect.min - pan) / zoom).to_pos2();
                        self.drag_grab = point - egui::pos2(bx, by);
                    }
                }
                if self.detach_drag.is_none() && detach_req.is_none()
                    && (resp.drag_started() || resp.dragged()) {
                    dragging = Some(i);
                    self.drag_chain = Some(i);
                }
                if self.detach_drag.is_none() && detach_req.is_none()
                    && self.drag_chain == Some(i)
                    && (resp.dragged() || resp.drag_stopped()
                        || ctx.input(|inp| inp.pointer.primary_released())) {
                    // 绝对定位：旧版增量 drag_delta 在松手帧不触发 dragged()，
                    // 最后一段位移丢失，积木停在视觉贴合处但吸附判定坐标偏出，
                    // 松手只落位置不建链（假连接）。按抓取偏移对齐指针终点。
                    any_block_dragged = true;
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        let point = ((pointer - canvas_rect.min - pan) / zoom).to_pos2();
                        self.canvas[i].x = point.x - self.drag_grab.x;
                        self.canvas[i].y = point.y - self.drag_grab.y;
                    }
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
                        if self.context_menu.as_ref()
                            .map(|(h, p, _)| *h == i && *p == path)
                            .unwrap_or(false) {
                            // 同块再双击 = 关闭属性框（toggle）
                            self.context_menu = None;
                            self.context_menu_pre = None;
                        } else {
                        self.context_menu = Some((i, path, press));
                        self.context_menu_just_opened = true;
                        self.rename_input.clear();
                        self.context_menu_pre = Some((
                            (self.canvas.clone(), self.variables.clone(),
                             self.modules.clone()),
                            serde_json::to_string(&self.canvas)
                                .unwrap_or_default()));
                        }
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
                        self.rename_input.clear();
                        self.context_menu_pre = Some((
                            (self.canvas.clone(), self.variables.clone(),
                             self.modules.clone()),
                            serde_json::to_string(&self.canvas)
                                .unwrap_or_default()));
                    }
                }
                if self.detach_drag.is_none() && self.drag_chain == Some(i)
                    && (resp.drag_stopped()
                        || ctx.input(|inp| inp.pointer.primary_released())) {
                    self.drag_chain = None;
                    {
                        let br = block_screen_rect(&self.canvas[i],
                            canvas_rect, pan, zoom);
                        if block_in_trash_zone(br, trash_rect, self.drag_velocity)
                            || block_over_function_area(br, canvas_rect) {
                            action = Some(Action::Delete(i));
                        } else {
                            // 吸附判定（画布坐标）
                            let drag_pos = egui::pos2(self.canvas[i].x, self.canvas[i].y);
                            let mut targets = Vec::new();
                            for (j, head) in self.canvas.iter().enumerate() {
                                if j == i { continue; }
                                collect_targets(head, egui::pos2(head.x, head.y),
                                                j, &mut Vec::new(), &mut targets);
                            }
                            if let Some(t) = find_snap_zoom(&targets,
                                &self.canvas[i], drag_pos, zoom) {
                                action = Some(Action::Snap(i, t));
                            }
                        }
                    }
                }
                let _ = (pos, rect, bw, bh);
            }
            // 兜底：松手帧若逐块 resp 没接住（重叠遮挡/画布外松手），
            // drag_chain 残留会让下一次拖拽吸附失效，这里统一收尾判定
            if action.is_none() && self.detach_drag.is_none()
                && ctx.input(|inp| inp.pointer.primary_released()) {
                if let Some(i) = self.drag_chain.take() {
                    if i < self.canvas.len() {
                        {
                            let br = block_screen_rect(&self.canvas[i],
                                canvas_rect, pan, zoom);
                            if block_in_trash_zone(br, trash_rect, self.drag_velocity)
                                || block_over_function_area(br, canvas_rect) {
                                action = Some(Action::Delete(i));
                            } else {
                                let drag_pos = egui::pos2(
                                    self.canvas[i].x, self.canvas[i].y);
                                let mut targets = Vec::new();
                                for (j, head) in self.canvas.iter().enumerate() {
                                    if j == i { continue; }
                                    collect_targets(head,
                                        egui::pos2(head.x, head.y),
                                        j, &mut Vec::new(), &mut targets);
                                }
                                if let Some(t) = find_snap_zoom(&targets,
                                    &self.canvas[i], drag_pos, zoom) {
                                    action = Some(Action::Snap(i, t));
                                }
                            }
                        }
                    }
                }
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
                        {
                            let br = block_screen_rect(&self.canvas[idx],
                                canvas_rect, pan, zoom);
                            if block_in_trash_zone(br, trash_rect, self.drag_velocity)
                                || block_over_function_area(br, canvas_rect) {
                                action = Some(Action::Delete(idx));
                            } else {
                                let drag_pos = egui::pos2(
                                    self.canvas[idx].x, self.canvas[idx].y);
                                let mut targets = Vec::new();
                                for (j, head) in self.canvas.iter().enumerate() {
                                    if j == idx { continue; }
                                    collect_targets(head, egui::pos2(head.x, head.y),
                                                    j, &mut Vec::new(), &mut targets);
                                }
                                if let Some(t) = find_snap_zoom(&targets,
                                    &self.canvas[idx], drag_pos, zoom) {
                                    action = Some(Action::Snap(idx, t));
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
                    painter.rect_stroke(rect.expand(5.0), 14.0, egui::Stroke::new(2.5_f32,
                        egui::Color32::from_rgba_unmultiplied(255, 214, 100,
                            (self.snap_flash * 200.0) as u8)));
                }
                if self.selected == Some(i) {
                    draw_selection_outline(&painter, &block_clone,
                        draw_pos, zoom * chain_scale);
                }
            }

            // 吸附接近反馈：拖动中提前 1.6 倍容差探测最近槽位，
            // 槽位呼吸高亮+流光+落点影子，画在宿主之上、拖拽链之下；
            // 拖向垃圾桶/功能区或已松手时不提示，避免误导
            let mut hint_shown = false;
            if pointer_down && action.is_none() && !near_trash {
                if let Some(d) = dragging {
                    let over_fn = drag_block_rect
                        .map(|r| block_over_function_area(r, canvas_rect))
                        .unwrap_or(false);
                    if d < self.canvas.len() && !over_fn {
                        let mut targets = Vec::new();
                        for (j, head) in self.canvas.iter().enumerate() {
                            if j == d { continue; }
                            collect_targets(head, egui::pos2(head.x, head.y),
                                            j, &mut Vec::new(), &mut targets);
                        }
                        let drag_pos = egui::pos2(
                            self.canvas[d].x, self.canvas[d].y);
                        if let Some(hint) = snap_candidate(&targets,
                                &self.canvas[d], drag_pos, zoom, 1.6) {
                            self.snap_hint_spring.target = 1.0;
                            let drag_clone = self.canvas[d].clone();
                            draw_snap_hint(&painter, &hint, &drag_clone,
                                drag_pos, canvas_rect.min + pan, zoom,
                                self.snap_hint_spring.value,
                                ctx.input(|i| i.time));
                            hint_shown = true;
                            ctx.request_repaint();
                        }
                    }
                }
            }
            if !hint_shown && self.flyout_drag.is_none() {
                self.snap_hint_spring.target = 0.0;
            }
            // 吸附成功闪光：槽位处金框扩散淡出（弹性回弹见 snap_scale）
            if self.snap_flash > 0.0 {
                if let Some(fr) = self.snap_flash_rect {
                    let screen = egui::Rect::from_min_size(
                        canvas_rect.min + pan + fr.min.to_vec2() * zoom,
                        fr.size() * zoom)
                        .expand((1.0 - self.snap_flash) * 12.0 + 2.0);
                    painter.rect_stroke(screen,
                        (screen.height() / 2.0).min(16.0),
                        egui::Stroke::new(2.5_f32,
                            egui::Color32::from_rgba_unmultiplied(255, 214, 100,
                                (self.snap_flash * 220.0) as u8)));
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
                    draw_selection_outline(&fg, &b, pos, zoom);
                }
            }
            if !any_block_dragged && self.flyout_drag.is_none() { self.pan += bg_pan; }
            match action {
                // 拖拽开始已快照，这里不再快照，删除/吸附一次撤销到位
                Some(Action::Delete(i)) => {
                    self.canvas.remove(i);
                    self.selected = None;
                }
                Some(Action::Snap(drag, target)) => {
                    let flash_rect = snap_landing_rect_target(&target,
                        &self.canvas[drag],
                        egui::pos2(self.canvas[drag].x, self.canvas[drag].y));
                    if let Some(t) = apply_snap(&mut self.canvas, drag, &target) {
                        self.snap_flash_rect = Some(flash_rect);
                        self.snap_hint_spring.target = 0.0;
                        self.selected = Some(t);
                        self.snap_chain = Some(t);
                        self.snap_scale.value = 1.0;
                        self.snap_scale.velocity = 1.35;
                        self.snap_scale.target = 1.0;
                        self.snap_flash = 1.0;
                    }
                }
                None => {
                    // 松手在画布外（右侧/顶部面板）：把选中链钳回可见区，
                    // 不让积木丢在面板底下
                    if ctx.input(|i| i.pointer.primary_released()) {
                        if let Some(p) = ctx.pointer_latest_pos() {
                            if !canvas_rect.contains(p) {
                                if let Some(i) = self.selected {
                                    if i < self.canvas.len() {
                                        let (w, h) = (self.canvas[i].chain_width(),
                                                      self.canvas[i].chain_height());
                                        let left = -pan.x / zoom;
                                        let top = -pan.y / zoom;
                                        let right = left + canvas_rect.width() / zoom;
                                        let bottom = top + canvas_rect.height() / zoom;
                                        self.canvas[i].x = self.canvas[i].x
                                            .clamp(left - w + 48.0, right - 48.0);
                                        self.canvas[i].y = self.canvas[i].y
                                            .clamp(top - h + 48.0, bottom - 48.0);
                                    }
                                }
                            }
                        }
                    }
                }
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
                // 深层嵌入槽按 EMBED_SCALE^嵌入层数缩放绘制，浮层同步缩放，
                // 否则盖不住槽位、位置偏右下
                let escale = EMBED_SCALE.powi(
                    edit.path.iter().filter(|&&c| c == 2 || c == 3).count() as i32);
                let slot0 = egui::Rect::from_min_size(
                    sub + (slot0.min - sub) * escale, slot0.size() * escale);
                let screen = egui::Rect::from_min_size(
                    canvas_rect.min + self.pan + slot0.min.to_vec2() * self.zoom,
                    slot0.size() * self.zoom);
                let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
                let mut confirm = false;
                let cancel = esc;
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
                    // 无变化不入撤销栈、不清重做栈
                    let new_text = edit.text.trim().to_string();
                    let old_text = self.canvas[edit.head]
                        .get_path(&edit.path).map(|b| match edit.field {
                            EditField::Value => b.value.clone(),
                            EditField::Left => b.left_text.clone(),
                            EditField::Right => b.right_text.clone(),
                        }).unwrap_or_default();
                    if new_text != old_text {
                        self.snapshot();
                        if let Some(b) = self.canvas[edit.head]
                            .get_mut_path(&edit.path) {
                            match edit.field {
                                EditField::Value => b.value = new_text,
                                EditField::Left => b.left_text = new_text,
                                EditField::Right => b.right_text = new_text,
                            }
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
                enum MenuAction { Copy, Delete, Detach, DetachInput(u8), Rename }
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
                // 输入框已被嵌入时，属性框显示嵌入元素而非填值框
                let embedded_input = self.canvas[head].get_path(&path)
                    .and_then(|b| b.input.as_ref().map(|e| e.embedded_name()));
                let embedded_input2 = self.canvas[head].get_path(&path)
                    .and_then(|b| b.input2.as_ref().map(|e| e.embedded_name()));
                // 属性框自适应宽度：贴合标题文字，内容同宽，无大片空白
                let title_w: f32 = menu_title.chars().map(|c|
                    if (c as u32) > 0x2e7f { 12.0 } else { 7.0 }).sum();
                let menu_w = (title_w + 20.0).clamp(196.0, 300.0);
                let mut interactive: Vec<egui::Rect> = Vec::new();
                let area = egui::Area::new(egui::Id::new("block_context_menu"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style())
                            .inner_margin(egui::Margin::same(8.0))
                            .show(ui, |ui| {
                            ui.set_width(menu_w);
                            ui.set_max_width(menu_w);
                            ui.spacing_mut().item_spacing.y = 4.0;
                            // 标题栏：显示归属编号，按住可拖动属性框
                            let (title_rect, title_resp) = ui.allocate_exact_size(
                                egui::vec2(menu_w, 24.0),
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
                            interactive.push(title_rect);
                            if title_resp.dragged() {
                                menu_pos += title_resp.drag_delta();
                            }
                            ui.separator();
                            let btn = ui.add_sized([menu_w, 26.0],
                                egui::Button::new(if en { "Duplicate" } else { "复制积木" }));
                            interactive.push(btn.rect);
                            if btn.clicked() {
                                menu_action = Some(MenuAction::Copy);
                                close = true;
                            }
                            let btn = ui.add_sized([menu_w, 26.0],
                                egui::Button::new(if path.is_empty() {
                                    if en { "Delete block" } else { "删除积木" }
                                } else if en { "Delete this and below" }
                                else { "删除此块及后续" }));
                            interactive.push(btn.rect);
                            if btn.clicked() {
                                menu_action = Some(MenuAction::Delete);
                                close = true;
                            }
                            let detach_btn = if !path.is_empty() {
                                let b = ui.add_sized([menu_w, 26.0],
                                    egui::Button::new(if en { "Detach" } else { "拆卸/分离" }));
                                interactive.push(b.rect);
                                Some(b)
                            } else { None };
                            if detach_btn.map(|b| b.clicked()).unwrap_or(false) {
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
                                ui.label(if en { format!("Rename {old_name} to:") } else { format!("重命名 {old_name} 为:") });
                                let te = ui.add(egui::TextEdit::singleline(
                                    &mut self.rename_input).desired_width(menu_w - 12.0));
                                interactive.push(te.rect);
                                let apply_btn = ui.add_sized([menu_w, 26.0],
                                    egui::Button::new(if en { "Apply rename" } else { "应用重命名" }));
                                interactive.push(apply_btn.rect);
                                if apply_btn.clicked() {
                                    menu_action = Some(MenuAction::Rename);
                                    close = true;
                                }
                            }
                            if has_param {
                                ui.separator();
                                ui.label(if en { "Parameters" } else { "参数编辑" });
                                if let Some(b) = self.canvas[head].get_mut_path(&path) {
                                    if b.is_binary_expr() {
                                        ui.label(if en { "Left:" } else { "左值:" });
                                        if let Some(name) = &embedded_input {
                                            ui.label(if en { format!("Embedded: {name}") } else { format!("已嵌入：{name}") });
                                            let db = ui.add_sized([menu_w, 26.0],
                                                egui::Button::new(if en { "Detach left" } else { "拆卸左值嵌入" }));
                                            interactive.push(db.rect);
                                            if db.clicked() {
                                                menu_action =
                                                    Some(MenuAction::DetachInput(2));
                                            }
                                        } else {
                                            let te = ui.add(egui::TextEdit::singleline(
                                                &mut b.left_text)
                                                .desired_width(menu_w - 12.0));
                                            interactive.push(te.rect);
                                        }
                                        // 同类功能下拉切换：比较/四则/逻辑与或
                                        let op_options: &[&str] = match b.kind.as_str() {
                                            "compare" => &["<", ">", "<=", ">=", "==", "!=", "is", "is not"],
                                            "math_arith" => &["+", "-", "*", "/", "%"],
                                            "logic_op" => &["与", "或"],
                                            _ => &[],
                                        };
                                        if op_options.is_empty() {
                                            ui.label(if en { format!("Operator: {}", b.op_display()) } else { format!("运算符: {}", b.op_display()) });
                                        } else {
                                            let cur_op = if b.kind == "compare" {
                                                b.cmp_op().to_string()
                                            } else {
                                                b.op_display().to_string()
                                            };
                                            let (chosen, rect) = menu_options(
                                                ui, op_options, &cur_op);
                                            interactive.push(rect);
                                            if let Some(op) = chosen {
                                                b.value = op;
                                            }
                                        }
                                        ui.label(if en { "Right:" } else { "右值:" });
                                        if let Some(name) = &embedded_input2 {
                                            ui.label(if en { format!("Embedded: {name}") } else { format!("已嵌入：{name}") });
                                            let db = ui.add_sized([menu_w, 26.0],
                                                egui::Button::new(if en { "Detach right" } else { "拆卸右值嵌入" }));
                                            interactive.push(db.rect);
                                            if db.clicked() {
                                                menu_action =
                                                    Some(MenuAction::DetachInput(3));
                                            }
                                        } else {
                                            let te = ui.add(egui::TextEdit::singleline(
                                                &mut b.right_text)
                                                .desired_width(menu_w - 12.0));
                                            interactive.push(te.rect);
                                        }
                                    } else if b.kind == "logic_bool" {
                                        let cur = b.expr_text();
                                        let (chosen, rect) = menu_options(
                                            ui, &["真", "假"], &cur);
                                        interactive.push(rect);
                                        if let Some(op) = chosen {
                                            b.value = op;
                                        }
                                    } else if b.is_unary_expr() {
                                        if b.kind == "math_func" {
                                            let cur = b.unary_label();
                                            let (chosen, rect) = menu_options(
                                                ui, MATH_FUNCS, &cur);
                                            interactive.push(rect);
                                            if let Some(op) = chosen {
                                                b.value = op;
                                            }
                                        }
                                        ui.label(if en { "Operand:" } else { "操作数:" });
                                        if let Some(name) = &embedded_input {
                                            ui.label(if en { format!("Embedded: {name}") } else { format!("已嵌入：{name}") });
                                            let db = ui.add_sized([menu_w, 26.0],
                                                egui::Button::new(if en { "Detach embedded" } else { "拆卸嵌入" }));
                                            interactive.push(db.rect);
                                            if db.clicked() {
                                                menu_action =
                                                    Some(MenuAction::DetachInput(2));
                                            }
                                        } else {
                                            let te = ui.add(egui::TextEdit::singleline(
                                                &mut b.left_text)
                                                .desired_width(menu_w - 12.0));
                                            interactive.push(te.rect);
                                        }
                                    } else if b.is_two_slot() {
                                        ui.label(if b.kind == "for_each" {
                                            "变量名:"
                                        } else { "列表名:" });
                                        let te = ui.add(egui::TextEdit::singleline(
                                            &mut b.left_text).desired_width(menu_w - 12.0));
                                        interactive.push(te.rect);
                                        ui.label(if en { "Parameter:" } else { "参数:" });
                                        if let Some(name) = &embedded_input {
                                            ui.label(if en { format!("Embedded: {name}") } else { format!("已嵌入：{name}") });
                                            let db = ui.add_sized([menu_w, 26.0],
                                                egui::Button::new(if en { "Detach embedded" } else { "拆卸嵌入" }));
                                            interactive.push(db.rect);
                                            if db.clicked() {
                                                menu_action =
                                                    Some(MenuAction::DetachInput(2));
                                            }
                                        } else {
                                            let te = ui.add(egui::TextEdit::singleline(
                                                &mut b.value)
                                                .desired_width(menu_w - 12.0));
                                            interactive.push(te.rect);
                                        }
                                    } else if let Some(name) = &embedded_input {
                                        // 条件槽/语句参数槽已嵌入：只显示元素+拆卸
                                        ui.label(if en { format!("Embedded: {name}") } else { format!("已嵌入：{name}") });
                                        let db = ui.add_sized([menu_w, 26.0],
                                            egui::Button::new(if en { "Detach embedded" } else { "拆卸嵌入" }));
                                        interactive.push(db.rect);
                                        if db.clicked() {
                                            menu_action =
                                                Some(MenuAction::DetachInput(2));
                                        }
                                    } else {
                                        let te = ui.add(egui::TextEdit::singleline(
                                            &mut b.value).desired_width(menu_w - 12.0));
                                        interactive.push(te.rect);
                                    }
                                }
                            }
                        });
                    });
                // 菜单内参数首次变更：前置状态入撤销栈（只入一次）
                if let Some((pre, pre_json)) = self.context_menu_pre.take() {
                    if serde_json::to_string(&self.canvas)
                        .unwrap_or_default() != pre_json {
                        self.undo_stack.push(pre);
                        if self.undo_stack.len() > 100 {
                            self.undo_stack.remove(0);
                        }
                        self.redo_stack.clear();
                    } else {
                        self.context_menu_pre = Some((pre, pre_json));
                    }
                }
                // 空白区域拖动：按住属性框任意非控件区域（标题/标签/分隔/边距）
                // 都可拖动，不只抬头；控件区域（按钮/输入框/下拉项）不触发
                {
                    let drag_id = egui::Id::new("menu_blank_drag");
                    let mut blank_drag = ctx.data_mut(|d|
                        d.get_temp::<bool>(drag_id).unwrap_or(false));
                    if ctx.input(|i| i.pointer.primary_pressed()) {
                        if let Some(pointer) = ctx.pointer_latest_pos() {
                            blank_drag = area.response.rect.contains(pointer)
                                && !interactive.iter().any(|r| r.contains(pointer));
                        }
                    }
                    if blank_drag && ctx.input(|i| i.pointer.primary_down()) {
                        menu_pos += ctx.input(|i| i.pointer.delta());
                    }
                    if ctx.input(|i| i.pointer.primary_released()) {
                        blank_drag = false;
                    }
                    ctx.data_mut(|d| d.insert_temp(drag_id, blank_drag));
                }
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
                    Some(MenuAction::DetachInput(code)) => {
                        // 拆卸嵌入元素回画布；属性框保持打开，
                        // 下一帧该槽恢复为可填值框
                        self.snapshot();
                        let origin = egui::pos2(self.canvas[head].x, self.canvas[head].y)
                            + path_origin(&self.canvas[head], &path).to_vec2();
                        let taken = self.canvas[head].get_mut_path(&path)
                            .and_then(|host| match code {
                                3 => host.input2.take(),
                                _ => host.input.take(),
                            });
                        if let Some(mut block) = taken {
                            block.x = origin.x + 24.0;
                            block.y = origin.y + 24.0;
                            self.canvas.push(*block);
                            self.selected = Some(self.canvas.len() - 1);
                        }
                        // 菜单保持打开：前置状态重置为当前，防重复入撤销栈
                        self.context_menu_pre = Some((
                            (self.canvas.clone(), self.variables.clone(),
                             self.modules.clone()),
                            serde_json::to_string(&self.canvas)
                                .unwrap_or_default()));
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
                            let list_now = if is_module { &self.modules }
                                           else { &self.variables };
                            let other = if is_module { &self.variables }
                                        else { &self.modules };
                            let valid = valid_ident(&new_name)
                                && !list_now.contains(&new_name)
                                && !other.contains(&new_name);
                            if !valid && new_name != old_name {
                                self.output.push(format!(
                                    "错误：重命名不合法或已存在：{new_name}").into());
                            } else if !new_name.is_empty()
                                && new_name != old_name {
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
                                self.output.push(format!("已重命名 {old_name} -> {new_name}").into());
                            }
                        }
                        self.rename_input.clear();
                    }
                    None => {}
                }
                // 属性框钳制在屏幕内：右键靠右/靠下时不溢出看不见
                {
                    let screen = ctx.screen_rect();
                    let size = area.response.rect.size();
                    menu_pos.x = menu_pos.x.clamp(screen.left(),
                        (screen.right() - size.x).max(screen.left()));
                    menu_pos.y = menu_pos.y.clamp(screen.top(),
                        (screen.bottom() - size.y).max(screen.top()));
                }
                if close {
                    self.context_menu = None;
                    self.context_menu_pre = None;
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
                            egui::Button::new(if en { "Undo" } else { "撤销" })).clicked() {
                            ws_action = Some(WsAction::Undo);
                            close = true;
                        }
                        if ui.add_enabled(!self.redo_stack.is_empty(),
                            egui::Button::new(if en { "Redo" } else { "重做" })).clicked() {
                            ws_action = Some(WsAction::Redo);
                            close = true;
                        }
                        ui.separator();
                        if ui.add_enabled(count > 0,
                            egui::Button::new(if en { "Clean up" } else { "整理积木" })).clicked() {
                            ws_action = Some(WsAction::CleanUp);
                            close = true;
                        }
                        if self.confirm_delete_all {
                            ui.label(egui::RichText::new(if en {
                                format!("Delete all {count} chains?")
                            } else {
                                format!("确定删除全部 {count} 条积木链？")
                            })
                                .color(egui::Color32::from_rgb(255, 59, 48)));
                            ui.horizontal(|ui| {
                                if ui.button(if en { "Delete" } else { "确定删除" }).clicked() {
                                    ws_action = Some(WsAction::DeleteAll);
                                    close = true;
                                }
                                if ui.button(if en { "Cancel" } else { "取消" }).clicked() {
                                    self.confirm_delete_all = false;
                                }
                            });
                        } else if ui.add_enabled(count > 0, egui::Button::new(
                            if en { format!("Delete all ({count})") }
                            else { format!("删除全部（{count} 条链）") })).clicked() {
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
                    self.output.push(format!("已删除全部 {count} 条积木链（可撤销）").into());
                }
                None => {}
            }
            if close {
                self.workspace_menu = None;
                self.confirm_delete_all = false;
            }
        }

        // AI 助手悬浮帮助：右下角按钮 + 聊天面板（类似网页悬浮客服）。
        // 默认关闭：只在模块面板手动开启后才显示按钮和面板。
        if self.ai_settings.assistant_on {
            let screen = ctx.screen_rect();
            let panel_w = (screen.width() - 36.0).clamp(280.0, 380.0);
            let chat_h = (screen.height() - 300.0).clamp(200.0, 420.0);
            // 按钮与面板拆成两个独立 Area：按钮固定尺寸锚定右下角永不位移；
            // 面板固定高度锚定按钮上方，展开/收起只做平滑上滑，不再因
            // Area 尺寸变化滞后一帧而弹跳。
            let anim = ctx.animate_bool(
                egui::Id::new("ai_assistant_anim"), self.show_ai_assistant);
            let panel_h = (screen.height() - 110.0).clamp(320.0, 620.0);
            let panel_rect = if self.show_ai_assistant || anim > 0.01 {
                Some(egui::Area::new(egui::Id::new("ai_assistant_panel"))
                    .order(egui::Order::Foreground)
                    .anchor(egui::Align2::RIGHT_BOTTOM,
                        egui::vec2(-18.0, -74.0 + (1.0 - anim) * 14.0))
                    .show(ctx, |ui| {
                        ui.set_width(panel_w);
                        egui::Frame::window(&ctx.style())
                            .inner_margin(egui::Margin::same(12.0))
                            .show(ui, |ui| {
                                ui.set_width(panel_w - 24.0);
                                egui::ScrollArea::vertical()
                                    .max_height(panel_h)
                                    .min_scrolled_height(panel_h)
                                    .show(ui, |ui| {
                                ui.set_width(panel_w - 40.0);
                                { // 聊天框常驻：未配置时快捷/发送禁用并有上方提示
                                ui.add_space(6.0);
                                egui::ScrollArea::vertical()
                                    .id_salt("ai_chat")
                                    .max_height(chat_h)
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        for (is_user, text)
                                            in self.ai_messages.clone() {
                                            let fill = if is_user {
                                                egui::Color32::from_rgba_unmultiplied(
                                                    10, 132, 255, 42)
                                            } else {
                                                ui.visuals().faint_bg_color
                                            };
                                            egui::Frame::none()
                                                .fill(fill)
                                                .rounding(10.0)
                                                .inner_margin(
                                                    egui::Margin::same(8.0))
                                                .show(ui, |ui| {
                                                    ui.set_width(
                                                        panel_w - 56.0);
                                                    ui.label(
                                                        egui::RichText::new(
                                                            if is_user {
                                                                "我"
                                                            } else { "AI" })
                                                        .size(11.0).strong()
                                                        .color(ui.visuals()
                                                            .weak_text_color()));
                                                    ui.label(&text);
                                                });
                                            ui.add_space(6.0);
                                        }
                                        if self.ai_rx.is_some() {
                                            ui.label(egui::RichText::new("AI 思考中...")
                                                .color(ui.visuals().weak_text_color()));
                                        }
                                    });
                                if !self.ai_last_usage.is_empty() {
                                    ui.label(egui::RichText::new(
                                        &self.ai_last_usage)
                                        .size(11.0)
                                        .color(ui.visuals()
                                            .weak_text_color()));
                                }
                                ui.add_space(6.0);
                                let resp = ui.add(
                                    egui::TextEdit::multiline(
                                        &mut self.ai_input)
                                    .desired_rows(2)
                                    .desired_width(panel_w - 24.0));
                                let ctrl_enter = resp.has_focus()
                                    && ui.input(|i| i.modifiers.ctrl
                                        && i.key_pressed(egui::Key::Enter));
                                ui.horizontal(|ui| {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(
                                            egui::Align::Center), |ui| {
                                        // 聊天发送不依赖模型配置：FAQ/终端输出本地匹配直答，
                                        // 未命中且未配置时 send_ai_message 会指引配置
                                        let can_send = self.ai_rx.is_none()
                                            && !self.ai_input.trim().is_empty();
                                        if ui.add_enabled(can_send,
                                                egui::Button::new("发送"))
                                            .clicked() || (ctrl_enter && can_send) {
                                            let prompt =
                                                std::mem::take(&mut self.ai_input);
                                            self.send_ai_message(prompt);
                                        }
                                    });
                                });
                                }
                                    });
                            });
                    }).response.rect)
            } else { None };
            let btn = egui::Area::new(egui::Id::new("ai_assistant_btn"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-18.0, -18.0))
                .show(ctx, |ui| {
                    let label = if self.show_ai_assistant {
                        "收起助手"
                    } else { "AI 助手" };
                    if ui.add_sized([104.0, 46.0],
                            egui::Button::new(label).rounding(23.0))
                        .clicked() {
                        self.show_ai_assistant = !self.show_ai_assistant;
                    }
                });
            let ai_rect = panel_rect
                .map(|r| r.union(btn.response.rect))
                .unwrap_or(btn.response.rect);
            self.ai_assistant_rect = Some(ai_rect);
            if self.show_ai_assistant
                && ctx.input(|i| i.pointer.primary_clicked()) {
                let press_out = ctx.input(|i| i.pointer.press_origin())
                    .map(|p| !ai_rect.contains(p))
                    .unwrap_or(false);
                let release_out = ctx.pointer_latest_pos()
                    .map(|p| !ai_rect.contains(p))
                    .unwrap_or(false);
                if press_out && release_out {
                    self.show_ai_assistant = false;
                }
            }
        } else {
            self.show_ai_assistant = false;
            self.ai_assistant_rect = None;
        }

        // 面板拖出生成：松手落在画布内才生成，面板内/画布外取消
        if self.flyout_drag.is_some() {
            let released = ctx.input(|i| i.pointer.primary_released());
            let pointer = ctx.pointer_latest_pos();
            if released {
                if let (Some((block, grab)), Some(p), Some(rect)) =
                    (self.flyout_drag.take(), pointer, self.canvas_rect) {
                    // 松手在删除区 = 取消生成，不在垃圾桶上生成积木
                    let trash = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - 77.0, rect.bottom() - 77.0),
                        egui::vec2(72.0, 72.0));
                    if rect.contains(p) && !trash.contains(p) {
                        let ghost_origin = p - grab * self.zoom;
                        let pos = (ghost_origin - rect.min - self.pan) / self.zoom;
                        self.snapshot();
                        let mut nb = block;
                        nb.x = pos.x;
                        nb.y = pos.y;
                        self.canvas.push(nb);
                        let idx = self.canvas.len() - 1;
                        // 面板拖出松手同样吸附（此前只落画布，拖出来吸不进去）
                        let mut targets = Vec::new();
                        for (j, head) in self.canvas.iter().enumerate() {
                            if j == idx { continue; }
                            collect_targets(head, egui::pos2(head.x, head.y),
                                            j, &mut Vec::new(), &mut targets);
                        }
                        let drag_pos = egui::pos2(
                            self.canvas[idx].x, self.canvas[idx].y);
                        let snap_t = find_snap_zoom(&targets,
                            &self.canvas[idx], drag_pos, self.zoom);
                        let flash_rect = snap_t.as_ref().map(|t|
                            snap_landing_rect_target(t, &self.canvas[idx],
                                drag_pos));
                        match snap_t.and_then(|t|
                                apply_snap(&mut self.canvas, idx, &t)) {
                            Some(t) => {
                                self.snap_flash_rect = flash_rect;
                                self.snap_hint_spring.target = 0.0;
                                self.selected = Some(t);
                                self.snap_chain = Some(t);
                                self.snap_scale.value = 1.0;
                                self.snap_scale.velocity = 1.35;
                                self.snap_scale.target = 1.0;
                                self.snap_flash = 1.0;
                            }
                            None => self.selected = Some(idx),
                        }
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
                // 面板拖出接近槽位同样提示：影子/高亮在拖影之下
                let mut hint_shown = false;
                if let Some(rect) = self.canvas_rect {
                    if rect.contains(p) {
                        let ghost_origin = p - grab * self.zoom;
                        let pos = (ghost_origin - rect.min - self.pan)
                            / self.zoom;
                        let mut targets = Vec::new();
                        for (j, head) in self.canvas.iter().enumerate() {
                            collect_targets(head, egui::pos2(head.x, head.y),
                                            j, &mut Vec::new(), &mut targets);
                        }
                        if let Some(hint) = snap_candidate(&targets, &block,
                                pos.to_pos2(), self.zoom, 1.6) {
                            self.snap_hint_spring.target = 1.0;
                            draw_snap_hint(&painter, &hint, &block,
                                pos.to_pos2(), rect.min + self.pan, self.zoom,
                                self.snap_hint_spring.value,
                                ctx.input(|i| i.time));
                            hint_shown = true;
                        }
                    }
                }
                if !hint_shown { self.snap_hint_spring.target = 0.0; }
                draw_block(ctx, &mut self.tex_cache, &painter, &block,
                    p - grab * self.zoom, self.zoom);
                ctx.request_repaint();
            }
        }
        // 试运行交互输入弹窗：置顶居中，确定/回车继续，取消停止
        if let Some(prompt) = self.trial_prompt.clone() {
            let mut reply: Option<Option<String>> = None;
            egui::Window::new(if en { "Input" } else { "输入" })
                .order(egui::Order::Foreground)
                .collapsible(false).resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_min_width(320.0);
                    ui.label(if prompt.trim().is_empty() {
                        if en { "Please enter:" } else { "请输入：" }
                    } else { prompt.trim() });
                    let resp = ui.add(egui::TextEdit::singleline(
                        &mut self.trial_input_text)
                        .desired_width(320.0)
                        .hint_text(if en { "Type here" } else { "在此输入" }));
                    if self.trial_input_focus {
                        resp.request_focus();
                        self.trial_input_focus = false;
                    }
                    if resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        reply = Some(Some(self.trial_input_text.clone()));
                    }
                    ui.horizontal(|ui| {
                        if ui.button(if en { "OK" } else { "确定" })
                            .clicked() {
                            reply = Some(Some(
                                self.trial_input_text.clone()));
                        }
                        if ui.button(if en { "Cancel" } else { "取消" })
                            .clicked() {
                            reply = Some(None);
                        }
                    });
                });
            if let Some(text) = reply { self.trial_input_reply(text); }
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1320.0, 820.0])
            .with_icon(std::sync::Arc::new(egui::IconData {
                rgba: include_bytes!("../assets/icon-64.rgba").to_vec(),
                width: 64,
                height: 64,
            }))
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
    fn trash_triangle_fast_drag() {
        let trash = egui::Rect::from_min_size(
            egui::pos2(900.0, 600.0), egui::vec2(54.0, 54.0));
        // 慢速：无三角扩展，默认判定由显示 54 扩大为 72（每边 +9）
        let slow = egui::vec2(300.0, 200.0);
        assert!(trash_triangle(egui::pos2(800.0, 550.0), trash, slow).is_none());
        // 判定看积木本体不看鼠标：积木没碰到桶不删，碰到删
        let blk = |x: f32, y: f32| egui::Rect::from_min_size(
            egui::pos2(x, y), egui::vec2(120.0, 44.0));
        assert!(!block_in_trash_zone(blk(700.0, 600.0), trash, slow));
        assert!(block_in_trash_zone(blk(850.0, 605.0), trash, slow));
        assert!(block_in_trash_zone(blk(900.0, 600.0), trash, slow));
        assert!(!block_in_trash_zone(blk(900.0, 700.0), trash, slow));
        // 快速朝向垃圾桶：欠冲与过冲都在三角区内（以积木中心为准）
        let fast = egui::vec2(1600.0, 0.0);
        assert!(block_in_trash_zone(blk(765.0, 605.0), trash, fast));
        assert!(block_in_trash_zone(blk(930.0, 605.0), trash, fast));
        // 快速但方向不对准（横向偏差大）：无扩展
        assert!(trash_triangle(egui::pos2(800.0, 300.0), trash, fast).is_none());
        // 快速远离垃圾桶：无扩展
        assert!(trash_triangle(egui::pos2(800.0, 627.0), trash,
                               egui::vec2(-1600.0, 0.0)).is_none());
        // 属性框嵌入显示名
        let var = Block::var_block("var_get", "变量 A".into(),
                                   [255, 55, 95], "", "A");
        assert_eq!(var.embedded_name(), "变量 A");
        let num = Block::new("math_number", "数字", [48, 209, 88], "50");
        assert_eq!(num.embedded_name(), "50");
    }

    #[test]
    fn empty_slots_uniform() {
        for (kind, label) in [("if", "如果"), ("while", "重复执行直到"),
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
        assert!(version_newer("v0.36", "0.33"));
        assert!(version_newer("v1.0", "0.32"));
        assert!(!version_newer("v0.32", "0.32"));
        assert!(!version_newer("v0.31", "0.32"));
        // C形空块自适应紧凑：空腔/底栏收缩，宽度只跟头部走
        let if_b = Block::new("if", "如果", [255,159,10], "");
        assert_eq!(if_b.height(), BLOCK_H + EMPTY_BODY_H + BOTTOM_BAR);
        assert!(if_b.width() <= 160.0, "空如果宽 {}", if_b.width());
        assert_eq!(if_b.slot_w(), 52.0); // 条件六边形槽
        let if_else = Block::new("if_else", "如果否则", [255,159,10], "");
        assert_eq!(if_else.height(),
                   BLOCK_H + EMPTY_BODY_H + ELSE_BAR + EMPTY_BODY_H + BOTTOM_BAR);
        assert!(if_else.width() <= 160.0);
        // 放入积木才撑开：腔高/宽随内容增长
        let mut filled = if_b.clone();
        filled.body = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "")));
        assert!(filled.height() > if_b.height());
        assert!(filled.width() >= if_b.width());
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
        // 学生化标签：如果【】那么 / 重复执行【】次 / 重复执行直到【】
        let if_b = Block::new("if", "如果", [255,159,10], "");
        assert_eq!(if_b.prefix_label(), "如果");
        assert_eq!(if_b.suffix(), "那么");
        let repeat = Block::new("repeat", "重复执行", [94,92,230], "");
        assert_eq!(repeat.prefix_label(), "重复执行");
        assert_eq!(repeat.suffix(), "次");
        let wh = Block::new("while", "重复执行直到", [94,92,230], "");
        assert_eq!(wh.prefix_label(), "重复执行直到");
        assert_eq!(wh.suffix(), "");
        // 重复执行直到【条件】（kind=while 兼容旧存档）：C形、条件六边形槽、while not 代码、真停止
        let mut ru = Block::new("while", "重复执行直到", [94,92,230], "A >= 3");
        assert_eq!(ru.prefix_label(), "重复执行直到");
        assert!(matches!(ru.shape(), Shape::CBlock) && ru.is_condition_slot());
        ru.body = Some(Box::new(
            Block::new("var_change", "A 增加", [255,55,95], "1")));
        assert!(ru.code(0).starts_with("while not (A >= 3):"));
        let mut set_a = Block::new("var_set", "设 A 为", [255,55,95], "0");
        set_a.next = Some(Box::new(ru));
        let (vars, out) = run_block(&set_a);
        assert!(out.is_empty(), "直到条件真应停止: {out:?}");
        assert_eq!(vars.get("A"), Some(&Value::Num(3.0)));
        let empty_ru = Block::new("while", "重复执行直到", [94,92,230], "");
        let (_, out) = run_block(&empty_ru);
        assert!(out.iter().any(|l| l.contains("重复执行直到条件")), "{out:?}");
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

    #[test]
    fn block_search_matching() {
        let if_b = Block::new("if", "如果", [255,159,10], "");
        assert!(block_matches_search("如果", "逻辑", "条件判断", &if_b));
        assert!(block_matches_search("条件", "逻辑", "条件判断", &if_b));
        assert!(block_matches_search("逻辑 如果", "逻辑", "条件判断", &if_b));
        assert!(!block_matches_search("循环", "逻辑", "条件判断", &if_b));
        let cmp = Block::new("compare", "比较", [48,209,88], "<");
        assert!(block_matches_search("大于", "数学", "数值与比较", &cmp));
        let var_b = variable_blocks("speed")[0].clone();
        assert!(block_matches_search("speed", "变量", "变量", &var_b));
        assert!(block_matches_search("变量", "变量", "变量", &var_b));
    }

    #[test]
    fn flyout_long_block_truncation() {
        assert!(flyout_truncated(300.0, 212.0));
        assert!(!flyout_truncated(212.0, 212.0));
        assert!(!flyout_truncated(120.0, 212.0));
    }

    #[test]
    fn extension_system() {
        // 开发板六卡（未开通）+ 已开通功能示例九个，id 唯一
        let exts = builtin_extensions();
        assert_eq!(exts.len(), 15);
        let ids: Vec<&str> = exts.iter().map(|e| e.id.as_str()).collect();
        for id in ["board_openmv", "board_k230", "board_esp32",
                   "board_arduino", "board_pico", "board_smart_car",
                   "smart_car", "sensors", "servo", "led", "buzzer",
                   "motor", "display", "joystick", "wifi"] {
            assert!(ids.contains(&id), "缺扩展 {id}");
        }
        // 开发板未开通：无积木、不可启用；示例已开通
        for ext in &exts {
            if ext.id.starts_with("board_") {
                assert!(!ext.available && ext.block_count() == 0,
                        "开发板 {} 应未开通且无积木", ext.id);
            } else {
                assert!(ext.available, "示例 {} 应已开通", ext.id);
            }
        }
        let openmv = exts.iter().find(|e| e.id == "board_openmv").unwrap();
        assert!(extension_matches(openmv, "OpenMV", "未开通", &[], &[], &[]));
        assert!(extension_matches(openmv, "视觉", "全部", &[], &[], &[]));
        assert!(!extension_matches(openmv, "", "已启用", &[], &[],
                                   &["board_openmv".into()]));
        for ext in &exts {
            assert!(!ext.category.is_empty() && !ext.icon.is_empty(),
                    "扩展 {} 缺分类/图标", ext.id);
        }
        // 扩展库搜索/筛选/收藏/最近
        let led = exts.iter().find(|e| e.id == "led").unwrap();
        assert!(extension_matches(led, "灯", "全部", &[], &[], &[]));
        assert!(extension_matches(led, "闪烁", "声光显示", &[], &[], &[]));
        assert!(!extension_matches(led, "音乐", "全部", &[], &[], &[]));
        assert!(extension_matches(led, "", "收藏",
                                  &["led".into()], &[], &[]));
        assert!(!extension_matches(led, "", "收藏", &[], &[], &[]));
        let mut recent = vec!["servo".to_string()];
        push_recent(&mut recent, "led");
        push_recent(&mut recent, "servo");
        assert_eq!(recent, vec!["servo".to_string(), "led".to_string()]);
        // 文本参数代码自动加引号；新扩展模拟值/布尔形状
        let show = Block::new("ext_display_text", "屏幕显示文本",
                              [0,150,136], "你好");
        assert_eq!(show.code(0), "display.show_text(\"你好\")\n");
        let wifi = Block::new("ext_wifi_connected", "WiFi已连接",
                              [33,150,243], "");
        assert!(wifi.is_bool_expr());
        let joy_x = Block::new("ext_joy_x", "摇杆X轴", [255,87,34], "");
        let mut vars0 = HashMap::new();
        let mut out0 = Vec::new();
        assert_eq!(joy_x.eval_expr(&mut vars0, &mut out0,
                                   &HashMap::new(), 0),
                   Ok(Value::Num(0.0)));
        let mut kinds = Vec::new();
        for ext in exts.iter().filter(|e| e.available) {
            assert!(ext.block_count() > 0);
            let cat = ext.to_category();
            assert_eq!(cat.name, ext.name);
            assert_eq!(cat.colour, ext.colour);
            for sec in &ext.sections {
                for b in &sec.blocks {
                    assert!(!kinds.contains(&b.kind), "kind 重复 {}", b.kind);
                    kinds.push(b.kind.clone());
                    // 注册表可查且回填所属扩展
                    let def = ext_block_def(&b.kind).unwrap();
                    assert_eq!(def.extension_id, ext.id);
                }
            }
        }
        // 语句块：形状/参数/代码模板
        let fwd = Block::new("ext_car_forward", "小车前进 速度", [231,76,60], "50");
        assert_eq!(fwd.shape(), Shape::Statement);
        assert!(fwd.has_param());
        assert_eq!(fwd.code(0), "car.forward(50)\n");
        let stop = Block::new("ext_car_stop", "小车停止", [231,76,60], "");
        assert!(!stop.has_param());
        assert_eq!(stop.code(0), "car.stop()\n");
        // 传感器表达式：模拟值 + 代码生成；按键为布尔六边形
        let ultra = Block::new("ext_sensor_ultrasonic", "超声波距离", [0,172,193], "");
        assert_eq!(ultra.shape(), Shape::Expr);
        assert_eq!(ultra.expr_code(), "ultrasonic.distance_cm()");
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        assert_eq!(ultra.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(30.0)));
        let btn = Block::new("ext_sensor_button", "按键按下", [0,172,193], "");
        assert!(btn.is_bool_expr());
        assert_eq!(btn.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Bool(false)));
        // 画布残留收集（停用报错依据）
        let mut chain = fwd.clone();
        chain.next = Some(Box::new(stop.clone()));
        assert_eq!(ext_kinds_in_canvas(&[chain]),
                   vec!["ext_car_forward".to_string(),
                        "ext_car_stop".to_string()]);
        // 扩展定义可 JSON 往返（外部扩展接口）
        let json = serde_json::to_string(&exts[0]).unwrap();
        let back: Extension = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, "board_openmv");
        assert!(!back.available);
        assert_eq!(back.block_count(), exts[0].block_count());
        // 旧 JSON 无 available 字段默认已开通（兼容）
        let old: Extension = serde_json::from_str(
            r#"{"id":"x","name":"旧","colour":[1,2,3],"sections":[]}"#).unwrap();
        assert!(old.available);
    }


    #[test]
    fn output_error_lines_marked_red() {
        // 内部报错自动识别标红
        assert!(OutputLine::new("错误：空值：输出框没有填".into()).error);
        assert!(OutputLine::new("执行失败：找不到命令".into()).error);
        assert!(OutputLine::new("Error: boom".into()).error);
        // 正常输出/提示不标，渲染保持默认色
        assert!(!OutputLine::new("42".into()).error);
        assert!(!OutputLine::new("提示：没有程序开始帽子块".into()).error);
        assert!(!OutputLine::new("> dir".into()).error);
        assert!(!OutputLine::new("已保存：a.rblocks".into()).error);
        // 终端 stderr 不看文本长相，强制标红
        assert!(OutputLine::error("'foo' 不是内部或外部命令".into()).error);
        assert!(OutputLine::error("Traceback (most recent call last):".into())
            .error);
    }

    #[test]
    fn serial_disconnect_detection() {
        // 已连接端口还在枚举里 = 未断开；拔掉后枚举消失 = 断开
        let ports = vec!["COM3".to_string(), "COM5".to_string()];
        assert!(serial_port_present(&ports, "COM3"));
        assert!(!serial_port_present(&ports, "COM4"));
        assert!(!serial_port_present(&[], "COM3"));
        assert!(!serial_port_present(&ports, ""));
        // 读超时/无数据不算断开，设备移除类错误才算
        assert!(serial_read_is_timeout(std::io::ErrorKind::TimedOut));
        assert!(serial_read_is_timeout(std::io::ErrorKind::WouldBlock));
        assert!(!serial_read_is_timeout(std::io::ErrorKind::BrokenPipe));
        assert!(!serial_read_is_timeout(std::io::ErrorKind::NotFound));
        // 波特率子菜单安全三角：斜向移往子菜单途中不收起，远离则不在
        let submenu = egui::Rect::from_min_size(
            egui::pos2(300.0, 100.0), egui::vec2(118.0, 160.0));
        let apex = egui::pos2(220.0, 110.0); // 指针在波特率行上的位置
        assert!(baud_safe_triangle_contains(
            egui::pos2(270.0, 180.0), apex, submenu, false),
            "斜向途中应在安全三角内");
        assert!(!baud_safe_triangle_contains(
            egui::pos2(270.0, 320.0), apex, submenu, false),
            "远离下方不应在安全三角内");
        assert!(!baud_safe_triangle_contains(
            egui::pos2(180.0, 110.0), apex, submenu, false),
            "反方向不应在安全三角内");
        // 子菜单翻到左侧展开时底边取右边缘
        let left_sub = egui::Rect::from_min_size(
            egui::pos2(80.0, 100.0), egui::vec2(118.0, 160.0));
        assert!(baud_safe_triangle_contains(
            egui::pos2(210.0, 180.0), egui::pos2(240.0, 110.0),
            left_sub, true));
    }

    #[test]
    fn serial_monitor_copy_and_wrapping() {
        // 一行拆两包不提前断行；半行显示在整段文本末尾可复制
        let (mut log, mut partial, mut pending, mut skip) =
            (Vec::new(), String::new(), Vec::new(), false);
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, b"temp=2");
        assert!(log.is_empty());
        assert_eq!(serial_log_text(&log, &partial), "temp=2");
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, b"5.5\r\n\r\nnext\n");
        // \r\n 只换一次行，中间空行保留
        assert_eq!(log, vec!["temp=25.5", "", "next"]);
        assert_eq!(serial_log_text(&log, &partial),
                   "temp=25.5\n\nnext");
        // \r 与 \n 分属两包也不多空行；单独 \r 也换行
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, b"a\r");
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, b"\nb\rc\n");
        assert_eq!(&log[3..], ["a", "b", "c"]);
        // 多字节中文跨包截断不乱码
        let zh = "温度".as_bytes();
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &zh[..2]);
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &zh[2..]);
        assert_eq!(partial, "温度");
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, b"\n");
        assert_eq!(log.last().unwrap(), "温度");
    }

    #[test]
    fn serial_monitor_panel_resize_like_module_panel() {
        // 与模块面板同一套：八向缩放、边框跟鼠标、最小尺寸钳制
        // （串口监视最小 340x280，默认外框 420x380）
        let rect = egui::Rect::from_min_size(
            egui::pos2(100.0, 100.0), egui::vec2(420.0, 380.0));
        let min = egui::vec2(340.0, 280.0);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(516.0, 300.0), rect), 2);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(300.0, 476.0), rect), 8);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(516.0, 476.0), rect), 10);
        // 右/下放大：边框 = 起始边 + 位移，左上不动
        let r = panel_resized_rect(rect, 10, egui::vec2(120.0, 90.0), min);
        assert_eq!(r, egui::Rect::from_min_size(
            rect.min, egui::vec2(540.0, 470.0)));
        // 左/上缩小同步移左上，右下不动
        let r = panel_resized_rect(rect, 5, egui::vec2(40.0, 30.0), min);
        assert_eq!((r.min, r.max),
                   (egui::pos2(140.0, 130.0), rect.max));
        // 缩过头钳到最小尺寸，不反转不消失
        let r = panel_resized_rect(rect, 10,
            egui::vec2(-5000.0, -5000.0), min);
        assert_eq!(r.size(), min);
        let r = panel_resized_rect(rect, 5,
            egui::vec2(5000.0, 5000.0), min);
        assert_eq!(r.size(), min);
        assert_eq!(r.max, rect.max);
        // 外框/fixed_size 口径校准同模块面板：实际外框 = 目标外框，
        // 内容填满后日志区与常显滑动条贴右缘随外框缩放
        let chrome = ext_panel_measure_chrome(
            egui::vec2(436.0, 408.0), egui::vec2(420.0, 380.0));
        assert_eq!(ext_panel_fixed_size(rect.size(), chrome) + chrome,
                   rect.size());
        // 标题栏/状态行可拖，日志文本区不抢拖动（拖选复制优先），
        // 右缘缩放带不抢拖动
        let blank = vec![egui::Rect::from_min_size(
            egui::pos2(110.0, 140.0), egui::vec2(200.0, 18.0))];
        assert!(ext_panel_drag_zone(egui::pos2(200.0, 115.0), rect, &blank));
        assert!(ext_panel_drag_zone(egui::pos2(200.0, 149.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(300.0, 300.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(516.0, 115.0), rect, &blank));
    }

    #[test]
    fn hardware_generic_blocks() {
        // 硬件分类：通用基础齐全（引脚/串口/I2C/SPI/延时/中断/定时器），
        // 默认参数为空（填值才有效，不预填假值）
        let cats = categories();
        let hw = &cats[0];
        assert_eq!(hw.name, "硬件");
        let kinds: Vec<&str> = hw.sections.iter()
            .flat_map(|sec| sec.blocks.iter().map(|b| b.kind.as_str()))
            .collect();
        for kind in ["hw_pin_mode", "hw_digital_write", "hw_pin_toggle",
                     "hw_digital_read", "hw_analog_read", "hw_pwm_write",
                     "hw_pwm_frequency", "hw_serial_init", "hw_serial_write",
                     "hw_serial_available", "hw_serial_read", "hw_i2c_init",
                     "hw_i2c_write", "hw_i2c_read", "hw_i2c_scan",
                     "hw_spi_init", "hw_spi_write", "hw_spi_transfer",
                     "hw_delay_ms", "hw_delay_us", "hw_millis", "hw_micros",
                     "hw_timer_start", "hw_timer_stop", "hw_timer_read",
                     "hw_interrupt_enable", "hw_interrupt_disable",
                     "hw_interrupt_triggered", "hw_interrupt_clear"] {
            assert!(kinds.contains(&kind), "硬件分类缺 {kind}");
        }
        for sec in &hw.sections {
            for b in &sec.blocks {
                assert!(b.value.is_empty() && b.left_text.is_empty(),
                        "{} 默认参数应为空", b.kind);
                assert!(b.hw_spec().is_some());
            }
        }
        // 形状：读数为表达式（数字读/中断为布尔六边形），其余为语句
        let mut read = Block::new("hw_digital_read", "数字读 引脚",
                                  [10,132,255], "");
        read.left_text = "13".into();
        assert_eq!(read.shape(), Shape::Expr);
        assert!(read.is_bool_expr() && read.is_unary_expr());
        assert_eq!(read.expr_code(), "hw.digital_read(13)");
        // 代码生成：hw.* 通用接口占位，模式/电平归一化
        let mode = Block::new("hw_pin_mode", "设置引脚模式 引脚,模式",
                              [10,132,255], "13, 输出");
        assert_eq!(mode.code(0), "hw.pin_mode(13, \"output\")\n");
        let write = Block::new("hw_digital_write", "数字写 引脚,电平",
                               [10,132,255], "13, 高");
        assert_eq!(write.code(0), "hw.digital_write(13, 1)\n");
        let serial = Block::new("hw_serial_write", "串口发送 端口,数据",
                                [10,132,255], "0, hello");
        assert_eq!(serial.code(0), "hw.serial_write(0, \"hello\")\n");
        let i2c = Block::new("hw_i2c_write", "I2C写寄存器 总线,地址,寄存器,值",
                             [10,132,255], "0, 0x3C, 0, 255");
        assert_eq!(i2c.code(0), "hw.i2c_write(0, 0x3C, 0, 255)\n");
        // 试运行模拟状态：写高电平后数字读为真；串口队列/I2C 寄存器回读
        let mut chain = mode.clone();
        let mut print = Block::new("text_print", "输出", [255,159,10], "");
        print.input = Some(Box::new(read.clone()));
        let mut w = write.clone();
        w.next = Some(Box::new(print));
        chain.next = Some(Box::new(w));
        let (_, out) = run_block(&chain);
        assert_eq!(out, vec!["True".to_string()], "{out:?}");
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        let sw = Block::new("hw_serial_write", "串口发送 端口,数据",
                            [10,132,255], "0, abc");
        sw.run(&mut vars, &mut out, &modules, 0, 0, 0);
        let mut avail = Block::new("hw_serial_available",
                                   "串口可用字节 端口", [10,132,255], "");
        avail.left_text = "0".into();
        assert_eq!(avail.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(3.0)));
        i2c.run(&mut vars, &mut out, &modules, 0, 0, 0);
        let mut i2c_read = Block::new("hw_i2c_read",
                                      "I2C读寄存器 总线,地址,寄存器",
                                      [10,132,255], "");
        i2c_read.left_text = "0, 0x3C, 0".into();
        assert_eq!(i2c_read.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(255.0)));
        // 空值/参数个数/范围真报错，不装样子
        let empty = Block::new("hw_pin_mode", "设置引脚模式 引脚,模式",
                               [10,132,255], "");
        let (_, out) = run_block(&empty);
        assert!(out.iter().any(|l| l.contains("参数应为 2 个")), "{out:?}");
        let bad_pwm = Block::new("hw_pwm_write", "PWM输出 引脚,占空比",
                                 [10,132,255], "9, 150");
        let (_, out) = run_block(&bad_pwm);
        assert!(out.iter().any(|l| l.contains("占空比")), "{out:?}");
        assert!(block_has_hw(&chain));
        assert!(block_matches_search("引脚 高电平", "硬件", "引脚", &write));
    }

    #[test]
    fn ext_panel_drag_follows_mouse() {
        let rect = egui::Rect::from_min_size(
            egui::pos2(100.0, 100.0), egui::vec2(820.0, 700.0));
        let blank = vec![egui::Rect::from_min_size(
            egui::pos2(110.0, 140.0), egui::vec2(800.0, 18.0))];
        // 标题栏可拖，关闭按钮区不拖
        assert!(ext_panel_drag_zone(egui::pos2(300.0, 115.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(900.0, 115.0), rect, &blank));
        // 空白拖动条可拖，列表控件区不拖，面板外不拖
        assert!(ext_panel_drag_zone(egui::pos2(400.0, 149.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(400.0, 400.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(50.0, 115.0), rect, &blank));
        // 绝对抓取偏移：指针移到哪面板左上跟到哪，无增量丢失
        let grab = egui::pos2(300.0, 115.0) - rect.min;
        let screen = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0), egui::vec2(1600.0, 1000.0));
        assert_eq!(clamp_ext_panel_pos(
            egui::pos2(700.0, 500.0) - grab, rect.size(), screen),
            egui::pos2(500.0, 485.0));
        // 拖出屏幕钳制，标题栏可抓回
        let clamped = clamp_ext_panel_pos(
            egui::pos2(-5000.0, -5000.0), rect.size(), screen);
        assert!(clamped.x >= screen.left() - rect.width() + 90.0);
        assert_eq!(clamped.y, screen.top());
        // 八向缩放判定：四边四角，内部与远处无
        assert_eq!(ext_panel_resize_dirs(egui::pos2(104.0, 400.0), rect), 1);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(916.0, 400.0), rect), 2);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(400.0, 104.0), rect), 4);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(400.0, 796.0), rect), 8);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(104.0, 104.0), rect), 5);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(916.0, 796.0), rect), 10);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(400.0, 400.0), rect), 0);
        // 左/上缩放同步移左上，右/下只改尺寸，最小尺寸钳制
        let r = ext_panel_resized_rect(rect, 1, egui::vec2(-60.0, 0.0));
        assert_eq!((r.left(), r.width()), (40.0, 880.0));
        let r = ext_panel_resized_rect(rect, 4, egui::vec2(0.0, 50.0));
        assert_eq!((r.top(), r.height()), (150.0, 650.0));
        let r = ext_panel_resized_rect(rect, 10,
            egui::vec2(-5000.0, -5000.0));
        assert_eq!(r.size(), egui::vec2(560.0, 420.0));
        // 往下拉边框跟鼠标：面板已接近屏高也不被屏幕封顶卡住，
        // 下边 = 起始下边 + 位移（抓取偏移恒定）
        let r = ext_panel_resized_rect(rect, 8, egui::vec2(0.0, 400.0));
        assert_eq!(r.bottom(), rect.bottom() + 400.0);
        assert_eq!(r.top(), rect.top());
        // 外框/fixed_size 口径校准：fixed = 外框 - 实测 chrome，
        // 实际外框 = fixed + chrome = 目标外框
        let chrome = ext_panel_measure_chrome(
            egui::vec2(836.0, 728.0), egui::vec2(820.0, 700.0));
        assert_eq!(chrome, egui::vec2(16.0, 28.0));
        assert_eq!(ext_panel_fixed_size(rect.size(), chrome) + chrome,
                   rect.size());
        // 缩放带不抢拖动：左缘/顶缘按下是缩放不是拖动
        assert!(!ext_panel_drag_zone(egui::pos2(104.0, 115.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(300.0, 104.0), rect, &blank));
    }

    #[test]
    fn module_panel_ai_and_code_reverse() {
        // AI 生成校验：围栏 JSON 可解析，available 强制 true
        let existing = builtin_extensions();
        let ai_json = "```json\n{\"id\":\"ai_test_board\",\"name\":\"测试板\",\
            \"colour\":[1,2,3],\"sections\":[{\"title\":\"控制\",\"blocks\":[\
            {\"kind\":\"ext_ai_test_run\",\"label\":\"运行 速度\",\
             \"has_param\":true,\"code\":\"board.run({param})\"},\
            {\"kind\":\"ext_ai_test_dist\",\"label\":\"距离\",\
             \"has_param\":false,\"expr\":true,\
             \"code\":\"board.distance()\",\"sim\":42.0}]}]}\n```";
        let parsed = parse_ai_extension(ai_json, &existing).unwrap();
        assert!(parsed.available);
        assert_eq!(parsed.block_count(), 2);
        assert_eq!(parsed.category, "AI生成");
        // kind 无 ext_ 前缀 / 与已有重复 / 表达式缺 sim 都拒绝
        let bad_kind = ai_json.replace("ext_ai_test_run", "run_fast");
        assert!(parse_ai_extension(&bad_kind, &existing)
            .unwrap_err().contains("ext_"));
        let dup = ai_json.replace("ext_ai_test_run", "ext_car_forward");
        assert!(parse_ai_extension(&dup, &existing)
            .unwrap_err().contains("重复"));
        let no_sim = ai_json.replace(",\"sim\":42.0", "");
        assert!(parse_ai_extension(&no_sim, &existing)
            .unwrap_err().contains("sim"));
        assert!(parse_ai_extension("没有 json", &existing).is_err());
        // 动态注册：注册后注册表与全部扩展立即可查，无需重启
        register_extension(&parsed);
        assert_eq!(ext_block_def("ext_ai_test_run").unwrap()
            .extension_id, "ai_test_board");
        assert!(all_extensions().iter()
            .any(|e| e.id == "ai_test_board"));
        // 代码反向：赋值/for range/if-else/print 真解析真运行
        let (chain, vars, modules) = parse_python_to_blocks(
            "total = 0\nfor i in range(3):\n    total += i\n\
             if total >= 3:\n    print(total)\nelse:\n    print(\"small\")\n")
            .unwrap();
        assert!(vars.contains(&"total".to_string()));
        assert!(vars.contains(&"i".to_string()));
        assert!(modules.is_empty());
        assert_eq!(chain.kind, "var_set");
        let code = chain.code(0);
        assert!(code.contains("total = 0"), "{code}");
        assert!(code.contains("for i in range(0, (3 - 1) + 1):"), "{code}");
        assert!(code.contains("if total >= 3:"), "{code}");
        let mut run_vars = HashMap::new();
        let mut out = Vec::new();
        chain.run(&mut run_vars, &mut out, &HashMap::new(), 0, 0, 0);
        assert_eq!(out, vec!["3".to_string()]);
        // def/return/调用
        let (chain2, _, modules2) = parse_python_to_blocks(
            "def double(x):\n    return x * 2\nprint(double(21))\n")
            .unwrap();
        assert_eq!(modules2, vec!["double".to_string()]);
        let mut map = HashMap::new();
        collect_modules(&chain2, &mut map);
        let mut out2 = Vec::new();
        chain2.run(&mut HashMap::new(), &mut out2, &map, 0, 0, 0);
        assert_eq!(out2, vec!["42".to_string()]);
        // while -> 重复执行直到（条件取非）真运行
        let (chain3, _, _) = parse_python_to_blocks(
            "n = 0\nwhile n < 3:\n    n += 1\nprint(n)\n").unwrap();
        let mut out3 = Vec::new();
        chain3.run(&mut HashMap::new(), &mut out3, &HashMap::new(), 0, 0, 0);
        assert_eq!(out3, vec!["3".to_string()]);
        // 超出范围：报行号、全有或全无
        let err = parse_python_to_blocks("import unknown_lib_xyz\nprint(1)\n")
            .unwrap_err();
        assert!(err.contains("第 1 行"), "{err}");
        // 多参数 print / 字典 / 下标赋值 / 推导 / enumerate 真运行
        let (chain_p, _, _) = parse_python_to_blocks(
            "print(1, 2)\n").unwrap();
        let mut out_p = Vec::new();
        chain_p.run(&mut HashMap::new(), &mut out_p, &HashMap::new(), 0, 0, 0);
        assert_eq!(out_p, vec!["1 2".to_string()]);
        assert!(parse_python_to_blocks("").is_err());
        let (chain_d, _, _) = parse_python_to_blocks(
            "d = {\"a\": 1}\nd[\"b\"] = 2\nprint(d[\"a\"] + d.get(\"b\"))\n")
            .unwrap();
        let mut out_d = Vec::new();
        chain_d.run(&mut HashMap::new(), &mut out_d, &HashMap::new(), 0, 0, 0);
        assert_eq!(out_d, vec!["3".to_string()]);
        // 复杂素数筛：切片赋值/幂/整除/推导/enumerate/多参数 print
        let sieve_code = "def primes(limit):\n    sieve = [True] * (limit + 1)\n    sieve[0:2] = [False, False]\n    for i in range(2, int(limit ** 0.5) + 1):\n        if sieve[i]:\n            step = i\n            start = i * i\n            sieve[start:limit + 1:step] = [False] * ((limit - start) // step + 1)\n    return [i for i, ok in enumerate(sieve) if ok]\n\nresult = primes(50)\nprint(result)\nprint(\"count:\", len(result))\n";
        let (chain_s, _, _) = parse_python_to_blocks(sieve_code).unwrap();
        let mut map_s = HashMap::new();
        collect_modules(&chain_s, &mut map_s);
        let mut out_s = Vec::new();
        chain_s.run(&mut HashMap::new(), &mut out_s, &map_s, 0, 0, 0);
        assert_eq!(out_s, vec![
            "[2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47]"
                .to_string(),
            "count: 15".to_string()]);
        // 冒泡排序：下标赋值/读取 arr[j+1]/len/嵌套循环/交换
        let bubble_code = "def bubble_sort(arr):\n    n = len(arr)\n    for i in range(n):\n        for j in range(0, n - i - 1):\n            if arr[j] > arr[j + 1]:\n                arr[j], arr[j + 1] = arr[j + 1], arr[j]\n    return arr\n\nprint(bubble_sort([5, 2, 9, 1, 7]))\n";
        let (chain_b, _, _) = parse_python_to_blocks(bubble_code).unwrap();
        let mut map_b = HashMap::new();
        collect_modules(&chain_b, &mut map_b);
        let mut out_b = Vec::new();
        chain_b.run(&mut HashMap::new(), &mut out_b, &map_b, 0, 0, 0);
        assert_eq!(out_b, vec!["[1, 2, 5, 7, 9]".to_string()]);
        // 快速排序：arr[0] 赋值/arr[1:] 切片推导/递归调用/列表拼接 return
        let quick_code = "def quick_sort(arr):\n    if len(arr) <= 1:\n        return arr\n    pivot = arr[0]\n    left = [x for x in arr[1:] if x < pivot]\n    right = [x for x in arr[1:] if x >= pivot]\n    return quick_sort(left) + [pivot] + quick_sort(right)\n\ndata = [38, 27, 43, 3, 9, 82, 10]\nprint(quick_sort(data))\n";
        let (chain_q, _, _) = parse_python_to_blocks(quick_code).unwrap();
        let mut map_q = HashMap::new();
        collect_modules(&chain_q, &mut map_q);
        let mut out_q = Vec::new();
        chain_q.run(&mut HashMap::new(), &mut out_q, &map_q, 0, 0, 0);
        assert_eq!(out_q, vec!["[3, 9, 10, 27, 38, 43, 82]".to_string()]);
        // 下标读取全面位置：嵌套下标/负下标/return 下标/推导内下标
        let (chain_i, _, _) = parse_python_to_blocks(
            "grid = [[1, 2], [3, 4]]\nprint(grid[1][0] + grid[-1][-1])\nprint([grid[i][1] for i in range(2)])\n")
            .unwrap();
        let mut out_i = Vec::new();
        chain_i.run(&mut HashMap::new(), &mut out_i, &HashMap::new(), 0, 0, 0);
        assert_eq!(out_i, vec!["7".to_string(), "[2, 4]".to_string()]);
        // 二分查找：括号表达式 + 整除 mid = (lo + hi) // 2、arr[mid] 比较
        let bin_code = "def binary_search(arr, target):\n    lo = 0\n    hi = len(arr) - 1\n    while lo <= hi:\n        mid = (lo + hi) // 2\n        if arr[mid] == target:\n            return mid\n        elif arr[mid] < target:\n            lo = mid + 1\n        else:\n            hi = mid - 1\n    return -1\n\nprint(binary_search([1, 3, 5, 7, 9, 11], 7))\nprint(binary_search([1, 3, 5, 7, 9, 11], 4))\nprint((2 + 3) ** 2)\n";
        let (chain_bin, _, _) = parse_python_to_blocks(bin_code).unwrap();
        let mut map_bin = HashMap::new();
        collect_modules(&chain_bin, &mut map_bin);
        let mut out_bin = Vec::new();
        chain_bin.run(&mut HashMap::new(), &mut out_bin, &map_bin, 0, 0, 0);
        assert_eq!(out_bin, vec!["3".to_string(), "-1".to_string(),
                                  "25".to_string()]);
        // Dijkstra：字典推导/嵌套字典/items 解包/not in/while
        let dijkstra_code = "def dijkstra(graph, start):\n    dist = {node: 9999 for node in graph}\n    dist[start] = 0\n    visited = []\n    while len(visited) < len(graph):\n        u = None\n        best = 9999\n        for node in graph:\n            if node not in visited and dist[node] < best:\n                best = dist[node]\n                u = node\n        visited.append(u)\n        for v, w in graph[u].items():\n            if dist[u] + w < dist[v]:\n                dist[v] = dist[u] + w\n    return dist\n\ngraph = {\n    \"A\": {\"B\": 1, \"C\": 4},\n    \"B\": {\"C\": 2, \"D\": 5},\n    \"C\": {\"D\": 1},\n    \"D\": {}\n}\nprint(dijkstra(graph, \"A\"))\n";
        let (chain_dj, _, _) = parse_python_to_blocks(dijkstra_code).unwrap();
        let mut map_dj = HashMap::new();
        collect_modules(&chain_dj, &mut map_dj);
        let mut out_dj = Vec::new();
        chain_dj.run(&mut HashMap::new(), &mut out_dj, &map_dj, 0, 0, 0);
        assert_eq!(out_dj, vec![
            "{'A': 0, 'B': 1, 'C': 3, 'D': 4}".to_string()]);
        // 文档字符串：模块/函数单行与多行三引号转注释积木，
        // 内容里的 #/分号不拆行，试运行只输出 print 结果
        let doc_code = "\"\"\"快速排序：平均 O(n log n)\"\"\"\ndef quick_sort(arr):\n    '''递归排序; # 说明'''\n    if len(arr) <= 1:\n        return arr\n    pivot = arr[0]\n    left = [x for x in arr[1:] if x < pivot]\n    right = [x for x in arr[1:] if x >= pivot]\n    return quick_sort(left) + [pivot] + quick_sort(right)\n\nprint(quick_sort([3, 1, 2]))\n";
        let (chain_doc, _, _) = parse_python_to_blocks(doc_code).unwrap();
        assert_eq!(chain_doc.kind, "comment");
        assert!(chain_doc.value.contains("快速排序"), "{}", chain_doc.value);
        let mut map_doc = HashMap::new();
        collect_modules(&chain_doc, &mut map_doc);
        let mut out_doc = Vec::new();
        chain_doc.run(&mut HashMap::new(), &mut out_doc, &map_doc, 0, 0, 0);
        assert_eq!(out_doc, vec!["[1, 2, 3]".to_string()]);
        assert!(chain_doc.code(0).contains("# 快速排序"));
        // 多行文档字符串 + 多行三引号赋值 + 未闭合报行号
        let multi_code = "\"\"\"模块说明\n第二行; 含 # 号\n\"\"\"\ntext = \"\"\"第一行\n第二行\"\"\"\nprint(text)\n";
        let (chain_m, _, _) = parse_python_to_blocks(multi_code).unwrap();
        let mut out_m = Vec::new();
        chain_m.run(&mut HashMap::new(), &mut out_m, &HashMap::new(),
                    0, 0, 0);
        assert_eq!(out_m, vec!["第一行\n第二行".to_string()]);
        let err_doc = parse_python_to_blocks("\"\"\"没闭合\nprint(1)\n")
            .unwrap_err();
        assert!(err_doc.contains("第 1 行"), "{err_doc}");
        // 常见库 import 无操作/模拟：多库/别名/from 导入/裸函数/模块调用
        let imp_code = "import math, os\nimport numpy as np\nfrom math import sqrt, pi\nfrom collections import Counter, deque, defaultdict\nimport matplotlib.pyplot as plt\nprint(sqrt(16))\nprint(math.floor(3.9))\nprint(Counter([1, 1, 2]))\nprint(deque([1, 2]))\nd = defaultdict(int)\nd[\"a\"] = 1\nprint(d)\narr = np.array([1, 2, 3])\nprint(arr)\nplt.plot([1, 2])\nplt.show()\nprint(pi > 3)\n";
        let (chain_imp, _, _) = parse_python_to_blocks(imp_code).unwrap();
        let mut out_imp = Vec::new();
        chain_imp.run(&mut HashMap::new(), &mut out_imp, &HashMap::new(),
                      0, 0, 0);
        assert_eq!(out_imp, vec![
            "4".to_string(), "3".to_string(),
            "{1: 2, 2: 1}".to_string(), "[1, 2]".to_string(),
            "{'a': 1}".to_string(), "[1, 2, 3]".to_string(),
            "True".to_string()]);
        assert!(chain_imp.code(0).contains("import numpy as np"));
        assert!(parse_python_to_blocks(
            "import unknown_lib_xyz\nprint(1)\n").is_err());
        // 集合/元组/格式化/异常/文件/常用内置
        let gaps_code = "s = {1, 2, 2, 3}\ns.add(4)\nprint(sorted(s))\nprint(s & {2, 4, 9})\nt = (1, 2)\nprint(t + (3,))\nprint(f\"{3.14159:.2f} {42:05d}\")\nprint(\"%s=%d\" % (\"x\", 7))\nprint(\"{0:.1f}-{name}\".format(2.25, name=\"ok\"))\ntry:\n    x = 1 / 0\nexcept ZeroDivisionError:\n    print(\"caught\")\nelse:\n    print(\"no\")\nfinally:\n    print(\"done\")\nwith open(\"a.txt\", \"w\") as f:\n    f.write(\"hello\\nworld\\n\")\nwith open(\"a.txt\") as f:\n    print(f.read())\nprint(chr(65) + str(ord(\"B\")))\nprint(sorted([\"b\", \"a\"], reverse=True))\nprint(sum([1, 2], 10))\nprint({**{\"a\": 1}, \"b\": 2})\nprint([*[1, 2], 3])\n";
        let (chain_g, _, _) = parse_python_to_blocks(gaps_code).unwrap();
        let mut out_g = Vec::new();
        chain_g.run(&mut HashMap::new(), &mut out_g, &HashMap::new(),
                    0, 0, 0);
        assert_eq!(out_g, vec![
            "[1, 2, 3, 4]".to_string(),
            "{2, 4}".to_string(),
            "(1, 2, 3)".to_string(),
            "3.14 00042".to_string(),
            "x=7".to_string(),
            "2.2-ok".to_string(),
            "caught".to_string(),
            "done".to_string(),
            "hello\nworld\n".to_string(),
            "A66".to_string(),
            "[b, a]".to_string(),
            "13".to_string(),
            "{'a': 1, 'b': 2}".to_string(),
            "[1, 2, 3]".to_string()]);

        // class：__init__/属性/方法/类属性/继承/super/__str__/isinstance
        let class_code = "class Animal:\n    kind = \"animal\"\n    def __init__(self, name):\n        self.name = name\n        self.tags = []\n    def speak(self):\n        return self.name + \" speaks\"\nclass Dog(Animal):\n    def __init__(self, name, age):\n        super().__init__(name)\n        self.age = age\n    def speak(self):\n        return self.name + \" barks\"\n    def add_tag(self, tag):\n        self.tags.append(tag)\n        self.tags.append((tag, self.age))\n    def __str__(self):\n        return \"Dog:\" + self.name\nd = Dog(\"旺财\", 3)\nprint(d.name)\nprint(d.age)\nprint(d.kind)\nprint(d.speak())\nd.add_tag(\"cute\")\nprint(d.tags)\nprint(d)\nprint(isinstance(d, Animal))\nd.age += 1\nprint(d.age)\nprint(getattr(d, \"name\"))\nsetattr(d, \"age\", 10)\nprint(d.age)\nprint(hasattr(d, \"name\"))\n";
        let (chain_c, _, modules_c) =
            parse_python_to_blocks(class_code).unwrap();
        assert!(modules_c.contains(&"Dog".to_string()));
        assert!(chain_c.code(0).contains("class Dog(Animal):"),
                "{}", chain_c.code(0));
        assert!(chain_c.code(0).contains("def __init__(self, name, age):"));
        let mut map_c = HashMap::new();
        collect_modules(&chain_c, &mut map_c);
        let mut out_c = Vec::new();
        chain_c.run(&mut HashMap::new(), &mut out_c, &map_c, 0, 0, 0);
        assert_eq!(out_c, vec![
            "旺财".to_string(), "3".to_string(), "animal".to_string(),
            "旺财 barks".to_string(),
            "[cute, (cute, 3)]".to_string(), "Dog:旺财".to_string(),
            "True".to_string(), "4".to_string(), "旺财".to_string(),
            "10".to_string(), "True".to_string()]);
        // append 各种形式：self.x/嵌套下标/元组参数/嵌套列表/表达式形式
        let append_code = "class Box:\n    def __init__(self):\n        self.items = []\n    def put(self, x):\n        self.items.append(x)\n        self.items.append((x, x + 1))\nb = Box()\nb.put(1)\nprint(b.items)\ngrid = [[], []]\ngrid[0].append(9)\ngrid[1].append([7, 8])\nprint(grid)\npts = []\npts.append((1, 2))\npts.append((3, 4))\nprint(pts)\nprint(pts[0])\nnested = []\nnested.append([1, [2, 3]])\nprint(nested)\n";
        let (chain_a, _, _) = parse_python_to_blocks(append_code).unwrap();
        let mut map_a = HashMap::new();
        collect_modules(&chain_a, &mut map_a);
        let mut out_a = Vec::new();
        chain_a.run(&mut HashMap::new(), &mut out_a, &map_a, 0, 0, 0);
        assert_eq!(out_a, vec![
            "[1, (1, 2)]".to_string(), "[[9], [[7, 8]]]".to_string(),
            "[(1, 2), (3, 4)]".to_string(), "(1, 2)".to_string(),
            "[[1, [2, 3]]]".to_string()]);
        // 内置函数全补齐：id/deepcopy/divmod/pow/iter/next/dir/vars 等
        let builtin_code = "import copy\na = [1, [2]]\nb = copy.deepcopy(a)\nb[1].append(3)\nprint(a)\nprint(b)\nc = deepcopy(a)\nprint(c)\nprint(id(a) == id(a))\nprint(id(a) == id(b))\nprint(divmod(17, 5))\nprint(pow(2, 10))\nprint(pow(2, 10, 100))\nit = iter([10, 20])\nprint(next(it))\nprint(next(it))\nprint(next(it, 99))\nprint(callable(len))\nprint(ascii(\"hi\"))\nprint(bytearray(\"AB\"))\nprint(complex(1, 2))\nprint(sorted(frozenset([2, 1, 2])))\nprint(eval(\"1 + 2 * 3\"))\nexec(\"z = 41\")\nprint(z + 1)\nprint(hash(\"x\") == hash(\"x\"))\nprint(slice(1, 5))\n";
        let (chain_bi, _, _) =
            parse_python_to_blocks(builtin_code).unwrap();
        let mut out_bi = Vec::new();
        chain_bi.run(&mut HashMap::new(), &mut out_bi, &HashMap::new(),
                     0, 0, 0);
        assert_eq!(out_bi, vec![
            "[1, [2]]".to_string(), "[1, [2, 3]]".to_string(),
            "[1, [2]]".to_string(), "True".to_string(),
            "False".to_string(), "(3, 2)".to_string(),
            "1024".to_string(), "24".to_string(), "10".to_string(),
            "20".to_string(), "99".to_string(), "True".to_string(),
            "'hi'".to_string(), "[65, 66]".to_string(),
            "(1+2j)".to_string(), "[1, 2]".to_string(),
            "7".to_string(), "42".to_string(), "True".to_string(),
            "(1, 5)".to_string()]);

        // 用户定义 deep_copy(obj, memo=None) 优先于内置别名：
        // 循环引用 d['self']=d、生成器 extend/update、is/is not
        let deep_code = "def deep_copy(obj, memo=None):\n    if memo is None:\n        memo = {}\n    if id(obj) in memo:\n        return memo[id(obj)]\n    if isinstance(obj, dict):\n        copy = {}\n        memo[id(obj)] = copy\n        copy.update((k, deep_copy(v, memo)) for k, v in obj.items())\n        return copy\n    if isinstance(obj, list):\n        copy = []\n        memo[id(obj)] = copy\n        copy.extend(deep_copy(item, memo) for item in obj)\n        return copy\n    return obj\nd = {\"a\": [1, 2]}\nd[\"self\"] = d\nc = deep_copy(d)\nprint(c[\"self\"] is c)\nprint(c is not d)\nprint(c[\"a\"])\nc[\"a\"].append(3)\nprint(d[\"a\"])\nprint(c)\ne = d\nprint(e is d)\na = []\na.append(a)\nprint(a[0] is a)\nprint(a)\nprint(deepcopy([1], {}))\n";
        let (chain_dc, _, _) =
            parse_python_to_blocks(deep_code).unwrap();
        let mut map_dc = HashMap::new();
        collect_modules(&chain_dc, &mut map_dc);
        let mut out_dc = Vec::new();
        chain_dc.run(&mut HashMap::new(), &mut out_dc, &map_dc,
                     0, 0, 0);
        assert_eq!(out_dc, vec![
            "True".to_string(), "True".to_string(),
            "[1, 2]".to_string(), "[1, 2]".to_string(),
            "{'a': [1, 2, 3], 'self': {...}}".to_string(),
            "True".to_string(), "True".to_string(),
            "[[...]]".to_string(), "[1]".to_string()]);

        // AI 生成代码：围栏提取 + 受限提示词 + 块数 + 解析失败带行号
        assert_eq!(extract_python_code(
            "好的\n```python\nprint(1)\n```\n完成"), "print(1)");
        assert_eq!(extract_python_code("print(2)"), "print(2)");
        let msgs = ai_blocks_messages("重复输出", "变量：A");
        assert!(msgs[0].1.contains("只输出代码"));
        assert!(msgs[0].1.contains("禁止"));
        assert!(msgs[1].1.contains("重复输出"));
        let (chain4, _, _) = parse_python_to_blocks(
            &extract_python_code("```\nfor i in range(3):\n    print(i)\n```"))
            .unwrap();
        assert!(count_blocks_recursive(&chain4) >= 3);
        let err3 = parse_python_to_blocks(
            &extract_python_code(
                "```python\nimport unknown_lib_xyz\n```")).unwrap_err();
        assert!(err3.contains("第 1 行"), "{err3}");
        // 缩进容错：tab/空格混用、兄弟宽度不一、整段前导缩进
        let (chain_tab, _, _) = parse_python_to_blocks(
            "def f():\n\tx = 1\n        y = 2\n    return x + y\nprint(f())\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_tab) >= 5);
        let (chain_mix, _, _) = parse_python_to_blocks(
            "for i in range(3):\n  print(i)\n     print(i * 2)\nprint(9)\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_mix) >= 4);
        let (chain_lead, _, _) = parse_python_to_blocks(
            "    if True:\n        print(1)\n    else:\n        print(2)\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_lead) >= 3);
        let (chain_else, _, _) = parse_python_to_blocks(
            "if False:\n    print(1)\n      else:\n    print(2)\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_else) >= 3);
        // def 冒号容错：漏写冒号自动补，块体缩进照常认层级
        let (chain_def, _, modules_def) = parse_python_to_blocks(
            "def pid(err, kp=1.0)\n    return err * kp\nprint(pid(2))\n")
            .unwrap();
        assert!(modules_def.contains(&"pid".to_string()));
        assert!(count_blocks_recursive(&chain_def) >= 3);
        // 中文冒号、返回标注、类内方法漏冒号同样容错
        let (chain_def2, _, _) = parse_python_to_blocks(
            "class C:\n    def get(self) -> int：\n        return 1\nc = C()\nprint(c.get())\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_def2) >= 3);
        // 上下文压缩：SOUL 去标题截断，推理模型上限更严
        let long_soul = format!("# 标题\n\n{}", "规".repeat(2000));
        assert!(!compact_soul(&long_soul, false).contains("# 标题"));
        assert!(compact_soul(&long_soul, true).chars().count()
            < compact_soul(&long_soul, false).chars().count());
        assert!(compact_soul(DEFAULT_SOUL, true).chars().count() <= 720);
        // max_tokens 自适应：简单问题小额度、查错大额度、推理加余量
        assert_eq!(ai_payload("my-model", &[], 400)["max_tokens"], 400);
        assert!(ai_adaptive_max_tokens("kilo-auto/free",
            AiContextLevel::None)
            < ai_adaptive_max_tokens("kilo-auto/free",
                AiContextLevel::Full));
        assert!(ai_adaptive_max_tokens("deepseek-r1",
            AiContextLevel::Full)
            > ai_adaptive_max_tokens("kilo-auto/free",
                AiContextLevel::Full));
        assert!(ai_generation_max_tokens("kilo-auto/free", "小车", 700, 1600)
            <= 1600);
        // 上下文分级：寒暄不带、概念轻量、当前程序全量、空画布降级
        assert_eq!(classify_ai_context("你好", true),
            AiContextLevel::None);
        assert_eq!(classify_ai_context("什么是循环", true),
            AiContextLevel::Light);
        assert_eq!(classify_ai_context("帮我查错，为什么报错", true),
            AiContextLevel::Full);
        assert_eq!(classify_ai_context("解释当前积木", false),
            AiContextLevel::Light);
        // 常见问题本地匹配：概念/操作直答，具体条目优先于通用
        assert_eq!(match_faq("什么是循环？").map(|f| f.title),
            Some("重复执行"));
        assert_eq!(match_faq("重复执行直到和重复执行有什么区别")
            .map(|f| f.title), Some("重复执行直到"));
        assert_eq!(match_faq("如果否则怎么用").map(|f| f.title),
            Some("如果否则"));
        assert_eq!(match_faq("变量怎么用").map(|f| f.title),
            Some("变量"));
        assert_eq!(match_faq("变量增加是什么意思").map(|f| f.title),
            Some("变量增加"));
        assert_eq!(match_faq("积木拼不上怎么办").map(|f| f.title),
            Some("积木吸附"));
        assert_eq!(match_faq("试运行没输出").map(|f| f.title),
            Some("试运行没输出"));
        assert_eq!(match_faq("跳出循环和继续有什么区别")
            .map(|f| f.title), Some("跳出与继续"));
        assert!(FAQ.len() >= 40);
        // 涉及当前程序/查错/生成的不拦截，交给 AI 带上下文
        assert!(match_faq("请解释我当前选中的积木").is_none());
        assert!(match_faq("帮我查错，为什么报错").is_none());
        assert!(match_faq("帮我做一个循环程序").is_none());
        assert!(match_faq("今天天气怎么样").is_none());
        // 悬浮助手按终端输出匹配 FAQ：空值报错对应空值条目
        assert_eq!(match_faq_terminal("终端报错什么意思",
            &[OutputLine::new("错误：空值：输出框没有填".into())])
            .map(|f| f.title), Some("空值报错"));
        assert!(match_faq_terminal("什么是循环",
            &[OutputLine::new("错误：空值".into())]).is_none());
        // token 估算与历史摘要
        assert!(estimate_tokens("你好世界") >= 4);
        assert!(estimate_tokens("hello world hello") < 6);
        let summary = summarize_ai_history(&[
            (true, "循环怎么用".into()),
            (false, "重复执行积木可以循环。后面还有很多话".into()),
        ]);
        assert!(summary.contains("问：循环怎么用"));
        assert!(summary.contains("答：重复执行积木可以循环"));
        assert!(!summary.contains("后面还有很多话"));
        // 缓存键：同问题同上下文稳定，上下文变则键变
        assert_eq!(ai_cache_key("m", "问题", "ctx"),
            ai_cache_key("m", " 问题 ", "ctx"));
        assert_ne!(ai_cache_key("m", "问题", "ctx"),
            ai_cache_key("m", "问题", "ctx2"));
        // 真实 usage 解析（两种字段名）
        assert_eq!(parse_ai_usage(
            r#"{"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}}"#),
            Some((10, 5, 15)));
        assert_eq!(parse_ai_usage(
            r#"{"usage":{"input_tokens":3,"output_tokens":2}}"#),
            Some((3, 2, 5)));
        assert_eq!(parse_ai_usage(r#"{"choices":[]}"#), None);
    }

    #[test]
    fn snap_nearest_and_tight() {
        // 两个相邻参数槽：取最近，不取第一个
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0, &mut Vec::new(), &mut targets);
        collect_targets(&host, egui::pos2(0.0, 200.0), 1, &mut Vec::new(), &mut targets);
        let num = Block::new("math_number", "数字", [48,209,88], "50");
        let slot = host.slot_rect(egui::pos2(0.0, 200.0));
        let pos = slot.center() - egui::vec2(2.0, EXPR_H/2.0); // 前端小点对准槽中心
        let t = find_snap(&targets, &num, pos).expect("应吸附到近槽");
        assert_eq!(t.head, 1);
        // 远离 40px 不吸（判定收紧）
        assert!(find_snap(&targets, &num, pos + egui::vec2(0.0, 60.0)).is_none());
        // 布尔块不进数值槽、进条件槽
        let cmp = Block::new("compare", "比较", [48,209,88], "<");
        assert!(find_snap(&targets, &cmp, pos).is_none());
        let ifb = Block::new("if", "如果", [255,159,10], "");
        let mut ts = Vec::new();
        collect_targets(&ifb, egui::pos2(0.0, 0.0), 0, &mut Vec::new(), &mut ts);
        let cslot = ifb.slot_rect(egui::pos2(0.0, 0.0));
        let cpos = cslot.center() - egui::vec2(2.0, EXPR_H/2.0);
        assert!(find_snap(&ts, &cmp, cpos).is_some());
        // 语句进 C 腔
        let stmt = Block::new("text_print", "输出", [255,159,10], "");
        assert!(find_snap(&ts, &stmt,
            egui::pos2(INDENT, BLOCK_H)).is_some());
        // 变量块前端小点对准比较块左值 10：可嵌入并弹出旧数字块
        let mut cmp10 = Block::new("compare", "比较", [48,209,88], "<=");
        cmp10.left_text = "10".into();
        cmp10.right_text = "10".into();
        cmp10.x = 100.0; cmp10.y = 100.0;
        let mut cts = Vec::new();
        collect_targets(&cmp10, egui::pos2(100.0, 100.0), 0,
                        &mut Vec::new(), &mut cts);
        let var_a = Block::var_block("var_get", "变量 A".into(),
                                     [255,55,95], "", "A");
        let left = cmp10.cmp_left_rect(egui::pos2(100.0, 100.0));
        let vpos = left.center() - egui::vec2(2.0, EXPR_H/2.0);
        let vt = find_snap(&cts, &var_a, vpos).expect("变量前端对准左值应吸附");
        assert_eq!(vt.kind, SnapKind::Input);
        let mut canvas = vec![cmp10, var_a];
        let host_idx = apply_snap(&mut canvas, 1, &vt).expect("应嵌入比较左槽");
        assert_eq!(canvas[host_idx].input.as_ref().map(|b| b.kind.as_str()),
                   Some("var_get"));
        assert!(canvas[host_idx].left_text.is_empty());
        assert!(canvas.iter().any(|b| b.kind == "math_number"
            && b.value == "10"), "旧值 10 应弹成数字块");
        // 整块中心对准但前端小点远离槽：不吸（判定不要整体）
        let far_pos = left.center() - egui::vec2(60.0, EXPR_H/2.0);
        assert!(find_snap(&cts, &canvas[host_idx].input.clone().unwrap(),
                          far_pos).is_none());
    }


    #[test]
    fn snap_direction_centered_and_size_ratio() {
        // 向下接链：顶边中点对准落点顶边中点即吸（左缘可偏离）
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        let stmt = Block::new("text_print", "输出", [255,159,10], "");
        let below = egui::pos2(0.0, BLOCK_H);
        let t = find_snap(&targets, &stmt, below).expect("顶边居中应接链尾");
        assert_eq!(t.kind, SnapKind::Next);
        // 向上插入：底边中点贴目标顶边即插入
        let above = egui::pos2(0.0, -BLOCK_H);
        let t = find_snap(&targets, &stmt, above).expect("底边居中应插入上方");
        assert_eq!(t.kind, SnapKind::Before);
        // 大小等比：同一槽位，小块容差放大、大块容差减小
        let small = Block::new("math_number", "数字", [48,209,88], "5");
        let mut big = Block::new("math_arith", "运算", [48,209,88], "+");
        big.left_text = "123456789".into();
        big.right_text = "987654321".into();
        let slot = host.slot_rect(egui::pos2(0.0, 0.0));
        assert!(snap_size_ratio(slot.size(), &small)
            > snap_size_ratio(slot.size(), &big));
        assert!(snap_size_ratio(slot.size(), &big) < 1.0);
    }

    #[test]
    fn snap_nearest_wins_over_far_wide_zone() {
        // 就近原则：远处宽捕获目标不得抢赢真正就近的槽位。
        // 旧版 HeaderInput 宽捕获区内距离记 0、只剩 penalty，
        // 下方宿主的头部捕获区会抢走上方近槽，跳到远处吸附。
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let num = Block::new("math_number", "数字", [48,209,88], "50");
        let mut targets = Vec::new();
        // 近宿主在上（head 0），远宿主在下 60px（head 1）：
        // 锚点距近槽中心 8px，同时落入远宿主头部宽捕获区
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        collect_targets(&host, egui::pos2(0.0, 60.0), 1,
                        &mut Vec::new(), &mut targets);
        let slot = host.slot_rect(egui::pos2(0.0, 0.0));
        let pos = slot.center() + egui::vec2(8.0, 0.0)
            - egui::vec2(2.0, EXPR_H / 2.0);
        let t = find_snap(&targets, &num, pos).expect("应吸附到近槽");
        assert_eq!(t.head, 0, "远处宽捕获区不得抢赢就近槽位");
        // 斜向远目标不得抢赢正向近目标：近槽距锚点 (8,0) 真实 8，
        // 远槽距锚点 (7,7) 切比雪夫 7 但真实约 9.9
        let slot0 = host.slot_rect(egui::Pos2::ZERO).center().to_vec2();
        let mut ts = Vec::new();
        collect_targets(&host, egui::pos2(208.0, 200.0) - slot0, 0,
                        &mut Vec::new(), &mut ts);
        collect_targets(&host, egui::pos2(207.0, 207.0) - slot0, 1,
                        &mut Vec::new(), &mut ts);
        let pos = egui::pos2(200.0, 200.0) - egui::vec2(2.0, EXPR_H / 2.0);
        let t = find_snap(&ts, &num, pos).expect("应吸附到正向近槽");
        assert_eq!(t.head, 0, "斜向远槽不得抢赢正向近槽");
    }

    #[test]
    fn selection_outline_fits_shape() {
        // 胶囊：轮廓贴合本体宽高（非包围盒外扩），左右为半圆弧
        let num = Block::new("math_number", "数字", [48,209,88], "10");
        let pts = block_outline_points(&num);
        let max_x = pts.iter().map(|p| p.x).fold(f32::MIN, f32::max);
        let min_x = pts.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        assert!((max_x - (num.width() - 1.0)).abs() < 0.01);
        assert!((min_x - 1.0).abs() < 0.01);
        assert!(pts.iter().all(|p| p.y >= 1.0 && p.y <= EXPR_H - 1.0));
        // 六边形：两端尖角在垂直中点
        let cmp = Block::new("compare", "比较", [48,209,88], "<");
        let pts = block_outline_points(&cmp);
        assert_eq!(pts.len(), 6);
        assert!((pts[2].y - EXPR_H / 2.0).abs() < 0.01);
        // C形：轮廓含内凹腔（有 x=INDENT+2 的竖脊点）与底部凸口
        let wh = Block::new("while", "重复执行直到", [94,92,230], "");
        let pts = block_outline_points(&wh);
        assert!(pts.iter().any(|p| (p.x - (INDENT + 2.0)).abs() < 0.01));
        let max_y = pts.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!((max_y - (wh.height() + 5.0)).abs() < 0.01);
    }

    #[test]
    fn snap_hint_approach_feedback() {
        // 接近反馈：容差外 1.6 倍内提前提示，strength 随接近增大，
        // 但松手吸附判定（1.0 倍）不变
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        let num = Block::new("math_number", "数字", [48,209,88], "50");
        let slot = host.slot_rect(egui::pos2(0.0, 0.0));
        let on_slot = slot.center() - egui::vec2(2.0, EXPR_H / 2.0);
        // 距槽中心 16px：已超出吸附容差（不吸），但在提示圈内
        let near = on_slot + egui::vec2(0.0, 16.0);
        assert!(find_snap(&targets, &num, near).is_none());
        let hint = snap_candidate(&targets, &num, near, 1.0, 1.6)
            .expect("接近槽位应给出提示候选");
        assert!(hint.strength > 0.0 && hint.strength < 1.0);
        // 对准槽位：strength 满格，落点影子居中于槽、按槽高缩放
        let hint = snap_candidate(&targets, &num, on_slot, 1.0, 1.6)
            .expect("对准槽位应有候选");
        assert_eq!(hint.strength, 1.0);
        let land = snap_landing_rect(&hint, &num, on_slot);
        // 落点与嵌入后实际位置一致：槽左缘不动、块在撑开的新槽内居中
        assert!((land.min.x - slot.min.x).abs() < 0.01
            || land.width() < slot.width());
        assert!((land.min.y - slot.min.y).abs() < 0.01);
        assert!((land.height() - slot.height()).abs() < 0.01);
        // 远离提示圈：无候选，默认静态
        assert!(snap_candidate(&targets, &num,
            on_slot + egui::vec2(0.0, 200.0), 1.0, 1.6).is_none());
        // 流光周长点在框上
        let r = egui::Rect::from_min_size(egui::pos2(0.0, 0.0),
                                          egui::vec2(100.0, 40.0));
        for f in [0.0, 0.25, 0.5, 0.9] {
            let pt = rect_perimeter_point(r, f);
            assert!(r.expand(0.01).contains(pt));
        }
    }

    #[test]
    fn snap_halo_landing_matches_actual() {
        // 光圈/落点与 apply_snap 后实际位置重合（非判定捕获带）
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let stmt = Block::new("text_print", "输出", [255,159,10], "");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        // 接链尾：落点顶边 = 宿主底边（判定带在底边上方 8px，不可画光圈）
        let next = targets.iter().find(|t| t.kind == SnapKind::Next).unwrap();
        let land = snap_landing_rect_target(next, &stmt, egui::Pos2::ZERO);
        assert!((land.min.y - BLOCK_H).abs() < 0.01);
        assert!((land.min.x - 0.0).abs() < 0.01);
        // 链头上方插入：落点在宿主上方、底边贴宿主顶边
        let before = targets.iter()
            .find(|t| t.kind == SnapKind::Before).unwrap();
        let land = snap_landing_rect_target(before, &stmt, egui::Pos2::ZERO);
        assert!((land.max.y - 0.0).abs() < 0.01);
        // 腔内已有积木：落点在已有链下方，不是腔顶
        let mut ifb = Block::new("if", "如果", [255,159,10], "");
        ifb.body = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "")));
        let mut ts = Vec::new();
        collect_targets(&ifb, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut ts);
        let body = ts.iter().find(|t| t.kind == SnapKind::Body).unwrap();
        let land = snap_landing_rect_target(body, &stmt, egui::Pos2::ZERO);
        assert!((land.min.y - (BLOCK_H * 2.0)).abs() < 0.01);
        assert!((land.min.x - INDENT).abs() < 0.01);
    }

    #[test]
    fn hit_and_slot_deepest_first() {
        fn var_a() -> Block {
            Block::var_block("var_get", "变量 A".into(), [255,55,95], "", "A")
        }
        // 目标积木绘制中心：path_origin 给出绘制原点，尺寸按嵌入层数缩放
        fn center(root: &Block, path: &[u8], embed_depth: i32) -> egui::Pos2 {
            let b = root.get_path(path).unwrap();
            path_origin(root, path)
                + egui::vec2(b.width(), b.height()) / 2.0
                    * EMBED_SCALE.powi(embed_depth)
        }
        fn hit(root: &Block, point: egui::Pos2) -> Option<Vec<u8>> {
            hit_path(root, egui::Pos2::ZERO, point, &mut Vec::new())
        }

        // 截图结构：重复执行直到 > 如果 > 比较(变量A >= 变量A)，腔内 A 增加
        let build_shot = |right_var: bool| {
            let mut cmp = Block::new("compare", "比较", [48,209,88], ">=");
            cmp.input = Some(Box::new(var_a()));
            if right_var { cmp.input2 = Some(Box::new(var_a())); }
            else { cmp.right_text = "10".into(); }
            let mut change = Block::var_block("var_change", "A 增加".into(),
                                              [255,55,95], "1", "A");
            change.next = None;
            let mut ifb = Block::new("if", "如果", [255,159,10], "");
            ifb.input = Some(Box::new(cmp));
            ifb.body = Some(Box::new(change));
            let mut outer_cmp = Block::new("compare", "比较", [48,209,88], "<=");
            outer_cmp.left_text = "10".into();
            outer_cmp.right_text = "10".into();
            let mut wh = Block::new("while", "重复执行直到", [94,92,230], "");
            wh.input = Some(Box::new(outer_cmp));
            wh.body = Some(Box::new(ifb));
            wh
        };
        let shot = build_shot(true);
        // 拉变量只拆变量（左右各一），不拉整个判断
        assert_eq!(hit(&shot, center(&shot, &[1,2,2], 2)), Some(vec![1,2,2]));
        assert_eq!(hit(&shot, center(&shot, &[1,2,3], 2)), Some(vec![1,2,3]));
        // 点比较运算符空白才拆比较
        let cmp = shot.get_path(&[1,2]).unwrap();
        let op_pt = path_origin(&shot, &[1,2]) + egui::vec2(
            cmp.expr_pad() + cmp.cmp_left_w() + cmp.op_w() / 2.0,
            EXPR_H / 2.0) * EMBED_SCALE;
        assert_eq!(hit(&shot, op_pt), Some(vec![1,2]));
        // 标签/腔内语句/外层各归其位
        assert_eq!(hit(&shot, egui::pos2(INDENT + 7.0, BLOCK_H + 22.0)),
                   Some(vec![1])); // 如果标签
        assert_eq!(hit(&shot, egui::pos2(7.0, 22.0)), Some(vec![])); // 直到标签
        assert_eq!(hit(&shot, path_origin(&shot, &[1,1]) + egui::vec2(7.0, 22.0)),
                   Some(vec![1,1])); // A 增加
        // path_origin 嵌入缩放：变量绘制原点与手工按槽位推导一致
        let if_origin = egui::pos2(INDENT, BLOCK_H);
        let ifb = shot.get_path(&[1]).unwrap();
        let manual = ifb.input_origin(if_origin)
            + cmp.cmp_left_rect(egui::Pos2::ZERO).min.to_vec2() * EMBED_SCALE;
        let got = path_origin(&shot, &[1,2,2]);
        assert!((got - manual).length() < 0.01, "{got:?} vs {manual:?}");
        // 点击填值：变量处不填、不穿透；右值空框填比较右值；腔内填 A 增加
        assert!(find_slot(&shot, egui::Pos2::ZERO,
                          center(&shot, &[1,2,2], 2), &mut Vec::new()).is_none());
        let shot2 = build_shot(false);
        let cmp2 = shot2.get_path(&[1,2]).unwrap();
        let right_pt = path_origin(&shot2, &[1,2])
            + cmp2.cmp_right_rect(egui::Pos2::ZERO).center().to_vec2()
                * EMBED_SCALE;
        let (p, f) = find_slot(&shot2, egui::Pos2::ZERO, right_pt,
                               &mut Vec::new()).unwrap();
        assert_eq!(p, vec![1,2]); assert!(f == EditField::Right);
        let change = shot.get_path(&[1,1]).unwrap();
        let slot_pt = change.slot_rect(path_origin(&shot, &[1,1])).center();
        let (p, f) = find_slot(&shot, egui::Pos2::ZERO, slot_pt,
                               &mut Vec::new()).unwrap();
        assert_eq!(p, vec![1,1]); assert!(f == EditField::Value);

        // 运算嵌套：输出 > 外层运算 > 内层运算 > 变量/数字
        let build_arith = |inner_left_var: bool| {
            let mut inner = Block::new("math_arith", "运算", [48,209,88], "+");
            if inner_left_var { inner.input = Some(Box::new(var_a())); }
            else { inner.left_text = "3".into(); }
            inner.input2 = Some(Box::new(
                Block::new("math_number", "数字", [48,209,88], "5")));
            let mut outer = Block::new("math_arith", "运算", [48,209,88], "*");
            outer.input = Some(Box::new(inner));
            outer.input2 = Some(Box::new(var_a()));
            let mut print = Block::new("text_print", "输出", [255,159,10], "");
            print.input = Some(Box::new(outer));
            print
        };
        let arith = build_arith(true);
        assert_eq!(hit(&arith, center(&arith, &[2,2,2], 3)), Some(vec![2,2,2]));
        assert_eq!(hit(&arith, center(&arith, &[2,2,3], 3)), Some(vec![2,2,3]));
        assert_eq!(hit(&arith, center(&arith, &[2,3], 2)), Some(vec![2,3]));
        let inner = arith.get_path(&[2,2]).unwrap();
        let inner_op = path_origin(&arith, &[2,2]) + egui::vec2(
            inner.expr_pad() + inner.cmp_left_w() + inner.op_w() / 2.0,
            EXPR_H / 2.0) * EMBED_SCALE.powi(2);
        assert_eq!(hit(&arith, inner_op), Some(vec![2,2]));
        assert_eq!(hit(&arith, egui::pos2(7.0, 22.0)), Some(vec![]));
        // 点击填值最深层：内层左空框填内层、数字块本体填数字
        let arith2 = build_arith(false);
        let inner2 = arith2.get_path(&[2,2]).unwrap();
        let left_pt = path_origin(&arith2, &[2,2])
            + inner2.cmp_left_rect(egui::Pos2::ZERO).center().to_vec2()
                * EMBED_SCALE.powi(2);
        let (p, f) = find_slot(&arith2, egui::Pos2::ZERO, left_pt,
                               &mut Vec::new()).unwrap();
        assert_eq!(p, vec![2,2]); assert!(f == EditField::Left);
        let (p, f) = find_slot(&arith, egui::Pos2::ZERO,
                               center(&arith, &[2,2,3], 3),
                               &mut Vec::new()).unwrap();
        assert_eq!(p, vec![2,2,3]); assert!(f == EditField::Value);

        // 条件嵌套：如果 > 与 > 比较>变量 / 非 > 比较>变量
        let mut c1 = Block::new("compare", "比较", [48,209,88], ">=");
        c1.input = Some(Box::new(var_a()));
        c1.right_text = "10".into();
        let mut c2 = Block::new("compare", "比较", [48,209,88], "<");
        c2.input = Some(Box::new(var_a()));
        c2.right_text = "5".into();
        let mut not = Block::new("logic_not", "非", [255,159,10], "");
        not.input = Some(Box::new(c2));
        let mut and = Block::new("logic_op", "与", [255,159,10], "与");
        and.input = Some(Box::new(c1));
        and.input2 = Some(Box::new(not));
        let mut ifc = Block::new("if", "如果", [255,159,10], "");
        ifc.input = Some(Box::new(and));
        ifc.body = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "1")));
        assert_eq!(hit(&ifc, center(&ifc, &[2,2,2], 3)), Some(vec![2,2,2]));
        assert_eq!(hit(&ifc, center(&ifc, &[2,3,2,2], 4)),
                   Some(vec![2,3,2,2]));
        // 非的标签处拆非本身，与的运算符处拆与本身
        assert_eq!(hit(&ifc, path_origin(&ifc, &[2,3])
                       + egui::vec2(9.0, EXPR_H / 2.0) * EMBED_SCALE.powi(2)),
                   Some(vec![2,3]));
        let andb = ifc.get_path(&[2]).unwrap();
        let and_op = path_origin(&ifc, &[2]) + egui::vec2(
            andb.expr_pad() + andb.cmp_left_w() + andb.op_w() / 2.0,
            EXPR_H / 2.0) * EMBED_SCALE;
        assert_eq!(hit(&ifc, and_op), Some(vec![2]));
        assert!(find_slot(&ifc, egui::Pos2::ZERO,
                          center(&ifc, &[2,2,2], 3), &mut Vec::new()).is_none());

        // 下方链 + 否则腔：next/body2 内层优先于本体
        let mut p2 = Block::new("text_print", "输出", [255,159,10], "");
        p2.input = Some(Box::new(var_a()));
        let mut p1 = Block::new("text_print", "输出", [255,159,10], "1");
        p1.next = Some(Box::new(p2));
        assert_eq!(hit(&p1, center(&p1, &[0,2], 1)), Some(vec![0,2]));
        assert_eq!(hit(&p1, egui::pos2(7.0, BLOCK_H + 22.0)), Some(vec![0]));
        let mut ie = Block::new("if_else", "如果否则", [255,159,10], "");
        let mut cc = Block::new("compare", "比较", [48,209,88], ">");
        cc.input = Some(Box::new(var_a()));
        cc.right_text = "0".into();
        ie.input = Some(Box::new(cc));
        ie.body = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "1")));
        ie.body2 = Some(Box::new(Block::var_block(
            "var_change", "A 增加".into(), [255,55,95], "1", "A")));
        assert_eq!(hit(&ie, center(&ie, &[2,2], 2)), Some(vec![2,2]));
        assert_eq!(hit(&ie, path_origin(&ie, &[4]) + egui::vec2(7.0, 22.0)),
                   Some(vec![4]));
        assert_eq!(hit(&ie, path_origin(&ie, &[1]) + egui::vec2(7.0, 22.0)),
                   Some(vec![1]));
    }

    #[test]
    fn audit_low_level_fixes() {
        // 重命名整词替换：A 不误伤 A1，运算符两侧都换
        assert_eq!(replace_token("A + A1", "A", "speed"), "speed + A1");
        assert_eq!(replace_token("变量 A", "A", "B"), "变量 B");
        assert_eq!(replace_token("", "A", "B"), "");
        // 模块定义与程序开始同属帽子类型：不参与普通吸附（不进腔/
        // 链尾/帽子下方）；帽子同样不可进腔或链中间
        let host = Block::new("if", "如果", [255,159,10], "真");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        let def = Block::var_block("module_def", "定义 f".into(),
                                   [0,168,150], "", "f");
        assert!(def.is_hat_shape() && !def.is_hat());
        assert!(find_snap(&targets, &def,
                          egui::pos2(INDENT - 2.0, BLOCK_H)).is_none(),
                "模块定义不应吸附进 C 腔");
        let hat = Block::new("program_start", "程序开始", [255,159,10], "");
        assert!(find_snap(&targets, &hat,
                          egui::pos2(INDENT - 2.0, BLOCK_H)).is_none());
    }

    #[test]
    fn snap_four_directions_symmetric() {
        // 槽位：表达式从上/下/左/右接近理想点 8px 都吸，24px 都不吸
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let mut ts = Vec::new();
        collect_targets(&host, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts);
        let slot = host.slot_rect(egui::pos2(200.0, 200.0));
        let num = Block::new("math_number", "数字", [48,209,88], "50");
        // 理想 drag_pos：前端小点对准槽中心
        let ideal = slot.center() - egui::vec2(2.0, EXPR_H / 2.0);
        for off in [egui::vec2(0.0, -8.0), egui::vec2(0.0, 8.0),
                    egui::vec2(-8.0, 0.0), egui::vec2(8.0, 0.0)] {
            assert!(find_snap(&ts, &num, ideal + off).is_some(),
                    "槽位方向 {off:?} 应吸附");
            assert!(find_snap(&ts, &num, ideal + off * 3.0).is_none(),
                    "槽位方向 {off:?} 24px 不应吸附");
        }
        // 链尾 + C腔：语句四方向同理（自上往下与自下往上一致）
        let ifb = Block::new("if", "如果", [255,159,10], "真");
        let mut ts2 = Vec::new();
        collect_targets(&ifb, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts2);
        let stmt = Block::new("text_print", "输出", [255,159,10], "1");
        // C腔理想原点 (200+INDENT, 200+BLOCK_H)
        let body_ideal = egui::pos2(200.0 + INDENT, 200.0 + BLOCK_H);
        // 链尾理想原点 (200, 200+ifb.height())
        let next_ideal = egui::pos2(200.0, 200.0 + ifb.height());
        for (name, ideal) in [("C腔", body_ideal), ("链尾", next_ideal)] {
            for off in [egui::vec2(0.0, -12.0), egui::vec2(0.0, 12.0),
                        egui::vec2(-12.0, 0.0), egui::vec2(12.0, 0.0)] {
                assert!(find_snap(&ts2, &stmt, ideal + off).is_some(),
                        "{name}方向 {off:?} 应吸附");
            }
            // 远离四方向都不吸（避开另一目标的容差圈，取对角远点）
            assert!(find_snap(&ts2, &stmt,
                              ideal + egui::vec2(90.0, 90.0)).is_none());
        }
        // 自上往下冲过链尾理想点 15px 仍吸链尾
        let t = find_snap(&ts2, &stmt, next_ideal + egui::vec2(0.0, 15.0))
            .expect("自上往下过冲 15px 应吸附");
        assert!(t.kind == SnapKind::Next);
        // 自下往上同距也吸链尾，方向对称
        let t = find_snap(&ts2, &stmt, next_ideal + egui::vec2(0.0, -15.0))
            .expect("自下往上 15px 应吸附");
        assert!(t.kind == SnapKind::Next);
        // 自上往下拖到积木顶部：插入上方目标（此前无此目标必失败）
        // 理想原点：拖拽链底边贴 ifb 顶边
        let before_ideal = egui::pos2(200.0, 200.0 - stmt.chain_height());
        for off in [egui::vec2(0.0, -12.0), egui::vec2(0.0, 12.0),
                    egui::vec2(-12.0, 0.0), egui::vec2(12.0, 0.0),
                    egui::vec2(15.0, -15.0)] {
            let t = find_snap(&ts2, &stmt, before_ideal + off)
                .expect("顶部方向应吸附");
            assert!(t.kind == SnapKind::Before, "应插入上方而非其它目标");
        }
        // 插入链头上方：新链头为拖拽块，旧链头接尾
        let mut host2 = Block::new("text_print", "输出", [255,159,10], "2");
        host2.x = 200.0; host2.y = 200.0;
        let mut drag2 = stmt.clone(); drag2.x = 200.0;
        drag2.y = 200.0 - drag2.chain_height();
        let mut ts3 = Vec::new();
        collect_targets(&host2, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts3);
        let t = find_snap(&ts3, &drag2, egui::pos2(drag2.x, drag2.y))
            .expect("链头顶部应吸附");
        assert!(t.kind == SnapKind::Before);
        let mut canvas = vec![host2, drag2];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应插入链头上方");
        assert_eq!(canvas.len(), 1);
        assert_eq!(canvas[idx].value, "1");
        assert_eq!(canvas[idx].next.as_ref().map(|b| b.value.as_str()),
                   Some("2"));
        // 插入链中间上方：A->C 之间插入 B 得 A->B->C
        let mut a = Block::new("text_print", "输出", [255,159,10], "A");
        a.x = 0.0; a.y = 0.0;
        a.next = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "C")));
        let b = Block::new("text_print", "输出", [255,159,10], "B");
        let mut ts4 = Vec::new();
        collect_targets(&a, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut ts4);
        // C 顶部理想原点 (0, BLOCK_H - B链高)
        let t = find_snap(&ts4, &b,
            egui::pos2(0.0, BLOCK_H - b.chain_height()))
            .expect("链中间顶部应吸附");
        assert!(t.kind == SnapKind::Before);
        let mut canvas = vec![a, b];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应插入中间");
        let mid = canvas[idx].next.as_ref().expect("应有第二块");
        assert_eq!(mid.value, "B");
        assert_eq!(mid.next.as_ref().map(|x| x.value.as_str()), Some("C"));
    }

    #[test]
    fn snap_actually_links_chain() {
        // 截图场景：程序开始拖到设A上方、输出拖到重复执行直到下方，
        // 必须真建 next 链，遍历顺序完整，不是视觉堆叠
        fn kinds(b: &Block, out: &mut Vec<String>) {
            out.push(b.kind.clone());
            if let Some(n) = &b.next { kinds(n, out); }
        }
        let mut set_a = Block::new("var_set", "设 A 为", [255,55,95], "0");
        set_a.x = 200.0; set_a.y = 244.0;
        let mut hat = Block::new("program_start", "程序开始", [255,159,10], "");
        hat.x = 200.0; hat.y = 200.0;
        let mut ts = Vec::new();
        collect_targets(&set_a, egui::pos2(200.0, 244.0), 0,
                        &mut Vec::new(), &mut ts);
        let t = find_snap(&ts, &hat, egui::pos2(hat.x, hat.y))
            .expect("帽子拖到链头上方应吸附建链");
        assert!(t.kind == SnapKind::Before);
        let mut canvas = vec![set_a, hat];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应建链");
        assert_eq!(canvas.len(), 1);
        let mut ks = Vec::new(); kinds(&canvas[idx], &mut ks);
        assert_eq!(ks, vec!["program_start", "var_set"]);
        // 视觉贴合带小间隙/重叠也建链：输出在 C块下方 12px、左偏 10px
        let mut rep = Block::new("while", "重复执行直到", [94,92,230], "真");
        rep.x = 200.0; rep.y = 200.0;
        let out_b = Block::new("text_print", "输出", [255,159,10], "1");
        let mut ts2 = Vec::new();
        collect_targets(&rep, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts2);
        let pos = egui::pos2(210.0, 200.0 + rep.height() + 12.0);
        let t = find_snap(&ts2, &out_b, pos).expect("贴合间隙应吸附");
        assert!(t.kind == SnapKind::Next);
        let mut canvas = vec![rep, out_b];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应接链尾");
        let mut ks = Vec::new(); kinds(&canvas[idx], &mut ks);
        assert_eq!(ks, vec!["while", "text_print"]);
        // 帽子不进 C腔/链中间
        let ifb = Block::new("if", "如果", [255,159,10], "真");
        let mut ts3 = Vec::new();
        collect_targets(&ifb, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut ts3);
        let hat2 = Block::new("program_start", "程序开始", [255,159,10], "");
        assert!(find_snap(&ts3, &hat2,
                          egui::pos2(INDENT, BLOCK_H)).is_none(),
                "帽子不应进 C腔");
    }

    #[test]
    fn snap_top_down_all_categories_and_hat() {
        // 所有语句/C形块自上而下压到「程序开始」上：真接帽子下方
        // （含模块调用、变量、数据、循环、扩展硬件语句；定义是帽子
        // 类型独立成链，不在此列，见下方单独断言）
        let stmt_kinds: Vec<Block> = vec![
            Block::new("text_print", "输出", [255,159,10], "1"),
            Block::new("time_wait", "等待", [255,159,10], "100"),
            Block::new("if", "如果", [255,159,10], "真"),
            Block::new("repeat", "重复执行", [94,92,230], "3"),
            Block::new("while", "重复执行直到", [94,92,230], "真"),
            Block::new("for_each", "遍历", [94,92,230], ""),
            Block::new("break", "跳出循环", [94,92,230], ""),
            Block::new("continue", "继续", [94,92,230], ""),
            Block::new("list_append", "向", [175,82,222], ""),
            Block::var_block("var_set", "设 A 为".into(), [255,55,95], "0", "A"),
            Block::var_block("var_change", "A 增加".into(), [255,55,95], "1", "A"),
            Block::var_block("module_call", "调用 f".into(), [0,168,150], "", "f"),
            Block::new("ext_car_forward", "小车前进 速度", [231,76,60], "50"),
            Block::new("ext_car_stop", "小车停止", [231,76,60], ""),
            Block::new("ext_led_on", "点亮LED 亮度", [255,193,7], "80"),
            Block::new("ext_servo_angle", "舵机转到 角度", [63,81,181], "90"),
        ];
        for drag0 in &stmt_kinds {
            let mut hat = Block::new("program_start", "程序开始", [255,191,0], "");
            hat.x = 200.0; hat.y = 200.0;
            let mut ts = Vec::new();
            collect_targets(&hat, egui::pos2(200.0, 200.0), 0,
                            &mut Vec::new(), &mut ts);
            // 自上而下压到帽子头部（底边未到帽子底边下方）
            let t = find_snap(&ts, drag0, egui::pos2(200.0, 180.0))
                .unwrap_or_else(|| panic!("{} 应吸附到帽子下方", drag0.kind));
            assert!(t.kind == SnapKind::HatNext, "{} 应走帽子下方捕获", drag0.kind);
            let mut drag = drag0.clone(); drag.x = 200.0; drag.y = 180.0;
            let mut canvas = vec![hat, drag];
            let idx = apply_snap(&mut canvas, 1, &t)
                .unwrap_or_else(|| panic!("{} 应真连接帽子", drag0.kind));
            assert_eq!(canvas.len(), 1);
            assert_eq!(canvas[idx].kind, "program_start");
            assert_eq!(canvas[idx].next.as_ref().map(|b| b.kind.as_str()),
                       Some(drag0.kind.as_str()),
                       "{} 应接在帽子下方", drag0.kind);
        }
        // 多层嵌套大链拖向帽子：链宽远超帽子时顶边中点在帽子捕获区
        // 外，左缘对齐也必须能吸（此前只能反过来拖帽子到大链上方）
        let mut nested = Block::new("if_else", "如果否则", [255,159,10], "");
        for _ in 0..5 {
            let mut outer = Block::new("if_else", "如果否则", [255,159,10], "");
            outer.body = Some(Box::new(nested));
            nested = outer;
        }
        let mut hat = Block::new("program_start", "程序开始", [255,191,0], "");
        hat.x = 200.0; hat.y = 200.0;
        assert!(nested.chain_width() > hat.width() + 80.0,
                "嵌套链应明显宽于帽子：{} vs {}",
                nested.chain_width(), hat.width());
        let mut ts = Vec::new();
        collect_targets(&hat, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts);
        for pos in [egui::pos2(200.0, 180.0), egui::pos2(200.0, 244.0)] {
            let t = find_snap(&ts, &nested, pos)
                .expect("左缘对齐的多层嵌套链应吸附到帽子下方");
            assert!(t.kind == SnapKind::HatNext);
        }
        assert!(find_snap(&ts, &nested, egui::pos2(240.0, 244.0)).is_none(),
                "左缘偏离帽子 40px 不应吸附");
        // 定义不参与普通吸附：压到帽子（已有链）上不插入，
        // 语句也不能插入定义上方/接定义下方；但积木可吸进定义腔打包
        let mut hat = Block::new("program_start", "程序开始", [255,191,0], "");
        hat.x = 200.0; hat.y = 200.0;
        hat.next = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "1")));
        let mut ts = Vec::new();
        collect_targets(&hat, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts);
        let def = Block::var_block("module_def", "定义 f".into(),
                                   [0,168,150], "", "f");
        assert!(find_snap(&ts, &def, egui::pos2(200.0, 180.0)).is_none(),
                "定义不应插入帽子下方");
        let mut def2 = Block::var_block("module_def", "定义 g".into(),
                                        [0,168,150], "", "g");
        def2.x = 200.0; def2.y = 244.0;
        let mut ts = Vec::new();
        collect_targets(&def2, egui::pos2(200.0, 244.0), 0,
                        &mut Vec::new(), &mut ts);
        assert!(!ts.iter().any(|t| t.kind == SnapKind::Before
                                 || t.kind == SnapKind::Next),
                "定义上方/下方不应生成普通吸附目标");
        let stmt = Block::new("text_print", "输出", [255,159,10], "1");
        assert!(find_snap(&ts, &stmt, egui::pos2(200.0, 200.0)).is_none(),
                "语句不应插入定义上方");
        assert!(find_snap(&ts, &stmt,
                          egui::pos2(200.0, 244.0 + def2.height())).is_none(),
                "语句不应接定义下方");
        // 腔内打包照常：语句吸进定义 body 并真连接
        let t = find_snap(&ts, &stmt,
                          egui::pos2(200.0 + INDENT, 244.0 + BLOCK_H))
            .expect("语句应吸进定义腔");
        assert!(t.kind == SnapKind::Body);
        let mut canvas = vec![def2, stmt];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应真连接定义腔");
        assert_eq!(canvas[idx].body.as_ref().map(|b| b.kind.as_str()),
                   Some("text_print"));
        // 表达式自上而下压到头部上方即入槽（数学/数据/变量/模块/传感器）
        let expr_cases: Vec<(Block, Block)> = vec![
            (Block::new("text_print", "输出", [255,159,10], ""),
             Block::new("math_number", "数字", [48,209,88], "50")),
            (Block::new("if", "如果", [255,159,10], ""),
             Block::new("compare", "比较", [48,209,88], "<")),
            (Block::new("repeat", "重复执行", [94,92,230], ""),
             Block::var_block("var_get", "变量 A".into(), [255,55,95], "", "A")),
            (Block::var_block("var_set", "设 A 为".into(), [255,55,95], "", "A"),
             Block::new("ext_sensor_ultrasonic", "超声波距离", [0,172,193], "")),
            (Block::var_block("module_call", "调用 f".into(), [0,168,150], "", "f"),
             Block::var_block("module_call_expr", "调用 f".into(), [0,168,150], "", "f")),
            (Block::new("ext_car_forward", "小车前进 速度", [231,76,60], ""),
             Block::new("list_len", "长度", [175,82,222], "")),
            (Block::new("while", "重复执行直到", [94,92,230], ""),
             Block::new("ext_sensor_button", "按键按下", [0,172,193], "")),
        ];
        for (host0, drag0) in &expr_cases {
            let mut host = host0.clone(); host.x = 200.0; host.y = 200.0;
            let mut ts = Vec::new();
            collect_targets(&host, egui::pos2(200.0, 200.0), 0,
                            &mut Vec::new(), &mut ts);
            // 左对齐、底边贴头部顶边自上而下（前端远离槽中心）
            let t = find_snap(&ts, drag0, egui::pos2(200.0, 200.0 - EXPR_H))
                .unwrap_or_else(|| panic!("{} 应入 {} 槽", drag0.kind, host0.kind));
            assert!(t.kind == SnapKind::HeaderInput);
            let mut canvas = vec![host, drag0.clone()];
            let idx = apply_snap(&mut canvas, 1, &t).expect("表达式应真入槽");
            assert_eq!(canvas[idx].input.as_ref().map(|b| b.kind.as_str()),
                       Some(drag0.kind.as_str()));
        }
        // 双槽头部捕获按横向位置选左/右槽
        let cmp = Block::new("compare", "比较", [48,209,88], "<");
        let mut ts = Vec::new();
        collect_targets(&cmp, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts);
        let var_a = Block::var_block("var_get", "变量 A".into(),
                                     [255,55,95], "", "A");
        let t = find_snap(&ts, &var_a, egui::pos2(200.0, 200.0 - EXPR_H))
            .expect("应入比较左槽");
        assert_eq!(t.path.last(), Some(&2));
        let right = cmp.cmp_right_rect(egui::pos2(200.0, 200.0));
        let t = find_snap(&ts, &var_a,
                          egui::pos2(right.center().x - 2.0, 200.0 - EXPR_H))
            .expect("应入比较右槽");
        assert_eq!(t.path.last(), Some(&3));
        // 语句自上而下压到独立表达式：表达式收进参数槽
        let mut num = Block::new("math_number", "数字", [48,209,88], "50");
        num.x = 200.0; num.y = 244.0;
        let mut ts = Vec::new();
        collect_targets(&num, egui::pos2(200.0, 244.0), 0,
                        &mut Vec::new(), &mut ts);
        let stmt = Block::new("text_print", "输出", [255,159,10], "");
        let t = find_snap(&ts, &stmt, egui::pos2(200.0, 200.0))
            .expect("语句应收独立数字块");
        assert!(t.kind == SnapKind::AdoptInput);
        let mut canvas = vec![num, stmt];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应真收进参数槽");
        assert_eq!(canvas.len(), 1);
        assert_eq!(canvas[idx].input.as_ref().map(|b| b.kind.as_str()),
                   Some("math_number"));
    }

    #[test]
    fn ai_assistant_user_configured() {
        // AI 显示在模块面板、默认关闭、服务商齐全、无模型预置启用
        let mut settings = AiSettings::default();
        assert!(!settings.assistant_on);
        let names: Vec<&str> = settings.providers.iter()
            .map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["Kilo Code", "DeepSeek", "通义千问",
                                "OpenAI", "Ollama", "自定义"]);
        assert!(settings.providers.iter().all(|p| p.models.is_empty()
            && p.enabled_models.is_empty() && p.default_model.is_empty()));
        assert!(settings.validate().is_err());
        // 默认 SOUL 内嵌：助教人格、给提示不给答案
        assert!(settings.soul.contains("RobotBlocks AI 助教"));
        assert!(settings.soul.contains("给提示，不给完整答案"));
        assert_eq!(settings.soul, DEFAULT_SOUL);
        // Base URL 拼 /models 与 /chat/completions，容忍填完整地址
        assert_eq!(ai_endpoint("http://localhost:11434/v1/", "models"),
                   "http://localhost:11434/v1/models");
        assert_eq!(ai_endpoint(
            "https://api.kilo.ai/api/gateway/chat/completions", "models"),
            "https://api.kilo.ai/api/gateway/models");
        // 拉取/手填后勾选启用 + 选默认才可开启
        let provider = settings.provider_mut().unwrap();
        provider.models = vec!["kilo-auto/free".into()];
        assert!(settings.validate().is_err());
        let provider = settings.provider_mut().unwrap();
        provider.enabled_models = vec!["kilo-auto/free".into()];
        provider.default_model = "kilo-auto/free".into();
        assert!(settings.validate().is_ok());
        // /models 解析：data[].id / models[] / 错误如实返回
        assert_eq!(parse_ai_models(
            r#"{"data":[{"id":"b"},{"id":"a"},{"id":"a"}]}"#).unwrap(),
            vec!["a".to_string(), "b".to_string()]);
        assert_eq!(parse_ai_models(
            r#"{"models":[{"name":"llama3.1"}]}"#).unwrap(),
            vec!["llama3.1".to_string()]);
        assert!(parse_ai_models(r#"{"error":{"message":"bad key"}}"#)
            .unwrap_err().contains("bad key"));
        // 请求体用默认模型；聊天响应字符串/分段/错误都如实解析
        let payload = ai_payload("my-model",
            &[("user".into(), "你好".into())], 400);
        assert_eq!(payload["model"], "my-model");
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"message":{"content":" 答案 "}}]}"#).unwrap(),
            "答案");
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"message":{"content":[{"text":"你"},{"text":"好"}]}}]}"#)
            .unwrap(), "你好");
        assert!(parse_ai_response(
            r#"{"error":{"message":"bad key"}}"#).unwrap_err()
            .contains("bad key"));
        // 推理模型：content 空、只有 reasoning_content，正常结束时用它作答
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"finish_reason":"stop","message":{"content":"","reasoning_content":" 思考后答案 "}}]}"#)
            .unwrap(), "思考后答案");
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"message":{"content":null,"reasoning":"答案2"}}]}"#)
            .unwrap(), "答案2");
        // content 分段数组变体 + think 标签剥离
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"message":{"content":[{"type":"output_text","text":"<think>想</think>好"}]}}]}"#)
            .unwrap(), "好");
        // 空 content + finish_reason=length：报错带原因和响应摘要
        let err = parse_ai_response(
            r#"{"choices":[{"finish_reason":"length","message":{"content":"","reasoning_content":"想了很久"}}]}"#)
            .unwrap_err();
        assert!(err.contains("finish_reason=length") && err.contains("响应摘要"));
        // 完全空响应：报错带摘要方便排查
        let err = parse_ai_response(r#"{"choices":[]}"#).unwrap_err();
        assert!(err.contains("响应摘要") && err.contains("choices"));
        // 模型筛选：免费判定 + 搜索/只看免费/只看已启用叠加
        assert!(model_is_free("kilo-auto/free"));
        assert!(model_is_free("nvidia/nemotron-3.5-lightning:free"));
        assert!(model_is_free("reflection/beam-free"));
        assert!(!model_is_free("gpt-4o"));
        assert!(!model_is_free("acme/freedom-1"));
        let enabled = vec!["kilo-auto/free".to_string()];
        assert!(model_matches_filter("kilo-auto/free", "kilo",
                                     true, true, false, &enabled));
        assert!(!model_matches_filter("openrouter/free", "",
                                      true, true, false, &enabled));
        assert!(!model_matches_filter("nvidia/nemotron:free", "gpt",
                                      false, false, false, &enabled));
        assert!(model_matches_filter("nvidia/nemotron:free",
                                     "nvidia free", true, false, false,
                                     &enabled));
        // 推理判定 + 只看非推理筛选
        assert!(model_is_reasoning(
            "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning:free"));
        assert!(model_is_reasoning("deepseek/deepseek-r1:free"));
        assert!(model_is_reasoning("openai/o1-mini"));
        assert!(model_is_reasoning("qwen/qwq-32b"));
        assert!(model_is_reasoning("acme/thinking-v2"));
        assert!(!model_is_reasoning("kilo-auto/free"));
        assert!(!model_is_reasoning("nvidia/nemotron-3.5-lightning:free"));
        assert!(!model_is_reasoning("acme/turbo1-pro1"));
        assert!(!model_matches_filter("deepseek/deepseek-r1:free", "",
                                      true, false, true, &enabled));
        assert!(model_matches_filter("kilo-auto/free", "",
                                     true, false, true, &enabled));
        // 小闪电单测：延迟格式 + 缓存键随 Base URL 变化失效
        assert_eq!(format_latency(320), "320 ms");
        assert_eq!(format_latency(1500), "1.5 s");
        let mut provider = AiProviderConfig::new(
            "kilo", "Kilo Code", "https://api.kilo.ai/api/gateway");
        let key1 = ai_model_test_key(&provider, "kilo-auto/free");
        provider.base_url = "https://example.com/v1".into();
        assert_ne!(key1, ai_model_test_key(&provider, "kilo-auto/free"));
    }

    #[test]
    fn reset_centers_blocks_geometric_center() {
        let canvas = egui::Rect::from_min_size(
            egui::pos2(200.0, 100.0), egui::vec2(800.0, 600.0));
        // 无积木：pan 归零
        assert_eq!(reset_view_pan(canvas, &[]), egui::Vec2::ZERO);
        assert_eq!(blocks_geometric_center(&[]), None);
        // 两条链散布：几何中心 = 包围盒并集中心，复位后落在画布中心
        let mut a = Block::new("text_print", "输出", [255,159,10], "1");
        a.x = -300.0; a.y = 500.0;
        let mut b = Block::new("text_print", "输出", [255,159,10], "2");
        b.x = 900.0; b.y = -200.0;
        let blocks = vec![a, b];
        let center = blocks_geometric_center(&blocks).unwrap();
        let expect = egui::pos2(
            (-300.0 + 900.0 + blocks[1].chain_width()) / 2.0,
            (-200.0 + 500.0 + blocks[0].chain_height()) / 2.0);
        assert_eq!(center, expect);
        let pan = reset_view_pan(canvas, &blocks);
        // zoom=1 时几何中心的屏幕坐标应正好是画布中心
        assert_eq!(canvas.min + pan + center.to_vec2(), canvas.center());
    }

    #[test]
    fn ui_language_english_categories() {
        let en_cats = categories_lang(true);
        let names: Vec<&str> = en_cats.iter()
            .map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Hardware", "Sensing", "Logic", "Loops",
                           "Math", "Data", "Variables", "Modules"]);
        // kind/value 内部值不变：逻辑与 value 仍存中文
        let logic_op = &en_cats[2].sections[2].blocks[0];
        assert_eq!(logic_op.kind, "logic_op");
        assert_eq!(logic_op.value, "与");
        assert_eq!(variable_blocks_lang("A", true)[0].label, "set A to");
        assert_eq!(module_blocks_lang("run", true)[0].label, "define run");
        assert_eq!(categories_lang(false)[2].name, "逻辑");
    }

    #[test]
    fn update_tmp_in_temp_dir() {
        let tmp = update_tmp_path();
        assert_eq!(tmp.parent(), Some(std::env::temp_dir().as_path()));
        assert!(tmp.file_name().unwrap().to_string_lossy()
            .starts_with("robot-blocks-update-"));
        assert!(tmp.to_string_lossy().ends_with(".exe.new"));
    }

    #[test]
    fn cat_bar_adaptive_width() {
        // 两字分类（硬件/逻辑…）按钮收窄到 70，栏宽 86（原 116）
        assert_eq!(cat_button_width("硬件"), 70.0);
        assert_eq!(cat_panel_width(&["硬件".into(), "逻辑".into()]), 86.0);
        // 长扩展名自动放宽，不截断
        assert!(cat_button_width("智能小车") > cat_button_width("硬件"));
        assert!(cat_panel_width(&["硬件".into(), "智能小车".into()]) > 86.0);
    }
}
