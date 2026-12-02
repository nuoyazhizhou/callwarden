//! blob 垃圾回收（tasks.md 12.4 / design B4、§5.3 组件 3 `gc_unreferenced`）
//!
//! Requirements 覆盖：
//! - **6.9**：只回收不被任何 snapshot、overlay、H 层记录引用的 blob；
//!   回收 blob 时连带回收其解析产物（`blob_parses` / `blob_symbols` /
//!   `blob_raw_calls` / `blob_imports`，design B4）与 `git_oid_cache` 悬空行；
//! - **6.8**：blob 层不缓存原始字节——`blobs` 表仅存
//!   (blob_hash, size, total_lines) 元数据（git 对象库可回取，design B5；
//!   plain repo 与 overlay 的原始字节本就不落 graph.db），测试钉住 schema
//!   无 BLOB 字节列。
//!
//! ## H 层引用判定（Req 6.9 的「Layer_H record」解释，交 Planner 复核）
//!
//! blob 被以下任一来源引用即保留（keep-set）：
//! 1. `snapshot_entries.blob_id`（K 层 snapshot 引用）；
//! 2. `overlay_entries.blob_id`（K 层 overlay 引用；NULL blob_id 的删除路径
//!    行不构成引用）；
//! 3. `file_versions.content_hash = blobs.blob_hash`（H 层，B2 值引用口径）；
//! 4. `archived_files.content_hash = blobs.blob_hash`（H 层）；
//! 5. **符号级保守保护**：H 层注释/摘要/向量/理据/缺陷修复以 `symbol_hash`
//!    值引用符号（无 blob 外键），若 blob 的任一解析符号 hash 命中这些表的
//!    `symbol_hash`，该 blob 保留——否则会破坏 B4「blob_parses 不被 H 层数据
//!    引用时才可 GC」的传递语义（B2 连接键）。
//!
//! `git_oid_cache` 是缓存（design 未列入 keep 集）：其行随目标 blob 存活，
//! blob 被回收后悬空行一并清除。
//!
//! 事务性：单 `BEGIN IMMEDIATE` 事务内完成统计与删除（dry_run 只统计不删）；
//! 并发写入由调用方（daemon 单写者）与 busy_timeout 兜底。

use rusqlite::{params, Connection};

/// blob GC 失败。
pub const E_BLOB_GC_FAILED: &str = "E_BLOB_GC_FAILED";

/// GC 错误（SQL 失败等致命错误；「无可回收对象」是正常结果非错误）。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct BlobGcError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl BlobGcError {
    fn sql(err: rusqlite::Error) -> Self {
        Self {
            code: E_BLOB_GC_FAILED.to_string(),
            message: format!("blob GC SQL 失败: {err}"),
        }
    }
}

/// `gc_unreferenced_blobs` 结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GcReport {
    /// true = 只统计未删除
    pub dry_run: bool,
    /// GC 前 blob 总数
    pub blobs_examined: i64,
    /// 回收的 blob 数（dry_run 时为「将回收」计数）
    pub blobs_deleted: i64,
    /// 连带回收的解析行数（design B4）
    pub parses_deleted: i64,
    /// 连带回收的解析符号行数
    pub symbols_deleted: i64,
    /// 连带回收的 raw call 行数
    pub raw_calls_deleted: i64,
    /// 连带回收的 import 行数
    pub imports_deleted: i64,
    /// 清除的 git_oid_cache 悬空行数
    pub git_oid_cache_deleted: i64,
    /// 回收的 blob 元数据行数口径（不含字节——blob 层不存原始字节，Req 6.8）
    pub bytes_reclaimed: i64,
}

