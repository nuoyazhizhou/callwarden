//! 文件正文三级回源（`codegraph-cutover-plan.md` §9 决策 2，CG-C1）。
//!
//! `blobs` / `file_contents` **不存正文**（与 legacy 一致，G2 已更正为非缺口），
//! 正文读取顺序固定为：
//!
//! 1. ① workspace 磁盘当前文件；
//! 2. ② `git show <commit>:<path>`（gix 对象库读取，零子进程）；
//! 3. ③ CAS（`cas.db`）。
//!
//! 符号正文 = 文件正文 + `[start_line, end_line]` 行范围重切。
//!
//! # 事实约束（precheck 已冻结，禁止在实现内重开方案）
//!
//! `cas_file_cache` 在 legacy（`db/cas_schema.py`）与 graph（`daemon/cas.rs`
//! 的 `CAS_SCHEMA_DDL_GRAPH`）两版 DDL 中均**没有正文列**，也没有
//! path → content_hash 映射列；CAS 是增量解析缓存而非权威全文库。因此：
//!
//! - **文件正文**第 ③ 级为结构性 miss：只能查询 `cas_file_cache` 并如实报告
//!   原因，不得拼接符号正文伪造整文件（会破坏逐字节相等验收）；
//! - **符号正文**第 ③ 级可真实命中：`blob_symbols.symbol_hash` 与
//!   `cas_symbol_contents.content_hash` 同口径（`compute_symbol_content_hash`）。
//!
//! # 挂载方式
//!
//! 经 `#[path]` 从 `fs_handlers.rs` 内联挂载（与 `build_flight` / `build_journal`
//! 同式）：`daemon/mod.rs` 不在本任务所有权白名单内。

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

use crate::daemon::dispatch::DaemonRpcError;
use crate::daemon::git_repo;
use crate::daemon::workspace::validate_owned_path_any;

use super::{anchor_path_to_root, ensure_root_containment};

// ============================================
// 正文来源
// ============================================

/// 正文命中来源（三级回源的可观测标注）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodySource {
    /// ① workspace 磁盘当前文件
    Disk,
    /// ② `git show <commit>:<path>`
    Git,
    /// ③ CAS（`cas.db`）
    Cas,
}

impl BodySource {
    /// 稳定字符串表示（响应字段 `content_source`）。
    pub fn as_str(self) -> &'static str {
        match self {
            BodySource::Disk => "disk",
            BodySource::Git => "git",
            BodySource::Cas => "cas",
        }
    }
}

// ============================================
// 路径解析（历史版本读取允许文件不存在）
// ============================================

/// 归一化为跨平台可比较的路径字符串（正斜杠、去 verbatim 前缀、盘符小写）。
fn normalize_for_compare(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").map(str::to_string).unwrap_or(s);
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let mut owned = s.clone();
        owned[..1].make_ascii_lowercase();
        return owned;
    }
    s
}

/// 把 `file_path` 解析为 workspace 根内相对路径（用于三级回源）。
///
/// 与 `resolve_owned_path` 的差异：**文件不存在也允许**（历史版本/已删除文件
/// 走 git/CAS）。安全边界不放松：
/// - 已存在：沿用 `validate_owned_path_any`（canonicalize + owner ACL）+
///   `ensure_root_containment`（组件级根内校验）；
/// - 不存在：纯词法归一后做根内前缀校验，并拒绝 `.` / `..` / 空段（阻断穿越）。
pub fn resolve_read_relative(
    root: &Path,
    peer_uid: u32,
    file_path: &str,
) -> Result<String, DaemonRpcError> {
    let anchored = anchor_path_to_root(root, file_path);
    let root_real = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());

    // ① 已存在：走既有 owner + 根内校验（热路径语义不变），再从真实路径求相对路径。
    if Path::new(&anchored).exists() {
        let real = validate_owned_path_any(&anchored, peer_uid)?;
        ensure_root_containment(&root_real, &real)?;
        let rel = Path::new(&real)
            .strip_prefix(&root_real)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .map_err(|_| {
                DaemonRpcError::new(
                    "path_escape",
                    format!("路径不在 workspace 根内: {anchored}"),
                )
            })?;
        return Ok(rel);
    }

    // ② 不存在（历史版本）：纯词法校验，仍然 fail-closed。
    let root_norm = normalize_for_compare(&root_real);
    let target_norm = normalize_for_compare(Path::new(&anchored));
    let rel = target_norm
        .strip_prefix(&format!("{root_norm}/"))
        .ok_or_else(|| {
            DaemonRpcError::new("path_escape", format!("路径不在 workspace 根内: {anchored}"))
        })?;
    if rel
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Err(DaemonRpcError::new(
            "path_escape",
            format!("路径含非法段: {anchored}"),
        ));
    }
    Ok(rel.to_string())
}

