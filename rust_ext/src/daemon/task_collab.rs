//! Task 协同 RPC 模块（multi-llm-contract-collaboration D0/P1）。
//!
//! 提供 Task 状态机与协同 RPC 的 Rust daemon 端逻辑：
//! - `agent.register`
//! - `agent.heartbeat`
//! - `task.create`
//! - `task.claim`
//! - `task.work_next`
//! - `task.report`
//! - `task.handoff`
//! - `task.status`
//! - `task.events`
//! - `task.wait`
//!
//! 状态机直接整合 Call Warden 权威原生表（`tasks`、`task_steps`、`task_events`、`agent_registrations`），
//! 不建立旁路 `daemon_tasks` 表。schema 由 `crate::sqlite_query::migrate_connection`
//! 官方事务化迁移管理（与 Python `_migrate_schema` 同一版本审计，SCHEMA_VERSION=51），
//! 本模块只做只读校验，不再内嵌旁路 DDL。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, Error as RusqliteError, OptionalExtension, Transaction,
    TransactionBehavior};
use serde_json::{json, Map, Value};

use super::assignment_queue::{self, AssignmentProjection};
use super::clock::AuthoritativeClock;
use super::dispatch::{DaemonRpcError, PeerCredential};
use super::task_loop::bootstrap_review_bridge::{
    bootstrap_executor_evidence, bootstrap_reviewer_pass, ExecutorEvidenceInput,
    ExecutorEvidenceStep, ReviewerPassInput,
};
use super::task_loop::operation_store::{
    DedupeOutcome, LedgerProvenance, OperationStore, ParamsRules,
};
use super::task_loop::lifecycle_lease::{
    recover_orphaned_lease_for_task, LeaseIdentity as LifecycleLeaseIdentity,
};
use super::task_loop::role_worker::{
    parse_identity_policy, parse_role_worker_auth, policy_from_envelope_payload,
    validate_and_record as validate_role_worker,
    validate_and_record_worker_first as validate_role_worker_first, RoleWorkerAuth,
    ERR_POLICY_MISMATCH, ERR_POLICY_REQUIRED, ERR_ROLE_MISMATCH, POLICY_LEGACY_IDENTITY_V1,
    POLICY_ROLE_WORKER_V1,
};
use super::task_loop::task_contract_bootstrap::{
    bind_step_to_executor_role_contract, bootstrap_task_governance_contracts, BootstrapInput,
};
use super::task_loop::task_contract_revise::{append_task_contract_revision, ContractReviseInput};
use super::task_supersede::{validate_supersede_schema, verify_registered_identity};
use task_collab_contract_repair::normalize_p0l_repair_envelope;

use crate::canonicalize::sha256_hex;
use crate::daemon::config::default_registry_db_path;
use crate::daemon::workspace::{normalize_identity_root, WorkspaceRegistry};
use crate::daemon::workspace_reconciliation::{
    ensure_reconciliation_table, resolve_create_authority, resolve_status_authority,
    UnifiedAuthority,
};
use crate::sqlite_query::{current_schema_version, migrate_connection, RUST_SCHEMA_VERSION};

#[path = "task_collab_types.rs"]
mod task_collab_types;
pub(crate) use task_collab_types::ActionIdentity;
pub use task_collab_types::TaskCollabStore;
#[path = "task_collab_contract.rs"]
mod task_collab_contract;
#[path = "task_collab_contract_repair.rs"]
mod task_collab_contract_repair;
#[path = "task_collab_evidence.rs"]
mod task_collab_evidence;
#[path = "task_collab_gate.rs"]
mod task_collab_gate;
#[path = "task_collab_governance.rs"]
mod task_collab_governance;
#[path = "task_collab_identity.rs"]
mod task_collab_identity;
#[path = "task_collab_lease.rs"]
mod task_collab_lease;
#[path = "task_collab_lifecycle.rs"]
mod task_collab_lifecycle;
#[path = "task_collab_lifecycle_apply.rs"]
mod task_collab_lifecycle_apply;
#[path = "task_collab_lifecycle_ops.rs"]
mod task_collab_lifecycle_ops;
// R2（T-1797728137302-c2cc69ac · S-1797728461506-ceba1260）：证据钉扎域——
// 与 lifecycle 同级挂载；lifecycle 经 PreparedEvidence 不透明句柄消费
//（pin_report_evidence / pin_handoff_evidence / attach_to_envelope /
// verify_unchanged），revision 与激活态不离开 pin 模块。
#[path = "task_collab_review_evidence_pin.rs"]
mod task_collab_review_evidence_pin;
#[path = "task_collab_planning.rs"]
mod task_collab_planning;
#[path = "task_collab_query.rs"]
mod task_collab_query;
#[path = "task_collab_shared.rs"]
mod task_collab_shared;
#[path = "task_collab_symbol.rs"]
mod task_collab_symbol;
#[path = "task_collab_verdict.rs"]
mod task_collab_verdict;
pub(crate) use task_collab_shared::*;

// ============================================
// 官方迁移后必须存在的 Task 协同权威表（只读校验清单）
// ============================================

const TASK_COLLAB_TABLES: [&str; 5] = [
    "tasks",
    "task_steps",
    "task_events",
    "agent_registrations",
    "action_identities",
];

/// SQLite writer lock acquisition is the only retryable boundary for governance
/// mutations.  Once an immediate transaction has been acquired, the caller
/// owns the writer slot and must not replay a partially executed handler.
const SQLITE_BUSY_RETRY_ATTEMPTS: usize = 5;
const SQLITE_BUSY_RETRY_BACKOFF_MS: [u64; SQLITE_BUSY_RETRY_ATTEMPTS - 1] = [100, 300, 750, 1500];

fn is_sqlite_busy(error: &RusqliteError) -> bool {
    matches!(
        error,
        RusqliteError::SqliteFailure(sqlite_error, _)
            if matches!(
                sqlite_error.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            )
    )
}

/// Start a writer transaction with bounded retries at the lock-acquisition
/// boundary.  This is deliberately not a generic handler retry: the callback
/// has not run until `BEGIN IMMEDIATE` succeeds, so a retry cannot duplicate
/// task events, verdicts, or ledger rows.
pub(crate) fn begin_immediate_with_retry<'a>(
    conn: &'a Connection,
    operation: &str,
) -> Result<Transaction<'a>, DaemonRpcError> {
    fn attempt<'a>(
        conn: &'a Connection,
        operation: &str,
        attempt_no: usize,
    ) -> Result<Transaction<'a>, DaemonRpcError> {
        match Transaction::new_unchecked(&*conn, TransactionBehavior::Immediate) {
            Ok(transaction) => Ok(transaction),
            Err(error)
                if is_sqlite_busy(&error) && attempt_no + 1 < SQLITE_BUSY_RETRY_ATTEMPTS =>
            {
                std::thread::sleep(Duration::from_millis(
                    SQLITE_BUSY_RETRY_BACKOFF_MS[attempt_no],
                ));
                attempt(conn, operation, attempt_no + 1)
            }
            Err(error) => Err(DaemonRpcError::internal_error(format!(
                "开启 {} 事务失败: {}",
                operation, error
            ))),
        }
    }

    attempt(conn, operation, 0)
}

/// BR-01：task.create 必须显式提供非空 `workspace_instance_id`；禁止空实例
/// 合成 `ws-{id}`（曾掩盖 A′ phantom binding：`ws-1` 在注册表不存在却可绑定）。
pub(crate) const ERR_TASK_WORKSPACE_INSTANCE_REQUIRED: &str = "E_TASK_WORKSPACE_INSTANCE_REQUIRED";

/// O1（backlog §23.5）：governed 建卡（携带 `task_contract_envelope`）必须同时携带
/// 非空 `role_contracts`，禁止创建无法 bootstrap 治理投影的空投影任务。
pub(crate) const ERR_TASK_CONTRACT_REQUIRED: &str = "E_TASK_CONTRACT_REQUIRED";

/// legacy 合成 instance 形态判定：`ws-<digits>`（不含稳定哈希 instance）。
fn is_legacy_synthesized_instance(instance: &str) -> bool {
    let body = instance.strip_prefix("ws-").unwrap_or("");
    !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit())
}

/// 该 workspace 的 capture 链是否**全部**为 legacy `ws-<digits>` 形态。
///
/// 空链返回 false（首个 capture 走正常路径，无需 adoption）。任一稳定 instance
/// 存在即 false——已进入 canonical 权威，不再允许换 instance。
fn legacy_chain_only(conn: &Connection, workspace_id: i64) -> Result<bool, DaemonRpcError> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT workspace_instance_id FROM workspace_authority_captures \
             WHERE workspace_id = ?1",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("capture 链形态查询准备失败: {e}")))?;
    let rows = stmt
        .query_map(params![workspace_id], |r| r.get::<_, String>(0))
        .map_err(|e| DaemonRpcError::internal_error(format!("capture 链形态读取失败: {e}")))?;
    let mut any = false;
    for inst in rows {
        any = true;
        let inst = inst.map_err(|e| {
            DaemonRpcError::internal_error(format!("capture 链 instance 解析失败: {e}"))
        })?;
        if !is_legacy_synthesized_instance(&inst) {
            return Ok(false);
        }
    }
    Ok(any)
}

/// 该 workspace 最新一条 capture 的 `(capture_id, capture_revision)`。
fn workspace_latest_capture(
    conn: &Connection,
    workspace_id: i64,
) -> Result<Option<(String, i64)>, DaemonRpcError> {
    conn.query_row(
        "SELECT workspace_capture_id, capture_revision FROM workspace_authority_captures \
         WHERE workspace_id = ?1 ORDER BY capture_revision DESC, rowid DESC LIMIT 1",
        params![workspace_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(|e| DaemonRpcError::internal_error(format!("workspace 最新 capture 读取失败: {e}")))
}

/// 在 `task.create` 同一事务内追加 workspace authority capture + 不可变 binding
/// （cw-role-handoff-task-loop.md §8.1.1）。
///
/// - workspace 不存在 → `E_WORKSPACE_AUTHORITY_MISMATCH` fail-closed（不得用客户端
///   numeric id 补齐）；
/// - `workspace_instance_id` 缺失/空白 → `E_TASK_WORKSPACE_INSTANCE_REQUIRED`
///   （BR-01：生产路径禁止 empty-instance → `ws-{id}` synthesis）；
/// - workspace 已有 capture 时，请求 instance 必须等于该 workspace 最近 capture 的
///   instance（numeric/instance 配对，`E_WORKSPACE_AUTHORITY_MISMATCH`），禁止
///   同一 workspace 换 instance / 制造第二权威；
/// - workspace_capture rule row 不可读 → `E_WORKSPACE_AUTHORITY_MISMATCH`
///   （capability 未就绪，禁止无 provenance 绑定）；
/// - 同 workspace/instance 已有 capture 时只允许相同稳定 identity 的 re-attestation
///   （revision 递增、supersedes 指向前一条），identity 改变 → mismatch。
pub(crate) fn bind_task_to_workspace(
    tx: &Transaction<'_>,
    task_id: &str,
    workspace_id: i64,
    workspace_instance_id: &str,
    created_by: &str,
) -> Result<(String, String), DaemonRpcError> {
    bind_task_to_workspace_inner(
        tx,
        task_id,
        workspace_id,
        workspace_instance_id,
        created_by,
        false,
    )
}

/// 带「legacy-only 链 → canonical 再认证」许可的绑定入口。
///
/// 仅 `task.create` handler 在 [`TaskCollabStore::verify_canonical_adoption`]
/// 逐项证明通过后调用；其它入口（split/plan/supersede 等）仍使用
/// [`bind_task_to_workspace`]（不允许换 instance）。
pub(crate) fn bind_task_to_workspace_adopting(
    tx: &Transaction<'_>,
    task_id: &str,
    workspace_id: i64,
    workspace_instance_id: &str,
    created_by: &str,
) -> Result<(String, String), DaemonRpcError> {
    bind_task_to_workspace_inner(
        tx,
        task_id,
        workspace_id,
        workspace_instance_id,
        created_by,
        true,
    )
}

fn bind_task_to_workspace_inner(
    tx: &Transaction<'_>,
    task_id: &str,
    workspace_id: i64,
    workspace_instance_id: &str,
    created_by: &str,
    allow_canonical_adoption: bool,
) -> Result<(String, String), DaemonRpcError> {
    // 0. workspace 必须真实存在。
    let ws_exists: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM workspaces WHERE id = ?1",
            params![workspace_id],
            |r| r.get(0),
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("workspace 存在性校验失败: {}", e)))?;
    if ws_exists == 0 {
        return Err(DaemonRpcError::new(
            "E_WORKSPACE_AUTHORITY_MISMATCH",
            format!(
                "task-DB 中不存在 workspace_id={}（不得用客户端 numeric id 补齐）",
                workspace_id
            ),
        ));
    }

    // 0b. BR-01：blank instance 在领域写之前拒绝，绝不合成 ws-{id}。
    let instance_id = workspace_instance_id.trim();
    if instance_id.is_empty() {
        return Err(DaemonRpcError::new(
            ERR_TASK_WORKSPACE_INSTANCE_REQUIRED,
            format!(
                "task.create 必须显式传入非空 workspace_instance_id（workspace_id={}）；\
                 禁止 empty-instance 合成 ws-{{id}}",
                workspace_id
            ),
        ));
    }

    // 0c. BR-01：numeric/instance 配对——workspace 已确立权威 instance 时，请求必须一致。
    // 防止同 workspace 换 instance（曾产生 phantom `ws-1` binding：注册表无该 instance
    // 却可绑定）；capture 链 append-only，权威以最近一条为准。
    let authoritative_instance: Option<String> = tx
        .query_row(
            "SELECT workspace_instance_id FROM workspace_authority_captures \
             WHERE workspace_id = ?1 \
             ORDER BY capture_revision DESC, rowid DESC LIMIT 1",
            params![workspace_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("workspace 权威 instance 读取失败: {}", e))
        })?;
    if let Some(auth_instance) = authoritative_instance {
        if auth_instance != instance_id {
            // T-1788392053931-05b8a0e4：reconciliation 迁移期同一 task-DB workspace 的
            // capture 链可能并存 legacy ws-1 与 canonical 稳定 instance（如 4baea3ff…）。
            // 权威以稳定身份 instance 为准：resolve_create_authority 已按 instance 判定
            // (workspace, instance) 配对并记录 append-only alias；此处不得用「最新 capture
            // 的 instance」重新推导权威并拒绝 canonical instance（曾致 live tuple
            // 1102/4baea3ff… create 必败）。仅当请求 instance 在本 workspace 的 capture
            // 链中完全未确立（同 workspace 换新 instance / 合成 / 跨项目）时 fail-closed。
            let established: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM workspace_authority_captures \
                     WHERE workspace_id = ?1 AND workspace_instance_id = ?2",
                    params![workspace_id, instance_id],
                    |r| r.get(0),
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!(
                        "workspace instance 确立性读取失败: {}",
                        e
                    ))
                })?;
            if established == 0 {
                // Bounded legacy→canonical re-attestation:
                // 仅当现有 capture 链**全部**是 legacy `ws-<digits>`、请求实例非 legacy、
                // 且调用方已用 daemon registry 证明请求实例属于同一 owner+物理根
                // （`verify_canonical_adoption`）时，才允许为同一 workspace 追加首个
                // canonical capture。任一条件不满足仍 fail-closed（含跨项目/phantom）。
                let legacy_only = allow_canonical_adoption
                    && !is_legacy_synthesized_instance(instance_id)
                    && legacy_chain_only(tx, workspace_id)?;
                if !legacy_only {
                    return Err(DaemonRpcError::new(
                        "E_WORKSPACE_AUTHORITY_MISMATCH",
                        format!(
                            "workspace_id={} 权威 workspace_instance_id={}，请求 {} 不一致且未在\
                             本 workspace capture 链确立；禁止同一 workspace 换 instance / 合成 ws-{{id}}",
                            workspace_id, auth_instance, instance_id
                        ),
                    ));
                }
            }
        }
    }

    // 1. capture c14n rule row 必须可读（capability 未就绪 fail-closed）。
    let capture_rules_hash: String = tx
        .query_row(
            "SELECT rules_hash FROM canonicalization_rule_sets \
             WHERE domain = 'workspace_capture' AND canonicalization_version = 'workspace-capture-c14n/v1'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| {
            DaemonRpcError::new(
                "E_WORKSPACE_AUTHORITY_MISMATCH",
                format!("workspace_capture rule row 不可用（capability 未就绪）: {}", e),
            )
        })?;

    // 2. 从 workspace 行派生稳定身份字段（root/name 只读，不依赖客户端提交）。
    let (name, root_path): (String, String) = tx
        .query_row(
            "SELECT name, root_path FROM workspaces WHERE id = ?1",
            params![workspace_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("读取 workspace 行失败: {}", e)))?;
    let root_hash = sha256_hex(root_path.as_bytes());
    let manifest_payload = serde_json::json!({
        "workspace_id": workspace_id,
        "workspace_name": name,
        "root_path_hash": root_hash,
        "manifest_format_version": "workspace-manifest-c14n/v1",
    });
    let manifest_payload_json = serde_json::to_string(&manifest_payload).unwrap_or_default();
    let manifest_hash = sha256_hex(manifest_payload_json.as_bytes());
    let identity_hash = crate::daemon::task_loop::create::registry_identity_hash(
        &instance_id,
        &root_hash,
        &root_hash,
        &manifest_hash,
    );

    // 3. capture 链：同 workspace/instance/identity 才允许追加，否则 mismatch。
    let latest: Option<(String, i64, String)> = tx
        .query_row(
            "SELECT workspace_capture_id, capture_revision, registry_identity_hash \
             FROM workspace_authority_captures \
             WHERE workspace_id = ?1 AND workspace_instance_id = ?2 \
             ORDER BY capture_revision DESC LIMIT 1",
            params![workspace_id, instance_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| DaemonRpcError::internal_error(format!("capture 链读取失败: {}", e)))?;
    let (capture_id, revision, supersedes) = match &latest {
        Some((_, _, prev_hash)) if prev_hash != &identity_hash => {
            return Err(DaemonRpcError::new(
                "E_WORKSPACE_AUTHORITY_MISMATCH",
                format!(
                    "workspace 稳定 identity 改变：既有 registry_identity_hash={} 与当前={} 不一致；\
                     旧 task 必须 UNVERIFIED，不得 UPDATE 原 binding",
                    prev_hash, identity_hash
                ),
            ));
        }
        Some((prev_capture_id, prev_revision, _)) => (
            format!("wc-{}-{}", instance_id, rand_val()),
            prev_revision + 1,
            Some(prev_capture_id.clone()),
        ),
        None => {
            // legacy→canonical 再认证：新 instance 的 capture 链必须从 revision=1 开始，
            // 否则 `next_action` 的链连续性门禁（COUNT == MAX per instance）会判定断链，
            // TokenSlim 等被收敛项目的首个任务将永远无法生成治理投影。
            // `supersedes_capture_id` 可跨 instance 指向本 workspace 最新一条（legacy），
            // 只表达「本 workspace 权威已切换」，不参与该 instance 的计数连续性。
            let sup = if allow_canonical_adoption {
                workspace_latest_capture(tx, workspace_id)?.map(|(prev_id, _)| prev_id)
            } else {
                None
            };
            (format!("wc-{}-{}", instance_id, rand_val()), 1, sup)
        }
    };
    let now = authoritative_now_text();
    let registry_identity_payload_json = serde_json::to_string(&serde_json::json!({
        "workspace_instance_id": instance_id,
        "client_view_root_hash": root_hash,
        "host_real_root_hash": root_hash,
        "workspace_manifest_hash": manifest_hash,
    }))
    .unwrap_or_default();

    // 4. 追加 workspace_authority_captures（append-only）。
    tx.execute(
        "INSERT INTO workspace_authority_captures \
         (workspace_capture_id, workspace_id, capture_revision, supersedes_capture_id, \
          daemon_workspace_id, workspace_instance_id, capture_canonicalization_version, \
          capture_canonicalization_rules_hash, registry_identity_payload_json, \
          registry_identity_hash, workspace_manifest_payload_json, workspace_manifest_hash, \
          client_view_root_hash, host_real_root_hash, created_by, authoritative_created_at) \
         VALUES (?1, ?2, ?3, ?4, 0, ?5, 'workspace-capture-c14n/v1', ?6, ?7, ?8, ?9, ?10, ?11, ?11, ?12, ?13)",
        params![
            capture_id,
            workspace_id,
            revision,
            supersedes,
            instance_id,
            capture_rules_hash,
            registry_identity_payload_json,
            identity_hash,
            manifest_payload_json,
            manifest_hash,
            root_hash,
            created_by,
            now,
        ],
    )
    .map_err(|e| DaemonRpcError::internal_error(format!("追加 workspace_authority_captures 失败: {}", e)))?;

    // 5. 不可变 task→workspace binding（引用刚追加的 capture）。
    let binding_id = format!("tb-{}-{}", task_id, instance_id);
    tx.execute(
        "INSERT INTO task_workspace_bindings \
         (task_id, workspace_id, workspace_binding_id, workspace_capture_id, \
          created_by, authoritative_created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            task_id,
            workspace_id,
            binding_id,
            capture_id,
            created_by,
            now
        ],
    )
    .map_err(|e| {
        DaemonRpcError::internal_error(format!("写入 task_workspace_bindings 失败: {}", e))
    })?;

    Ok((binding_id, capture_id))
}

