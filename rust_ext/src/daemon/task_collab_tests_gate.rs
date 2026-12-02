//! v62 SOP 节点模型测试：人工关口裁决、打回重跑、失败重试（设计 §7）。
//!
//! 覆盖：claim 领取即暂停（waiting_approval + 任务 waiting + expect 返回）、
//! gate_approve/gate_reject 状态机与乐观锁、retry_from 上游校验与重置、
//! report 失败重试增强（retry_strategy 命中不插 fix_defect）、负测试
//! （E_NOT_MANUAL_GATE / E_GATE_STATE_MISMATCH / E_REWORK_LIMIT /
//! E_REJECT_TARGET_REQUIRED / E_UPSTREAM_NOT_DONE / E_ROLE_MISMATCH）。

use super::*;
use super::support::*;

fn gate_identity(role: &str) -> serde_json::Value {
    serde_json::json!({
        "agent_id": "gate-agent",
        "agent_instance_id": "gate-inst",
        "session_id": "gate-session",
        "model_id": "gate-model",
        "role": role,
    })
}

/// 播种任务 + 步骤序列（v62 列齐全），并绑定 workspace authority。
fn seed_gate_task(store: &TaskCollabStore, task_id: &str, steps: &[serde_json::Value]) {
    let ts = 1_700_000_000.0_f64;
    let conn = store.conn.lock().unwrap();
    // workspace 行是 task_workspace_bindings / workspace_authority_captures 的 FK 前置
    conn.execute(
        "INSERT OR IGNORE INTO workspaces (id, name, root_path, created_at, is_active) VALUES (1, 'test-ws', '/tmp/test-ws', ?1, 1)",
        params![ts],
    )
    .unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO tasks (id, title, description, creator, status, created_at, updated_at, parent_id)
         VALUES (?1, 'gate task', '', 'test', 'open', ?2, ?2, '')",
        params![task_id, ts],
    )
    .unwrap();
    for (idx, step) in steps.iter().enumerate() {
        conn.execute(
            "INSERT INTO task_steps (id, task_id, step_index, action, target_file, target_symbol,
                check_items, status, result, created_at, completed_at,
                node_type, gate_prompt, sub_task_id, reject_to_step_id, max_reworks, max_attempts, retry_strategy)
             VALUES (?1, ?2, ?3, ?4, '', '', '', ?5, '', ?6, NULL, ?7, ?8, '', ?9, ?10, ?11, ?12)",
            params![
                step["id"].as_str().unwrap(),
                task_id,
                idx as i64,
                step["action"].as_str().unwrap_or("implement"),
                step["status"].as_str().unwrap_or("pending"),
                ts,
                step["node_type"].as_str().unwrap_or("agent"),
                step["gate_prompt"].as_str().unwrap_or(""),
                step["reject_to_step_id"].as_str().unwrap_or(""),
                step["max_reworks"].as_i64().unwrap_or(0),
                step["max_attempts"].as_i64().unwrap_or(1),
                step["retry_strategy"].as_str().unwrap_or(""),
            ],
        )
        .unwrap();
    }
    drop(conn);
    seed_task_binding(store, task_id);
}

fn task_status(store: &TaskCollabStore, task_id: &str) -> String {
    let conn = store.conn.lock().unwrap();
    conn.query_row(
        "SELECT status FROM tasks WHERE id = ?1",
        params![task_id],
        |r| r.get(0),
    )
    .unwrap()
}

fn step_row(store: &TaskCollabStore, step_id: &str) -> (String, i64, i64, String, String) {
    let conn = store.conn.lock().unwrap();
    conn.query_row(
        "SELECT status, COALESCE(attempt, 0), COALESCE(rework_count, 0),
                COALESCE(feedback, ''), COALESCE(gate_result, '')
         FROM task_steps WHERE id = ?1",
        params![step_id],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        },
    )
    .unwrap()
}

