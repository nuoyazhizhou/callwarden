//! ADR 图模型 RPC 适配层（tasks.md 17.1 / design §5 组件 1/2、§8.1 阶段 3）
//!
//! Requirements 覆盖：**1.5**（daemon 服务唯一实现，客户端只走 RPC）、
//! **5.3**（路径规范化后入库）、**5.7**（repo/workspace view/project/snapshot
//! 生命周期与查询）。
//!
//! ## 职责边界（薄适配）
//!
//! 本模块**只做** RPC 参数校验、调用既有服务、组装 JSON 响应；不含路径规范化、
//! 去重、忽略规则等业务算法——这些在：
//!
//! - `identity::register_workspace::register_workspace`（repo + workspace upsert）
//! - `identity::git_probe::identify_repo`（repo 身份探测）
//! - `identity::project_store::create_project`（project 幂等创建）
//! - `governance_store::resolve::resolve_workspace`（view 解析）
//! - `graph_store::snapshot_git::build_snapshot`（snapshot 构建）
//! - `graph_store::overlay::refresh_overlay`（workspace overlay 刷新）
//!
//! ## RPC 清单（`graph_model.*`）
//!
//! | 方法 | 类型 | 说明 |
//! | --- | --- | --- |
//! | `graph_model.repo.identify` | 只读 | 识别路径所属 repo 身份 |
//! | `graph_model.repo.list` | 只读 | 列出 repos（可按 data_class 过滤） |
//! | `graph_model.workspace.register` | 写 | 注册/幂等刷新 workspace view |
//! | `graph_model.workspace.resolve` | 只读 | 解析 workspace 别名/tombstone |
//! | `graph_model.workspace.list` | 只读 | 列出 workspace view |
//! | `graph_model.project.create` | 写 | 幂等创建 project |
//! | `graph_model.project.list` | 只读 | 列出 projects |
//! | `graph_model.snapshot.build` | 写 | 构建 repo snapshot（graph.db） |
//! | `graph_model.snapshot.refresh_overlay` | 写 | 刷新 workspace overlay |
//!
//! 写方法在 `dispatch.rs` 的 Protected_Mutation 列表中登记，经唯一串行化点执行
//! （Req 14.6）。图谱库缺失时只读方法返回 `E_GRAPH_DB_UNAVAILABLE`，治理方法不受影响
//! （design 不变量：治理正确性不依赖图谱库存在）。

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::daemon::data_root::default_data_root;
use crate::daemon::dispatch::DaemonRpcError;
use crate::daemon::governance_store::resolve::resolve_workspace;
use crate::daemon::graph_store::blob_store::BlobStore;
use crate::daemon::graph_store::overlay::refresh_overlay;
use crate::daemon::graph_store::snapshot_git::build_snapshot;
use crate::daemon::identity::git_probe::identify_repo;
use crate::daemon::identity::path_canon::canonicalize_root;
use crate::daemon::identity::project_store::create_project;
use crate::daemon::identity::register_decision::EligibilityPolicy;
use crate::daemon::identity::register_workspace::{register_workspace, RegisterWorkspaceArgs};
use crate::daemon::ignore_rules::IgnoreRules;

/// 图模型 RPC 方法全集（dispatch 白名单与文档共用单源）。
pub const GRAPH_MODEL_METHODS: &[&str] = &[
    "graph_model.repo.identify",
    "graph_model.repo.list",
    "graph_model.workspace.register",
    "graph_model.workspace.resolve",
    "graph_model.workspace.list",
    "graph_model.project.create",
    "graph_model.project.list",
    "graph_model.snapshot.build",
    "graph_model.snapshot.refresh_overlay",
];

/// 图模型 RPC 稳定错误码。
pub const E_GRAPH_MODEL_UNKNOWN_METHOD: &str = "E_GRAPH_MODEL_UNKNOWN_METHOD";
/// 图谱库路径未配置或无法打开（治理 RPC 不受影响）。
pub const E_GRAPH_DB_UNAVAILABLE: &str = "E_GRAPH_DB_UNAVAILABLE";
/// governance.db 无法打开。
pub const E_GOVERNANCE_DB_UNAVAILABLE: &str = "E_GOVERNANCE_DB_UNAVAILABLE";

/// 判断方法名是否属于图模型适配层。
pub fn is_graph_model_method(method: &str) -> bool {
    GRAPH_MODEL_METHODS.contains(&method)
}

