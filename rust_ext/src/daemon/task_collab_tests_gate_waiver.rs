//! task_collab verdict 门禁·豁免与恢复域测试（R1-A 拆分 · REQ-15 ·
//! T-1797501978381-35510a73）。恢复域（applied→close 链复核）+ F3 零痕迹
//! 祖父 + F4 界线前豁免 + N1 豁免/waiver 凭据 apply 后恢复 close；
//! seed_trusted_archive / insert_review_entry 引自兄弟模块 gate_evidence。
//! 自 task_collab_tests_verdict_gate.rs 按行区间字节级迁入，断言零改写。
//! R1-B（T-1797501978381-a4438298 · AC-B1~B4）：原 test_n1_waiver_apply_then_close_roundtrip
//! 的冲突输入（旧 PASS 完整链 + 最新 BLOCKED + waiver 放行）按 test-plan 迁移为
//! 拒绝负例；该 nodeid 保留并改用合法夹具（无任何 verdict 投影 + 显式 waiver）
//! 验证原往返目的。新增 AC-B1 两写入口矩阵负例与 AC-B2 恢复 close 越界拒绝、
//! 完整链正例单次落账。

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

/// N1 正例（waiver 路径 · R1-B 重制）：无任何 verdict 投影的 legacy 任务 +
/// 显式 verdict_waiver apply → applied（basis mode=verdict_waiver 且
/// waiver_reason 落账）→ close 复核 basis 与 waiver 事件在账 → closed（单次
/// 落账：waiver/closed 事件各恰 1 条）。
///
/// 原「旧 PASS 完整链 + 最新 BLOCKED + waiver 放行」输入与断言已按
/// test-plan/AC-B3 迁移至 test_n1_waiver_apply_rejected_on_latest_block /
/// test_n1_waiver_close_rejected_on_latest_block（AC-B1 写前拒绝语义）；
/// 本用例保留原往返目的——合法 waiver apply→close 闭环（N1 死锁消除）。
/// 无任何投影时 AC-B1 分支不触发（verdicts 为空），legacy 逃生口保持不变。
#[test]
fn test_n1_waiver_apply_then_close_roundtrip() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-N1D", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-N1D", "tok-n1d", 1, "agent-r", "sess-r", "model-r");
    // 无任何 verdict 投影（legacy 逃生口：无投影时显式 waiver 仍可放行）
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
    {
        let conn = store.conn.lock().unwrap();
        let (waiver_events, closed_events): (i64, i64) = conn
            .query_row(
                "SELECT \
                    (SELECT COUNT(*) FROM task_events WHERE task_id = 'T-VG-N1D' \
                     AND reason_code = 'verdict_waiver'), \
                    (SELECT COUNT(*) FROM task_events WHERE task_id = 'T-VG-N1D' \
                     AND reason_code = 'closed')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(waiver_events, 1, "waiver 事件须恰 1 条（正例单次落账）");
        assert_eq!(closed_events, 1, "close 须落账恰 1 条");
    }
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

// ===========================================================================
// R1-B（T-1797501978381-a4438298 · AC-B1/B2/B3/B4）：最新有效投影为
// BLOCKED/UNVERIFIED 时 review→apply 与 review→close 两写入口在任何写入前
// 结构化拒绝（E_VERDICT_REQUIRED）——waiver 不覆盖最新否决、不借旧 PASS、
// 不消费豁免（伪造/存量均不借道）、不处理未完成退回、不绕过租约门禁；
// applied→close 恢复路径对 waiver basis 做本轮绑定复核（AC-B2，
// E_REVIEW_CHAIN_BASIS_MISSING）。负例零业务写入，正例单次落账。
// ===========================================================================

/// R1-B 本地夹具：入账一条 normalization binding 为空的 verdict——有效投影
/// 复算为 UNVERIFIED（binding 缺失不构成 pass 凭据，§4.1/§4.2）。
fn insert_gate_verdict_unverified(conn: &Connection, verdict_id: &str, task_id: &str) {
    conn.execute(
        "INSERT INTO task_verdict_events \
         (verdict_id, task_id, contract_id, contract_revision, contract_hash, \
          phase, reviewer_identity, clause_results, findings, overall, attestation, submitted_at, \
          normalization_version, normalization_rules_hash) \
         VALUES (?1, ?2, ?3, 1, 'sha256:tc', \
                 'blind_first_pass', '{}', '[]', '[]', 'pass', 'attested', 1700000000.0, \
                 '', '')",
        params![verdict_id, task_id, format!("TC-{task_id}")],
    )
    .unwrap();
}

/// AC-B1/B3（R1-B）：原 N1 waiver 正例的冲突输入（旧 PASS 未消费 + 完整链 +
/// 最新 BLOCKED + 显式 verdict_waiver）在修复后必须写前结构化拒绝——apply
/// 入口。原断言「waiver apply 放行」已按 test-plan 迁移为本负例（AC-B3）。
#[test]
fn test_n1_waiver_apply_rejected_on_latest_block() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-N1F", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-N1F", "tok-n1f", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        // 与原 test_n1_waiver_apply_then_close_roundtrip 完全相同的 BLOCKED 输入
        insert_gate_verdict(&conn, "V-N1F-OLD", "T-VG-N1F", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-N1F", "V-N1F-OLD", "he-n1f-1", "req-n1f-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-N1F", "he-n1f-2", "req-n1f-2", 1700000200.0, 200);
        insert_gate_verdict_at(&conn, "V-N1F-BLOCK", "T-VG-N1F", "block", 1700000300.0);
    }
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N1F", "lease_token": "tok-n1f", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: blocked waiver must not pass"},
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "最新 BLOCKED 时 waiver 不得借道 apply（AC-B1；原放行断言按 AC-B3 迁移）"
    );
    assert_no_gate_writes(&store, "T-VG-N1F");
}

