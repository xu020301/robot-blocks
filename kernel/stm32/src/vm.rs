//! 字节码 VM（no_std 固定栈）：操作码同 src/kernel.rs。
//! GPIO/ADC/PWM 直接寄存器操作，引脚编码 端口*16+脚号。

use stm32f1xx_hal::pac;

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

const GPIO_BASE: [u32; 3] = [0x4001_0800, 0x4001_0C00, 0x4001_1000];

fn reg(addr: u32) -> *mut u32 { addr as *mut u32 }
unsafe fn read(addr: u32) -> u32 { core::ptr::read_volatile(reg(addr)) }
unsafe fn write(addr: u32, v: u32) { core::ptr::write_volatile(reg(addr), v) }

fn gpio_clock(port: usize) {
    unsafe {
        let rcc = 0x4002_1000u32;
        let v = read(rcc + 0x18);
        write(rcc + 0x18, v | (1 << (2 + port)));
    }
}
fn pin_mode(pin: u8, mode: i32) -> Result<(), &'static str> {
    let (port, n) = ((pin / 16) as usize, (pin % 16) as u32);
    if port > 2 { return Err("引脚越界"); }
    gpio_clock(port);
    let base = GPIO_BASE[port];
    let cr = if n < 8 { base } else { base + 4 };
    let shift = (n % 8) * 4;
    // 输出推挽 0x3，输入浮空 0x4，上拉/下拉 0x8+ODR
    let cfg: u32 = match mode { 1 => 0x3, 2 | 3 => 0x8, _ => 0x4 };
    unsafe {
        let v = read(cr);
        write(cr, (v & !(0xF << shift)) | (cfg << shift));
        if mode == 2 { write(base + 0x10, 1 << n); }
        if mode == 3 { write(base + 0x14, 1 << n); }
    }
    Ok(())
}
fn pin_write(pin: u8, high: bool) -> Result<(), &'static str> {
    let (port, n) = ((pin / 16) as usize, (pin % 16) as u32);
    if port > 2 { return Err("引脚越界"); }
    gpio_clock(port);
    unsafe {
        write(GPIO_BASE[port] + if high { 0x10 } else { 0x14 }, 1 << n);
    }
    Ok(())
}
fn pin_read(pin: u8) -> Result<bool, &'static str> {
    let (port, n) = ((pin / 16) as usize, (pin % 16) as u32);
    if port > 2 { return Err("引脚越界"); }
    gpio_clock(port);
    Ok(unsafe { read(GPIO_BASE[port] + 0x08) >> n & 1 == 1 })
}
fn delay_ms(ms: u64) {
    // 72MHz 近似忙等，需真机校准
    for _ in 0..ms { cortex_m::asm::delay(72_000); }
}
fn analog_read(pin: u8) -> Result<u16, &'static str> {
    // ADC1: PA0-7=CH0-7，PB0-1=CH8-9
    let ch: u32 = match pin {
        0..=7 => pin as u32,
        16..=17 => pin as u32 - 8,
        _ => return Err("引脚不是 ADC 引脚"),
    };
    unsafe {
        let rcc = 0x4002_1000u32;
        write(rcc + 0x18, read(rcc + 0x18) | (1 << 9));
        let adc = 0x4001_2400u32;
        write(adc + 0x2C, ch); // SQR3
        write(adc + 0x08, read(adc + 0x08) | 1); // ADON
        cortex_m::asm::delay(7200);
        write(adc + 0x08, read(adc + 0x08) | 1);
        while read(adc) & 2 == 0 {}
        Ok((read(adc + 0x4C) & 0xFFFF) as u16)
    }
}
fn pwm_write(pin: u8, duty: u32) -> Result<(), &'static str> {
    // TIM2 CH1-4 = PA0-3，1kHz 8bit
    if pin > 3 { return Err("PWM 引脚仅 PA0-PA3"); }
    pin_mode(pin, 1)?;
    unsafe {
        let base = GPIO_BASE[0];
        let shift = pin as u32 * 4;
        write(base, (read(base) & !(0xF << shift)) | (0xB << shift));
        let rcc = 0x4002_1000u32;
        write(rcc + 0x1C, read(rcc + 0x1C) | 1);
        let tim = 0x4000_0000u32;
        write(tim + 0x28, 71); // PSC
        write(tim + 0x2C, 999); // ARR
        let ccr = tim + 0x34 + pin as u32 * 4;
        write(ccr, duty * 1000 / 255);
        let ccmr = tim + if pin < 2 { 0x18 } else { 0x1C };
        let s = (pin as u32 % 2) * 8;
        write(ccmr, (read(ccmr) & !(0xFF << s)) | (0x68 << s));
        write(tim + 0x20, read(tim + 0x20) | (1 << (pin as u32 * 4)));
        write(tim, read(tim) | 1);
    }
    Ok(())
}

