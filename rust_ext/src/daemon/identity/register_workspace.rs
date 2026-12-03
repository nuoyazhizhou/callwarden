//! governance.db 的 repo / workspace 注册（design §6.4，Req 5.3/5.4/5.6/10.1/10.2）。
//!
//! # 职责
//!
//! 把一次「登记 root」落成图谱模型的两个身份行：
//!
//! - `repos`：以 `owner_key + identity_key`（git 为 canonical common dir，plain 为
//!   canonical root）为唯一键 upsert，记录 kind / origin_key / hash_algo / data_class；
//! - `workspaces`：为本次的视图（checkout / scoped_view）插入 active 行，写入
//!   canonical_root / scope_prefix / git_dir / head_ref / workspace_instance_id。
//!
//! # 幂等与冲突语义
//!
//! - **重复注册**：同 repo 的同 `(canonical_root, scope_prefix)` 已有 active 视图时
//!   只刷新 `display_root` / `is_active` / `last_active_at`，不产生第二行；
//! - **instance id**：沿用现行三级公式 [`compute_workspace_instance_id`]（remote →
//!   主仓 root → 自身路径，design L640-642），但**占用即跳级**：候选按序
//!   [tier1 → tier2 → tier3]，首个未被任何行占用的当选；全部撞唯一约束时
//!   `INSERT` 以 `E_WORKSPACE_REGISTER_FAILED` fail-closed。主仓与 worktree 因此
//!   各得一个 view（design：图谱侧两个 clone 是两个 repo，跨 clone 协作由
//!   instance id 公式承担）；
//! - **主仓 root**：内部派生 = git common dir 的父目录（与客户端
//!   `_workspace_snapshot_metadata` 的 `git_main_root` 约定字节一致，普通仓即自身）；
//! - **不写 alias**：`workspace_aliases` 是迁移专用表（legacy_source CHECK 只认
//!   迁移来源），运行期登记不产生别名行；
//! - **kind 映射**：`ViewKind::Plain` 入库为 `checkout`（plain 根 toplevel = 自身 →
//!   §6.4 程序按 checkout 落表；repo 种类由 `repos.kind='plain'` 区分）。
//!
//! # 策略注入
//!
//! [`EligibilityPolicy`] 由调用方显式注入：生产入口用
//! `EligibilityPolicy::from_env(data_root)`；测试注入空 `temp_dirs` 的策略，
//! 避免 tempdir 测试仓被系统临时目录资格集拒绝。

use std::fmt;

use rusqlite::{Connection, OptionalExtension, params};

use super::git_probe::{RepoIdentity, RepoKind};
use super::path_canon::{canonicalize_root, PathError};
use super::register_decision::{
    E_WORKSPACE_CONTAINS_REPOS, EligibilityPolicy, RegisterDecision, RegisteredRepo, ViewKind,
    decide_registration,
};
use crate::daemon::graph_store::data_class_guard::classify_repo_data_class;
use crate::daemon::workspace::{
    compute_workspace_instance_id, normalize_identity_root, sha256_16,
};

/// governance.db 注册失败（建表缺失、约束冲突、唯一键占用后仍无法落行）。
pub const E_WORKSPACE_REGISTER_FAILED: &str = "E_WORKSPACE_REGISTER_FAILED";

/// 一次注册的入参（[`register_workspace`]）。
#[derive(Debug, Clone)]
pub struct RegisterWorkspaceArgs<'a> {
    /// daemon 侧 owner 的数字 uid（Windows peer 用 `u32::MAX`）
    pub owner_uid: u32,
    /// owner 身份键（`PeerCredential::owner_key()`，Windows 为 SID 串）
    pub owner_key: &'a str,
    /// 客户端登记 root（任意写法，内部规范化）
    pub root: &'a str,
    /// 是否允许注册 `testcode/` 外部基准仓库（Req 5.5）
    pub allow_external: bool,
}

