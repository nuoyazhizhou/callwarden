# REQ-SUPERSEDE-TERMINAL · 端到端证据（end-to-end-evidence.md）

- 生成时间：2026-12-01 ｜ feature：supersede-terminal-state ｜ task：`T-1796090376982-888a4f2c`
- 实施 executor：executor-supersede-term-01（session d41580bf-aa10-48c2-942f-e1c7da3e0da7，model glm-5.3-flash）
- 契约：`TC-T-1796090376982-888a4f2c` r3，hash `sha256:f0d31ca4b803f396079aeb0d92e1c9c91d4351ab1c7bc2590b42e2504833c3ce`，identity_policy `legacy_identity_v1`
- 实施基线：HEAD `03f068a`（r3 AC-5 锚点；含 1f3efd9e / 9a3c79e / 03f068a，三者均已验证为本单提交祖先）

---

## §1 提交清单（hunk 级，message 内嵌 task_id）

| commit | 内容 | 文件 |
|---|---|---|
| `7971fdb` | step#0：supersede 指针终态短路 + superseded_outcome + workflow_status_for superseded 臂（+61 行） | `rust_ext/src/daemon/task_loop/next_action.rs` |
| `1e9c11d` | step#1：5 个新用例 + setup_supersede_pointer helper（+121/-2 行） | `rust_ext/src/daemon/task_loop/next_action_test.rs` |
| `e513e5b` | AC-6 daemon 权威防线：claim status 检查后查指针命中即拒 `E_TASK_SUPERSEDED_CLAIM_FORBIDDEN` + 内嵌守卫测试 mod（+169 行） | `rust_ext/src/daemon/task_collab_lease.rs` |
| （未提交，随本证据文件入库） | AC-6 CLI 附加防线：`_governance_gate` superseded 拒绝臂 `E_TASK_SUPERSEDED_WRITE_FORBIDDEN` | `cli/main.py` |

文件 sha256（实施后工作树）：

```
c313e1f6ae5e503e9d43bf08e3211e9944001893668e606aa33a86168ad6d357  rust_ext/src/daemon/task_loop/next_action.rs
9b29b12733a3fbd5262919df953ad82db5a45b4ed6bd2996113d5e9d6266d758  rust_ext/src/daemon/task_loop/next_action_test.rs
26d44b037dfc5795d4c5c46202ab19a1fd8c4fb7378e75933dc2d4251cfe3d9b  rust_ext/src/daemon/task_collab_lease.rs
36d7ea663515650401b8c867f0de833c6573bb1d6f819d3ba7c7610c908727fc  cli/main.py
```

**scope 声明（contract r3 allowed_edit_scope 权威）**：本单实际改动 4 文件，全部在 6 文件 scope 内；
`task_collab_lease_test.rs` 在 scope 登记**未创建**——AC-6 claim 守卫测试以内嵌 `#[cfg(test)] mod
supersede_claim_guard_tests` 落在 `task_collab_lease.rs` 内，避免为接线新测试文件而触碰 scope 外的
`task_collab.rs` / `task_collab_tests.rs`（偏差详见 §8）。

---

## §2 AC-1 · 两笔 12-01 实例端到端治理投影对账（live daemon）

实例与指针（daemon 权威库 `task_supersede_relations` 只读核对）：

| supersedence_id | superseded_task_id | superseding_task_id | reason_code | actor_role | evidence_hash |
|---|---|---|---|---|---|
| `SUP-cf3f8ece66eb8a70` | `T-1795513182788-09a23f38` | `T-1795513761767-d77a6c10` | governance_supersede | adjudicator | `2428b36d…925c` |
| `SUP-c2f060e9a44cd1a4` | `T-1795451985855-842b3b64` | `T-1795466935294-3433ca6c` | governance_supersede | adjudicator | `2428b36d…925c` |

两卡 `tasks.status` 均为 `in_progress`、`task_contract_revisions` 0 行、binding 1 条——正是 r2 风险链描述的
「status 未改 + 无合同」形态。

### 修复前 live 投影（旧 daemon，版本 20261201-093601-1f3efd9e1551）

```
✓ 治理投影：T-1795513182788-09a23f38
  lifecycle_status: in_progress
  workflow_status: governance_blocked
  next_action: none
  blocking_reason: Task Contract 缺失、多版本冲突或 revision 链不连续（无法验证 hash）
```
（第二卡同形态：`governance_blocked / none`。）

### 修复后 live 投影（daemon 重建后，版本 20261201-112556-1e9c11d65f2c，含 7971fdb/1e9c11d）

```
✓ 治理投影：T-1795513182788-09a23f38
  lifecycle_status: superseded
  workflow_status: superseded
  next_action: finalize
  next_role: superseded
✓ 治理投影：T-1795451985855-842b3b64
  lifecycle_status: superseded
  workflow_status: superseded
  next_action: finalize
  next_role: superseded
```

### superseded_by 对照（完整 task id）

