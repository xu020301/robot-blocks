//! PlatformIO 下载后端：把积木生成的 Arduino 程序交给
//! PlatformIO Core 编译并上传到开发板。VS Code 的 PlatformIO
//! 插件也是这样调用 pio 命令行的，本软件学它把 pio 当后台
//! 引擎，用户只点一个「下载」按钮，不开独立烧录面板。
//!
//! 已装 PlatformIO（VS Code 插件装的也在 ~/.platformio）直接
//! 共用它的工具链缓存；没装时用官方安装脚本自动装，找不到
//! Python 就真报错说明，不假装在装。工程固定放在
//! ~/.robotblocks/platformio/projects/<板子>/，复用目录保留
//! 编译缓存，第二次下载只编译改动部分。

use crate::*;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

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
    /// 板载 RGB LED（NeoPixel）引脚白名单：只收确认过的
    /// 板子，其余不猜——颜色/彩虹/流水在无板载 RGB 的
    /// 板子上具名报错，不生成假代码
    pub(crate) fn onboard_rgb_led_pin(&self) -> Option<u8> {
        match self.id.as_str() {
            // ESP32-S3-DevKitC-1 板载 RGB LED 在 GPIO48
            "esp32-s3-devkitc-1" => Some(48),
            _ => None,
        }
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
        "https://github.com/pioarduino/platform-espressif32/releases/download/stable/platform-espressif32.zip".to_string()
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

fn home_dir() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
}

/// PlatformIO 相关文件目录（安装脚本/工程），与自动保存、
/// settings 同在 ~/.robotblocks 下
pub(crate) fn platformio_dir() -> PathBuf {
    home_dir().join(".robotblocks").join("platformio")
}

fn pio_project_dir(board: &PioBoardInfo) -> PathBuf {
    platformio_dir().join("projects").join(&board.id)
}

