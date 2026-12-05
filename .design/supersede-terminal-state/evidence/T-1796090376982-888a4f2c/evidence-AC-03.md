# AC-03 · 回归（终态短路与 review 臂不变 + 测试集全绿）

## 头部

- AC：`AC-3`（contract r3）
- REQ：`REQ-SUPERSEDE-TERMINAL`
- 承接任务：`T-1796090376982-888a4f2c`（Phase 4 tester）
- `run_revision` / `code_revision`：`2e8d991a67d56cd183947b2f1e19dface4a0ed08`
- 执行时间：2026-12-01 04:30–04:34 +0800

## 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows 11 / AMD64 |
| Rust | cargo/rustc 1.93.1 |
| 构建树 | `/c/git_work/cw-wt-888a4f2c` @ 2e8d991（含并行 R2 提交 6a08d60/5a047b5，均为祖先，非本单覆盖） |

## 命令原文

```bash
cd /c/git_work/cw-wt-888a4f2c/rust_ext
cargo test --lib next_action   # 51 passed
cargo test --lib lease         # 123 passed
cargo test --lib task_loop     # 273 passed
```

## 统计（六条件判定）

| 集合 | collected(命中) | passed | failed | ignored(skip/xfail) | deselected | rc | 与预期计数 |
|---|---|---|---|---|---|---|---|
| next_action | 51 | 51 | 0 | 0 | 0 | 0 | 51 = 预期 51 ✓ |
| lease | 123 | 123 | 0 | 0 | 0 | 0 | 123 = 预期 123 ✓（并行 R2 增量未落入此过滤口径） |
| task_loop | 273 | 273 | 0 | 0 | 0 | 0 | 273 ≥ 预期 273 ✓ |

- run/code revision 一致：三集均跑自同一干净 worktree 2e8d991 ✓
- 无 deselect（cargo filter 过滤，非 test deselect）✓；全库 collected：2319 / 2319 / 2319 口径下 filtered 2268 / 2196 / 2046

## 必需 nodeid 完成表（回归守护子集）

| nodeid（`daemon::task_loop::next_action_test::`） | 覆盖条款 | outcome |
|---|---|---|
| `closed_without_contract_or_binding_is_terminal_complete` | closed 终态短路不变 | passed |
| `closed_task_complete_none` | closed 投影不变 | passed |
| `reverted_without_contract_or_binding_is_terminal` | reverted 终态短路不变 | passed |
| `next_action_prerequisites_empty_when_task_closed_terminal` | closed 前置票为空不变 | passed |
| `next_action_prerequisites_empty_when_task_reverted_terminal` | reverted 前置票为空不变 | passed |
| `review_with_reviewer_lease_yields_review_not_waiting` | review+reviewer lease → review（9a3c79e 语义） | passed |
| `review_with_non_reviewer_lease_projects_review_pending` | review+WAIT/非 reviewer → review_pending（相邻单臂不变） | passed |
| `review_without_verdict_ready_review` | review 无 verdict → READY_REVIEW | passed |

lease/task_loop 集回归守护：`test_same_role_stale_claim_is_taken_over_atomically`、`test_task_claim_concurrent_session_conflict`、`03f068a` REQ-LEASE-AMBIGUOUS-ACTIVE 相关 fail-closed 用例全绿（见 test-lease/task_loop 日志）。

## 关键输出

```
test result: ok. 51 passed; 0 failed; 0 ignored; ... (next_action)
test result: ok. 123 passed; 0 failed; 0 ignored; ... (lease)
test result: ok. 273 passed; 0 failed; 0 ignored; ... (task_loop)
```

## 判读

**PASS** —— 既有终态短路、相邻单 review WAIT 臂、裸卡 BLOCKED 断言零变化；三套件六条件全部满足。

## 附件

- `test-next_action-2e8d991.log`（sha256=3bf2ef71…248eb）
- `test-lease-2e8d991.log`（sha256=78954b51…b43e0）
- `test-task_loop-2e8d991.log`（sha256=a1fcbda4…ce47）
