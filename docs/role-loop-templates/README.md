# 角色启动指南索引（稳定路径）

现行角色启动指南按稳定路径维护；本目录只保留旧路径跳转与索引，不维护第二份正文。

| 角色 | 现行指南 | 说明 |
|---|---|---|
| Planner | [docs/roles/planner.md](../roles/planner.md) | design-only：`planner_governance_v1` 未声明前没有原生派工 |
| Executor | [docs/roles/executor.md](../roles/executor.md) | 实施、整改、证据与 report |
| Reviewer | [docs/roles/reviewer.md](../roles/reviewer.md) | 独立审查与正式 verdict |
| Adjudicator | [docs/roles/adjudicator.md](../roles/adjudicator.md) | 独立裁决与受保护 apply/close |

- 旧文件 `Callwarden 无人值守循环启动模板：{Planner v1,Executor v4,Reviewer v4,Adjudicator v4}.md` 仅保留轻量跳转到上表，不再承载正文。
- production prompt 的唯一来源是 daemon 编译的 Role Prompt Bundle（RPC `task.prompt.compile`，capability `role_prompt_compiler_v1`）；指南与模板正文都不是 production prompt 来源。
- 历史出处、旧哈希与恢复路径见 [docs/roles/history.md](../roles/history.md)；共享协议见 [role-protocol.md](../../.agents/skills/cw-task-loop/references/role-protocol.md)。
