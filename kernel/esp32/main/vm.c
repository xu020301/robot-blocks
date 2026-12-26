/* RobotBlocks ESP32 内核字节码解释器（最小版）。
   栈式 VM：值是数字（double）或字符串（指向字节码内
   的只读文本）。硬件：GPIO 读写、LEDC PWM、WS2812
   LED（GPIO 位敲时序，最小实现）。 */
#include "vm.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include "driver/gpio.h"
#include "driver/ledc.h"
#include "esp_timer.h"
#include "esp_rom_sys.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

enum {
    OP_HALT = 0x00, OP_PUSH_NUM = 0x01, OP_PUSH_STR = 0x02,
    OP_LOAD_VAR = 0x03, OP_STORE_VAR = 0x04,
    OP_ADD = 0x05, OP_SUB = 0x06, OP_MUL = 0x07,
    OP_DIV = 0x08, OP_MOD = 0x09, OP_EQ = 0x0A,
    OP_NE = 0x0B, OP_LT = 0x0C, OP_LE = 0x0D,
    OP_GT = 0x0E, OP_GE = 0x0F, OP_AND = 0x10,
    OP_OR = 0x11, OP_NOT = 0x12, OP_NEG = 0x13,
    OP_JMP = 0x14, OP_JMP_IF_FALSE = 0x15, OP_PRINT = 0x16,
    OP_DELAY_MS = 0x17, OP_GPIO_MODE = 0x18,
    OP_GPIO_WRITE = 0x19, OP_GPIO_READ = 0x1A,
    OP_PWM_WRITE = 0x1B, OP_LED_COLOR = 0x1C,
    OP_LED_BRIGHTNESS = 0x1D, OP_LED_OFF = 0x1E,
    OP_LED_ON = 0x1F, OP_MILLIS = 0x20, OP_POP = 0x21,
    OP_RANDOM = 0x22,
};

typedef struct {
    int is_str;
    double num;
    const char *str;
    uint16_t str_len;
} value_t;

#define STACK_MAX 256
#define STEP_BUDGET 100000000L

/* LED 状态按引脚记一份（最小版只记最近一个引脚） */
static int led_pin = -1;
static uint8_t led_r = 255, led_g = 255, led_b = 255;
static uint8_t led_bright = 255;

static void ws2812_send(int pin, uint8_t r, uint8_t g, uint8_t b)
{
    /* GRB 顺序，800kHz 位敲：1 码高 0.8us 低 0.45us，
       0 码高 0.4us 低 0.85us（近似值，真机待校准） */
    uint8_t bytes[3] = { g, r, b };
    gpio_set_direction(pin, GPIO_MODE_OUTPUT);
    for (int i = 0; i < 3; i++) {
        for (int bit = 7; bit >= 0; bit--) {
            if (bytes[i] & (1 << bit)) {
                gpio_set_level(pin, 1);
                esp_rom_delay_us(1);
                gpio_set_level(pin, 0);
            } else {
                gpio_set_level(pin, 1);
                gpio_set_level(pin, 0);
                esp_rom_delay_us(1);
            }
        }
    }
    gpio_set_level(pin, 0);
    esp_rom_delay_us(60);
}

static void led_show(void)
{
    if (led_pin < 0) return;
    ws2812_send(led_pin,
        (uint8_t)(led_r * led_bright / 255),
        (uint8_t)(led_g * led_bright / 255),
        (uint8_t)(led_b * led_bright / 255));
}

static int pwm_channel(int pin)
{
    /* 引脚映射到 LEDC 通道：最小版按 pin % 8，
       多引脚 PWM 可能撞通道，后续做分配表 */
    static int inited = 0;
    if (!inited) {
        ledc_timer_config_t timer = {
            .speed_mode = LEDC_LOW_SPEED_MODE,
            .duty_resolution = LEDC_TIMER_8_BIT,
            .timer_num = LEDC_TIMER_0,
            .freq_hz = 5000,
            .clk_cfg = LEDC_AUTO_CLK,
        };
        ledc_timer_config(&timer);
        inited = 1;
    }
    int ch = pin % 8;
    ledc_channel_config_t cfg = {
        .gpio_num = pin,
        .speed_mode = LEDC_LOW_SPEED_MODE,
        .channel = ch,
        .intr_type = LEDC_INTR_DISABLE,
        .timer_sel = LEDC_TIMER_0,
        .duty = 0,
        .hpoint = 0,
    };
    ledc_channel_config(&cfg);
    return ch;
}

