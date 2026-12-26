//! 积木模型与绘制：Block 定义、分类/扩展、吸附、SVG 绘制。

use crate::*;

pub(crate) const BLOCK_H: f32 = 44.0;

pub(crate) const EXPR_H: f32 = 34.0;

pub(crate) const INDENT: f32 = 16.0; // C形左侧竖脊宽，Scratch 比例

pub(crate) const BOTTOM_BAR: f32 = 26.0; // 底栏约头部高 60%，不薄长

pub(crate) const EMPTY_BODY_H: f32 = 28.0; // 空腔约半块多高，放入才撑开

pub(crate) const SLOT_H: f32 = 28.0;

pub(crate) const SLOT_W: f32 = 36.0; // 空输入框统一宽，有内容才变宽

pub(crate) const EXPR_MIN_W: f32 = 56.0; // 表达式胶囊统一最小宽（数字空/默认50同宽）

pub(crate) const ELSE_BAR: f32 = 40.0; // 否则横栏接近头部高 // if-else 一体块中间「否则」横栏高度

pub(crate) const OP_W: f32 = 34.0; // 双槽表达式中间运算符区宽（中文运算符时按文字加宽）

// 积木文字间距（几何与绘制共用，避免文字贴槽/贴边显得挤）
pub(crate) const BLOCK_LABEL_X: f32 = 15.0; // 前缀标签左内边距
pub(crate) const LABEL_SLOT_GAP: f32 = 10.0; // 前缀标签与参数槽间距
pub(crate) const MID_LABEL_GAP: f32 = 9.0; // 双槽中间词两侧间距
pub(crate) const SUFFIX_GAP: f32 = 9.0; // 参数槽与后缀间距
pub(crate) const BLOCK_TRAILING_PAD: f32 = 14.0; // 积木右端留白

/// 数学函数下拉（适合学生的 Scratch Operators 子集；三角函数用角度制）
pub(crate) const MATH_FUNCS: &[&str] = &["绝对值", "向下取整", "向上取整", "四舍五入",
    "平方根", "正弦", "余弦", "正切", "自然对数", "常用对数"];

/// ATmega328P（Arduino Uno/Nano）引脚编号下拉选项：
/// 数字 D0-D13 + A0-A5（A 口也可作数字口），模拟 A0-A5，
/// PWM 仅 D3/D5/D6/D9/D10/D11，外部中断仅 D2/D3。
pub(crate) const MEGA328P_DIGITAL_PINS: &[&str] = &[
    "D0", "D1", "D2", "D3", "D4", "D5", "D6", "D7",
    "D8", "D9", "D10", "D11", "D12", "D13",
    "A0", "A1", "A2", "A3", "A4", "A5"];
pub(crate) const MEGA328P_ANALOG_PINS: &[&str] =
    &["A0", "A1", "A2", "A3", "A4", "A5"];
pub(crate) const MEGA328P_PWM_PINS: &[&str] =
    &["D3", "D5", "D6", "D9", "D10", "D11"];
pub(crate) const MEGA328P_INTERRUPT_PINS: &[&str] = &["D2", "D3"];
pub(crate) const HW_PIN_MODES: &[&str] =
    &["输入", "输出", "上拉输入", "下拉输入"];
pub(crate) const HW_LEVELS: &[&str] = &["高电平", "低电平"];
pub(crate) const HW_BAUD_RATES: &[&str] =
    &["9600", "57600", "115200", "230400", "460800", "921600"];
pub(crate) const HW_TRIGGERS: &[&str] =
    &["上升沿", "下降沿", "双边沿", "高电平", "低电平"];
pub(crate) const HW_BUS0: &[&str] = &["0"];
pub(crate) const HW_TIMERS: &[&str] = &["0", "1", "2"];
/// 显示屏协议下拉/分辨率快捷参数（SSD1306 通用模块）
pub(crate) const DISPLAY_PROTOCOLS: &[&str] = &["I2C", "SPI"];
pub(crate) const DISPLAY_RESOLUTIONS: &[&str] =
    &["128×64", "128×32"];

/// 数学函数中文名 -> 英文显示名（value 仍存中文，逻辑不变）
pub(crate) fn math_func_en(zh: &str) -> &'static str {
    match zh {
        "绝对值" => "abs", "向下取整" => "floor", "向上取整" => "ceil",
        "四舍五入" => "round", "平方根" => "sqrt", "正弦" => "sin",
        "余弦" => "cos", "正切" => "tan", "自然对数" => "ln",
        "常用对数" => "log10", _ => "abs",
    }
}

/// 嵌入表达式在参数槽内的绘制缩放：槽高 28 / 表达式高 34，
/// 嵌入块完整绘制自身槽位（比较左右框等不消失），父槽宽按缩放后宽自适应
pub(crate) const EMBED_SCALE: f32 = (EXPR_H - 6.0) / EXPR_H;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Shape { Statement, CBlock, Expr }

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(crate) struct Block {
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) colour: [u8; 3],
    pub(crate) value: String,
    #[serde(default)]
    pub(crate) var_name: String, // 变量块绑定的变量名（var_set/var_change/var_get）
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) next: Option<Box<Block>>,  // 下方拼接的语句链
    pub(crate) body: Option<Box<Block>>,  // C形块内部嵌套的语句链
    #[serde(default)]
    pub(crate) body2: Option<Box<Block>>, // if-else 一体块「否则」分支的语句链（路径码 4）
    pub(crate) input: Option<Box<Block>>, // 参数槽里嵌入的表达式块（比较块为左值）
    #[serde(default)]
    pub(crate) input2: Option<Box<Block>>, // 比较块右值嵌入的表达式块
    #[serde(default)]
    pub(crate) left_text: String,  // 比较块左值文本（未嵌入表达式时）
    #[serde(default)]
    pub(crate) right_text: String, // 比较块右值文本（未嵌入表达式时）
    // 右键记事本注释：随积木保存/自动保存，生成代码时写成
    // 该积木上方的 # 注释；空时不写进存档，旧存档无此字段
    // 按空处理。逻辑分类不再放注释积木，注释只走记事本。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) note: String,
}

pub(crate) struct Section { pub(crate) title: String, pub(crate) blocks: Vec<Block> }

pub(crate) struct Category { pub(crate) name: String, pub(crate) colour: [u8; 3], pub(crate) sections: Vec<Section> }

/// 分类按钮自适应宽度：贴合文字+信号灯，左右不留大片空白。
/// 中文按 16px/字、ASCII 按 9px/字估宽；信号灯区 24 + 右内边距 14。
pub(crate) fn cat_button_width(name: &str) -> f32 {
    let text_w: f32 = name.chars().map(|c| if c.is_ascii() { 9.0 } else { 16.0 }).sum();
    (24.0 + text_w + 14.0).clamp(68.0, 104.0)
}

/// 分类栏宽度 = 最宽分类按钮 + 左右边距，整体随内容收窄/放宽。
pub(crate) fn cat_panel_width(names: &[String]) -> f32 {
    let btn = names.iter().map(|n| cat_button_width(n)).fold(68.0_f32, f32::max);
    btn + 16.0
}

/// Python 数字字面量求值：十进制（含小数/科学计数）与
/// 0x 十六进制 / 0o 八进制 / 0b 二进制，下划线分隔
/// （1_000、0x_ff）按 Python 规则只许在数字之间或进制
/// 前缀后。AI 生成代码常用 0x7fffffff、0xff 掩码等，
/// 此前只认十进制 f64，整段反向生成直接报暂不支持。
/// 返回 None 表示不是合法数字字面量（变量名/inf/nan 不算）。
pub(crate) fn py_number_value(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() { return None; }
    let (sign, body) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest.trim_start()),
        None => (1.0, t.strip_prefix('+').map(|r| r.trim_start())
            .unwrap_or(t)),
    };
    if body.is_empty() { return None; }
    // 无下划线的普通数字走零分配快路径：试运行循环里每轮
    // 都解析槽位文本（如增加量「1」），此前每轮分配
    // Vec<char>+清理串+小写串三次，十万轮三十万次分配。
    // 下划线位置校验：前须是数字或进制前缀字母，后须是数字
    // （按字节判与按字符判等价：多字节字符的首尾字节都不是
    // ASCII 字母数字）
    let cleaned: std::borrow::Cow<'_, str> = if body.contains('_') {
        let bytes = body.as_bytes();
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'_' {
                let prev_ok = i > 0
                    && bytes[i - 1].is_ascii_alphanumeric();
                let next_ok = bytes.get(i + 1)
                    .map(|n| n.is_ascii_alphanumeric()).unwrap_or(false);
                if !prev_ok || !next_ok { return None; }
            }
        }
        std::borrow::Cow::Owned(
            body.chars().filter(|c| *c != '_').collect())
    } else {
        std::borrow::Cow::Borrowed(body)
    };
    let cleaned: &str = cleaned.as_ref();
    // 进制字面量 0x/0o/0b（大小写都认，不再整串转小写）
    let bytes = cleaned.as_bytes();
    if bytes.len() >= 2 && bytes[0] == b'0' {
        let radix = match bytes[1] {
            b'x' | b'X' => Some(16u32),
            b'o' | b'O' => Some(8),
            b'b' | b'B' => Some(2),
            _ => None,
        };
        if let Some(radix) = radix {
            let digits = &cleaned[2..];
            if digits.is_empty() { return None; }
            let mut v = 0.0f64;
            for c in digits.chars() {
                let d = c.to_digit(radix)?;
                v = v * radix as f64 + d as f64;
            }
            return Some(sign * v);
        }
    }
    // 十进制：整数部/小数部至少一处有数字，可带指数；
    // 整数部多位且以 0 开头非全零（如 0123）Python 不合法
    let (mantissa, exp) = match cleaned.find(['e', 'E']) {
        Some(i) => (&cleaned[..i], Some(&cleaned[i + 1..])),
        None => (&cleaned[..], None),
    };
    if let Some(e) = exp {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        if e.is_empty() || !e.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    let (int_part, frac_part) = match mantissa.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (mantissa, None),
    };
    if !int_part.chars().all(|c| c.is_ascii_digit())
        || frac_part.map(|f| !f.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or(false) {
        return None;
    }
    if int_part.is_empty()
        && frac_part.map(|f| f.is_empty()).unwrap_or(true) {
        return None;
    }
    if int_part.len() > 1 && int_part.starts_with('0')
        && int_part.chars().any(|c| c != '0') {
        return None;
    }
    cleaned.parse::<f64>().ok().map(|v| sign * v)
}

/// 范围槽手打值钳制：纯数字（含小数）四舍五入后钳到
/// [lo, hi] 并写成整数；空值/变量名/表达式原样保留
/// （嵌入表达式的范围由试运行校验，不在这里改写）。
pub(crate) fn clamp_range_text(range: (i32, i32), text: &str) -> String {
    let t = text.trim();
    match py_number_value(t) {
        Some(v) if v.is_finite() => {
            let n = (v.round() as i64)
                .clamp(range.0 as i64, range.1 as i64);
            n.to_string()
        }
        _ => t.to_string(),
    }
}

pub(crate) fn categories() -> Vec<Category> { categories_lang(false) }

/// 分类/分节/积木标签按界面语言生成；kind 与 value 内部值不变
/// （逻辑与/真/绝对值等 value 仍存中文，代码生成与试运行逻辑不变）
pub(crate) fn categories_lang(en: bool) -> Vec<Category> {
    let t = |zh: &'static str, en_text: &'static str| -> &'static str {
        if en { en_text } else { zh }
    };
    let m = [10,132,255]; let s = [100,210,255]; let l = [255,159,10];
    let r = [94,92,230]; let g = [48,209,88]; let d = [175,82,222];
    vec![
        // 硬件：不同开发板通用基础（引脚/串口/I2C/SPI/延时/中断/定时器）；
        // 板级专属功能以后靠外部导入开发板扩展添加，不写死在这里。
        // 排版学 Scratch/Arduino 积木：一句话读顺，参数各占一槽，
        // 如 将引脚【D13】设为【输出】、引脚【D13】输出【高电平】；
        // 引脚槽下拉按 ATmega328P 编号选，默认值填好不留空。
        Category { name: t("硬件", "Hardware").into(), colour: m, sections: vec![
            Section { title: t("引脚", "Pins").into(), blocks: vec![
                Block::new("hw_pin", t("引脚", "pin"), m, "D13"),
                Block::hw("hw_pin_mode", t("将引脚", "set pin"), m, "D13", t("输出", "output")),
                Block::hw("hw_digital_write", t("引脚", "pin"), m, "D13", t("高电平", "high")),
                Block::new("hw_pin_toggle", t("翻转引脚", "toggle pin"), m, "D13"),
                Block::hw("hw_digital_read", t("引脚", "pin"), m, "D13", ""),
                Block::hw("hw_analog_read", t("模拟引脚", "analog pin"), m, "A0", ""),
                Block::hw("hw_pwm_write", t("引脚", "pin"), m, "D9", "128"),
                Block::hw("hw_pwm_frequency", t("引脚", "pin"), m, "D9", "490"),
            ]},
            Section { title: t("串口", "Serial").into(), blocks: vec![
                Block::hw("hw_serial_init", t("串口", "serial"), m, "0", "115200"),
                Block::hw("hw_serial_write", t("串口", "serial"), m, "0", "hello"),
                Block::hw("hw_serial_available", t("串口", "serial"), m, "0", ""),
                Block::hw("hw_serial_read", t("串口", "serial"), m, "0", ""),
            ]},
            Section { title: "I2C".into(), blocks: vec![
                Block::hw("hw_i2c_init", "I2C", m, "0", "100000"),
                Block::hw("hw_i2c_write", "I2C", m, "0", "0x3C, 0, 255"),
                Block::hw("hw_i2c_read", t("I2C 读寄存器", "I2C read register"), m, "0, 0x3C, 0", ""),
                Block::hw("hw_i2c_scan", t("扫描 I2C 总线", "scan I2C bus"), m, "0", ""),
            ]},
            Section { title: "SPI".into(), blocks: vec![
                Block::hw("hw_spi_init", "SPI", m, "0", "1000000"),
                Block::hw("hw_spi_write", "SPI", m, "0", "255"),
                Block::hw("hw_spi_transfer", "SPI", m, "0", "255"),
            ]},
            Section { title: t("延时与定时器", "Delay & timers").into(), blocks: vec![
                Block::new("hw_delay_ms", t("延时", "delay"), m, "1000"),
                Block::new("hw_delay_us", t("延时", "delay"), m, "100"),
                Block::new("hw_millis", t("运行时间（毫秒）", "millis"), m, ""),
                Block::new("hw_micros", t("运行时间（微秒）", "micros"), m, ""),
                Block::hw("hw_timer_start", t("定时器", "timer"), m, "0", "1000"),
                Block::new("hw_timer_stop", t("停止定时器", "stop timer"), m, "0"),
                Block::hw("hw_timer_read", t("定时器", "timer"), m, "0", ""),
            ]},
            Section { title: t("中断", "Interrupts").into(), blocks: vec![
                Block::hw("hw_interrupt_enable", t("引脚", "pin"), m, "D2", t("上升沿", "rising")),
                Block::new("hw_interrupt_disable", t("禁用引脚", "disable pin"), m, "D2"),
                Block::hw("hw_interrupt_triggered", t("引脚", "pin"), m, "D2", ""),
                Block::new("hw_interrupt_clear", t("清除引脚", "clear pin"), m, "D2"),
            ]},
        ]},
        Category { name: t("感知", "Sensing").into(), colour: s, sections: vec![] },
        Category { name: t("逻辑", "Logic").into(), colour: l, sections: vec![
            Section { title: t("程序入口", "Program").into(), blocks: vec![
                Block::new("program_start", t("程序开始", "program start"), [255, 191, 0], ""),
            ]},
            Section { title: t("条件判断", "Conditions").into(), blocks: vec![
                Block::new("if", t("如果", "if"), l, ""),
                Block::new("if_else", t("如果否则", "if else"), l, ""),
                Block::new("elif", t("否则如果", "else if"), l, ""),
            ]},
            Section { title: t("逻辑运算", "Boolean").into(), blocks: vec![
                Block::new("logic_op", t("与或", "and/or"), l, "与"),
                Block::new("logic_not", t("非", "not"), l, ""),
                Block::new("logic_bool", t("真假", "true/false"), l, "真"),
            ]},
            Section { title: t("输出与等待", "Output & wait").into(), blocks: vec![
                Block::new("text_print", t("输出", "print"), l, ""),
                Block::new("time_wait", t("等待", "wait"), l, "1000"),
            ]},
            Section { title: t("函数", "Functions").into(), blocks: vec![
                Block::new("return", t("返回", "return"), l, ""),
            ]},
        ]},
        Category { name: t("循环", "Loops").into(), colour: r, sections: vec![
            Section { title: t("循环", "Loops").into(), blocks: vec![
                Block::new("repeat", t("重复执行", "repeat"), r, ""),
                Block::new("while", t("重复执行直到", "repeat until"), r, ""),
                Block::new("for_each", t("遍历", "for each"), r, ""),
            ]},
            Section { title: t("循环控制", "Loop control").into(), blocks: vec![
                Block::new("break", t("跳出循环", "break"), r, ""),
                Block::new("continue", t("继续", "continue"), r, ""),
            ]},
        ]},
        Category { name: t("数学", "Math").into(), colour: g, sections: vec![
            Section { title: t("数值与比较", "Numbers & compare").into(), blocks: vec![
                Block::new("math_number", t("数字", "number"), g, "50"),
                Block::new("compare", t("比较", "compare"), g, "<"),
                Block::new("range", t("范围", "range"), g, ""),
            ]},
            Section { title: t("运算", "Operators").into(), blocks: vec![
                Block::new("math_arith", t("运算", "Operators"), g, "+"),
                Block::new("math_round", t("四舍五入", "round"), g, ""),
            ]},
            Section { title: t("数学函数", "Math functions").into(), blocks: vec![
                Block::new("random", t("随机", "random"), g, ""),
                Block::new("math_func", t("数学函数", "Math functions"), g, "绝对值"),
            ]},
            Section { title: t("文本运算", "Text").into(), blocks: vec![
                Block::new("text_join", t("连接", "join"), g, ""),
                Block::new("text_char", t("文本字符", "letter of text"), g, ""),
                Block::new("text_len", t("文本长度", "length of text"), g, ""),
                Block::new("text_contains", t("包含", "contains"), g, ""),
            ]},
        ]},
        Category { name: t("数据", "Data").into(), colour: d, sections: vec![
            Section { title: t("列表", "Lists").into(), blocks: vec![
                Block::new("list_create", t("列表", "Lists"), d, ""),
                Block::new("list_append", t("向", "add to"), d, ""),
                Block::new("list_get", t("取项", "item"), d, ""),
                Block::new("list_len", t("长度", "length of"), d, ""),
            ]},
            Section { title: t("文本与输入", "Text & input").into(), blocks: vec![
                Block::new("text", t("文本", "text"), d, ""),
                Block::new("input", t("输入", "input"), d, ""),
            ]},
        ]},
        // 变量/模块独立分类（内容由列表动态生成，见子功能面板）
        Category { name: t("变量", "Variables").into(), colour: [255,55,95], sections: vec![] },
        Category { name: t("模块", "Modules").into(), colour: [0,168,150], sections: vec![] },
    ]
}

/// 某变量的三个积木：设为 / 增加 / 变量表达式
pub(crate) fn variable_blocks(name: &str) -> Vec<Block> {
    variable_blocks_lang(name, ui_en())
}

pub(crate) fn variable_blocks_lang(name: &str, en: bool) -> Vec<Block> {
    let v = [255,55,95];
    if en {
        vec![
            Block::var_block("var_set", format!("set {name} to"), v, "", name),
            Block::var_block("var_change", format!("change {name} by"), v, "", name),
            Block::var_block("var_get", format!("variable {name}"), v, "", name),
        ]
    } else {
        vec![
            Block::var_block("var_set", format!("设 {name} 为"), v, "", name),
            Block::var_block("var_change", format!("{name} 增加"), v, "", name),
            Block::var_block("var_get", format!("变量 {name}"), v, "", name),
        ]
    }
}

/// 某模块的积木：定义（C形打包，参数槽填参数名）/ 调用语句（槽填实参）
/// / 调用表达式（可嵌入参数槽取返回值）
pub(crate) fn module_blocks(name: &str) -> Vec<Block> {
    module_blocks_lang(name, ui_en())
}

pub(crate) fn module_blocks_lang(name: &str, en: bool) -> Vec<Block> {
    let c = [0, 168, 150];
    let (def, call) = if en { ("define", "call") } else { ("定义", "调用") };
    vec![
        Block::var_block("module_def", format!("{def} {name}"), c, "", name),
        Block::var_block("module_call", format!("{call} {name}"), c, "", name),
        Block::var_block("module_call_expr", format!("{call} {name}"), c, "", name),
    ]
}

// ---------- 扩展系统（导入开发板/硬件平台，自研） ----------
// 方向：扩展 = 导入一块开发板/硬件平台（OpenMV/K230/ESP32 等），
// 而非 Scratch 式功能插件。ESP32-S3 已开通基础 GPIO；其它开发板
// 仍未开通（available=false，卡片仅展示规划、不可启用）；
// 启用/注入/代码生成/试运行逻辑保留给将来开发板开通时复用。
// 数据结构即 JSON 接口：Extension/ExtensionSection/ExtensionBlock 均可
// serde 序列化。以后外部扩展只需把同结构 JSON 读入 all_extensions()
// 并注册积木定义，分类注入/代码生成/试运行全部走同一条路，无需改代码。
// 代码模板中的 {param} 会被参数槽内容替换；sim 为试运行模拟值
// （明说模拟：传感器类积木试运行时返回 sim，非真机数据）。

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(crate) struct ExtensionBlock {
    pub(crate) kind: String,              // 全局唯一，如 ext_servo_angle
    pub(crate) label: String,             // 积木显示文字（参数名写在标签里）
    #[serde(default)]
    pub(crate) default_value: String,     // 参数槽默认值（空 = 空值，试运行真报错）
    #[serde(default = "default_true")]
    pub(crate) has_param: bool,
    #[serde(default)]
    pub(crate) expr: bool,                // true = 表达式胶囊，false = 语句块
    #[serde(default)]
    pub(crate) bool_expr: bool,           // true = 布尔六边形（只能嵌条件槽）
    #[serde(default)]
    pub(crate) code: String,              // 代码模板，{param} 占位
    #[serde(default)]
    pub(crate) sim: Option<f64>,          // 试运行模拟值（表达式块）
    #[serde(default)]
    pub(crate) param_text: bool,          // true = 文本参数（代码生成自动加引号）
    #[serde(default)]
    pub(crate) extension_id: String,      // 注册时回填所属扩展
}

pub(crate) fn default_true() -> bool { true }

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(crate) struct ExtensionSection { pub(crate) title: String, pub(crate) blocks: Vec<ExtensionBlock> }

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(crate) struct Extension {
    pub(crate) id: String,                // 全局唯一，如 servo
    pub(crate) name: String,              // 分类显示名，如 舵机
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) category: String,          // 扩展库分类筛选，如 声光显示
    #[serde(default)]
    pub(crate) icon: String,              // 卡片色块图标文字（中文短字，防豆腐块）
    #[serde(default)]
    pub(crate) tags: String,              // 搜索关键词
    #[serde(default = "default_true")]
    pub(crate) available: bool,           // false = 未开通（开发板规划中，不可启用）
    pub(crate) colour: [u8; 3],
    pub(crate) sections: Vec<ExtensionSection>,
}

/// 通用模块积木的默认引脚：双槽块存 left_text、单槽块存
/// value、摇杆表达式存 left_text；旧程序无引脚时回退此值，
/// 不崩。引脚只是积木参数，不指向具体开发板。
pub(crate) fn ext_default_pin(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "ext_led_on" | "ext_led_off" | "ext_led_color"
        | "ext_led_set_brightness" => "48",
        "ext_servo_angle" | "ext_servo_speed"
        | "ext_servo_stop" => "9",
        "ext_buzzer_beep" | "ext_buzzer_stop" => "8",
        "ext_motor_run" | "ext_motor_reverse"
        | "ext_motor_stop" => "5",
        "ext_joy_x" => "A0",
        "ext_joy_y" => "A1",
        "ext_joy_pressed" => "2",
        _ => return None,
    })
}

/// 显示屏设置解析（试运行/Arduino/MicroPython 校验共用）：
/// 协议 I2C/SPI、分辨率宽×高可自填，空值回退
/// I2C 128×64（旧程序无设置块时的默认），非法真报错。
pub(crate) fn parse_display_config(protocol: &str, resolution: &str)
    -> Result<(bool, u32, u32), String> {
    let spi = match protocol.trim().to_ascii_uppercase().as_str() {
        "" | "I2C" => false,
        "SPI" => true,
        other => return Err(format!(
            "屏幕协议「{other}」不支持，只能选 I2C 或 SPI")),
    };
    let res = resolution.trim()
        .replace('x', "×").replace('X', "×")
        .replace('*', "×").replace(' ', "");
    let (w, h) = if res.is_empty() { (128, 64) } else {
        let mut parts = res.split('×');
        let parsed = (|| {
            let w: u32 = parts.next()?.parse().ok()?;
            let h: u32 = parts.next()?.parse().ok()?;
            if parts.next().is_some() { return None; }
            Some((w, h))
        })();
        match parsed {
            Some((w, h)) if (8..=1024).contains(&w)
                && (8..=1024).contains(&h) => (w, h),
            _ => return Err(format!(
                "屏幕分辨率「{resolution}」不合法，宽高填 8-1024 的整数，如 128×64")),
        }
    };
    Ok((spi, w, h))
}

