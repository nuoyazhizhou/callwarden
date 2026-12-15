# Callwarden 四角色共享协议

本文是 Planner、Executor、Reviewer、Adjudicator 和 `cw-task-loop` 共用的协议索引。
它只定义交接、状态和发现的语义；权限、合同和状态写入仍以 daemon 为唯一 authority。
本文单独维护状态、正式 Handoff 信封、统一 finding schema、退回去重与追溯、租约流程；各角色指南与 Skill 只引用对应原节，不复制字段块或枚举。

> **实现状态与 capability 分层声明（与 daemon 源码对齐）：**
> - **`planner_governance_v1`（未声明）**：Planner 原生派工（`READY/PLAN`、`planning_*`/
>   `replanning_*` 投影）、`planner` Role Contract、`planner_ready_for_execution`/
>   `planner_replan_required`/`executor_replan_requested` 三种 outcome 持久化。
> - **`decision_request_v1`（未声明）**：`decision_request`/`decision.respond` 落库与
>   `waiting_for_decision`/`waiting_for_input` 投影。
> - **`adjacent_relation_v1`（未声明）**：`adjacent_defect → related_to` 自动关联。
> - **当前已实现（无 capability 门禁）**：`reviewer_blocked` 与 `adjudicator_returned` 两种退回均触发
>   daemon 在同一主任务原子追加 provenance-bound `fix_defect`（`task_collab_lifecycle.rs` 现有
>   handoff 事务；verdict 另行提交），任务回到 `in_progress`，Executor 按实际投影领取。两种退回
>   唯一刻意的行为差异是 findings 契约：`reviewer_blocked` 的 block verdict 必须非空，
>   `adjudicator_returned` 的 pass verdict 允许空数组。daemon 自动路径完整可用；但 CLI 无对应命令、
>   MCP adapter 把 `source_findings` 作为字符串透传而 daemon 要求 JSON array，显式入口尚不完整。
>   角色不得改用通用 RPC 或自行投影 `remediation_pending`（详见 §3/§4）。
>
> 上述 capability 未由 daemon 公共 capability 通道声明前：`task.next_action` 不返回 `READY/PLAN`、
> 不 emit `planning_*`/`replanning_*`/`waiting_*`；`task.create`/`--role-contracts` 拒绝 `planner`
> 角色；`task.handoff` 只接受 §5 的已实现六种 outcome。Planner v1 启动模板在此期间为
> **design-only**，不得作为现行派工入口；计划/scope/Contract/架构缺陷按 §3 的 pre-cutover
> 桥接处理，不得由 Reviewer/Adjudicator 直接塞给 Executor 当实现缺陷硬修。客户端不得自行合成
> 规划中状态；缺少 capability 时必须显示 `governance_blocked`/明确错误，并将其作为内部 capability gap 进入修复计划，
> 不得假装可领取，也不得把技术修复责任转给用户。

## 1. 角色边界

| 角色        | 责任                                                            | 交付给                                                              | 现行状态                                      |
| ----------- | --------------------------------------------------------------- | ------------------------------------------------------------------- | --------------------------------------------- |
| Planner     | 澄清目标、复杂度预检、拆分 ownership、冻结 Contract/依赖/验收   | Executor；需要选择时 User/控制台                                    | design-only（`planner_governance_v1` 未声明） |
| Executor    | 实现冻结 scope、整改、回归、证据和 report                       | Reviewer；计划缺陷按 §3 升级                                        | 已实现                                        |
| Reviewer    | 独立复核实现、回归、影响半径和历史相邻缺陷；只提交 PASS/BLOCKED | Adjudicator；实现缺陷 → Executor；计划缺陷按 §3                     | 已实现                                        |
| Adjudicator | 独立核验 Reviewer PASS 及最终门禁；接受后 apply/close，或退回   | complete；退回同事务追加 fix_defect（与 reviewer_blocked 同路径）；显式入口缺口见 §4 | 已实现                                        |

`cw-task-loop` 不是治理角色，只读调用 `task.next_action` 并原样渲染角色卡。`g0-experiment` 是独立的 G0
盲审流程，不并入普通 loop。兼容 RuntimeRole 如 `implementer/tester/evidence` 不继承新的治理权限，
acting role、lease scope 与独立性要求取当前任务投影。


<a id="governed-entry"></a>
### 进入治理前的分流

| 场景 | 允许动作 |
|---|---|
| 未绑定任务的只读咨询 | 可解释规则、引用可核验来源、说明当前缺少的事实。只有经 daemon 确认的精确任务才能生成角色卡；咨询输出不创建任务、身份、租约或正式交接。 |
| 未冻结的内部设计或设计态规划 | 可分析架构、scope、依赖与验收，或对自己的任务树形成内部修复计划。按 design-only 可用范围开展，写入新合同、创建任务和变更绑定必须另走当次授权的建单流程。 |
| 已派发的治理任务 | 从 daemon 精确读回 task、workspace instance、步骤、合同、capability 和当下合法动作。注册同一会话的真实身份，在要求时获取自己的 lease 与 fencing。未绑定或门禁缺失时，停止治理写入，报告精确缺口并按 §2/§3 走内部修复或授权。 |

