//! 字节码 VM（no_std 固定栈，esp-hal 裸机）：
//! 操作码同 src/kernel.rs。GPIO 用 Flex 动态引脚，
//! PWM 用 LEDC，模拟读 ADC1（GPIO1-10），LED 为
//! WS2812 位带。输出回发帧的串口（UART0 或 USB）。

use esp_hal::analog::adc::{Adc, AdcConfig, Attenuation};
use esp_hal::delay::Delay;
use esp_hal::gpio::{AnyPin, DriveMode, Flex, InputConfig, OutputConfig, Pull};
use esp_hal::ledc::channel::{self, ChannelIFace};
use esp_hal::ledc::timer::{self, TimerIFace};
use esp_hal::ledc::{LSGlobalClkSource, Ledc, LowSpeed};
use esp_hal::rng::Rng;
use esp_hal::time::{Instant, Rate};

mod op {
    pub const HALT: u8 = 0; pub const PUSH: u8 = 1;
    pub const LOAD: u8 = 2; pub const STORE: u8 = 3;
    pub const ADD: u8 = 4; pub const SUB: u8 = 5;
    pub const MUL: u8 = 6; pub const DIV: u8 = 7;
    pub const MOD: u8 = 8; pub const POW: u8 = 9;
    pub const NEG: u8 = 10; pub const EQ: u8 = 11;
    pub const NE: u8 = 12; pub const LT: u8 = 13;
    pub const LE: u8 = 14; pub const GT: u8 = 15;
    pub const GE: u8 = 16; pub const AND: u8 = 17;
    pub const OR: u8 = 18; pub const NOT: u8 = 19;
    pub const JMP: u8 = 20; pub const JZ: u8 = 21;
    pub const POP: u8 = 22; pub const OUT: u8 = 23;
    pub const DELAY_MS: u8 = 24; pub const GPIO_MODE: u8 = 25;
    pub const DIGITAL_WRITE: u8 = 26; pub const DIGITAL_READ: u8 = 27;
    pub const ANALOG_READ: u8 = 28; pub const PWM_WRITE: u8 = 29;
    pub const LED_COLOR: u8 = 30; pub const LED_BRIGHTNESS: u8 = 31;
    pub const LED_ON: u8 = 32; pub const LED_OFF: u8 = 33;
    pub const MILLIS: u8 = 34; pub const RANDOM: u8 = 35;
    pub const DUP: u8 = 36; pub const ABS: u8 = 37;
    pub const FLOOR: u8 = 38; pub const ROUND: u8 = 39;
}

