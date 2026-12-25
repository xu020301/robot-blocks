//! ESP32-S3 烧录：程序经 MicroPython raw REPL 写入 main.py，
//! 固件经 ESP32-S3 ROM bootloader 的 SLIP 协议写入合并 bin。
//! 两条路都只用已有 serialport 依赖，不调用外部 esptool/mpremote。

use crate::*;
use std::io::{Read, Write};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub(crate) enum FlashEvent {
    Progress(u8, String),
    Done(String),
    Failed(String),
}

const ESP_FLASH_BEGIN: u8 = 0x02;
const ESP_FLASH_DATA: u8 = 0x03;
const ESP_FLASH_END: u8 = 0x04;
const ESP_SYNC: u8 = 0x08;
const ESP_SPI_SET_PARAMS: u8 = 0x0b;
const ESP_SPI_ATTACH: u8 = 0x0d;
const ESP_CHANGE_BAUDRATE: u8 = 0x0f;
const ESP_SPI_FLASH_MD5: u8 = 0x13;
const ESP_GET_SECURITY_INFO: u8 = 0x14;
const ESP32S3_CHIP_ID: u32 = 9;
const ESP_FLASH_BLOCK: usize = 1024;
const ESP_FLASH_SECTOR: usize = 4096;

fn send_progress(tx: &Sender<FlashEvent>, percent: u8, text: impl Into<String>) {
    let _ = tx.send(FlashEvent::Progress(percent.min(100), text.into()));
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

/// MD5 只用于与 ROM 的 SPI_FLASH_MD5 结果比对。
/// K 常量按定义 floor(abs(sin(i+1)) * 2^32) 现算，避免手抄 64 个常量。
pub(crate) fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_le_bytes());
    let (mut a0, mut b0, mut c0, mut d0) =
        (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for block in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                block[i * 4], block[i * 4 + 1],
                block[i * 4 + 2], block[i * 4 + 3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let k = (((i as f64 + 1.0).sin().abs()) * 4294967296.0)
                .floor() as u32;
            let tmp = d;
            d = c;
            c = b;
            b = b.wrapping_add(
                a.wrapping_add(f).wrapping_add(k).wrapping_add(m[g])
                    .rotate_left(S[i]));
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = String::with_capacity(32);
    for word in [a0, b0, c0, d0] {
        for byte in word.to_le_bytes() {
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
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

fn flash_program(port_name: &str, code: &str,
                 tx: &Sender<FlashEvent>) -> Result<String, String> {
    send_progress(tx, 3, format!("连接 {port_name}"));
    let mut port = open_serial(port_name, 115200)?;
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
    send_progress(tx, 96, "重启 ESP32-S3 运行程序");
    let _ = write_all(&mut port, b"\r\x02");
    let _ = read_until(&mut port, b">>>", Duration::from_secs(2), 16384);
    let _ = write_all(&mut port, &[0x04]);
    std::thread::sleep(Duration::from_millis(300));
    Ok(format!("程序已烧录到 ESP32-S3（main.py {} 字节，校验通过）",
               bytes.len()))
}

// ---------- ESP32-S3 ROM bootloader 写固件 ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Esp32S3FirmwareInfo {
    pub(crate) flash_size: u32,
}

/// 只接受 ESP32-S3 合并 bin（bootloader@0x0 + 分区表@0x8000 +
/// app@0x10000）。app-only、其它芯片镜像在擦除前直接拒绝。
pub(crate) fn esp32s3_firmware_info(data: &[u8])
    -> Result<Esp32S3FirmwareInfo, String> {
    if data.len() < 0x10001 {
        return Err("固件太小，不是 ESP32-S3 合并 bin".into());
    }
    if data.len() > 64 * 1024 * 1024 {
        return Err("固件超过 64MB，已拒绝".into());
    }
    if data[0] != 0xe9 || data[0x10000] != 0xe9 {
        return Err("固件镜像头不对：请选择 ESP32-S3 合并 .bin，不要选 app-only 文件".into());
    }
    if data[0x8000] != 0xaa || data[0x8001] != 0x50 {
        return Err("固件缺少 0x8000 分区表：请选择 ESP32-S3 合并 .bin".into());
    }
    let chip_id = |offset: usize| -> u16 {
        u16::from_le_bytes([data[offset + 12], data[offset + 13]])
    };
    if chip_id(0) != ESP32S3_CHIP_ID as u16
        || chip_id(0x10000) != ESP32S3_CHIP_ID as u16 {
        return Err(format!(
            "固件芯片 ID 不是 ESP32-S3（bootloader {}，app {}）",
            chip_id(0), chip_id(0x10000)));
    }
    let flash_size = match data[3] >> 4 {
        0 => 1024 * 1024,
        1 => 2 * 1024 * 1024,
        2 => 4 * 1024 * 1024,
        3 => 8 * 1024 * 1024,
        4 => 16 * 1024 * 1024,
        5 => 32 * 1024 * 1024,
        6 => 64 * 1024 * 1024,
        7 => 128 * 1024 * 1024,
        _ => 0,
    };
    if flash_size == 0 || data.len() as u64 > flash_size as u64 {
        return Err("固件声明的 Flash 大小与文件大小不一致".into());
    }
    Ok(Esp32S3FirmwareInfo { flash_size })
}

pub(crate) fn slip_encode(packet: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(packet.len() + 2);
    out.push(0xc0);
    for &byte in packet {
        match byte {
            0xc0 => out.extend_from_slice(&[0xdb, 0xdc]),
            0xdb => out.extend_from_slice(&[0xdb, 0xdd]),
            _ => out.push(byte),
        }
    }
    out.push(0xc0);
    out
}

pub(crate) fn esp_command_packet(op: u8, payload: &[u8], checksum: u32)
    -> Vec<u8> {
    let mut packet = Vec::with_capacity(8 + payload.len());
    packet.push(0);
    packet.push(op);
    packet.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    packet.extend_from_slice(&checksum.to_le_bytes());
    packet.extend_from_slice(payload);
    slip_encode(&packet)
}

pub(crate) fn esp_words_payload(words: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(words.len() * 4);
    for word in words { out.extend_from_slice(&word.to_le_bytes()); }
    out
}

pub(crate) fn esp_data_checksum(data: &[u8]) -> u32 {
    data.iter().fold(0xefu32, |acc, b| acc ^ *b as u32)
}

/// 解析 ROM 响应：返回 (value, 去掉 4 字节状态尾的 payload)。
/// ROM 状态在 payload 倒数第 4 字节，读倒数第 2 字节会把错误看成成功。
pub(crate) fn parse_esp_response(packet: &[u8], expected_op: u8)
    -> Result<Option<(u32, Vec<u8>)>, String> {
    if packet.len() < 8 || packet[0] != 0x01 {
        return Ok(None);
    }
    let op = packet[1];
    let size = u16::from_le_bytes([packet[2], packet[3]]) as usize;
    if packet.len() < 8 + size {
        return Err("ESP32-S3 响应包不完整".into());
    }
    if op != expected_op { return Ok(None); }
    let value = u32::from_le_bytes([
        packet[4], packet[5], packet[6], packet[7]]);
    let data = &packet[8..8 + size];
    if data.len() < 4 {
        return Err("ESP32-S3 响应缺少状态字节".into());
    }
    let status = data[data.len() - 4];
    let error = data[data.len() - 3];
    if status != 0 {
        return Err(format!(
            "ESP32-S3 ROM 返回错误：状态 {status}，错误码 0x{error:02x}"));
    }
    Ok(Some((value, data[..data.len() - 4].to_vec())))
}

fn read_slip_packet(port: &mut Box<dyn serialport::SerialPort>,
                    timeout: Duration) -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + timeout;
    let mut packet = Vec::new();
    let mut started = false;
    let mut escaped = false;
    let mut buf = [0u8; 1024];
    while Instant::now() < deadline {
        match port.read(&mut buf) {
            Ok(n) => {
                for &byte in &buf[..n] {
                    if !started {
                        if byte == 0xc0 { started = true; }
                        continue;
                    }
                    if escaped {
                        packet.push(match byte {
                            0xdc => 0xc0,
                            0xdd => 0xdb,
                            other => other,
                        });
                        escaped = false;
                    } else if byte == 0xdb {
                        escaped = true;
                    } else if byte == 0xc0 {
                        if !packet.is_empty() { return Ok(packet); }
                    } else {
                        packet.push(byte);
                    }
                    if packet.len() > 70000 {
                        return Err("ESP32-S3 响应包过大".into());
                    }
                }
            }
            Err(e) if serial_read_is_timeout(e.kind()) => {}
            Err(e) => return Err(format!("串口读取失败：{e}")),
        }
    }
    Err(format!("等待 ESP32-S3 响应超时（{} 秒）", timeout.as_secs()))
}

fn esp_command(port: &mut Box<dyn serialport::SerialPort>, op: u8,
               payload: &[u8], checksum: u32, timeout: Duration)
    -> Result<(u32, Vec<u8>), String> {
    write_all(port, &esp_command_packet(op, payload, checksum))?;
    let deadline = Instant::now() + timeout;
    loop {
        let remain = deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() {
            return Err(format!(
                "ESP32-S3 命令 0x{op:02x} 响应超时"));
        }
        let packet = read_slip_packet(port, remain)?;
        if let Some(result) = parse_esp_response(&packet, op)? {
            return Ok(result);
        }
    }
}

fn reset_classic(port: &mut Box<dyn serialport::SerialPort>) {
    // USB-UART 桥自动复位电路：DTR->GPIO0，RTS->EN（均低有效）
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_data_terminal_ready(true);
    let _ = port.write_request_to_send(false);
    std::thread::sleep(Duration::from_millis(50));
    let _ = port.write_data_terminal_ready(false);
}

fn reset_usb_serial_jtag(port: &mut Box<dyn serialport::SerialPort>) {
    // ESP32-S3 原生 USB-Serial/JTAG 的 DTR/RTS 复位时序
    let _ = port.write_request_to_send(false);
    let _ = port.write_data_terminal_ready(false);
    std::thread::sleep(Duration::from_millis(50));
    let _ = port.write_data_terminal_ready(true);
    let _ = port.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(false);
}

fn hard_reset(port: &mut Box<dyn serialport::SerialPort>) {
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_request_to_send(false);
    std::thread::sleep(Duration::from_millis(300));
}

fn sync_rom(port: &mut Box<dyn serialport::SerialPort>) -> bool {
    let mut payload = vec![0x07, 0x07, 0x12, 0x20];
    payload.extend_from_slice(&[0x55; 32]);
    for _ in 0..5 {
        drain_serial(port, Duration::from_millis(30));
        if esp_command(port, ESP_SYNC, &payload, 0,
                       Duration::from_millis(400)).is_ok() {
            // ROM 可能连回多个 SYNC 响应，排空防串到下一命令
            drain_serial(port, Duration::from_millis(150));
            return true;
        }
    }
    false
}

fn connect_rom(port_name: &str, tx: &Sender<FlashEvent>)
    -> Result<Box<dyn serialport::SerialPort>, String> {
    let mut port: Option<Box<dyn serialport::SerialPort>> = None;
    for attempt in 0..8 {
        if port.is_none() {
            match open_serial(port_name, 115200) {
                Ok(opened) => port = Some(opened),
                Err(e) if attempt == 7 => return Err(e),
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
        }
        let current = port.as_mut().unwrap();
        send_progress(tx, 4 + attempt as u8,
                      format!("连接 ESP32-S3 下载模式（第 {} 次）",
                              attempt + 1));
        if attempt % 2 == 0 {
            reset_classic(current);
        } else {
            reset_usb_serial_jtag(current);
        }
        std::thread::sleep(Duration::from_millis(250));
        if sync_rom(current) {
            return Ok(port.take().unwrap());
        }
        // 原生 USB 复位后可能重新枚举，隔几次重开端口再试
        if attempt == 2 || attempt == 5 {
            port = None;
            std::thread::sleep(Duration::from_millis(600));
        }
    }
    Err("连不上 ESP32-S3 ROM 下载模式：请确认端口选对；自动复位无效时按住 BOOT、点按 RST、松开 BOOT 后再烧录".into())
}

fn flash_firmware(port_name: &str, path: &std::path::Path, baud: u32,
                  tx: &Sender<FlashEvent>) -> Result<String, String> {
    let data = std::fs::read(path)
        .map_err(|e| format!("读取固件失败：{e}"))?;
    let info = esp32s3_firmware_info(&data)?;
    send_progress(tx, 2, format!(
        "固件校验通过：{} 字节，Flash {}MB",
        data.len(), info.flash_size / 1024 / 1024));
    let mut port = connect_rom(port_name, tx)?;
    // 先在 115200 确认芯片，确认不是 ESP32-S3 绝不擦除
    let (_, security) = esp_command(
        &mut port, ESP_GET_SECURITY_INFO, &[], 0,
        Duration::from_secs(3))
        .map_err(|e| format!("读取芯片信息失败，未擦除：{e}"))?;
    if security.len() < 20 {
        return Err("芯片信息不完整，未擦除".into());
    }
    let chip_id = u32::from_le_bytes([
        security[12], security[13], security[14], security[15]]);
    if chip_id != ESP32S3_CHIP_ID {
        return Err(format!(
            "连接的不是 ESP32-S3（芯片 ID {chip_id}），未擦除"));
    }
    if security[4] % 2 == 1 {
        return Err("该 ESP32-S3 已启用 Flash 加密，拒绝明文烧录，未擦除".into());
    }
    // 提速失败就退回 115200 继续，不因波特率协商失败整单失败
    let mut active_baud = 115200u32;
    if baud > 115200 {
        send_progress(tx, 12, format!("切换波特率 {baud}"));
        // ROM 可能在新波特率下才回响应：发命令后直接切本地速率再验证
        let sent = write_all(&mut port, &esp_command_packet(
            ESP_CHANGE_BAUDRATE,
            &esp_words_payload(&[baud, 0]), 0)).is_ok();
        if sent {
            std::thread::sleep(Duration::from_millis(100));
            if port.set_baud_rate(baud).is_ok() {
                std::thread::sleep(Duration::from_millis(100));
                drain_serial(&mut port, Duration::from_millis(100));
                if esp_command(&mut port, ESP_GET_SECURITY_INFO, &[], 0,
                               Duration::from_secs(3)).is_ok() {
                    active_baud = baud;
                } else {
                    let _ = port.set_baud_rate(115200);
                    std::thread::sleep(Duration::from_millis(100));
                    drain_serial(&mut port, Duration::from_millis(100));
                }
            }
        }
    }
    send_progress(tx, 15, format!("已连接 ESP32-S3，波特率 {active_baud}"));
    esp_command(&mut port, ESP_SPI_ATTACH,
                &esp_words_payload(&[0, 0]), 0,
                Duration::from_secs(3))
        .map_err(|e| format!("SPI_ATTACH 失败，未擦除：{e}"))?;
    esp_command(&mut port, ESP_SPI_SET_PARAMS,
                &esp_words_payload(&[
                    0, info.flash_size, 64 * 1024,
                    ESP_FLASH_SECTOR as u32, 256, 0xffff]),
                0, Duration::from_secs(3))
        .map_err(|e| format!("SPI_SET_PARAMS 失败，未擦除：{e}"))?;
    let erase_size = data.len().div_ceil(ESP_FLASH_SECTOR)
        * ESP_FLASH_SECTOR;
    let blocks = erase_size.div_ceil(ESP_FLASH_BLOCK);
    send_progress(tx, 18, "擦除固件区");
    let erase_timeout = Duration::from_secs(
        20 + (data.len() as u64 / 1024 / 1024 + 1) * 30);
    esp_command(&mut port, ESP_FLASH_BEGIN,
                &esp_words_payload(&[
                    erase_size as u32, blocks as u32,
                    ESP_FLASH_BLOCK as u32, 0, 0]),
                0, erase_timeout)
        .map_err(|e| format!("FLASH_BEGIN/擦除失败：{e}"))?;
    for seq in 0..blocks {
        let start = seq * ESP_FLASH_BLOCK;
        let mut block = vec![0xffu8; ESP_FLASH_BLOCK];
        if start < data.len() {
            let end = (start + ESP_FLASH_BLOCK).min(data.len());
            block[..end - start].copy_from_slice(&data[start..end]);
        }
        let mut payload = esp_words_payload(&[
            ESP_FLASH_BLOCK as u32, seq as u32, 0, 0]);
        payload.extend_from_slice(&block);
        let checksum = esp_data_checksum(&block);
        let mut last_error = String::new();
        let mut written = false;
        for _ in 0..3 {
            match esp_command(&mut port, ESP_FLASH_DATA, &payload,
                              checksum, Duration::from_secs(10)) {
                Ok(_) => { written = true; break; }
                Err(e) => {
                    last_error = e;
                    drain_serial(&mut port, Duration::from_millis(100));
                }
            }
        }
        if !written {
            return Err(format!(
                "写入固件块 {}/{} 失败：{last_error}",
                seq + 1, blocks));
        }
        if seq % 16 == 0 || seq + 1 == blocks {
            let percent = 20 + ((seq + 1) * 70 / blocks) as u8;
            send_progress(tx, percent, format!(
                "写入固件 {}/{} 块", seq + 1, blocks));
        }
    }
    send_progress(tx, 93, "校验固件 MD5");
    let (_, md5_data) = esp_command(
        &mut port, ESP_SPI_FLASH_MD5,
        &esp_words_payload(&[0, data.len() as u32, 0, 0]),
        0, Duration::from_secs(30))
        .map_err(|e| format!("读取固件 MD5 失败：{e}"))?;
    let board_md5 = String::from_utf8_lossy(&md5_data)
        .trim().to_ascii_lowercase();
    let local_md5 = md5_hex(&data);
    if board_md5 != local_md5 {
        return Err(format!(
            "固件 MD5 不一致：板端 {board_md5}，本地 {local_md5}，请重新烧录"));
    }
    send_progress(tx, 97, "重启 ESP32-S3");
    let _ = esp_command(&mut port, ESP_FLASH_END,
                        &esp_words_payload(&[1]), 0,
                        Duration::from_secs(3));
    let _ = port.set_baud_rate(115200);
    hard_reset(&mut port);
    Ok(format!(
        "固件已烧录到 ESP32-S3（{} 字节，MD5 校验通过）",
        data.len()))
}

impl App {
    pub(crate) fn start_esp32s3_program_flash(&mut self) {
        if self.flash_rx.is_some() { return; }
        if self.canvas.is_empty() {
            self.flash_status = "画布上还没有积木".into();
            return;
        }
        let Some(port) = self.flash_port() else { return };
        let code = match self.esp32s3_micropython_code() {
            Ok(code) => code,
            Err(e) => {
                self.flash_status = e.clone();
                self.output.push(format!("错误：{e}").into());
                return;
            }
        };
        self.prepare_flash_port(&port);
        let (tx, rx) = std::sync::mpsc::channel::<FlashEvent>();
        self.flash_rx = Some(rx);
        self.flash_progress = Some(0);
        self.flash_status = "准备烧录程序".into();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| {
                    flash_program(&port, &code, &tx)
                }));
            let _ = tx.send(match result {
                Ok(Ok(msg)) => FlashEvent::Done(msg),
                Ok(Err(e)) => FlashEvent::Failed(e),
                Err(_) => FlashEvent::Failed(
                    "烧录线程异常结束，请重试".into()),
            });
        });
    }

    pub(crate) fn start_esp32s3_firmware_flash(&mut self) {
        if self.flash_rx.is_some() { return; }
        let Some(path) = self.flash_firmware_path.clone() else {
            self.flash_status = "先选择 ESP32-S3 合并固件 .bin".into();
            return;
        };
        let Some(port) = self.flash_port() else { return };
        let baud = self.flash_baud;
        self.prepare_flash_port(&port);
        let (tx, rx) = std::sync::mpsc::channel::<FlashEvent>();
        self.flash_rx = Some(rx);
        self.flash_progress = Some(0);
        self.flash_status = "准备烧录固件".into();
        self.flash_firmware_confirm = false;
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| {
                    flash_firmware(&port, &path, baud, &tx)
                }));
            let _ = tx.send(match result {
                Ok(Ok(msg)) => FlashEvent::Done(msg),
                Ok(Err(e)) => FlashEvent::Failed(e),
                Err(_) => FlashEvent::Failed(
                    "烧录线程异常结束，请重试".into()),
            });
        });
    }

    fn flash_port(&mut self) -> Option<String> {
        if self.serial_selected.is_empty() {
            self.refresh_serial_ports();
        }
        if self.serial_selected.is_empty() {
            self.flash_status = "未检测到串口，先接 ESP32-S3 再刷新".into();
            return None;
        }
        Some(self.serial_selected.clone())
    }

    fn prepare_flash_port(&mut self, port: &str) {
        // 烧录线程独占串口：先断开监视连接，完成后自动重连看输出
        if self.serial_conn.is_some() {
            self.serial_conn = None;
            self.serial_msg = "烧录中，串口监视已暂停".into();
        }
        self.serial_selected = port.to_string();
        self.flash_reconnect_port = port.to_string();
        self.flash_reconnect_at = None;
    }

    pub(crate) fn poll_flash(&mut self, ctx: &egui::Context, now: f64) {
        if self.flash_rx.is_some() {
            let mut events = Vec::new();
            let mut disconnected = false;
            if let Some(rx) = &self.flash_rx {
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
                    FlashEvent::Progress(percent, text) => {
                        self.flash_progress = Some(percent);
                        self.flash_status = text;
                    }
                    FlashEvent::Done(msg) => {
                        self.flash_rx = None;
                        self.flash_progress = Some(100);
                        self.flash_status = msg.clone();
                        self.output.push(msg.into());
                        self.flash_reconnect_at = Some(now + 0.8);
                        self.show_serial_monitor = true;
                        self.serial_monitor_just_opened = true;
                    }
                    FlashEvent::Failed(err) => {
                        self.flash_rx = None;
                        self.flash_progress = None;
                        self.flash_status = err.clone();
                        self.output.push(format!("错误：{err}").into());
                    }
                }
            }
            if disconnected && self.flash_rx.is_some() {
                self.flash_rx = None;
                self.flash_progress = None;
                self.flash_status = "烧录已中断，请重试".into();
                self.output.push("错误：烧录已中断，请重试".to_string().into());
            }
            if self.flash_rx.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        // 烧录完成自动重连串口监视：原生 USB 重启后端口可能晚几秒回来
        if let Some(at) = self.flash_reconnect_at {
            if now >= at && self.serial_conn.is_none()
                && self.flash_rx.is_none() {
                match serialport::new(&self.flash_reconnect_port, 115200)
                    .timeout(Duration::from_millis(10)).open() {
                    Ok(conn) => {
                        self.serial_selected =
                            self.flash_reconnect_port.clone();
                        self.serial_connected_port =
                            self.flash_reconnect_port.clone();
                        self.serial_baud = 115200;
                        self.serial_missing_checks = 0;
                        self.serial_last_check = now;
                        self.serial_conn = Some(conn);
                        self.serial_msg = format!(
                            "已连接 {} @ 115200",
                            self.flash_reconnect_port);
                        self.flash_reconnect_at = None;
                    }
                    Err(e) => {
                        if now < at + 5.0 {
                            self.flash_reconnect_at = Some(now + 0.5);
                        } else {
                            self.serial_msg = format!(
                                "串口监视重连失败：{e}");
                            self.flash_reconnect_at = None;
                        }
                    }
                }
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    pub(crate) fn draw_flash_panel(&mut self, ctx: &egui::Context,
                                   en: bool) {
        if !self.show_flash_panel { return; }
        let mut open = true;
        let flashing = self.flash_rx.is_some();
        egui::Window::new(if en { "ESP32-S3 Flash" } else { "ESP32-S3 烧录" })
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size([430.0, 360.0])
            .show(ctx, |ui| {
                ui.set_min_width(400.0);
                ui.horizontal(|ui| {
                    ui.label(if en { "Port" } else { "端口" });
                    let selected = if self.serial_selected.is_empty() {
                        if en { "No port".to_string() }
                        else { "未选择".to_string() }
                    } else { self.serial_selected.clone() };
                    ui.add_enabled_ui(!flashing, |ui| {
                        egui::ComboBox::from_id_salt("flash_port")
                            .selected_text(selected)
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for port in self.serial_ports.clone() {
                                    ui.selectable_value(
                                        &mut self.serial_selected,
                                        port.clone(), port);
                                }
                            });
                        if ui.button(if en { "Refresh" } else { "刷新" })
                            .clicked() {
                            self.refresh_serial_ports();
                        }
                    });
                });
                ui.separator();
                ui.heading(if en { "Program" } else { "程序" });
                if ui.add_enabled(!flashing, egui::Button::new(
                    if en { "Flash program to ESP32-S3" }
                    else { "烧录程序到 ESP32-S3" }))
                    .clicked() {
                    self.start_esp32s3_program_flash();
                }
                ui.separator();
                ui.heading(if en { "MicroPython firmware" }
                           else { "MicroPython 固件" });
                ui.horizontal(|ui| {
                    if ui.add_enabled(!flashing, egui::Button::new(
                        if en { "Choose merged .bin" }
                        else { "选择合并固件 .bin" })).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("ESP32-S3 固件", &["bin"])
                            .pick_file() {
                            self.flash_firmware_path = Some(path);
                            self.flash_firmware_confirm = false;
                        }
                    }
                    ui.label(match &self.flash_firmware_path {
                        Some(path) => path.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string()),
                        None => if en { "No file".into() }
                                else { "未选择".into() },
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(if en { "Baud" } else { "波特率" });
                    ui.add_enabled_ui(!flashing, |ui| {
                        egui::ComboBox::from_id_salt("flash_baud")
                            .selected_text(self.flash_baud.to_string())
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for baud in [115200u32, 460800, 921600] {
                                    ui.selectable_value(
                                        &mut self.flash_baud, baud,
                                        baud.to_string());
                                }
                            });
                    });
                    ui.label("0x0");
                });
                let firmware_label = if self.flash_firmware_confirm {
                    if en { "Confirm overwrite firmware" }
                    else { "确认覆盖固件" }
                } else if en { "Flash firmware" } else { "烧录固件" };
                if ui.add_enabled(!flashing
                    && self.flash_firmware_path.is_some(),
                    egui::Button::new(firmware_label)).clicked() {
                    if self.flash_firmware_confirm {
                        self.start_esp32s3_firmware_flash();
                    } else {
                        self.flash_firmware_confirm = true;
                        self.flash_status =
                            "固件烧录会覆盖板上固件和文件，再点一次确认".into();
                    }
                }
                ui.separator();
                if let Some(percent) = self.flash_progress {
                    ui.add(egui::ProgressBar::new(percent as f32 / 100.0)
                        .text(format!("{percent}%")));
                }
                if !self.flash_status.is_empty() {
                    ui.label(&self.flash_status);
                }
            });
        if !open {
            self.show_flash_panel = false;
            self.flash_firmware_confirm = false;
        }
    }
}
