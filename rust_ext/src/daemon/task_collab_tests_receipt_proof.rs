//! REQ15-R2-PROOF（T-1797864828702-a6f7dd2b · S-1797864869556-c8149f70 · AC-R1）：
//! 原卡 T-1797816825572-c8ffa128 关单后审计缺口补证
//!（req15-integration-20261221/r2/tester-post/audit.md §5 G2/G4）。
//!
//! 本模块只补原卡未覆盖的反例，全部走真实 store 写入或 R1 读约定实跑，
//! 不改任何生产逻辑、不改旧断言、不以手工插入预期事件替代业务行为：
//! - G2 状态推进重放：真实整改退回（reviewer_blocked 首写 in_progress）后，
//!   用真实 report 把任务推进到不同状态（review），再按原 request_id+原业务键
//!   重放 → 复用原回执（replayed=true、原 event_id/status 等字段）、零增量
//!   （原卡只证了同态等值重放，未证推进后重放，不得以同态等值替代）。
//! - G4 同步读中增长：证据文件恰为单件限额，read_evidence_bytes 流式读取
//!   期间被并发追加（Barrier 同步屏障）→ E_EVIDENCE_SIZE_LIMIT（原卡只有
//!   「已存在长文件的静态投影」，未证开读后同步追加）。
//! - G4 精确 +1 字节：单件恰为 EVIDENCE_SINGLE_OBJECT_LIMIT+1 → 拒绝且零归档
//!   （原卡单件边界只测 8 MiB 整块等值/超限）。
//! - G4 累计 64 MiB 等值后 +1 字节：8×8 MiB 改版全部放行后，第 9 版仅追 加
//!   1 字节 → E_EVIDENCE_SIZE_LIMIT（原卡累计超额只测再写 8 MiB 整块）。
//! - G4 并发异内容合计超额：62 MiB 合法存量上两笔各 2 MiB 的异内容并发写入
//!   （各自单件合法、合计 66 MiB 超累计配额）→ 恰提交一笔（64 MiB 等值放行）、
//!   拒绝者零残留（原卡并发只测同内容同哈希）。
//! - G4 重解析点实跑：声明路径经 junction/symlink 指向可信根外 → R1 读约定
//!   与真实 handoff 双双 E_REVIEW_EVIDENCE_PATH_INVALID、零钉扎零归档
//!   （原卡未实跑重解析点）。
//!
//! 夹具自含（r2proof_*，不与 evidence_pin_cases 的 r2case_* 共享符号），
//! 与既有模块同构：真实 handle_task_report/handle_task_handoff 写入。

use super::*;
use super::support::*;

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Barrier};

use crate::daemon::task_collab::task_collab_lifecycle_apply::{read_evidence_bytes, EvidenceRef};

static R2PROOF_WS_SEQ: AtomicI64 = AtomicI64::new(980_001);

/// R2 单件有界读限额（8 MiB）。与
/// task_collab_review_evidence::EVIDENCE_SINGLE_OBJECT_LIMIT 同值；该 const
/// 未跨模块重导出，测试按冻结 AC-4 的固定值断言（等值放行、+1 字节即拒）。
const R2PROOF_SINGLE_LIMIT: u64 = 8 * 1048576;

/// R2 单 workspace+task 累计配额（64 MiB，冻结 AC-4）。
const R2PROOF_TOTAL_LIMIT: u64 = 64 * 1048576;

/// R2-PROOF 夹具：临时目录作任务绑定 workspace 可信根 + capture/binding +
/// 真实证据原件 evidence/r2/round.md。返回 (dir, store, ws_id, 证据 sha256)。
/// store 的 db 固定为 dir 内 r2proof.db（跨重启测试按此路径重建）。
fn r2proof_seed_archive(
    task_id: &str,
    status: &str,
    with_step: bool,
) -> (tempfile::TempDir, TaskCollabStore, i64, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().to_string();
    let db_path = dir.path().join("r2proof.db");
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
    let ws_id = R2PROOF_WS_SEQ.fetch_add(1, Ordering::SeqCst);
    let conn = store.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO workspaces (id, name, root_path, created_at, is_active) \
         VALUES (?1, 'r2proof-ws', ?2, ?3, 1)",
        params![ws_id, root, 1_700_000_000.0_f64],
    )
    .unwrap();
    let root_hash = crate::canonicalize::sha256_hex(root.as_bytes());
    let manifest_payload = serde_json::json!({
        "workspace_id": ws_id,
        "workspace_name": "r2proof-ws",
        "root_path_hash": root_hash,
        "manifest_format_version": "workspace-manifest-c14n/v1",
    });
    let manifest_payload_json = manifest_payload.to_string();
    let manifest_hash = crate::canonicalize::sha256_hex(manifest_payload_json.as_bytes());
    let instance = format!("ws-inst-r2proof-{ws_id}");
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
            format!("cap-r2proof-{task_id}"),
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
            format!("tb-r2proof-{task_id}"),
            format!("cap-r2proof-{task_id}"),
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

