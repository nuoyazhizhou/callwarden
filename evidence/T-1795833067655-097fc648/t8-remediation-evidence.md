# T8 / REQ-RG-05 整改交付证据（loop=1 BLOCKED → 整改）

整改卡：T-1795933493343-36f731cc（source_task=T-1795833067655-097fc648，verdict=BLOCKED，loop_count=1）
提交链：53ad47c（#0）→ a4f4576（#1）→ fb212dc（#2）→ 1d279d9（#3）→ 本提交（#4）
本文件只记录整改单交付，不改写原单 t8-evidence.md 历史结论。

## findings ↔ step 对照

| finding | step | 交付 | commit |
|---|---|---|---|
| 🔴1 Gate 拒新 build 回归锁 | #0 | test_async_gate_closed_rejects_build_with_memory_pressure_code | 53ad47c |
| 🟡2 health RPC dispatch 层四字段断言 | #1 | test_handle_health_exposes_resources_section_four_fields | a4f4576 |
| 🟡3 前半 降档公式直接数值断言 | #2 | pressure_reduced_worker_count_for 可注入纯函数 + 5 组断言 | fb212dc |
| 🟡4 evictions_total 全量口径 | #3 | run_resource_tick_normal 累加同一 RESOURCE_EVICTIONS_TOTAL | 1d279d9 |
| 🟡3 后半 ExitPressure 恢复显式断言 | #3 | baseline_workers 基线 + assert_eq 显式数值断言 | 1d279d9 |
| 💭5 注释过时 | #3 | 注释修正（Pressure 路径已由 run_resource_tick_pressure 实现） | 1d279d9 |
| 💭6 cfg 参数未使用 | #3 | debug_assert_eq!(governor.limit_bytes(), cfg.memory_soft_limit_bytes) | 1d279d9 |
| 💭7 日志二次采样 rss | #3 | tick 返回三元组复用同一采样，双副本调用点逐字同步 | 1d279d9 |
| 💭8 同步路径无 gate | — | **不修，登记**（见下） | — |

## 各 step 交付与验证

### step#0（🔴1 / AC-RG-05-1）Gate 拒新 build 回归锁 — 53ad47c

改动：fs_handlers.rs 测试区 +73（不触生产逻辑）。
- 新增 test_async_gate_closed_rejects_build_with_memory_pressure_code：复用 new_async_fixture，
  set_build_memory_gate(false) → handle_build_graph_async → 断言 err.code=="build_memory_pressure"
  且 flights 未登记（is_running==false、last 为 None，begin 前拒绝无单飞泄漏）→ 复位 gate=true
  再调用确认不再返回该错误码 → 结束恢复 gate 原值（before/after 记录）。
- 联调修复：新增 GATE_TEST_LOCK（进程级 Mutex 测试串行锁）。gate 检查位于 db 检查之前，
  并行测试中 set(false) 的窗口会改变其他 handle_build_graph_async 测试的错误码
  （实测 test_async_db_unconfigured_no_flight_leak 被抢先返回 build_memory_pressure 而失败）。
  3 个调用方测试统一拿锁，连续 3 次运行稳定。

验证：cargo test --lib gate_closed_rejects_build 1 passed；test_async 3 passed ×3；test_build 4 passed 零回归。

### step#1（🟡2 / AC-RG-05-4 RPC 层）health dispatch 四字段断言 — a4f4576

改动：snapshot_state.rs 测试区 +41（纯测试新增，不改 handle_health 与 resources_health_json 实现）。
- 新增 test_handle_health_exposes_resources_section_four_fields：复用 make_state +
  dispatch(…, "health", …) 模式，断言 response["result"]["resources"] 为 object 且
  rss_bytes(u64) / pressure(bool) / evictions_total(u64) / effective_build_workers(u64) 四字段存在且类型正确。

验证：cargo test --lib test_handle_health 2 passed / 0 failed（新增 + 既有，85.88s——make_state 真实库探测固有耗时）。

### step#2（🟡3 前半 / AC-RG-05-2）降档公式直接数值断言 — fb212dc

改动：fs_handlers.rs +17/-1（不改变既有符号行为）。
- 抽出可注入纯函数 pressure_reduced_worker_count_for(base) = (base/2).max(1)；
  pressure_reduced_worker_count() 改为委托调用（传 resolve_parse_threads_now()，口径不变）。
- 新增 pressure_reduced_worker_count_for_direct_values：base=8→4、3→1、2→1、1→1（下限）、
  9→4（整数除法）直接数值断言。

验证：cargo test --lib pressure_reduced_worker_count_for 1 passed；compute_n_workers_formula 1 passed 无回归。

### step#3（🟡4 + 🟡3 后半 + 💭5/6/7）— 1d279d9

改动：cw_daemon.rs +196/-25（单文件对齐卡面 target）。
1. 🟡4（全量口径，主理人裁决）：run_resource_tick_normal 在 idle+budget 驱逐后对同一
   AtomicU64 RESOURCE_EVICTIONS_TOTAL fetch_add(idle+budget)（L303-307），
   与 Pressure 路径全量清冷同计数器；💭5 注释同步修正。
2. 💭6：run_resource_tick_pressure 删除 let _ = cfg，改
   debug_assert_eq!(governor.limit_bytes(), cfg.memory_soft_limit_bytes) 双源漂移告警。
3. 💭7：run_resource_tick_pressure 返回三元组 (GovernorAction, Option<u64>, Vec<String>)，
   复用本次 rss 采样；双副本调用点（unix/windows）逐字同步，format_pressure_log
   用 pressure_rss 不二次采样（决策与日志同一样本）。
