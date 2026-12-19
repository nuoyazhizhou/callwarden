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
    // 存在 overall='pass' verdict 入账 + 完整正式交接链 → 无需豁免直接放行
    // （正常 A′ 环路径）；链凭据固化为 review_chain_basis 事件（AC-R1-3）。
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
              phase, reviewer_identity, clause_results, findings, overall, attestation, submitted_at,
              normalization_version, normalization_rules_hash)
             VALUES ('V-VG-PASS', 'T-VG-PASS', 'TC-VG', 1, 'sha256:tc',
                     'blind_first_pass', '{}', '[]', '[]', 'pass', 'attested', 1700000000.0,
                     'verdict-normalization/v1', 'sha256:vg-norm')",
            [],
        )
        .unwrap();
        // R1 正式交接链：reviewer_pass → adjudicator_accepted
        insert_reviewer_pass_handoff(
            &conn, "T-VG-PASS", "V-VG-PASS", "he-vgp-1", "req-vgp-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-PASS", "he-vgp-2", "req-vgp-2", 1700000200.0, 200);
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
    // R1：apply 同事务留存链验收依据（AC-R1-3）
    assert_chain_basis(&store, "T-VG-PASS", "V-VG-PASS", "applied");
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
        // block verdict 不构成「独立复审通过」（带 binding：block 归一化后仍非 pass）
        conn.execute(
            "INSERT INTO task_verdict_events
             (verdict_id, task_id, contract_id, contract_revision, contract_hash,
              phase, reviewer_identity, clause_results, findings, overall, attestation, submitted_at,
              normalization_version, normalization_rules_hash)
             VALUES ('V-VG-C-BLOCK', 'T-VG-C', 'TC-VG-C', 1, 'sha256:tc',
                     'blind_first_pass', '{}', '[]', '[]', 'block', 'attested', 1700000000.0,
                     'verdict-normalization/v1', 'sha256:vg-norm')",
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
/// R1 补正：携带现行 normalization binding（schema v57 已 seed
/// verdict-normalization/v1 规则 row）——无 binding 的 verdict 在有效投影中为
/// UNVERIFIED，不构成 pass 凭据，无法驱动本文件既有用例的真实语义。
fn insert_gate_verdict(conn: &Connection, verdict_id: &str, task_id: &str, overall: &str) {
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, \
          phase, reviewer_identity, clause_results, findings, overall, attestation, submitted_at, \
          normalization_version, normalization_rules_hash) \
         VALUES (?1, ?2, ?3, 1, 'sha256:tc', \
                 'blind_first_pass', '{}', '[]', '[]', ?4, 'attested', 1700000000.0, \
                 'verdict-normalization/v1', 'sha256:vg-norm')",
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

/// 插入指定 role 的 handoff_structured 事件（R1 正式交接链夹具）。
/// role 列与 envelope.from_role 必须一致（verify_reviewer_pass_chain 校验）。
fn insert_role_handoff_event(
    conn: &Connection,
    task_id: &str,
    role: &str,
    envelope: serde_json::Value,
    ts: f64,
    seq: i64,
) {
    conn.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          agent_session_id, role, monotonic_seq, authoritative_timestamp) \
         VALUES (?1, 'review', 'review', 'handoff_structured', ?2, \
                 ?3, ?4, ?5, ?6, ?7)",
        params![
            task_id,
            envelope.to_string(),
            format!("{role}-1"),
            format!("{role}-session-1"),
            role,
            seq,
            ts,
        ],
    )
    .unwrap();
}

/// R1 正式交接链：reviewer_pass handoff——envelope.source_verdict_id 精确绑定
/// verdict，携带完整 provenance（snapshot_id / view_manifest_hash /
/// handoff_event_id），路由 reviewer→adjudicator，stepless（step_id 双 null 合法）。
fn insert_reviewer_pass_handoff(
    conn: &Connection,
    task_id: &str,
    verdict_id: &str,
    handoff_event_id: &str,
    request_id: &str,
    ts: f64,
    seq: i64,
) {
    insert_role_handoff_event(
        conn,
        task_id,
        "reviewer",
        serde_json::json!({
            "task_id": task_id,
            "from_role": "reviewer",
            "outcome": "reviewer_pass",
            "next_role": "adjudicator",
            "next_action": "adjudicate",
            "reason": "reviewer pass handoff",
            "request_id": request_id,
            "step_id": null,
            "report_request_id": request_id,
            "evidence_path": "evidence/test",
            "evidence_hash": "sha256:test",
            "fencing_counter": 1,
            "source_role": "reviewer",
            "handoff_event_id": handoff_event_id,
            "source_verdict_id": verdict_id,
            "snapshot_id": "snap-test",
            "view_manifest_hash": "sha256:view",
        }),
        ts,
        seq,
    );
}

/// R1 正式交接链：紧随 reviewer_pass 的 adjudicator_accepted handoff
/// （路由 adjudicator→complete，step_id 与 reviewer_pass 一致）。
fn insert_adjudicator_accepted_handoff(
    conn: &Connection,
    task_id: &str,
    handoff_event_id: &str,
    request_id: &str,
    ts: f64,
    seq: i64,
) {
    insert_role_handoff_event(
        conn,
        task_id,
        "adjudicator",
        serde_json::json!({
            "task_id": task_id,
            "from_role": "adjudicator",
            "outcome": "adjudicator_accepted",
            "next_role": "complete",
            "next_action": "complete_task",
            "reason": "adjudicator accepted",
            "request_id": request_id,
            "step_id": null,
            "report_request_id": request_id,
            "evidence_path": "evidence/test",
            "evidence_hash": "sha256:test",
            "fencing_counter": 1,
            "source_role": "adjudicator",
            "handoff_event_id": handoff_event_id,
        }),
        ts,
        seq,
    );
}

/// 插入 reopen 事件（reason_code='reopened' 且 to_status='in_progress'——轮次边界）。
fn insert_reopen_event(conn: &Connection, task_id: &str, ts: f64, seq: i64) {
    conn.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          agent_session_id, role, monotonic_seq, authoritative_timestamp) \
         VALUES (?1, 'review', 'in_progress', 'reopened', 'reopened for remediation', \
                 'adjudicator-1', 'adjudicator-session-1', 'adjudicator', ?2, ?3)",
        params![task_id, seq, ts],
    )
    .unwrap();
}

/// 插入 applied 事件（构造无 basis 的存量 applied：以 applied 事件为时点锚）。
fn insert_applied_event(conn: &Connection, task_id: &str, ts: f64, seq: i64) {
    conn.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          agent_session_id, role, monotonic_seq, authoritative_timestamp) \
         VALUES (?1, 'review', 'applied', 'applied', 'task applied', \
                 'reviewer-1', 'reviewer-session-1', 'reviewer', ?2, ?3)",
        params![task_id, seq, ts],
    )
    .unwrap();
}

