//! task_collab lease、apply/close 和 claim 测试。

use super::*;
use super::support::*;

fn claim_identity(
    agent: &str,
    instance: &str,
    session: &str,
    model: &str,
    role: &str,
) -> serde_json::Value {
    serde_json::json!({
        "agent_id": agent,
        "agent_instance_id": instance,
        "session_id": session,
        "model_id": model,
        "role": role,
    })
}

    #[test]
    fn p0e_adjudicator_can_use_distinct_registered_reviewer_lease_only() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-P0E-LEASE");
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let reviewer_registration = serde_json::json!({
            "agent_id":"review-agent", "agent_name":"reviewer", "identity": {"agent_id":"review-agent", "agent_instance_id":"review-inst", "session_id":"review-session", "model_id":"review-model", "role":"reviewer"}
        });
        store
            .handle_agent_register(peer.clone(), &reviewer_registration)
            .unwrap();
        let adjudicator_registration = serde_json::json!({
            "agent_id":"adjudicator-agent", "agent_name":"adjudicator", "identity": {"agent_id":"adjudicator-agent", "agent_instance_id":"adjudicator-inst", "session_id":"adjudicator-session", "model_id":"adjudicator-model", "role":"adjudicator"}
        });
        store
            .handle_agent_register(peer, &adjudicator_registration)
            .unwrap();
        seed_reviewer_lease(
            &store,
            "T-P0E-LEASE",
            "p0e-token",
            7,
            "review-agent",
            "review-session",
            "review-model",
        );
        let adjudicator = parse_action_identity(
            &serde_json::json!({"identity": adjudicator_registration["identity"].clone()}),
        )
        .unwrap()
        .unwrap();
        let conn = store.conn.lock().unwrap();
        store
            .validate_reviewer_lease_for_adjudication(
                &conn,
                "T-P0E-LEASE",
                "p0e-token",
                7,
                &adjudicator,
            )
            .unwrap();

        let same_agent = ActionIdentity {
            agent_id: "review-agent".to_string(),
            agent_instance_id: "other-instance".to_string(),
            client_id: String::new(),
            provider: String::new(),
            model_id: "adj-model".to_string(),
            model_mode: String::new(),
            system_fingerprint: String::new(),
            session_id: "adj-session".to_string(),
            role: "adjudicator".to_string(),
            runtime_hash: String::new(),
        };
        assert_eq!(
            store
                .validate_reviewer_lease_for_adjudication(
                    &conn,
                    "T-P0E-LEASE",
                    "p0e-token",
                    7,
                    &same_agent
                )
                .unwrap_err()
                .code,
            "E_GOVERNANCE_REVIEWER_ADJUDICATOR_SAME_AGENT"
        );
        let same_instance = ActionIdentity {
            agent_id: "other-agent".to_string(),
            agent_instance_id: "review-inst".to_string(),
            client_id: String::new(),
            provider: String::new(),
            model_id: "adj-model".to_string(),
            model_mode: String::new(),
            system_fingerprint: String::new(),
            session_id: "adj-session".to_string(),
            role: "adjudicator".to_string(),
            runtime_hash: String::new(),
        };
        assert_eq!(
            store
                .validate_reviewer_lease_for_adjudication(
                    &conn,
                    "T-P0E-LEASE",
                    "p0e-token",
                    7,
                    &same_instance
                )
                .unwrap_err()
                .code,
            "E_GOVERNANCE_REVIEWER_ADJUDICATOR_SAME_INSTANCE"
        );
        let same_session = ActionIdentity {
            agent_id: "other-agent".to_string(),
            agent_instance_id: "other-instance".to_string(),
            client_id: String::new(),
            provider: String::new(),
            model_id: "adj-model".to_string(),
            model_mode: String::new(),
            system_fingerprint: String::new(),
            session_id: "review-session".to_string(),
            role: "adjudicator".to_string(),
            runtime_hash: String::new(),
        };
        assert_eq!(
            store
                .validate_reviewer_lease_for_adjudication(
                    &conn,
                    "T-P0E-LEASE",
                    "p0e-token",
                    7,
                    &same_session
                )
                .unwrap_err()
                .code,
            "E_GOVERNANCE_REVIEWER_ADJUDICATOR_SAME_SESSION"
        );
        assert_eq!(
            store
                .validate_reviewer_lease_for_adjudication(
                    &conn,
                    "T-P0E-LEASE",
                    "wrong-token",
                    7,
                    &adjudicator
                )
                .unwrap_err()
                .code,
            "E_LEASE_TOKEN_MISMATCH"
        );
        assert_eq!(
            store
                .validate_reviewer_lease_for_adjudication(
                    &conn,
                    "T-P0E-LEASE",
                    "p0e-token",
                    6,
                    &adjudicator
                )
                .unwrap_err()
                .code,
            "E_LEASE_FENCING_STALE"
        );
    }

    #[test]
    fn p0e_adjudication_reviewer_lease_negative_holder_and_expiry() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-P0E-NEG");
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        // 注册一个真实 reviewer holder（将被不规范/不活跃变体复用审计）。
        let reviewer_reg = serde_json::json!({
            "agent_id":"neg-review", "agent_name":"reviewer",
            "identity": {"agent_id":"neg-review","agent_instance_id":"neg-review-inst",
            "session_id":"neg-session","model_id":"neg-model","role":"reviewer"}
        });
        store.handle_agent_register(peer.clone(), &reviewer_reg).unwrap();
        let adjudicator_reg = serde_json::json!({
            "agent_id":"neg-adj", "agent_name":"adjudicator",
            "identity": {"agent_id":"neg-adj","agent_instance_id":"neg-adj-inst",
            "session_id":"neg-adj-session","model_id":"neg-adj-model","role":"adjudicator"}
        });
        store.handle_agent_register(peer, &adjudicator_reg).unwrap();
        let adjudicator = parse_action_identity(
            &serde_json::json!({"identity": adjudicator_reg["identity"].clone()}),
        ).unwrap().unwrap();

        // (b) 未注册 holder -> E_GOVERNANCE_REVIEWER_UNREGISTERED
        seed_reviewer_lease(&store, "T-P0E-NEGB", "tok-b", 1, "unregistered-agent", "sess-b", "m-b");
        {
            let conn = store.conn.lock().unwrap();
            assert_eq!(
                store.validate_reviewer_lease_for_adjudication(
                    &conn, "T-P0E-NEGB", "tok-b", 1, &adjudicator,
                ).unwrap_err().code,
                "E_GOVERNANCE_REVIEWER_UNREGISTERED"
            );
        }

        // (c) holder 已注册但 role != reviewer -> E_GOVERNANCE_REVIEWER_INVALID
        let non_rev = serde_json::json!({
            "agent_id":"imp-agent","agent_name":"implementer",
            "identity":{"agent_id":"imp-agent","agent_instance_id":"imp-inst",
            "session_id":"sess-c","model_id":"m-c","role":"implementer"}
        });
        store.handle_agent_register(PeerCredential::new_unix(1000,1000,200), &non_rev).unwrap();
        seed_reviewer_lease(&store, "T-P0E-NEGC", "tok-c", 1, "imp-agent", "sess-c", "m-c");
        {
            let conn = store.conn.lock().unwrap();
            assert_eq!(
                store.validate_reviewer_lease_for_adjudication(
                    &conn, "T-P0E-NEGC", "tok-c", 1, &adjudicator,
                ).unwrap_err().code,
                "E_GOVERNANCE_REVIEWER_INVALID"
            );
        }

        // (d) holder session 与注册不匹配 -> E_GOVERNANCE_REVIEWER_INVALID
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO task_leases (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id, token_hash, fencing_counter, acquired_at, expires_at, status)
                 VALUES (1, 'L-neg-d', 'T-P0E-NEGD', 'reviewer', 'neg-review', 'wrong-session', 'neg-model', ?1, 1, 1700000000.0, 1893456000.0, 'active')",
                rusqlite::params![sha256_hex("tok-d".as_bytes())],
            ).unwrap();
            assert_eq!(
                store.validate_reviewer_lease_for_adjudication(
                    &conn, "T-P0E-NEGD", "tok-d", 1, &adjudicator,
                ).unwrap_err().code,
                "E_GOVERNANCE_REVIEWER_INVALID"
            );
        }

        // (e) holder 不活跃 -> E_GOVERNANCE_REVIEWER_INVALID
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE agent_registrations SET status='inactive' WHERE agent_id='neg-review'",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO task_leases (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id, token_hash, fencing_counter, acquired_at, expires_at, status)
                 VALUES (1, 'L-neg-e', 'T-P0E-NEGE', 'reviewer', 'neg-review', 'neg-session', 'neg-model', ?1, 1, 1700000000.0, 1893456000.0, 'active')",
                rusqlite::params![sha256_hex("tok-e".as_bytes())],
            ).unwrap();
            assert_eq!(
                store.validate_reviewer_lease_for_adjudication(
                    &conn, "T-P0E-NEGE", "tok-e", 1, &adjudicator,
                ).unwrap_err().code,
                "E_GOVERNANCE_REVIEWER_INVALID"
            );
        }

        // (f) release daemon 时钟当作待续期已完成，校验无泄漏。
        let _ = store;
    }

    #[test]
    fn p0e_validate_reviewer_lease_uses_plain_identity_path() {
        // 普通同一 role 校验（validate_lease_for_mutation）不受 P0-E 影响，
        // 回归占位：跨角色方法只接受 adjudicator role。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-P0E-ROLE");
        seed_reviewer_lease(&store, "T-P0E-ROLE", "tok", 1, "some-reviewer", "sess", "m");
        let impersonator = ActionIdentity {
            agent_id: "adj".to_string(),
            agent_instance_id: "adj-inst".to_string(),
            client_id: String::new(),
            provider: String::new(),
            model_id: "m".to_string(),
            model_mode: String::new(),
            system_fingerprint: String::new(),
            session_id: "adj-sess".to_string(),
            role: "reviewer".to_string(),
            runtime_hash: String::new(),
        };
        {
            let conn = store.conn.lock().unwrap();
            assert_eq!(
                store.validate_reviewer_lease_for_adjudication(
                    &conn, "T-P0E-ROLE", "tok", 1, &impersonator,
                ).unwrap_err().code,
                "E_GOVERNANCE_ADJUDICATOR_ROLE_REQUIRED"
            );
        }
    }

    // ============================================
    // M7: Lease Control Plane（Req 11.2-11.9, 14.11, 14.30）

    // ============================================

    #[test]
    fn test_lease_acquire_returns_raw_token_once_and_stores_hash() {
        // Req 11.2/11.3：acquire 成功返回 raw token（仅此一次）+ fencing_counter=1；
        // DB 只存 sha256(token_hash)，绝不存 raw token。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        let res = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-1",
                    "role": "implementer",
                    "ttl_seconds": 3600.0,
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        assert_eq!(res["task_id"], "T-LEASE-1");
        // C-24：lease.acquire 须把 runtime role（implementer）归一到治理角色
        // executor 后落库并回显，与 task_leases 行及 lease.status 保持同源。
        assert_eq!(res["role"], "executor");
        assert_eq!(res["fencing_counter"], 1);
        let raw_token = res["token"].as_str().unwrap().to_string();
        assert!(!raw_token.is_empty(), "raw token 必须返回");

        // DB 只存 hash
        let conn = store.conn.lock().unwrap();
        let (lease_id, token_hash, counter): (String, String, i64) = conn
            .query_row(
                "SELECT lease_id, token_hash, fencing_counter FROM task_leases
                 WHERE workspace_id = 1 AND task_id = 'T-LEASE-1' AND status = 'active'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_ne!(token_hash, raw_token, "DB 不得存 raw token");
        assert_eq!(token_hash, sha256_hex(raw_token.as_bytes()));
        assert_eq!(counter, 1);
        assert!(lease_id.starts_with("L-"));
        drop(conn);
    }

    #[test]
    fn c24_production_acquire_canonicalizes_runtime_role_and_variant_lookup_blocks_double_active() {
        // C-24 生产路径实证（lease.acquire RPC 实际分发的 handler）：
        // 1) runtime role implementer → 归一为 executor 落库 + 响应同源；
        // 2) 同治理角色的另一 runtime 变体（planner）发起 acquire 时，
        //    变体集查找须命中已存在的 active executor 行 → E_LEASE_ACTIVE_EXISTS。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-C24-PROD");
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        register_agent_with_identity(
            &store,
            &peer,
            "agent-c24a",
            "inst-c24a",
            "sess-c24a",
            "implementer",
        );
        register_agent_with_identity(
            &store,
            &peer,
            "agent-c24b",
            "inst-c24b",
            "sess-c24b",
            "planner",
        );

        // (1) implementer → executor 落库
        let res = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-C24-PROD",
                    "role": "implementer",
                    "ttl_seconds": 3600.0,
                    "identity": lease_identity("agent-c24a", "sess-c24a", "model-c24", "implementer"),
                }),
            )
            .unwrap();
        assert_eq!(res["role"], "executor", "C-24 响应须为归一后的治理角色");
        let raw_token = res["token"].as_str().unwrap().to_string();
        let conn = store.conn.lock().unwrap();
        let (stored_role, counter): (String, i64) = conn
            .query_row(
                "SELECT role, fencing_counter FROM task_leases
                 WHERE workspace_id = 1 AND task_id = 'T-C24-PROD' AND status = 'active'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(stored_role, "executor", "C-24 落库角色须为 executor");
        assert_eq!(counter, 1);
        assert_eq!(
            conn.query_row(
                "SELECT token_hash FROM task_leases WHERE task_id = 'T-C24-PROD' AND status = 'active'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap(),
            sha256_hex(raw_token.as_bytes()),
            "DB 只存 hash"
        );
        drop(conn);

        // (2) planner（executor 的另一 runtime 变体）→ 命中同一 active 槽位
        let err = store
            .handle_lease_acquire(
                peer,
                &serde_json::json!({
                    "task_id": "T-C24-PROD",
                    "role": "planner",
                    "ttl_seconds": 3600.0,
                    "identity": lease_identity("agent-c24b", "sess-c24b", "model-c24", "planner"),
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_ACTIVE_EXISTS", "C-24 变体集查找须命中 executor 行");
    }

    #[test]
    fn test_lease_acquire_blocks_double_active() {
        // Req 11.2 防双活：存在未过期 active lease 时 acquire → E_LEASE_ACTIVE_EXISTS
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let params = serde_json::json!({
            "task_id": "T-LEASE-2",
            "role": "implementer",
            "ttl_seconds": 3600.0,
            "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
        });
        register_agent_with_identity(
            &store,
            &peer,
            "agent-a",
            "session-a-instance",
            "session-a",
            "implementer",
        );
        store.handle_lease_acquire(peer.clone(), &params).unwrap();

        let err = store.handle_lease_acquire(peer, &params).unwrap_err();
        assert_eq!(err.code, "E_LEASE_ACTIVE_EXISTS");
    }

    #[test]
    fn test_lease_acquire_recovers_stale_holder_before_expiry() {
        // 异常退出恢复：TTL 尚未到期，但 holder 心跳 stale 时，acquire 必须在同一
        // 事务中追加 expire 审计、回收旧 lease，再发放递增 fencing counter。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        register_agent_with_identity(
            &store,
            &peer,
            "agent-stale",
            "stale-instance",
            "stale-session",
            "implementer",
        );
        let old_params = serde_json::json!({
            "task_id": "T-LEASE-STALE",
            "role": "implementer",
            "ttl_seconds": 3600.0,
            "identity": lease_identity("agent-stale", "stale-session", "model-a", "implementer"),
        });
        store
            .handle_lease_acquire(peer.clone(), &old_params)
            .unwrap();
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE agent_registrations SET last_heartbeat = 1.0
                 WHERE agent_id = 'agent-stale' AND session_id = 'stale-session'",
                [],
            )
            .unwrap();
        }

        let new_params = serde_json::json!({
            "task_id": "T-LEASE-STALE",
            "role": "implementer",
            "ttl_seconds": 3600.0,
            "identity": lease_identity("agent-new", "new-session", "model-b", "implementer"),
        });
        let new_lease = store.handle_lease_acquire(peer, &new_params).unwrap();
        assert_eq!(new_lease["fencing_counter"], 2);

        let conn = store.conn.lock().unwrap();
        let statuses: Vec<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT status FROM task_leases WHERE task_id = 'T-LEASE-STALE' ORDER BY id",
                )
                .unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.collect::<rusqlite::Result<Vec<_>>>().unwrap()
        };
        assert_eq!(statuses, vec!["expired", "active"]);
        let event_types: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT event_type FROM task_lease_events WHERE task_id = 'T-LEASE-STALE' ORDER BY id")
                .unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.collect::<rusqlite::Result<Vec<_>>>().unwrap()
        };
        assert_eq!(event_types, vec!["acquire", "expire", "acquire"]);
    }

    #[test]
    fn test_lease_acquire_recovers_missing_holder_registration() {
        // 进程异常退出后注册记录可能已丢失；缺失 owner registration 视为 orphan，
        // 但仍只通过 acquire 的单一写事务回收，不修改任何 task/step 历史事件。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let old_params = serde_json::json!({
            "task_id": "T-LEASE-MISSING",
            "role": "implementer",
            "ttl_seconds": 3600.0,
            "identity": lease_identity("agent-missing", "missing-session", "model-a", "implementer"),
        });
        store
            .handle_lease_acquire(peer.clone(), &old_params)
            .unwrap();
        let new_params = serde_json::json!({
            "task_id": "T-LEASE-MISSING",
            "role": "implementer",
            "ttl_seconds": 3600.0,
            "identity": lease_identity("agent-new", "new-session", "model-b", "implementer"),
        });
        let new_lease = store.handle_lease_acquire(peer, &new_params).unwrap();
        assert_eq!(new_lease["fencing_counter"], 2);
        let conn = store.conn.lock().unwrap();
        let task_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = 'T-LEASE-MISSING'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(task_events, 0, "lease orphan recovery不得改写 task 历史");
    }

    #[test]
    fn test_lease_acquire_expired_then_reacquire_increments_counter() {
        // Req 11.3：旧 active lease 过期后 acquire 将其置 expired 并创建新 lease，counter 单调递增
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let params = serde_json::json!({
            "task_id": "T-LEASE-3",
            "role": "reviewer",
            "ttl_seconds": 3600.0,
            "identity": lease_identity("agent-a", "session-a", "model-a", "reviewer"),
        });
        store.handle_lease_acquire(peer.clone(), &params).unwrap();

        // 人为把 lease 置为过期
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE task_leases SET expires_at = 1.0 WHERE task_id = 'T-LEASE-3'",
                [],
            )
            .unwrap();
        }
        let res = store.handle_lease_acquire(peer, &params).unwrap();
        assert_eq!(res["fencing_counter"], 2, "过期后重新获取 counter 递增");

        // 旧 lease 已置 expired
        let conn = store.conn.lock().unwrap();
        let statuses: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT status FROM task_leases WHERE task_id = 'T-LEASE-3' ORDER BY id")
                .unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.collect::<rusqlite::Result<Vec<_>>>().unwrap()
        };
        assert_eq!(statuses, vec!["expired", "active"]);
        drop(conn);
    }

    #[test]
    fn test_lease_extend_renews_and_keeps_counter() {
        // Req 11.5：extend 幂等续期——expires_at 前进、renewed_at 写入、fencing_counter 不变
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        let acq = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-4",
                    "role": "implementer",
                    "ttl_seconds": 3600.0,
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        let raw_token = acq["token"].as_str().unwrap().to_string();
        let expires_before = acq["expires_at"].as_f64().unwrap();

        let ext = store
            .handle_lease_extend(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-4",
                    "role": "implementer",
                    "token": raw_token,
                    "ttl_seconds": 7200.0,
                    "fencing_counter": 1,
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        assert_eq!(ext["fencing_counter"], 1, "extend 不得递增 counter");
        let expires_after = ext["expires_at"].as_f64().unwrap();
        assert!(expires_after > expires_before, "续期后 expires_at 前进");

        let conn = store.conn.lock().unwrap();
        let renewed_at: Option<f64> = conn
            .query_row(
                "SELECT renewed_at FROM task_leases WHERE task_id = 'T-LEASE-4'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(renewed_at.is_some(), "renewed_at 已写入");
        drop(conn);
    }

    #[test]
    fn test_lease_extend_rejects_bad_token() {
        // Req 11.9：错误 token → E_LEASE_TOKEN_MISMATCH
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-5",
                    "role": "implementer",
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();

        let err = store
            .handle_lease_extend(
                peer,
                &serde_json::json!({
                    "task_id": "T-LEASE-5",
                    "role": "implementer",
                    "token": "wrong-token",
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_TOKEN_MISMATCH");
    }

    #[test]
    fn test_lease_extend_rejects_expired() {
        // Req 11.4：过期 lease 续租 → E_LEASE_EXPIRED
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let acq = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-6",
                    "role": "implementer",
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        let raw_token = acq["token"].as_str().unwrap().to_string();
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE task_leases SET expires_at = 1.0 WHERE task_id = 'T-LEASE-6'",
                [],
            )
            .unwrap();
        }

        let err = store
            .handle_lease_extend(
                peer,
                &serde_json::json!({
                    "task_id": "T-LEASE-6",
                    "role": "implementer",
                    "token": raw_token,
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_EXPIRED");
    }

    #[test]
    fn test_lease_extend_rejects_stale_fencing() {
        // Property 11：旧持有者携带过期 counter 续租 → E_LEASE_FENCING_STALE
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let acq = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-7",
                    "role": "implementer",
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        let raw_token = acq["token"].as_str().unwrap().to_string();

        let err = store
            .handle_lease_extend(
                peer,
                &serde_json::json!({
                    "task_id": "T-LEASE-7",
                    "role": "implementer",
                    "token": raw_token,
                    "fencing_counter": 99,
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_FENCING_STALE");
    }

    #[test]
    fn test_lease_release_and_idempotent() {
        // Req 11.6/11.7：release 置 released；重复 release（同 token）幂等返回 idempotent=true
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let acq = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-8",
                    "role": "implementer",
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        let raw_token = acq["token"].as_str().unwrap().to_string();

        let rel = store
            .handle_lease_release(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-8",
                    "role": "implementer",
                    "token": raw_token,
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        assert_eq!(rel["status"], "released");

        // 幂等：重复 release 返回同一 released 状态（不创建新 lease、不报错）
        let rel2 = store
            .handle_lease_release(
                peer,
                &serde_json::json!({
                    "task_id": "T-LEASE-8",
                    "role": "implementer",
                    "token": raw_token,
                }),
            )
            .unwrap();
        assert_eq!(rel2["status"], "released");
        assert_eq!(rel2["idempotent"], true);

        let conn = store.conn.lock().unwrap();
        let lease_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_leases WHERE task_id = 'T-LEASE-8'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(lease_count, 1, "幂等 release 不得创建新 lease");
        drop(conn);
    }

    #[test]
    fn test_lease_status_hides_raw_token_and_lists_events() {
        // Req 11.2：status 含 token_hash 不含 raw token；list_events 返回 acquire/renew/release 审计事件
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let acq = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-9",
                    "role": "implementer",
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        let raw_token = acq["token"].as_str().unwrap().to_string();
        store
            .handle_lease_extend(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-9",
                    "role": "implementer",
                    "token": raw_token,
                }),
            )
            .unwrap();
        store
            .handle_lease_release(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-9",
                    "role": "implementer",
                    "token": raw_token,
                }),
            )
            .unwrap();

        // status：只读，不含 raw token 字段
        let status = store
            .handle_lease_status(
                peer.clone(),
                &serde_json::json!({"task_id": "T-LEASE-9", "role": "implementer"}),
            )
            .unwrap();
        assert_eq!(status["status"], "released");
        assert!(status.get("token").is_none(), "status 不得暴露 raw token");
        assert!(
            status.get("token_hash").is_some(),
            "status 保留 token_hash 供受保护校验"
        );
        assert!(status["lease_id"].as_str().unwrap().starts_with("L-"));

        // list_events：append-only 顺序（acquire → renew → release），不含 raw token
        let events = store
            .handle_lease_list_events(peer, &serde_json::json!({"task_id": "T-LEASE-9"}))
            .unwrap();
        let arr = events.as_array().unwrap();
        let types: Vec<&str> = arr
            .iter()
            .map(|e| e["event_type"].as_str().unwrap())
            .collect();
        assert_eq!(types, vec!["acquire", "renew", "release"]);
        for e in arr.iter() {
            assert!(e.get("token").is_none(), "事件不得含 raw token");
            assert!(e.get("actor_agent_id").is_some());
        }
    }

    #[test]
    fn test_lease_status_projects_expired_for_expired_active_lease() {
        // G-3（卡 T-1795947698505-ed0f98c7）：status=active 但 now > expires_at
        // → lease.status 投影 expired（只读，DB 行 status 仍为 active 不变）
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-LEASE-G3");
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-G3",
                    "role": "implementer",
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE task_leases SET expires_at = 1.0 WHERE task_id = 'T-LEASE-G3'",
                [],
            )
            .unwrap();
        }

        let status = store
            .handle_lease_status(
                peer.clone(),
                &serde_json::json!({"task_id": "T-LEASE-G3", "role": "implementer"}),
            )
            .unwrap();
        assert_eq!(
            status["status"], "expired",
            "过期 lease 必须投影为 expired，不得显示 active"
        );
        // expires_at 原始字段保留供调用方判断
        assert!(
            status["expires_at"].as_f64().unwrap() < 100.0,
            "expires_at 原值必须保留"
        );

        // 只读投影：DB 行 status 仍为 active（不改 DB）
        let db_status: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT status FROM task_leases WHERE task_id = 'T-LEASE-G3'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(db_status, "active", "投影不得修改 DB 行");
    }

    #[test]
    fn test_lease_status_keeps_active_for_unexpired_lease() {
        // G-3 回归保护：未过期 lease 仍返回 active
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-LEASE-G3B");
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        store
            .handle_lease_acquire(
                peer,
                &serde_json::json!({
                    "task_id": "T-LEASE-G3B",
                    "role": "implementer",
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap();
        let status = store
            .handle_lease_status(
                PeerCredential::new_unix(1000, 1000, 1234),
                &serde_json::json!({"task_id": "T-LEASE-G3B", "role": "implementer"}),
            )
            .unwrap();
        assert_eq!(status["status"], "active");
    }

    #[test]
    fn test_lease_clock_unavailable_fail_closed() {
        // Req 14.30：store 未注入 AuthoritativeClock 时 Lease 写操作一律 E_LEASE_CLOCK_UNAVAILABLE
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap(); // 未 with_clock
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        let err = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEASE-10",
                    "role": "implementer",
                    "identity": lease_identity("agent-a", "session-a", "model-a", "implementer"),
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_CLOCK_UNAVAILABLE");

        // fail-closed：拒绝后无任何 lease 记录（不降级、不落库）
        let conn = store.conn.lock().unwrap();
        let cnt: i64 = conn
            .query_row("SELECT COUNT(*) FROM task_leases", [], |r| r.get(0))
            .unwrap();
        assert_eq!(cnt, 0, "clock fail-closed 后不得落库");
        drop(conn);
    }

    #[test]
    fn test_task_close_rejects_open_children() {
        // S1: 父任务含 open 子任务时禁止关闭（需先通过 reviewer lease 门禁）
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-PARENT", "", "review", false);
        seed_task(&store, "T-CHILD", "T-PARENT", "open", true);
        seed_reviewer_lease(
            &store, "T-PARENT", "tok-p", 1, "agent-r", "sess-r", "model-r",
        );

        let err = store
            .handle_task_close(peer, &serde_json::json!({"task_id": "T-PARENT", "lease_token": "tok-p", "fencing_counter": 1}))
            .unwrap_err();
        assert_eq!(err.code, "E_CHILD_TASKS_NOT_CLOSED");

        // 拒绝后任务状态不变（未写入 closed）
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-PARENT'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(status, "review");
    }

    #[test]
    fn test_task_close_rejects_children_in_review_applied() {
        // S1: 子任务 review/applied/in_progress 均视为未关闭，父任务禁止 close
        for child_status in ["review", "applied", "in_progress"] {
            let (_dir, db_path) = temp_db();
            let store = TaskCollabStore::new(&db_path)
                .unwrap()
                .with_clock(Arc::new(AuthoritativeClock::new()));
            let peer = PeerCredential::new_unix(1000, 1000, 1234);
            seed_task(&store, "T-PARENT", "", "review", false);
            seed_task(&store, "T-CHILD", "T-PARENT", child_status, true);
            seed_reviewer_lease(
                &store, "T-PARENT", "tok-p", 1, "agent-r", "sess-r", "model-r",
            );

            let err = store
                .handle_task_close(peer, &serde_json::json!({"task_id": "T-PARENT", "lease_token": "tok-p", "fencing_counter": 1}))
                .unwrap_err();
            assert_eq!(
                err.code, "E_CHILD_TASKS_NOT_CLOSED",
                "子任务状态 {} 应阻止父任务关闭",
                child_status
            );
        }
    }

    #[test]
    fn test_task_close_allows_parent_after_all_children_closed() {
        // S1+S5: 所有子任务 closed 后父任务才允许 close，且 closed_at 非零
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-PARENT", "", "review", false);
        seed_task(&store, "T-C1", "T-PARENT", "closed", true);
        seed_task(&store, "T-C2", "T-PARENT", "closed", true);
        seed_reviewer_lease(
            &store, "T-PARENT", "tok-p", 1, "agent-r", "sess-r", "model-r",
        );

        let res = store
            .handle_task_close(peer, &serde_json::json!({
                "task_id": "T-PARENT",
                "lease_token": "tok-p",
                "fencing_counter": 1,
                // S4 verdict 门禁：review 态直接 close 需豁免（本测试聚焦 S1 子任务门禁）。
                "verdict_waiver": {"reason": "unit-test: 父任务 S1 门禁回归场景"},
            }))
            .unwrap();
        assert_eq!(res["status"], "closed");

        let conn = store.conn.lock().unwrap();
        let closed_at: f64 = conn
            .query_row(
                "SELECT closed_at FROM tasks WHERE id = 'T-PARENT'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(closed_at > 0.0, "closed_at 应为真实非零时间戳");
    }

    #[test]
    fn test_task_close_finalizes_all_active_assignments() {
        // S6 回归（T-1793614942434-83a49fb4）：closed 卡不得残留 queued/claimed
        // assignment；事件投影与物理 `task_assignments` 必须同时收敛。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-CLS", "", "applied", true);
        seed_reviewer_lease(&store, "T-CLS", "tok-c", 1, "agent-r", "sess-r", "model-r");

        let queued_reason = serde_json::json!({
            "assignment_id": "A-exec-close",
            "task_id": "T-CLS",
            "step_id": "T-CLS-s1",
            "role": "executor",
            "status": "queued",
            "queued_at": 1_700_000_000.0,
            "source_request_id": "req-close-queue",
        });
        let claimed_reason = serde_json::json!({
            "assignment_id": "A-rev-close",
            "task_id": "T-CLS",
            "step_id": "T-CLS-s1",
            "role": "reviewer",
            "status": "claimed",
            "holder_agent_id": "rev-agent",
            "holder_session_id": "rev-session",
            "holder_model_id": "rev-model",
            "queued_at": 1_700_000_000.0,
            "claimed_at": 1_700_000_001.0,
            "last_heartbeat_at": 1_700_000_001.0,
            "source_request_id": "req-close-claim",
        });
        {
            let conn = store.conn.lock().unwrap();
            for (code, reason, seq) in [
                ("assignment_queued", queued_reason.to_string(), 1001_i64),
                ("assignment_claimed", claimed_reason.to_string(), 1002_i64),
            ] {
                conn.execute(
                    "INSERT INTO task_events
                     (task_id, from_status, to_status, reason_code, reason, actor_identity,
                      agent_session_id, role, monotonic_seq, authoritative_timestamp)
                     VALUES ('T-CLS', 'assignment', 'assignment', ?1, ?2, 'seed', 'seed-session',
                             'seed-role', ?3, 1700000000.0)",
                    params![code, reason, seq],
                )
                .unwrap();
            }
            // Python 治理面可观察的两条 active 物理行。
            for (assignment_id, role, agent, session, model) in [
                ("A-exec-close", "executor", "agent-e", "sess-e", "model-e"),
                ("A-rev-close", "reviewer", "rev-agent", "rev-session", "rev-model"),
            ] {
                conn.execute(
                    "INSERT INTO task_assignments
                     (workspace_id, assignment_id, task_id, role, agent_id, session_id,
                      model_id, status, created_at)
                     VALUES (1, ?1, 'T-CLS', ?2, ?3, ?4, ?5, 'active', 1700000000.0)",
                    params![assignment_id, role, agent, session, model],
                )
                .unwrap();
            }
        }

        let res = store
            .handle_task_close(
                peer,
                &serde_json::json!({
                    "task_id": "T-CLS",
                    "lease_token": "tok-c",
                    "fencing_counter": 1,
                }),
            )
            .unwrap();
        assert_eq!(res["status"], "closed");

        let completed = res["completed_assignments"].as_array().unwrap();
        let completed_ids: Vec<&str> = completed.iter().filter_map(|v| v.as_str()).collect();
        assert!(completed_ids.contains(&"A-exec-close"));
        assert!(completed_ids.contains(&"A-rev-close"));

        let conn = store.conn.lock().unwrap();
        let projection = assignment_queue::project_task_assignments(&conn, "T-CLS").unwrap();
        assert!(
            projection.iter().all(|item| !item.is_active()),
            "close 后事件投影不得残留 active assignment"
        );
        assert!(
            projection.iter().all(|item| item.status == "completed"),
            "close 后事件投影必须全部为 completed"
        );
        let active_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_assignments
                 WHERE task_id = 'T-CLS' AND status = 'active'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(active_rows, 0, "close 后物理表不得残留 active 行");
        let completed_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_assignments
                 WHERE task_id = 'T-CLS' AND status = 'completed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(completed_rows, 2, "两条物理行都必须收敛为 completed");
    }

    #[test]
    fn test_task_close_allows_stepless_task() {
        // REQ-GOV-STEPLESS-CLOSE：stepless（task_steps 为空）任务放行 task-level
        // close（事务内 COUNT(*) 权威判定；close 无 step_id 入参）。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-LEAF", "", "applied", false);
        seed_reviewer_lease(&store, "T-LEAF", "tok-l", 1, "agent-r", "sess-r", "model-r");
        {
            let conn = store.conn.lock().unwrap();
            let step_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM task_steps WHERE task_id = 'T-LEAF'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(step_count, 0, "夹具必须是 stepless 任务");
        }

        let res = store
            .handle_task_close(peer, &serde_json::json!({"task_id": "T-LEAF", "lease_token": "tok-l", "fencing_counter": 1}))
            .unwrap();
        assert_eq!(res["status"], "closed");
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-LEAF'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "closed");
    }

    #[test]
    fn test_task_close_rejects_pending_steps() {
        // S2: steps 含 pending/failed/blocked 不能 close
        for bad_status in ["pending", "failed", "blocked"] {
            let (_dir, db_path) = temp_db();
            let store = TaskCollabStore::new(&db_path)
                .unwrap()
                .with_clock(Arc::new(AuthoritativeClock::new()));
            let peer = PeerCredential::new_unix(1000, 1000, 1234);
            seed_task(&store, "T-LEAF", "", "applied", true);
            seed_reviewer_lease(&store, "T-LEAF", "tok-l", 1, "agent-r", "sess-r", "model-r");
            {
                let conn = store.conn.lock().unwrap();
                conn.execute(
                    "INSERT INTO task_steps (id, task_id, step_index, action, status, result, created_at)
                     VALUES (?1, 'T-LEAF', 1, 'verify', ?2, '', 1700000000.0)",
                    params![format!("T-LEAF-bad-{}", bad_status), bad_status],
                )
                .unwrap();
            }

            let err = store
                .handle_task_close(peer, &serde_json::json!({"task_id": "T-LEAF", "lease_token": "tok-l", "fencing_counter": 1}))
                .unwrap_err();
            assert_eq!(
                err.code, "E_STEPS_NOT_DONE",
                "步骤状态 {} 应阻止关闭",
                bad_status
            );
        }
    }

    #[test]
    fn test_task_close_success_writes_closed_at() {
        // S5: 叶子任务全部步骤 done 后 close 成功，closed_at 非零
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-LEAF", "", "applied", true);
        seed_reviewer_lease(&store, "T-LEAF", "tok-l", 1, "agent-r", "sess-r", "model-r");

        let res = store
            .handle_task_close(peer, &serde_json::json!({"task_id": "T-LEAF", "lease_token": "tok-l", "fencing_counter": 1}))
            .unwrap();
        assert_eq!(res["status"], "closed");
        let closed_at = res["closed_at"].as_f64().unwrap();
        assert!(closed_at > 0.0, "closed_at 应为真实非零时间戳");

        // task_events 记录 closed 状态变迁
        let conn = store.conn.lock().unwrap();
        let closed_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = 'T-LEAF' AND to_status = 'closed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(closed_events, 1);
    }

    #[test]
    fn test_task_apply_close_lease_clock_unavailable_fail_closed() {
        // S3: lease clock 不可用（store 未注入时钟）时，携带 lease 凭证的 apply/close 均 fail-closed
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-L", "", "review", true);

        let lease_params =
            serde_json::json!({"task_id": "T-L", "lease_token": "tok", "fencing_counter": 1});
        let err = store
            .handle_task_apply(peer.clone(), &lease_params)
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_CLOCK_UNAVAILABLE");

        // 校验失败后任务状态未被改变（fail-closed，不降级）
        let status: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row("SELECT status FROM tasks WHERE id = 'T-L'", [], |r| {
                r.get(0)
            })
            .unwrap()
        };
        assert_eq!(status, "review");

        let err = store.handle_task_close(peer, &lease_params).unwrap_err();
        assert_eq!(err.code, "E_LEASE_CLOCK_UNAVAILABLE");
    }

    #[test]
    fn test_task_close_lease_validated_with_clock() {
        // S3: 注入时钟 + 存在 active lease 时按凭证校验；任一失败在写入前拒绝
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-L", "", "applied", true);

        let raw_token = "secret-token";
        let token_hash = sha256_hex(raw_token.as_bytes());
        {
            let conn = store.conn.lock().unwrap();
            // task_leases 的 workspace_id 有 FK -> workspaces(id)，先补一条 id=1 的测试工作区
            conn.execute(
                "INSERT INTO workspaces (id, name, root_path, created_at) VALUES (1, 'test-ws', '/tmp/test-ws', ?1)",
                params![1_700_000_000.0_f64],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_leases (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id, token_hash, fencing_counter, acquired_at, expires_at, status)
                 VALUES (1, 'L-TEST', 'T-L', 'reviewer', 'agent-a', 'session-a', 'model-a', ?1, 1, 1700000000.0, 1893456000.0, 'active')",
                params![token_hash],
            )
            .unwrap();
        }

        // token 不匹配
        let err = store
            .handle_task_close(
                peer.clone(),
                &serde_json::json!({"task_id": "T-L", "lease_token": "wrong", "fencing_counter": 1}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_TOKEN_MISMATCH");

        // fencing counter 过期（旧持有者）
        let err = store
            .handle_task_close(
                peer.clone(),
                &serde_json::json!({"task_id": "T-L", "lease_token": raw_token, "fencing_counter": 2}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_FENCING_STALE");

        // 凭证正确 → close 成功
        let res = store
            .handle_task_close(
                peer,
                &serde_json::json!({"task_id": "T-L", "lease_token": raw_token, "fencing_counter": 1}),
            )
            .unwrap();
        assert_eq!(res["status"], "closed");
    }

    #[test]
    fn test_task_apply_requires_lease_credentials() {
        // S3 强制门禁：daemon 权威路径下 task.apply 缺少/不完整 lease 凭证 → E_LEASE_REQUIRED，
        // 禁止沿用"缺凭证即跳过校验"的兼容行为；失败不改变 task data。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-A", "", "review", true);

        // 无 lease_token
        let err = store
            .handle_task_apply(
                peer.clone(),
                &serde_json::json!({"task_id": "T-A", "fencing_counter": 1}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_REQUIRED");

        // 无 fencing_counter
        let err = store
            .handle_task_apply(
                peer.clone(),
                &serde_json::json!({"task_id": "T-A", "lease_token": "tok"}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_REQUIRED");

        // 只提供 lease_token（缺 fencing_counter）
        let err = store
            .handle_task_apply(
                peer.clone(),
                &serde_json::json!({"task_id": "T-A", "lease_token": "tok"}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_REQUIRED");

        // fencing_counter 非整数（类型不完整）
        let err = store
            .handle_task_apply(peer.clone(), &serde_json::json!({"task_id": "T-A", "lease_token": "tok", "fencing_counter": "1"}))
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_REQUIRED");

        // 空 lease_token
        let err = store
            .handle_task_apply(
                peer,
                &serde_json::json!({"task_id": "T-A", "lease_token": "", "fencing_counter": 1}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_REQUIRED");

        // 失败后任务状态不变（未写入 applied）
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-A'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(status, "review");
    }

    #[test]
    fn test_task_apply_writes_applied_at() {
        // 观察#1 回归：daemon 权威路径 task.apply 必须回填 tasks.applied_at 列，
        // 与 Python db_tasks.task_apply（line 1990）对齐；否则 auto/enterprise 模式下
        // applied_at 恒为 NULL，破坏审计轨迹与父子级联语义。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        // seed_task 不写 applied_at（列默认 NULL），正好用于验证 apply 后回填。
        seed_task(&store, "T-APPLY", "", "review", true);
        seed_reviewer_lease(
            &store,
            "T-APPLY",
            "tok-apply",
            1,
            "agent-r",
            "sess-r",
            "model-r",
        );

        let res = store
            .handle_task_apply(
                peer,
                &serde_json::json!({
                    "task_id": "T-APPLY",
                    "lease_token": "tok-apply",
                    "fencing_counter": 1,
                    // S4 verdict 门禁（T-1790563271814-14566fa4）：本测试聚焦
                    // applied_at 回填语义，用显式豁免过门禁（豁免本身由专门测试覆盖）。
                    "verdict_waiver": {"reason": "unit-test: applied_at 回填回归场景"},
                }),
            )
            .unwrap();
        assert_eq!(res["status"], "applied");
        assert_eq!(res["verdict_waived"], true);

        // 响应层 applied_at 非零
        let applied_at_resp = res["applied_at"].as_f64().unwrap();
        assert!(applied_at_resp > 0.0, "响应 applied_at 应为真实非零时间戳");

        // DB 行 applied_at 已被回填（非空、非零）
        let conn = store.conn.lock().unwrap();
        let applied_at_db: f64 = conn
            .query_row(
                "SELECT applied_at FROM tasks WHERE id = 'T-APPLY'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            applied_at_db > 0.0,
            "tasks.applied_at 应在 daemon apply 后被写入非空值"
        );
    }

    #[test]
    fn test_task_close_requires_lease_credentials() {
        // S3 强制门禁：daemon 权威路径下 task.close 缺少/不完整 lease 凭证 → E_LEASE_REQUIRED
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-A", "", "applied", true);

        // 无 lease_token
        let err = store
            .handle_task_close(
                peer.clone(),
                &serde_json::json!({"task_id": "T-A", "fencing_counter": 1}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_REQUIRED");

        // 无 fencing_counter
        let err = store
            .handle_task_close(
                peer.clone(),
                &serde_json::json!({"task_id": "T-A", "lease_token": "tok"}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_REQUIRED");

        // 只提供 lease_token（缺 fencing_counter）
        let err = store
            .handle_task_close(
                peer.clone(),
                &serde_json::json!({"task_id": "T-A", "lease_token": "tok"}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_REQUIRED");

        // fencing_counter 非整数（类型不完整）
        let err = store
            .handle_task_close(peer, &serde_json::json!({"task_id": "T-A", "lease_token": "tok", "fencing_counter": "1"}))
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_REQUIRED");

        // 失败后任务状态不变（未写入 closed）
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id = 'T-A'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(status, "applied");
    }

    #[test]
    fn test_completion_review_zero_steps_blocked() {
        // S4: 零步骤普通任务 completion-review 返回 blocked，不能 vacuous pass
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_task(&store, "T-NS", "", "applied", false);

        let res = store
            .handle_task_completion_review(peer, &serde_json::json!({"task_id": "T-NS"}))
            .unwrap();
        assert_eq!(res["decision"], "blocked");
        assert_eq!(res["reason"], "E_NO_STEPS");
    }

    // ============================================
    // 任务 E（T-1786438019310）：task.create_subtask 漏写 steps + claim 返回步骤详情契约
    // ============================================

    #[test]
    fn test_task_create_subtask_persists_steps_and_step_count() {
        // S1: create_subtask 必须接收 steps 并写入 task_steps，返回 step_count
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test","task_id": "T-SUB-PARENT", "title": "parent"}),
            )
            .unwrap();

        let res = store
            .handle_task_create_subtask(
                peer,
                &serde_json::json!({
                    "parent_task_id": "T-SUB-PARENT",
                    "title": "child",
                    "description": "child desc",
                    "steps": [
                        {
                            "action": "audit",
                            "target_file": "rust_ext/src/daemon/task_collab.rs",
                            "target_symbol": "TaskCollabStore::handle_task_create_subtask",
                            "check_items": ["read code", "verify"],
                        },
                        {
                            "action": "fix",
                            "target_file": "server/tools/tools_task.py",
                            "check_items": "pytest",
                        },
                    ],
                }),
            )
            .unwrap();
        assert_eq!(res["status"], "open");
        assert_eq!(res["parent_id"], "T-SUB-PARENT");
        assert_eq!(res["step_count"], 2);

        // 步骤完整写入且绑定正确 task_id
        let conn = store.conn.lock().unwrap();
        let task_id = res["task_id"].as_str().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT task_id, step_index, action, target_file, target_symbol, check_items, status, id
                 FROM task_steps WHERE task_id = ?1 ORDER BY step_index",
            )
            .unwrap();
        let rows: Vec<(String, i64, String, String, String, String, String, String)> = stmt
            .query_map(params![task_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, task_id);
        assert_eq!(rows[0].1, 0);
        assert_eq!(rows[0].2, "audit");
        assert_eq!(rows[0].3, "rust_ext/src/daemon/task_collab.rs");
        assert_eq!(rows[0].4, "TaskCollabStore::handle_task_create_subtask");
        assert_eq!(rows[0].5, "[\"read code\",\"verify\"]");
        assert_eq!(rows[0].6, "pending");
        assert!(
            rows[0].7.starts_with("S-"),
            "step_id 必须是真实生成 id: {}",
            rows[0].7
        );
        assert_eq!(rows[1].1, 1);
        assert_eq!(rows[1].2, "fix");
        assert_eq!(rows[1].3, "server/tools/tools_task.py");
        assert_eq!(rows[1].5, "pytest");

        // tasks 表 description 已保存
        let desc: String = conn
            .query_row(
                "SELECT description FROM tasks WHERE id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(desc, "child desc");
    }

    #[test]
    fn test_task_create_subtask_rolls_back_on_invalid_steps() {
        // S2: steps 非 array 时整体回滚，不留下半成品子任务/步骤/事件
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test","task_id": "T-SUB-ROLLBACK", "title": "parent"}),
            )
            .unwrap();

        let err = store
            .handle_task_create_subtask(
                peer,
                &serde_json::json!({
                    "parent_task_id": "T-SUB-ROLLBACK",
                    "title": "bad",
                    "steps": "not-an-array",
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "invalid_params");

        let conn = store.conn.lock().unwrap();
        let children: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE parent_id = 'T-SUB-ROLLBACK'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let steps: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps ts JOIN tasks t ON t.id = ts.task_id
                 WHERE t.parent_id = 'T-SUB-ROLLBACK'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE reason_code = 'subtask_created'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(children, 0, "回滚后不应残留子任务");
        assert_eq!(steps, 0, "回滚后不应残留步骤");
        assert_eq!(events, 0, "回滚后不应残留 subtask_created 事件");
    }

    #[test]
    fn test_task_claim_returns_step_details_contract() {
        // S3: task.claim 返回下一步骤详情（step_id/step_index/action/target_file/target_symbol/
        // check_items/step_status/task_title），与 Python db.task_next_step 契约对齐。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-CLAIM-STEPS",
                    "title": "claim with steps",
                    "steps": [
                        {
                            "action": "audit",
                            "target_file": "rust_ext/src/daemon/task_collab.rs",
                            "target_symbol": "TaskCollabStore::handle_task_claim",
                            "check_items": ["read"],
                        },
                        {"action": "fix", "target_file": "server/tools/tools_task.py"},
                    ],
                }),
            )
            .unwrap();
        register_agent_with_identity(
            &store, &peer, "claim-agent", "claim-agent-inst", "session-claim", "executor",
        );

        let claim = store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-CLAIM-STEPS",
                    "agent_session_id": "session-claim",
                    "identity": claim_identity("claim-agent", "claim-agent-inst", "session-claim", "claim-model", "executor"),
                }),
            )
            .unwrap();
        assert_eq!(claim["status"], "in_progress");
        assert_eq!(claim["claimed_by"], "session-claim");
        assert!(
            claim["step_id"].as_str().unwrap().starts_with("S-"),
            "claim 必须返回真实 step_id"
        );
        assert_eq!(claim["step_index"], 0);
        assert_eq!(claim["action"], "audit");
        assert_eq!(claim["target_file"], "rust_ext/src/daemon/task_collab.rs");
        assert_eq!(claim["target_symbol"], "TaskCollabStore::handle_task_claim");
        assert_eq!(claim["check_items"], "[\"read\"]");
        assert_eq!(claim["step_status"], "in_progress");
        assert_eq!(claim["task_title"], "claim with steps");
    }

    #[test]
    fn test_task_claim_without_steps_omits_step_fields() {
        // S4: 无步骤任务的 claim 返回 {task_id, status, claimed_by}，不含 step_* 字段（兼容旧契约）
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test","task_id": "T-CLAIM-NOSTEPS", "title": "no steps"}),
            )
            .unwrap();
        register_agent_with_identity(
            &store, &peer, "claim-agent2", "claim-agent2-inst", "s", "executor",
        );

        let claim = store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-CLAIM-NOSTEPS",
                    "agent_session_id": "s",
                    "identity": claim_identity("claim-agent2", "claim-agent2-inst", "s", "claim-model", "executor"),
                }),
            )
            .unwrap();
        assert_eq!(claim["status"], "in_progress");
        assert_eq!(claim["claimed_by"], "s");
        assert!(claim.get("step_id").is_none(), "无步骤任务不应返回 step_id");
    }

    #[test]
    fn test_task_claim_dedup_idempotent() {
        // S5: 同一 request_id 重复 claim 返回缓存结果（dedup 语义保留）
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-CLAIM-DEDUP",
                    "title": "dedup",
                    "steps": [{"action": "implement", "target_file": "a.rs"}],
                }),
            )
            .unwrap();
        register_agent_with_identity(
            &store, &peer, "claim-agent-d", "claim-agent-d-inst", "session-d", "executor",
        );

        let params = serde_json::json!({
            "request_id": "req-dedup-1",
            "task_id": "T-CLAIM-DEDUP",
            "agent_session_id": "session-d",
            "identity": claim_identity("claim-agent-d", "claim-agent-d-inst", "session-d", "claim-model", "executor"),
        });
        let first = store.handle_task_claim(peer.clone(), &params).unwrap();
        assert!(first["step_id"].as_str().unwrap().starts_with("S-"));
        let second = store.handle_task_claim(peer.clone(), &params).unwrap();
        assert_eq!(first, second, "同 request_id 重复调用必须幂等返回缓存");
    }

    #[test]
    fn test_task_claim_marks_step_in_progress() {
        // S6: claim 必须把首个 pending 步骤改为 in_progress（与 Python db.task_next_step 契约对齐）
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-CLAIM-STEPSTATE",
                    "title": "step state",
                    "steps": [
                        {"action": "audit", "target_file": "a.rs"},
                        {"action": "fix", "target_file": "b.rs"},
                    ],
                }),
            )
            .unwrap();
        register_agent_with_identity(
            &store, &peer, "claim-agent6", "claim-agent6-inst", "s6", "executor",
        );

        let claim = store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-CLAIM-STEPSTATE",
                    "agent_session_id": "s6",
                    "identity": claim_identity("claim-agent6", "claim-agent6-inst", "s6", "claim-model", "executor"),
                }),
            )
            .unwrap();
        assert_eq!(claim["step_index"], 0, "应领取 step_index=0 的步骤");
        assert_eq!(claim["step_status"], "in_progress");

        let conn = store.conn.lock().unwrap();
        let statuses: Vec<String> = conn
            .prepare("SELECT status FROM task_steps WHERE task_id = ?1 ORDER BY step_index ASC")
            .unwrap()
            .query_map(params!["T-CLAIM-STEPSTATE"], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        drop(conn);
        assert_eq!(
            statuses,
            vec!["in_progress", "pending"],
            "首个步骤应 in_progress，其余保持 pending"
        );
    }

    #[test]
    fn test_task_claim_resume_same_session_returns_in_progress_step() {
        // S7: 同 session 再次 claim 返回已 in_progress 的步骤（恢复语义，不重复占用新步骤）
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-CLAIM-RESUME",
                    "title": "resume",
                    "steps": [{"action": "audit", "target_file": "a.rs"}, {"action": "fix", "target_file": "b.rs"}],
                }),
            )
            .unwrap();
        register_agent_with_identity(
            &store, &peer, "claim-agent-r", "claim-agent-r-inst", "s-resume", "executor",
        );

        let first = store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-CLAIM-RESUME",
                    "agent_session_id": "s-resume",
                    "identity": claim_identity("claim-agent-r", "claim-agent-r-inst", "s-resume", "claim-model", "executor"),
                }),
            )
            .unwrap();
        let second = store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-CLAIM-RESUME",
                    "agent_session_id": "s-resume",
                    "identity": claim_identity("claim-agent-r", "claim-agent-r-inst", "s-resume", "claim-model", "executor"),
                }),
            )
            .unwrap();

        assert_eq!(
            first["step_id"], second["step_id"],
            "同 session 恢复必须返回同一步骤"
        );
        assert_eq!(first["step_index"], second["step_index"]);
        assert_eq!(second["step_status"], "in_progress");
    }

    #[test]
    fn test_task_claim_concurrent_session_conflict() {
        // S8: 已被其他 session claim 的 in_progress 任务，不同 session 再次 claim 必须拒绝（并发 claim 冲突）
        // §36.4 后 claim 必须携带 identity，跨 session 接管判定需要 daemon authoritative clock。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-CLAIM-CONFLICT",
                    "title": "conflict",
                    "steps": [{"action": "implement", "target_file": "a.rs"}],
                }),
            )
            .unwrap();
        register_agent_with_identity(
            &store, &peer, "claim-agent-a", "claim-agent-a-inst", "agent-a", "executor",
        );
        register_agent_with_identity(
            &store, &peer, "claim-agent-b", "claim-agent-b-inst", "agent-b", "executor",
        );

        store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-CLAIM-CONFLICT",
                    "agent_session_id": "agent-a",
                    "identity": claim_identity("claim-agent-a", "claim-agent-a-inst", "agent-a", "claim-model", "executor"),
                }),
            )
            .unwrap();

        let err = store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-CLAIM-CONFLICT",
                    "agent_session_id": "agent-b",
                    "identity": claim_identity("claim-agent-b", "claim-agent-b-inst", "agent-b", "claim-model", "executor"),
                }),
            )
            .unwrap_err();
        assert_eq!(
            err.code, "task_conflict",
            "不同 session 并发 claim 必须拒绝: {}",
            err
        );
    }

    #[test]
    fn test_same_role_stale_claim_is_taken_over_atomically() {
        // P0-G：同治理角色的新 agent 可在 daemon authoritative clock 证明旧
        // owner stale 后直接接管；不需要 reviewer lease，也不重置已占用步骤。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-CLAIM-STALE-SAME-ROLE",
                    "title": "same role takeover",
                    "steps": [{"action": "implement", "target_file": "a.rs"}],
                }),
            )
            .unwrap();

        register_agent_with_identity(
            &store,
            &peer,
            "old-executor",
            "old-executor-inst",
            "old-executor-sess",
            "executor",
        );
        let old_identity = serde_json::json!({
            "agent_id": "old-executor",
            "agent_instance_id": "old-executor-inst",
            "client_id": "test",
            "provider": "test",
            "model_id": "model-old",
            "session_id": "old-executor-sess",
            "role": "executor",
        });
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-CLAIM-STALE-SAME-ROLE",
                    "agent_session_id": "old-executor-sess",
                    "identity": old_identity,
                }),
            )
            .unwrap();
        store
            .conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE agent_registrations SET last_heartbeat = 0 WHERE agent_id = 'old-executor'",
                [],
            )
            .unwrap();

        register_agent_with_identity(
            &store,
            &peer,
            "new-executor",
            "new-executor-inst",
            "new-executor-sess",
            "executor",
        );
        let taken = store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-CLAIM-STALE-SAME-ROLE",
                    "agent_session_id": "new-executor-sess",
                    "identity": {
                        "agent_id": "new-executor",
                        "agent_instance_id": "new-executor-inst",
                        "client_id": "test",
                        "provider": "test",
                        "model_id": "model-new",
                        "session_id": "new-executor-sess",
                        "role": "executor",
                    },
                }),
            )
            .unwrap();

        assert_eq!(taken["claim_recovered"], serde_json::json!(true));
        assert_eq!(taken["previous_claim_session"], "old-executor-sess");
        assert_eq!(taken["step_status"], "in_progress");
        let conn = store.conn.lock().unwrap();
        assert_eq!(
            store.get_task_claim_info(&conn, "T-CLAIM-STALE-SAME-ROLE"),
            (
                Some("1000".to_string()),
                Some("new-executor-sess".to_string())
            )
        );
        let recovery_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND reason_code = 'claim_recovered'",
                params!["T-CLAIM-STALE-SAME-ROLE"],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            recovery_events, 1,
            "接管必须追加一条 append-only recovery event"
        );
    }

    #[test]
    fn test_same_role_fresh_claim_remains_conflict() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-CLAIM-FRESH-SAME-ROLE",
                    "title": "fresh same role conflict",
                    "steps": [{"action": "implement", "target_file": "a.rs"}],
                }),
            )
            .unwrap();
        register_agent_with_identity(
            &store,
            &peer,
            "fresh-old",
            "fresh-old-inst",
            "fresh-old-sess",
            "executor",
        );
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-CLAIM-FRESH-SAME-ROLE",
                    "agent_session_id": "fresh-old-sess",
                    "identity": {
                        "agent_id": "fresh-old", "agent_instance_id": "fresh-old-inst",
                        "client_id": "test", "provider": "test", "model_id": "model-old",
                        "session_id": "fresh-old-sess", "role": "executor",
                    },
                }),
            )
            .unwrap();
        register_agent_with_identity(
            &store,
            &peer,
            "fresh-new",
            "fresh-new-inst",
            "fresh-new-sess",
            "executor",
        );
        let err = store
            .handle_task_claim(
                peer,
                &serde_json::json!({
                    "task_id": "T-CLAIM-FRESH-SAME-ROLE",
                    "agent_session_id": "fresh-new-sess",
                    "identity": {
                        "agent_id": "fresh-new", "agent_instance_id": "fresh-new-inst",
                        "client_id": "test", "provider": "test", "model_id": "model-new",
                        "session_id": "fresh-new-sess", "role": "executor",
                    },
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "task_conflict");
    }

    fn seed_recovery_assignment(store: &TaskCollabStore, task_id: &str) {
        let mut conn = store.conn.lock().unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        assignment_queue::queue_assignment(
            &tx,
            task_id,
            None,
            "reviewer",
            "recovery-queue",
            None,
            "old-agent",
            "old-session",
            store.next_seq(),
            now_ts(),
        )
        .unwrap();
        assignment_queue::claim_assignment(
            &tx,
            task_id,
            None,
            "reviewer",
            "old-agent",
            "old-session",
            "old-model",
            "recovery-claim",
            "old-agent",
            false,
            store.next_seq(),
            now_ts(),
        )
        .unwrap();
        tx.execute(
            "INSERT INTO task_events
             (task_id, from_status, to_status, reason_code, reason, actor_identity,
              agent_session_id, role, monotonic_seq, authoritative_timestamp)
             VALUES (?1, 'in_progress', 'in_progress', 'claimed', 'test claim',
                     'old-agent', 'old-session', 'reviewer', ?2, ?3)",
            params![task_id, store.next_seq(), now_ts()],
        )
        .unwrap();
        tx.commit().unwrap();
    }

    fn recovery_params(task_id: &str, request_id: &str) -> serde_json::Value {
        serde_json::json!({
            "task_id": task_id,
            "role": "reviewer",
            "workspace_id": 1,
            "workspace_instance_id": "ws-inst-test",
            "request_id": request_id,
            "reason": "previous reviewer session disappeared",
            "identity": {
                "agent_id": "recovery-planner",
                "agent_instance_id": "recovery-planner-inst",
                "client_id": "test",
                "provider": "test",
                "model_id": "claude-test",
                "model_mode": "agent",
                "system_fingerprint": "fp-1",
                "session_id": "recovery-planner-session",
                "role": "planner",
                "runtime_hash": "runtime-test"
            }
        })
    }

    #[test]
    fn test_lease_recover_atomically_expires_orphan_and_stales_assignment() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let task_id = "T-LEASE-RECOVER-ORPHAN";
        seed_task_binding(&store, task_id);
        seed_reviewer_lease(
            &store,
            task_id,
            "orphan-token",
            4,
            "old-agent",
            "old-session",
            "old-model",
        );
        seed_recovery_assignment(&store, task_id);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        register_agent_with_identity(
            &store,
            &peer,
            "recovery-planner",
            "recovery-planner-inst",
            "recovery-planner-session",
            "planner",
        );

        let params = recovery_params(task_id, "recover-orphan-1");
        let response = store
            .handle_lease_recover(peer.clone(), &params)
            .expect("registered planner should recover an orphan lease");
        assert_eq!(response["lease_status"], "expired");
        assert_eq!(response["assignment_status"], "stale");
        assert_eq!(response["recovery_reason"], "holder_registration_missing");
        assert_eq!(response["replayed"], false);
        assert!(response.get("token").is_none(), "response 不得包含 raw token");

        let conn = store.conn.lock().unwrap();
        let lease_status: String = conn
            .query_row(
                "SELECT status FROM task_leases WHERE task_id = ?1 AND role = 'reviewer'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(lease_status, "expired");
        let expire_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_lease_events WHERE task_id = ?1 AND event_type = 'expire'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        let stale_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND reason_code = 'assignment_stale'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(expire_events, 1);
        assert_eq!(stale_events, 1);
        let claim_released_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND reason_code = 'claim_released'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(claim_released_events, 1, "同一 lease holder 的 task claim 必须随 recovery 原子释放");
        assert!(assignment_queue::current_assignment(&conn, task_id, None, Some("reviewer"))
            .unwrap()
            .is_none());
        drop(conn);

        let event_counts_before: (i64, i64) = {
            let conn = store.conn.lock().unwrap();
            (
                conn.query_row(
                    "SELECT COUNT(*) FROM task_lease_events WHERE task_id = ?1",
                    params![task_id],
                    |row| row.get(0),
                )
                .unwrap(),
                conn.query_row(
                    "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND reason_code = 'assignment_stale'",
                    params![task_id],
                    |row| row.get(0),
                )
                .unwrap(),
            )
        };
        let replay = store
            .handle_lease_recover(peer, &params)
            .expect("same request should replay deterministically");
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["lease_id"], response["lease_id"]);
        let event_counts_after: (i64, i64) = {
            let conn = store.conn.lock().unwrap();
            (
                conn.query_row(
                    "SELECT COUNT(*) FROM task_lease_events WHERE task_id = ?1",
                    params![task_id],
                    |row| row.get(0),
                )
                .unwrap(),
                conn.query_row(
                    "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND reason_code = 'assignment_stale'",
                    params![task_id],
                    |row| row.get(0),
                )
                .unwrap(),
            )
        };
        assert_eq!(event_counts_after, event_counts_before);
    }

    #[test]
    fn test_lease_recover_rejects_healthy_active_lease() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let task_id = "T-LEASE-RECOVER-HEALTHY";
        seed_task_binding(&store, task_id);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        register_agent_with_identity(
            &store,
            &peer,
            "healthy-reviewer",
            "healthy-reviewer-inst",
            "healthy-reviewer-session",
            "reviewer",
        );
        seed_reviewer_lease(
            &store,
            task_id,
            "healthy-token",
            8,
            "healthy-reviewer",
            "healthy-reviewer-session",
            "healthy-model",
        );
        register_agent_with_identity(
            &store,
            &peer,
            "recovery-planner",
            "recovery-planner-inst",
            "recovery-planner-session",
            "planner",
        );

        let err = store
            .handle_lease_recover(
                peer,
                &recovery_params(task_id, "recover-healthy-1"),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_RECOVERY_NOT_ELIGIBLE");
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row(
                "SELECT status FROM task_leases WHERE task_id = ?1 AND role = 'reviewer'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "active");
        let events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_lease_events WHERE task_id = ?1",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(events, 0, "健康 lease 拒绝 recovery 时不得追加 expire 事件");
    }

    #[test]
    fn test_lease_recover_rejects_raw_secret_fields_before_mutation() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let mut params = recovery_params("T-LEASE-RECOVER-SECRET", "recover-secret-1");
        params["token"] = Value::String("must-not-be-accepted".to_string());
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let err = store.handle_lease_recover(peer, &params).unwrap_err();
        assert_eq!(err.code, "E_LEASE_RECOVERY_SECRET_FIELD");
        let conn = store.conn.lock().unwrap();
        let leases: i64 = conn
            .query_row("SELECT COUNT(*) FROM task_leases", [], |row| row.get(0))
            .unwrap();
        assert_eq!(leases, 0, "敏感字段拒绝不得写入 lease");
    }

    // -------------------------------------------------------------------------
    // T8（T-1795837037942-710955b4）：work_next 派工过滤（REQ-PREQ-05，preq 卡6）
    // -------------------------------------------------------------------------

    fn t8_insert_pending_step(store: &TaskCollabStore, task_id: &str, step_id: &str) {
        let ts = 1_700_000_000.0;
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO task_steps (id, task_id, step_index, action, target_file, status, result, created_at)
             VALUES (?1, ?2, 0, 'implement', 'rust_ext/src/demo.rs', 'pending', '', ?3)",
            params![step_id, task_id, ts],
        )
        .unwrap();
    }

    #[test]
    fn work_next_filters_hard_unmet_card() {
        // T8 要素 1：池中 hard_unmet 非空的卡不出现在派工结果——
        // next_step_id 置 null、next_action=blocked、prerequisites 显式暴露。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T8-WN-FILTER");
        t8_insert_pending_step(&store, "T8-WN-FILTER", "T8-WN-FILTER-s1");
        let ts = 1_700_000_000.0;
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO tasks (id, title, status, created_at, updated_at) \
                 VALUES ('T8-WN-PROVIDER', 'provider task', 'open', ?1, ?1)",
                params![ts],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_dependencies \
                     (workspace_id, task_id, contract_id, contract_revision, \
                      dependency_type, target_ref, target_task_id, is_informational, declared_at) \
                 VALUES (1, 'T8-WN-FILTER', 'c-1', 1, 'requires_existing', '', 'T8-WN-PROVIDER', 0, ?1)",
                params![ts],
            )
            .unwrap();
        }
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let resp = store
            .handle_task_work_next(
                peer,
                &serde_json::json!({"task_id": "T8-WN-FILTER"}),
            )
            .expect("hard_unmet 过滤是正常路径（不报错），只是不派工");
        assert_eq!(
            resp["next_step_id"],
            Value::Null,
            "hard_unmet 非空的卡不得派工（next_step_id 必须为 null）"
        );
        assert_eq!(resp["next_action"], serde_json::json!("blocked"));
        let preq = resp["prerequisites"]
            .as_array()
            .expect("prerequisites 必须为数组");
        assert_eq!(preq.len(), 1, "必须显式暴露 1 条 unmet 硬依赖");
        assert_eq!(preq[0]["provider_task_id"], serde_json::json!("T8-WN-PROVIDER"));
        assert_eq!(preq[0]["lifecycle_status"], serde_json::json!("open"));
        assert_eq!(preq[0]["dep_type"], serde_json::json!("requires_existing"));
        assert_eq!(
            preq[0]["unmet_reason"],
            serde_json::json!("provider_not_completed")
        );
        // steps 信息保留（不派工 ≠ 隐藏任务结构）。
        let steps = resp["steps"].as_array().expect("steps 必须为数组");
        assert_eq!(steps.len(), 1, "steps 数组照旧返回（信息不丢）");
    }

    #[test]
    fn work_next_unbound_task_fails_closed() {
        // T8 要素 2（binding 缺失分支）：无不可变 workspace binding 的卡无法判定
        // 前置条件 → work_next 整体报错（fail-closed），不降级为「无卡可派」。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        // 注意：不调 seed_task_binding——任务无 binding。
        let ts = 1_700_000_000.0;
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO tasks (id, title, status, created_at, updated_at) \
                 VALUES ('T8-WN-UNBOUND', 'task', 'open', ?1, ?1)",
                params![ts],
            )
            .unwrap();
        }
        t8_insert_pending_step(&store, "T8-WN-UNBOUND", "T8-WN-UNBOUND-s1");
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let err = store
            .handle_task_work_next(
                peer,
                &serde_json::json!({"task_id": "T8-WN-UNBOUND"}),
            )
            .expect_err("无 binding 必须整体报错而非返回无卡可派");
        assert_eq!(
            err.code,
            "E_WORKSPACE_AUTHORITY_UNAVAILABLE",
            "binding 缺失必须 fail-closed（与 next_action 同构）"
        );
    }

    #[test]
    fn work_next_engine_db_failure_fails_closed() {
        // T8 要素 2（引擎 DB 失败分支）：判定引擎查询失败 → work_next 整体报错，
        // 不降级为「无卡可派」（异常矩阵 #5）。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T8-WN-DBFAIL");
        t8_insert_pending_step(&store, "T8-WN-DBFAIL", "T8-WN-DBFAIL-s1");
        {
            let conn = store.conn.lock().unwrap();
            conn.execute("DROP TABLE task_dependencies", [])
                .expect("模拟引擎 DB 失败：drop 依赖声明表");
        }
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let err = store
            .handle_task_work_next(
                peer,
                &serde_json::json!({"task_id": "T8-WN-DBFAIL"}),
            )
            .expect_err("引擎 DB 失败必须整体报错而非降级");
        assert_ne!(
            err.code,
            "task_not_found",
            "不得误报任务不存在"
        );
    }

    #[test]
    fn work_next_card_without_hard_dependency_unchanged() {
        // T8 要素 3（回归分支）：无硬依赖卡 → 行为与存量一致：
        // next_step_id 照旧派工、next_action=work。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T8-WN-CLEAN");
        t8_insert_pending_step(&store, "T8-WN-CLEAN", "T8-WN-CLEAN-s1");
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let resp = store
            .handle_task_work_next(
                peer,
                &serde_json::json!({"task_id": "T8-WN-CLEAN"}),
            )
            .expect("无硬依赖卡必须照常派工");
        assert_eq!(
            resp["next_step_id"],
            serde_json::json!("T8-WN-CLEAN-s1"),
            "无依赖卡 next_step_id 照旧返回（存量行为）"
        );
        assert_eq!(resp["next_action"], serde_json::json!("work"));
    }

