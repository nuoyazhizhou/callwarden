//! build_snapshot —— git 仓库快照构建（tasks.md 13.1 / design §6.2）。
//!
//! 对 git 仓库执行只读命令（`rev-parse` / `ls-tree` / `cat-file`，参数数组
//! 传递、无 shell 拼接，Req 7.7），把经忽略规则与语言过滤后的文件集写入
//! graph.db 的 `snapshots` / `paths` / `snapshot_entries`，并经
//! `git_oid_cache` 复用 blob 入库结果。
//!
//! Requirements 覆盖：
//! - **7.1**：同 `(repo, tree_sha, ignore_rules_hash)` ⇒ 同一 `snapshot_id`
//!   （`snapshots` 唯一约束 + 命中即复用，不重复扫描）；
//! - **7.2**：同仓库两个 snapshot 中同内容 ⇒ 同一 `blob_id`（blob 去重 +
//!   `git_oid_cache` 构造性保证）；
//! - **7.5**：跳过 symlink（mode 120000）与 submodule（type=commit /
//!   mode 160000）；
//! - **7.7**：git 只用只读命令。
//!
//! 忽略规则只走 [`IgnoreRules`]（design §6.2：Snapshot_Indexer 是唯一忽略
//! 判定实现）；语言过滤走 `detect_language_from_path`（16 语言扩展名表）。
//!
//! ## 决策披露（交 13.2 / Planner 复核）
//!
//! 1. **manifest_hash 口径**：按 rel_path 排序后逐条
//!    `path \0 blob_hash \0 mode \n` 的 SHA-256（design §5.6 只规定
//!    「路径 + blob + mode 序列哈希」，具体编码为本任务自定，同一实现内稳定）。
//! 2. **git_oid_cache.canon_rules_version**：常量 `"v1"`——规范化管线
//!    （`canonicalize_bytes`）变更时递增，旧缓存自然失效。
//! 3. **hash_algo**：`git rev-parse --show-object-format`（rev-parse 只读
//!    形式，Req 7.7 允许），失败回落 `"sha1"`（旧 git / 默认）。
//! 4. **schedule_parse 同步化**：design 伪代码的 `schedule_parse` 在本任务
//!    内联为同步 `ensure_parsed`——cache 命中但无 parse 行的条目追加一次
//!    `cat-file --batch` 取字节（git 对象库本地读取，代价低）；
//!    `ensure_parsed` 自带 find_parse 快路径，「只为无 blob_parses 行触发」
//!    语义不变。
//! 5. **非 UTF-8 路径**：`ls-tree -z` 原始字节按 lossy UTF-8 解码；非 UTF-8
//!    路径的精确保留归 13.3 fs-scan 路径（披露）。
//! 6. **cat-file 用 LF 头协议**（非 `-Z`）：`<oid> SP <type> SP <size> LF +
//!    content + LF`，不依赖 git ≥ 2.36（7.8 的版本门槛归 13.6 安装器）。

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};

use super::blob_store::{parser_fingerprint, BlobStore, ParseOutcome};
use crate::canonicalize::canonicalize_bytes;
use crate::daemon::ignore_rules::IgnoreRules;
use crate::daemon::replicator::detect_language_from_path;

// ============================================
// 错误
// ============================================

/// git 只读命令执行失败（非仓库 / 命令不存在 / 退出码非零）。
pub const E_SNAPSHOT_GIT_FAILED: &str = "E_SNAPSHOT_GIT_FAILED";
/// graph.db 写入失败。
pub const E_SNAPSHOT_STORE_FAILED: &str = "E_SNAPSHOT_STORE_FAILED";

/// snapshot 构建失败。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct SnapshotGitError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

fn store_err(e: rusqlite::Error) -> SnapshotGitError {
    SnapshotGitError {
        code: E_SNAPSHOT_STORE_FAILED.to_string(),
        message: format!("snapshot SQL 失败: {e}"),
    }
}

pub(crate) fn git_err(message: String) -> SnapshotGitError {
    SnapshotGitError {
        code: E_SNAPSHOT_GIT_FAILED.to_string(),
        message,
    }
}

// ============================================
// 数据结构
// ============================================

/// `git_oid_cache` 的规范化管线版本（披露 2）。
pub const CANON_RULES_VERSION: &str = "v1";

