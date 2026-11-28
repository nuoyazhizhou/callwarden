# MCP 工具 identity 装配缺失 — 符号锚定（R2）

- **feature**: mcp-identity-wiring
- **阶段**: R2（符号锚定；结论未推翻 R0 验收设计，ac-map 仅做一次口径修正见 §4）
- **生成时间**: 2026-11-29 +0800
- **依据 HEAD**: `dbc9994`（工作区另有他人未提交改动 `rust_ext/src/daemon/snapshot_state.rs`，非本卡范围）
- **判定口径**: `reuse`（原样复用既有符号）/ `extend`（在既有符号上扩参或扩分支）/ `new`（新建符号）

---

## 1. 锚定表

| # | 设计元素 | 判定 | 锚定符号 | cw 证据 | 文件:行（阅读辅助，不用于 title） |
|---|---|---|---|---|---|
| E1 | lease 工具壳身份装配 | **extend** | `tools_lease.lease_acquire` | `cw file server/tools/tools_lease.py` → `30-60: fn lease_acquire (public)`；`cw search lease_acquire` 35 命中中仅此 1 个 MCP 面符号 | `server/tools/tools_lease.py:30-60` |
| E2 | 同上，续租 | **extend** | `tools_lease.lease_renew` | 同上 file 列表 `63-91: fn lease_renew` | `server/tools/tools_lease.py:63-91` |
| E3 | 同上，释放 | **extend** | `tools_lease.lease_release` | 同上 `94-120: fn lease_release` | `server/tools/tools_lease.py:94-120` |
| E4 | identity 组装逻辑（工具壳内） | **new** | 拟新增模块级私有 helper（建议名 `_lease_identity`，与 CLI `_collect_lease_identity` 同名概念）| 反证：`grep -rn "def _.*identity" server/` 仅命中 `server/daemon_client.py:189 _normalize_identity_root`（workspace 身份键，语义无关）与 `server/daemon_mutex.py:69 _host_identity`；`server/tools/` 无 identity 组装 helper → 无既有符号可 reuse | 待建（`server/tools/_identity_wire.py` 或 `tools_lease.py` 内私有函数，由实现者择一，契约见 contracts.md C1） |
| E5 | 证据工具壳身份装配 | **extend** | `tools_collab.append_evidence` | `grep -n "_route(" server/tools/tools_collab.py` → `301: evidence.append` | `server/tools/tools_collab.py:246-301` |
| E6 | remediation 创建 | **extend** | `tools_collab.task_remediation_create` | 同上 `347: task.remediation.create` | `server/tools/tools_collab.py:303-347` |
| E7 | 步骤 resolve | **extend** | `tools_collab.task_step_resolve` | 同上 `391: task.step.resolve` | `server/tools/tools_collab.py:349-391` |
| E8 | 嵌套 identity 组装样板 | **reuse** | `tools_collab.submit_verdict` 内联组装 | `server/tools/tools_collab.py:234-243`：注释明确"daemon parse_action_identity 只接受结构化 identity"并构造 `{agent_id, agent_instance_id, session_id, model_id, role}` | `server/tools/tools_collab.py:234-243` |
| E9 | `identity: dict` + `agent_instance_id` 合并样板 | **reuse** | `tools_task.task_report_step` | `server/tools/tools_task.py:384`：`if identity and agent_instance_id and not identity.get("agent_instance_id"): identity = {**identity, "agent_instance_id": agent_instance_id}` | `server/tools/tools_task.py:363-385` |
| E10 | CLI 权威形状（只读参照，不改） | **reuse** | `cli` lease identity 组装 | `cli/main.py:16597`（acquire）、`:16635`（renew）、`:16653`（release）、`:16315-16340`（`_collect_lease_identity`，`identity` 仅 agent/session/model，role 由调用点并入） | `cli/main.py:16315-16660` |
| E11 | daemon 侧校验（不改） | **reuse** | `task_collab_shared.parse_action_identity` | `cw callers parse_action_identity` → **60 处调用点**（含 `handle_lease_acquire`、`handle_evidence_append`、`handle_task_claim`、`handle_task_apply/close/report` 等）→ 改动此函数影响面覆盖整个治理写面，**锁定不动**（方案 B 否决的量化依据） | `rust_ext/src/daemon/task_collab_shared.rs:108-158` |
| E12 | lease.acquire 硬校验点（不改） | **reuse** | `TaskCollabStore.handle_lease_acquire` | `cw search lease_acquire` 命中 `task_collab_lease.TaskCollabStore.handle_lease_acquire`（图谱报 `1209`，源码实测 `1209` 起、identity 解析在 `1295`，报错在 `1296-1301`） | `rust_ext/src/daemon/task_collab_lease.rs:1209-1500` |
| E13 | evidence.append 硬校验点（不改） | **reuse** | `handle_evidence_append` | `cw callers parse_action_identity` → `task_collab_evidence.rs:77 -> handle_evidence_append` | `rust_ext/src/daemon/task_collab_evidence.rs:77-84` |
| E14 | 单测壳参数捕获器（复用） | **reuse** | `WRITE_ROUTE_CASES` + `_route_recorder` | `tests/test_http_governance_error_cutover.py:250-380`（`WRITE_ROUTE_CASES` 已含 `tools_lease:assignment_create`、`tools_collab:append_evidence`、`tools_collab:submit_verdict` 的期望 params 字面量） | `tests/test_http_governance_error_cutover.py` |
| E15 | MCP 文档参数表 | **extend** | `docs/mcp_tools.md` lease 参数表 | `grep -n lease_acquire docs/mcp_tools.md` → `1974`（参数列 `task_id, role?, agent_id, session_id, model_id, ttl_seconds?`）+ `2441`（CLI↔MCP 对照表） | `docs/mcp_tools.md:1974-1979` |

