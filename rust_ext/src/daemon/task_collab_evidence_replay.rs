//! AC-5 私有精确重放助手（REQ15-R2-REPAIR · T-1797761922369-afb011f7 ·
//! S-1797762095732-e2c7c8f0）。
//!
//! 职责边界（冻结合同）：
//! - 输入：当前事务（`&Transaction`）、已验证作用域与身份、动作、业务
//!   request_id、规范业务载荷。
//! - 输出：`FirstWrite`（无同 request_id 前史，调用方继续新写路径）、
//!   `Replay(原结果)`（同 request_id 且规范业务载荷逐字段一致，复用原回执）
//!   或结构化冲突 `E_REQUEST_ID_REUSE_MISMATCH`（异载荷 / 跨身份 / 歧义旧记录）。
//! - 持久化：业务回执即 `task_events` 账本行本身，与业务写入同一事务落账；
//!   本模块只读账本做判定，不新增任何写入路径。
//! - 禁止：独立可变真相源（内存缓存不作为判定依据）、存凭据、schema 扩展
//!   （无新表、无新列、无新事件类型）。
//!
//! 权威存储只有 `task_events` 账本（append-only）。判定在调用方已持有的
//! 写事务内执行，因此与并发写入天然串行化（SQLite 单写者）。
//!
//! 身份作用域（X9 跨轮跨身份拒绝）：actor_identity（peer owner_key）、
//! agent_session_id、role 三元组必须与账本行完全一致；不一致即
//! `E_REQUEST_ID_REUSE_MISMATCH`，绝不返回他人回执。
//!
//! 歧义旧记录拒绝：同一 (task, reason_code, request_id) 命中多行时，所有行
//! 的规范载荷必须逐字段一致且身份一致；任一不一致即拒绝。全部一致时以
//! event_id 最小的一行（首次写入）为原结果来源。
//!
//! 已知残余（在步骤 3 的 report/handoff 接入处逐项说明）：
//! - `changes` 数组细节与 `success` 布尔未入 task_events 列，不参与载荷比对；
//!   重放返回的回执只含账本可权威复原的字段（task_id/status/request_id/
//!   snapshot_id/step_id/change 队列产物等瞬态字段不重建）。

use rusqlite::{params, Transaction};
use serde_json::{json, Map, Value};

use crate::daemon::dispatch::DaemonRpcError;

/// request_id 复用冲突（异载荷 / 跨身份 / 歧义旧记录统一错误码）。
fn reuse_mismatch(message: String) -> DaemonRpcError {
    DaemonRpcError::new("E_REQUEST_ID_REUSE_MISMATCH", message)
}

/// 重放判定结果：首写或复用原回执。
#[derive(Debug)]
pub(crate) enum ReplayOutcome {
    /// 无同 request_id 前史：调用方继续新写路径（本事务继续累计写入）。
    FirstWrite,
    /// 命中同 request_id 且规范业务载荷与身份逐字段一致：复用原回执。
    /// 调用方应立即返回该回执（当前写事务随后原样回滚，不产生任何新事件）。
    Replay(Value),
}

// =====================================================================
// task.report 的持久精确重放
// =====================================================================

/// report 的规范业务载荷：与 `task_events` 中 `reason_code='reported'` 行的
/// 持久列一一对应（summary 入 reason 列，其余各入其列）。调用方必须在
/// 授权（合同角色、claim 归属、snapshot authority）全部通过后、任何写动作
/// （change_audit / task_steps / 证据钉扎 / 事件追加）之前调用。
pub(crate) struct ReportReplayScope<'a> {
    pub task_id: &'a str,
    pub request_id: &'a str,
    /// 已按写入侧规则规范化的 summary（与 reason 列存储值同源）。
    pub summary: &'a str,
    pub evidence_path: &'a str,
    pub evidence_hash: &'a str,
    pub snapshot_id: &'a str,
    pub step_id: &'a str,
    /// peer owner_key（账本 actor_identity 列）。
    pub actor_identity: &'a str,
    /// 与账本 agent_session_id 列同源的会话标识。
    pub agent_session_id: &'a str,
    /// 与账本 role 列同源（identity.role，缺省空串）。
    pub role: &'a str,
}