Epic 可用于发现候选，实际动作绑定单一精确 `task_id`。交接、verdict 或裁决才使用 [§5 完整 envelope](#5-结构化交接与人机分离)，字段缺少时只报告已知事实及缺口，不宣告成功。只读咨询、普通状态更新和内部设计说明直接呈现已知事实。

仓库内当班指南位于 `docs/roles/{planner,executor,reviewer,adjudicator}.md`；只打开当班指南和与当前动作相关的共享章。使用可移植 `callwarden-alm` 时，只读当前角色文件和包内共享 `dispatch-protocol.md`；原生子代理、宿主身份与 Call Warden 注册身份各自核实。Req 15 历史、旧路径与冻结 v1 见 `docs/roles/history.md`，早期启动稿仅在追溯需求时加载。

## 2. 双层状态与等待

客户端不得按标题、verdict 或 lease 自行推算状态，必须展示 daemon 投影：

- `lifecycle_status`：`open → in_progress → review → applied → closed`，是写入门禁。
`workflow_status` 的唯一枚举在本文维护；其他文档只引用本节，不再复制列表：

`queued`、`planning_pending`、`planning_in_progress`、`execution_ready`、`execution_in_progress`、
`replanning_pending`、`replanning_in_progress`、`remediation_pending`、`remediation_in_progress`、
`review_pending`、`adjudication_pending`、`applied_pending_close`、`completed`、`reverted`、
`governance_blocked`、`waiting_for_decision`、`waiting_for_input`、`unknown`。

实现分层（唯一标记处；其他文档禁止复制本列表后再各自标记）：

- **当前 daemon 已实现可 emit**：`queued`、`execution_in_progress`、`remediation_pending`、
  `remediation_in_progress`、`review_pending`、`adjudication_pending`、`applied_pending_close`、
  `completed`、`reverted`、`governance_blocked`、`unknown`（`workflow_status_for()` 实际返回集，
  其中 `unknown` 为未知 `tasks.status` 的兜底值；`open` 任务投影为 `queued`）；
- **协议保留值（daemon 不 emit；归属见顶部 capability 分层）**：`execution_ready`、
  `planning_pending`、`planning_in_progress`、`replanning_pending`、`replanning_in_progress`、
  `waiting_for_decision`、`waiting_for_input`。客户端不得自行合成保留值
  （`execution_ready` 依赖 `planner_governance_v1` 的计划冻结投影）。

当人工选择会改变方案、成本、数据迁移或权限时，daemon 追加 `decision_request`，投影为
`waiting_for_decision`；缺少用户事实或授权时投影为 `waiting_for_input`。**两者均为协议保留行为
（`decision_request_v1` 未声明前 daemon 不落库、不投影）**；pre-cutover 遇到真实多路线决策时，
由当前持棒角色在 handoff/verdict 文本中写明候选与缺口并升级用户，不得伪造 `waiting_*` 状态。升级内容只能是业务决策、外部事实、
验收或敏感授权；技术故障、数据错误、环境故障、Contract/binding 缺失和 daemon 能力缺口必须由内部角色继续修复。
这两种等待都必须展示：`request_id`、问题、候选方案、默认建议、截止/超时策略和不选择的后果。
没有多路线选择时，角色应直接执行唯一安全路径，不能把普通缺陷推给用户。

`READY/PLAN`、`READY/CLAIM`、`READY/REVIEW`、`READY/ADJUDICATE` 只是“可执行”，不是已领取或已完成。
只有 daemon 成功响应才代表事件发生；每次 report、verdict、apply、close 或 handoff 后都要重新查询同一 `task_id`。

## 3. 计划、重规划与双轨整改状态机

Planner 必须回答：目标/非目标、复杂度、ownership、依赖顺序、allowed/excluded paths、不变量、正负验收、
证据与部署门禁、回滚和 successor rule。满足任一条件即默认拆分或重规划：三个以上独立模块；schema+daemon+CLI/MCP/部署跨层；
超过五个步骤；多个独立验收目标；多个 owner；或单个 Executor 无法在原 scope 内安全修复。

### Planner 对自有任务树的治理缺口负责（强制）

任务树创建者或当前 Planner 发现其任务出现数据丢失/垃圾状态、Contract 或 workspace binding 缺失、认证恢复缺口、派工/交接
断链或 daemon/CLI/MCP 能力缺失时，必须将其归类为任务树治理缺陷并主动形成闭合路径。Planner 不得仅以“无现成 RPC”“当前
capability 未声明”或“需要用户手工修复”为终点。

若只有一条安全路径，Planner 应直接修订计划并安排最小的 Executor 实现范围，明确依赖、allowed/excluded paths、幂等键、正负
验收、证据、部署和回滚；没有现成接口本身就是需要补齐的 daemon/client capability gap。只有路线、成本、数据、权限或外部事实确实
存在不可合并的选择时，才升级用户，并提供 A/B/C、推荐项和未选择后果。用户只选择或授权敏感动作，不承担内部数据/合同/派工修复。

Planner 不因此获得超级管理员权限：仍不得直连 SQLite、伪造身份/lease、覆盖历史事件、写生产代码或代替 Reviewer/Adjudicator
裁决。当前 `planner_governance_v1` 未声明时，Planner 的原生派工/交接仍是 design-only；此限制必须如实记录为 capability gap，
并输出精确可执行的 Executor scope，而不是把治理责任转移给用户。

Executor 开工前必须重复复杂度预检。发现原 scope 过大、Contract 缺失或 ownership 相交时，不得先写代码或
创建无 Contract 的嵌套任务。post-cutover（`planner_governance_v1` 已声明）提交 `executor_replan_requested`
进入 `replanning_pending` 交 Planner；**pre-cutover 该 outcome 无法持久化**，不得因此把技术计划缺陷交给用户，
而应记录为内部 capability/governance gap，并由 Planner/维护任务准备可执行的修订或 Executor 实现路径。Planner 修订时保留历史版本，仅追加新 revision；
只有多条合法路线才需要决策请求（`decision_request` 为协议保留能力，pre-cutover 按本节
`waiting_for_decision` 段落的升级方式处理）。

### 双轨整改（按缺陷类别路由，不按方便性路由）

```text
实现缺陷（代码/测试/证据与冻结计划不符）
  → Reviewer 持久化 BLOCKED verdict → 核对 verdict → task.handoff reviewer_blocked
    → daemon 在 handoff 事务内追加 provenance-bound fix_defect
    → 复读同一任务的实际投影与来源关系 → Executor 领取受支持的整改步骤
  → Adjudicator 退回：task.handoff adjudicator_returned
    → daemon 在同一主任务原子追加 provenance-bound fix_defect（与 reviewer_blocked 同路径），
      任务回到 in_progress → Executor 按实际投影领取
    → daemon 自动路径完整可用；CLI/MCP 显式入口不完整（CLI 无命令、MCP findings 契约错配）
    → 重新查询同一 task，按下节核对实际 next_action、fix_defect 和来源绑定

scope/Contract/架构缺陷（计划边界、拆分方式、验收目标、依赖或架构选择错误）
  → post-cutover：replan → replanning_pending → Planner
  → pre-cutover（临时桥接，如实反映 daemon 固定路由）：
      1. Reviewer 用 reviewer_blocked、Adjudicator 用 adjudicator_returned 提交；daemon 原子追加
         fix_defect 并固定路由 Executor。继承 finding 与裁决新发现分别标明 owner_route=planner，载体见 §4；
      2. 两种退回提交后均重新查询同一 task，核对实际动作、对应 Executor step 和来源绑定。
         CLI/MCP 显式入口缺口独立记录；投影缺失时记录精确治理缺口，不得合成 Executor step；
      3. Executor 领取该 fix_defect 后按 owner_route 复查：确认计划缺陷时不得实施代码、
         不得完成该 step，也不得把技术问题升级给用户；携计划缺口、§4 的追溯键及所需 capability 交 Planner/内部治理维护路径。
    该桥接是 pre-cutover 的临时内部修复路径——Reviewer/Adjudicator 不能冒用
    executor_blocked_to_user（from_role 校验拒绝）；`next_role: user` 仅用于真实业务选择、外部事实、验收或敏感授权，不得把技术问题升级用户。
```

<a id="return-transaction"></a>
### 核对退回事务与恢复

`verdict.submit` 持久化 verdict。匹配同一任务及来源 verdict 的 `task.handoff` 持久化退回，并在该 handoff 事务中追加同一任务的 `fix_defect` 及来源关系。Adjudicator 退回引用已存在的 Reviewer PASS，无需另造 verdict。

| 只读回查结果 | 恢复动作 |
|---|---|
| 仅有 block verdict | 先核对 verdict、来源 step 和角色权限。若没有匹配退回且投影允许，原角色只补交 `reviewer_blocked`。 |
| 退回已入账 | 按原 `task_id` 核对事件、来源 verdict、来源 step、整改 `step_id` 和当前投影，再接续 daemon 派工。 |
| 响应丢失 | 先读同一任务的 verdict、handoff 及步骤。若已入账直接接续；确认未落库、角色租约和投影仍允许后，使用原请求 ID 与原参数按受支持入口恢复。 |
| 退回已入账但未找到匹配步骤、来源不符或当前动作未获准 | 保留真实 task、verdict、handoff、source-step 和实际投影，交内部治理排障。 |

按同一 `task_id` 读回 daemon 的生命周期、实际 `workflow_status`、合法动作、整改 step 及其 verdict、handoff、原步骤绑定。退回后回到 `in_progress` 的待领 `fix_defect` 可以投影为 `execution_in_progress` + `READY/CLAIM`。若来源绑定、角色和动作都可核验，即按实际投影领取指定整改步骤；若仅与文档预期枚举不同，另记内部投影偏差。任何分支均保留历史 verdict、handoff 和步骤。不得重复退回、手建 `fix_defect` 或合成 `remediation_pending`。

**Parked remediation step（pre-cutover 无退出路径，如实披露）**：桥接第 3 步中，Executor 确认计划
缺陷后不完成该 fix_defect step，也不得把技术问题改交客户；该 step 将**保持未完成，且协议当前
不提供退出路径**——`workflow_status_for()` 对 `in_progress` + `revise_current_step` 仍投影
`remediation_in_progress`（可派工），`waiting_for_input` 是协议保留值（`decision_request_v1` 未声明，
daemon 不 emit），`step-resolve` 又要求 remediation step 已 done。因此该 step 保持未完成属**预期状态**：
**重复派工不构成新授权**；Executor 重复领取时应引用既有计划缺口事件和 §4 追溯键，继续走内部 capability 修复，
不得重做、不得把技术问题重新升级给用户、不得实施未冻结代码。parked step 的 daemon 终止/取消语义列入
v2 amendment §3.3 未实施清单。

Reviewer 为原 finding 标归属，Adjudicator 为裁决新发现标归属。Executor 按 [§4 追溯键](#adjudicator-return-provenance) 复查两类证据。两条轨道保留原有步骤与证据，计划修订和决策均追加入账。

## 4. Review 的完整范围与统一 finding schema

Reviewer 和 Adjudicator 不只看本次 diff。除任务 scope 外，还要检查调用链、数据/接口不变量、运行时 round-trip、回归和变更影响半径。
发现非本次 scope 的已有问题时不得静默忽略，必须按下方统一 schema 记录为 `adjacent_defect`；
若它阻止当前交付，走 `reviewer_blocked`/`adjudicator_returned`；若不阻止，追加关联整改或 backlog 记录，由 daemon 保持 provenance。

**统一 finding schema（客户端约定，唯一单源；各模板/Skill 只引用本节，不得复制或改写字段列表）：**

| 字段                   | 含义                                                                                               |
| ---------------------- | -------------------------------------------------------------------------------------------------- |
| `id`/`finding_id`      | 唯一标识（daemon verdict 追加时生成）                                                              |
| `severity`             | `error`/`block`/`warn`/`info`                                                                      |
| `scope`                | `in_scope`/`adjacent_defect`/`governance`                                                          |
| `finding_type`         | 类别（如 semgrep、regression、architecture）                                                       |
| `introduced_by_change` | 是否由本次变更引入（相邻缺陷必填）                                                                 |
| `call_chain`           | 受影响调用链（相邻缺陷必填）                                                                       |
| `impact_radius`        | 变更影响半径                                                                                       |
| `root_cause`           | 根因                                                                                               |
| `reproduction`         | 复现证据/命令                                                                                      |
| `impact`               | 影响                                                                                               |
| `minimal_fix`          | 最小修复建议                                                                                       |
| `owner_route`          | **（所有 finding 必填）** 归属：`executor`（实现缺陷）或 `planner`（计划/scope/Contract/架构缺陷） |
| `blocking`             | 是否阻断当前交付                                                                                   |
| `acceptance`           | 修复验收标准                                                                                       |

> **daemon 契约边界（重要）**：上表 14 字段是**客户端约定，daemon 不校验**。daemon 的 findings
> 契约是独立的 3 字段 `[{severity, subject, fact}]`（`db/schema.py` 的 `task_verdict_events.findings`
> 与 `rust_ext/.../verdict_evidence_gate.rs` 的 `VerdictInput.findings`），以不透明字符串落库、零字段
> 校验；`owner_route`、`finding_type`、`scope`、`acceptance` 等字段在 daemon/CLI/server/db 中无落点。
> 14 字段按约定序列化进 3 字段：`severity` 对 `severity`，其余折叠进 `subject`（摘要，含 `owner_route`
> 归属标记）与 `fact`（事实/根因/复现/影响/最小修复）。
>
> **`owner_route` 必填（Reviewer/Adjudicator 侧义务）**：由于 daemon 不校验该字段，省略它在技术上
> 不会被拒绝，因此**提交不含可解析 `owner_route` 的 finding 本身即为 Reviewer/Adjudicator 的交付
> 缺陷**，不是可接受的默认状态。每条 finding 必须在 `subject` 中携带显式归属标记。
>
<a id="adjudicator-return-provenance"></a>
### 裁决退回的来源与去重

- **继承的 finding**。Reviewer 为每条 finding 标明 `owner_route=executor|planner`，包括 PASS 中的建议或相邻缺陷；当前 daemon 三字段载荷以 `subject` 携带归属。两类退回都继承来源 verdict 的原 findings。BLOCKED 的数组必须非空；`adjudicator_returned` 绑定最近的 Reviewer PASS，`source_findings` 可为 `[]`。
- **裁决新发现**。Adjudicator 逐条写入本次 `adjudicator_returned` 的 `reason`，每条标 owner_route，用本次 `evidence_path`、`evidence_hash` 绑定可复核依据。它们不进入继承的 `source_findings`；保留旧 verdict 和原 ID，禁止补造 finding_id。
- **Executor 核验**。先读原 task 和 daemon 加入的整改 step，按 `source_handoff_event_id` 复读真实 handoff、reason 和证据。追溯及去重键为 `task_id`、整改 `step_id`、`source_handoff_event_id`；有 `finding_id` 时再带上。空数组本身允许。如退回只涉及证据缺口，按实际理由与证据核验。理由、证据或归属无法核实才登记内部治理缺口，禁止默认当实现缺陷。确认 planner 归属后按 §3 保持整改步骤未完成并走内部治理维护路径；重复领取引用既有记录。

Executor 先核来源绑定，再按发现类型核归属和证据：

| 情形 | 应读的载体 | 处理 |
|---|---|---|
| 继承的 Reviewer finding | 该条 finding 的 `subject`/`fact`；Reviewer 按前文约定把标记放在 `subject` | 核对显式 `owner_route=executor` 或 `owner_route=planner`。 |
| 裁决新发现 | 已核验来源 handoff 的对应 `reason` 条目及绑定的 `evidence_path`/`evidence_hash` | 从该条 `reason` 确认显式归属，核对其证据。新发现没有继承 finding 的 `subject`/`fact`。 |
| 空 PASS findings、仅指向明确证据缺口 | 同一真实退回的理由和证据 | 按已核实的范围与证据缺口处理。空数组不要求补造 finding 或归属字段。 |

**Fail closed**：来源绑定、可复核证据或应有的归属在对应载体中确实缺失、无效或冲突时，保留未完成步骤并登记内部治理缺口。不能自行推断归属、默认按实现缺陷修，或用 `executor_blocked_to_user` 转给用户。若内部路由无法持久化，登记 capability gap。daemon findings schema 扩展与校验见 v2 amendment §3.3。

**归属即路由**（与 §3 双轨一致）：`owner_route=executor` 的 finding 走 `fix_defect` → Executor；
`owner_route=planner` 的 finding post-cutover 走 `replan` → Planner，pre-cutover 按 §3 临时内部桥接
（Reviewer BLOCKED 与 Adjudicator returned 均由 Executor 复查后进入 Planner/内部治理维护路径，保留未完成的整改 step）。

BLOCKED 不是终点。Reviewer 提交 `reviewer_blocked` 与 Adjudicator 提交 `adjudicator_returned` 后，
daemon 均在同一主任务原子追加带来源 verdict、来源 handoff 与原步骤溯源的
`fix_defect`，按 [实际退回投影](#return-transaction) 接续（**已实现的自动 remediation，无 capability 门禁**；
`task_collab_lifecycle.rs` 自动整改分支匹配两种 outcome）。两种退回唯一刻意的行为差异是 findings
契约：`reviewer_blocked` 的 block verdict 必须非空，`adjudicator_returned` 的 pass verdict 允许空
数组（裁决退回可只指向证据缺口）。daemon 内部自动路径完整可用；但显式入口不完整：CLI 无
`cw task remediation` 子命令，MCP adapter 把 `source_findings` 作为字符串透传而 daemon 要求 JSON
array，该入口没有完成对 handoff event 与 source step 的权威绑定。**"bridge 缺失"仅指 CLI/MCP
显式入口维度，daemon 自动路径不受影响。** 提交退回后必须重新查询；不得改用通用 RPC、伪造整改
step 或自行声称 `remediation_pending`。显式入口闭环属于后续 daemon/CLI/MCP 实现任务。
`adjacent_defect → related_to` 的自动关联才依赖 `adjacent_relation_v1`（未声明前由人工在
finding/ledger 中记录关联）。角色不应只在聊天中留下“blocked”，也不得手工改旧 verdict、旧 evidence 或数据库。

## 5. 结构化交接与人机分离

控制台/远端 worker 通过 task_id 订阅状态和 decision request；聊天文本只是通知，不是 authority。所有角色的交接首字段必须是精确 task_id：

```text
Handoff:
  task_id: <daemon next-action 返回的精确任务 ID>
  step_id: <相关步骤 ID 或 null>
  from_role: planner|executor|reviewer|adjudicator
  outcome: planner_ready_for_execution|planner_replan_required|executor_ready_for_review|executor_replan_requested|executor_blocked_to_user|reviewer_pass|reviewer_blocked|adjudicator_accepted|adjudicator_returned
  next_role: planner|executor|reviewer|adjudicator|complete|user
  next_action: <只针对当前 task_id 的明确动作>
  reason: <根因、证据或合同约束>
  independence_requirement: required|not_required|not_applicable
  request_id: <本次唯一请求 ID>
  report_request_id: <对应 report 请求 ID 或 unavailable>
  evidence_path: <任务证据或 manifest 路径>
  evidence_hash: <SHA-256 或明确 unavailable>
  identity:
    agent_id: <注册 agent ID>
    agent_instance_id: <注册 instance 或显式 unavailable>
    session_id: <当前独立 session>
    model_id: <当前模型>
    role: <当前治理角色>
```

上述字段顺序即规范顺序（`task_id` 首字段，`identity` 末位），本节是 Handoff 结构唯一单源；其他文档
与模板只引用本节，不得复制字段块或维护简化版。

**outcome 实现分层：**

- 已实现（daemon/CLI `task.handoff` 当前接受）：`executor_ready_for_review`、
  `executor_blocked_to_user`、`reviewer_pass`、`reviewer_blocked`、`adjudicator_accepted`、
  `adjudicator_returned`；
- design-only（`planner_governance_v1` 声明后启用）：`planner_ready_for_execution`、
  `planner_replan_required`、`executor_replan_requested`。pre-cutover 发送会得到 daemon 结构化拒绝，
  属预期 fail-closed，不得客户端本地补持久化。

**outcome 权威路由三元组（`from_role → next_role → independence_requirement`；本表为唯一单源，
已实现六种由 daemon `task.handoff` 逐字校验（`expected_route`，见 `task_collab_lifecycle.rs`），
design-only 三种为 `planner_governance_v1` 上线后的目标路由，客户端不得自行发明其他组合）：**

| outcome                                      | from_role   | next_role   | independence_requirement |
| -------------------------------------------- | ----------- | ----------- | ------------------------ |
| `executor_ready_for_review`                  | executor    | reviewer    | required                 |
| `executor_blocked_to_user`                   | executor    | user        | not_applicable           |
| `executor_replan_requested`                  | executor    | planner     | not_required             |
| `reviewer_pass`                              | reviewer    | adjudicator | required                 |
| `reviewer_blocked`                           | reviewer    | executor    | not_required             |
| `adjudicator_accepted`                       | adjudicator | complete    | not_applicable           |
| `adjudicator_returned`                       | adjudicator | executor    | not_required             |
| `planner_ready_for_execution`（design-only） | planner     | executor    | required                 |
| `planner_replan_required`（design-only）     | planner     | executor    | required                 |

`planner_replan_required` 固定 `planner → executor`（Planner 修订计划冻结新 revision 后重新交
Executor）；不得交 User，也不得跳过 Executor 直达 complete。需要用户决策时走 §6 决策请求，
不是改写路由。

字段无法验证时必须 fail-closed，不能声称 ready/pass/accepted。`next_action` 不得写“领取下一个任务”；当前 task 完成后再重新发现。

## 6. 决策请求显示规范

只有以下情形才暂停等待用户/控制台选择：存在两条以上安全但成本、风险或架构不同的路线；需要扩大 scope；需要外部授权；
或事实不足以安全继续。请求必须用清晰选择题，至少包含：

1. 问题与当前 task_id；
2. 候选 A/B（可有 C）及每项影响、风险和验证代价；
3. 默认推荐及原因；
4. 预计下一动作和未选择后果；
5. “以上都不合适/补充信息”的自由文本入口。

没有选择题时，agent 直接沿唯一安全路径推进；不得把身份缺失、可由同角色恢复的 stale claim 或普通代码缺陷伪装成用户问题。

## 7. 命令与已知坑（Windows/PowerShell）

以下是当前仓库的执行纪律，不是新的权限入口；所有写入仍须经过 daemon 和真实 Role Contract。
本仓库在 Windows 主机统一使用 Python 3.14（`C:\Python314\python.exe`，AGENTS.md 规则 42），命令一律为
PowerShell 语法，禁止 Bash 的 `$(...)`、`$VAR` 和未限定的 `python`/`python3`/`py`。

<a id="executor-delivery"></a>
### Executor 交付与 VCS provenance

`task.report` 成功后，按以下顺序执行：

1. `git add <具体路径白名单>`，严禁 `git add .`；
2. `git commit -m "[<task_id>] <scope>: <what>"`，commit message 必须包含精确 task_id；
3. `$COMMIT = git rev-parse HEAD` 取得真实 commit id；
4. 将 `{task_id, commit_id: COMMIT, status: new_in_master, scope, note: "message 内嵌 task_id"}` 追加到
   `cw_task_commit_ledger.json`，再单独提交台账；
5. commit 之后才在已获准刷新的环境尝试 `cw refresh --all` 或项目规定的等价命令；暂缓须留痕。
   若 daemon 返回 `method_not_found: 未知方法: build_full_graph`，必须记录“刷新未完成”，
   不可用 SQLite/旧 CLI 旁路伪造成功。

新增 `.agents/` 文件须按白名单显式暂存，用 `git ls-files .agents` 或 `git show --stat <commit>`
核实已跟踪及入库。禁止用忽略规则排除 `.agents/`。2026-08-28 的跟踪恢复见
`git show 58787776:.agents/skills/cw-task-loop/references/role-protocol.md` 原 §7。

<a id="reviewer-identity"></a>
### Reviewer identity 与 lease

Reviewer 必须使用自己的五字段注册 identity。注册、会话对齐和 instance 语义见 cw-alm 共享源
`kernel/cw-gates.md` 的 **G2 · 身份注册（不会自动注入）**。已安装的 `requirements-cw` 或
`code-review-cw` 可在该包的 `references/cw-gates.md` 查 G2；若当前角色包没有分发此文件，从
已验证的 cw-alm 源库读同一节。五字段为 `agent_id`、`agent_instance_id`、`session_id`、`model_id`
和 `role`，必须和 daemon 登记及当前会话一致。拿不到登记或可信引用时停止受保护写入并报告缺口。

在任务的 canonical 工作区用已核对的 CLI 与真实注册字段执行：

```powershell
cw task next-action <task_id> --workspace-instance-id <instance_id> --json
cw lease acquire <task_id> --role reviewer `
  --agent-id <registered-reviewer-agent> --agent-instance-id <registered-reviewer-instance> `
  --session-id <registered-session-id> --model-id <registered-model-id>
```

实例字段不符时返回 `E_IDENTITY_INSTANCE_MISMATCH`。lease 的 acquire → 使用 → release 必须完整；token 只在进程内使用，不能写入日志、
evidence、ledger 或模板。使用完必须执行（`--token` 必填，identity 与 acquire 时完全一致）：

```powershell
cw lease release <task_id> --role reviewer `
  --token <acquire 返回的真实 token> `
  --agent-id <registered-reviewer-agent> --agent-instance-id <registered-reviewer-instance> `
  --session-id <registered-session-id> --model-id <registered-model-id>
```

无法取得唯一 reviewer lease 时 fail-closed，不借用其他角色身份。

<a id="reviewer-verdict"></a>
### Reviewer verdict 提交（task-bound provenance）

`cw collab verdict` 经统一权威路由 `route_rpc(..., 'GOVERNANCE_WRITE')`（HTTP authority face，
与 `cw lease` / `cw task` 写命令面同一真相源）提交，不再走本地 Unix 传输面。以下参数缺一即
daemon fail-closed；`--view-manifest-hash` 虽在 CLI 为可选，但 daemon 强制非空（缺失/空白在写入前拒绝）：

```powershell
cw collab verdict `
  --task-id <task_id> --step-id <step_id> `
  --contract-id <id> --contract-hash <hash> --contract-revision <n> `
  --role-contract-id <id> --role-contract-hash <hash> --role-contract-revision <n> `
  --snapshot-id <snapshot_id> --view-manifest-hash <hash> --request-id <id> `
  --phase blind_first_pass --overall <pass|block> `
  --attestation "<attestation text>" `
  --agent-id <registered-reviewer-agent> --agent-instance-id <registered-reviewer-instance> `
  --session-id <registered-session-id> --model-id <registered-model-id> --role reviewer `
  --lease-token <reviewer lease token> --fencing-counter <n>
```

`--request-id` 必须在同任务内唯一（幂等键，恢复须保留原请求参数及 ID）；`--findings` /
`--clause-results` 为 JSON 数组字符串。daemon 不可达时输出 `E_GOVERNANCE_WRITE_DEGRADED`
Structured_Reason 并以非零 RC 退出（无本地 SQLite 回退、无静默降级）。

<a id="normal-close-gates"></a>
### 常规关单门禁

关单前按精确 `task_id` 核对 daemon 的状态投影、步骤和关联证据。叶子任务的 `pending`、`blocked` 和未解决 `failed` 触发未完成步骤门禁。失败历史保留；整改完成后，通过 `cw task step-resolve` 核验源失败步骤、已完成的整改步骤和 evidence，再读回同任务、同源步骤的有效 `step_resolved` 事件。`result` 自由文本、口头说明和仅有修复提交无法替代该事件。即使 daemon 读回已解决，仍须核其他步骤与门禁。

无步骤的任务仍要用客观交付与验收证据核实。父任务逐个核查所有子任务均为 `closed`。独立 Adjudicator 复核有效 PASS、证据、角色及租约/fencing，通过受保护的 apply/close 入口；以 daemon 最终投影 `closed/completed` 确认为准。禁止直接操作 SQL、跳过门禁或批量改状态。

<a id="adjudicator-finish"></a>
### Adjudicator 的受保护收尾

先核精确任务、同版 Reviewer PASS、裁决证据及独立性。本人五字段注册身份的 `identity.role` 始终为
`adjudicator`。租约作用域按动作选择。

| 动作 | 本人 lease 作用域 | 凭据 |
|---|---|---|
| `task.handoff` 提交 `adjudicator_accepted` 或 `adjudicator_returned` | `adjudicator` | Handoff 作用域的 token 和 fencing |
| `task.apply`、`task.close` | `reviewer` | 另行领取的 reviewer 作用域 token 和 fencing |

`task.next_action.authorization.lease_role` 在裁决阶段投影 `reviewer`，供 apply/close 使用。Handoff
按发起人的 acting role 校验。分开领取并释放两种作用域，凭据留在本进程，禁止把 raw token 放入聊天、日志或证据。

<a id="adjudicator-handoff-lease"></a>
#### 先持久化裁决交接

显式领取 `adjudicator` 作用域。按 [§5 路由](#5-结构化交接与人机分离)使用本人注册五字段、精确任务/步骤、
稳定请求 ID、report 及证据来源。已接受时参数取 `adjudicator_accepted / complete / not_applicable`；
退回时取 `adjudicator_returned / executor / not_required`，同时按[退回追溯](#adjudicator-return-provenance)核对来源 PASS 和新发现。

```powershell
cw lease acquire <task_id> --role adjudicator `
  --agent-id <registered-adjudicator-agent> --agent-instance-id <registered-adjudicator-instance> `
  --session-id <registered-session-id> --model-id <registered-model-id>

cw task handoff <task_id> --from-role adjudicator --outcome <outcome> --next-role <next_role> `
  --next-action "<current task action>" --reason "<verified reason>" --independence-requirement <requirement> `
  --step-id <source_step_id_or_null_when_stepless> --request-id <stable_request_id> `
  --report-request-id <source_report_request_id> --evidence-path <evidence_path> --evidence-hash <sha256> `
  --agent-id <registered-adjudicator-agent> --agent-instance-id <registered-adjudicator-instance> `
  --session-id <registered-session-id> --model-id <registered-model-id> --role adjudicator `
  --lease-token <adjudicator lease token> --fencing-counter <adjudicator counter>

cw task next-action <task_id> --workspace-instance-id <instance_id> --json
# 校验已持久化的同一 task_id、request_id、outcome 和来源绑定后释放。
cw lease release <task_id> --role adjudicator --token <adjudicator lease token> `
  --agent-id <registered-adjudicator-agent> --agent-instance-id <registered-adjudicator-instance> `
  --session-id <registered-session-id> --model-id <registered-model-id>
cw task next-action <task_id> --workspace-instance-id <instance_id> --json
```

响应丢失时先复读同一任务与 handoff 事件。只有完全匹配的已持久化事件可视为完成，仍需释放自己的 lease。
未找到事件时按入口的幂等规则恢复，使用相同请求 ID 和原信封。无法确认来源或租约归属时停止并留痕，禁止重复退回或改旧事件。
退回成功后按[实际整改投影](#return-transaction)读回 provenance-bound `fix_defect` 并交 Executor，由此结束本次裁决。
只有验收交接已持久化且原作用域已释放，才进入下面的收尾。验收交接本身不改变任务的 apply/close 状态。

<a id="adjudicator-apply-close-lease"></a>
#### 验收后的 apply 与 close

按[关单门禁](#normal-close-gates)复读状态。用受支持的治理入口向 daemon `lease.acquire` 传入精确
`task_id`、外层 `role=reviewer` 和本人的注册 `identity`（其中 `role=adjudicator`）。完成后给
`lease.release` 传入同样的作用域和 identity，加本次 reviewer lease 的 `token`。CLI 的通用 lease
封装会以 `--role` 同时填充 `identity.role`，做不到分别传入时使用支持二者分离的受保护写入口。
身份、作用域、凭据校验均保持开启。

```powershell
cw task apply <task_id> `
  --agent-id <registered-adjudicator-agent> --agent-instance-id <registered-adjudicator-instance> `
  --session-id <registered-session-id> --model-id <registered-model-id> --role adjudicator `
  --lease-token <reviewer lease token> --fencing-counter <reviewer counter>
cw task next-action <task_id> --workspace-instance-id <instance_id> --json
# 确认 applied/applied_pending_close 后，使用同一 reviewer 作用域执行 close。

cw task close <task_id> `
  --agent-id <registered-adjudicator-agent> --agent-instance-id <registered-adjudicator-instance> `
  --session-id <registered-session-id> --model-id <registered-model-id> --role adjudicator `
  --lease-token <reviewer lease token> --fencing-counter <reviewer counter>
cw task next-action <task_id> --workspace-instance-id <instance_id> --json
# 核验 closed/completed，释放本人 reviewer lease 并再读回终态。
```

恢复时遵循当前读回：`applied_pending_close` 只续 close，`closed/completed` 只核验终态与释放。
任一步失败或出现 `E_LEASE_REQUIRED`、`E_LEASE_NOT_FOUND`、`E_LEASE_TOKEN_MISMATCH`、
`E_LEASE_HOLDER_MISMATCH`、`E_LEASE_EXPIRED`、`E_LEASE_FENCING_STALE` 时保留原始错误，先复读动作与
对应作用域的 lease，厘清未完成的唯一动作再恢复。禁止跨作用域复用凭据、借用 Reviewer 身份或越过门禁。
