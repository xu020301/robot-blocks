#pragma once
#include <stdint.h>
#include <stddef.h>

/* 执行字节码 payload（u16 变量槽数 + 代码）。
   输出经 printf 打 "RBK OUT ..." 行；成功返回 0，
   失败返回非 0 并经 err 输出原因。opcode 与软件端
   src/kernel.rs 的 op 模块一一对应，改一处同步另一处。 */
int rb_vm_run(const uint8_t *payload, size_t len,
              char *err, size_t err_len);
