//! R2-SPLIT · REQ-15 · T-1797982714315-0c5ed3c2：自 task_collab_tests_evidence_pin_cases.rs
//! L961 起按行区间原样迁入 R2-RECEIPT 两个辅助函数（r2case_insert_block_verdict、
//! r2case_growth_snapshot）与三项回执测试，断言零改写；本文件由 evidence_pin_cases 的 receipts 子模块挂载。

use super::*;

// =====================================================================
// R2-RECEIPT（S-1797816971923-bead3a0c）：业务回执信封与精确重放门禁
// =====================================================================

/// R2-RECEIPT 夹具：带 findings 的 block verdict（reviewer_blocked 整改退回
/// 用；r2case_insert_verdict 固定 findings='[]'，blocked 语义要求非空数组）。
#[allow(clippy::too_many_arguments)]
fn r2case_insert_block_verdict(
    conn: &Connection,
    verdict_id: &str,
    task_id: &str,
    submitted_at: f64,
    reviewer_identity: &Value,
    ws_id: i64,
    step_id: &str,
    findings: &Value,
) {
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, \
          phase, reviewer_identity, clause_results, findings, overall, attestation, \
          submitted_at, normalization_version, normalization_rules_hash, step_id, \
          snapshot_id, view_manifest_hash, workspace_id) \
         VALUES (?1, ?2, ?3, 1, 'sha256:tc', 'blind_first_pass', ?4, '[]', ?5, 'block', \
                 'attested', ?6, 'verdict-normalization/v1', 'sha256:vg-norm', \
                 ?7, 'snap-r2case', 'sha256:view', ?8)",
        params![
            verdict_id,
            task_id,
            format!("TC-{task_id}"),
            reviewer_identity.to_string(),
            findings.to_string(),
            submitted_at,
            step_id,
            ws_id,
        ],
    )
    .unwrap();
}

/// R2-RECEIPT 夹具：零增量核对的六元计数快照（handoff/reported 事件、
/// fix_defect 步骤、assignment 物理行、钉扎、归属）。
fn r2case_growth_snapshot(store: &TaskCollabStore, task_id: &str) -> [i64; 6] {
    let conn = store.conn.lock().unwrap();
    let event_count = |reason_code: &str| -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM task_events \
             WHERE task_id = ?1 AND reason_code = ?2",
            params![task_id, reason_code],
            |r| r.get(0),
        )
        .unwrap()
    };
    [
        event_count("handoff_structured"),
        event_count("reported"),
        conn.query_row(
            "SELECT COUNT(*) FROM task_steps \
             WHERE task_id = ?1 AND action = 'fix_defect'",
            params![task_id],
            |r| r.get(0),
        )
        .unwrap(),
        conn.query_row(
            "SELECT COUNT(*) FROM task_assignments WHERE task_id = ?1",
            params![task_id],
            |r| r.get(0),
        )
        .unwrap(),
        event_count("evidence_pinned"),
        event_count("evidence_attributed"),
    ]
}