/// 断言最新 review_chain_basis 事件：mode=verdict_chain、链引用非空、
/// to_status 与迁移目标一致（AC-R1-3 留存可恢复验收依据）。
fn assert_chain_basis(store: &TaskCollabStore, task_id: &str, verdict_id: &str, target_status: &str) {
    let conn = store.conn.lock().unwrap();
    let raw: String = conn
        .query_row(
            "SELECT reason FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'review_chain_basis' \
             ORDER BY event_id DESC LIMIT 1",
            params![task_id],
            |r| r.get(0),
        )
        .unwrap();
    let basis: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(basis["mode"], "verdict_chain", "basis mode 必须是 verdict_chain");
    assert_eq!(basis["verdict_id"], verdict_id, "basis 必须绑定本轮 verdict");
    assert!(
        !basis["reviewer_pass_handoff_event_id"].as_str().unwrap_or("").is_empty(),
        "basis 必须留存 reviewer_pass handoff 引用"
    );
    assert!(
        !basis["adjudicator_accepted_handoff_event_id"].as_str().unwrap_or("").is_empty(),
        "basis 必须留存 adjudicator_accepted handoff 引用"
    );
    let to_status: String = conn
        .query_row(
            "SELECT to_status FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'review_chain_basis' \
             ORDER BY event_id DESC LIMIT 1",
            params![task_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(to_status, target_status, "basis to_status 必须与迁移目标一致");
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

/// 断言任务停留在 review 态、无任何 verdict_waiver / applied / closed /
/// gov_handoff_exemption / gov_gate_boundary 业务事件（AC1：门禁拒绝必须发生
/// 在任何写入前，状态与任务台账零污染；R2 整改 N4 扩展事件码覆盖，负例可
/// 捕获杂散豁免/界线写入）。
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
             WHERE task_id = ?1 AND reason_code IN ('verdict_waiver', 'applied', 'closed', \
               'gov_handoff_exemption', 'gov_gate_boundary')",
            params![task_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(written, 0, "拒绝路径不得写豁免/状态迁移/界线业务事件");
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
        // 新一轮独立 PASS：无任何 fix_defect 绑定该 verdict_id，
        // 并具备完整正式交接链（R1：有效 PASS 须 reviewer_pass → adjudicator_accepted）
        insert_gate_verdict(&conn, "V-VG-NEW", "T-VG-NEWPASS", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-NEWPASS", "V-VG-NEW", "he-vgnew-1", "req-vgnew-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-NEWPASS", "he-vgnew-2", "req-vgnew-2", 1700000200.0, 200);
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
    assert_chain_basis(&store, "T-VG-NEWPASS", "V-VG-NEW", "applied");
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
        insert_reviewer_pass_handoff(
            &conn, "T-VG-XB", "V-VG-XB", "he-vgxb-1", "req-vgxb-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-XB", "he-vgxb-2", "req-vgxb-2", 1700000200.0, 200);
        // C：本任务 PASS V-C + 仅绑定到其他 verdict_id（V-VG-XA，不存在于本任务）
        //    的闭环 → V-C 未被消费 → 放行
        insert_gate_verdict(&conn, "V-VG-XC", "T-VG-XC", "pass");
        insert_completed_adjudicator_returned_chain(&conn, "T-VG-XC", "V-VG-XA", "S-VG-XC-FIX", 1);
        insert_reviewer_pass_handoff(
            &conn, "T-VG-XC", "V-VG-XC", "he-vgxc-1", "req-vgxc-1", 1700000100.0, 110,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-XC", "he-vgxc-2", "req-vgxc-2", 1700000200.0, 210);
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

// ---------------------------------------------------------------------------
// R1（REQ15-GOVHANDOFF-R1 · T-1797389495976-3eb50af4）：review 态 apply/close
// 前置校验同 task 的 reviewer_pass → adjudicator_accepted 正式交接链。
// OBS-001：缺正式交接仍完成 apply/close 的放行路径在本节全部 fail-closed。
// ---------------------------------------------------------------------------

#[test]
fn test_task_apply_requires_reviewer_pass_handoff() {
    // AC-R1-1（OBS-001 核心负例）：有效未消费 PASS 在账但无 reviewer_pass
    // handoff_structured 事件 → E_REVIEWER_PASS_HANDOFF_REQUIRED，任何写入前拒绝。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-R1A", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1A", "tok-r1a", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1A", "T-VG-R1A", "pass");
        // 无任何 handoff_structured 事件（OBS-001 缺正式交接）
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1A", "lease_token": "tok-r1a", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEWER_PASS_HANDOFF_REQUIRED",
        "缺 reviewer_pass 正式交接不得放行 apply（OBS-001）"
    );
    assert_no_gate_writes(&store, "T-VG-R1A");
}

#[test]
fn test_task_apply_requires_adjudicator_accepted_handoff() {
    // AC-R1-1：仅有 reviewer_pass、缺紧随的 adjudicator_accepted →
    // E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED（链不完整即拒）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-R1B", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1B", "tok-r1b", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1B", "T-VG-R1B", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1B", "V-VG-R1B", "he-r1b-1", "req-r1b-1", 1700000100.0, 100,
        );
        // 无 adjudicator_accepted
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1B", "lease_token": "tok-r1b", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED",
        "缺 adjudicator_accepted 正式交接不得放行 apply"
    );
    assert_no_gate_writes(&store, "T-VG-R1B");
}

#[test]
fn test_task_apply_rejects_wrong_verdict_reference() {
    // AC-R1-2：reviewer_pass 的 source_verdict_id 指向不存在的 verdict（错引用）
    // 不构成对本 verdict 的正式交接 → E_REVIEWER_PASS_HANDOFF_REQUIRED。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-R1C", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1C", "tok-r1c", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1C", "T-VG-R1C", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1C", "V-NONEXISTENT", "he-r1c-1", "req-r1c-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-R1C", "he-r1c-2", "req-r1c-2", 1700000200.0, 200);
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1C", "lease_token": "tok-r1c", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEWER_PASS_HANDOFF_REQUIRED",
        "错引用的 reviewer_pass 不得充当本 verdict 的正式交接"
    );
    assert_no_gate_writes(&store, "T-VG-R1C");
}

#[test]
fn test_task_apply_rejects_stale_chain_borrowing() {
    // AC-R1-2：最新未消费 PASS 的链不完整时不得回退借用更旧轮次的链——
    // 旧 PASS 的完整 reviewer_pass 链不能充当新 PASS 的凭据。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-R1D", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1D", "tok-r1d", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        // 旧 PASS：有完整链（但该轮未走整改闭环，仍属未消费）
        insert_gate_verdict(&conn, "V-VG-R1D-OLD", "T-VG-R1D", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1D", "V-VG-R1D-OLD", "he-r1d-1", "req-r1d-1", 1700000050.0, 50,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-R1D", "he-r1d-2", "req-r1d-2", 1700000060.0, 60);
        // 新 PASS（最新未消费）：无任何链
        insert_gate_verdict(&conn, "V-VG-R1D-NEW", "T-VG-R1D", "pass");
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1D", "lease_token": "tok-r1d", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEWER_PASS_HANDOFF_REQUIRED",
        "最新 PASS 链不完整时不得借用旧 verdict 的链（AC-R1-2）"
    );
    assert_no_gate_writes(&store, "T-VG-R1D");
}

#[test]
fn test_task_apply_rejects_waiver_when_chain_required() {
    // AC-R1-4：有效 PASS 在场时 verdict_waiver 不代替正式交接——携带显式豁免
    // 仍被链门禁拒绝，且不写任何豁免/状态事件。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-R1E", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1E", "tok-r1e", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1E", "T-VG-R1E", "pass");
        // 无链
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1E", "lease_token": "tok-r1e", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: waiver must not replace handoff"},
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEWER_PASS_HANDOFF_REQUIRED",
        "verdict_waiver 不代替正式交接（AC-R1-4）"
    );
    assert_no_gate_writes(&store, "T-VG-R1E");
}

#[test]
fn test_task_apply_rejects_ambiguous_reviewer_pass() {
    // AC-R1-2：同一 verdict 存在多条 reviewer_pass 交接 → E_REVIEW_CHAIN_AMBIGUOUS
    //（重试必须复用原 request_id 由 handoff 幂等去重，而不是重复追加）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-R1F", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1F", "tok-r1f", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1F", "T-VG-R1F", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1F", "V-VG-R1F", "he-r1f-1", "req-r1f-1a", 1700000100.0, 100,
        );
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1F", "V-VG-R1F", "he-r1f-2", "req-r1f-1b", 1700000150.0, 150,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-R1F", "he-r1f-3", "req-r1f-2", 1700000200.0, 200);
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1F", "lease_token": "tok-r1f", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_AMBIGUOUS",
        "多条 reviewer_pass 构成链歧义，必须拒绝"
    );
    assert_no_gate_writes(&store, "T-VG-R1F");
}

#[test]
fn test_task_apply_rejects_broken_chain() {
    // AC-R1-2：reviewer_pass 与 adjudicator_accepted 之间出现其他 handoff
    // （如 adjudicator_returned 退回）即链断 → E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-R1G", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1G", "tok-r1g", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1G", "T-VG-R1G", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1G", "V-VG-R1G", "he-r1g-1", "req-r1g-1", 1700000100.0, 100,
        );
        // 中间插入其他 handoff（退回）→ 断链
        insert_role_handoff_event(
            &conn,
            "T-VG-R1G",
            "adjudicator",
            serde_json::json!({
                "from_role": "adjudicator",
                "outcome": "adjudicator_returned",
                "next_role": "implementer",
                "handoff_event_id": "he-r1g-x",
                "request_id": "req-r1g-x",
                "step_id": null,
            }),
            1700000150.0,
            150,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-R1G", "he-r1g-2", "req-r1g-2", 1700000200.0, 200);
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1G", "lease_token": "tok-r1g", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED",
        "reviewer_pass 与 adjudicator_accepted 之间插入其他 handoff 即链断"
    );
    assert_no_gate_writes(&store, "T-VG-R1G");
}

#[test]
fn test_task_apply_rejects_invalid_provenance() {
    // AC-R1-2：reviewer_pass envelope 缺 snapshot_id / view_manifest_hash →
    // E_REVIEW_CHAIN_PROVENANCE_INVALID（provenance 不完整不得放行）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-R1H", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1H", "tok-r1h", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1H", "T-VG-R1H", "pass");
        insert_role_handoff_event(
            &conn,
            "T-VG-R1H",
            "reviewer",
            serde_json::json!({
                "from_role": "reviewer",
                "outcome": "reviewer_pass",
                "next_role": "adjudicator",
                "handoff_event_id": "he-r1h-1",
                "request_id": "req-r1h-1",
                "source_verdict_id": "V-VG-R1H",
                "step_id": null,
                // 缺 snapshot_id / view_manifest_hash
            }),
            1700000100.0,
            100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-R1H", "he-r1h-2", "req-r1h-2", 1700000200.0, 200);
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1H", "lease_token": "tok-r1h", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_PROVENANCE_INVALID",
        "reviewer_pass 缺 provenance 不得放行"
    );
    assert_no_gate_writes(&store, "T-VG-R1H");
}

#[test]
fn test_task_apply_rejects_stale_chain_after_reopen() {
    // AC-R1-1/4：整条链早于最近一次 reopen → E_REVIEW_CHAIN_STALE
    //（重新开单后的旧轮链不得放行，须按新轮次重新评审与交接）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-R1I", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1I", "tok-r1i", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1I", "T-VG-R1I", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1I", "V-VG-R1I", "he-r1i-1", "req-r1i-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-R1I", "he-r1i-2", "req-r1i-2", 1700000200.0, 200);
        // 链完成之后 reopen（旧轮链整体陈旧）
        insert_reopen_event(&conn, "T-VG-R1I", 1700000300.0, 300);
    }

    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1I", "lease_token": "tok-r1i", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_STALE",
        "早于最近一次 reopen 的旧轮链不得放行"
    );
    assert_no_gate_writes(&store, "T-VG-R1I");
}

