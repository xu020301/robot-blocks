/* RobotBlocks ESP32 内核：串口收字节码帧并执行。
   帧：magic "RBK1" + u32 小端长度 + payload +
   u16 CRC16-CCITT。回行：RBK READY / RBK OK /
   RBK OUT ... / RBK ERR ... / RBK DONE。 */
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include "driver/uart.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "vm.h"

#define UART_NUM UART_NUM_0
#define MAX_PAYLOAD (64 * 1024)

static uint16_t crc16(const uint8_t *data, size_t len)
{
    uint16_t crc = 0xFFFF;
    for (size_t i = 0; i < len; i++) {
        crc ^= (uint16_t)data[i] << 8;
        for (int bit = 0; bit < 8; bit++) {
            crc = (crc & 0x8000) ? (crc << 1) ^ 0x1021
                                 : crc << 1;
        }
    }
    return crc;
}

static int read_exact(uint8_t *buf, size_t len)
{
    size_t got = 0;
    while (got < len) {
        int n = uart_read_bytes(UART_NUM, buf + got,
                                len - got, portMAX_DELAY);
        if (n <= 0) return -1;
        got += n;
    }
    return 0;
}

void app_main(void)
{
    uart_config_t cfg = {
        .baud_rate = 115200,
        .data_bits = UART_DATA_8_BITS,
        .parity = UART_PARITY_DISABLE,
        .stop_bits = UART_STOP_BITS_1,
        .flow_ctrl = UART_HW_FLOWCTRL_DISABLE,
        .source_clk = UART_SCLK_DEFAULT,
    };
    uart_param_config(UART_NUM, &cfg);
    uart_driver_install(UART_NUM, 4096, 0, 0, NULL, 0);
    printf("RBK READY\n");
    fflush(stdout);

    for (;;) {
        /* 同步找 magic，跳过启动日志等杂字节 */
        uint8_t magic[4];
        int matched = 0;
        while (matched < 4) {
            uint8_t ch;
            if (read_exact(&ch, 1) != 0) continue;
            magic[matched] = ch;
            if (memcmp(magic, "RBK1", matched + 1) == 0) {
                matched++;
            } else {
                matched = (ch == 'R') ? 1 : 0;
                magic[0] = 'R';
            }
        }
        uint8_t len_buf[4];
        if (read_exact(len_buf, 4) != 0) continue;
        uint32_t len = len_buf[0] | (len_buf[1] << 8) |
                       (len_buf[2] << 16) |
                       ((uint32_t)len_buf[3] << 24);
        if (len == 0 || len > MAX_PAYLOAD) {
            printf("RBK ERR 字节码长度不合法\n");
            fflush(stdout);
            continue;
        }
        uint8_t *payload = malloc(len);
        uint8_t crc_buf[2];
        if (!payload || read_exact(payload, len) != 0 ||
            read_exact(crc_buf, 2) != 0) {
            free(payload);
            printf("RBK ERR 接收失败\n");
            fflush(stdout);
            continue;
        }
        uint16_t want = crc_buf[0] | (crc_buf[1] << 8);
        if (crc16(payload, len) != want) {
            free(payload);
            printf("RBK ERR CRC 校验失败\n");
            fflush(stdout);
            continue;
        }
        printf("RBK OK\n");
        fflush(stdout);
        char err[128] = {0};
        if (rb_vm_run(payload, len, err, sizeof(err)) != 0) {
            printf("RBK ERR %s\n", err);
        } else {
            printf("RBK DONE\n");
        }
        fflush(stdout);
        free(payload);
    }
}
