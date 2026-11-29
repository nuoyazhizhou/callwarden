# daemon 资源治理面 — 任务图与建单回执（R4）

- **feature**: daemon-resource-governance
- **阶段**: R4（建单回执；唯一 REQ↔卡片↔task_id 映射表）
- **设计基线**: `02f761a`（.design/daemon-resource-governance/ 六工件基线提交，2026-11-28）
- **建单时间**: 2026-11-28 10:27-10:31 +0800
- **workspace 配对**: workspace_id=1 / instance=4baea3ff12c2ea5c（identity_policy=legacy_identity_v1，daemon 回执为准）
- **建单通道**: `cw task create` CLI（daemon PID 28728 存活；MCP task_create 对 steps 数组有序列化问题，沿用 preq §13 先例走 CLI 直连）

## 批次与任务表（8 张，23 steps）

| # | task_id | REQ | 卡片（符号锚定 title） | steps | blocked-by | 批次 |
|---|---|---|---|---|---|---|
| T1 | `T-1795832874419-0bc0dac8` | REQ-RG-01 | `rust_ext/src/daemon/resources.rs:ResourceConfig implement 环境侦测与 daemon.toml [resources] 配置解析模块` | 4 | 无（根任务） | 1 |
| T2 | `T-1795832914331-56a90368` | REQ-RG-01 | `rust_ext/src/bin/cw_daemon.rs:main implement 启动接线资源侦测写回 [resources] 与恢复日志` | 3 | T1 | 2 |
| T3 | `T-1795832915536-9e838eec` | REQ-RG-02 | `rust_ext/src/snapshot.rs:SnapshotCache implement 真实 LRU 空闲驱逐与字节预算` | 3 | 无 | 1 |
| T4 | `T-1795832951726-0b99c5fc` | REQ-RG-02 | `rust_ext/src/daemon/snapshot_state.rs:get_store_or_load implement 查询路径冷加载自愈` | 3 | T3 | 2 |
| T5 | `T-1795832992065-7000fb9c` | REQ-RG-02 | `rust_ext/src/bin/cw_daemon.rs:main implement resource tick 空闲驱逐与字节预算驱逐` | 2 | T2 T3 | 3 |
| T6 | `T-1795832952572-3e03e5f4` | REQ-RG-03 | `rust_ext/src/bin/cw_daemon.rs:recover_all_workspaces_with_snapshot audit 启动加载路径盘点证据与回归锁` | 2 | 无 | 1 |
| T7 | `T-1795832993019-a8df41f8` | REQ-RG-04 | `rust_ext/src/daemon/fs_handlers.rs:run_build_graph implement build 线程低优先级注入` | 2 | T1 | 2 |
| T8 | `T-1795833067655-097fc648` | REQ-RG-05 | `rust_ext/src/daemon/resources.rs:MemoryGovernor implement 内存软限状态机与 build gate 联动` | 4 | T1 T5 | 4 |

建议认领顺序：**批次1**（T1/T3/T6 并行）→ **批次2**（T2/T4/T7 并行）→ **批次3**（T5）→ **批次4**（T8）。

> `blocked-by:` 仅为 description 文本约定，daemon 不强制；派工时须按上表批次显式确认前置单已闭环。同文件冲突提示：T2/T5/T8 都动 `cw_daemon.rs` 主循环区域（已按批次串行）；T4 动 `snapshot_state.rs` 大范围调用点切换，与 T3（snapshot.rs）不同文件可并行。

## REQ ↔ AC ↔ 任务覆盖

| REQ | AC（ac-map.md） | 任务 |
|---|---|---|
| REQ-RG-01 | AC-RG-01-1 ~ 01-5 | T1, T2 |
| REQ-RG-02 | AC-RG-02-1 ~ 02-6 | T3, T4, T5 |
| REQ-RG-03 | AC-RG-03-1 ~ 03-3 | T6 |
| REQ-RG-04 | AC-RG-04-1 ~ 04-2 | T7 |
| REQ-RG-05 | AC-RG-05-1 ~ 05-5 | T8 |

