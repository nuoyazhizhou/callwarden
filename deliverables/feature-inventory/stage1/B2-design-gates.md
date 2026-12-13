# Stage1 提取：B2-design-gates

处理文件数：31

## 已处理文件

- .design/architecture-adr-convergence/codegraph-cutover-plan.md
- .design/architecture-adr-convergence/codegraph-cutover-group-a-plan.md
- .design/architecture-adr-convergence/task-map.md
- .design/cli-gate-direct-tests/requirements-brief.md
- .design/cli-gate-direct-tests/contracts.md
- .design/cli-gate-direct-tests/gate-card.md
- .design/cli-gate-direct-tests/ac-map.md
- .design/cli-gate-direct-tests/task-map.md
- .design/cli-gate-direct-tests/evidence/tester-acceptance.md
- .design/cli-gate-direct-tests/evidence/end-to-end-evidence.md
- .design/contract-revise-identity-gate/requirements-brief.md
- .design/contract-revise-identity-gate/contracts.md
- .design/contract-revise-identity-gate/gate-card.md
- .design/contract-revise-identity-gate/ac-map.md
- .design/contract-revise-identity-gate/task-map.md
- .design/contract-revise-identity-gate/evidence/tester-acceptance.md
- .design/contract-revise-identity-gate/evidence/end-to-end-evidence.md
- .design/identity-policy-slot-parity/requirements-brief.md
- .design/identity-policy-slot-parity/contracts.md
- .design/identity-policy-slot-parity/gate-card.md
- .design/identity-policy-slot-parity/ac-map.md
- .design/identity-policy-slot-parity/task-map.md
- .design/identity-policy-slot-parity/evidence/tester-acceptance.md
- .design/identity-policy-slot-parity/evidence/end-to-end-evidence.md
- .design/identity-policy-slot-parity/evidence/db-audit-array-slot-tasks.md
- .design/receipts-audit-T-1795466935294-3433ca6c/requirements-brief.md
- .design/receipts-audit-T-1795466935294-3433ca6c/contracts.md
- .design/receipts-audit-T-1795466935294-3433ca6c/task-map.md
- .design/receipts-audit-T-1795466935294-3433ca6c/ac-map.md
- .design/receipts-audit-T-1795466935294-3433ca6c/prerequisite-freeze.md
- .design/receipts-audit-T-1795466935294-3433ca6c/symbol-anchor.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| 代码图谱读路径切库总体规划（legacy callwarden.db → K 层 graph.db，决策 1-5） | 部分实现 | .design/architecture-adr-convergence/codegraph-cutover-plan.md | 5 项决策已定稿（2026-12-04 用户批准）；仅 CG-A0 完成、CG-A2 部分落地；CG-A1/A3、B/C/D 组未实施 |
| CG-A0 daemon 只读视图（graph_store/view_api.rs view_files） | 已实现 | .design/architecture-adr-convergence/codegraph-cutover-plan.md；codegraph-cutover-group-a-plan.md | 文档明确"CG-A0（T-1796380203323-fc9ffb78）已 closed，view_files 已就绪" |
| CG-A1 query.symbols_in_file/file 读路径切 K 层 | 未开发 | .design/architecture-adr-convergence/codegraph-cutover-plan.md；codegraph-cutover-group-a-plan.md | 仅有实施契约（group-a-plan），无完成标记 |
| CG-A2 raw_calls K 层读路径（view_api::raw_calls(path)+单测） | 已实现 | .design/architecture-adr-convergence/codegraph-cutover-plan.md | 文档明确"已在 40cae55 落地"（2026-12-09 决策保留部分） |
| CG-A2 原"保留 query.raw_calls RPC"方案 | 废弃 | .design/architecture-adr-convergence/codegraph-cutover-plan.md；codegraph-cutover-group-a-plan.md | 2026-12-09 用户决策剔除，不新建 RPC；group-a-plan 中旧口径已被 cutover-plan 取代 |
| CG-A3 stats 基础计数读路径切 K 层 | 未开发 | .design/architecture-adr-convergence/codegraph-cutover-plan.md；codegraph-cutover-group-a-plan.md | 仅有实施契约，无完成标记 |
| CG-B 组读路径切换（前置 G1 file_instance_map 映射表） | 未开发 | .design/architecture-adr-convergence/codegraph-cutover-plan.md | 文档明确"必须等 G1 解决才能切" |
| CG-C 组（正文三级回源、FTS5 trigram、symbol_id 口径） | 未开发 | .design/architecture-adr-convergence/codegraph-cutover-plan.md | 决策已定稿，未实施 |
| CG-D 组（全量对拍、灰度开关 CW_CODEGRAPH_SOURCE、停写旧库/移库） | 未开发 | .design/architecture-adr-convergence/codegraph-cutover-plan.md | 规划未实施 |
| 试点双读对拍（cg-a1/cw symbol --file 与 cg-a2/cw callers） | 未开发 | .design/architecture-adr-convergence/codegraph-cutover-plan.md | 规划中的试点方案，无实施标记 |
| CG-A 组剩余卡（A1/A2/A3）实施契约 | 未开发 | .design/architecture-adr-convergence/codegraph-cutover-group-a-plan.md | 实施计划文档，无完成标记（前置 CG-A0 已实现） |
| CLI `_governance_gate` superseded 拒绝臂（E_TASK_SUPERSEDED_WRITE_FORBIDDEN） | 已实现 | .design/cli-gate-direct-tests/requirements-brief.md | 2e8d991 已交付（T-1796090376982 的 AC-6 修复） |
| reviewer/independent_reviewer 放行短路先于治理投影查询 | 已实现 | .design/cli-gate-direct-tests/requirements-brief.md | cli/main.py :16045-16047 既有实现 |
| superseded 拒绝臂直接单测（4 用例，补关单遗留缺口） | 已实现 | .design/cli-gate-direct-tests/requirements-brief.md；evidence/tester-acceptance.md；evidence/end-to-end-evidence.md | 交付 commit 84fc7a1（仅 tests/test_cli_governance_gate.py +90 行），15 passed，tester 验收 AC-1..4 全 PASS |
| contract-revise 写入前 identity_policy 槽位校验（daemon fail-closed 左移，新错误码 E_CONTRACT_IDENTITY_POLICY_MISSING） | 已实现 | .design/contract-revise-identity-gate/requirements-brief.md；evidence/tester-acceptance.md；evidence/end-to-end-evidence.md | 提交链 4dec942→d775832（task T-1796102753284-fb28ec7c），cargo task_collab 222 passed，tester 验收 AC-1..6 全 PASS，live round-trip 拒绝验证 |
| CLI contract-revise 分支同语义预检（route_task_write 前拦截，RC=2 不发 RPC） | 已实现 | .design/contract-revise-identity-gate/requirements-brief.md；evidence/end-to-end-evidence.md | cli/main.py +27 行，tests/test_cli_contract_revise_preflight.py 7 用例全过 |
| Unresolved 链显式 legacy_identity_v1 重锚豁免（broken 链解锁） | 已实现 | .design/contract-revise-identity-gate/requirements-brief.md | AC-2 单测固化（重锚落库且 claim 侧转 Declared(legacy_identity_v1)） |
| role_worker_v1 升级凭据门禁语义保留（重锚豁免不放松升级路径） | 已实现 | .design/contract-revise-identity-gate/requirements-brief.md | AC-2c 回归验证（缺 role_worker_auth → fail-closed） |
| read 侧 identity policy 槽位解析对齐（共享 helper extract_identity_policy_slot；单元素数组可解析，0/≥2 元素与双槽位 None fail-closed） | 已实现 | .design/identity-policy-slot-parity/requirements-brief.md；evidence/tester-acceptance.md；evidence/end-to-end-evidence.md | 提交链 594206b/f12abc6/b966d49/12e0520（task T-1796143096089-fd12897d），tester 验收 AC-1..6 全 PASS（AC-5 pytest 全量对账挂 open-02 放行条件，非本单 FAIL） |
| create 侧回读臂不再误拒数组槽位 envelope | 已实现 | .design/identity-policy-slot-parity/contracts.md；evidence/end-to-end-evidence.md | 集成测试 test_task_create_array_slot_envelope_persists_policy_without_readback_misreject 固化 |
| CLI 预检零改动（daemon read 侧修复后双层一致） | 已实现 | .design/identity-policy-slot-parity/contracts.md；evidence/end-to-end-evidence.md | git diff ad990d6..HEAD -- cli/main.py 为 0 行 + pytest 7/7 passed |
| next_action 门禁按意图分类（A 路由/B 冻结/C 治理/D 语义四类） | 部分实现 | .design/receipts-audit-T-1795466935294-3433ca6c/requirements-brief.md；prerequisite-freeze.md | R0-R2 输出已冻结，但冻结清单含 3 项 partial、2 项 pending |
| D 类治理状态语义门禁补齐 | 未开发 | .design/receipts-audit-T-1795466935294-3433ca6c/requirements-brief.md；prerequisite-freeze.md | 延后至 R3-R5（未冻结，待用户裁决） |
| C1 回执机制审计报告（daemon 回执分层、无门禁资源登记、计划类回执映射 next_action） | 未开发 | .design/receipts-audit-T-1795466935294-3433ca6c/contracts.md；task-map.md | 任务 T-1795558443279-f568491c 建单 Status open，无完成标记 |
| C2 移除 plan_execution_ready 派工状态（删除 prepare_for_execution_ready 等 5 处） | 未开发 | .design/receipts-audit-T-1795466935294-3433ca6c/contracts.md；task-map.md；symbol-anchor.md | 任务 T-1795558458244-e6cfd0a2 建单 Status open；锚点已核实 5 处（3 生产 + 2 测试） |
| C3 dryrun 判定条件改只读投影（requires_acceptance/needs_dryrun 拆分 + is_review_complete + next_action 文案改写） | 未开发 | .design/receipts-audit-T-1795466935294-3433ca6c/contracts.md；task-map.md；symbol-anchor.md | 任务 T-1795558466964-28e5c4e9 建单 Status open；needs_dryrun 锚点 4 处已确认 |
| （执行/建单记录，无独立功能点） | - | .design/architecture-adr-convergence/task-map.md | ADR 收敛阶段 0–5 任务树建单记录（EPIC + 24 顶层任务 + 116 steps，建单基线 HEAD 3788feb） |
| （执行/验证记录，无独立功能点） | - | .design/cli-gate-direct-tests/contracts.md | 卡 C1 纯测试补充契约（4 个测试用例入参/出参/断言） |
| （执行/验证记录，无独立功能点） | - | .design/cli-gate-direct-tests/gate-card.md | 设计门禁四件套（方案对比 2 候选、8 类异常矩阵、未决项 open-01） |
| （执行/验证记录，无独立功能点） | - | .design/cli-gate-direct-tests/ac-map.md | AC-1..4 判据定义 |
| （执行/验证记录，无独立功能点） | - | .design/cli-gate-direct-tests/task-map.md | 任务 T-1796102750284-57abfb81 建单记录（3 steps） |
| （执行/验证记录，无独立功能点） | - | .design/cli-gate-direct-tests/evidence/tester-acceptance.md | 独立验收取证：AC-1..4 全 PASS（junit 15 passed） |
| （执行/验证记录，无独立功能点） | - | .design/cli-gate-direct-tests/evidence/end-to-end-evidence.md | executor 端到端证据：84fc7a1 交付、15 passed、回归对账 |
| （执行/验证记录，无独立功能点） | - | .design/contract-revise-identity-gate/contracts.md | 卡 C1/C2/C3 契约（daemon 门禁臂/CLI 预检/测试证据） |
| （执行/验证记录，无独立功能点） | - | .design/contract-revise-identity-gate/gate-card.md | 设计门禁四件套（方案 A 采用、B/C 否决、8 类异常矩阵、open-01/02 未决项） |
| （执行/验证记录，无独立功能点） | - | .design/contract-revise-identity-gate/ac-map.md | AC-1..6 判据定义 |
| （执行/验证记录，无独立功能点） | - | .design/contract-revise-identity-gate/task-map.md | 任务 T-1796102753284-fb28ec7c 建单记录（5 steps） |
| （执行/验证记录，无独立功能点） | - | .design/contract-revise-identity-gate/evidence/tester-acceptance.md | 独立验收取证：AC-1..6 全 PASS（含 live daemon round-trip 拒绝验证） |
| （执行/验证记录，无独立功能点） | - | .design/contract-revise-identity-gate/evidence/end-to-end-evidence.md | executor 端到端证据：5 提交链、cargo 222 passed、部署回执核实 |
| （执行/验证记录，无独立功能点） | - | .design/identity-policy-slot-parity/contracts.md | 卡 C1-C4 契约（read 侧对齐/单测矩阵/集成测试与审计/回归证据） |
| （执行/验证记录，无独立功能点） | - | .design/identity-policy-slot-parity/gate-card.md | 设计门禁（方案 A 采用、B/C 否决、8 类异常场景矩阵、open-01/02/03 三态） |
| （执行/验证记录，无独立功能点） | - | .design/identity-policy-slot-parity/ac-map.md | AC-1..6 判据定义 |
| （执行/验证记录，无独立功能点） | - | .design/identity-policy-slot-parity/task-map.md | 任务 T-1796143096089-fd12897d 建单记录（5 steps） |
| （执行/验证记录，无独立功能点） | - | .design/identity-policy-slot-parity/evidence/tester-acceptance.md | 独立验收取证：AC-1..6 全 PASS（cargo 三批 264 passed + pytest 7/7 + 审计 SQL 重放一致） |
| （执行/验证记录，无独立功能点） | - | .design/identity-policy-slot-parity/evidence/end-to-end-evidence.md | executor 端到端证据：5 step 提交链、cargo 503 passed、open-02 pending 登记 |
| （执行/验证记录，无独立功能点） | - | .design/identity-policy-slot-parity/evidence/db-audit-array-slot-tasks.md | 既有库只读审计：732 个含 revision 任务中数组槽位 revision 为 0 条，open-01 证真 |
| （执行/建单记录，无独立功能点） | - | .design/receipts-audit-T-1795466935294-3433ca6c/task-map.md | 3 个任务建单记录（C1/C2/C3，均 Status open） |
| （执行/验证记录，无独立功能点） | - | .design/receipts-audit-T-1795466935294-3433ca6c/ac-map.md | AC-1..3 判据定义（三类改动验收方式） |
| （执行/验证记录，无独立功能点） | - | .design/receipts-audit-T-1795466935294-3433ca6c/prerequisite-freeze.md | 先决冻结记录：R0-R2 冻结（11 done/3 partial/2 pending）、R3-R5 延后、6 个未决问题待用户裁决 |
| （执行/验证记录，无独立功能点） | - | .design/receipts-audit-T-1795466935294-3433ca6c/symbol-anchor.md | 代码锚点核实：plan_execution_ready 5 处、needs_dryrun 4 处已确认；gate_registry 未找到定义；trash 层符号无生产引用 |
