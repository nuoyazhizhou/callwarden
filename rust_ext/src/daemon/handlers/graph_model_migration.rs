//! 阶段 3 执行入口 RPC（tasks.md 18-remediation-A / design §8.1 阶段 3）
//!
//! Requirements 覆盖：**1.3**、**1.5**（daemon 唯一实现，客户端只走 RPC）、
//! **15.5**（H 层迁移计数一致 + 符号数偏差 ≤1%）、**15.9**（切换失败可按记录回退）。
//!
//! ## 职责边界（薄适配）
//!
//! 本模块**只做**参数校验、调用既有服务、组装 JSON 响应；不含任何迁移/比对/切换
//! 算法：
//!
//! - H 层迁移：[`crate::daemon::migration::migrate_h_layer::migrate_h_layer_from_paths`]（16.1）
//! - 计数/符号数比对：`reindex_compare::{compare_from_paths, compare_h_layer_counts}`（16.2）
//! - 图谱路径切换/回退：`DaemonConfig::{switch_stage3_config_file, rollback_stage3_config_file}`（16.3）
//!
//! ## RPC 清单（`graph_model.migration.*`）
//!
//! | 方法 | 类型 | 说明 |
//! | --- | --- | --- |
//! | `graph_model.migration.status` | 只读 | 三库路径存在性 + H 层逐表行数 |
//! | `graph_model.migration.plan` | 只读 | 迁移表清单、阻断项与可执行判定 |
//! | `graph_model.migration.execute` | 写 | 执行 H 层迁移并用旧库计数复核 |
//! | `graph_model.migration.compare` | 只读 | 重新索引后符号数偏差比对（≤1%） |
//! | `graph_model.migration.switch` | 写 | 切换 daemon 配置图谱路径（含备份） |
//! | `graph_model.migration.rollback` | 写 | 按 `.stage3-backup` 回退图谱路径 |
//!
//! 不变量：
//!
//! 1. **路径参数显式传入**，缺省不推导生产数据根（`$HOME/.callwarden` 等），
//!    避免 CI/测试误触生产库；
//! 2. 只读方法一律 `SQLITE_OPEN_READ_ONLY` 打开旧库，不创建、不写任何库文件；
//! 3. 写方法只经上述既有函数落盘，处理器不做文件搬运/删除；
//! 4. `switch` 沿用既有 fail-closed：目标 `graph.db` 不存在或已指向目标时拒绝；
//!    `rollback` 无 `.stage3-backup` 时拒绝。
//!
//! 写方法在 `dispatch.rs` 的 Protected_Mutation 列表登记，经 daemon 唯一串行化点
//! 执行（Req 14.6）。

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};

use crate::daemon::config::DaemonConfig;
use crate::daemon::dispatch::DaemonRpcError;
use crate::daemon::graph_store::schema::H_LAYER_TABLES;
use crate::daemon::migration::migrate_h_layer::{
    migrate_h_layer_from_paths, H_LAYER_MIGRATION_TABLES,
};
use crate::daemon::migration::reindex_compare::{
    compare_from_paths, compare_h_layer_counts, ComparisonStatus, ReindexCompareOptions,
    DEFAULT_SYMBOL_COUNT_TOLERANCE,
};

/// 阶段 3 执行入口 RPC 方法全集（dispatch 白名单与文档共用单源）。
pub const GRAPH_MODEL_MIGRATION_METHODS: &[&str] = &[
    "graph_model.migration.status",
    "graph_model.migration.plan",
    "graph_model.migration.execute",
    "graph_model.migration.compare",
    "graph_model.migration.switch",
    "graph_model.migration.rollback",
];

