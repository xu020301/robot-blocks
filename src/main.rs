//! RobotBlocks 全 Rust 原生版
//! 界面 egui（纯 Rust GUI），积木编辑器自己绘制：分类栏、子功能面板、
//! 画布拖拽、代码生成、试运行。无网页、无 Blockly。

use eframe::egui;
use serde::{Deserialize, Serialize};

// ---------- 积木数据模型 ----------
#[derive(Clone, Serialize, Deserialize, Debug)]
struct Block {
    kind: String,          // 积木类型，如 motor_move
    label: String,         // 显示文字
    colour: [u8; 3],       // 颜色
    value: String,         // 参数值（速度/角度/数值等）
    x: f32,
    y: f32,
    next: Option<Box<Block>>, // 下方连接的积木
}

impl Block {
    fn new(kind: &str, label: &str, colour: [u8; 3], value: &str) -> Self {
        Self { kind: kind.into(), label: label.into(), colour, value: value.into(),
               x: 0.0, y: 0.0, next: None }
    }
    /// 生成 MicroPython 代码（与旧版逻辑一致）
    fn code(&self, indent: usize) -> String {
        let pad = "  ".repeat(indent);
        let line = match self.kind.as_str() {
            "motor_forward" => format!("car.forward({})", self.value),
            "motor_backward" => format!("car.backward({})", self.value),
            "motor_turn_left" => format!("car.turn_left({})", self.value),
            "motor_turn_right" => format!("car.turn_right({})", self.value),
            "motor_stop" => "car.stop()".into(),
            "servo_angle" => format!("servo[0].angle({})", self.value),
            "time_wait" => format!("time.sleep_ms({})", self.value),
            "text_print" => format!("print({})", self.value),
            "var_set" => format!("A = {}", self.value),
            "var_change" => format!("A += {}", self.value),
            _ => format!("# {}", self.label),
        };
        let mut out = format!("{pad}{line}\n");
        if let Some(next) = &self.next {
            out.push_str(&next.code(indent));
        }
        out
    }
    /// 试运行：真正按代码逻辑执行，硬件调用为模拟并标注
    fn run(&self, vars: &mut std::collections::HashMap<String, f64>, out: &mut Vec<String>) {
        match self.kind.as_str() {
            "motor_forward" => out.push(format!("🚗 小车前进 速度 {}", self.value)),
            "motor_backward" => out.push(format!("🚗 小车后退 速度 {}", self.value)),
            "motor_turn_left" => out.push(format!("↩ 左转 {}°", self.value)),
            "motor_turn_right" => out.push(format!("↪ 右转 {}°", self.value)),
            "motor_stop" => out.push("🛑 小车停止".into()),
            "servo_angle" => out.push(format!("🦾 舵机转到 {}°", self.value)),
            "time_wait" => out.push(format!("⏱ 等待 {} 毫秒", self.value)),
            "text_print" => {
                let v = vars.get("A").map(|v| v.to_string()).unwrap_or_else(|| "None（空值）".into());
                out.push(format!("🖨 {v}"));
            }
            "var_set" => { vars.insert("A".into(), self.value.parse().unwrap_or(0.0)); }
            "var_change" => {
                let cur = vars.get("A").copied().unwrap_or(0.0);
                vars.insert("A".into(), cur + self.value.parse::<f64>().unwrap_or(0.0));
            }
            _ => {}
        }
        if let Some(next) = &self.next {
            next.run(vars, out);
        }
    }
}

// ---------- 分类与子功能 ----------
struct Category {
    name: &'static str,
    colour: [u8; 3],
    blocks: Vec<Block>,
}

