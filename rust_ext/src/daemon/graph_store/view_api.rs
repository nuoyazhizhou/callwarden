//! view_api —— K-native 只读视图 API（切库规划 §5 CG-A0）。
//!
//! 给定 `(workspace_id, base_snapshot_id, scope_prefix)`，返回按 `rel_path`
//! 升序的文件条目：`{rel_path, path_id, blob_id, parses:[{parse_id, language,
//! status}]}`，即把 `paths → snapshot_entries/overlay_entries → blobs →
//! blob_parses` 这条 K-native 链一次走通，供后续 CG-A1/A2/A3 切面复用。
//!
//! 组成方式（不重复实现既有视图）：
//! 1. `workspace_view::files_of` 给出 base snapshot ⊕ overlay 的
//!    `(rel_path, blob_id)` 集合；
//! 2. `paths.rel_path` 全局唯一（`schema.rs:120-123`）⇒ 按 rel_path 批量反查
//!    `path_id`；
//! 3. 按 `blob_id` 批量查 `blob_parses`（同 blob 多语言可有多行）。
//!
//! ## 边界（本卡冻结约束）
//!
//! - **不新增表、不写任何表**：本模块纯只读，等价于 `files_of` 的只读语义；
//! - **不改任何现有查询调用点**：只提供新 API，接线在 CG-A1/A2/A3；
//! - **fail-closed**：`base snapshot` 不存在 / `scope_prefix` 非法由
//!   `files_of` 报错；`paths` 反查缺失时同样报错（不静默丢弃条目）。
//!
//! ## 决策披露
//!
//! 1. **不返回 `local_id` / 符号行**：符号读取属 CG-A1 范围，本卡只到
//!    `parse_id` 粒度（规划 §5 表 A0 验收口径）；
//! 2. **`parses` 含全部 status**：`ok`/`failed`/`skipped_too_large` 一并返回，
//!    由消费方按需过滤——避免在视图层隐藏"解析失败"这一事实（Req 6.6 可观测性）；
//! 3. **批量 SQL 分块**：`IN (...)` 占位符按 [`SQL_CHUNK`] 切块，避免超 SQLite
//!    变量上限（大 workspace 数千文件时必需）。

use std::collections::HashMap;

use rusqlite::{params_from_iter, Connection};

use super::blob_store::BlobStore;
use super::workspace_view::{self, WorkspaceViewError};

/// view_api 自身失败（SQL / 内部不变量）。
pub const E_VIEW_API_FAILED: &str = "E_VIEW_API_FAILED";

/// 单次 `IN (...)` 的最大占位符数量（远低于 SQLite 变量上限）。
const SQL_CHUNK: usize = 500;

// ============================================
// 错误
// ============================================

/// view_api 失败：稳定错误码 + 人读消息。
///
/// 来自 `workspace_view` 的错误保留其原始错误码（如
/// `E_WORKSPACE_VIEW_FAILED`），以便调用侧按既有口径分支。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ViewApiError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl From<WorkspaceViewError> for ViewApiError {
    fn from(e: WorkspaceViewError) -> Self {
        Self {
            code: e.code,
            message: e.message,
        }
    }
}

fn api_err(message: String) -> ViewApiError {
    ViewApiError {
        code: E_VIEW_API_FAILED.to_string(),
        message,
    }
}

fn sql_err(e: rusqlite::Error) -> ViewApiError {
    ViewApiError {
        code: E_VIEW_API_FAILED.to_string(),
        message: format!("view_api SQL 失败: {e}"),
    }
}

// ============================================
// 数据结构
// ============================================

/// 某 blob 的一个解析产物（`blob_parses` 一行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBlob {
    /// `blob_parses.parse_id`
    pub parse_id: i64,
    /// 解析语言（`blob_parses.language`）
    pub language: String,
    /// `ok` / `failed` / `skipped_too_large`（随行返回，不隐藏失败事实）
    pub status: String,
}

/// 视图条目：一个 `rel_path` 在给定 workspace/snapshot 下的当前 blob 与解析集。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewFileEntry {
    /// 仓库相对路径（POSIX，升序输出）
    pub rel_path: String,
    /// `paths.path_id`（rel_path 全局唯一）
    pub path_id: i64,
    /// base ⊕ overlay 合并后的最终 blob
    pub blob_id: i64,
    /// 该 blob 的全部 parse（按 `parse_id` 升序；可能为空 = 尚未解析）
    pub parses: Vec<ParsedBlob>,
}

// ============================================
// 主入口
// ============================================

/// 生成 `IN (?,?,..)` 占位符串。
fn placeholders(n: usize) -> String {
    (0..n).map(|_| "?").collect::<Vec<_>>().join(",")
}