```
Task T-1795513182788-09a23f38 is superseded by T-1795513761767-d77a6c10
  supersedence_id: SUP-cf3f8ece66eb8a70  evidence_hash: 2428b36d…925c
Task T-1795451985855-842b3b64 is superseded by T-1795466935294-3433ca6c
  supersedence_id: SUP-c2f060e9a44cd1a4  evidence_hash: 2428b36d…925c
```

**AC-1 结论：通过**——指针命中卡 live 投影 `decision=COMPLETE`（decision 字段经
`cw task next-action` 同源引擎产出，CLI 展示层为 workflow_status/next_action）、
`workflow_status=superseded`、`next_action=finalize`、无 blocking、routing.reason 含
superseding_task_id（单测断言覆盖，§4）。

---

## §3 open-02 · E_TASK_BINDING_MISSING 原文与取证方式（不擅自补 binding/contract）

r2 证据记录的复读失败（**截断 id 是根因**——两卡真实 id 带实例后缀 `-09a23f38` / `-842b3b64`）：

```
✗ Subcommand 'task' failed: E_TASK_BINDING_MISSING: task=T-1795513182788 缺少 task_workspace_bindings 绑定，拒绝读取；legacy 卡请先执行 cw task attest-legacy-workspace-binding
Task T-1795513182788 is not superseded by any task
```

本轮取证方式：① 用 daemon 权威库只读 SQL 按 `supersedence_id` 精确反查完整 task id；
② 用完整 id 走只读 RPC（`task governance-projection` / `task superseded`）取证，全部成功（§2）。
**未对任何卡补 binding/contract**；`attest-legacy-workspace-binding` 未调用（无需——binding 实际存在，
1 条/卡，报错源于截断 id 查询，错误信息按原文如实记录，不作为数据缺失依据）。

---

## §4 AC-2 / AC-4 · 失败分支与异常路径（单测，next_action.rs 路径）

新增 5 用例（`next_action_test.rs`，全部通过）：

| 用例 | AC | 断言要点 |
|---|---|---|
| `supersede_pointer_yields_superseded_terminal_projection` | AC-1 | 命中指针 → COMPLETE/NONE/finalize/superseded，blocking_conditions=[]、prerequisites=[]、routing.reason 含 superseding_task_id |
| `supersede_pointer_takes_precedence_over_binding_and_contract` | AC-1 | 全套合同+binding+步骤在位仍被指针短路，task_contract 投影为 null（不解析合同） |
| `supersede_pointer_reason_transfers_non_ascii_id_verbatim` | AC-4 | 非 ASCII/超长 superseding id 原样透传 routing.reason，无截断无 SQL 拼接 |
| `supersede_pointer_query_failure_is_infra_error_not_blocked` | AC-2 | DROP 表后查询失败 → `E_TASK_DB_TRANSACTION` 上抛，**不是** BLOCKED（防洗白） |
| `no_pointer_missing_task_contract_still_governance_blocked` | AC-2 | 无指针 + 无合同 → 仍 BLOCKED/governance_blocked（反向不放松 + 不跨任务误命中） |

成环不递归：`superseded_outcome` 只引用直接 `superseding_task_id` 字符串透传，无递归查询（代码路径
`next_action.rs::superseded_outcome`，无 IO 无锁），AC-4 环路语义由构造保证。
`workflow_status_for` 为私有函数，其 NONE+none 优先（`governance_blocked` 不被洗白）与 superseded 臂
经 evaluate 集成路径覆盖（上表第 5 用例 + 既有 `review_without_contract_still_governance_blocked` 保持通过）。

---

## §5 AC-3 · 回归全绿（测试集摘要）

| 命令 | 结果 |
|---|---|
| `cargo test --lib next_action` | **51 passed / 0 failed**（基线 46 + 新增 5，吻合） |
| `cargo test --lib task_loop` | **273 passed / 0 failed**（基线 262 + 新增 5 = 267，后续增长来自并行在途改动，见 §8 偏差 3） |
| `cargo test --lib lease` | **123 passed / 0 failed**（含 AC-6 新增 2 守卫用例） |

既有 `closed`/`reverted` 终态短路（`closed_task_complete_none` / `closed_without_contract_or_binding_is_terminal_complete` /
`reverted_without_contract_or_binding_is_terminal`）与相邻单 `9a3c79e` review+WAIT→review_pending
（`review_with_non_reviewer_lease_projects_review_pending` / `review_without_contract_still_governance_blocked`）断言全部保持不变。

---

## §6 AC-5 · 版本与消费方核对

- 实施基于 `03f068a`（r3 AC-5 锚点）：`git merge-base --is-ancestor` 逐一验证 `1f3efd9e`、`9a3c79e`、
  `03f068a` 均为本单提交（7971fdb/1e9c11d/e513e5b）的祖先，`git log 6cdff4b..HEAD` 对账无覆盖。
