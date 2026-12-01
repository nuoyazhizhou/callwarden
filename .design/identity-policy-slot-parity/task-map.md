# REQ-IDENTITY-SLOT-PARITY · task-map.md

- 生成时间：2026-12-01 16:35 +0800 ｜ HEAD：dcc461b987b77fae029eb5b5b36291ce51044d31 ｜ feature：identity-policy-slot-parity
- 追溯闭环（唯一权威，其他文件引用本表）：`REQ-IDENTITY-SLOT-PARITY` ↔ 卡片（`contracts.md` 卡 C1/C2/C3/C4）↔ `task_id` ↔ AC（`ac-map.md` AC-1..AC-6）↔ 证据（`evidence/db-audit-array-slot-tasks.md`、`evidence/end-to-end-evidence.md`）。

## 任务单

- **task_id**：`T-1796143096089-fd12897d`（2026-12-02 00:46 建单，Status open，5 steps，workspace_id=1 / instance=4baea3ff12c2ea5c / binding tb-T-1796143096089-fd12897d-4baea3ff12c2ea5c）
- **contract**：TC-T-1796143096089-fd12897d r1 hash=`sha256:f8e0395e4722289ef5d672445d0b1df480ca29c037b3cddba99d1e12bc5d2416`（identity_policy=legacy_identity_v1 字符串槽位，contract-show 已核实）
- **来源**：单 B（T-1796102753284-fb28ec7c，REQ-REVISE-IDENTITY-POLICY，已 completed）评审 verdict V-444fd55f9f9d4acc3baa71d7 finding RG2-05
- **建单回执**：assignment A-2a2c1b6543591c182fbd261e；soft warning（5 steps/4 文件建议拆父子树）——已评估：step#1/#2 同文件依赖链串行内聚，#3-#5 测试与证据收尾同属单一验收单元，不拆（先例：单 B 同型评估）。
- **建单后核实**：contract-bootstrap 落库成功，identity_policy=legacy_identity_v1 可解析（本单缺陷不影响自身 claim，claim 兼容）。

| REQ | 卡片 | AC | task_id (step) | 目标文件 | 动作 |
|---|---|---|---|---|---|
| REQ-IDENTITY-SLOT-PARITY | C1 read 侧对齐 | AC-1/2 | T-1796143096089-fd12897d step#1 | rust_ext/src/daemon/task_loop/role_worker.rs | fix |
| REQ-IDENTITY-SLOT-PARITY | C2 单测矩阵 | AC-1/2 | T-1796143096089-fd12897d step#2 | rust_ext/src/daemon/task_loop/role_worker.rs | test |
| REQ-IDENTITY-SLOT-PARITY | C3 集成测试 | AC-3 | T-1796143096089-fd12897d step#3 | rust_ext/src/daemon/task_collab_tests_projection.rs, rust_ext/src/daemon/task_collab_tests_governance.rs | test |
| REQ-IDENTITY-SLOT-PARITY | C3 既有库审计 | AC-6 | T-1796143096089-fd12897d step#4 | .design/identity-policy-slot-parity/evidence/db-audit-array-slot-tasks.md | audit |
| REQ-IDENTITY-SLOT-PARITY | C4 回归与证据 | AC-4/5 | T-1796143096089-fd12897d step#5 | .design/identity-policy-slot-parity/evidence/end-to-end-evidence.md | audit |

## 批次与放行

- 单一批次（1 张执行单 5 step），step 内部顺序 #1→#2（同文件串行内聚）→ #3（集成依赖 #1 落地）→ #4（只读审计，可与 #3 并行）→ #5（收尾对账）。
- **放行前置条件（blocking）**：
  1. open-02——step#5 的 pytest 全量对账须待 T-1796112148603-2a733bcc（REQ-PYTEST-BASELINE 基线采集，in_progress）完成或主理人协调窗口；cargo 回归不受阻。
  2. open-03——实施开工时点 `git rev-parse` 重登记实际 HEAD 至 evidence；不得覆盖并行在途提交（query_compat_handlers.rs 当前 M，非本单范围）。
- 放行判据：step#1..#4 到 review + 无 `E_*` 门禁错误 + step#5 证据齐备；关闭判据 = AC-1..AC-6 全绿且证据已提交。
- 文件所有权：写入仅限上表目标文件 + 设计目录；**cli/main.py 零改动是 AC-4 硬判据**。
- 实施基线：规划 HEAD dcc461b；实施以开工时点登记为准。

## 建单软警告预评估

5 step / 5 文件将触发 orphan soft warning——已评估：step#1/#2 同文件同目标依赖链必须串行内聚，#3/#4/#5 为测试与证据收尾，同属单一验收单元，拆父子树的编排开销大于收益，不拆（先例：单 B 同型评估）。
