//! task_collab S4 verdict 门禁测试（T-1790563271814-14566fa4）。
//! 「独立复审 = 关闭门禁」：review 态 apply/close 必须有 pass verdict 入账或显式豁免。

use super::*;
use super::support::*;

#[test]
fn test_task_apply_from_review_requires_verdict_or_waiver() {
    // 无 verdict 无豁免 → E_VERDICT_REQUIRED fail-closed（状态不变、无事件）；
    // 空 reason 豁免视同未豁免；显式豁免 → 放行且事件落账、响应带 verdict_waived。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG", "", "review", true);
    seed_reviewer_lease(&store, "T-VG", "tok-vg", 1, "agent-r", "sess-r", "model-r");

    // 1) 无 verdict 无豁免 → 拒绝
    let err = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({"task_id": "T-VG", "lease_token": "tok-vg", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_VERDICT_REQUIRED");
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-VG'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "review", "拒绝后状态不得变化");
        let waiver_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events \
                 WHERE task_id = 'T-VG' AND reason_code = 'verdict_waiver'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(waiver_events, 0, "拒绝路径不得写豁免事件");
    }

    // 2) 空 reason 的豁免视同未豁免（不得静默放行）
    let err = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG", "lease_token": "tok-vg", "fencing_counter": 1,
                "verdict_waiver": {"reason": "   "},
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_VERDICT_REQUIRED");

    // 3) 显式豁免 → 放行 + 事件落账 + 响应标记
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG", "lease_token": "tok-vg", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: waiver audit path"},
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    assert_eq!(res["verdict_waived"], true);
    {
        let conn = store.conn.lock().unwrap();
        let waiver_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events \
                 WHERE task_id = 'T-VG' AND reason_code = 'verdict_waiver' \
                   AND reason LIKE '%waiver audit path%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(waiver_events, 1, "豁免必须写入可审计事件");
    }
}

#[test]
fn test_task_apply_with_pass_verdict_skips_gate() {
    // 存在 overall='pass' verdict 入账 → 无需豁免直接放行（正常 A′ 环路径）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-PASS", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-PASS", "tok-vgp", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_verdict_events
             (verdict_id, task_id, contract_id, contract_revision, contract_hash,
              phase, reviewer_identity, clause_results, findings, overall, attestation, submitted_at)
             VALUES ('V-VG-PASS', 'T-VG-PASS', 'TC-VG', 1, 'sha256:tc',
                     'blind_first_pass', '{}', '[]', '[]', 'pass', 'attested', 1700000000.0)",
            [],
        )
        .unwrap();
    }

    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-PASS", "lease_token": "tok-vgp", "fencing_counter": 1}),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    assert!(
        res.get("verdict_waived").is_none(),
        "verdict 入账路径不得带豁免标记"
    );
}

#[test]
fn test_task_close_from_review_requires_verdict_or_waiver() {
    // review 态直接 close（绕过 apply）同样被 S4 门禁拦截；block verdict 不放行。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-C", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-C", "tok-vgc", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        // block verdict 不构成「独立复审通过」
        conn.execute(
            "INSERT INTO task_verdict_events
             (verdict_id, task_id, contract_id, contract_revision, contract_hash,
              phase, reviewer_identity, clause_results, findings, overall, attestation, submitted_at)
             VALUES ('V-VG-C-BLOCK', 'T-VG-C', 'TC-VG-C', 1, 'sha256:tc',
                     'blind_first_pass', '{}', '[]', '[]', 'block', 'attested', 1700000000.0)",
            [],
        )
        .unwrap();
    }

    let err = store
        .handle_task_close(
            peer.clone(),
            &serde_json::json!({"task_id": "T-VG-C", "lease_token": "tok-vgc", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_VERDICT_REQUIRED", "block verdict 不得放行 close");

    // 显式豁免后才允许 review -> closed 跳变
    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-C", "lease_token": "tok-vgc", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: review direct close waiver"},
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "closed");
    assert_eq!(res["verdict_waived"], true);
}

#[test]
fn test_task_close_from_applied_skips_verdict_gate() {
    // applied -> closed 已在 apply 阶段把过关，close 不重复拦截（既有主路径回归）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-APP", "", "applied", true);
    seed_reviewer_lease(&store, "T-VG-APP", "tok-vga", 1, "agent-r", "sess-r", "model-r");

    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({"task_id": "T-VG-APP", "lease_token": "tok-vga", "fencing_counter": 1}),
        )
        .unwrap();
    assert_eq!(res["status"], "closed");
    assert!(res.get("verdict_waived").is_none());
}