---

## 2. 调用图/影响面留痕

```
$ cw status
workspace_instance_id: 4baea3ff12c2ea5c  files: 2387  symbols: 42122  calls: 308480

$ cw callers parse_action_identity            # 60 处
  task_collab_lease.rs:1236 -> handle_lease_acquire      (图谱行号，源码实测 1295)
  task_collab_evidence.rs:77 -> handle_evidence_append
  task_collab_lease.rs:1489 -> handle_lease_extend
  task_collab_lease.rs:1683 -> handle_lease_release
  task_collab_lifecycle.rs:662 -> handle_task_remediation_create
  task_collab_lifecycle.rs:1059 -> handle_task_step_resolve
  task_collab.rs:2206 -> handle_lease_recover
  task_collab.rs:3065 -> handle_task_bootstrap_executor_evidence
  task_collab.rs:3258 -> handle_task_bootstrap_reviewer_pass
  ... (共 60)
```

**结论**：daemon 解析器是全局单点，改动它会横跨 60 个写入口 → 方案 B 的"影响面大"不是主观判断，是图谱计数。反方向（只改 2 个 Python 壳文件）影响面收敛在 MCP 工具面。

**未采纳的 cw 查询**：`cw impact` 对 Python 嵌套函数（`@mcp.tool()` 内定义）解析不出调用关系（`cw symbol lease_acquire` 直接 "Symbol not found"，仅 `cw file` 能列出），故影响面结论以 `grep _route(` + `cw callers`（Rust 侧）双向交叉得出，已在 requirements-brief §3 留痕扫描命令。

---

## 3. 锚定对象清单（供 task target_symbol 使用）

| 任务 | 锚定符号（title 用符号名，不用行号） |
|---|---|
| T1 | `server/tools/tools_lease.py:lease_acquire`、`lease_renew`、`lease_release` |
| T2 | `server/tools/tools_collab.py:append_evidence`、`task_remediation_create`、`task_step_resolve` |

## 4. R2 对 R0 的修订

| 修订 | 原因 | 涉及 AC |
|---|---|---|
| AC-01-3 口径从"agent_instance_id 落到 lease holder 身份"改为"参数存在且被组装进 identity" | 回读 `db/schema.py:1653-1671` 确认 `task_leases` 无 `agent_instance_id` 列，`handle_lease_acquire` INSERT（`task_collab_lease.rs:1440-1455`）不写该字段 → 原 AC 不可验收，属 R0 表述错误，当场修正 | AC-01-3 |
| 新增 AC-01-5 覆盖 renew/release holder 校验转生效 | 锚定时发现 `handle_lease_extend/release` 的 `if let Some(id)` 分支（`task_collab_lease.rs:1616-1626`、`:1798-1808`），修复会改变行为，必须显式验收 | AC-01-5 |
| 新增 T2 拆分 | `cw callers` 显示 collab 三工具走同一 `validate_lease_for_mutation`，语义变更需单独评审 | 任务结构 |
