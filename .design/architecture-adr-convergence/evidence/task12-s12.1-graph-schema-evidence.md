# T-1796110003660-39af7968 / step#0（S-1796110003702-3c3bd5b4）证据：graph.db schema

- 任务：S3 graph.db schema 与 blob 层（tasks.md §12.1）
- 步骤：S-1796110003702-3c3bd5b4 — 按 design §5.6 建 12 张 K 表 + H 层表；blob_parses 唯一约束
- 合同要求：Requirements 4.1, 4.6, 6.3；design §5.6 逐字段

## 交付物

- `rust_ext/src/daemon/graph_store/schema.rs`（新增，step 白名单内）：
  - `GRAPH_K_TABLES` 12 张：snapshots / paths / snapshot_entries / overlay_entries / blobs /
    git_oid_cache / blob_parses / blob_symbols / blob_raw_calls / blob_imports /
    resolution_scopes / resolved_edges（design §5.6 逐字段）
  - `H_LAYER_TABLES` 11 张：file_versions / file_symbol_versions / call_versions / comments /
    symbol_summaries / symbol_embeddings / symbol_rationale / test_runs / defect_patterns /
    defect_fixes / archived_files（列与旧库 db/schema.py 同形，FK 全部去除为值引用，含全部二级索引）
  - `ensure_graph_schema`（IF NOT EXISTS 幂等）+ `existing_tables`（过滤 sqlite_% 内部表）
  - `GraphSchemaError`（E_GRAPH_SCHEMA_FAILED）
- 接线（白名单外，披露）：`graph_store/mod.rs`（模块声明 + re-export）、
  `rust_ext/src/daemon/mod.rs`（+3 行 `pub mod graph_store;`）

## 关键约束落点

| 要求 | 实现 | 测试钉住 |
| ---- | ---- | -------- |
| Req 4.6 graph.db 零外键 | 全部 DDL 无 FK 子句；H 层旧 FK 降级值引用（B2 以 content_hash/symbol_hash 连接） | `schema_has_no_foreign_keys`（ensure_no_governance_foreign_keys） |
| Req 6.3 blob_parses 唯一约束 | UNIQUE(blob_id, language, parser_fingerprint) | `blob_parses_unique_triple_enforced` |
| Req 4.1 blob 去重 | blobs UNIQUE(hash)；git_oid_cache 复合 PK + sha1/sha256 CHECK | `snapshot_and_path_uniqueness_enforced` 等 |
| design §5.6 主键/WITHOUT ROWID | snapshot_entries WITHOUT ROWID PK；blob_symbols/blob_raw_calls/blob_imports 复合 PK | `composite_primary_keys_enforced` / `snapshot_entry_pk_and_overlay_null_blob` |
| CHECK 约束 | resolution_scopes kind/status；resolved_edges confidence + callee 二选一 | `resolution_scopes_checks_enforced` / `resolved_edges_checks_enforced` |

## 已实现的设计决策（交 §12.3 / Planner 复核）

1. graph.db 全库零外键：旧 H 表 FK 一律降级为值引用（单规则，不逐表特判）。
2. resolved_edges 将 design 的 SymbolRef/ExternalRef 具体化为列编码：
   callee_symbol_hash XOR callee_external_text（CHECK 二选一）+ confidence CHECK。
3. member_snapshots 以 JSON 数组文本存储（snapshot_entries）。
4. ENUM 语义用 CHECK 约束表达（无独立字典表）。

## 验收证据

- `cargo test --lib graph_store`：10 passed / 0 failed
- `cargo test --lib migration`：124 passed / 0 failed
- 全量 `cargo test -j 2`：2563 passed / 5 failed / 1 ignored（81s）
  - 5 个失败全部为既有基线的外部归属（stepless adjudicator 1 + role_worker schema 4），
    与 step#0 交付无交集；2563 = 基线 2553 + 新增 10。
- rustfmt：`rustfmt --edition 2021 schema.rs` 通过
- 提交：见 commit ledger s12.1 条目

## 环境披露

- `task_collab_gate.rs`（并行会话新增未跟踪文件）曾以 E0308/E0599 阻塞 lib 编译，
  等待 150s 后由其会话自行修复；本步未触碰该文件。
- 本步 `existing_tables` 初版把 AUTOINCREMENT 产生的 `sqlite_sequence` 计入表清单导致
  断言 24≠23，已修正为过滤 `sqlite\_%`（esca化 LIKE），测试转绿后提交。