/// 未知方法。
pub const E_MIGRATION_UNKNOWN_METHOD: &str = "E_MIGRATION_UNKNOWN_METHOD";
/// 路径参数缺失/为空（不推导隐式生产路径）。
pub const E_MIGRATION_PATH_REQUIRED: &str = "E_MIGRATION_PATH_REQUIRED";
/// 旧库（callwarden.db）只读打开失败。
pub const E_MIGRATION_LEGACY_UNREADABLE: &str = "E_MIGRATION_LEGACY_UNREADABLE";
/// 新图库（graph.db）只读打开失败。
pub const E_MIGRATION_GRAPH_UNREADABLE: &str = "E_MIGRATION_GRAPH_UNREADABLE";
/// 配置图谱路径切换失败（内部含 `E_STAGE_SWITCH_*` 原因）。
pub const E_MIGRATION_SWITCH_FAILED: &str = "E_MIGRATION_SWITCH_FAILED";
/// 配置图谱路径回退失败（内部含 `E_STAGE_SWITCH_*` 原因）。
pub const E_MIGRATION_ROLLBACK_FAILED: &str = "E_MIGRATION_ROLLBACK_FAILED";

/// 判断方法名是否属于阶段 3 执行入口。
pub fn is_graph_model_migration_method(method: &str) -> bool {
    GRAPH_MODEL_MIGRATION_METHODS.contains(&method)
}

/// dispatch 入口：参数校验后委托既有服务。
pub fn dispatch_rpc(method: &str, params: &Value) -> Result<Value, DaemonRpcError> {
    match method {
        "graph_model.migration.status" => migration_status(params),
        "graph_model.migration.plan" => migration_plan(params),
        "graph_model.migration.execute" => migration_execute(params),
        "graph_model.migration.compare" => migration_compare(params),
        "graph_model.migration.switch" => migration_switch(params),
        "graph_model.migration.rollback" => migration_rollback(params),
        other => Err(DaemonRpcError::new(
            E_MIGRATION_UNKNOWN_METHOD,
            format!("未知阶段 3 执行方法: {other}"),
        )),
    }
}

// ============================================
// status / plan（只读）
// ============================================

/// 当前阶段 3 数据面状态：三库存在性 + H 层逐表行数（只读，不建库）。
fn migration_status(params: &Value) -> Result<Value, DaemonRpcError> {
    let legacy = req_path(params, "legacy_path")?;
    let graph = req_path(params, "graph_path")?;
    let governance = opt_path(params, "governance_path")?;

    let legacy_exists = legacy.exists();
    let graph_exists = graph.exists();
    let mut tables: Vec<Value> = Vec::with_capacity(H_LAYER_TABLES.len());
    let legacy_conn = if legacy_exists {
        Some(open_readonly(&legacy, E_MIGRATION_LEGACY_UNREADABLE)?)
    } else {
        None
    };
    let graph_conn = if graph_exists {
        Some(open_readonly(&graph, E_MIGRATION_GRAPH_UNREADABLE)?)
    } else {
        None
    };
    for table in H_LAYER_TABLES {
        let legacy_rows = match legacy_conn.as_ref() {
            Some(conn) => count_table(conn, table, E_MIGRATION_LEGACY_UNREADABLE)?,
            None => 0,
        };
        let graph_rows = match graph_conn.as_ref() {
            Some(conn) => count_table(conn, table, E_MIGRATION_GRAPH_UNREADABLE)?,
            None => 0,
        };
        tables.push(json!({
            "table": table,
            "legacy_rows": legacy_rows,
            "graph_rows": graph_rows,
        }));
    }
    Ok(json!({
        "legacy_path": legacy.display().to_string(),
        "graph_path": graph.display().to_string(),
        "governance_path": governance.as_ref().map(|p| p.display().to_string()),
        "legacy_exists": legacy_exists,
        "graph_exists": graph_exists,
        "governance_exists": governance.as_ref().map(|p| p.exists()),
        "h_layer_tables": tables,
        // 当前 daemon 配置解析出的图谱路径（只读派生，不回写配置）
        "graph_switch": DaemonConfig::default().graph_db_path(),
        "ready": legacy_exists && graph_exists,
    }))
}

