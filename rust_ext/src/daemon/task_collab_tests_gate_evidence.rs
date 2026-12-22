//! task_collab verdict 门禁·受控证据域测试（R1-A 拆分 · REQ-15 ·
//! T-1797501978381-35510a73）。F1（AC-R1-5）受控证据校验正负例（含 AC-R1-6
//! 复演）与 N3 多绑定 fail-closed 反例；夹具 seed_trusted_archive /
//! insert_review_entry 由本模块提供（gate_waiver 经 super::gate_evidence 引用）。
//! 自 task_collab_tests_verdict_gate.rs 按行区间字节级迁入，断言零改写。

use super::*;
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
pub(crate) fn seed_trusted_archive(task_id: &str) -> (tempfile::TempDir, TaskCollabStore, i64, String) {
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
/// F4 夹具：review 进入事件（to_status='review'，时刻参数化）。
pub(crate) fn insert_review_entry(conn: &Connection, task_id: &str, ts: f64, seq: i64) {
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

// ===========================================================================
// F2-VERDICT-TIME（REQ15-F2-VERDICT-TIME-71ab526a · T-1797907965241-71ab526a）
//
// F2-1 同秒界线三态 + 跨秒对照：锁定 gate 比较语义（`submitted_at < boundary_ts`
//      严格比较——同秒界线前仍 grace（豁免语义保留），等值与界线后必须验，
//      秒尾与下一秒不误判；界线取 1_700_000_100.75）。
// F2-2 真实提交路径确定性复现：真实 handle_verdict_submit + 排队跨界（blocker
//      线程持写锁，事务内插界线）——旧代码锁前秒级截断采样 → submitted_at(整秒)
//      < 界线 → grace → 本组测试在旧代码上确定性变红；新代码写事务后
//      task_now_ts() 全精度只采一次 → submitted_at > 界线 → 验证据。
//      另覆盖旧数据兼容（历史行不重写）与重放不改写。
// F2-3 同秒界线后缺失/换件在目标门禁结构化拒绝且零状态推进。
// ===========================================================================

/// F2 夹具：同秒三态/跨秒对照任务——界线 1_700_000_100.75 + 指定时刻 verdict
/// + 指定证据字段的 handoff 链（界线插入写法照抄
/// test_evidence_gate_post_boundary_apply_passes，仅时刻与证据参数化）。
fn seed_same_second_case(
    task_id: &str,
    verdict_ts: f64,
    evidence_path: &str,
    evidence_hash: &str,
) -> (tempfile::TempDir, TaskCollabStore, i64, String) {
    let (dir, store, ws_id, sha) = seed_trusted_archive(task_id);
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
                1_700_000_100.75_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict_at(&conn, &format!("V-{task_id}"), task_id, "pass", verdict_ts);
        insert_reviewer_pass_handoff_evidence(
            &conn,
            task_id,
            &format!("V-{task_id}"),
            &format!("he-{task_id}-1"),
            &format!("req-{task_id}-1"),
            1_700_000_210.0,
            100,
            evidence_path,
            evidence_hash,
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn,
            task_id,
            &format!("he-{task_id}-2"),
            &format!("req-{task_id}-2"),
            1_700_000_220.0,
            200,
            evidence_path,
            evidence_hash,
        );
    }
    seed_reviewer_lease(
        &store,
        task_id,
        &format!("tok-{task_id}"),
        1,
        "agent-r",
        "sess-r",
        "model-r",
    );
    (dir, store, ws_id, sha)
}

/// F2 夹具：读最新 review_chain_basis 事件的 evidence_verified 字段。
fn latest_basis_verified(store: &TaskCollabStore, task_id: &str) -> serde_json::Value {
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
    basis["evidence_verified"].clone()
}

/// F2-1 同秒界线前：verdict 1_700_000_100.25 < 界线 1_700_000_100.75（同一秒）→
/// 仍走 grace（豁免语义保留），evidence_verified=false。
#[test]
fn test_evidence_gate_same_second_before_boundary_still_grace() {
    let sha = sha256_hex(b"controlled evidence bytes v1");
    let (_dir, store, _ws, _sha) =
        seed_same_second_case("T-VG-F2-SS-B", 1_700_000_100.25, "evidence/r2/round.md", &sha);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F2-SS-B",
                "lease_token": "tok-T-VG-F2-SS-B",
                "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "同秒界线前仍 grace 放行");
    assert_eq!(
        latest_basis_verified(&store, "T-VG-F2-SS-B"),
        serde_json::Value::Bool(false),
        "同秒界线前不得声明证据已校验（豁免语义保留）"
    );
}

/// F2-1 等值：verdict 1_700_000_100.75 == 界线（同一秒）→ 非 grace（`<` 严格
/// 比较，等值即界线后），真实证据 verified=true。
#[test]
fn test_evidence_gate_same_second_equal_boundary_verified() {
    let sha = sha256_hex(b"controlled evidence bytes v1");
    let (_dir, store, _ws, _sha) =
        seed_same_second_case("T-VG-F2-SS-E", 1_700_000_100.75, "evidence/r2/round.md", &sha);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F2-SS-E",
                "lease_token": "tok-T-VG-F2-SS-E",
                "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "等值即界线后，apply 放行");
    assert!(
        res.get("verdict_waived").is_none() && res.get("gov_handoff_exemption").is_none(),
        "等值轮次不得带豁免标记"
    );
    assert_eq!(
        latest_basis_verified(&store, "T-VG-F2-SS-E"),
        serde_json::Value::Bool(true),
        "等值即界线后（严格 <），必须验证据"
    );
}

/// F2-1 同秒界线后：verdict 1_700_000_100.9 > 界线 1_700_000_100.75（秒尾）→
/// verified=true（秒尾不误判）。
#[test]
fn test_evidence_gate_same_second_after_boundary_verified() {
    let sha = sha256_hex(b"controlled evidence bytes v1");
    let (_dir, store, _ws, _sha) =
        seed_same_second_case("T-VG-F2-SS-A", 1_700_000_100.9, "evidence/r2/round.md", &sha);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F2-SS-A",
                "lease_token": "tok-T-VG-F2-SS-A",
                "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "同秒界线后 apply 放行");
    assert_eq!(
        latest_basis_verified(&store, "T-VG-F2-SS-A"),
        serde_json::Value::Bool(true),
        "同秒界线后必须验证据（秒尾不误判）"
    );
}

/// F2-1 跨秒对照：verdict 1_700_000_101.1（下一秒）→ verified=true（跨秒不误判）。
#[test]
fn test_evidence_gate_cross_second_after_boundary_verified() {
    let sha = sha256_hex(b"controlled evidence bytes v1");
    let (_dir, store, _ws, _sha) =
        seed_same_second_case("T-VG-F2-XS", 1_700_000_101.1, "evidence/r2/round.md", &sha);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let res = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F2-XS",
                "lease_token": "tok-T-VG-F2-XS",
                "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "跨秒界线后 apply 放行");
    assert_eq!(
        latest_basis_verified(&store, "T-VG-F2-XS"),
        serde_json::Value::Bool(true),
        "跨秒对照必须验证据"
    );
}

/// F2-3 同秒界线后 + 证据原件缺失 → E_REVIEW_EVIDENCE_MISSING 结构化拒绝，
/// status 与 task_events 零推进。
#[test]
fn test_evidence_gate_same_second_post_boundary_missing_evidence_rejected() {
    let (_dir, store, _ws, _sha) = seed_same_second_case(
        "T-VG-F2-SSM",
        1_700_000_100.9,
        "evidence/r2/missing.md",
        &sha256_hex(b"whatever"),
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F2-SSM",
                "lease_token": "tok-T-VG-F2-SSM",
                "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_MISSING",
        "同秒界线后缺证据文件必须在目标门禁结构化拒绝"
    );
    assert_no_gate_writes(&store, "T-VG-F2-SSM");
}

/// F2-3 同秒界线后 + 换件（声明哈希与实际字节不符）→
/// E_REVIEW_EVIDENCE_HASH_MISMATCH 结构化拒绝，status 与 task_events 零推进。
#[test]
fn test_evidence_gate_same_second_post_boundary_swapped_evidence_rejected() {
    let sha = sha256_hex(b"controlled evidence bytes v1");
    let wrong_sha = format!("{}0", &sha[..63]);
    let (_dir, store, _ws, _sha) = seed_same_second_case(
        "T-VG-F2-SSW",
        1_700_000_100.9,
        "evidence/r2/round.md",
        &wrong_sha,
    );
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-F2-SSW",
                "lease_token": "tok-T-VG-F2-SSW",
                "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_HASH_MISMATCH",
        "同秒界线后换件必须在目标门禁结构化拒绝"
    );
    assert_no_gate_writes(&store, "T-VG-F2-SSW");
}