/// 显示屏接线解析：I2C 填地址 0x3C/0x3D；SPI 填引脚
/// 「DC9 CS10 RES8」（RES 可省，-1 表示无复位脚）。
/// 返回 (地址, DC, CS, RES) 引脚为归一文本。
pub(crate) fn parse_display_wiring(text: &str, spi: bool)
    -> Result<(u32, String, String, String), String> {
    let t = text.trim();
    if !spi {
        let addr = match t.to_ascii_lowercase().as_str() {
            "" | "0x3c" | "60" => 0x3C,
            "0x3d" | "61" => 0x3D,
            _ => return Err(format!(
                "I2C 屏幕地址「{t}」不支持，只能填 0x3C 或 0x3D")),
        };
        return Ok((addr, String::new(), String::new(),
                   String::new()));
    }
    let up = t.to_ascii_uppercase();
    let pin_of = |names: &[&str]| -> Option<String> {
        for name in names {
            if let Some(pos) = up.find(name) {
                let rest = up[pos + name.len()..]
                    .trim_start_matches(['=', ':', ' ', ',']);
                let pin: String = rest.chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                if !pin.is_empty() { return Some(pin); }
            }
        }
        None
    };
    let (dc, cs) = (pin_of(&["DC"]), pin_of(&["CS"]));
    let res = pin_of(&["RES", "RST"]).unwrap_or_else(|| "-1".into());
    match (dc, cs) {
        (Some(dc), Some(cs)) => {
            for pin in [&dc, &cs] {
                if Block::hw_pin_key(pin).is_none() {
                    return Err(format!(
                        "SPI 屏幕引脚「{pin}」不合法，可填数字/D9/GPIO2 等"));
                }
            }
            if res != "-1" && Block::hw_pin_key(&res).is_none() {
                return Err(format!(
                    "SPI 屏幕引脚「{res}」不合法，可填数字/D8/GPIO4 等"));
            }
            Ok((0x3C, dc, cs, res))
        }
        _ => Err(format!(
            "SPI 屏幕接线「{t}」不完整，请填 DC/CS 引脚，如 DC9 CS10 RES8")),
    }
}

/// 内置扩展：通用功能模块（舵机/LED/蜂鸣器/电机/显示屏/
/// 摇杆/WiFi）。积木自带引脚参数、无板型指向；没有可读
/// 状态的不设假传感块，传感块试运行模拟值明说。
/// 开发板不再做模块 app：板子在串口菜单开发板选择器里选，
/// 硬件积木走通用硬件分类。代码模板 {pin}=第一槽（引脚，
/// WiFi 连接为名称）、{param}=第二槽/单槽参数。
pub(crate) fn builtin_extensions() -> Vec<Extension> {
    vec![
        Extension { id: "servo".into(), name: "舵机".into(),
            description: "舵机角度与速度控制（引脚参数，通用）".into(), category: "运动控制".into(), icon: "舵".into(), tags: "舵机 角度 速度 引脚 servo".into(),
            available: true, colour: [63, 81, 181], sections: vec![
            ExtensionSection { title: "舵机控制".into(), blocks: vec![
                ExtensionBlock::stmt("ext_servo_angle", "舵机转到 引脚 角度", "servo.angle(\"{pin}\", {param})").with_default("90"),
                ExtensionBlock::stmt("ext_servo_speed", "舵机速度 引脚 速度", "servo.speed(\"{pin}\", {param})").with_default("50"),
                ExtensionBlock::stmt("ext_servo_stop", "舵机停止 引脚", "servo.stop(\"{param}\")").with_default("9"),
            ]},
        ]},
        // LED 是通用模块：积木自带引脚参数（默认 48 可改），
        // 不指向具体板子；灯没有可读状态，不设假传感块
        Extension { id: "led".into(), name: "LED灯".into(),
            description: "RGB LED/灯带颜色与亮度（引脚参数，通用）".into(), category: "声光显示".into(), icon: "灯".into(), tags: "LED 灯 光 颜色 亮度 灯带 引脚".into(),
            available: true, colour: [255, 193, 7], sections: vec![
            ExtensionSection { title: "基础控制".into(), blocks: vec![
                ExtensionBlock::stmt("ext_led_on", "点亮LED 引脚", "led.on(\"{param}\")").with_default("48"),
                ExtensionBlock::stmt("ext_led_off", "熄灭LED 引脚", "led.off(\"{param}\")").with_default("48"),
                ExtensionBlock::stmt_text("ext_led_color", "设置LED颜色 引脚 色值", "led.set_color(\"{pin}\", {param})").with_default("#FF0000"),
                ExtensionBlock::stmt("ext_led_set_brightness", "设置LED亮度 引脚 亮度", "led.set_brightness(\"{pin}\", {param})").with_default("128"),
            ]},
        ]},
        Extension { id: "buzzer".into(), name: "蜂鸣器".into(),
            description: "蜂鸣器频率控制（引脚参数，通用）".into(), category: "声光显示".into(), icon: "音".into(), tags: "蜂鸣器 声音 频率 引脚 buzzer".into(),
            available: true, colour: [156, 39, 176], sections: vec![
            ExtensionSection { title: "声音控制".into(), blocks: vec![
                ExtensionBlock::stmt("ext_buzzer_beep", "蜂鸣 引脚 频率", "buzzer.beep(\"{pin}\", {param})").with_default("440"),
                ExtensionBlock::stmt("ext_buzzer_stop", "停止蜂鸣 引脚", "buzzer.stop(\"{param}\")").with_default("8"),
            ]},
        ]},
        Extension { id: "motor".into(), name: "电机".into(),
            description: "直流电机 PWM 转动/反转/停止（引脚参数，通用）".into(), category: "运动控制".into(), icon: "电".into(), tags: "电机 马达 转动 反转 PWM 引脚 motor".into(),
            available: true, colour: [121, 85, 72], sections: vec![
            ExtensionSection { title: "电机控制".into(), blocks: vec![
                ExtensionBlock::stmt("ext_motor_run", "电机转动 引脚 速度", "motor.run(\"{pin}\", {param})").with_default("50"),
                ExtensionBlock::stmt("ext_motor_reverse", "电机反转 引脚 速度", "motor.reverse(\"{pin}\", {param})").with_default("50"),
                ExtensionBlock::stmt("ext_motor_stop", "电机停止 引脚", "motor.stop(\"{param}\")").with_default("5"),
            ]},
        ]},
        Extension { id: "display".into(), name: "显示屏".into(),
            description: "SSD1306 通用显示屏：协议 I2C/SPI、分辨率、地址/引脚可设，文本/数字/清屏/亮度".into(), category: "声光显示".into(), icon: "屏".into(), tags: "显示屏 屏幕 OLED SSD1306 I2C SPI 分辨率 地址 引脚 文本 display".into(),
            available: true, colour: [0, 150, 136], sections: vec![
            ExtensionSection { title: "屏幕设置".into(), blocks: vec![
                ExtensionBlock::stmt_text("ext_display_config", "屏幕设置 协议 分辨率", "display.config(\"{pin}\", {param})").with_default("128×64"),
                ExtensionBlock::stmt_text("ext_display_wiring", "屏幕接线 地址/引脚", "display.wiring({param})").with_default("0x3C"),
            ]},
            ExtensionSection { title: "屏幕显示".into(), blocks: vec![
                ExtensionBlock::stmt_text("ext_display_text", "屏幕显示文本", "display.show_text({param})").with_default("Hello"),
                ExtensionBlock::stmt("ext_display_number", "屏幕显示数字", "display.show_number({param})").with_default("0"),
                ExtensionBlock::stmt_no_param("ext_display_clear", "清屏", "display.clear()"),
                ExtensionBlock::stmt("ext_display_brightness", "设置屏幕亮度", "display.set_brightness({param})").with_default("128"),
            ]},
        ]},
        Extension { id: "joystick".into(), name: "摇杆".into(),
            description: "摇杆 X/Y 轴模拟读与按下数字读（引脚参数；试运行为模拟值）".into(), category: "感知输入".into(), icon: "杆".into(), tags: "摇杆 按键 手柄 引脚 joystick".into(),
            available: true, colour: [255, 87, 34], sections: vec![
            ExtensionSection { title: "摇杆读数".into(), blocks: vec![
                ExtensionBlock::sensor("ext_joy_x", "摇杆X轴 引脚",
                    "joystick.x(\"{pin}\")", 512.0).with_param().with_default("A0"),
                ExtensionBlock::sensor("ext_joy_y", "摇杆Y轴 引脚",
                    "joystick.y(\"{pin}\")", 512.0).with_param().with_default("A1"),
                ExtensionBlock::bool_sensor("ext_joy_pressed", "摇杆按下 引脚",
                    "joystick.pressed(\"{pin}\")", false).with_param().with_default("2"),
            ]},
        ]},
        Extension { id: "wifi".into(), name: "WiFi".into(),
            description: "连接 WiFi、断开与信号检测（ESP32；试运行为模拟）".into(), category: "通信物联网".into(), icon: "网".into(), tags: "WiFi 物联网 网络 连接 信号 IoT".into(),
            available: true, colour: [33, 150, 243], sections: vec![
            ExtensionSection { title: "网络连接".into(), blocks: vec![
                ExtensionBlock::stmt_text("ext_wifi_connect", "连接WiFi 名称 密码", "wifi.connect(\"{pin}\", {param})"),
                ExtensionBlock::stmt_no_param("ext_wifi_disconnect", "断开WiFi", "wifi.disconnect()"),
                ExtensionBlock::bool_sensor("ext_wifi_connected", "WiFi已连接", "wifi.is_connected()", false),
                ExtensionBlock::sensor("ext_wifi_signal", "WiFi信号强度", "wifi.signal_strength()", -60.0),
            ]},
        ]},
    ]
}

/// AI/外部导入的自定义扩展（动态注册，持久化在 settings.json）。
/// 与内置扩展合并出现在模块面板，积木定义进同一注册表。
pub(crate) fn custom_extensions_store()
    -> &'static std::sync::RwLock<Vec<Extension>> {
    use std::sync::{OnceLock, RwLock};
    static STORE: OnceLock<RwLock<Vec<Extension>>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(Vec::new()))
}

/// 全部扩展：内置功能模块 + AI/外部导入的自定义扩展。
pub(crate) fn all_extensions() -> Vec<Extension> {
    let mut exts = builtin_extensions();
    if let Ok(custom) = custom_extensions_store().read() {
        exts.extend(custom.iter().cloned());
    }
    exts
}

/// 扩展积木注册表：kind -> 定义（含所属扩展 id）。
/// Block 的形状/代码生成/试运行都查这里，动态注册后立即生效，
/// 无需重启（已保存自定义扩展启动恢复即走这里）。
pub(crate) fn ext_registry()
    -> &'static std::sync::RwLock<HashMap<String, ExtensionBlock>> {
    use std::sync::{OnceLock, RwLock};
    static REGISTRY: OnceLock<RwLock<HashMap<String, ExtensionBlock>>> =
        OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut map = HashMap::new();
        for ext in builtin_extensions() {
            for sec in &ext.sections {
                for b in &sec.blocks {
                    let mut def = b.clone();
                    def.extension_id = ext.id.clone();
                    map.insert(def.kind.clone(), def);
                }
            }
        }
        RwLock::new(map)
    })
}

pub(crate) fn ext_block_def(kind: &str) -> Option<ExtensionBlock> {
    // 快速路径：核心积木不查表防掉帧；扩展 kind 约定以 ext_ 开头
    if !kind.starts_with("ext_") { return None; }
    ext_registry().read().ok()?.get(kind).cloned()
}

/// 动态注册一个已校验的扩展：积木定义进注册表、扩展进自定义表
/// （同 id 替换旧版）。调用方负责持久化与启用。
pub(crate) fn register_extension(ext: &Extension) {
    if let Ok(mut registry) = ext_registry().write() {
        for sec in &ext.sections {
            for b in &sec.blocks {
                let mut def = b.clone();
                def.extension_id = ext.id.clone();
                registry.insert(def.kind.clone(), def);
            }
        }
    }
    if let Ok(mut store) = custom_extensions_store().write() {
        store.retain(|e| e.id != ext.id);
        store.push(ext.clone());
    }
}

pub(crate) fn extension_name(id: &str) -> String {
    all_extensions().into_iter().find(|e| e.id == id)
        .map(|e| e.name).unwrap_or_else(|| id.to_string())
}

/// GitHub 模块导入：把用户粘贴的链接换算成可直接拉取的模块
/// JSON 地址。独立模块仓库在根目录放 robotblocks-extension.json
/// （或 extension.json），内容就是 Extension 结构；也可以直接贴
/// 仓库里某个 .json 文件的 blob/raw 链接。只认 github.com /
/// raw.githubusercontent.com / api.github.com 的 https 链接，
/// 不跟任意站点走，防把导入框变成任意地址请求器。
pub(crate) fn github_module_urls(input: &str)
    -> Result<Vec<String>, String> {
    let mut url = input.trim().to_string();
    if let Some(rest) = url.strip_prefix("git@github.com:") {
        url = format!("https://github.com/{rest}");
    } else if url.starts_with("github.com/")
        || url.starts_with("www.github.com/") {
        url = format!("https://{url}");
    }
    // 查询串/锚点与模块文件无关，截掉
    if let Some(i) = url.find(|c| c == '?' || c == '#') { url.truncate(i); }
    while url.ends_with('/') { url.pop(); }
    let rest = url.strip_prefix("https://").ok_or_else(||
        "导入链接须是 https 的 GitHub 链接，如 https://github.com/作者/仓库"
            .to_string())?;
    let (host, path) = rest.split_once('/').ok_or_else(||
        "链接里缺少仓库路径，如 https://github.com/作者/仓库".to_string())?;
    let segs: Vec<&str> = path.split('/').filter(|x| !x.is_empty()).collect();
    let seg_ok = |x: &str| !x.is_empty() && x != "." && x != ".."
        && x.chars().all(|c| c.is_ascii_alphanumeric()
            || matches!(c, '-' | '_' | '.'));
    match host {
        "raw.githubusercontent.com" => {
            if segs.len() >= 4 && segs[0..2].iter().all(|x| seg_ok(x))
                && path.ends_with(".json") {
                Ok(vec![url])
            } else {
                Err("raw 链接须指向仓库里的 .json 模块文件".into())
            }
        }
        "api.github.com" => {
            if segs.len() >= 5 && segs[0] == "repos"
                && segs[3] == "contents" && path.ends_with(".json") {
                Ok(vec![url])
            } else {
                Err("api 链接须指向仓库 contents 里的 .json 模块文件".into())
            }
        }
        "github.com" | "www.github.com" => {
            if segs.len() < 2 || !seg_ok(segs[0]) {
                return Err("链接里缺少作者/仓库，如 https://github.com/作者/仓库"
                    .into());
            }
            let owner = segs[0];
            let repo = segs[1].strip_suffix(".git").unwrap_or(segs[1]);
            if !seg_ok(repo) {
                return Err("仓库名不合法".into());
            }
            if segs.len() == 2 {
                // 仓库主页：读根目录模块文件（contents 接口免猜分支名）
                return Ok(["robotblocks-extension.json", "extension.json"]
                    .iter().map(|f| format!(
                        "https://api.github.com/repos/{owner}/{repo}/contents/{f}"))
                    .collect());
            }
            match segs[2] {
                "blob" | "raw" if segs.len() >= 5
                    && path.ends_with(".json") => Ok(vec![format!(
                    "https://raw.githubusercontent.com/{owner}/{repo}/{}",
                    segs[3..].join("/"))]),
                "tree" if segs.len() >= 4 => Ok(
                    ["robotblocks-extension.json", "extension.json"]
                    .iter().map(|f| format!(
                        "https://raw.githubusercontent.com/{owner}/{repo}/{}/{f}",
                        segs[3..].join("/"))).collect()),
                _ => Err("只支持仓库主页链接，或仓库里 .json 模块文件的链接"
                    .into()),
            }
        }
        _ => Err("只支持 GitHub 链接（github.com），如 https://github.com/作者/仓库"
            .into()),
    }
}

/// 解析并校验独立模块 JSON：GitHub 与本地文件导入共用。
/// 只接受积木定义数据，不执行模块文件里的任何代码。
pub(crate) fn parse_module_json(text: &str, existing: &[Extension],
                                default_category: &str,
                                default_tags: &str,
                                parse_hint: &str)
    -> Result<Extension, String> {
    if text.len() > 512 * 1024 {
        return Err("模块文件超过 512KB，已拒绝导入".into());
    }
    let mut ext: Extension = serde_json::from_str(text)
        .map_err(|e| format!("模块 JSON 解析失败：{e}{parse_hint}"))?;
    if ext.category.trim().is_empty() {
        ext.category = default_category.into();
    }
    if ext.icon.trim().is_empty() {
        ext.icon = ext.name.trim().chars().next()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "模".into());
    }
    if ext.tags.trim().is_empty() {
        ext.tags = default_tags.into();
    }
    validate_ai_extension(ext, existing)
}

/// 从本地 .json 文件导入独立模块：与 GitHub 导入同一大小上限
/// 和校验；existing 由调用方剔除可替换的已导入自定义模块，
/// 故重复导入同 id 是更新，与内置模块撞 id 仍拒绝。
pub(crate) fn load_local_module(path: &std::path::Path,
                                existing: &[Extension])
    -> Result<Extension, String> {
    let is_json = path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("json"))
        .unwrap_or(false);
    if !is_json {
        return Err("请选择 .json 模块文件".into());
    }
    let size = std::fs::metadata(path)
        .map_err(|e| format!("读取模块文件失败：{e}"))?.len();
    if size > 512 * 1024 {
        return Err("模块文件超过 512KB，已拒绝导入".into());
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("读取模块文件失败：{e}"))?;
    parse_module_json(&text, existing, "本地导入", "本地 自定义",
        "（文件内容须为模块定义 JSON，如 robotblocks-extension.json）")
}

/// 从 GitHub 拉取并校验一个独立模块：大小封顶、JSON 须为
/// Extension 结构、积木定义走与 AI/外部导入同一套校验
/// （id/kind 唯一、ext_ 前缀、模板占位、模拟值），不合格整段
/// 拒绝不注册。existing 由调用方剔除可替换的已导入自定义模块，
/// 故重复导入同 id 是更新；与内置模块撞 id 仍拒绝。
/// 模块只是积木定义数据，不下载/执行仓库里的任何代码。
pub(crate) fn fetch_github_module(input: &str, existing: &[Extension])
    -> Result<Extension, String> {
    use std::io::Read;
    let urls = github_module_urls(input)?;
    let mut last_err = String::new();
    for url in &urls {
        let resp = ureq::get(url)
            .set("User-Agent", "RobotBlocks")
            .set("Accept", "application/vnd.github.raw+json")
            .timeout(std::time::Duration::from_secs(15))
            .call();
        match resp {
            Ok(resp) => {
                let mut text = String::new();
                resp.into_reader().take(512 * 1024 + 1)
                    .read_to_string(&mut text)
                    .map_err(|e| format!("读取模块文件失败：{e}"))?;
                return parse_module_json(&text, existing,
                    "GitHub导入", "GitHub 自定义",
                    "（仓库根目录须放 robotblocks-extension.json，内容为模块定义）");
            }
            Err(ureq::Error::Status(404, _)) => {
                last_err = "仓库里没找到模块文件：根目录须放                     robotblocks-extension.json（或 extension.json），                    也可以直接贴模块 .json 文件的链接".into();
            }
            Err(ureq::Error::Status(code, _)) => {
                return Err(format!(
                    "GitHub 返回 {code}，检查链接是否正确、仓库是否公开"));
            }
            Err(e) => {
                return Err(format!("连接 GitHub 失败：{e}"));
            }
        }
    }
    Err(last_err)
}

/// 最近使用：置顶去重，最多保留 5 个
pub(crate) fn push_recent(recent: &mut Vec<String>, id: &str) {
    recent.retain(|x| x != id);
    recent.insert(0, id.to_string());
    recent.truncate(5);
}

/// 递归收集积木链里用到的扩展积木 kind（去重保序）
pub(crate) fn collect_ext_kinds(block: &Block, out: &mut Vec<String>) {
    if ext_block_def(&block.kind).is_some() && !out.contains(&block.kind) {
        out.push(block.kind.clone());
    }
    for child in [&block.next, &block.body, &block.body2,
                  &block.input, &block.input2] {
        if let Some(c) = child { collect_ext_kinds(c, out); }
    }
}

/// 画布上全部显示屏设置/接线块（下载前校验用）
pub(crate) fn display_setup_blocks(canvas: &[Block])
    -> Vec<&Block> {
    fn walk<'a>(b: &'a Block, out: &mut Vec<&'a Block>) {
        if matches!(b.kind.as_str(),
                    "ext_display_config" | "ext_display_wiring") {
            out.push(b);
        }
        for child in [&b.next, &b.body, &b.body2,
                      &b.input, &b.input2] {
            if let Some(c) = child { walk(c, out); }
        }
    }
    let mut out = Vec::new();
    for b in canvas { walk(b, &mut out); }
    out
}

pub(crate) fn ext_kinds_in_canvas(canvas: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in canvas { collect_ext_kinds(b, &mut out); }
    out
}

/// 未知扩展积木（旧程序里已删除的模块积木等）：kind 以
/// ext_ 开头但注册表查不到。下载/试运行据此真报错点名，
/// 不崩、不静默丢弃。返回 (kind, label) 去重保序。
pub(crate) fn collect_unknown_ext_kinds(
    block: &Block, out: &mut Vec<(String, String)>) {
    if block.kind.starts_with("ext_")
        && ext_block_def(&block.kind).is_none()
        && !out.iter().any(|(k, _)| k == &block.kind) {
        out.push((block.kind.clone(), block.label.clone()));
    }
    for child in [&block.next, &block.body, &block.body2,
                  &block.input, &block.input2] {
        if let Some(c) = child { collect_unknown_ext_kinds(c, out); }
    }
}

pub(crate) fn unknown_ext_kinds_in_canvas(
    canvas: &[Block]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for b in canvas { collect_unknown_ext_kinds(b, &mut out); }
    out
}

/// 画布（含嵌套/嵌入）是否用到通用硬件积木：生成代码加 hw 占位说明、
/// 试运行加模拟提示的依据
pub(crate) fn block_has_hw(block: &Block) -> bool {
    block.kind.starts_with("hw_")
        || [&block.next, &block.body, &block.body2,
            &block.input, &block.input2]
            .iter().any(|c| c.as_ref().map(|b| block_has_hw(b))
                           .unwrap_or(false))
}

/// 模块面板拖动区判定：标题栏（除关闭按钮）/空白区/左缘，
/// 控件区不在内，不抢按钮、输入框、列表滚动。
pub(crate) fn ext_panel_drag_zone(pointer: egui::Pos2, rect: egui::Rect,
                       blank: &[egui::Rect]) -> bool {
    if !rect.contains(pointer) { return false; }
    // 标题栏可拖，但顶部 8px 是缩放带、右端是关闭按钮，都不抢拖动；
    // 左缘同理归缩放（旧版左缘拖动抢了左缩放手柄，左/上缩放失效）。
    let title = pointer.y > rect.top() + 8.0
        && pointer.y <= rect.top() + 30.0
        && pointer.x > rect.left() + 8.0
        && pointer.x <= rect.right() - 36.0;
    title || blank.iter().any(|r| r.contains(pointer))
}

/// 面板几何量化到整像素：位置/尺寸/chrome 每帧实测回写时，
/// 分数像素会在鼠标移动触发的重绘里来回跳（egui 按物理像素
/// 取整窗口矩形，回写值与设定值差半个像素，下一帧又跳回去），
/// 居中的标题文字随之抖动。量化后设定值=回写值，帧间恒定。
pub(crate) fn ext_panel_snap_pos(pos: egui::Pos2) -> egui::Pos2 {
    egui::pos2(pos.x.round(), pos.y.round())
}

pub(crate) fn ext_panel_snap_size(size: egui::Vec2) -> egui::Vec2 {
    egui::vec2(size.x.round(), size.y.round())
}

/// 模块面板三点：独立排在三个子面板页签之上，整组与顶部标题
/// 一样按窗口外框中心居中。横向锚点必须是外框中心，不能用
/// 内容行实测中心：内容区宽度随子面板变化（AI 配置页滚动条/
/// 内容较窄时内容行右缘缩进约 27px），行中心随之左移，三点
/// 就偏离标题中心（截图实测偏 16px）；外框中心只随窗口位置/
/// 宽度变，切换子面板不偏移。纵向仍取预留拖动行中心。
/// 调用方传外框中心 x = 状态面板左 + 状态外框宽/2：只由
/// 拖动/缩放改的状态几何决定，不用实测外框宽（实测随页签
/// 内容撑缩且滞后一帧，标题与三点会随切换抖动）。
/// 尺寸固定 84x20；左上量化整像素：半像素时三点会抖。
pub(crate) fn ext_panel_tab_dots_rect(row_rect: egui::Rect,
                                      frame_center_x: f32)
                                      -> egui::Rect {
    let center = egui::pos2(frame_center_x, row_rect.center().y);
    let r = egui::Rect::from_center_size(center,
                                         egui::vec2(84.0, 20.0));
    egui::Rect::from_min_size(ext_panel_snap_pos(r.min), r.size())
}

/// 三点与三个子面板一一对应：只有当前选中的那个发光，
/// 未选中的灯灭。顺序与页签一致：模块 / AI 配置 / 代码反向。
pub(crate) fn ext_panel_tab_dot_on(tab: &str, index: usize) -> bool {
    matches!((tab, index),
             ("modules", 0) | ("ai_config", 1) | ("code", 2))
}

/// 面板缩放方向位：左1 右2 上4 下8。指针落在边缘 8px 带内（含外侧 4px，
/// 画布已按 expand(8) 屏蔽，不会被画布抢走）即对应方向，角部双向。
pub(crate) fn ext_panel_resize_dirs(pointer: egui::Pos2, rect: egui::Rect) -> u8 {
    if !rect.expand(4.0).contains(pointer) { return 0; }
    let mut dirs = 0u8;
    if pointer.x <= rect.left() + 8.0 { dirs |= 1; }
    if pointer.x >= rect.right() - 8.0 { dirs |= 2; }
    if pointer.y <= rect.top() + 8.0 { dirs |= 4; }
    if pointer.y >= rect.bottom() - 8.0 { dirs |= 8; }
    dirs
}

/// 按起始矩形 + 指针总位移算缩放后矩形（绝对定位，不累增量不丢帧）：
/// 左/上缩放同步移动左上，右/下只改尺寸；只钳最小 560x420。
/// 不再按屏幕尺寸封顶：旧版 size.min(screen) 在面板已接近屏高时
/// 往下拉边框被封顶卡住、不在鼠标上（上/左由 current_pos 锚定不受影响，
/// 故只有下边最明显）。边框 = 起始边 + 总位移，与鼠标抓取偏移恒定。
pub(crate) fn ext_panel_resized_rect(start: egui::Rect, dirs: u8,
                          delta: egui::Vec2) -> egui::Rect {
    panel_resized_rect(start, dirs, delta, egui::vec2(560.0, 420.0))
}

