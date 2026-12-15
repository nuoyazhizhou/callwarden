//! 任务 5A `next_action.rs` 领域测试（cw-role-handoff-task-loop.md §3.1-3.4/§6/§7）。
//!
//! 覆盖（验收矩阵对应行）：
//! - unclaimed executor step 合同完整 → READY/CLAIM/executor（§6 L586）；
//! - 当前 lease 未过期 → WAITING/WAIT 且不泄露 token（§6 L587）；
//! - review 无 verdict → READY/REVIEW/reviewer + 新独立 session（§6 L588）；
//! - reviewer BLOCKED → READY/REVISE/executor + 只读 revision_hint（§6 L589-590）；
//! - reviewer PASS → READY/ADJUDICATE/adjudicator（§6 L604）；
//! - closed → COMPLETE/NONE + routing complete/null（§6 L609）；
//! - 缺 Role Contract binding → BLOCKED/NONE（§6 L606）；
//! - unresolved failed step → 只返回精确 remediation step，不领取后续普通 step（§6 L595）；
//! - remediation 完成但未调用 resolution → 保持 in_progress/REVISE（§6 L597）；
//! - task 不存在 → E_TASK_NOT_FOUND_OR_UNAUTHORIZED（§3.2 规则 2）；
//! - binding 缺失 → E_WORKSPACE_AUTHORITY_UNAVAILABLE；instance 不匹配 → MISMATCH（§3.2 规则 1/3）；
//! - 零写入：evaluate 前后 task_steps/task_leases/task_events/task_verdict_events 行数不变（§6 L612）；
//! - REQ-PREQ-02：prerequisites 投影——硬依赖未满足 → 数组四元组语义正确；
//!   无依赖/全部满足 → 字段存在且为 []；引擎 DB 失败 → 整体报错不省略字段。

use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::sqlite_query::migrate_connection;
use crate::daemon::assignment_queue::{claim_assignment, queue_assignment};
use super::claim::{claim_step, ClaimStepInput, LedgerKey as ClaimLedgerKey};
use super::contract_set::{
    set_task_contract, ContractPayload, LedgerKey as ContractLedgerKey, SetContractInput,
};
use super::create::{
    create_task, registry_identity_hash, CreateTaskInput, LedgerKey as CreateLedgerKey,
    WorkspaceCaptureInput,
};
use super::next_action::{
    evaluate_next_action, NextActionInput, ERR_TASK_DB_TRANSACTION,
    ERR_TASK_NOT_FOUND_OR_UNAUTHORIZED, ERR_WORKSPACE_AUTHORITY_MISMATCH,
    ERR_WORKSPACE_AUTHORITY_UNAVAILABLE,
};
use super::types::FrozenAuthorityInput;
use super::verdict_evidence_gate::{
    submit_verdict, ContractTriple, LedgerKey as VerdictLedgerKey, VerdictInput,
};

/// 开启内存 task-DB 并跑一遍 migration。
fn fresh_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    migrate_connection(&conn).expect("migration to v57");
    conn.execute(
        "INSERT INTO workspaces (id, name, root_path, created_at) VALUES (?1, ?2, ?3, 0.0)",
        rusqlite::params![1, "ws-1", "/tmp/ws-1"],
    )
    .unwrap();
    conn
}

fn frozen() -> FrozenAuthorityInput {
    FrozenAuthorityInput::default()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// 读取 seed 出的 `verdict-normalization/v1` rules_hash（迁移原子插入）。
fn seeded_norm_hash(conn: &Connection) -> String {
    conn.query_row(
        "SELECT rules_hash FROM verdict_normalization_rules \
         WHERE normalization_version = 'verdict-normalization/v1'",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

/// 复用 1A `create_task` 建立 task + 不可变 workspace binding（workspace_instance_id=ws-inst-1）。
fn setup_task(conn: &mut Connection, task_id: &str) {
    let ws = WorkspaceCaptureInput {
        workspace_id: 1,
        daemon_workspace_id: 42,
        workspace_instance_id: "ws-inst-1".to_string(),
        client_view_root_hash: "client-view-hash".to_string(),
        host_real_root_hash: "host-root-hash".to_string(),
        workspace_manifest_payload_json: "{\"kind\":\"a\"}".to_string(),
        workspace_manifest_hash: "manifest-a".to_string(),
        created_by: "test-creator".to_string(),
    };
    let input = CreateTaskInput {
        task_id: task_id.to_string(),
        title: format!("task-{task_id}"),
        description: "desc".to_string(),
        creator: "test-creator".to_string(),
    };
    create_task(
        conn,
        &frozen(),
        &CreateLedgerKey {
            workspace_instance_id: "ws-inst-1".to_string(),
            method: "task.create".to_string(),
            request_id: format!("create-{task_id}"),
        },
        &input,
        &ws,
    )
    .expect("setup create_task 应成功");
}

/// 复用 1B `set_task_contract` 建立 lineage + revision；返回 revision id。
fn setup_contract(conn: &mut Connection, task_id: &str, role: &str) -> String {
    let payload = ContractPayload {
        role: role.to_string(),
        skill_id: "skill-1".to_string(),
        skill_version: "1.0".to_string(),
        prompt_template_id: "pt-1".to_string(),
        prompt_hash: "ph-1".to_string(),
        allowed_paths: vec!["src/".to_string()],
        forbidden_paths: vec!["target/".to_string()],
        commands: vec!["echo".to_string()],
        acceptance_checks: vec!["pass".to_string()],
        required_evidence: vec!["log".to_string()],
        handoff_to: String::new(),
        independence: serde_json::json!({
            "different_agent_instance_from": [],
            "different_session_from": ["reviewer"],
            "max_tokens": 100,
        }),
    };
    let resp = set_task_contract(
        conn,
        &frozen(),
        &ContractLedgerKey {
            workspace_instance_id: "ws-inst-1".to_string(),
            method: "task.contract_set".to_string(),
            request_id: format!("contract-{task_id}-{role}"),
        },
        &SetContractInput {
            task_id: task_id.to_string(),
            contract: payload,
            created_by: "test-owner".to_string(),
        },
    )
    .expect("setup contract_set 应成功");
    resp["role_contract_revision_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// 插入 Task Contract 三元组行，并绑定 `verdict-normalization/v1`。
fn setup_task_contract(conn: &Connection, task_id: &str, contract_id: &str) {
    let norm_hash = seeded_norm_hash(conn);
    conn.execute(
        "INSERT INTO task_contract_revisions \
         (contract_id, revision, contract_hash, profile, task_id, workspace_id, \
          envelope_payload, created_at, created_by, \
          normalization_version, normalization_rules_hash) \
         VALUES (?1, 1, 'sha256:task-1', 'review', ?2, 1, '{\"objective\":\"t\"}', 0.0, 'test', \
                 'verdict-normalization/v1', ?3)",
        rusqlite::params![contract_id, task_id, norm_hash],
    )
    .unwrap();
}

/// 插入 active lease（role = 持有角色；expires_at 未来值）。
#[allow(clippy::too_many_arguments)]
fn setup_lease(
    conn: &Connection,
    lease_id: &str,
    role: &str,
    token: &str,
    counter: i64,
    agent: &str,
    session: &str,
    model: &str,
    expires_at: f64,
) {
    setup_lease_in_workspace(
        conn, 1, lease_id, role, token, counter, agent, session, model, expires_at,
    );
}

/// 插入一个可指定 workspace 的 active lease，用于验证历史 workspace 绝不污染
/// 当前 task binding 的派工投影。
#[allow(clippy::too_many_arguments)]
fn setup_lease_in_workspace(
    conn: &Connection,
    workspace_id: i64,
    lease_id: &str,
    role: &str,
    token: &str,
    counter: i64,
    agent: &str,
    session: &str,
    model: &str,
    expires_at: f64,
) {
    conn.execute(
        "INSERT INTO task_leases \
         (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id, token_hash, \
          fencing_counter, acquired_at, expires_at, status) \
         VALUES (?1, ?2, 't-1', ?3, ?4, ?5, ?6, ?7, ?8, 0.0, ?9, 'active')",
        rusqlite::params![
            workspace_id,
            lease_id,
            role,
            agent,
            session,
            model,
            sha256_hex(token.as_bytes()),
            counter,
            expires_at,
        ],
    )
    .unwrap();
}

/// 插入一个属于 task 的步骤。
fn setup_step(conn: &Connection, task_id: &str, step_id: i64, action: &str, status: &str) {
    conn.execute(
        "INSERT INTO task_steps \
         (id, task_id, step_index, action, status, result, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, '', 0.0)",
        rusqlite::params![step_id, task_id, step_id, action, status],
    )
    .unwrap();
}

fn claim_key(request_id: &str) -> ClaimLedgerKey {
    ClaimLedgerKey {
        workspace_instance_id: "ws-inst-1".to_string(),
        method: "task.claim".to_string(),
        request_id: request_id.to_string(),
    }
}

/// 建立 claim 到 step（创建 verified binding；claim 不创建 lease）。
fn setup_binding(conn: &mut Connection, task_id: &str, step_id: &str, rcr_id: &str, request_id: &str) {
    setup_binding_with_remediation(conn, task_id, step_id, rcr_id, request_id, "");
}

/// 建立 claim 到 step（可携带 remediation_step_id；claim 不创建 lease）。
fn setup_binding_with_remediation(
    conn: &mut Connection,
    task_id: &str,
    step_id: &str,
    rcr_id: &str,
    request_id: &str,
    remediation_step_id: &str,
) {
    claim_step(
        conn,
        &frozen(),
        &claim_key(request_id),
        &ClaimStepInput {
            task_id: task_id.to_string(),
            step_id: step_id.to_string(),
            role_contract_revision_id: rcr_id.to_string(),
            remediation_step_id: remediation_step_id.to_string(),
            created_by: "test-claimer".to_string(),
        },
    )
    .expect("setup claim 应成功");
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
        .unwrap()
}

fn set_task_status(conn: &Connection, task_id: &str, status: &str) {
    conn.execute(
        "UPDATE tasks SET status = ?1 WHERE id = ?2",
        rusqlite::params![status, task_id],
    )
    .unwrap();
}

// ---------------------------------------------------------------------------
// §6 核心场景
// ---------------------------------------------------------------------------

#[test]
fn unclaimed_executor_step_ready_claim() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-1");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("CLAIM"));
    assert_eq!(resp["required_role"], serde_json::json!("executor"));
    assert_eq!(
        resp["authorization"]["lease_role"],
        serde_json::json!("implementer"),
        "executor governance work must advertise the concrete runtime lease role"
    );
    assert_eq!(resp["lifecycle_status"], serde_json::json!("open"));
    assert_eq!(resp["workflow_status"], serde_json::json!("queued"));
    assert_eq!(resp["review"]["state"], serde_json::json!("not_in_review"));
    assert_eq!(resp["step_id"], serde_json::json!("1"));
    assert_eq!(resp["routing"]["next_role"], serde_json::json!("executor"));
    assert_eq!(resp["routing"]["next_action"], serde_json::json!("claim_current_step"));
    assert_eq!(resp["routing"]["origin_kind"], serde_json::json!("system_evaluator"));
    assert!(resp.get("from_role").is_none(), "不得输出 from_role");
    let ns = &resp["next_session"];
    assert_eq!(ns["role"], serde_json::json!("executor"));
    assert_eq!(ns["step_id"], serde_json::json!("1"));
    assert_eq!(ns["must_be_new_session"], serde_json::json!(false));
    assert_eq!(resp["revision_hint"], serde_json::Value::Null);
    // 任意查询零写入：无 lease、无事件（§6 L612）。
    assert_eq!(count(&conn, "task_leases"), 0);
    assert_eq!(count(&conn, "task_events"), 0);
}

#[test]
fn active_lease_yields_waiting_without_token() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-1");
    setup_lease(&conn, "L-1", "executor", "token-1", 1, "agent-1", "sess-1", "model-1", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("WAITING"));
    assert_eq!(resp["action"], serde_json::json!("WAIT"));
    assert_eq!(resp["workflow_status"], serde_json::json!("execution_in_progress"));
    assert_eq!(resp["routing"]["next_role"], serde_json::Value::Null);
    assert_eq!(resp["next_session"], serde_json::Value::Null);
    let body = serde_json::to_string(&resp).unwrap();
    assert!(!body.contains("token-1"), "不得泄露 lease token");
}

#[test]
fn active_lease_from_another_workspace_does_not_block_bound_task() {
    // task t-1 的不可变 binding 是 workspace=1。历史/错误 workspace=2 的
    // 同 task lease 只能保留作审计，不能让当前 executor 投影变成 WAITING。
    let mut conn = fresh_db();
    conn.execute(
        "INSERT INTO workspaces (id, name, root_path, created_at) VALUES (2, 'ws-2', '/tmp/ws-2', 0.0)",
        [],
    )
    .unwrap();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-cross-workspace");
    setup_lease_in_workspace(
        &conn,
        2,
        "L-history-ws-2",
        "executor",
        "token-history-ws-2",
        1,
        "agent-history",
        "sess-history",
        "model-history",
        1e18,
    );

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("CLAIM"));
    assert_eq!(resp["required_role"], serde_json::json!("executor"));
}

fn setup_claimed_assignment(
    conn: &mut Connection,
    step_id: &str,
    role: &str,
    heartbeat_at: f64,
) {
    let tx = conn.unchecked_transaction().unwrap();
    queue_assignment(
        &tx,
        "t-1",
        Some(step_id),
        role,
        "test-assignment",
        None,
        "test-actor",
        "test-session",
        1,
        heartbeat_at,
    )
    .unwrap();
    claim_assignment(
        &tx,
        "t-1",
        Some(step_id),
        role,
        "test-agent",
        "test-session",
        "test-model",
        "test-assignment",
        "test-actor",
        false,
        2,
        heartbeat_at,
    )
    .unwrap();
    tx.commit().unwrap();
}

#[test]
fn orphaned_in_progress_step_without_claimed_assignment_is_ready_to_reclaim() {
    // 一次中断可能只留下 step=in_progress。没有 durable claimed assignment 不能
    // 伪装成 holder，next-action 必须允许 task.claim 的原子恢复路径继续推进。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "in_progress");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-orphan-step");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("CLAIM"));
}

#[test]
fn fresh_claimed_assignment_keeps_in_progress_step_waiting() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "in_progress");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-fresh-assignment");
    setup_claimed_assignment(&mut conn, "1", "executor", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("WAITING"));
    assert_eq!(resp["action"], serde_json::json!("WAIT"));
}

