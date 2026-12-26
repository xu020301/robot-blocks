//! Arduino 代码生成：积木 -> Arduino C++（PlatformIO 后端）。
//!
//! 与 MicroPython main.py 自上而下执行语义一致：程序开始链
//! （无帽子时全部顶层链按序）进 setup()，loop() 留空，
//! 自定义模块生成函数，变量是 double 全局量。29 个通用
//! 硬件积木映射到 Arduino API（pinMode/digitalWrite/Wire/
//! SPI 等）；通用模块（舵机 Servo/ESP32Servo、LED
//! NeoPixel、蜂鸣器 tone、电机 analogWrite、显示屏
//! Adafruit SSD1306+GFX、摇杆 analogRead/digitalRead、
//! WiFi 仅 ESP32）按积木引脚参数生成。板子没有的能力
//! （按板子目录的 platform/mcu 推导：AVR 下拉输入、
//! 非 ESP32 PWM 频率/ WiFi、多串口等）和不支持的积木
//! （列表/字典/自定义扩展/input/py_* 等）
//! 在下载前收集全部、一次性真报错点名，不生成注定编译
//! 不过或语义不对的代码装样子。

use crate::*;

/// Arduino 生成结果：代码 + 需要的 PlatformIO 库依赖
/// （lib_deps 只在真用到时非空，如 LED 颜色的 NeoPixel）
pub(crate) struct ArduinoProgram {
    pub(crate) code: String,
    pub(crate) lib_deps: Vec<String>,
}

/// 生成可直接交给 PlatformIO 编译的 Arduino 程序。
/// 不支持项全部收集后一次报错，错误里逐个点名。
pub(crate) fn arduino_program_for(canvas: &[Block],
                                  board: &'static PioBoardInfo)
    -> Result<ArduinoProgram, String> {
    let mut gen = ArduinoGen::new(board);
    gen.collect(canvas);
    // 先生成函数体与 setup 主体：生成过程才知道用到哪些
    // 库/辅助函数/变量，组装时再把头文件与声明补在前面
    let functions = gen.gen_modules(canvas);
    let main_body = gen.gen_main(canvas);
    if gen.use_display && gen.display_spi
        && gen.display_dc.is_empty() {
        gen.errors.push(
            "「屏幕设置」选了 SPI 但没有 DC/CS 引脚，请加屏幕接线积木填如 DC9 CS10 RES8"
                .into());
    }
    if !gen.errors.is_empty() {
        return Err(format!(
            "以下积木不能下载到 {}：{}",
            board.name,
            gen.errors.join("；")));
    }
    let mut out = String::new();
    out += &format!("// RobotBlocks Arduino 程序（{}）\n",
                    board.name);
    out += "#include <Arduino.h>\n";
    if gen.use_wire || (gen.use_display && !gen.display_spi) {
        out += "#include <Wire.h>\n";
    }
    if gen.use_spi || (gen.use_display && gen.display_spi) {
        out += "#include <SPI.h>\n";
    }
    if gen.use_neopixel {
        out += "#include <Adafruit_NeoPixel.h>\n";
    }
    if gen.use_servo {
        // ESP32 用 ESP32Servo，其余板用官方 Servo 库
        out += if board.is_esp32() {
            "#include <ESP32Servo.h>\n"
        } else {
            "#include <Servo.h>\n"
        };
    }
    if gen.use_display {
        out += "#include <Adafruit_GFX.h>\n";
        out += "#include <Adafruit_SSD1306.h>\n";
    }
    if gen.use_wifi {
        out += "#include <WiFi.h>\n";
    }
    out += "\n";
    // 舵机通用模块：按积木引脚各建一个 Servo 对象
    for pin in &gen.servo_pins {
        out += &format!("static Servo rb_servo_{pin};\n");
    }
    if gen.use_display {
        // SSD1306 协议/分辨率/地址或 SPI 引脚来自
        // 屏幕设置/接线积木，默认 I2C 128x64 0x3C
        if gen.display_spi {
            out += &format!(
                "static Adafruit_SSD1306 rb_display({}, {}, &SPI, {}, {}, {});\n",
                gen.display_w, gen.display_h,
                gen.display_dc, gen.display_res, gen.display_cs);
        } else {
            out += &format!(
                "static Adafruit_SSD1306 rb_display({}, {}, &Wire, -1);\n",
                gen.display_w, gen.display_h);
        }
    }
    if !gen.servo_pins.is_empty() || gen.use_display {
        out += "\n";
    }
    // LED 通用模块：按积木引脚各建一个 NeoPixel 对象，
    // 不指向具体板子，任何板子都能下载
    for pin in &gen.led_pins {
        out += &format!(
            "static Adafruit_NeoPixel rb_led_strip_{pin}(1, {pin}, NEO_GRB + NEO_KHZ800);\n");
        out += &format!(
            "static uint8_t rb_led_r_{pin} = 255, rb_led_g_{pin} = 255, rb_led_b_{pin} = 255;\n");
        out += &format!(
            "static void rb_led_show_{pin}() {{ rb_led_strip_{pin}.setPixelColor(0, rb_led_strip_{pin}.Color(rb_led_r_{pin}, rb_led_g_{pin}, rb_led_b_{pin})); rb_led_strip_{pin}.show(); }}\n");
    }
    if !gen.led_pins.is_empty() { out += "\n"; }
    for (orig, mapped) in &gen.vars {
        if orig == mapped {
            out += &format!("double {mapped} = 0;\n");
        } else {
            // 非 ASCII/保留名映射后在声明处注释原名，对得上积木
            let note: String = orig.chars()
                .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                .collect();
            out += &format!("double {mapped} = 0; // {note}\n");
        }
    }
    if !gen.vars.is_empty() {
        out += "\n";
    }
    out += &gen.helpers_code();
    out += &functions;
    out += "void setup() {\n";
    out += "  Serial.begin(115200);\n";
    for pin in &gen.led_pins {
        out += &format!("  rb_led_strip_{pin}.begin();\n");
        out += &format!("  rb_led_strip_{pin}.setBrightness(255);\n");
        out += &format!("  rb_led_strip_{pin}.clear();\n");
        out += &format!("  rb_led_strip_{pin}.show();\n");
    }
    for pin in &gen.servo_pins {
        out += &format!("  rb_servo_{pin}.attach({pin});\n");
    }
    if gen.use_display {
        if gen.display_spi {
            out += "  SPI.begin();\n";
            if gen.use_spi_helpers {
                out += "  rb_spi_started = true;\n";
            }
            out += "  rb_display.begin(SSD1306_SWITCHCAPVCC);\n";
        } else {
            out += "  Wire.begin();\n";
            out += &format!(
                "  rb_display.begin(SSD1306_SWITCHCAPVCC, 0x{:02X});\n",
                gen.display_addr);
        }
        out += "  rb_display.clearDisplay();\n";
        out += "  rb_display.display();\n";
    }
    if gen.use_random {
        out += "  randomSeed(micros());\n";
    }
    // 用了总线但没放初始化积木：按 MicroPython 驱动的
    // 自动初始化语义在 setup 里先开总线，不让读/写打到
    // 没初始化的 Wire/SPI/Serial1 上
    for bus in &gen.serial_buses_used {
        if *bus != 0 && !gen.serial_buses_init.contains(bus) {
            out += &format!("  Serial{bus}.begin(115200);\n");
        }
    }
    for bus in &gen.wire_buses_used {
        if !gen.wire_buses_init.contains(bus) {
            let wire = if *bus == 0 { "Wire" } else { "Wire1" };
            out += &format!("  {wire}.begin();\n");
            out += &format!("  {wire}.setClock(100000);\n");
        }
    }
    if gen.use_spi && !gen.spi_init_done {
        out += "  SPI.begin();\n";
        out += "  rb_spi_started = true;\n";
    }
    out += &main_body;
    out += "}\n\nvoid loop() {}\n";
    let mut lib_deps: Vec<String> = Vec::new();
    if gen.use_neopixel {
        lib_deps.push("adafruit/Adafruit NeoPixel".into());
    }
    if gen.use_servo {
        lib_deps.push(if board.is_esp32() {
            "madhephaestus/ESP32Servo".into()
        } else {
            "arduino-libraries/Servo".into()
        });
    }
    if gen.use_display {
        lib_deps.push("adafruit/Adafruit SSD1306".into());
        lib_deps.push("adafruit/Adafruit GFX Library".into());
    }
    Ok(ArduinoProgram { code: out, lib_deps })
}

/// 只取代码的便捷入口（测试/预览用）
pub(crate) fn arduino_code_for(canvas: &[Block],
                               board: &'static PioBoardInfo)
    -> Result<String, String> {
    arduino_program_for(canvas, board).map(|p| p.code)
}

struct ModuleInfo {
    name: String,          // 原名
    params: Vec<String>,   // 参数原名
}

struct ArduinoGen {
    board: &'static PioBoardInfo,
    errors: Vec<String>,
    vars: Vec<(String, String)>,        // (原名, C++ 名) 保序
    var_map: Vec<(String, String)>,     // 变量/参数原名 -> C++ 名
    func_map: Vec<(String, String)>,    // 模块原名 -> C++ 名
    modules: Vec<ModuleInfo>,
    name_counter: usize,
    repeat_counter: usize,
    loop_depth: usize,
    in_module: bool,
    use_wire: bool,
    use_spi: bool,
    spi_init_done: bool,
    use_random: bool,
    use_serial_read: bool,
    use_i2c_helpers: bool,
    use_spi_helpers: bool,
    use_timer: bool,
    use_irq: bool,
    use_neopixel: bool,
    led_pins: Vec<String>,
    use_servo: bool,
    servo_pins: Vec<String>,
    use_display: bool,
    display_spi: bool,
    display_w: u32,
    display_h: u32,
    display_addr: u32,
    display_dc: String,
    display_cs: String,
    display_res: String,
    display_config_seen: Option<String>,
    display_wiring_seen: Option<String>,
    use_wifi: bool,
    use_pwm: bool,
    irq_isrs: Vec<(String, String)>,    // (引脚代码, ISR 名)
    serial_buses_used: Vec<i64>,
    serial_buses_init: Vec<i64>,
    wire_buses_used: Vec<i64>,
    wire_buses_init: Vec<i64>,
}

impl ArduinoGen {
    fn new(board: &'static PioBoardInfo) -> Self {
        Self {
            board,
            errors: Vec::new(),
            vars: Vec::new(),
            var_map: Vec::new(),
            func_map: Vec::new(),
            modules: Vec::new(),
            name_counter: 0,
            repeat_counter: 0,
            loop_depth: 0,
            in_module: false,
            use_wire: false,
            use_spi: false,
            spi_init_done: false,
            use_random: false,
            use_serial_read: false,
            use_i2c_helpers: false,
            use_spi_helpers: false,
            use_timer: false,
            use_irq: false,
            use_neopixel: false,
            led_pins: Vec::new(),
            use_servo: false,
            servo_pins: Vec::new(),
            use_display: false,
            display_spi: false,
            display_w: 128,
            display_h: 64,
            display_addr: 0x3C,
            display_dc: String::new(),
            display_cs: String::new(),
            display_res: "-1".into(),
            display_config_seen: None,
            display_wiring_seen: None,
            use_wifi: false,
            use_pwm: false,
            irq_isrs: Vec::new(),
            serial_buses_used: Vec::new(),
            serial_buses_init: Vec::new(),
            wire_buses_used: Vec::new(),
            wire_buses_init: Vec::new(),
        }
    }

    fn err(&mut self, block: &Block, reason: impl Into<String>) {
        let label = if block.label.trim().is_empty() {
            block.prefix_label()
        } else {
            block.label.trim().to_string()
        };
        let msg = format!("「{label}」({}) {}", block.kind, reason.into());
        if !self.errors.contains(&msg) {
            self.errors.push(msg);
        }
    }

    fn unsupported(&mut self, block: &Block) {
        self.err(block, "Arduino 后端暂不支持，请删除或改用基础/硬件积木");
    }

    // ---------- 名字映射 ----------

    fn is_ascii_ident(name: &str) -> bool {
        let mut chars = name.chars();
        match chars.next() {
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
            _ => return false,
        }
        name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    }

    /// C++ 关键字与 Arduino 常用名：用户变量/模块撞上就映射，
    /// 不生成 double setup; 这类注定编译不过的声明
    fn is_reserved_name(name: &str) -> bool {
        // rb_ 前缀留给生成代码的辅助函数/计数器，用户同名映射走
        name.starts_with("rb_")
            || matches!(name,
            "setup" | "loop" | "main" | "Serial" | "Serial1" | "Serial2"
            | "Wire" | "Wire1" | "SPI" | "String" | "Stream" | "TwoWire"
            | "HIGH" | "LOW" | "INPUT" | "OUTPUT" | "INPUT_PULLUP"
            | "INPUT_PULLDOWN" | "LED_BUILTIN" | "PI" | "true" | "false"
            | "delay" | "delayMicroseconds" | "millis" | "micros"
            | "pinMode" | "digitalWrite" | "digitalRead" | "analogRead"
            | "analogWrite" | "random" | "randomSeed" | "abs" | "fabs"
            | "sqrt" | "pow" | "sin" | "cos" | "tan" | "floor" | "ceil"
            | "round" | "min" | "max" | "constrain" | "map" | "radians"
            | "degrees" | "attachInterrupt" | "detachInterrupt"
            | "digitalPinToInterrupt" | "class" | "struct" | "union"
            | "enum" | "template" | "typename" | "namespace" | "using"
            | "public" | "private" | "protected" | "virtual" | "friend"
            | "inline" | "static" | "const" | "volatile" | "extern"
            | "register" | "mutable" | "explicit" | "operator" | "this"
            | "new" | "delete" | "sizeof" | "typedef" | "void" | "bool"
            | "char" | "short" | "int" | "long" | "float" | "double"
            | "signed" | "unsigned" | "auto" | "return" | "if" | "else"
            | "for" | "while" | "do" | "switch" | "case" | "default"
            | "break" | "continue" | "goto" | "try" | "catch" | "throw"
            | "nullptr" | "constexpr" | "noexcept" | "override" | "final")
            || (name.len() == 2 && name.starts_with('A')
                && name[1..].chars().all(|c| c.is_ascii_digit()))
    }

    /// 变量/参数原名 -> C++ 名：ASCII 合法名原样保留，
    /// 非 ASCII（如中文）/保留名映射 rb_var_N
    fn map_var(&mut self, orig: &str) -> String {
        if let Some((_, mapped)) =
            self.var_map.iter().find(|(o, _)| o == orig) {
            return mapped.clone();
        }
        let mapped = if Self::is_ascii_ident(orig)
            && !Self::is_reserved_name(orig) {
            orig.to_string()
        } else {
            loop {
                self.name_counter += 1;
                let cand = format!("rb_var_{}", self.name_counter);
                if !self.var_map.iter().any(|(_, m)| *m == cand)
                    && !self.func_map.iter().any(|(_, m)| *m == cand) {
                    break cand;
                }
            }
        };
        self.var_map.push((orig.to_string(), mapped.clone()));
        mapped
    }

    /// 模块原名 -> C++ 函数名：规则同变量，映射用 rb_func_N
    fn map_func(&mut self, orig: &str) -> String {
        if let Some((_, mapped)) =
            self.func_map.iter().find(|(o, _)| o == orig) {
            return mapped.clone();
        }
        let mapped = if Self::is_ascii_ident(orig)
            && !Self::is_reserved_name(orig) {
            orig.to_string()
        } else {
            loop {
                self.name_counter += 1;
                let cand = format!("rb_func_{}", self.name_counter);
                if !self.var_map.iter().any(|(_, m)| *m == cand)
                    && !self.func_map.iter().any(|(_, m)| *m == cand) {
                    break cand;
                }
            }
        };
        self.func_map.push((orig.to_string(), mapped.clone()));
        mapped
    }

    fn declare_var(&mut self, orig: &str) {
        let mapped = self.map_var(orig);
        if !self.vars.iter().any(|(o, _)| o == orig) {
            self.vars.push((orig.to_string(), mapped));
        }
    }

    fn module_params(&self, name: &str) -> Option<Vec<String>> {
        self.modules.iter().find(|m| m.name == name)
            .map(|m| m.params.clone())
    }

    // ---------- 收集：模块定义与变量 ----------

    /// 主流程链：有程序开始帽子时只跑帽子链（与 Python
    /// 生成一致），模块定义后的语句链按原顺序进主流程
    fn main_chains<'a>(&self, canvas: &'a [Block]) -> Vec<&'a Block> {
        let has_hat = canvas.iter().any(|b| b.is_hat());
        let mut chains = Vec::new();
        for b in canvas {
            if b.kind == "module_def" {
                if let Some(next) = &b.next {
                    chains.push(next.as_ref());
                }
            } else if b.shape() != Shape::Expr
                && (!has_hat || b.is_hat()) {
                chains.push(b);
            }
        }
        chains
    }

    fn collect(&mut self, canvas: &[Block]) {
        for b in canvas {
            if b.kind == "module_def" {
                let name = b.var().to_string();
                if self.modules.iter().any(|m| m.name == name) {
                    self.err(b, format!(
                        "模块「{name}」重复定义，Arduino 里同名函数不能定义两次"));
                    continue;
                }
                let params: Vec<String> = split_args(&b.value)
                    .into_iter().map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty()).collect();
                for (i, p) in params.iter().enumerate() {
                    if params[..i].contains(p) {
                        self.err(b, format!(
                            "模块「{name}」参数「{p}」重复"));
                    }
                    self.map_var(p);
                }
                self.map_func(&name);
                self.modules.push(ModuleInfo { name, params });
            }
        }
        // 变量收集只看会生成的部分（模块体 + 主流程），
        // 没进程序的散链不声明、不报错，与 Python 生成一致
        let mut roots: Vec<&Block> = Vec::new();
        for b in canvas {
            if b.kind == "module_def" {
                if let Some(body) = &b.body {
                    roots.push(body.as_ref());
                }
            }
        }
        roots.extend(self.main_chains(canvas));
        for root in roots {
            self.collect_vars(root);
        }
        // 变量与模块同名：C++ 里变量和函数不能同名，提前点名
        let module_names: Vec<String> =
            self.modules.iter().map(|m| m.name.clone()).collect();
        for (orig, _) in self.vars.clone() {
            if module_names.contains(&orig) {
                self.errors.push(format!(
                    "变量与模块同名「{orig}」，请改掉其中一个名字"));
            }
        }
    }

    fn collect_vars(&mut self, block: &Block) {
        if matches!(block.kind.as_str(),
                    "var_set" | "var_change" | "var_get") {
            self.declare_var(block.var());
        }
        for child in [&block.next, &block.body, &block.body2,
                      &block.input, &block.input2] {
            if let Some(c) = child {
                self.collect_vars(c);
            }
        }
    }
}

