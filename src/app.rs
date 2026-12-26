//! 界面与应用状态：App 结构、面板/菜单绘制、设置与项目保存。

use crate::*;

pub(crate) const VERSION: &str = "1.10";

/// AI 悬浮助手与模块面板共用启动开关：开启后显示右下角入口，
/// 对话、查错与代码生成均与「AI 助手配置」使用同一模型和流程。
pub(crate) fn ai_floating_assistant_visible(assistant_on: bool) -> bool {
    assistant_on
}

/// 悬浮助手的一条对话：消息、未发送草稿与最近用量彼此独立，
/// 切换对话不会串历史；标题取首条用户消息，空对话显示本地化名称。
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct AiConversation {
    #[serde(default)]
    pub(crate) id: u64,
    #[serde(default)]
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) messages: Vec<(bool, String)>, // (是否用户, 内容)
    #[serde(default)]
    pub(crate) input: String,
    #[serde(default)]
    pub(crate) last_usage: String,
}

impl AiConversation {
    pub(crate) fn new(id: u64) -> Self {
        Self { id, title: String::new(), messages: Vec::new(),
               input: String::new(), last_usage: String::new() }
    }
    pub(crate) fn display_title(&self, en: bool) -> String {
        if self.title.trim().is_empty() {
            if en { "New chat".into() } else { "新对话".into() }
        } else { self.title.clone() }
    }
    pub(crate) fn is_blank(&self) -> bool {
        self.messages.is_empty() && self.input.trim().is_empty()
    }
}

/// 对话标题：首条用户消息压成一行并截断，长需求不撑列表。
pub(crate) fn ai_conversation_title(prompt: &str) -> String {
    let one_line = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut title: String = one_line.chars().take(28).collect();
    if one_line.chars().count() > 28 { title.push('…'); }
    title
}

/// 列表文字按估算宽度截断（与气泡同一把字宽尺），不靠布局硬裁。
pub(crate) fn ai_truncate_to_width(text: &str, max_width: f32) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    let mut width = 0.0_f32;
    for c in one_line.chars() {
        let w = ai_char_width(c);
        if width + w > max_width { break; }
        out.push(c);
        width += w;
    }
    if out.chars().count() < one_line.chars().count() {
        while !out.is_empty()
            && width + ai_char_width('…') > max_width {
            if let Some(c) = out.pop() { width -= ai_char_width(c); }
        }
        out.push('…');
    }
    out
}

/// 恢复对话时统一修复 id/当前项/上限：旧设置无对话、坏 id、
/// 当前项已删都落到一条可用对话，启动不崩也不丢已有历史。
pub(crate) fn normalize_ai_conversations(
    mut conversations: Vec<AiConversation>,
    active_id: u64, next_id: u64)
    -> (Vec<AiConversation>, u64, u64) {
    conversations.truncate(50);
    let mut max_id = conversations.iter().map(|c| c.id).max().unwrap_or(0);
    let mut seen = std::collections::HashSet::new();
    for conversation in &mut conversations {
        if conversation.id == 0 || !seen.insert(conversation.id) {
            max_id += 1;
            conversation.id = max_id;
            seen.insert(conversation.id);
        }
        if conversation.messages.len() > 200 {
            let keep_from = conversation.messages.len() - 200;
            conversation.messages.drain(..keep_from);
        }
        if conversation.title.trim().is_empty() {
            if let Some((_, first)) = conversation.messages.iter()
                    .find(|(is_user, _)| *is_user) {
                conversation.title = ai_conversation_title(first);
            }
        }
    }
    let mut next = next_id.max(max_id + 1).max(1);
    if conversations.is_empty() {
        conversations.push(AiConversation::new(next));
        next += 1;
    }
    let active = if conversations.iter().any(|c| c.id == active_id) {
        active_id
    } else { conversations[0].id };
    (conversations, active, next)
}

/// 新建对话：当前已是空白对话时直接复用，避免连点堆一串空对话；
/// 否则新对话插到列表最前并切换过去。返回 (当前 id, 下一 id)。
pub(crate) fn ai_conversation_create(
    conversations: &mut Vec<AiConversation>,
    active_id: u64, next_id: u64) -> (u64, u64) {
    if let Some(active) = conversations.iter()
            .find(|c| c.id == active_id) {
        if active.is_blank() { return (active_id, next_id); }
    }
    let id = next_id.max(1);
    conversations.insert(0, AiConversation::new(id));
    conversations.truncate(50);
    (id, id + 1)
}

/// 删除对话：删当前项时切到剩余列表第一条；全删完自动留一条
/// 空白对话，面板永远有当前对话可发。返回 (当前 id, 下一 id)。
pub(crate) fn ai_conversation_delete(
    conversations: &mut Vec<AiConversation>,
    active_id: u64, delete_id: u64, next_id: u64) -> (u64, u64) {
    conversations.retain(|c| c.id != delete_id);
    if conversations.is_empty() {
        let id = next_id.max(1);
        conversations.push(AiConversation::new(id));
        return (id, id + 1);
    }
    let active = if active_id == delete_id
        || !conversations.iter().any(|c| c.id == active_id) {
        conversations[0].id
    } else { active_id };
    (active, next_id)
}

/// 向指定对话追加消息；对话已被删除时返回 false，结果不复活它。
/// 首条用户消息同时定标题。
pub(crate) fn ai_conversation_push(
    conversations: &mut [AiConversation], id: u64,
    is_user: bool, text: String) -> bool {
    let Some(conversation) = conversations.iter_mut()
        .find(|c| c.id == id) else { return false };
    if is_user && conversation.title.trim().is_empty() {
        conversation.title = ai_conversation_title(&text);
    }
    conversation.messages.push((is_user, text));
    if conversation.messages.len() > 200 {
        let keep_from = conversation.messages.len() - 200;
        conversation.messages.drain(..keep_from);
    }
    true
}

/// AI 助手 / AI 生成代码的输入框固定尺寸：
/// 框体不随内容行数、最长行或面板拉宽而无限延长，长内容
/// 只在框内裁剪/滚动；容器比固定尺寸还窄时才收窄防溢出。
/// 代码反向生成框不固定，见 code_reverse_input。
pub(crate) const AI_FIXED_INPUT_WIDTH: f32 = 480.0;
pub(crate) const AI_FIXED_SHORT_INPUT_WIDTH: f32 = 400.0;
pub(crate) const AI_CHAT_INPUT_WIDTH: f32 = 328.0;
/// 悬浮聊天区右侧滑块占位：消息内容宽恒扣这 14px，
/// 滑块常显也不会因消息多少出现/消失而挤动气泡。
pub(crate) const AI_CHAT_SCROLLBAR_WIDTH: f32 = 14.0;
pub(crate) const AI_PROMPT_INPUT_HEIGHT: f32 = 56.0;
pub(crate) const AI_SOUL_INPUT_HEIGHT: f32 = 168.0;

pub(crate) fn fixed_input_length(available: f32, fixed: f32) -> f32 {
    available.max(0.0).min(fixed)
}

/// 生成状态内联预览的显示宽度上限（汉字按 2、其它字符按 1）。
/// 完整报错/结果进输出栏，按钮旁和反向窗口只显示一小段，
/// 长文本不再把窗口横向拉长。
pub(crate) const STATUS_MSG_PREVIEW_MAX_WIDTH: usize = 64;
pub(crate) const STATUS_MSG_PREVIEW_WIDTH: usize = 56;

fn status_msg_char_width(c: char) -> usize {
    if (c as u32) > 0x2e7f { 2 } else { 1 }
}

pub(crate) fn status_msg_preview(msg: &str,
                                  detail_in_output: bool) -> String {
    // 内联状态只占一行：换行和连续空白先压成单个空格
    let one_line = msg.split_whitespace().collect::<Vec<_>>().join(" ");
    let width: usize = one_line.chars()
        .map(status_msg_char_width).sum();
    if width <= STATUS_MSG_PREVIEW_MAX_WIDTH {
        return one_line;
    }
    let mut preview = String::new();
    let mut preview_width = 0usize;
    for c in one_line.chars() {
        let char_width = status_msg_char_width(c);
        if preview_width + char_width > STATUS_MSG_PREVIEW_WIDTH {
            break;
        }
        preview.push(c);
        preview_width += char_width;
    }
    let preview = preview.trim_end_matches(|c| matches!(c,
        ' ' | '，' | '。' | '；' | '：' | ',' | '.' | ';' | ':'));
    if detail_in_output {
        format!("{preview}… 详情见输出栏")
    } else {
        format!("{preview}…")
    }
}

/// 终端快捷「串口监视」开关：返回 (是否显示, 是否刚打开)。
/// 打开当帧必须置 just_opened：按钮在监视窗口外，
/// 同帧点外关闭判定会把刚打开的窗口误关。
pub(crate) fn serial_monitor_toggle(showing: bool) -> (bool, bool) {
    (!showing, !showing)
}

/// 固定宽高多行输入框：外层滚动视口钉死宽高，内层 TextEdit
/// 只按固定宽换行、内容再长也只在视口内滚动，不撑大面板。
pub(crate) fn fixed_multiline_input(ui: &mut egui::Ui, id_salt: &str,
                                     text: &mut String, hint: &str,
                                     fixed_size: egui::Vec2, rows: usize,
                                     monospace: bool,
                                     always_scroll: bool)
    -> egui::Response {
    let size = egui::vec2(
        fixed_input_length(ui.available_width(), fixed_size.x),
        fixed_size.y);
    // 给右侧滚动条留位，框体右缘不被滚动条压住
    let edit_w = (size.x - 14.0).max(40.0);
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .min_scrolled_width(size.x)
        .max_width(size.x)
        .min_scrolled_height(size.y)
        .max_height(size.y);
    if always_scroll {
        scroll = scroll.scroll_bar_visibility(
            egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible);
    }
    scroll.show(ui, |ui| {
        let mut edit = egui::TextEdit::multiline(text)
            .hint_text(hint)
            .desired_rows(rows)
            .desired_width(edit_w);
        if monospace {
            edit = edit.font(egui::TextStyle::Monospace);
        }
        ui.add_sized([edit_w, size.y], edit)
    }).inner
}

/// 代码反向生成框视口：不固定宽高，吃满面板剩余可用区
/// （只留 8px 底部间距余量防溢出），面板拉多大框跟多大，
/// 右侧滚动条因此吸附在面板右缘，不悬在框体中间。
pub(crate) fn code_input_viewport(available: egui::Vec2) -> egui::Vec2 {
    egui::vec2(available.x.max(80.0),
               (available.y - 8.0).max(80.0))
}

/// 代码反向生成框内容尺寸：长行不换行，内容宽按最长行估算
/// （等宽字 ASCII 一单位、汉字两单位、Tab 四单位，宁宽勿窄
/// 防 TextEdit 按 desired_width 折行），内容高按行数估算；
/// 短代码时内容正好填满视口内区（扣滚动条占位）。
pub(crate) fn code_input_content_size(viewport: egui::Vec2,
                                      text: &str) -> egui::Vec2 {
    let longest = text.split('\n').map(|line| {
        line.chars().map(|c| match c {
            '\t' => 4.0,
            c if c.is_ascii() => 1.0,
            _ => 2.0,
        }).sum::<f32>()
    }).fold(0.0_f32, f32::max);
    let lines = text.split('\n').count().max(1) as f32;
    egui::vec2(
        (viewport.x - 14.0).max(40.0).max(longest * 8.0 + 24.0),
        (viewport.y - 14.0).max(40.0).max(lines * 19.0 + 12.0))
}

/// 代码反向生成输入框（快速面板与模块页签共用）：
/// 视口填满面板、双向滚动条常显，右滚动条吸附右侧边栏，
/// 长代码纵向滚、超长行横向滚，不换行也不撑大面板。
pub(crate) fn code_reverse_input(ui: &mut egui::Ui, id_salt: &str,
                                 text: &mut String, hint: &str)
    -> egui::Response {
    let viewport = code_input_viewport(ui.available_size());
    let content = code_input_content_size(viewport, text);
    let rows = ((content.y / 19.0).ceil() as usize).max(1);
    egui::ScrollArea::both()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .min_scrolled_width(viewport.x)
        .max_width(viewport.x)
        .min_scrolled_height(viewport.y)
        .max_height(viewport.y)
        .scroll_bar_visibility(
            egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .show(ui, |ui| {
            let edit = egui::TextEdit::multiline(text)
                .hint_text(hint)
                .desired_rows(rows)
                .desired_width(content.x)
                .font(egui::TextStyle::Monospace);
            ui.add_sized([content.x, content.y], edit)
        }).inner
}

/// 绿色指示灯：已启用模块徽标与模块面板三点共用。
/// 三点只让当前选中的子面板发光，未选中的灯灭（灰芯、无光晕）。
pub(crate) fn module_light_color() -> egui::Color32 {
    egui::Color32::from_rgb(48, 209, 88)
}

pub(crate) fn draw_module_light(painter: &egui::Painter,
                                center: egui::Pos2, radius: f32,
                                ring: egui::Color32) {
    draw_module_light_state(painter, center, radius, ring, true, ring);
}

pub(crate) fn draw_module_light_state(painter: &egui::Painter,
                                      center: egui::Pos2, radius: f32,
                                      ring: egui::Color32, on: bool,
                                      off: egui::Color32) {
    if on {
        // 柔和光晕 + 绿色灯芯 + 窗口色描边，和已启用模块的灯一致。
        painter.circle_filled(center, radius + 2.0,
            egui::Color32::from_rgba_unmultiplied(48, 209, 88, 42));
        painter.circle_filled(center, radius, module_light_color());
    } else {
        // 未选中：灯灭，只留灰色灯芯，不发光。
        painter.circle_filled(center, radius, off);
    }
    painter.circle_stroke(center, radius,
        egui::Stroke::new(1.5_f32, ring));
}

/// 文件保存状态灯颜色：已保存绿灯、有未保存修改黄灯。
/// 文件菜单状态行是“状态 + 灯 + 同色文字”（见文件菜单状态行），
/// 文字颜色与灯共用这一判定，灯和字永远同色。
pub(crate) fn file_status_light_color(dirty: bool) -> egui::Color32 {
    if dirty {
        egui::Color32::from_rgb(255, 204, 0)
    } else {
        module_light_color()
    }
}

/// 文件保存状态文字：灯后跟的样式文字，与灯同色加粗显示。
pub(crate) fn file_status_text(dirty: bool, en: bool) -> &'static str {
    match (dirty, en) {
        (true, true) => "Unsaved",
        (true, false) => "未保存",
        (false, true) => "Saved",
        (false, false) => "已保存",
    }
}

/// 通用状态灯：柔和光晕 + 灯芯 + 窗口色描边，
/// 与模块绿灯同一画法，只是灯芯颜色可换（绿/黄）。
pub(crate) fn draw_status_light(painter: &egui::Painter,
                                center: egui::Pos2, radius: f32,
                                ring: egui::Color32,
                                colour: egui::Color32) {
    painter.circle_filled(center, radius + 2.0,
        egui::Color32::from_rgba_unmultiplied(
            colour.r(), colour.g(), colour.b(), 42));
    painter.circle_filled(center, radius, colour);
    painter.circle_stroke(center, radius,
        egui::Stroke::new(1.5_f32, ring));
}

/// 界面语言（中/英）：顶栏小地球图标切换，持久化 settings.json
/// 的 ui_language；积木绘制层无 App 引用，用全局标志同步，
/// App.lang_en 为真值源，启动/切换时写入。
pub(crate) static UI_ENGLISH: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn ui_en() -> bool {
    UI_ENGLISH.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn set_ui_en(en: bool) {
    UI_ENGLISH.store(en, std::sync::atomic::Ordering::Relaxed);
}

/// 按当前界面语言选文案（绘制层/自由函数用）
pub(crate) fn tr<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if ui_en() { en } else { zh }
}

/// 代码反向生成示例：模块面板页签与右侧快速面板共用同一份
pub(crate) const CODE_REVERSE_EXAMPLE: &str =
    "total = 0\nfor i in range(5):\n    total += i\nif total >= 10:\n    print(total)\nelse:\n    print(\"small\")\n";

// ---------- 弹簧动效工具 ----------
#[derive(Clone)]
pub(crate) struct Spring { pub(crate) value: f32, pub(crate) velocity: f32, pub(crate) target: f32 }

pub(crate) fn ease_out_cubic(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); 1.0 - (1.0 - t).powi(3) }

/// 带按压反馈的按钮：悬停 1.03、按下 0.97，弹簧过渡
pub(crate) fn spring_button(ui: &mut egui::Ui, springs: &mut HashMap<String, Spring>,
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
pub(crate) fn menu_options(ui: &mut egui::Ui, options: &[&str], cur: &str)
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

/// 内联下拉取消判定（与属性框一致）：右键任意位置、或左键点
/// 选择框外空白处 = 取消不写回；打开当帧的点击不算，防刚点开
/// 就被同帧点击关掉；框内左键（选选项/填自定义引脚）不取消。
pub(crate) fn inline_dropdown_cancel(just_opened: bool,
    secondary_clicked: bool, primary_clicked: bool,
    pointer_in_popup: bool) -> bool {
    !just_opened && (secondary_clicked
        || (primary_clicked && !pointer_in_popup))
}

/// 内联选择框确认/取消判定（LED 引脚/颜色、范围滑块统一）：
/// 框内左键不关可连续改；左键点框外确认；右键任意位置或
/// Esc 取消不写回；打开当帧不判定。返回 (确认, 取消)。
pub(crate) fn inline_popup_action(just_opened: bool,
    secondary_clicked: bool, primary_clicked: bool,
    pointer_in_popup: bool, esc: bool) -> (bool, bool) {
    if just_opened { return (false, false); }
    if esc || secondary_clicked { return (false, true); }
    if primary_clicked && !pointer_in_popup {
        return (true, false);
    }
    (false, false)
}

/// 窗口取消判定（与右键属性框同一样式）：左键或右键按下与
/// 松开都在窗外才取消；窗内点击保持打开可连续操作，窗内
/// 按下拖出窗外松开不取消（拖选文本/拖动窗口），窗内右键
/// （如输出窗右键复制行）不取消。rect 为 None（首帧未测）
/// 不取消。打开当帧守卫由调用方 just_opened 处理。
pub(crate) fn window_cancel_outside(
    press_origin: Option<egui::Pos2>,
    release_pos: Option<egui::Pos2>,
    rect: Option<egui::Rect>,
    primary_clicked: bool,
    secondary_clicked: bool) -> bool {
    if !primary_clicked && !secondary_clicked { return false; }
    let (Some(press), Some(release), Some(rect)) =
        (press_origin, release_pos, rect) else { return false; };
    !rect.contains(press) && !rect.contains(release)
}

/// 引脚下拉 + 自定义引脚输入框：下拉是 ATmega328P 编号，
/// 自定义框适配其它主板（GPIO21/PA5/P1_13/38 等），
/// 回车或点「确定」归一后确认；不合法时红字提示、不确认。
/// 返回（下拉选中, 区域, 自定义已确认的归一值）
pub(crate) fn pin_menu_options(ui: &mut egui::Ui, options: &[&str],
    cur: &str, custom: &mut String, en: bool)
    -> (Option<String>, egui::Rect, Option<String>) {
    let (chosen, rect) = menu_options(ui, options, cur);
    ui.separator();
    ui.label(if en { "Custom pin:" } else { "自定义引脚:" });
    let mut confirmed = None;
    let mut invalid = false;
    let row = ui.horizontal(|ui| {
        let resp = ui.add(egui::TextEdit::singleline(custom)
            .desired_width(150.0)
            .hint_text("GPIO21 / PA5 / 38"));
        let enter = resp.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let btn = ui.button(if en { "OK" } else { "确定" });
        if enter || btn.clicked() {
            match Block::hw_custom_pin(custom) {
                Some(pin) => confirmed = Some(pin),
                None => invalid = true,
            }
        }
    });
    if invalid || (!custom.trim().is_empty()
            && Block::hw_custom_pin(custom).is_none()) {
        ui.colored_label(egui::Color32::from_rgb(255, 59, 48),
            if en { "Invalid pin name" } else { "引脚名不合法" });
    }
    (chosen, rect.union(row.response.rect), confirmed)
}

/// 范围槽横滑块：滑块值恒在 [lo, hi] 内出不了界，拖动即
/// 写回文本；文本是变量/表达式时滑块停在下限、不改文本，
/// 只有真拖动才把文本换成滑块数值。数值只在上方输入框
/// 显示，滑块旁不再重复数值框与范围注释。
pub(crate) fn range_slider(ui: &mut egui::Ui, text: &mut String,
                            range: (i32, i32), width: f32)
    -> egui::Rect {
    let (lo, hi) = range;
    let mut val: i32 = py_number_value(text)
        .map(|v| v.round() as i64)
        .unwrap_or(lo as i64)
        .clamp(lo as i64, hi as i64) as i32;
    ui.spacing_mut().slider_width = width.max(60.0);
    let resp = ui.add(egui::Slider::new(&mut val, lo..=hi)
        .show_value(false));
    if resp.changed() {
        *text = val.to_string();
    }
    resp.rect
}

/// LED 调色板：色板网格点选、RGB 滑块、HEX 输入、预览。
/// 内联编辑与属性框共用；value 恒为 #RRGGBB，hex_buf 是
/// 手打缓冲（合法才写回）。返回 (色板点选, 控件矩形)。
pub(crate) fn color_palette_editor(
    ui: &mut egui::Ui, value: &mut String, hex_buf: &mut String,
    width: f32) -> (bool, Vec<egui::Rect>) {
    const PALETTE: [[u8; 3]; 16] = [
        [255, 0, 0], [255, 128, 0], [255, 255, 0], [0, 200, 0],
        [0, 255, 255], [0, 0, 255], [128, 0, 255], [255, 0, 255],
        [255, 105, 180], [165, 42, 42], [128, 128, 128],
        [255, 255, 255], [0, 0, 0], [255, 215, 0], [0, 128, 128],
        [0, 0, 128],
    ];
    let mut picked = false;
    let mut rects: Vec<egui::Rect> = Vec::new();
    let rgb = parse_led_color(value);
    if hex_buf.is_empty() {
        *hex_buf = format_led_color(rgb);
    }
    // 预览 + 当前色值
    let row = ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(34.0, 22.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 4.0,
            egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
        ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.0,
            ui.visuals().widgets.inactive.bg_stroke.color));
        ui.label(egui::RichText::new(format_led_color(rgb)).strong());
    });
    rects.push(row.response.rect);
    // 色板网格 8x2
    for chunk in PALETTE.chunks(8) {
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for c in chunk {
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(26.0, 26.0), egui::Sense::click());
                ui.painter().rect_filled(rect, 5.0,
                    egui::Color32::from_rgb(c[0], c[1], c[2]));
                let stroke = if *c == rgb {
                    egui::Stroke::new(2.5,
                        ui.visuals().selection.stroke.color)
                } else {
                    egui::Stroke::new(1.0,
                        ui.visuals().widgets.inactive.bg_stroke.color)
                };
                ui.painter().rect_stroke(rect, 5.0, stroke);
                rects.push(rect);
                if resp.clicked() {
                    *value = format_led_color(*c);
                    *hex_buf = value.clone();
                    picked = true;
                }
            }
        });
        rects.push(row.response.rect);
    }
    // RGB 滑块
    let mut comps = [rgb[0] as i32, rgb[1] as i32, rgb[2] as i32];
    for (i, label) in ["R", "G", "B"].iter().enumerate() {
        let row = ui.horizontal(|ui| {
            ui.label(*label);
            ui.spacing_mut().slider_width = (width - 90.0).max(80.0);
            let resp = ui.add(egui::Slider::new(
                &mut comps[i], 0..=255).show_value(true));
            rects.push(resp.rect);
            if resp.changed() {
                let c = clamp_led_rgb(comps[0], comps[1], comps[2]);
                *value = format_led_color(c);
                *hex_buf = value.clone();
            }
        });
        rects.push(row.response.rect);
    }
    // HEX 输入：合法才写回，失焦规范化
    let row = ui.horizontal(|ui| {
        ui.label("HEX");
        let resp = ui.add(egui::TextEdit::singleline(hex_buf)
            .desired_width(90.0));
        rects.push(resp.rect);
        if resp.changed() {
            if let Some(c) = parse_led_color_strict(hex_buf) {
                *value = format_led_color(c);
            }
        }
        if resp.lost_focus() {
            *hex_buf = format_led_color(parse_led_color(value));
        }
    });
    rects.push(row.response.rect);
    (picked, rects)
}

/// 子功能面板分节标题 + 分割线
pub(crate) fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(title).size(12.0)
        .color(ui.visuals().weak_text_color()));
    ui.separator();
    ui.add_space(4.0);
}

/// 语言切换小地球图标：圆 + 经线椭圆 + 纬线，纯绘制无 emoji
/// （防豆腐块）；旁标当前语言 EN/中文，点击切换中/英。
pub(crate) fn globe_language_button(ui: &mut egui::Ui, en: bool) -> bool {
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
pub(crate) fn module_panel_entry(ui: &mut egui::Ui) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(46.0, 46.0), egui::Sense::click());
    let painter = ui.painter();
    let center = rect.center();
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
    let resp = resp.on_hover_text(tr("模块面板 · 导入开发板", "Modules · Import board"));
    resp.clicked()
}

/// 右侧栏收起/展开按钮尺寸：展开时横向胶囊、收起后竖向胶囊，
/// 两种状态都不放文字，只靠图标表意（含义见悬停提示）。
pub(crate) fn sidebar_toggle_size(collapsed: bool) -> egui::Vec2 {
    // 命中区放大到好点：收起态 40x64 竖胶囊、展开态 52x44 横胶囊
    if collapsed { egui::vec2(40.0, 64.0) } else { egui::vec2(52.0, 44.0) }
}

/// 侧栏图标箭头折线：收起状态箭头朝左（点开向左展开），
/// 展开状态箭头朝右（点后向右收起到边栏）。
pub(crate) fn sidebar_chevron_points(center: egui::Pos2,
                                     collapsed: bool) -> [egui::Pos2; 3] {
    let dir = if collapsed { -1.0 } else { 1.0 };
    [egui::pos2(center.x - dir * 4.2, center.y - 6.4),
     egui::pos2(center.x + dir * 4.2, center.y),
     egui::pos2(center.x - dir * 4.2, center.y + 6.4)]
}

/// 右侧栏收起/展开图标按钮：面板轮廓 + 右侧分区（琥珀色半透明
/// 填充，呼应应用图标）+ 方向箭头，纯 egui 底层绘制、无文字、
/// 无 emoji。悬停/按下只变色不变尺寸，布局不抖；默认静态。
pub(crate) fn sidebar_toggle_button(ui: &mut egui::Ui,
                                    collapsed: bool, en: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        sidebar_toggle_size(collapsed), egui::Sense::click());
    let painter = ui.painter();
    let accent = egui::Color32::from_rgb(255, 179, 64);
    let active = resp.hovered() || resp.is_pointer_button_down_on();
    let ink = if active { ui.visuals().text_color() }
        else { ui.visuals().weak_text_color() };
    // 胶囊底：悬停淡琥珀 + 细环，按下加深；默认无底保持克制
    let capsule_r = rect.width().min(rect.height()) / 2.0;
    if resp.is_pointer_button_down_on() {
        painter.rect_filled(rect, capsule_r,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64, 46));
    } else if resp.hovered() {
        painter.rect_filled(rect, capsule_r,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64, 26));
        painter.rect_stroke(rect, capsule_r, egui::Stroke::new(1.2_f32,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64, 110)));
    }
    // 面板轮廓随按钮同步放大：圆角框 + 右侧分区，
    // 箭头在主区指向开/关方向
    let panel = egui::Rect::from_center_size(
        rect.center(), egui::vec2(30.0, 22.0));
    let divider_x = panel.right() - 8.0;
    let pane = egui::Rect::from_min_max(
        egui::pos2(divider_x, panel.top() + 2.2),
        egui::pos2(panel.right() - 2.2, panel.bottom() - 2.2));
    painter.rect_filled(pane, 4.0,
        egui::Color32::from_rgba_unmultiplied(
            accent.r(), accent.g(), accent.b(),
            if active { 150 } else { 95 }));
    painter.rect_stroke(panel, 6.0, egui::Stroke::new(2.0_f32, ink));
    painter.line_segment(
        [egui::pos2(divider_x, panel.top()),
         egui::pos2(divider_x, panel.bottom())],
        egui::Stroke::new(2.0_f32, ink));
    let chevron_center = egui::pos2(
        (panel.left() + divider_x) / 2.0, panel.center().y);
    painter.add(egui::Shape::line(
        sidebar_chevron_points(chevron_center, collapsed).to_vec(),
        egui::Stroke::new(2.2_f32, ink)));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if collapsed {
            if en { "Expand panel" } else { "展开右侧栏" }
        } else if en { "Collapse panel" } else { "收起右侧栏" })
        .clicked()
}

/// AI 助手设计重置：深海军蓝 + 琥珀四角星，呼应应用图标，
/// 无脸、无文字、无 emoji；入口、面板标题、配置页共用同一标志。
pub(crate) fn ai_accent() -> egui::Color32 {
    egui::Color32::from_rgb(255, 179, 64)
}

pub(crate) fn ai_navy() -> egui::Color32 {
    egui::Color32::from_rgb(13, 27, 62)
}

