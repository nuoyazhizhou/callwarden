# 跨角色独立性门禁设计（adjudicator-independence-gap）

- 任务：T-1796038874622-34ae9ae4（治理缺口：同一 agent 跨角色持有 lease 破坏独立性）
- 状态：design（step#0）
- 依据：`.agents/tasks/planner-contract-author-visibility.md` §5、本任务描述、`task_leases` 实测记录
- 日期：2026-11-30

## 1. 问题定义与证据

### 1.1 门禁缺口（代码证据，逐处核实）

| # | 缺口 | 位置 | 现状 |
|---|---|---|---|
| G1 | lease acquire 只禁止同 task+**role** 双活，不查该 agent_id 在本任务的**历史角色** | `rust_ext/src/daemon/task_loop/lifecycle_lease.rs:1040-1099` | 仅 `ERR_LEASE_ACTIVE_EXISTS`（同 role 双活）；历史 role 无检查 |
| G2 | reviewer 独立性只查 reviewer 与 creator | `rust_ext/src/cli/task.rs:3219-3234` `validate_independent_reviewer` | 仅 `reviewer != creator`；不查 reviewer 与 executor/implementer 历史的关系 |
| G3 | verdict 门禁只校验 acting role + lease/fencing + step binding | `rust_ext/src/daemon/task_loop/verdict_evidence_gate.rs:448-456` | 不校验提交者与 executor 历史的独立性 |
| G4 | `task_recent_holders` 仅用于 prompt 展示 | `context.rs:256-299` | 非门禁 |
| G5 | `identity_policy=legacy_identity_v1`，同一 agent_id 可注册多个角色 | `agent_registrations` 实测 | 注册层不构成独立性约束 |

### 1.2 实际发生的跨角色事件（`task_leases` 实测，2026-11-30）

**T-1795947803585-13de2d74**（F-3）：agent_id `callwarden-alm-adjudicator` 在同一任务内先后持有：

- `L-35e473b28c66c539` role=**executor**（step-resolve 走 daemon 硬编码的 implementer/executor 作用域）
- `L-45abd00e9989123a` role=**reviewer**（fencing=5）

即同 agent_id 在同一 task 跨 implementer 类与 reviewer 类两个角色簇持 lease——G1/G2/G3 均未拦截。

**T-1795947804163-364dfa60**（F-4）：`L-2afe33264f58f5da` role=reviewer、agent_id=callwarden-alm-adjudicator；且 apply/close 事件（19132/19133）由身份复用方以 adjudicator 注册身份执行。身份复用（会话唯一性）是**相邻独立缺口**，本文档只记录关联，不在本题处置（见 §7-3）。

### 1.3 危害模型

同一操作者先实现、后自审/自裁决 → 审查形同虚设；身份复用使归属不可审计。当前唯一防线是流程约定（派工文本声明角色分离），已被证明可被绕过（G5 + 派工文本明文传递身份）。

## 2. 目标与非目标

**目标**：同一 task 内，已持有 implementer 类角色（`executor`/`implementer`）lease 的 agent_id，不得再持有 governance 类角色（`reviewer`/`adjudicator`）lease；verdict 提交者与 apply/close 的 reviewer lease holder 同样受此约束。fail-closed。

**非目标**：

- 会话唯一性证明 / 一次性凭据（身份复用缺口，另立任务）
- 跨 task 全局独立性（只做 task 内）
- creator 独立性（已存在，`validate_independent_reviewer`）
- governance→implementer 方向的一刀切禁止（现网 step-resolve 硬编码 implementer 作用域，见 §4.4 与 §7-2）

## 3. 方案对比

| 方案 | 做法 | 取舍 | 结论 |
|---|---|---|---|
| **A. acquire 时前置拦截 + verdict/apply 复检（推荐）** | lease acquire、verdict submit、apply/close 三入口同查历史 role 集 | 拦截最早；一处判定函数三处复用；历史数据已在 `task_leases`，无需新表 | **采纳** |
| B. 仅 verdict/apply 事后拦截 | 不改 acquire | 拦截太晚：lease 已落账，需回滚治理事件，成本高且账本噪声 | 否决 |
| C. agent_registrations 单角色绑定 | 一个 agent_id 只许注册一个 role | 破坏性迁移（现网同 agent 多角色注册已是运行事实）；且不防"注册多身份实为同一操作者" | 否决 |
| D. 仅流程约定 | 文档+派工纪律 | 现状即 D，已被证明失效（§1.2） | 否决 |

## 4. 推荐方案设计

### 4.1 判定函数

