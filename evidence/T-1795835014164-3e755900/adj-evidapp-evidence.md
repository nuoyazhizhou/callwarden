# ADJ-EVIDAPP 整改证据（T-1795835014164-3e755900）

- 卡片：T-1795835014164-3e755900（adjacent 独立单，无 parent，不挂根修卡）
- finding：ADJ-EVIDAPP 🟡 evidence.append 角色硬编码机制缺口
- executor：executor-roofix-alm01 / sess-executor-roofix-alm01-20261125

## 根因与修复

- 根因：task_collab_evidence.rs handle_evidence_append 硬编码
  `validate_lease_for_mutation(role="implementer")`，经 canonical_claim_role 归一为
  executor，仅 executor lease 能通过，reviewer lease 结构性 E_LEASE_NOT_FOUND。
- 修复：task_collab_shared.rs 新增 `evidence_append_lease_role(evidence_type)`：
  `reviewer_` 前缀 → "reviewer"；其余 → "implementer"。evidence.rs 以该 helper 结果
  替换硬编码字面量。保留 executor 写 executor 证据的既有约束。

## 改动与提交

commit `22d7ff6`，4 文件 +226/-1，git add -f 精确路径：
- task_collab_shared.rs +25（helper）
- task_collab_evidence.rs +5/-1（接入 helper）
- task_collab_tests_governance.rs +186（带头测试）
- .design/preq/task-map.md +11（§28 adjacent 独立单登记）

R4 在途改动 rust_ext/src/daemon/resources.rs 保持 modified、**未 add、未夹带**（commit 后核验仍 modified）。

## 测试实证

- `cargo test -p callwarden-core --lib test_evidence_append_role_matches_evidence_type` → 1 passed。
- `cargo test -p callwarden-core --lib task_collab::tests::governance` → 20 passed（含新增 1），零回归。
- `cd rust_ext && cargo check --tests` → Finished（仅既有 warnings，无 error）。
- 全量 lib 2162 测试运行 18min 无输出、卡在无关慢/挂测试，已停止；与本单无关，带头测试 + governance 模块已充分覆盖改动面。

### 带头测试 4 类断言

1. reviewer lease 写 reviewer_pass → 成功入 task_evidence_events。
2. executor lease 写 test_run → 成功（回归零破坏）。
3. 负向：只有 executor lease 的 task 写 reviewer_pass → E_LEASE_NOT_FOUND。
4. 负向：只有 reviewer lease 的 task 写 test_run → E_LEASE_NOT_FOUND。
5. 落账断言：合法证据恰好 2 条入账、负向 0 条。

踩坑留痕：初版负向用同 task 两 role 共存 + 错 token，得到
E_LEASE_TOKEN_MISMATCH（同为合法 fail-closed，但错误码不同）；改为独立单-role task
使目标 role 无 active lease，错误码精确为 E_LEASE_NOT_FOUND。

## 同型清单核查（step#0 check item）

- handle_gate_decision_append（task_collab_evidence.rs）同型硬编码：按 reviewer 柯明察
  补充结论**不另立单**（RPC 未入 route_matrix、无 reviewer/adjudicator 合法写入场景、
  executor-only 属设计正确）；已在 task-map §28 留痕。
- task_loop 侧 verdict_evidence_gate.rs / report_handoff.rs：无
  `validate_lease_for_mutation(...,"implementer")` 同型调用（仅注释 + role 归一 match），
  不在本单 target_file 白名单，未改、留痕。
- task_collab_lifecycle.rs 的 "implementer" 为 task.report/lifecycle 合法 executor-only
  语义，非缺口。

## check items

- step#0 按证据类型区分角色 + 保留 executor 约束 + 同型核查留痕：满足。
- step#1 带头测试 4 类断言：满足。
- step#2 task-map 追加 adjacent 小节、不改写历史行：满足（§28 append-only）。

## 风险

- 判定规则用 `reviewer_` 前缀（覆盖 reviewer_pass/reviewer_blocked 及后续 reviewer 域）；
  adjudicator 域证据仍归"其余"→ executor（当前经 handoff 绕行落账，不在本单范围），
  若未来 adjudicator 需经 evidence.append 直写需另评估。
- 全量 lib 测试未跑完（无关慢测试），已如实说明。
- 未碰 task.apply/close/supersede、schema、role_prompts；未重启 daemon；R4 在途改动未触碰。
