//! REQ15-R2-ADAPT（T-1797728137302-c2cc69ac）：R2 证据钉扎同域测试。
//!
//! 自 task_collab_tests_core.rs 尾段迁入（S-6 九测试 nodeid 映射
//! core::→evidence_pin::），保留原语义并按冻结语义修订伪负例断言：
//! S-1 裸名→E_REVIEW_EVIDENCE_PATH_INVALID（合法子目录缺件对照
//! E_REVIEW_EVIDENCE_MISSING）；S-2 孤儿归档覆盖不阻断（账本感知）；
//! S-4 精确重放不重读原件、不产生 pin/归属事件。

use super::*;
use super::support::*;

use std::sync::atomic::{AtomicI64, Ordering};

static R2EXEC_WS_SEQ: AtomicI64 = AtomicI64::new(950_001);

/// R2 夹具：临时目录作任务绑定 workspace 可信根 + capture/binding + 真实证据
/// 原件 evidence/r2/round.md。返回 (dir, store, ws_id, 证据 sha256)。
fn r2exec_seed_archive(
    task_id: &str,
    status: &str,
    with_step: bool,
) -> (tempfile::TempDir, TaskCollabStore, i64, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().to_string();
    let db_path = dir.path().join("r2exec.db");
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_task(&store, task_id, "", status, with_step);
    // handoff 权限检查要求 creator == peer.owner_key()（unix peer uid=1000）
    {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET creator = '1000' WHERE id = ?1",
            params![task_id],
        )
        .unwrap();
    }
    let ws_id = R2EXEC_WS_SEQ.fetch_add(1, Ordering::SeqCst);
    let conn = store.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO workspaces (id, name, root_path, created_at, is_active) \
         VALUES (?1, 'r2exec-ws', ?2, ?3, 1)",
        params![ws_id, root, 1_700_000_000.0_f64],
    )
    .unwrap();
    let root_hash = crate::canonicalize::sha256_hex(root.as_bytes());
    let manifest_payload = serde_json::json!({
        "workspace_id": ws_id,
        "workspace_name": "r2exec-ws",
        "root_path_hash": root_hash,
        "manifest_format_version": "workspace-manifest-c14n/v1",
    });
    let manifest_payload_json = manifest_payload.to_string();
    let manifest_hash = crate::canonicalize::sha256_hex(manifest_payload_json.as_bytes());
    let instance = format!("ws-inst-r2exec-{ws_id}");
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
            format!("cap-r2exec-{task_id}"),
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
            format!("tb-r2exec-{task_id}"),
            format!("cap-r2exec-{task_id}"),
            1_700_000_000.0_f64,
        ],
    )
    .unwrap();
    drop(conn);
    let evidence_abs = dir.path().join("evidence").join("r2").join("round.md");
    std::fs::create_dir_all(evidence_abs.parent().unwrap()).unwrap();
    std::fs::write(&evidence_abs, b"controlled evidence bytes v1").unwrap();
    let sha = sha256_hex(b"controlled evidence bytes v1");
    (dir, store, ws_id, sha)
}

/// R2 夹具：预插 workspace 界线事件（模拟 R1 首启已落账）。
fn r2exec_insert_boundary(conn: &Connection, ws_id: i64, ts: f64) {
    conn.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          role, monotonic_seq, authoritative_timestamp) \
         VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
        params![
            crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
            serde_json::json!({"workspace_id": ws_id, "gate": "req15-govhandoff-r2/rev2"})
                .to_string(),
            ts,
        ],
    )
    .unwrap();
}

/// R2 夹具：完整 provenance 的 verdict（stepless：step_id=''，reviewer_identity
/// 与 handoff identity 逐字段一致）。
fn r2exec_insert_verdict(
    conn: &Connection,
    verdict_id: &str,
    task_id: &str,
    overall: &str,
    submitted_at: f64,
    reviewer_identity: &Value,
    ws_id: i64,
) {
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, \
          phase, reviewer_identity, clause_results, findings, overall, attestation, \
          submitted_at, normalization_version, normalization_rules_hash, step_id, \
          snapshot_id, view_manifest_hash, workspace_id) \
         VALUES (?1, ?2, ?3, 1, 'sha256:tc', 'blind_first_pass', ?4, '[]', '[]', ?5, \
                 'attested', ?6, 'verdict-normalization/v1', 'sha256:vg-norm', \
                 '', 'snap-r2exec', 'sha256:view', ?7)",
        params![
            verdict_id,
            task_id,
            format!("TC-{task_id}"),
            reviewer_identity.to_string(),
            overall,
            submitted_at,
            ws_id,
        ],
    )
    .unwrap();
}

