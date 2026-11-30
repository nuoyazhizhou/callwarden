# daemon 资源治理面 — Phase 6 交付追溯矩阵

- **feature**: daemon-resource-governance
- **阶段**: Phase 6（交付收口；REQ → 卡片 → task_id → AC → evidence → 终态 全链追溯）
- **设计基线**: `02f761a`（六工件基线，2026-11-28）
- **收口时间**: 2026-11-30
- **Phase 4 验收**: tester 纪有据 — 21 条 AC 八段证据（`evidence/AC-RG-*.md`）+ junit 原件（`evidence/junit/`）+ 执行摘要（`evidence/runs/`）+ `test-plan.md`；20 条自动化全 PASS 六条件，RG-03-3 人工审阅 PASS；worktree 基线 `d028e60` 零漂移（`evidence/revision.json`）
- **workspace 配对**: workspace_id=1 / instance=4baea3ff12c2ea5c（identity_policy=legacy_identity_v1）
- **编制人**: 主理人钟守一（每项数据均从 daemon 治理投影 / git / evidence 目录独立取证，不采信 teammate 自报）

> **本文档只记录可独立复验的事实**。凡未取得直接证据的项，均在 §7「断链与偏差登记」中如实标注，不做补白。

---

## 1. 全链总览（8 单主链 + 2 整改单 = 10 单 / 33 steps）

| # | task_id | REQ | steps | verdict | 终态 | 提交链 | 证据 |
|---|---|---|---|---|---|---|---|
| T1 | `T-1795832874419-0bc0dac8` | REQ-RG-01 | 4/4 | `V-dad98ff9ec4a776b142b9c38` pass | closed / completed | `26cfda3`→`98a9255`→`f3c0f42`→`6171641`（+`7584807` 证据 / `dc528f4` 🟡#1 补记 / `6390f3c` 评审归档） | `evidence/T-1795832874419-0bc0dac8/t1-evidence.md`、`reviewer-verdict-t1.json` |
| T2 | `T-1795832914331-56a90368` | REQ-RG-01 | 3/3 | `V-79478d602033bf77f16f66e1` pass | closed / completed | `f820a9e`→`afdb38e`→`0b7061b` | `evidence/T-1795832914331-56a90368/t2-evidence.md` |
| T3 | `T-1795832915536-9e838eec` | REQ-RG-02 | 3/3 | `V-5907e34d227337b4eb0e525d` pass | closed / completed | `d898bcc`→`a0f1c4c`→`032f131`（+`3010185` 证据） | `t3-evidence.md`、`.design/.../evidence/o3-approximate-bytes-calibration.md` |
| **T3-R** | `T-1795860336241-ffddc8e8` | REQ-RG-02（整改） | 4/4 | `V-87bc5ac78c8432f50c9d3384` pass | closed / completed | `8590c73`→`68aeb3e`→`1daa338`→`64dc1f2` | `evidence/T-1795860336241-ffddc8e8/`（仅 manifest；见 §7-6） |
| T4 | `T-1795832951726-0b99c5fc` | REQ-RG-02 | 3/3 | `V-2f78174344fdf2b129a2e36a` pass | closed / completed | `70bff09`→`10aae41`→`26da8eb` | `t4-evidence.md` |
| T5 | `T-1795832992065-7000fb9c` | REQ-RG-02 | 2/2 | `V-5d8f9bd2ef5f155453db2b7b` pass | closed / completed | `17e8fb3`→`e6a5f5f` | `t5-evidence.md` |
| T6 | `T-1795832952572-3e03e5f4` | REQ-RG-03 | 2/2 | `V-5aaecac7a9c856fc803dd4ac` pass | closed / completed | `387a22e`→`e210f3c`→`c3b5aeb` | `t6-evidence.md`、`.design/.../evidence/startup-load-inventory.md` |
| T7 | `T-1795832993019-a8df41f8` | REQ-RG-04 | 2/2 | `V-f07e4129aedd8bbf836bd221` pass | closed / completed | `eecb31a`→`3766ca7` | `t7-evidence.md` |
| T8 | `T-1795833067655-097fc648` | REQ-RG-05 | 4/4 | `V-a910a11a9cef129ddeec2d16` pass | closed / completed | `4b9a9f8`→`0cd5812`→`10aa74d`→`c33be11` | `t8-evidence.md`、`reviewer-r8-verdict-report.md`（loop=1 BLOCKED 原文留存） |
| **T8-R** | `T-1795933493343-36f731cc` | REQ-RG-05（整改） | 5/5 | `V-99368022aa2d2580ee0891ff` pass | closed / completed | `53ad47c`→`a4f4576`→`fb212dc`→`1d279d9`→`04d4b22` | `t8-remediation-evidence.md`、`reviewer-r8-re-review-report.md` |

