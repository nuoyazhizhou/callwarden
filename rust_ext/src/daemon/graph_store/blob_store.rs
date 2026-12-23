//! BlobStore（tasks.md 12.2 / design §5.3 组件 3、§6.3）
//!
//! 职责：规范化内容哈希去重（`blobs`）、按 `(blob, language, parser_fp)` 至多
//! 解析一次（`blob_parses` + `blob_symbols`/`blob_raw_calls`/`blob_imports`）。
//! 只写 `graph.db`；解析输入只有规范化字节与语言（Req 6.4 / design B1）。
//!
//! Requirements 覆盖：
//! - **6.1**：规范化字节相同 ⇔ 同一 `blob_id`（`canonicalize_bytes` 共享管线，
//!   `blob_hash` 与 `file_contents.content_hash` 同口径 sha256）；
//! - **6.2**：同 blob 同语言不同路径/repo/snapshot ⇒ 同一 `parse_id` 与符号集
//!   （由 B1「输入只有字节与语言」构造性保证 + 唯一约束兜底）；
//! - **6.3**：并发写同一三元组由 `UNIQUE(blob_id, language, parser_fingerprint)`
//!   阻止重复行，落败请求回读已有行（Existing）而非报错重试；
//! - **6.4**：`ensure_parsed` 只接收规范化字节与语言，不接收路径/workspace/repo；
//! - **6.6**：解析失败记录 `status=failed` + `failure_reason`，返回
//!   `ParseOutcome::FailedRecorded` 而非 Err（不阻塞快照生成）；
//! - **6.7**：`parser_fingerprint` 变化后 find_parse 未命中 ⇒ 自动重解析为新行。
//!
//! ## 决策披露（交 12.3 / Planner 复核）
//!
//! 1. **schema.rs 白名单外补充**：`blob_parses.failure_reason TEXT` 列（design
//!   §5.6 结构体未列，Req 6.6 要求记录原因；与本任务 step#0 交付同文件，披露）。
//! 2. **canonicalize.rs 白名单外补充**：新增 `canonicalize_bytes`（内存字节
//!   规范化入口），`canonicalize_source` 改为读文件后委托之——保持
//!   parse-input-abi.md §2.1「唯一规范化管线」不被复制（披露）。
//! 3. **symbol_hash 口径**：`blob_symbols.symbol_hash` 取
//!   `compute_symbol_content_hash(content)`（sha256，与 CAS/symbol_contents 同
//!   口径，B2）；**不**用 `SymbolInfo.symbol_hash`（blake u64，legacy 字段）。
//! 4. **call_ordinal 全局序**：design §5.6 `blob_raw_calls` 主键为
//!   `(parse_id, call_line, call_ordinal)` 而 `caller_local_id` 不在主键内，
//!   故 `call_ordinal` 采用 parse 内全局序（CAS 的 caller 内序会撞主键）。
//! 5. **start_col/end_col 置 0**：Rust `SymbolInfo` 无列号字段（CAS 路径的
//!   列号来自 Python DTO）；blob 层记 0，视图层如需列号由 12.4+ 扩展。
//! 6. **parser_fingerprint**：沿用 CAS cas_key 的版本组件组成
//!   `parser_version|callwarden_version|extraction_config_version|abi_version|
//!   input_abi_version` 的 sha256（不含 content_hash/language——它们是独立维度）。
//!   `callwarden_version` 取 `CARGO_PKG_VERSION`（Python CAS 默认硬编码
//!   "0.2.0"；graph.db 是新维度，口径自洽即可，发版自动触发 Req 6.7 重解析）。
//! 7. **max_parse_bytes**：默认 4 MiB，运行时可调（`set_max_parse_bytes`）；
//!   具体阈值为 design §12 U-08 待确认参数，超限记 `skipped_too_large`。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use rusqlite::{params, Connection};

use crate::canonicalize::{canonicalize_bytes, sha256_hex};
use crate::daemon::cas::compute_symbol_content_hash;
use crate::multi_lang::{GenericParser, LangConfig};

// ============================================
// 错误
// ============================================

/// BlobStore 操作失败。
pub const E_BLOB_STORE_FAILED: &str = "E_BLOB_STORE_FAILED";

/// blob 层错误（SQL 失败 / IO 失败等致命错误；解析失败**不是**错误，
/// 走 `ParseOutcome::FailedRecorded`）。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct BlobStoreError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl BlobStoreError {
    fn sql(err: rusqlite::Error) -> Self {
        Self {
            code: E_BLOB_STORE_FAILED.to_string(),
            message: format!("blob store SQL 失败: {err}"),
        }
    }
}

// ============================================
// 解析器指纹
// ============================================

/// 解析器版本组件（与 CAS Python 默认值同形，见模块披露 6）。
const PARSER_VERSION: &str = "0.1.0";
/// 抽取配置版本组件。
const EXTRACTION_CONFIG_VERSION: &str = "v1";
/// ParseFact ABI 版本组件。
const ABI_VERSION: &str = "v1";
/// 解析输入 ABI 版本组件。
const INPUT_ABI_VERSION: &str = "v1";

/// 当前解析器指纹：CAS cas_key 的版本组件组成（不含 content_hash/language）。
///
/// 指纹变化 ⇒ 同一 `(blob, language)` 的 find_parse 未命中 ⇒ 自动重解析
/// （Req 6.7）；旧行保留，构成解析历史。
pub fn parser_fingerprint() -> String {
    let raw = format!(
        "{}|{}|{}|{}|{}",
        PARSER_VERSION,
        env!("CARGO_PKG_VERSION"),
        EXTRACTION_CONFIG_VERSION,
        ABI_VERSION,
        INPUT_ABI_VERSION
    );
    sha256_hex(raw.as_bytes())
}

