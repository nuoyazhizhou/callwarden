//! files_of —— workspace 文件集合视图（tasks.md 13.4 / design §6.2 组件 2）。
//!
//! `files_of(ws)`（design §6.2）：文件集合等于 base snapshot ⊕ overlay 合并后，
//! 再按 `scope_prefix` 过滤。合并语义：overlay 行覆盖 base 同名路径；overlay
//! `blob_id=NULL`（删除标记）把路径从集合中移除。
//!
//! Requirements 覆盖：
//! - **10.4 / 5.4-AC4**：Scoped_View 不拥有 Snapshot、Overlay 或 Blob——本模块
//!   纯只读（不写任何表），文件集等于父 checkout 文件集在 `scope_prefix` 下的
//!   子集；
//! - **5.4**：scope_prefix 为 POSIX 相对路径、无尾斜杠、空串表示整仓。
//!
//! ## 决策披露（交 13.5 / Planner 复核）
//!
//! 1. **workspace 行不在本模块解析**：`workspaces` 表属治理库（Layer_G），
//!    graph.db 无此表。本模块只收 `(workspace_id, base_snapshot_id,
//!    scope_prefix)` 三元组；scoped_view → 父 checkout workspace 的解析
//!    （找同 repo 的 `kind=checkout` 行）归 13.5/14.1 接线。
//! 2. **scope_prefix 边界语义**：按目录前缀匹配——`sub` 匹配 `sub/lib.rs`，
//!    不匹配 `sub2/other.rs`，也不匹配裸文件 `sub`（design §5.1 定义其为
//!    「子目录前缀」）。
//! 3. **删除标记语义**：overlay `blob_id=NULL` 在合并中表现为把路径从集合
//!    移除（Req 7.3 的删除标记在视图层的投影）。
//! 4. **base 为空语义**：`base_snapshot_id=None` 表示 workspace 尚未索引，
//!    文件集合只含 overlay 条目；`Some(id)` 指向不存在的 snapshot 则报错
//!    （fail-closed，不静默当空集）。

use std::collections::BTreeMap;

use rusqlite::params;

use super::blob_store::BlobStore;

// ============================================
// 错误
// ============================================

/// workspace 文件集合视图失败。
pub const E_WORKSPACE_VIEW_FAILED: &str = "E_WORKSPACE_VIEW_FAILED";

/// files_of 失败（参数非法 / base snapshot 不存在 / SQL 失败）。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct WorkspaceViewError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

fn view_err(message: String) -> WorkspaceViewError {
    WorkspaceViewError {
        code: E_WORKSPACE_VIEW_FAILED.to_string(),
        message,
    }
}

fn sql_err(e: rusqlite::Error) -> WorkspaceViewError {
    WorkspaceViewError {
        code: E_WORKSPACE_VIEW_FAILED.to_string(),
        message: format!("workspace view SQL 失败: {e}"),
    }
}

// ============================================
// 数据结构
// ============================================

/// files_of 结果行（按 rel_path 升序）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceFile {
    /// 仓库相对路径（POSIX）
    pub rel_path: String,
    /// 内容 blob（overlay 覆盖 base 后的最终 blob_id）
    pub blob_id: i64,
}

// ============================================
// 主入口
// ============================================

/// scope_prefix 校验（design §5.1：POSIX、无尾斜杠、空串为整仓）。
fn validate_scope_prefix(prefix: &str) -> Result<(), WorkspaceViewError> {
    if prefix.is_empty() {
        return Ok(());
    }
    let bad = prefix.starts_with('/')
        || prefix.starts_with('\\')
        || prefix.ends_with('/')
        || prefix.contains('\\')
        || prefix
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..");
    if bad {
        return Err(view_err(format!(
            "scope_prefix 非法: {prefix:?}（须为 POSIX 相对子目录前缀，无尾斜杠，不含 . / .. 段）"
        )));
    }
    Ok(())
}

