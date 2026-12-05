# REQ-SUPERSEDE-TERMINAL · r1→r2 contract 修订治理证据清单

- 生成时间：2026-12-01 ｜ feature：supersede-terminal-state ｜ task：T-1796090376982-888a4f2c
- 修订：Task Contract r1 → r2（append-only）
- 修订原因：用户裁决「现在就防重领，不然会有问题」，原 open-01「等实证再另立单」作废，防重领纳入同一单。

## 1. 风险链源码复核（本角色只读复读，逐条可复核）

| # | 锚点 | 复读结论 |
|---|---|---|
| 1 | `cli/main.py:16029-16085` `_governance_gate` | 仅当 `workflow_status=="governance_blocked"` 拒绝；`!=governance_blocked` → `return None` 放行；`role in (reviewer, independent_reviewer)` → 放行；daemon 不可达/非 dict 投影 → 放行（docstring 明说「附加保护，不是新单点」） |
| 2 | `cli/main.py:16630` / `cli/main.py:4982` | lease.acquire 与 task.report 均调用该门禁 |
| 3 | `rust_ext/src/daemon/task_collab_lease.rs:264-274` | claim 仅检查 `tasks.status in ("open","in_progress")`，不查 evaluator 投影/指针 |
| 4 | 方案 A 投影 | 旧卡 `workflow_status=superseded`（非 governance_blocked）→ 解除 CLI 门禁 → executor lease.acquire 放行 → daemon claim 放行 → 旧卡（status 仍 in_progress、无 contract/binding）被重领 |

## 2. 现场实例只读复读（如实记录，不洗白裸卡）

- `SUP-cf3f8ece66eb8a70`（T-1795513182788→T-1795513761767）、`SUP-c2f060e9a44cd1a4`（T-1795451985855→T-1795466935294）：r1 设计材料记录了当时的 supersede 回执与「task superseded 查询正确」。
- **本轮复读结果**：`cw task superseded <old_id>` 返回 `Task ... is not superseded by any task`；直接 RPC `task.superseded_by` 返回 `{"found": false}`；`cw task governance-projection <old_id>` 报 `E_TASK_BINDING_MISSING`。
- 该差异不影响风险链的代码层结论（门禁放行与 claim 放行是确定性代码路径），但 AC-1/AC-6 的历史实例取证需 Tester 确认数据源差异，不得据此给裸卡补 binding/contract。

## 3. contract 差异摘要（r1→r2）

- `revision`: 1 → 2；`supersedes_revision`: 1；`supersedes_contract_hash` 锚定 r1 hash。
- `objective`: 追加防重领风险链与配套修复说明（daemon 权威防线 + CLI 附加防线）。
- `acceptance_clauses`: 3 → 6，新增 AC-6（防重领），并重整 AC-1..AC-5 为独立条目。
- `allowed_edit_scope`: 3 → 6 文件，新增 `task_collab_lease.rs`、`task_collab_lease_test.rs`、`cli/main.py`。
- `risks`: 1 → 5，新增 anti-reclaim / reviewer 前置票 / scope / evidence 四项。
- `rollback`: 追加 compensating revision r3 回退路径。
- `dependencies`: 新增独立 reviewer lease + adjudicator 身份分离 + operation ledger + HEAD 锚点。

## 4. 身份与请求（治理写入使用本会话实时注册值）

- agent_id: planner-supersede-anti-reclaim
- agent_instance_id: planner-supersede-anti-reclaim-inst-2e8cfef4
- session_id: sess-planner-anti-reclaim-50a21db134e6
- model_id: hy4flash-free
- role: planner（治理写入 contract-revise 仅接受 adjudicator → 见 §5 门禁结论）
- request_id: 全新 uuid，见写入命令原文。

## 5. 门禁结论（待主理人编排）

contract-revise 经 CLI `--help` 与 daemon 源码复核为：无条件需要 **active reviewer lease token + fencing_counter + role=adjudicator 独立身份**（`task_collab_contract.rs:1264-1307`、`task_collab_lifecycle_ops.rs:294-409` 三者分离 + 无 implementer 历史 lease）。planner 单角色无法在不冒用身份的前提下完成写入 → 已上报主理人编排（reviewer 取 lease + adjudicator 提交，两者身份不同）。