impl ArduinoGen {
    // ---------- 辅助函数（按需生成） ----------

    fn helpers_code(&self) -> String {
        let mut out = String::new();
        if self.use_pwm {
            // ESP32 PWM 双分支：平台钉 core 2.x（ledc 旧 API），
            // 用户自装新版平台 core 3.x 走 analogWrite 新 API。
            // 旧版通道池 8 个按引脚分配复用，避免冲突
            out += "#if ESP_ARDUINO_VERSION >= ESP_ARDUINO_VERSION_VAL(3, 0, 0)\n";
            out += "static void rb_pwm_write(int pin, int duty) { analogWriteResolution(pin, 8); analogWrite(pin, constrain(duty, 0, 255)); }\n";
            out += "static void rb_pwm_frequency(int pin, uint32_t freq) { analogWriteFrequency(pin, freq); }\n";
            out += "#else\n";
            out += "static int rb_pwm_channels[64];\n";
            out += "static int rb_pwm_next_channel = 0;\n";
            out += "static bool rb_pwm_channels_ready = false;\n";
            out += "static int rb_pwm_channel_for(int pin, uint32_t freq) {\n";
            out += "  if (!rb_pwm_channels_ready) { for (int i = 0; i < 64; i++) rb_pwm_channels[i] = -1; rb_pwm_channels_ready = true; }\n";
            out += "  if (pin < 0 || pin >= 64) return -1;\n";
            out += "  if (rb_pwm_channels[pin] < 0) { rb_pwm_channels[pin] = rb_pwm_next_channel % 8; rb_pwm_next_channel++; ledcSetup(rb_pwm_channels[pin], freq, 8); ledcAttachPin(pin, rb_pwm_channels[pin]); }\n";
            out += "  return rb_pwm_channels[pin];\n}\n";
            out += "static void rb_pwm_write(int pin, int duty) { int ch = rb_pwm_channel_for(pin, 5000); if (ch >= 0) ledcWrite(ch, constrain(duty, 0, 255)); }\n";
            out += "static void rb_pwm_frequency(int pin, uint32_t freq) { int ch = rb_pwm_channel_for(pin, freq); if (ch >= 0) { ledcSetup(ch, freq, 8); ledcAttachPin(pin, ch); } }\n";
            out += "#endif\n\n";
        }
        if self.use_irq {
            out += "#if defined(ESP32)\n#define RB_ISR_ATTR IRAM_ATTR\n#else\n#define RB_ISR_ATTR\n#endif\n";
            out += "static volatile bool rb_irq_flags[64] = {};\n";
            for (pin, isr) in &self.irq_isrs {
                out += &format!(
                    "static void RB_ISR_ATTR {isr}() {{ rb_irq_flags[{pin}] = true; }}\n");
            }
            out += "static bool rb_irq_triggered(int pin) {\n  return pin >= 0 && pin < 64 && rb_irq_flags[pin];\n}\n";
            out += "static void rb_irq_clear(int pin) {\n  if (pin >= 0 && pin < 64) rb_irq_flags[pin] = false;\n}\n\n";
        }
        if self.use_timer {
            // 软件定时：记录起始时刻，read 返回已运行毫秒；
            // 周期只校验为正（与 MicroPython 驱动语义对齐，
            // 周期到时没有回调动作）
            out += "static unsigned long rb_timer_start_ms[8] = {};\n";
            out += "static bool rb_timer_running[8] = {};\n";
            out += "static void rb_timer_start(int id, double period_ms) {\n  if (id < 0 || id >= 8) return;\n  if (period_ms <= 0) { Serial.println(\"timer period must be positive\"); return; }\n  rb_timer_start_ms[id] = millis();\n  rb_timer_running[id] = true;\n}\n";
            out += "static void rb_timer_stop(int id) {\n  if (id >= 0 && id < 8) rb_timer_running[id] = false;\n}\n";
            out += "static double rb_timer_read(int id) {\n  if (id < 0 || id >= 8 || !rb_timer_running[id]) return 0;\n  return (double)(millis() - rb_timer_start_ms[id]);\n}\n\n";
        }
        if self.use_serial_read {
            out += "static String rb_serial_read(Stream &port) {\n  String text;\n  while (port.available() > 0) {\n    int c = port.read();\n    if (c < 0) break;\n    text += (char)c;\n  }\n  return text;\n}\n\n";
        }
        if self.use_i2c_helpers {
            out += "static void rb_i2c_write(TwoWire &wire, int address, int reg, int value) {\n  wire.beginTransmission((uint8_t)address);\n  wire.write((uint8_t)reg);\n  wire.write((uint8_t)value);\n  wire.endTransmission();\n}\n";
            out += "static int rb_i2c_read(TwoWire &wire, int address, int reg) {\n  wire.beginTransmission((uint8_t)address);\n  wire.write((uint8_t)reg);\n  if (wire.endTransmission(false) != 0) return -1;\n  if (wire.requestFrom((uint8_t)address, (uint8_t)1) < 1) return -1;\n  return wire.available() > 0 ? wire.read() : -1;\n}\n";
            out += "static int rb_i2c_scan(TwoWire &wire) {\n  int count = 0;\n  for (int address = 1; address < 127; address++) {\n    wire.beginTransmission((uint8_t)address);\n    if (wire.endTransmission() == 0) count++;\n  }\n  return count;\n}\n\n";
        }
        if self.use_spi_helpers {
            out += "static unsigned long rb_spi_frequency = 1000000;\n";
            out += "static bool rb_spi_started = false;\n";
            out += "static void rb_spi_begin_once() {\n  if (!rb_spi_started) { SPI.begin(); rb_spi_started = true; }\n}\n";
            out += "static int rb_spi_transfer(int value) {\n  rb_spi_begin_once();\n  SPI.beginTransaction(SPISettings(rb_spi_frequency, MSBFIRST, SPI_MODE0));\n  int received = SPI.transfer((uint8_t)value);\n  SPI.endTransaction();\n  return received;\n}\n";
            out += "static void rb_spi_write(int value) { rb_spi_transfer(value); }\n\n";
        }
        out
    }