/// 同上，通用版：串口监视等小面板传自己的最小尺寸，
/// 缩放算法与模块面板完全一致（边框跟鼠标、不被屏幕封顶）。
pub(crate) fn panel_resized_rect(start: egui::Rect, dirs: u8,
                      delta: egui::Vec2, min_size: egui::Vec2)
                      -> egui::Rect {
    let (mut min, mut max) = (start.min, start.max);
    if dirs & 1 != 0 { min.x = (start.left() + delta.x)
        .min(start.right() - min_size.x); }
    if dirs & 2 != 0 { max.x = (start.right() + delta.x)
        .max(start.left() + min_size.x); }
    if dirs & 4 != 0 { min.y = (start.top() + delta.y)
        .min(start.bottom() - min_size.y); }
    if dirs & 8 != 0 { max.y = (start.bottom() + delta.y)
        .max(start.top() + min_size.y); }
    egui::Rect::from_min_max(min, max)
}

/// egui 0.29 的 Window::fixed_size 是内尺寸（不含 frame 边距），
/// 而 ext_panel_size / 缩放矩形是外框尺寸。旧版把外框尺寸直接喂
/// fixed_size，实际外框 = 设定值 + 边距，缩放一开始下边就跳到
/// 鼠标下方一截（纵向还叠加内容 min 高 panel-48 对标题栏的估算误差）。
/// chrome = 实际外框 - fixed_size（frame 边距+标题栏，样式
/// 常量），fixed_size = 目标外框 - chrome，外框即与目标一致。
/// 只许首帧校准一次后冻结（ext_panel_calibrate_chrome）：
/// 每帧实测回写会把页签内容撑缩误记成 chrome 变化，与
/// 内容 min 尺寸叠成反馈振荡，标题/三点随切换抖动。
pub(crate) fn ext_panel_fixed_size(outer: egui::Vec2, chrome: egui::Vec2)
                        -> egui::Vec2 {
    ext_panel_snap_size(egui::vec2((outer.x - chrome.x).max(200.0),
               (outer.y - chrome.y).max(160.0)))
}

/// chrome 校准冻结：未校准时实测一次并置位，已校准后无论
/// 实测外框被内容撑成什么样都原样返回，断开反馈回路。
pub(crate) fn ext_panel_calibrate_chrome(chrome: egui::Vec2,
                            calibrated: bool,
                            rect_size: egui::Vec2,
                            fixed_used: egui::Vec2)
                            -> (egui::Vec2, bool) {
    if calibrated {
        (chrome, true)
    } else {
        (ext_panel_measure_chrome(rect_size, fixed_used), true)
    }
}

pub(crate) fn ext_panel_measure_chrome(rect_size: egui::Vec2,
                            fixed_used: egui::Vec2) -> egui::Vec2 {
    ext_panel_snap_size(egui::vec2(
        (rect_size.x - fixed_used.x).clamp(0.0, 80.0),
        (rect_size.y - fixed_used.y).clamp(0.0, 80.0)))
}

/// 面板位置钳制：标题栏始终留在屏幕内可抓回，不丢面板。
/// 结果量化整像素，拖动/静止时标题文字不落在半像素上抖。
pub(crate) fn clamp_ext_panel_pos(pos: egui::Pos2, size: egui::Vec2,
                       screen: egui::Rect) -> egui::Pos2 {
    ext_panel_snap_pos(egui::pos2(
        pos.x.clamp(screen.left() - size.x + 90.0, screen.right() - 90.0),
        pos.y.clamp(screen.top(), screen.bottom() - 42.0)))
}

// ---------- 模块面板 / AI 扩展接口 / 代码反向生成 ----------
// 模块面板：GitHub 链接导入 + 应用面板式模块网格，未开通禁用启用。

/// 积木链总块数（含嵌套腔与嵌入表达式），预览确认时报给用户
pub(crate) fn count_blocks_recursive(block: &Block) -> usize {
    1 + [&block.next, &block.body, &block.body2,
         &block.input, &block.input2].iter()
        .filter_map(|b| b.as_deref())
        .map(count_blocks_recursive).sum::<usize>()
}

/// 批量清理锁定槽误嵌（打开项目/恢复自动保存时调用）：
/// 弹出的表达式放到原链右侧，不静默吞掉。
pub(crate) fn sanitize_locked_slots(blocks: &mut Vec<Block>) {
    let ejected = eject_locked_from(blocks);
    blocks.extend(ejected);
}

/// 同上但弹出的块交回调用方（模块定义列表不能直接 append，
/// 弹出的表达式应放回画布而不是混进定义列表）
pub(crate) fn eject_locked_from(blocks: &mut Vec<Block>) -> Vec<Block> {
    let mut ejected: Vec<Block> = Vec::new();
    for b in blocks.iter_mut() {
        let (hx, hy, before) = (b.x, b.y, ejected.len());
        b.eject_locked_inputs(&mut ejected);
        for (i, e) in ejected[before..].iter_mut().enumerate() {
            e.x = hx + b.chain_width() + 24.0 + i as f32 * 24.0;
            e.y = hy;
        }
    }
    ejected
}

// ---------- 吸附目标收集 ----------
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SnapKind { Next, Body, Body2, Input, Input2, Before, HeaderInput, AdoptInput, HatNext }

#[derive(Clone)]
pub(crate) struct SnapTarget { pub(crate) head: usize, pub(crate) path: Vec<u8>, pub(crate) kind: SnapKind, pub(crate) rect: egui::Rect, pub(crate) bool_slot: bool, pub(crate) capture: egui::Rect, pub(crate) flex: bool }

impl SnapTarget {
    /// 同一吸附目标的身份（链下标 + 子积木路径 + 种类）：停留计时与
    /// 滞回只认身份，rect 随收集重算不参与比较
    pub(crate) fn same_identity(&self, other: &SnapTarget) -> bool {
        self.head == other.head && self.path == other.path
            && self.kind == other.kind
    }
}

/// 收集一个链上所有可吸附位置（画布坐标，未缩放）
pub(crate) fn collect_targets(block: &Block, origin: egui::Pos2, head: usize,
                   path: &mut Vec<u8>, out: &mut Vec<SnapTarget>) {
    collect_targets_scaled(block, origin, head, path, out, 1.0);
}