#[test]
fn stale_claimed_assignment_is_ready_for_atomic_takeover() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "in_progress");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-stale-assignment");
    setup_claimed_assignment(&mut conn, "1", "executor", 0.0);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("CLAIM"));
}

#[test]
fn review_with_reviewer_lease_yields_review_not_waiting() {
    // 修复 reviewer_blocked：review 状态下若 active lease 由 reviewer 持有，
    // recheck 应继续评审（READY/REVIEW），而非弹回 WAITING/wait_for_current_lease。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "reviewer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-1");
    set_task_status(&conn, "t-1", "review");
    setup_lease(&conn, "L-1", "reviewer", "token-1", 1, "agent-1", "sess-1", "model-1", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("REVIEW"));
    assert_eq!(resp["required_role"], serde_json::json!("reviewer"));
    assert_ne!(resp["decision"], serde_json::json!("WAITING"));
}

#[test]
fn review_with_non_reviewer_lease_projects_review_pending() {
    // REQ-GATE-HOLDER-REPORT（AC-1 / AC-2）：
    // review 状态下若 active lease 由非 reviewer 持有（如执行侧残留），路由仍是
    // WAITING/wait_for_current_lease，但投影不能落到 governance_blocked —— 那种判定会让
    // `_governance_gate` 连持有者自己的 `task report` 都拒绝，标准 claim→report 链路自锁。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "reviewer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-1");
    set_task_status(&conn, "t-1", "review");
    setup_lease(&conn, "L-1", "executor", "token-1", 1, "agent-1", "sess-1", "model-1", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    // 路由不变：仍是在等当前租约释放。
    assert_eq!(resp["decision"], serde_json::json!("WAITING"));
    assert_eq!(resp["action"], serde_json::json!("WAIT"));
    assert_eq!(
        resp["routing"]["next_action"],
        serde_json::json!("wait_for_current_lease")
    );
    // 只修状态命名：租约在途属正常生命周期，不等于治理阻塞。
    assert_eq!(resp["workflow_status"], serde_json::json!("review_pending"));
    assert_ne!(
        resp["workflow_status"],
        serde_json::json!("governance_blocked")
    );
}

#[test]
fn review_wait_card_carries_contract_projection() {
    // REQ-GAP（2026-12-07 W9 复审）：review 态存在非 reviewer 角色 active lease 时，
    // WAIT 卡此前把 task_contract/role_contract 置空；客户端会把投影省略误判为合同缺失，
    // 进而触发错误的 contract-bootstrap。治理库实际齐全（Task Contract rev1 + Role
    // Contract lineage/binding），因此 WAIT 卡必须与 review/adjudication 卡一致携带投影。
    // 该用例固化真实形态：lineage 以治理角色 executor 登记，残留 lease 用 runtime 角色 implementer。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "executor");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-wait-projection");
    set_task_status(&conn, "t-1", "review");
    setup_lease(&conn, "L-1", "implementer", "token-1", 1, "agent-1", "sess-1", "model-1", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    // WAIT 语义与结论不变：仍是等当前租约释放。
    assert_eq!(resp["decision"], serde_json::json!("WAITING"));
    assert_eq!(resp["action"], serde_json::json!("WAIT"));
    assert_eq!(
        resp["routing"]["next_action"],
        serde_json::json!("wait_for_current_lease")
    );
    assert_eq!(resp["workflow_status"], serde_json::json!("review_pending"));
    // 契约投影必须非空，且与治理库中的真实记录一致。
    assert!(
        resp["task_contract"].is_object(),
        "WAIT 卡必须携带 Task Contract 投影，不得置空: {resp}"
    );
    assert_eq!(resp["task_contract"]["id"], serde_json::json!("tc-t-1"));
    assert_eq!(resp["task_contract"]["revision"], serde_json::json!(1));
    assert!(
        resp["role_contract"].is_object(),
        "WAIT 卡必须携带持有角色的 Role Contract 投影，不得置空: {resp}"
    );
    assert_eq!(resp["role_contract"]["revision_id"], serde_json::json!(rcr));
    // 既有 reason 文案不变：合同可解析时不得追加截断标记。
    let reasons = resp["blocking_reasons"]
        .as_array()
        .expect("blocking_reasons 必存在");
    assert_eq!(reasons.len(), 1, "合同可解析时不得追加截断标记: {reasons:?}");
    assert!(!serde_json::to_string(&resp).unwrap().contains("token-1"));
}

#[test]
fn review_wait_card_marks_truncated_projection_when_role_contract_missing() {
    // fail-closed 例外分支：持有角色在治理库中确实没有可验证 lineage 时，不得伪造契约，
    // 必须在 blocking_reasons 显式标记 projection_truncated，供客户端区分"缺合同"与"投影截断"。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "reviewer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-wait-truncated");
    set_task_status(&conn, "t-1", "review");
    setup_lease(&conn, "L-1", "implementer", "token-1", 1, "agent-1", "sess-1", "model-1", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("WAITING"));
    assert!(resp["task_contract"].is_object(), "Task Contract 仍应投影");
    assert_eq!(
        resp["role_contract"],
        serde_json::Value::Null,
        "不得伪造不存在的 Role Contract"
    );
    let reasons = resp["blocking_reasons"]
        .as_array()
        .expect("blocking_reasons 必存在");
    assert!(
        reasons.iter().any(|item| item
            .as_str()
            .map(|text| text.contains("projection_truncated: role_contract"))
            .unwrap_or(false)),
        "缺失 Role Contract 时必须在 blocking_reasons 标记投影截断: {reasons:?}"
    );
}

#[test]
fn review_without_contract_still_governance_blocked() {
    // REQ-GATE-HOLDER-REPORT（AC-4 反向不放松）：本修复不得把"缺合同的裸卡"洗白。
    // 无 Task/Role Contract 时仍是 BLOCKED/NONE，投影保持 governance_blocked。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    set_task_status(&conn, "t-1", "review");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("BLOCKED"));
    assert_eq!(resp["action"], serde_json::json!("NONE"));
    assert_eq!(
        resp["workflow_status"],
        serde_json::json!("governance_blocked")
    );
}

#[test]
fn review_without_verdict_ready_review() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_contract(&mut conn, "t-1", "reviewer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-1");
    set_task_status(&conn, "t-1", "review");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("REVIEW"));
    assert_eq!(resp["lifecycle_status"], serde_json::json!("review"));
    assert_eq!(resp["workflow_status"], serde_json::json!("review_pending"));
    assert_eq!(resp["review"]["state"], serde_json::json!("pending"));
    assert_eq!(resp["required_role"], serde_json::json!("reviewer"));
    assert_eq!(resp["routing"]["next_role"], serde_json::json!("reviewer"));
    let ns = &resp["next_session"];
    assert_eq!(ns["role"], serde_json::json!("reviewer"));
    assert_eq!(ns["must_be_new_session"], serde_json::json!(true));
    assert_eq!(count(&conn, "task_verdict_events"), 0, "evaluate 不写 verdict ledger");
}

