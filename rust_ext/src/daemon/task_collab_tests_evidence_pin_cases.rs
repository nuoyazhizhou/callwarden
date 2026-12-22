//! REQ15-R2-ADAPT（T-1797728137302-c2cc69ac）：R2 证据钉扎增量测试
//!（边界/归属/竞态/故障/跨重启重放恢复）。
//!
//! 独立于 evidence_pin 主九例：单件与累计配额（等值放行/超一字节拒绝）、
//! 跨角色归属分离（S-3）、首钉改版拒绝（X4 前版缺失）、归档故障注入、
//! store 重启后重放复用原回执（X7）、并发同证据交接（X3）。
//! 夹具仅限测试域（r2case_* 自含，不与 evidence_pin 模块共享符号）；
//! 全部走真实 report/handoff 写入，不以手工插入预期事件替代。

use super::*;
use super::support::*;

use std::sync::atomic::{AtomicI64, Ordering};

static R2CASE_WS_SEQ: AtomicI64 = AtomicI64::new(970_001);

/// R2 增量夹具：临时目录作任务绑定 workspace 可信根 + capture/binding + 真实
/// 证据原件 evidence/r2/round.md。返回 (dir, store, ws_id, 证据 sha256)。
/// store 的 db 固定为 dir 内 r2exec.db（跨重启测试按此路径重建）。
fn r2case_seed_archive(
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
    let ws_id = R2CASE_WS_SEQ.fetch_add(1, Ordering::SeqCst);
    let conn = store.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO workspaces (id, name, root_path, created_at, is_active) \
         VALUES (?1, 'r2case-ws', ?2, ?3, 1)",
        params![ws_id, root, 1_700_000_000.0_f64],
    )
    .unwrap();
    let root_hash = crate::canonicalize::sha256_hex(root.as_bytes());
    let manifest_payload = serde_json::json!({
        "workspace_id": ws_id,
        "workspace_name": "r2case-ws",
        "root_path_hash": root_hash,
        "manifest_format_version": "workspace-manifest-c14n/v1",
    });
    let manifest_payload_json = manifest_payload.to_string();
    let manifest_hash = crate::canonicalize::sha256_hex(manifest_payload_json.as_bytes());
    let instance = format!("ws-inst-r2case-{ws_id}");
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
            format!("cap-r2case-{task_id}"),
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
            format!("tb-r2case-{task_id}"),
            format!("cap-r2case-{task_id}"),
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

/// R2 增量夹具：预插 workspace 界线事件（模拟 R1 首启已落账）。
fn r2case_insert_boundary(conn: &Connection, ws_id: i64, ts: f64) {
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

/// R2 增量夹具：完整 provenance 的 verdict（stepless 传空串；带 step 任务
/// 传同 source step_id，reviewer_identity 与 handoff identity 逐字段一致）。
fn r2case_insert_verdict(
    conn: &Connection,
    verdict_id: &str,
    task_id: &str,
    overall: &str,
    submitted_at: f64,
    reviewer_identity: &Value,
    ws_id: i64,
    step_id: &str,
) {
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, \
          phase, reviewer_identity, clause_results, findings, overall, attestation, \
          submitted_at, normalization_version, normalization_rules_hash, step_id, \
          snapshot_id, view_manifest_hash, workspace_id) \
         VALUES (?1, ?2, ?3, 1, 'sha256:tc', 'blind_first_pass', ?4, '[]', '[]', ?5, \
                 'attested', ?6, 'verdict-normalization/v1', 'sha256:vg-norm', \
                 ?7, 'snap-r2case', 'sha256:view', ?8)",
        params![
            verdict_id,
            task_id,
            format!("TC-{task_id}"),
            reviewer_identity.to_string(),
            overall,
            submitted_at,
            step_id,
            ws_id,
        ],
    )
    .unwrap();
}

