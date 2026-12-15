# 角色治理历史追溯

本页保存从 `AGENTS.md` 迁出的 Req 15 历史出处、旧启动模板路径与历史快照，仅供追溯；它不是现行派工入口，也不得替代 daemon 的 Task Envelope、Role Contract 或实时投影。

## Req 15 与 v1/v2 基线

- v1 三角色实施树父任务：`T-1786983366974-8811ccec`（Req 15 三角色治理实施）。
- 完整分期清单：`git show 456278faceca6224c7eb0c911503d63a8a0525b5:AGENTS.md` 中原「Req 15（原三角色基线）治理实施任务树」。
- 冻结 v1 设计：[cw-role-handoff-task-loop.md §7 分期交付](../design/cw-role-handoff-task-loop.md#7-分期交付)（字节级冻结，blob `34668462a8c135e106d32fea869b66cb8eec8a56`，校验器固定核验，不得追加 supersede 指针）。
- 任务基线：[docs/design/tasks.md](../design/tasks.md) 与[需求基线](../design/requirements.md)。
- 现行四角色模型：[v2 修订](../design/cw-role-handoff-task-loop-v2-amendment.md)与[共享角色协议](../../.agents/skills/cw-task-loop/references/role-protocol.md)。

## 旧启动模板与迁移出处

- 原四份启动模板位于 `docs/role-loop-templates/Callwarden 无人值守循环启动模板：{Planner v1,Executor v4,Reviewer v4,Adjudicator v4}.md`，曾带 `**模板标识：** cw.aprime.*.startup.v*` 并冒充现行生产 prompt 来源。现行指南已迁移到稳定路径 `docs/roles/{planner,executor,reviewer,adjudicator}.md`；旧文件仅保留轻量跳转，不再维护第二份正文。
- 生产 prompt 模板位于 `rust_ext/resources/role_prompts/v1/current/` 与 `rust_ext/resources/role_prompts/v1/legacy/`，由 manifest 逐字节钉死，仅供历史 Contract 重放；文档指南不定义生产模板。
- 更早模板（Executor/Planner v1–v3、Reviewer v1–v3、Adjudicator v1–v3）以原始字节归档在 `archive/role-loop/templates/legacy/`，blob id 清单见 `archive/role-loop/templates/README.md`。

## 历史快照（非现行口径）

- 默认绑定快照（commit `289dfa92`）：当时 CLI `cw task create` 与 daemon `task.split` 默认钉 legacy `cw.aprime.*.startup.v1`；MCP `task_create` 旧默认只写 `prompt` 字段、缺 `prompt_template_id`/`prompt_hash`，不构成有效模板绑定，bundle 无法按 exact ID + hash 选模板而 fail closed。现行模板绑定一律以 Role Contract 与 daemon bundle 返回字段为准，不得从本文件、指南名或提交历史推断部署版本。
- RP-09 是历史 cutover 阶段标签，仅在此追溯；现行 Prompt 来源规则见 `AGENTS.md` 与[共享角色协议](../../.agents/skills/cw-task-loop/references/role-protocol.md)。

## 恢复出处

- 2026-08-28 `.agents/` 跟踪恢复提交：`58787776`（原 §7 记录见[共享角色协议](../../.agents/skills/cw-task-loop/references/role-protocol.md#executor-delivery)）。
- 旧 `AGENTS.md` 与旧模板全文可通过 `git show 499d19cdcabf8f5929d6db39b62f2ed3e9376a8b:AGENTS.md` 等 git 对象查看；`499d19cdcabf8f5929d6db39b62f2ed3e9376a8b` 为本轮迁移基线。
