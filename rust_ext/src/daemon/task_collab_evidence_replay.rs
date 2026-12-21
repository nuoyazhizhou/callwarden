//! AC-5 私有精确重放助手（REQ15-R2-RECEIPT · T-1797816825572-c8ffa128 ·
//! S-1797816971923-beac3774；前身为 REQ15-R2-REPAIR · T-1797761922369-afb011f7）。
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
//! 业务回执信封（R2-RECEIPT）：report/handoff 首写时把完整业务回执 JSON
//! 持久化到 `reported`/`handoff_structured` 事件 reason 列（不改表、无新列、
//! 无新事件类型）：report 信封为 `{summary, success, changes, result:{status,
//! change_ids, completed_assignment_ids, assignment_id, remediation_step_id}}`；
//! handoff 信封在既有 envelope 之上追加 `{evidence_revision, result:{status,
//! completed_assignment_ids, assignment_id, remediation_step_id}}`。重放时优先
//! 读信封逐字段复用原结果——`success`/`changes`/`evidence_revision` 等写影响
//! 字段全部入 X5 比对；凭据（lease_token 等）与外层 HTTP id 不进业务载荷。
//!
//! X5 业务指纹经 `ReportBusinessFingerprint`/`HandoffBusinessFingerprint`
//! 传入（`*_with_fingerprint` 入口）。缺省指纹为中性（success=true、changes
//! 空、未携带 evidence_revision）：与信封出现前的旧调用方兼容，也与「旧记录
//! 仅中性可证明才兼容」的判定口径一致；调用方接入写入侧真实载荷后（见
//! lifecycle report/handoff 入口），同 request_id 单独翻转 success、更改
//! changes 明细或改版声明即被结构化拒绝。
//!
//! 旧记录兼容（fail-closed）：信封出现前的旧记录（report reason 存纯
//! summary、handoff envelope 无回执标记）仅当中性可证明才允许旧式重放——
//! report 要求当前载荷中性（success=true、changes 空）、持久列全匹配且账本无
//! fix_defect/step.retry_scheduled/change_audit 反迹；handoff 要求当前请求
//! 未携带 evidence_revision。信息不足一律 `E_REQUEST_ID_REUSE_MISMATCH`，
//! 不猜测、不以当前状态拼装回执。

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
// 业务回执信封（首写持久化到事件 reason 列；重放逐字段复用）
// =====================================================================

/// 回执信封标记键：区分「信封回执」（本模块构造的新写记录）与旧式 reason
/// （report 旧记录存纯 summary、handoff 旧 envelope 无 result），保证新旧
/// 记录判定无歧义。旧式纯文本 summary 恰好撞上该标记的概率可忽略，且即便
/// 撞上也会因字段形状校验失败落入旧式比对而拒绝（fail-closed）。
const RECEIPT_ENVELOPE_MARKER: &str = "cw_receipt_envelope";
const RECEIPT_ENVELOPE_VERSION: i64 = 1;

/// report 首写业务结果（信封 `result` 字段；重放时逐字段复用，不重建瞬态）。
#[derive(Debug, Clone)]
pub(crate) struct ReportReceiptResult {
    /// 首写返回的任务状态（与事件行 to_status 同源）。
    pub status: String,
    /// change_audit 产物 id 数组（与首写响应 change_ids 同源）。
    pub change_ids: Value,
    /// 首写完成的 assignment id 数组。
    pub completed_assignment_ids: Value,
    /// 首写排入的 assignment id（string | null）。
    pub assignment_id: Value,
    /// 首写创建的整改步骤 id（string | null）。
    pub remediation_step_id: Value,
}

/// handoff 首写业务结果（信封 `result` 字段；重放时逐字段复用）。
#[derive(Debug, Clone)]
pub(crate) struct HandoffReceiptResult {
    /// 首写返回的任务状态（与事件行 to_status 同源；整改退回为 in_progress）。
    pub status: String,
    /// 首写完成的 assignment id 数组。
    pub completed_assignment_ids: Value,
    /// 首写排入的 assignment id（string | null）。
    pub assignment_id: Value,
    /// 首写创建的整改步骤 id（string | null）。
    pub remediation_step_id: Value,
}

