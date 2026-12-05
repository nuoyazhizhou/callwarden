# T8 / REQ-RG-05 独立评审报告（reviewer-r8）

任务卡：T-1795833067655-097fc648（MemoryGovernor 内存软限状态机与 build gate 联动）
评审身份：reviewer-r8 / agent_instance_id=reviewer-r8-inst / session_id=reviewer-r8-sess（独立注册，与 executor 隔离）
Lease：L-058e86a9281c1247（fencing_counter=1，评审期内有效，已过期由主理人统一处理）
评审提交链：4b9a9f8（#0）→ 0cd5812（#1）→ 10aa74d（#2）→ c33be11（#3）

## 结论：BLOCKED

1 条 🔴（AC-RG-05-1 核心断言「build 返回错误码」零测试覆盖，卡面 step#2 check_items 明确要求），
4 条 🟡，4 条 💭。实现质量本身核验通过（状态机/gate/降档/优先级裁决/health 段全部落地且无红线），
缺的是验收证据面。

## 覆盖矩阵

| 改动点 | 调用方（调用图证据） | 测试覆盖 | 缺口 |
|---|---|---|---|
| current_rss_bytes (C1.6) | run_resource_tick_pressure (bin L364) | 单测 2：catch_unwind 不 panic + Windows WorkingSetSize 非零 | 真实 RSS→EnterPressure 端到端未测（进程内存不可控，风险 2 部分接受） |
| MemoryGovernor.tick (C1.8) | run_resource_tick_pressure (bin L364) | 单测 3：迟滞序列（单次不触发/-10% 退出/迟滞区 Stay/None 保持）+ 三 bool 推导 + limit=0 禁用 | 无 |
| build gate（flights.begin 前） | handle_convergence_rpc → handle_build_graph_async（snapshot_state.rs:3749）→ gate 检查（fs_handlers.rs:2837）→ flights.begin（L2848） | **无** ❌ | 🔴 1：错误码 build_memory_pressure 零断言；in-flight 不受影响无测试 |
| evict_idle(ZERO) 全量清冷 | run_resource_tick_pressure (bin L371) | T3 单测 evict_idle_zero_clears_all（同源 API） | pressure 调用点无直接断言（API 语义有单测，接受） |
| worker override 降档 | run_build_graph → compute_n_workers（调用图 fs_handlers.rs:2501） | compute_n_workers_formula（6 断言）+ bin pressure_tick 测试 | pressure_reduced_worker_count 公式（/2 下限 1）无直接单测（🟡 3） |
| resolve_parse_threads P1>P2>P3>P4 | run_build_graph / effective_build_worker_count / pressure_reduced_worker_count（调用图 L2503/L90/L98） | parse_threads_priority_four_layers（7 断言，含非法值回落） | 无 |
| health resources 段 | handle_health → resources_health_json → resources_runtime_snapshot（调用图 snapshot_state.rs:1098、resources.rs:1215） | runtime_snapshot_roundtrip_and_health_json（4 字段往返） | RPC dispatch 层断言缺失（🟡 2） |

## Findings

### 🔴 1（阻断）AC-RG-05-1「build 返回错误码」集成测试缺失

- **在哪**：rust_ext/src/daemon/fs_handlers.rs:2837-2843（gate 检查，机制正确）+ 全部测试文件
- **为什么是问题**：卡面 step#2 check_items 与 ac-map.md AC-RG-05-1 测试方法列均明确要求
  「集成测试：注入 rss 超限→新 build 返回 build_memory_pressure」。全仓 grep `build_memory_pressure`
  仅 1 处代码出现（fs_handlers.rs:2839），0 处测试断言。executor 自报风险 2 的替代方案
  （直接 tick governor + 同源 gate/override 置位断言）只覆盖状态机与全局原子位，
  未覆盖 gate→build handler 的错误码链路。
- **怎么算修好**：新增测试——`set_build_memory_gate(false)` 后调 `handle_build_graph_async`，
  断言 `err.code == "build_memory_pressure"` 且 `flights.is_running == false`（begin 前拒绝、
  无单飞泄漏）；随后恢复 gate=true 确认 build 可正常发起（或复用
  test_async_db_unconfigured_no_flight_leak 的 fixture 模式）。**无需 RSS 注入**（gate 可直接置位），
  测试结束复位全局 gate 避免并行污染。

### 🟡 2 AC-RG-05-4 卡面要求的「RPC 测试断言」缺位

