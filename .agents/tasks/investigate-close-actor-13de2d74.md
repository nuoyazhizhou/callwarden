# 调查报告：T-1795947803585-13de2d74 的 apply / close 执行者

调查方式：只读。使用 `python cw.py ...` 与只读 daemon RPC（`cli.dispatcher.call_daemon`，`op_class='READ_ONLY'`，方法 `task.events`、`lease.list_events`）。未执行任何 apply、close、next、report、lease 写操作、contract-revise、step-resolve 或重启。未直接读取 SQLite。时间均为 UTC。

## 简答

Apply 与 close 都由 daemon 记入同一个 reviewer 租约 `L-45abd00e9989123a`（fencing counter 5）的持有窗口内。该租约属于 `callwarden-alm-adjudicator` / `sess_c18af6be-2caf-4a0c-a444-927caf1e1e77`，获取于 11:41:57，释放于 11:43:00。apply 于 11:42:19 写入，close 于 11:42:49 写入。

这与“adjudicator 从未 apply/close”的前提相矛盾。但 `task_events` 行本身不记录 agent_id 或 session（见下文）。归因依据是租约，不是事件行的身份字段。需要你向 adjudicator 会话核实 11:42 前后的操作记录。

没有发现其他身份对该任务执行过 apply 或 close。任务事件里只有一次 apply（event 19124）和一次 close（event 19125）。

## 证据表

| 项目 | 值 | 来源 / 命令 |
|---|---|---|
| 任务状态 | `lifecycle_status=closed`，`workflow_status=completed`，`next_action=finalize` | `python cw.py task governance-projection T-1795947803585-13de2d74 --json` |
| apply 事件 | event 19124，`review -> applied`，11:42:19，`actor_identity=S-1-5-21-1583625257-826939952-3615027596-1001`，`agent_session_id` 为空，`role=adjudicator` | `call_daemon('task.events', {'task_id':...}, op_class='READ_ONLY')`，结果存于 `.agents/tasks/_events_13de2d74.json` |
| close 事件 | event 19125，`applied -> closed`，11:42:49，同样的 SID，session 为空，`role=adjudicator` | 同上 |
| apply/close 的 reason | 固定文本 `task applied` / `task closed`，无请求 ID，无 evidence | 同上 |
| 持有 apply/close 的租约 | `L-45abd00e9989123a`，role reviewer，`agent_id=callwarden-alm-adjudicator`，`session_id=sess_c18af6be-...`，`model_id=claude-haiku-5.5`，fencing 5，获取 11:41:57，释放 11:43:00 | `python cw.py lease status T-1795947803585-13de2d74`；`call_daemon('lease.list_events', ...)`，存于 `.agents/tasks/_lease_events_13de2d74.json` |
| 其他 reviewer 租约 | `L-cedc44b95f253340`，ctr 4，`callwarden-alm-reviewer-r2recheck` / `sess-reviewer-r2recheck-13de2d74` / model `workbuddy`，10:56:40 到 10:58:31 | 同上 |
| 第一个 PASS 裁决 | `V-7dbee7e50aa17eb27e1b1ad5`，overall=pass，submitted_at 1796036290（10:58:10），落在 L-cedc 窗口内 | `python cw.py task governance-projection ... --json` |
| 失败的 BLOCK 裁决 | `V-613470bb03c74dc39f44227d`，overall=block，submitted_at 1796031827（09:43:47），落在 `callwarden-alm-reviewer`（session `sess_8bc7a7f5-...`）的 L-fafb 窗口内 | 同上 |
| 当前合同 | r2，hash `sha256:1cb61be2…900b`，created_by `callwarden-alm-adjudicator`，created_at 10:36:12 | `python cw.py task contract-show T-1795947803585-13de2d74`；`task_contract` 字段也列出此值 |
| 合同 r2 修改事件 | event 19102，`review -> review`，`task_contract_revised`，10:36:12，identity 为 adjudicator session `sess_c18af6be-...` | `task.events` |
| step-resolve 事件 | event 19103，10:36:40，`step_resolved`，session `sess_c18af6be-...`，step `S-1795947803597-148b3528` 标记为 failed 后清除 | `task.events` |
| step-resolve 的租约 | `L-35e473b28c66c539`，role **executor**，身份是 adjudicator，10:36:30 到 10:36:44 | `lease.list_events` |
| 同时段 reviewer 租约 | `L-4ba7ded0686c266d`，ctr 3，`callwarden-alm-reviewer` / `sess_8bc7a7f5-...`，10:35:55 到 10:36:18 | `lease.list_events` |
| 注册 session 不一致 | `callwarden-alm-reviewer` 注册 session 为 `sess_a0173f3e-fb51-45d8-9de6-9e999dd5bffc`，但租约使用 `sess_8bc7a7f5-0360-46fb-9170-2c26c6f965a8` | `task prompt ... --format json` 中的 `identity_discovery.registered_agents` |
| 其他任务的租约 | 仅 `T-1796043628048-0ec1094d` 有活动租约（executor `callwarden-alm-executor`，session `sess_3417aa15-...`）。其余 `in_progress`/`review` 任务无活动租约，仅有已释放、已过期或无记录的历史租约 | 对 `task list --status in_progress/review` 的全部 27 个任务执行 `lease status` |