```rust
// lifecycle_lease.rs（或独立模块）
fn validate_cross_role_independence(
    tx: &Transaction, workspace_id: i64, task_id: &str,
    agent_id: &str, target_role: &str,
) -> Result<(), LifecycleDomainError>
```

- `target_role ∈ {reviewer, adjudicator}` 时：查 `task_leases` 中同 `workspace_id + task_id + agent_id` 的历史行，若存在 `role ∈ {executor, implementer}`（任意 status，含 released）→ 返回新错误码 `E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE`。
- 方向性：**implementer 类 → governance 类禁止**；反向（governance→implementer 类）v1 **不拦截**（step-resolve 工作流依赖，见 §4.4），但要求调用侧在治理事件中记录 rationale。
- 匹配键：`agent_id`（注册身份主键）。session 漂移不构成规避——同一 agent_id 换 session 仍被拦。

### 4.2 三处接入点

1. **lease acquire**（`lifecycle_lease.rs` acquire 校验段，双活检查之后）：G1 补全。
2. **verdict submit**（`verdict_evidence_gate.rs`，§2 author=reviewer 检查之后）：对 `input.agent_id` 做历史独立性检查——即使 lease 校验通过（lease 是他人合法持有），提交者 agent_id 也不得有本 task implementer 历史。G3 补全。
3. **contract-revise / apply / close 的 reviewer holder 检查**（`task_collab_lifecycle_ops.rs::validate_reviewer_lease_for_adjudication`）：在现有"三者分离"之外，追加 holder agent_id 无本 task implementer 历史。G2 补全。

### 4.3 豁免机制

v1 **不做运行时 override**。确需豁免时：走 append-only 治理事件（`governance_exception`，含 task_id/agent_id/roles/rationale/批准人），由后续版本决定是否消费该事件。理由：override 通道本身就是绕过面，先让 fail-closed 生效一个版本，观察豁免需求是否真实存在。

### 4.4 关联设计债务（不在本任务实施，须登记）

`handle_task_step_resolve`（`task_collab_lifecycle.rs:1077-1084`）硬编码 implementer 作用域校验 lease，迫使 governance 角色借用 implementer lease（§1.2 的直接诱因之一）。建议后续任务将 step-resolve 的 lease 作用域语义化为 `planner`（该动作本属 planner 治理修复），从需求端消除反向借用的动机。

### 4.5 测试计划（负向 4 组 + 正向 3 组）

负向：①同 agent executor(released)→reviewer acquire 拒绝；②同 agent executor→adjudicator verdict 拒绝；③同 agent implementer→apply 的 reviewer holder 拒绝；④换 session 同 agent_id 仍拒绝。正向：⑤不同 agent 全链通过；⑥无 implementer 历史的 reviewer 正常 verdict；⑦现有 200 任务的 lease/verdict 回归（`cargo test` lease/verdict 过滤集）不回归。

## 5. 已发生事件的处置（需主理人裁决，本文档给出建议）

**F-3 的 PASS V-7dbee7e5 与 contract r2：建议追认，不作废。**

理由：

1. **实质独立性成立**：实现（callwarden-alm-executor）、评审（callwarden-alm-reviewer / -r2recheck）、裁决（callwarden-alm-adjudicator）三者 agent_id 互不相同；verdict 由独立 reviewer 提交，非自审。
2. **违规形态是"lease 作用域借用"而非"实质自审"**：借用诱因是 daemon 硬编码（step-resolve=implementer scope、contract-revise 需独立 reviewer holder）叠加派工模板错误，操作者按 daemon 权威纠错所致；门禁上线后此类形态将被直接拦截（§4.2-1/3）。
3. **成本收益**：作废重评需重走 review→验收→裁决全链（约 1 小时级 agent 工时），结论大概率不变；追认 + 账本留痕保留完整审计线。

追认方式：本设计落地后，追加 `governance_exception` append-only 事件，逐条记录 F-3 的 L-35e473b28c66c539 / L-45abd00e9989123a 与 F-4 的 L-2afe33264f58f5da，rationale 引用本节。

**F-4 的身份复用（19132/19133 未知执行方）：不在本文档处置**——该缺口是会话唯一性（daemon 无法证明"持注册身份者即注册时会话"），修复方向是绑定会话唯一性证明或一次性凭据，建议另立任务并在其中一并处置该两事件。

## 6. 异常场景矩阵