21 条 AC 全部有承载任务与自动化证据方式，无遗漏。

## 建单回执核验（G6）

- [x] title 全部符号锚定、无行号
- [x] description 首行全部 REQ-RG-xx（无 REQ-GAP 需求：5 个 REQ 均有 formal 编号）
- [x] check_items 全部为**字符串**（T1 经 task_status RPC 抽检确认：4 个 step 的 check_items 均为可读字符串，非转义 JSON 数组）
- [x] steps 全部非空（2-4 步/单，短任务模式：每步可独立 commit+report）
- [x] action 只用 implement/fix/test/audit（本批 15 implement + 2 test + 2 audit + 4 implement=23 steps 无保留值）
- [x] 三角色合同自动注入（executor/reviewer/adjudicator，A' 模板）
- [x] workspace 配对 + capture/binding/assignment 回执齐全（T1 抽检：tb-/wc-/A- 三 id 在案）
- [x] 治理状态 READY（next_action=claim_current_step，executor 可直接领取）

## 交接包清单

`.design/daemon-resource-governance/`：`requirements-brief.md` + `ac-map.md` + `mindmap.md` + `flowchart.md` + `symbol-anchor.md` + `contracts.md` + `task-map.md`（本文件）+ `payloads/t{1..8}-steps.json`（建单 payload 存档）。

executor 用自身注册身份领取，身份不跨会话借用；评审/执行身份隔离预判留给 Phase 3（主理人治理约束）。

## 未决项回执（详见 contracts.md §2.4）

- O1（assumption，映射表数值）——不阻塞建卡结构，T1 常量可调
- O2（assumption，磁盘侦测 fail-soft）——T1 容错分支覆盖
- O3（open，approximate_bytes 口径 ±20%）——T3 实现时校准
- O4（open，[resources] 写回竞态）——T2 临时文件+rename+存在即跳过
- O5（open，IO 优先级）——v1 范围已收敛，无阻塞
- O6（open，history 自动 GC）——v1 明确不动（T5 只驱逐 current）
- O7（confirmed）——配置落点/驱逐粒度/软限动作/低优先级默认

---

# 整改回路追加（BLOCKED，loop_count=1）— 2026-11-28 planner（蓝图远）

> 本节为**追加**记录，上方 §批次与任务表/§REQ↔AC↔任务覆盖/§建单回执核验/§交接包清单/§未决项回执（原 1–64 行）保持原样，不覆盖、不重排。
> **评审对象**：T3 原单 `T-1795832915536-9e838eec`（REQ-RG-02，SnapshotCache 真 LRU）独立评审结论 **BLOCKED**（1 🔴 / 1 🟡 / 4 💭），loop_count=1，findings 由主理人原文转交。
> **REQ 首行**：沿用原单 `REQ-RG-02`。
> **scope 冻结**（主理人指定）：evict_idle 锁序（评审建议方案 b）+ 并发冒烟测试 + TOCTOU 重验（🟡 同批顺手修）+ 证据行修正；不得扩大到其他符号。

## 整改单（1 张，4 steps）

| finding | 处置 | 优先级 | action | title（符号锚定，无行号） | 落库 task_id |
|---|---|---|---|---|---|
| F1（🔴 锁序 AB-BA） | 建单 | 🔴 | fix | `rust_ext/src/snapshot.rs:SnapshotCache.evict_idle fix 锁序 AB-BA 死锁与候选驱逐 TOCTOU 重验` | `T-1795860336241-ffddc8e8` |
| F2（🟡 TOCTOU） | 建单（与 F1 **同文件同函数合并**） | 🟡 | fix | 同上（并入 F1 单） | `T-1795860336241-ffddc8e8` |

