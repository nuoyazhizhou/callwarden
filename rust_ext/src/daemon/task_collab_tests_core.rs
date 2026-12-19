//! task_collab 核心生命周期、任务创建和步骤测试。

use super::*;
use super::support::*;
    #[test]
    fn test_task_collab_full_lifecycle() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        // 1. Agent Register
        let reg_params = serde_json::json!({
            "agent_name": "agent-alpha",
            "capabilities": ["code", "review"]
        });
        let reg_res = store
            .handle_agent_register(peer.clone(), &reg_params)
            .unwrap();
        assert_eq!(reg_res["status"], "registered");

        // 2. Task Create
        let create_params = serde_json::json!({
            "identity_policy": "legacy_identity_v1",
            "role_contracts": p0l_governance_roles(),
            "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "title": "Fix memory leak in parser",
            "description": "Investigate tree-sitter memory allocation",
            "task_id": "T-TEST-001"
        });
        seed_workspace(&store);
        let create_res = store
            .handle_task_create(peer.clone(), &create_params)
            .unwrap();
        assert_eq!(create_res["task_id"], "T-TEST-001");
        assert_eq!(create_res["status"], "open");

        // 3. Task Claim
        register_agent_with_identity(
            &store, &peer, "agent-alpha", "agent-alpha-inst", "session-123", "executor",
        );
        let mut alpha_identity =
            lease_identity("agent-alpha", "session-123", "model-test", "executor");
        alpha_identity["agent_instance_id"] = Value::String("agent-alpha-inst".into());
        let claim_params = serde_json::json!({
            "task_id": "T-TEST-001",
            "agent_session_id": "session-123",
            "identity": alpha_identity,
        });
        let claim_res = store
            .handle_task_claim(peer.clone(), &claim_params)
            .unwrap();
        assert_eq!(claim_res["status"], "in_progress");
        assert_eq!(claim_res["claimed_by"], "session-123");

        // Concurrent Claim Conflict Test
        let peer2 = PeerCredential::new_unix(1001, 1001, 5678);
        register_agent_with_identity(
            &store, &peer2, "agent-beta", "agent-beta-inst", "session-456", "executor",
        );
        let mut beta_identity =
            lease_identity("agent-beta", "session-456", "model-test", "executor");
        beta_identity["agent_instance_id"] = Value::String("agent-beta-inst".into());
        let claim2_params = serde_json::json!({
            "task_id": "T-TEST-001",
            "agent_session_id": "session-456",
            "identity": beta_identity,
        });
        let claim2_err = store
            .handle_task_claim(peer2.clone(), &claim2_params)
            .unwrap_err();
        assert_eq!(claim2_err.code, "task_conflict");

        // 4. Task Report (by unauthorized peer -> expect permission_denied)
        let report_params = serde_json::json!({
            "task_id": "T-TEST-001",
            "summary": "Fixed memory leak",
            "agent_session_id": "session-456"
        });
        let report_err = store
            .handle_task_report(peer2.clone(), &report_params)
            .unwrap_err();
        assert_eq!(report_err.code, "permission_denied");

        // Task Report (by authorized peer)
        let report_valid_params = serde_json::json!({
            "task_id": "T-TEST-001",
            "summary": "Fixed memory leak",
            "snapshot_id": "snapshot-test-001",
            "evidence_path": "deliverables/fix.md",
            "evidence_hash": "sha256:fix-001",
            "agent_session_id": "session-123"
        });
        let report_res = store
            .handle_task_report(peer.clone(), &report_valid_params)
            .unwrap();
        assert_eq!(report_res["status"], "review");

        // 5. Task Events
        let events_params = serde_json::json!({ "task_id": "T-TEST-001" });
        let events_res = store
            .handle_task_events(peer.clone(), &events_params)
            .unwrap();
        let events = events_res["events"].as_array().unwrap();
        // assignment_queue 派工子系统随 create/claim/report 写入 assignment_*
        // 幂等事件；task 生命周期事件只有 created/claimed/reported 三类，其余
        // 为 assignment 派工投影，过滤后断言任务侧事件数不变。
        let lifecycle_events = events
            .iter()
            .filter(|ev| !ev["reason_code"].as_str().unwrap_or("").starts_with("assignment_"));
        assert_eq!(lifecycle_events.count(), 3); // created, claimed, reported
    }

    #[test]
    fn test_failed_report_preserves_scope_and_requires_remediation_claim() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let mut executor_identity = lease_identity("agent-remediation", "executor-session", "model", "implementer");
        executor_identity["agent_instance_id"] = Value::String("instance-remediation".into());
        seed_workspace(&store);
        register_agent_with_identity(
            &store,
            &peer,
            "agent-remediation",
            "instance-remediation",
            "executor-session",
            "implementer",
        );
        store.handle_task_create(peer.clone(), &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "task_id": "T-REMEDIATION-SCOPE",
            "title": "failed step scope",
            "steps": [{"action":"capture", "target_file":"docs/design/example.md", "target_symbol":"", "check_items":"isolated capture"}],
            "identity_policy": "legacy_identity_v1",
            "role_contracts": p0l_governance_roles()
        })).unwrap();
        let conn = store.conn.lock().unwrap();
        let failed_id: String = conn.query_row(
            "SELECT id FROM task_steps WHERE task_id='T-REMEDIATION-SCOPE' ORDER BY step_index LIMIT 1", [], |r| r.get(0)
        ).unwrap();
        drop(conn);
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id":"T-REMEDIATION-SCOPE", "agent_session_id":"executor-session",
                    "identity": executor_identity.clone()
                }),
            )
            .unwrap();
        store.handle_task_report(peer.clone(), &serde_json::json!({
            "task_id":"T-REMEDIATION-SCOPE", "step_id":failed_id, "agent_session_id":"executor-session",
            "identity": executor_identity.clone(), "summary":"capture blocked", "success":false,
            "snapshot_id":"snapshot-remediation-scope"
        })).unwrap();
        let missing = store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id":"T-REMEDIATION-SCOPE", "agent_session_id":"executor-session",
                    "identity": executor_identity.clone()
                }),
            )
            .unwrap_err();
        assert_eq!(missing.code, "E_REMEDIATION_STEP_REQUIRED");
        let conn = store.conn.lock().unwrap();
        let (fix_id, target, result): (String, String, String) = conn.query_row(
            "SELECT id, target_file, result FROM task_steps WHERE task_id='T-REMEDIATION-SCOPE' AND action='fix_defect' ORDER BY step_index DESC LIMIT 1", [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        ).unwrap();
        let binding_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM task_step_role_contract_bindings WHERE task_id='T-REMEDIATION-SCOPE' AND step_id=?1",
            params![fix_id],
            |r| r.get(0),
        ).unwrap();
        assert_eq!(binding_count, 1, "自动 remediation 必须写入唯一 Executor Role Contract binding");
        drop(conn);
        let claim = store.handle_task_claim(peer.clone(), &serde_json::json!({
            "task_id":"T-REMEDIATION-SCOPE", "agent_session_id":"executor-session",
            "identity": executor_identity, "remediation_step_id":fix_id
        })).unwrap();
        assert_eq!(claim["step_id"], fix_id);
        assert_eq!(target, "docs/design/example.md");
        assert_eq!(
            serde_json::from_str::<Value>(&result).unwrap()["remediation_of_step_id"],
            failed_id
        );
    }

    #[test]
    fn test_explicit_remediation_create_binds_failed_step_and_resolves() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let mut ident = lease_identity("agent-explicit-remediation", "executor-session", "model", "implementer");
        ident["agent_instance_id"] = Value::String("instance-explicit-remediation".into());
        seed_workspace(&store);
        register_agent_with_identity(
            &store,
            &peer,
            "agent-explicit-remediation",
            "instance-explicit-remediation",
            "executor-session",
            "implementer",
        );
        store.handle_task_create(peer.clone(), &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "task_id":"T-REMEDIATION-EXPLICIT", "title":"explicit remediation", "steps":[
                {"action":"capture", "target_file":"docs/design/example.md", "check_items":"isolated"}
            ], "identity_policy":"legacy_identity_v1", "role_contracts":p0l_governance_roles()
        })).unwrap();
        let failed_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT id FROM task_steps WHERE task_id='T-REMEDIATION-EXPLICIT'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id":"T-REMEDIATION-EXPLICIT", "agent_session_id":"executor-session",
                    "identity": ident.clone()
                }),
            )
            .unwrap();
        store.handle_task_report(peer.clone(), &serde_json::json!({
            "task_id":"T-REMEDIATION-EXPLICIT", "step_id":failed_id, "agent_session_id":"executor-session",
            "identity": ident.clone(), "summary":"capture blocked", "success":false,
            "snapshot_id":"snapshot-remediation-explicit"
        })).unwrap();
        // 模拟历史任务中的 malformed remediation：旧步骤已完成，但 result
        // 不是带 remediation_of_step_id 的结构化 provenance。显式创建入口
        // 必须为同一 failed 步骤补建一个新的、可解析的 remediation。
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE task_steps SET status='done', result='legacy malformed remediation', completed_at=?1
                 WHERE task_id='T-REMEDIATION-EXPLICIT' AND action='fix_defect'",
                params![now_ts()],
            ).unwrap();
        }
        let lease = store.handle_lease_acquire(peer.clone(), &serde_json::json!({
            "task_id":"T-REMEDIATION-EXPLICIT", "role":"implementer", "ttl_seconds":3600.0, "identity":ident
        })).unwrap();
        let create_params = serde_json::json!({
            "task_id":"T-REMEDIATION-EXPLICIT", "failed_step_id":failed_id,
            "request_id":"remediation-create-1", "identity":ident,
            "lease_token":lease["token"], "fencing_counter":lease["fencing_counter"]
        });
        let created = store
            .handle_task_remediation_create(peer.clone(), &create_params)
            .unwrap();
        let remediation_id = created["remediation_step_id"].as_str().unwrap().to_string();
        let binding_count: i64 = store.conn.lock().unwrap().query_row(
            "SELECT COUNT(*) FROM task_step_role_contract_bindings WHERE task_id='T-REMEDIATION-EXPLICIT' AND step_id=?1",
            params![remediation_id],
            |r| r.get(0),
        ).unwrap();
        assert_eq!(binding_count, 1, "显式 remediation 必须写入唯一 Executor Role Contract binding");
        let replay = store
            .handle_task_remediation_create(peer.clone(), &create_params)
            .unwrap();
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["remediation_step_id"], remediation_id);
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id":"T-REMEDIATION-EXPLICIT", "agent_session_id":"executor-session",
                    "identity": ident.clone(), "remediation_step_id":remediation_id
                }),
            )
            .unwrap();
        let remediation_report = store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id":"T-REMEDIATION-EXPLICIT", "step_id":remediation_id,
                    "agent_session_id":"executor-session", "identity": ident.clone(),
                    "summary":"fixed", "success":true, "snapshot_id":"snapshot-remediation-explicit"
                }),
            )
            .unwrap();
        assert_eq!(
            remediation_report["status"], "in_progress",
            "没有 resolution event 时不得因 pending=0 伪造 review",
        );
        let resolve_params = serde_json::json!({
            "task_id":"T-REMEDIATION-EXPLICIT", "failed_step_id":failed_id,
            "remediation_step_id":remediation_id, "request_id":"resolution-explicit-1",
            "evidence_path":"docs/evidence/resolution-explicit.json", "evidence_hash":"sha256:explicit",
            "identity":ident, "lease_token":lease["token"], "fencing_counter":lease["fencing_counter"]
        });
        let resolved = store
            .handle_task_step_resolve(peer.clone(), &resolve_params)
            .unwrap();
        assert_eq!(resolved["status"], "review");
        let replay = store
            .handle_task_step_resolve(peer.clone(), &resolve_params)
            .unwrap();
        assert_eq!(replay["replayed"], true);
        let conn = store.conn.lock().unwrap();
        let failed_status: String = conn
            .query_row(
                "SELECT status FROM task_steps WHERE id=?1",
                params![failed_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(failed_status, "failed");
        let result: String = conn
            .query_row(
                "SELECT result FROM task_steps WHERE id=?1",
                params![remediation_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&result).unwrap()["remediation_of_step_id"],
            failed_id
        );
    }

    #[test]
    fn test_step_resolution_is_idempotent_and_keeps_failed_history_immutable() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let mut executor_identity = lease_identity("agent-resolver", "executor-session", "model", "implementer");
        executor_identity["agent_instance_id"] = Value::String("instance-resolver".into());
        seed_workspace(&store);
        register_agent_with_identity(
            &store,
            &peer,
            "agent-resolver",
            "instance-resolver",
            "executor-session",
            "implementer",
        );
        store.handle_task_create(peer.clone(), &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "task_id":"T-REMEDIATION-RESOLVE", "title":"resolution", "steps":[
                {"action":"capture", "target_file":"docs/design/example.md", "check_items":"isolated"}
            ], "identity_policy":"legacy_identity_v1", "role_contracts":p0l_governance_roles()
        })).unwrap();
        let conn = store.conn.lock().unwrap();
        let failed_id: String = conn
            .query_row(
                "SELECT id FROM task_steps WHERE task_id='T-REMEDIATION-RESOLVE'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        drop(conn);
        store.handle_task_claim(peer.clone(), &serde_json::json!({"task_id":"T-REMEDIATION-RESOLVE", "agent_session_id":"executor-session", "identity":executor_identity.clone()})).unwrap();
        store.handle_task_report(peer.clone(), &serde_json::json!({
            "task_id":"T-REMEDIATION-RESOLVE", "step_id":failed_id, "agent_session_id":"executor-session", "identity":executor_identity.clone(), "summary":"failed", "success":false,
            "snapshot_id":"snapshot-remediation-resolve"
        })).unwrap();
        let conn = store.conn.lock().unwrap();
        let remediation_id: String = conn.query_row("SELECT id FROM task_steps WHERE task_id='T-REMEDIATION-RESOLVE' AND action='fix_defect'", [], |r| r.get(0)).unwrap();
        drop(conn);
        store.handle_task_claim(peer.clone(), &serde_json::json!({
            "task_id":"T-REMEDIATION-RESOLVE", "agent_session_id":"executor-session", "identity":executor_identity.clone(), "remediation_step_id":remediation_id
        })).unwrap();
        store.handle_task_report(peer.clone(), &serde_json::json!({
            "task_id":"T-REMEDIATION-RESOLVE", "step_id":remediation_id, "agent_session_id":"executor-session", "identity":executor_identity.clone(), "summary":"fixed", "success":true,
            "snapshot_id":"snapshot-remediation-resolve"
        })).unwrap();
        let ident = executor_identity.clone();
        let lease = store.handle_lease_acquire(peer.clone(), &serde_json::json!({
            "task_id":"T-REMEDIATION-RESOLVE", "role":"implementer", "ttl_seconds":3600.0, "identity":ident
        })).unwrap();
        let params = serde_json::json!({
            "task_id":"T-REMEDIATION-RESOLVE", "failed_step_id":failed_id, "remediation_step_id":remediation_id,
            "request_id":"resolution-1", "evidence_path":"docs/evidence/resolution.md", "evidence_hash":"hash-1",
            "identity":ident, "lease_token":lease["token"], "fencing_counter":lease["fencing_counter"]
        });
        let resolved = store
            .handle_task_step_resolve(peer.clone(), &params)
            .unwrap();
        assert_eq!(resolved["status"], "review");
        let replay = store
            .handle_task_step_resolve(peer.clone(), &params)
            .unwrap();
        assert_eq!(replay["replayed"], true);
        let mut conflict = params.clone();
        conflict["evidence_hash"] = Value::String("hash-2".into());
        let err = store.handle_task_step_resolve(peer, &conflict).unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row(
                "SELECT status FROM task_steps WHERE id=?1",
                params![failed_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "failed");
    }

    #[test]
    fn test_reviewer_blocked_remediation_create_reopens_same_task_with_provenance() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store.handle_task_create(peer.clone(), &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "task_id":"T-REMEDIATION-REVIEW", "title":"review remediation", "steps":[
                {"action":"implement", "target_file":"src/review.rs", "check_items":"focused"}
            ], "identity_policy":"legacy_identity_v1", "role_contracts":p0l_governance_roles()
        })).unwrap();
        let source_step_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT id FROM task_steps WHERE task_id='T-REMEDIATION-REVIEW'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        let findings = serde_json::json!([
            {"finding_id":"F-REVIEW-1","fact":"event transition is not reconstructable"}
        ]);
        let source_result = "immutable executor delivery";
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE task_steps SET status='done', result=?1, completed_at=?2 WHERE id=?3",
                params![source_result, now_ts(), source_step_id],
            )
            .unwrap();
            conn.execute(
                "UPDATE tasks SET status='review' WHERE id='T-REMEDIATION-REVIEW'",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_verdict_events
                 (verdict_id, task_id, contract_id, contract_revision, contract_hash,
                  phase, reviewer_identity, findings, overall, attestation, submitted_at)
                 VALUES ('V-REVIEW-1', 'T-REMEDIATION-REVIEW', 'TC-REVIEW', 1, 'sha256:task',
                         'blind_first_pass', '{}', ?1, 'block', 'attested', ?2)",
                params![findings.to_string(), now_ts()],
            )
            .unwrap();
        }
        let executor_identity = lease_identity(
            "agent-remediation-executor",
            "executor-remediation-session",
            "executor-model",
            "implementer",
        );
        let lease = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id":"T-REMEDIATION-REVIEW", "role":"implementer",
                    "ttl_seconds":3600.0, "identity":executor_identity
                }),
            )
            .unwrap();
        let create = serde_json::json!({
            "task_id":"T-REMEDIATION-REVIEW",
            "source_step_id":source_step_id,
            "source_outcome":"reviewer_blocked",
            "source_verdict_id":"V-REVIEW-1",
            "source_findings":findings,
            "request_id":"review-remediation-1",
            "identity":executor_identity,
            "lease_token":lease["token"],
            "fencing_counter":lease["fencing_counter"]
        });
        let created = store
            .handle_task_remediation_create(peer.clone(), &create)
            .unwrap();
        assert_eq!(created["source_outcome"], "reviewer_blocked");
        assert_eq!(created["source_verdict_id"], "V-REVIEW-1");
        let remediation_step_id = created["remediation_step_id"].as_str().unwrap();

        let replay = store
            .handle_task_remediation_create(peer.clone(), &create)
            .unwrap();
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["remediation_step_id"], remediation_step_id);
        let mut conflict = create.clone();
        conflict["source_findings"] = serde_json::json!([
            {"finding_id":"F-REVIEW-CHANGED","fact":"different params"}
        ]);
        let conflict_err = store
            .handle_task_remediation_create(peer, &conflict)
            .unwrap_err();
        assert_eq!(conflict_err.code, "E_REQUEST_ID_REUSE_MISMATCH");

        let conn = store.conn.lock().unwrap();
        let task_status: String = conn
            .query_row(
                "SELECT status FROM tasks WHERE id='T-REMEDIATION-REVIEW'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(task_status, "in_progress");
        let (source_status, result_after): (String, String) = conn
            .query_row(
                "SELECT status, result FROM task_steps WHERE id=?1",
                params![source_step_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(source_status, "done");
        assert_eq!(result_after, source_result);
        let metadata_raw: String = conn
            .query_row(
                "SELECT result FROM task_steps WHERE id=?1",
                params![remediation_step_id],
                |r| r.get(0),
            )
            .unwrap();
        let metadata: Value = serde_json::from_str(&metadata_raw).unwrap();
        assert_eq!(metadata["remediation_of_step_id"], source_step_id);
        assert_eq!(metadata["source_verdict_id"], "V-REVIEW-1");
        assert_eq!(metadata["source_findings"], findings);
        let (from_status, to_status): (String, String) = conn
            .query_row(
                "SELECT from_status, to_status FROM task_events
             WHERE task_id='T-REMEDIATION-REVIEW' AND reason_code='remediation_created'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            (from_status.as_str(), to_status.as_str()),
            ("review", "in_progress")
        );
        let verdict_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_verdict_events WHERE task_id='T-REMEDIATION-REVIEW'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(verdict_count, 1);
        let child_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE parent_id='T-REMEDIATION-REVIEW'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(child_count, 0);
    }

    #[test]
    fn test_task_level_reviewer_blocked_handoff_creates_fix_defect() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-REVIEWER-BLOCKED-TASK-LEVEL";
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": task_id,
                    "title": "task-level reviewer block",
                    "description": "a review can reject a task without a source step",
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": p0l_governance_roles()
                }),
            )
            .unwrap();

        let reviewer_identity = lease_identity(
            "agent-task-level-reviewer",
            "reviewer-task-level-session",
            "reviewer-model",
            "reviewer",
        );
        let findings = serde_json::json!([
            {"finding_id": "F-TASK-LEVEL-1", "fact": "task-level governance evidence is incomplete"}
        ]);
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE tasks SET status='review' WHERE id=?1",
                params![task_id],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_verdict_events
                (verdict_id, task_id, contract_id, contract_revision, contract_hash,
                  phase, step_id, snapshot_id, view_manifest_hash, reviewer_identity,
                  findings, overall, attestation, submitted_at, workspace_id)
                 VALUES ('V-TASK-LEVEL-1', ?1, 'TC-TASK-LEVEL', 1, 'sha256:task-level',
                         'blind_first_pass', '', '', 'manifest-task-level',
                         ?2, ?3, 'block', 'attested', ?4, 1)",
                params![
                    task_id,
                    serde_json::json!({"identity": reviewer_identity.clone()}).to_string(),
                    findings.to_string(),
                    now_ts(),
                ],
            )
            .unwrap();
        }
        let reviewer_lease = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": task_id,
                    "role": "reviewer",
                    "ttl_seconds": 3600.0,
                    "identity": reviewer_identity.clone()
                }),
            )
            .unwrap();
        let handoff = serde_json::json!({
            "task_id": task_id,
            "from_role": "reviewer",
            "outcome": "reviewer_blocked",
            "next_role": "executor",
            "next_action": "修复 task-level finding",
            "reason": "F-TASK-LEVEL-1",
            "independence_requirement": "not_required",
            "request_id": "handoff-task-level-1",
            "step_id": null,
            "report_request_id": "report-task-level-1",
            "evidence_path": "docs/evidence/task-level-1.json",
            "evidence_hash": "sha256:task-level-1",
            "identity": reviewer_identity,
            "lease_token": reviewer_lease["token"],
            "fencing_counter": reviewer_lease["fencing_counter"]
        });
        let missing_snapshot = store
            .handle_task_handoff(peer.clone(), &handoff)
            .expect_err("缺失 review snapshot 必须拒绝 remediation");
        assert_eq!(missing_snapshot.code, "E_REMEDIATION_REVIEW_PROVENANCE_REQUIRED");
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE task_verdict_events SET snapshot_id='snapshot-task-level'
                 WHERE verdict_id='V-TASK-LEVEL-1' AND task_id=?1",
                params![task_id],
            )
            .unwrap();
        }
        let response = store
            .handle_task_handoff(peer, &handoff)
            .expect("task-level reviewer_blocked 应原子创建 remediation");
        assert_eq!(response["status"], "in_progress");
        let remediation_step_id = response["remediation_step_id"]
            .as_str()
            .expect("应返回 remediation_step_id");

        let conn = store.conn.lock().unwrap();
        let binding_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_step_role_contract_bindings WHERE task_id=?1 AND step_id=?2",
                params![task_id, remediation_step_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(binding_count, 1, "task-level remediation 必须写入唯一 Executor Role Contract binding");
        let task_status: String = conn
            .query_row(
                "SELECT status FROM tasks WHERE id=?1",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(task_status, "in_progress");
        let (action, target_file, target_symbol, check_items, result): (
            String,
            String,
            String,
            String,
            String,
        ) = conn
            .query_row(
                "SELECT action, target_file, target_symbol, check_items, result
                 FROM task_steps WHERE id=?1 AND task_id=?2",
                params![remediation_step_id, task_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(action, "fix_defect");
        assert!(target_file.is_empty());
        assert!(target_symbol.is_empty());
        assert!(check_items.is_empty());
        let metadata: Value = serde_json::from_str(&result).unwrap();
        assert!(metadata["remediation_of_step_id"].is_null());
        assert_eq!(metadata["source_outcome"], "reviewer_blocked");
        assert_eq!(metadata["source_verdict_id"], "V-TASK-LEVEL-1");
        assert_eq!(metadata["source_findings"], findings);
        let handoff_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events
                 WHERE task_id=?1 AND reason_code='handoff_structured'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(handoff_count, 1);
        let handoff_envelope: Value = conn
            .query_row(
                "SELECT reason FROM task_events
                 WHERE task_id=?1 AND reason_code='handoff_structured'
                 ORDER BY event_id DESC LIMIT 1",
                params![task_id],
                |row| {
                    let reason: String = row.get(0)?;
                    Ok(serde_json::from_str(&reason).unwrap())
                },
            )
            .unwrap();
        assert_eq!(handoff_envelope["target_role"], "executor");
        assert_eq!(handoff_envelope["next_role"], "executor");
    }

    #[test]
    fn test_adjudicator_returned_handoff_reopens_executor_remediation_atomically() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-ADJUDICATOR-RETURNED-REMEDIATION";
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": task_id,
                    "title": "adjudicator returned remediation",
                    "steps": [{
                        "action": "deploy_and_round_trip",
                        "target_file": "scripts/refresh_shared_runtime.ps1",
                        "target_symbol": "",
                        "check_items": "fresh PID and binary hash"
                    }],
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": p0l_governance_roles()
                }),
            )
            .unwrap();

        let reviewer_identity = lease_identity(
            "agent-adjudicator-returned-reviewer",
            "reviewer-returned-session",
            "reviewer-model",
            "reviewer",
        );
        let adjudicator_identity = lease_identity(
            "agent-adjudicator-returned-adjudicator",
            "adjudicator-returned-session",
            "adjudicator-model",
            "adjudicator",
        );
        register_agent_with_identity(
            &store,
            &peer,
            "agent-adjudicator-returned-adjudicator",
            "adjudicator-returned-instance",
            "adjudicator-returned-session",
            "adjudicator",
        );

        let source_step_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT id FROM task_steps WHERE task_id=?1 ORDER BY step_index LIMIT 1",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap()
        };
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE tasks SET status='review' WHERE id=?1",
                params![task_id],
            )
            .unwrap();
            conn.execute(
                "UPDATE task_steps SET status='done', result=?2 WHERE id=?1",
                params![source_step_id, serde_json::json!({"success": true}).to_string()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_verdict_events
                (verdict_id, task_id, contract_id, contract_revision, contract_hash,
                  phase, step_id, snapshot_id, view_manifest_hash, reviewer_identity,
                  findings, overall, attestation, submitted_at, workspace_id)
                 VALUES ('V-ADJ-RETURNED-1', ?1, 'TC-ADJ-RETURNED', 1, 'sha256:adj-returned',
                         'adjudication', ?2, 'snapshot-adj-returned', 'manifest-adj-returned',
                         ?3, ?4, 'pass', 'attested', ?5, 1)",
                params![
                    task_id,
                    source_step_id,
                    serde_json::json!({"identity": reviewer_identity}).to_string(),
                    serde_json::json!([{"finding_id":"F-ADJ-RETURNED-1","fact":"deployment evidence is stale"}]).to_string(),
                    now_ts(),
                ],
            )
            .unwrap();
        }
        // 模拟旧投影中同时残留的 Executor/Reviewer/Adjudicator assignment；正式
        // handoff 必须原子完成它们，再只排入 remediation Executor。
        {
            let mut conn = store.conn.lock().unwrap();
            let tx = conn.unchecked_transaction().unwrap();
            assignment_queue::queue_assignment(
                &tx,
                task_id,
                Some(&source_step_id),
                "reviewer",
                "stale-reviewer-source",
                None,
                "test",
                "test-reviewer",
                store.next_seq(),
                now_ts(),
            )
            .unwrap();
            assignment_queue::queue_assignment(
                &tx,
                task_id,
                None,
                "reviewer",
                "stale-reviewer-task",
                None,
                "test",
                "test-reviewer",
                store.next_seq(),
                now_ts(),
            )
            .unwrap();
            assignment_queue::queue_assignment(
                &tx,
                task_id,
                Some(&source_step_id),
                "adjudicator",
                "stale-adjudicator-source",
                None,
                "test",
                "test-adjudicator",
                store.next_seq(),
                now_ts(),
            )
            .unwrap();
            tx.commit().unwrap();
        }

        let adjudicator_lease = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": task_id,
                    "role": "adjudicator",
                    "ttl_seconds": 3600.0,
                    "identity": adjudicator_identity.clone()
                }),
            )
            .unwrap();
        let handoff = serde_json::json!({
            "task_id": task_id,
            "from_role": "adjudicator",
            "outcome": "adjudicator_returned",
            "next_role": "executor",
            "next_action": "claim deployment evidence remediation",
            "reason": "fresh deployment evidence is required",
            "independence_requirement": "not_required",
            "request_id": "handoff-adjudicator-returned-1",
            "step_id": source_step_id,
            "report_request_id": "report-adjudicator-returned-1",
            "evidence_path": "docs/evidence/adjudicator-returned-1.json",
            "evidence_hash": "sha256:adjudicator-returned-1",
            "identity": adjudicator_identity,
            "lease_token": adjudicator_lease["token"],
            "fencing_counter": adjudicator_lease["fencing_counter"]
        });
        let response = store
            .handle_task_handoff(peer.clone(), &handoff)
            .expect("adjudicator_returned 应原子创建 Executor remediation");
        assert_eq!(response["status"], "in_progress");
        let remediation_step_id = response["remediation_step_id"].as_str().unwrap();
        assert!(response["assignment_id"].as_str().is_some());

        let replay = store
            .handle_task_handoff(peer.clone(), &handoff)
            .expect("相同 request_id 必须幂等重放");
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["remediation_step_id"], remediation_step_id);

        let conn = store.conn.lock().unwrap();
        let (action, status, target_file, result): (String, String, String, String) = conn
            .query_row(
                "SELECT action, status, target_file, result FROM task_steps WHERE id=?1",
                params![remediation_step_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(action, "fix_defect");
        assert_eq!(status, "pending");
        assert_eq!(target_file, "scripts/refresh_shared_runtime.ps1");
        let metadata: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(metadata["source_outcome"], "adjudicator_returned");
        assert_eq!(metadata["source_verdict_id"], "V-ADJ-RETURNED-1");
        assert_eq!(metadata["remediation_of_step_id"], source_step_id);
        let active: Vec<_> = assignment_queue::project_task_assignments(&conn, task_id)
            .unwrap()
            .into_iter()
            .filter(|assignment| assignment.is_active())
            .collect();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].role, "executor");
        assert_eq!(active[0].step_id.as_deref(), Some(remediation_step_id));
    }

    #[test]
    fn test_reviewer_blocked_reopens_same_task_for_multiple_revision_rounds() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let mut executor_identity = lease_identity(
            "agent-thread-executor",
            "executor-session",
            "executor-model",
            "executor",
        );
        executor_identity["agent_instance_id"] = Value::String("instance-thread-executor".into());
        register_agent_with_identity(
            &store,
            &peer,
            "agent-thread-executor",
            "instance-thread-executor",
            "executor-session",
            "executor",
        );
        store.handle_task_create(peer.clone(), &serde_json::json!({ "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "task_id":"T-THREAD-REVISE", "title":"thread revision", "steps":[
                {"action":"implement", "target_file":"src/thread.rs", "check_items":"focused"}
            ], "identity_policy":"legacy_identity_v1", "role_contracts":p0l_governance_roles()
        })).unwrap();
        let source_step_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT id FROM task_steps WHERE task_id='T-THREAD-REVISE'",
                [],
                |row| row.get(0),
            )
            .unwrap()
        };
        let reviewer_identity = lease_identity(
            "agent-thread-reviewer",
            "reviewer-session",
            "reviewer-model",
            "reviewer",
        );
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE task_steps SET status='done', result='executor delivery', completed_at=?1
                 WHERE id=?2",
                params![now_ts(), source_step_id],
            )
            .unwrap();
            conn.execute(
                "UPDATE tasks SET status='review' WHERE id='T-THREAD-REVISE'",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_verdict_events
                (verdict_id, task_id, contract_id, contract_revision, contract_hash,
                  phase, step_id, snapshot_id, view_manifest_hash, reviewer_identity,
                  findings, overall, attestation, submitted_at, workspace_id)
                 VALUES ('V-THREAD-1', 'T-THREAD-REVISE', 'TC-THREAD', 1, 'sha256:task',
                         'blind_first_pass', ?1, 'snapshot-thread-1', 'manifest-thread-1',
                         ?2, ?3, 'block', 'attested', ?4, 1)",
                params![
                    source_step_id,
                    serde_json::json!({"identity": reviewer_identity.clone()}).to_string(),
                    serde_json::json!([{"finding_id":"F-THREAD-1","fact":"first defect"}])
                        .to_string(),
                    now_ts(),
                ],
            )
            .unwrap();
        }
        let reviewer_lease = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id":"T-THREAD-REVISE", "role":"reviewer", "ttl_seconds":3600.0,
                    "identity": reviewer_identity.clone()
                }),
            )
            .unwrap();
        let first_handoff = serde_json::json!({
            "task_id":"T-THREAD-REVISE", "from_role":"reviewer",
            "outcome":"reviewer_blocked", "next_role":"executor",
            "next_action":"revise finding F-THREAD-1", "reason":"F-THREAD-1",
            "independence_requirement":"not_required", "request_id":"handoff-thread-1",
            "step_id":source_step_id, "report_request_id":"report-thread-1",
            "evidence_path":"docs/evidence/thread-1.json", "evidence_hash":"sha256:thread-1",
            "identity":reviewer_identity.clone(), "lease_token":reviewer_lease["token"],
            "fencing_counter":reviewer_lease["fencing_counter"]
        });
        let first = store
            .handle_task_handoff(peer.clone(), &first_handoff)
            .unwrap();
        assert_eq!(first["status"], "in_progress");
        let remediation_one = first["remediation_step_id"].as_str().unwrap().to_string();
        let replay = store
            .handle_task_handoff(peer.clone(), &first_handoff)
            .unwrap();
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["remediation_step_id"], remediation_one);

        let claim = store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id":"T-THREAD-REVISE", "agent_session_id":"executor-session",
                    "remediation_step_id":remediation_one, "identity":executor_identity.clone()
                }),
            )
            .unwrap();
        assert_eq!(claim["step_id"], remediation_one);
        let report = store.handle_task_report(peer.clone(), &serde_json::json!({
            "task_id":"T-THREAD-REVISE", "step_id":remediation_one,
            "agent_session_id":"executor-session", "identity":executor_identity,
            "summary":"first revision done", "success":true, "snapshot_id":"snapshot-thread-revise",
            "evidence_path":"deliverables/thread-revise-1.md", "evidence_hash":"sha256:thread-revise-1"
        })).unwrap();
        assert_eq!(report["status"], "review");

        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO task_verdict_events
                (verdict_id, task_id, contract_id, contract_revision, contract_hash,
                  phase, step_id, snapshot_id, view_manifest_hash, reviewer_identity,
                  findings, overall, attestation, submitted_at, workspace_id)
                 VALUES ('V-THREAD-2', 'T-THREAD-REVISE', 'TC-THREAD', 1, 'sha256:task',
                         'post_reveal_amendment', ?1, 'snapshot-thread-2', 'manifest-thread-2',
                         ?2, ?3, 'block', 'attested', ?4, 1)",
                params![
                    remediation_one,
                    serde_json::json!({"identity": reviewer_identity.clone()}).to_string(),
                    serde_json::json!([{"finding_id":"F-THREAD-2","fact":"second defect"}])
                        .to_string(),
                    now_ts(),
                ],
            )
            .unwrap();
        }
        let second_handoff = serde_json::json!({
            "task_id":"T-THREAD-REVISE", "from_role":"reviewer",
            "outcome":"reviewer_blocked", "next_role":"executor",
            "next_action":"revise finding F-THREAD-2", "reason":"F-THREAD-2",
            "independence_requirement":"not_required", "request_id":"handoff-thread-2",
            "step_id":remediation_one, "report_request_id":"report-thread-2",
            "evidence_path":"docs/evidence/thread-2.json", "evidence_hash":"sha256:thread-2",
            "identity":reviewer_identity, "lease_token":reviewer_lease["token"],
            "fencing_counter":reviewer_lease["fencing_counter"]
        });
        let second = store.handle_task_handoff(peer, &second_handoff).unwrap();
        let remediation_two = second["remediation_step_id"].as_str().unwrap();
        assert_ne!(remediation_two, remediation_one);

        let conn = store.conn.lock().unwrap();
        let source_state: (String, String) = conn
            .query_row(
                "SELECT status, result FROM task_steps WHERE id=?1",
                params![source_step_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            source_state,
            ("done".to_string(), "executor delivery".to_string())
        );
        let verdict_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_verdict_events WHERE task_id='T-THREAD-REVISE'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let remediation_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps
             WHERE task_id='T-THREAD-REVISE' AND action='fix_defect'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let child_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE parent_id='T-THREAD-REVISE'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(verdict_count, 2);
        assert_eq!(remediation_count, 2);
        assert_eq!(child_count, 0);
    }

    #[test]
    fn test_task_create_persists_steps_atomically() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let create_params = serde_json::json!({
            "identity_policy": "legacy_identity_v1",
            "role_contracts": p0l_governance_roles(),
            "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "task_id": "T-STEPS-CREATE",
            "title": "task with steps",
            "steps": [
                {
                    "action": "implement",
                    "target_file": "rust_ext/src/daemon/task_collab.rs",
                    "target_symbol": "TaskCollabStore::handle_task_create",
                    "check_items": ["cargo test", "audit"],
                },
                {
                    "action": "test",
                    "target_file": "tests/test_task_split_steps.py",
                    "check_items": "pytest",
                },
            ]
        });

        seed_workspace(&store);
        let result = store.handle_task_create(peer, &create_params).unwrap();
        assert_eq!(result["step_count"], 2);

        let conn = store.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT step_index, action, target_file, target_symbol, check_items, status
                 FROM task_steps WHERE task_id = ?1 ORDER BY step_index",
            )
            .unwrap();
        let rows: Vec<(i64, String, String, String, String, String)> = stmt
            .query_map(params!["T-STEPS-CREATE"], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, 0);
        assert_eq!(rows[0].1, "implement");
        assert_eq!(rows[0].2, "rust_ext/src/daemon/task_collab.rs");
        assert_eq!(rows[0].3, "TaskCollabStore::handle_task_create");
        assert_eq!(rows[0].4, "[\"cargo test\",\"audit\"]");
        assert_eq!(rows[0].5, "pending");
        assert_eq!(rows[1].0, 1);
        assert_eq!(rows[1].1, "test");
        assert_eq!(rows[1].2, "tests/test_task_split_steps.py");
        assert_eq!(rows[1].4, "pytest");
    }

    #[test]
    fn test_task_split_persists_child_steps() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-STEPS-SPLIT",
                    "title": "parent",
                }),
            )
            .unwrap();

        let split = store
            .handle_task_split(
                peer,
                &serde_json::json!({
                    "task_id": "T-STEPS-SPLIT",
                    "subtasks": [
                        {
                            "title": "bridge",
                            "description": "bridge implementation",
                            "steps": [
                                {"action": "implement", "target_file": "rust_ext/src/bin/cw_bridge.rs"},
                                {"action": "test", "target_file": "tests/test_windows_bridge_e2e.py"},
                            ]
                        },
                        {
                            "title": "routing",
                            "description": "routing implementation",
                            "steps": [
                                {"action": "implement", "target_file": "server/daemon_client.py"}
                            ]
                        }
                    ]
                }),
            )
            .unwrap();
        assert_eq!(split["subtask_count"], 2);

        let conn = store.conn.lock().unwrap();
        let child_one: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id = 'T-STEPS-SPLIT-sub-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let child_two_target: String = conn
            .query_row(
                "SELECT target_file FROM task_steps WHERE task_id = 'T-STEPS-SPLIT-sub-2'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(child_one, 2);
        assert_eq!(child_two_target, "server/daemon_client.py");
    }

    #[test]
    fn test_task_status_tree_shows_pending_child_steps() {
        // 回归：status_tree 必须显示 pending 子任务的完整步骤。
        // 根因1：step_id 被按 i64 读取（实际是 TEXT）→ 行转换失败被 flatten 丢弃；
        // 根因2：completed_at 为 NULL（pending 步骤）时按 f64 读取失败 → 整行被丢弃。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-TREE-ROOT",
                    "title": "parent",
                }),
            )
            .unwrap();

        let plan_file = _dir.path().join("plan.md");
        std::fs::write(
            &plan_file,
            r#"## 子任务丙
tree 回读验证用例。
- implement @ rust_ext/src/daemon/task_collab.rs
- test @ tests/test_task_split_steps.py
- verify @ cli/main.py
"#,
        )
        .unwrap();
        store
            .handle_task_split(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-TREE-ROOT",
                    "plan_file": plan_file.to_str().unwrap(),
                }),
            )
            .unwrap();

        let node = store
            .handle_task_status_tree(peer, &serde_json::json!({"task_id": "T-TREE-ROOT-sub-1"}))
            .unwrap();
        let steps = node["steps"].as_array().unwrap();
        assert_eq!(
            steps.len(),
            3,
            "status_tree 必须显示 pending 子任务的 3 个步骤"
        );
        assert_eq!(steps[0]["step_index"], 0);
        assert_eq!(steps[0]["action"], "implement");
        assert_eq!(steps[0]["completed_at"], Value::Null);
        assert_eq!(node["progress"]["total"], 3);
        assert_eq!(node["progress"]["ratio"], serde_json::json!(0.0));
        assert_eq!(node["progress"]["percent"], serde_json::json!(0.0));
        assert_eq!(node["lifecycle_status"], serde_json::json!("open"));
        assert_eq!(
            node["workflow_status"],
            node["governance"]["workflow_status"]
        );
    }

    #[test]
    fn test_parse_subtasks_from_plan_text_extracts_steps() {
        // S2/S3：plan_file 解析必须产出与 subtasks 参数路径一致的步骤结构
        let plan = r#"# 根计划

## 子任务一
- implement @ rust_ext/src/daemon/task_collab.rs
- test: tests/test_task_split_steps.py

## 子任务二
编写路由逻辑
- implement @ server/daemon_client.py
"#;
        let parsed = parse_subtasks_from_plan_text(plan);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, "子任务一");
        assert_eq!(parsed[0].1, "");
        assert_eq!(parsed[0].2.len(), 2);
        assert_eq!(parsed[0].2[0]["action"], "implement");
        assert_eq!(
            parsed[0].2[0]["target_file"],
            "rust_ext/src/daemon/task_collab.rs"
        );
        assert_eq!(parsed[0].2[1]["action"], "test");
        assert_eq!(
            parsed[0].2[1]["target_file"],
            "tests/test_task_split_steps.py"
        );
        // 子任务二描述 + 步骤
        assert_eq!(parsed[1].0, "子任务二");
        assert_eq!(parsed[1].1, "编写路由逻辑");
        assert_eq!(parsed[1].2.len(), 1);
        assert_eq!(parsed[1].2[0]["action"], "implement");
        assert_eq!(parsed[1].2[0]["target_file"], "server/daemon_client.py");
    }

    #[test]
    fn test_parse_subtasks_from_plan_text_skips_code_blocks() {
        // 代码块内的 "- " 列表不得被解析为步骤
        let plan = "## 子任务\n```yaml\n- 不属于步骤\n```\n- 属于步骤\n";
        let parsed = parse_subtasks_from_plan_text(plan);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].2.len(), 1);
        assert_eq!(parsed[0].2[0]["action"], "属于步骤");
    }

    #[test]
    fn test_task_split_plan_file_persists_child_steps() {
        // S1：plan_file 路径必须调用 insert_task_steps，步骤完整写入且不互相串
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-PLAN-SPLIT",
                    "title": "parent",
                }),
            )
            .unwrap();

        // 写入临时 plan 文件
        let plan_file = _dir.path().join("plan.md");
        std::fs::write(
            &plan_file,
            r#"# 计划

## 子任务甲
plan_file 路径步骤持久化用例甲。
- implement @ rust_ext/src/daemon/task_collab.rs
- test @ tests/test_task_split_steps.py

## 子任务乙
plan_file 路径步骤持久化用例乙。
- implement @ server/daemon_client.py
"#,
        )
        .unwrap();

        let split = store
            .handle_task_split(
                peer,
                &serde_json::json!({
                    "task_id": "T-PLAN-SPLIT",
                    "plan_file": plan_file.to_str().unwrap(),
                }),
            )
            .unwrap();
        assert_eq!(split["subtask_count"], 2);

        let conn = store.conn.lock().unwrap();
        // 子任务甲：2 步，字段与顺序一致
        let mut stmt = conn
            .prepare(
                "SELECT step_index, action, target_file, target_symbol, check_items, status
                 FROM task_steps WHERE task_id = 'T-PLAN-SPLIT-sub-1' ORDER BY step_index",
            )
            .unwrap();
        let rows: Vec<(i64, String, String, String, String, String)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            (
                0,
                "implement".into(),
                "rust_ext/src/daemon/task_collab.rs".into(),
                String::new(),
                String::new(),
                "pending".into()
            )
        );
        assert_eq!(
            rows[1],
            (
                1,
                "test".into(),
                "tests/test_task_split_steps.py".into(),
                String::new(),
                String::new(),
                "pending".into()
            )
        );

        // 子任务乙：1 步，不与子任务甲串步骤
        let child_two: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id = 'T-PLAN-SPLIT-sub-2'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(child_two, 1);
        let child_two_target: String = conn
            .query_row(
                "SELECT target_file FROM task_steps WHERE task_id = 'T-PLAN-SPLIT-sub-2'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(child_two_target, "server/daemon_client.py");
    }

    #[test]
    fn test_task_split_plan_file_invalid_step_rolls_back() {
        // S1：步骤非法时整个事务回滚，不留下半成品子任务
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-PLAN-ROLLBACK",
                    "title": "parent",
                }),
            )
            .unwrap();

        let plan_file = _dir.path().join("plan.md");
        std::fs::write(&plan_file, "## 子任务甲\n- implement @ a.rs\n").unwrap();

        // subtasks 参数路径下步骤为非法值（非 object）应整体回滚：
        // 通过同时传 plan_file 与 subtasks（subtasks 优先）验证回滚语义
        let err = store
            .handle_task_split(
                peer,
                &serde_json::json!({
                    "task_id": "T-PLAN-ROLLBACK",
                    "plan_file": plan_file.to_str().unwrap(),
                    "subtasks": [
                        {"title": "x", "description": "rollback-probe", "steps": ["not-an-object"]}
                    ]
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "invalid_params");

        let conn = store.conn.lock().unwrap();
        let tasks: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE parent_id = 'T-PLAN-ROLLBACK'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let steps: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id LIKE 'T-PLAN-ROLLBACK-sub-%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tasks, 0);
        assert_eq!(steps, 0);
    }

    #[test]
    fn test_task_split_retries_on_child_id_collision() {
        // S1：子任务 ID 与既有任务冲突时必须重试生成带不透明后缀的新 ID，
        // 而不是让整批 split 因 UNIQUE 约束失败（next_split_child_id 的核心契约）。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-COLLIDE-PARENT",
                    "title": "parent",
                }),
            )
            .unwrap();

        // 预占兼容 ID <parent>-sub-1（模拟历史导入或上一轮 split 残留）
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at, parent_id)
                 VALUES ('T-COLLIDE-PARENT-sub-1', 'pre-existing', '', 'agent', 'open', 1.0, 1.0, '')",
                [],
            )
            .unwrap();
        }

        // split 仍须成功，且第一个子任务拿到非冲突的新 ID
        let split = store
            .handle_task_split(
                peer,
                &serde_json::json!({
                    "task_id": "T-COLLIDE-PARENT",
                    "subtasks": [
                        {"title": "first", "description": "collision-first", "steps": [{"action": "implement", "target_file": "a.rs"}]},
                        {"title": "second", "description": "collision-second", "steps": [{"action": "test", "target_file": "b.rs"}]}
                    ]
                }),
            )
            .expect("ID 冲突必须重试而非整批失败");

        let subs = split["subtasks"].as_array().unwrap();
        assert_eq!(split["subtask_count"], 2);
        let first_id = subs[0].as_str().unwrap();
        assert_ne!(
            first_id, "T-COLLIDE-PARENT-sub-1",
            "冲突 ID 必须被替换为新的不透明 ID"
        );
        assert!(
            first_id.starts_with("T-COLLIDE-PARENT-sub-1-"),
            "重试 ID 应保留 base 前缀以便人工溯源: {}",
            first_id
        );
        // 第二个子任务无冲突，仍用兼容形状
        assert_eq!(subs[1].as_str().unwrap(), "T-COLLIDE-PARENT-sub-2");

        // 冲突重试不影响治理事实：binding/合同/步骤全部随新子任务写入
        let conn = store.conn.lock().unwrap();
        let bindings: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_workspace_bindings WHERE task_id = ?1",
                [first_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bindings, 1, "重试生成的子任务必须继承 workspace binding");
        let steps: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1",
                [first_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(steps, 1, "重试生成的子任务必须写入步骤");
    }

    #[test]
    fn test_task_split_collision_rollback_leaves_no_partial_children() {
        // S2：split 中途失败时事务必须整体回滚，不留半成品子任务；
        // 且失败可重入——修复后同一父任务仍能完整 split（ID 生成对残留幂等）。
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-ROLLBACK-PARENT",
                    "title": "parent",
                }),
            )
            .unwrap();

        // 第一次 split：第二个子任务的 steps 非法 → 整体回滚
        let err = store
            .handle_task_split(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-ROLLBACK-PARENT",
                    "subtasks": [
                        {"title": "ok", "description": "rollback-first", "steps": [{"action": "implement", "target_file": "a.rs"}]},
                        {"title": "bad", "description": "rollback-bad-step", "steps": ["not-an-object"]}
                    ]
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "invalid_params");

        let conn = store.conn.lock().unwrap();
        let partial: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE parent_id = 'T-ROLLBACK-PARENT'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(partial, 0, "回滚后不得残留任何子任务");
        let partial_steps: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id LIKE 'T-ROLLBACK-PARENT-sub-%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(partial_steps, 0, "回滚后不得残留任何子任务步骤");
        drop(conn);

        // 第二次 split（合法）：ID 生成不得被第一次的中间状态污染
        let split = store
            .handle_task_split(
                peer,
                &serde_json::json!({
                    "task_id": "T-ROLLBACK-PARENT",
                    "subtasks": [
                        {"title": "first", "description": "rollback-retry", "steps": [{"action": "implement", "target_file": "a.rs"}]}
                    ]
                }),
            )
            .unwrap();
        assert_eq!(split["subtask_count"], 1);
        let sub_id = split["subtasks"].as_array().unwrap()[0].as_str().unwrap();
        assert_eq!(sub_id, "T-ROLLBACK-PARENT-sub-1", "回滚后 base ID 应重新可用");
    }

    #[test]
    fn test_task_split_round_trip_persists_full_governance() {
        // step2 round-trip：一次干净 split 后，每个子任务的治理事实必须完整落库
        // 且可经 store 查询路径回读。对齐 Python E2E
        // (tests/test_task_split_governance.py::test_split_success_full_governance)
        // 的断言面，但在 store 层直接验证（无需 live daemon）：
        //   1) workspace binding 继承
        //   2) 三角色 legacy Role Contract
        //   3) Task Contract envelope + identity_policy
        //   4) step binding 数 == 步骤数
        //   5) status_tree 回读路径可见子任务与步骤
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(),  "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-ROUNDTRIP-PARENT",
                    "title": "parent",
                }),
            )
            .unwrap();

        let split = store
            .handle_task_split(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-ROUNDTRIP-PARENT",
                    "identity_policy": "legacy_identity_v1",
                    "subtasks": [
                        {"title": "子任务甲", "description": "甲描述",
                         "steps": [{"action": "implement", "target_file": "a.rs"},
                                   {"action": "test", "target_file": "b.py"}]},
                        {"title": "子任务乙", "description": "乙描述",
                         "steps": [{"action": "verify", "target_file": "c.rs"}]}
                    ]
                }),
            )
            .unwrap();
        assert_eq!(split["subtask_count"], 2);
        let subs = split["subtasks"].as_array().unwrap();
        assert_eq!(subs.len(), 2);

        let conn = store.conn.lock().unwrap();
        for sid in subs.iter().filter_map(|v| v.as_str()) {
            // 1) 不可变 workspace binding 继承自父任务
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM task_workspace_bindings WHERE task_id = ?1",
                    params![sid],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "{sid} 缺 workspace binding");

            // 2) A' 三角色 legacy Role Contract
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM role_contracts WHERE task_id = ?1",
                    params![sid],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(n, 3, "{sid} 缺三角色 Role Contract (got {n})");

            // 3) Task Contract envelope 携带 identity_policy
            let row: Option<String> = conn
                .query_row(
                    "SELECT envelope_payload FROM task_contract_revisions \
                     WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
                    params![sid],
                    |row| row.get(0),
                )
                .ok();
            let payload = row.unwrap_or_else(|| panic!("{sid} 缺 Task Contract"));
            let env: Value = serde_json::from_str(&payload).unwrap();
            assert_eq!(
                env["identity_policy"], "legacy_identity_v1",
                "{sid} Task Contract 缺 identity_policy"
            );

            // 4) step binding 数必须等于步骤数（每个步骤绑定到角色合同）
            let n_steps: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1",
                    params![sid],
                    |row| row.get(0),
                )
                .unwrap();
            let n_bind: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM task_step_role_contract_bindings WHERE task_id = ?1",
                    params![sid],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(
                n_bind, n_steps,
                "{sid} step binding {n_bind} != steps {n_steps}"
            );
        }
        drop(conn);

        // 5) round-trip 读路径：status_tree 能回读子任务及其步骤
        let first_sid = subs[0].as_str().unwrap();
        let node = store
            .handle_task_status_tree(
                peer,
                &serde_json::json!({"task_id": first_sid}),
            )
            .unwrap();
        assert_eq!(node["lifecycle_status"], "open");
        let steps = node["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 2, "子任务甲应有 2 个步骤");
        assert_eq!(steps[0]["action"], "implement");
        assert_eq!(steps[1]["action"], "test");
    }

    #[test]
    fn test_task_collab_migrates_v46_db_to_v50() {
        // P1 修复：v46 旧库（无 task_events/agent_registrations、schema_version=46）
        // 打开后必须走官方 migration 升级到 v50 并补齐权威任务表，完整 task RPC 可用
        let (_dir, db_path) = temp_db();

        // 1. 先建一个 v50 库，再人为降级为 v46（模拟旧版库形态）
        {
            let store = TaskCollabStore::new(&db_path).unwrap();
            drop(store);
        }
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "DROP TABLE IF EXISTS task_events;
                 DROP TABLE IF EXISTS agent_registrations;
                 DROP INDEX IF EXISTS idx_task_events_task;
                 UPDATE schema_version SET version = 46 WHERE version >= 47;",
            )
            .unwrap();
            let v: i64 = conn
                .query_row(
                    "SELECT COALESCE(MAX(version),0) FROM schema_version",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(v, 46);
        }

        // 2. 用真实 store 打开迁移后的库，验证完整 task RPC 可用
        let store = TaskCollabStore::new(&db_path).unwrap();

        // 3. 校验实际 schema version == 47（不再依赖编译时常量，读真实 schema_version 表）
        let conn = Connection::open(&db_path).unwrap();
        let v: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(version),0) FROM schema_version",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v, RUST_SCHEMA_VERSION);
        // 4. 权威任务表已被官方 migration 补齐
        for table in TASK_COLLAB_TABLES {
            let present: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    params![table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(present, 1, "权威表 {} 未补齐", table);
        }

        // 5. 完整 task RPC 可用（创建 → 查询）
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let create_params = serde_json::json!({
            "identity_policy": "legacy_identity_v1",
            "role_contracts": p0l_governance_roles(),
            "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "title": "upgrade from v46",
            "task_id": "T-V46-001"
        });
        seed_workspace(&store);
        let create_res = store
            .handle_task_create(peer.clone(), &create_params)
            .unwrap();
        assert_eq!(create_res["status"], "open");
        let events_params = serde_json::json!({ "task_id": "T-V46-001" });
        let events_res = store.handle_task_events(peer, &events_params).unwrap();
        // 版本迁移后任务可用；assignment_queue 额外写入 assignment_queued 事件，
        // 过滤后仍是 create 产生的唯一 task 生命周期事件。
        let lifecycle_events = events_res["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|ev| !ev["reason_code"].as_str().unwrap_or("").starts_with("assignment_"));
        assert_eq!(lifecycle_events.count(), 1);
    }

    #[test]
    fn test_task_report_identity_is_validated_and_persisted() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        // workspace 1 由 seed_workspace 建立（test-ws // /tmp/test-ws，权威 capture 基于该
        // root_path 计算）；不得自插同名 id=1 的 workspace，否则 identity c14n 重算 mismatch。

        let create = serde_json::json!({
            "identity_policy": "legacy_identity_v1",
            "role_contracts": p0l_governance_roles(),
            "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
            "task_id": "T-IDENTITY-001",
            "title": "identity writeback",
            "steps": [{"action": "implement"}]
        });
        seed_workspace(&store);
        store.handle_task_create(peer.clone(), &create).unwrap();
        let step_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT id FROM task_steps WHERE task_id = 'T-IDENTITY-001' ORDER BY step_index LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        {
            let conn = store.conn.lock().unwrap();
            let step_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM task_steps WHERE task_id = 'T-IDENTITY-001'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(step_count, 1);
        }
        register_agent_with_identity(
            &store, &peer, "agent-identity", "agent-identity-inst", "session-identity", "executor",
        );
        let mut identity_claim =
            lease_identity("agent-identity", "session-identity", "model-test", "executor");
        identity_claim["agent_instance_id"] = Value::String("agent-identity-inst".into());
        store.handle_task_claim(
            peer.clone(),
            &serde_json::json!({
                "task_id": "T-IDENTITY-001",
                "agent_session_id": "session-identity",
                "identity": identity_claim,
            }),
        ).unwrap();

        let report = store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-IDENTITY-001",
                    "step_id": step_id,
                    "summary": "done",
                    "success": true,
                    "snapshot_id": "snapshot-identity-001",
                    "evidence_path": "deliverables/identity-001.md",
                    "evidence_hash": "sha256:identity-001",
                    "identity": {
                        "agent_id": "agent-identity",
                        "session_id": "session-identity",
                        "model_id": "model-test",
                        "role": "implementer"
                    }
                }),
            )
            .unwrap();
        assert_eq!(report["status"], "review");

        let conn = store.conn.lock().unwrap();
        let step_status: String = conn
            .query_row(
                "SELECT status FROM task_steps WHERE id = ?1",
                params![step_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(step_status, "done");
        let identity_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM action_identities WHERE task_id = 'T-IDENTITY-001' AND agent_id = 'agent-identity'",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(identity_count, 1);
        let role: String = conn.query_row(
            "SELECT role FROM task_events WHERE task_id = 'T-IDENTITY-001' AND reason_code = 'reported' ORDER BY event_id DESC LIMIT 1",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(role, "implementer");

        let err = store
            .handle_task_report(
                peer,
                &serde_json::json!({
                    "task_id": "T-IDENTITY-001",
                    "identity": {"agent_id": "agent-only"}
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_IDENTITY_INCOMPLETE");
    }

    #[test]
    fn test_task_report_persists_snapshot_for_governance_projection() {
        let (dir, db_path) = temp_db();
        let registry_path = dir.path().join("registry.db");
        let registry = WorkspaceRegistry::open(registry_path.to_str().unwrap()).unwrap();
        let registered = registry
            .register_workspace(
                1000,
                "/tmp/test-ws",
                "/tmp/test-ws",
                "https://example.invalid/report-snapshot.git",
                "report-snapshot-head",
                "test-toolchain",
            )
            .unwrap();
        let workspace_instance_id = registered["workspace_instance_id"].as_str().unwrap();
        let snapshot_id = registered["snapshot_id"].as_str().unwrap();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_registry_db_path_for_tests(&registry_path);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace_for_instance(&store, workspace_instance_id);

        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1, "workspace_instance_id": workspace_instance_id,
                    "task_id": "T-REPORT-SNAPSHOT-001",
                    "title": "report snapshot binding",
                    "steps": [{"action": "implement", "target_file": "a.rs"}]
                }),
            )
            .unwrap();
        let step_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT id FROM task_steps WHERE task_id = 'T-REPORT-SNAPSHOT-001'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        register_agent_with_identity(
            &store,
            &peer,
            "snapshot-agent",
            "snapshot-agent-inst",
            "snapshot-session",
            "executor",
        );
        let mut snapshot_identity =
            lease_identity("snapshot-agent", "snapshot-session", "model-test", "executor");
        snapshot_identity["agent_instance_id"] = Value::String("snapshot-agent-inst".into());
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-REPORT-SNAPSHOT-001",
                    "agent_session_id": "snapshot-session",
                    "identity": snapshot_identity,
                }),
            )
            .unwrap();
        store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-REPORT-SNAPSHOT-001",
                    "step_id": step_id,
                    "summary": "reported with authoritative snapshot",
                    "snapshot_id": snapshot_id,
                    "evidence_path": "deliverables/report.md",
                    "evidence_hash": "sha256:report-snapshot-001",
                    "success": true
                }),
            )
            .unwrap();

        let projection = store
            .handle_task_governance_projection_get(
                peer,
                &serde_json::json!({"task_id": "T-REPORT-SNAPSHOT-001"}),
            )
            .unwrap();
        assert_eq!(
            projection["review_input_snapshot"]["snapshot_id"],
            snapshot_id
        );
        assert_eq!(
            projection["review_input_snapshot"]["evidence_path"],
            "deliverables/report.md"
        );
    }

    #[test]
    fn test_task_report_rejects_snapshot_from_other_workspace_before_state_transition() {
        let (dir, db_path) = temp_db();
        let registry_path = dir.path().join("registry.db");
        let registry = WorkspaceRegistry::open(registry_path.to_str().unwrap()).unwrap();
        let bound = registry
            .register_workspace(
                1000, "/tmp/test-ws", "/tmp/test-ws", "https://example.invalid/bound.git",
                "bound-head", "test-toolchain",
            )
            .unwrap();
        let other = registry
            .register_workspace(
                1000, "/tmp/other-ws", "/tmp/other-ws", "https://example.invalid/other.git",
                "other-head", "test-toolchain",
            )
            .unwrap();
        let workspace_instance_id = bound["workspace_instance_id"].as_str().unwrap();
        let other_snapshot_id = other["snapshot_id"].as_str().unwrap();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_registry_db_path_for_tests(&registry_path);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace_for_instance(&store, workspace_instance_id);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1, "workspace_instance_id": workspace_instance_id,
                    "task_id": "T-REPORT-SNAPSHOT-MISMATCH-001",
                    "title": "reject cross-workspace snapshot",
                }),
            )
            .unwrap();
        register_agent_with_identity(
            &store,
            &peer,
            "mismatch-agent",
            "mismatch-agent-inst",
            "mismatch-session",
            "executor",
        );
        let mut mismatch_identity =
            lease_identity("mismatch-agent", "mismatch-session", "model-test", "executor");
        mismatch_identity["agent_instance_id"] = Value::String("mismatch-agent-inst".into());
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-REPORT-SNAPSHOT-MISMATCH-001",
                    "agent_session_id": "mismatch-session",
                    "identity": mismatch_identity,
                }),
            )
            .unwrap();
        let error = store
            .handle_task_report(
                peer,
                &serde_json::json!({
                    "task_id": "T-REPORT-SNAPSHOT-MISMATCH-001",
                    "summary": "must not report",
                    "snapshot_id": other_snapshot_id,
                }),
            )
            .unwrap_err();
        assert_eq!(error.code, "E_TASK_REPORT_SNAPSHOT_MISMATCH");
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row(
                "SELECT status FROM tasks WHERE id = 'T-REPORT-SNAPSHOT-MISMATCH-001'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "in_progress");
    }

    #[test]
    fn test_task_report_rejects_missing_snapshot_before_state_transition() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-REPORT-NO-SNAPSHOT-001", "title": "snapshot preflight"
                }),
            )
            .unwrap();
        register_agent_with_identity(
            &store,
            &peer,
            "snapshot-owner-agent",
            "snapshot-owner-inst",
            "snapshot-owner",
            "executor",
        );
        let mut snapshot_owner_identity =
            lease_identity("snapshot-owner-agent", "snapshot-owner", "model-test", "executor");
        snapshot_owner_identity["agent_instance_id"] = Value::String("snapshot-owner-inst".into());
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-REPORT-NO-SNAPSHOT-001", "agent_session_id": "snapshot-owner",
                    "identity": snapshot_owner_identity,
                }),
            )
            .unwrap();
        let error = store
            .handle_task_report(
                peer,
                &serde_json::json!({
                    "task_id": "T-REPORT-NO-SNAPSHOT-001", "agent_session_id": "snapshot-owner"
                }),
            )
            .unwrap_err();
        assert_eq!(error.code, "E_TASK_REPORT_SNAPSHOT_REQUIRED");
        let conn = store.conn.lock().unwrap();
        let status: String = conn
            .query_row(
                "SELECT status FROM tasks WHERE id = 'T-REPORT-NO-SNAPSHOT-001'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "in_progress");
    }

    #[test]
    fn test_report_requires_evidence_when_entering_review_and_recovers_via_rereport() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let mut executor_identity = lease_identity(
            "agent-evidence-guard",
            "evidence-guard-session",
            "model-test",
            "executor",
        );
        executor_identity["agent_instance_id"] = Value::String("agent-evidence-guard-inst".into());
        seed_workspace(&store);
        register_agent_with_identity(
            &store,
            &peer,
            "agent-evidence-guard",
            "agent-evidence-guard-inst",
            "evidence-guard-session",
            "executor",
        );
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-EVIDENCE-GUARD", "title": "evidence guard",
                    "steps": [{"action": "implement", "target_file": "src/lib.rs", "check_items": "focused"}],
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": p0l_governance_roles()
                }),
            )
            .unwrap();
        let step_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT id FROM task_steps WHERE task_id='T-EVIDENCE-GUARD'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-EVIDENCE-GUARD",
                    "agent_session_id": "evidence-guard-session",
                    "identity": executor_identity.clone()
                }),
            )
            .unwrap();

        // 负面：终态 report 不带 evidence → 提前拒绝；状态不推进、不落 reported event。
        let err = store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-EVIDENCE-GUARD", "step_id": step_id,
                    "agent_session_id": "evidence-guard-session", "identity": executor_identity.clone(),
                    "summary": "done without evidence", "success": true,
                    "snapshot_id": "snapshot-evidence-guard"
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_REPORT_EVIDENCE_REQUIRED");
        assert!(
            err.message.contains("补带 evidence_path/evidence_hash 的 task.report"),
            "错误信息必须给出恢复指引: {}",
            err.message
        );
        {
            let conn = store.conn.lock().unwrap();
            let status: String = conn
                .query_row(
                    "SELECT status FROM tasks WHERE id='T-EVIDENCE-GUARD'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(status, "in_progress");
            let reported: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM task_events
                     WHERE task_id='T-EVIDENCE-GUARD' AND reason_code='reported'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(reported, 0);
        }

        // 恢复路径：补带证据重报（新 request_id）→ 进 review →
        // handoff 用新 request_id 与一致证据三元组成功。
        let report = store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-EVIDENCE-GUARD", "step_id": step_id,
                    "agent_session_id": "evidence-guard-session", "identity": executor_identity.clone(),
                    "summary": "done with evidence", "success": true,
                    "snapshot_id": "snapshot-evidence-guard",
                    "request_id": "report-evidence-guard-2",
                    "evidence_path": "deliverables/evidence-guard.md",
                    "evidence_hash": "sha256:evidence-guard-2"
                }),
            )
            .unwrap();
        assert_eq!(report["status"], "review");
        let lease = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-EVIDENCE-GUARD", "role": "executor",
                    "ttl_seconds": 3600.0, "identity": executor_identity.clone()
                }),
            )
            .unwrap();
        let handoff = store
            .handle_task_handoff(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-EVIDENCE-GUARD", "from_role": "executor",
                    "outcome": "executor_ready_for_review", "next_role": "reviewer",
                    "next_action": "review", "reason": "delivery complete",
                    "independence_requirement": "required",
                    "request_id": "handoff-evidence-guard-1",
                    "step_id": step_id, "report_request_id": "report-evidence-guard-2",
                    "evidence_path": "deliverables/evidence-guard.md",
                    "evidence_hash": "sha256:evidence-guard-2",
                    "identity": executor_identity.clone(),
                    "lease_token": lease["token"], "fencing_counter": lease["fencing_counter"]
                }),
            )
            .unwrap();
        assert_eq!(handoff["status"], "review");
    }

    #[test]
    fn test_handoff_missing_report_evidence_reports_recovery_path() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let mut executor_identity = lease_identity(
            "agent-legacy-evidence",
            "legacy-evidence-session",
            "model-test",
            "executor",
        );
        executor_identity["agent_instance_id"] =
            Value::String("agent-legacy-evidence-inst".into());
        seed_workspace(&store);
        register_agent_with_identity(
            &store,
            &peer,
            "agent-legacy-evidence",
            "agent-legacy-evidence-inst",
            "legacy-evidence-session",
            "executor",
        );
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-LEGACY-EVIDENCE", "title": "legacy evidence",
                    "steps": [{"action": "implement", "target_file": "src/lib.rs", "check_items": "focused"}],
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": p0l_governance_roles()
                }),
            )
            .unwrap();
        let step_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT id FROM task_steps WHERE task_id='T-LEGACY-EVIDENCE'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEGACY-EVIDENCE",
                    "agent_session_id": "legacy-evidence-session",
                    "identity": executor_identity.clone()
                }),
            )
            .unwrap();
        store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEGACY-EVIDENCE", "step_id": step_id,
                    "agent_session_id": "legacy-evidence-session", "identity": executor_identity.clone(),
                    "summary": "done", "success": true,
                    "snapshot_id": "snapshot-legacy-evidence",
                    "request_id": "report-legacy-1",
                    "evidence_path": "deliverables/legacy-1.md",
                    "evidence_hash": "sha256:legacy-1"
                }),
            )
            .unwrap();

        // 模拟历史遗留：report event 的 evidence 被置空（旧版本空证据落库）。
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE task_events SET evidence_path='', evidence_hash=''
                 WHERE task_id='T-LEGACY-EVIDENCE' AND request_id='report-legacy-1'",
                [],
            )
            .unwrap();
        }

        let lease = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEGACY-EVIDENCE", "role": "executor",
                    "ttl_seconds": 3600.0, "identity": executor_identity.clone()
                }),
            )
            .unwrap();
        // 负面：handoff 撞上空证据 report → 细分错误码 + 恢复指引，
        // 不再笼统报 provenance mismatch。
        let err = store
            .handle_task_handoff(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEGACY-EVIDENCE", "from_role": "executor",
                    "outcome": "executor_ready_for_review", "next_role": "reviewer",
                    "next_action": "review", "reason": "delivery complete",
                    "independence_requirement": "required",
                    "request_id": "handoff-legacy-1",
                    "step_id": step_id, "report_request_id": "report-legacy-1",
                    "evidence_path": "deliverables/legacy-1.md",
                    "evidence_hash": "sha256:legacy-1",
                    "identity": executor_identity.clone(),
                    "lease_token": lease["token"], "fencing_counter": lease["fencing_counter"]
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_HANDOFF_REPORT_EVIDENCE_MISSING");
        assert!(
            err.message.contains("补带证据的 task.report"),
            "错误信息必须给出恢复指引: {}",
            err.message
        );

        // 恢复：补带证据重报（新 request_id）→ handoff 用新 request_id 成功。
        store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-LEGACY-EVIDENCE", "step_id": step_id,
                    "agent_session_id": "legacy-evidence-session", "identity": executor_identity.clone(),
                    "summary": "re-report with evidence", "success": true,
                    "snapshot_id": "snapshot-legacy-evidence",
                    "request_id": "report-legacy-2",
                    "evidence_path": "deliverables/legacy-2.md",
                    "evidence_hash": "sha256:legacy-2"
                }),
            )
            .unwrap();
        let handoff = store
            .handle_task_handoff(
                peer,
                &serde_json::json!({
                    "task_id": "T-LEGACY-EVIDENCE", "from_role": "executor",
                    "outcome": "executor_ready_for_review", "next_role": "reviewer",
                    "next_action": "review", "reason": "delivery complete",
                    "independence_requirement": "required",
                    "request_id": "handoff-legacy-2",
                    "step_id": step_id, "report_request_id": "report-legacy-2",
                    "evidence_path": "deliverables/legacy-2.md",
                    "evidence_hash": "sha256:legacy-2",
                    "identity": executor_identity.clone(),
                    "lease_token": lease["token"], "fencing_counter": lease["fencing_counter"]
                }),
            )
            .unwrap();
        assert_eq!(handoff["status"], "review");
    }

    // ============================================================
    // P0-L reviewer block repair（task.p0l_reviewer_block_repair）
    // ============================================================

    fn p0l_repair_setup(
        store: &TaskCollabStore,
        peer: &PeerCredential,
        task_id: &str,
    ) -> serde_json::Value {
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": task_id,
                    "title": "P0-L repair target",
                    "description": "p0l repair test",
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": p0l_governance_roles()
                }),
            )
            .unwrap();
        let reviewer_identity = lease_identity(
            "agent-p0l-repair-reviewer",
            "session-p0l-repair-reviewer",
            "model-p0l-repair",
            "reviewer",
        );
        let findings = serde_json::json!([
            {"finding_id": "F-P0L-REPAIR-1", "fact": "P0-L 合同 policy 缺口"}
        ]);
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE tasks SET status='review' WHERE id=?1",
                params![task_id],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_verdict_events
                 (verdict_id, task_id, contract_id, contract_revision, contract_hash,
                  phase, reviewer_identity, findings, overall, attestation, submitted_at)
                 VALUES ('V-P0L-REPAIR-1', ?1, 'TC-P0L-REPAIR', 1, 'sha256:p0l-repair',
                         'blind_first_pass', ?2, ?3, 'block', 'attested', ?4)",
                params![
                    task_id,
                    serde_json::json!({"identity": reviewer_identity.clone()}).to_string(),
                    findings.to_string(),
                    now_ts(),
                ],
            )
            .unwrap();
        }
        let reviewer_lease = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": task_id,
                    "role": "reviewer",
                    "ttl_seconds": 3600.0,
                    "identity": reviewer_identity.clone()
                }),
            )
            .unwrap();
        serde_json::json!({
            "identity": reviewer_identity,
            "lease_token": reviewer_lease["token"],
            "fencing_counter": reviewer_lease["fencing_counter"],
        })
    }

    fn p0l_repair_call(
        store: &TaskCollabStore,
        peer: &PeerCredential,
        task_id: &str,
        request_id: &str,
        auth: &serde_json::Value,
    ) -> Result<serde_json::Value, DaemonRpcError> {
        store.handle_p0l_reviewer_block_repair(
            peer.clone(),
            &serde_json::json!({
                "task_id": task_id,
                "request_id": request_id,
                "identity": auth["identity"],
                "lease_token": auth["lease_token"],
                "fencing_counter": auth["fencing_counter"],
                "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "evidence_path": "deliverables/software-company/p0l_step5_review_packet_20260828.md",
                "evidence_hash": "sha256:p0l-repair-evidence",
            }),
        )
    }

    #[test]
    fn test_p0l_reviewer_block_repair_success() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap().with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-P0L-REPAIR-SUCCESS";
        let auth = p0l_repair_setup(&store, &peer, task_id);

        let res = p0l_repair_call(&store, &peer, task_id, "p0l-repair-req-1", &auth)
            .expect("P0-L repair 应成功");
        assert_eq!(res["replayed"], false);
        assert_eq!(res["lifecycle_status"], "in_progress");
        assert_eq!(res["workflow_status"], "remediation_pending");
        assert_eq!(res["verdict_id"], "V-P0L-REPAIR-1");
        let step_id = res["remediation_step_id"].as_str().unwrap();

        let conn = store.conn.lock().unwrap();
        let fix_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id=?1 AND action='fix_defect'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(fix_count, 1, "必须恰好一个 P0-L.0 fix_defect");
        let (action, status, result): (String, String, String) = conn
            .query_row(
                "SELECT action, status, result FROM task_steps WHERE id=?1",
                params![step_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(action, "fix_defect");
        assert_eq!(status, "pending");
        let metadata: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(metadata["source_outcome"], "reviewer_blocked");
        assert_eq!(metadata["source_verdict_id"], "V-P0L-REPAIR-1");
        assert_eq!(metadata["workspace_id"], 1);
        assert_eq!(metadata["evidence_hash"], "sha256:p0l-repair-evidence");
        assert_eq!(
            metadata["source_findings"][0]["finding_id"], "F-P0L-REPAIR-1",
            "fix_defect 必须绑定 source findings"
        );
        let task_status: String = conn
            .query_row(
                "SELECT status FROM tasks WHERE id=?1",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(task_status, "in_progress");
        let binding_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_step_role_contract_bindings WHERE task_id=?1 AND step_id=?2",
                params![task_id, step_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(binding_count, 1, "P0-L.0 必须绑定唯一 Executor Role Contract");
        let assignment_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id=?1 AND reason_code='assignment_queued'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(assignment_count >= 1, "P0-L.0 的 executor assignment 必须入队");
        let audit_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id=?1 AND reason_code='p0l_repair_created'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(audit_count, 1, "p0l_repair_created 审计必须恰好一条");
        drop(conn);
    }

    #[test]
    fn test_p0l_reviewer_block_repair_replay() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap().with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-P0L-REPAIR-REPLAY";
        let auth = p0l_repair_setup(&store, &peer, task_id);

        let r1 = p0l_repair_call(&store, &peer, task_id, "p0l-repair-req-r", &auth)
            .expect("首次 repair 应成功");
        assert_eq!(r1["replayed"], false);
        // 同一 request_id 重放（daemon 重启场景）
        let r2 = p0l_repair_call(&store, &peer, task_id, "p0l-repair-req-r", &auth)
            .expect("同 request_id 重放应幂等返回");
        assert_eq!(r2["replayed"], true);
        assert_eq!(r2["remediation_step_id"], r1["remediation_step_id"]);

        let conn = store.conn.lock().unwrap();
        let fix_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id=?1 AND action='fix_defect'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(fix_count, 1, "重放不得重复创建 step");
        drop(conn);
    }

    #[test]
    fn test_p0l_reviewer_block_repair_wrong_task() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap().with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-P0L-REPAIR-WRONG-TASK";
        let auth = p0l_repair_setup(&store, &peer, task_id);

        // 调用不存在的 task_id：lease 校验先行 fail-closed
        let err = p0l_repair_call(&store, &peer, "T-P0L-NOT-EXIST", "p0l-repair-req-wt", &auth)
            .unwrap_err();
        assert!(
            err.code == "E_LEASE_NOT_FOUND" || err.code == "task_not_found",
            "错误 task 必须被拒，实际 code={}",
            err.code
        );
    }

    #[test]
    fn test_p0l_reviewer_block_repair_wrong_workspace() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap().with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-P0L-REPAIR-WRONG-WS";
        let auth = p0l_repair_setup(&store, &peer, task_id);

        // workspace_id=2 与 binding(1) 不一致 → 拒绝
        let err = store
            .handle_p0l_reviewer_block_repair(
                peer,
                &serde_json::json!({
                    "task_id": task_id,
                    "request_id": "p0l-repair-req-ww",
                    "identity": auth["identity"],
                    "lease_token": auth["lease_token"],
                    "fencing_counter": auth["fencing_counter"],
                    "workspace_id": 2,
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_WORKSPACE_AUTHORITY_MISMATCH");
    }

    #[test]
    fn test_p0l_reviewer_block_repair_verdict_unique() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap().with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-P0L-REPAIR-VERDICT-UNIQUE";
        let auth = p0l_repair_setup(&store, &peer, task_id);

        let r1 = p0l_repair_call(&store, &peer, task_id, "p0l-repair-req-v1", &auth)
            .expect("首次 repair 应成功");
        // 同一 verdict 用不同 request_id 重复（顺序重入：任务已 in_progress 时状态门禁先行；
        // 并发窗口内则命中 verdict 唯一性）——两者都必须拒绝，且绝不产生第二个 fix_defect。
        let err = p0l_repair_call(&store, &peer, task_id, "p0l-repair-req-v2", &auth)
            .unwrap_err();
        assert!(
            err.code == "E_P0L_REPAIR_ALREADY_EXISTS"
                || err.code == "E_P0L_REPAIR_REVIEW_STATE_REQUIRED",
            "重复创建必须被拒，实际 code={}",
            err.code
        );
        let conn = store.conn.lock().unwrap();
        let fix_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id=?1 AND action='fix_defect'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(fix_count, 1, "同一 verdict 只允许一个 P0-L.0");
        assert_eq!(r1["remediation_step_id"].as_str().unwrap().len() > 0, true);
        drop(conn);
    }

    #[test]
    fn test_p0l_reviewer_block_repair_requires_reviewer_role() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap().with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-P0L-REPAIR-ROLE";
        let auth = p0l_repair_setup(&store, &peer, task_id);

        // 普通客户端（implementer 身份）不能自行创建 P0-L.0 → role 门禁拒绝
        let err = store
            .handle_p0l_reviewer_block_repair(
                peer,
                &serde_json::json!({
                    "task_id": task_id,
                    "request_id": "p0l-repair-req-rr",
                    "identity": {
                        "agent_id": "agent-p0l-repair-implementer",
                        "session_id": "session-p0l-repair-impl",
                        "model_id": "model-p0l-repair",
                        "role": "implementer"
                    },
                    "lease_token": auth["lease_token"],
                    "fencing_counter": auth["fencing_counter"],
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_P0L_REPAIR_REVIEWER_ROLE_REQUIRED");
    }

    // ============================================================
    // task.steps.bootstrap_legacy（历史任务步骤补建）
    // ============================================================

    fn steps_bootstrap_setup(
        store: &TaskCollabStore,
        peer: &PeerCredential,
        task_id: &str,
    ) -> serde_json::Value {
        // create 任务（不传 steps → task_steps=0；create 自动建 binding + Task Contract）
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": task_id,
                    "title": "legacy steps bootstrap",
                    "description": "steps bootstrap test",
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": p0l_governance_roles()
                }),
            )
            .unwrap();
        let reviewer_identity = lease_identity(
            "agent-steps-bootstrap-reviewer",
            "session-steps-bootstrap-reviewer",
            "model-steps-bootstrap",
            "reviewer",
        );
        // validate_reviewer_lease_for_adjudication 要求 reviewer lease holder 已注册
        register_agent_with_identity(
            store,
            peer,
            "agent-steps-bootstrap-reviewer",
            "inst-steps-bootstrap-reviewer",
            "session-steps-bootstrap-reviewer",
            "reviewer",
        );
        let reviewer_lease = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": task_id,
                    "role": "reviewer",
                    "ttl_seconds": 3600.0,
                    "identity": reviewer_identity.clone()
                }),
            )
            .unwrap();
        let adjudicator = lease_identity(
            "agent-steps-bootstrap-adjudicator",
            "session-steps-bootstrap-adj",
            "model-steps-bootstrap",
            "adjudicator",
        );
        serde_json::json!({
            "identity": adjudicator,
            "lease_token": reviewer_lease["token"],
            "fencing_counter": reviewer_lease["fencing_counter"],
        })
    }

    fn steps_bootstrap_call(
        store: &TaskCollabStore,
        peer: &PeerCredential,
        task_id: &str,
        request_id: &str,
        steps: &serde_json::Value,
        auth: &serde_json::Value,
    ) -> Result<serde_json::Value, DaemonRpcError> {
        store.handle_task_steps_bootstrap_legacy(
            peer.clone(),
            &serde_json::json!({
                "task_id": task_id,
                "request_id": request_id,
                "steps": steps,
                "identity": auth["identity"],
                "lease_token": auth["lease_token"],
                "fencing_counter": auth["fencing_counter"],
                "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                "evidence_path": "deliverables/software-company/s1_t04_review_packet.md",
                "evidence_hash": "sha256:steps-bootstrap-evidence",
            }),
        )
    }

    #[test]
    fn test_steps_bootstrap_legacy_success_and_replay() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        // allowlist 任务（BOOTSTRAP_ROLE_ALLOWLIST 含 T-1787203937193-0993d120）
        let task_id = "T-1787203937193-0993d120";
        let auth = steps_bootstrap_setup(&store, &peer, task_id);

        let steps = serde_json::json!([
            {"action": "port_rust_authority", "target_file": "cli/main.py", "check_items": "CLI 迁移 daemon RPC 权威路径"},
            {"action": "thin_cli_client", "target_file": "cli/main.py", "check_items": "CLI 变薄客户端"},
            {"action": "fixture_matrix", "target_file": "tests/", "check_items": "fixture 矩阵核对"},
            {"action": "matrix_verify", "target_file": "tests/", "check_items": "矩阵验证通过"}
        ]);
        let r1 = steps_bootstrap_call(&store, &peer, task_id, "steps-bs-req-1", &steps, &auth)
            .expect("steps bootstrap 应成功");
        assert_eq!(r1["replayed"], false);
        assert_eq!(r1["step_count"], 4);

        let conn = store.conn.lock().unwrap();
        let step_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id=?1",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(step_count, 4, "必须补建 4 个步骤");
        let pending: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id=?1 AND status='pending'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(pending, 4, "补建步骤应为 pending");
        let audit: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id=?1 AND reason_code='steps_bootstrapped'",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(audit, 1, "steps_bootstrapped 审计必须恰好一条");
        drop(conn);

        // 同 request_id 重放 → replayed=true，不重复创建
        let r2 = steps_bootstrap_call(&store, &peer, task_id, "steps-bs-req-1", &steps, &auth)
            .expect("同 request_id 重放应幂等");
        assert_eq!(r2["replayed"], true);
        let conn = store.conn.lock().unwrap();
        let step_count2: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id=?1",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(step_count2, 4, "重放不得重复创建步骤");
        drop(conn);
    }

    #[test]
    fn test_steps_bootstrap_legacy_rejects_non_allowlisted() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-NOT-ALLOWLISTED-LEGACY";
        let auth = steps_bootstrap_setup(&store, &peer, task_id);
        let err = steps_bootstrap_call(
            &store, &peer, task_id, "steps-bs-req-x",
            &serde_json::json!([{"action": "port_rust_authority"}]),
            &auth,
        )
        .unwrap_err();
        assert_eq!(err.code, "E_STEPS_BOOTSTRAP_NOT_ALLOWLISTED");
    }

    #[test]
    fn test_steps_bootstrap_legacy_rejects_non_adjudicator() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let task_id = "T-1787203937193-0993d120";
        let mut auth = steps_bootstrap_setup(&store, &peer, task_id);
        auth["identity"] = lease_identity(
            "agent-steps-bootstrap-impl",
            "session-steps-bootstrap-impl",
            "model-steps-bootstrap",
            "implementer",
        );
        let err = steps_bootstrap_call(
            &store, &peer, task_id, "steps-bs-req-y",
            &serde_json::json!([{"action": "port_rust_authority"}]),
            &auth,
        )
        .unwrap_err();
        assert_eq!(err.code, "E_STEPS_BOOTSTRAP_ROLE_REQUIRED");
    }

    #[test]
    fn test_reviewer_pass_requires_task_bound_verdict_before_handoff() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let task_id = "T-REVIEWER-PASS-PROVENANCE";
        seed_workspace(&store);
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": task_id,
                    "title": "reviewer pass provenance",
                    "steps": [{"action": "implement", "target_file": "src/pass.rs"}],
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": p0l_governance_roles()
                }),
            )
            .unwrap();
        let source_step_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE tasks SET status='review' WHERE id=?1",
                params![task_id],
            )
            .unwrap();
            let step_id: String = conn
                .query_row(
                    "SELECT id FROM task_steps WHERE task_id=?1",
                    params![task_id],
                    |row| row.get(0),
                )
                .unwrap();
            conn.execute(
                "UPDATE task_steps SET status='done', result='executor delivery', completed_at=?1
                 WHERE id=?2 AND task_id=?3",
                params![now_ts(), step_id, task_id],
            )
            .unwrap();
            step_id
        };
        let mut reviewer_identity = lease_identity(
            "agent-reviewer-pass-provenance",
            "reviewer-pass-session",
            "reviewer-pass-model",
            "reviewer",
        );
        reviewer_identity["agent_instance_id"] = serde_json::json!("reviewer-pass-instance");
        let reviewer_lease = store
            .handle_lease_acquire(
                peer.clone(),
                &serde_json::json!({
                    "task_id": task_id,
                    "role": "reviewer",
                    "ttl_seconds": 3600.0,
                    "identity": reviewer_identity.clone()
                }),
            )
            .unwrap();
        let handoff = serde_json::json!({
            "task_id": task_id,
            "from_role": "reviewer",
            "outcome": "reviewer_pass",
            "next_role": "adjudicator",
            "next_action": "adjudicate current verdict",
            "reason": "review passed",
            "independence_requirement": "required",
            "request_id": "handoff-reviewer-pass-provenance-1",
            "step_id": source_step_id,
            "report_request_id": "review-report-1",
            "evidence_path": "docs/evidence/reviewer-pass.json",
            "evidence_hash": "sha256:reviewer-pass",
            "identity": reviewer_identity.clone(),
            "lease_token": reviewer_lease["token"],
            "fencing_counter": reviewer_lease["fencing_counter"]
        });

        let missing_verdict = store
            .handle_task_handoff(peer.clone(), &handoff)
            .expect_err("没有 Verdict Ledger 时 reviewer_pass 必须 fail-closed");
        assert_eq!(missing_verdict.code, "E_HANDOFF_VERDICT_REQUIRED");
        {
            let conn = store.conn.lock().unwrap();
            let handoff_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM task_events
                     WHERE task_id=?1 AND reason_code='handoff_structured'",
                    params![task_id],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(handoff_count, 0, "拒绝必须不留下部分 handoff");
        }

        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO task_verdict_events
                 (verdict_id, task_id, contract_id, contract_revision, contract_hash,
                  phase, step_id, snapshot_id, view_manifest_hash, reviewer_identity,
                  findings, overall, attestation, submitted_at, workspace_id)
                 VALUES ('V-REVIEWER-PASS-1', ?1, 'TC-PASS', 1, 'sha256:task',
                         'blind_first_pass', ?2, 'snapshot-pass-1', 'manifest-pass-1',
                         ?3, '[]', 'pass', 'attested', ?4, 1)",
                params![
                    task_id,
                    source_step_id,
                    serde_json::json!({"identity": reviewer_identity}).to_string(),
                    now_ts(),
                ],
            )
            .unwrap();
        }
        let update_verdict =
            |identity_value: Value, verdict_step: &str, snapshot: &str, manifest: &str, workspace: i64| {
                let conn = store.conn.lock().unwrap();
                conn.execute(
                    "UPDATE task_verdict_events
                     SET step_id=?1, snapshot_id=?2, view_manifest_hash=?3,
                         reviewer_identity=?4, workspace_id=?5
                     WHERE verdict_id='V-REVIEWER-PASS-1'",
                    params![
                        verdict_step,
                        snapshot,
                        manifest,
                        serde_json::json!({"identity": identity_value}).to_string(),
                        workspace,
                    ],
                )
                .unwrap();
            };
        let assert_rejected = |request_id: &str, expected_code: &str| {
            let mut attempt = handoff.clone();
            attempt["request_id"] = serde_json::json!(request_id);
            let rejected = store
                .handle_task_handoff(peer.clone(), &attempt)
                .expect_err("invalid reviewer pass provenance must fail closed");
            assert_eq!(
                rejected.code, expected_code,
                "request_id={request_id}"
            );
        };

        let mut missing_role = reviewer_identity.clone();
        missing_role.as_object_mut().unwrap().remove("role");
        update_verdict(missing_role, &source_step_id, "snapshot-pass-1", "manifest-pass-1", 1);
        assert_rejected("handoff-reviewer-pass-provenance-missing-role", "E_HANDOFF_VERDICT_IDENTITY_MISMATCH");

        let mut wrong_role = reviewer_identity.clone();
        wrong_role["role"] = serde_json::json!("executor");
        update_verdict(wrong_role, &source_step_id, "snapshot-pass-1", "manifest-pass-1", 1);
        assert_rejected("handoff-reviewer-pass-provenance-wrong-role", "E_HANDOFF_VERDICT_IDENTITY_MISMATCH");

        let mut missing_instance = reviewer_identity.clone();
        missing_instance.as_object_mut().unwrap().remove("agent_instance_id");
        update_verdict(missing_instance, &source_step_id, "snapshot-pass-1", "manifest-pass-1", 1);
        assert_rejected("handoff-reviewer-pass-provenance-missing-instance", "E_HANDOFF_VERDICT_IDENTITY_MISMATCH");

        let mut wrong_instance = reviewer_identity.clone();
        wrong_instance["agent_instance_id"] = serde_json::json!("other-reviewer-instance");
        update_verdict(wrong_instance, &source_step_id, "snapshot-pass-1", "manifest-pass-1", 1);
        assert_rejected("handoff-reviewer-pass-provenance-wrong-instance", "E_HANDOFF_VERDICT_IDENTITY_MISMATCH");

        let mut missing_agent = reviewer_identity.clone();
        missing_agent.as_object_mut().unwrap().remove("agent_id");
        update_verdict(missing_agent, &source_step_id, "snapshot-pass-1", "manifest-pass-1", 1);
        assert_rejected("handoff-reviewer-pass-provenance-missing-agent", "E_HANDOFF_VERDICT_IDENTITY_MISMATCH");

        let mut wrong_session = reviewer_identity.clone();
        wrong_session["session_id"] = serde_json::json!("other-reviewer-session");
        update_verdict(wrong_session, &source_step_id, "snapshot-pass-1", "manifest-pass-1", 1);
        assert_rejected("handoff-reviewer-pass-provenance-wrong-session", "E_HANDOFF_VERDICT_IDENTITY_MISMATCH");

        let mut wrong_model = reviewer_identity.clone();
        wrong_model["model_id"] = serde_json::json!("other-reviewer-model");
        update_verdict(wrong_model, &source_step_id, "snapshot-pass-1", "manifest-pass-1", 1);
        assert_rejected("handoff-reviewer-pass-provenance-wrong-model", "E_HANDOFF_VERDICT_IDENTITY_MISMATCH");

        update_verdict(reviewer_identity.clone(), "other-source-step", "snapshot-pass-1", "manifest-pass-1", 1);
        assert_rejected("handoff-reviewer-pass-provenance-wrong-step", "E_HANDOFF_VERDICT_PROVENANCE_MISMATCH");
        update_verdict(reviewer_identity.clone(), &source_step_id, "", "manifest-pass-1", 1);
        assert_rejected("handoff-reviewer-pass-provenance-missing-snapshot", "E_HANDOFF_VERDICT_PROVENANCE_MISMATCH");
        update_verdict(reviewer_identity.clone(), &source_step_id, "snapshot-pass-1", "", 1);
        assert_rejected("handoff-reviewer-pass-provenance-missing-manifest", "E_HANDOFF_VERDICT_PROVENANCE_MISMATCH");
        update_verdict(reviewer_identity.clone(), &source_step_id, "snapshot-pass-1", "manifest-pass-1", 2);
        assert_rejected("handoff-reviewer-pass-provenance-wrong-workspace", "E_HANDOFF_VERDICT_PROVENANCE_MISMATCH");

        update_verdict(reviewer_identity.clone(), &source_step_id, "snapshot-pass-1", "manifest-pass-1", 1);
        let mut current_missing_instance = handoff.clone();
        let mut incomplete_identity = reviewer_identity.clone();
        incomplete_identity
            .as_object_mut()
            .unwrap()
            .remove("agent_instance_id");
        current_missing_instance["identity"] = incomplete_identity;
        current_missing_instance["request_id"] =
            serde_json::json!("handoff-reviewer-pass-provenance-current-missing-instance");
        let current_identity_rejected = store
            .handle_task_handoff(peer.clone(), &current_missing_instance)
            .expect_err("current reviewer identity without instance must fail closed");
        assert_eq!(
            current_identity_rejected.code,
            "E_HANDOFF_VERDICT_IDENTITY_MISMATCH"
        );

        let accepted = store
            .handle_task_handoff(peer, &handoff)
            .expect("真实同 task pass verdict 应允许 reviewer_pass handoff");
        assert_eq!(accepted["status"], "review");

        let conn = store.conn.lock().unwrap();
        let envelope: Value = conn
            .query_row(
                "SELECT reason FROM task_events
                 WHERE task_id=?1 AND reason_code='handoff_structured'
                 ORDER BY event_id DESC LIMIT 1",
                params![task_id],
                |row| {
                    let raw: String = row.get(0)?;
                    Ok(serde_json::from_str(&raw).unwrap())
                },
            )
            .unwrap();
        assert_eq!(envelope["source_verdict_id"], "V-REVIEWER-PASS-1");
        assert_eq!(envelope["snapshot_id"], "snapshot-pass-1");
        assert_eq!(envelope["view_manifest_hash"], "manifest-pass-1");
        let projected_snapshot: String = conn
            .query_row(
                "SELECT snapshot_id FROM task_events
                 WHERE task_id=?1 AND reason_code='handoff_structured'
                 ORDER BY event_id DESC LIMIT 1",
                params![task_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(projected_snapshot, "snapshot-pass-1");
    }

    // ========================================================================
    // BR-01：daemon strict task.create workspace binding and provenance readback
    // acceptance（role-prompt-v1-bootstrap-recovery-work-order.json BR-01 卡）
    // ========================================================================

    fn br01_count(conn: &rusqlite::Connection, sql: &str) -> i64 {
        conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn test_br01_missing_instance_rejected_with_zero_rows() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        let conn = store.conn.lock().unwrap();
        let tasks_before = br01_count(&conn, "SELECT COUNT(*) FROM tasks");
        let caps_before = br01_count(&conn, "SELECT COUNT(*) FROM workspace_authority_captures");
        let binds_before = br01_count(&conn, "SELECT COUNT(*) FROM task_workspace_bindings");
        drop(conn);

        // missing workspace_instance_id → E_TASK_WORKSPACE_INSTANCE_REQUIRED
        let err = store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1,
                    "title": "BR-01 missing instance",
                    "task_id": "T-BR01-MISSING",
                }),
            )
            .unwrap_err();
        assert_eq!(
            err.code, "E_TASK_WORKSPACE_INSTANCE_REQUIRED",
            "missing instance 必须返回 E_TASK_WORKSPACE_INSTANCE_REQUIRED，实际 {}",
            err.code
        );

        let conn = store.conn.lock().unwrap();
        assert_eq!(br01_count(&conn, "SELECT COUNT(*) FROM tasks"), tasks_before, "不得写 task 行");
        assert_eq!(
            br01_count(&conn, "SELECT COUNT(*) FROM workspace_authority_captures"),
            caps_before,
            "不得写 capture 行"
        );
        assert_eq!(
            br01_count(&conn, "SELECT COUNT(*) FROM task_workspace_bindings"),
            binds_before,
            "不得写 binding 行"
        );
        drop(conn);
    }

    #[test]
    fn test_br01_blank_instance_rejected_with_zero_rows() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        let err = store
            .handle_task_create(
                peer,
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1,
                    "workspace_instance_id": "   ",
                    "title": "BR-01 blank instance",
                    "task_id": "T-BR01-BLANK",
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_TASK_WORKSPACE_INSTANCE_REQUIRED");
        let conn = store.conn.lock().unwrap();
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE id='T-BR01-BLANK'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(exists, 0, "blank instance 不得写 task 行");
        drop(conn);
    }

    #[test]
    fn test_br01_numeric_instance_mismatch_rejected() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        seed_workspace(&store); // workspace 1 权威 instance = ws-inst-test（seed_task_binding）
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        // 请求 ws-1（phantom 合成形态）→ 与权威 instance 不匹配
        let err = store
            .handle_task_create(
                peer,
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1,
                    "workspace_instance_id": "ws-1",
                    "title": "BR-01 phantom ws-1",
                    "task_id": "T-BR01-PHANTOM",
                }),
            )
            .unwrap_err();
        assert_eq!(
            err.code, "E_WORKSPACE_AUTHORITY_MISMATCH",
            "numeric/instance 不匹配必须 E_WORKSPACE_AUTHORITY_MISMATCH，实际 {}",
            err.code
        );
        let conn = store.conn.lock().unwrap();
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE id='T-BR01-PHANTOM'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(exists, 0, "mismatch 不得产生 task 行（phantom binding 根治）");
        drop(conn);
    }

    #[test]
    fn test_br01_create_status_readback_identical() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        seed_workspace(&store);
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        let create = store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1,
                    "workspace_instance_id": "ws-inst-test",
                    "title": "BR-01 readback",
                    "task_id": "T-BR01-READBACK",
                    "steps": [{"action":"verify", "target_file":"x", "target_symbol":"", "check_items":""}],
                }),
            )
            .unwrap();
        assert_eq!(create["workspace_id"], 1);
        assert_eq!(create["workspace_instance_id"], "ws-inst-test");

        let status = store.handle_task_status(peer, &serde_json::json!({"task_id": "T-BR01-READBACK"})).unwrap();
        for key in [
            "workspace_id",
            "workspace_instance_id",
            "workspace_binding_id",
            "workspace_capture_id",
            "assignment_id",
        ] {
            assert_eq!(
                status.get(key),
                create.get(key),
                "task.status 的 {key} 必须与 task.create 完全一致"
            );
        }
        // 初始 step id 也应出现在 status.steps 中。
        assert_eq!(status["steps"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn test_br01_multi_workspace_no_cross_bind() {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        seed_workspace(&store);
        // 独立 workspace 2（无既有 capture → 允许确立 instance ws-inst-2）。
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT OR IGNORE INTO workspaces (id, name, root_path, created_at, is_active) \
                 VALUES (2, 'ws-2', '/tmp/ws-2', ?1, 1)",
                params![1_700_000_000.0_f64],
            )
            .unwrap();
        }
        let peer = PeerCredential::new_unix(1000, 1000, 1234);

        let c2 = store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 2,
                    "workspace_instance_id": "ws-inst-2",
                    "title": "BR-01 ws2",
                    "task_id": "T-BR01-WS2",
                }),
            )
            .unwrap();
        assert_eq!(c2["workspace_id"], 2);
        assert_eq!(c2["workspace_instance_id"], "ws-inst-2");
        let s2 = store.handle_task_status(peer.clone(), &serde_json::json!({"task_id": "T-BR01-WS2"})).unwrap();
        assert_eq!(s2["workspace_id"], 2, "task 2 必须绑定 workspace 2");
        assert_eq!(s2["workspace_instance_id"], "ws-inst-2");

        // 同 session 再建 workspace 1 任务，两者 binding 不串。
        let c1 = store
            .handle_task_create(
                peer,
                &serde_json::json!({"identity_policy": "legacy_identity_v1", "role_contracts": p0l_governance_roles(), 
                    "workspace_id": 1,
                    "workspace_instance_id": "ws-inst-test",
                    "title": "BR-01 ws1",
                    "task_id": "T-BR01-WS1",
                }),
            )
            .unwrap();
        assert_eq!(c1["workspace_id"], 1);
        let s1 = store.handle_task_status(peer, &serde_json::json!({"task_id": "T-BR01-WS1"})).unwrap();
        assert_eq!(s1["workspace_id"], 1);
        assert_ne!(s1["workspace_capture_id"], s2["workspace_capture_id"], "不同 workspace 不得共用 capture");
    }

    // ==== C-O6-1：多文件 target_file 白名单分隔符（'+' 并入 split 集合）====

    /// C-O6-1 共用夹具：按给定 target_file 声明建单 step 任务并 claim。
    /// 返回 (store, peer, step_id, identity, _dir)；_dir 保活临时库目录。
    #[allow(clippy::type_complexity)]
    fn plus_sep_fixture(
        target_file: &str,
        task_id: &str,
        session: &str,
    ) -> (TaskCollabStore, PeerCredential, String, Value, tempfile::TempDir) {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path).unwrap();
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        let mut identity =
            lease_identity("agent-plus-sep", session, "model-test", "executor");
        identity["agent_instance_id"] = Value::String("agent-plus-sep-inst".into());
        seed_workspace(&store);
        register_agent_with_identity(
            &store,
            &peer,
            "agent-plus-sep",
            "agent-plus-sep-inst",
            session,
            "executor",
        );
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": task_id, "title": "plus-sep whitelist",
                    "steps": [{"action": "implement", "target_file": target_file, "check_items": "focused"}],
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": p0l_governance_roles()
                }),
            )
            .unwrap();
        let step_id: String = {
            let conn = store.conn.lock().unwrap();
            conn.query_row(
                "SELECT id FROM task_steps WHERE task_id = ?1 ORDER BY step_index LIMIT 1",
                params![task_id],
                |r| r.get(0),
            )
            .unwrap()
        };
        store
            .handle_task_claim(
                peer.clone(),
                &serde_json::json!({
                    "task_id": task_id, "agent_session_id": session,
                    "identity": identity.clone()
                }),
            )
            .unwrap();
        (store, peer, step_id, identity, _dir)
    }

    fn plus_sep_change(file_path: &str) -> Value {
        serde_json::json!({
            "file_path": file_path,
            "hash_before": "",
            "hash_after": "",
            "diff": ""
        })
    }

    #[test]
    fn test_task_report_target_file_comma_separated_whitelist() {
        // C-O6-1 例 1（无回归基线）：逗号分隔多文件声明 → 两文件 report 均通过。
        let (store, peer, step_id, identity, _dir) =
            plus_sep_fixture("src/a.rs,src/b.rs", "T-PLUS-SEP-COMMA", "plus-sep-comma");
        let report = store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-PLUS-SEP-COMMA", "step_id": step_id,
                    "agent_session_id": "plus-sep-comma", "identity": identity.clone(),
                    "summary": "comma-separated declaration", "success": true,
                    "snapshot_id": "snapshot-plus-sep-comma",
                    "evidence_path": "deliverables/plus-sep.md",
                    "evidence_hash": "sha256:plus-sep-comma",
                    "changes": [
                        plus_sep_change("src/a.rs"),
                        plus_sep_change("src/b.rs")
                    ]
                }),
            )
            .unwrap();
        assert_eq!(report["status"], "review");
        let conn = store.conn.lock().unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM change_audit WHERE task_id = 'T-PLUS-SEP-COMMA'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 2, "逗号声明的两文件 change 均须落 change_audit");
    }

    #[test]
    fn test_task_report_target_file_plus_separated_whitelist() {
        // C-O6-1 例 2（缺陷修复本体）：'+' 连写多文件声明 → 两文件 report 均通过。
        // 修复前 allowed 只含整串 "src/a.rs+src/b.rs"，任一单文件 report 均被
        // E_CHANGE_PATH_NOT_ALLOWED 拒绝；修复后 '+' 作为分隔符拆开。
        let (store, peer, step_id, identity, _dir) =
            plus_sep_fixture("src/a.rs+src/b.rs", "T-PLUS-SEP-PLUS", "plus-sep-plus");
        let report = store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-PLUS-SEP-PLUS", "step_id": step_id,
                    "agent_session_id": "plus-sep-plus", "identity": identity.clone(),
                    "summary": "plus-separated declaration", "success": true,
                    "snapshot_id": "snapshot-plus-sep-plus",
                    "evidence_path": "deliverables/plus-sep.md",
                    "evidence_hash": "sha256:plus-sep-plus",
                    "changes": [
                        plus_sep_change("src/a.rs"),
                        plus_sep_change("src/b.rs")
                    ]
                }),
            )
            .unwrap();
        assert_eq!(report["status"], "review");
        let conn = store.conn.lock().unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM change_audit WHERE task_id = 'T-PLUS-SEP-PLUS'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 2, "'+' 声明的两文件 change 均须落 change_audit");
    }

    #[test]
    fn test_task_report_target_file_single_regular_name() {
        // C-O6-1 例 3（无回归）：单文件常规名声明 → report 通过。
        let (store, peer, step_id, identity, _dir) =
            plus_sep_fixture("src/lib.rs", "T-PLUS-SEP-SINGLE", "plus-sep-single");
        let report = store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-PLUS-SEP-SINGLE", "step_id": step_id,
                    "agent_session_id": "plus-sep-single", "identity": identity.clone(),
                    "summary": "single regular name", "success": true,
                    "snapshot_id": "snapshot-plus-sep-single",
                    "evidence_path": "deliverables/plus-sep.md",
                    "evidence_hash": "sha256:plus-sep-single",
                    "changes": [plus_sep_change("src/lib.rs")]
                }),
            )
            .unwrap();
        assert_eq!(report["status"], "review");
    }

    #[test]
    fn test_task_report_target_file_plus_in_filename_known_limitation() {
        // C-O6-1 已知限制钉测试：单文件名本身含 '+'（如 c++.rs）会被 split 拆分
        // （"src/c++.rs" → ["src/c", ".rs"]）导致精确匹配失败 → 拒绝。
        // 这是方案 A 的既定代价：task DB 直查 37 行 '+' 声明均为分隔符用法、
        // 0 行单文件名含 '+'、git ls-files 0 个 '+' 文件名，故该限制当前零实际影响；
        // 一旦未来出现 '+' 文件名，须改显式报错方案（task-map §3.1 step#1）。
        let (store, peer, step_id, identity, _dir) =
            plus_sep_fixture("src/c++.rs", "T-PLUS-SEP-CPPNAME", "plus-sep-cpp");
        let err = store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-PLUS-SEP-CPPNAME", "step_id": step_id,
                    "agent_session_id": "plus-sep-cpp", "identity": identity.clone(),
                    "summary": "plus inside filename", "success": true,
                    "snapshot_id": "snapshot-plus-sep-cpp",
                    "evidence_path": "deliverables/plus-sep.md",
                    "evidence_hash": "sha256:plus-sep-cpp",
                    "changes": [plus_sep_change("src/c++.rs")]
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_CHANGE_PATH_NOT_ALLOWED");
    }

    #[test]
    fn test_task_report_target_file_plus_whitelist_still_exact_match() {
        // C-O6-1 精确相等语义不放宽的负向钉：'+' 声明拆分后，白名单外文件
        // （src/c.rs）仍被拒绝——加入 '+' 只扩展分隔符集合，不引入前缀/通配。
        let (store, peer, step_id, identity, _dir) =
            plus_sep_fixture("src/a.rs+src/b.rs", "T-PLUS-SEP-EXACT", "plus-sep-exact");
        let err = store
            .handle_task_report(
                peer.clone(),
                &serde_json::json!({
                    "task_id": "T-PLUS-SEP-EXACT", "step_id": step_id,
                    "agent_session_id": "plus-sep-exact", "identity": identity.clone(),
                    "summary": "outside whitelist", "success": true,
                    "snapshot_id": "snapshot-plus-sep-exact",
                    "evidence_path": "deliverables/plus-sep.md",
                    "evidence_hash": "sha256:plus-sep-exact",
                    "changes": [plus_sep_change("src/c.rs")]
                }),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_CHANGE_PATH_NOT_ALLOWED");
    }

    // =====================================================================
    // REQ-15 R5（T-1797389630341-877efb54）：verdict 评审时间线读面用例。
    // 仅增 R5 用例（本文件已超行数硬线，原位最小变更、记录行数、本轮不拆分）。
    // =====================================================================

    struct R5VerdictFixture {
        _dir: tempfile::TempDir,
        store: TaskCollabStore,
        peer: PeerCredential,
        task_id: String,
        step_ids: Vec<String>,
        role_contract_id: String,
        role_contract_revision: i64,
        role_contract_hash: String,
        identity: Value,
        lease: Value,
    }

    impl R5VerdictFixture {
        fn verdict_params(
            &self,
            step_id: &str,
            verdict_id: &str,
            request_id: &str,
            phase: &str,
            overall: &str,
            amendment_ref: &str,
        ) -> Value {
            let mut p = serde_json::json!({
                "task_id": self.task_id,
                "step_id": step_id,
                "verdict_id": verdict_id,
                "contract_id": "TC-R5-TEST",
                "contract_revision": 1,
                "contract_hash": "sha256:task-contract",
                "role_contract_id": self.role_contract_id,
                "role_contract_revision": self.role_contract_revision,
                "role_contract_hash": self.role_contract_hash,
                "phase": phase,
                "view_manifest_hash": "sha256:view",
                "snapshot_id": "snapshot-r5",
                "clause_results": [{"clause_id": "C1", "decision": "pass"}],
                "findings": [],
                "overall": overall,
                "attestation": "r5 timeline verification",
                "request_id": request_id,
                "identity": self.identity,
                "lease_token": self.lease["token"],
                "fencing_counter": self.lease["fencing_counter"],
            });
            if !amendment_ref.is_empty() {
                p["amendment_ref"] = Value::String(amendment_ref.to_string());
            }
            p
        }

        fn submit(
            &self,
            step_id: &str,
            verdict_id: &str,
            request_id: &str,
            phase: &str,
            overall: &str,
            amendment_ref: &str,
        ) -> Result<Value, DaemonRpcError> {
            let p = self.verdict_params(step_id, verdict_id, request_id, phase, overall, amendment_ref);
            self.store.handle_verdict_submit(self.peer.clone(), &p)
        }

        fn events(&self) -> Value {
            self.store
                .handle_task_events(self.peer.clone(), &serde_json::json!({"task_id": self.task_id}))
                .unwrap()
        }

        fn count_verdicts(&self) -> i64 {
            let conn = self.store.conn.lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM task_verdict_events WHERE task_id = ?1",
                params![self.task_id],
                |r| r.get(0),
            )
            .unwrap()
        }

        fn count_submitted_events(&self) -> i64 {
            let conn = self.store.conn.lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND reason_code = 'verdict_submitted'",
                params![self.task_id],
                |r| r.get(0),
            )
            .unwrap()
        }

        fn insert_handoff_event(&self, seq: i64, envelope: Value) -> i64 {
            let conn = self.store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO task_events
                 (task_id, from_status, to_status, reason_code, reason, actor_identity,
                  agent_session_id, role, monotonic_seq, authoritative_timestamp)
                 VALUES (?1, 'review', 'review', 'handoff_structured', ?2,
                         'agent-r5-reviewer', 'r5-reviewer-session', 'independent_reviewer', ?3, 1.0)",
                params![self.task_id, envelope.to_string(), seq],
            )
            .unwrap();
            conn.last_insert_rowid()
        }

        fn insert_legacy_verdict(&self, verdict_id: &str, snapshot_id: &str, overall: &str) {
            let conn = self.store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO task_verdict_events
                 (verdict_id, task_id, contract_id, contract_revision, contract_hash,
                  phase, snapshot_id, reviewer_identity, overall, submitted_at)
                 VALUES (?1, ?2, 'TC-R5-LEGACY', 1, 'sha256:legacy',
                         'blind_first_pass', ?3, ?4, ?5, 1.0)",
                params![
                    verdict_id,
                    self.task_id,
                    snapshot_id,
                    serde_json::json!({
                        "agent_id": "agent-r5-legacy",
                        "session_id": "r5-legacy-session",
                        "model_id": "legacy-model",
                    })
                    .to_string(),
                    overall,
                ],
            )
            .unwrap();
        }
    }

    fn r5_verdict_fixture(task_id: &str, step_count: usize) -> R5VerdictFixture {
        let (_dir, db_path) = temp_db();
        let store = TaskCollabStore::new(&db_path)
            .unwrap()
            .with_clock(Arc::new(AuthoritativeClock::new()));
        let peer = PeerCredential::new_unix(1000, 1000, 1234);
        seed_workspace(&store);
        let steps: Vec<Value> = (0..step_count)
            .map(|i| {
                serde_json::json!({"action": "review", "target_file": format!("r5-step-{}.rs", i)})
            })
            .collect();
        store
            .handle_task_create(
                peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": task_id,
                    "title": "r5 verdict timeline",
                    "steps": steps,
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": [
                        {"role": "independent_reviewer", "skill_id": "none", "skill_version": "v1",
                         "prompt_template_id": "reviewer-v1", "prompt_hash": "sha256:prompt",
                         "allowed_paths": [], "forbidden_paths": ["r5-step-0.rs"],
                         "commands": ["cargo test"], "acceptance_checks": ["focused tests pass"],
                         "required_evidence": ["test_log"], "handoff_to": "adjudicator",
                         "independence": {"different_session_from": ["implementer"]}},
                        {"role": "executor", "independence": "{}"},
                        {"role": "reviewer", "independence": "{}"},
                        {"role": "adjudicator", "independence": "{}"},
                    ],
                }),
            )
            .unwrap();
        let (step_ids, role_contract_id, role_contract_revision, role_contract_hash) = {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE tasks SET status = 'review' WHERE id = ?1",
                params![task_id],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_contract_revisions
                     (contract_id, revision, contract_hash, profile, task_id, workspace_id,
                      envelope_payload, created_at, created_by)
                     VALUES ('TC-R5-TEST', 1, 'sha256:task-contract', 'review', ?1, 1, '{}', 1.0, 'test')",
                params![task_id],
            )
            .unwrap();
            let step_ids: Vec<String> = conn
                .prepare("SELECT id FROM task_steps WHERE task_id = ?1 ORDER BY step_index ASC")
                .unwrap()
                .query_map(params![task_id], |r| r.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            let row: (
                String,
                i64,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
            ) = conn
                .query_row(
                    "SELECT contract_id, revision, role, step_id, skill_id, skill_version,
                            prompt_template_id, prompt_hash, allowed_paths, forbidden_paths,
                            commands, acceptance_checks, required_evidence, handoff_to, independence
                     FROM role_contracts
                     WHERE task_id = ?1 AND role = 'independent_reviewer' AND is_current = 1",
                    params![task_id],
                    |r| {
                        Ok((
                            r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                            r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?,
                            r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?,
                        ))
                    },
                )
                .unwrap();
            let payload = serde_json::json!({
                "canonicalization_version": "role-contract-c14n/v1",
                "contract_id": row.0,
                "revision": row.1,
                "task_id": task_id,
                "role": row.2,
                "step_id": row.3,
                "skill_id": row.4,
                "skill_version": row.5,
                "prompt_template_id": row.6,
                "prompt_hash": row.7,
                "allowed_paths": row.8,
                "forbidden_paths": row.9,
                "commands": row.10,
                "acceptance_checks": row.11,
                "required_evidence": row.12,
                "handoff_to": row.13,
                "independence": row.14,
            });
            (
                step_ids,
                row.0,
                row.1,
                format!("sha256:{}", sha256_hex(payload.to_string().as_bytes())),
            )
        };
        register_agent_with_identity(
            &store,
            &peer,
            "agent-r5-reviewer",
            "r5-reviewer-instance",
            "r5-reviewer-session",
            "independent_reviewer",
        );
        let identity = lease_identity(
            "agent-r5-reviewer",
            "r5-reviewer-session",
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
        R5VerdictFixture {
            _dir,
            store,
            peer,
            task_id: task_id.to_string(),
            step_ids,
            role_contract_id,
            role_contract_revision,
            role_contract_hash,
            identity,
            lease,
        }
    }

    #[test]
    fn test_verdict_submission_visible_in_task_events() {
        // OBS-001/P3-D 事件序列夹具：verdict.submit 真实新提交后 task.events
        // 可读出 verdict 提交事件与摘要，并与 handoff_structured（source_verdict_id）
        // 对齐；历史 task_verdict_events 行不变（ledger_only 显式标识，不补写事件）。
        let fx = r5_verdict_fixture("T-R5-VISIBLE", 1);
        let step_id = fx.step_ids[0].clone();
        let first = fx
            .submit(&step_id, "V-R5-VISIBLE-1", "r5-visible-req-1", "blind_first_pass", "pass", "")
            .unwrap();
        assert_eq!(first["replayed"], false);
        assert_eq!(fx.count_verdicts(), 1);
        assert_eq!(fx.count_submitted_events(), 1);

        let res = fx.events();
        // 原始 events：恰好一条 verdict_submitted；旧 16 字段投影保持不变
        let evs = res["events"].as_array().unwrap();
        let vs: Vec<&Value> = evs
            .iter()
            .filter(|e| e["reason_code"] == "verdict_submitted")
            .collect();
        assert_eq!(vs.len(), 1, "恰好一条 verdict_submitted 事件");
        let ev = vs[0];
        assert_eq!(ev["task_id"], "T-R5-VISIBLE");
        assert_eq!(ev["from_status"], "review");
        assert_eq!(ev["to_status"], "review", "状态不跳变");
        let reason: Value = serde_json::from_str(ev["reason"].as_str().unwrap()).unwrap();
        assert_eq!(reason["verdict_id"], "V-R5-VISIBLE-1");
        assert_eq!(reason["phase"], "blind_first_pass");
        assert_eq!(ev["actor_identity"], "agent-r5-reviewer");
        assert_eq!(ev["agent_session_id"], "r5-reviewer-session");
        assert_eq!(ev["role"], "independent_reviewer");
        assert_eq!(ev["evidence_path"], "");
        assert_eq!(ev["evidence_hash"], "");
        let event_keys: Vec<String> = ev.as_object().unwrap().keys().cloned().collect();
        assert_eq!(event_keys.len(), 16, "旧读者 16 字段投影不变");
        // 库内事件行携带 request_id/step_id 关联键
        {
            let conn = fx.store.conn.lock().unwrap();
            let (db_step, db_req): (String, String) = conn
                .query_row(
                    "SELECT step_id, request_id FROM task_events WHERE event_id = ?1",
                    params![ev["event_id"].as_i64().unwrap()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(db_step, step_id);
            assert_eq!(db_req, "r5-visible-req-1");
        }

        // 独立只读摘要集合：恰一，来源明确，与真实事件精确关联
        assert_eq!(res["verdict_summaries_source"], "task_verdict_events");
        let summaries = res["verdict_summaries"].as_array().unwrap();
        assert_eq!(summaries.len(), 1, "每 verdict 恰一摘要");
        let sm = &summaries[0];
        assert_eq!(sm["verdict_id"], "V-R5-VISIBLE-1");
        assert_eq!(sm["step_id"], step_id);
        assert_eq!(sm["phase"], "blind_first_pass");
        assert_eq!(sm["overall"], "pass");
        assert_eq!(sm["submitted_at"], first["submitted_at"]);
        assert_eq!(sm["reviewer"]["agent_id"], "agent-r5-reviewer");
        assert_eq!(sm["reviewer"]["session_id"], "r5-reviewer-session");
        assert_eq!(sm["reviewer"]["role"], "independent_reviewer");
        assert_eq!(sm["ledger_only"], false);
        assert_eq!(
            sm["submission_event_id"],
            ev["event_id"].as_i64().unwrap().to_string()
        );
        assert_eq!(sm["submission_ambiguous"], false);
        assert_eq!(sm["handoff_event_id"], "");
        assert_eq!(sm["handoff_ambiguous"], false);
        assert_eq!(sm["handoff_context_mismatch"], false);
        assert_eq!(sm["source"], "task_verdict_events");

        // handoff_structured（reviewer_pass provenance）：source_verdict_id 精确关联
        let handoff_event_id = fx.insert_handoff_event(
            900,
            serde_json::json!({
                "task_id": "T-R5-VISIBLE",
                "outcome": "reviewer_pass",
                "target_role": "adjudicator",
                "next_role": "adjudicator",
                "source_verdict_id": "V-R5-VISIBLE-1",
                "snapshot_id": "snapshot-r5",
                "request_id": "r5-handoff-req-1",
            }),
        );
        let res2 = fx.events();
        let sm2 = &res2["verdict_summaries"].as_array().unwrap()[0];
        assert_eq!(sm2["handoff_event_id"], handoff_event_id.to_string());
        assert_eq!(
            sm2["handoff_event_ids"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(sm2["handoff_context_mismatch"], false);
        // 原始 events 数组新增的是真实 handoff 事件，verdict_submitted 仍 1 条
        let vs2: Vec<&Value> = res2["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["reason_code"] == "verdict_submitted")
            .collect();
        assert_eq!(vs2.len(), 1);

        // 历史 verdict（无事件行）：摘要 ledger_only=true，不追溯补写事件
        fx.insert_legacy_verdict("V-R5-LEGACY", "", "pass");
        let res3 = fx.events();
        let summaries3 = res3["verdict_summaries"].as_array().unwrap();
        assert_eq!(summaries3.len(), 2, "每 verdict 恰一摘要（含历史行）");
        let legacy = summaries3
            .iter()
            .find(|s| s["verdict_id"] == "V-R5-LEGACY")
            .unwrap();
        assert_eq!(legacy["ledger_only"], true, "无事件历史行明确 ledger_only");
        assert_eq!(legacy["submission_event_id"], "", "不猜提交事件");
        assert_eq!(legacy["reviewer"]["agent_id"], "agent-r5-legacy");
        assert_eq!(legacy["handoff_event_id"], "");
        let vs3: Vec<&Value> = res3["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["reason_code"] == "verdict_submitted")
            .collect();
        assert_eq!(vs3.len(), 1, "历史 verdict 不追溯补写事件");
        assert_eq!(fx.count_verdicts(), 2);
        assert_eq!(fx.count_submitted_events(), 1);

        // 只读不变式：二次调用整个响应一致；旧 PASS 摘要仅为展示，无新门禁效力
        let res4 = fx.events();
        assert_eq!(res4, res3, "task.events 二次只读调用结果一致");

        // 空集与跨任务隔离：无 verdict 任务摘要为空数组（空集 ≠ 读取失败）
        fx.store
            .handle_task_create(
                fx.peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1, "workspace_instance_id": "ws-inst-test",
                    "task_id": "T-R5-EMPTY",
                    "title": "r5 empty timeline",
                    "steps": [{"action": "review", "target_file": "empty.rs"}],
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": [
                        {"role": "executor", "independence": "{}"},
                        {"role": "reviewer", "independence": "{}"},
                        {"role": "adjudicator", "independence": "{}"},
                    ],
                }),
            )
            .unwrap();
        let empty_res = fx
            .store
            .handle_task_events(
                fx.peer.clone(),
                &serde_json::json!({"task_id": "T-R5-EMPTY"}),
            )
            .unwrap();
        assert_eq!(
            empty_res["verdict_summaries"].as_array().unwrap().len(),
            0,
            "无 verdict 任务摘要为空集"
        );
        assert_eq!(empty_res["verdict_summaries_source"], "task_verdict_events");
    }

    #[test]
    fn test_r5_verdict_submitted_event_rolls_back_on_failure() {
        // AC-R5-2：事件写入失败 → 同事务回滚，verdict 与事件两表同生共死，
        // 无半截账（task_verdict_events 不留孤儿行）。
        let fx = r5_verdict_fixture("T-R5-ROLLBACK", 1);
        {
            let conn = fx.store.conn.lock().unwrap();
            conn.execute(
                "CREATE TRIGGER r5_fail_verdict_submitted
                 BEFORE INSERT ON task_events
                 WHEN NEW.reason_code = 'verdict_submitted'
                 BEGIN SELECT RAISE(ABORT, 'r5 injected event-write failure'); END;",
                [],
            )
            .unwrap();
        }
        let step_id = fx.step_ids[0].clone();
        let err = fx
            .submit(&step_id, "V-R5-ROLLBACK-1", "r5-rollback-req-1", "blind_first_pass", "pass", "")
            .expect_err("事件写入失败必须使整个 verdict 提交失败");
        let _ = err;
        assert_eq!(fx.count_verdicts(), 0, "verdict 必须随同事务回滚");
        assert_eq!(fx.count_submitted_events(), 0, "事件失败则 verdict 不得留账");
        // 幂等记录也未落账：修复 trigger 后同一 request 可重新提交成功
        {
            let conn = fx.store.conn.lock().unwrap();
            conn.execute("DROP TRIGGER r5_fail_verdict_submitted", []).unwrap();
        }
        let retry = fx
            .submit(&step_id, "V-R5-ROLLBACK-1", "r5-rollback-req-1", "blind_first_pass", "pass", "")
            .unwrap();
        assert_eq!(retry["replayed"], false, "回滚后无幂等残留，重提为全新提交");
        assert_eq!(fx.count_verdicts(), 1);
        assert_eq!(fx.count_submitted_events(), 1);
    }

    #[test]
    fn test_r5_verdict_replay_and_id_conflicts_never_double_write() {
        // AC-R5-2：精确重放走原幂等契约（replayed=true）；request_id 复用绑定
        // 不同 params、verdict_id 复用均拒绝；任何冲突不得多写。
        let fx = r5_verdict_fixture("T-R5-REPLAY", 1);
        let step_id = fx.step_ids[0].clone();
        let first = fx
            .submit(&step_id, "V-R5-REPLAY-1", "r5-replay-req-1", "blind_first_pass", "pass", "")
            .unwrap();
        assert_eq!(first["replayed"], false);
        let replay = fx
            .submit(&step_id, "V-R5-REPLAY-1", "r5-replay-req-1", "blind_first_pass", "pass", "")
            .unwrap();
        assert_eq!(replay["replayed"], true, "精确重放命中幂等");
        assert_eq!(replay["verdict_id"], "V-R5-REPLAY-1");

        // 同 request_id、不同 params → 拒绝且不多写
        let mut mismatch = fx.verdict_params(
            &step_id,
            "V-R5-REPLAY-1",
            "r5-replay-req-1",
            "blind_first_pass",
            "block",
            "",
        );
        mismatch["attestation"] = Value::String("tampered".to_string());
        let err = fx
            .store
            .handle_verdict_submit(fx.peer.clone(), &mismatch)
            .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");

        // 同 verdict_id、不同 request_id → verdict_id 唯一约束拒绝且不多写
        let err = fx
            .submit(&step_id, "V-R5-REPLAY-1", "r5-replay-req-2", "blind_first_pass", "pass", "")
            .unwrap_err();
        assert_eq!(err.code, "E_VERDICT_ID_REUSE_MISMATCH");

        // 新 verdict_id、旧 request_id（params 其余相同）→ request 复用拒绝
        let err = fx
            .submit(&step_id, "V-R5-REPLAY-2", "r5-replay-req-1", "blind_first_pass", "pass", "")
            .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");

        assert_eq!(fx.count_verdicts(), 1, "冲突不得多写 verdict");
        assert_eq!(fx.count_submitted_events(), 1, "冲突不得多写事件");
        let res = fx.events();
        assert_eq!(res["verdict_summaries"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn test_r5_legacy_verdict_ledger_only_and_handoff_linkage() {
        // AC-R5-3/4：历史 verdict（无事件行）ledger_only 显式留空不猜；handoff
        // 仅按 source_verdict_id 精确关联；缺失/歧义/上下文不匹配/跨任务均显式。
        let fx = r5_verdict_fixture("T-R5-LINK", 1);
        fx.insert_legacy_verdict("V-R5-LINK-AMB", "snap-amb", "pass");
        fx.insert_legacy_verdict("V-R5-LINK-CTX", "snap-ctx", "pass");
        fx.insert_legacy_verdict("V-R5-LINK-OK", "snap-ok", "pass");

        // 歧义：同一 verdict 两条同上下文匹配 handoff → ambiguous，不猜
        fx.insert_handoff_event(
            900,
            serde_json::json!({
                "task_id": "T-R5-LINK", "outcome": "reviewer_pass",
                "source_verdict_id": "V-R5-LINK-AMB", "snapshot_id": "snap-amb",
            }),
        );
        fx.insert_handoff_event(
            901,
            serde_json::json!({
                "task_id": "T-R5-LINK", "outcome": "reviewer_pass",
                "source_verdict_id": "V-R5-LINK-AMB", "snapshot_id": "snap-amb",
            }),
        );
        // 上下文不匹配：双方 snapshot_id 均非空且不一致 → 不关联并显式标识
        fx.insert_handoff_event(
            902,
            serde_json::json!({
                "task_id": "T-R5-LINK", "outcome": "reviewer_pass",
                "source_verdict_id": "V-R5-LINK-CTX", "snapshot_id": "snap-other",
            }),
        );
        // 真实可关联：恰好一条且上下文一致
        fx.insert_handoff_event(
            903,
            serde_json::json!({
                "task_id": "T-R5-LINK", "outcome": "reviewer_pass",
                "source_verdict_id": "V-R5-LINK-OK", "snapshot_id": "snap-ok",
            }),
        );
        // 跨任务 verdict_id 引用：本任务事件流中出现，但无对应摘要，不泄露
        fx.insert_handoff_event(
            904,
            serde_json::json!({
                "task_id": "T-R5-LINK", "outcome": "reviewer_pass",
                "source_verdict_id": "V-R5-OTHER-TASK", "snapshot_id": "snap-x",
            }),
        );

        let res = fx.events();
        let summaries = res["verdict_summaries"].as_array().unwrap();
        assert_eq!(summaries.len(), 3, "每 verdict 恰一摘要");
        let by_id = |vid: &str| {
            summaries
                .iter()
                .find(|s| s["verdict_id"] == vid)
                .unwrap_or_else(|| panic!("missing summary {}", vid))
        };
        let amb = by_id("V-R5-LINK-AMB");
        assert_eq!(amb["ledger_only"], true);
        assert_eq!(amb["handoff_ambiguous"], true, "歧义显式标识");
        assert_eq!(amb["handoff_event_id"], "", "歧义时不猜交接事件");
        assert_eq!(amb["handoff_context_mismatch"], false);
        let ctx = by_id("V-R5-LINK-CTX");
        assert_eq!(ctx["handoff_context_mismatch"], true, "上下文不匹配显式标识");
        assert_eq!(ctx["handoff_event_id"], "", "上下文不匹配不关联");
        let ok = by_id("V-R5-LINK-OK");
        assert_eq!(ok["ledger_only"], true);
        assert_eq!(ok["handoff_ambiguous"], false);
        assert_eq!(ok["handoff_context_mismatch"], false);
        assert_ne!(ok["handoff_event_id"], "", "唯一可验证来源精确关联");
        // 摘要里没有跨任务 verdict 的条目
        assert!(summaries.iter().all(|s| s["verdict_id"] != "V-R5-OTHER-TASK"));
        // 缺 handoff 的 verdict 不受影响（无 handoff 字段非空即真实关联）
        assert_eq!(fx.count_submitted_events(), 0, "本用例无新提交，无 verdict_submitted");
    }

    #[test]
    fn test_r5_multiple_verdicts_distinct_linkage_and_sensitive_fields() {
        // AC-R5-6：同任务多 verdict（跨步骤、修订）各自关联真实提交事件；
        // 摘要仅含白名单字段，不复制 findings/attestation/clause_results/完整身份。
        let fx = r5_verdict_fixture("T-R5-MULTI", 2);
        assert_eq!(fx.step_ids.len(), 2);
        let step0 = fx.step_ids[0].clone();
        let step1 = fx.step_ids[1].clone();
        let first = fx
            .submit(&step0, "V-R5-MULTI-1", "r5-multi-req-1", "blind_first_pass", "pass", "")
            .unwrap();
        assert_eq!(first["replayed"], false);
        let second = fx
            .submit(
                &step1,
                "V-R5-MULTI-2",
                "r5-multi-req-2",
                "post_reveal_amendment",
                "block",
                "V-R5-MULTI-1",
            )
            .unwrap();
        assert_eq!(second["replayed"], false);

        assert_eq!(fx.count_verdicts(), 2);
        assert_eq!(fx.count_submitted_events(), 2, "两次真实新提交恰两条事件");
        let res = fx.events();
        let evs: Vec<&Value> = res["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["reason_code"] == "verdict_submitted")
            .collect();
        assert_eq!(evs.len(), 2);
        // 事件按 monotonic_seq 升序且 seq 递增
        let seqs: Vec<i64> = evs
            .iter()
            .map(|e| e["monotonic_seq"].as_i64().unwrap())
            .collect();
        assert!(seqs[0] < seqs[1], "事件排序保持 monotonic_seq 升序");
        // 两条摘要各自关联自己的事件（跨步骤不串链）
        let summaries = res["verdict_summaries"].as_array().unwrap();
        assert_eq!(summaries.len(), 2);
        let s1 = summaries
            .iter()
            .find(|s| s["verdict_id"] == "V-R5-MULTI-1")
            .unwrap();
        let s2 = summaries
            .iter()
            .find(|s| s["verdict_id"] == "V-R5-MULTI-2")
            .unwrap();
        assert_eq!(s1["step_id"], step0);
        assert_eq!(s1["phase"], "blind_first_pass");
        assert_eq!(s1["overall"], "pass");
        assert_eq!(s1["ledger_only"], false);
        assert_eq!(s1["submission_event_id"], evs[0]["event_id"].as_i64().unwrap().to_string());
        assert_eq!(s2["step_id"], step1);
        assert_eq!(s2["phase"], "post_reveal_amendment");
        assert_eq!(s2["overall"], "block");
        assert_eq!(s2["amendment_ref"], "V-R5-MULTI-1", "修订来源保留");
        assert_eq!(s2["ledger_only"], false);
        assert_eq!(s2["submission_event_id"], evs[1]["event_id"].as_i64().unwrap().to_string());
        assert_ne!(s1["submission_event_id"], s2["submission_event_id"]);
        // reviewer 标识两次一致（同一 reviewer 会话）
        assert_eq!(s1["reviewer"]["agent_id"], "agent-r5-reviewer");
        assert_eq!(s2["reviewer"]["agent_id"], "agent-r5-reviewer");
        // 敏感字段过滤：摘要键集合恰为白名单，无 findings/attestation/clause_results/身份材料
        let allowed_keys = [
            "verdict_id",
            "step_id",
            "phase",
            "overall",
            "amendment_ref",
            "submitted_at",
            "reviewer",
            "snapshot_id",
            "ledger_only",
            "submission_event_id",
            "submission_ambiguous",
            "handoff_event_id",
            "handoff_event_ids",
            "handoff_ambiguous",
            "handoff_context_mismatch",
            "source",
        ];
        for s in summaries {
            let keys: Vec<String> = s.as_object().unwrap().keys().cloned().collect();
            assert_eq!(
                keys.len(),
                allowed_keys.len(),
                "摘要字段必须恰为白名单：{:?}",
                keys
            );
            for k in allowed_keys {
                assert!(
                    s.as_object().unwrap().contains_key(k),
                    "缺少白名单字段 {}",
                    k
                );
            }
            assert!(s.get("findings").is_none());
            assert!(s.get("attestation").is_none());
            assert!(s.get("clause_results").is_none());
            assert!(s.get("identity").is_none());
            assert!(s.get("role_contract").is_none());
        }
        // reviewer 仅最小标识（agent_id/session_id/role），无 model_id 等材料
        let reviewer_keys: Vec<String> = s1["reviewer"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(reviewer_keys, vec!["agent_id", "session_id", "role"]);
    }
// ===========================================================================
// REQ15-GOVHANDOFF-R2（T-1797389569363-54e74f60）交接证据归档与钉扎同域测试
// （AC-R2-1..6）：report/handoff 正例钉扎、裸相对名/越界/绝对路径拒绝、
// 哈希漂移拒绝、精确重放幂等与异载荷拒绝、显式改版追加（旧版保留+审计）、
// 归档冲突与路径别名、移除候选副本后 R1 apply 读归档复算、归档漂移 apply
// 拒绝、grace legacy envelope 与界线后 report 钉扎。
// ===========================================================================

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
    // 裸相对名：只在可信根下解析（不得从 daemon cwd 或任意位置解析）
    let err = store.handle_task_handoff(peer.clone(), &base).unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_MISSING",
        "裸相对名脱离可信根上下文即拒绝"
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
    let evidence_abs = _dir.path().join("evidence").join("r2").join("round.md");
    std::fs::write(&evidence_abs, b"replaced before replay").unwrap();
    let err = store.handle_task_handoff(peer, &handoff).unwrap_err();
    assert_eq!(
        err.code, "E_REVIEW_EVIDENCE_HASH_MISMATCH",
        "精确重放重新校验，核验期间替换即拒绝（声明与实物不符）"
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
    let err = store.handle_task_handoff(peer.clone(), &handoff).unwrap_err();
    assert_eq!(
        err.code, "E_EVIDENCE_ARCHIVE_CONFLICT",
        "归档已存在且字节不符（不可覆盖）"
    );
    assert_eq!(r2exec_pin_count(&store, "T-R2-ARCH"), 0, "冲突零钉扎");
    let archive_abs = _dir
        .path()
        .join("evidence-archive")
        .join("T-R2-ARCH")
        .join("v1")
        .join("evidence")
        .join("r2")
        .join("round.md");
    std::fs::write(&archive_abs, b"controlled evidence bytes v1").unwrap();
    let res = store.handle_task_handoff(peer.clone(), &handoff).unwrap();
    assert_eq!(res["replayed"], false, "同内容归档幂等放行");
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
