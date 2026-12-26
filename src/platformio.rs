//! 开发板目录：精选常用板子列表（数据来自 PlatformIO
//! 板子目录），供选择器显示与内核判定。下载只走板端
//! 内核字节码：有内核固件的芯片（ESP32-S3/STM32F103）
//! 正常下载，无内核版型在选择器备注「无内核」、下载
//! 真报错，不再走 PlatformIO 编译上传。

use crate::*;

/// 板子目录一条：精选常用板子（55 块，全部支持 arduino
/// 框架），按 Arduino/ESP32/ESP8266/STM32/Raspberry Pi/
/// 其他家族分类。数据文件 assets/pio-boards.json 从
/// PlatformIO Core 6.2.0 全量列表（2026-12-25
/// `pio boards --json-output`，1685 块）按常用程度精选
/// 过滤，每行一个数组：[id, name, platform, mcu,
/// [frameworks...], vendor, fcpu, ram, rom]。加板子：
/// 从全量列表挑一行加进该文件，并在 pio_board_category
/// 的映射里归类即可，代码不用改下载流程。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PioBoardInfo {
    pub(crate) id: String,         // pio board id（platformio.ini 的 board =）
    pub(crate) name: String,       // 显示名
    pub(crate) platform: String,   // 分类（espressif32/atmelavr/...）
    pub(crate) mcu: String,
    pub(crate) frameworks: Vec<String>,
    pub(crate) vendor: String,
    pub(crate) fcpu: u64,
    pub(crate) ram: u64,
    pub(crate) rom: u64,
    /// 搜索用小写拼接文本（name/id/mcu/vendor/platform/分类），
    /// 解析时一次算好，过滤只做 contains
    pub(crate) search_text: String,
}

impl PioBoardInfo {
    /// 显示名：去掉厂商前缀，列表不再叠芯片/框架后缀
    pub(crate) fn short_name(&self) -> &str {
        let mut n = self.name.as_str();
        for pre in ["Espressif ", "WEMOS ", "Seeed Studio ",
                    "Arduino ", "Adafruit ", "SparkFun ",
                    "DFRobot ", "Heltec "] {
            if let Some(r) = n.strip_prefix(pre) { n = r; break; }
        }
        n
    }
    pub(crate) fn supports_arduino(&self) -> bool {
        self.frameworks.iter().any(|f| f == "arduino")
    }
    /// platformio.ini 的 [env:...] 名：board id 清洗，
    /// 只留字母数字_-，其余换 -（如 STC89C516RD+、t102-v1.1）
    pub(crate) fn env_name(&self) -> String {
        let name: String = self.id.chars()
            .map(|c| if c.is_ascii_alphanumeric()
                || c == '_' || c == '-' { c } else { '-' })
            .collect();
        if name.is_empty() { "board".into() } else { name }
    }
    pub(crate) fn is_esp32(&self) -> bool {
        self.platform == "espressif32"
    }
    /// 有板端内核固件的芯片：ESP32-S3 / STM32F103，
    /// 下载走内核字节码；其余版型无内核，列表备注
    /// 「无内核」、下载真报错。新增内核芯片时改这里，
    /// 列表标注与下载路由同源
    pub(crate) fn has_kernel(&self) -> bool {
        let mcu = self.mcu.to_uppercase();
        mcu == "ESP32S3" || mcu.starts_with("STM32F103")
    }
    /// ATmega328 系列（Uno/Nano 等）：外部中断只有 D2/D3，
    /// 且不支持高电平触发
    pub(crate) fn is_atmega328(&self) -> bool {
        self.mcu.to_uppercase().contains("ATMEGA328")
    }
    /// 下拉输入：AVR/LGT 芯片没有内部下拉，其余平台的
    /// Arduino 核心有 INPUT_PULLDOWN（ESP32 原行为）
    pub(crate) fn supports_pulldown(&self) -> bool {
        !matches!(self.platform.as_str(),
                  "atmelavr" | "atmelmegaavr" | "lgt8f")
    }
    /// PWM 频率设置只有 ESP32 Arduino 核心有
    /// analogWriteFrequency(pin, freq)，其余报错点名
    pub(crate) fn supports_pwm_frequency(&self) -> bool {
        self.is_esp32()
    }
    /// 串口总线是否可用：0 是 Serial；1/2 只在已知有
    /// Serial1/Serial2 的平台生成，其余保守报错点名，
    /// 不生成注定编译不过的代码
    pub(crate) fn serial_bus_ok(&self, bus: i64) -> bool {
        match bus {
            0 => true,
            1 | 2 => matches!(self.platform.as_str(),
                "espressif32" | "ststm32" | "atmelsam" | "teensy"
                | "raspberrypi" | "nordicnrf52" | "renesas-ra"),
            _ => false,
        }
    }
    /// I2C 总线 1（Wire1）只有 ESP32 原行为确认可用，
    /// 其余保守报错点名
    pub(crate) fn wire_bus_ok(&self, bus: i64) -> bool {
        bus == 0 || (bus == 1 && self.is_esp32())
    }
}