/// 注册结果（图谱模型两行 + 幂等标记）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredWorkspace {
    /// `repos.repo_id`（upsert 后）
    pub repo_id: i64,
    /// `workspaces.id`（rowid）
    pub workspace_id: i64,
    /// 入库后的视图种类：`checkout` / `scoped_view`
    pub kind: &'static str,
    /// 本次是否新插入 repos 行
    pub repo_created: bool,
    /// 本次是否新插入 workspaces 行（false = 幂等刷新已有视图）
    pub workspace_created: bool,
    /// 视图的 workspace instance id（三级公式 + 占用跳级）
    pub workspace_instance_id: String,
}

/// 注册失败：身份判定错误（透传 `PathError` 稳定码）或数据库错误。
#[derive(Debug)]
pub enum RegistrationError {
    /// 资格 / 容器 / git 探测等身份判定失败
    Identity(PathError),
    /// governance.db 读写失败（含唯一约束冲突的 fail-closed）
    Database(rusqlite::Error),
}

impl RegistrationError {
    /// 稳定错误码：身份错误透传 `PathError` 码，数据库错误统一
    /// `E_WORKSPACE_REGISTER_FAILED`。
    pub fn code(&self) -> &'static str {
        match self {
            RegistrationError::Identity(err) => err.code(),
            RegistrationError::Database(_) => E_WORKSPACE_REGISTER_FAILED,
        }
    }

    /// 人类可读消息。
    pub fn message(&self) -> String {
        match self {
            RegistrationError::Identity(err) => err.message().to_string(),
            RegistrationError::Database(err) => {
                format!("governance.db workspace registration failed: {err}")
            }
        }
    }
}

impl fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for RegistrationError {}

impl From<PathError> for RegistrationError {
    fn from(err: PathError) -> Self {
        RegistrationError::Identity(err)
    }
}

impl From<rusqlite::Error> for RegistrationError {
    fn from(err: rusqlite::Error) -> Self {
        RegistrationError::Database(err)
    }
}

impl From<RegistrationError> for crate::daemon::dispatch::DaemonRpcError {
    fn from(err: RegistrationError) -> Self {
        Self::new(err.code(), err.message())
    }
}

/// 把 `root` 注册为图谱模型中的 repo + workspace 视图（design §6.4）。
///
/// 流程：canonicalize → 资格/容器判定（[`decide_registration`]）→ 事务内
/// upsert `repos` → 幂等查找 active 视图 → 选 instance id → 插入/刷新
/// `workspaces` → commit。任何一步失败即回滚，不留下半行状态。
pub fn register_workspace(
    conn: &Connection,
    args: &RegisterWorkspaceArgs<'_>,
    policy: &EligibilityPolicy,
) -> Result<RegisteredWorkspace, RegistrationError> {
    let canonical_root = canonicalize_root(args.root)?;
    let registered = load_registered_repos(conn, args.owner_key)?;
    let decision = decide_registration(
        &canonical_root,
        args.owner_key,
        policy,
        &registered,
        args.allow_external,
    )?;

    let tx = conn.unchecked_transaction()?;
    let (repo_id, repo_created) = upsert_repo(&tx, args.owner_key, &decision.repo)?;

    let (workspace_id, instance_id, workspace_created) =
        match find_active_view(&tx, repo_id, &decision)? {
            Some((id, Some(instance_id))) => {
                // 幂等：只刷新展示字段，不动身份列
                tx.execute(
                    "UPDATE workspaces SET display_root = ?2, is_active = 1, last_active_at = ?3
                     WHERE id = ?1",
                    params![id, &decision.canonical_root, unix_now()],
                )?;
                (id, instance_id, false)
            }
            Some((id, None)) => {
                // 迁移/历史行缺 instance id：补齐并刷新
                let instance_id = pick_instance_id(&tx, args.owner_uid, &decision)?;
                tx.execute(
                    "UPDATE workspaces SET display_root = ?2, is_active = 1, last_active_at = ?3,
                     workspace_instance_id = ?4
                     WHERE id = ?1",
                    params![id, &decision.canonical_root, unix_now(), &instance_id],
                )?;
                (id, instance_id, false)
            }
            None => {
                let instance_id = pick_instance_id(&tx, args.owner_uid, &decision)?;
                let id = insert_view(&tx, repo_id, &decision, &instance_id)?;
                (id, instance_id, true)
            }
        };
    tx.commit()?;

    Ok(RegisteredWorkspace {
        repo_id,
        workspace_id,
        kind: db_kind(decision.view_kind),
        repo_created,
        workspace_created,
        workspace_instance_id: instance_id,
    })
}

