# REQ-SUPERSEDE-TERMINAL · ac-map.md（定稿）

- 生成时间：2026-12-01 09:57:12 +0800 ｜ HEAD：1f3efd9e ｜ feature：supersede-terminal-state
- 每条 REQ ≥1 AC；证据位置统一在 `<feature>/evidence/<AC-id>.md`（本派工只建单，证据由 Tester 后续产出，**当前不存在即 AC 未通过**）。

| AC id | 验收条款 | 采集方式 | 证据位置 |
|---|---|---|---|
| AC-1 | 存在 `task_supersede_relations` 指针的旧卡（含两笔 12-01 实例），`evaluate_next_action` 投影 `decision=COMPLETE`、`action=NONE`、`next_action=finalize`、`workflow_status=superseded`、`blocking_conditions=[]`、`prerequisites=[]`，`routing.reason` 含 `superseding_task_id` | 只读 RPC `task governance-projection` / `cw task next-action`（对旧卡）；与 `cw task superseded <old_id>` 对照 | `.design/supersede-terminal-state/evidence/AC-01.md` |
| AC-2 | **反向不放松**：无 supersedence 指针 + 无合同裸卡仍 `BLOCKED/governance_blocked`；`workflow_status_for("NONE","none")` 仍返回 `governance_blocked`（即使 status 标签为 superseded） | 单测 + 投影只读查询 | `.design/supersede-terminal-state/evidence/AC-02.md` |
| AC-3 | 回归：既有 `closed`/`reverted` 终态短路、`review + WAIT → review_pending`（相邻单 `9a3c79e`）、无 contract 裸卡 BLOCKED 断言全部不变；`cargo test` 相关测试集全绿 | `cargo test -p cw_daemon next_action`（或项目等价命令，实施时确认） | `.design/supersede-terminal-state/evidence/AC-03.md` |
| AC-4 | 异常分支：supersedence 表查询失败 → `infra_error` 上抛而非 BLOCKED；替代链成环只看直接指针不递归；超长/非 ASCII id 原样透传无截断 | 单测（GWT 失败分支） | `.design/supersede-terminal-state/evidence/AC-04.md` |
| AC-5 | 版本与消费方核对：实施基于 HEAD `1f3efd9e`（含 `9a3c79e`），未覆盖相邻单 review WAIT 修复；CLI `_governance_gate` 与 MCP 投影消费方按 r2 规则判定：`workflow_status=superseded` 必须触发 executor 写拒绝（r1 描述的「不触发新的写入放行」已被 r2 推翻，见 AC-6） | `git log 6cdff4b..HEAD` 对账 + 消费方只读代码核对 | `.design/supersede-terminal-state/evidence/AC-05.md` |
| AC-6 | **防重领（r2 新增）**：Given 旧卡有权威 `task_supersede_relations` 指针且 `workflow_status=superseded`（非 `governance_blocked`）且 `tasks.status` 仍 `in_progress`，When executor 走 daemon claim 或 CLI `lease.acquire`/`task report`，Then 全部拒绝：① daemon claim 在 status 检查后查指针，命中即 `task_conflict`/专用错误码（**权威防线**）；② CLI `_governance_gate` 对 `workflow_status=superseded` 也拒绝 executor 的 `lease.acquire`/`task report`（**附加防线，不替代 ①**）；When `role=reviewer` 的 `lease.acquire`，Then 仍放行（supersede/contract-bootstrap/contract-revise/attest-legacy-workspace-binding 治理修复前置票不受影响，不得自锁死锁）；When 无指针裸卡，Then fail-closed 行为零变化 | daemon claim 单测（GWT：指针命中+in_progress → 拒；reviewer lease → 放行；无指针裸卡 → 原行为）+ CLI gate 单测 + 两笔 12-01 实例只读投影对账 | `.design/supersede-terminal-state/evidence/AC-06.md` |

## 采集口径

- 证据写「结论 + 关键输出」（命令、断言、可观察行为），不贴全量日志；不得含 token / 个人数据。
- 二进制证据须在同名 `.md` 写明来源与判读结论。
- AC-1 的历史实例若因 `E_TASK_BINDING_MISSING` 无法走 `task show`，改用治理投影只读查询，并在证据中记录该错误原文（见 open-02）。