- **在哪**：rust_ext/src/daemon/snapshot_state.rs:1093-1099（health 插入点，代码正确）
  + 既有测试 test_handle_health_returns_snapshot_workspace_count（未扩展）
- **证据**：仅有 resources_health_json() 单测（4 字段往返），无 dispatch("health") 层断言
  `result.resources.{rss_bytes,pressure,evictions_total,effective_build_workers}`。
  卡面 step#3 check_items 明确「RPC 测试断言」。
- **建议**：新增/扩展 RPC 测试断言 resources 段四字段存在且类型正确。

### 🟡 3 pressure_reduced_worker_count 降档公式无直接单测

- **在哪**：rust_ext/src/daemon/fs_handlers.rs:97-99（`(resolve_parse_threads_now()/2).max(1)`）
- **证据**：该函数仅被 bin 测试间接调用断言 override=Some，公式本身（parse_threads/2 下限 1，
  AC-RG-05-2 核心）无断言。resolve_parse_threads_now 读真实配置不便注入，建议抽出可注入纯函数
  或经 toml 内容间接测。
- **建议**：补 base=8→4、base=3→1、base=2→1 断言；顺带补「ExitPressure 恢复后 n_workers
  == 裁决值」的显式数值断言（验收要点⑤收尾）。

### 🟡 4 evictions_total 只计 Pressure 路径驱逐

- **在哪**：rust_ext/src/bin/cw_daemon.rs:368-378（RESOURCE_EVICTIONS_TOTAL 仅 pressure 分支 fetch_add）
- **证据**：T5 Normal 路径的 idle/预算驱逐（run_resource_tick_normal）不计入；
  AC-RG-05-4「驱逐计数」未定义口径，health 暴露值系统性小于实际驱逐总量。
- **建议**：裁决口径——要么 Normal 路径也累加（全量口径），要么字段改名/文档标注
  pressure-only。整改单裁决时一并定。

### 💭 5 cw_daemon.rs:255-258 注释过时

「pressure 分支 current_rss_bytes / MemoryGovernor / build gate / worker override 属 T8 范围，
本单不实现、不前向引用」——T8 已实现（L352-405），注释与代码矛盾，误导后续读者。

### 💭 6 run_resource_tick_pressure 的 cfg 参数未使用

`let _ = cfg;`（L399）——软限实际在 governor 构造时传入。可删参数，或改为
`debug_assert_eq!(governor.limit_bytes(), cfg.memory_soft_limit_bytes)` 防双源漂移。

### 💭 7 日志二次采样 RSS

主循环 L1608/L3793 format_pressure_log 调用处重新 `current_rss_bytes()`——与 tick 决策用的
采样非同一样本，极端时「决策用 A、日志显示 B」自相矛盾。建议 run_resource_tick_pressure
返回 rss 供日志复用。

### 💭 8 同步 handle_build_graph 无 gate

fs_handlers.rs:2013 同步入口（CLI 直连/测试用，无生产调用方，注释已声明）不含 gate 检查。
生产 daemon 路径（async）已覆盖；若 CLI 直连语义也需软限需补，当前仅备注。

## executor 自报 3 处风险裁决

1. **跨 crate 支撑 3 处 → 接受**。AC-RG-05-4 结构性要求跨 crate 共享运行时数据
   （health handler 在 lib、tick 在 bin）。resources.rs +78（全局原子快照，无锁不引入新锁序）、
   snapshot_state.rs +7（health 插入 1 处）、fs_handlers.rs +17（两个支撑函数，与
   run_build_graph 的 n_workers 同源口径，调用图 L88/L90 确认）。均为纯新增符号/字段透传，
   无既有符号行为改变；已在 commit message 与 t8-evidence.md 登记。不越界。
2. **RSS 端到端替代测试 → 部分接受**。RSS→governor.tick 链路因进程内存不可控而未测可接受
   （状态机迟滞序列全覆盖 + 生产 30s tick 自然驱动）；但替代方案未覆盖「build 返回错误码」
   断言——该断言无需 RSS 注入，必须补（并入 🔴 1）。替代不足。
3. **Pressure 期跳过 Normal 驱逐 → 接受**。evict_idle(ZERO) 全量清冷后 cache 为空，
   Normal idle/预算驱逐必然空转；C6「每 tick 都跑 Normal」意图在 Normal 期不被跳过，
   Pressure 期跳过无功能损失。与 🟡 4 计数口径一并记录。