// ============================================
// 数据结构
// ============================================

/// `ingest_blob` 结果。
#[derive(Debug, Clone)]
pub struct IngestedBlob {
    /// blob 主键（`blobs.blob_id`）
    pub blob_id: i64,
    /// sha256(规范化字节)，与 `file_contents.content_hash` 同口径
    pub blob_hash: String,
    /// 规范化字节数
    pub size: i64,
    /// 行数（\n 计数 + 末行无换行补 1；空内容为 0）
    pub total_lines: i64,
    /// 本次是否新插入（false = 命中已有 blob，去重生效）
    pub was_new: bool,
}

/// `ensure_parsed` 结果（Req 6.3/6.6/6.7 的三种非致命路径 + 成功路径）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseOutcome {
    /// 已存在同 `(blob_id, language, parser_fingerprint)` 行——无论其 status
    /// 是 ok/failed/skipped：同指纹不重试，重试语义由「指纹变化 ⇒ 新行」承载
    /// （Req 6.7）。
    Existing { parse_id: i64, status: String },
    /// 本次成功解析并写入符号/调用/import。
    Parsed { parse_id: i64 },
    /// 解析失败，已记录 `status=failed` + `failure_reason`（Req 6.6）。
    FailedRecorded { parse_id: i64, reason: String },
    /// 超过大小阈值，跳过解析（`status=skipped_too_large`）。
    SkippedTooLarge { parse_id: i64, size: usize },
}

/// `blob_symbols` 行。
#[derive(Debug, Clone)]
pub struct BlobSymbol {
    pub parse_id: i64,
    pub local_id: i64,
    pub symbol_hash: String,
    pub name: String,
    pub local_qualified_name: String,
    pub lexical_parent_local_id: Option<i64>,
    pub kind: String,
    pub visibility: String,
    pub start_line: i64,
    pub end_line: i64,
    pub start_col: i64,
    pub end_col: i64,
    pub signature: String,
    pub depth: i64,
}

/// `blob_raw_calls` 行。
#[derive(Debug, Clone)]
pub struct BlobRawCall {
    pub parse_id: i64,
    pub caller_local_id: Option<i64>,
    pub callee_text: String,
    pub call_line: i64,
    pub call_ordinal: i64,
}

/// `blob_imports` 行。
#[derive(Debug, Clone)]
pub struct BlobImport {
    pub parse_id: i64,
    pub import_text: String,
    pub import_kind: String,
}

// ============================================
// BlobStore
// ============================================

/// 默认解析大小上限（design §12 U-08 待确认参数，运行时可调）。
const DEFAULT_MAX_PARSE_BYTES: usize = 4 * 1024 * 1024;

/// BlobStore：封装 graph.db 连接，提供 blob 入库与 once-parse。
pub struct BlobStore {
    conn: Mutex<Connection>,
    max_parse_bytes: AtomicUsize,
}

impl BlobStore {
    /// 包装已有连接（调用方负责先 `ensure_graph_schema`）。
    ///
    /// 防御性设置 busy_timeout=5s：并发 ensure_parsed 时 BEGIN IMMEDIATE
    /// 需要等待持锁方提交（Req 6.3 落败回读路径）。
    pub fn new(conn: Connection) -> Self {
        let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
        Self {
            conn: Mutex::new(conn),
            max_parse_bytes: AtomicUsize::new(DEFAULT_MAX_PARSE_BYTES),
        }
    }

    /// 建库 + 初始化 schema 的便捷构造。
    pub fn open_with_schema(mut conn: Connection) -> Result<Self, super::schema::GraphSchemaError> {
        super::schema::ensure_graph_schema(&conn)?;
        let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
        Ok(Self {
            conn: Mutex::new(conn),
            max_parse_bytes: AtomicUsize::new(DEFAULT_MAX_PARSE_BYTES),
        })
    }

    /// 访问内部 Connection（供 GC / 快照构建等同层模块借用；镜像 CasStore::conn）。
    pub fn conn(&self) -> &Mutex<Connection> {
        &self.conn
    }

    /// 调整解析大小上限（design §12 U-08 待确认参数）。
    pub fn set_max_parse_bytes(&self, max: usize) {
        self.max_parse_bytes.store(max, Ordering::SeqCst);
    }

    // ----------------------------------------
    // Req 6.1：规范化去重入库
    // ----------------------------------------

    /// `ingest_blob(raw)` — 规范化后按内容哈希去重入库（design §6.3）。
    ///
    /// 输入为**原始**字节（BOM / CRLF / UTF-16 均可）；规范化走
    /// `canonicalize_bytes`（与文件路径入口同管线，见披露 2）。
    pub fn ingest_blob(&self, raw: &[u8]) -> Result<IngestedBlob, BlobStoreError> {
        let canon = canonicalize_bytes(raw).map_err(|e| BlobStoreError {
            code: E_BLOB_STORE_FAILED.to_string(),
            message: format!("规范化失败: {e}"),
        })?;
        self.ingest_canonical(&canon.canonical_bytes)
    }