// ---------------------------------------------------------------------------
// reviewer BLOCKED / PASS 场景（使用领域 submit_verdict 构造有效 verdict）
// ---------------------------------------------------------------------------

struct ReviewBase {
    rcr_id: String,
    rcr_revision: i64,
    rcr_hash: String,
    tc_id: String,
}

/// 建立 review 前置：task + 全部 lineage（implementer/reviewer/executor/adjudicator）+
/// task contract + step + step binding + reviewer lease。返回 step 的 Role Contract 三元组。
fn setup_review_base(conn: &mut Connection) -> ReviewBase {
    setup_task(conn, "t-1");
    let rcr_id = setup_contract(conn, "t-1", "implementer");
    setup_contract(conn, "t-1", "reviewer");
    setup_contract(conn, "t-1", "executor");
    setup_contract(conn, "t-1", "adjudicator");
    let (rcr_revision, rcr_hash): (i64, String) = conn
        .query_row(
            "SELECT revision, role_contract_hash FROM role_contract_revisions \
             WHERE role_contract_revision_id = ?1",
            [&rcr_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let tc_id = "tc-t-1".to_string();
    setup_task_contract(conn, "t-1", &tc_id);
    setup_step(conn, "t-1", 1, "implement", "pending");
    setup_binding(conn, "t-1", "1", &rcr_id, "req-c-1");
    setup_lease(conn, "L-1", "reviewer", "token-1", 1, "agent-1", "sess-1", "model-1", 1e18);
    ReviewBase { rcr_id, rcr_revision, rcr_hash, tc_id }
}

fn verdict_key(request_id: &str) -> VerdictLedgerKey {
    VerdictLedgerKey {
        workspace_instance_id: "ws-inst-1".to_string(),
        method: "verdict.submit".to_string(),
        request_id: request_id.to_string(),
    }
}

fn review_input(base: &ReviewBase, overall: &str) -> VerdictInput {
    VerdictInput {
        task_id: "t-1".to_string(),
        step_id: "1".to_string(),
        overall: overall.to_string(),
        phase: "blind_first_pass".to_string(),
        clause_results: "[]".to_string(),
        findings: "[]".to_string(),
        task_contract: ContractTriple {
            id: base.tc_id.clone(),
            revision: 1,
            hash: "sha256:task-1".to_string(),
        },
        role_contract: ContractTriple {
            id: base.rcr_id.clone(),
            revision: base.rcr_revision,
            hash: base.rcr_hash.clone(),
        },
        amendment_ref: String::new(),
        snapshot_id: "snap-1".to_string(),
        view_manifest_hash: "manifest-1".to_string(),
        attestation: "attest-1".to_string(),
        acting_role: "reviewer".to_string(),
        agent_id: "agent-1".to_string(),
        session_id: "sess-1".to_string(),
        model_id: "model-1".to_string(),
        lease_token: "token-1".to_string(),
        fencing_counter: 1,
        created_by: "test-reviewer".to_string(),
    }
}

/// 提交 verdict 后释放 reviewer lease，并把 task 置为 review。
fn enter_review_with_verdict(conn: &mut Connection, base: &ReviewBase, overall: &str) -> String {
    let resp = submit_verdict(
        conn,
        &frozen(),
        &verdict_key(&format!("v-{overall}")),
        &review_input(base, overall),
    )
    .expect("submit verdict 应成功");
    let verdict_id = resp["verdict_id"].as_str().unwrap().to_string();
    conn.execute(
        "UPDATE task_leases SET status = 'released' WHERE lease_id = 'L-1'",
        [],
    )
    .unwrap();
    set_task_status(conn, "t-1", "review");
    verdict_id
}

#[test]
fn reviewer_blocked_yields_revise_with_readonly_hint() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "block");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("REVISE"));
    assert_eq!(resp["required_role"], serde_json::json!("executor"));
    assert_eq!(resp["routing"]["next_role"], serde_json::json!("executor"));
    assert_eq!(resp["workflow_status"], serde_json::json!("remediation_pending"));
    assert_eq!(resp["review"]["state"], serde_json::json!("blocked"));
    assert_eq!(resp["review"]["verdict_id"], serde_json::json!(verdict_id));
    assert_eq!(resp["review"]["findings_count"], serde_json::json!(0));
    let ns = &resp["next_session"];
    assert_eq!(ns["role"], serde_json::json!("executor"));
    assert_eq!(ns["must_be_new_session"], serde_json::json!(false));
    let hint = &resp["revision_hint"];
    assert_eq!(hint["source_verdict_id"], serde_json::json!(verdict_id));
    // 旧 verdict 不改写、evaluate 不追加事件（§6 L589）。
    assert_eq!(count(&conn, "task_verdict_events"), 1);
}

#[test]
fn completed_provenance_bound_remediation_returns_to_reviewer() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "block");

    conn.execute(
        "INSERT INTO task_steps (id, task_id, step_index, action, target_file, status, result, created_at, completed_at)
         VALUES ('S-remediation-1', 't-1', 2, 'fix_defect', 'src/', 'done', ?1, 10.0, 10.0)",
        [serde_json::json!({"source_verdict_id": verdict_id}).to_string()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO task_events
         (task_id, from_status, to_status, reason_code, reason, actor_identity,
          agent_session_id, role, monotonic_seq, authoritative_timestamp, request_id, step_id)
         VALUES ('t-1', 'in_progress', 'review', 'reported', 'remediation complete',
                 'executor-1', 'executor-session-1', 'implementer', 20, 20.0,
                 'report-remediation-1', 'S-remediation-1')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO task_events
         (task_id, from_status, to_status, reason_code, reason, actor_identity,
          agent_session_id, role, monotonic_seq, authoritative_timestamp)
         VALUES ('t-1', 'review', 'review', 'handoff_structured', ?1,
                 'executor-1', 'executor-session-1', 'executor', 21, 21.0)",
        [serde_json::json!({
            "from_role": "executor",
            "outcome": "executor_ready_for_review",
            "next_role": "reviewer",
            "step_id": "S-remediation-1",
            "report_request_id": "report-remediation-1"
        })
        .to_string()],
    )
    .unwrap();

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("REVIEW"));
    assert_eq!(resp["required_role"], serde_json::json!("reviewer"));
    assert_eq!(resp["workflow_status"], serde_json::json!("review_pending"));
    assert_eq!(resp["review"]["state"], serde_json::json!("pending"));
}

#[test]
fn reviewer_pass_yields_adjudicate_with_reviewer_lease_role() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    enter_review_with_verdict(&mut conn, &base, "pass");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
    assert_eq!(resp["required_role"], serde_json::json!("adjudicator"));
    assert_eq!(resp["workflow_status"], serde_json::json!("adjudication_pending"));
    assert_eq!(resp["review"]["state"], serde_json::json!("passed"));
    assert!(resp["review"]["verdict_id"].as_str().is_some());
    // Adjudicator 执行 apply/close 的 acting role=adjudicator，lease role=reviewer（§3.1）。
    assert_eq!(resp["authorization"]["lease_role"], serde_json::json!("reviewer"));
    let ns = &resp["next_session"];
    assert_eq!(ns["role"], serde_json::json!("adjudicator"));
    assert_eq!(ns["must_be_new_session"], serde_json::json!(true));
}

// REQ-GOV-STEPLESS-CLOSE（评估器第四入口收敛，R3-N2）：stepless（task_steps 为空）
// 任务的 task-level verdict（step_id 空串入账，与 collab verdict 侧存储约定一致）在
// lease 释放后必须投影为 READY/ADJUDICATE，不得再落 governance_blocked 误导派工。
// verdict 行的完整 provenance 由 collab 提交路径门禁把关，本用例聚焦评估器投影臂。
#[test]
fn stepless_pass_verdict_yields_adjudicate_not_governance_blocked() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_contract(&mut conn, "t-1", "implementer");
    setup_contract(&mut conn, "t-1", "reviewer");
    setup_contract(&mut conn, "t-1", "executor");
    setup_contract(&mut conn, "t-1", "adjudicator");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    // 0 步骤任务：不建 step、不建 binding。
    set_task_status(&conn, "t-1", "review");
    let norm_hash = seeded_norm_hash(&conn);
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, phase, \
          view_manifest_hash, snapshot_id, reviewer_identity, clause_results, findings, \
          overall, attestation, amendment_ref, submitted_at, workspace_id, step_id, \
          canonicalization_version, canonicalization_rules_hash, \
          normalization_version, normalization_rules_hash) \
         VALUES ('V-STEPLESS-PASS', 't-1', 'tc-t-1', 1, 'sha256:task-1', 'blind_first_pass', \
                 'manifest-1', 'snap-1', ?1, '[]', '[]', 'pass', 'stepless task-level review', \
                 '', 10.0, 1, '', 'role-contract-c14n/v1', 'sha256:rc', \
                 'verdict-normalization/v1', ?2)",
        rusqlite::params![
            serde_json::json!({
                "agent_id": "agent-1",
                "session_id": "sess-1",
                "model_id": "model-1",
                "role": "independent_reviewer",
            })
            .to_string(),
            norm_hash,
        ],
    )
    .unwrap();
    let step_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM task_steps WHERE task_id = 't-1'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(step_count, 0, "夹具必须是 stepless 任务");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
    assert_eq!(resp["workflow_status"], serde_json::json!("adjudication_pending"));
    assert_eq!(resp["review"]["state"], serde_json::json!("passed"));
    assert_eq!(resp["review"]["verdict_id"], serde_json::json!("V-STEPLESS-PASS"));
}