/// 载入 owner 名下有 active 视图的已注册 repo（容器判定的输入）。
///
/// 视图 `canonical_root` 近似 repo toplevel（主仓视图最短、worktree 视图在别处），
/// 同 repo 多视图按 `MIN(canonical_root)` 取最保守者，与前序 stage-1 容器判定同构。
fn load_registered_repos(
    conn: &Connection,
    owner_key: &str,
) -> Result<Vec<RegisteredRepo>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT r.repo_id, r.owner_key, r.identity_key, r.kind,
                MIN(w.canonical_root) AS toplevel
         FROM repos r JOIN workspaces w ON w.repo_id = r.repo_id
         WHERE r.owner_key = ?1 AND w.status = 'active'
         GROUP BY r.repo_id",
    )?;
    let rows = stmt.query_map(params![owner_key], |row| {
        let kind: String = row.get(3)?;
        let toplevel: String = row.get(4)?;
        Ok(RegisteredRepo {
            repo_id: row.get(0)?,
            owner_key: row.get(1)?,
            identity_key: row.get(2)?,
            // 空串表示无有效视图 root；RegisteredRepo::contains 对空 toplevel 恒 false
            toplevel,
            kind: if kind == "git" {
                RepoKind::Git
            } else {
                RepoKind::Plain
            },
        })
    })?;
    rows.collect()
}

/// 按 `owner_key + identity_key` upsert `repos` 行，返回 `(repo_id, created)`。
fn upsert_repo(
    conn: &Connection,
    owner_key: &str,
    repo: &RepoIdentity,
) -> Result<(i64, bool), rusqlite::Error> {
    let existing: Option<i64> = conn
        .query_row(
            "SELECT repo_id FROM repos WHERE owner_key = ?1 AND identity_key = ?2",
            params![owner_key, repo.identity_key],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(repo_id) = existing {
        conn.execute(
            "UPDATE repos SET kind = ?2, origin_key = ?3, hash_algo = ?4 WHERE repo_id = ?1",
            params![repo_id, repo.kind.as_str(), repo.origin_key, repo.hash_algo],
        )?;
        Ok((repo_id, false))
    } else {
        conn.execute(
            "INSERT INTO repos
                 (kind, identity_key, origin_key, hash_algo, owner_key, data_class, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                repo.kind.as_str(),
                repo.identity_key,
                repo.origin_key,
                repo.hash_algo,
                owner_key,
                repo_data_class(repo),
                unix_now(),
            ],
        )?;
        Ok((conn.last_insert_rowid(), true))
    }
}

/// repo 数据分类（Req 5.5 / 17.11）：路径含 `testcode` 段 → external。
///
/// 输入取 repo toplevel（缺省 identity_key）；`classify_repo_data_class`
/// 注释明确供本模块共用。
fn repo_data_class(repo: &RepoIdentity) -> &'static str {
    let input = repo
        .toplevel
        .clone()
        .unwrap_or_else(|| repo.identity_key.clone());
    classify_repo_data_class(std::path::Path::new(&input)).as_str()
}