/// R2 增量夹具：参数化 role 的 active lease（identity 逐字段一致）。
fn r2case_seed_lease(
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
         VALUES (?1, ?2, ?3, ?4, 'r2case-agent', 'r2case-sess', 'sage-2.1-flash', \
                 ?5, ?6, 1700000000.0, 1893456000.0, 'active')",
        params![
            ws_id,
            format!("L-r2case-{task_id}-{role}"),
            task_id,
            role,
            sha256_hex(token.as_bytes()),
            counter,
        ],
    )
    .unwrap();
    drop(conn);
}

/// R2-RECEIPT 夹具：executor Role Contract（lineage + revision 1，revision 链
/// 连续）。整改退回创建 remediation binding 的前置治理事实
///（bind_step_to_executor_role_contract 要求任务已有当前 Executor Role Contract）。
fn r2case_seed_executor_role_contract(store: &TaskCollabStore, task_id: &str, ws_id: i64) {
    let conn = store.conn.lock().unwrap();
    let lineage_id = format!("rcl-{task_id}-executor");
    conn.execute(
        "INSERT INTO role_contract_lineages \
         (role_contract_lineage_id, task_id, workspace_id, role, \
          created_by, authoritative_created_at) \
         VALUES (?1, ?2, ?3, 'executor', 'test', ?4)",
        params![lineage_id, task_id, ws_id, 1_700_000_000.0_f64],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO role_contract_revisions \
         (role_contract_revision_id, role_contract_lineage_id, revision, \
          supersedes_revision_id, canonical_payload_json, canonicalization_version, \
          canonicalization_rules_hash, role_contract_hash, created_by, \
          authoritative_created_at) \
         VALUES (?1, ?2, 1, NULL, '{}', 'role-contract-c14n/v1', 'test-rules-hash', \
                 'sha256:rc', 'test', ?3)",
        params![
            format!("rcr-{task_id}-executor-r1"),
            lineage_id,
            1_700_000_000.0_f64
        ],
    )
    .unwrap();
}

/// R2 增量夹具：与 lease 逐字段一致的完整 identity。
fn r2case_identity(role: &str) -> Value {
    serde_json::json!({
        "agent_id": "r2case-agent",
        "agent_instance_id": "r2case-inst",
        "client_id": "workbuddy-local",
        "model_id": "sage-2.1-flash",
        "session_id": "r2case-sess",
        "role": role,
    })
}

/// R2 增量夹具：钉扎事件计数。
fn r2case_pin_count(store: &TaskCollabStore, task_id: &str) -> i64 {
    let conn = store.conn.lock().unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM task_events \
         WHERE task_id = ?1 AND reason_code = 'evidence_pinned'",
        params![task_id],
        |r| r.get(0),
    )
    .unwrap()
}

/// R2 增量夹具：归属事件计数。
fn r2case_attributed_count(store: &TaskCollabStore, task_id: &str) -> i64 {
    let conn = store.conn.lock().unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM task_events \
         WHERE task_id = ?1 AND reason_code = 'evidence_attributed'",
        params![task_id],
        |r| r.get(0),
    )
    .unwrap()
}