struct ReportedEventRow {
    event_id: i64,
    to_status: String,
    summary: String,
    evidence_path: String,
    evidence_hash: String,
    snapshot_id: String,
    step_id: String,
    actor_identity: String,
    agent_session_id: String,
    role: String,
}

/// report 的精确重放判定（当前事务内读取 task_events 权威账本）。
///
/// - 无前史 → `FirstWrite`；
/// - 同 request_id 且身份 + 规范载荷逐字段一致 → `Replay(原回执)`；
/// - 同 request_id 异载荷 / 跨身份 / 多行不一致 → `E_REQUEST_ID_REUSE_MISMATCH`。
pub(crate) fn report_replay_outcome(
    tx: &Transaction<'_>,
    scope: &ReportReplayScope<'_>,
) -> Result<ReplayOutcome, DaemonRpcError> {
    if scope.request_id.is_empty() {
        // 守护：空 request_id 不构成业务重放键（daemon 生成 id 每事务唯一）。
        return Ok(ReplayOutcome::FirstWrite);
    }
    let mut stmt = tx
        .prepare(
            "SELECT event_id, to_status, reason, evidence_path, evidence_hash, snapshot_id,
                    step_id, actor_identity, agent_session_id, role
             FROM task_events
             WHERE task_id = ?1 AND request_id = ?2 AND reason_code = 'reported'
             ORDER BY event_id ASC",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("重放账本查询失败: {}", e)))?;
    let rows = stmt
        .query_map(params![scope.task_id, scope.request_id], |row| {
            Ok(ReportedEventRow {
                event_id: row.get(0)?,
                to_status: row.get(1)?,
                summary: row.get(2)?,
                evidence_path: row.get(3)?,
                evidence_hash: row.get(4)?,
                snapshot_id: row.get(5)?,
                step_id: row.get(6)?,
                actor_identity: row.get(7)?,
                agent_session_id: row.get(8)?,
                role: row.get(9)?,
            })
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("重放账本读取失败: {}", e)))?;

    let mut original: Option<ReportedEventRow> = None;
    for row in rows {
        let row = row.map_err(|e| {
            DaemonRpcError::internal_error(format!("重放账本行读取失败: {}", e))
        })?;
        // X9 跨身份拒绝：同一 request_id 只属于首次写入它的身份作用域。
        if row.actor_identity != scope.actor_identity
            || row.agent_session_id != scope.agent_session_id
            || row.role != scope.role
        {
            return Err(reuse_mismatch(format!(
                "report request_id={} 命中其他身份的已持久回执（跨身份重放拒绝）",
                scope.request_id
            )));
        }
        // X5 异载荷拒绝：规范业务载荷逐字段比对（reason 列存 summary）。
        if row.summary != scope.summary
            || row.evidence_path != scope.evidence_path
            || row.evidence_hash != scope.evidence_hash
            || row.snapshot_id != scope.snapshot_id
            || row.step_id != scope.step_id
        {
            return Err(reuse_mismatch(format!(
                "report request_id={} 参数冲突（规范业务载荷与已持久回执不一致）",
                scope.request_id
            )));
        }
        if original.is_none() {
            original = Some(row);
        }
    }
    let Some(first) = original else {
        return Ok(ReplayOutcome::FirstWrite);
    };

    // 原回执只由账本行权威复原；status 取该行 to_status（首写时的结果状态），
    // 绝不以当前任务状态冒充（AC-5：不以当前状态代替原回执）。event_id 指向
    // 首写事件，供审计追溯。
    let mut receipt = Map::new();
    receipt.insert("task_id".to_string(), json!(scope.task_id));
    receipt.insert("status".to_string(), json!(first.to_status));
    receipt.insert("request_id".to_string(), json!(scope.request_id));
    receipt.insert("event_id".to_string(), json!(first.event_id));
    if !first.snapshot_id.is_empty() {
        receipt.insert("snapshot_id".to_string(), json!(first.snapshot_id));
    }
    if !first.step_id.is_empty() {
        receipt.insert("step_id".to_string(), json!(first.step_id));
    }
    receipt.insert("replayed".to_string(), json!(true));
    Ok(ReplayOutcome::Replay(Value::Object(receipt)))
}

// =====================================================================
// task.handoff 的持久精确重放
// =====================================================================

/// handoff 的重放作用域：base envelope（钉扎前——不含 evidence_versions，
/// 持久 envelope 在钉扎后含该字段，不能做全对象相等比较）+ 身份作用域。
pub(crate) struct HandoffReplayScope<'a> {
    pub task_id: &'a str,
    pub request_id: &'a str,
    /// 当前请求的 base envelope（逐字段比对键值；previous 允许携带钉扎后
    /// 追加的额外字段）。
    pub base_envelope: &'a Map<String, Value>,
    /// peer owner_key（账本 actor_identity 列）。
    pub actor_identity: &'a str,
    /// identity.session_id（账本 agent_session_id 列）。
    pub agent_session_id: &'a str,
    /// identity.role（== from_role，账本 role 列）。
    pub role: &'a str,
}

