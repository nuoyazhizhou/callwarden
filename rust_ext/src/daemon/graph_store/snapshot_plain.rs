//! plain 仓库 snapshot（tasks.md 13.2 / design §6.2、Req 7.9）。
//!
//! plain repo 没有 git tree：文件系统扫描生成清单，清单哈希直接作为
//! `tree_sha`（Req 7.9），满足 `(repo_id, tree_sha, ignore_rules_hash)`
//! 唯一性与复用语义（Req 7.1 的 plain 侧对应物）。
//!
//! manifest_hash 口径与 git snapshot（[super::snapshot_git] 披露 1）一致：
//! 按 rel_path 排序的 `path\0blob_hash\0mode\n` 序列 sha256，因此未来
//! overlay/视图层可以用同一口径比较两种来源的清单。
//!
//! 流程：
//! 1. 递归扫描 root（symlink 跳过；应用 `IgnoreRules` + 语言过滤，rel path
//!    统一 `/` 分隔，与 git `ls-tree` 口径一致）
//! 2. 读文件 → `canonicalize_bytes` → `ingest_canonical` → blob_id →
//!    `ensure_parsed`（同步；失败记录不阻塞快照，Req 6.6）
//! 3. manifest_hash → 作为 tree_sha → `(repo_id, tree_sha, rules_hash)`
//!    命中即复用（Req 7.9：清单哈希作 tree_sha）
//! 4. 事务插入 snapshots（`commit_sha` 为 NULL）/paths/snapshot_entries；
//!    并发构建同一清单时 UNIQUE 撞约束回读复用
//!
//! U-08：plain blob 的原始字节不缓存——本模块读文件后立即规范化入库，
//! 字节即弃；`blobs` 表只存哈希行，解析输入直接来自刚读的规范化字节。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};

use super::blob_store::{BlobStore, ParseOutcome};
use super::snapshot_git::{
    load_blob_hashes, manifest_hash_of, query_snapshot_by_tree, SnapshotBuild,
};
use crate::canonicalize::canonicalize_bytes;
use crate::daemon::ignore_rules::IgnoreRules;
use crate::daemon::replicator::detect_language_from_path;

// ============================================
// 错误
// ============================================

/// plain snapshot 操作失败。
pub const E_SNAPSHOT_PLAIN_FAILED: &str = "E_SNAPSHOT_PLAIN_FAILED";

/// plain snapshot 错误（SQL 失败 / IO 失败等致命错误；解析失败不是错误）。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct SnapshotPlainError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

fn plain_err(message: impl Into<String>) -> SnapshotPlainError {
    SnapshotPlainError {
        code: E_SNAPSHOT_PLAIN_FAILED.to_string(),
        message: message.into(),
    }
}

fn store_err(e: rusqlite::Error) -> SnapshotPlainError {
    SnapshotPlainError {
        code: E_SNAPSHOT_PLAIN_FAILED.to_string(),
        message: format!("plain snapshot SQL 失败: {e}"),
    }
}

// ============================================
// 入口
// ============================================

/// plain 仓库单条待入库条目。
struct PlainEntry {
    path: String,
    blob_id: i64,
}