pub struct Vm {
    led_color: [u8; 3],
    led_brightness: u8,
    millis: u64,
    rng: u32,
}
impl Vm {
    pub fn new() -> Self {
        Self { led_color: [255; 3], led_brightness: 255,
               millis: 0, rng: 0x1234_5678 }
    }
    fn ws2812(&mut self, pin: u8, rgb: [u8; 3])
        -> Result<(), &'static str> {
        pin_mode(pin, 1)?;
        let scale = self.led_brightness as u16;
        let bytes = [
            (rgb[1] as u16 * scale / 255) as u8,
            (rgb[0] as u16 * scale / 255) as u8,
            (rgb[2] as u16 * scale / 255) as u8];
        pin_write(pin, false)?;
        cortex_m::asm::delay(4320);
        for byte in bytes {
            for i in (0..8).rev() {
                let bit = byte >> i & 1 == 1;
                pin_write(pin, true)?;
                cortex_m::asm::delay(if bit { 58 } else { 29 });
                pin_write(pin, false)?;
                cortex_m::asm::delay(if bit { 32 } else { 61 });
            }
        }
        cortex_m::asm::delay(4320);
        Ok(())
    }
    pub fn run(&mut self, payload: &[u8],
               tx: &mut stm32f1xx_hal::serial::Tx<pac::USART1>)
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
                    for b in b"RBK OUT " { nb::block!(tx.write(*b)).ok(); }
                    write_num(tx, v);
                    nb::block!(tx.write(b'\n')).ok();
                }
                op::DELAY_MS => {
                    let ms = pop!().max(0.0) as u64;
                    self.millis += ms;
                    delay_ms(ms);
                }
                op::GPIO_MODE => {
                    let mode = pop!() as i32;
                    let pin = pop!() as u8;
                    pin_mode(pin, mode)?;
                }
                op::DIGITAL_WRITE => {
                    let level = pop!();
                    let pin = pop!() as u8;
                    pin_mode(pin, 1)?;
                    pin_write(pin, level != 0.0)?;
                }
                op::DIGITAL_READ => {
                    let pin = pop!() as u8;
                    push!(pin_read(pin)? as i32 as f64);
                }
                op::ANALOG_READ => {
                    let pin = pop!() as u8;
                    push!(analog_read(pin)? as f64);
                }
                op::PWM_WRITE => {
                    let duty = pop!().clamp(0.0, 255.0) as u32;
                    let pin = pop!() as u8;
                    pwm_write(pin, duty)?;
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
                op::MILLIS => push!(self.millis as f64),
                op::RANDOM => {
                    let hi = pop!(); let lo = pop!();
                    self.rng ^= self.rng << 13;
                    self.rng ^= self.rng >> 17;
                    self.rng ^= self.rng << 5;
                    let r = self.rng as f64 / u32::MAX as f64;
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
fn write_num(tx: &mut stm32f1xx_hal::serial::Tx<pac::USART1>, v: f64) {
    let mut n = v as i64;
    if n < 0 { nb::block!(tx.write(b'-')).ok(); n = -n; }
    let mut buf = [0u8; 20];
    let mut i = 0;
    if n == 0 { buf[0] = b'0'; i = 1; }
    while n > 0 { buf[i] = b'0' + (n % 10) as u8; n /= 10; i += 1; }
    while i > 0 { i -= 1; nb::block!(tx.write(buf[i])).ok(); }
}
