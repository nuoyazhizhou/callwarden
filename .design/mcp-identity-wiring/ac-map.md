# MCP 工具 identity 装配缺失 — AC 映射（R0/R2）

- **feature**: mcp-identity-wiring
- **阶段**: R0（初版）→ R2（符号锚定后复核，未推翻初版）
- **生成时间**: 2026-11-29 +0800
- **依据 HEAD**: `dbc9994`
- **REQ**: REQ-GAP（无既有需求编号，本缺陷由线上空转事故触发；详见 `requirements-brief.md` §0）
- **追溯单源**: 任务映射只在 `task-map.md`；本文件只定义 AC 与证据采集方式，不重复 task_id。

---

## 0. 验收原则

一条 AC 只有在**能给出机器可复现的证据**时才算可验收。本卡 AC 分三类证据：

- **[RPC]** 直接对 daemon 发起 RPC（经 `cw` CLI 或 python daemon client），比对返回结构与错误码。
- **[UNIT]** 单测：stub `_route` 捕获 params 字面量断言形状（本仓既定型：`tests/test_http_governance_error_cutover.py` 的 `WRITE_ROUTE_CASES`）。
- **[READ]** 源码/文档静态断言（用于防回归，不作唯一证据）。

禁止把"读代码觉得对"当 PASS；未经 [RPC]/[UNIT] 落地的 AC 记 FAIL 或 N/A 并说明理由。

---

## 1. AC 列表

### T1 承载（lease 家族，P0）

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-01-1** | MCP `lease_acquire(task_id, role, agent_id, session_id, model_id)` 不再返回 `E_IDENTITY_INCOMPLETE`，成功返回含 `lease_id` / `token`（raw，仅一次）/ `fencing_counter` / `acquired_at` / `expires_at` | [RPC] 在 daemon 存活（`cw daemon health` ok）前提下，走 MCP 工具函数实际调用（或等价的 python 直调 `tools_lease` 注册后的 tool callable + `CW_DAEMON_TRANSPORT=http`）；成功判据：`ok/lease_id/token/fencing_counter` 齐备，`code != E_IDENTITY_INCOMPLETE`。**若执行环境无法起 MCP server，用 [UNIT] 断言 params 含 `identity` 嵌套 + daemon 侧已有 lease 集成测试（`rust_ext/src/daemon/task_collab_tests_lease.rs`）证明嵌套形状被接受，两者合并视为充分** | 必过 |
| **AC-01-2** | 发给 daemon 的 `lease.acquire` params 形状为 `{task_id, role, identity:{agent_id, session_id, model_id, role, agent_instance_id?}, ttl_seconds}`，**不再**携带扁平 `agent_id/session_id/model_id` 顶层键 | [UNIT] `WRITE_ROUTE_CASES` 新增 `tools_lease:lease_acquire` 用例，断言 `_route` 收到的 params **等值**于上述字典（严格 `==`，不是子集）；同时在 `test_http_governance_error_cutover.py` 现有用例里确认无残留扁平键 | 必过 |
| **AC-01-3** | `lease_acquire` 工具签名新增可选 `agent_instance_id: str = ""`；非空时被组装进 `identity["agent_instance_id"]`；为空时**不出现**该键或为空串（与 CLI `--agent-instance-id` 同语义） | [UNIT] 两条断言：传 `agent_instance_id="inst-x"` → `params["identity"]["agent_instance_id"] == "inst-x"`；不传 → `params["identity"].get("agent_instance_id","") == ""`。**不验收**"落到 lease holder 身份"——`task_leases` 表无该列（`db/schema.py:1653-1671`），该字段在本 RPC 属前向兼容透传 | 必过（口径已修正） |
| **AC-01-4** | 负向：`model_id` / `session_id` / `agent_id` 任一为空时，仍然 fail-closed 报 `E_IDENTITY_INCOMPLETE`，工具壳**不得**为缺失字段填任何默认值（如 `"unknown"`/`hostname`/`"mcp"`） | [UNIT] 空值参数化用例 3 条，断言组装结果中对应字段为空串（daemon 侧四字段校验由 `task_collab_shared.rs:149-156` 保证 fail-closed）；[READ] 源码 diff 中不得出现 `or "..."` 形式的默认值填充 | 必过 |
| **AC-01-5** | `lease_renew` / `lease_release` 同法组装 identity（含 `role`），使 daemon 侧 holder(agent/session/model) 校验由"跳过"转为"生效" | [UNIT] `_route` params 断言含 `identity` 嵌套且 `identity.role == role`；[RPC]（可选加强）用**错误** holder 身分调用 `lease_renew` 断言 `E_LEASE_HOLDER_MISMATCH`（此前会静默成功） | 必过 |
| **AC-01-6** | 与 CLI 行为一致：同参数下 `cw lease acquire` 与 MCP `lease_acquire` 产生**同形** params 与同形响应字段集 | [READ]+[RPC] 对照 `cli/main.py:16597-16603` 的 payload 字面量与工具壳组装结果（键集相等）；响应键集比对 `lease_id/token/fencing_counter/acquired_at/expires_at` | 必过 |
| **AC-01-7** | `docs/mcp_tools.md` 中 `lease_acquire/lease_renew/lease_release` 参数表与实现一致（含新增 `agent_instance_id?`），不残留"仅扁平字段"描述 | [READ] 文档参数列与 `inspect.signature` 比对（人工 + 评审确认） | 必过 |

