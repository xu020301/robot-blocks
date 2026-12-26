//! 通用下载：一个「下载」按键按串口菜单选的下载目标分发——
//! MicroPython 经串口 raw REPL 写入开发板 main.py 并重启
//! 运行；板子目录里选的开发板走 PlatformIO 后端编译上传
//! Arduino 程序。不是独立烧录软件：不选文件、不写固件
//! bin，只用串口菜单已选的端口/波特率一键下载。

use crate::*;
use std::io::{Read, Write};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub(crate) enum DownloadEvent {
    Progress(u8, String),
    // 下载与串口监视共用同一条连接：线程结束把端口原样还回，
    // 界面直接恢复监视，不关/重开串口。反复关开会翻转
    // DTR/RTS 控制线，ESP32 类板子被自动复位电路重启，
    // 启动期非文本字节就拼在应用日志前面显示成一串符号。
    Done(String, Option<Box<dyn serialport::SerialPort>>, u32),
    Failed(String, Option<Box<dyn serialport::SerialPort>>, u32),
}

/// 下载目标（串口菜单里选，持久化 settings.json）：
/// 默认 MicroPython 保持原有行为；选开发板（存板子目录
/// 的 board id）则走 PlatformIO 后端，下载按钮仍只有一个。
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum DownloadTarget {
    MicroPython,
    Esp32Kernel,
    Pio(String),
}

impl DownloadTarget {
    pub(crate) fn id(&self) -> &str {
        match self {
            DownloadTarget::MicroPython => "micropython",
            DownloadTarget::Esp32Kernel => "esp32-kernel",
            DownloadTarget::Pio(id) => id,
        }
    }
    /// settings 里读回：旧值 esp32-s3/arduino-uno 迁移到
    /// 目录 id；目录里没有的 id/坏值回默认 MicroPython，
    /// 不影响老用户
    pub(crate) fn from_id(id: &str) -> Self {
        // 版型选择恢复：目录 id 存版型，下载时 ESP32
        // 版型走内核字节码（不下载工具链）；旧值迁移，
        // 坏值/无字段回默认 ESP32 内核
        match id {
            "micropython" => DownloadTarget::MicroPython,
            "esp32-kernel" => DownloadTarget::Esp32Kernel,
            "esp32-s3" => DownloadTarget::Pio(
                "esp32-s3-devkitc-1".into()),
            "arduino-uno" => DownloadTarget::Pio("uno".into()),
            other if pio_board_by_id(other).is_some() =>
                DownloadTarget::Pio(other.into()),
            _ => DownloadTarget::Esp32Kernel,
        }
    }
    /// 串口菜单按钮名：板子目录里的 name，无括号注释；
    /// 目录里找不到（不应发生）显示 id 本身
    pub(crate) fn label(&self) -> String {
        match self {
            DownloadTarget::MicroPython => "MicroPython".into(),
            DownloadTarget::Esp32Kernel => "ESP32 内核".into(),
            DownloadTarget::Pio(id) => pio_board_by_id(id)
                .map(|b| b.short_name().to_string())
                .unwrap_or_else(|| id.clone()),
        }
    }
    pub(crate) fn pio_board(&self)
        -> Option<&'static PioBoardInfo> {
        match self {
            DownloadTarget::Pio(id) => pio_board_by_id(id),
            _ => None,
        }
    }
    /// 下载是否走内核字节码：ESP32 内核目标，或任一
    /// ESP32 版型（版型只定芯片，程序走内核不下工具链）
    pub(crate) fn uses_kernel(&self) -> bool {
        match self {
            DownloadTarget::Esp32Kernel => true,
            DownloadTarget::Pio(_) => self.pio_board()
                .map(|b| b.is_esp32()).unwrap_or(false),
            DownloadTarget::MicroPython => false,
        }
    }
}

