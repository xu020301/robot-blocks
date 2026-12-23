//! RobotBlocks 全 Rust 原生版 v0.07
//! 积木三种形态：语句块（上下拼接）、C形块（内部嵌套）、表达式块（嵌入参数槽）。
//! egui 自研绘制，无网页、无 Blockly。

use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const BLOCK_W: f32 = 260.0;
const BLOCK_H: f32 = 44.0;
const EXPR_W: f32 = 160.0;
const EXPR_H: f32 = 36.0;
const INDENT: f32 = 28.0;
const BOTTOM_BAR: f32 = 18.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape { Statement, CBlock, Expr }

#[derive(Clone, Serialize, Deserialize, Debug)]
struct Block {
    kind: String,
    label: String,
    colour: [u8; 3],
    value: String,
    x: f32,
    y: f32,
    next: Option<Box<Block>>,  // 下方拼接的语句链
    body: Option<Box<Block>>,  // C形块内部嵌套的语句链
    input: Option<Box<Block>>, // 参数槽里嵌入的表达式块
}

impl Block {
    fn new(kind: &str, label: &str, colour: [u8; 3], value: &str) -> Self {
        Self { kind: kind.into(), label: label.into(), colour, value: value.into(),
               x: 0.0, y: 0.0, next: None, body: None, input: None }
    }
    fn shape(&self) -> Shape {
        match self.kind.as_str() {
            "repeat" | "if" | "while" => Shape::CBlock,
            "math_number" | "var_get" | "compare" | "ultrasonic" | "line_sensor"
            | "light_sensor" | "button_sensor" => Shape::Expr,
            _ => Shape::Statement,
        }
    }
    fn has_param(&self) -> bool {
        !matches!(self.kind.as_str(), "motor_stop")
    }
    fn width(&self) -> f32 {
        if self.shape() == Shape::Expr { EXPR_W } else { BLOCK_W }
    }
    fn height(&self) -> f32 {
        match self.shape() {
            Shape::Expr => EXPR_H,
            Shape::Statement => BLOCK_H,
            Shape::CBlock => BLOCK_H
                + self.body.as_ref().map(|b| b.chain_height()).unwrap_or(BLOCK_H)
                + BOTTOM_BAR,
        }
    }
    fn chain_height(&self) -> f32 {
        self.height() + self.next.as_ref().map(|n| n.chain_height()).unwrap_or(0.0)
    }
    /// 参数槽代码：优先嵌入的表达式块，否则 value
    fn param(&self) -> String {
        match &self.input {
            Some(e) => e.expr_code(),
            None => self.value.clone(),
        }
    }
    fn expr_code(&self) -> String {
        match self.kind.as_str() {
            "math_number" => self.value.clone(),
            "var_get" => "A".into(),
            "compare" => self.value.clone(),
            "ultrasonic" => "ultrasonic.distance()".into(),
            "line_sensor" => "line_sensor.read()".into(),
            "light_sensor" => "light_sensor.read()".into(),
            "button_sensor" => "button.is_pressed()".into(),
            _ => self.value.clone(),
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
                    "var_set" => format!("A = {p}"),
                    "var_change" => format!("A += {p}"),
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
            "var_get" => vars.get("A").copied(),
            "compare" => Some(if eval_cond(&self.value, vars) { 1.0 } else { 0.0 }),
            // 传感器模拟值（试运行标注）
            "ultrasonic" => Some(30.0),
            "line_sensor" => Some(0.0),
            "light_sensor" => Some(500.0),
            "button_sensor" => Some(0.0),
            _ => parse_val(&self.value, vars),
        }
    }
    fn cond_true(&self, vars: &HashMap<String, f64>) -> bool {
        match &self.input {
            Some(e) if e.kind == "compare" => eval_cond(&e.value, vars),
            Some(e) => e.eval_expr(vars).map(|v| v != 0.0).unwrap_or(false),
            None => eval_cond(&self.value, vars),
        }
    }
    /// 试运行真执行：变量/循环/条件真跑，硬件调用模拟并标注
    fn run(&self, vars: &mut HashMap<String, f64>, out: &mut Vec<String>) {
        match self.kind.as_str() {
            "repeat" => {
                let n = self.eval_param(vars).unwrap_or(0.0) as i64;
                for _ in 0..n.max(0) {
                    if let Some(b) = &self.body { b.run(vars, out); }
                }
            }
            "if" => {
                if self.cond_true(vars) {
                    if let Some(b) = &self.body { b.run(vars, out); }
                }
            }
            "while" => {
                let mut guard = 0;
                while self.cond_true(vars) && guard < 1000 {
                    if let Some(b) = &self.body { b.run(vars, out); }
                    guard += 1;
                }
                if guard >= 1000 {
                    out.push("❌ while 循环超过 1000 次，已停止（可能死循环）".into());
                }
            }
            "motor_forward" => out.push(format!("🚗 小车前进 速度 {}", fmt_num(self.eval_param(vars)))),
            "motor_backward" => out.push(format!("🚗 小车后退 速度 {}", fmt_num(self.eval_param(vars)))),
            "motor_turn_left" => out.push(format!("↩ 左转 {}°", fmt_num(self.eval_param(vars)))),
            "motor_turn_right" => out.push(format!("↪ 右转 {}°", fmt_num(self.eval_param(vars)))),
            "motor_stop" => out.push("🛑 小车停止".into()),
            "servo_angle" => out.push(format!("🦾 舵机转到 {}°", fmt_num(self.eval_param(vars)))),
            "time_wait" => out.push(format!("⏱ 等待 {} 毫秒", fmt_num(self.eval_param(vars)))),
            "text_print" => match self.eval_param(vars) {
                Some(v) => out.push(format!("🖨 {}", fmt_num(Some(v)))),
                None => out.push("❌ 空值：变量未赋值或传感器无数据".into()),
            },
            "var_set" => {
                if let Some(v) = self.eval_param(vars) { vars.insert("A".into(), v); }
                else { out.push("❌ 空值：赋值来源未赋值".into()); }
            }
            "var_change" => {
                let cur = vars.get("A").copied().unwrap_or(0.0);
                let delta = self.eval_param(vars).unwrap_or(0.0);
                vars.insert("A".into(), cur + delta);
            }
            _ => {}
        }
        if let Some(next) = &self.next {
            next.run(vars, out);
        }
    }
    fn get_mut_path(&mut self, path: &[u8]) -> Option<&mut Block> {
        if path.is_empty() { return Some(self); }
        match path[0] {
            0 => self.next.as_mut().and_then(|n| n.get_mut_path(&path[1..])),
            1 => self.body.as_mut().and_then(|b| b.get_mut_path(&path[1..])),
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
fn eval_cond(expr: &str, vars: &HashMap<String, f64>) -> bool {
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((l, r)) = expr.split_once(op) {
            let lv = parse_val(l, vars).unwrap_or(0.0);
            let rv = parse_val(r, vars).unwrap_or(0.0);
            return match op {
                "==" => lv == rv, "!=" => lv != rv,
                "<=" => lv <= rv, ">=" => lv >= rv,
                "<" => lv < rv, _ => lv > rv,
            };
        }
    }
    parse_val(expr, vars).map(|v| v != 0.0).unwrap_or(false)
}

struct Category { name: &'static str, colour: [u8; 3], blocks: Vec<Block> }

fn categories() -> Vec<Category> {
    let m = [10,132,255]; let s = [100,210,255]; let l = [255,159,10];
    let v = [255,55,95]; let r = [94,92,230]; let g = [48,209,88];
    vec![
        Category { name: "运动", colour: m, blocks: vec![
            Block::new("motor_forward", "小车前进 速度", m, "50"),
            Block::new("motor_backward", "小车后退 速度", m, "50"),
            Block::new("motor_turn_left", "左转 角度", m, "90"),
            Block::new("motor_turn_right", "右转 角度", m, "90"),
            Block::new("motor_stop", "小车停止", m, ""),
            Block::new("servo_angle", "舵机转到 角度", m, "90"),
        ]},
        Category { name: "感知", colour: s, blocks: vec![
            Block::new("ultrasonic", "超声波距离", s, ""),
            Block::new("line_sensor", "巡线传感器", s, ""),
            Block::new("light_sensor", "光线传感器", s, ""),
            Block::new("button_sensor", "按键按下", s, ""),
        ]},
        Category { name: "逻辑", colour: l, blocks: vec![
            Block::new("if", "如果", l, "A < 10"),
            Block::new("text_print", "输出", l, "A"),
            Block::new("time_wait", "等待 毫秒", l, "1000"),
            Block::new("var_set", "设 A 为", v, "0"),
            Block::new("var_change", "A 增加", v, "1"),
        ]},
        Category { name: "循环", colour: r, blocks: vec![
            Block::new("repeat", "重复 次", r, "10"),
            Block::new("while", "当 时重复", r, "A < 10"),
        ]},
        Category { name: "数学", colour: g, blocks: vec![
            Block::new("math_number", "数字", g, "50"),
            Block::new("var_get", "变量 A", v, "A"),
            Block::new("compare", "比较", g, "A < 10"),
        ]},
    ]
}

// ---------- 吸附目标收集 ----------
#[derive(Clone, Copy, PartialEq)]
enum SnapKind { Next, Body, Input }
#[derive(Clone)]
struct SnapTarget { head: usize, path: Vec<u8>, kind: SnapKind, rect: egui::Rect }

/// 收集一个链上所有可吸附位置（画布坐标，未缩放）
fn collect_targets(block: &Block, origin: egui::Pos2, head: usize,
                   path: &mut Vec<u8>, out: &mut Vec<SnapTarget>) {
    // 参数槽（语句/C形头部右侧）
    if block.shape() != Shape::Expr && block.has_param() {
        let slot = egui::Rect::from_min_size(
            origin + egui::vec2(BLOCK_W - 110.0, 6.0), egui::vec2(102.0, 32.0));
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Input, rect: slot });
    }
    // C形内部
    if block.shape() == Shape::CBlock {
        let inner_h = block.body.as_ref().map(|b| b.chain_height()).unwrap_or(BLOCK_H);
        let inner = egui::Rect::from_min_size(
            origin + egui::vec2(INDENT, BLOCK_H), egui::vec2(BLOCK_W - INDENT, inner_h));
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Body, rect: inner });
        if let Some(body) = &block.body {
            path.push(1);
            collect_targets(body, origin + egui::vec2(INDENT, BLOCK_H), head, path, out);
            path.pop();
        }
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
                    egui::vec2(BLOCK_W, 48.0));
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