/// F2 夹具（真实提交路径）：在 seed_trusted_archive 的真实 workspace 上用
/// handle_task_create 建真实任务（复用同一 capture 权威 instance；真实任务 id
/// 为 `{fixture_task_id}-NATIVE`，与夹具任务 id 独立避免 UNIQUE 冲突）并推进到
/// review 态，返回 (真实任务 id, verdict.submit 所需完整参数（contract/
/// role_contract 均取自 bootstrap 真实行，不伪造）, reviewer lease)。
fn seed_real_verdict_task(
    store: &TaskCollabStore,
    peer: &PeerCredential,
    ws_id: i64,
    fixture_task_id: &str,
) -> (String, serde_json::Value, serde_json::Value) {
    let task_id = format!("{fixture_task_id}-NATIVE");
    store
        .handle_task_create(
            peer.clone(),
            &serde_json::json!({
                "workspace_id": ws_id,
                "workspace_instance_id": format!("ws-inst-r2-{ws_id}"),
                "task_id": task_id,
                "title": "f2 native verdict",
                "steps": [{"action": "review", "target_file": "a.rs"}],
                "identity_policy": "legacy_identity_v1",
                "role_contracts": [
                    {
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
                    {"role": "adjudicator", "independence": "{}"}
                ],
            }),
        )
        .unwrap();
    let (step_id, contract_id, contract_hash, rc_lineage_id, rc_hash) = {
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'review' WHERE id = ?1",
            params![task_id],
        )
        .unwrap();
        let step_id: String = conn
            .query_row(
                "SELECT id FROM task_steps WHERE task_id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .unwrap();
        let (contract_id, contract_hash): (String, String) = conn
            .query_row(
                "SELECT contract_id, contract_hash FROM task_contract_revisions \
                 WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
                params![task_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let (rc_lineage_id, rc_hash): (String, String) = conn
            .query_row(
                "SELECT l.role_contract_lineage_id, r.role_contract_hash \
                 FROM role_contract_lineages l \
                 JOIN role_contract_revisions r \
                   ON r.role_contract_lineage_id = l.role_contract_lineage_id \
                 WHERE l.task_id = ?1 AND l.role = 'reviewer' AND r.revision = 1",
                params![task_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        (step_id, contract_id, contract_hash, rc_lineage_id, rc_hash)
    };
    register_agent_with_identity(
        store,
        peer,
        &format!("{fixture_task_id}-rev"),
        "rev-inst",
        "rev-session",
        "independent_reviewer",
    );
    let identity = lease_identity(
        &format!("{fixture_task_id}-rev"),
        "rev-session",
        "claude-test",
        "independent_reviewer",
    );
    let lease = store
        .handle_lease_acquire(
            peer.clone(),
            &serde_json::json!({
                "task_id": task_id,
                "role": "reviewer",
                "identity": identity,
            }),
        )
        .unwrap();
    let verdict_params = serde_json::json!({
        "task_id": task_id,
        "step_id": step_id,
        "verdict_id": format!("V-{task_id}"),
        "contract_id": contract_id,
        "contract_revision": 1,
        "contract_hash": contract_hash,
        "role_contract_id": rc_lineage_id,
        "role_contract_revision": 1,
        "role_contract_hash": rc_hash,
        "phase": "blind_first_pass",
        "view_manifest_hash": "sha256:view",
        "snapshot_id": "snapshot-f2",
        "clause_results": [{"clause_id": "C1", "decision": "pass"}],
        "findings": [],
        "overall": "pass",
        "attestation": "reviewed independently",
        "request_id": format!("req-{task_id}-verdict-1"),
        "identity": identity,
        "lease_token": lease["token"],
        "fencing_counter": lease["fencing_counter"],
    });
    (task_id, verdict_params, lease)
}

/// F2-1/F2-2 核心确定性复现：真实 handle_verdict_submit + 排队跨界。
///
/// blocker 线程开第二条同库连接 BEGIN IMMEDIATE 持锁，**在事务内**插入
/// gov_gate_boundary（authoritative_timestamp=插入时刻+0.2s），发「已锁」信号
/// 后持锁 1500ms 再 COMMIT；主线程收到信号后调 handle_verdict_submit（在
/// begin_immediate_with_retry 排队，backoff [100,300,750,1500]ms×5 次足够跨过
/// 1.5s 持锁）。断言：读回 submitted_at > 界线 ts 且全精度；随后真实证据走
/// handle_task_apply → basis evidence_verified=true（非 grace）。
/// 旧代码在锁前采样秒级截断值 → submitted_at(整秒) < 界线 → grace →
/// 本测试确定性变红（F2-1 要求的「同秒稍后提交被记为界线前」复现）。
#[test]
fn test_verdict_submit_same_second_after_boundary_not_grace() {
    let (dir, store, ws_id, sha) = seed_trusted_archive("T-F2-WS");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let (native_id, params, lease) = seed_real_verdict_task(&store, &peer, ws_id, "T-F2-RACE");
    let verdict_id = format!("V-{native_id}");
    let db_path = dir.path().join("r2-remed.db");

    let pair = std::sync::Arc::new((
        std::sync::Mutex::new(false),
        std::sync::Condvar::new(),
    ));
    let pair2 = pair.clone();
    let db_path2 = db_path.clone();
    let blocker = std::thread::spawn(move || {
        let conn = Connection::open(&db_path2).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
        let boundary_ts = task_now_ts() + 0.2;
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                boundary_ts,
            ],
        )
        .unwrap();
        let (lock, cvar) = &*pair2;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        conn.execute_batch("COMMIT;").unwrap();
        boundary_ts
    });
    // 等「已锁」信号（界线已插入、写锁已被 blocker 持有）
    {
        let (lock, cvar) = &*pair;
        let mut ready = lock.lock().unwrap();
        let start = std::time::Instant::now();
        while !*ready {
            if start.elapsed() > std::time::Duration::from_secs(30) {
                panic!("blocker 线程 30s 未就绪（BEGIN IMMEDIATE / 界线插入失败）");
            }
            let (guard, _timeout) = cvar
                .wait_timeout(ready, std::time::Duration::from_millis(250))
                .unwrap();
            ready = guard;
        }
    }
    // 真实提交：在 begin_immediate_with_retry 排队，跨界后取得写事务再采时
    let res = store.handle_verdict_submit(peer.clone(), &params).unwrap();
    assert_eq!(res["replayed"], false, "真实提交（非重放）");
    let boundary_ts = blocker.join().unwrap();

    let (submitted_at, event_ts): (f64, f64) = {
        let conn = store.conn.lock().unwrap();
        let sa: f64 = conn
            .query_row(
                "SELECT submitted_at FROM task_verdict_events WHERE verdict_id = ?1",
                params![&verdict_id],
                |r| r.get(0),
            )
            .unwrap();
        let et: f64 = conn
            .query_row(
                "SELECT authoritative_timestamp FROM task_events \
                 WHERE task_id = ?1 AND reason_code = 'verdict_submitted' \
                 ORDER BY event_id DESC LIMIT 1",
                params![&native_id],
                |r| r.get(0),
            )
            .unwrap();
        (sa, et)
    };
    assert!(
        submitted_at > boundary_ts,
        "submitted_at={submitted_at} 必须严格晚于界线 boundary_ts={boundary_ts}\
         （排队跨界后提交不得被截断记为界线前）"
    );
    assert!(
        submitted_at.fract() > 0.0,
        "submitted_at 必须全精度（旧代码秒级截断恒 .0）"
    );
    assert_eq!(submitted_at, event_ts, "verdict 行与摘要事件时间同值");

    // 真实证据链 → apply → basis evidence_verified=true（非 grace）
    {
        let conn = store.conn.lock().unwrap();
        insert_reviewer_pass_handoff_evidence(
            &conn,
            &native_id,
            &verdict_id,
            "he-f2r-1",
            "req-f2r-1",
            1_700_000_210.0,
            100,
            "evidence/r2/round.md",
            &sha,
        );
        insert_adjudicator_accepted_handoff_evidence(
            &conn,
            &native_id,
            "he-f2r-2",
            "req-f2r-2",
            1_700_000_220.0,
            200,
            "evidence/r2/round.md",
            &sha,
        );
    }
    let applied = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": &native_id,
                "lease_token": lease["token"],
                "fencing_counter": lease["fencing_counter"],
            }),
        )
        .unwrap();
    assert_eq!(
        applied["status"], "applied",
        "同秒界线后真实提交 + 完整证据 apply 放行"
    );
    assert_eq!(
        latest_basis_verified(&store, &native_id),
        serde_json::Value::Bool(true),
        "排队跨界后提交必须验证据（非 grace）"
    );
}

