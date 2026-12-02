//! 1F `lifecycle_lease.rs` 领域测试（cw-role-handoff-task-loop.md §8.1.6 / Req 11.2-11.9）。
//!
//! 通过公共入口验证：acquire 原子比较/fencing 递增/防双活/审计事件、renew 幂等续期与
//! token/holder/fencing 校验、release 置 released 与幂等、apply/close 的 reviewer lease
//! 受保护写门禁（缺失/失配 fail-closed）与状态迁移 + 事件 + identity 联动、ledger 不
//! 持久化 raw token。

use std::sync::Arc;

use rusqlite::Connection;

use crate::canonicalize::sha256_hex;
use crate::sqlite_query::migrate_connection;
use crate::daemon::clock::AuthoritativeClock;
use crate::daemon::task_collab::{ActionIdentity, TaskCollabStore, ERR_LEASE_AMBIGUOUS_ACTIVE};
use super::create::{
    create_task, CreateTaskInput, LedgerKey as CreateKey, WorkspaceCaptureInput,
};
use super::lifecycle_lease::{
    apply_task, close_task, lease_acquire, lease_renew, lease_release, recover_orphaned_lease_for_task,
    AcquireInput, ApplyInput,
    CloseInput, LedgerKey, LeaseIdentity, ReleaseInput, RenewInput,
    ERR_CHILD_TASKS_NOT_CLOSED, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE, ERR_LEASE_ACTIVE_EXISTS,
    ERR_LEASE_FENCING_STALE, ERR_LEASE_NOT_FOUND, ERR_LEASE_TOKEN_MISMATCH, ERR_STEPS_NOT_DONE,
};
use super::report_handoff::{
    submit_handoff, ContractTriple as HandoffContractTriple, HandoffInput,
    LedgerKey as HandoffLedgerKey,
};
use super::role_worker::RoleWorkerAuth;
use super::verdict_evidence_gate::{
    submit_verdict, ContractTriple, LedgerKey as VerdictLedgerKey, VerdictInput,
};
use super::types::FrozenAuthorityInput;

fn ws_input(workspace_id: i64) -> WorkspaceCaptureInput {
    WorkspaceCaptureInput {
        workspace_id,
        daemon_workspace_id: 42,
        workspace_instance_id: "ws-inst-1".to_string(),
        client_view_root_hash: "client-view-hash".to_string(),
        host_real_root_hash: "host-root-hash".to_string(),
        workspace_manifest_payload_json: "{\"kind\":\"a\"}".to_string(),
        workspace_manifest_hash: "manifest-a".to_string(),
        created_by: "test-creator".to_string(),
    }
}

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

/// 创建任务（含不可变 workspace binding，供 lease 归属解析）。
fn new_task(conn: &mut Connection, task_id: &str) {
    let ws = ws_input(1);
    create_task(
        conn,
        &frozen(),
        &CreateKey {
            workspace_instance_id: "ws-inst-1".to_string(),
            method: "task.create".to_string(),
            request_id: format!("req-create-{task_id}"),
        },
        &CreateTaskInput {
            task_id: task_id.to_string(),
            title: format!("task-{task_id}"),
            description: "desc".to_string(),
            creator: "test-creator".to_string(),
        },
        &ws,
    )
    .expect("create_task 应成功");
}

fn key(method: &str, request_id: &str) -> LedgerKey {
    LedgerKey {
        workspace_instance_id: "ws-inst-1".to_string(),
        method: method.to_string(),
        request_id: request_id.to_string(),
    }
}

fn identity(role: &str) -> LeaseIdentity {
    LeaseIdentity {
        agent_id: "agent-1".to_string(),
        session_id: "session-1".to_string(),
        model_id: "model-1".to_string(),
        role: role.to_string(),
    }
}

/// 注册 holder（agent_registrations）为 active 且心跳新鲜，供"拒绝已有 active lease"测试。
fn register_agent(conn: &Connection, identity: &LeaseIdentity) {
    conn.execute(
        "INSERT INTO agent_registrations \
         (agent_id, agent_name, owner_key, registered_at, last_heartbeat, status, session_id, model_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6, ?7) \
         ON CONFLICT(agent_id) DO UPDATE SET \
           status = 'active', last_heartbeat = excluded.last_heartbeat, \
           session_id = excluded.session_id, model_id = excluded.model_id",
        rusqlite::params![
            identity.agent_id,
            identity.agent_id,
            "test-owner",
            now_unix_test(),
            now_unix_test(),
            identity.session_id,
            identity.model_id,
        ],
    )
    .unwrap();
}

fn now_unix_test() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// 以 implementer 身份 acquire 并返回 (token, fencing_counter)。
fn acquire_impl(conn: &mut Connection, task_id: &str, role: &str, tag: &str) -> (String, i64) {
    let resp = lease_acquire(
        conn,
        &frozen(),
        &key("lease.acquire", &format!("req-acq-{task_id}-{role}-{tag}")),
        &AcquireInput {
            task_id: task_id.to_string(),
            role: role.to_string(),
            ttl_seconds: 3600.0,
            identity: identity(role),
        },
    )
    .expect("acquire 应成功");
    let token = resp["token"].as_str().unwrap().to_string();
    let counter = resp["fencing_counter"].as_i64().unwrap();
    (token, counter)
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0)).unwrap()
}

#[test]
fn acquire_creates_lease_and_audit_event_and_never_persists_raw_token() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let resp = lease_acquire(
        &mut conn,
        &frozen(),
        &key("lease.acquire", "req-1"),
        &AcquireInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            ttl_seconds: 3600.0,
            identity: identity("implementer"),
        },
    )
    .expect("acquire 应成功");

    let token = resp["token"].as_str().unwrap();
    let token_hash = resp["token_hash"].as_str().unwrap();
    let counter = resp["fencing_counter"].as_i64().unwrap();
    assert_eq!(counter, 1, "首次 acquire 的 fencing counter 应为 1");
    assert_eq!(resp["status"].as_str(), None); // acquire 响应无 status 字段
    assert_ne!(token, token_hash, "token 与 token_hash 不得相同");

    assert_eq!(count(&conn, "task_leases"), 1);
    let (stored_hash, stored_status, stored_counter): (String, String, i64) = conn
        .query_row(
            "SELECT token_hash, status, fencing_counter FROM task_leases",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(stored_hash, token_hash, "DB 只存 sha256");
    assert_eq!(stored_status, "active");
    assert_eq!(stored_counter, 1);

    // 审计事件：acquire 一条，fencing counter 一致，事件不含 raw token。
    assert_eq!(count(&conn, "task_lease_events"), 1);
    let (event_type, ev_counter, detail): (String, i64, String) = conn
        .query_row("SELECT event_type, fencing_counter, detail FROM task_lease_events", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(event_type, "acquire");
    assert_eq!(ev_counter, 1);
    assert!(!detail.contains(token), "审计 detail 不得包含 raw token");

    // ledger 结果不得持久化 raw token（Req 11.2）。
    let ledger_json: String = conn
        .query_row(
            "SELECT response_or_error_json FROM task_operation_ledger \
             WHERE method = 'lease.acquire' AND request_id = 'req-1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!ledger_json.contains(token), "ledger 不得持久化 raw token");
    assert!(ledger_json.contains(token_hash), "ledger 应携带 token_hash");
}

#[test]
fn acquire_rejects_existing_active_lease() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    register_agent(&conn, &identity("implementer"));
    acquire_impl(&mut conn, "t-1", "implementer", "a");
    let err = lease_acquire(
        &mut conn,
        &frozen(),
        &key("lease.acquire", "req-2"),
        &AcquireInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            ttl_seconds: 3600.0,
            identity: identity("implementer"),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_ACTIVE_EXISTS);
    assert_eq!(count(&conn, "task_leases"), 1, "拒绝后不得新增 lease");
}

#[test]
fn acquire_recovers_expired_lease_with_incremented_fencing() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    acquire_impl(&mut conn, "t-1", "implementer", "a");

    // 将 active lease 置为已过期（模拟 TTL 耗尽）。
    conn.execute(
        "UPDATE task_leases SET expires_at = 0.0 WHERE task_id = 't-1'",
        [],
    )
    .unwrap();

    let resp = lease_acquire(
        &mut conn,
        &frozen(),
        &key("lease.acquire", "req-2"),
        &AcquireInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            ttl_seconds: 3600.0,
            identity: identity("implementer"),
        },
    )
    .expect("过期 lease 应被回收并允许重新 acquire");
    assert_eq!(resp["fencing_counter"].as_i64().unwrap(), 2, "fencing counter 单调递增");

    // 旧 lease 置 expired；新 lease active。
    let (active_count, expired_count): (i64, i64) = conn
        .query_row(
            "SELECT \
               SUM(CASE WHEN status='active' THEN 1 ELSE 0 END), \
               SUM(CASE WHEN status='expired' THEN 1 ELSE 0 END) \
             FROM task_leases",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(active_count, 1);
    assert_eq!(expired_count, 1);
}

