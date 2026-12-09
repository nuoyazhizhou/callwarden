# CG-D1P-GOV-1 precheck：治理 schema 与任务库现状盘点（只读）

- 任务：`T-1796783095330-9798f850`
- 步骤：`S-1796783095348-98b168e4`（precheck，序号 0）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 性质：只读（`sqlite3 mode=ro` 连接 + 读取 `daemon.json`），零库写入、零配置改动、未启停 daemon

## 1. 缺口回放（来源：`cgd1p-fts-build.md` §7 / `cgd1p-fts-checkpoint.md` §4）

| 现象 | 根因 |
| --- | --- |
| `graph_model.*` RPC 返回 `E_GOVERNANCE_DB_UNAVAILABLE: no such table: repos` | `repos` 表只在 `governance.db` |
| `cw status files` 无法切 K 层计数（fail-soft 回落 legacy 2301） | `workspaces` 扩展列（`repo_id`/`workspace_instance_id` 等）只在 `governance.db` |
| 任务卡可见性与治理 RPC 可用性二选一 | `daemon.json.task_db_path` 指向 legacy `callwarden.db`（旧 schema） |

## 2. 库现状（2026-12-09 只读实查）

| 对象 | `callwarden.db`（当前 task_db_path） | `governance.db` |
| --- | --- | --- |
| 表数量 | 126（含图谱/旧 codegraph 数据面） | 70（治理 schema） |
| `tasks` | 1,972 | 2,008 |
| `task_steps` | 5,759 | 5,873 |
| `task_events` | 19,537 | 20,263 |
| `workspaces` | 30（仅 8 列 legacy 列） | 71（含 `repo_id`/`scope_prefix`/`workspace_instance_id`/`kind`/`alias_of` 等 20 列） |
| `repos` / `workspace_aliases` | **不存在** | 17 / 51 |

`workspaces` 列差异（关键）：

- `callwarden.db`：`id,name,root_path,created_at,is_active,description,active_task_id,runtime_policy`
- `governance.db`：上述 8 列 + `repo_id,canonical_root,display_root,git_dir,scope_prefix,head_ref,base_snapshot_id,workspace_instance_id,kind,status,alias_of,last_active_at`

## 3. 任务库双向漂移（同一 id 取差集）

| 方向 | 数量 | 样例 |
| --- | --- | --- |
| 仅 `callwarden.db` | 20 | `T-1796782547813-1d1093b0`（本卡前一张 G-D3-4）、`T-1796781745123-38fdf09c`、`T-1796781683310-d4aa2858` 等 2026-12-09 新卡 |
| 仅 `governance.db` | 56 | `T-1796108999469-6b442af4-sub-1/2/3`、`T-1796516089363-6bcce88c`（仍 open）等切库前卡 |

结论：**两库都不是完整超集**。任何「单向覆盖」都会丢卡；统一必须先做并集收敛（按 id 幂等 upsert、保留两侧事件与步骤）。

## 4. 运行配置现状

`~/.callwarden/daemon/daemon.json`：

| 键 | 值 |
| --- | --- |
| `task_db_path` | `C:\Users\wanpi\.callwarden\callwarden.db` |
| `graph_db_path` | `null`（未显式配置） |
| `governance_db_path` | `null`（未显式配置，按默认解析） |

来源：CG-D1P-RUNTIME（`T-1796686653832-0e661544`）为修复「卡片写 callwarden.db、daemon 读 governance.db」而把
`task_db_path` 切到 `callwarden.db`；`cgd1p-fts-build.md` §7 已记录该偏差。

## 5. 既有权威约束（ADR-004）

[docs/design/adr-004-governance-graph-split.md](../../../docs/design/adr-004-governance-graph-split.md) 已决策（D-S1，2026-12-01）：

1. 治理数据（tasks/steps/events/verdict/lease/账本/契约/证据/授权）与 workspace 身份记录归 **`governance.db`**；
2. 图谱数据归 `graph.db`，两库物理拆分，禁止跨库事务；
3. authority 指纹只描述治理库身份，不读取图谱库；
4. 治理操作正确性不依赖图谱库存在。

因此当前 `task_db_path=callwarden.db` 与 ADR-004 的表归属**不一致**；且 `callwarden.db` 是 CG-D3 计划中
要移入 `backups/` 退休的 legacy codegraph 库（`cgd3-precheck.md` §4/§7），**不能**成为长期治理权威。

## 6. 本步未执行的动作

- 未打开读写连接、未建表/迁移/删除任何数据；未改 `daemon.json`；
- 未启停 daemon；未执行 `cw refresh --all`；
- 未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1 其它卡。