/// F2-2 真实提交路径精度：submitted_at 全精度（小数部分 > 0，旧代码恒 .0），
/// verdict 行与摘要事件（task_events）时间同值。
#[test]
fn test_verdict_submit_submitted_at_full_precision() {
    let (dir, store, ws_id, _sha) = seed_trusted_archive("T-F2-PREC");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let (native_id, params, _lease) = seed_real_verdict_task(&store, &peer, ws_id, "T-F2-PREC");
    let verdict_id = format!("V-{native_id}");
    let res = store.handle_verdict_submit(peer.clone(), &params).unwrap();
    assert_eq!(res["replayed"], false);
    let (submitted_at, event_ts): (f64, f64) = {
        let conn = store.conn.lock().unwrap();
        let sa: f64 = conn
            .query_row(
                "SELECT submitted_at FROM task_verdict_events WHERE verdict_id = ?1",
                params![&verdict_id],
                |r| r.get(0),
            )
            .unwrap();
        let et: f64 = conn
            .query_row(
                "SELECT authoritative_timestamp FROM task_events \
                 WHERE task_id = ?1 AND reason_code = 'verdict_submitted' \
                 ORDER BY event_id DESC LIMIT 1",
                params![&native_id],
                |r| r.get(0),
            )
            .unwrap();
        (sa, et)
    };
    assert!(
        submitted_at.fract() > 0.0,
        "submitted_at={submitted_at} 必须全精度（旧代码 clock.now_secs() 截断恒 .0）"
    );
    assert_eq!(submitted_at, event_ts, "verdict 行与摘要事件时间同值");
}