#[test]
fn acquire_recovers_stale_holder_lease_when_registration_inactive() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let (_, counter1) = acquire_impl(&mut conn, "t-1", "implementer", "a");

    // 注册表无 holder row → 视为 stale（进程异常退出场景）。
    let err = lease_acquire(
        &mut conn,
        &frozen(),
        &key("lease.acquire", "req-2"),
        &AcquireInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            ttl_seconds: 3600.0,
            identity: identity("implementer"),
        },
    )
    .expect("holder 注册缺失时允许回收 stale lease");
    assert_eq!(err["fencing_counter"].as_i64().unwrap(), counter1 + 1);
    // expire 事件按旧 counter 落审计链。
    let expire_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_lease_events WHERE event_type = 'expire' AND fencing_counter = ?1",
            [counter1],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(expire_count, 1, "回收 stale lease 必须追加 expire 审计事件");
}

#[test]
fn renew_validates_and_extends_expiry_without_bumping_fencing() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let (token, counter) = acquire_impl(&mut conn, "t-1", "implementer", "a");
    let expires_before: f64 = conn
        .query_row("SELECT expires_at FROM task_leases", [], |r| r.get(0))
        .unwrap();

    let resp = lease_renew(
        &mut conn,
        &frozen(),
        &key("lease.renew", "req-renew-1"),
        &RenewInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            token: token.clone(),
            ttl_seconds: 3600.0,
            fencing_counter: Some(counter),
            identity: Some(identity("implementer")),
        },
    )
    .expect("renew 应成功");
    assert_eq!(resp["fencing_counter"].as_i64().unwrap(), counter, "幂等续租不递增 counter");
    let expires_after: f64 = conn
        .query_row("SELECT expires_at FROM task_leases", [], |r| r.get(0))
        .unwrap();
    assert!(expires_after > expires_before, "续租必须延长 expires_at");
    let renew_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_lease_events WHERE event_type = 'renew'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(renew_count, 1);
    assert_eq!(count(&conn, "task_leases"), 1, "续租不得创建新 lease");
}

#[test]
fn renew_rejects_wrong_token() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let (_, counter) = acquire_impl(&mut conn, "t-1", "implementer", "a");
    let err = lease_renew(
        &mut conn,
        &frozen(),
        &key("lease.renew", "req-renew-2"),
        &RenewInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            token: "wrong-token".to_string(),
            ttl_seconds: 3600.0,
            fencing_counter: Some(counter),
            identity: Some(identity("implementer")),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_TOKEN_MISMATCH);
}

#[test]
fn renew_rejects_stale_fencing_counter() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let (token, _) = acquire_impl(&mut conn, "t-1", "implementer", "a");
    let err = lease_renew(
        &mut conn,
        &frozen(),
        &key("lease.renew", "req-renew-3"),
        &RenewInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            token,
            ttl_seconds: 3600.0,
            fencing_counter: Some(999),
            identity: Some(identity("implementer")),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_FENCING_STALE, "旧持有者续租被拒（Property 11）");
}

#[test]
fn release_marks_released_and_is_idempotent() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let (token, counter) = acquire_impl(&mut conn, "t-1", "implementer", "a");

    let resp = lease_release(
        &mut conn,
        &frozen(),
        &key("lease.release", "req-rel-1"),
        &ReleaseInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            token: token.clone(),
            identity: Some(identity("implementer")),
        },
    )
    .expect("release 应成功");
    assert_eq!(resp["status"], "released");
    assert_eq!(resp["fencing_counter"].as_i64().unwrap(), counter);

    let (status, released_count): (String, i64) = conn
        .query_row(
            "SELECT status, \
              (SELECT COUNT(*) FROM task_lease_events WHERE event_type='release') \
             FROM task_leases",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(status, "released");
    assert_eq!(released_count, 1);

    // 幂等：重复 release 返回同一 released 状态，不追加事件、不创建新 lease。
    let again = lease_release(
        &mut conn,
        &frozen(),
        &key("lease.release", "req-rel-2"),
        &ReleaseInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            token,
            identity: Some(identity("implementer")),
        },
    )
    .expect("重复 release 应幂等返回");
    assert_eq!(again["idempotent"], true);
    assert_eq!(count(&conn, "task_leases"), 1);
    let ev_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM task_lease_events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ev_count, 2, "acquire + release，重复 release 不得追加事件");
}

#[test]
fn release_rejects_wrong_token() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    acquire_impl(&mut conn, "t-1", "implementer", "a");
    let err = lease_release(
        &mut conn,
        &frozen(),
        &key("lease.release", "req-rel-3"),
        &ReleaseInput {
            task_id: "t-1".to_string(),
            role: "implementer".to_string(),
            token: "wrong-token".to_string(),
            identity: Some(identity("implementer")),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_TOKEN_MISMATCH);
}