// 负例（fail-closed 不回退）：stepless 任务 verdict 携带非空 step_id（伪造 step 引用）
// 仍被评估器拒绝，投影保持 governance_blocked。
#[test]
fn stepless_task_with_forged_step_id_verdict_stays_governance_blocked() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_contract(&mut conn, "t-1", "implementer");
    setup_contract(&mut conn, "t-1", "reviewer");
    setup_contract(&mut conn, "t-1", "executor");
    setup_contract(&mut conn, "t-1", "adjudicator");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    set_task_status(&conn, "t-1", "review");
    let norm_hash = seeded_norm_hash(&conn);
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, phase, \
          view_manifest_hash, snapshot_id, reviewer_identity, clause_results, findings, \
          overall, attestation, amendment_ref, submitted_at, workspace_id, step_id, \
          canonicalization_version, canonicalization_rules_hash, \
          normalization_version, normalization_rules_hash) \
         VALUES ('V-STEPLESS-BOGUS', 't-1', 'tc-t-1', 1, 'sha256:task-1', 'blind_first_pass', \
                 'manifest-1', 'snap-1', ?1, '[]', '[]', 'pass', 'forged step reference', \
                 '', 10.0, 1, 'S-FAKE-STEP', 'role-contract-c14n/v1', 'sha256:rc', \
                 'verdict-normalization/v1', ?2)",
        rusqlite::params![
            serde_json::json!({
                "agent_id": "agent-1",
                "session_id": "sess-1",
                "model_id": "model-1",
                "role": "independent_reviewer",
            })
            .to_string(),
            norm_hash,
        ],
    )
    .unwrap();

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("BLOCKED"));
    assert_eq!(resp["action"], serde_json::json!("NONE"));
    assert_eq!(
        resp["workflow_status"],
        serde_json::json!("governance_blocked")
    );
}

// ---------------------------------------------------------------------------
// REQ-15：adjudicator_returned 消费旧 PASS 后不得遮蔽新 Reviewer 派工
// （事件链 24169 PASS → 24172 裁决退回 → 24180 整改上报 → 24182 Reviewer 入队
//   → 24183 正式交接；next_action 必须投影 READY/REVIEW 而非 ADJUDICATE）
// ---------------------------------------------------------------------------

/// 按 task_collab_lifecycle.rs 治理退回的真实 metadata 形状插入 fix_defect step。
fn insert_remediation_step(
    conn: &Connection,
    task_id: &str,
    step_id: &str,
    step_index: i64,
    status: &str,
    metadata: serde_json::Value,
) {
    conn.execute(
        "INSERT INTO task_steps \
         (id, task_id, step_index, action, target_file, status, result, created_at, completed_at) \
         VALUES (?1, ?2, ?3, 'fix_defect', 'src/', ?4, ?5, 10.0, ?6)",
        rusqlite::params![
            step_id,
            task_id,
            step_index,
            status,
            metadata.to_string(),
            if status == "done" { Some(10.0) } else { None },
        ],
    )
    .unwrap();
}

/// 插入 'reported' 事件（executor 完成 remediation 后上报）。
fn insert_reported_event(
    conn: &Connection,
    task_id: &str,
    step_id: &str,
    request_id: &str,
    ts: f64,
    seq: i64,
) {
    conn.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          agent_session_id, role, monotonic_seq, authoritative_timestamp, request_id, step_id) \
         VALUES (?1, 'in_progress', 'review', 'reported', 'remediation complete', \
                 'executor-1', 'executor-session-1', 'implementer', ?2, ?3, ?4, ?5)",
        rusqlite::params![task_id, seq, ts, request_id, step_id],
    )
    .unwrap();
}

/// 插入 'handoff_structured' 事件（executor → reviewer 正式交接）。
fn insert_handoff_event(
    conn: &Connection,
    task_id: &str,
    envelope: serde_json::Value,
    ts: f64,
    seq: i64,
) {
    conn.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          agent_session_id, role, monotonic_seq, authoritative_timestamp) \
         VALUES (?1, 'review', 'review', 'handoff_structured', ?2, \
                 'executor-1', 'executor-session-1', 'executor', ?3, ?4)",
        rusqlite::params![task_id, envelope.to_string(), seq, ts],
    )
    .unwrap();
}

/// 完整 adjudicator_returned 整改闭环：done 的 fix_defect step（metadata 以
/// source_outcome=adjudicator_returned 绑定来源 verdict）+ 'reported' 事件 +
/// 'handoff_structured' 事件（executor_ready_for_review 回 reviewer）。
fn insert_completed_adjudicator_returned_chain(
    conn: &Connection,
    verdict_id: &str,
    step_id: &str,
    step_index: i64,
) {
    insert_remediation_step(
        conn,
        "t-1",
        step_id,
        step_index,
        "done",
        serde_json::json!({
            "remediation_of_step_id": "1",
            "source_outcome": "adjudicator_returned",
            "source_verdict_id": verdict_id,
            "source_findings": [],
            "source_handoff_event_id": format!("he-{step_id}"),
            "source_handoff_request_id": format!("req-return-{step_id}"),
        }),
    );
    insert_reported_event(conn, "t-1", step_id, &format!("report-{step_id}"), 20.0, 20);
    insert_handoff_event(
        conn,
        "t-1",
        serde_json::json!({
            "from_role": "executor",
            "outcome": "executor_ready_for_review",
            "next_role": "reviewer",
            "step_id": step_id,
            "report_request_id": format!("report-{step_id}"),
        }),
        21.0,
        21,
    );
}

/// 直接入账一条后续轮次 verdict（聚焦评估器投影；provenance 字段齐全：
/// step_id 指向真实 step、snapshot/manifest 非空、workspace 一致、identity 完整）。
fn insert_round_verdict(
    conn: &Connection,
    verdict_id: &str,
    overall: &str,
    snapshot_id: &str,
    submitted_at: f64,
) {
    let norm_hash = seeded_norm_hash(conn);
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, phase, \
          view_manifest_hash, snapshot_id, reviewer_identity, clause_results, findings, \
          overall, attestation, amendment_ref, submitted_at, workspace_id, step_id, \
          canonicalization_version, canonicalization_rules_hash, \
          normalization_version, normalization_rules_hash) \
         VALUES (?1, 't-1', 'tc-t-1', 1, 'sha256:task-1', 'blind_first_pass', \
                 'manifest-1', ?2, ?3, '[]', '[]', ?4, 'later round', '', ?5, 1, '1', \
                 'role-contract-c14n/v1', 'sha256:rc', 'verdict-normalization/v1', ?6)",
        rusqlite::params![
            verdict_id,
            snapshot_id,
            serde_json::json!({
                "agent_id": "agent-1",
                "session_id": "sess-1",
                "model_id": "model-1",
                "role": "independent_reviewer",
            })
            .to_string(),
            overall,
            submitted_at,
            norm_hash,
        ],
    )
    .unwrap();
}

/// 核心修复用例（AC1/AC2）：原 PASS 已被 adjudicator_returned 整改闭环完整消费
/// （done step + reported + handoff_structured 回 reviewer）时，next_action 必须
/// 投影 READY/REVIEW（新 Reviewer 派工），不得继续投影 ADJUDICATE 遮蔽评审轮。
#[test]
fn adjudicator_returned_pass_with_completed_remediation_returns_to_reviewer() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");

    // 24172 裁决退回 → 24180 整改上报 → 24183 正式交接（同型隔离重放，
    // source_findings 为空数组、整改/上报/交接事件与来源 verdict 真实关联）。
    insert_completed_adjudicator_returned_chain(&conn, &verdict_id, "S-remediation-1", 2);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("REVIEW"));
    assert_eq!(resp["required_role"], serde_json::json!("reviewer"));
    assert_eq!(resp["workflow_status"], serde_json::json!("review_pending"));
    assert_eq!(resp["review"]["state"], serde_json::json!("pending"));
    assert_eq!(resp["routing"]["next_role"], serde_json::json!("reviewer"));
    let ns = &resp["next_session"];
    assert_eq!(ns["role"], serde_json::json!("reviewer"));

    // AC2：重复读投影稳定且无写入（原 PASS 留作历史，ledger 不增行）。
    let verdicts_before = count(&conn, "task_verdict_events");
    let events_before = count(&conn, "task_events");
    let resp2 = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("重复 evaluate 应成功");
    assert_eq!(resp2["action"], serde_json::json!("REVIEW"));
    assert_eq!(count(&conn, "task_verdict_events"), verdicts_before);
    assert_eq!(count(&conn, "task_events"), events_before);
}

/// AC2/AC3：新独立 PASS（与旧 PASS 相同 snapshot 值）无对应整改闭环 → 仍投影
/// ADJUDICATE。检测必须按 verdict 逐条判定，禁止按 snapshot 值判定。
#[test]
fn new_independent_pass_with_same_snapshot_projects_adjudicate() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");
    insert_completed_adjudicator_returned_chain(&conn, &verdict_id, "S-remediation-1", 2);

    insert_round_verdict(&conn, "V-round-2", "pass", "snap-1", 30.0);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
    assert_eq!(resp["required_role"], serde_json::json!("adjudicator"));
    assert_eq!(resp["workflow_status"], serde_json::json!("adjudication_pending"));
    assert_eq!(resp["review"]["verdict_id"], serde_json::json!("V-round-2"));
}

/// AC1/AC3：新独立 PASS（不同 snapshot 值）同样投影 ADJUDICATE——snapshot 异同
/// 不参与消费判定。
#[test]
fn new_independent_pass_with_different_snapshot_projects_adjudicate() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");
    insert_completed_adjudicator_returned_chain(&conn, &verdict_id, "S-remediation-1", 2);

    insert_round_verdict(&conn, "V-round-2", "pass", "snap-2", 30.0);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
    assert_eq!(resp["review"]["verdict_id"], serde_json::json!("V-round-2"));
}

/// AC3 二次退回：第二轮新 PASS 再次被 adjudicator_returned 消费且整改闭环完整
/// → 再次投影 READY/REVIEW（各轮只由真实关联的 verdict/整改/上报/交接区分）。
#[test]
fn second_adjudicator_return_consumes_new_pass_and_returns_to_reviewer() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");
    insert_completed_adjudicator_returned_chain(&conn, &verdict_id, "S-remediation-1", 2);

    insert_round_verdict(&conn, "V-round-2", "pass", "snap-1", 30.0);
    insert_completed_adjudicator_returned_chain(&conn, "V-round-2", "S-remediation-2", 3);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("REVIEW"));
    assert_eq!(resp["required_role"], serde_json::json!("reviewer"));
    assert_eq!(resp["workflow_status"], serde_json::json!("review_pending"));
}