/// scale 为嵌入缩放累积：嵌入块按 EMBED_SCALE 缩放绘制，
/// 其内部槽位坐标必须同步缩放，否则深层槽位判定位置与画面错位、吸不进去
pub(crate) fn collect_targets_scaled(block: &Block, origin: egui::Pos2, head: usize,
                          path: &mut Vec<u8>, out: &mut Vec<SnapTarget>,
                          scale: f32) {
    // 把未缩放 rect（以 origin 为基准算出）变换到实际绘制位置
    let sr = |rect: egui::Rect| egui::Rect::from_min_size(
        origin + (rect.min - origin) * scale, rect.size() * scale);
    // 插入到本块上方（自上往下拖到积木顶部吸附）：此前只有链尾/C腔/槽位，
    // 从上方接近积木顶部没有任何目标，只能自下往上接链尾，故方向不对称。
    // 帽子上方不可插入（帽子下方走 HatNext）；表达式不走语句插入。
    // 模块定义同属帽子类型：上方不生成插入目标，独立成链。
    if block.shape() != Shape::Expr && !block.is_hat()
        && !block.is_hat_shape() {
        let top = egui::Rect::from_min_size(origin,
            egui::vec2(block.width(), BLOCK_H) * scale);
        out.push(SnapTarget { head, path: path.clone(),
            kind: SnapKind::Before, rect: top, bool_slot: false , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
    }
    // 帽子下方宽捕获：语句自上而下压到「程序开始」上即接帽子下方，
    // 不必精确停在帽子底边下方；帽子已有链时由链头 Before 插入。
    if block.is_hat() && block.next.is_none() {
        let tail = egui::Rect::from_min_size(
            origin + egui::vec2(0.0, BLOCK_H - 8.0) * scale,
            egui::vec2(block.width(), 32.0) * scale);
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::HatNext,
            rect: tail, bool_slot: false,
            capture: sr(egui::Rect::from_min_size(origin,
                egui::vec2(block.width(), BLOCK_H))),
            flex: false });
    }
    // 独立表达式链头：语句自上而下压过来时把表达式收进语句参数槽，
    // 数学/数据/变量/模块调用表达式/传感器等表达式块也有吸附反应。
    if block.shape() == Shape::Expr && path.is_empty() && block.next.is_none() {
        let r = sr(egui::Rect::from_min_size(origin,
            egui::vec2(block.width(), block.height())));
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::AdoptInput,
            rect: r, bool_slot: block.is_bool_expr(), capture: r,
            flex: matches!(block.kind.as_str(), "var_get" | "module_call_expr") });
    }
    // 双槽表达式左右值槽（比较/逻辑/四则/取项/范围/随机）
    if block.is_binary_expr() {
        let mut lp = path.clone(); lp.push(2);
        let bool_slot = matches!(block.kind.as_str(),
            "logic_and" | "logic_or" | "logic_op");
        // 锁定下拉槽（SPI 总线号）不生成吸附目标，表达式嵌不进去
        if !block.slot_locked(EditField::Left) {
            out.push(SnapTarget { head, path: lp, kind: SnapKind::Input,
                rect: sr(block.cmp_left_rect(origin)), bool_slot, capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        }
        let mut rp = path.clone(); rp.push(3);
        if !block.slot_locked(EditField::Right) {
            out.push(SnapTarget { head, path: rp, kind: SnapKind::Input2,
                rect: sr(block.cmp_right_rect(origin)), bool_slot, capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        }
        // 自上而下：表达式压到双槽块头部上方即入最近的槽，
        // 不必前端小点精确对准槽中心（数学/数据表达式此前无反应主因）
        let header = sr(egui::Rect::from_min_size(origin,
            egui::vec2(block.width(), EXPR_H)));
        if !block.slot_locked(EditField::Left) {
            let mut lp2 = path.clone(); lp2.push(2);
            out.push(SnapTarget { head, path: lp2, kind: SnapKind::HeaderInput,
                rect: sr(block.cmp_left_rect(origin)), bool_slot,
                capture: header, flex: false });
        }
        if !block.slot_locked(EditField::Right) {
            let mut rp2 = path.clone(); rp2.push(3);
            out.push(SnapTarget { head, path: rp2, kind: SnapKind::HeaderInput,
                rect: sr(block.cmp_right_rect(origin)), bool_slot,
                capture: header, flex: false });
        }
    }
    // 单槽表达式槽（非/长度/绝对值/取整/调用表达式）
    if block.is_unary_expr() && !block.slot_locked(EditField::Left) {
        let mut lp = path.clone(); lp.push(2);
        out.push(SnapTarget { head, path: lp, kind: SnapKind::Input,
            rect: sr(block.not_slot_rect(origin)),
            bool_slot: block.kind == "logic_not" , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        let mut lp2 = path.clone(); lp2.push(2);
        out.push(SnapTarget { head, path: lp2, kind: SnapKind::HeaderInput,
            rect: sr(block.not_slot_rect(origin)),
            bool_slot: block.kind == "logic_not",
            capture: sr(egui::Rect::from_min_size(origin,
                egui::vec2(block.width(), EXPR_H))),
            flex: false });
    }
    // 参数槽（语句/C形头部右侧；模块定义参数名槽不吸附表达式）
    // 锁定下拉槽（模式/电平/波特率/触发/定时器编号）不生成吸附
    // 目标：拖表达式压到头部也不入槽，只能点开下拉在写死选项里选
    if block.shape() != Shape::Expr && block.has_param()
        && !block.is_hat_shape()
        && !block.slot_locked(EditField::Value) {
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Input,
            rect: sr(block.slot_rect(origin)),
            bool_slot: block.is_condition_slot() , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        // 自上而下压到语句/C形头部上方即入参数槽（变量/模块/扩展语句同理）
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::HeaderInput,
            rect: sr(block.slot_rect(origin)),
            bool_slot: block.is_condition_slot(),
            capture: sr(egui::Rect::from_min_size(origin,
                egui::vec2(block.width(), BLOCK_H))),
            flex: false });
    }
    // C形内部
    if block.shape() == Shape::CBlock {
        // 腔内已有积木时吸附是接在腔内链尾下方，目标 rect 的 min
        // 必须落在实际落点（已有链底边），否则光圈画在腔顶与落点错位
        let body_taken = block.body.as_ref()
            .map(|b| b.chain_height()).unwrap_or(0.0);
        let inner = egui::Rect::from_min_size(
            origin + egui::vec2(INDENT, BLOCK_H + body_taken) * scale,
            egui::vec2(block.width() - INDENT, BLOCK_H) * scale);
        out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Body, rect: inner, bool_slot: false , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
        if let Some(body) = &block.body {
            path.push(1);
            collect_targets_scaled(body,
                origin + egui::vec2(INDENT, BLOCK_H) * scale,
                head, path, out, scale);
            path.pop();
        }
        // if-else/elif 第二腔（否则分支）
        if block.has_else_branch() {
            let body2_taken = block.body2.as_ref()
                .map(|b| b.chain_height()).unwrap_or(0.0);
            let inner2 = egui::Rect::from_min_size(
                origin + (block.body2_offset()
                    + egui::vec2(0.0, body2_taken)) * scale,
                egui::vec2(block.width() - INDENT, BLOCK_H) * scale);
            out.push(SnapTarget { head, path: path.clone(),
                kind: SnapKind::Body2, rect: inner2, bool_slot: false , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
            if let Some(body2) = &block.body2 {
                path.push(4);
                collect_targets_scaled(body2, origin + block.body2_offset() * scale,
                                       head, path, out, scale);
                path.pop();
            }
        }
    }
    let input_field = if block.is_binary_expr() || block.is_unary_expr() {
        EditField::Left
    } else { EditField::Value };
    if let Some(e) = &block.input {
        if !block.slot_locked(input_field) {
        let eo = origin + (block.input_origin(origin) - origin) * scale;
        path.push(2);
        collect_targets_scaled(e, eo, head, path, out, scale * EMBED_SCALE);
        path.pop();
        }
    }
    if let Some(e) = &block.input2 {
        if !block.slot_locked(EditField::Right) {
            let eo = origin + (block.input2_origin(origin) - origin) * scale;
            path.push(3);
            collect_targets_scaled(e, eo, head, path, out, scale * EMBED_SCALE);
            path.pop();
        }
    }
    // 链尾底部（next）：判定区收紧，只覆盖尾部下方一小条
    match &block.next {
        Some(next) => {
            path.push(0);
            collect_targets_scaled(next,
                origin + egui::vec2(0.0, block.height()) * scale,
                head, path, out, scale);
            path.pop();
        }
        None => {
            // 模块定义底栏无凸口：下方不生成链尾目标，不能往定义下接链
            if block.shape() != Shape::Expr && !block.is_hat_shape() {
                let tail = egui::Rect::from_min_size(
                    origin + egui::vec2(0.0, block.height() - 8.0) * scale,
                    egui::vec2(block.width(), 32.0) * scale);
                out.push(SnapTarget { head, path: path.clone(), kind: SnapKind::Next, rect: tail, bool_slot: false , capture: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO), flex: false });
            }
        }
    }
}

/// 吸附锚点按方向取对应边的中点，不用整块/几何中心判定：
/// 插入槽位取左缘中点（左侧居中）、向上插入取底边中点（下方居中）、
/// 向下接链/入腔取顶边中点（上方居中）、收纳表达式取底边中点。
/// 这样判定点就是实际贴合的那条边，横向拖偏时不会靠左上角误判。
pub(crate) fn snap_anchor_for(kind: SnapKind, drag: &Block,
                   drag_pos: egui::Pos2) -> egui::Pos2 {
    let w = drag.chain_width();
    let h = drag.chain_height();
    match kind {
        // 插入参数槽：左缘垂直居中
        SnapKind::Input | SnapKind::Input2 | SnapKind::HeaderInput =>
            drag_pos + egui::vec2(2.0, drag.height() / 2.0),
        // 插入到目标上方 / 压到表达式上方收纳：底边水平居中
        SnapKind::Before | SnapKind::AdoptInput =>
            drag_pos + egui::vec2(w / 2.0, h),
        // 接到链尾/帽子下方、进入 C 腔：顶边水平居中
        SnapKind::Next | SnapKind::HatNext
        | SnapKind::Body | SnapKind::Body2 =>
            drag_pos + egui::vec2(w / 2.0, 0.0),
    }
}

/// 吸附容差按大小等比缩放：大块插小目标容差等比减小（防大块
/// 一蹭就误吸），小块吸大目标容差等比放大（小块好对准）。
/// ratio = 目标尺寸 / 拖拽尺寸，钳制 0.7..1.15：只微调，
/// 不再把容差放大到老远就吸。
pub(crate) fn snap_size_ratio(target_size: egui::Vec2, drag: &Block) -> f32 {
    let dw = drag.chain_width().max(1.0);
    let dh = drag.chain_height().max(1.0);
    let rx = target_size.x.max(1.0) / dw;
    let ry = target_size.y.max(1.0) / dh;
    (rx * ry).sqrt().clamp(0.7, 1.15)
}

/// 在候选目标中选最近的一个吸附：前端小点到「理想对齐点」的距离判定，
/// 四方向对称（上/下/左/右接近同等容差）。
/// 旧版用小点到目标 rect 的距离：rect 与理想对齐点不对称
/// （链尾 rect 下缘只比理想点低 2px、上缘高 30px；C腔下缘只低 6px），
/// 自下往上松手时小点刚进 rect 就吸，自上往下则容易冲过下缘判定失效。
/// 改为小点与理想对齐点的欧氏距离，容差内最近优先；
/// 同距优先参数槽 > C腔 > 链尾。判定仍小范围，不吸到别处。
/// 排名严格就近：宽捕获区只决定资格（区内可吸），名次按锚点到
/// 理想落点的真实欧氏距离，远处宽捕获目标不得抢赢就近目标。
pub(crate) fn find_snap(targets: &[SnapTarget], drag: &Block,
             drag_pos: egui::Pos2) -> Option<SnapTarget> {
    find_snap_zoom(targets, drag, drag_pos, 1.0)
}

/// zoom 版：容差保持屏幕像素恒定（画布容差 = 屏幕容差 / zoom），
/// 缩小视图时不至于吸不上、放大时不误吸
pub(crate) fn find_snap_zoom(targets: &[SnapTarget], drag: &Block,
             drag_pos: egui::Pos2, zoom: f32) -> Option<SnapTarget> {
    snap_candidate(targets, drag, drag_pos, zoom, 1.0).map(|h| h.target)
}

/// 接近中的吸附候选（动感反馈用）：radius_factor > 1 时在真正吸附
/// 容差外就提前给出候选，strength 随距离 0→1。动态框停留越久
/// 强度越大、松手容差越大（见 SnapDwell / find_snap_dwell）。
#[derive(Clone)]
pub(crate) struct SnapHint {
    pub(crate) target: SnapTarget,
    pub(crate) strength: f32, // 0 刚进入提示圈，1 已在吸附容差内
    pub(crate) score: f32,    // 锚点到理想落点的真实距离 + 种类 tie-break
    pub(crate) gate: f32,     // 资格距离（宽捕获区内为 0，其余切比雪夫）
    pub(crate) limit: f32,    // 本目标基础吸附容差（画布坐标）
}

/// 吸附停留（dwell）状态：动态框在同一目标上出现得越久，吸附强度
/// 越大。强度 0→1 用 smoothstep 在约 0.45 秒内爬满：刚扫过目标时
/// 几乎不加成（防误吸），停住确认后松手容差扩大、目标不易被抢。
pub(crate) struct SnapDwell {
    pub(crate) target: Option<SnapTarget>,
    pub(crate) since: f64, // 动态框首次出现在该目标上的时刻（ctx time）
}

pub(crate) const SNAP_DWELL_FULL_SECS: f64 = 0.45;
/// 停留满格时松手容差倍率上限（与提示圈 1.6 倍一致，不吸到框外）
pub(crate) const SNAP_DWELL_MAX_RADIUS: f32 = 1.6;

impl SnapDwell {
    pub(crate) fn new() -> Self { Self { target: None, since: 0.0 } }
    pub(crate) fn clear(&mut self) { self.target = None; }
    /// 当前停留强度 0..1（无目标为 0）
    pub(crate) fn strength(&self, now: f64) -> f32 {
        if self.target.is_none() { return 0.0; }
        let t = ((now - self.since) / SNAP_DWELL_FULL_SECS)
            .clamp(0.0, 1.0) as f32;
        t * t * (3.0 - 2.0 * t) // smoothstep：起步慢、中间快、满格稳
    }
    /// 每帧喂入当前动态框目标：同一目标续计，换目标重新计时，
    /// 无框清零。返回更新后的强度（供动态框视觉加粗/增亮）。
    pub(crate) fn observe(&mut self, hint: Option<&SnapHint>,
                          now: f64) -> f32 {
        match hint {
            Some(h) => {
                let same = self.target.as_ref()
                    .map(|t| t.same_identity(&h.target)).unwrap_or(false);
                if !same {
                    self.target = Some(h.target.clone());
                    self.since = now;
                }
            }
            None => self.clear(),
        }
        self.strength(now)
    }
    /// 松手容差倍率：1.0 起步，停留越久越大，满格 1.6（提示圈边缘）
    pub(crate) fn release_radius(&self, now: f64) -> f32 {
        1.0 + (SNAP_DWELL_MAX_RADIUS - 1.0) * self.strength(now)
    }
}

pub(crate) fn snap_candidate(targets: &[SnapTarget], drag: &Block,
             drag_pos: egui::Pos2, zoom: f32,
             radius_factor: f32) -> Option<SnapHint> {
    snap_candidates(targets, drag, drag_pos, zoom, radius_factor)
        .into_iter().next()
}

/// 全部候选按就近 score 升序（停留滞回要在候选间比较新旧目标）
pub(crate) fn snap_candidates(targets: &[SnapTarget], drag: &Block,
             drag_pos: egui::Pos2, zoom: f32,
             radius_factor: f32) -> Vec<SnapHint> {
    // 模块定义与「程序开始」同属帽子类型，独立成链、不参与普通吸附：
    // 拖定义到帽子下方/链头/中间/链尾/C腔都不吸附（腔内装积木是
    // 别人吸进定义 body，不受此限）；定义上方/下方目标 collect 已不生成。
    if drag.is_hat_shape() && !drag.is_hat() { return Vec::new(); }
    // 帽子块此前被整体排除：拖「程序开始」到链上方永远不建链，
    // 视觉堆叠成假连接。帽子只允许插入链头上方（其底边接链头），
    // 不进 C腔/链尾/链中间。
    let is_expr = drag.shape() == Shape::Expr;
    let drag_bool = drag.is_bool_expr();
    let drag_flex = matches!(drag.kind.as_str(), "var_get" | "module_call_expr");
    // 就近守卫（表达式入槽）：锚点到最近的兼容槽中心的真实距离。
    // 嵌套时内层头部的宽捕获区向上盖住外层头部（内层顶边紧贴
    // 外层底边，捕获区再向上伸 42px），锚点压在外层头部上、
    // 外层精确槽判定刚失效时，内层宽捕获会抢赢跳进下一层，
    // 看起来不是就近吸附。宽捕获只许吸最近的那个槽。
    let nearest_slot_dist = if is_expr {
        let anchor = snap_anchor_for(SnapKind::Input, drag, drag_pos);
        targets.iter()
            .filter(|t| matches!(t.kind, SnapKind::Input
                | SnapKind::Input2 | SnapKind::HeaderInput))
            .filter(|t| !(t.bool_slot && !drag_bool && !drag_flex)
                && !(!t.bool_slot && drag_bool && !drag_flex))
            .map(|t| (anchor - t.rect.center()).length())
            .fold(f32::INFINITY, f32::min)
    } else { f32::INFINITY };
    let mut out: Vec<SnapHint> = Vec::new();
    for t in targets {
        // 锚点随吸附方向取对应边中点（左/上/下居中）
        let anchor = snap_anchor_for(t.kind, drag, drag_pos);
        // 宽捕获区距离：锚点在区内为 0，区外为切比雪夫超出量
        let zone_dist = |zone: egui::Rect| {
            let dx = (zone.left() - anchor.x).max(anchor.x - zone.right()).max(0.0);
            let dy = (zone.top() - anchor.y).max(anchor.y - zone.bottom()).max(0.0);
            dx.max(dy)
        };
        let (limit, penalty, ideal, zone) = match t.kind {
            SnapKind::Input | SnapKind::Input2 => {
                if !is_expr { continue; }
                // 形状互斥：布尔槽只收布尔/灵活块，数值槽不收布尔块
                if t.bool_slot && !drag_bool && !drag_flex { continue; }
                if !t.bool_slot && drag_bool && !drag_flex { continue; }
                // 左缘中点锚点对准槽中心（左侧居中插入）
                (16.0, 0.0, t.rect.center(), None)
            }
            SnapKind::HeaderInput => {
                // 表达式自上而下压到头部上方即入槽：捕获区为头部上方
                // 一带（锚点略压入头部 10px 内仍算），不靠槽中心精确对准。
                // 数学/数据/变量/模块表达式/传感器此前只有精确判定，
                // 左对齐拖下来毫无反应，与逻辑语句块的宽判定不对称。
                if !is_expr { continue; }
                if t.bool_slot && !drag_bool && !drag_flex { continue; }
                if !t.bool_slot && drag_bool && !drag_flex { continue; }
                // 不是最近的兼容槽：宽捕获不得抢赢（嵌套跳层，见上）
                if (anchor - t.rect.center()).length()
                    > nearest_slot_dist + 2.0 { continue; }
                // 捕获区下界伸到槽中心线（头部中线），不再只到头部
                // 顶边：锚点压进头部上半部仍归本层，不会一压过顶边
                // 就落进内层向上的捕获区、提示跳到下一层。
                let zone = egui::Rect::from_min_max(
                    egui::pos2(t.capture.left() - 16.0,
                               t.capture.top() - EXPR_H - 8.0),
                    egui::pos2(t.capture.right() + 8.0,
                               t.capture.center().y));
                // 双槽时离哪个槽中心近选哪个
                let near = ((anchor.x - t.rect.center().x).abs() / 16.0).min(8.0);
                (4.0, 6.0 + near, t.rect.center(),
                 Some(zone_dist(zone)))
            }
            SnapKind::HatNext => {
                // 所有语句/C形块（含模块调用、扩展语句；定义除外）自上而下
                // 压到帽子上即真接帽子下方，不必停在帽子底边下方窄区
                if is_expr || drag.is_hat() { continue; }
                let zone = egui::Rect::from_min_max(
                    egui::pos2(t.capture.left() - 16.0, t.capture.top() - 20.0),
                    egui::pos2(t.capture.right() + 8.0,
                               t.capture.bottom() + 4.0));
                // 横向不能用顶边中点锚点进帽子捕获区判定：多层嵌套
                // 链越宽，顶边中点越靠右，左缘已与帽子对齐时中点仍在
                // 帽子区外，导致大链吸不上帽子、反过来拖小帽子到大链
                // 上方却能吸。横向改按实际连接的左缘对齐判定（24px，
                // 与链尾/插入上方一致，/4 折算到本目标 6px 限额），
                // 纵向保留压到帽子上的宽捕获。
                let dy = (zone.top() - anchor.y)
                    .max(anchor.y - zone.bottom()).max(0.0);
                let dx = (drag_pos.x - t.capture.left()).abs() / 4.0;
                (6.0, 2.0,
                 egui::pos2(t.rect.min.x + drag.chain_width() / 2.0,
                            t.rect.min.y + 8.0),
                 Some(dx.max(dy)))
            }
            SnapKind::AdoptInput => {
                // 语句自上而下压到独立表达式上：表达式收进语句参数槽
                if is_expr || drag.is_hat() || drag.is_hat_shape()
                    || !drag.has_param()
                    || drag.slot_locked(EditField::Value) { continue; }
                if drag.is_condition_slot() && !t.bool_slot && !t.flex {
                    continue;
                }
                if !drag.is_condition_slot() && t.bool_slot && !t.flex {
                    continue;
                }
                let zone = egui::Rect::from_min_max(
                    egui::pos2(t.capture.left() - 16.0,
                               t.capture.top() - drag.chain_height() - 16.0),
                    egui::pos2(t.capture.right() + 8.0, t.capture.bottom()));
                (6.0, 6.0,
                 egui::pos2(t.capture.min.x + drag.chain_width() / 2.0,
                            t.capture.min.y),
                 Some(zone_dist(zone)))
            }
            SnapKind::Body | SnapKind::Body2 => {
                if is_expr || drag.is_hat() { continue; }
                (24.0, 4.0,
                 t.rect.min + egui::vec2(drag.chain_width() / 2.0, 0.0),
                 None)
            }
            SnapKind::Next => {
                if is_expr || drag.is_hat() { continue; }
                (24.0, 8.0,
                 egui::pos2(t.rect.min.x + drag.chain_width() / 2.0,
                            t.rect.min.y + 8.0), None)
            }
            SnapKind::Before => {
                if is_expr { continue; }
                if drag.is_hat() && !t.path.is_empty() { continue; }
                // 理想落位：拖拽链底边贴目标顶边、左缘对齐；
                // 锚点（左缘中点）理想位置随拖拽链高上移。
                // 基础容差 24px 贴近才吸，与 Body/Next 一致；
                // 旧版 48px 再等比放大老远就吸，手感差
                // 双锚点就近：底边贴目标顶边（自上接近）与顶边
                // 对齐目标顶边（拖链已压到插入位，如靠近程序开始
                // 下方）取更近者。旧版只认底边，拖多块链时顶边
                // 明明贴着插入位、底边却在几块之外，Before 直接
                // 出局，反被下方 Body/Next 抢走，预览落到链尾。
                let dy_top = (drag_pos.y - t.rect.min.y).abs();
                let dy_bottom = (drag_pos.y + drag.chain_height()
                    - t.rect.min.y).abs();
                let ideal_y = if dy_top < dy_bottom {
                    t.rect.min.y + drag.chain_height()
                } else { t.rect.min.y };
                (24.0, 2.0,
                 egui::pos2(t.rect.min.x + drag.chain_width() / 2.0,
                            ideal_y), None)
            }
        };
        // 大小等比：大插小容差减小、小吸大容差放大
        let target_size = match t.kind {
            SnapKind::Input | SnapKind::Input2 | SnapKind::HeaderInput =>
                t.rect.size(),
            SnapKind::AdoptInput => t.capture.size(),
            _ => egui::vec2(t.rect.width(), BLOCK_H),
        };
        let limit = limit * snap_size_ratio(target_size, drag)
            / zoom.max(0.1);
        // 资格判定：宽捕获区（HeaderInput/HatNext/AdoptInput）内为 0、
        // 其余切比雪夫距离（方形容差，四方向及斜向接近同等容差，
        // 欧氏圆形容差在斜向带横向偏移时提前失效）
        let d = anchor - ideal;
        let gate = zone.unwrap_or_else(|| d.x.abs().max(d.y.abs()));
        if gate > limit * radius_factor { continue; }
        // 就近排名：按锚点到理想落点的真实欧氏距离选最近，
        // 资格距离不参与排名——旧版宽捕获区内距离记 0、只剩低
        // penalty，远处目标会抢赢真正就近的槽位/链尾，表现为
        // 偶尔跳到远处吸附；切比雪夫排名同理会让斜向远目标
        // （dx=dy=35，真实 49.5）抢赢正向近目标（dx=40）。
        // penalty 只作同距附近的种类 tie-break（槽 > 腔 > 链尾），
        // 缩小到 1/4，不再压过几 px 的真实距离差。
        let dist = (d.x * d.x + d.y * d.y).sqrt();
        let score = dist + penalty * 0.25;
        out.push(SnapHint {
            target: t.clone(),
            strength: (1.0 - (gate - limit).max(0.0)
                / (limit * (radius_factor - 1.0)).max(1.0))
                .clamp(0.0, 1.0),
            score, gate, limit,
        });
    }
    out.sort_by(|a, b| a.score.partial_cmp(&b.score)
        .unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// 停留滞回选目标：动态框已在某目标上停留时，新候选必须明显更近
/// 才抢走动态框，所需优势随停留强度增大（满格约 24 屏幕像素）。
/// 嵌套槽位相邻时动态框不再在外层/内层之间跳来跳去；但若新候选
/// 已在基础容差内、旧目标连扩大容差都够不着，立即切换（真移过去了）。
fn snap_choose_dwell(cands: Vec<SnapHint>, dwell: &SnapDwell,
                     now: f64, zoom: f32) -> Option<SnapHint> {
    let strength = dwell.strength(now);
    let incumbent_id = dwell.target.as_ref()?;
    let pos = cands.iter()
        .position(|h| h.target.same_identity(incumbent_id))?;
    if pos == 0 || strength <= 0.0 {
        return cands.into_iter().next();
    }
    let challenger = &cands[0];
    let incumbent = &cands[pos];
    let margin = (2.0 + 6.0 * strength) / zoom.max(0.1); // 就近优先：滞回只防抖，不保远目标
    let decisively_nearer = challenger.score + margin < incumbent.score;
    let challenger_inside = challenger.gate <= challenger.limit;
    let incumbent_outside = incumbent.gate
        > incumbent.limit * dwell.release_radius(now);
    if decisively_nearer || (challenger_inside && incumbent_outside) {
        return cands.into_iter().next();
    }
    let mut kept = cands.into_iter().nth(pos).unwrap();
    // 停留越久动态框越实：强度取距离强度与停留强度的较大者
    kept.strength = kept.strength.max(strength);
    Some(kept)
}

/// 带停留滞回的动态框候选（拖动中每帧调用，之后 observe 续计）
pub(crate) fn snap_candidate_dwell(targets: &[SnapTarget], drag: &Block,
             drag_pos: egui::Pos2, zoom: f32, radius_factor: f32,
             dwell: &SnapDwell, now: f64) -> Option<SnapHint> {
    let cands = snap_candidates(targets, drag, drag_pos, zoom,
                                radius_factor);
    if dwell.target.is_none() {
        return cands.into_iter().next();
    }
    snap_choose_dwell(cands, dwell, now, zoom)
        .or_else(|| snap_candidate(targets, drag, drag_pos, zoom,
                                   radius_factor))
}

/// 松手吸附判定（带停留加成）：无停留与 find_snap_zoom 完全一致；
/// 动态框在目标上停留越久，该目标的松手容差越大（满格 1.6 倍，
/// 即提示圈内松手必吸），且滞回保住停留目标不被相邻槽抢走。
/// 非停留目标仍只认基础容差，扫过不停不加成。
pub(crate) fn find_snap_dwell(targets: &[SnapTarget], drag: &Block,
             drag_pos: egui::Pos2, zoom: f32,
             dwell: &SnapDwell, now: f64) -> Option<SnapTarget> {
    let radius = dwell.release_radius(now);
    let cands: Vec<SnapHint> =
        snap_candidates(targets, drag, drag_pos, zoom,
                        SNAP_DWELL_MAX_RADIUS)
            .into_iter()
            .filter(|h| {
                let is_dwell = dwell.target.as_ref()
                    .map(|t| h.target.same_identity(t)).unwrap_or(false);
                h.gate <= h.limit * if is_dwell { radius } else { 1.0 }
            })
            .collect();
    if dwell.target.is_none() {
        return cands.into_iter().next().map(|h| h.target);
    }
    snap_choose_dwell(cands.clone(), dwell, now, zoom)
        .or_else(|| cands.into_iter().next())
        .map(|h| h.target)
}

/// 落点预览矩形（画布坐标）：与 apply_snap 后拖拽块实际占据位置一致，
/// 动态光圈/影子/成功闪光都以它为准，不再画在判定区 rect 上
///（判定区是捕获带：链尾在宿主底边上方 8px、Before 是宿主本体、
/// AdoptInput 是表达式本体，与落点天然错位）。
pub(crate) fn snap_landing_rect(hint: &SnapHint, drag: &Block,
                     drag_pos: egui::Pos2) -> egui::Rect {
    snap_landing_rect_target(&hint.target, drag, drag_pos)
}

pub(crate) fn snap_landing_rect_target(t: &SnapTarget, drag: &Block,
                            drag_pos: egui::Pos2) -> egui::Rect {
    match t.kind {
        SnapKind::Input | SnapKind::Input2 | SnapKind::HeaderInput => {
            // 嵌入后槽宽按缩放后块宽撑开、槽左缘不动，块在新槽内居中
            //（与 draw_slot 一致）；旧版以旧槽中心居中，宽块会左溢出槽
            let scale = t.rect.height() / drag.height().max(1.0);
            let emb_w = drag.width() * scale;
            let ancestor = scale / EMBED_SCALE; // 祖先嵌入累积缩放
            let slot_w = (SLOT_W * ancestor).max(emb_w);
            egui::Rect::from_min_size(
                egui::pos2(t.rect.min.x + (slot_w - emb_w) / 2.0,
                           t.rect.min.y),
                egui::vec2(emb_w, t.rect.height()))
        }
        SnapKind::Body | SnapKind::Body2 => egui::Rect::from_min_size(
            t.rect.min, egui::vec2(drag.chain_width(), drag.chain_height())),
        SnapKind::Next | SnapKind::HatNext => egui::Rect::from_min_size(
            t.rect.min + egui::vec2(0.0, 8.0),
            egui::vec2(drag.chain_width(), drag.chain_height())),
        // 收纳表达式：拖拽块原地不动、表达式进它的槽，落点就是拖拽块当前位置
        SnapKind::AdoptInput => egui::Rect::from_min_size(
            drag_pos, egui::vec2(drag.chain_width(), drag.chain_height())),
        // 链头上方插入：拖拽链在旧链头上方；链中插入：拖拽链占据
        // 目标原位置、目标被推到其下方，落点与目标 rect 重合
        SnapKind::Before => egui::Rect::from_min_size(
            if t.path.is_empty() {
                egui::pos2(t.rect.min.x,
                           t.rect.min.y - drag.chain_height())
            } else { t.rect.min },
            egui::vec2(drag.chain_width(), drag.chain_height())),
    }
}

/// 矩形周长上的点（流光沿边框行走用），frac 0..1
pub(crate) fn rect_perimeter_point(rect: egui::Rect, frac: f32) -> egui::Pos2 {
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    let mut d = frac.rem_euclid(1.0) * 2.0 * (w + h);
    if d < w { return egui::pos2(rect.left() + d, rect.top()); }
    d -= w;
    if d < h { return egui::pos2(rect.right(), rect.top() + d); }
    d -= h;
    if d < w { return egui::pos2(rect.right() - d, rect.bottom()); }
    egui::pos2(rect.left(), rect.bottom() - (d - w))
}

/// 吸附接近反馈：落点影子 + 紧贴落点的呼吸光圈/边框流光。克制：单金色、alpha 随接近程度，默认静态无此层。
/// origin = canvas_rect.min + pan（画布坐标→屏幕的平移），zoom 为画布缩放。
pub(crate) fn draw_snap_hint(painter: &egui::Painter, hint: &SnapHint, drag: &Block,
                  drag_pos: egui::Pos2,
                  origin: egui::Pos2, zoom: f32, spring: f32, now: f64) {
    let to_screen = |r: egui::Rect| egui::Rect::from_min_size(
        origin + r.min.to_vec2() * zoom, r.size() * zoom);
    let strength = hint.strength;
    let breathe = 0.5 + 0.5 * (now as f32 * 4.2).sin(); // 约 0.67Hz 呼吸
    let glow = spring.clamp(0.0, 1.15) * (0.35 + 0.65 * strength);
    // 落点影子：拖拽块自身颜色半透明，布尔块画六边形、表达式胶囊
    let land = to_screen(snap_landing_rect(hint, drag, drag_pos));
    let fill_a = (26.0 + 64.0 * strength * glow) as u8;
    let fill = egui::Color32::from_rgba_unmultiplied(
        drag.colour[0], drag.colour[1], drag.colour[2], fill_a);
    let edge = egui::Color32::from_rgba_unmultiplied(
        255, 214, 100, (90.0 + 140.0 * strength * glow) as u8);
    if drag.is_bool_expr() {
        painter.add(egui::Shape::convex_polygon(
            hexagon_points(land), fill,
            egui::Stroke::new(1.6 + 1.2 * strength, edge)));
    } else {
        let radius = if drag.shape() == Shape::Expr {
            land.height() / 2.0 } else { 9.0 * zoom };
        painter.rect_filled(land, radius, fill);
        painter.rect_stroke(land, radius,
            egui::Stroke::new(1.6 + 1.2 * strength, edge));
    }
    // 动态光圈：紧贴落点影子外扩呼吸，与吸附后实际贴合位置重合；
    // 不再描判定区（捕获带与落点错位，光圈看起来没贴上）
    let expand = (1.5 + 2.5 * breathe) * glow;
    let hl = land.expand(expand);
    let hl_a = ((70.0 + 110.0 * breathe) * glow) as u8;
    let radius = (hl.height() / 2.0).min(14.0 * zoom + expand);
    painter.rect_stroke(hl, radius, egui::Stroke::new(2.0 + 1.4 * strength,
        egui::Color32::from_rgba_unmultiplied(255, 214, 100, hl_a)));
    // 边框流光：一段亮弧沿高亮框周长缓慢行走（约 3 秒一圈）
    if glow > 0.15 {
        let head = (now as f32 * 0.33).rem_euclid(1.0);
        let seg = 0.14;
        let steps = 10;
        let mut prev = rect_perimeter_point(hl, head);
        for k in 1..=steps {
            let pt = rect_perimeter_point(hl, head + seg * k as f32 / steps as f32);
            let fade = 1.0 - k as f32 / steps as f32;
            painter.line_segment([prev, pt], egui::Stroke::new(2.4_f32,
                egui::Color32::from_rgba_unmultiplied(255, 236, 170,
                    (200.0 * fade * glow) as u8)));
            prev = pt;
        }
    }
}

/// 槽位已有手填文本被表达式替换时，把旧值弹成一块积木放回画布：
/// 数字→数字块、真/假→真假块、变量名→变量块，其余→文本块。
pub(crate) fn evicted_text_block(text: &str) -> Option<Block> {
    let v = text.trim();
    if v.is_empty() { return None; }
    if py_number_value(v).is_some() {
        Some(Block::new("math_number", "数字", [48, 209, 88], v))
    } else if matches!(v, "真" | "假" | "True" | "False") {
        Some(Block::new("logic_bool", "真假", [255, 159, 10],
                        if matches!(v, "假" | "False") { "假" } else { "真" }))
    } else if v.chars().next().map(|c| c.is_alphabetic() || c == '_'
            || ('\u{4e00}' <= c && c <= '\u{9fff}')).unwrap_or(false)
        && v.chars().all(|c| c.is_alphanumeric() || c == '_'
            || ('\u{4e00}' <= c && c <= '\u{9fff}')) {
        Some(Block::var_block("var_get", format!("变量 {v}"),
                              [255, 55, 95], "", v))
    } else {
        Some(Block::new("text", "文本", [191, 90, 242], v))
    }
}

/// 把 canvas[drag] 吸附进 target，返回宿主链新下标；被顶出的旧表达式放回画布
pub(crate) fn apply_snap(canvas: &mut Vec<Block>, drag: usize,
              target: &SnapTarget) -> Option<usize> {
    if drag >= canvas.len() || target.head >= canvas.len() || drag == target.head {
        return None;
    }
    // 锁定下拉槽兜底：collect 已不生成这类目标，但旧目标/收纳路径
    // 也不能把表达式塞进模式/电平/波特率等写死选项槽
    if target.kind == SnapKind::AdoptInput
        && canvas[drag].slot_locked(EditField::Value) {
        return None;
    }
    if target.kind == SnapKind::Input2 && target.path.is_empty() {
        return None;
    }
    if matches!(target.kind, SnapKind::Input | SnapKind::Input2
                | SnapKind::HeaderInput) {
        let host_path: Vec<u8> = match target.kind {
            SnapKind::Input2 => target.path[..target.path.len() - 1].to_vec(),
            SnapKind::HeaderInput | SnapKind::Input
                if matches!(target.path.last(), Some(&2) | Some(&3))
                    && canvas[target.head]
                        .get_path(&target.path[..target.path.len() - 1])
                        .map(|b| b.is_binary_expr() || b.is_unary_expr())
                        .unwrap_or(false) =>
                target.path[..target.path.len() - 1].to_vec(),
            _ => target.path.clone(),
        };
        let host = canvas[target.head].get_path(&host_path);
        let field = match host {
            Some(h) if h.is_binary_expr() =>
                if target.kind == SnapKind::Input2
                    || (target.kind == SnapKind::HeaderInput
                        && target.path.last() == Some(&3)) {
                    EditField::Right
                } else { EditField::Left },
            Some(h) if h.is_unary_expr() => EditField::Left,
            _ => EditField::Value,
        };
        if host.map(|b| b.slot_locked(field)).unwrap_or(false) {
            return None;
        }
    }
    if target.kind == SnapKind::AdoptInput {
        let mut dragged = canvas.remove(drag);
        let t = if drag < target.head { target.head - 1 } else { target.head };
        if t >= canvas.len() || canvas[t].next.is_some() {
            canvas.push(dragged);
            return None;
        }
        let expr = canvas.remove(t);
        let mut evicted = dragged.input.take().map(|b| *b);
        if evicted.is_none() {
            let old_text = std::mem::take(&mut dragged.value);
            evicted = evicted_text_block(&old_text);
        } else {
            dragged.value.clear();
        }
        dragged.input = Some(Box::new(expr));
        let at = drag.min(t).min(canvas.len());
        let (ex, ey) = (dragged.x + dragged.width() + 24.0, dragged.y);
        canvas.insert(at, dragged);
        if let Some(mut old) = evicted {
            old.x = ex; old.y = ey;
            canvas.push(old);
        }
        return Some(at);
    }
    let dragged = canvas.remove(drag);
    let t = if drag < target.head { target.head - 1 } else { target.head };
    // 插入到目标块上方：拖拽链尾接目标块，原位置由拖拽链占据
    if target.kind == SnapKind::Before {
        let mut dragged = dragged;
        if target.path.is_empty() {
            // 链头上方：新链头为拖拽链，旧链头接在其尾
            let old = canvas.remove(t);
            dragged.x = old.x;
            dragged.y = old.y - dragged.chain_height();
            adopt_below(&mut dragged, old);
            canvas.insert(t, dragged);
            return Some(t);
        }
        let (parent_path, last) = target.path.split_at(target.path.len() - 1);
        let slot = canvas[t].get_mut_path(parent_path).and_then(|parent| {
            match last[0] {
                0 => Some(&mut parent.next),
                1 => Some(&mut parent.body),
                4 => Some(&mut parent.body2),
                _ => None,
            }
        });
        return match slot {
            Some(slot) => match slot.take() {
                Some(old) => {
                    adopt_below(&mut dragged, *old);
                    *slot = Some(Box::new(dragged));
                    Some(t)
                }
                None => { canvas.push(dragged); None }
            },
            None => { canvas.push(dragged); None }
        };
    }
    let mut evicted: Option<Block> = None;
    // 比较块左右槽的 target.path 末尾带 2/3，host 应为比较块本身
    let host_path: Vec<u8> = match target.kind {
        SnapKind::Input2 => target.path[..target.path.len() - 1].to_vec(),
        SnapKind::HeaderInput
            if matches!(target.path.last(), Some(&2) | Some(&3))
                && canvas[t].get_path(&target.path[..target.path.len() - 1])
                    .map(|b| b.is_binary_expr() || b.is_unary_expr())
                    .unwrap_or(false) =>
            target.path[..target.path.len() - 1].to_vec(),
        SnapKind::Input
            if target.path.last() == Some(&2)
                && canvas[t].get_path(&target.path[..target.path.len() - 1])
                    .map(|b| b.is_binary_expr() || b.is_unary_expr())
                    .unwrap_or(false) =>
            target.path[..target.path.len() - 1].to_vec(),
        _ => target.path.clone(),
    };
    if let Some(host) = canvas[t].get_mut_path(&host_path) {
        match target.kind {
            SnapKind::Before | SnapKind::AdoptInput => unreachable!(), // 上方已处理
            SnapKind::Next | SnapKind::HatNext => append_next(host, dragged),
            SnapKind::Body => match &mut host.body {
                Some(body) => append_next(body, dragged),
                None => host.body = Some(Box::new(dragged)),
            },
            SnapKind::Body2 => match &mut host.body2 {
                Some(body2) => append_next(body2, dragged),
                None => host.body2 = Some(Box::new(dragged)),
            },
            SnapKind::Input | SnapKind::HeaderInput
                if target.kind == SnapKind::HeaderInput
                    && target.path.last() == Some(&3)
                    && (host.is_binary_expr()) => {
                // 头部捕获入双槽右框
                evicted = host.input2.take().map(|b| *b);
                if evicted.is_none() {
                    let old_text = std::mem::take(&mut host.right_text);
                    evicted = evicted_text_block(&old_text);
                } else {
                    host.right_text.clear();
                }
                host.input2 = Some(Box::new(dragged));
            }
            SnapKind::Input | SnapKind::HeaderInput => {
                evicted = host.input.take().map(|b| *b);
                if evicted.is_none() {
                    // 比较/单槽左值或语句参数槽已有手填值（如 10）：
                    // 替换时弹成旧块，不静默吞掉；槽文本清空防拆下后复活
                    let old_text = if host.is_binary_expr() || host.is_unary_expr() {
                        std::mem::take(&mut host.left_text)
                    } else {
                        std::mem::take(&mut host.value)
                    };
                    evicted = evicted_text_block(&old_text);
                } else if host.is_binary_expr() || host.is_unary_expr() {
                    host.left_text.clear();
                }
                host.input = Some(Box::new(dragged));
            }
            SnapKind::Input2 => {
                evicted = host.input2.take().map(|b| *b);
                if evicted.is_none() {
                    let old_text = std::mem::take(&mut host.right_text);
                    evicted = evicted_text_block(&old_text);
                } else {
                    host.right_text.clear();
                }
                host.input2 = Some(Box::new(dragged));
            }
        }
    } else {
        canvas.push(dragged); // 宿主路径失效时放回画布，不丢积木
        return None;
    }
    if let Some(mut old) = evicted {
        old.x = canvas[t].x + canvas[t].width() + 24.0;
        old.y = canvas[t].y;
        canvas.push(old);
    }
    Some(t)
}

/// C 型积木插入链中间：吸附点下方整条链囊括进内嵌框
/// （body 已有内容则接在其尾）；非 C 型按原样接链尾。
fn adopt_below(dragged: &mut Block, old: Block) {
    if dragged.shape() == Shape::CBlock {
        match &mut dragged.body {
            Some(body) => append_next(body, old),
            None => dragged.body = Some(Box::new(old)),
        }
    } else if let Some(next) = &mut dragged.next {
        adopt_below(next, old);
    } else {
        dragged.next = Some(Box::new(old));
    }
}

pub(crate) fn append_next(block: &mut Block, new: Block) {
    if let Some(next) = &mut block.next {
        append_next(next, new);
    } else {
        block.next = Some(Box::new(new));
    }
}

/// 嵌入槽矩形（code=2 为 input，code=3 为 input2），与绘制 draw_slot 一致：
/// 双槽表达式左右框 / 单槽表达式槽 / 语句·C形头部参数槽，其余无嵌入槽
pub(crate) fn embedded_slot_rect(block: &Block, origin: egui::Pos2, code: u8)
    -> Option<egui::Rect> {
    match code {
        3 if block.is_binary_expr() => Some(block.cmp_right_rect(origin)),
        2 if block.is_binary_expr() => Some(block.cmp_left_rect(origin)),
        2 if block.is_unary_expr() => Some(block.not_slot_rect(origin)),
        2 if block.shape() != Shape::Expr && block.has_param() =>
            Some(block.slot_rect(origin)),
        _ => None,
    }
}

/// 递归命中测试：返回被按下的具体子积木路径（0=next, 1=body, 2=input,
/// 3=input2, 4=body2），统一最深层优先：
/// 嵌入表达式（递归其内层槽）> C形内部/否则腔 > 下方链 > 本体。
/// 拖拽拆卸、右键菜单、双击菜单、工作区空白判定共用此函数，
/// 保证点在最内层积木上时命中的就是它本身，不被外层参数槽截胡
/// （旧版父块先判 slot_rect 命中就返回整个嵌入块，如变量 A 嵌在
/// 比较块里、比较块嵌在如果条件槽里时，拉变量却拉出整个判断）。
/// 嵌入块按 EMBED_SCALE 缩放绘制，坐标逆变换回嵌入块坐标系再递归；
/// 点在槽内但嵌入块空白/运算符区时递归落到嵌入块本体，
/// 点在槽边距（嵌入块之外）时命中嵌入块整体。
/// origin/point 均为画布坐标（未缩放）。
pub(crate) fn hit_path(block: &Block, origin: egui::Pos2, point: egui::Pos2,
            path: &mut Vec<u8>) -> Option<Vec<u8>> {
    // 1) 最深层：嵌入表达式及其内层槽
    for code in [2u8, 3] {
        let embedded = if code == 2 { &block.input } else { &block.input2 };
        if let (Some(e), Some(slot)) =
            (embedded, embedded_slot_rect(block, origin, code)) {
            if slot.contains(point) {
                let eo = if code == 2 { block.input_origin(origin) }
                         else { block.input2_origin(origin) };
                let scale = slot.height() / e.height();
                let local = eo + (point - eo) / scale;
                path.push(code);
                let hit = hit_path(e, eo, local, path);
                path.pop();
                if hit.is_some() { return hit; }
                let mut p = path.clone(); p.push(code); return Some(p);
            }
        }
    }
    // 2) C形内部 / 否则腔
    if block.shape() == Shape::CBlock {
        if let Some(body) = &block.body {
            path.push(1);
            let hit = hit_path(body, origin + egui::vec2(INDENT, BLOCK_H), point, path);
            path.pop();
            if hit.is_some() { return hit; }
        }
        if let Some(body2) = &block.body2 {
            path.push(4);
            let hit = hit_path(body2, origin + block.body2_offset(), point, path);
            path.pop();
            if hit.is_some() { return hit; }
        }
    }
    // 3) 下方拼接链
    if let Some(next) = &block.next {
        path.push(0);
        let hit = hit_path(next, origin + egui::vec2(0.0, block.height()), point, path);
        path.pop();
        if hit.is_some() { return hit; }
    }
    // 4) 本体
    if egui::Rect::from_min_size(origin, egui::vec2(block.width(), block.height()))
        .contains(point) {
        return Some(path.clone());
    }
    None
}

/// 递归查找被点击的可填参数槽：返回 (子积木路径, 字段)。
/// 语句/C形参数槽、比较块左右框、数字块本体都可直接点击填值；
/// 已嵌入表达式的槽不编辑文本（改去编辑嵌入块自身的槽）。
/// 层级顺序与 hit_path 一致：嵌入内层 > C腔 > 下方链 > 本体槽。
pub(crate) fn find_slot(block: &Block, origin: egui::Pos2, point: egui::Pos2,
             path: &mut Vec<u8>) -> Option<(Vec<u8>, EditField)> {
    // 与 hit_path 同一最深层优先原则：先查嵌入表达式的内层槽。
    // 必须以槽矩形为门控再做缩放逆变换，否则点在标签/body/next 时
    // 逆变换坐标可能误落进内层槽；点在已嵌入槽内而内层无可填槽时
    // 直接返回 None（该槽已被嵌入元素占用，不填文本、不穿透外层）。
    for code in [2u8, 3] {
        let embedded = if code == 2 { &block.input } else { &block.input2 };
        if let (Some(e), Some(slot)) =
            (embedded, embedded_slot_rect(block, origin, code)) {
            if slot.contains(point) {
                let eo = if code == 2 { block.input_origin(origin) }
                         else { block.input2_origin(origin) };
                let scale = slot.height() / e.height();
                let local = eo + (point - eo) / scale;
                path.push(code);
                let hit = find_slot(e, eo, local, path);
                path.pop();
                return hit;
            }
        }
    }
    if block.shape() == Shape::CBlock {
        if let Some(body) = &block.body {
            path.push(1);
            let hit = find_slot(body, origin + egui::vec2(INDENT, BLOCK_H), point, path);
            path.pop();
            if hit.is_some() { return hit; }
        }
        if let Some(body2) = &block.body2 {
            path.push(4);
            let hit = find_slot(body2, origin + block.body2_offset(), point, path);
            path.pop();
            if hit.is_some() { return hit; }
        }
    }
    if let Some(next) = &block.next {
        path.push(0);
        let hit = find_slot(next, origin + egui::vec2(0.0, block.height()), point, path);
        path.pop();
        if hit.is_some() { return hit; }
    }
    // 本体槽
    if block.is_binary_expr() {
        if block.input.is_none() && block.cmp_left_rect(origin).contains(point) {
            return Some((path.clone(), EditField::Left));
        }
        if block.input2.is_none() && block.cmp_right_rect(origin).contains(point) {
            return Some((path.clone(), EditField::Right));
        }
    } else if block.is_unary_expr() {
        if block.input.is_none() && block.not_slot_rect(origin).contains(point) {
            return Some((path.clone(), EditField::Left));
        }
    } else if block.is_two_slot()
        && block.first_slot_rect(origin).contains(point) {
        return Some((path.clone(), EditField::Left));
    } else if matches!(block.kind.as_str(),
                       "math_number" | "list_create" | "text" | "input"
                       | "hw_pin") {
        if egui::Rect::from_min_size(origin,
            egui::vec2(block.width(), EXPR_H)).contains(point) {
            return Some((path.clone(), EditField::Value));
        }
    } else if block.shape() != Shape::Expr && block.has_param()
        && block.input.is_none() && block.slot_rect(origin).contains(point) {
        return Some((path.clone(), EditField::Value));
    }
    None
}

/// 沿路径计算子积木相对链头原点的偏移（画布坐标）。
/// 嵌入路径（2/3）下子积木按 EMBED_SCALE 缩放绘制，其内部偏移
/// 必须同步缩放，否则拆卸抓取点/内联编辑浮层与画面错位、积木跳位。
pub(crate) fn path_origin(block: &Block, path: &[u8]) -> egui::Pos2 {
    if path.is_empty() { return egui::Pos2::ZERO; }
    match path[0] {
        0 => match &block.next {
            Some(next) => egui::pos2(0.0, block.height())
                + path_origin(next, &path[1..]).to_vec2(),
            None => egui::Pos2::ZERO,
        },
        1 => match &block.body {
            Some(body) => egui::pos2(INDENT, BLOCK_H)
                + path_origin(body, &path[1..]).to_vec2(),
            None => egui::Pos2::ZERO,
        },
        4 => match &block.body2 {
            Some(body2) => egui::Pos2::ZERO + block.body2_offset()
                + path_origin(body2, &path[1..]).to_vec2(),
            None => egui::Pos2::ZERO,
        },
        3 => block.input2_origin(egui::Pos2::ZERO)
            + match &block.input2 {
                Some(e) => path_origin(e, &path[1..]).to_vec2() * EMBED_SCALE,
                None => egui::Vec2::ZERO,
            },
        _ => block.input_origin(egui::Pos2::ZERO)
            + match &block.input {
                Some(e) => path_origin(e, &path[1..]).to_vec2() * EMBED_SCALE,
                None => egui::Vec2::ZERO,
            },
    }
}

// ---------- 绘制 ----------
// 组合式轮廓（圆角矩形+梯形凸口+凹口阴影），避免凹多边形填充问题
pub(crate) fn darken(c: [u8;3], f: f32) -> egui::Color32 {
    egui::Color32::from_rgb((c[0] as f32*f) as u8, (c[1] as f32*f) as u8, (c[2] as f32*f) as u8)
}

/// 嵌套层级色阶：同色系逐层加深（每层 -8% 明度，下限 62%），
/// 同分类嵌套（如如果套如果）也能一眼分清层级
pub(crate) fn depth_factor(depth: usize) -> f32 {
    (1.0 - depth as f32 * 0.08).max(0.62)
}

// ---------- SVG 矢量积木轮廓（resvg 渲染 + 纹理缓存） ----------
pub(crate) type TexCache = HashMap<String, egui::TextureHandle>;

pub(crate) fn hex(c: [u8;3], f: f32) -> String {
    format!("#{:02x}{:02x}{:02x}", (c[0] as f32*f) as u8, (c[1] as f32*f) as u8, (c[2] as f32*f) as u8)
}

/// 生成积木轮廓 SVG：贝塞尔凹口/凸口，Scratch 风格
pub(crate) fn block_svg(block: &Block, depth: usize) -> (String, f32, f32) {
    let w = block.width();
    let fill = hex(block.colour, depth_factor(depth));
    // 边框随层级加深加粗，内层轮廓更醒目
    let stroke = hex(block.colour, (0.69 - depth as f32 * 0.06).max(0.40));
    let stroke_w = 1.2 + depth as f32 * 0.3;
    // 凹口/凸口收窄（18..44），圆角 8，内腔四角圆润过渡
    let path = if block.is_bool_expr() {
        // 布尔六边形：两端尖角，与数值胶囊形状互斥
        let h = EXPR_H;
        let tip = h / 2.0;
        format!("M {tip} 1 H {x} L {w1} {mid} L {x} {h1} H {tip} L 1 {mid} Z",
            x = w - tip, w1 = w - 1.0, mid = h / 2.0, h1 = h - 1.0)
    } else if block.is_hat() {
        // 帽子入口：顶部大圆弧圆顶、无上凹口，下方凸口照常拼接
        let h = BLOCK_H;
        format!("M 1 {hb} Q 1 2 {dome} 2 H {wr} Q {w1} 2 {w1} 12 V {hb}                  Q {w1} {h1} {wr} {h1} H 44 L 39 {hp} H 23 L 18 {h1} H 11                  Q 1 {h1} 1 {hb} Z",
            dome = (w * 0.38).max(46.0), wr = w - 11.0, w1 = w - 1.0,
            hb = h - 11.0, h1 = h - 1.0, hp = h + 5.0)
    } else { match block.shape() {
        Shape::Expr => {
            let h = EXPR_H;
            format!("M {r} 1 H {x} A {r} {r} 0 0 1 {x} {h1} H {r} A {r} {r} 0 0 1 {r} 1 Z",
                r = h/2.0, x = w - h/2.0, h1 = h - 1.0)
        }
        Shape::Statement => {
            let h = BLOCK_H;
            format!("M 11 1 H 18 L 23 7 H 39 L 44 1 H {wr} Q {w1} 1 {w1} 11 V {hb} \
                     Q {w1} {h1} {wr} {h1} H 44 L 39 {hp} H 23 L 18 {h1} H 11 \
                     Q 1 {h1} 1 {hb} V 11 Q 1 1 11 1 Z",
                wr = w - 11.0, w1 = w - 1.0, hb = h - 11.0, h1 = h - 1.0, hp = h + 5.0)
        }
        Shape::CBlock => {
            let inner = block.body_h();
            let total = block.height();
            let y1 = BLOCK_H; let y2 = BLOCK_H + inner;
            if block.is_hat_shape() {
                // 定义帽子外型：与程序开始同款圆顶、无上凹口，保留 C 腔；
                // 底栏无下凸口，独立成链不接普通链
                format!("M 1 {hb} Q 1 2 {dome} 2 H {wr} Q {w1} 2 {w1} 12 \
                         V {y1a} Q {w1} {y1} {wr} {y1} H {indr} \
                         Q {ind} {y1} {ind} {y1b} V {y2a} Q {ind} {y2} {indr} {y2} \
                         H {wr} Q {w1} {y2} {w1} {y2b} V {tb} \
                         Q {w1} {t1} {wr} {t1} H 9 Q 1 {t1} 1 {tb} Z",
                    dome = (w * 0.38).max(46.0), hb = BLOCK_H - 11.0,
                    wr = w - 9.0, w1 = w - 1.0, y1a = y1 - 9.0,
                    ind = INDENT + 2.0, indr = INDENT + 10.0,
                    y1b = y1 + 8.0, y2a = y2 - 8.0, y2b = y2 + 9.0,
                    tb = total - 9.0, t1 = total - 1.0)
            } else if block.has_else_branch() {
                // 双腔：头部 / 第一腔 / 否则横栏 / 第二腔 / 底栏
                let y3 = y2 + ELSE_BAR;
                let y4 = y3 + block.body2_h();
                format!("M 9 1 H 18 L 23 7 H 39 L 44 1 H {wr} Q {w1} 1 {w1} 9 V {y1a} \
                         Q {w1} {y1} {wr} {y1} H {indr} Q {ind} {y1} {ind} {y1b} \
                         V {y2a} Q {ind} {y2} {indr} {y2} H {wr} Q {w1} {y2} {w1} {y2b} \
                         V {y3a} Q {w1} {y3} {wr} {y3} H {indr} Q {ind} {y3} {ind} {y3b} \
                         V {y4a} Q {ind} {y4} {indr} {y4} H {wr} \
                         Q {w1} {y4} {w1} {y4b} V {tb} Q {w1} {t1} {wr} {t1} H 44 \
                         L 39 {tp} H 23 L 18 {t1} H 9 Q 1 {t1} 1 {tb} V 9 Q 1 1 9 1 Z",
                    wr = w - 9.0, w1 = w - 1.0, y1a = y1 - 9.0,
                    ind = INDENT + 2.0, indr = INDENT + 10.0,
                    y1b = y1 + 8.0, y2a = y2 - 8.0, y2b = y2 + 9.0,
                    y3a = y3 - 9.0, y3b = y3 + 8.0, y4a = y4 - 8.0, y4b = y4 + 9.0,
                    tb = total - 9.0, t1 = total - 1.0, tp = total + 5.0)
            } else {
                format!("M 9 1 H 18 L 23 7 H 39 L 44 1 H {wr} Q {w1} 1 {w1} 9 V {y1a} \
                         Q {w1} {y1} {wr} {y1} H {indr} Q {ind} {y1} {ind} {y1b} \
                         V {y2a} Q {ind} {y2} {indr} {y2} H {wr} Q {w1} {y2} {w1} {y2b} \
                         V {tb} Q {w1} {t1} {wr} {t1} H 44 L 39 {tp} H 23 L 18 {t1} H 9 \
                         Q 1 {t1} 1 {tb} V 9 Q 1 1 9 1 Z",
                    wr = w - 9.0, w1 = w - 1.0, y1a = y1 - 9.0,
                    ind = INDENT + 2.0, indr = INDENT + 10.0,
                    y1b = y1 + 8.0, y2a = y2 - 8.0, y2b = y2 + 9.0,
                    tb = total - 9.0, t1 = total - 1.0, tp = total + 5.0)
            }
        }
    } };
    let h = match block.shape() {
        Shape::Expr => EXPR_H,
        Shape::Statement => BLOCK_H + 6.0,
        Shape::CBlock => block.height()
            + if block.is_hat_shape() { 0.0 } else { 6.0 },
    };
    (format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' \
               viewBox='0 0 {w} {h}'><path d='{path}' fill='{fill}' \
               stroke='{stroke}' stroke-width='{stroke_w}' stroke-linejoin='round'/></svg>"),
     w, h)
}

pub(crate) fn block_texture(ctx: &egui::Context, cache: &mut TexCache, block: &Block,
                 zoom: f32, depth: usize)
    -> Option<(egui::TextureHandle, egui::Vec2)> {
    // 缩放量化到 0.25 档，动画/缩放过程命中缓存，不逐帧重渲染 SVG
    let scale = ((zoom * 2.0).clamp(0.5, 4.0) * 4.0).round() / 4.0;
    let key = format!("{}-{:?}-{}x{}-{:?}-d{}-{:.2}", block.kind, block.shape(),
        block.width() as i32, block.height() as i32, block.colour, depth, scale);
    if let Some(t) = cache.get(&key) {
        return Some((t.clone(), t.size_vec2() / scale));
    }
    let (svg, w, h) = block_svg(block, depth);
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&svg, &opt).ok()?;
    let pw = (w * scale).ceil() as u32;
    let ph = (h * scale).ceil() as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pw, ph)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = (((*c as u32) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([pw as usize, ph as usize], &rgba);
    let tex = ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
    let size = tex.size_vec2() / scale;
    if cache.len() > 512 { cache.clear(); } // 防长期会话纹理只增不减
    cache.insert(key, tex.clone());
    Some((tex, size))
}

/// 白色粗体字：同字双绘微偏移模拟粗体（系统字体无独立粗体字重时也醒目）
pub(crate) fn bold_text(painter: &egui::Painter, pos: egui::Pos2, anchor: egui::Align2,
             text: &str, size: f32, zoom: f32) {
    let font = egui::FontId::proportional(size * zoom);
    painter.text(pos, anchor, text, font.clone(), egui::Color32::WHITE);
    painter.text(pos + egui::vec2(0.55 * zoom, 0.0), anchor, text, font,
        egui::Color32::WHITE);
}

/// 六边形点列（布尔块/条件槽）
pub(crate) fn hexagon_points(rect: egui::Rect) -> Vec<egui::Pos2> {
    let tip = (rect.height() / 2.0).min(rect.width() / 3.0);
    vec![
        egui::pos2(rect.left() + tip, rect.top()),
        egui::pos2(rect.right() - tip, rect.top()),
        egui::pos2(rect.right(), rect.center().y),
        egui::pos2(rect.right() - tip, rect.bottom()),
        egui::pos2(rect.left() + tip, rect.bottom()),
        egui::pos2(rect.left(), rect.center().y),
    ]
}

/// 参数槽绘制：空槽白色内嵌胶囊+深色字；嵌入布尔块画六边形；
/// 条件空槽画白色六边形，形状本身提示只能放布尔块
pub(crate) fn draw_slot(ctx: &egui::Context, cache: &mut TexCache,
             painter: &egui::Painter, slot: egui::Rect, zoom: f32, depth: usize,
             input: &Option<Box<Block>>, text: &str, bool_slot: bool) {
    match input {
        Some(e) => {
            // 嵌入块完整递归绘制自身槽位（比较左右框/运算左右框/逻辑双槽
            // 都在），按槽高缩放并居中，不再只画 expr_text 导致输入框消失
            let scale = slot.height() / e.height();
            let origin = slot.min + egui::vec2(
                ((slot.width() - e.width() * scale) / 2.0).max(0.0), 0.0);
            draw_block_depth(ctx, cache, painter, e, origin, scale, depth + 1);
        }
        None => {
            if bool_slot {
                painter.add(egui::Shape::convex_polygon(hexagon_points(slot),
                    egui::Color32::WHITE,
                    egui::Stroke::new(1.2_f32,
                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 60))));
            } else {
                painter.rect_filled(slot, slot.height() / 2.0, egui::Color32::WHITE);
                painter.rect_stroke(slot, slot.height() / 2.0,
                    egui::Stroke::new(1.0_f32,
                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 55)));
            }
            painter.with_clip_rect(slot).text(
                slot.center(), egui::Align2::CENTER_CENTER, text,
                egui::FontId::proportional(14.0 * zoom),
                egui::Color32::from_rgb(51, 51, 51));
        }
    }
}

/// 下拉槽右端小三角：提示点开可选（引脚/模式/电平/波特率等）
pub(crate) fn draw_dropdown_arrow(painter: &egui::Painter,
                                  slot: egui::Rect, zoom: f32) {
    let c = egui::pos2(slot.right() - 9.0 * zoom, slot.center().y);
    let r = 4.0 * zoom;
    painter.add(egui::Shape::convex_polygon(
        vec![egui::pos2(c.x - r, c.y - r * 0.6),
             egui::pos2(c.x + r, c.y - r * 0.6),
             egui::pos2(c.x, c.y + r * 0.8)],
        egui::Color32::from_rgb(90, 90, 90), egui::Stroke::NONE));
}

pub(crate) fn draw_block(ctx: &egui::Context, cache: &mut TexCache, painter: &egui::Painter,
              block: &Block, origin: egui::Pos2, zoom: f32) {
    draw_block_depth(ctx, cache, painter, block, origin, zoom, 0);
}

/// depth = C形嵌套层级（链头 0，body 内 +1，next 同级不变）。
/// 绘制顺序：先 next（凸口压凹口）→ 本体 → 内腔底色/引导线 → body，
/// 内层永远画在父框之上，不遮挡不溢出。
pub(crate) fn draw_block_depth(ctx: &egui::Context, cache: &mut TexCache, painter: &egui::Painter,
              block: &Block, origin: egui::Pos2, zoom: f32, depth: usize) {
    if let Some(next) = &block.next {
        draw_block_depth(ctx, cache, painter, next,
            origin + egui::vec2(0.0, block.height()*zoom), zoom, depth);
    }
    if let Some((tex, size)) = block_texture(ctx, cache, block, zoom, depth) {
        let rect = egui::Rect::from_min_size(origin, size * zoom);
        let uv = egui::Rect::from_min_max(egui::pos2(0.0,0.0), egui::pos2(1.0,1.0));
        // 柔和阴影随层级加深，内层浮起感更强
        let shadow_a = (22 + depth * 10).min(70) as u8;
        painter.image(tex.id(), rect.translate(egui::vec2(2.0, 3.5)*zoom), uv,
            egui::Color32::from_rgba_unmultiplied(0,0,0,shadow_a));
        painter.image(tex.id(), rect, uv, egui::Color32::WHITE);
    }
    match block.shape() {
        Shape::Expr => {
            if block.is_binary_expr() {
                if block.binary_label_w() > 0.0 {
                    bold_text(painter, origin + egui::vec2(12.0*zoom, EXPR_H*zoom/2.0),
                        egui::Align2::LEFT_CENTER,
                        match block.kind.as_str() {
                            "range" => tr("范围", "range"),
                            "random" => tr("随机", "random"),
                            "hw_spi_transfer" => "SPI",
                            _ => &block.label,
                        }, 14.5, zoom);
                }
                let bool_slot = matches!(block.kind.as_str(),
                    "logic_and" | "logic_or" | "logic_op");
                for (idx, (rect0, text, input)) in [
                    (block.cmp_left_rect(egui::Pos2::ZERO), &block.left_text, &block.input),
                    (block.cmp_right_rect(egui::Pos2::ZERO), &block.right_text, &block.input2),
                ].into_iter().enumerate() {
                    let slot = egui::Rect::from_min_size(
                        origin + rect0.min.to_vec2()*zoom, rect0.size()*zoom);
                    draw_slot(ctx, cache, painter, slot, zoom, depth, input, text, bool_slot);
                    let field = if idx == 0 { EditField::Left }
                                else { EditField::Right };
                    if input.is_none()
                        && block.dropdown_options(field).is_some() {
                        draw_dropdown_arrow(painter, slot, zoom);
                    }
                }
                let op_center = origin + egui::vec2(
                    (block.expr_pad() + block.binary_label_w() + block.cmp_left_w()
                        + block.op_w()/2.0)*zoom, EXPR_H*zoom/2.0);
                bold_text(painter, op_center, egui::Align2::CENTER_CENTER,
                    block.op_display(), 15.5, zoom);
                if !block.binary_suffix().is_empty() {
                    bold_text(painter, origin + egui::vec2(
                        (block.width() - block.expr_pad()
                            - Block::text_w(block.binary_suffix()) / 2.0 - 2.0)*zoom,
                        EXPR_H*zoom/2.0),
                        egui::Align2::CENTER_CENTER, block.binary_suffix(),
                        14.5, zoom);
                }
            } else if block.is_unary_expr() {
                let lx = if block.is_bool_expr() { 18.0 } else { 14.0 };
                bold_text(painter, origin + egui::vec2(lx*zoom, EXPR_H*zoom/2.0),
                    egui::Align2::LEFT_CENTER, &block.unary_label(), 14.5, zoom);
                let slot0 = block.not_slot_rect(egui::Pos2::ZERO);
                let slot = egui::Rect::from_min_size(
                    origin + slot0.min.to_vec2()*zoom, slot0.size()*zoom);
                draw_slot(ctx, cache, painter, slot, zoom, depth, &block.input,
                    &block.left_text, block.kind == "logic_not");
                if block.input.is_none()
                    && block.dropdown_options(EditField::Left).is_some() {
                    draw_dropdown_arrow(painter, slot, zoom);
                }
                if !block.unary_suffix().is_empty() {
                    bold_text(painter, origin + egui::vec2(
                        (block.unary_slot_x() + block.not_slot_w() + SUFFIX_GAP)*zoom,
                        EXPR_H*zoom/2.0),
                        egui::Align2::LEFT_CENTER, block.unary_suffix(),
                        14.5, zoom);
                }
            } else {
                let rect = egui::Rect::from_min_size(origin,
                    egui::vec2(block.width()*zoom, EXPR_H*zoom));
                bold_text(painter, rect.center(), egui::Align2::CENTER_CENTER,
                    &block.expr_text(), 14.5, zoom);
                if block.dropdown_options(EditField::Value).is_some() {
                    draw_dropdown_arrow(painter, rect, zoom);
                }
            }
        }
        Shape::Statement | Shape::CBlock => {
            let label_y = if block.is_hat_shape() { BLOCK_H*zoom/2.0 + 4.0*zoom }
                else { BLOCK_H*zoom/2.0 };
            bold_text(painter, origin + egui::vec2(BLOCK_LABEL_X*zoom, label_y),
                egui::Align2::LEFT_CENTER, &block.prefix_label(), 15.5, zoom);
            if block.is_two_slot() {
                let first0 = block.first_slot_rect(egui::Pos2::ZERO);
                let first = egui::Rect::from_min_size(
                    origin + first0.min.to_vec2()*zoom, first0.size()*zoom);
                draw_slot(ctx, cache, painter, first, zoom, depth, &None,
                    &block.left_text, false);
                if block.dropdown_options(EditField::Left).is_some() {
                    draw_dropdown_arrow(painter, first, zoom);
                }
                let mid_x = block.slot_x() + block.first_slot_w() + MID_LABEL_GAP;
                bold_text(painter, origin + egui::vec2(mid_x*zoom, BLOCK_H*zoom/2.0),
                    egui::Align2::LEFT_CENTER, block.two_slot_mid(), 15.5, zoom);
            }
            if block.has_param() {
                let slot0 = block.slot_rect(egui::Pos2::ZERO);
                let slot = egui::Rect::from_min_size(
                    origin + slot0.min.to_vec2()*zoom, slot0.size()*zoom);
                draw_slot(ctx, cache, painter, slot, zoom, depth, &block.input,
                    &block.value, block.is_condition_slot());
                if block.kind == "ext_led_color" && block.input.is_none() {
                    // 槽内左侧小色块预览，文本仍居中不遮挡
                    let c = parse_led_color(&block.value);
                    let sw = egui::Rect::from_min_size(
                        slot.min + egui::vec2(5.0, 5.0) * zoom,
                        egui::vec2(14.0, slot.height() / zoom - 10.0)
                            * zoom);
                    painter.rect_filled(sw, 3.0 * zoom,
                        egui::Color32::from_rgb(c[0], c[1], c[2]));
                    painter.rect_stroke(sw, 3.0 * zoom,
                        egui::Stroke::new(1.0,
                            egui::Color32::from_black_alpha(90)));
                }
                if block.input.is_none()
                    && block.dropdown_options(EditField::Value).is_some() {
                    draw_dropdown_arrow(painter, slot, zoom);
                }
            }
            if !block.suffix().is_empty() && block.has_param() {
                let sx = if block.is_two_slot() {
                    block.second_slot_x() + block.slot_w() + SUFFIX_GAP
                } else { block.slot_x() + block.slot_w() + SUFFIX_GAP };
                bold_text(painter, origin + egui::vec2(sx*zoom, BLOCK_H*zoom/2.0),
                    egui::Align2::LEFT_CENTER, block.suffix(), 15.5, zoom);
            }
            if block.shape() == Shape::CBlock {
                let inner_h = block.body.as_ref()
                    .map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H);
                let cavity = egui::Rect::from_min_size(
                    origin + egui::vec2((INDENT + 2.0)*zoom, BLOCK_H*zoom),
                    egui::vec2((block.width() - INDENT - 8.0)*zoom, inner_h*zoom));
                let cavity_a = (26 + depth * 12).min(64) as u8;
                painter.rect_filled(cavity, 8.0*zoom,
                    egui::Color32::from_rgba_unmultiplied(
                        block.colour[0], block.colour[1], block.colour[2], cavity_a));
                let gx = origin.x + (INDENT - 8.0)*zoom;
                painter.line_segment(
                    [egui::pos2(gx, origin.y + BLOCK_H*zoom),
                     egui::pos2(gx, origin.y + (BLOCK_H + inner_h)*zoom)],
                    egui::Stroke::new((1.6 + depth as f32 * 0.5)*zoom,
                        darken(block.colour, (0.55 - depth as f32 * 0.06).max(0.32))));
                if let Some(body) = &block.body {
                    draw_block_depth(ctx, cache, painter, body,
                        origin + egui::vec2(INDENT*zoom, BLOCK_H*zoom), zoom, depth + 1);
                }
                if block.has_else_branch() {
                    let else_y = BLOCK_H + inner_h;
                    bold_text(painter,
                        origin + egui::vec2(14.0*zoom,
                            (else_y + ELSE_BAR / 2.0)*zoom),
                        egui::Align2::LEFT_CENTER, tr("否则", "else"), 15.5, zoom);
                    let cavity2 = egui::Rect::from_min_size(
                        origin + egui::vec2((INDENT + 2.0)*zoom,
                            (else_y + ELSE_BAR)*zoom),
                        egui::vec2((block.width() - INDENT - 8.0)*zoom,
                                   block.body2_h()*zoom));
                    painter.rect_filled(cavity2, 8.0*zoom,
                        egui::Color32::from_rgba_unmultiplied(
                            block.colour[0], block.colour[1], block.colour[2], cavity_a));
                    painter.line_segment(
                        [egui::pos2(gx, origin.y + (else_y + ELSE_BAR)*zoom),
                         egui::pos2(gx, origin.y
                             + (else_y + ELSE_BAR + block.body2_h())*zoom)],
                        egui::Stroke::new((1.6 + depth as f32 * 0.5)*zoom,
                            darken(block.colour,
                                   (0.55 - depth as f32 * 0.06).max(0.32))));
                    if let Some(body2) = &block.body2 {
                        draw_block_depth(ctx, cache, painter, body2,
                            origin + block.body2_offset()*zoom, zoom, depth + 1);
                    }
                }
            }
        }
    }
}

// ---------- 选中描边：贴合积木真实轮廓 ----------
// 不再用包围盒粗黄框（圆角与积木不一致、胶囊块显得笨重）：
// 沿 block_svg 同一条轮廓路径描细金线 + 两层低透明微光，
// 胶囊/六边形/C形凹腔/帽子/语句凸凹口都贴合。
pub(crate) fn outline_quad(pts: &mut Vec<egui::Vec2>, ctrl: egui::Vec2, end: egui::Vec2) {
    let start = *pts.last().unwrap();
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        let a = start + (ctrl - start) * t;
        let b = ctrl + (end - ctrl) * t;
        pts.push(a + (b - a) * t);
    }
}

/// 积木轮廓点列（本地坐标，与 block_svg 路径一致）
pub(crate) fn block_outline_points(block: &Block) -> Vec<egui::Vec2> {
    let w = block.width();
    let mut pts: Vec<egui::Vec2> = Vec::new();
    let push = |pts: &mut Vec<egui::Vec2>, x: f32, y: f32| {
        pts.push(egui::vec2(x, y));
    };
    if block.is_bool_expr() {
        // 布尔六边形尖角
        let h = EXPR_H;
        let tip = h / 2.0;
        for (x, y) in [(tip, 1.0), (w - tip, 1.0), (w - 1.0, h / 2.0),
                       (w - tip, h - 1.0), (tip, h - 1.0), (1.0, h / 2.0)] {
            push(&mut pts, x, y);
        }
    } else if block.is_hat() {
        let h = BLOCK_H;
        let (wr, w1, hb, h1) = (w - 11.0, w - 1.0, h - 11.0, h - 1.0);
        push(&mut pts, 1.0, hb);
        outline_quad(&mut pts, egui::vec2(1.0, 2.0),
                     egui::vec2((w * 0.38).max(46.0), 2.0));
        push(&mut pts, wr, 2.0);
        outline_quad(&mut pts, egui::vec2(w1, 2.0), egui::vec2(w1, 12.0));
        push(&mut pts, w1, hb);
        outline_quad(&mut pts, egui::vec2(w1, h1), egui::vec2(wr, h1));
        for (x, y) in [(44.0, h1), (39.0, h + 5.0), (23.0, h + 5.0),
                       (18.0, h1), (11.0, h1)] {
            push(&mut pts, x, y);
        }
        outline_quad(&mut pts, egui::vec2(1.0, h1), egui::vec2(1.0, hb));
    } else { match block.shape() {
        Shape::Expr => {
            // 胶囊：左右半圆弧，圆角半径 = 半高，与本体一致
            let h = EXPR_H;
            let rad = (h - 2.0) / 2.0;
            let cy = h / 2.0;
            for (cx, a0) in [(w - rad - 1.0, -std::f32::consts::FRAC_PI_2),
                             (rad + 1.0, std::f32::consts::FRAC_PI_2)] {
                for i in 0..=10 {
                    let a = a0 + i as f32 / 10.0 * std::f32::consts::PI;
                    push(&mut pts, cx + rad * a.cos(), cy + rad * a.sin());
                }
            }
        }
        Shape::Statement => {
            let h = BLOCK_H;
            let (wr, w1, hb, h1) = (w - 11.0, w - 1.0, h - 11.0, h - 1.0);
            for (x, y) in [(11.0, 1.0), (18.0, 1.0), (23.0, 7.0),
                           (39.0, 7.0), (44.0, 1.0), (wr, 1.0)] {
                push(&mut pts, x, y);
            }
            outline_quad(&mut pts, egui::vec2(w1, 1.0), egui::vec2(w1, 11.0));
            push(&mut pts, w1, hb);
            outline_quad(&mut pts, egui::vec2(w1, h1), egui::vec2(wr, h1));
            for (x, y) in [(44.0, h1), (39.0, h + 5.0), (23.0, h + 5.0),
                           (18.0, h1), (11.0, h1)] {
                push(&mut pts, x, y);
            }
            outline_quad(&mut pts, egui::vec2(1.0, h1), egui::vec2(1.0, hb));
            push(&mut pts, 1.0, 11.0);
            outline_quad(&mut pts, egui::vec2(1.0, 1.0), egui::vec2(11.0, 1.0));
        }
        Shape::CBlock => {
            // C形：头部 -> 内凹腔（双腔含否则横栏）-> 底栏，凹口/凸口同本体
            let total = block.height();
            let (wr, w1) = (w - 9.0, w - 1.0);
            let (ind, indr) = (INDENT + 2.0, INDENT + 10.0);
            let y1 = BLOCK_H;
            let y2 = BLOCK_H + block.body_h();
            if block.is_hat_shape() {
                // 定义帽子圆顶（与程序开始同款），无上凹口
                push(&mut pts, 1.0, BLOCK_H - 11.0);
                outline_quad(&mut pts, egui::vec2(1.0, 2.0),
                             egui::vec2((w * 0.38).max(46.0), 2.0));
                push(&mut pts, wr, 2.0);
                outline_quad(&mut pts, egui::vec2(w1, 2.0),
                             egui::vec2(w1, 12.0));
            } else {
                for (x, y) in [(9.0, 1.0), (18.0, 1.0), (23.0, 7.0),
                               (39.0, 7.0), (44.0, 1.0), (wr, 1.0)] {
                    push(&mut pts, x, y);
                }
                outline_quad(&mut pts, egui::vec2(w1, 1.0),
                             egui::vec2(w1, 9.0));
            }
            push(&mut pts, w1, y1 - 9.0);
            outline_quad(&mut pts, egui::vec2(w1, y1), egui::vec2(wr, y1));
            push(&mut pts, indr, y1);
            outline_quad(&mut pts, egui::vec2(ind, y1), egui::vec2(ind, y1 + 8.0));
            push(&mut pts, ind, y2 - 8.0);
            outline_quad(&mut pts, egui::vec2(ind, y2), egui::vec2(indr, y2));
            push(&mut pts, wr, y2);
            outline_quad(&mut pts, egui::vec2(w1, y2), egui::vec2(w1, y2 + 9.0));
            if block.has_else_branch() {
                let y3 = y2 + ELSE_BAR;
                let y4 = y3 + block.body2_h();
                push(&mut pts, w1, y3 - 9.0);
                outline_quad(&mut pts, egui::vec2(w1, y3), egui::vec2(wr, y3));
                push(&mut pts, indr, y3);
                outline_quad(&mut pts, egui::vec2(ind, y3),
                             egui::vec2(ind, y3 + 8.0));
                push(&mut pts, ind, y4 - 8.0);
                outline_quad(&mut pts, egui::vec2(ind, y4),
                             egui::vec2(indr, y4));
                push(&mut pts, wr, y4);
                outline_quad(&mut pts, egui::vec2(w1, y4),
                             egui::vec2(w1, y4 + 9.0));
            }
            push(&mut pts, w1, total - 9.0);
            outline_quad(&mut pts, egui::vec2(w1, total - 1.0),
                         egui::vec2(wr, total - 1.0));
            if block.is_hat_shape() {
                // 定义底栏无下凸口，左侧直边回圆顶起点闭合
                push(&mut pts, 9.0, total - 1.0);
                outline_quad(&mut pts, egui::vec2(1.0, total - 1.0),
                             egui::vec2(1.0, total - 9.0));
            } else {
                for (x, y) in [(44.0, total - 1.0), (39.0, total + 5.0),
                               (23.0, total + 5.0), (18.0, total - 1.0),
                               (9.0, total - 1.0)] {
                    push(&mut pts, x, y);
                }
                outline_quad(&mut pts, egui::vec2(1.0, total - 1.0),
                             egui::vec2(1.0, total - 9.0));
                push(&mut pts, 1.0, 9.0);
                outline_quad(&mut pts, egui::vec2(1.0, 1.0),
                             egui::vec2(9.0, 1.0));
            }
        }
    } }
    pts
}

/// 选中描边：整条链逐块贴轮廓，细金线 + 柔和微光（克制，不抢本体）
pub(crate) fn draw_selection_outline(painter: &egui::Painter, block: &Block,
                          origin: egui::Pos2, zoom: f32) {
    if let Some(next) = &block.next {
        draw_selection_outline(painter, next,
            origin + egui::vec2(0.0, block.height() * zoom), zoom);
    }
    let mut pts: Vec<egui::Pos2> = block_outline_points(block).iter()
        .map(|p| origin + *p * zoom).collect();
    if let Some(first) = pts.first().copied() { pts.push(first); }
    // 微光两层低透明宽描边垫底，核心细线收尾
    for (width, alpha) in [(5.5_f32, 26_u8), (3.2, 52), (1.6, 235)] {
        painter.add(egui::Shape::line(pts.clone(), egui::Stroke::new(
            (width * zoom).max(1.0),
            egui::Color32::from_rgba_unmultiplied(255, 201, 92, alpha))));
    }
}

/// 递归重命名变量/模块引用
/// 整词替换标识符：A 改名不误伤 A1，文本内容不替换
/// 标识符校验：字母/下划线开头、字母数字下划线、非 Python 关键字
pub(crate) fn valid_ident(name: &str) -> bool {
    const KW: &[&str] = &["False", "None", "True", "and", "as", "assert",
        "async", "await", "break", "class", "continue", "def", "del",
        "elif", "else", "except", "finally", "for", "from", "global",
        "if", "import", "in", "is", "lambda", "nonlocal", "not", "or",
        "pass", "raise", "return", "try", "while", "with", "yield"];
    !name.is_empty() && !KW.contains(&name)
        && name.chars().next().map(|c| c.is_alphabetic() || c == '_')
            .unwrap_or(false)
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

pub(crate) fn replace_token(text: &str, old: &str, new: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            if word == old { out.push_str(new); } else { out.push_str(&word); }
            word.clear();
            out.push(c);
        }
    }
    if word == old { out.push_str(new); } else { out.push_str(&word); }
    out
}

pub(crate) fn rename_in_block(b: &mut Block, old: &str, new: &str, is_module: bool) {
    if b.var_name == old {
        let is_mod_block = b.kind.starts_with("module_");
        if is_mod_block == is_module {
            b.var_name = new.to_string();
            b.label = replace_token(&b.label, old, new);
        }
    }
    // 变量改名同步手填引用（输出 A、比较左值 A 等），
    // 否则试运行报旧变量未赋值；文本/注释/输入提示不替换
    if !is_module && !matches!(b.kind.as_str(), "text" | "comment" | "input") {
        b.value = replace_token(&b.value, old, new);
        b.left_text = replace_token(&b.left_text, old, new);
        b.right_text = replace_token(&b.right_text, old, new);
    }
    for child in [&mut b.next, &mut b.body, &mut b.body2, &mut b.input, &mut b.input2] {
        if let Some(c) = child { rename_in_block(c, old, new, is_module); }
    }
}

/// 垃圾桶删除判定只看鼠标指针，不看积木包围盒：长积木尾巴
/// 扫过垃圾桶不再误删，只有指针本身进判定区才删。
/// 指针隐藏半径故意取小（5px），垃圾桶进入半径 34px
/// （约覆盖 54x54 显示框），两者相加为进入距离；
/// 退出半径放大到 48px 形成滞回带：已触发后指针退到
/// 进入/退出之间仍保持删除状态，退过退出半径才取消，
/// 再回来必须重新进入进入半径，边界来回不抖动误判。
pub(crate) const TRASH_POINTER_RADIUS: f32 = 5.0;
pub(crate) const TRASH_ENTER_RADIUS: f32 = 34.0;
pub(crate) const TRASH_EXIT_RADIUS: f32 = 48.0;

/// 三角删除探测：快速拖向垃圾桶时，判定区沿速度方向
/// 向欠冲一侧扩展为小三角形，松手稍早也能删。
/// 慢速（<900px/s）返回 None；轨迹横向偏差须小（对准），
/// 且指针须在垃圾桶前方（欠冲侧）——已越过中心继续远离
/// 时不再靠三角新触发，只靠滞回退出半径维持已触发状态，
/// 防快速扫过/远离时误吸。三角尺寸封顶，远小于旧版。
pub(crate) fn trash_triangle(pointer: egui::Pos2, trash: egui::Rect,
                  vel: egui::Vec2) -> Option<[egui::Pos2; 3]> {
    let speed = vel.length();
    if speed < 900.0 { return None; }
    let dir = vel / speed;
    let center = trash.center();
    let to_center = center - pointer;
    let along = to_center.dot(dir);
    let lateral = to_center.dot(egui::vec2(-dir.y, dir.x)).abs();
    // along>0 欠冲（还没到中心）；along 略负是刚越过中心，
    // 再远就是远离，不给三角。along 过大是还离得远。
    if lateral > 36.0 || along > 190.0 || along < -12.0 { return None; }
    let reach = (64.0 + (speed - 900.0) * 0.02).clamp(64.0, 96.0);
    let half = (26.0 + (speed - 900.0) * 0.008).clamp(26.0, 38.0);
    let perp = egui::vec2(-dir.y, dir.x);
    let apex = center + dir * reach;
    let base = center - dir * (reach * 0.85);
    Some([apex, base + perp * half, base - perp * half])
}

pub(crate) fn point_in_triangle(p: egui::Pos2, tri: [egui::Pos2; 3]) -> bool {
    let sign = |a: egui::Pos2, b: egui::Pos2, c: egui::Pos2| {
        (a.x - c.x) * (b.y - c.y) - (b.x - c.x) * (a.y - c.y)
    };
    let d1 = sign(p, tri[0], tri[1]);
    let d2 = sign(p, tri[1], tri[2]);
    let d3 = sign(p, tri[2], tri[0]);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// 全部积木链包围盒并集的几何中心（画布坐标）；无积木返回 None。
pub(crate) fn blocks_geometric_center(blocks: &[Block]) -> Option<egui::Pos2> {
    let mut min = egui::pos2(f32::INFINITY, f32::INFINITY);
    let mut max = egui::pos2(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for b in blocks {
        min.x = min.x.min(b.x);
        min.y = min.y.min(b.y);
        max.x = max.x.max(b.x + b.chain_width());
        max.y = max.y.max(b.y + b.chain_height());
    }
    if blocks.is_empty() { None }
    else { Some(egui::pos2((min.x + max.x) / 2.0, (min.y + max.y) / 2.0)) }
}

/// 复位（zoom 回到 1.0）时的 pan：让积木几何中心落在画布中心，
/// 而不是把平移清零后积木偏在左上。无积木时 pan 归零。
/// 屏幕坐标 = canvas_rect.min + pan + 画布坐标 * zoom，
/// 故 pan = 画布中心 - canvas_rect.min - 几何中心（zoom=1）。
pub(crate) fn reset_view_pan(canvas_rect: egui::Rect, blocks: &[Block]) -> egui::Vec2 {
    match blocks_geometric_center(blocks) {
        Some(center) => canvas_rect.center() - canvas_rect.min - center.to_vec2(),
        None => egui::Vec2::ZERO,
    }
}

/// 拖拽链屏幕包围盒（功能区删除判定用；垃圾桶判定不看它）
pub(crate) fn block_screen_rect(b: &Block, canvas_rect: egui::Rect,
                     pan: egui::Vec2, zoom: f32) -> egui::Rect {
    let pos = canvas_rect.min + pan + egui::vec2(b.x, b.y) * zoom;
    egui::Rect::from_min_size(pos,
        egui::vec2(b.chain_width() * zoom, b.chain_height() * zoom))
}

/// 垃圾桶删除状态（滞回）：armed 为上一帧是否已触发。
/// 进入：指针小半径碰到进入半径，或快速欠冲进入三角区；
/// 保持：已触发且指针未退过退出半径；
/// 取消：退过退出半径且不在三角区（停在欠冲三角外也取消，
/// 快速甩入才删、停住不删，防扫过误删）。
pub(crate) fn trash_delete_armed(armed: bool, pointer: egui::Pos2,
                      trash: egui::Rect, vel: egui::Vec2) -> bool {
    let dist = (pointer - trash.center()).length();
    if dist <= TRASH_ENTER_RADIUS + TRASH_POINTER_RADIUS {
        return true;
    }
    if armed && dist <= TRASH_EXIT_RADIUS + TRASH_POINTER_RADIUS {
        return true;
    }
    match trash_triangle(pointer, trash, vel) {
        Some(tri) => point_in_triangle(pointer, tri),
        None => false,
    }
}

/// 功能区删除判定（积木本体）：包围盒进入左侧功能区的宽度
/// 达到自身宽度 35%（上限 48px），且纵向与画布重叠
pub(crate) fn block_over_function_area(block: egui::Rect, canvas_rect: egui::Rect) -> bool {
    let entered = canvas_rect.min.x - block.left();
    let need = (block.width() * 0.35).min(48.0);
    entered >= need
        && block.bottom() > canvas_rect.top()
        && block.top() < canvas_rect.bottom()
}

impl Block {
    pub(crate) fn new(kind: &str, label: &str, colour: [u8; 3], value: &str) -> Self {
        Self { kind: kind.into(), label: label.into(), colour, value: value.into(),
               var_name: String::new(),
               x: 0.0, y: 0.0, next: None, body: None, body2: None, input: None,
               input2: None, left_text: String::new(), right_text: String::new(),
               note: String::new() }
    }
    pub(crate) fn var_block(kind: &str, label: String, colour: [u8; 3], value: &str, var: &str) -> Self {
        let mut b = Self::new(kind, &label, colour, value);
        b.var_name = var.into();
        b
    }
    /// 硬件块构造：left=第一槽（引脚/端口/总线下拉），value=第二槽，
    /// 默认值在分类里填好，拖出来即可用、不留空。
    pub(crate) fn hw(kind: &str, label: &str, colour: [u8; 3],
                     left: &str, value: &str) -> Self {
        let mut b = Self::new(kind, label, colour, value);
        b.left_text = left.into();
        b.right_text = value.into();
        b
    }
    /// 下拉字段选项：引脚按 ATmega328P 编号，模式/电平/波特率/
    /// 触发方式/总线/定时器编号同样下拉选，不靠手打记参数。
    /// 返回 None 表示该槽是自由填写。
    pub(crate) fn dropdown_options(&self, field: EditField)
        -> Option<&'static [&'static str]> {
        use EditField::*;
        Some(match (self.kind.as_str(), field) {
            ("hw_pin", Value) => MEGA328P_DIGITAL_PINS,
            ("hw_pin_mode", Left) | ("hw_digital_write", Left)
            | ("hw_digital_read", Left) => MEGA328P_DIGITAL_PINS,
            ("hw_pin_toggle", Value) | ("hw_interrupt_disable", Value)
            | ("hw_interrupt_clear", Value) => MEGA328P_DIGITAL_PINS,
            ("hw_analog_read", Left) => MEGA328P_ANALOG_PINS,
            ("hw_pwm_write", Left) | ("hw_pwm_frequency", Left) =>
                MEGA328P_PWM_PINS,
            ("hw_interrupt_enable", Left)
            | ("hw_interrupt_triggered", Left) => MEGA328P_INTERRUPT_PINS,
            ("hw_pin_mode", Value) => HW_PIN_MODES,
            ("hw_digital_write", Value) => HW_LEVELS,
            ("hw_serial_init", Value) => HW_BAUD_RATES,
            ("hw_interrupt_enable", Value) => HW_TRIGGERS,
            ("hw_serial_init", Left) | ("hw_serial_write", Left)
            | ("hw_serial_available", Left) | ("hw_serial_read", Left)
            | ("hw_i2c_init", Left) | ("hw_i2c_write", Left)
            | ("hw_i2c_scan", Left) | ("hw_spi_init", Left)
            | ("hw_spi_write", Left) | ("hw_spi_transfer", Left) => HW_BUS0,
            ("hw_timer_start", Left) | ("hw_timer_read", Left)
            | ("hw_timer_stop", Value) => HW_TIMERS,
            ("ext_display_config", Left) => DISPLAY_PROTOCOLS,
            _ => return None,
        })
    }
    /// 有固定范围的数值槽：点槽/属性框里给横滑块，滑块本身
    /// 出不了界；手打纯数字超范围时确认即钳到边界（见
    /// clamp_range_text）。表达式/变量仍可嵌入，试运行时
    /// 按同一范围真校验报错。无固定上限的（重复次数/延时/频率/周期）
    /// 不给滑块，只在试运行校验非负/正整数。
    pub(crate) fn slot_range(&self, field: EditField)
        -> Option<(i32, i32)> {
        use EditField::*;
        Some(match (self.kind.as_str(), field) {
            // PWM 占空比与 SPI 字节都是 8 位：0-255
            ("hw_pwm_write", Value) | ("hw_spi_write", Value)
            | ("hw_spi_transfer", Right) => (0, 255),
            // 重复次数不设上限，不给滑块、不钳制（只校验非负整数）
            // 舵机角度 0-180 度；连续舵机速度 -100..100
            // （负反转、0 停、正正转）
            ("ext_servo_angle", Value) => (0, 180),
            ("ext_servo_speed", Value) => (-100, 100),
            // 电机速度按百分比 0-100（PWM 占空比换算）
            ("ext_motor_run", Value)
            | ("ext_motor_reverse", Value) => (0, 100),
            // 蜂鸣频率 31-8000 Hz（tone 常用可闻范围）
            ("ext_buzzer_beep", Value) => (31, 8000),
            // LED/屏幕亮度 8 位 0-255
            ("ext_led_set_brightness", Value)
            | ("ext_display_brightness", Value) => (0, 255),
            _ => return None,
        })
    }
    /// 引脚槽（下拉里除 ATmega328P 编号外还可自定义输入，
    /// 适配 ESP32/STM32 等其它主板的引脚命名）
    pub(crate) fn is_pin_field(&self, field: EditField) -> bool {
        use EditField::*;
        matches!((self.kind.as_str(), field),
            ("hw_pin", Value)
            | ("hw_pin_mode", Left) | ("hw_digital_write", Left)
            | ("hw_digital_read", Left) | ("hw_analog_read", Left)
            | ("hw_pwm_write", Left) | ("hw_pwm_frequency", Left)
            | ("hw_interrupt_enable", Left)
            | ("hw_interrupt_triggered", Left)
            | ("hw_pin_toggle", Value)
            | ("hw_interrupt_disable", Value)
            | ("hw_interrupt_clear", Value))
    }
    /// 自定义引脚归一：纯数字编号（38）、板上命名（GPIO21/PA5/
    /// P1_13/D21/A6/LED_BUILTIN/P1.13）都可，空格去掉、字母大写，
    /// 同一引脚不同写法归一成同一标识。空/含运算符/超长不合法。
    pub(crate) fn hw_custom_pin(text: &str) -> Option<String> {
        let t: String = text.trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .chars().filter(|c| !c.is_whitespace()).collect();
        if t.is_empty() || t.len() > 24 { return None; }
        if t.chars().all(|c| c.is_ascii_digit()) {
            return t.parse::<u64>().ok()
                .filter(|v| *v <= 9999).map(|v| v.to_string());
        }
        let mut chars = t.chars();
        let first = chars.next().unwrap();
        if !(first.is_ascii_alphabetic() || first == '_') { return None; }
        if !t.chars().all(|c| c.is_ascii_alphanumeric()
                || matches!(c, '_' | '.' | '-')) { return None; }
        if !t.chars().last().unwrap().is_ascii_alphanumeric() {
            return None;
        }
        Some(t.to_uppercase())
    }
    /// 引脚状态键：328P 编号归一成数字（D13->13、A0->14），
    /// 自定义引脚归一成大写命名；代码生成与试运行共用同一键。
    pub(crate) fn hw_pin_key(text: &str) -> Option<String> {
        if let Some(n) = Self::hw_pin_number(text) {
            return Some(n.to_string());
        }
        Self::hw_custom_pin(text)
    }
    /// 锁定下拉槽：只能在写死的几样里选，不接受表达式嵌入顶替。
    /// 模式（输入/输出/上拉/下拉）、电平（高/低）、波特率、触发方式
    /// 是枚举值，变量/引脚块嵌进去语义就错了（将引脚 D0 设为【引脚 D5】、
    /// 串口以波特率【变量】初始化）；串口/I2C/SPI 总线号、定时器编号
    /// 是硬件资源编号，同样只下拉选。引脚槽不锁：引脚可以是变量
    /// （循环扫引脚）或引脚块；占空比/频率/延时/发送数据等数值槽不锁，
    /// 可以嵌入表达式计算。
    pub(crate) fn slot_locked(&self, field: EditField) -> bool {
        use EditField::*;
        matches!((self.kind.as_str(), field),
            ("hw_pin_mode", Value) | ("hw_digital_write", Value)
            | ("hw_serial_init", Value)
            | ("hw_interrupt_enable", Value)
            | ("hw_serial_init", Left) | ("hw_serial_write", Left)
            | ("hw_serial_available", Left) | ("hw_serial_read", Left)
            | ("hw_i2c_init", Left) | ("hw_i2c_write", Left)
            | ("hw_i2c_scan", Left) | ("hw_spi_init", Left)
            | ("hw_spi_write", Left) | ("hw_spi_transfer", Left)
            | ("hw_timer_start", Left) | ("hw_timer_read", Left)
            | ("hw_timer_stop", Value)
            | ("ext_display_config", Left))
    }
    /// 锁定槽默认值（旧存档/导入时槽里误嵌表达式、文本已被顶掉时恢复）
    fn locked_slot_default(&self, field: EditField) -> &'static str {
        use EditField::*;
        match (self.kind.as_str(), field) {
            ("hw_pin_mode", Value) => "输出",
            ("hw_digital_write", Value) => "高电平",
            ("hw_serial_init", Value) => "115200",
            ("hw_interrupt_enable", Value) => "上升沿",
            ("ext_display_config", Left) => "I2C",
            _ => "0", // 总线号 / 定时器编号
        }
    }
    /// 把锁定槽里误嵌的表达式弹出（旧存档/导入文件可能带这种块），
    /// 槽文本为空时恢复下拉默认值；弹出的块收集到 ejected 不丢失。
    pub(crate) fn eject_locked_inputs(&mut self, ejected: &mut Vec<Block>) {
        // input 对应字段：双槽表达式/单槽表达式=左槽，语句参数槽=Value
        let input_field = if self.is_binary_expr() || self.is_unary_expr() {
            EditField::Left
        } else { EditField::Value };
        if self.slot_locked(input_field) {
            if let Some(e) = self.input.take() { ejected.push(*e); }
            let default = self.locked_slot_default(input_field);
            let text = if input_field == EditField::Left {
                &mut self.left_text
            } else { &mut self.value };
            if text.trim().is_empty() {
                *text = default.into();
            }
        }
        if self.slot_locked(EditField::Right) {
            if let Some(e) = self.input2.take() { ejected.push(*e); }
            if self.right_text.trim().is_empty() {
                self.right_text =
                    self.locked_slot_default(EditField::Right).into();
            }
        }
        for child in [&mut self.next, &mut self.body, &mut self.body2,
                      &mut self.input, &mut self.input2] {
            if let Some(c) = child { c.eject_locked_inputs(ejected); }
        }
    }
    /// 引脚名归一：D13 -> 13，A0 -> 14（328P 上 A0 即数字 14），
    /// 纯数字/变量名原样。代码生成与试运行共用，保证同一引脚同一状态。
    pub(crate) fn hw_pin_number(text: &str) -> Option<i64> {
        let t = text.trim();
        if let Some(n) = t.strip_prefix('D').or_else(|| t.strip_prefix('d')) {
            return n.parse::<i64>().ok().filter(|v| (0..=13).contains(v));
        }
        if let Some(n) = t.strip_prefix('A').or_else(|| t.strip_prefix('a')) {
            return n.parse::<i64>().ok()
                .filter(|v| (0..=5).contains(v)).map(|v| v + 14);
        }
        None
    }
    /// 绑定的变量名；旧块为空时回退 A
    pub(crate) fn var(&self) -> &str {
        if self.var_name.is_empty() { "A" } else { &self.var_name }
    }
    /// 表达式显示文本：变量块标签已含变量名，不再拼 value，避免「变量 啊 啊」
    pub(crate) fn expr_text(&self) -> String {
        if self.is_binary_expr() {
            let l = self.input.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.left_text.clone());
            let r = self.input2.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.right_text.clone());
            format!("{l} {} {r}", self.op_display())
        } else if self.is_unary_expr() {
            let inner = self.input.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.left_text.clone());
            format!("{} {inner}", self.unary_label())
        } else if self.kind == "logic_bool" {
            if self.value.trim() == "假" { tr("假", "false").into() } else { tr("真", "true").into() }
        } else if self.kind == "hw_pin" {
            format!("{} {}", tr("引脚", "pin"), self.value)
        } else if self.kind == "math_number" {
            self.value.clone()
        } else if self.kind == "list_comp" {
            let cond = self.body.as_ref()
                .map(|c| format!(" if {}", c.expr_text())).unwrap_or_default();
            format!("[{} for {} in {}{}]", self.value, self.left_text,
                    self.right_text, cond)
        } else if self.kind == "list_slice" {
            let base = self.input.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.left_text.clone());
            format!("{base}[{}]", self.value)
        } else if self.kind == "py_ternary" {
            format!("{} if {} else {}", self.value, self.left_text, self.right_text)
        } else if self.kind == "dict_create" {
            format!("{{{}}}", self.value)
        } else if self.kind == "dict_comp" {
            format!("{{{} for {} in {}}}", self.value, self.left_text,
                    self.right_text)
        } else if self.kind == "py_none" {
            "None".into()
        } else if self.kind == "attr_get" {
            let base = self.input.as_ref().map(|e| e.expr_text())
                .unwrap_or_else(|| self.left_text.clone());
            format!("{base}.{}", self.value)
        } else if self.kind == "py_call" {
            format!("{}({})", self.value, self.left_text)
        } else if self.kind == "py_walrus" {
            format!("{} := {}", self.var(), self.value)
        } else if self.kind == "py_map" {
            format!("{}({}, {})", self.label, self.value, self.right_text)
        } else if self.kind == "py_range" {
            format!("range({})", self.value)
        } else if self.kind == "py_zip" {
            format!("zip({})", self.value)
        } else if self.kind == "tuple_create" {
            format!("({})", self.value)
        } else if self.kind == "list_create" {
            format!("[{}]", self.value)
        } else if self.kind == "text" {
            format!("\"{}\"", self.value)
        } else if self.kind == "input" {
            format!("{} {}", tr("输入", "input"), self.value)
        } else if self.kind == "var_get" {
            format!("{} {}", tr("变量", "variable"), self.var())
        } else if self.value.is_empty() {
            self.label.clone()
        } else {
            format!("{} {}", self.label, self.value)
        }
    }
    /// 嵌入元素的显示名（属性框用）：变量 A / A <= 10 / 50 等
    pub(crate) fn embedded_name(&self) -> String {
        let t = self.expr_text();
        let t = t.trim();
        if t.is_empty() { self.prefix_label() } else { t.to_string() }
    }
    pub(crate) fn shape(&self) -> Shape {
        if let Some(def) = ext_block_def(&self.kind) {
            return if def.expr { Shape::Expr } else { Shape::Statement };
        }
        match self.kind.as_str() {
            "repeat" | "if" | "if_else" | "elif" | "while" | "repeat_until" | "for_each"
            | "module_def" | "class_def" | "method_def"
            | "py_try" | "py_with" => Shape::CBlock,
            "math_number" | "var_get" | "compare" | "ultrasonic" | "line_sensor"
            | "light_sensor" | "button_sensor" | "logic_and" | "logic_or"
            | "logic_op" | "logic_not" | "logic_true" | "logic_false" | "logic_bool"
            | "math_add" | "math_sub" | "math_mul" | "math_div" | "math_mod"
            | "math_arith"
            | "list_create" | "list_get" | "list_len" | "text" | "input"
            | "range" | "random" | "math_abs" | "math_floor" | "math_func"
            | "text_join" | "text_char" | "text_len" | "text_contains"
            | "math_round"
            | "module_call_expr" | "list_slice" | "list_comp" | "enumerate"
            | "py_convert" | "py_builtin" | "py_method" | "py_ternary"
            | "py_zip" | "py_range" | "dict_create" | "dict_comp" | "tuple_create"
            | "py_none" | "py_walrus" | "py_map" | "py_open" | "attr_get"
            | "py_call"
            | "hw_pin"
            | "hw_digital_read" | "hw_analog_read"
            | "hw_serial_available" | "hw_serial_read"
            | "hw_i2c_read" | "hw_i2c_scan" | "hw_spi_transfer"
            | "hw_interrupt_triggered" | "hw_timer_read"
            | "hw_millis" | "hw_micros"
                => Shape::Expr,
            _ => Shape::Statement,
        }
    }
    /// 布尔表达式：六边形尖角形态，与数值胶囊形状互斥（Scratch 式类型提示）
    pub(crate) fn is_bool_expr(&self) -> bool {
        if let Some(def) = ext_block_def(&self.kind) {
            return def.bool_expr;
        }
        matches!(self.kind.as_str(), "compare" | "logic_and" | "logic_or"
            | "logic_op" | "logic_not" | "logic_true" | "logic_false"
            | "logic_bool" | "button_sensor" | "text_contains"
            | "hw_digital_read" | "hw_interrupt_triggered")
    }
    /// 条件槽：六边形空槽，只接受布尔块嵌入
    pub(crate) fn is_condition_slot(&self) -> bool {
        matches!(self.kind.as_str(), "if" | "if_else" | "elif" | "while" | "repeat_until")
    }
    /// 帽子入口块：顶部圆弧、无上接口，只能作脚本入口
    pub(crate) fn is_hat(&self) -> bool { self.kind == "program_start" }
    /// 帽子外型：程序开始与模块定义同属帽子类型（顶部圆顶、无上凹口）。
    /// 定义仍是 C 形带腔（腔内装打包积木），但独立成链、不参与普通吸附；
    /// is_hat 只认程序开始，避免定义被当入口执行/生成 HatNext 目标。
    pub(crate) fn is_hat_shape(&self) -> bool {
        matches!(self.kind.as_str(), "program_start" | "module_def"
            | "class_def" | "method_def")
    }
    /// 双槽表达式：左框 | 运算符 | 右框（比较/逻辑与或/四则运算共用布局）
    pub(crate) fn is_binary_expr(&self) -> bool {
        matches!(self.kind.as_str(), "compare" | "logic_and" | "logic_or"
            | "logic_op" | "math_arith"
            | "math_add" | "math_sub" | "math_mul" | "math_div" | "math_mod"
            | "list_get" | "range" | "random"
            | "text_join" | "text_char" | "text_contains"
            | "hw_spi_transfer")
    }
    /// 运算符显示文本（逻辑用中文，代码生成另行映射 and/or）
    pub(crate) fn op_display(&self) -> &str {
        match self.kind.as_str() {
            "logic_and" => tr("与", "and"),
            "logic_or" => tr("或", "or"),
            "logic_op" => if self.value.trim() == "或" {
                tr("或", "or") } else { tr("与", "and") },
            "math_add" => "+",
            "math_sub" => "-",
            "math_mul" => "*",
            "math_div" => "/",
            "math_mod" => "%",
            "math_arith" => match self.value.trim() {
                "-" => "-", "*" => "*", "/" => "/", "%" => "%",
                "**" => "**", "//" => "//", "&" => "&", "|" => "|",
                "^" => "^", "<<" => "<<", ">>" => ">>", _ => "+",
            },
            "list_get" | "text_char" => tr("第", "item"),
            "range" | "random" => "到",
            "text_join" => "连接",
            "text_contains" => "包含",
            "hw_spi_transfer" => tr("传输", "transfer"),
            _ => self.cmp_op(),
        }
    }
    /// 通用模块第一槽（引脚；WiFi 连接为名称）：双槽块与
    /// 摇杆表达式存 left_text，单槽块存 value；旧程序无
    /// 引脚时回退该块默认引脚，不崩。WiFi 旧块只有名称
    /// 一槽（存 value），left 空时按旧写法取 value 为名称。
    pub(crate) fn ext_pin(&self) -> String {
        if self.kind == "ext_wifi_connect" {
            let (name, _) = self.wifi_name_password();
            return name;
        }
        let raw = if self.is_two_slot() || self.is_unary_expr() {
            self.left_text.trim()
        } else {
            self.value.trim()
        };
        if raw.is_empty() {
            ext_default_pin(&self.kind).unwrap_or("").into()
        } else { raw.to_string() }
    }
    /// LED 引脚（ext_pin 的 LED 别名，旧调用点保留）
    pub(crate) fn led_pin(&self) -> String { self.ext_pin() }
    /// WiFi 名称/密码：新双槽 left=名称、value=密码；
    /// 旧单槽 value=名称、密码为空；都空回退示例名，
    /// 试运行/下载再真校验名称非空。
    pub(crate) fn wifi_name_password(&self) -> (String, String) {
        let name = self.left_text.trim();
        if !name.is_empty() {
            return (name.to_string(),
                    self.value.trim().to_string());
        }
        let old = self.value.trim();
        if !old.is_empty() {
            return (old.to_string(), String::new());
        }
        ("MyWiFi".into(), String::new())
    }
    /// 通用模块引脚真校验：LED 引脚须数字（NeoPixel 对象
    /// 按引脚生成），其余接受数字/D13/A0/GPIO21/PA5 等
    /// 通用命名；不合法返回真报错文案。无引脚块直接通过。
    pub(crate) fn validate_ext_pin(&self) -> Result<(), String> {
        if ext_default_pin(&self.kind).is_none() {
            return Ok(());
        }
        let pin = self.ext_pin();
        if self.kind.starts_with("ext_led_") {
            return match pin.parse::<i64>() {
                Ok(v) if (0..=255).contains(&v) => Ok(()),
                _ => Err(format!(
                    "LED 引脚「{pin}」不是 0-255 的数字")),
            };
        }
        if Self::hw_pin_key(&pin).is_none() {
            return Err(format!(
                "引脚「{pin}」不合法，可填数字/D13/A0/GPIO21 等"));
        }
        Ok(())
    }
    /// 单槽引脚块（点亮/熄灭/各停止）：value 就是引脚，
    /// 旧程序空值回退默认引脚
    pub(crate) fn is_ext_pin_only(&self) -> bool {
        matches!(self.kind.as_str(),
            "ext_led_on" | "ext_led_off" | "ext_servo_stop"
            | "ext_buzzer_stop" | "ext_motor_stop")
    }
    pub(crate) fn has_param(&self) -> bool {
        if let Some(def) = ext_block_def(&self.kind) {
            return def.has_param;
        }
        !matches!(self.kind.as_str(), "motor_stop" | "program_start"
            | "break" | "continue" | "logic_true" | "logic_false" | "logic_bool"
            | "hw_millis" | "hw_micros" | "hw_pin")
    }
    /// 带「否则」第二腔的块（如果否则 / 否则如果）
    pub(crate) fn has_else_branch(&self) -> bool {
        matches!(self.kind.as_str(), "if_else" | "elif" | "py_try")
    }
    /// 双槽语句：前槽 + 中间词 + 后槽，一句话读顺。
    /// 硬件双参数块前槽是引脚/端口/总线下拉，后槽是模式/电平/数值。
    pub(crate) fn is_two_slot(&self) -> bool {
        matches!(self.kind.as_str(), "for_each" | "list_append"
            | "hw_pin_mode" | "hw_digital_write" | "hw_pwm_write"
            | "hw_pwm_frequency" | "hw_serial_init" | "hw_serial_write"
            | "hw_i2c_init" | "hw_i2c_write" | "hw_spi_init"
            | "hw_spi_write" | "hw_interrupt_enable" | "hw_timer_start"
            | "ext_led_color" | "ext_led_set_brightness"
            | "ext_servo_angle" | "ext_servo_speed"
            | "ext_buzzer_beep"
            | "ext_motor_run" | "ext_motor_reverse"
            | "ext_wifi_connect" | "ext_display_config")
    }
    /// 单槽表达式（非/长度/绝对值/取整/调用表达式）
    pub(crate) fn is_unary_expr(&self) -> bool {
        matches!(self.kind.as_str(), "logic_not" | "list_len" | "math_abs"
            | "math_floor" | "math_func" | "module_call_expr"
            | "text_len" | "math_round" | "list_slice" | "enumerate"
            | "py_convert" | "py_builtin" | "py_method"
            | "hw_digital_read" | "hw_analog_read"
            | "hw_serial_available" | "hw_serial_read"
            | "hw_i2c_read" | "hw_i2c_scan"
            | "hw_interrupt_triggered" | "hw_timer_read"
            | "ext_joy_x" | "ext_joy_y" | "ext_joy_pressed")
    }
    pub(crate) fn unary_label(&self) -> String {
        match self.kind.as_str() {
            "logic_not" => tr("非", "not").into(),
            "list_len" => tr("长度", "length of").into(),
            "text_len" => tr("文本长度", "length of text").into(),
            "math_round" => tr("四舍五入", "round").into(),
            "math_abs" => tr("绝对值", "abs").into(),
            "math_floor" => tr("取整", "floor").into(),
            "math_func" => {
                let v = self.value.trim();
                if MATH_FUNCS.contains(&v) {
                    // value 存中文函数名（代码生成/试运行按中文匹配），
                    // 英文界面只换显示名
                    if ui_en() { math_func_en(v).into() }
                    else { v.to_string() }
                } else { tr("绝对值", "abs").into() }
            }
            "module_call_expr" => format!("{} {}", tr("调用", "call"), self.var()),
            "list_slice" => format!("{}[{}]", tr("切片", "slice"), self.value),
            "enumerate" => tr("枚举", "enumerate").into(),
            "py_convert" => self.value.clone(),
            "py_builtin" => {
                // value 编码 名[:rev][:key=函数名]，标签只显名与 key
                let v = self.value.trim();
                match v.split(':').find_map(|p| p.strip_prefix("key=")) {
                    Some(k) => format!("{} key={k}",
                        v.split(':').next().unwrap_or(v)),
                    None => v.split(':').next().unwrap_or(v).to_string(),
                }
            }
            "py_method" => format!(".{}()", self.value),
            "hw_digital_read" => tr("引脚", "pin").into(),
            "hw_analog_read" => tr("模拟引脚", "analog pin").into(),
            "hw_serial_available" => tr("串口", "serial").into(),
            "hw_serial_read" => tr("串口", "serial").into(),
            "hw_i2c_read" => tr("I2C 读寄存器", "I2C read register").into(),
            "hw_i2c_scan" => tr("扫描 I2C 总线", "scan I2C bus").into(),
            "hw_interrupt_triggered" => tr("引脚", "pin").into(),
            "hw_timer_read" => tr("定时器", "timer").into(),
            "ext_joy_x" => "摇杆X轴 引脚".into(),
            "ext_joy_y" => "摇杆Y轴 引脚".into(),
            "ext_joy_pressed" => "摇杆按下 引脚".into(),
            "py_range" => format!("range({})", self.value),
            _ => self.label.clone(),
        }
    }
    /// 单槽表达式后缀：引脚【D13】电平、模拟引脚【A0】的值
    pub(crate) fn unary_suffix(&self) -> &'static str {
        match self.kind.as_str() {
            "hw_digital_read" => tr("电平", "level"),
            "hw_analog_read" => tr("的值", "value"),
            "hw_serial_available" => tr("可用字节", "bytes available"),
            "hw_serial_read" => tr("读取字节", "read byte"),
            "hw_interrupt_triggered" => tr("中断已触发", "interrupt triggered"),
            "hw_timer_read" => tr("已运行毫秒", "elapsed ms"),
            _ => "",
        }
    }
    /// body 腔高度（空腔占位）
    pub(crate) fn body_h(&self) -> f32 {
        self.body.as_ref().map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H)
    }
    pub(crate) fn body2_h(&self) -> f32 {
        self.body2.as_ref().map(|b| b.chain_height()).unwrap_or(EMPTY_BODY_H)
    }
    /// 「否则」分支腔原点相对块原点的偏移
    pub(crate) fn body2_offset(&self) -> egui::Vec2 {
        egui::vec2(INDENT, BLOCK_H + self.body_h() + ELSE_BAR)
    }
    /// 文字宽度估算（积木几何与绘制共用同一把尺，防文字被槽/框遮挡）。
    /// 绘制字号 15.5 粗体（bold_text 还叠 0.55px 伪粗），估算必须
    /// 不小于真实字宽：汉字全角 15.5 + 余量按 16，大写字母远宽于
    /// 小写（W/M 最宽），不能 ASCII 一律按 8 估——此前 "PWM 占空比"
    /// 中间词被低估约 10px，后槽把「比/率」盖住。宁可积木略宽，
    /// 不可文字被遮；新增标签/中间词/后缀后跑 tests 的遮挡审计。
    pub(crate) fn text_w(text: &str) -> f32 {
        text.chars().map(|c| match c {
            ' ' => 5.0,
            'W' => 15.0,
            'M' => 13.5,
            'I' => 5.5,
            'A'..='Z' => 11.0,
            '0'..='9' => 9.5,
            'm' => 13.0,
            'w' => 11.5,
            'i' | 'l' | 'j' => 4.5,
            'f' | 't' | 'r' => 6.0,
            'a'..='z' => 9.5,
            '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 5.0,
            '(' | ')' | '[' | ']' | '{' | '}' => 6.5,
            '+' | '-' | '*' | '/' | '%' | '=' | '<' | '>' => 10.0,
            '_' => 9.5,
            c if c.is_ascii() => 9.0,
            _ => 16.0,
        }).sum()
    }
    pub(crate) fn slot_w(&self) -> f32 {
        match &self.input {
            // 嵌入块按 EMBED_SCALE 完整绘制，槽宽随缩放后块宽自适应
            Some(e) => (e.width() * EMBED_SCALE).max(SLOT_W),
            // 空输入统一宽；条件槽为六边形略宽，内容超出才随内容变宽
            None => (Self::text_w(&self.value) + 34.0
                + if self.dropdown_options(EditField::Value).is_some()
                  { 14.0 } else { 0.0 })
                .clamp(if self.is_condition_slot() { 52.0 } else { SLOT_W }, 190.0),
        }
    }
    /// 前缀标签（输入框之前）：按 kind 归一化，保证顺序为 前缀【输入框】后缀，
    /// 如 等待【】毫秒、重复执行【】次、重复执行直到【】，旧积木标签也不会错位
    pub(crate) fn prefix_label(&self) -> String {
        match self.kind.as_str() {
            "time_wait" => tr("等待", "wait").into(),
            "repeat" => tr("重复执行", "repeat").into(),
            // kind 仍为 while 兼容旧存档，语义已改为 until：重复执行直到【条件】
            "while" | "repeat_until" => tr("重复执行直到", "repeat until").into(),
            "if" | "if_else" => tr("如果", "if").into(),
            "elif" => tr("否则如果", "else if").into(),
            "for_each" => tr("遍历", "for each").into(),
            "list_append" => tr("向", "add to").into(),
            "return" => tr("返回", "return").into(),
            "comment" => tr("注释", "comment").into(),
            "break" => tr("跳出循环", "break").into(),
            "continue" => tr("继续", "continue").into(),
            "text_print" => tr("输出", "print").into(),
            "program_start" => tr("程序开始", "program start").into(),
            "var_set" => if ui_en() { format!("set {} to", self.var()) } else { format!("设 {} 为", self.var()) },
            "var_change" => if ui_en() { format!("change {} by", self.var()) } else { format!("{} 增加", self.var()) },
            "var_get" => format!("{} {}", tr("变量", "variable"), self.var()),
            "module_def" => format!("{} {}", tr("定义", "define"), self.var()),
            "class_def" => format!("{} {}", tr("类", "class"), self.var()),
            "method_def" => format!("{} {}", tr("方法", "method"), self.var()),
            "module_call" => format!("{} {}", tr("调用", "call"), self.var()),
            "method_call" => format!("{}.{}", self.left_text, self.var()),
            "attr_set" => if ui_en() { format!("set {}.{} to", self.left_text, self.var()) } else { format!("设 {}.{} 为", self.left_text, self.var()) },
            "list_set" => if ui_en() { format!("set {}[{}] to", self.left_text, self.value) } else { format!("设 {}[{}] 为", self.left_text, self.value) },
            "py_unpack" => if ui_en() { format!("unpack {} to", self.left_text) } else { format!("解包 {} 为", self.left_text) },
            "list_method" => format!("{}.{}()", self.left_text, self.value),
            "ext_led_color" => "设置LED颜色 引脚".into(),
            "ext_led_set_brightness" => "设置LED亮度 引脚".into(),
            "ext_servo_angle" => "舵机转到 引脚".into(),
            "ext_servo_speed" => "舵机速度 引脚".into(),
            "ext_buzzer_beep" => "蜂鸣 引脚".into(),
            "ext_motor_run" => "电机转动 引脚".into(),
            "ext_motor_reverse" => "电机反转 引脚".into(),
            "ext_wifi_connect" => "连接WiFi 名称".into(),
            "ext_display_config" => "屏幕设置 协议".into(),
            "hw_pin" => tr("引脚", "pin").into(),
            "hw_pin_mode" => tr("将引脚", "set pin").into(),
            "hw_digital_write" | "hw_pwm_write" | "hw_pwm_frequency"
            | "hw_interrupt_enable" => tr("引脚", "pin").into(),
            "hw_pin_toggle" => tr("翻转引脚", "toggle pin").into(),
            "hw_serial_init" | "hw_serial_write" =>
                tr("串口", "serial").into(),
            "hw_i2c_init" | "hw_i2c_write" => "I2C".into(),
            "hw_spi_init" | "hw_spi_write" | "hw_spi_transfer" =>
                "SPI".into(),
            "hw_delay_ms" | "hw_delay_us" => tr("延时", "delay").into(),
            "hw_interrupt_disable" => tr("禁用引脚", "disable pin").into(),
            "hw_interrupt_clear" => tr("清除引脚", "clear pin").into(),
            "hw_timer_start" => tr("定时器", "timer").into(),
            "hw_timer_stop" => tr("停止定时器", "stop timer").into(),
            "hw_millis" => tr("运行时间（毫秒）", "millis").into(),
            "hw_micros" => tr("运行时间（微秒）", "micros").into(),
            "py_try" => tr("尝试", "try").into(),
            "py_assert" => tr("断言", "assert").into(),
            "py_del" => format!("{} {}", tr("删除", "delete"), self.left_text),
            "py_raise" => tr("抛出错误", "raise").into(),
            _ => self.label.clone(),
        }
    }
    pub(crate) fn slot_x(&self) -> f32 { BLOCK_LABEL_X + Self::text_w(&self.prefix_label()) + LABEL_SLOT_GAP }
    pub(crate) fn second_slot_x(&self) -> f32 {
        self.slot_x() + self.first_slot_w() + MID_LABEL_GAP
            + Self::text_w(self.two_slot_mid()) + MID_LABEL_GAP
    }
    pub(crate) fn header_w(&self) -> f32 {
        if self.is_two_slot() {
            // 后缀（初始化/Hz/毫秒）画在后槽之后，宽度必须一并算入，
            // 否则文字会画到积木框外（串口初始化/PWM 频率等）
            self.second_slot_x() + self.slot_w()
                + if self.suffix().is_empty() { BLOCK_TRAILING_PAD }
                  else { SUFFIX_GAP + Self::text_w(self.suffix())
                         + BLOCK_TRAILING_PAD }
        } else if self.has_param() {
            let slot_end = if self.is_two_slot() {
                self.second_slot_x() + self.slot_w()
            } else { self.slot_x() + self.slot_w() };
            slot_end + 12.0
                + if self.suffix().is_empty() { 0.0 }
                  else { Self::text_w(self.suffix()) + SUFFIX_GAP }
        }
        else { BLOCK_LABEL_X + Self::text_w(&self.prefix_label()) + BLOCK_TRAILING_PAD }
    }
    pub(crate) fn cmp_op(&self) -> &str {
        if self.value.trim().is_empty() { "<" } else { self.value.trim() }
    }
    pub(crate) fn cmp_slot_w(text: &str, input: &Option<Box<Block>>) -> f32 {
        match input {
            Some(e) => (e.width() * EMBED_SCALE).max(SLOT_W),
            // 比较左右框空时与普通参数槽同为 40x26
            None => (Self::text_w(text) + 26.0).clamp(SLOT_W, 120.0),
        }
    }
    pub(crate) fn cmp_left_w(&self) -> f32 { Self::cmp_slot_w(&self.left_text, &self.input) }
    pub(crate) fn cmp_right_w(&self) -> f32 { Self::cmp_slot_w(&self.right_text, &self.input2) }
    /// 双槽表达式左侧标签宽（范围/随机/SPI 带标签，其余为 0）。
    /// 标签从 x=12 画起、左槽在 expr_pad+label_w 处，label_w 必须
    /// 按 text_w 实算留间隙，不能写死——英文 random 写死 56 时
    /// 标签尾巴会压到左槽。
    pub(crate) fn binary_label_w(&self) -> f32 {
        match self.kind.as_str() {
            "range" => Self::text_w(tr("范围", "range")) + 10.0,
            "random" => Self::text_w(tr("随机", "random")) + 10.0,
            "hw_spi_transfer" => Self::text_w("SPI") + 10.0,
            _ => 0.0,
        }
    }
    pub(crate) fn expr_pad(&self) -> f32 { if self.is_bool_expr() { 16.0 } else { 10.0 } }
    pub(crate) fn cmp_left_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(
            origin + egui::vec2(self.expr_pad() + self.binary_label_w(), 3.0),
            egui::vec2(self.cmp_left_w(), EXPR_H - 6.0))
    }
    pub(crate) fn op_w(&self) -> f32 {
        OP_W.max(Self::text_w(self.op_display()) + 10.0)
    }
    pub(crate) fn binary_suffix(&self) -> &'static str {
        match self.kind.as_str() {
            "list_get" => tr("项", ""),
            "text_char" => tr("个字符", "of text"),
            _ => "",
        }
    }
    pub(crate) fn cmp_right_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(
            origin + egui::vec2(self.expr_pad() + self.binary_label_w()
                + self.cmp_left_w() + self.op_w(), 3.0),
            egui::vec2(self.cmp_right_w(), EXPR_H - 6.0))
    }
    /// 单槽表达式的槽（复用 left_text/input 存操作数）
    pub(crate) fn not_slot_w(&self) -> f32 {
        Self::cmp_slot_w(&self.left_text, &self.input)
            + if self.input.is_none()
                && self.dropdown_options(EditField::Left).is_some()
              { 14.0 } else { 0.0 }
    }
    pub(crate) fn unary_slot_x(&self) -> f32 { (if self.is_bool_expr() { 18.0 } else { 14.0 }) + Self::text_w(&self.unary_label()) + LABEL_SLOT_GAP }
    pub(crate) fn not_slot_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(origin + egui::vec2(self.unary_slot_x(), 3.0),
            egui::vec2(self.not_slot_w(), EXPR_H - 6.0))
    }
    /// 双槽语句前槽（遍历变量名 / 列表名，纯文本）
    pub(crate) fn first_slot_w(&self) -> f32 {
        (Self::text_w(&self.left_text) + 26.0
            + if self.dropdown_options(EditField::Left).is_some()
              { 14.0 } else { 0.0 }).clamp(SLOT_W, 140.0)
    }
    pub(crate) fn first_slot_rect(&self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(
            origin + egui::vec2(self.slot_x(), (BLOCK_H - SLOT_H) / 2.0),
            egui::vec2(self.first_slot_w(), SLOT_H))
    }
    pub(crate) fn two_slot_mid(&self) -> &'static str {
        match self.kind.as_str() {
            "for_each" => tr("在", "in"),
            "hw_pin_mode" => tr("设为", "to"),
            "hw_digital_write" => tr("输出", "output"),
            "hw_pwm_write" => tr("PWM 占空比", "PWM duty"),
            "hw_pwm_frequency" => tr("PWM 频率", "PWM frequency"),
            "hw_serial_init" => tr("以波特率", "at baud"),
            "hw_serial_write" => tr("发送", "send"),
            "hw_i2c_init" | "hw_spi_init" => tr("频率", "frequency"),
            "hw_i2c_write" => tr("写寄存器", "write register"),
            "hw_spi_write" => tr("发送", "send"),
            "hw_interrupt_enable" => tr("中断触发", "interrupt on"),
            "hw_timer_start" => tr("周期", "period"),
            "ext_led_color" => "色值",
            "ext_led_set_brightness" => "亮度",
            "ext_servo_angle" => "角度",
            "ext_servo_speed" => "速度",
            "ext_buzzer_beep" => "频率",
            "ext_motor_run" | "ext_motor_reverse" => "速度",
            "ext_wifi_connect" => "密码",
            "ext_display_config" => "分辨率",
            _ => tr("添加", "add"),
        }
    }
    /// 等待/延时单位：left_text 存「秒」为秒，其余（含旧存档空）毫秒
    pub(crate) fn delay_is_seconds(&self) -> bool {
        matches!(self.left_text.trim(), "秒" | "s" | "sec")
    }
    pub(crate) fn suffix(&self) -> &'static str {
        match self.kind.as_str() {
            "time_wait" | "hw_delay_ms" => if self.delay_is_seconds() {
                tr("秒", "s")
            } else { tr("毫秒", "ms") },
            "hw_delay_us" => tr("微秒", "us"),
            "repeat" => tr("次", "times"),
            "hw_pwm_frequency" | "hw_i2c_init" | "hw_spi_init" => "Hz",
            "hw_serial_init" => tr("初始化", "init"),
            "hw_timer_start" => tr("毫秒", "ms"),
            "hw_interrupt_disable" => tr("中断", "interrupt"),
            "hw_interrupt_clear" => tr("中断标志", "interrupt flag"),
            "if" | "if_else" | "elif" => tr("那么", "then"),
            _ => "",
        }
    }
    pub(crate) fn width(&self) -> f32 {
        if self.is_binary_expr() {
            let suffix = self.binary_suffix();
            let suffix_w = if suffix.is_empty() { 0.0 }
                else { Self::text_w(suffix) + 10.0 };
            return self.expr_pad() + self.binary_label_w() + self.cmp_left_w()
                + self.op_w() + self.cmp_right_w() + self.expr_pad() + suffix_w;
        }
        if self.is_unary_expr() {
            let suffix = self.unary_suffix();
            return self.unary_slot_x() + self.not_slot_w() + self.expr_pad()
                + if suffix.is_empty() { 0.0 }
                  else { Self::text_w(suffix) + SUFFIX_GAP };
        }
        match self.shape() {
            Shape::Expr => (Self::text_w(&self.expr_text()) + if self.is_bool_expr() { 40.0 } else { 28.0 }).max(EXPR_MIN_W),
            // 语句块宽贴合标签+槽，不设大最小宽留空白
            Shape::Statement => self.header_w().max(72.0),
            Shape::CBlock => {
                // 自适应：空腔时宽度只跟头部走（紧凑），放入积木才按
                // 最深层内容递归撑开，右侧留 10 内边距不溢出
                let empty_w = self.header_w(); // 空时总宽只贴头部，底栏不超头部
                let body_w = self.body.as_ref()
                    .map(|b| INDENT + b.chain_width() + 10.0)
                    .unwrap_or(empty_w);
                let body2_w = if self.has_else_branch() {
                    self.body2.as_ref()
                        .map(|b| INDENT + b.chain_width() + 10.0)
                        .unwrap_or(empty_w)
                } else { 0.0 };
                self.header_w().max(body_w).max(body2_w)
            }
        }
    }
    pub(crate) fn chain_width(&self) -> f32 {
        self.width().max(self.next.as_ref().map(|n| n.chain_width()).unwrap_or(0.0))
    }
    pub(crate) fn slot_rect(&self, origin: egui::Pos2) -> egui::Rect {
        let x = if self.is_two_slot() { self.second_slot_x() } else { self.slot_x() };
        egui::Rect::from_min_size(
            origin + egui::vec2(x, (BLOCK_H - SLOT_H) / 2.0),
            egui::vec2(self.slot_w(), SLOT_H))
    }
    /// input 嵌入块的原点（双槽左/单槽/语句参数槽）
    pub(crate) fn input_origin(&self, origin: egui::Pos2) -> egui::Pos2 {
        let rect = if self.is_binary_expr() {
            self.cmp_left_rect(origin)
        } else if self.is_unary_expr() {
            self.not_slot_rect(origin)
        } else {
            self.slot_rect(origin)
        };
        // 嵌入块缩放绘制且在槽内居中，原点与绘制位置一致
        match &self.input {
            Some(e) => rect.min + egui::vec2(
                ((rect.width() - e.width() * EMBED_SCALE) / 2.0).max(0.0), 0.0),
            None => rect.min,
        }
    }
    /// input2 嵌入块原点（双槽右框，缩放居中与绘制一致）
    pub(crate) fn input2_origin(&self, origin: egui::Pos2) -> egui::Pos2 {
        let rect = self.cmp_right_rect(origin);
        match &self.input2 {
            Some(e) => rect.min + egui::vec2(
                ((rect.width() - e.width() * EMBED_SCALE) / 2.0).max(0.0), 0.0),
            None => rect.min,
        }
    }
    pub(crate) fn height(&self) -> f32 {
        match self.shape() {
            Shape::Expr => EXPR_H,
            Shape::Statement => BLOCK_H,
            Shape::CBlock => BLOCK_H + self.body_h()
                + if self.has_else_branch() {
                    ELSE_BAR + self.body2_h()
                } else { 0.0 }
                + BOTTOM_BAR,
        }
    }
    pub(crate) fn chain_height(&self) -> f32 {
        self.height() + self.next.as_ref().map(|n| n.chain_height()).unwrap_or(0.0)
    }
    /// 参数槽代码：优先嵌入的表达式块，否则 value；空/不完整参数生成 None 占位
    pub(crate) fn param(&self) -> String {
        match &self.input {
            Some(e) => e.expr_code(),
            None => {
                let v = self.value.trim();
                if v.is_empty() { return "None".into(); }
                // if/while 条件不完整（如只有运算符、缺一侧）同样占位
                if matches!(self.kind.as_str(), "if" | "if_else" | "elif" | "while" | "repeat_until")
                    && !cond_text_valid(v) {
                    return "None".into();
                }
                v.to_string()
            }
        }
    }
    /// 通用硬件积木（不同开发板共用基础接口）：参数各占一槽，
    /// 如 将引脚【D13】设为【输出】。生成代码走 hw.* 通用接口占位，
    /// 将来导入开发板时由板级驱动把 hw.* 映射到该板 API；试运行只维护
    /// 模拟状态（引脚电平/串口队列/I2C 寄存器等），不接真机、明说模拟。
    /// 参数类型码：p 引脚/端口/总线/编号，m 模式，l 电平，n 数值，
    /// i 正整数，b 字节，a I2C 地址，t 文本数据，d SPI 字节数据，g 触发方式
    pub(crate) fn hw_spec(&self) -> Option<(&'static str, &'static str)> {
        Some(match self.kind.as_str() {
            "hw_pin_mode" => ("pin_mode", "pm"),
            "hw_digital_write" => ("digital_write", "pl"),
            "hw_pin_toggle" => ("pin_toggle", "p"),
            "hw_digital_read" => ("digital_read", "p"),
            "hw_analog_read" => ("analog_read", "p"),
            "hw_pwm_write" => ("pwm_write", "pn"),
            "hw_pwm_frequency" => ("pwm_frequency", "pi"),
            "hw_serial_init" => ("serial_init", "pi"),
            "hw_serial_write" => ("serial_write", "pt"),
            "hw_serial_available" => ("serial_available", "p"),
            "hw_serial_read" => ("serial_read", "p"),
            "hw_i2c_init" => ("i2c_init", "pi"),
            "hw_i2c_write" => ("i2c_write", "pabb"),
            "hw_i2c_read" => ("i2c_read", "pab"),
            "hw_i2c_scan" => ("i2c_scan", "p"),
            "hw_spi_init" => ("spi_init", "pi"),
            "hw_spi_write" => ("spi_write", "pd"),
            "hw_spi_transfer" => ("spi_transfer", "pd"),
            "hw_delay_ms" => ("delay_ms", "n"),
            "hw_delay_us" => ("delay_us", "n"),
            "hw_interrupt_enable" => ("interrupt_enable", "pg"),
            "hw_interrupt_disable" => ("interrupt_disable", "p"),
            "hw_interrupt_triggered" => ("interrupt_triggered", "p"),
            "hw_interrupt_clear" => ("interrupt_clear", "p"),
            "hw_timer_start" => ("timer_start", "pi"),
            "hw_timer_stop" => ("timer_stop", "p"),
            "hw_timer_read" => ("timer_read", "p"),
            "hw_millis" => ("millis", ""),
            "hw_micros" => ("micros", ""),
            _ => return None,
        })
    }
    pub(crate) fn hw_normalize_mode(text: &str) -> Option<&'static str> {
        match text.trim().trim_matches(|c| c == '"' || c == '\'')
            .to_lowercase().as_str() {
            "输入" | "in" | "input" => Some("input"),
            "输出" | "out" | "output" => Some("output"),
            "上拉" | "上拉输入" | "pull_up" | "pullup"
            | "input_pullup" => Some("input_pullup"),
            "下拉" | "下拉输入" | "pull_down" | "pulldown"
            | "input_pulldown" => Some("input_pulldown"),
            _ => None,
        }
    }
    pub(crate) fn hw_normalize_trigger(text: &str) -> Option<&'static str> {
        match text.trim().trim_matches(|c| c == '"' || c == '\'')
            .to_lowercase().as_str() {
            "上升沿" | "rising" | "rising_edge" => Some("rising"),
            "下降沿" | "falling" | "falling_edge" => Some("falling"),
            "双边沿" | "both" | "change" => Some("both"),
            "高电平" | "high" => Some("high"),
            "低电平" | "low" => Some("low"),
            _ => None,
        }
    }
    pub(crate) fn hw_normalize_level(text: &str) -> Option<f64> {
        match text.trim().trim_matches(|c| c == '"' || c == '\'')
            .to_lowercase().as_str() {
            "高" | "高电平" | "high" | "1" | "true" | "真" => Some(1.0),
            "低" | "低电平" | "low" | "0" | "false" | "假" => Some(0.0),
            _ => None,
        }
    }
    pub(crate) fn hw_code_arg(raw: &str, code: char) -> String {
        let t = raw.trim();
        if t.is_empty() { return "None".into(); }
        match code {
            'm' => match Self::hw_normalize_mode(t) {
                Some(m) => format!("\"{m}\""),
                None => format!("{:?}", t.trim_matches(|c| c == '"' || c == '\'')),
            },
            'g' => match Self::hw_normalize_trigger(t) {
                Some(g) => format!("\"{g}\""),
                None => format!("{:?}", t.trim_matches(|c| c == '"' || c == '\'')),
            },
            'l' => match Self::hw_normalize_level(t) {
                Some(v) => fmt_num(Some(v)),
                None => t.to_string(),
            },
            'p' if Self::hw_pin_number(t).is_some() => {
                // D13 -> 13；A0 保留板上写法（Arduino 常量 A0=14）
                if t.starts_with('A') || t.starts_with('a') {
                    t.to_uppercase()
                } else {
                    Self::hw_pin_number(t).unwrap().to_string()
                }
            }
            // 自定义引脚（已归一的大写命名/纯数字编号）按字面量生成：
            // GPIO21/PA5 等标识符原样，P1.13 等非标识符加引号；
            // 混合大小写无数字的标识符是变量引用，不当引脚字面量
            'p' if Self::hw_custom_pin(t).as_deref() == Some(t) => {
                if py_number_value(t).is_some() || py_is_ident(t) {
                    t.to_string()
                } else { format!("{t:?}") }
            }
            'p' | 't' => {
                if t.starts_with('"') || t.starts_with('\'')
                    || py_number_value(t).is_some() || py_is_ident(t)
                    || t.contains(['+', '-', '*', '/', '%', '(', '[']) {
                    t.to_string()
                } else { format!("{t:?}") }
            }
            _ => t.to_string(),
        }
    }
    pub(crate) fn hw_normalize_value(&self, value: Value, code: char)
        -> Result<Value, String> {
        let label = self.prefix_label();
        let int_in = |v: &Value, lo: f64, hi: f64, what: &str|
            -> Result<Value, String> {
            match v {
                Value::Num(n) if n.is_finite() && n.fract() == 0.0
                    && *n >= lo && *n <= hi => Ok(Value::Num(*n)),
                _ => Err(format!(
                    "{label}的{what}须为 {lo} 到 {hi} 的整数，实际 {}",
                    v.display())),
            }
        };
        match code {
            'p' => match &value {
                Value::Str(t) if Self::hw_pin_key(t).is_some() =>
                    Ok(Value::Str(Self::hw_pin_key(t).unwrap())),
                Value::Num(n) if n.is_finite() && n.fract() == 0.0
                    && *n >= 0.0 => Ok(Value::Str(fmt_num(Some(*n)))),
                Value::Str(t) if !t.trim().is_empty() =>
                    Ok(Value::Str(t.trim().into())),
                _ => Err(format!(
                    "{label}的引脚/端口/编号不合法：{}", value.display())),
            },
            'm' => match &value {
                Value::Str(t) => Self::hw_normalize_mode(t)
                    .map(|m| Value::Str(m.into()))
                    .ok_or_else(|| format!(
                        "{label}的模式须为 输入/输出/上拉输入/下拉输入，实际 {t}")),
                _ => Err(format!("{label}的模式不合法：{}", value.display())),
            },
            'g' => match &value {
                Value::Str(t) => Self::hw_normalize_trigger(t)
                    .map(|g| Value::Str(g.into()))
                    .ok_or_else(|| format!(
                        "{label}的触发须为 上升沿/下降沿/双边沿/高电平/低电平，实际 {t}")),
                _ => Err(format!("{label}的触发不合法：{}", value.display())),
            },
            'l' => match &value {
                Value::Bool(b) => Ok(Value::Num(if *b { 1.0 } else { 0.0 })),
                Value::Num(n) if *n == 0.0 || *n == 1.0 =>
                    Ok(Value::Num(*n)),
                Value::Str(t) => Self::hw_normalize_level(t)
                    .map(Value::Num)
                    .ok_or_else(|| format!(
                        "{label}的电平须为 高/低 或 1/0，实际 {t}")),
                _ => Err(format!("{label}的电平不合法：{}", value.display())),
            },
            'n' => match &value {
                Value::Num(n) if n.is_finite() => Ok(Value::Num(*n)),
                Value::Str(t) => py_number_value(t)
                    .filter(|n| n.is_finite()).map(Value::Num)
                    .ok_or_else(|| format!(
                        "{label}的参数不是数值：{}", value.display())),
                _ => Err(format!(
                    "{label}的参数不是数值：{}", value.display())),
            },
            'i' => int_in(&value, 1.0, 10_000_000.0, "参数"),
            'b' | 'd' => int_in(&value, 0.0, 255.0, "字节"),
            'a' => int_in(&value, 0.0, 127.0, "I2C地址"),
            't' => match &value {
                Value::None => Err(format!("{label}的数据为空值")),
                _ => Ok(Value::Str(value.display())),
            },
            _ => Ok(value),
        }
    }
    /// 记事本里有没有内容（纯空白不算）
    pub(crate) fn has_note(&self) -> bool {
        !self.note.trim().is_empty()
    }
    pub(crate) fn get_path(&self, path: &[u8]) -> Option<&Block> {
        if path.is_empty() { return Some(self); }
        match path[0] {
            0 => self.next.as_ref().and_then(|n| n.get_path(&path[1..])),
            1 => self.body.as_ref().and_then(|b| b.get_path(&path[1..])),
            2 => self.input.as_ref().and_then(|e| e.get_path(&path[1..])),
            3 => self.input2.as_ref().and_then(|e| e.get_path(&path[1..])),
            4 => self.body2.as_ref().and_then(|b| b.get_path(&path[1..])),
            _ => None,
        }
    }
    pub(crate) fn get_mut_path(&mut self, path: &[u8]) -> Option<&mut Block> {
        if path.is_empty() { return Some(self); }
        match path[0] {
            0 => self.next.as_mut().and_then(|n| n.get_mut_path(&path[1..])),
            1 => self.body.as_mut().and_then(|b| b.get_mut_path(&path[1..])),
            2 => self.input.as_mut().and_then(|e| e.get_mut_path(&path[1..])),
            3 => self.input2.as_mut().and_then(|e| e.get_mut_path(&path[1..])),
            4 => self.body2.as_mut().and_then(|b| b.get_mut_path(&path[1..])),
            _ => None,
        }
    }
}

