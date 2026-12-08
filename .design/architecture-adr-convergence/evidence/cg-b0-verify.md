# CG-B0 verify：file_instance_map 测试验证

- 任务：`T-1796709865455-6eefecb0`（test，序号 2）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 执行环境：Windows / cargo test（rust_ext 工作区）

## 1. 聚焦测试（本卡新增）

命令：`cargo test --lib -- file_instance_map`（rust_ext/）

```text
running 7 tests
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 2743 filtered out; finished in 0.07s
```

覆盖：
- schema：`file_instance_map_ddl_unique_and_index`（表+2 索引、archived DEFAULT 0、
  UNIQUE(workspace_id,path_id) 拒绝重复、跨 workspace 同 path 允许）；
- migration：`backfill_maps_all_resolvable_instances`（scanned=4/mapped=3/unresolved=1/archived=1）、
  `backfill_is_idempotent`（重跑 mapped=0/already_present=3/行数不变）、
  `invariant_holds_on_clean_db`、`invariant_fails_on_unmapped_file_versions`（fail-closed）、
  `invariant_fails_on_dangling_path_id`（fail-closed）、`backfill_fails_when_legacy_unreadable`
  （E_FIM_SOURCE_UNREADABLE）。

## 2. 回归测试（schema + migration 全量）

命令：`cargo test --lib -- schema::tests migration::`

```text
running 170 tests
test result: FAILED. 169 passed; 1 failed; 0 ignored; 0 measured; 2580 filtered out; finished in 11.43s
```

唯一失败：`daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance`
（graph_model_migration.rs:629，`within_tolerance` left=Bool(true) right=false）。

**既有失败验证**：git stash 本卡改动后基线复现同一失败（left/right 完全一致）⇒ 与本卡无关，
本卡未触碰 `handlers/*`。不掩盖、不修（不在白名单）。

## 3. 验收口径核对

| 验收项 | 结果 |
| --- | --- |
| DDL 与决策 1 逐字一致（含 UNIQUE、idx_fim_ws_path、archived DEFAULT 0） | PASS（schema.rs `FILE_INSTANCE_MAP_DDL`，评审可对照 precheck §1） |
| 不扩 file_versions | PASS（H_TABLE_DDL 未动；migrate_h_layer 不漂移单测仍在 170 测试内通过） |
| 迁移后 100% file_versions.file_instance_id 可解析（不变量） | PASS（invariant_* 单测：干净库成立、脏行 fail-closed） |
| 幂等回填 | PASS（backfill_is_idempotent） |
| 幂等建表 | PASS（ensure_creates_all_tables_idempotent 含新表链路） |

## 4. 结论

**TEST PASS**——本卡交付项全部满足验收口径；唯一回归失败为既有问题（已披露并基线复核）。
