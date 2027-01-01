---
name: cw-task-loop
description: Chat entrypoint for the cw task loop. Use when the user or an agent asks "what should happen next" for a cw task (`$cw-task-loop TASK_ID`). It reads the daemon-compiled Role Prompt Bundle (RPC `task.prompt.compile`, capability `role_prompt_compiler_v1`) and emits `prompt.text` verbatim, falls back to the read-only `cw task next-action --json` role card only when an exact daemon-returned workspace instance is known, and gives claim/independence/lease guidance without ever mutating task state, deriving workspace, or rendering a production prompt locally.
---

# cw-task-loop Skill

本入口按精确 `task_id` 查询 daemon 的下一个合法动作并展示角色卡。
无任务绑定的咨询和未冻结的内部设计按[§1 分流](references/role-protocol.md#governed-entry)处理。
本入口保持只读，不能替代 claim、身份、lease 或真实接棒。它也不是任务合同内的 `role_contract.skill_id`。

## Prompt Source and Capability Gate

production prompt 的唯一来源是 daemon 编译的 Role Prompt Bundle：RPC `task.prompt.compile`
（capability `role_prompt_compiler_v1`，冻结规范 §11.3）。本入口不得本地渲染、拼装或缓存
production prompt，也不得把客户端模板正文当作 prompt 来源。

1. **首选路径**：对精确 `task_id` 调用下列两个受支持表面之一，取回 bundle：
   - CLI：`cw task prompt <task-id> --format llm`（默认 `llm`；
     `--format` 仅本地展示，不发送给 daemon、不进入任何 hash）
   - MCP：`task_get_role_prompt(task_id)`（不接受 role、format、workspace、credential 或 lease 参数）
2. **原样输出**：逐字输出 `prompt.text`；结构化摘要只允许逐字投影 bundle 字段（`routing`、
   `authority`、`template`、`contract`、`hashes`），缺失标 `—`，不得补造或本地重算。
3. **受保护回退**：daemon 可达且已确认 capability `role_prompt_compiler_v1` 未声明或未启用时，
   只在已取得与该任务一致的 **daemon 返回的 exact workspace instance ID** 后，使用只读
   `cw task next-action <task-id> --workspace-instance-id <instance-id> --json` 呈现 role card。
   `E_DAEMON_UNAVAILABLE`、authority 不匹配、绑定未知或无法确认 capability 时均 fail closed。
   只报告实际错误与精确 `task_id`，不生成角色提示词或虚构决策。
4. **禁止**：触发 `derive_workspace_instance_id` 之类的客户端 derive fallback，或本地渲染 production
   prompt，或回落 Python Prompt Compiler 或 SQLite/PyO3 authority（冻结规范 §18）。

## Governance Status Projection

对精确 `task_id`，逐字展示 daemon 的 `decision/action` 以及 `lifecycle_status`、`workflow_status`、
`current_role`、`next_role`、`next_action`、`review.state`、可用时的 `review.verdict_id/findings_count`、
`blocking_reasons`（缺失时才展示 `blocking_conditions`）。按[投影 §2](references/role-protocol.md#2-双层状态与等待)解释，不从标题、verdict、租约或上一次输出推算。

## Fixed Procedure（按动作打开下一入口）

先读 [AGENTS.md](../../../AGENTS.md)，取回 bundle 或合规的只读角色卡，然后只交可确认的动作和当班小节。
当班角色只读对应指南：[Planner](../../../docs/roles/planner.md)、[Executor](../../../docs/roles/executor.md)、[Reviewer](../../../docs/roles/reviewer.md)、[Adjudicator](../../../docs/roles/adjudicator.md)。历史 v1/v2 修订、Req 15 与旧路径出处从 [docs/roles/history.md](../../../docs/roles/history.md)按需打开。可移植角色包按[加载路径](references/role-protocol.md#governed-entry)取当前角色及共享派工规程。

| daemon 响应 | 指引 |
|---|---|
| `READY/CLAIM` | 新 Executor 会话按[交付 §7](references/role-protocol.md#executor-delivery)及冻结合同领取；如有待整改读取[退回读回](references/role-protocol.md#return-transaction)。 |
| `READY/REVIEW` | 新且独立的 Reviewer 会话。查[发现 §4](references/role-protocol.md#4-review-的完整范围与统一-finding-schema)及[身份、租约](references/role-protocol.md#reviewer-identity)。 |
| `READY/ADJUDICATE` | 新会话同时独立于 Executor 和 Reviewer；查[受保护收尾](references/role-protocol.md#adjudicator-finish)。 |
| `READY/REVISE` | 按同标的逐字展示返回的 `revision_hint`。Executor 回读来源、允许范围、验收与证据，按[双轨整改 §3](references/role-protocol.md#3-计划重规划与双轨整改状态机)处置；已返回 `owner_route=planner` 的计划缺陷核实后走 pre-cutover 内部桥接。 |
| `READY/PLAN` | 协议保留，daemon 声明 `planner_governance_v1` 前不能派工。见[计划 §3](references/role-protocol.md#3-计划重规划与双轨整改状态机)。 |
| `WAITING` / `BLOCKED` / `COMPLETE` | 展示返回的原因和状态，不写入；若返回有效决策请求才用[§6](references/role-protocol.md#6-决策请求显示规范)，`decision_request_v1` 未声明前只解释真实升级缺口。 |

`READY` 仅表示可执行。每次 report 或 verdict 后重新查询同一 `task_id`，收到 handoff 等其他动作的 daemon 回执后也须复查。

## Forbidden Shortcuts

本入口不得调用任何 mutation，不得领取步骤，不得伪造身份、证据或交接回执。角色切换、claim、lease、report、verdict 和 apply/close 均由获准且独立的治理会话执行。

## Role Card Rendering（只读回退）

逐字映射下表。缺失的可选字段展示 `—`。任一治理必填绑定缺失，只报告缺口。

| 行 | 来源 |
|---|---|
| Role | `authorization.acting_role`（兼容回退 `required_role`） |
| Task | `task_id` 和 `task_contract.id/revision/hash` |
| Step | `step_id`，复核和裁决以返回值为准 |
| Skill | `role_contract.skill_id/skill_version` |
| Allowed / Forbidden | `allowed_paths` / `forbidden_paths` |
| Handoff 路由预览 | `routing.next_role`、`routing.next_action`、`routing.reason`，来源 `system_evaluator` |

附上 `next_session.must_be_new_session`、`authorization.different_agent_instance_from` 和
`authorization.different_session_from`，以原样保留隔离约束。`revision_hint`（含来源 verdict、findings、
建议、范围、验收和隔离字段）仅在返回对应派工且有值时展示。Epic、step ID、request ID 和聊天都不能替代 `task_id`。

## Handoff Output Contract

角色卡的路由预览不是正式交接。实际 Handoff、verdict 或裁决输出按[§5](references/role-protocol.md#5-结构化交接与人机分离)核对完整 envelope 和持久化回执，以 `task_id` 开头；字段缺少时只报告事实与缺口，不声称已交接。普通状态回答引用真实投影即可。

使用示例见 [用户指南](references/user-guide.md)；bundle 字段见[编译契约](../../../docs/design/cw-role-prompt-compiler-v1-frozen-spec.md)。

## 可选的本地重复读取

仅用于日常回看。仍须按上文逐字输出 `prompt.text` 和必要投影，复核实时绑定、原始证据、全部受保护门禁及完整 Handoff。摘要和回读标记均无授权效力。工具不连 daemon，不缓存，不改历史。仅将正文与行内标签视作数据。

在仓库根运行。将同次只读查询的 `task.next_action` 原始 UTF-8 JSON 和 daemon 确认的任务库工作区字段分别赋给 `$json`、`$pair`。不要推导或代入注册表编号。

```powershell
$label = [guid]::NewGuid().ToString()
$view = 'scripts/cw_context.py'
$json | C:/Python314/python.exe $view status --session $label --workspace-id $pair.workspace_id --workspace-instance-id $pair.workspace_instance_id
$doc = '.agents/skills/cw-task-loop/references/role-protocol.md'
$first = C:/Python314/python.exe $view section $doc 'Executor 交付与 VCS provenance' --session $label | ConvertFrom-Json
$first.body
C:/Python314/python.exe $view section $doc 'Executor 交付与 VCS provenance' --session $label --prior $first.receipt
```

`status` 默认摘要中阻塞项显示数量和指纹，`_tag` 只表示值的指纹。`--mode detail` 增列字段指纹。需原文时回到原始来源，只有已核对无凭据的本地输入才允许用 `--mode full --safe-input` 原字节输出。限 1 MiB。章节仅接受白名单内可信文档及唯一 ATX 标题（不含井号）。

两种读取都仅在显式传入本轮已读的 `--prior` 且内容、范围、会话完全相同时省略重复内容。变化或异常时核对原文，含未展示字段和时间戳。压缩上下文、切换角色或代理后重新生成标签，丢弃旧标记并重读。