/// LED 色值统一存 #RRGGBB；严格解析（可带 #，3 位展开），
/// 非法返回 None
pub(crate) fn parse_led_color_strict(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    let hex = |s: &str| u8::from_str_radix(s, 16).ok();
    match t.len() {
        6 => Some([hex(&t[0..2])?, hex(&t[2..4])?, hex(&t[4..6])?]),
        3 => {
            let c: Vec<char> = t.chars().collect();
            Some([hex(&format!("{}{}", c[0], c[0]))?,
                  hex(&format!("{}{}", c[1], c[1]))?,
                  hex(&format!("{}{}", c[2], c[2]))?])
        }
        _ => None,
    }
}
/// 旧值/空/非法回退红色，不报错
pub(crate) fn parse_led_color(text: &str) -> [u8; 3] {
    parse_led_color_strict(text).unwrap_or([255, 0, 0])
}
pub(crate) fn format_led_color(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}
pub(crate) fn clamp_led_rgb(r: i32, g: i32, b: i32) -> [u8; 3] {
    [r.clamp(0, 255) as u8, g.clamp(0, 255) as u8,
     b.clamp(0, 255) as u8]
}

impl ExtensionBlock {
    pub(crate) fn stmt(kind: &str, label: &str, code: &str) -> Self {
        Self { kind: kind.into(), label: label.into(), default_value: String::new(),
               has_param: true, expr: false, bool_expr: false,
               code: code.into(), sim: None, param_text: false, extension_id: String::new() }
    }
    pub(crate) fn stmt_text(kind: &str, label: &str, code: &str) -> Self {
        let mut b = Self::stmt(kind, label, code);
        b.param_text = true;
        b
    }
    pub(crate) fn stmt_no_param(kind: &str, label: &str, code: &str) -> Self {
        let mut b = Self::stmt(kind, label, code);
        b.has_param = false;
        b
    }
    pub(crate) fn sensor(kind: &str, label: &str, code: &str, sim: f64) -> Self {
        Self { kind: kind.into(), label: label.into(), default_value: String::new(),
               has_param: false, expr: true, bool_expr: false,
               code: code.into(), sim: Some(sim), param_text: false, extension_id: String::new() }
    }
    pub(crate) fn bool_sensor(kind: &str, label: &str, code: &str, sim: bool) -> Self {
        let mut b = Self::sensor(kind, label, code, if sim { 1.0 } else { 0.0 });
        b.bool_expr = true;
        b
    }
    pub(crate) fn with_default(mut self, value: &str) -> Self {
        self.default_value = value.into();
        self
    }
    pub(crate) fn with_param(mut self) -> Self {
        self.has_param = true;
        self
    }
}

