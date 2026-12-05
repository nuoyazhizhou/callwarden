# contract r3 执行交接说明（T-1796043628048-0ec1094d）

- 生成：2026-11-30，planner（蓝图远）备料；执行留主理人裁决后派 adjudicator
- 备料基线 HEAD：e82e9b8454103afd29532afabf564255b7aeaf3a（含设计 §9 增补 commit）
- 触发：BLOCKED verdict V-69e1a709e952eab563f8c5e8（3 blocker，owner_route=planner）；修订动因与逐字 findings 见同目录 `contract-revision-r3-evidence.json`

## 一、adjudicator 执行 contract-revise r3

### 前置（缺一即 fail-closed）
1. 主理人裁决放行本 r3。
2. adjudicator 五字段身份（role=adjudicator，agent_instance_id 非空，注册实时值以注册表为准）。
3. 本任务 **active reviewer lease**：由独立 reviewer 注册身份对任务 `lease.acquire`（role=reviewer）实时取得 token + fencing counter。⚠️ `callwarden-alm-reviewer` 的 session 已轮换为 `sess_a0173f3e-fb51-45d8-9de6-9e999dd5bffc`——lease/身份凭证一律以注册表实时值与 lease.acquire 回执原文为准，勿复用任何缓存 token。

### 命令模板（cwd=c:/git_work/callwarden）
```bash
py -3 cw.py task contract-revise T-1796043628048-0ec1094d \
  --envelope-path evidence/T-1796043628048-0ec1094d/contract-r3.envelope.json \
  --expected-previous-hash sha256:81f42275d8ef7d4081dc5863e90c726ef14e7d9eaf5afd944ed2dad832ffd722 \
  --workspace-id 1 --workspace-instance-id 4baea3ff12c2ea5c \
  --request-id <adjudicator 自造 uuid> \
  --evidence-path evidence/T-1796043628048-0ec1094d/contract-revision-r3-evidence.json \
  --evidence-hash ac0341be06cb6b832da9f64ef1ef32ea26a6b22c73ee7f71dcc139c794852b89 \
  --lease-token <reviewer lease token（实时 acquire 回执）> \
  --fencing-counter <该 reviewer lease 当前 fencing counter> \
  --agent-id <adjudicator 注册 agent_id> \
  --agent-instance-id <adjudicator 注册 instance（非空）> \
  --session-id <adjudicator 注册 session_id> \
  --model-id <adjudicator 注册 model_id> \
  --role adjudicator
```
- expected hash 不符报 `E_TASK_CONTRACT_REVISE_CONFLICT`（复读最新 revision 后重新备料）；fencing 过期报 `E_TASK_CONTRACT_REVISE_FENCED`。
- 成功回执 `revision=3 / contract_hash=<r3 hash>`——r3 hash 以 daemon 回执为准，planner 不预计算。

## 二、executor 派工包要点（r3 生效后派发）

| 项 | 内容 |
|---|---|
| 工作路由 | reviewer 先发 `cw task handoff --outcome reviewer_blocked --step-id null`（见下）物化 fix_defect → executor 认领 fix_defect（implementer lease）→ 实现 + 测试 → report 回审 |
| 接线点 ① | `rust_ext/src/daemon/task_collab_lease.rs::handle_lease_acquire`（:1268 起；双活/回收检查之后、INSERT :1440 之前）接入 `validate_cross_role_independence`；workspace_id 经 `task_bound_workspace_id` 解析，None 时按 task_id+agent_id 匹配（设计 §6/§9.2） |
| 接线点 ② | `rust_ext/src/daemon/task_collab_verdict.rs::handle_verdict_submit`（:7 起；reviewer-role 检查之后、validate_lease_for_mutation 之前）接入同判定 |
| 接线点 ③ | `rust_ext/src/daemon/task_collab_lifecycle_apply.rs::handle_task_apply(:125)/handle_task_close(:233)`：改走 `validate_reviewer_lease_for_adjudication` 或同事务追加 holder agent_id 历史判定 |
| 错误码 | 复用 `E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE`（域层判定函数，勿重复实现） |
| 测试 | store/RPC 级负向用例（handle_lease_acquire：released executor→reviewer acquire 拒；handle_verdict_submit：executor 历史→verdict 拒）+ `cargo test lifecycle_lease`/`cargo test verdict` 全过滤集不回归；测试文件落 `rust_ext/src/daemon/task_loop/lifecycle_lease_test.rs`（已在 scope） |
| 白名单 | r2 五文件 + 新增 task_collab_lease.rs / task_collab_verdict.rs / task_collab_lifecycle_apply.rs（r3 scope） |
| 排除 | bootstrap_review_bridge.rs:384 直插 lease、identity_policy_repair 凭证面 = 🟡 follow-up 不在本批（设计 §9.3）；task_loop 域层门禁保留为域级断言 |
| 纪律 | 不触碰工作树在途 `task_collab_contract.rs` 改动（归属未对账）；hunk 级提交内嵌 task_id；生产接线 commit 前跑全过滤集 |