**核验方式**：10 单终态由 `cw task governance-projection <id>` 逐单复核（全部 `lifecycle_status: closed` / `workflow_status: completed` / `Verdicts: 1 ... overall=pass`）；37 个提交由 `git log -1 --format=%s <hash>` 逐一确认存在。

---

## 2. REQ × AC 逐条追溯（21 条 AC，全覆盖）

> 「Phase 4 证据」列路径相对本文件所在目录；每份为 tester 八段证据（头部/环境指纹/命令原文/统计/必需 nodeid 完成表/关键输出/判读/附件指针），junit 原件在 `evidence/junit/AC-RG-*.xml`，执行摘要在 `evidence/runs/`。nodeid 表由脚本生成，不手写。

### REQ-RG-01 环境侦测自适应配置（5 AC → T1 / T2）

| AC | 承载 | 实际证据（测试名 / 文件:行） | Phase 4 证据 | 状态 |
|---|---|---|---|---|
| AC-RG-01-1 16GB 档首启写 `[resources]` | T2 | `ac_rg_01_1_assembly_writes_tier1_resources_to_daemon_toml`（`cw_daemon.rs:712`） | `evidence/AC-RG-01-1.md` | ✅ |
| AC-RG-01-2 显式覆盖优先（1G 不被改写） | T1 / T2 | `ac_rg_01_2_explicit_overrides_mapping`（`resources.rs:1645`）+ `ac_rg_01_2_explicit_1g_preserved_and_effective`（`cw_daemon.rs:768`） | `evidence/AC-RG-01-2.md` | ✅ |
| AC-RG-01-3 损坏/非法键回退默认 | T1 | `ac_rg_01_3_corrupt_toml_falls_back_to_default`（`resources.rs:1265`） | `evidence/AC-RG-01-3.md` | ✅ |
| AC-RG-01-4 侦测失败 fail-soft 回退档 1 | T1 | `apply_profile_detect_failure_takes_tier1`（`resources.rs:1624`）+ `detect_host_profile_smoke_current_platform`（`resources.rs:1479`） | `evidence/AC-RG-01-4.md` | ✅ |
| AC-RG-01-5 write-once 二次启动不重写 | T2 | `ac_rg_01_5_second_start_skips_rewrite`（`cw_daemon.rs:743`） | `evidence/AC-RG-01-5.md` | ✅ |

### REQ-RG-02 workspace 局部性缓存（6 AC → T3 / T4 / T5）

| AC | 承载 | 实际证据 | Phase 4 证据 | 状态 |
|---|---|---|---|---|
| AC-RG-02-1 空闲超时驱逐 + 日志 | T3 / T5 | `ac_rg_02_1_evict_idle_short_timeout`（`snapshot.rs:1463`）+ `ac_rg_02_1_idle_eviction_shrinks_cache_with_log`（`cw_daemon.rs:905`） | `evidence/AC-RG-02-1.md` | ✅ |
| AC-RG-02-2 驱逐后查询自愈 | T4 | `test_query_symbol_self_heals_after_eviction`（`snapshot_state.rs:9512`） | `evidence/AC-RG-02-2.md` | ✅ |
| AC-RG-02-3 按访问序驱逐（修 FIFO） | T3 | `ac_rg_02_3_eviction_by_access_order_not_insertion`（`snapshot.rs:1303`） | `evidence/AC-RG-02-3.md` | ✅ |
| AC-RG-02-4 字节预算驱逐至低于预算 | T5 | `ac_rg_02_4_budget_eviction_oldest_first_until_under_budget`（`cw_daemon.rs:932`） | `evidence/AC-RG-02-4.md` | ✅ |
| AC-RG-02-5 驱逐不破坏 in-flight 查询 | T3 | `ac_rg_02_5_guard_survives_evict`（`snapshot.rs:1528`） | `evidence/AC-RG-02-5.md` | ✅ |
| AC-RG-02-6 并发冷加载单飞 | T4 | `test_cold_load_concurrent_single_flight`（`snapshot_state.rs:9559`） | `evidence/AC-RG-02-6.md` | ✅ |

