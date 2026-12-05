//! Workspace overlay（tasks.md 13.3 / design §6.2、Req 7.3/7.4）。
//!
//! overlay 表达 Workspace_View 相对基准 snapshot 的未提交改动：修改、
//! 新增未跟踪、删除。刷新由 gix 进程内的 [`worktree_status`] 驱动（CG-G6D，
//! 语义对齐 `git status --porcelain=v1 --untracked-files=all --no-renames`，
//! 零子进程、只读，Req 7.7），status 只列出**有变化**的路径，未列出的路径
//! 按「已提交或已还原」从 overlay 剪除（design 伪代码
//! `delete_overlay_rows_not_in`）。
//!
//! 流程：
//! 1. [`worktree_status`] 收集变化路径集合（进程内，无 `git` 子进程）
//! 2. 过滤：`IgnoreRules` + 语言过滤（Req 7.3：结果等于磁盘文件集合）
//! 3. 对每个变化路径：磁盘存在（非 symlink）→ 读文件 → ingest →
//!    upsert(blob, mtime_ns, size)；不存在 → upsert(blob=NULL)（删除语义）
//! 4. mtime 与 size 自上次观察未变 → 跳过重读（Req 7.4）
//! 5. 剪除不在变化集合中的 overlay 行
//! 6. 返回 overlay_hash（口径披露：排序后 `path\0blob_hash 或 ""\n` 的
//!    sha256，与 manifest 的 `path\0blob_hash\0mode\n` 同族）
//!
//! # 决策披露（交 13.4 / Planner 复核）
//!
//! 1. **scope_prefix 未接线**：design 伪代码有 `within_scope(path,
//!    ws.scope_prefix)`；scope 模型随 workspace 接入（tasks.md 13.4/14.1）
//!    落地，本任务以 root 为全 scope，接口不含 scope 参数。
//! 2. **磁盘存在性驱动**：伪代码按 `change.kind == deleted` 分支；实现改为
//!    stat 磁盘（存在 → 读 / 不存在 → 删除标记），比解析 XY 状态更鲁棒
//!    （staged/unstaged/unmerged 组合语义一致）。
//! 3. **overlay_hash 口径自定**（见上）。
//! 4. **unmerged（冲突）路径**按磁盘现状读入（与「磁盘存在性驱动」一致）。
//! 5. plain repo 无 git status，其 overlay 策略不在本任务（plain 快照见
//!    snapshot_plain.rs；plain workspace 的 overlay 归 workspace 接入任务）。

use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};

use super::blob_store::{BlobStore, ParseOutcome};
use crate::canonicalize::canonicalize_bytes;
use crate::daemon::ignore_rules::IgnoreRules;
use crate::daemon::replicator::detect_language_from_path;

// ============================================
// 错误
// ============================================

/// overlay 操作失败。
pub const E_OVERLAY_FAILED: &str = "E_OVERLAY_FAILED";

/// overlay 错误（git/SQL/IO 失败；解析失败不是错误）。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct OverlayError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

fn overlay_err(message: impl Into<String>) -> OverlayError {
    OverlayError {
        code: E_OVERLAY_FAILED.to_string(),
        message: message.into(),
    }
}

fn overlay_sql(e: rusqlite::Error) -> OverlayError {
    OverlayError {
        code: E_OVERLAY_FAILED.to_string(),
        message: format!("overlay SQL 失败: {e}"),
    }
}

// ============================================
// 进程内工作区状态（CG-G6D）
// ============================================

/// 一条工作区状态：语义对齐 `git status --porcelain=v1` 的 `XY <path>` 行，
/// 但由 gix（gitoxide）在进程内产出，**零子进程**。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
    /// 相对仓库根的路径，恒以 `/` 分隔。
    pub rel_path: String,
    /// index（暂存区）状态字符，等价 porcelain v1 的 `X`：`A`/`M`/`D`/`R`/`C`/`U`。
    pub index: Option<char>,
    /// worktree 状态字符，等价 porcelain v1 的 `Y`：`M`/`D`/`T`/`A`/`U`。
    pub worktree: Option<char>,
    /// 未跟踪文件（porcelain `??`）。
    pub untracked: bool,
}

impl StatusEntry {
    /// porcelain v1 的 `XY` 两字符（未跟踪恒为 `??`）。
    pub fn xy(&self) -> (char, char) {
        if self.untracked {
            return ('?', '?');
        }
        (self.index.unwrap_or(' '), self.worktree.unwrap_or(' '))
    }