### reviewer 物化 fix_defect 的命令模板（r3 生效后）
```bash
py -3 cw.py task handoff T-1796043628048-0ec1094d \
  --from-role reviewer --outcome reviewer_blocked \
  --next-role executor --next-action revise \
  --independence-requirement not_required \
  --reason "V-69e1a709e952eab563f8c5e8 三 blocker 生产接线整改（设计 §9，contract r3）" \
  --request-id <reviewer 自造 uuid> \
  --step-id null \
  --report-request-id <verdict 提交时的 report/request id 引用> \
  --evidence-path evidence/T-1796043628048-0ec1094d/contract-revision-r3-evidence.json \
  --evidence-hash ac0341be06cb6b832da9f64ef1ef32ea26a6b22c73ee7f71dcc139c794852b89 \
  --lease-token <reviewer lease token> --fencing-counter <当前 counter> \
  --agent-id/--agent-instance-id/--session-id/--model-id <reviewer 五字段> \
  --role reviewer
```
- daemon 原子绑定权威 block verdict（task_collab_lifecycle.rs:1551-1662）并创建 provenance-bound fix_defect，task review→in_progress；task-level reviewer_blocked 的 `--step-id` 必须传字面 `null`（cli/main.py:5114）。

## 三、r3 envelope 锚点核对（task_contract_revise.rs::append_task_contract_revision）

| 校验项 | envelope 取值 | 状态 |
|---|---|---|
| contract_id | `TC-T-1796043628048-0ec1094d`（不变） | ✓ |
| revision = 当前+1 | `3` | ✓ |
| supersedes_revision = 当前 | `2` | ✓ |
| supersedes_contract_hash = r2 hash | `sha256:81f42275…ffd722` | ✓ |
| profile | `code_change` | ✓ |
| objective / source_provenance | 非空 | ✓ |
| 六个字符串数组字段 | 齐全非空；allowed_edit_scope 8 文件（r2 5 + 新 3）；acceptance_clauses 仅增补 A6（A1-A5+关单门禁逐字保留 r2，A3 保持 r2 口径）；risks 仅增补 1 条 | ✓ |
| identity_policy | `legacy_identity_v1`（不变，legacy 路径） | ✓ |

## 四、哈希清单（SHA-256，落盘后计算）

| 文件 | SHA-256 |
|---|---|
| contract-r3.envelope.json | 1f4812b992bd4060044ed704d8244d98afc9489a45775cc5e84784bf0bb00a2e |
| contract-revision-r3-evidence.json | ac0341be06cb6b832da9f64ef1ef32ea26a6b22c73ee7f71dcc139c794852b89 |
| contract-revision-r3-handoff.md（本文件） | 落盘后由回执补记 |

## 五、执行顺序总览（主理人编排）

1. 主理人裁决放行 r3 → adjudicator 执行 contract-revise r3。
2. reviewer 以 reviewer lease 发 reviewer_blocked handoff（物化 fix_defect；如需先重新 acquire reviewer lease，以实时注册值为准）。
3. executor 认领 fix_defect，按派工包接线 + store 级负向测试，report 回审。
4. reviewer 复评（新 verdict 按 r3 契约）→ 通过后 tester/adjudicator 按原验收链走（§7-4 Rust 重建 + daemon 重启随验收步骤执行）。