/// X6/配额边界：单件 8 MiB 等值放行；8 MiB + 1 字节 → E_EVIDENCE_SIZE_LIMIT
/// 整体拒绝、零追加钉扎（metadata 预检 + 流式限额+1 字节）。
#[test]
fn test_case_single_object_limit_exact_and_over() {
    let (_dir, store, ws_id, _sha) = r2case_seed_archive("T-CASE-SINGLE", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-SINGLE",
            "T-CASE-SINGLE",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2case_seed_lease(&store, "T-CASE-SINGLE", ws_id, "tok-case-single", 1, "reviewer");
    // 8 MiB 等值：放行并钉扎 v1
    let exact = vec![0xABu8; 8 * 1048576];
    let exact_sha = sha256_hex(&exact);
    std::fs::write(_dir.path().join("evidence").join("big_exact.md"), &exact).unwrap();
    let handoff_exact = serde_json::json!({
        "task_id": "T-CASE-SINGLE", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case single exact",
        "independence_requirement": "required", "request_id": "req-case-single-1",
        "step_id": Value::Null, "report_request_id": "req-case-single-report",
        "evidence_path": "evidence/big_exact.md", "evidence_hash": format!("sha256:{exact_sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-single", "fencing_counter": 1,
    });
    let res = store.handle_task_handoff(peer.clone(), &handoff_exact).unwrap();
    assert_eq!(res["replayed"], false);
    assert_eq!(
        r2case_pin_count(&store, "T-CASE-SINGLE"),
        1,
        "8 MiB 等值放行"
    );
    // 8 MiB + 1 字节：E_EVIDENCE_SIZE_LIMIT（整体拒绝、零追加）
    let over = vec![0xCDu8; 8 * 1048576 + 1];
    let over_sha = sha256_hex(&over);
    std::fs::write(_dir.path().join("evidence").join("big_over.md"), &over).unwrap();
    let mut handoff_over = handoff_exact.clone();
    handoff_over["request_id"] = Value::String("req-case-single-2".into());
    handoff_over["evidence_path"] = Value::String("evidence/big_over.md".into());
    handoff_over["evidence_hash"] = Value::String(format!("sha256:{over_sha}"));
    let err = store.handle_task_handoff(peer, &handoff_over).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_SIZE_LIMIT",
        "单件超一字节整体拒绝"
    );
    assert_eq!(
        r2case_pin_count(&store, "T-CASE-SINGLE"),
        1,
        "超限零追加钉扎"
    );
}

/// X6/累计配额：显式改版 v1..v8 各 8 MiB（唯一归档对象累计 64 MiB 等值）
/// 全部放行；v9 再追加 8 MiB → E_EVIDENCE_SIZE_LIMIT（等值放行、超一字节即拒）。
#[test]
fn test_case_task_total_quota_cumulative_revisions() {
    let (_dir, store, ws_id, _sha) = r2case_seed_archive("T-CASE-QUOTA", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-QUOTA",
            "T-CASE-QUOTA",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2case_seed_lease(&store, "T-CASE-QUOTA", ws_id, "tok-case-quota", 1, "reviewer");
    let evidence_abs = _dir.path().join("evidence").join("q.md");
    let mut prev_sha = String::new();
    for version in 1..=8i64 {
        let content = vec![version as u8; 8 * 1048576];
        let content_sha = sha256_hex(&content);
        std::fs::write(&evidence_abs, &content).unwrap();
        let mut handoff = serde_json::json!({
            "task_id": "T-CASE-QUOTA", "from_role": "reviewer", "outcome": "reviewer_pass",
            "next_role": "adjudicator", "next_action": "adjudicate",
            "reason": format!("case quota v{version}"),
            "independence_requirement": "required",
            "request_id": format!("req-case-quota-{version}"),
            "step_id": Value::Null, "report_request_id": "req-case-quota-report",
            "evidence_path": "evidence/q.md",
            "evidence_hash": format!("sha256:{content_sha}"),
            "identity": r2case_identity("reviewer"),
            "lease_token": "tok-case-quota", "fencing_counter": 1,
        });
        if version > 1 {
            handoff["evidence_revision"] = serde_json::json!({
                "reason": format!("quota revision {version}"),
                "previous_sha256": format!("sha256:{prev_sha}"),
            });
        }
        let res = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
        assert_eq!(res["replayed"], false, "v{version} 提交成功");
        assert_eq!(
            r2case_pin_count(&store, "T-CASE-QUOTA"),
            version,
            "v{version} 追加钉扎"
        );
        prev_sha = content_sha;
    }
    // v9：64 MiB 等值已满，再追加 8 MiB → 累计配额拒绝
    let content9 = vec![9u8; 8 * 1048576];
    let sha9 = sha256_hex(&content9);
    std::fs::write(&evidence_abs, &content9).unwrap();
    let handoff9 = serde_json::json!({
        "task_id": "T-CASE-QUOTA", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case quota v9",
        "independence_requirement": "required", "request_id": "req-case-quota-9",
        "step_id": Value::Null, "report_request_id": "req-case-quota-report",
        "evidence_path": "evidence/q.md", "evidence_hash": format!("sha256:{sha9}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-quota", "fencing_counter": 1,
        "evidence_revision": {
            "reason": "quota revision 9",
            "previous_sha256": format!("sha256:{prev_sha}"),
        },
    });
    let err = store.handle_task_handoff(peer, &handoff9).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_SIZE_LIMIT",
        "64 MiB 累计等值后再超即拒"
    );
    assert_eq!(
        r2case_pin_count(&store, "T-CASE-QUOTA"),
        8,
        "配额拒绝不追加版本"
    );
}

/// S-3 归属分离：report（executor）钉 v1 后，reviewer 轮次同路径同哈希
/// handoff 复用字节与归档、另写本次归属记录（role=reviewer、round=本次
/// request_id），不沿用首个提交人身份、不新建版本、不重复归档。
#[test]
fn test_case_attribution_separation_across_roles() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-ATTR", "in_progress", true);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
    }
    // executor report 钉 v1（首个提交人 = executor）
    let report = store
        .handle_task_report(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-CASE-ATTR", "step_id": "T-CASE-ATTR-s1",
                "summary": "case attr report", "success": true,
                "snapshot_id": "snap-r2case-attr",
                "evidence_path": "evidence/r2/round.md",
                "evidence_hash": format!("sha256:{sha}"),
                "request_id": "req-case-attr-report",
                "identity": r2case_identity("executor"),
                "agent_session_id": "r2case-sess",
            }),
        )
        .unwrap();
    assert_eq!(report["status"], "review");
    assert_eq!(r2case_pin_count(&store, "T-CASE-ATTR"), 1, "report 钉 v1");
    assert_eq!(r2case_attributed_count(&store, "T-CASE-ATTR"), 0);
    // reviewer 轮次同路径同哈希 handoff → 归属复用
    {
        let conn = store.conn.lock().unwrap();
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-ATTR",
            "T-CASE-ATTR",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "T-CASE-ATTR-s1",
        );
    }
    r2case_seed_lease(&store, "T-CASE-ATTR", ws_id, "tok-case-attr", 1, "reviewer");
    let handoff = serde_json::json!({
        "task_id": "T-CASE-ATTR", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case attr reuse",
        "independence_requirement": "required", "request_id": "req-case-attr-r1",
        "step_id": "T-CASE-ATTR-s1", "report_request_id": "req-case-attr-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-attr", "fencing_counter": 1,
    });
    let res = store.handle_task_handoff(peer, &handoff).unwrap();
    assert_eq!(res["replayed"], false, "新轮次非重放");
    assert_eq!(
        r2case_pin_count(&store, "T-CASE-ATTR"),
        1,
        "同哈希复用不新建版本"
    );
    assert_eq!(
        r2case_attributed_count(&store, "T-CASE-ATTR"),
        1,
        "另写本次归属记录"
    );
    let conn = store.conn.lock().unwrap();
    let raw: String = conn
        .query_row(
            "SELECT reason FROM task_events WHERE task_id = 'T-CASE-ATTR' \
             AND reason_code = 'evidence_attributed' \
             ORDER BY event_id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let attr: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(attr["role"], "reviewer", "归属记录记本次操作角色");
    assert_eq!(attr["round"], "req-case-attr-r1", "归属记录记本次轮次");
    assert_eq!(
        attr["reused_from_version"], 1,
        "归属记录引用复用来源版本"
    );
    assert_eq!(attr["sha256"], sha, "归属记录绑定复用字节");
}