/// 为本次视图选 workspace instance id（三级公式 + 占用跳级）。
///
/// 公式与 [`compute_workspace_instance_id`] 字节一致（design L640-642）：
/// tier1 = `sha256_16("{owner}|remote:{norm_remote}")`、
/// tier2 = `sha256_16("{owner}|root:{norm_main}")`、
/// tier3 = `sha256_16("{owner}|{norm_root}")`。
///
/// 本模块持有的是已归一化的 `origin_key`（git_probe 契约），而
/// [`compute_workspace_instance_id`] 只接受原始 remote url（其内部
/// `normalize_remote_url` 对无 scheme 的键返回 None，不幂等），因此按公式文档
/// 在本地重建候选；字节兼容由 `registers_git_checkout` 中与现行函数的
/// 交叉断言钉住。候选按序 [tier1 → tier2]，首个未被任何行占用的当选，
/// 级联耗尽返回 tier3 兜底（`INSERT` 撞唯一约束即 fail-closed）。
fn pick_instance_id(
    conn: &Connection,
    owner_uid: u32,
    decision: &RegisterDecision,
) -> Result<String, rusqlite::Error> {
    let main_root = main_root_of(&decision.repo);
    let norm_root = normalize_identity_root(&decision.canonical_root);
    let tier1 = decision
        .repo
        .origin_key
        .as_deref()
        .map(|remote| sha256_16(&format!("{owner_uid}|remote:{remote}")));
    let tier2 = (!main_root.is_empty()).then(|| {
        let norm_main = normalize_identity_root(&main_root);
        sha256_16(&format!("{owner_uid}|root:{norm_main}"))
    });
    let tier3 = sha256_16(&format!("{owner_uid}|{norm_root}"));
    for candidate in [tier1, tier2].into_iter().flatten() {
        if instance_holder(conn, &candidate)?.is_none() {
            return Ok(candidate);
        }
    }
    Ok(tier3)
}

/// 主仓 root：git common dir 的父目录（归一化）。
///
/// 与客户端 `_workspace_snapshot_metadata` 的 `git_main_root` 约定一致：
/// 普通仓 common dir = 自身 `.git`，父目录即自身；worktree 的 common dir 在
/// 主仓侧，父目录即主仓 root。plain 无 common dir → 空串（跳过 tier2）。
fn main_root_of(repo: &RepoIdentity) -> String {
    let Some(common_dir) = repo.common_dir.as_deref() else {
        return String::new();
    };
    let parent = std::path::Path::new(common_dir)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    normalize_identity_root(&parent)
}