// ---------- 绘制 ----------
fn draw_block(painter: &egui::Painter, block: &Block, origin: egui::Pos2, zoom: f32) {
    let colour = egui::Color32::from_rgb(block.colour[0], block.colour[1], block.colour[2]);
    let w = block.width() * zoom;
    match block.shape() {
        Shape::Expr => {
            let rect = egui::Rect::from_min_size(origin, egui::vec2(w, EXPR_H * zoom));
            painter.rect_filled(rect, EXPR_H * zoom / 2.0, colour);
            let text = if block.value.is_empty() { block.label.clone() }
                else { format!("{} {}", block.label, block.value) };
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, text,
                egui::FontId::proportional(14.0 * zoom), egui::Color32::WHITE);
        }
        Shape::Statement | Shape::CBlock => {
            let header = egui::Rect::from_min_size(origin, egui::vec2(w, BLOCK_H * zoom));
            painter.rect_filled(header, 10.0 * zoom, colour);
            // 底部凸口
            painter.rect_filled(egui::Rect::from_min_size(
                egui::pos2(origin.x + 18.0 * zoom,
                           origin.y + block.height() * zoom - 2.0),
                egui::vec2(28.0 * zoom, 8.0 * zoom)), 3.0, colour);
            painter.text(header.left_center() + egui::vec2(14.0 * zoom, 0.0),
                egui::Align2::LEFT_CENTER, &block.label,
                egui::FontId::proportional(15.0 * zoom), egui::Color32::WHITE);
            // 参数槽
            if block.has_param() {
                let slot = egui::Rect::from_min_size(
                    origin + egui::vec2((BLOCK_W - 110.0) * zoom, 6.0 * zoom),
                    egui::vec2(102.0 * zoom, 32.0 * zoom));
                match &block.input {
                    Some(e) => {
                        let ec = egui::Color32::from_rgb(e.colour[0], e.colour[1], e.colour[2]);
                        painter.rect_filled(slot, 16.0 * zoom, ec);
                        painter.rect_stroke(slot, 16.0 * zoom,
                            egui::Stroke::new(1.5, egui::Color32::WHITE),
                            egui::StrokeKind::Inside);
                        let text = if e.value.is_empty() { e.label.clone() }
                            else { format!("{} {}", e.label, e.value) };
                        painter.text(slot.center(), egui::Align2::CENTER_CENTER, text,
                            egui::FontId::proportional(13.0 * zoom), egui::Color32::WHITE);
                    }
                    None => {
                        painter.rect_filled(slot, 16.0 * zoom,
                            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 55));
                        painter.text(slot.center(), egui::Align2::CENTER_CENTER, &block.value,
                            egui::FontId::proportional(14.0 * zoom), egui::Color32::WHITE);
                    }
                }
            }
            if block.shape() == Shape::CBlock {
                let inner_h = block.body.as_ref()
                    .map(|b| b.chain_height()).unwrap_or(BLOCK_H);
                // 左侧竖脊 + 底部横条（C形）
                painter.rect_filled(egui::Rect::from_min_size(
                    origin + egui::vec2(0.0, BLOCK_H * zoom),
                    egui::vec2(INDENT * zoom, inner_h * zoom)), 0.0, colour);
                painter.rect_filled(egui::Rect::from_min_size(
                    origin + egui::vec2(0.0, (BLOCK_H + inner_h) * zoom),
                    egui::vec2(w, BOTTOM_BAR * zoom)), 8.0 * zoom, colour);
                match &block.body {
                    Some(body) => draw_block(painter, body,
                        origin + egui::vec2(INDENT * zoom, BLOCK_H * zoom), zoom),
                    None => {
                        painter.text(
                            origin + egui::vec2((INDENT + 12.0) * zoom,
                                                (BLOCK_H + BLOCK_H / 2.0) * zoom),
                            egui::Align2::LEFT_CENTER, "把积木拖到这里",
                            egui::FontId::proportional(13.0 * zoom),
                            egui::Color32::from_rgba_unmultiplied(128, 128, 128, 180));
                    }
                }
            }
        }
    }
    if let Some(next) = &block.next {
        draw_block(painter, next, origin + egui::vec2(0.0, block.height() * zoom), zoom);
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
    selected: Option<usize>,
    zoom: f32,
    pan: egui::Vec2,
}

