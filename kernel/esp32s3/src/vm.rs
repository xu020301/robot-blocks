//! 字节码 VM：栈式 f64 解释器。
//! 操作码与软件端 src/kernel.rs 的 op 模块保持一致。

use esp_idf_hal::adc::attenuation::DB_11;
use esp_idf_hal::adc::oneshot::config::AdcChannelConfig;
use esp_idf_hal::adc::oneshot::{AdcChannelDriver, AdcDriver};
use esp_idf_hal::delay::FreeRtos;
use esp_idf_hal::gpio::{AnyIOPin, PinDriver, Pull};
use esp_idf_hal::ledc::{LedcDriver, LedcTimerDriver, Resolution};
use esp_idf_hal::peripherals::Peripherals;
use esp_idf_hal::prelude::*;
use std::collections::HashMap;
use std::time::Duration;

// 操作码（同 src/kernel.rs）
mod op {
    pub const HALT: u8 = 0;
    pub const PUSH: u8 = 1;
    pub const LOAD: u8 = 2;
    pub const STORE: u8 = 3;
    pub const ADD: u8 = 4;
    pub const SUB: u8 = 5;
    pub const MUL: u8 = 6;
    pub const DIV: u8 = 7;
    pub const MOD: u8 = 8;
    pub const POW: u8 = 9;
    pub const NEG: u8 = 10;
    pub const EQ: u8 = 11;
    pub const NE: u8 = 12;
    pub const LT: u8 = 13;
    pub const LE: u8 = 14;
    pub const GT: u8 = 15;
    pub const GE: u8 = 16;
    pub const AND: u8 = 17;
    pub const OR: u8 = 18;
    pub const NOT: u8 = 19;
    pub const JMP: u8 = 20;
    pub const JZ: u8 = 21;
    pub const POP: u8 = 22;
    pub const OUT: u8 = 23;
    pub const DELAY_MS: u8 = 24;
    pub const GPIO_MODE: u8 = 25;
    pub const DIGITAL_WRITE: u8 = 26;
    pub const DIGITAL_READ: u8 = 27;
    pub const ANALOG_READ: u8 = 28;
    pub const PWM_WRITE: u8 = 29;
    pub const LED_COLOR: u8 = 30;
    pub const LED_BRIGHTNESS: u8 = 31;
    pub const LED_ON: u8 = 32;
    pub const LED_OFF: u8 = 33;
    pub const MILLIS: u8 = 34;
    pub const RANDOM: u8 = 35;
    pub const DUP: u8 = 36;
    pub const ABS: u8 = 37;
    pub const FLOOR: u8 = 38;
    pub const ROUND: u8 = 39;
}

pub struct Vm {
    pins: HashMap<u8, PinDriver<'static, AnyIOPin, esp_idf_hal::gpio::InputOutput>>,
    led_pin: u8,
    led_color: [u8; 3],
    led_brightness: u8,
    start_us: i64,
}

impl Vm {
    pub fn new() -> Self {
        Self {
            pins: HashMap::new(),
            led_pin: 48,
            led_color: [255, 255, 255],
            led_brightness: 255,
            start_us: unsafe { esp_idf_sys::esp_timer_get_time() },
        }
    }

    fn pin(&mut self, n: u8)
        -> Result<&mut PinDriver<'static, AnyIOPin,
                   esp_idf_hal::gpio::InputOutput>, String> {
        if !self.pins.contains_key(&n) {
            // SAFETY: 引脚号来自字节码，同一引脚只建一次驱动；
            // Peripherals 只取一次，AnyIOPin 由引脚号构造
            let peripherals = unsafe { Peripherals::new() };
            let _ = peripherals;
            let pin = unsafe { AnyIOPin::new(n as i32) };
            let driver = PinDriver::input_output(pin)
                .map_err(|e| format!("引脚 {n} 初始化失败：{e}"))?;
            self.pins.insert(n, driver);
        }
        Ok(self.pins.get_mut(&n).unwrap())
    }

    fn ws2812(&mut self, pin: u8, rgb: [u8; 3]) -> Result<(), String> {
        // WS2812 单线时序位带：关中断忙等，近似时序需真机校准
        let scale = self.led_brightness as u16;
        let bytes = [
            (rgb[1] as u16 * scale / 255) as u8, // G
            (rgb[0] as u16 * scale / 255) as u8, // R
            (rgb[2] as u16 * scale / 255) as u8, // B
        ];
        let driver = self.pin(pin)?;
        driver.set_low().map_err(|e| e.to_string())?;
        FreeRtos::delay_us(60);
        for byte in bytes {
            for i in (0..8).rev() {
                let bit = byte >> i & 1 == 1;
                driver.set_high().map_err(|e| e.to_string())?;
                busy_wait_ns(if bit { 800 } else { 400 });
                driver.set_low().map_err(|e| e.to_string())?;
                busy_wait_ns(if bit { 450 } else { 850 });
            }
        }
        FreeRtos::delay_us(60);
        Ok(())
    }