事件行中的 `actor_identity` 来源：`task_collab_lifecycle_apply.rs` 的 `handle_task_apply` 把 `owner_key = peer.owner_key()` 写入 `task_events.actor_identity`（约 line 133–150）。INSERT 语句没有写入 `agent_session_id`，所以该字段为空。agent 身份只写入 `action_identities`（`record_action_identity`，`task_collab_shared.rs:160`），本次调查无只读接口可读。

## 候选执行者（按证据强度排序）

1. **`callwarden-alm-adjudicator` / `sess_c18af6be-2caf-4a0c-a444-927caf1e1e77`，租约 `L-45abd00e9989123a` ctr 5。** 最强。apply 与 close 都在该租约窗口内。daemon 的 apply/close 门禁要求提交有效租约 token（`validate_lease_for_mutation`，`task_collab_lifecycle_apply.rs` 约 line 115），因此执行者持有该 token。
   - 局限：事件行本身只有 OS 用户 SID。若该 token 曾被复用或泄露，归因会错。
2. **同一 adjudicator 身份的其他会话或脚本。** 无直接证据。只能通过核实 sess_c18af6be 的操作记录排除。
3. **已排除：** `callwarden-alm-reviewer-r2recheck`（其租约 10:58:31 已释放，早于 apply）；`callwarden-alm-reviewer`（租约 10:36:18 已释放）；`callwarden-alm-executor`（无覆盖 11:42 的租约）；WorkBuddy 会话（仅持有 reviewer 租约 L-cedc，已于 10:58:31 释放，没有 apply/close）。

注意：用户提到的 WorkBuddy 身份 `callwarden-alm-reviewer-r2recheck` 已在 daemon 注册（`inst-reviewer-r2recheck-13de2d74`），不是未知身份。

## 是否绕过 adjudicator 门禁，裁决与合同是否被复核

- **apply 没有绕过裁决门禁。** `require_verdict_or_waiver` 要求 pass 裁决或显式豁免。`task events` 中没有 waiver 事件，因此 apply 使用了通过的裁决。这次 pass 裁决是 `V-7dbee7e5`，由 `callwarden-alm-reviewer-r2recheck` 在其租约内提交。
- **close 的门禁与 apply 相同**（`task_collab_lifecycle_apply.rs` `handle_task_close`）。
- **但 close 发生在 adjudicator 的 reviewer 租约内，且 adjudicator 同时做了 reviewer、executor 两类操作。** 具体包括：contract-revise（10:36:12）、step-resolve（10:36:40，借用 executor 租约 `L-35e4`）、apply、close。这违反 AGENTS.md 的角色矩阵：adjudicator “不得修改实现/证据”，且 step-resolve 应由 implementer 范围的租约执行。
- **PASS 裁决的合同 hash 无法确认。** 只读投影里的 verdict 只有 `verdict_id`、`overall`、`normalized_state`、`submitted_at`，没有 contract hash 或 reviewer identity。该 PASS 提交于 10:58:10，晚于 r2（10:36:12），所以它不可能针对 r1 之前的状态，但是否针对 r2 的 hash，需要读 `task_verdict_events` 才能确认。本调查不能直接读 SQLite。
- **BLOCK 裁决的 finding 1 指向 `owner_route=planner`，并以 r2 为修复。** r2 只追加了 `tests/test_host_process_registry.py` 到 allowed_edit_scope。r2 的 `dependencies` 字段引用了 V-613470bb 的 finding 1。

## 需要你决定的事项

1. **向 adjudicator 会话（sess_c18af6be）核实 11:42:19 的 apply 与 11:42:49 的 close。** 如果不是它执行的，那就要查持有 L-45abd token 的是谁，以及 token 如何泄露。这是唯一能把归因从“租约窗口”变成“确认”的办法。
2. **核实 contract-revise（10:36:12）当时的授权。** 该时刻 reviewer 租约由 `callwarden-alm-reviewer` 持有（L-4ba7，10:35:55 到 10:36:18），但事件身份是 adjudicator。需要确认 daemon 接受的是哪一个租约 token。这可能是身份与租约不一致的缺陷。
3. **决定是否接受 close 的结果。** 建议的做法是：先完成第 1、2 项核实；若 adjudicator 确认执行了 apply/close，则接受结果；若 contract-revise 或 step-resolve 的授权有问题，则先补救，再决定是否保留 closed 状态。`reopen` 与 `step-resolve` 都属于治理写操作，本次调查不执行。
4. **修复建议（不实施）：**
   - `task_collab_lifecycle_apply.rs` 的 apply/close INSERT 应同时写入 `agent_session_id` 与 agent 身份，而不只是 OS SID。这样事件行可以独立归因。
   - 核对 `callwarden-alm-reviewer` 的注册 session（`sess_a0173f3e`）与实际租约 session（`sess_8bc7a7f5`）是否应当一致。
   - adjudicator 不应持有 executor 租约来执行 step-resolve，应加门禁或要求单独的 implementer 身份。
5. 不要因为本报告而重新执行 apply/close。任务已是 closed 终态，任何回退都需要明确批准。

## 附带文件

- `.agents/tasks/_events_13de2d74.json`：`task.events` 的原始输出（474 行，多个 JSON 对象）。
- `.agents/tasks/_lease_events_13de2d74.json`：`lease.list_events` 的原始输出（185 行，14 个 JSON 对象）。
