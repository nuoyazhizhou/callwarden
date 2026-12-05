# T8 整改单 loop=2 复评报告（reviewer-r8）

整改卡：T-1795933493343-36f731cc（source_task=T-1795833067655-097fc648，loop=1 BLOCKED）
复评身份：reviewer-r8 / reviewer-r8-inst / reviewer-r8-sess（与 loop=1 同一评审官，上下文延续）
Lease：L-8a7aeb7afe9e83e4（fencing_counter=1）
提交链：53ad47c（#0）→ a4f4576（#1）→ fb212dc（#2）→ 1d279d9（#3）→ 04d4b22（#4）

## 结论：PASS

loop=1 的 1🔴/4🟡 全部关闭（附证据），💭5/6/7 已修、💭8 按裁决不修已登记。
无新增 🔴/🟡。

## 提交链文件面核对

| commit | step | 文件 | 卡面对齐 |
|---|---|---|---|
| 53ad47c | #0 | fs_handlers.rs +73 | ✓ 单文件（handle_build_graph_async） |
| a4f4576 | #1 | snapshot_state.rs +41 | ✓ 单文件（handle_health） |
| fb212dc | #2 | fs_handlers.rs +17/-1 | ✓ 单文件（pressure_reduced_worker_count） |
| 1d279d9 | #3 | cw_daemon.rs +196/-25 | ✓ 单文件（run_resource_tick_normal） |
| 04d4b22 | #4 | t8-remediation-evidence.md +138 | ✓ 证据文档 |

累计 diff（c33be11→04d4b22）：3 个 rust 文件 +327/-26，全部落在卡面 5 符号范围内，无越界。

## loop=2 三件事逐条核验

### 1. Gate 断言（🔴1）——落地 ✅

- 测试：`test_async_gate_closed_rejects_build_with_memory_pressure_code`（53ad47c，fs_handlers.rs 测试区）
- 断言链：set_build_memory_gate(false) → handle_build_graph_async →
  ① `err.code == "build_memory_pressure"` ✓
  ② `flights.is_running(&root_key) == false`（begin 前拒绝、无单飞泄漏）✓
  ③ `flights.last(&root_key).is_none()`（不写 lastBuild）✓
  ④ 复位 gate=true 再调用 → `err2.code != "build_memory_pressure"` 且 message 含
     「codegraph db 未配置」（走既有错误路径，终态可验证）✓
  ⑤ 结束恢复 gate 原值（gate_before 记录/恢复）✓
- GATE_TEST_LOCK 串行锁裁决：**接受**。gate 检查位于 db 检查之前，并行 set(false) 窗口
  会改变其他 async 测试错误码（executor 实测复现 test_async_db_unconfigured_no_flight_leak
  被抢先拒绝）；锁为模块级单 Mutex、无嵌锁、测试亚秒级，3 个调用方测试统一拿锁。
- 独立复跑：gate_closed_rejects_build 1 passed；fs_handlers::tests::test_async 3 passed。

### 2. health RPC 层四字段断言（🟡2）——落地 ✅

- 测试：`test_handle_health_exposes_resources_section_four_fields`（a4f4576，snapshot_state.rs 测试区）
- dispatch(&mut state, peer, "health", &{}) 层断言：
  response["result"]["resources"] 为 object，rss_bytes.is_u64() / pressure.is_boolean() /
  evictions_total.is_u64() / effective_build_workers.is_u64() 四字段存在且类型正确 ✓
- 纯测试新增，handle_health 与 resources_health_json 实现零改动 ✓
- 独立复跑：test_handle_health 2 passed（新增 + 既有；146.22s，make_state 真实库探测固有耗时，
  executor 报 85.88s，差异为机器负载）。

### 3. 降档 + 恢复显式数值断言（🟡3）——落地 ✅

- 前半（fb212dc）：抽出可注入纯函数 `pressure_reduced_worker_count_for(base) = (base/2).max(1)`，
  `pressure_reduced_worker_count()` 改为委托调用（口径不变，diff 确认仅替换一行）；
  `pressure_reduced_worker_count_for_direct_values` 断言 8→4、3→1、2→1、1→1（下限）、
  9→4（整数除法）✓
- 后半（1d279d9）：pressure_tick 测试进入前记 `baseline_workers = effective_build_worker_count()`，
  Pressure 中断言 `effective_build_worker_count() == pressure_reduced_worker_count().min(parallelism)`，
  ExitPressure 恢复后断言 `effective_build_worker_count() == baseline_workers`（显式数值，
  替换原 is_none 间接断言，验收要点⑤收尾）✓
- 独立复跑：pressure_reduced_worker_count_for 1 passed；resource_tick 6 passed ×3 次无 flake。

## loop=1 findings 关闭核对（复评不丢上一轮）

