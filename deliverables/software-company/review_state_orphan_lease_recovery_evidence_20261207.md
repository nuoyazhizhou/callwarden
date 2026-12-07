# 任务 B 证据：review 态残留 executor lease 的 adjudicator 授权撤销路径

- **任务**：`T-1796601620020-9436bb3c`「[daemon] review 态残留 executor lease 无 adjudicator 授权撤销路径（REQ-GAP）」
- **任务合同**：`TC-T-1796601620020-9436bb3c` rev1（sha256:c6058ad9a813c8e6e4365137cb51c1a8fa619fd52af4e21d93e542d2037c26a4）
- **Executor lease**：`L-9269f5076dcd2e5e`（fencing 1）
- **日期**：2026-12-07
- **角色**：trae-executor / inst-1793414579172-exec / sess-1793414579172 / deepseek-v4.1-flash
- **基线**：HEAD `70cfddf`（任务 A 台账提交；功能提交 `95fa29a`）

## 1. 缺口与修复范围

执行者 task.report 进入 review 后未释放 4h lease，任务卡固定返回 wait_for_current_lease；executor 失联且原始令牌不可恢复时，adjudicator 无任何授权撤销路径：

| 既有路径 | 修复前行为 |
| --- | --- |
| `task.claim.recover` | 状态门禁仅放行 open/in_progress，review 态返回 `task_conflict` |
| `lease.acquire` 同角色接管 | 无状态门禁，但 fresh holder 的 active lease 挡住（`E_LEASE_ACTIVE_EXISTS`），且 stale 回收只针对 claim owner，不清 lease |
| `lease.release` | 必须持有原始令牌，错误令牌返回 `E_LEASE_TOKEN_MISMATCH` |

修复（唯一改动点 `handle_task_claim_recover`，`rust_ext/src/daemon/task_collab_lease.rs`）：

1. 状态门禁增加 review 态放行（applied/closed 等 terminal 态仍拒绝）；
2. review 态且 claim owner 已确认 stale 时，撤销该任务全部 **非 reviewer** 的残留 active lease（`status='expired'` + `released_at`），holder 判据与 lease.acquire orphan 回收一致（注册缺失/停用/心跳超 900s）；holder 仍 active 时 fail-closed（`E_CLAIM_OWNER_ACTIVE`，零变更）；
3. reviewer lease 不在撤销范围（是本次裁决凭证）；
4. 审计链：claim 释放前追加 `claim_recovered`（含被撤销 lease 清单、stale 阈值、recovery 标记），claim 释放后逐 lease 追加 `lease_released`；每个被撤销 lease 在 `task_lease_events` 追加 `expire` 事件（带原 fencing counter）；
5. 响应投影增加 `lease_status="expired"`、`expired_leases`，next_action 区分 review 态恢复。

正常 open/in_progress 路径、lease.release 路径、lease.acquire 路径零变化。

## 2. 修复前复现（精确错误码）

复现测试（`rust_ext/src/daemon/task_collab_tests_governance.rs`，fixture `seed_review_state_orphan_lease`）在**修复前**运行（`cargo test -p callwarden-core --lib review_state_orphan`）：

- `test_review_state_orphan_lease_recovery_expires_stale_lease_and_audits`：
  `panicked at .../task_collab_tests_governance.rs:668: DaemonRpcError { code: "task_conflict", message: "Task T-REVIEW-ORPHAN-STALE 处于不可 recovery 状态 (review)" }`
- `test_review_state_orphan_lease_recovery_rejects_fresh_owner`：
  `panicked at .../task_collab_tests_governance.rs:600: DaemonRpcError { code: "task_conflict", ... }`（期望 `E_CLAIM_OWNER_ACTIVE`，实际被状态门禁先拦截）

即：review 态 + 残留 active executor lease 时 `task.claim.recover` 因状态门禁拒绝（缺口复现成立）。

