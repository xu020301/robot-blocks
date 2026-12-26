# RobotBlocks

开源图形化机器人编程软件，全 Rust 原生实现，当前版本 v1.27。

RobotBlocks 面向机器人教育与创客场景：不用先学代码语法，拖拽积木拼出程序，
预览生成的代码，一键下载到开发板运行。它放弃 Scratch 的舞台动画，
专注软硬件结合——积木编辑 → 代码预览 → 下载到硬件 → 串口监视。

界面用 egui（纯 Rust GUI）绘制，积木编辑器、代码生成、试运行、串口与
下载后端全部为 Rust 实现，编译为单个可执行文件，无需安装运行时。

## 功能

- **积木编辑**：语句/C 型嵌套/表达式/布尔/帽子入口等积木，吸附拼接
  （停留强度+滞回）、参数内联编辑与右键属性框、撤销重做、搜索、
  项目保存/打开与自动恢复
- **完整编程语法**：条件、循环、变量、自定义模块（函数）、列表/字典、
  文本、数学、数据处理，积木标签用学生易懂的说法（如「如果那么/否则」）
- **硬件积木**：29 个通用跨板积木——引脚模式、数字/模拟读写、PWM、
  串口、I2C、SPI、延时、定时器、中断，句式排版、默认值填好，
  引脚下拉选择并支持自定义引脚名
- **功能模块**：舵机、LED 灯（调色板选色）、蜂鸣器、电机、
  显示屏（SSD1306，I2C/SPI、分辨率宽高可自填、地址/引脚可设）、摇杆、WiFi 七个通用模块，积木自带
  引脚参数、无板型指向；MicroPython 下载注入板端驱动、
  Arduino 下载生成对应库代码（Servo/NeoPixel/SSD1306 等，
  WiFi 仅 ESP32 板，其它板报错点名）。模块面板可从 GitHub
  链接或本地 JSON 导入第三方模块（数据导入，不执行仓库
  代码；自定义模块无真机驱动，下载时报错点名）
- **代码预览与反向生成**：积木实时生成 Python/MicroPython 代码；
  粘贴 Python 代码可反向解析生成积木
- **试运行**：在电脑上真执行程序逻辑，输出关键值与真实报错
  （含行号），不用接板子也能验证算法
- **一键下载**：试运行旁一个「下载」按键，按所选目标分发（见下）
- **串口监视**：端口/波特率选择、插拔自动检测、连接/断开，
  与下载共用同一条连接，下载后继续看板端输出
- **终端与输出**：内置终端、输出面板（长输出虚拟滚动、自适应换行）
- **自动更新**：检测新版本并下载替换，更新后清理缓存
- **AI 助手**（可选，默认关闭）：在模块面板配置服务商/模型后启用，
  可对话答疑、按描述生成代码并转成积木

## 支持的开发板

开发板选择器内置 56 块常用板，按 Arduino / ESP32 / ESP8266 / STM32 /
Raspberry Pi / 其他 6 个分类，带搜索，显示官方型号名与 Flash 参数。
包括 Arduino Uno/Nano/Mega/Leonardo、ESP32/ESP32-S3/ESP32-C3/
ESP32-C6/ESP32-H2 系列开发板、NodeMCU/D1 mini、STM32 Blue Pill/
Black Pill/Nucleo、Raspberry Pi Pico、Teensy、micro:bit 等。

## 下载方式

在串口菜单点当前板子名打开开发板选择器，选好目标后点「下载」：

- **ESP32 / STM32 开发板（内核后端）**：积木编译成几 KB
  字节码经串口发给板端 Rust 内核执行，电脑端零工具链。
  板子没烧内核时点「下载」自动用软件内置固件烧录
  （ESP32 ROM 协议 / STM32 串口 bootloader），烧完再下
  程序，用户不用装任何烧录软件。STM32 首次烧录需 BOOT0
  接高电平按 RST 进串口 bootloader（DTR/RTS 接了
  BOOT0/NRST 的板子自动进）。固件由 GitHub Actions
  「Kernel」工作流云端编译并嵌进 exe。
- **其他开发板（PlatformIO 后端）**：积木生成 Arduino C++ 代码，
  由 PlatformIO 编译并上传。已装 PlatformIO（含 VS Code 插件的
  `~/.platformio`）直接共用工具链缓存；未装时自动安装
  （需要 Python 3.9+）。ESP32 框架走乐鑫国内源、pip 走清华源，
  减少下载失败。板子不支持的能力与不支持的积木会在下载前
  一次性报错点名，不生成假代码。
- **MicroPython**：积木生成 MicroPython 代码，经 raw REPL 写入
  开发板 `main.py` 并重启运行（板子需已烧录 MicroPython 固件）。

## 构建与运行

需要 Rust 工具链（stable）。

开发调试：

```
cargo run
```

打包发布版（单个可执行文件）：

```
cargo build --release
```

产物在 `target/release/robot-blocks`（Windows 为
`target/release/robot-blocks.exe`），拷到任意电脑双击即可运行。
首次构建需联网下载依赖，之后增量构建会快很多。

运行测试：

```
cargo test
```

## 代码结构

```
src/
  main.rs       入口与模块声明
  app.rs        界面与应用状态
  blocks.rs     积木模型、分类/模块、吸附与绘制
  codegen.rs    积木生成 Python/MicroPython 代码
  arduino.rs    积木生成 Arduino C++ 代码
  platformio.rs 开发板目录、PlatformIO 检测/安装、编译上传
  runtime.rs    试运行执行
  parser.rs     Python 代码反向生成积木
  serial.rs     串口连接/监视
  download.rs   下载分发（MicroPython / PlatformIO）
  update.rs     自动更新
  ai.rs         AI 助手
assets/
  pio-boards.json  开发板目录
docs/
  robotblocks-extension.example.json  第三方模块导入示例
```

## 许可证

Apache-2.0，见 [LICENSE](LICENSE)。