pub(crate) fn send_progress(tx: &Sender<DownloadEvent>, percent: u8, text: impl Into<String>) {
    let _ = tx.send(DownloadEvent::Progress(percent.min(100), text.into()));
}

pub(crate) fn open_serial(port: &str, baud: u32)
    -> Result<Box<dyn serialport::SerialPort>, String> {
    // 打开时不置位 DTR（保持驱动默认）：加下载前串口监视就是
    // 这样打开、显示正常；显式 dtr_on_open(true) 会翻转控制线，
    // ESP32 类板子的自动复位/下载电路被触发，板子重启后
    // 启动期字节以非文本形式拼在日志前面。少数 USB CDC
    // MicroPython 板没 DTR 不回 REPL，只在无响应时才兜底置位
    // （见 should_assert_dtr_fallback），已收到可读日志的
    // 板子永远不碰控制线。
    serialport::new(port, baud)
        .timeout(Duration::from_millis(100))
        .preserve_dtr_on_open()
        .open()
        .map_err(|e| format!("打开串口 {port} 失败：{e}"))
}

pub(crate) fn write_all(port: &mut Box<dyn serialport::SerialPort>, bytes: &[u8])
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

/// 是否兜底置位 DTR 再握手一次：只在 115200 下仍无响应/乱码
/// （retryable）且还没置位过时。已收到可读日志（如 ESP-IDF）
/// 说明通信正常，置位 DTR 只会触发自动复位电路让板子重启、
/// 日志前面多一串启动字节，绝不能碰；波特率不对时先换
/// 115200，也不能先翻控制线。
pub(crate) fn should_assert_dtr_fallback(baud: u32, retryable: bool,
                                         already_asserted: bool) -> bool {
    baud == 115200 && retryable && !already_asserted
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

type DownloadPort = Box<dyn serialport::SerialPort>;

/// 一次下载尝试：无论成败都把串口连接还回（打开失败时为
/// None），调用方恢复监视时直接复用，不关/重开翻控制线。
fn download_program_once(port_name: &str, baud: u32, code: &str,
                         tx: &Sender<DownloadEvent>,
                         existing: Option<DownloadPort>,
                         dtr_asserted: &mut bool)
    -> (Result<String, HandshakeError>, Option<DownloadPort>) {
    send_progress(tx, 3, format!("连接 {port_name} @ {baud}"));
    let mut port = match existing {
        Some(port) => port,
        None => match open_serial(port_name, baud) {
            Ok(port) => port,
            Err(e) => return (Err(HandshakeError(e, false)), None),
        },
    };
    let _ = port.set_timeout(Duration::from_millis(100));
    let mut reader = ReplReader::new();
    // 收集并丢弃握手前的旧输出（监视已连接时是板端日志尾巴），
    // 留档供失败诊断；不关开串口，板子不会被控制线重启
    reader.collect_for(&mut port, Duration::from_millis(600), true);
    send_progress(tx, 8, "进入 MicroPython raw REPL");
    if let Err(err) = enter_raw_repl(&mut port, &mut reader,
                                     port_name, baud) {
        // 少数 USB CDC MicroPython 板没 DTR 不回 REPL：只在
        // 115200 仍无响应/乱码时兜底置位再握手一次。已收到
        // 可读日志（ESP-IDF 等）retryable=false，永不碰 DTR，
        // 板子不重启、日志显示与加下载前一致。
        if should_assert_dtr_fallback(baud, err.1, *dtr_asserted)
            && port.write_data_terminal_ready(true).is_ok() {
            *dtr_asserted = true;
            reader = ReplReader::new();
            reader.collect_for(&mut port,
                               Duration::from_millis(800), true);
            if let Err(err2) = enter_raw_repl(
                &mut port, &mut reader, port_name, baud) {
                return (Err(err2), Some(port));
            }
        } else {
            return (Err(err), Some(port));
        }
    }
    let bytes = code.as_bytes();
    let encoded = base64_encode(bytes);
    let chunks: Vec<&str> = encoded.as_bytes().chunks(512)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    let total = chunks.len().max(1);
    for (i, chunk) in chunks.iter().enumerate() {
        let out = match raw_repl_exec(
            &mut port, &mut reader, &raw_repl_write_script(chunk, i > 0)) {
            Ok(out) => out,
            Err(e) => return (Err(HandshakeError(e, false)), Some(port)),
        };
        if !out.contains("RB_OK") {
            return (Err(HandshakeError(
                format!("写入 main.py 第 {} 块未确认", i + 1), false)),
                Some(port));
        }
        let percent = 10 + ((i + 1) * 75 / total) as u8;
        send_progress(tx, percent,
                      format!("写入 main.py {}/{}", i + 1, total));
    }
    if chunks.is_empty() {
        if let Err(e) = raw_repl_exec(&mut port, &mut reader,
                                      &raw_repl_write_script("", false)) {
            return (Err(HandshakeError(e, false)), Some(port));
        }
    }
    send_progress(tx, 90, "校验 main.py");
    let verify = match raw_repl_exec(&mut port, &mut reader,
        "import binascii\n\
         _d=open('main.py','rb').read()\n\
         print(len(_d), binascii.crc32(_d) & 0xffffffff)\n") {
        Ok(v) => v,
        Err(e) => return (Err(HandshakeError(e, false)), Some(port)),
    };
    let nums: Vec<u64> = verify.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 2 || nums[0] != bytes.len() as u64
        || nums[1] != crc32(bytes) as u64 {
        return (Err(HandshakeError(format!(
            "main.py 校验不一致：板端返回 {}，本地 {} 字节",
            verify.trim(), bytes.len()), false)), Some(port));
    }
    send_progress(tx, 96, "重启开发板运行程序");
    let _ = write_all(&mut port, b"\r\x02");
    let _ = reader.read_until(&mut port, b">>>", Duration::from_secs(2));
    let _ = write_all(&mut port, &[0x04]);
    std::thread::sleep(Duration::from_millis(300));
    (Ok(format!("程序已下载到开发板（main.py {} 字节，校验通过）",
                bytes.len())), Some(port))
}

/// 返回（结果，串口连接，最终波特率）：连接还给串口监视复用
fn download_program(port_name: &str, baud: u32, code: &str,
                    tx: &Sender<DownloadEvent>,
                    existing: Option<DownloadPort>)
    -> (Result<String, String>, Option<DownloadPort>, u32) {
    let mut dtr_asserted = false;
    let (result, port) = download_program_once(
        port_name, baud, code, tx, existing, &mut dtr_asserted);
    match result {
        Ok(msg) => (Ok(msg), port, baud),
        // 选的波特率无响应/乱码时，同一条连接改 115200 再试，
        // 不关开串口翻控制线
        Err(HandshakeError(_, true)) if baud != 115200 => {
            send_progress(tx, 5,
                          format!("{baud} 无响应，改用 115200 重试"));
            let mut port = port;
            if let Some(p) = &mut port {
                if let Err(e) = p.set_baud_rate(115200) {
                    return (Err(format!("切换波特率失败：{e}")),
                            port, baud);
                }
            }
            let (result, port) = download_program_once(
                port_name, 115200, code, tx, port, &mut dtr_asserted);
            (result.map_err(|HandshakeError(msg, _)| msg), port, 115200)
        }
        Err(HandshakeError(msg, _)) => (Err(msg), port, baud),
    }
}

impl App {
    pub(crate) fn start_download(&mut self) {
        if self.download_rx.is_some() { return; }
        // 上次下载后还在重试重连监视时又点下载：取消重连
        // 直接下，不让用户干等重试队列走完（端口真被占
        // 下载本身会真报错）
        self.download_reopen = None;
        if self.canvas.is_empty() {
            self.download_status = "画布上还没有积木".into();
            self.output.push("错误：画布上还没有积木，先拖一块进来再下载".to_string().into());
            return;
        }
        // 按下载目标分发：MicroPython 走原 raw REPL 路；
        // PlatformIO 目标先生成 Arduino 代码，不支持积木
        // 在这里真报错点名、不启动线程、不碰串口
        // 版型只定芯片：ESP32 版型走内核字节码，不下载
        // 工具链；非 ESP32 版型暂无内核，真报错点名
        let board: Option<&'static PioBoardInfo> = None;
        let kernel = self.download_target.uses_kernel();
        if let Some(b) = self.download_target.pio_board() {
            if !b.is_esp32() {
                let e = format!("{} 暂无内核，不能下载；请选 ESP32 版型或 MicroPython", b.short_name());
                self.download_status = e.clone();
                self.output.push(format!("错误：{e}").into());
                return;
            }
        }
        // 不支持 arduino 框架的板子（选择器里灰显，旧
        // settings 残留也可能选到）下载前真报错点名，
        // 不生成代码、不启动线程、不碰串口
        if let Some(board) = board {
            if let Err(e) = check_arduino_board(board) {
                self.download_status =
                    e.lines().next().unwrap_or(&e).to_string();
                self.output.push(format!("错误：{e}").into());
                return;
            }
        }
        // MicroPython 保持原顺序（先端口后代码）；PlatformIO
        // 先生成代码报错点名，再选端口
        let mut port = String::new();
        if board.is_none() {
            let Some(p) = self.download_port() else { return };
            port = p;
        }
        let mut lib_deps: Vec<String> = Vec::new();
        let code = match board {
            Some(board) => match arduino_program_for(&self.canvas, board) {
                Ok(program) => {
                    lib_deps = program.lib_deps;
                    program.code
                }
                Err(e) => {
                    self.download_status =
                        e.lines().next().unwrap_or(&e).to_string();
                    self.output.push(format!("错误：{e}").into());
                    return;
                }
            },
            None if kernel => match kernel_compile(&self.canvas) {
                Ok(payload) => {
                    // 字节码以 latin1 塞进 code 串传给线程，
                    // 线程里还原（避免改下载线程签名大动）
                    payload.iter().map(|b| *b as char).collect()
                }
                Err(e) => {
                    self.download_status =
                        e.lines().next().unwrap_or(&e).to_string();
                    self.output.push(format!("错误：{e}").into());
                    return;
                }
            },
            None => match self.micropython_download_code() {
                Ok(code) => code,
                Err(e) => {
                    self.download_status = e.clone();
                    self.output.push(format!("错误：{e}").into());
                    return;
                }
            },
        };
        if board.is_some() {
            let Some(p) = self.download_port() else { return };
            port = p;
        }
        // 下载并入串口：直接用串口菜单选定的波特率，不另设参数。
        let baud = self.serial_baud;
        // MicroPython 已连接时把监视的同一条连接交给下载线程、
        // 结束再还回，全程不关/重开串口——关开会翻转 DTR/RTS，
        // ESP32 类板子被自动复位，启动字节拼在日志前面显示成
        // 一串符号。PlatformIO 相反：pio 要独占端口编译上传，
        // 必须释放监视连接，下载结束再重开监视（见
        // schedule_serial_reopen，成功开 resync 过滤
        // 板子重启的启动字节）。
        let existing = if board.is_none()
            && self.serial_connected_port == port {
            self.serial_conn.take()
        } else { None };
        if board.is_some() {
            // 释放串口给 pio：连接直接关掉，端口名留作状态显示
            self.serial_conn = None;
            self.serial_connected_port = port.clone();
            self.serial_msg = "下载中，串口已释放给 PlatformIO".into();
        } else if existing.is_some() {
            self.serial_msg = "下载中，串口监视已暂停".into();
        }
        self.download_reopen_serial = board.is_some();
        // 下载期间板端输出被握手层/pio 消费，旧半行不能再拼到
        // 恢复监视后的第一行前面
        self.serial_partial.clear();
        self.serial_rx_pending.clear();
        self.serial_skip_lf = false;
        self.serial_rx_resync = 0;
        self.serial_rx_ansi = 0;
        self.serial_selected = port.clone();
        self.download_port_name = port.clone();
        let (tx, rx) = std::sync::mpsc::channel::<DownloadEvent>();
        self.download_rx = Some(rx);
        self.download_progress = Some(0);
        self.download_status = "准备下载程序".into();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| {
                    match board {
                        Some(board) => platformio_upload(
                            board, &code, &lib_deps, &port, &tx)
                            .map(|msg| (msg, None, baud))
                            .map_err(|e| (e, None, baud)),
                        None if kernel => {
                            let payload: Vec<u8> = code.chars()
                                .map(|c| c as u8).collect();
                            let (result, conn, baud) = kernel_download(
                                &port, baud, &payload, &tx, existing);
                            match result {
                                Ok(msg) => Ok((msg, conn, baud)),
                                Err(e) => Err((e, conn, baud)),
                            }
                        }
                        None => {
                            let (result, conn, baud) = download_program(
                                &port, baud, &code, &tx, existing);
                            // conn 非 Copy，map/map_err 两闭包
                            // 都捕获会 moved value，用 match 分流
                            match result {
                                Ok(msg) => Ok((msg, conn, baud)),
                                Err(e) => Err((e, conn, baud)),
                            }
                        }
                    }
                }));
            let _ = tx.send(match result {
                Ok(Ok((msg, conn, baud))) =>
                    DownloadEvent::Done(msg, conn, baud),
                Ok(Err((e, conn, baud))) =>
                    DownloadEvent::Failed(e, conn, baud),
                Err(_) => DownloadEvent::Failed(
                    "下载线程异常结束，请重试".into(), None, baud),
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

    /// 下载结束把同一条连接还给串口监视：不重开端口、不翻
    /// 控制线，板端日志接着直接显示。resync 只在下载成功
    /// （板子软重启跑新程序）时开启，滤掉重启启动字节；
    /// 失败时板子没重启，日志一字不滤、直接显示。
    fn restore_download_conn(&mut self,
                             conn: Option<DownloadPort>,
                             baud: u32, now: f64, resync: bool) {
        self.show_serial_monitor = true;
        self.serial_monitor_just_opened = true;
        match conn {
            Some(mut conn) => {
                let _ = conn.set_timeout(Duration::from_millis(10));
                self.serial_baud = baud;
                self.serial_selected = self.download_port_name.clone();
                self.serial_connected_port =
                    self.download_port_name.clone();
                self.serial_missing_checks = 0;
                self.serial_last_check = now;
                self.serial_partial.clear();
                self.serial_rx_pending.clear();
                self.serial_skip_lf = false;
                self.serial_rx_resync = if resync { 2048 } else { 0 };
                self.serial_rx_ansi = 0;
                self.serial_conn = Some(conn);
                self.serial_msg = format!(
                    "已连接 {} @ {}", self.download_port_name, baud);
            }
            None => {
                self.serial_msg = "串口未连接".into();
            }
        }
    }

    /// PlatformIO 下载结束重开串口监视：pio 独占端口期间
    /// 监视连接已释放，结束（成功/失败/中断）后以原波特率
    /// 重开。成功时板子刚被 pio 重启跑新程序，开 resync
    /// 过滤启动字节；失败时板子没重启，不滤、直接显示，
    /// 与 MicroPython restore 逻辑对齐。ESP32-S3 原生 USB
    /// 重启后 COM 口会消失再出现，立即重开常失败，所以
    /// 失败进重试队列（每 0.5 秒一次、最多约 10 秒），
    /// 界面不阻塞；重试期间状态文字明说正在重新连接，
    /// 不停在假的「已连接」。
    fn schedule_serial_reopen(&mut self, baud: u32, now: f64,
                              resync: bool) {
        self.show_serial_monitor = true;
        self.serial_monitor_just_opened = true;
        self.download_reopen = Some((baud, resync, 0, now));
        self.poll_serial_reopen(now);
    }

    fn poll_serial_reopen(&mut self, now: f64) {
        let Some((baud, resync, attempts, next_time)) =
            self.download_reopen else { return };
        if self.serial_conn.is_some() {
            // 用户已手动连接，不再抢端口
            self.download_reopen = None;
            return;
        }
        if now < next_time {
            return;
        }
        let port = self.download_port_name.clone();
        match serialport::new(&port, baud)
            .timeout(Duration::from_millis(10))
            .preserve_dtr_on_open()
            .open() {
            Ok(conn) => {
                self.download_reopen = None;
                self.serial_baud = baud;
                self.serial_selected = port.clone();
                self.serial_connected_port = port.clone();
                self.serial_missing_checks = 0;
                self.serial_last_check = now;
                self.serial_partial.clear();
                self.serial_rx_pending.clear();
                self.serial_skip_lf = false;
                self.serial_rx_resync = if resync { 2048 } else { 0 };
                self.serial_rx_ansi = 0;
                self.serial_conn = Some(conn);
                self.serial_msg = format!("已连接 {port} @ {baud}");
                self.show_serial_monitor = true;
                self.serial_monitor_just_opened = true;
            }
            Err(_) if attempts < 20 => {
                self.serial_msg =
                    "下载结束，正在重新连接串口…".into();
                self.download_reopen =
                    Some((baud, resync, attempts + 1, now + 0.5));
            }
            Err(e) => {
                self.download_reopen = None;
                self.serial_msg = format!(
                    "串口未连接（下载后重连 {port} 失败：{e}，在串口菜单里手动连接）");
                self.show_serial_monitor = true;
                self.serial_monitor_just_opened = true;
            }
        }
    }

    pub(crate) fn poll_download(&mut self, ctx: &egui::Context, now: f64) {
        // 重连重试不依赖下载通道，下载结束后每帧推进
        if self.download_reopen.is_some() {
            self.poll_serial_reopen(now);
            if self.download_reopen.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if self.download_rx.is_none() { return; }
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
                DownloadEvent::Done(msg, conn, baud) => {
                    self.download_rx = None;
                    self.download_progress = Some(100);
                    self.download_status = msg.clone();
                    self.output.push(msg.into());
                    if self.download_reopen_serial {
                        self.download_reopen_serial = false;
                        self.schedule_serial_reopen(baud, now, true);
                    } else {
                        self.restore_download_conn(conn, baud, now, true);
                    }
                }
                DownloadEvent::Failed(err, conn, baud) => {
                    self.download_rx = None;
                    self.download_progress = None;
                    // 状态行只显示首行短报错，完整错误（含 pio
                    // 最后若干行）进输出区
                    self.download_status =
                        err.lines().next().unwrap_or(&err).to_string();
                    self.output.push(format!("错误：{err}").into());
                    if self.download_reopen_serial {
                        self.download_reopen_serial = false;
                        self.schedule_serial_reopen(baud, now, false);
                    } else {
                        // 失败也把连接还给监视：板端日志继续直接看，
                        // 不能停在「下载中已暂停」的假状态
                        self.restore_download_conn(conn, baud, now, false);
                    }
                }
            }
        }
        if disconnected && self.download_rx.is_some() {
            self.download_rx = None;
            self.download_progress = None;
            self.download_status = "下载已中断，请重试".into();
            self.output.push("错误：下载已中断，请重试".to_string().into());
            if self.download_reopen_serial {
                self.download_reopen_serial = false;
                self.schedule_serial_reopen(self.serial_baud, now, false);
            } else {
                self.serial_msg = "串口未连接".into();
                self.show_serial_monitor = true;
                self.serial_monitor_just_opened = true;
            }
        }
        if self.download_rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}