/// R2 夹具：role handoff_structured 事件（role 列与 envelope.from_role 一致）。
fn r2exec_insert_handoff(
    conn: &Connection,
    task_id: &str,
    role: &str,
    envelope: Value,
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

/// R2 夹具：手工创建归档副本（模拟 R2 钉扎产物），返回归档相对路径。
fn r2exec_make_archive(
    root: &std::path::Path,
    task_id: &str,
    rel: &str,
    bytes: &[u8],
) -> String {
    let archive_rel = format!("evidence-archive/{task_id}/v1/{rel}");
    let abs = root.join(&archive_rel);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    std::fs::write(&abs, bytes).unwrap();
    archive_rel
}

/// R2 夹具：参数化 role 的 active lease（identity 逐字段一致）。
fn r2exec_seed_lease(
    store: &TaskCollabStore,
    task_id: &str,
    ws_id: i64,
    token: &str,
    counter: i64,
    role: &str,
) {
    let conn = store.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO task_leases \
         (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id, \
          token_hash, fencing_counter, acquired_at, expires_at, status) \
         VALUES (?1, ?2, ?3, ?4, 'r2exec-agent', 'r2exec-sess', 'sage-2.1-flash', \
                 ?5, ?6, 1700000000.0, 1893456000.0, 'active')",
        params![
            ws_id,
            format!("L-r2exec-{task_id}-{role}"),
            task_id,
            role,
            sha256_hex(token.as_bytes()),
            counter,
        ],
    )
    .unwrap();
    drop(conn);
}

/// R2 夹具：与 lease 逐字段一致的完整 identity。
fn r2exec_identity(role: &str) -> Value {
    serde_json::json!({
        "agent_id": "r2exec-agent",
        "agent_instance_id": "r2exec-inst",
        "client_id": "workbuddy-local",
        "model_id": "sage-2.1-flash",
        "session_id": "r2exec-sess",
        "role": role,
    })
}

/// R2 夹具：钉扎事件计数。
fn r2exec_pin_count(store: &TaskCollabStore, task_id: &str) -> i64 {
    let conn = store.conn.lock().unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM task_events \
         WHERE task_id = ?1 AND reason_code = 'evidence_pinned'",
        params![task_id],
        |r| r.get(0),
    )
    .unwrap()
}

/// R2 夹具：归属事件计数（evidence_attributed；S-3 归属分离与 S-4 重放
/// 不产生归属事件的断言用）。
fn r2exec_attributed_count(store: &TaskCollabStore, task_id: &str) -> i64 {
    let conn = store.conn.lock().unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM task_events \
         WHERE task_id = ?1 AND reason_code = 'evidence_attributed'",
        params![task_id],
        |r| r.get(0),
    )
    .unwrap()
}

/// AC-R2-1/2 指定名主测试：同版本异哈希（哈希漂移）无显式改版声明 →
/// E_EVIDENCE_DRIFT_REJECTED 结构化拒绝，不推进状态、不追加钉扎。
#[test]
fn test_handoff_evidence_drift_rejected() {
    let (_dir, store, ws_id, sha) = r2exec_seed_archive("T-R2-DRIFT", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2exec_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2exec_identity("reviewer");
        r2exec_insert_verdict(
            &conn,
            "V-R2-DRIFT",
            "T-R2-DRIFT",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
        );
    }
    r2exec_seed_lease(&store, "T-R2-DRIFT", ws_id, "tok-drift", 1, "reviewer");
    // 正例：真实证据 handoff → v1 钉扎
    let handoff = serde_json::json!({
        "task_id": "T-R2-DRIFT", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2 drift 主测试",
        "independence_requirement": "required", "request_id": "req-r2-drift-1",
        "step_id": Value::Null, "report_request_id": "req-r2-drift-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2exec_identity("reviewer"),
        "lease_token": "tok-drift", "fencing_counter": 1,
    });
    let res = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(res["replayed"], false);
    assert_eq!(r2exec_pin_count(&store, "T-R2-DRIFT"), 1, "首钉 v1");
    // 漂移：原件被换 + 新哈希声明、无显式改版 → 拒绝
    let evidence_abs = _dir.path().join("evidence").join("r2").join("round.md");
    std::fs::write(&evidence_abs, b"drifted bytes").unwrap();
    let drifted_sha = sha256_hex(b"drifted bytes");
    let mut drifted = handoff.clone();
    drifted["request_id"] = Value::String("req-r2-drift-2".into());
    drifted["evidence_hash"] = Value::String(format!("sha256:{drifted_sha}"));
    let err = store.handle_task_handoff(peer, &drifted).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_DRIFT_REJECTED",
        "同版异哈希无显式改版必须结构化拒绝"
    );
    assert_eq!(r2exec_pin_count(&store, "T-R2-DRIFT"), 1, "漂移拒绝不追加钉扎");
    let conn = store.conn.lock().unwrap();
    let status: String = conn
        .query_row(
            "SELECT status FROM tasks WHERE id = 'T-R2-DRIFT'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "review", "漂移拒绝不推进状态");
}

