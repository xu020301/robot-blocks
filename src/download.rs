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
    serialport::new(port, baud)
        .timeout(Duration::from_millis(100))
        .open()
        .map_err(|e| format!("打开串口 {port} 失败：{e}"))
}

fn write_all(port: &mut Box<dyn serialport::SerialPort>, bytes: &[u8])
    -> Result<(), String> {
    port.write_all(bytes)
        .and_then(|_| port.flush())
        .map_err(|e| format!("串口写入失败：{e}"))
}

fn drain_serial(port: &mut Box<dyn serialport::SerialPort>, wait: Duration) {
    let deadline = Instant::now() + wait;
    let mut buf = [0u8; 1024];
    while Instant::now() < deadline {
        match port.read(&mut buf) {
            Ok(_) => {}
            Err(e) if serial_read_is_timeout(e.kind()) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break,
        }
    }
}

fn read_until(port: &mut Box<dyn serialport::SerialPort>, needle: &[u8],
              timeout: Duration, max_len: usize)
    -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + timeout;
    let mut data = Vec::new();
    let mut buf = [0u8; 1024];
    while Instant::now() < deadline {
        match port.read(&mut buf) {
            Ok(n) if n > 0 => {
                data.extend_from_slice(&buf[..n]);
                if data.windows(needle.len()).any(|w| w == needle) {
                    return Ok(data);
                }
                if data.len() > max_len {
                    return Err("串口返回数据过多，已停止等待".into());
                }
            }
            Ok(_) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) if serial_read_is_timeout(e.kind()) => {}
            Err(e) => return Err(format!("串口读取失败：{e}")),
        }
    }
    Err(format!("等待设备响应超时（{} 秒）", timeout.as_secs()))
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

fn raw_repl_exec(port: &mut Box<dyn serialport::SerialPort>, code: &str)
    -> Result<String, String> {
    for chunk in code.as_bytes().chunks(256) {
        write_all(port, chunk)?;
        std::thread::sleep(Duration::from_millis(5));
    }
    write_all(port, &[0x04])?;
    let ack = read_until(port, b"OK", Duration::from_secs(5), 8192)?;
    if !ack.windows(2).any(|w| w == b"OK") {
        return Err("MicroPython raw REPL 未确认执行".into());
    }
    // 响应格式：stdout \x04 stderr \x04 >
    let data = read_until(port, &[0x04, 0x04, b'>'],
                          Duration::from_secs(10), 65536)?;
    let parts: Vec<&[u8]> = data.split(|b| *b == 0x04).collect();
    let stdout = parts.first()
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .unwrap_or_default();
    let stderr = parts.get(1)
        .map(|p| String::from_utf8_lossy(p).trim().to_string())
        .unwrap_or_default();
    if !stderr.is_empty() {
        return Err(format!("MicroPython 执行失败：{stderr}"));
    }
    Ok(stdout)
}

fn enter_raw_repl(port: &mut Box<dyn serialport::SerialPort>)
    -> Result<(), String> {
    // 先中断正在运行的 main.py，再进 raw REPL；软重启后等横幅，
    // 保证 boot.py 跑完且文件系统可用。
    write_all(port, b"\r\x03\x03")?;
    drain_serial(port, Duration::from_millis(400));
    write_all(port, b"\r\x01")?;
    read_until(port, b"raw REPL; CTRL-B to exit",
               Duration::from_secs(3), 16384)
        .map_err(|_| "未进入 MicroPython raw REPL：请确认板子已烧 MicroPython 固件、端口选对，且程序没有占住串口".to_string())?;
    read_until(port, b">", Duration::from_secs(2), 4096)?;
    write_all(port, &[0x04])?;
    read_until(port, b"soft reboot", Duration::from_secs(5), 16384)
        .map_err(|_| "MicroPython 软重启无响应，请按 RST 后重试".to_string())?;
    read_until(port, b"raw REPL; CTRL-B to exit",
               Duration::from_secs(5), 16384)?;
    read_until(port, b">", Duration::from_secs(2), 4096)?;
    Ok(())
}

fn download_program(port_name: &str, baud: u32, code: &str,
                 tx: &Sender<DownloadEvent>) -> Result<String, String> {
    send_progress(tx, 3, format!("连接 {port_name}"));
    let mut port = open_serial(port_name, baud)?;
    // 打开串口时部分驱动会拉动 DTR/RTS，先释放，避免把板子留在复位/下载模式
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(false);
    std::thread::sleep(Duration::from_millis(250));
    drain_serial(&mut port, Duration::from_millis(200));
    send_progress(tx, 8, "进入 MicroPython raw REPL");
    enter_raw_repl(&mut port)?;
    let bytes = code.as_bytes();
    let encoded = base64_encode(bytes);
    let chunks: Vec<&str> = encoded.as_bytes().chunks(512)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    let total = chunks.len().max(1);
    for (i, chunk) in chunks.iter().enumerate() {
        let out = raw_repl_exec(
            &mut port, &raw_repl_write_script(chunk, i > 0))?;
        if !out.contains("RB_OK") {
            return Err(format!("写入 main.py 第 {} 块未确认", i + 1));
        }
        let percent = 10 + ((i + 1) * 75 / total) as u8;
        send_progress(tx, percent,
                      format!("写入 main.py {}/{}", i + 1, total));
    }
    if chunks.is_empty() {
        raw_repl_exec(&mut port, &raw_repl_write_script("", false))?;
    }
    send_progress(tx, 90, "校验 main.py");
    let verify = raw_repl_exec(&mut port,
        "import binascii\n\
         _d=open('main.py','rb').read()\n\
         print(len(_d), binascii.crc32(_d) & 0xffffffff)\n")?;
    let nums: Vec<u64> = verify.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 2 || nums[0] != bytes.len() as u64
        || nums[1] != crc32(bytes) as u64 {
        return Err(format!(
            "main.py 校验不一致：板端返回 {}，本地 {} 字节",
            verify.trim(), bytes.len()));
    }
    send_progress(tx, 96, "重启开发板运行程序");
    let _ = write_all(&mut port, b"\r\x02");
    let _ = read_until(&mut port, b">>>", Duration::from_secs(2), 16384);
    let _ = write_all(&mut port, &[0x04]);
    std::thread::sleep(Duration::from_millis(300));
    Ok(format!("程序已下载到开发板（main.py {} 字节，校验通过）",
               bytes.len()))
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
                    }
                }
            }
            if disconnected && self.download_rx.is_some() {
                self.download_rx = None;
                self.download_progress = None;
                self.download_status = "下载已中断，请重试".into();
                self.output.push("错误：下载已中断，请重试".to_string().into());
            }
            if self.download_rx.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        // 下载完成自动重连串口监视：开发板重启后端口可能晚几秒回来
        if let Some(at) = self.download_reconnect_at {
            if now >= at && self.serial_conn.is_none()
                && self.download_rx.is_none() {
                match serialport::new(&self.download_reconnect_port, self.serial_baud)
                    .timeout(Duration::from_millis(10)).open() {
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
