//! RobotBlocks ESP32-S3 内核（Rust / esp-hal no_std 裸机，
//! 不用 esp-idf）：USB Serial/JTAG 收字节码帧并执行。
//! 帧：magic "RBK1" + u32 小端长度 + payload +
//! u16 CRC16-CCITT。回行：RBK READY / RBK OK /
//! RBK OUT ... / RBK ERR ... / RBK DONE。

#![no_std]
#![no_main]

mod vm;

use esp_hal::clock::CpuClock;
use esp_hal::main;
use esp_hal::usb::usb_serial_jtag::{
    Config as UsbConfig, UsbSerialJtag, UsbSerialJtagRx, UsbSerialJtagTx,
};
use esp_hal::Blocking;
esp_bootloader_esp_idf::esp_app_desc!();


const MAX_PAYLOAD: usize = 16 * 1024;

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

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

pub fn write_all(tx: &mut UsbSerialJtagTx<'static, Blocking>, mut data: &[u8]) {
    while !data.is_empty() {
        match tx.write(data) {
            Ok(n) if n > 0 => data = &data[n..],
            _ => core::hint::spin_loop(),
        }
    }
}

fn reply(tx: &mut UsbSerialJtagTx<'static, Blocking>, line: &str) {
    write_all(tx, line.as_bytes());
    write_all(tx, b"\n");
    let _ = tx.flush();
}

fn read_byte(rx: &mut UsbSerialJtagRx<'static, Blocking>) -> u8 {
    let mut buf = [0u8; 1];
    loop {
        match rx.read(&mut buf) {
            Ok(1) => return buf[0],
            _ => core::hint::spin_loop(),
        }
    }
}

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default()
        .with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let usb = UsbSerialJtag::new(
        peripherals.USB_DEVICE,
        peripherals.GPIO20,
        peripherals.GPIO19,
        UsbConfig::default(),
    )
    .expect("USB Serial/JTAG 引脚错误");
    let (mut rx, mut tx) = usb.split();
    // VM 需要 LEDC/ADC1，USB 已拆走，余下外设整体传入
    let rest = unsafe { esp_hal::peripherals::Peripherals::steal() };
    let mut vm = vm::Vm::new(rest);
    reply(&mut tx, "RBK READY");
    let mut payload = [0u8; MAX_PAYLOAD];
    loop {
        // 等帧头时每秒重发 READY：烧录后 host 重连较慢，
        // 只发一次会被错过，看起来像内核没启动
        let mut matched = 0usize;
        let mut last_ready = esp_hal::time::Instant::now();
        while matched < 4 {
            if matched == 0 && !rx.read_ready() {
                if last_ready.elapsed()
                    > esp_hal::time::Duration::from_secs(1) {
                    reply(&mut tx, "RBK READY");
                    last_ready = esp_hal::time::Instant::now();
                }
                core::hint::spin_loop();
                continue;
            }
            let b = read_byte(&mut rx);
            if b == b"RBK1"[matched] {
                matched += 1;
            } else {
                matched = if b == b'R' { 1 } else { 0 };
            }
        }
        let mut len_buf = [0u8; 4];
        for i in 0..4 {
            len_buf[i] = read_byte(&mut rx);
        }
        let len = u32::from_le_bytes(len_buf) as usize;
        if len == 0 || len > MAX_PAYLOAD {
            reply(&mut tx, "RBK ERR 字节码长度不合法");
            continue;
        }
        for i in 0..len + 2 {
            let b = read_byte(&mut rx);
            if i < len {
                payload[i] = b;
            } else if i == len {
                len_buf[0] = b;
            } else {
                len_buf[1] = b;
            }
        }
        let crc = u16::from_le_bytes([len_buf[0], len_buf[1]]);
        if crc16(&payload[..len]) != crc {
            reply(&mut tx, "RBK ERR CRC 校验失败");
            continue;
        }
        reply(&mut tx, "RBK OK");
        match vm.run(&payload[..len], &mut tx) {
            Ok(()) => reply(&mut tx, "RBK DONE"),
            Err(e) => {
                write_all(&mut tx, b"RBK ERR ");
                reply(&mut tx, e);
            }
        }
    }
}