/// 构造 E_LEASE_CLOCK_UNAVAILABLE（fail-closed，Req 14.30）。
///
/// daemon serve 装配未注入 AuthoritativeClock 时，Lease 写操作一律拒绝，
/// 绝不降级为客户端时钟或非受保护写。
fn lease_clock_unavailable(action: &str, task_id: &str, role: &str) -> DaemonRpcError {
    DaemonRpcError::new(
        "E_LEASE_CLOCK_UNAVAILABLE",
        format!(
            "{}（task={} role={}）需要 daemon 权威时钟但未注入；\
             请确认 daemon 装配调用了 TaskCollabStore::with_clock(AuthoritativeClock)",
            action, task_id, role
        ),
    )
}

fn step_field(step: &Map<String, Value>, name: &str) -> String {
    let Some(value) = step.get(name) else {
        return String::new();
    };
    if let Some(text) = value.as_str() {
        return text.to_string();
    }
    if value.is_null() {
        return String::new();
    }
    serde_json::to_string(value).unwrap_or_default()
}

/// 从 Role Contract JSON 中提取字段（字符串原样；数组/对象序列化为 JSON 文本）。
fn contract_field(contract: &Map<String, Value>, name: &str) -> String {
    let Some(value) = contract.get(name) else {
        return String::new();
    };
    if let Some(text) = value.as_str() {
        return text.to_string();
    }
    if value.is_null() {
        return String::new();
    }
    serde_json::to_string(value).unwrap_or_default()
}

/// A3 角色独立性判定：independent_reviewer 与 implementer/tester/evidence
/// 不能共享 agent_instance_id 或 session_id（设计 §5）；coordinator 不受限。
fn roles_conflict(a: &str, b: &str) -> bool {
    let a_independent = a == "independent_reviewer" || a == "reviewer";
    let b_independent = b == "independent_reviewer" || b == "reviewer";
    let a_work = matches!(a, "implementer" | "tester" | "evidence");
    let b_work = matches!(b, "implementer" | "tester" | "evidence");
    (a_independent && b_work) || (b_independent && a_work)
}

/// A3 角色独立性门禁：同一 agent_instance_id 或 session_id 不得同时持有
/// 相互冲突的角色（如 implementer 与 independent_reviewer）。
/// 查询所有 active 且角色非空、角色与目标角色冲突、instance/session 相同的
/// 注册行（含当前 agent 自身的历史角色），命中即拒绝。
fn check_role_independence(
    conn: &Connection,
    instance_id: &str,
    session_id: &str,
    role: &str,
    agent_id: &str,
) -> Result<(), DaemonRpcError> {
    if role.is_empty() || (instance_id.is_empty() && session_id.is_empty()) {
        return Ok(());
    }
    let mut stmt = conn
        .prepare(
            // 空 agent_instance_id 不得参与匹配：注册时 instance 为空是合法状态（如
            // 单进程 MCP server 没有实例隔离概念），若直接写 `agent_instance_id = ?2`
            // 会让 ?2="" 命中**所有** instance 为空的历史行，造成跨 agent 假阳性
            // （实测：implementer 注册后任何 reviewer 认领都被拒，报
            // E_ROLE_INDEPENDENCE_VIOLATION 且把无关 agent 列为冲突方）。
            // session 侧原本就有 `!= ''` 守卫，instance 侧此前漏了，此处补齐。
            "SELECT agent_id, agent_instance_id, session_id, role
             FROM agent_registrations
             WHERE status = 'active' AND role != '' AND role != ?1
               AND ((?2 != '' AND agent_instance_id = ?2)
                    OR (session_id != '' AND session_id = ?3))",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("独立性门禁查询失败: {}", e)))?;
    let rows = stmt
        .query_map(params![role, instance_id, session_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("独立性门禁映射失败: {}", e)))?;
    for row in rows.flatten() {
        let (other_agent, other_instance, other_session, other_role) = row;
        if roles_conflict(role, &other_role) {
            return Err(DaemonRpcError::new(
                "E_ROLE_INDEPENDENCE_VIOLATION",
                format!(
                    "角色独立性门禁拒绝: 角色 {} (agent={}, instance={}, session={}) 与 角色 {} \
                     冲突，instance/session 不可共享（当前 agent={}）",
                    other_role, other_agent, other_instance, other_session, role, agent_id,
                ),
            ));
        }
    }
    Ok(())
}

/// 在调用方已有事务中持久化 Role Contract（A3，task.create 路径）。
pub(crate) fn insert_role_contracts(
    tx: &Transaction<'_>,
    task_id: &str,
    contracts: &[Value],
    created_by: &str,
    ts: f64,
) -> Result<(), DaemonRpcError> {
    for (idx, raw) in contracts.iter().enumerate() {
        let contract = raw.as_object().ok_or_else(|| {
            DaemonRpcError::invalid_params("role_contracts 的每一项必须是 JSON object")
        })?;
        let role = contract
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if role.is_empty() {
            return Err(DaemonRpcError::invalid_params(
                "role_contracts 每项必须包含 role",
            ));
        }
        let contract_id = format!("RC-{}-{}-{}", task_id, role, idx);
        tx.execute(
            "INSERT INTO role_contracts
             (contract_id, task_id, step_id, role, skill_id, skill_version,
              prompt_template_id, prompt_hash, allowed_paths, forbidden_paths,
              commands, acceptance_checks, required_evidence, handoff_to,
              independence, revision, is_current, created_at, created_by)
             VALUES (?1, ?2, '', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 1, 1, ?15, ?16)",
            params![
                contract_id, task_id, role,
                contract_field(contract, "skill_id"),
                contract_field(contract, "skill_version"),
                contract_field(contract, "prompt_template_id"),
                contract_field(contract, "prompt_hash"),
                contract_field(contract, "allowed_paths"),
                contract_field(contract, "forbidden_paths"),
                contract_field(contract, "commands"),
                contract_field(contract, "acceptance_checks"),
                contract_field(contract, "required_evidence"),
                contract_field(contract, "handoff_to"),
                contract_field(contract, "independence"),
                ts, created_by,
            ],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("role_contract 写入失败: {}", e)))?;
    }
    Ok(())
}

/// 从 task.create 输入构造 revision-1 Task Contract envelope。
///
/// CLI 会在同一个 RPC 中提交三条 legacy role_contracts；这里把同一份任务
/// 范围、步骤验收和交接语义规范化为 daemon 的现代 Task Contract，随后由
/// `bootstrap_task_governance_contracts` 在当前事务内追加 revision/lineage/binding。
/// 这样新任务不会再出现“legacy role_contracts 已有、next-action 却无合同”的
/// 半套投影。
pub(crate) fn task_create_contract_envelope(
    task_id: &str,
    title: &str,
    description: &str,
    steps: &[Value],
) -> Value {
    let files: Vec<Value> = steps
        .iter()
        .filter_map(|step| step.get("target_file").and_then(Value::as_str))
        .flat_map(|raw| raw.split([',', ';', '+']))
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(|path| Value::String(path.replace('\\', "/")))
        .collect();
    let acceptance: Vec<Value> = steps
        .iter()
        .filter_map(|step| step.get("check_items"))
        .filter(|items| !items.is_null())
        .cloned()
        .collect();
    serde_json::json!({
        "contract_id": format!("TC-{task_id}"),
        "revision": 1,
        "profile": "code_change",
        "objective": {
            "statement": title,
            "description": description,
            "source": "task.create"
        },
        "interfaces": {
            "rpc": "task.create",
            "task_id": task_id
        },
        "allowed_edit_scope": {
            "files": files,
            "symbols": [],
            "generated_from": "task steps"
        },
        "acceptance_clauses": acceptance,
        "risks": [{"id": "governance", "statement": "partial projection is forbidden"}],
        "rollback": {"strategy": "append-only historical records; failed transaction rolls back"},
        "dependencies": [],
        "handoff": {"from": "executor", "to": "reviewer", "independence_requirement": "required"},
        "source": {"kind": "task.create", "task_id": task_id}
    })
}

/// P0-L step1：task.create 的 identity policy fail-closed 解析。
///
/// 决策矩阵（caller envelope 绝不忽略）：
/// - caller envelope 存在 → envelope 是权威来源，必须含合法 `identity_policy`；
///   顶层 `identity_policy` 只允许与之一致或缺席，否则 mismatch；
/// - envelope 缺失 + 顶层显式 `legacy_identity_v1` → 生成 generic envelope 并注入
///   该 policy（显式 legacy 兼容通道）；
/// - envelope 缺失 + 顶层 `role_worker_v1` → `E_TASK_IDENTITY_POLICY_REQUIRED`
///   （role worker 任务必须携带完整 canonical envelope）；
/// - envelope 缺失 + policy 缺失/非法 → `E_TASK_IDENTITY_POLICY_REQUIRED`。
fn resolve_task_create_identity_policy(
    params: &Value,
    task_id: &str,
) -> Result<(String, Value), DaemonRpcError> {
    let expected_contract_id = format!("TC-{task_id}");
    let envelope_raw = params
        .get("task_contract_envelope")
        .filter(|value| !value.is_null());
    if let Some(raw) = envelope_raw {
        // caller envelope 优先：接受 object 或 JSON string 两种承载形式。
        let envelope: Value = if let Some(text) = raw.as_str() {
            serde_json::from_str(text).map_err(|_| {
                DaemonRpcError::new(
                    ERR_POLICY_REQUIRED,
                    "task_contract_envelope 字符串不是合法 JSON",
                )
            })?
        } else {
            raw.clone()
        };
        let policy = parse_identity_policy(&envelope)?;
        // 顶层 identity_policy 若存在必须与 envelope 一致（mismatch fail-closed）。
        if let Some(top) = params
            .get("identity_policy")
            .filter(|value| !value.is_null())
        {
            let declared = top
                .as_str()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    DaemonRpcError::new(
                        ERR_POLICY_REQUIRED,
                        "顶层 identity_policy 必须是非空字符串",
                    )
                })?;
            if declared != policy {
                return Err(DaemonRpcError::new(
                    ERR_POLICY_MISMATCH,
                    format!(
                        "顶层 identity_policy {declared} 与 Task Contract envelope {policy} 不一致"
                    ),
                ));
            }
        }
        // envelope 必须锚定当前任务且是 revision-1（防止跨任务/超版本注入）。
        let object = envelope.as_object().ok_or_else(|| {
            DaemonRpcError::new(
                ERR_POLICY_REQUIRED,
                "task_contract_envelope 必须是 JSON object",
            )
        })?;
        let contract_id = object
            .get("contract_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if contract_id != expected_contract_id {
            return Err(DaemonRpcError::new(
                ERR_POLICY_MISMATCH,
                format!("task_contract_envelope contract_id {contract_id} 必须等于 {expected_contract_id}"),
            ));
        }
        return Ok((policy, envelope));
    }
    // envelope 缺失：只接受顶层显式声明，且只有 legacy 允许由 daemon 生成 generic envelope。
    let declared = params
        .get("identity_policy")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(declared) = declared else {
        return Err(DaemonRpcError::new(
            ERR_POLICY_REQUIRED,
            "task.create 缺少 identity_policy：必须提供含合法 identity_policy 的 task_contract_envelope，或显式顶层 identity_policy",
        ));
    };
    match declared {
        POLICY_LEGACY_IDENTITY_V1 => Ok((POLICY_LEGACY_IDENTITY_V1.to_string(), Value::Null)),
        POLICY_ROLE_WORKER_V1 => Err(DaemonRpcError::new(
            ERR_POLICY_REQUIRED,
            "identity_policy=role_worker_v1 必须携带完整 canonical task_contract_envelope，禁止由 daemon 隐式生成",
        )),
        other => Err(DaemonRpcError::new(
            ERR_POLICY_MISMATCH,
            format!("identity_policy {other} 未知；仅支持 {POLICY_LEGACY_IDENTITY_V1} / {POLICY_ROLE_WORKER_V1}"),
        )),
    }
}

/// P0-L step2：envelope 是否声明了 identity policy 槽位（只判存在性，不做解析）。
///
/// 无槽位 = 未声明，按 legacy 原路径继续（绝不静默默认任何 policy）；
/// 有槽位则必须经 `parse_identity_policy` fail-closed 解析。
fn envelope_has_policy_slot(envelope: &Value) -> bool {
    envelope
        .as_object()
        .map(|object| {
            object.contains_key("identity_policy") || object.contains_key("identity_policies")
        })
        .unwrap_or(false)
}

/// P0-L step2：bootstrap/revise 的 role_worker_v1 门禁（事务内调用）。
///
/// expected adjudicator Role Worker credential 必须在同一事务内通过校验并追加
/// append-only runtime provenance；返回已校验的 `RoleWorkerAuth` 供调用方做事件归属。
/// 独立 reviewer proof 由调用方按路径强制：legacy 路径用
/// `validate_reviewer_lease_for_adjudication`，worker 路径用
/// `validate_reviewer_lease_proof_server_side`（P0-L R2，禁止 raw token）。
fn enforce_role_worker_governance_write(
    tx: &Transaction<'_>,
    params: &Value,
    peer: &PeerCredential,
    bound_workspace: i64,
    task_id: &str,
    method: &str,
    missing_message: &str,
) -> Result<RoleWorkerAuth, DaemonRpcError> {
    let auth = parse_role_worker_auth(params)?
        .ok_or_else(|| DaemonRpcError::new(ERR_POLICY_REQUIRED, missing_message))?;
    validate_role_worker(
        tx,
        &auth,
        &peer.owner_key(),
        bound_workspace,
        task_id,
        method,
        "adjudicator",
    )?;
    Ok(auth)
}

/// P0-L pre-policy bootstrap authorization.  This is intentionally separate
/// from normal `role_worker_auth`: a task whose contract has no parseable
/// `identity_policy` cannot yet use the ordinary credential-gated path.
///
/// The transport peer is the owner authority, while the supplied worker,
/// instance, and session identify the already-enrolled adjudicator that is
/// allowed to perform this one fixed repair.  No raw credential is accepted,
/// returned, or persisted by this route.
fn verify_p0l_bootstrap_adjudicator(
    tx: &Transaction<'_>,
    peer: &PeerCredential,
    role_worker_id: &str,
    role_instance_id: &str,
) -> Result<(), DaemonRpcError> {
    let owner_key = peer.owner_key();
    let role_status: Option<(String, String)> = tx
        .query_row(
            "SELECT role,status FROM role_workers WHERE role_worker_id=?1 AND owner_key=?2",
            params![role_worker_id, owner_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| {
            DaemonRpcError::internal_error(format!(
                "读取 P0-L bootstrap adjudicator worker 失败: {error}"
            ))
        })?;
    let Some((role, status)) = role_status else {
        return Err(DaemonRpcError::new(
            "E_P0L_BOOTSTRAP_ADJUDICATOR_REQUIRED",
            "P0-L pre-policy bootstrap 需要当前 owner 的 registered adjudicator Role Worker",
        ));
    };
    if role != "adjudicator" || status != "active" {
        return Err(DaemonRpcError::new(
            "E_P0L_BOOTSTRAP_ADJUDICATOR_REQUIRED",
            "P0-L pre-policy bootstrap 只允许 active adjudicator Role Worker",
        ));
    }
    let instance_active: bool = tx
        .query_row(
            "SELECT COUNT(*) FROM role_worker_instances \
             WHERE role_instance_id=?1 AND role_worker_id=?2 AND owner_key=?3 AND status='active'",
            params![role_instance_id, role_worker_id, owner_key],
            |row| row.get::<_, i64>(0).map(|value| value == 1),
        )
        .map_err(|error| {
            DaemonRpcError::internal_error(format!(
                "读取 P0-L bootstrap adjudicator instance 失败: {error}"
            ))
        })?;
    if !instance_active {
        return Err(DaemonRpcError::new(
            "E_P0L_BOOTSTRAP_ADJUDICATOR_INSTANCE_REQUIRED",
            "P0-L pre-policy bootstrap 需要 active adjudicator Role Instance",
        ));
    }
    Ok(())
}

fn p0l_bootstrap_safe_id(
    params: &Map<String, Value>,
    name: &str,
) -> Result<String, DaemonRpcError> {
    let value = params
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            DaemonRpcError::new(
                "E_P0L_BOOTSTRAP_PARAM_REQUIRED",
                format!("task.p0l_identity_policy_bootstrap_repair 缺少字段 {name}"),
            )
        })?;
    if value.len() > 160
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':'))
    {
        return Err(DaemonRpcError::new(
            "E_P0L_BOOTSTRAP_PARAM_INVALID",
            format!("task.p0l_identity_policy_bootstrap_repair 字段 {name} 必须是无秘密 opaque id"),
        ));
    }
    Ok(value.to_string())
}

