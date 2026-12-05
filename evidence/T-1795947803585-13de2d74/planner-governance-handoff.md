# Planner 治理材料交接说明 — T-1795947803585-13de2d74

- **feature**: daemon-autostart-followups / `_WIN32_BREAKAWAY_FALLBACK_ERRORS` 收窄为 `{801}` 并补回归锁
- **R 阶段**: R3 契约与基线修订 + R4 建单前置（pre-cutover 内部治理桥接；本次不建新单）
- **生成时间**: 2026-11-30T10:28:00Z
- **依据 HEAD**: 派工登记 `d358431`（merge）；实测 HEAD `a3e15a40fbcf9dd05e74c3aa0d600d8d5d929f4a`（其后多 3 个只读治理子命令提交，与本任务无关）；修复提交 `5e68c1169be07878ea325cceb8665cae666279d1`
- **通道**: CLI（`py -3 cw.py`，cw 0.3.23，Python 3.14.3）；MCP 未接入
- **dispatch**: T-1795947803585-13de2d74 / planner-scope-fix
- **角色**: planner（蓝图远）；本轮只产出设计/证据材料，不执行任何治理写入

---

## 1. 两个 finding 都是治理缺陷，不是实现缺陷

verdict `V-613470bb03c74dc39f44227d` 的 2 个 blocker，`owner_route` 均为 `planner`：

- **Finding 1（scope 记录缺陷）**：代码改动 `tests/test_host_process_registry.py:710` 把旧断言 `{5,801}` 同步为 `{801}`（commit `5e68c11`），在用户 chat 中已获批准，技术正确；但 daemon 记录的 Task Contract r1 `allowed_edit_scope` 只含 `server/daemon_autostart.py` 与 `tests/test_daemon_autostart_windows.py`，没有权威的 Planner scope revision 回执。**缺的是记录，不是代码** → 由 `contract-revise` 追加 r2 追认。
- **Finding 2（步骤记录缺陷）**：步骤 #1 `S-1795947803597-148b3528`（test）仍为 `failed`，该失败记录的是 `5e68c11` 之前的 rc=1（旧断言未同步）；之后 provenance 绑定的 `fix_defect` 步骤 #2 `T-1796029917412-b15c60b8` 已 `done`，冻结范围复跑 `47 passed rc=0`。**缺的是 append-only 的 `step_resolved` 事件，不是代码** → 由 `step-resolve` 清除。

结论：无需改任何生产代码或测试；仅需两条 append-only 治理写入闭合记录。

---

## 2. 产出文件清单（绝对路径 + SHA-256）

| 文件 | 用途 | SHA-256 |
| --- | --- | --- |
| `c:/git_work/callwarden/evidence/T-1795947803585-13de2d74/scope-revision-r2.envelope.json` | contract-revise 的 `--envelope-path`（revision=2 契约体） | `d6d3442a55c05a0572f12fea223ad0b055735d802771b71d3b5856174c52c4f0`（文件字节）；daemon 侧预期 r2 contract hash = `sha256:1cb61be28ed812df224196929fa0c9bc10ce7fa3f99d0d77e71941634a39900b`（按 c14n 复算，供回执核对，非写入参数） |
| `c:/git_work/callwarden/evidence/T-1795947803585-13de2d74/scope-revision-evidence.json` | contract-revise 的 `--evidence-path` / `--evidence-hash` | `b0414fe547322ffec5edccd5aea9b148a5a898ed760df516b` |
| `c:/git_work/callwarden/evidence/T-1795947803585-13de2d74/step-resolve-evidence.json` | step-resolve 的 `--evidence-path` / `--evidence-hash` | `3a12078e66c6092a7a9ae58dcdb49c7f8b2b601877a47cba22f3d34cb35e4b22` |
| `c:/git_work/callwarden/evidence/T-1795947803585-13de2d74/planner-step-resolve-pytest.txt` | 47 passed rc=0 的 pytest 原始输出（被 step-resolve evidence 引用） | `9358a75bd71c7894952ffacfe1d7ccfcccff5769742de1d75aca0381f10fc350` |
| `c:/git_work/callwarden/evidence/T-1795947803585-13de2d74/planner-governance-handoff.md` | 本交接说明 | — |

**追溯只写于此**：`task-map.md` 本轮不新建（pre-cutover 无新单；既有单即 `T-1795947803585-13de2d74`，步骤 #0/#1/#2 见下）。

---

## 3. 关键事实（CLI 实测，2026-11-30）

- lifecycle=review / workflow=remediation_pending / verdict=blocked（2 findings）/ contract `TC-T-1795947803585-13de2d74` r1 hash=`sha256:a6683f4abdd71cf15b8957e1a1f32b32df527f646aebceae7151e3f29a3aba82`
- 步骤：`#0 [done] fix` = `S-1795947803596-14898908`；`#1 [failed] test` = `S-1795947803597-148b3528`；`#2 [done] fix_defect` = `T-1796029917412-b15c60b8`
- 步骤 #2 result 的 `remediation_of_step_id` = `S-1795947803597-148b3528`，daemon 的 `E_REMEDIATION_STEP_MISMATCH` 校验满足
- 测试复跑：`py -3 -m pytest tests/test_daemon_autostart_windows.py tests/test_host_process_registry.py` → `47 passed in 3.42s`，`PYTEST_EXIT=0`
- 当前任务无 active lease（3 条历史 lease 全部 released）；执行治理写入前需按投影 acquire 对应 lease
- `contract-show` 子命令存在但 daemon 报 `method_not_found: task.contract_body.get`，r1 envelope 通过只读 sqlite（`mode=ro`）实取，非猜测

