# T-1795908800942-1130452c 治理裁决证据（adjudicator / blind_first_pass 终裁）

- 裁决人：`adjudicator-leasefix-01` / `inst-leasefix-adjudication-20261129-01` / `sess-leasefix-adjudication-20261129-01` / `deepseek-v4-flash`
- 角色：adjudicator（全新独立身份，未复用 executor-leasefix-01 / reviewer-leasefix-01）
- 任务：`tests/test_http_unsupported_error_cutover.py:LEASE_ROUTE_CASES fix 断言改嵌套 identity 形状（T1 连带失效）`
- 结论：**ACCEPT** → 已 apply + close，终态 `closed / completed / COMPLETE`

> 只读核查：`sqlite3 "file:C:/Users/wanpi/.callwarden/callwarden.db?mode=ro"`；无任何直写。

---

## 一、前提 A：verdict 落账

```bash
sqlite3 "file:...?mode=ro" -header -line "select * from task_verdict_events where id=950;"
```

| 项 | 值 | 判定 |
| --- | --- | --- |
| id / verdict_id | 950 / `V-acf63494df32dd58064972cd` | PASS |
| overall / phase | `pass` / `blind_first_pass` | PASS |
| task_id | `T-1795908800942-1130452c` | PASS |
| step_id | `S-1795908800954-11eb1c6c`（= 唯一 Done step implement，#0） | PASS |
| contract_id / rev / hash | `TC-T-1795908800942-1130452c` / 1 / `sha256:35249130…` | PASS |
| role_contract | `rcr-T-1795908800942-1130452c-reviewer-r1` rev1 / `sha256:3e8debc9…` | PASS |
| reviewer 五元组 | `reviewer-leasefix-01` / `inst-leasefix-review-20261129-01`（非空）/ `sess-leasefix-review-20261129-01` / `deepseek-v4-flash` / `reviewer` | PASS |
| normalization_version | `verdict-normalization/v1` | PASS |
| normalization_rules_hash | `sha256:b41cbdb3…`（`verdict_normalization_rules` 存在同 hash，吊销数 0） | PASS |

核验命令：
```bash
sqlite3 "file:...?mode=ro" "select id,task_id,step_index,action,status from task_steps where task_id='T-1795908800942-1130452c';"
# → S-1795908800954-11eb1c6c | 0 | implement | done
sqlite3 "file:...?mode=ro" "select id,contract_id,revision,contract_hash from task_contract_revisions where task_id='T-1795908800942-1130452c';"
# → 1702 | TC-T-1795908800942-1130452c | 1 | sha256:35249130…（与 verdict 一致）
```
`role_contract_revision_id` 列同样为空串（与 T1 同源现象），但 revision id 已在 `reviewer_identity.role_contract.id` 与 `role_contract_revisions` 中完整可解析，投影实测未 UNVERIFIED。

**前提 A：PASS**

---

## 二、前提 B：lease / fencing 溯源

```bash
sqlite3 "file:...?mode=ro" -header -line "select * from task_leases where lease_id='L-8cbe95f9ca92d20f';"
```

| 项 | 值 | 判定 |
| --- | --- | --- |
| role | reviewer | PASS |
| holder | `reviewer-leasefix-01` / `sess-leasefix-review-20261129-01` / `deepseek-v4-flash`（= verdict reviewer） | PASS |
| fencing_counter | 1 | PASS |
| 窗口 | acquired 1795909617.0 → expires 1795913217.0 | — |
| submitted_at | 1795909648.0 ∈ 窗口内 | PASS |
| status | released（1795909672.0，晚于 submit） | PASS |

**前提 B：PASS**

---

## 三、前提 C：handoff 证据 sha256

```bash
sqlite3 "file:...?mode=ro" -header -line "select event_id,reason_code,evidence_path,evidence_hash from task_events where event_id=18665;"
# → handoff_structured；evidence/T-1795908800942-1130452c/rereview-evidence-20261129.md
#   evidence_hash=d24d8440dd1232563848c9dbb616ec96d51a00c9fb6e0cb0afc417104c5bd5f9
sha256sum evidence/T-1795908800942-1130452c/rereview-evidence-20261129.md
# → d24d8440dd1232563848c9dbb616ec96d51a00c9fb6e0cb0afc417104c5bd5f9
```
逐字节一致。**前提 C：PASS**

---

## 四、实质裁决（独立复核）

### 4.1 范围（`git show --numstat 1883ebc`）

```
48  4  tests/test_http_unsupported_error_cutover.py
```
仅 1 文件 +48/-4；源码 `server/tools/`、`docs/`、daemon Rust、`db/schema.py`、`cli/main.py` 零改动；`rust_ext/src/daemon/snapshot_state.rs` 未触碰。

### 4.2 三条 expect_params 与 T1 实际输出逐键相等（本人独立导出 T1 wire 形状后比对）