#[test]
fn apply_fails_closed_without_reviewer_lease() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let err = apply_task(
        &mut conn,
        &frozen(),
        &key("task.apply", "req-apply-1"),
        &ApplyInput {
            task_id: "t-1".to_string(),
            reviewer: "reviewer".to_string(),
            lease_token: "no-token".to_string(),
            fencing_counter: 1,
            identity: Some(identity("reviewer")),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_NOT_FOUND, "无 active lease 时受保护写必须 fail-closed");
    let status: String = conn
        .query_row("SELECT status FROM tasks WHERE id = 't-1'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "open", "校验失败不得改变 task data");
}

#[test]
fn apply_transitions_to_applied_with_valid_lease() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let (token, counter) = acquire_impl(&mut conn, "t-1", "reviewer", "a");

    let resp = apply_task(
        &mut conn,
        &frozen(),
        &key("task.apply", "req-apply-2"),
        &ApplyInput {
            task_id: "t-1".to_string(),
            reviewer: "reviewer".to_string(),
            lease_token: token,
            fencing_counter: counter,
            identity: Some(identity("reviewer")),
        },
    )
    .expect("持有 reviewer lease 时 apply 应成功");
    assert_eq!(resp["status"], "applied");

    let (status, applied_at): (String, Option<f64>) = conn
        .query_row("SELECT status, applied_at FROM tasks WHERE id = 't-1'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(status, "applied");
    assert!(applied_at.is_some(), "apply 必须回填 applied_at");

    // 事件流 + identity 联动。
    let (to_status, actor): (String, String) = conn
        .query_row(
            "SELECT to_status, actor_identity FROM task_events WHERE task_id = 't-1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(to_status, "applied");
    assert_eq!(actor, "agent-1");
    let identity_rows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM action_identities WHERE task_id = 't-1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(identity_rows, 1);
}

#[test]
fn apply_rejects_stale_fencing_counter() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let (token, _) = acquire_impl(&mut conn, "t-1", "reviewer", "a");
    let err = apply_task(
        &mut conn,
        &frozen(),
        &key("task.apply", "req-apply-3"),
        &ApplyInput {
            task_id: "t-1".to_string(),
            reviewer: "reviewer".to_string(),
            lease_token: token,
            fencing_counter: 999,
            identity: Some(identity("reviewer")),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_FENCING_STALE);
}

#[test]
fn close_transitions_to_closed_with_steps_done() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    conn.execute(
        "INSERT INTO task_steps (id, task_id, step_index, action, status, created_at) \
         VALUES ('s1', 't-1', 0, 'build', 'done', 0.0)",
        [],
    )
    .unwrap();
    let (token, counter) = acquire_impl(&mut conn, "t-1", "reviewer", "a");

    let resp = close_task(
        &mut conn,
        &frozen(),
        &key("task.close", "req-close-1"),
        &CloseInput {
            task_id: "t-1".to_string(),
            reviewer: "reviewer".to_string(),
            lease_token: token,
            fencing_counter: counter,
            identity: Some(identity("reviewer")),
        },
    )
    .expect("步骤全部 done 且持有 reviewer lease 时 close 应成功");
    assert_eq!(resp["status"], "closed");

    let (status, closed_at): (String, Option<f64>) = conn
        .query_row("SELECT status, closed_at FROM tasks WHERE id = 't-1'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(status, "closed");
    assert!(closed_at.is_some(), "close 必须写入真实 closed_at");
}

#[test]
fn close_rejects_child_tasks_not_closed() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    new_task(&mut conn, "t-2");
    conn.execute("UPDATE tasks SET parent_id = 't-1' WHERE id = 't-2'", []).unwrap();
    let (token, counter) = acquire_impl(&mut conn, "t-1", "reviewer", "a");

    let err = close_task(
        &mut conn,
        &frozen(),
        &key("task.close", "req-close-2"),
        &CloseInput {
            task_id: "t-1".to_string(),
            reviewer: "reviewer".to_string(),
            lease_token: token,
            fencing_counter: counter,
            identity: Some(identity("reviewer")),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_CHILD_TASKS_NOT_CLOSED);
    let status: String = conn
        .query_row("SELECT status FROM tasks WHERE id = 't-1'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "open", "门禁拒绝不得改变 task data");
}

// REQ-GOV-STEPLESS-CLOSE：stepless（task_steps 为空）叶子任务放行 task-level
// close（close 无 step_id 入参，事务内 COUNT(*) 权威判定）。
#[test]
fn close_allows_stepless_leaf_task() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    let (token, counter) = acquire_impl(&mut conn, "t-1", "reviewer", "a");
    let resp = close_task(
        &mut conn,
        &frozen(),
        &key("task.close", "req-close-3"),
        &CloseInput {
            task_id: "t-1".to_string(),
            reviewer: "reviewer".to_string(),
            lease_token: token,
            fencing_counter: counter,
            identity: Some(identity("reviewer")),
        },
    )
    .expect("stepless 叶子任务应允许 task-level close");
    assert_eq!(resp["status"], "closed");
    let (status, closed_at): (String, Option<f64>) = conn
        .query_row("SELECT status, closed_at FROM tasks WHERE id = 't-1'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(status, "closed");
    assert!(closed_at.is_some(), "stepless close 也必须写入真实 closed_at");
}

// task_steps 非空任务维持既有门禁零变化：存在未完成步骤仍拒绝关闭。
#[test]
fn close_rejects_stepful_task_with_pending_step() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-1");
    conn.execute(
        "INSERT INTO task_steps (id, task_id, step_index, action, status, created_at) \
         VALUES ('s1', 't-1', 0, 'build', 'pending', 0.0)",
        [],
    )
    .unwrap();
    let (token, counter) = acquire_impl(&mut conn, "t-1", "reviewer", "a");
    let err = close_task(
        &mut conn,
        &frozen(),
        &key("task.close", "req-close-4"),
        &CloseInput {
            task_id: "t-1".to_string(),
            reviewer: "reviewer".to_string(),
            lease_token: token,
            fencing_counter: counter,
            identity: Some(identity("reviewer")),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_STEPS_NOT_DONE);
    let status: String = conn
        .query_row("SELECT status FROM tasks WHERE id = 't-1'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "open", "门禁拒绝不得改变 task data");
}

// ============================================================================
// C-24：canonical_claim_role 归一化（存储侧 + 查找侧 + recover 白名单）
// ============================================================================

/// 存储侧归一：runtime role 落库时统一映射到治理角色，fencing 序列按治理角色
/// 单调递增（implementer 与 executor 共享同一条序列，不再各算一条）。
#[test]
fn c24_acquire_canonicalizes_runtime_role_for_storage() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-c24-a");

    // implementer -> executor
    let (tok1, c1) = acquire_impl(&mut conn, "t-c24-a", "implementer", "a");
    let stored: String = conn
        .query_row(
            "SELECT role FROM task_leases WHERE task_id = 't-c24-a' AND status = 'active'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, "executor", "implementer 落库须归一为 executor");

    // 释放后以 planner 再取（planner -> executor），fencing 应续在 executor 序列上
    lease_release(
        &mut conn,
        &frozen(),
        &key("lease.release", "req-rel-c24-a"),
        &ReleaseInput {
            task_id: "t-c24-a".to_string(),
            role: "planner".to_string(),
            token: tok1,
            identity: Some(identity("planner")),
        },
    )
    .expect("以 planner 释放 executor-role lease 应成功（双向归一）");

    let (_tok2, c2) = acquire_impl(&mut conn, "t-c24-a", "planner", "b");
    assert_eq!(c2, c1 + 1, "fencing 序列按治理角色连续递增");

    // independent_reviewer -> reviewer
    new_task(&mut conn, "t-c24-b");
    acquire_impl(&mut conn, "t-c24-b", "independent_reviewer", "a");
    let stored_b: String = conn
        .query_row(
            "SELECT role FROM task_leases WHERE task_id = 't-c24-b' AND status = 'active'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored_b, "reviewer", "independent_reviewer 落库须归一为 reviewer");
}

/// 查找侧归一：历史以 runtime role 落库的 lease（升级前数据）仍可被治理角色
/// 名称定位并释放——不再 E_LEASE_NOT_FOUND。
#[test]
fn c24_lookup_side_canonicalization_finds_legacy_runtime_role_lease() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-c24-c");
    let (token, counter) = acquire_impl(&mut conn, "t-c24-c", "implementer", "a");

    // 模拟历史行：把落库的 executor 改回 runtime 名称（= 升级前的存储形态）。
    conn.execute(
        "UPDATE task_leases SET role = 'implementer' WHERE task_id = 't-c24-c'",
        [],
    )
    .unwrap();

    // 以治理角色 executor 查找并释放（查找侧归一后应命中 implementer 行）。
    lease_release(
        &mut conn,
        &frozen(),
        &key("lease.release", "req-rel-c24-c"),
        &ReleaseInput {
            task_id: "t-c24-c".to_string(),
            role: "executor".to_string(),
            token,
            identity: Some(identity("executor")),
        },
    )
    .expect("executor 名称须能释放历史 implementer lease");

    let active: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_leases WHERE task_id = 't-c24-c' AND status = 'active'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(active, 0, "历史 lease 应已被释放");
    let _ = counter;
}

/// recover 白名单：历史 runtime-role lease 经归一后可走 executor 通道恢复
/// （修复前 role=implementer 报 invalid_params，role=executor 报 E_LEASE_NOT_FOUND）。
#[test]
fn c24_recover_accepts_legacy_runtime_role_via_canonical_channel() {
    use super::lifecycle_lease::recover_orphaned_lease_for_task;

    let mut conn = fresh_db();
    new_task(&mut conn, "t-c24-d");
    let _ = acquire_impl(&mut conn, "t-c24-d", "implementer", "a");

    // 模拟历史行 + holder 未注册（holder_registration_missing 分支）。
    conn.execute(
        "UPDATE task_leases SET role = 'implementer' WHERE task_id = 't-c24-d'",
        [],
    )
    .unwrap();

    let now = now_unix_test();
    let tx = conn.transaction().unwrap();
    let result = recover_orphaned_lease_for_task(
        &tx,
        1,
        "t-c24-d",
        "executor",
        &identity("adjudicator"),
        now,
    );
    match result {
        Ok((lease_id, fencing, reason)) => {
            assert!(!lease_id.is_empty(), "应回收并返回 lease_id");
            assert!(fencing >= 1);
            assert!(!reason.is_empty(), "应给出回收原因");
        }
        Err(err) => {
            panic!("recover 历史 implementer lease 不应失败: {err:?}");
        }
    }
}

// ============================================================================
// 跨角色独立性门禁（adjudicator-independence-gap 设计 §4.5 调整口径，
// T-1796043628048-0ec1094d step#2）。负向①-④断言具体错误码；正向⑤-⑦证
// 不误伤；step-resolve scope 用静态断言 + planner lease 归一行为断言
//（A3 "implementer scope 被拒"经主理人裁定在 C-24 归一下不可实现，不写
// 该形态的行为测试，合同 r2 修订中）。
// ============================================================================

/// 以显式 agent/session acquire（领域入口，非 SQL 直插）。
fn acquire_with(
    conn: &mut Connection,
    task_id: &str,
    role: &str,
    agent: &str,
    session: &str,
    tag: &str,
) -> (String, i64) {
    let resp = lease_acquire(
        conn,
        &frozen(),
        &key("lease.acquire", &format!("req-xgate-{task_id}-{role}-{agent}-{tag}")),
        &AcquireInput {
            task_id: task_id.to_string(),
            role: role.to_string(),
            ttl_seconds: 3600.0,
            identity: LeaseIdentity {
                agent_id: agent.to_string(),
                session_id: session.to_string(),
                model_id: "model-1".to_string(),
                role: role.to_string(),
            },
        },
    )
    .expect("acquire 应成功");
    let token = resp["token"].as_str().unwrap().to_string();
    let counter = resp["fencing_counter"].as_i64().unwrap();
    (token, counter)
}

fn release_with(
    conn: &mut Connection,
    task_id: &str,
    role: &str,
    token: &str,
    agent: &str,
    session: &str,
    tag: &str,
) {
    lease_release(
        conn,
        &frozen(),
        &key("lease.release", &format!("req-xrel-{task_id}-{role}-{agent}-{tag}")),
        &ReleaseInput {
            task_id: task_id.to_string(),
            role: role.to_string(),
            token: token.to_string(),
            identity: Some(LeaseIdentity {
                agent_id: agent.to_string(),
                session_id: session.to_string(),
                model_id: "model-1".to_string(),
                role: role.to_string(),
            }),
        },
    )
    .expect("release 应成功");
}

/// 直插 task_leases 行（供 TaskCollabStore 校验路径构造 fixture；
/// workspace_id 固定 1，expires_at 远期）。
#[allow(clippy::too_many_arguments)]
fn insert_lease_row(
    conn: &Connection,
    task_id: &str,
    lease_id: &str,
    role: &str,
    agent: &str,
    session: &str,
    status: &str,
    fencing: i64,
    raw_token: Option<&str>,
) {
    let token_hash = raw_token
        .map(|t| sha256_hex(t.as_bytes()))
        .unwrap_or_else(|| format!("hash-{lease_id}"));
    // task_leases.workspace_id 带 workspaces FK：fixture 先补父行（幂等）。
    conn.execute(
        "INSERT OR IGNORE INTO workspaces (id, name, root_path, created_at, is_active) \
         VALUES (1, 'test-ws', '/tmp/test-ws', 0.0, 1)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO task_leases \
         (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id, \
          token_hash, fencing_counter, acquired_at, expires_at, status) \
         VALUES (1, ?1, ?2, ?3, ?4, ?5, 'model-x', ?6, ?7, 0.0, 9999999999.0, ?8)",
        rusqlite::params![lease_id, task_id, role, agent, session, token_hash, fencing, status],
    )
    .unwrap();
}

/// 注册带 role/instance 的 holder（validate_reviewer_lease_*_adjudication 的
/// registration 重检需要 role=reviewer 且 session 一致）。
fn register_holder(
    conn: &Connection,
    agent: &str,
    instance: &str,
    session: &str,
    role: &str,
) {
    conn.execute(
        "INSERT INTO agent_registrations \
         (agent_id, agent_name, owner_key, registered_at, last_heartbeat, status, \
          session_id, model_id, agent_instance_id, role) \
         VALUES (?1, ?1, 'test-owner', 0.0, 9999999999.0, 'active', ?2, 'model-x', ?3, ?4) \
         ON CONFLICT(agent_id) DO UPDATE SET \
           status = 'active', last_heartbeat = 9999999999.0, \
           session_id = excluded.session_id, agent_instance_id = excluded.agent_instance_id, \
           role = excluded.role",
        rusqlite::params![agent, session, instance, role],
    )
    .unwrap();
}

fn adjudicator_identity() -> ActionIdentity {
    ActionIdentity {
        agent_id: "agent-adj".to_string(),
        agent_instance_id: "inst-adj".to_string(),
        client_id: "client-adj".to_string(),
        provider: "test".to_string(),
        model_id: "model-adj".to_string(),
        model_mode: String::new(),
        system_fingerprint: String::new(),
        session_id: "adj-sess".to_string(),
        role: "adjudicator".to_string(),
        runtime_hash: String::new(),
    }
}

fn adjudicator_role_worker_auth() -> RoleWorkerAuth {
    RoleWorkerAuth {
        role_worker_id: "agent-adjw".to_string(),
        role_instance_id: "inst-adjw".to_string(),
        role_session_id: "adjw-sess".to_string(),
        credential: "cred-adjw".to_string(),
        runtime: serde_json::json!({}),
    }
}

/// 负向①+④：同 agent_id 先 acquire executor → release，再 acquire
/// reviewer → 拒（E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE）；换 session_id
/// 规避 → 仍拒；adjudicator 目标同拒。
#[test]
fn cross_role_gate_rejects_released_executor_then_governance_acquire() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-xgate-1");
    let (token, _counter) =
        acquire_with(&mut conn, "t-xgate-1", "executor", "agent-impl", "sess-impl-1", "a");
    release_with(&mut conn, "t-xgate-1", "executor", &token, "agent-impl", "sess-impl-1", "a");

    // ① 同 agent 同 session → 拒
    let err = lease_acquire(
        &mut conn,
        &frozen(),
        &key("lease.acquire", "req-xgate-1-reviewer-same"),
        &AcquireInput {
            task_id: "t-xgate-1".to_string(),
            role: "reviewer".to_string(),
            ttl_seconds: 3600.0,
            identity: LeaseIdentity {
                agent_id: "agent-impl".to_string(),
                session_id: "sess-impl-1".to_string(),
                model_id: "model-1".to_string(),
                role: "reviewer".to_string(),
            },
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE);

    // ④ 换 session_id 规避 → 仍拒（按 agent_id 匹配）
    let err = lease_acquire(
        &mut conn,
        &frozen(),
        &key("lease.acquire", "req-xgate-1-reviewer-newsess"),
        &AcquireInput {
            task_id: "t-xgate-1".to_string(),
            role: "reviewer".to_string(),
            ttl_seconds: 3600.0,
            identity: LeaseIdentity {
                agent_id: "agent-impl".to_string(),
                session_id: "sess-impl-2".to_string(),
                model_id: "model-1".to_string(),
                role: "reviewer".to_string(),
            },
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE);

    // adjudicator 目标同拒
    let err = lease_acquire(
        &mut conn,
        &frozen(),
        &key("lease.acquire", "req-xgate-1-adjudicator"),
        &AcquireInput {
            task_id: "t-xgate-1".to_string(),
            role: "adjudicator".to_string(),
            ttl_seconds: 3600.0,
            identity: LeaseIdentity {
                agent_id: "agent-impl".to_string(),
                session_id: "sess-impl-1".to_string(),
                model_id: "model-1".to_string(),
                role: "adjudicator".to_string(),
            },
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE);
}

/// 负向②：同 agent 有 executor 历史（领域路径产生），verdict.submit
/// 由该 agent 以 reviewer 身份提交 → 拒（门禁位于 lease 重检之前，
/// 无需 contract/lease 后续脚手架）。
#[test]
fn cross_role_gate_rejects_verdict_by_agent_with_executor_history() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-xgate-v");
    let (token, _counter) =
        acquire_with(&mut conn, "t-xgate-v", "executor", "agent-hist", "sess-hist", "a");
    release_with(&mut conn, "t-xgate-v", "executor", &token, "agent-hist", "sess-hist", "a");

    let input = VerdictInput {
        task_id: "t-xgate-v".to_string(),
        step_id: "s-1".to_string(),
        overall: "pass".to_string(),
        phase: "blind_first_pass".to_string(),
        clause_results: "[]".to_string(),
        findings: "[]".to_string(),
        task_contract: ContractTriple { id: "TC-x".into(), revision: 1, hash: "h".into() },
        role_contract: ContractTriple { id: "rcr-x".into(), revision: 1, hash: "h".into() },
        amendment_ref: String::new(),
        snapshot_id: String::new(),
        view_manifest_hash: String::new(),
        attestation: String::new(),
        acting_role: "reviewer".to_string(),
        agent_id: "agent-hist".to_string(),
        session_id: "sess-hist".to_string(),
        model_id: "model-1".to_string(),
        lease_token: "unused".to_string(),
        fencing_counter: 0,
        created_by: "test-creator".to_string(),
    };
    let err = submit_verdict(
        &mut conn,
        &frozen(),
        &VerdictLedgerKey {
            workspace_instance_id: "ws-inst-1".to_string(),
            method: "verdict.submit".to_string(),
            request_id: "req-xgate-verdict-reject".to_string(),
        },
        &input,
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE);
}

/// 负向③：legacy adjudication 路径——reviewer lease holder 有本 task
/// executor 历史 → 拒；正向对照：删除历史后同一 holder 通过。
#[test]
fn adjudication_rejects_holder_with_executor_history_and_passes_clean_holder() {
    let dir = tempfile::tempdir().unwrap();
    let store = TaskCollabStore::new(dir.path().join("store.db"))
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let conn = store.conn.lock().unwrap();
    let token = "reviewer-raw-token-adj";
    insert_lease_row(&conn, "t-xgate-adj", "l-rev-adj", "reviewer", "agent-rev", "rev-sess", "active", 5, Some(token));
    insert_lease_row(&conn, "t-xgate-adj", "l-hist-adj", "executor", "agent-rev", "rev-sess", "released", 1, None);
    register_holder(&conn, "agent-rev", "inst-rev", "rev-sess", "reviewer");

    let err = store
        .validate_reviewer_lease_for_adjudication(&conn, "t-xgate-adj", token, 5, &adjudicator_identity())
        .unwrap_err();
    assert_eq!(err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE);

    // 正向对照：无 executor 历史的同一 holder → 三者分离 + registration 校验通过
    conn.execute("DELETE FROM task_leases WHERE lease_id = 'l-hist-adj'", []).unwrap();
    store
        .validate_reviewer_lease_for_adjudication(&conn, "t-xgate-adj", token, 5, &adjudicator_identity())
        .expect("无 implementer 历史的 holder 应通过 adjudication 校验");
}

/// 负向③b：role_worker_v1 server-side proof 路径——holder 有本 task
/// executor 历史 → 拒（覆盖 step#0 补漏入口）。
#[test]
fn reviewer_lease_proof_server_side_rejects_holder_with_executor_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = TaskCollabStore::new(dir.path().join("store.db"))
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let conn = store.conn.lock().unwrap();
    insert_lease_row(&conn, "t-xgate-proof", "l-rev-proof", "reviewer", "agent-rev", "rev-sess", "active", 5, Some("proof-raw-token"));
    insert_lease_row(&conn, "t-xgate-proof", "l-hist-proof", "executor", "agent-rev", "rev-sess", "released", 1, None);
    register_holder(&conn, "agent-rev", "inst-rev", "rev-sess", "reviewer");

    let err = store
        .validate_reviewer_lease_proof_server_side(
            &conn,
            "t-xgate-proof",
            "l-rev-proof",
            5,
            &adjudicator_role_worker_auth(),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE);
}

/// 正向⑤：不同 agent_id 的 executor→reviewer 交接全链通过。
#[test]
fn cross_role_gate_allows_different_agent_full_handoff() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-xgate-handoff");
    let (token, _counter) =
        acquire_with(&mut conn, "t-xgate-handoff", "executor", "agent-impl", "sess-impl", "a");
    release_with(&mut conn, "t-xgate-handoff", "executor", &token, "agent-impl", "sess-impl", "a");
    let (_t2, _c2) =
        acquire_with(&mut conn, "t-xgate-handoff", "reviewer", "agent-rev", "sess-rev", "b");
}

/// 正向⑥：无 implementer 历史的 reviewer——acquire 通过；verdict 提交
/// 不被跨角色门禁拒绝（后续在 lease 重检处按既有语义失败）。
#[test]
fn cross_role_gate_allows_clean_reviewer_acquire_and_verdict() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-xgate-clean");
    let (_t1, _c1) =
        acquire_with(&mut conn, "t-xgate-clean", "reviewer", "agent-clean", "sess-clean", "a");

    let input = VerdictInput {
        task_id: "t-xgate-clean".to_string(),
        step_id: "s-1".to_string(),
        overall: "pass".to_string(),
        phase: "blind_first_pass".to_string(),
        clause_results: "[]".to_string(),
        findings: "[]".to_string(),
        task_contract: ContractTriple { id: "TC-x".into(), revision: 1, hash: "h".into() },
        role_contract: ContractTriple { id: "rcr-x".into(), revision: 1, hash: "h".into() },
        amendment_ref: String::new(),
        snapshot_id: String::new(),
        view_manifest_hash: String::new(),
        attestation: String::new(),
        acting_role: "reviewer".to_string(),
        agent_id: "agent-clean".to_string(),
        session_id: "sess-clean".to_string(),
        model_id: "model-1".to_string(),
        lease_token: "unused".to_string(),
        fencing_counter: 0,
        created_by: "test-creator".to_string(),
    };
    let err = submit_verdict(
        &mut conn,
        &frozen(),
        &VerdictLedgerKey {
            workspace_instance_id: "ws-inst-1".to_string(),
            method: "verdict.submit".to_string(),
            request_id: "req-xgate-verdict-clean".to_string(),
        },
        &input,
    )
    .unwrap_err();
    assert_ne!(
        err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE,
        "无 implementer 历史的 reviewer 不得被跨角色门禁拒绝"
    );
}

/// 正向⑦：governance→implementer 方向 v1 不拦——agent 先持 reviewer
/// lease（released），再 acquire executor 类 lease → 通过（step-resolve
/// 工作流依赖的方向性规则）。
#[test]
fn cross_role_gate_does_not_block_governance_to_implementer_direction() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-xgate-g2i");
    let (token, _counter) =
        acquire_with(&mut conn, "t-xgate-g2i", "reviewer", "agent-gov", "sess-gov", "a");
    release_with(&mut conn, "t-xgate-g2i", "reviewer", &token, "agent-gov", "sess-gov", "a");
    let (_t2, _c2) =
        acquire_with(&mut conn, "t-xgate-g2i", "executor", "agent-gov", "sess-gov", "b");
}

/// step-resolve scope 语义化（§4.4/§7-2）：静态断言 handle_task_step_resolve
/// 传入的作用域字面为 "planner"；行为断言 planner scope 经 C-24 归一命中
/// executor 类 active lease 行（"implementer scope 被拒"不可实现，见模块注释）。
#[test]
fn step_resolve_scope_is_planner_literal_and_resolves_executor_class_lease() {
    // 静态断言（源码级，Windows CRLF 归一后匹配）
    let src = include_str!("../task_collab_lifecycle.rs").replace("\r\n", "\n");
    assert!(
        src.contains("// step-resolve lease 作用域语义化"),
        "handle_task_step_resolve 应带作用域语义化注释锚点"
    );
    assert!(
        src.contains("self.validate_lease_for_mutation(\n            &tx,\n            task_id,\n            \"planner\","),
        "handle_task_step_resolve 的 validate_lease_for_mutation 作用域字面应为 \"planner\""
    );

    // 行为断言：planner scope 归一后命中 executor 类 active lease
    let dir = tempfile::tempdir().unwrap();
    let store = TaskCollabStore::new(dir.path().join("store.db"))
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let conn = store.conn.lock().unwrap();
    let token = "planner-scope-raw-token";
    insert_lease_row(&conn, "t-xgate-scope", "l-planner", "executor", "agent-pl", "pl-sess", "active", 3, Some(token));
    store
        .validate_lease_for_mutation(&conn, "t-xgate-scope", "planner", token, 3, None)
        .expect("planner scope 应命中 C-24 executor 类 active lease 行");
    let err = store
        .validate_lease_for_mutation(&conn, "t-xgate-none", "planner", "tok", 1, None)
        .unwrap_err();
    assert_eq!(err.code, "E_LEASE_NOT_FOUND");
}

// ============================================================================
// 生产入口 store 级负向测试（BLOCKED verdict V-69e1a709 💭 finding；设计 §9.2）：
// TaskCollabStore 生产 handler 与 task_loop 域层同构异体，门禁必须在生产入口
// 可达——以下用例直接驱动 store 方法级入口断言 E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE。
// ============================================================================

fn store_peer() -> crate::daemon::dispatch::PeerCredential {
    crate::daemon::dispatch::PeerCredential::new_unix(1000, 1000, 4321)
}

fn store_ident(agent: &str, instance: &str, session: &str, role: &str) -> serde_json::Value {
    serde_json::json!({
        "agent_id": agent,
        "agent_instance_id": instance,
        "session_id": session,
        "model_id": "model-store",
        "role": role,
    })
}

/// store DB 预置 workspace（lease FK）+ task 行 + authority capture + 不可变
/// binding（生产入口解析用；镜像 task_collab_test_support::seed_task_binding 口径）。
fn store_seed_binding(store: &TaskCollabStore, task_id: &str) {
    let ts = 1_700_000_000.0_f64;
    let conn = store.conn.lock().unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO workspaces (id, name, root_path, created_at, is_active) \
         VALUES (1, 'test-ws', '/tmp/test-ws', 0.0, 1)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO tasks (id, title, description, creator, status, created_at, updated_at, parent_id) \
         VALUES (?1, 'test task', '', 'test', 'open', ?2, ?2, '')",
        rusqlite::params![task_id, ts],
    )
    .unwrap();
    let root_hash = crate::canonicalize::sha256_hex("/tmp/test-ws".as_bytes());
    let manifest_payload = serde_json::json!({
        "workspace_id": 1,
        "workspace_name": "test-ws",
        "root_path_hash": root_hash,
        "manifest_format_version": "workspace-manifest-c14n/v1",
    });
    let manifest_payload_json = manifest_payload.to_string();
    let manifest_hash = crate::canonicalize::sha256_hex(manifest_payload_json.as_bytes());
    let identity_hash = super::create::registry_identity_hash(
        "ws-inst-test",
        &root_hash,
        &root_hash,
        &manifest_hash,
    );
    let registry_payload = serde_json::json!({
        "workspace_instance_id": "ws-inst-test",
        "client_view_root_hash": root_hash,
        "host_real_root_hash": root_hash,
        "workspace_manifest_hash": manifest_hash,
    })
    .to_string();
    let revision: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(capture_revision), 0) + 1 \
             FROM workspace_authority_captures WHERE workspace_id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO workspace_authority_captures \
         (workspace_capture_id, workspace_id, capture_revision, supersedes_capture_id, \
          daemon_workspace_id, workspace_instance_id, capture_canonicalization_version, \
          capture_canonicalization_rules_hash, registry_identity_payload_json, \
          registry_identity_hash, workspace_manifest_payload_json, workspace_manifest_hash, \
          client_view_root_hash, host_real_root_hash, created_by, authoritative_created_at) \
         VALUES (?1, 1, ?2, NULL, 0, 'ws-inst-test', 'workspace-capture-c14n/v1', \
                 'test-rules-hash', ?3, ?4, ?5, ?6, ?7, ?7, 'test', ?8)",
        rusqlite::params![
            format!("cap-store-{task_id}"),
            revision,
            registry_payload,
            identity_hash,
            manifest_payload_json,
            manifest_hash,
            root_hash,
            ts,
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO task_workspace_bindings \
         (task_id, workspace_id, workspace_binding_id, workspace_capture_id, \
          created_by, authoritative_created_at) \
         VALUES (?1, 1, ?2, ?3, 'test', ?4)",
        rusqlite::params![
            task_id,
            format!("tb-store-{task_id}"),
            format!("cap-store-{task_id}"),
            ts,
        ],
    )
    .unwrap();
}

