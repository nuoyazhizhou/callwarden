# MCP 工具 identity 装配缺失 — 需求简报（R0）

- **feature**: mcp-identity-wiring
- **阶段**: R0（需求澄清 + 方案对比 + 复核结论）
- **生成时间**: 2026-11-29 +0800
- **依据 HEAD**: `dbc9994`（merge: preq 交付线并入 master 批次 2）
- **工作区配对**: workspace_id=1193 / instance=`4baea3ff12c2ea5c`（path `c:/git_work/callwarden`）
- **来源**: 线上事故——executor worker 经 MCP `lease_acquire` 领租必然失败（`E_IDENTITY_INCOMPLETE`），空转 110 分钟零产出、任务进度 0/1 后异常退出。
- **需求编号**: **REQ-GAP**（两仓 `.design/` 与 `docs/` 下无覆盖 MCP 工具面 identity 装配的需求条目；已有 Req 11.x 只定义 lease 业务语义，不覆盖 MCP 壳装配责任）

---

## 1. 现象（用户原话复述）

MCP 工具 `mcp__callwarden__lease_acquire` 在本仓必然失败，返回 `E_IDENTITY_INCOMPLETE`；同一任务用 CLI `cw lease acquire` 一次成功。调用方无从判断"参数到底怎么传"，只能反复重试并最终放弃。

---

## 2. 独立复核结论（四段根因链逐条）

复核方式：逐文件读源码 + `cw` 调用图交叉验证；未采信二手结论。

| # | 环节 | 复核结论 | 证据 |
|---|---|---|---|
| 1 | MCP 壳 `lease_acquire` 透传扁平字段、无 `identity` 嵌套对象、签名无 `agent_instance_id` | **确认** | `server/tools/tools_lease.py:30-60`：签名 `(task_id, role="implementer", agent_id="", session_id="", model_id="", ttl_seconds=3600.0)`；函数体 `_route('lease.acquire', {"task_id":…, "role":…, "agent_id":…, "session_id":…, "model_id":…, "ttl_seconds":…}, 'PROTECTED_MUTATION')`。全仓无任何 `identity` 键。 |
| 2 | CLI 期望 `identity` 并自行组装嵌套对象 → 故 CLI 正常 | **确认** | `cli/main.py:1021`：`"acquire_lease": ("lease.acquire", "GOVERNANCE_WRITE", ("task_id","role","identity","ttl_seconds"))`；`cli/main.py:16597-16603`：`_daemon_identity = {**identity, "role": opts.role}`，payload `{"task_id","role","identity":_daemon_identity,"ttl_seconds"}`（**不再**发扁平 agent_id/session_id/model_id）。 |
| 3 | daemon `parse_action_identity` 只读嵌套 `identity`，无扁平回退 | **确认** | `rust_ext/src/daemon/task_collab_shared.rs:108-112`：`let Some(raw) = params.get("identity") else { return Ok(None); };`，无任何扁平字段兜底分支；`:137` 起从该对象取 `agent_id/agent_instance_id/client_id/provider/model_id/model_mode/system_fingerprint/session_id/role/runtime_hash`；`:149-156` 四字段（agent_id/session_id/model_id/role）任一为空即 `E_IDENTITY_INCOMPLETE`。 |
| 4 | `handle_lease_acquire` 在 identity=None 时抛 `E_IDENTITY_INCOMPLETE` | **确认** | `rust_ext/src/daemon/task_collab_lease.rs:1295` `let identity = parse_action_identity(params)?;` → `:1296-1301` `id = identity.as_ref().ok_or_else(|| DaemonRpcError::new("E_IDENTITY_INCOMPLETE", "acquire lease 需要 identity（agent_id/session_id/model_id/role）"))?`（文案在 `:1299`）。 |
| 附 | `route_rpc` 不会替工具补 `identity` | **确认** | `server/daemon_client.py:4106-4170`：只做 mode 校验、`request_id` 幂等注入、workspace 注入；无 identity 装配。故缺失只能由工具壳自己补。 |

> 行号漂移提示：`cw callers parse_action_identity` 报 `task_collab_lease.rs:1236 -> handle_lease_acquire`，与源码实测 `1295` 相差 59 行——图谱行号滞后于工作区。锚定一律用**符号名**，行号只作阅读辅助（这也是本仓 G6 禁行号 title 的直接理由）。