- **合并关系**：F1 与 F2 均指向 `SnapshotCache::evict_idle` 同一函数的候选判定/驱逐两步语义，同根因（第 1 步与第 2 步的锁与重验边界），按「同文件同根因可合并」规则并入一张单；F1 修锁序（方案 b：第 1 步删 managers 交集判定，只持 last_access 单锁）、F2 修 TOCTOU（第 2 步 remove 前重验空闲超限），steps 内分步独立可 commit。
- **证据行修正**：🔴 finding 附带证据完整性问题（`evidence/T-1795832915536-9e838eec/t3-evidence.md:42`「evict_idle 的并发正确性由锁序约定保证」与代码事实不符）——作为第 4 步 fix 并入本单（非符号扩围，属 finding 原文指出的闭环项）。
- **steps**（4 步，短任务模式）：①fix F1 锁序（方案 b）②fix F2 TOCTOU 重验 ③test 并发冒烟（双线程 evict_idle×get_or_create 1-2s 不挂）+TOCTOU 单测 ④fix 证据文档 L42 表述。
- **依赖约束**：本单无前置（原单已交付 evict_idle，本单在其上修复）；**T5（`T-1795832992065-7000fb9c`，resource tick）接线前必须先闭环本单**——findings 指出 evict_idle 当前无生产调用方，T5 接线即踩 AB-BA 死锁，死锁挂住整个查询面。T5 的 blocked-by 在原批次表（T2 T3）基础上追加本整改单。
- provenance：`finding=F1,F2 / loop=1 / verdict=BLOCKED / source_task=T-1795832915536-9e838eec / 转交=team-lead（findings 原文一字不改并入 description）`。
- G6 核验：title 符号锚定无行号；description 首行 REQ-RG-02；check_items 字符串；action=fix；steps 非空；workspace 配对 1/4baea3ff12c2ea5c（legacy_identity_v1）。

---

# adjacent gap 承接登记（T7 → T8）— 2026-11-28 planner（蓝图远）

> 本节为**追加**记录，上方所有历史节（含 §整改回路追加）保持原样，不覆盖、不重排。
> **来源**：T7（`T-1795832993019-a8df41f8`，REQ-RG-04 build 降优先级）评审 **PASS**，但留 1 条 🟡 adjacent finding；裁决官在 T7 关单回执中明确要求「不静默忽略、确保 T8 建卡承接」。findings 原文由主理人转交，一字不改。
> **承接目标**：T8（`T-1795833067655-097fc648`，REQ-RG-05，MemoryGovernor）。T8 当前 open / queued / 0-of-4 pending，尚未派工，承接须在派工前完成。

## adjacent finding 原文（一字不改）

`[resources].build_parse_threads` 无生产消费方——BuildPipelineConfig::load 只读顶层/[build] 的 build_parse_threads（build_journal.rs L343-358），T2 写入的 [resources].build_parse_threads 确无生产消费方，档位映射对 build worker 长期不生效。
gap 归属 T8，不越 T7 scope 硬接线。三条理由：
①跨段优先级未定义（用户显式 [build]=8 vs 档位 [resources]=2 冲突时谁优先无规则，T1 explicit_keys 只保护 [resources] 段内部，硬覆盖会破坏显式优先）
②C5 worker 降档公式的 override 属 T8 MemoryGovernor，worker 数治理整体 T8 scope
③T7 派工约束「只注入优先级调用，不改 build 业务逻辑」
建议 T8 在 C5 接线点统一裁决：**[build] 显式 > [resources] 显式 > 档位 > 默认**。

## 裁决规则与验收口径（T8 AC-RG-05-2 补充，权威来源=本文件）