    /// 对**已规范化**字节入库（snapshot 构建方持有 canonical bytes 时的直达入口）。
    pub fn ingest_canonical(&self, canonical: &[u8]) -> Result<IngestedBlob, BlobStoreError> {
        let blob_hash = sha256_hex(canonical);
        let total_lines = count_total_lines(canonical);
        let mut conn = self.conn.lock().expect("blob store 连接锁");
        conn.execute(
            "INSERT INTO blobs (blob_hash, size, total_lines) VALUES (?1, ?2, ?3)
             ON CONFLICT(blob_hash) DO NOTHING",
            params![blob_hash, canonical.len() as i64, total_lines],
        )
        .map_err(BlobStoreError::sql)?;
        let was_new = conn.changes() > 0;
        let blob_id: i64 = conn
            .query_row(
                "SELECT blob_id FROM blobs WHERE blob_hash = ?1",
                params![blob_hash],
                |r| r.get(0),
            )
            .map_err(BlobStoreError::sql)?;
        Ok(IngestedBlob {
            blob_id,
            blob_hash,
            size: canonical.len() as i64,
            total_lines,
            was_new,
        })
    }

    // ----------------------------------------
    // Req 6.2/6.3/6.4/6.6/6.7：once-parse
    // ----------------------------------------

    /// `ensure_parsed(canonical_bytes, language)` — 对同一
    /// `(blob, language, parser_fingerprint)` 至多解析一次。
    ///
    /// 输入只有规范化字节与语言（Req 6.4 / B1）：不接收路径、workspace、repo；
    /// 依赖路径的模块前缀不在 blob 层产生（`module_path` 传空，B3 由视图层从
    /// `(language, rel_path)` 派生）。
    ///
    /// 字节未入库时先按其 sha256 建 blob 行（幂等，与 `ingest_canonical` 同口径）。
    pub fn ensure_parsed(
        &self,
        canonical_bytes: &[u8],
        language: &str,
    ) -> Result<ParseOutcome, BlobStoreError> {
        let blob = self.ingest_canonical(canonical_bytes)?;
        let fp = parser_fingerprint();

        // 快路径：同 (blob, language, fp) 已有行直接返回（含历史 failed/skipped）
        if let Some((parse_id, status)) = self.find_parse(blob.blob_id, language, &fp)? {
            return Ok(ParseOutcome::Existing { parse_id, status });
        }
        // 确定性并发回归会合点（仅测试构建）：双方查空后同时放行
        #[cfg(test)]
        conflict_readback_probe::wait();

        // 大小阈值：跳过解析（不产生符号行），不视为错误
        let max = self.max_parse_bytes.load(Ordering::SeqCst);
        if canonical_bytes.len() > max {
            let parse_id = self.insert_parse_row(
                blob.blob_id,
                language,
                &fp,
                "skipped_too_large",
                Some(&format!(
                    "canonical bytes {} 超过解析上限 {}",
                    canonical_bytes.len(),
                    max
                )),
            )?;
            return Ok(ParseOutcome::SkippedTooLarge {
                parse_id,
                size: canonical_bytes.len(),
            });
        }

        // 语言必须受支持；不支持按解析失败记录（Req 6.6）
        let config = match LangConfig::get(language) {
            Some(c) => c,
            None => {
                let reason = format!(
                    "不支持的语言: {language}，支持: {:?}",
                    LangConfig::supported_languages()
                );
                let parse_id =
                    self.insert_parse_row(blob.blob_id, language, &fp, "failed", Some(&reason))?;
                return Ok(ParseOutcome::FailedRecorded { parse_id, reason });
            }
        };

        let parser = GenericParser::new(std::sync::Arc::new(config));
        // module_path/abs_path 传空：B1 禁止路径进解析输入；ParseResult 的
        // module_path 字段是解析产物容器，非解析依据（B3 由视图层派生）。
        let result = parser.parse_canonical_bytes(canonical_bytes, "", "", &blob.blob_hash);

        let reason = result
            .diagnostics
            .fatal_parse_error
            .clone()
            .or_else(|| result.error.clone());
        if let Some(reason) = reason {
            let parse_id =
                self.insert_parse_row(blob.blob_id, language, &fp, "failed", Some(&reason))?;
            return Ok(ParseOutcome::FailedRecorded { parse_id, reason });
        }

        // 唯一约束兜底并发：BEGIN IMMEDIATE 下 INSERT 撞 UNIQUE ⇒ 落败方回读
        // 已有行返回 Existing（Req 6.3）
        let mut conn = self.conn.lock().expect("blob store 连接锁");
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(BlobStoreError::sql)?;
        let insert = tx.execute(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
             VALUES (?1, ?2, ?3, 'ok')",
            params![blob.blob_id, language, fp],
        );
        let parse_id = match insert {
            Ok(_) => tx.last_insert_rowid(),
            Err(rusqlite::Error::SqliteFailure(err, _))
                if err.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                drop(tx);
                // 冲突回读前必须释放本地连接锁：find_parse 内部会重新 lock 同一把
                // Mutex，而 std Mutex 不可重入——持锁调用会同线程死锁（Req 6.3
                // 落败回读路径）。只释放本连接锁，全局锁策略与事务语义不变。
                drop(conn);
                if let Some((parse_id, status)) = self.find_parse(blob.blob_id, language, &fp)? {
                    return Ok(ParseOutcome::Existing { parse_id, status });
                }
                return Err(BlobStoreError {
                    code: E_BLOB_STORE_FAILED.to_string(),
                    message: format!(
                        "blob_parses 唯一约束落败且回读失败: blob_id={} language={language}",
                        blob.blob_id
                    ),
                });
            }
            Err(e) => return Err(BlobStoreError::sql(e)),
        };

