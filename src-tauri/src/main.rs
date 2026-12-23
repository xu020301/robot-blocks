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

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![generate_code])
        .run(tauri::generate_context!())
        .expect("RobotBlocks 启动失败");
}