int rb_vm_run(const uint8_t *payload, size_t len,
              char *err, size_t err_len)
{
    if (len < 2) {
        snprintf(err, err_len, "字节码太短");
        return -1;
    }
    uint16_t var_count = payload[0] | (payload[1] << 8);
    const uint8_t *code = payload + 2;
    size_t code_len = len - 2;
    value_t *vars = calloc(var_count ? var_count : 1,
                           sizeof(value_t));
    value_t stack[STACK_MAX];
    int sp = 0;
    size_t pc = 0;
    long steps = 0;
    int rc = 0;

#define FAIL(msg) do { snprintf(err, err_len, "%s", msg); \
                       rc = -1; goto done; } while (0)
#define PUSH(v) do { if (sp >= STACK_MAX) FAIL("栈溢出"); \
                     stack[sp++] = (v); } while (0)
#define POP() (sp > 0 ? stack[--sp] : (value_t){0})
#define NEED(n) do { if (pc + (n) > code_len) \
                         FAIL("字节码截断"); } while (0)

    while (pc < code_len) {
        if (++steps > STEP_BUDGET) FAIL("执行步数超限");
        uint8_t opcode = code[pc++];
        switch (opcode) {
        case OP_HALT: goto done;
        case OP_PUSH_NUM: {
            NEED(8);
            double v;
            memcpy(&v, code + pc, 8);
            pc += 8;
            PUSH(((value_t){ .num = v }));
            break;
        }
        case OP_PUSH_STR: {
            NEED(2);
            uint16_t n = code[pc] | (code[pc + 1] << 8);
            pc += 2;
            NEED(n);
            PUSH(((value_t){ .is_str = 1,
                             .str = (const char *)(code + pc),
                             .str_len = n }));
            pc += n;
            break;
        }
        case OP_LOAD_VAR: {
            NEED(2);
            uint16_t slot = code[pc] | (code[pc + 1] << 8);
            pc += 2;
            if (slot >= var_count) FAIL("变量槽越界");
            PUSH(vars[slot]);
            break;
        }
        case OP_STORE_VAR: {
            NEED(2);
            uint16_t slot = code[pc] | (code[pc + 1] << 8);
            pc += 2;
            if (slot >= var_count) FAIL("变量槽越界");
            vars[slot] = POP();
            break;
        }
        case OP_ADD: case OP_SUB: case OP_MUL: case OP_DIV:
        case OP_MOD: case OP_EQ: case OP_NE: case OP_LT:
        case OP_LE: case OP_GT: case OP_GE: case OP_AND:
        case OP_OR: case OP_RANDOM: {
            value_t b = POP(), a = POP();
            double r;
            switch (opcode) {
            case OP_ADD: r = a.num + b.num; break;
            case OP_SUB: r = a.num - b.num; break;
            case OP_MUL: r = a.num * b.num; break;
            case OP_DIV:
                if (b.num == 0) FAIL("除以零");
                r = a.num / b.num; break;
            case OP_MOD:
                if (b.num == 0) FAIL("除以零");
                r = fmod(a.num, b.num); break;
            case OP_EQ: r = a.num == b.num; break;
            case OP_NE: r = a.num != b.num; break;
            case OP_LT: r = a.num < b.num; break;
            case OP_LE: r = a.num <= b.num; break;
            case OP_GT: r = a.num > b.num; break;
            case OP_GE: r = a.num >= b.num; break;
            case OP_AND: r = (a.num != 0) && (b.num != 0); break;
            case OP_OR: r = (a.num != 0) || (b.num != 0); break;
            default: {
                long lo = (long)a.num, hi = (long)b.num;
                if (hi < lo) { long t = lo; lo = hi; hi = t; }
                r = lo + (rand() % (hi - lo + 1));
                break;
            }
            }
            PUSH(((value_t){ .num = r }));
            break;
        }
        case OP_NOT: {
            value_t a = POP();
            PUSH(((value_t){ .num = a.num == 0 ? 1 : 0 }));
            break;
        }
        case OP_NEG: {
            value_t a = POP();
            PUSH(((value_t){ .num = -a.num }));
            break;
        }
        case OP_JMP: case OP_JMP_IF_FALSE: {
            NEED(4);
            uint32_t target;
            memcpy(&target, code + pc, 4);
            pc += 4;
            int take = opcode == OP_JMP;
            if (!take) take = POP().num == 0;
            if (take) {
                if (target > code_len) FAIL("跳转越界");
                pc = target;
            }
            break;
        }
        case OP_PRINT: {
            value_t a = POP();
            if (a.is_str) {
                printf("RBK OUT %.*s\n", a.str_len, a.str);
            } else if (a.num == (long)a.num) {
                printf("RBK OUT %ld\n", (long)a.num);
            } else {
                printf("RBK OUT %g\n", a.num);
            }
            fflush(stdout);
            break;
        }
        case OP_DELAY_MS: {
            double ms = POP().num;
            if (ms > 0) vTaskDelay(pdMS_TO_TICKS((uint32_t)ms));
            break;
        }
        case OP_GPIO_MODE: {
            int mode = (int)POP().num;
            int pin = (int)POP().num;
            gpio_config_t cfg = {
                .pin_bit_mask = 1ULL << pin,
                .mode = mode == 1 ? GPIO_MODE_OUTPUT
                        : GPIO_MODE_INPUT,
                .pull_up_en = mode == 2 ? GPIO_PULLUP_ENABLE
                              : GPIO_PULLUP_DISABLE,
                .pull_down_en = mode == 3 ? GPIO_PULLDOWN_ENABLE
                                : GPIO_PULLDOWN_DISABLE,
                .intr_type = GPIO_INTR_DISABLE,
            };
            gpio_config(&cfg);
            break;
        }
        case OP_GPIO_WRITE: {
            int level = POP().num != 0;
            int pin = (int)POP().num;
            gpio_set_direction(pin, GPIO_MODE_OUTPUT);
            gpio_set_level(pin, level);
            break;
        }
        case OP_GPIO_READ: {
            int pin = (int)POP().num;
            PUSH(((value_t){ .num = gpio_get_level(pin) }));
            break;
        }
        case OP_PWM_WRITE: {
            int duty = (int)POP().num;
            int pin = (int)POP().num;
            if (duty < 0) duty = 0;
            if (duty > 255) duty = 255;
            int ch = pwm_channel(pin);
            ledc_set_duty(LEDC_LOW_SPEED_MODE, ch, duty);
            ledc_update_duty(LEDC_LOW_SPEED_MODE, ch);
            break;
        }
        case OP_LED_COLOR: {
            led_b = (uint8_t)POP().num;
            led_g = (uint8_t)POP().num;
            led_r = (uint8_t)POP().num;
            led_pin = (int)POP().num;
            led_show();
            break;
        }
        case OP_LED_BRIGHTNESS: {
            led_bright = (uint8_t)POP().num;
            led_pin = (int)POP().num;
            led_show();
            break;
        }
        case OP_LED_OFF: {
            int pin = (int)POP().num;
            ws2812_send(pin, 0, 0, 0);
            break;
        }
        case OP_LED_ON: {
            led_pin = (int)POP().num;
            led_show();
            break;
        }
        case OP_MILLIS:
            PUSH(((value_t){
                .num = (double)(esp_timer_get_time() / 1000) }));
            break;
        case OP_POP:
            (void)POP();
            break;
        default:
            snprintf(err, err_len, "未知指令 0x%02x", opcode);
            rc = -1;
            goto done;
        }
    }
done:
    free(vars);
    return rc;
}
