//! 阶段 2 治理库 bootstrap RPC（stage3-checkpoint-G5 整改 / design §8.1 阶段 2）
//!
//! Requirements 覆盖：**15.12**（旧库只读）、**16.5**（新增表白名单）、
//! **17.1/17.12**（合并引用自查与确认门）、**15.5**（`compare` 依赖的
//! `repos` 基线）。
//!
//! ## 缺口背景
//!
//! 阶段 2 的编排（`migration::cli::run_migrate_stage2`：daemon 停机门禁 →
//! 合并计划 → split（含 `create_governance_schema`）→ 合并应用 → 校验 → B2
//! 备份）此前只有库函数，无任何产品入口。生产数据根因此从未生成
//! `governance.db`，`graph_model.migration.compare` 读取 `repos` 直接报
//! `no such table: repos`（检查点证据 §11.3）。
//!
//! ## 职责边界（薄适配）
//!
//! 本模块**只做**参数校验、调用既有服务、组装 JSON 响应；不含任何拆分/合并/
//! 校验算法：
//!
//! - 只读计划：[`collect_merge_inputs`] + [`dedupe_legacy_workspaces`] +
//!   [`render_merge_plan`]
//! - 执行：[`run_migrate_stage2`]（8.1 split + 合并 + 8.2 校验 + 8.3 B2）
//!
//! ## RPC 清单（`graph_model.migration.governance.*`）
//!
//! | 方法 | 类型 | 说明 |
//! | --- | --- | --- |
//! | `graph_model.migration.governance.status` | 只读 | 治理库存在性 + ADR schema 逐表行数 + bootstrap 判定 |
//! | `graph_model.migration.governance.plan` | 只读 | 合并计划渲染、未映射引用与阻断项 |
//! | `graph_model.migration.governance.execute` | 写 | 执行 split/合并/校验/B2（确认门 + 显式路径） |
//!
//! ## daemon 停机门禁（用户决策，2026-12-04）
//!
//! Req 15.12 要求迁移工具只在 daemon 停机时运行。本入口由 **运行中的 daemon**
//! 提供，因此向 [`run_migrate_stage2`] 传入恒 `Ok(())` 的探针并跳过 socket
//! 门禁，理由：daemon 是该库唯一写入者，且本方法在 `dispatch` 的
//! `PROTECTED_MUTATION_METHODS` 串行点执行（与已落地的 H 层迁移 `execute`
//! 同构）。旧库仍以 `mode=ro` 只读 attach，物理上不可改写（Req 15.12 的实质
//! 约束保持）。响应中显式回显 `daemon_probe_skipped` 供证据引用。
//!
//! ## 不变量
//!
//! 1. 路径参数显式传入，缺省不推导生产数据根（避免 CI/测试误触生产库）；
//! 2. 只读方法一律 `SQLITE_OPEN_READ_ONLY` 打开治理库，不创建任何库文件；
//! 3. 写方法只经既有编排函数落盘，处理器不做文件搬运/删除；
//! 4. 目标治理库已存在时 fail-closed（`E_SPLIT_TARGET_EXISTS`，由 split 返回）。

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};

use crate::daemon::data_root::{default_data_root, now_unix_secs};
use crate::daemon::dispatch::DaemonRpcError;
use crate::daemon::governance_store::schema::GOVERNANCE_ADDED_TABLES;
use crate::daemon::identity::register_decision::EligibilityPolicy;
use crate::daemon::migration::cli::{
    collect_merge_inputs, run_migrate_stage2_with_env, MigrateStage2Paths,
};
use crate::daemon::migration::plan_report::{render_merge_plan, PlanConfirmation};
use crate::daemon::migration::workspace_merge::{dedupe_legacy_workspaces, MergeEnvironment};

/// 阶段 2 治理库 bootstrap RPC 方法全集（dispatch 白名单与文档共用单源）。
pub const GOVERNANCE_MIGRATION_METHODS: &[&str] = &[
    "graph_model.migration.governance.status",
    "graph_model.migration.governance.plan",
    "graph_model.migration.governance.execute",
];