/// 内嵌板子目录，OnceLock 只解析一次
const PIO_BOARDS_JSON: &str = include_str!("../assets/pio-boards.json");

type PioBoardRow = (String, String, String, String,
                    Vec<String>, String, u64, u64, u64);

fn parse_pio_boards(json: &str) -> Vec<PioBoardInfo> {
    let rows: Vec<PioBoardRow> =
        serde_json::from_str(json).unwrap_or_default();
    rows.into_iter().map(|(id, name, platform, mcu, frameworks,
                           vendor, fcpu, ram, rom)| {
        let search_text = format!(
            "{name} {id} {mcu} {vendor} {platform} {} {}",
            pio_platform_display_name(&platform),
            pio_board_category(&id)).to_lowercase();
        let mcu_up = mcu.to_uppercase();
        let search_text = format!("{search_text} {}",
            if mcu_up == "ESP32S3"
                || mcu_up.starts_with("STM32F103") {
                "内核 kernel"
            } else { "无内核 no kernel" });
        PioBoardInfo { id, name, platform, mcu, frameworks,
                       vendor, fcpu, ram, rom, search_text }
    }).collect()
}

pub(crate) fn pio_boards() -> &'static [PioBoardInfo] {
    static BOARDS: std::sync::OnceLock<Vec<PioBoardInfo>> =
        std::sync::OnceLock::new();
    BOARDS.get_or_init(|| parse_pio_boards(PIO_BOARDS_JSON))
}

pub(crate) fn pio_board_by_id(id: &str)
    -> Option<&'static PioBoardInfo> {
    pio_boards().iter().find(|b| b.id == id)
}

/// 平台分类显示名：常见平台给可读名，未映射用原名
pub(crate) fn pio_platform_display_name(platform: &str) -> &str {
    match platform {
        "espressif32" => "Espressif 32",
        "espressif8266" => "Espressif 8266",
        "atmelavr" => "Atmel AVR",
        "atmelmegaavr" => "Atmel megaAVR",
        "atmelsam" => "Atmel SAM",
        "ststm32" => "ST STM32",
        "ststm8" => "ST STM8",
        "raspberrypi" => "Raspberry Pi",
        "nordicnrf52" => "Nordic nRF52",
        "nordicnrf51" => "Nordic nRF51",
        "teensy" => "Teensy",
        "timsp430" => "TI MSP430",
        "timsp432" => "TI MSP432",
        "titiva" => "TI Tiva",
        "intel_mcs51" => "Intel MCS-51",
        "intel_arc32" => "Intel ARC32",
        "libretiny" => "LibreTiny",
        "aceinna_imu" => "Aceinna IMU",
        "arduinoq" => "Arduino Q",
        "ardulinux" => "ArduLinux",
        "azadi" => "Azadi",
        "chipsalliance" => "Chips Alliance",
        "epic8" => "EPIC8",
        "freescalekinetis" => "Freescale Kinetis",
        "heltec-cubecell" => "Heltec CubeCell",
        "infineonxmc" => "Infineon XMC",
        "k1921vk" => "K1921VK",
        "kendryte210" => "Kendryte K210",
        "lattice_ice40" => "Lattice iCE40",
        "lgt8f" => "LGT8F",
        "linux_arm" => "Linux ARM",
        "logicrom" => "Logicrom",
        "maxim32" => "Maxim32",
        "microchippic32" => "Microchip PIC32",
        "nuclei" => "Nuclei",
        "nxpimxrt" => "NXP i.MX RT",
        "nxplpc" => "NXP LPC",
        "openhw" => "OpenHW",
        "renesas-ra" => "Renesas RA",
        "riscv_gap" => "RISC-V GAP",
        "shakti" => "Shakti",
        "sifive" => "SiFive",
        "siliconlabsefm32" => "Silicon Labs EFM32",
        other => other,
    }
}

