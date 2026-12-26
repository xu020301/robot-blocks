//! 串口：端口枚举/连接/断开检测、监视日志拼接。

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

/// 一个可直接显示的文本字符的字节数：ASCII 可打印/制表符，
/// 或完整 UTF-8 非控制字符。控制字节、非法字节、被截断的
/// 多字节尾巴都返回 None。
fn serial_clean_char_len(bytes: &[u8], i: usize) -> Option<usize> {
    let b = bytes[i];
    if b == b'\t' || (0x20..=0x7e).contains(&b) {
        return Some(1);
    }
    if b < 0x80 {
        return None;
    }
    let rest = &bytes[i..];
    let valid = match std::str::from_utf8(rest) {
        Ok(t) => t.len(),
        Err(e) => e.valid_up_to(),
    };
    if valid == 0 {
        return None;
    }
    let ch = std::str::from_utf8(&rest[..valid]).ok()?
        .chars().next()?;
    if ch.is_control() || ch == '\u{fffd}' {
        None
    } else {
        Some(ch.len_utf8())
    }
}

/// 从 start 起连续可显示文本的 (字符数, 结束下标)，遇换行停。
fn serial_clean_run(bytes: &[u8], start: usize) -> (usize, usize) {
    let mut chars = 0;
    let mut end = start;
    while end < bytes.len() && !matches!(bytes[end], b'\r' | b'\n') {
        let Some(n) = serial_clean_char_len(bytes, end) else { break };
        chars += 1;
        end += n;
    }
    (chars, end)
}

/// ESP-IDF 日志行开头，如 `I (5369) wifi: ...`。
fn serial_is_esp_log_start(bytes: &[u8], start: usize) -> bool {
    if start + 4 > bytes.len()
        || !matches!(bytes[start], b'I' | b'W' | b'E' | b'D' | b'V')
        || bytes[start + 1] != b' ' || bytes[start + 2] != b'(' {
        return false;
    }
    let mut i = start + 3;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    i > start + 3 && i + 1 < bytes.len()
        && bytes[i] == b')' && bytes[i + 1] == b' '
}

fn serial_consider_sync(best: &mut Option<usize>, pos: usize) {
    *best = Some(best.map_or(pos, |b| b.min(pos)));
}

/// 连接/重连后找第一段可信文本的起点。此前连接时置位 DTR
/// 会触发 ESP 板自动复位，ROM/启动阶段以非监视波特率输出的
/// 字节被原样解码成一串乱码，紧贴在第一行正常日志前面
/// （如 `��}}�...I (5369) wifi: ...`）。现先重同步：整行
/// 干净、足够长的干净文本段、ESP 日志行或 MicroPython
/// 提示符出现处才开始显示，之前的启动乱码整段丢弃；
/// 正常日志本身一字不改、直接显示。
pub(crate) fn serial_sync_start(bytes: &[u8]) -> Option<usize> {
    let mut best: Option<usize> = None;
    // 行首候选：整行干净（短行如 temp=25.5 也算），
    // 或行首已有足够长的干净文本（还没等到换行）
    let mut start = 0;
    while start < bytes.len() {
        let line_end = bytes[start..].iter()
            .position(|b| *b == b'\n')
            .map(|p| start + p).unwrap_or(bytes.len());
        let (chars, end) = serial_clean_run(bytes, start);
        if chars > 0 && (chars >= 12
            || (line_end < bytes.len()
                && (end == line_end
                    || (end + 1 == line_end
                        && bytes[end] == b'\r')))) {
            serial_consider_sync(&mut best, start);
        }
        if line_end >= bytes.len() {
            break;
        }
        start = line_end + 1;
    }
    // 乱码与正常日志同行（中间没有换行）时，认日志行开头
    for i in 0..bytes.len() {
        if serial_is_esp_log_start(bytes, i) {
            serial_consider_sync(&mut best, i);
            break;
        }
    }
    for pat in [&b">>>"[..], b"MicroPython", b"raw REPL"] {
        if bytes.len() >= pat.len() {
            if let Some(pos) = bytes.windows(pat.len())
                .position(|w| w == pat) {
                serial_consider_sync(&mut best, pos);
            }
        }
    }
    // 通用兜底：第一段足够长的干净文本（乱码里的可打印
    // 碎片都很短，被非法/控制字节打断，凑不满）
    for i in 0..bytes.len() {
        let run_start = i == 0
            || serial_clean_char_len(bytes, i - 1).is_none()
            || matches!(bytes[i - 1], b'\r' | b'\n');
        if run_start && serial_clean_run(bytes, i).0 >= 16 {
            serial_consider_sync(&mut best, i);
            break;
        }
    }
    best
}

