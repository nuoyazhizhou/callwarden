//! task_collab verdict 门禁·豁免与恢复域测试（R1-A 拆分 · REQ-15 ·
//! T-1797501978381-35510a73）。恢复域（applied→close 链复核）+ F3 零痕迹
//! 祖父 + F4 界线前豁免 + N1 豁免/waiver 凭据 apply 后恢复 close；
//! seed_trusted_archive / insert_review_entry 引自兄弟模块 gate_evidence。
//! 自 task_collab_tests_verdict_gate.rs 按行区间字节级迁入，断言零改写。

use super::*;
use super::gate_evidence::{insert_review_entry, seed_trusted_archive};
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
