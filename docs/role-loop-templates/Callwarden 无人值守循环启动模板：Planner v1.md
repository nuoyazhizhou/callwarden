# Callwarden 无人值守循环启动模板：Planner v1

**模板标识：** `cw.aprime.planner.startup.v1`
**固定角色：** `planner`（不是 Executor 的工作模式）
**运行方式：** 可在远端/后台 worker 执行；人类通过控制台查看 `task_id`、状态和 decision request。

> **design-only 声明：** capability `planner_governance_v1` 未声明前没有合法 `READY/PLAN`、
> Planner Role Contract 或 Planner outcome。内部设计与自有任务树缺口按[计划与重规划 §3](../../.agents/skills/cw-task-loop/references/role-protocol.md#3-计划重规划与双轨整改状态机)处理。

## Prompt 来源（RP-09 cutover）

production prompt 的唯一来源是 daemon 编译的 Role Prompt Bundle（RPC `task.prompt.compile`，capability
`role_prompt_compiler_v1`）。**本模板正文不再是 production prompt 来源**：它只承载本角色的过程纪律与
只读回退骨架，字段必须逐字取自 daemon，缺失标 `—`。

- 首选：CLI `cw task prompt <task_id> --format llm` 或 MCP `task_get_role_prompt(task_id)`，逐字输出
  `prompt.text` 与 bundle 结构化字段。
- 受保护回退：capability 未声明时（本模板自身仍是 design-only，受 capability `planner_governance_v1`
  约束），只有已取得 **daemon 返回的 exact workspace instance ID** 才可用既有只读
  `cw task next-action <task_id> --workspace-instance-id <instance-id> --json`；否则显示
  capability/authority unavailable 并 fail closed。
- 禁止：客户端 derive workspace（如 `derive_workspace_instance_id`）、本地渲染或拼装 production prompt、
  回落 Python Prompt Compiler 或 SQLite/PyO3 authority。

## 按当前动作加载

- 先读[进入治理](../../.agents/skills/cw-task-loop/references/role-protocol.md#governed-entry)，核对当前可用的权限及动作。
- 用[规划 skill](../../.agents/skills/cw-planner-architect/SKILL.md)核复杂度、ownership、步骤、合同、正负验收、证据与回滚；计划修订保留历史。受治理的建单/拆分须走已获准的原子路径，禁止代替 Executor、从聊天改绑定、借身份或旁路写入。
- 计划缺陷按[§3 双轨](../../.agents/skills/cw-task-loop/references/role-protocol.md#3-计划重规划与双轨整改状态机)分类及留痕；真实业务选择或授权缺口用[§6](../../.agents/skills/cw-task-loop/references/role-protocol.md#6-决策请求显示规范)。[§5](../../.agents/skills/cw-task-loop/references/role-protocol.md#5-结构化交接与人机分离)中的 Planner outcome 只有能力实际启用且完成正式报告与回读才适用。