/// R2-RECEIPT-1：report 侧 X5 业务指纹端到端（真实 handle_task_report 写入）。
///
/// 同 request_id 单独翻转 success / 更改 changes 明细 → E_REQUEST_ID_REUSE_MISMATCH；
/// 规范等价输入（对象键序不同）复用原结果；凭据（lease_token/fencing_counter）
/// 与外层 HTTP id 不进业务载荷（回执信封键集恰好等于业务字段）。
#[test]
fn test_case_report_receipt_fingerprint_replay_matrix() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-RCP1", "in_progress", true);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        // 变更归属白名单：seed 步骤 target_file 为空，带 changes 的 report 前
        // 先为步骤绑定声明白名单（夹具数据准备，非预期事件手工插入）。
        conn.execute(
            "UPDATE task_steps SET target_file = ?2 WHERE id = ?1",
            params![
                "T-CASE-RCP1-s1",
                "rust_ext/src/daemon/task_collab_lifecycle.rs"
            ],
        )
        .unwrap();
    }
    let changes = serde_json::json!([
        {
            "file_path": "rust_ext/src/daemon/task_collab_lifecycle.rs",
            "hash_before": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "hash_after": "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "diff": "- old\n+ new",
        }
    ]);
    let report = serde_json::json!({
        "task_id": "T-CASE-RCP1", "step_id": "T-CASE-RCP1-s1",
        "summary": "case rcp1 report", "success": true,
        "snapshot_id": "snap-case-rcp1",
        "evidence_path": "evidence/r2/round.md",
        "evidence_hash": format!("sha256:{sha}"),
        "request_id": "req-case-rcp1",
        "changes": changes,
        "identity": r2case_identity("executor"),
        "agent_session_id": "r2case-sess",
        // 凭据入参：report 不消费 lease，但必须证明凭据不进业务回执载荷。
        "lease_token": "tok-case-rcp1-credential",
        "fencing_counter": 7,
    });
    let first = store.handle_task_report(peer.clone(), &report).unwrap();
    assert_eq!(first["status"], "review");
    assert_eq!(
        first["change_ids"].as_array().map(|a| a.len()),
        Some(1),
        "首写携带 change_audit 产物"
    );
    assert_eq!(r2case_pin_count(&store, "T-CASE-RCP1"), 1, "首写钉扎 v1");

    // 回执信封键集恰好等于业务字段：凭据（lease_token/fencing_counter）、
    // identity、agent_session_id 等非业务载荷一律不入信封（外层 HTTP id 在
    // store 层不存在，同理不可能入载荷）。
    let envelope: Value = {
        let conn = store.conn.lock().unwrap();
        let raw: String = conn
            .query_row(
                "SELECT reason FROM task_events \
                 WHERE task_id = 'T-CASE-RCP1' AND reason_code = 'reported' \
                 ORDER BY event_id ASC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&raw).unwrap()
    };
    let mut envelope_keys: Vec<&str> =
        envelope.as_object().unwrap().keys().map(|s| s.as_str()).collect();
    envelope_keys.sort();
    assert_eq!(
        envelope_keys,
        vec!["changes", "cw_receipt_envelope", "result", "success", "summary"],
        "回执信封只含业务字段，凭据与外层 HTTP id 不入载荷"
    );
    assert_eq!(envelope["success"], true);
    let mut result_keys: Vec<&str> = envelope["result"]
        .as_object()
        .unwrap()
        .keys()
        .map(|s| s.as_str())
        .collect();
    result_keys.sort();
    assert_eq!(
        result_keys,
        vec![
            "assignment_id",
            "change_ids",
            "completed_assignment_ids",
            "remediation_step_id",
            "status"
        ],
        "result 恰为五个业务结果字段"
    );

    // 同 request_id 同载荷 → 精确重放：复用原结果（含 change_ids），零增量。
    let replay = store.handle_task_report(peer.clone(), &report).unwrap();
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["status"], first["status"]);
    assert_eq!(replay["change_ids"], first["change_ids"]);
    assert_eq!(
        replay["completed_assignment_ids"],
        first["completed_assignment_ids"]
    );
    assert_eq!(replay["assignment_id"], first["assignment_id"]);
    assert_eq!(r2case_pin_count(&store, "T-CASE-RCP1"), 1, "重放零钉扎");
    let reported_events: i64 = {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM task_events \
             WHERE task_id = 'T-CASE-RCP1' AND reason_code = 'reported'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(reported_events, 1, "重放不追加 reported 事件");

    // 单独翻转 success → 结构化拒绝。
    let mut flipped = report.clone();
    flipped["success"] = Value::Bool(false);
    let err = store.handle_task_report(peer.clone(), &flipped).unwrap_err();
    assert_eq!(
        err.code, "E_REQUEST_ID_REUSE_MISMATCH",
        "单独翻转 success 拒绝"
    );

    // 单独更改 changes 明细 → 结构化拒绝。
    let mut altered = report.clone();
    altered["changes"][0]["hash_after"] =
        Value::String("sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc".into());
    let err = store.handle_task_report(peer.clone(), &altered).unwrap_err();
    assert_eq!(
        err.code, "E_REQUEST_ID_REUSE_MISMATCH",
        "更改 changes 明细拒绝"
    );
    assert_eq!(r2case_pin_count(&store, "T-CASE-RCP1"), 1, "拒绝零钉扎");

    // 规范等价输入（对象键序不同、省略凭据入参）→ 复用原结果：凭据不参与
    // 业务指纹，changes 键序不参与 Value 相等比较。
    let equivalent = serde_json::json!({
        "task_id": "T-CASE-RCP1", "step_id": "T-CASE-RCP1-s1",
        "summary": "case rcp1 report", "success": true,
        "snapshot_id": "snap-case-rcp1",
        "evidence_path": "evidence/r2/round.md",
        "evidence_hash": format!("sha256:{sha}"),
        "request_id": "req-case-rcp1",
        "changes": [
            {
                "diff": "- old\n+ new",
                "hash_after": "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "hash_before": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "file_path": "rust_ext/src/daemon/task_collab_lifecycle.rs"
            }
        ],
        "identity": r2case_identity("executor"),
        "agent_session_id": "r2case-sess",
    });
    let replay2 = store.handle_task_report(peer, &equivalent).unwrap();
    assert_eq!(replay2["replayed"], true, "规范等价输入复用原结果");
    assert_eq!(replay2["change_ids"], first["change_ids"]);
    assert_eq!(r2case_pin_count(&store, "T-CASE-RCP1"), 1, "等价重放零钉扎");
}