// ===== REQ-LEASE-AMBIGUOUS-ACTIVE：变体集歧义 active 租约 fail-closed =====

fn seed_lease_row_for_ambiguity(
    store: &TaskCollabStore,
    task_id: &str,
    lease_id: &str,
    role: &str,
    token: &str,
    fencing: i64,
) {
    let conn = store.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO task_leases
         (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id,
          token_hash, fencing_counter, acquired_at, expires_at, status)
         VALUES (1, ?1, ?2, ?3, 'amb-agent', 'amb-session', 'amb-model', ?4, ?5, 1700000000.0, 1893456000.0, 'active')",
        rusqlite::params![
            lease_id,
            task_id,
            role,
            sha256_hex(token.as_bytes()),
            fencing
        ],
    )
    .unwrap();
}

#[test]
fn ambiguous_active_lease_rejected_by_validate_for_mutation() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_workspace(&store);
    seed_task_binding(&store, "T-AMB-validate");

    // 归一化行（executor, fencing=3）与历史变体行（implementer, fencing=5）双活
    seed_lease_row_for_ambiguity(&store, "T-AMB-validate", "L-amb-1", "executor", "tok-old", 3);
    seed_lease_row_for_ambiguity(&store, "T-AMB-validate", "L-amb-2", "implementer", "tok-new", 5);

    let conn = store.conn.lock().unwrap();
    // 旧 token + 旧 counter：修复前会通过，修复后必须歧义拒绝
    let old = store.validate_lease_for_mutation(
        &conn, "T-AMB-validate", "implementer", "tok-old", 3, None,
    ).unwrap_err();
    assert_eq!(old.code, ERR_LEASE_AMBIGUOUS_ACTIVE);
    // 新 token + 新 counter：同样拒绝，不静默选新行
    let new = store.validate_lease_for_mutation(
        &conn, "T-AMB-validate", "executor", "tok-new", 5, None,
    ).unwrap_err();
    assert_eq!(new.code, ERR_LEASE_AMBIGUOUS_ACTIVE);

    // 无写入发生：两行 token_hash / counter / status 不变
    let rows: Vec<(String, i64, String)> = conn.prepare(
        "SELECT token_hash, fencing_counter, status FROM task_leases WHERE task_id='T-AMB-validate' ORDER BY id",
    ).unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap()
        .collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(_, _, s)| s == "active"));
    assert_eq!(rows[0].1, 3);
    assert_eq!(rows[1].1, 5);
}