/// 在 PATH 里找可执行文件（Windows 补 .exe/.bat/.cmd 后缀）
fn find_on_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".bat", ".cmd", ""]
    } else { &[""] };
    for dir in std::env::split_paths(&path_var) {
        for ext in exts {
            let cand = dir.join(format!("{name}{ext}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// 找已装的 PlatformIO：先官方安装脚本/VS Code 插件共用的
/// ~/.platformio/penv，再 PATH。找到直接用，工具链缓存与
/// VS Code 共用，不重复下载几百 MB。
pub(crate) fn find_platformio() -> Option<PathBuf> {
    let penv = home_dir().join(".platformio").join("penv");
    for cand in [
        penv.join("Scripts").join("pio.exe"),
        penv.join("Scripts").join("platformio.exe"),
        penv.join("bin").join("pio"),
        penv.join("bin").join("platformio"),
    ] {
        if cand.is_file() {
            return Some(cand);
        }
    }
    find_on_path("pio").or_else(|| find_on_path("platformio"))
}

/// 子进程输出一行解码：已设 PYTHONIOENCODING=utf-8，pio 本身
/// 输出 UTF-8；但 Windows 上编译器/系统工具的报错可能是
/// GBK，UTF-8 解不开时按 GBK 解（与终端命令同一做法），
/// 不把错误信息显示成乱码。
fn decode_process_line(bytes: &[u8]) -> String {
    let bytes = match bytes.last() {
        Some(b'\n') => {
            let b = &bytes[..bytes.len() - 1];
            match b.last() {
                Some(b'\r') => &b[..b.len() - 1],
                _ => b,
            }
        }
        _ => bytes,
    };
    match std::str::from_utf8(bytes) {
        Ok(t) => t.to_string(),
        Err(_) if cfg!(windows) =>
            encoding_rs::GBK.decode(bytes).0.into_owned(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// 阶段百分比粗分：按 pio 输出关键词推进，只增不减。
/// 安装/下载工具链在前段，编译中段，上传后段；状态文字
/// 用输出原行（真实阶段），百分比只是粗略进度。
fn pio_progress_percent(line: &str, current: u8) -> u8 {
    let lower = line.to_lowercase();
    // 真实百分比：pio 下载/上传行带 "30%"，映射到对应阶段区间
    if let Some(pct) = parse_percent_number(&lower) {
        let mapped = if lower.contains("downloading")
            || lower.contains("installing") {
            30 + pct / 5 // 30..50
        } else if lower.contains("writing")
            || lower.contains("uploading")
            || lower.contains("avrdude") {
            90 + pct / 12 // 90..98
        } else {
            current
        };
        return mapped.max(current).min(98);
    }
    let stage = if lower.contains("success") {
        98
    } else if lower.contains("uploading") || lower.contains("writing at")
        || lower.contains("hash of data verified")
        || lower.contains("leaving...") || lower.contains("hard resetting")
        || lower.contains("avrdude") {
        90
    } else if lower.contains("linking") || lower.contains("building .pio")
        || lower.contains("checking size") {
        75
    } else if lower.contains("compiling") || lower.contains("archiving")
        || lower.contains("indexing") {
        55
    } else if lower.contains("downloading") || lower.contains("installing")
        || lower.contains("unpacking") || lower.contains("resolving") {
        35
    } else if lower.contains("processing") || lower.contains("configuring")
        || lower.contains("verifying") {
        30
    } else {
        current
    };
    stage.max(current).min(98)
}

/// 从行里解析最后一个 "N%" 的 N（0-100）
fn parse_percent_number(line: &str) -> Option<u8> {
    let mut result = None;
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'%' && i > 0 {
            let mut j = i;
            while j > 0 && bytes[j - 1].is_ascii_digit() {
                j -= 1;
            }
            if j < i {
                if let Ok(n) = line[j..i].parse::<u32>() {
                    result = Some(n.min(100) as u8);
                }
            }
        }
    }
    result
}

/// 给子进程命令做通用设置：不弹控制台黑窗（Windows GUI
/// 程序的孩子进程默认会闪一个控制台窗口）、Python 输出
/// 固定 UTF-8 防中文路径/报错乱码。
fn prepare_command(cmd: &mut Command) {
    cmd.env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        // 管道下 Python 默认块缓冲，下载进度会攒着不出来
        .env("PYTHONUNBUFFERED", "1")
        // pip 依赖走清华源，海外源装 penv 依赖易失败
        .env("PIP_INDEX_URL",
             "https://pypi.tuna.tsinghua.edu.cn/simple")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW：输出已走管道，不需要控制台窗口
        cmd.creation_flags(0x0800_0000);
    }
}

/// .bat/.cmd 不是可直接 CreateProcess 的程序，须经 cmd /C 转手
fn command_for_program(program: &Path) -> Command {
    let ext = program.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if cfg!(windows) && (ext == "bat" || ext == "cmd") {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C").arg(program);
        cmd
    } else {
        Command::new(program)
    }
}

/// 运行子进程并逐行流式回报：stdout/stderr 各一条读取线程
/// 合并进同一通道（只读一条会让另一条管道写满堵死子进程），
/// 每行发 Progress（百分比按关键词粗分、状态文字为原行），
/// 同时留最后 30 行，失败时进输出区看真实报错。
/// 返回 Ok(全部尾行) / Err(失败说明 + 尾行)。
fn read_until_cr_or_lf(reader: &mut impl std::io::BufRead,
                       buf: &mut Vec<u8>) -> std::io::Result<usize> {
    let mut total = 0;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(total);
        }
        let pos = chunk.iter().position(|&b| b == b'\n' || b == b'\r');
        match pos {
            Some(i) => {
                buf.extend_from_slice(&chunk[..=i]);
                reader.consume(i + 1);
                return Ok(total + i + 1);
            }
            None => {
                let n = chunk.len();
                buf.extend_from_slice(chunk);
                reader.consume(n);
                total += n;
            }
        }
    }
}

fn run_streaming(mut cmd: Command, tx: &Sender<DownloadEvent>,
                 start_percent: u8, max_percent: u8, stage: &str)
    -> Result<Vec<String>, String> {
    prepare_command(&mut cmd);
    let mut child = cmd.spawn()
        .map_err(|e| format!("启动{stage}失败：{e}"))?;
    let (line_tx, line_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let mut readers = Vec::new();
    if let Some(out) = child.stdout.take() {
        let line_tx = line_tx.clone();
        readers.push(std::thread::spawn(move || {
            let mut reader = BufReader::new(out);
            loop {
                let mut buf = Vec::new();
                // pio 下载/上传进度用 \r 刷新不换行，按 \r 也切分
                match read_until_cr_or_lf(&mut reader, &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if line_tx.send(buf).is_err() { break; }
                    }
                }
            }
        }));
    }
    if let Some(err) = child.stderr.take() {
        let line_tx = line_tx.clone();
        readers.push(std::thread::spawn(move || {
            let mut reader = BufReader::new(err);
            loop {
                let mut buf = Vec::new();
                match read_until_cr_or_lf(&mut reader, &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if line_tx.send(buf).is_err() { break; }
                    }
                }
            }
        }));
    }
    drop(line_tx);
    let mut percent = start_percent;
    let mut tail: Vec<String> = Vec::new();
    let mut last_status = String::new();
    let mut last_line_at = std::time::Instant::now();
    loop {
        // 心跳：长时间无输出时状态注释显示等待秒数，
        // 不让界面看着像卡死（装包/解压常静默）
        let bytes = match line_rx.recv_timeout(
            std::time::Duration::from_secs(2)) {
            Ok(bytes) => bytes,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let waited = last_line_at.elapsed().as_secs();
                if waited >= 4 && !last_status.is_empty() {
                    let _ = tx.send(DownloadEvent::Progress(
                        percent,
                        format!("{last_status}（等待 {waited} 秒）")));
                }
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                break;
            }
        };
        last_line_at = std::time::Instant::now();
        let line = decode_process_line(&bytes);
        let line = line.trim_end().to_string();
        if line.trim().is_empty() {
            continue;
        }
        percent = pio_progress_percent(&line, percent)
            .min(max_percent);
        // 分隔线行不占状态注释，保留上一条有意义的状态
        let trimmed = line.trim();
        let is_separator = !trimmed.is_empty()
            && trimmed.chars().all(|c| c == '-' || c == '=');
        if !is_separator {
            last_status = line.chars().take(120).collect();
            let _ = tx.send(DownloadEvent::Progress(
                percent, last_status.clone()));
        }
        tail.push(line);
        if tail.len() > 30 {
            tail.remove(0);
        }
    }
    for reader in readers {
        let _ = reader.join();
    }
    let status = child.wait()
        .map_err(|e| format!("等待{stage}结束失败：{e}"))?;
    if status.success() {
        Ok(tail)
    } else {
        let code = status.code()
            .map(|c| c.to_string()).unwrap_or_else(|| "未知".into());
        let mut msg = format!("{stage}失败（退出码 {code}）");
        if !tail.is_empty() {
            msg += "\n";
            msg += &tail.join("\n");
        }
        Err(msg)
    }
}

/// 找 Python 3.9+：Windows 依次 py -3、python，其它
/// python3、python；逐个跑 --version 校验版本，商店占位
/// 程序/旧版本跳过。返回 (程序, 前置参数)。
fn find_python() -> Option<(PathBuf, Vec<String>)> {
    let candidates: Vec<(PathBuf, Vec<String>)> = if cfg!(windows) {
        vec![
            (PathBuf::from("py"), vec!["-3".into()]),
            (PathBuf::from("python"), vec![]),
        ]
    } else {
        vec![
            (PathBuf::from("python3"), vec![]),
            (PathBuf::from("python"), vec![]),
        ]
    };
    for (program, pre_args) in candidates {
        // PATH 上没有就别 spawn，Windows 商店占位 python
        // 在 PATH 里但跑 --version 会失败，下面版本校验挡掉
        let resolved = if program.components().count() == 1 {
            match find_on_path(&program.to_string_lossy()) {
                Some(p) => p,
                None => continue,
            }
        } else {
            program.clone()
        };
        let mut cmd = command_for_program(&resolved);
        cmd.args(&pre_args).arg("--version");
        prepare_command(&mut cmd);
        let Ok(out) = cmd.output() else { continue };
        if !out.status.success() {
            continue;
        }
        let text = format!("{}{}",
            decode_process_line(&out.stdout),
            decode_process_line(&out.stderr));
        // 输出形如 "Python 3.11.4"
        let version = text.split_whitespace()
            .find(|w| w.chars().next()
                .map(|c| c.is_ascii_digit()).unwrap_or(false));
        if let Some(version) = version {
            let mut parts = version.split('.')
                .filter_map(|p| p.parse::<u32>().ok());
            let major = parts.next().unwrap_or(0);
            let minor = parts.next().unwrap_or(0);
            if major > 3 || (major == 3 && minor >= 9) {
                return Some((resolved, pre_args));
            }
        }
    }
    None
}

/// 官方安装脚本地址（PlatformIO 官方文档的安装命令即从
/// 此处下载 get-platformio.py 再运行）
const GET_PLATFORMIO_URL: &str =
    "https://raw.githubusercontent.com/platformio/platformio-core-installer/master/get-platformio.py";

/// 确保 PlatformIO 可用：已装直接用；没装自动安装（找
/// Python -> 下载官方安装脚本 -> 运行安装，输出流式回报）；
/// 找不到 Python 真报错写清要先装什么。
fn ensure_platformio(tx: &Sender<DownloadEvent>)
    -> Result<PathBuf, String> {
    if let Some(pio) = find_platformio() {
        let _ = tx.send(DownloadEvent::Progress(
            10, "已找到 PlatformIO".into()));
        return Ok(pio);
    }
    let Some((python, pre_args)) = find_python() else {
        return Err(
            "未找到 PlatformIO，也未找到 Python 3.9+，无法自动安装。\
             请先安装 Python 3.9 或更高版本，或在 VS Code 里安装 \
             PlatformIO 插件，再点「下载」".into());
    };
    let dir = platformio_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("创建 PlatformIO 目录失败：{e}"))?;
    let script = dir.join("get-platformio.py");
    let _ = tx.send(DownloadEvent::Progress(
        5, "首次使用，正在下载 PlatformIO 安装脚本".into()));
    let resp = ureq::get(GET_PLATFORMIO_URL)
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(60))
        .call()
        .map_err(|e| format!(
            "下载 PlatformIO 安装脚本失败：{e}。检查网络后重试，\
             或在 VS Code 里安装 PlatformIO 插件"))?;
    let mut text = String::new();
    resp.into_reader().take(2 * 1024 * 1024)
        .read_to_string(&mut text)
        .map_err(|e| format!("读取 PlatformIO 安装脚本失败：{e}"))?;
    if !text.contains("PlatformIO") {
        return Err(
            "下载到的 PlatformIO 安装脚本内容不对，已停止安装。\
             检查网络后重试，或在 VS Code 里安装 PlatformIO 插件"
                .into());
    }
    std::fs::write(&script, &text)
        .map_err(|e| format!("写入 PlatformIO 安装脚本失败：{e}"))?;
    let _ = tx.send(DownloadEvent::Progress(
        8, "正在安装 PlatformIO（首次安装需下载，稍等）".into()));
    let mut cmd = command_for_program(&python);
    cmd.args(&pre_args).arg(&script);
    run_streaming(cmd, tx, 8, 25, "安装 PlatformIO")?;
    find_platformio().ok_or_else(|| {
        "PlatformIO 安装脚本已运行，但仍找不到 pio 程序。\
         请在 VS Code 里安装 PlatformIO 插件后重试".to_string()
    })
}