/// 四角星轮廓点：上下左右四尖、斜向四凹，上下左右对称。
pub(crate) fn ai_spark_points(center: egui::Pos2,
                              radius: f32) -> [egui::Pos2; 8] {
    let inner = radius * 0.24;
    [egui::pos2(center.x, center.y - radius),
     egui::pos2(center.x + inner, center.y - inner),
     egui::pos2(center.x + radius, center.y),
     egui::pos2(center.x + inner, center.y + inner),
     egui::pos2(center.x, center.y + radius),
     egui::pos2(center.x - inner, center.y + inner),
     egui::pos2(center.x - radius, center.y),
     egui::pos2(center.x - inner, center.y - inner)]
}

pub(crate) fn draw_ai_spark(painter: &egui::Painter, center: egui::Pos2,
                            radius: f32, color: egui::Color32) {
    // 凹四角星拆成八个三角形填充，不依赖凹多边形三角化
    let points = ai_spark_points(center, radius);
    for i in 0..8 {
        painter.add(egui::Shape::convex_polygon(
            vec![center, points[i], points[(i + 1) % 8]],
            color, egui::Stroke::NONE));
    }
}

/// AI 标志徽章：海军蓝圆角方 + 琥珀四角星 + 右上小星点。
pub(crate) fn draw_ai_mark(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_filled(rect, rect.width() * 0.32, ai_navy());
    painter.rect_stroke(rect, rect.width() * 0.32,
        egui::Stroke::new(1.0_f32,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64, 120)));
    draw_ai_spark(painter,
        rect.center() + egui::vec2(-rect.width() * 0.06,
                                   rect.height() * 0.04),
        rect.width() * 0.30, ai_accent());
    draw_ai_spark(painter,
        rect.center() + egui::vec2(rect.width() * 0.27,
                                   -rect.height() * 0.27),
        rect.width() * 0.11, egui::Color32::WHITE);
}

pub(crate) fn ai_assistant_launcher_size() -> egui::Vec2 {
    egui::vec2(52.0, 52.0)
}

/// 悬浮入口：52px 圆形无文字按钮。关闭态四角星、打开态叉号，
/// 思考中右下小点；悬停/按下只变色不变尺寸，布局不抖。
pub(crate) fn ai_assistant_launcher(ui: &mut egui::Ui, open: bool,
                                    thinking: bool, en: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        ai_assistant_launcher_size(), egui::Sense::click());
    let painter = ui.painter();
    let center = rect.center();
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    if hovered || pressed {
        painter.circle_filled(center, 26.0,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64,
                if pressed { 52 } else { 30 }));
    }
    painter.circle_filled(center + egui::vec2(0.0, 2.0), 24.0,
        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 52));
    painter.circle_filled(center, 24.0,
        if pressed { egui::Color32::from_rgb(9, 20, 48) }
        else { ai_navy() });
    painter.circle_stroke(center, 23.5, egui::Stroke::new(1.2_f32,
        egui::Color32::from_rgba_unmultiplied(255, 179, 64,
            if hovered || open { 220 } else { 130 })));
    painter.circle_stroke(center, 19.5, egui::Stroke::new(1.0_f32,
        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 36)));
    if open {
        let stroke = egui::Stroke::new(2.2_f32, egui::Color32::WHITE);
        painter.line_segment(
            [center + egui::vec2(-6.0, -6.0),
             center + egui::vec2(6.0, 6.0)], stroke);
        painter.line_segment(
            [center + egui::vec2(6.0, -6.0),
             center + egui::vec2(-6.0, 6.0)], stroke);
    } else {
        draw_ai_spark(painter, center + egui::vec2(-2.0, 1.5),
            11.5, ai_accent());
        draw_ai_spark(painter, center + egui::vec2(10.0, -9.0),
            4.2, egui::Color32::WHITE);
    }
    if thinking {
        let dot = center + egui::vec2(17.0, 17.0);
        painter.circle_filled(dot, 5.0, ui.visuals().window_fill);
        painter.circle_filled(dot, 3.4,
            egui::Color32::from_rgb(48, 209, 88));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if open {
            if en { "Close AI assistant" } else { "收起 AI 助手" }
        } else if en { "AI assistant" } else { "AI 助手" })
        .clicked()
}

/// 面板关闭图标：30px 圆形命中区 + 叉号，无文字。
pub(crate) fn ai_close_button(ui: &mut egui::Ui, en: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(30.0, 30.0), egui::Sense::click());
    let painter = ui.painter();
    if resp.is_pointer_button_down_on() || resp.hovered() {
        painter.circle_filled(rect.center(), 14.0,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64,
                if resp.is_pointer_button_down_on() { 52 } else { 30 }));
    }
    let ink = if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.visuals().text_color()
    } else { ui.visuals().weak_text_color() };
    let stroke = egui::Stroke::new(1.8_f32, ink);
    painter.line_segment(
        [rect.center() + egui::vec2(-4.5, -4.5),
         rect.center() + egui::vec2(4.5, 4.5)], stroke);
    painter.line_segment(
        [rect.center() + egui::vec2(4.5, -4.5),
         rect.center() + egui::vec2(-4.5, 4.5)], stroke);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if en { "Close" } else { "关闭" })
        .clicked()
}

/// 对话列表图标：三行加圆点，无文字；打开列表时琥珀底标明状态。
pub(crate) fn ai_conversation_list_button(ui: &mut egui::Ui,
                                          open: bool, en: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(30.0, 30.0), egui::Sense::click());
    let painter = ui.painter();
    if open || resp.hovered() || resp.is_pointer_button_down_on() {
        painter.circle_filled(rect.center(), 14.0,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64,
                if resp.is_pointer_button_down_on() { 52 }
                else if open { 42 } else { 30 }));
    }
    let ink = if open || resp.hovered() {
        ui.visuals().text_color()
    } else { ui.visuals().weak_text_color() };
    let stroke = egui::Stroke::new(1.7_f32, ink);
    for dy in [-6.0_f32, 0.0, 6.0] {
        painter.circle_filled(
            rect.center() + egui::vec2(-7.0, dy), 1.5, ink);
        painter.line_segment([
            rect.center() + egui::vec2(-2.5, dy),
            rect.center() + egui::vec2(8.0, dy)], stroke);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if en { "Conversations" } else { "对话列表" })
        .clicked()
}

/// 新建对话图标：圆圈加号，无文字。
pub(crate) fn ai_new_conversation_button(ui: &mut egui::Ui,
                                         en: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(30.0, 30.0), egui::Sense::click());
    let painter = ui.painter();
    if resp.hovered() || resp.is_pointer_button_down_on() {
        painter.circle_filled(rect.center(), 14.0,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64,
                if resp.is_pointer_button_down_on() { 52 } else { 30 }));
    }
    let ink = if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.visuals().text_color()
    } else { ui.visuals().weak_text_color() };
    painter.circle_stroke(rect.center(), 8.5,
        egui::Stroke::new(1.6_f32, ink));
    let stroke = egui::Stroke::new(1.8_f32, ink);
    painter.line_segment([
        rect.center() + egui::vec2(-4.5, 0.0),
        rect.center() + egui::vec2(4.5, 0.0)], stroke);
    painter.line_segment([
        rect.center() + egui::vec2(0.0, -4.5),
        rect.center() + egui::vec2(0.0, 4.5)], stroke);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if en { "New chat" } else { "新建对话" })
        .clicked()
}

/// 删除对话图标：垃圾桶线条，无文字；悬停变红提示危险操作。
pub(crate) fn ai_delete_conversation_button(ui: &mut egui::Ui,
                                            en: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(34.0, 54.0), egui::Sense::click());
    let painter = ui.painter();
    let danger = egui::Color32::from_rgb(255, 69, 58);
    if resp.hovered() || resp.is_pointer_button_down_on() {
        painter.rect_filled(rect.shrink(3.0), 10.0,
            egui::Color32::from_rgba_unmultiplied(255, 69, 58,
                if resp.is_pointer_button_down_on() { 44 } else { 26 }));
    }
    let ink = if resp.hovered() || resp.is_pointer_button_down_on() {
        danger
    } else { ui.visuals().weak_text_color() };
    let stroke = egui::Stroke::new(1.6_f32, ink);
    let c = rect.center();
    painter.line_segment([c + egui::vec2(-7.0, -6.0),
                          c + egui::vec2(7.0, -6.0)], stroke);
    painter.line_segment([c + egui::vec2(-3.0, -9.0),
                          c + egui::vec2(3.0, -9.0)], stroke);
    painter.add(egui::Shape::line(vec![
        c + egui::vec2(-5.5, -6.0), c + egui::vec2(-4.5, 8.0),
        c + egui::vec2(4.5, 8.0), c + egui::vec2(5.5, -6.0)], stroke));
    painter.line_segment([c + egui::vec2(-1.8, -2.0),
                          c + egui::vec2(-1.4, 5.0)], stroke);
    painter.line_segment([c + egui::vec2(1.8, -2.0),
                          c + egui::vec2(1.4, 5.0)], stroke);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if en { "Delete chat" } else { "删除对话" })
        .clicked()
}

/// 发送箭头折线：竖线 + 上箭头，圆形发送按钮内居中。
pub(crate) fn ai_send_arrow_points(center: egui::Pos2)
    -> ([egui::Pos2; 2], [egui::Pos2; 3]) {
    ([egui::pos2(center.x, center.y + 7.0),
      egui::pos2(center.x, center.y - 6.0)],
     [egui::pos2(center.x - 5.5, center.y - 1.5),
      egui::pos2(center.x, center.y - 7.0),
      egui::pos2(center.x + 5.5, center.y - 1.5)])
}

/// 发送按钮：40px 圆形上箭头，无文字；可用时海军蓝底琥珀环，
/// 不可用时弱化，不改变尺寸。
pub(crate) fn ai_send_button(ui: &mut egui::Ui, enabled: bool,
                             en: bool) -> bool {
    let sense = if enabled { egui::Sense::click() }
        else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(40.0, 40.0), sense);
    let painter = ui.painter();
    let center = rect.center();
    if enabled && (resp.hovered() || resp.is_pointer_button_down_on()) {
        painter.circle_filled(center, 20.0,
            egui::Color32::from_rgba_unmultiplied(255, 179, 64,
                if resp.is_pointer_button_down_on() { 52 } else { 30 }));
    }
    painter.circle_filled(center, 19.0, if enabled { ai_navy() }
        else { ui.visuals().widgets.inactive.bg_fill });
    painter.circle_stroke(center, 18.5, egui::Stroke::new(1.1_f32,
        if enabled {
            egui::Color32::from_rgba_unmultiplied(255, 179, 64, 190)
        } else { ui.visuals().widgets.inactive.bg_stroke.color }));
    let ink = if enabled { egui::Color32::WHITE }
        else { ui.visuals().weak_text_color() };
    let (shaft, head) = ai_send_arrow_points(center);
    let stroke = egui::Stroke::new(2.1_f32, ink);
    painter.line_segment(shaft, stroke);
    painter.add(egui::Shape::line(head.to_vec(), stroke));
    let resp = resp.on_hover_text(if en { "Send" } else { "发送" });
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    } else { false }
}

/// 启动开关：46x26 胶囊开关，开时海军蓝轨道 + 琥珀旋钮，
/// 关时弱化轨道；只在 AI 助手配置页签使用。
pub(crate) fn ai_assistant_switch(ui: &mut egui::Ui, on: bool,
                                  en: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(46.0, 26.0), egui::Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, 13.0, if on { ai_navy() }
        else { ui.visuals().widgets.inactive.bg_fill });
    painter.rect_stroke(rect, 13.0, egui::Stroke::new(1.0_f32,
        if on {
            egui::Color32::from_rgba_unmultiplied(255, 179, 64, 190)
        } else { ui.visuals().widgets.inactive.bg_stroke.color }));
    let knob = egui::pos2(
        if on { rect.right() - 13.0 } else { rect.left() + 13.0 },
        rect.center().y);
    painter.circle_filled(knob, 9.0,
        if on { ai_accent() } else { ui.visuals().weak_text_color() });
    if on {
        draw_ai_spark(painter, knob, 4.6, ai_navy());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if on {
            if en { "Disable AI assistant" } else { "关闭 AI 助手" }
        } else if en { "Enable AI assistant" } else { "启动 AI 助手" })
        .clicked()
}

/// 聊天气泡最大宽：面板内容宽的 78%，左右对齐留出呼吸感。
/// 这是含左右内边距的外宽，文字宽须再扣内边距；此前直接把
/// 78% 当文字宽，气泡实际占到内容宽的八成多、贴边显挤。
pub(crate) fn ai_bubble_max_width(content_w: f32) -> f32 {
    (content_w.max(0.0) * 0.78).max(80.0)
}

/// 气泡左右内边距合计（每侧 12px）。
pub(crate) const AI_BUBBLE_PADDING_X: f32 = 24.0;

/// 气泡文字宽：短消息按最长行收窄，长消息封顶到
/// 「气泡外宽上限 − 内边距」，外宽恒不超过内容宽 78%。
pub(crate) fn ai_bubble_text_width(longest: f32,
                                    chat_content_w: f32) -> f32 {
    longest
        .min((ai_bubble_max_width(chat_content_w)
            - AI_BUBBLE_PADDING_X).max(24.0))
        .max(24.0)
}

/// AI 聊天面板像网页助手一样固定 404x620：消息再多也只在
/// 聊天区内滚动；仅当软件窗口本身放不下时才收窄防溢出，
/// 绝不随消息内容变宽变高（提问后长回复曾把面板撑满屏）。
pub(crate) const AI_PANEL_FIXED_SIZE: egui::Vec2 =
    egui::vec2(404.0, 620.0);
pub(crate) fn ai_panel_size(screen: egui::Vec2) -> egui::Vec2 {
    egui::vec2(
        (screen.x - 36.0).clamp(300.0, AI_PANEL_FIXED_SIZE.x),
        (screen.y - 100.0).clamp(360.0, AI_PANEL_FIXED_SIZE.y))
}

/// 聊天消息内容宽：固定扣右侧滑块占位，气泡宽不随
/// 滑块出现/消失变化。正常面板内容宽 376，消息区 362。
pub(crate) fn ai_chat_content_width(content_w: f32) -> f32 {
    (content_w - AI_CHAT_SCROLLBAR_WIDTH).max(40.0)
}

/// 聊天输入框宽：正常面板固定 328px，与 8px 间距和
/// 40px 发送按钮正好填满 376px 内容宽；小窗口只收窄。
pub(crate) fn ai_chat_input_width(content_w: f32) -> f32 {
    fixed_input_length(content_w - 48.0, AI_CHAT_INPUT_WIDTH)
}

/// 气泡文字宽度估算（与气泡收窄判定同一把尺），按气泡
/// 14px 字号：汉字/全角标点实际步进 14px，估 14.2 留余量
/// 防 Label 二次换行；此前汉字估 15px、ASCII 一律 8px，
/// 每行实际都比气泡窄一截、右缘参差。ASCII 按窄/宽分档，
/// 空格实际只有约 4px，不再按 8px 把行提前挤断。
pub(crate) fn ai_char_width(c: char) -> f32 {
    match c {
        ' ' => 4.5,
        '\t' => 28.0,
        'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '\'' | '!'
        | '|' | '/' | '\\' | '`' => 4.0,
        'M' | 'W' | '@' | '%' => 11.0,
        'A'..='Z' => 9.0,
        '0'..='9' => 7.8,
        _ if (c as u32) >= 0x1F300 => 18.0,
        _ if (c as u32) > 127 => 14.2,
        _ => 7.6,
    }
}

/// 不能落在行首的收尾标点（句号、逗号、右括号/引号等）。
fn ai_no_line_start(c: char) -> bool {
    matches!(c, '。' | '，' | '、' | '；' | '：' | '？' | '！'
        | '）' | '」' | '』' | '】' | '》' | '〉' | '”' | '’' | '%'
        | '.' | ',' | ';' | ':' | '?' | '!' | ')' | ']' | '}')
}

/// 不能落在行尾的开括号/开引号。
fn ai_no_line_end(c: char) -> bool {
    matches!(c, '（' | '「' | '『' | '【' | '《' | '〈' | '“' | '‘'
        | '(' | '[' | '{')
}

/// 气泡文字预换行：按气泡宽硬换行，长代码/链接等不可断的
/// 长行也断开。egui Label 默认不在长单词中间断行，不预换行
/// 时一整行长文本会把气泡、聊天区、面板一路撑宽占满屏；
/// 预换行后每行估算宽都不超过气泡宽，内容只能在框内长高
/// 并由聊天区滚动。
///
/// 断行排版（长中文曾长短行参差、句号落行首）：
/// - 空格只在靠近行尾（≥72% 行宽）或整段以英文为主时才
///   优先断。中文里空格稀疏（只在 AI 等英文词旁），无条件
///   退回上一个空格会把一行截得只剩六成、下一行又挤满；
///   中文可逐字断，直接在行尾断行长才均匀。空格后是英文
///   词且已过半行时仍在空格断，不劈开英文词。
/// - 收尾标点不落行首：行满时把上一字一起带到下一行。
/// - 开括号不落行尾：跟下一字一起移到下一行。
pub(crate) fn ai_wrap_bubble_text(text: &str, bubble_w: f32) -> String {
    let limit = bubble_w.max(24.0);
    let mut out = String::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 { out.push('\n'); }
        let mut seg: Vec<char> = Vec::new();
        let mut seg_w = 0.0_f32;
        for c in line.chars() {
            let cw = ai_char_width(c);
            if seg_w + cw > limit && !seg.is_empty() {
                if ai_no_line_start(c) && seg.len() > 1 {
                    // 句号等不落行首：上一字陪它下移一行
                    let last = seg.pop().unwrap();
                    if last == ' ' {
                        out.extend(seg.iter());
                        out.push('\n');
                        seg = vec![c];
                        seg_w = cw;
                    } else {
                        out.extend(seg.iter());
                        out.push('\n');
                        seg = vec![last, c];
                        seg_w = ai_char_width(last) + cw;
                    }
                    continue;
                }
                if ai_no_line_end(seg[seg.len() - 1])
                    && seg.len() > 1 {
                    // 开括号不落行尾：移到下一行开头
                    let last = seg.pop().unwrap();
                    out.extend(seg.iter());
                    out.push('\n');
                    seg = vec![last];
                    seg_w = ai_char_width(last);
                    if seg_w + cw > limit {
                        out.extend(seg.iter());
                        out.push('\n');
                        seg.clear();
                        seg_w = 0.0;
                    }
                } else if let Some(sp) =
                    seg.iter().rposition(|&x| x == ' ') {
                    let before_w: f32 = seg[..sp].iter()
                        .map(|&x| ai_char_width(x)).sum();
                    let cjk = seg.iter()
                        .filter(|&&x| (x as u32) > 127).count();
                    let after_word = sp + 1 < seg.len()
                        && seg[sp + 1..].iter().all(|&x|
                            x.is_ascii_alphanumeric()
                                || x == '-' || x == '_');
                    let use_space = sp > 0
                        && (before_w >= limit * 0.72
                            || cjk < 4
                            || (before_w >= limit * 0.5
                                && after_word
                                && c.is_ascii_alphanumeric()));
                    if use_space {
                        let rest: Vec<char> =
                            seg[sp + 1..].to_vec();
                        out.extend(seg[..sp].iter());
                        out.push('\n');
                        seg = rest;
                        seg_w = seg.iter()
                            .map(|&x| ai_char_width(x)).sum();
                        if seg_w + cw > limit && !seg.is_empty() {
                            out.extend(seg.iter());
                            out.push('\n');
                            seg.clear();
                            seg_w = 0.0;
                        }
                    } else {
                        out.extend(seg.iter());
                        out.push('\n');
                        seg.clear();
                        seg_w = 0.0;
                    }
                } else {
                    out.extend(seg.iter());
                    out.push('\n');
                    seg.clear();
                    seg_w = 0.0;
                }
                if seg.is_empty() && c == ' ' { continue; }
            }
            seg.push(c);
            seg_w += cw;
        }
        out.extend(seg.iter());
    }
    out
}

pub(crate) enum FlyoutAction { None, Clicked, DragStarted(egui::Vec2) }

/// 面板内积木是否过长需截断（悬停浮层完整预览）
pub(crate) fn flyout_truncated(block_w: f32, avail_w: f32) -> bool { block_w > avail_w }

/// 截断积木悬停时是否弹出顶层完整预览（拖动中不弹，拖影本身完整）
pub(crate) fn flyout_hover_preview(hovered: bool, truncated: bool, dragged: bool) -> bool {
    hovered && truncated && !dragged
}

/// 积木栏默认宽度：恢复占位侧栏，不按最长积木自动扩宽；
/// 用户拖右边缘调整，宽度持久化到 settings.json。
pub(crate) const FLYOUT_DEFAULT_WIDTH: f32 = 232.0;
pub(crate) const FLYOUT_MIN_WIDTH: f32 = 200.0;
pub(crate) const FLYOUT_MAX_WIDTH: f32 = 640.0;

/// 积木栏宽度钳制：至少保留约 240px 画布，避免拖满窗口；
/// 小窗口下上限随之收窄，恢复大窗口后保存的宽度仍可生效。
pub(crate) fn flyout_width_clamp(width: f32, screen_w: f32,
                                 cat_w: f32, right_w: f32) -> f32 {
    let width = if width.is_finite() { width } else { FLYOUT_DEFAULT_WIDTH };
    let cap = (screen_w - cat_w - right_w - 240.0)
        .clamp(FLYOUT_MIN_WIDTH, FLYOUT_MAX_WIDTH);
    width.clamp(FLYOUT_MIN_WIDTH, cap)
}

/// 拖右边缘后的积木栏宽度（起始宽度 + 指针横向位移，再钳制）
pub(crate) fn flyout_resized_width(start_width: f32, delta_x: f32,
                                   screen_w: f32, cat_w: f32,
                                   right_w: f32) -> f32 {
    flyout_width_clamp(start_width + delta_x, screen_w, cat_w, right_w)
}

/// 积木栏拖宽判定区：以积木栏与画布的分割线为中心跨线 ±6px。
/// 分割线取画布网格左缘（canvas_rect.left，上一帧实测）：中央面板
/// 自带内边距，网格左缘在积木栏右缘右侧数 px，用户看到的分割线
/// 在那里；旧判定整条压在积木栏内侧（右缘往左 10px），相对分割线
/// 偏左、还压住贴右缘的滚动条。画布左缘异常（首帧无值/离右缘
/// 太远）时退回积木栏右缘。
pub(crate) fn flyout_resize_handle_rect(fly_rect: egui::Rect,
                                        canvas_left: Option<f32>)
                                        -> egui::Rect {
    let divider = match canvas_left {
        Some(left) if left >= fly_rect.right() - 2.0
            && left <= fly_rect.right() + 32.0 => left,
        _ => fly_rect.right(),
    };
    egui::Rect::from_min_max(
        egui::pos2(divider - 6.0, fly_rect.top()),
        egui::pos2(divider + 6.0, fly_rect.bottom()))
}

/// 面板里一块积木预览（错峰入场）：点击生成，或按住拖出生成
pub(crate) fn flyout_block(ui: &mut egui::Ui, ctx: &egui::Context, cache: &mut TexCache,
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
        // 截断块直接硬裁剪到 rect 右缘，不做渐变过渡、不加省略号等效果
        draw_block(ctx, cache, &draw_painter, b, rect.min + offset, scale);
    }
    if resp.hovered() && !truncated {
        draw_selection_outline(&painter, b, rect.min + offset, scale);
    }
    if flyout_hover_preview(resp.hovered(), truncated, resp.dragged()) {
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
            // 用 Foreground Area 而非面板内 painter：保证浮在画布/
            // 右侧栏之上，且不被积木栏的裁剪区截断
            let window_fill = ui.visuals().window_fill;
            let window_stroke = ui.visuals().window_stroke;
            let text_color = ui.visuals().text_color();
            let name = name.to_string();
            egui::Area::new(egui::Id::new("flyout_hover_preview"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .interactable(false)
                .show(ctx, |ui| {
                    let (box_rect, _) = ui.allocate_exact_size(
                        box_size, egui::Sense::hover());
                    let fg = ui.painter_at(box_rect.expand(16.0));
                    fg.rect_filled(box_rect, 12.0, window_fill);
                    fg.rect_stroke(box_rect, 12.0, window_stroke);
                    fg.text(pos + egui::vec2(12.0, 8.0), egui::Align2::LEFT_TOP,
                        &name, egui::FontId::proportional(14.0), text_color);
                    draw_block(ctx, cache, &fg, b,
                        pos + egui::vec2(12.0, 36.0), pscale);
                });
            ctx.request_repaint();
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
pub(crate) fn block_search_alias(kind: &str) -> &'static str {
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
    if kind.starts_with("ext_led") { return "LED 灯 光 颜色 亮度 灯带 引脚"; }
    if kind.starts_with("ext_buzzer") { return "蜂鸣器 声音 频率 引脚"; }
    if kind.starts_with("ext_motor") { return "电机 马达 转动 反转 PWM 引脚"; }
    if kind.starts_with("ext_display") { return "显示屏 屏幕 OLED SSD1306 I2C SPI 分辨率 地址 引脚 文本"; }
    if kind.starts_with("ext_joy") { return "摇杆 按键 手柄 引脚"; }
    if kind.starts_with("ext_wifi") { return "WiFi 物联网 网络 连接 信号"; }
    if kind.starts_with("ext_servo") { return "舵机 角度 速度 引脚"; }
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
        k if k.starts_with("ext_servo_") => "舵机 角度 速度 引脚 servo 扩展",
        _ => "",
    }
}

/// 搜索匹配：空格分多个关键词，全部命中才算（积木名/分类/分节/别名，中文子串）
pub(crate) fn block_matches_search(query: &str, cat: &str, section: &str, b: &Block) -> bool {
    let hay = format!("{} {} {} {} {}", b.label, cat, section, b.kind,
                       block_search_alias(&b.kind)).to_lowercase();
    query.to_lowercase().split_whitespace()
        .all(|kw| hay.contains(kw))
}

// ---------- 应用 ----------
/// 存档文件格式（JSON）
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Project {
    #[serde(default)]
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) canvas: Vec<Block>,
    #[serde(default)]
    pub(crate) variables: Vec<String>,
    #[serde(default)]
    pub(crate) modules: Vec<String>,
    #[serde(default)]
    pub(crate) extensions: Vec<String>, // 项目用到的已启用扩展 id
}

/// 原子写文件：先写临时文件再重命名，崩溃/断电不截断原存档
pub(crate) fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

pub(crate) fn autosave_path() -> std::path::PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(home).join(".robotblocks").join("autosave.json")
}

pub(crate) fn settings_path() -> std::path::PathBuf {
    autosave_path().with_file_name("settings.json")
}

pub(crate) fn load_settings() -> (bool, Vec<String>, Vec<String>, Vec<String>,
                        AiSettings, Vec<Extension>, bool, f32,
                        Vec<AiConversation>, u64, u64, DownloadTarget) {
    let value = std::fs::read_to_string(settings_path()).ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let auto = value.as_ref()
        .and_then(|v| v.get("auto_update").and_then(|b| b.as_bool()))
        .unwrap_or(false);
    // 界面语言：默认中文，存 "en" 时英文
    let lang_en = value.as_ref()
        .and_then(|v| v.get("ui_language").and_then(|t| t.as_str()))
        == Some("en");
    // 积木栏宽度：旧设置没有此项时用默认 232，坏值回默认
    let flyout_width = value.as_ref()
        .and_then(|v| v.get("flyout_width").and_then(|n| n.as_f64()))
        .map(|n| n as f32)
        .filter(|n| n.is_finite())
        .map(|n| n.clamp(FLYOUT_MIN_WIDTH, FLYOUT_MAX_WIDTH))
        .unwrap_or(FLYOUT_DEFAULT_WIDTH);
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
    // 悬浮助手多对话：历史/草稿/当前项随 settings 恢复；
    // 旧设置没有此项时 normalize 会留一条空白对话。
    let ai_obj = value.as_ref().and_then(|v| v.get("ai_assistant"));
    let saved_conversations = ai_obj
        .and_then(|obj| obj.get("conversations"))
        .and_then(|items| serde_json::from_value::<Vec<AiConversation>>(
            items.clone()).ok())
        .unwrap_or_default();
    let saved_active = ai_obj
        .and_then(|obj| obj.get("active_conversation"))
        .and_then(|n| n.as_u64()).unwrap_or(0);
    let saved_next = ai_obj
        .and_then(|obj| obj.get("next_conversation_id"))
        .and_then(|n| n.as_u64()).unwrap_or(1);
    let (conversations, active_conversation, next_conversation_id) =
        normalize_ai_conversations(
            saved_conversations, saved_active, saved_next);
    // 配置不完整不影响启动开关：生成代码时再校验模型，
    // 不会误发请求。
    // 下载目标：旧 settings 无此字段时默认 MicroPython，
    // 坏值同样回默认（DownloadTarget::from_id）
    let download_target = DownloadTarget::from_id(
        value.as_ref()
            .and_then(|v| v.get("download_target"))
            .and_then(|t| t.as_str())
            .unwrap_or_default());
    (auto, list("enabled_extensions"), list("favorite_extensions"),
     list("recent_extensions"), ai, custom_ext, lang_en, flyout_width,
     conversations, active_conversation, next_conversation_id,
     download_target)
}