    pub fn run(&mut self, payload: &[u8]) -> Result<(), String> {
        if payload.len() < 2 {
            return Err("字节码为空".into());
        }
        let slots = u16::from_le_bytes([payload[0], payload[1]]) as usize;
        let code = &payload[2..];
        let mut vars = vec![0.0f64; slots];
        let mut stack: Vec<f64> = Vec::new();
        let mut pc = 0usize;
        let mut steps: u64 = 0;
        let pop = |stack: &mut Vec<f64>| -> Result<f64, String> {
            stack.pop().ok_or_else(|| "栈下溢".to_string())
        };
        while pc < code.len() {
            steps += 1;
            if steps > 100_000_000 {
                return Err("执行步数超限".into());
            }
            let opcode = code[pc];
            pc += 1;
            match opcode {
                op::HALT => return Ok(()),
                op::PUSH => {
                    let b = code.get(pc..pc + 8)
                        .ok_or("字节码截断")?;
                    stack.push(f64::from_le_bytes(b.try_into().unwrap()));
                    pc += 8;
                }
                op::LOAD => {
                    let s = read_u16(code, &mut pc)?;
                    stack.push(*vars.get(s as usize)
                        .ok_or("变量槽越界")?);
                }
                op::STORE => {
                    let s = read_u16(code, &mut pc)? as usize;
                    let v = pop(&mut stack)?;
                    *vars.get_mut(s).ok_or("变量槽越界")? = v;
                }
                op::ADD => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push(a + b); }
                op::SUB => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push(a - b); }
                op::MUL => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push(a * b); }
                op::DIV => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push(a / b); }
                op::MOD => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push(a % b); }
                op::POW => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push(a.powf(b)); }
                op::NEG => { let a = pop(&mut stack)?; stack.push(-a); }
                op::EQ => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push((a == b) as i32 as f64); }
                op::NE => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push((a != b) as i32 as f64); }
                op::LT => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push((a < b) as i32 as f64); }
                op::LE => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push((a <= b) as i32 as f64); }
                op::GT => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push((a > b) as i32 as f64); }
                op::GE => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push((a >= b) as i32 as f64); }
                op::AND => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push((a != 0.0 && b != 0.0) as i32 as f64); }
                op::OR => { let b = pop(&mut stack)?; let a = pop(&mut stack)?; stack.push((a != 0.0 || b != 0.0) as i32 as f64); }
                op::NOT => { let a = pop(&mut stack)?; stack.push((a == 0.0) as i32 as f64); }
                op::JMP => { pc = read_u32(code, &mut pc)? as usize; }
                op::JZ => {
                    let target = read_u32(code, &mut pc)? as usize;
                    if pop(&mut stack)? == 0.0 { pc = target; }
                }
                op::POP => { pop(&mut stack)?; }
                op::DUP => {
                    let v = *stack.last().ok_or("栈下溢")?;
                    stack.push(v);
                }
                op::OUT => {
                    let v = pop(&mut stack)?;
                    if v == v.trunc() && v.abs() < 1e15 {
                        println!("RBK OUT {}", v as i64);
                    } else {
                        println!("RBK OUT {v}");
                    }
                }
                op::DELAY_MS => {
                    let ms = pop(&mut stack)?.max(0.0) as u64;
                    FreeRtos::delay(Duration::from_millis(ms));
                }
                op::GPIO_MODE => {
                    let mode = pop(&mut stack)? as i32;
                    let pin = pop(&mut stack)? as u8;
                    let driver = self.pin(pin)?;
                    match mode {
                        1 => driver.set_output()
                            .map_err(|e| e.to_string())?,
                        2 => {
                            driver.set_input()
                                .map_err(|e| e.to_string())?;
                            driver.set_pull(Pull::Up)
                                .map_err(|e| e.to_string())?;
                        }
                        3 => {
                            driver.set_input()
                                .map_err(|e| e.to_string())?;
                            driver.set_pull(Pull::Down)
                                .map_err(|e| e.to_string())?;
                        }
                        _ => driver.set_input()
                            .map_err(|e| e.to_string())?,
                    }
                }
                op::DIGITAL_WRITE => {
                    let level = pop(&mut stack)?;
                    let pin = pop(&mut stack)? as u8;
                    let driver = self.pin(pin)?;
                    if level != 0.0 {
                        driver.set_high().map_err(|e| e.to_string())?;
                    } else {
                        driver.set_low().map_err(|e| e.to_string())?;
                    }
                }
                op::DIGITAL_READ => {
                    let pin = pop(&mut stack)? as u8;
                    let level = self.pin(pin)?.is_high();
                    stack.push(level as i32 as f64);
                }
                op::ANALOG_READ => {
                    let pin = pop(&mut stack)? as u8;
                    stack.push(analog_read(pin)? as f64);
                }
                op::PWM_WRITE => {
                    let duty = pop(&mut stack)?.clamp(0.0, 255.0) as u32;
                    let pin = pop(&mut stack)? as u8;
                    pwm_write(pin, duty)?;
                }
                op::LED_COLOR => {
                    let b = code.get(pc..pc + 4).ok_or("字节码截断")?;
                    let (pin, rgb) = (b[0], [b[1], b[2], b[3]]);
                    pc += 4;
                    self.led_pin = pin;
                    self.led_color = rgb;
                    self.ws2812(pin, rgb)?;
                }
                op::LED_BRIGHTNESS => {
                    let v = pop(&mut stack)?.clamp(0.0, 255.0) as u8;
                    let pin = pop(&mut stack)? as u8;
                    self.led_pin = pin;
                    self.led_brightness = v;
                    let rgb = self.led_color;
                    self.ws2812(pin, rgb)?;
                }
                op::LED_ON => {
                    let pin = *code.get(pc).ok_or("字节码截断")?;
                    pc += 1;
                    self.led_pin = pin;
                    let rgb = self.led_color;
                    self.ws2812(pin, rgb)?;
                }
                op::LED_OFF => {
                    let pin = *code.get(pc).ok_or("字节码截断")?;
                    pc += 1;
                    self.ws2812(pin, [0, 0, 0])?;
                }
                op::MILLIS => {
                    let now = unsafe { esp_idf_sys::esp_timer_get_time() };
                    stack.push(((now - self.start_us) / 1000) as f64);
                }
                op::RANDOM => {
                    let hi = pop(&mut stack)?;
                    let lo = pop(&mut stack)?;
                    let r = unsafe { esp_idf_sys::esp_random() } as f64
                        / u32::MAX as f64;
                    stack.push((lo + r * (hi - lo + 1.0)).floor().min(hi));
                }
                op::ABS => { let a = pop(&mut stack)?; stack.push(a.abs()); }
                op::FLOOR => { let a = pop(&mut stack)?; stack.push(a.floor()); }
                op::ROUND => { let a = pop(&mut stack)?; stack.push(a.round()); }
                _ => return Err(format!("未知操作码 {opcode}")),
            }
        }
        Ok(())
    }
}

