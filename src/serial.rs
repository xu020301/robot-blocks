//! 串口：端口枚举/连接/断开检测、监视日志拼接、波特率菜单三角。

use crate::*;

/// 已连接端口是否还在系统枚举里（设备拔掉后会消失）
pub(crate) fn serial_port_present(ports: &[String], connected: &str) -> bool {
    !connected.is_empty() && ports.iter().any(|p| p == connected)
}

/// 串口读超时/无数据不是断开；其余读错误（设备移除等）才判定断开
pub(crate) fn serial_read_is_timeout(kind: std::io::ErrorKind) -> bool {
    matches!(kind, std::io::ErrorKind::TimedOut
        | std::io::ErrorKind::WouldBlock
        | std::io::ErrorKind::Interrupted)
}

/// 把一包串口字节并入日志：此前每包直接 lines()，一行被拆到
/// 两包就断成两行、空行被丢、\r\n 跨包多出空行、多字节中文
/// 被截断成乱码。现半行留在 partial 等换行才入日志，空行保留，
/// \r / \n / \r\n 都只算一次换行，截断的 UTF-8 尾巴留到下一包。
pub(crate) fn serial_append_chunk(log: &mut Vec<String>, partial: &mut String,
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
pub(crate) fn serial_log_text(log: &[String], partial: &str) -> String {
    let mut text = log.join("\n");
    if !partial.is_empty() {
        if !text.is_empty() { text.push('\n'); }
        text.push_str(partial);
    }
    text
}

/// 波特率子菜单安全三角：顶点为指针最后停留在波特率行上的位置，
/// 底边为子菜单朝向行的一侧（右侧展开取左边缘，左侧展开取右边缘），
/// 底边上下各外扩 8px。指针斜向移往子菜单时只要还在三角内就不收起。
pub(crate) fn baud_safe_triangle_contains(pointer: egui::Pos2, apex: egui::Pos2,
                               submenu: egui::Rect, flipped: bool) -> bool {
    let edge_x = if flipped { submenu.right() } else { submenu.left() };
    point_in_triangle(pointer, [apex,
        egui::pos2(edge_x, submenu.top() - 8.0),
        egui::pos2(edge_x, submenu.bottom() + 8.0)])
}

/// 波特率选项是否被选中：子菜单是串口菜单外的独立 Area，按下鼠标时
/// 父菜单判定点在菜单外先关闭，松开时的 clicked 永远到不了选项，
/// 所以悬停在选项上按下即选（clicked 保留作兜底）。
pub(crate) fn baud_option_chosen(clicked: bool, hovered: bool,
                                 primary_pressed: bool) -> bool {
    clicked || (hovered && primary_pressed)
}

impl App {
    /// 断开串口并把状态写到菜单/监视窗口：此前 serial_conn 只在手动
    /// 点「断开」时清除，设备拔掉后读错误被忽略、界面仍显示已连接。
    pub(crate) fn serial_disconnect(&mut self, reason: String) {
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
    pub(crate) fn poll_serial_connection(&mut self, now: f64) {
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
    pub(crate) fn refresh_serial_ports(&mut self) {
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
}
