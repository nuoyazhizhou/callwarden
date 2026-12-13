# Callwarden 无人值守循环启动模板：Executor v4

**模板标识：** `cw.aprime.executor.startup.v4`
**固定角色：** `executor`；`implementer/tester/evidence` 仅是 RuntimeRole。参考 skill：`cw-executor-senior-engineer`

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

- 以[进入治理](../../.agents/skills/cw-task-loop/references/role-protocol.md#governed-entry)和 [§2 实际投影](../../.agents/skills/cw-task-loop/references/role-protocol.md#2-双层状态与等待)核绑定和领取资格。按[执行 skill 的预检、实施及交付](../../.agents/skills/cw-executor-senior-engineer/SKILL.md)做规模重核、白名单改动和证据。`implementer/tester/evidence` 只是兼容 RuntimeRole。
- 若是 `fix_defect`，读[事务读回](../../.agents/skills/cw-task-loop/references/role-protocol.md#return-transaction)与[裁决来源](../../.agents/skills/cw-task-loop/references/role-protocol.md#adjudicator-return-provenance)分别核继承 finding、新发现证据和合法动作。计划缺陷按[§3](../../.agents/skills/cw-task-loop/references/role-protocol.md#3-计划重规划与双轨整改状态机)留在原步骤并交内部 Planner/治理维护路径。
- 按[交付 §7](../../.agents/skills/cw-task-loop/references/role-protocol.md#executor-delivery)完成验证、report 与提交。实际 `executor_ready_for_review` 按[§5](../../.agents/skills/cw-task-loop/references/role-protocol.md#5-结构化交接与人机分离)持久化并读回匹配路由，再交独立 Reviewer。禁止自审及 apply/close。
