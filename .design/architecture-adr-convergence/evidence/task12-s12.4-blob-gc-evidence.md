# T-1796110003660-39af7968 / step#3（S-1796110003703-3c400530）证据：blob 垃圾回收

- 任务：S3 graph.db schema 与 blob 层（tasks.md §12.4）
- 步骤：S-1796110003703-3c400530 — blob 垃圾回收与字节缓存策略
- 合同要求：Requirements 6.8, 6.9；依赖任务 12.1（已完成）

## 交付物

- `rust_ext/src/daemon/graph_store/gc.rs`（新增，step 白名单内）：
  - `gc_unreferenced_blobs(conn, dry_run) -> GcReport`：单 `BEGIN IMMEDIATE`
    事务内统计 + 删除（dry_run 只统计）；keep-set 判定（KEEP_BLOB_IDS_CTE
    单条 SQL 维护）
  - keep-set 来源（Req 6.9）：snapshot_entries.blob_id、overlay_entries.blob_id
    （NULL 删除路径不构成引用）、file_versions.content_hash 与
    archived_files.content_hash（B2 值引用）、**符号级保守保护**（blob 解析
    符号 hash 命中 comments/symbol_summaries/symbol_embeddings/symbol_rationale/
    defect_fixes 任一 symbol_hash 即保留——B4「blob_parses 不被 H 层数据引用
    时才可 GC」的传递语义）
  - 删除链：blob_symbols/blob_raw_calls/blob_imports（by parse_id）→
    blob_parses（B4）→ blobs → git_oid_cache 悬空行（缓存不保活）
  - `assert_no_raw_byte_columns`：Req 6.8 schema 守卫——blobs/overlay_entries
    不得含 BLOB 类型列（blob 层只存元数据；git 对象库可回取，design B5）
  - 7 个单测（snapshot/H 层/符号级/overlay 引用保活、dry_run 幂等、oid 悬空
    清理、无字节列守卫含文件库）
- 白名单外披露（同一任务 lineage）：
  - `blob_store.rs`：补 `pub fn conn(&self) -> &Mutex<Connection>` 访问器
    （2 行，镜像 CasStore::conn 先例；GC 测试需在同一条内存库连接上做原始
    SQL 种子 + GC 调用）
  - `graph_store/mod.rs`：`pub mod gc` + re-export

## 设计决策披露（交 Planner / 后续 GC 接线任务复核）

1. git_oid_cache 不列入 keep 集（design §5.6 未将其列为引用源，它是缓存），
   其行随目标 blob 存活、悬空即清。
2. 符号级 H 引用采用保守保活（宁可不回收，不误删 H 层仍在引用的解析产物）；
   若 Planner 认为过宽，可在后续任务收窄（例如限定 comment_status）。
3. gc.rs 提供独立函数（&Connection），未挂到 BlobStore 方法上——12.2 的
   BlobStore 接口（design §5.3 有 gc_unreferenced）与 daemon RPC 调度归
   后续任务接线，避免本步扩大白名单。

## 验收证据

- `cargo test --lib graph_store`：30 passed / 0 failed（blob_store 13 +
  schema 10 + gc 7）
- 全量 lib（test-threads=4）：**2607 passed / 1 failed / 1 ignored**（145s）
  ——唯一失败仍为既有外部归属基线 stepless adjudicator（非本步交付范围）
- 集成测试 20 个二进制：**120 passed / 0 failed**（含 CP-23 92.3s、
  migration_zero_loss 21.8s）
- rustfmt：gc.rs / blob_store.rs / mod.rs 通过
- 提交：见 commit ledger s12.4 条目

## 环境披露

- 白名单外变更仅 blob_store.rs conn() 访问器（2 行）与 mod.rs 接线，均已在
  上文披露。