| 层级 | 来源 | 优先级 | 判定归属 |
|---|---|---|---|
| P1 最高 | `[build].build_parse_threads`（用户显式，BuildPipelineConfig 现有语义） | 显式，神圣不可覆盖 | `build_journal.rs:BuildPipelineConfig::from_toml_str`（现状，不改） |
| P2 | `[resources].build_parse_threads`（用户显式，T2 write-once 写入） | 显式，仅当 P1 缺失时生效 | `resources.rs:load_resource_config` 的 `explicit_keys`（T1 已实现） |
| P3 | 档位映射值（`detect_host_profile → apply_profile`，16GB→2 / 32GB→4） | 前两层均缺失时生效 | `resources.rs:apply_profile`（T1 已实现） |
| P4 兜底 | 内置默认 4 | 上述全缺失 | `BuildPipelineConfig::default`（现状） |
| 运行时降档 | MemoryGovernor Pressure 的 `AtomicUsize` override | **仅运行时覆盖，不改配置文件**；退出 Pressure 即清除 | T8 C5 / `fs_handlers.rs:run_build_graph` 的 `n_workers` 计算点 |

**消费接线验收要点**（作为 T8 AC-RG-05-2 的必要补充，executor 在 T8 step#2「BuildFlights worker 降档」须一并满足）：
1. `run_build_graph` 的 `n_workers` 计算点须读取统一裁决后的基础值（P1>P2>P3>P4），再叠加 MemoryGovernor override（`override.unwrap_or(裁决值).min(available_parallelism).max(1)`）；
2. 用户显式 `[build]=8` 与档位 `[resources]=2` 冲突时，裁决结果必须为 8（P1 胜出），不得被档位映射或 write-once 写回覆盖；
3. `[build]` 缺失、`[resources]` 显式=6、档位=2 时裁决为 6（P2 胜出）；两层显式均缺失时走档位（P3）；
4. 运行时 Pressure 降档仅作用于内存中的 override，不写回 daemon.toml（显式值持久化神圣）；
5. 补单测覆盖 4 层优先级组合 + override 叠加 + 退出 Pressure 后恢复裁决值。

**承接判定**：**计划缺陷 vs 实现缺陷** —— 本 gap 属**计划缺陷**：R3 `contracts.md` C5 worker 降档公式只写了 `override.unwrap_or(cfg.parse_threads)`，未定义 `[build]`/`[resources]`/档位的跨段优先级，导致 T2 写入的 `[resources].build_parse_threads` 在 T8 原步骤中无消费方。修正口径为本登记表的 P1>P2>P3>P4 + 运行时 override。**不改计划工件本身**（C5 契约正文保持冻结），以本登记表作为 T8 执行补充口径；executor 派工时须同时读 contracts.md C5 与本登记表。

## 卡面正式追加状态（权限约束，需主理人裁决）

- T8 description 原地追加尝试：daemon 现有 RPC 中**无** task-level description 更新接口（`UPDATE tasks` 仅覆盖 status；`task.create` 仅 INSERT）。
- `task.contract_revise` / `task.contract_bootstrap` / `task.reconcile apply` / `task.handoff` 四条 daemon 正式卡面写接口**全部**要求 adjudicator/reviewer 的 lease token + fencing counter + 完整身份；planner 身份无此凭证，借用违反 Phase 3 身份隔离治理约束。
- `task.contract_set` 权限判据虽为 creator/owner_key（T8 creator = `S-1-5-21-1583625257-826939952-3615027596-1001`，当前 peer owner_key 相同），但它改的是 **role contract 的 acceptance_checks**，非 description，且会永久替换合同结构——不是恰当的"描述追加"路径，未擅自调用。
- **本轮已完成**：本登记表 append-only 固化裁决规则与验收口径（executor 派工必读，等价于卡面补充口径的权威来源）；**未擅自改 DB**。
- **待主理人裁决**：若必须在 daemon 卡面 description 字段原地追加文本，需由持 adjudicator/reviewer lease 的角色执行 `task.contract_revise`（revision 1→2，envelope 含本登记表口径引用），或授权 planner 以显式身份路径执行。在授权前，本登记表即为 T8 承接 gap 的权威可执行口径，不得静默忽略。

---

# 整改回路追加（BLOCKED，loop_count=1）— 2026-11-29 planner-r8（蓝图远）