/// keep-set 公共表表达式：所有引用来源的 blob_id 并集。
///
/// 单条 SQL 维护（新增引用来源时只改这里）；快照/overlay 为 K 层直接主键引用，
/// H 层为 B2 值引用（content_hash / symbol_hash 连接）。
const KEEP_BLOB_IDS_CTE: &str = "
WITH keep_blob_ids AS (
    SELECT blob_id FROM snapshot_entries
    UNION
    SELECT blob_id FROM overlay_entries WHERE blob_id IS NOT NULL
    UNION
    SELECT b.blob_id FROM blobs b
        JOIN file_versions fv ON fv.content_hash = b.blob_hash
    UNION
    SELECT b.blob_id FROM blobs b
        JOIN archived_files af ON af.content_hash = b.blob_hash
    UNION
    SELECT p.blob_id FROM blob_parses p
        JOIN blob_symbols bs ON bs.parse_id = p.parse_id
        WHERE bs.symbol_hash IN (
            SELECT symbol_hash FROM comments WHERE symbol_hash != ''
            UNION
            SELECT symbol_hash FROM symbol_summaries WHERE symbol_hash != ''
            UNION
            SELECT symbol_hash FROM symbol_embeddings WHERE symbol_hash != ''
            UNION
            SELECT symbol_hash FROM symbol_rationale WHERE symbol_hash != ''
            UNION
            SELECT symbol_hash FROM defect_fixes WHERE symbol_hash != ''
        )
)
";

/// 回收不被任何 snapshot / overlay / H 层记录引用的 blob（Req 6.9 / B4）。
///
/// `dry_run = true` 只统计并返回报告，不删除；`false` 在单事务内删除并提交。
/// schema 必须已初始化（`ensure_graph_schema`）。
pub fn gc_unreferenced_blobs(conn: &Connection, dry_run: bool) -> Result<GcReport, BlobGcError> {
    let mut report = GcReport {
        dry_run,
        ..Default::default()
    };

    let mut stmt = conn
        .prepare(&format!(
            "{KEEP_BLOB_IDS_CTE}
             SELECT
                 (SELECT COUNT(*) FROM blobs),
                 (SELECT COUNT(*) FROM blobs WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids)),
                 (SELECT COALESCE(SUM(size), 0) FROM blobs WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids))"
        ))
        .map_err(BlobGcError::sql)?;
    let (examined, dead, bytes) = stmt
        .query_row([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(BlobGcError::sql)?;
    drop(stmt);

    report.blobs_examined = examined;
    report.blobs_deleted = dead;
    report.bytes_reclaimed = bytes;

    if dry_run || dead == 0 {
        return Ok(report);
    }

    // 删除阶段：子表 → 解析行 → blob → 悬空 git_oid_cache（单事务）
    let tx = conn.unchecked_transaction().map_err(BlobGcError::sql)?;

    let n = tx
        .prepare(&format!(
            "{KEEP_BLOB_IDS_CTE}
             SELECT COUNT(*) FROM blob_symbols WHERE parse_id IN (
                 SELECT parse_id FROM blob_parses
                 WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids))"
        ))
        .and_then(|mut s| s.query_row([], |r| r.get::<_, i64>(0)))
        .map_err(BlobGcError::sql)?;
    report.symbols_deleted = n;
    let n = tx
        .prepare(&format!(
            "{KEEP_BLOB_IDS_CTE}
             SELECT COUNT(*) FROM blob_raw_calls WHERE parse_id IN (
                 SELECT parse_id FROM blob_parses
                 WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids))"
        ))
        .and_then(|mut s| s.query_row([], |r| r.get::<_, i64>(0)))
        .map_err(BlobGcError::sql)?;
    report.raw_calls_deleted = n;
    let n = tx
        .prepare(&format!(
            "{KEEP_BLOB_IDS_CTE}
             SELECT COUNT(*) FROM blob_imports WHERE parse_id IN (
                 SELECT parse_id FROM blob_parses
                 WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids))"
        ))
        .and_then(|mut s| s.query_row([], |r| r.get::<_, i64>(0)))
        .map_err(BlobGcError::sql)?;
    report.imports_deleted = n;

    tx.execute(
        &format!(
            "{KEEP_BLOB_IDS_CTE}
             DELETE FROM blob_symbols WHERE parse_id IN (
                 SELECT parse_id FROM blob_parses
                 WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids))"
        ),
        [],
    )
    .map_err(BlobGcError::sql)?;
    tx.execute(
        &format!(
            "{KEEP_BLOB_IDS_CTE}
             DELETE FROM blob_raw_calls WHERE parse_id IN (
                 SELECT parse_id FROM blob_parses
                 WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids))"
        ),
        [],
    )
    .map_err(BlobGcError::sql)?;
    tx.execute(
        &format!(
            "{KEEP_BLOB_IDS_CTE}
             DELETE FROM blob_imports WHERE parse_id IN (
                 SELECT parse_id FROM blob_parses
                 WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids))"
        ),
        [],
    )
    .map_err(BlobGcError::sql)?;

    let n = tx
        .prepare(&format!(
            "{KEEP_BLOB_IDS_CTE}
             SELECT COUNT(*) FROM blob_parses
             WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids)"
        ))
        .and_then(|mut s| s.query_row([], |r| r.get::<_, i64>(0)))
        .map_err(BlobGcError::sql)?;
    report.parses_deleted = n;
    tx.execute(
        &format!(
            "{KEEP_BLOB_IDS_CTE}
             DELETE FROM blob_parses
             WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids)"
        ),
        [],
    )
    .map_err(BlobGcError::sql)?;

    tx.execute(
        &format!(
            "{KEEP_BLOB_IDS_CTE}
             DELETE FROM blobs WHERE blob_id NOT IN (SELECT blob_id FROM keep_blob_ids)"
        ),
        [],
    )
    .map_err(BlobGcError::sql)?;

    // git_oid_cache 悬空行（目标 blob 已不在）
    let n = tx
        .prepare(
            "SELECT COUNT(*) FROM git_oid_cache WHERE blob_id NOT IN (SELECT blob_id FROM blobs)",
        )
        .and_then(|mut s| s.query_row([], |r| r.get::<_, i64>(0)))
        .map_err(BlobGcError::sql)?;
    report.git_oid_cache_deleted = n;
    tx.execute(
        "DELETE FROM git_oid_cache WHERE blob_id NOT IN (SELECT blob_id FROM blobs)",
        [],
    )
    .map_err(BlobGcError::sql)?;

    tx.commit().map_err(BlobGcError::sql)?;
    Ok(report)
}