/// AC-B1/B3（R1-B）：同上冲突输入的 review→close 直达入口——最新 BLOCKED +
/// waiver 直达 close 同样写前拒绝（与 apply 共用同一门禁）。
#[test]
fn test_n1_waiver_close_rejected_on_latest_block() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-N1G", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-N1G", "tok-n1g", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-N1G-OLD", "T-VG-N1G", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-N1G", "V-N1G-OLD", "he-n1g-1", "req-n1g-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-N1G", "he-n1g-2", "req-n1g-2", 1700000200.0, 200);
        insert_gate_verdict_at(&conn, "V-N1G-BLOCK", "T-VG-N1G", "block", 1700000300.0);
    }
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-N1G", "lease_token": "tok-n1g", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: blocked waiver close must not pass"},
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "最新 BLOCKED 时 waiver 不得借道直达 close（AC-B1；原放行断言按 AC-B3 迁移）"
    );
    assert_no_gate_writes(&store, "T-VG-N1G");
}

/// AC-B1/B4（R1-B）：最新两种无效投影（BLOCKED / UNVERIFIED）× review 两写
/// 入口（apply / 直达 close）× 有/无显式 verdict_waiver 的 8 格矩阵——全部
/// 写前 E_VERDICT_REQUIRED 拒绝，状态与业务事件零污染。UNVERIFIED 由空
/// normalization binding 复算（insert_gate_verdict_unverified）。
#[test]
fn test_b1_matrix_latest_invalid_projection_rejects_all_entries() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    for proj in ["blk", "unv"] {
        for entry in ["apply", "close"] {
            for with_waiver in [false, true] {
                let case_tag =
                    format!("{proj}-{entry}-{}", if with_waiver { "wv" } else { "nowv" });
                let task_id = format!("T-VG-B1M-{case_tag}");
                let lease_token = format!("tok-{task_id}");
                seed_task(&store, &task_id, "", "review", true);
                seed_reviewer_lease(
                    &store, &task_id, &lease_token, 1, "agent-r", "sess-r", "model-r",
                );
                {
                    let conn = store.conn.lock().unwrap();
                    let verdict_id = format!("V-{task_id}");
                    if proj == "unv" {
                        // overall=pass 但 binding 为空 → 有效投影 UNVERIFIED
                        insert_gate_verdict_unverified(&conn, &verdict_id, &task_id);
                    } else {
                        insert_gate_verdict_at(
                            &conn, &verdict_id, &task_id, "block", 1700000300.0,
                        );
                    }
                }
                let mut payload = serde_json::json!({
                    "task_id": task_id, "lease_token": lease_token, "fencing_counter": 1,
                });
                if with_waiver {
                    payload["verdict_waiver"] = serde_json::json!(
                        {"reason": format!("unit-test: b1 matrix {case_tag}")}
                    );
                }
                let result = if entry == "apply" {
                    store.handle_task_apply(peer.clone(), &payload)
                } else {
                    store.handle_task_close(peer.clone(), &payload)
                };
                let err = result.unwrap_err();
                assert_eq!(
                    err.code, "E_VERDICT_REQUIRED",
                    "矩阵格 {case_tag}：最新 {proj} 投影须写前拒绝（有无 waiver 均不放行）"
                );
                assert_no_gate_writes(&store, &task_id);
            }
        }
    }
}

