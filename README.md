# RobotBlocks（暂定名）

开源图形化机器人编程软件。放弃 Scratch 的舞台动画，专注软硬件结合：
积木编辑 → 代码预览 → 一键下载到机器人硬件 → 串口监视。

- 积木编辑器：Blockly（Apache-2.0）
- 核心：Rust（代码生成 / 串口 / 下载 / 模块系统）
- 桌面打包：Tauri（后续）
- 许可证：Apache-2.0

## 现在能跑的（v0.1 原型）

### 1. 网页原型（立刻能玩）
双击 `frontend/index.html`，拖积木，右边实时预览生成的 MicroPython 代码。
需要联网加载 Blockly 库。

### 2. Rust 代码生成器（核心第一块）
```
cd core
cargo run -- example.json
cargo test
```
读积木 JSON，输出 MicroPython 程序。注释写满了，配合 Rust 学习清单读。

## 路线
- [x] 积木编辑 + 代码预览原型
- [x] Rust 代码生成器骨架
- [ ] 前端积木数据传给 Rust 核心（Tauri 桥接）
- [ ] 串口连接硬件，一键下载运行
- [ ] 串口监视器
- [ ] 模块扩展机制（老师自定义传感器积木）
- [ ] Tauri 打包 Windows/macOS/Linux，GitHub 开源发布
