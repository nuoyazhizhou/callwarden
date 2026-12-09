//! 度量/状态面 handler（T02-metrics 批次，9 个工具）。
//!
//! 对应 `tool_migration_matrix.json` 中 target_backend=rust_native、
//! batch=T02-metrics 的 9 个纯本地 SQL 工具：get_status / get_code_metrics_summary /
//! get_complexity_hotspots / get_coupling_analysis / get_function_metrics /
//! get_largest_functions / get_most_coupled_functions / get_code_health_check /
//! get_symbol_content_by_hash。
//!
//! 数据源：workspace codegraph DB（snapshot query 只读连接，由
//! SnapshotDaemonState::open_query_connection 提供）。所有查询受
//! QueryBudget（limit 上限）约束；本模块不接收客户端 SQL 片段（Q4 否决通用
//! SQL RPC 的工程落地）。

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Map, Value};

use super::dispatch::{get_int_param_or, get_str_param, get_str_param_or, DaemonRpcError};

/// metrics 纯计算 feature 的 rollback_config 名称（对齐 Python 真相源）。
const RUST_DAEMON_METRICS_FEATURE: &str = "rust_daemon_metrics_compute";

fn default_callwarden_dir() -> PathBuf {
    crate::daemon::config::user_home_root()
        .unwrap_or_default()
        .join(".callwarden")
}

fn default_db_path() -> PathBuf {
    if let Ok(v) = std::env::var("CALLWARDEN_DB") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    default_callwarden_dir().join("callwarden.db")
}

/// `mcp.metrics.is_rust_metrics_rolled_back` —— 读取 daemon 权威
/// `rollback_config`，对齐 Python `_is_rust_metrics_rolled_back` 的 SQL 语义。
///
/// 这是只读 fail-soft 探测：库不可打开、表缺失或查询异常统一返回
/// `rolled_back=false`，绝不把错误降级为 Python 本地数据库访问。
pub fn handle_is_rust_metrics_rolled_back(params: &Value) -> Result<Value, DaemonRpcError> {
    let db_path = match get_str_param(params, "db_path") {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => default_db_path(),
    };
    let conn = match Connection::open(&db_path) {
        Ok(conn) => conn,
        Err(_) => return Ok(json!({"rolled_back": false, "reason": "db_open_failed"})),
    };
    let value: i64 = conn
        .query_row(
            "SELECT COALESCE((SELECT rollback_flag FROM rollback_config \
             WHERE feature_name = ?1 ORDER BY updated_at DESC LIMIT 1), 0)",
            rusqlite::params![RUST_DAEMON_METRICS_FEATURE],
            |row| row.get(0),
        )
        .unwrap_or(0);
    Ok(json!({"rolled_back": value == 1, "source": "rust"}))
}

/// 查询结果行数上限（QueryBudget 常量，防止 BFS/DFS 指数爆炸）。
const MAX_RESULT_ROWS: i64 = 500;

/// `query.status` —— 工作区状态（含基本计数）。
///
/// CG-A3 切面：`file_count` 优先走 K 层 `view_files` 当前视图计数（最新
/// snapshot + overlay），K 层不可用（registry/治理库/graph 任一环节失败）
/// 回落旧表 `file_instances` 计数；`symbol_count`/`call_count` 暂无 K 层
/// 等价口径，维持旧表。
pub fn handle_status(
    conn: &Connection,
    workspace_id: i64,
    workspace_instance_id: &str,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let symbol_count = scalar_i64(
        conn,
        "SELECT COUNT(*) FROM symbols s JOIN file_instances fi ON fi.id = s.file_instance_id WHERE fi.workspace_id = ?1",
        workspace_id,
    )?;
    let call_count = scalar_i64(
        conn,
        "SELECT COUNT(*) FROM calls c JOIN symbols s ON s.id = c.caller_id JOIN file_instances fi ON fi.id = s.file_instance_id WHERE fi.workspace_id = ?1",
        workspace_id,
    )?;
    let mut file_count = scalar_i64(
        conn,
        "SELECT COUNT(*) FROM file_instances WHERE workspace_id = ?1 AND status != 'archived'",
        workspace_id,
    )?;
    // CG-A3 切面 + CG-D2 灰度：仅当 stats 级解析为 graph 时才用 K 层计数；
    // 默认 legacy 保持旧表口径（切回 legacy 立即生效，不重建库）。
    if !workspace_instance_id.is_empty()
        && crate::daemon::codegraph_source::resolve("stats", Some(workspace_instance_id)).use_graph()
    {
        if let Some(k_count) = k_layer_file_count(workspace_instance_id) {
            file_count = k_count as i64;
        }
    }
    let mut m = Map::new();
    m.insert("workspace_instance_id".into(), Value::String(workspace_instance_id.to_string()));
    m.insert("status".into(), Value::String("ok".to_string()));
    m.insert("schema_version".into(), Value::Number(super::SCHEMA_VERSION.into()));
    m.insert("symbol_count".into(), Value::Number(symbol_count.into()));
    m.insert("call_count".into(), Value::Number(call_count.into()));
    m.insert("file_count".into(), Value::Number(file_count.into()));
    // CG-D2 观测面：开关状态 + 灰度级别 + graph.db 可用性（只读，不改计数口径）
    m.insert("codegraph_source".into(), crate::daemon::codegraph_source::status_json());
    // M2-API 观测面：任务库/toolchain 库路径（config 权威解析，只读零副作用，
    // 不打开任何 SQLite 连接）。供 D3 移库前后比对与诊断使用。
    m.insert(
        "task_db_path".into(),
        Value::String(
            crate::daemon::config::resolve_authority_task_db_path()
                .display()
                .to_string(),
        ),
    );
    m.insert(
        "toolchain_db_path".into(),
        Value::String(observed_toolchain_db_path().display().to_string()),
    );
    Ok(Value::Object(m))
}

// ============================================
// M2-API：路径观测面（query.status 附加字段）
// ============================================