impl TaskCollabStore {
    /// P0-L pre-policy bootstrap repair.  This is the narrowly-scoped escape
    /// hatch that repairs the missing policy without asking the blocked task
    /// to claim itself first.
    pub fn handle_p0l_identity_policy_bootstrap_repair(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        const TASK_ID: &str = "T-1787801315246-e3e3a08c";
        const REPAIR_CODE: &str = "p0l_identity_policy_v1";
        let object = params.as_object().ok_or_else(|| {
            DaemonRpcError::invalid_params(
                "task.p0l_identity_policy_bootstrap_repair 参数必须是 JSON object",
            )
        })?;
        const ALLOWED_KEYS: [&str; 8] = [
            "task_id",
            "request_id",
            "workspace_instance_id",
            "workspace_id",
            "repair_code",
            "role_worker_id",
            "role_instance_id",
            "role_session_id",
        ];
        if let Some(key) = object
            .keys()
            .find(|key| !ALLOWED_KEYS.contains(&key.as_str()))
        {
            return Err(DaemonRpcError::new(
                "E_P0L_BOOTSTRAP_PARAM_NOT_ALLOWED",
                format!("task.p0l_identity_policy_bootstrap_repair 不接受字段 {key}"),
            ));
        }
        let task_id = p0l_bootstrap_safe_id(object, "task_id")?;
        if task_id != TASK_ID {
            return Err(DaemonRpcError::new(
                "E_P0L_BOOTSTRAP_TASK_NOT_ALLOWED",
                "P0-L pre-policy bootstrap 仅允许冻结的 P0-L task",
            ));
        }
        let request_id = p0l_bootstrap_safe_id(object, "request_id")?;
        let workspace_instance_id = p0l_bootstrap_safe_id(object, "workspace_instance_id")?;
        let repair_code = p0l_bootstrap_safe_id(object, "repair_code")?;
        if repair_code != REPAIR_CODE {
            return Err(DaemonRpcError::new(
                "E_P0L_BOOTSTRAP_CODE_INVALID",
                "P0-L pre-policy bootstrap repair code 不匹配",
            ));
        }
        let role_worker_id = p0l_bootstrap_safe_id(object, "role_worker_id")?;
        let role_instance_id = p0l_bootstrap_safe_id(object, "role_instance_id")?;
        let role_session_id = p0l_bootstrap_safe_id(object, "role_session_id")?;
        let workspace_id = optional_workspace_id_param(params).ok_or_else(|| {
            DaemonRpcError::new(
                "E_P0L_BOOTSTRAP_WORKSPACE_REQUIRED",
                "P0-L pre-policy bootstrap 必须携带 workspace_id > 0",
            )
        })?;
        let method = "task.p0l_identity_policy_bootstrap_repair";
        let operation_store = OperationStore;
        let mut conn = self.conn.lock().unwrap();
        // Authorization must run before any ledger lookup: a replay is not an
        // authorization oracle for an untrusted owner/worker/instance.
        let tx = conn.unchecked_transaction().map_err(|error| {
            DaemonRpcError::internal_error(format!(
                "开启 P0-L pre-policy bootstrap 事务失败: {error}"
            ))
        })?;
        let bound_workspace = task_bound_workspace_id(&tx, &task_id, Some(workspace_id))?;
        let binding_instance: String = tx
            .query_row(
                "SELECT c.workspace_instance_id FROM task_workspace_bindings b \
                 JOIN workspace_authority_captures c ON c.workspace_capture_id=b.workspace_capture_id \
                 WHERE b.task_id=?1 AND b.workspace_id=?2",
                params![task_id, bound_workspace],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| {
                DaemonRpcError::internal_error(format!(
                    "读取 P0-L bootstrap workspace authority 失败: {error}"
                ))
            })?
            .ok_or_else(|| {
                DaemonRpcError::new(
                    "E_P0L_BOOTSTRAP_AUTHORITY_UNAVAILABLE",
                    "P0-L task 缺少可复核的 workspace authority capture",
                )
            })?;
        if binding_instance != workspace_instance_id {
            return Err(DaemonRpcError::new(
                "E_WORKSPACE_AUTHORITY_MISMATCH",
                "P0-L task binding workspace_instance_id 与 bootstrap 请求不一致",
            ));
        }
        verify_p0l_bootstrap_adjudicator(
            &tx,
            &peer,
            &role_worker_id,
            &role_instance_id,
        )?;
        let (rules, canonical_params_hash) = match operation_store.dedupe(
            &tx,
            &workspace_instance_id,
            method,
            &request_id,
            params,
        )? {
            DedupeOutcome::Replay {
                response_or_error_json,
            } => {
                if let Some(error) = response_or_error_json.get("error") {
                    return Err(DaemonRpcError::new(
                        error
                            .get("code")
                            .and_then(Value::as_str)
                            .unwrap_or("E_P0L_BOOTSTRAP_REPLAY_ERROR"),
                        error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("P0-L pre-policy bootstrap replay was rejected"),
                    ));
                }
                let mut replay = response_or_error_json;
                if let Some(object) = replay.as_object_mut() {
                    object.insert("replayed".to_string(), Value::Bool(true));
                }
                return Ok(replay);
            }
            DedupeOutcome::FirstRequest {
                rules,
                canonical_params_hash,
            } => (rules, canonical_params_hash),
        };
        let provenance = LedgerProvenance {
            workspace_id: Some(workspace_id),
            task_id: Some(task_id.clone()),
            ..Default::default()
        };
        macro_rules! reject {
            ($code:expr, $message:expr) => {{
                let error = DaemonRpcError::new($code, $message);
                let body = json!({
                    "error": {"code": error.code, "message": error.message}
                });
                let _ = operation_store.record_result(
                    &tx,
                    &workspace_instance_id,
                    method,
                    &request_id,
                    &rules,
                    &canonical_params_hash,
                    &provenance,
                    &body,
                );
                let _ = tx.commit();
                return Err(error);
            }};
        }

        let current: (String, i64, String, String) = match tx.query_row(
            "SELECT contract_id,revision,contract_hash,envelope_payload \
             FROM task_contract_revisions WHERE task_id=?1 ORDER BY revision DESC LIMIT 1",
            [&task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        ) {
            Ok(value) => value,
            Err(_) => reject!(
                "E_P0L_BOOTSTRAP_CONTRACT_REQUIRED",
                "P0-L task 缺少可追加的 Task Contract revision"
            ),
        };
        let (contract_id, current_revision, current_hash, payload) = current;
        if policy_from_envelope_payload(&payload).is_some() {
            reject!(
                "E_P0L_BOOTSTRAP_ALREADY_RESOLVED",
                "P0-L 当前 Task Contract 已声明 identity_policy"
            );
        }
        let prior_repair: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id=?1 AND reason_code='p0l_identity_policy_repaired'",
                [&task_id],
                |row| row.get(0),
            )
            .map_err(|error| {
                DaemonRpcError::internal_error(format!(
                    "查询 P0-L pre-policy bootstrap ledger 失败: {error}"
                ))
            })?;
        if prior_repair > 0 {
            reject!(
                "E_P0L_BOOTSTRAP_ALREADY_USED",
                "P0-L pre-policy bootstrap repair exception 已经使用"
            );
        }
        let envelope = normalize_p0l_repair_envelope(
            &payload,
            &contract_id,
            current_revision + 1,
            &current_hash,
            &task_id,
        )?;
        append_task_contract_revision(
            &tx,
            &ContractReviseInput {
                task_id: task_id.clone(),
                envelope,
                expected_previous_hash: current_hash.clone(),
                created_by: role_worker_id.clone(),
            },
            bound_workspace,
        )?;
        let ts = task_now_ts();
        let owner_key = peer.owner_key();
        let audit_payload = json!({
            "request_id": request_id,
            "repair_code": REPAIR_CODE,
            "mode": "pre_policy_bootstrap",
            "role_worker_id": role_worker_id,
            "role_instance_id": role_instance_id,
            "role_session_id": role_session_id,
        });
        tx.execute(
            "INSERT INTO role_runtime_provenance (event_id,workspace_id,task_id,action_type,role_worker_id,role_instance_id,role_session_id,runtime_payload_json,recorded_at) VALUES (?1,?2,?3,'task.p0l_identity_policy_bootstrap_repair',?4,?5,?6,?7,?8)",
            params![
                format!("RRP-{}", &sha256_hex(format!("{task_id}:{request_id}").as_bytes())[..24]),
                bound_workspace,
                task_id,
                role_worker_id,
                role_instance_id,
                role_session_id,
                serde_json::to_string(&audit_payload).map_err(|error| {
                    DaemonRpcError::internal_error(format!(
                        "序列化 P0-L bootstrap provenance 失败: {error}"
                    ))
                })?,
                ts,
            ],
        )
        .map_err(|error| {
            DaemonRpcError::internal_error(format!(
                "记录 P0-L bootstrap provenance 失败: {error}"
            ))
        })?;
        let reason = json!({
            "request_id": request_id,
            "repair_code": REPAIR_CODE,
            "mode": "pre_policy_bootstrap",
            "previous_revision": current_revision,
            "previous_contract_hash": current_hash,
            "new_revision": current_revision + 1,
            "role_worker_id": role_worker_id,
            "role_instance_id": role_instance_id,
            "role_session_id": role_session_id,
        })
        .to_string();
        Self::append_task_event(
            &tx,
            &task_id,
            "in_progress",
            "in_progress",
            "p0l_identity_policy_repaired",
            &reason,
            &owner_key,
            &role_session_id,
            "adjudicator",
            self.next_seq(),
            ts,
        )?;
        let response = json!({
            "ok": true,
            "task_id": task_id,
            "repair_code": REPAIR_CODE,
            "policy": POLICY_ROLE_WORKER_V1,
            "revision": current_revision + 1,
            "request_id": request_id,
            "mode": "pre_policy_bootstrap",
            "replayed": false,
        });
        operation_store.record_result(
            &tx,
            &workspace_instance_id,
            method,
            &request_id,
            &rules,
            &canonical_params_hash,
            &provenance,
            &response,
        )?;
        tx.commit().map_err(|error| {
            DaemonRpcError::internal_error(format!(
                "提交 P0-L pre-policy bootstrap 事务失败: {error}"
            ))
        })?;
        Ok(response)
    }
}

/// P0-L：读取任务当前（最新）Task Contract 的 identity policy。
///
/// 供 bootstrap/revise、next_action、claim 的 policy 路由使用；缺失或非法值返回
/// None，由调用方按 fail-closed 语义拒绝，绝不静默降级为任一 policy。
pub(crate) fn get_current_task_contract_policy(
    conn: &Connection,
    task_id: &str,
) -> Result<Option<String>, DaemonRpcError> {
    let payload: Option<String> = conn
        .query_row(
            "SELECT envelope_payload FROM task_contract_revisions \
             WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
            params![task_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("查询 task contract policy 失败: {e}"))
        })?;
    Ok(payload.as_deref().and_then(policy_from_envelope_payload))
}

/// P0-L step3：任务合同 identity policy 三态（供 claim / next_action 区分 fail-closed 语义）。
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TaskContractPolicyState {
    /// 不存在任何合同 revision：P0-L 之前的历史任务 → 保持 legacy 原路径，绝不引入新门禁。
    NoContractRevision,
    /// 存在合同 revision 但 identity_policy 缺失/为空 → 禁止隐式降级到任一 policy，
    /// 调用方必须 fail-closed 拒绝（或在只读投影中呈现 diagnosis）。
    Unresolved,
    /// 具体 policy 声明（可能是未知字符串，由调用方判定合法性并 fail-closed）。
    Declared(String),
}

/// P0-L step3：读取任务当前（最新）合同 revision 的 identity policy 三态。
///
/// 与 `get_current_task_contract_policy` 的区别：本函数区分「无合同」与「合同但无合法
/// policy」，claim 必须对后者 fail-closed，绝不静默按 legacy 放行。
pub(crate) fn get_current_task_contract_policy_state(
    conn: &Connection,
    task_id: &str,
) -> Result<TaskContractPolicyState, DaemonRpcError> {
    let payload: Option<String> = conn
        .query_row(
            "SELECT envelope_payload FROM task_contract_revisions \
             WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
            params![task_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("查询 task contract policy 状态失败: {e}"))
        })?;
    let Some(payload) = payload else {
        return Ok(TaskContractPolicyState::NoContractRevision);
    };
    Ok(match policy_from_envelope_payload(&payload) {
        Some(policy) => TaskContractPolicyState::Declared(policy),
        None => TaskContractPolicyState::Unresolved,
    })
}

/// 查询任务是否有冻结的 Role Contract（A3 门禁用）。
fn task_has_contracts(conn: &Connection, task_id: &str) -> Result<bool, DaemonRpcError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM role_contracts WHERE task_id = ?1",
            params![task_id],
            |r| r.get(0),
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("查询 role_contracts 失败: {}", e)))?;
    Ok(count > 0)
}

/// 查询任务指定角色的当前（is_current=1）Role Contract。
fn get_current_role_contract(
    conn: &Connection,
    task_id: &str,
    role: &str,
) -> Result<Option<Map<String, Value>>, DaemonRpcError> {
    let row = conn
        .query_row(
            "SELECT contract_id, skill_id, skill_version, prompt_template_id, prompt_hash,
                    allowed_paths, forbidden_paths, commands, acceptance_checks,
                    required_evidence, handoff_to, independence, revision, created_by
             FROM role_contracts
             WHERE task_id = ?1 AND role = ?2 AND is_current = 1
             ORDER BY revision DESC LIMIT 1",
            params![task_id, role],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, i64>(12)?,
                    r.get::<_, String>(13)?,
                ))
            },
        )
        .optional()
        .map_err(|e| DaemonRpcError::internal_error(format!("查询 role_contract 失败: {}", e)))?;
    Ok(row.map(
        |(
            contract_id,
            skill_id,
            skill_version,
            prompt_template_id,
            prompt_hash,
            allowed_paths,
            forbidden_paths,
            commands,
            acceptance_checks,
            required_evidence,
            handoff_to,
            independence,
            revision,
            created_by,
        )| {
            let mut m = Map::new();
            m.insert("contract_id".to_string(), Value::String(contract_id));
            m.insert("task_id".to_string(), Value::String(task_id.to_string()));
            m.insert("role".to_string(), Value::String(role.to_string()));
            m.insert("skill_id".to_string(), Value::String(skill_id));
            m.insert("skill_version".to_string(), Value::String(skill_version));
            m.insert(
                "prompt_template_id".to_string(),
                Value::String(prompt_template_id),
            );
            m.insert("prompt_hash".to_string(), Value::String(prompt_hash));
            m.insert("allowed_paths".to_string(), Value::String(allowed_paths));
            m.insert(
                "forbidden_paths".to_string(),
                Value::String(forbidden_paths),
            );
            m.insert("commands".to_string(), Value::String(commands));
            m.insert(
                "acceptance_checks".to_string(),
                Value::String(acceptance_checks),
            );
            m.insert(
                "required_evidence".to_string(),
                Value::String(required_evidence),
            );
            m.insert("handoff_to".to_string(), Value::String(handoff_to));
            m.insert("independence".to_string(), Value::String(independence));
            m.insert(
                "revision".to_string(),
                Value::Number(serde_json::Number::from(revision)),
            );
            m.insert("created_by".to_string(), Value::String(created_by));
            m
        },
    ))
}