/// 未知方法。
pub const E_GOVERNANCE_UNKNOWN_METHOD: &str = "E_GOVERNANCE_UNKNOWN_METHOD";
/// 路径/确认参数缺失或为空（不推导隐式生产路径）。
pub const E_GOVERNANCE_PATH_REQUIRED: &str = "E_GOVERNANCE_PATH_REQUIRED";
/// 旧库（callwarden.db）缺失或不可读。
pub const E_GOVERNANCE_LEGACY_UNREADABLE: &str = "E_GOVERNANCE_LEGACY_UNREADABLE";
/// 治理库不可读。
pub const E_GOVERNANCE_UNREADABLE: &str = "E_GOVERNANCE_UNREADABLE";

/// `compare` 与 bootstrap 判定所需的 ADR schema 表（`repos` 是比对基线核心）。
const GOVERNANCE_REQUIRED_TABLES: &[&str] = &[
    "repos",
    "workspaces",
    "workspace_aliases",
    "projects",
    "project_members",
    "authority_meta",
];

/// 判断方法名是否属于阶段 2 治理库 bootstrap 入口。
pub fn is_governance_migration_method(method: &str) -> bool {
    GOVERNANCE_MIGRATION_METHODS.contains(&method)
}

/// dispatch 入口：参数校验后委托既有服务。
pub fn dispatch_rpc(method: &str, params: &Value) -> Result<Value, DaemonRpcError> {
    if !is_governance_migration_method(method) {
        return Err(DaemonRpcError::new(
            E_GOVERNANCE_UNKNOWN_METHOD,
            format!("未知阶段 2 治理库 bootstrap 方法: {method}"),
        ));
    }
    let data_root = default_data_root();
    let policy = EligibilityPolicy::from_env(&data_root.to_string_lossy());
    let env = MergeEnvironment::production(&policy);
    match method {
        "graph_model.migration.governance.status" => governance_status(params),
        "graph_model.migration.governance.plan" => governance_plan(params, &env),
        "graph_model.migration.governance.execute" => governance_execute(params, &env),
        other => Err(DaemonRpcError::new(
            E_GOVERNANCE_UNKNOWN_METHOD,
            format!("未知阶段 2 治理库 bootstrap 方法: {other}"),
        )),
    }
}

// ============================================
// status（只读）
// ============================================

/// 治理库存在性 + ADR schema 逐表行数 + bootstrap 判定（只读，不建库）。
fn governance_status(params: &Value) -> Result<Value, DaemonRpcError> {
    let legacy = req_path(params, "legacy_path")?;
    let governance = req_path(params, "governance_path")?;
    let registry = opt_path(params, "registry_path")?;
    let b2 = opt_path(params, "b2_path")?;

    let legacy_exists = legacy.exists();
    let governance_exists = governance.exists();
    let conn = if governance_exists {
        Some(open_readonly(&governance, E_GOVERNANCE_UNREADABLE)?)
    } else {
        None
    };

    let mut tables: Vec<Value> = Vec::with_capacity(GOVERNANCE_REQUIRED_TABLES.len());
    let mut all_present = governance_exists;
    for table in GOVERNANCE_REQUIRED_TABLES {
        let present = match conn.as_ref() {
            Some(c) => table_exists(c, table)?,
            None => false,
        };
        let rows = match (conn.as_ref(), present) {
            (Some(c), true) => count_rows(c, table)?,
            _ => 0,
        };
        all_present &= present;
        tables.push(json!({
            "table": table,
            "present": present,
            "rows": rows,
        }));
    }

    Ok(json!({
        "legacy_path": legacy.display().to_string(),
        "legacy_exists": legacy_exists,
        "governance_path": governance.display().to_string(),
        "governance_exists": governance_exists,
        "registry_path": registry.as_ref().map(|p| p.display().to_string()),
        "registry_exists": registry.as_ref().map(|p| p.exists()),
        "b2_path": b2.as_ref().map(|p| p.display().to_string()),
        "b2_exists": b2.as_ref().map(|p| p.exists()),
        "schema_ready": all_present,
        "tables": tables,
        // compare 的前置：旧库可读 + 治理库 ADR schema 完整
        "ready_for_compare": legacy_exists && all_present,
        // bootstrap 只允许在目标不存在时执行（split fail-closed 拒绝覆盖）
        "needs_bootstrap": legacy_exists && !governance_exists,
    }))
}

// ============================================
// plan（只读）
// ============================================

