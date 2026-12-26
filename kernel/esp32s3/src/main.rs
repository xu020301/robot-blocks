//! RobotBlocks ESP32-S3 内核（Rust / esp-hal no_std 裸机，
//! 不用 esp-idf）：双串口收字节码帧并执行——
//! UART0（GPIO43=TX / GPIO44=RX，115200，板载 USB 转串口
//! 的 COM 口）与 USB Serial/JTAG（GPIO19/20，原生 USB 口）
//! 任一口发帧都行，回行只回发帧的那个口；READY 只在
//! 启动时两个口各发几次（host 靠发探测帧确认内核在不在，
//! 不再每秒刷屏占串口监视）。
//! 帧：magic "RBK1" + u32 小端长度 + payload +
//! u16 CRC16-CCITT。回行：RBK READY / RBK OK /
//! RBK OUT ... / RBK ERR ... / RBK DONE。

#![no_std]
#![no_main]
#![feature(asm_experimental_arch)]

mod vm;

use esp_hal::clock::CpuClock;
use esp_hal::main;
use esp_hal::uart::{Config as UartConfig, Uart, UartRx, UartTx};
use esp_hal::usb::usb_serial_jtag::{
    Config as UsbConfig, UsbSerialJtag, UsbSerialJtagRx, UsbSerialJtagTx,
};
use esp_hal::Blocking;
esp_bootloader_esp_idf::esp_app_desc!();

const MAX_PAYLOAD: usize = 16 * 1024;
/// 内核协议版本：host 探测帧查它，低于 host 期望值自动重烧。
/// 改内核行为（修 bug/加操作码）时递增，与 host
/// src/kernel.rs 的 KERNEL_VERSION 同步
const KERNEL_VERSION: u32 = 2;

/// UART0 寄存器直写（ROM 已配 115200）：esp_hal::init 之前
/// 和 panic 时都能出日志，定位卡在哪一步
fn raw_uart(line: &str) {
    const FIFO: *mut u32 = 0x6000_0000 as *mut u32;
    const STATUS: *const u32 = 0x6000_001C as *const u32;
    for &b in line.as_bytes().iter().chain(b"\n") {
        unsafe {
            // STATUS[23:16] = TX FIFO 已用字节数，满 120 等待
            while (core::ptr::read_volatile(STATUS) >> 16) & 0xFF >= 120 {
                core::hint::spin_loop();
            }
            core::ptr::write_volatile(FIFO, b as u32);
        }
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    raw_uart("RBK PANIC");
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

/// VM 输出口：只回发帧的那个串口
pub trait Out {
    fn write_all(&mut self, data: &[u8]);
    fn flush(&mut self);
}

#[derive(Clone, Copy, PartialEq)]
enum Chan {
    Uart,
    Usb,
}

/// 双串口链路：UART0（COM 口）+ USB Serial/JTAG（原生 USB 口）
struct Link {
    uart_rx: UartRx<'static, Blocking>,
    uart_tx: UartTx<'static, Blocking>,
    usb_rx: UsbSerialJtagRx<'static, Blocking>,
    usb_tx: UsbSerialJtagTx<'static, Blocking>,
}

impl Link {
    /// 非阻塞读一字节，无数据返回 None
    fn try_read(&mut self, chan: Chan) -> Option<u8> {
        let mut buf = [0u8; 1];
        match chan {
            Chan::Uart => {
                if self.uart_rx.read_ready()
                    && self.uart_rx.read(&mut buf) == Ok(1)
                {
                    Some(buf[0])
                } else {
                    None
                }
            }
            Chan::Usb => {
                if self.usb_rx.read_ready()
                    && self.usb_rx.read(&mut buf) == Ok(1)
                {
                    Some(buf[0])
                } else {
                    None
                }
            }
        }
    }

    /// 读一字节，2 秒超时返回 None（帧头锁定通道后读帧体
    /// 用）：半帧/丢字节时回帧头搜索，host 重发探测帧即可；
    /// 旧实现死等，host 重发多少帧都无人处理
    fn read_byte(&mut self, chan: Chan) -> Option<u8> {
        let start = esp_hal::time::Instant::now();
        loop {
            if let Some(b) = self.try_read(chan) {
                return Some(b);
            }
            if start.elapsed()
                > esp_hal::time::Duration::from_secs(2)
            {
                return None;
            }
            core::hint::spin_loop();
        }
    }

    fn write_all(&mut self, chan: Chan, mut data: &[u8]) {
        while !data.is_empty() {
            let r = match chan {
                Chan::Uart => self.uart_tx.write(data).map_err(|_| ()),
                Chan::Usb => self.usb_tx.write(data).map_err(|_| ()),
            };
            match r {
                Ok(n) if n > 0 => data = &data[n..],
                // 写失败/写 0 直接丢弃剩余数据，绝不自旋重试：
                // 原生 USB 口没接 host 时，第一次 READY 进 FIFO
                // 后 flush 超时，之后每次 write 立即返回 Timeout
                // 错误，旧代码 unwrap_or(0) 自旋死等，内核卡死
                // 在 reply_both 里永不轮询 RX——host 在 COM 口
                // 能见一次 READY，发帧却永远没 OK
                _ => break,
            }
        }
    }

    fn flush(&mut self, chan: Chan) {
        match chan {
            Chan::Uart => {
                let _ = self.uart_tx.flush();
            }
            Chan::Usb => {
                let _ = self.usb_tx.flush();
            }
        }
    }

    fn reply(&mut self, chan: Chan, line: &str) {
        self.write_all(chan, line.as_bytes());
        self.write_all(chan, b"\n");
        self.flush(chan);
    }

    fn reply_both(&mut self, line: &str) {
        self.reply(Chan::Uart, line);
        self.reply(Chan::Usb, line);
    }
}

/// 把 VM 的 OUT 输出绑到发帧的通道
struct ChanOut<'a> {
    link: &'a mut Link,
    chan: Chan,
}

impl Out for ChanOut<'_> {
    fn write_all(&mut self, data: &[u8]) {
        self.link.write_all(self.chan, data);
    }
    fn flush(&mut self) {
        self.link.flush(self.chan);
    }
}