/// 构建 plain repo 的 snapshot（Req 7.9）。
///
/// 每次调用都会重新扫描并读取全部文件（plain 侧没有 git tree 可作内容
/// 指纹，清单哈希本身内容敏感）；重复内容经由 blob 去重，增量成本为
/// 读文件 + 规范化 + sha256。
pub fn build_plain_snapshot(
    store: &BlobStore,
    root: &Path,
    repo_id: i64,
    rules: &IgnoreRules,
) -> Result<SnapshotBuild, SnapshotPlainError> {
    if !root.is_dir() {
        return Err(plain_err(format!(
            "plain repo root 不是目录: {}",
            root.display()
        )));
    }

    // 1. 扫描：symlink 跳过 + ignore + 语言过滤
    let rels = scan_files(root, rules)?;

    // 2. 读文件 → 规范化入库 → 解析（同步，失败记录不阻塞）
    let mut entries: Vec<PlainEntry> = Vec::with_capacity(rels.len());
    let mut parses_new: usize = 0;
    for rel in &rels {
        let raw = fs::read(root.join(rel))
            .map_err(|e| plain_err(format!("读文件 {rel} 失败: {e}")))?;
        let canon = canonicalize_bytes(&raw)
            .map_err(|e| plain_err(format!("规范化 {rel} 失败: {e}")))?;
        let ingested = store
            .ingest_canonical(&canon.canonical_bytes)
            .map_err(|e| SnapshotPlainError { code: e.code, message: e.message })?;
        let language = detect_language_from_path(rel);
        if let ParseOutcome::Parsed { .. } = store
            .ensure_parsed(&canon.canonical_bytes, &language)
            .map_err(|e| SnapshotPlainError { code: e.code, message: e.message })?
        {
            parses_new += 1;
        }
        entries.push(PlainEntry {
            path: rel.clone(),
            blob_id: ingested.blob_id,
        });
    }

    // 3. manifest_hash → tree_sha（Req 7.9）
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let blob_ids: Vec<i64> = {
        let mut ids: Vec<i64> = entries.iter().map(|b| b.blob_id).collect();
        ids.dedup();
        ids
    };
    let blob_hash_by_id = load_blob_hashes(store, &blob_ids)
        .map_err(|e| SnapshotPlainError { code: e.code, message: e.message })?;
    let manifest_hash = {
        let mut triples: Vec<(String, String, String)> = Vec::with_capacity(entries.len());
        for b in &entries {
            let blob_hash = blob_hash_by_id
                .get(&b.blob_id)
                .ok_or_else(|| plain_err(format!("blob 行缺失: {}", b.blob_id)))?;
            triples.push((b.path.clone(), blob_hash.clone(), "100644".to_string()));
        }
        manifest_hash_of(&triples)
    };
    let tree_sha = manifest_hash.clone();

    // 4. 复用检查 + 事务插入（UNIQUE 撞约束回读复用；commit_sha 为 NULL）
    let created_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let mut inserted = false;
    let (snapshot_id, manifest_hash) = {
        let mut conn = store.conn().lock().expect("blob store 连接锁");
        // 先查复用（Req 7.9）
        if let Some((snapshot_id, manifest_hash)) =
            query_snapshot_by_tree(&conn, repo_id, &tree_sha, rules.ignore_rules_hash())
                .map_err(|e| SnapshotPlainError { code: e.code, message: e.message })?
        {
            return Ok(SnapshotBuild {
                snapshot_id,
                tree_sha,
                manifest_hash,
                entry_count: 0,
                blobs_ingested: 0,
                git_oid_cache_hits: 0,
                parses_new: 0,
                reused: true,
            });
        }
        conn.execute_batch("BEGIN IMMEDIATE")
            .map_err(store_err)?;
        let insert = conn.execute(
            "INSERT INTO snapshots
                 (repo_id, commit_sha, tree_sha, manifest_hash, ignore_rules_hash, created_at)
             VALUES (?1, NULL, ?2, ?3, ?4, ?5)",
            params![repo_id, tree_sha, manifest_hash, rules.ignore_rules_hash(), created_at],
        );
        let snapshot_id = match insert {
            Ok(_) => {
                inserted = true;
                conn.last_insert_rowid()
            }
            Err(rusqlite::Error::SqliteFailure(err, _))
                if err.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                // 并发构建同一清单：回读复用
                let _ = conn.execute_batch("ROLLBACK");
                drop(conn);
                let (snapshot_id, manifest_hash) = {
                    let conn = store.conn().lock().expect("blob store 连接锁");
                    query_snapshot_by_tree(&conn, repo_id, &tree_sha, rules.ignore_rules_hash())
                        .map_err(|e| SnapshotPlainError { code: e.code, message: e.message })?
                        .ok_or_else(|| {
                            plain_err("snapshot 唯一约束落败且回读失败")
                        })?
                };
                return Ok(SnapshotBuild {
                    snapshot_id,
                    tree_sha,
                    manifest_hash,
                    entry_count: 0,
                    blobs_ingested: 0,
                    git_oid_cache_hits: 0,
                    parses_new: 0,
                    reused: true,
                });
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(store_err(e));
            }
        };
        // 条目与 snapshot 行同事务写入
        for b in &entries {
            conn.execute(
                "INSERT OR IGNORE INTO paths(rel_path) VALUES (?1)",
                params![b.path],
            )
            .map_err(|e| {
                let _ = conn.execute_batch("ROLLBACK");
                store_err(e)
            })?;
            let path_id: i64 = conn
                .query_row(
                    "SELECT path_id FROM paths WHERE rel_path = ?1",
                    params![b.path],
                    |r| r.get(0),
                )
                .map_err(|e| {
                    let _ = conn.execute_batch("ROLLBACK");
                    store_err(e)
                })?;
            conn.execute(
                "INSERT INTO snapshot_entries (snapshot_id, path_id, blob_id, mode)
                 VALUES (?1, ?2, ?3, '100644')",
                params![snapshot_id, path_id, b.blob_id],
            )
            .map_err(|e| {
                let _ = conn.execute_batch("ROLLBACK");
                store_err(e)
            })?;
        }
        conn.execute_batch("COMMIT").map_err(store_err)?;
        (snapshot_id, manifest_hash)
    };
    Ok(SnapshotBuild {
        snapshot_id,
        tree_sha,
        manifest_hash,
        entry_count: if inserted { entries.len() } else { 0 },
        blobs_ingested: if inserted { entries.len() } else { 0 },
        git_oid_cache_hits: 0,
        parses_new: if inserted { parses_new } else { 0 },
        reused: !inserted,
    })
}