/// AC-R2-1/2 正例链：界线后 report 钉扎 executor 证据 v1，executor_ready_for_review
/// handoff 同证据幂等命中（不重复钉扎），envelope 绑定归档路径。
#[test]
fn test_r2_report_and_handoff_pin_positive() {
    let (_dir, store, ws_id, sha) = r2exec_seed_archive("T-R2-POS", "in_progress", true);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2exec_insert_boundary(&conn, ws_id, 1_700_000_100.0);
    }
    let report = store
        .handle_task_report(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-R2-POS", "step_id": "T-R2-POS-s1",
                "summary": "r2 positive report", "success": true,
                "snapshot_id": "snap-r2exec-pos",
                "evidence_path": "evidence/r2/round.md",
                "evidence_hash": format!("sha256:{sha}"),
                "request_id": "req-r2-pos-report-1",
                "identity": r2exec_identity("executor"),
                "agent_session_id": "r2exec-sess",
            }),
        )
        .unwrap();
    assert_eq!(report["status"], "review");
    assert_eq!(r2exec_pin_count(&store, "T-R2-POS"), 1, "report 钉扎 v1");
    r2exec_seed_lease(&store, "T-R2-POS", ws_id, "tok-pos-exec", 1, "executor");
    let handoff = serde_json::json!({
        "task_id": "T-R2-POS", "from_role": "executor", "outcome": "executor_ready_for_review",
        "next_role": "reviewer", "next_action": "review", "reason": "r2 正例交接",
        "independence_requirement": "required", "request_id": "req-r2-pos-handoff-1",
        "step_id": "T-R2-POS-s1", "report_request_id": "req-r2-pos-report-1",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2exec_identity("executor"),
        "lease_token": "tok-pos-exec", "fencing_counter": 1,
    });
    let res = store.handle_task_handoff(peer, &handoff).unwrap();
    assert_eq!(res["replayed"], false);
    assert_eq!(
        r2exec_pin_count(&store, "T-R2-POS"),
        1,
        "handoff 同证据幂等命中不重复钉扎"
    );
    let conn = store.conn.lock().unwrap();
    let raw: String = conn
        .query_row(
            "SELECT reason FROM task_events WHERE task_id = 'T-R2-POS' \
             AND reason_code = 'handoff_structured' \
             ORDER BY event_id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let env: Value = serde_json::from_str(&raw).unwrap();
    let versions = env["evidence_versions"].as_array().unwrap();
    assert_eq!(versions.len(), 1);
    assert!(
        versions[0]["path"]
            .as_str()
            .unwrap()
            .starts_with("evidence-archive/T-R2-POS/v1/"),
        "envelope 必须绑定归档相对路径"
    );
    assert_eq!(versions[0]["sha256"], sha);
    assert_eq!(versions[0]["version"], 1);
    assert!(env.get("evidence_archive").is_some());
}

