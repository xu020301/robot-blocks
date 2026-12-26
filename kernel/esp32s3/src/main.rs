//! RobotBlocks ESP32 内核（Rust / esp-idf-hal）：
//! 串口收字节码帧并执行。帧：magic "RBK1" + u32 小端
//! 长度 + payload + u16 CRC16-CCITT。回行：RBK READY /
//! RBK OK / RBK OUT ... / RBK ERR ... / RBK DONE。
//! 控制台走 USB Serial/JTAG（sdkconfig.defaults），
//! stdin/stdout 即原生 USB 串口。

mod vm;

use std::io::{Read, Write};

const MAX_PAYLOAD: usize = 64 * 1024;

fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn read_exact(input: &mut impl Read, buf: &mut [u8]) -> bool {
    let mut got = 0;
    while got < buf.len() {
        match input.read(&mut buf[got..]) {
            Ok(0) | Err(_) => return false,
            Ok(n) => got += n,
        }
    }
    true
}

fn reply(line: &str) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

fn main() {
    esp_idf_hal::sys::link_patches();
    let mut input = std::io::stdin();
    let mut vm = vm::Vm::new();
    reply("RBK READY");
    loop {
        // 同步找 magic，跳过启动日志等杂字节
        let mut matched = 0usize;
        while matched < 4 {
            let mut ch = [0u8; 1];
            if !read_exact(&mut input, &mut ch) {
                continue;
            }
            if ch[0] == b"RBK1"[matched] {
                matched += 1;
            } else {
                matched = if ch[0] == b'R' { 1 } else { 0 };
            }
        }
        let mut len_buf = [0u8; 4];
        if !read_exact(&mut input, &mut len_buf) {
            continue;
        }
        let len = u32::from_le_bytes(len_buf) as usize;
        if len == 0 || len > MAX_PAYLOAD {
            reply("RBK ERR 字节码长度不合法");
            continue;
        }
        let mut payload = vec![0u8; len];
        let mut crc_buf = [0u8; 2];
        if !read_exact(&mut input, &mut payload)
            || !read_exact(&mut input, &mut crc_buf) {
            reply("RBK ERR 接收失败");
            continue;
        }
        if crc16(&payload) != u16::from_le_bytes(crc_buf) {
            reply("RBK ERR CRC 校验失败");
            continue;
        }
        reply("RBK OK");
        match vm.run(&payload) {
            Ok(()) => reply("RBK DONE"),
            Err(e) => reply(&format!("RBK ERR {e}")),
        }
    }
}