/// P0-L R1：claim 时校验 `contract_claim` 与当前 Role Contract 的三项匹配
///（skill_id/skill_version/prompt_hash）。worker-first 与 legacy 路径共用，
/// 保证两条路径的合同校验语义完全一致（任一不符即 fail-closed）。
fn verify_contract_claim_match(
    task_id: &str,
    role: &str,
    contract: &Map<String, Value>,
    params: &Value,
) -> Result<(), DaemonRpcError> {
    let claim = params.get("contract_claim").and_then(|v| v.as_object());
    let claim_field = |name: &str| -> String {
        claim
            .and_then(|c| c.get(name))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let cfield = |name: &str| -> String {
        contract
            .get(name)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    if !cfield("skill_id").is_empty() && claim_field("skill_id") != cfield("skill_id") {
        return Err(DaemonRpcError::new(
            "E_CONTRACT_SKILL_MISMATCH",
            format!(
                "任务 {} 的 {} 角色合同 skill_id 不符（期望 {}）",
                task_id,
                role,
                cfield("skill_id")
            ),
        ));
    }
    if !cfield("skill_version").is_empty()
        && claim_field("skill_version") != cfield("skill_version")
    {
        return Err(DaemonRpcError::new(
            "E_CONTRACT_VERSION_MISMATCH",
            format!("任务 {} 的 {} 角色合同 skill_version 不符", task_id, role),
        ));
    }
    if !cfield("prompt_hash").is_empty() && claim_field("prompt_hash") != cfield("prompt_hash") {
        return Err(DaemonRpcError::new(
            "E_CONTRACT_PROMPT_MISMATCH",
            format!("任务 {} 的 {} 角色合同 prompt_hash 不符", task_id, role),
        ));
    }
    Ok(())
}

/// 将 role_contracts 查询行映射为 JSON 对象（用于 contract_get / Envelope）。
/// 列顺序与 handle_task_contract_get 的 SELECT 一致。
fn contract_row_to_map(r: &rusqlite::Row<'_>) -> rusqlite::Result<Map<String, Value>> {
    let mut m = Map::new();
    m.insert("role".to_string(), Value::String(r.get(0)?));
    m.insert("skill_id".to_string(), Value::String(r.get(1)?));
    m.insert("skill_version".to_string(), Value::String(r.get(2)?));
    m.insert("prompt_template_id".to_string(), Value::String(r.get(3)?));
    m.insert("prompt_hash".to_string(), Value::String(r.get(4)?));
    m.insert("allowed_paths".to_string(), Value::String(r.get(5)?));
    m.insert("forbidden_paths".to_string(), Value::String(r.get(6)?));
    m.insert("commands".to_string(), Value::String(r.get(7)?));
    m.insert("acceptance_checks".to_string(), Value::String(r.get(8)?));
    m.insert("required_evidence".to_string(), Value::String(r.get(9)?));
    m.insert("handoff_to".to_string(), Value::String(r.get(10)?));
    m.insert("independence".to_string(), Value::String(r.get(11)?));
    m.insert(
        "revision".to_string(),
        Value::Number(serde_json::Number::from(r.get::<_, i64>(12)?)),
    );
    m.insert("contract_id".to_string(), Value::String(r.get(13)?));
    m.insert("created_by".to_string(), Value::String(r.get(14)?));
    Ok(m)
}

/// v62（设计 §2.1）：步骤整数字段读取（max_reworks/max_attempts），
/// 缺省/空值回落默认值，与 Python `int(step.get(name, default) or default)` 对齐。
fn step_int_field(step: &Map<String, Value>, name: &str, default: i64) -> i64 {
    let Some(value) = step.get(name) else {
        return default;
    };
    if let Some(n) = value.as_i64() {
        return n;
    }
    if let Some(text) = value.as_str() {
        if let Ok(n) = text.parse::<i64>() {
            return n;
        }
    }
    default
}

/// 在调用方已有事务中持久化任务步骤。
///
/// `task.create` 和 `task.split` 都必须使用这条路径，避免 daemon RPC
/// 创建出没有步骤记录的“空任务”。任何一步定义非法或写入失败都会让
/// 外层事务回滚，不能留下只有任务没有步骤的半完成状态。
fn insert_task_steps(
    tx: &Transaction<'_>,
    task_id: &str,
    steps: &[Value],
    ts: f64,
) -> Result<(), DaemonRpcError> {
    const NODE_TYPES: [&str; 4] = ["agent", "script", "manual_gate", "sub_flow"];
    for (step_index, raw_step) in steps.iter().enumerate() {
        let step = raw_step
            .as_object()
            .ok_or_else(|| DaemonRpcError::invalid_params("steps 的每一项必须是 JSON object"))?;
        let step_id = generate_step_id();
        // v62（设计 §2.1）：node_type 入口校验（与 Python task_create 同语义，
        // 非法值拒绝写入；旧行默认 agent，行为与现状完全一致）。
        let node_type = step_field(step, "node_type");
        let node_type = if node_type.is_empty() { "agent" } else { node_type.as_str() };
        if !NODE_TYPES.contains(&node_type) {
            return Err(DaemonRpcError::invalid_params(format!(
                "非法 node_type={:?}（允许值: {:?}）",
                node_type, NODE_TYPES
            )));
        }
        tx.execute(
            "INSERT INTO task_steps
             (id, task_id, step_index, action, target_file, target_symbol,
              check_items, status, result, created_at, completed_at,
              node_type, gate_prompt, sub_task_id, reject_to_step_id,
              max_reworks, max_attempts, retry_strategy)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', '', ?8, NULL,
                     ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                step_id,
                task_id,
                step_index as i64,
                step_field(step, "action"),
                step_field(step, "target_file"),
                step_field(step, "target_symbol"),
                step_field(step, "check_items"),
                ts,
                node_type,
                step_field(step, "gate_prompt"),
                step_field(step, "sub_task_id"),
                step_field(step, "reject_to_step_id"),
                step_int_field(step, "max_reworks", 0),
                step_int_field(step, "max_attempts", 1),
                step_field(step, "retry_strategy"),
            ],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("task_step 写入失败: {}", e)))?;
    }
    Ok(())
}

/// 解析 Markdown 计划文本为子任务定义（与 CLI `_parse_plan_to_subtasks` 语义一致）
///
/// 格式约定：
/// - `## 标题` = 子任务标题
/// - 标题下的普通行 = 子任务描述
/// - `- / * / +` 列表项 = 步骤，支持 `action @ target_file`、`action: target_file`
///   或纯 `action` 三种写法（与 insert_task_steps 的字段结构对齐）
/// - ``` / ~~~ 围栏内的行按代码块跳过，不作为描述或步骤
///
/// 返回: Vec<(title, description, steps)>，steps 为 JSON object 数组
fn parse_subtasks_from_plan_text(
    plan_text: &str,
) -> Vec<(String, String, Vec<Map<String, Value>>)> {
    let mut items: Vec<(String, String, Vec<Map<String, Value>>)> = Vec::new();
    let mut in_code_block = false;

    for line in plan_text.lines() {
        let trimmed = line.trim();

        // 代码块围栏检测
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code_block = !in_code_block;
            continue;
        }
        if in_code_block {
            continue;
        }

        // 二级标题 = 新子任务
        if trimmed.starts_with("## ") {
            let title = trimmed[3..].trim().trim_end_matches('#').trim().to_string();
            if !title.is_empty() {
                items.push((title, String::new(), Vec::new()));
            }
            continue;
        }

        // 列表项 = 步骤（仅当已有子任务时归入当前子任务）
        let list_body = if trimmed.starts_with("- ") {
            Some(&trimmed[2..])
        } else if trimmed.starts_with("* ") {
            Some(&trimmed[2..])
        } else if trimmed.starts_with("+ ") {
            Some(&trimmed[2..])
        } else {
            None
        };
        if let Some(content) = list_body {
            let content = content.trim();
            if !content.is_empty() {
                if let Some(cur) = items.last_mut() {
                    // 解析 "action @ target_file" / "action: target_file" / 纯 action
                    let mut step = Map::new();
                    let (action, target_file) = if let Some(pos) = content.find('@') {
                        (
                            content[..pos].trim().to_string(),
                            content[pos + 1..].trim().to_string(),
                        )
                    } else if let Some(pos) = content.find(':') {
                        (
                            content[..pos].trim().to_string(),
                            content[pos + 1..].trim().to_string(),
                        )
                    } else {
                        (content.to_string(), String::new())
                    };
                    step.insert("action".to_string(), Value::String(action));
                    step.insert("target_file".to_string(), Value::String(target_file));
                    step.insert("target_symbol".to_string(), Value::String(String::new()));
                    step.insert("check_items".to_string(), Value::String(String::new()));
                    cur.2.push(step);
                }
            }
            continue;
        }

        // 其余以 # 开头的标题行跳过（H1/H3/H4...），普通行归入当前子任务描述
        if trimmed.starts_with('#') {
            continue;
        }
        if !trimmed.is_empty() {
            if let Some(cur) = items.last_mut() {
                if !cur.1.is_empty() {
                    cur.1.push('\n');
                }
                cur.1.push_str(trimmed);
            }
        }
    }

    if items.is_empty() {
        items.push(("Task Execution Step".to_string(), String::new(), Vec::new()));
    }
    items
}

// ============================================
// TaskCollabStore
// ============================================

/// 为既有 v60 任务库补齐 task.report 的 provenance 列。
///
/// `migrate_connection` 对已达当前版本的数据库会短路返回；因此 TaskCollabStore
/// 必须在官方迁移返回后再次做幂等列检查，避免旧库在 report 时才暴露缺列。
/// 这里只追加缺失列，不修改历史事件内容。
fn ensure_task_event_report_provenance_compat(conn: &Connection) -> Result<(), DaemonRpcError> {
    let exists: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='task_events'",
            [],
            |row| row.get::<_, i64>(0).map(|value| value > 0),
        )
        .map_err(|error| {
            DaemonRpcError::internal_error(format!("检查 task_events 表失败: {error}"))
        })?;
    if !exists {
        return Ok(());
    }

    let existing: Vec<String> = {
        let mut statement = conn
            .prepare("PRAGMA table_info(task_events)")
            .map_err(|error| {
                DaemonRpcError::internal_error(format!("读取 task_events 列失败: {error}"))
            })?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|error| {
                DaemonRpcError::internal_error(format!("读取 task_events 列失败: {error}"))
            })?;
        let mut columns = Vec::new();
        for row in rows {
            columns.push(row.map_err(|error| {
                DaemonRpcError::internal_error(format!("读取 task_events 列失败: {error}"))
            })?);
        }
        columns
    };

    for (column, definition) in [
        ("request_id", "TEXT DEFAULT ''"),
        ("step_id", "TEXT DEFAULT ''"),
    ] {
        if !existing.iter().any(|name| name == column) {
            conn.execute_batch(&format!(
                "ALTER TABLE task_events ADD COLUMN {column} {definition}"
            ))
            .map_err(|error| {
                DaemonRpcError::internal_error(format!("补齐 task_events.{column} 失败: {error}"))
            })?;
        }
    }
    Ok(())
}

/// 收集任务及其所有后代，不读取客户端侧 workspace 状态。
fn reconciliation_task_ids(
    conn: &Connection,
    root_task_id: &str,
) -> Result<Vec<String>, DaemonRpcError> {
    let mut stmt = conn
        .prepare(
            "WITH RECURSIVE task_tree(id) AS (
                 SELECT id FROM tasks WHERE id = ?1
                 UNION ALL
                 SELECT t.id FROM tasks t JOIN task_tree p ON t.parent_id = p.id
             )
             SELECT id FROM task_tree ORDER BY id ASC",
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("读取 reconciliation task tree 失败: {e}"))
        })?;
    let rows = stmt
        .query_map(params![root_task_id], |row| row.get::<_, String>(0))
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("映射 reconciliation task tree 失败: {e}"))
        })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| {
        DaemonRpcError::internal_error(format!("收集 reconciliation task tree 失败: {e}"))
    })
}

/// 读取用于授权清洗目标的不可变 binding。
fn reconciliation_binding(
    conn: &Connection,
    task_id: &str,
) -> Result<Option<(i64, String)>, DaemonRpcError> {
    conn.query_row(
        "SELECT b.workspace_id, c.workspace_instance_id
         FROM task_workspace_bindings b
         JOIN workspace_authority_captures c
           ON c.workspace_capture_id = b.workspace_capture_id
         WHERE b.task_id = ?1
         ORDER BY c.capture_revision DESC LIMIT 1",
        params![task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(|e| DaemonRpcError::internal_error(format!("读取 reconciliation binding 失败: {e}")))
}

/// 只选择可由事实确定的修复对象：处于 review 且含非终态步骤的任务。
fn reconciliation_candidates(
    conn: &Connection,
    task_ids: &[String],
    requested_instance: &str,
) -> Result<Vec<Value>, DaemonRpcError> {
    let mut candidates = Vec::new();
    for task_id in task_ids {
        let status: String = conn
            .query_row(
                "SELECT status FROM tasks WHERE id = ?1",
                params![task_id],
                |row| row.get(0),
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("读取 reconciliation task status 失败: {e}"))
            })?;
        if status != "review" {
            continue;
        }
        let (pending, in_progress): (i64, i64) = conn
            .query_row(
                "SELECT
                    COALESCE(SUM(CASE WHEN status = 'pending' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN status = 'in_progress' THEN 1 ELSE 0 END), 0)
                 FROM task_steps WHERE task_id = ?1",
                params![task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("读取 reconciliation step status 失败: {e}"))
            })?;
        let unresolved_failed = unresolved_failed_step_ids(conn, task_id)?;
        if pending == 0 && in_progress == 0 && unresolved_failed.is_empty() {
            continue;
        }
        let (eligible, workspace_id, blocked_reason) = match reconciliation_binding(conn, task_id)?
        {
            None => (
                false,
                None,
                Some(
                    "E_WORKSPACE_AUTHORITY_UNAVAILABLE: task 缺少不可变 workspace binding/capture"
                        .to_string(),
                ),
            ),
            Some((workspace_id, instance)) if instance != requested_instance => (
                false,
                Some(workspace_id),
                Some(format!(
                    "E_WORKSPACE_AUTHORITY_MISMATCH: binding instance={} request={}",
                    instance, requested_instance
                )),
            ),
            Some((workspace_id, _)) => (true, Some(workspace_id), None),
        };
        let reason = if !unresolved_failed.is_empty() {
            format!(
                "review 包含未解决 failed step: {}",
                unresolved_failed.join(",")
            )
        } else {
            format!(
                "review 包含 pending={} in_progress={} 的非终态 step",
                pending, in_progress
            )
        };
        candidates.push(json!({
            "task_id": task_id,
            "from_status": "review",
            "to_status": "in_progress",
            "pending_steps": pending,
            "in_progress_steps": in_progress,
            "unresolved_failed_step_ids": unresolved_failed,
            "reason": reason,
            "eligible": eligible,
            "workspace_id": workspace_id,
            "blocked_reason": blocked_reason,
        }));
    }
    Ok(candidates)
}

fn reconciliation_skip(task_id: &str, code: &str, reason: &str) -> Value {
    json!({"task_id": task_id, "code": code, "reason": reason})
}

fn reconciliation_response(
    root_task_id: &str,
    workspace_instance_id: &str,
    applied: bool,
    planned: Vec<Value>,
    applied_items: Vec<Value>,
    skipped: Vec<Value>,
) -> Value {
    json!({
        "task_id": root_task_id,
        "workspace_instance_id": workspace_instance_id,
        "applied": applied,
        "planned_count": planned.len(),
        "applied_count": applied_items.len(),
        "skipped_count": skipped.len(),
        "planned": planned,
        "applied_items": applied_items,
        "skipped": skipped,
    })
}

/// 重放持久化操作结果，不能把已保存的错误转成成功。
fn replay_reconciliation_result(value: Value) -> Result<Value, DaemonRpcError> {
    if let Some(error) = value.get("error") {
        return Err(DaemonRpcError::new(
            error
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("E_RECONCILE_REPLAY"),
            error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("replayed rejected task.reconcile"),
        ));
    }
    Ok(value)
}

