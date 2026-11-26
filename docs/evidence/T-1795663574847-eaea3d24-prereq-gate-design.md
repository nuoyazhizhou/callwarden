# T-1795663574847-eaea3d24 执行证据 — prerequisite gate 设计章节

> 本文件是该任务的 evidence manifest（daemon task.report 的 evidence_path 指向对象）。
> 交付物 diff 与验收结论如下，全部结论由 run worktree 内可复核命令产出。

## 任务标识

| 字段 | 值 |
|---|---|
| task_id | `T-1795663574847-eaea3d24` |
| step_id | `S-1795663574851-eb21f084` |
| 交付 commit | `147742eac863e0615cf7b99480669b96303adc4a`（`docs(preq): v2 amendment 追加 prerequisite gate 设计章节`） |
| 基线 | master `b463184` |
| workspace instance | `4baea3ff12c2ea5c`（snapshot `37076736ac967564`） |

## 变更清单（deliverable）

- `docs/design/cw-role-handoff-task-loop-v2-amendment.md`：+84 行（§8 Prerequisite Gate 全章）
  - 文件 SHA-256：`b5ca087e9292896004dc7c8924fa9739a68c181056dcd54db3a39d6ab9044329`

## 验收对照（task card 三项）

1. **章节含四要素** — PASS
   - 三层结构：§8.1（投影层 prerequisites / 领取层 claim gate / 派工层 work_next 批次 2）
   - 判定规则：§8.2（existing→lifecycle；artifact→行缺失/provider_not_completed/artifact_stale；interface→selection 存在性；未知 dep_type fail-closed）
   - 批次：§8.5（批次 1 七单；批次 2 deferred + 放行判据）
   - 异常要点：§8.6（6 场景表）
2. **读者只读该章节可得知 claim 阻断错误码与 prerequisites 字段 shape** — PASS
   - 错误码：§8.3 `E_PREREQUISITE_NOT_MET`，message 形如「task X 存在未满足硬依赖: provider Y (requires_existing, provider_not_completed)；请先完成 provider 任务」
   - shape：§8.4 JSON 示例，数组元素五字段 `provider_task_id` / `lifecycle_status` / `dep_type` / `unmet_reason` / `freshness_status`，字段必须存在、空为 `[]`
3. **git diff 仅该文档变更；与 .design/preq/ 基线无冲突** — PASS
   - `git diff master --name-only` = `docs/design/cw-role-handoff-task-loop-v2-amendment.md` + `cw_task_commit_ledger.json`（后者为 commit ledger 记账文件，机制性簿记，非交付物）
   - `.design/` 路径零触碰（`git diff master --name-only | grep '^\.design/'` 为空）
   - 章节内链接目标 `.design/preq/requirements-brief.md` 在 worktree 内存在（`Test-Path` = True）

## 实现对照（与 T1 判定引擎对齐）

章节内容与已实现并提交的 `rust_ext/src/daemon/task_loop/prerequisites.rs`（T-1795663519023-eb82b9a8，commit e133f34）逐项核对：

- `CAPABILITY_NAME = "prerequisite_gate_v1"`、`CAPABILITY_SCHEMA_VERSION = "prerequisite_capability_v1"` → §8.3
- `evaluate_task_prerequisites(conn, workspace_id, task_id)` 纯只读 → §8.1 投影层
- 五类 dep_type 判定与 unmet_reason 枚举 → §8.2
- `prerequisites` 投影字段（provider_task_id/lifecycle_status/dep_type/unmet_reason/freshness_status）→ §8.4
- claim 门禁（硬依赖未满足 → E_PREREQUISITE_NOT_MET，无 lease 插入）→ §8.1 领取层、§8.6

## 执行轨迹

1. `cw task claim`（身份 `callwarden-exec-worker-46762b` / `executor-alm-46762b-inst` / `sess-executor-alm-46762b-regprereq` / `claude-sonnet-4.6` / `executor`）
2. commit `147742e`（交付物，message 内嵌 task_id）
3. `cw_task_commit_ledger.json` prepend 条目（commit `c5c459e`）
4. 本 evidence manifest 提交 + `task.report` + `executor_ready_for_review` handoff