4. 🟡3 后半：pressure_tick_enters_and_exits_with_gate_and_override 扩展——进入前记
   baseline_workers = effective_build_worker_count()，ExitPressure 恢复后
   assert_eq!(effective_build_worker_count(), baseline_workers) 显式数值断言
   （替换原 is_none 间接断言，对应验收要点⑤收尾）。
5. 新增测试：
   - normal_tick_counts_evictions_into_total：idle（idle_secs=0，两 store 全清）与
     budget（idle 关闭、预算只容一 store、驱逐最旧）两子路径，各用 before/after 差值断言。
   - pressure_tick_disabled_returns_normal_and_publishes_snapshot：limit=0 禁用态恒 Normal、
     三元组返回（action=Normal / rss=Some / evicted 空）、gate/override 不动、快照 pressure=false。
6. 模块级 RESOURCE_TICK_TEST_LOCK：串行化 resource_tick_tests 内触碰进程级 Atomic
   （RESOURCE_EVICTIONS_TOTAL / BUILD_MEMORY_GATE / BUILD_WORKER_OVERRIDE）的测试窗口，
   3 次重复运行无 flake。

验证：cargo check --bin/--lib 零错误；cargo test --bin cw-daemon resource_tick
6 passed（连续 3 次）；bin 全量 17 passed / 0 failed（114.09s）；cargo test --lib daemon::resources 39 passed。

## 🟡4 全量口径说明（裁决依据与计数行为）

主理人裁决理由（卡面原文）：AC 无 pressure-only 限定；evictions_total 是 T8 新增观测面，
覆盖全部驱逐路径是其完整性要求；pressure-only 会在 Pressure 未触发时读数恒 0 而实际有
Normal 驱逐，误导运维。

落地后的计数行为：
- Normal tick（run_resource_tick_normal）：idle 驱逐 + 字节预算驱逐 → 一次
  fetch_add(idle_len + budget_len)（仅 >0 时）。
- Pressure tick（run_resource_tick_pressure）：Enter/Stay 全量清冷 evict_idle(ZERO) →
  fetch_add(清冷数)。Pressure 期跳过 Normal 驱逐（评审已裁接受：全量清冷后 cache 为空，
  Normal 必然空转，无重复计数）。
- 两路径共用同一计数器，health resources.evictions_total 即进程累计驱逐总数（重启归零，
  AtomicU64 无锁，不引入新锁序）。

## 💭8 不修登记

fs_handlers.rs 的 handle_build_graph_sync 同步入口（CLI 直连/测试用，注释已声明无生产调用方）
不含 gate 检查。评审已裁不修：生产 daemon 路径（handle_build_graph_async）已在 flights.begin
前检查 gate 并返回 build_memory_pressure（🔴1 回归锁覆盖）。若未来 CLI 直连语义也需软限，
另行立单。

## 测试结果汇总（整改单全部 step + 收尾定向）

| 过滤 | 通过 | 失败 | 备注 |
|---|---|---|---|
| --lib gate_closed_rejects_build | 1 | 0 | step#0 |
| --lib fs_handlers::tests::test_async | 3 | 0 | step#0，连续 3 次 |
| --lib fs_handlers::tests::test_build | 4 | 0 | step#0 零回归 |
| --lib test_handle_health | 2 | 0 | step#1，85.88s |
| --lib pressure_reduced_worker_count_for | 1 | 0 | step#2 |
| --lib compute_n_workers_formula | 1 | 0 | step#2 零回归 |
| --bin cw-daemon resource_tick | 6 | 0 | step#3，连续 3 次无 flake |
| --bin cw-daemon（全量） | 17 | 0 | step#3，114.09s |
| --lib daemon::resources（收尾 resources） | 39 | 0 | 0.11s |
| --lib snapshot::tests（收尾 resources_rc，snapshot cache rc/驱逐语义族） | 24 | 0 | 1.54s |
| --bin cw-daemon（收尾 bin） | 17 | 0 | 同上 |

注：派工定向测试写作「resources + resources_rc + bin」；仓内无字面 resources_rc 过滤，
按最贴近语义执行 --lib snapshot::tests（T5 SnapshotCache Arc/rc 驱逐语义测试族，
含 ac_rg_02_3/02_5 等），与 resources / bin 一并回报通过数。

## 复评指引（loop=2，reviewer-r8 聚焦）

1. Gate 断言 → step#0 测试（53ad47c）：err.code=="build_memory_pressure" + is_running==false + 复位放行。
2. health RPC 层四字段断言 → step#1 测试（a4f4576）：dispatch 层 result.resources 四字段类型断言。
3. 降档+恢复显式数值断言 → step#2（fb212dc：8→4/3→1/2→1/1→1/9→4）+ step#3②
   （1d279d9：ExitPressure 后 effective_build_worker_count()==baseline_workers）。

## 遗留与风险

1. 真实 RSS 采样驱动 EnterPressure 的端到端仍无集成测试（进程内存不可控，原单风险 2
   已裁决可接受；状态机迟滞序列 + gate 错误码链路均有回归锁）。
2. 全局 gate/override/计数器为进程级共享：多 workspace 共用一个 gate（设计如此）；
   测试以模块级串行锁 + before/after 差值 + 保护性复位防并行污染，3 次重复运行稳定。
3. evictions_total 为进程内 AtomicU64，重启归零、不跨进程聚合（观测面定位，非审计口径）。