// ---------------------------------------------------------------------------
// T-1797332943376-110eb96c（REQ15-P1-VG）：已消费旧 PASS 不得放行 review 态
// apply / 直接 close。
//
// 事件链同型（与 next_action_test.rs REQ-15 fixture 同一形状）：
//   旧 PASS → adjudicator_returned（裁决退回）→ fix_defect（done，metadata 以
//   source_outcome=adjudicator_returned + source_verdict_id 绑定来源 verdict）→
//   reported → handoff_structured（executor_ready_for_review 回 reviewer）→
//   尚无新 PASS。此时 apply/close 必须返回 E_VERDICT_REQUIRED；基线（未修复）
//   上同型用例应证明旧 PASS 可被错误接受（预期红样本）。
// ---------------------------------------------------------------------------

/// 入账一条 verdict（与既有门禁测试同形状；overall = pass/block）。
fn insert_gate_verdict(conn: &Connection, verdict_id: &str, task_id: &str, overall: &str) {
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, \
          phase, reviewer_identity, clause_results, findings, overall, attestation, submitted_at) \
         VALUES (?1, ?2, ?3, 1, 'sha256:tc', \
                 'blind_first_pass', '{}', '[]', '[]', ?4, 'attested', 1700000000.0)",
        params![verdict_id, task_id, format!("TC-{task_id}"), overall],
    )
    .unwrap();
}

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
        params![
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
        params![task_id, seq, ts, request_id, step_id],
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
        params![task_id, envelope.to_string(), seq, ts],
    )
    .unwrap();
}

/// 完整 adjudicator_returned 整改闭环：done 的 fix_defect step（metadata 以
/// source_outcome=adjudicator_returned 绑定来源 verdict）+ 'reported' 事件 +
/// 'handoff_structured' 事件（executor_ready_for_review 回 reviewer）。
/// 与 next_action_test.rs 的 REQ-15 fixture 同型，任务/verdict 全参数化。
fn insert_completed_adjudicator_returned_chain(
    conn: &Connection,
    task_id: &str,
    verdict_id: &str,
    step_id: &str,
    step_index: i64,
) {
    insert_remediation_step(
        conn,
        task_id,
        step_id,
        step_index,
        "done",
        serde_json::json!({
            "remediation_of_step_id": "0",
            "source_outcome": "adjudicator_returned",
            "source_verdict_id": verdict_id,
            "source_findings": [],
            "source_handoff_event_id": format!("he-{step_id}"),
            "source_handoff_request_id": format!("req-return-{step_id}"),
        }),
    );
    insert_reported_event(conn, task_id, step_id, &format!("report-{step_id}"), 20.0, 20);
    insert_handoff_event(
        conn,
        task_id,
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

/// 断言任务停留在 review 态、无任何 verdict_waiver / applied / closed 业务事件
/// （AC1：门禁拒绝必须发生在任何写入前，状态与任务台账零污染）。
fn assert_no_gate_writes(store: &TaskCollabStore, task_id: &str) {
    let conn = store.conn.lock().unwrap();
    let status: String = conn
        .query_row(
            "SELECT status FROM tasks WHERE id = ?1",
            params![task_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "review", "拒绝后状态不得变化");
    let written: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_events \
             WHERE task_id = ?1 AND reason_code IN ('verdict_waiver', 'applied', 'closed')",
            params![task_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(written, 0, "拒绝路径不得写豁免/状态迁移业务事件");
}

#[test]
fn test_task_apply_from_review_rejects_consumed_pass() {
    // AC1（apply 直达）：同任务旧 PASS 已被完整整改闭环消费且尚无新 PASS →
    // E_VERDICT_REQUIRED；状态与业务事件零写入（拒绝来自本门禁）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-OLDPASS", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-OLDPASS", "tok-vgold", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-OLD", "T-VG-OLDPASS", "pass");
        insert_completed_adjudicator_returned_chain(
            &conn,
            "T-VG-OLDPASS",
            "V-VG-OLD",
            "S-VG-OLD-FIX",
            1,
        );
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-OLDPASS", "lease_token": "tok-vgold", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "已消费旧 PASS 不得放行 review 态 apply"
    );
    assert_no_gate_writes(&store, "T-VG-OLDPASS");
}

#[test]
fn test_task_close_from_review_rejects_consumed_pass() {
    // AC1（close 直达）：review→closed 直接 close 共用同一 verdict 门禁 →
    // 已消费旧 PASS 同样被拒；显式非空豁免是唯一替代凭据（本用例不携带）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-OLDPASS-C", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-OLDPASS-C", "tok-vgoldc", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-OLD-C", "T-VG-OLDPASS-C", "pass");
        insert_completed_adjudicator_returned_chain(
            &conn,
            "T-VG-OLDPASS-C",
            "V-VG-OLD-C",
            "S-VG-OLD-C-FIX",
            1,
        );
    }

    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-OLDPASS-C", "lease_token": "tok-vgoldc", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "已消费旧 PASS 不得放行 review 态直接 close"
    );
    assert_no_gate_writes(&store, "T-VG-OLDPASS-C");
}

#[test]
fn test_task_apply_allows_fresh_unconsumed_pass() {
    // AC2：旧 PASS 已消费 + 独立新一轮有效 PASS（无对应整改闭环）→ 两条路径
    // （apply/close）均可正常通过，且不得带豁免标记（凭据来自新 PASS 本身）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-NEWPASS", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-NEWPASS", "tok-vgnew", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        // 旧 PASS：已被整改闭环完整消费
        insert_gate_verdict(&conn, "V-VG-OLD2", "T-VG-NEWPASS", "pass");
        insert_completed_adjudicator_returned_chain(
            &conn,
            "T-VG-NEWPASS",
            "V-VG-OLD2",
            "S-VG-OLD2-FIX",
            1,
        );
        // 新一轮独立 PASS：无任何 fix_defect 绑定该 verdict_id
        insert_gate_verdict(&conn, "V-VG-NEW", "T-VG-NEWPASS", "pass");
    }

    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-NEWPASS", "lease_token": "tok-vgnew", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    assert!(
        res.get("verdict_waived").is_none(),
        "有效新 PASS 路径不得带豁免标记"
    );
    {
        let conn = store.conn.lock().unwrap();
        let waiver_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events \
                 WHERE task_id = 'T-VG-NEWPASS' AND reason_code = 'verdict_waiver'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(waiver_events, 0, "有效新 PASS 不得写豁免事件");
    }

    // close 路径同样被有效新 PASS 放行（applied→closed 既有边界不变）
    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-NEWPASS", "lease_token": "tok-vgnew", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "closed");
    assert!(res.get("verdict_waived").is_none());
}