/// 负向（生产入口①）：有 executor 类历史（经生产 handle_lease_acquire 产生并
/// released）的 agent_id 经 handle_lease_acquire 取 reviewer lease → 拒。
#[test]
fn store_lease_acquire_rejects_agent_with_executor_history_for_reviewer() {
    let dir = tempfile::tempdir().unwrap();
    let store = TaskCollabStore::new(dir.path().join("store.db"))
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    store_seed_binding(&store, "T-XGATE-STORE-ACQ");
    let ident = store_ident("agent-store-impl", "inst-store-impl", "sess-store-impl", "implementer");
    // 生产入口产生 executor 类历史：acquire → release
    let lease = store
        .handle_lease_acquire(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-ACQ", "role": "implementer",
                "ttl_seconds": 3600.0, "identity": ident,
            }),
        )
        .unwrap();
    store
        .handle_lease_release(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-ACQ", "role": "implementer",
                "token": lease["token"], "identity": ident,
            }),
        )
        .unwrap();
    // 同 agent（换 session 规避）经生产入口取 reviewer lease → 拒
    let err = store
        .handle_lease_acquire(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-ACQ", "role": "reviewer",
                "ttl_seconds": 3600.0,
                "identity": store_ident("agent-store-impl", "inst-store-impl", "sess-store-impl-2", "reviewer"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE);
    // 正向对照：不同 agent 取 reviewer lease → 通过
    store
        .handle_lease_acquire(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-ACQ", "role": "reviewer",
                "ttl_seconds": 3600.0,
                "identity": store_ident("agent-store-rev", "inst-store-rev", "sess-store-rev", "reviewer"),
            }),
        )
        .expect("无 implementer 历史的不同 agent 应能经生产入口取 reviewer lease");
}