/// AC3 来源缺失错绑：remediation metadata 绑定的是另一个（不存在的）verdict，
/// 有效 PASS 未被消费 → 保持 ADJUDICATE，不得误开评审轮。
#[test]
fn remediation_bound_to_other_verdict_does_not_consume_pass() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");
    insert_completed_adjudicator_returned_chain(&conn, "V-other-task-verdict", "S-remediation-1", 2);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
    // 旧 PASS 未被消费，仍是驱动 ADJUDICATE 的有效 verdict。
    assert_eq!(resp["review"]["verdict_id"], serde_json::json!(verdict_id));
}

/// AC3 错绑：remediation metadata 的 source_outcome 是 reviewer_blocked（BLOCK
/// verdict 的退回语义）却指向 PASS verdict——reviewer_blocked 不消费 PASS →
/// 保持 ADJUDICATE。
#[test]
fn reviewer_blocked_outcome_remediation_does_not_consume_pass() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");

    insert_remediation_step(
        &conn,
        "t-1",
        "S-remediation-1",
        2,
        "done",
        serde_json::json!({
            "remediation_of_step_id": "1",
            "source_outcome": "reviewer_blocked",
            "source_verdict_id": verdict_id,
            "source_findings": [],
            "source_handoff_event_id": "he-1",
            "source_handoff_request_id": "req-return-1",
        }),
    );
    insert_reported_event(&conn, "t-1", "S-remediation-1", "report-remediation-1", 20.0, 20);
    insert_handoff_event(
        &conn,
        "t-1",
        serde_json::json!({
            "from_role": "executor",
            "outcome": "executor_ready_for_review",
            "next_role": "reviewer",
            "step_id": "S-remediation-1",
            "report_request_id": "report-remediation-1",
        }),
        21.0,
        21,
    );

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
}

/// AC3 未完成步骤：remediation step 尚未 done（证据链不完整）→ 旧 PASS 不被
/// 消费，保持 ADJUDICATE（fail closed，不凭半截证据重开评审轮）。
#[test]
fn incomplete_remediation_step_does_not_consume_pass() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");

    insert_remediation_step(
        &conn,
        "t-1",
        "S-remediation-1",
        2,
        "pending",
        serde_json::json!({
            "remediation_of_step_id": "1",
            "source_outcome": "adjudicator_returned",
            "source_verdict_id": verdict_id,
            "source_findings": [],
            "source_handoff_event_id": "he-1",
            "source_handoff_request_id": "req-return-1",
        }),
    );
    insert_reported_event(&conn, "t-1", "S-remediation-1", "report-remediation-1", 20.0, 20);
    insert_handoff_event(
        &conn,
        "t-1",
        serde_json::json!({
            "from_role": "executor",
            "outcome": "executor_ready_for_review",
            "next_role": "reviewer",
            "step_id": "S-remediation-1",
            "report_request_id": "report-remediation-1",
        }),
        21.0,
        21,
    );

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
}

/// AC3：只有 reported 没有 handoff_structured（上报未正式交接）→ 不消费旧 PASS。
#[test]
fn report_without_handoff_does_not_consume_pass() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");

    insert_remediation_step(
        &conn,
        "t-1",
        "S-remediation-1",
        2,
        "done",
        serde_json::json!({
            "remediation_of_step_id": "1",
            "source_outcome": "adjudicator_returned",
            "source_verdict_id": verdict_id,
            "source_findings": [],
            "source_handoff_event_id": "he-1",
            "source_handoff_request_id": "req-return-1",
        }),
    );
    insert_reported_event(&conn, "t-1", "S-remediation-1", "report-remediation-1", 20.0, 20);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
}

/// AC3：handoff_structured 指向另一次 report（report_request_id 错配）→ 不消费。
#[test]
fn handoff_for_another_report_does_not_consume_pass() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");

    insert_remediation_step(
        &conn,
        "t-1",
        "S-remediation-1",
        2,
        "done",
        serde_json::json!({
            "remediation_of_step_id": "1",
            "source_outcome": "adjudicator_returned",
            "source_verdict_id": verdict_id,
            "source_findings": [],
            "source_handoff_event_id": "he-1",
            "source_handoff_request_id": "req-return-1",
        }),
    );
    insert_reported_event(&conn, "t-1", "S-remediation-1", "report-remediation-1", 20.0, 20);
    insert_handoff_event(
        &conn,
        "t-1",
        serde_json::json!({
            "from_role": "executor",
            "outcome": "executor_ready_for_review",
            "next_role": "reviewer",
            "step_id": "S-remediation-1",
            "report_request_id": "report-other",
        }),
        21.0,
        21,
    );

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
}

/// AC3 活动租约：规则 6 优先于 verdict 路由——即便旧 PASS 整改闭环完整，非
/// reviewer 的 active lease 仍投影 WAITING（新检测不得绕过租约门禁）。
#[test]
fn active_non_reviewer_lease_still_waits_despite_consumed_pass() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");
    insert_completed_adjudicator_returned_chain(&conn, &verdict_id, "S-remediation-1", 2);
    setup_lease(&conn, "L-2", "executor", "token-2", 2, "agent-2", "sess-2", "model-2", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("WAITING"));
    assert_eq!(resp["action"], serde_json::json!("WAIT"));
    assert_eq!(
        resp["routing"]["next_action"],
        serde_json::json!("wait_for_current_lease")
    );
    assert_eq!(resp["workflow_status"], serde_json::json!("review_pending"));
}

/// AC3 无关任务：其他任务的整改闭环（即使 metadata 伪造指向本任务 verdict），
/// 不得跨任务消费本任务的 PASS。
#[test]
fn unrelated_task_remediation_does_not_consume_pass() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let verdict_id = enter_review_with_verdict(&mut conn, &base, "pass");

    // t-2 自身的完整闭环，metadata 越界指向 t-1 的 verdict。
    setup_task(&mut conn, "t-2");
    insert_remediation_step(
        &conn,
        "t-2",
        "S-remediation-t2",
        1,
        "done",
        serde_json::json!({
            "remediation_of_step_id": "1",
            "source_outcome": "adjudicator_returned",
            "source_verdict_id": verdict_id,
            "source_findings": [],
            "source_handoff_event_id": "he-t2",
            "source_handoff_request_id": "req-return-t2",
        }),
    );
    insert_reported_event(&conn, "t-2", "S-remediation-t2", "report-t2", 20.0, 20);
    insert_handoff_event(
        &conn,
        "t-2",
        serde_json::json!({
            "from_role": "executor",
            "outcome": "executor_ready_for_review",
            "next_role": "reviewer",
            "step_id": "S-remediation-t2",
            "report_request_id": "report-t2",
        }),
        21.0,
        21,
    );

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
}

/// 混合轮次（AC3）：reviewer_blocked 整改闭环（BLOCK 侧既有语义）之后的新独立
/// PASS 不被该闭环消费 → 投影 ADJUDICATE（source_outcome 区分两种退回来源）。
#[test]
fn reviewer_blocked_remediation_does_not_shadow_later_pass_adjudicate() {
    let mut conn = fresh_db();
    let base = setup_review_base(&mut conn);
    let block_verdict_id = enter_review_with_verdict(&mut conn, &base, "block");

    // BLOCK 侧闭环（reviewer_blocked 来源）。
    insert_remediation_step(
        &conn,
        "t-1",
        "S-remediation-1",
        2,
        "done",
        serde_json::json!({
            "remediation_of_step_id": "1",
            "source_outcome": "reviewer_blocked",
            "source_verdict_id": block_verdict_id,
            "source_findings": [],
            "source_handoff_event_id": "he-1",
            "source_handoff_request_id": "req-return-1",
        }),
    );
    insert_reported_event(&conn, "t-1", "S-remediation-1", "report-remediation-1", 20.0, 20);
    insert_handoff_event(
        &conn,
        "t-1",
        serde_json::json!({
            "from_role": "executor",
            "outcome": "executor_ready_for_review",
            "next_role": "reviewer",
            "step_id": "S-remediation-1",
            "report_request_id": "report-remediation-1",
        }),
        21.0,
        21,
    );

    // 整改后的新独立评审 PASS：无 adjudicator_returned 闭环 → ADJUDICATE。
    insert_round_verdict(&conn, "V-round-2", "pass", "snap-1", 30.0);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
    assert_eq!(resp["review"]["verdict_id"], serde_json::json!("V-round-2"));
}

// ---------------------------------------------------------------------------
// 终态 / fail-closed / remediation
// ---------------------------------------------------------------------------

#[test]
fn closed_task_complete_none() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-1");
    set_task_status(&conn, "t-1", "closed");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("COMPLETE"));
    assert_eq!(resp["action"], serde_json::json!("NONE"));
    assert_eq!(resp["lifecycle_status"], serde_json::json!("closed"));
    assert_eq!(resp["workflow_status"], serde_json::json!("completed"));
    assert_eq!(resp["routing"]["next_role"], serde_json::json!("complete"));
    assert_eq!(resp["next_session"], serde_json::Value::Null);
    assert!(resp.get("from_role").is_none());
}

#[test]
fn closed_without_contract_or_binding_is_terminal_complete() {
    // GOV-FIX-04 回归：终态短路必须先于规则 1/3/4。
    // 历史 closed 卡：
    //   - 有 binding 缺合同 → 过去报 governance_blocked（见 6 张 P0-COMPAT-v2）；
    //   - 无 binding → 过去直接抛 E_WORKSPACE_AUTHORITY_UNAVAILABLE。
    // 两者都必须投影为 completed。
    let conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at, parent_id)
         VALUES ('t-terminal', 'historic closed', '', 'test', 'closed', 1.0, 1.0, '')",
        [],
    )
    .unwrap();

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-terminal")
        .expect("终态必须成功投影（不解析合同/binding）");
    assert_eq!(resp["decision"], serde_json::json!("COMPLETE"));
    assert_eq!(resp["action"], serde_json::json!("NONE"));
    assert_eq!(resp["lifecycle_status"], serde_json::json!("closed"));
    assert_eq!(resp["workflow_status"], serde_json::json!("completed"));
    assert_eq!(resp["routing"]["next_role"], serde_json::json!("complete"));
    assert_eq!(resp["next_session"], serde_json::Value::Null);
}