/// R2-PROOF 夹具：预插 workspace 界线事件（模拟 R1 首启已落账）。
fn r2proof_insert_boundary(conn: &Connection, ws_id: i64, ts: f64) {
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

/// R2-PROOF 夹具：完整 provenance 的 pass verdict（stepless 传空串）。
fn r2proof_insert_verdict(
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
                 ?7, 'snap-r2proof', 'sha256:view', ?8)",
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

/// R2-PROOF 夹具：带 findings 的 block verdict（reviewer_blocked 整改退回用；
/// blocked 语义要求非空 findings 数组）。
fn r2proof_insert_block_verdict(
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
                 ?7, 'snap-r2proof', 'sha256:view', ?8)",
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

/// R2-PROOF 夹具：参数化 role 的 active lease（identity 逐字段一致）。
fn r2proof_seed_lease(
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
         VALUES (?1, ?2, ?3, ?4, 'r2proof-agent', 'r2proof-sess', 'sage-2.1-flash', \
                 ?5, ?6, 1700000000.0, 1893456000.0, 'active')",
        params![
            ws_id,
            format!("L-r2proof-{task_id}-{role}"),
            task_id,
            role,
            sha256_hex(token.as_bytes()),
            counter,
        ],
    )
    .unwrap();
    drop(conn);
}

/// R2-PROOF 夹具：executor Role Contract（lineage + revision 1）。整改退回
/// 创建 remediation binding 的前置治理事实。
fn r2proof_seed_executor_role_contract(store: &TaskCollabStore, task_id: &str, ws_id: i64) {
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

/// R2-PROOF 夹具：与 lease 逐字段一致的完整 identity。
fn r2proof_identity(role: &str) -> Value {
    serde_json::json!({
        "agent_id": "r2proof-agent",
        "agent_instance_id": "r2proof-inst",
        "client_id": "workbuddy-local",
        "model_id": "sage-2.1-flash",
        "session_id": "r2proof-sess",
        "role": role,
    })
}

/// R2-PROOF 夹具：钉扎事件计数。
fn r2proof_pin_count(store: &TaskCollabStore, task_id: &str) -> i64 {
    let conn = store.conn.lock().unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM task_events \
         WHERE task_id = ?1 AND reason_code = 'evidence_pinned'",
        params![task_id],
        |r| r.get(0),
    )
    .unwrap()
}

