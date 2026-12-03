# 任务 16.1 交付证据：H 层数据迁移 `migrate_h_layer`

- 任务：T-1796110459899-73b1db28（[ADR-S3] 阶段 3：H 层迁移、重新索引与图谱切换）
- 步骤：S-1796110459926-7541de48（16.1 实现 `migrate_h_layer`）
- 提交：7b2659335f2ab7b0c805384b1919b6bb24eb1b7f
- 日期：2026-12-03
- 需求：Req 4.10、15.5；设计：design.md §8.1 阶段 3、§6.3 规则 B2

## 交付物

- `rust_ext/src/daemon/migration/migrate_h_layer.rs`（新增，白名单内）
- `rust_ext/src/daemon/migration/mod.rs`（接线 `pub mod migrate_h_layer;` + 模块清单注释，白名单外，result 披露）

## 实现内容

1. **11 张 H 层表清单**（`H_LAYER_MIGRATION_TABLES`）：`file_versions`、
   `file_symbol_versions`、`call_versions`、`comments`、`symbol_summaries`、
   `symbol_embeddings`、`symbol_rationale`、`test_runs`、`defect_patterns`、
   `defect_fixes`、`archived_files`；顺序保证 `file_versions` 先于其子表。
   单测钉住与 `graph_store::schema::H_LAYER_TABLES` 同集合同顺序，Req 4.10
   的 `defect_patterns` / `defect_fixes` 显式覆盖。
2. **连接键口径**（design §6.3 B2）：`file_versions.content_hash` 对应目标
   `blobs.blob_hash`、`symbol_*` / `comments` / `defect_fixes` 的 `symbol_hash`
   原值搬运，不做存在性过滤——H 层是不可从源码再生的派生数据，丢行比保留
   孤儿引用更危险；孤儿键由 16.2 比对工具报告。
3. **整行复制含主键**：保留 `id`，保证 H 层内部引用
   （`file_symbol_versions.file_version_id` → `file_versions.id`、
   `call_versions.file_version_id`）迁移后成立；BLOB 列（`ast_cache`、
   `embedding`、`fix_diff`）原样复制。
4. **迁移策略**：
   - 目标表为空 → 批量直插快路径（单事务，失败不残留半表）；
   - 目标表非空 → 逐行按自然键 `WHERE NOT EXISTS (... IS ?)` 去重（NULL 安全），
     重跑/补跑幂等，不重复计数。
5. **fail-closed**：
   - 旧库缺表 → `source_table_present=false`、计数 0，不阻断其他表；
   - 源/目标列缺失 → `E_H_LAYER_SCHEMA_MISMATCH`，不做部分复制；
   - 旧库只读（`migrate_h_layer_from_paths` 以 `SQLITE_OPEN_READ_ONLY` 打开，
     Req 15.12），迁移前后旧库文件 SHA-256 不变（单测钉住）。
6. **迁移计数**（Req 15.5）：`TableMigrationCount` 记录
   `source_rows` / `inserted_rows` / `skipped_rows` / `target_rows_after`；
   `HLayerMigrationReport::counts_match()` 判定
   `source_rows == inserted_rows + skipped_rows`，作为阶段 3「Layer_H 迁移
   计数一致」验收依据，供 16.2 对照。

## 验收

- `cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled migrate_h_layer`：
  6/6 passed, 0 failed（2688 filtered out，1.83s）；
- `rustfmt --check` 通过（migrate_h_layer.rs、mod.rs）；
- 仅白名单精确路径 `git add`（2 文件），无 `git add .` / `-A`，未吸入其他 dirty。

## 测试覆盖（6 例）

清单与 schema H 层集合一致（含 Req 4.10 两表）、全表迁移计数一致且主键/连接键/
BLOB 原样保留、重跑幂等（第二次 11 行全跳过）、旧库缺表不阻断、旧库缺列
fail-closed 且无部分复制、路径入口只读迁移且旧库字节哈希不变。