#[test]
fn reverted_without_contract_or_binding_is_terminal() {
    // GOV-FIX-04：`reverted` 同为终态，同样短路；workflow_status 保留 reverted 语义。
    let conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at, parent_id)
         VALUES ('t-reverted', 'historic reverted', '', 'test', 'reverted', 1.0, 1.0, '')",
        [],
    )
    .unwrap();

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-reverted")
        .expect("终态必须成功投影（不解析合同/binding）");
    assert_eq!(resp["decision"], serde_json::json!("COMPLETE"));
    assert_eq!(resp["action"], serde_json::json!("NONE"));
    assert_eq!(resp["lifecycle_status"], serde_json::json!("reverted"));
    assert_eq!(resp["workflow_status"], serde_json::json!("reverted"));
    assert_eq!(resp["routing"]["next_role"], serde_json::json!("reverted"));
}

#[test]
fn non_terminal_without_binding_still_fails_closed() {
    // 不扩大化：非终态缺 binding 仍必须 fail-closed（终态短路不得放宽在线卡门禁）。
    let conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at, parent_id)
         VALUES ('t-open', 'historic open', '', 'test', 'open', 1.0, 1.0, '')",
        [],
    )
    .unwrap();

    let err = evaluate_next_action(&conn, "ws-inst-1", "t-open")
        .expect_err("非终态缺 binding 必须 fail-closed");
    assert_eq!(err.code, ERR_WORKSPACE_AUTHORITY_UNAVAILABLE);
}

/// 直插受治理 supersede 指针（`task.supersede` 权威写路径的最小镜像，测试专用）。
fn setup_supersede_pointer(conn: &Connection, superseded: &str, superseding: &str) {
    conn.execute(
        "INSERT INTO task_supersede_relations
         (superseded_task_id, superseding_task_id, reason, actor, created_at, workspace_id,
          supersedence_id, reason_code, actor_agent_id, actor_session_id, actor_model_id,
          actor_role, request_id, lease_id, fencing_counter, evidence_path, evidence_hash,
          authoritative_timestamp)
         VALUES (?1, ?2, 'test supersede', 'test', 1.0, 1, ?3, 'governance_supersede',
                 'test-agent', 'sess-test', 'model-test', 'adjudicator', ?4, 'L-test', 1,
                 'ev.json', 'sha256:test', 1.0)",
        rusqlite::params![
            superseded,
            superseding,
            format!("SUP-test-{superseded}"),
            format!("req-sup-{superseded}")
        ],
    )
    .unwrap();
}

#[test]
fn supersede_pointer_yields_superseded_terminal_projection() {
    // REQ-SUPERSEDE-TERMINAL：指针存在即权威终态——缺合同/缺 binding 的历史裸卡
    // 也不得再走规则 1/3/4 被误报为 governance_blocked 或 authority unavailable。
    let conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at, parent_id)
         VALUES ('t-old', 'superseded card', '', 'test', 'open', 1.0, 1.0, '')",
        [],
    )
    .unwrap();
    setup_supersede_pointer(&conn, "t-old", "t-new");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-old").expect("指针短路必须成功投影");
    assert_eq!(resp["decision"], serde_json::json!("COMPLETE"));
    assert_eq!(resp["action"], serde_json::json!("NONE"));
    assert_eq!(resp["workflow_status"], serde_json::json!("superseded"));
    assert_eq!(resp["next_action"], serde_json::json!("finalize"));
    assert_eq!(resp["routing"]["next_role"], serde_json::json!("superseded"));
    assert_eq!(resp["blocking_conditions"], serde_json::json!([]));
    assert_eq!(resp["blocking_reasons"], serde_json::json!([]));
    assert_eq!(resp["prerequisites"], serde_json::json!([]));
    let reason = resp["routing"]["reason"][0].as_str().expect("reason 是数组");
    assert!(reason.contains("t-new"), "routing.reason 必须含 superseding_task_id: {reason}");
}

#[test]
fn supersede_pointer_takes_precedence_over_binding_and_contract() {
    // 命中指针即返回，不解析 contract / binding / verdict（与既有终态短路同理）。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-1");
    setup_supersede_pointer(&conn, "t-1", "t-successor");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("指针短路必须成功投影");
    assert_eq!(resp["decision"], serde_json::json!("COMPLETE"));
    assert_eq!(resp["workflow_status"], serde_json::json!("superseded"));
    assert_eq!(resp["task_contract"], serde_json::Value::Null);
}

#[test]
fn supersede_pointer_reason_transfers_non_ascii_id_verbatim() {
    // 边界值：非 ASCII / 超长 superseding_task_id 只做 JSON 字符串透传，
    // 无截断、无 SQL 拼接。
    let conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at, parent_id)
         VALUES ('t-old', 'superseded card', '', 'test', 'open', 1.0, 1.0, '')",
        [],
    )
    .unwrap();
    let long_id = format!("T-{}-0123456789abcdef0123456789abcdef", "後継-🎄-कार्य");
    setup_supersede_pointer(&conn, "t-old", &long_id);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-old").expect("指针短路必须成功投影");
    let reason = resp["routing"]["reason"][0].as_str().expect("reason 是数组");
    assert!(reason.contains(&long_id), "非 ASCII/超长 id 必须原样透传: {reason}");
}

#[test]
fn supersede_pointer_query_failure_is_infra_error_not_blocked() {
    // 失败分支：指针查询 DB 失败必须 infra_error 上抛整体失败，
    // 绝不静默降级为 BLOCKED（防洗白）。
    let conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at, parent_id)
         VALUES ('t-old', 'superseded card', '', 'test', 'open', 1.0, 1.0, '')",
        [],
    )
    .unwrap();
    conn.execute("DROP TABLE task_supersede_relations", []).unwrap();

    let err = evaluate_next_action(&conn, "ws-inst-1", "t-old")
        .expect_err("指针查询失败必须上抛 infra_error");
    assert_eq!(err.code, ERR_TASK_DB_TRANSACTION);
}

#[test]
fn no_pointer_missing_task_contract_still_governance_blocked() {
    // 反向不放松：无指针 + 无 Task Contract（有 binding）仍 BLOCKED/governance_blocked；
    // 同时验证指针查询不跨任务误命中（只有他卡的指针不生效）。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_supersede_pointer(&conn, "t-other", "t-successor");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");
    assert_eq!(resp["decision"], serde_json::json!("BLOCKED"));
    assert_eq!(resp["action"], serde_json::json!("NONE"));
    assert_eq!(
        resp["workflow_status"],
        serde_json::json!("governance_blocked")
    );
}

#[test]
fn missing_binding_yields_blocked_none() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    // 无 binding（未 claim）→ step 无唯一可验证 Role Contract → BLOCKED/NONE。

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("BLOCKED"));
    assert_eq!(resp["action"], serde_json::json!("NONE"));
    assert_eq!(resp["routing"]["next_role"], serde_json::Value::Null);
    assert_eq!(resp["next_session"], serde_json::Value::Null);
    assert!(!resp["blocking_conditions"].as_array().unwrap().is_empty());
}

#[test]
fn unresolved_failed_returns_only_remediation_step() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    // step 1 failed（unresolved）；step 2 = fix_defect remediation（pending，绑定来源）；
    // step 3 = 后续普通 pending step（不得被返回）。
    setup_step(&conn, "t-1", 1, "implement", "failed");
    setup_step(&conn, "t-1", 2, "fix_defect", "pending");
    setup_step(&conn, "t-1", 3, "implement", "pending");
    conn.execute(
        "UPDATE task_steps SET result = ?1 WHERE id = '2' AND task_id = 't-1'",
        [r#"{"remediation_of_step_id":"1"}"#],
    )
    .unwrap();
    setup_binding_with_remediation(&mut conn, "t-1", "2", &rcr, "req-c-2", "2");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("CLAIM"));
    assert_eq!(resp["step_id"], serde_json::json!("2"), "只返回精确 remediation step");
    assert_eq!(resp["next_session"]["step_id"], serde_json::json!("2"));
    assert_ne!(resp["step_id"], serde_json::json!("3"), "不得返回后续普通 step");
}

#[test]
fn remediation_done_without_resolution_stays_revise() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "failed");
    // 修复已做（done）但原 failed step 未 resolve：claim 时 step 2 仍 pending，
    // 先写 result 指向 unresolved failed，claim 后再标记 done。
    setup_step(&conn, "t-1", 2, "fix_defect", "pending");
    conn.execute(
        "UPDATE task_steps SET result = ?1 WHERE id = '2' AND task_id = 't-1'",
        [r#"{"remediation_of_step_id":"1"}"#],
    )
    .unwrap();
    setup_binding_with_remediation(&mut conn, "t-1", "2", &rcr, "req-c-2", "2");
    conn.execute(
        "UPDATE task_steps SET status = 'done' WHERE id = '2' AND task_id = 't-1'",
        [],
    )
    .unwrap();

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    // §6 L597：原 failed 仍 failed，任务保持 in_progress/REVISE，不得自动转 review。
    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("REVISE"));
    let hint = &resp["revision_hint"];
    assert_eq!(hint["failed_steps"], serde_json::json!(["1"]));
    assert_ne!(resp["action"], serde_json::json!("REVIEW"));
}

// ---------------------------------------------------------------------------
// 输入校验 / workspace authority / 零写入
// ---------------------------------------------------------------------------

#[test]
fn from_params_requires_both_fields() {
    let err = NextActionInput::from_params(&serde_json::json!({"task_id": "t-1"}))
        .expect_err("缺 workspace_instance_id 必须拒绝");
    assert_eq!(err.code, "invalid_params");
    let err = NextActionInput::from_params(&serde_json::json!({})).expect_err("缺字段必须拒绝");
    assert_eq!(err.code, "invalid_params");
}

#[test]
fn missing_task_returns_non_leaking_error() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let err = evaluate_next_action(&conn, "ws-inst-1", "t-99").expect_err("不存在必须拒绝");
    assert_eq!(err.code, ERR_TASK_NOT_FOUND_OR_UNAUTHORIZED);
}

