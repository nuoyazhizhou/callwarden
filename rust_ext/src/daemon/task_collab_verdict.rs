//! Reviewer verdict 领域：Evidence Gate 后的 verdict ledger 追加。
//! 保留原有 contract、identity、evidence 和事务校验语义。

use super::*;

impl TaskCollabStore {
    pub fn handle_verdict_submit(
        &self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let required = |name: &str| -> Result<&str, DaemonRpcError> {
            params
                .get(name)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| DaemonRpcError::invalid_params(format!("缺少 {}", name)))
        };
        let task_id = required("task_id")?;
        // REQ-GOV-STEPLESS-VERDICT（T-1796177372737-cf978330）：0 步骤任务的
        // task-level verdict 以 step_id=null/缺省表示，不允许为凑校验伪造 step id。
        // 是否放行由事务内 task_steps 计数决定（见下方 stepless 分支），此处仅解析。
        let step_id = params
            .get("step_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        let contract_id = required("contract_id")?;
        let contract_hash = required("contract_hash")?;
        let role_contract_id = required("role_contract_id")?;
        let role_contract_hash = required("role_contract_hash")?;
        // Pre-snapshot 时代有界兼容（T-1788665370580-83851bf0）：snapshot_id 允许为空，
        // 但仅当事务内证明该任务的事件历史不存在任何非空 snapshot_id（机制引入前的
        // 存量任务，无 snapshot 溯源可引用）；任务历史存在任何非空 snapshot 时仍强制
        // 要求非空 snapshot_id（fail-closed）。禁止 daemon 猜测或生成 snapshot 引用。
        let snapshot_id = params
            .get("snapshot_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        let view_manifest_hash = required("view_manifest_hash")?;
        let request_id = required("request_id")?;
        if request_id
            .chars()
            .any(|c| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.' | ':'))
        {
            return Err(DaemonRpcError::invalid_params(
                "request_id 只能包含 ASCII 字母、数字、-_.:",
            ));
        }
        let contract_revision = params
            .get("contract_revision")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0)
            .ok_or_else(|| DaemonRpcError::invalid_params("contract_revision 必须为正整数"))?;
        let role_contract_revision = params
            .get("role_contract_revision")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0)
            .ok_or_else(|| DaemonRpcError::invalid_params("role_contract_revision 必须为正整数"))?;
        let phase = required("phase")?;
        if !matches!(phase, "blind_first_pass" | "post_reveal_amendment") {
            return Err(DaemonRpcError::new(
                "E_VERDICT_PHASE_INVALID",
                "phase 必须是 blind_first_pass 或 post_reveal_amendment",
            ));
        }
        let overall = required("overall")?;
        if !matches!(overall, "pass" | "block") {
            return Err(DaemonRpcError::new(
                "E_VERDICT_OVERALL_INVALID",
                "overall 必须是 pass 或 block",
            ));
        }
        let attestation = required("attestation")?;
        let amendment_ref = params
            .get("amendment_ref")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if phase == "post_reveal_amendment" && amendment_ref.is_empty() {
            return Err(DaemonRpcError::new(
                "E_VERDICT_AMENDMENT_REF_REQUIRED",
                "post_reveal_amendment 必须引用 sealed verdict",
            ));
        }
        if phase == "blind_first_pass" && !amendment_ref.is_empty() {
            return Err(DaemonRpcError::new(
                "E_VERDICT_AMENDMENT_REF_INVALID",
                "blind_first_pass 不得携带 amendment_ref",
            ));
        }
        let clause_results = params
            .get("clause_results")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        if !clause_results.is_array() {
            return Err(DaemonRpcError::invalid_params(
                "clause_results 必须是 JSON array",
            ));
        }
        let findings = params
            .get("findings")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        if !findings.is_array() {
            return Err(DaemonRpcError::invalid_params("findings 必须是 JSON array"));
        }
        let identity = parse_action_identity(params)?.ok_or_else(|| {
            DaemonRpcError::new(
                "E_IDENTITY_REQUIRED",
                "verdict.submit 必须携带完整 Reviewer identity",
            )
        })?;
        if !matches!(identity.role.as_str(), "reviewer" | "independent_reviewer") {
            return Err(DaemonRpcError::new(
                "E_VERDICT_REVIEWER_ROLE_REQUIRED",
                "verdict.submit 只允许 reviewer/independent_reviewer identity",
            ));
        }
        let (lease_token, fencing_counter) = Self::require_lease_params(params)?;
        // F2-VERDICT-TIME：clock 可用性门禁保留（fail-closed），但时间值不再在
        // 锁前用秒级截断的 clock.now_secs() 采样——改由与界线同一权威时间口径
        // task_now_ts()（未截断浮点秒）在获得写事务后只采一次，消除「同秒界线
        // 后提交被记为界线前 grace」的截断竞态。verdict 行与摘要事件同值，历史行不重写。
        if self.clock.as_ref().is_none() {
            return Err(lease_clock_unavailable("verdict.submit", task_id, "reviewer"));
        }

        let mut conn = self.conn.lock().unwrap();
        let tx = begin_immediate_with_retry(&conn, "verdict")?;
        let submitted_at = task_now_ts();
        // 跨角色独立性门禁（adjudicator-independence-gap 设计 §4.2-2/§9.2 生产接线）：
        // reviewer-role 检查之后、lease/fencing 校验之前，对提交者 agent_id 做历史
        // 独立性判定——即使 lease 由他人合法持有，有本 task implementer 类历史
        // （任意 status 含 released）→ E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE。
        // workspace 缺绑定(None)时按 task_id+agent_id 匹配（设计 §6 legacy 口径）。
        let bound_workspace_id: Option<i64> = tx
            .query_row(
                "SELECT workspace_id FROM task_workspace_bindings WHERE task_id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("task workspace binding 查询失败: {e}"))
            })?;
        if let Some(code) = crate::daemon::task_loop::lifecycle_lease::cross_role_independence_violation(
            &tx,
            bound_workspace_id,
            task_id,
            &identity.agent_id,
            &identity.role,
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("跨角色独立性历史查询失败: {e}"))
        })? {
            return Err(DaemonRpcError::new(
                code,
                format!(
                    "verdict 提交者 agent_id={} 在 task {task_id} 有 implementer 类历史 lease；\
                     同一 agent 不得先实现后评审",
                    identity.agent_id
                ),
            ));
        }
        // Pre-snapshot 时代兼容判定（事务内，fail-closed）：空 snapshot_id 仅在任务
        // 全事件历史零非空 snapshot 时放行；否则维持"缺少 snapshot_id"拒绝。
        if snapshot_id.is_empty() {
            let with_snapshot: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM task_events \
                     WHERE task_id = ?1 AND snapshot_id IS NOT NULL AND snapshot_id != ''",
                    params![task_id],
                    |r| r.get(0),
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("pre-snapshot 时代判定失败: {}", e))
                })?;
            if with_snapshot > 0 {
                return Err(DaemonRpcError::invalid_params(
                    "缺少 snapshot_id（任务事件历史携带 snapshot 溯源，verdict 必须提供一致 snapshot_id）",
                ));
            }
        }
        self.validate_lease_for_mutation(
            &tx,
            task_id,
            "reviewer",
            &lease_token,
            fencing_counter,
            Some(&identity),
        )?;

        let task_status: String = tx
            .query_row(
                "SELECT status FROM tasks WHERE id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .map_err(|_| {
                DaemonRpcError::new("task_not_found", format!("任务不存在: {}", task_id))
            })?;
        if task_status != "review" {
            return Err(DaemonRpcError::new(
                "E_VERDICT_TASK_NOT_IN_REVIEW",
                format!(
                    "任务 {} 当前状态为 {}，不能提交 Reviewer verdict",
                    task_id, task_status
                ),
            ));
        }
        // stepless 分支（REQ-GOV-STEPLESS-VERDICT）：task_steps 为空的 review 任务
        // 放行 task-level verdict（step_id=null/空，PASS 与 BLOCKED 双臂一致），
        // 同时拒绝非空 step_id（不得伪造 step 引用）；task_steps 非空时维持既有
        // step 命中校验不变（fail-closed 语义不回退）。
        let task_step_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("校验 verdict step 失败: {}", e))
            })?;
        if task_step_count == 0 {
            if !step_id.is_empty() {
                return Err(DaemonRpcError::new(
                    "E_VERDICT_STEP_MISMATCH",
                    "stepless 任务（task_steps 为空）不接受 step_id，请提交 task-level verdict（step_id=null）",
                ));
            }
        } else if step_id.is_empty() {
            return Err(DaemonRpcError::new(
                "E_VERDICT_STEP_MISMATCH",
                "task_steps 非空，verdict 必须绑定目标 step_id",
            ));
        } else {
            let step_exists: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM task_steps WHERE id = ?1 AND task_id = ?2",
                    params![step_id, task_id],
                    |r| r.get(0),
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("校验 verdict step 失败: {}", e))
                })?;
            if step_exists != 1 {
                return Err(DaemonRpcError::new(
                    "E_VERDICT_STEP_MISMATCH",
                    "step_id 不属于目标 task",
                ));
            }
        }

        let task_contract_workspace: Option<i64> = tx
            .query_row(
                "SELECT workspace_id FROM task_contract_revisions
                 WHERE task_id = ?1 AND contract_id = ?2 AND revision = ?3 AND contract_hash = ?4",
                params![task_id, contract_id, contract_revision, contract_hash],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DaemonRpcError::internal_error(format!("校验 Task Contract 失败: {}", e)))?
            .ok_or_else(|| {
                DaemonRpcError::new(
                    "E_TASK_CONTRACT_BINDING_INVALID",
                    "Task Contract id/revision/hash 未精确绑定目标 task",
                )
            })?;

        // Role Contract 校验双轨：优先新 schema（role_contract_lineages +
        // role_contract_revisions，A3 task_contract_bootstrap 写入、含 identity_policy
        // 等完整 payload，role_contract_hash 为 bootstrap 时权威 c14n 散列）；回落
        // legacy 扁平表 role_contracts（存量任务契约号 RC-...-rN）。
        // 仅当走新 schema 校验成功时，才把 lineage_id/hash 持久化到 verdict 事件行；
        // legacy 路径保持既有语义（列留空，读投影派生 UNVERIFIED）。
        let mut validated_via_new_schema = false;
        let mut resolved_role_contract_lineage_id = String::new();
        let mut resolved_role_contract_revision = 0i64;
        let mut resolved_role_contract_hash = String::new();
        // `task.next-action` exposes the authoritative lineage id and revision id.
        // Accept either exact identifier at this compatibility boundary, but always
        // resolve it to the same task-bound lineage before persisting the verdict.
        let new_role_row: Option<(String, String, String, String)> = tx
            .query_row(
                "SELECT l.role_contract_lineage_id, r.role_contract_revision_id,
                        l.role, r.role_contract_hash
                 FROM role_contract_lineages l
                 JOIN role_contract_revisions r ON r.role_contract_lineage_id = l.role_contract_lineage_id
                 WHERE l.task_id = ?2 AND r.revision = ?3
                   AND (l.role_contract_lineage_id = ?1 OR r.role_contract_revision_id = ?1)",
                params![role_contract_id, task_id, role_contract_revision],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("校验新 schema Role Contract 失败: {}", e))
            })?;

        if let Some((lineage_id, _revision_id, rc_role, rc_hash)) = new_role_row {
            validated_via_new_schema = true;
            resolved_role_contract_lineage_id = lineage_id;
            resolved_role_contract_revision = role_contract_revision;
            resolved_role_contract_hash = rc_hash.clone();
            if !matches!(rc_role.as_str(), "reviewer" | "independent_reviewer") {
                return Err(DaemonRpcError::new(
                    "E_ROLE_CONTRACT_BINDING_INVALID",
                    "Role Contract 不是 Reviewer 合同",
                ));
            }
            if rc_hash != role_contract_hash {
                return Err(DaemonRpcError::new(
                    "E_ROLE_CONTRACT_HASH_MISMATCH",
                    format!(
                        "Role Contract canonical hash 不匹配（期望 {}，来源 role_contract_revisions \
                         经 role_contract_lineage {} 绑定本任务；可在报错后直接用该值重提 verdict）",
                        rc_hash, resolved_role_contract_lineage_id
                    ),
                ));
            }
        } else {
            let role_row: Option<(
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
            )> = tx
                .query_row(
                    "SELECT role, step_id, skill_id, skill_version, prompt_template_id, prompt_hash,
                            allowed_paths, forbidden_paths, commands, acceptance_checks,
                            required_evidence, handoff_to, independence
                     FROM role_contracts
                     WHERE contract_id = ?1 AND task_id = ?2 AND revision = ?3 AND is_current = 1",
                    params![role_contract_id, task_id, role_contract_revision],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                            r.get(8)?,
                            r.get(9)?,
                            r.get(10)?,
                            r.get(11)?,
                            r.get(12)?,
                        ))
                    },
                )
                .optional()
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("校验 Role Contract 失败: {}", e))
                })?;
            let role_row = role_row.ok_or_else(|| {
                DaemonRpcError::new(
                    "E_ROLE_CONTRACT_BINDING_INVALID",
                    "Role Contract id/revision 未精确绑定目标 task 的当前合同",
                )
            })?;
            if !matches!(role_row.0.as_str(), "reviewer" | "independent_reviewer") {
                return Err(DaemonRpcError::new(
                    "E_ROLE_CONTRACT_BINDING_INVALID",
                    "Role Contract 不是 Reviewer 合同",
                ));
            }
            if !role_row.1.is_empty() && role_row.1 != step_id {
                return Err(DaemonRpcError::new(
                    "E_ROLE_CONTRACT_STEP_MISMATCH",
                    "Role Contract step_id 与 verdict step_id 不一致",
                ));
            }
            // A legacy `RC-...` alias is valid only when it resolves to the
            // current task-bound governance lineage. Prefer that canonical
            // row's hash; do not compare a new-schema hash with a legacy
            // reconstructed payload hash.
            let authoritative_new_row: Option<(String, String)> = tx
                .query_row(
                    "SELECT l.role_contract_lineage_id, r.role_contract_hash
                     FROM role_contract_lineages l
                     JOIN role_contract_revisions r
                       ON r.role_contract_lineage_id = l.role_contract_lineage_id
                     WHERE l.task_id = ?1 AND l.role = ?2 AND r.revision = ?3",
                    params![task_id, role_row.0, role_contract_revision],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!(
                        "校验 legacy Role Contract canonical lineage 失败: {}",
                        e
                    ))
                })?;
            if let Some((lineage_id, canonical_hash)) = authoritative_new_row {
                if canonical_hash != role_contract_hash {
                    return Err(DaemonRpcError::new(
                        "E_ROLE_CONTRACT_HASH_MISMATCH",
                        format!(
                            "Role Contract canonical hash 不匹配（期望 {}，来源 role_contract_revisions \
                             经 role_contract_lineage {} 绑定本任务；可在报错后直接用该值重提 verdict）",
                            canonical_hash, lineage_id
                        ),
                    ));
                }
                validated_via_new_schema = true;
                resolved_role_contract_lineage_id = lineage_id;
                resolved_role_contract_revision = role_contract_revision;
                resolved_role_contract_hash = canonical_hash;
                // The canonical row is authoritative; do not derive or accept
                // the legacy payload hash in this branch.
            } else {
                let role_contract_payload = serde_json::json!({
                "canonicalization_version": "role-contract-c14n/v1",
                "contract_id": role_contract_id,
                "revision": role_contract_revision,
                "task_id": task_id,
                "role": role_row.0,
                "step_id": role_row.1,
                "skill_id": role_row.2,
                "skill_version": role_row.3,
                "prompt_template_id": role_row.4,
                "prompt_hash": role_row.5,
                "allowed_paths": role_row.6,
                "forbidden_paths": role_row.7,
                "commands": role_row.8,
                "acceptance_checks": role_row.9,
                "required_evidence": role_row.10,
                "handoff_to": role_row.11,
                "independence": role_row.12,
            });
                let actual_role_contract_hash = format!(
                    "sha256:{}",
                    sha256_hex(role_contract_payload.to_string().as_bytes())
                );
                if actual_role_contract_hash != role_contract_hash {
                    return Err(DaemonRpcError::new(
                        "E_ROLE_CONTRACT_HASH_MISMATCH",
                        format!(
                            "Role Contract canonical hash 不匹配（期望 {}，来源 legacy role_contracts \
                             payload c14n；可在报错后直接用该值重提 verdict）",
                            actual_role_contract_hash
                        ),
                    ));
                }
            }
        }

        if !amendment_ref.is_empty() {
            let sealed_exists: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM task_verdict_events
                     WHERE verdict_id = ?1 AND task_id = ?2 AND phase = 'blind_first_pass'",
                    params![amendment_ref, task_id],
                    |r| r.get(0),
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("校验 sealed verdict 失败: {}", e))
                })?;
            if sealed_exists != 1 {
                return Err(DaemonRpcError::new(
                    "E_VERDICT_AMENDMENT_REF_INVALID",
                    "amendment_ref 未引用当前任务的 sealed verdict",
                ));
            }
        }

        let verdict_id = params
            .get("verdict_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                format!(
                    "V-{}",
                    &sha256_hex(format!("{}:{}", task_id, request_id).as_bytes())[..24]
                )
            });
        let canonical_params = serde_json::json!({
            "task_id": task_id,
            "step_id": step_id,
            "verdict_id": verdict_id,
            "contract_id": contract_id,
            "contract_revision": contract_revision,
            "contract_hash": contract_hash,
            "role_contract_id": role_contract_id,
            "role_contract_revision": role_contract_revision,
            "role_contract_hash": role_contract_hash,
            "phase": phase,
            "view_manifest_hash": view_manifest_hash,
            "snapshot_id": snapshot_id,
            "clause_results": clause_results,
            "findings": findings,
            "overall": overall,
            "attestation": attestation,
            "amendment_ref": amendment_ref,
            "identity": {
                "agent_id": identity.agent_id,
                "agent_instance_id": identity.agent_instance_id,
                "client_id": identity.client_id,
                "model_id": identity.model_id,
                "session_id": identity.session_id,
                "role": identity.role,
            },
        });
        let params_hash = format!(
            "sha256:{}",
            sha256_hex(canonical_params.to_string().as_bytes())
        );
        let request_marker = format!("%\"request_id\":\"{}\"%", request_id);
        if let Some((existing_id, existing_identity)) = tx
            .query_row(
                "SELECT verdict_id, reviewer_identity FROM task_verdict_events
                 WHERE task_id = ?1 AND reviewer_identity LIKE ?2 ORDER BY id ASC LIMIT 1",
                params![task_id, request_marker],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询 verdict 幂等记录失败: {}", e))
            })?
        {
            let saved_hash = serde_json::from_str::<Value>(&existing_identity)
                .ok()
                .and_then(|v| {
                    v.get("params_hash")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
            if saved_hash.as_deref() == Some(params_hash.as_str()) {
                return Ok(serde_json::json!({
                    "success": true,
                    "task_id": task_id,
                    "verdict_id": existing_id,
                    "replayed": true,
                }));
            }
            return Err(DaemonRpcError::new(
                "E_REQUEST_ID_REUSE_MISMATCH",
                "同一 request_id 已绑定不同 verdict params",
            ));
        }
        let reviewer_identity = serde_json::json!({
            "request_id": request_id,
            "params_hash": params_hash,
            "step_id": step_id,
            "identity": canonical_params["identity"],
            "role_contract": {
                "id": role_contract_id,
                "revision": role_contract_revision,
                "hash": role_contract_hash,
                "canonicalization_version": "role-contract-c14n/v1",
            },
        })
        .to_string();

        // §4.2 verdict normalization：从 Task Contract 最新修订读取 normalization
        // binding，并校验规则可用（缺失/规则 row 缺失/哈希不匹配/已撤销 → fail-closed，
        // 与 verdict_evidence_gate::validate_normalization_binding 同语义）。binding
        // 随 verdict 行持久化，供 read_effective_verdicts 复算 normalized_overall。
        let (norm_version, norm_rules_hash): (String, String) = tx
            .query_row(
                "SELECT normalization_version, normalization_rules_hash \
                 FROM task_contract_revisions WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
                params![task_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!(
                    "读取 Task Contract normalization binding 失败: {}",
                    e
                ))
            })?
            .ok_or_else(|| {
                DaemonRpcError::new(
                    "E_VERDICT_NORMALIZATION_UNAVAILABLE",
                    "Task Contract 未绑定 normalization 规则（verdict.submit 拒绝，§4.2）",
                )
            })?;
        if norm_version.is_empty() || norm_rules_hash.is_empty() {
            return Err(DaemonRpcError::new(
                "E_VERDICT_NORMALIZATION_UNAVAILABLE",
                "Task Contract normalization binding 为空（verdict.submit 拒绝，§4.2）",
            ));
        }
        let norm_row: Option<(String, String, i64)> = tx
            .query_row(
                "SELECT verdict_rule_set_id, rules_hash, \
                    (SELECT COUNT(*) FROM verdict_normalization_rule_revocations v \
                     WHERE v.verdict_rule_set_id = verdict_normalization_rules.verdict_rule_set_id) \
                 FROM verdict_normalization_rules WHERE normalization_version = ?1",
                params![norm_version],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!(
                    "读取 verdict_normalization_rules 失败: {}",
                    e
                ))
            })?;
        let (rule_set_id, rules_hash, revoked_count) = norm_row.ok_or_else(|| {
            DaemonRpcError::new(
                "E_VERDICT_NORMALIZATION_UNAVAILABLE",
                format!(
                    "normalization_version={} 无对应规则 row（→ UNVERIFIED）",
                    norm_version
                ),
            )
        })?;
        if rules_hash != norm_rules_hash {
            return Err(DaemonRpcError::new(
                "E_VERDICT_NORMALIZATION_UNAVAILABLE",
                format!(
                    "normalization binding hash 不匹配 bound={} row={}（→ UNVERIFIED）",
                    norm_rules_hash, rules_hash
                ),
            ));
        }
        if revoked_count > 0 {
            return Err(DaemonRpcError::new(
                "E_VERDICT_NORMALIZATION_UNAVAILABLE",
                format!(
                    "normalization rule_set {} 已撤销（→ UNVERIFIED）",
                    rule_set_id
                ),
            ));
        }

        let (rc_lineage_id, rc_lineage_rev, rc_lineage_hash) = if validated_via_new_schema {
            (
                resolved_role_contract_lineage_id,
                resolved_role_contract_revision,
                resolved_role_contract_hash,
            )
        } else {
            (String::new(), 0i64, String::new())
        };
        tx.execute(
            "INSERT INTO task_verdict_events
             (verdict_id, task_id, contract_id, contract_revision, contract_hash,
              phase, view_manifest_hash, snapshot_id, reviewer_identity, clause_results,
              findings, overall, attestation, amendment_ref, submitted_at, workspace_id,
              canonicalization_version, canonicalization_rules_hash,
              normalization_version, normalization_rules_hash,
              role_contract_lineage_id, role_contract_revision, role_contract_hash,
              step_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                     ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
            params![
                verdict_id,
                task_id,
                contract_id,
                contract_revision,
                contract_hash,
                phase,
                view_manifest_hash,
                snapshot_id,
                reviewer_identity,
                clause_results.to_string(),
                findings.to_string(),
                overall,
                attestation,
                amendment_ref,
                submitted_at,
                task_contract_workspace,
                "role-contract-c14n/v1",
                role_contract_hash,
                norm_version,
                norm_rules_hash,
                rc_lineage_id,
                rc_lineage_rev,
                rc_lineage_hash,
                step_id,
            ],
        )
        .map_err(|e| {
            if e.to_string()
                .contains("UNIQUE constraint failed: task_verdict_events.verdict_id")
            {
                DaemonRpcError::new(
                    "E_VERDICT_ID_REUSE_MISMATCH",
                    "verdict_id 已绑定其他 verdict",
                )
            } else {
                DaemonRpcError::internal_error(format!("写入 task_verdict_events 失败: {}", e))
            }
        })?;
        let verdict_event_id = tx.last_insert_rowid();
        // REQ-15 R5（T-1797389630341-877efb54）：真正新提交时在同一事务内向
        // task_events 追加一条最小 `verdict_submitted` 事件引用（append-only，
        // 不追溯历史行）。只携带 task、step（含合法空值）、verdict_id、phase 与
        // 最小 reviewer 标识（agent_id/session_id/role），不复制 findings、正文、
        // attestation 或完整身份材料；request_id 入事件行，作为读面摘要与
        // task_verdict_events 行之间的可验证关联键。from_status == to_status
        // （任务保持 review，状态不跳变），authoritative_timestamp 沿用本事务
        // 的 submitted_at（同一时间来源，保留事件排序语义）。任一落账失败 →
        // 整个事务回滚，两表同生共死（AC-R5-1/2）。
        let verdict_event_seq = self.next_seq();
        let verdict_event_reason = serde_json::json!({
            "verdict_id": verdict_id,
            "phase": phase,
        })
        .to_string();
        let verdict_task_event_id = {
            tx.execute(
                "INSERT INTO task_events
                 (task_id, workspace_id, from_status, to_status, reason_code, reason,
                  actor_identity, agent_session_id, role, monotonic_seq,
                  authoritative_timestamp, request_id, step_id)
                 VALUES (?1, ?2, ?3, ?3, 'verdict_submitted', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    task_id,
                    task_contract_workspace
                        .map(|w| w.to_string())
                        .unwrap_or_default(),
                    task_status,
                    verdict_event_reason,
                    identity.agent_id,
                    identity.session_id,
                    identity.role,
                    verdict_event_seq,
                    submitted_at,
                    request_id,
                    step_id,
                ],
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("追加 verdict_submitted 事件失败: {}", e))
            })?;
            tx.last_insert_rowid()
        };
        tx.commit()
            .map_err(|e| DaemonRpcError::internal_error(format!("提交 verdict 事务失败: {}", e)))?;

        Ok(serde_json::json!({
            "success": true,
            "task_id": task_id,
            "verdict_id": verdict_id,
            "event_id": verdict_event_id,
            "task_event_id": verdict_task_event_id,
            "submitted_at": submitted_at,
            "replayed": false,
        }))
    }

    /// REQ-15 R5（T-1797389630341-877efb54）：只读 verdict 摘要读模型（评审时间线），
    /// 供 task.events 读面接线（第二步）。task_verdict_events 是唯一判决事实源；
    /// 本助手只读，不合成事件、不补写历史行、不造序号。
    ///
    /// - 每个 verdict 行恰好返回一个摘要（按 verdict 行 id 升序，每 verdict 只出现一次）。
    /// - 保留 phase、step、有限 reviewer 标识（agent_id/session_id/role）、提交时间、
    ///   原判定（overall）及修订来源（amendment_ref）。
    /// - 提交事件引用：一次性批量读取本任务 `verdict_submitted` 事件并按 request_id
    ///   与 verdict 行 reviewer_identity 内记录的同一 request_id 精确匹配（禁止逐条再查）；
    ///   无匹配 → `ledger_only=true` 且提交事件 ID 留空（明确标识，不补写、不判定为
    ///   "历史"）；多个匹配 → `submission_ambiguous=true` 且留空不猜。
    /// - handoff 关联：仅取本任务 `handoff_structured` 事件且 envelope
    ///   `source_verdict_id` 精确等于 verdict_id 的可验证来源；envelope 与 verdict 均带
    ///   非空 snapshot_id 且不一致时视为上下文不匹配，不关联并显式标识。缺失或歧义
    ///   均如实留空/标记，禁止按最近时间、相同身份或同一步猜测。
    /// - 查询失败向上返回 Err（空集与读取失败分开）；只读调用不改变任何业务行。
    pub(crate) fn read_verdict_summaries(
        conn: &Connection,
        task_id: &str,
    ) -> Result<Vec<Value>, DaemonRpcError> {
        // 1) verdict 事实行（事实源：task_verdict_events，每行恰好一个摘要）
        let mut verdict_stmt = conn
            .prepare(
                "SELECT verdict_id, step_id, phase, overall, amendment_ref, submitted_at, \
                        reviewer_identity, snapshot_id
                 FROM task_verdict_events WHERE task_id = ?1 ORDER BY id ASC",
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("verdict 摘要查询失败: {}", e))
            })?;
        let verdict_rows = verdict_stmt
            .query_map(params![task_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, f64>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("verdict 摘要遍历失败: {}", e))
            })?;
        let mut verdicts: Vec<(String, String, String, String, String, f64, String, String)> =
            Vec::new();
        for row in verdict_rows {
            verdicts.push(row.map_err(|e| {
                DaemonRpcError::internal_error(format!("verdict 摘要行读取失败: {}", e))
            })?);
        }
        drop(verdict_stmt);

        // 2) 一次性批量读取提交事件：request_id -> event_id（禁止逐 verdict 再查）
        let mut submit_stmt = conn
            .prepare(
                "SELECT event_id, request_id FROM task_events \
                 WHERE task_id = ?1 AND reason_code = 'verdict_submitted' \
                 ORDER BY event_id ASC",
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("verdict_submitted 事件查询失败: {}", e))
            })?;
        let submit_rows = submit_stmt
            .query_map(params![task_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("verdict_submitted 事件遍历失败: {}", e))
            })?;
        let mut submit_map: std::collections::HashMap<String, Vec<i64>> =
            std::collections::HashMap::new();
        for row in submit_rows {
            let (event_id, request_id) = row.map_err(|e| {
                DaemonRpcError::internal_error(format!(
                    "verdict_submitted 事件行读取失败: {}",
                    e
                ))
            })?;
            submit_map.entry(request_id).or_default().push(event_id);
        }
        drop(submit_stmt);

        // 3) 一次性批量读取 handoff 结构化事件（可验证来源：envelope.source_verdict_id）
        let mut handoff_stmt = conn
            .prepare(
                "SELECT event_id, reason FROM task_events \
                 WHERE task_id = ?1 AND reason_code = 'handoff_structured' \
                 ORDER BY event_id ASC",
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("handoff 事件查询失败: {}", e))
            })?;
        let handoff_rows = handoff_stmt
            .query_map(params![task_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("handoff 事件遍历失败: {}", e))
            })?;
        let mut handoffs: Vec<(i64, Value)> = Vec::new();
        for row in handoff_rows {
            let (event_id, reason) = row.map_err(|e| {
                DaemonRpcError::internal_error(format!("handoff 事件行读取失败: {}", e))
            })?;
            // 非法 JSON 的历史 handoff 行不参与关联（无从验证 source_verdict_id）。
            let envelope = serde_json::from_str::<Value>(&reason).unwrap_or(Value::Null);
            handoffs.push((event_id, envelope));
        }
        drop(handoff_stmt);

        // 4) 组装摘要（纯只读投影；不写任何表）
        let mut summaries = Vec::with_capacity(verdicts.len());
        for (
            verdict_id,
            step_id,
            phase,
            overall,
            amendment_ref,
            submitted_at,
            reviewer_identity_raw,
            snapshot_id,
        ) in verdicts
        {
            // reviewer_identity 形态：新行 {"request_id","params_hash","step_id",
            // "identity":{agent_id/session_id/model_id/...},"role_contract"}；
            // legacy 行可能是扁平 {agent_id/session_id/model_id} 或空 session marker。
            let reviewer_identity =
                serde_json::from_str::<Value>(&reviewer_identity_raw).unwrap_or(Value::Null);
            let identity_node = reviewer_identity
                .get("identity")
                .cloned()
                .unwrap_or_else(|| reviewer_identity.clone());
            let request_id = reviewer_identity
                .get("request_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let reviewer_marker = serde_json::json!({
                "agent_id": identity_node.get("agent_id").and_then(Value::as_str).unwrap_or(""),
                "session_id": identity_node.get("session_id").and_then(Value::as_str).unwrap_or(""),
                "role": identity_node.get("role").and_then(Value::as_str).unwrap_or(""),
            });

            // 提交事件引用：精确 request_id 匹配；缺失/歧义显式标识，不猜。
            let mut submission_event_id = String::new();
            let mut submission_ambiguous = false;
            let mut ledger_only = true;
            if !request_id.is_empty() {
                if let Some(ids) = submit_map.get(&request_id) {
                    if ids.len() == 1 {
                        submission_event_id = ids[0].to_string();
                        ledger_only = false;
                    } else if ids.len() > 1 {
                        submission_ambiguous = true;
                    }
                }
            }

            // handoff 关联：本任务 + envelope.source_verdict_id 精确匹配 +
            // 同上下文（双方 snapshot_id 均非空时必须一致）。
            let mut handoff_event_id = String::new();
            let mut handoff_ambiguous = false;
            let mut handoff_context_mismatch = false;
            let mut handoff_event_ids: Vec<Value> = Vec::new();
            for (event_id, envelope) in &handoffs {
                if envelope.get("source_verdict_id").and_then(Value::as_str)
                    != Some(verdict_id.as_str())
                {
                    continue;
                }
                let env_snapshot =
                    envelope.get("snapshot_id").and_then(Value::as_str).unwrap_or("");
                if !env_snapshot.is_empty()
                    && !snapshot_id.is_empty()
                    && env_snapshot != snapshot_id
                {
                    handoff_context_mismatch = true;
                    continue;
                }
                handoff_event_ids.push(Value::Number((*event_id).into()));
            }
            if handoff_event_ids.len() == 1 {
                handoff_event_id = handoff_event_ids[0].to_string();
            } else if handoff_event_ids.len() > 1 {
                handoff_ambiguous = true;
            }

            summaries.push(serde_json::json!({
                "verdict_id": verdict_id,
                "step_id": step_id,
                "phase": phase,
                "overall": overall,
                "amendment_ref": amendment_ref,
                "submitted_at": submitted_at,
                "reviewer": reviewer_marker,
                "snapshot_id": snapshot_id,
                "ledger_only": ledger_only,
                "submission_event_id": submission_event_id,
                "submission_ambiguous": submission_ambiguous,
                "handoff_event_id": handoff_event_id,
                "handoff_event_ids": handoff_event_ids,
                "handoff_ambiguous": handoff_ambiguous,
                "handoff_context_mismatch": handoff_context_mismatch,
                "source": "task_verdict_events",
            }));
        }
        Ok(summaries)
    }

    // MCP-001（T-1787321708699-da5d8224）：role_view.get 从 python_compat 迁移为
    // Rust native。语义与 Python db_task_reviews.get_role_view + tools_collab
    // _collab_direct_read("role_view.get") 完全一致：
    //   - 从 task_contract_revisions 取最新 envelope_payload；
    //   - 按 (role, "1.0", "blind") allowlist 过滤字段；
    //   - allowlist/contract/content/view_manifest 四类 hash 用规范 JSON
    //     （key 排序、无空格，等价 Python _canonical_json）计算。
}
