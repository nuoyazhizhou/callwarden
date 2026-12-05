# T8 / REQ-RG-05 内存软限 · 交付证据

任务卡：T-1795833067655-097fc648（MemoryGovernor 内存软限状态机与 build gate 联动）
提交链：4b9a9f8（#0）→ 0cd5812（#1）→ 10aa74d（#2）→ c33be11（#3）

## 交付清单

| step | 符号 | 契约 | 提交 |
|------|------|------|------|
| #0 | resources.rs:current_rss_bytes | C1.6 | 4b9a9f8 |
| #1 | resources.rs:MemoryGovernor | C1.8 | 0cd5812 |
| #2 | fs_handlers.rs:build gate + worker 降档 + 跨段优先级 | C5 + 必答项 | 10aa74d |
| #3 | cw_daemon.rs:main Pressure 路径 + health resources 段 | C6 + AC-RG-05-4 | c33be11 |

## 各步要点

### step#0 current_rss_bytes（C1.6）
- Windows：`GetProcessMemoryInfo(PROCESS_MEMORY_COUNTERS_EX).WorkingSetSize`
- Linux：`/proc/self/status` VmRSS（kB×1024，对齐 health.read_rss_linux 口径）
- 失败/字段缺失 → None，不 panic（AC-RG-05-5）
- 测试：current_rss_bytes_never_panics_on_current_platform / current_rss_bytes_reads_nonzero_on_windows

### step#1 MemoryGovernor（C1.8）
- 状态机：Normal + 连续≥2 次超限 → EnterPressure；Pressure + rss<limit×0.9 → ExitPressure；
  迟滞区/超限 → StayInPressure；None 保持现状；limit=0 禁用永远 Normal
- GovernorAction 三 bool（reject_new_builds / evict_cold / reduce_workers）由状态推导
- saturating 防溢出
- 测试：迟滞序列 AC-RG-05-3 / 三 bool 推导 AC-RG-05-2 / 禁用态

### step#2 build gate + 跨段优先级（C5 + 必答项）
- 全局 BUILD_MEMORY_GATE(AtomicBool, 默认开)：handle_build_graph 在 flights.begin 前检查，
  关闭时 Err("build_memory_pressure")；进行中 build 不受影响（E5）
- BUILD_WORKER_OVERRIDE(AtomicUsize, 0=无)：运行时降档仅内存态，退出 Pressure 清除、不写回文件
- compute_n_workers：override.unwrap_or(裁决值).min(parallelism).max(1)

### step#3 Pressure 路径 + health 暴露（C6 + AC-RG-05-4）
- 双副本 tick：采样 rss → governor.tick；Enter/Stay → 关 gate + evict_idle(ZERO) 全量清冷
  + worker override；Exit → 清 gate/override；Pressure 期跳过 Normal 驱逐
- 全局原子快照 ResourcesRuntimeSnapshot（4 字段），bin tick 发布 / health handler 读取

## 必答项：build_parse_threads 跨段优先级（T7 adjacent gap 承接）

权威来源：.design/daemon-resource-governance/task-map.md「adjacent gap 承接登记（T7→T8）」（commit 209c2b5）。

裁决链 P1>P2>P3>P4（resolve_parse_threads 纯函数，fs_handlers.rs）：
- P1：`[build]`（或顶层）显式 `build_parse_threads`（BuildPipelineConfig 现状语义，显式神圣）
- P2：`[resources]` 显式（T1 explicit_keys 判定，仅 P1 缺失时生效）
- P3：档位映射值（detect_host_profile → apply_profile，16GB→2 / 32GB→4）
- P4：内置默认 4（BuildPipelineConfig::default().parse_threads）

5 条消费接线验收要点：
1. n_workers 基础值改读统一裁决值，再叠加 override：`override.unwrap_or(裁决值).min(parallelism).max(1)`（compute_n_workers）
2. `[build]=8` vs 档位=2 冲突 → 裁决 8（parse_threads_priority_four_layers 断言）
3. `[build]` 缺失 + `[resources]` 显式=6 vs 档位=2 → 裁决 6（同上断言）
4. 两层显式均缺失 → 走档位值 2（同上断言）
5. 4 层组合单测覆盖（含 P1 压 P2、非法值≤0 回落下一优先级）

运行时 override 仅作用于内存、退出 Pressure 清除、不写回 daemon.toml（显式值持久化神圣）。

## 支撑改动登记（step#3，为完成 AC-RG-05-4 的必要跨 crate 面）

派工 step#3 卡面 target 为 cw_daemon.rs:main，但 AC-RG-05-4 要求 health RPC 暴露 resources 段，
而真实 daemon 的 health handler 在 snapshot_state.rs（lib crate）、tick 在 cw_daemon.rs（bin crate），
跨 crate 需共享运行时数据。为满足 AC 增加以下支撑面（均已在 commit c33be11 登记）：
1. resources.rs：全局原子快照 ResourcesRuntimeSnapshot + publish/read + health_json（无锁，不引入新锁序）
2. snapshot_state.rs：handle_health 插入 resources 段（1 处）
3. fs_handlers.rs：暴露 effective_build_worker_count / pressure_reduced_worker_count（跨 crate health 与降档口径同源）

以上均不改变既有符号行为，仅新增支撑符号/字段透传。

## 测试结果

- cargo check --lib / --bin cw-daemon：零错误
- cargo test --lib daemon::resources：39 passed / 0 failed（step#0/#1 既有 + step#3 快照往返）
- cargo test --lib runtime_snapshot_roundtrip：1 passed
- cargo test --lib parse_threads_priority / compute_n_workers_formula：各 1 passed
- cargo test --lib fs_handlers::tests::test_build：4 passed（build 功能零回归）
- cargo test --bin cw-daemon：15 passed / 0 failed（13 既有 + step#2/step#3 新测试，110.66s）

## 偏差与风险

1. 真实 RSS 采样（current_rss_bytes）驱动 EnterPressure 的端到端路径未做集成测试：RSS 是进程真实内存，
   单测不可控；采用「直接 tick governor + 同源 gate/override 置位断言」替代（状态机动作与置位逻辑同源）。
   压力路径的 RSS 阈值触发在生产由每 30s tick 自然驱动。
2. step#3 跨 crate 支撑改动（3 处）超出卡面 target 单文件，理由如上（AC-RG-05-4 必须跨 crate 共享快照），
   已在 commit message 与本报告登记，请 reviewer 确认是否接受。
3. Pressure 期间跳过 Normal 字节预算驱逐（已全量清冷，避免重复驱逐）：与 C6 契约
   「Normal 路径每 tick 都跑」的字面略有差异，设计上全量清冷后字节预算必然达标，跳过无功能损失。
4. 全局 gate/override/快照为进程级共享：多 workspace 共用一个 gate（设计如此，内存压力是全局量）；
   测试已保护性复位全局态避免并行污染。
