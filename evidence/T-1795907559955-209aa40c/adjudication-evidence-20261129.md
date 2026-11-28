# T-1795907559955-209aa40c 治理裁决证据（adjudicator / blind_first_pass 终裁）

- 裁决人：`adjudicator-leasefix-01` / `inst-leasefix-adjudication-20261129-01` / `sess-leasefix-adjudication-20261129-01` / `deepseek-v4-flash`
- 角色：adjudicator（全新独立身份，未复用 executor-leasefix-01 / reviewer-leasefix-01）
- 裁决时间：2026-11-29（本地）
- 任务：`server/tools/tools_lease.py:lease_acquire fix 组装 identity 嵌套对象并补 agent_instance_id`
- 结论：**ACCEPT** → 已 apply + close，终态 `closed / completed / COMPLETE`

> 只读核查手段：`sqlite3 "file:C:/Users/wanpi/.callwarden/callwarden.db?mode=ro"`；`tasks` 主键 `id`，`task_verdict_events` 主键 `id`，`task_events` 以 `monotonic_seq` 排序。全程无任何直写 SQLite。

---

## 一、前提 A：verdict 落账

命令：
```bash
sqlite3 "file:...?mode=ro" -header -line \
  "select * from task_verdict_events where id=949;"
```
要点（逐项核对）：

| 项 | 值 | 判定 |
| --- | --- | --- |
| id / verdict_id | 949 / `V-393e2cf0b7ccb24083c988b1` | PASS |
| overall / phase | `pass` / `blind_first_pass` | PASS |
| task_id | `T-1795907559955-209aa40c` | PASS |
| step_id | `S-1795907559964-211b1b28`（= step#1 test 的 Done step） | PASS |
| contract_id / contract_revision / contract_hash | `TC-T-1795907559955-209aa40c` / 1 / `sha256:cbb1746d…` | PASS |
| role_contract（reviewer_identity 内） | `rcr-T-1795907559955-209aa40c-reviewer-r1` rev1 / `sha256:3e8debc9…` | PASS |
| reviewer 五元组 | agent_id=`reviewer-leasefix-01`，agent_instance_id=`inst-leasefix-review-20261129-01`（非空），session_id=`sess-leasefix-review-20261129-01`，model_id=`deepseek-v4-flash`，role=`reviewer` | PASS |
| normalization_version | `verdict-normalization/v1` | PASS |
| normalization_rules_hash | `sha256:b41cbdb3f2882b3e…` | PASS |

规则可加载性：
```bash
sqlite3 "file:...?mode=ro" -header -line "select * from verdict_normalization_rules;"
# verdict_rule_set_id=verdict-normalization/v1, rules_hash=sha256:b41cbdb3…（与 verdict 同一 hash）
sqlite3 "file:...?mode=ro" "select count(*) from verdict_normalization_rule_revocations;"  # → 0
```
`verdict_normalization_rules` 存在同 hash 规则且未被吊销 → 投影不会降级为 UNVERIFIED。

合约绑定可加载性：
```bash
sqlite3 "file:...?mode=ro" "select id,contract_id,revision,contract_hash,profile from task_contract_revisions where task_id='T-1795907559955-209aa40c';"
# → 1700 | TC-T-1795907559955-209aa40c | 1 | sha256:cbb1746d… | code_change（与 verdict.contract_hash 一致）
sqlite3 "file:...?mode=ro" "select role_contract_revision_id,revision,role_contract_hash from role_contract_revisions where role_contract_revision_id='rcr-T-1795907559955-209aa40c-reviewer-r1';"
# → 存在，rev=1，hash=sha256:3e8debc9…（与 verdict 一致）
```
说明：`task_verdict_events.role_contract_revision_id` 列本身为空串，但同一 revision id 已完整写入 `reviewer_identity.role_contract.id` 且可在 `role_contract_revisions` 按 hash 解析；投影实测未 UNVERIFIED（见二、c）。不构成阻断。

**前提 A：PASS**

---

## 二、前提 B：lease / fencing 溯源

命令：
```bash
sqlite3 "file:...?mode=ro" -header -line "select * from task_leases where lease_id='L-6abc56d524c28285';"
```

| 项 | 值 | 判定 |
| --- | --- | --- |
| lease_id / role | `L-6abc56d524c28285` / `reviewer` | PASS |
| agent_id / session_id / model_id | `reviewer-leasefix-01` / `sess-leasefix-review-20261129-01` / `deepseek-v4-flash` | PASS（= verdict 的 reviewer 身份） |
| fencing_counter | 1 | PASS |
| 活跃窗口 | acquired_at=1795909389.0，expires_at=1795912989.0 | — |
| verdict.submitted_at | 1795909582.0 | **位于 [1795909389, 1795912989] 内** PASS |
| status / released_at | released / 1795909606.0（在 verdict 之后释放） | PASS |

