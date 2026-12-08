# CG-B0 checkpoint：交付审计

- 任务：`T-1796709865455-6eefecb0`（audit，序号 3）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08

## 1. 交付范围（与卡内验收逐项对应）

| 验收项 | 交付 | 证据 |
| --- | --- | --- |
| `file_instance_map` DDL（决策 1 逐字） | `schema.rs` `FILE_INSTANCE_MAP_DDL` 常量 | precheck §1 / build §1 / verify §3 |
| `idx_fim_ws_path` 索引 | 同上 DDL 第二条 | verify（schema 单测断言 2 索引） |
| `UNIQUE(workspace_id, path_id)` | 表约束 + 单测拒绝重复 | verify（schema 单测） |
| 不扩 `file_versions` | `H_TABLE_DDL` 未改 | build §1；migrate_h_layer 不漂移单测通过 |
| 回填迁移（幂等） | `migration/file_instance_map.rs::backfill_file_instance_map` | verify（6 migration 单测） |
| 迁移校验扩展（100% 不变量，fail-closed） | `verify_file_instance_map_invariant` + `E_FIM_INVARIANT_VIOLATED` | verify（invariant 3 单测） |

## 2. 白名单合规

改动文件（git status）：
- `rust_ext/src/daemon/graph_store/schema.rs`（改）
- `rust_ext/src/daemon/migration/mod.rs`（改）
- `rust_ext/src/daemon/migration/file_instance_map.rs`（新增）
- 证据文件（`.design/architecture-adr-convergence/evidence/cg-b0-*.md`）

无白名单外源码改动；未触碰 `handlers/*`、`EPIC`、D1/D2/D3 主卡。

## 3. 缺口处置

| 项 | 处置 |
| --- | --- |
| 既有失败 `compare_uses_governance_baseline_and_tolerance` | 基线复现（git stash），与本卡无关；不修（不在白名单），留既有任务线 |
| 生产 graph.db 建表 + 回填执行 | 属运行态操作：daemon 重启时 `ensure_graph_schema` 自动建表；数据回填交全量重索引卡（本卡交付库函数） |
| RPC/CLI 接线 | 不在白名单（`handlers/*`），范围外（precheck §4） |

## 4. 红线核对

- 未移动/改名/删除任何库文件（graph.db/cas.db/callwarden.db/governance.db 均未触碰）；
- 零生产数据写入（本卡仅代码 + 内存库测试）；
- 未 claim D1/D3、未触碰 EPIC。

## 5. 回滚

纯增量改动：`git revert` 本卡提交即可；`FILE_INSTANCE_MAP_DDL` 常量与模块为独立新增，
`ensure_graph_schema` 执行链还原为 `K→H→FTS` 后旧库行为不变（`IF NOT EXISTS` 幂等，
已建表残留无害）。

## 6. 结论

**AUDIT PASS**——4/4 steps done；交付范围与验收逐项对应；白名单合规；缺口披露完整；
进入 reviewer 盲审。