---

## 4. 给 Adjudicator 的命令顺序（由持 lease 的 adjudicator 执行；planner 不执行）

> 所有命令在 `c:/git_work/callwarden` 下执行。`<...>` 为执行者按自己注册身份/投影填写的字段。`request_id` 为稳定幂等键，同一命令重放必须一致。

### 步骤 A — 先取 reviewer lease（contract-revise 必需）

```
py -3 cw.py lease acquire T-1795947803585-13de2d74 --role reviewer `
  --agent-id <ADJ_AGENT_ID> --agent-instance-id <ADJ_INSTANCE> `
  --session-id <ADJ_SESSION_ID> --model-id <ADJ_MODEL_ID> --json
```
记下返回的 token 与 fencing_counter（只在本进程使用，不写入日志/证据）。

### 步骤 B — contract-revise 追加 r2（闭合 finding 1）

```
py -3 cw.py task contract-revise T-1795947803585-13de2d74 `
  --envelope-path evidence/T-1795947803585-13de2d74/scope-revision-r2.envelope.json `
  --expected-previous-hash sha256:a6683f4abdd71cf15b8957e1a1f32b32df527f646aebceae7151e3f29a3aba82 `
  --workspace-id 1 --workspace-instance-id 4baea3ff12c2ea5c `
  --request-id <REQ_CONTRACT_REVISE_R2> `
  --evidence-path evidence/T-1795947803585-13de2d74/scope-revision-evidence.json `
  --evidence-hash b0414fe547322ffec5edccd5aea9b148a5a526754819ceca5a898ed760df516b `
  --lease-token <REVIEWER_TOKEN> --fencing-counter <N> `
  --agent-id <ADJ_AGENT_ID> --agent-instance-id <ADJ_INSTANCE> `
  --session-id <ADJ_SESSION_ID> --model-id <ADJ_MODEL_ID> `
  --role adjudicator --json
```
- envelope 字段已按 daemon 源码 `task_contract_revise.rs` 逐项校验通过（见 §5）。
- 回执核对：`revision=2`、`previous_revision=1`、`previous_contract_hash`=r1 hash、`contract_hash`≈§2 预期值。若 fencing 过期，重新 acquire 后以**同一 request_id** 重放。

### 步骤 C — step-resolve 清除 failed 记录（闭合 finding 2）

```
py -3 cw.py task step-resolve T-1795947803585-13de2d74 `
  S-1795947803597-148b3528 `
  T-1796029917412-b15c60b8 `
  <REQ_STEP_RESOLVE> `
  --evidence-path evidence/T-1795947803585-13de2d74/step-resolve-evidence.json `
  --evidence-hash 3a12078e66c6092a7a9ae58dcdb49c7f8b2b601877a47cba22f3d34cb35e4b22 `
  --agent-id <ACTOR_AGENT_ID> --agent-instance-id <ACTOR_INSTANCE> `
  --session-id <ACTOR_SESSION_ID> --model-id <ACTOR_MODEL_ID> `
  --role planner `
  --lease-token <IMPLEMENTER_TOKEN> --fencing-counter <M> --json