/// 合并计划渲染（只读）：不创建目标库、不改旧库。
fn governance_plan(params: &Value, env: &MergeEnvironment<'_>) -> Result<Value, DaemonRpcError> {
    let legacy = req_path(params, "legacy_path")?;
    let registry = req_path(params, "registry_path")?;
    let governance = req_path(params, "governance_path")?;
    let b2 = opt_path(params, "b2_path")?;

    let mut blockers: Vec<String> = Vec::new();
    if !legacy.exists() {
        return Err(DaemonRpcError::new(
            E_GOVERNANCE_LEGACY_UNREADABLE,
            format!("旧库不存在，无法生成合并计划: {}", legacy.display()),
        ));
    }
    if governance.exists() {
        blockers.push(format!(
            "governance_target_exists: 目标治理库已存在，split 拒绝覆盖（{}）",
            governance.display()
        ));
    }
    match governance.parent() {
        Some(parent) if !parent.as_os_str().is_empty() && !parent.exists() => {
            blockers.push(format!("governance_dir_missing: {}", parent.display()));
        }
        _ => {}
    }

    let inputs = collect_merge_inputs(&legacy, &registry)
        .map_err(|err| DaemonRpcError::new(&err.code, err.message))?;
    let plan = dedupe_legacy_workspaces(&inputs.rows, &inputs.refs, env);
    let rendered = render_merge_plan(&plan, &inputs.refs);
    let unmapped = plan.unmapped_referenced_ids(&inputs.refs);
    let can_execute = blockers.is_empty() && unmapped.is_empty();

    Ok(json!({
        "legacy_path": legacy.display().to_string(),
        "registry_path": registry.display().to_string(),
        "governance_path": governance.display().to_string(),
        "b2_path": b2.as_ref().map(|p| p.display().to_string()),
        "plan_rendered": rendered,
        "views": plan.views.len(),
        "tombstones": plan.tombstones.len(),
        "external_repo_keys": plan.external_repo_identity_keys.len(),
        "unmapped_referenced_ids": unmapped,
        "blockers": blockers,
        "can_execute": can_execute,
        "requires_confirmation": true,
        "steps": [
            "migration.governance.execute（split + 合并 + 校验 + B2，需 confirmed_by/note）",
            "migration.compare（重新索引后符号数偏差 ≤ tolerance）",
        ],
    }))
}

// ============================================
// execute（写）
// ============================================

/// 执行阶段 2 治理库 bootstrap（split + 合并 + 校验 + B2）。
fn governance_execute(params: &Value, env: &MergeEnvironment<'_>) -> Result<Value, DaemonRpcError> {
    let legacy = req_path(params, "legacy_path")?;
    let registry = req_path(params, "registry_path")?;
    let governance = req_path(params, "governance_path")?;
    let confirmed_by = req_str(params, "confirmed_by")?;
    let note = req_str(params, "note")?;
    let b2 = match opt_path(params, "b2_path")? {
        Some(path) => path,
        None => default_b2_path(&governance),
    };

    let paths = MigrateStage2Paths {
        legacy_path: legacy.clone(),
        registry_path: registry.clone(),
        governance_path: governance.clone(),
        b2_path: b2.clone(),
    };
    // 用户决策：daemon 自身是可写库唯一写入者，且在 Protected_Mutation 串行点
    // 执行，跳过 socket 停机探针（旧库仍 mode=ro 只读 attach）。
    let skip_probe = || Ok(());
    let report = run_migrate_stage2_with_env(
        &paths,
        &PlanConfirmation::Confirmed { confirmed_by, note },
        &skip_probe,
        env,
    )
    .map_err(|err| DaemonRpcError::new(&err.code, err.message))?;

    let copied: Vec<Value> = report
        .split
        .copied_tables
        .iter()
        .map(|t| json!({ "table": t.table, "row_count": t.row_count }))
        .collect();
    let apply = &report.apply;

    Ok(json!({
        "legacy_path": legacy.display().to_string(),
        "governance_path": governance.display().to_string(),
        "b2_path": b2.display().to_string(),
        "plan_rendered": report.plan_rendered,
        "split": {
            "copied_tables": copied,
            "skipped_tables": report.split.skipped_tables
                .iter()
                .map(|(name, layer)| json!({ "table": name, "layer": layer }))
                .collect::<Vec<_>>(),
            "new_empty_tables": report.split.new_empty_tables,
            "db_uuid": report.split.db_uuid,
        },
        "apply": {
            "repos_written": apply.repos_written,
            "views_updated": apply.views_updated,
            "alias_tombstones_updated": apply.alias_tombstones_updated,
            "terminal_tombstones_updated": apply.terminal_tombstones_updated,
            "registry_rows_inserted": apply.registry_rows_inserted,
            "dangling_rows_inserted": apply.dangling_rows_inserted,
            "aliases_written": apply.aliases_written,
            "external_keys_without_view": apply.external_keys_without_view,
        },
        "verify_passed": report.verify_passed,
        "verify_summary": report.verify_summary,
        "b2": {
            "path": report.b2.b2_path.display().to_string(),
            "sha256": report.b2.sha256,
            "size_bytes": report.b2.size_bytes,
        },
        // 证据字段：显式声明跳过 socket 停机探针（Req 15.12 实质约束仍成立）
        "daemon_probe_skipped": true,
        "daemon_probe_note": "daemon 为唯一写入者，且在 Protected_Mutation 串行点执行；\
                              旧库以 mode=ro 只读 attach",
    }))
}

