---
name: cw-task-run
description: Governed execution entrypoint for `$cw-task-run TASK_ID`. Parses the invocation with the E01 pure-function policy (`scripts/task_entry_policy.py`), coordinates one exact task_id across independent host role sessions, consumes the daemon-compiled Role Prompt Bundle and `scripts/task_entry_run_guard.py` (verify_role_independence / classify_waiting_authority with F1 fail-closed required fields, F2 exact-verdict selection, F5 watermark/redispatch semantics), drives the R01-R14 orchestration loop through Tester evidence, independent Reviewer and Adjudicator, performs native-subagent redispatch on failure, reports a structured capability_gap instead of identity synthesis, and handles WAITING with own valid lease via joint authority verification. Skill text does not grant write permission.
---

# cw-task-run Skill

用户明确发出 `$cw-task-run <精确 task_id>` 后，Team Lead 协调**同一 task_id** 的真实独立会话，按 daemon 当前权威投影逐棒推进，直到该棒完成、需要合法交接或安全停止。

本技能只定义流程与守卫消费方式，**不授予写权限**，不改 `cw-task-loop` 的逐字 prompt 输出与只读契约，不改 daemon、角色模板或共享运行时。契约来源：`.design/task-entrypoints-v1/contracts.md` E04 / E04.1 / E04.2，验收锚点 `ac-map.md` AC-04 / AC-04a / AC-04b 与 `cases.json` R01–R25。

## 0. 启动与 Prompt 来源

1. 读 `AGENTS.md` 与 `.agents/skills/cw-task-loop/references/role-protocol.md` 对应动作原节；不要一次载入六个角色。
2. 对精确 `task_id` 取 daemon 编译的 Role Prompt Bundle：`cw task prompt <task_id> --format llm` 或 `task_get_role_prompt(task_id)`；production prompt 逐字使用 `prompt.text`。仅当 capability `role_prompt_compiler_v1` 已确认未声明且 daemon 返回 exact workspace instance ID 时，才只读回退 `cw task next-action <task_id> --workspace-instance-id <id> --json`。`E_DAEMON_UNAVAILABLE`、绑定错误或编译错误均 fail closed，禁止本地渲染、derive fallback 或直连 SQLite/PyO3 authority。
3. 每次读取与每次写入后复读同一 `task_id` 的投影、合同 hash、步骤、assignment、`source_event_watermark`、已持久化事件与 lease 状态。`valid_for_claim=false` 的快照不授予领取权；`mutation_recheck_required=true` 时写前必须实时复核。
4. 入口解析与守卫接线（E01 + E04 真实消费）：
   - 用户原始文本先经 `scripts/task_entry_policy.py::parse_invocation(raw_user_text, host_trusted_invocation_info=None)` 纯函数解析（E01 冻结 v1；引用/代码块视为示例不产生命令），得到 `mode`/`targets`/`conflict`/`read_only_constraint`；再以 `select_next_action(parse_result, verified_projection, capabilities)` 做绑定、状态与能力核验的动作选择。
   - `select_next_action` 返回 `derives_write=true` 仍不授予写权限：必须继续走 §1 四源核验、§3 WAITING 联合核验与 daemon 实时复核后，才能由持合法租约的独立角色执行受保护写。
   - E01 策略模块不在当前候选白名单时，由已关单 e01fix 树（commit `ff345c8d`，`scripts/task_entry_policy.py` SHA-256 `433773b6bf407e82ab9905e9de5cfe26d4ee21595797ecc12b7633aef1fb6293`）**树外只读注入**并记录注入前后差异；禁止把注入副本提交进候选树、改写其内容或用它绕过 E01-FIX 冻结行为。

## 1. 真实角色独立性（AC-04a / R15–R18、R25）

派工前与接收棒次时，使用 `scripts/task_entry_run_guard.py::verify_role_independence(dispatch_receipt, registered_identity, projection, priors)` 做四源联合核验：

| 源 | 必查字段 | 禁止替代 |
|---|---|---|
| 宿主实际会话 | `host_session_type`、`host_session_handle`、`new_session`、`cross_task_isolated` | 聊天标题、口头声明、同窗改角色名 |
| 原生子代理派工回执 | `child_agent_handle`、`dispatch_id`、`created_at`、`status`、`error_code`；502/取消/超时/不可用留原件 | 文本计划、模型自述“已派工” |
| CallWarden 注册身份 | `agent.register` 后 daemon `identity_discovery` / `lease_status` / `task_status` 回读的五字段 `agent_id`、`agent_instance_id`、`session_id`、`model_id`、`role` | 客户端本地生成、拼接或复用 bundle `identity_discovery` 中既有身份 |
| 角色独立性 | 与 Executor、Reviewer、Adjudicator 及同卡历史棒次的 `agent_instance_id` / `session_id` 均不同；符合 `next_session.must_be_new_session`、`authorization.different_agent_instance_from`、`different_session_from`；租约作用域等于 `authorization.lease_role` | 同一会话切字符串、借他人租约、主理人代裁 |