/// 按 chunk 批量执行 `SELECT rel_path, path_id FROM paths WHERE rel_path IN (..)`。
fn load_path_ids(
    conn: &Connection,
    rel_paths: &[&str],
) -> Result<HashMap<String, i64>, ViewApiError> {
    let mut map = HashMap::with_capacity(rel_paths.len());
    for chunk in rel_paths.chunks(SQL_CHUNK) {
        let sql = format!(
            "SELECT rel_path, path_id FROM paths WHERE rel_path IN ({})",
            placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(sql_err)?;
        let rows = stmt
            .query_map(params_from_iter(chunk.iter()), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (rel_path, path_id) = row.map_err(sql_err)?;
            map.insert(rel_path, path_id);
        }
    }
    Ok(map)
}

/// 按 chunk 批量执行 `SELECT blob_id, parse_id, language, status FROM blob_parses`。
fn load_parses(
    conn: &Connection,
    blob_ids: &[i64],
) -> Result<HashMap<i64, Vec<ParsedBlob>>, ViewApiError> {
    let mut map: HashMap<i64, Vec<ParsedBlob>> = HashMap::with_capacity(blob_ids.len());
    for chunk in blob_ids.chunks(SQL_CHUNK) {
        let sql = format!(
            "SELECT blob_id, parse_id, language, status FROM blob_parses
             WHERE blob_id IN ({}) ORDER BY blob_id, parse_id",
            placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(sql_err)?;
        let rows = stmt
            .query_map(params_from_iter(chunk.iter()), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    ParsedBlob {
                        parse_id: r.get::<_, i64>(1)?,
                        language: r.get::<_, String>(2)?,
                        status: r.get::<_, String>(3)?,
                    },
                ))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (blob_id, parsed) = row.map_err(sql_err)?;
            map.entry(blob_id).or_default().push(parsed);
        }
    }
    Ok(map)
}

