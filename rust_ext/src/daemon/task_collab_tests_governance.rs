//! task_collab governance、contract、evidence 和 verdict 测试。

use super::support::*;
use super::*;
use rusqlite::Connection;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[test]
fn begin_immediate_retries_only_before_writer_transaction_is_acquired() {
    let (_dir, db_path) = temp_db();
    let (locked_tx, locked_rx) = mpsc::channel();
    let blocker_path = db_path.clone();
    let blocker = thread::spawn(move || {
        let conn = Connection::open(blocker_path).unwrap();
        conn.busy_timeout(Duration::from_millis(25)).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS busy_retry_probe (id INTEGER PRIMARY KEY);
             BEGIN IMMEDIATE;",
        )
        .unwrap();
        locked_tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(750));
        conn.execute_batch("COMMIT").unwrap();
    });

    locked_rx.recv().unwrap();
    let mut contender = Connection::open(&db_path).unwrap();
    contender.busy_timeout(Duration::from_millis(25)).unwrap();
    let transaction = begin_immediate_with_retry(&mut contender, "busy-retry-test").unwrap();
    transaction.commit().unwrap();
    blocker.join().unwrap();
}

#[test]
fn begin_immediate_returns_after_bounded_busy_retries() {
    let (_dir, db_path) = temp_db();
    let (locked_tx, locked_rx) = mpsc::channel();
    let blocker_path = db_path.clone();
    let blocker = thread::spawn(move || {
        let conn = Connection::open(blocker_path).unwrap();
        conn.busy_timeout(Duration::from_millis(10)).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS busy_retry_probe (id INTEGER PRIMARY KEY);
             BEGIN IMMEDIATE;",
        )
        .unwrap();
        locked_tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(4000));
        conn.execute_batch("COMMIT").unwrap();
    });

    locked_rx.recv().unwrap();
    let contender = Connection::open(&db_path).unwrap();
    contender.busy_timeout(Duration::from_millis(10)).unwrap();
    let error = begin_immediate_with_retry(&contender, "bounded-busy-test").unwrap_err();
    assert_eq!(error.code, "internal_error");
    assert!(error.message.contains("开启 bounded-busy-test 事务失败"));
    blocker.join().unwrap();
}

#[test]
fn test_stale_claim_cannot_be_taken_over_by_different_role() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-CLAIM-STALE-CROSS-ROLE",
                "title": "cross role must conflict",
                "steps": [{"action": "implement", "target_file": "a.rs"}],
            }),
        )
        .unwrap();
    register_agent_with_identity(
        &store,
        &peer,
        "cross-old",
        "cross-old-inst",
        "cross-old-sess",
        "executor",
    );
    store
        .handle_task_claim(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-CLAIM-STALE-CROSS-ROLE",
                "agent_session_id": "cross-old-sess",
                "identity": {
                    "agent_id": "cross-old", "agent_instance_id": "cross-old-inst",
                    "client_id": "test", "provider": "test", "model_id": "model-old",
                    "session_id": "cross-old-sess", "role": "executor",
                },
            }),
        )
        .unwrap();
    store
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE agent_registrations SET last_heartbeat = 0 WHERE agent_id = 'cross-old'",
            [],
        )
        .unwrap();
    register_agent_with_identity(
        &store,
        &peer,
        "cross-reviewer",
        "cross-reviewer-inst",
        "cross-reviewer-sess",
        "reviewer",
    );
    let err = store
        .handle_task_claim(
            peer,
            &serde_json::json!({
                "task_id": "T-CLAIM-STALE-CROSS-ROLE",
                "agent_session_id": "cross-reviewer-sess",
                "identity": {
                    "agent_id": "cross-reviewer", "agent_instance_id": "cross-reviewer-inst",
                    "client_id": "test", "provider": "test", "model_id": "model-reviewer",
                    "session_id": "cross-reviewer-sess", "role": "reviewer",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "task_conflict");
}

#[test]
fn test_orphan_claim_recovery_requires_stale_owner_and_preserves_step_state() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-CLAIM-RECOVER",
                "title": "recover",
                "steps": [
                    {"action": "report", "target_file": "a.rs"},
                    {"action": "fix_defect", "target_file": "b.rs"}
                ],
            }),
        )
        .unwrap();

    let old = serde_json::json!({
        "agent_id": "agent-old",
        "agent_instance_id": "old-instance",
        "client_id": "test",
        "provider": "test",
        "model_id": "model-old",
        "session_id": "old-session",
        "role": "implementer",
    });
    register_agent_with_identity(
        &store,
        &peer,
        "agent-old",
        "old-instance",
        "old-session",
        "implementer",
    );
    store
        .handle_task_claim(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-CLAIM-RECOVER",
                "agent_session_id": "old-session",
                "identity": old,
            }),
        )
        .unwrap();

    register_agent_with_identity(
        &store,
        &peer,
        "agent-adjudicator",
        "adjudicator-instance",
        "adjudicator-session",
        "adjudicator",
    );
    // 让旧 owner 明确失联；不能依赖客户端时间戳。
    store
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE agent_registrations SET last_heartbeat = 0 WHERE session_id = 'old-session'",
            [],
        )
        .unwrap();

    // P0-G：跨角色恢复——reviewer lease 必须由独立 Reviewer 持有
    // （agent/instance/session 均与 Adjudicator 不同），Adjudicator 只执行恢复。
    register_agent_with_identity(
        &store,
        &peer,
        "agent-reviewer",
        "reviewer-instance",
        "reviewer-session",
        "reviewer",
    );
    let lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-CLAIM-RECOVER",
                "role": "reviewer",
                "identity": {
                    "agent_id": "agent-reviewer",
                    "agent_instance_id": "reviewer-instance",
                    "client_id": "test",
                    "provider": "test",
                    "model_id": "model-reviewer",
                    "session_id": "reviewer-session",
                    "role": "reviewer",
                },
            }),
        )
        .unwrap();
    let recover_params = serde_json::json!({
        "request_id": "recover-request-1",
        "task_id": "T-CLAIM-RECOVER",
        "reason": "原 owner session 已失联，需要恢复 fix_defect 工作流",
        "lease_token": lease["token"],
        "fencing_counter": lease["fencing_counter"],
        "identity": {
            "agent_id": "agent-adjudicator",
            "agent_instance_id": "adjudicator-instance",
            "client_id": "test",
            "provider": "test",
            "model_id": "model-adjudicator",
            "session_id": "adjudicator-session",
            "role": "adjudicator",
        },
    });
    let recovered = store
        .handle_task_claim_recover(peer.clone(), &recover_params)
        .unwrap();
    assert_eq!(recovered["claim_status"], "released");
    assert_eq!(recovered["old_session_id"], "old-session");
    assert_eq!(
        store.get_task_claim_info(&store.conn.lock().unwrap(), "T-CLAIM-RECOVER"),
        (None, None)
    );

    // recovery 只释放 claim；步骤状态和历史 evidence 不被重写，新的 Executor 再显式 claim。
    let new_executor = serde_json::json!({
        "agent_id": "agent-new",
        "agent_instance_id": "new-instance",
        "client_id": "test",
        "provider": "test",
        "model_id": "model-new",
        "session_id": "new-session",
        "role": "implementer",
    });
    register_agent_with_identity(
        &store,
        &peer,
        "agent-new",
        "new-instance",
        "new-session",
        "implementer",
    );
    let claimed = store
        .handle_task_claim(
            peer,
            &serde_json::json!({
                "task_id": "T-CLAIM-RECOVER",
                "agent_session_id": "new-session",
                "identity": new_executor,
            }),
        )
        .unwrap();
    assert_eq!(claimed["claimed_by"], "new-session");
    assert_eq!(claimed["step_index"], 0);

    let replay = store
        .handle_task_claim_recover(PeerCredential::new_unix(1000, 1000, 1234), &recover_params)
        .unwrap();
    assert_eq!(replay["recovery_event_id"], recovered["recovery_event_id"]);
    assert_eq!(
        replay["replayed"], false,
        "同 request_id 应返回第一次确定性结果"
    );
}

#[test]
fn test_orphan_claim_recovery_rejects_fresh_owner() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-CLAIM-RECOVER-FRESH",
                "title": "recover fresh",
                "steps": [{"action": "implement", "target_file": "a.rs"}],
            }),
        )
        .unwrap();
    let old = serde_json::json!({
        "agent_id": "agent-fresh-old",
        "agent_instance_id": "fresh-old-instance",
        "client_id": "test",
        "provider": "test",
        "model_id": "model-old",
        "session_id": "fresh-old-session",
        "role": "implementer",
    });
    register_agent_with_identity(
        &store,
        &peer,
        "agent-fresh-old",
        "fresh-old-instance",
        "fresh-old-session",
        "implementer",
    );
    store
        .handle_task_claim(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-CLAIM-RECOVER-FRESH",
                "agent_session_id": "fresh-old-session",
                "identity": old,
            }),
        )
        .unwrap();
    register_agent_with_identity(
        &store,
        &peer,
        "agent-fresh-adjudicator",
        "fresh-adjudicator-instance",
        "fresh-adjudicator-session",
        "adjudicator",
    );
    // P0-G：独立 Reviewer 持 lease（fresh owner 场景下跨角色校验也必须先通过
    // reviewer lease 门禁，才能到达 E_CLAIM_OWNER_ACTIVE 判定）。
    register_agent_with_identity(
        &store,
        &peer,
        "agent-fresh-reviewer",
        "fresh-reviewer-instance",
        "fresh-reviewer-session",
        "reviewer",
    );
    let lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-CLAIM-RECOVER-FRESH",
                "role": "reviewer",
                "identity": {
                    "agent_id": "agent-fresh-reviewer",
                    "agent_instance_id": "fresh-reviewer-instance",
                    "client_id": "test",
                    "provider": "test",
                    "model_id": "model-reviewer",
                    "session_id": "fresh-reviewer-session",
                    "role": "reviewer",
                },
            }),
        )
        .unwrap();
    let err = store
        .handle_task_claim_recover(
            peer,
            &serde_json::json!({
                "task_id": "T-CLAIM-RECOVER-FRESH",
                "reason": "测试 fresh owner 必须拒绝",
                "lease_token": lease["token"],
                "fencing_counter": lease["fencing_counter"],
                "identity": {
                    "agent_id": "agent-fresh-adjudicator",
                    "agent_instance_id": "fresh-adjudicator-instance",
                    "client_id": "test",
                    "provider": "test",
                    "model_id": "model-adjudicator",
                    "session_id": "fresh-adjudicator-session",
                    "role": "adjudicator",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_CLAIM_OWNER_ACTIVE");
}

// ============================================================================
// review 态残留 lease 的授权撤销路径（REQ-GAP）
// ============================================================================
//
// 场景：executor task.report + task.handoff 进入 review 态后失联，残留 active
// executor lease（claim 亦未释放）。修复前 review 态无任何授权撤销路径：
// task.claim.recover 状态门禁（仅 open/in_progress）拒绝、lease.release 缺
// 原令牌不可用、lease.acquire 无任务状态门禁但被 fresh holder 的 active lease
// 挡住且不清场，任务卡死在 review。
//
// fixture：executor claim + active executor lease + 任务置 review（模拟上报
// 后失联现场），独立 Reviewer 持 reviewer lease，adjudicator 发起 recover；
// 返回 reviewer lease 的 (raw_token, fencing_counter) 供 recover 使用。
fn seed_review_state_orphan_lease(
    store: &TaskCollabStore,
    peer: &PeerCredential,
    task_id: &str,
) -> (String, i64) {
    seed_workspace(store);
    seed_task_binding(store, task_id);
    register_agent_with_identity(
        store,
        peer,
        "agent-review-exec",
        "review-exec-instance",
        "sess-review-exec",
        "implementer",
    );
    store
        .handle_task_claim(
            peer.clone(),
            &serde_json::json!({
                "task_id": task_id,
                "agent_session_id": "sess-review-exec",
                "identity": {
                    "agent_id": "agent-review-exec",
                    "agent_instance_id": "review-exec-instance",
                    "client_id": "test",
                    "provider": "test",
                    "model_id": "model-exec",
                    "session_id": "sess-review-exec",
                    "role": "implementer",
                },
            }),
        )
        .unwrap();
    // executor 残留 lease（report/handoff 均不释放 lease，与生产事故一致）。
    store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": task_id,
                "role": "executor",
                "identity": {
                    "agent_id": "agent-review-exec",
                    "agent_instance_id": "review-exec-instance",
                    "client_id": "test",
                    "provider": "test",
                    "model_id": "model-exec",
                    "session_id": "sess-review-exec",
                    "role": "executor",
                },
            }),
        )
        .unwrap();
    // 模拟 executor 上报后失联：任务进入 review 态（claim/lease 均残留）。
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'review' WHERE id = ?1",
            params![task_id],
        )
        .unwrap();
    }
    // 独立 Reviewer 持 reviewer lease（adjudication 凭证，与 Adjudicator 身份分离）。
    register_agent_with_identity(
        store,
        peer,
        "agent-review-orphan-reviewer",
        "review-orphan-reviewer-instance",
        "sess-review-orphan-reviewer",
        "reviewer",
    );
    let reviewer_lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": task_id,
                "role": "reviewer",
                "identity": {
                    "agent_id": "agent-review-orphan-reviewer",
                    "agent_instance_id": "review-orphan-reviewer-instance",
                    "client_id": "test",
                    "provider": "test",
                    "model_id": "model-reviewer",
                    "session_id": "sess-review-orphan-reviewer",
                    "role": "reviewer",
                },
            }),
        )
        .unwrap();
    register_agent_with_identity(
        store,
        peer,
        "agent-review-orphan-adjudicator",
        "review-orphan-adjudicator-instance",
        "sess-review-orphan-adjudicator",
        "adjudicator",
    );
    (
        reviewer_lease["token"].as_str().unwrap().to_string(),
        reviewer_lease["fencing_counter"].as_i64().unwrap(),
    )
}