/// 迁移计划：既有表清单 + 阻断项 + 可执行判定（只读）。
fn migration_plan(params: &Value) -> Result<Value, DaemonRpcError> {
    let legacy = req_path(params, "legacy_path")?;
    let graph = req_path(params, "graph_path")?;
    let governance = opt_path(params, "governance_path")?;
    let tolerance = opt_f64(params, "tolerance")?.unwrap_or(DEFAULT_SYMBOL_COUNT_TOLERANCE);
    if tolerance < 0.0 || !tolerance.is_finite() {
        return Err(DaemonRpcError::invalid_params(
            "tolerance 必须是有限非负数（0.01 = 1%）".to_string(),
        ));
    }

    let mut blockers: Vec<String> = Vec::new();
    if !legacy.exists() {
        blockers.push(format!("legacy_path_missing: {}", legacy.display()));
    }
    if same_path(&legacy, &graph) {
        blockers.push("legacy_equals_graph: 旧库与目标图库不得是同一文件".to_string());
    }
    match graph.parent() {
        Some(parent) if !parent.as_os_str().is_empty() && !parent.exists() => {
            blockers.push(format!("graph_dir_missing: {}", parent.display()));
        }
        _ => {}
    }

    let tables: Vec<&str> = H_LAYER_MIGRATION_TABLES.iter().map(|t| t.table).collect();
    let can_execute = blockers.is_empty();
    Ok(json!({
        "legacy_path": legacy.display().to_string(),
        "graph_path": graph.display().to_string(),
        "governance_path": governance.as_ref().map(|p| p.display().to_string()),
        "tables": tables,
        "tolerance": tolerance,
        "steps": [
            "migration.execute（H 层逐表迁移 + 计数复核）",
            "migration.compare（重新索引后符号数偏差 ≤ tolerance）",
            "migration.switch（配置图谱路径指向 graph.db）",
        ],
        "blockers": blockers,
        "can_execute": can_execute,
    }))
}

// ============================================
// execute（写）
// ============================================

/// 执行 H 层迁移，并用旧库独立计数复核（Req 15.5）。
fn migration_execute(params: &Value) -> Result<Value, DaemonRpcError> {
    let legacy = req_path(params, "legacy_path")?;
    let graph = req_path(params, "graph_path")?;
    if same_path(&legacy, &graph) {
        return Err(DaemonRpcError::invalid_params(
            "legacy_path 与 graph_path 不得是同一文件".to_string(),
        ));
    }
    let report = migrate_h_layer_from_paths(&legacy, &graph)
        .map_err(|err| DaemonRpcError::new(&err.code, err.message))?;

    let tables: Vec<Value> = report
        .tables
        .iter()
        .map(|t| {
            json!({
                "table": t.table,
                "source_table_present": t.source_table_present,
                "source_rows": t.source_rows,
                "inserted_rows": t.inserted_rows,
                "skipped_rows": t.skipped_rows,
                "target_rows_after": t.target_rows_after,
            })
        })
        .collect();

    // 独立 COUNT(*) 复核：不直接信任迁移时的快照计数
    let legacy_conn = open_readonly(&legacy, E_MIGRATION_LEGACY_UNREADABLE)?;
    let verified = compare_h_layer_counts(&legacy_conn, &report)
        .map_err(|err| DaemonRpcError::new(&err.code, err.message))?;
    let verified_json: Vec<Value> = verified
        .iter()
        .map(|c| {
            json!({
                "table": c.table,
                "legacy_rows": c.legacy_rows,
                "inserted_rows": c.inserted_rows,
                "skipped_rows": c.skipped_rows,
                "target_rows": c.target_rows,
                "matched": c.matched,
            })
        })
        .collect();

    Ok(json!({
        "legacy_path": legacy.display().to_string(),
        "graph_path": graph.display().to_string(),
        "tables": tables,
        "totals": {
            "source": report.total_source_rows(),
            "inserted": report.total_inserted_rows(),
            "skipped": report.total_skipped_rows(),
        },
        "counts_match": report.counts_match(),
        "h_layer_verified": verified_json,
        "verified": verified.iter().all(|c| c.matched),
    }))
}