/// R2-PROOF 夹具：零增量核对的六元计数快照（handoff/reported 事件、
/// fix_defect 步骤、assignment 物理行、钉扎、归属）。
fn r2proof_growth_snapshot(store: &TaskCollabStore, task_id: &str) -> [i64; 6] {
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

/// R2-PROOF 夹具：读任务当前状态。
fn r2proof_task_status(store: &TaskCollabStore, task_id: &str) -> String {
    let conn = store.conn.lock().unwrap();
    conn.query_row(
        "SELECT status FROM tasks WHERE id = ?1",
        params![task_id],
        |r| r.get(0),
    )
    .unwrap()
}

/// G2 状态推进重放：真实整改退回首写（in_progress + remediation step +
/// executor assignment）后，用真实 report 把任务推进到不同状态（review），
/// 再按原 request_id+原业务键重放 → 复用原回执：replayed=true、原 event_id、
/// 原 status（in_progress，不是当前 review）、原 remediation_step_id /
/// assignment_id / completed_assignment_ids，且零增量（不多写事件/整改/
/// 归属/pin/assignment）。原卡只证同态等值重放，未证推进后重放。
#[test]
fn r2proof_remediation_return_receipt_replay_after_status_advancement() {
    let (_dir, store, ws_id, sha) = r2proof_seed_archive("T-R2PROOF-G2", "review", true);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let findings = serde_json::json!([
        {"finding_id": "F-R2PROOF-G2", "severity": "major", "title": "audit gap g2"}
    ]);
    {
        let conn = store.conn.lock().unwrap();
        r2proof_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        r2proof_insert_block_verdict(
            &conn,
            "V-R2PROOF-G2",
            "T-R2PROOF-G2",
            1_700_000_200.0,
            &r2proof_identity("reviewer"),
            ws_id,
            "T-R2PROOF-G2-s1",
            &findings,
        );
    }
    r2proof_seed_lease(&store, "T-R2PROOF-G2", ws_id, "tok-r2proof-g2", 1, "reviewer");
    // 整改退回会为 remediation step 绑定当前 Executor Role Contract。
    r2proof_seed_executor_role_contract(&store, "T-R2PROOF-G2", ws_id);
    let handoff = serde_json::json!({
        "task_id": "T-R2PROOF-G2", "from_role": "reviewer", "outcome": "reviewer_blocked",
        "next_role": "executor", "next_action": "原地整改", "reason": "r2proof g2 blocked",
        "independence_requirement": "not_required", "request_id": "req-r2proof-g2-1",
        "step_id": "T-R2PROOF-G2-s1", "report_request_id": "req-r2proof-g2-report",
        "evidence_path": "evidence/r2/round.md", "evidence_hash": format!("sha256:{sha}"),
        "identity": r2proof_identity("reviewer"),
        "lease_token": "tok-r2proof-g2", "fencing_counter": 1,
    });
    // 首写：真实整改退回，status 必须是 in_progress。
    let first = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(first["replayed"], false);
    assert_eq!(
        first["status"], "in_progress",
        "整改退回首写 status 必须是 in_progress"
    );
    assert!(
        first["remediation_step_id"].as_str().is_some(),
        "整改退回产出 remediation step"
    );
    assert!(
        first["assignment_id"].as_str().is_some(),
        "整改退回排入唯一 executor assignment"
    );
    let remediation_step = first["remediation_step_id"].as_str().unwrap().to_string();

    // 推进任务到不同状态：executor 对 remediation step 真实 report
    //（success=true → 步骤 done、无剩余步骤 → 任务 in_progress → review）。
    let report = serde_json::json!({
        "task_id": "T-R2PROOF-G2", "step_id": remediation_step,
        "summary": "r2proof g2 remediation done", "success": true,
        "snapshot_id": "snap-r2proof-g2",
        "evidence_path": "evidence/r2/round.md",
        "evidence_hash": format!("sha256:{sha}"),
        "request_id": "req-r2proof-g2-adv",
        "identity": r2proof_identity("executor"),
        "agent_session_id": "r2proof-sess",
    });
    let advanced = store.handle_task_report(peer.clone(), &report).unwrap();
    assert_eq!(advanced["status"], "review", "report 真实推进任务状态");
    assert_eq!(
        r2proof_task_status(&store, "T-R2PROOF-G2"),
        "review",
        "任务已推进到与首写回执不同的状态"
    );

    // 重放基线：推进后的六元计数（含 report 自身的 pin/事件）。
    let baseline = r2proof_growth_snapshot(&store, "T-R2PROOF-G2");

    // 按 原 request_id + 原业务键 重放：必须复用原回执，而不是按当前状态拼装。
    let replay = store.handle_task_handoff(peer, &handoff).unwrap();
    assert_eq!(
        replay["replayed"], true,
        "状态推进后按原键重放仍复用原回执"
    );
    assert_eq!(replay["event_id"], first["event_id"], "重放核原 event_id");
    assert_eq!(
        replay["status"], "in_progress",
        "重放核原 status（首写 in_progress），不得以当前 review 状态冒充"
    );
    assert_eq!(replay["request_id"], first["request_id"]);
    assert_eq!(
        replay["remediation_step_id"], first["remediation_step_id"],
        "重放核原 remediation_step_id"
    );
    assert_eq!(
        replay["assignment_id"], first["assignment_id"],
        "重放核原 assignment_id（即使该 assignment 已被后续 report 完成）"
    );
    assert_eq!(
        replay["completed_assignment_ids"], first["completed_assignment_ids"],
        "重放核原 completed_assignment_ids 终值"
    );
    assert_eq!(
        r2proof_growth_snapshot(&store, "T-R2PROOF-G2"),
        baseline,
        "推进后重放零增量（事件/整改/归属/pin/assignment 全不增）"
    );
}

/// G4 观测点信号文件路径（<canonical 目标><suffix>，与
/// task_collab_review_evidence::g4_stream_barrier 的 sidecar 约定一致）。
fn sidecar_path(canonical: &std::path::Path, suffix: &str) -> std::path::PathBuf {
    let mut s = canonical.as_os_str().to_os_string();
    s.push(suffix);
    std::path::PathBuf::from(s)
}

/// G4 有界等待信号文件写入完成（存在且内容非空；1ms 轮询仅降低延迟，
/// 正确性不依赖时序——文件创建与内容落盘之间存在微窗口，读空时继续等待，
/// 信号完整即写者已完成写入并进入暂停/记录后的后续阶段）。
fn wait_for_path(path: &std::path::Path, timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if path.exists() {
            if let Ok(content) = std::fs::read_to_string(path) {
                if !content.is_empty() {
                    return true;
                }
            }
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// G4 确定性同步读中增长（REQ15-G4 · T-1797907965241-611d28a2 ·
/// S-1797908016994-d3c3b878）：替换旧「Barrier + 延时追加 + 最多 32 次碰撞」
/// 竞态方案，改为 cfg(test) 同步观测点（origin 标记定向）驱动的单次确定性
/// 序列：预检长度=8 MiB → 首个非空块完成（观测点暂停）→ 测试追加 1 字节并
/// flush → 释放读者 → 恰读限额+1 → 流内 E_EVIDENCE_SIZE_LIMIT。单次运行、
/// 无 sleep 竞态、无重试；顺序由 .g4paused 信号内容与错误消息观测字节数
/// 机器证明。去掉同步钩子或把追加挪到预检前，暂停信号不出现，本测试
/// 有界等待超时转红。
#[test]
fn r2proof_evidence_grow_during_streaming_read_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let rel = "evidence/grow.md";
    let abs = dir.path().join("evidence").join("grow.md");
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    // 恰为限额的基线内容（读约定下可完整读入）。
    let exact = vec![0x5Au8; R2PROOF_SINGLE_LIMIT as usize];

    // 组1（控制）：等值且不追加 → 完整有界读、内容逐字节一致。
    std::fs::write(&abs, &exact).unwrap();
    let control = read_evidence_bytes(
        root,
        &EvidenceRef {
            origin: "r2proof-grow-control".to_string(),
            path: rel.to_string(),
            sha256: sha256_hex(&exact),
        },
    )
    .unwrap();
    assert_eq!(
        control.len() as u64, R2PROOF_SINGLE_LIMIT,
        "恰为限额的文件必须可完整读入（基线合法）"
    );
    assert_eq!(control, exact, "等值且不追加必须返回正确内容");

    // 组2（静态超限）：预存 +1 → 仅 metadata 预检拒绝、无首块暂停事件。
    let mut plus_one = exact.clone();
    plus_one.push(b'!');
    let static_abs = dir.path().join("evidence").join("static_plus1.md");
    std::fs::write(&static_abs, &plus_one).unwrap();
    let static_result = read_evidence_bytes(
        root,
        &EvidenceRef {
            origin: "g4-stream-barrier".to_string(),
            path: "evidence/static_plus1.md".to_string(),
            sha256: sha256_hex(&plus_one),
        },
    )
    .err()
    .expect("预存 +1 必须被拒绝");
    assert_eq!(
        static_result.code, "E_EVIDENCE_SIZE_LIMIT",
        "静态超限必须以尺寸限额拒绝: {}",
        static_result.message
    );
    assert!(
        static_result.message.contains("8388609"),
        "预检观测须为限额+1: {}",
        static_result.message
    );
    let static_canon = std::fs::canonicalize(&static_abs).unwrap();
    let precheck_text =
        std::fs::read_to_string(sidecar_path(&static_canon, ".g4precheck")).unwrap();
    assert_eq!(
        precheck_text, "precheck_len=8388609",
        "静态超限只应触发 metadata 预检分支"
    );
    assert!(
        !sidecar_path(&static_canon, ".g4paused").exists(),
        "静态超限不得产生首块暂停事件（无首块读取）"
    );

    // 组3（主组，确定性同步）：等值文件首块已读后仅追加 1 字节，
    // 单次断言流内拒绝。
    let canon = std::fs::canonicalize(&abs).unwrap();
    let paused_path = sidecar_path(&canon, ".g4paused");
    let release_path = sidecar_path(&canon, ".g4release");
    let exact_sha = sha256_hex(&exact);
    // thread::spawn 要求 'static：root 以 owned PathBuf 捕获（dir 存活至 join 后）。
    let root_owned = root.to_path_buf();
    let reader = std::thread::spawn(move || {
        read_evidence_bytes(
            &root_owned,
            &EvidenceRef {
                origin: "g4-stream-barrier".to_string(),
                path: rel.to_string(),
                sha256: exact_sha,
            },
        )
    });
    // 有界等待暂停信号（首块完成；预检拒绝或钩子缺失时超时转红，不重试）。
    assert!(
        wait_for_path(&paused_path, std::time::Duration::from_secs(30)),
        "30s 内未观测到首块暂停信号（预检拒绝或同步观测点缺失），验收转红"
    );
    let paused_text = std::fs::read_to_string(&paused_path).unwrap();
    assert_eq!(
        paused_text, "precheck_len=8388608,first_chunk=262144",
        "机器序列：预检长度=8 MiB 且首个非空块（256 KiB）已完成"
    );
    // 追加 1 字节并 flush（确定性落点：预检已过、流未读完）。
    use std::io::Write as _;
    let mut w = std::fs::OpenOptions::new().append(true).open(&abs).unwrap();
    w.write_all(b"!").unwrap();
    w.sync_all().unwrap();
    drop(w);
    // 释放读者（创建 release 信号）。
    std::fs::write(&release_path, b"release").unwrap();
    let result = reader.join().unwrap();
    match result {
        Ok(bytes) => panic!(
            "读中增长必须流内拒绝，实际放行 {} 字节（同步失效）",
            bytes.len()
        ),
        Err(e) => {
            assert_eq!(
                e.code, "E_EVIDENCE_SIZE_LIMIT",
                "读中增长必须以尺寸限额拒绝: {}",
                e.message
            );
            assert!(
                e.message.contains("8388609"),
                "实际须读到限额+1（8388609）字节: {}",
                e.message
            );
        }
    }
    // 文件终态：恰为限额+1，基线内容不变，追加字节在流中被读入。
    let after = std::fs::read(&abs).unwrap();
    assert_eq!(
        after.len() as u64,
        R2PROOF_SINGLE_LIMIT + 1,
        "终态须恰为限额+1 字节"
    );
    assert_eq!(
        &after[..R2PROOF_SINGLE_LIMIT as usize],
        &exact[..],
        "基线 8 MiB 内容不得被改写"
    );
    assert_eq!(after[R2PROOF_SINGLE_LIMIT as usize], b'!', "追加的 1 字节");
}

/// G4 精确 +1 字节：单件恰为 EVIDENCE_SINGLE_OBJECT_LIMIT+1 字节 →
/// E_EVIDENCE_SIZE_LIMIT 整体拒绝、零追加钉扎、零归档对象
///（原卡单件边界只测 8 MiB 整块等值/超限，未测 +1 字节精确边界）。
#[test]
fn r2proof_single_object_limit_plus_one_byte_rejected() {
    let (_dir, store, ws_id, _sha) = r2proof_seed_archive("T-R2PROOF-S1", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2proof_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2proof_identity("reviewer");
        r2proof_insert_verdict(
            &conn,
            "V-R2PROOF-S1",
            "T-R2PROOF-S1",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2proof_seed_lease(&store, "T-R2PROOF-S1", ws_id, "tok-r2proof-s1", 1, "reviewer");
    // 控制组：恰为限额（等值）→ 放行并钉扎 v1。
    let exact = vec![0x11u8; R2PROOF_SINGLE_LIMIT as usize];
    let exact_sha = sha256_hex(&exact);
    std::fs::write(_dir.path().join("evidence").join("exact.md"), &exact).unwrap();
    let handoff_exact = serde_json::json!({
        "task_id": "T-R2PROOF-S1", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2proof s1 exact",
        "independence_requirement": "required", "request_id": "req-r2proof-s1-exact",
        "step_id": Value::Null, "report_request_id": "req-r2proof-s1-report",
        "evidence_path": "evidence/exact.md", "evidence_hash": format!("sha256:{exact_sha}"),
        "identity": r2proof_identity("reviewer"),
        "lease_token": "tok-r2proof-s1", "fencing_counter": 1,
    });
    let res = store.handle_task_handoff(peer.clone(), &handoff_exact).unwrap();
    assert_eq!(res["replayed"], false);
    assert_eq!(
        r2proof_pin_count(&store, "T-R2PROOF-S1"),
        1,
        "单件限额等值放行"
    );
    // +1 字节：单件恰为限额+1 → E_EVIDENCE_SIZE_LIMIT、零追加、零归档。
    let over = vec![0x22u8; R2PROOF_SINGLE_LIMIT as usize + 1];
    let over_sha = sha256_hex(&over);
    std::fs::write(_dir.path().join("evidence").join("plus_one.md"), &over).unwrap();
    let mut handoff_over = handoff_exact.clone();
    handoff_over["request_id"] = Value::String("req-r2proof-s1-plus1".into());
    handoff_over["reason"] = Value::String("r2proof s1 plus one".into());
    handoff_over["evidence_path"] = Value::String("evidence/plus_one.md".into());
    handoff_over["evidence_hash"] = Value::String(format!("sha256:{over_sha}"));
    let err = store.handle_task_handoff(peer, &handoff_over).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_SIZE_LIMIT",
        "单件恰为限额+1 字节必须整体拒绝"
    );
    assert_eq!(
        r2proof_pin_count(&store, "T-R2PROOF-S1"),
        1,
        "超限零追加钉扎"
    );
    assert!(
        !_dir
            .path()
            .join("evidence-archive/T-R2PROOF-S1/v1/evidence/plus_one.md")
            .exists(),
        "拒绝请求不得产生归档对象（无部分提交）"
    );
}

/// 防止 +1 字节用例与控制组共享 reason 造成的意外重放混淆（显式改写 reason）。
fn handover_skip_unused(handoff: &mut Value) {
    handoff["reason"] = Value::String("r2proof s1 plus one".into());
}

/// G4 累计 64 MiB 等值后 +1 字节：8 个改版 × 8 MiB（唯一归档对象累计恰为
/// 64 MiB）全部放行；第 9 版仅 1 字节（显式改版声明指向 v8）→
/// E_EVIDENCE_SIZE_LIMIT、零追加版本（原卡累计超额只测再写 8 MiB 整块，
/// 未测 +1 字节精确边界）。
#[test]
fn r2proof_task_total_quota_plus_one_byte_rejected() {
    let (_dir, store, ws_id, _sha) = r2proof_seed_archive("T-R2PROOF-Q1", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2proof_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2proof_identity("reviewer");
        r2proof_insert_verdict(
            &conn,
            "V-R2PROOF-Q1",
            "T-R2PROOF-Q1",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2proof_seed_lease(&store, "T-R2PROOF-Q1", ws_id, "tok-r2proof-q1", 1, "reviewer");
    let evidence_abs = _dir.path().join("evidence").join("q.md");
    let mut prev_sha = String::new();
    for version in 1..=8i64 {
        let content = vec![version as u8; 8 * 1048576];
        let content_sha = sha256_hex(&content);
        std::fs::write(&evidence_abs, &content).unwrap();
        let mut handoff = serde_json::json!({
            "task_id": "T-R2PROOF-Q1", "from_role": "reviewer", "outcome": "reviewer_pass",
            "next_role": "adjudicator", "next_action": "adjudicate",
            "reason": format!("r2proof q1 v{version}"),
            "independence_requirement": "required",
            "request_id": format!("req-r2proof-q1-v{version}"),
            "step_id": Value::Null, "report_request_id": "req-r2proof-q1-report",
            "evidence_path": "evidence/q.md",
            "evidence_hash": format!("sha256:{content_sha}"),
            "identity": r2proof_identity("reviewer"),
            "lease_token": "tok-r2proof-q1", "fencing_counter": 1,
        });
        if version > 1 {
            handoff["evidence_revision"] = serde_json::json!({
                "reason": format!("r2proof quota revision {version}"),
                "previous_sha256": format!("sha256:{prev_sha}"),
            });
        }
        let res = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
        assert_eq!(res["replayed"], false, "v{version} 提交成功");
        assert_eq!(
            r2proof_pin_count(&store, "T-R2PROOF-Q1"),
            version,
            "v{version} 追加钉扎"
        );
        prev_sha = content_sha;
    }
    // 8×8 MiB = 64 MiB 等值已满；第 9 版仅 +1 字节 → 累计配额拒绝。
    let one_byte = b"x".to_vec();
    let one_sha = sha256_hex(&one_byte);
    std::fs::write(&evidence_abs, &one_byte).unwrap();
    let handoff9 = serde_json::json!({
        "task_id": "T-R2PROOF-Q1", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2proof q1 v9",
        "independence_requirement": "required", "request_id": "req-r2proof-q1-v9",
        "step_id": Value::Null, "report_request_id": "req-r2proof-q1-report",
        "evidence_path": "evidence/q.md", "evidence_hash": format!("sha256:{one_sha}"),
        "identity": r2proof_identity("reviewer"),
        "lease_token": "tok-r2proof-q1", "fencing_counter": 1,
        "evidence_revision": {
            "reason": "r2proof quota revision 9 (plus one byte)",
            "previous_sha256": format!("sha256:{prev_sha}"),
        },
    });
    let err = store.handle_task_handoff(peer, &handoff9).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_SIZE_LIMIT",
        "64 MiB 累计等值后 +1 字节即拒"
    );
    assert_eq!(
        r2proof_pin_count(&store, "T-R2PROOF-Q1"),
        8,
        "配额拒绝不追加版本"
    );
    assert!(
        !_dir.path().join("evidence-archive/T-R2PROOF-Q1/v9").exists(),
        "拒绝请求不得产生 v9 归档（无部分提交）"
    );
}

/// G4 并发异内容合计超额：先以 8 笔单件合法的 handoff 预置 62 MiB 累计存量
///（7×8 MiB + 1×6 MiB），再让两个不同内容（各 2 MiB，各自 ≤ 单件限额）并发
/// 写入：先到者 62+2=64 MiB 等值放行、后到者 62+4=66 MiB 超累计配额
/// E_EVIDENCE_SIZE_LIMIT 拒绝，拒绝者零残留（无 pin、无 handoff 事件、无归档
/// 对象）。原卡并发只测同内容同哈希（归属复用），未测异内容合计超额。
#[test]
fn r2proof_concurrent_distinct_contents_over_quota_only_one_commits() {
    let (_dir, store, ws_id, _sha) = r2proof_seed_archive("T-R2PROOF-CC", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2proof_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2proof_identity("reviewer");
        r2proof_insert_verdict(
            &conn,
            "V-R2PROOF-CC",
            "T-R2PROOF-CC",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2proof_seed_lease(&store, "T-R2PROOF-CC", ws_id, "tok-r2proof-cc", 1, "reviewer");
    // 预置 62 MiB 合法存量：7×8 MiB + 1×6 MiB，逐笔真实 handoff 放行。
    let evidence_dir = _dir.path().join("evidence");
    for i in 1..=8i64 {
        let size: usize = if i <= 7 { 8 * 1048576 } else { 6 * 1048576 };
        let content = vec![i as u8; size];
        let content_sha = sha256_hex(&content);
        let rel = format!("evidence/seed_{i}.md");
        std::fs::write(evidence_dir.join(format!("seed_{i}.md")), &content).unwrap();
        let handoff = serde_json::json!({
            "task_id": "T-R2PROOF-CC", "from_role": "reviewer", "outcome": "reviewer_pass",
            "next_role": "adjudicator", "next_action": "adjudicate",
            "reason": format!("r2proof cc seed {i}"),
            "independence_requirement": "required",
            "request_id": format!("req-r2proof-cc-seed-{i}"),
            "step_id": Value::Null, "report_request_id": "req-r2proof-cc-report",
            "evidence_path": rel, "evidence_hash": format!("sha256:{content_sha}"),
            "identity": r2proof_identity("reviewer"),
            "lease_token": "tok-r2proof-cc", "fencing_counter": 1,
        });
        let res = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
        assert_eq!(res["replayed"], false, "seed {i} 提交成功");
    }
    // 两笔各自合法（各 2 MiB ≤ 单件限额）：合计 66 MiB 超累计配额。
    let content_a = vec![0xAAu8; 2 * 1048576];
    let content_b = vec![0xBBu8; 2 * 1048576];
    let sha_a = sha256_hex(&content_a);
    let sha_b = sha256_hex(&content_b);
    std::fs::write(_dir.path().join("evidence").join("cc_a.md"), &content_a).unwrap();
    std::fs::write(_dir.path().join("evidence").join("cc_b.md"), &content_b).unwrap();
    let handoff_a = serde_json::json!({
        "task_id": "T-R2PROOF-CC", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2proof cc a",
        "independence_requirement": "required", "request_id": "req-r2proof-cc-a",
        "step_id": Value::Null, "report_request_id": "req-r2proof-cc-report",
        "evidence_path": "evidence/cc_a.md", "evidence_hash": format!("sha256:{sha_a}"),
        "identity": r2proof_identity("reviewer"),
        "lease_token": "tok-r2proof-cc", "fencing_counter": 1,
    });
    let handoff_b = serde_json::json!({
        "task_id": "T-R2PROOF-CC", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2proof cc b",
        "independence_requirement": "required", "request_id": "req-r2proof-cc-b",
        "step_id": Value::Null, "report_request_id": "req-r2proof-cc-report",
        "evidence_path": "evidence/cc_b.md", "evidence_hash": format!("sha256:{sha_b}"),
        "identity": r2proof_identity("reviewer"),
        "lease_token": "tok-r2proof-cc", "fencing_counter": 1,
    });
    let store = Arc::new(store);
    let store_a = Arc::clone(&store);
    let store_b = Arc::clone(&store);
    let store_check = Arc::clone(&store);
    let peer_a = peer.clone();
    let peer_b = peer;
    let barrier = Arc::new(Barrier::new(2));
    let barrier_a = Arc::clone(&barrier);
    let barrier_b = Arc::clone(&barrier);
    let t1 = std::thread::spawn(move || {
        barrier_a.wait();
        store_a.handle_task_handoff(peer_a, &handoff_a)
    });
    let t2 = std::thread::spawn(move || {
        barrier_b.wait();
        store_b.handle_task_handoff(peer_b, &handoff_b)
    });
    let r1 = t1.join().unwrap();
    let r2 = t2.join().unwrap();
    // 恰一者成功、一者 E_EVIDENCE_SIZE_LIMIT（合计超额只提交一个）。
    // 先取布尔再消费 Result，避免移动后使用。
    let r1_ok = r1.is_ok();
    let ok_count = [r1_ok, r2.is_ok()].into_iter().filter(|v| *v).count();
    assert_eq!(
        ok_count, 1,
        "两笔各自合法、合计超额的并发写必须恰提交一笔"
    );
    let err = if r1_ok { r2.unwrap_err() } else { r1.unwrap_err() };
    assert_eq!(
        err.code, "E_EVIDENCE_SIZE_LIMIT",
        "超额一者以累计配额拒绝（等值 64 MiB 放行、再超即拒）"
    );
    let (winner_rel, winner_sha, winner_len) = if r1_ok {
        ("evidence/cc_a.md", sha_a, content_a.len())
    } else {
        ("evidence/cc_b.md", sha_b, content_b.len())
    };
    let loser_rel = if r1_ok {
        "evidence/cc_b.md"
    } else {
        "evidence/cc_a.md"
    };
    // 只提交一笔：pin 恰为 8 存量 + 1 赢家，handoff 事件恰为 8 + 1。
    assert_eq!(
        r2proof_pin_count(&store_check, "T-R2PROOF-CC"),
        9,
        "并发合计超额只提交一个归档对象（62 MiB 存量 + 1 赢家）"
    );
    {
        let conn = store_check.conn.lock().unwrap();
        let handoff_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events \
                 WHERE task_id = 'T-R2PROOF-CC' AND reason_code = 'handoff_structured'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(handoff_events, 9, "被拒请求不产生 handoff 事件");
    }
    // 拒绝者零残留：赢家归档存在且字节/哈希一致、输家归档不存在（无部分提交）。
    let winner_archive = _dir
        .path()
        .join("evidence-archive/T-R2PROOF-CC/v1")
        .join(winner_rel);
    let loser_archive = _dir
        .path()
        .join("evidence-archive/T-R2PROOF-CC/v1")
        .join(loser_rel);
    assert!(winner_archive.exists(), "赢家归档对象已提交");
    assert_eq!(
        std::fs::metadata(&winner_archive).unwrap().len() as usize,
        winner_len,
        "归档对象与赢家声明字节一致"
    );
    let archived = std::fs::read(&winner_archive).unwrap();
    assert_eq!(
        sha256_hex(&archived),
        winner_sha,
        "归档对象与赢家声明哈希一致"
    );
    assert!(
        !loser_archive.exists(),
        "被拒请求零残留（不产生归档对象）"
    );
}

/// G4 重解析点实跑：声明路径经 junction（Windows）/symlink（Unix）指向
/// 可信根之外 → R1 读约定与真实 handoff 双双 E_REVIEW_EVIDENCE_PATH_INVALID、
/// 零钉扎零归档（原卡未实跑重解析点）。
#[test]
fn r2proof_reparse_point_path_rejected() {
    let (_dir, store, ws_id, _sha) = r2proof_seed_archive("T-R2PROOF-RP", "review", false);
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    {
        let conn = store.conn.lock().unwrap();
        r2proof_insert_boundary(&conn, ws_id, 1_700_000_100.0);
        let identity = r2proof_identity("reviewer");
        r2proof_insert_verdict(
            &conn,
            "V-R2PROOF-RP",
            "T-R2PROOF-RP",
            "pass",
            1_700_000_200.0,
            &identity,
            ws_id,
            "",
        );
    }
    r2proof_seed_lease(&store, "T-R2PROOF-RP", ws_id, "tok-r2proof-rp", 1, "reviewer");
    // 重解析点目标：可信根之外的独立临时目录（与 workspace 根无包含关系）。
    let outside_guard = tempfile::tempdir().unwrap();
    let outside_r2 = outside_guard.path().join("r2");
    std::fs::create_dir_all(&outside_r2).unwrap();
    let outside_bytes = b"outside evidence bytes v1";
    std::fs::write(outside_r2.join("round.md"), outside_bytes).unwrap();
    let outside_sha = sha256_hex(outside_bytes);
    // 在可信根内创建重解析点，指向根外目录。
    let link_dir = _dir.path().join("evidence").join("rp_link");
    #[cfg(windows)]
    {
        // stable std 无 junction 构造器；mklink /J 无需特权且不触目标目录。
        let status = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link_dir)
            .arg(&outside_r2)
            .status()
            .expect("spawn mklink /J 失败");
        assert!(status.success(), "mklink /J 创建 junction 重解析点失败");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside_r2, &link_dir)
        .expect("创建 symlink 重解析点失败");
    let rel = "evidence/rp_link/round.md";
    // R1 读约定实跑：重解析点逃逸 → E_REVIEW_EVIDENCE_PATH_INVALID。
    let read_err = read_evidence_bytes(
        _dir.path(),
        &EvidenceRef {
            origin: "r2proof-reparse".to_string(),
            path: rel.to_string(),
            sha256: outside_sha.clone(),
        },
    )
    .unwrap_err();
    assert_eq!(
        read_err.code, "E_REVIEW_EVIDENCE_PATH_INVALID",
        "经重解析点指向可信根外的路径必须被读约定拒绝"
    );
    // 真实 handoff 实跑：同样拒绝、零钉扎零归档。
    let handoff = serde_json::json!({
        "task_id": "T-R2PROOF-RP", "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate", "reason": "r2proof reparse",
        "independence_requirement": "required", "request_id": "req-r2proof-rp-1",
        "step_id": Value::Null, "report_request_id": "req-r2proof-rp-report",
        "evidence_path": rel, "evidence_hash": format!("sha256:{outside_sha}"),
        "identity": r2proof_identity("reviewer"),
        "lease_token": "tok-r2proof-rp", "fencing_counter": 1,
    });
    let err = store.handle_task_handoff(peer, &handoff).unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_PATH_INVALID",
        "真实 handoff 经重解析点的证据路径必须被拒绝"
    );
    assert_eq!(r2proof_pin_count(&store, "T-R2PROOF-RP"), 0, "零钉扎");
    assert!(
        !_dir.path().join("evidence-archive").exists(),
        "拒绝请求不得产生归档目录"
    );
    // 清理重解析点本身（不触目标目录）。
    let _ = std::fs::remove_dir(&link_dir);
}