    // ---------- 手填文本表达式 -> C++ ----------

    /// 参数槽手填的表达式文本（条件 A < 5、数值 速度 + 1 等）
    /// 逐词翻译：变量名映射、and/or/not/真/假换 C++ 写法、
    /// D13/GPIO21 换编号；空参数、未定义变量、不支持的写法
    /// 真报错点名，不生成 None 之类注定编译不过的代码。
    fn text_expr(&mut self, text: &str, block: &Block,
                 what: &str) -> String {
        let t = text.trim();
        if t.is_empty() || t == "None" {
            self.err(block, format!("{what}为空，先填参数再下载"));
            return "0".into();
        }
        if t.contains("**") || t.contains("//") || t.contains(":=")
            || t.contains(';') || t.contains('{') || t.contains('}')
            || t.contains('[') || t.contains(']') {
            self.err(block, format!(
                "{what}「{t}」含 Arduino 后端不支持的写法（幂/整除/列表/字典等）"));
            return "0".into();
        }
        let chars: Vec<char> = t.chars().collect();
        let mut out = String::new();
        let mut i = 0usize;
        let mut depth = 0i32;
        let mut last_was_operator = true; // 开头不能是二元运算符
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() {
                out.push(' ');
                i += 1;
                continue;
            }
            if c == '"' || c == '\'' {
                // 字符串字面量统一成 C++ 双引号
                let quote = c;
                i += 1;
                let mut lit = String::from("\"");
                let mut closed = false;
                while i < chars.len() {
                    let ch = chars[i];
                    i += 1;
                    if ch == quote {
                        closed = true;
                        break;
                    }
                    if ch == '\\' && i < chars.len() {
                        lit.push('\\');
                        lit.push(chars[i]);
                        i += 1;
                    } else if ch == '"' {
                        lit.push_str("\\\"");
                    } else {
                        lit.push(ch);
                    }
                }
                if !closed {
                    self.err(block, format!("{what}「{t}」字符串没有闭合"));
                    return "0".into();
                }
                lit.push('"');
                out += &lit;
                last_was_operator = false;
                continue;
            }
            if c.is_ascii_digit()
                || (c == '.' && chars.get(i + 1)
                    .map(|n| n.is_ascii_digit()).unwrap_or(false)) {
                let start = i;
                if c == '0' && matches!(chars.get(i + 1),
                                        Some('x') | Some('X')
                                        | Some('b') | Some('B')) {
                    i += 2;
                    while i < chars.len()
                        && (chars[i].is_ascii_alphanumeric()
                            || chars[i] == '_') {
                        i += 1;
                    }
                } else if c == '0' && matches!(chars.get(i + 1),
                                               Some('o') | Some('O')) {
                    // C++ 没有 0o 八进制，换算成十进制
                    i += 2;
                    let oct_start = i;
                    while i < chars.len()
                        && (chars[i].is_ascii_digit() || chars[i] == '_') {
                        i += 1;
                    }
                    let oct: String = chars[oct_start..i].iter()
                        .filter(|ch| **ch != '_').collect();
                    match i64::from_str_radix(&oct, 8) {
                        Ok(v) => out += &v.to_string(),
                        Err(_) => {
                            self.err(block, format!(
                                "{what}「{t}」数字写法不合法"));
                            return "0".into();
                        }
                    }
                    last_was_operator = false;
                    continue;
                } else {
                    while i < chars.len()
                        && (chars[i].is_ascii_digit() || chars[i] == '_'
                            || chars[i] == '.'
                            || ((chars[i] == 'e' || chars[i] == 'E')
                                && chars.get(i + 1).map(|n| {
                                    n.is_ascii_digit()
                                        || *n == '+' || *n == '-'
                                }).unwrap_or(false))
                            || ((chars[i] == '+' || chars[i] == '-')
                                && i > start
                                && matches!(chars[i - 1], 'e' | 'E'))) {
                        i += 1;
                    }
                }
                let num: String = chars[start..i].iter()
                    .filter(|ch| **ch != '_').collect();
                if py_number_value(&num).is_none() {
                    self.err(block, format!(
                        "{what}「{t}」数字「{num}」不合法"));
                    return "0".into();
                }
                out += &num;
                last_was_operator = false;
                continue;
            }
            if c.is_alphabetic() || c == '_' {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let next_non_space = chars[i..].iter()
                    .find(|ch| !ch.is_whitespace()).copied();
                let is_call = next_non_space == Some('(');
                match word.as_str() {
                    "and" => { out += "&&"; last_was_operator = true; }
                    "or" => { out += "||"; last_was_operator = true; }
                    "not" => { out.push('!'); last_was_operator = true; }
                    "True" | "真" => {
                        out += "true"; last_was_operator = false;
                    }
                    "False" | "假" => {
                        out += "false"; last_was_operator = false;
                    }
                    "None" => {
                        self.err(block, format!("{what}为空值，先填参数再下载"));
                        return "0".into();
                    }
                    _ => {
                        if let Some(mapped) = self.var_map.iter()
                            .find(|(o, _)| *o == word)
                            .map(|(_, m)| m.clone()) {
                            out += &mapped;
                        } else if is_call
                            && self.modules.iter()
                                .any(|m| m.name == word) {
                            let mapped = self.map_func(&word);
                            out += &mapped;
                        } else if let Some(pin) =
                            Self::pin_word_number(&word) {
                            out += &pin;
                        } else if matches!(word.as_str(),
                            "HIGH" | "LOW" | "INPUT" | "OUTPUT"
                            | "INPUT_PULLUP" | "INPUT_PULLDOWN"
                            | "LED_BUILTIN" | "PI" | "HALF_PI" | "TWO_PI"
                            | "A0" | "A1" | "A2" | "A3" | "A4" | "A5"
                            | "A6" | "A7") && !is_call {
                            out += &word;
                        } else if is_call && matches!(word.as_str(),
                            "abs" | "fabs" | "sqrt" | "pow" | "sin"
                            | "cos" | "tan" | "asin" | "acos" | "atan"
                            | "atan2" | "exp" | "log" | "log10" | "floor"
                            | "ceil" | "round" | "min" | "max"
                            | "constrain" | "map" | "radians" | "degrees"
                            | "sq" | "millis" | "micros" | "delay") {
                            out += &word;
                        } else if is_call {
                            self.err(block, format!(
                                "{what}调用了未定义的模块/函数「{word}」"));
                            return "0".into();
                        } else {
                            self.err(block, format!(
                                "{what}用了未定义的变量「{word}」，先用变量积木给它赋值"));
                            return "0".into();
                        }
                        last_was_operator = false;
                    }
                }
                continue;
            }
            // 运算符/括号
            let two: String = chars[i..].iter().take(2).collect();
            if matches!(two.as_str(),
                        "==" | "!=" | "<=" | ">=" | "&&" | "||"
                        | "<<" | ">>") {
                out += &two;
                i += 2;
                last_was_operator = true;
                continue;
            }
            match c {
                '(' => {
                    depth += 1;
                    out.push(c);
                    i += 1;
                    last_was_operator = true;
                }
                ')' => {
                    depth -= 1;
                    if depth < 0 {
                        self.err(block, format!("{what}「{t}」括号不配对"));
                        return "0".into();
                    }
                    out.push(c);
                    i += 1;
                    last_was_operator = false;
                }
                ',' => {
                    out.push(c);
                    i += 1;
                    last_was_operator = true;
                }
                '=' => {
                    // 条件里单等号按相等理解（学生常这样写）
                    out += "==";
                    i += 1;
                    last_was_operator = true;
                }
                '+' | '-' | '*' | '/' | '%' | '<' | '>' | '&' | '|'
                | '^' | '!' | '~' => {
                    out.push(c);
                    i += 1;
                    last_was_operator = !matches!(c, '!' | '~');
                }
                '.' => {
                    self.err(block, format!(
                        "{what}「{t}」含属性/方法写法，Arduino 后端不支持"));
                    return "0".into();
                }
                _ => {
                    self.err(block, format!(
                        "{what}「{t}」含不支持的字符「{c}」"));
                    return "0".into();
                }
            }
        }
        if depth != 0 {
            self.err(block, format!("{what}「{t}」括号不配对"));
            return "0".into();
        }
        if last_was_operator {
            self.err(block, format!("{what}「{t}」不完整，运算符后面缺数值"));
            return "0".into();
        }
        out.trim().to_string()
    }

    /// D13/GPIO21 这类引脚词换编号；A0 保留 Arduino 常量
    fn pin_word_number(word: &str) -> Option<String> {
        for prefix in ["GPIO", "gpio", "D", "d"] {
            if let Some(rest) = word.strip_prefix(prefix) {
                if !rest.is_empty()
                    && rest.chars().all(|c| c.is_ascii_digit()) {
                    return Some(rest.trim_start_matches('0')
                        .to_string().if_empty_zero());
                }
            }
        }
        None
    }

    /// 语句参数槽：嵌入表达式优先，否则手填文本翻译
    fn param_expr(&mut self, block: &Block, what: &str) -> String {
        match &block.input {
            Some(e) => self.gen_expr(e),
            None => {
                let v = block.value.clone();
                self.text_expr(&v, block, what)
            }
        }
    }

    fn note_lines(&self, block: &Block, indent: usize) -> String {
        // 记事本注释写在本积木上方（// 注释），嵌入表达式的
        // 注释一并写到宿主上方，与 Python 生成位置一致
        let pad = "  ".repeat(indent);
        let mut out = String::new();
        let mut notes: Vec<&Block> = vec![block];
        if let Some(e) = &block.input {
            notes.push(e);
        }
        if let Some(e) = &block.input2 {
            notes.push(e);
        }
        for b in notes {
            if b.has_note() {
                for line in b.note.trim().lines() {
                    let line = line.trim();
                    if line.is_empty() {
                        out += &format!("{pad}//\n");
                    } else {
                        out += &format!("{pad}// {line}\n");
                    }
                }
            }
        }
        out
    }
}

