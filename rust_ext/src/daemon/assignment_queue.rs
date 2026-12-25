//! Durable task assignment projection backed by the existing append-only task ledger.
//!
//! This is the daemon-side bridge for the durable handoff/assignment contract.  It
//! deliberately uses `task_events` instead of a second mutable queue table: every
//! queue mutation is an immutable, task-bound event and the current assignment is
//! reconstructed from that event stream.  A later schema migration may normalize
//! this projection without changing the event contract.

use std::collections::BTreeMap;

use rusqlite::{params, Connection, Transaction};
use serde_json::{json, Value};

use super::dispatch::DaemonRpcError;
use crate::canonicalize::sha256_hex;
use crate::daemon::task_collab::canonical_claim_role;

pub(crate) const STALE_AFTER_SECS: f64 = 15.0 * 60.0;

/// 归属来源上下文（addative；design-02 §5.3）。
/// 白名单内调用点显式传 via 与已核验上下文；白名单外（lease.rs）走旧签名 source=None。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LeaseRef {
    pub lease_id: Option<String>,
    pub fencing_counter: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AnchorHint {
    pub anchor_kind: String,
    pub anchor_ref: String,
    pub anchor_at: f64,
    pub actor_agent_id: String,
    pub actor_session_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CompletionSource {
    pub via: String,
    pub lease_ref: Option<LeaseRef>,
    pub anchor_hint: Option<AnchorHint>,
}

impl CompletionSource {
    pub(crate) fn via_only(via: &str) -> CompletionSource {
        CompletionSource {
            via: via.to_string(),
            lease_ref: None,
            anchor_hint: None,
        }
    }

    pub(crate) fn with_lease(via: &str, fencing_counter: i64) -> CompletionSource {
        CompletionSource {
            via: via.to_string(),
            lease_ref: Some(LeaseRef {
                lease_id: None,
                fencing_counter,
            }),
            anchor_hint: None,
        }
    }

    pub(crate) fn report_anchor(
        via: &str,
        anchor_ref: &str,
        anchor_at: f64,
        actor_agent_id: &str,
        actor_session_id: &str,
    ) -> CompletionSource {
        CompletionSource {
            via: via.to_string(),
            lease_ref: None,
            anchor_hint: Some(AnchorHint {
                anchor_kind: "reported".to_string(),
                anchor_ref: anchor_ref.to_string(),
                anchor_at,
                actor_agent_id: actor_agent_id.to_string(),
                actor_session_id: actor_session_id.to_string(),
            }),
        }
    }
}

/// 经租约实际执行者（operator）归属（addative 字段，旧字段含义不变）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ExecutionAttribution {
    pub source_kind: String,
    pub operator_agent_id: String,
    pub operator_session_id: String,
    pub lease_id: Option<String>,
    pub fencing_counter: Option<i64>,
    pub lease_acquired_at: Option<f64>,
    pub lease_closed_at: Option<f64>,
    pub anchor_ref: Option<String>,
    pub anchor_kind: String,
    pub attribution_source: String,
    pub conflict: Option<String>,
}

impl ExecutionAttribution {
    pub(crate) fn as_value(&self) -> Value {
        json!({
            "source_kind": self.source_kind,
            "operator_agent_id": self.operator_agent_id,
            "operator_session_id": self.operator_session_id,
            "lease_id": self.lease_id,
            "fencing_counter": self.fencing_counter,
            "lease_acquired_at": self.lease_acquired_at,
            "lease_closed_at": self.lease_closed_at,
            "anchor_ref": self.anchor_ref,
            "anchor_kind": self.anchor_kind,
            "attribution_source": self.attribution_source,
            "conflict": self.conflict,
        })
    }
}

/// 最后收尾者（finisher，与 operator 分列）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FinisherAttribution {
    pub actor_identity: String,
    pub actor_session_id: String,
    pub completed_at: f64,
    pub via: String,
}

impl FinisherAttribution {
    pub(crate) fn as_value(&self) -> Value {
        json!({
            "actor_identity": self.actor_identity,
            "actor_session_id": self.actor_session_id,
            "completed_at": self.completed_at,
            "via": self.via,
        })
    }
}

#[derive(Debug, Clone)]
struct WorkAnchor {
    kind: String,
    reference: String,
    at: f64,
    actor_agent_id: String,
    actor_session_id: String,
    fencing_counter: Option<i64>,
}

#[derive(Debug, Clone)]
struct LeaseSeagment {
    lease_id: String,
    fencing_counter: i64,
    holder_agent_id: String,
    holder_session_id: String,
    started_at: f64,
    expires_at: f64,
    terminated_at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AssignmentProjection {
    pub assignment_id: String,
    pub task_id: String,
    pub step_id: Option<String>,
    pub role: String,
    pub status: String,
    pub holder_agent_id: String,
    pub holder_session_id: String,
    pub holder_model_id: String,
    pub queued_at: f64,
    pub claimed_at: Option<f64>,
    pub last_heartbeat_at: Option<f64>,
    pub source_request_id: String,
    pub source_event_id: Option<i64>,
    pub last_event_id: i64,
    pub execution: Option<ExecutionAttribution>,
    pub finisher: Option<FinisherAttribution>,
    pub completed_at: Option<f64>,
}

impl AssignmentProjection {
    pub(crate) fn is_active(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "claimed")
    }

    pub(crate) fn as_value(&self) -> Value {
        json!({
            "assignment_id": self.assignment_id,
            "task_id": self.task_id,
            "step_id": self.step_id,
            "role": self.role,
            "status": self.status,
            "holder_agent_id": self.holder_agent_id,
            "holder_session_id": self.holder_session_id,
            "holder_model_id": self.holder_model_id,
            "queued_at": self.queued_at,
            "claimed_at": self.claimed_at,
            "last_heartbeat_at": self.last_heartbeat_at,
            "source_request_id": self.source_request_id,
            "source_event_id": self.source_event_id,
            "last_event_id": self.last_event_id,
            "execution": self.execution.as_ref().map(|item| item.as_value()).unwrap_or(Value::Null),
            "finisher": self.finisher.as_ref().map(|item| item.as_value()).unwrap_or(Value::Null),
            "completed_at": self.completed_at,
        })
    }
}

fn field<'a>(reason: &'a Value, name: &str) -> &'a str {
    reason.get(name).and_then(Value::as_str).unwrap_or("")
}