// 修复验收（fresh owner）：review 态 + 残留 executor lease，executor 仍
// active（心跳新鲜）时 fail-closed（E_CLAIM_OWNER_ACTIVE），且零变更
// （lease 保持 active、无恢复审计事件）。
#[test]
fn test_review_state_orphan_lease_recovery_rejects_fresh_owner() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let (reviewer_token, reviewer_fencing) =
        seed_review_state_orphan_lease(&store, &peer, "T-REVIEW-ORPHAN-FRESH");

    // 残留 lease 无法通过 lease.release 清除：缺原令牌 → E_LEASE_TOKEN_MISMATCH。
    let err = store
        .handle_lease_release(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-REVIEW-ORPHAN-FRESH",
                "role": "executor",
                "token": "wrong-token",
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_LEASE_TOKEN_MISMATCH");

    // lease.acquire 无任务状态门禁，但 fresh holder 的 active lease 挡住同角色
    // 接管（E_LEASE_ACTIVE_EXISTS），且该路径不清 claim、不产生恢复审计。
    register_agent_with_identity(
        &store,
        &peer,
        "agent-review-exec-2",
        "review-exec-2-instance",
        "sess-review-exec-2",
        "implementer",
    );
    let err = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-REVIEW-ORPHAN-FRESH",
                "role": "executor",
                "identity": {
                    "agent_id": "agent-review-exec-2",
                    "agent_instance_id": "review-exec-2-instance",
                    "client_id": "test",
                    "provider": "test",
                    "model_id": "model-exec",
                    "session_id": "sess-review-exec-2",
                    "role": "executor",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_LEASE_ACTIVE_EXISTS");

    // adjudicator 发起 recover：executor 心跳仍新鲜 → fail-closed。
    let err = store
        .handle_task_claim_recover(
            peer,
            &serde_json::json!({
                "task_id": "T-REVIEW-ORPHAN-FRESH",
                "reason": "review 态残留 lease 清理",
                "lease_token": reviewer_token,
                "fencing_counter": reviewer_fencing,
                "identity": {
                    "agent_id": "agent-review-orphan-adjudicator",
                    "agent_instance_id": "review-orphan-adjudicator-instance",
                    "client_id": "test",
                    "provider": "test",
                    "model_id": "model-adjudicator",
                    "session_id": "sess-review-orphan-adjudicator",
                    "role": "adjudicator",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_CLAIM_OWNER_ACTIVE");

    // fail-closed 零变更：executor lease 仍 active，无恢复审计事件。
    let conn = store.conn.lock().unwrap();
    let lease_status: String = conn
        .query_row(
            "SELECT status FROM task_leases WHERE task_id = ?1 AND role = 'executor' \
             ORDER BY id DESC LIMIT 1",
            ["T-REVIEW-ORPHAN-FRESH"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(lease_status, "active");
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND reason_code IN \
             ('claim_recovered','lease_released')",
            ["T-REVIEW-ORPHAN-FRESH"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count, 0);
}

// 修复验收（stale owner）：review 态 + 残留 executor lease，executor 心跳
// 超时后 adjudicator 凭独立 reviewer lease 撤销：claim 释放、残留 lease 置
// expired，并追加 claim_recovered / claim_released / lease_released 审计
// 事件；reviewer lease 不受影响。
#[test]
fn test_review_state_orphan_lease_recovery_expires_stale_lease_and_audits() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let (reviewer_token, reviewer_fencing) =
        seed_review_state_orphan_lease(&store, &peer, "T-REVIEW-ORPHAN-STALE");

    // executor 明确失联（心跳置 0，不能依赖客户端时间戳）。
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE agent_registrations SET last_heartbeat = 0 \
             WHERE session_id = 'sess-review-exec'",
            [],
        )
        .unwrap();
    }

    let recovered = store
        .handle_task_claim_recover(
            peer,
            &serde_json::json!({
                "task_id": "T-REVIEW-ORPHAN-STALE",
                "reason": "review 态残留 lease 清理",
                "lease_token": reviewer_token,
                "fencing_counter": reviewer_fencing,
                "identity": {
                    "agent_id": "agent-review-orphan-adjudicator",
                    "agent_instance_id": "review-orphan-adjudicator-instance",
                    "client_id": "test",
                    "provider": "test",
                    "model_id": "model-adjudicator",
                    "session_id": "sess-review-orphan-adjudicator",
                    "role": "adjudicator",
                },
            }),
        )
        .unwrap();
    assert_eq!(recovered["claim_status"], "released");
    assert_eq!(recovered["old_session_id"], "sess-review-exec");
    assert_eq!(recovered["status"], "review");
    assert_eq!(recovered["lease_status"], "expired");

    let conn = store.conn.lock().unwrap();
    // claim 投影已清空（新 Executor 可重新领取）。
    assert_eq!(
        store.get_task_claim_info(&conn, "T-REVIEW-ORPHAN-STALE"),
        (None, None)
    );
    // executor 残留 lease 已置 expired；reviewer lease 保持 active。
    let executor_lease_status: String = conn
        .query_row(
            "SELECT status FROM task_leases WHERE task_id = ?1 AND role = 'executor' \
             ORDER BY id DESC LIMIT 1",
            ["T-REVIEW-ORPHAN-STALE"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(executor_lease_status, "expired");
    let reviewer_lease_status: String = conn
        .query_row(
            "SELECT status FROM task_leases WHERE task_id = ?1 AND role = 'reviewer' \
             ORDER BY id DESC LIMIT 1",
            ["T-REVIEW-ORPHAN-STALE"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reviewer_lease_status, "active");
    // task_events 审计链：claim_recovered + claim_released + lease_released。
    for reason in ["claim_recovered", "claim_released", "lease_released"] {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND reason_code = ?2",
                ["T-REVIEW-ORPHAN-STALE", reason],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "reason_code={reason} 应恰好 1 条");
    }
    // lease 审计链：expire 事件（fencing counter 保留）。
    let expire_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_lease_events WHERE task_id = ?1 \
             AND event_type = 'expire' AND role = 'executor'",
            ["T-REVIEW-ORPHAN-STALE"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(expire_count, 1);
}

// 合同修订作者字段：task.contract_body.get 与 governance projection 都必须回显
// created_by（非空）与 created_at（正数），供独立 Reviewer 核验合同来源。
#[test]
fn test_contract_author_fields_returned_by_body_and_projection() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    seed_task_binding(&store, "T-AUTHOR-FIELDS");
    {
        let conn = store.conn.lock().unwrap();
        let envelope = serde_json::json!({
            "contract_id": "TC-T-AUTHOR-FIELDS",
            "revision": 1,
            "objective": {"text": "author-fields"},
        })
        .to_string();
        conn.execute(
            "INSERT INTO task_contract_revisions
             (contract_id, revision, contract_hash, profile, task_id, workspace_id,
              envelope_payload, created_at, created_by)
             VALUES ('TC-T-AUTHOR-FIELDS', 1, 'sha256:author-fields', 'review', 'T-AUTHOR-FIELDS', 1, ?1, 1234.5, 'planner-author')",
            params![envelope],
        )
        .unwrap();
    }

    let body = store
        .handle_task_contract_body_get(
            peer.clone(),
            &serde_json::json!({"task_id": "T-AUTHOR-FIELDS"}),
        )
        .unwrap();
    assert_eq!(body["created_by"], "planner-author");
    assert!(!body["created_by"].as_str().unwrap_or("").is_empty());
    assert!(body["created_at"].as_f64().unwrap_or(0.0) > 0.0);
    assert_eq!(body["created_at"], 1234.5);

    let proj = store
        .handle_task_governance_projection_get(
            peer,
            &serde_json::json!({"task_id": "T-AUTHOR-FIELDS"}),
        )
        .unwrap();
    assert_eq!(proj["task_contract"]["created_by"], "planner-author");
    assert!(!proj["task_contract"]["created_by"]
        .as_str()
        .unwrap_or("")
        .is_empty());
    assert!(proj["task_contract"]["created_at"].as_f64().unwrap_or(0.0) > 0.0);
    assert_eq!(proj["task_contract"]["created_at"], 1234.5);
}

// P0-G G3：只读 governance projection 对无投影任务返回稳定 diagnosis，
// 对缺失 normalization 不崩溃，且绝不返回 lease raw token。
#[test]
fn test_governance_projection_returns_diagnosis_without_lease_token() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    // §36.4 后无法再以 task_id-only 空建；用 SQL seed 复现「无治理投影」任务，
    // 以验证只读 projection 的稳定 diagnosis。
    seed_task_binding(&store, "T-G3-PROJ");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_steps (id, task_id, step_index, action, target_file, \
             target_symbol, check_items, status, result, created_at, completed_at) \
             VALUES ('T-G3-PROJ-s1', 'T-G3-PROJ', 0, 'audit', 'a.rs', '', '', 'pending', '', 0, NULL)",
            [],
        )
        .unwrap();
    }

    let proj = store
        .handle_task_governance_projection_get(peer, &serde_json::json!({"task_id": "T-G3-PROJ"}))
        .unwrap();
    assert_eq!(proj["task_id"], "T-G3-PROJ");
    assert_eq!(proj["lease_raw_token_omitted"], serde_json::json!(true));
    // 无 Task Contract 投影 → 稳定 diagnosis（不崩溃）
    assert!(proj["task_contract"]["diagnosis"].as_str().is_some());
    // normalization：migrate 可能已播种规则（有值）或缺失（diagnosis），两者都合法
    let norm = &proj["normalization_rules"];
    if norm["diagnosis"].as_str().is_none() {
        assert!(
            norm["version"].as_str().is_some(),
            "normalization 有值时必须含 version"
        );
        assert_eq!(norm["revoked"], serde_json::json!(false));
    }
    // verdicts 为空数组
    assert_eq!(proj["verdicts"].as_array().map(Vec::len), Some(0));
}

// P0-G G2：task.contract_revise handler 全链路——create → bootstrap v1 →
// revise n+1 append-only（revision 连续、hash 锚定、事件落账）。
#[test]
fn test_contract_revise_appends_revision_n_plus_1_via_handler() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    // §36.4 后 task.create 不再允许 task_id-only 无合同空建；本测试需要
    // 「有 legacy role_contracts、无治理投影」的形态以验证显式 bootstrap，
    // 故以 SQL seed 复现并随后直接补种三角色合同。
    seed_task_binding(&store, "T-G2-REVISE");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_steps (id, task_id, step_index, action, target_file, \
             target_symbol, check_items, status, result, created_at, completed_at) \
             VALUES ('T-G2-REVISE-s1', 'T-G2-REVISE', 0, 'audit', 'a.rs', '', '', 'pending', '', 0, NULL)",
            [],
        )
        .unwrap();
    }
    // task_create 已自动写 workspace binding（instance=ws-1）；不再重复 seed。
    register_agent_with_identity(
        &store,
        &peer,
        "g2-reviewer",
        "g2-r-inst",
        "g2-r-sess",
        "reviewer",
    );
    register_agent_with_identity(
        &store,
        &peer,
        "g2-adjudicator",
        "g2-a-inst",
        "g2-a-sess",
        "adjudicator",
    );
    // P0-L：显式 bootstrap 仍以三角色 legacy role_contracts 为权威源；本测试的
    // create 不能带 role_contracts（否则 create 已自动建投影，后续显式 bootstrap 会被
    // NOT_EMPTY 拒绝），故直接 SQL 补种三角色合同。
    {
        let conn = store.conn.lock().unwrap();
        for role in ["executor", "reviewer", "adjudicator"] {
            conn.execute(
                    "INSERT INTO role_contracts
                     (contract_id, task_id, step_id, role, skill_id, skill_version,
                      prompt_template_id, prompt_hash, allowed_paths, forbidden_paths,
                      commands, acceptance_checks, required_evidence, handoff_to,
                      independence, revision, is_current, created_at, created_by)
                     VALUES (?1, 'T-G2-REVISE', '', ?2, '', '', '', '', '', '', '', '', '', '', '{}', 1, 1, 0, 'test')",
                    [format!("RC-G2-{role}"), role.to_string()],
                )
                .unwrap();
        }
    }

    // 独立 Reviewer 获取 reviewer lease
    let lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-G2-REVISE", "role": "reviewer",
                "identity": {"agent_id": "g2-reviewer", "agent_instance_id": "g2-r-inst",
                             "client_id": "t", "provider": "t", "model_id": "m",
                             "session_id": "g2-r-sess", "role": "reviewer"},
            }),
        )
        .unwrap();

    // 先 bootstrap v1（adjudicator + 独立 reviewer lease）
    let v1_envelope = serde_json::json!({
        "contract_id": "c-g2",
        "revision": 1,
        "profile": "code_change",
        "objective": "bootstrap v1",
        "source_provenance": "p0g-test",
        "interfaces": ["cli"],
        "allowed_edit_scope": ["src/"],
        "acceptance_clauses": ["tests pass"],
        "risks": ["low"],
        "rollback": ["revert"],
        "dependencies": ["none"],
    });
    let boot = store
        .handle_task_contract_bootstrap(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-G2-REVISE",
                "envelope": v1_envelope,
                "workspace_id": 1,
                "workspace_instance_id": "ws-inst-test",
                "request_id": "g2-boot-1",
                "evidence_path": "ev/path", "evidence_hash": "ev-hash",
                "lease_token": lease["token"], "fencing_counter": lease["fencing_counter"],
                "identity": {"agent_id": "g2-adjudicator", "agent_instance_id": "g2-a-inst",
                             "client_id": "t", "provider": "t", "model_id": "m",
                             "session_id": "g2-a-sess", "role": "adjudicator"},
            }),
        )
        .unwrap();
    let v1_hash = boot["contract_hash"].as_str().unwrap().to_string();

    // revise n+1
    // REQ-REVISE-IDENTITY-POLICY 兼容声明：健康 legacy 链 revise 须显式声明
    // identity_policy=legacy_identity_v1 槽位（缺槽位 → E_CONTRACT_IDENTITY_POLICY_MISSING，
    // 有意收紧，与 create 侧 fail-closed 口径对齐）。
    let v2_envelope = serde_json::json!({
        "contract_id": "c-g2",
        "revision": 2,
        "supersedes_revision": 1,
        "supersedes_contract_hash": v1_hash,
        "profile": "code_change",
        "objective": "revise v2",
        "source_provenance": "p0g-test-v2",
        "interfaces": ["cli"],
        "allowed_edit_scope": ["src/", "tests/"],
        "acceptance_clauses": ["tests pass", "negative tests"],
        "risks": ["low", "medium"],
        "rollback": ["revert", "git revert"],
        "dependencies": ["none"],
        "identity_policy": "legacy_identity_v1",
    });
    let rev = store
        .handle_task_contract_revise(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-G2-REVISE",
                "envelope": v2_envelope,
                "expected_previous_hash": v1_hash,
                "workspace_id": 1,
                "workspace_instance_id": "ws-inst-test",
                "request_id": "g2-revise-1",
                "evidence_path": "ev/path2", "evidence_hash": "ev-hash2",
                "lease_token": lease["token"], "fencing_counter": lease["fencing_counter"],
                "identity": {"agent_id": "g2-adjudicator", "agent_instance_id": "g2-a-inst",
                             "client_id": "t", "provider": "t", "model_id": "m",
                             "session_id": "g2-a-sess", "role": "adjudicator"},
            }),
        )
        .unwrap();
    assert_eq!(rev["previous_revision"], 1);
    assert_eq!(rev["revision"], 2);

    // 校验 revisions 表中 revision 1 与 2 均存在（append-only，r1 未变）。
    // 注意：conn MutexGuard 必须在此块结束时释放，否则下方负向 revise 内部
    // 再次 lock conn 会死锁（std Mutex 不可重入）。
    let revisions: Vec<i64> = {
        let conn = store.conn.lock().unwrap();
        let mut stmt = conn
                .prepare("SELECT revision FROM task_contract_revisions WHERE task_id = ?1 ORDER BY revision ASC")
                .unwrap();
        stmt.query_map(params!["T-G2-REVISE"], |r| r.get::<_, i64>(0))
            .unwrap()
            .flatten()
            .collect()
    };
    assert_eq!(revisions, vec![1, 2], "revision 1 必须保留（append-only）");

    // 错误锚定拒绝（expected_previous_hash 不对 → E_TASK_CONTRACT_REVISE_CONFLICT）
    let err = store
        .handle_task_contract_revise(
            peer,
            &serde_json::json!({
                "task_id": "T-G2-REVISE",
                "envelope": v2_envelope,
                "expected_previous_hash": "sha256:wrong",
                "workspace_id": 1,
                "workspace_instance_id": "ws-inst-test",
                "request_id": "g2-revise-2",
                "evidence_path": "ev/path2", "evidence_hash": "ev-hash2",
                "lease_token": lease["token"], "fencing_counter": lease["fencing_counter"],
                "identity": {"agent_id": "g2-adjudicator", "agent_instance_id": "g2-a-inst",
                             "client_id": "t", "provider": "t", "model_id": "m",
                             "session_id": "g2-a-sess", "role": "adjudicator"},
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_TASK_CONTRACT_REVISE_CONFLICT");
}

// ============================================
// 任务 F（T-1786440663336-7e7d67e8）步骤 #3：Agent Identity + Role Contract
// ============================================

#[test]
fn test_agent_register_persists_full_identity() {
    // A2: agent.register 必须持久化 identity 最小字段（instance/client/provider/model/runtime_hash/session/role）
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    register_agent_with_identity(
        &store,
        &peer,
        "agent-alpha",
        "INST-1",
        "SES-1",
        "implementer",
    );

    let conn = store.conn.lock().unwrap();
    let (instance, provider, model, session, role, runtime): (
        String,
        String,
        String,
        String,
        String,
        String,
    ) = conn
        .query_row(
            "SELECT agent_instance_id, provider, model_id, session_id, role, runtime_hash
                 FROM agent_registrations WHERE agent_id = 'agent-alpha'",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(instance, "INST-1");
    assert_eq!(provider, "anthropic");
    assert_eq!(model, "claude-test");
    assert_eq!(session, "SES-1");
    assert_eq!(role, "implementer");
    assert_eq!(runtime, "deadbeef");
}

#[test]
fn test_claim_unregistered_identity_fail_closed() {
    // A2: 未注册 identity 的 claim 必须 fail-closed（E_IDENTITY_UNREGISTERED）
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test","task_id": "T-GHOST", "title": "ghost"}),
        )
        .unwrap();

    let err = store
        .handle_task_claim(
            peer,
            &serde_json::json!({
                "task_id": "T-GHOST",
                "agent_session_id": "SES-GHOST",
                "identity": {
                    "agent_id": "agent-ghost",
                    "agent_instance_id": "INST-G",
                    "session_id": "SES-GHOST",
                    "model_id": "model-test",
                    "role": "implementer",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_IDENTITY_UNREGISTERED");
}

#[test]
fn test_claim_contract_task_requires_identity() {
    // A3: 冻结 Role Contract 的任务，不带 identity 的 claim 必须 fail-closed
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-CONTRACT-NOID",
                "title": "contract task",
                "steps": [{"action": "implement", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [
                    {
                        "role": "implementer",
                        "skill_id": "g0-experiment",
                        "skill_version": "1.0.0",
                        "prompt_hash": "abc123",
                    },
                    {"role": "executor", "independence": "{}"},
                    {"role": "reviewer", "independence": "{}"},
                    {"role": "adjudicator", "independence": "{}"}
                ],
            }),
        )
        .unwrap();

    let err = store
        .handle_task_claim(
            peer,
            &serde_json::json!({"task_id": "T-CONTRACT-NOID", "agent_session_id": "SES-X"}),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_IDENTITY_REQUIRED");
}

#[test]
fn test_claim_contract_skill_mismatch_rejected() {
    // A3: skill_id 不符时拒绝领取（E_CONTRACT_SKILL_MISMATCH）
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    register_agent_with_identity(&store, &peer, "agent-imp", "INST-2", "SES-2", "implementer");
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-CONTRACT-MISMATCH",
                "title": "contract mismatch",
                "steps": [{"action": "implement", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [
                    {
                        "role": "implementer",
                        "skill_id": "g0-experiment",
                        "skill_version": "1.0.0",
                        "prompt_hash": "abc123",
                    },
                    {"role": "executor", "independence": "{}"},
                    {"role": "reviewer", "independence": "{}"},
                    {"role": "adjudicator", "independence": "{}"}
                ],
            }),
        )
        .unwrap();

    let err = store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-CONTRACT-MISMATCH",
                    "agent_session_id": "SES-2",
                    "identity": {
                        "agent_id": "agent-imp",
                        "agent_instance_id": "INST-2",
                        "session_id": "SES-2",
                        "model_id": "claude-test",
                        "role": "implementer",
                    },
                    "contract_claim": {"skill_id": "wrong-skill", "skill_version": "1.0.0", "prompt_hash": "abc123"},
                }),
            )
            .unwrap_err();
    assert_eq!(err.code, "E_CONTRACT_SKILL_MISMATCH");
}

#[test]
fn test_claim_envelope_returns_role_contract() {
    // A3: 合同匹配时 claim 成功，且 Task Envelope 携带 role_contract（hash/revision 存证）
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    register_agent_with_identity(&store, &peer, "agent-imp", "INST-3", "SES-3", "implementer");
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-ENVELOPE",
                "title": "envelope",
                "steps": [{"action": "implement", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [
                    {
                        "role": "implementer",
                        "skill_id": "g0-experiment",
                        "skill_version": "1.0.0",
                        "prompt_template_id": "pt-1",
                        "prompt_hash": "abc123",
                        "allowed_paths": ["rust_ext/src/daemon"],
                        "forbidden_paths": ["db/schema.py"],
                        "handoff_to": "independent_reviewer",
                    },
                    {"role": "executor", "independence": "{}"},
                    {"role": "reviewer", "independence": "{}"},
                    {"role": "adjudicator", "independence": "{}"}
                ],
            }),
        )
        .unwrap();

    let claim = store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-ENVELOPE",
                    "agent_session_id": "SES-3",
                    "identity": {
                        "agent_id": "agent-imp",
                        "agent_instance_id": "INST-3",
                        "session_id": "SES-3",
                        "model_id": "claude-test",
                        "role": "implementer",
                    },
                    "contract_claim": {"skill_id": "g0-experiment", "skill_version": "1.0.0", "prompt_hash": "abc123"},
                }),
            )
            .unwrap();
    assert_eq!(claim["status"], "in_progress");
    let contract = claim["role_contract"]
        .as_object()
        .expect("claim 必须携带 role_contract");
    assert_eq!(contract["role"], "implementer");
    assert_eq!(contract["skill_id"], "g0-experiment");
    assert_eq!(contract["prompt_hash"], "abc123");
    assert_eq!(contract["revision"], 1);
    assert_eq!(contract["handoff_to"], "independent_reviewer");
    assert!(contract["forbidden_paths"]
        .as_str()
        .unwrap()
        .contains("db/schema.py"));
}

