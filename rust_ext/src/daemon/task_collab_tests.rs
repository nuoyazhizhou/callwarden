//! task_collab 测试模块入口。

use super::*;

#[path = "task_collab_test_support.rs"]
mod support;
#[path = "task_collab_tests_core.rs"]
mod core;
#[path = "task_collab_tests_evidence_pin.rs"]
mod evidence_pin;
#[path = "task_collab_tests_evidence_pin_cases.rs"]
mod evidence_pin_cases;
#[path = "task_collab_tests_lease.rs"]
mod lease;
#[path = "task_collab_tests_governance.rs"]
mod governance;
#[path = "task_collab_tests_p0l_repair.rs"]
mod p0l_repair;
#[path = "task_collab_tests_projection.rs"]
mod projection;
#[path = "task_collab_tests_prerequisites.rs"]
mod prerequisites;
#[path = "task_collab_tests_parent_create.rs"]
mod parent_create;
#[path = "task_collab_tests_ws_authority.rs"]
mod ws_authority;
#[path = "task_collab_tests_owner_acl.rs"]
mod owner_acl;
#[path = "task_collab_tests_bridge.rs"]
mod bridge;
#[path = "task_collab_tests_verdict_compat.rs"]
mod verdict_compat;
#[path = "task_collab_tests_cascade.rs"]
mod cascade;
#[path = "task_collab_tests_verdict_gate.rs"]
mod verdict_gate;
#[path = "task_collab_tests_gate.rs"]
mod gate;
#[path = "task_collab_tests_receipt_proof.rs"] mod receipt_proof;

/// B5a-T（AC-B5a-T）：承接 B5a Reviewer F1，补齐 adjudicator_accepted 步骤归属
/// 与零写入回归。经真实 `handle_task_handoff` 路径，在权限、租约、fencing、
/// identity、verdict、reviewer_pass provenance 与 envelope 全部合法的前提下，
/// 逐个验证双向及真实性步骤错配精确返回 E_HANDOFF_STEP_REQUIRED 且整库零写入；
/// 正例覆盖有步骤合法步骤与无步骤 null 及成功重放零增量；保留
/// adjudicator_returned 的 E_REMEDIATION_VERDICT_STEP_MISMATCH 语义。
#[cfg(test)]
mod handoff_step_guard {
    use super::support::*;
    use super::*;
    use std::collections::BTreeMap;

    const SNAPSHOT_TABLES: &[&str] = &[
        "tasks",
        "task_steps",
        "task_events",
        "task_assignments",
        "task_operation_ledger",
        "task_verdict_events",
        "task_evidence_events",
        "task_leases",
        "task_lease_events",
        "task_role_view_events",
        "change_audit",
        "task_quality_findings",
        "audit_chain",
    ];
    const VOLATILE_COLUMNS: &[&str] = &[
        "created_at",
        "updated_at",
        "applied_at",
        "closed_at",
        "completed_at",
        "timestamp",
        "authoritative_timestamp",
        "authoritative_created_at",
        "event_at",
        "acquired_at",
        "renewed_at",
        "expires_at",
        "released_at",
        "decided_at",
    ];

    fn cell(row: &rusqlite::Row<'_>, idx: usize) -> serde_json::Value {
        match row.get_ref(idx) {
            Ok(rusqlite::types::ValueRef::Null) => Value::Null,
            Ok(rusqlite::types::ValueRef::Integer(n)) => Value::Number(n.into()),
            Ok(rusqlite::types::ValueRef::Real(f)) => {
                serde_json::Number::from_f64(f)
                    .map(Value::Number)
                    .unwrap_or(Value::Null)
            }
            Ok(rusqlite::types::ValueRef::Text(t)) => {
                Value::String(String::from_utf8_lossy(t).to_string())
            }
            Ok(rusqlite::types::ValueRef::Blob(b)) => Value::String(hex::encode(b)),
            Err(_) => Value::Null,
        }
    }