/// `view_files(workspace, base_snapshot, scope_prefix)`：K-native 只读视图。
///
/// - `workspace_id`：overlay 所属 checkout workspace 行 id；
/// - `base_snapshot_id`：基准 snapshot，`None` 表示只有 overlay（未索引）；
/// - `scope_prefix`：空串为整仓，非空为 POSIX 子目录前缀（无尾斜杠）。
///
/// 返回按 `rel_path` 升序的条目；空集合返回空 Vec（不报错）。
/// 纯只读：不写 snapshots / overlay_entries / blobs / blob_parses 任何行。
pub fn view_files(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
) -> Result<Vec<ViewFileEntry>, ViewApiError> {
    let files = workspace_view::files_of(store, workspace_id, base_snapshot_id, scope_prefix)?;
    if files.is_empty() {
        return Ok(Vec::new());
    }

    let rel_paths: Vec<&str> = files.iter().map(|f| f.rel_path.as_str()).collect();
    let mut blob_ids: Vec<i64> = files.iter().map(|f| f.blob_id).collect();
    blob_ids.sort_unstable();
    blob_ids.dedup();

    let conn = store.conn().lock().expect("blob store 连接锁");
    let path_ids = load_path_ids(&conn, &rel_paths)?;
    let parses = load_parses(&conn, &blob_ids)?;
    drop(conn);

    let mut out = Vec::with_capacity(files.len());
    for f in files {
        // fail-closed：files_of 的 rel_path 来自 paths 表，缺失即内部不变量被破坏
        let path_id = *path_ids
            .get(&f.rel_path)
            .ok_or_else(|| api_err(format!("paths 中缺少 rel_path: {}", f.rel_path)))?;
        let mut entry_parses = parses.get(&f.blob_id).cloned().unwrap_or_default();
        entry_parses.sort_by_key(|p| p.parse_id);
        out.push(ViewFileEntry {
            rel_path: f.rel_path,
            path_id,
            blob_id: f.blob_id,
            parses: entry_parses,
        });
    }
    Ok(out)
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::super::overlay::refresh_overlay;
    use super::super::snapshot_git::build_snapshot;
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn temp_store() -> (tempfile::TempDir, BlobStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = rusqlite::Connection::open(dir.path().join("graph.db")).expect("open");
        let store = BlobStore::open_with_schema(conn).expect("store");
        (dir, store)
    }

    fn git(root: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {:?} 失败: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn init_repo(root: &Path) {
        std::fs::create_dir_all(root).expect("mkdir");
        git(root, &["init", "-q"]);
        git(root, &["config", "user.email", "t@example.com"]);
        git(root, &["config", "user.name", "t"]);
    }

    fn commit_all(root: &Path, msg: &str) {
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", msg]);
    }

    fn write_file(root: &Path, rel: &str, content: &str) {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).expect("mkdir");
        }
        std::fs::write(p, content).expect("write");
    }

    fn rules() -> crate::daemon::ignore_rules::IgnoreRules {
        crate::daemon::ignore_rules::IgnoreRules::from_patterns(vec!["*.log".to_string()])
    }

    fn paths_of(entries: &[ViewFileEntry]) -> Vec<String> {
        entries.iter().map(|e| e.rel_path.clone()).collect()
    }

    #[test]
    fn view_files_base_snapshot_returns_path_id_and_parses() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        write_file(&root, "sub/lib.rs", "fn lib() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let entries = view_files(&store, 7, Some(snap.snapshot_id), "").expect("view");
        assert_eq!(paths_of(&entries), vec!["main.rs", "sub/lib.rs"]);

        for e in &entries {
            // path_id 已解析且非零；blob_id 与 parses 均已给出
            assert!(e.path_id > 0, "path_id: {}", e.rel_path);
            assert!(e.blob_id > 0, "blob_id: {}", e.rel_path);
            assert_eq!(e.parses.len(), 1, "parses: {}", e.rel_path);
            let p = &e.parses[0];
            assert_eq!(p.language, "rust");
            assert_eq!(p.status, "ok");
            assert!(p.parse_id > 0);
        }
        // 不同路径不同 blob，parse_id 亦不同
        assert_ne!(entries[0].blob_id, entries[1].blob_id);
        assert_ne!(entries[0].parses[0].parse_id, entries[1].parses[0].parse_id);
    }

    #[test]
    fn view_files_overlay_override_and_deletion() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        write_file(&root, "gone.rs", "fn gone() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");
        let base = view_files(&store, 7, Some(snap.snapshot_id), "").expect("base view");
        assert_eq!(paths_of(&base), vec!["gone.rs", "main.rs"]);

        // overlay：改 main.rs + 删 gone.rs
        write_file(&root, "main.rs", "fn main_changed() {}\n");
        std::fs::remove_file(root.join("gone.rs")).expect("rm");
        refresh_overlay(&store, &root, 7, &rules()).expect("overlay");

        let entries = view_files(&store, 7, Some(snap.snapshot_id), "").expect("view");
        assert_eq!(paths_of(&entries), vec!["main.rs"]);
        // 覆盖后 blob 与 parse 都换新
        let base_main = base
            .iter()
            .find(|e| e.rel_path == "main.rs")
            .expect("base main");
        assert_ne!(entries[0].blob_id, base_main.blob_id);
        assert_ne!(entries[0].parses[0].parse_id, base_main.parses[0].parse_id);
        // path_id 稳定（同一 rel_path）
        assert_eq!(entries[0].path_id, base_main.path_id);
    }

    #[test]
    fn view_files_missing_snapshot_fails_closed() {
        let (_dir, store) = temp_store();
        let err = view_files(&store, 7, Some(999_999), "").expect_err("must fail");
        assert_eq!(err.code, workspace_view::E_WORKSPACE_VIEW_FAILED);
        assert!(err.message.contains("不存在"));
    }

    #[test]
    fn view_files_scope_prefix_boundary() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "top.rs", "fn top() {}\n");
        write_file(&root, "sub/lib.rs", "fn lib() {}\n");
        write_file(&root, "sub/deep/a.rs", "fn a() {}\n");
        write_file(&root, "sub2/other.rs", "fn other() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let all = view_files(&store, 7, Some(snap.snapshot_id), "").expect("all");
        assert_eq!(
            paths_of(&all),
            vec!["sub/deep/a.rs", "sub/lib.rs", "sub2/other.rs", "top.rs"]
        );

        // "sub" 含嵌套但不含 sub2
        let sub = view_files(&store, 7, Some(snap.snapshot_id), "sub").expect("sub");
        assert_eq!(paths_of(&sub), vec!["sub/deep/a.rs", "sub/lib.rs"]);

        // 非法前缀 fail-closed（沿用 files_of 校验）
        let err = view_files(&store, 7, Some(snap.snapshot_id), "sub/").expect_err("must fail");
        assert_eq!(err.code, workspace_view::E_WORKSPACE_VIEW_FAILED);
    }

    #[test]
    fn view_files_reports_non_ok_parse_status() {
        let (dir, store) = temp_store();
        // 解析体量阈值压到 1 字节 ⇒ 已入库 blob 记为 skipped_too_large，
        // 视图层不得隐藏非 ok 状态（披露 2）
        store.set_max_parse_bytes(1);
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "big.rs", "fn big() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let entries = view_files(&store, 7, Some(snap.snapshot_id), "").expect("view");
        assert_eq!(paths_of(&entries), vec!["big.rs"]);
        assert!(entries[0].blob_id > 0);
        assert_eq!(entries[0].parses.len(), 1);
        assert_eq!(entries[0].parses[0].status, "skipped_too_large");
    }
}