#[test]
fn test_role_independence_gate_blocks_shared_instance() {
    // A3: 同一 agent_instance_id 不能同时持有 implementer 与 independent_reviewer
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer_a = PeerCredential::new_unix(1000, 1000, 1234);
    let peer_b = PeerCredential::new_unix(1001, 1001, 5678);
    register_agent_with_identity(
        &store,
        &peer_a,
        "agent-imp",
        "INST-SHARED",
        "SES-A",
        "implementer",
    );
    register_agent_with_identity(
        &store,
        &peer_b,
        "agent-rev",
        "INST-SHARED",
        "SES-B",
        "independent_reviewer",
    );
    seed_workspace(&store);
    store
        .handle_task_create(
            peer_b.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test","task_id": "T-INDEP", "title": "indep"}),
        )
        .unwrap();

    let err = store
        .handle_task_claim(
            peer_b,
            &serde_json::json!({
                "task_id": "T-INDEP",
                "agent_session_id": "SES-B",
                "identity": {
                    "agent_id": "agent-rev",
                    "agent_instance_id": "INST-SHARED",
                    "session_id": "SES-B",
                    "model_id": "claude-test",
                    "role": "independent_reviewer",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_ROLE_INDEPENDENCE_VIOLATION");
}

#[test]
fn test_role_independence_gate_allows_empty_instance_with_distinct_session() {
    // A3 回归（2026-11-22 实测缺陷）：空 agent_instance_id 不应参与冲突匹配。
    //
    // 缺陷：check_role_independence 的 SQL 写 `agent_instance_id = ?2`，当注册行的
    // instance 为空（合法状态——单进程 MCP server 无实例隔离概念）时，?2="" 会命中
    // **所有** instance 为空的历史行，把无关 agent 判成冲突方：
    //   E_ROLE_INDEPENDENCE_VIOLATION: 角色 independent_reviewer (agent=reviewer-w2-3,
    //   instance=, session=sess-w2-3-review) 与 角色 implementer 冲突
    // 后果：只要有任意一个空-instance 的 reviewer 注册过，之后所有 implementer 都
    // 无法认领任务（fail-closed 变成 fail-always）。
    //
    // session 侧原本已有 `!= ''` 守卫，instance 侧漏了。本测试锁住补齐后的行为：
    // 同为空 instance 但 session 不同 ⇒ 不冲突，认领成功。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer_a = PeerCredential::new_unix(1000, 1000, 1234);
    let peer_b = PeerCredential::new_unix(1001, 1001, 5678);
    register_agent_with_identity(&store, &peer_a, "agent-imp", "", "SES-A", "implementer");
    register_agent_with_identity(
        &store,
        &peer_b,
        "agent-rev",
        "",
        "SES-B",
        "independent_reviewer",
    );
    seed_workspace(&store);
    store
        .handle_task_create(
            peer_b.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test","task_id": "T-INDEP-EMPTY", "title": "indep-empty"}),
        )
        .unwrap();

    let claim = store.handle_task_claim(
        peer_b,
        &serde_json::json!({
            "task_id": "T-INDEP-EMPTY",
            "agent_session_id": "SES-B",
            "identity": {
                "agent_id": "agent-rev",
                "agent_instance_id": "",
                "session_id": "SES-B",
                "model_id": "claude-test",
                "role": "independent_reviewer",
            },
        }),
    );
    assert!(
        claim.is_ok(),
        "空 instance 且 session 不同不应触发独立性冲突，实际: {:?}",
        claim.err()
    );
}

#[test]
fn test_contract_set_bumps_revision_and_audits() {
    // A3: 合同变更必须生成新 revision 并追加 contract_set 审计事件
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test","task_id": "T-CS", "title": "cs"}),
        )
        .unwrap();

    let set = store
            .handle_task_contract_set(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-CS",
                    "contract": {"role": "implementer", "skill_id": "g0-experiment", "prompt_hash": "hash-v1"},
                }),
            )
            .unwrap();
    assert_eq!(set["revision"], 1);
    let set2 = store
            .handle_task_contract_set(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-CS",
                    "contract": {"role": "implementer", "skill_id": "g0-experiment", "prompt_hash": "hash-v2"},
                }),
            )
            .unwrap();
    assert_eq!(set2["revision"], 2);

    let conn = store.conn.lock().unwrap();
    let current: String = conn
            .query_row(
                "SELECT prompt_hash FROM role_contracts WHERE task_id = 'T-CS' AND role = 'implementer' AND is_current = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(current, "hash-v2");
    let old_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM role_contracts WHERE task_id = 'T-CS' AND role = 'implementer' AND is_current = 0",
                [],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(old_count, 1);
    let event_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = 'T-CS' AND reason_code = 'contract_set'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(event_count, 2);
}

#[test]
fn test_report_role_not_contracted_rejected() {
    // A3: 合同任务 report 必须匹配已冻结角色（未合同角色 report 拒绝）
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    register_agent_with_identity(&store, &peer, "agent-t", "INST-4", "SES-4", "observer");
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-ROLE-MISMATCH",
                "title": "role mismatch",
                "steps": [{"action": "test", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [
                    {"role": "implementer", "skill_id": "g0-experiment"},
                    {"role": "executor", "independence": "{}"},
                    {"role": "reviewer", "independence": "{}"},
                    {"role": "adjudicator", "independence": "{}"}
                ],
            }),
        )
        .unwrap();
    // 未知治理 runtime role claim（无对应 Executor/Reviewer/Adjudicator 合同）仍成功，
    // 但 report 必须在合同门禁处拒绝。
    let claim = store
        .handle_task_claim(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-ROLE-MISMATCH",
                "agent_session_id": "SES-4",
                "identity": {
                    "agent_id": "agent-t",
                    "agent_instance_id": "INST-4",
                    "session_id": "SES-4",
                    "model_id": "claude-test",
                    "role": "observer",
                },
            }),
        )
        .unwrap();
    assert_eq!(claim["status"], "in_progress");
    let step_id = claim["step_id"].as_str().unwrap();

    let err = store
        .handle_task_report(
            peer,
            &serde_json::json!({
                "task_id": "T-ROLE-MISMATCH",
                "step_id": step_id,
                "summary": "done",
                "success": true,
                "identity": {
                    "agent_id": "agent-t",
                    "agent_instance_id": "INST-4",
                    "session_id": "SES-4",
                    "model_id": "claude-test",
                    "role": "observer",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_CONTRACT_ROLE_MISMATCH");
}

#[test]
fn test_task_bound_evidence_and_gate_are_idempotent() {
    // Evidence/Gate 必须由同一 daemon authority 追加，并绑定 task/step。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let ident = lease_identity("agent-evidence", "evidence-session", "model", "implementer");
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-EVIDENCE-GATE",
                "title": "evidence gate",
                "steps": [{"action": "test", "target_file": "rust_ext/src/daemon/task_collab.rs"}]
            }),
        )
        .unwrap();
    let step_id: String = {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT id FROM task_steps WHERE task_id='T-EVIDENCE-GATE'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-EVIDENCE-GATE", "role": "implementer", "ttl_seconds": 3600.0,
                "identity": ident
            }),
        )
        .unwrap();
    let evidence_params = serde_json::json!({
        "task_id": "T-EVIDENCE-GATE", "step_id": step_id,
        "evidence_id": "EV-T-EVIDENCE-GATE-1", "evidence_type": "test_run",
        "manifest_path": "docs/evidence/authority-recovery/T-EVIDENCE-GATE.json",
        "payload_hash": "sha256:test-manifest", "request_id": "evidence-1",
        "evidence_json": {"tests": "pass"}, "identity": ident,
        "lease_token": lease["token"], "fencing_counter": lease["fencing_counter"]
    });
    let appended = store
        .handle_evidence_append(peer.clone(), &evidence_params)
        .unwrap();
    assert_eq!(appended["evidence_id"], "EV-T-EVIDENCE-GATE-1");
    let replay = store
        .handle_evidence_append(peer.clone(), &evidence_params)
        .unwrap();
    assert_eq!(replay["evidence_id"], "EV-T-EVIDENCE-GATE-1");
    let gate_params = serde_json::json!({
        "task_id": "T-EVIDENCE-GATE", "step_id": step_id,
        "evidence_id": "EV-T-EVIDENCE-GATE-1", "evidence_hash": "sha256:test-manifest",
        "payload_hash": "sha256:test-manifest", "decision": "pass",
        "reason": "task-bound evidence verified", "request_id": "gate-1",
        "identity": ident, "lease_token": lease["token"],
        "fencing_counter": lease["fencing_counter"]
    });
    let gate = store
        .handle_gate_decision_append(peer.clone(), &gate_params)
        .unwrap();
    assert_eq!(gate["evidence_id"], "EV-T-EVIDENCE-GATE-1");
    let gate_replay = store
        .handle_gate_decision_append(peer.clone(), &gate_params)
        .unwrap();
    assert_eq!(gate_replay["evidence_id"], "EV-T-EVIDENCE-GATE-1");
    let mut mismatch = gate_params.clone();
    mismatch["payload_hash"] = Value::String("sha256:other".into());
    let err = store
        .handle_gate_decision_append(peer, &mismatch)
        .unwrap_err();
    assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
    let conn = store.conn.lock().unwrap();
    let evidence_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_evidence_events WHERE task_id='T-EVIDENCE-GATE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let gate_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_gate_decisions WHERE task_id='T-EVIDENCE-GATE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(evidence_count, 1);
    assert_eq!(gate_count, 1);
}