/// R2-RECEIPT-2：真实整改退回（reviewer_blocked）回执信封与精确重放。
///
/// 首写 status 必须是 in_progress（整改退回真实 next_status，修复 ?2,?2 缺陷）；
/// 重放核原 event_id/status/request_id/remediation_step_id/assignment_id/
/// completed_assignment_ids，除 replayed 标记外原业务结果一致；失败/重试零增量
/// （不多写事件/整改/归属/pin/assignment）；租约与 fencing 不放宽；旧式歧义
/// 记录结构化拒绝（旧行为手工插入仅模拟升级前历史数据，首写全走真实 handoff）。
#[test]
fn test_case_handoff_remediation_return_receipt_replay() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-RCP2", "review", true);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let findings = serde_json::json!([
        {"finding_id": "F-RCP2", "severity": "major", "title": "receipt gap"}
    ]);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        r2case_insert_block_verdict(
            &conn,
            "V-CASE-RCP2",
            "T-CASE-RCP2",
            1_700_000_200.0,
            &r2case_identity("reviewer"),
            ws_id,
            "T-CASE-RCP2-s1",
            &findings,
        );
    }
    r2case_seed_lease(&store, "T-CASE-RCP2", ws_id, "tok-case-rcp2", 1, "reviewer");
    // 整改退回会为 remediation step 绑定当前 Executor Role Contract。
    r2case_seed_executor_role_contract(&store, "T-CASE-RCP2", ws_id);
    let handoff = serde_json::json!({
        "task_id": "T-CASE-RCP2", "from_role": "reviewer", "outcome": "reviewer_blocked",
        "next_role": "executor", "next_action": "原地整改", "reason": "case rcp2 blocked",
        "independence_requirement": "not_required", "request_id": "req-case-rcp2-1",
        "step_id": "T-CASE-RCP2-s1", "report_request_id": "req-case-rcp2-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-rcp2", "fencing_counter": 1,
    });
    let first = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(first["replayed"], false);
    assert_eq!(
        first["status"], "in_progress",
        "整改退回首写 status 必须是 in_progress（修复 ?2,?2）"
    );
    assert!(
        first["remediation_step_id"].as_str().is_some(),
        "整改退回产出 remediation step"
    );
    assert!(
        first["assignment_id"].as_str().is_some(),
        "整改退回排入唯一 executor assignment"
    );
    assert!(
        first["completed_assignment_ids"].is_array(),
        "回执携带 completed_assignment_ids 终值"
    );

    // 旧式历史行（信封出现前）：base 与当前请求一致/歧义两种。手工插入仅
    // 模拟升级前历史数据；本测试的业务首写全部走真实 handoff。
    let legacy_handoff_id = format!(
        "he-{}",
        &sha256_hex(format!("{}:{}", "T-CASE-RCP2", "req-case-rcp2-legacy-ok").as_bytes())[..24]
    );
    let legacy_base = serde_json::json!({
        "task_id": "T-CASE-RCP2",
        "from_role": "reviewer",
        "outcome": "reviewer_blocked",
        "target_role": "executor",
        "next_role": "executor",
        "next_action": "原地整改",
        "reason": "case rcp2 legacy",
        "independence_requirement": "not_required",
        "request_id": "req-case-rcp2-legacy-ok",
        "step_id": "T-CASE-RCP2-s1",
        "report_request_id": "req-case-rcp2-report",
        "evidence_path": "evidence/r2/round.md",
        "evidence_hash": format!("sha256:{sha}"),
        "fencing_counter": 1,
        "source_role": "reviewer",
        "handoff_event_id": legacy_handoff_id,
    });
    {
        let conn = store.conn.lock().unwrap();
        // 旧式行 A：base 一致、无回执标记 → 未携带改版声明时兼容重放。
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              agent_session_id, role, monotonic_seq, authoritative_timestamp, \
              evidence_path, evidence_hash, snapshot_id) \
             VALUES ('T-CASE-RCP2', 'review', 'in_progress', 'handoff_structured', ?1, \
                     '1000', 'r2case-sess', 'reviewer', 990, 1700000100.0, \
                     'evidence/r2/round.md', ?2, '')",
            params![legacy_base.to_string(), format!("sha256:{sha}")],
        )
        .unwrap();
        // 旧式行 B：同形 base 但 reason 歧义 → 结构化拒绝。
        let mut ambiguous = legacy_base.clone();
        ambiguous["request_id"] = Value::String("req-case-rcp2-legacy-bad".into());
        ambiguous["reason"] = Value::String("legacy tampered reason".into());
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              agent_session_id, role, monotonic_seq, authoritative_timestamp, \
              evidence_path, evidence_hash, snapshot_id) \
             VALUES ('T-CASE-RCP2', 'review', 'in_progress', 'handoff_structured', ?1, \
                     '1000', 'r2case-sess', 'reviewer', 991, 1700000100.0, \
                     'evidence/r2/round.md', ?2, '')",
            params![ambiguous.to_string(), format!("sha256:{sha}")],
        )
        .unwrap();
    }
    let baseline = r2case_growth_snapshot(&store, "T-CASE-RCP2");

    // 同 request_id 同载荷重放：全字段复用，零增量。
    let replay = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["event_id"], first["event_id"], "重放核原 event_id");
    assert_eq!(
        replay["status"], first["status"],
        "重放核原 status（in_progress）"
    );
    assert_eq!(replay["request_id"], first["request_id"]);
    assert_eq!(replay["remediation_step_id"], first["remediation_step_id"]);
    assert_eq!(replay["assignment_id"], first["assignment_id"]);
    assert_eq!(
        replay["completed_assignment_ids"],
        first["completed_assignment_ids"]
    );
    assert_eq!(
        r2case_growth_snapshot(&store, "T-CASE-RCP2"),
        baseline,
        "重放零增量（事件/整改/归属/pin/assignment 全不增）"
    );

    // fencing 不放宽：错 fencing 计数 → 租约校验先于重放拒绝。
    let mut stale_fencing = handoff.clone();
    stale_fencing["fencing_counter"] = Value::Number(serde_json::Number::from(2));
    let err = store
        .handle_task_handoff(peer.clone(), &stale_fencing)
        .unwrap_err();
    assert_eq!(err.code, "E_LEASE_FENCING_STALE", "fencing 不放宽");
    assert_eq!(
        r2case_growth_snapshot(&store, "T-CASE-RCP2"),
        baseline,
        "拒绝零增量"
    );

    // 错租约 token → 拒绝。
    let mut wrong_token = handoff.clone();
    wrong_token["lease_token"] = Value::String("tok-other".into());
    let err = store
        .handle_task_handoff(peer.clone(), &wrong_token)
        .unwrap_err();
    assert_eq!(err.code, "E_LEASE_TOKEN_MISMATCH", "token 不放宽");
    assert_eq!(
        r2case_growth_snapshot(&store, "T-CASE-RCP2"),
        baseline,
        "拒绝零增量"
    );

    // 旧式行 A + 未携带改版声明 → 旧式兼容重放（status 取账本 to_status）。
    let mut legacy_ok = handoff.clone();
    legacy_ok["request_id"] = Value::String("req-case-rcp2-legacy-ok".into());
    legacy_ok["reason"] = Value::String("case rcp2 legacy".into());
    let legacy_replay = store.handle_task_handoff(peer.clone(), &legacy_ok).unwrap();
    assert_eq!(legacy_replay["replayed"], true, "旧式一致记录兼容重放");
    assert_eq!(
        legacy_replay["status"], "in_progress",
        "旧式回执 status 取账本 to_status"
    );
    assert_eq!(
        r2case_growth_snapshot(&store, "T-CASE-RCP2"),
        baseline,
        "旧式兼容重放零增量"
    );

    // 旧式行 A + 携带改版声明 → 信息不足，拒绝（不猜测）。
    let mut legacy_rev = legacy_ok.clone();
    legacy_rev["evidence_revision"] = serde_json::json!({
        "reason": "legacy revision",
        "previous_sha256": format!("sha256:{sha}"),
    });
    let err = store
        .handle_task_handoff(peer.clone(), &legacy_rev)
        .unwrap_err();
    assert_eq!(
        err.code, "E_REQUEST_ID_REUSE_MISMATCH",
        "旧式记录 + 改版声明 → 信息不足拒绝"
    );

    // 旧式行 B：base 歧义 → 拒绝。
    let mut legacy_bad = handoff.clone();
    legacy_bad["request_id"] = Value::String("req-case-rcp2-legacy-bad".into());
    legacy_bad["reason"] = Value::String("legacy tampered reason".into());
    let err = store.handle_task_handoff(peer, &legacy_bad).unwrap_err();
    assert_eq!(
        err.code, "E_REQUEST_ID_REUSE_MISMATCH",
        "旧式歧义记录拒绝"
    );
    assert_eq!(
        r2case_growth_snapshot(&store, "T-CASE-RCP2"),
        baseline,
        "旧式拒绝零增量"
    );
}