// ============================================
// helpers
// ============================================

/// 默认 B2 备份路径：与治理库同目录，`b2-<unix>.db`（不覆盖既有文件）。
fn default_b2_path(governance_path: &Path) -> PathBuf {
    let dir = governance_path.parent().unwrap_or_else(|| Path::new("."));
    dir.join(format!("b2-{}.db", now_unix_secs()))
}

fn req_path(params: &Value, key: &str) -> Result<PathBuf, DaemonRpcError> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| {
            DaemonRpcError::new(
                E_GOVERNANCE_PATH_REQUIRED,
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

fn req_str(params: &Value, key: &str) -> Result<String, DaemonRpcError> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            DaemonRpcError::new(
                E_GOVERNANCE_PATH_REQUIRED,
                format!("缺少非空字符串参数 {key}"),
            )
        })
}

fn open_readonly(path: &Path, code: &str) -> Result<Connection, DaemonRpcError> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| DaemonRpcError::new(code, format!("只读打开失败 {}: {err}", path.display())))
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool, DaemonRpcError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .map_err(|err| {
            DaemonRpcError::new(
                E_GOVERNANCE_UNREADABLE,
                format!("读取 sqlite_master 失败: {err}"),
            )
        })?;
    Ok(count > 0)
}

fn count_rows(conn: &Connection, table: &str) -> Result<u64, DaemonRpcError> {
    let count: i64 = conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(|err| {
            DaemonRpcError::new(
                E_GOVERNANCE_UNREADABLE,
                format!("统计表 {table} 行数失败: {err}"),
            )
        })?;
    Ok(count.max(0) as u64)
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::governance_store::schema::create_governance_schema;

    fn call(method: &str, params: Value) -> Result<Value, DaemonRpcError> {
        dispatch_rpc(method, &params)
    }

    /// 测试环境：规范化恒等、路径恒存在、plain repo 身份。
    ///
    /// 生产 `MergeEnvironment::production` 会把系统临时目录判为 test residue，
    /// 因此 plan/execute 用例直接注入 fixture 环境（与 `migration::cli` 测试同构）。
    macro_rules! make_test_env {
        ($env_ident:ident) => {
            let policy = EligibilityPolicy {
                temp_dirs: vec![],
                program_dirs: vec![],
                data_root: "C:/data_root".to_string(),
            };
            let canon = |s: &str| {
                Ok::<String, crate::daemon::identity::path_canon::PathError>(s.to_string())
            };
            let exists_fn = |_root: &str| true;
            let identify_fn = |root: &str| {
                Ok::<_, crate::daemon::identity::path_canon::PathError>(
                    crate::daemon::identity::git_probe::RepoIdentity {
                        kind: crate::daemon::identity::git_probe::RepoKind::Plain,
                        identity_key: root.to_string(),
                        toplevel: Some(root.to_string()),
                        common_dir: None,
                        git_dir: None,
                        superproject: None,
                        head_commit: None,
                        head_ref: None,
                        hash_algo: None,
                        origin_key: None,
                    },
                )
            };
            let $env_ident = MergeEnvironment {
                policy: &policy,
                canonicalize: &canon,
                exists: &exists_fn,
                identify: &identify_fn,
            };
        };
    }

    /// 建旧库 fixture：workspaces + 一张含 workspace_id 的治理表。
    fn legacy_file(dir: &Path) -> PathBuf {
        let path = dir.join("callwarden.db");
        let conn = Connection::open(&path).expect("建旧库");
        conn.execute_batch(
            "CREATE TABLE workspaces (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 root_path TEXT NOT NULL,
                 created_at REAL NOT NULL,
                 is_active INTEGER NOT NULL DEFAULT 1,
                 description TEXT,
                 active_task_id TEXT,
                 runtime_policy TEXT NOT NULL DEFAULT 'standard'
             );
             CREATE TABLE task_workspace_bindings (
                 binding_id INTEGER PRIMARY KEY,
                 task_id TEXT NOT NULL,
                 workspace_id INTEGER
             );
             INSERT INTO workspaces (id, name, root_path, created_at, is_active)
                 VALUES (1, 'ws', 'C:/repo/app', 1.0, 1);
             INSERT INTO task_workspace_bindings (binding_id, task_id, workspace_id)
                 VALUES (1, 'T-1', 1);",
        )
        .expect("旧库 schema");
        path
    }

    #[test]
    fn method_set_is_complete_and_rejects_unknown() {
        assert_eq!(GOVERNANCE_MIGRATION_METHODS.len(), 3);
        for method in GOVERNANCE_MIGRATION_METHODS {
            assert!(is_governance_migration_method(method));
        }
        assert!(!is_governance_migration_method(
            "graph_model.migration.plan"
        ));
        let err = call("graph_model.migration.governance.unknown", json!({})).unwrap_err();
        assert_eq!(err.code, E_GOVERNANCE_UNKNOWN_METHOD);
    }

    #[test]
    fn path_and_confirmation_params_are_required() {
        let err = call("graph_model.migration.governance.status", json!({})).unwrap_err();
        assert_eq!(err.code, E_GOVERNANCE_PATH_REQUIRED);
        let err = call(
            "graph_model.migration.governance.execute",
            json!({
                "legacy_path": "a.db",
                "registry_path": "r.db",
                "governance_path": "g.db",
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, E_GOVERNANCE_PATH_REQUIRED);
    }

    #[test]
    fn status_reports_missing_schema_without_creating_files() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy = legacy_file(dir.path());
        let governance = dir.path().join("governance.db");
        let params = json!({
            "legacy_path": legacy.display().to_string(),
            "governance_path": governance.display().to_string(),
        });

        let status = call("graph_model.migration.governance.status", params).expect("status");
        assert_eq!(status["legacy_exists"], true);
        assert_eq!(status["governance_exists"], false);
        assert_eq!(status["schema_ready"], false);
        assert_eq!(status["ready_for_compare"], false);
        assert_eq!(status["needs_bootstrap"], true);
        assert_eq!(
            status["tables"].as_array().map(|a| a.len()),
            Some(GOVERNANCE_REQUIRED_TABLES.len())
        );
        assert!(!governance.exists(), "只读 status 不得创建治理库");
    }

    #[test]
    fn status_detects_ready_schema() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy = legacy_file(dir.path());
        let governance = dir.path().join("governance.db");
        {
            let conn = Connection::open(&governance).expect("建治理库");
            create_governance_schema(&conn).expect("治理 schema");
            conn.execute(
                "INSERT INTO repos (repo_id, kind, identity_key, owner_key, data_class, created_at)
                 VALUES (1, 'plain', '/repo/app', 'owner', 'production', 1.0)",
                [],
            )
            .expect("repo");
        }
        let status = call(
            "graph_model.migration.governance.status",
            json!({
                "legacy_path": legacy.display().to_string(),
                "governance_path": governance.display().to_string(),
            }),
        )
        .expect("status");
        assert_eq!(status["schema_ready"], true);
        assert_eq!(status["ready_for_compare"], true);
        assert_eq!(status["needs_bootstrap"], false);
        let repos = status["tables"]
            .as_array()
            .expect("tables")
            .iter()
            .find(|t| t["table"] == "repos")
            .expect("repos 行");
        assert_eq!(repos["rows"], 1);
    }

    #[test]
    fn plan_is_read_only_and_reports_blockers() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy = legacy_file(dir.path());
        let registry = dir.path().join("registry.db");
        let governance = dir.path().join("governance.db");

        let plan = {
            make_test_env!(test_env);
            governance_plan(
                &json!({
                    "legacy_path": legacy.display().to_string(),
                    "registry_path": registry.display().to_string(),
                    "governance_path": governance.display().to_string(),
                }),
                &test_env,
            )
        }
        .expect("plan");
        assert_eq!(plan["can_execute"], true);
        assert_eq!(plan["views"], 1);
        assert!(plan["plan_rendered"]
            .as_str()
            .expect("rendered")
            .contains("view #1"));
        assert!(!governance.exists(), "只读 plan 不得创建治理库");

        // 目标已存在 → 阻断
        Connection::open(&governance).expect("占位治理库");
        let blocked = {
            make_test_env!(test_env);
            governance_plan(
                &json!({
                    "legacy_path": legacy.display().to_string(),
                    "registry_path": registry.display().to_string(),
                    "governance_path": governance.display().to_string(),
                }),
                &test_env,
            )
        }
        .expect("plan");
        assert_eq!(blocked["can_execute"], false);
        assert!(blocked["blockers"]
            .as_array()
            .expect("blockers")
            .iter()
            .any(|b| b
                .as_str()
                .unwrap_or_default()
                .starts_with("governance_target_exists")));
    }

    #[test]
    fn execute_bootstraps_governance_and_unblocks_compare_schema() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy = legacy_file(dir.path());
        let registry = dir.path().join("registry.db");
        let governance = dir.path().join("governance.db");
        let legacy_bytes = std::fs::read(&legacy).expect("读旧库");

        let out = {
            make_test_env!(test_env);
            governance_execute(
                &json!({
                    "legacy_path": legacy.display().to_string(),
                    "registry_path": registry.display().to_string(),
                    "governance_path": governance.display().to_string(),
                    "confirmed_by": "test-user",
                    "note": "按呈现计划执行",
                }),
                &test_env,
            )
        }
        .expect("execute 成功");
        assert_eq!(out["verify_passed"], true);
        assert_eq!(out["daemon_probe_skipped"], true);
        assert!(governance.exists(), "execute 必须创建治理库");
        assert_eq!(
            std::fs::read(&legacy).expect("再读旧库"),
            legacy_bytes,
            "旧库字节不得变化（Req 15.12）"
        );
        // repos 表已就绪（compare 的基线依赖）
        let conn = Connection::open(&governance).expect("读治理库");
        let repos: i64 = conn
            .query_row("SELECT COUNT(*) FROM repos", [], |r| r.get(0))
            .expect("count repos");
        assert!(repos >= 1, "至少一个 repo 行（workspace 绑定）");
        // B2 备份已生成
        let b2 = out["b2"]["path"].as_str().expect("b2 path");
        assert!(Path::new(b2).exists());
        assert!(!out["b2"]["sha256"].as_str().unwrap_or_default().is_empty());

        // 重复执行 fail-closed：目标已存在拒绝覆盖
        let err = {
            make_test_env!(test_env);
            governance_execute(
                &json!({
                    "legacy_path": legacy.display().to_string(),
                    "registry_path": registry.display().to_string(),
                    "governance_path": governance.display().to_string(),
                    "confirmed_by": "test-user",
                    "note": "repeat",
                }),
                &test_env,
            )
        }
        .unwrap_err();
        assert_eq!(err.code, "E_SPLIT_TARGET_EXISTS");
    }

    #[test]
    fn missing_legacy_is_fail_closed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let missing = dir.path().join("missing.db");
        let err = call(
            "graph_model.migration.governance.plan",
            json!({
                "legacy_path": missing.display().to_string(),
                "registry_path": dir.path().join("registry.db").display().to_string(),
                "governance_path": dir.path().join("governance.db").display().to_string(),
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, E_GOVERNANCE_LEGACY_UNREADABLE);
    }

    #[test]
    fn default_b2_path_stays_next_to_governance() {
        let path = default_b2_path(Path::new("C:/data/governance.db"));
        assert_eq!(path.parent().expect("parent"), Path::new("C:/data"));
        let name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .to_string();
        assert!(name.starts_with("b2-") && name.ends_with(".db"));
    }

    #[test]
    fn added_tables_are_used_by_status() {
        // 守卫：schema 白名单变更时本模块的 REQUIRED 清单必须同步
        for table in GOVERNANCE_ADDED_TABLES {
            assert!(
                GOVERNANCE_REQUIRED_TABLES.contains(&table),
                "治理新增表 {table} 未纳入 status 检查清单"
            );
        }
    }
}