/// `query.status.toolchain_db_path` —— daemon 当前生效的 toolchain.db 路径。
///
/// 与 `DaemonConfig::resolve_toolchain_db_path` 的语义对齐：配置文件显式
/// 声明的 `toolchain_db_path` 优先，否则回退权威默认
/// `~/.callwarden/callwarden.db`。本模块无 DaemonConfig 依赖，故不加载完整
/// 配置对象，只读一个 JSON 键（fail-soft：文件不可读/键缺失按未声明处理）。
/// 配置文件定位复刻 `config::candidate_config_path` 的 env 推导分支
/// （`CW_DAEMON_CONFIG` > `CW_DAEMON_DATA_ROOT`/主目录推导的 `daemon.json`）。
fn observed_toolchain_db_path() -> PathBuf {
    if let Some(path) = configured_toolchain_db_path() {
        return path;
    }
    crate::daemon::config::default_authority_task_db_path()
}

/// 从 daemon 配置文件读取显式声明的 `toolchain_db_path`（空值视为未声明）。
fn configured_toolchain_db_path() -> Option<PathBuf> {
    let config_path = observed_daemon_config_path()?;
    let content = std::fs::read_to_string(&config_path).ok()?;
    let value: Value = serde_json::from_str(&content).ok()?;
    let raw = value.get("toolchain_db_path")?.as_str()?.trim().to_string();
    if raw.is_empty() {
        None
    } else {
        Some(PathBuf::from(raw))
    }
}

/// 复刻 `config::candidate_config_path` 的 env 推导分支（进程登记的
/// `--config` OnceLock 路径无法从本模块读取；生产 daemon 由 autostart 以
/// 默认路径启动，两者一致；该差异为已知观测限制）。
fn observed_daemon_config_path() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("CW_DAEMON_CONFIG") {
        let v = v.trim();
        if !v.is_empty() {
            return Some(PathBuf::from(v));
        }
    }
    let root = observed_bare_config_root();
    if root.as_os_str().is_empty() {
        None
    } else {
        Some(root.join("daemon.json"))
    }
}

/// 复刻 `config::bare_config_root`：`CW_DAEMON_DATA_ROOT` > `CALLWARDEN_HOME`
/// 推导 > 平台默认数据根。
fn observed_bare_config_root() -> PathBuf {
    if let Ok(v) = std::env::var("CW_DAEMON_DATA_ROOT") {
        let v = v.trim();
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(raw) = std::env::var("CALLWARDEN_HOME") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(".callwarden").join("daemon");
        }
    }
    crate::daemon::data_root::default_data_root()
}

/// `query.metrics_summary` —— 代码度量摘要。
///
/// 复用 `query_compat_handlers::summary_metrics_summary`（复刻
/// db_metrics.get_code_metrics_summary 的 8 字段 legacy 契约），与 `project_brief`
/// 及 Python 客户端 `_handle_metrics` 的渲染契约保持一致。此前本函数返回
/// symbols/calls/files/commented_symbols/functions/avg_depth 的 7 字段私有结构，
/// 导致 `cw metrics`（RpcDBProxy → query.metrics_summary）渲染时 KeyError。
///
/// CG-A3 切面：`file_count` 优先用 K 层 `view_files` 当前视图计数覆盖
///（最新 snapshot + overlay），K 层不可用（registry/治理库/graph 任一环节
/// 失败或无 snapshot）保留旧表口径；其余 7 字段暂无 K 层等价口径，维持旧表。
/// ACL 已由 dispatch 的 `open_query_connection` 完成，此处不重复校验。
pub fn handle_metrics_summary(
    conn: &Connection,
    workspace_id: i64,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let mut summary = super::query_compat_handlers::summary_metrics_summary(conn, workspace_id)?;
    if let Some(ws) = params.get("workspace_instance_id").and_then(Value::as_str) {
        if !ws.is_empty()
            && crate::daemon::codegraph_source::resolve("stats", Some(ws)).use_graph()
        {
            if let Some(k_count) = k_layer_file_count(ws) {
                if let Some(obj) = summary.as_object_mut() {
                    obj.insert("file_count".to_string(), Value::Number(k_count.into()));
                }
            }
        }
    }
    Ok(summary)
}

// ============================================
// CG-A3：metrics file_count K 层切面 helper
// ============================================