/// AC-R2-1 路径负例：裸相对名（P3-D 24288 形态，可信根下无此文件）、
/// ../ 越界、绝对路径 → 结构化拒绝且零钉扎。
#[test]
fn test_r2_rejects_bare_relative_and_escape() {
    let (_dir, store, ws_id, _sha) = r2exec_seed_archive("T-R2-PATH", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2exec_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2exec_identity("reviewer");
        r2exec_insert_verdict(
            &conn,
            "V-R2-PATH",
            "T-R2-PATH",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
        );
    }
    r2exec_seed_lease(&store, "T-R2-PATH", ws_id, "tok-path", 1, "reviewer");
    let base = serde_json::json!({
        "task_id": "T-R2-PATH", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2 path 负例",
        "independence_requirement": "required", "request_id": "req-r2-path-1",
        "step_id": Value::Null, "report_request_id": "req-r2-path-report",
        "evidence_path": "round.md", "evidence_hash": "sha256:deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
        "identity": r2exec_identity("reviewer"),
        "lease_token": "tok-path", "fencing_counter": 1,
    });
    // S-1（design-02 §4.1）：裸相对名一律 E_REVIEW_EVIDENCE_PATH_INVALID——
    // 即使存在且哈希正确也拒绝（路径必须位于可信根下子目录）。
    let err = store.handle_task_handoff(peer.clone(), &base).unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_PATH_INVALID",
        "裸相对名脱离可信根上下文即拒绝（S-1 裸名正名）"
    );
    // 对照（AC-G2 裸名/缺件正名）：合法子目录但文件缺失 → E_REVIEW_EVIDENCE_MISSING
    //（缺件不得与裸名混用同一错误码）。
    let mut missing = base.clone();
    missing["request_id"] = Value::String("req-r2-path-missing".into());
    missing["evidence_path"] = Value::String("evidence/r2/absent.md".into());
    let err = store.handle_task_handoff(peer.clone(), &missing).unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_MISSING",
        "合法子目录缺件按缺件拒绝"
    );
    let mut esc = base.clone();
    esc["request_id"] = Value::String("req-r2-path-esc".into());
    esc["evidence_path"] = Value::String("../escape.md".into());
    let err = store.handle_task_handoff(peer.clone(), &esc).unwrap_err();
    assert_eq!(err.code, "E_REVIEW_EVIDENCE_PATH_INVALID", "越界拒绝");
    let mut abs = base.clone();
    abs["request_id"] = Value::String("req-r2-path-abs".into());
    abs["evidence_path"] = Value::String("C:/Windows/win.ini".into());
    let err = store.handle_task_handoff(peer, &abs).unwrap_err();
    assert_eq!(err.code, "E_REVIEW_EVIDENCE_PATH_INVALID", "绝对路径拒绝");
    assert_eq!(r2exec_pin_count(&store, "T-R2-PATH"), 0, "路径负例零钉扎");
}

/// AC-R2-3 重放语义：同 request_id 同载荷精确重放返回原回执不重复写；
/// 异载荷拒绝；核验期间（重放时）原件被换即 drift 拒绝。
#[test]
fn test_r2_replay_idempotent_and_mismatch() {
    let (_dir, store, ws_id, sha) = r2exec_seed_archive("T-R2-REPLAY", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2exec_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2exec_identity("reviewer");
        r2exec_insert_verdict(
            &conn,
            "V-R2-REPLAY",
            "T-R2-REPLAY",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
        );
    }
    r2exec_seed_lease(&store, "T-R2-REPLAY", ws_id, "tok-replay", 1, "reviewer");
    let handoff = serde_json::json!({
        "task_id": "T-R2-REPLAY", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2 replay",
        "independence_requirement": "required", "request_id": "req-r2-replay-1",
        "step_id": Value::Null, "report_request_id": "req-r2-replay-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2exec_identity("reviewer"),
        "lease_token": "tok-replay", "fencing_counter": 1,
    });
    let first = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(first["replayed"], false);
    assert_eq!(r2exec_pin_count(&store, "T-R2-REPLAY"), 1);
    let replay = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(replay["replayed"], true, "精确重放返回原回执");
    assert_eq!(replay["event_id"], first["event_id"]);
    assert_eq!(r2exec_pin_count(&store, "T-R2-REPLAY"), 1, "重放不重复钉扎");
    let mut mismatch = handoff.clone();
    mismatch["reason"] = Value::String("different payload".into());
    let err = store.handle_task_handoff(peer.clone(), &mismatch).unwrap_err();
    assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH", "异载荷拒绝");
    // S-4（design-02 §4.4 语义 4）：精确重放不重读原件——核验期间原件被换
    // 仍返回原回执；重放判定先于钉扎，不产生 pin/归属/版本分配事件。
    let evidence_abs = _dir.path().join("evidence").join("r2").join("round.md");
    std::fs::write(&evidence_abs, b"replaced before replay").unwrap();
    let replay_after_replace = store.handle_task_handoff(peer, &handoff).unwrap();
    assert_eq!(
        replay_after_replace["replayed"], true,
        "精确重放不重读原件，原件被换仍返回原回执（S-4）"
    );
    assert_eq!(
        r2exec_pin_count(&store, "T-R2-REPLAY"),
        1,
        "重放不重复钉扎"
    );
    assert_eq!(
        r2exec_attributed_count(&store, "T-R2-REPLAY"),
        0,
        "重放不产生归属事件"
    );
}