- 相邻单语义未覆盖：`9a3c79e`（review WAIT 映射）与 `03f068a`（REQ-LEASE-AMBIGUOUS-ACTIVE fail-closed）
  的代码与测试零改动；`workflow_status_for` 新臂只匹配 `task_status=="superseded"`，与
  `review + WAIT => review_pending` 臂互不干扰（既有用例保持通过，§5）。
- 消费方核对：CLI `_governance_gate`（cli/main.py:16029 起）已按 r2/r3 规则增 superseded 拒绝臂（§7）；
  MCP 投影消费面只读透传 `workflow_status` 标签，无第二处写门禁（r2 证据 §1 复读结论沿用，本轮
  逐行核对 `_governance_gate` 唯一调用点 `lease.acquire` 与 `task.report` 路由不变）。

---

## §7 AC-6 · 防重领双防线证据

### 7a. daemon 权威防线（`task_collab_lease.rs::handle_task_claim`，status 检查后）

内嵌守卫测试 mod（`supersede_claim_guard_tests`，e513e5b）：

- `claim_rejected_when_supersede_pointer_present`：指针命中 + status=open + 完整治理合同 → claim 拒绝，
  错误码 `E_TASK_SUPERSEDED_CLAIM_FORBIDDEN`，拒绝信息含 superseding_task_id。**通过**。
- `claim_unaffected_for_card_without_pointer`：无指针卡 claim 照常成功（status→in_progress），零变化。**通过**。
- 指针查询 DB 失败 → `internal_error` 上抛整体失败（fail-closed，代码路径显式 map_err）。

### 7b. CLI 附加防线（`cli/main.py::_governance_gate`，live 验证）

对 `T-1795513182788-09a23f38`（workflow_status=superseded）以 executor 身份发起 `lease.acquire`：

```
[REJECTED] E_TASK_SUPERSEDED_WRITE_FORBIDDEN
Lease validation failed
blocking_reason: []. 处置：该卡已被后继卡收编（task_supersede_relations 指针存在），应在后继卡上推进工作；
治理修复（supersede/contract-bootstrap/contract-revise/attest-legacy-workspace-binding）仍可用 reviewer lease 前置票。
```

reviewer 前置票回归守卫：同卡 `--role reviewer` 的 `lease.acquire` **放行成功**
（L-b224afb9af7129e4，fencing 3，已按纪律立即 release），治理修复路径不自锁。

说明：CLI gate 单测按惯例应落 `tests/test_cli_governance_gate.py`，该文件不在 r3 allowed_edit_scope，
故以 live 验证（上文原文）替代并声明偏差（§8 偏差 2）。

### 7c. 两笔 12-01 实例只读投影对账

见 §2——两卡 status 仍 in_progress、workflow_status=superseded，executor 写通道被 CLI gate 拒绝（7b），
daemon claim 权威防线就位（7a，运行 daemon 二进制版本为 1e9c11d，claim 守卫 live 复验待下次部署，
见 §8 偏差 1）。防重领主防线+附加防线双层在位。

---

## §8 偏差声明与遗留

1. **daemon claim 守卫 live 复验待下次部署**：本单 AC-6 权威防线提交 e513e5b 晚于本轮 daemon 重建
   （运行版本 20261201-112556-**1e9c11d**）。claim 守卫已有单测（§7a）；live 复验（对两笔旧卡发起
   claim 应得 `E_TASK_SUPERSEDED_CLAIM_FORBIDDEN`）待 daemon 下次重建后由 reviewer 补记。在 e513e5b
   部署前，CLI 附加防线（已 live 验证）+ CLI gate 的 governance_blocked 拒绝继续兜底。
2. **CLI gate 单测文件不在 scope**：`tests/test_cli_governance_gate.py` 未列入 r3 allowed_edit_scope，
   未新增用例；以 live 拒绝原文替代取证。
3. **回归计数漂移**：`lease`/`task_loop` 过滤集在实施期间出现非本单来源的增长（task_collab_tests_lease.rs /
   lifecycle_lease_test.rs 等工作树并行在途改动，非本单所改、未提交、未触碰）；本单固定口径为
   next_action 51（基线 46+5）、task_loop 267（基线 262+5）时点全绿，最终全量复跑仍 0 failed。
4. **daemon 重建经维护窗口**：主理人授权后以 `refresh_shared_runtime.ps1 -MaintenanceWindow`
   （原因内嵌本 task_id）重建重启，daemon 中断窗口由脚本优雅排空（daemon.shutdown → drain）管理。
5. open-02 已闭合（§3）：取证受限于截断 id 而非数据缺失；`attest-legacy-workspace-binding` 无需授权
   （binding 实际在位）。两卡 `tasks.status` 仍 in_progress 属 `task.supersede` 设计行为（不改 status），
   不在本单修复范围（否决方案 B 已记录于契约 objective）。

---

## 结论

AC-1 ～ AC-6 全部通过（其中 AC-6 daemon claim live 复验按 §8-1 待部署，单测与 CLI 双防线在位）；
回归零失败；scope 全部落在 contract r3 allowed_edit_scope 6 文件内（实际改动 4 文件 + 本证据文件）。
