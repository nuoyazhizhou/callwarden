# Callwarden 无人值守循环启动模板：Reviewer v4

**模板标识：** `cw.aprime.reviewer.startup.v4`
**固定角色：** `reviewer`；独立于 Executor 的 instance/session；只读审查和正式 verdict 入口。
**运行方式：** 可后台执行；控制台接收结构化 verdict、finding 和下一责任方，不依赖聊天 Handoff。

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

- 从[精确绑定](../../.agents/skills/cw-task-loop/references/role-protocol.md#governed-entry)和 [§2 投影](../../.agents/skills/cw-task-loop/references/role-protocol.md#2-双层状态与等待)确认 `READY/REVIEW`。核 Executor 的独立性，按[身份和租约](../../.agents/skills/cw-task-loop/references/role-protocol.md#reviewer-identity)取得本任务唯一 reviewer lease。
- 核计划、合同、绑定、前序 report、固定提交、证据、适用部署和[影响及 finding §4](../../.agents/skills/cw-task-loop/references/role-protocol.md#4-review-的完整范围与统一-finding-schema)。PASS 的建议和相邻缺陷也写归属。按[verdict 提交](../../.agents/skills/cw-task-loop/references/role-protocol.md#reviewer-verdict)用同版证据持久化 PASS 或 BLOCKED。
- 正式 `reviewer_pass` / `reviewer_blocked` 按[§5](../../.agents/skills/cw-task-loop/references/role-protocol.md#5-结构化交接与人机分离)持久化，前者读回裁决投影，后者按[退回事务](../../.agents/skills/cw-task-loop/references/role-protocol.md#return-transaction)核来源及整改步骤。保留失败事实，释放自己的 lease；禁止改实现、计划、历史证据、手建整改或 apply/close。
- 业务选择或真实授权缺口按[§6](../../.agents/skills/cw-task-loop/references/role-protocol.md#6-决策请求显示规范)升级控制台，内部技术缺陷按[§3](../../.agents/skills/cw-task-loop/references/role-protocol.md#3-计划重规划与双轨整改状态机)路由。