/// 构造 report 业务回执信封（首写时持久化到 'reported' 事件 reason 列）。
///
/// `changes` 必须是调用方已规范化（写入口径）的 changes 数组；信封即权威
/// 原回执，重放侧按字段复用，不再从账本列猜测或用当前状态拼装。
pub(crate) fn build_report_receipt_envelope(
    summary: &str,
    success: bool,
    changes: &Value,
    result: ReportReceiptResult,
) -> Result<String, DaemonRpcError> {
    let envelope = json!({
        RECEIPT_ENVELOPE_MARKER: RECEIPT_ENVELOPE_VERSION,
        "summary": summary,
        "success": success,
        "changes": changes,
        "result": {
            "status": result.status,
            "change_ids": result.change_ids,
            "completed_assignment_ids": result.completed_assignment_ids,
            "assignment_id": result.assignment_id,
            "remediation_step_id": result.remediation_step_id,
        },
    });
    serde_json::to_string(&envelope)
        .map_err(|e| DaemonRpcError::internal_error(format!("序列化 report 回执信封失败: {}", e)))
}

/// 在既有 handoff envelope 上追加回执标记、改版声明指纹与 result 字段并
/// 序列化（首写时持久化到 'handoff_structured' 事件 reason 列）。
///
/// `evidence_revision` 为调用方解析后的显式改版声明（未携带时为 null）：
/// 它是 base envelope 未覆盖的写影响字段，入信封后成为 X5 业务指纹。
/// 既有 envelope 键（含 evidence_versions 等钉扎产物）原样保留，读者语义不变。
pub(crate) fn build_handoff_receipt_envelope(
    envelope: &Map<String, Value>,
    evidence_revision: &Value,
    result: HandoffReceiptResult,
) -> Result<String, DaemonRpcError> {
    let mut receipt = envelope.clone();
    receipt.insert(
        RECEIPT_ENVELOPE_MARKER.to_string(),
        json!(RECEIPT_ENVELOPE_VERSION),
    );
    receipt.insert("evidence_revision".to_string(), evidence_revision.clone());
    receipt.insert(
        "result".to_string(),
        json!({
            "status": result.status,
            "completed_assignment_ids": result.completed_assignment_ids,
            "assignment_id": result.assignment_id,
            "remediation_step_id": result.remediation_step_id,
        }),
    );
    serde_json::to_string(&Value::Object(receipt)).map_err(|e| {
        DaemonRpcError::internal_error(format!("序列化 handoff 回执信封失败: {}", e))
    })
}

/// 解析 report 回执信封。返回 (summary, success, changes, result)；
/// 旧式 reason（纯 summary 或无标记 JSON）返回 None。
fn parse_report_receipt_envelope(
    raw: &str,
) -> Option<(String, bool, Value, ReportReceiptResult)> {
    let v: Value = serde_json::from_str(raw).ok()?;
    if v.get(RECEIPT_ENVELOPE_MARKER).and_then(Value::as_i64) != Some(RECEIPT_ENVELOPE_VERSION) {
        return None;
    }
    let summary = v.get("summary")?.as_str()?.to_string();
    let success = v.get("success")?.as_bool()?;
    let changes = v.get("changes")?;
    if !changes.is_array() {
        return None;
    }
    let result = v.get("result")?.as_object()?;
    let status = result.get("status")?.as_str()?.to_string();
    let change_ids = result.get("change_ids")?;
    let completed_assignment_ids = result.get("completed_assignment_ids")?;
    let assignment_id = result.get("assignment_id")?;
    let remediation_step_id = result.get("remediation_step_id")?;
    if !change_ids.is_array() || !completed_assignment_ids.is_array() {
        return None;
    }
    if !(assignment_id.is_string() || assignment_id.is_null())
        || !(remediation_step_id.is_string() || remediation_step_id.is_null())
    {
        return None;
    }
    Some((
        summary,
        success,
        changes.clone(),
        ReportReceiptResult {
            status,
            change_ids: change_ids.clone(),
            completed_assignment_ids: completed_assignment_ids.clone(),
            assignment_id: assignment_id.clone(),
            remediation_step_id: remediation_step_id.clone(),
        },
    ))
}

/// 解析 handoff 回执信封。返回 (evidence_revision, result)；
/// 旧式 envelope（无回执标记）返回 None。
fn parse_handoff_receipt_result(raw: &str) -> Option<(Value, HandoffReceiptResult)> {
    let v: Value = serde_json::from_str(raw).ok()?;
    if v.get(RECEIPT_ENVELOPE_MARKER).and_then(Value::as_i64) != Some(RECEIPT_ENVELOPE_VERSION) {
        return None;
    }
    let result = v.get("result")?.as_object()?;
    let status = result.get("status")?.as_str()?.to_string();
    let completed_assignment_ids = result.get("completed_assignment_ids")?;
    let assignment_id = result.get("assignment_id")?;
    let remediation_step_id = result.get("remediation_step_id")?;
    if !completed_assignment_ids.is_array() {
        return None;
    }
    if !(assignment_id.is_string() || assignment_id.is_null())
        || !(remediation_step_id.is_string() || remediation_step_id.is_null())
    {
        return None;
    }
    Some((
        v.get("evidence_revision").cloned().unwrap_or(Value::Null),
        HandoffReceiptResult {
            status,
            completed_assignment_ids: completed_assignment_ids.clone(),
            assignment_id: assignment_id.clone(),
            remediation_step_id: remediation_step_id.clone(),
        },
    ))
}