### REQ-RG-03 启动加载路径盘点（3 AC → T6）

| AC | 承载 | 实际证据 | Phase 4 证据 | 状态 |
|---|---|---|---|---|
| AC-RG-03-1 0-pending 不构建 snapshot（回归锁） | T6 | `ac_rg_03_1_zero_pending_workspace_no_snapshot_build`（`cw_daemon.rs:597`）+ `ac_rg_03_1b_empty_staging_log_zero_pending`（:617）+ `ac_rg_03_1c_pending_without_publisher_deferred_no_build`（:658） | `evidence/AC-RG-03-1.md` | ✅ |
| AC-RG-03-2 启动日志三类计数 | T6 | `ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt`（`cw_daemon.rs:638`） | `evidence/AC-RG-03-2.md` | ✅ |
| AC-RG-03-3 盘点证据文档 | T6 | `.design/daemon-resource-governance/evidence/startup-load-inventory.md`（106 行） | `evidence/AC-RG-03-3.md`（人工审阅，无 junit） | ✅ |

### REQ-RG-04 build 低优先级（2 AC → T7）

| AC | 承载 | 实际证据 | Phase 4 证据 | 状态 |
|---|---|---|---|---|
| AC-RG-04-1 线程优先级低于 normal | T7 | `build_thread_priority_low_is_thread_scoped_and_below_normal`（`resources.rs:1845`） | `evidence/AC-RG-04-1.md` | ✅ |
| AC-RG-04-2 设置失败不阻断 build | T7 | `build_thread_priority_low_never_panics_and_returns_bool`（`resources.rs:1870`） | `evidence/AC-RG-04-2.md` | ✅ |

### REQ-RG-05 内存软限（5 AC → T8 / T8-R）

| AC | 承载 | 实际证据 | Phase 4 证据 | 状态 |
|---|---|---|---|---|
| AC-RG-05-1 超软限拒新 build（`build_memory_pressure`） | T8 / **T8-R** | `test_async_gate_closed_rejects_build_with_memory_pressure_code`（`53ad47c`，含 flights 未登记 + 复位放行） | `evidence/AC-RG-05-1.md` | ✅（loop=1 时**零断言**，T8-R 补齐） |
| AC-RG-05-2 触发时驱逐 + worker 降档 | T8 / **T8-R** | `governor_action_derives_three_flags`（`resources.rs:1929`）+ `pressure_reduced_worker_count_for` 数值断言（`fb212dc`：8→4/3→1/2→1/1→1/9→4）+ `pressure_tick_enters_and_exits_with_gate_and_override`（`cw_daemon.rs:980`） | `evidence/AC-RG-05-2.md` | ✅ |
| AC-RG-05-3 迟滞（连续 2 次 / 退出需低于阈值-10%） | T8 | `governor_hysteresis_sequence`（`resources.rs:1899`）+ `pressure_tick_enters_and_exits_with_gate_and_override`（含 baseline_workers 恢复断言，`1d279d9`） | `evidence/AC-RG-05-3.md` | ✅ |
| AC-RG-05-4 health/status 暴露四字段 | T8 / **T8-R** | `test_handle_health_exposes_resources_section_four_fields`（`a4f4576`，`dispatch("health")` 层：rss_bytes/evictions_total/effective_build_workers `is_u64`、pressure `is_boolean`） | `evidence/AC-RG-05-4.md` | ✅（loop=1 仅 `resources_health_json()` 单测，T8-R 补 RPC 层） |
| AC-RG-05-5 RSS 读取跨平台、失败返 None 不 panic | T8 | `current_rss_bytes_never_panics_on_current_platform`（`resources.rs:1880`）+ `current_rss_bytes_reads_nonzero_on_windows`（:1889） | `evidence/AC-RG-05-5.md` | ✅（Windows 实测；Linux 未实机验证，见 §8-3） |