/// AC-B1（R1-B）：伪造 gov_handoff_exemption 参数 + 最新 BLOCKED → 拒绝且
/// 豁免参数不被消费（无豁免事件落账，AC1 零污染）。
#[test]
fn test_b1_forged_exemption_not_borrowed_on_latest_block() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-B1FE", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-B1FE", "tok-b1fe", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict_at(&conn, "V-B1FE", "T-VG-B1FE", "block", 1700000300.0);
    }
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-B1FE", "lease_token": "tok-b1fe", "fencing_counter": 1,
                "gov_handoff_exemption": {
                    "approval_basis": "伪造的审批依据",
                    "reason": "试图借豁免绕过最新 BLOCKED",
                },
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "最新 BLOCKED 时伪造豁免参数不得借道（AC-B1）"
    );
    assert_no_gate_writes(&store, "T-VG-B1FE");
}

/// AC-B1（R1-B）：预插存量豁免事件（合法形状）+ 最新 BLOCKED → 拒绝且存量
/// 豁免不被消费/续借（豁免事件数保持恰 1 条，无新增业务写入）。
#[test]
fn test_b1_existing_exemption_not_borrowed_on_latest_block() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-B1EE", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-B1EE", "tok-b1ee", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict_at(&conn, "V-B1EE", "T-VG-B1EE", "block", 1700000300.0);
        // 预插存量豁免事件（历史豁免在账，模拟合法历史遗留）
        conn.execute(
            "INSERT INTO task_events \
             (task_id, from_status, to_status, reason_code, reason, actor_identity, \
              agent_session_id, role, monotonic_seq, authoritative_timestamp) \
             VALUES (?1, 'review', 'review', 'gov_handoff_exemption', ?2, \
                     'adjudicator-1', 'adjudicator-session-1', 'adjudicator', 10, \
                     1700000050.0)",
            params![
                "T-VG-B1EE",
                serde_json::json!({
                    "mode": "gov_handoff_exemption",
                    "approval_basis": "主理人批准：历史批次豁免",
                    "actor": "adjudicator-1",
                    "round": "V-B1EE-HIST",
                    "missing": "adjudicator_accepted",
                    "reason": "历史豁免在账",
                    "gate_boundary_event_id": 1,
                })
                .to_string(),
            ],
        )
        .unwrap();
    }
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-B1EE", "lease_token": "tok-b1ee", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: borrow existing exemption"},
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "最新 BLOCKED 时存量豁免不得被借道（AC-B1）"
    );
    {
        let conn = store.conn.lock().unwrap();
        let (exemption_count, status, gate_writes): (i64, String, i64) = conn
            .query_row(
                "SELECT \
                    (SELECT COUNT(*) FROM task_events WHERE task_id = 'T-VG-B1EE' \
                     AND reason_code = 'gov_handoff_exemption'), \
                    (SELECT status FROM tasks WHERE id = 'T-VG-B1EE'), \
                    (SELECT COUNT(*) FROM task_events WHERE task_id = 'T-VG-B1EE' \
                     AND reason_code IN ('verdict_waiver', 'applied', 'closed', \
                       'gov_gate_boundary'))",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(exemption_count, 1, "存量豁免不得被消费或重复落账");
        assert_eq!(status, "review", "拒绝后状态不得变化");
        assert_eq!(gate_writes, 0, "拒绝路径不得新增任何业务写入");
    }
}