#[test]
fn test_task_close_from_review_requires_full_chain() {
    // AC-R1-3/4/5：review→closed 直达路径与 apply 同一门禁——缺
    // adjudicator_accepted 拒 E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED；
    // 完整链放行且 basis 事件落账（to_status='closed'）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);

    // 负例：有 reviewer_pass 无 adjudicator_accepted
    seed_task(&store, "T-VG-R1J", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1J", "tok-r1j", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1J", "T-VG-R1J", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1J", "V-VG-R1J", "he-r1j-1", "req-r1j-1", 1700000100.0, 100,
        );
    }
    let err = store
        .handle_task_close(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-R1J", "lease_token": "tok-r1j", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED",
        "review 态直接 close 同样要求完整正式交接链"
    );
    assert_no_gate_writes(&store, "T-VG-R1J");

    // 正例：完整链 → closed + basis 落账
    seed_task(&store, "T-VG-R1K", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1K", "tok-r1k", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1K", "T-VG-R1K", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1K", "V-VG-R1K", "he-r1k-1", "req-r1k-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-R1K", "he-r1k-2", "req-r1k-2", 1700000200.0, 200);
    }
    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1K", "lease_token": "tok-r1k", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "closed");
    assert!(res.get("verdict_waived").is_none());
    assert_chain_basis(&store, "T-VG-R1K", "V-VG-R1K", "closed");
}

#[test]
fn test_task_close_from_applied_rechecks_chain_basis() {
    // AC-R1-3：applied→closed 复核 apply 留存的同一链验收依据——
    // 链事件在账则放行；链事件被删除（ledger 篡改）即拒 E_REVIEW_CHAIN_BASIS_MISSING。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);

    // 正例：apply（完整链）→ close 复核通过
    seed_task(&store, "T-VG-R1L", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1L", "tok-r1l", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1L", "T-VG-R1L", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1L", "V-VG-R1L", "he-r1l-1", "req-r1l-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-R1L", "he-r1l-2", "req-r1l-2", 1700000200.0, 200);
    }
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-R1L", "lease_token": "tok-r1l", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    let res = store
        .handle_task_close(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-R1L", "lease_token": "tok-r1l", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "closed", "basis 在账且链完整时 applied→close 放行");

    // 负例：apply 后 adjudicator_accepted 事件被删除（模拟 ledger 篡改）
    seed_task(&store, "T-VG-R1M", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-R1M", "tok-r1m", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1M", "T-VG-R1M", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-R1M", "V-VG-R1M", "he-r1m-1", "req-r1m-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-R1M", "he-r1m-2", "req-r1m-2", 1700000200.0, 200);
    }
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-R1M", "lease_token": "tok-r1m", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM task_events WHERE task_id = 'T-VG-R1M' \
             AND reason_code = 'handoff_structured' \
             AND reason LIKE '%adjudicator_accepted%'",
            [],
        )
        .unwrap();
    }
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1M", "lease_token": "tok-r1m", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_BASIS_MISSING",
        "apply 留存的链依据被篡改（accepted 事件缺失）时 close 必须暂停"
    );
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-VG-R1M'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "applied", "复核拒绝后状态不得变化");
    }
}

#[test]
fn test_task_close_from_applied_without_basis_replays_chain() {
    // AC-R1-3：无 basis 的存量 applied 以最新 applied 事件为时点锚有界重放——
    // a) verdict 在场而链不全 → 拒（OBS-001 型依据不足，不因存量而放行）；
    // b) 完全无链痕迹 → 祖父放行（不扩大历史入口权限，兼容直接 seed 夹具）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);

    // a) 存量 applied + applied 事件 + 未消费 pass verdict 无链 → 拒
    seed_task(&store, "T-VG-R1N", "", "applied", true);
    seed_reviewer_lease(&store, "T-VG-R1N", "tok-r1n", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-VG-R1N", "T-VG-R1N", "pass");
        insert_applied_event(&conn, "T-VG-R1N", 1700000100.0, 100);
    }
    let err = store
        .handle_task_close(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-R1N", "lease_token": "tok-r1n", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEWER_PASS_HANDOFF_REQUIRED",
        "存量 applied 的 verdict 在场而链不全时 close 必须暂停"
    );

    // b) 存量 applied + applied 事件 + 完全无 verdict/链痕迹 → 祖父放行
    seed_task(&store, "T-VG-R1O", "", "applied", true);
    seed_reviewer_lease(&store, "T-VG-R1O", "tok-r1o", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_applied_event(&conn, "T-VG-R1O", 1700000100.0, 100);
    }
    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-R1O", "lease_token": "tok-r1o", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "closed", "完全无链痕迹的存量 applied 祖父放行");
}

// ===========================================================================
// R2 整改（REQ15-GOVHANDOFF-R1-REV2 · fix_defect S-59f9ffe3355336afbb8aea05）
//
// F1（AC-R1-5）：受控证据校验正负例（含 AC-R1-6 复演）——隔离可信归档夹具、
// 哈希不符/缺文件/路径逃逸/绝对路径/反斜杠、TOCTOU 双相、apply→close 窗口
// 替换、界线前 grace、界线持久性。
// F2（AC-R1-1）：最新 BLOCKED 不借旧 PASS 完整链。
// F3（AC-R1-3）：无 applied 事件 fail-closed；零痕迹才祖父放行；删 verdict
// 留 handoff 痕迹仍拒。
// F4（AC-R1-4）：界线前缺历史交接显式豁免正例 + 越权/伪造/界线未知反例。
// ===========================================================================

use std::sync::atomic::{AtomicI64, Ordering};

/// F1 隔离可信归档夹具的 workspace id 序列（避开共享 workspace 1）。
static R2_WS_SEQ: AtomicI64 = AtomicI64::new(900_001);

/// F1 夹具：真实临时目录作为 workspace 可信根 + capture + binding +
/// 真实证据文件。返回 (TempDir 保活, store, workspace_id, 证据 sha256)。
/// 证据固定写入 `<root>/evidence/r2/round.md`，内容 v1。
fn seed_trusted_archive(task_id: &str) -> (tempfile::TempDir, TaskCollabStore, i64, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().to_string();
    let db_path = dir.path().join("r2-remed.db");
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_task(&store, task_id, "", "review", true);
    let ws_id = R2_WS_SEQ.fetch_add(1, Ordering::SeqCst);
    let conn = store.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO workspaces (id, name, root_path, created_at, is_active) \
         VALUES (?1, 'r2-remed-ws', ?2, ?3, 1)",
        params![ws_id, root, 1_700_000_000.0_f64],
    )
    .unwrap();
    // 合法权威 capture + 不可变 binding（与 seed_task_binding 同构，参数化 ws）
    let root_hash = crate::canonicalize::sha256_hex(root.as_bytes());
    let manifest_payload = serde_json::json!({
        "workspace_id": ws_id,
        "workspace_name": "r2-remed-ws",
        "root_path_hash": root_hash,
        "manifest_format_version": "workspace-manifest-c14n/v1",
    });
    let manifest_payload_json = manifest_payload.to_string();
    let manifest_hash = crate::canonicalize::sha256_hex(manifest_payload_json.as_bytes());
    let instance = format!("ws-inst-r2-{ws_id}");
    let identity_hash = crate::daemon::task_loop::create::registry_identity_hash(
        &instance,
        &root_hash,
        &root_hash,
        &manifest_hash,
    );
    let registry_payload = serde_json::json!({
        "workspace_instance_id": instance,
        "client_view_root_hash": root_hash,
        "host_real_root_hash": root_hash,
        "workspace_manifest_hash": manifest_hash,
    })
    .to_string();
    conn.execute(
        "INSERT INTO workspace_authority_captures
         (workspace_capture_id, workspace_id, capture_revision, supersedes_capture_id,
          daemon_workspace_id, workspace_instance_id, capture_canonicalization_version,
          capture_canonicalization_rules_hash, registry_identity_payload_json,
          registry_identity_hash, workspace_manifest_payload_json, workspace_manifest_hash,
          client_view_root_hash, host_real_root_hash, created_by, authoritative_created_at)
         VALUES (?1, ?2, 1, NULL, 0, ?3, 'workspace-capture-c14n/v1',
                 'test-rules-hash', ?4, ?5, ?6, ?7, ?8, ?8, 'test', ?9)",
        params![
            format!("cap-r2-{task_id}"),
            ws_id,
            instance,
            registry_payload,
            identity_hash,
            manifest_payload_json,
            manifest_hash,
            root_hash,
            1_700_000_000.0_f64,
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO task_workspace_bindings
         (task_id, workspace_id, workspace_binding_id, workspace_capture_id, created_by, authoritative_created_at)
         VALUES (?1, ?2, ?3, ?4, 'test', ?5)",
        params![
            task_id,
            ws_id,
            format!("tb-r2-{task_id}"),
            format!("cap-r2-{task_id}"),
            1_700_000_000.0_f64,
        ],
    )
    .unwrap();
    drop(conn);
    // 真实证据原件写入可信根内
    let evidence_abs = dir.path().join("evidence").join("r2").join("round.md");
    std::fs::create_dir_all(evidence_abs.parent().unwrap()).unwrap();
    std::fs::write(&evidence_abs, b"controlled evidence bytes v1").unwrap();
    let sha = sha256_hex(b"controlled evidence bytes v1");
    (dir, store, ws_id, sha)
}

