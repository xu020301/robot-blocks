//! 命令行小工具：读积木 JSON 文件，打印生成的 MicroPython 代码。
//! 用法：cargo run -- example.json

use robot_blocks_core::{generate, Block};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "example.json".to_string());
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("读不了文件 {path}: {e}"));
    let blocks: Vec<Block> = serde_json::from_str(&text).expect("JSON 格式不对");
    match generate(&blocks) {
        Ok(code) => print!("{code}"),
        Err(e) => eprintln!("生成失败: {e}"),
    }
}
