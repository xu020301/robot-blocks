#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! RobotBlocks 全 Rust 原生版 v1.11
//! 积木三种形态：语句块（上下拼接）、C形块（内部嵌套）、表达式块（嵌入参数槽）。
//! egui 自研绘制，无网页、无 Blockly。
//!
//! 模块划分：app 界面 / blocks 积木模型与绘制 / codegen 代码生成 /
//! arduino Arduino 代码生成 / platformio PlatformIO 下载后端 /
//! runtime 试运行 / parser 代码反向生成 / serial 串口 / download 通用下载 /
//! update 自动更新 / ai AI 助手。各模块条目 pub(crate) 并在根部
//! 重导出，模块间以 `use crate::*;` 互通（原单文件拆分，功能不变）。

mod ai;
mod app;
mod arduino;
mod blocks;
mod codegen;
mod download;
mod kernel;
mod parser;
mod platformio;
mod runtime;
mod serial;
mod update;
#[cfg(test)]
mod tests;

pub(crate) use ai::*;
pub(crate) use app::*;
pub(crate) use arduino::*;
pub(crate) use blocks::*;
pub(crate) use codegen::*;
pub(crate) use download::*;
pub(crate) use kernel::*;
pub(crate) use parser::*;
pub(crate) use platformio::*;
pub(crate) use runtime::*;
pub(crate) use serial::*;
pub(crate) use update::*;

pub(crate) use eframe::egui;
pub(crate) use serde::{Deserialize, Serialize};
pub(crate) use std::collections::HashMap;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1320.0, 820.0])
            .with_icon(std::sync::Arc::new(egui::IconData {
                rgba: include_bytes!("../assets/icon-64.rgba").to_vec(),
                width: 64,
                height: 64,
            }))
            .with_title("RobotBlocks - 图形化机器人编程"),
        ..Default::default()
    };
    eframe::run_native("RobotBlocks", options, Box::new(|cc| {
        // 加载系统中文字体（egui 默认字体不含中文）
        let mut fonts = egui::FontDefinitions::default();
        for path in [
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\simhei.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
            "/System/Library/Fonts/PingFang.ttc",
        ] {
            if let Ok(data) = std::fs::read(path) {
                fonts.font_data.insert("cjk".into(),
                    egui::FontData::from_owned(data).into());
                fonts.families.entry(egui::FontFamily::Proportional)
                    .or_default().insert(0, "cjk".into());
                fonts.families.entry(egui::FontFamily::Monospace)
                    .or_default().insert(0, "cjk".into());
                break;
            }
        }
        cc.egui_ctx.set_fonts(fonts);
        Ok(Box::new(App::default()))
    }))
}