// ============================================
// compare（只读）
// ============================================

/// 重新索引后符号数比对（Req 15.5，偏差 ≤ tolerance）。
fn migration_compare(params: &Value) -> Result<Value, DaemonRpcError> {
    let legacy = req_path(params, "legacy_path")?;
    let graph = req_path(params, "graph_path")?;
    let governance = req_path(params, "governance_path")?;
    let tolerance = opt_f64(params, "tolerance")?.unwrap_or(DEFAULT_SYMBOL_COUNT_TOLERANCE);
    if tolerance < 0.0 || !tolerance.is_finite() {
        return Err(DaemonRpcError::invalid_params(
            "tolerance 必须是有限非负数（0.01 = 1%）".to_string(),
        ));
    }
    let report = compare_from_paths(
        &legacy,
        &graph,
        &governance,
        &ReindexCompareOptions { tolerance },
    )
    .map_err(|err| DaemonRpcError::new(&err.code, err.message))?;

    let repos: Vec<Value> = report
        .repos
        .iter()
        .map(|r| {
            json!({
                "repo_id": r.repo_id,
                "identity_key": r.identity_key,
                "legacy_symbols": r.legacy_symbols,
                "graph_symbols": r.graph_symbols,
                "deviation": finite_or_null(r.deviation),
                "status": status_str(r.status),
            })
        })
        .collect();
    Ok(json!({
        "tolerance": report.tolerance,
        "within_tolerance": report.within_tolerance(),
        "repos": repos,
        "exceeded_count": report.exceeded().len(),
        "without_baseline_count": report.without_baseline().len(),
        "unmatched_legacy_roots": report.unmatched_legacy_roots,
    }))
}

// ============================================
// switch / rollback（写）
// ============================================

/// 切换 daemon 配置图谱路径到 `graph.db`（含 `<config>.stage3-backup` 备份）。
fn migration_switch(params: &Value) -> Result<Value, DaemonRpcError> {
    let config_path = req_path(params, "config_path")?;
    let graph_path = req_path(params, "graph_path")?;
    let (record, backup) = DaemonConfig::switch_stage3_config_file(&config_path, &graph_path)
        .map_err(|err| {
            DaemonRpcError::new(E_MIGRATION_SWITCH_FAILED, format!("图谱路径切换失败: {err}"))
        })?;
    Ok(json!({
        "record": record_json(&record),
        "backup_path": backup.display().to_string(),
    }))
}

/// 按 `.stage3-backup` 回退图谱路径（Req 15.9）。
fn migration_rollback(params: &Value) -> Result<Value, DaemonRpcError> {
    let config_path = req_path(params, "config_path")?;
    let record = DaemonConfig::rollback_stage3_config_file(&config_path).map_err(|err| {
        DaemonRpcError::new(
            E_MIGRATION_ROLLBACK_FAILED,
            format!("图谱路径回退失败: {err}"),
        )
    })?;
    Ok(json!({ "record": record_json(&record) }))
}

fn record_json(record: &crate::daemon::config::Stage3GraphSwitchRecord) -> Value {
    json!({
        "original_codegraph_db_path_template": record.original_codegraph_db_path_template,
        "original_resolved_graph_path": record.original_resolved_graph_path,
        "graph_db_path": record.graph_db_path.display().to_string(),
        "switched_at": record.switched_at,
    })
}

// ============================================
// helpers
// ============================================

fn req_path(params: &Value, key: &str) -> Result<PathBuf, DaemonRpcError> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| {
            DaemonRpcError::new(
                E_MIGRATION_PATH_REQUIRED,
                format!("缺少非空路径参数 {key}（不推导隐式生产路径）"),
            )
        })
}

fn opt_path(params: &Value, key: &str) -> Result<Option<PathBuf>, DaemonRpcError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => req_path(params, key).map(Some),
    }
}