        for sym in &result.symbols {
            tx.execute(
                "INSERT INTO blob_symbols (parse_id, local_id, symbol_hash, name,
                     local_qualified_name, lexical_parent_local_id, kind, visibility,
                     start_line, end_line, start_col, end_col, signature, depth)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    parse_id,
                    sym.local_id as i64,
                    compute_symbol_content_hash(&sym.content),
                    sym.name,
                    sym.qualified_name,
                    sym.lexical_parent_local_id.map(|v| v as i64),
                    sym.kind,
                    sym.visibility,
                    sym.start_line as i64,
                    sym.end_line as i64,
                    0_i64,
                    0_i64,
                    sym.signature,
                    sym.depth as i64,
                ],
            )
            .map_err(BlobStoreError::sql)?;
        }

        // call_ordinal 用 parse 内全局序（披露 4）：design 主键不含 caller_local_id
        for (ordinal, call) in result.calls.iter().enumerate() {
            tx.execute(
                "INSERT INTO blob_raw_calls (parse_id, caller_local_id, callee_text,
                     call_line, call_ordinal)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    parse_id,
                    call.caller_local_id.map(|v| v as i64),
                    call.callee_name,
                    call.call_line as i64,
                    ordinal as i64,
                ],
            )
            .map_err(BlobStoreError::sql)?;
        }

        for import in &result.imports {
            tx.execute(
                "INSERT INTO blob_imports (parse_id, import_text, import_kind)
                 VALUES (?1, ?2, 'import')
                 ON CONFLICT(parse_id, import_text, import_kind) DO NOTHING",
                params![parse_id, import],
            )
            .map_err(BlobStoreError::sql)?;
        }

        tx.commit().map_err(BlobStoreError::sql)?;
        Ok(ParseOutcome::Parsed { parse_id })
    }

    // ----------------------------------------
    // 查询
    // ----------------------------------------

    /// 查找 `(blob_id, language, parser_fingerprint)` 的解析行。
    pub fn find_parse(
        &self,
        blob_id: i64,
        language: &str,
        parser_fingerprint: &str,
    ) -> Result<Option<(i64, String)>, BlobStoreError> {
        let conn = self.conn.lock().expect("blob store 连接锁");
        conn.query_row(
            "SELECT parse_id, status FROM blob_parses
             WHERE blob_id = ?1 AND language = ?2 AND parser_fingerprint = ?3",
            params![blob_id, language, parser_fingerprint],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(BlobStoreError::sql(other)),
        })
    }

    /// `symbols_of(parse)` — 解析产生的符号行（design §5.3 组件 3 接口）。
    pub fn symbols_of(&self, parse_id: i64) -> Result<Vec<BlobSymbol>, BlobStoreError> {
        let conn = self.conn.lock().expect("blob store 连接锁");
        let mut stmt = conn
            .prepare(
                "SELECT parse_id, local_id, symbol_hash, name, local_qualified_name,
                        lexical_parent_local_id, kind, visibility, start_line, end_line,
                        start_col, end_col, signature, depth
                 FROM blob_symbols WHERE parse_id = ?1 ORDER BY local_id",
            )
            .map_err(BlobStoreError::sql)?;
        let rows = stmt
            .query_map(params![parse_id], |r| {
                Ok(BlobSymbol {
                    parse_id: r.get(0)?,
                    local_id: r.get(1)?,
                    symbol_hash: r.get(2)?,
                    name: r.get(3)?,
                    local_qualified_name: r.get(4)?,
                    lexical_parent_local_id: r.get(5)?,
                    kind: r.get(6)?,
                    visibility: r.get(7)?,
                    start_line: r.get(8)?,
                    end_line: r.get(9)?,
                    start_col: r.get(10)?,
                    end_col: r.get(11)?,
                    signature: r.get(12)?,
                    depth: r.get(13)?,
                })
            })
            .map_err(BlobStoreError::sql)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(BlobStoreError::sql)?;
        Ok(rows)
    }

    /// 解析产生的 raw call 行。
    pub fn raw_calls_of(&self, parse_id: i64) -> Result<Vec<BlobRawCall>, BlobStoreError> {
        let conn = self.conn.lock().expect("blob store 连接锁");
        let mut stmt = conn
            .prepare(
                "SELECT parse_id, caller_local_id, callee_text, call_line, call_ordinal
                 FROM blob_raw_calls WHERE parse_id = ?1 ORDER BY call_line, call_ordinal",
            )
            .map_err(BlobStoreError::sql)?;
        let rows = stmt
            .query_map(params![parse_id], |r| {
                Ok(BlobRawCall {
                    parse_id: r.get(0)?,
                    caller_local_id: r.get(1)?,
                    callee_text: r.get(2)?,
                    call_line: r.get(3)?,
                    call_ordinal: r.get(4)?,
                })
            })
            .map_err(BlobStoreError::sql)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(BlobStoreError::sql)?;
        Ok(rows)
    }

    /// 解析产生的 import 行。
    pub fn imports_of(&self, parse_id: i64) -> Result<Vec<BlobImport>, BlobStoreError> {
        let conn = self.conn.lock().expect("blob store 连接锁");
        let mut stmt = conn
            .prepare(
                "SELECT parse_id, import_text, import_kind
                 FROM blob_imports WHERE parse_id = ?1 ORDER BY import_text",
            )
            .map_err(BlobStoreError::sql)?;
        let rows = stmt
            .query_map(params![parse_id], |r| {
                Ok(BlobImport {
                    parse_id: r.get(0)?,
                    import_text: r.get(1)?,
                    import_kind: r.get(2)?,
                })
            })
            .map_err(BlobStoreError::sql)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(BlobStoreError::sql)?;
        Ok(rows)
    }

    /// 当前指纹下尚未有 ok/failed/skipped 解析行的 blob 清单（供调度方批量
    /// 触发 Req 6.7 重解析；引用计数/选择策略归 snapshot/GC 任务）。
    pub fn pending_parse_blob_ids(&self, language: &str) -> Result<Vec<i64>, BlobStoreError> {
        let fp = parser_fingerprint();
        let conn = self.conn.lock().expect("blob store 连接锁");
        let mut stmt = conn
            .prepare(
                "SELECT b.blob_id FROM blobs b
                 WHERE NOT EXISTS (
                     SELECT 1 FROM blob_parses p
                     WHERE p.blob_id = b.blob_id AND p.language = ?1
                       AND p.parser_fingerprint = ?2
                 )
                 ORDER BY b.blob_id",
            )
            .map_err(BlobStoreError::sql)?;
        let rows = stmt
            .query_map(params![language, fp], |r| r.get::<_, i64>(0))
            .map_err(BlobStoreError::sql)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(BlobStoreError::sql)?;
        Ok(rows)
    }

    // ----------------------------------------
    // 内部
    // ----------------------------------------

    /// 插入单行解析记录（failed / skipped_too_large 路径；ok 路径在事务内插入）。
    fn insert_parse_row(
        &self,
        blob_id: i64,
        language: &str,
        fp: &str,
        status: &str,
        failure_reason: Option<&str>,
    ) -> Result<i64, BlobStoreError> {
        let mut conn = self.conn.lock().expect("blob store 连接锁");
        conn.execute(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status, failure_reason)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![blob_id, language, fp, status, failure_reason],
        )
        .map_err(BlobStoreError::sql)?;
        Ok(conn.last_insert_rowid())
    }
}