### 跨单必答项（T7 adjacent gap → T8 承接）

| 项 | 权威口径 | 实际证据 | 状态 |
|---|---|---|---|
| P1 `[build]` 显式 > P2 `[resources]` 显式 > P3 档位 > P4 默认 4 | `task-map.md` §adjacent gap 承接登记（`209c2b5`） | `resolve_parse_threads`（`fs_handlers.rs:114`）纯函数；接线点 `compute_n_workers(build_worker_override(), resolve_parse_threads_now(), parallelism)`（`fs_handlers.rs:2503`）；单测 `parse_threads_priority_four_layers`（:4772，含 P1 压 P2 / 非法值≤0 回落）+ `compute_n_workers_formula`（:4819） | ✅ 5 条验收要点全覆盖 |
| Pressure override 仅内存、退出清除、不写回 daemon.toml | 同上 | `1d279d9` ExitPressure 后 `assert_eq!(effective_build_worker_count(), baseline_workers)`；write 路径仅启动装配（`write_resources_section_once`） | ✅ |

---

## 3. 治理链完整性（每单 Phase 2→5 全走通）

| 环节 | 证据 |
|---|---|
| planner 建卡 G6 门禁 | 10 单 title 符号锚定无行号、description 首行 REQ、check_items 为字符串、action 合规、steps 非空（task-map.md 各节 G6 回执） |
| executor 短任务模式 | 33 steps 全部独立 commit + `cw task report`；每步单文件/单符号（T3-R/T8-R 按此原则拆步，避开跨文件偏差） |
| reviewer 身份隔离 | T1-T7 各派独立 reviewer 实例（reviewer…reviewer-7）；T8/T8-R 由 reviewer-r8 独立注册（`reviewer-r8` / `reviewer-r8-inst` / `reviewer-r8-sess`），与 executor 身份不交叉 |
| verdict 入库 | 10 条 verdict 全部 `overall=pass`、`state=verdict-normalization/v1`（§1 表列 ID） |
| adjudicator 关单 | 每单 apply→close 双回执，close 回执含 `completed_assignments`；T8 双单 close 时间戳 1795993911 / 1795993924 |
| lease 清理 | 10 单最终 `status=released`，无 active lease（T8 原单 fencing_counter=3、整改单=2，均 released） |

---

## 4. 整改回路追溯（2 条，均闭合）

### 4.1 T3 整改回路（REQ-RG-02）

- **触发**：T3 评审 BLOCKED（loop=1）——🔴 `evict_idle` 锁序违反（`last_access`→`managers` 反向嵌套与 `get_or_create` 构成 AB-BA 死锁）+ 🟡 TOCTOU（候选判定与驱逐之间刚被 touch 的条目仍会被驱逐）
- **整改单**：`T-1795860336241-ffddc8e8`（4 steps，`8590c73`→`68aeb3e`→`1daa338`→`64dc1f2`）
- **修复方案**：删第 1 步 `managers` 交集判定（方案 b）+ 写锁内重验
- **复评**：同一评审官 loop=2 PASS（`V-87bc5ac78c8432f50c9d3384`）
- **原单收尾**：同一 PASS 结论补入原单（`V-5907e34d227337b4eb0e525d`），两单一起关单
- **治理要点**：T3-R 接线前必须先闭环（否则 T5 接线即踩 AB-BA 死锁挂住整个查询面）——T5 blocked-by 已追加本整改单

### 4.2 T8 整改回路（REQ-RG-05）

- **触发**：T8 评审 BLOCKED（loop=1，1🔴 4🟡 4💭，报告 `reviewer-r8-verdict-report.md` 162 行原文留存未改写）
  - 🔴1 AC-RG-05-1 零测试断言（全仓 `build_memory_pressure` 仅 1 处代码、0 处测试）
  - 🟡2 AC-RG-05-4 缺 `dispatch("health")` 层断言
  - 🟡3 降档公式无直接单测
  - 🟡4 `evictions_total` 只计 Pressure 路径
  - 💭5/6/7 注释过时 / cfg 未使用 / 日志二次采样；💭8 同步路径无 gate（裁决不修）