impl TaskCollabStore {
    /// 在 task-DB 连接上执行回调（供 task_loop 公共路由写路径使用）。
    ///
    /// 锁序约束：调用方必须先持有 `CapabilityMutationGate`（gate → task-DB
    /// transaction，见 cw-role-handoff-task-loop.md §4.3）。锁由连接 mutex 串行化。
    pub(crate) fn with_conn<R>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<R, DaemonRpcError>,
    ) -> Result<R, DaemonRpcError> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| DaemonRpcError::internal_error("task collab store 连接锁 poisoned"))?;
        f(&mut guard)
    }

    /// 跨 registry↔task-DB 统一权威解析（供 `workspace.status` / `workspace.list`）。
    /// registry 以只读方式打开，避免与在线 registry writer 争用写锁。
    ///
    /// F-DAEMON-01 修复：registry 路径必须复用启动期注入的 `self.registry_db_path`，
    /// **不得在请求时从 env 重新解析**。旧实现在请求时读 `CW_DAEMON_REGISTRY_DB`，
    /// env 未设时兜底 `default_registry_db_path()`（硬编码 `/var/lib/callwarden/registry.db`，
    /// Windows 即 `C:\var\lib\callwarden` = 生产 registry），与 daemon 启动期 `--registry`
    /// 完全无关——以 `--registry <隔离路径>` 启动的 daemon 其 `workspace.status` 仍读生产库。
    /// 范式同 `task_collab_lifecycle.rs` 的 snapshot authority 解析。
    pub fn unified_workspace_authority(
        &self,
        key: &str,
        owner_uid: Option<u32>,
    ) -> Result<Option<UnifiedAuthority>, DaemonRpcError> {
        #[cfg(test)]
        let registry_path = match &self.registry_db_path_for_tests {
            Some(path) => path.clone(),
            // 历史单元 fixture 不启动 registry；保持与生产权威隔离，绝不回落到
            // env/硬编码默认（那会读到生产 registry）。
            None => return Ok(None),
        };
        #[cfg(not(test))]
        let registry_path = self.registry_db_path.clone();
        let registry = WorkspaceRegistry::open_readonly(registry_path.to_str().unwrap_or_default())
            .map_err(|e| DaemonRpcError::new("E_REGISTRY_UNAVAILABLE", format!("registry 只读打开失败: {e}")))?;
        let guard = self
            .conn
            .lock()
            .map_err(|_| DaemonRpcError::internal_error("task collab store 连接锁 poisoned"))?;
        let auth = resolve_status_authority(&guard, &registry, key)?;
        // IDOR 修复（2026-10-13）：live `workspace.status` 路径此前完全跳过 owner
        // 校验（基础实现 `owned_workspace*` 有校验，但被 live handler 遮蔽），
        // 导致 Linux 多用户 UDS 下任一组员可读取其他用户 workspace 的宿主机路径。
        // 此处按基础实现同款语义补 owner ACL：registry 行存在且 owner 不匹配 →
        // workspace_forbidden。registry 行不存在（仅 task-DB capture）时无宿主路径
        // 泄露，保持返回。
        if let (Some(want), Some(got)) = (owner_uid, auth.as_ref().and_then(|a| a.registry_owner_uid)) {
            if got != want as i64 {
                return Err(DaemonRpcError::workspace_forbidden(
                    "workspace 不属于当前 UID",
                ));
            }
        }
        Ok(auth)
    }

    /// IDOR 防护（TP-11I）：`task.create` 的 registry owner ACL。
    ///
    /// 与 [`Self::unified_workspace_authority`]（workspace.status / workspace.list
    /// 面，2026-10-13 IDOR 修复）同款语义：
    /// - registry 行存在且 `owner_uid` 与 peer 不一致 → `workspace_forbidden`
    ///   fail-closed。此前 `task.create` 完全不看 registry owner（
    ///   `resolve_create_authority` 只校验 task-DB captures/workspaces 行），
    ///   多用户 UDS 下可在他人的 workspace 上建任务（TP-11I I5 观察项）。
    /// - registry 行不存在（仅 task-DB capture）时无宿主路径泄露，保持放行
    ///   ——capture 链本身即权威，与 status 面裁决一致。
    ///
    /// 只读打开 registry、不持写锁；由调用方在领域写事务**之外**调用，
    /// 避免与 daemon writer 竞争。
    ///
    /// mTLS 双轨语义（安全取证 #2 固化）：HTTPS 通道无 OS peer cred，`peer_uid`
    /// 由 `http_server::synthetic_local_owner_peer` 合成为 daemon 宿主身份——
    /// 本比对在 mTLS loopback 下恒以「daemon 宿主用户」为主体（所有 principal
    /// 客户端互通，同宿主协作语义）；registry 行 owner 为其他 OS 用户时仍
    /// fail-closed（`workspace_forbidden`）。principal 身份仅在授权面
    /// （workspace grant）生效，不参与本比对。
    pub fn verify_registry_owner_for_create(
        &self,
        peer_uid: u32,
        workspace_instance_id: &str,
    ) -> Result<(), DaemonRpcError> {
        #[cfg(test)]
        let registry_path = match &self.registry_db_path_for_tests {
            Some(path) => path.clone(),
            // 历史单元 fixture 不启动 registry；保持与既有测试兼容，
            // 不放行也不拒绝（无 registry 即无 owner 可校验）。
            None => return Ok(()),
        };
        #[cfg(not(test))]
        let registry_path = self.registry_db_path.clone();
        let registry = WorkspaceRegistry::open_readonly(registry_path.to_str().unwrap_or_default())
            .map_err(|e| DaemonRpcError::new(
                "E_REGISTRY_UNAVAILABLE",
                format!("registry 只读打开失败: {e}"),
            ))?;
        if let Ok(Some(row)) = registry.get_workspace_status(workspace_instance_id) {
            let owner = row.get("owner_uid").and_then(|v| v.as_i64()).unwrap_or(-1);
            if owner != peer_uid as i64 {
                return Err(DaemonRpcError::workspace_forbidden(
                    "workspace 不属于当前 UID",
                ));
            }
        }
        Ok(())
    }

    /// task-scoped registry owner ACL（Linux 多用户 / 多 workspace fail-closed）。
    ///
    /// `task.create` 只校验「请求 instance」，无法阻止已存在的任务卡被其他 UID
    /// 通过 `task.claim/report/close` 等入口拿走。本函数以任务自身的不可变
    /// workspace binding 为入口，复用与 create 相同的 registry 只读 owner 比对：
    /// - 无 binding / binding 无 capture / capture 无 instance → 放行。legacy 卡
    ///   未进入 canonical 权威，keeper 无从校验，保持既有只读语义；
    /// - registry 行存在且 `owner_uid` 与 peer 不一致 → `workspace_forbidden`
    ///   fail-closed；
    /// - registry 无该 instance 行 → 放行（无宿主路径可泄露，与 status 面一致）。
    ///
    /// mTLS 双轨语义（安全取证 #2 固化）：HTTPS 通道下 `peer_uid` 为
    /// `http_server::synthetic_local_owner_peer` 合成的 daemon 宿主身份，
    /// 本比对恒以「daemon 宿主用户」为主体——所有 principal 客户端互通
    /// （同宿主协作语义）；owner 为其他 OS 用户的 registry 行仍 fail-closed。
    /// principal 身份仅在授权面（workspace grant）生效，不参与本比对。
    pub fn verify_registry_owner_for_task(
        &self,
        peer_uid: u32,
        task_id: &str,
    ) -> Result<(), DaemonRpcError> {
        self.verify_task_binding_owner(peer_uid, task_id, false)
    }

    /// 严格模式：legacy 无 binding 任务在 **Protected_Mutation** 入口 fail-closed，
    /// 要求先走 `task.attest_legacy_workspace_binding` 完成 authority attestation。
    ///
    /// 只读面继续使用 [`Self::verify_registry_owner_for_task`]，避免历史卡不可读。
    pub fn verify_registry_owner_for_task_strict(
        &self,
        peer_uid: u32,
        task_id: &str,
    ) -> Result<(), DaemonRpcError> {
        self.verify_task_binding_owner(peer_uid, task_id, true)
    }

    /// 任务 canonical workspace binding 的 workspace_instance_id（无 binding 为 None）。
    ///
    /// S3 review F2：`write.grant` 用它校验「task 所属 workspace == 请求 workspace」，
    /// 防止跨 workspace 拿他人任务签发写 grant。
    pub fn task_workspace_instance_id(
        &self,
        task_id: &str,
    ) -> Result<Option<String>, DaemonRpcError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| DaemonRpcError::internal_error("task collab store 连接锁 poisoned"))?;
        conn.query_row(
            "SELECT c.workspace_instance_id
               FROM task_workspace_bindings b
               JOIN workspace_authority_captures c
                 ON c.workspace_capture_id = b.workspace_capture_id
              WHERE b.task_id = ?1
              LIMIT 1",
            params![task_id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("task workspace binding 查询失败: {e}"))
        })
    }

    fn verify_task_binding_owner(
        &self,
        peer_uid: u32,
        task_id: &str,
        require_binding: bool,
    ) -> Result<(), DaemonRpcError> {
        let instance: Option<String> = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| DaemonRpcError::internal_error("task collab store 连接锁 poisoned"))?;
            conn.query_row(
                "SELECT c.workspace_instance_id
                   FROM task_workspace_bindings b
                   JOIN workspace_authority_captures c
                     ON c.workspace_capture_id = b.workspace_capture_id
                  WHERE b.task_id = ?1
                  LIMIT 1",
                params![task_id],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("task owner binding 查询失败: {e}"))
            })?
        };
        match instance {
            Some(instance) if !instance.trim().is_empty() => {
                self.verify_registry_owner_for_instance(peer_uid, &instance)
            }
            _ if require_binding => Err(DaemonRpcError::new(
                "E_TASK_BINDING_ATTESTATION_REQUIRED",
                format!(
                    "任务 {task_id} 无 canonical workspace binding；\
                     请先执行 cw task attest-legacy-workspace-binding 完成 authority attestation"
                ),
            )),
            _ => Ok(()),
        }
    }

    /// workspace 级 registry owner ACL（`task.list` 等以 task-DB `workspaces.id`
    /// 定位的只读面）。取该 workspace 最新一条 capture 的 instance 再比对 registry
    /// owner；无 capture / 空 instance / 无 registry 行时放行（与 task 级语义一致）。
    pub fn verify_registry_owner_for_workspace_id(
        &self,
        peer_uid: u32,
        workspace_id: i64,
    ) -> Result<(), DaemonRpcError> {
        let instance: Option<String> = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| DaemonRpcError::internal_error("task collab store 连接锁 poisoned"))?;
            conn.query_row(
                "SELECT workspace_instance_id FROM workspace_authority_captures
                  WHERE workspace_id = ?1
                  ORDER BY capture_revision DESC, rowid DESC LIMIT 1",
                params![workspace_id],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("workspace owner capture 查询失败: {e}"))
            })?
        };
        match instance {
            Some(instance) if !instance.trim().is_empty() => {
                self.verify_registry_owner_for_instance(peer_uid, &instance)
            }
            _ => Ok(()),
        }
    }

    /// registry 只读 owner 比对（task-scoped 面共用；与
    /// [`Self::verify_registry_owner_for_create`] 同款路径注入与裁决语义）。
    fn verify_registry_owner_for_instance(
        &self,
        peer_uid: u32,
        workspace_instance_id: &str,
    ) -> Result<(), DaemonRpcError> {
        #[cfg(test)]
        let registry_path = match &self.registry_db_path_for_tests {
            Some(path) => path.clone(),
            // 历史单元 fixture 不启动 registry：无 owner 可校验，保持放行。
            None => return Ok(()),
        };
        #[cfg(not(test))]
        let registry_path = self.registry_db_path.clone();
        let registry = WorkspaceRegistry::open_readonly(registry_path.to_str().unwrap_or_default())
            .map_err(|e| {
                DaemonRpcError::new(
                    "E_REGISTRY_UNAVAILABLE",
                    format!("registry 只读打开失败: {e}"),
                )
            })?;
        if let Ok(Some(row)) = registry.get_workspace_status(workspace_instance_id) {
            let owner = row.get("owner_uid").and_then(|v| v.as_i64()).unwrap_or(-1);
            if owner != peer_uid as i64 {
                return Err(DaemonRpcError::workspace_forbidden(
                    "workspace 不属于当前 UID",
                ));
            }
        }
        Ok(())
    }

    /// 有界证明：某 workspace 的 legacy-only capture 链是否可再认证到请求的
    /// canonical instance（供 `task.create` 的 legacy→canonical 迁移使用）。
    ///
    /// 全部条件成立才返回 `true`（任一不成立返回 `false`，调用方照旧 fail-closed）：
    /// 1. 请求 instance 不是 legacy `ws-<digits>` 形态；
    /// 2. 该 workspace 现有 capture 链**全部**是 legacy 形态（空链不适用，首个
    ///    capture 走正常路径）；
    /// 3. task-DB `workspaces.id` 存在且可读 root_path；
    /// 4. daemon registry 中存在该 instance 的 active 行，owner 与 peer 一致；
    /// 5. registry 行的 `host_real_root`（缺失时退回 `client_view_root`）与
    ///    task-DB root_path 经同一归一化后逐字节相等——证明同一 owner + 同一物理根，
    ///    跨项目/跨根一律不成立。
    ///
    /// registry 以只读方式打开（与 `verify_registry_owner_for_create` 同款路径注入，
    /// 禁止请求时 env 重解析/硬编码兜底）。
    fn verify_canonical_adoption(
        &self,
        peer_uid: u32,
        conn: &Connection,
        workspace_id: i64,
        requested_instance: &str,
    ) -> Result<bool, DaemonRpcError> {
        if requested_instance.trim().is_empty()
            || is_legacy_synthesized_instance(requested_instance)
        {
            return Ok(false);
        }
        if !legacy_chain_only(conn, workspace_id)? {
            return Ok(false);
        }
        let root_path: Option<String> = conn
            .query_row(
                "SELECT root_path FROM workspaces WHERE id = ?1",
                params![workspace_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("adoption workspace 行读取失败: {e}"))
            })?;
        let Some(root_path) = root_path else {
            return Ok(false);
        };

        #[cfg(test)]
        let registry_path = match &self.registry_db_path_for_tests {
            Some(path) => path.clone(),
            // 无测试 registry 时不做 adoption（保持既有 fixture 语义）。
            None => return Ok(false),
        };
        #[cfg(not(test))]
        let registry_path = self.registry_db_path.clone();
        let registry = WorkspaceRegistry::open_readonly(registry_path.to_str().unwrap_or_default())
            .map_err(|e| {
                DaemonRpcError::new(
                    "E_REGISTRY_UNAVAILABLE",
                    format!("registry 只读打开失败: {e}"),
                )
            })?;
        let Some(row) = registry.get_workspace_status(requested_instance).map_err(|e| {
            DaemonRpcError::internal_error(format!("adoption registry 行读取失败: {e}"))
        })?
        else {
            return Ok(false);
        };
        let status = row.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let owner = row.get("owner_uid").and_then(|v| v.as_i64()).unwrap_or(-1);
        if status != "active" || owner != peer_uid as i64 {
            return Ok(false);
        }
        let reg_root = row
            .get("host_real_root")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| row.get("client_view_root").and_then(|v| v.as_str()))
            .unwrap_or("");
        if reg_root.is_empty()
            || normalize_identity_root(reg_root) != normalize_identity_root(&root_path)
        {
            return Ok(false);
        }
        Ok(true)
    }


    /// F-DAEMON-01 修复：同 `unified_workspace_authority()`——registry 路径复用启动期
    /// 注入的 `self.registry_db_path`，禁止请求时 env 重解析 + 硬编码兜底。
    ///
    /// IDOR 修复（2026-10-13）：`owner_uid = Some(uid)` 时按 owner 过滤——registry
    /// 行直接走 `list_workspaces(Some(uid))`，task-DB captures 仅保留该 owner 的
    /// registry 行对应的 capture（fail-closed：无 registry 对应的孤儿 capture 排除）。
    /// `None` 保持旧行为（admin/内部列举），供需要全量的场景。
    pub fn list_unified_workspaces(
        &self,
        owner_uid: Option<u32>,
    ) -> Result<Vec<serde_json::Value>, DaemonRpcError> {
        #[cfg(test)]
        let registry_path = match &self.registry_db_path_for_tests {
            Some(path) => path.clone(),
            // 历史单元 fixture 不启动 registry；空列表而非回落生产库。
            None => return Ok(Vec::new()),
        };
        #[cfg(not(test))]
        let registry_path = self.registry_db_path.clone();
        let registry = WorkspaceRegistry::open_readonly(registry_path.to_str().unwrap_or_default())
            .map_err(|e| DaemonRpcError::new("E_REGISTRY_UNAVAILABLE", format!("registry 只读打开失败: {e}")))?;
        let reg_list = registry
            .list_workspaces(owner_uid)
            .map_err(|e| DaemonRpcError::internal_error(format!("registry list 失败: {e}")))?;

        let guard = self
            .conn
            .lock()
            .map_err(|_| DaemonRpcError::internal_error("task collab store 连接锁 poisoned"))?;
        let mut stmt = guard
            .prepare(
                "SELECT DISTINCT workspace_id, workspace_instance_id \
                 FROM workspace_authority_captures ORDER BY workspace_id, workspace_instance_id",
            )
            .map_err(|e| DaemonRpcError::internal_error(format!("task-DB capture 列举失败: {e}")))?;
        let task_rows: Vec<(i64, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| DaemonRpcError::internal_error(format!("task-DB capture 映射失败: {e}")))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| DaemonRpcError::internal_error(format!("task-DB capture 收集失败: {e}")))?;

        // owner 过滤时：仅保留该 owner 的 registry 行对应的 task-DB capture
        // （按 instance 与数字 id 双向匹配；孤儿 capture 排除）
        let allowed: std::collections::HashSet<(Option<i64>, Option<String>)> = if owner_uid.is_some() {
            reg_list
                .iter()
                .map(|r| {
                    (
                        r.get("workspace_id").and_then(|v| v.as_i64()),
                        r.get("workspace_instance_id")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                    )
                })
                .collect()
        } else {
            std::collections::HashSet::new()
        };

        let mut out: Vec<serde_json::Value> = Vec::new();
        for reg in &reg_list {
            let mut e = reg.clone();
            e["authority_source"] = serde_json::json!("registry");
            out.push(e);
        }
        for (tid, tinst) in task_rows {
            if owner_uid.is_some()
                && !allowed.contains(&(Some(tid), None))
                && !allowed.contains(&(None, Some(tinst.clone())))
            {
                continue;
            }
            out.push(serde_json::json!({
                "workspace_id": tid,
                "workspace_instance_id": tinst,
                "authority_source": "task_db_capture",
            }));
        }
        Ok(out)
    }

    /// CR7（2026-09-09）：查询绑定在给定归一化 root hash 上的权威 instance id。
    ///
    /// `workspace_authority_captures.host_real_root_hash = sha256(normalize_identity_root(host_real_root))`
    /// （全量 64 hex）。返回按 capture 数降序的 instance id 列表，供
    /// `workspace.register` 自愈选行：同 root 的历史分裂行中，task-DB 有
    /// 权威 capture 的行优先复用，保证图谱/快照/任务绑定面连续。
    pub fn captured_instance_ids_for_root_hash(
        &self,
        root_hash: &str,
    ) -> Result<Vec<String>, DaemonRpcError> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| DaemonRpcError::internal_error("task collab store 连接锁 poisoned"))?;
        let mut stmt = guard
            .prepare(
                "SELECT workspace_instance_id, COUNT(*) AS n \
                 FROM workspace_authority_captures \
                 WHERE host_real_root_hash = ?1 \
                 GROUP BY workspace_instance_id ORDER BY n DESC",
            )
            .map_err(|e| DaemonRpcError::internal_error(format!("capture 查询失败: {e}")))?;
        let rows: Vec<String> = stmt
            .query_map(params![root_hash], |r| r.get(0))
            .map_err(|e| DaemonRpcError::internal_error(format!("capture 映射失败: {e}")))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| DaemonRpcError::internal_error(format!("capture 收集失败: {e}")))?;
        Ok(rows)
    }

    pub fn new<P: AsRef<Path>>(db_path: P) -> Result<Self, DaemonRpcError> {
        let conn = Connection::open(&db_path).map_err(|e| {
            DaemonRpcError::internal_error(format!(
                "无法打开 Task DB {}: {}",
                db_path.as_ref().display(),
                e
            ))
        })?;

        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000;")
            .ok();

        Self::migrate_and_verify(&conn)?;
        // P0-H（T-1787277487109-758e56d0）：supersede 表已入 canonical v59 schema，
        // 此处仅做列级 fail-closed 校验（不再以启动期 DDL 创建/掩盖迁移）。
        validate_supersede_schema(&conn)?;
        // T-1788346430756-8c900ec0：workspace authority reconciliation 表（append-only）。
        ensure_reconciliation_table(&conn)?;

        let max_seq: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(monotonic_seq), 0) FROM task_events",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            seq_counter: Arc::new(Mutex::new(max_seq)),
            dedup_cache: Arc::new(Mutex::new(HashMap::new())),
            clock: None,
            registry_db_path: std::env::var("CW_DAEMON_REGISTRY_DB")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(default_registry_db_path),
            #[cfg(test)]
            registry_db_path_for_tests: None,
        })
    }

    /// 注入 daemon 权威时钟（lease 受保护写校验必需）。
    ///
    /// 未注入时钟时，携带 lease 凭证的 apply/close 会 fail-closed：
    /// 返回 `E_LEASE_CLOCK_UNAVAILABLE`，绝不降级为无凭证写（Req 11.9 / 14.30）。
    pub fn with_clock(mut self, clock: Arc<AuthoritativeClock>) -> Self {
        self.clock = Some(clock);
        self
    }

    /// 将启动配置的 registry authority 注入 task governance store。
    ///
    /// `TaskCollabStore` 不能从进程环境重新推导该路径：runtime launcher 可通过
    /// CLI/config 传入 Windows registry，而不会把同一值导出为环境变量。
    pub fn with_registry_db_path(mut self, registry_db_path: impl Into<std::path::PathBuf>) -> Self {
        self.registry_db_path = registry_db_path.into();
        self
    }

    /// 启动期注入的 registry authority 路径（只读访问器）。
    ///
    /// F-DAEMON-01 修复配套：RPC handler 必须经此访问器取路径，**不得**在请求时
    /// 从 env `CW_DAEMON_REGISTRY_DB` 重新解析（env 未设时兜底
    /// `default_registry_db_path()` 硬编码 `/var/lib/callwarden/registry.db`，
    /// 与启动期 `--registry` 无关，会静默读到生产 registry）。
    pub fn registry_db_path(&self) -> &std::path::Path {
        &self.registry_db_path
    }

    /// 为单元测试绑定隔离 registry；生产构建不编译该入口，避免测试 fixture
    /// 改变 daemon 的 workspace authority 来源。
    #[cfg(test)]
    pub(crate) fn with_registry_db_path_for_tests(
        mut self,
        registry_db_path: impl Into<std::path::PathBuf>,
    ) -> Self {
        self.registry_db_path_for_tests = Some(registry_db_path.into());
        self
    }

    pub fn check_dedup(&self, params: &Value) -> Option<Value> {
        if let Some(req_id) = params.get("request_id").and_then(|v| v.as_str()) {
            if !req_id.is_empty() {
                let cache = self.dedup_cache.lock().unwrap();
                if let Some(res) = cache.get(req_id) {
                    let val: Value = res.clone();
                    return Some(val);
                }
            }
        }
        None
    }

    pub fn save_dedup(&self, params: &Value, result: &Value) {
        if let Some(req_id) = params.get("request_id").and_then(|v| v.as_str()) {
            if !req_id.is_empty() {
                let mut cache = self.dedup_cache.lock().unwrap();
                if cache.len() > 1000 {
                    cache.clear();
                }
                cache.insert(req_id.to_string(), result.clone());
            }
        }
    }

    pub fn from_connection(conn: Connection) -> Result<Self, DaemonRpcError> {
        Self::migrate_and_verify(&conn)?;
        // P0-H（T-1787277487109-758e56d0）：supersede 表已入 canonical v59 schema，
        // 此处仅做列级 fail-closed 校验（不再以启动期 DDL 创建/掩盖迁移）。
        validate_supersede_schema(&conn)?;

        let max_seq: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(monotonic_seq), 0) FROM task_events",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            seq_counter: Arc::new(Mutex::new(max_seq)),
            dedup_cache: Arc::new(Mutex::new(HashMap::new())),
            clock: None,
            registry_db_path: std::env::var("CW_DAEMON_REGISTRY_DB")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(default_registry_db_path),
            #[cfg(test)]
            registry_db_path_for_tests: None,
        })
    }

    /// 执行官方 schema migration 并做只读校验（不含任何旁路 DDL）：
    /// 1. `migrate_connection` 事务化迁移到当前 SCHEMA_VERSION（49，权威 db/schema.py），错误传播
    /// 2. 读取实际 schema version 并与编译期常量 `RUST_SCHEMA_VERSION` 比较，不一致即拒绝服务
    /// 3. 只读校验 4 张 Task 权威表存在（不建表、不写库）
    /// 4. 只读校验 daemon 实际读写的列存在（PRAGMA table_info，替代旧旁路 ALTER 的职责）
    fn migrate_and_verify(conn: &Connection) -> Result<(), DaemonRpcError> {
        // 1. 官方事务化迁移：错误必须传播，禁止 `let _ =` 吞错（吞错会掩盖迁移失败继续服务）
        migrate_connection(conn).map_err(|e| {
            DaemonRpcError::internal_error(format!("官方 schema migration 失败: {}", e))
        })?;
        ensure_task_event_report_provenance_compat(conn)?;

        // 2. 读取实际 schema 版本并与编译期常量比较（fail-closed：版本不符拒绝服务）
        let actual = current_schema_version(conn).map_err(|e| {
            DaemonRpcError::internal_error(format!("读取 schema_version 失败: {}", e))
        })?;
        if actual != RUST_SCHEMA_VERSION {
            return Err(DaemonRpcError::internal_error(format!(
                "Task DB schema version 不匹配: 实际 {}, 期望 {}",
                actual, RUST_SCHEMA_VERSION
            )));
        }

        // 3. 只读校验 4 张权威表存在（官方 migration 必须已建齐）
        for table in TASK_COLLAB_TABLES {
            let present: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    params![table],
                    |r| r.get::<_, i64>(0).map(|v| v > 0),
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("校验权威表 {} 失败: {}", table, e))
                })?;
            if !present {
                return Err(DaemonRpcError::internal_error(format!(
                    "Task DB 缺少权威表 {}（官方 migration 未建齐 schema）",
                    table
                )));
            }
        }

        // 4. 只读校验 daemon 实际读写列存在（PRAGMA table_info 只读，无写锁）。
        //    官方 v50 schema 已含全部所需列（含 task_events 的 role/contract_hash/snapshot_id/
        //    evidence_path/evidence_hash 与 task_steps.step_index/completed_at），
        //    此处仅做 fail-closed 校验，防止旧库缺列导致 daemon 查询报 "no such column"。
        for (table, required_cols) in TASK_COLLAB_COLUMNS {
            let mut existing: Vec<String> = Vec::new();
            {
                let mut stmt = conn
                    .prepare(&format!("PRAGMA table_info({})", table))
                    .map_err(|e| {
                        DaemonRpcError::internal_error(format!("读取表 {} 结构失败: {}", table, e))
                    })?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(1)).map_err(|e| {
                    DaemonRpcError::internal_error(format!("读取表 {} 列失败: {}", table, e))
                })?;
                for row in rows {
                    existing.push(row.map_err(|e| {
                        DaemonRpcError::internal_error(format!("读取表 {} 列失败: {}", table, e))
                    })?);
                }
            }
            for col in *required_cols {
                if !existing.iter().any(|c| c == col) {
                    return Err(DaemonRpcError::internal_error(format!(
                        "Task DB 表 {} 缺少列 {}（官方 migration 未补齐 daemon 所需 schema）",
                        table, col
                    )));
                }
            }
        }
        Ok(())
    }

    /// 单调递增事件序号（进程内自增；跨重启以 DB MAX(monotonic_seq) 恢复）。
    pub(crate) fn next_seq(&self) -> i64 {
        let mut seq = self.seq_counter.lock().unwrap();
        *seq += 1;
        *seq
    }

    /// task_events append-only 审计行写入 helper（P0-H：task.supersede 复用）。
    ///
    /// 与 apply/close/claim 的事件写模式一致（task_id/from_status/to_status/
    /// reason_code/reason/actor_identity/agent_session_id/role/monotonic_seq/
    /// authoritative_timestamp），只追加，不改变任何任务字段。返回新事件 id。
    pub(crate) fn append_task_event(
        tx: &Transaction<'_>,
        task_id: &str,
        from_status: &str,
        to_status: &str,
        reason_code: &str,
        reason: &str,
        actor_identity: &str,
        actor_session_id: &str,
        role: &str,
        seq: i64,
        ts: f64,
    ) -> Result<i64, DaemonRpcError> {
        tx.execute(
            "INSERT INTO task_events
             (task_id, from_status, to_status, reason_code, reason, actor_identity,
              agent_session_id, role, monotonic_seq, authoritative_timestamp)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                task_id,
                from_status,
                to_status,
                reason_code,
                reason,
                actor_identity,
                actor_session_id,
                role,
                seq,
                ts
            ],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("追加 task_events 失败: {}", e)))?;
        Ok(tx.last_insert_rowid())
    }

    /// 获取任务当前 claim 的声明者、agent_session_id 与声明角色。
    ///
    /// 只看 claim 生命周期事件，而不是所有 `to_status='in_progress'` 事件。
    /// 这样 `task.claim.recover` 追加 `claim_released` 后，旧 claim 不会继续
    /// 被当成当前 owner；历史 claimed/reported 事件保持不可变。
    fn get_task_claim_details(
        &self,
        conn: &Connection,
        task_id: &str,
    ) -> (Option<String>, Option<String>, Option<String>) {
        let res: Result<(String, String, String, String), _> = conn.query_row(
            "SELECT reason_code, actor_identity, agent_session_id, role FROM task_events
             WHERE task_id = ?1 AND reason_code IN ('claimed', 'claim_recovered', 'claim_released')
             ORDER BY monotonic_seq DESC LIMIT 1",
            params![task_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        );
        match res {
            Ok((reason, actor, session, role)) if reason != "claim_released" => {
                (Some(actor), Some(session), Some(role))
            }
            Err(_) => (None, None, None),
            _ => (None, None, None),
        }
    }

    fn get_task_claim_info(
        &self,
        conn: &Connection,
        task_id: &str,
    ) -> (Option<String>, Option<String>) {
        let (actor, session, _) = self.get_task_claim_details(conn, task_id);
        (actor, session)
    }

    /// Recover an orphaned lease and its durable assignment as one protected
    /// mutation.  This is intentionally task-scoped: the caller must be a
    /// registered Planner or Adjudicator owned by the transport peer, and the
    /// task binding/capture must match exactly.  No lease token, credential, or
    /// fencing value is accepted; the domain decides eligibility from the
    /// authoritative holder registration and heartbeat state.
    pub fn handle_lease_recover(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        const METHOD: &str = "lease.recover";
        const ALLOWED_TARGET_ROLES: &[&str] = &["executor", "reviewer", "adjudicator"];
        const GOVERNANCE_ROLES: &[&str] = &["planner", "adjudicator"];
        const FORBIDDEN_SECRET_FIELDS: &[&str] = &[
            "token",
            "lease_token",
            "credential",
            "role_worker_auth",
            "role_worker_credential",
            "fencing_counter",
        ];

        let object = params.as_object().ok_or_else(|| {
            DaemonRpcError::invalid_params("lease.recover params 必须是 JSON object")
        })?;
        if let Some(field) = FORBIDDEN_SECRET_FIELDS
            .iter()
            .find(|field| object.contains_key(**field))
        {
            return Err(DaemonRpcError::new(
                "E_LEASE_RECOVERY_SECRET_FIELD",
                format!("lease.recover 不接受敏感字段 {field}；使用已注册治理 identity"),
            ));
        }
        let task_id = object
            .get("task_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| DaemonRpcError::invalid_params("lease.recover 缺少 task_id"))?;
        let target_role = object
            .get("role")
            .and_then(Value::as_str)
            .map(str::trim)
            // 归一化后判定（C-24）：使 runtime role（implementer 等）也能通过
            // 白名单校验，与查找侧归一一致后可恢复历史 lease。
            .map(canonical_claim_role)
            .filter(|value| ALLOWED_TARGET_ROLES.contains(value))
            .ok_or_else(|| {
                DaemonRpcError::invalid_params(
                    "lease.recover.role 必须是 executor/reviewer/adjudicator",
                )
            })?;
        let request_id = object
            .get("request_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| DaemonRpcError::invalid_params("lease.recover 缺少 request_id"))?;
        let workspace_instance_id = object
            .get("workspace_instance_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                DaemonRpcError::invalid_params("lease.recover 缺少 workspace_instance_id")
            })?;
        let workspace_id = required_workspace_id_param(params)?;
        let reason = object
            .get("reason")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| DaemonRpcError::invalid_params("lease.recover 缺少非空 reason"))?;
        let identity = parse_action_identity(params)?.ok_or_else(|| {
            DaemonRpcError::new(
                "E_IDENTITY_INCOMPLETE",
                "lease.recover 需要完整 registered identity",
            )
        })?;
        if !GOVERNANCE_ROLES.contains(&identity.role.as_str()) {
            return Err(DaemonRpcError::new(
                "E_LEASE_RECOVERY_ROLE_REQUIRED",
                "lease.recover 只允许 registered planner 或 adjudicator identity",
            ));
        }

        let clock = self.clock.as_ref().ok_or_else(|| {
            DaemonRpcError::new(
                "E_LEASE_CLOCK_UNAVAILABLE",
                format!("{METHOD}（task={task_id} role={target_role}）需要 daemon 权威时钟"),
            )
        })?;
        let now = clock.now_secs() as f64;
        let mut conn = self.conn.lock().unwrap();
        let tx = begin_immediate_with_retry(&conn, METHOD)?;

        // Authorization is intentionally before operation-ledger lookup.  A
        // replay must never become an oracle for an untrusted peer or identity.
        let bound_workspace = task_bound_workspace_id(&tx, task_id, Some(workspace_id))?;
        let binding_instance: String = tx
            .query_row(
                "SELECT c.workspace_instance_id
                 FROM task_workspace_bindings b
                 JOIN workspace_authority_captures c
                   ON c.workspace_capture_id = b.workspace_capture_id
                 WHERE b.task_id = ?1 AND b.workspace_id = ?2",
                params![task_id, bound_workspace],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| {
                DaemonRpcError::internal_error(format!(
                    "读取 lease.recover workspace authority 失败: {error}"
                ))
            })?
            .ok_or_else(|| {
                DaemonRpcError::new(
                    "E_WORKSPACE_AUTHORITY_UNAVAILABLE",
                    "task 缺少可复核的 workspace authority capture",
                )
            })?;
        if binding_instance != workspace_instance_id {
            return Err(DaemonRpcError::new(
                "E_WORKSPACE_AUTHORITY_MISMATCH",
                format!(
                    "task binding workspace_instance_id={} 与请求 {} 不一致",
                    binding_instance, workspace_instance_id
                ),
            ));
        }

        let registered: Option<(String, String, String, String, String)> = tx
            .query_row(
                "SELECT owner_key, status, session_id, agent_instance_id, role
                 FROM agent_registrations WHERE agent_id = ?1",
                params![identity.agent_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| {
                DaemonRpcError::internal_error(format!(
                    "查询 lease.recover registered identity 失败: {error}"
                ))
            })?;
        let Some((owner_key, status, registered_session, registered_instance, registered_role)) =
            registered
        else {
            return Err(DaemonRpcError::new(
                "E_IDENTITY_UNREGISTERED",
                "lease.recover identity 未注册",
            ));
        };
        if owner_key != peer.owner_key()
            || status != "active"
            || registered_session != identity.session_id
            || (!registered_instance.is_empty()
                && registered_instance != identity.agent_instance_id)
            || registered_role != identity.role
        {
            return Err(DaemonRpcError::new(
                "E_IDENTITY_NOT_ACTIVE",
                "lease.recover identity owner/session/instance/role 与 daemon 注册不一致",
            ));
        }

        let operation_store = OperationStore;
        let (rules, canonical_params_hash) = match operation_store.dedupe(
            &tx,
            workspace_instance_id,
            METHOD,
            request_id,
            params,
        )? {
            DedupeOutcome::Replay {
                response_or_error_json,
            } => {
                if let Some(error) = response_or_error_json.get("error") {
                    return Err(DaemonRpcError::new(
                        error
                            .get("code")
                            .and_then(Value::as_str)
                            .unwrap_or("E_LEASE_RECOVERY_REPLAY_ERROR"),
                        error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("lease.recover replay was rejected"),
                    ));
                }
                let mut replay = response_or_error_json;
                if let Some(value) = replay.as_object_mut() {
                    value.insert("replayed".to_string(), Value::Bool(true));
                }
                return Ok(replay);
            }
            DedupeOutcome::FirstRequest {
                rules,
                canonical_params_hash,
            } => (rules, canonical_params_hash),
        };
        let provenance = LedgerProvenance {
            workspace_id: Some(bound_workspace),
            task_id: Some(task_id.to_string()),
            ..Default::default()
        };
        macro_rules! reject {
            ($code:expr, $message:expr) => {{
                let error = DaemonRpcError::new($code, $message);
                let body = json!({
                    "error": {"code": error.code, "message": error.message}
                });
                operation_store.record_result(
                    &tx,
                    workspace_instance_id,
                    METHOD,
                    request_id,
                    &rules,
                    &canonical_params_hash,
                    &provenance,
                    &body,
                )?;
                tx.commit().map_err(|commit_error| {
                    DaemonRpcError::internal_error(format!(
                        "提交 lease.recover 拒绝结果失败: {commit_error}"
                    ))
                })?;
                return Err(error);
            }};
        }

        let recovery_actor = LifecycleLeaseIdentity {
            agent_id: identity.agent_id.clone(),
            session_id: identity.session_id.clone(),
            model_id: identity.model_id.clone(),
            role: identity.role.clone(),
        };
        let (lease_id, fencing_counter, recovery_reason) =
            match recover_orphaned_lease_for_task(
                &tx,
                bound_workspace,
                task_id,
                target_role,
                &recovery_actor,
                now,
            ) {
                Ok(value) => value,
                Err(error) if error.code == "E_LEASE_RECOVERY_NOT_ELIGIBLE" => {
                    reject!(&error.code, &error.message)
                }
                Err(error) if error.code == "E_LEASE_NOT_FOUND" => {
                    reject!(&error.code, &error.message)
                }
                Err(error) => return Err(error),
            };

        let current_assignment = assignment_queue::current_assignment(
            &tx,
            task_id,
            None,
            Some(target_role),
        )?;
        // A lease recovery must also release the task-level claim when the
        // recovered lease holder is the same owner.  Otherwise the lease is
        // expired and its assignment is stale, but task.claim still sees the
        // old claim event as authoritative and rejects the next same-role
        // worker with task_conflict.
        let claim_released_event_id = {
            // 查找侧变体集（C-24）：target_role 可能是 runtime 名称。
            let target_role_canon = canonical_claim_role(target_role);
            let (role_sql, role_params) = role_in_match(target_role_canon);
            let mut recover_args: Vec<Box<dyn rusqlite::ToSql>> = vec![
                Box::new(lease_id.to_string()),
                Box::new(task_id.to_string()),
            ];
            for v in role_params {
                recover_args.push(Box::new(v));
            }
            let recover_arg_refs: Vec<&dyn rusqlite::ToSql> = recover_args
                .iter()
                .map(|b| b.as_ref() as &dyn rusqlite::ToSql)
                .collect();
            let lease_holder_session: Option<String> = tx
                .query_row(
                    &format!(
                        "SELECT session_id FROM task_leases
                         WHERE lease_id = ?1 AND task_id = ?2 AND {role_sql}"
                    ),
                    rusqlite::params_from_iter(recover_arg_refs.iter().copied()),
                    |row| row.get(0),
                )
                .optional()
                .map_err(|error| {
                    DaemonRpcError::internal_error(format!(
                        "读取 lease.recover holder session 失败: {error}"
                    ))
                })?;
            let (old_actor, old_session, old_role) = self.get_task_claim_details(&tx, task_id);
            let same_role = old_role
                .as_deref()
                .map(|role| {
                    role == target_role
                        || (target_role == "executor" && role == "implementer")
                })
                .unwrap_or(false);
            if let (Some(holder_session), Some(old_actor), Some(old_session), true) =
                (lease_holder_session, old_actor, old_session, same_role)
            {
                if holder_session == old_session {
                    let reason = json!({
                        "old_actor_identity": old_actor,
                        "old_session_id": old_session,
                        "old_role": old_role,
                        "recovery": "lease_recover",
                        "recovery_reason": recovery_reason,
                        "source_request_id": request_id,
                    })
                    .to_string();
                    Some(Self::append_task_event(
                        &tx,
                        task_id,
                        "in_progress",
                        "in_progress",
                        "claim_released",
                        &reason,
                        &identity.agent_id,
                        &identity.session_id,
                        &identity.role,
                        self.next_seq(),
                        now,
                    )?)
                } else {
                    None
                }
            } else {
                None
            }
        };
        let assignment_event_id = if let Some(assignment) = current_assignment.as_ref() {
            let assignment_reason = json!({
                "assignment_id": assignment.assignment_id,
                "task_id": task_id,
                "step_id": assignment.step_id,
                "role": assignment.role,
                "status": "stale",
                "stale_at": now,
                "source_request_id": request_id,
                "recovery_reason": recovery_reason,
                "request_reason": reason,
                "old_holder_agent_id": assignment.holder_agent_id,
                "old_holder_session_id": assignment.holder_session_id,
                "old_holder_model_id": assignment.holder_model_id,
            })
            .to_string();
            let event_id = Self::append_task_event(
                &tx,
                task_id,
                "assignment",
                "assignment",
                "assignment_stale",
                &assignment_reason,
                &identity.agent_id,
                &identity.session_id,
                &identity.role,
                self.next_seq(),
                now,
            )?;

            // Keep the legacy physical projection convergent when present.
            // Event projection remains authoritative; this update never
            // manufactures an assignment row or changes terminal rows.
            let physical_table_exists: bool = tx.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM sqlite_master
                    WHERE type='table' AND name='task_assignments'
                )",
                [],
                |row| row.get(0),
            )
            .map_err(|error| {
                DaemonRpcError::internal_error(format!(
                    "查询 task_assignments 表存在性失败: {error}"
                ))
            })?;
            if physical_table_exists {
                tx.execute(
                    "UPDATE task_assignments
                     SET status = 'stale'
                    WHERE task_id = ?1 AND role = ?2
                       AND status NOT IN ('completed', 'stale', 'released', 'revoked')",
                    params![task_id, target_role],
                )
                .map_err(|error| {
                    DaemonRpcError::internal_error(format!(
                        "同步 task_assignments stale 投影失败: {error}"
                    ))
                })?;
            }
            Some(event_id)
        } else {
            None
        };

        record_action_identity(&tx, task_id, &identity, METHOD, self.next_seq(), now)?;
        let response = json!({
            "ok": true,
            "task_id": task_id,
            "role": target_role,
            "lease_id": lease_id,
            "fencing_counter": fencing_counter,
            "lease_status": "expired",
            "recovery_reason": recovery_reason,
            "assignment_status": current_assignment.as_ref().map(|_| "stale").unwrap_or("none"),
            "assignment_event_id": assignment_event_id,
            "claim_released_event_id": claim_released_event_id,
            "request_id": request_id,
            "replayed": false,
        });
        operation_store.record_result(
            &tx,
            workspace_instance_id,
            METHOD,
            request_id,
            &rules,
            &canonical_params_hash,
            &provenance,
            &response,
        )?;
        tx.commit().map_err(|error| {
            DaemonRpcError::internal_error(format!("提交 lease.recover 事务失败: {error}"))
        })?;
        Ok(response)
    }

    pub fn handle_agent_register(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let agent_name = params
            .get("agent_name")
            .and_then(|v| v.as_str())
            .unwrap_or("cw-agent");
        let capabilities = params
            .get("capabilities")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "[]".to_string());

        // A2 Agent Identity：接受 identity JSON 对象或扁平字段。
        // 扁平字段（agent_instance_id/client_id/provider/model_id/runtime_hash/...）
        // 与 identity 对象字段一一对应，identity 对象优先。
        let field = |params: &Value, name: &str| -> String {
            params
                .get(name)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let (
            i_instance,
            i_client,
            i_provider,
            i_model,
            i_mode,
            i_fingerprint,
            i_session,
            i_role,
            i_runtime,
        ) = if let Some(raw) = params.get("identity") {
            let value = if let Some(text) = raw.as_str() {
                serde_json::from_str::<Value>(text).unwrap_or(Value::Null)
            } else {
                raw.clone()
            };
            let obj = value.as_object().cloned().unwrap_or_default();
            (
                field(&Value::Object(obj.clone()), "agent_instance_id"),
                field(&Value::Object(obj.clone()), "client_id"),
                field(&Value::Object(obj.clone()), "provider"),
                field(&Value::Object(obj.clone()), "model_id"),
                field(&Value::Object(obj.clone()), "model_mode"),
                field(&Value::Object(obj.clone()), "system_fingerprint"),
                field(&Value::Object(obj.clone()), "session_id"),
                field(&Value::Object(obj.clone()), "role"),
                field(&Value::Object(obj), "runtime_hash"),
            )
        } else {
            (
                field(params, "agent_instance_id"),
                field(params, "client_id"),
                field(params, "provider"),
                field(params, "model_id"),
                field(params, "model_mode"),
                field(params, "system_fingerprint"),
                field(params, "session_id"),
                field(params, "role"),
                field(params, "runtime_hash"),
            )
        };

        let owner_key = peer.owner_key();
        let agent_id = params
            .get("agent_id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("agent-{}", owner_key));
        let ts = task_now_ts();

        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO agent_registrations 
             (agent_id, agent_name, owner_key, capabilities, registered_at, last_heartbeat, status,
              agent_instance_id, client_id, provider, model_id, model_mode,
              system_fingerprint, runtime_hash, session_id, role)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'active', ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                agent_id,
                agent_name,
                owner_key,
                capabilities,
                ts,
                ts,
                i_instance,
                i_client,
                i_provider,
                i_model,
                i_mode,
                i_fingerprint,
                i_runtime,
                i_session,
                i_role
            ],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("agent_register 失败: {}", e)))?;

        let mut res = Map::new();
        res.insert("agent_id".to_string(), Value::String(agent_id));
        res.insert(
            "status".to_string(),
            Value::String("registered".to_string()),
        );
        res.insert("owner_key".to_string(), Value::String(owner_key));
        res.insert("agent_instance_id".to_string(), Value::String(i_instance));
        res.insert("client_id".to_string(), Value::String(i_client));
        res.insert("provider".to_string(), Value::String(i_provider));
        res.insert("model_id".to_string(), Value::String(i_model));
        res.insert("session_id".to_string(), Value::String(i_session));
        res.insert("role".to_string(), Value::String(i_role));
        Ok(Value::Object(res))
    }

    pub fn handle_agent_heartbeat(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let agent_id = params
            .get("agent_id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("agent-{}", peer.owner_key()));

        let ts = task_now_ts();
        let conn = self.conn.lock().unwrap();
        let updated = conn
            .execute(
                "UPDATE agent_registrations SET last_heartbeat = ?1 WHERE agent_id = ?2",
                params![ts, agent_id],
            )
            .unwrap_or(0);

        let mut res = Map::new();
        res.insert("status".to_string(), Value::String("ok".to_string()));
        res.insert(
            "timestamp".to_string(),
            Value::Number(serde_json::Number::from_f64(ts).unwrap()),
        );
        res.insert("acknowledged".to_string(), Value::Bool(updated > 0));
        Ok(Value::Object(res))
    }

    pub fn handle_task_create(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(cached) = self.check_dedup(params) {
            return Ok(cached);
        }

        let title_owned = params
            .get("title")
            .and_then(|v| v.as_str())
            // CR4 写入侧 hash 规范化：自由文本中裸 64-hex 统一补 sha256: 前缀，
            // 避免 role prompt 编译被 bare_credential_hash fail-closed。
            .map(crate::daemon::task_prompt::redaction::normalize_bare_sha256_refs)
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 title"))?;
        let title = title_owned.as_str();
        let description_owned = params
            .get("description")
            .and_then(|v| v.as_str())
            .map(crate::daemon::task_prompt::redaction::normalize_bare_sha256_refs)
            .unwrap_or_default();
        let description = description_owned.as_str();
        let parent_id = params
            .get("parent_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        // GATE-1A：parent-aware 分支仅在 parent_id 规范化非空时启用；root 分支
        // （缺失/空）保持 Gate 前行为 bit-for-bit（frozen spec §13.3）。
        let parent_aware = !parent_id.is_empty();
        if parent_aware {
            // frozen request contract：parent-aware 请求拒绝白名单之外的未知字段。
            reject_unknown_create_fields(params)?;
        }
        // workspace authority fail-closed：task.create 必须显式传入 workspace_id（>0）
        // 且 workspace 真实存在；禁止用 active workspace / cwd 补齐（§8.1.1）。
        let workspace_id = required_workspace_id_param(params)?;
        // BR-01：workspace_instance_id 缺失/空白在领域写之前拒绝（E_TASK_WORKSPACE_INSTANCE_REQUIRED），
        // 禁止 empty-instance → ws-{id} synthesis（曾掩盖 A′ phantom binding）。
        let workspace_instance_id = params
            .get("workspace_instance_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DaemonRpcError::new(
                    ERR_TASK_WORKSPACE_INSTANCE_REQUIRED,
                    "task.create 必须显式传入非空 workspace_instance_id；禁止空实例合成 ws-{id}",
                )
            })?
            .to_string();
        let steps = match params.get("steps") {
            None => &[][..],
            Some(value) => value
                .as_array()
                .ok_or_else(|| DaemonRpcError::invalid_params("steps 必须是 JSON array"))?,
        };
        let role_contracts = match params.get("role_contracts") {
            None => &[][..],
            Some(value) => value.as_array().ok_or_else(|| {
                DaemonRpcError::invalid_params("role_contracts 必须是 JSON array")
            })?,
        };
        // GATE-1A：parent-aware 分支要求 child 携带完整 Role Contracts（受治理 child
        // 不允许裸建——frozen spec §13.3 "Task/Role Contract ... 在同一事务成功"）。
        if parent_aware && role_contracts.is_empty() {
            return Err(DaemonRpcError::new(
                ERR_TASK_PARENT_CONTRACT_REQUIRED,
                format!(
                    "task.create parent-aware：child 必须携带非空 role_contracts \
                     （parent={}）；受治理 child 不允许裸建",
                    parent_id
                ),
            ));
        }
        // O1（backlog §23.5 / §36.4）：governed 建卡（task_contract_envelope /
        // identity_policy / 显式 task_id 任一存在）但 role_contracts 为空时，
        // task.contract_bootstrap 没有 legacy 合同可派生 v1 投影，任务会以空投影
        // 落库并恒 governance_blocked。CLI 已对 legacy / governed 统一注入 A'
        // 三角色模板；本处对直接 RPC 调用方做 fail-closed 兜底。
        // §36.4 全封堵：显式 task_id 的调用不再按 legacy 放行（此前仅 task_id 的
        // 直接 RPC 可空建空投影）；调用方必须提供非空 role_contracts，或改用
        // governed 信封 / identity_policy 由 bootstrap 派生。
        let governed_signal = params.get("task_contract_envelope").is_some()
            || params.get("identity_policy").is_some()
            || params.get("task_id").is_some();
        if !parent_aware && governed_signal && role_contracts.is_empty() {
            return Err(DaemonRpcError::new(
                ERR_TASK_CONTRACT_REQUIRED,
                "task.create governed：携带 task_contract_envelope / identity_policy / \
                 task_id 任一时必须同时提供非空 role_contracts，否则无法 bootstrap \
                 A' 治理投影；CLI 缺省注入三角色模板",
            ));
        }

        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(generate_task_id);

        let ts = task_now_ts();
        let seq = self.next_seq();

        // IDOR 防护（TP-11I I5）：registry owner ACL——禁跨用户在他人 workspace
        // 上建任务。与 workspace.status/list 面（unified_workspace_authority）
        // 同款语义：registry 行存在且 owner 不匹配 → workspace_forbidden；
        // 行不存在（仅 task-DB capture）时无宿主路径泄露，保持放行。
        // 只读 registry、在写事务之外执行，失败不改变任何 task data。
        self.verify_registry_owner_for_create(peer.uid, &workspace_instance_id)?;

        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| DaemonRpcError::internal_error(format!("开启事务失败: {}", e)))?;

        // BR-01 / authority reconciliation：把请求的 (registry 数字 id, instance) 解析为
        // 规范的 task-DB 绑定权威；若 registry 数字 id 与 task-DB 数字 id 不同（迁移期分裂），
        // 则 append-only 记录别名，使同一物理 workspace 在两侧共享稳定 instance。
        ensure_reconciliation_table(&tx)?;
        let authority =
            resolve_create_authority(&tx, workspace_id, &workspace_instance_id, &peer.owner_key())?;
        let eff_workspace_id = authority.task_db_workspace_id;

        // GATE-1A：parent-aware 分支在事务内校验 parent 存在 + 唯一 binding/capture +
        // workspace exact match；任何缺口返回 Err，事务 drop 时整事务 rollback。
        if parent_aware {
            // T-1788392053931-05b8a0e4：workspace exact match 必须比对 child 的**原始
            // 请求 workspace_id**（numeric 漂移的 reconciliation 只在 binding 层按
            // instance 对齐，不得侵蚀 parent-child workspace 一致性门禁）。若此处传
            // reconciled 的 eff_workspace_id，workspace_id=2/9 会被 by_instance 误判为
            // 漂移而 reconcile 成 parent 的 workspace，从而绕过 mismatch 拒绝，最终在
            // role-contract lineage 写入处以 FK 失败暴露成 internal_error（掩盖本应
            // 返回的 E_WORKSPACE_AUTHORITY_MISMATCH）。
            validate_parent_for_child_create(
                &tx,
                &parent_id,
                workspace_id,
                &workspace_instance_id,
                &peer.owner_key(),
            )?;
        }

        tx.execute(
            "INSERT INTO tasks 
             (id, title, description, creator, status, created_at, updated_at, parent_id)
             VALUES (?1, ?2, ?3, ?4, 'open', ?5, ?6, ?7)",
            params![
                task_id,
                title,
                description,
                peer.owner_key(),
                ts,
                ts,
                parent_id
            ],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("task_create 失败: {}", e)))?;

        // 不可变 task→workspace binding 与 task 行同一事务写入（§8.1.1）。
        // T-1788392053931-05b8a0e4：instance 取 resolver 产出的 canonical 权威
        // （resolve_create_authority 已完成 numeric→task-DB 对齐），不再直接消费
        // 请求原值，保证一次解析的 canonical authority 贯穿 binding/capture。
        // T6 有界再认证：仅当该 workspace 的 capture 链全为 legacy `ws-<digits>`，
        // 且请求的 canonical instance 在 registry 中同 owner + 同归一化 root 且
        // active 时，才允许以新 instance 追加 capture（legacy → canonical 收敛）。
        // 其它情况保持原 0c 门禁（禁止同一 workspace 换 instance）。
        let adopt = self.verify_canonical_adoption(
            peer.uid,
            &tx,
            eff_workspace_id,
            &authority.canonical_instance_id,
        )?;
        let (binding_id, capture_id) = if adopt {
            bind_task_to_workspace_adopting(
                &tx,
                &task_id,
                eff_workspace_id,
                &authority.canonical_instance_id,
                &peer.owner_key(),
            )?
        } else {
            bind_task_to_workspace(
                &tx,
                &task_id,
                eff_workspace_id,
                &authority.canonical_instance_id,
                &peer.owner_key(),
            )?
        };

        tx.execute(
            "INSERT INTO task_events 
             (task_id, workspace_id, from_status, to_status, reason_code, reason, actor_identity, monotonic_seq, authoritative_timestamp)
             VALUES (?1, ?2, 'none', 'open', 'created', ?3, ?4, ?5, ?6)",
            params![task_id, eff_workspace_id.to_string(), title, peer.owner_key(), seq, ts],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("task_event append 失败: {}", e)))?;

        insert_task_steps(&tx, &task_id, steps, ts)?;

        // assignment 是 task_events 上的可重放投影：新任务先排入 Executor
        // 队列，领取和后续 handoff 再追加同一 assignment 的事件。
        let initial_step_id: Option<String> = tx
            .query_row(
                "SELECT id FROM task_steps WHERE task_id = ?1 AND status = 'pending'
                 ORDER BY step_index ASC LIMIT 1",
                params![task_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询初始 assignment 步骤失败: {e}"))
            })?;
        let initial_assignment_id = assignment_queue::queue_assignment(
            &tx,
            &task_id,
            initial_step_id.as_deref(),
            "executor",
            &format!("task.create:{task_id}"),
            None,
            &peer.owner_key(),
            "",
            self.next_seq(),
            ts,
        )?;

        // A3：Planner 通过 task.create 一次性冻结 Role Contract（revision=1）。
        // 同一事务继续写入现代 Task Contract/lineage/step binding；不能只留下
        // legacy role_contracts，否则 next-action 会把新任务判为无合同而阻断。
        // P0-L step1：governance 任务必须先解析并原子持久化 canonical identity_policy，
        // missing/unknown/multiple/mismatched 一律 fail-closed 回滚整个事务。
        let mut governance_projection = None;
        if !role_contracts.is_empty() {
            let (policy, caller_envelope) = resolve_task_create_identity_policy(params, &task_id)?;
            insert_role_contracts(&tx, &task_id, role_contracts, &peer.owner_key(), ts)?;
            // envelope 缺失时走显式 legacy 兼容通道：生成 generic envelope 并注入 policy；
            // caller envelope 原样保留（绝不忽略、绝不改写其 policy 以外的字段）。
            let envelope = if caller_envelope.is_null() {
                let mut generated =
                    task_create_contract_envelope(&task_id, title, description, steps);
                generated
                    .as_object_mut()
                    .expect("task_create_contract_envelope 必须返回 object")
                    .insert("identity_policy".to_string(), Value::String(policy.clone()));
                generated
            } else {
                caller_envelope
            };
            // T-1788392053931-05b8a0e4：contract bootstrap 的 workspace_id 必须用
            // resolver 产出的 canonical task-DB id（eff_workspace_id），而非请求原值。
            // 否则当请求的 registry 数字 id（如 1102）经 instance 对齐 reconcile 到
            // task-DB workspace 1 时，role_contract_lineages / task_contract_revisions /
            // task_step_role_contract_bindings 会以 1102 写入，命中 workspaces.id 外键
            // 失败而暴露成 internal_error（FK），掩盖本应成功的 canonical 绑定。
            let projection = bootstrap_task_governance_contracts(
                &tx,
                &BootstrapInput {
                    task_id: task_id.clone(),
                    envelope,
                    created_by: peer.owner_key(),
                    role_contract_source: "legacy".to_string(),
                },
                eff_workspace_id,
            )?;
            // exact match：事务内回读已持久化 envelope 的 policy，与 caller 输入比对；
            // 不一致即拒绝提交（整事务回滚），杜绝声明与持久化漂移。
            let persisted_payload: String = tx
                .query_row(
                    "SELECT envelope_payload FROM task_contract_revisions \
                     WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
                    params![task_id],
                    |row| row.get(0),
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("回读 task contract envelope 失败: {e}"))
                })?;
            if policy_from_envelope_payload(&persisted_payload).as_deref() != Some(policy.as_str())
            {
                return Err(DaemonRpcError::new(
                    ERR_POLICY_MISMATCH,
                    format!(
                        "持久化 Task Contract 的 identity_policy 与 caller 声明 {policy} 不一致"
                    ),
                ));
            }
            let mut projection = projection;
            projection
                .as_object_mut()
                .expect("bootstrap projection 必须是 object")
                .insert("identity_policy".to_string(), Value::String(policy));
            governance_projection = Some(projection);
        }

        tx.commit().map_err(|e| {
            DaemonRpcError::internal_error(format!("提交 task_create 事务失败: {}", e))
        })?;

        let mut res = Map::new();
        res.insert("task_id".to_string(), Value::String(task_id));
        res.insert("status".to_string(), Value::String("open".to_string()));
        res.insert("title".to_string(), Value::String(title.to_string()));
        res.insert(
            "step_count".to_string(),
            Value::Number(serde_json::Number::from(steps.len())),
        );
        res.insert(
            "contract_count".to_string(),
            Value::Number(serde_json::Number::from(role_contracts.len())),
        );
        if let Some(projection) = governance_projection {
            res.insert("governance_projection".to_string(), projection);
        }
        res.insert(
            "monotonic_seq".to_string(),
            Value::Number(serde_json::Number::from(seq)),
        );
        // T-1788392053931-05b8a0e4：响应返回 canonical task-DB workspace_id，与
        // 实际绑定的 binding/capture 一致，而非客户端传入的 registry 数字 id。
        res.insert(
            "workspace_id".to_string(),
            Value::Number(serde_json::Number::from(eff_workspace_id)),
        );
        res.insert(
            "workspace_instance_id".to_string(),
            Value::String(workspace_instance_id.clone()),
        );
        res.insert(
            "workspace_binding_id".to_string(),
            Value::String(binding_id),
        );
        res.insert(
            "workspace_capture_id".to_string(),
            Value::String(capture_id),
        );
        res.insert(
            "assignment_id".to_string(),
            initial_assignment_id
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        let val = Value::Object(res);
        self.save_dedup(params, &val);
        Ok(val)
    }
}