/// 板子家族分类（选择器左侧列表，用户向分类不是
/// PlatformIO 的 platform）：id -> 分类映射，精选表
/// 增删板子时同步这里；映射里没有的归「其他」
pub(crate) fn pio_board_category(id: &str) -> &'static str {
    match id {
        "uno" | "nanoatmega328" | "megaatmega2560" | "leonardo"
        | "micro" | "pro16MHzatmega328" | "pro8MHzatmega328"
        | "nano_every" | "zero" | "nano33ble" | "nano_33_iot"
        | "mkrwifi1010" | "nanorp2040connect"
        | "sparkfun_promicro16" | "digispark-tiny" => "Arduino",
        "esp32dev" | "esp32-s3-devkitc-1" | "esp32-c3-devkitm-1"
        | "esp32-c6-devkitc-1" | "esp32-s2-saola-1"
        | "esp32-h2-devkitm-1" | "lolin32" | "lolin_s3_mini"
        | "lolin_c3_mini" | "lolin_s2_mini"
        | "seeed_xiao_esp32c3" | "seeed_xiao_esp32s3"
        | "seeed_xiao_esp32c6" | "heltec_wifi_lora_32_V3"
        | "heltec_wifi_kit_32_V3" | "m5stack-core-esp32"
        | "m5stack-core2" | "m5stick-c" | "ttgo-t-beam"
        | "dfrobot_beetle_esp32c3" => "ESP32",
        "nodemcuv2" | "d1_mini" | "d1_mini_pro" | "esp12e" =>
            "ESP8266",
        "bluepill_f103c8" | "blackpill_f401cc"
        | "blackpill_f411ce" | "genericSTM32F103C8"
        | "nucleo_f103rb" | "nucleo_f401re" | "nucleo_f446re"
        | "nucleo_g431rb" | "genericSTM32F407VET6" => "STM32",
        "pico" => "Raspberry Pi",
        _ => "其他",
    }
}

/// 家族分类固定顺序（选择器左侧从上到下）
pub(crate) const PIO_BOARD_CATEGORIES: &[&str] = &[
    "Arduino", "ESP32", "ESP8266", "STM32", "Raspberry Pi",
    "其他",
];

/// 一个家族分类（选择器左侧列表一行，带数量）
pub(crate) struct PioBoardCategory {
    pub(crate) name: &'static str,
    pub(crate) count: usize,
}

/// 全部分类（固定顺序），OnceLock 只算一次
pub(crate) fn pio_board_categories()
    -> &'static [PioBoardCategory] {
    static CATEGORIES: std::sync::OnceLock<Vec<PioBoardCategory>> =
        std::sync::OnceLock::new();
    CATEGORIES.get_or_init(|| {
        PIO_BOARD_CATEGORIES.iter().map(|name| PioBoardCategory {
            name,
            count: pio_boards().iter()
                .filter(|b| pio_board_category(&b.id) == *name)
                .count(),
        }).collect()
    })
}

/// 搜索匹配：name/id/mcu/vendor/platform 不分大小写包含，
/// 空搜索全匹配
pub(crate) fn pio_board_matches(board: &PioBoardInfo,
                                query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || board.search_text.contains(&query)
}