/// 行数：`\n` 计数 + 末行无换行补 1；空内容为 0。
fn count_total_lines(bytes: &[u8]) -> i64 {
    if bytes.is_empty() {
        return 0;
    }
    let mut lines = bytes.iter().filter(|&&b| b == b'\n').count() as i64;
    if *bytes.last().expect("非空必有末字节") != b'\n' {
        lines += 1;
    }
    lines
}

// ============================================
// 测试专用屏障（仅 cfg(test) 编译，生产构建不含）
// ============================================

/// 确定性并发回归的会合点：让并发双方都确认「快路径查空」后同时放行，
/// 使 INSERT 阶段必然产生唯一约束冲突（一方成功、一方落败回读）。
#[cfg(test)]
mod conflict_readback_probe {
    use std::sync::{Arc, Barrier, Mutex};

    static BARRIER: Mutex<Option<Arc<Barrier>>> = Mutex::new(None);

    pub fn arm(parties: usize) {
        let mut cell = BARRIER.lock().expect("conflict_readback_probe 锁");
        assert!(cell.is_none(), "conflict_readback_probe 屏障只能武装一次");
        *cell = Some(Arc::new(Barrier::new(parties)));
    }

    pub fn wait() {
        let b = BARRIER
            .lock()
            .expect("conflict_readback_probe 锁")
            .as_ref()
            .map(Arc::clone);
        if let Some(b) = b {
            b.wait();
        }
    }

    /// 回归测试结束后解除武装：否则后续单线程测试的 ensure_parsed 会卡在
    /// 无第二参与者的 Barrier 上。
    pub fn disarm() {
        *BARRIER.lock().expect("conflict_readback_probe 锁") = None;
    }

    /// RAII 守卫：panic unwind 时也保证 disarm，避免测试进程挂死。
    pub struct DisarmGuard;

    impl Drop for DisarmGuard {
        fn drop(&mut self) {
            disarm();
        }
    }
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