fn optional_field(reason: &Value, name: &str) -> Option<String> {
    let value = field(reason, name).trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn number_field(reason: &Value, name: &str) -> Option<f64> {
    reason.get(name).and_then(Value::as_f64)
}

pub(crate) fn assignment_id_for(
    task_id: &str,
    step_id: Option<&str>,
    role: &str,
    source_request_id: &str,
) -> String {
    let raw = format!(
        "{}:{}:{}:{}",
        task_id,
        step_id.unwrap_or("task-level"),
        role,
        source_request_id
    );
    // Keep the identifier deterministic without depending on another database
    // column or a client-generated opaque identifier.
    let digest = sha256_hex(raw.as_bytes());
    format!("A-{}", &digest[..24])
}

fn append_event(
    tx: &Transaction<'_>,
    task_id: &str,
    reason_code: &str,
    reason: &Value,
    actor_identity: &str,
    actor_session_id: &str,
    role: &str,
    seq: i64,
    ts: f64,
) -> Result<i64, DaemonRpcError> {
    let reason_json = serde_json::to_string(reason)
        .map_err(|e| DaemonRpcError::internal_error(format!("序列化 assignment 事件失败: {e}")))?;
    tx.execute(
        "INSERT INTO task_events
         (task_id, from_status, to_status, reason_code, reason, actor_identity,
          agent_session_id, role, monotonic_seq, authoritative_timestamp)
         VALUES (?1, 'assignment', 'assignment', ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![task_id, reason_code, reason_json, actor_identity, actor_session_id, role, seq, ts],
    )
    .map_err(|e| DaemonRpcError::internal_error(format!("追加 assignment 事件失败: {e}")))?;
    Ok(tx.last_insert_rowid())
}

/// Rebuild the assignment projection from task_events.  Unknown/malformed
/// assignment events are ignored so historical ledgers remain readable; known
/// events with a missing assignment id are not allowed to become queue state.
fn project_task_assignments_basic(
    conn: &Connection,
    task_id: &str,
) -> Result<Vec<AssignmentProjection>, DaemonRpcError> {
    let mut stmt = conn
        .prepare(
            "SELECT event_id, reason_code, reason, authoritative_timestamp,
                    actor_identity, agent_session_id
             FROM task_events
             WHERE task_id = ?1
               AND reason_code IN ('assignment_queued', 'assignment_claimed',
                                   'assignment_heartbeat', 'assignment_takeover',
                                   'assignment_stale', 'assignment_released',
                                   'assignment_completed')
             ORDER BY event_id ASC",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("查询 assignment 事件失败: {e}")))?;
    let rows = stmt
        .query_map(params![task_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                row.get::<_, Option<String>>(5)?.unwrap_or_default(),
            ))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("读取 assignment 事件失败: {e}")))?;

    let mut assignments: BTreeMap<String, AssignmentProjection> = BTreeMap::new();
    for row in rows {
        let (event_id, reason_code, raw_reason, event_ts, event_actor, event_session) = row
            .map_err(|e| DaemonRpcError::internal_error(format!("映射 assignment 事件失败: {e}")))?;
        let reason = serde_json::from_str::<Value>(&raw_reason).unwrap_or(Value::Null);
        // The SQL predicate binds the event row to `task_id`, but the
        // immutable payload is also part of the assignment provenance.  Do
        // not project a malformed/cross-task payload as current queue state.
        if field(&reason, "task_id").trim() != task_id {
            continue;
        }
        let id = field(&reason, "assignment_id").trim();
        if id.is_empty() {
            continue;
        }
        if reason_code == "assignment_queued" {
            let role = field(&reason, "role").trim();
            if role.is_empty() {
                continue;
            }
            assignments.insert(
                id.to_string(),
                AssignmentProjection {
                    assignment_id: id.to_string(),
                    task_id: task_id.to_string(),
                    step_id: optional_field(&reason, "step_id"),
                    role: role.to_string(),
                    status: "queued".to_string(),
                    holder_agent_id: String::new(),
                    holder_session_id: String::new(),
                    holder_model_id: String::new(),
                    queued_at: number_field(&reason, "queued_at").unwrap_or(event_ts),
                    claimed_at: None,
                    last_heartbeat_at: None,
                    source_request_id: field(&reason, "source_request_id").to_string(),
                    source_event_id: reason.get("source_event_id").and_then(Value::as_i64),
                    last_event_id: event_id,
                    execution: None,
                    finisher: None,
                    completed_at: None,
                },
            );
            continue;
        }

        let Some(assignment) = assignments.get_mut(id) else {
            // A claim can be the first event for tasks created before the queue
            // bridge.  It is safe to materialize that claim as a projection row.
            if reason_code != "assignment_claimed" {
                continue;
            }
            let role = field(&reason, "role").trim();
            if role.is_empty() {
                continue;
            }
            assignments.insert(
                id.to_string(),
                AssignmentProjection {
                    assignment_id: id.to_string(),
                    task_id: task_id.to_string(),
                    step_id: optional_field(&reason, "step_id"),
                    role: role.to_string(),
                    status: "claimed".to_string(),
                    holder_agent_id: field(&reason, "holder_agent_id").to_string(),
                    holder_session_id: field(&reason, "holder_session_id").to_string(),
                    holder_model_id: field(&reason, "holder_model_id").to_string(),
                    queued_at: number_field(&reason, "queued_at").unwrap_or(event_ts),
                    claimed_at: Some(number_field(&reason, "claimed_at").unwrap_or(event_ts)),
                    last_heartbeat_at: Some(
                        number_field(&reason, "last_heartbeat_at").unwrap_or(event_ts),
                    ),
                    source_request_id: field(&reason, "source_request_id").to_string(),
                    source_event_id: reason.get("source_event_id").and_then(Value::as_i64),
                    last_event_id: event_id,
                    execution: None,
                    finisher: None,
                    completed_at: None,
                },
            );
            continue;
        };

        assignment.last_event_id = event_id;
        match reason_code.as_str() {
            "assignment_claimed" => {
                assignment.status = "claimed".to_string();
                assignment.holder_agent_id = field(&reason, "holder_agent_id").to_string();
                assignment.holder_session_id = field(&reason, "holder_session_id").to_string();
                assignment.holder_model_id = field(&reason, "holder_model_id").to_string();
                assignment.claimed_at = Some(number_field(&reason, "claimed_at").unwrap_or(event_ts));
                assignment.last_heartbeat_at = Some(
                    number_field(&reason, "last_heartbeat_at").unwrap_or(event_ts),
                );
            }
            "assignment_heartbeat" => {
                if assignment.is_active() {
                    assignment.status = "claimed".to_string();
                    assignment.last_heartbeat_at = Some(
                        number_field(&reason, "last_heartbeat_at").unwrap_or(event_ts),
                    );
                }
            }
            "assignment_takeover" => {
                // The following assignment_claimed event carries the new holder;
                // retaining this event in the ledger provides the audit trail.
            }
            "assignment_stale" => assignment.status = "stale".to_string(),
            "assignment_released" => assignment.status = "released".to_string(),
            "assignment_completed" => {
                assignment.status = "completed".to_string();
                let completed_at = number_field(&reason, "completed_at").unwrap_or(event_ts);
                assignment.completed_at = Some(completed_at);
                if let Some(execution_value) = reason.get("execution") {
                    assignment.execution = parse_execution_attribution(execution_value);
                }
                if let Some(finisher_value) = reason.get("finisher") {
                    assignment.finisher = parse_finisher_attribution(finisher_value);
                } else {
                    assignment.finisher = Some(FinisherAttribution {
                        actor_identity: event_actor,
                        actor_session_id: event_session,
                        completed_at,
                        via: "unknown".to_string(),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(assignments.into_values().collect())
}

/// Public 全量投影（含只读派生的归属）：供 task.assignment.status 读面自动生效。
/// 旧事件（无 execution 字段）按同一规则派生出 `attribution_source="derived"`，不回写任何行。
pub(crate) fn project_task_assignments(
    conn: &Connection,
    task_id: &str,
) -> Result<Vec<AssignmentProjection>, DaemonRpcError> {
    let items = project_task_assignments_basic(conn, task_id)?;
    let mut result = Vec::new();
    for item in items {
        let mut item = item;
        if item.status == "completed" && item.execution.is_none() {
            let completed_at = item.completed_at.unwrap_or(0.0);
            let mut deried = resolve_execution_attribution(conn, task_id, &item, completed_at, None);
            deried.attribution_source = "derived".to_string();
            item.execution = Some(deried);
        }
        result.push(item);
    }
    Ok(result)
}

pub(crate) fn current_assignment(
    conn: &Connection,
    task_id: &str,
    step_id: Option<&str>,
    role: Option<&str>,
) -> Result<Option<AssignmentProjection>, DaemonRpcError> {
    Ok(project_task_assignments_basic(conn, task_id)?
        .into_iter()
        .filter(|item| {
            item.is_active()
                && item.step_id.as_deref().map_or(true, |step| {
                    assignment_step_belongs_to_task(conn, task_id, step).unwrap_or(false)
                })
                && step_id.map_or(true, |expected| item.step_id.as_deref() == Some(expected))
                && role.map_or(true, |expected| item.role == expected)
        })
        // assignment_id 是稳定标识符，不代表时间顺序；最新 task event 才是
        // daemon 投影中“当前负责者”的权威排序依据。
        .max_by_key(|item| item.last_event_id))
}

/// Reject an assignment whose step belongs to another task.  The tiny
/// in-memory assignment tests intentionally omit the authority task schema;
/// production task stores always contain `tasks` and `task_steps`, so the
/// compatibility branch is never used by daemon routing.
fn assignment_step_belongs_to_task(
    conn: &Connection,
    task_id: &str,
    step_id: &str,
) -> Result<bool, rusqlite::Error> {
    let has_task_schema: bool = conn.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM sqlite_master
             WHERE type = 'table' AND name IN ('tasks', 'task_steps')
         )",
        [],
        |row| row.get(0),
    )?;
    if !has_task_schema {
        return Ok(true);
    }
    let bound: bool = conn.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM task_steps
             WHERE id = ?1 AND task_id = ?2
         )",
        params![step_id, task_id],
        |row| row.get(0),
    )?;
    Ok(bound)
}

pub(crate) fn queue_assignment(
    tx: &Transaction<'_>,
    task_id: &str,
    step_id: Option<&str>,
    role: &str,
    source_request_id: &str,
    source_event_id: Option<i64>,
    actor_identity: &str,
    actor_session_id: &str,
    seq: i64,
    ts: f64,
) -> Result<Option<String>, DaemonRpcError> {
    if !matches!(role, "executor" | "reviewer" | "adjudicator") {
        return Ok(None);
    }
    if let Some(existing) = current_assignment(tx, task_id, step_id, Some(role))? {
        return Ok(Some(existing.assignment_id));
    }
    let id = assignment_id_for(task_id, step_id, role, source_request_id);
    let reason = json!({
        "assignment_id": id,
        "task_id": task_id,
        "step_id": step_id,
        "role": role,
        "status": "queued",
        "queued_at": ts,
        "source_request_id": source_request_id,
        "source_event_id": source_event_id,
    });
    append_event(tx, task_id, "assignment_queued", &reason, actor_identity, actor_session_id, role, seq, ts)?;
    Ok(Some(id))
}

pub(crate) fn claim_assignment(
    tx: &Transaction<'_>,
    task_id: &str,
    step_id: Option<&str>,
    role: &str,
    holder_agent_id: &str,
    holder_session_id: &str,
    holder_model_id: &str,
    source_request_id: &str,
    actor_identity: &str,
    recovered: bool,
    seq: i64,
    ts: f64,
) -> Result<String, DaemonRpcError> {
    let existing = current_assignment(tx, task_id, step_id, Some(role))?;
    let id = existing
        .as_ref()
        .map(|item| item.assignment_id.clone())
        .unwrap_or_else(|| assignment_id_for(task_id, step_id, role, source_request_id));
    if let Some(previous) = existing {
        if previous.status == "claimed" && previous.holder_session_id == holder_session_id {
            return Ok(id);
        }
        if previous.status == "claimed" && !recovered {
            return Err(DaemonRpcError::new(
                "task_conflict",
                "assignment 已由同角色的其他 session 持有",
            ));
        }
        if recovered {
            let takeover = json!({
                "assignment_id": id,
                "task_id": task_id,
                "step_id": step_id,
                "role": role,
                "status": "takeover",
                "old_holder_agent_id": previous.holder_agent_id,
                "old_holder_session_id": previous.holder_session_id,
                "new_holder_agent_id": holder_agent_id,
                "new_holder_session_id": holder_session_id,
                "takeover_at": ts,
                "source_request_id": source_request_id,
            });
            append_event(tx, task_id, "assignment_takeover", &takeover, actor_identity, holder_session_id, role, seq, ts)?;
        }
    }
    let claimed = json!({
        "assignment_id": id,
        "task_id": task_id,
        "step_id": step_id,
        "role": role,
        "status": "claimed",
        "holder_agent_id": holder_agent_id,
        "holder_session_id": holder_session_id,
        "holder_model_id": holder_model_id,
        "claimed_at": ts,
        "last_heartbeat_at": ts,
        "source_request_id": source_request_id,
    });
    append_event(tx, task_id, "assignment_claimed", &claimed, actor_identity, holder_session_id, role, seq, ts)?;
    Ok(id)
}

/// 漂移 #1 修复（含闭环）：Rust `task.claim` 走事件投影（`task_events`），但 Python
/// 治理层（`db/db_task_leases.py` 的 `assignment_show` / `has_active_assignment`）读取的是
/// 物理表 `task_assignments` 来判断「任务是否有 active assignment」。原 claim 路径从不
/// 写该表，导致它恒为零行 → 任何以该表为权威的网关判定都会 fail-open（误判为「无
/// active assignment」）。此处把事件投影规范化地回写到 `task_assignments`，使两套
/// 派工视图保持最终一致。
///
/// `status` 必须与事件投影对齐：claim 时传 `"active"`，step 完成（report success）时
/// 传 `"completed"`。否则物理表会残留 `active` 孤儿行（与事件投影的 `completed` 冲突），
/// 反而制造新的漂移。因此本函数同时承担「claim 写入」与「完成闭环」两职责。
///
/// `INSERT OR REPLACE` 兼容 claim 重入 / takeover；物理表 `assignment_id` 为 TEXT UNIQUE，
/// 与事件投影的 `A-<sha256>` 同源。
///
/// 该函数属于漂移 #1 的「契约自洽」补偿写，不替代事件投影的权威地位——事件投影
/// 仍是 assignment 状态的唯一真相来源，本写仅用于消除 Python 侧物理表与事件流的漂移。
/// 物理 `task_assignments` 行的 `assignment_id` 必须是「每个 (task, step, role) 一个」的
/// 规范 id，与触发本次写入的 `source_request_id` 无关——否则 claim 写（active）与
/// report 完成写（completed）会派生出两个不同的 `assignment_id`，`INSERT OR REPLACE`
/// 落成两行，永远无法把孤儿 `active` 行收敛为 `completed`，反而制造新的漂移。
/// 因此物理行 id 在 `persist_claimed_assignment` 内部用固定 source 派生，调用方传入的
/// 事件流 id 一律不采用。
const PHYSICAL_ASSIGNMENT_ROW_SOURCE: &str = "physical-task-assignments-row";

pub(crate) fn persist_claimed_assignment(
    tx: &Transaction<'_>,
    workspace_id: i64,
    task_id: &str,
    step_id: Option<&str>,
    role: &str,
    holder_agent_id: &str,
    holder_session_id: &str,
    holder_model_id: &str,
    status: &str,
    ts: f64,
) -> Result<(), DaemonRpcError> {
    // role 兜底（防「空 role 覆写」漂移 #2）：`cw task report` 的 identity 是可选
    // 参数，缺省时 daemon 侧 report_role 为空串；若直接写入，`INSERT OR REPLACE`
    // 会用同一规范 id 覆写 claim 时已写好的 role，导致物理行 role 被清空，
    // 后续按 role 过滤的 assignment 查询（下一棒派工、current_assignment）全部失配。
    // 因此这里 fail-closed 地回填：优先取同 (task, step) 既有物理行的 role。
    let role = if role.trim().is_empty() {
        // 物理表 `task_assignments` 无 step_id 列（per (task, role) 粒度），
        // 故按 task 回填。回填优先级：
        //   ① 既有物理行的非空 role（claim 补偿写已写好的行）；
        //   ② `task_leases` 最近一条 role（report 时 lease 可能已释放但行仍在）；
        //   ③ 均无 → 跳过本次补偿写（宁可不动，也不写空 role 污染查询面）。
        let recovered: Option<String> = tx
            .query_row(
                "SELECT role FROM task_assignments
                 WHERE task_id = ?1 AND role IS NOT NULL AND role <> ''
                 ORDER BY created_at DESC LIMIT 1",
                rusqlite::params![task_id],
                |row| row.get(0),
            )
            .ok()
            .or_else(|| {
                tx.query_row(
                    "SELECT role FROM task_leases
                     WHERE task_id = ?1 AND role IS NOT NULL AND role <> ''
                     ORDER BY acquired_at DESC LIMIT 1",
                    rusqlite::params![task_id],
                    |row| row.get(0),
                )
                .ok()
            });
        match recovered {
            Some(existing) => existing,
            None => return Ok(()),
        }
    } else {
        role.to_string()
    };
    let role = role.as_str();
    // 物理行 id 规范派生：与事件流 id（source 相关）解耦，保证 claim(active) 与
    // report(completed) 命中同一行，从而收敛孤儿 active 行。
    let assignment_id = assignment_id_for(task_id, step_id, role, PHYSICAL_ASSIGNMENT_ROW_SOURCE);
    // 物理表可能尚未随 schema 迁移建立（极旧库）；补偿写失败不应阻断主流程，
    // 但必须显式记录而非静默吞掉，便于审计追踪漂移收敛情况。
    let result = tx.execute(
        "INSERT OR REPLACE INTO task_assignments
         (workspace_id, assignment_id, task_id, role, agent_id, session_id, model_id, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            workspace_id,
            assignment_id,
            task_id,
            role,
            holder_agent_id,
            holder_session_id,
            holder_model_id,
            status,
            ts
        ],
    );
    match result {
        Ok(_) => Ok(()),
        Err(e) => {
            let msg = e.to_string();
            // 表不存在属于可接受的旧库状态（Python 侧会自行建表）；其余错误上抛以便
            // 调用方感知真实的写入失败，避免静默漂移。
            if msg.contains("no such table") {
                Ok(())
            } else {
                Err(DaemonRpcError::internal_error(format!(
                    "回写 task_assignments 失败（漂移 #1 补偿写）: {e}"
                )))
            }
        }
    }
}

fn optional_i64_field(reason: &Value, name: &str) -> Option<i64> {
    reason.get(name).and_then(Value::as_i64)
}

fn parse_execution_attribution(value: &Value) -> Option<ExecutionAttribution> {
    let Some(source_kind) = optional_field(value, "source_kind") else {
        return None;
    };
    Some(ExecutionAttribution {
        source_kind,
        operator_agent_id: field(value, "operator_agent_id").to_string(),
        operator_session_id: field(value, "operator_session_id").to_string(),
        lease_id: optional_field(value, "lease_id"),
        fencing_counter: optional_i64_field(value, "fencing_counter"),
        lease_acquired_at: number_field(value, "lease_acquired_at"),
        lease_closed_at: number_field(value, "lease_closed_at"),
        anchor_ref: optional_field(value, "anchor_ref"),
        anchor_kind: field(value, "anchor_kind").to_string(),
        attribution_source: field(value, "attribution_source").to_string(),
        conflict: optional_field(value, "conflict"),
    })
}

fn parse_finisher_attribution(value: &Value) -> Option<FinisherAttribution> {
    let Some(via) = optional_field(value, "via") else {
        return None;
    };
    Some(FinisherAttribution {
        actor_identity: field(value, "actor_identity").to_string(),
        actor_session_id: field(value, "actor_session_id").to_string(),
        completed_at: number_field(value, "completed_at").unwrap_or(0.0),
        via,
    })
}

fn normal_step(step: Option<&str>) -> Option<&str> {
    step.filter(|value| !value.trim().is_empty())
}

fn same_step(anchor_step: Option<&str>, assignment_step: Option<&str>) -> bool {
    match (normal_step(assignment_step), normal_step(anchor_step)) {
        (Some(a), Some(b)) => a.trim() == b.trim(),
        (None, None) => true,
        _ => false,
    }
}

fn same_anchor_role(anchor_role: &str, assignment_role: &str) -> bool {
    if anchor_role.trim().is_empty() {
        return true;
    }
    let ca = canonical_claim_role(anchor_role);
    let cb = canonical_claim_role(assignment_role);
    if ca == "reviewer" && cb == "reviewer" {
        return true;
    }
    anchor_role.trim() == assignment_role.trim()
}

fn task_workspace_for_lease_check(conn: &Connection, task_id: &str) -> Option<i64> {
    match conn.query_row(
        "SELECT workspace_id FROM task_workspace_bindings WHERE task_id = ?1",
        params![task_id],
        |r| r.get::<_, i64>(0),
    ) {
        Ok(value) => Some(value),
        Err(_) => None,
    }
}

fn parse_expires_from_detail(detail: &str) -> Option<f64> {
    let marker = "expires_at=";
    let Some(start) = detail.find(marker) else {
        return None;
    };
    let rest = &detail[start + marker.len()..];
    rest.trim().parse::<f64>().ok()
}

fn load_lease_segments(
    conn: &Connection,
    task_id: &str,
    target_canonical_role: &str,
) -> Result<Vec<LeaseSeagment>, DaemonRpcError> {
    let mut stmt = match conn
        .prepare(
            "SELECT lease_id, role, event_type, fencing_counter, event_at,
                    actor_agent_id, actor_session_id, detail
             FROM task_lease_events
             WHERE task_id = ?1
             ORDER BY event_at ASC, id ASC",
        )
        .ok()
    {
        Some(stmt) => stmt,
        None => return Ok(Vec::new()),
    };
    let rows = stmt
        .query_map(params![task_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("读取租约事件失败: {e}")))?;
    let mut segments: BTreeMap<String, LeaseSeagment> = BTreeMap::new();
    for row in rows {
        let (
            lease_id,
            role,
            event_type,
            fencing_counter,
            event_at,
            actor_agent_id,
            actor_session_id,
            detail,
        ) = row.map_err(|e| DaemonRpcError::internal_error(format!("映射租约事件失败: {e}")))?;
        if canonical_claim_role(role.as_str()) != target_canonical_role {
            continue;
        }
        match event_type.as_str() {
            "acquire" => {
                segments.insert(
                    lease_id.clone(),
                    LeaseSeagment {
                        lease_id,
                        fencing_counter,
                        holder_agent_id: actor_agent_id,
                        holder_session_id: actor_session_id,
                        started_at: event_at,
                        expires_at: parse_expires_from_detail(&detail).unwrap_or(event_at),
                        terminated_at: None,
                    },
                );
            }
            "renew" => {
                if let Some(seg) = segments.get_mut(&lease_id) {
                    if let Some(expires) = parse_expires_from_detail(&detail) {
                        seg.expires_at = expires;
                    }
                }
            }
            "release" | "expire" => {
                if let Some(seg) = segments.get_mut(&lease_id) {
                    if seg.terminated_at.is_none() {
                        seg.terminated_at = Some(event_at);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(segments.into_values().collect())
}

fn lease_segment_covers(seg: &LeaseSeagment, at: f64) -> bool {
    if at < seg.started_at {
        return false;
    }
    if let Some(end) = seg.terminated_at {
        // 提前终止（release/expire）优先于自然到期等值边界：终止时刻之后（含等值）不覆盖。
        if end <= seg.expires_at {
            return at < end;
        }
    }
    // 与 daemon 自身 `now > expires_at` 判定对齐：锚点 == expires_at 视为仍有效。
    at <= seg.expires_at
}

fn collect_reported_anchors(
    conn: &Connection,
    task_id: &str,
    assignment: &AssignmentProjection,
    completed_at: f64,
) -> Result<Vec<WorkAnchor>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT event_id, step_id, agent_session_id, actor_identity,
                authoritative_timestamp, request_id
         FROM task_events
         WHERE task_id = ?1 AND reason_code = 'reported'
           AND authoritative_timestamp >= ?2 AND authoritative_timestamp <= ?3
         ORDER BY event_id ASC",
    )?;
    let rows = stmt.query_map(params![task_id, assignment.queued_at, completed_at], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, Option<String>>(1)?.unwrap_or_default(),
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, f64>(4)?,
            row.get::<_, Option<String>>(5)?.unwrap_or_default(),
        ))
    })?;
    let mut anchors = Vec::new();
    for row in rows {
        let (event_id, step_id, session_id, actor_identity, at, request_id) = row?;
        if !same_step(assignment.step_id.as_deref(), Some(step_id.as_str())) {
            continue;
        }
        anchors.push(WorkAnchor {
            kind: "reported".to_string(),
            reference: if request_id.trim().is_empty() {
                format!("event-{event_id}")
            } else {
                request_id.clone()
            },
            at,
            actor_agent_id: actor_identity,
            actor_session_id: session_id,
            fencing_counter: None,
        });
    }
    Ok(anchors)
}

fn collect_verdict_anchors(
    conn: &Connection,
    task_id: &str,
    assignment: &AssignmentProjection,
    completed_at: f64,
) -> Result<Vec<WorkAnchor>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT verdict_id, step_id, submitted_at, reviewer_identity
         FROM task_verdict_events
         WHERE task_id = ?1
         ORDER BY submitted_at ASC, verdict_id ASC",
    )?;
    let rows = stmt.query_map(params![task_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?.unwrap_or_default(),
            row.get::<_, f64>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let mut anchors = Vec::new();
    for row in rows {
        let (verdict_id, step_id, at, reviewer_identity) = row?;
        if at < assignment.queued_at || at > completed_at {
            continue;
        }
        if !same_step(assignment.step_id.as_deref(), Some(step_id.as_str())) {
            continue;
        }
        let identity = serde_json::from_str::<Value>(&reviewer_identity).unwrap_or(Value::Null);
        let mut actor_agent_id = String::new();
        let mut actor_session_id = String::new();
        let mut anchor_role = String::new();
        if let Some(person) = identity.get("identity") {
            actor_agent_id = field(person, "agent_id").to_string();
            actor_session_id = field(person, "session_id").to_string();
            anchor_role = field(person, "role").to_string();
        }
        if !same_anchor_role(&anchor_role, &assignment.role) {
            continue;
        }
        anchors.push(WorkAnchor {
            kind: "verdict".to_string(),
            reference: verdict_id,
            at,
            actor_agent_id,
            actor_session_id,
            fencing_counter: None,
        });
    }
    Ok(anchors)
}

fn collect_handoff_anchors(
    conn: &Connection,
    task_id: &str,
    assignment: &AssignmentProjection,
    completed_at: f64,
) -> Result<Vec<WorkAnchor>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT event_id, reason, agent_session_id, actor_identity, authoritative_timestamp
         FROM task_events
         WHERE task_id = ?1 AND reason_code = 'handoff_structured'
         ORDER BY event_id ASC",
    )?;
    let rows = stmt.query_map(params![task_id], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, f64>(4)?,
        ))
    })?;
    let mut anchors = Vec::new();
    for row in rows {
        let (event_id, raw_reason, session_id, actor_identity, at) = row?;
        if at < assignment.queued_at || at > completed_at {
            continue;
        }
        let reason = serde_json::from_str::<Value>(&raw_reason).unwrap_or(Value::Null);
        let from_role = field(&reason, "from_role").to_string();
        if canonical_claim_role(from_role.as_str()) != "adjudicator" {
            continue;
        }
        if !same_anchor_role(&from_role, &assignment.role) {
            continue;
        }
        let anchor_step = field(&reason, "step_id").to_string();
        if !same_step(assignment.step_id.as_deref(), Some(anchor_step.as_str())) {
            continue;
        }
        let reference = optional_field(&reason, "handoff_event_id")
            .unwrap_or_else(|| format!("event-{event_id}"));
        anchors.push(WorkAnchor {
            kind: "handoff_structured".to_string(),
            reference,
            at,
            actor_agent_id: actor_identity,
            actor_session_id: session_id,
            fencing_counter: optional_i64_field(&reason, "fencing_counter"),
        });
    }
    Ok(anchors)
}