/// ADJ-EVIDAPP 带头测试：evidence.append 的 lease 角色必须按证据类型匹配。
///
/// - reviewer lease 可写 reviewer_pass 证据并落 task_evidence_events；
/// - executor lease 仍可写既有 executor 域类型（回归零破坏）；
/// - 负向 fail-closed：executor lease 写 reviewer_pass 被拒、reviewer lease 写
///   非 reviewer 域类型被拒（角色与证据类型不匹配 → E_LEASE_NOT_FOUND）。
#[test]
fn test_evidence_append_role_matches_evidence_type() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-EVID-ROLE", "title": "evidence role match",
                "steps": [{"action": "review", "target_file": "rust_ext/src/daemon/task_collab_evidence.rs"}]
            }),
        )
        .unwrap();
    let step_id: String = {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT id FROM task_steps WHERE task_id='T-EVID-ROLE'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };

    // 同 task 下 reviewer lease 与 executor lease 按 role 分两行，可共存。
    let reviewer_ident = lease_identity("agent-reviewer", "reviewer-sess", "model", "reviewer");
    let executor_ident = lease_identity("agent-executor", "executor-sess", "model", "implementer");
    let reviewer_lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-EVID-ROLE", "role": "reviewer", "ttl_seconds": 3600.0,
                "identity": reviewer_ident
            }),
        )
        .unwrap();
    let executor_lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-EVID-ROLE", "role": "implementer", "ttl_seconds": 3600.0,
                "identity": executor_ident
            }),
        )
        .unwrap();

    let make_params = |evidence_id: &str, evidence_type: &str, request_id: &str,
                       ident: &serde_json::Value, lease: &serde_json::Value| {
        serde_json::json!({
            "task_id": "T-EVID-ROLE", "step_id": step_id,
            "evidence_id": evidence_id, "evidence_type": evidence_type,
            "manifest_path": format!("docs/evidence/{}.json", evidence_id),
            "payload_hash": "sha256:role-test", "request_id": request_id,
            "evidence_json": {"case": evidence_type}, "identity": ident,
            "lease_token": lease["token"], "fencing_counter": lease["fencing_counter"]
        })
    };

    // ① reviewer lease 写 reviewer_pass → 成功入账。
    let reviewer_params = make_params(
        "EV-ROLE-REVIEWER", "reviewer_pass", "req-reviewer-pass",
        &reviewer_ident, &reviewer_lease);
    let appended = store
        .handle_evidence_append(peer.clone(), &reviewer_params)
        .unwrap();
    assert_eq!(appended["evidence_id"], "EV-ROLE-REVIEWER");

    // ② executor lease 写 executor 域类型（test_run）→ 成功（回归零破坏）。
    let executor_params = make_params(
        "EV-ROLE-EXECUTOR", "test_run", "req-executor-test-run",
        &executor_ident, &executor_lease);
    let appended = store
        .handle_evidence_append(peer.clone(), &executor_params)
        .unwrap();
    assert_eq!(appended["evidence_id"], "EV-ROLE-EXECUTOR");

    // ③ 负向：只有 executor lease 的 task 写 reviewer_pass → 查不到 reviewer
    // active lease（按类型选 reviewer role）→ E_LEASE_NOT_FOUND。用独立 task
    // 隔离 target role 的 lease，确保错误码精确为 LEASE_NOT_FOUND 而非 TOKEN_MISMATCH。
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-EVID-EXECONLY", "title": "executor only",
                "steps": [{"action": "review", "target_file": "x"}]
            }),
        )
        .unwrap();
    let execonly_step: String = {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT id FROM task_steps WHERE task_id='T-EVID-EXECONLY'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let execonly_lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-EVID-EXECONLY", "role": "implementer", "ttl_seconds": 3600.0,
                "identity": executor_ident
            }),
        )
        .unwrap();
    let wrong_exec = serde_json::json!({
        "task_id": "T-EVID-EXECONLY", "step_id": execonly_step,
        "evidence_id": "EV-ROLE-WRONG-1", "evidence_type": "reviewer_pass",
        "manifest_path": "docs/evidence/EV-ROLE-WRONG-1.json",
        "payload_hash": "sha256:role-test", "request_id": "req-exec-writes-reviewer",
        "evidence_json": {"case": "negative"}, "identity": executor_ident,
        "lease_token": execonly_lease["token"],
        "fencing_counter": execonly_lease["fencing_counter"]
    });
    let err = store
        .handle_evidence_append(peer.clone(), &wrong_exec)
        .unwrap_err();
    assert_eq!(err.code, "E_LEASE_NOT_FOUND", "{err:?}");

    // ④ 负向：只有 reviewer lease 的 task 写非 reviewer 域类型（test_run）→
    // 查不到 executor active lease → E_LEASE_NOT_FOUND。
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-EVID-REVONLY", "title": "reviewer only",
                "steps": [{"action": "test", "target_file": "x"}]
            }),
        )
        .unwrap();
    let revonly_step: String = {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT id FROM task_steps WHERE task_id='T-EVID-REVONLY'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let revonly_lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-EVID-REVONLY", "role": "reviewer", "ttl_seconds": 3600.0,
                "identity": reviewer_ident
            }),
        )
        .unwrap();
    let wrong_rev = serde_json::json!({
        "task_id": "T-EVID-REVONLY", "step_id": revonly_step,
        "evidence_id": "EV-ROLE-WRONG-2", "evidence_type": "test_run",
        "manifest_path": "docs/evidence/EV-ROLE-WRONG-2.json",
        "payload_hash": "sha256:role-test", "request_id": "req-rev-writes-executor",
        "evidence_json": {"case": "negative"}, "identity": reviewer_ident,
        "lease_token": revonly_lease["token"],
        "fencing_counter": revonly_lease["fencing_counter"]
    });
    let err = store
        .handle_evidence_append(peer.clone(), &wrong_rev)
        .unwrap_err();
    assert_eq!(err.code, "E_LEASE_NOT_FOUND", "{err:?}");

    // 落账断言：仅两条合法证据入 task_evidence_events，负向两条未落库。
    let conn = store.conn.lock().unwrap();
    let (count, reviewer_rows): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), SUM(CASE WHEN evidence_type='reviewer_pass' THEN 1 ELSE 0 END)
             FROM task_evidence_events WHERE task_id='T-EVID-ROLE'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(count, 2, "合法证据应恰好两条入账");
    assert_eq!(reviewer_rows, 1, "reviewer_pass 证据应入账一条");
}

#[test]
fn test_verdict_submit_appends_replays_and_rejects_conflicts() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-VERDICT-NATIVE",
                "title": "native verdict",
                "steps": [{"action": "review", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [{
                    "role": "independent_reviewer",
                    "skill_id": "none",
                    "skill_version": "v1",
                    "prompt_template_id": "reviewer-v1",
                    "prompt_hash": "sha256:prompt",
                    "allowed_paths": [],
                    "forbidden_paths": ["a.rs"],
                    "commands": ["cargo test"],
                    "acceptance_checks": ["focused tests pass"],
                    "required_evidence": ["test_log"],
                    "handoff_to": "adjudicator",
                    "independence": {"different_session_from": ["implementer"]}
                },
                {"role": "executor", "independence": "{}"},
                {"role": "reviewer", "independence": "{}"},
                {"role": "adjudicator", "independence": "{}"}]
            }),
        )
        .unwrap();

    let (step_id, role_contract_id, role_contract_revision, role_contract_hash) = {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'review' WHERE id = 'T-VERDICT-NATIVE'",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task_contract_revisions
                 (contract_id, revision, contract_hash, profile, task_id, workspace_id,
                  envelope_payload, created_at, created_by)
                 VALUES ('TC-VERDICT', 1, 'sha256:task-contract', 'review',
                         'T-VERDICT-NATIVE', 1, '{}', 1.0, 'test')",
            [],
        )
        .unwrap();
        let step_id: String = conn
            .query_row(
                "SELECT id FROM task_steps WHERE task_id = 'T-VERDICT-NATIVE'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let row: (
                String,
                i64,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
            ) = conn
                .query_row(
                    "SELECT contract_id, revision, role, step_id, skill_id, skill_version,
                            prompt_template_id, prompt_hash, allowed_paths, forbidden_paths,
                            commands, acceptance_checks, required_evidence, handoff_to, independence
                     FROM role_contracts
                     WHERE task_id = 'T-VERDICT-NATIVE' AND role = 'independent_reviewer' AND is_current = 1",
                    [],
                    |r| {
                        Ok((
                            r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                            r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?,
                            r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?,
                        ))
                    },
                )
                .unwrap();
        let payload = serde_json::json!({
            "canonicalization_version": "role-contract-c14n/v1",
            "contract_id": row.0,
            "revision": row.1,
            "task_id": "T-VERDICT-NATIVE",
            "role": row.2,
            "step_id": row.3,
            "skill_id": row.4,
            "skill_version": row.5,
            "prompt_template_id": row.6,
            "prompt_hash": row.7,
            "allowed_paths": row.8,
            "forbidden_paths": row.9,
            "commands": row.10,
            "acceptance_checks": row.11,
            "required_evidence": row.12,
            "handoff_to": row.13,
            "independence": row.14,
        });
        (
            step_id,
            payload["contract_id"].as_str().unwrap().to_string(),
            payload["revision"].as_i64().unwrap(),
            format!("sha256:{}", sha256_hex(payload.to_string().as_bytes())),
        )
    };

    register_agent_with_identity(
        &store,
        &peer,
        "agent-native-reviewer",
        "reviewer-instance",
        "reviewer-session",
        "independent_reviewer",
    );
    let identity = lease_identity(
        "agent-native-reviewer",
        "reviewer-session",
        "claude-test",
        "independent_reviewer",
    );
    let lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VERDICT-NATIVE",
                "role": "reviewer",
                "identity": identity,
            }),
        )
        .unwrap();
    let verdict_params = serde_json::json!({
        "task_id": "T-VERDICT-NATIVE",
        "step_id": step_id,
        "verdict_id": "V-NATIVE-1",
        "contract_id": "TC-VERDICT",
        "contract_revision": 1,
        "contract_hash": "sha256:task-contract",
        "role_contract_id": role_contract_id,
        "role_contract_revision": role_contract_revision,
        "role_contract_hash": role_contract_hash,
        "phase": "blind_first_pass",
        "view_manifest_hash": "sha256:view",
        "snapshot_id": "snapshot-1",
        "clause_results": [{"clause_id": "C1", "decision": "pass"}],
        "findings": [],
        "overall": "pass",
        "attestation": "reviewed independently",
        "request_id": "verdict-native-request-1",
        "identity": identity,
        "lease_token": lease["token"],
        "fencing_counter": lease["fencing_counter"],
    });

    let mut missing_manifest = verdict_params.clone();
    missing_manifest
        .as_object_mut()
        .unwrap()
        .remove("view_manifest_hash");
    let err = store
        .handle_verdict_submit(peer.clone(), &missing_manifest)
        .expect_err("缺失 view_manifest_hash 必须在写入前拒绝");
    assert_eq!(err.code, "invalid_params");

    let mut blank_manifest = verdict_params.clone();
    blank_manifest["view_manifest_hash"] = Value::String("   ".to_string());
    let err = store
        .handle_verdict_submit(peer.clone(), &blank_manifest)
        .expect_err("空白 view_manifest_hash 必须在写入前拒绝");
    assert_eq!(err.code, "invalid_params");

    let conn = store.conn.lock().unwrap();
    let rejected_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_verdict_events WHERE task_id = 'T-VERDICT-NATIVE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rejected_count, 0, "拒绝的 provenance 不得留下 Verdict Ledger");
    drop(conn);

    let first = store
        .handle_verdict_submit(peer.clone(), &verdict_params)
        .unwrap();
    assert_eq!(first["verdict_id"], "V-NATIVE-1");
    assert_eq!(first["replayed"], false);

    let replay = store
        .handle_verdict_submit(peer.clone(), &verdict_params)
        .unwrap();
    assert_eq!(replay["verdict_id"], "V-NATIVE-1");
    assert_eq!(replay["replayed"], true);

    let mut mismatch = verdict_params.clone();
    mismatch["overall"] = Value::String("block".to_string());
    let err = store
        .handle_verdict_submit(peer.clone(), &mismatch)
        .unwrap_err();
    assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");

    let mut wrong_role_hash = verdict_params.clone();
    wrong_role_hash["request_id"] = Value::String("verdict-native-request-2".to_string());
    wrong_role_hash["verdict_id"] = Value::String("V-NATIVE-2".to_string());
    wrong_role_hash["role_contract_hash"] = Value::String("sha256:wrong".to_string());
    let err = store
        .handle_verdict_submit(peer, &wrong_role_hash)
        .unwrap_err();
    assert_eq!(err.code, "E_ROLE_CONTRACT_HASH_MISMATCH");

    let conn = store.conn.lock().unwrap();
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_verdict_events WHERE task_id = 'T-VERDICT-NATIVE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    let (task_hash, persisted_step_id, reviewer_provenance): (String, String, String) = conn
        .query_row(
            "SELECT contract_hash, step_id, reviewer_identity FROM task_verdict_events
                 WHERE verdict_id = 'V-NATIVE-1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(task_hash, "sha256:task-contract");
    // P0C-R4 回归：verdict.submit 必须持久化 step_id，否则 reviewer_pass handoff 因
    // source_step_id == verdict.step_id 恒失败（E_HANDOFF_VERDICT_PROVENANCE_MISMATCH）。
    assert_eq!(persisted_step_id, step_id, "verdict.submit 必须持久化绑定 step_id");
    assert!(reviewer_provenance.contains("role_contract"));
    assert!(reviewer_provenance.contains("verdict-native-request-1"));
}