/// symlink 模码（git ls-tree）。
const MODE_SYMLINK: &str = "120000";
/// submodule（gitlink）模码。
const MODE_GITLINK: &str = "160000";

/// build_snapshot 结果。
#[derive(Debug, Clone)]
pub struct SnapshotBuild {
    /// `snapshots.snapshot_id`
    pub snapshot_id: i64,
    /// `git rev-parse <commit>^{tree}` 的 tree sha
    pub tree_sha: String,
    /// 条目清单哈希（披露 1）
    pub manifest_hash: String,
    /// 入库条目数（过滤后）
    pub entry_count: usize,
    /// 本次新入库的 blob 数
    pub blobs_ingested: usize,
    /// `git_oid_cache` 命中数（避免重复 ingest）
    pub git_oid_cache_hits: usize,
    /// 本次新产生的 parse 行数
    pub parses_new: usize,
    /// 是否命中已有 snapshot 直接复用（Req 7.1）
    pub reused: bool,
}

/// ls-tree 解析条目。
#[derive(Debug, Clone)]
struct LsEntry {
    mode: String,
    kind: String,
    oid: String,
    path: String,
}

/// 过滤后的构建条目。
#[derive(Debug, Clone)]
struct BuildEntry {
    path: String,
    mode: String,
    oid: String,
    blob_id: i64,
    language: String,
}

// ============================================
// 主入口
// ============================================