fn collect_work_anchors(
    conn: &Connection,
    task_id: &str,
    assignment: &AssignmentProjection,
    completed_at: f64,
    source: Option<&CompletionSource>,
) -> Vec<WorkAnchor> {
    if let Some(src) = source {
        if let Some(hint) = src.anchor_hint.as_ref() {
            return vec![WorkAnchor {
                kind: hint.anchor_kind.clone(),
                reference: hint.anchor_ref.clone(),
                at: hint.anchor_at,
                actor_agent_id: hint.actor_agent_id.clone(),
                actor_session_id: hint.actor_session_id.clone(),
                fencing_counter: None,
            }];
        }
    }
    let canonical = canonical_claim_role(assignment.role.as_str());
    let collected = match canonical {
        "executor" => collect_reported_anchors(conn, task_id, assignment, completed_at),
        "reviewer" => collect_verdict_anchors(conn, task_id, assignment, completed_at),
        "adjudicator" => collect_handoff_anchors(conn, task_id, assignment, completed_at),
        _ => Ok(Vec::new()),
    };
    collected.unwrap_or_default()
}

fn resolve_execution_attribution(
    conn: &Connection,
    task_id: &str,
    assignment: &AssignmentProjection,
    completed_at: f64,
    source: Option<&CompletionSource>,
) -> ExecutionAttribution {
    let mut result = ExecutionAttribution {
        source_kind: "unknown".to_string(),
        operator_agent_id: String::new(),
        operator_session_id: String::new(),
        lease_id: None,
        fencing_counter: None,
        lease_acquired_at: None,
        lease_closed_at: None,
        anchor_ref: None,
        anchor_kind: "none".to_string(),
        attribution_source: "recorded".to_string(),
        conflict: None,
    };
    let anchors = collect_work_anchors(conn, task_id, assignment, completed_at, source);
    if anchors.is_empty() {
        result.conflict = Some("no_work_anchor".to_string());
        return result;
    }
    if anchors.len() > 1 {
        result.anchor_kind = anchors[0].kind.clone();
        result.anchor_ref = Some(anchors[0].reference.clone());
        result.conflict = Some("anchor_ambiguous".to_string());
        return result;
    }
    let anchor = &anchors[0];
    result.anchor_kind = anchor.kind.clone();
    result.anchor_ref = Some(anchor.reference.clone());

    let workspace = task_workspace_for_lease_check(conn, task_id);
    let target_role = canonical_claim_role(assignment.role.as_str());
    let mut lease: Option<LeaseSeagment> = None;
    let mut lease_conflict: Option<String> = None;

    if workspace.is_none() {
        // 测试库兼容：无 workspace 绑定时跳过租约核验，如实标 lease_unverified。
        lease_conflict = Some("lease_unverified".to_string());
    } else {
        let segments = load_lease_segments(conn, task_id, target_role).unwrap_or_default();
        let mut same_second = false;
        for a in &segments {
            if let Some(end) = a.terminated_at {
                if end == anchor.at {
                    for b in &segments {
                        if b.lease_id != a.lease_id && b.started_at == end {
                            same_second = true;
                        }
                    }
                }
            }
        }
        if same_second {
            lease_conflict = Some("same_second_ambiguous".to_string());
        } else {
            let mut candidates = Vec::new();
            for seg in &segments {
                if lease_segment_covers(seg, anchor.at) {
                    candidates.push(seg.clone());
                }
            }
            if candidates.len() > 1 {
                lease_conflict = Some("lease_ambiguous".to_string());
            } else if candidates.len() == 1 {
                let seg = &candidates[0];
                let mut fencing_mismatch = false;
                if let Some(evidence_fencing) = anchor.fencing_counter {
                    if evidence_fencing != seg.fencing_counter {
                        fencing_mismatch = true;
                    }
                }
                if let Some(src) = source {
                    if let Some(lease_ref) = src.lease_ref.as_ref() {
                        if lease_ref.fencing_counter != seg.fencing_counter {
                            fencing_mismatch = true;
                        }
                    }
                }
                lease = Some(seg.clone());
                if fencing_mismatch {
                    lease_conflict = Some("fencing_mismatch".to_string());
                }
            }
        }
    }

    if let Some(seg) = lease.as_ref() {
        result.lease_id = Some(seg.lease_id.clone());
        result.fencing_counter = Some(seg.fencing_counter);
        result.lease_acquired_at = Some(seg.started_at);
        result.lease_closed_at = seg.terminated_at;
    }
    if let Some(code) = lease_conflict.as_ref() {
        if code != "lease_unverified" {
            result.conflict = Some(code.clone());
            return result;
        }
    }

    let has_claim = assignment.claimed_at.is_some();
    let action_session = anchor.actor_session_id.trim();
    match lease.as_ref() {
        Some(seg) => {
            let lease_session = seg.holder_session_id.trim();
            let lease_agent = seg.holder_agent_id.trim();
            if has_claim {
                let claim_session = assignment.holder_session_id.trim();
                let claim_agent = assignment.holder_agent_id.trim();
                if claim_session == lease_session && lease_session == action_session {
                    result.source_kind = "claim-driven".to_string();
                    result.operator_agent_id = claim_agent.to_string();
                    result.operator_session_id = claim_session.to_string();
                } else if action_session == lease_session {
                    result.source_kind = "claim-driven".to_string();
                    result.operator_agent_id = lease_agent.to_string();
                    result.operator_session_id = lease_session.to_string();
                    result.conflict = Some("claim_lease_mismatch".to_string());
                } else {
                    result.conflict = Some("identity_unconfirmed".to_string());
                }
            } else {
                if action_session == lease_session {
                    result.source_kind = "lease-driven".to_string();
                    result.operator_agent_id = lease_agent.to_string();
                    result.operator_session_id = lease_session.to_string();
                } else {
                    result.conflict = Some("actor_lease_mismatch".to_string());
                }
            }
        }
        None => {
            if has_claim {
                if action_session == assignment.holder_session_id.trim() && !action_session.is_empty() {
                    result.source_kind = "claim-driven".to_string();
                    result.operator_agent_id = assignment.holder_agent_id.clone();
                    result.operator_session_id = assignment.holder_session_id.clone();
                    result.conflict = Some("lease_unverified".to_string());
                } else {
                    result.source_kind = "claim-driven".to_string();
                    result.conflict = Some("identity_unconfirmed".to_string());
                }
            } else {
                result.conflict = Some(lease_conflict.unwrap_or_else(|| "no_claim_no_lease".to_string()));
            }
        }
    }
    result
}

