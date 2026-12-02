# T-1796110003660-39af7968 / step#1（S-1796110003703-3c3f1cc4）证据：BlobStore

- 任务：S3 graph.db schema 与 blob 层（tasks.md §12.2）
- 步骤：S-1796110003703-3c3f1cc4 — BlobStore（入库与解析）
- 合同要求：Requirements 6.1, 6.2, 6.3, 6.4, 6.6, 6.7

## 交付物

- `rust_ext/src/daemon/graph_store/blob_store.rs`（新增，step 白名单内）：
  - `ingest_blob(raw)` / `ingest_canonical(bytes)`：`canonicalize_bytes` 共享管线
    （BOM 剥离 + UTF-16 解码 + CRLF→LF）后按 sha256 去重（`ON CONFLICT DO
    NOTHING` + 回读），`blobs.blob_hash` 与 `file_contents.content_hash` 同口径
  - `ensure_parsed(canonical_bytes, language)`：只接收规范化字节与语言
    （Req 6.4/B1，module_path 传空）；find_parse 快路径 → 大小阈值
    （`skipped_too_large`）→ 不支持语言/解析失败记 `status=failed +
    failure_reason`（Req 6.6，返回 `FailedRecorded` 不阻塞）→ 成功路径
    BEGIN IMMEDIATE 事务写 parse + symbols + calls + imports；
    `UNIQUE(blob_id, language, parser_fingerprint)` 撞约束时落败方回读已有行
    返回 `Existing`（Req 6.3）
  - `parser_fingerprint()`：CAS cas_key 版本组件组成（不含 content_hash/language）
  - `symbols_of` / `raw_calls_of` / `imports_of` / `find_parse` /
    `pending_parse_blob_ids`（Req 6.7 调度入口）
  - 13 个单元测试（含并发双连接唯一约束兜底、指纹变化重解析、sha256 符号口径）
- 白名单外披露（同一任务 lineage）：
  - `graph_store/mod.rs`：`pub mod blob_store` + re-export（模块声明必需）
  - `graph_store/schema.rs`：`blob_parses` 补 `failure_reason TEXT` 列——
    design §5.6 结构体未列此列，Req 6.6 要求「failed with the reason」；
    同 step#0 交付文件，交 12.3/Planner 复核
  - `src/canonicalize.rs`：新增 `canonicalize_bytes`（内存字节规范化入口），
    `canonicalize_source` 改为读文件后委托——避免复制 parse-input-abi §2.1
    「唯一规范化管线」；既有 canonicalize 测试组（17 项，经临时文件 bytes
    辅助）行为不变

## 关键决策披露（交 12.3 / Planner 复核）

1. symbol_hash 取 `compute_symbol_content_hash(content)`（sha256，CAS/
   symbol_contents 同口径，B2）；**不**用 `SymbolInfo.symbol_hash`（blake u64
   legacy 字段）。
2. `call_ordinal` 用 parse 内全局序：design §5.6 主键 `(parse_id, call_line,
   call_ordinal)` 不含 `caller_local_id`，CAS 的 caller 内序会撞主键。
3. `start_col/end_col` 置 0：Rust `SymbolInfo` 无列号（CAS 列号来自 Python DTO）。
4. `parser_fingerprint` 的 `callwarden_version` 取 `CARGO_PKG_VERSION`
   （Python CAS 硬编码 "0.2.0"；graph.db 为新维度，发版自动触发 Req 6.7）。
5. `max_parse_bytes` 默认 4 MiB、运行时可调（design §12 U-08 待确认参数）。

## 验收证据

- `cargo check --lib`（非 test cfg）：0 error（我的文件零警告；输出中其余
  warning 为并行会话 WIP 文件既有）
- **临时集成验证** `rust_ext/tests/blob_store_s3_verify.rs`（验证后已删除）：
  `cargo test --test blob_store_s3_verify` → **3 passed / 0 failed**
  （Req 6.1 去重与 BOM/CRLF 变体、Req 6.2/6.4 once-parse + sha256 符号口径 +
  无路径前缀、Req 6.6 failed/skip 路径）
- **blob_store 单元测试（13 项）暂未运行**：lib test 编译被并行会话的未跟踪
  WIP 文件 `rust_ext/src/daemon/task_collab_tests_gate.rs` 阻塞（约 60 处
  E0308/E0599/E0282——其 store 构造器改为返回 Result 后调用点未更新，等待
  超过 20 分钟未自愈）。非机械级修复（约 30 个调用点），按治理规则不代修。
  - 缓解：13 项单测与全量回归在下一步（12.3 CAS 并入 / 或检查点）全量
    `cargo test` 时运行；届时失败走 fix_defect 整改路径。
  - 本步功能性证据由上述集成验证（3/3）承载。
- rustfmt：blob_store.rs / schema.rs / mod.rs / canonicalize.rs 通过
- 提交：见 commit ledger s12.2 条目（commit hash 在 ledger 中）

## 环境披露

- `task_collab_tests_gate.rs`（并行会话新增未跟踪文件）阻塞 lib test 编译：
  期间 `cargo check`（非 test）确认本步交付代码可编译；集成测试通道不受影响。
- step#0 交付的 `existing_tables`/schema 测试同样暂缓（同阻塞），schema.rs 的
  `failure_reason` 变更为可空列、不影响既有 INSERT 断言。