// ============================================================================
// P0-F：Bootstrap Evidence / Review Bridge —— 两个 daemon-only 受保护 handler。
// 领域逻辑在 `task_loop::bootstrap_review_bridge`；本处仅做参数/身份/workspace
// authority/operation-ledger 预检后，在同一事务内调用领域函数并落账。
// 不接受普通任务复用；所有既有 Task/Role/step projection 一律由领域函数 fail-closed。
// ============================================================================
impl TaskCollabStore {
    pub fn handle_task_bootstrap_executor_evidence(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let method = "task.bootstrap_executor_evidence";
        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let request_id = params
            .get("request_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let workspace_instance_id = params
            .get("workspace_instance_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let workspace_id = optional_workspace_id_param(params).ok_or_else(|| {
            DaemonRpcError::new(
                "E_BRIDGE_EXECUTOR_WORKSPACE_REQUIRED",
                "task.bootstrap_executor_evidence 必须携带 workspace_id > 0",
            )
        })?;
        if task_id.is_empty() || request_id.is_empty() || workspace_instance_id.is_empty() {
            return Err(DaemonRpcError::new(
                "E_BRIDGE_EXECUTOR_PARAMS_REQUIRED",
                "task.bootstrap_executor_evidence 必须携带 task_id、request_id、workspace_instance_id",
            ));
        }
        let identity = parse_action_identity(params)?.ok_or_else(|| {
            DaemonRpcError::new(
                "E_BRIDGE_EXECUTOR_IDENTITY_REQUIRED",
                "task.bootstrap_executor_evidence 必须携带完整 identity",
            )
        })?;
        if identity.role != "executor" {
            return Err(DaemonRpcError::new(
                "E_BRIDGE_EXECUTOR_ROLE_REQUIRED",
                format!("仅允许 role=executor，实际 role={}", identity.role),
            ));
        }
        let steps: Vec<ExecutorEvidenceStep> = {
            let arr = params.get("steps").and_then(|v| v.as_array()); 
            let arr = arr.ok_or_else(|| {
                DaemonRpcError::new(
                    "E_BRIDGE_EXECUTOR_STEPS_REQUIRED",
                    "task.bootstrap_executor_evidence 必须携带非空 steps 数组",
                )
            })?;
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let step_id = item.get("step_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                let evidence_path = item.get("evidence_path").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                let evidence_hash = item.get("evidence_hash").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                if step_id.is_empty() {
                    return Err(DaemonRpcError::new(
                        "E_BRIDGE_EXECUTOR_STEP_MISSING",
                        "steps 每一项必须携带 step_id",
                    ));
                }
                out.push(ExecutorEvidenceStep { step_id, evidence_path, evidence_hash });
            }
            if out.is_empty() {
                return Err(DaemonRpcError::new(
                    "E_BRIDGE_EXECUTOR_STEPS_EMPTY",
                    "steps 不能为空",
                ));
            }
            out
        };

