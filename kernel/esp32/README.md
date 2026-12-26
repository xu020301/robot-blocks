# RobotBlocks ESP32 板端内核（最小版）

板端固件：串口接收字节码并解释执行。电脑端零工具链，
内核第一次烧进板子后，下载程序只是传几 KB 字节码，
完全离线，软件保持几兆。

## 构建烧录（当前手动，CI 打包后内置）

需要 ESP-IDF v5.x：

```
idf.py set-target esp32s3   # 或 esp32 / esp32c3 / esp32c6
idf.py build
idf.py -p COMx flash
```

固件烧录入口在软件端预留（`kernel_flash_firmware`），
尚未实现：计划 CI 编译本工程打包进软件，烧录走
espflash 串口协议。在此之前手动烧一次即可。

## 协议

帧：magic `RBK1` + u32 小端 payload 长度 + payload +
u16 CRC16-CCITT(payload)。payload = u16 变量槽数 +
字节码。波特率 115200。

板端回行：`RBK READY`（启动）、`RBK OK`（已接收）、
`RBK OUT <输出>`、`RBK ERR <错误>`、`RBK DONE`（执行完）。

## 指令集

与软件端 `src/kernel.rs` 的 `op` 模块一一对应：
变量读写、算术/比较/逻辑、跳转（如果/循环）、
输出、延时、GPIO 模式/读写、PWM、LED 颜色/亮度/
开关、运行时间、随机数。改一处必须同步另一处。

## 已知限制（最小版）

- WS2812 位敲时序为近似值，真机待校准；LED 状态只记
  最近一个引脚。
- PWM 通道按 pin % 8 映射，多引脚可能撞通道。
- 程序执行期间不能中断（无停止指令）。
