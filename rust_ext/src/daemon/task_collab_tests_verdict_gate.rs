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
    // R1-B（AC-B1）收紧：最新 verdict 有效投影为 BLOCKED 时本轮验收未通过，
    // 显式非空 waiver 不覆盖最新否决——同一夹具两种请求均 E_VERDICT_REQUIRED，
    // 两种失败后状态仍 review，assignment/业务事件/审计/豁免记录零部分成功。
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
    let baseline = snapshot_task_writes(&store, "T-VG-C");

    // 1) 无 waiver 直达 close → E_VERDICT_REQUIRED（写前拒绝）
    let err = store
        .handle_task_close(
            peer.clone(),
            &serde_json::json!({"task_id": "T-VG-C", "lease_token": "tok-vgc", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_VERDICT_REQUIRED", "block verdict 不得放行 close");
    assert_close_reject_no_partial_success(&store, "T-VG-C", baseline);

    // 2) 同一 BLOCKED 夹具 + 显式非空 waiver → 仍 E_VERDICT_REQUIRED
    //    （AC-B1：waiver 不覆盖最新否决，不得借道放行）
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-C", "lease_token": "tok-vgc", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: review direct close waiver"},
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, "E_VERDICT_REQUIRED", "显式豁免不得覆盖最新 BLOCKED 结论");
    assert_close_reject_no_partial_success(&store, "T-VG-C", baseline);
}

/// AC-1（R1-C）：任务业务事件写写快照——事件总数 + assignment 类事件数（事件投影为准）。
fn snapshot_task_writes(store: &TaskCollabStore, task_id: &str) -> (i64, i64) {
    let conn = store.conn.lock().unwrap();
    let count = |sql: &str| -> i64 {
        conn.query_row(sql, params![task_id], |r| r.get(0)).unwrap()
    };
    (
        count("SELECT COUNT(*) FROM task_events WHERE task_id = ?1"),
        count(
            "SELECT COUNT(*) FROM task_events \
             WHERE task_id = ?1 AND reason_code LIKE 'assignment%'",
        ),
    )
}

/// AC-1：拒绝路径无部分成功——状态仍 review、无豁免/迁移类业务事件落账，
/// 且事件总数与 assignment 事件数均等于快照值。
fn assert_close_reject_no_partial_success(
    store: &TaskCollabStore,
    task_id: &str,
    baseline: (i64, i64),
) {
    assert_no_gate_writes(store, task_id);
    assert_eq!(
        snapshot_task_writes(store, task_id),
        baseline,
        "拒绝路径必须零部分成功（事件计数不变）"
    );
}

#[test]
fn test_task_close_waiver_allows_direct_close_without_any_verdict() {
    // AC-1 正例（R1-C）：无任何 verdict 投影 + 显式合法 waiver → 允许
    // review→closed 直达（legacy 逃生口保持不变）；waiver 与 closed 事件
    // 各恰 1 条，单次落账不重复写。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-C-OK", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-C-OK", "tok-vgco", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        let verdicts: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_verdict_events WHERE task_id = 'T-VG-C-OK'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(verdicts, 0, "正例夹具不得携带任何 verdict 投影");
    }

    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-C-OK", "lease_token": "tok-vgco", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: legal waiver direct close"},
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "closed");
    assert_eq!(res["verdict_waived"], true);
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-VG-C-OK'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "closed");
        // 单次落账核验：waiver 与 closed 事件各恰 1 条（一条 SQL 同时计数）
        let (waiver_events, closed_events): (i64, i64) = conn
            .query_row(
                "SELECT \
                 SUM(reason_code = 'verdict_waiver' \
                     AND reason LIKE '%legal waiver direct close%'), \
                 SUM(reason_code = 'closed') \
                 FROM task_events WHERE task_id = 'T-VG-C-OK'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(waiver_events, 1, "waiver 事件必须恰 1 条（单次落账）");
        assert_eq!(closed_events, 1, "closed 事件必须恰 1 条（单次落账）");
    }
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

// R1-A 拆分（REQ-15 · T-1797501978381-35510a73）：受控证据域与豁免/恢复域
// 测试分别拆至 task_collab_tests_gate_evidence.rs /
// task_collab_tests_gate_waiver.rs，经 `use super::*` 共用本模块夹具
// （insert_gate_verdict_at / insert_gate_verdict / insert_role_handoff_event /
// insert_reviewer_pass_handoff / insert_adjudicator_accepted_handoff /
// assert_no_gate_writes 等），行为零变化。
#[path = "task_collab_tests_gate_evidence.rs"]
mod gate_evidence;
#[path = "task_collab_tests_gate_waiver.rs"]
mod gate_waiver;