#[test]
fn test_task_close_rejects_consumed_pass_with_new_block_verdict() {
    // AC2：仅新增非通过结论（block verdict）不得重新放行——门禁只认未被消费
    // 的 pass verdict，不认「最近一条」或「存在后续结论」。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-OLDBLOCK", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-OLDBLOCK", "tok-vgob", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-OLD3", "T-VG-OLDBLOCK", "pass");
        insert_completed_adjudicator_returned_chain(
            &conn,
            "T-VG-OLDBLOCK",
            "V-VG-OLD3",
            "S-VG-OLD3-FIX",
            1,
        );
        // 新增结论：block（非 pass），不得充当「独立复审通过」凭据
        insert_gate_verdict(&conn, "V-VG-BLOCK", "T-VG-OLDBLOCK", "block");
    }

    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-OLDBLOCK", "lease_token": "tok-vgob", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "仅新增非通过结论不得放行 close"
    );
    assert_no_gate_writes(&store, "T-VG-OLDBLOCK");
}

#[test]
fn test_task_gate_rejects_when_all_pass_consumed_multi_round() {
    // AC2：多轮退回均已消费（两轮 fix_defect 分别消费 V1、V2）且无新 PASS →
    // 整改历史不得复活，apply 必须拒绝；不能以记录总数/时间/最近一条推断放行。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-MULTI", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-MULTI", "tok-vgm", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        // 第一轮：PASS V1 → 退回 → fix#1（消费 V1）
        insert_gate_verdict(&conn, "V-VG-M1", "T-VG-MULTI", "pass");
        insert_completed_adjudicator_returned_chain(
            &conn,
            "T-VG-MULTI",
            "V-VG-M1",
            "S-VG-M1-FIX",
            1,
        );
        // 第二轮：新 PASS V2 → 再次退回 → fix#2（消费 V2）
        insert_gate_verdict(&conn, "V-VG-M2", "T-VG-MULTI", "pass");
        insert_completed_adjudicator_returned_chain(
            &conn,
            "T-VG-MULTI",
            "V-VG-M2",
            "S-VG-M2-FIX",
            2,
        );
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-MULTI", "lease_token": "tok-vgm", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "多轮退回全部消费且无新 PASS 时 apply 必须拒绝"
    );
    assert_no_gate_writes(&store, "T-VG-MULTI");
}

