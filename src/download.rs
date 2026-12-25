//! 通用下载：把积木生成的 MicroPython 程序经串口 raw REPL
//! 写入开发板 main.py 并重启运行。不是独立烧录软件：不选文件、
//! 不写固件，只用串口菜单已选的端口/波特率一键下载。

use crate::*;
use std::io::{Read, Write};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub(crate) enum DownloadEvent {
    Progress(u8, String),
    Done(String),
    Failed(String),
}

fn send_progress(tx: &Sender<DownloadEvent>, percent: u8, text: impl Into<String>) {
    let _ = tx.send(DownloadEvent::Progress(percent.min(100), text.into()));
}

fn open_serial(port: &str, baud: u32)
    -> Result<Box<dyn serialport::SerialPort>, String> {
    // DTR 打开时置位（与 mpremote/pyserial 一致）：USB CDC 板子
    // 靠 DTR 判断主机已连接，拉低会收不到 REPL 数据；不要再
    // 手动拉动 DTR/RTS，ESP32 自动复位电路会被误触发。
    serialport::new(port, baud)
        .timeout(Duration::from_millis(100))
        .dtr_on_open(true)
        .open()
        .map_err(|e| format!("打开串口 {port} 失败：{e}"))
}

fn write_all(port: &mut Box<dyn serialport::SerialPort>, bytes: &[u8])
    -> Result<(), String> {
    port.write_all(bytes)
        .and_then(|_| port.flush())
        .map_err(|e| format!("串口写入失败：{e}"))
}

/// 从缓冲头部取到 needle 为止（含 needle），needle 之后的数据
/// 留在缓冲里。串口一包常同时带横幅和提示符（或 OK 和输出），
/// 旧实现整包丢弃、再等一个永远不会再来的提示符，握手随包
/// 边界随机失败；所有等待都必须走这个带缓冲的取法。
pub(crate) fn take_until_needle(buf: &mut Vec<u8>, needle: &[u8])
    -> Option<Vec<u8>> {
    if needle.is_empty() || buf.len() < needle.len() { return None; }
    let pos = buf.windows(needle.len()).position(|w| w == needle)?;
    Some(buf.drain(..pos + needle.len()).collect())
}

/// 带缓冲的串口读取：未消费字节留 buf，全部收到字节的尾巴留
/// seen 供失败诊断（区分无响应/波特率不对/不是 MicroPython）。
struct ReplReader {
    buf: Vec<u8>,
    seen: Vec<u8>,
}

impl ReplReader {
    fn new() -> Self { Self { buf: Vec::new(), seen: Vec::new() } }

    fn feed(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
        self.seen.extend_from_slice(bytes);
        if self.seen.len() > 8192 {
            let excess = self.seen.len() - 8192;
            self.seen.drain(..excess);
        }
        // 板子持续刷日志时缓冲不能无限涨：只留尾部，
        // 横幅/提示符都在尾部出现，不影响匹配
        if self.buf.len() > 16384 {
            let excess = self.buf.len() - 4096;
            self.buf.drain(..excess);
        }
    }

    /// 收集一段时间的数据（seen 留档）；discard 时清掉 buf，
    /// 用于发中断后扔掉旧输出再等新横幅。
    fn collect_for(&mut self, port: &mut Box<dyn serialport::SerialPort>,
                   wait: Duration, discard: bool) {
        let deadline = Instant::now() + wait;
        let mut chunk = [0u8; 1024];
        while Instant::now() < deadline {
            match port.read(&mut chunk) {
                Ok(n) if n > 0 => self.feed(&chunk[..n]),
                Ok(_) => std::thread::sleep(Duration::from_millis(5)),
                Err(e) if serial_read_is_timeout(e.kind()) => {}
                Err(_) => break,
            }
        }
        if discard { self.buf.clear(); }
    }