/// F1 夹具：证据字段参数化的 reviewer_pass handoff（真实路径 + 真实哈希）。
#[allow(clippy::too_many_arguments)]
fn insert_reviewer_pass_handoff_evidence(
    conn: &Connection,
    task_id: &str,
    verdict_id: &str,
    handoff_event_id: &str,
    request_id: &str,
    ts: f64,
    seq: i64,
    evidence_path: &str,
    evidence_hash: &str,
) {
    insert_role_handoff_event(
        conn,
        task_id,
        "reviewer",
        serde_json::json!({
            "task_id": task_id,
            "from_role": "reviewer",
            "outcome": "reviewer_pass",
            "next_role": "adjudicator",
            "next_action": "adjudicate",
            "reason": "reviewer pass handoff",
            "request_id": request_id,
            "step_id": null,
            "report_request_id": request_id,
            "evidence_path": evidence_path,
            "evidence_hash": evidence_hash,
            "fencing_counter": 1,
            "source_role": "reviewer",
            "handoff_event_id": handoff_event_id,
            "source_verdict_id": verdict_id,
            "snapshot_id": "snap-r2",
            "view_manifest_hash": "sha256:view",
        }),
        ts,
        seq,
    );
}

/// F1 夹具：证据字段参数化的 adjudicator_accepted handoff。
fn insert_adjudicator_accepted_handoff_evidence(
    conn: &Connection,
    task_id: &str,
    handoff_event_id: &str,
    request_id: &str,
    ts: f64,
    seq: i64,
    evidence_path: &str,
    evidence_hash: &str,
) {
    insert_role_handoff_event(
        conn,
        task_id,
        "adjudicator",
        serde_json::json!({
            "task_id": task_id,
            "from_role": "adjudicator",
            "outcome": "adjudicator_accepted",
            "next_role": "complete",
            "next_action": "complete_task",
            "reason": "adjudicator accepted",
            "request_id": request_id,
            "step_id": null,
            "report_request_id": request_id,
            "evidence_path": evidence_path,
            "evidence_hash": evidence_hash,
            "fencing_counter": 1,
            "source_role": "adjudicator",
            "handoff_event_id": handoff_event_id,
        }),
        ts,
        seq,
    );
}

/// F1/F4 夹具：submitted_at 可参数化的 verdict（post-boundary 用未来时刻）。
fn insert_gate_verdict_at(
    conn: &Connection,
    verdict_id: &str,
    task_id: &str,
    overall: &str,
    submitted_at: f64,
) {
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, \
          phase, reviewer_identity, clause_results, findings, overall, attestation, submitted_at, \
          normalization_version, normalization_rules_hash) \
         VALUES (?1, ?2, ?3, 1, 'sha256:tc', \
                 'blind_first_pass', '{}', '[]', '[]', ?4, 'attested', ?5, \
                 'verdict-normalization/v1', 'sha256:vg-norm')",
        params![verdict_id, task_id, format!("TC-{task_id}"), overall, submitted_at],
    )
    .unwrap();
}

/// F4 夹具：review 进入事件（to_status='review'，时刻参数化）。
fn insert_review_entry(conn: &Connection, task_id: &str, ts: f64, seq: i64) {
    conn.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          agent_session_id, role, monotonic_seq, authoritative_timestamp) \
         VALUES (?1, 'in_progress', 'review', 'reported', 'remediation complete', \
                 'executor-1', 'executor-session-1', 'implementer', ?2, ?3)",
        params![task_id, seq, ts],
    )
    .unwrap();
}