## 必答项 5 条验收要点核验

1. ✅ **落地**——run_build_graph n_workers 计算点（fs_handlers.rs L2484-2489，旧 L2385-2388）
   = `compute_n_workers(build_worker_override(), resolve_parse_threads_now(), available_parallelism)`，
   公式 `override.unwrap_or(裁决值).min(parallelism).max(1)`；旧 `cfg.parse_threads` 直读已删除
   （diff 确认）。调用图：run_build_graph → compute_n_workers（L2501）。
2. ✅ **落地**——parse_threads_priority_four_layers 断言 [build]=8 → 8（P1 胜出，压过档位 2）。
3. ✅ **落地**——同测试断言 [build] 缺失 + [resources]=6 → 6（P2 胜出）；双层缺失 → 档位 2（P3）。
4. ✅ **落地**——override 仅 AtomicUsize 内存态；pressure 路径无 daemon.toml 写回
   （write_resources_section_at 仅启动装配路径 cw_daemon.rs L215）。
5. ◐ **基本落地**——4 层组合单测 ✓（含 P1 顶层优先、P1 压 P2、非法值≤0 回落下一优先级）
   + override 叠加公式 6 断言 ✓ + 退出 Pressure 恢复 ◐（bin 测试断言 ExitPressure 清 override
   → n_workers 回到裁决值，间接；建议补显式数值断言，随 🟡 3）。

## 独立复跑测试（CARGO_BUILD_JOBS=2 内存保护）

| 包/过滤 | 通过 | 失败 | 耗时 |
|---|---|---|---|
| callwarden-core --lib daemon::resources | 39 | 0 | 0.04s |
| --lib parse_threads_priority_four_layers | 1 | 0 | 0.00s |
| --lib compute_n_workers_formula | 1 | 0 | 0.00s |
| --lib runtime_snapshot_roundtrip_and_health_json | 1 | 0 | 0.00s |
| --lib governor（迟滞/三 bool/禁用） | 3 | 0 | 0.00s |
| --lib current_rss_bytes（panic 安全/Windows 非零） | 2 | 0 | 0.00s |
| --lib fs_handlers::tests::test_build | 4 | 0 | 0.80s |
| --bin cw-daemon | 15 | 0 | 107.09s |

全部零失败，与 executor 自报数字一致（39/4/15）。全量 lib 套件首次后台运行因机器高负载
（同时段另一 teammate 的 cargo test 共享 target 目录）输出丢失，上述定向子集已覆盖
executor 自报的全部相关测试面。

## 提交链文件面核对

- 4b9a9f8（step#0）：resources.rs +75，单文件对齐卡面 ✓
- 0cd5812（step#1）：resources.rs +161，单文件对齐 ✓
- 10aa74d（step#2）：fs_handlers.rs +173/-4，单文件对齐 ✓
- c33be11（step#3）：cw_daemon.rs +254（卡面 target）+ fs_handlers.rs +17 / resources.rs +78 /
  snapshot_state.rs +7（3 处跨 crate 支撑，风险 1 裁决接受）✓

## 红线扫描

- SetPriorityClass / CreateJobObject / AssignProcessToJobObject / TerminateJobObject：
  rust_ext 全域 0 实际调用（仅 T7 注释提及 SetPriorityClass 为禁用项）✓
- T5 Normal 路径逻辑未改：run_resource_tick_normal 函数体 0 diff（仅调用点加 guard）✓
- 不用 Job Object（D4 方案 A 软动作）✓
- override/快照均为无锁原子，未引入新锁序（T3 整改教训遵守）✓

## 未覆盖路径（明确列出）

1. gate 关闭 → build 返回 build_memory_pressure（🔴 1）
2. in-flight build 在 gate 关闭后不受影响（结构性保证：gate 只在 begin 前检查——但无测试）
3. health RPC dispatch 层 resources 段字段断言（🟡 2）
4. pressure_reduced_worker_count 公式（🟡 3）
5. 真实 RSS 驱动的端到端（风险 2，已裁决可接受）

## 整改优先级（供 planner 建单）

必须先修：🔴 1（一个测试即可关闭，复用既有 async fixture 模式）。
随后：🟡 2（RPC 断言）→ 🟡 3（公式单测）→ 🟡 4（计数口径，需裁决）。
💭 5-8 可随整改单顺带或留待后续版本。