#[main]
fn main() -> ! {
    raw_uart("RBK BOOT");
    let config = esp_hal::Config::default()
        .with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    raw_uart("RBK INIT");
    // UART0：GPIO43=TX / GPIO44=RX，115200 8N1（COM 口）
    let uart = Uart::new(
        peripherals.UART0,
        UartConfig::default().with_baudrate(115_200),
    )
    .expect("UART0 配置错误")
    .with_tx(peripherals.GPIO43)
    .with_rx(peripherals.GPIO44);
    let (uart_rx, uart_tx) = uart.split();
    raw_uart("RBK UART");
    // USB Serial/JTAG：GPIO20=D+ / GPIO19=D-（原生 USB 口）
    let usb = UsbSerialJtag::new(
        peripherals.USB_DEVICE,
        peripherals.GPIO20,
        peripherals.GPIO19,
        UsbConfig::default(),
    )
    .expect("USB Serial/JTAG 引脚错误");
    let (usb_rx, usb_tx) = usb.split();
    raw_uart("RBK USB");
    let mut link = Link { uart_rx, uart_tx, usb_rx, usb_tx };
    // VM 需要 LEDC/ADC1，串口已拆走，余下外设整体传入
    let rest = unsafe { esp_hal::peripherals::Peripherals::steal() };
    let mut vm = vm::Vm::new(rest);
    raw_uart("RBK VM");
    // READY 只启动发 3 次（间隔 500ms，烧录后 host 重连
    // 慢也大概率能撞见一次）；之后不再发，串口监视不刷屏。
    // host 确认内核靠发探测帧等 OK，不依赖 READY 心跳
    link.reply_both("RBK READY");
    let mut ready_sent = 1u8;
    let mut last_ready = esp_hal::time::Instant::now();
    static mut PAYLOAD: [u8; MAX_PAYLOAD] = [0u8; MAX_PAYLOAD];
    let payload = unsafe { &mut *core::ptr::addr_of_mut!(PAYLOAD) };
    loop {
        // 双口轮询等帧头，哪个口先凑齐 "RBK1" 就锁定哪个口
        let mut matched = [0usize; 2];
        let chan = loop {
            let mut got = false;
            for (i, c) in [Chan::Uart, Chan::Usb].into_iter().enumerate() {
                if let Some(b) = link.try_read(c) {
                    got = true;
                    if b == b"RBK1"[matched[i]] {
                        matched[i] += 1;
                        if matched[i] == 4 {
                            break;
                        }
                    } else {
                        matched[i] = if b == b'R' { 1 } else { 0 };
                    }
                }
            }
            if matched[0] == 4 {
                break Chan::Uart;
            }
            if matched[1] == 4 {
                break Chan::Usb;
            }
            if !got {
                // 启动 READY 补发：两口都无数据、距上次
                // 500ms 才发，发满 3 次为止；有数据在收
                // （哪怕是启动日志回显）就不打扰
                if ready_sent < 3
                    && last_ready.elapsed()
                        > esp_hal::time::Duration::from_millis(500)
                {
                    matched = [0, 0];
                    link.reply_both("RBK READY");
                    ready_sent += 1;
                    last_ready = esp_hal::time::Instant::now();
                }
                core::hint::spin_loop();
            }
        };
        // 已收到帧头：启动 READY 不再补发，避免程序
        // 执行完串口监视里又冒出 READY
        ready_sent = 3;
        let mut len_buf = [0u8; 4];
        let mut frame_ok = true;
        for i in 0..4 {
            match link.read_byte(chan) {
                Some(b) => len_buf[i] = b,
                None => { frame_ok = false; break; }
            }
        }
        if !frame_ok {
            // 半帧超时：回帧头搜索，不发 READY（host 重发
            // 探测帧/字节码帧即可确认）
            continue;
        }
        let len = u32::from_le_bytes(len_buf) as usize;
        if len == 0 || len > MAX_PAYLOAD {
            link.reply(chan, "RBK ERR 字节码长度不合法");
            continue;
        }
        for i in 0..len + 2 {
            let Some(b) = link.read_byte(chan) else {
                frame_ok = false;
                break;
            };
            if i < len {
                payload[i] = b;
            } else if i == len {
                len_buf[0] = b;
            } else {
                len_buf[1] = b;
            }
        }
        if !frame_ok {
            // 半帧超时：回帧头搜索，不发 READY（host 重发
            // 探测帧/字节码帧即可确认）
            continue;
        }
        let crc = u16::from_le_bytes([len_buf[0], len_buf[1]]);
        if crc16(&payload[..len]) != crc {
            link.reply(chan, "RBK ERR CRC 校验失败");
            continue;
        }
        link.reply(chan, "RBK OK");
        // 版本查询探测帧（0 变量槽 + 0xFF）：回版本行，
        // host 据此判断旧内核并自动重烧；旧内核不认
        // 0xFF 只回 OK/DONE 或 ERR，host 见不到版本行
        // 即判旧
        if payload[..len] == [0, 0, 0xFF] {
            let mut line = [0u8; 16];
            let text = b"RBK VER ";
            line[..text.len()].copy_from_slice(text);
            let mut n = KERNEL_VERSION;
            let mut digits = [0u8; 10];
            let mut d = 0;
            loop {
                digits[d] = b'0' + (n % 10) as u8;
                n /= 10; d += 1;
                if n == 0 { break; }
            }
            for i in 0..d {
                line[text.len() + i] = digits[d - 1 - i];
            }
            link.write_all(chan, &line[..text.len() + d]);
            link.reply(chan, "");
            link.reply(chan, "RBK DONE");
            continue;
        }
        let result = {
            let mut out = ChanOut { link: &mut link, chan };
            vm.run(&payload[..len], &mut out)
        };
        match result {
            Ok(()) => link.reply(chan, "RBK DONE"),
            Err(e) => {
                link.write_all(chan, b"RBK ERR ");
                link.reply(chan, e);
            }
        }
    }
}