/// REQ-GOV-STEPLESS-VERDICT（T-1796177372737-cf978330）verdict 侧回归：
/// 0 步骤任务的 task-level verdict（step_id=null）PASS/BLOCKED 双臂放行，
/// 非空 step_id 仍拒；存量 step 任务的 step 命中校验不回退。
#[test]
fn test_verdict_submit_stepless_task_level_arms_and_step_guard() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    // 0 步骤任务：不携带 steps 字段（handle_task_create 缺省按空步骤处理）。
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-STEPLESS-VERDICT",
                "title": "stepless task-level verdict",
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [{
                    "role": "independent_reviewer",
                    "skill_id": "none",
                    "skill_version": "v1",
                    "prompt_template_id": "reviewer-v1",
                    "prompt_hash": "sha256:prompt",
                    "allowed_paths": [],
                    "forbidden_paths": ["a.rs"],
                    "commands": ["cargo test"],
                    "acceptance_checks": ["focused tests pass"],
                    "required_evidence": ["test_log"],
                    "handoff_to": "adjudicator",
                    "independence": {"different_session_from": ["implementer"]}
                },
                {"role": "executor", "independence": "{}"},
                {"role": "reviewer", "independence": "{}"},
                {"role": "adjudicator", "independence": "{}"}]
            }),
        )
        .unwrap();

    let (contract_id, contract_hash, contract_revision, role_contract_id, role_contract_revision, role_contract_hash) = {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'review' WHERE id = 'T-STEPLESS-VERDICT'",
            [],
        )
        .unwrap();
        let step_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id = 'T-STEPLESS-VERDICT'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(step_count, 0, "夹具必须是 0 步骤任务");
        let (contract_id, contract_revision, contract_hash): (String, i64, String) = conn
            .query_row(
                "SELECT contract_id, revision, contract_hash FROM task_contract_revisions
                 WHERE task_id = 'T-STEPLESS-VERDICT' ORDER BY revision DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        let row: (
                String,
                i64,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
            ) = conn
                .query_row(
                    "SELECT contract_id, revision, role, step_id, skill_id, skill_version,
                            prompt_template_id, prompt_hash, allowed_paths, forbidden_paths,
                            commands, acceptance_checks, required_evidence, handoff_to, independence
                     FROM role_contracts
                     WHERE task_id = 'T-STEPLESS-VERDICT' AND role = 'independent_reviewer' AND is_current = 1",
                    [],
                    |r| {
                        Ok((
                            r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                            r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?,
                            r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?,
                        ))
                    },
                )
                .unwrap();
        let payload = serde_json::json!({
            "canonicalization_version": "role-contract-c14n/v1",
            "contract_id": row.0,
            "revision": row.1,
            "task_id": "T-STEPLESS-VERDICT",
            "role": row.2,
            "step_id": row.3,
            "skill_id": row.4,
            "skill_version": row.5,
            "prompt_template_id": row.6,
            "prompt_hash": row.7,
            "allowed_paths": row.8,
            "forbidden_paths": row.9,
            "commands": row.10,
            "acceptance_checks": row.11,
            "required_evidence": row.12,
            "handoff_to": row.13,
            "independence": row.14,
        });
        (
            contract_id,
            contract_hash,
            contract_revision,
            payload["contract_id"].as_str().unwrap().to_string(),
            payload["revision"].as_i64().unwrap(),
            format!("sha256:{}", sha256_hex(payload.to_string().as_bytes())),
        )
    };

    register_agent_with_identity(
        &store,
        &peer,
        "agent-stepless-verdict-rev",
        "stepless-verdict-inst",
        "stepless-verdict-sess",
        "independent_reviewer",
    );
    let identity = lease_identity(
        "agent-stepless-verdict-rev",
        "stepless-verdict-sess",
        "claude-test",
        "independent_reviewer",
    );
    let lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-VERDICT",
                "role": "reviewer",
                "identity": identity,
            }),
        )
        .unwrap();
    let base = serde_json::json!({
        "task_id": "T-STEPLESS-VERDICT",
        "step_id": Value::Null,
        "contract_id": contract_id,
        "contract_revision": contract_revision,
        "contract_hash": contract_hash,
        "role_contract_id": role_contract_id,
        "role_contract_revision": role_contract_revision,
        "role_contract_hash": role_contract_hash,
        "phase": "blind_first_pass",
        "view_manifest_hash": "sha256:view",
        "snapshot_id": "snapshot-stepless-1",
        "clause_results": [{"clause_id": "C1", "decision": "pass"}],
        "findings": [],
        "overall": "pass",
        "attestation": "stepless task-level review",
        "request_id": "stepless-verdict-request-1",
        "identity": identity,
        "lease_token": lease["token"],
        "fencing_counter": lease["fencing_counter"],
    });

    // PASS 臂：stepless 任务 step_id=null 放行。
    let pass = store.handle_verdict_submit(peer.clone(), &base).unwrap();
    assert_eq!(pass["replayed"], false);

    // BLOCKED 臂：stepless 任务 step_id=null 同样放行（治理整改入口）。
    let mut blocked = base.clone();
    blocked["overall"] = Value::String("block".to_string());
    blocked["verdict_id"] = Value::String("V-STEPLESS-BLOCK".to_string());
    blocked["request_id"] = Value::String("stepless-verdict-request-2".to_string());
    blocked["findings"] = serde_json::json!([{"finding_id": "F1", "severity": "major"}]);
    let blocked = store.handle_verdict_submit(peer.clone(), &blocked).unwrap();
    assert_eq!(blocked["replayed"], false);

    // stepless 任务不接受非空 step_id（禁止伪造 step 引用）。
    let mut bogus_step = base.clone();
    bogus_step["step_id"] = Value::String("S-FAKE-STEP".to_string());
    bogus_step["verdict_id"] = Value::String("V-STEPLESS-BOGUS".to_string());
    bogus_step["request_id"] = Value::String("stepless-verdict-request-3".to_string());
    let err = store
        .handle_verdict_submit(peer.clone(), &bogus_step)
        .unwrap_err();
    assert_eq!(err.code, "E_VERDICT_STEP_MISMATCH");

    let conn = store.conn.lock().unwrap();
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_verdict_events WHERE task_id = 'T-STEPLESS-VERDICT'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 2, "PASS/BLOCKED 双臂各一条，伪造 step 的拒绝不得入账");
    let stepless_rows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_verdict_events
             WHERE task_id = 'T-STEPLESS-VERDICT' AND step_id = ''",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stepless_rows, 2, "task-level verdict 以空 step_id 持久化");
    drop(conn);

    // 存量语义回归：task_steps 非空时 step 命中校验不回退。
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-STEPFUL-VERDICT-REG",
                "title": "stepful verdict regression",
                "steps": [{"action": "review", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [{
                    "role": "independent_reviewer",
                    "skill_id": "none",
                    "skill_version": "v1",
                    "prompt_template_id": "reviewer-v1",
                    "prompt_hash": "sha256:prompt",
                    "allowed_paths": [],
                    "forbidden_paths": ["a.rs"],
                    "commands": ["cargo test"],
                    "acceptance_checks": ["focused tests pass"],
                    "required_evidence": ["test_log"],
                    "handoff_to": "adjudicator",
                    "independence": {"different_session_from": ["implementer"]}
                },
                {"role": "executor", "independence": "{}"},
                {"role": "reviewer", "independence": "{}"},
                {"role": "adjudicator", "independence": "{}"}]
            }),
        )
        .unwrap();
    let (step_id, sf_contract_id, sf_contract_hash, sf_contract_revision, rc_id, rc_rev, rc_hash) = {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'review' WHERE id = 'T-STEPFUL-VERDICT-REG'",
            [],
        )
        .unwrap();
        let step_id: String = conn
            .query_row(
                "SELECT id FROM task_steps WHERE task_id = 'T-STEPFUL-VERDICT-REG'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let (sf_contract_id, sf_contract_revision, sf_contract_hash): (String, i64, String) = conn
            .query_row(
                "SELECT contract_id, revision, contract_hash FROM task_contract_revisions
                 WHERE task_id = 'T-STEPFUL-VERDICT-REG' ORDER BY revision DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        let row: (
                String,
                i64,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
            ) = conn
                .query_row(
                    "SELECT contract_id, revision, role, step_id, skill_id, skill_version,
                            prompt_template_id, prompt_hash, allowed_paths, forbidden_paths,
                            commands, acceptance_checks, required_evidence, handoff_to, independence
                     FROM role_contracts
                     WHERE task_id = 'T-STEPFUL-VERDICT-REG' AND role = 'independent_reviewer' AND is_current = 1",
                    [],
                    |r| {
                        Ok((
                            r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                            r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?,
                            r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?,
                        ))
                    },
                )
                .unwrap();
        let payload = serde_json::json!({
            "canonicalization_version": "role-contract-c14n/v1",
            "contract_id": row.0,
            "revision": row.1,
            "task_id": "T-STEPFUL-VERDICT-REG",
            "role": row.2,
            "step_id": row.3,
            "skill_id": row.4,
            "skill_version": row.5,
            "prompt_template_id": row.6,
            "prompt_hash": row.7,
            "allowed_paths": row.8,
            "forbidden_paths": row.9,
            "commands": row.10,
            "acceptance_checks": row.11,
            "required_evidence": row.12,
            "handoff_to": row.13,
            "independence": row.14,
        });
        (
            step_id,
            sf_contract_id,
            sf_contract_hash,
            sf_contract_revision,
            payload["contract_id"].as_str().unwrap().to_string(),
            payload["revision"].as_i64().unwrap(),
            format!("sha256:{}", sha256_hex(payload.to_string().as_bytes())),
        )
    };
    let lease2 = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPFUL-VERDICT-REG",
                "role": "reviewer",
                "identity": identity,
            }),
        )
        .unwrap();
    let stepful_base = serde_json::json!({
        "task_id": "T-STEPFUL-VERDICT-REG",
        "step_id": step_id,
        "contract_id": sf_contract_id,
        "contract_revision": sf_contract_revision,
        "contract_hash": sf_contract_hash,
        "role_contract_id": rc_id,
        "role_contract_revision": rc_rev,
        "role_contract_hash": rc_hash,
        "phase": "blind_first_pass",
        "view_manifest_hash": "sha256:view",
        "snapshot_id": "snapshot-stepful-1",
        "clause_results": [{"clause_id": "C1", "decision": "pass"}],
        "findings": [],
        "overall": "pass",
        "attestation": "stepful regression",
        "request_id": "stepful-verdict-request-1",
        "identity": identity,
        "lease_token": lease2["token"],
        "fencing_counter": lease2["fencing_counter"],
    });
    // 错误 step_id 仍拒（E_VERDICT_STEP_MISMATCH）。
    let mut wrong_step = stepful_base.clone();
    wrong_step["step_id"] = Value::String("S-DOES-NOT-EXIST".to_string());
    let err = store
        .handle_verdict_submit(peer.clone(), &wrong_step)
        .unwrap_err();
    assert_eq!(err.code, "E_VERDICT_STEP_MISMATCH");
    // task_steps 非空且 step_id=null 仍拒（stepless 放行不外溢到有步骤任务）。
    let mut null_step = stepful_base.clone();
    null_step["step_id"] = Value::Null;
    let err = store
        .handle_verdict_submit(peer.clone(), &null_step)
        .unwrap_err();
    assert_eq!(err.code, "E_VERDICT_STEP_MISMATCH");
    // 命中真实 step 的 verdict 正常入账。
    store
        .handle_verdict_submit(peer.clone(), &stepful_base)
        .unwrap();
}