| 场景 | 期望行为 |
|---|---|
| 同 agent，executor lease released 后 acquire reviewer | 拒绝（E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE） |
| 同 agent，executor lease released 后提交 verdict | 拒绝（同上） |
| 同 agent，换 session_id 规避 | 仍拒绝（按 agent_id 匹配） |
| 不同 agent 的正常交接 | 通过 |
| reviewer 历史 → acquire executor（step-resolve 工作流） | v1 放行，要求治理事件记录 rationale |
| 并发双 acquire 竞态 | 现有事务 + fencing counter 保证，不新增窗口 |
| task_leases 历史含 legacy 脏数据（如非数字 workspace_id 时代） | 判定按 `agent_id + task_id` 匹配，与 workspace 脏数据无交集；实现时加回归测试 |
| governance_exception 事件被伪造 | 事件为 append-only 且要求 adjudicator 身份 + lease；v1 信任该层（与现有 verdict 同级信任） |

## 7. 未决项（已裁决，2026-11-30 20:53 主理人拍板）

1. **已发生事件处置**：✅ **追认**（采纳 §5 建议，不作废 V-7dbee7e5 与 r2；governance_exception 留痕随实现批次落地）。
2. **step-resolve lease scope 语义化**：✅ **同批实施**——与独立性门禁同一实现任务交付，门禁 v1 不需要 §6 的反向放行行作为长期状态（实现期间以测试开关保证既有工作流不回归）。
3. **身份复用缺口**：✅ **另立任务**（按 §5 处置建议，不并入本任务；F-4 的 19132/19133 事件在该任务处置）。
4. **实现批准**：✅ **放行**（Rust 重建 + daemon 重启获准，随实现任务的验收步骤执行）。

## 8. 实现任务草案（已获批准，2026-11-30）

- 类型：implement（**同批含 step-resolve lease scope 语义化**）
- 白名单：
  - `rust_ext/src/daemon/task_loop/lifecycle_lease.rs`（判定函数 + acquire 接入）
  - `rust_ext/src/daemon/task_loop/verdict_evidence_gate.rs`（verdict 接入）
  - `rust_ext/src/daemon/task_collab_lifecycle_ops.rs`（reviewer holder 检查扩展）
  - `rust_ext/src/daemon/task_collab_lifecycle.rs`（step-resolve lease scope 语义化：implementer 硬编码 → planner，§4.4）
  - `rust_ext/src/daemon/task_loop/lifecycle_lease_test.rs` 及相应测试文件
- 排除：contract hash 计算、governance projection 展示字段、identity_policy、MCP schema、legacy 模板。
- 验收命令：`cargo test lifecycle_lease` / `cargo test verdict` 过滤集；§4.5 全组用例（含 step-resolve 新 scope 的负向/正向）；`py -3 cw.py task list` 投影回归。
- 证据：命令输出 + sha256 落 evidence 目录。
- 回滚：revert 单提交；新错误码为增量，旧客户端不受影响。
- 交付附带：`governance_exception` 留痕事件（F-3 追认，§5）随本批次实现落地。

## 9. 生产接线修订（2026-11-30，BLOCKED verdict 后增补）

- 任务：T-1796043628048-0ec1094d（本设计落地实现任务）
- 触发：独立 Reviewer BLOCKED verdict **V-69e1a709e952eab563f8c5e8**（contract r2，event 973，3 条 blocker 全部 owner_route=planner）；主理人已独立核验属实（三个生产 store 文件对 `cross_role_independence` 的引用数为 0，2026-11-30 grep 实测）。

### 9.1 三层架构差异（缺口根因）

实现批次把三入口门禁落在了 **task_loop 域层**（`lifecycle_lease.rs::write_acquire`/`verdict_evidence_gate.rs::write_domain`），但 daemon 生产 RPC 实际走 **TaskCollabStore 层**，两套入口同构异体：

| 概念 | task_loop 域层（有门禁） | TaskCollabStore 生产层（无门禁） |
|---|---|---|
| lease acquire | `lifecycle_lease.rs:946 lease_acquire` → `:1068 write_acquire`（判定在此） | `dispatch.rs:3789` → `task_collab_lease.rs:1268 handle_lease_acquire`（双活/回收检查 + INSERT，全文无判定） |
| verdict submit | `verdict_evidence_gate.rs:351 submit_verdict` → `write_domain(:413 起，判定 :461)` | `dispatch.rs:2253/:3798` → `task_collab_verdict.rs:7 handle_verdict_submit`（全文无判定） |
| 公共路由 | `task_loop/route.rs:52-55` 仅开放 task.create / public_promote；`dispatch.rs:4065` 注明 1D3B 已移除 shim | 生产 `lease.acquire`/`verdict.submit` 全部路由到 store handler |