/// 负向（生产入口②）：有 executor 类历史的 agent 经 handle_verdict_submit
/// 以 reviewer 身份提交 → 拒（门禁位于 lease/contract 校验之前，凭证可占位）。
#[test]
fn store_verdict_submit_rejects_agent_with_executor_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = TaskCollabStore::new(dir.path().join("store.db"))
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    store_seed_binding(&store, "T-XGATE-STORE-VERDICT");
    // 经生产入口制造 executor 类历史
    let ident = store_ident("agent-store-hist", "inst-store-hist", "sess-store-hist", "implementer");
    let lease = store
        .handle_lease_acquire(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-VERDICT", "role": "implementer",
                "ttl_seconds": 3600.0, "identity": ident,
            }),
        )
        .unwrap();
    store
        .handle_lease_release(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-VERDICT", "role": "implementer",
                "token": lease["token"], "identity": ident,
            }),
        )
        .unwrap();
    let err = store
        .handle_verdict_submit(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-VERDICT",
                "step_id": "s-1",
                "contract_id": "TC-x",
                "contract_hash": "sha256:x",
                "contract_revision": 1,
                "role_contract_id": "rcr-x",
                "role_contract_hash": "sha256:x",
                "role_contract_revision": 1,
                "overall": "pass",
                "phase": "blind_first_pass",
                "clause_results": [],
                "findings": [],
                "attestation": "attest",
                "view_manifest_hash": "vmh",
                "request_id": "req-xgate-store-verdict",
                "lease_token": "unused",
                "fencing_counter": 0,
                "identity": store_ident("agent-store-hist", "inst-store-hist", "sess-store-hist", "reviewer"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE);
}