fn event_count(store: &TaskCollabStore, task_id: &str, reason_code: &str) -> i64 {
    let conn = store.conn.lock().unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND reason_code = ?2",
        params![task_id, reason_code],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn v62_claim_manual_gate_pauses_task_and_returns_expect() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-GATE-CLAIM-1",
        &[
            serde_json::json!({"id": "g1", "action": "human_approve", "node_type": "manual_gate", "gate_prompt": "请确认发布范围"}),
            serde_json::json!({"id": "n1", "action": "implement"}),
        ],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_claim(
            peer,
            &serde_json::json!({"task_id": "T-GATE-CLAIM-1", "agent_session_id": "gate-session"}),
        )
        .unwrap();
    // 步骤领取即暂停：waiting_approval + gate 详情 + 乐观锁期望值（设计 §4.1）
    assert_eq!(res["step_id"], "g1");
    assert_eq!(res["step_status"], "waiting_approval");
    assert_eq!(res["node_type"], "manual_gate");
    assert_eq!(res["gate_prompt"], "请确认发布范围");
    assert_eq!(res["expect"]["step_id"], "g1");
    assert_eq!(res["expect"]["status"], "waiting_approval");
    assert_eq!(res["expect"]["attempt"], 0);
    assert_eq!(res["expect"]["rework_count"], 0);
    // 任务落 waiting（设计 §3.2）
    assert_eq!(task_status(&store, "T-GATE-CLAIM-1"), "waiting");
    // claim 事件 to_status 记录 waiting
    let conn = store.conn.lock().unwrap();
    let to_status: String = conn
        .query_row(
            "SELECT to_status FROM task_events WHERE task_id = ?1 AND reason_code = 'claimed'
             ORDER BY monotonic_seq DESC LIMIT 1",
            params!["T-GATE-CLAIM-1"],
            |r| r.get(0),
        )
        .unwrap();
    drop(conn);
    assert_eq!(to_status, "waiting");
}

#[test]
fn v62_claim_waiting_task_continues_without_status_change() {
    // 关口等待期间再次 claim：与 Python 兼容语义一致——领取后续 pending 步骤，
    // 任务保持 waiting（waiting → in_progress 仅经 gate_approve，设计 §3.2）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-GATE-CLAIM-2",
        &[
            serde_json::json!({"id": "g1", "action": "human_approve", "node_type": "manual_gate", "gate_prompt": "确认"}),
            serde_json::json!({"id": "n1", "action": "implement"}),
        ],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    store
        .handle_task_claim(
            peer.clone(),
            &serde_json::json!({"task_id": "T-GATE-CLAIM-2", "agent_session_id": "gate-session"}),
        )
        .unwrap();
    assert_eq!(task_status(&store, "T-GATE-CLAIM-2"), "waiting");
    let res = store
        .handle_task_claim(
            peer,
            &serde_json::json!({"task_id": "T-GATE-CLAIM-2", "agent_session_id": "gate-session"}),
        )
        .unwrap();
    assert_eq!(res["step_id"], "n1");
    assert_eq!(res["step_status"], "in_progress");
    // 任务状态未被普通 claim 推回 in_progress
    assert_eq!(task_status(&store, "T-GATE-CLAIM-2"), "waiting");
}