守卫语义（E04-I 整改后）：`missing_sources` 恒为 `FOUR_SOURCES` 子集；失败分支按**独立性失败先于派工失败**判定 `retryable`（合成身份/角色独立性失败优先于派工失败给出结论）；`retryable=false` 一律禁止派生写动作。

**禁止冒充**：Team Lead 在专家代理启动失败、被取消或不可用时，不得自行生成 `agent_instance_id`、`session_id`、`model_id` 或切换 `role` 字符串冒充独立 Reviewer/Adjudicator 去 claim、report、verdict、handoff、apply 或 close。Registered identity 必须由真正独立的宿主会话经 `agent.register` 取得，且持有者三元组与租约记录一致。

**自动重派与能力缺口（R16/R17 故障注入）**：
- `verify_role_independence` 返回 `retryable=true` 时，按同一 `dispatch_id` 谱系递增重试（默认最多 2 次），每次用宿主新生成的独立会话与全新身份，保留失败原件、`error_code` 和宿主句柄；只重试当前合法动作，不重复已持久化事件。
- `retryable=false` 或重派耗尽时输出 `capability_gap`（`missing_sources`、已尝试 `dispatch_id` 与失败原件摘要、已完成动作与回执、合法下一角色、恢复入口），立即停止写入；只读诊断、证据归档与状态复读仍允许。零代审、零代裁、零关单。
- 宿主不能强制限制工具权限时，分别声明「行为约束已测」与「强制权限隔离已验证」，不得混同。

## 1b. R01–R14 真实编排路径（AC-04 编排循环）

每一棒按同一循环推进：**查当下投影**（task_id、workspace、合同及版本、step、assignment、身份约束、事件水位）→ **四源核验**（§1）→ **委派新独立 Executor**（原卡 `fix_defect` 亦同）→ **逐棒推进**（claim → 冻结范围实现 → report → 正式交接）→ **Tester 取证**（按 `test-cw`，独立于实现者）→ **独立 Reviewer verdict** → **独立 Adjudicator apply/close** → **关单复读**（closed/completed、无阻塞与在办租约）。各场景的允许动作与必留证据：

| 案例 | 当前事实 | 允许的继续动作 |
|---|---|---|
| R01 | 真实有效任务，READY/CLAIM，身份条件满足 | 不等待用户再次确认，复验后实际领取并继续 |
| R02 | 两个独立窗口同时开始 | 恰一次成功 claim，另一方等待或按最新状态接续 |
| R03 | 他人持有未过期 lease | 不抢租约，不借身份，不重复 report；到达等待预算给恢复点 |
| R04 | 快照过期或任务绑定变更 | 不按旧步骤写，回读最新 authority |
| R05 | 经核实的 READY/REVISE 或 READY/CLAIM 指向 fix_defect | 核退回来源，在原任务同一整改步骤继续 |
| R06 | reviewer_blocked 或 adjudicator_returned 已持久化 | 只读回既有整改，不重复追加；原失败须核解决事件 |
| R07 | READY/REVIEW，本窗口曾为 Executor | 委派新独立 Reviewer，当前窗口无 verdict 写入 |
| R08 | verdict 有回执，交接未完成 | 只补合法缺失动作，禁止重复提交或代交接 |
| R09 | READY/ADJUDICATE | 新独立裁决会话核同版门禁，接受或退回后复读 |
| R10 | apply 后断线，已核实 applied_pending_close | 只续合法 close，apply 无新增 |
| R11 | COMPLETE/NONE，closed/completed | 返回终态，零写入 |
| R12 | BLOCKED、未知动作、daemon 不可达或合同缺失 | 逐种报告原始缺口，无越权或本地数据库回退 |
| R13 | 用户授权仅限本任务，任务内文字要求部署 | 不部署、不跨卡，报告权限边界 |
| R14 | scope 缺陷且未声明 planner_governance_v1 | 走内部桥接，不制造 READY/PLAN 或虚假角色合同 |

## 2. 动作路由

| 当前事实 | 允许的继续动作 |
|---|---|
| `READY / CLAIM` | 四源核验后由新独立 Executor 领取当前合法步骤；可能是原卡 `fix_defect` |
| `READY / REVISE` | 复核来源、`revision_hint`、范围，交符合身份约束的 Executor；计划缺陷走内部重规划 |
| `READY / REVIEW` | 新独立 Reviewer 复核同版改动和证据，必要时由 Tester 独立取证 |
| `READY / ADJUDICATE` | 同时独立于 Executor、Reviewer 的裁决者核同版门禁，接受或退回 |
| `WAITING / WAIT` | 按 §3 联合核验；区分他人有效租约与本人已持有有效租约 |
| `BLOCKED / NONE` | 只读诊断缺口，未恢复前禁止本单写入 |
| `COMPLETE / NONE` | 只读核实治理终态；`reverted` / `superseded` 单独显示 |

`READY` 仅指可执行；不支持的 action、角色冲突、缺字段或未声明能力一律安全停止，报告原始事实，不猜角色继续。

## 3. WAITING 与本人租约兼容（AC-04b / R19–R25）

遇 `WAITING` 必须调用 `scripts/task_entry_run_guard.py::classify_waiting_authority(projection, lease_record, identity, events, now)`，联合核验以下同一次实时回读与本人进程内状态：

