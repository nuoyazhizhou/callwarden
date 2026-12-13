# architecture-adr-convergence EPIC 收口核对证据（2026-12-07）

- task_id: `T-1796108999469-6b442af4`
- 标题: [EPIC] architecture-adr-convergence 架构 ADR 收敛（阶段 0–5）
- 步骤: `S-1796108999491-6c94076c`（audit，Epic 收口核对）
- 核对基准: `.design/architecture-adr-convergence/task-map.md`
- 执行者: `trae-executor-e2` / `inst-1793414579172-exe2` / `sess-1796652000-exe2` / `deepseek-v4.1-flash`
- 数据源: 只读查询 `$HOME/.callwarden/governance.db`（`tasks` / `task_steps` / `task_verdict_events`）
- 核对时间: 2026-12-07

## 1. 子任务 closed 核对

`SELECT id,title,status FROM tasks WHERE parent_id='T-1796108999469-6b442af4'` → **直接子任务 29 个，全部 `closed`**，无 `open`/`in_progress`/`review`/`applied` 残留。

task-map.md 登记 24 个顶层任务，DB 中这 24 个 ID **全部存在且均挂在 EPIC 下**（`task-map ids missing from db children = []`）。差额 5 个为建图后追加的整改/细化任务：

| task_id | 标题 | 步骤 | 说明 |
| --- | --- | --- | --- |
| `...-6b442af4-sub-1` | CG-A1 query.file 符号查询走 K 层（双读对拍差异 0） | 3 | 子任务（parent 为 EPIC） |
| `...-6b442af4-sub-2` | CG-A2 raw_calls 读路径走 K 层 blob_raw_calls | 2 | 子任务 |
| `...-6b442af4-sub-3` | CG-A3 stats 基础计数走 K 层 | 2 | 子任务 |
| `T-1796184256035-7423bebc` | 迁移冻结门禁接线 CI（S0 检查点 F-2 整改） | 2 | S0 检查点整改 |
| `T-1796184267022-0300b0fc` | baseline_backup verify_integrity FTS5 只读校验误判修复 | 2 | S0 检查点整改 |

## 2. 步骤状态核对

29 个子任务共 130 个 step：**done 130 / skipped 0 / failed 0 / pending 0**（`steps not done/skipped = []`）。

task-map.md 记录子任务 110 + 检查点 6 = 116 step。与实测 130 的差额 14 全部有明确来源：

- 追加子任务 5 个 × 步骤（3+2+2+2+2 = 11）；
- 两个检查点各追加 provenance-bound `fix_defect` step：
  - `T-1796109280890-f141ae4c`（S0 检查点）1→2：step 1 = `fix_defect`，`remediation_of_step_id=S-1796109280931-f3b70988`，`source_outcome=reviewer_blocked`，`source_verdict_id=V-8410f0d9def0d406707cfb4f`；
  - `T-1796110611001-a2144a64`（S3 检查点）1→3：step 1 = `fix_defect`（`source_outcome=reviewer_blocked`，`V-78af771532bb75ec306cddcf`）、step 2 = `fix_defect`（`source_outcome=adjudicator_returned`，`V-791b6833533d2b4436bc8d17`）。

上述追加 step 全部带 source verdict / remediation 指针，属治理协议允许的整改追加，不构成未计划 scope 扩张。

## 3. 标题唯一性核对

29 个子任务标题两两比对：**无重复标题**（`duplicate titles = []`）。

## 4. 结对判定

| 检查项（step check_items） | 判定 | 依据 |
| --- | --- | --- |
| 24 个子任务全部 closed | PASS（并可扩展为 29/29） | §1 |
| 各自步骤 done/skipped | PASS（130/130 done，0 failed/pending） | §2 |
| step 总数与 task-map.md 一致 | PASS（差异全部可溯源，见 §2） | §2 |
| 无重复标题 | PASS | §3 |

## 5. adjacent 观察（不影响本 step 判定，建议后续整理）

1. `task-map.md` 的「step 数」列是建单时快照，未随 `fix_defect` 追加与后续 5 个整改子任务更新；建议由文档维护任务补一列「实测 step 数」或追加核对记录，避免后续审计重复对账。
2. task-map.md §核对记录已知瑕疵（任务 1 step 11 target_file 后三项缺 `docs/design/` 前缀）仍存在，属文档记录问题，不影响任务闭环。
3. 本 EPIC 仅执行收口核对，未修改任何子任务产物、未改生产代码。

## 6. 结论

EPIC 收口条件满足：29 个子任务全部 `closed`，130 个 step 全部 `done`，task-map 登记的 24 个顶层任务全部存在且无重复标题，全部差异可溯源。建议本 step 置 `done` 并进入 reviewer 复核。