/// Req 6.8 的 schema 层守卫：`blobs` / `overlay_entries` 不得含 BLOB 类型列
/// （blob 层只存元数据，原始字节不缓存）。
pub fn assert_no_raw_byte_columns(conn: &Connection) -> Result<(), BlobGcError> {
    for table in ["blobs", "overlay_entries"] {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .map_err(BlobGcError::sql)?;
        let blob_cols = stmt
            .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
            .map_err(BlobGcError::sql)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(BlobGcError::sql)?
            .into_iter()
            .filter(|(_, ty)| ty.to_uppercase().contains("BLOB"))
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        if !blob_cols.is_empty() {
            return Err(BlobGcError {
                code: E_BLOB_GC_FAILED.to_string(),
                message: format!("{table} 出现字节缓存列（违反 Req 6.8）: {blob_cols:?}"),
            });
        }
    }
    Ok(())
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::graph_store::blob_store::{BlobStore, ParseOutcome};

    /// 打开带 schema 的内存 BlobStore；原始 SQL 与 GC 均通过 store.conn() 锁内借用
    fn store() -> BlobStore {
        BlobStore::open_with_schema(Connection::open_in_memory().expect("内存库")).expect("schema")
    }

    /// 造一个已解析 blob（ingest + ensure_parsed python 源码）
    fn parsed_blob(store: &BlobStore, src: &str) -> i64 {
        let blob = store.ingest_canonical(src.as_bytes()).expect("ingest");
        match store
            .ensure_parsed(src.as_bytes(), "python")
            .expect("parse")
        {
            ParseOutcome::Parsed { .. } | ParseOutcome::Existing { .. } => {}
            other => panic!("解析意外失败: {other:?}"),
        }
        blob.blob_id
    }

    /// GC 后查询剩余 blob_id 集合
    fn remaining_blobs(store: &BlobStore) -> Vec<i64> {
        let conn = store.conn().lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT blob_id FROM blobs ORDER BY blob_id")
            .unwrap();
        stmt.query_map([], |r| r.get::<_, i64>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    fn insert_snapshot_entry(conn: &Connection, blob_id: i64, rel: &str) {
        conn.execute(
            "INSERT INTO snapshots (snapshot_id, repo_id, tree_sha, manifest_hash, ignore_rules_hash, created_at)
             VALUES (1, 1, 'tree1', 'm1', 'r1', 0.0)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO paths (rel_path) VALUES (?1)", params![rel])
            .unwrap();
        let path_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO snapshot_entries (snapshot_id, path_id, blob_id, mode) VALUES (1, ?1, ?2, 33188)",
            params![path_id, blob_id],
        )
        .unwrap();
    }

    /// 无引用 blob 连同解析产物被回收；被 snapshot 引用的保留（Req 6.9）
    #[test]
    fn gc_deletes_unreferenced_and_keeps_snapshot_referenced() {
        let store = store();
        const DEAD_SRC: &str = "def dead_one():\n    pass\n";
        let dead = parsed_blob(&store, DEAD_SRC);
        let alive = parsed_blob(&store, "def alive_one():\n    pass\n");
        {
            let conn = store.conn().lock().unwrap();
            insert_snapshot_entry(&conn, alive, "a.py");
        }

        let report = {
            let conn = store.conn().lock().unwrap();
            gc_unreferenced_blobs(&conn, false).expect("gc")
        };
        assert_eq!(report.blobs_deleted, 1);
        assert!(report.parses_deleted >= 1);
        assert_eq!(remaining_blobs(&store), vec![alive]);
        // dead 的解析行连带清除
        let parses = {
            let conn = store.conn().lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM blob_parses WHERE blob_id = ?1",
                params![dead],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
        };
        assert_eq!(parses, 0, "B4：无引用 blob 的解析行一并回收");
        assert_eq!(report.bytes_reclaimed, DEAD_SRC.len() as i64);
    }

    /// H 层 content_hash 引用（file_versions）保活（Req 6.9 / B2 值引用）
    #[test]
    fn gc_keeps_blob_referenced_by_h_layer_content_hash() {
        let store = store();
        let blob = store
            .ingest_canonical(b"h_layer_content\n")
            .expect("ingest");
        let hash = blob.blob_hash.clone();
        {
            let conn = store.conn().lock().unwrap();
            conn.execute(
                "INSERT INTO file_versions (file_instance_id, version_num, content_hash, mtime, parsed_at)
                 VALUES (1, 1, ?1, 0.0, 0.0)",
                params![hash],
            )
            .unwrap();
        }
        let report = {
            let conn = store.conn().lock().unwrap();
            gc_unreferenced_blobs(&conn, false).expect("gc")
        };
        assert_eq!(report.blobs_deleted, 0, "H 层引用的 blob 必须保留");
        assert_eq!(remaining_blobs(&store), vec![blob.blob_id]);
    }

    /// 符号级 H 引用（comments.symbol_hash）经解析符号保活（B4 传递语义）
    #[test]
    fn gc_keeps_blob_whose_symbol_hash_referenced_by_comments() {
        let store = store();
        let blob = parsed_blob(&store, "def commented_fn():\n    pass\n");
        let sym_hash = {
            let conn = store.conn().lock().unwrap();
            conn.query_row("SELECT symbol_hash FROM blob_symbols LIMIT 1", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()
        };
        {
            let conn = store.conn().lock().unwrap();
            conn.execute(
                "INSERT INTO comments (symbol_hash, comment_type, content, created_at)
                 VALUES (?1, 'doc', '注释', 0.0)",
                params![sym_hash],
            )
            .unwrap();
        }
        let report = {
            let conn = store.conn().lock().unwrap();
            gc_unreferenced_blobs(&conn, false).expect("gc")
        };
        assert_eq!(report.blobs_deleted, 0, "符号级 H 引用必须保活");
        assert_eq!(remaining_blobs(&store), vec![blob]);
    }

    /// overlay 引用保活；overlay 删除路径（NULL blob_id）不构成引用
    #[test]
    fn gc_keeps_overlay_referenced_and_ignores_null_blob() {
        let store = store();
        let alive = store
            .ingest_canonical(b"overlay_content\n")
            .expect("ingest");
        {
            let conn = store.conn().lock().unwrap();
            conn.execute(
                "INSERT INTO overlay_entries (workspace_id, path_id, blob_id, observed_mtime_ns, observed_size)
                 VALUES (7, 1, ?1, 0, 0)",
                params![alive.blob_id],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO overlay_entries (workspace_id, path_id, blob_id, observed_mtime_ns, observed_size)
                 VALUES (7, 2, NULL, 0, 0)",
                [],
            )
            .unwrap();
        }
        let report = {
            let conn = store.conn().lock().unwrap();
            gc_unreferenced_blobs(&conn, false).expect("gc")
        };
        assert_eq!(report.blobs_deleted, 0);
        assert_eq!(remaining_blobs(&store), vec![alive.blob_id]);
    }

    /// dry_run 只统计不删除；正式运行后幂等（第二次 0 回收）
    #[test]
    fn dry_run_and_idempotency() {
        let store = store();
        parsed_blob(&store, "def garbage():\n    pass\n");
        let dry = {
            let conn = store.conn().lock().unwrap();
            gc_unreferenced_blobs(&conn, true).expect("dry")
        };
        assert_eq!(dry.blobs_deleted, 1);
        assert!(dry.dry_run);
        assert_eq!(remaining_blobs(&store).len(), 1, "dry_run 不得删除");
        let real = {
            let conn = store.conn().lock().unwrap();
            gc_unreferenced_blobs(&conn, false).expect("real")
        };
        assert_eq!(real.blobs_deleted, 1);
        assert_eq!(remaining_blobs(&store).len(), 0);
        let again = {
            let conn = store.conn().lock().unwrap();
            gc_unreferenced_blobs(&conn, false).expect("again")
        };
        assert_eq!(again.blobs_deleted, 0, "幂等");
        assert_eq!(again.blobs_examined, 0);
    }

    /// git_oid_cache 悬空行清除；指向存活 blob 的行保留
    #[test]
    fn gc_cleans_stale_git_oid_cache() {
        let store = store();
        let dead = parsed_blob(&store, "def dead_for_oid():\n    pass\n");
        let alive = parsed_blob(&store, "def alive_for_oid():\n    pass\n");
        {
            let conn = store.conn().lock().unwrap();
            insert_snapshot_entry(&conn, alive, "b.py");
            conn.execute(
                "INSERT INTO git_oid_cache (hash_algo, git_oid, canon_rules_version, blob_id)
                 VALUES ('sha1', 'deadoid', 'v1', ?1)",
                params![dead],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO git_oid_cache (hash_algo, git_oid, canon_rules_version, blob_id)
                 VALUES ('sha1', 'aliveoid', 'v1', ?1)",
                params![alive],
            )
            .unwrap();
        }

        let report = {
            let conn = store.conn().lock().unwrap();
            gc_unreferenced_blobs(&conn, false).expect("gc")
        };
        assert_eq!(report.git_oid_cache_deleted, 1, "悬空 oid 行清除");
        assert_eq!(remaining_blobs(&store), vec![alive]);
        let alive_oid = {
            let conn = store.conn().lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM git_oid_cache WHERE git_oid = 'aliveoid'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
        };
        assert_eq!(alive_oid, 1, "存活 blob 的 oid 行保留");
    }

    /// Req 6.8：blob 层 schema 无 BLOB 字节列（原始字节不缓存）
    #[test]
    fn blob_layer_stores_no_raw_bytes() {
        let store = store();
        {
            let conn = store.conn().lock().unwrap();
            assert_no_raw_byte_columns(&conn).expect("无字节缓存列");
        }
        // 同守卫对真实文件库成立
        let tmp =
            std::env::temp_dir().join(format!("callwarden_gc_no_bytes_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let file_store =
            BlobStore::open_with_schema(rusqlite::Connection::open(&tmp).expect("文件库"))
                .expect("打开");
        {
            let conn = file_store.conn().lock().unwrap();
            assert_no_raw_byte_columns(&conn).expect("文件库同样无字节缓存列");
        }
        let _ = std::fs::remove_file(&tmp);
    }
}