fn resolve_finisher_via(
    tx: &Transaction<'_>,
    task_id: &str,
    actor_session_id: &str,
    ts: f64,
    source: Option<&CompletionSource>,
) -> String {
    if let Some(src) = source {
        if !src.via.trim().is_empty() {
            return src.via.clone();
        }
    }
    // 唯一例外（v1-R4/E8）：仅当本次事务内已存在该 task 的 claim_recovered 事件
    // （同时刻、同完成会话）时，可只读探测标 via=claim_recover；历史旧行不采信。
    let confirmed: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM task_events
             WHERE task_id = ?1 AND reason_code = 'claim_recovered'
               AND agent_session_id = ?2 AND authoritative_timestamp = ?3",
            params![task_id, actor_session_id, ts],
            |row| row.get::<_, i64>(0),
        )
        .unwrap_or_default();
    if confirmed > 0 {
        "claim_recover".to_string()
    } else {
        "unknown".to_string()
    }
}

pub(crate) fn complete_assignments_attributed(
    tx: &Transaction<'_>,
    task_id: &str,
    step_id: Option<&str>,
    role: Option<&str>,
    actor_identity: &str,
    actor_session_id: &str,
    seq: i64,
    ts: f64,
    source: Option<CompletionSource>,
) -> Result<Vec<String>, DaemonRpcError> {
    let via = resolve_finisher_via(tx, task_id, actor_session_id, ts, source.as_ref());
    let active: Vec<_> = project_task_assignments_basic(tx, task_id)?
        .into_iter()
        .filter(|item| {
            item.is_active()
                && step_id.map_or(true, |expected| item.step_id.as_deref() == Some(expected))
                && role.map_or(true, |expected| item.role == expected)
        })
        .collect();
    let mut completed = Vec::new();
    for item in active {
        let execution = resolve_execution_attribution(tx, task_id, &item, ts, source.as_ref());
        let finisher = FinisherAttribution {
            actor_identity: actor_identity.to_string(),
            actor_session_id: actor_session_id.to_string(),
            completed_at: ts,
            via: via.clone(),
        };
        let reason = json!({
            "assignment_id": item.assignment_id,
            "task_id": task_id,
            "step_id": item.step_id,
            "role": item.role,
            "status": "completed",
            "completed_at": ts,
            "execution": execution.as_value(),
            "finisher": finisher.as_value(),
        });
        append_event(tx, task_id, "assignment_completed", &reason, actor_identity, actor_session_id, &item.role, seq, ts)?;
        completed.push(item.assignment_id);
    }
    Ok(completed)
}