fn read_u16(code: &[u8], pc: &mut usize) -> Result<u16, String> {
    let b = code.get(*pc..*pc + 2).ok_or("字节码截断")?;
    *pc += 2;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}
fn read_u32(code: &[u8], pc: &mut usize) -> Result<u32, String> {
    let b = code.get(*pc..*pc + 4).ok_or("字节码截断")?;
    *pc += 4;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn busy_wait_ns(ns: u32) {
    let start = unsafe { esp_idf_sys::esp_timer_get_time() };
    let target = (ns as i64 + 999) / 1000;
    while unsafe { esp_idf_sys::esp_timer_get_time() } - start < target {}
}

fn analog_read(pin: u8) -> Result<u16, String> {
    // ADC1 通道按引脚号近似映射（S3: GPIO1-10 = ADC1_CH0-9）
    let peripherals = unsafe { Peripherals::new() };
    let adc = AdcDriver::new(peripherals.adc1)
        .map_err(|e| format!("ADC 初始化失败：{e}"))?;
    let config = AdcChannelConfig {
        attenuation: DB_11,
        ..Default::default()
    };
    // SAFETY: 引脚号来自字节码，仅作 ADC 通道读取
    let gpio = unsafe { AnyIOPin::new(pin as i32) };
    let mut channel = AdcChannelDriver::new(&adc, gpio, &config)
        .map_err(|e| format!("引脚 {pin} 不是 ADC 引脚：{e}"))?;
    channel.read().map_err(|e| format!("ADC 读取失败：{e}"))
}

fn pwm_write(pin: u8, duty: u32) -> Result<(), String> {
    let peripherals = unsafe { Peripherals::new() };
    let timer = LedcTimerDriver::new(
        peripherals.ledc.timer0,
        &esp_idf_hal::ledc::config::TimerConfig::new()
            .frequency(5.kHz().into())
            .resolution(Resolution::Bits8),
    ).map_err(|e| format!("PWM 定时器失败：{e}"))?;
    // SAFETY: 引脚号来自字节码
    let gpio = unsafe { AnyIOPin::new(pin as i32) };
    let mut driver = LedcDriver::new(
        peripherals.ledc.channel0, &timer, gpio)
        .map_err(|e| format!("引脚 {pin} PWM 失败：{e}"))?;
    driver.set_duty(duty).map_err(|e| e.to_string())
}