### 2.1 与主理人结论的差异（必须点明）

| 主理人表述 | 复核结论 | 影响 |
|---|---|---|
| "identity 结构体含 `agent_instance_id`，独立 reviewer 的身份五元组要求该字段非空，**经 MCP 无法提交**" | **方向正确、范围需收窄**。`agent_instance_id` 要求确实存在，但**不在 lease 路径**：`parse_action_identity` 只强制四字段（不含 agent_instance_id）；`task_leases` 表**没有** `agent_instance_id` 列（`db/schema.py:1653-1671`），`handle_lease_acquire` 的 INSERT（`task_collab_lease.rs:1440-1455`）与 `append_lease_event`（`:1206-1240`）只写 agent_id/session_id/model_id。真正要求非空 `agent_instance_id` 的是 `task.contract_revise`（`task_collab_contract.rs:1240`）与 `reviewer_pass`（`task_collab_lifecycle.rs:1490`）——**这两条 RPC 当前未暴露为 MCP 工具**。 | 交付验收不能说"agent_instance_id 会落到 lease holder 身份"（不会落库）。正确验收口径见 ac-map AC-01-3。补该参数的正当理由是**与 CLI `--agent-instance-id` 对齐 + 前向兼容**，不是 lease 校验需要。 |
| "凡经 MCP 走 PROTECTED_MUTATION 且依赖 identity 的工具都可能受同型影响" | **确认，且已枚举到具体清单**（见 §3）。其中 2 个**硬失败**、4 个**静默丢身份**。 | 单卡 scope 与验收面扩大；且"静默丢身份"比硬失败更危险（holder 校验被跳过且无报错）。 |

---

## 3. 同型面清单（横向扫描结果，非推测）

扫描口径：`server/tools/*.py` 全部 `_route(...)` 调用的 params 字面量 → 筛"含 `agent_id` 类扁平字段但无 `identity` 键"→ 对照 daemon handler 是否调用 `parse_action_identity`。

| # | MCP 工具 | RPC | daemon 处理点 | identity 要求 | 实际后果 | 分级 |
|---|---|---|---|---|---|---|
| 1 | `lease_acquire` | `lease.acquire` | `task_collab_lease.rs:1295` → `1296-1301` | **硬要求**（None→err） | 必然 `E_IDENTITY_INCOMPLETE` | **P0 硬失败** |
| 2 | `append_evidence` | `evidence.append` | `task_collab_evidence.rs:77-83` | **硬要求**（None→`E_IDENTITY_REQUIRED`） | 必然 `E_IDENTITY_REQUIRED`；且 `identity_*` 四个参数在 daemon 侧**零引用**（全仓 grep 无 `identity_agent_id`），纯 dead param | **P0 硬失败** |
| 3 | `lease_renew` | `lease.extend`/`lease.renew` | `task_collab_lease.rs:1548` + `:1616-1626` | 可选（`if let Some(id)`） | identity=None → **holder(agent/session/model) 校验整段跳过**，任何持 token 者都能续租 | P1 静默弱化 |
| 4 | `lease_release` | `lease.release` | `task_collab_lease.rs:1742` + `:1798-1808` | 可选（`if let Some(id)`） | 同上：holder 校验被跳过；事件 actor 取 lease holder（`holder_identity` `:1240-1258` 显式构造空 instance） | P1 静默弱化 |
| 5 | `task_remediation_create` | `task.remediation.create` | `task_collab_lifecycle.rs:662` | 可选 → 传入 `validate_lease_for_mutation(identity.as_ref())` | `task_collab_lifecycle_ops.rs:174-270` 第 6 步"holder Identity 匹配（提供时校验）"整段跳过 | P1 静默弱化 |
| 6 | `task_step_resolve` | `task.step.resolve` | `task_collab_lifecycle.rs:1059` | 可选，同上 | 同上；且 resolution 事件 actor 身份不可信 | P1 静默弱化 |
| — | `assignment_create` | `admin.assignment_create` | `admin_handlers.rs:710-748` | **不需要**：读扁平 `agent_id/session_id/model_id` | 正常（不受影响） | OK |
| — | `submit_verdict` | `verdict.submit` | `task_collab_verdict.rs:103` | 硬要求 | 正常：`tools_collab.py:236-243` 已组装嵌套 identity（**本仓既有正确样板**） | OK |
| — | `task_report_step` / `task_apply` / `task_close` / `work_next_job`(claim) | `task.report` / `task.apply` / `task.close` / `task.claim` | `lifecycle.rs:179` / `lifecycle_apply.rs:111,220` / `lease.rs:87` | 硬要求（部分） | 正常：`tools_task.py` 用 `identity: dict` 参数 + `agent_instance_id` 合并（`tools_task.py:384`） | OK |
| — | `agent.register` | `agent.register` | `task_collab.rs:3072-3137` | 双路径（嵌套+扁平）均支持 | 正常（注册不受影响） | OK |
| — | `lease_status` / `lease_list_events` / `assignment_show` / `assignment_revoke` | 对应 RPC | 无 identity 依赖 | — | 正常 | OK |

