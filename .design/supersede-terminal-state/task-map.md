# REQ-SUPERSEDE-TERMINAL · task-map.md

- 生成时间：2026-12-01 09:57:12 +0800 ｜ HEAD：1f3efd9e ｜ feature：supersede-terminal-state
- 追溯闭环：`REQ-SUPERSEDE-TERMINAL` ↔ 卡片（`contracts.md` 的 `req` 字段）↔ `task_id` ↔ AC（`ac-map.md`）↔ 证据（`evidence/<AC-id>.md`）。
- **task_id**：`T-1796090376982-888a4f2c`（2026-12-01 09:59:36 建单，Status open，3 steps，workspace_id=1 / instance=4baea3ff12c2ea5c / binding tb-T-1796090376982-888a4f2c-4baea3ff12c2ea5c）。
- 依赖：无前序单；与 `T-1796082531996-faf3cc84` 并行但**同文件不同分支**（该文件已被 `9a3c79e` 修改），实施须基于 HEAD `1f3efd9e` 并保留 review WAIT 臂。

| REQ | 卡片（`contracts.md`） | AC | task_id | 目标文件 | 动作 |
|---|---|---|---|---|---|
| REQ-SUPERSEDE-TERMINAL | `evaluate_next_action_inner`（supersedence 指针终态短路） | AC-1/2/3/4 | `T-1796090376982-888a4f2c` step#0 | `rust_ext/src/daemon/task_loop/next_action.rs` | fix |
| REQ-SUPERSEDE-TERMINAL | `superseded_outcome`（新增 outcome） | AC-1/4 | `T-1796090376982-888a4f2c` step#0 | `rust_ext/src/daemon/task_loop/next_action.rs` | fix |
| REQ-SUPERSEDE-TERMINAL | `workflow_status_for`（superseded 臂） | AC-1/2/4 | `T-1796090376982-888a4f2c` step#0 | `rust_ext/src/daemon/task_loop/next_action.rs` | fix |
| REQ-SUPERSEDE-TERMINAL | 单元测试（含失败分支） | AC-2/3/4 | `T-1796090376982-888a4f2c` step#1 | `rust_ext/src/daemon/task_loop/next_action_test.rs` | test |
| REQ-SUPERSEDE-TERMINAL | 端到端证据 | AC-1/5/6 | `T-1796090376982-888a4f2c` step#2 | `.design/supersede-terminal-state/end-to-end-evidence.md` | audit |
| REQ-SUPERSEDE-TERMINAL | daemon claim 权威防线 + CLI 附加防线（r2 新增） | AC-6/2 | `T-1796090376982-888a4f2c`（**需扩 step 或新增 step，见下**） | `rust_ext/src/daemon/task_collab_lease.rs`（权威）+ `cli/main.py`（附加）+ 对应测试 | fix |

## 批次与放行

- 单一批次（1 张执行单，3 个 step），无 `blocked-by`。
- 放行判据：step#0/1 到 review + 全程无 `E_*` 门禁错误 + step#2 证据齐备；关闭判据 = AC-1..AC-6 全绿且证据已提交。
- **r2 治理缺口（需主理人处理）**：AC-6 的目标文件 `task_collab_lease.rs` / `cli/main.py` 不在 r1 三个 step 的 `allowed_edit_scope` 内；仅改 contract envelope 的 `allowed_edit_scope` 不足以放行 `task_report_step`（G5 按 step 级 scope 校验）。须按门禁正规修订 step（扩 step 白名单或新增 step），本角色不越权直接改 task_steps。
- **r2 治理写入阻塞**：contract-revise 需 active reviewer lease + adjudicator 独立身份（三者分离），planner 单角色试写报 `E_TASK_CONTRACT_REVISE_ROLE_REQUIRED`，已上报主理人编排。
- deferred（已作废）：方案 B `tasks.status` 终态化 + 历史回填（原 gate-card.md `open-01`，由 r2 AC-6 指针防线覆盖，不写 status）。
- 文件所有权：写入仅限上表目标文件（每 step 单文件白名单）；本派工**不写任何源码**。