/// `files_of(ws)`（design §6.2 组件 2）：base snapshot ⊕ overlay，按
/// `scope_prefix` 过滤，返回按 rel_path 升序的文件集合。
///
/// - `workspace_id`：overlay 所属的 checkout workspace 行 id（scoped_view
///   不拥有 overlay，见披露 1）；
/// - `base_snapshot_id`：基准 snapshot，None 表示未索引（只含 overlay）；
/// - `scope_prefix`：空串为整仓；非空为 POSIX 子目录前缀（无尾斜杠）。
///
/// 纯只读：不写 snapshots / overlay_entries / blobs 任何行（Req 10.4）。
pub fn files_of(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
) -> Result<Vec<WorkspaceFile>, WorkspaceViewError> {
    validate_scope_prefix(scope_prefix)?;

    let conn = store.conn().lock().expect("blob store 连接锁");

    // fail-closed：Some 指向不存在的 snapshot 报错（不静默当空集）
    if let Some(sid) = base_snapshot_id {
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM snapshots WHERE snapshot_id = ?1",
                params![sid],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if !exists {
            return Err(view_err(format!("base snapshot {sid} 不存在")));
        }
    }

    // base ⊕ overlay：BTreeMap 保序，输出天然按 rel_path 升序
    let mut files: BTreeMap<String, i64> = BTreeMap::new();
    if let Some(sid) = base_snapshot_id {
        let mut stmt = conn
            .prepare(
                "SELECT p.rel_path, se.blob_id
                 FROM snapshot_entries se JOIN paths p ON p.path_id = se.path_id
                 WHERE se.snapshot_id = ?1",
            )
            .map_err(sql_err)?;
        let rows = stmt
            .query_map(params![sid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (path, blob) = row.map_err(sql_err)?;
            files.insert(path, blob);
        }
    }
    {
        let mut stmt = conn
            .prepare(
                "SELECT p.rel_path, oe.blob_id
                 FROM overlay_entries oe JOIN paths p ON p.path_id = oe.path_id
                 WHERE oe.workspace_id = ?1",
            )
            .map_err(sql_err)?;
        let rows = stmt
            .query_map(params![workspace_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (path, blob) = row.map_err(sql_err)?;
            match blob {
                Some(b) => {
                    files.insert(path, b); // overlay 覆盖 base
                }
                None => {
                    files.remove(&path); // 删除标记（披露 3）
                }
            }
        }
    }

    // scope_prefix 过滤（披露 2：目录前缀边界）
    let prefix = if scope_prefix.is_empty() {
        String::new()
    } else {
        format!("{scope_prefix}/")
    };
    Ok(files
        .into_iter()
        .filter(|(p, _)| prefix.is_empty() || p.starts_with(&prefix))
        .map(|(rel_path, blob_id)| WorkspaceFile { rel_path, blob_id })
        .collect())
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

    /// 查询 base snapshot 中某路径的 blob_id（断言 overlay 覆盖用）
    fn base_blob(store: &BlobStore, snapshot_id: i64, rel: &str) -> i64 {
        let conn = store.conn().lock().expect("锁");
        conn.query_row(
            "SELECT se.blob_id FROM snapshot_entries se
             JOIN paths p ON p.path_id = se.path_id
             WHERE se.snapshot_id = ?1 AND p.rel_path = ?2",
            params![snapshot_id, rel],
            |r| r.get(0),
        )
        .expect("base blob")
    }

    fn paths_of(files: &[WorkspaceFile]) -> Vec<String> {
        files.iter().map(|f| f.rel_path.clone()).collect()
    }

    #[test]
    fn files_of_merges_overlay_over_base() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        write_file(&root, "sub/lib.rs", "fn lib() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");
        assert!(!snap.reused);

        // 纯 base：两个文件
        let files = files_of(&store, 7, Some(snap.snapshot_id), "").expect("files");
        assert_eq!(paths_of(&files), vec!["main.rs", "sub/lib.rs"]);

        // overlay：修改 main.rs + 新增 new.py
        write_file(&root, "main.rs", "fn main_changed() {}\n");
        write_file(&root, "new.py", "x = 1\n");
        refresh_overlay(&store, &root, 7, &rules()).expect("overlay");

        let files = files_of(&store, 7, Some(snap.snapshot_id), "").expect("files");
        assert_eq!(
            paths_of(&files),
            vec!["main.rs", "new.py", "sub/lib.rs"]
        );
        // overlay 覆盖 base：main.rs 的 blob 变了，sub/lib.rs 不变
        let base_main = base_blob(&store, snap.snapshot_id, "main.rs");
        let base_lib = base_blob(&store, snap.snapshot_id, "sub/lib.rs");
        let main = files.iter().find(|f| f.rel_path == "main.rs").expect("main");
        let lib = files.iter().find(|f| f.rel_path == "sub/lib.rs").expect("lib");
        assert_ne!(main.blob_id, base_main);
        assert_eq!(lib.blob_id, base_lib);
    }

    #[test]
    fn files_of_overlay_deletion_hides_base_file() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        write_file(&root, "gone.rs", "fn gone() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        std::fs::remove_file(root.join("gone.rs")).expect("rm");
        refresh_overlay(&store, &root, 7, &rules()).expect("overlay");

        let files = files_of(&store, 7, Some(snap.snapshot_id), "").expect("files");
        assert_eq!(paths_of(&files), vec!["main.rs"]);
    }

    #[test]
    fn files_of_scope_prefix_filters() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "top.rs", "fn top() {}\n");
        write_file(&root, "sub/lib.rs", "fn lib() {}\n");
        write_file(&root, "sub/deep/a.rs", "fn a() {}\n");
        write_file(&root, "sub2/other.rs", "fn other() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");
        refresh_overlay(&store, &root, 7, &rules()).expect("overlay"); // 干净树

        // 空前缀 = 整仓
        let files = files_of(&store, 7, Some(snap.snapshot_id), "").expect("files");
        assert_eq!(
            paths_of(&files),
            vec!["sub/deep/a.rs", "sub/lib.rs", "sub2/other.rs", "top.rs"]
        );

        // 前缀 "sub"：含嵌套，不含 sub2（披露 2 边界）
        let files = files_of(&store, 7, Some(snap.snapshot_id), "sub").expect("files");
        assert_eq!(paths_of(&files), vec!["sub/deep/a.rs", "sub/lib.rs"]);
    }

    #[test]
    fn files_of_no_base_snapshot_uses_overlay_only() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        commit_all(&root, "init");
        // 未建 base snapshot，只有 overlay
        write_file(&root, "new.py", "x = 1\n");
        refresh_overlay(&store, &root, 7, &rules()).expect("overlay");

        let files = files_of(&store, 7, None, "").expect("files");
        assert_eq!(paths_of(&files), vec!["new.py"]);
    }

    #[test]
    fn files_of_missing_snapshot_errors() {
        let (dir, store) = temp_store();
        let err = files_of(&store, 7, Some(999_999), "").expect_err("must fail");
        assert_eq!(err.code, E_WORKSPACE_VIEW_FAILED);
        assert!(err.message.contains("不存在"));
    }

    #[test]
    fn files_of_rejects_bad_scope_prefix() {
        let (dir, store) = temp_store();
        for bad in ["/abs", "sub/", "a\\b", "./x", "a/../b", "sub//x"] {
            let err = files_of(&store, 7, None, bad).expect_err("must fail");
            assert_eq!(err.code, E_WORKSPACE_VIEW_FAILED, "prefix {bad:?}");
        }
    }
}