/// 小工具：引脚编号去前导零后为空（D0）时补 0
trait IfEmptyZero {
    fn if_empty_zero(self) -> String;
}
impl IfEmptyZero for String {
    fn if_empty_zero(self) -> String {
        if self.is_empty() { "0".into() } else { self }
    }
}

/// 硬件参数一项：手填文本（带类型码）或嵌入表达式块
enum HwArg<'a> {
    Text(String, char),
    Expr(&'a Block, char),
}

impl ArduinoGen {
    // ---------- 表达式生成 ----------

    fn gen_expr(&mut self, block: &Block) -> String {
        if block.hw_spec().is_some() {
            return self.gen_hw_expr(block);
        }
        if ext_block_def(&block.kind).is_some() {
            return self.gen_ext_expr(block);
        }
        if block.kind.starts_with("ext_") {
            // 已删除/未导入的扩展积木真报错点名
            self.unsupported(block);
            return "0".into();
        }
        match block.kind.as_str() {
            "hw_pin" => {
                let v = block.value.clone();
                self.pin_text_code(&v, block)
            }
            "math_number" => {
                let v = block.value.trim();
                if v.is_empty() {
                    self.err(block, "数字为空，先填数值再下载");
                    "0".into()
                } else if py_number_value(v).is_some() {
                    // 0o 八进制 C++ 没有，交给文本翻译换算
                    let v = v.to_string();
                    self.text_expr(&v, block, "数字")
                } else {
                    self.err(block, format!("数字「{v}」不合法"));
                    "0".into()
                }
            }
            "var_get" => self.map_var(block.var()),
            "logic_true" => "true".into(),
            "logic_false" => "false".into(),
            "logic_bool" => {
                if block.value.trim() == "假" {
                    "false".into()
                } else {
                    "true".into()
                }
            }
            "text" => Self::cpp_string(&block.value),
            _ if block.is_unary_expr() => self.gen_unary_expr(block),
            _ if block.is_binary_expr() => self.gen_binary_expr(block),
            _ => {
                self.unsupported(block);
                "0".into()
            }
        }
    }

    fn cpp_string(text: &str) -> String {
        let mut out = String::from("\"");
        for c in text.chars() {
            match c {
                '"' => out += "\\\"",
                '\\' => out += "\\\\",
                '\n' => out += "\\n",
                '\r' => out += "\\r",
                '\t' => out += "\\t",
                _ => out.push(c),
            }
        }
        out.push('"');
        out
    }

    fn unary_inner(&mut self, block: &Block) -> String {
        match &block.input {
            Some(e) => self.gen_expr(e),
            None => {
                let v = block.left_text.clone();
                self.text_expr(&v, block, "参数")
            }
        }
    }

    fn gen_unary_expr(&mut self, block: &Block) -> String {
        match block.kind.as_str() {
            "logic_not" => {
                let inner = self.unary_inner(block);
                format!("(!({inner}))")
            }
            "math_abs" => {
                let inner = self.unary_inner(block);
                format!("fabs({inner})")
            }
            "math_floor" => {
                let inner = self.unary_inner(block);
                format!("floor({inner})")
            }
            "math_round" => {
                let inner = self.unary_inner(block);
                format!("round({inner})")
            }
            "math_func" => {
                let inner = self.unary_inner(block);
                // 三角函数角度制，与 Scratch/MicroPython 一致
                match block.value.trim() {
                    "绝对值" => format!("fabs({inner})"),
                    "向下取整" | "取整" => format!("floor({inner})"),
                    "向上取整" => format!("ceil({inner})"),
                    "四舍五入" => format!("round({inner})"),
                    "平方根" => format!("sqrt({inner})"),
                    "正弦" => format!("sin(radians({inner}))"),
                    "余弦" => format!("cos(radians({inner}))"),
                    "正切" => format!("tan(radians({inner}))"),
                    "自然对数" => format!("log({inner})"),
                    "常用对数" => format!("log10({inner})"),
                    other => {
                        self.err(block, format!(
                            "数学函数「{other}」Arduino 后端不支持"));
                        "0".into()
                    }
                }
            }
            "module_call_expr" => {
                let args = self.module_call_args(block, true);
                self.module_call_code(block, args)
            }
            _ => {
                self.unsupported(block);
                // 仍走一遍内层，收集里面其它不支持项
                let _ = self.unary_inner(block);
                "0".into()
            }
        }
    }

    fn binary_side(&mut self, block: &Block, left: bool) -> String {
        let (input, text) = if left {
            (&block.input, &block.left_text)
        } else {
            (&block.input2, &block.right_text)
        };
        match input {
            Some(e) => self.gen_expr(e),
            None => {
                let v = text.clone();
                self.text_expr(&v, block, "参数")
            }
        }
    }