#[test]
fn orphan_task_without_binding_authority_unavailable() {
    let conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES ('t-orphan', 'x', 'open', 0.0, 0.0)",
        [],
    )
    .unwrap();
    let err = evaluate_next_action(&conn, "ws-inst-1", "t-orphan").expect_err("无 binding 必须拒绝");
    assert_eq!(err.code, ERR_WORKSPACE_AUTHORITY_UNAVAILABLE);
}

#[test]
fn workspace_instance_mismatch_authority_mismatch() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let err = evaluate_next_action(&conn, "ws-inst-OTHER", "t-1").expect_err("instance 不匹配必须拒绝");
    assert_eq!(err.code, ERR_WORKSPACE_AUTHORITY_MISMATCH);
}

#[test]
fn two_instances_same_workspace_chain_continuity_per_instance() {
    // 回归（整机单库迁移遗留）：同一 workspace_id 可并存多个实例链（旧单库模型的实例 id 与
    // 规范 ws-{id}），capture_revision 在实例内单调。旧实现按 workspace_id 全局 COUNT==MAX，
    // 会把双实例并存的连续链误判为断链（count>max）；新实现按 (workspace_id, instance) 限定。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-a"); // instance=ws-inst-1，capture rev1
    // BR-01 0c 之后，受保护 `create_task` 禁止同一 workspace 换 instance 建立第二权威链；
    // 历史遗留双实例并存只能以迁移数据形态存在。此处 SQL 直插 legacy-inst 链
    // （workspace 1 的第二 instance 链，capture_revision 在实例内从 1 开始），
    // 模拟整机单库迁移遗留，不再走 create_task（会被 0c 拒绝）。
    let legacy_capture_id = "wc-legacy-inst-1";
    let legacy_identity = registry_identity_hash(
        "legacy-inst",
        "client-view-hash",
        "host-root-hash",
        "manifest-a",
    );
    conn.execute(
        "INSERT INTO workspace_authority_captures \
         (workspace_capture_id, workspace_id, capture_revision, supersedes_capture_id, \
          daemon_workspace_id, workspace_instance_id, capture_canonicalization_version, \
          capture_canonicalization_rules_hash, registry_identity_payload_json, \
          registry_identity_hash, workspace_manifest_payload_json, workspace_manifest_hash, \
          client_view_root_hash, host_real_root_hash, created_by, authoritative_created_at) \
         VALUES (?1, 1, 1, NULL, 0, 'legacy-inst', 'workspace-capture-c14n/v1', \
                 'test-rules-hash', '{}', ?2, '{\"kind\":\"a\"}', 'manifest-a', \
                 'client-view-hash', 'host-root-hash', 'test-creator', '0')",
        rusqlite::params![legacy_capture_id, legacy_identity],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at) \
         VALUES ('t-b', 'task-t-b', 'desc', 'test-creator', 'open', 0.0, 0.0)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO task_workspace_bindings \
         (task_id, workspace_id, workspace_binding_id, workspace_capture_id, \
          created_by, authoritative_created_at) \
         VALUES ('t-b', 1, 'tb-t-b-legacy-inst', ?1, 'test-creator', '0')",
        [legacy_capture_id],
    )
    .unwrap();

    // 旧实现：workspace 1 全局 count=2 max=1 → Err(断链 MISMATCH)；
    // 新实现：按实例各 count=1 max=1 → workspace 门禁通过（后续合同缺失 → Ok(BLOCKED)）。
    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-a")
        .expect("双实例并存时 t-a 不应被判断链");
    assert!(resp.is_object(), "workspace 门禁通过后返回评估结果对象");
}

#[test]
fn historical_binding_capture_same_identity_is_accepted() {
    // binding 是创建时不可变 provenance snapshot。相同 stable identity 的后续
    // re-attestation 产生 rev2 后，rev1 binding 仍应通过 authority 门禁；后续只会
    // 因 task contract 缺失返回 BLOCKED，而不是 authority mismatch。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-a"); // ws-inst-1 capture rev1
    setup_task(&mut conn, "t-b"); // ws-inst-1 capture rev2（same identity）
    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-a")
        .expect("same-identity historical binding capture 应通过 authority 门禁");
    assert!(resp.is_object());
    assert_eq!(resp["decision"], serde_json::json!("BLOCKED"));
    assert!(resp["blocking_conditions"][0]
        .as_str()
        .unwrap_or("")
        .contains("Task Contract"));
}

#[test]
fn historical_binding_capture_identity_change_is_rejected() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-a"); // binding points to manifest-a / rev1
    setup_task(&mut conn, "t-b"); // rev2 is current
    let changed_identity = registry_identity_hash(
        "ws-inst-1",
        "client-view-hash",
        "host-root-hash",
        "manifest-b",
    );
    conn.execute(
        "UPDATE workspace_authority_captures \
         SET workspace_manifest_hash = 'manifest-b', registry_identity_hash = ?1 \
         WHERE workspace_id = 1 AND workspace_instance_id = 'ws-inst-1' AND capture_revision = 2",
        [changed_identity],
    )
    .unwrap();
    let err = evaluate_next_action(&conn, "ws-inst-1", "t-a")
        .expect_err("current capture 的稳定 identity 变化必须使旧 binding fail-closed");
    assert_eq!(err.code, ERR_WORKSPACE_AUTHORITY_MISMATCH);
}

#[test]
fn caller_root_hash_instance_resolves_to_binding_workspace() {
    // CLI 按 root 路径推导 instance（sha256(norm(root))[:16]），与 binding capture 的规范
    // instance（ws-inst-1）字符串不同；解析到 workspace_id 后应通过（scheme 无关）。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1"); // binding instance=ws-inst-1, workspace_id=1, root=/tmp/ws-1
    let caller_instance = sha256_hex("/tmp/ws-1".as_bytes())[..16].to_string();
    let resp = evaluate_next_action(&conn, &caller_instance, "t-1")
        .expect("root 哈希推导的 instance 应解析到同一 workspace");
    assert!(resp.is_object(), "workspace 门禁通过后返回评估结果对象");
}

#[test]
fn unresolvable_caller_instance_rejected() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let err = evaluate_next_action(&conn, "no-such-instance-xyz", "t-1")
        .expect_err("不可解析的 instance 必须 fail-closed 拒绝");
    assert_eq!(err.code, ERR_WORKSPACE_AUTHORITY_MISMATCH);
}

#[test]
fn evaluate_is_strictly_read_only() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let rcr = setup_contract(&mut conn, "t-1", "implementer");
    setup_task_contract(&conn, "t-1", "tc-t-1");
    setup_step(&conn, "t-1", 1, "implement", "pending");
    setup_binding(&mut conn, "t-1", "1", &rcr, "req-c-1");

    let before = (
        count(&conn, "task_steps"),
        count(&conn, "task_leases"),
        count(&conn, "task_events"),
        count(&conn, "task_verdict_events"),
        count(&conn, "task_workspace_bindings"),
        count(&conn, "task_step_role_contract_bindings"),
    );
    evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");
    let after = (
        count(&conn, "task_steps"),
        count(&conn, "task_leases"),
        count(&conn, "task_events"),
        count(&conn, "task_verdict_events"),
        count(&conn, "task_workspace_bindings"),
        count(&conn, "task_step_role_contract_bindings"),
    );
    assert_eq!(before, after, "evaluate 必须零写入");
}

#[test]
fn capture_chain_discontinuity_rejected_fail_closed() {
    // P0-D §3 验收 3：capture 链不连续（缺口）必须 fail-closed 拒绝，
    // 不得因为当前 identity 未变就放行一个断链的 authority 投影。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-a"); // ws-inst-1 capture rev1（= binding snapshot）
    setup_task(&mut conn, "t-b"); // ws-inst-1 capture rev2
    conn.execute(
        "UPDATE workspace_authority_captures SET capture_revision = 3 \
         WHERE workspace_instance_id = 'ws-inst-1' AND capture_revision = 2",
        [],
    )
    .unwrap(); // 制造 revision 缺口：COUNT=2, MAX=3 → count != max
    let err = evaluate_next_action(&conn, "ws-inst-1", "t-a")
        .expect_err("capture 链断链必须 fail-closed");
    assert_eq!(err.code, ERR_WORKSPACE_AUTHORITY_MISMATCH);
}

#[test]
fn binding_capture_recompute_mismatch_rejected_fail_closed() {
    // P0-D §3 验收 3：binding capture 的 registry_identity_hash 重算不一致
    // 必须 fail-closed 拒绝，任何篡改根/manifest/instance 的 capture 都不可信。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-a"); // binding points to rev1（manifest-a，旧 identity_hash）
    // 仅篡改 manifest hash，保留原 registry_identity_hash → 重算结果 ≠ 存储值。
    conn.execute(
        "UPDATE workspace_authority_captures SET workspace_manifest_hash = 'tampered-manifest' \
         WHERE workspace_instance_id = 'ws-inst-1' AND capture_revision = 1",
        [],
    )
    .unwrap();
    let err = evaluate_next_action(&conn, "ws-inst-1", "t-a")
        .expect_err("binding capture 重算不一致必须 fail-closed");
    assert_eq!(err.code, ERR_WORKSPACE_AUTHORITY_MISMATCH);
}

// ---------------------------------------------------------------------------
// REQ-PREQ-02：next_action 投影 prerequisites 字段（前置条件告知·投影层）
// ---------------------------------------------------------------------------

/// 直接插入 consumer 视角的依赖声明（is_informational=0 → 硬依赖）。
fn setup_hard_dependency(conn: &Connection, consumer: &str, provider: &str, dep_type: &str) {
    conn.execute(
        "INSERT INTO task_dependencies \
             (workspace_id, task_id, contract_id, contract_revision, \
              dependency_type, target_ref, target_task_id, is_informational, declared_at) \
         VALUES (1, ?1, 'c-dep', 1, ?2, ?3, ?4, 0, 0.0)",
        rusqlite::params![consumer, dep_type, format!("ref-{provider}"), provider],
    )
    .unwrap();
}

fn setup_pending_step_with_binding(conn: &mut Connection, task_id: &str, requirement_id: &str) {
    let rcr = setup_contract(conn, task_id, "implementer");
    setup_task_contract(conn, task_id, "tc-test");
    setup_step(conn, task_id, 1, "implement", "pending");
    setup_binding(conn, task_id, "1", &rcr, requirement_id);
}