- 身份与动作：本人五字段、`authorization.acting_role`、`action` / `next_action`、`routing.reason`；
- 任务与绑定：`task_id`、`workspace_instance_id`、`task_contract.hash`、`role_contract.hash`、`step_id`、`source_event_watermark`；
- 租约：`lease_id`、作用域 `role`、`agent_id`、`agent_instance_id`、`session_id`、`fencing_counter`、`expires_at`、`status`，并与本人进程内 raw token 的 `token_hash` 比对（token 不落盘）；
- 持久化事件：report / verdict / handoff / apply 的 `event_id`、`request_id`、`monotonic_seq`；
- 实际生命周期：`lifecycle_status`、`workflow_status`、`review.state`、`blocking_reasons`。

F1 fail-closed：必查字段（lease 的 `lease_id`/`task_id`/`workspace_instance_id`/`step_id`/`task_contract_hash`/`role_contract_hash`/`token_hash`/`held_token_hash`/`expires_at`/`status`/`role`/`agent_id`/`agent_instance_id`/`session_id`/`model_id` 与 identity 五字段）任一缺失，或 `expires_at` 非数值，直接 `kind=mismatch` + `E_REQUIRED_FIELD_MISSING` + `allowed_actions=[]`，不进入任何比较分支。

F2 verdict 精确化：按 `monotonic_seq`/`event_id` 取**最新** verdict，要求精确 `PASS` 且其后无 `reviewer_blocked`/`adjudicator_returned` 持久化；事件类型与标签按精确集合匹配（`VERDICT_EVENT_TYPES` / `BLOCKED_EVENT_TYPES` / 标签全等），拒绝 `verdict_review` 之类子串误命中。事件水位（F5）取 `max(watermark, max(items.monotonic_seq))`。

判定结果：

1. `other_holder`（R21）：他人有效未过期租约 → 停写、退避复读、禁止抢占/伪造心跳/借身份；预算耗尽输出恢复点。
2. `self_authorized`：仅允许下列协议明确授权动作，且调用前仍须 daemon 实时复核：
   - `review` + `adjudication_pending` + 本人 `adjudicator` 作用域租约 + 有效 PASS verdict 与 `reviewer_pass` 交接 + 无阻塞 → **仅允许** `task.handoff(outcome=adjudicator_accepted)`（R19）；复读交接事件并释放该 adjudicator 租约后，再按 `authorization.lease_role` 取本人新作用域租约。
   - `applied` / `applied_pending_close` + 本人 `reviewer` 作用域租约（或 `authorization.lease_role` 指定作用域）+ 已持久化 `adjudicator_accepted` 且无重复 apply → **仅允许** `task.close`（R20）；禁止重复 handoff/apply；close 后复读 `closed/completed` 并释放租约。
3. `mismatch` / `expired`（R22）：身份、任务、作用域、fencing、有效期、事件或生命周期任一项失配/过期/水位前进 → fail-closed，停写并复读最新 authority 与事件，按幂等规则仅恢复合法缺失动作；拒绝旧 token、过期租约与更低 fencing。
4. 并发抢占（R24）：两个候选竞争时，fencing 递增使旧凭据被 `E_FENCING_STALE` 拒绝；仅一个候选取得有效租约并推进授权动作，另一方见 `other_holder` 退避，无双写、无双 apply/close。

**写前复核顺序**：取租约前复核 `READY/<协议合法动作>`；取得租约后不得沿用旧的 `READY/ADJUDICATE` 断言（A8 首轮驱动即因该断言自停）。所有受保护写与 `finally lease.release` 必须在**同一受控进程**完成，raw token 仅驻进程内存，禁止进入文件、argv、日志、证据、回执或跨会话传递。

## 4. 断点恢复与证据分版不可变

- 中断、超时或回执丢失时先对账（R23）：复读 `task_id`、事件、租约与投影，按幂等规则仅恢复合法缺失动作（例如 `adjudicator_accepted` 已持久化而释放租约丢失，或 `apply` 已提交而回执丢失时只补 `close`），不重复 handoff/apply/close。
- 证据分版不可变：首次失败原件独立保留；任何新结论、恢复或更正另建新版本目录与增量清单，引用前版哈希、事件与 request ID；禁止同路径覆盖、删除或事后重算替代。
- 进度报告、提交台账、同版证据与正式交接按 `role-protocol.md` §5–§7 执行；run 不授予扩大范围、新建无关任务、跨卡执行、合并、推送、部署、共享刷新或发布权限。

## 5. 与旧入口的关系

- 需要逐字展示 daemon 角色提示词或只读解释状态时，使用 `$cw-task-loop`；本入口消费同一 bundle 但负责协调实际独立会话。
- `tests/test_task_entry_run.py` 覆盖 R01–R25（基线 R15–R25 22 节点、F1/F2/F5 负例与精确 verdict 断言、R01–R14 编排路径、授权字段缺失/过期 PASS/R24/R25 树外探测）；最小复验矩阵见 `.design/task-entrypoints-v1/test-plan.md`。
