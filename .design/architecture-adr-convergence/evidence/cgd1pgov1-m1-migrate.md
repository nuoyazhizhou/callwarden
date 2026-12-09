# CG-D1P-GOV-1-M1 migrate：并集迁移执行报告

- 任务：`T-1796784039310-6131fba4`
- 步骤：`S-1796784039325-621d3b78`（migrate，序号 2）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 脚本：`cgd1pgov1_m1_union.py`（幂等，支持 `--dry-run` / `--report`）

## 1. 执行

```powershell
# 干跑（只统计，事务回滚）
python .design/architecture-adr-convergence/evidence/cgd1pgov1_m1_union.py --dry-run

# 实际执行（单事务，失败整体回滚）
python .design/architecture-adr-convergence/evidence/cgd1pgov1_m1_union.py --report <tmp>/m1_run1.json

# 幂等复跑
python .design/architecture-adr-convergence/evidence/cgd1pgov1_m1_union.py --report <tmp>/m1_run2.json
```

## 2. 结果

| 指标 | 值 |
| --- | --- |
| 首次运行 inserted | **1,763** |
| 首次运行 updated（同键 A 较新） | **36** |
| capture 重映射（语义重复） | **22** |
| 二次运行 inserted / updated | **0 / 0**（幂等） |
| `PRAGMA foreign_key_check` | **433**（与迁移前备份基线一致，未新增） |

### 逐表计数（首次运行）

| 表 | inserted | updated | 说明 |
| --- | --- | --- | --- |
| `tasks` | 22 | 9 | 21 张切库后新卡 + 本 M1 卡；9 张冲突卡采纳 A 较新状态 |
| `task_steps` | 92 | 27 | 22 张卡的步骤；27 个冲突 step 采纳 A 的 done/result |
| `task_workspace_bindings` | 22 | 0 | capture 已重映射到 B 侧等价快照 |
| `role_contract_lineages` | 66 | 0 | 每卡 3 角色（executor/reviewer/adjudicator） |
| `role_contract_revisions` | 66 | 0 | |
| `role_contracts` | 66 | 0 | |
| `task_contract_revisions` | 22 | 0 | |
| `task_verdict_events` | 104 | 0 | 含 G-D3-4 的 4 条与 GOV-1 的 3 条 |
| `task_leases` | 116 | 0 | |
| `task_lease_events` | 228 | 0 | |
| `task_assignments` | 79 | 0 | |
| `task_events` | 784 | 0 | 按 `(task_id, monotonic_seq)` 只增 |
| `task_step_role_contract_bindings` | 92 | 0 | |
| `task_supersede_events` / `relations` | 1 / 1 | 0 | |
| `task_operation_ledger` | 2 | 0 | |
| `workspace_authority_captures` | 0 | 0 | 22 条 A 侧 capture 与 B 语义等价，仅重映射 |

## 3. 实现要点与踩坑（真实记录）

1. **自增主键碰撞**：`tasks` 用文本 `id`，但 `task_events.event_id` 是
   `INTEGER PRIMARY KEY AUTOINCREMENT`，初版按「排除 id 列」插入导致
   `UNIQUE constraint failed: task_events.event_id`。修复：按 `PRAGMA table_info` 动态取主键列并排除
   （`task_events` 排除 `event_id`，其余排除 `id`），由 SQLite 重新分配。
2. **capture 语义重复**：A 侧 22 条 capture 与 B 侧
   `(workspace_id, workspace_instance_id, registry_identity_hash, capture_revision)` 完全相同，
   只是 `workspace_capture_id` 不同。修复：按复合键去重，**不插入**，并把
   `task_workspace_bindings.workspace_capture_id` 重映射到 B 侧 capture id（本次 22 条全部重映射）。
3. **外键顺序**：`role_contract_lineages` FK → `task_workspace_bindings(task_id, workspace_id)`，
   初始顺序（lineages 早于 bindings）触发 `FOREIGN KEY constraint failed`。修复：按依赖排序
   `tasks → task_steps → captures → workspace_bindings → role_lineages → role_revisions → role_contracts
   → contracts → verdicts → leases → … → step_role_bindings`。
4. **失败不留残留**：上述两次失败均整体 `rollback`，核验 `governance.db` 行数与备份一致
   （tasks=2008 / steps=5873）后才重跑。

## 4. 冲突裁定（P4）

| 表 | 冲突 | 裁定 | 依据 |
| --- | --- | --- | --- |
| `tasks` | 9 | **A 胜出**（UPDATE） | `updated_at` A 更新；例：EPIC B=open → A=in_progress |
| `task_steps` | 27 | **A 胜出**（UPDATE） | `completed_at` A 更新；`status` pending → done、`result` 由空到有 |
| `task_assignments` | 26 | **保留 B** | 同 assignment_id 的 agent/session 差异为历史分叉，B 为权威侧 |
| `task_events` | 0 同键异内容 | 只增 | LOG 不覆盖 |

## 5. 不变式核对

- `callwarden.db`：全程 `mode=ro` + `PRAGMA query_only=1`，无 INSERT/UPDATE/DELETE；
- `governance.db`：仅 INSERT + 36 条定向 UPDATE（9 tasks + 27 steps），**无 DELETE**；
- 二次运行 0 变更，说明幂等成立；
- 回滚：任一步失败整体回滚；整库回滚可用 `m1-20261209_104119/governance.db`。