/// F1 正例：首个严格 apply（界线前 grace）落账 workspace 界线；第二个任务
/// 界线后 review + 真实证据 → apply 绿、basis 留存 evidence 数组、
/// evidence_verified=true、响应无豁免标记（AC-R1-5/AC-R1-6 复演）。
#[test]
fn test_evidence_gate_post_boundary_apply_passes() {
    // arm 任务：界线前 verdict → 首个严格 apply 触发懒式首启（grace 不验证据）
    let (_arm_dir, store, _ws_id, _arm_sha) = seed_trusted_archive("T-VG-F1-ARM");
    seed_reviewer_lease(&store, "T-VG-F1-ARM", "tok-arm", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-F1-ARM", "T-VG-F1-ARM", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F1-ARM", "V-F1-ARM", "he-arm-1", "req-arm-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-F1-ARM", "he-arm-2", "req-arm-2", 1700000200.0, 200);
    }
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({"task_id": "T-VG-F1-ARM", "lease_token": "tok-arm", "fencing_counter": 1}),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "界线前 grace apply 放行");

    // 测试任务：verdict 提交于界线之后（用远未来时刻确保 post-boundary），
    // envelope 绑定真实证据路径 + 正确哈希
    let (_dir, store2, _ws2, sha) = seed_trusted_archive("T-VG-F1");
    // 同一 workspace？否——每个夹具独立 workspace。post-boundary 需要同 workspace
    // 界线已在账：直接给本 workspace 预插一条界线事件（模拟已被首启）。
    {
        let conn = store2.conn.lock().unwrap();
        let ws_id: i64 = conn
            .query_row("SELECT MAX(id) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id, "gate": "req15-govhandoff-r1/rev2"}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        // verdict 提交于界线之后
        insert_gate_verdict_at(&conn, "V-F1", "T-VG-F1", "pass", 1_700_000_200.0);
        insert_reviewer_pass_handoff_evidence(
            &conn, "T-VG-F1", "V-F1", "he-f1-1", "req-f1-1", 1_700_000_210.0, 100,
            "evidence/r2/round.md", &sha,
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn, "T-VG-F1", "he-f1-2", "req-f1-2", 1_700_000_220.0, 200,
            "evidence/r2/round.md", &sha,
        );
    }
    seed_reviewer_lease(&store2, "T-VG-F1", "tok-f1", 1, "agent-r", "sess-r", "model-r");
    let res = store2
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-F1", "lease_token": "tok-f1", "fencing_counter": 1}),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "post-boundary 真实证据 apply 放行");
    assert!(res.get("verdict_waived").is_none());
    assert!(res.get("gov_handoff_exemption").is_none());
    // basis 留存 evidence 数组 + evidence_verified=true（AC-R1-5/6）
    {
        let conn = store2.conn.lock().unwrap();
        let raw: String = conn
            .query_row(
                "SELECT reason FROM task_events \
                 WHERE task_id = 'T-VG-F1' AND reason_code = 'review_chain_basis' \
                 ORDER BY event_id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let basis: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(basis["evidence_verified"], true, "post-boundary 必须留存证据校验标记");
        let evidence = basis["evidence"].as_array().unwrap();
        assert_eq!(evidence.len(), 2, "本轮两条 handoff 各绑定一条证据");
        assert_eq!(evidence[0]["origin"], "reviewer_pass");
        assert_eq!(evidence[1]["origin"], "adjudicator_accepted");
        assert_eq!(evidence[0]["path"], "evidence/r2/round.md");
        assert_eq!(evidence[0]["sha256"], sha);
        assert!(
            basis["gate_boundary_event_id"].as_i64().is_some(),
            "basis 必须留存界线事件引用"
        );
        // 界线事件在账（本 workspace 预插 1 条，未重复落账）
        let ws_id: i64 = conn
            .query_row("SELECT MAX(id) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        let boundary_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events \
                 WHERE task_id = ?1 AND reason_code = 'gov_gate_boundary'",
                params![crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id)],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(boundary_count, 1, "界线事件不得重复落账");
    }
}

/// F1 负例：声明哈希与实际字节不符 → E_REVIEW_EVIDENCE_HASH_MISMATCH，
/// 状态与业务事件零写入。
#[test]
fn test_evidence_gate_rejects_hash_mismatch() {
    let (_dir, store, _ws, sha) = seed_trusted_archive("T-VG-F1H");
    {
        let conn = store.conn.lock().unwrap();
        let ws_id: i64 = conn
            .query_row("SELECT MAX(id) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict_at(&conn, "V-F1H", "T-VG-F1H", "pass", 1_700_000_200.0);
        // 声明哈希故意错误（反转末位）
        let wrong_sha = format!("{}0", &sha[..63]);
        insert_reviewer_pass_handoff_evidence(
            &conn, "T-VG-F1H", "V-F1H", "he-f1h-1", "req-f1h-1", 1_700_000_210.0, 100,
            "evidence/r2/round.md", &wrong_sha,
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn, "T-VG-F1H", "he-f1h-2", "req-f1h-2", 1_700_000_220.0, 200,
            "evidence/r2/round.md", &sha,
        );
    }
    seed_reviewer_lease(&store, "T-VG-F1H", "tok-f1h", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-F1H", "lease_token": "tok-f1h", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_HASH_MISMATCH",
        "声明哈希与实际字节不符必须结构化拒绝"
    );
    assert_no_gate_writes(&store, "T-VG-F1H");
}

/// F1 负例：证据原件不存在 → E_REVIEW_EVIDENCE_MISSING。
#[test]
fn test_evidence_gate_rejects_missing_file() {
    let (_dir, store, _ws, _sha) = seed_trusted_archive("T-VG-F1M");
    {
        let conn = store.conn.lock().unwrap();
        let ws_id: i64 = conn
            .query_row("SELECT MAX(id) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict_at(&conn, "V-F1M", "T-VG-F1M", "pass", 1_700_000_200.0);
        // 指向可信根内不存在的文件
        insert_reviewer_pass_handoff_evidence(
            &conn, "T-VG-F1M", "V-F1M", "he-f1m-1", "req-f1m-1", 1_700_000_210.0, 100,
            "evidence/r2/missing.md", &sha256_hex(b"whatever"),
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn, "T-VG-F1M", "he-f1m-2", "req-f1m-2", 1_700_000_220.0, 200,
            "evidence/r2/missing.md", &sha256_hex(b"whatever"),
        );
    }
    seed_reviewer_lease(&store, "T-VG-F1M", "tok-f1m", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-F1M", "lease_token": "tok-f1m", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_MISSING",
        "证据原件不存在必须结构化拒绝"
    );
    assert_no_gate_writes(&store, "T-VG-F1M");
}

/// F1 负例：`..` 路径逃逸可信根 → E_REVIEW_EVIDENCE_PATH_INVALID。
#[test]
fn test_evidence_gate_rejects_path_escape() {
    let (_dir, store, _ws, sha) = seed_trusted_archive("T-VG-F1E");
    // 在可信根之外放一个真文件（内容与哈希一致也必须拒——路径不合法）
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("escape.md"), b"controlled evidence bytes v1").unwrap();
    {
        let conn = store.conn.lock().unwrap();
        let ws_id: i64 = conn
            .query_row("SELECT MAX(id) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict_at(&conn, "V-F1E", "T-VG-F1E", "pass", 1_700_000_200.0);
        insert_reviewer_pass_handoff_evidence(
            &conn, "T-VG-F1E", "V-F1E", "he-f1e-1", "req-f1e-1", 1_700_000_210.0, 100,
            "../../../escape.md", &sha,
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn, "T-VG-F1E", "he-f1e-2", "req-f1e-2", 1_700_000_220.0, 200,
            "evidence/r2/round.md", &sha,
        );
    }
    seed_reviewer_lease(&store, "T-VG-F1E", "tok-f1e", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-F1E", "lease_token": "tok-f1e", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_PATH_INVALID",
        ".. 逃逸可信根必须结构化拒绝"
    );
    assert_no_gate_writes(&store, "T-VG-F1E");
}

/// F1 负例：绝对路径 → E_REVIEW_EVIDENCE_PATH_INVALID（不信任调用者声明）。
#[test]
fn test_evidence_gate_rejects_absolute_path() {
    let (_dir, store, _ws, sha) = seed_trusted_archive("T-VG-F1A");
    // 先取绝对路径（避免在 conn 锁内嵌套调用 dir_path_of 造成死锁）
    let abs_path = dir_path_of(&store, "T-VG-F1A");
    {
        let conn = store.conn.lock().unwrap();
        let ws_id: i64 = conn
            .query_row("SELECT MAX(id) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict_at(&conn, "V-F1A", "T-VG-F1A", "pass", 1_700_000_200.0);
        // 绝对路径（即使指向真实存在的证据原件也拒绝）
        insert_reviewer_pass_handoff_evidence(
            &conn, "T-VG-F1A", "V-F1A", "he-f1a-1", "req-f1a-1", 1_700_000_210.0, 100,
            &abs_path, &sha,
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn, "T-VG-F1A", "he-f1a-2", "req-f1a-2", 1_700_000_220.0, 200,
            "evidence/r2/round.md", &sha,
        );
    }
    seed_reviewer_lease(&store, "T-VG-F1A", "tok-f1a", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-F1A", "lease_token": "tok-f1a", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_PATH_INVALID",
        "绝对路径必须结构化拒绝（只认可信根下相对路径）"
    );
    assert_no_gate_writes(&store, "T-VG-F1A");
}

/// F1 负例：反斜杠分隔符 → E_REVIEW_EVIDENCE_PATH_INVALID。
#[test]
fn test_evidence_gate_rejects_backslash_path() {
    let (_dir, store, _ws, sha) = seed_trusted_archive("T-VG-F1B");
    {
        let conn = store.conn.lock().unwrap();
        let ws_id: i64 = conn
            .query_row("SELECT MAX(id) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict_at(&conn, "V-F1B", "T-VG-F1B", "pass", 1_700_000_200.0);
        insert_reviewer_pass_handoff_evidence(
            &conn, "T-VG-F1B", "V-F1B", "he-f1b-1", "req-f1b-1", 1_700_000_210.0, 100,
            "evidence\\r2\\round.md", &sha,
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn, "T-VG-F1B", "he-f1b-2", "req-f1b-2", 1_700_000_220.0, 200,
            "evidence/r2/round.md", &sha,
        );
    }
    seed_reviewer_lease(&store, "T-VG-F1B", "tok-f1b", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-F1B", "lease_token": "tok-f1b", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_PATH_INVALID",
        "反斜杠分隔符必须结构化拒绝"
    );
    assert_no_gate_writes(&store, "T-VG-F1B");
}

/// F1 grace：界线前 review（verdict 早于界线）不激活证据校验——假证据路径
/// 也放行，basis evidence_verified=false（历史轮次零行为变化）。
#[test]
fn test_evidence_gate_grace_before_boundary() {
    let (_dir, store, _ws, _sha) = seed_trusted_archive("T-VG-F1G");
    {
        let conn = store.conn.lock().unwrap();
        let ws_id: i64 = conn
            .query_row("SELECT MAX(id) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        // verdict 提交于界线之前（1700000000 < 1700000100）
        insert_gate_verdict(&conn, "V-F1G", "T-VG-F1G", "pass");
        // 假证据路径（grace 下不读取）
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F1G", "V-F1G", "he-f1g-1", "req-f1g-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-F1G", "he-f1g-2", "req-f1g-2", 1700000200.0, 200);
    }
    seed_reviewer_lease(&store, "T-VG-F1G", "tok-f1g", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-F1G", "lease_token": "tok-f1g", "fencing_counter": 1}),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "界线前 grace 不激活证据校验");
    {
        let conn = store.conn.lock().unwrap();
        let raw: String = conn
            .query_row(
                "SELECT reason FROM task_events \
                 WHERE task_id = 'T-VG-F1G' AND reason_code = 'review_chain_basis' \
                 ORDER BY event_id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let basis: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(
            basis["evidence_verified"], false,
            "grace 轮次不得声明证据已校验"
        );
        assert!(
            basis["evidence"].as_array().unwrap().is_empty(),
            "grace 轮次不绑定证据"
        );
    }
}

/// F1 TOCTOU（apply→close 窗口）：apply 绿后替换证据字节 → 恢复 close 的
/// Gate 相 E_REVIEW_EVIDENCE_HASH_MISMATCH（close 前状态不变）。
#[test]
fn test_evidence_replaced_between_apply_and_close() {
    let (_dir, store, _ws, sha) = seed_trusted_archive("T-VG-F1T");
    {
        let conn = store.conn.lock().unwrap();
        let ws_id: i64 = conn
            .query_row("SELECT MAX(id) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict_at(&conn, "V-F1T", "T-VG-F1T", "pass", 1_700_000_200.0);
        insert_reviewer_pass_handoff_evidence(
            &conn, "T-VG-F1T", "V-F1T", "he-f1t-1", "req-f1t-1", 1_700_000_210.0, 100,
            "evidence/r2/round.md", &sha,
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn, "T-VG-F1T", "he-f1t-2", "req-f1t-2", 1_700_000_220.0, 200,
            "evidence/r2/round.md", &sha,
        );
    }
    seed_reviewer_lease(&store, "T-VG-F1T", "tok-f1t", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({"task_id": "T-VG-F1T", "lease_token": "tok-f1t", "fencing_counter": 1}),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    // apply 成功后替换证据字节（同路径、不同内容）
    let conn = store.conn.lock().unwrap();
    let root: String = conn
        .query_row(
            "SELECT w.root_path FROM workspaces w \
             JOIN task_workspace_bindings b ON b.workspace_id = w.id \
             WHERE b.task_id = 'T-VG-F1T'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    drop(conn);
    std::fs::write(
        std::path::Path::new(&root).join("evidence").join("r2").join("round.md"),
        b"controlled evidence bytes v2 TAMPERED",
    )
    .unwrap();
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({"task_id": "T-VG-F1T", "lease_token": "tok-f1t", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_HASH_MISMATCH",
        "apply→close 窗口替换证据必须在 close Gate 相拒绝"
    );
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-VG-F1T'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "applied", "复核拒绝后状态不得变化");
    }
}

/// F1 TOCTOU（验证→提交窗口）：Commit 相单测——Gate 相记录哈希后字节被替换，
/// verify_evidence_unchanged 必须返回 E_REVIEW_EVIDENCE_CHANGED。
#[test]
fn test_evidence_commit_phase_toctou_rejects() {
    let dir = tempfile::tempdir().unwrap();
    let evidence = dir.path().join("evidence").join("r2").join("round.md");
    std::fs::create_dir_all(evidence.parent().unwrap()).unwrap();
    std::fs::write(&evidence, b"controlled evidence bytes v1").unwrap();
    let sha = sha256_hex(b"controlled evidence bytes v1");
    let refs = vec![
        crate::daemon::task_collab::task_collab_lifecycle_apply::EvidenceRef {
            origin: "reviewer_pass".into(),
            path: "evidence/r2/round.md".into(),
            sha256: sha,
        },
    ];
    // Gate 相：通过并记录实际哈希
    let gate_hashes = crate::daemon::task_collab::task_collab_lifecycle_apply::gate_round_evidence(
        dir.path(),
        &refs,
    )
    .unwrap();
    // 提交前替换字节
    std::fs::write(&evidence, b"controlled evidence bytes v2 TAMPERED").unwrap();
    let err = crate::daemon::task_collab::task_collab_lifecycle_apply::verify_evidence_unchanged(
        dir.path(),
        &refs,
        &gate_hashes,
    )
    .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_CHANGED",
        "验证到提交期间替换必须被 Commit 相拒绝（TOCTOU）"
    );
}

/// F1 界线持久性：同一 workspace 两个任务先后严格 apply 共享同一条界线
/// 事件（不重算、不漂移），界线事件恒为 1 条。
#[test]
fn test_gate_boundary_persistent_across_transitions() {
    let (_dir, store, ws_id, _sha) = seed_trusted_archive("T-VG-F1P1");
    // 任务 1：界线前 verdict → 首启落账
    seed_reviewer_lease(&store, "T-VG-F1P1", "tok-p1", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-F1P1", "T-VG-F1P1", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F1P1", "V-F1P1", "he-p1-1", "req-p1-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-F1P1", "he-p1-2", "req-p1-2", 1700000200.0, 200);
    }
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({"task_id": "T-VG-F1P1", "lease_token": "tok-p1", "fencing_counter": 1}),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    let boundary_ts: f64 = {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT authoritative_timestamp FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'gov_gate_boundary'",
            params![crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id)],
            |r| r.get(0),
        )
        .unwrap()
    };
    // 任务 2：界线后 verdict → 复用同一界线（真实证据 + 正确哈希）
    seed_task(&store, "T-VG-F1P2", "", "review", true);
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_workspace_bindings \
             (task_id, workspace_id, workspace_binding_id, workspace_capture_id, created_by, authoritative_created_at) \
             VALUES ('T-VG-F1P2', ?1, 'tb-r2-p2', 'cap-r2-T-VG-F1P1', 'test', ?2)",
            params![ws_id, 1_700_000_000.0_f64],
        )
        .unwrap();
        insert_gate_verdict_at(&conn, "V-F1P2", "T-VG-F1P2", "pass", 1_700_000_300.0);
        insert_reviewer_pass_handoff_evidence(
            &conn, "T-VG-F1P2", "V-F1P2", "he-p2-1", "req-p2-1", 1_700_000_310.0, 110,
            "evidence/r2/round.md", &sha256_hex(b"controlled evidence bytes v1"),
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn, "T-VG-F1P2", "he-p2-2", "req-p2-2", 1_700_000_320.0, 120,
            "evidence/r2/round.md", &sha256_hex(b"controlled evidence bytes v1"),
        );
    }
    seed_reviewer_lease(&store, "T-VG-F1P2", "tok-p2", 1, "agent-r", "sess-r", "model-r");
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-F1P2", "lease_token": "tok-p2", "fencing_counter": 1}),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "第二个任务复用同一界线");
    {
        let conn = store.conn.lock().unwrap();
        let (count, ts): (i64, f64) = conn
            .query_row(
                "SELECT COUNT(*), MIN(authoritative_timestamp) FROM task_events \
                 WHERE task_id = ?1 AND reason_code = 'gov_gate_boundary'",
                params![crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(count, 1, "界线事件全局唯一（重启/多任务不漂移）");
        assert_eq!(ts, boundary_ts, "界线时刻不被后续迁移重算");
    }
}

/// F2（AC-R1-1）：最新 verdict 为 BLOCKED 时直接拒绝——即使更旧 PASS 有完整
/// 正式交接链也不得借用（旧 PASS 未消费同样不得借）。
#[test]
fn test_f2_latest_block_rejects_older_pass_chain() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-F2", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-F2", "tok-f2", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        // 旧 PASS：未消费 + 完整链（对旧 PASS 而言合法）
        insert_gate_verdict(&conn, "V-F2-OLD", "T-VG-F2", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F2", "V-F2-OLD", "he-f2-1", "req-f2-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-F2", "he-f2-2", "req-f2-2", 1700000200.0, 200);
        // 最新 verdict：BLOCKED（未通过）
        insert_gate_verdict_at(&conn, "V-F2-BLOCK", "T-VG-F2", "block", 1700000300.0);
    }
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-VG-F2", "lease_token": "tok-f2", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "最新 BLOCKED 不得跳过借用旧 PASS 完整链（F2）"
    );
    assert_no_gate_writes(&store, "T-VG-F2");
}

/// F3（AC-R1-3）：无 basis、无 applied 事件、但存在 verdict/链痕迹 →
/// fail-closed（无界扫描永不执行）。
#[test]
fn test_f3_applied_close_without_applied_event_with_traces() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-F3A", "", "applied", true);
    seed_reviewer_lease(&store, "T-VG-F3A", "tok-f3a", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        // 有 verdict 行 + reviewer_pass handoff（痕迹 > 0），但无 applied 事件、
        // 无 basis（模拟旧二进制/直接 seed 的混合状态）
        insert_gate_verdict(&conn, "V-F3A", "T-VG-F3A", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F3A", "V-F3A", "he-f3a-1", "req-f3a-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-F3A", "he-f3a-2", "req-f3a-2", 1700000200.0, 200);
    }
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({"task_id": "T-VG-F3A", "lease_token": "tok-f3a", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_BASIS_MISSING",
        "无 applied 事件锚且有链痕迹时 close 必须 fail-closed（F3）"
    );
}

/// F3：零痕迹（无 verdict、无 handoff、无 fix_defect、无 basis）才允许
/// 祖父放行（纯 seed 夹具兼容）。
#[test]
fn test_f3_grandfather_requires_zero_traces() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-F3B", "", "applied", true);
    seed_reviewer_lease(&store, "T-VG-F3B", "tok-f3b", 1, "agent-r", "sess-r", "model-r");
    // 零痕迹：无任何 verdict/handoff/fix_defect/basis
    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({"task_id": "T-VG-F3B", "lease_token": "tok-f3b", "fencing_counter": 1}),
        )
        .unwrap();
    assert_eq!(res["status"], "closed", "零痕迹存量 applied 祖父放行");
}

/// F3：verdict 行被删但 handoff envelope 的 source_verdict_id 痕迹仍在 →
/// 不得祖父放行（防删 verdict 绕过）。
#[test]
fn test_f3_deleted_verdict_but_handoff_trace_remains() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-F3C", "", "applied", true);
    seed_reviewer_lease(&store, "T-VG-F3C", "tok-f3c", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_applied_event(&conn, "T-VG-F3C", 1700000300.0, 300);
        insert_gate_verdict(&conn, "V-F3C", "T-VG-F3C", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F3C", "V-F3C", "he-f3c-1", "req-f3c-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-F3C", "he-f3c-2", "req-f3c-2", 1700000200.0, 200);
        // 删除 verdict 行（模拟删 verdict 绕过）——handoff 痕迹仍在
        conn.execute(
            "DELETE FROM task_verdict_events WHERE verdict_id = 'V-F3C'",
            [],
        )
        .unwrap();
    }
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({"task_id": "T-VG-F3C", "lease_token": "tok-f3c", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_BASIS_MISSING",
        "删 verdict 后 handoff source_verdict_id 痕迹仍须拦截（F3）"
    );
}

/// F4（AC-R1-4）正例：界线前已在本次 review 且缺历史交接（缺
/// adjudicator_accepted）→ gov_handoff_exemption 显式豁免放行，事件原子落账
/// （审批依据/actor/轮次/缺项/理由/界线引用）。
#[test]
fn test_f4_exemption_allows_pre_boundary_missing_handoff() {
    let (_dir, store, ws_id, _sha) = seed_trusted_archive("T-VG-F4A");
    // 先落界线（由 arm 任务首启——这里直接预插，语义等同首个严格迁移触发）
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        // verdict 提交于界线前 + review 进入于界线前 + 只有 reviewer_pass
        //（历史任务无 adjudicator_accepted 交接要求 → 缺历史交接）
        insert_gate_verdict(&conn, "V-F4A", "T-VG-F4A", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F4A", "V-F4A", "he-f4a-1", "req-f4a-1", 1700000050.0, 50,
        );
        insert_review_entry(&conn, "T-VG-F4A", 1700000040.0, 40);
    }
    seed_reviewer_lease(&store, "T-VG-F4A", "tok-f4a", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F4A", "lease_token": "tok-f4a", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "主理人批准：REQ15 界线前存量任务批次豁免",
                    "reason": "历史任务无 adjudicator_accepted 交接要求",
                },
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "界线前缺历史交接豁免放行");
    assert_eq!(res["gov_handoff_exemption"], true);
    {
        let conn = store.conn.lock().unwrap();
        let raw: String = conn
            .query_row(
                "SELECT reason FROM task_events \
                 WHERE task_id = 'T-VG-F4A' AND reason_code = 'gov_handoff_exemption'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(envelope["mode"], "gov_handoff_exemption");
        assert!(
            envelope["approval_basis"].as_str().unwrap_or("").contains("主理人批准"),
            "豁免事件必须原子记录审批依据"
        );
        assert_eq!(envelope["missing"], "adjudicator_accepted", "必须记录缺项");
        assert_eq!(envelope["round"], "V-F4A", "必须记录本轮 verdict");
        assert!(
            !envelope["reason"].as_str().unwrap_or("").is_empty(),
            "必须记录豁免理由"
        );
        assert!(
            !envelope["actor"].as_str().unwrap_or("").is_empty(),
            "必须记录 actor"
        );
        assert!(
            envelope["gate_boundary_event_id"].as_i64().is_some(),
            "必须记录界线事件引用"
        );
    }
}

/// F4 反例：本次 review 晚于界线 → E_EXEMPTION_NOT_ELIGIBLE（越权豁免）。
#[test]
fn test_f4_exemption_rejects_post_boundary_review() {
    let (_dir, store, ws_id, _sha) = seed_trusted_archive("T-VG-F4B");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        // verdict 与 review 进入均在界线之后（新轮次必须完整链）
        insert_gate_verdict_at(&conn, "V-F4B", "T-VG-F4B", "pass", 1_700_000_200.0);
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F4B", "V-F4B", "he-f4b-1", "req-f4b-1", 1_700_000_210.0, 100,
        );
        insert_review_entry(&conn, "T-VG-F4B", 1_700_000_190.0, 90);
    }
    seed_reviewer_lease(&store, "T-VG-F4B", "tok-f4b", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F4B", "lease_token": "tok-f4b", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "主理人批准",
                    "reason": "界线后新轮次想跳过交接",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_EXEMPTION_NOT_ELIGIBLE",
        "界线后 review 不得豁免（须完整正式交接链）"
    );
    assert_no_gate_writes(&store, "T-VG-F4B");
}

/// F4 反例：审批依据为空 → E_EXEMPTION_INVALID（伪造/不完整）。
#[test]
fn test_f4_exemption_invalid_params() {
    let (_dir, store, ws_id, _sha) = seed_trusted_archive("T-VG-F4C");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict(&conn, "V-F4C", "T-VG-F4C", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F4C", "V-F4C", "he-f4c-1", "req-f4c-1", 1700000050.0, 50,
        );
        insert_review_entry(&conn, "T-VG-F4C", 1700000040.0, 40);
    }
    seed_reviewer_lease(&store, "T-VG-F4C", "tok-f4c", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F4C", "lease_token": "tok-f4c", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "   ",
                    "reason": "空审批依据",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_EXEMPTION_INVALID",
        "空 approval_basis 必须拒绝（伪造/不完整）"
    );
    assert_no_gate_writes(&store, "T-VG-F4C");
}