#[test]
fn next_action_prerequisites_lists_unmet_hard_dependency() {
    // AC-01：硬依赖未满足 → 投影含 prerequisites 数组，
    // provider_task_id/lifecycle_status/dep_type/unmet_reason 语义正确。
    let mut conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES ('t-dep', 'provider task', 'open', 0.0, 0.0)",
        [],
    )
    .unwrap();
    setup_task(&mut conn, "t-1");
    setup_pending_step_with_binding(&mut conn, "t-1", "req-c-preq-unmet");
    setup_hard_dependency(&conn, "t-1", "t-dep", "requires_existing");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    let preq = resp["prerequisites"]
        .as_array()
        .expect("prerequisites 必须为数组");
    assert_eq!(preq.len(), 1);
    assert_eq!(preq[0]["provider_task_id"], serde_json::json!("t-dep"));
    assert_eq!(preq[0]["lifecycle_status"], serde_json::json!("open"));
    assert_eq!(
        preq[0]["dep_type"],
        serde_json::json!("requires_existing")
    );
    assert_eq!(
        preq[0]["unmet_reason"],
        serde_json::json!("provider_not_completed")
    );
}

#[test]
fn next_action_prerequisites_empty_array_when_no_dependency() {
    // AC-05：无依赖声明 → 字段必须存在且为 []（空数组语义，不省略）。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_pending_step_with_binding(&mut conn, "t-1", "req-c-preq-empty");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["prerequisites"], serde_json::json!([]));
}

#[test]
fn next_action_prerequisites_empty_when_provider_completed() {
    // provider 已 applied（生命周期满足）→ 无 unmet → prerequisites == []。
    let mut conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES ('t-dep', 'provider task', 'applied', 0.0, 0.0)",
        [],
    )
    .unwrap();
    setup_task(&mut conn, "t-1");
    setup_pending_step_with_binding(&mut conn, "t-1", "req-c-preq-met");
    setup_hard_dependency(&conn, "t-1", "t-dep", "requires_existing");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["prerequisites"], serde_json::json!([]));
}

#[test]
fn next_action_prerequisite_engine_failure_fails_whole_evaluation() {
    // AC-03（失败分支）：引擎 DB 查询失败 → DaemonRpcError 向上抛，
    // evaluate_next_action 整体失败，不静默省略 prerequisites 字段。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_pending_step_with_binding(&mut conn, "t-1", "req-c-preq-fail");
    conn.execute_batch("DROP TABLE task_dependencies;")
        .unwrap();

    let err = evaluate_next_action(&conn, "ws-inst-1", "t-1")
        .expect_err("引擎 DB 失败必须整体失败而非省略字段");
    assert_eq!(err.code, "internal_error");
}

// ---------------------------------------------------------------------------
// T11（T-1795837031464-eef45a20）：投影边界测试补强（test-only）
// ---------------------------------------------------------------------------

#[test]
fn next_action_prerequisites_empty_when_task_closed_terminal() {
    // T11 要素 1：consumer 任务 closed（终态短路先于依赖评估）→
    // prerequisites==[]，即使声明了未满足依赖也不评估。
    // 场景对齐 b950e36 落选支（O-1 裁决归档保留作测试素材）：
    // 锁定 json!([]) 终态分支，防止终态任务被误报未满足前置。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_pending_step_with_binding(&mut conn, "t-1", "req-c-preq-closed");
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES ('t-dep', 'provider task', 'open', 0.0, 0.0)",
        [],
    )
    .unwrap();
    setup_hard_dependency(&conn, "t-1", "t-dep", "requires_existing");
    conn.execute("UPDATE tasks SET status = 'closed' WHERE id = 't-1'", [])
        .unwrap();

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1")
        .expect("终态必须成功投影（不评估依赖）");
    assert_eq!(resp["lifecycle_status"], serde_json::json!("closed"));
    assert_eq!(
        resp["prerequisites"],
        serde_json::json!([]),
        "closed 终态短路必须返回空数组（不评估依赖）"
    );
}

#[test]
fn next_action_prerequisites_empty_when_task_reverted_terminal() {
    // T11 要素 1（reverted 分支）：reverted 同为终态短路 → prerequisites==[]。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_pending_step_with_binding(&mut conn, "t-1", "req-c-preq-reverted");
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES ('t-dep', 'provider task', 'open', 0.0, 0.0)",
        [],
    )
    .unwrap();
    setup_hard_dependency(&conn, "t-1", "t-dep", "requires_existing");
    conn.execute("UPDATE tasks SET status = 'reverted' WHERE id = 't-1'", [])
        .unwrap();

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1")
        .expect("终态必须成功投影（不评估依赖）");
    assert_eq!(resp["lifecycle_status"], serde_json::json!("reverted"));
    assert_eq!(
        resp["prerequisites"],
        serde_json::json!([]),
        "reverted 终态短路必须返回空数组（不评估依赖）"
    );
}

#[test]
fn next_action_prerequisites_lists_multiple_unmet_hard_dependencies() {
    // T11 要素 2：多条 unmet 硬依赖 → prerequisites 数组 len>1 且逐元素
    // provider_task_id/lifecycle_status/dep_type/unmet_reason 正确
    //（按 provider_task_id 查找断言，不依赖引擎返回顺序）。
    let mut conn = fresh_db();
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES ('t-dep-a', 'provider a', 'open', 0.0, 0.0)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES ('t-dep-b', 'provider b', 'open', 0.0, 0.0)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES ('t-dep-c', 'provider c', 'review', 0.0, 0.0)",
        [],
    )
    .unwrap();
    setup_task(&mut conn, "t-1");
    setup_pending_step_with_binding(&mut conn, "t-1", "req-c-preq-multi");
    setup_hard_dependency(&conn, "t-1", "t-dep-a", "requires_existing");
    setup_hard_dependency(&conn, "t-1", "t-dep-b", "requires_existing");
    setup_hard_dependency(&conn, "t-1", "t-dep-c", "requires_existing");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    let preq = resp["prerequisites"]
        .as_array()
        .expect("prerequisites 必须为数组");
    assert_eq!(
        preq.len(),
        3,
        "三条 unmet 硬依赖必须全部出现在 prerequisites 中"
    );
    for (provider, lifecycle) in [
        ("t-dep-a", "open"),
        ("t-dep-b", "open"),
        ("t-dep-c", "review"),
    ] {
        let item = preq
            .iter()
            .find(|p| p["provider_task_id"] == serde_json::json!(provider))
            .unwrap_or_else(|| panic!("provider {provider} 必须在 prerequisites 中"));
        assert_eq!(item["lifecycle_status"], serde_json::json!(lifecycle));
        assert_eq!(item["dep_type"], serde_json::json!("requires_existing"));
        assert_eq!(
            item["unmet_reason"],
            serde_json::json!("provider_not_completed")
        );
    }
}

// ---------------------------------------------------------------------------
// C-O6-2：applied_pending_close 死锁诱导豁免（规则 6 对 applied+adjudicator 收窄）
// ---------------------------------------------------------------------------

/// C-O6-2 共用前置：task + implementer/adjudicator lineage + task contract +
/// pending step + claim binding；lease 由调用方按用例插入。
fn setup_applied_base(conn: &mut Connection) {
    setup_task(conn, "t-1");
    let rcr = setup_contract(conn, "t-1", "implementer");
    setup_contract(conn, "t-1", "adjudicator");
    setup_task_contract(conn, "t-1", "tc-t-1");
    setup_step(conn, "t-1", 1, "implement", "pending");
    setup_binding(conn, "t-1", "1", &rcr, "req-c-1");
}

#[test]
fn applied_with_adjudicator_lease_yields_adjudicate_not_waiting() {
    // 豁免本体：applied + active lease holder=adjudicator → 规则 11（READY/ADJUDICATE）。
    // 修复前规则 6 先于 11，adjudicator 被引导等待自己持有的 lease，next_action 永远循环。
    let mut conn = fresh_db();
    setup_applied_base(&mut conn);
    set_task_status(&conn, "t-1", "applied");
    setup_lease(&conn, "L-1", "adjudicator", "token-1", 1, "agent-adj", "sess-adj", "model-1", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
    assert_eq!(resp["required_role"], serde_json::json!("adjudicator"));
    assert_eq!(
        resp["workflow_status"],
        serde_json::json!("applied_pending_close")
    );
    assert_ne!(resp["decision"], serde_json::json!("WAITING"));
}

#[test]
fn applied_with_non_adjudicator_lease_still_waiting() {
    // 反例 1：applied + 非 adjudicator holder（implementer）→ 规则 6 原样 WAITING。
    let mut conn = fresh_db();
    setup_applied_base(&mut conn);
    set_task_status(&conn, "t-1", "applied");
    setup_lease(&conn, "L-1", "implementer", "token-1", 1, "agent-impl", "sess-impl", "model-1", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("WAITING"));
    assert_eq!(resp["action"], serde_json::json!("WAIT"));
    assert_eq!(resp["required_role"], serde_json::json!("implementer"));
}

#[test]
fn in_progress_with_adjudicator_lease_still_waiting() {
    // 反例 2：非 applied（in_progress）+ adjudicator lease → 规则 6 对非 applied 不变。
    // in_progress 走规则 7 step 领取路径（resolve_or_block_step 的 active lease 检查），
    // 本修改只动 applied 分支，此例钉住波及面。
    let mut conn = fresh_db();
    setup_applied_base(&mut conn);
    set_task_status(&conn, "t-1", "in_progress");
    setup_lease(&conn, "L-1", "adjudicator", "token-1", 1, "agent-adj", "sess-adj", "model-1", 1e18);

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("WAITING"));
    assert_eq!(resp["required_role"], serde_json::json!("adjudicator"));
}

#[test]
fn applied_without_lease_yields_adjudicate_original_path() {
    // 反例 3：applied + 无 lease → 规则 11 原路径不变（READY/ADJUDICATE）。
    let mut conn = fresh_db();
    setup_applied_base(&mut conn);
    set_task_status(&conn, "t-1", "applied");

    let resp = evaluate_next_action(&conn, "ws-inst-1", "t-1").expect("evaluate 应成功");

    assert_eq!(resp["decision"], serde_json::json!("READY"));
    assert_eq!(resp["action"], serde_json::json!("ADJUDICATE"));
    assert_eq!(resp["required_role"], serde_json::json!("adjudicator"));
    assert_eq!(
        resp["workflow_status"],
        serde_json::json!("applied_pending_close")
    );
}