    fn read_until(&mut self, port: &mut Box<dyn serialport::SerialPort>,
                  needle: &[u8], timeout: Duration)
        -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + timeout;
        let mut chunk = [0u8; 1024];
        loop {
            if let Some(data) = take_until_needle(&mut self.buf, needle) {
                return Ok(data);
            }
            if Instant::now() >= deadline {
                return Err("timeout".into());
            }
            match port.read(&mut chunk) {
                Ok(n) if n > 0 => self.feed(&chunk[..n]),
                Ok(_) => std::thread::sleep(Duration::from_millis(5)),
                Err(e) if serial_read_is_timeout(e.kind()) => {}
                Err(e) => return Err(format!("串口读取失败：{e}")),
            }
        }
    }

    /// 等任一 needle 先出现，返回其下标；同包多 needle 时
    /// 取位置最靠前的，避免把后面的当先到的。
    fn read_until_any(&mut self, port: &mut Box<dyn serialport::SerialPort>,
                      needles: &[&[u8]], timeout: Duration)
        -> Result<usize, String> {
        let deadline = Instant::now() + timeout;
        let mut chunk = [0u8; 1024];
        loop {
            let mut best: Option<(usize, usize)> = None;
            for (i, needle) in needles.iter().enumerate() {
                if needle.is_empty() || self.buf.len() < needle.len() {
                    continue;
                }
                if let Some(pos) = self.buf.windows(needle.len())
                    .position(|w| w == *needle) {
                    if best.map(|(p, _)| pos < p).unwrap_or(true) {
                        best = Some((pos, i));
                    }
                }
            }
            if let Some((pos, i)) = best {
                self.buf.drain(..pos + needles[i].len());
                return Ok(i);
            }
            if Instant::now() >= deadline {
                return Err("timeout".into());
            }
            match port.read(&mut chunk) {
                Ok(n) if n > 0 => self.feed(&chunk[..n]),
                Ok(_) => std::thread::sleep(Duration::from_millis(5)),
                Err(e) if serial_read_is_timeout(e.kind()) => {}
                Err(e) => return Err(format!("串口读取失败：{e}")),
            }
        }
    }
}

/// 板端日志是不是 ESP-IDF 固件（ESP32 原厂/Arduino 等）：
/// 形如 `I (7799) wifi: Wait for next scan`。这类板子串口
/// 通信本身正常，只是没跑 MicroPython，raw REPL 永远进不去，
/// 必须明说，不能报成串口/通信问题让用户瞎查线。
pub(crate) fn is_esp_idf_log(text: &str) -> bool {
    // 注意 ESP32 跑 MicroPython 时 ROM 启动日志也有 ESP-ROM:/
    // rst:0x，不能拿它判定；只认 ESP-IDF 应用日志行格式
    if text.contains("ESP-IDF") {
        return true;
    }
    // 日志行：等级字母 + 空格 + (毫秒) + 空格 + 标签 + 冒号
    text.lines().any(|line| {
        let b = line.trim_start().as_bytes();
        b.len() > 4
            && matches!(b[0], b'I' | b'W' | b'E' | b'D' | b'V')
            && b[1] == b' ' && b[2] == b'('
            && line.contains(") ")
            && line.rsplit(") ").next()
                .map(|rest| rest.contains(':'))
                .unwrap_or(false)
    })
}

/// raw REPL 握手失败的真实原因 + 是否值得换 115200 重试
/// （无响应或乱码才可能是波特率不对；已收到可读日志说明
/// 波特率是对的，换了只会变乱码）。
pub(crate) fn repl_failure(seen: &[u8], port: &str, baud: u32)
    -> (String, bool) {
    let text = String::from_utf8_lossy(seen);
    if is_esp_idf_log(&text) {
        return (format!(
            "串口通信正常（{port} @ {baud} 已收到开发板日志），\
             但板子运行的是 ESP-IDF 固件、不是 MicroPython，无法下载。\
             先给板子装 MicroPython 固件一次，之后点「下载」即可"),
            false);
    }
    let printable = seen.iter().filter(|&&b| {
        matches!(b, 0x09 | 0x0a | 0x0d | 0x20..=0x7e) || b >= 0x80
    }).count();
    let readable = !seen.is_empty()
        && printable * 10 >= seen.len() * 7;
    if seen.iter().all(|b| b.is_ascii_whitespace() || *b < 0x20) {
        return (format!(
            "串口无响应（{port} @ {baud}）：检查端口、波特率和 USB 线，\
             确认板子已运行 MicroPython"), true);
    }
    if !readable {
        return (format!(
            "串口收到乱码（{port} @ {baud}）：波特率多半不对，\
             MicroPython 一般是 115200"), true);
    }
    let last = text.lines().map(str::trim)
        .filter(|l| !l.is_empty()).last().unwrap_or("");
    let last: String = last.chars().take(80).collect();
    (format!(
        "未进入 MicroPython raw REPL，板端返回：{last}。\
         确认板子已运行 MicroPython 且程序没有占住串口"), false)
}

