# CG-D1P-GOV-1-M1 precheck：并集迁移基线（只读）

- 任务：`T-1796784039310-6131fba4`
- 步骤：`S-1796784039325-6219d974`（precheck，序号 0）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 性质：只读（`sqlite3 mode=ro` + `PRAGMA table_info`），零库写入、未改配置、未启停 daemon

## 1. 迁移方向与边界

- 源：`callwarden.db`（当前 `task_db_path`，2026-12-05 切库后新增卡所在库）——**只读**；
- 目标：`governance.db`（ADR-004 治理权威库）——**只增不删**；
- 不在本卡范围：任务库切换（M2）、daemon 重启、`workspaces` 插入（A 的 30 个 id 全部已存在于 B）。

## 2. 自然键差集（2026-12-09 实查，键按 `governance.db` 主键/唯一约束）

| 表 | 自然键 | A 行数 | B 行数 | 仅 A（待插入） |
| --- | --- | --- | --- | --- |
| `tasks` | `id` | 1,973 | 2,008 | **21** |
| `task_steps`（非 NULL id） | `id` | 5,701 | 5,812 | **87** |
| `task_contract_revisions` | `(contract_id, revision)` | 983 | 1,018 | **21** |
| `task_verdict_events` | `verdict_id` | 1,149 | 1,136 | **104** |
| `task_leases` | `lease_id` | 4,797 | 4,888 | **115** |
| `task_lease_events` | `event_id` | 8,783 | 8,933 | **227** |
| `task_assignments` | `assignment_id` | 1,494 | 1,590 | **77** |
| `task_events` | `(task_id, monotonic_seq)` | 18,832 | 19,453 | **775** |
| `workspace_authority_captures` | `workspace_capture_id` | 2,835 | 2,870 | **21** |
| `task_step_role_contract_bindings` | `binding_id` | 2,669 | 2,780 | **87** |
| `task_workspace_bindings` | `task_id` | 2,173 | 2,208 | **21** |
| `task_supersede_events` / `relations` | `event_id` / 复合键 | 318 | 317 | **1 / 1** |
| `task_operation_ledger` | `(workspace_instance_id, method, request_id)` | 2,038 | 2,036 | **2** |
| `task_evidence_events` | `evidence_id` | 241 | 241 | 0 |
| `task_gate_decisions` | `(task_id, step_id, gate_type)` | 93 | 93 | 0 |
| `workspaces` | `id` | 30 | 71 | 0（A ⊂ B） |

## 3. 同键冲突（内容不一致）

| 表 | 冲突数 | 判据 | 结论 |
| --- | --- | --- | --- |
| `tasks` | 9 | `updated_at` 全部为 A 更新（例：EPIC `T-1796108999469-6b442af4` B=open → A=in_progress；`T-1794968026471-f10805d8` B=review → A=closed） | **A 胜出**（更新 B 对应行） |
| `task_steps` | 27 | 均为 `status=pending→done`、`result` 由空到有、`completed_at` A 更新 | **A 胜出** |
| `task_events` | 0（同键不同内容） | `(task_id, monotonic_seq)` | 仅追加，无覆盖 |
| 其余自增表 | id 空间碰撞但自然键无冲突 | 见 §2 自然键 | 按自然键插入，id 重新分配 |

`task_steps` 存在 62 行 `id IS NULL` 的历史行（两库相同数量），本卡**跳过**（无主键无法幂等定位，且非本批新增）。

## 4. 迁入规则（将落为脚本）

1. 源库只读：A 以 `mode=ro` 打开（或 ATTACH 后只做 SELECT）；
2. 文本主键表按 PK `INSERT OR IGNORE`；`tasks` / `task_steps` 同键且 A 的 `updated_at` / `completed_at` 更新时 `UPDATE`（逐条写入冲突明细）；
3. 自增主键表：按自然唯一键判定存在性，插入时**排除 `id` 列**，由 SQLite 重新分配（避免 id 碰撞覆盖）；
4. `task_events`：按 `(task_id, monotonic_seq)` 只增，不更新；
5. 单事务边界：按表分批提交，失败即整体重试安全（幂等）；
6. 报告：逐表 `inserted / updated / skipped`、冲突明细、`PRAGMA foreign_key_check` 结果。

## 5. 外键与派生约束

- `task_workspace_bindings.workspace_capture_id` → `workspace_authority_captures(workspace_capture_id, workspace_id)`：
  21 条 A-only binding 依赖的 capture 必须同批插入（本次 capture only_a=21，数量吻合，迁移后跑 `foreign_key_check` 验证）；
- `task_workspace_bindings.workspace_id` / `task_leases.workspace_id` → `workspaces(id)`：B 已有全部 30 个 id；
- `task_contract_revisions` / `verdict` 无跨表 FK，依赖 `(contract_id, revision)` 与 `verdict_id` 唯一约束。

## 6. 验收与回滚

- 验收：21 张卡可见、87 step / 21 binding / 21 contract / 104 verdict / 115 lease 齐全；重跑 0 新增；`foreign_key_check` 为空；B 行数只增；
- 回滚：迁移前对两库做文件级备份（`~/.callwarden/backups/m1-<ts>/`），失败时用备份整库还原 B；A 全程未写，无需回滚。

## 7. 本步未执行的动作

- 未打开读写连接、未插入/更新/删除任何行；未改 `daemon.json`；未启停 daemon；
- 未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1 其它卡。