/// F2-2 旧数据兼容 + 历史不重写：预置一条秒级整 submitted_at 的旧 verdict 行
/// （1_700_000_099.0，界线 1_700_000_100.75 之前 → grace 语义），再真实提交新
/// verdict，断言旧行 submitted_at 原样（历史行不重放写）、新行全精度。
#[test]
fn test_verdict_submit_legacy_whole_second_compat() {
    let (dir, store, ws_id, _sha) = seed_trusted_archive("T-F2-LEG");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let (native_id, params, _lease) = seed_real_verdict_task(&store, &peer, ws_id, "T-F2-LEG");
    let verdict_id = format!("V-{native_id}");
    {
        let conn = store.conn.lock().unwrap();
        // 界线（同秒三态锚点）+ 旧行（秒级整，界线前）
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, '', '', 'gov_gate_boundary', ?2, 'arm', 'reviewer', 1, ?3)",
            params![
                crate::daemon::task_collab::task_collab_lifecycle_apply::ws_gate_anchor(ws_id),
                serde_json::json!({"workspace_id": ws_id}).to_string(),
                1_700_000_100.75_f64,
            ],
        )
        .unwrap();
        insert_gate_verdict_at(&conn, "V-F2-LEG-OLD", &native_id, "pass", 1_700_000_099.0);
    }
    let res = store.handle_verdict_submit(peer.clone(), &params).unwrap();
    assert_eq!(res["replayed"], false);
    let rows: Vec<(String, f64)> = {
        let conn = store.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT verdict_id, submitted_at FROM task_verdict_events \
                 WHERE task_id = ?1 ORDER BY id ASC",
            )
            .unwrap();
        let rows = stmt
            .query_map(params![&native_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        rows
    };
    assert_eq!(rows.len(), 2, "旧行 + 新行各一条");
    assert_eq!(rows[0].0, "V-F2-LEG-OLD");
    assert_eq!(
        rows[0].1, 1_700_000_099.0,
        "旧 verdict 行 submitted_at 必须原样（历史行不重放写）"
    );
    assert_eq!(rows[1].0, verdict_id);
    assert!(
        rows[1].1.fract() > 0.0,
        "新 verdict 行 submitted_at 必须全精度"
    );
}