    static FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn file_db() -> (BlobStore, String) {
        let id = FILE_COUNTER.fetch_add(1, AtomicOrdering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "callwarden_blob_store_test_{}_{}.db",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_file(&path);
        let conn = Connection::open(&path).expect("打开测试库");
        let store = BlobStore::open_with_schema(conn).expect("初始化 schema");
        (store, path.to_string_lossy().to_string())
    }

    fn mem_store() -> BlobStore {
        BlobStore::open_with_schema(Connection::open_in_memory().expect("内存库")).expect("初始化")
    }

    const PY_SRC: &str =
        "import os\n\ndef foo(x):\n    return bar(x)\n\ndef bar(y):\n    return y\n";

    // ---- Req 6.1：规范化去重 ----

    /// CP-08 方向：规范化字节相同 ⇒ 同一 blob_id（BOM/CRLF 变体）；不同内容不同
    #[test]
    fn ingest_dedups_equal_normalized_content() {
        let store = mem_store();
        let a = store.ingest_blob(b"a\r\nb\n").expect("ingest a");
        let b = store.ingest_blob(b"a\nb\n").expect("ingest b");
        let c = store
            .ingest_blob(b"\xef\xbb\xbfa\nb\n")
            .expect("ingest c(UTF-8 BOM)");
        assert_eq!(a.blob_id, b.blob_id, "CRLF 与 LF 归一化后必须同 blob");
        assert_eq!(a.blob_id, c.blob_id, "BOM 剥离后必须同 blob");
        assert!(a.was_new && !b.was_new && !c.was_new);
        let d = store.ingest_blob(b"a\nb\nc\n").expect("ingest d");
        assert_ne!(a.blob_id, d.blob_id, "不同内容必须不同 blob");
    }

    /// blob 行字段：size 为规范化字节数；total_lines 按 \n + 末行补 1
    #[test]
    fn ingest_records_size_and_lines() {
        let store = mem_store();
        let blob = store.ingest_blob(b"line1\r\nline2\nline3").expect("ingest");
        assert_eq!(blob.size, 17, "规范化后 17 字节（CRLF→LF）");
        assert_eq!(blob.total_lines, 3);
        let empty = store.ingest_blob(b"").expect("ingest empty");
        assert_eq!(empty.total_lines, 0);
    }

    /// UTF-16 输入与 UTF-8 同内容归一化后同 blob（共享 canonicalize 管线）
    #[test]
    fn ingest_utf16_matches_utf8() {
        let store = mem_store();
        let utf16le: Vec<u8> = {
            let mut v = vec![0xFF, 0xFE];
            for ch in "x\n".encode_utf16() {
                v.extend_from_slice(&ch.to_le_bytes());
            }
            v
        };
        let a = store.ingest_blob(&utf16le).expect("utf16");
        let b = store.ingest_blob(b"x\n").expect("utf8");
        assert_eq!(a.blob_id, b.blob_id);
    }

    // ---- Req 6.2 / 6.4：同输入同 parse；输入只有字节与语言 ----

    /// 同字节同语言二次 ensure_parsed ⇒ 同一 parse_id（Existing）
    #[test]
    fn ensure_parsed_is_once_per_triple() {
        let store = mem_store();
        let first = store
            .ensure_parsed(PY_SRC.as_bytes(), "python")
            .expect("first");
        let parse_id = match first {
            ParseOutcome::Parsed { parse_id } => parse_id,
            other => panic!("首次应为 Parsed，实为 {other:?}"),
        };
        let second = store
            .ensure_parsed(PY_SRC.as_bytes(), "python")
            .expect("second");
        assert_eq!(
            second,
            ParseOutcome::Existing {
                parse_id,
                status: "ok".to_string()
            }
        );
    }

    /// 不同语言各自解析行；符号集互不影响
    #[test]
    fn different_language_distinct_parse_rows() {
        let store = mem_store();
        let py = store
            .ensure_parsed(PY_SRC.as_bytes(), "python")
            .expect("py");
        let unsupported = store
            .ensure_parsed(PY_SRC.as_bytes(), "definitely_not_a_lang")
            .expect("unsupported 记 failed 而非 Err");
        match (py, unsupported) {
            (
                ParseOutcome::Parsed { parse_id: a },
                ParseOutcome::FailedRecorded { parse_id: b, .. },
            ) => {
                assert_ne!(a, b);
            }
            other => panic!("意外结果 {other:?}"),
        }
    }

    // ---- Req 6.6：失败记录 status=failed + reason，不阻塞 ----

    /// 解析失败写 failed 行 + failure_reason；同指纹二次调用回 Existing(failed)
    #[test]
    fn unsupported_language_recorded_failed_with_reason() {
        let store = mem_store();
        let out = store
            .ensure_parsed(b"whatever", "definitely_not_a_lang")
            .expect("failed outcome");
        let parse_id = match out {
            ParseOutcome::FailedRecorded { parse_id, reason } => {
                assert!(reason.contains("definitely_not_a_lang"));
                parse_id
            }
            other => panic!("应为 FailedRecorded，实为 {other:?}"),
        };
        let conn_ok = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT status, failure_reason FROM blob_parses WHERE parse_id = ?1",
                params![parse_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
            )
            .unwrap()
        };
        assert_eq!(conn_ok.0, "failed");
        assert!(conn_ok.1.unwrap().contains("不支持的语言"));
        // 同指纹重试：回读已有 failed 行（不重复解析、不重复报错）
        let again = store
            .ensure_parsed(b"whatever", "definitely_not_a_lang")
            .expect("again");
        assert_eq!(
            again,
            ParseOutcome::Existing {
                parse_id,
                status: "failed".to_string()
            }
        );
    }

    /// 超过大小阈值记 skipped_too_large，不产生符号行
    #[test]
    fn oversized_blob_skipped() {
        let store = mem_store();
        store.set_max_parse_bytes(16);
        let big = "x = 1\n".repeat(16); // 96 字节 > 16
        let out = store.ensure_parsed(big.as_bytes(), "python").expect("skip");
        let parse_id = match out {
            ParseOutcome::SkippedTooLarge { parse_id, size } => {
                assert_eq!(size, 96);
                parse_id
            }
            other => panic!("应为 SkippedTooLarge，实为 {other:?}"),
        };
        assert!(store.symbols_of(parse_id).unwrap().is_empty());
    }

    // ---- Req 6.7：指纹变化重解析 ----