// ---------- 通用编码/校验 ----------

pub(crate) fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else { '=' });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else { '=' });
    }
    out
}

pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

// ---------- MicroPython raw REPL 写 main.py ----------

pub(crate) fn raw_repl_write_script(base64_chunk: &str, append: bool)
    -> String {
    let mode = if append { "ab" } else { "wb" };
    format!(
        "import binascii\n\
         _f=open('main.py','{mode}')\n\
         _f.write(binascii.a2b_base64('{base64_chunk}'))\n\
         _f.close()\n\
         print('RB_OK')\n")
}

fn raw_repl_exec(port: &mut Box<dyn serialport::SerialPort>,
                 reader: &mut ReplReader, code: &str)
    -> Result<String, String> {
    for chunk in code.as_bytes().chunks(256) {
        write_all(port, chunk)?;
        std::thread::sleep(Duration::from_millis(5));
    }
    write_all(port, &[0x04])?;
    reader.read_until(port, b"OK", Duration::from_secs(5))
        .map_err(|_| "MicroPython raw REPL 未确认执行".to_string())?;
    // 响应格式：stdout \x04 stderr \x04 >（OK 之后的数据
    // 可能已在缓冲里，带缓冲读取不会丢）
    let data = reader.read_until(port, &[0x04, 0x04, b'>'],
                                 Duration::from_secs(10))
        .map_err(|_| "MicroPython 执行无响应".to_string())?;
    let body = &data[..data.len().saturating_sub(3)];
    let mut parts = body.split(|b| *b == 0x04);
    let stdout = parts.next()
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .unwrap_or_default();
    let stderr = parts.next()
        .map(|p| String::from_utf8_lossy(p).trim().to_string())
        .unwrap_or_default();
    if !stderr.is_empty() {
        return Err(format!("MicroPython 执行失败：{stderr}"));
    }
    Ok(stdout)
}

const RAW_BANNER: &[u8] = b"raw REPL; CTRL-B to exit";

/// 握手失败：消息 + 是否换 115200 重试
struct HandshakeError(String, bool);

fn enter_raw_repl(port: &mut Box<dyn serialport::SerialPort>,
                  reader: &mut ReplReader,
                  port_name: &str, baud: u32)
    -> Result<(), HandshakeError> {
    // 中断正在运行的 main.py 再进 raw REPL；程序刷屏/死循环时
    // 一次 Ctrl-C 未必停得下，重试三轮，每轮都等横幅。
    let mut entered = false;
    for _ in 0..3 {
        write_all(port, b"\r\x03\x03")
            .map_err(|e| HandshakeError(e, false))?;
        reader.collect_for(port, Duration::from_millis(350), true);
        write_all(port, b"\r\x01")
            .map_err(|e| HandshakeError(e, false))?;
        if reader.read_until(port, RAW_BANNER,
                             Duration::from_secs(2)).is_ok() {
            entered = true;
            break;
        }
        // 已是 ESP-IDF 日志就别再重试三轮刷屏，直接报真实原因
        if is_esp_idf_log(&String::from_utf8_lossy(&reader.seen)) {
            break;
        }
    }
    if !entered {
        let (msg, retry_baud) = repl_failure(&reader.seen, port_name, baud);
        return Err(HandshakeError(msg, retry_baud));
    }
    // 横幅后的提示符可能已在同一包进缓冲，带缓冲等不会丢
    reader.read_until(port, b">", Duration::from_secs(2))
        .map_err(|_| HandshakeError(
            "MicroPython raw REPL 提示符无响应，请按 RST 后重试".into(),
            false))?;
    // 软重启：保证 boot.py 跑完、文件系统可用，且 main.py 不
    // 会在写一半时自己跑起来。个别移植版空执行只回 OK 帧不
    // 重启，见到 \x04\x04> 同样算已在 raw REPL，直接继续。
    write_all(port, &[0x04]).map_err(|e| HandshakeError(e, false))?;
    match reader.read_until_any(
        port, &[RAW_BANNER, &[0x04, 0x04, b'>']],
        Duration::from_secs(6)) {
        Ok(0) => {
            reader.read_until(port, b">", Duration::from_secs(2))
                .map_err(|_| HandshakeError(
                    "MicroPython 软重启后提示符无响应，请按 RST 后重试"
                        .into(), false))?;
            Ok(())
        }
        Ok(_) => Ok(()),
        Err(_) => Err(HandshakeError(
            "MicroPython 软重启无响应，请按 RST 后重试".into(), false)),
    }
}

