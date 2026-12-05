# REQ-SUPERSEDE-TERMINAL · R2 符号锚定表

- 生成时间：2026-12-01 09:57:12 +0800 ｜ HEAD：1f3efd9e ｜ feature：supersede-terminal-state
- **锚定降级声明**：代码图谱 stale（`cw search` 给出 `next_action.rs:1461/943`，源码复读实际为 `:1509/972`）。本表以**源码复读为准**，cw 查询仅作符号存在性与调用关系证据；权威行号在任务 step 的 `target_symbol` 中用符号名而非行号定位。

| 元素 | 判定 | qualified_name / 位置 | 证据 |
|---|---|---|---|
| `handle_task_supersede` | reuse（本单不修改） | `rust_ext/src/daemon/task_supersede.rs::impl TaskCollabStore::handle_task_supersede`（:272-609） | `py -3 cw.py file rust_ext/src/daemon/task_supersede.rs` → `272-609: method handle_task_supersede (public)`；源码 `:488` INSERT relation、`:526` INSERT event、`:583-597` ledger result；`grep "UPDATE tasks SET status"` 零命中 |
| `task_supersede_relations` | reuse（只读新增查询） | 表 `task_supersede_relations(superseded_task_id, superseding_task_id, ...)` | `grep -rn supersed rust_ext/src/daemon` → `task_supersede.rs:488 INSERT`、`task_collab_lifecycle_apply.rs:552 SELECT superseding_task_id`、`task_supersede.rs:1093/997/1019 SELECT` |
| `evaluate_next_action_inner` | **extend** | `rust_ext/src/daemon/task_loop/next_action.rs::next_action.evaluate_next_action_inner`（:1509-1848） | `py -3 cw.py search evaluate_next_action_inner` → 2 命中；`py -3 cw.py callers evaluate_next_action_inner` → `next_action.rs:1859/1944 -> evaluate_next_action`（2 callers）；源码 `:1529-1541` 终态短路只认 closed/reverted |
| `superseded_outcome`（新增） | **new** | `rust_ext/src/daemon/task_loop/next_action.rs::next_action.superseded_outcome` | 与 `complete_outcome`(:1446-1471)、`terminal_outcome`(:1477-1502) 同构；复用 `render`(:1016+) |
| `workflow_status_for` | **extend** | `rust_ext/src/daemon/task_loop/next_action.rs::next_action.workflow_status_for`（:972-997） | `py -3 cw.py search workflow_status_for` → 2 命中；源码 `action=="NONE" && next_action=="none" => governance_blocked`，`_ => "unknown"` |
| `render` | reuse | `rust_ext/src/daemon/task_loop/next_action.rs::next_action.render`（:1016+） | 源码 `:1062` `workflow_status = workflow_status_for(task_status, r.action, r.next_action)` |
| `blocked` / `complete_outcome` / `terminal_outcome` | reuse | 同文件 :1160 / :1446 / :1477 | 源码复读；终态 outcome 用 `next_action="finalize"` 规避 governance_blocked |
| `next_action_test.rs` | **extend**（测试） | `rust_ext/src/daemon/task_loop/next_action_test.rs` | `grep -n "governance_blocked"` → :483/:507/:512/:525；已有 `review_without_contract_still_governance_blocked`(:512) 可作反向断言模板 |
| `_governance_gate`（r2 附加防线） | **extend** | `cli/main.py::_governance_gate`（canonical :16029-16085，调用点 :16630 lease.acquire / :4982 task report） | 源码复读：仅拦 `governance_blocked`；`role=reviewer/independent_reviewer` 放行；daemon 不可达放行（附加保护非单点）。r2 增 `superseded` 拒绝臂 |
| claim status 检查（r2 权威防线） | **extend** | `rust_ext/src/daemon/task_collab_lease.rs::claim_current_step`（:264-274） | 源码复读：`SELECT status FROM tasks WHERE id=?1`；仅 `open`/`in_progress` 放行，否则 `task_conflict`。r2 在 status 检查后查 `task_supersede_relations` 命中即拒 |

## 影响面（cw 查询）

- `evaluate_next_action_inner` 仅 2 个调用方，均在同一文件（`evaluate_next_action`），**不扩散到 CLI/MCP 消费方**。
- 本单不新增符号到 `task_supersede.rs`，写路径零改动 → 不触碰 supersede 幂等与 evidence 门禁。

## 锚定回环结论

R1 图与本表一致：核心改动集中在单文件 `next_action.rs` + 其测试文件，无跨模块大面积 reuse 冲突，无需回 R0/R1 重做。