/// handoff 的精确重放判定（当前事务内读取 handoff_structured 权威账本）。
///
/// - 无同 request_id 前史 → `FirstWrite`；
/// - 同 request_id、身份一致、base envelope 逐字段一致 → `Replay(原回执)`；
///   回执 status 取账本行 to_status（首写时状态），event_id 取原事件；
/// - request_id 相同但 envelope 异字段 / 跨身份 → `E_REQUEST_ID_REUSE_MISMATCH`；
/// - 账本存在不可解析的历史记录 → 同样以歧义拒绝（不猜测）。
pub(crate) fn handoff_replay_outcome(
    tx: &Transaction<'_>,
    scope: &HandoffReplayScope<'_>,
) -> Result<ReplayOutcome, DaemonRpcError> {
    if scope.request_id.is_empty() {
        return Ok(ReplayOutcome::FirstWrite);
    }
    let mut stmt = tx
        .prepare(
            "SELECT event_id, to_status, reason, actor_identity, agent_session_id, role
             FROM task_events
             WHERE task_id = ?1 AND reason_code = 'handoff_structured'
             ORDER BY event_id ASC",
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("查询 handoff ledger 失败: {}", e))
        })?;
    let rows = stmt
        .query_map(params![scope.task_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("读取 handoff ledger 失败: {}", e)))?;

    let mut original: Option<(i64, String, Value)> = None;
    for row in rows {
        let (event_id, to_status, raw, stored_actor, stored_session, stored_role) = row
            .map_err(|e| DaemonRpcError::internal_error(format!("读取 handoff 事件失败: {}", e)))?;
        let previous: Value = serde_json::from_str(&raw).map_err(|_| {
            reuse_mismatch(
                "handoff 账本存在不可解析的历史记录，拒绝歧义重放判定".to_string(),
            )
        })?;
        if previous.get("request_id").and_then(|v| v.as_str()) != Some(scope.request_id) {
            continue;
        }
        // X9 跨身份拒绝。
        if stored_actor != scope.actor_identity
            || stored_session != scope.agent_session_id
            || stored_role != scope.role
        {
            return Err(reuse_mismatch(format!(
                "handoff request_id={} 命中其他身份的已持久回执（跨身份重放拒绝）",
                scope.request_id
            )));
        }
        // X5 异载荷拒绝：base envelope 逐字段比对（持久 envelope 在钉扎后
        // 含 evidence_versions，故只要求当前 base 的每个键值与 previous 一致）。
        let base_matches = scope
            .base_envelope
            .iter()
            .all(|(key, value)| previous.get(key) == Some(value));
        if !base_matches {
            return Err(reuse_mismatch(
                "handoff request_id 参数冲突".to_string(),
            ));
        }
        if original.is_none() {
            original = Some((event_id, to_status, previous));
        }
    }
    let Some((event_id, to_status, previous)) = original else {
        return Ok(ReplayOutcome::FirstWrite);
    };

    // 原回执：status 用账本行 to_status（首写时状态），不用当前状态冒充。
    let mut receipt = Map::new();
    receipt.insert("task_id".to_string(), json!(scope.task_id));
    receipt.insert("status".to_string(), json!(to_status));
    receipt.insert("event_id".to_string(), json!(event_id));
    receipt.insert("request_id".to_string(), json!(scope.request_id));
    receipt.insert(
        "remediation_step_id".to_string(),
        previous
            .get("remediation_step_id")
            .cloned()
            .unwrap_or(Value::Null),
    );
    receipt.insert("replayed".to_string(), json!(true));
    Ok(ReplayOutcome::Replay(Value::Object(receipt)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 最小 task_events 形状（仅含本模块读取的列），隔离于治理库。
    fn replay_ledger() -> rusqlite::Connection {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE task_events (
                event_id INTEGER PRIMARY KEY,
                task_id TEXT NOT NULL,
                from_status TEXT NOT NULL,
                to_status TEXT NOT NULL,
                reason_code TEXT NOT NULL,
                reason TEXT NOT NULL,
                actor_identity TEXT NOT NULL,
                agent_session_id TEXT NOT NULL,
                role TEXT NOT NULL,
                monotonic_seq INTEGER NOT NULL,
                authoritative_timestamp REAL NOT NULL,
                request_id TEXT NOT NULL,
                step_id TEXT NOT NULL,
                evidence_path TEXT NOT NULL,
                evidence_hash TEXT NOT NULL,
                snapshot_id TEXT NOT NULL
            );",
        )
        .unwrap();
        conn
    }

    fn insert_reported(
        conn: &rusqlite::Connection,
        task_id: &str,
        request_id: &str,
        summary: &str,
        to_status: &str,
        actor: &str,
        session: &str,
        role: &str,
    ) {
        conn.execute(
            "INSERT INTO task_events
             (task_id, from_status, to_status, reason_code, reason, actor_identity,
              agent_session_id, role, monotonic_seq, authoritative_timestamp,
              request_id, step_id, evidence_path, evidence_hash, snapshot_id)
             VALUES (?1, 'in_progress', ?2, 'reported', ?3, ?4, ?5, ?6, 1, 1.0, ?7, '', '', '', 'snap')",
            rusqlite::params![task_id, to_status, summary, actor, session, role, request_id],
        )
        .unwrap();
    }

    fn report_scope(
        request_id: &str,
        summary: &str,
        actor: &str,
    ) -> ReportReplayScope<'static> {
        ReportReplayScope {
            task_id: "T-RP",
            request_id: Box::leak(request_id.to_string().into_boxed_str()),
            summary: Box::leak(summary.to_string().into_boxed_str()),
            evidence_path: "",
            evidence_hash: "",
            snapshot_id: "snap",
            step_id: "",
            actor_identity: Box::leak(actor.to_string().into_boxed_str()),
            agent_session_id: "sess-1",
            role: "executor",
        }
    }

    #[test]
    fn report_replay_first_write_replay_and_conflicts() {
        let conn = replay_ledger();
        let tx = conn.unchecked_transaction().unwrap();
        let scope = report_scope("req-rp-1", "s", "actor-1");
        assert!(matches!(
            report_replay_outcome(&tx, &scope).unwrap(),
            ReplayOutcome::FirstWrite
        ));
        insert_reported(&tx, "T-RP", "req-rp-1", "s", "review", "actor-1", "sess-1", "executor");
        match report_replay_outcome(&tx, &scope).unwrap() {
            ReplayOutcome::Replay(v) => {
                assert_eq!(v["status"], "review");
                assert_eq!(v["replayed"], true);
                assert_eq!(v["snapshot_id"], "snap");
                assert_eq!(v["request_id"], "req-rp-1");
            }
            _ => panic!("expected replay"),
        }
        // X5 异载荷拒绝（同 request_id，summary 不同）。
        let err = report_replay_outcome(&tx, &report_scope("req-rp-1", "different", "actor-1"))
            .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
        // X9 跨身份拒绝（同 request_id 同载荷，actor 不同）。
        let err =
            report_replay_outcome(&tx, &report_scope("req-rp-1", "s", "actor-2")).unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
    }

    #[test]
    fn report_replay_empty_request_id_is_first_write() {
        let conn = replay_ledger();
        let tx = conn.unchecked_transaction().unwrap();
        assert!(matches!(
            report_replay_outcome(&tx, &report_scope("", "s", "actor-1")).unwrap(),
            ReplayOutcome::FirstWrite
        ));
    }
}