    fn gen_binary_expr(&mut self, block: &Block) -> String {
        let l = self.binary_side(block, true);
        let r = self.binary_side(block, false);
        match block.kind.as_str() {
            "compare" => {
                let op = block.cmp_op();
                if matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=") {
                    format!("({l} {op} {r})")
                } else if op == "=" {
                    format!("({l} == {r})")
                } else {
                    self.err(block, format!("比较运算符「{op}」不合法"));
                    "0".into()
                }
            }
            "logic_and" => format!("(({l}) && ({r}))"),
            "logic_or" => format!("(({l}) || ({r}))"),
            "logic_op" => {
                if block.value.trim() == "或" {
                    format!("(({l}) || ({r}))")
                } else {
                    format!("(({l}) && ({r}))")
                }
            }
            "math_add" => format!("({l} + {r})"),
            "math_sub" => format!("({l} - {r})"),
            "math_mul" => format!("({l} * {r})"),
            "math_div" => format!("({l} / {r})"),
            "math_mod" => format!("fmod({l}, {r})"),
            "math_arith" => match block.value.trim() {
                "+" => format!("({l} + {r})"),
                "-" => format!("({l} - {r})"),
                "*" => format!("({l} * {r})"),
                "/" => format!("({l} / {r})"),
                "%" => format!("fmod({l}, {r})"),
                "**" => format!("pow({l}, {r})"),
                "//" => format!("floor(({l}) / ({r}))"),
                "&" => format!("((long)({l}) & (long)({r}))"),
                "|" => format!("((long)({l}) | (long)({r}))"),
                "^" => format!("((long)({l}) ^ (long)({r}))"),
                "<<" => format!("((long)({l}) << (long)({r}))"),
                ">>" => format!("((long)({l}) >> (long)({r}))"),
                other => {
                    self.err(block, format!("运算符「{other}」不合法"));
                    "0".into()
                }
            },
            "random" => {
                self.use_random = true;
                // Arduino random 上限不含，+1 与 randint 含上限对齐
                format!("(double)random((long)({l}), (long)({r}) + 1)")
            }
            "text_join" => format!("(String({l}) + String({r}))"),
            _ => {
                self.unsupported(block);
                "0".into()
            }
        }
    }

    /// 模块调用实参：嵌入表达式一个，或槽里逗号分隔的文本
    fn module_call_args(&mut self, block: &Block,
                        expr_form: bool) -> Vec<String> {
        if let Some(e) = &block.input {
            return vec![self.gen_expr(e)];
        }
        let text = if expr_form {
            block.left_text.trim().to_string()
        } else {
            block.value.trim().to_string()
        };
        if text.is_empty() {
            return Vec::new();
        }
        split_args(&text).into_iter()
            .map(|a| self.text_expr(&a, block, "模块参数"))
            .collect()
    }

    fn module_call_code(&mut self, block: &Block,
                        args: Vec<String>) -> String {
        let name = block.var().to_string();
        match self.module_params(&name) {
            Some(params) => {
                if params.len() != args.len() {
                    self.err(block, format!(
                        "模块「{name}」需要 {} 个参数，实际给了 {} 个",
                        params.len(), args.len()));
                }
                let mapped = self.map_func(&name);
                format!("{mapped}({})", args.join(", "))
            }
            None => {
                self.err(block, format!(
                    "调用了未定义的模块「{name}」，先放定义积木"));
                "0".into()
            }
        }
    }

    // ---------- 硬件参数读取（与 hw_code 同一布局） ----------

    /// 参数各占一槽：双槽=左槽+右槽（右槽可嵌入表达式，
    /// i2c_write 右槽是地址/寄存器/值三段逗号文本），单槽
    /// 语句=右槽，表达式=左槽，SPI 传输=双槽表达式左+右。
    /// 旧存档逗号参数（左槽空、右槽含逗号）仍兼容拆分。
    /// 与 codegen 的 hw_code / 试运行 hw_eval 读法一致，
    /// 不另发明一套导致读错值。
    fn hw_args<'a>(&mut self, block: &'a Block)
        -> Option<Vec<HwArg<'a>>> {
        let (_, spec) = block.hw_spec()?;
        let codes: Vec<char> = spec.chars().collect();
        let mut raw: Vec<HwArg<'a>> = Vec::new();
        if spec.is_empty() {
            if block.input.is_some() {
                self.err(block, "这个积木不带参数，槽里嵌的表达式用不上");
            }
            return Some(raw);
        }
        if block.is_two_slot() {
            if block.left_text.trim().is_empty()
                && block.input.is_none() && block.value.contains(',') {
                for (i, v) in split_args(&block.value)
                    .into_iter().enumerate() {
                    raw.push(HwArg::Text(
                        v, codes.get(i).copied().unwrap_or('n')));
                }
            } else {
                raw.push(HwArg::Text(block.left_text.clone(), codes[0]));
                match &block.input {
                    Some(e) => raw.push(HwArg::Expr(
                        e, codes.get(1).copied().unwrap_or('n'))),
                    None if spec.len() > 2 => {
                        for (i, v) in split_args(&block.value)
                            .into_iter().enumerate() {
                            raw.push(HwArg::Text(
                                v, codes.get(i + 1).copied()
                                    .unwrap_or('n')));
                        }
                    }
                    None => raw.push(HwArg::Text(
                        block.value.clone(),
                        codes.get(1).copied().unwrap_or('n'))),
                }
            }
        } else if block.is_binary_expr() {
            raw.push(match &block.input {
                Some(e) => HwArg::Expr(e, codes[0]),
                None => HwArg::Text(block.left_text.clone(), codes[0]),
            });
            raw.push(match &block.input2 {
                Some(e) => HwArg::Expr(
                    e, codes.get(1).copied().unwrap_or('n')),
                None => HwArg::Text(
                    if block.right_text.trim().is_empty() {
                        block.value.clone()
                    } else {
                        block.right_text.clone()
                    },
                    codes.get(1).copied().unwrap_or('n')),
            });
        } else if block.shape() == Shape::Expr {
            match &block.input {
                Some(e) if spec.len() == 1 => {
                    raw.push(HwArg::Expr(e, codes[0]));
                }
                Some(_) => {
                    self.err(block,
                        "参数槽里嵌的表达式给不出全部参数，请逐个填写");
                    return None;
                }
                None => {
                    for (i, v) in split_args(&block.left_text)
                        .into_iter().enumerate() {
                        raw.push(HwArg::Text(
                            v, codes.get(i).copied().unwrap_or('n')));
                    }
                }
            }
        } else {
            match &block.input {
                Some(e) if spec.len() == 1 => {
                    raw.push(HwArg::Expr(e, codes[0]));
                }
                Some(_) => {
                    self.err(block,
                        "参数槽里嵌的表达式给不出全部参数，请逐个填写");
                    return None;
                }
                None => {
                    for (i, v) in split_args(&block.value)
                        .into_iter().enumerate() {
                        raw.push(HwArg::Text(
                            v, codes.get(i).copied().unwrap_or('n')));
                    }
                }
            }
        }
        if raw.len() != spec.len() {
            self.err(block, format!(
                "参数应为 {} 个，实际 {} 个", spec.len(), raw.len()));
            return None;
        }
        for arg in &raw {
            if let HwArg::Text(t, _) = arg {
                if t.trim().is_empty() {
                    self.err(block, "参数为空，先填参数再下载");
                    return None;
                }
            }
        }
        Some(raw)
    }

    /// 参数的固定整数值（总线号/定时器编号/中断引脚要
    /// 编译期知道）：手填数字或数字积木才有，其它为 None
    fn arg_literal(&self, arg: &HwArg) -> Option<i64> {
        match arg {
            HwArg::Text(t, _) => {
                let t = t.trim();
                if let Some(n) = Block::hw_pin_number(t) {
                    return Some(n);
                }
                if let Some(pin) = Self::pin_word_number(t) {
                    return pin.parse::<i64>().ok();
                }
                py_number_value(t)
                    .filter(|v| v.fract() == 0.0 && v.abs() < 1e9)
                    .map(|v| v as i64)
            }
            HwArg::Expr(e, _) if e.kind == "math_number" => {
                py_number_value(e.value.trim())
                    .filter(|v| v.fract() == 0.0 && v.abs() < 1e9)
                    .map(|v| v as i64)
            }
            HwArg::Expr(e, _) if e.kind == "hw_pin" => {
                Block::hw_pin_number(e.value.trim())
                    .or_else(|| Self::pin_word_number(e.value.trim())
                        .and_then(|p| p.parse::<i64>().ok()))
            }
            _ => None,
        }
    }

    /// 引脚文本 -> C++ 引脚代码：D13->13、A0 保留 A0、
    /// GPIO21->21、纯数字原样、自定义标识符（PA5/
    /// LED_BUILTIN）原样、变量名映射
    fn pin_text_code(&mut self, text: &str, block: &Block) -> String {
        let t = text.trim()
            .trim_matches(|c| c == '"' || c == '\'');
        if t.is_empty() {
            self.err(block, "引脚为空，先选引脚再下载");
            return "0".into();
        }
        if Block::hw_pin_number(t).is_some() {
            if t.starts_with('A') || t.starts_with('a') {
                return t.to_uppercase();
            }
            return Block::hw_pin_number(t).unwrap().to_string();
        }
        if let Some(pin) = Self::pin_word_number(t) {
            return pin;
        }
        if py_number_value(t).is_some() {
            return t.to_string();
        }
        if let Some(mapped) = self.var_map.iter()
            .find(|(o, _)| o == t).map(|(_, m)| m.clone()) {
            return mapped;
        }
        // 板上命名（全大写/带数字下划线）原样交给 Arduino
        // 变体头文件解释；混合大小写无数字的是变量引用，
        // 没定义就真报错，不生成注定编译不过的名字
        if Self::is_ascii_ident(t)
            && Block::hw_custom_pin(t).as_deref() == Some(t) {
            return t.to_string();
        }
        if Self::is_ascii_ident(t) || t.chars()
            .all(|c| c.is_alphanumeric() || c == '_') {
            self.err(block, format!(
                "引脚「{t}」不是板上命名，也不是已定义的变量"));
            return "0".into();
        }
        self.err(block, format!(
            "引脚命名「{t}」Arduino 后端不支持，改用 D13/A0/GPIO21/数字编号"));
        "0".into()
    }

    /// 一个硬件参数 -> C++ 代码（按类型码转换）
    fn hw_arg_code(&mut self, arg: &HwArg, block: &Block) -> String {
        match arg {
            HwArg::Expr(e, code) => {
                let inner = self.gen_expr(e);
                match *code {
                    'm' | 'g' => {
                        self.err(block,
                            "模式/触发方式只能在下拉里选，不能嵌表达式");
                        inner
                    }
                    'l' => format!("(({inner}) ? HIGH : LOW)"),
                    _ => inner,
                }
            }
            HwArg::Text(t, code) => {
                let t = t.trim().to_string();
                match *code {
                    'p' => self.pin_text_code(&t, block),
                    'm' => match Block::hw_normalize_mode(&t) {
                        Some("input") => "INPUT".into(),
                        Some("output") => "OUTPUT".into(),
                        Some("input_pullup") => "INPUT_PULLUP".into(),
                        Some("input_pulldown") => {
                            if self.board.supports_pulldown() {
                                "INPUT_PULLDOWN".into()
                            } else {
                                self.err(block, format!(
                                    "{} 不支持下拉输入，改用上拉输入或外接下拉电阻",
                                    self.board.name));
                                "INPUT".into()
                            }
                        }
                        _ => {
                            self.err(block, format!(
                                "引脚模式「{t}」不合法，须为 输入/输出/上拉输入/下拉输入"));
                            "INPUT".into()
                        }
                    },
                    'g' => match Block::hw_normalize_trigger(&t) {
                        Some("rising") => "RISING".into(),
                        Some("falling") => "FALLING".into(),
                        Some("both") => "CHANGE".into(),
                        Some("high") => {
                            if !self.board.is_atmega328() {
                                "HIGH".into()
                            } else {
                                self.err(block, format!(
                                    "{} 不支持高电平中断触发，改用上升沿/下降沿/双边沿/低电平",
                                    self.board.name));
                                "RISING".into()
                            }
                        }
                        Some("low") => "LOW".into(),
                        _ => {
                            self.err(block, format!(
                                "中断触发「{t}」不合法，须为 上升沿/下降沿/双边沿/高电平/低电平"));
                            "RISING".into()
                        }
                    },
                    'l' => match Block::hw_normalize_level(&t) {
                        Some(v) if v != 0.0 => "HIGH".into(),
                        Some(_) => "LOW".into(),
                        None => {
                            let expr = self.text_expr(&t, block, "电平");
                            format!("(({expr}) ? HIGH : LOW)")
                        }
                    },
                    't' => {
                        // 串口发送数据：裸文本按字符串发（hello），
                        // 数字/变量/表达式按值发
                        if (t.starts_with('"') && t.ends_with('"'))
                            || (t.starts_with('\'') && t.ends_with('\'')) {
                            let inner = &t[1..t.len() - 1];
                            Self::cpp_string(inner)
                        } else if py_number_value(&t).is_some() {
                            t.clone()
                        } else if self.var_map.iter()
                            .any(|(o, _)| *o == t) {
                            self.map_var(&t)
                        } else if t.contains(['+', '-', '*', '/', '%',
                                               '(', '<', '>', '=']) {
                            self.text_expr(&t, block, "发送数据")
                        } else {
                            Self::cpp_string(&t)
                        }
                    }
                    _ => self.text_expr(&t, block, "参数"),
                }
            }
        }
    }
}

impl ArduinoGen {
    // ---------- 硬件积木 -> Arduino API ----------

    /// 串口对象名：总线 0 是 Serial；已知有 Serial1/2 的
    /// 平台（ESP32/STM32/Pico 等）生成 Serial1/Serial2，
    /// 其余非 0 真报错点名
    fn serial_object(&mut self, arg: &HwArg,
                     block: &Block) -> Option<String> {
        let Some(bus) = self.arg_literal(arg) else {
            self.err(block, "串口号须为固定数字（下拉里选）");
            return None;
        };
        let obj = match bus {
            0 => "Serial".to_string(),
            1 | 2 if self.board.serial_bus_ok(bus) =>
                format!("Serial{bus}"),
            _ => {
                self.err(block, format!(
                    "{} 没有串口 {bus}，{}",
                    self.board.name,
                    if self.board.serial_bus_ok(1) {
                        "可用串口 0/1/2"
                    } else {
                        "只有串口 0"
                    }));
                return None;
            }
        };
        if !self.serial_buses_used.contains(&bus) {
            self.serial_buses_used.push(bus);
        }
        Some(obj)
    }

    /// I2C 对象名：总线 0 是 Wire；ESP32 还有 Wire1，
    /// 其余平台保守报错点名
    fn wire_object(&mut self, arg: &HwArg,
                   block: &Block) -> Option<String> {
        let Some(bus) = self.arg_literal(arg) else {
            self.err(block, "I2C 总线号须为固定数字（下拉里选）");
            return None;
        };
        let obj = match bus {
            0 => "Wire".to_string(),
            1 if self.board.wire_bus_ok(1) => "Wire1".to_string(),
            _ => {
                self.err(block, format!(
                    "{} 没有 I2C 总线 {bus}，{}",
                    self.board.name,
                    if self.board.wire_bus_ok(1) {
                        "可用总线 0/1"
                    } else {
                        "只有总线 0"
                    }));
                return None;
            }
        };
        self.use_wire = true;
        if !self.wire_buses_used.contains(&bus) {
            self.wire_buses_used.push(bus);
        }
        Some(obj)
    }