> 本节为**追加**记录，上方所有历史节（§批次与任务表/§REQ↔AC↔任务覆盖/§建单回执核验/§交接包清单/§未决项回执/§T3 整改回路/§adjacent gap 承接登记）保持原样，不覆盖、不重排。
> **评审对象**：T8 原单 `T-1795833067655-097fc648`（REQ-RG-05，MemoryGovernor 内存软限状态机与 build gate 联动）独立评审（reviewer-r8）结论 **BLOCKED**（1 🔴 / 4 🟡 / 4 💭），loop_count=1，findings 由主理人原文转交（一字不改并入卡面 description）。原单 4/4 steps done、review_pending；verdict 入库由主理人统一安排。
> **REQ 首行**：沿用原单 `REQ-RG-05`。
> **scope 冻结**（主理人指定）：🔴1 Gate 拒新 build 集成测试 + 🟡2 health RPC dispatch 层四字段断言 + 🟡3 降档/恢复显式数值断言 + 🟡4 evictions_total 全量口径（主理人已裁）+ 💭5/6/7 顺带清理 + 证据落盘；💭8 不修仅登记；不得扩大到其他符号。

## 整改单（1 张，5 steps）

| finding | 处置 | 优先级 | action | 落库 task_id |
|---|---|---|---|---|
| 🔴1（AC-RG-05-1 build 返回错误码零断言） | 建单 → step#0 | 🔴 | test | `T-1795933493343-36f731cc` |
| 🟡2（AC-RG-05-4 RPC 测试断言缺位） | 建单 → step#1 | 🟡 | test | `T-1795933493343-36f731cc` |
| 🟡3（降档公式无直接单测） | 建单 → step#2（公式数值断言）+ step#3②（ExitPressure 恢复数值断言） | 🟡 | test / fix | `T-1795933493343-36f731cc` |
| 🟡4（evictions_total 只计 Pressure 路径；主理人已裁全量口径） | 建单 → step#3① | 🟡 | fix | `T-1795933493343-36f731cc` |
| 💭5/6/7（注释过时 / cfg 未使用 / 日志二次采样） | 建单 → step#3③④⑤（顺带修） | 💭 | fix | `T-1795933493343-36f731cc` |
| 💭8（同步路径无 gate） | 不修，卡面登记（评审已裁） | 💭 | — | — |