        let operation_store = OperationStore;
        let mut conn = self.conn.lock().unwrap();
        let dedupe =
            operation_store.dedupe(&conn, workspace_instance_id, method, request_id, params)?;
        let (rules, canonical_params_hash): (ParamsRules, String) = match dedupe {
            DedupeOutcome::Replay {
                response_or_error_json,
            } => {
                if let Some(err) = response_or_error_json.get("error") {
                    let code = err
                        .get("code")
                        .and_then(|v| v.as_str())
                        .unwrap_or("E_BRIDGE_EXECUTOR_REPLAY_ERROR");
                    let message = err
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("bootstrap executor evidence deterministic rejection");
                    return Err(DaemonRpcError::new(code, message));
                }
                return Ok(response_or_error_json);
            }
            DedupeOutcome::FirstRequest {
                rules,
                canonical_params_hash,
            } => (rules, canonical_params_hash),
        };
        let tx = conn.unchecked_transaction().map_err(|e| {
            DaemonRpcError::internal_error(format!("开启 bootstrap executor evidence 事务失败: {e}"))
        })?;
        let provenance = LedgerProvenance {
            workspace_id: Some(workspace_id),
            task_id: Some(task_id.to_string()),
            ..Default::default()
        };
        let record_reject = |tx: &Transaction<'_>, code: &str, message: &str| -> DaemonRpcError {
            let body = serde_json::json!({"error":{"code":code,"message":message}});
            let _ = operation_store.record_result(
                tx,
                workspace_instance_id,
                method,
                request_id,
                &rules,
                &canonical_params_hash,
                &provenance,
                &body,
            );
            DaemonRpcError::new(code, message)
        };
        macro_rules! reject {
            ($code:expr, $message:expr) => {{
                let err = record_reject(&tx, $code, $message);
                let _ = tx.commit();
                return Err(err);
            }};
        }

        let bound_workspace = match task_bound_workspace_id(&tx, task_id, Some(workspace_id)) {
            Ok(value) => value,
            Err(e) => reject!(&e.code, &e.message),
        };
        let binding_instance: String = match tx.query_row(
            "SELECT c.workspace_instance_id FROM task_workspace_bindings b JOIN workspace_authority_captures c ON c.workspace_capture_id=b.workspace_capture_id WHERE b.task_id=?1 AND b.workspace_id=?2",
            params![task_id, bound_workspace], |r| r.get(0),
        ) {
            Ok(value) => value,
            Err(_) => reject!("E_BRIDGE_EXECUTOR_AUTHORITY_UNAVAILABLE", "task 缺少可复核的 workspace authority capture"),
        };
        if binding_instance != workspace_instance_id {
            reject!(
                "E_WORKSPACE_AUTHORITY_MISMATCH",
                &format!(
                    "task binding workspace_instance_id={} 与请求 {} 不一致",
                    binding_instance, workspace_instance_id
                )
            );
        }
        if let Err(e) = verify_registered_identity(&tx, &identity) {
            reject!(&e.code, &e.message);
        }

        let ts = task_now_ts();
        let seq = self.next_seq();
        let input = ExecutorEvidenceInput {
            task_id: task_id.to_string(),
            steps,
            created_by: identity.agent_id.clone(),
            // P0F-R4：持久化 executor 的 agent_instance_id 到 evidence event reason，
            // 供阶段二 reviewer pass 做三重独立性校验。
            executor_agent_instance_id: identity.agent_instance_id.clone(),
        };
        let result = match bootstrap_executor_evidence(&tx, &input, seq, ts) {
            Ok(value) => value,
            Err(e) => reject!(&e.code, &e.message),
        };
        if let Err(e) = record_action_identity(&tx, task_id, &identity, method, seq, ts) {
            return Err(e);
        }
        let mut full = result.as_object().cloned().unwrap_or_default();
        full.insert("request_id".to_string(), Value::String(request_id.to_string()));
        full.insert("evidence_steps".to_string(), serde_json::to_value(&input.steps).unwrap_or(Value::Null));
        full.insert("authoritative_timestamp".to_string(), serde_json::json!(ts));
        let full = Value::Object(full);
        operation_store.record_result(
            &tx,
            workspace_instance_id,
            method,
            request_id,
            &rules,
            &canonical_params_hash,
            &provenance,
            &full,
        )?;
        tx.commit().map_err(|e| {
            DaemonRpcError::internal_error(format!("提交 bootstrap executor evidence 事务失败: {e}"))
        })?;
        Ok(full)
    }

    pub fn handle_task_bootstrap_reviewer_pass(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let method = "task.bootstrap_reviewer_pass";
        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let request_id = params
            .get("request_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let workspace_instance_id = params
            .get("workspace_instance_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let workspace_id = optional_workspace_id_param(params).ok_or_else(|| {
            DaemonRpcError::new(
                "E_BRIDGE_REVIEWER_WORKSPACE_REQUIRED",
                "task.bootstrap_reviewer_pass 必须携带 workspace_id > 0",
            )
        })?;
        if task_id.is_empty() || request_id.is_empty() || workspace_instance_id.is_empty() {
            return Err(DaemonRpcError::new(
                "E_BRIDGE_REVIEWER_PARAMS_REQUIRED",
                "task.bootstrap_reviewer_pass 必须携带 task_id、request_id、workspace_instance_id",
            ));
        }
        let identity = parse_action_identity(params)?.ok_or_else(|| {
            DaemonRpcError::new(
                "E_BRIDGE_REVIEWER_IDENTITY_REQUIRED",
                "task.bootstrap_reviewer_pass 必须携带完整 identity",
            )
        })?;
        if identity.role != "reviewer" {
            return Err(DaemonRpcError::new(
                "E_BRIDGE_REVIEWER_ROLE_REQUIRED",
                format!("仅允许 role=reviewer，实际 role={}", identity.role),
            ));
        }
        let evidence_path = params
            .get("evidence_path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let evidence_hash = params
            .get("evidence_hash")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if evidence_path.is_empty() || evidence_hash.is_empty() {
            return Err(DaemonRpcError::new(
                "E_BRIDGE_REVIEWER_EVIDENCE_REQUIRED",
                "task.bootstrap_reviewer_pass 必须携带 evidence_path 与 evidence_hash",
            ));
        }

        let operation_store = OperationStore;
        let mut conn = self.conn.lock().unwrap();
        let dedupe =
            operation_store.dedupe(&conn, workspace_instance_id, method, request_id, params)?;
        let (rules, canonical_params_hash): (ParamsRules, String) = match dedupe {
            DedupeOutcome::Replay {
                response_or_error_json,
            } => {
                if let Some(err) = response_or_error_json.get("error") {
                    let code = err
                        .get("code")
                        .and_then(|v| v.as_str())
                        .unwrap_or("E_BRIDGE_REVIEWER_REPLAY_ERROR");
                    let message = err
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("bootstrap reviewer pass deterministic rejection");
                    return Err(DaemonRpcError::new(code, message));
                }
                return Ok(response_or_error_json);
            }
            DedupeOutcome::FirstRequest {
                rules,
                canonical_params_hash,
            } => (rules, canonical_params_hash),
        };
        let tx = conn.unchecked_transaction().map_err(|e| {
            DaemonRpcError::internal_error(format!("开启 bootstrap reviewer pass 事务失败: {e}"))
        })?;
        let provenance = LedgerProvenance {
            workspace_id: Some(workspace_id),
            task_id: Some(task_id.to_string()),
            ..Default::default()
        };
        let record_reject = |tx: &Transaction<'_>, code: &str, message: &str| -> DaemonRpcError {
            let body = serde_json::json!({"error":{"code":code,"message":message}});
            let _ = operation_store.record_result(
                tx,
                workspace_instance_id,
                method,
                request_id,
                &rules,
                &canonical_params_hash,
                &provenance,
                &body,
            );
            DaemonRpcError::new(code, message)
        };
        macro_rules! reject {
            ($code:expr, $message:expr) => {{
                let err = record_reject(&tx, $code, $message);
                let _ = tx.commit();
                return Err(err);
            }};
        }

        let bound_workspace = match task_bound_workspace_id(&tx, task_id, Some(workspace_id)) {
            Ok(value) => value,
            Err(e) => reject!(&e.code, &e.message),
        };
        let binding_instance: String = match tx.query_row(
            "SELECT c.workspace_instance_id FROM task_workspace_bindings b JOIN workspace_authority_captures c ON c.workspace_capture_id=b.workspace_capture_id WHERE b.task_id=?1 AND b.workspace_id=?2",
            params![task_id, bound_workspace], |r| r.get(0),
        ) {
            Ok(value) => value,
            Err(_) => reject!("E_BRIDGE_REVIEWER_AUTHORITY_UNAVAILABLE", "task 缺少可复核的 workspace authority capture"),
        };
        if binding_instance != workspace_instance_id {
            reject!(
                "E_WORKSPACE_AUTHORITY_MISMATCH",
                &format!(
                    "task binding workspace_instance_id={} 与请求 {} 不一致",
                    binding_instance, workspace_instance_id
                )
            );
        }
        if let Err(e) = verify_registered_identity(&tx, &identity) {
            reject!(&e.code, &e.message);
        }

        // 读取 executor 的累计身份，供独立性比对。
        // P0F-R4：agent_id / session_id 仍取 action_identities；agent_instance_id 从
        // 阶段一 evidence event 的 reason JSON provenance 读取（该列未持久化到 action_identities）。
        let (executor_agent_id, executor_session_id): (String, String) = tx
            .query_row(
                "SELECT agent_id, session_id FROM action_identities WHERE task_id=?1 AND action_type=?2 ORDER BY recorded_at DESC LIMIT 1",
                params![task_id, "task.bootstrap_executor_evidence"],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| {
                DaemonRpcError::new(
                    "E_BRIDGE_REVIEWER_EXECUTOR_KNOWN_REQUIRED",
                    "无法读取 executor 累计身份，拒绝 reviewer pass",
                )
            })?;
        let (executor_agent_instance_id,): (String,) = tx
            .query_row(
                "SELECT reason FROM task_events
                 WHERE task_id=?1 AND reason_code='task.bootstrap_executor_evidence'
                 ORDER BY event_id DESC LIMIT 1",
                params![task_id],
                |r| r.get::<_, String>(0),
            )
            .map(|reason| {
                let v: Value = serde_json::from_str(&reason).unwrap_or(Value::Null);
                let inst = v
                    .get("executor_agent_instance_id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                (inst,)
            })
            .map_err(|_| {
                DaemonRpcError::new(
                    "E_BRIDGE_REVIEWER_EXECUTOR_KNOWN_REQUIRED",
                    "无法读取 executor 的 agent_instance_id 来源，拒绝 reviewer pass",
                )
            })?;

        let ts = task_now_ts();
        let seq = self.next_seq();
        let lease_expires_at = ts + 3600.0;
        let lease_token_hash = sha256_hex(format!(
            "bootstrap-reviewer-{}-{}-{}",
            task_id, request_id, ts
        ).as_bytes());
        let input = ReviewerPassInput {
            task_id: task_id.to_string(),
            evidence_path: evidence_path.to_string(),
            evidence_hash: evidence_hash.to_string(),
            created_by: identity.agent_id.clone(),
            reviewer_agent_id: identity.agent_id.clone(),
            reviewer_agent_instance_id: identity.agent_instance_id.clone(),
            reviewer_session_id: identity.session_id.clone(),
        };
        let result = match bootstrap_reviewer_pass(
            &tx,
            &input,
            &executor_agent_id,
            &executor_agent_instance_id,
            &executor_session_id,
            bound_workspace,
            &identity.model_id,
            &lease_token_hash,
            lease_expires_at,
            seq,
            ts,
        ) {
            Ok(value) => value,
            Err(e) => reject!(&e.code, &e.message),
        };
        if let Err(e) = record_action_identity(&tx, task_id, &identity, method, seq, ts) {
            return Err(e);
        }
        let mut full = result.as_object().cloned().unwrap_or_default();
        full.insert("request_id".to_string(), Value::String(request_id.to_string()));
        full.insert("evidence_path".to_string(), Value::String(evidence_path.to_string()));
        full.insert("evidence_hash".to_string(), Value::String(evidence_hash.to_string()));
        full.insert("executor_agent_id".to_string(), Value::String(executor_agent_id));
        full.insert("reviewer_agent_id".to_string(), Value::String(identity.agent_id));
        full.insert("authoritative_timestamp".to_string(), serde_json::json!(ts));
        let full = Value::Object(full);
        operation_store.record_result(
            &tx,
            workspace_instance_id,
            method,
            request_id,
            &rules,
            &canonical_params_hash,
            &provenance,
            &full,
        )?;
        tx.commit().map_err(|e| {
            DaemonRpcError::internal_error(format!("提交 bootstrap reviewer pass 事务失败: {e}"))
        })?;
        Ok(full)
    }
}
#[cfg(test)]
#[path = "task_collab_tests.rs"]
mod tests;