/// X4 前版缺失：首钉（无任何钉扎版本）携带显式改版声明 →
/// E_EVIDENCE_DRIFT_REJECTED（改版只能对已钉扎版本显式追加）。
#[test]
fn test_case_first_pin_with_revision_declared_rejected() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-REV0", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-REV0",
            "T-CASE-REV0",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2case_seed_lease(&store, "T-CASE-REV0", ws_id, "tok-case-rev0", 1, "reviewer");
    let handoff = serde_json::json!({
        "task_id": "T-CASE-REV0", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case rev0",
        "independence_requirement": "required", "request_id": "req-case-rev0-1",
        "step_id": Value::Null, "report_request_id": "req-case-rev0-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-rev0", "fencing_counter": 1,
        "evidence_revision": {
            "reason": "first pin must not declare revision",
            "previous_sha256": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        },
    });
    let err = store.handle_task_handoff(peer, &handoff).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_DRIFT_REJECTED",
        "首钉携带改版声明即拒绝（前版缺失）"
    );
    assert_eq!(r2case_pin_count(&store, "T-CASE-REV0"), 0, "拒绝零钉扎");
}

/// 故障注入：workspace 根下 evidence-archive 被文件占位 → 归档目录创建失败
/// → E_EVIDENCE_ARCHIVE_UNAVAILABLE，事务整体回滚（状态不推进、零钉扎）。
#[test]
fn test_case_archive_dir_unavailable() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-ARCHFAIL", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-ARCHFAIL",
            "T-CASE-ARCHFAIL",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2case_seed_lease(&store, "T-CASE-ARCHFAIL", ws_id, "tok-case-archfail", 1, "reviewer");
    // 归档根被同名文件占位：目录创建必然失败
    std::fs::write(_dir.path().join("evidence-archive"), b"not a directory").unwrap();
    let handoff = serde_json::json!({
        "task_id": "T-CASE-ARCHFAIL", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case archfail",
        "independence_requirement": "required", "request_id": "req-case-archfail-1",
        "step_id": Value::Null, "report_request_id": "req-case-archfail-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-archfail", "fencing_counter": 1,
    });
    let err = store.handle_task_handoff(peer, &handoff).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_ARCHIVE_UNAVAILABLE",
        "归档目录不可用结构化拒绝"
    );
    assert_eq!(
        r2case_pin_count(&store, "T-CASE-ARCHFAIL"),
        0,
        "归档故障零钉扎"
    );
    let conn = store.conn.lock().unwrap();
    let status: String = conn
        .query_row(
            "SELECT status FROM tasks WHERE id = 'T-CASE-ARCHFAIL'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "review", "归档故障不推进状态");
}

