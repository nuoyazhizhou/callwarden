# CG-B0 precheck：file_instance_map 映射表（G1）

- 任务：`T-1796709865455-6eefecb0`「[ADR-S3] CG-B0：file_instance_map 映射表（G1）」
- 步骤：`S-1796709865485-70ad9368`（precheck，序号 0）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 性质：只读核验（仓库静态检索 + 设计基线核对），**零生产代码改动、零生产数据写入**
- 结论：**PRECHECK PASS**——设计基线（cutover-plan §9 决策 1）已冻结 DDL，现状 0 落地，
  实现范围与白名单一致，进入 implement。

## 1. 设计基线（冻结决策，不得改写）

来源：`.design/architecture-adr-convergence/codegraph-cutover-plan.md` §9 决策 1（L239-262）：

```sql
CREATE TABLE IF NOT EXISTS file_instance_map (
    file_instance_id INTEGER PRIMARY KEY,
    workspace_id     INTEGER NOT NULL,
    path_id          INTEGER NOT NULL,
    archived         INTEGER NOT NULL DEFAULT 0,
    UNIQUE (workspace_id, path_id)
);
CREATE INDEX IF NOT EXISTS idx_fim_ws_path ON file_instance_map (workspace_id, path_id);
```

要点：
- **不扩 `file_versions`**——H 层「列与旧库逐列一致」是冻结决策（`schema.rs` 决策披露 1，
  `migrate_h_layer` 有「不漂移」单测），扩列会破坏该不变量与迁移校验。
- `(workspace_id, path_id)` 唯一：实测 525 个 rel_path 跨多 workspace（同路径最多 9 个
  file_instance）⇒ 该键表达「每 workspace 每路径一个当前实例」。
- `paths.path_id` 仅按 rel_path 全局唯一（`schema.rs:120-123`），path_id 本身不含 workspace。
- `file_instance_id` 作主键：一行版本只对应一个实例（file_versions 42052 行 / 42037 实例），1:1 足够。

## 2. 现状核验（只读）

| 项 | 实测 | 判定 |
| --- | --- | --- |
| `file_instance_map` 在 rust_ext 落地 | Grep `file_instance_map` = **0 命中**（b0 未落地，与 cgd1-precheck §1 一致） | 待实现 |
| `file_versions` 是否含 `file_instance_id` | H 层 DDL `schema.rs:233+` 含该列（与旧库逐列一致） | 映射源成立 |
| 旧库 `file_instances` 列 | `db/schema.py:34-48`：id PK、workspace_id、rel_path、status、UNIQUE(workspace_id,rel_path)；**无 archived 列**，archived 口径 = `status='archived'`（admin_handlers.rs:453 同口径） | 回填源成立 |
| 新表如何到达生产库 | `ensure_graph_schema`（schema.rs:449）在 graph.db 打开时执行（cas.rs:450、blob_store.rs:206），`IF NOT EXISTS` 幂等 | daemon 重启即建表 |
| H 层数据面 | 生产 `file_versions=0`（cgd1-precheck §3.2） | 不变量先验成立，迁移后再验证 |

## 3. 实现设计（白名单内）

白名单：`rust_ext/src/daemon/graph_store/schema.rs`、`rust_ext/src/daemon/migration/*`。

1. **schema.rs**：新增 `FILE_INSTANCE_MAP_DDL` 常量（决策 1 DDL 逐字），链入
   `ensure_graph_schema`（在 K/H/FTS 之后）；新增/扩展单测：
   - 表 + 索引创建且幂等；
   - `UNIQUE(workspace_id, path_id)` 冲突被约束拒绝；
   - `archived` 默认 0。
2. **migration/file_instance_map.rs**（新文件）：
   - `backfill_file_instance_map(graph, legacy) -> BackfillReport`：读旧库
     `SELECT id, workspace_id, rel_path, status FROM file_instances`，按 rel_path 查
     `paths.path_id`（未解析的计入 `unresolved`，不中断），`INSERT OR IGNORE` 写入映射表
     （dedup 由唯一约束保证），`archived = (status='archived')`。
   - `verify_file_instance_map_invariant(graph) -> Result<InvariantReport>`：迁移校验扩展——
     H 层 `file_versions` 全部 `file_instance_id` 100% 经映射表解析到 `path_id`；任一未解析
     即失败（fail-closed，不返回部分通过）。
   - 单测：内存库构造 legacy + graph，覆盖全量解析 / 部分 unresolved / 重复实例 / archived 标记 /
     不变量失败路径。
3. **migration/mod.rs**：注册 `pub mod file_instance_map;`。

## 4. 范围外（明确不做）

- RPC 接线（`handlers/graph_model_migration.rs` 不在白名单）——backfill 以库函数交付，
  生产回填执行交后续全量重索引卡。
- 生产库写入：本卡不执行任何生产 graph.db / callwarden.db 写操作。
- H 层数据迁移本身（既有 `migrate_h_layer`，未变更）。

## 5. 验收口径（test 步执行）

1. `cargo test -p callwarden-core schema` + `file_instance_map` 相关单测全绿；
2. 不变量校验：构造含 `file_versions` 的内存库，迁移后 100% 解析；注入脏行后校验失败；
3. 幂等：重复 backfill 计数稳定（inserted=0，无重复行）；
4. DDL 与决策 1 逐字一致（评审可对照本文 §1）。