/// AC-R2-2 显式改版：{reason, previous_sha256} 匹配当前钉扎 → 追加 v2 保留 v1
///（归档与账本均保留），v2 事件携带全量审计字段；previous 不匹配即拒绝。
#[test]
fn test_r2_explicit_revision_appends_v2() {
    let (_dir, store, ws_id, sha_v1) = r2exec_seed_archive("T-R2-REV", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2exec_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2exec_identity("reviewer");
        r2exec_insert_verdict(
            &conn,
            "V-R2-REV",
            "T-R2-REV",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
        );
    }
    r2exec_seed_lease(&store, "T-R2-REV", ws_id, "tok-rev", 1, "reviewer");
    let handoff = serde_json::json!({
        "task_id": "T-R2-REV", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2 revision",
        "independence_requirement": "required", "request_id": "req-r2-rev-1",
        "step_id": Value::Null, "report_request_id": "req-r2-rev-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha_v1}"),
        "identity": r2exec_identity("reviewer"),
        "lease_token": "tok-rev", "fencing_counter": 1,
    });
    store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    let evidence_abs = _dir.path().join("evidence").join("r2").join("round.md");
    std::fs::write(&evidence_abs, b"controlled evidence bytes v2").unwrap();
    let sha_v2 = sha256_hex(b"controlled evidence bytes v2");
    let mut revised = handoff.clone();
    revised["request_id"] = Value::String("req-r2-rev-2".into());
    revised["evidence_hash"] = Value::String(format!("sha256:{sha_v2}"));
    revised["evidence_revision"] = serde_json::json!({
        "reason": "review finding corrected, evidence re-issued",
        "previous_sha256": format!("sha256:{sha_v1}"),
    });
    let res = store.handle_task_handoff(peer.clone(), &revised).unwrap();
    assert_eq!(res["replayed"], false);
    assert_eq!(
        r2exec_pin_count(&store, "T-R2-REV"),
        2,
        "显式改版追加 v2 且保留 v1"
    );
    let conn = store.conn.lock().unwrap();
    let raw: String = conn
        .query_row(
            "SELECT reason FROM task_events WHERE task_id = 'T-R2-REV' \
             AND reason_code = 'evidence_pinned' \
             ORDER BY event_id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let v2: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(v2["version"], 2);
    assert_eq!(v2["previous_sha256"], sha_v1, "前版引用");
    assert_eq!(
        v2["revision_reason"], "review finding corrected, evidence re-issued",
        "改版原因审计"
    );
    assert_eq!(v2["sha256"], sha_v2);
    assert_eq!(v2["role"], "reviewer", "操作者审计");
    drop(conn);
    let v1_archive = _dir
        .path()
        .join("evidence-archive")
        .join("T-R2-REV")
        .join("v1")
        .join("evidence")
        .join("r2")
        .join("round.md");
    assert_eq!(
        std::fs::read(&v1_archive).unwrap(),
        b"controlled evidence bytes v1",
        "v1 归档不可覆盖"
    );
    let v2_archive = _dir
        .path()
        .join("evidence-archive")
        .join("T-R2-REV")
        .join("v2")
        .join("evidence")
        .join("r2")
        .join("round.md");
    assert_eq!(
        std::fs::read(&v2_archive).unwrap(),
        b"controlled evidence bytes v2"
    );
    std::fs::write(&evidence_abs, b"controlled evidence bytes v3").unwrap();
    let sha_v3 = sha256_hex(b"controlled evidence bytes v3");
    let mut bad_prev = handoff.clone();
    bad_prev["request_id"] = Value::String("req-r2-rev-3".into());
    bad_prev["evidence_hash"] = Value::String(format!("sha256:{sha_v3}"));
    bad_prev["evidence_revision"] = serde_json::json!({
        "reason": "bad previous",
        "previous_sha256": format!("sha256:{sha_v1}"),
    });
    let err = store.handle_task_handoff(peer, &bad_prev).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_DRIFT_REJECTED",
        "previous_sha256 不匹配当前钉扎版本即拒绝"
    );
    assert_eq!(r2exec_pin_count(&store, "T-R2-REV"), 2, "拒绝不追加");
}