**与任务描述的行为差异（如实记录）**：任务描述称「lease.acquire 同角色接管仅限 in_progress」与代码不符——`handle_lease_acquire` 无任务状态门禁；实际阻塞是 fresh holder 的 active lease（`E_LEASE_ACTIVE_EXISTS`）。`lease.release` 错误令牌返回 `E_LEASE_TOKEN_MISMATCH`（与描述一致）。测试 1 固化了实际行为：① `lease.release` 错误令牌 → `E_LEASE_TOKEN_MISMATCH`；② 第二 executor `lease.acquire` → `E_LEASE_ACTIVE_EXISTS`；③ adjudicator recover（fresh owner）→ `E_CLAIM_OWNER_ACTIVE`（修复后走 claim owner 心跳门禁 fail-closed）；④ fail-closed 零变更（lease 仍 active，无 claim_recovered/lease_released 事件）。

## 3. 修复后验证

| 命令 | 结果 |
| --- | --- |
| `cargo test -p callwarden-core --lib review_state_orphan`（rust_ext/ 下） | 2 passed / 0 failed |
| `cargo test -p callwarden-core --lib`（全量） | **2710 passed / 5 failed** |

新增用例覆盖（测试 2）：stale owner 撤销成功（响应 `claim_status=released`、`old_session_id=sess-review-exec`、`status=review`、`lease_status=expired`）；claim 投影归 `(None, None)`；executor lease `expired`、reviewer lease 保持 `active`；`task_events` 中 `claim_recovered`/`claim_released`/`lease_released` 各恰 1 条；`task_lease_events` 中 role='executor' 且 event_type='expire' 恰 1 条。

全量 5 个失败均为基线预存（与任务 A 证据同列表），已在干净 worktree（HEAD `70cfddf`，`git worktree add` 临时目录）复跑确认同样失败（0 passed / 5 failed），与本次修改无关：

1. daemon::dispatch::tests::test_task_create_strict_field_registration_is_thin_and_frozen
2. daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance
3. daemon::route_matrix::tests::test_coverage_is_248
4. daemon::route_matrix::tests::test_meta_tools_length
5. daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard

## 4. 变更清单与 diff 卫生

| 文件 | 变更 | 对应 step |
| --- | --- | --- |
| `rust_ext/src/daemon/task_collab_lease.rs` | +235/-5：`handle_task_claim_recover` 状态门禁、review 态 lease 撤销块、`claim_recovered`/`lease_released` 事件、响应投影 | step 0 / step 1 |
| `rust_ext/src/daemon/task_collab_tests_governance.rs` | +314/-0：fixture + 2 个新测试 | step 0 / step 2 |

diff 卫生：`rustfmt` 单文件运行曾触发全文件格式化重排（862/224 行），已按 hunk 过滤撤销全部非功能重排，最终 diff 仅含功能修改（549 insertions / 5 deletions）。全程未使用 `cargo fmt`、`git add .`、stash、amend。

## 5. 影响半径

- 仅 `task.claim.recover` 一个 RPC 的 review 态分支新增行为；open/in_progress 既有行为逐字节不变（同一 handler 内状态门禁放行条件扩展 + 新增 review_state 专属块）。
- 不改 `lease.acquire` / `lease.release` / `task.report` / `task.handoff`；不改 schema（复用 `task_leases`、`task_events`、`task_lease_events` 既有列）。
- 审计事件为 append-only；`get_task_claim_details` 投影按既有 reason_code 集合（claimed/claim_recovered/claim_released）取最新，claim_released 仍为最终投影，claim 查询语义不变。

## 6. 证据文件

- 复现与验证日志：`%TEMP%\wa_repro_b.log`（修复前，task_conflict）、`%TEMP%\wa_verify_b.log`（修复后 2 passed）、`%TEMP%\wa_full_b2.log`（全量 2710/5）、`%TEMP%\wa_baseline_check.log`（干净基线 5 失败复现）
- Executor 执行记录：`cw task report` 三 step 逐条（见任务事件）；commit provenance 见 `cw_task_commit_ledger.json`
