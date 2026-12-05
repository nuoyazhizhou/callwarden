# REQ-SUPERSEDE-TERMINAL 需求简要（supersede 旧卡终态投影缺口）

- **feature**：`supersede-terminal-state`
- **R 阶段**：R0 澄清 / R1 可视化 / R2 锚定 / R3 契约与门禁
- **生成时间**：2026-12-01 09:57:12 +0800
- **依据 HEAD**：`1f3efd9e155155c15efbcdad320035c75f2756f6`（canonical 仓 `c:/git_work/callwarden`）
- **daemon 部署版本**：`6cdff4b33eb58997442bacfcf066769a057534e6`（2026-12-01 02:03:44）
- **开工判定**：精简链（存量仓功能迭代，技术栈沿用）
- **治理通道**：CLI（`py -3 cw.py`），canonical 工作区 `c:/git_work/callwarden`；`cw status` 返回 `workspace_instance_id=4baea3ff12c2ea5c`、schema_version=61，daemon 可达。
- **身份**：`agent_id=planner-supersede-terminal-bug`，`agent_instance_id=planner-supersede-terminal-bug-inst-b2f2f0aa`，`session_id=sess-planner-supersede-9f51148b2866`，`role=planner`（本会话经 daemon `agent.register` 实时注册，回执见 §7）。

## 1. 复述确认

修复 `task.supersede` 成功后**旧卡在派工投影里仍被当成非终态**的缺口：supersede 只写 `task_supersede_relations` 指针 + `task_supersede_events` + ledger（result 含 `status:"superseded"`、reason、evidence hash），**不改 `tasks.status`**；`evaluate_next_action_inner` 的终态短路只认 `closed`/`reverted`，不查 supersedence 指针 → 旧卡（多为无合同/无 binding 的历史卡）落入规则 1/3/4 → `BLOCKED/NONE`，`task list` 投影为 `governance_blocked`，`next_action=none`，误导后续派工。本次**只建治理单，不改源码、不实现**。

## 2. 根因（已核实到行，均为 HEAD 1f3efd9e 复读）

| 锚点 | 事实 |
|---|---|
| `rust_ext/src/daemon/task_supersede.rs:272-609` `handle_task_supersede` | 成功路径在 `:488` 写 `task_supersede_relations`、`:526` 写 `task_supersede_events`、`:583-597` 写 ledger result（`status:"superseded"` + reason + evidence_hash）；**全文件 grep `UPDATE tasks SET status` 零命中** |
| `rust_ext/src/daemon/task_loop/next_action.rs:1509-1848` `evaluate_next_action_inner` | `:1529-1541` 终态短路仅 `closed`→`complete_outcome` / `reverted`→`terminal_outcome`；注释明确「历史卡——尤其 supersede 收编卡——常缺合同或缺 binding」，但**没有把 superseded 纳入终态** |
| `rust_ext/src/daemon/task_loop/next_action.rs:1569-1579` | `resolve_current_task_contract` 为 `None` → `blocked(...)`，投影 `governance_blocked`（旧卡仍报该状态的直接原因） |
| `rust_ext/src/daemon/task_loop/next_action.rs:972-997` `workflow_status_for` | `action=="NONE" && next_action=="none"` → `governance_blocked`；未知 status → `unknown` |
| `rust_ext/src/daemon/task_collab_lease.rs:264-274` | claim 仅检查 `tasks.status IN ('open','in_progress')`，**不查 evaluator 投影** → 这是「A 方案（写 status）能防重领、B 方案（纯投影）不能」的事实依据 |

## 3. 现场实例与取证

- `SUP-cf3f8ece66eb8a70`：`T-1795513182788` → `T-1795513761767`
- `SUP-c2f060e9a44cd1a4`：`T-1795451985855` → `T-1795466935294`
- 两笔 supersede 回执、终态复读、lease 释放均正常；`task superseded <old_id>` 能正确返回替代关系。
- 取证限制（如实记录）：在 canonical CLI 上对两张旧卡执行 `cw task show` 返回
  `E_TASK_BINDING_MISSING: task=... 缺少 task_workspace_bindings 绑定，拒绝读取；legacy 卡请先执行 cw task attest-legacy-workspace-binding`
  —— 与主理人所述「status 仍 in_progress、list 仍 governance_blocked」一致地指向「无 binding 历史卡」；验收须用治理投影/只读 DB 取证，或先经授权的 attestation，**不为取证据洗白裸卡**。