// ============================================
// 三级回源
// ============================================

/// 默认 CAS 库路径：与 codegraph 单库同目录的 `cas.db`
/// （`CALLWARDEN_CAS_DB` 环境变量优先，供隔离部署/测试覆盖）。
pub fn default_cas_db_path() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("CALLWARDEN_CAS_DB") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    let codegraph = crate::daemon::config::default_codegraph_db_path();
    let parent = codegraph.parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    Some(parent.join("cas.db"))
}

/// 文件正文三级回源（§9 决策 2 的固定顺序）。
///
/// `commit` 为 `Some` 时读取历史版本（跳过①磁盘当前态）；`None` 时先读磁盘。
/// 三级全 miss 返回 `file_read_failed`，错误信息逐级列出失败原因。
pub fn read_file_body_tiered(
    root: &Path,
    rel_path: &str,
    commit: Option<&str>,
    cas_db: Option<&Path>,
) -> Result<(String, BodySource), DaemonRpcError> {
    let mut attempts: Vec<String> = Vec::new();

    // ① 磁盘当前文件（显式 commit 时不得用当前态冒充历史版本）
    if commit.is_none() {
        let disk = root.join(rel_path);
        match std::fs::read_to_string(&disk) {
            Ok(content) => return Ok((content, BodySource::Disk)),
            Err(err) => attempts.push(format!("disk({}): {err}", disk.display())),
        }
    }

    // ② git show <commit>:<path>
    let rev = commit.unwrap_or("HEAD");
    match read_file_body_from_git(root, rel_path, rev) {
        Ok(content) => return Ok((content, BodySource::Git)),
        Err(reason) => attempts.push(format!("git({rev}:{rel_path}): {reason}")),
    }

    // ③ CAS（文件正文结构性 miss，见模块级事实约束）
    match cas_db {
        Some(db) => match cas_file_body_miss_reason(db) {
            Ok(reason) => attempts.push(format!("cas({}): {reason}", db.display())),
            Err(reason) => attempts.push(format!("cas({}): {reason}", db.display())),
        },
        None => attempts.push("cas: 未配置 cas.db 路径".to_string()),
    }

    Err(DaemonRpcError::new(
        "file_read_failed",
        format!("三级回源均未命中：{}", attempts.join(" | ")),
    ))
}

/// ② 级实现：在指定 revision 的 tree 中定位路径并读回 blob 字节。
fn read_file_body_from_git(root: &Path, rel_path: &str, rev: &str) -> Result<String, String> {
    let wanted = rel_path.replace('\\', "/");
    let (tree_sha, _object_format) =
        git_repo::resolve_tree(root, rev).map_err(|err| err.to_string())?;
    let leaves = git_repo::list_tree(root, &tree_sha).map_err(|err| err.to_string())?;
    let oid = leaves
        .iter()
        .find(|leaf| leaf.path == wanted)
        .map(|leaf| leaf.oid.clone())
        .ok_or_else(|| format!("revision {rev} 的 tree 不含路径 {wanted}"))?;
    let mut blobs = git_repo::read_blobs(root, &[oid]).map_err(|err| err.to_string())?;
    let (_, bytes) = blobs
        .pop()
        .ok_or_else(|| "git 对象读取返回空结果".to_string())?;
    String::from_utf8(bytes).map_err(|err| format!("正文非 UTF-8: {err}"))
}

/// ③ 级探测：返回**文件正文结构性 miss 的原因**（不伪造正文）。
///
/// 查询 `cas_file_cache` 的 ready 行数，用于区分「cas.db 不存在/不可读」与
/// 「表存在但无正文列」两类事实。
pub fn cas_file_body_miss_reason(db: &Path) -> Result<String, String> {
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| format!("打开失败: {err}"))?;
    let ready: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cas_file_cache WHERE state = 'ready'",
            [],
            |row| row.get(0),
        )
        .map_err(|err| format!("查询 cas_file_cache 失败: {err}"))?;
    Ok(format!(
        "cas_file_cache 无正文列且无 path→content_hash 映射（ready 行 {ready}），文件正文不可重建"
    ))
}

// ============================================
// 符号正文（graph 路径）
// ============================================

/// 目标库是否含 graph K 层表（`blob_symbols`）。
pub fn table_present(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |row| row.get::<_, i64>(0),
    )
    .map(|count| count > 0)
    .unwrap_or(false)
}

