# 交接文档：stepless 治理闭环与 worktree → master 回归（2026-12-03）

## 0. 结论摘要

- 当前 WorkBuddy worktree：`C:/Users/wanpi/WorkBuddy/Worktrees/callwarden/master-8ff34791`，分支 `workbuddy/master-8ff34791`，HEAD `70cd3d9`。
- 该分支的提交已全部包含在 `master` 中：`master..HEAD = 0`，`HEAD..master = 261`。
- 在 master 工作区执行安全快进合并：`git merge --ff-only --no-edit workbuddy/master-8ff34791` → **`Already up to date.`**；master HEAD 保持 `d99820fc915f04b7d9442b916b46c14f3fc485a2`，无冲突、无新提交。
- 前序会话已完成 clireg 原始卡及其衍生修复/测试/勘误共 **6 张治理卡**，均处于 `closed + completed`；stepless 五入口修复链已在 master 历史中，并完成 R3 实战 PASS 与裁决关单。
- **边界声明**：master 工作区当前存在大量未提交改动（`git status --porcelain` 约 454 项，主要为另一会话的 ADR 迁移/证据工件）。这些改动不属于本次回归范围，本次未修改、未暂存、未提交它们。

## 1. worktree → master 回归核对证据

| 核对项 | 命令 / 观测 | 结果 |
|---|---|---|
| 当前分支 | `git status -b` | `## workbuddy/master-8ff34791` |
| 当前 HEAD | `git rev-parse HEAD` | `70cd3d956795b239d5641fc7987a206993085e60` |
| master HEAD | `git -C C:/git_work/callwarden rev-parse HEAD` | `d99820fc915f04b7d9442b916b46c14f3fc485a2` |
| 分叉点 | `git merge-base HEAD master` | `70cd3d9...`（即当前 HEAD） |
| 待回归提交 | `git rev-list --count master..HEAD` | `0` |
| master 领先提交 | `git rev-list --count HEAD..master` | `261` |
| 快进合并 | `git -C C:/git_work/callwarden merge --ff-only --no-edit workbuddy/master-8ff34791` | `Already up to date.` |
| 合并后 master | `git -C C:/git_work/callwarden rev-parse HEAD` | `d99820f...`（未变） |
| master 与远端 | `git -C C:/git_work/callwarden status -sb` | `## master...origin/master [ahead 6]` |

**判定**：本 worktree 没有需要再合并的独立提交；回归动作以“安全快进 + 结果核对”方式完成，未产生 merge commit，也未触碰 master 工作区的脏改动。

## 2. 已闭环治理卡与关键提交

| 任务卡 | 范围 | 关键提交 | 状态 |
|---|---|---|---|
| `T-1795665512729-1da61188` | clireg 启动注册改为 daemon 权威解析；R3 stepless 实战 PASS；append-only 勘误 | `b663011`（master 真实交付）；`747ab9a`（侧分支 0-byte twin）；`2628ab1`/`b463184`（台账） | closed + completed |
| `T-1796177372737-cf978330` | `verdict.submit` 与 `task.handoff reviewer_pass` stepless 放行；Python 侧 null-step 对齐 | `b59cac6`、`3863334` | closed + completed |
| `T-1796180848061-f90a0cfc` | `adjudicator_accepted` / `adjudicator_returned` stepless 放行；CLI F3 docstring 分叉订正 | `3ca07c9`、`00a0bc1`、`af30621` | closed + completed |
| `T-1796190905326-9cc4683c` | close 两处 S2 门禁 + `next_action` 评估器第四入口；全链路收口回归 | `5ddde92`、`b82b24e`、`25bc377` | closed + completed |
| `T-1796195965846-db3f324c` | ledger append-only errata；executor reconstructed 证据声明 | `6fa1dcd`、`e6416f6` | closed + completed |
| `T-1796195986964-c5fc6c60` | `test_task_close_gate.py` 切片与断言加固；死常量移除；CLI 启动注册 13 cases | `8ef55a3`、`5e9d8b2`、`94fdb37` | closed + completed |

## 3. 技术与验证结论

### 3.1 stepless 五入口修复链

1. `verdict.submit`：0 步骤任务允许 task-level verdict（`step_id=null`），PASS/BLOCKED 双臂放行。
2. `handoff reviewer_pass`：0 步骤任务允许 task-level handoff；`reviewer_blocked` 既有 null 放行不变。
3. `handoff adjudicator`：`adjudicator_accepted` 与 `adjudicator_returned` 在 0 步骤任务放行；`returned` 产出 `fix_defect`，provenance 绑定 `source_outcome/source_verdict`。
4. `next_action` 评估器：`review_verdict_provenance_ok` 对 stepless 空 step 放行，修复 lease 释放后 pass verdict 被误判 `governance_blocked` 的派工问题。
5. `task.close`：`write_close` 与 `handle_task_close` 两处门禁在事务内 `COUNT(task_steps)==0` 时放行，并真实写入 `closed_at`。