**后果**：`lease_acquire`/`submit_verdict` 的唯一上游引用均为测试文件（lifecycle_lease_test.rs / verdict_evidence_gate_test.rs / next_action_test.rs）；生产调用方不可达 task_loop 门禁。有本 task implementer 类历史（含 released）的 agent_id 仍可经 `cw lease acquire` 取 reviewer/adjudicator lease、经 `verdict.submit` 提交 verdict——§4.2-1/2 两入口在生产面实质未生效。

### 9.2 §4.2 接入点表修订（真实生产接入点）

| # | §4.2 原接入点（r1/r2 已落） | 生产真实接入点（r3 增补范围） | 修好条件 |
|---|---|---|---|
| 1 | `lifecycle_lease.rs` write_acquire（域层，无生产调用方） | `task_collab_lease.rs::handle_lease_acquire`：双活/回收检查之后、INSERT 之前接入同判定；workspace_id 经 `task_bound_workspace_id` 解析，None 时按 task_id+agent_id 匹配（§6） | 生产 RPC `cw lease acquire`：有 executor released 历史的 agent_id acquire reviewer → `E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE` |
| 2 | `verdict_evidence_gate.rs` write_domain（同上） | `task_collab_verdict.rs::handle_verdict_submit`：reviewer-role 检查之后、validate_lease_for_mutation 之前接入同判定 | 生产 RPC verdict.submit 复现拒绝 |
| 3 | `validate_reviewer_lease_for_adjudication` 扩展（contract-revise 面，已生效） | `task_collab_lifecycle_apply.rs::handle_task_apply(:125)/handle_task_close(:233)`：现仅 `validate_lease_for_mutation("reviewer")`，从不调 `validate_reviewer_lease_for_adjudication`——改走之或同事务追加 holder agent_id 历史判定 | apply/close 拒绝有 implementer 历史的 reviewer lease holder |

**测试要求（💭 finding）**：现有负向①②断言在 task_loop 域层（无生产调用方），回归防护缺位——修复须对 `handle_lease_acquire`/`handle_verdict_submit` 补 **store/RPC 级**负向用例（同型：released executor→reviewer acquire 拒；executor 历史→verdict 拒）。

### 9.3 相邻缺口与事实修正（非阻塞）

- 🟡 `task_loop/bootstrap_review_bridge.rs:384` 直插 active reviewer lease，独立性仅比 reviewer 与 executor 的 agent_instance_id/session（:340-350），不比 agent_id 历史；该 lease 可直接用于 apply/close。冷启动 legacy 面、`introduced_by_change=no`，随门禁扩展统一覆盖，登记 follow-up。
- 🟡 `identity_policy_repair` 通道（`task_collab_contract.rs:81`）有 reviewer lease 校验但无跨角色历史检查——role worker 凭证面，同上登记 follow-up。
- ℹ️ 事实修正：contract-bootstrap 的 legacy 与 role_worker_v1 双路径均无条件经 `task_collab_contract.rs:941` `validate_reviewer_lease_for_adjudication`（该校验在 identity policy 路由 :950 之前）——r1 排除项第 4 条中 bootstrap(:958) 的描述与代码不符，已在评审留痕修正；identity_policy_repair 的排除成立。

### 9.4 scope 修订与执行路由

- **scope**：r3 在 r2 五文件基础上增补 `task_collab_lease.rs`、`task_collab_verdict.rs`、`task_collab_lifecycle_apply.rs`（见 contract r3 envelope；risks 同步增补生产接线回归风险）。
- **路由**：普通整改沿原任务 fix_defect 流转，不得建 child task（`task_collab_lifecycle.rs:1546-1550`）。执行链：adjudicator 执行 contract-revise r3 → reviewer 以 reviewer lease 发 `cw task handoff --outcome reviewer_blocked --step-id null`（daemon 原子绑定权威 block verdict 并创建 provenance-bound fix_defect，task review→in_progress，`task_collab_lifecycle.rs:1551+`）→ executor 认领 fix_defect（`task_collab_lease.rs:313/:356`：reviewer_blocked 允许 task-level remediation）→ 接线 + store 级负向测试 → report 回审。备选 `task.remediation.create` 为 RPC-only（无 CLI 子命令）且要求非空 source_step_id，本场景为 task-level findings，不首选。
- pre-cutover 边界：本路由全部走 daemon 既有受支持路径（handoff/remediation/contract-revise），不依赖 `executor_replan_requested` 持久化能力，无治理缺口登记需求。