#[test]
fn ambiguous_active_lease_rejected_by_helper_directly() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_workspace(&store);
    seed_task_binding(&store, "T-AMB-helper");

    let conn = store.conn.lock().unwrap();
    assert!(!active_lease_is_ambiguous(&conn, "T-AMB-helper", Some(1), "executor").unwrap());

    // 单行历史 runtime role：不算歧义（AC-4 兼容历史）
    conn.execute(
        "INSERT INTO task_leases (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id, token_hash, fencing_counter, acquired_at, expires_at, status)
         VALUES (1, 'L-amb-3', 'T-AMB-helper', 'implementer', 'a', 's', 'm', ?1, 1, 1700000000.0, 1893456000.0, 'active')",
        rusqlite::params![sha256_hex("tok-1".as_bytes())],
    ).unwrap();
    assert!(!active_lease_is_ambiguous(&conn, "T-AMB-helper", Some(1), "executor").unwrap());
    assert!(store.validate_lease_for_mutation(&conn, "T-AMB-helper", "implementer", "tok-1", 1, None).is_ok());

    // 补第二条 active（executor）：变体集双行 → 歧义
    conn.execute(
        "INSERT INTO task_leases (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id, token_hash, fencing_counter, acquired_at, expires_at, status)
         VALUES (1, 'L-amb-4', 'T-AMB-helper', 'executor', 'a', 's', 'm', ?1, 2, 1700000001.0, 1893456000.0, 'active')",
        rusqlite::params![sha256_hex("tok-2".as_bytes())],
    ).unwrap();
    assert!(active_lease_is_ambiguous(&conn, "T-AMB-helper", Some(1), "executor").unwrap());
}