/// AC-B1（R1-B）：存在未完成退回（adjudicator_returned + fix_defect 未 done）
/// 且最新 BLOCKED → 拒绝；未完成退回不被处理，waiver 不借道。
#[test]
fn test_b1_incomplete_return_not_processed_on_latest_block() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-B1IR", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-B1IR", "tok-b1ir", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-B1IR-OLD", "T-VG-B1IR", "pass");
        // adjudicator_returned 退回交接（未闭环）
        insert_role_handoff_event(
            &conn,
            "T-VG-B1IR",
            "adjudicator",
            serde_json::json!({
                "task_id": "T-VG-B1IR",
                "from_role": "adjudicator",
                "outcome": "adjudicator_returned",
                "next_role": "implementer",
                "next_action": "fix_defect",
                "reason": "退回整改",
                "request_id": "req-b1ir-ret",
                "step_id": null,
                "report_request_id": "req-b1ir-ret",
                "fencing_counter": 1,
                "source_role": "adjudicator",
                "handoff_event_id": "he-b1ir-ret",
            }),
            1700000100.0,
            100,
        );
        // fix_defect step in_progress（未完成退回）
        insert_remediation_step(
            &conn,
            "T-VG-B1IR",
            "S-B1IR-FIX",
            1,
            "in_progress",
            serde_json::json!({
                "remediation_of_step_id": "0",
                "source_outcome": "adjudicator_returned",
                "source_verdict_id": "V-B1IR-OLD",
                "source_findings": [],
                "source_handoff_event_id": "he-b1ir-ret",
                "source_handoff_request_id": "req-b1ir-ret",
            }),
        );
        // 最新 BLOCKED
        insert_gate_verdict_at(&conn, "V-B1IR-BLOCK", "T-VG-B1IR", "block", 1700000300.0);
    }
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-B1IR", "lease_token": "tok-b1ir", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: incomplete return + waiver"},
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_VERDICT_REQUIRED",
        "存在未完成退回且最新 BLOCKED 时不得处理/放行（AC-B1）"
    );
    assert_no_gate_writes(&store, "T-VG-B1IR");
}

/// AC-B1（R1-B）：错租约 token + 最新 BLOCKED + waiver → 租约门禁先行
/// （E_LEASE_TOKEN_MISMATCH），waiver 不绕过任何前置门禁。
#[test]
fn test_b1_lease_error_not_bypassed_by_waiver_on_latest_block() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-B1LE", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-B1LE", "tok-b1le-right", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict_at(&conn, "V-B1LE", "T-VG-B1LE", "block", 1700000300.0);
    }
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-B1LE", "lease_token": "tok-b1le-wrong", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: waiver must not bypass lease"},
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_LEASE_TOKEN_MISMATCH",
        "错租约时 waiver 不得绕过租约门禁（AC-B1 门禁顺序）"
    );
    assert_no_gate_writes(&store, "T-VG-B1LE");
}

/// AC-B2/B4（R1-B）：waiver apply 后最新出现 BLOCKED → applied→close 暂停
/// （E_REVIEW_CHAIN_BASIS_MISSING，状态停留 applied）——旧错误放行路径签发
/// 的 waiver 不得续关（恢复缺陷探针的单测版）。
#[test]
fn test_b2_waiver_close_rejected_when_new_block_after_apply() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-B2NB", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-B2NB", "tok-b2nb", 1, "agent-r", "sess-r", "model-r");
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-B2NB", "lease_token": "tok-b2nb", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: waiver then new block"},
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict_at(&conn, "V-B2NB-NEWBLOCK", "T-VG-B2NB", "block", 1700001000.0);
    }
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-B2NB", "lease_token": "tok-b2nb", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_BASIS_MISSING",
        "waiver apply 后最新 BLOCKED 时恢复 close 必须暂停（AC-B2）"
    );
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-VG-B2NB'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "applied", "复核拒绝后状态停留 applied");
        let closed_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = 'T-VG-B2NB' \
                 AND reason_code = 'closed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(closed_events, 0, "拒绝路径不得落 closed 事件");
    }
}