    /// SPI 只有一路默认总线（引脚由板子变体决定）
    fn spi_bus_ok(&mut self, arg: &HwArg, block: &Block) -> bool {
        match self.arg_literal(arg) {
            Some(0) => {
                self.use_spi = true;
                self.use_spi_helpers = true;
                true
            }
            Some(bus) => {
                self.err(block, format!(
                    "{} 的 Arduino 后端只支持 SPI 总线 0，没有总线 {bus}",
                    self.board.name));
                false
            }
            None => {
                self.err(block, "SPI 总线号须为固定数字（下拉里选）");
                false
            }
        }
    }

    fn gen_hw_expr(&mut self, block: &Block) -> String {
        let Some(args) = self.hw_args(block) else {
            return "0".into();
        };
        match block.kind.as_str() {
            "hw_digital_read" => {
                let pin = self.hw_arg_code(&args[0], block);
                format!("(digitalRead({pin}) == HIGH)")
            }
            "hw_analog_read" => {
                let pin = self.hw_arg_code(&args[0], block);
                format!("analogRead({pin})")
            }
            "hw_serial_available" => {
                match self.serial_object(&args[0], block) {
                    Some(obj) => format!("{obj}.available()"),
                    None => "0".into(),
                }
            }
            "hw_serial_read" => {
                self.use_serial_read = true;
                match self.serial_object(&args[0], block) {
                    Some(obj) => format!("rb_serial_read({obj})"),
                    None => "String(\"\")".into(),
                }
            }
            "hw_i2c_read" => {
                self.use_i2c_helpers = true;
                let addr = self.hw_arg_code(&args[1], block);
                let reg = self.hw_arg_code(&args[2], block);
                match self.wire_object(&args[0], block) {
                    Some(wire) =>
                        format!("rb_i2c_read({wire}, {addr}, {reg})"),
                    None => "0".into(),
                }
            }
            "hw_i2c_scan" => {
                self.use_i2c_helpers = true;
                match self.wire_object(&args[0], block) {
                    Some(wire) => format!("rb_i2c_scan({wire})"),
                    None => "0".into(),
                }
            }
            "hw_spi_transfer" => {
                let value = self.hw_arg_code(&args[1], block);
                if self.spi_bus_ok(&args[0], block) {
                    format!("rb_spi_transfer({value})")
                } else {
                    "0".into()
                }
            }
            "hw_interrupt_triggered" => {
                self.use_irq = true;
                let pin = self.hw_arg_code(&args[0], block);
                format!("rb_irq_triggered({pin})")
            }
            "hw_timer_read" => {
                self.use_timer = true;
                let id = self.hw_arg_code(&args[0], block);
                format!("rb_timer_read({id})")
            }
            "hw_millis" => "(double)millis()".into(),
            "hw_micros" => "(double)micros()".into(),
            _ => {
                self.unsupported(block);
                "0".into()
            }
        }
    }

    /// 硬件语句积木生成一行（或几行）C++，带缩进与分号
    fn gen_hw_stmt(&mut self, block: &Block,
                   indent: usize) -> String {
        let pad = "  ".repeat(indent);
        let Some(args) = self.hw_args(block) else {
            return String::new();
        };
        let line = |text: String| format!("{pad}{text};\n");
        match block.kind.as_str() {
            "hw_pin_mode" => {
                let pin = self.hw_arg_code(&args[0], block);
                let mode = self.hw_arg_code(&args[1], block);
                line(format!("pinMode({pin}, {mode})"))
            }
            "hw_digital_write" => {
                let pin = self.hw_arg_code(&args[0], block);
                let level = self.hw_arg_code(&args[1], block);
                line(format!("digitalWrite({pin}, {level})"))
            }
            "hw_pin_toggle" => {
                let pin = self.hw_arg_code(&args[0], block);
                line(format!(
                    "digitalWrite({pin}, digitalRead({pin}) == HIGH ? LOW : HIGH)"))
            }
            "hw_pwm_write" => {
                let pin = self.hw_arg_code(&args[0], block);
                let duty = self.hw_arg_code(&args[1], block);
                // 占空比 0-255 语义两块板一致：钳到范围，
                // ESP32-S3 先把该引脚分辨率设为 8 位再写
                if self.board.is_esp32() {
                    self.use_pwm = true;
                    line(format!(
                        "rb_pwm_write({pin}, constrain((int)({duty}), 0, 255))"))
                } else {
                    line(format!(
                        "analogWrite({pin}, constrain((int)({duty}), 0, 255))"))
                }
            }
            "hw_pwm_frequency" => {
                let pin = self.hw_arg_code(&args[0], block);
                let freq = self.hw_arg_code(&args[1], block);
                if self.board.supports_pwm_frequency() {
                    self.use_pwm = true;
                    line(format!(
                        "rb_pwm_frequency({pin}, (uint32_t)({freq}))"))
                } else {
                    self.err(block, format!(
                        "{} 不支持 PWM 频率设置（频率由定时器固定），请删除这块或换支持的开发板",
                        self.board.name));
                    String::new()
                }
            }
            "hw_serial_init" => {
                let baud = self.hw_arg_code(&args[1], block);
                match self.serial_object(&args[0], block) {
                    Some(obj) => {
                        if let Some(bus) = self.arg_literal(&args[0]) {
                            if !self.serial_buses_init.contains(&bus) {
                                self.serial_buses_init.push(bus);
                            }
                        }
                        line(format!("{obj}.begin({baud})"))
                    }
                    None => String::new(),
                }
            }
            "hw_serial_write" => {
                let data = self.hw_arg_code(&args[1], block);
                match self.serial_object(&args[0], block) {
                    Some(obj) => line(format!("{obj}.print({data})")),
                    None => String::new(),
                }
            }
            "hw_i2c_init" => {
                let freq = self.hw_arg_code(&args[1], block);
                match self.wire_object(&args[0], block) {
                    Some(wire) => {
                        if let Some(bus) = self.arg_literal(&args[0]) {
                            if !self.wire_buses_init.contains(&bus) {
                                self.wire_buses_init.push(bus);
                            }
                        }
                        format!("{pad}{wire}.begin();\n\
                                 {pad}{wire}.setClock({freq});\n")
                    }
                    None => String::new(),
                }
            }
            "hw_i2c_write" => {
                self.use_i2c_helpers = true;
                let addr = self.hw_arg_code(&args[1], block);
                let reg = self.hw_arg_code(&args[2], block);
                let value = self.hw_arg_code(&args[3], block);
                match self.wire_object(&args[0], block) {
                    Some(wire) => line(format!(
                        "rb_i2c_write({wire}, {addr}, {reg}, {value})")),
                    None => String::new(),
                }
            }
            "hw_spi_init" => {
                let freq = self.hw_arg_code(&args[1], block);
                if self.spi_bus_ok(&args[0], block) {
                    self.spi_init_done = true;
                    format!("{pad}SPI.begin();\n\
                             {pad}rb_spi_started = true;\n\
                             {pad}rb_spi_frequency = (unsigned long)({freq});\n")
                } else {
                    String::new()
                }
            }
            "hw_spi_write" => {
                let value = self.hw_arg_code(&args[1], block);
                if self.spi_bus_ok(&args[0], block) {
                    line(format!("rb_spi_write({value})"))
                } else {
                    String::new()
                }
            }
            "hw_delay_ms" => {
                let ms = self.hw_arg_code(&args[0], block);
                let ms = if block.delay_is_seconds() {
                    format!("({ms}) * 1000")
                } else { ms };
                line(format!(
                    "delay((unsigned long)max(0.0, (double)({ms})))"))
            }
            "hw_delay_us" => {
                let us = self.hw_arg_code(&args[0], block);
                line(format!(
                    "delayMicroseconds((unsigned int)max(0.0, (double)({us})))"))
            }
            "hw_interrupt_enable" => {
                self.use_irq = true;
                let trigger = self.hw_arg_code(&args[1], block);
                // 中断服务函数按引脚在编译期生成，引脚须固定；
                // ATmega328 外部中断只有 D2/D3，其它引脚
                // attach 了也不会触发，必须提前点名而不是装成功
                let Some(pin_num) = self.arg_literal(&args[0]) else {
                    self.err(block,
                        "中断引脚须为固定引脚（下拉里选 D2/D3 等），不能用变量");
                    return String::new();
                };
                if self.board.is_atmega328()
                    && !matches!(pin_num, 2 | 3) {
                    self.err(block, format!(
                        "{} 只有 D2/D3 能做外部中断，引脚 {pin_num} 不行",
                        self.board.name));
                    return String::new();
                }
                if !(0..64).contains(&pin_num) {
                    self.err(block, format!(
                        "中断引脚 {pin_num} 超出支持范围"));
                    return String::new();
                }
                let pin = pin_num.to_string();
                let isr = format!("rb_isr_{pin_num}");
                if !self.irq_isrs.iter().any(|(p, _)| *p == pin) {
                    self.irq_isrs.push((pin.clone(), isr.clone()));
                }
                format!("{pad}rb_irq_flags[{pin}] = false;\n\
                         {pad}attachInterrupt(digitalPinToInterrupt({pin}), {isr}, {trigger});\n")
            }
            "hw_interrupt_disable" => {
                let pin = self.hw_arg_code(&args[0], block);
                line(format!(
                    "detachInterrupt(digitalPinToInterrupt({pin}))"))
            }
            "hw_interrupt_clear" => {
                self.use_irq = true;
                let pin = self.hw_arg_code(&args[0], block);
                line(format!("rb_irq_clear({pin})"))
            }
            "hw_timer_start" => {
                self.use_timer = true;
                let id = self.hw_arg_code(&args[0], block);
                let period = self.hw_arg_code(&args[1], block);
                line(format!("rb_timer_start({id}, {period})"))
            }
            "hw_timer_stop" => {
                self.use_timer = true;
                let id = self.hw_arg_code(&args[0], block);
                line(format!("rb_timer_stop({id})"))
            }
            _ => {
                self.unsupported(block);
                String::new()
            }
        }
    }
}

impl ArduinoGen {
    // ---------- 语句生成 ----------

    fn gen_chain(&mut self, block: &Block, indent: usize) -> String {
        let mut out = self.gen_stmt(block, indent);
        if let Some(next) = &block.next {
            out += &self.gen_chain(next, indent);
        }
        out
    }

    fn gen_body(&mut self, body: &Option<Box<Block>>,
                indent: usize) -> String {
        match body {
            Some(b) => self.gen_chain(b, indent),
            None => String::new(),
        }
    }

