//! v62 SOP 节点模型：人工关口裁决与从任意节点重跑（T-1795466678317-5f23dbcc）。
//!
//! 三个 RPC（设计 §4.2）：
//! - `task.gate_approve`：waiting_approval + manual_gate 步骤置 done，
//!   写 gate_result JSON，任务 waiting → in_progress，发 gate.approved 事件。
//! - `task.gate_reject`：打回目标步骤及其后同任务内非终态步骤 → pending，
//!   目标 rework_count++/feedback，发 gate.rejected 事件。
//! - `task.retry_from`：仅 executor；上游全 done 校验后把目标步骤及其后
//!   非终态步骤重置 pending、attempt++，发 step.retried 事件。
//!
//! 与 Python db 层（db/db_tasks.py task_gate_approve/reject/retry_from）逐条
//! 同语义：相同的状态机、相同的乐观锁（expect: status/attempt/rework_count）、
//! 相同的错误码与事件留痕。域级失败以 DaemonRpcError 返回（错误码与 Python
//! 返回体的 error 字段一致），MCP/CLI 层按既有 RPC 错误通道透出。

use super::*;

/// v62 关口/重跑事件写入（与 Python _append_task_event_row 同构）。
///
/// 相比 `append_task_event` 多带 step_id/evidence_hash/snapshot_id 三列
/// （gate.approved 的 evidence_hash 取 snapshot_id，设计 §5）。
#[allow(clippy::too_many_arguments)]
fn append_gate_event(
    tx: &Transaction<'_>,
    task_id: &str,
    from_status: &str,
    to_status: &str,
    reason_code: &str,
    reason: &str,
    identity: Option<&ActionIdentity>,
    step_id: &str,
    evidence_hash: &str,
    snapshot_id: &str,
    seq: i64,
    ts: f64,
) -> Result<(), DaemonRpcError> {
    let (actor, session, role) = match identity {
        Some(id) => (id.agent_id.as_str(), id.session_id.as_str(), id.role.as_str()),
        None => ("", "", ""),
    };
    tx.execute(
        "INSERT INTO task_events
         (task_id, from_status, to_status, reason_code, reason,
          actor_identity, agent_session_id, role, monotonic_seq,
          authoritative_timestamp, step_id, evidence_path, evidence_hash,
          snapshot_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, '', ?12, ?13)",
        params![
            task_id,
            from_status,
            to_status,
            reason_code,
            reason,
            actor,
            session,
            role,
            seq,
            ts,
            step_id,
            evidence_hash,
            snapshot_id
        ],
    )
    .map_err(|e| DaemonRpcError::internal_error(format!("追加关口事件失败: {}", e)))?;
    Ok(())
}

/// NodeExpectation 乐观锁校验（设计 §4.2，与 Python _gate_expect_matches 同构）：
/// status/attempt/rework_count 提供即校验，全部一致才放行；缺省不校验。
fn gate_expect_matches(
    params: &Value,
    status: &str,
    attempt: i64,
    rework_count: i64,
) -> bool {
    let Some(expect) = params.get("expect") else {
        return true;
    };
    let Some(expect) = expect.as_object() else {
        return true;
    };
    if expect.is_empty() {
        return true;
    }
    if let Some(want) = expect.get("status").and_then(|v| v.as_str()) {
        if want != status {
            return false;
        }
    }
    if let Some(want) = expect.get("attempt").and_then(|v| v.as_i64()) {
        if want != attempt {
            return false;
        }
    }
    if let Some(want) = expect.get("rework_count").and_then(|v| v.as_i64()) {
        if want != rework_count {
            return false;
        }
    }
    true
}