/// R2-RECEIPT-3（store 层）：跨轮（业务键不同 → 各自首写，不能凭同证据合并）、
/// 事务失败后同 request_id 真实重试（失败不留下重放状态）、错身份拒绝零增量。
/// HTTP 外层（同/异外层 id、缓存冷热、重启、越过外层去重窗口）由树外隔离
/// RPC 驱动脚本覆盖（证据目录内，不进工作树）。
#[test]
fn test_case_cross_round_and_failed_retry_zero_growth() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-RCP3", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-RCP3",
            "T-CASE-RCP3",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2case_seed_lease(&store, "T-CASE-RCP3", ws_id, "tok-case-rcp3", 1, "reviewer");
    let base = serde_json::json!({
        "task_id": "T-CASE-RCP3", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case rcp3",
        "independence_requirement": "required", "step_id": Value::Null,
        "report_request_id": "req-case-rcp3-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-rcp3", "fencing_counter": 1,
    });
    // 跨轮：业务键不同 → 各自首写（同证据只复用钉扎版本，不合并轮次）。
    let mut a = base.clone();
    a["request_id"] = Value::String("req-case-rcp3-a".into());
    let res_a = store.handle_task_handoff(peer.clone(), &a).unwrap();
    assert_eq!(res_a["replayed"], false);
    let mut b = base.clone();
    b["request_id"] = Value::String("req-case-rcp3-b".into());
    b["reason"] = Value::String("case rcp3 round b".into());
    let res_b = store.handle_task_handoff(peer.clone(), &b).unwrap();
    assert_eq!(res_b["replayed"], false, "不同业务键是新轮次首写");
    assert_ne!(res_a["event_id"], res_b["event_id"], "跨轮各自事件");
    assert_eq!(
        r2case_pin_count(&store, "T-CASE-RCP3"),
        1,
        "同证据复用不重复钉扎"
    );

    // 事务失败：归档对象被追加（读中增长终态）→ 整体拒绝、零增量。
    // 证据已在 a/b 轮钉扎，c 轮走复用路径（不重写归档对象、无尺寸预检），
    // 提交期 TOCTOU 复验发现归档副本哈希漂移 → E_EVIDENCE_ARCHIVE_DRIFT_REJECTED。
    let archive_rel = "evidence-archive/T-CASE-RCP3/v1/evidence/r2/round.md";
    let archive_abs = _dir.path().join(archive_rel);
    let original = std::fs::read(&archive_abs).unwrap();
    let mut grown = original.clone();
    grown.extend_from_slice(b" + appended during read");
    std::fs::write(&archive_abs, &grown).unwrap();
    let mut c = base.clone();
    c["request_id"] = Value::String("req-case-rcp3-c".into());
    c["reason"] = Value::String("case rcp3 round c".into());
    let err = store.handle_task_handoff(peer.clone(), &c).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_ARCHIVE_DRIFT_REJECTED",
        "事务失败整体拒绝（提交期 TOCTOU 漂移检查）"
    );
    let baseline = r2case_growth_snapshot(&store, "T-CASE-RCP3");

    // 失败后还原证据并同 request_id 真实重试：FirstWrite 成功（失败事务
    // 回滚不留重放状态，重试是真实新写）。
    std::fs::write(&archive_abs, &original).unwrap();
    let res_c = store.handle_task_handoff(peer.clone(), &c).unwrap();
    assert_eq!(
        res_c["replayed"], false,
        "事务失败后同 id 重试是真实首写"
    );
    let after_retry = r2case_growth_snapshot(&store, "T-CASE-RCP3");
    assert_eq!(
        after_retry[0] - baseline[0],
        1,
        "重试恰追加一事件"
    );
    assert_eq!(
        after_retry[4], baseline[4],
        "重试复用已钉扎版本，零新增钉扎"
    );

    // 错身份（session 不同）→ 租约 holder 校验拒绝，零增量。
    let mut cross = base.clone();
    cross["request_id"] = Value::String("req-case-rcp3-cross".into());
    cross["reason"] = Value::String("case rcp3 cross".into());
    let mut cross_identity = r2case_identity("reviewer");
    cross_identity["session_id"] = Value::String("r2case-sess-other".into());
    cross["identity"] = cross_identity;
    let err = store.handle_task_handoff(peer, &cross).unwrap_err();
    assert_eq!(
        err.code, "E_LEASE_HOLDER_MISMATCH",
        "错身份被租约层拒绝"
    );
    assert_eq!(
        r2case_growth_snapshot(&store, "T-CASE-RCP3"),
        after_retry,
        "拒绝零增量"
    );
}