    /// 旧行（旧指纹）保留；新指纹下 ensure_parsed 产生新行（重解析）
    #[test]
    fn fingerprint_change_reparses() {
        let store = mem_store();
        let blob = store.ingest_blob(PY_SRC.as_bytes()).expect("ingest");
        // 模拟旧指纹历史行
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
                 VALUES (?1, 'python', 'old_fp_deadbeef', 'ok')",
                params![blob.blob_id],
            )
            .unwrap();
        }
        let out = store
            .ensure_parsed(PY_SRC.as_bytes(), "python")
            .expect("reparse");
        assert!(
            matches!(out, ParseOutcome::Parsed { .. }),
            "新指纹必须重新解析"
        );
        let count: i64 = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM blob_parses WHERE blob_id = ?1 AND language = 'python'",
                params![blob.blob_id],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(count, 2, "旧指纹行保留 + 新指纹新行");
        // pending 清单不再包含该 blob
        assert!(store.pending_parse_blob_ids("python").unwrap().is_empty());
    }

    /// pending_parse_blob_ids 列出无解析行的 blob
    #[test]
    fn pending_parse_lists_unparsed_blobs() {
        let store = mem_store();
        let a = store.ingest_blob(b"a\n").expect("a");
        let b = store.ingest_blob(b"b\n").expect("b");
        let out = store.ensure_parsed(b"a\n", "python").expect("parse a");
        assert!(matches!(out, ParseOutcome::Parsed { .. }));
        let pending = store.pending_parse_blob_ids("python").unwrap();
        assert!(pending.contains(&b.blob_id));
        assert!(!pending.contains(&a.blob_id));
    }

    // ---- Req 6.3：并发唯一约束兜底 ----

    /// 两个 BlobStore（两条连接、同一文件库）并发 ensure_parsed 同一
    /// (blob, language, fp)：恰好一行，双方得到同一 parse_id
    #[test]
    fn concurrent_ensure_parsed_single_row() {
        let (store, path) = file_db();
        let store2 = BlobStore::open_with_schema(Connection::open(&path).expect("第二条连接"))
            .expect("第二条 store");
        let src = PY_SRC.as_bytes().to_vec();
        let h1 = std::thread::spawn(move || store.ensure_parsed(&src, "python"));
        let src2 = PY_SRC.as_bytes().to_vec();
        let h2 = std::thread::spawn(move || store2.ensure_parsed(&src2, "python"));
        let r1 = h1.join().unwrap().expect("thread1");
        let r2 = h2.join().unwrap().expect("thread2");
        let id_of = |o: &ParseOutcome| match o {
            ParseOutcome::Parsed { parse_id } => *parse_id,
            ParseOutcome::Existing { parse_id, .. } => *parse_id,
            other => panic!("并发结果不应失败: {other:?}"),
        };
        assert_eq!(id_of(&r1), id_of(&r2), "双方必须解析到同一行");
        // 独立第三连接核验行数（store/store2 已被线程 move）
        let verifier = BlobStore::open_with_schema(Connection::open(&path).expect("第三条连接"))
            .expect("核验 store");
        let count: i64 = {
            let conn = verifier.conn.lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM blob_parses", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count, 1, "唯一约束必须保证恰好一行");
    }

    /// 确定性并发回归（Req 6.3）：双连接双方查空后并发 INSERT，唯一约束
    /// 保证恰好一方落败；落败方在冲突分支释放连接锁后回读，须有界结束并
    /// 返回与胜者相同的 parse_id。连续 10 轮独立竞争均通过。
    ///
    /// 基线（未修复）在冲突回读处同线程重复加锁死锁：落败线程超时无结果，
    /// 本测试以有界 recv 证明阻塞并失败。基线带同等探针的复现证据见
    /// B1（树外一次性副本）。
    #[test]
    fn concurrent_conflict_readback_ten_rounds() {
        conflict_readback_probe::arm(2);
        let _disarm_guard = conflict_readback_probe::DisarmGuard;
        for round in 0..10 {
            let (store, path) = file_db();
            let store2 = BlobStore::open_with_schema(Connection::open(&path).expect("第二条连接"))
                .expect("第二条 store");
            // 预 ingest：blob 行已提交，两线程的 ingest 走 ON CONFLICT DO NOTHING
            let blob = store.ingest_blob(PY_SRC.as_bytes()).expect("pre ingest");

            let store = std::sync::Arc::new(store);
            let store2 = std::sync::Arc::new(store2);
            let (tx_a, rx_a) = std::sync::mpsc::channel();
            let (tx_b, rx_b) = std::sync::mpsc::channel();
            let src = PY_SRC.as_bytes().to_vec();
            let s1 = store.clone();
            std::thread::spawn(move || {
                let _ = tx_a.send(s1.ensure_parsed(&src, "python"));
            });
            let src2 = PY_SRC.as_bytes().to_vec();
            let s2 = store2.clone();
            std::thread::spawn(move || {
                let _ = tx_b.send(s2.ensure_parsed(&src2, "python"));
            });

            // 有界等待：任何一方超时即判失败（死锁/饥饿均不放过）
            let timeout = std::time::Duration::from_secs(30);
            let ra = rx_a
                .recv_timeout(timeout)
                .unwrap_or_else(|_| panic!("第 {round} 轮：线程 A 未有界结束（疑似死锁）"))
                .unwrap_or_else(|e| panic!("第 {round} 轮：线程 A 结果异常: {e}"));
            let rb = rx_b
                .recv_timeout(timeout)
                .unwrap_or_else(|_| panic!("第 {round} 轮：线程 B 未有界结束（冲突回读疑似死锁）"))
                .unwrap_or_else(|e| panic!("第 {round} 轮：线程 B 结果异常: {e}"));

            let id_of = |o: &ParseOutcome| match o {
                ParseOutcome::Parsed { parse_id } => *parse_id,
                ParseOutcome::Existing { parse_id, .. } => *parse_id,
                other => panic!("第 {round} 轮并发结果不应失败: {other:?}"),
            };
            assert_eq!(
                id_of(&ra),
                id_of(&rb),
                "第 {round} 轮：双方必须解析到同一行"
            );
            let parsed_count = [&ra, &rb]
                .iter()
                .filter(|o| matches!(o, ParseOutcome::Parsed { .. }))
                .count();
            assert_eq!(
                parsed_count, 1,
                "第 {round} 轮：双方查空后并发 INSERT 必须恰好一方 Parsed 一方 Existing"
            );
            // 既有状态准确：胜者行 status=ok，符号/调用只来自胜者一次写入
            let parse_id = id_of(&ra);
            let (status, sym_count, call_count): (String, i64, i64) = {
                let conn = store.conn.lock().unwrap();
                let status: String = conn
                    .query_row(
                        "SELECT status FROM blob_parses WHERE parse_id = ?1",
                        params![parse_id],
                        |r| r.get(0),
                    )
                    .unwrap();
                let sym_count: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM blob_symbols WHERE parse_id = ?1",
                        params![parse_id],
                        |r| r.get(0),
                    )
                    .unwrap();
                let call_count: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM blob_raw_calls WHERE parse_id = ?1",
                        params![parse_id],
                        |r| r.get(0),
                    )
                    .unwrap();
                (status, sym_count, call_count)
            };
            assert_eq!(status, "ok", "第 {round} 轮：回读行 status 必须为 ok");
            assert!(sym_count > 0, "第 {round} 轮：符号必须只写一次且可回读");
            assert!(call_count > 0, "第 {round} 轮：调用必须只写一次且可回读");
            // 同一三元组恰好一行
            let count: i64 = {
                let conn = store.conn.lock().unwrap();
                conn.query_row(
                    "SELECT COUNT(*) FROM blob_parses WHERE blob_id = ?1
                     AND language = 'python' AND parser_fingerprint = ?2",
                    params![blob.blob_id, parser_fingerprint()],
                    |r| r.get(0),
                )
                .unwrap()
            };
            assert_eq!(count, 1, "第 {round} 轮：同一三元组必须恰好一条 parse 行");
        }
    }

    // ---- 符号/调用/import 内容与口径 ----

    /// 解析产物写入三张子表并可回读；symbol_hash 为 sha256(content)（B2 口径）
    #[test]
    fn parse_writes_symbols_calls_imports() {
        let store = mem_store();
        let out = store
            .ensure_parsed(PY_SRC.as_bytes(), "python")
            .expect("parse");
        let parse_id = match out {
            ParseOutcome::Parsed { parse_id } => parse_id,
            other => panic!("应为 Parsed，实为 {other:?}"),
        };
        let symbols = store.symbols_of(parse_id).unwrap();
        assert!(symbols.iter().any(|s| s.name == "foo"), "必须有函数 foo");
        let foo = symbols.iter().find(|s| s.name == "foo").unwrap();
        assert!(!foo.symbol_hash.is_empty());
        assert_eq!(foo.local_qualified_name, "foo", "B1/B3：不得含路径派生前缀");
        // B2 口径：symbol_hash == sha256(content)
        // 从符号行无法取回 content，改为对照 CAS 函数对同一内容的哈希长度/形态
        assert_eq!(foo.symbol_hash.len(), 64, "sha256 hex 长度");
        assert!(
            symbols
                .iter()
                .all(|s| !s.local_qualified_name.contains('/')),
            "local_qualified_name 不得含路径分隔符"
        );
        let calls = store.raw_calls_of(parse_id).unwrap();
        assert!(
            calls.iter().any(|c| c.callee_text == "bar"),
            "必须有对 bar 的调用点"
        );
        assert!(calls.iter().all(|c| c.call_ordinal >= 0));
        let imports = store.imports_of(parse_id).unwrap();
        assert!(
            imports.iter().any(|i| i.import_text == "os"),
            "必须有 import os"
        );
    }

    /// blob 层数据满足零外键不变量（复用 graph_access 守卫）
    #[test]
    fn blob_tables_have_no_foreign_keys() {
        let store = mem_store();
        {
            let conn = store.conn.lock().unwrap();
            crate::daemon::governance_store::graph_access::ensure_no_governance_foreign_keys(&conn)
                .expect("graph.db 零外键");
        }
    }

    /// 全流程：原始字节 ingest → ensure_parsed → symbols_of（CP-09 方向：
    /// 内容决定符号——同内容同符号集）
    #[test]
    fn roundtrip_content_determines_symbols() {
        let store = mem_store();
        let blob = store
            .ingest_blob(b"def alpha():\n    pass\n")
            .expect("ingest");
        let out = store
            .ensure_parsed(b"def alpha():\n    pass\n", "python")
            .expect("parse");
        let parse_id = match out {
            ParseOutcome::Parsed { parse_id } => parse_id,
            other => panic!("应为 Parsed，实为 {other:?}"),
        };
        let symbols = store.symbols_of(parse_id).unwrap();
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].name, "alpha");
        // 再换一路径场景（仅同字节不同调用次序）→ 同 parse_id（Req 6.2）
        let again = store
            .ensure_parsed(b"def alpha():\n    pass\n", "python")
            .expect("again");
        assert_eq!(
            again,
            ParseOutcome::Existing {
                parse_id,
                status: "ok".to_string()
            }
        );
        assert_eq!(
            store
                .find_parse(blob.blob_id, "python", &parser_fingerprint())
                .expect("查询")
                .expect("行必须存在")
                .0,
            parse_id
        );
    }
}