/// 负向（生产入口③）：task.apply 的 reviewer lease holder 有本 task executor
/// 历史 → 拒（validate_lease_for_mutation 通过后由 holder 历史门禁拒绝）。
#[test]
fn store_task_apply_rejects_reviewer_holder_with_executor_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = TaskCollabStore::new(dir.path().join("store.db"))
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    store_seed_binding(&store, "T-XGATE-STORE-APPLY");
    let ident = store_ident("agent-store-hold", "inst-store-hold", "sess-store-hold", "implementer");
    let lease = store
        .handle_lease_acquire(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-APPLY", "role": "implementer",
                "ttl_seconds": 3600.0, "identity": ident,
            }),
        )
        .unwrap();
    store
        .handle_lease_release(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-APPLY", "role": "implementer",
                "token": lease["token"], "identity": ident,
            }),
        )
        .unwrap();
    // 同 agent 的 reviewer lease：生产 acquire 入口已被门禁①拦截（本批接线），
    // 因此此处以 fixture 直插模拟"历史遗留/bridge 签发"的 active reviewer lease
    // ——apply/close 防线正是针对该威胁面（设计 §9.2-3）。
    insert_lease_row(
        &store.conn.lock().unwrap(),
        "T-XGATE-STORE-APPLY",
        "l-store-apply-rev",
        "reviewer",
        "agent-store-hold",
        "sess-store-hold",
        "active",
        5,
        Some("apply-holder-token"),
    );
    // apply：validate_lease_for_mutation 通过（token/fencing 一致，identity 未提供），
    // 但 holder 有 executor 历史 → E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE
    let err = store
        .handle_task_apply(
            store_peer(),
            &serde_json::json!({
                "task_id": "T-XGATE-STORE-APPLY",
                "lease_token": "apply-holder-token",
                "fencing_counter": 5,
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_GOVERNANCE_CROSS_ROLE_INDEPENDENCE);
}

// ============================================================================
// REQ-LEASE-AMBIGUOUS-ACTIVE R2 行为级取证（T-1796091515334-939d4a7c /
// verdict V-1784680fc241f4e03b3137db 🔴）：task_loop 领域路径五处检测点
// （validate :356 / recover :536 / write_acquire :1101 / write_renew :1332 /
// write_release :1508）与 task.handoff source 授权重检（report_handoff
// ::check_lease）逐一构造双 active 行断言 E_LEASE_AMBIGUOUS_ACTIVE 且零写入。
// 纯测试补充，实现代码零改动。
// ============================================================================

/// 直插同 task 的双 active 行（executor 治理角色的 runtime 变体集两行）。
#[allow(clippy::too_many_arguments)]
fn seed_double_active(
    conn: &Connection,
    task_id: &str,
    lease_a: &str,
    role_a: &str,
    tok_a: &str,
    fence_a: i64,
    lease_b: &str,
    role_b: &str,
    tok_b: &str,
    fence_b: i64,
) {
    insert_lease_row(conn, task_id, lease_a, role_a, "amb-agent", "amb-sess", "active", fence_a, Some(tok_a));
    insert_lease_row(conn, task_id, lease_b, role_b, "amb-agent", "amb-sess", "active", fence_b, Some(tok_b));
}

/// 断言该 task 恰好两行、全部 active、counter 与 token_hash 未被写入。
fn assert_double_rows_untouched(conn: &Connection, task_id: &str, fence_a: i64, fence_b: i64, tok_a: &str, tok_b: &str) {
    let rows: Vec<(String, i64, String)> = conn
        .prepare(&format!(
            "SELECT token_hash, fencing_counter, status FROM task_leases WHERE task_id = '{task_id}' ORDER BY id"
        ))
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2, "恰好两行（无新增第三行、无回收）");
    assert_eq!(rows[0].0, sha256_hex(tok_a.as_bytes()));
    assert_eq!(rows[0].1, fence_a);
    assert_eq!(rows[0].2, "active");
    assert_eq!(rows[1].0, sha256_hex(tok_b.as_bytes()));
    assert_eq!(rows[1].1, fence_b);
    assert_eq!(rows[1].2, "active");
}