/// F4 反例：任务无 workspace 绑定（界线未知）→ E_GATE_BOUNDARY_UNKNOWN。
#[test]
fn test_f4_exemption_no_workspace() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-F4D", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-F4D", "tok-f4d", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-F4D", "T-VG-F4D", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F4D", "V-F4D", "he-f4d-1", "req-f4d-1", 1700000050.0, 50,
        );
    }
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F4D", "lease_token": "tok-f4d", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "主理人批准",
                    "reason": "无绑定任务想豁免",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_GATE_BOUNDARY_UNKNOWN",
        "无 workspace 绑定（界线未知）必须拒绝豁免"
    );
    assert_no_gate_writes(&store, "T-VG-F4D");
}

/// N4 反例：有唯一 workspace 绑定但界线事件尚未落账（workspace 未首启）→
/// 豁免资格第 4 步界线未知 → E_GATE_BOUNDARY_UNKNOWN（与「无绑定」反例互补，
/// 覆盖「有绑定但无界线」分支；豁免本身不触发首启）。
#[test]
fn test_f4_exemption_no_gate_boundary() {
    // seed_trusted_archive 建 workspace + 绑定，但不预插 gov_gate_boundary
    let (_dir, store, _ws_id, _sha) = seed_trusted_archive("T-VG-F4E");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-F4E", "T-VG-F4E", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-F4E", "V-F4E", "he-f4e-1", "req-f4e-1", 1700000050.0, 50,
        );
        insert_review_entry(&conn, "T-VG-F4E", 1700000040.0, 40);
    }
    seed_reviewer_lease(&store, "T-VG-F4E", "tok-f4e", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F4E", "lease_token": "tok-f4e", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "主理人批准",
                    "reason": "有绑定但界线未落账时申请豁免",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_GATE_BOUNDARY_UNKNOWN",
        "有绑定但无界线事件时必须拒绝豁免（界线未知）"
    );
    assert_no_gate_writes(&store, "T-VG-F4E");
    // 豁免不得触发界线首启（界线仍不存在）
    {
        let conn = store.conn.lock().unwrap();
        let boundary_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE reason_code = 'gov_gate_boundary'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(boundary_count, 0, "豁免请求不得触发界线首启");
    }
}