/// `build_snapshot(repo, commit, rules)`（design §6.2）。
///
/// - `repo_root`：git 仓库工作根（只读命令的 `-C` 目录）；
/// - `repo_id`：`repos.repo_id`（注册归 13.4）；
/// - `commit`：任意 tree-ish（commit / branch / tag / tree sha）；
/// - `rules`：忽略规则集（唯一忽略判定实现，design §6.2）。
///
/// 同一 `(repo_id, tree_sha, ignore_rules_hash)` 已有 snapshot 时直接复用
/// （Req 7.1），不重复执行 ls-tree / cat-file。
pub fn build_snapshot(
    store: &BlobStore,
    repo_root: &Path,
    repo_id: i64,
    commit: &str,
    rules: &IgnoreRules,
) -> Result<SnapshotBuild, SnapshotGitError> {
    // 1. tree sha（只读 rev-parse）
    let tree = run_git(
        repo_root,
        &["rev-parse", &format!("{commit}^{{tree}}")],
    )?;

    // 2. 命中已有 snapshot 直接复用（Req 7.1）
    let existing: Option<(i64, String)> = {
        let conn = store.conn().lock().expect("blob store 连接锁");
        query_snapshot_by_tree(&conn, repo_id, &tree, rules.ignore_rules_hash())?
    };
    if let Some((snapshot_id, manifest_hash)) = existing {
        let entry_count = {
            let conn = store.conn().lock().expect("blob store 连接锁");
            conn.query_row(
                "SELECT COUNT(*) FROM snapshot_entries WHERE snapshot_id = ?1",
                params![snapshot_id],
                |r| r.get::<_, i64>(0),
            )
            .map_err(store_err)? as usize
        };
        return Ok(SnapshotBuild {
            snapshot_id,
            tree_sha: tree,
            manifest_hash,
            entry_count,
            blobs_ingested: 0,
            git_oid_cache_hits: 0,
            parses_new: 0,
            reused: true,
        });
    }

    // 3. ls-tree 全量条目（只读），按 type / mode / 忽略规则 / 语言过滤
    let ls = run_git(
        repo_root,
        &["ls-tree", "-r", "-z", "--full-tree", &tree],
    )?;
    let hash_algo = object_format(repo_root);
    let all = parse_ls_tree(ls.as_bytes());
    let mut entries: Vec<(LsEntry, String)> = Vec::new(); // (entry, language)
    for e in all {
        if e.kind != "blob" || e.mode == MODE_SYMLINK || e.mode == MODE_GITLINK {
            continue; // Req 7.5：跳过 symlink 与 submodule
        }
        if rules.is_ignored(&e.path, false) {
            continue; // 忽略规则唯一实现（design §6.2）
        }
        let language = detect_language_from_path(&e.path);
        if language.is_empty() {
            continue; // 语言过滤：非 16 语言扩展名不入索引
        }
        entries.push((e, language));
    }

    // 4. git_oid_cache 查找：命中 → 直接复用 blob_id；未命中 → cat-file 批量
    let mut build_entries: Vec<BuildEntry> = Vec::with_capacity(entries.len());
    let mut misses: Vec<(usize, String)> = Vec::new(); // (entries 下标, oid)
    {
        let conn = store.conn().lock().expect("blob store 连接锁");
        for (idx, (e, _)) in entries.iter().enumerate() {
            let hit = query_git_oid_cache(&conn, &hash_algo, &e.oid);
            match hit {
                Some(blob_id) => {
                    build_entries.push(BuildEntry {
                        path: e.path.clone(),
                        mode: e.mode.clone(),
                        oid: e.oid.clone(),
                        blob_id,
                        language: entries[idx].1.clone(),
                    });
                }
                None => misses.push((idx, e.oid.clone())),
            }
        }
    }

    // 5. cat-file --batch 取未命中 oids 的字节 → 规范化 → ingest + cache
    let miss_oids: Vec<String> = misses.iter().map(|(_, oid)| oid.clone()).collect();
    let bytes_by_oid = cat_file_batch(repo_root, &miss_oids)?;
    let mut canonical_by_oid: Vec<(String, Vec<u8>)> = Vec::with_capacity(misses.len());
    for (idx, oid) in &misses {
        let raw = bytes_by_oid.get(oid).ok_or_else(|| {
            git_err(format!("cat-file 未返回对象 {oid}（ls-tree 与对象库不一致）"))
        })?;
        let canon = canonicalize_bytes(raw)
            .map_err(|e| git_err(format!("规范化失败 {oid}: {e}")))?;
        let ingested = store
            .ingest_canonical(&canon.canonical_bytes)
            .map_err(|e| SnapshotGitError { code: e.code, message: e.message })?;
        {
            let conn = store.conn().lock().expect("blob store 连接锁");
            conn.execute(
                "INSERT OR IGNORE INTO git_oid_cache
                     (hash_algo, git_oid, canon_rules_version, blob_id)
                 VALUES (?1, ?2, ?3, ?4)",
                params![hash_algo, oid, CANON_RULES_VERSION, ingested.blob_id],
            )
            .map_err(store_err)?;
        }
        let (e, language) = &entries[*idx];
        build_entries.push(BuildEntry {
            path: e.path.clone(),
            mode: e.mode.clone(),
            oid: e.oid.clone(),
            blob_id: ingested.blob_id,
            language: language.clone(),
        });
        canonical_by_oid.push((oid.clone(), canon.canonical_bytes));
    }

    // 6. schedule_parse（同步化，披露 4）：cache 未命中的条目字节在手，
    //    直接 ensure_parsed（内部 find_parse 快路径保证至多一次）；
    //    cache 命中但无 parse 行的条目追加一次 cat-file。
    let fp = parser_fingerprint();
    let mut parses_new = 0usize;
    for (oid, canonical) in &canonical_by_oid {
        let language = build_entries
            .iter()
            .find(|b| &b.oid == oid)
            .map(|b| b.language.clone())
            .unwrap_or_default();
        if let ParseOutcome::Parsed { .. } = store
            .ensure_parsed(canonical, &language)
            .map_err(|e| SnapshotGitError { code: e.code, message: e.message })?
        {
            parses_new += 1;
        }
    }
    let reparse_oids: Vec<String> = {
        let conn = store.conn().lock().expect("blob store 连接锁");
        let mut oids = Vec::new();
        for b in &build_entries {
            if canonical_by_oid.iter().any(|(oid, _)| &b.oid == oid) {
                continue; // 已在上一分支解析过（无论结果）
            }
            let has_parse: bool = conn
                .query_row(
                    "SELECT 1 FROM blob_parses
                     WHERE blob_id = ?1 AND language = ?2 AND parser_fingerprint = ?3",
                    params![b.blob_id, b.language, fp],
                    |_| Ok(true),
                )
                .unwrap_or(false);
            if !has_parse {
                oids.push(b.oid.clone());
            }
        }
        oids
    };
    if !reparse_oids.is_empty() {
        let reparse_bytes = cat_file_batch(repo_root, &reparse_oids)?;
        for b in &build_entries {
            if !reparse_oids.iter().any(|oid| oid == &b.oid) {
                continue;
            }
            let raw = reparse_bytes.get(&b.oid).ok_or_else(|| {
                git_err(format!("cat-file 未返回对象 {}（补解析阶段）", b.oid))
            })?;
            let canon = canonicalize_bytes(raw)
                .map_err(|e| git_err(format!("规范化失败 {}: {e}", b.oid)))?;
            if let ParseOutcome::Parsed { .. } = store
                .ensure_parsed(&canon.canonical_bytes, &b.language)
                .map_err(|e| SnapshotGitError { code: e.code, message: e.message })?
            {
                parses_new += 1;
            }
        }
    }

    // 7. manifest_hash（披露 1）：按 rel_path 排序的 (path, blob_hash, mode) 序列
    build_entries.sort_by(|a, b| a.path.cmp(&b.path));
    let blob_ids: Vec<i64> = {
        let mut ids: Vec<i64> = build_entries.iter().map(|b| b.blob_id).collect();
        ids.dedup();
        ids
    };
    let blob_hash_by_id = load_blob_hashes(store, &blob_ids)?;
    let manifest_hash = {
        let mut triples: Vec<(String, String, String)> = Vec::with_capacity(build_entries.len());
        for b in &build_entries {
            let blob_hash = blob_hash_by_id
                .get(&b.blob_id)
                .ok_or_else(|| git_err(format!("blob 行缺失: {}", b.blob_id)))?;
            triples.push((b.path.clone(), blob_hash.clone(), b.mode.clone()));
        }
        manifest_hash_of(&triples)
    };

    // 8. snapshot 行 + 条目入库（事务原子；UNIQUE 撞约束回读复用）
    let created_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    {
        let mut conn = store.conn().lock().expect("blob store 连接锁");
        conn.execute_batch("BEGIN IMMEDIATE")
            .map_err(store_err)?;
        let insert = conn.execute(
            "INSERT INTO snapshots
                 (repo_id, commit_sha, tree_sha, manifest_hash, ignore_rules_hash, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                repo_id,
                commit,
                tree,
                manifest_hash,
                rules.ignore_rules_hash(),
                created_at
            ],
        );
        let snapshot_id = match insert {
            Ok(_) => conn.last_insert_rowid(),
            Err(rusqlite::Error::SqliteFailure(err, _))
                if err.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                // 并发构建同一 tree：回读复用（Req 7.1）
                let _ = conn.execute_batch("ROLLBACK");
                drop(conn);
                let (snapshot_id, manifest_hash) = {
                    let conn = store.conn().lock().expect("blob store 连接锁");
                    query_snapshot_by_tree(&conn, repo_id, &tree, rules.ignore_rules_hash())?
                        .ok_or_else(|| {
                            git_err("snapshot 唯一约束落败且回读失败".to_string())
                        })?
                };
                return Ok(SnapshotBuild {
                    snapshot_id,
                    tree_sha: tree,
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
        for b in &build_entries {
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
                 VALUES (?1, ?2, ?3, ?4)",
                params![snapshot_id, path_id, b.blob_id, b.mode],
            )
            .map_err(|e| {
                let _ = conn.execute_batch("ROLLBACK");
                store_err(e)
            })?;
        }
        conn.execute_batch("COMMIT").map_err(store_err)?;
        Ok(SnapshotBuild {
            snapshot_id,
            tree_sha: tree,
            manifest_hash,
            entry_count: build_entries.len(),
            blobs_ingested: misses.len(),
            git_oid_cache_hits: build_entries.len() - misses.len(),
            parses_new,
            reused: false,
        })
    }
}

// ============================================
// SQL 助手
// ============================================

/// manifest_hash 口径（披露 1，git/plain 共享）：入参为**按 path 排序**的
/// `(rel_path, blob_hash, mode)` 序列，输出 `path\0blob_hash\0mode\n` 逐条
/// 拼接后的 sha256 hex。
pub(crate) fn manifest_hash_of(entries: &[(String, String, String)]) -> String {
    let mut hasher = Sha256::new();
    for (path, blob_hash, mode) in entries {
        hasher.update(path.as_bytes());
        hasher.update(b"\0");
        hasher.update(blob_hash.as_bytes());
        hasher.update(b"\0");
        hasher.update(mode.as_bytes());
        hasher.update(b"\n");
    }
    format!("{:x}", hasher.finalize())
}

pub(crate) fn query_snapshot_by_tree(
    conn: &Connection,
    repo_id: i64,
    tree_sha: &str,
    ignore_rules_hash: &str,
) -> Result<Option<(i64, String)>, SnapshotGitError> {
    conn.query_row(
        "SELECT snapshot_id, manifest_hash FROM snapshots
         WHERE repo_id = ?1 AND tree_sha = ?2 AND ignore_rules_hash = ?3",
        params![repo_id, tree_sha, ignore_rules_hash],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map(Some)
    .or_else(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => Ok(None),
        other => Err(store_err(other)),
    })
}

fn query_git_oid_cache(conn: &Connection, hash_algo: &str, git_oid: &str) -> Option<i64> {
    conn.query_row(
        "SELECT blob_id FROM git_oid_cache
         WHERE hash_algo = ?1 AND git_oid = ?2 AND canon_rules_version = ?3",
        params![hash_algo, git_oid, CANON_RULES_VERSION],
        |r| r.get(0),
    )
    .ok()
}

pub(crate) fn load_blob_hashes(
    store: &BlobStore,
    blob_ids: &[i64],
) -> Result<std::collections::HashMap<i64, String>, SnapshotGitError> {
    if blob_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let conn = store.conn().lock().expect("blob store 连接锁");
    let mut stmt = conn
        .prepare("SELECT blob_id, blob_hash FROM blobs WHERE blob_id IN (SELECT value FROM json_each(?1))")
        .map_err(store_err)?;
    let json = format!("[{}]", blob_ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","));
    let rows = stmt
        .query_map(params![json], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(store_err)?;
    let mut map = std::collections::HashMap::new();
    for row in rows {
        let (id, hash) = row.map_err(store_err)?;
        map.insert(id, hash);
    }
    Ok(map)
}

// ============================================
// git 只读命令（Req 7.7：参数数组，无 shell）
// ============================================

/// 执行只读 git 命令并返回 stdout（UTF-8 lossy）。
pub(crate) fn run_git(repo_root: &Path, args: &[&str]) -> Result<String, SnapshotGitError> {
    let output = crate::daemon::subprocess::git()
        .arg("-C")
        .arg(repo_root)
        .args(args)
        .output()
        .map_err(|e| git_err(format!("git {:?} 启动失败: {e}", args)))?;
    if !output.status.success() {
        return Err(git_err(format!(
            "git {:?} 失败（{}）: {}",
            args,
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim_end().to_string())
}

/// 对象哈希算法（rev-parse 只读形式；失败回落 sha1，披露 3）。
fn object_format(repo_root: &Path) -> String {
    run_git(repo_root, &["rev-parse", "--show-object-format"])
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "sha1".to_string())
}

/// `git cat-file --batch`：输入 oid 列表（每行一个），输出
/// `<oid> SP <type> SP <size> LF <content> LF`；缺失对象头为
/// `<oid> SP missing LF`（跳过）。
fn cat_file_batch(
    repo_root: &Path,
    oids: &[String],
) -> Result<std::collections::HashMap<String, Vec<u8>>, SnapshotGitError> {
    let mut map = std::collections::HashMap::new();
    if oids.is_empty() {
        return Ok(map);
    }
    let mut child = crate::daemon::subprocess::git()
        .arg("-C")
        .arg(repo_root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| git_err(format!("git cat-file --batch 启动失败: {e}")))?;
    {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| git_err("cat-file stdin 不可用".to_string()))?;
        let mut input = String::new();
        for oid in oids {
            input.push_str(oid);
            input.push('\n');
        }
        stdin
            .write_all(input.as_bytes())
            .map_err(|e| git_err(format!("cat-file 写入失败: {e}")))?;
        // stdin 在此 drop，关闭写端让 git 结束输出
    }
    let output = child
        .wait_with_output()
        .map_err(|e| git_err(format!("cat-file 等待失败: {e}")))?;
    if !output.status.success() {
        return Err(git_err(format!(
            "git cat-file --batch 失败（{}）: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    map.extend(parse_cat_file_batch(&output.stdout));
    Ok(map)
}

/// 解析 `cat-file --batch` 的输出字节流。
fn parse_cat_file_batch(stdout: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < stdout.len() {
        let line_end = stdout[pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|i| pos + i)
            .unwrap_or(stdout.len());
        let header = String::from_utf8_lossy(&stdout[pos..line_end]).to_string();
        pos = if line_end < stdout.len() {
            line_end + 1
        } else {
            line_end
        };
        let parts: Vec<&str> = header.split(' ').collect();
        if parts.len() < 3 {
            continue; // "<oid> missing" 或异常行
        }
        let oid = parts[0].to_string();
        let size: usize = match parts[2].parse() {
            Ok(v) => v,
            Err(_) => continue,
        };
        if pos + size > stdout.len() {
            break; // 截断输出，防御
        }
        let content = stdout[pos..pos + size].to_vec();
        pos += size;
        if pos < stdout.len() && stdout[pos] == b'\n' {
            pos += 1;
        }
        out.push((oid, content));
    }
    out
}

/// 解析 `ls-tree -z` 的 NUL 分隔记录：`mode SP type SP oid TAB path`。
fn parse_ls_tree(stdout: &[u8]) -> Vec<LsEntry> {
    let mut entries = Vec::new();
    for record in stdout.split(|&b| b == b'\0') {
        if record.is_empty() {
            continue;
        }
        let tab = match record.iter().position(|&b| b == b'\t') {
            Some(i) => i,
            None => continue,
        };
        let meta = String::from_utf8_lossy(&record[..tab]);
        let path = String::from_utf8_lossy(&record[tab + 1..]).to_string();
        let parts: Vec<&str> = meta.split(' ').collect();
        if parts.len() != 3 {
            continue;
        }
        entries.push(LsEntry {
            mode: parts[0].to_string(),
            kind: parts[1].to_string(),
            oid: parts[2].to_string(),
            path,
        });
    }
    entries
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::graph_store::blob_store::BlobStore;
    use rusqlite::Connection;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("git 启动");
        assert!(
            out.status.success(),
            "git {args:?} 失败: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn init_repo(path: &Path) {
        std::fs::create_dir_all(path).expect("mkdir");
        git(path, &["init", "-q"]);
        git(path, &["config", "user.name", "t"]);
        git(path, &["config", "user.email", "t@example.com"]);
    }

    fn commit_all(path: &Path, msg: &str) {
        git(path, &["add", "-A"]);
        git(path, &["commit", "-q", "-m", msg]);
    }

    fn new_store() -> BlobStore {
        BlobStore::open_with_schema(Connection::open_in_memory().expect("内存库"))
            .expect("schema")
    }

    fn rel_paths(store: &BlobStore, snapshot_id: i64) -> Vec<String> {
        let conn = store.conn().lock().expect("锁");
        let mut stmt = conn
            .prepare(
                "SELECT p.rel_path FROM snapshot_entries se
                 JOIN paths p ON p.path_id = se.path_id
                 WHERE se.snapshot_id = ?1 ORDER BY p.rel_path",
            )
            .expect("prepare");
        let rows = stmt
            .query_map(params![snapshot_id], |r| r.get::<_, String>(0))
            .expect("query");
        rows.filter_map(|r| r.ok()).collect()
    }

    fn blob_id_of(store: &BlobStore, snapshot_id: i64, rel_path: &str) -> Option<i64> {
        let conn = store.conn().lock().expect("锁");
        conn.query_row(
            "SELECT se.blob_id FROM snapshot_entries se
             JOIN paths p ON p.path_id = se.path_id
             WHERE se.snapshot_id = ?1 AND p.rel_path = ?2",
            params![snapshot_id, rel_path],
            |r| r.get(0),
        )
        .ok()
    }

    /// Req 7.1：同 (repo, tree, rules) ⇒ 同一 snapshot_id，第二次复用
    #[test]
    fn snapshot_id_is_deterministic_per_tree_and_rules() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        init_repo(root);
        std::fs::write(root.join("a.rs"), b"fn main() {}\n").expect("write");
        commit_all(root, "init");

        let store = new_store();
        let rules = IgnoreRules::default_baseline();
        let s1 = build_snapshot(&store, root, 1, "HEAD", &rules).expect("build1");
        assert!(!s1.reused);
        let s2 = build_snapshot(&store, root, 1, "HEAD", &rules).expect("build2");
        assert!(s2.reused, "同 tree 同规则应复用已有 snapshot");
        assert_eq!(s1.snapshot_id, s2.snapshot_id);
        assert_eq!(s1.tree_sha, s2.tree_sha);
        assert_eq!(s1.manifest_hash, s2.manifest_hash);
        assert_eq!(s2.entry_count, 1);

        // 不同规则集 ⇒ 新 snapshot（Req 7.1 三元组中的 rules 维度）
        let other = IgnoreRules::from_patterns(vec!["*.log".to_string()]);
        let s3 = build_snapshot(&store, root, 1, "HEAD", &other).expect("build3");
        assert!(!s3.reused);
        assert_ne!(s3.snapshot_id, s1.snapshot_id);
    }

    /// Req 7.2：同内容跨 snapshot ⇒ 同一 blob_id（未变路径复用）
    #[test]
    fn unchanged_path_keeps_blob_id_across_snapshots() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        init_repo(root);
        std::fs::create_dir_all(root.join("src")).expect("mkdir");
        std::fs::write(root.join("src/a.py"), b"def f():\n    pass\n").expect("write");
        std::fs::write(root.join("src/b.py"), b"def g():\n    pass\n").expect("write");
        commit_all(root, "v1");

        let store = new_store();
        let rules = IgnoreRules::default_baseline();
        let s1 = build_snapshot(&store, root, 1, "HEAD", &rules).expect("s1");

        std::fs::write(root.join("src/b.py"), b"def g():\n    return 1\n").expect("write");
        commit_all(root, "v2");
        let s2 = build_snapshot(&store, root, 1, "HEAD", &rules).expect("s2");

        assert_ne!(s1.snapshot_id, s2.snapshot_id);
        let a1 = blob_id_of(&store, s1.snapshot_id, "src/a.py").expect("a in s1");
        let a2 = blob_id_of(&store, s2.snapshot_id, "src/a.py").expect("a in s2");
        assert_eq!(a1, a2, "未变内容必须同一 blob_id（Req 7.2）");
        let b1 = blob_id_of(&store, s1.snapshot_id, "src/b.py").expect("b in s1");
        let b2 = blob_id_of(&store, s2.snapshot_id, "src/b.py").expect("b in s2");
        assert_ne!(b1, b2, "变更内容必须不同 blob_id");
        assert_eq!(s2.git_oid_cache_hits, 1, "未变路径应命中 git_oid_cache");
    }

    /// Req 7.5：symlink（120000）与 submodule（160000/commit）条目被跳过
    #[test]
    fn symlink_and_submodule_entries_skipped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        init_repo(root);
        std::fs::write(root.join("main.rs"), b"fn main() {}\n").expect("write");
        commit_all(root, "init");
        // 用 cacheinfo 注入 symlink 与 gitlink 条目（无需 OS symlink 权限）
        let blob_sha = git(root, &["hash-object", "-w", "main.rs"]);
        git(
            root,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("120000,{blob_sha},link.txt"),
            ],
        );
        git(
            root,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("160000,1234567890123456789012345678901234567890,sub"),
            ],
        );
        // 直接提交当前 index（不能走 add -A：会删除 worktree 中不存在的注入条目）
        git(root, &["commit", "-q", "-m", "add link and submodule"]);

        let store = new_store();
        let rules = IgnoreRules::default_baseline();
        let s = build_snapshot(&store, root, 1, "HEAD", &rules).expect("build");
        let paths = rel_paths(&store, s.snapshot_id);
        assert_eq!(paths, vec!["main.rs".to_string()], "只保留普通 blob：{paths:?}");
    }

    /// 忽略规则（唯一实现）与语言过滤生效
    #[test]
    fn ignore_and_language_filters_apply() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        init_repo(root);
        std::fs::create_dir_all(root.join("target")).expect("mkdir");
        std::fs::create_dir_all(root.join("src")).expect("mkdir");
        std::fs::write(root.join("target/x.rs"), b"fn x() {}\n").expect("write");
        std::fs::write(root.join("README.md"), b"# doc\n").expect("write");
        std::fs::write(root.join("src/main.rs"), b"fn main() {}\n").expect("write");
        commit_all(root, "init");

        let store = new_store();
        let rules = IgnoreRules::default_baseline();
        let s = build_snapshot(&store, root, 1, "HEAD", &rules).expect("build");
        let paths = rel_paths(&store, s.snapshot_id);
        assert_eq!(paths, vec!["src/main.rs".to_string()], "{paths:?}");
    }

    /// git_oid_cache 复用：第二次构建全部命中，不重复 ingest
    #[test]
    fn git_oid_cache_hits_on_second_snapshot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        init_repo(root);
        std::fs::write(root.join("a.py"), b"x = 1\n").expect("write");
        std::fs::write(root.join("b.py"), b"y = 2\n").expect("write");
        commit_all(root, "v1");

        let store = new_store();
        let rules = IgnoreRules::default_baseline();
        let s1 = build_snapshot(&store, root, 1, "HEAD", &rules).expect("s1");
        assert_eq!(s1.blobs_ingested, 2);
        assert_eq!(s1.git_oid_cache_hits, 0);

        {
            let conn = store.conn().lock().expect("锁");
            let cached: i64 = conn
                .query_row("SELECT COUNT(*) FROM git_oid_cache", [], |r| r.get(0))
                .expect("count");
            assert_eq!(cached, 2, "每个 git oid 一条缓存行");
        }

        std::fs::write(root.join("c.py"), b"z = 3\n").expect("write");
        commit_all(root, "v2");
        let s2 = build_snapshot(&store, root, 1, "HEAD", &rules).expect("s2");
        assert_eq!(s2.blobs_ingested, 1, "只有新文件 ingest");
        assert_eq!(s2.git_oid_cache_hits, 2, "旧文件全部命中缓存");
        assert_eq!(s2.entry_count, 3);
    }

    /// manifest_hash 随内容变化；解析调度只对新 (blob, language) 触发
    #[test]
    fn manifest_hash_tracks_content_and_parse_scheduled_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        init_repo(root);
        std::fs::write(root.join("a.py"), b"def f():\n    pass\n").expect("write");
        commit_all(root, "v1");

        let store = new_store();
        let rules = IgnoreRules::default_baseline();
        let s1 = build_snapshot(&store, root, 1, "HEAD", &rules).expect("s1");
        assert_eq!(s1.parses_new, 1, "新 blob 触发一次解析");

        // 同一 snapshot 重建（reused）不追加 parse
        let s1b = build_snapshot(&store, root, 1, "HEAD", &rules).expect("s1b");
        assert!(s1b.reused);
        assert_eq!(s1b.parses_new, 0);

        std::fs::write(root.join("a.py"), b"def f():\n    return 1\n").expect("write");
        commit_all(root, "v2");
        let s2 = build_snapshot(&store, root, 1, "HEAD", &rules).expect("s2");
        assert_ne!(s1.manifest_hash, s2.manifest_hash, "内容变化 ⇒ manifest 变化");
        assert_eq!(s2.parses_new, 1, "新内容触发一次新解析");
    }

    /// 非仓库目录报 E_SNAPSHOT_GIT_FAILED（plain repo 走 13.2 fs-scan 路径）
    #[test]
    fn non_repo_dir_errors() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = new_store();
        let rules = IgnoreRules::default_baseline();
        let err = build_snapshot(&store, dir.path(), 1, "HEAD", &rules).expect_err("应失败");
        assert_eq!(err.code, E_SNAPSHOT_GIT_FAILED);
    }

    /// cat-file --batch 输出解析：正常对象 + 缺失对象行（后者跳过，不产生条目）
    #[test]
    fn parse_cat_file_batch_handles_missing() {
        let oid = "1234567890123456789012345678901234567890";
        let mut raw: Vec<u8> = Vec::new();
        raw.extend_from_slice(format!("{oid} blob 5\nhello\n").as_bytes());
        raw.extend_from_slice(format!("{oid} missing\n").as_bytes());
        let parsed = parse_cat_file_batch(&raw);
        assert_eq!(parsed.len(), 1, "missing 行被跳过");
        assert_eq!(parsed[0].0, oid);
        assert_eq!(parsed[0].1, b"hello");
    }
}