/// 关口裁决落 task_gate_decisions（设计 §5，复用既有表，fail-soft）。
///
/// contract_* 取任务当前 Task Contract（无合同任务落空串），decision 映射
/// approve→pass / reject→block；写入失败不阻断主流程（权威留痕在
/// task_steps.gate_result + task_events），与 Python _record_gate_decision_row 的
/// try/except-pass 语义一致。
fn record_gate_decision_row(
    tx: &Transaction<'_>,
    task_id: &str,
    step_id: &str,
    decision: &str,
    reason: &str,
    ts: f64,
) {
    let contract = tx
        .query_row(
            "SELECT contract_id, revision, contract_hash FROM task_contract_revisions
             WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
            params![task_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .unwrap_or((String::new(), 0, String::new()));
    let reason_json = serde_json::json!({ "reason": reason }).to_string();
    let decision_id = format!("GD-{}-{}", step_id, (ts * 1000.0) as i64);
    let _ = tx.execute(
        "INSERT INTO task_gate_decisions
            (decision_id, task_id, contract_id, contract_revision, contract_hash,
             decision, reason, decision_time, event_type, step_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'gate_decision', ?9)",
        params![
            decision_id,
            task_id,
            contract.0,
            contract.1,
            contract.2,
            decision,
            reason_json,
            ts,
            step_id
        ],
    );
}

impl TaskCollabStore {
    /// `task.gate_approve`（v62，设计 §4.2）：人工关口放行。
    pub fn handle_task_gate_approve(
        &self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(cached) = self.check_dedup(params) {
            return Ok(cached);
        }
        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 task_id"))?;
        let step_id = params
            .get("step_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 step_id"))?;
        let note = params
            .get("note")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let snapshot_id = params
            .get("snapshot_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let identity = parse_action_identity(params)?;

        let ts = task_now_ts();
        let mut conn = self.conn.lock().unwrap();
        let tx = begin_immediate_with_retry(&conn, "gate_approve")?;

        let row = tx
            .query_row(
                "SELECT id, task_id, step_index, action, status, node_type, gate_prompt,
                        reject_to_step_id, max_reworks, max_attempts, retry_strategy,
                        attempt, rework_count, feedback, gate_result
                 FROM task_steps WHERE id = ?1 AND task_id = ?2",
                params![step_id, task_id],
                |r| {
                    Ok((
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(11)?,
                        r.get::<_, i64>(12)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询关口步骤失败: {}", e))
            })?;
        let Some((step_status, node_type, attempt, rework_count)) = row else {
            return Err(DaemonRpcError::new(
                "task_step_not_found",
                format!("步骤不存在或不属于任务: {}", step_id),
            ));
        };
        if node_type != "manual_gate" {
            return Err(DaemonRpcError::new(
                "E_NOT_MANUAL_GATE",
                format!(
                    "步骤 {} 不是 manual_gate 节点（node_type={})",
                    step_id, node_type
                ),
            ));
        }
        if step_status != "waiting_approval" {
            return Err(DaemonRpcError::new(
                "E_GATE_STATE_MISMATCH",
                format!(
                    "步骤 {} 状态为 {}，非 waiting_approval",
                    step_id, step_status
                ),
            ));
        }
        if !gate_expect_matches(params, &step_status, attempt, rework_count) {
            return Err(DaemonRpcError::new(
                "E_GATE_STATE_MISMATCH",
                "expect 乐观锁不匹配（status/attempt/rework_count）",
            ));
        }

        let from_status: String = tx
            .query_row(
                "SELECT status FROM tasks WHERE id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .unwrap_or_default();

        let gate_result = serde_json::json!({
            "decision": "approve",
            "reason": note,
            "snapshot_id": snapshot_id,
            "decided_by": identity.as_ref().map(|i| i.agent_id.as_str()).unwrap_or(""),
            "decided_at": ts,
        })
        .to_string();

        tx.execute(
            "UPDATE task_steps SET status = 'done', completed_at = ?1, gate_result = ?2
             WHERE id = ?3",
            params![ts, gate_result, step_id],
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("关口放行步骤更新失败: {}", e))
        })?;
        tx.execute(
            "UPDATE tasks SET status = 'in_progress', updated_at = ?1 WHERE id = ?2",
            params![ts, task_id],
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("关口放行任务更新失败: {}", e))
        })?;

        let seq = self.next_seq();
        append_gate_event(
            &tx,
            task_id,
            &from_status,
            "in_progress",
            "gate.approved",
            if note.is_empty() { "gate approved" } else { note },
            identity.as_ref(),
            step_id,
            snapshot_id,
            snapshot_id,
            seq,
            ts,
        )?;
        if let Some(ref id) = identity {
            record_action_identity(&tx, task_id, id, "gate_decision", seq, ts)?;
        }
        record_gate_decision_row(&tx, task_id, step_id, "pass", note, ts);

        tx.commit().map_err(|e| {
            DaemonRpcError::internal_error(format!("提交 gate_approve 事务失败: {}", e))
        })?;

        let mut res = Map::new();
        res.insert("task_id".to_string(), Value::String(task_id.to_string()));
        res.insert("step_id".to_string(), Value::String(step_id.to_string()));
        res.insert("step_status".to_string(), Value::String("done".to_string()));
        res.insert(
            "task_status".to_string(),
            Value::String("in_progress".to_string()),
        );
        res.insert(
            "gate_result".to_string(),
            serde_json::from_str::<Value>(&gate_result).unwrap_or(Value::Null),
        );
        let val = Value::Object(res);
        self.save_dedup(params, &val);
        Ok(val)
    }

    /// `task.gate_reject`（v62，设计 §4.2）：人工关口打回重跑。
    pub fn handle_task_gate_reject(
        &self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(cached) = self.check_dedup(params) {
            return Ok(cached);
        }
        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 task_id"))?;
        let step_id = params
            .get("step_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 step_id"))?;
        let target_step_id = params
            .get("target_step_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let reason = params.get("reason").and_then(|v| v.as_str()).unwrap_or("");
        let identity = parse_action_identity(params)?;

        let ts = task_now_ts();
        let mut conn = self.conn.lock().unwrap();
        let tx = begin_immediate_with_retry(&conn, "gate_reject")?;

        let row = tx
            .query_row(
                "SELECT id, task_id, step_index, action, status, node_type, gate_prompt,
                        reject_to_step_id, max_reworks, max_attempts, retry_strategy,
                        attempt, rework_count, feedback, gate_result
                 FROM task_steps WHERE id = ?1 AND task_id = ?2",
                params![step_id, task_id],
                |r| {
                    Ok((
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, i64>(11)?,
                        r.get::<_, i64>(12)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询关口步骤失败: {}", e))
            })?;
        let Some((step_status, node_type, reject_to, max_reworks, attempt, rework_count)) =
            row
        else {
            return Err(DaemonRpcError::new(
                "task_step_not_found",
                format!("步骤不存在或不属于任务: {}", step_id),
            ));
        };
        if node_type != "manual_gate" {
            return Err(DaemonRpcError::new(
                "E_NOT_MANUAL_GATE",
                format!(
                    "步骤 {} 不是 manual_gate 节点（node_type={})",
                    step_id, node_type
                ),
            ));
        }
        if step_status != "waiting_approval" {
            return Err(DaemonRpcError::new(
                "E_GATE_STATE_MISMATCH",
                format!(
                    "步骤 {} 状态为 {}，非 waiting_approval",
                    step_id, step_status
                ),
            ));
        }
        if !gate_expect_matches(params, &step_status, attempt, rework_count) {
            return Err(DaemonRpcError::new(
                "E_GATE_STATE_MISMATCH",
                "expect 乐观锁不匹配（status/attempt/rework_count）",
            ));
        }

        let target = if !target_step_id.is_empty() {
            target_step_id.to_string()
        } else {
            reject_to
        };
        if target.is_empty() {
            return Err(DaemonRpcError::new(
                "E_REJECT_TARGET_REQUIRED",
                "target_step_id 与步骤 reject_to_step_id 均为空，打回目标不明确",
            ));
        }
        let target_row = tx
            .query_row(
                "SELECT step_index, rework_count FROM task_steps WHERE id = ?1 AND task_id = ?2",
                params![target, task_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询打回目标步骤失败: {}", e))
            })?;
        let Some((target_idx, target_rework_count)) = target_row else {
            return Err(DaemonRpcError::new(
                "task_step_not_found",
                format!("打回目标步骤不存在或不属于任务: {}", target),
            ));
        };
        // v62：打回限流按「目标步骤的 rework_count」计数（递增的也是它），
        // max_reworks 配置取关口步骤；target 即关口自身时两者同值。
        if max_reworks > 0 && target_rework_count + 1 > max_reworks {
            return Err(DaemonRpcError::new(
                "E_REWORK_LIMIT",
                format!(
                    "打回次数超限（rework_count={}, max_reworks={})",
                    target_rework_count, max_reworks
                ),
            ));
        }

        let from_status: String = tx
            .query_row(
                "SELECT status FROM tasks WHERE id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .unwrap_or_default();

        // 重置范围：目标步骤（step_index 起）及其后同任务内所有非终态步骤
        // （WHERE task_id = ? 即同任务限定，不跨 parent_id 子任务边界）。
        let reset_ids: Vec<String> = {
            let mut stmt = tx
                .prepare(
                    "SELECT id FROM task_steps
                     WHERE task_id = ?1 AND step_index >= ?2
                       AND status IN ('pending', 'in_progress', 'waiting_approval', 'blocked')
                     ORDER BY step_index ASC",
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("查询重置步骤失败: {}", e))
                })?;
            let rows = stmt
                .query_map(params![task_id, target_idx], |r| r.get::<_, String>(0))
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("查询重置步骤失败: {}", e))
                })?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| {
                DaemonRpcError::internal_error(format!("读取重置步骤失败: {}", e))
            })?
        };
        for rid in &reset_ids {
            tx.execute(
                "UPDATE task_steps SET status = 'pending', result = '', gate_result = '',
                        feedback = '', completed_at = NULL WHERE id = ?1",
                params![rid],
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("重置步骤失败: {}", e))
            })?;
        }
        // 目标步骤 rework_count++、feedback=reason（无论其终态与否）
        tx.execute(
            "UPDATE task_steps SET rework_count = rework_count + 1, feedback = ?1
             WHERE id = ?2",
            params![reason, target],
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("打回目标步骤更新失败: {}", e))
        })?;
        // 关口步骤自身回 pending、清 gate_result、记 feedback（打回来源留痕）
        tx.execute(
            "UPDATE task_steps SET status = 'pending', gate_result = '', feedback = ?1
             WHERE id = ?2",
            params![reason, step_id],
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("关口步骤重置失败: {}", e))
        })?;
        tx.execute(
            "UPDATE tasks SET status = 'in_progress', updated_at = ?1 WHERE id = ?2",
            params![ts, task_id],
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("打回任务状态更新失败: {}", e))
        })?;

        let seq = self.next_seq();
        append_gate_event(
            &tx,
            task_id,
            &from_status,
            "in_progress",
            "gate.rejected",
            if reason.is_empty() { "gate rejected" } else { reason },
            identity.as_ref(),
            step_id,
            "",
            "",
            seq,
            ts,
        )?;
        if let Some(ref id) = identity {
            record_action_identity(&tx, task_id, id, "gate_decision", seq, ts)?;
        }
        record_gate_decision_row(&tx, task_id, step_id, "block", reason, ts);

        tx.commit().map_err(|e| {
            DaemonRpcError::internal_error(format!("提交 gate_reject 事务失败: {}", e))
        })?;

        let mut res = Map::new();
        res.insert("task_id".to_string(), Value::String(task_id.to_string()));
        res.insert("step_id".to_string(), Value::String(step_id.to_string()));
        res.insert(
            "target_step_id".to_string(),
            Value::String(target),
        );
        res.insert(
            "step_status".to_string(),
            Value::String("pending".to_string()),
        );
        res.insert(
            "task_status".to_string(),
            Value::String("in_progress".to_string()),
        );
        res.insert(
            "reset_step_ids".to_string(),
            Value::Array(reset_ids.into_iter().map(Value::String).collect()),
        );
        res.insert(
            "target_rework_count".to_string(),
            Value::Number(serde_json::Number::from(target_rework_count + 1)),
        );
        let val = Value::Object(res);
        self.save_dedup(params, &val);
        Ok(val)
    }

    /// `task.retry_from`（v62，设计 §4.2）：从任意节点重跑（仅 executor）。
    ///
    /// 带 lease/fencing 凭证时复用 validate_lease_for_mutation 走受保护写路径；
    /// 缺省凭证保持 Python legacy 语义（仅 identity + executor 角色门禁）。
    pub fn handle_task_retry_from(
        &self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(cached) = self.check_dedup(params) {
            return Ok(cached);
        }
        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 task_id"))?;
        let step_id = params
            .get("step_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 step_id"))?;
        let reason = params.get("reason").and_then(|v| v.as_str()).unwrap_or("");
        let identity = parse_action_identity(params)?;
        let Some(ref identity) = identity else {
            return Err(DaemonRpcError::new(
                "E_IDENTITY_REQUIRED",
                "task.retry_from 必须携带 identity",
            ));
        };
        if canonical_claim_role(&identity.role) != "executor" {
            return Err(DaemonRpcError::new(
                "E_ROLE_MISMATCH",
                "task.retry_from 仅 executor 可调用",
            ));
        }

        let ts = task_now_ts();
        let mut conn = self.conn.lock().unwrap();

        // 带 lease/fencing 时走受保护写路径（设计 §4.3；缺省不校验，与 Python 对齐）
        let lease_token = params
            .get("lease_token")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let fencing_counter = params.get("fencing_counter").and_then(|v| v.as_i64());
        if let (Some(token), Some(counter)) = (lease_token, fencing_counter) {
            self.validate_lease_for_mutation(
                &conn,
                task_id,
                "executor",
                token,
                counter,
                Some(identity),
            )?;
        }

        let tx = begin_immediate_with_retry(&conn, "retry_from")?;

        let row = tx
            .query_row(
                "SELECT id, task_id, step_index, action, status, node_type, gate_prompt,
                        reject_to_step_id, max_reworks, max_attempts, retry_strategy,
                        attempt, rework_count, feedback, gate_result
                 FROM task_steps WHERE id = ?1 AND task_id = ?2",
                params![step_id, task_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(11)?,
                        r.get::<_, i64>(12)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询重跑目标步骤失败: {}", e))
            })?;
        let Some((step_index, step_status, attempt, rework_count)) = row else {
            return Err(DaemonRpcError::new(
                "task_step_not_found",
                format!("步骤不存在或不属于任务: {}", step_id),
            ));
        };
        if !gate_expect_matches(params, &step_status, attempt, rework_count) {
            return Err(DaemonRpcError::new(
                "E_GATE_STATE_MISMATCH",
                "expect 乐观锁不匹配（status/attempt/rework_count）",
            ));
        }

        // 上游校验：同任务 step_index 更小者必须全部 done（replayUpstreamSucceeded）
        let not_done: Vec<String> = {
            let mut stmt = tx
                .prepare(
                    "SELECT id, status FROM task_steps WHERE task_id = ?1 AND step_index < ?2",
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("查询上游步骤失败: {}", e))
                })?;
            let rows = stmt
                .query_map(params![task_id, step_index], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("查询上游步骤失败: {}", e))
                })?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("读取上游步骤失败: {}", e))
                })?
                .into_iter()
                .filter(|(_, status)| status != "done")
                .map(|(id, _)| id)
                .collect::<Vec<String>>()
        };
        if !not_done.is_empty() {
            return Err(DaemonRpcError::new(
                "E_UPSTREAM_NOT_DONE",
                format!("上游步骤未全部 done: {:?}", not_done),
            ));
        }

        let from_status: String = tx
            .query_row(
                "SELECT status FROM tasks WHERE id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .unwrap_or_default();
        // 已 review/applied/closed 任务走既有 REOPEN_STATUSES 路径后再重置
        if matches!(from_status.as_str(), "review" | "applied" | "closed") {
            tx.execute(
                "UPDATE tasks SET status = 'in_progress', applied_at = NULL, closed_at = NULL,
                        updated_at = ?1 WHERE id = ?2",
                params![ts, task_id],
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("重开任务失败: {}", e))
            })?;
        }

        // 重置目标步骤及其后同任务内所有非终态步骤 → pending、attempt++
        let mut reset_ids: Vec<String> = {
            let mut stmt = tx
                .prepare(
                    "SELECT id FROM task_steps
                     WHERE task_id = ?1 AND step_index >= ?2
                       AND status IN ('pending', 'in_progress', 'waiting_approval', 'blocked')
                     ORDER BY step_index ASC",
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("查询重置步骤失败: {}", e))
                })?;
            let rows = stmt
                .query_map(params![task_id, step_index], |r| r.get::<_, String>(0))
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("查询重置步骤失败: {}", e))
                })?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| {
                DaemonRpcError::internal_error(format!("读取重置步骤失败: {}", e))
            })?
        };
        for rid in &reset_ids {
            tx.execute(
                "UPDATE task_steps SET status = 'pending', result = '', gate_result = '',
                        feedback = '', completed_at = NULL, attempt = attempt + 1
                 WHERE id = ?1",
                params![rid],
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("重置步骤失败: {}", e))
            })?;
        }
        // 重置目标步骤若为终态（done/failed/skipped）也回到 pending + attempt++
        if !matches!(
            step_status.as_str(),
            "pending" | "in_progress" | "waiting_approval" | "blocked"
        ) {
            tx.execute(
                "UPDATE task_steps SET status = 'pending', result = '', gate_result = '',
                        feedback = '', completed_at = NULL, attempt = attempt + 1
                 WHERE id = ?1",
                params![step_id],
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("重置终态目标步骤失败: {}", e))
            })?;
            reset_ids.insert(0, step_id.to_string());
        }
        tx.execute(
            "UPDATE tasks SET status = 'in_progress', updated_at = ?1 WHERE id = ?2",
            params![ts, task_id],
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("重跑任务状态更新失败: {}", e))
        })?;

        let seq = self.next_seq();
        append_gate_event(
            &tx,
            task_id,
            &from_status,
            "in_progress",
            "step.retried",
            if reason.is_empty() { "retry requested" } else { reason },
            Some(identity),
            step_id,
            "",
            "",
            seq,
            ts,
        )?;
        record_action_identity(&tx, task_id, identity, "step_retry", seq, ts)?;

        tx.commit().map_err(|e| {
            DaemonRpcError::internal_error(format!("提交 retry_from 事务失败: {}", e))
        })?;

        let mut res = Map::new();
        res.insert("task_id".to_string(), Value::String(task_id.to_string()));
        res.insert("step_id".to_string(), Value::String(step_id.to_string()));
        res.insert(
            "step_status".to_string(),
            Value::String("pending".to_string()),
        );
        res.insert(
            "task_status".to_string(),
            Value::String("in_progress".to_string()),
        );
        res.insert(
            "reset_step_ids".to_string(),
            Value::Array(reset_ids.into_iter().map(Value::String).collect()),
        );
        res.insert(
            "attempt".to_string(),
            Value::Number(serde_json::Number::from(attempt + 1)),
        );
        let val = Value::Object(res);
        self.save_dedup(params, &val);
        Ok(val)
    }
}
