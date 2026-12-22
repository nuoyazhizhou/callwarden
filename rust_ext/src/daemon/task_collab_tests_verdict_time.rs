//! F2-SPLIT · REQ-15 · T-1797933102660-ca4e6ab0：自 task_collab_tests_gate_evidence.rs
//! L1207 起按行区间字节级迁入 seed_real_verdict_task 夹具与四个真实提交测试，
//! 断言零改写；本文件由 gate_evidence 的 verdict_time 子模块挂载。

use super::*;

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