/// X7 跨重启重放：store 关闭重开后（同持久 db），同 request_id 同载荷
/// handoff 仍复用原回执（replayed=true、event_id 相同），不重复钉扎。
#[test]
fn test_case_replay_after_store_reopen() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-REOPEN", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-REOPEN",
            "T-CASE-REOPEN",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2case_seed_lease(&store, "T-CASE-REOPEN", ws_id, "tok-case-reopen", 1, "reviewer");
    let handoff = serde_json::json!({
        "task_id": "T-CASE-REOPEN", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case reopen",
        "independence_requirement": "required", "request_id": "req-case-reopen-1",
        "step_id": Value::Null, "report_request_id": "req-case-reopen-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-reopen", "fencing_counter": 1,
    });
    let first = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(first["replayed"], false);
    assert_eq!(r2case_pin_count(&store, "T-CASE-REOPEN"), 1);
    // 模拟进程重启：drop 全部内存状态后按同一路径重建 store
    let db_path = _dir.path().join("r2exec.db");
    drop(store);
    let store2 = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let replay = store2.handle_task_handoff(peer, &handoff).unwrap();
    assert_eq!(
        replay["replayed"], true,
        "重启后同载荷仍复用原回执（持久重放语义）"
    );
    assert_eq!(replay["event_id"], first["event_id"], "原 event_id 不变");
    // R2-RECEIPT-2（S-1797816971923-bead3a0c）：重放回执按信封逐字段复用原
    // 业务结果——除 replayed 标记外与首写响应一致（status/request_id/
    // remediation_step_id/assignment_id/completed_assignment_ids）。
    assert_eq!(replay["status"], first["status"], "重放 status 取首写状态");
    assert_eq!(replay["request_id"], first["request_id"]);
    assert_eq!(replay["remediation_step_id"], first["remediation_step_id"]);
    assert_eq!(replay["assignment_id"], first["assignment_id"]);
    assert_eq!(
        replay["completed_assignment_ids"],
        first["completed_assignment_ids"],
        "重放复用首写 completed_assignment_ids 终值"
    );
    assert_eq!(
        r2case_pin_count(&store2, "T-CASE-REOPEN"),
        1,
        "重启重放不重复钉扎"
    );
    assert_eq!(
        r2case_attributed_count(&store2, "T-CASE-REOPEN"),
        0,
        "重放不产生归属事件"
    );
    // ---- X5：重启后同 request_id 异载荷 → 结构化拒绝（持久语义不随进程丢失）。
    let mut mismatch = handoff.clone();
    mismatch["reason"] = Value::String("case reopen tampered payload".into());
    let err = store2
        .handle_task_handoff(peer.clone(), &mismatch)
        .unwrap_err();
    assert_eq!(
        err.code, "E_REQUEST_ID_REUSE_MISMATCH",
        "重启后同 id 异载荷仍 fail-closed"
    );
    assert_eq!(r2case_pin_count(&store2, "T-CASE-REOPEN"), 1, "拒绝不追加");
    // ---- X9（handoff 侧）：跨身份被租约 identity 校验先于重放拦截
    //（fail-closed 更早）；重放层身份三元组比对由下方 report 侧完整验证。
    let mut cross = handoff.clone();
    let mut cross_identity = r2case_identity("reviewer");
    cross_identity["session_id"] = Value::String("r2case-sess-other".into());
    cross["identity"] = cross_identity;
    assert!(
        store2.handle_task_handoff(peer.clone(), &cross).is_err(),
        "跨身份 handoff 必须被拒（租约校验先于重放）"
    );
    assert_eq!(r2case_pin_count(&store2, "T-CASE-REOPEN"), 1, "拒绝不追加");

    // ---- AC-2/5/6：report 持久精确重放矩阵（独立任务，重启前后对照）。
    let (_dir2, store3, ws_id2, sha2) =
        r2case_seed_archive("T-CASE-REOPEN-RP", "in_progress", true);
    {
        let conn = store3.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id2, 1_700_000_100.0);
    }
    let report_params = serde_json::json!({
        "task_id": "T-CASE-REOPEN-RP", "step_id": "T-CASE-REOPEN-RP-s1",
        "summary": "case reopen report", "success": true,
        "snapshot_id": "snap-case-reopen-rp",
        "evidence_path": "evidence/r2/round.md",
        "evidence_hash": format!("sha256:{sha2}"),
        "request_id": "req-case-reopen-rp",
        "identity": r2case_identity("executor"),
        "agent_session_id": "r2case-sess",
    });
    let first_report = store3
        .handle_task_report(peer.clone(), &report_params)
        .unwrap();
    assert_eq!(
        first_report.get("replayed"),
        None,
        "fresh report 回执不带 replayed 字段（形状不变）"
    );
    let first_report_event: i64 = {
        let conn = store3.conn.lock().unwrap();
        conn.query_row(
            "SELECT event_id FROM task_events \
             WHERE task_id = 'T-CASE-REOPEN-RP' AND reason_code = 'reported' \
             ORDER BY event_id ASC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    // 模拟 daemon 重启：drop 全部内存状态后按同一路径重建 store
    let db_path2 = _dir2.path().join("r2exec.db");
    drop(store3);
    let store4 = TaskCollabStore::new(&db_path2)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let replay_report = store4
        .handle_task_report(peer.clone(), &report_params)
        .unwrap();
    assert_eq!(
        replay_report["replayed"], true,
        "report 重启后同 id 同载荷复用原回执（AC-5 持久重放）"
    );
    assert_eq!(
        replay_report["event_id"], first_report_event,
        "report 重放回执指向原 reported 事件"
    );
    // R2-RECEIPT-1（S-1797816971923-bead3a0c）：report 重放回执核信封字段——
    // status/change_ids/completed_assignment_ids/assignment_id/remediation_step_id
    // 与首写响应逐字段一致（除 replayed 标记外原业务结果一致）。
    assert_eq!(replay_report["status"], first_report["status"]);
    assert_eq!(replay_report["request_id"], first_report["request_id"]);
    assert_eq!(replay_report["change_ids"], first_report["change_ids"]);
    assert_eq!(
        replay_report["completed_assignment_ids"],
        first_report["completed_assignment_ids"]
    );
    assert_eq!(replay_report["assignment_id"], first_report["assignment_id"]);
    assert_eq!(
        replay_report["remediation_step_id"],
        first_report["remediation_step_id"]
    );
    assert_eq!(
        r2case_attributed_count(&store4, "T-CASE-REOPEN-RP"),
        0,
        "report 重放不产生归属事件"
    );
    // X5：重启后同 id 异载荷 report → 拒绝。
    let mut bad_report = report_params.clone();
    bad_report["summary"] = Value::String("case reopen tampered summary".into());
    let err = store4
        .handle_task_report(peer.clone(), &bad_report)
        .unwrap_err();
    assert_eq!(
        err.code, "E_REQUEST_ID_REUSE_MISMATCH",
        "重启后同 id 异载荷 report fail-closed"
    );
    // X9（report 侧）：同 peer（claim 所有者一致）不同 agent_session_id
    //（identity.session_id 与 agent_session_id 一致地更换，通过参数一致性校验，
    // 到达重放层）→ 重放层身份三元组比对拒绝，跨身份读他人回执不可行。
    let mut cross_report = report_params.clone();
    let mut cross_identity = r2case_identity("executor");
    cross_identity["session_id"] = Value::String("r2case-sess-other".into());
    cross_report["identity"] = cross_identity;
    cross_report["agent_session_id"] = Value::String("r2case-sess-other".into());
    let err = store4
        .handle_task_report(peer.clone(), &cross_report)
        .unwrap_err();
    assert_eq!(
        err.code, "E_REQUEST_ID_REUSE_MISMATCH",
        "跨身份（session 不同）report 重放被拒（X9）"
    );
}

/// X3 并发：两线程并发同证据（同路径同哈希）不同 request_id 的 handoff——
/// SQLite 单写者串行化下恰一者钉 v1、另一者归属复用；两请求均成功、
/// 归档字节一致、无部分状态。
#[test]
fn test_case_concurrent_handoff_same_evidence() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-CONC", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-CONC",
            "T-CASE-CONC",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2case_seed_lease(&store, "T-CASE-CONC", ws_id, "tok-case-conc", 1, "reviewer");
    let handoff_a = serde_json::json!({
        "task_id": "T-CASE-CONC", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case conc a",
        "independence_requirement": "required", "request_id": "req-case-conc-a",
        "step_id": Value::Null, "report_request_id": "req-case-conc-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-conc", "fencing_counter": 1,
    });
    let mut handoff_b = handoff_a.clone();
    handoff_b["request_id"] = Value::String("req-case-conc-b".into());
    handoff_b["reason"] = Value::String("case conc b".into());
    let store_a = Arc::new(store);
    let store_b = Arc::clone(&store_a);
    let store_check = Arc::clone(&store_a);
    let peer_a = peer.clone();
    let peer_b = peer;
    let t1 = std::thread::spawn(move || store_a.handle_task_handoff(peer_a, &handoff_a));
    let t2 = std::thread::spawn(move || store_b.handle_task_handoff(peer_b, &handoff_b));
    let r1 = t1.join().unwrap();
    let r2 = t2.join().unwrap();
    let res1 = r1.unwrap();
    let res2 = r2.unwrap();
    assert_eq!(
        res1["replayed"], false,
        "先到者执行真实钉扎（SQLite 串行化顺序）"
    );
    assert_eq!(res2["replayed"], false, "后到者是新轮次非重放");
    let conn = store_check.conn.lock().unwrap();
    let pin_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_events \
             WHERE task_id = 'T-CASE-CONC' AND reason_code = 'evidence_pinned'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let attributed_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_events \
             WHERE task_id = 'T-CASE-CONC' AND reason_code = 'evidence_attributed'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(pin_count, 1, "并发同证据恰一者钉扎");
    assert_eq!(attributed_count, 1, "另一者归属复用");
}