```

⚠️ **与派工描述的入口差异（如实回报，不伪造）**：派工记「step-resolve 的 `--role` 接受 planner」。CLI `--role` 确为自由字符串（help 列 `planner/implementer/reviewer/tester`），但 daemon 源码 `task_collab_lifecycle.rs:1077-1084` 的 `handle_task_step_resolve` **硬编码以 `implementer` 作用域校验 lease**（`validate_lease_for_mutation(..., "implementer", ...)`），且要求完整 identity（`agent_id/session_id/model_id/role` 非空）。因此：
- `--role planner` 可填（作为 identity 的 acting role 落 provenance），**但 lease 必须是 implementer 作用域**，不能用 reviewer lease；
- 执行者须先用自己注册的五字段身份 acquire `implementer` lease 取 `<IMPLEMENTER_TOKEN>`/`<M>`，再以**同一身份**调用 step-resolve，否则触发 `E_LEASE_HOLDER_MISMATCH`；
- 若选择由 planner 身份执行，`--role planner` 与 implementer lease holder 是同一注册身份即可满足；若 lease 由 executor 身份持有，则 `--role`/identity 须与 holder 一致（不可用 planner 身份套 executor lease）。
- 步骤 A 的 reviewer lease 用于步骤 B；步骤 C 需要另取 implementer lease，二者不可互用。

### 步骤 D — 回读复核

```
py -3 cw.py task next-action T-1795947803585-13de2d74 --workspace-instance-id 4baea3ff12c2ea5c --json
py -3 cw.py task show T-1795947803585-13de2d74 --flat
```
确认：contract revision=2、步骤 #1 的 failed 已被 `step_resolved` 事件解析、verdict 仍为历史记录（不覆盖）。apply/close 仍由 adjudicator 在全部门禁满足后另行执行（本轮不涉及）。

---

## 5. envelope 字段自校验（对照 daemon 源码 `task_contract_revise.rs`）

| 校验项 | 结果 |
| --- | --- |
| `contract_id` 不变（`TC-T-1795947803585-13de2d74`） | PASS |
| `revision` = current+1 = 2 | PASS |
| `supersedes_revision` = current = 1 | PASS |
| `supersedes_contract_hash` = 当前 r1 hash | PASS |
| `profile` ∈ {research,design,code_change,high_risk,review} = `code_change` | PASS |
| `objective` / `source_provenance` 非空字符串 | PASS |
| `interfaces` / `allowed_edit_scope` / `acceptance_clauses` / `risks` / `rollback` / `dependencies` 均为非空字符串数组 | PASS |
| `allowed_edit_scope` 含 `tests/test_host_process_registry.py`（finding 1 要求） | PASS |
| identity_policy=legacy_identity_v1 → 走 legacy 授权路径（完整 identity + reviewer lease + adjudicator role） | PASS |

门禁四件套：方案对比 ≥2（r2 append-only 追认 vs 不入 scope 而依赖 chat 批准）、被否决理由（chat 批准无权威回执，fail-closed 不认）、异常场景矩阵（E_TASK_CONTRACT_REVISE_* / E_LEASE_* / E_REMEDIATION_STEP_MISMATCH / E_REQUEST_ID_REUSE_MISMATCH 已覆盖）、未决项三态（见 §6）——**齐**。

---

## 6. 未决项（状态标注）

- **confirmed**：finding 1/2 均为治理记录缺陷、owner_route=planner；冻结范围 47 passed rc=0；r1 hash / 步骤 id / remedation provenance 均实测。
- **assumption**：r2 的 `profile=code_change`、`identity_policy=legacy_identity_v1` 沿用 r1，未改变任务语义；adjudicator 持有可注册的 adjudicator 身份与 reviewer/implementer lease 能力——需执行者按环境与投影确认。
- **open（阻塞治理写入，不阻塞本轮材料交付）**：
  1. `contract-revise` / `step-resolve` 的 lease token 与 fencing counter 在写入时才能取得；本轮无 active lease，执行者须先 acquire。**阻塞步骤 B/C 的实际执行**。
  2. step-resolve 的 lease 作用域入口差异（§4 步骤 C ⚠️）：daemon 硬编码 implementer lease 与派工「--role planner」描述不完全一致。**阻塞步骤 C 的一次性成功，需执行者按 daemon 源码取 implementer lease**。
  3. 实测 HEAD `a3e15a40` 与派工登记 `d358431` 不一致（多 3 个只读治理提交）；工作树另有未暂存文件 `rust_ext/src/daemon/task_collab_tests_governance.rs`（M）及派工点名的 `deliverables/software-company/server_authority_residue_audit.json`（纯换行差异）——本轮一律未触碰。**不阻塞材料交付，供主理人派工对账**。
  4. `cw task contract-show` 返回 `method_not_found: task.contract_body.get`（daemon 未注册该 RPC），r1 envelope 经只读 sqlite 取得。**不阻塞（已有替代取证路径）**。

---

## 7. Handoff

```
Handoff:
  task_id: T-1795947803585-13de2d74
  step_id: null
  from_role: planner
  outcome: planner_replan_required   # design-only：pre-cutover 不持久化，仅随交接文本传递修订意图
  next_role: adjudicator
  next_action: 用 reviewer lease 执行 contract-revise 追加 r2（finding 1），再用 implementer lease 执行 step-resolve 清除 S-1795947803597-148b3528 的 failed（finding 2）
  reason: 两条 finding 均为 owner_route=planner 的治理记录缺陷；planner 已产出 envelope+evidence，仅持 lease 的 adjudicator 可落 append-only 治理写入
  independence_requirement: required
  request_id: <由 adjudicator 为每条治理写入生成并固定>
  report_request_id: unavailable
  evidence_path: evidence/T-1795947803585-13de2d74/scope-revision-evidence.json
  evidence_hash: b0414fe547322ffec5edccd5aea9b148a5a526754819ceca5a898ed760df516b
  identity:
    agent_id: <planner 注册身份，本轮未执行治理写入，不适用 lease>
    agent_instance_id: unavailable
    session_id: <当前 planner session>
    model_id: <当前模型>
    role: planner
```

> 说明：`planner_replan_required` 在 `planner_governance_v1` 声明前为 design-only，daemon 不会持久化该 outcome；本交接为 pre-cutover 内部治理桥接的结构化文本，不声称已产生 daemon 事件。真正落库的是 adjudicator 执行的 `contract-revise` 与 `step-resolve`。