    /// 否则分支：body2 头部是否则如果时生成 else if 链，
    /// 与 Python 的 elif 链语义一致
    fn gen_else(&mut self, block: &Block, indent: usize) -> String {
        let pad = "  ".repeat(indent);
        match &block.body2 {
            Some(b) if b.kind == "elif" => {
                let mut out = self.note_lines(b, indent);
                let cond = self.param_expr(b, "条件");
                out += &format!("{pad}}} else if ({cond}) {{\n");
                out += &self.gen_body(&b.body, indent + 1);
                out += &self.gen_else(b, indent);
                if let Some(next) = &b.next {
                    // 与 Python 生成一致：elif 后挂的链在
                    // 整个如果否则之后按序执行
                    out += &self.gen_chain(next, indent);
                }
                out
            }
            Some(b) => {
                format!("{pad}}} else {{\n")
                    + &self.gen_chain(b, indent + 1)
            }
            None => format!("{pad}}} else {{\n"),
        }
    }

    fn gen_stmt(&mut self, block: &Block, indent: usize) -> String {
        let pad = "  ".repeat(indent);
        let mut out = self.note_lines(block, indent);
        if block.hw_spec().is_some() {
            if block.shape() == Shape::Expr {
                // 读数积木单独放语句链：生成表达式语句丢弃结果
                let expr = self.gen_hw_expr(block);
                out += &format!("{pad}(void)({expr});\n");
            } else {
                out += &self.gen_hw_stmt(block, indent);
            }
            return out;
        }
        if ext_block_def(&block.kind).is_some() {
            out += &self.gen_ext_stmt(block, indent);
            return out;
        }
        if block.kind.starts_with("ext_") {
            // 已删除/未导入的扩展积木真报错点名
            self.unsupported(block);
            return out;
        }
        match block.kind.as_str() {
            "program_start" => {
                if indent != 1 || self.in_module {
                    self.err(block, "程序开始只能放在最外层作入口");
                }
            }
            "repeat" => {
                let count = self.param_expr(block, "重复次数");
                self.repeat_counter += 1;
                let n = self.repeat_counter;
                // 次数先存下来只算一次，与 Python range 一致；
                // 计数器名 rb_i_N 不与用户变量冲突
                out += &format!(
                    "{pad}for (long rb_i_{n} = 0, rb_n_{n} = (long)({count}); rb_i_{n} < rb_n_{n}; rb_i_{n}++) {{\n");
                self.loop_depth += 1;
                out += &self.gen_body(&block.body, indent + 1);
                self.loop_depth -= 1;
                out += &format!("{pad}}}\n");
            }
            "while" | "repeat_until" => {
                // 重复执行直到【条件】：条件为真时停
                let cond = self.param_expr(block, "条件");
                out += &format!("{pad}while (!({cond})) {{\n");
                self.loop_depth += 1;
                out += &self.gen_body(&block.body, indent + 1);
                self.loop_depth -= 1;
                out += &format!("{pad}}}\n");
            }
            "if" => {
                let cond = self.param_expr(block, "条件");
                out += &format!("{pad}if ({cond}) {{\n");
                out += &self.gen_body(&block.body, indent + 1);
                out += &format!("{pad}}}\n");
            }
            "if_else" => {
                let cond = self.param_expr(block, "条件");
                out += &format!("{pad}if ({cond}) {{\n");
                out += &self.gen_body(&block.body, indent + 1);
                out += &self.gen_else(block, indent);
                out += &format!("{pad}}}\n");
            }
            "elif" => {
                self.err(block,
                    "否则如果必须放在如果否则的否则分支里");
                out += &self.gen_body(&block.body, indent);
            }
            "break" => {
                if self.loop_depth == 0 {
                    self.err(block, "跳出循环只能放在循环里面");
                }
                out += &format!("{pad}break;\n");
            }
            "continue" => {
                if self.loop_depth == 0 {
                    self.err(block, "继续只能放在循环里面");
                }
                out += &format!("{pad}continue;\n");
            }
            "time_wait" => {
                let ms = self.param_expr(block, "等待时间");
                let ms = if block.delay_is_seconds() {
                    format!("({ms}) * 1000")
                } else { ms };
                out += &format!(
                    "{pad}delay((unsigned long)max(0.0, (double)({ms})));\n");
            }
            "text_print" => {
                let value = self.param_expr(block, "输出内容");
                out += &format!("{pad}Serial.println({value});\n");
            }
            "var_set" => {
                let name = self.map_var(block.var());
                let value = self.param_expr(block, "变量值");
                out += &format!("{pad}{name} = {value};\n");
            }
            "var_change" => {
                let name = self.map_var(block.var());
                let value = self.param_expr(block, "增加量");
                out += &format!("{pad}{name} += {value};\n");
            }
            "module_call" => {
                let args = self.module_call_args(block, false);
                let call = self.module_call_code(block, args);
                out += &format!("{pad}{call};\n");
            }
            "return" => {
                if self.in_module {
                    if block.input.is_none()
                        && block.value.trim().is_empty() {
                        out += &format!("{pad}return 0;\n");
                    } else {
                        let value = self.param_expr(block, "返回值");
                        out += &format!("{pad}return {value};\n");
                    }
                } else if block.input.is_none()
                    && block.value.trim().is_empty() {
                    out += &format!("{pad}return;\n");
                } else {
                    let value = self.param_expr(block, "返回值");
                    out += &format!("{pad}(void)({value});\n{pad}return;\n");
                }
            }
            "comment" => {
                let v = block.value.trim();
                if v.starts_with("import ") || v.starts_with("from ") {
                    self.err(block,
                        "import 注释积木 Arduino 后端不支持，请删除");
                } else {
                    for line in v.lines() {
                        out += &format!("{pad}// {}\n", line.trim());
                    }
                }
            }
            "module_def" => {
                self.err(block, "模块定义只能放在最外层");
                out += &self.gen_body(&block.body, indent);
            }
            _ => {
                self.unsupported(block);
                // 继续走嵌套部分，收集里面其它不支持项，
                // 一次性报全而不是只报第一个
                if let Some(e) = &block.input {
                    let _ = self.gen_expr(e);
                }
                if let Some(e) = &block.input2 {
                    let _ = self.gen_expr(e);
                }
                out += &self.gen_body(&block.body, indent);
                out += &self.gen_body(&block.body2, indent);
            }
        }
        out
    }

    /// 数值参数：字面量查范围真报错，嵌入表达式生成时钳制
    fn ext_num_param(&mut self, block: &Block, what: &str,
                     lo: i64, hi: i64) -> String {
        if block.input.is_none() {
            if let Ok(v) = block.value.trim().parse::<f64>() {
                if v < lo as f64 || v > hi as f64 {
                    self.err(block, format!(
                        "{what} {v} 超出范围 {lo}-{hi}"));
                }
            }
        }
        let e = self.param_expr(block, what);
        format!("constrain((long)({e}), {lo}, {hi})")
    }

    /// 通用模块引脚 -> C++ 引脚代码：双槽/摇杆取第一槽
    /// 文本，单槽引脚块嵌表达式时取表达式、空值回退默认
    fn ext_pin_code(&mut self, block: &Block) -> String {
        if block.is_ext_pin_only() {
            if let Some(e) = &block.input {
                let e = e.clone();
                return self.gen_expr(&e);
            }
            if block.value.trim().is_empty() {
                let pin = block.ext_pin();
                return self.pin_text_code(&pin, block);
            }
        }
        if block.is_unary_expr() {
            if let Some(e) = &block.input {
                let e = e.clone();
                return self.gen_expr(&e);
            }
        }
        let pin = block.ext_pin();
        self.pin_text_code(&pin, block)
    }

    /// 文本参数 -> C++ 字符串：手填裸文本按字面量，
    /// 已带引号去引号，嵌入表达式按表达式生成
    fn ext_text_arg(&mut self, block: &Block,
                    raw: &str) -> String {
        if let Some(e) = &block.input {
            let e = e.clone();
            return self.gen_expr(&e);
        }
        let t = raw.trim();
        if t.len() >= 2
            && ((t.starts_with('"') && t.ends_with('"'))
                || (t.starts_with('\'') && t.ends_with('\''))) {
            Self::cpp_string(&t[1..t.len() - 1])
        } else {
            Self::cpp_string(t)
        }
    }

    /// WiFi 板型校验：非 ESP32 真报错点名（不生成假代码）
    fn wifi_board_ok(&mut self, block: &Block) -> bool {
        if self.board.is_esp32() {
            self.use_wifi = true;
            true
        } else {
            self.err(block, format!(
                "{} 没有 WiFi，WiFi 模块仅 ESP32 板可用，请换 ESP32 开发板或删除这块",
                self.board.name));
            false
        }
    }

    /// 通用模块表达式 -> Arduino：摇杆模拟/数字读、
    /// WiFi 已连接/信号强度；其余扩展表达式不支持点名
    fn gen_ext_expr(&mut self, block: &Block) -> String {
        match block.kind.as_str() {
            "ext_joy_x" | "ext_joy_y" => {
                let pin = self.ext_pin_code(block);
                format!("analogRead({pin})")
            }
            "ext_joy_pressed" => {
                // 按下接地（上拉输入），低电平为按下；
                // 读前设上拉，变量引脚也成立
                let pin = self.ext_pin_code(block);
                format!(
                    "(pinMode({pin}, INPUT_PULLUP), (digitalRead({pin}) == LOW))")
            }
            "ext_wifi_connected" => {
                if self.wifi_board_ok(block) {
                    "(WiFi.status() == WL_CONNECTED)".into()
                } else { "false".into() }
            }
            "ext_wifi_signal" => {
                if self.wifi_board_ok(block) {
                    "WiFi.RSSI()".into()
                } else { "0".into() }
            }
            _ => {
                self.unsupported(block);
                "0".into()
            }
        }
    }