fn download_program_once(port_name: &str, baud: u32, code: &str,
                         tx: &Sender<DownloadEvent>)
    -> Result<String, HandshakeError> {
    send_progress(tx, 3, format!("连接 {port_name} @ {baud}"));
    let mut port = open_serial(port_name, baud)
        .map_err(|e| HandshakeError(e, false))?;
    let mut reader = ReplReader::new();
    // 打开串口可能让板子复位，等它启动完再握手；启动日志留档诊断
    reader.collect_for(&mut port, Duration::from_millis(600), true);
    send_progress(tx, 8, "进入 MicroPython raw REPL");
    enter_raw_repl(&mut port, &mut reader, port_name, baud)?;
    let bytes = code.as_bytes();
    let encoded = base64_encode(bytes);
    let chunks: Vec<&str> = encoded.as_bytes().chunks(512)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    let total = chunks.len().max(1);
    for (i, chunk) in chunks.iter().enumerate() {
        let out = raw_repl_exec(
            &mut port, &mut reader, &raw_repl_write_script(chunk, i > 0))
            .map_err(|e| HandshakeError(e, false))?;
        if !out.contains("RB_OK") {
            return Err(HandshakeError(
                format!("写入 main.py 第 {} 块未确认", i + 1), false));
        }
        let percent = 10 + ((i + 1) * 75 / total) as u8;
        send_progress(tx, percent,
                      format!("写入 main.py {}/{}", i + 1, total));
    }
    if chunks.is_empty() {
        raw_repl_exec(&mut port, &mut reader,
                      &raw_repl_write_script("", false))
            .map_err(|e| HandshakeError(e, false))?;
    }
    send_progress(tx, 90, "校验 main.py");
    let verify = raw_repl_exec(&mut port, &mut reader,
        "import binascii\n\
         _d=open('main.py','rb').read()\n\
         print(len(_d), binascii.crc32(_d) & 0xffffffff)\n")
        .map_err(|e| HandshakeError(e, false))?;
    let nums: Vec<u64> = verify.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 2 || nums[0] != bytes.len() as u64
        || nums[1] != crc32(bytes) as u64 {
        return Err(HandshakeError(format!(
            "main.py 校验不一致：板端返回 {}，本地 {} 字节",
            verify.trim(), bytes.len()), false));
    }
    send_progress(tx, 96, "重启开发板运行程序");
    let _ = write_all(&mut port, b"\r\x02");
    let _ = reader.read_until(&mut port, b">>>", Duration::from_secs(2));
    let _ = write_all(&mut port, &[0x04]);
    std::thread::sleep(Duration::from_millis(300));
    Ok(format!("程序已下载到开发板（main.py {} 字节，校验通过）",
               bytes.len()))
}

fn download_program(port_name: &str, baud: u32, code: &str,
                    tx: &Sender<DownloadEvent>) -> Result<String, String> {
    match download_program_once(port_name, baud, code, tx) {
        Ok(msg) => Ok(msg),
        // 选的波特率无响应/乱码时，MicroPython 固定 115200 再试一次
        Err(HandshakeError(_, true)) if baud != 115200 => {
            send_progress(tx, 5,
                          format!("{baud} 无响应，改用 115200 重试"));
            download_program_once(port_name, 115200, code, tx)
                .map_err(|HandshakeError(msg, _)| msg)
        }
        Err(HandshakeError(msg, _)) => Err(msg),
    }
}