/// 1-based 闭区间行切片（符号正文 = 文件正文 + 行范围重切）。
pub fn slice_lines(body: &str, start_line: i64, end_line: i64) -> String {
    let start = start_line.max(1) as usize;
    let end = end_line.max(start_line).max(1) as usize;
    body.lines()
        .skip(start - 1)
        .take(end.saturating_sub(start) + 1)
        .collect::<Vec<_>>()
        .join("\n")
}

/// 从 graph.db 读取符号正文：文件正文重切优先，CAS `cas_symbol_contents` 兜底。
///
/// 返回 `None` 表示目标库/符号不存在（调用方按 legacy 语义返回 `null`）。
pub fn read_symbol_body_from_graph(
    conn: &Connection,
    root: &Path,
    rel_path: &str,
    symbol_name: &str,
    cas_db: Option<&Path>,
) -> Result<Option<Value>, DaemonRpcError> {
    let found: Option<(String, String, i64, i64)> = conn
        .query_row(
            "SELECT bs.symbol_hash, bs.local_qualified_name, bs.start_line, bs.end_line
             FROM blob_symbols bs
             JOIN blob_parses bp ON bp.parse_id = bs.parse_id AND bp.status = 'ok'
             JOIN snapshot_entries e ON e.blob_id = bp.blob_id
             JOIN paths p ON p.path_id = e.path_id
             WHERE replace(p.rel_path, '\\', '/') = ?1
               AND (bs.name = ?2 OR bs.local_qualified_name = ?2)
             ORDER BY bs.start_line ASC, bp.parse_id DESC
             LIMIT 1",
            rusqlite::params![rel_path, symbol_name],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(|err| DaemonRpcError::internal_error(format!("graph 符号定位失败: {err}")))?;
    let Some((symbol_hash, qualified_name, start_line, end_line)) = found else {
        return Ok(None);
    };

    // 主路径：文件正文 + [start_line, end_line] 重切。
    let body_result = read_file_body_tiered(root, rel_path, None, cas_db);
    if let Ok((body, _source)) = &body_result {
        return Ok(Some(json!({
            "qualified_name": qualified_name,
            "content": slice_lines(body, start_line, end_line),
            "start_line": start_line,
            "end_line": end_line,
            "content_source": "file_body",
        })));
    }

    // ③ CAS 兜底：symbol_hash → cas_symbol_contents.content。
    if let Some(db) = cas_db {
        if let Some(content) = cas_symbol_content(db, &symbol_hash)? {
            return Ok(Some(json!({
                "qualified_name": qualified_name,
                "content": content,
                "start_line": start_line,
                "end_line": end_line,
                "content_source": BodySource::Cas.as_str(),
            })));
        }
    }

    // 文件正文与 CAS 均 miss：保留三级回源的失败原因（不降级为静默 null）。
    body_result.map(|_| None)
}

/// CAS 符号正文查询（`cas_symbol_contents.content_hash` 与 `blob_symbols.symbol_hash` 同口径）。
fn cas_symbol_content(db: &Path, symbol_hash: &str) -> Result<Option<String>, DaemonRpcError> {
    if !db.exists() {
        return Ok(None);
    }
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| DaemonRpcError::internal_error(format!("打开 cas.db 失败: {err}")))?;
    conn.query_row(
        "SELECT content FROM cas_symbol_contents WHERE content_hash = ?1",
        [symbol_hash],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(|err| DaemonRpcError::internal_error(format!("查询 cas_symbol_contents 失败: {err}")))
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    /// 最小 graph schema（仅本模块查询涉及的表）。
    fn graph_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch(
            "CREATE TABLE snapshots (
                 snapshot_id INTEGER PRIMARY KEY,
                 repo_id INTEGER NOT NULL,
                 commit_sha TEXT,
                 tree_sha TEXT NOT NULL,
                 manifest_hash TEXT NOT NULL,
                 ignore_rules_hash TEXT NOT NULL,
                 created_at REAL NOT NULL
             );
             CREATE TABLE paths (
                 path_id INTEGER PRIMARY KEY,
                 rel_path TEXT NOT NULL UNIQUE
             );
             CREATE TABLE snapshot_entries (
                 snapshot_id INTEGER NOT NULL,
                 path_id INTEGER NOT NULL,
                 blob_id INTEGER NOT NULL,
                 mode INTEGER NOT NULL,
                 PRIMARY KEY(snapshot_id, path_id)
             );
             CREATE TABLE blob_parses (
                 parse_id INTEGER PRIMARY KEY,
                 blob_id INTEGER NOT NULL,
                 language TEXT NOT NULL,
                 parser_fingerprint TEXT NOT NULL,
                 status TEXT NOT NULL,
                 failure_reason TEXT
             );
             CREATE TABLE blob_symbols (
                 parse_id INTEGER NOT NULL,
                 local_id INTEGER NOT NULL,
                 symbol_hash TEXT NOT NULL,
                 name TEXT NOT NULL,
                 local_qualified_name TEXT NOT NULL,
                 lexical_parent_local_id INTEGER,
                 kind TEXT NOT NULL,
                 visibility TEXT NOT NULL,
                 start_line INTEGER NOT NULL,
                 end_line INTEGER NOT NULL,
                 start_col INTEGER NOT NULL,
                 end_col INTEGER NOT NULL,
                 signature TEXT NOT NULL,
                 depth INTEGER NOT NULL,
                 PRIMARY KEY(parse_id, local_id)
             );",
        )
        .expect("graph fixture schema");
        conn
    }

    /// 最小 CAS schema（仅 `cas_file_cache` / `cas_symbol_contents`）。
    fn cas_conn(path: &Path) {
        let conn = Connection::open(path).expect("cas 库");
        conn.execute_batch(
            "CREATE TABLE cas_file_cache (
                 cas_key TEXT PRIMARY KEY,
                 content_hash TEXT NOT NULL,
                 language TEXT NOT NULL,
                 file_size INTEGER DEFAULT 0,
                 total_lines INTEGER DEFAULT 0,
                 parser_version TEXT NOT NULL,
                 callwarden_version TEXT NOT NULL,
                 extraction_config_version TEXT NOT NULL,
                 abi_version TEXT NOT NULL,
                 input_abi_version TEXT NOT NULL,
                 state TEXT NOT NULL DEFAULT 'ready',
                 parsed_at REAL NOT NULL
             );
             CREATE TABLE cas_symbol_contents (
                 content_hash TEXT PRIMARY KEY,
                 content TEXT NOT NULL
             );",
        )
        .expect("cas schema");
    }

    #[test]
    fn disk_tier_is_byte_equal_and_reports_source() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let body = "fn alpha() {\n    1\n}\n";
        std::fs::write(tmp.path().join("a.rs"), body).expect("写文件");

        let (content, source) =
            read_file_body_tiered(tmp.path(), "a.rs", None, None).expect("磁盘命中");
        assert_eq!(source, BodySource::Disk);
        assert_eq!(content, body, "磁盘级必须与落盘字节逐字节相等");
        assert_eq!(source.as_str(), "disk");
    }

    #[test]
    fn git_tier_reads_committed_content_when_worktree_file_missing() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        let git = crate::daemon::git_repo::tests::git;
        git(&root, &["init", "-q"]);
        std::fs::write(root.join("a.rs"), "fn from_git() {}\n").expect("写文件");
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-q", "-m", "fixture"]);
        // 工作树删除：① 级必然 miss，② 级从 git 对象库读回
        std::fs::remove_file(root.join("a.rs")).expect("删除工作树文件");

        let (content, source) =
            read_file_body_tiered(&root, "a.rs", None, None).expect("git 命中");
        assert_eq!(source, BodySource::Git);
        assert_eq!(content, "fn from_git() {}\n");
    }

    #[test]
    fn explicit_commit_skips_disk_current_state() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        let git = crate::daemon::git_repo::tests::git;
        git(&root, &["init", "-q"]);
        std::fs::write(root.join("a.rs"), "fn old() {}\n").expect("写文件");
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-q", "-m", "old"]);
        // 工作树改成新内容：显式 commit=HEAD 必须仍然读提交态
        std::fs::write(root.join("a.rs"), "fn current() {}\n").expect("改文件");

        let (content, source) =
            read_file_body_tiered(&root, "a.rs", Some("HEAD"), None).expect("git 命中");
        assert_eq!(source, BodySource::Git);
        assert_eq!(content, "fn old() {}\n", "历史读取不得用磁盘当前态冒充");
    }

    #[test]
    fn file_body_cas_tier_reports_structural_miss() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let cas_path = tmp.path().join("cas.db");
        cas_conn(&cas_path);

        let reason = cas_file_body_miss_reason(&cas_path).expect("可打开");
        assert!(reason.contains("无正文列"), "必须如实报告结构性 miss: {reason}");
        assert!(reason.contains("ready 行 0"), "应报告 ready 行数: {reason}");

        // 三级全 miss 的错误必须包含三级来源
        let empty_root = tmp.path().join("empty");
        std::fs::create_dir_all(&empty_root).expect("建目录");
        let err = read_file_body_tiered(&empty_root, "missing.rs", None, Some(&cas_path))
            .expect_err("三级均应 miss");
        let message = format!("{err}");
        assert!(message.contains("disk("), "错误应含磁盘级原因: {message}");
        assert!(message.contains("git("), "错误应含 git 级原因: {message}");
        assert!(message.contains("cas("), "错误应含 CAS 级原因: {message}");
    }

    #[test]
    fn slice_lines_is_one_based_inclusive() {
        let body = "l1\nl2\nl3\nl4\n";
        assert_eq!(slice_lines(body, 2, 3), "l2\nl3");
        assert_eq!(slice_lines(body, 1, 1), "l1");
        assert_eq!(slice_lines(body, 4, 9), "l4");
        assert_eq!(slice_lines(body, 0, 1), "l1", "start<1 必须夹到 1");
    }

    #[test]
    fn graph_symbol_body_uses_file_slice() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path();
        std::fs::write(
            root.join("a.rs"),
            "fn alpha() {}\nfn beta() {\n    42\n}\n",
        )
        .expect("写文件");
        let conn = graph_conn();
        conn.execute_batch(
            "INSERT INTO snapshots VALUES (1, 1, 'c1', 't1', 'm1', 'r1', 1.0);
             INSERT INTO paths VALUES (1, 'a.rs');
             INSERT INTO snapshot_entries VALUES (1, 1, 10, 33188);
             INSERT INTO blob_parses VALUES (1, 10, 'rust', 'fp', 'ok', NULL);
             INSERT INTO blob_symbols VALUES
                 (1, 1, 'hash-alpha', 'alpha', 'a.alpha', NULL, 'function', 'public',
                  1, 1, 0, 0, 'fn alpha()', 0),
                 (1, 2, 'hash-beta', 'beta', 'a.beta', NULL, 'function', 'public',
                  2, 4, 0, 0, 'fn beta()', 0);",
        )
        .expect("graph fixture");

        let value = read_symbol_body_from_graph(&conn, root, "a.rs", "beta", None)
            .expect("graph 读取")
            .expect("符号存在");
        assert_eq!(value["qualified_name"], "a.beta");
        assert_eq!(value["content"], "fn beta() {\n    42\n}");
        assert_eq!(value["start_line"], 2);
        assert_eq!(value["end_line"], 4);
        assert_eq!(value["content_source"], "file_body");

        // 未知符号 → None（调用方按 legacy null 语义返回）
        assert!(read_symbol_body_from_graph(&conn, root, "a.rs", "gamma", None)
            .expect("查询")
            .is_none());
    }

    #[test]
    fn graph_symbol_body_falls_back_to_cas_symbol_content() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("ws");
        std::fs::create_dir_all(&root).expect("建目录");
        // 工作树无文件、非 git 仓库 ⇒ 文件正文三级全 miss
        let cas_path = tmp.path().join("cas.db");
        cas_conn(&cas_path);
        let cas = Connection::open(&cas_path).expect("cas 库");
        cas.execute(
            "INSERT INTO cas_symbol_contents (content_hash, content) VALUES (?1, ?2)",
            rusqlite::params!["hash-beta", "fn beta() { cas }"],
        )
        .expect("写 CAS 正文");

        let conn = graph_conn();
        conn.execute_batch(
            "INSERT INTO snapshots VALUES (1, 1, 'c1', 't1', 'm1', 'r1', 1.0);
             INSERT INTO paths VALUES (1, 'a.rs');
             INSERT INTO snapshot_entries VALUES (1, 1, 10, 33188);
             INSERT INTO blob_parses VALUES (1, 10, 'rust', 'fp', 'ok', NULL);
             INSERT INTO blob_symbols VALUES
                 (1, 1, 'hash-beta', 'beta', 'a.beta', NULL, 'function', 'public',
                  2, 4, 0, 0, 'fn beta()', 0);",
        )
        .expect("graph fixture");

        let value = read_symbol_body_from_graph(
            &conn,
            &root,
            "a.rs",
            "beta",
            Some(cas_path.as_path()),
        )
        .expect("graph 读取")
        .expect("符号存在");
        assert_eq!(value["content"], "fn beta() { cas }");
        assert_eq!(value["content_source"], "cas");
    }

    #[test]
    fn resolve_read_relative_rejects_escape() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("ws");
        std::fs::create_dir_all(&root).expect("建目录");
        let root = std::fs::canonicalize(&root).expect("canonicalize");

        let rel = resolve_read_relative(&root, 0, "sub/a.rs").expect("根内相对路径");
        assert_eq!(rel, "sub/a.rs");

        let err = resolve_read_relative(&root, 0, "../outside.rs").expect_err("越根必须拒绝");
        assert_eq!(err.code, "path_escape");
    }
}