fn opt_f64(params: &Value, key: &str) -> Result<Option<f64>, DaemonRpcError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| DaemonRpcError::invalid_params(format!("参数 {key} 必须是数字"))),
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b
}

fn open_readonly(path: &Path, code: &str) -> Result<Connection, DaemonRpcError> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| {
        DaemonRpcError::new(code, format!("只读打开失败 {}: {err}", path.display()))
    })
}

/// 统计 H 层表行数；表不存在（老库/空图库）视为 0，不视为错误。
fn count_table(conn: &Connection, table: &str, code: &str) -> Result<u64, DaemonRpcError> {
    let exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .map_err(|err| DaemonRpcError::new(code, format!("读取 sqlite_master 失败: {err}")))?;
    if exists == 0 {
        return Ok(0);
    }
    let count: i64 = conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(|err| {
            DaemonRpcError::new(code, format!("统计表 {table} 行数失败: {err}"))
        })?;
    Ok(count.max(0) as u64)
}

fn status_str(status: ComparisonStatus) -> &'static str {
    match status {
        ComparisonStatus::WithinTolerance => "within_tolerance",
        ComparisonStatus::Exceeded => "exceeded",
        ComparisonStatus::NoLegacyBaseline => "no_legacy_baseline",
    }
}

/// JSON 不支持 Infinity：偏差无穷时输出 null（`status` 已表达超阈值）。
fn finite_or_null(value: f64) -> Value {
    if value.is_finite() {
        json!(value)
    } else {
        Value::Null
    }
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::governance_store::schema::create_governance_schema;
    use crate::daemon::graph_store::schema::ensure_graph_schema;

    fn call(method: &str, params: Value) -> Result<Value, DaemonRpcError> {
        dispatch_rpc(method, &params)
    }

    /// 建带 H 层表的旧库（文件形态，验证只读迁移）
    fn legacy_file(dir: &Path) -> PathBuf {
        let path = dir.join("callwarden.db");
        let conn = Connection::open(&path).expect("建旧库");
        ensure_graph_schema(&conn).expect("旧库 H 层 schema");
        conn.execute(
            "INSERT INTO comments (symbol_hash, comment_type, content, created_at)
             VALUES ('h1', 'doc', 'c1', 1.0)",
            [],
        )
        .expect("旧库注释行");
        path
    }

    #[test]
    fn method_set_is_complete_and_rejects_unknown() {
        assert_eq!(GRAPH_MODEL_MIGRATION_METHODS.len(), 6);
        for method in GRAPH_MODEL_MIGRATION_METHODS {
            assert!(is_graph_model_migration_method(method));
        }
        assert!(!is_graph_model_migration_method("graph_model.repo.list"));
        let err = call("graph_model.migration.unknown", json!({})).unwrap_err();
        assert_eq!(err.code, E_MIGRATION_UNKNOWN_METHOD);
    }

    #[test]
    fn path_params_are_required_without_implicit_defaults() {
        let err = call("graph_model.migration.status", json!({})).unwrap_err();
        assert_eq!(err.code, E_MIGRATION_PATH_REQUIRED);
        let err = call(
            "graph_model.migration.execute",
            json!({ "legacy_path": "  ", "graph_path": "x" }),
        )
        .unwrap_err();
        assert_eq!(err.code, E_MIGRATION_PATH_REQUIRED);
    }

    #[test]
    fn status_and_plan_are_read_only_for_missing_files() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy = dir.path().join("missing-legacy.db");
        let graph = dir.path().join("graph.db");
        let params = json!({
            "legacy_path": legacy.display().to_string(),
            "graph_path": graph.display().to_string(),
        });

        let status = call("graph_model.migration.status", params.clone()).expect("status");
        assert_eq!(status["legacy_exists"], false);
        assert_eq!(status["graph_exists"], false);
        assert_eq!(status["ready"], false);
        assert_eq!(
            status["h_layer_tables"].as_array().map(|a| a.len()),
            Some(H_LAYER_TABLES.len())
        );

        let plan = call("graph_model.migration.plan", params).expect("plan");
        assert_eq!(plan["can_execute"], false);
        assert!(plan["blockers"]
            .as_array()
            .expect("blockers")
            .iter()
            .any(|b| b.as_str().unwrap_or_default().starts_with("legacy_path_missing")));

        // 只读方法不得创建任何库文件
        assert!(!legacy.exists());
        assert!(!graph.exists());
    }

    #[test]
    fn execute_migrates_and_verifies_counts() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy = legacy_file(dir.path());
        let graph = dir.path().join("graph.db");
        let legacy_bytes = std::fs::read(&legacy).expect("读旧库");

        let out = call(
            "graph_model.migration.execute",
            json!({
                "legacy_path": legacy.display().to_string(),
                "graph_path": graph.display().to_string(),
            }),
        )
        .expect("迁移成功");
        assert_eq!(out["counts_match"], true);
        assert_eq!(out["verified"], true);
        assert_eq!(out["totals"]["inserted"], 1);
        assert!(graph.exists(), "execute 必须创建目标图库");
        assert_eq!(
            std::fs::read(&legacy).expect("再读旧库"),
            legacy_bytes,
            "旧库字节不得变化（只读迁移，Req 15.12）"
        );

        // 重跑幂等：全部跳过
        let again = call(
            "graph_model.migration.execute",
            json!({
                "legacy_path": legacy.display().to_string(),
                "graph_path": graph.display().to_string(),
            }),
        )
        .expect("重跑迁移");
        assert_eq!(again["totals"]["inserted"], 0);
        assert_eq!(again["totals"]["skipped"], 1);
        assert_eq!(again["verified"], true);
    }

    #[test]
    fn execute_rejects_same_source_and_target() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy = legacy_file(dir.path());
        let err = call(
            "graph_model.migration.execute",
            json!({
                "legacy_path": legacy.display().to_string(),
                "graph_path": legacy.display().to_string(),
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, "invalid_params");
    }

    #[test]
    fn compare_uses_governance_baseline_and_tolerance() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy_path = dir.path().join("callwarden.db");
        {
            let conn = Connection::open(&legacy_path).expect("建旧库");
            conn.execute_batch(
                "CREATE TABLE workspaces (id INTEGER PRIMARY KEY, root_path TEXT NOT NULL);
                 CREATE TABLE file_instances (
                     id INTEGER PRIMARY KEY,
                     workspace_id INTEGER NOT NULL,
                     rel_path TEXT NOT NULL,
                     abs_path TEXT NOT NULL DEFAULT ''
                 );
                 CREATE TABLE symbols (
                     id INTEGER PRIMARY KEY,
                     file_instance_id INTEGER NOT NULL,
                     symbol_hash TEXT NOT NULL
                 );
                 INSERT INTO workspaces (id, root_path) VALUES (1, '/repo/app');
                 INSERT INTO file_instances (id, workspace_id, rel_path, abs_path)
                     VALUES (10, 1, 'src/a.rs', 'src/a.rs');
                 INSERT INTO symbols (file_instance_id, symbol_hash) VALUES (10, 'h1');",
            )
            .expect("旧库数据");
        }
        let graph_path = dir.path().join("graph.db");
        {
            let conn = Connection::open(&graph_path).expect("建图库");
            ensure_graph_schema(&conn).expect("图库 schema");
        }
        let governance_path = dir.path().join("governance.db");
        {
            let conn = Connection::open(&governance_path).expect("建治理库");
            create_governance_schema(&conn).expect("治理 schema");
            conn.execute(
                "INSERT INTO repos (repo_id, kind, identity_key, owner_key, data_class, created_at)
                 VALUES (1, 'plain', '/repo/app', 'owner', 'production', 1.0)",
                [],
            )
            .expect("repo");
            conn.execute(
                "INSERT INTO workspaces (id, name, root_path, canonical_root, display_root, created_at, repo_id)
                 VALUES (1, 'ws-1', '/repo/app', '/repo/app', '/repo/app', 1.0, 1)",
                [],
            )
            .expect("workspace");
        }

        let out = call(
            "graph_model.migration.compare",
            json!({
                "legacy_path": legacy_path.display().to_string(),
                "graph_path": graph_path.display().to_string(),
                "governance_path": governance_path.display().to_string(),
            }),
        )
        .expect("比对成功");
        assert_eq!(out["tolerance"], DEFAULT_SYMBOL_COUNT_TOLERANCE);
        assert_eq!(out["within_tolerance"], false);
        assert_eq!(out["repos"][0]["repo_id"], 1);
        assert_eq!(out["repos"][0]["legacy_symbols"], 1);
        assert_eq!(out["repos"][0]["graph_symbols"], 0);
        assert_eq!(out["repos"][0]["status"], "exceeded");

        // 缺 governance_path 必须 fail-closed（不回退隐式路径）
        let err = call(
            "graph_model.migration.compare",
            json!({
                "legacy_path": legacy_path.display().to_string(),
                "graph_path": graph_path.display().to_string(),
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, E_MIGRATION_PATH_REQUIRED);
    }

    #[test]
    fn switch_and_rollback_roundtrip_on_temp_config() {
        let dir = tempfile::tempdir().expect("临时目录");
        let config_path = dir.path().join("daemon.json");
        DaemonConfig::default()
            .save_to_file(&config_path)
            .expect("写配置");
        let original = std::fs::read(&config_path).expect("读原配置");
        let graph_path = dir.path().join("graph.db");
        Connection::open(&graph_path).expect("建图库占位");

        let switched = call(
            "graph_model.migration.switch",
            json!({
                "config_path": config_path.display().to_string(),
                "graph_path": graph_path.display().to_string(),
            }),
        )
        .expect("切换成功");
        assert_eq!(
            switched["record"]["graph_db_path"],
            graph_path.display().to_string()
        );
        let loaded = DaemonConfig::load_from_file(&config_path).expect("读切换后配置");
        assert_eq!(loaded.graph_db_path(), graph_path.display().to_string());

        let rolled = call(
            "graph_model.migration.rollback",
            json!({ "config_path": config_path.display().to_string() }),
        )
        .expect("回退成功");
        assert_eq!(
            rolled["record"]["graph_db_path"],
            graph_path.display().to_string()
        );
        assert_eq!(
            std::fs::read(&config_path).expect("读回退后配置"),
            original,
            "回退必须字节级恢复原配置（Req 15.9）"
        );
    }

    #[test]
    fn switch_fails_closed_on_missing_target_and_repeat_switch() {
        let dir = tempfile::tempdir().expect("临时目录");
        let config_path = dir.path().join("daemon.json");
        DaemonConfig::default()
            .save_to_file(&config_path)
            .expect("写配置");
        let missing = dir.path().join("missing-graph.db");
        let err = call(
            "graph_model.migration.switch",
            json!({
                "config_path": config_path.display().to_string(),
                "graph_path": missing.display().to_string(),
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, E_MIGRATION_SWITCH_FAILED);
        assert!(err.message.contains("E_STAGE_SWITCH_TARGET_MISSING"));

        let graph_path = dir.path().join("graph.db");
        Connection::open(&graph_path).expect("建图库占位");
        let params = json!({
            "config_path": config_path.display().to_string(),
            "graph_path": graph_path.display().to_string(),
        });
        call("graph_model.migration.switch", params.clone()).expect("首次切换");
        // 重复切换到同一目标：fail-closed（不得覆盖回退依据）
        let err = call("graph_model.migration.switch", params).unwrap_err();
        assert_eq!(err.code, E_MIGRATION_SWITCH_FAILED);
        assert!(err.message.contains("E_STAGE_SWITCH_NOT_SWITCHED"));
    }
}