/// CG-A3 切面：metrics 的 `file_count` 优先走 K 层 `graph.db`。
///
/// 链路与 `snapshot_state.rs::query_file_symbols_via_graph`（CG-A1）同构：
/// registry.db `daemon_workspaces.client_view_root`（active）→ 治理库
/// `workspaces.root_path` 规范化匹配取 `(ws_id, repo_id, scope_prefix)` →
/// graph.db 该 `repo_id` 最新 snapshot 作 base → `view_api::view_files` 计数。
///
/// 与 CG-A1 的差异（已在任务卡披露）：本模块只有 `(conn, workspace_id,
/// params)`，拿不到 `registry`/`peer`，ACL 已由 dispatch 的
/// `open_query_connection` 完成，故直接读 registry.db 行、不重复 ACL；
/// `graph_store_db_path_for_query` 是 snapshot_state.rs 私有函数，路径解析
/// 在此复刻。待后续规划任务提取共享 helper（登记为重构缺口，不在本卡 scope）。
///
/// 无 snapshot 时返回 `None`（K 层无可用视图，回落旧表计数，避免用 0
/// 覆盖真实计数）；任一环节失败同样返回 `None`（fail-soft）。
fn k_layer_file_count_from_paths(
    registry_path: &Path,
    gov_path: &Path,
    graph_path: &Path,
    workspace_instance_id: &str,
) -> Option<usize> {
    // 1. registry.db：workspace_instance_id → client_view_root（active）
    let registry = Connection::open_with_flags(
        registry_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let client_view_root: Option<String> = registry
        .query_row(
            "SELECT client_view_root FROM daemon_workspaces
             WHERE workspace_instance_id = ?1 AND status = 'active'",
            rusqlite::params![workspace_instance_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let client_view_root = client_view_root?;
    if client_view_root.is_empty() {
        return None;
    }
    drop(registry);

    // 2. 治理库：root_path 规范化匹配 → (ws_id, repo_id, scope_prefix)
    let gov = Connection::open_with_flags(
        gov_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    // client_view_root 与 workspaces.root_path 的写法（盘符大小写、`\\?\` 前缀、
    // 斜杠方向）不统一，规范化后在 Rust 侧匹配；行数少（几十），全量拉取可接受。
    let want_root = normalize_windows_path_key(&client_view_root);
    // 候选元组：(ws_id, repo_id, scope_prefix, root_path, status)
    let mut candidates: Vec<(i64, i64, String, String, String)> = Vec::new();
    let prepare_result = gov
        .prepare(
            "SELECT id, repo_id, scope_prefix, root_path, status FROM workspaces
             WHERE repo_id IS NOT NULL",
        )
        .and_then(|mut stmt| {
            let mapped = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?;
            for row in mapped {
                candidates.push(row?);
            }
            Ok(())
        });
    prepare_result.ok()?;
    // 匹配规则：root_path 规范化相等；active 优先，其次 id 最小（确定性）
    let matched = candidates
        .into_iter()
        .filter(|(_, _, _, root_path, _)| normalize_windows_path_key(root_path) == want_root)
        .min_by_key(|(id, _, _, _, status)| (!(*status == "active"), *id));
    let (ws_id, repo_id, scope_prefix) = match matched {
        Some((id, repo_id, scope_prefix, _, _)) => (id, repo_id, scope_prefix),
        None => return None,
    };
    drop(gov);

    // 3. graph.db：repo 最新 snapshot → view_files 计数
    if !graph_path.exists() {
        return None;
    }
    let conn = Connection::open_with_flags(
        graph_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let base_snapshot: Option<i64> = conn
        .query_row(
            "SELECT snapshot_id FROM snapshots WHERE repo_id = ?1
             ORDER BY snapshot_id DESC LIMIT 1",
            rusqlite::params![repo_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    // 无 snapshot：K 层无可用视图，回落旧表（不用 0 覆盖真实计数）
    let base_snapshot = match base_snapshot {
        Some(s) => s,
        None => return None,
    };
    let store = crate::daemon::graph_store::BlobStore::open_with_schema(conn).ok()?;
    let entries = crate::daemon::graph_store::view_api::view_files(
        &store,
        ws_id,
        Some(base_snapshot),
        &scope_prefix,
    )
    .ok()?;
    Some(entries.len())
}

/// 解析三个库路径后调用 [`k_layer_file_count_from_paths`]（生产入口）。
fn k_layer_file_count(workspace_instance_id: &str) -> Option<usize> {
    let registry_path = crate::daemon::config::default_registry_db_path();
    let gov_path = crate::daemon::config::resolve_authority_task_db_path();
    let graph_path = graph_db_path_for_metrics();
    k_layer_file_count_from_paths(&registry_path, &gov_path, &graph_path, workspace_instance_id)
}

/// Windows 路径规范化（与 `snapshot_state::normalize_windows_path` 同口径）：
/// 去 `\\?\` 前缀、统一反斜杠、小写（盘符/路径大小写不敏感）。
fn normalize_windows_path_key(path: &str) -> String {
    let stripped = path.strip_prefix(r"\\?\").unwrap_or(path);
    stripped.replace('/', "\\").to_lowercase()
}

/// graph.db 路径解析（与 `snapshot_state::graph_store_db_path_for_query` 同口径）：
/// `CW_DAEMON_GRAPH_DB` 优先，否则治理权威库同目录下的 `graph.db`。
fn graph_db_path_for_metrics() -> PathBuf {
    if let Ok(path) = std::env::var("CW_DAEMON_GRAPH_DB") {
        let path = PathBuf::from(path);
        if !path.as_os_str().is_empty() {
            return path;
        }
    }
    crate::daemon::config::default_authority_task_db_path()
        .parent()
        .map(|dir| dir.join("graph.db"))
        .unwrap_or_else(|| PathBuf::from("graph.db"))
}

/// `query.complexity_hotspots` —— 复杂度热点（行跨度 Top N）。
pub fn handle_complexity_hotspots(
    conn: &Connection,
    workspace_id: i64,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let limit = get_int_param_or(params, "limit", 20).clamp(1, MAX_RESULT_ROWS);
    let module_filter = get_str_param_or(params, "module_filter", "");
    let mut sql = String::from(
        "SELECT s.qualified_name, s.name, s.kind, s.start_line, s.end_line, fi.rel_path,
                (s.end_line - s.start_line + 1) AS span
         FROM symbols s JOIN file_instances fi ON fi.id = s.file_instance_id
         WHERE fi.workspace_id = ?1 AND s.kind IN ('fn','test_fn','func','function','method')
           AND s.start_line > 0 AND s.end_line >= s.start_line",
    );
    // 占位符编号必须与参数个数一致：无 filter 时 ?1=workspace_id, ?2=limit；
    // 有 filter 时 ?1=workspace_id, ?2=pattern, ?3=limit。之前统一写 LIMIT ?3
    // 但无 filter 分支只传 2 个参数 → SQLite 报
    // "Wrong number of parameters passed to query. Got 2, needed 3"。
    if module_filter.is_empty() {
        sql.push_str(" ORDER BY span DESC LIMIT ?2");
    } else {
        sql.push_str(" AND s.module_path LIKE ?2 ESCAPE '\\'");
        sql.push_str(" ORDER BY span DESC LIMIT ?3");
    }
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| DaemonRpcError::internal_error(format!("complexity prepare: {e}")))?;
    let rows: Result<Vec<Value>, rusqlite::Error> = if module_filter.is_empty() {
        stmt.query_map(rusqlite::params![workspace_id, limit], |row| {
            Ok(json!({
                "qualified_name": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "kind": row.get::<_, String>(2)?,
                "start_line": row.get::<_, i64>(3)?,
                "end_line": row.get::<_, i64>(4)?,
                "file_path": row.get::<_, String>(5)?,
                "line_span": row.get::<_, i64>(6)?,
            }))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("complexity query: {e}")))?
        .collect()
    } else {
        let pattern = format!("%{}%", module_filter.replace('\\', "\\\\").replace('%', "\\%"));
        stmt.query_map(rusqlite::params![workspace_id, pattern, limit], |row| {
            Ok(json!({
                "qualified_name": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "kind": row.get::<_, String>(2)?,
                "start_line": row.get::<_, i64>(3)?,
                "end_line": row.get::<_, i64>(4)?,
                "file_path": row.get::<_, String>(5)?,
                "line_span": row.get::<_, i64>(6)?,
            }))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("complexity query: {e}")))?
        .collect()
    };
    rows.map(Value::Array)
        .map_err(|e| DaemonRpcError::internal_error(format!("complexity query: {e}")))
}

/// `query.coupling_analysis` —— 模块耦合分析（跨模块调用 Top N）。
pub fn handle_coupling_analysis(
    conn: &Connection,
    workspace_id: i64,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let limit = get_int_param_or(params, "limit", 30).clamp(1, MAX_RESULT_ROWS);
    let mut stmt = conn
        .prepare(
            "SELECT c.caller_module, c.callee_module, COUNT(*) AS cnt,
                    COUNT(DISTINCT c.caller_id) AS unique_callers,
                    COUNT(DISTINCT c.callee_id) AS unique_callees
             FROM calls c
             JOIN symbols s ON s.id = c.caller_id
             JOIN file_instances fi ON fi.id = s.file_instance_id
             WHERE fi.workspace_id = ?1 AND c.caller_module != '' AND c.callee_module != ''
               AND c.caller_module != c.callee_module
             GROUP BY c.caller_module, c.callee_module
             ORDER BY cnt DESC LIMIT ?2",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("coupling prepare: {e}")))?;
    let rows = stmt
        .query_map(rusqlite::params![workspace_id, limit], |row| {
            Ok(json!({
                "caller_module": row.get::<_, String>(0)?,
                "callee_module": row.get::<_, String>(1)?,
                "call_count": row.get::<_, i64>(2)?,
                "unique_caller_count": row.get::<_, i64>(3)?,
                "unique_callee_count": row.get::<_, i64>(4)?,
            }))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("coupling query: {e}")))?
        .collect::<Result<Vec<Value>, rusqlite::Error>>()
        .map_err(|e| DaemonRpcError::internal_error(format!("coupling query: {e}")))?;
    Ok(Value::Array(rows))
}

/// `query.function_metrics` —— 单函数度量。
pub fn handle_function_metrics(
    conn: &Connection,
    workspace_id: i64,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let qualified_name = super::dispatch::require_str_param(params, "qualified_name")?;
    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.name, s.kind, s.qualified_name, s.signature, s.start_line, s.end_line,
                    s.has_comment, s.depth, fi.rel_path
             FROM symbols s JOIN file_instances fi ON fi.id = s.file_instance_id
             WHERE fi.workspace_id = ?1 AND s.qualified_name = ?2
             ORDER BY s.start_line ASC LIMIT 1",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("function_metrics prepare: {e}")))?;
    let mut rows = stmt
        .query_map(rusqlite::params![workspace_id, qualified_name], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, String>(9)?,
            ))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("function_metrics query: {e}")))?;
    if let Some(row) = rows.next() {
        let (id, name, kind, qname, signature, start_line, end_line, has_comment, depth, rel_path) =
            row.map_err(|e| DaemonRpcError::internal_error(format!("function_metrics row: {e}")))?;
        let call_count = scalar_i64(
            conn,
            "SELECT COUNT(*) FROM calls WHERE caller_id = ?1",
            id,
        )?;
        let callee_count = scalar_i64(
            conn,
            "SELECT COUNT(DISTINCT callee_id) FROM calls WHERE caller_id = ?1 AND callee_id > 0",
            id,
        )?;
        return Ok(json!({
            "id": id,
            "name": name,
            "kind": kind,
            "qualified_name": qname,
            "signature": signature,
            "start_line": start_line,
            "end_line": end_line,
            "line_span": end_line - start_line + 1,
            "has_comment": has_comment != 0,
            "depth": depth,
            "file_path": rel_path,
            "call_count": call_count,
            "unique_callee_count": callee_count,
        }));
    }
    Ok(Value::Null)
}

/// `query.largest_functions` —— 最大函数列表（行跨度 Top N）。
pub fn handle_largest_functions(
    conn: &Connection,
    workspace_id: i64,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let limit = get_int_param_or(params, "limit", 20).clamp(1, MAX_RESULT_ROWS);
    let module_filter = get_str_param_or(params, "module_filter", "");
    let mut sql = String::from(
        "SELECT s.qualified_name, s.name, fi.rel_path, s.start_line, s.end_line,
                (s.end_line - s.start_line + 1) AS span
         FROM symbols s JOIN file_instances fi ON fi.id = s.file_instance_id
         WHERE fi.workspace_id = ?1 AND s.kind IN ('fn','test_fn','func','function','method')
           AND s.start_line > 0 AND s.end_line >= s.start_line",
    );
    // 占位符编号必须与参数个数一致（同 handle_complexity_hotspots 的修复）：
    // 之前统一写 LIMIT ?3 但无 filter 分支只传 2 个参数 → SQLite 参数数量不匹配。
    if module_filter.is_empty() {
        sql.push_str(" ORDER BY span DESC LIMIT ?2");
    } else {
        sql.push_str(" AND s.module_path LIKE ?2 ESCAPE '\\'");
        sql.push_str(" ORDER BY span DESC LIMIT ?3");
    }
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| DaemonRpcError::internal_error(format!("largest prepare: {e}")))?;
    let rows: Result<Vec<Value>, rusqlite::Error> = if module_filter.is_empty() {
        stmt.query_map(rusqlite::params![workspace_id, limit], |row| {
            Ok(json!({
                "qualified_name": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "file_path": row.get::<_, String>(2)?,
                "start_line": row.get::<_, i64>(3)?,
                "end_line": row.get::<_, i64>(4)?,
                "line_span": row.get::<_, i64>(5)?,
            }))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("largest query: {e}")))?
        .collect()
    } else {
        let pattern = format!("%{}%", module_filter.replace('\\', "\\\\").replace('%', "\\%"));
        stmt.query_map(rusqlite::params![workspace_id, pattern, limit], |row| {
            Ok(json!({
                "qualified_name": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "file_path": row.get::<_, String>(2)?,
                "start_line": row.get::<_, i64>(3)?,
                "end_line": row.get::<_, i64>(4)?,
                "line_span": row.get::<_, i64>(5)?,
            }))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("largest query: {e}")))?
        .collect()
    };
    rows.map(Value::Array)
        .map_err(|e| DaemonRpcError::internal_error(format!("largest query: {e}")))
}

/// `query.most_coupled_functions` —— 耦合最深的函数（被调用次数 Top N）。
pub fn handle_most_coupled_functions(
    conn: &Connection,
    workspace_id: i64,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let limit = get_int_param_or(params, "limit", 20).clamp(1, MAX_RESULT_ROWS);
    let mut stmt = conn
        .prepare(
            "SELECT s.qualified_name, s.name, fi.rel_path, COUNT(c.id) AS incoming
             FROM calls c
             JOIN symbols s ON s.id = c.callee_id
             JOIN file_instances fi ON fi.id = s.file_instance_id
             WHERE fi.workspace_id = ?1 AND c.callee_id > 0
             GROUP BY s.id
             ORDER BY incoming DESC LIMIT ?2",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("most_coupled prepare: {e}")))?;
    let rows = stmt
        .query_map(rusqlite::params![workspace_id, limit], |row| {
            Ok(json!({
                "qualified_name": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "file_path": row.get::<_, String>(2)?,
                "incoming_call_count": row.get::<_, i64>(3)?,
            }))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("most_coupled query: {e}")))?
        .collect::<Result<Vec<Value>, rusqlite::Error>>()
        .map_err(|e| DaemonRpcError::internal_error(format!("most_coupled query: {e}")))?;
    Ok(Value::Array(rows))
}

/// `query.code_health` —— 代码健康检查（按 severity 聚合问题）。
pub fn handle_code_health(
    conn: &Connection,
    workspace_id: i64,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let severity = get_str_param_or(params, "severity", "all");
    let max_span = 80i64;
    let long_functions = scalar_i64_pair(
        conn,
        "SELECT COUNT(*) FROM symbols s JOIN file_instances fi ON fi.id = s.file_instance_id
         WHERE fi.workspace_id = ?1 AND s.kind IN ('fn','test_fn','func','function','method')
           AND (s.end_line - s.start_line + 1) > ?2",
        workspace_id,
        max_span,
    )?;
    let uncommented = scalar_i64(
        conn,
        "SELECT COUNT(*) FROM symbols s JOIN file_instances fi ON fi.id = s.file_instance_id
         WHERE fi.workspace_id = ?1 AND s.kind IN ('fn','test_fn','func','function','method') AND s.has_comment = 0",
        workspace_id,
    )?;
    let dangling_calls = scalar_i64(
        conn,
        "SELECT COUNT(*) FROM calls c JOIN symbols s ON s.id = c.caller_id
         JOIN file_instances fi ON fi.id = s.file_instance_id
         WHERE fi.workspace_id = ?1 AND c.callee_id = 0",
        workspace_id,
    )?;
    let issues = match severity.as_str() {
        "warning" => vec![
            json!({"severity": "warning", "code": "UNCOMMENTED_FUNCTIONS", "count": uncommented}),
            json!({"severity": "warning", "code": "DANGLING_CALLS", "count": dangling_calls}),
        ],
        "error" => vec![
            json!({"severity": "error", "code": "LONG_FUNCTIONS", "count": long_functions}),
        ],
        _ => vec![
            json!({"severity": "error", "code": "LONG_FUNCTIONS", "count": long_functions}),
            json!({"severity": "warning", "code": "UNCOMMENTED_FUNCTIONS", "count": uncommented}),
            json!({"severity": "warning", "code": "DANGLING_CALLS", "count": dangling_calls}),
        ],
    };
    let total: i64 = issues.iter().map(|i| i["count"].as_i64().unwrap_or(0)).sum();
    Ok(json!({ "severity": severity, "total_issues": total, "issues": issues }))
}

/// `query.symbol_content_by_hash` —— 按 content_hash 查询符号内容。
pub fn handle_symbol_content_by_hash(
    conn: &Connection,
    workspace_id: i64,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let content_hash = super::dispatch::require_str_param(params, "content_hash")?;
    let mut stmt = conn
        .prepare(
            "SELECT sc.content, s.name, s.qualified_name, s.kind, fi.rel_path
             FROM symbol_contents sc
             JOIN symbols s ON s.symbol_hash = sc.content_hash
             JOIN file_instances fi ON fi.id = s.file_instance_id
             WHERE fi.workspace_id = ?1 AND sc.content_hash = ?2
             ORDER BY s.start_line ASC LIMIT 1",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("symbol_content_by_hash prepare: {e}")))?;
    let mut rows = stmt
        .query_map(rusqlite::params![workspace_id, content_hash], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("symbol_content_by_hash query: {e}")))?;
    if let Some(row) = rows.next() {
        let (content, name, qname, kind, rel_path) =
            row.map_err(|e| DaemonRpcError::internal_error(format!("row: {e}")))?;
        return Ok(json!({
            "content_hash": content_hash,
            "content": content,
            "name": name,
            "qualified_name": qname,
            "kind": kind,
            "file_path": rel_path,
        }));
    }
    Ok(Value::Null)
}

/// 辅助：查询单个 i64 标量（单 workspace 参数）。
fn scalar_i64(conn: &Connection, sql: &str, workspace_id: i64) -> Result<i64, DaemonRpcError> {
    conn.query_row(sql, rusqlite::params![workspace_id], |row| row.get::<_, i64>(0))
        .map_err(|e| DaemonRpcError::internal_error(format!("scalar query: {e}")))
}

/// 辅助：查询单个 i64 标量（双参数）。
fn scalar_i64_pair(
    conn: &Connection,
    sql: &str,
    a: i64,
    b: i64,
) -> Result<i64, DaemonRpcError> {
    conn.query_row(sql, rusqlite::params![a, b], |row| row.get::<_, i64>(0))
        .map_err(|e| DaemonRpcError::internal_error(format!("scalar query: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tmp_db(tag: &str) -> (Connection, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "srv012_{}_{}",
            tag,
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("{tag}.db"));
        let _ = std::fs::remove_file(&path);
        let conn = Connection::open(&path).unwrap();
        (conn, path)
    }

    fn seed_rollback_config(conn: &Connection) {
        conn.execute_batch(
            "CREATE TABLE rollback_config (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                feature_name TEXT NOT NULL,
                rollback_flag INTEGER NOT NULL DEFAULT 0,
                updated_at REAL NOT NULL DEFAULT 0
            );",
        )
        .unwrap();
    }

    #[test]
    fn test_max_result_rows_sane() {
        assert!(MAX_RESULT_ROWS >= 20);
        assert!(MAX_RESULT_ROWS <= 1000);
    }

    #[test]
    fn test_metrics_rollback_flag_set() {
        let (conn, path) = tmp_db("flag_set");
        seed_rollback_config(&conn);
        conn.execute(
            "INSERT INTO rollback_config (feature_name, rollback_flag, updated_at) VALUES (?1, 1, 100.0)",
            rusqlite::params![RUST_DAEMON_METRICS_FEATURE],
        )
        .unwrap();
        drop(conn);
        let result = handle_is_rust_metrics_rolled_back(
            &json!({"db_path": path.to_string_lossy()}),
        )
        .unwrap();
        assert_eq!(result["rolled_back"], true);
        assert_eq!(result["source"], "rust");
    }

    #[test]
    fn test_metrics_rollback_flag_unset_and_other_feature_ignored() {
        let (conn, path) = tmp_db("flag_unset");
        seed_rollback_config(&conn);
        conn.execute(
            "INSERT INTO rollback_config (feature_name, rollback_flag, updated_at) VALUES ('other_feature', 1, 100.0)",
            [],
        )
        .unwrap();
        drop(conn);
        let result = handle_is_rust_metrics_rolled_back(
            &json!({"db_path": path.to_string_lossy()}),
        )
        .unwrap();
        assert_eq!(result["rolled_back"], false);
    }

    #[test]
    fn test_metrics_latest_row_wins() {
        let (conn, path) = tmp_db("latest_wins");
        seed_rollback_config(&conn);
        conn.execute(
            "INSERT INTO rollback_config (feature_name, rollback_flag, updated_at) VALUES (?1, 1, 100.0)",
            rusqlite::params![RUST_DAEMON_METRICS_FEATURE],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO rollback_config (feature_name, rollback_flag, updated_at) VALUES (?1, 0, 200.0)",
            rusqlite::params![RUST_DAEMON_METRICS_FEATURE],
        )
        .unwrap();
        drop(conn);
        let result = handle_is_rust_metrics_rolled_back(
            &json!({"db_path": path.to_string_lossy()}),
        )
        .unwrap();
        assert_eq!(result["rolled_back"], false);
    }

    #[test]
    fn test_metrics_missing_row_and_table_fail_soft() {
        let (conn, row_path) = tmp_db("row_missing");
        seed_rollback_config(&conn);
        drop(conn);
        let row_result = handle_is_rust_metrics_rolled_back(
            &json!({"db_path": row_path.to_string_lossy()}),
        )
        .unwrap();
        assert_eq!(row_result["rolled_back"], false);

        let (_conn, table_path) = tmp_db("table_missing");
        let table_result = handle_is_rust_metrics_rolled_back(
            &json!({"db_path": table_path.to_string_lossy()}),
        )
        .unwrap();
        assert_eq!(table_result["rolled_back"], false);
    }

    #[test]
    fn test_metrics_directory_path_fail_soft() {
        let path = std::env::temp_dir()
            .join(format!("srv012_dir_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&path);
        let result = handle_is_rust_metrics_rolled_back(
            &json!({"db_path": path.to_string_lossy()}),
        )
        .unwrap();
        assert_eq!(result["rolled_back"], false);
        assert_eq!(result["reason"], "db_open_failed");
    }

    /// 空 workspace（表存在但零行）不得返回 internal_error，须返回全零的 8 字段契约。
    ///
    /// 回归依据：旧实现内联 `SELECT AVG(s.depth)`，无匹配行时 AVG 返回 NULL，
    /// `scalar_f64` 把 NULL 转 f64 失败 → `internal_error`，即任何空 workspace 上
    /// `cw metrics`（RpcDBProxy → query.metrics_summary）必崩。本用例锁定
    /// 「空 workspace 返回全零 8 字段」这一修复后行为。
    #[test]
    fn test_metrics_summary_empty_workspace_returns_zeroed_contract() {
        let (conn, _path) = tmp_db("metrics_summary_empty");
        conn.execute_batch(
            "CREATE TABLE file_instances (id INTEGER PRIMARY KEY, workspace_id INTEGER, \
                status TEXT, total_lines INTEGER, rel_path TEXT); \
             CREATE TABLE symbols (id INTEGER PRIMARY KEY, file_instance_id INTEGER, \
                kind TEXT, has_comment INTEGER, symbol_hash TEXT); \
             CREATE TABLE symbol_contents (content_hash TEXT PRIMARY KEY, content TEXT); \
             CREATE TABLE calls (caller_id INTEGER, callee_id INTEGER);",
        )
        .unwrap();

        let result = handle_metrics_summary(&conn, 1, &json!({}))
            .expect("空 workspace 不得返回 internal_error");

        assert_eq!(result["file_count"], 0);
        assert_eq!(result["function_count"], 0);
        assert_eq!(result["total_lines"], 0);
        assert_eq!(result["total_calls"], 0);
        assert_eq!(result["avg_complexity"], 0.0);
        assert_eq!(result["max_complexity"], 0);
        assert_eq!(result["comment_coverage"], 0.0);
        let dist = result["complexity_distribution"].as_object().unwrap();
        assert_eq!(dist.len(), 4);
        assert!(dist.values().all(|v| v.as_i64() == Some(0)));

        // 8 字段 legacy 契约：缺失或改名即契约破坏（单一真相源 = summary_metrics_summary）。
        assert_eq!(result.as_object().unwrap().len(), 8);
    }

    // ============================================
    // CG-A3：file_count K 层切面（路径参数化，避免环境变量操作）
    // ============================================

    use crate::daemon::graph_store::snapshot_git::build_snapshot;
    use crate::daemon::graph_store::BlobStore;

    /// K 层三库夹具：registry.db / 治理库 / graph.db + git 工作区（不建 snapshot）。
    struct KLayerFixture {
        _dir: tempfile::TempDir,
        registry_path: PathBuf,
        gov_path: PathBuf,
        graph_path: PathBuf,
        ws_root: PathBuf,
    }

    fn k_layer_fixture() -> KLayerFixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let registry_path = dir.path().join("registry.db");
        let gov_path = dir.path().join("callwarden.db");
        let graph_path = dir.path().join("graph.db");

        // registry.db：daemon_workspaces 最小列集（对齐生产 schema 的查询列）
        let registry = Connection::open(&registry_path).expect("registry open");
        registry
            .execute_batch(
                "CREATE TABLE daemon_workspaces (
                    workspace_instance_id TEXT PRIMARY KEY,
                    client_view_root TEXT NOT NULL DEFAULT '',
                    status TEXT NOT NULL DEFAULT 'active'
                );",
            )
            .unwrap();
        drop(registry);

        // 治理库：workspaces 最小列集（对齐生产 schema 的查询列）
        let gov = Connection::open(&gov_path).expect("gov open");
        gov.execute_batch(
            "CREATE TABLE workspaces (
                id INTEGER PRIMARY KEY,
                repo_id INTEGER,
                scope_prefix TEXT NOT NULL DEFAULT '',
                root_path TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'active'
            );",
        )
        .unwrap();
        drop(gov);

        // git 工作区：2 个 .rs 文件 + 1 个被 ignore 规则排除的 .log
        let ws_root = dir.path().join("ws");
        init_ws_repo(&ws_root);
        write_ws_file(&ws_root, "main.rs", "fn main() {}\n");
        write_ws_file(&ws_root, "sub/lib.rs", "fn lib() {}\n");
        write_ws_file(&ws_root, "noise.log", "noise\n");
        git_commit_all(&ws_root, "init");

        KLayerFixture {
            _dir: dir,
            registry_path,
            gov_path,
            graph_path,
            ws_root,
        }
    }

    /// 在 graph.db 为 repo_id 构建一份 snapshot（2 个 .rs 文件）。
    fn seed_graph_snapshot(fx: &KLayerFixture, repo_id: i64) {
        let conn = Connection::open(&fx.graph_path).expect("graph open");
        let store = BlobStore::open_with_schema(conn).expect("store");
        let rules = crate::daemon::ignore_rules::IgnoreRules::from_patterns(vec![
            "*.log".to_string(),
        ]);
        let snap = build_snapshot(&store, &fx.ws_root, repo_id, "HEAD", &rules).expect("snapshot");
        assert!(snap.snapshot_id > 0);
    }

    /// 预置 registry 行 + 治理行（client_view_root 故意用正斜杠写法，验证规范化匹配）。
    fn seed_registry_and_governance(fx: &KLayerFixture, ws_id: i64, repo_id: i64) {
        let registry = Connection::open(&fx.registry_path).unwrap();
        let view_root = fx.ws_root.to_string_lossy().replace('\\', "/");
        registry
            .execute(
                "INSERT INTO daemon_workspaces (workspace_instance_id, client_view_root, status)
                 VALUES ('ws-a', ?1, 'active')",
                rusqlite::params![view_root],
            )
            .unwrap();
        drop(registry);
        let gov = Connection::open(&fx.gov_path).unwrap();
        gov.execute(
            "INSERT INTO workspaces (id, repo_id, scope_prefix, root_path, status)
             VALUES (?1, ?2, '', ?3, 'active')",
            rusqlite::params![ws_id, repo_id, fx.ws_root.to_string_lossy()],
        )
        .unwrap();
        drop(gov);
    }

    fn git(root: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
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

    fn init_ws_repo(root: &Path) {
        std::fs::create_dir_all(root).expect("mkdir");
        git(root, &["init", "-q"]);
        git(root, &["config", "user.email", "t@example.com"]);
        git(root, &["config", "user.name", "t"]);
    }

    fn write_ws_file(root: &Path, rel: &str, content: &str) {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).expect("mkdir");
        }
        std::fs::write(p, content).expect("write");
    }

    fn git_commit_all(root: &Path, msg: &str) {
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", msg]);
    }

    #[test]
    fn test_normalize_windows_path_key() {
        assert_eq!(
            normalize_windows_path_key(r"\\?\C:\Git\Callwarden"),
            r"c:\git\callwarden"
        );
        assert_eq!(
            normalize_windows_path_key("C:/Git/Callwarden"),
            r"c:\git\callwarden"
        );
        assert_eq!(
            normalize_windows_path_key(r"C:\Git\Callwarden"),
            r"c:\git\callwarden"
        );
    }

    #[test]
    fn test_k_layer_file_count_full_chain() {
        let fx = k_layer_fixture();
        seed_graph_snapshot(&fx, 42);
        seed_registry_and_governance(&fx, 7, 42);
        let count = k_layer_file_count_from_paths(
            &fx.registry_path,
            &fx.gov_path,
            &fx.graph_path,
            "ws-a",
        );
        // main.rs + sub/lib.rs；noise.log 被 ignore 规则排除
        assert_eq!(count, Some(2));
    }

    #[test]
    fn test_k_layer_file_count_registry_miss_is_none() {
        let fx = k_layer_fixture();
        seed_graph_snapshot(&fx, 42);
        let count = k_layer_file_count_from_paths(
            &fx.registry_path,
            &fx.gov_path,
            &fx.graph_path,
            "no-such-ws",
        );
        assert_eq!(count, None);
    }

    #[test]
    fn test_k_layer_file_count_governance_mismatch_is_none() {
        let fx = k_layer_fixture();
        seed_graph_snapshot(&fx, 42);
        let registry = Connection::open(&fx.registry_path).unwrap();
        registry
            .execute(
                "INSERT INTO daemon_workspaces (workspace_instance_id, client_view_root, status)
                 VALUES ('ws-a', ?1, 'active')",
                rusqlite::params![fx.ws_root.to_string_lossy()],
            )
            .unwrap();
        drop(registry);
        // 治理库 root_path 与 registry client_view_root 规范化后不相等
        let gov = Connection::open(&fx.gov_path).unwrap();
        gov.execute(
            "INSERT INTO workspaces (id, repo_id, scope_prefix, root_path, status)
             VALUES (7, 42, '', ?1, 'active')",
            rusqlite::params!["C:\\somewhere\\else"],
        )
        .unwrap();
        drop(gov);
        let count = k_layer_file_count_from_paths(
            &fx.registry_path,
            &fx.gov_path,
            &fx.graph_path,
            "ws-a",
        );
        assert_eq!(count, None);
    }

    #[test]
    fn test_k_layer_file_count_no_snapshot_is_none() {
        // 无 snapshot：K 层无可用视图，必须回落旧表计数（None），不得用 0 覆盖真实计数
        let fx = k_layer_fixture();
        seed_registry_and_governance(&fx, 7, 42);
        let count = k_layer_file_count_from_paths(
            &fx.registry_path,
            &fx.gov_path,
            &fx.graph_path,
            "ws-a",
        );
        assert_eq!(count, None);
    }

    #[test]
    fn test_k_layer_file_count_missing_graph_db_is_none() {
        let fx = k_layer_fixture();
        seed_registry_and_governance(&fx, 7, 42);
        let missing = fx.graph_path.with_extension("absent.db");
        let count =
            k_layer_file_count_from_paths(&fx.registry_path, &fx.gov_path, &missing, "ws-a");
        assert_eq!(count, None);
    }

    // ============================================
    // M2-API：query.status 路径观测面
    // ============================================

    use crate::daemon::config::test_env_lock::DAEMON_ENV_LOCK;

    /// 单键环境变量守卫：设置新值，Drop 时恢复原值（panic 也恢复）。
    struct SingleEnvGuard {
        key: &'static str,
        saved: Option<std::ffi::OsString>,
    }

    impl SingleEnvGuard {
        fn set(key: &'static str, value: &Path) -> Self {
            let saved = std::env::var_os(key);
            std::env::set_var(key, value);
            Self { key, saved }
        }
    }

    impl Drop for SingleEnvGuard {
        fn drop(&mut self) {
            match &self.saved {
                Some(v) => std::env::set_var(self.key, v),
                None => std::env::remove_var(self.key),
            }
        }
    }

    /// query.status 输出必须包含 task_db_path / toolchain_db_path 两个字符串
    /// 观测字段（fail-closed：缺失或非字符串即契约破坏）。
    #[test]
    fn test_status_includes_db_path_observation_fields() {
        let (conn, _path) = tmp_db("status_paths_empty");
        conn.execute_batch(
            "CREATE TABLE file_instances (id INTEGER PRIMARY KEY, workspace_id INTEGER, \
                status TEXT); \
             CREATE TABLE symbols (id INTEGER PRIMARY KEY, file_instance_id INTEGER); \
             CREATE TABLE calls (caller_id INTEGER, callee_id INTEGER);",
        )
        .unwrap();
        let result = handle_status(&conn, 1, "ws-a", &json!({})).unwrap();
        let task_db_path = result["task_db_path"]
            .as_str()
            .expect("task_db_path 必须为字符串观测字段");
        let toolchain_db_path = result["toolchain_db_path"]
            .as_str()
            .expect("toolchain_db_path 必须为字符串观测字段");
        assert!(!task_db_path.is_empty());
        assert!(!toolchain_db_path.is_empty());
    }

    /// 配置显式声明的 toolchain_db_path 必须优先出现在观测面
    /// （与 DaemonConfig::resolve_toolchain_db_path 的声明优先语义一致）。
    #[test]
    fn test_observed_toolchain_db_path_explicit_declaration_wins() {
        let _lock = DAEMON_ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let dir = tempfile::tempdir().expect("tempdir");
        let config_path = dir.path().join("daemon.json");
        let declared = dir.path().join("custom-toolchain.db");
        std::fs::write(
            &config_path,
            json!({"toolchain_db_path": declared.to_string_lossy()}).to_string(),
        )
        .expect("write config");
        let _guard = SingleEnvGuard::set("CW_DAEMON_CONFIG", &config_path);
        assert_eq!(observed_toolchain_db_path(), declared);
    }

    /// 配置未声明 toolchain_db_path 时回退权威默认（空值与键缺失均视为未声明）。
    #[test]
    fn test_observed_toolchain_db_path_falls_back_to_authority_default() {
        let _lock = DAEMON_ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let dir = tempfile::tempdir().expect("tempdir");
        let config_path = dir.path().join("daemon.json");
        std::fs::write(&config_path, json!({}).to_string()).expect("write config");
        let _guard = SingleEnvGuard::set("CW_DAEMON_CONFIG", &config_path);
        assert_eq!(
            observed_toolchain_db_path(),
            crate::daemon::config::default_authority_task_db_path()
        );
    }

    /// 配置文件不可读时 fail-soft 回退权威默认（不 panic、不阻塞 status RPC）。
    #[test]
    fn test_observed_toolchain_db_path_unreadable_config_falls_back() {
        let _lock = DAEMON_ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let dir = tempfile::tempdir().expect("tempdir");
        let config_path = dir.path().join("daemon.json");
        std::fs::write(&config_path, "not-json{").expect("write config");
        let _guard = SingleEnvGuard::set("CW_DAEMON_CONFIG", &config_path);
        assert_eq!(
            observed_toolchain_db_path(),
            crate::daemon::config::default_authority_task_db_path()
        );
    }
}