/// 查询 instance id 当前的占用者（任意 status 的行都算占用）。
fn instance_holder(
    conn: &Connection,
    instance_id: &str,
) -> Result<Option<(String, String)>, rusqlite::Error> {
    conn.query_row(
        "SELECT canonical_root, scope_prefix FROM workspaces WHERE workspace_instance_id = ?1",
        params![instance_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
}

/// 幂等查找同 repo 同 `(canonical_root, scope_prefix)` 的 active 视图。
///
/// `(canonical_root, scope_prefix)` 的 active 行受部分唯一索引
/// `idx_workspaces_active_root_scope` 约束，至多一行。
fn find_active_view(
    conn: &Connection,
    repo_id: i64,
    decision: &RegisterDecision,
) -> Result<Option<(i64, Option<String>)>, rusqlite::Error> {
    conn.query_row(
        "SELECT id, workspace_instance_id FROM workspaces
         WHERE repo_id = ?1 AND canonical_root = ?2 AND scope_prefix = ?3 AND status = 'active'",
        params![repo_id, decision.canonical_root, decision.scope_prefix],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
}

/// 插入 active 视图行（design §5.1 全形态），返回 rowid。
fn insert_view(
    conn: &Connection,
    repo_id: i64,
    decision: &RegisterDecision,
    instance_id: &str,
) -> Result<i64, rusqlite::Error> {
    let now = unix_now();
    conn.execute(
        "INSERT INTO workspaces
             (name, root_path, created_at, is_active, runtime_policy,
              repo_id, canonical_root, display_root, git_dir, scope_prefix,
              head_ref, workspace_instance_id, kind, status, last_active_at)
         VALUES (?1, ?2, ?3, 1, 'standard', ?4, ?5, ?5, ?6, ?7, ?8, ?9, ?10, 'active', ?3)",
        params![
            root_name(&decision.canonical_root),
            &decision.canonical_root,
            now,
            repo_id,
            &decision.canonical_root,
            &decision.repo.git_dir,
            &decision.scope_prefix,
            &decision.repo.head_ref,
            instance_id,
            db_kind(decision.view_kind),
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// `ViewKind` → `workspaces.kind` 字面量（Plain 与 Checkout 同为 checkout）。
fn db_kind(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::Checkout | ViewKind::Plain => "checkout",
        ViewKind::ScopedView => "scoped_view",
    }
}

/// 视图名：canonical root 的末段（`/` 分隔；根路径保留原样）。
fn root_name(canonical_root: &str) -> String {
    canonical_root
        .rsplit('/')
        .next()
        .filter(|seg| !seg.is_empty())
        .unwrap_or(canonical_root)
        .to_string()
}

/// UNIX 时间戳（秒，f64）；时钟回退时取 0。
fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::governance_store::schema::create_governance_schema;
    use std::process::Command;

    const OWNER_UID: u32 = 1000;
    const OWNER_KEY: &str = "test-owner";

    fn setup_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory db");
        create_governance_schema(&conn).expect("governance schema");
        conn
    }

    /// 空 temp/program 集合的资格策略（tempdir 测试仓不被系统临时目录拒绝）。
    fn test_policy() -> EligibilityPolicy {
        EligibilityPolicy {
            temp_dirs: Vec::new(),
            program_dirs: Vec::new(),
            data_root: "/__cw_test_data__".to_string(),
        }
    }

    fn git(dir: &std::path::Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("git 可执行");
        assert!(
            out.status.success(),
            "git {:?} 失败: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn init_git_repo(dir: &std::path::Path) {
        git(dir, &["init", "-q"]);
        git(dir, &["config", "user.email", "cw-test@example.com"]);
        git(dir, &["config", "user.name", "cw-test"]);
        std::fs::write(dir.join("f.txt"), "hello\n").expect("写文件");
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", "init"]);
    }

    fn register(conn: &Connection, policy: &EligibilityPolicy, root: &std::path::Path) {
        register_workspace(
            conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &root.to_string_lossy(),
                allow_external: false,
            },
            policy,
        )
        .expect("注册成功");
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
            .expect("count")
    }

    #[test]
    fn registers_git_checkout() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_git_repo(dir.path());
        let conn = setup_conn();
        let policy = test_policy();

        let ws = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &dir.path().to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect("注册");

        let canonical = canonicalize_root(&dir.path().to_string_lossy()).expect("canonical");
        assert_eq!(ws.kind, "checkout");
        assert!(ws.repo_created);
        assert!(ws.workspace_created);
        // 无 remote 的普通仓：tier1 不可用，tier2（主仓 root = 自身）直接当选
        let expected = sha256_16(&format!("{OWNER_UID}|root:{canonical}"));
        assert_eq!(ws.workspace_instance_id, expected);
        // 与现行公式字节一致（compute_workspace_instance_id 接受原始输入）
        let legacy = compute_workspace_instance_id(OWNER_UID, &canonical, "", &canonical);
        assert_eq!(ws.workspace_instance_id, legacy, "与现行公式字节一致");
        // repos / workspaces 各一行
        assert_eq!(count(&conn, "repos"), 1);
        assert_eq!(count(&conn, "workspaces"), 1);
        let (kind, repo_id, name): (String, i64, String) = conn
            .query_row(
                "SELECT kind, repo_id, name FROM workspaces WHERE id = ?1",
                params![ws.workspace_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("view 行");
        assert_eq!(kind, "checkout");
        assert_eq!(repo_id, ws.repo_id);
        assert_eq!(name, canonical.rsplit('/').next().expect("末段"));
    }

    #[test]
    fn re_register_is_idempotent() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_git_repo(dir.path());
        let conn = setup_conn();
        let policy = test_policy();
        let root = dir.path().to_path_buf();

        let first = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &root.to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect("首次注册");
        let second = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &root.to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect("重复注册");

        assert_eq!(second.workspace_id, first.workspace_id);
        assert_eq!(second.workspace_instance_id, first.workspace_instance_id);
        assert!(second.workspace_created == false, "重复注册不新建视图");
        assert!(second.repo_created == false, "重复注册不新建 repo");
        assert_eq!(count(&conn, "repos"), 1);
        assert_eq!(count(&conn, "workspaces"), 1);
        let (is_active, last_active_at): (i64, f64) = conn
            .query_row(
                "SELECT is_active, last_active_at FROM workspaces WHERE id = ?1",
                params![first.workspace_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("视图行");
        assert_eq!(is_active, 1);
        assert!(last_active_at > 0.0, "重复注册刷新 last_active_at");
    }

    #[test]
    fn worktree_views_share_repo() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_git_repo(dir.path());
        git(dir.path(), &["worktree", "add", "wt-main", "-b", "wt"]);
        let main_root = dir.path().to_path_buf();
        let wt_root = dir.path().join("wt-main");

        let conn = setup_conn();
        let policy = test_policy();
        register(&conn, &policy, &main_root);
        register(&conn, &policy, &wt_root);

        let main_canonical = canonicalize_root(&main_root.to_string_lossy()).expect("main");
        let wt_canonical = canonicalize_root(&wt_root.to_string_lossy()).expect("wt");
        let rows: Vec<(i64, String, String)> = {
            let mut stmt = conn
                .prepare("SELECT repo_id, canonical_root, workspace_instance_id FROM workspaces")
                .expect("prepare");
            let mapped = stmt
                .query_map([], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
                .expect("query");
            mapped.collect::<Result<Vec<_>, _>>().expect("rows")
        };
        assert_eq!(rows.len(), 2, "主仓与 worktree 各一个 view");
        assert_eq!(rows[0].0, rows[1].0, "共享同一 repo_id");
        assert_eq!(count(&conn, "repos"), 1);
        assert_ne!(rows[0].2, rows[1].2, "两个 view 的 instance id 互异");
        // 主仓先注册 → tier2（主仓 root）；worktree tier2 被占 → tier3
        let expected_main = sha256_16(&format!("{OWNER_UID}|root:{main_canonical}"));
        let expected_wt = sha256_16(&format!("{OWNER_UID}|{wt_canonical}"));
        let ids: Vec<&String> = rows.iter().map(|r| &r.2).collect();
        assert!(ids.contains(&&expected_main), "主仓 view 用 tier2");
        assert!(ids.contains(&&expected_wt), "worktree view 用 tier3");
    }

    #[test]
    fn subdirectory_registers_scoped_view() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_git_repo(dir.path());
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).expect("src 目录");

        let conn = setup_conn();
        let policy = test_policy();
        let ws = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &src.to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect("注册子目录");

        assert_eq!(ws.kind, "scoped_view");
        let (kind, prefix): (String, String) = conn
            .query_row(
                "SELECT kind, scope_prefix FROM workspaces WHERE id = ?1",
                params![ws.workspace_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("view 行");
        assert_eq!(kind, "scoped_view");
        assert_eq!(prefix, "src");
    }

    #[test]
    fn plain_root_registers_plain_repo() {
        let dir = tempfile::tempdir().expect("tempdir");
        let plain = dir.path().join("plain-root");
        std::fs::create_dir_all(&plain).expect("plain 目录");

        let conn = setup_conn();
        let policy = test_policy();
        let ws = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &plain.to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect("注册 plain");

        assert_eq!(ws.kind, "checkout", "Plain 视图入库为 checkout");
        let (repo_kind, data_class): (String, String) = conn
            .query_row(
                "SELECT kind, data_class FROM repos WHERE repo_id = ?1",
                params![ws.repo_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("repo 行");
        assert_eq!(repo_kind, "plain");
        assert_eq!(data_class, "production");
        let canonical = canonicalize_root(&plain.to_string_lossy()).expect("canonical");
        let expected = sha256_16(&format!("{OWNER_UID}|{canonical}"));
        assert_eq!(ws.workspace_instance_id, expected, "plain 无 remote/主仓 → tier3");
    }

    #[test]
    fn plain_container_with_registered_repo_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let inner = dir.path().join("outer").join("inner");
        let outer = dir.path().join("outer");
        std::fs::create_dir_all(&inner).expect("plain 目录树");

        let conn = setup_conn();
        let policy = test_policy();
        register(&conn, &policy, &inner);

        let err = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &outer.to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect_err("包含已登记 repo 的 plain 根必须拒绝");
        assert_eq!(err.code(), E_WORKSPACE_CONTAINS_REPOS);
        assert_eq!(count(&conn, "repos"), 1, "拒绝后不新增 repo");
        assert_eq!(count(&conn, "workspaces"), 1, "拒绝后不新增视图");
    }

    #[test]
    fn same_remote_clones_get_distinct_ids() {
        let dir = tempfile::tempdir().expect("tempdir");
        let origin = dir.path().join("origin");
        std::fs::create_dir_all(&origin).expect("origin 目录");
        init_git_repo(&origin);
        let clone_a = dir.path().join("clone-a");
        let clone_b = dir.path().join("clone-b");
        git(&origin, &["clone", "--quiet", origin.to_str().expect("path"), clone_a.to_str().expect("path")]);
        git(&origin, &["clone", "--quiet", origin.to_str().expect("path"), clone_b.to_str().expect("path")]);
        // 本地路径 origin 不构成稳定仓库身份；设置真实 remote 验证 tier1 级联
        git(&clone_a, &["remote", "set-url", "origin", "https://example.com/acme/widget.git"]);
        git(&clone_b, &["remote", "set-url", "origin", "https://example.com/acme/widget.git"]);

        let conn = setup_conn();
        let policy = test_policy();
        let ws_a = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &clone_a.to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect("clone-a");
        let ws_b = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &clone_b.to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect("clone-b");

        assert_ne!(ws_a.repo_id, ws_b.repo_id, "图谱侧两个 clone 是两个 repo");
        assert_ne!(
            ws_a.workspace_instance_id, ws_b.workspace_instance_id,
            "tier1 被占后落级联下一级"
        );
        assert_eq!(count(&conn, "repos"), 2);
        assert_eq!(count(&conn, "workspaces"), 2);
        let expected_tier1 = sha256_16(&format!("{OWNER_UID}|remote:example.com/acme/widget"));
        assert_eq!(ws_a.workspace_instance_id, expected_tier1, "首个 clone 用 tier1");
    }

    #[test]
    fn testcode_root_marks_repo_external() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path().join("testcode").join("bench-repo");
        std::fs::create_dir_all(&repo).expect("testcode repo");
        init_git_repo(&repo);

        let conn = setup_conn();
        let policy = test_policy();
        register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &repo.to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect("注册 testcode repo");

        let data_class: String = conn
            .query_row("SELECT data_class FROM repos WHERE repo_id = 1", [], |row| row.get(0))
            .expect("repo 行");
        assert_eq!(data_class, "external", "testcode 路径段 → external");
    }

    #[test]
    fn missing_schema_fails_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        init_git_repo(dir.path());
        let conn = Connection::open_in_memory().expect("无 schema 的库");

        let err = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &dir.path().to_string_lossy(),
                allow_external: false,
            },
            &test_policy(),
        )
        .expect_err("缺表必须 fail-closed");
        assert_eq!(err.code(), E_WORKSPACE_REGISTER_FAILED);
    }

    #[test]
    fn data_root_nested_root_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).expect("repo 目录");
        init_git_repo(&repo);

        let conn = setup_conn();
        let mut policy = test_policy();
        policy.data_root = normalize_identity_root(&dir.path().to_string_lossy());
        let err = register_workspace(
            &conn,
            &RegisterWorkspaceArgs {
                owner_uid: OWNER_UID,
                owner_key: OWNER_KEY,
                root: &repo.to_string_lossy(),
                allow_external: false,
            },
            &policy,
        )
        .expect_err("数据根内部路径必须拒绝");
        assert_eq!(err.code(), "E_ROOT_NOT_ELIGIBLE");
    }
}