**扫描方法留痕**：
- `grep -rn "agent_id" server/tools/*.py | grep "_route(" | grep -v '"identity"'` → 7 条命中（`tools_lease.py:60/91/120/181`、`tools_collab.py:301/347/391`），与本表 1-6 及 181（assignment_create，安全）完全对应，无遗漏。
- `grep -rn "identity_agent_id\|identity_role" rust_ext/src/daemon/*.rs` → **零命中**（仅 `task_supersede.rs:1677` 一个测试函数名），证明 `identity_*` 扁平键在 daemon 侧确为 dead param。
- `cw callers parse_action_identity` → 60 处调用点，逐点对照 MCP 暴露面后确认上表之外无可经 MCP 触达的漏网点。

### 3.1 本扫描口径自身的缺陷（R4.1-b 追加，2026-11-29）

上表扫描的是**生产代码**（`server/tools/*.py`），只回答了"哪些工具写错了 params"。它**回答不了**"哪些**测试**把错误 params 固化成了期望值"——而后者才是"改完源码立即有一批测试变红"的来源。

这个缺口造成了实际损失：T1（`0eabd72`）修完 `tools_lease.py` 后，`tests/test_http_unsupported_error_cutover.py` 3 条断言必红，而 T1 建单时的 `target_file` 白名单只扫了 governance 侧孪生件。**T2 建单时同一漏扫模式复发**（本次无实害，因该测试文件不含 collab 覆盖）。

**预防约定（规范原文与两次漏扫对照表见 `task-map.md` §8.6.2 约定 C-1，此处只引用不复写）**：凡 MCP 工具 `_route` params 形状变更的建单，`target_file` 必须**成对申报** governance 侧与 unsupported 侧孪生测试文件；某侧无覆盖时须显式写明，不得省略。

**T2 连带风险结论（供派工决策，证据见 task-map §8.6.3）**：`tests/test_http_unsupported_error_cutover.py` 对本 feature 只覆盖 `tools_dependency_graph` / `tools_identity` / `tools_lease` 三个模块，**零 collab 相关内容**，故 T2 落地后该文件不新增红，无需第三张单。


---

## 4. 方案对比（G6 门禁：≥2 方案 + 被否决理由）

### 方案 A（推荐）：只改 MCP 壳，装配嵌套 identity

在 `server/tools/tools_lease.py` / `tools_collab.py` 内把扁平参数组装为 `{"identity": {...}, ...}` 再 `_route`，并补 `agent_instance_id` 参数。

- **改动面**：纯 Python 工具壳，2 个源文件 + 1 文档 + 测试；零 Rust 改动、零 daemon 重启、零 DB 迁移。
- **语义**：与 CLI 逐字对齐（`cli/main.py:16597` 的 `{**identity, "role": role}` 组装口径）。
- **失效模式**：
  - F1 组装时漏 `role` → daemon `E_IDENTITY_INCOMPLETE`（四字段校验兜住，不会被放过）。缓解：contract 明确 `identity.role = role` 参数值（与 CLI 同口径）。
  - F2 组装时空值仍被塞进 identity → 若误把空值"补默认值"就会**放松**校验。缓解：AC-01-4 强制负向单测（空 model_id 必须仍报错，工具壳不得填默认值）。
  - F3 修完 `lease_renew/release/remediation/step_resolve` 后 holder 校验从"跳过"变为"生效"，历史上靠空 identity 蒙过去的调用方会新增 `E_LEASE_HOLDER_MISMATCH`。缓解：这是**恢复契约本意**，需在交付说明中明示为行为变更，并给 reviewer 明确 AC。
