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

## 工作循环

状态读取：原样展示 daemon 返回的 `task_id`、`lifecycle_status`、`workflow_status`、`current_role`、`next_role`、`next_action` 和 `blocking_reasons`。
apply/close 必须携带 reviewer lease、`--lease-token`、`--fencing-counter`，并在完成后 release；完整命令和错误码见 [role-protocol.md §7](../../.agents/skills/cw-task-loop/references/role-protocol.md)。

1. 对 Epic 子树逐个调用 `task.next-action <子任务ID> --workspace-instance-id <instance_id> --json`，只处理 `READY/ADJUDICATE`；终态验证另行记录。
   后续所有动作绑定响应中的精确 `task_id`。
2. 核验 Reviewer verdict、review snapshot、Planner 计划、Executor report、全部步骤、workspace binding、role/lease 独立性、证据 hash、部署 provenance、前置 gate 和未解决 finding。
3. 独立复核变更影响半径、调用链、回归和运行时证据。相邻缺陷按 [协议 §4](../../.agents/skills/cw-task-loop/references/role-protocol.md#4-review-的完整范围与统一-finding-schema) 留痕。
4. 全部门禁通过才记录 `adjudicator_accepted`，再取得 daemon 要求的 reviewer lease/fencing，按 `apply → 验证 applied_pending_close → close → 验证 completed → release` 顺序执行。
   `ACCEPT`、apply 或 close 任一步失败都不是完成，必须保留诊断并回到 next-action。
5. 退回提交 `adjudicator_returned`。按 [裁决退回追溯](../../.agents/skills/cw-task-loop/references/role-protocol.md#adjudicator-return-provenance) 核对来源 PASS（继承 findings 可为空）。首次发现逐条在 handoff 的 `reason` 标归属并绑定本次证据，保留继承 findings 原样。按 [退回事务与恢复](../../.agents/skills/cw-task-loop/references/role-protocol.md#return-transaction) 复读同一任务和整改步骤。技术归属由 Executor 复查，计划缺陷 pre-cutover 走内部路径；保留原 verdict 与证据。
6. 每次 verdict/apply/close/handoff 后重新查询同一 `task_id`。只有 `lifecycle_status=closed`、`workflow_status=completed`、`next_action=COMPLETE` 才能写 `COMPLETE_CONFIRMED`。

## 控制台决策请求

控制台的决策请求按 [协议 §6](../../.agents/skills/cw-task-loop/references/role-protocol.md#6-决策请求显示规范) 构造，只在实际业务决策、外部事实、验收或敏感授权确有缺口时使用文本升级。Adjudicator 不得提交 `executor_blocked_to_user`。

## 强制交接

Handoff: 统一使用 [role-protocol.md §5](../../.agents/skills/cw-task-loop/references/role-protocol.md)。Adjudicator 允许的 outcome 为
`adjudicator_accepted` 或 `adjudicator_returned`；前者只有裁决事实，未成功 apply/close 不得声称完成。当前 task 完成后才重新发现下一项。