/// dispatch 入口：按方法打开治理库/图谱库并委托 [`dispatch_with_conns`]。
///
/// `owner_uid` / `owner_key` 来自 `PeerCredential`（design §5.1 owner 隔离）；
/// 路径来源：
/// - governance.db：`config::resolve_authority_task_db_path()`
///   （统一权威入口：`CW_DAEMON_TASK_DB` > `--config` 的 `task_db_path` >
///   权威默认路径；阶段 3 缺陷修复 T-1796368918742-9733db08 前此处用
///   `DaemonConfig::default()`，读不到 `--config` 的切库结果）；
/// - graph.db：`CW_DAEMON_GRAPH_DB`，缺省 `<data_root>/graph.db`。
pub fn dispatch_rpc(
    method: &str,
    params: &Value,
    owner_uid: u32,
    owner_key: &str,
) -> Result<Value, DaemonRpcError> {
    if !is_graph_model_method(method) {
        return Err(DaemonRpcError::new(
            E_GRAPH_MODEL_UNKNOWN_METHOD,
            format!("未知图模型方法: {method}"),
        ));
    }
    let governance_path = crate::daemon::config::resolve_authority_task_db_path();
    let governance = Connection::open(&governance_path).map_err(|err| {
        DaemonRpcError::new(
            E_GOVERNANCE_DB_UNAVAILABLE,
            format!("打开治理库失败 {}: {err}", governance_path.display()),
        )
    })?;
    let policy = EligibilityPolicy::from_env(&data_root_string());
    let graph = open_graph_store(method)?;
    dispatch_with_conns(
        method,
        params,
        owner_uid,
        owner_key,
        &governance,
        graph.as_ref(),
        &policy,
    )
}

fn data_root_string() -> String {
    default_data_root().to_string_lossy().to_string()
}

/// 图谱库缺省路径（`~/.callwarden/graph.db`）。
///
/// 必须与 `callwarden.db` / `governance.db` 同处 ADR 生产数据根：
/// `migration.*` RPC 的 `graph_path` 与检查点验收均指向该文件，
/// 若 daemon 内部缺省落到 `<data_root>/graph.db`（Windows 为
/// `~/.callwarden/daemon/`，daemon 运行时目录），snapshot 写入与
/// compare 读取会分裂成两个库（2026-12-04 生产实测：build 落
/// `daemon/graph.db` 22.3MB，compare 读 `graph.db` 127.9MB → 符号数 0）。
fn default_graph_db_path() -> PathBuf {
    crate::daemon::config::default_authority_task_db_path()
        .parent()
        .map(|dir| dir.join("graph.db"))
        .unwrap_or_else(|| PathBuf::from("graph.db"))
}

fn graph_db_path() -> PathBuf {
    std::env::var_os("CW_DAEMON_GRAPH_DB")
        .map(PathBuf::from)
        .unwrap_or_else(default_graph_db_path)
}

/// 打开图库：只读方法只探测存在性；写方法初始化 graph schema。
fn open_graph_store(method: &str) -> Result<Option<BlobStore>, DaemonRpcError> {
    let path = graph_db_path();
    let writable = matches!(
        method,
        "graph_model.snapshot.build" | "graph_model.snapshot.refresh_overlay"
    );
    if !writable && !path.exists() {
        // 只读方法不因图谱库缺失而失败（design 不变量）；返回 None 由调用方
        // 按方法需要给出 E_GRAPH_DB_UNAVAILABLE。
        return Ok(None);
    }
    let conn = Connection::open(&path).map_err(|err| {
        DaemonRpcError::new(
            E_GRAPH_DB_UNAVAILABLE,
            format!("打开图谱库失败 {}: {err}", path.display()),
        )
    })?;
    let store = BlobStore::open_with_schema(conn).map_err(|err| {
        DaemonRpcError::new(
            E_GRAPH_DB_UNAVAILABLE,
            format!("初始化图谱库 schema 失败 {}: {err}", path.display()),
        )
    })?;
    Ok(Some(store))
}