- **可回滚性**：单文件 revert 即可。

### 方案 B（否决）：daemon 侧 `parse_action_identity` 兼容扁平回退

在 `parse_action_identity` 里加"无 identity 键时用顶层 `agent_id/session_id/model_id/role` 兜底"。

- **否决理由（三条）**：
  1. **削弱身份契约严格性**：`parse_action_identity` 被 60 处调用点复用（含 `task.close` / `task.apply` / `verdict.submit` / `claim`）。加扁平回退等于让"身份可以绕过结构化封装"成为全局合法路径，与 P0-G "identity 全字段门禁" 的设计取向相反。
  2. **双形状长期并存**：CLI 只发嵌套、daemon 两者都收，等于给后续每一处 identity 校验都留两条分支，测试矩阵翻倍且极易再次漂移（本次事故正是漂移所致）。
  3. **影响面与风险不成比例**：改 Rust 需要重编 daemon、重启共享进程（本次任务禁区明确禁止重启 daemon），而缺陷的**责任方在 Python 壳**——壳发错了形状，应修壳。
- 保留意见：如果将来确认存在**第三方 MCP 客户端已固化扁平形状且无法升级**，可另立项做"一次性兼容 + 弃用期 + 遥测"。当前无此证据。

### 方案 C（否决）：A + B 并行

- **否决理由**：C 的唯一收益是"老客户端不用改"。但本仓 MCP 工具壳与服务端同仓同发布节奏（`server/tools/` 与 `rust_ext/` 同 repo 同 commit 线），不存在无法升级的独立客户端；B 的严格性损失却没有对价。**只有 A 能一次性把形状收敛到单一契约。**

### 推荐

**方案 A**，并拆两单执行：
1. **T1（P0，解阻塞）**：`tools_lease.py` 三个 lease 工具（acquire/renew/release）装配嵌套 identity + 补 `agent_instance_id` + 文档同步 + 单测。
2. **T2（同型面收口）**：`tools_collab.py` 三处（`append_evidence` / `task_remediation_create` / `task_step_resolve`）同法装配。

拆分理由：T1 直接解除 executor 空转（事故复现路径），改动最小、可当日闭环；T2 含"holder 校验由跳过转生效"的行为变更，需要 reviewer 单独审这一层语义。两单根因同一，合并审会影响 reviewer 抓 T2 的语义变化。

---

## 5. 非目标（本卡明确不做）

1. 不改 `parse_action_identity` 的四字段校验规则，不改 `task_leases` 表结构（不加 `agent_instance_id` 列——那属于 Req 11.2 契约变更，需另立需求）。
2. 不把 `task.contract_revise` / `reviewer_pass` / `bootstrap_*` 等未暴露 RPC 新开 MCP 工具。
3. 不动 CLI（CLI 形状已正确）。
4. 不重启共享 daemon（禁区）。

---

## 6. 未决项（三态，详见 contracts.md §4）

| ID | 状态 | 内容 | 阻塞 |
|---|---|---|---|
| O1 | confirmed | identity 由工具壳组装，`identity.role` 取 `role` 参数值（与 CLI 同口径） | — |
| O2 | assumption | `agent_instance_id` 只作可选前向兼容参数，不写入 lease、不参与 lease 校验（表无该列） | T1 step0 若不接受该假设需扩 schema（本卡不做） |
| O3 | open | T2 修复后 `lease_renew/release/remediation/step_resolve` 的 holder 校验转生效，是否存在现网/测试内"空 identity 蒙过 holder 校验"的调用方 | 阻塞 T2 定稿为"可合并"；不阻塞 T1 |
| O4 | assumption | 无第三方 MCP 客户端固化扁平形状（方案 B 被否决的前提） | 若有反例需重开方案对比 |