// ===========================================================================
// R2 整改 N1（fix_defect S-844966aee5668cdd276916e9，来源 verdict
// V-727510f3e4dbdb54b2fbbe75）：豁免/waiver 凭据 apply 后恢复 close 死锁——
// 非链凭据 apply 时同事务留存 review_chain_basis（mode=gov_handoff_exemption /
// verdict_waiver），require_applied_chain_recheck 识别并复核对应事件在账。
// 正例：豁免/waiver apply→close 全链路 closed；反例：豁免事件缺失/被篡改时
// 结构化拒绝（E_REVIEW_CHAIN_BASIS_MISSING，状态停留 applied）。
// ===========================================================================

/// N1 正例：界线前缺历史交接豁免 apply → applied→close 复核 basis 与豁免事件
/// 在账 → closed（豁免收敛目的达成，状态机不再死锁）。
#[test]
fn test_n1_exemption_apply_then_close_roundtrip() {
    let (_dir, store, ws_id, _sha) = seed_trusted_archive("T-VG-N1A");
    {
        let conn = store.conn.lock().unwrap();
        // 预插界线（语义等同首个严格迁移触发）
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        // verdict/review 进入均在界线前 + 只有 reviewer_pass（缺历史交接）
        insert_gate_verdict(&conn, "V-N1A", "T-VG-N1A", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-N1A", "V-N1A", "he-n1a-1", "req-n1a-1", 1700000050.0, 50,
        );
        insert_review_entry(&conn, "T-VG-N1A", 1700000040.0, 40);
    }
    seed_reviewer_lease(&store, "T-VG-N1A", "tok-n1a", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-N1A", "lease_token": "tok-n1a", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "主理人批准：REQ15 界线前存量任务批次豁免",
                    "reason": "历史任务无 adjudicator_accepted 交接要求",
                },
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "界线前缺历史交接豁免 apply 放行");
    // apply 同事务留存 basis（mode=gov_handoff_exemption）+ 豁免事件
    {
        let conn = store.conn.lock().unwrap();
        let basis_raw: String = conn
            .query_row(
                "SELECT reason FROM task_events \
                 WHERE task_id = 'T-VG-N1A' AND reason_code = 'review_chain_basis' \
                 ORDER BY event_id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let basis: serde_json::Value = serde_json::from_str(&basis_raw).unwrap();
        assert_eq!(basis["mode"], "gov_handoff_exemption", "豁免 apply 必须留存 basis");
        assert_eq!(basis["round"], "V-N1A", "basis 必须绑定本轮 verdict");
    }
    // applied→close：复核 basis 与豁免事件在账 → closed
    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N1A", "lease_token": "tok-n1a", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "closed", "豁免 apply 后恢复 close 必须放行（N1 死锁消除）");
    {
        let conn = store.conn.lock().unwrap();
        let (exemption_events, closed_events): (i64, i64) = conn
            .query_row(
                "SELECT \
                    (SELECT COUNT(*) FROM task_events WHERE task_id = 'T-VG-N1A' \
                     AND reason_code = 'gov_handoff_exemption'), \
                    (SELECT COUNT(*) FROM task_events WHERE task_id = 'T-VG-N1A' \
                     AND reason_code = 'closed')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(exemption_events, 1, "豁免事件须保持恰 1 条");
        assert_eq!(closed_events, 1, "close 须落账");
    }
}

/// N1 反例：豁免 apply 后豁免事件被删除（ledger 篡改）→ 恢复 close 复核
/// basis 声明豁免但事件缺失 → E_REVIEW_CHAIN_BASIS_MISSING（结构化拒绝，
/// 状态停留 applied）。
#[test]
fn test_n1_exemption_close_rejects_when_exemption_event_missing() {
    let (_dir, store, ws_id, _sha) = seed_trusted_archive("T-VG-N1B");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict(&conn, "V-N1B", "T-VG-N1B", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-N1B", "V-N1B", "he-n1b-1", "req-n1b-1", 1700000050.0, 50,
        );
        insert_review_entry(&conn, "T-VG-N1B", 1700000040.0, 40);
    }
    seed_reviewer_lease(&store, "T-VG-N1B", "tok-n1b", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N1B", "lease_token": "tok-n1b", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "主理人批准",
                    "reason": "历史任务无 adjudicator_accepted 交接要求",
                },
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM task_events WHERE task_id = 'T-VG-N1B' \
             AND reason_code = 'gov_handoff_exemption'",
            [],
        )
        .unwrap();
    }
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N1B", "lease_token": "tok-n1b", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_BASIS_MISSING",
        "basis 声明豁免但豁免事件缺失时 close 必须结构化拒绝（N1）"
    );
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-VG-N1B'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "applied", "复核拒绝后状态不得变化");
    }
}