/// X6 读中增长（静态投影）：归档现有对象比声明内容长（验证过程中被追加的
/// 终态）→ 尺寸预检不符 → E_EVIDENCE_ARCHIVE_CONFLICT，整体拒绝、现有对象
/// 原样保留、零钉扎、状态不推进。
#[test]
fn test_case_archive_read_grow_rejected() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-GROW", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-GROW",
            "T-CASE-GROW",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2case_seed_lease(&store, "T-CASE-GROW", ws_id, "tok-case-grow", 1, "reviewer");
    let archive_rel = "evidence-archive/T-CASE-GROW/v1/evidence/r2/round.md";
    let abs = _dir.path().join(archive_rel);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    let mut grown = b"controlled evidence bytes v1".to_vec();
    grown.extend_from_slice(b" + appended during read");
    std::fs::write(&abs, &grown).unwrap();
    let handoff = serde_json::json!({
        "task_id": "T-CASE-GROW", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case grow",
        "independence_requirement": "required", "request_id": "req-case-grow-1",
        "step_id": Value::Null, "report_request_id": "req-case-grow-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-grow", "fencing_counter": 1,
    });
    let err = store.handle_task_handoff(peer, &handoff).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_ARCHIVE_CONFLICT",
        "归档对象尺寸与声明不符（读中增长终态）→ 冲突拒绝"
    );
    assert_eq!(r2case_pin_count(&store, "T-CASE-GROW"), 0, "零钉扎");
    assert_eq!(
        std::fs::read(&abs).unwrap(),
        grown,
        "现有对象原样保留（不被截断、不误删）"
    );
    let conn = store.conn.lock().unwrap();
    let status: String = conn
        .query_row(
            "SELECT status FROM tasks WHERE id = 'T-CASE-GROW'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "review", "拒绝不推进状态");
}