- **主理人裁决**：🟡4 采用**全量口径**（Normal 路径驱逐也计入，理由：AC 无 pressure-only 限定；观测面完整性；pressure-only 会在未进 Pressure 时读数恒 0 误导运维）
- **整改单**：`T-1795933493343-36f731cc`（5 steps，`53ad47c`→`a4f4576`→`fb212dc`→`1d279d9`→`04d4b22`）
- **复评**：同一评审官 loop=2 PASS（`V-99368022aa2d2580ee0891ff`），三条聚焦项（Gate 断言 / health RPC 四字段 / 降档+恢复数值）全落地
- **原单收尾**：PASS 结论补入原单（`V-a910a11a9cef129ddeec2d16`，clause_results 7 条全 pass），两单一起关单
- **executor 自报 3 处风险裁决**：①跨 crate 支撑 3 处 **接受**（AC-RG-05-4 结构性要求）②RSS 端到端替代 **部分接受**（并入 🔴1 补 Gate 断言）③Pressure 跳过 Normal 驱逐 **接受**

---

## 5. adjacent finding 最终归属（不静默丢失）

| 来源 | finding | 最终归属 | 状态 |
|---|---|---|---|
| T1 | 🟡#1 `mod.rs` 接线 +4 行（证据补记） | `dc528f4` 证据补记 + `6390f3c` 评审归档 | ✅ 已归档 |
| T2 | 🟡#1 SIGHUP 首启误报 | **链后候选**（未修，见 §8-1） | ⏳ 挂起 |
| T3 | 🔴 锁序 AB-BA + 🟡 TOCTOU | 整改单 `T-1795860336241-ffddc8e8` 闭环 | ✅ |
| T5 | suggestion O3 `approximate_bytes` ±20% 真实大库精度实测 | **链后候选**（见 §8-2） | ⏳ 挂起 |
| T7 | adjacent `[resources].build_parse_threads` 无生产消费方 | **T8 承接**：`resolve_parse_threads` P1-P4 落地 + `task-map.md` 裁决规则登记（`209c2b5`） | ✅ 已承接 |
| T8 | loop=1 1🔴4🟡4💭 | 整改单 `T-1795933493343-36f731cc` 闭环；💭8 裁决不修已登记 | ✅ |
| T8 | 💭8 `handle_build_graph_sync` 同步路径无 gate | **链后候选**（无生产调用方，见 §8-4） | ⏳ 登记 |

---

## 6. 门禁与红线核验（全链）

| 项 | 结论 | 依据 |
|---|---|---|
| 门禁拦截 | 0 次误拦 | 10 单均一次通过 G6；仅 T3/T8 因**实现缺陷**（非门禁）进整改回路 |
| Job Object | 0 实际调用 | T8/T8-R 红线扫描（卡面明确「不用 Job Object」） |
| `SetPriorityClass`（进程级） | 0 实际调用 | T7 评审实测：仅 `SetThreadPriority`（线程级） |
| T5/Normal 路径被 T8 侵入 | 否 | T8-R 红线扫描：`evict_idle`/预算驱逐循环体 0 改动，仅其后追加 `fetch_add` |
| 双副本同步（unix/windows） | 一致 | T5/T6/T7/T8 评审均实测同构 diff；T8-R 💭7 修复后双副本逐字同步 |
| 主仓源码被主理人改动 | 否 | 全程仅 planner/executor/reviewer/adjudicator 改代码；主理人只写本文档与 task-map 指针 |

---

## 7. 断链与偏差登记（如实标注，不补白）