/// AC-B2/B4（R1-B）：waiver apply 后出现新轮次未消费 PASS → waiver 不再绑定
/// 本轮，applied→close 暂停（E_REVIEW_CHAIN_BASIS_MISSING，须走完整正式交接链）。
#[test]
fn test_b2_waiver_close_rejected_when_new_unconsumed_pass_after_apply() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-B2NP", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-B2NP", "tok-b2np", 1, "agent-r", "sess-r", "model-r");
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-B2NP", "lease_token": "tok-b2np", "fencing_counter": 1,
                "verdict_waiver": {"reason": "unit-test: waiver then new pass"},
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied");
    {
        let conn = store.conn.lock().unwrap();
        // 新轮次 PASS：未消费（无整改闭环），waiver 不再绑定本轮
        insert_gate_verdict_at(&conn, "V-B2NP-NEWPASS", "T-VG-B2NP", "pass", 1700001100.0);
    }
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-B2NP", "lease_token": "tok-b2np", "fencing_counter": 1
            }),
        )
        .unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_CHAIN_BASIS_MISSING",
        "waiver apply 后新轮次未消费 PASS 时恢复 close 必须暂停（AC-B2）"
    );
    {
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-VG-B2NP'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "applied", "复核拒绝后状态停留 applied");
    }
}

/// AC-B4（R1-B）：合法完整三段链（reviewer pass → adjudicator accepted）
/// apply 放行且 basis（mode=verdict_chain）恰 1 条落账；close 放行且 closed
/// 恰 1 条、basis 不重复落账——正例单次落账证明（与负例零写入互补）。
#[test]
fn test_b2_full_chain_apply_close_accounting() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    seed_task(&store, "T-VG-B2FC", "", "review", true);
    seed_reviewer_lease(&store, "T-VG-B2FC", "tok-b2fc", 1, "agent-r", "sess-r", "model-r");
    {
        let conn = store.conn.lock().unwrap();
        insert_gate_verdict(&conn, "V-B2FC", "T-VG-B2FC", "pass");
        insert_reviewer_pass_handoff(
            &conn, "T-VG-B2FC", "V-B2FC", "he-b2fc-1", "req-b2fc-1", 1700000100.0, 100,
        );
        insert_adjudicator_accepted_handoff(&conn, "T-VG-B2FC", "he-b2fc-2", "req-b2fc-2", 1700000200.0, 200);
    }
    let res = store
        .handle_task_apply(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-VG-B2FC", "lease_token": "tok-b2fc", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "applied", "完整链 apply 放行");
    {
        let conn = store.conn.lock().unwrap();
        let (basis_count, chain_basis): (i64, String) = conn
            .query_row(
                "SELECT COUNT(*), \
                    (SELECT reason FROM task_events WHERE task_id = 'T-VG-B2FC' \
                     AND reason_code = 'review_chain_basis' \
                     ORDER BY event_id DESC LIMIT 1) \
                 FROM task_events WHERE task_id = 'T-VG-B2FC' \
                 AND reason_code = 'review_chain_basis'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(basis_count, 1, "apply 须恰落 1 条 basis（单次落账）");
        let basis: serde_json::Value = serde_json::from_str(&chain_basis).unwrap();
        assert_eq!(basis["mode"], "verdict_chain", "完整链 basis mode=verdict_chain");
        assert_eq!(basis["verdict_id"], "V-B2FC", "basis 绑定本轮 verdict");
    }
    let res = store
        .handle_task_close(
            peer,
            &serde_json::json!({
                "task_id": "T-VG-B2FC", "lease_token": "tok-b2fc", "fencing_counter": 1
            }),
        )
        .unwrap();
    assert_eq!(res["status"], "closed", "完整链 close 放行");
    {
        let conn = store.conn.lock().unwrap();
        let (basis_count, closed_count): (i64, i64) = conn
            .query_row(
                "SELECT \
                    (SELECT COUNT(*) FROM task_events WHERE task_id = 'T-VG-B2FC' \
                     AND reason_code = 'review_chain_basis'), \
                    (SELECT COUNT(*) FROM task_events WHERE task_id = 'T-VG-B2FC' \
                     AND reason_code = 'closed')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(basis_count, 1, "close 不得重复落 basis");
        assert_eq!(closed_count, 1, "close 须恰落 1 条 closed 事件");
    }
}