#[test]
fn v62_gate_approve_happy_path_marks_done_and_reopens_task() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-GATE-APPROVE-1",
        &[
            serde_json::json!({"id": "g1", "action": "human_approve", "node_type": "manual_gate", "gate_prompt": "确认", "status": "waiting_approval"}),
            serde_json::json!({"id": "n1", "action": "implement"}),
        ],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_gate_approve(
            peer,
            &serde_json::json!({
                "task_id": "T-GATE-APPROVE-1",
                "step_id": "g1",
                "note": "approved by owner",
                "snapshot_id": "snap-gate-1",
                "identity": gate_identity("executor"),
                "expect": {"status": "waiting_approval", "attempt": 0, "rework_count": 0},
            }),
        )
        .unwrap();
    assert_eq!(res["step_status"], "done");
    assert_eq!(res["task_status"], "in_progress");
    assert_eq!(res["gate_result"]["decision"], "approve");
    assert_eq!(res["gate_result"]["reason"], "approved by owner");
    assert_eq!(res["gate_result"]["snapshot_id"], "snap-gate-1");
    let (status, attempt, rework, _feedback, gate_result) = step_row(&store, "g1");
    assert_eq!(status, "done");
    assert_eq!(attempt, 0);
    assert_eq!(rework, 0);
    assert!(gate_result.contains("\"decision\":\"approve\""));
    assert_eq!(task_status(&store, "T-GATE-APPROVE-1"), "in_progress");
    // 留痕：gate.approved 事件（evidence_hash 取 snapshot_id）+ gate_decision 行 + identity
    assert_eq!(event_count(&store, "T-GATE-APPROVE-1", "gate.approved"), 1);
    let conn = store.conn.lock().unwrap();
    let evidence_hash: String = conn
        .query_row(
            "SELECT COALESCE(evidence_hash, '') FROM task_events
             WHERE task_id = ?1 AND reason_code = 'gate.approved' LIMIT 1",
            params!["T-GATE-APPROVE-1"],
            |r| r.get(0),
        )
        .unwrap();
    let gate_decision: String = conn
        .query_row(
            "SELECT decision FROM task_gate_decisions WHERE task_id = ?1 AND step_id = 'g1'",
            params!["T-GATE-APPROVE-1"],
            |r| r.get(0),
        )
        .unwrap();
    let identity_rows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM action_identities WHERE task_id = ?1 AND action_type = 'gate_decision'",
            params!["T-GATE-APPROVE-1"],
            |r| r.get(0),
        )
        .unwrap();
    drop(conn);
    assert_eq!(evidence_hash, "snap-gate-1");
    assert_eq!(gate_decision, "pass");
    assert_eq!(identity_rows, 1);
}

#[test]
fn v62_gate_reject_resets_scope_and_marks_rework() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-GATE-REJECT-1",
        &[
            serde_json::json!({"id": "s0", "action": "implement", "status": "done"}),
            serde_json::json!({"id": "g1", "action": "human_approve", "node_type": "manual_gate", "status": "waiting_approval", "reject_to_step_id": "s0"}),
            serde_json::json!({"id": "s2", "action": "implement"}),
            serde_json::json!({"id": "s3", "action": "implement"}),
        ],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_gate_reject(
            peer,
            &serde_json::json!({
                "task_id": "T-GATE-REJECT-1",
                "step_id": "g1",
                "target_step_id": "g1",
                "reason": "scope wrong",
                "identity": gate_identity("reviewer"),
            }),
        )
        .unwrap();
    assert_eq!(res["target_step_id"], "g1");
    assert_eq!(res["step_status"], "pending");
    assert_eq!(res["task_status"], "in_progress");
    // 重置范围 = 目标及其后同任务非终态步骤（g1/s2/s3 → pending）
    let reset_ids: Vec<String> = res["reset_step_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(reset_ids, vec!["g1", "s2", "s3"]);
    // 目标 rework_count++、feedback=reason（留痕）
    let (status, _attempt, rework, feedback, _gate) = step_row(&store, "g1");
    assert_eq!(status, "pending");
    assert_eq!(rework, 1);
    assert_eq!(feedback, "scope wrong");
    // 终态 s0 不受影响
    let (s0_status, _, _, _, _) = step_row(&store, "s0");
    assert_eq!(s0_status, "done");
    assert_eq!(task_status(&store, "T-GATE-REJECT-1"), "in_progress");
    assert_eq!(event_count(&store, "T-GATE-REJECT-1", "gate.rejected"), 1);
    let conn = store.conn.lock().unwrap();
    let gate_decision: String = conn
        .query_row(
            "SELECT decision FROM task_gate_decisions WHERE task_id = ?1 AND step_id = 'g1'",
            params!["T-GATE-REJECT-1"],
            |r| r.get(0),
        )
        .unwrap();
    drop(conn);
    assert_eq!(gate_decision, "block");
}