/// 从 DB 读取任务当前 task/role contract 绑定，返回 verdict 所需六元组。
/// stepless 与 stepful 夹具共用，payload 字段以 role_contracts 行为准，
/// 避免手拼 payload 与 daemon c14n 期望漂移。
#[allow(clippy::type_complexity)]
fn seed_review_contract_bindings(
    store: &TaskCollabStore,
    task_id: &str,
) -> (String, i64, String, String, i64, String) {
    let conn = store.conn.lock().unwrap();
    let (contract_id, contract_revision, contract_hash): (String, i64, String) = conn
        .query_row(
            "SELECT contract_id, revision, contract_hash FROM task_contract_revisions
             WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
            params![task_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let row: (
            String,
            i64,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
        ) = conn
            .query_row(
                "SELECT contract_id, revision, role, step_id, skill_id, skill_version,
                        prompt_template_id, prompt_hash, allowed_paths, forbidden_paths,
                        commands, acceptance_checks, required_evidence, handoff_to, independence
                 FROM role_contracts
                 WHERE task_id = ?1 AND role = 'independent_reviewer' AND is_current = 1",
                params![task_id],
                |r| {
                    Ok((
                        r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                        r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?,
                        r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?,
                    ))
                },
            )
            .unwrap();
    let payload = serde_json::json!({
        "canonicalization_version": "role-contract-c14n/v1",
        "contract_id": row.0,
        "revision": row.1,
        "task_id": task_id,
        "role": row.2,
        "step_id": row.3,
        "skill_id": row.4,
        "skill_version": row.5,
        "prompt_template_id": row.6,
        "prompt_hash": row.7,
        "allowed_paths": row.8,
        "forbidden_paths": row.9,
        "commands": row.10,
        "acceptance_checks": row.11,
        "required_evidence": row.12,
        "handoff_to": row.13,
        "independence": row.14,
    });
    (
        contract_id,
        contract_revision,
        contract_hash,
        payload["contract_id"].as_str().unwrap().to_string(),
        payload["revision"].as_i64().unwrap(),
        format!("sha256:{}", sha256_hex(payload.to_string().as_bytes())),
    )
}

/// REQ-GOV-STEPLESS-VERDICT handoff 侧夹具：建 0 步骤 review 任务 + bootstrap 契约 +
/// reviewer role contract，返回 verdict/handoff 所需绑定。
#[allow(clippy::type_complexity)]
fn seed_stepless_review_task(
    store: &TaskCollabStore,
    peer: &PeerCredential,
    task_id: &str,
) -> (String, i64, String, String, i64, String) {
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": task_id,
                "title": format!("stepless handoff {}", task_id),
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [{
                    "role": "independent_reviewer",
                    "skill_id": "none",
                    "skill_version": "v1",
                    "prompt_template_id": "reviewer-v1",
                    "prompt_hash": "sha256:prompt",
                    "allowed_paths": [],
                    "forbidden_paths": ["a.rs"],
                    "commands": ["cargo test"],
                    "acceptance_checks": ["focused tests pass"],
                    "required_evidence": ["test_log"],
                    "handoff_to": "adjudicator",
                    "independence": {"different_session_from": ["implementer"]}
                },
                {"role": "executor", "independence": "{}"},
                {"role": "reviewer", "independence": "{}"},
                {"role": "adjudicator", "independence": "{}"}]
            }),
        )
        .unwrap();
    let conn = store.conn.lock().unwrap();
    conn.execute(
        "UPDATE tasks SET status = 'review' WHERE id = ?1",
        params![task_id],
    )
    .unwrap();
    let step_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1",
            params![task_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(step_count, 0, "夹具必须是 0 步骤任务");
    let (contract_id, contract_revision, contract_hash): (String, i64, String) = conn
        .query_row(
            "SELECT contract_id, revision, contract_hash FROM task_contract_revisions
             WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
            params![task_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let row: (
            String,
            i64,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
        ) = conn
            .query_row(
                "SELECT contract_id, revision, role, step_id, skill_id, skill_version,
                        prompt_template_id, prompt_hash, allowed_paths, forbidden_paths,
                        commands, acceptance_checks, required_evidence, handoff_to, independence
                 FROM role_contracts
                 WHERE task_id = ?1 AND role = 'independent_reviewer' AND is_current = 1",
                params![task_id],
                |r| {
                    Ok((
                        r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                        r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?,
                        r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?,
                    ))
                },
            )
            .unwrap();
    let payload = serde_json::json!({
        "canonicalization_version": "role-contract-c14n/v1",
        "contract_id": row.0,
        "revision": row.1,
        "task_id": task_id,
        "role": row.2,
        "step_id": row.3,
        "skill_id": row.4,
        "skill_version": row.5,
        "prompt_template_id": row.6,
        "prompt_hash": row.7,
        "allowed_paths": row.8,
        "forbidden_paths": row.9,
        "commands": row.10,
        "acceptance_checks": row.11,
        "required_evidence": row.12,
        "handoff_to": row.13,
        "independence": row.14,
    });
    (
        contract_id,
        contract_revision,
        contract_hash,
        payload["contract_id"].as_str().unwrap().to_string(),
        payload["revision"].as_i64().unwrap(),
        format!("sha256:{}", sha256_hex(payload.to_string().as_bytes())),
    )
}

/// REQ-GOV-STEPLESS-VERDICT（T-1796177372737-cf978330）handoff 侧回归：
/// 0 步骤任务 reviewer_pass / reviewer_blocked 的 task-level handoff（step_id=null）
/// 放行；stepless 任务携带非空 step_id 拒绝；存量 step 任务 reviewer_pass
/// step_id=null 仍拒（fail-closed 不回退）。
#[test]
fn test_task_handoff_stepless_task_level_pass_and_blocked_arms() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);

    // ---- PASS 臂：stepless reviewer_pass task-level handoff ----
    let (contract_id, contract_revision, contract_hash, rc_id, rc_rev, rc_hash) =
        seed_stepless_review_task(&store, &peer, "T-STEPLESS-HANDOFF-PASS");
    register_agent_with_identity(
        &store,
        &peer,
        "agent-stepless-handoff-rev",
        "stepless-handoff-inst",
        "stepless-handoff-sess",
        "independent_reviewer",
    );
    let identity = serde_json::json!({
        "agent_id": "agent-stepless-handoff-rev",
        "agent_instance_id": "stepless-handoff-inst",
        "client_id": "trae",
        "model_id": "claude-test",
        "session_id": "stepless-handoff-sess",
        "role": "independent_reviewer",
    });
    let lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-HANDOFF-PASS",
                "role": "reviewer",
                "identity": identity,
            }),
        )
        .unwrap();
    store
        .handle_verdict_submit(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-HANDOFF-PASS",
                "step_id": Value::Null,
                "contract_id": contract_id,
                "contract_revision": contract_revision,
                "contract_hash": contract_hash,
                "role_contract_id": rc_id,
                "role_contract_revision": rc_rev,
                "role_contract_hash": rc_hash,
                "phase": "blind_first_pass",
                "view_manifest_hash": "sha256:view",
                "snapshot_id": "snapshot-stepless-pass",
                "clause_results": [{"clause_id": "C1", "decision": "pass"}],
                "findings": [],
                "overall": "pass",
                "attestation": "stepless pass",
                "request_id": "stepless-handoff-pass-verdict-1",
                "identity": identity,
                "lease_token": lease["token"],
                "fencing_counter": lease["fencing_counter"],
            }),
        )
        .unwrap();

    let handoff_base = serde_json::json!({
        "task_id": "T-STEPLESS-HANDOFF-PASS",
        "from_role": "reviewer",
        "outcome": "reviewer_pass",
        "next_role": "adjudicator",
        "next_action": "提交裁决",
        "reason": "stepless task-level review pass",
        "independence_requirement": "required",
        "request_id": "stepless-handoff-pass-1",
        "step_id": Value::Null,
        "report_request_id": "rev-report-stepless-pass",
        "evidence_path": "evidence/stepless/reviewer.md",
        "evidence_hash": "sha256:reviewer-evidence",
        "identity": identity,
        "lease_token": lease["token"],
        "fencing_counter": lease["fencing_counter"],
    });
    let pass = store
        .handle_task_handoff(peer.clone(), &handoff_base)
        .unwrap();
    assert_eq!(pass["replayed"], false);
    assert_eq!(pass["status"], "review");
    assert_eq!(pass["remediation_step_id"], Value::Null);

    // stepless 任务 reviewer_pass 携带非空 step_id：拒绝（禁止伪造 step 引用）。
    let mut bogus = handoff_base.clone();
    bogus["request_id"] = Value::String("stepless-handoff-pass-bogus-step".to_string());
    bogus["step_id"] = Value::String("S-FAKE-STEP".to_string());
    let err = store.handle_task_handoff(peer.clone(), &bogus).unwrap_err();
    assert_eq!(err.code, "E_HANDOFF_STEP_REQUIRED");

    // ---- BLOCKED 臂：stepless reviewer_blocked task-level handoff ----
    let (contract_id, contract_revision, contract_hash, rc_id, rc_rev, rc_hash) =
        seed_stepless_review_task(&store, &peer, "T-STEPLESS-HANDOFF-BLOCK");
    let lease_block = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-HANDOFF-BLOCK",
                "role": "reviewer",
                "identity": identity,
            }),
        )
        .unwrap();
    store
        .handle_verdict_submit(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-HANDOFF-BLOCK",
                "step_id": Value::Null,
                "contract_id": contract_id,
                "contract_revision": contract_revision,
                "contract_hash": contract_hash,
                "role_contract_id": rc_id,
                "role_contract_revision": rc_rev,
                "role_contract_hash": rc_hash,
                "phase": "blind_first_pass",
                "view_manifest_hash": "sha256:view",
                "snapshot_id": "snapshot-stepless-block",
                "clause_results": [{"clause_id": "C1", "decision": "block"}],
                "findings": [{"finding_id": "F1", "severity": "major",
                              "title": "stepless task-level defect"}],
                "overall": "block",
                "attestation": "stepless block",
                "request_id": "stepless-handoff-block-verdict-1",
                "identity": identity,
                "lease_token": lease_block["token"],
                "fencing_counter": lease_block["fencing_counter"],
            }),
        )
        .unwrap();
    let blocked = store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-HANDOFF-BLOCK",
                "from_role": "reviewer",
                "outcome": "reviewer_blocked",
                "next_role": "executor",
                "next_action": "原地整改",
                "reason": "stepless task-level review blocked",
                "independence_requirement": "not_required",
                "request_id": "stepless-handoff-block-1",
                "step_id": Value::Null,
                "report_request_id": "rev-report-stepless-block",
                "evidence_path": "evidence/stepless/reviewer-blocked.md",
                "evidence_hash": "sha256:reviewer-blocked-evidence",
                "identity": identity,
                "lease_token": lease_block["token"],
                "fencing_counter": lease_block["fencing_counter"],
            }),
        )
        .unwrap();
    let remediation_step_id = blocked["remediation_step_id"]
        .as_str()
        .expect("reviewer_blocked 必须产出 remediation step")
        .to_string();
    assert_eq!(blocked["status"], "in_progress");
    {
        let conn = store.conn.lock().unwrap();
        let fix_steps: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps
                 WHERE task_id = 'T-STEPLESS-HANDOFF-BLOCK' AND action = 'fix_defect'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fix_steps, 1, "task-level blocked 应产出唯一 fix_defect 整改步骤");
    }

    // ---- 存量语义回归：task_steps 非空时 reviewer_pass step_id=null 仍拒 ----
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-STEPFUL-HANDOFF-REG",
                "title": "stepful handoff regression",
                "steps": [{"action": "review", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [{
                    "role": "independent_reviewer",
                    "skill_id": "none",
                    "skill_version": "v1",
                    "prompt_template_id": "reviewer-v1",
                    "prompt_hash": "sha256:prompt",
                    "allowed_paths": [],
                    "forbidden_paths": ["a.rs"],
                    "commands": ["cargo test"],
                    "acceptance_checks": ["focused tests pass"],
                    "required_evidence": ["test_log"],
                    "handoff_to": "adjudicator",
                    "independence": {"different_session_from": ["implementer"]}
                },
                {"role": "executor", "independence": "{}"},
                {"role": "reviewer", "independence": "{}"},
                {"role": "adjudicator", "independence": "{}"}]
            }),
        )
        .unwrap();
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'review' WHERE id = 'T-STEPFUL-HANDOFF-REG'",
            [],
        )
        .unwrap();
    }
    let lease_reg = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPFUL-HANDOFF-REG",
                "role": "reviewer",
                "identity": identity,
            }),
        )
        .unwrap();
    let err = store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPFUL-HANDOFF-REG",
                "from_role": "reviewer",
                "outcome": "reviewer_pass",
                "next_role": "adjudicator",
                "next_action": "提交裁决",
                "reason": "stepful task must bind source step",
                "independence_requirement": "required",
                "request_id": "stepful-handoff-null-step",
                "step_id": Value::Null,
                "report_request_id": "rev-report-stepful",
                "evidence_path": "evidence/stepful/reviewer.md",
                "evidence_hash": "sha256:stepful-evidence",
                "identity": identity,
                "lease_token": lease_reg["token"],
                "fencing_counter": lease_reg["fencing_counter"],
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_HANDOFF_STEP_REQUIRED",
        "task_steps 非空时 reviewer_pass step_id=null 必须 fail-closed"
    );
}