impl App {
    pub(crate) fn start_download(&mut self) {
        if self.download_rx.is_some() { return; }
        if self.canvas.is_empty() {
            self.download_status = "画布上还没有积木".into();
            self.output.push("错误：画布上还没有积木，先拖一块进来再下载".to_string().into());
            return;
        }
        let Some(port) = self.download_port() else { return };
        let code = match self.micropython_download_code() {
            Ok(code) => code,
            Err(e) => {
                self.download_status = e.clone();
                self.output.push(format!("错误：{e}").into());
                return;
            }
        };
        // 下载并入串口：直接用串口菜单选定的波特率，不另设参数
        let baud = self.serial_baud;
        self.prepare_download_port(&port);
        let (tx, rx) = std::sync::mpsc::channel::<DownloadEvent>();
        self.download_rx = Some(rx);
        self.download_progress = Some(0);
        self.download_status = "准备下载程序".into();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| {
                    download_program(&port, baud, &code, &tx)
                }));
            let _ = tx.send(match result {
                Ok(Ok(msg)) => DownloadEvent::Done(msg),
                Ok(Err(e)) => DownloadEvent::Failed(e),
                Err(_) => DownloadEvent::Failed(
                    "下载线程异常结束，请重试".into()),
            });
        });
    }

    fn download_port(&mut self) -> Option<String> {
        // 并入串口：已连接就下到已连接端口；未连接用串口菜单
        // 选定的端口。没有可选端口时真报错，不弹窗另选。
        if self.serial_conn.is_some()
            && !self.serial_connected_port.is_empty() {
            return Some(self.serial_connected_port.clone());
        }
        if self.serial_selected.is_empty() {
            self.refresh_serial_ports();
        }
        if self.serial_selected.is_empty() {
            self.download_status =
                "未检测到串口，先接开发板，在顶栏「串口」里选端口".into();
            self.output.push(format!(
                "错误：{}", self.download_status).into());
            return None;
        }
        Some(self.serial_selected.clone())
    }

    fn prepare_download_port(&mut self, port: &str) {
        // 下载线程独占串口：先断开监视连接，完成后自动重连看输出
        if self.serial_conn.is_some() {
            self.serial_conn = None;
            self.serial_msg = "下载中，串口监视已暂停".into();
        }
        self.serial_selected = port.to_string();
        self.download_reconnect_port = port.to_string();
        self.download_reconnect_at = None;
    }

    pub(crate) fn poll_download(&mut self, ctx: &egui::Context, now: f64) {
        if self.download_rx.is_some() {
            let mut events = Vec::new();
            let mut disconnected = false;
            if let Some(rx) = &self.download_rx {
                loop {
                    match rx.try_recv() {
                        Ok(ev) => events.push(ev),
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
            }
            for ev in events {
                match ev {
                    DownloadEvent::Progress(percent, text) => {
                        self.download_progress = Some(percent);
                        self.download_status = text;
                    }
                    DownloadEvent::Done(msg) => {
                        self.download_rx = None;
                        self.download_progress = Some(100);
                        self.download_status = msg.clone();
                        self.output.push(msg.into());
                        self.download_reconnect_at = Some(now + 0.8);
                        self.show_serial_monitor = true;
                        self.serial_monitor_just_opened = true;
                    }
                    DownloadEvent::Failed(err) => {
                        self.download_rx = None;
                        self.download_progress = None;
                        self.download_status = err.clone();
                        self.output.push(format!("错误：{err}").into());
                        // 失败也重连监视：板端日志要能继续看，
                        // 不能停在「下载中已暂停」的假状态
                        self.download_reconnect_at = Some(now + 0.8);
                        self.show_serial_monitor = true;
                        self.serial_monitor_just_opened = true;
                    }
                }
            }
            if disconnected && self.download_rx.is_some() {
                self.download_rx = None;
                self.download_progress = None;
                self.download_status = "下载已中断，请重试".into();
                self.output.push("错误：下载已中断，请重试".to_string().into());
                self.download_reconnect_at = Some(now + 0.8);
                self.show_serial_monitor = true;
                self.serial_monitor_just_opened = true;
            }
            if self.download_rx.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        // 下载后自动重连串口监视：开发板重启后端口可能晚几秒回来
        if let Some(at) = self.download_reconnect_at {
            if now >= at && self.serial_conn.is_none()
                && self.download_rx.is_none() {
                match serialport::new(&self.download_reconnect_port, self.serial_baud)
                    .timeout(Duration::from_millis(10))
                    .dtr_on_open(true).open() {
                    Ok(conn) => {
                        self.serial_selected =
                            self.download_reconnect_port.clone();
                        self.serial_connected_port =
                            self.download_reconnect_port.clone();
                        self.serial_missing_checks = 0;
                        self.serial_last_check = now;
                        self.serial_conn = Some(conn);
                        self.serial_msg = format!(
                            "已连接 {} @ {}",
                            self.download_reconnect_port, self.serial_baud);
                        self.download_reconnect_at = None;
                    }
                    Err(e) => {
                        if now < at + 5.0 {
                            self.download_reconnect_at = Some(now + 0.5);
                        } else {
                            self.serial_msg = format!(
                                "串口监视重连失败：{e}");
                            self.download_reconnect_at = None;
                        }
                    }
                }
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }
}