    /// 通用模块语句 -> Arduino：引脚来自积木参数，
    /// 不指向具体板子；自定义导入模块无真机翻译，
    /// 走 unsupported 真报错点名。
    fn gen_ext_stmt(&mut self, block: &Block,
                    indent: usize) -> String {
        let pad = "  ".repeat(indent);
        match block.kind.as_str() {
            // 表达式块单独放语句链：生成表达式语句丢弃结果
            "ext_joy_x" | "ext_joy_y" | "ext_joy_pressed"
            | "ext_wifi_connected" | "ext_wifi_signal" => {
                let expr = self.gen_ext_expr(block);
                format!("{pad}(void)({expr});\n")
            }
            "ext_led_on" | "ext_led_off" | "ext_led_color"
            | "ext_led_set_brightness" => {
                self.gen_led_stmt(block, indent)
            }
            "ext_servo_angle" | "ext_servo_speed"
            | "ext_servo_stop" => {
                self.gen_servo_stmt(block, indent)
            }
            "ext_buzzer_beep" => {
                let pin = self.ext_pin_code(block);
                let freq = self.ext_num_param(
                    block, "蜂鸣频率", 31, 8000);
                format!("{pad}tone({pin}, {freq});\n")
            }
            "ext_buzzer_stop" => {
                let pin = self.ext_pin_code(block);
                format!("{pad}noTone({pin});\n")
            }
            "ext_motor_run" | "ext_motor_reverse" => {
                // 单引脚 PWM 只能调速，方向由驱动板接线
                // 决定；速度百分比换算 0-255 占空比。
                // ESP32 走 rb_pwm_write（ledc/analogWrite
                // 双分支），其余板 analogWrite
                let pin = self.ext_pin_code(block);
                let speed = self.ext_num_param(
                    block, "电机速度", 0, 100);
                let duty = format!("({speed}) * 255 / 100");
                if self.board.is_esp32() {
                    self.use_pwm = true;
                    format!("{pad}rb_pwm_write({pin}, {duty});\n")
                } else {
                    format!("{pad}analogWrite({pin}, {duty});\n")
                }
            }
            "ext_motor_stop" => {
                let pin = self.ext_pin_code(block);
                if self.board.is_esp32() {
                    self.use_pwm = true;
                    format!("{pad}rb_pwm_write({pin}, 0);\n")
                } else {
                    format!("{pad}analogWrite({pin}, 0);\n")
                }
            }
            "ext_display_config" => {
                self.use_display = true;
                let key = format!("{}|{}",
                    block.left_text.trim(), block.value.trim());
                if let Some(prev) = &self.display_config_seen {
                    if *prev != key {
                        self.err(block,
                            "屏幕设置有多块且不一致，只保留一块");
                    }
                    return String::new();
                }
                self.display_config_seen = Some(key);
                match parse_display_config(
                    &block.left_text, &block.value) {
                    Ok((spi, w, h)) => {
                        self.display_spi = spi;
                        self.display_w = w;
                        self.display_h = h;
                    }
                    Err(e) => self.err(block, e),
                }
                String::new()
            }
            "ext_display_wiring" => {
                self.use_display = true;
                if block.input.is_some() {
                    self.err(block,
                        "屏幕接线只能填固定地址/引脚，不能嵌表达式");
                    return String::new();
                }
                let key = block.value.trim().to_string();
                if let Some(prev) = &self.display_wiring_seen {
                    if *prev != key {
                        self.err(block,
                            "屏幕接线有多块且不一致，只保留一块");
                    }
                    return String::new();
                }
                self.display_wiring_seen = Some(key);
                // 接线块可能排在设置块前：先按两种协议
                // 试解析存下，组装时按最终协议取用；两种
                // 都不合法真报错。协议已定则严格按协议验
                let parsed = if self.display_config_seen.is_some() {
                    parse_display_wiring(
                        &block.value, self.display_spi)
                } else {
                    parse_display_wiring(&block.value, false)
                        .or_else(|_| parse_display_wiring(
                            &block.value, true))
                };
                match parsed {
                    Ok((addr, dc, cs, res)) => {
                        self.display_addr = addr;
                        if !dc.is_empty() {
                            self.display_dc = dc;
                            self.display_cs = cs;
                            self.display_res = res;
                        }
                    }
                    Err(e) => self.err(block, e),
                }
                String::new()
            }
            "ext_display_text" => {
                self.use_display = true;
                let raw = block.value.clone();
                if block.input.is_none() && raw.trim().is_empty() {
                    self.err(block,
                        "显示文本为空，先填文本再下载");
                    return String::new();
                }
                let text = self.ext_text_arg(block, &raw);
                format!(
                    "{pad}rb_display.clearDisplay();\n\
                     {pad}rb_display.setTextSize(1);\n\
                     {pad}rb_display.setTextColor(SSD1306_WHITE);\n\
                     {pad}rb_display.setCursor(0, 0);\n\
                     {pad}rb_display.println({text});\n\
                     {pad}rb_display.display();\n")
            }
            "ext_display_number" => {
                self.use_display = true;
                let num = self.param_expr(block, "显示数字");
                format!(
                    "{pad}rb_display.clearDisplay();\n\
                     {pad}rb_display.setTextSize(1);\n\
                     {pad}rb_display.setTextColor(SSD1306_WHITE);\n\
                     {pad}rb_display.setCursor(0, 0);\n\
                     {pad}rb_display.println({num});\n\
                     {pad}rb_display.display();\n")
            }
            "ext_display_clear" => {
                self.use_display = true;
                format!(
                    "{pad}rb_display.clearDisplay();\n\
                     {pad}rb_display.display();\n")
            }
            "ext_display_brightness" => {
                self.use_display = true;
                let v = self.ext_num_param(
                    block, "屏幕亮度", 0, 255);
                format!(
                    "{pad}rb_display.ssd1306_command(SSD1306_SETCONTRAST);\n\
                     {pad}rb_display.ssd1306_command((uint8_t)({v}));\n")
            }
            "ext_wifi_connect" => {
                if !self.wifi_board_ok(block) {
                    return String::new();
                }
                let (name, pass) = block.wifi_name_password();
                if name.trim().is_empty() {
                    self.err(block,
                        "WiFi 名称为空，先填名称再下载");
                    return String::new();
                }
                let name_code = Self::cpp_string(name.trim());
                // 密码嵌表达式时按表达式，裸文本按字面量
                let pass_code = if block.input.is_some() {
                    let e = block.input.clone().unwrap();
                    self.gen_expr(&e)
                } else {
                    Self::cpp_string(&pass)
                };
                format!(
                    "{pad}WiFi.mode(WIFI_STA);\n\
                     {pad}WiFi.begin({name_code}, {pass_code});\n")
            }
            "ext_wifi_disconnect" => {
                if !self.wifi_board_ok(block) {
                    return String::new();
                }
                format!("{pad}WiFi.disconnect();\n")
            }
            _ => {
                self.unsupported(block);
                String::new()
            }
        }
    }

    /// 舵机通用模块 -> Arduino Servo 库：对象按固定
    /// 数字引脚生成，速度为连续舵机 -100..100 换算
    /// 0-180，停止 detach 断信号
    fn gen_servo_stmt(&mut self, block: &Block,
                      indent: usize) -> String {
        let pad = "  ".repeat(indent);
        let pin_raw = block.ext_pin();
        let pin = match pin_raw.parse::<i64>() {
            Ok(v) if (0..=255).contains(&v) => v.to_string(),
            _ => {
                self.err(block, format!(
                    "舵机引脚「{pin_raw}」不合法，请填固定数字引脚"));
                return String::new();
            }
        };
        self.use_servo = true;
        if !self.servo_pins.contains(&pin) {
            self.servo_pins.push(pin.clone());
        }
        let servo = format!("rb_servo_{pin}");
        match block.kind.as_str() {
            "ext_servo_angle" => {
                let angle = self.ext_num_param(
                    block, "舵机角度", 0, 180);
                format!(
                    "{pad}if (!{servo}.attached()) {servo}.attach({pin});\n\
                     {pad}{servo}.write({angle});\n")
            }
            "ext_servo_speed" => {
                let speed = self.ext_num_param(
                    block, "舵机速度", -100, 100);
                format!(
                    "{pad}if (!{servo}.attached()) {servo}.attach({pin});\n\
                     {pad}{servo}.write(90 + ({speed}) * 90 / 100);\n")
            }
            _ => format!("{pad}{servo}.detach();\n"),
        }
    }

    /// LED 通用模块 -> Arduino：引脚来自积木参数（默认
    /// 48），按引脚生成 NeoPixel 代码，任何板子都能下载，
    /// 不查板载白名单
    fn gen_led_stmt(&mut self, block: &Block,
                    indent: usize) -> String {
        let pad = "  ".repeat(indent);
        let kind = block.kind.as_str();
        let pin_raw = block.led_pin();
        let pin = match pin_raw.parse::<i64>() {
            Ok(v) if (0..=255).contains(&v) => v.to_string(),
            _ => {
                self.err(block, format!(
                    "LED 引脚「{pin_raw}」不合法，请填数字引脚"));
                return String::new();
            }
        };
        self.use_neopixel = true;
        if !self.led_pins.contains(&pin) {
            self.led_pins.push(pin.clone());
        }
        let strip = format!("rb_led_strip_{pin}");
        let show = format!("rb_led_show_{pin}()");
        match kind {
            "ext_led_on" => format!("{pad}{show};\n"),
            "ext_led_off" => format!(
                "{pad}{strip}.clear();\n{pad}{strip}.show();\n"),
            "ext_led_color" => {
                if block.input.is_some() {
                    self.err(block,
                        "色值请用调色板选固定颜色，不能嵌表达式");
                    return String::new();
                }
                match parse_led_color_strict(block.value.trim()) {
                    Some([r, g, b]) => format!(
                        "{pad}rb_led_r_{pin} = {r}; rb_led_g_{pin} = {g}; rb_led_b_{pin} = {b};\n{pad}{show};\n"),
                    None => {
                        self.err(block, format!(
                            "色值「{}」不合法，请用调色板选 #RRGGBB 颜色",
                            block.value.trim()));
                        String::new()
                    }
                }
            }
            "ext_led_set_brightness" => {
                let v = self.ext_num_param(block, "亮度", 0, 255);
                format!(
                    "{pad}{strip}.setBrightness((uint8_t)({v}));\n{pad}{show};\n")
            }
            _ => {
                self.unsupported(block);
                String::new()
            }
        }
    }

    /// 自定义模块 -> double 函数，参数 double，函数体里
    /// 参数名映射与全局变量同一套（同名参数遮蔽全局量）
    fn gen_modules(&mut self, canvas: &[Block]) -> String {
        let mut out = String::new();
        // 先给全部模块写前向声明：模块互相调用/调用后面
        // 定义的模块时 C++ 也认（Python 定义先提升同理）
        let declarations: Vec<(String, Vec<String>)> = self.modules
            .iter().map(|m| (m.name.clone(), m.params.clone()))
            .collect();
        for (name, params) in &declarations {
            let mapped = self.map_func(name);
            let param_code: Vec<String> = params.iter()
                .map(|p| format!("double {}", self.map_var(p)))
                .collect();
            out += &format!("double {mapped}({});\n",
                            param_code.join(", "));
        }
        if !declarations.is_empty() {
            out += "\n";
        }
        let mut generated: Vec<String> = Vec::new();
        for b in canvas {
            if b.kind != "module_def" {
                continue;
            }
            let name = b.var().to_string();
            let Some(params) = self.module_params(&name) else {
                continue; // 重复定义已在收集时报错
            };
            // 只生成第一份定义，重复的已报错不会真下载
            if generated.contains(&name) {
                continue;
            }
            generated.push(name.clone());
            out += &self.note_lines(b, 0);
            let mapped = self.map_func(&name);
            let param_code: Vec<String> = params.iter()
                .map(|p| format!("double {}", self.map_var(p)))
                .collect();
            out += &format!("double {mapped}({}) {{\n",
                            param_code.join(", "));
            self.in_module = true;
            let saved_loop_depth = self.loop_depth;
            self.loop_depth = 0;
            out += &self.gen_body(&b.body, 1);
            self.loop_depth = saved_loop_depth;
            self.in_module = false;
            out += "  return 0;\n}\n\n";
        }
        out
    }

    fn gen_main(&mut self, canvas: &[Block]) -> String {
        let mut out = String::new();
        for chain in self.main_chains(canvas) {
            out += &self.gen_chain(chain, 1);
        }
        out
    }
}