/// REQ-GOV-STEPLESS-ADJ（T-1796180848061-f90a0cfc）handoff 侧回归：
/// 0 步骤任务 reviewer_pass → adjudicator_accepted（task-level 收口，step_id=null）
/// 与 adjudicator_returned（task-level 退回，产出 fix_defect）双臂放行；
/// stepless 任务携带非空 step_id 拒（禁伪造，accepted 臂 / returned 臂分别由
/// E_HANDOFF_STEP_REQUIRED / E_REMEDIATION_SOURCE_STEP_INVALID fail-closed）；
/// 存量 step 任务：adjudicator_accepted step_id=null 拒、真实 step 收口语义不变、
/// adjudicator_returned step_id=null 不得引用带 source step 的 verdict。
#[test]
fn test_task_handoff_stepless_adjudicator_arms_and_step_guard() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);

    let reviewer_identity = serde_json::json!({
        "agent_id": "agent-stepless-adj-rev",
        "agent_instance_id": "stepless-adj-rev-inst",
        "client_id": "trae",
        "model_id": "claude-test",
        "session_id": "stepless-adj-rev-sess",
        "role": "independent_reviewer",
    });
    register_agent_with_identity(
        &store,
        &peer,
        "agent-stepless-adj-rev",
        "stepless-adj-rev-inst",
        "stepless-adj-rev-sess",
        "independent_reviewer",
    );
    let adjudicator_identity = serde_json::json!({
        "agent_id": "agent-stepless-adj",
        "agent_instance_id": "stepless-adj-inst",
        "client_id": "trae",
        "model_id": "model-adjudicator",
        "session_id": "stepless-adj-sess",
        "role": "adjudicator",
    });
    register_agent_with_identity(
        &store,
        &peer,
        "agent-stepless-adj",
        "stepless-adj-inst",
        "stepless-adj-sess",
        "adjudicator",
    );

    // ---- ACCEPTED 臂：stepless reviewer_pass → adjudicator_accepted 收口 ----
    let (contract_id, contract_revision, contract_hash, rc_id, rc_rev, rc_hash) =
        seed_stepless_review_task(&store, &peer, "T-STEPLESS-ADJ-ACCEPT");
    let lease_rev = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-ACCEPT",
                "role": "reviewer",
                "identity": reviewer_identity,
            }),
        )
        .unwrap();
    store
        .handle_verdict_submit(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-ACCEPT",
                "step_id": Value::Null,
                "contract_id": contract_id,
                "contract_revision": contract_revision,
                "contract_hash": contract_hash,
                "role_contract_id": rc_id,
                "role_contract_revision": rc_rev,
                "role_contract_hash": rc_hash,
                "phase": "blind_first_pass",
                "view_manifest_hash": "sha256:view",
                "snapshot_id": "snapshot-stepless-adj-accept",
                "clause_results": [{"clause_id": "C1", "decision": "pass"}],
                "findings": [],
                "overall": "pass",
                "attestation": "stepless adj accept",
                "request_id": "stepless-adj-accept-verdict-1",
                "identity": reviewer_identity,
                "lease_token": lease_rev["token"],
                "fencing_counter": lease_rev["fencing_counter"],
            }),
        )
        .unwrap();
    store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-ACCEPT",
                "from_role": "reviewer",
                "outcome": "reviewer_pass",
                "next_role": "adjudicator",
                "next_action": "提交裁决",
                "reason": "stepless task-level review pass (adj accept)",
                "independence_requirement": "required",
                "request_id": "stepless-adj-accept-pass-1",
                "step_id": Value::Null,
                "report_request_id": "rev-report-stepless-adj-accept",
                "evidence_path": "evidence/stepless-adj/reviewer-accept.md",
                "evidence_hash": "sha256:reviewer-adj-accept",
                "identity": reviewer_identity,
                "lease_token": lease_rev["token"],
                "fencing_counter": lease_rev["fencing_counter"],
            }),
        )
        .unwrap();

    let lease_adj = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-ACCEPT",
                "role": "adjudicator",
                "identity": adjudicator_identity,
            }),
        )
        .unwrap();
    let accepted = store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-ACCEPT",
                "from_role": "adjudicator",
                "outcome": "adjudicator_accepted",
                "next_role": "complete",
                "next_action": "任务收口",
                "reason": "stepless task-level adjudication accepted",
                "independence_requirement": "not_applicable",
                "request_id": "stepless-adj-accept-1",
                "step_id": Value::Null,
                "report_request_id": "adj-report-stepless-accept",
                "evidence_path": "evidence/stepless-adj/accept.md",
                "evidence_hash": "sha256:adj-accept-evidence",
                "identity": adjudicator_identity,
                "lease_token": lease_adj["token"],
                "fencing_counter": lease_adj["fencing_counter"],
            }),
        )
        .unwrap();
    assert_eq!(accepted["replayed"], false);
    assert_eq!(accepted["status"], "review");
    assert_eq!(accepted["remediation_step_id"], Value::Null);

    // stepless 任务 adjudicator_accepted 携带非空 step_id：拒绝（禁止伪造 step 引用）。
    let accepted_bogus = serde_json::json!({
        "task_id": "T-STEPLESS-ADJ-ACCEPT",
        "from_role": "adjudicator",
        "outcome": "adjudicator_accepted",
        "next_role": "complete",
        "next_action": "任务收口",
        "reason": "stepless task-level adjudication accepted with bogus step",
        "independence_requirement": "not_applicable",
        "request_id": "stepless-adj-accept-bogus-step",
        "step_id": Value::String("S-FAKE-STEP".to_string()),
        "report_request_id": "adj-report-stepless-accept",
        "evidence_path": "evidence/stepless-adj/accept.md",
        "evidence_hash": "sha256:adj-accept-evidence",
        "identity": adjudicator_identity,
        "lease_token": lease_adj["token"],
        "fencing_counter": lease_adj["fencing_counter"],
    });
    let err = store
        .handle_task_handoff(peer.clone(), &accepted_bogus)
        .unwrap_err();
    assert_eq!(err.code, "E_HANDOFF_STEP_REQUIRED");

    // ---- RETURNED 臂：stepless reviewer_pass → adjudicator_returned 退回整改 ----
    let (contract_id, contract_revision, contract_hash, rc_id, rc_rev, rc_hash) =
        seed_stepless_review_task(&store, &peer, "T-STEPLESS-ADJ-RETURN");
    let lease_rev2 = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-RETURN",
                "role": "reviewer",
                "identity": reviewer_identity,
            }),
        )
        .unwrap();
    store
        .handle_verdict_submit(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-RETURN",
                "step_id": Value::Null,
                "contract_id": contract_id,
                "contract_revision": contract_revision,
                "contract_hash": contract_hash,
                "role_contract_id": rc_id,
                "role_contract_revision": rc_rev,
                "role_contract_hash": rc_hash,
                "phase": "blind_first_pass",
                "view_manifest_hash": "sha256:view",
                "snapshot_id": "snapshot-stepless-adj-return",
                "clause_results": [{"clause_id": "C1", "decision": "pass"}],
                "findings": [],
                "overall": "pass",
                "attestation": "stepless adj return",
                "request_id": "stepless-adj-return-verdict-1",
                "identity": reviewer_identity,
                "lease_token": lease_rev2["token"],
                "fencing_counter": lease_rev2["fencing_counter"],
            }),
        )
        .unwrap();
    store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-RETURN",
                "from_role": "reviewer",
                "outcome": "reviewer_pass",
                "next_role": "adjudicator",
                "next_action": "提交裁决",
                "reason": "stepless task-level review pass (adj return)",
                "independence_requirement": "required",
                "request_id": "stepless-adj-return-pass-1",
                "step_id": Value::Null,
                "report_request_id": "rev-report-stepless-adj-return",
                "evidence_path": "evidence/stepless-adj/reviewer-return.md",
                "evidence_hash": "sha256:reviewer-adj-return",
                "identity": reviewer_identity,
                "lease_token": lease_rev2["token"],
                "fencing_counter": lease_rev2["fencing_counter"],
            }),
        )
        .unwrap();

    let lease_adj2 = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-RETURN",
                "role": "adjudicator",
                "identity": adjudicator_identity,
            }),
        )
        .unwrap();

    // stepless 任务 adjudicator_returned 携带非空 step_id：拒绝（source step 查询 fail-closed）。
    let returned_bogus = serde_json::json!({
        "task_id": "T-STEPLESS-ADJ-RETURN",
        "from_role": "adjudicator",
        "outcome": "adjudicator_returned",
        "next_role": "executor",
        "next_action": "原地整改",
        "reason": "stepless task-level adjudication returned with bogus step",
        "independence_requirement": "not_required",
        "request_id": "stepless-adj-return-bogus-step",
        "step_id": Value::String("S-FAKE-STEP".to_string()),
        "report_request_id": "adj-report-stepless-return",
        "evidence_path": "evidence/stepless-adj/return.md",
        "evidence_hash": "sha256:adj-return-evidence",
        "identity": adjudicator_identity,
        "lease_token": lease_adj2["token"],
        "fencing_counter": lease_adj2["fencing_counter"],
    });
    let err = store
        .handle_task_handoff(peer.clone(), &returned_bogus)
        .unwrap_err();
    assert_eq!(err.code, "E_REMEDIATION_SOURCE_STEP_INVALID");

    let returned = store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-ADJ-RETURN",
                "from_role": "adjudicator",
                "outcome": "adjudicator_returned",
                "next_role": "executor",
                "next_action": "原地整改",
                "reason": "stepless task-level adjudication returned",
                "independence_requirement": "not_required",
                "request_id": "stepless-adj-return-1",
                "step_id": Value::Null,
                "report_request_id": "adj-report-stepless-return",
                "evidence_path": "evidence/stepless-adj/return.md",
                "evidence_hash": "sha256:adj-return-evidence",
                "identity": adjudicator_identity,
                "lease_token": lease_adj2["token"],
                "fencing_counter": lease_adj2["fencing_counter"],
            }),
        )
        .unwrap();
    let returned_step_id = returned["remediation_step_id"]
        .as_str()
        .expect("stepless adjudicator_returned 必须产出 remediation step")
        .to_string();
    assert_eq!(returned["status"], "in_progress");
    {
        let conn = store.conn.lock().unwrap();
        let (action, metadata): (String, String) = conn
            .query_row(
                "SELECT action, result FROM task_steps WHERE id = ?1 AND task_id = ?2",
                params![returned_step_id, "T-STEPLESS-ADJ-RETURN"],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(action, "fix_defect");
        let value: Value = serde_json::from_str(&metadata).unwrap();
        assert_eq!(
            value["source_outcome"], "adjudicator_returned",
            "remediation provenance 必须绑定 adjudicator_returned"
        );
        assert!(
            value.get("remediation_of_step_id").map(Value::is_null).unwrap_or(true),
            "stepless remediation 的 remediation_of_step_id 按既有 task-level 空引约定"
        );
        assert!(
            !value["source_verdict_id"].as_str().unwrap_or("").is_empty(),
            "remediation provenance 必须绑定 source verdict"
        );
    }

    // ---- 存量语义回归：task_steps 非空任务 ----
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-STEPFUL-ADJ-REG",
                "title": "stepful adjudicator regression",
                "steps": [{"action": "review", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [{
                    "role": "independent_reviewer",
                    "skill_id": "none",
                    "skill_version": "v1",
                    "prompt_template_id": "reviewer-v1",
                    "prompt_hash": "sha256:prompt",
                    "allowed_paths": [],
                    "forbidden_paths": ["a.rs"],
                    "commands": ["cargo test"],
                    "acceptance_checks": ["focused tests pass"],
                    "required_evidence": ["test_log"],
                    "handoff_to": "adjudicator",
                    "independence": {"different_session_from": ["implementer"]}
                },
                {"role": "executor", "independence": "{}"},
                {"role": "reviewer", "independence": "{}"},
                {"role": "adjudicator", "independence": "{}"}]
            }),
        )
        .unwrap();
    let (stepful_step_id,): (String,) = {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'review' WHERE id = 'T-STEPFUL-ADJ-REG'",
            [],
        )
        .unwrap();
        conn.query_row(
            "SELECT id FROM task_steps WHERE task_id = 'T-STEPFUL-ADJ-REG' LIMIT 1",
            [],
            |r| Ok((r.get(0)?,)),
        )
        .unwrap()
    };
    let lease_rev3 = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPFUL-ADJ-REG",
                "role": "reviewer",
                "identity": reviewer_identity,
            }),
        )
        .unwrap();
    let (contract_id, contract_revision, contract_hash, rc_id, rc_rev, rc_hash) =
        seed_review_contract_bindings(&store, "T-STEPFUL-ADJ-REG");
    store
        .handle_verdict_submit(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPFUL-ADJ-REG",
                "step_id": stepful_step_id,
                "contract_id": contract_id,
                "contract_revision": contract_revision,
                "contract_hash": contract_hash,
                "role_contract_id": rc_id,
                "role_contract_revision": rc_rev,
                "role_contract_hash": rc_hash,
                "phase": "blind_first_pass",
                "view_manifest_hash": "sha256:view",
                "snapshot_id": "snapshot-stepful-adj-reg",
                "clause_results": [{"clause_id": "C1", "decision": "pass"}],
                "findings": [],
                "overall": "pass",
                "attestation": "stepful adj regression",
                "request_id": "stepful-adj-reg-verdict-1",
                "identity": reviewer_identity,
                "lease_token": lease_rev3["token"],
                "fencing_counter": lease_rev3["fencing_counter"],
            }),
        )
        .unwrap();

    let lease_adj3 = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPFUL-ADJ-REG",
                "role": "adjudicator",
                "identity": adjudicator_identity,
            }),
        )
        .unwrap();

    // task_steps 非空时 adjudicator_accepted step_id=null 仍拒（fail-closed 不回退）。
    let err = store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPFUL-ADJ-REG",
                "from_role": "adjudicator",
                "outcome": "adjudicator_accepted",
                "next_role": "complete",
                "next_action": "任务收口",
                "reason": "stepful task must bind source step",
                "independence_requirement": "not_applicable",
                "request_id": "stepful-adj-null-step",
                "step_id": Value::Null,
                "report_request_id": "adj-report-stepful",
                "evidence_path": "evidence/stepful/adj.md",
                "evidence_hash": "sha256:adj-stepful-evidence",
                "identity": adjudicator_identity,
                "lease_token": lease_adj3["token"],
                "fencing_counter": lease_adj3["fencing_counter"],
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_HANDOFF_STEP_REQUIRED",
        "task_steps 非空时 adjudicator_accepted step_id=null 必须 fail-closed"
    );

    // task_steps 非空时 adjudicator_returned step_id=null 不得引用带 source step
    // 的 verdict（fail-closed 不回退）。
    let err = store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPFUL-ADJ-REG",
                "from_role": "adjudicator",
                "outcome": "adjudicator_returned",
                "next_role": "executor",
                "next_action": "原地整改",
                "reason": "stepful task-level returned must not reference step verdict",
                "independence_requirement": "not_required",
                "request_id": "stepful-adj-return-null-step",
                "step_id": Value::Null,
                "report_request_id": "adj-report-stepful",
                "evidence_path": "evidence/stepful/adj.md",
                "evidence_hash": "sha256:adj-stepful-evidence",
                "identity": adjudicator_identity,
                "lease_token": lease_adj3["token"],
                "fencing_counter": lease_adj3["fencing_counter"],
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REMEDIATION_VERDICT_STEP_MISMATCH",
        "task_steps 非空时 adjudicator_returned step_id=null 引用带 step verdict 必须 fail-closed"
    );

    // 存量语义零变化：stepful 任务 adjudicator_accepted 绑定真实 step 仍放行。
    let accepted_stepful = store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPFUL-ADJ-REG",
                "from_role": "adjudicator",
                "outcome": "adjudicator_accepted",
                "next_role": "complete",
                "next_action": "任务收口",
                "reason": "stepful adjudication accepted bound to source step",
                "independence_requirement": "not_applicable",
                "request_id": "stepful-adj-accept-step-1",
                "step_id": stepful_step_id,
                "report_request_id": "adj-report-stepful",
                "evidence_path": "evidence/stepful/adj.md",
                "evidence_hash": "sha256:adj-stepful-evidence",
                "identity": adjudicator_identity,
                "lease_token": lease_adj3["token"],
                "fencing_counter": lease_adj3["fencing_counter"],
            }),
        )
        .unwrap();
    assert_eq!(accepted_stepful["replayed"], false);
    assert_eq!(accepted_stepful["remediation_step_id"], Value::Null);
}

/// REQ-GOV-STEPLESS-CLOSE（第五入口收敛，T-1796190905326-9cc4683c）：stepless 任务
/// 全链路收口回归——reviewer_pass → adjudicator_accepted（task-level，step_id=null）
/// → task.apply → task.close。task_steps 为空任务不再被 E_NO_STEPS 拒绝关闭；
/// close 为 task-level 操作（无 step_id 入参），放行条件由事务内 COUNT(*) 权威判定。
#[test]
fn test_task_stepless_full_chain_apply_and_close() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);

    let reviewer_identity = serde_json::json!({
        "agent_id": "agent-stepless-chain-rev",
        "agent_instance_id": "stepless-chain-rev-inst",
        "client_id": "trae",
        "model_id": "claude-test",
        "session_id": "stepless-chain-rev-sess",
        "role": "independent_reviewer",
    });
    register_agent_with_identity(
        &store,
        &peer,
        "agent-stepless-chain-rev",
        "stepless-chain-rev-inst",
        "stepless-chain-rev-sess",
        "independent_reviewer",
    );
    let adjudicator_identity = serde_json::json!({
        "agent_id": "agent-stepless-chain-adj",
        "agent_instance_id": "stepless-chain-adj-inst",
        "client_id": "trae",
        "model_id": "model-adjudicator",
        "session_id": "stepless-chain-adj-sess",
        "role": "adjudicator",
    });
    register_agent_with_identity(
        &store,
        &peer,
        "agent-stepless-chain-adj",
        "stepless-chain-adj-inst",
        "stepless-chain-adj-sess",
        "adjudicator",
    );

    let (contract_id, contract_revision, contract_hash, rc_id, rc_rev, rc_hash) =
        seed_stepless_review_task(&store, &peer, "T-STEPLESS-CHAIN");
    let lease_rev = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-CHAIN",
                "role": "reviewer",
                "identity": reviewer_identity,
            }),
        )
        .unwrap();
    store
        .handle_verdict_submit(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-CHAIN",
                "step_id": Value::Null,
                "contract_id": contract_id,
                "contract_revision": contract_revision,
                "contract_hash": contract_hash,
                "role_contract_id": rc_id,
                "role_contract_revision": rc_rev,
                "role_contract_hash": rc_hash,
                "phase": "blind_first_pass",
                "view_manifest_hash": "sha256:view",
                "snapshot_id": "snapshot-stepless-chain",
                "clause_results": [{"clause_id": "C1", "decision": "pass"}],
                "findings": [],
                "overall": "pass",
                "attestation": "stepless full-chain review",
                "request_id": "stepless-chain-verdict-1",
                "identity": reviewer_identity,
                "lease_token": lease_rev["token"],
                "fencing_counter": lease_rev["fencing_counter"],
            }),
        )
        .unwrap();
    store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-CHAIN",
                "from_role": "reviewer",
                "outcome": "reviewer_pass",
                "next_role": "adjudicator",
                "next_action": "提交裁决",
                "reason": "stepless task-level review pass (full chain)",
                "independence_requirement": "required",
                "request_id": "stepless-chain-pass-1",
                "step_id": Value::Null,
                "report_request_id": "rev-report-stepless-chain",
                "evidence_path": "evidence/stepless-chain/reviewer-accept.md",
                "evidence_hash": "sha256:reviewer-chain",
                "identity": reviewer_identity,
                "lease_token": lease_rev["token"],
                "fencing_counter": lease_rev["fencing_counter"],
            }),
        )
        .unwrap();

    let lease_adj = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-CHAIN",
                "role": "adjudicator",
                "identity": adjudicator_identity,
            }),
        )
        .unwrap();
    let accepted = store
        .handle_task_handoff(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-CHAIN",
                "from_role": "adjudicator",
                "outcome": "adjudicator_accepted",
                "next_role": "complete",
                "next_action": "任务收口",
                "reason": "stepless task-level adjudication accepted (full chain)",
                "independence_requirement": "not_applicable",
                "request_id": "stepless-chain-accept-1",
                "step_id": Value::Null,
                "report_request_id": "adj-report-stepless-chain",
                "evidence_path": "evidence/stepless-chain/accept.md",
                "evidence_hash": "sha256:adj-chain",
                "identity": adjudicator_identity,
                "lease_token": lease_adj["token"],
                "fencing_counter": lease_adj["fencing_counter"],
            }),
        )
        .unwrap();
    assert_eq!(accepted["replayed"], false);

    // task.apply：review 态 + 已有 stepless pass verdict，S4 无需豁免即放行。
    let applied = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-STEPLESS-CHAIN",
                "lease_token": lease_rev["token"],
                "fencing_counter": lease_rev["fencing_counter"],
            }),
        )
        .unwrap();
    assert_eq!(applied["status"], "applied");

    // task.close 收口臂：stepless（task_steps 为空）放行 task-level close。
    let closed = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-STEPLESS-CHAIN",
                "lease_token": lease_rev["token"],
                "fencing_counter": lease_rev["fencing_counter"],
            }),
        )
        .unwrap();
    assert_eq!(closed["status"], "closed");

    let conn = store.conn.lock().unwrap();
    let (status, closed_at): (String, Option<f64>) = conn
        .query_row(
            "SELECT status, closed_at FROM tasks WHERE id = 'T-STEPLESS-CHAIN'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(status, "closed");
    assert!(closed_at.is_some_and(|ts| ts > 0.0), "close 必须写入真实非零 closed_at");
}