    /// 全量任务域快照：任务行、步骤（含 fix_defect 整改记录）、交接事件、
    /// 派工完成记录、ledger、verdict/evidence 与租约审计全部纳入零写入比对。
    fn snapshot_db(store: &TaskCollabStore) -> BTreeMap<String, Vec<Value>> {
        let conn = store.conn.lock().unwrap();
        let mut out = BTreeMap::new();
        for table in SNAPSHOT_TABLES {
            let exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |r| r.get(0),
                )
                .unwrap();
            if exists == 0 {
                continue;
            }
            let sql = format!("SELECT * FROM {} ORDER BY rowid", table);
            let mut stmt = conn.prepare(&sql).unwrap();
            let column_count = stmt.column_count();
            let column_names: Vec<String> = (0..column_count)
                .map(|idx| stmt.column_name(idx).unwrap_or("?").to_string())
                .collect();
            let mut rows = stmt.query([]).unwrap();
            let mut collected: Vec<Value> = Vec::new();
            while let Some(row) = rows.next().unwrap() {
                let mut obj = serde_json::Map::new();
                for (idx, name) in column_names.iter().enumerate() {
                    obj.insert(name.clone(), cell(row, idx));
                }
                collected.push(Value::Object(obj));
            }
            out.insert((*table).to_string(), collected);
        }
        out
    }

    fn assert_zero_write(
        before: &BTreeMap<String, Vec<Value>>,
        after: &BTreeMap<String, Vec<Value>>,
        label: &str,
    ) {
        assert_eq!(
            before.keys().collect::<Vec<_>>(),
            after.keys().collect::<Vec<_>>(),
            "{}: 快照表集合漂移",
            label
        );
        for (table, before_rows) in before {
            let after_rows = &after[table];
            assert_eq!(
                before_rows.len(),
                after_rows.len(),
                "{}: {} 行数漂移",
                label,
                table
            );
            for (idx, (b, a)) in before_rows.iter().zip(after_rows.iter()).enumerate() {
                if b == a {
                    continue;
                }
                let mut drift = Vec::new();
                if let (Some(bm), Some(am)) = (b.as_object(), a.as_object()) {
                    for (k, bv) in bm {
                        if am.get(k) != Some(bv) {
                            drift.push((k.clone(), bv.clone(), am.get(k).cloned()));
                        }
                    }
                    let non_volatile: Vec<_> = drift
                        .iter()
                        .filter(|(k, _, _)| !VOLATILE_COLUMNS.contains(&k.as_str()))
                        .collect();
                    assert!(
                        non_volatile.is_empty(),
                        "{}: {} row {} 非挂钟字段漂移: {:?}",
                        label,
                        table,
                        idx,
                        non_volatile
                    );
                } else {
                    panic!("{}: {} row {} 结构漂移", label, table, idx);
                }
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn review_contract_bindings(
        store: &TaskCollabStore,
        task_id: &str,
    ) -> (String, i64, String, String, i64, String) {
        let conn = store.conn.lock().unwrap();
        let (contract_id, contract_revision, contract_hash): (String, i64, String) = conn
            .query_row(
                "SELECT contract_id, revision, contract_hash FROM task_contract_revisions
                 WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
                params![task_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        let row: (String, i64, String, String, String, String, String, String, String, String, String, String, String, String, String) = conn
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
            contract_id,
            contract_revision,
            contract_hash,
            payload["contract_id"].as_str().unwrap().to_string(),
            payload["revision"].as_i64().unwrap(),
            format!("sha256:{}", sha256_hex(payload.to_string().as_bytes())),
        )
    }

    fn review_roles() -> serde_json::Value {
        serde_json::json!([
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
        ])
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        store: TaskCollabStore,
        peer: PeerCredential,
        task_id: String,
        step_id: Option<String>,
        reviewer_identity: Value,
        adjudicator_identity: Value,
        reviewer_lease: Value,
        adjudicator_lease: Value,
        reviewer_pass_request_id: String,
        evidence_path: String,
        evidence_hash: String,
    }

    impl Fixture {
        fn new(task_id: &str, stepful: bool) -> Self {
            let (_dir, db_path) = temp_db();
            let store = TaskCollabStore::new(&db_path)
                .unwrap()
                .with_clock(Arc::new(AuthoritativeClock::new()));
            let peer = PeerCredential::new_unix(1000, 1000, 1234);
            seed_workspace(&store);

            let slug = task_id.to_lowercase();
            let reviewer_agent = format!("agent-{}-rev", slug);
            let reviewer_inst = format!("{}-rev-inst", slug);
            let reviewer_sess = format!("{}-rev-sess", slug);
            let adjudicator_agent = format!("agent-{}-adj", slug);
            let adjudicator_inst = format!("{}-adj-inst", slug);
            let adjudicator_sess = format!("{}-adj-sess", slug);
            register_agent_with_identity(
                &store,
                &peer,
                &reviewer_agent,
                &reviewer_inst,
                &reviewer_sess,
                "independent_reviewer",
            );
            register_agent_with_identity(
                &store,
                &peer,
                &adjudicator_agent,
                &adjudicator_inst,
                &adjudicator_sess,
                "adjudicator",
            );
            let reviewer_identity = serde_json::json!({
                "agent_id": reviewer_agent,
                "agent_instance_id": reviewer_inst,
                "client_id": "trae",
                "model_id": "claude-test",
                "session_id": reviewer_sess,
                "role": "independent_reviewer",
            });
            let adjudicator_identity = serde_json::json!({
                "agent_id": adjudicator_agent,
                "agent_instance_id": adjudicator_inst,
                "client_id": "trae",
                "model_id": "model-adjudicator",
                "session_id": adjudicator_sess,
                "role": "adjudicator",
            });

            let mut create = serde_json::json!({
                "workspace_id": 1,
                "workspace_instance_id": "ws-inst-test",
                "task_id": task_id,
                "title": format!("handoff step guard {}", task_id),
                "identity_policy": "legacy_identity_v1",
                "role_contracts": review_roles(),
            });
            if stepful {
                create["steps"] = serde_json::json!([{"action": "review", "target_file": "a.rs"}]);
            }
            store.handle_task_create(peer.clone(), &create).unwrap();

            let step_id = {
                let conn = store.conn.lock().unwrap();
                conn.execute(
                    "UPDATE tasks SET status = 'review' WHERE id = ?1",
                    params![task_id],
                )
                .unwrap();
                let count: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1",
                        params![task_id],
                        |r| r.get(0),
                    )
                    .unwrap();
                if stepful {
                    assert_eq!(count, 1, "stepful 夹具必须恰有 1 个真实步骤");
                    let sid: String = conn
                        .query_row(
                            "SELECT id FROM task_steps WHERE task_id = ?1 LIMIT 1",
                            params![task_id],
                            |r| r.get(0),
                        )
                        .unwrap();
                    Some(sid)
                } else {
                    assert_eq!(count, 0, "stepless 夹具必须是 0 步骤任务");
                    None
                }
            };

            let (contract_id, contract_revision, contract_hash, rc_id, rc_rev, rc_hash) =
                review_contract_bindings(&store, task_id);
            let reviewer_lease = store
                .handle_lease_acquire(
                    peer.clone(),
                    &serde_json::json!({
                        "task_id": task_id,
                        "role": "reviewer",
                        "identity": reviewer_identity,
                    }),
                )
                .unwrap();
            let verdict_step = match &step_id {
                Some(id) => Value::String(id.clone()),
                None => Value::Null,
            };
            store
                .handle_verdict_submit(
                    peer.clone(),
                    &serde_json::json!({
                        "task_id": task_id,
                        "step_id": verdict_step,
                        "contract_id": contract_id,
                        "contract_revision": contract_revision,
                        "contract_hash": contract_hash,
                        "role_contract_id": rc_id,
                        "role_contract_revision": rc_rev,
                        "role_contract_hash": rc_hash,
                        "phase": "blind_first_pass",
                        "view_manifest_hash": "sha256:view",
                        "snapshot_id": format!("snapshot-{}", slug),
                        "clause_results": [{"clause_id": "C1", "decision": "pass"}],
                        "findings": [],
                        "overall": "pass",
                        "attestation": format!("handoff step guard verdict {}", task_id),
                        "request_id": format!("{}-verdict-1", slug),
                        "identity": reviewer_identity,
                        "lease_token": reviewer_lease["token"],
                        "fencing_counter": reviewer_lease["fencing_counter"],
                    }),
                )
                .unwrap();

            let reviewer_pass_request_id = format!("{}-rev-pass-1", slug);
            let evidence_path = format!("evidence/handoff-step-guard/{}.md", slug);
            let evidence_hash = format!("sha256:evidence-{}", slug);
            let pass = store
                .handle_task_handoff(
                    peer.clone(),
                    &serde_json::json!({
                        "task_id": task_id,
                        "from_role": "reviewer",
                        "outcome": "reviewer_pass",
                        "next_role": "adjudicator",
                        "next_action": "提交裁决",
                        "reason": "legitimate reviewer pass precondition for step guard",
                        "independence_requirement": "required",
                        "request_id": reviewer_pass_request_id,
                        "step_id": verdict_step,
                        "report_request_id": format!("{}-rev-report", slug),
                        "evidence_path": evidence_path,
                        "evidence_hash": evidence_hash,
                        "identity": reviewer_identity,
                        "lease_token": reviewer_lease["token"],
                        "fencing_counter": reviewer_lease["fencing_counter"],
                    }),
                )
                .unwrap();
            assert_eq!(pass["replayed"], false);

            let adjudicator_lease = store
                .handle_lease_acquire(
                    peer.clone(),
                    &serde_json::json!({
                        "task_id": task_id,
                        "role": "adjudicator",
                        "identity": adjudicator_identity,
                    }),
                )
                .unwrap();

            Fixture {
                _dir,
                store,
                peer,
                task_id: task_id.to_string(),
                step_id,
                reviewer_identity,
                adjudicator_identity,
                reviewer_lease,
                adjudicator_lease,
                reviewer_pass_request_id,
                evidence_path,
                evidence_hash,
            }
        }

        /// 在同一隔离临时库中另建一个有步骤任务，供跨任务步骤归属反例引用。
        fn create_stepful_task_in_same_db(&self, task_id: &str) -> String {
            self.store
                .handle_task_create(
                    self.peer.clone(),
                    &serde_json::json!({
                        "workspace_id": 1,
                        "workspace_instance_id": "ws-inst-test",
                        "task_id": task_id,
                        "title": format!("foreign task for {}", self.task_id),
                        "identity_policy": "legacy_identity_v1",
                        "role_contracts": review_roles(),
                        "steps": [{"action": "review", "target_file": "b.rs"}],
                    }),
                )
                .unwrap();
            let conn = self.store.conn.lock().unwrap();
            let sid: String = conn
                .query_row(
                    "SELECT id FROM task_steps WHERE task_id = ?1 LIMIT 1",
                    params![task_id],
                    |r| r.get(0),
                )
                .unwrap();
            sid
        }

        fn accepted_params(&self, request_id: &str, step_id: Value) -> Value {
            serde_json::json!({
                "task_id": self.task_id,
                "from_role": "adjudicator",
                "outcome": "adjudicator_accepted",
                "next_role": "complete",
                "next_action": "任务收口",
                "reason": "B5a-T adjudicator accepted step ownership verification",
                "independence_requirement": "not_applicable",
                "request_id": request_id,
                "step_id": step_id,
                "report_request_id": format!("{}-adj-report", self.task_id.to_lowercase()),
                "evidence_path": self.evidence_path,
                "evidence_hash": self.evidence_hash,
                "identity": self.adjudicator_identity,
                "lease_token": self.adjudicator_lease["token"],
                "fencing_counter": self.adjudicator_lease["fencing_counter"],
            })
        }

        fn reject_accepted(&self, label: &str, step_id: Value) {
            let before = snapshot_db(&self.store);
            let params = self.accepted_params(&format!("{}-req", label), step_id);
            let err = self
                .store
                .handle_task_handoff(self.peer.clone(), &params)
                .unwrap_err();
            assert_eq!(
                err.code, "E_HANDOFF_STEP_REQUIRED",
                "{}: 必须精确返回 E_HANDOFF_STEP_REQUIRED，实际 {:?}",
                label, err
            );
            let after = snapshot_db(&self.store);
            assert_zero_write(&before, &after, label);
        }

        fn accept_and_replay(&self, label: &str, step_id: Value) -> Value {
            let params = self.accepted_params(&format!("{}-req", label), step_id);
            let first = self
                .store
                .handle_task_handoff(self.peer.clone(), &params)
                .unwrap();
            assert_eq!(first["replayed"], false, "{}: 首次 handoff 不得为重放", label);
            let before_replay = snapshot_db(&self.store);
            let replay = self
                .store
                .handle_task_handoff(self.peer.clone(), &params)
                .unwrap();
            assert_eq!(replay["replayed"], true, "{}: 相同请求必须识别为重放", label);
            assert_eq!(replay["event_id"], first["event_id"], "{}: 重放 event_id 漂移", label);
            assert_eq!(replay["status"], first["status"], "{}: 重放 status 漂移", label);
            let after_replay = snapshot_db(&self.store);
            assert_zero_write(&before_replay, &after_replay, &format!("{}-replay", label));
            first
        }
    }

    #[test]
    fn stepful_accepted_null_step_rejected_with_zero_writes() {
        let f = Fixture::new("T-B5AT-GUARD-NULL", true);
        assert!(f.step_id.is_some());
        f.reject_accepted("stepful_accepted_null_step", Value::Null);
    }

    #[test]
    fn stepful_accepted_nonexistent_step_rejected_with_zero_writes() {
        let f = Fixture::new("T-B5AT-GUARD-MISSING", true);
        f.reject_accepted(
            "stepful_accepted_nonexistent_step",
            Value::String("S-B5AT-NONEXISTENT-STEP".to_string()),
        );
    }

    #[test]
    fn stepful_accepted_foreign_task_step_rejected_with_zero_writes() {
        let f = Fixture::new("T-B5AT-GUARD-FOREIGN", true);
        let other_id = "T-B5AT-GUARD-FOREIGN-OTHER";
        let foreign_step = f.create_stepful_task_in_same_db(other_id);
        assert_ne!(foreign_step, f.step_id.as_ref().unwrap().clone());
        // 同库同时存在两个任务的真实步骤，验证绑定归属而非仅“非空/存在”。
        let conn = f.store.conn.lock().unwrap();
        let foreign_in_db: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1 AND id = ?2",
                params![other_id, foreign_step],
                |r| r.get(0),
            )
            .unwrap();
        drop(conn);
        assert_eq!(foreign_in_db, 1, "对照步骤必须是另一任务的真实步骤");
        f.reject_accepted(
            "stepful_accepted_foreign_task_step",
            Value::String(foreign_step),
        );
    }

    #[test]
    fn stepless_accepted_nonempty_step_rejected_with_zero_writes() {
        let f = Fixture::new("T-B5AT-GUARD-STELESS", false);
        assert!(f.step_id.is_none());
        f.reject_accepted(
            "stepless_accepted_nonempty_step",
            Value::String("S-B5AT-FORGED-STEP".to_string()),
        );
    }

    #[test]
    fn stepful_accepted_real_step_succeeds_and_replay_is_zero_increment() {
        let f = Fixture::new("T-B5AT-GUARD-POS-STEPFUL", true);
        let step_id = f.step_id.as_ref().unwrap().clone();
        let first = f.accept_and_replay(
            "stepful_accepted_real_step",
            Value::String(step_id.clone()),
        );
        let event_id = first["event_id"].as_i64().unwrap();
        let (reason_code, reason): (String, String) = {
            let conn = f.store.conn.lock().unwrap();
            conn.query_row(
                "SELECT reason_code, reason FROM task_events WHERE event_id = ?1 AND task_id = ?2",
                params![event_id, f.task_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(reason_code, "handoff_structured");
        let receipt: Value = serde_json::from_str(&reason).unwrap();
        assert_eq!(receipt["outcome"], "adjudicator_accepted");
        assert_eq!(
            receipt["step_id"],
            Value::String(step_id.clone()),
            "accept 事件回执必须绑定当前任务真实步骤"
        );
    }

    #[test]
    fn stepless_accepted_null_succeeds_and_replay_is_zero_increment() {
        let f = Fixture::new("T-B5AT-GUARD-POS-STELESS", false);
        assert!(f.step_id.is_none());
        let first = f.accept_and_replay("stepless_accepted_null", Value::Null);
        let event_id = first["event_id"].as_i64().unwrap();
        let (reason_code, reason): (String, String) = {
            let conn = f.store.conn.lock().unwrap();
            conn.query_row(
                "SELECT reason_code, reason FROM task_events WHERE event_id = ?1 AND task_id = ?2",
                params![event_id, f.task_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(reason_code, "handoff_structured");
        let receipt: Value = serde_json::from_str(&reason).unwrap();
        assert_eq!(receipt["outcome"], "adjudicator_accepted");
        assert_eq!(
            receipt["step_id"], Value::Null,
            "stepless accept 事件回执必须保持 task-level 空步骤"
        );
    }

    #[test]
    fn stepful_returned_null_preserves_verdict_step_mismatch() {
        let f = Fixture::new("T-B5AT-GUARD-RETURN-MISMATCH", true);
        let before = snapshot_db(&f.store);
        let params = serde_json::json!({
            "task_id": f.task_id,
            "from_role": "adjudicator",
            "outcome": "adjudicator_returned",
            "next_role": "executor",
            "next_action": "原地整改",
            "reason": "preserve adjudicator_returned mismatch semantics",
            "independence_requirement": "not_required",
            "request_id": "stepful_returned_null_mismatch-req",
            "step_id": Value::Null,
            "report_request_id": format!("{}-adj-report", f.task_id.to_lowercase()),
            "evidence_path": f.evidence_path,
            "evidence_hash": f.evidence_hash,
            "identity": f.adjudicator_identity,
            "lease_token": f.adjudicator_lease["token"],
            "fencing_counter": f.adjudicator_lease["fencing_counter"],
        });
        let err = f
            .store
            .handle_task_handoff(f.peer.clone(), &params)
            .unwrap_err();
        assert_eq!(err.code, "E_REMEDIATION_VERDICT_STEP_MISMATCH");
        let after = snapshot_db(&f.store);
        assert_zero_write(&before, &after, "stepful_returned_null_mismatch");
    }

    #[test]
    fn foreign_remediation_step_rejected_preserves_remediation_record() {
        let f = Fixture::new("T-B5AT-GUARD-REMED", true);
        let companion_id = "T-B5AT-GUARD-REMED-COMPANION";
        f.store
            .handle_task_create(
                f.peer.clone(),
                &serde_json::json!({
                    "workspace_id": 1,
                    "workspace_instance_id": "ws-inst-test",
                    "task_id": companion_id,
                    "title": "stepless companion producing fix_defect remediation",
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": review_roles(),
                }),
            )
            .unwrap();
        {
            let conn = f.store.conn.lock().unwrap();
            conn.execute(
                "UPDATE tasks SET status = 'review' WHERE id = ?1",
                params![companion_id],
            )
            .unwrap();
        }
        let (contract_id, contract_revision, contract_hash, rc_id, rc_rev, rc_hash) =
            review_contract_bindings(&f.store, companion_id);
        let comp_rev_lease = f
            .store
            .handle_lease_acquire(
                f.peer.clone(),
                &serde_json::json!({
                    "task_id": companion_id,
                    "role": "reviewer",
                    "identity": f.reviewer_identity,
                }),
            )
            .unwrap();
        f.store
            .handle_verdict_submit(
                f.peer.clone(),
                &serde_json::json!({
                    "task_id": companion_id,
                    "step_id": Value::Null,
                    "contract_id": contract_id,
                    "contract_revision": contract_revision,
                    "contract_hash": contract_hash,
                    "role_contract_id": rc_id,
                    "role_contract_revision": rc_rev,
                    "role_contract_hash": rc_hash,
                    "phase": "blind_first_pass",
                    "view_manifest_hash": "sha256:view",
                    "snapshot_id": "snapshot-b5at-remed-companion",
                    "clause_results": [{"clause_id": "C1", "decision": "pass"}],
                    "findings": [],
                    "overall": "pass",
                    "attestation": "companion stepless pass",
                    "request_id": "b5at-remed-companion-verdict-1",
                    "identity": f.reviewer_identity,
                    "lease_token": comp_rev_lease["token"],
                    "fencing_counter": comp_rev_lease["fencing_counter"],
                }),
            )
            .unwrap();
        let comp_pass = f
            .store
            .handle_task_handoff(
                f.peer.clone(),
                &serde_json::json!({
                    "task_id": companion_id,
                    "from_role": "reviewer",
                    "outcome": "reviewer_pass",
                    "next_role": "adjudicator",
                    "next_action": "提交裁决",
                    "reason": "companion reviewer pass",
                    "independence_requirement": "required",
                    "request_id": "b5at-remed-companion-pass-1",
                    "step_id": Value::Null,
                    "report_request_id": "b5at-remed-companion-rev-report",
                    "evidence_path": "evidence/b5at-remed/companion.md",
                    "evidence_hash": "sha256:companion-pass",
                    "identity": f.reviewer_identity,
                    "lease_token": comp_rev_lease["token"],
                    "fencing_counter": comp_rev_lease["fencing_counter"],
                }),
            )
            .unwrap();
        assert_eq!(comp_pass["replayed"], false);
        let comp_adj_lease = f
            .store
            .handle_lease_acquire(
                f.peer.clone(),
                &serde_json::json!({
                    "task_id": companion_id,
                    "role": "adjudicator",
                    "identity": f.adjudicator_identity,
                }),
            )
            .unwrap();
        let returned = f
            .store
            .handle_task_handoff(
                f.peer.clone(),
                &serde_json::json!({
                    "task_id": companion_id,
                    "from_role": "adjudicator",
                    "outcome": "adjudicator_returned",
                    "next_role": "executor",
                    "next_action": "原地整改",
                    "reason": "produce real fix_defect remediation step",
                    "independence_requirement": "not_required",
                    "request_id": "b5at-remed-companion-return-1",
                    "step_id": Value::Null,
                    "report_request_id": "b5at-remed-companion-adj-report",
                    "evidence_path": "evidence/b5at-remed/companion-return.md",
                    "evidence_hash": "sha256:companion-return",
                    "identity": f.adjudicator_identity,
                    "lease_token": comp_adj_lease["token"],
                    "fencing_counter": comp_adj_lease["fencing_counter"],
                }),
            )
            .unwrap();
        let remediation_step_id = returned["remediation_step_id"]
            .as_str()
            .expect("companion 必须产出 fix_defect 整改步骤")
            .to_string();
        {
            let conn = f.store.conn.lock().unwrap();
            let action: String = conn
                .query_row(
                    "SELECT action FROM task_steps WHERE task_id = ?1 AND id = ?2",
                    params![companion_id, remediation_step_id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(action, "fix_defect");
        }
        f.reject_accepted(
            "foreign_remediation_step_rejected",
            Value::String(remediation_step_id),
        );
    }
}
