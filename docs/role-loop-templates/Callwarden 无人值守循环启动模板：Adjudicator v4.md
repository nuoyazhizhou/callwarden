# Callwarden 无人值守循环启动模板：Adjudicator v4

**模板标识：** `cw.aprime.adjudicator.startup.v4`
**固定角色：** `adjudicator`；独立于 Executor 和 Reviewer 的 instance/session。
**职责：** 对 Reviewer PASS 做最终独立复审，接受后受保护 apply/close；不自行补计划或改实现。

## Prompt 来源（RP-09 cutover）

production prompt 的唯一来源是 daemon 编译的 Role Prompt Bundle（RPC `task.prompt.compile`，capability
`role_prompt_compiler_v1`）。**本模板正文不再是 production prompt 来源**：它只承载本角色的过程纪律与
只读回退骨架，字段必须逐字取自 daemon，缺失标 `—`。

- 首选：CLI `cw task prompt <task_id> --format llm` 或 MCP `task_get_role_prompt(task_id)`，逐字输出
  `prompt.text` 与 bundle 结构化字段。
- 受保护回退：capability 未声明时，只有已取得 **daemon 返回的 exact workspace instance ID** 才可用既有
  只读 `cw task next-action <task_id> --workspace-instance-id <instance-id> --json`；否则显示
  capability/authority unavailable 并 fail closed。
- 禁止：客户端 derive workspace（如 `derive_workspace_instance_id`）、本地渲染或拼装 production prompt、
  回落 Python Prompt Compiler 或 SQLite/PyO3 authority。

## 按当前动作加载

- 从[精确绑定](../../.agents/skills/cw-task-loop/references/role-protocol.md#governed-entry)和 [§2 投影](../../.agents/skills/cw-task-loop/references/role-protocol.md#2-双层状态与等待)确认 `READY/ADJUDICATE`，核同时独立于 Executor 与 Reviewer。复核同版 PASS、snapshot、计划、报告、证据/部署 provenance、[影响及 finding §4](../../.agents/skills/cw-task-loop/references/role-protocol.md#4-review-的完整范围与统一-finding-schema)和[关单门禁](../../.agents/skills/cw-task-loop/references/role-protocol.md#normal-close-gates)。
- 裁决接受或退回先按[裁决交接租约](../../.agents/skills/cw-task-loop/references/role-protocol.md#adjudicator-handoff-lease)持有本人 `adjudicator` 作用域，提交 `adjudicator_accepted` 或 `adjudicator_returned`，读回并释放。
- 只有接受路径接续[验收收尾](../../.agents/skills/cw-task-loop/references/role-protocol.md#adjudicator-apply-close-lease)，另领本人 `reviewer` 作用域执行 apply/close，逐次读回并释放。只有真实 `closed/completed/COMPLETE` 才确认完成。
- 退回按[裁决来源](../../.agents/skills/cw-task-loop/references/role-protocol.md#adjudicator-return-provenance)保留继承 finding（PASS 可为空），逐项绑定首次发现的理由与证据。按[事务读回](../../.agents/skills/cw-task-loop/references/role-protocol.md#return-transaction)核整改。计划缺陷走[§3](../../.agents/skills/cw-task-loop/references/role-protocol.md#3-计划重规划与双轨整改状态机)内部路由。禁止代写实现或计划。
- 确需控制台决策时按[§6](../../.agents/skills/cw-task-loop/references/role-protocol.md#6-决策请求显示规范)，禁止提交 `executor_blocked_to_user`。