- **title**：`rust_ext/src/daemon/fs_handlers.rs:handle_build_graph_async fix build_memory_pressure gate 断言缺失与 T8 验收证据面（health RPC/降档/evictions_total 全量口径）`（符号锚定，无行号）。
- **steps**（5 步，短任务模式，每步单文件单符号可独立 commit）：①test fs_handlers.rs/handle_build_graph_async——Gate 拒新 build 集成测试（err.code==build_memory_pressure + flights 未登记 + 复位 gate，复用 test_async_db_unconfigured_no_flight_leak fixture）②test snapshot_state.rs/handle_health——dispatch("health") 层 resources 四字段断言 ③test fs_handlers.rs/pressure_reduced_worker_count——抽可注入纯函数 + base=8→4/3→1/2→1 数值断言 ④fix cw_daemon.rs/run_resource_tick_normal——🟡4 全量口径（Normal idle+budget 驱逐累加同一 AtomicU64）+ 🟡3 恢复数值断言 + 💭5 注释 + 💭6 cfg 清理 + 💭7 日志复用 tick 同一采样 ⑤fix evidence/T-1795833067655-097fc648/t8-remediation-evidence.md——证据落盘。
- **合并/拆分关系**：🟡3 一条 finding 拆两步（公式断言在 fs_handlers.rs、恢复断言在 cw_daemon.rs bin 测试，按「每步单文件单符号」原则分置 step#2/step#3②，卡面已注明对应关系）；🟡4 与 💭5/6/7 同文件（cw_daemon.rs）合并 step#3；未合并跨文件 step，规避 T8 原单 step#3「跨 crate 支撑超卡面单文件」类偏差登记。
- **锚定勘误（planner 按代码实证标注，findings 原文保持一字不改）**：①💭6 转文标注 fs_handlers.rs:2839 系笔误（该处为 gate 错误码字符串字面量，无 cfg 参数）；cfg 未使用参数实际位于 cw_daemon.rs `run_resource_tick_pressure` 的 `let _ = cfg;`（评审报告原文即此），step#3④ 按代码实证锚定。②💭7 转文标注 cw_daemon.rs:374-377 与实际二次采样点有偏；实际为双副本主循环 format_pressure_log 调用处（L1611/L3796 附近）重新 `current_rss_bytes()`，step#3⑤ 按代码实证锚定。
- **loop=2 复评**：同一评审官（reviewer-r8），聚焦三件事——Gate 断言、health RPC 层四字段断言、降档+恢复显式数值断言（对应 step#0 / step#1 / step#2+step#3②），已写进卡面 description。
- **依赖约束**：本单无前置（原单 T8 已交付，本单在其上补验收证据面与计数口径）；原单 T8 review_pending，verdict 入库由主理人统一安排，本单不依赖其入库时序。
- provenance：`finding=🔴1,🟡2,🟡3,🟡4 / loop=1 / verdict=BLOCKED / source_task=T-1795833067655-097fc648 / 转交=team-lead（findings 原文一字不改并入 description）`。
- **建单通道**：`cw task create` CLI（沿用本文件头部记录的先例：MCP task_create 对 steps 数组有序列化问题，走 CLI 直连；payload 存档 `payloads/t8-remediation-steps.json` + `payloads/t8-remediation-desc.txt`）。
- G6 核验（daemon 回读确认）：title 符号锚定无行号；description 首行 REQ-RG-05；check_items 全部为可读字符串（5 step 抽检，非转义 JSON 数组）；action 只用 test×3 + fix×2（无 fix_defect 等保留值）；steps 非空；三角色合同自动注入（A' 模板）；workspace 配对 1/4baea3ff12c2ea5c（legacy_identity_v1），binding tb-T-1795933493343-36f731cc-4baea3ff12c2ea5c / capture wc-4baea3ff12c2ea5c-927069004 / assignment A-7b36326b449b36292fabea5e；治理状态 READY（next_action=claim_current_step，executor 可直接领取）。

---

# Phase 6 交付收口 — 2026-11-30 主理人钟守一

> 本节为**追加**记录，上方所有历史节保持原样，不覆盖、不重排。
> **收口对象**：daemon 资源治理面 8 单主链 + 2 整改单（33 steps）。

- **全链终态**：10 单全部 `lifecycle_status=closed` / `workflow_status=completed`（`cw task governance-projection` 逐单复核）。
- **verdict 清单（10 条全 pass）**：T1 `V-dad98ff9ec4a776b142b9c38` / T2 `V-79478d602033bf77f16f66e1` / T3 `V-5907e34d227337b4eb0e525d` / T3-R `V-87bc5ac78c8432f50c9d3384` / T4 `V-2f78174344fdf2b129a2e36a` / T5 `V-5d8f9bd2ef5f155453db2b7b` / T6 `V-5aaecac7a9c856fc803dd4ac` / T7 `V-f07e4129aedd8bbf836bd221` / T8 `V-a910a11a9cef129ddeec2d16` / T8-R `V-99368022aa2d2580ee0891ff`。
- **追溯矩阵**：`.design/daemon-resource-governance/phase6-traceability-matrix.md`（REQ→卡片→task_id→AC→evidence→终态逐条；21 条 AC 全列测试名与文件行；含 2 条整改回路、adjacent 归属、6 项链后候选、8 项断链偏差登记）。
- **本文件定位不变**：仍为 REQ↔卡片↔task_id 的**唯一映射表**；Phase 6 的 AC→evidence→终态追溯以矩阵文档为准，本文件不重复承载。