/// 旧签名（逐参数不变；lease.rs:1211 等白名单外调用方零改动）：薄委托到 attributed，
/// source=None → via=unknown（含同事务 claim_recovered 可证时提升为 claim_recover）。
pub(crate) fn complete_assignments(
    tx: &Transaction<'_>,
    task_id: &str,
    step_id: Option<&str>,
    role: Option<&str>,
    actor_identity: &str,
    actor_session_id: &str,
    seq: i64,
    ts: f64,
) -> Result<Vec<String>, DaemonRpcError> {
    complete_assignments_attributed(
        tx,
        task_id,
        step_id,
        role,
        actor_identity,
        actor_session_id,
        seq,
        ts,
        None,
    )
}

/// close 终局：把任务的全部 active assignment 收敛为 completed。
///
/// 事件投影（权威）与物理表（Python 治理面）必须在同一事务内同时收敛，
/// 否则 close 后仍可观察到可领取 assignment（T-1793614942434-83a49fb4：
/// closed 卡残留 queued adjudicator assignment）。
/// 返回被收敛的事件投影 assignment_id。
pub(crate) fn finalize_task_assignments(
    tx: &Transaction<'_>,
    task_id: &str,
    actor_identity: &str,
    actor_session_id: &str,
    seq: i64,
    ts: f64,
) -> Result<Vec<String>, DaemonRpcError> {
    let completed = complete_assignments_attributed(
        tx,
        task_id,
        None,
        None,
        actor_identity,
        actor_session_id,
        seq,
        ts,
        Some(CompletionSource::via_only("close_s6")),
    )?;
    let result = tx.execute(
        "UPDATE task_assignments SET status = 'completed'
         WHERE task_id = ?1 AND status = 'active'",
        params![task_id],
    );
    match result {
        Ok(_) => Ok(completed),
        // 旧库可能尚无 task_assignments（与 persist_claimed_assignment 同款兼容）；
        // 事件投影已收敛，物理表缺位不构成漂移。
        Err(e) if e.to_string().contains("no such table") => Ok(completed),
        Err(e) => Err(DaemonRpcError::internal_error(format!(
            "close 收敛 task_assignments 失败: {e}"
        ))),
    }
}

