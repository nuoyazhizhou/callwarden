# Reviewer Verdict R1 — T-1795466935294-3433ca6c（receipts 审计）

- dispatch_id: DSP-REV-T1795466935294-R1-20261201
- 评审版本（snapshot 派生）：`1cca6aa` + `9496098`（HEAD 漂移评估锚定 `4dec942` 时的 HEAD）
- 合同：TC-T-1795466935294-3433ca6c rev=1 sha256:ed3769f1788c21b5fa91e66e4663f60a701e28408232cf8db8950df025109e5f
- 角色合同：rcl-...-reviewer rev=1 sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b
- 身份：callwarden-alm-reviewer-t1795466935294-r1 / inst-reviewer-t1795466935294-r1-a44eb6a4 / sess-reviewer-t1795466935294-r1-60d2a942（与 executor 完全独立，全新注册）
- 投影复核：review/review_pending、READY/REVIEW/reviewer、blocking_reasons=[]、无 blocking_conditions（2026-12-01 实测）
- verdict step：assignment A-6e3024d690f4feaec88750fe → S-1795466935297-34640f10（step#2 补测试）

## 结论：PASS（无 🔴；🟡×4、💭×2，全部列明）

## AC 核销表

| AC | 要求 | 核销结果 | 证据 |
| --- | --- | --- | --- |
| AC1 三出口回执 | 成功/失败/超时转后台各落 1 条可验证回执，字段齐全 | ✅ 实现 + 🟡读面缺口另列 | 9496098 fs_handlers.rs：后台统一出口 `flights_bg.finish(..., append_build_receipt)`（成功/失败/超时转后台三路径共享）；E5 spawn 失败补写失败回执；字段 build_seq/root/scanned/inserted/unchanged/deleted/elapsed_ms/ok/error/message/completed_at 全落 detail_json.kind=build_receipt。单测 test_build_receipt_success_fields_and_chain / test_build_receipt_failure_error_and_deny 实测通过 |
| AC2 链完整性 | 复用 audit_verify_chain，不另起链 | ✅ | append_build_receipt → append_write_audit → sign_audit_chain 单一挂链入口 + audit_record_id 回填（fs_handlers.rs 3837-3975 区段）；测试断言 audit_chain 与 write_audit_events 一一对应、verify_audit_chain broken_count=0 verified_count=1；Rust 审计回归 16 绿 |
| AC3 查询读面 | 按 workspace+时间范围查回执，复用既有审计查询，不新增 MCP 工具 | 🟡 部分满足 | 未新增 MCP 工具 ✅；回执落 write_audit_events（含 workspace_id + recorded_at，可按 workspace+时间过滤）；但全仓无任何既有生产读面覆盖该表（mcp.audit_log.query 只读 audit_log 表，audit_log.py:328 同）；U-03 capability gap 已在 commit 留痕；幂等读仅由单测 raw SQL（test_build_receipt_query_idempotent）证明。详见 🟡-1 |
| 验收：成功/失败各 1 条审计记录 | | ✅ | 两条单测 + HEAD 语义存活抽查 |
| 验收：重复读幂等 | | ✅ | test_build_receipt_query_idempotent 实测通过 |
| 验收：既有审计测试不回归 | | ✅ | cargo --lib audit 16 passed；tests/test_remote_write_governance.py 21 passed 2 skipped |

## 独立复跑结果（canonical 根 C:/git_work/callwarden，2026-12-01 实测）

1. `cargo test --manifest-path rust_ext/Cargo.toml --lib build_flight` → **7 passed; 0 failed**（含 finish 幂等单回执、无登记不落回执、审计错误上抛）
2. `cargo test --manifest-path rust_ext/Cargo.toml --lib build_receipt` → **4 passed; 0 failed**（成功字段+链、失败 error+deny、workspace+时间幂等读、审计失败 SAVEPOINT 无半成品）
3. `C:/Python314/python.exe -m pytest -q tests/test_build_graph_async_client.py` → **4 passed in 2.24s**（断言本体已读：seq 对账、失败透传、超时报 build_timeout、env 解析回退，均真实有效）
4. 回归：`cargo test --lib audit` → 16 passed；`pytest tests/test_remote_write_governance.py` → 21 passed, 2 skipped

## HEAD 漂移评估（9496098..HEAD）

`git log 9496098..HEAD -- build_flight.rs fs_handlers.rs` 显示 15 个后续提交（f595dac 子卡 fail-fast、T7 低优先级线程、T8 内存 gate、REQ-07 perf、Step1 等待移出锁等）。HEAD 抽查（fs_handlers.rs 2787-2985）确认：

- **三出口回执语义完整存活**：后台统一 finish→append_build_receipt 出口原样保留（行 2920-2934）；
- 子卡 T-1795513761767（f595dac + CARD-R1 step0/step1）：db 未配置/open 提前到 flights.begin 之前，open 失败出口"begin 前失败不占单飞、无需回执（无可审计构建发生）"——9496098 引入的单飞泄漏已闭环，本评审引用子卡闭环，不重复要求；
- E5 哨兵（workspace 行映射失败）跳过回执、不落 db_workspace_id=0 哨兵行——降级口径一致、注释归属明确（CARD-R1 step1）；
- 内存 gate / 线程优先级为后续卡新增语义，不在本卡评审范围。

## 家族闭环引用

- 单飞泄漏（9496098 中 open 失败 → finish 不触发 → 登记+seq 泄漏且无回执）：经子卡 **T-1795513761922 / T-1795513761767 / T-1795492756996** 整改链闭环；f595dac 方案② fail-fast 结构性消除。本轮不再列为阻塞项，仅在覆盖矩阵标注历史路径。
- 孪生口径：`1cca6aa` 与 `e5ae0b9`（归属 T-1795507699058 根修卡）孪生同源——build_flight.rs blob 完全一致（bf2f19a）；fs_handlers.rs 差异仅 Step1「等待移出全局锁」零超时增量（e5ae0b9 含、1cca6aa 不含）。e5ae0b9 内容不重复评审。

