# task-map：跨角色独立性门禁 + step-resolve lease scope 语义化

- feature：adjudicator-independence-gap
- 阶段：R4 建单（依据已批准设计 docs/design/adjudicator-independence-gap.md，主理人钟守一派工）
- 生成时间：2026-11-30（建单回执 task_created_at=1796043834.46）
- 依据 HEAD：2e5242d2bc105ad0eed6f68ba70cf0837f4c21c7（cw 0.3.23）
- canonical workspace：id=1 / instance=4baea3ff12c2ea5c（c:/git_work/callwarden）

## 追溯映射（REQ ↔ 卡片 ↔ task_id；本文件是唯一追溯源，其他工件引用此处）

| REQ 锚 | contract 卡片（envelope acceptance_clauses） | task_id | 状态 |
|---|---|---|---|
| REQ-GAP（governance gap T-1796038874622-34ae9ae4，无既有 REQ 编号） | A1/A2：三入口门禁（lease acquire / verdict submit / reviewer holder）+ E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE，fail-closed | T-1796043628048-0ec1094d step#0（S-1796043834450-0175855c，implement） | open/queued |
| REQ-GAP（同上，§4.4/§7-2） | A3：handle_task_step_resolve lease scope implementer→planner 语义化 | T-1796043628048-0ec1094d step#1（implement） | open/queued |
| REQ-GAP（同上，§4.5/§8） | A4/A5：负向 4 组 + 正向 3 组 + cargo test 过滤集回归 + 投影回归，证据落 evidence | T-1796043628048-0ec1094d step#2（test） | open/queued |

- 任务类型：implement（单任务，同批含两项改动，主理人 §7-2 已批准）
- Task Contract：TC-T-1796043628048-0ec1094d r1，hash=sha256:7317a4e543232d2d4b3c6b293a9db942beb3011470a3e17f292d2d93ed5c2954
- identity_policy：legacy_identity_v1
- 白名单（5 文件）与排除项：见 envelope `task-contract-r1.envelope.json`，与设计 §8 逐字对齐
- 建单回执关键行：workspace_binding_id=tb-T-1796043628048-0ec1094d-4baea3ff12c2ea5c；capture_id=wc-4baea3ff12c2ea5c-16881668；assignment_id=A-b19251dda9bb9d09eacde4a1
- 依赖：无前置（blocked-by: 无）；源设计任务 T-1796038874622-34ae9ae4 的 step#0（design）处置由主理人决定（其产物设计文档已 commit 2e5242d 落库）

## 批次与放行

- 本批仅此一单；实现 → reviewer 独立 verdict → tester 验收（§4.5 证据 + sha256）→ adjudicator apply/close。
- 实现超 45 分钟风险点：Rust 重建 + daemon 重启（§7-4 已批准，随验收步骤执行，不另拆单）。
- follow-up（不阻塞实现）：①governance_exception 事件类型若 daemon 缺失，另立任务补事件并留痕 F-3 追认；②身份复用缺口（§7-3）另立任务，F-4 的 19132/19133 事件在该任务处置。

## R2 符号锚定结论（HEAD=2e5242d 逐处核实）

| 设计元素 | 判定 | 源码依据 |
|---|---|---|
| validate_cross_role_independence | new | lifecycle_lease.rs 现无该函数；ERR_LEASE_ACTIVE_EXISTS=:57（双活检查段 :1055） |
| acquire 接入 | extend | lifecycle_lease.rs acquire 校验段 |
| verdict submit 接入 | extend | verdict_evidence_gate.rs（G3 缺口锚点） |
| reviewer holder 检查扩展 | extend | task_collab_lifecycle_ops.rs:284 validate_reviewer_lease_for_adjudication |
| step-resolve scope 语义化 | extend | task_collab_lifecycle.rs:1030 handle_task_step_resolve，硬编码 "implementer" 于 validate_lease_for_mutation 调用（:1077-1084 与设计一致） |
| lifecycle_lease_test.rs | reuse | 文件已存在，直接纳入 r1 白名单，无需 scope revision |
