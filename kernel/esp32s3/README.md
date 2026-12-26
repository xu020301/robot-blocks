# RobotBlocks ESP32 内核（Rust）

板端内核固件，esp-hal no_std 裸机实现（不用 esp-idf），全 Rust，无 C 文件。
第一次烧进板子后，RobotBlocks 里选「ESP32 内核」下载，
积木编译成几 KB 字节码经串口发送执行，电脑端零工具链。

## 编译烧录（云端编译 + 软件内置烧录）

正常使用不用手动烧：GitHub Actions「Kernel」工作流
云端编译合并镜像 kernel-esp32s3.bin 并嵌进 exe，
RobotBlocks 点「下载」无内核响应时自动烧录。
本地手动编译需要 espup 工具链和 espflash：

```sh
cargo install espup espflash
espup install
cd kernel/esp32s3
cargo run --release   # 编译 + 烧录 + 串口监视
```

默认目标 ESP32-S3（`.cargo/config.toml`），换芯片改
target 与 MCU。串口监视看到 `RBK READY` 即就绪。

## 协议

帧：`RBK1` + u32 小端 payload 长度 + payload +
u16 CRC16-CCITT。payload = u16 变量槽数 + 字节码。
回行：`RBK READY / RBK OK / RBK OUT <输出> /
RBK ERR <错误> / RBK DONE`，115200。双串口：
UART0（GPIO43/44，板载 USB 转串口的 COM 口）与
USB Serial/JTAG（GPIO19/20，原生 USB 口）任一口
发帧都行，回行只回发帧的口，READY 两口都发。

支持：变量/运算/比较/逻辑/如果/循环/延时/输出/
GPIO 模式读写/模拟读/PWM/WS2812 LED 颜色亮度开关/
毫秒/随机。不支持的积木在软件端下载前点名报错。