fn categories() -> Vec<Category> {
    vec![
        Category { name: "运动", colour: [10, 132, 255], blocks: vec![
            Block::new("motor_forward", "小车前进 速度", [10,132,255], "50"),
            Block::new("motor_backward", "小车后退 速度", [10,132,255], "50"),
            Block::new("motor_stop", "小车停止", [10,132,255], ""),
            Block::new("motor_turn_left", "左转 角度", [10,132,255], "90"),
            Block::new("motor_turn_right", "右转 角度", [10,132,255], "90"),
            Block::new("servo_angle", "舵机转到 角度", [10,132,255], "90"),
        ]},
        Category { name: "感知", colour: [100, 210, 255], blocks: vec![
            Block::new("ultrasonic", "超声波距离", [100,210,255], ""),
            Block::new("line_sensor", "巡线传感器", [100,210,255], ""),
            Block::new("light_sensor", "光线传感器", [100,210,255], ""),
            Block::new("button_sensor", "按键按下", [100,210,255], ""),
        ]},
        Category { name: "逻辑", colour: [255, 159, 10], blocks: vec![
            Block::new("text_print", "输出 A", [255,159,10], "A"),
            Block::new("time_wait", "等待 毫秒", [255,159,10], "1000"),
            Block::new("var_set", "设 A 为", [255,55,95], "0"),
            Block::new("var_change", "A 增加", [255,55,95], "1"),
        ]},
        Category { name: "循环", colour: [94, 92, 230], blocks: vec![
            Block::new("repeat", "重复 次", [94,92,230], "10"),
        ]},
        Category { name: "数学", colour: [48, 209, 88], blocks: vec![
            Block::new("math_number", "数字", [48,209,88], "50"),
        ]},
    ]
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
}

impl Default for App {
    fn default() -> Self {
        Self { cats: categories(), selected_cat: None, canvas: vec![],
               output: vec!["RobotBlocks 原生版就绪".into()], dark: false, undo_stack: vec![], term_input: String::new() }
    }
}