/// 使用显式连接执行图模型 RPC（测试与 daemon 内部复用入口）。
pub fn dispatch_with_conns(
    method: &str,
    params: &Value,
    owner_uid: u32,
    owner_key: &str,
    governance: &Connection,
    graph: Option<&BlobStore>,
    policy: &EligibilityPolicy,
) -> Result<Value, DaemonRpcError> {
    match method {
        "graph_model.repo.identify" => repo_identify(params),
        "graph_model.repo.list" => repo_list(governance, params),
        "graph_model.workspace.register" => {
            workspace_register(governance, params, owner_uid, owner_key, policy)
        }
        "graph_model.workspace.resolve" => workspace_resolve(governance, params),
        "graph_model.workspace.list" => workspace_list(governance, params),
        "graph_model.project.create" => project_create(governance, params),
        "graph_model.project.list" => project_list(governance),
        "graph_model.snapshot.build" => snapshot_build(graph, params),
        "graph_model.snapshot.refresh_overlay" => snapshot_refresh_overlay(graph, params),
        other => Err(DaemonRpcError::new(
            E_GRAPH_MODEL_UNKNOWN_METHOD,
            format!("未知图模型方法: {other}"),
        )),
    }
}

// ============================================
// repo
// ============================================

fn repo_identify(params: &Value) -> Result<Value, DaemonRpcError> {
    let raw = req_str(params, "path")?;
    let canonical = canonicalize_root(raw).map_err(|err| {
        DaemonRpcError::new(err.code(), format!("路径规范化失败: {}", err.message()))
    })?;
    let identity = identify_repo(&canonical).map_err(|err| {
        DaemonRpcError::new(err.code(), format!("repo 身份识别失败: {}", err.message()))
    })?;
    Ok(json!({
        "kind": identity.kind.as_str(),
        "identity_key": identity.identity_key,
        "toplevel": identity.toplevel,
        "common_dir": identity.common_dir,
        "git_dir": identity.git_dir,
        "superproject": identity.superproject,
        "head_commit": identity.head_commit,
        "head_ref": identity.head_ref,
        "hash_algo": identity.hash_algo,
        "origin_key": identity.origin_key,
    }))
}

