// Windows 下隐藏附带的命令框窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! RobotBlocks 桌面版入口（Tauri）。
//! 界面是 frontend/ 里的 Blockly 编辑器，窗口由 Rust 打开；
//! 积木数据通过 generate_code 命令传给 Rust 核心生成 MicroPython 代码。

use robot_blocks_core::{generate, Block};

/// 前端调用：传入积木 JSON 字符串，返回生成的 MicroPython 代码。
#[tauri::command]
fn generate_code(blocks_json: String) -> Result<String, String> {
    let blocks: Vec<Block> =
        serde_json::from_str(&blocks_json).map_err(|e| format!("积木数据格式不对: {e}"))?;
    generate(&blocks).map_err(|e| e.to_string())
}

/// 终端面板：执行一条系统命令并返回输出（stdout+stderr）。
/// Windows 用 cmd /C，其他系统用 sh -c。
#[tauri::command]
fn run_shell(cmd: String) -> Result<String, String> {
    let output = if cfg!(target_os = "windows") {
        std::process::Command::new("cmd").args(["/C", &cmd]).output()
    } else {
        std::process::Command::new("sh").args(["-c", &cmd]).output()
    }
    .map_err(|e| format!("命令执行失败: {e}"))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(text.trim_end().to_string())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .invoke_handler(tauri::generate_handler![generate_code, run_shell])
        .run(tauri::generate_context!())
        .expect("RobotBlocks 启动失败");
}