本人以 fake FastMCP + 打桩 `_route` 直接导出 T1 修复后工具壳的真实 params（非跑 reviewer 断言）：
```
lease.acquire identity = {agent_id:"agent-1", session_id:"sess-1", model_id:"model-1", role:"implementer"}  # 恰 4 键，无 agent_instance_id
lease.renew   identity = {agent_id:"", session_id:"", model_id:"", role:"implementer"} + token + ttl_seconds
lease.release identity 同上 4 键 + token（无 ttl_seconds）
```
`identity` 恰为 4 键（args 未传 `agent_instance_id`，helper 空串不并入）→ 与文件 `LEASE_ROUTE_CASES` 期望逐键相等；release 无 `ttl_seconds` 一致；`identity.role == role == "implementer"`。

### 4.3 args 元组 / rpc / op_class / 只读用例未动（本人加载 1883ebc^ 与 1883ebc 两版模块逐条比对）

```
lease_acquire     args_same=True rpc_same=True op_same=True expect_changed=True
lease_renew       args_same=True rpc_same=True op_same=True expect_changed=True
lease_release     args_same=True rpc_same=True op_same=True expect_changed=True
lease_status      args_same=True rpc_same=True op_same=True expect_changed=False
lease_list_events args_same=True rpc_same=True op_same=True expect_changed=False
```
仅三条 write 用例 expect_params 变更；两条 READ_ONLY 完全未动。

### 4.4 fail_closed 逻辑未动

```
inspect.getsource(test_lease_tool_fail_closed_no_local_fallback) old == new → True
```
（两版函数源码逐字相同，assert 数同为 1；实跑参数化 5/5 通过，见 4.6。）

### 4.5 新增否定断言合格（镜像 governance :609-637）

- 同参数化过滤（`LEASE_ROUTE_CASES` 中三种 lease write）、同三个 flat key 断言、同 `identity` 为 dict 断言，仅 `len(calls)==1` 带消息、docstring 指明镜像来源。
- 复用文件既有 helper：`_import_tool_module(:54)` / `_register_tools(:59)` / `_route_recorder(:76)`；`grep` 确认文件内 `def _route_recorder` 仅 1 处，无第二套 recorder。
- 判别力复核（本人脚本，按旧扁平 wire 形状重算）：两孪生件各命中 5 类断言站点（strict_eq / flat_agent_id / flat_session_id / flat_model_id / identity_missing），每文件 3 用例 × 5 = 15 站点，合计 30。unsupported 侧新增后不再可被扁平回归蒙过。

### 4.6 独立实测（`C:\Python314\python.exe`，pytest 9.0.2，junitxml 解析）

```
pytest tests/test_http_unsupported_error_cutover.py
→ tests=56 failures=0 errors=0 skipped=0
pytest tests/test_http_governance_error_cutover.py tests/test_mcp_tools_lease_identity.py tests/test_http_unsupported_error_cutover.py
→ tests=189 failures=0 errors=0 skipped=0
```

**验收口径订正**：本单 check_items 原文「13 passed」为 planner 类级/文件级计数混淆（类级 13、文件级 56 = 53 原有 + 3 新增；当前基线另有既有用例扩充，实测 56）。按 `.design/mcp-identity-wiring/task-map.md §8.6.1` 订正口径，判据为「0 failed / 0 error」，**不以 13 为门槛，不据此 RETURN**。

### 4.7 已知非阻断项知悉

- T3 handoff 的 `report_request_id` 为占位值 `req-1795908868-leasefix-t3-report`；真实 report request_id 为 `req-8bcf4ad32d8e`（`task_events` 18640 `reported` 行实测）。daemon 仅对 `executor_ready_for_review` 做三元组校验，`reviewer_pass` 不校验该字段 → **不影响状态机**。本裁决仅作台账洁净性备注，不构成 RETURN 理由（避免重复 adjudicator assignment）。
- 本单与 T1 同形：T1 已 ACCEPT 并 close，本单补齐 unsupported 孪生件的对称守卫，二者构成完整同形的契约变更。

**实质裁决：ACCEPT**

---

## 五、apply / close 回执

- 取租（reviewer role，adjudicator 的 apply/close 结构性要求）：
  ```
  cw lease acquire T-1795908800942-1130452c --role reviewer --agent-id adjudicator-leasefix-01 ...
  → lease_id=L-270a0efd449682ea, fencing_counter=2, expires_at=1795913566.0
  ```
- apply：`✓ Task applied`（applied_at=1795909968.7492783）→ **event_id 18673**（review→applied，role=reviewer，seq 1786265412954）
- close：`✓ Task closed`（closed_at=1795909970.718622）→ **event_id 18674**（applied→closed，role=reviewer，seq 1786265412955）
- 关联 assignment：18667（queued adjudicator）/ 18675（assignment_completed adjudicator）
- 释放：`{"ok":true,"lease_id":"L-270a0efd449682ea","status":"released","released_at":1795909973.0}`
  租约审计：`task_lease_events` 8374(acquire, fencing=2) / 8375(release, fencing=2)

终态：
```
cw task next-action T-1795908800942-1130452c → COMPLETE / NONE
cw task show ... → lifecycle_status: closed, workflow_status: completed, review: not_in_review
```

## 六、未修改声明

未改源码 / 测试 / 既有证据；未直写 SQLite；未重启共享 daemon；未触碰 `rust_ext/src/daemon/snapshot_state.rs`。仅新增本文件。