#[test]
fn test_task_gate_no_cross_task_or_cross_verdict_crosstalk() {
    // AC2：整改闭环必须与「本任务 + 具体 verdict」精确关联——
    // a) 他任务的他 verdict 闭环不消费本任务 PASS（B 可正常通过）；
    // b) 本任务内绑定到其他 verdict_id 的闭环不消费本 verdict（C 可正常通过）；
    // c) 本任务绑定本 verdict 的闭环才消费（A 被拒）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    for tid in ["T-VG-XA", "T-VG-XB", "T-VG-XC"] {
        seed_task(&store, tid, "", "review", true);
        seed_reviewer_lease(&store, tid, &format!("tok-{tid}"), 1, "agent-r", "sess-r", "model-r");
    }
    {
        let conn = store.conn.lock().unwrap();
        // A：本任务 PASS V-A + 绑定 V-A 的闭环 → 消费 → 拒绝
        insert_gate_verdict(&conn, "V-VG-XA", "T-VG-XA", "pass");
        insert_completed_adjudicator_returned_chain(&conn, "T-VG-XA", "V-VG-XA", "S-VG-XA-FIX", 1);
        // B：本任务 PASS V-B；另任务 A 的闭环（绑定 V-A）不得跨任务消费 V-B
        insert_gate_verdict(&conn, "V-VG-XB", "T-VG-XB", "pass");
        // C：本任务 PASS V-C + 仅绑定到其他 verdict_id（V-VG-XA，不存在于本任务）
        //    的闭环 → V-C 未被消费 → 放行
        insert_gate_verdict(&conn, "V-VG-XC", "T-VG-XC", "pass");
        insert_completed_adjudicator_returned_chain(&conn, "T-VG-XC", "V-VG-XA", "S-VG-XC-FIX", 1);
    }

    // a) A 被拒（本任务本 verdict 闭环消费）
    let err = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-XA", "lease_token": "tok-T-VG-XA", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_VERDICT_REQUIRED", "本任务本 verdict 闭环必须消费 PASS");

    // b) B 通过（他任务闭环不跨任务串扰）
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-XB", "lease_token": "tok-T-VG-XB", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "他任务整改闭环不得消费本任务 PASS");

    // c) C 通过（绑定其他 verdict 的闭环不消费本 verdict）
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-XC", "lease_token": "tok-T-VG-XC", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "绑定其他 verdict 的闭环不得消费本 verdict");
}

#[test]
fn test_task_gate_consumed_pass_still_allows_explicit_waiver() {
    // AC3：已消费旧 PASS 场景下，显式非空 waiver 的原授权与审计保持不变——
    // 放行且写 verdict_waiver 事件、响应带 verdict_waived 标记。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-OLDW", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-OLDW", "tok-vgow", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-OLDW", "T-VG-OLDW", "pass");
        insert_completed_adjudicator_returned_chain(
            &conn,
            "T-VG-OLDW",
            "V-VG-OLDW",
            "S-VG-OLDW-FIX",
            1,
        );
    }

    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-OLDW", "lease_token": "tok-vgow", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: consumed pass explicit waiver audit"},
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    assert_eq!(res["verdict_waived"], true);
    {
        let conn = store.conn.lock().unwrap();
        let waiver_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events \
                 WHERE task_id = 'T-VG-OLDW' AND reason_code = 'verdict_waiver' \
                   AND reason LIKE '%consumed pass explicit waiver audit%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(waiver_events, 1, "豁免必须写入可审计事件");
    }
}

#[test]
fn test_task_gate_lease_error_not_bypassed_by_pass_or_waiver() {
    // AC3：无权/缺凭证租约不能因 PASS 或 waiver 放行——lease 门禁在 verdict
    // 门禁之前 fail-closed（E_LEASE_REQUIRED 优先于任何 verdict/waiver 凭据）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-NOLEASE", "", "review", true);
    {
        let conn = store.conn.lock().unwrap();
        // 有效未消费 PASS + 显式豁免同时在场，均不得替代 lease 凭证
        insert_gate_verdict(&conn, "V-VG-NL", "T-VG-NOLEASE", "pass");
    }

    let err = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-NOLEASE",
                "verdict_waiver": {"reason": "unit-test: waiver must not bypass lease"},
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_LEASE_REQUIRED",
        "缺 lease 凭证时 PASS/waiver 不得放行 apply"
    );
    assert_no_gate_writes(&store, "T-VG-NOLEASE");

    // 错误 token 同理（E_LEASE_TOKEN_MISMATCH），不得因有效 PASS 放行
    seed_reviewer_lease(&store, "T-VG-NOLEASE", "tok-correct", 1, "agent-r", "sess-r", "model-r");
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-NOLEASE", "lease_token": "tok-wrong", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_LEASE_TOKEN_MISMATCH",
        "错误 lease token 时有效 PASS 不得放行 close"
    );
}