**前提 B：PASS**

---

## 三、前提 C：handoff 证据 sha256

```bash
sqlite3 "file:...?mode=ro" -header -line \
  "select event_id,task_id,reason_code,evidence_path,evidence_hash from task_events where event_id=18662;"
# → handoff_structured；evidence/T-1795907559955-209aa40c/rereview-evidence-20261129.md
#   evidence_hash=f2034ffbddf7bf1669f0893ab29d88763b7a2383a0ea2f564bb80d648425a1f4
sha256sum evidence/T-1795907559955-209aa40c/rereview-evidence-20261129.md
# → f2034ffbddf7bf1669f0893ab29d88763b7a2383a0ea2f564bb80d648425a1f4
```
自行复算逐字节一致（8174 bytes 文件）。**前提 C：PASS**

---

## 四、实质裁决（独立复核，非采信自报）

### 4.1 源码（`git show 0eabd72`，2 文件 +77/-6）

- `_lease_holder_identity`（tools_lease.py:28-61）：四字段**原样**写入，无 `or "unknown"` / hostname / `"mcp"` 任何默认值填充；`if agent_instance_id:` 才并入第五键，空串不并入 → 满足「零默认值 + 条件并入」。
- 三工具键集（当前文件实读）：
  - `lease.acquire`：`{task_id, role, identity, ttl_seconds}`
  - `lease.renew`：`{task_id, role, token, identity, ttl_seconds}`
  - `lease.release`：`{task_id, role, token, identity}`（**无 ttl_seconds**）
  - 顶层扁平 `agent_id/session_id/model_id` 全部移除；`grep` 证明扁平三键仅出现在 `_lease_holder_identity` 内部构造与范围外 `admin.assignment_create`（:250）。
- `identity.role` 三工具均取同一 `role` 变量，恒等于 `params.role`。
- 无本地短路：函数体只有一次 `_route` 调用，无 `E_IDENTITY_INCOMPLETE` 本地返回。
- 未越界：commit 仅 `server/tools/tools_lease.py` + `docs/mcp_tools.md`；daemon Rust / `db/schema.py` / `cli/main.py` 零改动（`git show --stat` 复核）。
- 文档同步：`docs/mcp_tools.md` 参数列补 `agent_instance_id?`，并新增 holder identity 组装说明（嵌套、无扁平、空串不并入、不填默认值）。

### 4.2 测试（`git show 4b92acf`，2 文件 +398/-4）

- governance 孪生件：`WRITE_ROUTE_CASES` 新增 3 条 lease 写（严格 `==`），`LEASE_ROUTE_CASES` 三条期望改成嵌套 identity（acquire 4 键含 role、renew 三空串+role+ttl、release 无 ttl），并新增参数化否定断言 `test_lease_write_params_have_no_flat_identity_keys`。
- 新文件 `tests/test_mcp_tools_lease_identity.py`：覆盖 helper 存在性/私有性、`agent_instance_id` 非空并入/空串不并入、空字段不填默认值、四字段全空不本地短路（stub `_route` 仍返回 `{ok:True}`）、`identity.role == params.role`（默认 implementer + 显式 reviewer）、三工具形状与 release 无 ttl。
- 测试仅 stub 模块级 `_route`，不连真 daemon，无共享状态污染。

### 4.3 独立导出真实 wire 形状（本人执行，非跑 reviewer 的断言）

以 fake FastMCP 注册工具 + 打桩 `_route`，直接导出修复后工具壳的真实 params：
```
lease.acquire {"identity":{"agent_id":"agent-1","model_id":"model-1","role":"implementer","session_id":"sess-1"},"role":"implementer","task_id":"T-001","ttl_seconds":3600.0}
lease.renew   {"identity":{"agent_id":"","model_id":"","role":"implementer","session_id":""},"role":"implementer","task_id":"T-001","token":"token-abc","ttl_seconds":3600.0}
lease.release {"identity":{...同上4键...},"role":"implementer","task_id":"T-001","token":"token-abc"}
lease.acquire(role=reviewer, agent_instance_id=inst-x) → identity 含 "agent_instance_id":"inst-x"
release keys = ['identity','role','task_id','token']   # 无 ttl_seconds
```
与 T3 期望逐键相等，`identity.role == role` 恒成立。

### 4.4 复核 reviewer 加强证据（本次最关键判据）——**成立**

1. 代码层：`task_collab_lease.rs:1620-1631`（renew）与 `:1805-1816`（release）的 holder 校验被 `if let Some(id) = identity.as_ref()` 包裹；`parse_action_identity` 缺 `params["identity"]` 时返回 `Ok(None)`。故扁平直打时 identity=None，holder 校验被**静默跳过**；嵌套下发后才生效。
2. 本人独立复现（CLI，真 token + 故意错 agent_id）：
   ```bash
   cw lease renew T-1795907559955-209aa40c --role reviewer --token 1c772b7e… \
     --agent-id WRONG-agent --session-id sess-leasefix-adjudication-20261129-01 --model-id deepseek-v4-flash
   # → {"ok":false,"reason":{"code":"E_LEASE_HOLDER_MISMATCH","message":"holder Identity 与 lease (L-fe99166b794f0052) 不一致"}}
   ```