### 3.2 fail-closed 不变量

- 放行条件均由事务内 `COUNT(task_steps)` 权威判定；非空 `step_id` 伪造一律拒绝。
- `task_steps` 非空任务的原语义零变化：仍需 step 命中校验、步骤完成度门禁，pending/failed/blocked 与 unresolved failed 仍拒。
- `completion-review` 零步骤 blocked 门禁（`task_collab_planning.rs`）本次未改，保持原语义。

### 3.3 测试与部署证据

- Rust 单测：verdict/handoff/adjudicator/close/next_action 各臂含 stepless 正例与伪造/错配负例；复用 `seed_stepless_review_task`、`seed_review_contract_bindings` 夹具。
- Python E2E：`tests/test_task_close_gate.py` 断言切片到 `handle_task_close` 作用域，断言 3→7 条，变异实验确认未弱化；`tests/test_cli_startup_registration.py` 新增 13 cases，覆盖 daemon 权威解析、1193/1194 active/archived、无硬编码 fallback。
- 实战回执：clireg R3 verdict `V-a9fad80eea34d9a91eb52513`，事件 `1028` / `20316`；旧 daemon 缺 `step_id` 问题在部署新 daemon 后解除。
- 部署方式：`scripts/refresh_shared_runtime.ps1 -MaintenanceWindow -MaintenanceReason ...`；首次无维护窗口参数被 `MAINTENANCE_WINDOW_REQUIRED` 拒绝，补齐后成功。

## 4. 证据工件索引

- `evidence/T-1795665512729-1da61188/reviewer-verdict-r1.md`
- `evidence/T-1795665512729-1da61188/reviewer-verdict-r2.md` / `reviewer-verdict-r3.md`
- `evidence/T-1795665512729-1da61188/executor-evidence-erratum.md`（明确 reconstructed，不伪造原始回执）
- `cw_task_commit_ledger.json`：顶层 `errata`，订正 `747ab9a` → `b663011`（0-byte twin 与 master 交付分离）
- `evidence/supersede-reconciliation/reconciliation-20261202.json`：probe 卡 `retain_as_probe` 留档；`T-1795491554078` 陈旧显示核销
- `.workbuddy/memory/2026-12-02.md`：前序会话工作日志

## 5. 未决风险与边界

1. **master 工作区脏状态**：约 454 项未提交改动来自另一会话的 ADR 迁移 EPIC。不要在该工作区直接 `commit -a`、`reset --hard` 或批量清理；如需继续开发，优先使用隔离 worktree。
2. **open 任务**：当前 open 队列属于另一会话的 ADR 迁移 EPIC，本会话未领取、未裁决。
3. **probe 卡**：bootstrap 因缺 legacy role contracts 且不在 allowlist 失败（`E_TASK_CONTRACT_BOOTSTRAP_ROLE_SOURCE`），按用户选项 3 `retain_as_probe` 留档，未强行补造契约。
4. **workspace 权威迁移**：迁移会话出现 workspace 1→36、`E_WORKSPACE_AUTHORITY_UNAVAILABLE`、`E_AUTHORITY_DB_UUID_MISSING`；未擅自修复，留待迁移工程处理。
5. **远端状态**：master 领先 `origin/master` 6 个提交；推送前需与迁移会话协调，避免覆盖他人工作。

## 6. 后续建议

- 以 `d99820f` 为 master 基线；本 worktree 分支 `workbuddy/master-8ff34791` 可视为已回归，无需再次合并。
- 保持 `cw_task_commit_ledger.json` 的 append-only errata 语义，不要重写历史条目来“修正”失真记录。
- 若需继续 stepless 家族治理，先确认 daemon 为部署版，避免旧版 `verdict.submit` 缺 `step_id` 导致误判。
- 本文为交接工件，当前未自动提交到 master；如需纳入版本库，请在 master 工作区对本文单独发起提交并通过常规评审/裁决流程。

## 附录：本次执行的只读/安全命令

```bash
git status --porcelain=v1 -b
git branch -avv
git worktree list
git merge-base HEAD master
git rev-list --left-right --count HEAD...master
git rev-list --count master..HEAD
git rev-list --count HEAD..master
git -C "C:/git_work/callwarden" status -sb
git -C "C:/git_work/callwarden" merge --ff-only --no-edit workbuddy/master-8ff34791
git -C "C:/git_work/callwarden" rev-parse HEAD
```

上述合并命令输出：`Already up to date.`；合并后 master HEAD 未变化。
