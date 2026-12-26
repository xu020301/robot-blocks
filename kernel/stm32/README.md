# RobotBlocks STM32 内核（Rust）

STM32F103（Nano 常见）固件，USART1 PA9/PA10 115200 收 RBK1 字节码。
引脚编码：端口*16+脚号（PA0=0，PC13=45）。PWM 仅 PA0-PA3。

正常使用不用手动烧：GitHub Actions「Kernel」工作流云端编译
kernel-stm32.bin 并嵌进 exe，RobotBlocks 点「下载」无内核
响应时经 AN3155 串口 bootloader 自动烧录（首次需 BOOT0
接高电平按 RST，USART1 PA9/PA10）。
本地构建：`cargo build --release`（thumbv7m-none-eabi）。