/// AC-R2-1/2 归档受控不可覆盖 + 路径别名：已存在同路径归档字节不符 →
/// E_EVIDENCE_ARCHIVE_CONFLICT；同内容幂等；不同声明形式指向同一文件 →
/// E_EVIDENCE_PATH_ALIAS_REJECTED（Windows 大小写不敏感语义）。
#[test]
fn test_r2_archive_conflict_and_alias() {
    let (_dir, store, ws_id, sha) = r2exec_seed_archive("T-R2-ARCH", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2exec_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2exec_identity("reviewer");
        r2exec_insert_verdict(
            &conn,
            "V-R2-ARCH",
            "T-R2-ARCH",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
        );
    }
    r2exec_seed_lease(&store, "T-R2-ARCH", ws_id, "tok-arch", 1, "reviewer");
    r2exec_make_archive(
        _dir.path(),
        "T-R2-ARCH",
        "evidence/r2/round.md",
        b"tampered archive bytes",
    );
    let handoff = serde_json::json!({
        "task_id": "T-R2-ARCH", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2 archive",
        "independence_requirement": "required", "request_id": "req-r2-arch-1",
        "step_id": Value::Null, "report_request_id": "req-r2-arch-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2exec_identity("reviewer"),
        "lease_token": "tok-arch", "fencing_counter": 1,
    });
    // S-2 翻转（T-1797761922369-afb011f7 · S-e2c84460）：旧断言固化了
    // 「无已提交事件（孤儿）不触发 conflict、允许发布覆盖」的错误语义
    // （hold.md 判定其掩盖证据替换风险）。AC-3 新语义：异内容孤儿（含未引用）
    // → E_EVIDENCE_ARCHIVE_CONFLICT，现有对象原样保留、整体拒绝、无部分事件。
    let err = store.handle_task_handoff(peer.clone(), &handoff).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_ARCHIVE_CONFLICT",
        "异内容孤儿同样不可覆盖、不可误删、不沿用为有效 pin"
    );
    assert!(
        err.message.contains("现有对象原样保留")
            && err.message.contains("整体拒绝、无部分事件"),
        "冲突消息必须声明保留与整体拒绝语义"
    );
    assert_eq!(
        r2exec_pin_count(&store, "T-R2-ARCH"),
        0,
        "拒绝不产生部分钉扎事件"
    );
    let archive_abs = _dir
        .path()
        .join("evidence-archive")
        .join("T-R2-ARCH")
        .join("v1")
        .join("evidence")
        .join("r2")
        .join("round.md");
    assert_eq!(
        std::fs::read(&archive_abs).unwrap(),
        b"tampered archive bytes",
        "现有对象原样保留（不被覆盖、不误删）"
    );
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row(
                "SELECT status FROM tasks WHERE id = 'T-R2-ARCH'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "review", "拒绝不推进任务状态");
    }
    // 同内容幂等（并发冲突不变量的串行投影：AlreadyExists 后重验）：归档与
    // 本次声明一致时有界读验真复用（读失败 fail-closed），正常钉扎。
    std::fs::write(&archive_abs, b"controlled evidence bytes v1").unwrap();
    let res = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(
        res["replayed"], false,
        "同内容归档验真复用不阻断首次发布"
    );
    assert_eq!(
        r2exec_pin_count(&store, "T-R2-ARCH"),
        1,
        "同内容复用后正常钉扎"
    );
    // 精确重放（S-4）：同参数重放返回原回执，不重复钉扎。
    let replay = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(replay["replayed"], true, "精确重放返回原回执");
    assert_eq!(r2exec_pin_count(&store, "T-R2-ARCH"), 1, "重放不重复钉扎");
    #[cfg(windows)]
    {
        let mut alias = handoff.clone();
        alias["request_id"] = Value::String("req-r2-arch-alias".into());
        alias["evidence_path"] = Value::String("Evidence/R2/round.md".into());
        let err = store.handle_task_handoff(peer, &alias).unwrap_err();
        assert_eq!(
            err.code, "E_EVIDENCE_PATH_ALIAS_REJECTED",
            "路径别名（同文件不同声明形式）拒绝"
        );
    }
    #[cfg(not(windows))]
    {
        let _ = peer;
    }
}