#[test]
fn v62_gate_reject_defaults_target_from_reject_to_step_id() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-GATE-REJECT-2",
        &[
            serde_json::json!({"id": "s0", "action": "implement", "status": "done"}),
            serde_json::json!({"id": "g1", "action": "human_approve", "node_type": "manual_gate", "status": "waiting_approval", "reject_to_step_id": "s0"}),
        ],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_gate_reject(
            peer,
            &serde_json::json!({
                "task_id": "T-GATE-REJECT-2",
                "step_id": "g1",
                "reason": "redo from s0",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap();
    // 缺省 target 取步骤 reject_to_step_id
    assert_eq!(res["target_step_id"], "s0");
    // 目标 s0 终态不重置，但 rework_count++ 无条件生效
    let (s0_status, _, s0_rework, s0_feedback, _) = step_row(&store, "s0");
    assert_eq!(s0_status, "done");
    assert_eq!(s0_rework, 1);
    assert_eq!(s0_feedback, "redo from s0");
}

#[test]
fn v62_gate_reject_rework_limit_rejected() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-GATE-REJECT-3",
        &[
            serde_json::json!({"id": "s0", "action": "implement", "status": "done"}),
            serde_json::json!({"id": "g1", "action": "human_approve", "node_type": "manual_gate", "status": "waiting_approval", "reject_to_step_id": "s0", "max_reworks": 1}),
        ],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    // 第一次打回：目标 s0 rework_count 0→1，放行
    let res = store
        .handle_task_gate_reject(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-GATE-REJECT-3",
                "step_id": "g1",
                "reason": "first rework",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap();
    assert_eq!(res["target_rework_count"], 1);
    // 关口重新进入 waiting_approval 后第二次打回：限流生效（目标计数 1+1 > max_reworks=1）
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE task_steps SET status = 'waiting_approval' WHERE id = 'g1'",
            [],
        )
        .unwrap();
    }
    let err = store
        .handle_task_gate_reject(
            peer,
            &serde_json::json!({
                "task_id": "T-GATE-REJECT-3",
                "step_id": "g1",
                "reason": "again",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_REWORK_LIMIT");
}

#[test]
fn v62_gate_reject_requires_target() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-GATE-REJECT-4",
        &[serde_json::json!({"id": "g1", "action": "human_approve", "node_type": "manual_gate", "status": "waiting_approval"})],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_gate_reject(
            peer,
            &serde_json::json!({
                "task_id": "T-GATE-REJECT-4",
                "step_id": "g1",
                "reason": "no target",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_REJECT_TARGET_REQUIRED");
}

#[test]
fn v62_gate_approve_rejects_non_manual_gate() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-GATE-NEG-1",
        &[serde_json::json!({"id": "n1", "action": "implement", "status": "waiting_approval"})],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_gate_approve(
            peer,
            &serde_json::json!({
                "task_id": "T-GATE-NEG-1",
                "step_id": "n1",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_NOT_MANUAL_GATE");
}

#[test]
fn v62_gate_approve_rejects_wrong_state_and_expect_mismatch() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-GATE-NEG-2",
        &[
            serde_json::json!({"id": "g1", "action": "human_approve", "node_type": "manual_gate"}),
            serde_json::json!({"id": "g2", "action": "human_approve", "node_type": "manual_gate", "status": "waiting_approval"}),
        ],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    // 非 waiting_approval 状态拒绝
    let err = store
        .handle_task_gate_approve(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-GATE-NEG-2",
                "step_id": "g1",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_GATE_STATE_MISMATCH");
    // expect 乐观锁不匹配拒绝
    let err = store
        .handle_task_gate_approve(
            peer,
            &serde_json::json!({
                "task_id": "T-GATE-NEG-2",
                "step_id": "g2",
                "expect": {"attempt": 5},
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_GATE_STATE_MISMATCH");
}

#[test]
fn v62_retry_from_requires_executor_identity() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-RETRY-NEG-1",
        &[serde_json::json!({"id": "s0", "action": "implement", "status": "done"})],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    // 无 identity 拒绝
    let err = store
        .handle_task_retry_from(
            peer.clone(),
            &serde_json::json!({"task_id": "T-RETRY-NEG-1", "step_id": "s0"}),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_IDENTITY_REQUIRED");
    // 非 executor 角色拒绝
    let err = store
        .handle_task_retry_from(
            peer,
            &serde_json::json!({
                "task_id": "T-RETRY-NEG-1",
                "step_id": "s0",
                "identity": gate_identity("reviewer"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_ROLE_MISMATCH");
}

#[test]
fn v62_retry_from_rejects_unfinished_upstream() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-RETRY-NEG-2",
        &[
            serde_json::json!({"id": "s0", "action": "implement", "status": "in_progress"}),
            serde_json::json!({"id": "s1", "action": "implement", "status": "done"}),
        ],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_retry_from(
            peer,
            &serde_json::json!({
                "task_id": "T-RETRY-NEG-2",
                "step_id": "s1",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_UPSTREAM_NOT_DONE");
}

#[test]
fn v62_retry_from_resets_scope_and_increments_attempt() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-RETRY-1",
        &[
            serde_json::json!({"id": "s0", "action": "implement", "status": "done"}),
            serde_json::json!({"id": "s1", "action": "implement", "status": "done"}),
            serde_json::json!({"id": "s3", "action": "implement", "status": "pending"}),
        ],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_retry_from(
            peer,
            &serde_json::json!({
                "task_id": "T-RETRY-1",
                "step_id": "s1",
                "reason": "regression found",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap();
    assert_eq!(res["step_status"], "pending");
    assert_eq!(res["task_status"], "in_progress");
    assert_eq!(res["attempt"], 1);
    // 终态目标 s1 也重置 pending + attempt++；其后非终态 s3 重置
    let reset_ids: Vec<String> = res["reset_step_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(reset_ids, vec!["s1", "s3"]);
    let (s1_status, s1_attempt, _, _, _) = step_row(&store, "s1");
    assert_eq!(s1_status, "pending");
    assert_eq!(s1_attempt, 1);
    // 上游 s0 保持 done
    let (s0_status, _, _, _, _) = step_row(&store, "s0");
    assert_eq!(s0_status, "done");
    assert_eq!(event_count(&store, "T-RETRY-1", "step.retried"), 1);
}

#[test]
fn v62_retry_from_reopens_review_task() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-RETRY-2",
        &[serde_json::json!({"id": "s0", "action": "implement", "status": "done"})],
    );
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'review' WHERE id = 'T-RETRY-2'",
            [],
        )
        .unwrap();
    }
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_retry_from(
            peer,
            &serde_json::json!({
                "task_id": "T-RETRY-2",
                "step_id": "s0",
                "reason": "reopen after review",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap();
    assert_eq!(res["task_status"], "in_progress");
    assert_eq!(task_status(&store, "T-RETRY-2"), "in_progress");
}

#[test]
fn v62_report_failure_with_retry_strategy_schedules_retry() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_gate_task(
        &store,
        "T-RETRY-REPORT-1",
        &[serde_json::json!({"id": "s0", "action": "implement", "status": "in_progress",
            "retry_strategy": "fixed_backoff", "max_attempts": 3})],
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_report(
            peer,
            &serde_json::json!({
                "task_id": "T-RETRY-REPORT-1",
                "step_id": "s0",
                "result": "transient failure",
                "success": false,
                "changes": [],
                "snapshot_id": "snap-retry-1",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap();
    // v62：retry_strategy 命中 → 步骤自身 pending + attempt++，不插 fix_defect
    let (status, attempt, _rework, _feedback, _gate) = step_row(&store, "s0");
    assert_eq!(status, "pending");
    assert_eq!(attempt, 1);
    let conn = store.conn.lock().unwrap();
    let fix_defect_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1 AND action = 'fix_defect'",
            params!["T-RETRY-REPORT-1"],
            |r| r.get(0),
        )
        .unwrap();
    let completed_at: Option<f64> = conn
        .query_row(
            "SELECT completed_at FROM task_steps WHERE id = 's0'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    drop(conn);
    assert_eq!(fix_defect_count, 0);
    assert_eq!(completed_at, None);
    assert_eq!(res["status"], "in_progress");
    assert_eq!(event_count(&store, "T-RETRY-REPORT-1", "step.retry_scheduled"), 1);
}

#[test]
fn v62_report_failure_without_retry_strategy_keeps_fix_defect_fallback() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    register_agent_with_identity(
        &store,
        &peer,
        "gate-agent",
        "gate-inst",
        "gate-session",
        "executor",
    );
    // fix_defect 兜底会创建 remediation binding，要求任务绑定 Executor Role Contract
    store
        .handle_task_create(
            peer,
            &serde_json::json!({"workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-RETRY-REPORT-2", "title": "report fallback",
                "steps": [{"action": "implement"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": p0l_governance_roles(),
            }),
        )
        .unwrap();
    let step_id: String = {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT id FROM task_steps WHERE task_id = 'T-RETRY-REPORT-2' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE task_steps SET status = 'in_progress' WHERE id = ?1",
            params![step_id],
        )
        .unwrap();
    }
    store
        .handle_task_report(
            peer,
            &serde_json::json!({
                "task_id": "T-RETRY-REPORT-2",
                "step_id": step_id,
                "result": "hard failure",
                "success": false,
                "changes": [],
                "snapshot_id": "snap-retry-2",
                "identity": gate_identity("executor"),
            }),
        )
        .unwrap();
    // 无 retry_strategy：维持现状（插 fix_defect 兜底）
    let (status, attempt, _, _, _) = step_row(&store, &step_id);
    assert_eq!(status, "failed");
    assert_eq!(attempt, 0);
    let conn = store.conn.lock().unwrap();
    let fix_defect_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1 AND action = 'fix_defect'",
            params!["T-RETRY-REPORT-2"],
            |r| r.get(0),
        )
        .unwrap();
    drop(conn);
    assert_eq!(fix_defect_count, 1);
}

#[test]
fn v62_task_create_node_type_validation_and_persistence() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_workspace(&store);
    // 非法 node_type 入口拒绝
    let err = store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),
                "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-GATE-CREATE-1", "title": "bad node",
                "steps": [{"action": "x", "node_type": "bogus"}],
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "invalid_params");
    // 合法 manual_gate 步骤落 v62 列
    store
        .handle_task_create(
            peer,
            &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),
                "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "task_id": "T-GATE-CREATE-2", "title": "gate task",
                "steps": [
                    {"action": "human_approve", "node_type": "manual_gate", "gate_prompt": "确认发布", "max_reworks": 2, "max_attempts": 4, "retry_strategy": "fixed_backoff"},
                    {"action": "implement"}
                ],
            }),
        )
        .unwrap();
    let conn = store.conn.lock().unwrap();
    let row: (String, String, i64, i64, String) = conn
        .query_row(
            "SELECT COALESCE(node_type, ''), COALESCE(gate_prompt, ''),
                    COALESCE(max_reworks, 0), COALESCE(max_attempts, 1), COALESCE(retry_strategy, '')
             FROM task_steps WHERE task_id = 'T-GATE-CREATE-2' AND step_index = 0",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .unwrap();
    let default_node: String = conn
        .query_row(
            "SELECT COALESCE(node_type, '') FROM task_steps WHERE task_id = 'T-GATE-CREATE-2' AND step_index = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    drop(conn);
    assert_eq!(row.0, "manual_gate");
    assert_eq!(row.1, "确认发布");
    assert_eq!(row.2, 2);
    assert_eq!(row.3, 4);
    assert_eq!(row.4, "fixed_backoff");
    // 旧行默认 agent（向后兼容）
    assert_eq!(default_node, "agent");
}
