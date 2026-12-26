//! RobotBlocks STM32 内核（Rust / stm32f1xx-hal，F103）：
//! USART1（PA9/PA10，115200）收 RBK1 字节码帧并执行。
//! 引脚编码：端口序号*16+脚号（PA0=0，PB0=16，PC13=45）。
//! 回行：RBK READY / OK / OUT / ERR / DONE。
#![no_std]
#![no_main]

mod vm;

use cortex_m_rt::entry;
use panic_halt as _;
use stm32f1xx_hal::{pac, prelude::*, serial::{Config, Serial}};

const MAX_PAYLOAD: usize = 4096;
/// 内核协议版本，与 host src/kernel.rs KERNEL_VERSION 同步
const KERNEL_VERSION: u32 = 2;

fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

#[entry]
fn main() -> ! {
    let dp = pac::Peripherals::take().unwrap();
    let mut flash = dp.FLASH.constrain();
    let rcc = dp.RCC.constrain();
    let clocks = rcc.cfgr.freeze(&mut flash.acr);
    let mut afio = dp.AFIO.constrain();
    let mut gpioa = dp.GPIOA.split();
    let tx = gpioa.pa9.into_alternate_push_pull(&mut gpioa.crh);
    let rx = gpioa.pa10;
    let serial = Serial::new(
        dp.USART1, (tx, rx), &mut afio.mapr,
        Config::default().baudrate(115200.bps()), &clocks);
    let (mut tx, mut rx) = serial.split();
    let mut vm = vm::Vm::new();
    let reply = |tx: &mut stm32f1xx_hal::serial::Tx<pac::USART1>, s: &str| {
        for b in s.bytes().chain(core::iter::once(b'\n')) {
            nb::block!(tx.write(b)).ok();
        }
    };
    reply(&mut tx, "RBK READY");
    let mut payload = [0u8; MAX_PAYLOAD];
    loop {
        let mut matched = 0usize;
        while matched < 4 {
            let b = nb::block!(rx.read()).unwrap_or(0);
            if b == b"RBK1"[matched] { matched += 1; }
            else { matched = if b == b'R' { 1 } else { 0 }; }
        }
        let mut len_buf = [0u8; 4];
        for i in 0..4 { len_buf[i] = nb::block!(rx.read()).unwrap_or(0); }
        let len = u32::from_le_bytes(len_buf) as usize;
        if len == 0 || len > MAX_PAYLOAD {
            reply(&mut tx, "RBK ERR 字节码长度不合法");
            continue;
        }
        for i in 0..len { payload[i] = nb::block!(rx.read()).unwrap_or(0); }
        let mut crc_buf = [0u8; 2];
        for i in 0..2 { crc_buf[i] = nb::block!(rx.read()).unwrap_or(0); }
        if crc16(&payload[..len]) != u16::from_le_bytes(crc_buf) {
            reply(&mut tx, "RBK ERR CRC 校验失败");
            continue;
        }
        reply(&mut tx, "RBK OK");
        if payload[..len] == [0, 0, 0xFF] {
            // 版本查询探测帧：回 RBK VER <n>
            for b in b"RBK VER ".iter().copied() {
                nb::block!(tx.write(b)).ok();
            }
            let mut n = KERNEL_VERSION;
            let mut digits = [0u8; 10];
            let mut d = 0;
            loop {
                digits[d] = b'0' + (n % 10) as u8;
                n /= 10; d += 1;
                if n == 0 { break; }
            }
            for i in 0..d {
                nb::block!(tx.write(digits[d - 1 - i])).ok();
            }
            nb::block!(tx.write(b'\n')).ok();
            reply(&mut tx, "RBK DONE");
            continue;
        }
        match vm.run(&payload[..len], &mut tx) {
            Ok(()) => reply(&mut tx, "RBK DONE"),
            Err(e) => {
                reply(&mut tx, "RBK ERR");
                reply(&mut tx, e);
            }
        }
    }
}