    /// porcelain v1 的完整一行（`XY <path>`），供 `git_status_hash` 口径复用。
    pub fn porcelain_v1_line(&self) -> String {
        let (x, y) = self.xy();
        format!("{x}{y} {}", self.rel_path)
    }
}

/// 用 gix 在进程内收集工作区状态（零子进程）。
///
/// 语义对齐 `git status --porcelain=v1 --untracked-files=all --no-renames`：
///
/// - 未跟踪：`UntrackedFiles::Files`，等价 `--untracked-files=all`（逐个文件而非折叠目录）；
/// - 重命名：`index_worktree_rewrites(None)` + `TrackRenames::Disabled`，等价 `--no-renames`；
/// - 忽略：沿用 gix dirwalk 的 `.gitignore` / `.git/info/exclude` 求值，不列出；
/// - 同一路径既有暂存又有工作区改动 → 合并为一行 `XY`（与 porcelain v1 一致）；
/// - `git add -N`（intent-to-add）映射为 ` A`，与 git 自身输出一致。
///
/// 结果按路径字典序排序，保证同一工作区状态下多次调用字节稳定
/// （`cli::task` 的 `git_status_hash` 依赖该稳定性）。
pub fn worktree_status(root: &Path) -> Result<Vec<StatusEntry>, OverlayError> {
    let repo = gix::discover(root)
        .map_err(|err| overlay_err(format!("打开 git 仓库失败: {err}")))?;
    if repo.work_dir().is_none() {
        return Err(overlay_err(format!(
            "不是 git 工作树（bare 仓库）: {}",
            root.display()
        )));
    }
    let iter = repo
        .status(gix::progress::Discard)
        .map_err(|err| overlay_err(format!("gix status 初始化失败: {err}")))?
        .untracked_files(gix::status::UntrackedFiles::Files)
        .index_worktree_rewrites(None)
        .tree_index_track_renames(gix::status::tree_index::TrackRenames::Disabled)
        .into_iter(Vec::new())
        .map_err(|err| overlay_err(format!("gix status 失败: {err}")))?;

    let mut entries: std::collections::BTreeMap<String, StatusEntry> =
        std::collections::BTreeMap::new();
    for item in iter {
        let item = item.map_err(|err| overlay_err(format!("gix status 失败: {err}")))?;
        let rel_path = String::from_utf8_lossy(item.location()).into_owned();
        if rel_path.is_empty() {
            continue;
        }
        let entry = entries.entry(rel_path.clone()).or_insert(StatusEntry {
            rel_path,
            index: None,
            worktree: None,
            untracked: false,
        });
        match item {
            gix::status::Item::TreeIndex(change) => {
                use gix::diff::index::Change;
                entry.index = Some(match change {
                    Change::Addition { .. } => 'A',
                    Change::Deletion { .. } => 'D',
                    Change::Modification { .. } => 'M',
                    Change::Rewrite { copy, .. } => {
                        if copy {
                            'C'
                        } else {
                            'R'
                        }
                    }
                });
            }
            gix::status::Item::IndexWorktree(change) => {
                use gix::status::index_worktree::iter::Summary;
                let Some(summary) = change.summary() else {
                    // NeedsUpdate：只是 index 缓存统计可优化，不是真实变更
                    continue;
                };
                match summary {
                    Summary::Removed => entry.worktree = Some('D'),
                    Summary::Added => entry.untracked = true,
                    Summary::Modified => entry.worktree = Some('M'),
                    Summary::TypeChange => entry.worktree = Some('T'),
                    Summary::Renamed => entry.worktree = Some('R'),
                    Summary::Copied => entry.worktree = Some('C'),
                    // `git add -N`：git 自身在 porcelain v1 报 ` A`
                    Summary::IntentToAdd => entry.worktree = Some('A'),
                    // 冲突在 porcelain v1 报 `UU`（两侧同字符）
                    Summary::Conflict => {
                        entry.index = Some('U');
                        entry.worktree = Some('U');
                    }
                }
            }
        }
    }
    Ok(entries.into_values().collect())
}

// ============================================
// 结果
// ============================================

/// refresh_overlay 结果。
#[derive(Debug, Clone)]
pub struct OverlayRefresh {
    /// `overlay_entries.workspace_id`
    pub workspace_id: i64,
    /// overlay 清单哈希（披露 3）
    pub overlay_hash: String,
    /// 本次重读的路径数
    pub reread: usize,
    /// mtime+size 未变跳过重读的路径数（Req 7.4）
    pub skipped: usize,
    /// 删除标记（blob=NULL）路径数
    pub deleted: usize,
    /// 剪除的旧行数（已提交/已还原）
    pub pruned: usize,
}

