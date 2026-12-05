# contract r2 执行交接说明（T-1796043628048-0ec1094d）

- feature：adjudicator-independence-gap（T-1796038874622-34ae9ae4 step#0 设计落地）
- 生成：2026-11-30，planner（蓝图远）备料；执行留主理人裁决后派 adjudicator
- 备料基线 HEAD：1b8bc0e25a7429fb41290a8787332933be5a7f58
- 修订动因与影响面：见同目录 `contract-revision-r2-evidence.json`（C-24 归一源码证据）

## 一、执行者与前置（缺一即 fail-closed）

| # | 前置 | 来源/说明 |
|---|---|---|
| 1 | 主理人裁决放行本 r2 | planner 只备料，不执行 |
| 2 | adjudicator 五字段身份已注册 | `role=adjudicator`、`agent_instance_id` 必须非空（task_collab_contract.rs:1272-1283 刚性门禁）、`verify_registered_identity` 必须通过；身份由执行者本人持有，交接只传字段引用 |
| 3 | 本任务 **active reviewer lease** | 由**独立 reviewer 注册身份**（可沿用 `callwarden-alm-reviewer`）对 T-1796043628048-0ec1094d `lease.acquire`（role=reviewer）取得；`validate_reviewer_lease_for_adjudication`（task_collab_lifecycle_ops.rs:284-359）要求 task_leases 存在 `role='reviewer' AND status='active'` 的行，token sha256 匹配、未过期、fencing counter 等于当前值 |
| 4 | 注意 | 本任务已落三入口独立性门禁（commit 3f223ce）：reviewer lease holder 的 agent_id 不得有本任务 implementer 类（executor/implementer）历史 lease——与 r1 A1 语义一致；reviewer/executor 身份本就分离，无冲突 |

## 二、命令模板（adjudicator 执行，cwd=c:/git_work/callwarden）

```bash
py -3 cw.py task contract-revise T-1796043628048-0ec1094d \
  --envelope-path evidence/T-1796043628048-0ec1094d/contract-r2.envelope.json \
  --expected-previous-hash sha256:7317a4e543232d2d4b3c6b293a9db942beb3011470a3e17f292d2d93ed5c2954 \
  --workspace-id 1 --workspace-instance-id 4baea3ff12c2ea5c \
  --request-id <adjudicator 自造 uuid，幂等键> \
  --evidence-path evidence/T-1796043628048-0ec1094d/contract-revision-r2-evidence.json \
  --evidence-hash 28d23d98be9da1a68da313e297bd879a8de702754e32933d496c983ca9b379e8 \
  --lease-token <reviewer lease token（lease.acquire 回执原文）> \
  --fencing-counter <该 reviewer lease 当前 fencing counter> \
  --agent-id <adjudicator 注册 agent_id> \
  --agent-instance-id <adjudicator 注册 instance（非空）> \
  --session-id <adjudicator 注册 session_id> \
  --model-id <adjudicator 注册 model_id> \
  --role adjudicator
```

- `--expected-previous-hash` 必须 = r1 hash（若已被他人修订，daemon 报 `E_TASK_CONTRACT_REVISE_CONFLICT`，须复读最新 revision 后重新备料，禁止覆盖写）。
- `--evidence-hash` 为 evidence manifest 落盘后的实际 SHA-256（见下方清单；如 evidence 文件被更新，须重算后重传）。
- 幂等：同 request_id 重放返回原结果；fencing 过期报 `E_TASK_CONTRACT_REVISE_FENCED`，取当前 counter 重试。
- 成功回执含：`ok=true / revision=2 / contract_hash=<r2 hash>`——**r2 hash 以 daemon 回执为准**（planner 不预计算、不落预测值）。

## 三、r2 envelope 关键锚点（已按 daemon 校验契约逐项核对）

源码依据：`rust_ext/src/daemon/task_loop/task_contract_revise.rs::append_task_contract_revision`

| 校验项 | envelope 取值 | 状态 |
|---|---|---|
| contract_id = 既有 lineage | `TC-T-1796043628048-0ec1094d` | ✓ |
| revision = 当前+1 | `2` | ✓ |
| supersedes_revision = 当前 | `1` | ✓ |
| supersedes_contract_hash = 当前 hash | `sha256:7317a4e5…5c2954` | ✓ |
| profile ∈ 枚举 | `code_change` | ✓ |
| objective / source_provenance 非空字符串 | 已写 | ✓ |
| interfaces / allowed_edit_scope / acceptance_clauses / risks / rollback / dependencies 均为非空字符串数组 | 全部逐字保留 r1（acceptance_clauses 仅替换 A3） | ✓ |
| identity_policy 槽位 | `legacy_identity_v1`（与 r1 一致，legacy 路径无降级问题） | ✓ |

## 四、A3 原文与修订文对照

- **r1 原文**：`step-resolve lease scope 语义化：handle_task_step_resolve 的 validate_lease_for_mutation 作用域由 implementer 改为 planner；step-resolve 在 planner scope 下正常工作、implementer scope 被拒；既有工作流测试同步不回归（§7-2 同批实施）`
- **r2 修订文**：`step-resolve lease scope 语义化：handle_task_step_resolve 的 validate_lease_for_mutation 作用域字面由 implementer 改为 planner（canonical_claim_role 归一同为 executor 类，行为兼容既有工作流；planner 语义归属以代码注释与静态/域级断言表达）；既有 step-resolve 工作流测试不回归（§7-2 同批实施）`

## 五、哈希清单（SHA-256，落盘后计算）

| 文件 | SHA-256 |
|---|---|
| contract-r2.envelope.json | 890fae8fcad10eb95faa02f260c3e606c00a9745c51c43b4bd0a7c71a58b125e |
| contract-revision-r2-evidence.json | 28d23d98be9da1a68da313e297bd879a8de702754e32933d496c983ca9b379e8 |
| contract-revision-r2-handoff.md（本文件） | 落盘后由回执补记 |

## 六、执行后续（供主理人编排，非本交接范围）

1. r2 生效后 reviewer 才能按 A3 修订口径提交 verdict（当前 verdict 尚未提交）。
2. step#2（test）由当前持 lease 的 tester 继续；§4.5 用例按 r2 A3 口径执行（无"implementer scope 被拒"负向断言，改为语义归属断言）。
3. 工作树观察项（planner 不处置）：`rust_ext/src/daemon/task_collab_contract.rs` 存在未提交改动（+103/-40，不在本任务白名单），归属需主理人/executor 对账后再派后续写入。