/// 把一包串口字节并入日志：此前每包直接 lines()，一行被拆到
/// 两包就断成两行、空行被丢、\r\n 跨包多出空行、多字节中文
/// 被截断成乱码。现半行留在 partial 等换行才入日志，空行保留，
/// \r / \n / \r\n 都只算一次换行，截断的 UTF-8 尾巴留到下一包。
/// resync 为连接/重连后待丢弃的启动乱码预算（字节数，0 表示
/// 已同步）：同步前只保留尾部等可信文本出现，预算耗尽仍无
/// 可信文本（多半波特率真不对）则恢复显示便于诊断。
/// ansi 为跨包 ANSI 转义状态（0 正常/1 ESC/2 CSI/3 OSC/
/// 4 OSC 内 ESC），颜色码不进日志。非文本字节与控制字符
/// 直接丢弃，不再显示成 � 或方框。
pub(crate) fn serial_append_chunk(log: &mut Vec<String>, partial: &mut String,
                       pending: &mut Vec<u8>, skip_lf: &mut bool,
                       resync: &mut u16, ansi: &mut u8,
                       bytes: &[u8]) {
    pending.extend_from_slice(bytes);
    if *resync > 0 {
        if let Some(pos) = serial_sync_start(pending) {
            pending.drain(..pos);
            *resync = 0;
        } else {
            // 只留尾部：可信文本的开头可能被拆在两包之间，
            // 前面的乱码先丢并扣预算；还没攒够就等下一包，
            // 不把半截乱码先显示出来
            let keep = pending.len().min(256);
            let drop = pending.len() - keep;
            if drop > 0 {
                pending.drain(..drop);
                *resync = resync.saturating_sub(
                    drop.min(u16::MAX as usize) as u16);
            }
            if *resync > 0 {
                return;
            }
        }
    }
    // 只解码完整 UTF-8 前缀，不完整的尾巴留 pending；
    // 真正的非法字节（启动乱码/二进制）丢弃，不显示 �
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
                        pending.drain(..valid + n);
                    }
                    None => { pending.drain(..valid); break; }
                }
            }
        }
    }
    for ch in text.chars() {
        // ANSI 转义（颜色等）整段吞掉，跨包状态由 ansi 保持
        match *ansi {
            1 => {
                *ansi = match ch {
                    '[' => 2,
                    ']' => 3,
                    _ => 0,
                };
                continue;
            }
            2 => {
                if ('\u{40}'..='\u{7e}').contains(&ch) {
                    *ansi = 0;
                }
                continue;
            }
            3 => {
                if ch == '\u{7}' {
                    *ansi = 0;
                } else if ch == '\u{1b}' {
                    *ansi = 4;
                }
                continue;
            }
            4 => {
                *ansi = if ch == '\\' { 0 } else { 3 };
                continue;
            }
            _ => {}
        }
        if ch == '\u{1b}' {
            *ansi = 1;
            continue;
        }
        if ch.is_control() && !matches!(ch, '\t' | '\r' | '\n') {
            continue;
        }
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
        self.serial_rx_resync = 0;
        self.serial_rx_ansi = 0;
        self.serial_log.push(format!("[{reason}]"));
        if self.serial_log.len() > 500 {
            let excess = self.serial_log.len() - 500;
            self.serial_log.drain(..excess);
        }
    }
    /// 周期枚举端口做插拔自动检测（连接与否都跑）：
    /// 新端口出现自动刷新列表并提示；已连接端口消失
    /// 连续两次（约 1 秒）确认后自动断开，防驱动瞬时
    /// 枚举抖动误报；未连接时选中端口被拔掉自动改选
    /// 第一个可用端口。
    pub(crate) fn poll_serial_connection(&mut self, now: f64) {
        if now - self.serial_last_check < 0.5 {
            return;
        }
        self.serial_last_check = now;
        // 下载期间端口会被释放/重枚举，不做插拔判定
        if self.download_rx.is_some() {
            return;
        }
        let Ok(ports) = serialport::available_ports() else {
            return;
        };
        let new_ports: Vec<String> = ports.iter()
            .map(|p| p.port_name.clone()).collect();
        let appeared: Vec<String> = new_ports.iter()
            .filter(|p| !serial_port_present(&self.serial_ports, p))
            .cloned().collect();
        let changed = new_ports != self.serial_ports;
        self.serial_ports = new_ports;
        if self.serial_conn.is_some()
            && !self.serial_connected_port.is_empty() {
            if serial_port_present(&self.serial_ports,
                                   &self.serial_connected_port) {
                self.serial_missing_checks = 0;
            } else {
                self.serial_missing_checks += 1;
                if self.serial_missing_checks >= 2 {
                    let port = self.serial_connected_port.clone();
                    self.serial_disconnect(
                        format!("设备已断开：{port}"));
                    return;
                }
            }
        } else {
            self.serial_missing_checks = 0;
            if self.serial_selected.is_empty()
                || !serial_port_present(&self.serial_ports,
                                        &self.serial_selected) {
                self.serial_selected = self.serial_ports.first()
                    .cloned().unwrap_or_default();
            }
            if !appeared.is_empty() {
                self.serial_msg = format!(
                    "检测到新串口：{}", appeared.join("、"));
            } else if changed {
                self.serial_msg = if self.serial_ports.is_empty() {
                    "未检测到串口设备".into()
                } else {
                    format!("检测到 {} 个串口",
                            self.serial_ports.len())
                };
            }
        }
    }
    /// 连接已选端口（顶栏串口菜单与串口监视窗口共用）：
    /// 没选端口先刷新枚举；连接成功打开监视窗口。
    pub(crate) fn serial_connect(&mut self, now: f64) {
        if self.serial_selected.is_empty() {
            self.refresh_serial_ports();
        }
        if self.serial_selected.is_empty() {
            self.serial_msg = "无可用串口，先接设备再刷新".into();
            return;
        }
        // 监视连接不置位 DTR：置位会触发 ESP 板自动复位，
        // 启动阶段非监视波特率的字节变成一串乱码贴在正常
        // 日志前面。保持打开前状态，直接显示单片机当前
        // 输出；下载复用这条连接，仅无响应时才兜底置位
        // DTR（download.rs）。
        match serialport::new(&self.serial_selected, self.serial_baud)
            .timeout(std::time::Duration::from_millis(10))
            .preserve_dtr_on_open()
            .open() {
            Ok(conn) => {
                self.serial_msg = format!(
                    "已连接 {} @ {}", self.serial_selected, self.serial_baud);
                self.serial_connected_port = self.serial_selected.clone();
                self.serial_missing_checks = 0;
                self.serial_last_check = now;
                self.serial_partial.clear();
                self.serial_rx_pending.clear();
                self.serial_skip_lf = false;
                self.serial_rx_resync = 2048;
                self.serial_rx_ansi = 0;
                self.serial_conn = Some(conn);
                self.show_serial_monitor = true;
                self.serial_monitor_minimized = false;
                self.serial_monitor_just_opened = true;
            }
            Err(e) => self.serial_msg = format!("连接失败：{e}"),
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