// ============================================
// 文件系统扫描
// ============================================

/// 递归扫描 root 下的普通文件（symlink 跳过），应用忽略规则与语言过滤，
/// 返回统一 `/` 分隔的 rel path（排序保证确定性）。
fn scan_files(root: &Path, rules: &IgnoreRules) -> Result<Vec<String>, SnapshotPlainError> {
    let mut out: Vec<String> = Vec::new();
    walk(root, root, rules, &mut out)?;
    out.sort();
    Ok(out)
}

fn walk(
    root: &Path,
    dir: &Path,
    rules: &IgnoreRules,
    out: &mut Vec<String>,
) -> Result<(), SnapshotPlainError> {
    let read = fs::read_dir(dir)
        .map_err(|e| plain_err(format!("read_dir {} 失败: {}", dir.display(), e)))?;
    for entry in read {
        let entry = entry
            .map_err(|e| plain_err(format!("read_dir 条目失败: {e}")))?;
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let file_type = entry
            .file_type()
            .map_err(|e| plain_err(format!("file_type {rel} 失败: {e}")))?;
        // symlink 不跟随（与 git snapshot 跳过 120000 一致）
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            if !rules.is_ignored(&rel, true) {
                walk(root, &path, rules, out)?;
            }
        } else if file_type.is_file()
            && !rules.is_ignored(&rel, false)
            && !detect_language_from_path(&rel).is_empty()
        {
            out.push(rel);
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
    use super::super::schema::ensure_graph_schema;
    use rusqlite::Connection;
    use std::io::Write;

    fn temp_store() -> (tempfile::TempDir, BlobStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = Connection::open(dir.path().join("graph.db")).expect("open");
        let store = BlobStore::open_with_schema(conn).expect("store");
        (dir, store)
    }

    fn write_file(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        let mut f = fs::File::create(path).expect("create");
        f.write_all(content.as_bytes()).expect("write");
    }

    fn rules() -> IgnoreRules {
        IgnoreRules::from_patterns(vec!["*.log".to_string()])
    }

    /// plain_snapshot 确定性：同内容两次构建 → 同 snapshot_id，第二次 reused
    #[test]
    fn plain_snapshot_deterministic_id() {
        let (dir, store) = temp_store();
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).expect("mkdir");
        write_file(&root, "main.rs", "fn main() {}\n");
        let r1 = build_plain_snapshot(&store, &root, 1, &rules()).expect("build1");
        assert!(!r1.reused);
        let r2 = build_plain_snapshot(&store, &root, 1, &rules()).expect("build2");
        assert_eq!(r1.snapshot_id, r2.snapshot_id, "同内容同规则 → 同 snapshot");
        assert_eq!(r1.tree_sha, r2.tree_sha);
        assert_eq!(r1.manifest_hash, r2.manifest_hash);
        assert!(r2.reused, "第二次命中复用");
    }

    /// 内容变化 → 新 snapshot（tree_sha 内容敏感），旧 snapshot 保留
    #[test]
    fn content_change_creates_new_snapshot() {
        let (dir, store) = temp_store();
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).expect("mkdir");
        write_file(&root, "main.rs", "fn main() {}\n");
        let r1 = build_plain_snapshot(&store, &root, 1, &rules()).expect("build1");
        write_file(&root, "main.rs", "fn main() { println!(1); }\n");
        let r2 = build_plain_snapshot(&store, &root, 1, &rules()).expect("build2");
        assert_ne!(r1.snapshot_id, r2.snapshot_id, "内容变化 → 新 snapshot");
        assert_ne!(r1.tree_sha, r2.tree_sha);
        // 旧 snapshot 行仍在（历史只追加）
        let conn = store.conn().lock().expect("锁");
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM snapshots", [], |r| r.get(0))
            .expect("count");
        assert_eq!(count, 2);
    }

    /// 忽略规则与语言过滤生效
    #[test]
    fn ignore_and_language_filters_apply() {
        let (dir, store) = temp_store();
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).expect("mkdir");
        write_file(&root, "main.rs", "fn main() {}\n");
        write_file(&root, "debug.log", "noise\n");
        write_file(&root, "data.unknownext", "???");
        let r = build_plain_snapshot(&store, &root, 1, &rules()).expect("build");
        assert_eq!(r.entry_count, 1, "只保留 main.rs");
        let conn = store.conn().lock().expect("锁");
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM snapshot_entries WHERE snapshot_id = ?1",
                [r.snapshot_id],
                |r| r.get(0),
            )
            .expect("count");
        assert_eq!(count, 1);
    }

    /// 子目录递归扫描，rel path 用 `/` 分隔且排序确定
    #[test]
    fn nested_dirs_scanned_recursively() {
        let (dir, store) = temp_store();
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).expect("mkdir");
        write_file(&root, "b.rs", "fn b() {}\n");
        write_file(&root, "src/a.rs", "fn a() {}\n");
        write_file(&root, "src/deep/c.py", "def c(): pass\n");
        let r = build_plain_snapshot(&store, &root, 1, &rules()).expect("build");
        assert_eq!(r.entry_count, 3);
        let conn = store.conn().lock().expect("锁");
        let paths: Vec<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT p.rel_path FROM snapshot_entries e
                     JOIN paths p ON p.path_id = e.path_id
                     WHERE e.snapshot_id = ?1 ORDER BY p.rel_path",
                )
                .expect("prepare");
            let rows = stmt
                .query_map([r.snapshot_id], |row| row.get(0))
                .expect("query");
            rows.map(|x| x.expect("row")).collect()
        };
        assert_eq!(
            paths,
            vec!["b.rs", "src/a.rs", "src/deep/c.py"],
            "排序且 `/` 分隔"
        );
    }

    /// plain 条目 mode 统一 100644（schema 列为 INTEGER）
    #[test]
    fn mode_is_100644() {
        let (dir, store) = temp_store();
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).expect("mkdir");
        write_file(&root, "main.rs", "fn main() {}\n");
        let r = build_plain_snapshot(&store, &root, 1, &rules()).expect("build");
        let conn = store.conn().lock().expect("锁");
        let modes: Vec<i64> = {
            let mut stmt = conn
                .prepare("SELECT mode FROM snapshot_entries WHERE snapshot_id = ?1")
                .expect("prepare");
            let rows = stmt
                .query_map([r.snapshot_id], |row| row.get(0))
                .expect("query");
            rows.map(|x| x.expect("row")).collect()
        };
        assert_eq!(modes, vec![100644_i64]);
    }

    /// 根不存在 → 报错（E_SNAPSHOT_PLAIN_FAILED）
    #[test]
    fn nonexistent_root_errors() {
        let (dir, store) = temp_store();
        let root = dir.path().join("no-such-repo");
        let err = build_plain_snapshot(&store, &root, 1, &rules()).unwrap_err();
        assert_eq!(err.code, E_SNAPSHOT_PLAIN_FAILED);
    }
}
