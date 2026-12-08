# CG-B0 build：file_instance_map 桥接表实现

- 任务：`T-1796709865455-6eefecb0`（implement，序号 1）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 白名单核对：仅改动 `rust_ext/src/daemon/graph_store/schema.rs`、
  `rust_ext/src/daemon/migration/mod.rs`、新增 `rust_ext/src/daemon/migration/file_instance_map.rs`——
  均在卡内白名单（`daemon/graph_store/schema.rs`、`daemon/migration/*`）内。

## 1. schema.rs

- 新增 `FILE_INSTANCE_MAP_DDL`（cutover-plan §9 决策 1 DDL **逐字**）：
  - `file_instance_map(file_instance_id PK, workspace_id, path_id, archived DEFAULT 0,
    UNIQUE(workspace_id, path_id))`；
  - `CREATE INDEX IF NOT EXISTS idx_fim_ws_path ON file_instance_map(workspace_id, path_id)`；
- `ensure_graph_schema` 执行链改为 `K → FILE_INSTANCE_MAP → H → FTS`（幂等，
  daemon 下次打开 graph.db 时自动建表，覆盖生产）；
- 不扩 `file_versions`（H 层「列与旧库逐列一致」不变，`migrate_h_layer` 不漂移单测未动）。

## 2. migration/file_instance_map.rs（新模块）

- `backfill_file_instance_map(graph, legacy) -> FileInstanceMapReport`：
  - 只读旧库 `SELECT id, workspace_id, rel_path, status FROM file_instances`；
  - `rel_path` → `paths.path_id` 解析（未解析计入 `unresolved`，不中断）；
  - `INSERT OR IGNORE`（去重由 UNIQUE 保证）；`archived = (status='archived')`；
  - 报告：scanned / mapped / already_present / unresolved / archived（幂等重跑 mapped=0）。
- `verify_file_instance_map_invariant(graph) -> FileInstanceMapInvariantReport`（迁移校验扩展）：
  - 不变量 1：H 层 `file_versions` 全部 `file_instance_id` 100% 经映射表解析到 `path_id`；
  - 不变量 2：映射表全部 `path_id` 可解析到 `paths`（无悬空）；
  - fail-closed：任一违反返回 `E_FIM_INVARIANT_VIOLATED`，不返回部分通过。
- 错误码：`E_FIM_SOURCE_UNREADABLE` / `E_FIM_GRAPH_UNREADABLE` / `E_FIM_INVARIANT_VIOLATED`。

## 3. mod.rs

- 注册 `pub mod file_instance_map;`（按字母序置于 migrate_h_layer 前）。

## 4. 测试（7 项全绿）

- schema：`file_instance_map_ddl_unique_and_index`（建表/索引/默认值/UNIQUE 拒绝/跨 workspace 维度）；
- migration：`backfill_maps_all_resolvable_instances`、`backfill_is_idempotent`、
  `invariant_holds_on_clean_db`、`invariant_fails_on_unmapped_file_versions`、
  `invariant_fails_on_dangling_path_id`、`backfill_fails_when_legacy_unreadable`；
- 执行：`cargo test --lib -- file_instance_map` → **7 passed; 0 failed**。

## 5. 既有失败披露

`daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance`
（graph_model_migration.rs:629，`within_tolerance=true≠false`）在**未含本卡改动的基线上同样失败**
（git stash 验证：left Bool(true) / right false 一致），属既有失败，与本卡无关；本卡未触碰
`handlers/*`。schema::tests + migration 全量 169 passed / 1 failed（该既有失败）。