/// write_acquire 检测点（lifecycle_lease.rs :1101）：双 active 行下 task_loop
/// acquire 必须 fail-closed，不新增第三行、不回收任何一行。
#[test]
fn ambiguous_active_rejected_by_task_loop_write_acquire() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-amb-acq");
    seed_double_active(&conn, "t-amb-acq", "L-ta1", "implementer", "tok-old", 3, "L-ta2", "executor", "tok-new", 5);

    let err = lease_acquire(
        &mut conn,
        &frozen(),
        &key("lease.acquire", "req-amb-acq"),
        &AcquireInput {
            task_id: "t-amb-acq".to_string(),
            role: "implementer".to_string(),
            ttl_seconds: 3600.0,
            identity: LeaseIdentity {
                agent_id: "amb-agent".to_string(),
                session_id: "amb-sess".to_string(),
                model_id: "model-x".to_string(),
                role: "implementer".to_string(),
            },
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active 行下 task_loop acquire 必须 fail-closed");
    assert_double_rows_untouched(&conn, "t-amb-acq", 3, 5, "tok-old", "tok-new");
}

/// write_renew 检测点（:1332）：双 active 行下 renew 拒绝且零写入。
#[test]
fn ambiguous_active_rejected_by_task_loop_write_renew() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-amb-ren");
    seed_double_active(&conn, "t-amb-ren", "L-tr1", "implementer", "tok-old", 3, "L-tr2", "executor", "tok-new", 5);

    let err = lease_renew(
        &mut conn,
        &frozen(),
        &key("lease.renew", "req-amb-ren"),
        &RenewInput {
            task_id: "t-amb-ren".to_string(),
            role: "implementer".to_string(),
            token: "tok-old".to_string(),
            ttl_seconds: 3600.0,
            fencing_counter: Some(3),
            identity: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active 行下 task_loop renew 必须 fail-closed");
    assert_double_rows_untouched(&conn, "t-amb-ren", 3, 5, "tok-old", "tok-new");
    let renew_events: i64 = conn
        .query_row("SELECT COUNT(*) FROM task_lease_events WHERE event_type = 'renew'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(renew_events, 0, "renew 拒绝不得追加审计事件");
}

/// write_release 检测点（:1508）：双 active 行下 release 拒绝，任何一行不得被置 released。
#[test]
fn ambiguous_active_rejected_by_task_loop_write_release() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-amb-rel");
    seed_double_active(&conn, "t-amb-rel", "L-trel1", "implementer", "tok-old", 3, "L-trel2", "executor", "tok-new", 5);

    let err = lease_release(
        &mut conn,
        &frozen(),
        &key("lease.release", "req-amb-rel"),
        &ReleaseInput {
            task_id: "t-amb-rel".to_string(),
            role: "implementer".to_string(),
            token: "tok-old".to_string(),
            identity: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active 行下 task_loop release 必须 fail-closed");
    assert_double_rows_untouched(&conn, "t-amb-rel", 3, 5, "tok-old", "tok-new");
}

/// recover 检测点（:536）：双 active 行下 task-scoped recovery 必须 fail-closed，
/// 不回收任何一行、不追加 expire 事件。
#[test]
fn ambiguous_active_rejected_by_task_loop_recover() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-amb-rec");
    seed_double_active(&conn, "t-amb-rec", "L-trec1", "implementer", "tok-old", 3, "L-trec2", "executor", "tok-new", 5);

    let tx = conn.transaction().unwrap();
    let err = recover_orphaned_lease_for_task(
        &tx,
        1,
        "t-amb-rec",
        "executor",
        &identity("adjudicator"),
        now_unix_test(),
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active 行下 recovery 必须 fail-closed");
    drop(tx); // 无写入，回滚无副作用
    assert_double_rows_untouched(&conn, "t-amb-rec", 3, 5, "tok-old", "tok-new");
    let expire_events: i64 = conn
        .query_row("SELECT COUNT(*) FROM task_lease_events WHERE event_type = 'expire'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(expire_events, 0, "recover 拒绝不得追加 expire 事件");
}

/// validate_lease_for_mutation 检测点（:356）经 task_loop apply/close 受保护写
/// 入口触达：reviewer 变体集双 active 行下 apply 与 close 均 fail-closed。
#[test]
fn ambiguous_active_rejected_by_task_loop_apply_and_close_validate() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-amb-adj");
    seed_double_active(&conn, "t-amb-adj", "L-tadj1", "reviewer", "tok-r1", 1, "L-tadj2", "independent_reviewer", "tok-r2", 2);

    let err = apply_task(
        &mut conn,
        &frozen(),
        &key("task.apply", "req-amb-adj"),
        &ApplyInput {
            task_id: "t-amb-adj".to_string(),
            reviewer: "reviewer".to_string(),
            lease_token: "tok-r1".to_string(),
            fencing_counter: 1,
            identity: Some(identity("reviewer")),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active reviewer 变体行下 task_loop apply 必须 fail-closed");

    let err = close_task(
        &mut conn,
        &frozen(),
        &key("task.close", "req-amb-close"),
        &CloseInput {
            task_id: "t-amb-adj".to_string(),
            reviewer: "reviewer".to_string(),
            lease_token: "tok-r2".to_string(),
            fencing_counter: 2,
            identity: Some(identity("reviewer")),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active reviewer 变体行下 task_loop close 必须 fail-closed");

    assert_double_rows_untouched(&conn, "t-amb-adj", 1, 2, "tok-r1", "tok-r2");
    let status: String = conn
        .query_row("SELECT status FROM tasks WHERE id = 't-amb-adj'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "open", "apply/close 校验失败不得改变 task data");
}

/// task.report/handoff 写入校验（report_handoff.rs::check_lease，workspace_id=None
/// 检测点）：双 active 行下 source 授权重检必须 fail-closed，零写入、无 handoff 事件。
#[test]
fn ambiguous_active_rejected_by_task_handoff_lease_recheck() {
    let mut conn = fresh_db();
    new_task(&mut conn, "t-amb-report");
    seed_double_active(&conn, "t-amb-report", "L-trep1", "implementer", "tok-old", 3, "L-trep2", "executor", "tok-new", 5);

    let input = HandoffInput {
        task_id: "t-amb-report".to_string(),
        step_id: "1".to_string(),
        source_role: "executor".to_string(),
        target_role: "reviewer".to_string(),
        reason: "已完成，请求评审".to_string(),
        outcome: "executor_ready_for_review".to_string(),
        task_contract: HandoffContractTriple {
            id: "tc-1".to_string(),
            revision: 1,
            hash: "sha256:t".to_string(),
        },
        role_contract: HandoffContractTriple {
            id: "rcr-1".to_string(),
            revision: 1,
            hash: "sha256:r".to_string(),
        },
        required_new_instance: false,
        required_new_session: false,
        acting_role: "implementer".to_string(),
        agent_id: "amb-agent".to_string(),
        session_id: "amb-sess".to_string(),
        model_id: "model-x".to_string(),
        lease_token: "tok-old".to_string(),
        fencing_counter: 3,
        created_by: "test-handoff".to_string(),
    };
    let err = submit_handoff(
        &mut conn,
        &frozen(),
        &HandoffLedgerKey {
            workspace_instance_id: "ws-inst-1".to_string(),
            method: "task.handoff".to_string(),
            request_id: "req-amb-handoff".to_string(),
        },
        &input,
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active 行下 task.report/handoff 授权重检必须 fail-closed");

    assert_double_rows_untouched(&conn, "t-amb-report", 3, 5, "tok-old", "tok-new");
    let handoff_events: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_events WHERE reason_code = 'handoff_structured'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(handoff_events, 0, "校验失败不得追加 handoff 事件");
}