/// AC-R2-4 对接 R1：候选副本（原件）移除后，R1 apply 经 evidence_versions
/// 读 workspace 根下归档副本复算 → 仍可解析及验证通过。
#[test]
fn test_r2_candidate_copy_removed_archive_still_verifiable() {
    let (_dir, store, ws_id, sha) = r2exec_seed_archive("T-R2-RM", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let identity = r2exec_identity("reviewer");
    {
        let conn = store.conn.lock().unwrap();
        r2exec_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        r2exec_insert_verdict(
            &conn,
            "V-R2-RM",
            "T-R2-RM",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
        );
        let archive_rel = r2exec_make_archive(
            _dir.path(),
            "T-R2-RM",
            "evidence/r2/round.md",
            b"controlled evidence bytes v1",
        );
        r2exec_insert_handoff(
            &conn,
            "T-R2-RM",
            "reviewer",
            serde_json::json!({
                "task_id": "T-R2-RM", "from_role": "reviewer", "outcome": "reviewer_pass",
                "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2 rm",
                "request_id": "req-r2-rm-vp", "step_id": Value::Null,
                "report_request_id": "req-r2-rm-vp",
                "evidence_path": &archive_rel, "evidence_hash": format!("sha256:{sha}"),
                "fencing_counter": 1, "source_role": "reviewer",
                "handoff_event_id": "he-r2-rm-vp", "source_verdict_id": "V-R2-RM",
                "snapshot_id": "snap-r2exec", "view_manifest_hash": "sha256:view",
                "evidence_versions": [{"path": &archive_rel, "sha256": sha, "version": 1}],
            }),
            1_700_000_210.0,
            100,
        );
        r2exec_insert_handoff(
            &conn,
            "T-R2-RM",
            "adjudicator",
            serde_json::json!({
                "task_id": "T-R2-RM", "from_role": "adjudicator", "outcome": "adjudicator_accepted",
                "next_role": "complete", "next_action": "complete_task", "reason": "r2 rm accept",
                "request_id": "req-r2-rm-acc", "step_id": Value::Null,
                "report_request_id": "req-r2-rm-acc",
                "evidence_path": &archive_rel, "evidence_hash": format!("sha256:{sha}"),
                "fencing_counter": 1, "source_role": "adjudicator",
                "handoff_event_id": "he-r2-rm-acc",
                "evidence_versions": [{"path": &archive_rel, "sha256": sha, "version": 1}],
            }),
            1_700_000_220.0,
            200,
        );
    }
    r2exec_seed_lease(&store, "T-R2-RM", ws_id, "tok-rm", 1, "reviewer");
    std::fs::remove_file(_dir.path().join("evidence").join("r2").join("round.md")).unwrap();
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-R2-RM", "lease_token": "tok-rm", "fencing_counter": 1,
            }),
        )
        .unwrap();
    assert_eq!(
        res["status"], "applied",
        "候选副本移除后 R1 仍可从归档解析复算"
    );
}

/// AC-R2-4 归档漂移：交接至 apply 期间归档副本被替换（同路径异哈希）→
/// R1 gate 复算失败结构化拒绝，不推进状态。
#[test]
fn test_r2_archive_drift_rejected_by_apply() {
    let (_dir, store, ws_id, sha) = r2exec_seed_archive("T-R2-ADRIFT", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let identity = r2exec_identity("reviewer");
    {
        let conn = store.conn.lock().unwrap();
        r2exec_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        r2exec_insert_verdict(
            &conn,
            "V-R2-ADRIFT",
            "T-R2-ADRIFT",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
        );
        let archive_rel = r2exec_make_archive(
            _dir.path(),
            "T-R2-ADRIFT",
            "evidence/r2/round.md",
            b"controlled evidence bytes v1",
        );
        r2exec_insert_handoff(
            &conn,
            "T-R2-ADRIFT",
            "reviewer",
            serde_json::json!({
                "task_id": "T-R2-ADRIFT", "from_role": "reviewer", "outcome": "reviewer_pass",
                "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2 adrift",
                "request_id": "req-r2-adrift-vp", "step_id": Value::Null,
                "report_request_id": "req-r2-adrift-vp",
                "evidence_path": &archive_rel, "evidence_hash": format!("sha256:{sha}"),
                "fencing_counter": 1, "source_role": "reviewer",
                "handoff_event_id": "he-r2-adrift-vp", "source_verdict_id": "V-R2-ADRIFT",
                "snapshot_id": "snap-r2exec", "view_manifest_hash": "sha256:view",
                "evidence_versions": [{"path": &archive_rel, "sha256": sha, "version": 1}],
            }),
            1_700_000_210.0,
            100,
        );
        r2exec_insert_handoff(
            &conn,
            "T-R2-ADRIFT",
            "adjudicator",
            serde_json::json!({
                "task_id": "T-R2-ADRIFT", "from_role": "adjudicator", "outcome": "adjudicator_accepted",
                "next_role": "complete", "next_action": "complete_task", "reason": "r2 adrift acc",
                "request_id": "req-r2-adrift-acc", "step_id": Value::Null,
                "report_request_id": "req-r2-adrift-acc",
                "evidence_path": &archive_rel, "evidence_hash": format!("sha256:{sha}"),
                "fencing_counter": 1, "source_role": "adjudicator",
                "handoff_event_id": "he-r2-adrift-acc",
                "evidence_versions": [{"path": &archive_rel, "sha256": sha, "version": 1}],
            }),
            1_700_000_220.0,
            200,
        );
    }
    r2exec_seed_lease(&store, "T-R2-ADRIFT", ws_id, "tok-adrift", 1, "reviewer");
    let archive_abs = _dir
        .path()
        .join("evidence-archive")
        .join("T-R2-ADRIFT")
        .join("v1")
        .join("evidence")
        .join("r2")
        .join("round.md");
    std::fs::write(&archive_abs, b"archive drifted after handoff").unwrap();
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-R2-ADRIFT", "lease_token": "tok-adrift", "fencing_counter": 1,
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_HASH_MISMATCH",
        "归档被替换（交接至 apply 期间）必须拒绝"
    );
}