## 覆盖矩阵

| 改动点 | 调用方 | 测试覆盖 | 缺口 |
| --- | --- | --- | --- |
| BuildFlights::finish(on_complete) | 后台线程统一出口 + E5 主线程补写 | 单测 3 条（单回执幂等/ghost 不触发/错误上抛） | 真库真 daemon 端到端回执落库无集成测试 |
| append_build_receipt | finish 回调 + E5 | 单测 4 条（字段/链/deny/幂等读/fail-closed） | open 失败出口（9496098 泄漏，子卡闭环）；workspace 行映射失败跳回执（HEAD E5 哨兵）无专门测试 |
| 超时转后台（accepted=true） | Python 工具层 _poll_build_result | pytest 4 条（mock lastBuild） | accepted→后台跑完→回执落库的端到端真库链路未验证 |
| 审计链 | sign_audit_chain / verify_audit_chain | 单测一一对应 + 16 审计回归 | build_receipt 与其他写审计事件混链、密钥轮换场景未专项验证 |
| AC3 读面 | 无生产读面 | 单测 raw SQL 幂等 | 生产读面缺失（🟡-1） |

## Findings（分级）

- 🟡-1 【owner_route=planner｜scope=adjacent_defect｜introduced_by_change=false】**AC3 生产读面缺失 + AC1 表名字面偏差**——位置：fs_handlers.rs append_build_receipt / server/audit_log.py:328 / audit_log_handlers.rs。事实：合同 AC1 字面写"写审计回执到 audit_log"，实现借壳 write_audit_events.event_type=commit（U-01，为满足 AC2 链完整性，audit_log 表无哈希链，二者不可兼得）；AC3 要求"复用既有审计查询"，但 mcp.audit_log.query 只读 audit_log 表，write_audit_events 无任何既有生产读面，实现仅以 U-03 capability gap 留痕，幂等读仅单测 raw SQL 证明。AC 集内部张力（audit_log vs 链 vs 既有查询）属合同措辞缺陷。修好条件：Planner 修订 AC 措辞（回执存储口径改为 write_audit_events.detail_json.kind=build_receipt）并登记后续卡补一个受支持的 workspace+时间读面（扩展现有审计查询或最小只读面，验收=可按 workspace+时间查到 build_receipt 且重复读幂等）。裁决官关单前应知悉 AC3 以 capability gap 状态交付。
- 🟡-2 【owner_route=executor】**commit 台账未登记**——位置：cw_task_commit_ledger.json。事实：全文检索无 T-1795466935294、1cca6aa、9496098 任何条目；role-protocol §7 要求 task.report 后登记 {task_id, commit_id, status, scope, note} 并单独提交台账。修好条件：补登记两条 commit（1cca6aa、9496098，均 new_in_master）并单独提交台账。
- 🟡-3 【owner_route=executor】**验收证据目录缺失**——位置：evidence/T-1795466935294-3433ca6c/（评审前不存在，本目录由评审官创建用于评审证据）。事实：executor 未落盘本卡验收/复跑证据。修好条件：executor 补交验收证据（或主理人裁定以本轮评审复跑记录代偿并在裁决 attest 中写明）。
- 🟡-4 【owner_route=executor】**E5 spawn 失败回执的 0 哨兵行（快照时点）**——位置：9496098 fs_handlers.rs E5 分支 `ensure_workspace_row_by_root(&conn, &root).unwrap_or(0)`。事实：快照版本在 workspace 映射失败时会落一条 db_workspace_id=0 的哨兵回执行；HEAD（CARD-R1 step1）已改为映射失败跳过回执、不落 0 哨兵行。快照时点的哨兵行口径与现行口径不一致。修好条件：已在 HEAD 收敛；如需历史库清理由主理人核对范围，本卡不阻塞。
- 💭-1 registry_ws_id 在 prepare_build_graph 之外重复 resolve_workspace 一次（9496098 行 1617 区段），与 prepare 内部解析重复；影响仅为一次冗余查表。可选优化。
- 💭-2 accepted 响应不含预计回执字段说明，轮询方只能靠 lastBuild.build_seq 对账回执（detail_json 内 build_seq），文档层面可补一句映射说明。可选。

## 未覆盖路径

1. 真 daemon 运行时端到端：build_graph 成功/失败→write_audit_events 落 build_receipt（单测以注入 stats 驱动，未在真库复现三出口回执落库全过程）。
2. open_codegraph_write 失败出口（9496098 快照）无回执无测试——泄漏部分由子卡闭环，回执缺失部分随 f595dac 的 begin 前失败口径结构性消除（无需回执）。
3. build_receipt 与既有写审计事件混合链、audit_key_rotations 密钥轮换后的验链续接未专项覆盖。
4. Python 轮询层与真实回执 detail_json 字段的对账（pytest 用 mock lastBuild）。
5. AC3 生产读面（缺失本体，见 🟡-1）。

## 治理动作留痕

- 投影复核 READY/REVIEW/reviewer、无 blocking_reasons ✅
- lease：L-02ba18b0a8653fff（reviewer，fencing=1），token 未落任何文件
- 证据：本文件 + reviewer-view-manifest-r1.txt
- verdict 与 handoff 回执见随附治理回执段（verdict request_id / verdict_id / handoff event_id）
- 声明：未 apply/close/supersede；未改任何源码；未动他人工作树；结论独立、未受转述影响