fn repo_list(conn: &Connection, params: &Value) -> Result<Value, DaemonRpcError> {
    let data_class = params.get("data_class").and_then(Value::as_str);
    let limit = opt_i64(params, "limit")?.unwrap_or(200).clamp(1, 1000);
    let mut stmt = conn
        .prepare(
            "SELECT repo_id, kind, identity_key, owner_key, data_class, status, created_at
             FROM repos
             WHERE (?1 IS NULL OR data_class = ?1)
             ORDER BY repo_id LIMIT ?2",
        )
        .map_err(governance_err)?;
    let rows = stmt
        .query_map(rusqlite::params![data_class, limit], |row| {
            Ok(json!({
                "repo_id": row.get::<_, i64>(0)?,
                "kind": row.get::<_, String>(1)?,
                "identity_key": row.get::<_, String>(2)?,
                "owner_key": row.get::<_, String>(3)?,
                "data_class": row.get::<_, String>(4)?,
                "status": row.get::<_, String>(5)?,
                "created_at": row.get::<_, f64>(6)?,
            }))
        })
        .map_err(governance_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(governance_err)?;
    Ok(json!({ "repos": rows }))
}

fn workspace_register(
    conn: &Connection,
    params: &Value,
    owner_uid: u32,
    owner_key: &str,
    policy: &EligibilityPolicy,
) -> Result<Value, DaemonRpcError> {
    let root = req_str(params, "root")?;
    let allow_external = params
        .get("allow_external")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let args = RegisterWorkspaceArgs {
        owner_uid,
        owner_key,
        root,
        allow_external,
    };
    let registered = register_workspace(conn, &args, policy)
        .map_err(|err| DaemonRpcError::new(err.code(), err.message()))?;
    Ok(json!({
        "repo_id": registered.repo_id,
        "workspace_id": registered.workspace_id,
        "kind": registered.kind,
        "repo_created": registered.repo_created,
        "workspace_created": registered.workspace_created,
        "workspace_instance_id": registered.workspace_instance_id,
    }))
}

fn workspace_resolve(conn: &Connection, params: &Value) -> Result<Value, DaemonRpcError> {
    let workspace_id = req_i64(params, "workspace_id")?;
    let resolved = resolve_workspace(conn, workspace_id)
        .map_err(|err| DaemonRpcError::new(&err.code, err.message.clone()))?;
    let (status, reason) = match &resolved.status {
        crate::daemon::governance_store::resolve::ResolveStatus::Live => ("live", Value::Null),
        crate::daemon::governance_store::resolve::ResolveStatus::AliasResolved => {
            ("alias_resolved", Value::Null)
        }
        crate::daemon::governance_store::resolve::ResolveStatus::Tombstoned { reason } => {
            ("tombstoned", json!(reason))
        }
        crate::daemon::governance_store::resolve::ResolveStatus::Missing => {
            ("missing", Value::Null)
        }
    };
    Ok(json!({
        "requested_id": resolved.requested_id,
        "resolved_id": resolved.resolved_id,
        "status": status,
        "reason": reason,
        "source_marker": resolved.source_marker,
    }))
}

fn workspace_list(conn: &Connection, params: &Value) -> Result<Value, DaemonRpcError> {
    let repo_id = opt_i64(params, "repo_id")?;
    let include_inactive = params
        .get("include_inactive")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let limit = opt_i64(params, "limit")?.unwrap_or(200).clamp(1, 1000);
    let mut stmt = conn
        .prepare(
            "SELECT id, name, root_path, canonical_root, display_root, repo_id,
                    workspace_instance_id, kind, is_active
             FROM workspaces
             WHERE (?1 IS NULL OR repo_id = ?1)
               AND (?2 = 1 OR is_active = 1)
             ORDER BY id LIMIT ?3",
        )
        .map_err(governance_err)?;
    let rows = stmt
        .query_map(
            rusqlite::params![repo_id, include_inactive as i64, limit],
            |row| {
                Ok(json!({
                    "workspace_id": row.get::<_, i64>(0)?,
                    "name": row.get::<_, String>(1)?,
                    "root_path": row.get::<_, String>(2)?,
                    "canonical_root": row.get::<_, String>(3)?,
                    "display_root": row.get::<_, String>(4)?,
                    "repo_id": row.get::<_, Option<i64>>(5)?,
                    "workspace_instance_id": row.get::<_, Option<String>>(6)?,
                    "kind": row.get::<_, String>(7)?,
                    "is_active": row.get::<_, i64>(8)? != 0,
                }))
            },
        )
        .map_err(governance_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(governance_err)?;
    Ok(json!({ "workspaces": rows }))
}

// ============================================
// project
// ============================================

fn project_create(conn: &Connection, params: &Value) -> Result<Value, DaemonRpcError> {
    let name = req_str(params, "name")?;
    let upsert = create_project(conn, name)
        .map_err(|err| DaemonRpcError::new(err.code(), err.message().to_string()))?;
    Ok(json!({
        "created": upsert.created,
        "project": {
            "project_id": upsert.project.project_id,
            "name": upsert.project.name,
            "created_at": upsert.project.created_at,
        }
    }))
}

fn project_list(conn: &Connection) -> Result<Value, DaemonRpcError> {
    let mut stmt = conn
        .prepare("SELECT project_id, name, created_at FROM projects ORDER BY project_id")
        .map_err(governance_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(json!({
                "project_id": row.get::<_, i64>(0)?,
                "name": row.get::<_, String>(1)?,
                "created_at": row.get::<_, f64>(2)?,
            }))
        })
        .map_err(governance_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(governance_err)?;
    Ok(json!({ "projects": rows }))
}

// ============================================
// snapshot
// ============================================

fn snapshot_build(graph: Option<&BlobStore>, params: &Value) -> Result<Value, DaemonRpcError> {
    let store = graph.ok_or_else(graph_unavailable)?;
    let repo_root_raw = req_str(params, "repo_root")?;
    let repo_root = canonicalize_root(repo_root_raw).map_err(|err| {
        DaemonRpcError::new(
            err.code(),
            format!("repo_root 规范化失败: {}", err.message()),
        )
    })?;
    let repo_id = req_i64(params, "repo_id")?;
    let commit = params
        .get("commit")
        .and_then(Value::as_str)
        .unwrap_or("HEAD");
    let rules = IgnoreRules::load_for_workspace(Path::new(&repo_root));
    let built = build_snapshot(store, Path::new(&repo_root), repo_id, commit, &rules)
        .map_err(|err| DaemonRpcError::new(&err.code, err.message))?;
    Ok(json!({
        "snapshot_id": built.snapshot_id,
        "tree_sha": built.tree_sha,
        "manifest_hash": built.manifest_hash,
        "entry_count": built.entry_count,
        "blobs_ingested": built.blobs_ingested,
        "git_oid_cache_hits": built.git_oid_cache_hits,
        "parses_new": built.parses_new,
        "reused": built.reused,
    }))
}

fn snapshot_refresh_overlay(
    graph: Option<&BlobStore>,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let store = graph.ok_or_else(graph_unavailable)?;
    let root_raw = req_str(params, "root")?;
    let root = canonicalize_root(root_raw).map_err(|err| {
        DaemonRpcError::new(err.code(), format!("root 规范化失败: {}", err.message()))
    })?;
    let workspace_id = req_i64(params, "workspace_id")?;
    let rules = IgnoreRules::load_for_workspace(Path::new(&root));
    let refreshed = refresh_overlay(store, Path::new(&root), workspace_id, &rules)
        .map_err(|err| DaemonRpcError::new(&err.code, err.message))?;
    Ok(json!({
        "workspace_id": refreshed.workspace_id,
        "overlay_hash": refreshed.overlay_hash,
        "reread": refreshed.reread,
        "skipped": refreshed.skipped,
        "deleted": refreshed.deleted,
        "pruned": refreshed.pruned,
    }))
}

// ============================================
// helpers
// ============================================

fn graph_unavailable() -> DaemonRpcError {
    DaemonRpcError::new(
        E_GRAPH_DB_UNAVAILABLE,
        format!("图谱库不可用（{}）", graph_db_path().display()),
    )
}

fn governance_err(err: rusqlite::Error) -> DaemonRpcError {
    DaemonRpcError::new(
        E_GOVERNANCE_DB_UNAVAILABLE,
        format!("治理库读写失败: {err}"),
    )
}

fn req_str<'a>(params: &'a Value, key: &str) -> Result<&'a str, DaemonRpcError> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DaemonRpcError::invalid_params(format!("缺少非空字符串参数 {key}")))
}