// =====================================================================
// task.report 的持久精确重放
// =====================================================================

/// report 的 X5 业务指纹（R2-RECEIPT）：写入口径的 success/changes 规范载荷。
/// 缺省中性（success=true、changes 空）——与信封出现前的旧调用方兼容；
/// lifecycle report 入口接入后携带真实写入侧载荷，同 request_id 单独翻转
/// success 或更改 changes 明细即被拒绝。
#[derive(Debug, Clone)]
pub(crate) struct ReportBusinessFingerprint<'a> {
    pub success: bool,
    /// changes 数组的规范序列化（空数组恒为 "[]"）。
    pub changes_json: &'a str,
}

impl Default for ReportBusinessFingerprint<'_> {
    fn default() -> Self {
        Self {
            success: true,
            changes_json: "[]",
        }
    }
}

/// report 的规范业务载荷：持久列 + 回执信封业务指纹（success/changes）。
/// 调用方必须在授权（合同角色、claim 归属、snapshot authority）全部通过后、
/// 任何写动作（change_audit / task_steps / 证据钉扎 / 事件追加）之前调用。
pub(crate) struct ReportReplayScope<'a> {
    pub task_id: &'a str,
    pub request_id: &'a str,
    /// 已按写入侧规则规范化的 summary（与信封 summary 字段同源）。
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
    /// reason 列原始内容：新记录为回执信封 JSON，旧记录为纯 summary。
    reason: String,
    evidence_path: String,
    evidence_hash: String,
    snapshot_id: String,
    step_id: String,
    actor_identity: String,
    agent_session_id: String,
    role: String,
}

/// report 的精确重放判定（中性指纹入口）。
///
/// 与 `report_replay_outcome_with_fingerprint` 同判定，但业务指纹取缺省
/// 中性值（success=true、changes 空）。供信封接入前的调用方与旧式记录
/// 兼容路径使用；写入侧接入后应使用 `*_with_fingerprint` 入口。
pub(crate) fn report_replay_outcome(
    tx: &Transaction<'_>,
    scope: &ReportReplayScope<'_>,
) -> Result<ReplayOutcome, DaemonRpcError> {
    report_replay_outcome_with_fingerprint(tx, scope, &ReportBusinessFingerprint::default())
}