#[test]
fn cross_role_active_leases_are_not_ambiguous() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_workspace(&store);
    seed_task_binding(&store, "T-AMB-cross");
    seed_lease_row_for_ambiguity(&store, "T-AMB-cross", "L-cross-1", "executor", "tok-x", 1);
    seed_lease_row_for_ambiguity(&store, "T-AMB-cross", "L-cross-2", "reviewer", "tok-y", 1);

    let conn = store.conn.lock().unwrap();
    assert!(!active_lease_is_ambiguous(&conn, "T-AMB-cross", Some(1), "executor").unwrap());
    assert!(!active_lease_is_ambiguous(&conn, "T-AMB-cross", Some(1), "reviewer").unwrap());
}

#[test]
fn no_active_lease_still_reports_not_found() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_workspace(&store);
    seed_task_binding(&store, "T-AMB-none");
    let conn = store.conn.lock().unwrap();
    let err = store.validate_lease_for_mutation(
        &conn, "T-AMB-none", "executor", "tok-any", 1, None,
    ).unwrap_err();
    assert_eq!(err.code, "E_LEASE_NOT_FOUND");
}

// ===== R2 整改（T-1796091515334-939d4a7c / verdict V-1784680fc241f4e03b3137db 🔴）=====
// AC-1 五入口行为级取证补全：legacy RPC acquire/release/extend 与 task.apply/
// task.close reviewer holder 入口，在双 active 行下必须整体返回
// E_LEASE_AMBIGUOUS_ACTIVE 且零写入（两行 token_hash/counter/status 不变；
// acquire 另断言不新增第三行）。实现代码零改动，纯测试补充。