- 历史印证：11-29 commit `533b84a` 留档 probe 卡因「supersede 需 superseding_id，无替代卡，语义不符」留档不删 —— 指针语义是长期设计现状，本次不是回归。

## 4. 需求条目

| 编号 | 内容 | MoSCoW | 验收 |
|---|---|---|---|
| `REQ-SUPERSEDE-TERMINAL` | evaluator 对存在权威 supersedence 指针的旧卡，在规则 1/3/4 之前投影终态（明确「已替代」与替代卡 id），且不得放宽无合同裸卡的 fail-closed 门禁 | **must** 🔴 | AC-1..AC-5 |

**NFR**：
- 不新增 workflow/action 枚举消费面（`workflow_status` 复用 `superseded` 标签仅供投影，不改 CLI/MCP 判定口径）。
- 不改 `tasks.status`（本单范围），不动 claim/lease/lifecycle 状态机。
- 不改 `task.supersede` 的幂等键、evidence hash、adjudicator role + reviewer lease + fencing 门禁。

## 5. 查重结论（只读）

- `py -3 cw.py task list --limit 500` 全文筛 `supersede|替代|收编`：命中 10 张，**全部 closed/completed**（含 `T-1788675318818-c4b18cfc` SR-01 supersede route authority、`T-1789078476262-2ce6dfc8` cascade_close 豁免被替代卡、`T-1789778288163-d4b7ad34` 等 GOV 收尾登记）。
- 唯一在途相邻单 `T-1796082531996-faf3cc84`（in_progress / execution_in_progress）复读：其 description 明确为 `next_action.rs:workflow_status_for` 的 **review 分支 WAIT 映射**，step#0 已 done（fix `workflow_status_for`），step#1 done（test），step#2 pending（evidence doc）；与本缺口（supersedence 指针终态短路）**不同主题、不同代码分支**，不重复建单。
- 结论：**不存在同主题未关单，可建新单**。

## 6. HEAD 漂移（如实记录）

```
git -C c:/git_work/callwarden rev-parse HEAD
  → 1f3efd9e155155c15efbcdad320035c75f2756f6
git show -s --format='%h %ci %s' 6cdff4b
  → 6cdff4b 2026-12-01 02:03:44 docs(evidence): 补记 01:46-02:03 并发部署事件...
git log --oneline 6cdff4b..HEAD
  → 1f3efd9 docs(evidence): T-1796082531996-faf3cc84 step#0/#1 证据
    9a3c79e [T-1796082531996-faf3cc84] step#0+#1 修复 review 分支漏 WAIT 映射
    91efed0 docs(design): REQ-GATE-HOLDER-REPORT 需求简要
    32ffe64 [T-1796047147842-77046404] step#0 整改：回退同文件 7 处无关重排
```

**漂移影响**：当前 HEAD 比 daemon 部署版本 `6cdff4b` 前进 4 个 commit，其中 `9a3c79e` 已修改本单目标文件 `next_action.rs`（review WAIT 映射）。本单设计基于 **HEAD `1f3efd9e`**，实施时必须在含 `9a3c79e` 的版本上做，避免覆盖相邻单修复；验收需注明代码版本。

## 7. 身份注册回执（原文）

```
AGENT_REGISTER_RECEIPT={'agent_id': 'planner-supersede-terminal-bug', 'status': 'registered', 'owner_key': 'S-1-5-21-1583625257-826939952-3615027596-1001', 'agent_instance_id': 'planner-supersede-terminal-bug-inst-b2f2f0aa', 'client_id': 'workbuddy-cli', 'provider': 'tencent-hunyuan', 'model_id': 'hy4flash-free', 'session_id': 'sess-planner-supersede-9f51148b2866', 'role': 'planner'}
```

## 8. 本单不做

- 不改 `tasks.status`、不做历史数据回填（r2 未决项：`open-01` 原「另立单写 status+回填」作废，改由 AC-6 指针防线在同一单防重领）。
- 不改 `task.supersede` 写路径/幂等键/evidence hash。
- **r2 变更**：为防重领，**触碰 `task_collab_lease.rs`（daemon claim 权威防线）与 `cli/main.py`（CLI 附加防线）**；须经正规 step/contract 修订纳入 allowed_edit_scope 后方可写入，本派工不直接改源码。
- 不为取证给裸卡补 binding / contract（会洗白 fail-closed）。