3. 端到端（经**修复后的 MCP 工具壳**直连真 daemon，`CW_DAEMON_TRANSPORT=http`）：
   ```python
   tools_lease.register(fake_mcp); fake_mcp.tools["lease_renew"](task, "reviewer", token, "WRONG-agent", sess, model)
   # → DaemonRemoteError: E_LEASE_HOLDER_MISMATCH: holder Identity 与 lease (L-fe99166b794f0052) 不一致
   ```
   若工具壳仍下发扁平 wire，identity 将为 None 而静默成功；实际返回 HOLDER_MISMATCH，证明修复后嵌套 identity 确已上线并**真正恢复 holder 校验语义**，不只是"不报错"。

### 4.5 复核 reviewer「敏感性自检」——**成立且可量化**

按旧扁平 wire 形状重算两孪生件的判别力（本人脚本，非改文件）：
- 每文件命中 5 类断言站点：`strict_eq` + `flat_agent_id` + `flat_session_id` + `flat_model_id` + `identity_missing`；
- 每文件 3 条 write 用例 → 每文件 15 站点，两文件合计 **30 站点**（governance 15 + unsupported 15）。
说明 strict `==` 与否定断言双重守住，扁平回归不可能蒙过。

### 4.6 独立实测（`C:\Python314\python.exe`，pytest 9.0.2）

```
tests/test_http_unsupported_error_cutover.py            → 56 tests, 0 failed, 0 error, 0 skipped
三文件合并（governance + lease_identity + unsupported）  → 189 tests, 0 failed, 0 error, 0 skipped
```
与 reviewer 报数一致（junitxml 解析，规避 pytest 9 不打印末行 summary）。

### 4.7 范围外观察（不阻断，背书 reviewer F11）

`tools_lease.py:250` 的 `admin.assignment_create` 仍下发扁平三键，daemon `admin_handlers.rs:714-724` 以 `require_str_param` 直读扁平键——属另一契约面，符合本单禁区与范围，不构成不一致。

**实质裁决：ACCEPT**

---

## 五、apply / close 回执

- 先以 `--role reviewer` 取租（adjudicator 的 apply/close 结构性要求 reviewer lease；未另行持有 adjudicator lease）：
  ```
  cw lease acquire T-1795907559955-209aa40c --role reviewer --agent-id adjudicator-leasefix-01 \
    --session-id sess-leasefix-adjudication-20261129-01 --model-id deepseek-v4-flash \
    --agent-instance-id inst-leasefix-adjudication-20261129-01 --ttl 3600
  → lease_id=L-fe99166b794f0052, fencing_counter=2, expires_at=1795913503.0
  ```
- apply：
  ```
  cw task apply T-1795907559955-209aa40c --role reviewer ... --lease-token 1c772b7e… --fencing-counter 2
  → ✓ Task applied（applied_at=1795909918.5354445）
  ```
- close：
  ```
  cw task close T-1795907559955-209aa40c --role reviewer ... --lease-token 1c772b7e… --fencing-counter 2
  → ✓ Task closed（closed_at=1795909921.1407142）
  ```
- 事件（`task_events`）：
  - **apply → event_id 18668**（review→applied，role=reviewer，seq 1786265412951）
  - **close → event_id 18669**（applied→closed，role=reviewer，seq 1786265412952）
  - 关联 assignment_completed：18670（reviewer）/ 18671（adjudicator）/ 18672（executor）
- 释放：
  ```
  cw lease release ... --role reviewer --token 1c772b7e…
  → {"ok":true,"lease_id":"L-fe99166b794f0052","status":"released","released_at":1795909925.0}
  ```
  租约审计：`task_lease_events` 8372(acquire, fencing=2) / 8373(release, fencing=2)。

终态：
```
cw task next-action T-1795907559955-209aa40c
→ Decision: COMPLETE / Action: NONE / Routing: complete / finalize
cw task show ... → lifecycle_status: closed, workflow_status: completed, review: not_in_review
```

过程说明：取租后 `next-action` 曾显示 READY/REVIEW（active_lease_role 按 id ASC 命中 reviewer），属已知投影盲区，未阻断 apply/close，close 后自然收敛为 COMPLETE/NONE。

## 六、未修改声明

本人未修改任何源码 / 测试 / 既有证据文档；未直写 SQLite；未重启共享 daemon；未触碰 `rust_ext/src/daemon/snapshot_state.rs`。仅新增本裁决证据文件。