/// report 的精确重放判定（当前事务内读取 task_events 权威账本）。
///
/// - 无前史 → `FirstWrite`；
/// - 同 request_id 且身份 + 规范载荷（含 success/changes 业务指纹）逐字段
///   一致 → `Replay(原回执)`：新式记录按信封逐字段复用原结果（含 change_ids/
///   completed_assignment_ids/assignment_id/remediation_step_id）；旧式记录
///   仅当中性可证明才按旧式回执兼容；
/// - 同 request_id 异载荷 / 跨身份 / 多行不一致 / 旧记录信息不足 →
///   `E_REQUEST_ID_REUSE_MISMATCH`。
pub(crate) fn report_replay_outcome_with_fingerprint(
    tx: &Transaction<'_>,
    scope: &ReportReplayScope<'_>,
    fingerprint: &ReportBusinessFingerprint<'_>,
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
    let mapped_rows = stmt
        .query_map(params![scope.task_id, scope.request_id], |row| {
            Ok(ReportedEventRow {
                event_id: row.get(0)?,
                to_status: row.get(1)?,
                reason: row.get(2)?,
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
    let mut rows: Vec<ReportedEventRow> = Vec::new();
    for row in mapped_rows {
        rows.push(row.map_err(|e| {
            DaemonRpcError::internal_error(format!("重放账本行读取失败: {}", e))
        })?);
    }

    // 旧记录中性反迹检查只做一次（任务级：任一 fix_defect / retry_scheduled /
    // change_audit 反迹存在，即无法证明旧 report 中性）。
    let mut old_style_trace_checked = false;
    let mut old_style_neutral_provable = true;
    // 原结果来源：event_id 最小的一行（首次写入）+ 其信封结果（新式记录才有）。
    let mut original: Option<(ReportedEventRow, Option<ReportReceiptResult>)> = None;
    for row in rows {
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
        // X5 异载荷拒绝：优先按回执信封逐字段比对（success/changes 入指纹）。
        match parse_report_receipt_envelope(&row.reason) {
            Some((env_summary, env_success, env_changes, env_result)) => {
                // 信封与账本行自身不一致 → 歧义记录，拒绝（不猜测）。
                if env_result.status != row.to_status {
                    return Err(reuse_mismatch(format!(
                        "report request_id={} 回执信封与账本行状态不一致（歧义记录拒绝）",
                        scope.request_id
                    )));
                }
                let scope_changes: Value = serde_json::from_str(fingerprint.changes_json)
                    .map_err(|_| {
                        reuse_mismatch(format!(
                            "report request_id={} changes 载荷不可解析（拒绝重放）",
                            scope.request_id
                        ))
                    })?;
                if env_summary != scope.summary
                    || env_success != fingerprint.success
                    || env_changes != scope_changes
                    || row.evidence_path != scope.evidence_path
                    || row.evidence_hash != scope.evidence_hash
                    || row.snapshot_id != scope.snapshot_id
                    || row.step_id != scope.step_id
                {
                    return Err(reuse_mismatch(format!(
                        "report request_id={} 参数冲突（success/changes/规范业务载荷与已持久回执不一致）",
                        scope.request_id
                    )));
                }
                if original.is_none() {
                    original = Some((row, Some(env_result)));
                }
            }
            None => {
                // 旧式记录（reason=纯 summary）：仅当中性可证明才兼容重放。
                // 当前载荷携带 success=false 或非空 changes 时，旧记录无法证明
                // 这些业务字段与原结果一致 → 信息不足，拒绝。
                if !fingerprint.success || fingerprint.changes_json != "[]" {
                    return Err(reuse_mismatch(format!(
                        "report request_id={} 命中旧式回执记录，但当前载荷携带 success/changes 等旧记录无法证明的业务字段（信息不足，拒绝重放）",
                        scope.request_id
                    )));
                }
                if row.reason != scope.summary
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
                if !old_style_trace_checked {
                    old_style_trace_checked = true;
                    let fix_defects: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM task_steps
                             WHERE task_id = ?1 AND action = 'fix_defect'",
                            params![scope.task_id],
                            |r| r.get(0),
                        )
                        .map_err(|e| {
                            DaemonRpcError::internal_error(format!("旧记录反迹查询失败: {}", e))
                        })?;
                    let retries: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM task_events
                             WHERE task_id = ?1 AND reason_code = 'step.retry_scheduled'",
                            params![scope.task_id],
                            |r| r.get(0),
                        )
                        .map_err(|e| {
                            DaemonRpcError::internal_error(format!("旧记录反迹查询失败: {}", e))
                        })?;
                    let change_audits: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM change_audit WHERE task_id = ?1",
                            params![scope.task_id],
                            |r| r.get(0),
                        )
                        .map_err(|e| {
                            DaemonRpcError::internal_error(format!("旧记录反迹查询失败: {}", e))
                        })?;
                    if fix_defects > 0 || retries > 0 || change_audits > 0 {
                        old_style_neutral_provable = false;
                    }
                }
                if !old_style_neutral_provable {
                    return Err(reuse_mismatch(format!(
                        "report request_id={} 命中旧式回执记录，但账本存在 fix_defect/step.retry_scheduled/change_audit 反迹，无法证明原 report 中性（信息不足，拒绝重放）",
                        scope.request_id
                    )));
                }
                if original.is_none() {
                    original = Some((row, None));
                }
            }
        }
    }
    let Some((first, envelope_result)) = original else {
        return Ok(ReplayOutcome::FirstWrite);
    };

    // 原回执：新式记录按信封逐字段复用原结果（status 取信封 result.status，
    // 已与账本行 to_status 核对一致）；旧式记录只能权威复原账本列字段
    // （status 取该行 to_status，即首写时的结果状态），绝不以当前任务状态
    // 冒充（AC-5：不以当前状态代替原回执）。event_id 指向首写事件，供审计追溯。
    let mut receipt = Map::new();
    receipt.insert("task_id".to_string(), json!(scope.task_id));
    match &envelope_result {
        Some(result) => {
            receipt.insert("status".to_string(), json!(result.status));
        }
        None => {
            receipt.insert("status".to_string(), json!(first.to_status));
        }
    }
    receipt.insert("request_id".to_string(), json!(scope.request_id));
    receipt.insert("event_id".to_string(), json!(first.event_id));
    if !first.snapshot_id.is_empty() {
        receipt.insert("snapshot_id".to_string(), json!(first.snapshot_id));
    }
    if !first.step_id.is_empty() {
        receipt.insert("step_id".to_string(), json!(first.step_id));
    }
    if let Some(result) = envelope_result {
        receipt.insert("change_ids".to_string(), result.change_ids);
        receipt.insert(
            "completed_assignment_ids".to_string(),
            result.completed_assignment_ids,
        );
        receipt.insert("assignment_id".to_string(), result.assignment_id);
        receipt.insert(
            "remediation_step_id".to_string(),
            result.remediation_step_id,
        );
    }
    receipt.insert("replayed".to_string(), json!(true));
    Ok(ReplayOutcome::Replay(Value::Object(receipt)))
}

// =====================================================================
// task.handoff 的持久精确重放
// =====================================================================

/// handoff 的 X5 业务指纹（R2-RECEIPT）：写入口径的显式改版声明。
/// 缺省未携带（空串）——与信封出现前的旧调用方兼容；lifecycle handoff
/// 入口接入后携带真实解析结果，同 request_id 单独变更改版声明即被拒绝。
#[derive(Debug, Clone)]
pub(crate) struct HandoffBusinessFingerprint {
    /// 显式改版声明的规范序列化（空串 = 未携带，与信封 null 等价）。
    pub evidence_revision_json: String,
}

impl Default for HandoffBusinessFingerprint {
    fn default() -> Self {
        Self {
            evidence_revision_json: String::new(),
        }
    }
}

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

/// handoff 的精确重放判定（中性指纹入口）。
///
/// 与 `handoff_replay_outcome_with_fingerprint` 同判定，但业务指纹取缺省
/// 中性值（未携带 evidence_revision）。供信封接入前的调用方与旧式记录
/// 兼容路径使用；写入侧接入后应使用 `*_with_fingerprint` 入口。
pub(crate) fn handoff_replay_outcome(
    tx: &Transaction<'_>,
    scope: &HandoffReplayScope<'_>,
) -> Result<ReplayOutcome, DaemonRpcError> {
    handoff_replay_outcome_with_fingerprint(tx, scope, &HandoffBusinessFingerprint::default())
}

/// handoff 的精确重放判定（当前事务内读取 handoff_structured 权威账本）。
///
/// - 无同 request_id 前史 → `FirstWrite`；
/// - 同 request_id、身份一致、base envelope 逐字段一致、改版声明指纹一致 →
///   `Replay(原回执)`：新式记录按信封 result 逐字段复用原结果（含
///   completed_assignment_ids/assignment_id）；旧式记录按账本列兼容复用；
///   回执 status 取信封/账本行 to_status（首写时状态），event_id 取原事件；
/// - request_id 相同但 envelope 异字段 / 改版声明异 / 跨身份 →
///   `E_REQUEST_ID_REUSE_MISMATCH`；
/// - 账本存在不可解析的历史记录 → 同样以歧义拒绝（不猜测）。
pub(crate) fn handoff_replay_outcome_with_fingerprint(
    tx: &Transaction<'_>,
    scope: &HandoffReplayScope<'_>,
    fingerprint: &HandoffBusinessFingerprint,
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

    let mut original: Option<(i64, String, Value, Option<HandoffReceiptResult>)> = None;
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
        // X5 扩展：回执信封与改版声明指纹。新式记录按信封复用原结果；
        // 旧式记录无改版声明指纹，当前请求携带声明即信息不足，拒绝。
        let receipt = parse_handoff_receipt_result(&raw);
        match &receipt {
            Some((env_revision, env_result)) => {
                let scope_revision: Value =
                    serde_json::from_str(&fingerprint.evidence_revision_json)
                        .unwrap_or(Value::Null);
                if *env_revision != scope_revision {
                    return Err(reuse_mismatch(
                        "handoff request_id 参数冲突（evidence_revision 与已持久回执不一致）"
                            .to_string(),
                    ));
                }
                // 信封与账本行自身不一致 → 歧义记录，拒绝（不猜测）。
                if env_result.status != to_status {
                    return Err(reuse_mismatch(
                        "handoff request_id 回执信封与账本行状态不一致（歧义记录拒绝）"
                            .to_string(),
                    ));
                }
            }
            None => {
                if !fingerprint.evidence_revision_json.is_empty() {
                    return Err(reuse_mismatch(
                        "handoff request_id 命中旧式回执记录，但当前载荷携带 evidence_revision 等旧记录无法证明的业务字段（信息不足，拒绝重放）"
                            .to_string(),
                    ));
                }
            }
        }
        if original.is_none() {
            original = Some((event_id, to_status, previous, receipt.map(|(_, r)| r)));
        }
    }
    let Some((event_id, to_status, previous, envelope_result)) = original else {
        return Ok(ReplayOutcome::FirstWrite);
    };

    // 原回执：status 用信封 result.status（新式，已与账本行 to_status 核对）
    // 或账本行 to_status（旧式，首写时状态），不用当前状态冒充。
    let mut receipt = Map::new();
    receipt.insert("task_id".to_string(), json!(scope.task_id));
    match &envelope_result {
        Some(result) => {
            receipt.insert("status".to_string(), json!(result.status));
        }
        None => {
            receipt.insert("status".to_string(), json!(to_status));
        }
    }
    receipt.insert("event_id".to_string(), json!(event_id));
    receipt.insert("request_id".to_string(), json!(scope.request_id));
    receipt.insert(
        "remediation_step_id".to_string(),
        match &envelope_result {
            Some(result) => result.remediation_step_id.clone(),
            None => previous
                .get("remediation_step_id")
                .cloned()
                .unwrap_or(Value::Null),
        },
    );
    if let Some(result) = envelope_result {
        receipt.insert(
            "completed_assignment_ids".to_string(),
            result.completed_assignment_ids,
        );
        receipt.insert("assignment_id".to_string(), result.assignment_id);
    }
    receipt.insert("replayed".to_string(), json!(true));
    Ok(ReplayOutcome::Replay(Value::Object(receipt)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 最小 task_events / task_steps / change_audit 形状（仅含本模块读取的
    /// 列），隔离于治理库。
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
            );
            CREATE TABLE task_steps (
                id TEXT PRIMARY KEY,
                task_id TEXT NOT NULL,
                action TEXT NOT NULL
            );
            CREATE TABLE change_audit (
                id TEXT PRIMARY KEY,
                task_id TEXT NOT NULL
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

    fn insert_reported_envelope(
        conn: &rusqlite::Connection,
        task_id: &str,
        request_id: &str,
        envelope_json: &str,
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
            rusqlite::params![task_id, to_status, envelope_json, actor, session, role, request_id],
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

    fn envelope_for(summary: &str, success: bool, changes: Value) -> String {
        build_report_receipt_envelope(
            summary,
            success,
            &changes,
            ReportReceiptResult {
                status: "review".to_string(),
                change_ids: serde_json::json!(["CA-1"]),
                completed_assignment_ids: serde_json::json!(["AS-1"]),
                assignment_id: Value::String("AS-2".into()),
                remediation_step_id: Value::Null,
            },
        )
        .unwrap()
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
                // 旧式记录信息不足：不重建 change 队列产物等瞬态字段。
                assert!(v.get("change_ids").is_none());
                assert!(v.get("assignment_id").is_none());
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

    /// R2-RECEIPT-1（X5 扩展）：信封记录按 success/changes 逐字段比对——
    /// 规范等价输入复用原结果（含 change 队列产物），单独翻转 success 或
    /// 更改 changes 明细即结构化拒绝。
    #[test]
    fn report_replay_envelope_success_and_changes_are_x5_fingerprinted() {
        let conn = replay_ledger();
        let tx = conn.unchecked_transaction().unwrap();
        let envelope = envelope_for("s", true, serde_json::json!([{"file_path": "a.rs"}]));
        insert_reported_envelope(
            &tx, "T-RP", "req-rp-env", &envelope, "review", "actor-1", "sess-1", "executor",
        );
        let fingerprint = ReportBusinessFingerprint {
            success: true,
            changes_json: r#"[{"file_path":"a.rs"}]"#,
        };
        match report_replay_outcome_with_fingerprint(
            &tx,
            &report_scope("req-rp-env", "s", "actor-1"),
            &fingerprint,
        )
        .unwrap()
        {
            ReplayOutcome::Replay(v) => {
                assert_eq!(v["status"], "review");
                assert_eq!(v["replayed"], true);
                assert_eq!(v["change_ids"], serde_json::json!(["CA-1"]));
                assert_eq!(
                    v["completed_assignment_ids"],
                    serde_json::json!(["AS-1"])
                );
                assert_eq!(v["assignment_id"], "AS-2");
                assert_eq!(v["remediation_step_id"], Value::Null);
            }
            _ => panic!("expected envelope replay"),
        }
        // 单独翻转 success → 拒绝。
        let flipped = ReportBusinessFingerprint {
            success: false,
            changes_json: r#"[{"file_path":"a.rs"}]"#,
        };
        let err = report_replay_outcome_with_fingerprint(
            &tx,
            &report_scope("req-rp-env", "s", "actor-1"),
            &flipped,
        )
        .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
        // 单独更改 changes 明细 → 拒绝。
        let altered = ReportBusinessFingerprint {
            success: true,
            changes_json: r#"[{"file_path":"a.rs","hash_after":"x"}]"#,
        };
        let err = report_replay_outcome_with_fingerprint(
            &tx,
            &report_scope("req-rp-env", "s", "actor-1"),
            &altered,
        )
        .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
        // 规范等价输入（changes 键序/空白不同）→ 复用原结果。
        let equivalent = ReportBusinessFingerprint {
            success: true,
            changes_json: r#"[ { "file_path" : "a.rs" } ]"#,
        };
        assert!(matches!(
            report_replay_outcome_with_fingerprint(
                &tx,
                &report_scope("req-rp-env", "s", "actor-1"),
                &equivalent,
            )
            .unwrap(),
            ReplayOutcome::Replay(_)
        ));
    }

    /// 旧记录兼容（fail-closed）：旧式中性记录允许旧式重放；当前载荷携带
    /// success=false 或非空 changes、或账本存在 fix_defect/retry_scheduled/
    /// change_audit 反迹时，信息不足一律拒绝。
    #[test]
    fn report_replay_old_record_neutral_proof() {
        let conn = replay_ledger();
        let tx = conn.unchecked_transaction().unwrap();
        insert_reported(&tx, "T-RP", "req-rp-old", "s", "review", "actor-1", "sess-1", "executor");
        // 中性旧记录 + 中性当前载荷 → 旧式兼容重放。
        assert!(matches!(
            report_replay_outcome(&tx, &report_scope("req-rp-old", "s", "actor-1")).unwrap(),
            ReplayOutcome::Replay(_)
        ));
        // 当前载荷 success=false → 旧记录无法证明 → 拒绝。
        let failing = ReportBusinessFingerprint {
            success: false,
            changes_json: "[]",
        };
        let err = report_replay_outcome_with_fingerprint(
            &tx,
            &report_scope("req-rp-old", "s", "actor-1"),
            &failing,
        )
        .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
        // 当前载荷携带非空 changes → 拒绝。
        let changing = ReportBusinessFingerprint {
            success: true,
            changes_json: r#"[{"file_path":"a.rs"}]"#,
        };
        let err = report_replay_outcome_with_fingerprint(
            &tx,
            &report_scope("req-rp-old", "s", "actor-1"),
            &changing,
        )
        .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
        // fix_defect 反迹 → 无法证明原 report 中性 → 拒绝。
        tx.execute(
            "INSERT INTO task_steps (id, task_id, action) VALUES ('S-FIX', 'T-RP', 'fix_defect')",
            [],
        )
        .unwrap();
        let err = report_replay_outcome(&tx, &report_scope("req-rp-old", "s", "actor-1"))
            .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
        // change_audit 反迹 → 拒绝。
        tx.execute("DELETE FROM task_steps WHERE id = 'S-FIX'", []).unwrap();
        tx.execute(
            "INSERT INTO change_audit (id, task_id) VALUES ('CA-X', 'T-RP')",
            [],
        )
        .unwrap();
        let err = report_replay_outcome(&tx, &report_scope("req-rp-old", "s", "actor-1"))
            .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
        // step.retry_scheduled 反迹 → 拒绝。
        tx.execute("DELETE FROM change_audit WHERE id = 'CA-X'", []).unwrap();
        tx.execute(
            "INSERT INTO task_events
             (task_id, from_status, to_status, reason_code, reason, actor_identity,
              agent_session_id, role, monotonic_seq, authoritative_timestamp,
              request_id, step_id, evidence_path, evidence_hash, snapshot_id)
             VALUES ('T-RP', 'in_progress', 'in_progress', 'step.retry_scheduled', 'x',
                     'actor-1', 'sess-1', 'executor', 2, 1.0, 'req-other', '', '', '', '')",
            [],
        )
        .unwrap();
        let err = report_replay_outcome(&tx, &report_scope("req-rp-old", "s", "actor-1"))
            .unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
    }

    /// R2-RECEIPT-2（handoff 侧）：信封记录按 result 逐字段复用原回执
    /// （completed_assignment_ids/assignment_id），evidence_revision 指纹
    /// 单独变更即拒绝。
    #[test]
    fn handoff_replay_envelope_restores_assignment_results() {
        let conn = replay_ledger();
        let tx = conn.unchecked_transaction().unwrap();
        let base: Map<String, Value> = serde_json::json!({
            "task_id": "T-HO",
            "request_id": "req-ho-1",
            "outcome": "reviewer_blocked",
            "step_id": Value::Null,
        })
        .as_object()
        .unwrap()
        .clone();
        let envelope = build_handoff_receipt_envelope(
            &base,
            &Value::Null,
            HandoffReceiptResult {
                status: "in_progress".to_string(),
                completed_assignment_ids: serde_json::json!(["AS-R1"]),
                assignment_id: Value::String("AS-R2".into()),
                remediation_step_id: Value::String("S-FIX".into()),
            },
        )
        .unwrap();
        tx.execute(
            "INSERT INTO task_events
             (task_id, from_status, to_status, reason_code, reason, actor_identity,
              agent_session_id, role, monotonic_seq, authoritative_timestamp,
              request_id, step_id, evidence_path, evidence_hash, snapshot_id)
             VALUES ('T-HO', 'review', 'in_progress', 'handoff_structured', ?1,
                     'actor-1', 'sess-1', 'reviewer', 1, 1.0, '', '', '', '', '')",
            rusqlite::params![envelope],
        )
        .unwrap();
        let scope = HandoffReplayScope {
            task_id: "T-HO",
            request_id: "req-ho-1",
            base_envelope: &base,
            actor_identity: "actor-1",
            agent_session_id: "sess-1",
            role: "reviewer",
        };
        match handoff_replay_outcome(&tx, &scope).unwrap() {
            ReplayOutcome::Replay(v) => {
                assert_eq!(v["status"], "in_progress", "重放回执取首写状态");
                assert_eq!(v["replayed"], true);
                assert_eq!(
                    v["completed_assignment_ids"],
                    serde_json::json!(["AS-R1"])
                );
                assert_eq!(v["assignment_id"], "AS-R2");
                assert_eq!(v["remediation_step_id"], "S-FIX");
            }
            _ => panic!("expected envelope replay"),
        }
        // 单独变更 evidence_revision → 拒绝。
        let altered = HandoffBusinessFingerprint {
            evidence_revision_json: r#"{"reason":"other","previous_sha256":"sha256:aa"}"#
                .to_string(),
        };
        let err = handoff_replay_outcome_with_fingerprint(&tx, &scope, &altered).unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
    }

    #[test]
    fn handoff_replay_old_envelope_compat_and_ambiguity() {
        let conn = replay_ledger();
        let tx = conn.unchecked_transaction().unwrap();
        let base: Map<String, Value> = serde_json::json!({
            "task_id": "T-HO-OLD",
            "request_id": "req-ho-old",
            "outcome": "executor_ready_for_review",
            "step_id": Value::Null,
        })
        .as_object()
        .unwrap()
        .clone();
        // 旧式 envelope：无回执标记、无 result。
        let old_envelope = serde_json::json!({
            "task_id": "T-HO-OLD",
            "request_id": "req-ho-old",
            "outcome": "executor_ready_for_review",
            "step_id": Value::Null,
            "remediation_step_id": Value::Null,
        })
        .to_string();
        tx.execute(
            "INSERT INTO task_events
             (task_id, from_status, to_status, reason_code, reason, actor_identity,
              agent_session_id, role, monotonic_seq, authoritative_timestamp,
              request_id, step_id, evidence_path, evidence_hash, snapshot_id)
             VALUES ('T-HO-OLD', 'review', 'review', 'handoff_structured', ?1,
                     'actor-1', 'sess-1', 'executor', 1, 1.0, '', '', '', '', '')",
            rusqlite::params![old_envelope],
        )
        .unwrap();
        let scope = HandoffReplayScope {
            task_id: "T-HO-OLD",
            request_id: "req-ho-old",
            base_envelope: &base,
            actor_identity: "actor-1",
            agent_session_id: "sess-1",
            role: "executor",
        };
        // 旧式记录 + 未携带改版声明 → 旧式兼容重放（无 assignment 结果字段）。
        match handoff_replay_outcome(&tx, &scope).unwrap() {
            ReplayOutcome::Replay(v) => {
                assert_eq!(v["status"], "review");
                assert_eq!(v["replayed"], true);
                assert!(v.get("assignment_id").is_none());
                assert!(v.get("completed_assignment_ids").is_none());
            }
            _ => panic!("expected old-style replay"),
        }
        // 旧式记录 + 当前载荷携带 evidence_revision → 信息不足，拒绝。
        let declared = HandoffBusinessFingerprint {
            evidence_revision_json: r#"{"reason":"r","previous_sha256":"sha256:aa"}"#
                .to_string(),
        };
        let err = handoff_replay_outcome_with_fingerprint(&tx, &scope, &declared).unwrap_err();
        assert_eq!(err.code, "E_REQUEST_ID_REUSE_MISMATCH");
    }
}