/// 按家族分类（None=全部）+ 搜索过滤，返回目录下标；
/// 选择器缓存结果，搜索词/分类不变不重算
pub(crate) fn pio_filter_boards(category: Option<&str>,
                                query: &str) -> Vec<usize> {
    pio_boards().iter().enumerate()
        .filter(|(_, b)| category
            .map(|c| pio_board_category(&b.id) == c)
            .unwrap_or(true))
        .filter(|(_, b)| pio_board_matches(b, query))
        .map(|(i, _)| i)
        .collect()
}

/// 下载前校验：积木生成的是 Arduino 程序，板子不支持
/// arduino 框架时真报错点名，不启动编译装样子
pub(crate) fn check_arduino_board(board: &PioBoardInfo)
    -> Result<(), String> {
    if board.supports_arduino() {
        Ok(())
    } else {
        Err(format!(
            "{}（{}）不支持 Arduino 框架（支持：{}），不能下载；请换一块支持 Arduino 的开发板",
            board.name, board.id,
            if board.frameworks.is_empty() {
                "无".to_string()
            } else { board.frameworks.join(", ") }))
    }
}

/// 生成的 platformio.ini：platform/board 取自板子目录，
/// framework 固定 arduino（下载前已校验支持），
/// monitor_speed 与串口监视默认波特率一致
pub(crate) fn platformio_ini(board: &PioBoardInfo,
                              lib_deps: &[String]) -> String {
    // espressif32 钉 6.5.0（Arduino core 2.0.x）：最新版
    // 工具链包约 900MB 且镜像下载反复中断，旧版包小很多；
    // 生成代码用版本宏兼容 core 2.x/3.x。C6/H2 等新芯片
    // 需要 Arduino core 3.x（IDF 5.x），官方 espressif32
    // 全系列停在 core 2.0.x（6.9.0 也是 2.0.17），钉任何
    // 官方版本都报 doesn't support arduino；改走社区
    // pioarduino 平台（core 3.x，支持 C6/H2/P4）
    let mcu = board.mcu.to_uppercase();
    let new_chip = mcu.contains("ESP32C6") || mcu.contains("ESP32H2")
        || mcu.contains("ESP32C61") || mcu.contains("ESP32P4");
    let platform = if board.platform == "espressif32" && new_chip {
        "https://github.com/pioarduino/platform-espressif32/releases/download/61.04.00/platform-espressif32.zip".to_string()
    } else if board.platform == "espressif32" {
        "espressif32@6.5.0".to_string()
    } else {
        board.platform.clone()
    };
    let mut ini = format!(
        "[env:{}]\nplatform = {}\nboard = {}\nframework = arduino\nmonitor_speed = 115200\n",
        board.env_name(), platform, board.id);
    // ESP32 框架包走乐鑫官方国内镜像 dl.espressif.cn，
    // 避免 PlatformIO registry 海外下载反复中断
    if board.platform == "espressif32" && !new_chip {
        ini += "platform_packages =\n    framework-arduinoespressif32@https://dl.espressif.cn/github_assets/espressif/arduino-esp32/releases/download/2.0.14/esp32-2.0.14.zip\n";
    }
    if board.platform == "espressif32" && new_chip {
        // pioarduino 的框架包默认走 GitHub，换乐鑫国内镜像
        ini += "platform_packages =\n    framework-arduinoespressif32@https://dl.espressif.cn/github_assets/espressif/arduino-esp32/releases/download/4.0.0/esp32-core-4.0.0.tar.xz\n    framework-arduinoespressif32-libs@https://dl.espressif.cn/github_assets/espressif/arduino-esp32/releases/download/4.0.0/esp32-core-4.0.0-libs.tar.xz\n";
    }
    // lib_deps 只在真用到库时加（如 LED 颜色的 NeoPixel），
    // 普通下载不拉无关依赖
    if !lib_deps.is_empty() {
        ini += "lib_deps =\n";
        for dep in lib_deps {
            ini += &format!("    {dep}\n");
        }
    }
    ini
}

