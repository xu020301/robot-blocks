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

/// PlatformIO 支持的开发板（先 ESP32-S3 与 Arduino Uno 两块，
/// 以后加板子只加配置，下载流程不变）
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PioBoard {
    Esp32S3,
    ArduinoUno,
}

pub(crate) struct PioBoardConfig {
    pub(crate) id: &'static str,       // 工程目录名 / settings 标识
    pub(crate) env_name: &'static str, // platformio.ini 的 [env:...]
    pub(crate) display_name: &'static str,
    pub(crate) platform: &'static str,
    pub(crate) board: &'static str,
    pub(crate) framework: &'static str,
}

impl PioBoard {
    pub(crate) fn config(&self) -> PioBoardConfig {
        match self {
            PioBoard::Esp32S3 => PioBoardConfig {
                id: "esp32-s3",
                env_name: "esp32-s3",
                display_name: "ESP32-S3",
                platform: "espressif32",
                board: "esp32-s3-devkitc-1",
                framework: "arduino",
            },
            PioBoard::ArduinoUno => PioBoardConfig {
                id: "arduino-uno",
                env_name: "arduino-uno",
                display_name: "Arduino Uno",
                platform: "atmelavr",
                board: "uno",
                framework: "arduino",
            },
        }
    }
    /// Arduino 代码生成要区分的板级能力（下拉输入/PWM 频率/
    /// 多串口等 Uno 没有、ESP32-S3 有，生成前真报错点名）
    pub(crate) fn is_esp32(&self) -> bool {
        matches!(self, PioBoard::Esp32S3)
    }
}

/// 生成的 platformio.ini：板卡/框架写死在配置里，用户不用
/// 自己建工程；monitor_speed 与串口监视默认波特率一致
pub(crate) fn platformio_ini(board: PioBoard) -> String {
    let c = board.config();
    format!(
        "[env:{}]\nplatform = {}\nboard = {}\nframework = {}\nmonitor_speed = 115200\n",
        c.env_name, c.platform, c.board, c.framework)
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

fn pio_project_dir(board: PioBoard) -> PathBuf {
    platformio_dir().join("projects").join(board.config().id)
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

/// 给子进程命令做通用设置：不弹控制台黑窗（Windows GUI
/// 程序的孩子进程默认会闪一个控制台窗口）、Python 输出
/// 固定 UTF-8 防中文路径/报错乱码。
fn prepare_command(cmd: &mut Command) {
    cmd.env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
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
                match reader.read_until(b'\n', &mut buf) {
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
                match reader.read_until(b'\n', &mut buf) {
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
    for bytes in line_rx {
        let line = decode_process_line(&bytes);
        let line = line.trim_end().to_string();
        if line.trim().is_empty() {
            continue;
        }
        percent = pio_progress_percent(&line, percent)
            .min(max_percent);
        let status: String = line.chars().take(120).collect();
        let _ = tx.send(DownloadEvent::Progress(percent, status));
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
fn write_pio_project(board: PioBoard, code: &str)
    -> Result<PathBuf, String> {
    let dir = pio_project_dir(board);
    let src = dir.join("src");
    std::fs::create_dir_all(&src)
        .map_err(|e| format!("创建 PlatformIO 工程目录失败：{e}"))?;
    std::fs::write(dir.join("platformio.ini"), platformio_ini(board))
        .map_err(|e| format!("写入 platformio.ini 失败：{e}"))?;
    std::fs::write(src.join("main.cpp"), code)
        .map_err(|e| format!("写入 main.cpp 失败：{e}"))?;
    Ok(dir)
}

/// PlatformIO 下载全程（后台线程里跑）：确保 pio 可用 ->
/// 写工程 -> pio run -t upload 编译并上传到指定端口。
/// 串口必须已由调用方释放，pio 独占端口烧录。
pub(crate) fn platformio_upload(board: PioBoard, code: &str,
                                port: &str,
                                tx: &Sender<DownloadEvent>)
    -> Result<String, String> {
    let config = board.config();
    let pio = ensure_platformio(tx)?;
    let _ = tx.send(DownloadEvent::Progress(
        26, format!("生成 {} 工程", config.display_name)));
    let dir = write_pio_project(board, code)?;
    let _ = tx.send(DownloadEvent::Progress(
        28, format!("编译并上传到 {}（{port}）", config.display_name)));
    let mut cmd = command_for_program(&pio);
    cmd.current_dir(&dir)
        .args(["run", "-e", config.env_name, "-t", "upload",
               "--upload-port", port]);
    run_streaming(cmd, tx, 28, 98, "PlatformIO 编译上传")?;
    Ok(format!("程序已下载到 {}（{port}）", config.display_name))
}