impl Default for App {
    fn default() -> Self {
        Self { cats: categories(), selected_cat: None, canvas: vec![],
               output: vec!["RobotBlocks v0.07 就绪".into()], dark: false,
               undo_stack: vec![], term_input: String::new(),
               selected: None, zoom: 1.0, pan: egui::Vec2::ZERO }
    }
}

impl App {
    fn snapshot(&mut self) {
        self.undo_stack.push(self.canvas.clone());
        if self.undo_stack.len() > 100 { self.undo_stack.remove(0); }
    }
    fn generated_code(&self) -> String {
        let mut code = String::from("from robot import car, servo\nimport time\n\n");
        for b in &self.canvas {
            if b.shape() != Shape::Expr { code += &b.code(0); }
        }
        code
    }
    fn trial_run(&mut self) {
        self.output.push("▶ 开始试运行".into());
        let mut vars = HashMap::new();
        let blocks = self.canvas.clone();
        for b in &blocks {
            if b.shape() != Shape::Expr { b.run(&mut vars, &mut self.output); }
        }
        self.output.push("✅ 运行结束".into());
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.set_visuals(if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
            if let Some(prev) = self.undo_stack.pop() { self.canvas = prev; }
        }

        // 顶栏：分组
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("RobotBlocks");
                ui.label("v0.07");
                ui.separator();
                if ui.button("▶ 试运行").clicked() { self.trial_run(); }
                if ui.button("↩ 撤回").clicked() {
                    if let Some(prev) = self.undo_stack.pop() { self.canvas = prev; }
                }
                ui.separator();
                if ui.button("＋").clicked() { self.zoom = (self.zoom * 1.15).min(2.5); }
                if ui.button("－").clicked() { self.zoom = (self.zoom / 1.15).max(0.4); }
                if ui.button("⌂").clicked() { self.zoom = 1.0; self.pan = egui::Vec2::ZERO; }
                if ui.button(if self.dark { "☀" } else { "🌙" }).clicked() { self.dark = !self.dark; }
                if ui.button("清空输出").clicked() { self.output.clear(); }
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
                            ui.label("参数:");
                            let mut val = self.canvas[j].value.clone();
                            if ui.add(egui::TextEdit::singleline(&mut val)
                                .desired_width(90.0)).changed() {
                                self.canvas[j].value = val;
                            }
                        }
                    }
                }
            });
            ui.add_space(4.0);
        });

        // 右侧代码预览 + 输出 + 真终端
        egui::SidePanel::right("code").default_width(350.0).show(ctx, |ui| {
            ui.add_space(6.0);
            ui.heading("代码预览");
            let code = self.generated_code();
            egui::ScrollArea::vertical().id_salt("code").max_height(300.0).show(ui, |ui| {
                ui.monospace(&code);
            });
            ui.separator();
            ui.heading("输出");
            egui::ScrollArea::vertical().id_salt("out").max_height(240.0).show(ui, |ui| {
                for line in &self.output { ui.label(line); }
            });
            ui.separator();
            ui.label("终端（系统命令）");
            let resp = ui.text_edit_singleline(&mut self.term_input);
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let cmd = self.term_input.trim().to_string();
                self.term_input.clear();
                if !cmd.is_empty() {
                    self.output.push(format!("> {cmd}"));
                    let result = if cfg!(windows) {
                        std::process::Command::new("cmd").args(["/C", &cmd]).output()
                    } else {
                        std::process::Command::new("sh").args(["-c", &cmd]).output()
                    };
                    match result {
                        Ok(o) => {
                            let text = String::from_utf8_lossy(&o.stdout).to_string()
                                + &String::from_utf8_lossy(&o.stderr);
                            for line in text.lines() { self.output.push(line.to_string()); }
                        }
                        Err(e) => self.output.push(format!("执行失败：{e}")),
                    }
                }
            }
        });

        // 左侧分类栏（信号灯）
        egui::SidePanel::left("cats").exact_width(116.0).show(ctx, |ui| {
            ui.add_space(8.0);
            for (i, cat) in self.cats.iter().enumerate() {
                let selected = self.selected_cat == Some(i);
                let colour = egui::Color32::from_rgb(cat.colour[0], cat.colour[1], cat.colour[2]);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(100.0, 50.0), egui::Sense::click());
                let painter = ui.painter();
                let draw_rect = if selected || resp.hovered() { rect.expand(2.0) } else { rect };
                painter.rect_filled(draw_rect, 14.0, colour);
                let lamp = if selected { egui::Color32::from_rgb(255,179,64) }
                    else { egui::Color32::from_rgba_unmultiplied(0,0,0,70) };
                painter.circle_filled(egui::pos2(rect.left()+12.0, rect.center().y), 3.5, lamp);
                painter.text(rect.center() + egui::vec2(8.0, 0.0),
                    egui::Align2::CENTER_CENTER, cat.name,
                    egui::FontId::proportional(16.0), egui::Color32::WHITE);
                if resp.clicked() {
                    self.selected_cat = if selected { None } else { Some(i) };
                }
                ui.add_space(8.0);
            }
        });

        // 子功能面板（固定大小，不随画布缩放）
        if let Some(ci) = self.selected_cat {
            egui::SidePanel::left("flyout").exact_width(232.0).show(ctx, |ui| {
                ui.add_space(6.0);
                ui.heading(self.cats[ci].name);
                ui.add_space(4.0);
                let blocks = self.cats[ci].blocks.clone();
                for b in blocks {
                    let colour = egui::Color32::from_rgb(b.colour[0], b.colour[1], b.colour[2]);
                    let text = if b.value.is_empty() { b.label.clone() }
                        else { format!("{} {}", b.label, b.value) };
                    let rounding = if b.shape() == Shape::Expr { 20.0 } else { 10.0 };
                    let btn = egui::Button::new(
                        egui::RichText::new(text).color(egui::Color32::WHITE))
                        .fill(colour).rounding(rounding);
                    if ui.add_sized([212.0, 42.0], btn).clicked() {
                        self.snapshot();
                        let mut nb = b.clone();
                        nb.x = 60.0;
                        nb.y = 60.0 + self.canvas.len() as f32 * 56.0;
                        self.canvas.push(nb);
                        self.selected = Some(self.canvas.len() - 1);
                    }
                    ui.add_space(6.0);
                }
            });
        }

        // 中央画布
        egui::CentralPanel::default().show(ctx, |ui| {
            let (canvas_rect, bg_resp) = ui.allocate_exact_size(
                ui.available_size(), egui::Sense::click_and_drag());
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
            let trash_rect = egui::Rect::from_min_size(
                egui::pos2(canvas_rect.right() - 68.0, canvas_rect.bottom() - 68.0),
                egui::vec2(54.0, 54.0));
            painter.rect_filled(trash_rect, 14.0,
                egui::Color32::from_rgba_unmultiplied(255, 59, 48, 45));
            painter.text(trash_rect.center(), egui::Align2::CENTER_CENTER, "🗑",
                egui::FontId::proportional(24.0), egui::Color32::WHITE);

            // 先收集动作，遍历后执行（避免借用冲突）
            enum Action { Delete(usize), Snap(usize, SnapTarget) }
            let mut action: Option<Action> = None;
            let mut any_block_dragged = false;
            let zoom = self.zoom;
            let pan = self.pan;
            for i in 0..self.canvas.len() {
                let (bx, by, bw, bh) = {
                    let b = &self.canvas[i];
                    (b.x, b.y, b.width(), b.chain_height())
                };
                let pos = canvas_rect.min + pan + egui::vec2(bx, by) * zoom;
                let rect = egui::Rect::from_min_size(pos, egui::vec2(bw * zoom, bh * zoom));
                let resp = ui.interact(rect, egui::Id::new(("block", i)),
                    egui::Sense::click_and_drag());
                if resp.clicked() || resp.drag_started() { self.selected = Some(i); }
                if resp.dragged() {
                    any_block_dragged = true;
                    self.canvas[i].x += resp.drag_delta().x / zoom;
                    self.canvas[i].y += resp.drag_delta().y / zoom;
                }
                if resp.secondary_clicked() {
                    action = Some(Action::Delete(i));
                }
                if resp.drag_stopped() {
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
                                &[SnapKind::Input]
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
                let block_clone = self.canvas[i].clone();
                draw_block(&painter, &block_clone, pos, zoom);
                if self.selected == Some(i) {
                    painter.rect_stroke(rect.expand(3.0), 12.0,
                        egui::Stroke::new(3.0, egui::Color32::from_rgb(255, 179, 64)),
                        egui::StrokeKind::Outside);
                }
            }

            if !any_block_dragged { self.pan += bg_pan; }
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
                    if let Some(host) = self.canvas[t].get_mut_path(&target.path) {
                        match target.kind {
                            SnapKind::Next => append_next(host, dragged),
                            SnapKind::Body => match &mut host.body {
                                Some(body) => append_next(body, dragged),
                                None => host.body = Some(Box::new(dragged)),
                            },
                            SnapKind::Input => {
                                evicted = host.input.take().map(|b| *b);
                                host.input = Some(Box::new(dragged));
                            }
                        }
                    }
                    if let Some(mut old) = evicted {
                        old.x = self.canvas[t].x + BLOCK_W + 24.0;
                        old.y = self.canvas[t].y;
                        self.canvas.push(old);
                    }
                    self.selected = Some(t);
                }
                None => {}
            }

            if self.canvas.is_empty() {
                painter.text(canvas_rect.center(), egui::Align2::CENTER_CENTER,
                    "点左侧分类添加积木；语句拖到积木下方拼接，拖进 C 形块内部嵌套，表达式拖到参数槽",
                    egui::FontId::proportional(15.0), egui::Color32::GRAY);
            }
        });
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