fn req_i64(params: &Value, key: &str) -> Result<i64, DaemonRpcError> {
    params
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| DaemonRpcError::invalid_params(format!("缺少整数参数 {key}")))
}

fn opt_i64(params: &Value, key: &str) -> Result<Option<i64>, DaemonRpcError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .map(Some)
            .ok_or_else(|| DaemonRpcError::invalid_params(format!("参数 {key} 必须是整数"))),
    }
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::governance_store::schema::create_governance_schema;

    fn gov() -> Connection {
        let conn = Connection::open_in_memory().expect("内存治理库");
        create_governance_schema(&conn).expect("治理 schema");
        conn
    }

    /// 测试用宽松策略：不排除临时目录（生产策略见 EligibilityPolicy::from_env）
    fn policy() -> EligibilityPolicy {
        EligibilityPolicy {
            temp_dirs: Vec::new(),
            program_dirs: Vec::new(),
            data_root: String::new(),
        }
    }

    fn call(method: &str, params: Value, conn: &Connection) -> Result<Value, DaemonRpcError> {
        dispatch_with_conns(method, &params, 1000, "test-owner", conn, None, &policy())
    }

    #[test]
    fn method_set_is_complete_and_discoverable() {
        assert_eq!(GRAPH_MODEL_METHODS.len(), 9);
        for method in GRAPH_MODEL_METHODS {
            assert!(is_graph_model_method(method));
        }
        assert!(!is_graph_model_method("workspace.register"));
        let err = dispatch_with_conns(
            "graph_model.unknown",
            &json!({}),
            1000,
            "o",
            &gov(),
            None,
            &policy(),
        )
        .unwrap_err();
        assert_eq!(err.code, E_GRAPH_MODEL_UNKNOWN_METHOD);
    }

    #[test]
    fn repo_identify_returns_plain_identity() {
        let dir = tempfile::tempdir().expect("临时目录");
        let out = call(
            "graph_model.repo.identify",
            json!({ "path": dir.path() }),
            &gov(),
        )
        .expect("识别成功");
        assert_eq!(out["kind"], "plain");
        let canonical = canonicalize_root(dir.path().to_str().unwrap()).expect("规范化");
        assert_eq!(out["identity_key"], canonical);
        assert!(out["head_commit"].is_null());
    }

    #[test]
    fn repo_identify_requires_absolute_existing_path() {
        let conn = gov();
        let err = call("graph_model.repo.identify", json!({ "path": "" }), &conn).unwrap_err();
        assert_eq!(err.code, "invalid_params");
        let err = call(
            "graph_model.repo.identify",
            json!({ "path": "relative/path" }),
            &conn,
        )
        .unwrap_err();
        assert!(!err.code.is_empty());
    }

    #[test]
    fn workspace_register_resolve_and_list_roundtrip() {
        let conn = gov();
        let dir = tempfile::tempdir().expect("临时目录");
        let registered = call(
            "graph_model.workspace.register",
            json!({ "root": dir.path() }),
            &conn,
        )
        .expect("注册成功");
        assert_eq!(registered["workspace_created"], true);
        assert_eq!(registered["repo_created"], true);
        let ws_id = registered["workspace_id"].as_i64().expect("workspace id");
        let repo_id = registered["repo_id"].as_i64().expect("repo id");

        // 幂等：再次注册不新增行
        let again = call(
            "graph_model.workspace.register",
            json!({ "root": dir.path() }),
            &conn,
        )
        .expect("幂等注册");
        assert_eq!(again["workspace_id"], ws_id);
        assert_eq!(again["workspace_created"], false);

        let resolved = call(
            "graph_model.workspace.resolve",
            json!({ "workspace_id": ws_id }),
            &conn,
        )
        .expect("解析成功");
        assert_eq!(resolved["status"], "live");
        assert_eq!(resolved["resolved_id"], ws_id);

        let listed = call(
            "graph_model.workspace.list",
            json!({ "repo_id": repo_id }),
            &conn,
        )
        .expect("列表成功");
        assert_eq!(listed["workspaces"].as_array().map(|a| a.len()), Some(1));
    }

    #[test]
    fn project_create_is_idempotent_and_listed() {
        let conn = gov();
        let first = call(
            "graph_model.project.create",
            json!({ "name": "  alpha " }),
            &conn,
        )
        .expect("创建成功");
        assert_eq!(first["created"], true);
        assert_eq!(first["project"]["name"], "alpha");
        let second = call(
            "graph_model.project.create",
            json!({ "name": "alpha" }),
            &conn,
        )
        .expect("幂等创建");
        assert_eq!(second["created"], false);
        assert_eq!(
            second["project"]["project_id"],
            first["project"]["project_id"]
        );

        let listed = call("graph_model.project.list", json!({}), &conn).expect("列表");
        assert_eq!(listed["projects"].as_array().map(|a| a.len()), Some(1));

        let err = call(
            "graph_model.project.create",
            json!({ "name": "   " }),
            &conn,
        )
        .unwrap_err();
        assert_eq!(err.code, "invalid_params");
    }

    #[test]
    fn snapshot_methods_fail_closed_without_graph_db() {
        let conn = gov();
        let err = call(
            "graph_model.snapshot.build",
            json!({ "repo_root": ".", "repo_id": 1 }),
            &conn,
        )
        .unwrap_err();
        assert_eq!(err.code, E_GRAPH_DB_UNAVAILABLE);

        let err = call(
            "graph_model.snapshot.refresh_overlay",
            json!({ "root": ".", "workspace_id": 1 }),
            &conn,
        )
        .unwrap_err();
        assert_eq!(err.code, E_GRAPH_DB_UNAVAILABLE);
    }

    #[test]
    fn repo_list_returns_inserted_repo_and_filters_data_class() {
        let conn = gov();
        conn.execute(
            "INSERT INTO repos (kind, identity_key, owner_key, data_class, created_at)
             VALUES ('plain', '/repo/a', 'test-owner', 'production', 1.0),
                    ('plain', '/repo/b', 'test-owner', 'test', 2.0)",
            [],
        )
        .expect("插入 repo");
        let all = call("graph_model.repo.list", json!({}), &conn).expect("列表");
        assert_eq!(all["repos"].as_array().map(|a| a.len()), Some(2));
        let production = call(
            "graph_model.repo.list",
            json!({ "data_class": "production" }),
            &conn,
        )
        .expect("过滤");
        assert_eq!(production["repos"].as_array().map(|a| a.len()), Some(1));
        assert_eq!(production["repos"][0]["identity_key"], "/repo/a");
    }

    /// 生产路径分裂回归（2026-12-04）：daemon 内部图谱库缺省必须与
    /// `callwarden.db` / `governance.db` 同处 ADR 生产数据根，
    /// 不得落到 `<data_root>/graph.db`（daemon 运行时目录）。
    #[test]
    fn test_default_graph_db_path_shares_authority_data_root() {
        let path = super::default_graph_db_path();
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("graph.db"));
        let authority = super::super::super::config::default_authority_task_db_path();
        assert_eq!(
            path.parent(),
            authority.parent(),
            "图谱库必须与权威库同目录（ADR 生产数据根）"
        );
        assert_ne!(
            path.parent(),
            Some(super::super::super::data_root::default_data_root().as_path()),
            "不得落回 daemon 运行时目录"
        );
    }
}