impl Extension {
    pub(crate) fn block_count(&self) -> usize {
        self.sections.iter().map(|s| s.blocks.len()).sum()
    }
    /// 启用后以新分类注入一体化功能列表
    pub(crate) fn to_category(&self) -> Category {
        Category { name: self.name.clone(), colour: self.colour,
            sections: self.sections.iter().map(|sec| Section {
                title: sec.title.clone(),
                blocks: sec.blocks.iter().map(|b| {
                    let mut blk = Block::new(
                        &b.kind, &b.label, self.colour, &b.default_value);
                    // 通用模块第一槽默认值：双槽/摇杆引脚填
                    // 默认引脚，WiFi 名称填示例名，拖出即可用
                    if blk.is_two_slot() || blk.is_unary_expr() {
                        if b.kind == "ext_wifi_connect" {
                            blk.left_text = "MyWiFi".into();
                        } else if b.kind == "ext_display_config" {
                            blk.left_text = "I2C".into();
                        } else if let Some(pin) =
                            ext_default_pin(&b.kind) {
                            blk.left_text = pin.into();
                        }
                        if blk.is_unary_expr() {
                            // 摇杆引脚只存 left_text，value 清空
                            blk.value = String::new();
                        }
                    }
                    blk
                }).collect(),
            }).collect() }
    }
}
