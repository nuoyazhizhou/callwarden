# T7 证据清单 — REQ-RG-04 build 低优先级（T-1795832993019-a8df41f8）

日期：2026-11-29
执行者：callwarden-alm-executor-zhengdx

## 交付提交链

| step | commit | 内容 |
|------|--------|------|
| #0 | eecb31a | resources.rs:set_build_thread_priority_low（Windows 线程级 SetThreadPriority / Linux gettid+setpriority / fail-soft）+ 2 测试 |
| #1 | 3766ca7 | fs_handlers.rs 两处线程入口注入（cw-build-graph + 每个解析 worker），spawn 结构与 build 业务逻辑不动 |

## 测试结果（本机 Windows，CARGO_BUILD_JOBS=2）

| 命令 | 结果 |
|------|------|
| cargo test --lib daemon::resources | 33 passed / 0 failed（31 既有 + 2 新，0.04s） |
| cargo test --lib fs_handlers::tests::test_build | 4 passed / 0 failed（0.59s，build receipt/classification 无回归） |
| cargo check --lib | 零错误 |

**AC-RG-04-1**（Windows 线程级读回）：`build_thread_priority_low_is_thread_scoped_and_below_normal`
在独立线程内调用 → `GetThreadPriority(GetCurrentThread()) < THREAD_PRIORITY_NORMAL`，
本机实际执行通过。若误用进程级 `SetPriorityClass`，本断言会失败（红线锁）。
**AC-RG-04-2**（fail-soft）：`build_thread_priority_low_never_panics_and_returns_bool`
——调用不 panic、返回 bool；两处调用点失败时 WARN 后继续 build/解析。

## 必答项：`[resources].build_parse_threads` 消费核对（T2 评审 🟡#2）

**核对结论（属实）**：`run_build_graph` 的 `cfg.parse_threads` 来自
`BuildPipelineConfig::load()`（build_journal.rs L331-341），`from_toml_str` 的
lookup 只读**顶层键**与 **`[build]` 表**下的 `build_parse_threads`（L343-358）。
T2 写入的是 `[resources].build_parse_threads`（段名 [resources]、键名无
`build_` 前缀）——**当前确无生产消费方**，档位映射对 build worker 不生效。

**本单处理方式：登记 gap 归属 T8，不越 scope 硬接线**。理由：
1. 跨段优先级未定义：用户显式 `[build].build_parse_threads=8` 与
   `[resources].build_parse_threads=2`（16GB 档）冲突时谁优先无规则；
   T1 `apply_profile` 的 `explicit_keys` 只保护 `[resources]` 段内部显式键，
   直接覆盖会让档位值压过用户 `[build]` 显式值（破坏显式优先语义）。
2. 契约 C5 的 worker 降档公式 `override.unwrap_or(cfg.parse_threads)
   .min(available_parallelism).max(1)` 中 override 是 T8 MemoryGovernor 的
   AtomicUsize；worker 数治理（含档位贯通）整体属 T8 scope。
3. 本单派工约束「只注入优先级调用，不改 build 业务逻辑」——修改
   n_workers 计算已超出注入范围。

**建议 T8 处理**：在 C5 接线点统一做跨段优先级裁决（建议 `[build]` 显式 >
   `[resources]` 显式 > 档位 > 默认），一次解决档位贯通与 override 降档，
  避免两处各自接线产生二次冲突。

## 偏差登记

1. Linux 分支（`gettid` + `syscall(SYS_setpriority, PRIO_PROCESS, tid, 10)`）
   在本机 Windows 不可实测，仅保证编译正确（cfg(target_os="linux") 分支未编译
   于本机构建；代码路径按契约 C1.7 实现）。非 Linux unix 降级 false+WARN
   （契约明确允许），不伪装成功。
2. 两处调用点均在外层再打一条 WARN（step#0 函数内部已有 WARN）——
   派工要求「忽略返回值再加 WARN」，重复日志用于定位具体入口（cw-build-graph
   vs worker idx），无副作用。