// ============================================
// 入口
// ============================================

/// 刷新 workspace overlay（design §6.2 伪代码 `refresh_overlay`）。
///
/// POSTCONDITION：overlay 精确反映工作区相对 base snapshot 的差异
/// （修改、新增未跟踪、删除），且等于应用忽略规则与语言过滤后的磁盘
/// 文件集合（Req 7.3）。
pub fn refresh_overlay(
    store: &BlobStore,
    root: &Path,
    workspace_id: i64,
    rules: &IgnoreRules,
) -> Result<OverlayRefresh, OverlayError> {
    if !root.is_dir() {
        return Err(overlay_err(format!(
            "workspace root 不是目录: {}",
            root.display()
        )));
    }

    // 1. gix 进程内 status（零子进程，语义对齐 `git status --porcelain=v2
    //    --untracked-files=all --no-renames`）
    let changes: Vec<String> = worktree_status(root)?
        .into_iter()
        .map(|entry| entry.rel_path)
        .filter(|p| !rules.is_ignored(p, false) && !detect_language_from_path(p).is_empty())
        .collect();

    // 2. 短锁：解析 path_id 并读取既有 overlay 行（供 mtime 跳过判断）。
    //    不能在此锁内做文件 IO / ingest / parse——BlobStore 的
    //    ingest_canonical/ensure_parsed 内部再次拿同一把锁（不可重入）。
    struct Change {
        rel: String,
        path_id: i64,
        /// 既有行 (blob_id, observed_mtime_ns, observed_size)；blob_id 为
        /// None 表示删除标记行
        prev: Option<(Option<i64>, i64, i64)>,
    }
    let mut entries: Vec<Change> = Vec::with_capacity(changes.len());
    {
        let conn = store.conn().lock().expect("blob store 连接锁");
        for rel in &changes {
            let path_id = upsert_path(&conn, rel)?;
            let prev = conn
                .query_row(
                    "SELECT blob_id, observed_mtime_ns, observed_size
                     FROM overlay_entries WHERE workspace_id = ?1 AND path_id = ?2",
                    params![workspace_id, path_id],
                    |r| {
                        Ok((
                            r.get::<_, Option<i64>>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    },
                )
                .ok();
            entries.push(Change {
                rel: rel.clone(),
                path_id,
                prev,
            });
        }
    }

    // 3. 无锁阶段：磁盘存在性驱动（披露 2）——stat 存在且非 symlink → 读文件
    //    → 规范化 → ingest + parse；不存在 → 删除标记（Req 7.3）
    enum Outcome {
        /// 行已一致（mtime+size 未变），无需写（Req 7.4）
        Skip,
        /// 删除标记 blob=NULL
        Delete,
        /// 新内容行
        Upsert { blob_id: i64, mtime_ns: i64, size: i64 },
    }
    let mut reread: usize = 0;
    let mut skipped: usize = 0;
    let mut deleted: usize = 0;
    let mut outcomes: Vec<(i64, Outcome)> = Vec::with_capacity(entries.len());
    for e in &entries {
        let abs = root.join(&e.rel);
        // symlink 用不跟随的 stat 判定（与 git snapshot 跳过 120000 一致）
        let is_link = fs::symlink_metadata(&abs)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        let meta = match fs::metadata(&abs) {
            Ok(m) if m.is_file() && !is_link => Some(m),
            Ok(_) => None, // symlink / 特殊文件：不纳入 overlay 模型
            Err(_) => None,
        };
        match meta {
            None if is_link => continue, // symlink：不进集合
            None => {
                outcomes.push((e.path_id, Outcome::Delete));
                deleted += 1;
            }
            Some(meta) => {
                // Req 7.4：mtime 与 size 未变 → 跳过重读
                let mtime_ns = mtime_ns(&meta);
                let size = meta.len() as i64;
                if let Some((Some(_), mt, sz)) = e.prev {
                    if mt == mtime_ns && sz == size {
                        skipped += 1;
                        outcomes.push((e.path_id, Outcome::Skip));
                        continue;
                    }
                }
                // 读文件 → 规范化入库（U-08：字节读后即弃）
                let raw = fs::read(&abs)
                    .map_err(|err| overlay_err(format!("读文件 {} 失败: {err}", e.rel)))?;
                let canon = canonicalize_bytes(&raw)
                    .map_err(|err| overlay_err(format!("规范化 {} 失败: {err}", e.rel)))?;
                let ingested = store
                    .ingest_canonical(&canon.canonical_bytes)
                    .map_err(|e| OverlayError {
                        code: e.code,
                        message: e.message,
                    })?;
                let language = detect_language_from_path(&e.rel);
                store
                    .ensure_parsed(&canon.canonical_bytes, &language)
                    .map_err(|e| OverlayError {
                        code: e.code,
                        message: e.message,
                    })?;
                outcomes.push((
                    e.path_id,
                    Outcome::Upsert {
                        blob_id: ingested.blob_id,
                        mtime_ns,
                        size,
                    },
                ));
                reread += 1;
            }
        }
    }

    // 4. 单锁事务：应用结果 + 剪除不在变化集合中的旧行（已提交/已还原）
    let mut pruned: usize = 0;
    {
        let mut conn = store.conn().lock().expect("blob store 连接锁");
        conn.execute_batch("BEGIN IMMEDIATE").map_err(overlay_sql)?;
        let result = (|| -> Result<(), OverlayError> {
            for (path_id, outcome) in &outcomes {
                match outcome {
                    Outcome::Skip => {}
                    Outcome::Delete => {
                        upsert_overlay_row(&conn, workspace_id, *path_id, None, 0, 0)?;
                    }
                    Outcome::Upsert {
                        blob_id,
                        mtime_ns,
                        size,
                    } => {
                        upsert_overlay_row(
                            &conn,
                            workspace_id,
                            *path_id,
                            Some(*blob_id),
                            *mtime_ns,
                            *size,
                        )?;
                    }
                }
            }
            let keep_json = json_string_array(&changes);
            let n = conn
                .execute(
                    "DELETE FROM overlay_entries WHERE workspace_id = ?1 AND path_id NOT IN
                     (SELECT path_id FROM paths WHERE rel_path IN (SELECT value FROM json_each(?2)))",
                    params![workspace_id, keep_json],
                )
                .map_err(overlay_sql)?;
            pruned = n;
            Ok(())
        })();
        match result {
            Ok(()) => conn.execute_batch("COMMIT").map_err(overlay_sql)?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        }
    }

    // 5. overlay_hash（披露 3）：排序后 path\0blob_hash 或 ""\n
    let overlay_hash = {
        let conn = store.conn().lock().expect("blob store 连接锁");
        let mut stmt = conn
            .prepare(
                "SELECT p.rel_path, COALESCE(b.blob_hash, '')
                 FROM overlay_entries o
                 JOIN paths p ON p.path_id = o.path_id
                 LEFT JOIN blobs b ON b.blob_id = o.blob_id
                 WHERE o.workspace_id = ?1
                 ORDER BY p.rel_path",
            )
            .map_err(overlay_sql)?;
        let rows = stmt
            .query_map([workspace_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(overlay_sql)?;
        let mut hasher = Sha256::new();
        for row in rows {
            let (path, hash) = row.map_err(overlay_sql)?;
            hasher.update(path.as_bytes());
            hasher.update(b"\0");
            hasher.update(hash.as_bytes());
            hasher.update(b"\n");
        }
        format!("{:x}", hasher.finalize())
    };

    Ok(OverlayRefresh {
        workspace_id,
        overlay_hash,
        reread,
        skipped,
        deleted,
        pruned,
    })
}

/// mtime → unix ns（早于 epoch 归 0）。
fn mtime_ns(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

/// INSERT OR IGNORE paths 并返回 path_id。
fn upsert_path(conn: &Connection, rel: &str) -> Result<i64, OverlayError> {
    conn.execute(
        "INSERT OR IGNORE INTO paths(rel_path) VALUES (?1)",
        params![rel],
    )
    .map_err(overlay_sql)?;
    conn.query_row(
        "SELECT path_id FROM paths WHERE rel_path = ?1",
        params![rel],
        |r| r.get(0),
    )
    .map_err(overlay_sql)
}

/// upsert overlay 行（删除语义 blob_id=NULL，mtime/size 记 0）。
fn upsert_overlay_row(
    conn: &Connection,
    workspace_id: i64,
    path_id: i64,
    blob_id: Option<i64>,
    mtime_ns: i64,
    size: i64,
) -> Result<(), OverlayError> {
    conn.execute(
        "INSERT INTO overlay_entries
             (workspace_id, path_id, blob_id, observed_mtime_ns, observed_size)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(workspace_id, path_id) DO UPDATE SET
             blob_id = excluded.blob_id,
             observed_mtime_ns = excluded.observed_mtime_ns,
             observed_size = excluded.observed_size",
        params![workspace_id, path_id, blob_id, mtime_ns, size],
    )
    .map_err(overlay_sql)?;
    Ok(())
}

/// 字符串数组 → JSON 数组字面量（用于 json_each；转义 `\` 与 `"`）。
fn json_string_array(items: &[String]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|p| format!(
                "\"{}\"",
                p.replace('\\', "\\\\").replace('"', "\\\"")
            ))
            .collect::<Vec<_>>()
            .join(",")
    )
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::process::Command;

    /// `git status --porcelain=v1 -z --untracked-files=all` 的原始记录（NUL 分隔，
    /// 路径不被引号包裹），供与 [`worktree_status`] 做逐行对拍。
    fn git_porcelain_v1_z(root: &Path) -> Vec<String> {
        let out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args([
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
            ])
            .output()
            .expect("git status");
        assert!(
            out.status.success(),
            "git status 失败: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mut records: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split('\0')
            .filter(|record| !record.is_empty())
            .map(str::to_string)
            .collect();
        records.sort();
        records
    }

    /// 语义对拍：未跟踪 / 修改 / 删除 / 暂存 / intent-to-add / 忽略 /
    /// 空格路径，`worktree_status` 必须与 `git status --porcelain=v1` 逐行一致。
    #[test]
    fn worktree_status_matches_git_porcelain_v1() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, ".gitignore", "*.tmp\n");
        write_file(&root, "main.rs", "fn main() {}\n");
        write_file(&root, "goner.rs", "fn gone() {}\n");
        write_file(&root, "space name.rs", "fn spaced() {}\n");
        commit_all(&root, "init");

        // 同一路径既有暂存又有工作区改动（`MM`）
        write_file(&root, "main.rs", "fn main() { 1 }\n");
        git(&root, &["add", "main.rs"]);
        write_file(&root, "main.rs", "fn main() { 2 }\n");
        // 工作区删除、暂存新增、未跟踪、intent-to-add、被忽略
        fs::remove_file(root.join("goner.rs")).expect("rm");
        write_file(&root, "staged.rs", "fn staged() {}\n");
        git(&root, &["add", "staged.rs"]);
        write_file(&root, "untracked.py", "x = 1\n");
        write_file(&root, "ita.rs", "fn ita() {}\n");
        git(&root, &["add", "-N", "ita.rs"]);
        write_file(&root, "noise.tmp", "ignored\n");

        let actual: Vec<String> = {
            let mut lines: Vec<String> = worktree_status(&root)
                .expect("worktree_status")
                .iter()
                .map(StatusEntry::porcelain_v1_line)
                .collect();
            lines.sort();
            lines
        };
        assert_eq!(actual, git_porcelain_v1_z(&root));
        assert!(
            !actual.iter().any(|line| line.ends_with("noise.tmp")),
            "忽略文件不得进入状态集合"
        );
    }

    /// 非 git 目录 fail-closed（E_OVERLAY_FAILED）
    #[test]
    fn worktree_status_non_git_dir_errors() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("plain");
        fs::create_dir_all(&root).expect("mkdir");
        let err = worktree_status(&root).unwrap_err();
        assert_eq!(err.code, E_OVERLAY_FAILED);
    }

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
        fs::create_dir_all(root).expect("mkdir");
        git(root, &["init", "-q"]);
        git(root, &["config", "user.email", "t@example.com"]);
        git(root, &["config", "user.name", "t"]);
    }

    fn commit_all(root: &Path, msg: &str) {
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", msg]);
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

    fn overlay_paths(store: &BlobStore, workspace_id: i64) -> Vec<(String, Option<i64>)> {
        let conn = store.conn().lock().expect("锁");
        let mut stmt = conn
            .prepare(
                "SELECT p.rel_path, o.blob_id FROM overlay_entries o
                 JOIN paths p ON p.path_id = o.path_id
                 WHERE o.workspace_id = ?1 ORDER BY p.rel_path",
            )
            .expect("prepare");
        let rows = stmt
            .query_map([workspace_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .expect("query");
        rows.map(|x| x.expect("row")).collect()
    }

    /// untracked 新增 + 已跟踪修改 → overlay 两行 blob 非 NULL（Req 7.3）
    #[test]
    fn overlay_tracks_untracked_and_modified() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        commit_all(&root, "init");
        // 修改已跟踪 + 新增 untracked
        write_file(&root, "main.rs", "fn main() { 1 }\n");
        write_file(&root, "new.py", "x = 1\n");
        let r = refresh_overlay(&store, &root, 7, &rules()).expect("refresh");
        assert_eq!(r.reread, 2);
        let rows = overlay_paths(&store, 7);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|(_, b)| b.is_some()), "修改/新增均非 NULL");
        let paths: Vec<&String> = rows.iter().map(|(p, _)| p).collect();
        assert!(paths.contains(&&"main.rs".to_string()));
        assert!(paths.contains(&&"new.py".to_string()));
    }

    /// 磁盘删除 → blob=NULL（删除语义）
    #[test]
    fn overlay_tracks_deletion() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        write_file(&root, "gone.rs", "fn gone() {}\n");
        commit_all(&root, "init");
        fs::remove_file(root.join("gone.rs")).expect("rm");
        let r = refresh_overlay(&store, &root, 7, &rules()).expect("refresh");
        assert_eq!(r.deleted, 1);
        let rows = overlay_paths(&store, 7);
        assert_eq!(rows, vec![("gone.rs".to_string(), None)]);
    }

    /// 已提交/已还原路径从 overlay 剪除（delete_overlay_rows_not_in）
    #[test]
    fn overlay_prunes_committed_paths() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        commit_all(&root, "init");
        write_file(&root, "new.py", "x = 1\n");
        refresh_overlay(&store, &root, 7, &rules()).expect("refresh1");
        assert_eq!(overlay_paths(&store, 7).len(), 1);
        // 提交 new.py 后刷新：不再相对 base 变化 → 剪除
        commit_all(&root, "add new.py");
        let r = refresh_overlay(&store, &root, 7, &rules()).expect("refresh2");
        assert_eq!(r.pruned, 1, "已提交路径被剪除");
        assert!(overlay_paths(&store, 7).is_empty());
    }

    /// Req 7.4：mtime 与 size 未变 → 跳过重读（blob_id 不变）
    #[test]
    fn overlay_mtime_size_skip() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        commit_all(&root, "init");
        write_file(&root, "main.rs", "fn changed() {}\n");
        let r1 = refresh_overlay(&store, &root, 7, &rules()).expect("refresh1");
        assert_eq!(r1.reread, 1);
        let before = overlay_paths(&store, 7);
        // 同长度不同内容 + 恢复原 mtime → 跳过重读
        let path = root.join("main.rs");
        let meta = fs::metadata(&path).expect("stat");
        write_file(&root, "main.rs", "fn fakedxy() {}\n"); // 同长度（16 字节）
        let f = fs::File::options().write(true).open(&path).expect("open");
        f.set_modified(meta.modified().expect("mtime")).expect("set mtime");
        drop(f);
        let r2 = refresh_overlay(&store, &root, 7, &rules()).expect("refresh2");
        assert_eq!(r2.skipped, 1, "mtime+size 未变跳过重读");
        assert_eq!(r2.reread, 0);
        assert_eq!(overlay_paths(&store, 7), before, "blob_id 不变");
    }

    /// 忽略规则与语言过滤生效（Req 7.3）
    #[test]
    fn overlay_ignored_and_language_filtered() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        commit_all(&root, "init");
        write_file(&root, "debug.log", "noise\n");
        write_file(&root, "data.unknownext", "???");
        let r = refresh_overlay(&store, &root, 7, &rules()).expect("refresh");
        assert_eq!(r.reread, 0, "过滤后无变化路径");
        assert!(overlay_paths(&store, 7).is_empty());
    }

    /// overlay_hash 内容敏感
    #[test]
    fn overlay_hash_changes_with_content() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        commit_all(&root, "init");
        write_file(&root, "main.rs", "fn a() {}\n");
        let r1 = refresh_overlay(&store, &root, 7, &rules()).expect("refresh1");
        write_file(&root, "main.rs", "fn bbbbb() {}\n");
        let r2 = refresh_overlay(&store, &root, 7, &rules()).expect("refresh2");
        assert_ne!(r1.overlay_hash, r2.overlay_hash, "内容变 → hash 变");
    }

    /// 非 git 目录报错（E_OVERLAY_FAILED）
    #[test]
    fn non_git_dir_errors() {
        let (dir, store) = temp_store();
        let root = dir.path().join("plain-ws");
        fs::create_dir_all(&root).expect("mkdir");
        let err = refresh_overlay(&store, &root, 7, &rules()).unwrap_err();
        assert_eq!(err.code, E_OVERLAY_FAILED);
    }
}