/// X1 路径形式：裸名与 `./裸名` 即使文件存在且哈希正确也拒绝
/// （E_REVIEW_EVIDENCE_PATH_INVALID），不得以「缺件」代替裸名拒绝
/// （P3-D 24288 教训）。
#[test]
fn test_case_declared_path_forms_rejected() {
    let (_dir, store, ws_id, sha) = r2case_seed_archive("T-CASE-PATH", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2case_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2case_identity("reviewer");
        r2case_insert_verdict(
            &conn,
            "V-CASE-PATH",
            "T-CASE-PATH",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2case_seed_lease(&store, "T-CASE-PATH", ws_id, "tok-case-path", 1, "reviewer");
    let base = serde_json::json!({
        "task_id": "T-CASE-PATH", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "case path",
        "independence_requirement": "required", "request_id": "req-case-path-base",
        "step_id": Value::Null, "report_request_id": "req-case-path-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2case_identity("reviewer"),
        "lease_token": "tok-case-path", "fencing_counter": 1,
    });
    for bad in ["round.md", "./round.md"] {
        let mut h = base.clone();
        h["request_id"] = Value::String(format!("req-case-path-form-{bad}"));
        h["evidence_path"] = Value::String(bad.into());
        let err = store.handle_task_handoff(peer.clone(), &h).unwrap_err();
        assert_eq!(
            err.code, "E_REVIEW_EVIDENCE_PATH_INVALID",
            "裸名/./裸名即使存在且哈希正确也拒绝: {bad}"
        );
    }
    assert_eq!(r2case_pin_count(&store, "T-CASE-PATH"), 0, "零钉扎");
}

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
