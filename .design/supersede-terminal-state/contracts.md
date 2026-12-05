# REQ-SUPERSEDE-TERMINAL · R3 函数 contract 卡片

- 生成时间：2026-12-01 09:57:12 +0800 ｜ HEAD：1f3efd9e ｜ feature：supersede-terminal-state
- 卡片数：4（核心 2 / 叶子 1 / r2 新增防重领 1）。全部为本单 must，revision 2（r1→r2，用户裁决防重领纳入同一单，原 open-01 作废）。

---

### evaluate_next_action_inner（supersedence 指针终态短路）
- **文件/模块**：`rust_ext/src/daemon/task_loop/next_action.rs::next_action.evaluate_next_action_inner`
- **REQ**：`REQ-SUPERSEDE-TERMINAL`（must，revision：1）
- **签名**：`fn evaluate_next_action_inner(conn: &Connection, workspace_instance_id: &str, task_id: &str) -> Result<Value, DaemonRpcError>`（签名不变，仅函数体前置扩展）
- **入参契约**：
  | 参数 | 类型 | 约束 | 校验归属 |
  |---|---|---|---|
  | `conn` | `&Connection` | 调用方保证只读连接（`TaskCollabStore.with_conn`） | 调用方（本函数不写） |
  | `workspace_instance_id` | `&str` | 非空；由 daemon 权威解析 | 调用方 / 既有规则 1 |
  | `task_id` | `&str` | 非空；由任务绑定解析 | 调用方；不存在 → `ERR_TASK_NOT_FOUND_OR_UNAUTHORIZED`（既有） |
- **出参契约**：
  - 成功：命中指针 → `superseded_outcome(...)` 的 `Value`；未命中 → 原规则 1/3/4/7 输出，一字不变
  - 失败：`DaemonRpcError`，变体 ↔ 失败点：
    | 错误变体 | 触发条件 | 上层如何处理 |
    |---|---|---|
    | `ERR_TASK_NOT_FOUND_OR_UNAUTHORIZED` | `tasks` 无该 id | 原行为，非泄露错误 |
    | `infra_error`（既有 helper） | `task_supersede_relations` 查询 SQL/IO 失败 | 向上抛，整体失败；**不静默降级为 BLOCKED** |
    | 原 `ERR_WORKSPACE_AUTHORITY_UNAVAILABLE` / `blocked(...)` | 未命中指针时继续原规则 | 原行为 |
  - **异常场景矩阵勾选**：#1 #2 #3 #4 #5 #8（#6 重试：只读查询无副作用，不适用；#7 取消/恢复：无事务，不适用）
- **异常路径**：
  1. `SELECT superseding_task_id FROM task_supersede_relations WHERE superseded_task_id=?1 LIMIT 1` 用 `optional()`，DB 错误 → `infra_error` 上抛；`Ok(None)` → 落回原路径。
  2. **位置**：紧接 `closed`/`reverted` 终态短路之后、rule 1 binding 查询之前；保证「已有终态优先」「无 binding 历史卡可达」。
  3. 命中即返回，不解析 contract / binding / verdict —— 与既有终态短路同理由，避免历史裸卡误报。
- **副作用**：无（纯只读）。
- **依赖符号**：reuse `render` / `blocked` / `complete_outcome` / `terminal_outcome`；extend 本函数；new `superseded_outcome`（卡片 2）。
- **测试要点（GWT 双格式）**：
  - Given 旧卡有 `task_supersede_relations` 指针且无 contract/binding，When 调用本函数，Then `decision=COMPLETE`、`next_action=finalize`、`workflow_status=superseded`、`blocking_conditions=[]`、`prerequisites=[]`，且 `routing.reason` 含 `superseding_task_id`。
  - Given `task_supersede_relations` 查询因 DB 错误失败，When 调用本函数，Then 返回 `infra_error`，**不**返回 `BLOCKED`（失败分支，防静默洗白）。
  - Given 无指针 + 无 contract，When 调用本函数，Then 仍返回 `BLOCKED/governance_blocked`（反向不放松）。
  - 清单：[x] 边界值（空 task_id / 超长 id） [x] 异常分支（DB 失败） [ ] 并发场景（只读，不适用）
