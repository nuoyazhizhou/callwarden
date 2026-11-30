# T-1796082531996-faf3cc84 · step#0（fix）+ step#1（test）证据

**REQ**：REQ-GATE-HOLDER-REPORT
**提交**：`9a3c79e5857230f4f95ce0735aa640ed0b46583a`
**说明**：`.log` 按仓库 `.gitignore` 策略不入库，以 SHA-256 登记为准；本文档随代码提交。

## 1. 改动范围

```text
rust_ext/src/daemon/task_loop/next_action.rs      |  5 +++
rust_ext/src/daemon/task_loop/next_action_test.rs | 50 +++++++++++++++++++++++
2 files changed, 55 insertions(+), 0 deletions(-)
```

复现：

```bash
git show --stat --format= 9a3c79e
# 期望：55 insertions(+)，0 deletions(-)，只有上述两个文件
```

## 2. 修复点（AC-1）

`next_action.rs:986` `workflow_status_for()` 的 `"review"` 分支新增一臂：

```rust
"review" => match action {
    "WAIT" => "review_pending",   // 新增
    "REVIEW" => "review_pending",
    "ADJUDICATE" => "adjudication_pending",
    "REVISE" => "remediation_pending",
    _ => "governance_blocked",
},
```

只改状态命名，**未动路由**：`decision=WAITING` / `action=WAIT` /
`routing.next_action=wait_for_current_lease` 全部保持原值（见 §4 断言）。

## 3. 消费方口径核对

`cli/main.py:16062` → `task.governance_projection.get`，取 `projection["workflow_status"]`，
仅当 `== "governance_blocked"` 时返回 `E_TASK_GOVERNANCE_BLOCKED`。投影修好后门禁自动放行，
**无需改动 `_governance_gate`**（方案 C 已在 brief 中否决）。

## 4. 测试（AC-2 / AC-4）

命令：

```bash
CARGO_BUILD_JOBS=2 cargo test --manifest-path rust_ext/Cargo.toml --lib daemon::task_loop::next_action_test
```

结果：`test result: ok. 43 passed; 0 failed; 0 ignored; 2253 filtered out`（rc=0）

新增两条：

| 测试 | 覆盖 | 断言 |
| --- | --- | --- |
| `review_with_non_reviewer_lease_projects_review_pending` | AC-1 / AC-2 | `decision=WAITING`、`action=WAIT`、`routing.next_action=wait_for_current_lease`、`workflow_status=review_pending` 且 `!= governance_blocked` |
| `review_without_contract_still_governance_blocked` | AC-4 反向不放松 | 无合同 review 卡仍 `BLOCKED` / `action=NONE` / `workflow_status=governance_blocked` |

既有断言零变化（同批 43 项全绿，含
`review_with_reviewer_lease_yields_review_not_waiting`、`review_without_verdict_ready_review`、
`orphaned_in_progress_step_without_claimed_assignment_is_ready_to_reclaim` 等）。

## 5. 日志指纹

| 文件 | SHA-256 | 字节 |
| --- | --- | --- |
| `cargo-test-next-action-module.log` | `21911d1f75c5772ef20a280eb02a851440f380d8af980d22c27377cf1b4c0926` | 47502 |

## 6. 声明未做的事

- 未改 `wait_outcome()` 的 `decision`/`action`/`next_action` 输出。
- 未改 `_governance_gate` 判定口径。
- 未新增 `workflow_status` 枚举值（方案 B 已否决）。
- 未改租约互斥语义（`validate_lease_for_mutation` 一字未动）。
- AC-3（真实 daemon 端到端）在 step#2 取证，需重建 runtime 后执行。