/// 写工程文件：platformio.ini + src/main.cpp。目录复用，
/// .pio 编译缓存保留，第二次只编译改动部分。
fn write_pio_project(board: &PioBoardInfo, code: &str,
                     lib_deps: &[String])
    -> Result<PathBuf, String> {
    let dir = pio_project_dir(board);
    let src = dir.join("src");
    std::fs::create_dir_all(&src)
        .map_err(|e| format!("创建 PlatformIO 工程目录失败：{e}"))?;
    std::fs::write(dir.join("platformio.ini"), platformio_ini(board, lib_deps))
        .map_err(|e| format!("写入 platformio.ini 失败：{e}"))?;
    std::fs::write(src.join("main.cpp"), code)
        .map_err(|e| format!("写入 main.cpp 失败：{e}"))?;
    Ok(dir)
}

/// PlatformIO 下载全程（后台线程里跑）：确保 pio 可用 ->
/// 写工程 -> pio run -t upload 编译并上传到指定端口。
/// 串口必须已由调用方释放，pio 独占端口烧录。
pub(crate) fn platformio_upload(board: &'static PioBoardInfo,
                                code: &str, lib_deps: &[String],
                                port: &str,
                                tx: &Sender<DownloadEvent>)
    -> Result<String, String> {
    check_arduino_board(board)?;
    let pio = ensure_platformio(tx)?;
    let _ = tx.send(DownloadEvent::Progress(
        26, format!("生成 {} 工程", board.name)));
    let dir = write_pio_project(board, code, lib_deps)?;
    let _ = tx.send(DownloadEvent::Progress(
        28, format!("编译并上传到 {}（{port}）", board.name)));
    let mut cmd = command_for_program(&pio);
    cmd.current_dir(&dir)
        .arg("run").arg("-e").arg(board.env_name())
        .arg("-t").arg("upload")
        .arg("--upload-port").arg(port);
    run_streaming(cmd, tx, 28, 98, "PlatformIO 编译上传")?;
    Ok(format!("程序已下载到 {}（{port}）", board.name))
}
