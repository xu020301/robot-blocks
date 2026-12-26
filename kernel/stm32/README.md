# RobotBlocks STM32 内核（Rust）

STM32F103（Nano 常见）固件，USART1 PA9/PA10 115200 收 RBK1 字节码。
引脚编码：端口*16+脚号（PA0=0，PC13=45）。PWM 仅 PA0-PA3。

构建：`cargo build --release`（thumbv7m-none-eabi），probe-rs 烧录。