/// AC-R2-1/2 激活语义：界线未立 → handoff grace 放行且 envelope 保持 legacy
/// 形态（无归档字段，旧事件重放兼容）；界线已立 → report 真实证据钉扎。
#[test]
fn test_r2_grace_legacy_envelope_and_report_pin() {
    let (_dir, store, ws_id, _sha) = r2exec_seed_archive("T-R2-GRACE", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        let identity = r2exec_identity("reviewer");
        r2exec_insert_verdict(
            &conn,
            "V-R2-GRACE",
            "T-R2-GRACE",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
        );
    }
    r2exec_seed_lease(&store, "T-R2-GRACE", ws_id, "tok-grace", 1, "reviewer");
    let handoff = serde_json::json!({
        "task_id": "T-R2-GRACE", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2 grace",
        "independence_requirement": "required", "request_id": "req-r2-grace-1",
        "step_id": Value::Null, "report_request_id": "req-r2-grace-report",
        "evidence_path": "evidence/stepless/none.md", "evidence_hash": "sha256:grace",
        "identity": r2exec_identity("reviewer"),
        "lease_token": "tok-grace", "fencing_counter": 1,
    });
    let res = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(res["replayed"], false, "界线前 grace 放行（legacy 零变化）");
    assert_eq!(r2exec_pin_count(&store, "T-R2-GRACE"), 0, "grace 不钉扎");
    {
        let conn = store.conn.lock().unwrap();
        let raw: String = conn
            .query_row(
                "SELECT reason FROM task_events WHERE task_id = 'T-R2-GRACE' \
                 AND reason_code = 'handoff_structured'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let env: Value = serde_json::from_str(&raw).unwrap();
        assert!(
            env.get("evidence_versions").is_none(),
            "legacy envelope 不得携带归档字段（旧事件精确重放兼容）"
        );
        assert!(env.get("evidence_archive").is_none());
    }
    let (_dir2, store2, ws_id2, sha2) = r2exec_seed_archive("T-R2-RPIN", "in_progress", true);
    {
        let conn = store2.conn.lock().unwrap();
        r2exec_insert_boundary(&conn, ws_id2, 1_700_000_100.0);
    }
    let report = store2
        .handle_task_report(
            peer,
            &serde_json::json!({
                "task_id": "T-R2-RPIN", "step_id": "T-R2-RPIN-s1",
                "summary": "r2 report pin", "success": true,
                "snapshot_id": "snap-r2exec-rpin",
                "evidence_path": "evidence/r2/round.md",
                "evidence_hash": format!("sha256:{sha2}"),
                "request_id": "req-r2-rpin-report-1",
                "identity": r2exec_identity("executor"),
                "agent_session_id": "r2exec-sess",
            }),
        )
        .unwrap();
    assert_eq!(report["status"], "review");
    assert_eq!(r2exec_pin_count(&store2, "T-R2-RPIN"), 1, "界线后 report 钉扎");
}