- **验收映射**：AC-1 / AC-2 / AC-3 / AC-4
- **注释要求**：doc comment 写 what + why（supersede 指针是权威终态信号，区别于裸 status）+ 错误语义（查询失败上抛而非降级）。
- **assumptions**：指针存在即权威（该表仅由 `task.supersede` 受治理写入：adjudicator role + reviewer lease + evidence_hash + ledger）；历史数据不回填（原 open-01 作废）。**r2 修订**：本函数产出的 `workflow_status=superseded` 会解除 CLI `_governance_gate`（仅拦 governance_blocked），须由 AC-6 的 daemon claim 权威防线兜底防重领，不得假设「投影标签不影响写门禁」。

---

### superseded_outcome（新增）
- **文件/模块**：`rust_ext/src/daemon/task_loop/next_action.rs::next_action.superseded_outcome`
- **REQ**：`REQ-SUPERSEDE-TERMINAL`（must，revision：1）
- **签名**：`fn superseded_outcome(task_id: &str, superseding_task_id: &str) -> Result<Value, DaemonRpcError>`
- **入参契约**：
  | 参数 | 类型 | 约束 | 校验归属 |
  |---|---|---|---|
  | `task_id` | `&str` | 非空；由调用方从权威查询获得 | 调用方 |
  | `superseding_task_id` | `&str` | 非空；原样透传到 reason，不递归解析 | 调用方 |
- **出参契约**：
  - 成功：`Rendered { decision:"COMPLETE", action:"NONE", next_action:"finalize", next_role:Some("superseded"), blocking_conditions:[], prerequisites:json!([]), routing_reason:["已被 <id> 替代（终态）"] }`，交 `render(&r, "superseded")` 后回填 `task_id`
  - 失败：无独立失败点；`render` 不返回 Err（与 `complete_outcome` 同构）。签名保留 `Result` 以与同组 outcome 一致。
  - **异常场景矩阵勾选**：#8（超长/非 ASCII id 只做 JSON 字符串透传）
- **异常路径**：无 IO、无锁、无递归；替代卡自身被再次替代时仍只引用直接 `superseding_task_id`（防止环路导致无限递归）。
- **副作用**：无。
- **依赖符号**：reuse `render`；extend 同文件 outcome 族；调用方为卡片 1。
- **测试要点（GWT 双格式）**：
  - Given 合法 id，When 构造 outcome，Then `workflow_status=superseded`、`next_action=finalize`、`prerequisites=[]`、`blocking_reasons=[]`。
  - Given `superseding_task_id` 含非 ASCII/超长字符，When 构造 outcome，Then 字符串原样出现在 `routing.reason`，无截断无 SQL 拼接（失败分支式边界断言）。
  - 清单：[x] 边界值 [x] 异常分支（非 ASCII 透传） [ ] 并发场景（不适用）
- **验收映射**：AC-1 / AC-4
- **注释要求**：说明为何传 `"superseded"` 给 `render`（让 `workflow_status` 有稳定终态标签），而不是原 `tasks.status`。
- **assumptions**：新增 `workflow_status` 标签 `superseded` 只用于投影，CLI `_governance_gate` 仍只认 `governance_blocked`，无需改动消费方。

---

### workflow_status_for（superseded 臂）
- **文件/模块**：`rust_ext/src/daemon/task_loop/next_action.rs::next_action.workflow_status_for`
- **REQ**：`REQ-SUPERSEDE-TERMINAL`（must，revision：1）
- **签名**：`fn workflow_status_for(task_status: &str, action: &str, next_action: &str) -> &'static str`（签名不变，match 增一臂）
- **入参契约**：
  | 参数 | 类型 | 约束 | 校验归属 |
  |---|---|---|---|
  | `task_status` | `&str` | 传给 `render` 的投影状态（本单为 `"superseded"`） | `render`（调用方） |
  | `action` | `&str` | outcome 决策动作 | outcome 构造方 |
  | `next_action` | `&str` | outcome 路由动作 | outcome 构造方 |
- **出参契约**：
  - 成功：`"superseded"` 臂返回静态 `&'static str "superseded"`；其余臂原样
  - 失败：无（纯函数，不返回 Err）
  - **异常场景矩阵勾选**：不适用（纯映射）
- **异常路径**：保持 `action=="NONE" && next_action=="none" => governance_blocked` 在最前 —— 确保裸卡 `blocked()` 输出不被新臂吞掉；新臂只匹配 `task_status=="superseded"`。
- **副作用**：无。
- **依赖符号**：reuse 本函数既有 match；被 `render` 调用。
- **测试要点（GWT 双格式）**：
  - Given `task_status="superseded"`，When 调用，Then 返回 `"superseded"`（不再 `unknown` / `governance_blocked`）。
  - Given `action="NONE"` 且 `next_action="none"` 且 `task_status="superseded"`，When 调用，Then 仍返回 `"governance_blocked"`（失败分支：防止用状态标签洗白裸卡）。
  - 清单：[x] 边界值 [x] 异常分支（NONE+none 优先） [ ] 并发场景（不适用）