/// N1 反例：豁免事件被替换为其他轮次（round 与 basis 不一致）→ 恢复 close
/// 复核轮次不符 → E_REVIEW_CHAIN_BASIS_MISSING。
#[test]
fn test_n1_exemption_close_rejects_when_round_mismatch() {
    let (_dir, store, ws_id, _sha) = seed_trusted_archive("T-VG-N1C");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.0_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict(&conn, "V-N1C", "T-VG-N1C", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-N1C", "V-N1C", "he-n1c-1", "req-n1c-1", 1700000050.0, 50,
        );
        insert_review_entry(&conn, "T-VG-N1C", 1700000040.0, 40);
    }
    seed_reviewer_lease(&store, "T-VG-N1C", "tok-n1c", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N1C", "lease_token": "tok-n1c", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "主理人批准",
                    "reason": "历史任务无 adjudicator_accepted 交接要求",
                },
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    {
        let conn = store.conn.lock().unwrap();
        // 篡改豁免事件 envelope：轮次换成另一 verdict
        conn.execute(
            "UPDATE task_events SET reason = ?2 \
             WHERE task_id = 'T-VG-N1C' AND reason_code = 'gov_handoff_exemption'",
            params![
                "T-VG-N1C",
                serde_json::json!({
                    "mode": "gov_handoff_exemption",
                    "approval_basis": "主理人批准",
                    "actor": "attacker",
                    "round": "V-OTHER-ROUND",
                    "missing": "adjudicator_accepted",
                    "reason": "被替换的豁免",
                    "gate_boundary_event_id": 1,
                })
                .to_string(),
            ],
        )
        .unwrap();
    }
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N1C", "lease_token": "tok-n1c", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_BASIS_MISSING",
        "豁免事件轮次与 basis 不一致时 close 必须结构化拒绝（N1）"
    );
}

/// N1 正例（waiver 路径）：最新 BLOCKED + 显式 verdict_waiver apply →
/// applied→close 复核 basis 与 waiver 事件在账 → closed（F2 后新进入死锁类
/// 的场景同样闭环）。
#[test]
fn test_n1_waiver_apply_then_close_roundtrip() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-N1D", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-N1D", "tok-n1d", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        // 旧 PASS 未消费 + 完整链；最新 verdict BLOCKED（F2 后落 waiver 分支）
        insert_gate_verdict(&conn, "V-N1D-OLD", "T-VG-N1D", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-N1D", "V-N1D-OLD", "he-n1d-1", "req-n1d-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-N1D", "he-n1d-2", "req-n1d-2", 1700000200.0, 200);
        insert_gate_verdict_at(&conn, "V-N1D-BLOCK", "T-VG-N1D", "block", 1700000300.0);
    }
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-N1D", "lease_token": "tok-n1d", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: waiver apply then close roundtrip"},
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "显式 waiver apply 放行");
    {
        let conn = store.conn.lock().unwrap();
        let basis_raw: String = conn
            .query_row(
                "SELECT reason FROM task_events \
                 WHERE task_id = 'T-VG-N1D' AND reason_code = 'review_chain_basis' \
                 ORDER BY event_id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let basis: serde_json::Value = serde_json::from_str(&basis_raw).unwrap();
        assert_eq!(basis["mode"], "verdict_waiver", "waiver apply 必须留存 basis");
        assert_eq!(
            basis["waiver_reason"], "unit-test: waiver apply then close roundtrip",
            "basis 必须留存豁免理由供 close 复核"
        );
    }
    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N1D", "lease_token": "tok-n1d", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "closed", "waiver apply 后恢复 close 必须放行（N1 死锁消除）");
}

/// N1 反例（waiver 路径）：waiver apply 后豁免事件被删除 → 恢复 close 复核
/// basis 声明 waiver 但事件缺失/理由不符 → E_REVIEW_CHAIN_BASIS_MISSING。
#[test]
fn test_n1_waiver_close_rejects_when_waiver_event_missing() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-N1E", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-N1E", "tok-n1e", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-N1E", "T-VG-N1E", "pass");
        insert_completed_adjudicator_returned_chain(
            &conn, "T-VG-N1E", "V-N1E", "S-VG-N1E-FIX", 1,
        );
    }
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-N1E", "lease_token": "tok-n1e", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: waiver event tamper negative"},
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM task_events WHERE task_id = 'T-VG-N1E' \
             AND reason_code = 'verdict_waiver'",
            [],
        )
        .unwrap();
    }
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N1E", "lease_token": "tok-n1e", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_BASIS_MISSING",
        "basis 声明 waiver 但豁免事件缺失时 close 必须结构化拒绝（N1）"
    );
}

/// N3 反例：任务存在 >1 条 workspace 绑定（异常态；live schema 以 task_id 为
/// 主键、daemon 写路径仅单条不可变绑定，多绑定仅 legacy/直 seed 数据可达）→
/// 证据门禁可信根未知必须结构化拒绝（E_WORKSPACE_BINDING_AMBIGUOUS，
/// fail-closed 纵深防御，不再静默跳过校验）。
#[test]
fn test_n3_multi_workspace_binding_rejected() {
    let (_dir, store, ws_id, _sha) = seed_trusted_archive("T-VG-N3A");
    {
        let conn = store.conn.lock().unwrap();
        // 模拟异常态：去主键重建绑定表并写第二条绑定
        conn.execute("DROP TABLE task_workspace_bindings", []).unwrap();
        conn.execute(
            "CREATE TABLE task_workspace_bindings (
                task_id TEXT NOT NULL,
                workspace_id INTEGER NOT NULL,
                workspace_binding_id TEXT NOT NULL,
                workspace_capture_id TEXT NOT NULL,
                created_by TEXT NOT NULL,
                authoritative_created_at TEXT NOT NULL
            )",
            [],
        )
        .unwrap();
        for binding_id in ["tb-r2-n3a-1", "tb-r2-n3a-2"] {
            conn.execute(
                "INSERT INTO task_workspace_bindings \
                 (task_id, workspace_id, workspace_binding_id, workspace_capture_id, \
                  created_by, authoritative_created_at) \
                 VALUES ('T-VG-N3A', ?1, ?2, 'cap-r2-T-VG-N3A', 'test', ?3)",
                params![ws_id, binding_id, 1_700_000_000.0_f64],
            )
            .unwrap();
        }
        // 完整链：让 apply 走到 prepare_round_evidence_gate 的可信根解析
        insert_gate_verdict(&conn, "V-N3A", "T-VG-N3A", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-N3A", "V-N3A", "he-n3a-1", "req-n3a-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-N3A", "he-n3a-2", "req-n3a-2", 1700000200.0, 200);
    }
    seed_reviewer_lease(&store, "T-VG-N3A", "tok-n3a", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N3A", "lease_token": "tok-n3a", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_WORKSPACE_BINDING_AMBIGUOUS",
        "多绑定必须结构化拒绝（N3 fail-closed，不得静默跳过证据门禁）"
    );
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-VG-N3A'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "review", "拒绝后状态不得变化");
        let applied_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events \
                 WHERE task_id = 'T-VG-N3A' AND reason_code IN ('applied', 'review_chain_basis')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(applied_events, 0, "拒绝路径不得写状态迁移/basis 事件");
    }
}

/// N3 反例（豁免路径）：多绑定 + 缺历史交接 + 显式豁免 → 豁免资格第 3 步
/// 可信根解析同样 fail-closed（E_WORKSPACE_BINDING_AMBIGUOUS，不再退回
/// E_GATE_BOUNDARY_UNKNOWN 的「静默不激活」形态）。
#[test]
fn test_n3_multi_workspace_binding_exemption_rejected() {
    let (_dir, store, ws_id, _sha) = seed_trusted_archive("T-VG-N3B");
    {
        let conn = store.conn.lock().unwrap();
        conn.execute("DROP TABLE task_workspace_bindings", []).unwrap();
        conn.execute(
            "CREATE TABLE task_workspace_bindings (
                task_id TEXT NOT NULL,
                workspace_id INTEGER NOT NULL,
                workspace_binding_id TEXT NOT NULL,
                workspace_capture_id TEXT NOT NULL,
                created_by TEXT NOT NULL,
                authoritative_created_at TEXT NOT NULL
            )",
            [],
        )
        .unwrap();
        for binding_id in ["tb-r2-n3b-1", "tb-r2-n3b-2"] {
            conn.execute(
                "INSERT INTO task_workspace_bindings \
                 (task_id, workspace_id, workspace_binding_id, workspace_capture_id, \
                  created_by, authoritative_created_at) \
                 VALUES ('T-VG-N3B', ?1, ?2, 'cap-r2-T-VG-N3B', 'test', ?3)",
                params![ws_id, binding_id, 1_700_000_000.0_f64],
            )
            .unwrap();
        }
        // 缺历史交接（只有 reviewer_pass）+ 界线前 review → 链失败落豁免资格判定
        insert_gate_verdict(&conn, "V-N3B", "T-VG-N3B", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-N3B", "V-N3B", "he-n3b-1", "req-n3b-1", 1700000050.0, 50,
        );
        insert_review_entry(&conn, "T-VG-N3B", 1700000040.0, 40);
    }
    seed_reviewer_lease(&store, "T-VG-N3B", "tok-n3b", 1, "agent-r", "sess-r", "model-r");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N3B", "lease_token": "tok-n3b", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "主理人批准",
                    "reason": "多绑定异常态下申请豁免",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_WORKSPACE_BINDING_AMBIGUOUS",
        "多绑定时豁免资格判定同样 fail-closed（N3）"
    );
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-VG-N3B'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "review", "拒绝后状态不得变化");
    }
}

/// F1 夹具辅助：读任务绑定可信根下证据文件的绝对路径（测试用）。
fn dir_path_of(store: &TaskCollabStore, task_id: &str) -> String {
    let conn = store.conn.lock().unwrap();
    let root: String = conn
        .query_row(
            "SELECT w.root_path FROM workspaces w \
             JOIN task_workspace_bindings b ON b.workspace_id = w.id \
             WHERE b.task_id = ?1",
            params![task_id],
            |r| r.get(0),
        )
        .unwrap();
    let evidence = std::path::Path::new(&root)
        .join("evidence")
        .join("r2")
        .join("round.md");
    evidence.to_string_lossy().to_string()
}