pub(crate) fn save_settings(auto_update: bool, enabled_extensions: &[String],
                 favorite_extensions: &[String], recent_extensions: &[String],
                 ai: &AiSettings, custom_extensions: &[Extension],
                 lang_en: bool, flyout_width: f32,
                 conversations: &[AiConversation],
                 active_conversation: u64, next_conversation_id: u64,
                 download_target: &DownloadTarget) {
    let path = settings_path();
    if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
    let _ = std::fs::write(&path, serde_json::json!({
        "auto_update": auto_update,
        "download_target": download_target.id(),
        "ui_language": if lang_en { "en" } else { "zh" },
        "flyout_width": flyout_width.clamp(
            FLYOUT_MIN_WIDTH, FLYOUT_MAX_WIDTH),
        "enabled_extensions": enabled_extensions,
        "favorite_extensions": favorite_extensions,
        "recent_extensions": recent_extensions,
        "custom_extensions": custom_extensions,
        "ai_assistant": {
            "assistant_on": ai.assistant_on,
            "soul": ai.soul,
            "selected_provider": ai.selected_provider,
            "conversations": conversations,
            "active_conversation": active_conversation,
            "next_conversation_id": next_conversation_id,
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

/// 本次用量一行：优先服务商真实 usage，否则本地估算并明说估算。
pub(crate) fn format_ai_usage(input_est: usize, reply: &AiReply) -> String {
    match reply.usage {
        Some((input, output, total)) => format!(
            "本次用量：输入 {input} + 输出 {output} = {total} token（服务商返回）"),
        None => format!(
            "本次用量估算：输入约 {input_est} + 输出约 {} = 约 {} token",
            estimate_tokens(&reply.text),
            input_est + estimate_tokens(&reply.text)),
    }
}

/// 去掉推理模型混在正文里的 <think>...</think> 段。
pub(crate) fn strip_think_tags(text: &str) -> String {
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

/// 延迟显示：<1s 显示 ms，>=1s 显示秒（一位小数）
pub(crate) fn format_latency(ms: u128) -> String {
    if ms < 1000 { format!("{ms} ms") }
    else { format!("{:.1} s", ms as f64 / 1000.0) }
}

/// 输出行：报错行标红显眼，正常行保持默认色。
/// 试运行/保存/打开等内部报错以「错误：」开头自动识别；
/// 终端系统命令的 stderr 整段强制标红（见 OutputLine::error），
/// stdout 与普通提示不标，渲染时不设颜色即默认色。
#[derive(Clone)]
pub(crate) struct OutputLine {
    pub(crate) text: String,
    pub(crate) error: bool,
}

impl From<String> for OutputLine {
    fn from(text: String) -> Self { Self::new(text) }
}

pub(crate) fn output_text_is_error(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("错误") || t.starts_with("执行失败")
        || t.starts_with("Error:") || t.starts_with("error:")
}

/// 输出行渲染：报错红色加粗，正常不设颜色（默认色）。
/// 输出区用虚拟滚动（只画可见行），每行必须等高：
/// 右侧小框单行截断（悬停看全文、展开面板横向滚动看全文），
/// 展开面板不折行横向滚动。长行不再折成多行撑乱行高，
/// 十万行输出也只布局屏幕上那十几行，界面不再被拖卡。
pub(crate) fn output_label(line: &OutputLine, extend: bool)
    -> egui::Label {
    let label = if line.error {
        egui::Label::new(egui::RichText::new(&line.text)
            .color(egui::Color32::from_rgb(255, 59, 48)).strong())
    } else {
        egui::Label::new(&line.text)
    };
    if extend { label.extend() } else { label.wrap() }
}

/// 输出栏自适应换行虚拟滚动：按可用宽估算每行折行数
/// 算行高，只画可见行；长行折行显示不截断、不横滚。
/// 返回右键复制的行文本。
pub(crate) fn output_scroll_wrap(
    ui: &mut egui::Ui, lines: &[OutputLine],
    id: &str, height: Option<f32>) -> Option<String> {
    let mut copy_line: Option<String> = None;
    let row_h = ui.text_style_height(&egui::TextStyle::Body);
    let avail_w = ui.available_width().max(80.0);
    // 行高估算：全角字约 14px、半角约 7px（Body 字号）
    let heights: Vec<f32> = lines.iter().map(|line| {
        let w: f32 = line.text.chars().map(|c|
            if (c as u32) > 0x2e7f { 14.0 } else { 7.0 }).sum();
        let rows = (w / (avail_w - 16.0).max(40.0)).ceil().max(1.0);
        rows * row_h
    }).collect();
    let mut prefix: Vec<f32> = Vec::with_capacity(lines.len() + 1);
    prefix.push(0.0);
    for h in &heights {
        prefix.push(prefix.last().unwrap() + h);
    }
    let total = *prefix.last().unwrap();
    let mut area = egui::ScrollArea::vertical().id_salt(id)
        .auto_shrink([false, false])
        .stick_to_bottom(true);
    if let Some(h) = height {
        area = area.min_scrolled_height(h).max_height(h);
    }
    area.show_viewport(ui, |ui, viewport| {
        ui.set_min_width(avail_w);
        ui.set_min_height(total);
        let start = prefix.partition_point(|&y| y < viewport.min.y)
            .saturating_sub(1).min(lines.len());
        let end = prefix.partition_point(|&y| y < viewport.max.y)
            .min(lines.len());
        if start > 0 {
            ui.add_space(prefix[start]);
        }
        for line in &lines[start..end] {
            let resp = ui.add(output_label(line, false)
                .sense(egui::Sense::click()));
            if resp.secondary_clicked() {
                copy_line = Some(line.text.clone());
            }
        }
        let shown_end = prefix[end.min(lines.len())];
        if total > shown_end {
            ui.add_space(total - shown_end);
        }
    });
    copy_line
}

/// 把一段输出文本按物理行拆进输出列表：试运行 print 的文本
/// 里带换行时拆成多行（每行等高，虚拟滚动行高才对得上），
/// 整段的报错标红状态逐行保留；无换行时原样一行。
pub(crate) fn append_output_text(lines: &mut Vec<OutputLine>,
                                 text: String) {
    if !text.contains('\n') {
        lines.push(OutputLine::new(text));
        return;
    }
    let error = output_text_is_error(&text);
    lines.reserve(text.matches('\n').count() + 1);
    for part in text.split('\n') {
        lines.push(OutputLine {
            text: part.strip_suffix('\r').unwrap_or(part).to_string(),
            error,
        });
    }
}

/// 试运行事件快照拼回输出：只保留试运行开始前的 base_len 行，
/// 再拼本次输出。此前把旧输出整表克隆两遍（开始存一份、
/// 事件回来再克隆一份），旧输出十万行时光克隆就卡一下；
/// 现在只记行数、截断后原地拼接，旧行一个字节不复制。
pub(crate) fn replace_trial_output(lines: &mut Vec<OutputLine>,
                                   base_len: usize,
                                   output: Vec<String>) {
    lines.truncate(base_len);
    lines.reserve(output.len());
    for text in output {
        append_output_text(lines, text);
    }
}

pub(crate) struct App {
    pub(crate) cats: Vec<Category>,
    pub(crate) selected_cat: Option<usize>,
    pub(crate) canvas: Vec<Block>,
    pub(crate) output: Vec<OutputLine>,
    pub(crate) dark: bool,
    pub(crate) lang_en: bool, // 界面语言：false 中文 / true English（小地球切换）
    // 快照含画布+变量+模块：只存画布时撤销恢复不了删掉的变量/模块
    pub(crate) undo_stack: Vec<(Vec<Block>, Vec<String>, Vec<String>)>,
    pub(crate) redo_stack: Vec<(Vec<Block>, Vec<String>, Vec<String>)>,
    pub(crate) term_input: String,
    pub(crate) search_query: String, // 右侧积木搜索关键词
    pub(crate) tex_cache: TexCache,
    pub(crate) selected: Option<usize>,
    pub(crate) zoom: f32,
    pub(crate) pan: egui::Vec2,
    pub(crate) cat_springs: Vec<Spring>,
    pub(crate) flyout_spring: Spring,
    pub(crate) flyout_cat: Option<usize>,
    pub(crate) flyout_jump: Option<usize>, // 一体化面板滚动跳转目标分类
    pub(crate) flyout_open_time: f64,
    pub(crate) flyout_rect: Option<egui::Rect>, // 积木栏矩形（拖出落点/删除区判定）
    pub(crate) flyout_width: f32, // 用户拖右边缘设定的积木栏宽度（持久化）
    pub(crate) flyout_resize_start: Option<(f32, f32)>, // 拖宽起点：指针 x / 起始宽度
    pub(crate) snap_scale: Spring,
    pub(crate) snap_chain: Option<usize>,
    pub(crate) snap_flash: f32,
    pub(crate) snap_flash_rect: Option<egui::Rect>, // 吸附成功闪光的槽位（画布坐标）
    pub(crate) snap_hint_spring: Spring, // 接近槽位时高亮放大弹簧（0 静止）
    pub(crate) snap_dwell: SnapDwell, // 动态框停留计时：停得越久吸附强度越大（滞回保目标）
    pub(crate) press_springs: HashMap<String, Spring>,
    pub(crate) trash_spring: Spring,
    pub(crate) variables: Vec<String>,
    pub(crate) new_var_input: String,
    pub(crate) var_msg: String,
    pub(crate) theme_manual: bool,
    pub(crate) copy_msg: String,
    pub(crate) right_collapsed: bool,   // 右侧栏收缩到边栏（只留窄边，点开恢复）
    pub(crate) show_code_panel: bool,   // 代码预览独立展开面板
    pub(crate) show_soul_panel: bool,   // 助教 SOUL 展开区（默认收起，同代码预览）
    pub(crate) show_reverse_panel: bool, // 代码反向生成快速面板（查看代码旁入口）
    pub(crate) show_output_panel: bool, // 输出独立展开面板
    pub(crate) code_panel_rect: Option<egui::Rect>,
    pub(crate) reverse_panel_rect: Option<egui::Rect>,
    pub(crate) output_panel_rect: Option<egui::Rect>,
    // 各窗口打开当帧守卫：toggle 按钮在窗外，同帧点击不能
    // 刚开就被点外取消判定关掉（同属性框 just_opened）
    pub(crate) code_panel_just_opened: bool,
    pub(crate) reverse_panel_just_opened: bool,
    pub(crate) output_panel_just_opened: bool,
    pub(crate) note_editor_just_opened: bool,
    pub(crate) ai_just_opened: bool,
    // 右键按下位置（egui press_origin 只记左键，右键取消
    // 判定要按下/松开都在窗外，自己记）与关窗帧吞右键：
    // 右键点窗外关窗时，同帧画布不能再开属性框/工作区菜单
    pub(crate) secondary_press_pos: Option<egui::Pos2>,
    pub(crate) swallow_canvas_right_click: bool,
    // 模块胶囊条点 × 关闭帧吞左键：关闭同帧画布屏蔽随
    // show=false 失效，点击会穿透画布开属性框/选中积木
    pub(crate) ext_panel_swallow_click: bool,
    pub(crate) modules: Vec<String>,
    pub(crate) new_module_input: String,
    pub(crate) module_msg: String,
    pub(crate) flyout_drag: Option<(Block, egui::Vec2)>, // 面板拖出的积木 + 抓取偏移（积木坐标）
    pub(crate) detach_drag: Option<usize>, // 拆卸后手动跟随鼠标的独立链下标
    pub(crate) detach_grab: egui::Vec2,    // 抓取点相对拆卸链原点的偏移（画布坐标）
    // 右键菜单：(链下标, 子积木路径, 屏幕位置)
    pub(crate) context_menu: Option<(usize, Vec<u8>, egui::Pos2)>,
    pub(crate) workspace_menu: Option<egui::Pos2>, // 工作区空白右键菜单位置
    pub(crate) workspace_menu_just_opened: bool,
    pub(crate) confirm_delete_all: bool, // 删除全部二次确认
    pub(crate) context_menu_just_opened: bool, // 打开当帧跳过关闭判定，防右键/双击同帧误关
    // 属性菜单打开前状态：菜单内直接改参数不经 snapshot，
    // 首次变更时把前置状态入撤销栈，改参数可撤销
    pub(crate) context_menu_pre: Option<((Vec<Block>, Vec<String>, Vec<String>), String)>,
    // 右键记事本：正在编辑注释的积木（链下标, 子积木路径）；
    // 内容直接写积木 note，随项目/自动保存，生成 # 注释
    pub(crate) note_editor: Option<(usize, Vec<u8>)>,
    pub(crate) note_editor_rect: Option<egui::Rect>, // 上帧矩形，画布屏蔽
    // 打开记事本前状态：首次改动时入撤销栈（同属性框做法）
    pub(crate) note_editor_pre: Option<((Vec<Block>, Vec<String>, Vec<String>), String)>,
    pub(crate) canvas_rect: Option<egui::Rect>,
    pub(crate) drag_chain: Option<usize>, // 正在拖拽的链（松手判定删除/吸附，不依赖 drag_stopped）
    pub(crate) drag_grab: egui::Vec2, // 整链抓取偏移（画布坐标）：绝对定位防增量丢帧假连接
    pub(crate) drag_last_pos: Option<egui::Pos2>, // 拖拽速度跟踪：上一帧指针位置
    pub(crate) drag_velocity: egui::Vec2, // 平滑后的指针速度向量（px/s），垃圾桶三角探测用
    pub(crate) trash_armed: bool, // 垃圾桶删除已触发（滞回状态，松手判定用）
    pub(crate) inline_edit: Option<InlineEdit>, // 点击参数槽的内联编辑
    pub(crate) project_path: Option<std::path::PathBuf>,
    pub(crate) dirty: bool,
    pub(crate) last_hash: u64,
    pub(crate) last_autosave: f64,
    pub(crate) pending_new: bool,
    pub(crate) pending_open: bool,
    pub(crate) pending_hash: u64,
    pub(crate) target_lang: TargetLang,
    pub(crate) rename_input: String,
    /// 右键属性框自定义引脚输入缓冲（跨帧持久，目标变化时重置）
    pub(crate) context_custom_pin: String,
    pub(crate) context_custom_pin_key:
        Option<(usize, Vec<u8>, EditField)>,
    /// 属性框 LED 色值 HEX 输入缓冲（跨帧持久，目标变化时重置）
    pub(crate) context_color_hex: String,
    pub(crate) context_color_key: Option<(usize, Vec<u8>)>,
    /// 属性框打开时 LED 引脚/色值原值：右键/Esc 取消时回退，
    /// 左键点框外确认保留（与内联选择同一取消模式）
    pub(crate) context_led_orig:
        Option<((usize, Vec<u8>), String, String)>,
    pub(crate) serial_ports: Vec<String>,
    pub(crate) serial_selected: String,
    pub(crate) serial_baud: u32,
    pub(crate) serial_conn: Option<Box<dyn serialport::SerialPort>>,
    pub(crate) serial_connected_port: String, // 实际连接的端口（断开后保留作状态显示）
    pub(crate) serial_last_check: f64, // 上次枚举端口查断开的时间（ctx time）
    pub(crate) serial_missing_checks: u8, // 连续枚举不到已连接端口的次数，防瞬时枚举抖动误断
    pub(crate) serial_log: Vec<String>,
    pub(crate) serial_partial: String, // 未收到换行的半行（跨读包拼接，不提前断行）
    pub(crate) serial_rx_pending: Vec<u8>, // 跨读包被截断的多字节 UTF-8 尾巴
    pub(crate) serial_skip_lf: bool, // 上一包以 \r 结尾，吞掉下一包开头的 \n 防多空行
    pub(crate) serial_rx_resync: u16, // 连接/重连后待丢弃的启动乱码预算，0=已同步直接显示
    pub(crate) serial_rx_ansi: u8, // 跨包 ANSI 转义状态，颜色码不进监视日志
    pub(crate) serial_send: String,
    pub(crate) serial_msg: String,
    pub(crate) show_serial_monitor: bool, // 串口监视窗口开关（可关，串口菜单可重开）
    pub(crate) serial_monitor_rect: Option<egui::Rect>,
    pub(crate) serial_monitor_just_opened: bool, // 打开当帧跳过点外关闭，防菜单点击同帧误关
    // 上一帧有下拉弹窗开着：点选端口/波特率选项在窗口外，
    // 不能误判成点外关闭监视窗口
    pub(crate) serial_monitor_popup_open: bool,
    // 串口监视与模块面板同一套自管拖动/八向缩放（原生 Window 缩放
    // 与内容固定高脱节：放大日志区不长、滑动条不贴右缘）
    pub(crate) serial_monitor_pos: Option<egui::Pos2>,
    pub(crate) serial_monitor_drag: Option<egui::Vec2>,
    pub(crate) serial_monitor_size: egui::Vec2,
    pub(crate) serial_monitor_chrome: egui::Vec2,
    pub(crate) serial_monitor_resize: Option<(u8, egui::Pos2, egui::Rect)>,
    pub(crate) serial_monitor_blank: Vec<egui::Rect>,
    // 串口监视收起胶囊（同模块/开发板展开收起规则）
    pub(crate) serial_monitor_minimized: bool,
    pub(crate) serial_monitor_min_pos: Option<egui::Pos2>,
    pub(crate) serial_monitor_min_drag: Option<(egui::Pos2, egui::Pos2)>,
    // 通用下载：无独立面板，试运行旁「下载」一键用串口已选
    // 端口/波特率把程序写到开发板，进度/结果显示在输出区
    pub(crate) download_rx: Option<std::sync::mpsc::Receiver<DownloadEvent>>,
    pub(crate) download_status: String,
    pub(crate) download_progress: Option<u8>,
    pub(crate) download_port_name: String, // 下载用的端口（连接本身与监视共用、线程还回）
    pub(crate) download_target: DownloadTarget, // 下载目标（串口菜单选，持久化）
    pub(crate) show_board_picker: bool, // 开发板选择器窗口开关
    pub(crate) board_picker_search: String, // 选择器搜索词
    pub(crate) board_picker_category: Option<String>, // 选择器分类（None=全部）
    // 选择器过滤缓存：(分类, 搜索词) 不变不重算
    pub(crate) board_picker_cache_key: Option<(Option<String>, String)>,
    pub(crate) board_picker_filtered: Vec<usize>,
    // 选择器与模块面板同一套自管拖动/八向缩放（原生 Window
    // 缩放与内容尺寸反馈脱节，用户实测不能往下扩展）：
    // size 是自管目标外框，内容尺寸从它直接算
    pub(crate) board_picker_pos: Option<egui::Pos2>,
    pub(crate) board_picker_drag: Option<egui::Vec2>,
    pub(crate) board_picker_size: egui::Vec2,
    pub(crate) board_picker_chrome: egui::Vec2,
    pub(crate) board_picker_chrome_calibrated: bool,
    pub(crate) board_picker_resize: Option<(u8, egui::Pos2, egui::Rect)>,
    pub(crate) board_picker_blank: Vec<egui::Rect>,
    pub(crate) board_picker_rect: Option<egui::Rect>,
    pub(crate) board_picker_just_opened: bool,
    // 开发板收起胶囊（同模块面板展开/收起规则）
    pub(crate) board_picker_minimized: bool,
    pub(crate) board_picker_min_pos: Option<egui::Pos2>,
    pub(crate) board_picker_min_drag: Option<(egui::Pos2, egui::Pos2)>,
    pub(crate) download_reopen_serial: bool, // 下载结束需重开串口监视
    // 下载后重连串口重试队列：(波特率, 成功开 resync, 已重试次数, 下次时间)
    pub(crate) download_reopen: Option<(u32, bool, u8, f64)>,
    pub(crate) auto_update: bool,
    pub(crate) extensions: Vec<Extension>,       // 全部可用扩展（内置 + 以后外部 JSON）
    pub(crate) enabled_extensions: Vec<String>,  // 已启用扩展 id（持久化 settings）
    pub(crate) show_extension_manager: bool,
    // 模块面板不真关：取消动作（点外/右键/Esc/关闭键/入口）
    // 自动缩小成原面板头部条，点头部/页签/入口恢复；缩小前
    // 位置尺寸存 restore_*，条位置单独存（拖条不改恢复位置）
    pub(crate) ext_panel_minimized: bool,
    pub(crate) ext_panel_restore_pos: Option<egui::Pos2>,
    pub(crate) ext_panel_restore_size: egui::Vec2,
    pub(crate) ext_panel_min_pos: Option<egui::Pos2>,
    // 缩小条拖动：(按下指针, 按下时条位置)，松开位移小=点击恢复
    pub(crate) ext_panel_min_drag: Option<(egui::Pos2, egui::Pos2)>,
    pub(crate) ext_panel_just_opened: bool, // 打开当帧跳过点外关闭，防入口点击同帧误关
    pub(crate) ext_panel_pos: Option<egui::Pos2>,       // 模块面板位置（自管，拖动绝对跟随）
    pub(crate) ext_panel_drag: Option<egui::Vec2>,      // 拖动抓取偏移（指针-面板左上）
    pub(crate) ext_panel_size: egui::Vec2,              // 面板外框尺寸（自管，目标外框）
    pub(crate) ext_panel_chrome: egui::Vec2,            // 外框-fixed_size 差（frame 边距+标题栏），首帧校准后冻结
    pub(crate) ext_panel_chrome_calibrated: bool,       // chrome 是否已校准：校准后永不实测回写，断反馈回路
    pub(crate) ext_panel_resize: Option<(u8, egui::Pos2, egui::Rect)>, // 缩放：方向/起始指针/起始矩形
    pub(crate) ext_panel_rect: Option<egui::Rect>,      // 上帧面板矩形（空白区判定/画布屏蔽）
    pub(crate) ext_panel_blank: Vec<egui::Rect>,        // 上帧空白拖动区（拖动条/说明/分隔）
    pub(crate) ext_import_url: String, // 模块面板导入框：GitHub 链接
    pub(crate) ext_import_msg: String,
    pub(crate) ext_import_rx: Option<std::sync::mpsc::Receiver<
        Result<Extension, String>>>,
    pub(crate) favorite_extensions: Vec<String>,
    pub(crate) recent_extensions: Vec<String>,
    pub(crate) ext_tab: String,              // modules 模块面板 / ai_config AI配置 / code 代码反向
    pub(crate) custom_extensions: Vec<Extension>, // 已保存自定义扩展（持久化 settings，启动恢复）
    pub(crate) code_reverse_input: String,
    pub(crate) code_reverse_msg: String,
    // AI 生成代码：描述 -> 受限 Python -> 自动写入代码反向输入框 -> 解析生成积木
    pub(crate) ai_blocks_prompt: String,
    pub(crate) ai_blocks_msg: String,
    pub(crate) ai_blocks_rx: Option<std::sync::mpsc::Receiver<Result<AiReply, String>>>,
    pub(crate) ai_blocks_conversation: Option<u64>, // 悬浮发起生成的对话 id，结果回写该对话
    pub(crate) ai_blocks_pending_cache_key: Option<String>,
    pub(crate) ai_blocks_input_tokens: usize,
    pub(crate) trial_rx: Option<std::sync::mpsc::Receiver<TrialEvent>>,
    pub(crate) trial_reply_tx: Option<std::sync::mpsc::Sender<Option<String>>>,
    pub(crate) trial_prompt: Option<String>, // 试运行等待输入的提示（弹窗）
    pub(crate) trial_input_text: String,
    pub(crate) trial_input_focus: bool,
    pub(crate) trial_output_base_len: usize, // 本次试运行前的输出行数，事件快照截断到此行数后拼接（不克隆旧输出）
    pub(crate) update_rx: Option<std::sync::mpsc::Receiver<UpdateEvent>>,
    pub(crate) update_status: Option<UpdateStatus>, // 仅手动检测更新时显示
    pub(crate) update_manual: bool,
    pub(crate) show_ai_assistant: bool,       // 右下角悬浮 AI 助手面板
    pub(crate) show_ai_conversation_list: bool, // 面板内对话列表视图
    pub(crate) ai_conversations: Vec<AiConversation>, // 多对话，最新在前
    pub(crate) ai_active_conversation: u64,
    pub(crate) ai_next_conversation_id: u64,
    pub(crate) ai_rx: Option<std::sync::mpsc::Receiver<Result<AiReply, String>>>,
    pub(crate) ai_pending_conversation: Option<u64>, // 在途对话请求所属对话
    pub(crate) ai_answer_cache: HashMap<String, String>, // 相同问题同上下文复用，0 token
    pub(crate) ai_pending_cache_key: Option<String>,
    pub(crate) ai_pending_input_tokens: usize,
    pub(crate) ai_blocks_last_usage: String, // 代码生成用量（配置页/悬浮共用流程）
    pub(crate) ai_assistant_rect: Option<egui::Rect>, // 上帧矩形，画布屏蔽点击/缩放
    pub(crate) ai_settings: AiSettings,       // 默认关闭，开关在模块面板，用户自选接口/模型/Key
    pub(crate) ai_config_msg: String,
    pub(crate) ai_model_input: String,        // 手填模型名
    pub(crate) ai_model_search: String,       // 模型列表搜索（学 QwenPaw 筛选）
    pub(crate) ai_model_free_only: bool,      // 只看免费模型
    pub(crate) ai_model_enabled_only: bool,   // 只看已启用模型
    pub(crate) ai_model_non_reasoning_only: bool, // 只看非推理模型
    pub(crate) ai_models_rx: Option<std::sync::mpsc::Receiver<
        Result<(String, Vec<String>), String>>>,
    pub(crate) ai_test_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    pub(crate) ai_test_msg: String,
    // 模型行尾小闪电单测：一次测一个，结果按缓存键存行尾显示
    pub(crate) ai_model_test_rx: Option<std::sync::mpsc::Receiver<
        (String, Result<u128, String>)>>,
    pub(crate) ai_model_testing: Option<String>, // 正在测的缓存键
    pub(crate) ai_model_test_results: HashMap<String, Result<u128, String>>,
}

/// 内联编辑字段：普通参数 / 比较左值 / 比较右值
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum EditField { Value, Left, Right }

pub(crate) struct InlineEdit {
    pub(crate) head: usize,
    pub(crate) path: Vec<u8>,
    pub(crate) field: EditField,
    pub(crate) text: String,
    /// 引脚槽自定义输入缓冲（当前值非下拉选项时预填当前值）
    pub(crate) custom: String,
    pub(crate) focused: bool,
    /// 打开当帧跳过右键/空白取消判定，防同帧点击误关
    pub(crate) just_opened: bool,
}

impl Default for App {
    fn default() -> Self {
        // 启动恢复自动保存
        let restored = std::fs::read_to_string(autosave_path()).ok()
            .and_then(|t| serde_json::from_str::<Project>(&t).ok());
        let (mut canvas0, variables0, modules0, project_ext0, restored_msg) =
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
        // 旧自动保存里锁定下拉槽误嵌的表达式弹出、恢复下拉默认值
        sanitize_locked_slots(&mut canvas0);
        let (auto_update0, mut enabled_ext0, favorite_ext0, recent_ext0,
             ai_settings0, custom_ext0, lang_en0, flyout_width0,
             ai_conversations0, ai_active_conversation0,
             ai_next_conversation_id0, download_target0) = load_settings();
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
               flyout_open_time: 0.0, flyout_rect: None,
               flyout_width: flyout_width0, flyout_resize_start: None,
               snap_scale: Spring::new(1.0),
               snap_chain: None, snap_flash: 0.0, snap_flash_rect: None,
               snap_hint_spring: Spring::new(0.0),
               snap_dwell: SnapDwell::new(),
               press_springs: HashMap::new(), trash_spring: Spring::new(1.0),
               variables: variables0, new_var_input: String::new(),
               var_msg: String::new(), theme_manual: false, copy_msg: String::new(),
               right_collapsed: false, show_code_panel: false, show_soul_panel: false,
               show_reverse_panel: false, show_output_panel: false,
               code_panel_rect: None, reverse_panel_rect: None,
               output_panel_rect: None,
               code_panel_just_opened: false,
               reverse_panel_just_opened: false,
               output_panel_just_opened: false,
               note_editor_just_opened: false,
               ai_just_opened: false,
               secondary_press_pos: None,
               swallow_canvas_right_click: false,
               ext_panel_swallow_click: false,
               modules: modules0, new_module_input: String::new(),
               module_msg: String::new(), flyout_drag: None, canvas_rect: None,
               detach_drag: None, detach_grab: egui::Vec2::ZERO, context_menu: None, context_menu_just_opened: false, context_menu_pre: None,
               note_editor: None, note_editor_rect: None, note_editor_pre: None,
               workspace_menu: None, workspace_menu_just_opened: false,
               confirm_delete_all: false,
               drag_chain: None, drag_grab: egui::Vec2::ZERO, drag_last_pos: None,
               drag_velocity: egui::Vec2::ZERO, trash_armed: false, inline_edit: None,
               project_path: None, dirty: false, last_hash: 0, last_autosave: 0.0,
               pending_new: false, pending_open: false, pending_hash: 0, target_lang: TargetLang::Python,
               rename_input: String::new(),
               context_custom_pin: String::new(),
               context_custom_pin_key: None,
               context_color_hex: String::new(),
               context_color_key: None,
               context_led_orig: None,
               serial_ports: vec![], serial_selected: String::new(),
               serial_baud: 115200,
               serial_conn: None,
               serial_connected_port: String::new(), serial_last_check: 0.0,
               serial_missing_checks: 0, serial_log: vec![],
               serial_partial: String::new(), serial_rx_pending: vec![],
               serial_skip_lf: false,
               serial_rx_resync: 0, serial_rx_ansi: 0,
               serial_send: String::new(), serial_msg: String::new(),
               show_serial_monitor: false, serial_monitor_rect: None,
               serial_monitor_just_opened: false,
               serial_monitor_popup_open: false,
               serial_monitor_pos: None, serial_monitor_drag: None,
               serial_monitor_size: egui::vec2(420.0, 380.0),
               serial_monitor_chrome: egui::vec2(16.0, 16.0),
               serial_monitor_resize: None,
               serial_monitor_minimized: false,
               serial_monitor_min_pos: None,
               serial_monitor_min_drag: None,
               serial_monitor_blank: Vec::new(),
               download_rx: None,
               download_status: String::new(), download_progress: None,
               download_port_name: String::new(),
               download_target: download_target0,
               show_board_picker: false,
               board_picker_search: String::new(),
               board_picker_category: None,
               board_picker_cache_key: None,
               board_picker_filtered: vec![],
               board_picker_pos: None, board_picker_drag: None,
               board_picker_size: egui::vec2(780.0, 560.0),
               board_picker_chrome: egui::vec2(16.0, 16.0),
               board_picker_chrome_calibrated: false,
               board_picker_resize: None,
               board_picker_blank: Vec::new(),
               board_picker_rect: None,
               board_picker_just_opened: false,
               board_picker_minimized: false,
               board_picker_min_pos: None,
               board_picker_min_drag: None,
               download_reopen_serial: false,
               download_reopen: None,
               auto_update: auto_update0,
               extensions: all_extensions(),
               enabled_extensions: enabled_ext0,
               show_extension_manager: false, ext_panel_just_opened: false,
               ext_panel_minimized: false,
               ext_panel_restore_pos: None,
               ext_panel_restore_size: egui::vec2(820.0, 700.0),
               ext_panel_min_pos: None,
               ext_panel_min_drag: None,
               ext_panel_pos: None, ext_panel_drag: None,
               ext_panel_size: egui::vec2(820.0, 700.0),
               ext_panel_chrome: egui::vec2(16.0, 16.0),
               ext_panel_chrome_calibrated: false,
               ext_panel_resize: None,
               ext_panel_rect: None, ext_panel_blank: Vec::new(),
               ext_import_url: String::new(), ext_import_msg: String::new(),
               ext_import_rx: None,
               favorite_extensions: favorite_ext0,
               recent_extensions: recent_ext0,
               ext_tab: "modules".into(),
               custom_extensions: custom_ext0,
               code_reverse_input: String::new(),
               code_reverse_msg: String::new(),
               ai_blocks_prompt: String::new(),
               ai_blocks_msg: String::new(), ai_blocks_rx: None,
               ai_blocks_conversation: None,
               ai_blocks_pending_cache_key: None, ai_blocks_input_tokens: 0,
               trial_rx: None, trial_reply_tx: None, trial_prompt: None,
               trial_input_text: String::new(), trial_input_focus: false,
               trial_output_base_len: 0,
               update_rx: None, update_status: None, update_manual: false,
               show_ai_assistant: false,
               show_ai_conversation_list: false,
               ai_conversations: ai_conversations0,
               ai_active_conversation: ai_active_conversation0,
               ai_next_conversation_id: ai_next_conversation_id0,
               ai_rx: None,
               ai_pending_conversation: None,
               ai_answer_cache: HashMap::new(),
               ai_pending_cache_key: None,
               ai_pending_input_tokens: 0,
               ai_blocks_last_usage: String::new(),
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
        // 右键按下位置：窗口取消判定要按下/松开都在窗外，
        // egui press_origin 只记左键，右键自己记
        if ctx.input(|i| i.pointer.secondary_pressed()) {
            self.secondary_press_pos = ctx.pointer_latest_pos();
        }
        // 吞右键标志只活一帧：帧首清，窗外关窗时置位，
        // 同帧画布工作区/积木右键都读它
        self.swallow_canvas_right_click = false;
        self.ext_panel_swallow_click = false;
        // 全局右键收起：任意位置右键收起当前展开的面板
        // （模块/开发板收成胶囊，其余窗口关闭），同帧吞
        // 右键不弹画布菜单。已收起的不再处理
        if ctx.input(|i| i.pointer.secondary_clicked()) {
            let screen = ctx.screen_rect();
            if self.show_board_picker
                && !self.board_picker_minimized {
                self.board_picker_minimize(screen);
                self.swallow_canvas_right_click = true;
            } else if self.show_extension_manager
                && !self.ext_panel_minimized {
                self.ext_panel_minimize(screen);
                self.swallow_canvas_right_click = true;
            } else if self.show_serial_monitor
                && !self.serial_monitor_minimized {
                self.serial_monitor_minimize(screen);
                self.swallow_canvas_right_click = true;
            } else if self.show_reverse_panel {
                self.show_reverse_panel = false;
                self.reverse_panel_rect = None;
                self.swallow_canvas_right_click = true;
            } else if self.show_code_panel {
                self.show_code_panel = false;
                self.code_panel_rect = None;
                self.swallow_canvas_right_click = true;
            } else if self.show_output_panel {
                self.show_output_panel = false;
                self.output_panel_rect = None;
                self.swallow_canvas_right_click = true;
            } else if self.note_editor.is_some() {
                self.note_editor = None;
                self.note_editor_rect = None;
                self.swallow_canvas_right_click = true;
            } else if self.show_ai_assistant {
                self.show_ai_assistant = false;
                self.save_all_settings();
                self.swallow_canvas_right_click = true;
            }
        }
        self.poll_trial(ctx);
        self.poll_download(ctx, now);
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
            } else if self.note_editor.is_some() {
                self.note_editor = None;
                self.note_editor_rect = None;
                self.note_editor_pre = None;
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
            } else if self.show_soul_panel {
                self.show_soul_panel = false;
            } else if self.show_ai_assistant
                && self.show_ai_conversation_list {
                self.show_ai_conversation_list = false;
            } else if self.show_ai_assistant {
                self.show_ai_assistant = false;
                self.save_all_settings();
            } else if self.show_extension_manager
                && self.ext_panel_minimized {
                self.ext_panel_close();
            } else if self.show_extension_manager {
                // 模块面板 Esc 不真关，自动缩小成胶囊条
                self.ext_panel_minimize(ctx.screen_rect());
            } else if self.show_board_picker
                && self.board_picker_minimized {
                self.board_picker_close();
            } else if self.show_board_picker {
                self.board_picker_minimize(ctx.screen_rect());
            } else if self.show_serial_monitor
                && self.serial_monitor_minimized {
                self.serial_monitor_close();
            } else if self.show_serial_monitor {
                self.serial_monitor_minimize(ctx.screen_rect());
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
            let mut terminal_seen = false;
            for ev in events {
                match ev {
                    UpdateEvent::Available { tag, url, size } => {
                        terminal_seen = true;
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
                        terminal_seen = true;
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
                                self.update_status = Some(UpdateStatus::Failed("更新失败：无法启动新版本，请手动重新打开".into(), "Update failed: could not start the new version; reopen it manually".into()));
                            }
                        } else {
                            let _ = std::fs::remove_file(&tmp);
                            if self.update_manual {
                                self.update_status = Some(UpdateStatus::Failed("更新失败：无法替换程序文件".into(), "Update failed: could not replace the program file".into()));
                            }
                        }
                        self.update_manual = false;
                    }
                    UpdateEvent::UpToDate => {
                        terminal_seen = true;
                        self.update_rx = None;
                        if self.update_manual {
                            self.update_status = Some(UpdateStatus::UpToDate);
                        }
                        self.update_manual = false;
                    }
                    UpdateEvent::Failed(zh, en) => {
                        terminal_seen = true;
                        self.update_rx = None;
                        if self.update_manual {
                            self.update_status =
                                Some(UpdateStatus::Failed(zh, en));
                        }
                        self.update_manual = false;
                    }
                }
            }
            // 线程发完终局事件正常退出也会断开通道，不能当中断：
            // Available 同帧已把 update_rx 换成下载通道，误判会
            // 掐掉刚启动的下载（下载线程还在跑但结果无人接收）
            if update_disconnected_is_failure(disconnected, terminal_seen)
                && self.update_rx.is_some() {
                self.update_rx = None;
                if self.update_manual {
                    self.update_status = Some(UpdateStatus::Failed("更新失败：更新任务中断".into(), "Update failed: update task interrupted".into()));
                }
                self.update_manual = false;
            }
        }
        // GitHub 模块导入结果回 UI（后台线程拉取，不卡界面）：
        // 校验通过才注册/启用/持久化，失败只报原因不留半截模块
        if let Some(rx) = &self.ext_import_rx {
            match rx.try_recv() {
                Ok(Ok(ext)) => {
                    self.install_imported_extension(ext, " GitHub ");
                    self.ext_import_rx = None;
                }
                Ok(Err(err)) => {
                    self.ext_import_msg = format!("错误：{err}");
                    self.ext_import_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.ext_import_msg =
                        "错误：导入线程异常结束，请重试".into();
                    self.ext_import_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(
                        std::time::Duration::from_millis(200));
                }
            }
        }
        // AI 助手结果回 UI（后台线程请求，不卡界面）：
        // 结果只回写发起请求的对话，切换到别的对话不串话；
        // 发起对话已被删除则丢弃，不把它复活。
        if let Some(rx) = &self.ai_rx {
            match rx.try_recv() {
                Ok(Ok(reply)) => {
                    let usage = format_ai_usage(
                        self.ai_pending_input_tokens, &reply);
                    if let Some(key) = self.ai_pending_cache_key.take() {
                        if self.ai_answer_cache.len() >= 50 {
                            self.ai_answer_cache.clear();
                        }
                        self.ai_answer_cache.insert(key, reply.text.clone());
                    }
                    if let Some(id) = self.ai_pending_conversation.take() {
                        self.ai_set_conversation_usage(id, usage);
                        self.ai_push_message(id, false, reply.text);
                    }
                    self.ai_rx = None;
                    self.save_all_settings();
                }
                Ok(Err(err)) => {
                    self.ai_pending_cache_key = None;
                    let usage = format!(
                        "本次请求失败（发送估算约 {} token，未缓存）",
                        self.ai_pending_input_tokens);
                    if let Some(id) = self.ai_pending_conversation.take() {
                        self.ai_set_conversation_usage(id, usage);
                        self.ai_push_message(
                            id, false, format!("出错了：{err}"));
                    }
                    self.ai_rx = None;
                    self.save_all_settings();
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if let Some(id) = self.ai_pending_conversation.take() {
                        self.ai_push_message(id, false,
                            "出错了：AI 请求线程异常结束，请重试。".into());
                    }
                    self.ai_rx = None;
                    self.save_all_settings();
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
                    self.ai_blocks_last_usage = format_ai_usage(
                        self.ai_blocks_input_tokens, &reply);
                    if let Some(key) =
                            self.ai_blocks_pending_cache_key.take() {
                        if self.ai_answer_cache.len() >= 50 {
                            self.ai_answer_cache.clear();
                        }
                        self.ai_answer_cache
                            .insert(key, reply.text.clone());
                    }
                    let usage = format!("（{}）", self.ai_blocks_last_usage);
                    self.apply_ai_blocks_answer(&reply.text, &usage);
                    self.ai_blocks_rx = None;
                }
                Ok(Err(err)) => {
                    self.ai_blocks_pending_cache_key = None;
                    self.set_ai_blocks_error(format!("错误：{err}"));
                    if let Some(id) = self.ai_blocks_conversation.take() {
                        self.ai_push_message(
                            id, false, self.ai_blocks_msg.clone());
                    }
                    self.save_all_settings();
                    self.ai_blocks_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.set_ai_blocks_error(
                        "错误：AI 生成代码线程异常结束，请重试。".into());
                    if let Some(id) = self.ai_blocks_conversation.take() {
                        self.ai_push_message(
                            id, false, self.ai_blocks_msg.clone());
                    }
                    self.save_all_settings();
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
                        &mut self.serial_skip_lf,
                        &mut self.serial_rx_resync,
                        &mut self.serial_rx_ansi, &buf[..n]);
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
            // 空闲时也周期唤醒做端口插拔检测
            ctx.request_repaint_after(
                std::time::Duration::from_millis(500));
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
        if !typing && self.note_editor.is_none()
            && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
            if ctx.input(|i| i.modifiers.shift) { self.redo(); } else { self.undo(); }
        }
        if !typing && self.note_editor.is_none()
            && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y)) {
            self.redo();
        }
        if !typing && self.context_menu.is_none()
            && self.note_editor.is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Delete)
                             || i.key_pressed(egui::Key::Backspace)) {
            if let Some(i) = self.selected {
                if i < self.canvas.len() {
                    self.snapshot();
                    self.canvas.remove(i);
                    self.selected = None;
                    self.output.push("已删除选中积木（Delete）".to_string().into());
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
                    // 文件项最长「另存为...」，100px 足够；
                    // 200px 时右侧大片空白（「...」是打开对话框
                    // 的省略号，不是文字被截断）。设置菜单有
                    // 「深色（跟随系统）」长文案，仍保留 200px。
                    ui.set_min_width(100.0);
                    if ui.button(if en { "New" } else { "新建" }).clicked() {
                        if self.dirty && !self.pending_new {
                            self.pending_new = true;
                            self.pending_hash = self.state_hash();
                            self.output.push("有未保存修改，再点一次新建将清空（自动保存仍保留）".to_string().into());
                        } else {
                            self.snapshot();
                            self.canvas.clear();
                            self.variables = vec!["A".into()];
                            self.modules.clear();
                            self.project_path = None;
                            self.pending_new = false;
                            self.write_autosave();
                            self.output.push("已新建空白项目".to_string().into());
                        }
                        ui.close_menu();
                    }
                    if ui.button(if en { "Open..." } else { "打开..." }).clicked() {
                        if self.dirty && !self.pending_open {
                            self.pending_open = true;
                            self.pending_hash = self.state_hash();
                            self.output.push("有未保存修改，再点一次打开将覆盖当前项目".to_string().into());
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
                    // 状态行：“状态” + 状态灯 + 同色加粗文字，
                    // 已保存绿灯绿字 / 未保存黄灯黄字。
                    ui.horizontal(|ui| {
                        ui.label(if en { "Status" } else { "状态" });
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(16.0, 16.0), egui::Sense::hover());
                        draw_status_light(ui.painter(), rect.center(),
                            5.0, ui.visuals().window_fill,
                            file_status_light_color(self.dirty));
                        ui.label(egui::RichText::new(
                            file_status_text(self.dirty, en))
                            .color(file_status_light_color(self.dirty))
                            .strong());
                    });
                });
                ui.menu_button(if en { "Settings" } else { "设置" }, |ui| {
                    // 菜单给足宽度：「深色（跟随系统）」/MicroPython
                    // 一行放下，不再挤着换行（与关于菜单同做法）。
                    ui.set_min_width(200.0);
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
                        if en { "Serial monitor" } else { "串口监视窗口" }).changed() {
                        if self.serial_monitor_minimized {
                            // 收起时点菜单展开，不关闭
                            self.show_serial_monitor = true;
                            self.serial_monitor_minimized = false;
                            self.serial_monitor_just_opened = true;
                        } else if self.show_serial_monitor {
                            self.serial_monitor_just_opened = true;
                        }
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
                    // 波特率用 egui 原生子菜单（菜单内 menu_button
                    // 悬停展开）：此前自绘 Area 子菜单在父菜单外，
                    // 按下选项时父菜单判定点在菜单外先关闭，
                    // 点击永远到不了选项，选了没反应。
                    // 原生子菜单由菜单系统统一处理悬停与点击。
                    if self.serial_conn.is_some() {
                        // 连接期间不许改选，防显示与实际连接不一致
                        ui.add_enabled(false, egui::SelectableLabel::new(
                            false, format!("{} {}",
                                if en { "Baud rate" } else { "波特率" },
                                self.serial_baud)));
                    } else {
                        let current_baud = self.serial_baud;
                        let mut chosen_baud: Option<u32> = None;
                        ui.menu_button(format!("{} {}",
                            if en { "Baud rate" } else { "波特率" },
                            current_baud), |ui| {
                            for baud in [9600u32, 57600, 115200,
                                         230400, 460800, 921600] {
                                if ui.selectable_label(
                                    current_baud == baud,
                                    baud.to_string()).clicked() {
                                    chosen_baud = Some(baud);
                                }
                            }
                        });
                        if let Some(baud) = chosen_baud {
                            self.serial_baud = baud;
                        }
                    }
                    // 当前板子名按钮：点开开发板选择器（精选
                    // 板子按家族分类+搜索），界面不加解释文字
                    if ui.button(self.download_target.label())
                        .clicked() {
                        self.show_board_picker = true;
                        self.board_picker_minimized = false;
                        self.board_picker_just_opened = true;
                        self.board_picker_search.clear();
                        // 打开时定位到当前板子的分类，
                        // MicroPython 则看全部
                        self.board_picker_category =
                            self.download_target.pio_board()
                                .map(|b| pio_board_category(&b.id)
                                    .to_string());
                        ui.close_menu();
                    }
                    ui.separator();
                    if self.serial_conn.is_some() {
                        ui.label(format!("{} {} @ {}", if en { "Connected" } else { "已连接" }, self.serial_connected_port, self.serial_baud));
                        if ui.button(if en { "Disconnect" } else { "断开" }).clicked() {
                            self.serial_disconnect("串口已断开".into());
                        }
                    } else if ui.button(if en { "Connect" } else { "连接" }).clicked() {
                        self.serial_connect(now);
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
        // 收起窄边随放大后的按钮加宽，保证 40px 胶囊居中不挤边
        let right_w = if self.right_collapsed { 64.0 } else { 350.0 };
        egui::SidePanel::right("code").exact_width(right_w).resizable(false).show(ctx, |ui| {
          if self.right_collapsed {
            ui.add_space(8.0);
            // 窄边只留无文字图标胶囊：居中，点开恢复右侧栏
            ui.vertical_centered(|ui| {
                if sidebar_toggle_button(ui, true, en) {
                    self.right_collapsed = false;
                }
            });
          } else {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(if en { "Search blocks" } else { "搜索积木" });
                ui.with_layout(egui::Layout::right_to_left(
                    egui::Align::Center), |ui| {
                    if sidebar_toggle_button(ui, false, en) {
                        self.right_collapsed = true;
                    }
                });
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
                    if self.show_code_panel {
                        self.code_panel_just_opened = true;
                    } else { self.code_panel_rect = None; }
                }
                if ui.button(if self.show_reverse_panel {
                    if en { "Hide" } else { "收起反向" }
                } else if en { "From code" } else { "反向生成" })
                    .on_hover_text(if en { "Paste Python, parse to blocks" } else { "粘贴 Python 代码，解析生成积木" })
                    .clicked() {
                    self.show_reverse_panel = !self.show_reverse_panel;
                    if self.show_reverse_panel {
                        self.reverse_panel_just_opened = true;
                    } else {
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
                    if self.show_output_panel {
                        self.output_panel_just_opened = true;
                    } else { self.output_panel_rect = None; }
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
            let mut copy_line: Option<String> = None;
            // 输出框固定高度：内容再多也只在框内滚动，
            // 不随行数长高把下方试运行/终端/AI 输入往下压。
            // auto_shrink 双关 + min/max 同高，空输出时也占满固定高。
            let out_h = if searching { 120.0 } else { 190.0 };
            // 虚拟滚动：只布局/绘制可见的十几行。此前十万行
            // 输出每帧全量建 Label 排版，窗口直接未响应；
            // 现在行数再多每帧成本恒定，滚动/复制全部不受影响。
            copy_line = output_scroll_wrap(
                ui, &self.output, "out", Some(out_h));
            if let Some(line) = copy_line {
                ctx.copy_text(line);
                self.copy_msg = if en { "Line copied".into() } else { "已复制该行".into() };
            }
            ui.separator();
            ui.horizontal(|ui| {
                if spring_button(ui, &mut self.press_springs, if en { "Run" } else { "试运行" }, dt) {
                    self.trial_run();
                }
                // 下载只有一个按键：用串口菜单已选端口/波特率，
                // 把当前程序写到开发板并运行，不开独立烧录面板
                let download_label = if self.download_rx.is_some() {
                    if en { "Downloading" } else { "下载中" }
                } else if en { "Download" } else { "下载" };
                if spring_button(ui, &mut self.press_springs, download_label, dt)
                    && self.download_rx.is_none() {
                    self.start_download();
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
            if self.download_rx.is_some() || !self.download_status.is_empty() {
                if let Some(percent) = self.download_progress {
                    ui.add(egui::ProgressBar::new(percent as f32 / 100.0)
                        .text(format!("{percent}%")));
                }
                if !self.download_status.is_empty() {
                    ui.label(egui::RichText::new(&self.download_status)
                        .size(12.0)
                        .color(ui.visuals().weak_text_color()));
                }
            }
            ui.separator();
            ui.label(if en { "Terminal" } else { "终端" });
            // 终端快捷两项：串口监视（开关窗口，内含端口选择/刷新/连接）/清屏
            ui.horizontal(|ui| {
                if ui.button(if en { "Serial monitor" } else { "串口监视" }).clicked() {
                    if self.show_serial_monitor
                        && self.serial_monitor_minimized {
                        // 收起时点入口展开，不关闭
                        self.serial_monitor_minimized = false;
                        self.serial_monitor_just_opened = true;
                    } else {
                        (self.show_serial_monitor,
                         self.serial_monitor_just_opened) =
                            serial_monitor_toggle(
                                self.show_serial_monitor);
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
                .collapsible(false)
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
            if self.code_panel_just_opened {
                self.code_panel_just_opened = false;
            } else if self.window_cancelled_outside(
                ctx, self.code_panel_rect) {
                open = false;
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
                .collapsible(false)
                .order(egui::Order::Foreground)
                .default_size([640.0, 520.0])
                .min_size([420.0, 320.0])
                .resizable(true).movable(true)
                .show(ctx, |ui| {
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
                        // 完整结果已进输出栏，这里只显示短预览，
                        // 长报错不再拉长反向生成窗口
                        let preview = status_msg_preview(
                            &self.code_reverse_msg, true);
                        ui.label(egui::RichText::new(preview)
                            .size(12.0)
                            .color(if is_err {
                                egui::Color32::from_rgb(255, 59, 48)
                            } else { ui.visuals().weak_text_color() }));
                    }
                    // 代码框不固定：填满面板剩余区，右滚动条
                    // 吸附右侧边栏；按钮在顶部始终可达。
                    code_reverse_input(ui, "code_reverse_quick",
                        &mut self.code_reverse_input,
                        if en { "Paste Python, e.g. print(1 + 2)" } else { "粘贴 Python 代码，如 print(1 + 2)" });
                });
            if let Some(resp) = resp {
                self.reverse_panel_rect = Some(resp.response.rect);
            }
            if self.reverse_panel_just_opened {
                self.reverse_panel_just_opened = false;
            } else if self.window_cancelled_outside(
                ctx, self.reverse_panel_rect) {
                open = false;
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
                .collapsible(false)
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
                        if !self.copy_msg.is_empty() {
                            ui.label(egui::RichText::new(&self.copy_msg)
                                .size(12.0)
                                .color(egui::Color32::from_rgb(52, 199, 89)));
                        }
                    });
                    // 自适应换行虚拟滚动，同右侧输出栏
                    copy_line_full = output_scroll_wrap(
                        ui, &self.output, "output_full", None);
                });
            if let Some(line) = copy_line_full {
                ctx.copy_text(line);
                self.copy_msg = if en { "Line copied".into() } else { "已复制该行".into() };
            }
            if let Some(resp) = resp {
                self.output_panel_rect = Some(resp.response.rect);
            }
            if self.output_panel_just_opened {
                self.output_panel_just_opened = false;
            } else if self.window_cancelled_outside(
                ctx, self.output_panel_rect) {
                open = false;
            }
            if !open {
                self.show_output_panel = false;
                self.output_panel_rect = None;
            }
        }

        // 开发板选择器：串口菜单板子名按钮打开
        self.board_picker_window(ctx, en);

        // 右键记事本：注释不在积木栏，右键积木点「记事本」打开；
        // 内容直接写积木 note，随项目/自动保存，生成代码时写成
        // 该积木上方的 # 注释。窗口可拖动缩放，Esc/点叉关闭，
        // 改动即保存（无保存按钮），首次改动入撤销栈。
        if let Some((head, path)) = self.note_editor.clone() {
            if head >= self.canvas.len()
                || self.canvas[head].get_path(&path).is_none() {
                self.note_editor = None;
                self.note_editor_rect = None;
                self.note_editor_pre = None;
            } else {
                let block_name = self.canvas[head].get_path(&path)
                    .map(|b| b.prefix_label()).unwrap_or_default();
                let mut open = true;
                let resp = egui::Window::new(
                    if en { "Notepad" } else { "记事本" })
                    .id(egui::Id::new("block_notepad"))
                    .open(&mut open)
                    .collapsible(false)
                .order(egui::Order::Foreground)
                    .default_size([420.0, 360.0])
                    .min_size([300.0, 220.0])
                    .resizable(true).movable(true)
                    .show(ctx, |ui| {
                        ui.label(egui::RichText::new(&block_name)
                            .size(12.0)
                            .color(ui.visuals().weak_text_color()));
                        let avail = ui.available_size();
                        let rows = ((avail.y / 19.0).ceil() as usize)
                            .max(4);
                        if let Some(b) =
                            self.canvas[head].get_mut_path(&path) {
                            fixed_multiline_input(ui, "block_notepad_text",
                                &mut b.note,
                                if en { "Write a note" }
                                else { "写注释" },
                                avail, rows, false, true);
                        }
                    });
                if let Some(resp) = resp {
                    self.note_editor_rect = Some(resp.response.rect);
                }
                // 首次改动：打开前状态入撤销栈（只入一次）
                if let Some((pre, pre_json)) = self.note_editor_pre.take() {
                    if serde_json::to_string(&self.canvas)
                        .unwrap_or_default() != pre_json {
                        self.undo_stack.push(pre);
                        if self.undo_stack.len() > 100 {
                            self.undo_stack.remove(0);
                        }
                        self.redo_stack.clear();
                    } else {
                        self.note_editor_pre = Some((pre, pre_json));
                    }
                }
                if self.note_editor_just_opened {
                    self.note_editor_just_opened = false;
                } else if self.window_cancelled_outside(
                    ctx, self.note_editor_rect) {
                    open = false;
                }
                if !open {
                    self.note_editor = None;
                    self.note_editor_rect = None;
                    self.note_editor_pre = None;
                }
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
        // 打开即显示（未连接也能在窗口内选端口/刷新/连接）
        if self.show_serial_monitor
            && self.serial_monitor_minimized {
            // 收起胶囊「▶ 串口监视 ×」：点条展开，拖动移条，
            // × 直接关（同模块面板）
            let screen = ctx.screen_rect();
            let bar_size = egui::vec2(184.0, 44.0);
            let bar_pos = ext_panel_snap_pos(clamp_ext_panel_pos(
                self.serial_monitor_min_pos.unwrap_or(screen.min),
                bar_size, screen));
            self.serial_monitor_min_pos = Some(bar_pos);
            let mut restore = false;
            let mut close = false;
            let mut close_rect = egui::Rect::NOTHING;
            let bar = egui::Area::new(
                egui::Id::new("serial_monitor_min_bar"))
                .order(egui::Order::Foreground)
                .fixed_pos(bar_pos)
                .show(ctx, |ui| {
                    egui::Frame::window(ui.style())
                        .rounding(14.0)
                        .show(ui, |ui| {
                            ui.set_min_size(bar_size
                                - egui::vec2(24.0, 16.0));
                            ui.set_max_size(bar_size
                                - egui::vec2(24.0, 16.0));
                            ui.horizontal_centered(|ui| {
                                ui.label("▶");
                                ui.label(if en { "Serial monitor" }
                                         else { "串口监视" });
                                ui.with_layout(
                                    egui::Layout::right_to_left(
                                        egui::Align::Center),
                                    |ui| {
                                        let btn = ui.add(
                                            egui::Button::new("×")
                                                .frame(false));
                                        close_rect = btn.rect;
                                        if btn.clicked() {
                                            close = true;
                                        }
                                    });
                            });
                        });
                });
            let bar_rect = bar.response.rect;
            self.serial_monitor_rect = Some(bar_rect);
            self.serial_monitor_blank = vec![bar_rect];
            if ctx.input(|i| i.pointer.primary_pressed()) {
                if let Some(pointer) = ctx.pointer_latest_pos() {
                    if bar_rect.contains(pointer)
                        && !close_rect.contains(pointer) {
                        self.serial_monitor_min_drag =
                            Some((pointer, bar_pos));
                    }
                }
            }
            if let Some((press, start_pos)) =
                self.serial_monitor_min_drag {
                if ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        self.serial_monitor_min_pos = Some(
                            clamp_ext_panel_pos(
                                start_pos + (pointer - press),
                                bar_size, screen));
                        ctx.request_repaint();
                    }
                }
                if ctx.input(|i| i.pointer.primary_released()) {
                    self.serial_monitor_min_drag = None;
                    if ctx.pointer_latest_pos()
                        .map(|p| (p - press).length() < 5.0)
                        .unwrap_or(false) {
                        restore = true;
                    }
                }
            }
            if close {
                self.serial_monitor_close();
                self.ext_panel_swallow_click = true;
            } else if restore {
                self.serial_monitor_minimized = false;
                self.serial_monitor_just_opened = true;
            }
        } else if self.show_serial_monitor {
            if self.serial_monitor_just_opened
                && self.serial_conn.is_none() {
                self.refresh_serial_ports();
            }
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
            // 几何量化整像素：分数位置/尺寸每帧回写会让标题文字抖
            let panel_pos = ext_panel_snap_pos(self.serial_monitor_pos.unwrap());
            let panel_size = ext_panel_snap_size(self.serial_monitor_size);
            let panel_fixed = ext_panel_fixed_size(
                panel_size, self.serial_monitor_chrome);
            let mut blank_rects: Vec<egui::Rect> = Vec::new();
            let mut serial_open = true;
            let serial_resp = egui::Window::new(if en { "Serial monitor" } else { "串口监视" })
                .id(egui::Id::new("serial_monitor_panel"))
                .open(&mut serial_open)
                .collapsible(false)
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
                // 端口行：选端口/波特率、刷新、连接/断开都在
                // 监视窗口内完成，不必回顶栏串口菜单；连接
                // 期间端口与波特率锁定，防显示与实际不一致
                let connected = self.serial_conn.is_some();
                let port_row = ui.horizontal(|ui| {
                    let port_text = if connected {
                        self.serial_connected_port.clone()
                    } else if self.serial_selected.is_empty() {
                        if en { "No port".to_string() }
                        else { "无端口".to_string() }
                    } else { self.serial_selected.clone() };
                    ui.add_enabled_ui(!connected, |ui| {
                        egui::ComboBox::from_id_salt(
                            "serial_monitor_port")
                            .selected_text(port_text)
                            .width(130.0)
                            .show_ui(ui, |ui| {
                                if self.serial_ports.is_empty() {
                                    ui.label(if en {
                                        "No serial device"
                                    } else { "未检测到串口设备" });
                                }
                                for port in self.serial_ports.clone() {
                                    ui.selectable_value(
                                        &mut self.serial_selected,
                                        port.clone(), &port);
                                }
                            });
                        egui::ComboBox::from_id_salt(
                            "serial_monitor_baud")
                            .selected_text(
                                self.serial_baud.to_string())
                            .width(90.0)
                            .show_ui(ui, |ui| {
                                for baud in [9600u32, 57600,
                                             115200, 230400,
                                             460800, 921600] {
                                    ui.selectable_value(
                                        &mut self.serial_baud,
                                        baud, baud.to_string());
                                }
                            });
                    });
                    if ui.button(if en { "Refresh" }
                                 else { "刷新" }).clicked() {
                        self.refresh_serial_ports();
                    }
                    if connected {
                        if ui.button(if en { "Disconnect" }
                                     else { "断开" }).clicked() {
                            self.serial_disconnect(
                                "串口已断开".into());
                        }
                    } else if ui.button(if en { "Connect" }
                                        else { "连接" }).clicked() {
                        self.serial_connect(now);
                    }
                    ui.label(if connected {
                        if en { "Connected" } else { "已连接" }
                    } else if en { "Disconnected" }
                    else { "已断开" });
                });
                blank_rects.push(port_row.response.rect);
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
                let log_h = (ui.available_height() - 56.0).max(80.0);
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
                        self.serial_rx_ansi = 0;
                    }
                });
            });
            if let Some(resp) = serial_resp {
                self.serial_monitor_chrome = ext_panel_measure_chrome(
                    resp.response.rect.size(), panel_fixed);
                self.serial_monitor_rect = Some(resp.response.rect);
                if self.serial_monitor_drag.is_none()
                    && self.serial_monitor_resize.is_none() {
                    self.serial_monitor_pos = Some(ext_panel_snap_pos(resp.response.rect.min));
                }
            }
            self.serial_monitor_blank = blank_rects;
            if !serial_open {
                // 展开时关闭键直接关
                self.serial_monitor_close();
                self.ext_panel_swallow_click = true;
            } else if self.serial_monitor_just_opened {
                self.serial_monitor_just_opened = false;
            } else if !self.serial_monitor_popup_open
                && self.left_clicked_outside(
                    ctx, self.serial_monitor_rect) {
                // 左键点窗外收起胶囊（下拉弹窗开着时是点选
                // 端口/波特率选项，不收起）
                self.serial_monitor_minimize(ctx.screen_rect());
            }
            self.serial_monitor_popup_open =
                ctx.memory(|m| m.any_popup_open());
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
            // 分类过多时列表可滚动（滚轮+拖滚动条），
            // 底部模块入口固定不随列表滚走
            let cat_scroll_h =
                (ui.available_height() - 74.0).max(80.0);
            egui::ScrollArea::vertical().id_salt("cats_scroll")
                .auto_shrink([false, false])
                .min_scrolled_height(cat_scroll_h)
                .max_height(cat_scroll_h)
                .show(ui, |ui| {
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
            });
            // 模块面板入口锚定分类栏底部：无文字芯片图标 + 悬停提示
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            let entry_clicked = ui.vertical_centered(|ui| {
                module_panel_entry(ui)
            }).inner;
            if entry_clicked {
                // 入口展开/收起切换：未开->展开，全尺寸->收起
                // 成胶囊条，胶囊->展开（真关只点胶囊 ×）
                if !self.show_extension_manager {
                    self.show_extension_manager = true;
                    self.ext_panel_minimized = false;
                    self.ext_panel_just_opened = true;
                } else if self.ext_panel_minimized {
                    self.ext_panel_restore();
                } else {
                    self.ext_panel_minimize(ctx.screen_rect());
                }
            }
            ui.add_space(6.0);
        });

        // 子功能面板一体化：全部大类单列长滚动依次衔接，分类标题+分割线；
        // 点左侧分类滚动跳转定位，可上下连续滚动到其他大类功能
        if self.flyout_cat.is_some() {
          if self.flyout_spring.value > 0.02 {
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
            // 积木栏恢复占位侧栏：不覆盖画布、不按最长积木自动扩宽。
            // 宽度由用户拖右边缘决定（默认 232，见下方拖宽把手），
            // 长积木在窄栏里截断+悬停预览，拖宽后完整显示。
            let screen = ctx.screen_rect();
            let target_w = flyout_width_clamp(self.flyout_width,
                screen.width(), cat_panel_w, right_w);
            let panel_w = target_w
                * self.flyout_spring.value.clamp(0.05, 1.05);
            let fly_fill = ctx.style().visuals.panel_fill;
            // 滚动条轨道色在 ctx 样式层改：只改面板 ui 的 visuals
            // 轨道仍是 extreme_bg_color 近黑（实测黑框约 35px 逻辑宽
            // = 轨道+右留白），画完积木栏立即恢复，不影响其它面板
            let prev_extreme = ctx.style().visuals.extreme_bg_color;
            ctx.style_mut(|s| s.visuals.extreme_bg_color = fly_fill);
            let flyout_response = egui::SidePanel::left("flyout")
                .exact_width(panel_w)
                .resizable(false)
                // 关掉面板自带分隔线：它在右缘预留一条未填充的空带，
                // 露出窗口底色成黑条，边上还带一条细线
                .show_separator_line(false)
                .frame(egui::Frame::default()
                    .fill(fly_fill)
                    // 无边框线：面板描边与拖宽把手线叠加会形成黑白粗线，
                    // 且拖动时把手线变粗，看起来像线被一起放大
                    .stroke(egui::Stroke::NONE)
                    // 右侧零留白：右留白+滚动条轨道叠成一条宽黑框，
                    // 滚动条直接贴面板右缘，拖宽判定在与画布的分割线上
                    .inner_margin(egui::Margin {
                        left: 16.0, right: 0.0, top: 12.0, bottom: 12.0 }))
                .show(ctx, |ui| {
                ui.set_width((panel_w - 16.0).max(40.0));
                // 滚动条轨道色默认是 extreme_bg_color（深色近黑），
                // 在积木栏右缘形成一条黑条；改成与面板同色，只留滑块可见
                ui.visuals_mut().extreme_bg_color = fly_fill;
                // 展开/收起动画期间面板不可交互，防截断积木误触生成
                if !flyout_ready { ui.disable(); }
                let scroll_h = ui.available_height().max(100.0);
                egui::ScrollArea::vertical().id_salt("flyout_scroll")
                    // 滑动条常显并预留其宽度，积木不被滑动条压住遮挡
                    .scroll_bar_visibility(
                        egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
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
            ctx.style_mut(|s| s.visuals.extreme_bg_color = prev_extreme);
            let fly_rect = flyout_response.response.rect;
            self.flyout_rect = Some(fly_rect);
            // 面板分配宽与 frame 实际宽若有差，差带无人绘制露出
            // 窗口底色（近黑）成黑框；在背景层预填面板色到右缘外，
            // 中央画布随后绘制会盖住属于画布的部分，只剩差带被填
            ctx.layer_painter(egui::LayerId::background()).rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(fly_rect.right(), fly_rect.top()),
                    egui::pos2(fly_rect.right() + 64.0, fly_rect.bottom())),
                0.0, fly_fill);
            // 右边缘拖宽把手：判定区以积木栏与画布分割线（画布网格
            // 左缘）为中心跨线，拖动改宽度并在松手保存；
            // 展开动画期间不响应，防动画宽度与拖宽互相打架。
            if flyout_ready && self.flyout_spring.value >= 0.99 {
                let handle_rect = flyout_resize_handle_rect(fly_rect,
                    self.canvas_rect.map(|r| r.left()));
                let mut handle_resp = None;
                egui::Area::new(egui::Id::new("flyout_resize_handle"))
                .order(egui::Order::Foreground)
                    .fixed_pos(handle_rect.min)
                    .show(ctx, |ui| {
                        let (_rect, resp) = ui.allocate_exact_size(
                            handle_rect.size(), egui::Sense::drag());
                        // 把手不可见：不画竖线/三点，只靠悬停光标与提示，
                        // 避免拖动时线条变粗、与画布边缘叠成黑白粗线
                        handle_resp = Some(resp);
                    });
                if let Some(resp) = handle_resp {
                    let resp = resp
                        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                        .on_hover_text(if en {
                            "Drag to resize block panel"
                        } else { "拖动调整积木栏宽度" });
                    if resp.drag_started() {
                        let press_x = ctx.pointer_latest_pos()
                            .or_else(|| ctx.input(|i|
                                i.pointer.press_origin()))
                            .map(|p| p.x).unwrap_or(handle_rect.center().x);
                        self.flyout_resize_start = Some((press_x, target_w));
                    }
                    if self.flyout_resize_start.is_some()
                        && ctx.input(|i| i.pointer.primary_down()) {
                        if let (Some((start_x, start_w)),
                                Some(pointer)) = (
                            self.flyout_resize_start,
                            ctx.pointer_latest_pos()) {
                            self.flyout_width = flyout_resized_width(
                                start_w, pointer.x - start_x,
                                screen.width(), cat_panel_w, right_w);
                            ctx.request_repaint();
                        }
                    }
                    if resp.drag_stopped()
                        || (self.flyout_resize_start.is_some()
                            && ctx.input(|i|
                                i.pointer.primary_released())) {
                        self.flyout_resize_start = None;
                        self.save_all_settings();
                    }
                }
            } else if self.flyout_resize_start.take().is_some() {
                self.save_all_settings();
            }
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
          } else {
            self.flyout_rect = None;
            if self.flyout_resize_start.take().is_some() {
                self.save_all_settings();
            }
          }
        } else {
            self.flyout_rect = None;
            if self.flyout_resize_start.take().is_some() {
                self.save_all_settings();
            }
        }

        // 模块面板（模块列表 / AI 助手配置 / 代码反向生成三页签）
        if self.ext_tab == "ai" { self.ext_tab = "code".into(); }
        if self.show_extension_manager && self.ext_panel_minimized {
            // 收起胶囊「▶ 模块面板 ×」：点条展开，拖动移条，
            // × 直接关
            let screen = ctx.screen_rect();
            let bar_size = egui::vec2(184.0, 44.0);
            let bar_pos = ext_panel_snap_pos(clamp_ext_panel_pos(
                self.ext_panel_min_pos.unwrap_or(screen.min),
                bar_size, screen));
            self.ext_panel_min_pos = Some(bar_pos);
            let mut restore = false;
            let mut close = false;
            let mut close_rect = egui::Rect::NOTHING;
            let bar = egui::Area::new(egui::Id::new("ext_panel_min_bar"))
                .order(egui::Order::Foreground)
                .fixed_pos(bar_pos)
                .show(ctx, |ui| {
                    egui::Frame::window(ui.style())
                        .rounding(14.0)
                        .show(ui, |ui| {
                            ui.set_min_size(bar_size
                                - egui::vec2(24.0, 16.0));
                            ui.set_max_size(bar_size
                                - egui::vec2(24.0, 16.0));
                            ui.horizontal_centered(|ui| {
                                ui.label("▶");
                                ui.label(if en { "Modules" }
                                         else { "模块面板" });
                                ui.with_layout(
                                    egui::Layout::right_to_left(
                                        egui::Align::Center),
                                    |ui| {
                                        let btn = ui.add(
                                            egui::Button::new("×")
                                                .frame(false));
                                        close_rect = btn.rect;
                                        if btn.clicked() {
                                            close = true;
                                        }
                                    });
                            });
                        });
                });
            let bar_rect = bar.response.rect;
            self.ext_panel_rect = Some(bar_rect);
            self.ext_panel_blank = vec![bar_rect];
            if ctx.input(|i| i.pointer.primary_pressed()) {
                if let Some(pointer) = ctx.pointer_latest_pos() {
                    if bar_rect.contains(pointer)
                        && !close_rect.contains(pointer) {
                        self.ext_panel_min_drag =
                            Some((pointer, bar_pos));
                    }
                }
            }
            if let Some((press, start_pos)) = self.ext_panel_min_drag {
                if ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        self.ext_panel_min_pos = Some(
                            clamp_ext_panel_pos(
                                start_pos + (pointer - press),
                                bar_size, screen));
                        ctx.request_repaint();
                    }
                }
                if ctx.input(|i| i.pointer.primary_released()) {
                    self.ext_panel_min_drag = None;
                    if ctx.pointer_latest_pos()
                        .map(|p| (p - press).length() < 5.0)
                        .unwrap_or(false) {
                        restore = true;
                    }
                }
            }
            if close {
                self.ext_panel_close();
                self.ext_panel_swallow_click = true;
            } else if restore {
                self.ext_panel_restore();
            }
        } else if self.show_extension_manager {
            let ext_list = self.extensions.clone();
            let enabled = self.enabled_extensions.clone();
            let mut open = self.show_extension_manager;
            let mut toggles: Vec<(String, bool)> = Vec::new();
            let mut import_request = false;
            let mut local_import_request = false;
            let mut code_reverse_generate = false;
            let mut ai_generate_request = false;
            let mut hover_preview: Option<Extension> = None;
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
            // 几何单源 + 整像素：位置/尺寸只由初始化/拖动/缩放改，
            // 量化后写回状态本身；实测窗口矩形永不回写（旧版每帧
            // 回写 pos/chrome，三页签内容宽高不同就互相追赶：
            // 内容撑大外框->chrome 变大->fixed_size 变小->外框缩回
            // ->chrome 变小->再撑大，标题与三点随之抖动）。
            let panel_pos = ext_panel_snap_pos(self.ext_panel_pos.unwrap());
            let panel_size = ext_panel_snap_size(self.ext_panel_size);
            self.ext_panel_pos = Some(panel_pos);
            self.ext_panel_size = panel_size;
            let panel_fixed = ext_panel_fixed_size(
                panel_size, self.ext_panel_chrome);
            let mut blank_rects: Vec<egui::Rect> = Vec::new();
            let win_resp = egui::Window::new(if en { "Modules" } else { "模块面板" }).open(&mut open)
                .collapsible(false)
                .order(egui::Order::Foreground)
                .movable(false)
                .constrain(false) // 自管钳制；egui 默认屏幕钳制会让上下拖动差一截
                .current_pos(panel_pos)
                // 尺寸自管：fixed_size 使三页签内容高低不再反撑窗口，
                // 缩放全靠上方八向边缘判定，上下左右一致。
                .resizable(false)
                .fixed_size(panel_fixed)
                .show(ctx, |ui| {
                    // 内容区钉死为 panel_fixed（min=max）：旧版按实测
                    // available_size 设 min，上一帧外框被某页签内容
                    // 撑大后 avail 跟着大、min 跟着大，外框缩不回去，
                    // 与 chrome 回写叠成振荡。钉死后内容再宽再高也
                    // 只能在框内滚动/裁剪，外框恒等于状态尺寸，
                    // 三页签切换标题/三点纹丝不动。
                    ui.set_min_size(panel_fixed);
                    ui.set_max_width(panel_fixed.x);
                    ui.set_max_height(panel_fixed.y);
                    // 三点独立排在三个子面板页签之上：预留 24px
                    // 高整行，整组与顶部标题一样按窗口外框中心
                    // 居中常显，不随当前子面板内容变化漂移；
                    // 同时是拖动入口。
                    let (bar_rect, bar_resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 24.0),
                        egui::Sense::click_and_drag());
                    let dragging = self.ext_panel_drag.is_some();
                    let bar_resp = bar_resp
                        .on_hover_cursor(if dragging {
                            egui::CursorIcon::Grabbing
                        } else { egui::CursorIcon::Grab })
                        .on_hover_text(if en {
                            "Drag panel"
                        } else { "拖动面板" });
                    blank_rects.push(bar_rect);
                    // 横向锚定状态外框中心（与顶部标题同一判定）：
                    // 只由 panel_pos/panel_size 决定，不用内容行中心
                    // （随子面板变窄左移），也不用上帧实测外框宽
                    // （实测值随内容撑缩、滞后一帧，是抖动源之一）。
                    let grip = ext_panel_tab_dots_rect(
                        bar_rect, panel_pos.x + panel_size.x / 2.0);
                    let active = bar_resp.hovered() || dragging;
                    let grip_fill = if active {
                        ui.visuals().widgets.hovered.bg_fill
                    } else {
                        ui.visuals().widgets.inactive.bg_fill
                    };
                    let grip_stroke = if active {
                        ui.visuals().selection.stroke
                    } else {
                        ui.visuals().widgets.inactive.bg_stroke
                    };
                    ui.painter().rect_filled(grip, 10.0, grip_fill);
                    ui.painter().rect_stroke(grip, 10.0, grip_stroke);
                    // 三点对应三个子面板：只有当前选中的发光，
                    // 未选中的灯灭；位置固定不抖。
                    for index in 0..3 {
                        draw_module_light_state(ui.painter(),
                            grip.center() + egui::vec2(
                                (index as f32 - 1.0) * 16.0, 0.0),
                            4.5, ui.visuals().window_fill,
                            ext_panel_tab_dot_on(&self.ext_tab, index),
                            ui.visuals().widgets.inactive
                                .fg_stroke.color);
                    }
                    // 三页签固定等分整行：位置/高度不随内容变化，
                    // 面板缩到最小时也不会被裁掉或挤到一侧。
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        // 页签宽取整：分数宽让居中文字落在半像素抖动
                        let tab_w = (((ui.available_width() - 12.0)
                            / 3.0).floor()).max(96.0);
                        for (tab, label) in [("modules", if en { "Modules" } else { "模块" }),
                                             ("ai_config", if en { "AI settings" } else { "AI 助手配置" }),
                                             ("code", if en { "Code to blocks" } else { "代码反向生成" })] {
                            let selected = self.ext_tab == tab;
                            if ui.add_sized([tab_w, 34.0],
                                egui::Button::new(
                                    egui::RichText::new(label)
                                        .strong())
                                    .selected(selected)).clicked() {
                                self.ext_tab = tab.into();
                            }
                        }
                    });
                    blank_rects.push(ui.separator().rect);
                    if self.ext_tab == "modules" {
                    ui.horizontal(|ui| {
                        ui.label(if en { "Import" } else { "导入" });
                        let importing = self.ext_import_rx.is_some();
                        let resp = ui.add_enabled(!importing,
                            egui::TextEdit::singleline(
                                &mut self.ext_import_url)
                            .hint_text("GitHub 链接，如 https://github.com/作者/仓库")
                            .desired_width(
                                (ui.available_width() - 110.0)
                                    .clamp(160.0, 560.0)));
                        if resp.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            import_request = true;
                        }
                        if ui.add_enabled(!importing,
                            egui::Button::new(if importing {
                                if en { "Importing..." } else { "导入中..." }
                            } else if en { "Import" } else { "导入" }))
                            .clicked() {
                            import_request = true;
                        }
                    });
                    if !self.ext_import_msg.is_empty() {
                        let is_err = self.ext_import_msg
                            .starts_with("错误");
                        ui.label(egui::RichText::new(&self.ext_import_msg)
                            .size(12.0)
                            .color(if is_err {
                                egui::Color32::from_rgb(255, 59, 48)
                            } else {
                                ui.visuals().weak_text_color()
                            }));
                    }
                    }
                    blank_rects.push(ui.separator().rect);
                    if self.ext_tab == "ai_config" {
                        ui.horizontal(|ui| {
                            let (mark, _) = ui.allocate_exact_size(
                                egui::vec2(32.0, 32.0),
                                egui::Sense::hover());
                            draw_ai_mark(ui.painter(), mark);
                            ui.label(egui::RichText::new(
                                if en { "AI settings" }
                                else { "AI 助手配置" })
                                .strong().size(16.0));
                            ui.with_layout(
                                egui::Layout::right_to_left(
                                    egui::Align::Center), |ui| {
                                if ai_assistant_switch(ui,
                                        self.ai_settings.assistant_on,
                                        en) {
                                    self.ai_settings.assistant_on =
                                        !self.ai_settings.assistant_on;
                                    if !self.ai_settings.assistant_on {
                                        self.show_ai_assistant = false;
                                        self.show_ai_conversation_list = false;
                                    }
                                    self.save_all_settings();
                                }
                                ui.label(if en { "AI assistant" }
                                         else { "AI 助手" });
                            });
                        });
                        ui.strong(if en { "AI generate code" } else { "AI 生成代码" });
                        fixed_multiline_input(ui, "ai_blocks_prompt",
                            &mut self.ai_blocks_prompt,
                            "描述想要的程序，如：重复 5 次输出计数",
                            egui::vec2(AI_FIXED_INPUT_WIDTH,
                                       AI_PROMPT_INPUT_HEIGHT),
                            2, false, false);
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
                                // 报错与生成结果全文进输出栏，
                                // 按钮旁只留短预览，不拉长窗口
                                let detail_in_output = is_err
                                    || self.ai_blocks_msg
                                        .starts_with("AI 已生成代码");
                                let preview = status_msg_preview(
                                    &self.ai_blocks_msg,
                                    detail_in_output);
                                ui.label(egui::RichText::new(preview)
                                    .size(12.0)
                                    .color(if is_err {
                                        egui::Color32::from_rgb(255, 59, 48)
                                    } else {
                                        ui.visuals().weak_text_color()
                                    }));
                            }
                        });
                        let fill_h = (ui.available_height() - 16.0).max(80.0); // 留间距余量，内容总高不超钉死框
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
                            let preview = status_msg_preview(
                                &self.code_reverse_msg, true);
                            ui.label(egui::RichText::new(preview)
                                .size(12.0)
                                .color(if is_err {
                                    egui::Color32::from_rgb(255, 59, 48)
                                } else { ui.visuals().weak_text_color() }));
                        }
                        // 代码框不固定：填满页签剩余区，右滚动条
                        // 吸附右侧边栏；按钮在顶部始终可达。
                        code_reverse_input(ui, "code_reverse_tab",
                            &mut self.code_reverse_input,
                            if en { "Paste Python, e.g. print(1 + 2)" } else { "粘贴 Python 代码，如 print(1 + 2)" });
                    } else {
                        // 应用面板：图标网格，一格一个模块，
                        // 点格子导入/停用，悬停看积木预览；
                        // 末尾加号格本地导入 .json 模块文件
                        let fill_h = (ui.available_height() - 16.0).max(80.0); // 留间距余量，内容总高不超钉死框
                        egui::ScrollArea::vertical().id_salt("module_panel")
                            .auto_shrink([false, false])
                            .min_scrolled_height(fill_h)
                            .max_height(fill_h)
                            .show(ui, |ui| {
                            let avail_w = ui.available_width();
                            let cols = (((avail_w + 12.0) / 132.0).floor()
                                as usize).max(1);
                            let tile_w = (avail_w
                                - (cols - 1) as f32 * 12.0) / cols as f32;
                            // 末尾 None 是加号格（本地导入），
                            // 与模块格同尺寸排在网格最后
                            let mut tiles: Vec<Option<Extension>> =
                                ext_list.iter().cloned().map(Some).collect();
                            tiles.push(None);
                            for row in tiles.chunks(cols) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    for tile in row {
                                        if let Some(ext) = tile {
                                            let colour =
                                                egui::Color32::from_rgb(
                                                    ext.colour[0], ext.colour[1],
                                                    ext.colour[2]);
                                            let on = ext.available
                                                && enabled.contains(&ext.id);
                                            let (rect, resp) = ui
                                                .allocate_exact_size(
                                                    egui::vec2(tile_w, 148.0),
                                                    egui::Sense::click());
                                            let resp = if ext.available {
                                                resp.on_hover_cursor(
                                                    egui::CursorIcon::PointingHand)
                                            } else { resp };
                                            if resp.hovered() {
                                                hover_preview =
                                                    Some(ext.clone());
                                            }
                                            if resp.clicked() && ext.available {
                                                toggles.push(
                                                    (ext.id.clone(), !on));
                                            }
                                            let painter = ui.painter_at(rect);
                                            painter.rect_filled(rect, 14.0,
                                                if resp.hovered() {
                                                    ui.visuals()
                                                        .widgets.hovered.bg_fill
                                                } else {
                                                    ui.visuals().faint_bg_color
                                                });
                                            if on {
                                                painter.rect_stroke(rect, 14.0,
                                                    egui::Stroke::new(1.5_f32, colour));
                                            }
                                            // 应用图标：圆角色块 + 单字
                                            let icon = egui::Rect::from_center_size(
                                                egui::pos2(rect.center().x,
                                                           rect.top() + 44.0),
                                                egui::vec2(64.0, 64.0));
                                            painter.rect_filled(icon, 16.0,
                                                if ext.available { colour }
                                                else {
                                                    colour.linear_multiply(0.45)
                                                });
                                            painter.text(icon.center(),
                                                egui::Align2::CENTER_CENTER,
                                                if ext.icon.is_empty() { "模" }
                                                else { &ext.icon },
                                                egui::FontId::proportional(28.0),
                                                egui::Color32::WHITE);
                                            if on {
                                                draw_module_light(&painter,
                                                    egui::pos2(icon.right() - 2.0,
                                                               icon.top() + 2.0),
                                                    6.0,
                                                    ui.visuals().window_fill);
                                            }
                                            // 名称居中，长名截断防溢出格子
                                            let max_chars = ((tile_w - 12.0)
                                                / 13.0).max(3.0) as usize;
                                            let mut name: String = ext.name
                                                .chars().take(max_chars).collect();
                                            if ext.name.chars().count()
                                                > max_chars {
                                                name.push('…');
                                            }
                                            painter.text(
                                                egui::pos2(rect.center().x,
                                                           rect.top() + 92.0),
                                                egui::Align2::CENTER_CENTER,
                                                name,
                                                egui::FontId::proportional(14.0),
                                                if ext.available {
                                                    ui.visuals().text_color()
                                                } else {
                                                    ui.visuals()
                                                        .weak_text_color()
                                                });
                                            // 状态药丸：导入/停用/未开通
                                            let (pill_text, pill_fill, pill_fg) =
                                                if !ext.available {
                                                    (if en { "Coming soon" }
                                                     else { "未开通" },
                                                     ui.visuals().faint_bg_color,
                                                     ui.visuals()
                                                         .weak_text_color())
                                                } else if on {
                                                    (if en { "Disable" }
                                                     else { "停用" },
                                                     ui.visuals().faint_bg_color,
                                                     colour)
                                                } else {
                                                    (if en { "Import" }
                                                     else { "导入" },
                                                     colour,
                                                     egui::Color32::WHITE)
                                                };
                                            let pill_w = pill_text.chars()
                                                .map(|c| if (c as u32) > 127 {
                                                    13.0 } else { 7.0 })
                                                .sum::<f32>() + 24.0;
                                            let pill = egui::Rect::from_center_size(
                                                egui::pos2(rect.center().x,
                                                           rect.top() + 122.0),
                                                egui::vec2(pill_w, 24.0));
                                            painter.rect_filled(pill, 12.0,
                                                pill_fill);
                                            painter.text(pill.center(),
                                                egui::Align2::CENTER_CENTER,
                                                pill_text,
                                                egui::FontId::proportional(12.0),
                                                pill_fg);
                                        } else {
                                        // 加号格：本地上传模块 .json，
                                        // 与 GitHub 导入同一校验
                                        let importing =
                                            self.ext_import_rx.is_some();
                                        let (rect, resp) = ui
                                            .allocate_exact_size(
                                                egui::vec2(tile_w, 148.0),
                                                egui::Sense::click());
                                        let resp = if importing { resp }
                                            else {
                                                resp.on_hover_cursor(
                                                    egui::CursorIcon::PointingHand)
                                                    .on_hover_text(if en {
                                                        "Import a local module .json file"
                                                    } else {
                                                        "选择本地模块 .json 文件导入"
                                                    })
                                            };
                                        if resp.clicked() && !importing {
                                            local_import_request = true;
                                        }
                                        let painter = ui.painter_at(rect);
                                        painter.rect_filled(rect, 14.0,
                                            if resp.hovered() && !importing {
                                                ui.visuals()
                                                    .widgets.hovered.bg_fill
                                            } else {
                                                ui.visuals().faint_bg_color
                                            });
                                        let accent = ui.visuals()
                                            .selection.stroke.color;
                                        painter.rect_stroke(rect, 14.0,
                                            egui::Stroke::new(1.5_f32,
                                                if importing {
                                                    ui.visuals()
                                                        .weak_text_color()
                                                } else { accent }));
                                        let icon = egui::Rect::from_center_size(
                                            egui::pos2(rect.center().x,
                                                       rect.top() + 44.0),
                                            egui::vec2(64.0, 64.0));
                                        painter.rect_filled(icon, 16.0,
                                            ui.visuals().faint_bg_color);
                                        painter.rect_stroke(icon, 16.0,
                                            egui::Stroke::new(1.5_f32,
                                                if importing {
                                                    ui.visuals()
                                                        .weak_text_color()
                                                } else { accent }));
                                        let plus_colour = if importing {
                                            ui.visuals().weak_text_color()
                                        } else { accent };
                                        let c = icon.center();
                                        painter.line_segment(
                                            [egui::pos2(c.x - 14.0, c.y),
                                             egui::pos2(c.x + 14.0, c.y)],
                                            egui::Stroke::new(4.0_f32,
                                                plus_colour));
                                        painter.line_segment(
                                            [egui::pos2(c.x, c.y - 14.0),
                                             egui::pos2(c.x, c.y + 14.0)],
                                            egui::Stroke::new(4.0_f32,
                                                plus_colour));
                                        painter.text(
                                            egui::pos2(rect.center().x,
                                                       rect.top() + 92.0),
                                            egui::Align2::CENTER_CENTER,
                                            if en { "Local import" }
                                            else { "本地导入" },
                                            egui::FontId::proportional(14.0),
                                            ui.visuals().text_color());
                                        let pill_text = if importing {
                                            if en { "Importing..." }
                                            else { "导入中..." }
                                        } else if en { "Choose file" }
                                        else { "选择文件" };
                                        let pill_w = pill_text.chars()
                                            .map(|c| if (c as u32) > 127 {
                                                13.0 } else { 7.0 })
                                            .sum::<f32>() + 24.0;
                                        let pill = egui::Rect::from_center_size(
                                            egui::pos2(rect.center().x,
                                                       rect.top() + 122.0),
                                            egui::vec2(pill_w, 24.0));
                                        painter.rect_filled(pill, 12.0,
                                            if importing {
                                                ui.visuals().faint_bg_color
                                            } else { accent });
                                        painter.text(pill.center(),
                                            egui::Align2::CENTER_CENTER,
                                            pill_text,
                                            egui::FontId::proportional(12.0),
                                            if importing {
                                                ui.visuals()
                                                    .weak_text_color()
                                            } else {
                                                egui::Color32::WHITE
                                            });
                                        }
                                    }
                                });
                                ui.add_space(12.0);
                            }
                        });
                    }
                    // 内容下方剩余空白整块作拖动区：子面板空白处也能拖，
                    // 不只标题栏/拖动条（控件都在其上方布局，不被抢）。
                    let rest = ui.available_size();
                    if rest.y > 12.0 {
                        // 扣行间距再分配：分配满 rest 会叠上间距
                        // 超出钉死框高几像素，内容总高随页签不同
                        // 又把外框撑得忽高忽低。
                        let (rest_rect, _) = ui.allocate_exact_size(
                            egui::vec2(rest.x.max(0.0), rest.y - 8.0),
                            egui::Sense::hover());
                        ui.painter().rect_filled(rest_rect, 8.0,
                            ui.visuals().faint_bg_color);
                        blank_rects.push(rest_rect);
                    }
                });
            if let Some(win) = win_resp {
                // chrome 只在首帧校准一次后冻结：frame 边距+标题栏
                // 高是样式常量，与当前页签内容无关；每帧实测回写
                // 会把内容撑缩误记成 chrome 变化，反馈振荡。
                let (chrome, calibrated) = ext_panel_calibrate_chrome(
                    self.ext_panel_chrome,
                    self.ext_panel_chrome_calibrated,
                    win.response.rect.size(), panel_fixed);
                self.ext_panel_chrome = chrome;
                self.ext_panel_chrome_calibrated = calibrated;
                // 面板矩形用状态几何，不用实测矩形：拖动/缩放/点外
                // 关闭/画布屏蔽都以状态为准，实测滞后/撑缩不进判定。
                self.ext_panel_rect = Some(egui::Rect::from_min_size(
                    panel_pos, panel_size));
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
            // 展开时关闭键直接关；左键点窗外、右键点窗内
            // 空白收起成胶囊（右键窗外同收起）
            if !open {
                self.ext_panel_close();
                self.ext_panel_swallow_click = true;
            } else if self.ext_panel_just_opened {
                self.ext_panel_just_opened = false;
            } else if !self.ext_panel_minimized
                && self.left_clicked_outside(
                        ctx, self.ext_panel_rect) {
                self.ext_panel_minimize(ctx.screen_rect());
            }
            if code_reverse_generate && self.apply_code_reverse() {
                // 解析成功缩小看画布新链，不真关
                self.ext_panel_minimize(ctx.screen_rect());
            }
            if ai_generate_request {
                let prompt = self.ai_blocks_prompt.clone();
                self.start_ai_blocks_generation(prompt, false);
            }
            if import_request && self.ext_import_rx.is_none() {
                let url = self.ext_import_url.trim().to_string();
                if url.is_empty() {
                    self.ext_import_msg =
                        "错误：先粘贴 GitHub 链接".into();
                } else {
                    // 已导入的自定义模块可同 id 更新，其余（含内置）
                    // 撞 id 拒绝，校验在后台线程做不卡界面
                    let existing = self.extensions_for_import();
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.ext_import_rx = Some(rx);
                    self.ext_import_msg = "导入中...".into();
                    std::thread::spawn(move || {
                        let _ = tx.send(
                            fetch_github_module(&url, &existing));
                    });
                }
            }
            if local_import_request && self.ext_import_rx.is_none() {
                // 加号格本地导入：选 .json 模块文件，与 GitHub
                // 导入同一大小上限和校验；取消选择不报错
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(if en { "Module JSON" }
                                else { "模块 JSON" }, &["json"])
                    .pick_file() {
                    let existing = self.extensions_for_import();
                    match load_local_module(&path, &existing) {
                        Ok(ext) => self.install_imported_extension(
                            ext, "本地"),
                        Err(err) => {
                            self.ext_import_msg =
                                format!("错误：{err}");
                        }
                    }
                }
            }
            for (id, on) in toggles {
                self.set_extension_enabled(&id, on);
            }
        }

        // AI 悬浮面板窗外取消预检（画布之前）：面板本体在
        // 画布之后绘制，右键点外若等面板处再关，同帧画布
        // 已开属性框/工作区菜单；用上帧矩形（含启动器，
        // 点启动器 toggle 不算窗外）提前关并吞右键
        if self.show_ai_assistant && !self.ai_just_opened
            && self.window_cancelled_outside(
                ctx, self.ai_assistant_rect) {
            self.show_ai_assistant = false;
            self.show_ai_conversation_list = false;
            self.save_all_settings();
        }

        // 中央画布
        egui::CentralPanel::default().show(ctx, |ui| {
            let (canvas_rect, bg_resp) = ui.allocate_exact_size(
                ui.available_size(), egui::Sense::click_and_drag());
            self.canvas_rect = Some(canvas_rect);
            // 指针在模块面板/串口监视上或拖/缩放它们时，
            // 画布不平移不缩放不抢积木拖拽（缩放带在外框外 4px，
            // 屏蔽范围 expand(8) 覆盖）
            let pointer_over_panel = self.ext_panel_swallow_click
                || (self.show_extension_manager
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
                        .unwrap_or(false)
                    || self.note_editor_rect.map(|r| r.contains(pointer))
                        .unwrap_or(false)
                    || self.board_picker_rect.map(|r| r.contains(pointer))
                        .unwrap_or(false)
                    || self.flyout_rect.map(|r| r.contains(pointer))
                        .unwrap_or(false)).unwrap_or(false);
            let bg_pan = if bg_resp.dragged() && !pointer_over_panel {
                bg_resp.drag_delta()
            } else { egui::Vec2::ZERO };
            // 内联下拉打开时，空白左键/右键只取消选择框，
            // 不同时取消选中或打开工作区菜单
            let inline_dropdown_open = self.inline_edit.as_ref()
                .map(|e| e.head < self.canvas.len()
                    && self.canvas[e.head].get_path(&e.path)
                        .map(|b| b.dropdown_options(e.field).is_some())
                        .unwrap_or(false))
                .unwrap_or(false);
            if bg_resp.clicked() && !pointer_over_panel {
                if inline_dropdown_open {
                    self.inline_edit = None;
                } else {
                    self.selected = None;
                }
            }
            // 关窗帧吞右键：右键点窗外关了某个窗口，同帧
            // 画布不再开工作区菜单/属性框
            let swallow_right = self.swallow_canvas_right_click;
            if bg_resp.secondary_clicked() && !pointer_over_panel
                && !swallow_right && inline_dropdown_open {
                self.inline_edit = None;
            } else if bg_resp.secondary_clicked() && !pointer_over_panel
                && !swallow_right {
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
            // 删除显示固定 54x54；判定只看指针小半径+滞回（blocks.rs）
            let trash_rect = trash_base;
            // 功能区 = 画布左侧分类栏+积木栏区域，拖链松手在此删除；
            // 积木栏是占位侧栏，功能区右界即画布左界（拖回栏上即删除）
            let func_rect = egui::Rect::from_min_max(
                egui::pos2(self.flyout_rect.map(|r| r.right())
                    .unwrap_or(canvas_rect.min.x), canvas_rect.top()),
                canvas_rect.max);
            // 拖拽速度跟踪（指数平滑，停住时快速衰减防误判）
            let dragging_now = self.drag_chain.is_some()
                || self.detach_drag.is_some();
            let drag_idx = self.drag_chain.or(self.detach_drag);
            let drag_block_rect = drag_idx
                .and_then(|i| self.canvas.get(i))
                .map(|b| block_screen_rect(b, canvas_rect, self.pan, self.zoom));
            if pointer_down && dragging_now {
                // 速度以指针为准：长积木包围盒不参与垃圾桶判定
                if let Some(p) = ctx.pointer_latest_pos() {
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
            // 垃圾桶滞回状态每帧更新（松手帧 dragging 仍在，
            // 判定在下方松手分支读 trash_armed）；不拖拽即清零
            self.trash_armed = dragging_now && ctx.pointer_latest_pos()
                .map(|p| trash_delete_armed(self.trash_armed, p,
                                             trash_rect, self.drag_velocity))
                .unwrap_or(false);
            let near_trash = self.trash_armed;
            if pointer_down && (self.drag_chain.is_some()
                || self.detach_drag.is_some()) {
                if let Some(r) = drag_block_rect {
                    if block_over_function_area(r, func_rect) {
                        // 功能区删除提示：左侧区域红色罩（顶层绘制）
                        let fg = ctx.layer_painter(egui::LayerId::new(
                            egui::Order::Foreground,
                            egui::Id::new("function_delete_hint")));
                        fg.rect_filled(egui::Rect::from_min_max(
                            egui::pos2(0.0, canvas_rect.top()),
                            egui::pos2(func_rect.min.x, canvas_rect.bottom())),
                            0.0, egui::Color32::from_rgba_unmultiplied(
                                255, 59, 48, 46));
                        fg.text(egui::pos2(func_rect.min.x / 2.0,
                                canvas_rect.center().y),
                            egui::Align2::CENTER_CENTER, if en { "Release to delete" } else { "松手删除" },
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
                                let custom = match b.dropdown_options(field) {
                                    Some(opts) if b.is_pin_field(field)
                                        && !opts.contains(&text.as_str()) =>
                                        text.clone(),
                                    _ => String::new(),
                                };
                                // 切换槽位先提交旧编辑，不静默丢弃
                                if let Some(old) = self.inline_edit.take() {
                                    if old.head != i || old.path != path
                                        || old.field != field {
                                        self.snapshot();
                                        if old.head < self.canvas.len() {
                                            // 范围槽切换提交同样钳制超范围手打值
                                            let old_range = self.canvas[old.head]
                                                .get_path(&old.path)
                                                .and_then(|ob| ob.slot_range(old.field));
                                            let old_text = match old_range {
                                                Some(r) => clamp_range_text(r, &old.text),
                                                None => old.text.trim().to_string(),
                                            };
                                            if let Some(ob) = self.canvas[old.head]
                                                .get_mut_path(&old.path) {
                                                match old.field {
                                                    EditField::Value =>
                                                        ob.value = old_text,
                                                    EditField::Left =>
                                                        ob.left_text = old_text,
                                                    EditField::Right =>
                                                        ob.right_text = old_text,
                                                }
                                            }
                                        }
                                    }
                                }
                                // 同一槽再点 = 收起下拉/编辑（toggle）
                                let same = self.inline_edit.as_ref()
                                    .map(|e| e.head == i && e.path == path
                                         && e.field == field)
                                    .unwrap_or(false);
                                self.inline_edit = if same { None } else {
                                    Some(InlineEdit {
                                        head: i, path, field, text, custom,
                                        focused: false, just_opened: true })
                                };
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
                if resp.secondary_clicked() && self.detach_drag.is_none()
                    && !self.swallow_canvas_right_click {
                    if inline_dropdown_open {
                        // 下拉打开时右键只取消选择框，不开属性框
                        self.inline_edit = None;
                    } else if self.context_menu.is_some() {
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
                        if self.trash_armed
                            || block_over_function_area(br, func_rect) {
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
                            if let Some(t) = find_snap_dwell(&targets,
                                &self.canvas[i], drag_pos, zoom,
                                &self.snap_dwell,
                                ctx.input(|inp| inp.time)) {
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
                            if self.trash_armed
                                || block_over_function_area(br, func_rect) {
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
                                if let Some(t) = find_snap_dwell(&targets,
                                    &self.canvas[i], drag_pos, zoom,
                                    &self.snap_dwell,
                                    ctx.input(|inp| inp.time)) {
                                    action = Some(Action::Snap(i, t));
                                }
                            }
                        }
                    }
                }
            }
            if ctx.input(|inp| inp.pointer.primary_released())
                && self.detach_drag.is_none() && self.flyout_drag.is_none() {
                // 本次拖拽结束（逐块/兜底松手判定已完成）：停留清零，
                // 下次拖拽重新计；拆卸/面板拖出在各自分支清，不误清
                self.snap_dwell.clear();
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
                            if self.trash_armed
                                || block_over_function_area(br, func_rect) {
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
                                if let Some(t) = find_snap_dwell(&targets,
                                    &self.canvas[idx], drag_pos, zoom,
                                    &self.snap_dwell,
                                    ctx.input(|inp| inp.time)) {
                                    action = Some(Action::Snap(idx, t));
                                }
                            }
                        }
                    }
                } else {
                    self.detach_drag = None;
                }
            }
            if action.is_some() && self.detach_drag.is_none()
                && ctx.input(|inp| inp.pointer.primary_released()) {
                // 拆卸松手判定已用完停留加成
                self.snap_dwell.clear();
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
                        .map(|r| block_over_function_area(r, func_rect))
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
                        let now = ctx.input(|i| i.time);
                        if let Some(mut hint) = snap_candidate_dwell(
                                &targets, &self.canvas[d], drag_pos, zoom,
                                1.6, &self.snap_dwell, now) {
                            // 动态框停留计时：同目标续计、强度随时间涨，
                            // 框越停越实，松手容差同步扩大
                            let dwell = self.snap_dwell
                                .observe(Some(&hint), now);
                            hint.strength = hint.strength.max(dwell);
                            self.snap_hint_spring.target = 1.0;
                            let drag_clone = self.canvas[d].clone();
                            draw_snap_hint(&painter, &hint, &drag_clone,
                                drag_pos, canvas_rect.min + pan, zoom,
                                self.snap_hint_spring.value, now);
                            hint_shown = true;
                            ctx.request_repaint();
                        }
                    }
                }
            }
            if !hint_shown && self.flyout_drag.is_none() {
                self.snap_hint_spring.target = 0.0;
                // 动态框消失（移开/近垃圾桶/未拖拽）：停留清零，
                // 扫过目标不停留不攒强度
                self.snap_dwell.clear();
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
                        "math_number" | "list_create" | "text" | "input"
                        | "hw_pin") =>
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
                let mut cancel = esc;
                // 下拉槽（引脚/模式/电平/波特率等）点开选项列表选，
                // 不用手打；其余槽仍是文本内联编辑。
                let dropdown = b.dropdown_options(edit.field);
                let pin_field = b.is_pin_field(edit.field);
                let range = b.slot_range(edit.field);
                let is_color = b.kind == "ext_led_color"
                    && edit.field == EditField::Value
                    && b.input.is_none();
                // LED 引脚槽（双槽左槽/单槽值）：与颜色同一
                // 取消模式，不走普通文本失焦即确认
                let is_led_pin = b.kind.starts_with("ext_led_")
                    && ((b.is_two_slot()
                         && edit.field == EditField::Left)
                        || (b.is_ext_pin_only()
                            && edit.field == EditField::Value));
                let inline_area = egui::Area::new(egui::Id::new("inline_edit"))
                .order(egui::Order::Foreground)
                    .fixed_pos(screen.min)
                    .show(ctx, |ui| {
                        if is_color {
                            // LED 色值：调色板+RGB+HEX，框内点选
                            // 不关可连续改，左键点外确认，
                            // 右键/Esc 取消不写回
                            egui::Frame::popup(ui.style())
                                .inner_margin(egui::Margin::same(8.0))
                                .show(ui, |ui| {
                                    ui.set_max_width(270.0);
                                    if edit.custom.is_empty() {
                                        edit.custom = format_led_color(
                                            parse_led_color(&edit.text));
                                        edit.text = edit.custom.clone();
                                    }
                                    let _ = color_palette_editor(ui,
                                        &mut edit.text,
                                        &mut edit.custom, 250.0);
                                });
                        } else if let Some(options) = dropdown {
                            egui::Frame::popup(ui.style())
                                .inner_margin(egui::Margin::same(6.0))
                                .show(ui, |ui| {
                                    ui.set_max_width(280.0);
                                    if pin_field {
                                        let cur = edit.text.clone();
                                        let (chosen, _, custom_ok) =
                                            pin_menu_options(ui, options,
                                                &cur, &mut edit.custom, en);
                                        if let Some(op) = chosen {
                                            edit.text = op;
                                            confirm = true;
                                        } else if let Some(pin) = custom_ok {
                                            edit.text = pin;
                                            confirm = true;
                                        }
                                    } else {
                                        let (chosen, _) = menu_options(
                                            ui, options, &edit.text);
                                        if let Some(op) = chosen {
                                            edit.text = op;
                                            confirm = true;
                                        }
                                    }
                                });
                        } else if let Some(range) = range {
                            // 范围槽：输入框 + 横滑块。滑块出不了界，
                            // 手打超范围确认时钳到边界；点滑块会让
                            // 输入框失焦，所以这里失焦不确认，
                            // 回车或点框外才确认，右键/Esc 取消。
                            egui::Frame::popup(ui.style())
                                .inner_margin(egui::Margin::same(6.0))
                                .show(ui, |ui| {
                                    ui.set_max_width(260.0);
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(
                                            &mut edit.text)
                                        .desired_width(220.0)
                                        .font(egui::FontId::proportional(
                                            (14.0 * self.zoom)
                                                .clamp(11.0, 20.0))));
                                    if !edit.focused {
                                        resp.request_focus();
                                        edit.focused = true;
                                    }
                                    if resp.lost_focus() && ctx.input(|i|
                                        i.key_pressed(egui::Key::Enter)) {
                                        confirm = true;
                                    }
                                    range_slider(ui, &mut edit.text,
                                                 range, 208.0);
                                });
                        } else {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut edit.text)
                                .desired_width((screen.width() - 8.0).max(48.0))
                                .font(egui::FontId::proportional(
                                    (14.0 * self.zoom).clamp(11.0, 20.0))));
                            if !edit.focused {
                                resp.request_focus();
                                edit.focused = true;
                            }
                            if resp.lost_focus() {
                                if ctx.input(|i|
                                    i.key_pressed(egui::Key::Enter)) {
                                    confirm = true;
                                } else if !esc && !is_led_pin {
                                    confirm = true; // 点别处失焦也确认
                                }
                                // LED 引脚失焦不确认：左键点外
                                // 由下方统一判定确认，右键取消
                            }
                        }
                    });
                // 下拉选择框：右键任意位置或左键点框外空白取消
                // （与属性框一致），不写回；文本内联编辑保持失焦确认。
                // LED 引脚/颜色、范围滑块：框内不关，左键点外
                // 确认，右键/Esc 取消不写回（统一取消模式）。
                if (dropdown.is_some() || range.is_some()
                    || is_color || is_led_pin) && !confirm {
                    let pointer_in_popup = ctx.pointer_latest_pos()
                        .map(|pointer| inline_area.response.rect
                            .contains(pointer))
                        .unwrap_or(false);
                    if dropdown.is_some() {
                        if inline_dropdown_cancel(edit.just_opened,
                            ctx.input(|i| i.pointer.secondary_clicked()),
                            ctx.input(|i| i.pointer.primary_clicked()),
                            pointer_in_popup) {
                            cancel = true;
                        }
                    } else {
                        let (c, x) = inline_popup_action(
                            edit.just_opened,
                            ctx.input(|i| i.pointer.secondary_clicked()),
                            ctx.input(|i| i.pointer.primary_clicked()),
                            pointer_in_popup, esc);
                        confirm = c;
                        cancel = x;
                    }
                }
                edit.just_opened = false;
                if cancel {
                    // Esc/右键/空白点击取消，不写回
                } else if confirm {
                    // 无变化不入撤销栈、不清重做栈；
                    // 范围槽手打超范围在此钳到边界
                    let new_text = if is_color {
                        format_led_color(parse_led_color(&edit.text))
                    } else {
                        match range {
                            Some(r) => clamp_range_text(r, &edit.text),
                            None => edit.text.trim().to_string(),
                        }
                    };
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
                enum MenuAction { Copy, Delete, Detach, DetachInput(u8), Rename, Note }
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
                let has_note = self.canvas[head].get_path(&path)
                    .map(|b| b.has_note()).unwrap_or(false);
                // LED 属性框取消回退：首次打开记引脚/色值原值，
                // 右键/Esc 关闭回退，左键点外确认保留
                if let Some(b) = self.canvas[head].get_path(&path) {
                    if b.kind.starts_with("ext_led_") {
                        let key = (head, path.clone());
                        if self.context_led_orig.as_ref()
                            .map(|(k, _, _)| k) != Some(&key) {
                            self.context_led_orig = Some((key,
                                b.left_text.clone(), b.value.clone()));
                        }
                    } else {
                        self.context_led_orig = None;
                    }
                }
                let has_param = self.canvas[head].get_path(&path)
                    .map(|b| (b.has_param() || b.kind == "logic_bool"
                              || b.kind == "hw_pin")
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
                            let btn = ui.add_sized([menu_w, 26.0],
                                egui::Button::new(match (en, has_note) {
                                    (true, true) => "Notepad \u{25cf}",
                                    (true, false) => "Notepad",
                                    (false, true) => "记事本 \u{25cf}",
                                    (false, false) => "记事本",
                                }));
                            interactive.push(btn.rect);
                            if btn.clicked() {
                                menu_action = Some(MenuAction::Note);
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
                                        } else if let Some(options) =
                                            b.dropdown_options(EditField::Left) {
                                            let cur = b.left_text.clone();
                                            if b.is_pin_field(EditField::Left) {
                                                let key = (head, path.clone(), EditField::Left);
                                                if self.context_custom_pin_key.as_ref() != Some(&key) {
                                                    self.context_custom_pin =
                                                        if options.contains(&cur.as_str())
                                                            { String::new() } else { cur.clone() };
                                                    self.context_custom_pin_key = Some(key);
                                                }
                                                let (chosen, rect, custom_ok) = pin_menu_options(
                                                    ui, options, &cur,
                                                    &mut self.context_custom_pin, en);
                                                interactive.push(rect);
                                                if let Some(op) = chosen { b.left_text = op; }
                                                else if let Some(pin) = custom_ok {
                                                    b.left_text = pin;
                                                }
                                            } else {
                                                let (chosen, rect) = menu_options(
                                                    ui, options, &cur);
                                                interactive.push(rect);
                                                if let Some(op) = chosen { b.left_text = op; }
                                            }
                                        } else {
                                            let te = ui.add(egui::TextEdit::singleline(
                                                &mut b.left_text)
                                                .desired_width(menu_w - 12.0));
                                            interactive.push(te.rect);
                                            // 范围槽：横滑块 + 失焦钳制，超范围进不去
                                            if let Some(r) = b.slot_range(EditField::Left) {
                                                if !te.has_focus() {
                                                    b.left_text = clamp_range_text(r, &b.left_text);
                                                }
                                                interactive.push(range_slider(ui,
                                                    &mut b.left_text, r,
                                                    (menu_w - 24.0).max(80.0)));
                                            }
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
                                            // 范围槽：横滑块 + 失焦钳制，超范围进不去
                                            if let Some(r) = b.slot_range(EditField::Right) {
                                                if !te.has_focus() {
                                                    b.right_text = clamp_range_text(r, &b.right_text);
                                                }
                                                interactive.push(range_slider(ui,
                                                    &mut b.right_text, r,
                                                    (menu_w - 24.0).max(80.0)));
                                            }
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
                                        } else if let Some(options) =
                                            b.dropdown_options(EditField::Left) {
                                            let cur = b.left_text.clone();
                                            if b.is_pin_field(EditField::Left) {
                                                let key = (head, path.clone(), EditField::Left);
                                                if self.context_custom_pin_key.as_ref() != Some(&key) {
                                                    self.context_custom_pin =
                                                        if options.contains(&cur.as_str())
                                                            { String::new() } else { cur.clone() };
                                                    self.context_custom_pin_key = Some(key);
                                                }
                                                let (chosen, rect, custom_ok) = pin_menu_options(
                                                    ui, options, &cur,
                                                    &mut self.context_custom_pin, en);
                                                interactive.push(rect);
                                                if let Some(op) = chosen { b.left_text = op; }
                                                else if let Some(pin) = custom_ok {
                                                    b.left_text = pin;
                                                }
                                            } else {
                                                let (chosen, rect) = menu_options(
                                                    ui, options, &cur);
                                                interactive.push(rect);
                                                if let Some(op) = chosen { b.left_text = op; }
                                            }
                                        } else {
                                            let te = ui.add(egui::TextEdit::singleline(
                                                &mut b.left_text)
                                                .desired_width(menu_w - 12.0));
                                            interactive.push(te.rect);
                                            // 范围槽：横滑块 + 失焦钳制，超范围进不去
                                            if let Some(r) = b.slot_range(EditField::Left) {
                                                if !te.has_focus() {
                                                    b.left_text = clamp_range_text(r, &b.left_text);
                                                }
                                                interactive.push(range_slider(ui,
                                                    &mut b.left_text, r,
                                                    (menu_w - 24.0).max(80.0)));
                                            }
                                        }
                                    } else if b.is_two_slot() {
                                        // 左槽标签按块种：引脚/端口/总线/编号
                                        ui.label(match b.kind.as_str() {
                                            "for_each" => "变量名:",
                                            "list_append" => "列表名:",
                                            "hw_serial_init" | "hw_serial_write" =>
                                                if en { "Port:" } else { "端口:" },
                                            "hw_i2c_init" | "hw_i2c_write"
                                            | "hw_spi_init" | "hw_spi_write" =>
                                                if en { "Bus:" } else { "总线:" },
                                            "hw_timer_start" =>
                                                if en { "Timer:" } else { "定时器:" },
                                            "ext_display_config" =>
                                                if en { "Protocol:" } else { "协议:" },
                                            _ => if en { "Pin:" } else { "引脚:" },
                                        });
                                        if let Some(options) =
                                            b.dropdown_options(EditField::Left) {
                                            let cur = b.left_text.clone();
                                            if b.is_pin_field(EditField::Left) {
                                                let key = (head, path.clone(), EditField::Left);
                                                if self.context_custom_pin_key.as_ref() != Some(&key) {
                                                    self.context_custom_pin =
                                                        if options.contains(&cur.as_str())
                                                            { String::new() } else { cur.clone() };
                                                    self.context_custom_pin_key = Some(key);
                                                }
                                                let (chosen, rect, custom_ok) = pin_menu_options(
                                                    ui, options, &cur,
                                                    &mut self.context_custom_pin, en);
                                                interactive.push(rect);
                                                if let Some(op) = chosen { b.left_text = op; }
                                                else if let Some(pin) = custom_ok {
                                                    b.left_text = pin;
                                                }
                                            } else {
                                                let (chosen, rect) = menu_options(
                                                    ui, options, &cur);
                                                interactive.push(rect);
                                                if let Some(op) = chosen { b.left_text = op; }
                                            }
                                        } else {
                                            let te = ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut b.left_text)
                                                .desired_width(menu_w - 12.0));
                                            interactive.push(te.rect);
                                            // 范围槽：横滑块 + 失焦钳制，超范围进不去
                                            if let Some(r) = b.slot_range(EditField::Left) {
                                                if !te.has_focus() {
                                                    b.left_text = clamp_range_text(r, &b.left_text);
                                                }
                                                interactive.push(range_slider(ui,
                                                    &mut b.left_text, r,
                                                    (menu_w - 24.0).max(80.0)));
                                            }
                                        }
                                        ui.label(if en { "Parameter:" } else { "参数:" });
                                        if b.kind == "ext_display_config" {
                                            // 分辨率宽高自填 + 快捷参数
                                            let cur = b.value.clone();
                                            let (chosen, rect) = menu_options(
                                                ui, DISPLAY_RESOLUTIONS, &cur);
                                            interactive.push(rect);
                                            if let Some(op) = chosen {
                                                b.value = op;
                                            }
                                            let norm = b.value.trim()
                                                .replace('x', "×")
                                                .replace('X', "×");
                                            let mut wh = norm.split('×');
                                            let mut w_text =
                                                wh.next().unwrap_or("")
                                                .trim().to_string();
                                            let mut h_text =
                                                wh.next().unwrap_or("")
                                                .trim().to_string();
                                            ui.horizontal(|ui| {
                                                ui.label(if en { "Width:" }
                                                    else { "宽:" });
                                                let te = ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut w_text)
                                                    .desired_width(52.0));
                                                interactive.push(te.rect);
                                                ui.label(if en { "Height:" }
                                                    else { "高:" });
                                                let te = ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut h_text)
                                                    .desired_width(52.0));
                                                interactive.push(te.rect);
                                            });
                                            let joined = format!(
                                                "{}×{}", w_text.trim(),
                                                h_text.trim());
                                            if joined != b.value {
                                                b.value = joined;
                                            }
                                        } else if let Some(name) = &embedded_input {
                                            ui.label(if en { format!("Embedded: {name}") } else { format!("已嵌入：{name}") });
                                            let db = ui.add_sized([menu_w, 26.0],
                                                egui::Button::new(if en { "Detach embedded" } else { "拆卸嵌入" }));
                                            interactive.push(db.rect);
                                            if db.clicked() {
                                                menu_action =
                                                    Some(MenuAction::DetachInput(2));
                                            }
                                        } else if let Some(options) =
                                            b.dropdown_options(EditField::Value) {
                                            let cur = b.value.clone();
                                            if b.is_pin_field(EditField::Value) {
                                                let key = (head, path.clone(), EditField::Value);
                                                if self.context_custom_pin_key.as_ref() != Some(&key) {
                                                    self.context_custom_pin =
                                                        if options.contains(&cur.as_str())
                                                            { String::new() } else { cur.clone() };
                                                    self.context_custom_pin_key = Some(key);
                                                }
                                                let (chosen, rect, custom_ok) = pin_menu_options(
                                                    ui, options, &cur,
                                                    &mut self.context_custom_pin, en);
                                                interactive.push(rect);
                                                if let Some(op) = chosen { b.value = op; }
                                                else if let Some(pin) = custom_ok {
                                                    b.value = pin;
                                                }
                                            } else {
                                                let (chosen, rect) = menu_options(
                                                    ui, options, &cur);
                                                interactive.push(rect);
                                                if let Some(op) = chosen { b.value = op; }
                                            }
                                        } else {
                                            let te = ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut b.value)
                                                .desired_width(menu_w - 12.0));
                                            interactive.push(te.rect);
                                            // 范围槽：横滑块 + 失焦钳制，超范围进不去
                                            if let Some(r) = b.slot_range(EditField::Value) {
                                                if !te.has_focus() {
                                                    b.value = clamp_range_text(r, &b.value);
                                                }
                                                interactive.push(range_slider(ui,
                                                    &mut b.value, r,
                                                    (menu_w - 24.0).max(80.0)));
                                            }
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
                                    } else if let Some(options) =
                                        b.dropdown_options(EditField::Value) {
                                        let cur = b.value.clone();
                                        if b.is_pin_field(EditField::Value) {
                                            let key = (head, path.clone(), EditField::Value);
                                            if self.context_custom_pin_key.as_ref() != Some(&key) {
                                                self.context_custom_pin =
                                                    if options.contains(&cur.as_str())
                                                        { String::new() } else { cur.clone() };
                                                self.context_custom_pin_key = Some(key);
                                            }
                                            let (chosen, rect, custom_ok) = pin_menu_options(
                                                ui, options, &cur,
                                                &mut self.context_custom_pin, en);
                                            interactive.push(rect);
                                            if let Some(op) = chosen { b.value = op; }
                                            else if let Some(pin) = custom_ok {
                                                b.value = pin;
                                            }
                                        } else {
                                            let (chosen, rect) = menu_options(
                                                ui, options, &cur);
                                            interactive.push(rect);
                                            if let Some(op) = chosen { b.value = op; }
                                        }
                                    } else if b.kind == "ext_led_color" {
                                        // LED 色值：与内联共用调色板，
                                        // 改动即时写回
                                        let key = (head, path.clone());
                                        if self.context_color_key.as_ref()
                                            != Some(&key) {
                                            self.context_color_hex =
                                                format_led_color(
                                                    parse_led_color(
                                                        &b.value));
                                            self.context_color_key =
                                                Some(key);
                                        }
                                        let (_, rects) =
                                            color_palette_editor(ui,
                                                &mut b.value,
                                                &mut self.context_color_hex,
                                                (menu_w - 12.0).max(240.0));
                                        interactive.extend(rects);
                                    } else {
                                        // 等待/延时单位切换：毫秒/秒
                                        if matches!(b.kind.as_str(),
                                            "time_wait" | "hw_delay_ms") {
                                            let cur = if b.delay_is_seconds()
                                                { "秒" } else { "毫秒" };
                                            let (chosen, rect) = menu_options(
                                                ui, &["毫秒", "秒"], cur);
                                            interactive.push(rect);
                                            if let Some(op) = chosen {
                                                b.left_text = op;
                                            }
                                        }
                                        let te = ui.add(egui::TextEdit::singleline(
                                            &mut b.value).desired_width(menu_w - 12.0));
                                        interactive.push(te.rect);
                                        // 范围槽：横滑块 + 失焦钳制，超范围进不去
                                        if let Some(r) = b.slot_range(EditField::Value) {
                                            if !te.has_focus() {
                                                b.value = clamp_range_text(r, &b.value);
                                            }
                                            interactive.push(range_slider(ui,
                                                &mut b.value, r,
                                                (menu_w - 24.0).max(80.0)));
                                        }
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
                // 关闭判定：框内点击不关闭，可连续改；左键点
                // 框外确认关闭；右键/Esc 取消关闭，LED 引脚/
                // 色值回退打开时原值（同内联选择取消模式）。
                let mut cancel_close = false;
                if self.context_menu_just_opened {
                    self.context_menu_just_opened = false;
                } else {
                    if ctx.input(|i| i.pointer.secondary_clicked()) {
                        close = true;
                        cancel_close = true;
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
                        cancel_close = true;
                    }
                }
                if close {
                    if cancel_close {
                        if let Some((key, left, value)) =
                            self.context_led_orig.take() {
                            if key == (head, path.clone()) {
                                if let Some(b) = self.canvas[head]
                                    .get_mut_path(&path) {
                                    b.left_text = left;
                                    b.value = value.clone();
                                }
                                self.context_color_hex =
                                    format_led_color(
                                        parse_led_color(&value));
                                self.context_color_key = None;
                            }
                        }
                    } else {
                        self.context_led_orig = None;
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
                    Some(MenuAction::Note) => {
                        self.note_editor = Some((head, path.clone()));
                        self.note_editor_just_opened = true;
                        self.note_editor_pre = Some((
                            (self.canvas.clone(), self.variables.clone(),
                             self.modules.clone()),
                            serde_json::to_string(&self.canvas)
                                .unwrap_or_default()));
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

        // AI 助手悬浮层：与模块面板共用启动开关，开启后显示
        // 右下角入口和聊天面板，功能与配置页一致。
        if ai_floating_assistant_visible(self.ai_settings.assistant_on) {
            let screen = ctx.screen_rect();
            let panel_size = ai_panel_size(screen.size());
            let (panel_w, panel_h) = (panel_size.x, panel_size.y);
            let content_w = panel_w - 28.0;
            // 聊天区高留 7px 余量：标题+聊天+用量+输入总高恒
            // 小于内容区高，内容再多也撑不高面板（只在区内滚动）
            let chat_h = (panel_h - 156.0).max(150.0);
            // 入口与面板拆成两个独立 Area：入口固定 52px 锚定右下角
            // 永不位移；面板固定宽高锚定入口上方，展开/收起只做
            // 平滑上滑，不因内容多少改变外框。
            let anim = ctx.animate_bool(
                egui::Id::new("ai_assistant_anim"), self.show_ai_assistant);
            let panel_rect = if self.show_ai_assistant || anim > 0.01 {
                Some(egui::Area::new(egui::Id::new("ai_assistant_panel"))
                .order(egui::Order::Foreground)
                    .movable(false)
                    .anchor(egui::Align2::RIGHT_BOTTOM,
                        egui::vec2(-18.0, -82.0 + (1.0 - anim) * 14.0))
                    .show(ctx, |ui| {
                        // 几何钉死（min=max）：Area 自动尺寸时消息
                        // 内容会反撑外框，锚定右下角就向左上占满
                        // 屏；钉死后内容只能在框内滚动/裁剪
                        ui.set_min_size(panel_size);
                        ui.set_max_width(panel_w);
                        ui.set_max_height(panel_h);
                        egui::Frame::none()
                            .fill(ui.visuals().window_fill)
                            .rounding(18.0)
                            .stroke(egui::Stroke::new(1.0_f32,
                                ui.visuals().widgets.inactive
                                    .bg_stroke.color))
                            .inner_margin(egui::Margin::same(14.0))
                            .show(ui, |ui| {
                                ui.set_min_size(egui::vec2(
                                    content_w, panel_h - 28.0));
                                ui.set_max_width(content_w);
                                ui.set_max_height(panel_h - 28.0);
                                ui.spacing_mut().item_spacing.y = 0.0;
                                // 标题行：标志 + 名称/当前对话 + 状态点
                                // + 对话列表/新建/关闭图标（无文字）
                                let mut header_action = "";
                                let title_w = (content_w - 160.0)
                                    .clamp(72.0, 176.0);
                                ui.horizontal(|ui| {
                                    let (mark, _) =
                                        ui.allocate_exact_size(
                                            egui::vec2(32.0, 32.0),
                                            egui::Sense::hover());
                                    draw_ai_mark(ui.painter(), mark);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(title_w, 32.0),
                                        egui::Layout::top_down(
                                            egui::Align::LEFT), |ui| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        ui.label(egui::RichText::new(
                                            if en { "AI assistant" }
                                            else { "AI 助手" })
                                            .strong().size(14.0));
                                        ui.label(egui::RichText::new(
                                            ai_truncate_to_width(
                                                &self.ai_current_conversation()
                                                    .display_title(en),
                                                title_w))
                                            .size(10.5)
                                            .color(ui.visuals()
                                                .weak_text_color()));
                                    });
                                    let ready = self.ai_settings
                                        .validate().is_ok();
                                    let (dot, _) =
                                        ui.allocate_exact_size(
                                            egui::vec2(10.0, 10.0),
                                            egui::Sense::hover());
                                    ui.painter().circle_filled(
                                        dot.center(), 3.6,
                                        if ready {
                                            egui::Color32::from_rgb(
                                                48, 209, 88)
                                        } else { ai_accent() });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(
                                            egui::Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        if ai_close_button(ui, en) {
                                            header_action = "close";
                                        }
                                        if ai_new_conversation_button(ui, en) {
                                            header_action = "new";
                                        }
                                        if ai_conversation_list_button(
                                                ui,
                                                self.show_ai_conversation_list,
                                                en) {
                                            header_action = "list";
                                        }
                                    });
                                });
                                match header_action {
                                    "close" => {
                                        self.show_ai_assistant = false;
                                        self.show_ai_conversation_list = false;
                                        self.save_all_settings();
                                    }
                                    "new" => self.ai_new_conversation(),
                                    "list" => {
                                        self.show_ai_conversation_list =
                                            !self.show_ai_conversation_list;
                                    }
                                    _ => {}
                                }
                                ui.add_space(10.0);
                                let active_id =
                                    self.ai_active_conversation;
                                let active_messages = self
                                    .ai_current_conversation()
                                    .messages.clone();
                                let active_usage = self
                                    .ai_current_conversation()
                                    .last_usage.clone();
                                let active_thinking =
                                    self.ai_pending_conversation
                                        == Some(active_id)
                                    || self.ai_blocks_conversation
                                        == Some(active_id);
                                if self.show_ai_conversation_list {
                                    // 对话列表：点行切换，行尾垃圾桶删除；
                                    // 当前对话琥珀点 + 浅底标明
                                    let list_h =
                                        (panel_h - 122.0).max(180.0);
                                    let list_content_w =
                                        ai_chat_content_width(content_w);
                                    let conversations =
                                        self.ai_conversations.clone();
                                    let mut select_id = None;
                                    let mut delete_id = None;
                                    egui::ScrollArea::vertical()
                                        .id_salt("ai_conversations")
                                        .auto_shrink([false, false])
                                        .scroll_bar_visibility(
                                            egui::containers::scroll_area::
                                                ScrollBarVisibility::
                                                    AlwaysVisible)
                                        .min_scrolled_width(content_w)
                                        .max_width(content_w)
                                        .max_height(list_h)
                                        .min_scrolled_height(list_h)
                                        .show(ui, |ui| {
                                            ui.set_width(list_content_w);
                                            ui.set_max_width(list_content_w);
                                            for conversation in conversations {
                                                let is_active =
                                                    conversation.id == active_id;
                                                let pending =
                                                    self.ai_pending_conversation
                                                        == Some(conversation.id)
                                                    || self.ai_blocks_conversation
                                                        == Some(conversation.id);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut()
                                                        .item_spacing.x = 4.0;
                                                    let row_w =
                                                        (list_content_w - 38.0)
                                                            .max(120.0);
                                                    let (row, resp) = ui
                                                        .allocate_exact_size(
                                                            egui::vec2(
                                                                row_w, 54.0),
                                                            egui::Sense::click());
                                                    let painter = ui.painter();
                                                    if is_active
                                                        || resp.hovered() {
                                                        painter.rect_filled(
                                                            row, 12.0,
                                                            if is_active {
                                                                egui::Color32::
                                                                    from_rgba_unmultiplied(
                                                                        255, 179, 64, 34)
                                                            } else {
                                                                ui.visuals()
                                                                    .faint_bg_color
                                                            });
                                                    }
                                                    if is_active {
                                                        painter.circle_filled(
                                                            row.left_center()
                                                                + egui::vec2(
                                                                    12.0, 0.0),
                                                            3.6, ai_accent());
                                                    }
                                                    let text_x = row.left()
                                                        + if is_active {
                                                            24.0
                                                        } else { 12.0 };
                                                    let text_w =
                                                        (row.right() - text_x
                                                            - 10.0).max(40.0);
                                                    painter.text(
                                                        egui::pos2(
                                                            text_x,
                                                            row.top() + 8.0),
                                                        egui::Align2::LEFT_TOP,
                                                        ai_truncate_to_width(
                                                            &conversation
                                                                .display_title(en),
                                                            text_w),
                                                        egui::FontId::proportional(14.0),
                                                        ui.visuals().text_color());
                                                    let subtitle = if pending {
                                                        if en {
                                                            "Thinking…".into()
                                                        } else {
                                                            "思考中…".into()
                                                        }
                                                    } else if let Some((_, last)) =
                                                            conversation
                                                                .messages.last() {
                                                        ai_truncate_to_width(
                                                            last, text_w)
                                                    } else if en {
                                                        "No messages".into()
                                                    } else {
                                                        "暂无消息".into()
                                                    };
                                                    painter.text(
                                                        egui::pos2(
                                                            text_x,
                                                            row.top() + 30.0),
                                                        egui::Align2::LEFT_TOP,
                                                        subtitle,
                                                        egui::FontId::proportional(11.0),
                                                        ui.visuals()
                                                            .weak_text_color());
                                                    if resp.on_hover_cursor(
                                                            egui::CursorIcon::
                                                                PointingHand)
                                                            .clicked() {
                                                        select_id =
                                                            Some(conversation.id);
                                                    }
                                                    if ai_delete_conversation_button(
                                                            ui, en) {
                                                        delete_id =
                                                            Some(conversation.id);
                                                    }
                                                });
                                                ui.add_space(6.0);
                                            }
                                        });
                                    ui.add_space(8.0);
                                    let new_button = egui::Button::new(
                                        egui::RichText::new(
                                            if en { "+ New chat" }
                                            else { "+ 新建对话" })
                                            .strong()
                                            .color(egui::Color32::WHITE))
                                        .fill(ai_navy())
                                        .rounding(12.0);
                                    if ui.add_sized(
                                            [content_w, 44.0],
                                            new_button).clicked() {
                                        self.ai_new_conversation();
                                    }
                                    if let Some(id) = delete_id {
                                        self.ai_delete_conversation(id);
                                    } else if let Some(id) = select_id {
                                        self.ai_select_conversation(id);
                                    }
                                } else {
                                    let chat_content_w =
                                        ai_chat_content_width(content_w);
                                    egui::ScrollArea::vertical()
                                        .id_salt(("ai_chat", active_id))
                                        // 视口宽高钉死、滑块常显贴右：
                                        // 不钉宽时气泡长行会把视口和
                                        // 面板一起撑宽占满屏；滑块占位
                                        // 恒定，消息多少都不挤动气泡
                                        .auto_shrink([false, false])
                                        .scroll_bar_visibility(
                                            egui::containers::scroll_area::
                                                ScrollBarVisibility::
                                                    AlwaysVisible)
                                        .min_scrolled_width(content_w)
                                        .max_width(content_w)
                                        .max_height(chat_h)
                                        .min_scrolled_height(chat_h)
                                        .stick_to_bottom(true)
                                        .show(ui, |ui| {
                                            ui.set_width(chat_content_w);
                                            ui.set_max_width(chat_content_w);
                                            if active_messages.is_empty()
                                                && !active_thinking {
                                                let (empty, _) =
                                                    ui.allocate_exact_size(
                                                        egui::vec2(
                                                            chat_content_w,
                                                            chat_h),
                                                        egui::Sense::hover());
                                                draw_ai_spark(ui.painter(),
                                                    empty.center()
                                                        + egui::vec2(-8.0, 4.0),
                                                    26.0,
                                                    egui::Color32::
                                                        from_rgba_unmultiplied(
                                                            255, 179, 64, 92));
                                                draw_ai_spark(ui.painter(),
                                                    empty.center()
                                                        + egui::vec2(24.0, -22.0),
                                                    10.0,
                                                    egui::Color32::
                                                        from_rgba_unmultiplied(
                                                            120, 170, 255, 110));
                                            }
                                            for (is_user, text)
                                                in active_messages.clone() {
                                                let layout = if is_user {
                                                    egui::Layout::right_to_left(
                                                        egui::Align::TOP)
                                                } else {
                                                    egui::Layout::left_to_right(
                                                        egui::Align::TOP)
                                                };
                                                // 短消息气泡按最长行收窄，
                                                // 长消息外宽封顶 78% 后换行
                                                // （文字宽扣左右内边距）
                                                let longest = text.lines()
                                                    .map(|line| line.chars()
                                                        .map(ai_char_width)
                                                        .sum::<f32>())
                                                    .fold(0.0_f32, f32::max);
                                                let bubble_w =
                                                    ai_bubble_text_width(
                                                        longest,
                                                        chat_content_w);
                                                // 预换行：长代码/链接等不可断
                                                // 长行也断在气泡宽内，不撑面板
                                                let wrapped =
                                                    ai_wrap_bubble_text(
                                                        &text, bubble_w);
                                                ui.with_layout(layout, |ui| {
                                                    let fill = if is_user {
                                                        ai_navy()
                                                    } else {
                                                        ui.visuals()
                                                            .faint_bg_color
                                                    };
                                                    egui::Frame::none()
                                                        .fill(fill)
                                                        .rounding(14.0)
                                                        .inner_margin(
                                                            egui::Margin {
                                                                left: AI_BUBBLE_PADDING_X / 2.0,
                                                                right: AI_BUBBLE_PADDING_X / 2.0,
                                                                top: 9.0,
                                                                bottom: 9.0,
                                                            })
                                                        .show(ui, |ui| {
                                                            ui.set_width(bubble_w);
                                                            ui.set_max_width(
                                                                bubble_w);
                                                            // 字号钉 14px，
                                                            // 与字宽估算同一把尺
                                                            ui.label(
                                                                egui::RichText::new(
                                                                    &wrapped)
                                                                .size(14.0)
                                                                .color(
                                                                    if is_user {
                                                                        egui::Color32::WHITE
                                                                    } else {
                                                                        ui.visuals()
                                                                            .text_color()
                                                                    }));
                                                        });
                                                });
                                                ui.add_space(8.0);
                                            }
                                            if active_thinking {
                                                ui.with_layout(
                                                    egui::Layout::left_to_right(
                                                        egui::Align::TOP), |ui| {
                                                    egui::Frame::none()
                                                        .fill(ui.visuals()
                                                            .faint_bg_color)
                                                        .rounding(14.0)
                                                        .inner_margin(
                                                            egui::Margin {
                                                                left: 12.0,
                                                                right: 12.0,
                                                                top: 10.0,
                                                                bottom: 10.0,
                                                            })
                                                        .show(ui, |ui| {
                                                            let (dots, _) = ui
                                                                .allocate_exact_size(
                                                                    egui::vec2(
                                                                        34.0,
                                                                        10.0),
                                                                    egui::Sense::hover());
                                                            let time = ui.ctx()
                                                                .input(|i| i.time);
                                                            for i in 0..3 {
                                                                let phase =
                                                                    ((time * 2.4)
                                                                        + i as f64
                                                                            * 0.33)
                                                                        .fract();
                                                                let alpha =
                                                                    (70.0 + phase
                                                                        * 150.0)
                                                                        as u8;
                                                                ui.painter()
                                                                    .circle_filled(
                                                                        dots.left_center()
                                                                            + egui::vec2(
                                                                                5.0 + i as f32 * 12.0,
                                                                                0.0),
                                                                        3.2,
                                                                        egui::Color32::
                                                                            from_rgba_unmultiplied(
                                                                                255, 179, 64,
                                                                                alpha));
                                                            }
                                                        });
                                                });
                                            }
                                        });
                                    if active_usage.is_empty() {
                                        ui.add_space(15.0);
                                    } else {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(
                                                egui::Align::Center), |ui| {
                                            ui.label(egui::RichText::new(
                                                ai_truncate_to_width(
                                                    &active_usage,
                                                    content_w))
                                                .size(11.0)
                                                .color(ui.visuals()
                                                    .weak_text_color()));
                                        });
                                    }
                                    ui.add_space(8.0);
                                    // 输入区：当前对话草稿独立保存，
                                    // 切换对话不串输入；328px 固定宽
                                    let mut send_clicked = false;
                                    let mut ctrl_enter = false;
                                    let mut draft_changed = false;
                                    let input_id = format!(
                                        "ai_chat_input_{active_id}");
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let active_index = self
                                            .ai_conversations.iter()
                                            .position(|c| c.id == active_id)
                                            .unwrap_or(0);
                                        let resp = fixed_multiline_input(ui,
                                            &input_id,
                                            &mut self.ai_conversations
                                                [active_index].input,
                                            if en { "Ask anything" }
                                            else { "问点什么" },
                                            egui::vec2(
                                                ai_chat_input_width(content_w),
                                                AI_PROMPT_INPUT_HEIGHT),
                                            2, false, true);
                                        draft_changed = resp.changed();
                                        ctrl_enter = resp.has_focus()
                                            && ui.input(|i| i.modifiers.ctrl
                                                && i.key_pressed(
                                                    egui::Key::Enter));
                                        ui.vertical(|ui| {
                                            ui.add_space(8.0);
                                            let can_send =
                                                self.ai_rx.is_none()
                                                && self.ai_blocks_rx.is_none()
                                                && !self.ai_conversations
                                                    [active_index].input
                                                    .trim().is_empty();
                                            send_clicked = ai_send_button(
                                                ui, can_send, en);
                                        });
                                    });
                                    if draft_changed {
                                        self.save_all_settings();
                                    }
                                    let can_send = self.ai_rx.is_none()
                                        && self.ai_blocks_rx.is_none()
                                        && !self.ai_current_conversation()
                                            .input.trim().is_empty();
                                    if can_send
                                        && (send_clicked || ctrl_enter) {
                                        let prompt = std::mem::take(
                                            &mut self
                                                .ai_current_conversation_mut()
                                                .input);
                                        self.send_ai_message(prompt);
                                    }
                                }
                            });
                    }).response.rect)
            } else { None };
            let btn = egui::Area::new(egui::Id::new("ai_assistant_btn"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-18.0, -18.0))
                .show(ctx, |ui| {
                    if ai_assistant_launcher(ui, self.show_ai_assistant,
                                             self.ai_rx.is_some()
                                                 || self.ai_blocks_rx.is_some(),
                                             en) {
                        self.show_ai_assistant = !self.show_ai_assistant;
                        if self.show_ai_assistant {
                            self.ai_just_opened = true;
                        }
                        if !self.show_ai_assistant {
                            self.show_ai_conversation_list = false;
                            self.save_all_settings();
                        }
                    }
                });
            let ai_rect = panel_rect
                .map(|r| r.union(btn.response.rect))
                .unwrap_or(btn.response.rect);
            self.ai_assistant_rect = Some(ai_rect);
            // 窗外左右键取消（同属性框）：主判定在画布前
            // 预检（吞右键），这里兜底首帧矩形刚测到的情况；
            // 启动器在 ai_rect 内，toggle 点击不算窗外
            if self.ai_just_opened {
                self.ai_just_opened = false;
            } else if self.show_ai_assistant
                && self.window_cancelled_outside(ctx, Some(ai_rect)) {
                self.show_ai_assistant = false;
                self.show_ai_conversation_list = false;
                self.save_all_settings();
            }
        } else {
            self.show_ai_assistant = false;
            self.show_ai_conversation_list = false;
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
                    // 松手判定在下方用停留加成，判定后清零（见 snap_t 后）
                    let over_flyout = self.flyout_rect
                        .map(|r| r.contains(p)).unwrap_or(false);
                    if rect.contains(p) && !trash.contains(p)
                        && !over_flyout {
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
                        let snap_t = find_snap_dwell(&targets,
                            &self.canvas[idx], drag_pos, self.zoom,
                            &self.snap_dwell,
                            ctx.input(|inp| inp.time));
                        self.snap_dwell.clear();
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
                    } else {
                        self.snap_dwell.clear();
                    }
                } else {
                    self.flyout_drag = None;
                    self.snap_dwell.clear();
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
                    let over_flyout = self.flyout_rect
                        .map(|r| r.contains(p)).unwrap_or(false);
                    if rect.contains(p) && !over_flyout {
                        let ghost_origin = p - grab * self.zoom;
                        let pos = (ghost_origin - rect.min - self.pan)
                            / self.zoom;
                        let mut targets = Vec::new();
                        for (j, head) in self.canvas.iter().enumerate() {
                            collect_targets(head, egui::pos2(head.x, head.y),
                                            j, &mut Vec::new(), &mut targets);
                        }
                        let now = ctx.input(|i| i.time);
                        if let Some(mut hint) = snap_candidate_dwell(
                                &targets, &block, pos.to_pos2(), self.zoom,
                                1.6, &self.snap_dwell, now) {
                            let dwell = self.snap_dwell
                                .observe(Some(&hint), now);
                            hint.strength = hint.strength.max(dwell);
                            self.snap_hint_spring.target = 1.0;
                            draw_snap_hint(&painter, &hint, &block,
                                pos.to_pos2(), rect.min + self.pan, self.zoom,
                                self.snap_hint_spring.value, now);
                            hint_shown = true;
                        }
                    }
                }
                if !hint_shown {
                    self.snap_hint_spring.target = 0.0;
                    self.snap_dwell.clear();
                }
                draw_block(ctx, &mut self.tex_cache, &painter, &block,
                    p - grab * self.zoom, self.zoom);
                ctx.request_repaint();
            }
        }
        // 试运行交互输入弹窗：置顶居中，确定/回车继续，取消停止
        if let Some(prompt) = self.trial_prompt.clone() {
            let mut reply: Option<Option<String>> = None;
            egui::Window::new(if en { "Input" } else { "输入" })
                .collapsible(false)
                .order(egui::Order::Foreground)
                .resizable(false)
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

impl Spring {
    pub(crate) fn new(value: f32) -> Self { Self { value, velocity: 0.0, target: value } }
    pub(crate) fn step(&mut self, dt: f32) {
        // stiffness 280 / damping 18 / mass 0.3，子步积分保稳定
        let sub = 4;
        let h = dt.min(0.05) / sub as f32;
        for _ in 0..sub {
            let accel = ((self.target - self.value) * 280.0 - 18.0 * self.velocity) / 0.3;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
    }
    pub(crate) fn active(&self) -> bool {
        (self.value - self.target).abs() > 0.001 || self.velocity.abs() > 0.01
    }
}

impl OutputLine {
    pub(crate) fn new(text: String) -> Self {
        let error = output_text_is_error(&text);
        Self { text, error }
    }
    /// 已知是报错的行（终端 stderr）直接标红，不看文本长相
    pub(crate) fn error(text: String) -> Self {
        Self { text, error: true }
    }
}

impl App {
    /// 界面文案按当前语言选（主要文案中/英）
    pub(crate) fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.lang_en { en } else { zh }
    }
    /// 小地球切换中/英：同步绘制层全局标志、重建分类标签、持久化
    pub(crate) fn toggle_language(&mut self) {
        self.lang_en = !self.lang_en;
        set_ui_en(self.lang_en);
        self.rebuild_cats();
        self.save_all_settings();
        self.output.push(OutputLine::new(if self.lang_en {
            "Language: English".to_string()
        } else { "界面语言：中文".to_string() }));
    }
    /// AI 生成代码报错：全文进输出栏，配置页按钮旁只显示
    /// status_msg_preview 的短预览。连续同一报错不重复刷输出。
    pub(crate) fn set_ai_blocks_error(&mut self, msg: String) {
        if self.output.last().map(|line| line.text.as_str())
                != Some(msg.as_str()) {
            self.output.push(msg.clone().into());
        }
        self.ai_blocks_msg = msg;
    }

    /// AI 生成代码：模块面板「AI 助手配置」与悬浮助手共用同一流程，
    /// 描述需求 -> AI 生成 Python -> 写入代码反向输入框并弹出窗口。
    /// 默认关闭：未开启/未配置/空描述如实报错，不发请求。
    /// 返回是否已启动请求或已用缓存完成生成。
    pub(crate) fn start_ai_blocks_generation(&mut self, prompt: String,
                                              from_floating: bool) -> bool {
        if self.ai_blocks_rx.is_some() { return false; }
        self.ai_blocks_conversation = if from_floating {
            Some(self.ai_active_conversation)
        } else { None };
        if !self.ai_settings.assistant_on {
            self.set_ai_blocks_error(
                "错误：AI 助手未启动，请先在「AI 助手配置」页签启动。".into());
            return false;
        }
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            self.set_ai_blocks_error(
                "错误：先描述想要的程序，如「重复 5 次输出计数」".into());
            return false;
        }
        let (provider, model) = match self.ai_settings.active() {
            Ok(active) => active,
            Err(e) => {
                self.set_ai_blocks_error(format!(
                    "错误：AI 模型未配置（{e}）。请先在模块面板「AI 助手配置」页签选服务商、拉取/手填模型、勾选启用并选默认模型。"));
                return false;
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
            self.ai_blocks_last_usage =
                "本次用量：缓存命中，0 token（未发请求）".into();
            self.apply_ai_blocks_answer(&cached,
                "（缓存复用，未发请求）");
            return true;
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
        true
    }
    pub(crate) fn snapshot(&mut self) {
        self.undo_stack.push((self.canvas.clone(),
                              self.variables.clone(), self.modules.clone()));
        if self.undo_stack.len() > 100 { self.undo_stack.remove(0); }
        self.redo_stack.clear(); // 新操作后重做栈失效
    }
    pub(crate) fn undo(&mut self) {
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
    pub(crate) fn redo(&mut self) {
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
    pub(crate) fn spawn_pos(&self) -> (f32, f32) {
        let cascade = (self.canvas.len() % 8) as f32 * 28.0;
        match self.canvas_rect {
            Some(_rect) => {
                // 积木栏占位推挤画布，canvas_rect 已是栏右侧的画布区，
                // 生成点从画布左上级联即可，不再额外让出栏宽
                let pos = (egui::vec2(70.0 + cascade, 70.0 + cascade)
                           - self.pan) / self.zoom;
                (pos.x, pos.y)
            }
            None => (60.0 + cascade, 60.0 + cascade),
        }
    }
    /// 整理积木：散落的链自动排成列，列满换下一列
    pub(crate) fn clean_up(&mut self) {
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
        self.output.push("已整理积木".to_string().into());
    }
    /// 重建分类列表：基础大类 + 已启用扩展以新分类注入一体化列表
    pub(crate) fn rebuild_cats(&mut self) {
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
    /// 当前对话（normalize 保证至少一条且当前项存在）。
    pub(crate) fn ai_current_conversation(&self) -> &AiConversation {
        self.ai_conversations.iter()
            .find(|c| c.id == self.ai_active_conversation)
            .unwrap_or(&self.ai_conversations[0])
    }
    pub(crate) fn ai_current_conversation_mut(&mut self)
        -> &mut AiConversation {
        let active = self.ai_active_conversation;
        let index = self.ai_conversations.iter()
            .position(|c| c.id == active).unwrap_or(0);
        &mut self.ai_conversations[index]
    }
    pub(crate) fn ai_push_message(&mut self, id: u64,
                                  is_user: bool, text: String) -> bool {
        ai_conversation_push(&mut self.ai_conversations, id, is_user, text)
    }
    pub(crate) fn ai_set_conversation_usage(&mut self, id: u64,
                                            usage: String) {
        if let Some(conversation) = self.ai_conversations.iter_mut()
                .find(|c| c.id == id) {
            conversation.last_usage = usage;
        }
    }
    /// 新建并切换到新对话（当前空白时复用，不堆空对话）。
    pub(crate) fn ai_new_conversation(&mut self) {
        let (active, next) = ai_conversation_create(
            &mut self.ai_conversations,
            self.ai_active_conversation,
            self.ai_next_conversation_id);
        self.ai_active_conversation = active;
        self.ai_next_conversation_id = next;
        self.show_ai_conversation_list = false;
        self.save_all_settings();
    }
    pub(crate) fn ai_select_conversation(&mut self, id: u64) {
        if self.ai_conversations.iter().any(|c| c.id == id) {
            self.ai_active_conversation = id;
            self.show_ai_conversation_list = false;
            self.save_all_settings();
        }
    }
    /// 删除对话；在途请求不取消，结果回来时因对话不存在而丢弃，
    /// 不会把已删对话复活。删当前项自动切到剩余第一条。
    pub(crate) fn ai_delete_conversation(&mut self, id: u64) {
        let (active, next) = ai_conversation_delete(
            &mut self.ai_conversations,
            self.ai_active_conversation, id,
            self.ai_next_conversation_id);
        self.ai_active_conversation = active;
        self.ai_next_conversation_id = next;
        self.save_all_settings();
    }
    /// 开发板选择器：左侧分类（MicroPython 置顶 + 全部 +
    /// Arduino/ESP32/ESP8266/STM32/Raspberry Pi/其他带
    /// 数量），右侧精选板子列表虚拟滚动（只画可见行，
    /// 学输出区 show_rows），顶部搜索跨分类过滤。
    /// 全部支持 arduino 框架、都可点选；选完关窗并持久化。
    /// 本帧是否发生窗外取消点击（左/右键按下松开都在窗外）：
    /// 右键取消时置 swallow 标志，画布同帧不再开属性框/
    /// 工作区菜单（窗口都在画布之前处理，AI 面板另有画布
    /// 前的预检）。打开当帧守卫由调用方 just_opened 处理。
    pub(crate) fn window_cancelled_outside(
        &mut self, ctx: &egui::Context,
        rect: Option<egui::Rect>) -> bool {
        let primary = ctx.input(|i| i.pointer.primary_clicked());
        let secondary = ctx.input(|i| i.pointer.secondary_clicked());
        if !primary && !secondary { return false; }
        let press = if secondary && !primary {
            self.secondary_press_pos
        } else {
            ctx.input(|i| i.pointer.press_origin())
        };
        let cancelled = window_cancel_outside(
            press, ctx.pointer_latest_pos(), rect, primary, secondary);
        if cancelled && secondary {
            self.swallow_canvas_right_click = true;
        }
        cancelled
    }
    /// 模块面板缩小成头部条：存恢复位置/尺寸，条落在面板
    /// 左上角并钳制屏内（宽=恢复宽，高=头部内容 82+chrome）；
    /// SOUL 展开区随之收起，恢复时不自动展开。
    /// show_extension_manager 保持 true。
    /// 模块面板真关（胶囊条 ×/缩小后点入口/Esc）：一套
    /// 状态清理，不再有原版开关与缩小状态两层叠加。
    pub(crate) fn ext_panel_close(&mut self) {
        self.show_extension_manager = false;
        self.ext_panel_minimized = false;
        self.ext_panel_drag = None;
        self.ext_panel_resize = None;
        self.ext_panel_min_drag = None;
        self.ext_panel_rect = None;
        self.ext_panel_blank.clear();
        self.show_soul_panel = false;
    }
    pub(crate) fn ext_panel_minimize(&mut self, screen: egui::Rect) {
        if self.ext_panel_minimized { return; }
        self.ext_panel_restore_pos = self.ext_panel_pos;
        self.ext_panel_restore_size = self.ext_panel_size;
        let bar = egui::vec2(184.0, 44.0);
        let pos = self.ext_panel_pos.unwrap_or(screen.min);
        self.ext_panel_min_pos = Some(clamp_ext_panel_pos(
            pos, bar, screen));
        self.ext_panel_minimized = true;
        self.ext_panel_drag = None;
        self.ext_panel_resize = None;
        self.ext_panel_blank.clear();
        self.show_soul_panel = false;
    }
    /// 模块面板从胶囊条恢复全尺寸（原位置原尺寸原页签）：
    /// just_opened 守卫防恢复点击同帧被点外判定再缩小。
    pub(crate) fn ext_panel_restore(&mut self) {
        self.ext_panel_minimized = false;
        if let Some(pos) = self.ext_panel_restore_pos {
            self.ext_panel_pos = Some(pos);
        }
        self.ext_panel_size = self.ext_panel_restore_size;
        self.ext_panel_just_opened = true;
    }
    /// 左键点窗外（按下/松开都在窗外）：收起判定，
    /// 右键窗外不算
    pub(crate) fn left_clicked_outside(
        &self, ctx: &egui::Context,
        rect: Option<egui::Rect>) -> bool {
        if !ctx.input(|i| i.pointer.primary_clicked()) {
            return false;
        }
        window_cancel_outside(
            ctx.input(|i| i.pointer.press_origin()),
            ctx.pointer_latest_pos(), rect, true, false)
    }
    /// 右键点窗内（按下/松开都在窗口矩形内）：收起判定，
    /// 同帧吞右键防画布再开菜单。窗内控件无右键功能，
    /// 不再只认少数空白区
    pub(crate) fn right_blank_clicked(
        &mut self, ctx: &egui::Context,
        _rect: Option<egui::Rect>) -> bool {
        // 右键任意处（窗内空白或画布）都收起当前面板，
        // 同帧吞右键防画布再开工作区菜单/属性框
        if !ctx.input(|i| i.pointer.secondary_clicked()) {
            return false;
        }
        self.swallow_canvas_right_click = true;
        true
    }
    pub(crate) fn serial_monitor_close(&mut self) {
        self.show_serial_monitor = false;
        self.serial_monitor_minimized = false;
        self.serial_monitor_drag = None;
        self.serial_monitor_resize = None;
        self.serial_monitor_min_drag = None;
        self.serial_monitor_rect = None;
        self.serial_monitor_blank.clear();
    }
    pub(crate) fn serial_monitor_minimize(
        &mut self, screen: egui::Rect) {
        if self.serial_monitor_minimized { return; }
        let bar = egui::vec2(184.0, 44.0);
        let pos = self.serial_monitor_pos.unwrap_or(screen.min);
        self.serial_monitor_min_pos = Some(clamp_ext_panel_pos(
            pos, bar, screen));
        self.serial_monitor_minimized = true;
        self.serial_monitor_drag = None;
        self.serial_monitor_resize = None;
        self.serial_monitor_blank.clear();
    }
    pub(crate) fn board_picker_close(&mut self) {
        self.show_board_picker = false;
        self.board_picker_minimized = false;
        self.board_picker_drag = None;
        self.board_picker_resize = None;
        self.board_picker_min_drag = None;
        self.board_picker_rect = None;
        self.board_picker_blank.clear();
    }
    pub(crate) fn board_picker_minimize(
        &mut self, screen: egui::Rect) {
        if self.board_picker_minimized { return; }
        let bar = egui::vec2(184.0, 44.0);
        let pos = self.board_picker_pos.unwrap_or(screen.min);
        self.board_picker_min_pos = Some(clamp_ext_panel_pos(
            pos, bar, screen));
        self.board_picker_minimized = true;
        self.board_picker_drag = None;
        self.board_picker_resize = None;
        self.board_picker_blank.clear();
    }
    pub(crate) fn board_picker_window(&mut self,
                                      ctx: &egui::Context,
                                      en: bool) {
        if !self.show_board_picker {
            // 未显示时不留旧矩形屏蔽画布（位置/尺寸保留，重开恢复）
            self.board_picker_drag = None;
            self.board_picker_resize = None;
            self.board_picker_rect = None;
            self.board_picker_blank.clear();
            return;
        }
        if self.board_picker_minimized {
            // 收起胶囊「▶ 开发板 ×」：点条展开，拖动移条，
            // × 直接关（同模块面板）
            let screen = ctx.screen_rect();
            let bar_size = egui::vec2(184.0, 44.0);
            let bar_pos = ext_panel_snap_pos(clamp_ext_panel_pos(
                self.board_picker_min_pos.unwrap_or(screen.min),
                bar_size, screen));
            self.board_picker_min_pos = Some(bar_pos);
            let mut restore = false;
            let mut close = false;
            let mut close_rect = egui::Rect::NOTHING;
            let bar = egui::Area::new(
                egui::Id::new("board_picker_min_bar"))
                .order(egui::Order::Foreground)
                .fixed_pos(bar_pos)
                .show(ctx, |ui| {
                    egui::Frame::window(ui.style())
                        .rounding(14.0)
                        .show(ui, |ui| {
                            ui.set_min_size(bar_size
                                - egui::vec2(24.0, 16.0));
                            ui.set_max_size(bar_size
                                - egui::vec2(24.0, 16.0));
                            ui.horizontal_centered(|ui| {
                                ui.label("▶");
                                ui.label(if en { "Boards" }
                                         else { "开发板" });
                                ui.with_layout(
                                    egui::Layout::right_to_left(
                                        egui::Align::Center),
                                    |ui| {
                                        let btn = ui.add(egui::Button::new("×").frame(false));
                                        close_rect = btn.rect;
                                        if btn.clicked() {
                                            close = true;
                                        }
                                    });
                            });
                        });
                });
            let bar_rect = bar.response.rect;
            self.board_picker_rect = Some(bar_rect);
            self.board_picker_blank = vec![bar_rect];
            if ctx.input(|i| i.pointer.primary_pressed()) {
                if let Some(pointer) = ctx.pointer_latest_pos() {
                    if bar_rect.contains(pointer)
                        && !close_rect.contains(pointer) {
                        self.board_picker_min_drag =
                            Some((pointer, bar_pos));
                    }
                }
            }
            if let Some((press, start_pos)) =
                self.board_picker_min_drag {
                if ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(pointer) = ctx.pointer_latest_pos() {
                        self.board_picker_min_pos = Some(
                            clamp_ext_panel_pos(
                                start_pos + (pointer - press),
                                bar_size, screen));
                        ctx.request_repaint();
                    }
                }
                if ctx.input(|i| i.pointer.primary_released()) {
                    self.board_picker_min_drag = None;
                    if ctx.pointer_latest_pos()
                        .map(|p| (p - press).length() < 5.0)
                        .unwrap_or(false) {
                        restore = true;
                    }
                }
            }
            if close {
                self.board_picker_close();
                self.ext_panel_swallow_click = true;
            } else if restore {
                self.board_picker_minimized = false;
                self.board_picker_just_opened = true;
            }
            return;
        }
        // 过滤缓存：分类/搜索词不变不重算
        let key = (self.board_picker_category.clone(),
                   self.board_picker_search.clone());
        if self.board_picker_cache_key.as_ref() != Some(&key) {
            self.board_picker_filtered = pio_filter_boards(
                key.0.as_deref(), &key.1);
            self.board_picker_cache_key = Some(key);
        }
        let filtered = self.board_picker_filtered.clone();
        let current = self.download_target.clone();
        let current_id = match &current {
            DownloadTarget::Pio(id) => Some(id.clone()),
            DownloadTarget::MicroPython
            | DownloadTarget::Esp32Kernel => None,
        };
        let mut search = self.board_picker_search.clone();
        let mut category = self.board_picker_category.clone();
        let mut chosen: Option<DownloadTarget> = None;
        let mut open = true;
        // 与模块面板同一套自管拖动/八向缩放：原生 Window 缩放
        // 与内容尺寸反馈/屏幕钳制脱节（不能往下扩展），故
        // movable(false)+current_pos+fixed_size，尺寸位置自管
        let screen = ctx.screen_rect();
        if self.board_picker_pos.is_none() {
            self.board_picker_pos = Some(egui::pos2(
                (screen.center().x - self.board_picker_size.x / 2.0)
                    .max(screen.left() + 8.0),
                (screen.center().y - self.board_picker_size.y / 2.0)
                    .max(screen.top() + 8.0)));
        }
        // 边缘缩放优先于拖动（同模块面板）：左/上缩放同步改位置，
        // current_pos 每帧覆盖使原生左/上缩放失效，故尺寸自管
        if ctx.input(|i| i.pointer.primary_pressed()) {
            if let (Some(pointer), Some(rect)) = (
                ctx.pointer_latest_pos(), self.board_picker_rect) {
                // 串口监视/模块面板后绘制在上层：指针落在它们
                // 矩形内时选择器不抢拖动/缩放，各窗状态独立
                let covered = [self.serial_monitor_rect,
                               self.ext_panel_rect].iter()
                    .any(|r| r.map(|r| r.contains(pointer))
                         .unwrap_or(false));
                let dirs = if covered { 0 } else {
                    ext_panel_resize_dirs(pointer, rect)
                };
                if dirs != 0 {
                    self.board_picker_resize =
                        Some((dirs, pointer, rect));
                    self.board_picker_drag = None;
                } else if !covered && ext_panel_drag_zone(
                    pointer, rect, &self.board_picker_blank) {
                    self.board_picker_drag =
                        Some(pointer - rect.min);
                }
            }
        }
        if let Some((dirs, start_pointer, start_rect)) =
            self.board_picker_resize {
            if ctx.input(|i| i.pointer.primary_down()) {
                if let Some(pointer) = ctx.pointer_latest_pos() {
                    let r = panel_resized_rect(start_rect, dirs,
                        pointer - start_pointer,
                        egui::vec2(480.0, 320.0));
                    self.board_picker_pos = Some(r.min);
                    self.board_picker_size = r.size();
                }
                ctx.request_repaint();
            }
            if ctx.input(|i| i.pointer.primary_released()) {
                self.board_picker_resize = None;
            }
        }
        if let (Some(pointer), Some(rect)) =
            (ctx.pointer_latest_pos(), self.board_picker_rect) {
            let dirs = self.board_picker_resize.map(|(d, _, _)| d)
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
        if let Some(grab) = self.board_picker_drag {
            if ctx.input(|i| i.pointer.primary_down()) {
                if let Some(pointer) = ctx.pointer_latest_pos() {
                    let size = self.board_picker_rect
                        .map(|r| r.size())
                        .unwrap_or(self.board_picker_size);
                    self.board_picker_pos = Some(clamp_ext_panel_pos(
                        pointer - grab, size, screen));
                }
                ctx.request_repaint();
            }
            if ctx.input(|i| i.pointer.primary_released()) {
                self.board_picker_drag = None;
            }
        }
        // 几何单源 + 整像素（同模块面板）：位置/尺寸只由
        // 初始化/拖动/缩放改，量化后写回状态；实测矩形不回写
        let panel_pos = ext_panel_snap_pos(self.board_picker_pos.unwrap());
        let panel_size = ext_panel_snap_size(self.board_picker_size);
        self.board_picker_pos = Some(panel_pos);
        self.board_picker_size = panel_size;
        let panel_fixed = ext_panel_fixed_size(
            panel_size, self.board_picker_chrome);
        // 内容尺寸从自管外框直接算：扣搜索行/分隔，列表吃剩余
        let body_h = (panel_fixed.y - 44.0).max(120.0);
        let right_w = (panel_fixed.x - 232.0).max(200.0);
        let mut blank_rects: Vec<egui::Rect> = Vec::new();
        let resp = egui::Window::new(if en { "Boards" } else { "开发板" })
            .id(egui::Id::new("board_picker"))
            .open(&mut open)
            .collapsible(false)
                .order(egui::Order::Foreground)
            .movable(false)
            .constrain(false) // 自管钳制；egui 默认屏幕钳制会让上下拖动差一截
            .current_pos(panel_pos)
            .resizable(false)
            .fixed_size(panel_fixed)
            .show(ctx, |ui| {
                // 内容区钉死为 panel_fixed（min=max，同模块面板）：
                // 内容再宽再高也只能在框内滚动/裁剪，不反撑外框
                ui.set_min_size(panel_fixed);
                ui.set_max_width(panel_fixed.x);
                ui.set_max_height(panel_fixed.y);
                ui.add(egui::TextEdit::singleline(&mut search)
                    .hint_text(if en { "Search" } else { "搜索" })
                    .desired_width(f32::INFINITY));
                ui.separator();
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(200.0);
                        egui::ScrollArea::vertical()
                            .id_salt("board_picker_cats")
                            .auto_shrink([false, false])
                            // min+max 同设才吃满高度（同模块面板）：
                            // 只设 max 在横向布局里塌成内容高，
                            // 窗口再高列表也不长
                            .min_scrolled_height(body_h)
                            .max_height(body_h)
                            .show(ui, |ui| {
                                if ui.selectable_label(
                                    current
                                        == DownloadTarget::MicroPython,
                                    "MicroPython").clicked() {
                                    chosen = Some(
                                        DownloadTarget::MicroPython);
                                }
                                if ui.selectable_label(
                                    current
                                        == DownloadTarget::Esp32Kernel,
                                    "ESP32-S3 内核").clicked() {
                                    chosen = Some(
                                        DownloadTarget::Esp32Kernel);
                                }
                                if ui.selectable_label(
                                    category.is_none(),
                                    format!("{} ({})",
                                        if en { "All" }
                                        else { "全部" },
                                        pio_boards().len()))
                                    .clicked() {
                                    category = None;
                                }
                                for cat in pio_board_categories() {
                                    if ui.selectable_label(
                                        category.as_deref()
                                            == Some(cat.name),
                                        format!("{} ({})",
                                            cat.name, cat.count))
                                        .clicked() {
                                        category =
                                            Some(cat.name.to_string());
                                    }
                                }
                            });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let row_h = ui.text_style_height(
                            &egui::TextStyle::Body) + 4.0;
                        egui::ScrollArea::vertical()
                            .id_salt("board_picker_boards")
                            .auto_shrink([false, false])
                            .min_scrolled_height(body_h)
                            .max_height(body_h)
                            .max_width(right_w)
                            .show_rows(ui, row_h, filtered.len(),
                                       |ui, range| {
                                ui.set_max_width(right_w);
                                ui.style_mut().wrap_mode = Some(
                                    egui::TextWrapMode::Truncate);
                                for &idx in &filtered[range] {
                                    let board = &pio_boards()[idx];
                                    let selected = current_id
                                        .as_deref()
                                        == Some(board.id.as_str());
                                    let mut text =
                                        if board.rom >= 1024 * 1024
                                        && !board.name.contains("MB") {
                                        format!("{} ({} MB Flash)",
                                            board.name.as_str(),
                                            board.rom / 1024 / 1024)
                                    } else {
                                        board.name.as_str().to_string()
                                    };
                                    // 无内核版型备注「无内核」
                                    // （下载真报错）；有内核正常
                                    // 显示不备注（同路由判定）
                                    if !board.has_kernel() {
                                        text.push_str(if en {
                                            " (No kernel)"
                                        } else { "（无内核）" });
                                    }
                                    let resp = ui.add(
                                        egui::SelectableLabel::new(
                                            selected, text));
                                    if resp.clicked() {
                                        chosen = Some(
                                            DownloadTarget::Pio(
                                                board.id.clone()));
                                    }
                                }
                            });
                    });
                });
                // 内容下方剩余空白作拖动区（同模块面板）
                let rest = ui.available_size();
                if rest.y > 12.0 {
                    let (rest_rect, _) = ui.allocate_exact_size(
                        egui::vec2(rest.x.max(0.0), rest.y - 8.0),
                        egui::Sense::hover());
                    blank_rects.push(rest_rect);
                }
            });
        if let Some(resp) = resp {
            // chrome 首帧校准一次后冻结（同模块面板），
            // 矩形用状态几何不用实测矩形
            let (chrome, calibrated) = ext_panel_calibrate_chrome(
                self.board_picker_chrome,
                self.board_picker_chrome_calibrated,
                resp.response.rect.size(), panel_fixed);
            self.board_picker_chrome = chrome;
            self.board_picker_chrome_calibrated = calibrated;
            self.board_picker_rect = Some(egui::Rect::from_min_size(
                panel_pos, panel_size));
        }
        self.board_picker_blank = blank_rects;
        self.board_picker_search = search;
        self.board_picker_category = category;
        // 选板只持久化+高亮，窗口保持打开可连续选。展开时
        // 关闭键直接关；左键点窗外、右键点窗内空白收起
        // 成胶囊（右键窗外同收起），同模块面板
        if let Some(target) = chosen {
            self.download_target = target;
            self.save_all_settings();
        }
        if !open {
            self.board_picker_close();
            self.ext_panel_swallow_click = true;
        } else if self.board_picker_just_opened {
            self.board_picker_just_opened = false;
        } else if self.left_clicked_outside(
                ctx, self.board_picker_rect) {
            self.board_picker_minimize(ctx.screen_rect());
        }
    }
    pub(crate) fn save_all_settings(&self) {
        save_settings(self.auto_update, &self.enabled_extensions,
                      &self.favorite_extensions, &self.recent_extensions,
                      &self.ai_settings, &self.custom_extensions,
                      self.lang_en, self.flyout_width,
                      &self.ai_conversations,
                      self.ai_active_conversation,
                      self.ai_next_conversation_id,
                      &self.download_target);
    }
    /// 导入校验用的已有模块：剔除已导入自定义模块，
    /// 重复导入同 id 视为更新；内置模块撞 id 仍拒绝。
    pub(crate) fn extensions_for_import(&self) -> Vec<Extension> {
        let custom_ids: Vec<String> = self.custom_extensions
            .iter().map(|e| e.id.clone()).collect();
        self.extensions.iter()
            .filter(|e| !custom_ids.contains(&e.id))
            .cloned().collect()
    }
    /// 注册并启用一个已校验的导入模块（GitHub/本地共用）。
    pub(crate) fn install_imported_extension(&mut self, ext: Extension,
                                             source: &str) {
        let name = ext.name.clone();
        register_extension(&ext);
        self.custom_extensions.retain(|e| e.id != ext.id);
        self.custom_extensions.push(ext.clone());
        self.extensions.retain(|e| e.id != ext.id);
        self.extensions.push(ext.clone());
        if !self.enabled_extensions.contains(&ext.id) {
            self.enabled_extensions.push(ext.id.clone());
        }
        self.save_all_settings();
        self.rebuild_cats();
        self.ext_import_msg = format!("已导入「{name}」");
        self.output.push(format!(
            "已从{source}导入模块「{name}」，功能列表新增对应分类")
            .into());
    }
    pub(crate) fn set_extension_enabled(&mut self, id: &str, on: bool) {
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
    pub(crate) fn project(&self) -> Project {
        Project { version: VERSION.into(), canvas: self.canvas.clone(),
                  variables: self.variables.clone(), modules: self.modules.clone(),
                  extensions: self.enabled_extensions.clone() }
    }
    pub(crate) fn apply_project(&mut self, pr: Project) {
        self.canvas = pr.canvas;
        // 导入/打开的项目里锁定下拉槽误嵌的表达式弹出、恢复默认值
        sanitize_locked_slots(&mut self.canvas);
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
        self.note_editor = None;
        self.note_editor_rect = None;
        self.note_editor_pre = None;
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
    pub(crate) fn state_hash(&self) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let text = serde_json::to_string(&self.project()).unwrap_or_default();
        let mut h = DefaultHasher::new();
        text.hash(&mut h);
        h.finish()
    }
    pub(crate) fn save_to(&mut self, path: std::path::PathBuf) {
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
    pub(crate) fn write_autosave(&mut self) {
        let path = autosave_path();
        if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
        if let Ok(text) = serde_json::to_string(&self.project()) {
            let _ = write_atomic(&path, &text);
        }
    }
}