### T2 承载（collab 家族同型面）

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-02-1** | MCP `append_evidence(...)` 不再返回 `E_IDENTITY_REQUIRED`：params 含嵌套 `identity`，且 `identity_*` 四个扁平 key 从 payload 中**移除**（daemon 零引用，属 dead param） | [UNIT] `WRITE_ROUTE_CASES` 中 `tools_collab:append_evidence` 的 `expect_params` 更新为含 `identity` 且**不含** `identity_role/identity_agent_id/identity_session_id/identity_model_id`；[RPC] 可选端到端补证 | 必过 |
| **AC-02-2** | `task_remediation_create` / `task_step_resolve` params 含嵌套 `identity`，扁平 `identity_*` 移除 | [UNIT] 两工具的 `_route` params 等值断言（含 `identity.role`、`identity.agent_instance_id` 透传） | 必过 |
| **AC-02-3** | 行为变更明示：修复后 `validate_lease_for_mutation` 的 holder 校验（`task_collab_lifecycle_ops.rs:264-272`）对这些 RPC 生效；错 holder 调用必须 `E_LEASE_HOLDER_MISMATCH` | [UNIT]/[RPC] 至少一条负向用例；若执行环境受限，登记为 N/A 并写明"由 daemon 侧既有 `task_collab_tests_*` 覆盖" | 必过（可 N/A 但须留证） |
| **AC-02-4** | 三工具签名中 `identity_role` 保留（作为 role 来源），但不再作为独立 wire 字段下发；缺 `identity_agent_id` 等必填值的负向行为与 T1 一致（daemon fail-closed，工具壳不填默认值） | [UNIT] 空值参数化用例；[READ] diff 无默认值填充 | 必过 |

### 全局回归

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-03-1** | 不改 `parse_action_identity`、不改 `task_leases` schema、不改 CLI | [READ] `git diff --stat` 文件白名单校验（允许集见各任务 target_file） | 必过 |
| **AC-03-2** | 未受影响工具零回归：`submit_verdict`（已嵌套）、`assignment_create`（daemon 认扁平）、`task_report_step/task_apply/task_close/work_next_job`（`identity: dict`） | [UNIT] 既有 `WRITE_ROUTE_CASES` 全绿；`cw task list` 等只读 RPC 冒烟 | 必过 |
| **AC-03-3** | 全量相关测试无新增失败（**孪生文件成对收录**） | [UNIT] `pytest tests/test_http_governance_error_cutover.py tests/test_http_unsupported_error_cutover.py tests/test_mcp_tools_lease_identity.py tests/test_mcp_compat_identity-lease-small_http_rpc.py` 全 passed。**修订 R4.1（2026-11-29，对应 adjacent 单 T3）**：原证据集漏列 `tests/test_http_unsupported_error_cutover.py`——它是 `test_http_governance_error_cutover.py` 的对称孪生件，同样以 `_route_recorder` 严格全等比对 lease params；缺口导致 T1 白名单只扫 governance 侧，unsupported 侧 `LEASE_ROUTE_CASES`（:362-386）3 条扁平断言在 `0eabd72` 后必红。**新规则**：本 feature 凡修改 `_route` params 形状，证据集必须成对收录 governance / unsupported 两个 cutover 文件 | 必过 |

---

## 2. AC 与 REQ 追溯

- REQ-GAP ← AC-01-1 … AC-03-3（本卡一次性闭环）
- 与既有 `Req 11.2-11.9` 的关系：Req 11.x 定义 lease **业务语义**（token hash、fencing、权威时钟），本卡不修改其语义，只修复 MCP 壳的**装配责任**缺失。因此不得把本卡 AC 写成对 Req 11.x 的验收替代。

## 3. 证据缺口与降级声明

| 缺口 | 原因 | 降级方案 | 状态 |
|---|---|---|---|
| 无法在本机起独立 MCP server 做真端到端 | 沙箱/进程管理限制；且共享 daemon 不可重启（禁区） | 用 [UNIT] `_route` params 等值断言 + daemon 侧既有 lease 集成测试作为组合证据 | assumption（若执行环境允许真端到端，须升级为 [RPC]） |
| `agent_instance_id` 无法在 lease 落库层验收 | `task_leases` 无该列（既有 schema 事实） | AC-01-3 只验"参数存在 + 被组装进 identity" | confirmed |