- **验收映射**：AC-1 / AC-2 / AC-4
- **注释要求**：注明 `superseded` 是投影终态标签，非 `tasks.status` 取值；与相邻单 `review + WAIT => review_pending` 臂互不干扰。
- **assumptions（r2 推翻）**：原假设「`workflow_status="superseded"` 不会触发 CLI/MCP 的写门禁」不成立——`_governance_gate` 只对 `governance_blocked` 拦截，superseded 放行 executor。须按 AC-6 在 `cli/main.py:_governance_gate` 增 superseded 拒绝臂（附加防线），且不得以 CLI 防线替代 daemon claim 权威防线。

---

## 卡片 4（r2 新增）· claim/gate 防重领（superseded 卡不可重领）

- **文件/模块**：权威防线 `rust_ext/src/daemon/task_collab_lease.rs::claim_current_step`（:264-274 status 检查后）；附加防线 `cli/main.py::_governance_gate`（:16029-16085）
- **REQ**：`REQ-SUPERSEDE-TERMINAL`（must，revision：2）
- **签名**：daemon claim 签名不变；`_governance_gate(task_id, action_label, role=None)` 签名不变
- **入参契约**：
  | 参数 | 类型 | 约束 | 校验归属 |
  |---|---|---|---|
  | `task_id` | `&str` / `str` | 非空；由绑定解析 | 调用方（既有） |
  | `role` | `str`（CLI） | `reviewer`/`independent_reviewer` 必须放行 | `_governance_gate` 既有逻辑 |
- **出参契约 / 失败点**：
  | 防线 | 触发 | 结果 |
  |---|---|---|
  | daemon claim（**权威**） | status∈(open,in_progress) 且 `task_supersede_relations` 命中 | `task_conflict` 或专用 `E_TASK_SUPERSEDED_CLAIM_FORBIDDEN`，拒绝 claim |
  | CLI gate（**附加**） | `workflow_status in ("governance_blocked","superseded")` 且 role 非 reviewer | `E_TASK_GOVERNANCE_BLOCKED` 家族，拒绝 lease.acquire/report |
  | 指针查询 DB 失败 | daemon 侧 | `infra_error` 上抛；CLI 侧维持 fail-open（附加保护非单点），不得因 CLI 抖动阻断修复路径 |
- **异常场景矩阵勾选**：#1 #2 #3 #4 #5 #8；#7 取消/恢复：reviewer lease 前置票必须保持放行（自锁死锁回归守卫）
- **副作用**：daemon claim 拒绝不改状态；CLI gate 纯只读。
- **硬约束**：daemon 权威防线优先于 CLI 附加防线；不得放宽无指针裸卡 fail-closed；不得拦 `role=reviewer` 的 lease.acquire（治理修复前置票）；不改 `task.supersede` 写路径/幂等键/evidence hash。
- **测试要点（GWT）**：
  - Given 旧卡有指针 + status=in_progress + workflow_status=superseded，When executor claim / lease.acquire / report，Then 全拒。
  - Given 同卡 + role=reviewer，When lease.acquire，Then 放行（治理修复前置票回归守卫）。
  - Given 无指针裸卡 + 无合同，When claim/report，Then 原 fail-closed 行为零变化。
- **验收映射**：AC-6（新增）/ AC-2（反向不放松）
- **依赖符号**：reuse `task_supersede_relations` 查询、`_governance_gate`；extend claim status 检查后追加指针校验、gate 的 status 黑名单增 `superseded`。
- **assumptions**：CLI gate 是附加保护（docstring 明说非单点），daemon 防线必须在位；两笔 12-01 现场卡本轮 RPC 复读 found=false / E_TASK_BINDING_MISSING（见证据清单），不作为放行依据。

---

## 卡片自审（checklist）

- 四卡均直接映射单文件代码动作（卡片 4 为 daemon 权威 + CLI 附加两处，已明示主次），签名可照抄。
- 每个失败点有明确去向（DB 错误上抛 / 裸卡仍 BLOCKED / NONE+none 优先）。
- 边界与失败分支可测（含非 ASCII id、DB 错误、NONE+none）。
- 无新增抽象层、无裸 unwrap、无吞 Result；`superseded_outcome` 与既有 outcome 同构，不引入新枚举消费面。