impl App {
    fn generated_code(&self) -> String {
        let mut code = String::from("from robot import car, servo\nimport time\n\n");
        for b in &self.canvas {
            code.push_str(&b.code(0));
        }
        code
    }
    fn trial_run(&mut self) {
        self.output.push("▶ 开始试运行".into());
        let mut vars = std::collections::HashMap::new();
        let blocks = self.canvas.clone();
        for b in &blocks {
            b.run(&mut vars, &mut self.output);
        }
        self.output.push("✅ 运行结束，无错误".into());
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.dark { ctx.set_visuals(egui::Visuals::dark()); }
        else { ctx.set_visuals(egui::Visuals::light()); }

        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
            if let Some(prev) = self.undo_stack.pop() { self.canvas = prev; }
        }
        // 顶栏
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("RobotBlocks");
                ui.label("v0.06");
                if ui.button(if self.dark { "☀" } else { "🌙" }).clicked() {
                    self.dark = !self.dark;
                }
                if ui.button("▶ 试运行").clicked() { self.trial_run(); }
                if ui.button("清空输出").clicked() { self.output.clear(); }
                if ui.button("↩ 撤回").clicked() {
                    if let Some(prev) = self.undo_stack.pop() { self.canvas = prev; }
                }
            });
        });

        // 右侧代码预览 + 输出
        egui::SidePanel::right("code").default_width(340.0).show(ctx, |ui| {
            ui.heading("代码预览");
            let code = self.generated_code();
            egui::ScrollArea::vertical().id_salt("code").max_height(320.0).show(ui, |ui| {
                ui.monospace(&code);
            });
            ui.separator();
            ui.heading("输出");
            egui::ScrollArea::vertical().id_salt("out").max_height(260.0).show(ui, |ui| {
                for line in &self.output {
                    ui.label(line);
                }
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
                            for line in text.lines() {
                                self.output.push(line.to_string());
                            }
                        }
                        Err(e) => self.output.push(format!("执行失败：{e}")),
                    }
                }
            }
        });

        // 左侧分类栏（自研，信号灯选中）
        egui::SidePanel::left("cats").exact_width(116.0).show(ctx, |ui| {
            for (i, cat) in self.cats.iter().enumerate() {
                let selected = self.selected_cat == Some(i);
                let colour = egui::Color32::from_rgb(cat.colour[0], cat.colour[1], cat.colour[2]);
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(100.0, 50.0), egui::Sense::click());
                let painter = ui.painter();
                let draw_rect = if selected || resp.hovered() {
                    rect.expand(2.0)
                } else { rect };
                painter.rect_filled(draw_rect, 14.0, colour);
                // 信号灯
                let lamp_pos = egui::pos2(rect.left() + 12.0, rect.center().y);
                let lamp = if selected {
                    egui::Color32::from_rgb(255, 179, 64)
                } else {
                    egui::Color32::from_rgba_unmultiplied(0, 0, 0, 70)
                };
                painter.circle_filled(lamp_pos, 3.5, lamp);
                painter.text(rect.center() + egui::vec2(8.0, 0.0),
                    egui::Align2::CENTER_CENTER, cat.name,
                    egui::FontId::proportional(16.0), egui::Color32::WHITE);
                if resp.clicked() {
                    self.selected_cat = if selected { None } else { Some(i) };
                }
                ui.add_space(8.0);
            }
        });

        // 子功能面板（贴分类栏右侧，大小固定不随画布缩放）
        if let Some(ci) = self.selected_cat {
            egui::SidePanel::left("flyout").exact_width(220.0).show(ctx, |ui| {
                ui.heading(self.cats[ci].name);
                let blocks = self.cats[ci].blocks.clone();
                for b in blocks {
                    let colour = egui::Color32::from_rgb(b.colour[0], b.colour[1], b.colour[2]);
                    let btn = egui::Button::new(
                        egui::RichText::new(format!("{} {}", b.label, b.value))
                            .color(egui::Color32::WHITE))
                        .fill(colour).rounding(10.0);
                    if ui.add_sized([200.0, 40.0], btn).clicked() {
                        self.undo_stack.push(self.canvas.clone());
                        let mut nb = b.clone();
                        nb.x = 60.0;
                        nb.y = 60.0 + self.canvas.len() as f32 * 52.0;
                        self.canvas.push(nb);
                    }
                    ui.add_space(6.0);
                }
            });
        }

        // 中央画布：积木拖拽
        egui::CentralPanel::default().show(ctx, |ui| {
            let (canvas_rect, _) = ui.allocate_exact_size(
                ui.available_size(), egui::Sense::hover());
            let painter = ui.painter_at(canvas_rect);
            // 网格背景
            let step = 24.0;
            let grid_colour = if self.dark {
                egui::Color32::from_rgba_unmultiplied(255,255,255,18)
            } else {
                egui::Color32::from_rgba_unmultiplied(0,0,0,16)
            };
            let mut gx = canvas_rect.left();
            while gx < canvas_rect.right() {
                painter.line_segment([egui::pos2(gx, canvas_rect.top()),
                    egui::pos2(gx, canvas_rect.bottom())], egui::Stroke::new(1.0, grid_colour));
                gx += step;
            }
            let mut gy = canvas_rect.top();
            while gy < canvas_rect.bottom() {
                painter.line_segment([egui::pos2(canvas_rect.left(), gy),
                    egui::pos2(canvas_rect.right(), gy)], egui::Stroke::new(1.0, grid_colour));
                gy += step;
            }
            // 积木
            let mut delete_idx: Option<usize> = None;
            for (i, block) in self.canvas.iter_mut().enumerate() {
                let pos = canvas_rect.min + egui::vec2(block.x, block.y);
                let rect = egui::Rect::from_min_size(pos, egui::vec2(220.0, 44.0));
                let resp = ui.interact(rect, egui::Id::new(("block", i)),
                    egui::Sense::click_and_drag());
                if resp.dragged() {
                    block.x += resp.drag_delta().x;
                    block.y += resp.drag_delta().y;
                }
                if resp.secondary_clicked() {
                    delete_idx = Some(i);
                }
                let colour = egui::Color32::from_rgb(
                    block.colour[0], block.colour[1], block.colour[2]);
                painter.rect_filled(rect, 10.0, colour);
                // 顶部凹口 + 底部凸口（拼接感）
                painter.rect_filled(
                    egui::Rect::from_min_size(
                        egui::pos2(rect.left() + 18.0, rect.bottom() - 2.0),
                        egui::vec2(28.0, 8.0)), 3.0, colour);
                painter.text(rect.left_center() + egui::vec2(14.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    format!("{} {}", block.label, block.value),
                    egui::FontId::proportional(15.0), egui::Color32::WHITE);
            }
            if let Some(i) = delete_idx {
                self.undo_stack.push(self.canvas.clone());
                self.canvas.remove(i);
            }
            if self.canvas.is_empty() {
                painter.text(canvas_rect.center(), egui::Align2::CENTER_CENTER,
                    "点左侧分类，添加积木到画布",
                    egui::FontId::proportional(16.0), egui::Color32::GRAY);
            }
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_title("RobotBlocks - 图形化机器人编程"),
        ..Default::default()
    };
    eframe::run_native("RobotBlocks", options,
        Box::new(|cc| {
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