1. **T8 卡面 description 无法原地追加**：daemon 现有 RPC 无 task-level description 更新接口；`contract_revise`/`contract_bootstrap`/`reconcile apply`/`handoff` 四条卡面写接口均需 adjudicator/reviewer lease + fencing counter + 完整身份，planner 无权借用（借用即违反 Phase 3 身份隔离）。**处置**：以 `task-map.md` §adjacent gap 承接登记（`209c2b5`）为权威可执行口径，三重保障（派工提示挂必答项 + 评审重点核验 + 本矩阵 §2「跨单必答项」单列），**未擅自改 DB**。
2. **planner 追加节曾漏提交**：task-map.md 30 行 T8 整改节在工作区滞留未提交，由 `b269e01` 补提交（路径限定，1 file / 30 insertions，无混入）。
3. **`8590c73` 混入并行会话文件**：T3-R step#1 提交除 `snapshot.rs` 外混入并行会话 4 个已 staged 文件。executor 如实登记未回滚；并行会话以 `37d00c7` 做归属说明，双侧闭环。**后续纪律**：`git commit -- <path>` 路径限定提交。
4. **T8-R `fb212dc` 的 changes-json `commit` 字段误写 `"HEAD"` 占位**：实际 `fb212dc`（result 文本「commit 见 git log」可追溯）。report 不可撤回重报，评审 loop=2 裁定 💭 级不阻断，如实登记。
5. **「resources_rc」测试过滤不存在**：主理人派工口径误差（全仓 grep 无匹配）。executor 按最贴近语义跑 `snapshot::tests`（24 passed）并在证据登记，评审确认接受。
6. **T3-R 无独立证据 md**：`evidence/T-1795860336241-ffddc8e8/` 仅含 `reviewer-view-manifest-t3r-loop2.txt`，无 `t3r-evidence.md`。整改证据散在 `64dc1f2` 提交说明与 `snapshot.rs` 测试体内。**不视为断链**（verdict + 提交链 + 测试均齐），但证据聚合度弱于其他单，如实标注。
7. **评审官 daemon 重启**：T8 评审期间 daemon 曾停止（manifest stale），reviewer-r8 拉起 `runtime/current/cw-daemon.exe` 完成 lease/verdict 入库；最终 lease 状态均已 released，未留脏状态。
8. **多轮会话中断**：本轮交付跨多次平台中断（含 `HISTORY_LOAD_FAILED`，客户端侧历史文件加载异常）。所有治理状态持久化于 daemon DB / git / evidence，中断未造成任何步骤丢失或重复关单——但**数次执行需要断点唤醒**，属交付过程噪声，不影响结论。

---

## 8. 链后候选（非阻塞，均已登记待排期）

| # | 项 | 来源 | 说明 |
|---|---|---|---|
| 1 | SIGHUP 首启误报修正 | T2 评审 🟡#1 | 首启时 SIGHUP 处理的误报路径 |
| 2 | O3 `approximate_bytes` ±20% 真实大库精度实测 | T5 评审 suggestion | 当前校准基于中小库；大库精度未实测 |
| 3 | Linux 平台编译与运行验证 | T1/T7/T8 多单提及 | `current_rss_bytes` Linux `/proc` 分支、`setpriority` Linux 分支均未实机验证（Windows 已实测） |
| 4 | `handle_build_graph_sync` 同步路径补 gate | T8 💭8（裁决不修） | 无生产调用方（CLI 直连/测试用）；若未来 CLI 直连需软限，另行立单 |
| 5 | RSS 真实驱动 EnterPressure 端到端集成测试 | T8 loop=1 风险 2 | 进程内存不可控；当前用「直接 tick governor + 同源 gate/override 置位断言」替代，状态机迟滞序列 + gate 错误码链路均有回归锁 |
| 6 | `evictions_total` 跨进程聚合 | T8-R 遗留 | 现为进程内 `AtomicU64`，重启归零；定位为观测面而非审计口径，如需跨进程聚合另立单 |

---

## 9. 评审轮次与整改映射（SOP Phase 6 强制两行）

**评审轮次**：

- **T3（REQ-RG-02）**：`loop_count=2`。loop=1 BLOCKED（F1 🔴 锁序 AB-BA / F2 🟡 TOCTOU，`SnapshotCache::evict_idle`）→ 整改单 `T-1795860336241-ffddc8e8`（4 steps）→ loop=2 PASS `V-87bc5ac78c8432f50c9d3384`；PASS 结论补录原单 `V-5907e34d227337b4eb0e525d`，两单同关。
- **T8（REQ-RG-05）**：`loop_count=2`。loop=1 BLOCKED（1🔴 4🟡 4💭，报告 `evidence/T-1795833067655-097fc648/reviewer-r8-verdict-report.md` 原文留存）→ 整改单 `T-1795933493343-36f731cc`（5 steps）→ loop=2 PASS `V-99368022aa2d2580ee0891ff`；PASS 结论补录原单 `V-a910a11a9cef129ddeec2d16`（clause_results 7 条全 pass），两单同关。
- **T1/T2/T4/T5/T6/T7**：`loop_count=1`，首轮 PASS，无整改回路。