| loop=1 finding | 状态 | 证据 |
|---|---|---|
| 🔴1 build 返回错误码零覆盖 | **已关闭** | 53ad47c 测试 + 本轮复跑 1 passed |
| 🟡2 RPC 层断言缺位 | **已关闭** | a4f4576 测试 + 本轮复跑 2 passed |
| 🟡3 降档公式无直接单测 | **已关闭** | fb212dc 纯函数 + 1d279d9 恢复断言 + 复跑通过 |
| 🟡4 evictions_total 仅 Pressure 口径 | **已关闭**（主理人裁全量口径） | 1d279d9 run_resource_tick_normal 累加同一计数器（L306）+ normal_tick_counts_evictions_into_total idle/budget 两子路径 before/after 差值断言 + 复跑通过 |
| 💭5 注释过时 | 已关闭 | 1d279d9 注释修正 |
| 💭6 cfg 未使用 | 已关闭 | 1d279d9 debug_assert_eq!(governor.limit_bytes(), cfg.memory_soft_limit_bytes) |
| 💭7 日志二次采样 | 已关闭 | 1d279d9 三元组返回复用同一样本；双副本调用点逐字同步（unix L1768 / windows L3955 结构一致） |
| 💭8 同步路径无 gate | 不修（loop=1 已裁仅备注） | 证据文件登记 |

## executor 自报 3 处裁决

1. **RESOURCE_TICK_TEST_LOCK 全模块串行化 → 接受**。测试基建超出卡面字面但为正确性必需：
   normal_tick 的 before/after 差值断言对并行累加敏感；锁为模块级单 Mutex、无嵌套
   （与 fs_handlers 的 GATE_TEST_LOCK 分属 lib/bin 两个测试二进制，无交叉）、各测试亚秒级；
   executor 3 次重复稳定 + 本轮复评独立 3 次复跑（0.89s/1.00s/0.97s）均 6 passed 无 flake。
   已在证据文件登记。
2. **before/after 差值依赖「窗口内无并行累加」→ 接受（前提已验证）**。grep 确认
   RESOURCE_EVICTIONS_TOTAL 的全部测试触碰点（L1081/1083/1109）都在持锁的
   resource_tick_tests 模块内；生产触碰（L306/L391/L411）在 tick 函数中、非测试并发；
   lib 测试与 bin 测试是独立进程。锁完全消除同模块风险。未来新增模块外 tick 测试需自觉
   拿锁——注释已写明（L838-843），接受该约定。
3. **step#2 changes-json commit 字段 "HEAD" 占位 → 接受（如实登记）**。证据链可经 git log
   追溯到 fb212dc，不影响 findings↔step↔commit 对照表的可审计性。💭 级瑕疵，不阻断。

**「resources_rc」口径说明 → 接受**。仓内确无字面 resources_rc 过滤（派工口径误差）；
executor 按最贴近语义执行 --lib snapshot::tests（T5 SnapshotCache Arc/rc 驱逐语义族），
证据文件如实登记。本轮独立复跑 snapshot::tests 24 passed / 0 failed（1.53s）确认。

## 独立复跑测试（CARGO_BUILD_JOBS=2）

| 过滤 | 通过 | 失败 | 耗时 |
|---|---|---|---|
| --lib gate_closed_rejects_build | 1 | 0 | 0.01s |
| --lib fs_handlers::tests::test_async | 3 | 0 | 0.19s |
| --lib test_handle_health | 2 | 0 | 146.22s |
| --lib pressure_reduced_worker_count_for | 1 | 0 | 0.01s |
| --lib daemon::resources | 39 | 0 | 0.31s |
| --lib snapshot::tests | 24 | 0 | 1.53s |
| --bin cw-daemon resource_tick（×3） | 6 | 0 | 0.89s/1.00s/0.97s |
| --bin cw-daemon（全量） | 17 | 0 | 364.83s（机器高负载；executor 报 89.96s/114.09s） |

全部零失败，与 executor 自报数字一致（1/3/2/1/39/24/6/17）。

## 红线扫描

- 越 scope：累计 diff 仅 fs_handlers.rs / snapshot_state.rs / cw_daemon.rs / 证据文档，
  生产代码改动仅 ①降档纯函数抽取（语义等价委托）②Normal 路径计数累加（🟡4 裁决项）
  ③💭5/6/7 三处修正——均在卡面 5 符号内，无越界 ✓
- 双副本同步：unix/windows 主循环 tick 调用点逐字同步（同构 diff）✓
- T5 Normal 路径逻辑：evict_idle/预算驱逐循环体 0 改动，仅其后追加 fetch_add ✓
- Job Object / SetPriorityClass：0 实际调用（仅既有注释）✓
- 无新锁序：RESOURCE_EVICTIONS_TOTAL/快照仍为无锁原子；测试 Mutex 不进入生产路径 ✓

## 遗留风险（已知已接受，不阻断）

1. 真实 RSS 驱动 EnterPressure 端到端无集成测试（进程内存不可控，loop=1 风险 2 已裁接受；
   状态机迟滞序列 + gate 错误码链路均有回归锁）。
2. 💭8 同步入口无 gate（无生产调用方，登记不修）。
3. evictions_total 进程内 AtomicU64 重启归零（观测面定位，非审计口径）。