#[test]
fn test_verdict_submit_new_schema_role_contract_triple() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-VERDICT-NEWSCHEMA",
                "title": "new schema role contract verdict",
                "steps": [{"action": "review", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [{
                    "role": "executor",
                    "skill_id": "none",
                    "skill_version": "v1",
                    "prompt_template_id": "exec-v1",
                    "prompt_hash": "sha256:prompt",
                    "allowed_paths": [],
                    "forbidden_paths": ["a.rs"],
                    "commands": ["cargo test"],
                    "acceptance_checks": ["focused tests pass"],
                    "required_evidence": ["test_log"],
                    "handoff_to": "reviewer",
                    "independence": {}
                },
                {"role": "reviewer", "independence": "{}"},
                {"role": "adjudicator", "independence": "{}"}]
            }),
        )
        .unwrap();

    let (step_id, role_contract_id, role_contract_revision, role_contract_revision_id, legacy_role_contract_id, role_contract_hash) = {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'review' WHERE id = 'T-VERDICT-NEWSCHEMA'",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task_contract_revisions
                 (contract_id, revision, contract_hash, profile, task_id, workspace_id,
                  envelope_payload, created_at, created_by)
                 VALUES ('TC-VERDICT-NS', 1, 'sha256:task-contract', 'review',
                         'T-VERDICT-NEWSCHEMA', 1, '{}', 1.0, 'test')",
            [],
        )
        .unwrap();
        let step_id: String = conn
            .query_row(
                "SELECT id FROM task_steps WHERE task_id = 'T-VERDICT-NEWSCHEMA'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let row: (String, String, i64, String, String) = conn
            .query_row(
                "SELECT l.role_contract_lineage_id, r.role_contract_revision_id, r.revision,
                        r.role_contract_hash, legacy.contract_id
                 FROM role_contract_lineages l
                 JOIN role_contract_revisions r
                   ON r.role_contract_lineage_id = l.role_contract_lineage_id
                 JOIN role_contracts legacy
                   ON legacy.task_id = l.task_id AND legacy.role = l.role
                  AND legacy.revision = r.revision AND legacy.is_current = 1
                 WHERE l.task_id = 'T-VERDICT-NEWSCHEMA'
                   AND l.role = 'reviewer'
                   AND r.revision = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        (step_id, row.0, row.2, row.1, row.4, row.3)
    };

    register_agent_with_identity(
        &store,
        &peer,
        "agent-ns-reviewer",
        "agent-ns-reviewer-inst",
        "agent-ns-reviewer-sess",
        "reviewer",
    );
    let identity = lease_identity(
        "agent-ns-reviewer",
        "agent-ns-reviewer-sess",
        "claude-test",
        "reviewer",
    );
    let lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VERDICT-NEWSCHEMA",
                "role": "reviewer",
                "identity": identity,
            }),
        )
        .unwrap();
    let verdict_params = serde_json::json!({
        "task_id": "T-VERDICT-NEWSCHEMA",
        "step_id": step_id,
        "verdict_id": "V-NEWSCHEMA-1",
        "contract_id": "TC-VERDICT-NS",
        "contract_revision": 1,
        "contract_hash": "sha256:task-contract",
        "role_contract_id": role_contract_id,
        "role_contract_revision": role_contract_revision,
        "role_contract_hash": role_contract_hash,
        "phase": "blind_first_pass",
        "view_manifest_hash": "sha256:view",
        "snapshot_id": "snapshot-1",
        "clause_results": [{"clause_id": "C1", "decision": "pass"}],
        "findings": [],
        "overall": "pass",
        "attestation": "reviewed independently",
        "request_id": "verdict-new-schema-request-1",
        "identity": identity,
        "lease_token": lease["token"],
        "fencing_counter": lease["fencing_counter"],
    });
    let first = store
        .handle_verdict_submit(peer.clone(), &verdict_params)
        .unwrap();
    assert_eq!(first["verdict_id"], "V-NEWSCHEMA-1");
    assert_eq!(first["replayed"], false);

    // The governance projection also exposes the legacy reviewer contract
    // alias. It must resolve to the same canonical lineage/hash, rather than
    // being checked against a different legacy payload hash.
    let mut legacy_alias = verdict_params.clone();
    legacy_alias["verdict_id"] = Value::String("V-NEWSCHEMA-ALIAS".to_string());
    legacy_alias["request_id"] = Value::String("verdict-new-schema-alias".to_string());
    legacy_alias["role_contract_id"] = Value::String(legacy_role_contract_id);
    let alias = store
        .handle_verdict_submit(peer.clone(), &legacy_alias)
        .expect("legacy reviewer contract alias must resolve to canonical lineage");
    assert_eq!(alias["verdict_id"], "V-NEWSCHEMA-ALIAS");
    assert_eq!(alias["replayed"], false);

    let mut revision_id_params = verdict_params.clone();
    revision_id_params["verdict_id"] = Value::String("V-NEWSCHEMA-REVISION".to_string());
    revision_id_params["request_id"] = Value::String("verdict-new-schema-revision".to_string());
    revision_id_params["role_contract_id"] = Value::String(role_contract_revision_id);
    let revision = store
        .handle_verdict_submit(peer.clone(), &revision_id_params)
        .expect("role contract revision id must resolve to canonical lineage");
    assert_eq!(revision["verdict_id"], "V-NEWSCHEMA-REVISION");
    assert_eq!(revision["replayed"], false);

    let mut wrong_role_hash = verdict_params.clone();
    wrong_role_hash["request_id"] = Value::String("verdict-new-schema-request-2".to_string());
    wrong_role_hash["verdict_id"] = Value::String("V-NEWSCHEMA-2".to_string());
    wrong_role_hash["role_contract_hash"] = Value::String("sha256:wrong".to_string());
    let err = store
        .handle_verdict_submit(peer, &wrong_role_hash)
        .unwrap_err();
    assert_eq!(err.code, "E_ROLE_CONTRACT_HASH_MISMATCH");

    let conn = store.conn.lock().unwrap();
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_verdict_events WHERE task_id = 'T-VERDICT-NEWSCHEMA'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 3);
    let (task_contract_id, rc_lineage_id, rc_hash): (String, String, String) = conn
        .query_row(
            "SELECT contract_id, role_contract_lineage_id, role_contract_hash
                 FROM task_verdict_events WHERE verdict_id = 'V-NEWSCHEMA-1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(task_contract_id, "TC-VERDICT-NS");
    assert_eq!(rc_lineage_id, role_contract_id);
    assert_eq!(rc_hash, role_contract_hash);
}

// ============================================
// V1 workspace authority fail-closed 契约测试（E_TASK_WORKSPACE_UNBOUND /
// E_WORKSPACE_AUTHORITY_MISMATCH / E_IDENTITY_NOT_WIRED）
// ============================================

// 只读 Task Contract 正文：task.contract_body.get 返回 envelope_payload 解析后的正文。
// 缺省取最新 revision，指定 revision 返回对应版本；不存在的 revision 与非法 revision
// fail-closed；响应不含 lease token。
#[test]
fn test_contract_body_get_returns_envelope_by_revision() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    seed_task_binding(&store, "T-CB-BODY");
    {
        let conn = store.conn.lock().unwrap();
        for (revision, text) in [(1_i64, "r1-objective"), (2_i64, "r2-objective")] {
            let envelope = serde_json::json!({
                "contract_id": "TC-T-CB-BODY",
                "revision": revision,
                "objective": {"text": text},
            })
            .to_string();
            conn.execute(
                "INSERT INTO task_contract_revisions
                 (contract_id, revision, contract_hash, profile, task_id, workspace_id,
                  envelope_payload, created_at, created_by)
                 VALUES ('TC-T-CB-BODY', ?1, ?2, 'review', 'T-CB-BODY', 1, ?3, 1.0, 'test')",
                params![revision, format!("sha256:{text}"), envelope],
            )
            .unwrap();
        }
    }

    // 缺省 revision：取最新 r2
    let latest = store
        .handle_task_contract_body_get(
            peer.clone(),
            &serde_json::json!({"task_id": "T-CB-BODY"}),
        )
        .unwrap();
    assert_eq!(latest["task_id"], "T-CB-BODY");
    assert_eq!(latest["contract_id"], "TC-T-CB-BODY");
    assert_eq!(latest["revision"], 2);
    assert_eq!(latest["contract_hash"], "sha256:r2-objective");
    assert_eq!(latest["envelope"]["objective"]["text"], "r2-objective");
    assert!(latest.get("lease_token").is_none());

    // 指定 revision=1：返回 r1 正文
    let r1 = store
        .handle_task_contract_body_get(
            peer.clone(),
            &serde_json::json!({"task_id": "T-CB-BODY", "revision": 1}),
        )
        .unwrap();
    assert_eq!(r1["revision"], 1);
    assert_eq!(r1["envelope"]["objective"]["text"], "r1-objective");

    // 不存在的 revision：fail-closed
    let missing = store
        .handle_task_contract_body_get(
            peer.clone(),
            &serde_json::json!({"task_id": "T-CB-BODY", "revision": 9}),
        )
        .unwrap_err();
    assert_eq!(missing.code, "task_contract_not_found");

    // 非法 revision（0）：invalid_params
    let invalid = store
        .handle_task_contract_body_get(
            peer,
            &serde_json::json!({"task_id": "T-CB-BODY", "revision": 0}),
        )
        .unwrap_err();
    assert_eq!(invalid.code, "invalid_params");
}

// ===== identity-policy-slot-parity：显式 bootstrap 数组槽位 envelope =====

#[test]
fn test_contract_bootstrap_array_slot_envelope_resolves_declared_policy_state() {
    // 数组槽位（identity_policies 恰 1 元素）显式 bootstrap：落库后 claim 侧
    // policy state 为 Declared（修复前 read None → Unresolved → claim fail-closed）；
    // 0/≥2 元素数组在 bootstrap 门禁臂 parse 段 fail-closed 拒绝。
    fn seed_bootstrap_task(store: &TaskCollabStore, task_id: &str) -> serde_json::Value {
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(store);
        seed_task_binding(store, task_id);
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO task_steps (id, task_id, step_index, action, target_file, \
                 target_symbol, check_items, status, result, created_at, completed_at) \
                 VALUES (?1, ?2, 0, 'audit', 'a.rs', '', '', 'pending', '', 0, NULL)",
                params![format!("{}-s1", task_id), task_id],
            )
            .unwrap();
            for role in ["executor", "reviewer", "adjudicator"] {
                conn.execute(
                    "INSERT INTO role_contracts
                     (contract_id, task_id, step_id, role, skill_id, skill_version,
                      prompt_template_id, prompt_hash, allowed_paths, forbidden_paths,
                      commands, acceptance_checks, required_evidence, handoff_to,
                      independence, revision, is_current, created_at, created_by)
                     VALUES (?1, ?2, '', ?3, '', '', '', '', '', '', '', '', '', '', '{}', 1, 1, 0, 'test')",
                    params![format!("RC-{task_id}-{role}"), task_id, role],
                )
                .unwrap();
            }
        }
        register_agent_with_identity(
            store,
            &peer,
            &format!("{task_id}-rev"),
            "g-arr-r-inst",
            "g-arr-r-sess",
            "reviewer",
        );
        register_agent_with_identity(
            store,
            &peer,
            &format!("{task_id}-adj"),
            "g-arr-a-inst",
            "g-arr-a-sess",
            "adjudicator",
        );
        store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": task_id, "role": "reviewer",
                    "identity": {"agent_id": format!("{task_id}-rev"), "agent_instance_id": "g-arr-r-inst",
                                 "client_id": "t", "provider": "t", "model_id": "m",
                                 "session_id": "g-arr-r-sess", "role": "reviewer"},
                }),
            )
            .unwrap()
    }
    let boot_request = |request_id: &str,
                        task_id: &str,
                        envelope: serde_json::Value,
                        lease: &serde_json::Value|
     -> serde_json::Value {
        serde_json::json!({
            "task_id": task_id,
            "envelope": envelope,
            "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "request_id": request_id,
            "evidence_path": "ev/path", "evidence_hash": "ev-hash",
            "lease_token": lease["token"], "fencing_counter": lease["fencing_counter"],
            "identity": {"agent_id": format!("{task_id}-adj"), "agent_instance_id": "g-arr-a-inst",
                         "client_id": "t", "provider": "t", "model_id": "m",
                         "session_id": "g-arr-a-sess", "role": "adjudicator"},
        })
    };
    let base_envelope = |task_id: &str, slot: serde_json::Value| -> serde_json::Value {
        let mut envelope = serde_json::json!({
            "contract_id": format!("c-{task_id}"), "revision": 1, "profile": "code_change",
            "objective": "array slot bootstrap", "source_provenance": "parity-g",
            "interfaces": ["cli"], "allowed_edit_scope": ["src/"],
            "acceptance_clauses": ["tests pass"], "risks": ["low"],
            "rollback": ["revert"], "dependencies": ["none"],
        });
        if !slot.is_null() {
            envelope
                .as_object_mut()
                .unwrap()
                .insert("identity_policies".to_string(), slot);
        }
        envelope
    };

    // 正向：单元素数组槽位 bootstrap → 落库 + policy state Declared。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let lease = seed_bootstrap_task(&store, "T-G2-ARRAY-OK");
    store
        .handle_task_contract_bootstrap(
            peer.clone(),
            &boot_request(
                "g-arr-boot-ok",
                "T-G2-ARRAY-OK",
                base_envelope("T-G2-ARRAY-OK", serde_json::json!(["legacy_identity_v1"])),
                &lease,
            ),
        )
        .unwrap();
    {
        let conn = store.conn.lock().unwrap();
        assert_eq!(
            get_current_task_contract_policy_state(&conn, "T-G2-ARRAY-OK").unwrap(),
            TaskContractPolicyState::Declared("legacy_identity_v1".to_string()),
            "数组槽位 bootstrap 落库后 policy state 必须 Declared"
        );
    }

    // 负向：0 元素 / 2 元素数组 bootstrap → parse 臂 fail-closed。
    let (_dir2, db_path2) = temp_db();
    let store2 = TaskCollabStore::new(&db_path2)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let lease2 = seed_bootstrap_task(&store2, "T-G2-ARRAY-BAD");
    for (request_id, slot) in [
        ("g-arr-boot-zero", serde_json::json!([])),
        (
            "g-arr-boot-two",
            serde_json::json!(["legacy_identity_v1", "role_worker_v1"]),
        ),
    ] {
        let err = store2
            .handle_task_contract_bootstrap(
                peer.clone(),
                &boot_request(
                    request_id,
                    "T-G2-ARRAY-BAD",
                    base_envelope("T-G2-ARRAY-BAD", slot),
                    &lease2,
                ),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_TASK_IDENTITY_POLICY_REQUIRED");
        let conn = store2.conn.lock().unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_contract_revisions WHERE task_id = 'T-G2-ARRAY-BAD'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        drop(conn);
        assert_eq!(count, 0, "非法数组 bootstrap 拒绝后 revision 链零污染");
    }
}