pub struct Vm {
    pins: [Option<Flex<'static>>; 49],
    ledc_timer: timer::Timer<'static, LowSpeed>,
    adc1: Option<esp_hal::peripherals::ADC1<'static>>,
    delay: Delay,
    rng: Rng,
    led_color: [u8; 3],
    led_brightness: u8,
}
impl Vm {
    pub fn new(p: esp_hal::peripherals::Peripherals) -> Self {
        let mut ledc = Ledc::new(p.LEDC);
        ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
        let mut ledc_timer = ledc.timer::<LowSpeed>(timer::Number::Timer0);
        let _ = ledc_timer.configure(timer::config::Config {
            duty: timer::config::Duty::Duty8Bit,
            clock_source: timer::LSClockSource::APBClk,
            frequency: Rate::from_khz(5),
        });
        // Ledc 本体只需配置全局时钟，timer/channel 独立持有
        core::mem::forget(ledc);
        Self {
            pins: [const { None }; 49],
            ledc_timer,
            adc1: Some(p.ADC1),
            delay: Delay::new(),
            rng: Rng::new(),
            led_color: [255; 3],
            led_brightness: 255,
        }
    }
    fn flex(&mut self, pin: u8) -> Result<&mut Flex<'static>, &'static str> {
        if pin > 48 { return Err("引脚越界"); }
        if matches!(pin, 19 | 20 | 43 | 44) {
            return Err("引脚为串口保留");
        }
        if self.pins[pin as usize].is_none() {
            // SAFETY: 同一引脚只建一个 Flex 并缓存
            let any = unsafe { AnyPin::steal(pin) };
            self.pins[pin as usize] = Some(Flex::new(any));
        }
        Ok(self.pins[pin as usize].as_mut().unwrap())
    }
    fn pin_mode(&mut self, pin: u8, mode: i32) -> Result<(), &'static str> {
        let f = self.flex(pin)?;
        match mode {
            1 => { f.set_input_enable(false); f.set_output_enable(true); }
            2 => { f.set_output_enable(false); f.set_input_enable(true);
                   f.apply_input_config(&InputConfig::default().with_pull(Pull::Up)); }
            3 => { f.set_output_enable(false); f.set_input_enable(true);
                   f.apply_input_config(&InputConfig::default().with_pull(Pull::Down)); }
            _ => { f.set_output_enable(false); f.set_input_enable(true);
                   f.apply_input_config(&InputConfig::default().with_pull(Pull::None)); }
        }
        Ok(())
    }
    fn pin_write(&mut self, pin: u8, high: bool) -> Result<(), &'static str> {
        let f = self.flex(pin)?;
        if high { f.set_high(); } else { f.set_low(); }
        Ok(())
    }
    fn pin_read(&mut self, pin: u8) -> Result<bool, &'static str> {
        Ok(self.flex(pin)?.is_high())
    }
    fn analog_read(&mut self, pin: u8) -> Result<u16, &'static str> {
        // ADC1: GPIO1-10 = CH0-9
        let adc1 = self.adc1.take().ok_or("ADC 忙")?;
        let mut config = AdcConfig::new();
        macro_rules! read_pin {
            ($gpio:expr) => {{
                let mut p = config.enable_pin($gpio, Attenuation::_11dB);
                let v = Adc::new(adc1, config)
                    .and_then(|mut adc| adc.read_blocking(&mut p))
                    .map_err(|_| "ADC 读取失败");
                self.adc1 = Some(unsafe {
                    esp_hal::peripherals::ADC1::steal()
                });
                return v;
            }};
        }
        unsafe {
            match pin {
                1 => read_pin!(esp_hal::peripherals::GPIO1::steal()),
                2 => read_pin!(esp_hal::peripherals::GPIO2::steal()),
                3 => read_pin!(esp_hal::peripherals::GPIO3::steal()),
                4 => read_pin!(esp_hal::peripherals::GPIO4::steal()),
                5 => read_pin!(esp_hal::peripherals::GPIO5::steal()),
                6 => read_pin!(esp_hal::peripherals::GPIO6::steal()),
                7 => read_pin!(esp_hal::peripherals::GPIO7::steal()),
                8 => read_pin!(esp_hal::peripherals::GPIO8::steal()),
                9 => read_pin!(esp_hal::peripherals::GPIO9::steal()),
                10 => read_pin!(esp_hal::peripherals::GPIO10::steal()),
                _ => { self.adc1 = Some(adc1);
                       Err("引脚不是 ADC 引脚") }
            }
        }
    }
    fn pwm_write(&mut self, pin: u8, duty: u32) -> Result<(), &'static str> {
        if pin > 48 { return Err("引脚越界"); }
        if matches!(pin, 19 | 20 | 43 | 44) {
            return Err("引脚为串口保留");
        }
        self.pins[pin as usize] = None;
        // SAFETY: 引脚已从 Flex 缓存移除，LEDC 独占
        let any = unsafe { AnyPin::steal(pin) };
        let ledc = unsafe { esp_hal::peripherals::LEDC::steal() };
        let ledc = Ledc::new(ledc);
        let mut ch = ledc.channel(channel::Number::Channel0, any);
        core::mem::forget(ledc);
        ch.configure(channel::config::Config {
            timer: &self.ledc_timer,
            duty_pct: (duty * 100 / 255) as u8,
            drive_mode: DriveMode::PushPull,
        }).map_err(|_| "PWM 配置失败")?;
        // 硬件保持 PWM 输出，channel 不再持有
        // （其 timer 引用借自 self，存入字段生命周期不够）
        core::mem::forget(ch);
        Ok(())
    }
    fn ws2812(&mut self, pin: u8, rgb: [u8; 3])
        -> Result<(), &'static str> {
        self.pin_mode(pin, 1)?;
        let scale = self.led_brightness as u16;
        let bytes = [
            (rgb[1] as u16 * scale / 255) as u8,
            (rgb[0] as u16 * scale / 255) as u8,
            (rgb[2] as u16 * scale / 255) as u8];
        // esp-hal Delay::delay_nanos 按微秒向上取整（400ns→1µs），
        // 不能用于 WS2812 纳秒时序；改用 CPU 周期计数器
        // （CpuClock::max = 240MHz，1 周期 ≈ 4.17ns）。
        // 每 bit 周期 300（1.25µs）：0 码高 86（≈360ns），
        // 1 码高 182（≈760ns），含边沿调用开销落在规格内。
        let delay = self.delay;
        let f = self.flex(pin)?;
        f.apply_output_config(&OutputConfig::default());
        f.set_low();
        delay.delay_micros(300);
        for byte in bytes {
            for i in (0..8).rev() {
                let bit = byte >> i & 1 == 1;
                let start = ccount();
                f.set_high();
                wait_until(start.wrapping_add(if bit { 182 } else { 86 }));
                f.set_low();
                wait_until(start.wrapping_add(300));
            }
        }
        delay.delay_micros(300);
        Ok(())
    }
    pub fn run(&mut self, payload: &[u8],
               tx: &mut dyn crate::Out)
        -> Result<(), &'static str> {
        if payload.len() < 2 { return Err("字节码为空"); }
        let slots = u16::from_le_bytes([payload[0], payload[1]]) as usize;
        if slots > 256 { return Err("变量太多"); }
        let code = &payload[2..];
        let mut vars = [0.0f64; 256];
        let mut stack = [0.0f64; 128];
        let mut sp = 0usize;
        let mut pc = 0usize;
        let mut steps: u64 = 0;
        macro_rules! push { ($v:expr) => {{
            if sp >= 128 { return Err("栈溢出"); }
            stack[sp] = $v; sp += 1;
        }}}
        macro_rules! pop { () => {{
            if sp == 0 { return Err("栈下溢"); }
            sp -= 1; stack[sp]
        }}}
        while pc < code.len() {
            steps += 1;
            if steps > 100_000_000 { return Err("执行步数超限"); }
            let opcode = code[pc]; pc += 1;
            match opcode {
                op::HALT => return Ok(()),
                op::PUSH => {
                    let b = code.get(pc..pc + 8).ok_or("字节码截断")?;
                    push!(f64::from_le_bytes(b.try_into().unwrap()));
                    pc += 8;
                }
                op::LOAD => {
                    let s = read_u16(code, &mut pc)? as usize;
                    push!(*vars.get(s).ok_or("变量槽越界")?);
                }
                op::STORE => {
                    let s = read_u16(code, &mut pc)? as usize;
                    let v = pop!();
                    *vars.get_mut(s).ok_or("变量槽越界")? = v;
                }
                op::ADD => { let b = pop!(); let a = pop!(); push!(a + b); }
                op::SUB => { let b = pop!(); let a = pop!(); push!(a - b); }
                op::MUL => { let b = pop!(); let a = pop!(); push!(a * b); }
                op::DIV => { let b = pop!(); let a = pop!(); push!(a / b); }
                op::MOD => { let b = pop!(); let a = pop!(); push!(a % b); }
                op::POW => { let b = pop!(); let a = pop!();
                    push!(libm_pow(a, b)); }
                op::NEG => { let a = pop!(); push!(-a); }
                op::EQ => { let b = pop!(); let a = pop!();
                    push!((a == b) as i32 as f64); }
                op::NE => { let b = pop!(); let a = pop!();
                    push!((a != b) as i32 as f64); }
                op::LT => { let b = pop!(); let a = pop!();
                    push!((a < b) as i32 as f64); }
                op::LE => { let b = pop!(); let a = pop!();
                    push!((a <= b) as i32 as f64); }
                op::GT => { let b = pop!(); let a = pop!();
                    push!((a > b) as i32 as f64); }
                op::GE => { let b = pop!(); let a = pop!();
                    push!((a >= b) as i32 as f64); }
                op::AND => { let b = pop!(); let a = pop!();
                    push!((a != 0.0 && b != 0.0) as i32 as f64); }
                op::OR => { let b = pop!(); let a = pop!();
                    push!((a != 0.0 || b != 0.0) as i32 as f64); }
                op::NOT => { let a = pop!();
                    push!((a == 0.0) as i32 as f64); }
                op::JMP => { pc = read_u32(code, &mut pc)? as usize; }
                op::JZ => {
                    let t = read_u32(code, &mut pc)? as usize;
                    if pop!() == 0.0 { pc = t; }
                }
                op::POP => { pop!(); }
                op::DUP => { let v = stack[sp - 1]; push!(v); }
                op::OUT => {
                    let v = pop!();
                    tx.write_all(b"RBK OUT ");
                    write_num(tx, v);
                    tx.write_all(b"\n");
                    tx.flush();
                }
                op::DELAY_MS => {
                    let ms = pop!().max(0.0) as u64;
                    self.delay.delay_millis(ms.min(u32::MAX as u64) as u32);
                }
                op::GPIO_MODE => {
                    let mode = pop!() as i32;
                    let pin = pop!() as u8;
                    self.pin_mode(pin, mode)?;
                }
                op::DIGITAL_WRITE => {
                    let level = pop!();
                    let pin = pop!() as u8;
                    self.pin_mode(pin, 1)?;
                    self.pin_write(pin, level != 0.0)?;
                }
                op::DIGITAL_READ => {
                    let pin = pop!() as u8;
                    push!(self.pin_read(pin)? as i32 as f64);
                }
                op::ANALOG_READ => {
                    let pin = pop!() as u8;
                    push!(self.analog_read(pin)? as f64);
                }
                op::PWM_WRITE => {
                    let duty = pop!().clamp(0.0, 255.0) as u32;
                    let pin = pop!() as u8;
                    self.pwm_write(pin, duty)?;
                }
                op::LED_COLOR => {
                    let b = code.get(pc..pc + 4).ok_or("字节码截断")?;
                    let (pin, rgb) = (b[0], [b[1], b[2], b[3]]);
                    pc += 4;
                    self.led_color = rgb;
                    self.ws2812(pin, rgb)?;
                }
                op::LED_BRIGHTNESS => {
                    let v = pop!().clamp(0.0, 255.0) as u8;
                    let pin = pop!() as u8;
                    self.led_brightness = v;
                    let rgb = self.led_color;
                    self.ws2812(pin, rgb)?;
                }
                op::LED_ON => {
                    let pin = *code.get(pc).ok_or("字节码截断")?;
                    pc += 1;
                    let rgb = self.led_color;
                    self.ws2812(pin, rgb)?;
                }
                op::LED_OFF => {
                    let pin = *code.get(pc).ok_or("字节码截断")?;
                    pc += 1;
                    self.ws2812(pin, [0, 0, 0])?;
                }
                op::MILLIS => push!(Instant::now().duration_since_epoch().as_millis() as f64),
                op::RANDOM => {
                    let hi = pop!(); let lo = pop!();
                    let r = self.rng.random() as f64 / u32::MAX as f64;
                    push!(libm::floor(lo + r * (hi - lo + 1.0)).min(hi));
                }
                op::ABS => { let a = pop!(); push!(a.abs()); }
                op::FLOOR => { let a = pop!(); push!(libm::floor(a)); }
                op::ROUND => { let a = pop!(); push!(libm::round(a)); }
                _ => return Err("未知操作码"),
            }
        }
        Ok(())
    }
}
#[inline]
fn ccount() -> u32 {
    let x: u32;
    unsafe { core::arch::asm!("rsr.ccount {0}", out(reg) x, options(nostack)) };
    x
}
#[inline]
fn wait_until(deadline: u32) {
    while (ccount().wrapping_sub(deadline) as i32) < 0 {
        core::hint::spin_loop();
    }
}
fn read_u16(code: &[u8], pc: &mut usize) -> Result<u16, &'static str> {
    let b = code.get(*pc..*pc + 2).ok_or("字节码截断")?;
    *pc += 2;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}
fn read_u32(code: &[u8], pc: &mut usize) -> Result<u32, &'static str> {
    let b = code.get(*pc..*pc + 4).ok_or("字节码截断")?;
    *pc += 4;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
fn libm_pow(a: f64, b: f64) -> f64 {
    // 整数指数快速路径，其余近似（真机校准）
    if b == libm::trunc(b) && b.abs() < 64.0 {
        let mut r = 1.0;
        let mut n = b as i32;
        let mut base = a;
        if n < 0 { base = 1.0 / a; n = -n; }
        while n > 0 {
            if n & 1 == 1 { r *= base; }
            base *= base;
            n >>= 1;
        }
        r
    } else { a }
}
fn write_num(tx: &mut dyn crate::Out, v: f64) {
    let mut n = v as i64;
    if n < 0 { tx.write_all(b"-"); n = -n; }
    let mut buf = [0u8; 20];
    let mut i = 0;
    if n == 0 { buf[0] = b'0'; i = 1; }
    while n > 0 { buf[i] = b'0' + (n % 10) as u8; n /= 10; i += 1; }
    while i > 0 { i -= 1; tx.write_all(&buf[i..i + 1]); }
}