/// F2-2 重放不改写：同 request_id 重复真实提交 → 幂等返回原 verdict，
/// submitted_at 不变（verdict 行与摘要事件均不重放写）。
#[test]
fn test_verdict_submit_replay_preserves_original_submitted_at() {
    let (dir, store, ws_id, _sha) = seed_trusted_archive("T-F2-REPLAY");
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let (native_id, params, _lease) = seed_real_verdict_task(&store, &peer, ws_id, "T-F2-REPLAY");
    let verdict_id = format!("V-{native_id}");
    let first = store.handle_verdict_submit(peer.clone(), &params).unwrap();
    assert_eq!(first["replayed"], false);
    let before: f64 = {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT submitted_at FROM task_verdict_events WHERE verdict_id = ?1",
            params![&verdict_id],
            |r| r.get(0),
        )
        .unwrap()
    };
    // 等待一段时间，确保若重放错误改写时间戳，新旧值必然不同
    std::thread::sleep(std::time::Duration::from_millis(50));
    let replay = store.handle_verdict_submit(peer.clone(), &params).unwrap();
    assert_eq!(replay["verdict_id"], first["verdict_id"], "幂等返回原 verdict");
    assert_eq!(replay["replayed"], true);
    let after: f64 = {
        let conn = store.conn.lock().unwrap();
        conn.query_row(
            "SELECT submitted_at FROM task_verdict_events WHERE verdict_id = ?1",
            params![&verdict_id],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(before, after, "重放不得改写原 submitted_at");
    let (verdict_rows, event_rows): (i64, i64) = {
        let conn = store.conn.lock().unwrap();
        let vr: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_verdict_events WHERE task_id = ?1",
                params![&native_id],
                |r| r.get(0),
            )
            .unwrap();
        let er: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events \
                 WHERE task_id = ?1 AND reason_code = 'verdict_submitted'",
                params![&native_id],
                |r| r.get(0),
            )
            .unwrap();
        (vr, er)
    };
    assert_eq!(verdict_rows, 1, "重放不得新增 verdict 行");
    assert_eq!(event_rows, 1, "重放不得新增摘要事件");
}