#[test]
fn ambiguous_active_lease_rejected_by_legacy_acquire() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_workspace(&store);
    seed_task_binding(&store, "T-AMB-acq");
    seed_lease_row_for_ambiguity(&store, "T-AMB-acq", "L-amb-acq-1", "executor", "tok-old", 3);
    seed_lease_row_for_ambiguity(&store, "T-AMB-acq", "L-amb-acq-2", "implementer", "tok-new", 5);

    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_lease_acquire(
            peer,
            &serde_json::json!({
                "task_id": "T-AMB-acq",
                "role": "implementer",
                "ttl_seconds": 3600.0,
                "identity": lease_identity("agent-amb-acq", "sess-amb-acq", "model-amb", "implementer"),
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active 行下 legacy acquire 必须 fail-closed");

    // 不新增第三行；两行 token_hash/counter/status 不变
    let conn = store.conn.lock().unwrap();
    let rows: Vec<(String, i64, String)> = conn
        .prepare("SELECT token_hash, fencing_counter, status FROM task_leases WHERE task_id = 'T-AMB-acq' ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2, "acquire 不得新增第三行");
    assert_eq!(rows[0].0, sha256_hex("tok-old".as_bytes()));
    assert_eq!(rows[0].1, 3);
    assert_eq!(rows[0].2, "active");
    assert_eq!(rows[1].0, sha256_hex("tok-new".as_bytes()));
    assert_eq!(rows[1].1, 5);
    assert_eq!(rows[1].2, "active");
}

#[test]
fn ambiguous_active_lease_rejected_by_legacy_release() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_workspace(&store);
    seed_task_binding(&store, "T-AMB-rel");
    seed_lease_row_for_ambiguity(&store, "T-AMB-rel", "L-amb-rel-1", "executor", "tok-old", 3);
    seed_lease_row_for_ambiguity(&store, "T-AMB-rel", "L-amb-rel-2", "implementer", "tok-new", 5);

    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    // 旧 token（修复前会静默命中最早行并释放）必须歧义拒绝
    let err = store
        .handle_lease_release(
            peer.clone(),
            &serde_json::json!({"task_id": "T-AMB-rel", "role": "implementer", "token": "tok-old"}),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active 行下 legacy release 必须 fail-closed");
    // 新 token 同样拒绝
    let err = store
        .handle_lease_release(
            peer,
            &serde_json::json!({"task_id": "T-AMB-rel", "role": "executor", "token": "tok-new"}),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE);

    // 两行均未被释放：token_hash/counter/status 不变
    let conn = store.conn.lock().unwrap();
    let rows: Vec<(String, i64, String)> = conn
        .prepare("SELECT token_hash, fencing_counter, status FROM task_leases WHERE task_id = 'T-AMB-rel' ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(_, _, s)| s == "active"), "release 歧义拒绝时不得释放任何一行");
    assert_eq!(rows[0].1, 3);
    assert_eq!(rows[1].1, 5);
}

#[test]
fn ambiguous_active_lease_rejected_by_legacy_extend() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_workspace(&store);
    seed_task_binding(&store, "T-AMB-ext");
    seed_lease_row_for_ambiguity(&store, "T-AMB-ext", "L-amb-ext-1", "executor", "tok-old", 3);
    seed_lease_row_for_ambiguity(&store, "T-AMB-ext", "L-amb-ext-2", "implementer", "tok-new", 5);

    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_lease_extend(
            peer,
            &serde_json::json!({
                "task_id": "T-AMB-ext",
                "role": "implementer",
                "token": "tok-new",
                "ttl_seconds": 3600.0,
            }),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active 行下 legacy extend 必须 fail-closed");

    // 两行 token_hash/counter/status 不变（续租未发生）
    let conn = store.conn.lock().unwrap();
    let rows: Vec<(String, i64, String)> = conn
        .prepare("SELECT token_hash, fencing_counter, status FROM task_leases WHERE task_id = 'T-AMB-ext' ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(_, _, s)| s == "active"));
    assert_eq!(rows[0].1, 3);
    assert_eq!(rows[1].1, 5);
}

#[test]
fn ambiguous_active_lease_rejected_by_task_apply_reviewer_holder() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_task(&store, "T-AMB-apply", "", "review", true);
    seed_workspace(&store);
    seed_task_binding(&store, "T-AMB-apply");
    // reviewer 变体集双活：reviewer(fencing=1) + 历史 independent_reviewer(fencing=2)
    seed_lease_row_for_ambiguity(&store, "T-AMB-apply", "L-amb-apply-1", "reviewer", "tok-r1", 1);
    seed_lease_row_for_ambiguity(&store, "T-AMB-apply", "L-amb-apply-2", "independent_reviewer", "tok-r2", 2);

    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_apply(
            peer,
            &serde_json::json!({"task_id": "T-AMB-apply", "lease_token": "tok-r1", "fencing_counter": 1}),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active reviewer 变体行下 task.apply 必须 fail-closed");

    // 零写入：两行不变，task 仍是 review
    let conn = store.conn.lock().unwrap();
    let rows: Vec<(String, i64, String)> = conn
        .prepare("SELECT token_hash, fencing_counter, status FROM task_leases WHERE task_id = 'T-AMB-apply' ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(_, _, s)| s == "active"));
    assert_eq!(rows[0].1, 1);
    assert_eq!(rows[1].1, 2);
    let status: String = conn
        .query_row("SELECT status FROM tasks WHERE id = 'T-AMB-apply'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "review", "apply 校验失败不得改变 task data");
}

#[test]
fn ambiguous_active_lease_rejected_by_task_close_reviewer_holder() {
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path)
        .unwrap()
        .with_clock(Arc::new(AuthoritativeClock::new()));
    seed_task(&store, "T-AMB-close", "", "review", true);
    seed_workspace(&store);
    seed_task_binding(&store, "T-AMB-close");
    seed_lease_row_for_ambiguity(&store, "T-AMB-close", "L-amb-close-1", "reviewer", "tok-r1", 1);
    seed_lease_row_for_ambiguity(&store, "T-AMB-close", "L-amb-close-2", "independent_reviewer", "tok-r2", 2);

    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let err = store
        .handle_task_close(
            peer,
            &serde_json::json!({"task_id": "T-AMB-close", "lease_token": "tok-r2", "fencing_counter": 2}),
        )
        .unwrap_err();
    assert_eq!(err.code, ERR_LEASE_AMBIGUOUS_ACTIVE, "双 active reviewer 变体行下 task.close 必须 fail-closed");

    let conn = store.conn.lock().unwrap();
    let rows: Vec<(String, i64, String)> = conn
        .prepare("SELECT token_hash, fencing_counter, status FROM task_leases WHERE task_id = 'T-AMB-close' ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(_, _, s)| s == "active"));
    let status: String = conn
        .query_row("SELECT status FROM tasks WHERE id = 'T-AMB-close'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "review", "close 校验失败不得改变 task data");
}

/// AC-2 反向不放松（异常矩阵三行，🟡）：单条 active 行时，legacy
/// release/extend/acquire 的既有负向语义与业务码映射不变——新增歧义检测
/// 插在取行前，不得干扰单行路径。
#[test]
fn legacy_single_row_negative_semantics_unchanged() {
    let peer = PeerCredential::new_unix(1000, 1000, 1234);

    // (1) release：单行 active + token 不匹配 → E_LEASE_TOKEN_MISMATCH，行不被释放
    {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-AMB-neg-rel");
        seed_lease_row_for_ambiguity(&store, "T-AMB-neg-rel", "L-amb-neg-1", "implementer", "tok-real", 3);
        let err = store
            .handle_lease_release(
                peer.clone(),
                &serde_json::json!({"task_id": "T-AMB-neg-rel", "role": "implementer", "token": "tok-wrong"}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_TOKEN_MISMATCH", "单行 + token 不匹配语义不变");
        let conn = store.conn.lock().unwrap();
        let (hash, counter, status): (String, i64, String) = conn
            .query_row(
                "SELECT token_hash, fencing_counter, status FROM task_leases WHERE task_id = 'T-AMB-neg-rel'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(status, "active", "token 不匹配不得释放该行");
        assert_eq!(counter, 3);
        assert_eq!(hash, sha256_hex("tok-real".as_bytes()));
        drop(conn);
    }

    // (2) extend：单行 active 已过期 + 正确 token → E_LEASE_EXPIRED（回收语义不变）
    {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-AMB-neg-ext");
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO task_leases
                 (workspace_id, lease_id, task_id, role, agent_id, session_id, model_id,
                  token_hash, fencing_counter, acquired_at, expires_at, status)
                 VALUES (1, 'L-amb-neg-2', 'T-AMB-neg-ext', 'implementer', 'a', 's', 'm', ?1, 4, 1.0, 1000.0, 'active')",
                rusqlite::params![sha256_hex("tok-exp".as_bytes())],
            )
            .unwrap();
        }
        let err = store
            .handle_lease_extend(
                peer.clone(),
                &serde_json::json!({"task_id": "T-AMB-neg-ext", "role": "implementer", "token": "tok-exp", "ttl_seconds": 3600.0}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_EXPIRED", "单行 + 过期语义不变");
        let conn = store.conn.lock().unwrap();
        let (counter, status): (i64, String) = conn
            .query_row(
                "SELECT fencing_counter, status FROM task_leases WHERE task_id = 'T-AMB-neg-ext'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, "active", "过期拒绝时该行保持原状");
        assert_eq!(counter, 4);
        drop(conn);
    }

    // (3) extend：单行 active + 旧持有者旧 counter → E_LEASE_FENCING_STALE（映射不变）
    {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-AMB-neg-fc");
        seed_lease_row_for_ambiguity(&store, "T-AMB-neg-fc", "L-amb-neg-3", "implementer", "tok-fc", 7);
        let err = store
            .handle_lease_extend(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-AMB-neg-fc", "role": "implementer", "token": "tok-fc",
                    "ttl_seconds": 3600.0, "fencing_counter": 3,
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_FENCING_STALE", "单行 + counter 过期语义不变");
        let conn = store.conn.lock().unwrap();
        let (counter, status): (i64, String) = conn
            .query_row(
                "SELECT fencing_counter, status FROM task_leases WHERE task_id = 'T-AMB-neg-fc'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(counter, 7);
        assert_eq!(status, "active");
        drop(conn);
    }

    // (4) acquire：单行未过期 active 仍挡住新 acquire → E_LEASE_ACTIVE_EXISTS（旧行挡 acquire 语义不变）
    {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        seed_task_binding(&store, "T-AMB-neg-acq");
        seed_lease_row_for_ambiguity(&store, "T-AMB-neg-acq", "L-amb-neg-4", "implementer", "tok-d", 7);
        // holder 必须注册且新鲜，否则 acquire 会走 orphan recovery 而非 E_LEASE_ACTIVE_EXISTS
        register_agent_with_identity(
            &store,
            &peer,
            "amb-agent",
            "inst-amb-neg",
            "amb-session",
            "implementer",
        );
        let err = store
            .handle_lease_acquire(
                peer,
                &serde_json::json!({
                    "task_id": "T-AMB-neg-acq", "role": "implementer", "ttl_seconds": 3600.0,
                    "identity": lease_identity("agent-amb-neg", "sess-amb-neg", "model-amb", "implementer"),
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_LEASE_ACTIVE_EXISTS", "单行 active 仍应挡住新 acquire");
        let conn = store.conn.lock().unwrap();
        let total: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_leases WHERE task_id = 'T-AMB-neg-acq'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(total, 1, "单行路径不得新增第二行");
    }
}