pub(crate) fn heartbeat_assignment(
    tx: &Transaction<'_>,
    task_id: &str,
    assignment_id: &str,
    holder_agent_id: &str,
    holder_session_id: &str,
    holder_model_id: &str,
    actor_identity: &str,
    request_id: &str,
    seq: i64,
    ts: f64,
) -> Result<AssignmentProjection, DaemonRpcError> {
    let current = project_task_assignments_basic(tx, task_id)?
        .into_iter()
        .find(|item| item.assignment_id == assignment_id && item.is_active())
        .ok_or_else(|| DaemonRpcError::new("E_ASSIGNMENT_NOT_ACTIVE", "assignment 不存在或已结束"))?;
    if current.status != "claimed"
        || current.holder_session_id != holder_session_id
        || (!current.holder_agent_id.is_empty() && current.holder_agent_id != holder_agent_id)
    {
        return Err(DaemonRpcError::new(
            "E_ASSIGNMENT_HOLDER_MISMATCH",
            "heartbeat 只能由当前 assignment holder 的同一 session 提交",
        ));
    }
    let last = current.last_heartbeat_at.or(current.claimed_at).unwrap_or(current.queued_at);
    if ts - last > STALE_AFTER_SECS {
        return Err(DaemonRpcError::new(
            "E_ASSIGNMENT_STALE",
            "assignment 已超过 heartbeat stale 窗口，请由同角色 claim 接管",
        ));
    }
    let reason = json!({
        "assignment_id": assignment_id,
        "task_id": task_id,
        "step_id": current.step_id,
        "role": current.role,
        "status": "claimed",
        "holder_agent_id": holder_agent_id,
        "holder_session_id": holder_session_id,
        "holder_model_id": holder_model_id,
        "last_heartbeat_at": ts,
        "request_id": request_id,
    });
    append_event(tx, task_id, "assignment_heartbeat", &reason, actor_identity, holder_session_id, &current.role, seq, ts)?;
    project_task_assignments_basic(tx, task_id)?
        .into_iter()
        .find(|item| item.assignment_id == assignment_id)
        .ok_or_else(|| DaemonRpcError::internal_error("heartbeat 后无法重建 assignment 投影"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE task_events (
                event_id INTEGER PRIMARY KEY AUTOINCREMENT,
                task_id TEXT NOT NULL, from_status TEXT, to_status TEXT,
                reason_code TEXT, reason TEXT, actor_identity TEXT,
                agent_session_id TEXT, role TEXT, monotonic_seq INTEGER,
                authoritative_timestamp REAL
            );",
        )
        .unwrap();
        conn
    }

    #[test]
    fn queue_claim_heartbeat_and_complete_are_replayable_events() {
        let mut conn = conn();
        let tx = conn.transaction().unwrap();
        let id = queue_assignment(&tx, "T-1", Some("S-1"), "reviewer", "req-1", Some(7), "actor", "sess-r", 1, 10.0)
            .unwrap()
            .unwrap();
        claim_assignment(&tx, "T-1", Some("S-1"), "reviewer", "agent-r", "sess-r", "m", "req-2", "actor", false, 2, 11.0).unwrap();
        let hb = heartbeat_assignment(&tx, "T-1", &id, "agent-r", "sess-r", "m", "actor", "req-3", 3, 12.0).unwrap();
        assert_eq!(hb.last_heartbeat_at, Some(12.0));
        complete_assignments(&tx, "T-1", Some("S-1"), Some("reviewer"), "actor", "sess-r", 4, 13.0).unwrap();
        tx.commit().unwrap();
        let projection = project_task_assignments(&conn, "T-1").unwrap();
        assert_eq!(projection[0].status, "completed");
        assert_eq!(projection[0].last_heartbeat_at, Some(12.0));
    }

    #[test]
    fn stale_takeover_is_same_assignment_and_keeps_audit_event() {
        let mut conn = conn();
        let tx = conn.transaction().unwrap();
        let id = queue_assignment(&tx, "T-2", None, "executor", "req-1", None, "a", "old", 1, 10.0).unwrap().unwrap();
        claim_assignment(&tx, "T-2", None, "executor", "old-agent", "old", "m", "req-2", "a", false, 2, 11.0).unwrap();
        claim_assignment(&tx, "T-2", None, "executor", "new-agent", "new", "m", "req-3", "a", true, 3, 20.0).unwrap();
        tx.commit().unwrap();
        let projection = project_task_assignments(&conn, "T-2").unwrap();
        assert_eq!(projection[0].assignment_id, id);
        assert_eq!(projection[0].holder_session_id, "new");
        let takeover_count: i64 = conn.query_row("SELECT COUNT(*) FROM task_events WHERE reason_code='assignment_takeover'", [], |r| r.get(0)).unwrap();
        assert_eq!(takeover_count, 1);
    }

    #[test]
    fn replayed_queue_and_same_holder_claim_are_idempotent() {
        let mut conn = conn();
        let tx = conn.transaction().unwrap();
        let first = queue_assignment(
            &tx, "T-replay", Some("S-replay"), "reviewer", "req-queue", None,
            "actor", "session", 1, 10.0,
        ).unwrap().unwrap();
        let replayed_queue = queue_assignment(
            &tx, "T-replay", Some("S-replay"), "reviewer", "req-queue", None,
            "actor", "session", 2, 11.0,
        ).unwrap().unwrap();
        assert_eq!(replayed_queue, first);

        let first_claim = claim_assignment(
            &tx, "T-replay", Some("S-replay"), "reviewer", "agent", "session", "m",
            "req-claim", "actor", false, 3, 12.0,
        ).unwrap();
        let replayed_claim = claim_assignment(
            &tx, "T-replay", Some("S-replay"), "reviewer", "agent", "session", "m",
            "req-claim-replay", "actor", false, 4, 13.0,
        ).unwrap();
        assert_eq!(replayed_claim, first_claim);
        tx.commit().unwrap();

        let queued_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM task_events WHERE task_id='T-replay' AND reason_code='assignment_queued'",
            [], |r| r.get(0),
        ).unwrap();
        let claimed_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM task_events WHERE task_id='T-replay' AND reason_code='assignment_claimed'",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(queued_count, 1, "重复 queue 不得复制 assignment");
        assert_eq!(claimed_count, 1, "同 holder 重放 claim 不得复制事件");
    }

    #[test]
    fn second_same_role_holder_is_rejected_until_stale_takeover() {
        let mut conn = conn();
        let tx = conn.transaction().unwrap();
        queue_assignment(
            &tx, "T-conflict", None, "executor", "req-queue", None,
            "actor", "old-session", 1, 10.0,
        ).unwrap();
        claim_assignment(
            &tx, "T-conflict", None, "executor", "old-agent", "old-session", "m",
            "req-old", "actor", false, 2, 11.0,
        ).unwrap();

        let conflict = claim_assignment(
            &tx, "T-conflict", None, "executor", "new-agent", "new-session", "m",
            "req-new", "actor", false, 3, 12.0,
        ).unwrap_err();
        assert_eq!(conflict.code, "task_conflict");

        let id = claim_assignment(
            &tx, "T-conflict", None, "executor", "new-agent", "new-session", "m",
            "req-new", "actor", true, 4, 13.0,
        ).unwrap();
        tx.commit().unwrap();
        let projection = project_task_assignments(&conn, "T-conflict").unwrap();
        assert_eq!(projection[0].assignment_id, id);
        assert_eq!(projection[0].holder_session_id, "new-session");
        let takeover_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM task_events WHERE task_id='T-conflict' AND reason_code='assignment_takeover'",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(takeover_count, 1, "接管必须留下不可变审计事件");
    }

    #[test]
    fn claim_persists_normalized_row_into_task_assignments() {
        // 漂移 #1 回归：Rust `task.claim` 走事件投影，但 Python 治理层
        // （`db/db_task_leases.py`）读物理表 `task_assignments` 判「有无 active
        // assignment」。修复后 `persist_claimed_assignment` 必须在 claim 同事务内
        // 把规范化行回写该表，否则会 fail-open。
        let mut conn = conn();
        conn.execute_batch(
            "CREATE TABLE task_assignments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id INTEGER NOT NULL,
                assignment_id TEXT NOT NULL UNIQUE,
                task_id TEXT NOT NULL,
                role TEXT NOT NULL,
                agent_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                model_id TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at REAL NOT NULL
            );",
        )
        .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        queue_assignment(
            &tx, "T-persist", Some("S-persist"), "executor", "req-queue", None,
            "actor", "exec-session", 1, 10.0,
        )
        .unwrap();
        claim_assignment(
            &tx, "T-persist", Some("S-persist"), "executor", "exec-agent", "exec-session", "exec-model",
            "req-claim", "actor", false, 2, 11.0,
        )
        .unwrap();
        persist_claimed_assignment(
            &tx,
            7,
            "T-persist",
            Some("S-persist"),
            "executor",
            "exec-agent",
            "exec-session",
            "exec-model",
            "active",
            11.0,
        )
        .unwrap();
        tx.commit().unwrap();

        let expected_physical_id =
            assignment_id_for("T-persist", Some("S-persist"), "executor", PHYSICAL_ASSIGNMENT_ROW_SOURCE);
        let row: (String, String, String, String, String) = conn
            .query_row(
                "SELECT assignment_id, task_id, role, agent_id, status
                 FROM task_assignments WHERE task_id = 'T-persist'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(row.0, expected_physical_id, "回写的 assignment_id 必须是规范物理行 id");
        assert_eq!(row.1, "T-persist");
        assert_eq!(row.2, "executor");
        assert_eq!(row.3, "exec-agent");
        assert_eq!(row.4, "active", "回写行必须是 active 状态");

        // 事件投影仍为真源：回写不应改变投影内容。事件流 id 由 queue 时的
        // source_request_id 派生（claim 复用已排队 id），与物理行规范 id 解耦，
        // 这里独立校验投影一致。
        let expected_event_id =
            assignment_id_for("T-persist", Some("S-persist"), "executor", "req-queue");
        let projection = project_task_assignments(&conn, "T-persist").unwrap();
        assert_eq!(projection[0].assignment_id, expected_event_id);
        assert_eq!(projection[0].status, "claimed");
    }

    #[test]
    fn completion_finalizes_task_assignments_row_to_completed() {
        // 漂移 #1 闭环回归：claim 写入 active 行后，step 完成必须把物理
        // `task_assignments` 行收敛为 `completed`，否则残留孤儿 active 行会与
        // 事件投影的 `completed` 冲突，制造新的「误判有 active assignment」漂移。
        let mut conn = conn();
        conn.execute_batch(
            "CREATE TABLE task_assignments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id INTEGER NOT NULL,
                assignment_id TEXT NOT NULL UNIQUE,
                task_id TEXT NOT NULL,
                role TEXT NOT NULL,
                agent_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                model_id TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at REAL NOT NULL
            );",
        )
        .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        queue_assignment(
            &tx, "T-finalize", Some("S-finalize"), "executor", "req-queue", None,
            "actor", "exec-session", 1, 10.0,
        )
        .unwrap();
        claim_assignment(
            &tx, "T-finalize", Some("S-finalize"), "executor", "exec-agent", "exec-session", "exec-model",
            "req-claim", "actor", false, 2, 11.0,
        )
        .unwrap();
        persist_claimed_assignment(
            &tx, 7, "T-finalize", Some("S-finalize"),
            "executor", "exec-agent", "exec-session", "exec-model", "active", 11.0,
        )
        .unwrap();

        // 模拟 step 完成：同一 (task, step, role) 复用规范物理行 id 写 completed，
        // 必须命中同一行（INSERT OR REPLACE），不得复制出行。
        persist_claimed_assignment(
            &tx, 7, "T-finalize", Some("S-finalize"),
            "executor", "exec-agent", "exec-session", "exec-model", "completed", 12.0,
        )
        .unwrap();
        tx.commit().unwrap();

        let (status,): (String,) = conn
            .query_row(
                "SELECT status FROM task_assignments WHERE task_id = 'T-finalize'",
                [],
                |r| Ok((r.get(0)?,)),
            )
            .unwrap();
        assert_eq!(status, "completed", "完成补偿写必须把行收敛为 completed");

        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_assignments WHERE task_id = 'T-finalize'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "active 与 completed 必须是同一行的更新，不得复制");
    }

    #[test]
    fn finalize_task_assignments_completes_projection_and_physical_rows() {
        // close 终局回归：closed 卡不得残留 queued/claimed assignment
        // （T-1793614942434-83a49fb4）。事件投影与物理表必须同时收敛。
        let mut conn = conn();
        conn.execute_batch(
            "CREATE TABLE task_assignments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id INTEGER NOT NULL,
                assignment_id TEXT NOT NULL UNIQUE,
                task_id TEXT NOT NULL,
                role TEXT NOT NULL,
                agent_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                model_id TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at REAL NOT NULL
            );",
        )
        .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        let queued = queue_assignment(
            &tx, "T-close", Some("S-close"), "executor", "req-queue", None,
            "actor", "exec-session", 1, 10.0,
        )
        .unwrap()
        .unwrap();
        let claimed = claim_assignment(
            &tx, "T-close", Some("S-close"), "reviewer", "rev-agent", "rev-session",
            "rev-model", "req-claim", "actor", false, 2, 11.0,
        )
        .unwrap();
        // 两条物理 active 行（Python 治理面可观察的「可领取」状态）。
        persist_claimed_assignment(
            &tx, 7, "T-close", Some("S-close"),
            "executor", "exec-agent", "exec-session", "exec-model", "active", 11.0,
        )
        .unwrap();
        persist_claimed_assignment(
            &tx, 7, "T-close", Some("S-close"),
            "reviewer", "rev-agent", "rev-session", "rev-model", "active", 11.0,
        )
        .unwrap();

        let completed =
            finalize_task_assignments(&tx, "T-close", "actor", "close-session", 3, 12.0).unwrap();
        tx.commit().unwrap();

        assert_eq!(completed.len(), 2, "queued 与 claimed 都必须被收敛");
        assert!(completed.contains(&queued));
        assert!(completed.contains(&claimed));

        let projection = project_task_assignments(&conn, "T-close").unwrap();
        assert!(projection.iter().all(|item| !item.is_active()));
        assert!(projection.iter().all(|item| item.status == "completed"));

        let active_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_assignments
                 WHERE task_id = 'T-close' AND status = 'active'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(active_rows, 0, "close 后物理表不得残留 active 行");
        let completed_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_assignments
                 WHERE task_id = 'T-close' AND status = 'completed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(completed_rows, 2);
    }

    #[test]
    fn persist_does_not_blank_role_when_identity_absent() {
        // 漂移 #2 回归：`cw task report` 的 identity 是可选参数，缺省时
        // 完成补偿写会拿到空 role。修复前它用同一规范 id 覆写 claim 行，
        // 把 role 清空（实测污染 17 行，含 G4 卡），导致按 role 过滤的
        // assignment 查询永久失配。修复后必须回填既有 role，绝不写空值。
        let mut conn = conn();
        conn.execute_batch(
            "CREATE TABLE task_assignments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id INTEGER NOT NULL,
                assignment_id TEXT NOT NULL UNIQUE,
                task_id TEXT NOT NULL,
                role TEXT NOT NULL,
                agent_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                model_id TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at REAL NOT NULL
            );",
        )
        .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        // claim 侧正常写 role=executor
        persist_claimed_assignment(
            &tx, 7, "T-norole", Some("S-norole"),
            "executor", "exec-agent", "exec-session", "exec-model", "active", 11.0,
        )
        .unwrap();
        // report 侧 identity 缺失 → role 传空串
        persist_claimed_assignment(
            &tx, 7, "T-norole", Some("S-norole"),
            "", "exec-agent", "exec-session", "exec-model", "completed", 12.0,
        )
        .unwrap();
        tx.commit().unwrap();

        let row: (String, String) = conn
            .query_row(
                "SELECT role, status FROM task_assignments WHERE task_id = 'T-norole'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(row.0, "executor", "空 role 必须回填既有 role，不得清空");
        assert_eq!(row.1, "completed", "状态仍应收敛为 completed");

        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_assignments WHERE task_id = 'T-norole'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "回填后仍命中同一行，不得派生新行");
    }

    #[test]
    fn persist_skips_write_when_no_role_available() {
        // 无既有行且 role 为空时，补偿写必须跳过（返回 Ok），
        // 而不是写入 role='' 污染行。事件投影仍是权威来源。
        let mut conn = conn();
        conn.execute_batch(
            "CREATE TABLE task_assignments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id INTEGER NOT NULL,
                assignment_id TEXT NOT NULL UNIQUE,
                task_id TEXT NOT NULL,
                role TEXT NOT NULL,
                agent_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                model_id TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at REAL NOT NULL
            );",
        )
        .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        persist_claimed_assignment(
            &tx, 7, "T-empty", Some("S-empty"),
            "", "agent", "session", "model", "completed", 12.0,
        )
        .unwrap();
        tx.commit().unwrap();

        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_assignments WHERE task_id = 'T-empty'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0, "无 role 可回填时不得写入空 role 行");
    }

    #[test]
    fn heartbeat_rejects_assignment_after_stale_timeout() {
        let mut conn = conn();
        let tx = conn.transaction().unwrap();
        let id = queue_assignment(
            &tx, "T-timeout", None, "executor", "req-queue", None,
            "actor", "session", 1, 10.0,
        ).unwrap().unwrap();
        claim_assignment(
            &tx, "T-timeout", None, "executor", "agent", "session", "m",
            "req-claim", "actor", false, 2, 11.0,
        ).unwrap();
        let stale = heartbeat_assignment(
            &tx, "T-timeout", &id, "agent", "session", "m", "actor", "req-hb",
            3, 11.0 + STALE_AFTER_SECS + 1.0,
        ).unwrap_err();
        assert_eq!(stale.code, "E_ASSIGNMENT_STALE");
        tx.commit().unwrap();
        let heartbeat_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM task_events WHERE task_id='T-timeout' AND reason_code='assignment_heartbeat'",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(heartbeat_count, 0, "stale heartbeat 不得写入伪续租事件");
    }

    #[test]
    fn current_assignment_follows_event_order_not_assignment_id_order() {
        let mut conn = conn();
        let tx = conn.transaction().unwrap();
        queue_assignment(
            &tx, "T-current", Some("S-review"), "reviewer", "req-review", None,
            "actor", "reviewer-session", 1, 10.0,
        ).unwrap();
        let executor_id = queue_assignment(
            &tx, "T-current", Some("S-execute"), "executor", "req-execute", None,
            "actor", "executor-session", 2, 11.0,
        ).unwrap().unwrap();
        claim_assignment(
            &tx, "T-current", Some("S-execute"), "executor", "executor-agent", "executor-session", "m",
            "req-claim", "actor", false, 3, 12.0,
        ).unwrap();
        tx.commit().unwrap();

        let current = current_assignment(&conn, "T-current", None, None).unwrap().unwrap();
        assert_eq!(current.assignment_id, executor_id);
        assert_eq!(current.role, "executor");
        assert_eq!(current.status, "claimed");
    }

    #[test]
    fn projection_ignores_cross_task_assignment_payload() {
        let conn = conn();
        let tx = conn.unchecked_transaction().unwrap();
        append_event(
            &tx,
            "T-outer",
            "assignment_queued",
            &json!({
                "assignment_id": "A-cross-task",
                "task_id": "T-other",
                "step_id": "S-other",
                "role": "reviewer",
                "status": "queued",
                "source_request_id": "req-cross-task"
            }),
            "actor",
            "session",
            "reviewer",
            1,
            10.0,
        )
        .unwrap();
        tx.commit().unwrap();

        assert!(project_task_assignments(&conn, "T-outer").unwrap().is_empty());
    }

    #[test]
    fn current_assignment_rejects_step_bound_to_another_task() {
        let conn = conn();
        conn.execute_batch(
            "CREATE TABLE tasks (id TEXT PRIMARY KEY);
             CREATE TABLE task_steps (id TEXT PRIMARY KEY, task_id TEXT NOT NULL);
             INSERT INTO tasks (id) VALUES ('T-bound'), ('T-other');
             INSERT INTO task_steps (id, task_id) VALUES ('S-good', 'T-bound'), ('S-other', 'T-other');",
        )
        .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        queue_assignment(
            &tx,
            "T-bound",
            Some("S-other"),
            "reviewer",
            "req-other",
            None,
            "actor",
            "session",
            1,
            10.0,
        )
        .unwrap();
        queue_assignment(
            &tx,
            "T-bound",
            Some("S-good"),
            "reviewer",
            "req-good",
            None,
            "actor",
            "session",
            2,
            11.0,
        )
        .unwrap();
        tx.commit().unwrap();

        let current = current_assignment(&conn, "T-bound", None, Some("reviewer"))
            .unwrap()
            .unwrap();
        assert_eq!(current.step_id.as_deref(), Some("S-good"));
    }
}