**整改映射**：

| finding（轮次#序号） | 原 task_id | 整改 step_id（commit） | 复评结论 |
|---|---|---|---|
| T3-loop1#F1（🔴 锁序 AB-BA） | `T-1795832915536-9e838eec` | T3-R step#1（`8590c73`，方案 b：删 `managers` 交集判定，只持 `last_access` 单锁） | loop=2 PASS（同一评审官） |
| T3-loop1#F2（🟡 TOCTOU） | 同上（与 F1 同文件同函数合并） | T3-R step#2（`68aeb3e`，写锁内重验空闲超限） | loop=2 PASS |
| T3-loop1#F1/F2 附带（并发回归锁） | 同上 | T3-R step#3（`1daa338`，双线程 evict_idle×get_or_create 冒烟 + TOCTOU 单测） | loop=2 PASS |
| T3-loop1#F1 附带（证据表述） | 同上 | T3-R step#4（`64dc1f2`，t3-evidence.md L42 表述修正） | loop=2 PASS |
| T8-loop1#🔴1（AC-RG-05-1 Gate 零断言） | `T-1795833067655-097fc648` | T8-R step#0（`53ad47c`，`test_async_gate_closed_rejects_build_with_memory_pressure_code`：err.code + flights 未登记 + 复位放行） | loop=2 PASS（同一评审官 reviewer-r8） |
| T8-loop1#🟡2（health RPC 四字段缺位） | 同上 | T8-R step#1（`a4f4576`，`dispatch("health")` 层断言） | loop=2 PASS |
| T8-loop1#🟡3（降档公式无直接单测） | 同上 | T8-R step#2（`fb212dc`，`pressure_reduced_worker_count_for` 纯函数数值断言）+ step#3②（`1d279d9`，ExitPressure baseline_workers 恢复断言） | loop=2 PASS（一条 finding 拆两步，卡面已注对应关系） |
| T8-loop1#🟡4（evictions_total 只计 Pressure；裁全量口径） | 同上 | T8-R step#3①（`1d279d9`，Normal idle+budget 驱逐累加同一 AtomicU64） | loop=2 PASS |
| T8-loop1#💭5/6/7（注释/cfg/日志二次采样） | 同上 | T8-R step#3③④⑤（`1d279d9`，顺带修） | loop=2 PASS |
| T8-loop1#💭8（同步路径无 gate） | 同上 | **不修**（评审裁决：无生产调用方），登记于 §5 / §8-4 | 裁决关闭 |

---

## 10. 收口结论

- **8 单主链 + 2 整改单全部 closed / completed**，33 steps 全 done，10 条 verdict 全 pass，0 active lease。
- **21 条 AC 全部有承载任务与自动化证据**，无遗漏、无空挂（§2 逐条列测试名与文件行 + Phase 4 证据路径）。
- **Phase 4 独立验收取证完成**（tester 纪有据）：21 份八段证据 + 20 份 junit 原件 + 执行摘要 + test-plan；20 条自动化 AC 全部 rc=0、collected==required、六条件全 PASS，RG-03-3 人工审阅 PASS；覆盖缺口 6 项如实登记于 test-plan.md。
- **2 条整改回路（T3-R / T8-R）均闭合**，loop=1 的 BLOCKED findings 全部逐条关闭，findings 原文未改写未删除；评审轮次与整改映射见 §9（SOP 强制两行）。
- **1 条跨单 adjacent gap（T7→T8 build_parse_threads 消费方）已承接落地**，P1-P4 裁决规则固化于 task-map 并在本矩阵单列核验。
- **6 项链后候选已登记**（§8），均为非阻塞观测/平台覆盖类，不构成 REQ 交付缺口。
- **8 项断链与偏差已如实登记**（§7），无隐藏、无补白。
