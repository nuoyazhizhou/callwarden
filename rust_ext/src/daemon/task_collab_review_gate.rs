//! 评审链门禁域：本轮凭据判定（S4 verdict 门禁 + R1 正式交接链 + F2 最新
//! 结论规则）、applied→close 验收依据复核（F3）与界线前缺历史交接豁免（F4）。
//! R1-A 自 task_collab_lifecycle_apply.rs 拆出，行为零变化
//! （REQ-15 · T-1797501978381-35510a73）。

use super::*;
use super::review_evidence::{read_gate_boundary, resolve_task_workspace};

/// S4: verdict ledger 门禁（T-1790563271814-14566fa4）——「独立复审 = 关闭门禁」。
///
/// review 态直接 apply/close（未经 apply 的 review→closed 跳变）必须满足其一：
/// 1. `task_verdict_events` 存在该任务的 `overall='pass'` verdict 入账，且该
///    verdict **未被已完成整改闭环消费**（T-1797332943376-110eb96c：逐条复用
///    next_action::pass_verdict_has_completed_remediation 的来源链判定——
///    source_outcome=adjudicator_returned 的 done fix_defect step + 关联
///    reported + executor_ready_for_review handoff 才算消费该 PASS。多轮退回
///    全部消费后必须有独立新一轮 PASS 才放行；整改历史不得被时间、记录总数、
///    最近一条或仅 overall 过滤「复活」），**且**该 PASS 的正式交接链完整
///    （R1 · REQ15-GOVHANDOFF-R1：有效 PASS → 对应 reviewer_pass → 对应
///    adjudicator_accepted，见 `verify_reviewer_pass_chain`）；
/// 2. 请求携带显式豁免 `verdict_waiver.reason`（非空），豁免由调用方写入
///    task_events（reason_code='verdict_waiver'）供审计，绝不静默放行。
/// 两者皆无 → `E_VERDICT_REQUIRED` fail-closed（在任何写入前拒绝）。
///
/// R1（T-1797389495976-3eb50af4 · rev2）收紧：当存在本轮有效（未被消费的）
/// PASS 时，其正式交接链必须完整——`verdict_waiver` **不代替交接**（AC-R1-4），
/// 链缺失/断链/歧义/陈旧直接结构化拒绝，不落入豁免分支；仅当任务完全不存在
/// 未消费 pass verdict 时才走既有豁免路径（legacy 无 verdict 任务的唯一逃生口，
/// 语义与 T-1790563271814-14566fa4 一致）。
///
/// R1-B（T-1797501978381-a4438298 · AC-B1）再收紧：最新有效投影为 BLOCKED 或
/// UNVERIFIED 时，本轮验收未通过——即便携带非空 `verdict_waiver`、存量豁免或
/// 更早完整 PASS 也在任何写入前结构化拒绝（`E_VERDICT_REQUIRED`）；waiver 不
/// 覆盖最新否决，不借旧 PASS，不处理未完成退回。applied→close 恢复路径由
/// `require_applied_chain_recheck` 对 waiver basis 做同依据本轮绑定复核（AC-B2）。
///
/// 刻意只拦 `current_status == "review"`：applied→closed 的 close 由
/// `require_applied_chain_recheck` 复核 apply 留存的同一链（AC-R1-3）；
/// cascade_close 的聚合收尾属系统路径（本就不查 verdict，见其文档）。
///
/// 返回值：
/// - `Ok(None)` = 不在门禁范围（非 review 态）；
/// - `Ok(Some(ReviewCredential::Chain))` = 本轮有效 PASS + 完整正式交接链；
/// - `Ok(Some(ReviewCredential::Waiver))` = 显式 verdict 豁免生效（调用方需落账）；
/// - `Ok(Some(ReviewCredential::Exemption))` = F4「界线前已在本次 review 且缺
///   历史交接」的独立显式豁免生效（调用方需落账 gov_handoff_exemption 事件）。
#[derive(Debug, Clone)]
pub(crate) enum ReviewCredential {
    /// 有效 PASS + 完整 reviewer_pass → adjudicator_accepted 正式交接链。
    Chain(ReviewChainRefs),
    /// 显式 verdict 豁免（仅覆盖 verdict 门禁；不代替正式交接）。
    Waiver(String),
    /// F4（AC-R1-4）：界线前已在本次 review 且缺历史交接的显式豁免
    /// （gov_handoff_exemption；与 verdict_waiver 互相独立，均不代替交接）。
    Exemption(GovHandoffExemption),
}

/// F4 豁免凭据：审批依据与缺项在 daemon 侧原子计算，调用方原样落账。
#[derive(Debug, Clone)]
pub(crate) struct GovHandoffExemption {
    pub approval_basis: String,
    pub reason: String,
    /// 链缺口类型：reviewer_pass / adjudicator_accepted。
    pub missing: String,
    /// 本轮轮次标识（最新未消费 pass verdict 的 verdict_id）。
    pub round: String,
    /// 豁免依据的 workspace 界线事件 id。
    pub gate_boundary_event_id: i64,
}

/// R1 正式交接链的固定引用（apply 同事务留存可恢复验收依据用，AC-R1-3）。
#[derive(Debug, Clone)]
pub(crate) struct ReviewChainRefs {
    pub verdict_id: String,
    pub reviewer_pass_handoff_event_id: String,
    pub reviewer_pass_request_id: String,
    pub adjudicator_accepted_handoff_event_id: String,
    pub adjudicator_accepted_request_id: String,
    /// 本轮 verdict 提交时刻（F1 界线判定：verdict 晚于 workspace 门禁界线
    /// 才激活受控证据校验；界线前轮次走 grace，零行为变化）。
    pub verdict_submitted_at: f64,
}

/// S4: verdict ledger 门禁（扩展版，含 R1 正式交接链门禁 + R2 整改 F2/F4）。
pub(crate) fn require_verdict_or_waiver(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
    current_status: &str,
    params: &Value,
    ts: f64,
) -> Result<Option<ReviewCredential>, DaemonRpcError> {
    if current_status != "review" {
        return Ok(None);
    }
    // AC-R1-1：有效 verdict 投影复用 read_effective_verdicts（versioned
    // normalization 逐事件复算；binding 缺失/规则撤销 → UNVERIFIED，不构成
    // pass 凭据；最新 BLOCKED / UNVERIFIED 均不得放行）。查询失败按
    // internal_error 上抛，不静默放行。
    let verdicts =
        crate::daemon::task_loop::verdict_evidence_gate::read_effective_verdicts(tx, task_id)?;
    // 本轮唯一有效 verdict：最新一条未被整改闭环消费的 pass verdict（老 PASS 被
    // 消费后跳过；最新未消费 PASS 的链不完整时不得回退借用更旧轮次的链——
    // AC-R1-2「不得借用旧事件拼链」）。
    //
    // R2 整改 F2（AC-R1-1）：最新一条 verdict（按入账序）若本身不是 pass
    // （BLOCKED/UNVERIFIED），不得跳过它借用更旧 PASS 的完整链——最新结论
    // 未通过即本轮验收未通过；R1-B（AC-B1）进一步收紧：最新 BLOCKED/UNVERIFIED
    // 在任何写入前直接结构化拒绝（见下方分支），即便携带显式豁免也不放行。
    let mut current_round: Option<crate::daemon::task_loop::verdict_evidence_gate::VerdictProjection> =
        None;
    for (idx, v) in verdicts.iter().rev().enumerate() {
        if v.normalized_overall != "pass" {
            if idx == 0 {
                // 最新 verdict 非 pass：禁止向更旧 PASS 借链（F2 fail-closed）
                break;
            }
            continue;
        }
        let consumed =
            crate::daemon::task_loop::next_action::pass_verdict_has_completed_remediation(
                tx, task_id, &v.verdict_id,
            )?;
        if !consumed {
            current_round = Some(v.clone());
            break;
        }
    }
    if let Some(v) = current_round {
        // R1 链门禁：verdict_waiver 不代替交接（AC-R1-4）——链失败直接结构化
        // 拒绝（先于任何写入），不落入下方豁免分支。
        // R2 整改 F4：链失败若属「缺历史交接」型且本次 review 早于 workspace
        // 界线，允许显式 gov_handoff_exemption 独立豁免（原子落账，伪造/
        // 界线未知/越权均拒绝）。
        let refs = verify_reviewer_pass_chain(tx, task_id, &v.verdict_id, v.submitted_at, None);
        match refs {
            Ok(refs) => return Ok(Some(ReviewCredential::Chain(refs))),
            Err(chain_err) => {
                if let Some(exemption) = try_legacy_handoff_exemption(
                    tx,
                    task_id,
                    params,
                    &v.verdict_id,
                    v.submitted_at,
                    &chain_err,
                    ts,
                )? {
                    return Ok(Some(ReviewCredential::Exemption(exemption)));
                }
                return Err(chain_err);
            }
        }
    }
    // R1-B（AC-B1 · T-1797501978381-a4438298）：最新有效投影为 BLOCKED 或
    // UNVERIFIED 时，本轮验收未通过——即便携带非空 verdict_waiver、存量豁免
    // 或更早完整 PASS 也不得放行（waiver 不覆盖最新否决，不借旧 PASS，不处理
    // 未完成退回），在任何写入前结构化拒绝。verdicts 为空（无任何投影）不触发
    // 本分支，legacy 无 verdict 任务的唯一逃生口保持不变。
    if let Some(latest) = verdicts.last() {
        if latest.normalized_overall != "pass" {
            return Err(DaemonRpcError::new(
                "E_VERDICT_REQUIRED",
                format!(
                    "任务 {} 最新 verdict {} 有效投影为 {}，本轮验收未通过，\
                     禁止 apply/close（verdict_waiver 不覆盖最新 BLOCKED/UNVERIFIED\
                     结论，须重新评审取得新一轮 PASS）",
                    task_id, latest.verdict_id, latest.normalized_overall
                ),
            ));
        }
    }
    // 无未消费 pass verdict → 仅显式非空豁免可放行（既有 S4 语义零变化）
    let waiver_reason = params
        .get("verdict_waiver")
        .and_then(|v| v.get("reason"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    match waiver_reason {
        Some(reason) => Ok(Some(ReviewCredential::Waiver(reason))),
        None => Err(DaemonRpcError::new(
            "E_VERDICT_REQUIRED",
            format!(
                "任务 {} 处于 review 态且无有效（未被整改闭环消费的）reviewer pass \
                 verdict 入账，禁止 apply/close；如确需豁免请携带 verdict_waiver.reason\
                 （将写入 task_events 供审计）",
                task_id
            ),
        )),
    }
}

/// 读取本任务全部 handoff_structured 事件（event_id 升序）并解析 envelope。
/// 查询/解析失败按 internal_error 上抛（fail-closed，不静默放行；AC-R1-2
/// 「查询、解析或证据错误均在推进状态前结构化拒绝」）。
pub(crate) fn load_handoff_envelopes(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
) -> Result<Vec<(i64, String, Value)>, DaemonRpcError> {
    let mut stmt = tx
        .prepare(
            "SELECT event_id, role, reason FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'handoff_structured' \
             ORDER BY event_id ASC",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("交接链查询失败: {}", e)))?;
    let rows = stmt
        .query_map(params![task_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("交接链遍历失败: {}", e)))?;
    let mut envelopes = Vec::new();
    for row in rows {
        let (event_id, role, raw) = row
            .map_err(|e| DaemonRpcError::internal_error(format!("交接链读取失败: {}", e)))?;
        let envelope: Value = serde_json::from_str(&raw).map_err(|e| {
            DaemonRpcError::internal_error(format!(
                "handoff_structured event {} envelope 解析失败: {}",
                event_id, e
            ))
        })?;
        envelopes.push((event_id, role, envelope));
    }
    Ok(envelopes)
}

/// 最近一次 reopen 事件（id + 权威时间戳）。reopen 写 reason_code='reopened' 且
/// to_status='in_progress'（task_collab_lifecycle_ops.rs），是轮次边界。
fn last_reopen_boundary(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
) -> Result<Option<(i64, f64)>, DaemonRpcError> {
    let row: Option<(i64, f64)> = tx
        .query_row(
            "SELECT event_id, authoritative_timestamp FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'reopened' \
             ORDER BY event_id DESC LIMIT 1",
            params![task_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| DaemonRpcError::internal_error(format!("reopen 界线查询失败: {}", e)))?;
    Ok(row)
}

/// R1（REQ15-GOVHANDOFF-R1 · T-1797389495976-3eb50af4）：验证 verdict 的正式
/// 交接链——唯一 reviewer_pass（envelope.source_verdict_id 精确绑定该 verdict）
/// → 紧随其后的唯一 adjudicator_accepted（中间无其他 handoff_structured）。
///
/// - reviewer_pass envelope 必须携带非空 snapshot_id / view_manifest_hash /
///   handoff_event_id 且路由为 reviewer→adjudicator（AC-R1-2；身份一致性与
///   独立性由 handoff 提交时 `E_HANDOFF_VERDICT_IDENTITY_MISMATCH` 与 apply 的
///   reviewer lease 跨角色独立性门禁保证，此处核持久化字段一致性）；
/// - 整条链必须晚于最近一次 reopen（重新开单后的旧链不得放行，AC-R1-1/4）；
/// - `handoff_event_bound` 供 applied→closed 复核按 apply 时点有界重放（None =
///   apply 路径无界）；
/// - 链缺失 / 断链 / 歧义 / 陈旧 / step_id 不一致均结构化拒绝。
fn verify_reviewer_pass_chain(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
    verdict_id: &str,
    verdict_submitted_at: f64,
    handoff_event_bound: Option<i64>,
) -> Result<ReviewChainRefs, DaemonRpcError> {
    let envelopes = load_handoff_envelopes(tx, task_id)?;
    let in_bound = |event_id: i64| -> bool {
        handoff_event_bound.map(|b| event_id <= b).unwrap_or(true)
    };

    // 1. 唯一 reviewer_pass：envelope.source_verdict_id 精确绑定本 verdict。
    let mut vp: Option<(i64, String, Value)> = None;
    for (event_id, role, envelope) in &envelopes {
        if !in_bound(*event_id) {
            continue;
        }
        if envelope.get("outcome").and_then(Value::as_str) == Some("reviewer_pass")
            && envelope.get("source_verdict_id").and_then(Value::as_str) == Some(verdict_id)
        {
            if vp.is_some() {
                return Err(DaemonRpcError::new(
                    "E_REVIEW_CHAIN_AMBIGUOUS",
                    format!(
                        "任务 {} 的 verdict {} 存在多条 reviewer_pass 交接，链歧义\
                         （重试须复用原 request_id，由 handoff 幂等去重）",
                        task_id, verdict_id
                    ),
                ));
            }
            vp = Some((*event_id, role.clone(), envelope.clone()));
        }
    }
    let (vp_event_id, vp_role, vp_env) = match vp {
        Some(v) => v,
        None => {
            return Err(DaemonRpcError::new(
                "E_REVIEWER_PASS_HANDOFF_REQUIRED",
                format!(
                    "任务 {} 处于 review 态且 verdict {} 无对应 reviewer_pass \
                     handoff_structured 事件（OBS-001 型缺正式交接），禁止 apply/close",
                    task_id, verdict_id
                ),
            ));
        }
    };

    // 2. reviewer_pass provenance 完整性（AC-R1-2）。
    let non_empty = |env: &Value, key: &str| -> bool {
        env.get(key)
            .and_then(Value::as_str)
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    };
    if vp_role != "reviewer"
        || vp_env.get("from_role").and_then(Value::as_str) != Some("reviewer")
        || vp_env.get("next_role").and_then(Value::as_str) != Some("adjudicator")
        || !non_empty(&vp_env, "snapshot_id")
        || !non_empty(&vp_env, "view_manifest_hash")
        || !non_empty(&vp_env, "handoff_event_id")
    {
        return Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_PROVENANCE_INVALID",
            format!(
                "任务 {} 的 reviewer_pass 交接缺少完整 provenance\
                 （reviewer→adjudicator 路由、snapshot_id、view_manifest_hash、handoff_event_id）",
                task_id
            ),
        ));
    }

    // 3. reopen 轮次边界：verdict 与 reviewer_pass 均须晚于最近一次 reopen
    //    （重新开单后的旧链不得放行）。
    if let Some((reopen_id, reopen_ts)) = last_reopen_boundary(tx, task_id)? {
        if verdict_submitted_at < reopen_ts || vp_event_id < reopen_id {
            return Err(DaemonRpcError::new(
                "E_REVIEW_CHAIN_STALE",
                format!(
                    "任务 {} 的 reviewer_pass 交接早于最近一次 reopen（旧轮链不得放行），\
                     须按新轮次重新评审并完成正式交接",
                    task_id
                ),
            ));
        }
    }

    // 4. 紧随 reviewer_pass 的必须是唯一 adjudicator_accepted：中间出现任何其他
    //    handoff（退回/新评审轮）即链断；连续多个 accepted 即歧义。
    let mut accepted: Option<(i64, Value)> = None;
    for (event_id, _role, envelope) in &envelopes {
        if *event_id <= vp_event_id || !in_bound(*event_id) {
            continue;
        }
        let outcome = envelope.get("outcome").and_then(Value::as_str).unwrap_or("");
        if outcome == "adjudicator_accepted" {
            if accepted.is_some() {
                return Err(DaemonRpcError::new(
                    "E_REVIEW_CHAIN_AMBIGUOUS",
                    format!(
                        "任务 {} 的 reviewer_pass 交接之后存在多条 adjudicator_accepted，\
                         链歧义（重试须复用原 request_id）",
                        task_id
                    ),
                ));
            }
            accepted = Some((*event_id, envelope.clone()));
        } else {
            break;
        }
    }
    let (acc_event_id, acc_env) = match accepted {
        Some(v) => v,
        None => {
            return Err(DaemonRpcError::new(
                "E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED",
                format!(
                    "任务 {} 的 reviewer_pass 交接之后无紧随的 adjudicator_accepted\
                     handoff_structured 事件，禁止 apply/close",
                    task_id
                ),
            ));
        }
    };

    // 5. accepted envelope 路由与 step_id 一致性（stepless 双 null 合法）。
    if acc_env.get("from_role").and_then(Value::as_str) != Some("adjudicator")
        || acc_env.get("next_role").and_then(Value::as_str) != Some("complete")
    {
        return Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_BROKEN",
            format!(
                "任务 {} 的 adjudicator_accepted 交接路由不合法（须 adjudicator→complete）",
                task_id
            ),
        ));
    }
    let step_of = |env: &Value| -> Value {
        env.get("step_id").cloned().unwrap_or(Value::Null)
    };
    if step_of(&vp_env) != step_of(&acc_env) {
        return Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_STEP_MISMATCH",
            format!(
                "任务 {} 的 reviewer_pass 与 adjudicator_accepted step_id 不一致",
                task_id
            ),
        ));
    }
    let str_field = |env: &Value, key: &str| -> String {
        env.get(key).and_then(Value::as_str).unwrap_or("").to_string()
    };
    Ok(ReviewChainRefs {
        verdict_id: verdict_id.to_string(),
        reviewer_pass_handoff_event_id: str_field(&vp_env, "handoff_event_id"),
        reviewer_pass_request_id: str_field(&vp_env, "request_id"),
        adjudicator_accepted_handoff_event_id: str_field(&acc_env, "handoff_event_id"),
        adjudicator_accepted_request_id: str_field(&acc_env, "request_id"),
        verdict_submitted_at,
    })
}

/// R1（AC-R1-3/AC-R1-4）：applied→closed 的链复核——「applied_pending_close 只续
/// close 并复核同一链」；存量 applied 依据不足暂停。
///
/// 1. 读 apply 留存的最新 `review_chain_basis` 事件：
///    - mode=verdict_chain → 复核引用的 verdict 与两条 handoff 事件仍在账且
///      envelope 关键字段一致（ledger append-only，正常恒成立；被篡改/缺失即拒）；
///    - mode=verdict_waiver → 复核 apply 时的 verdict_waiver 事件在账且豁免
///      理由与 basis 留存逐字一致（R2 整改 N1：豁免/waiver 凭据 apply 同事务
///      留存 basis，close 侧凭对应事件复核放行，消除「豁免 apply 后恢复 close
///      必拒」的状态机死锁）；
///    - mode=gov_handoff_exemption → 复核 apply 时的 gov_handoff_exemption
///      事件在账且轮次与 basis 留存一致（同上，N1）；
///    - 解析失败/未知 mode → fail-closed。
/// 2. 无 basis（存量 applied / 旧二进制 apply）：以最新 applied 事件为时点锚，
///    有界重放链扫描——存在未消费 pass verdict 而链不全 → 结构化拒绝
///    （OBS-001 型依据不足，暂停 close）；完全无链痕迹 → 祖父放行（不扩大
///    历史入口权限，兼容旧二进制 applied 与直接 seed 的测试夹具）。
pub(crate) fn require_applied_chain_recheck(
    store: &TaskCollabStore,
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
) -> Result<(), DaemonRpcError> {
    // 1. apply 留存的验收依据
    let basis_raw: Option<String> = tx
        .query_row(
            "SELECT reason FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'review_chain_basis' \
             ORDER BY event_id DESC LIMIT 1",
            params![task_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("review_chain_basis 查询失败: {}", e))
        })?;
    if let Some(raw) = basis_raw {
        let basis: Value = serde_json::from_str(&raw).map_err(|e| {
            DaemonRpcError::internal_error(format!(
                "review_chain_basis 事件解析失败: {}",
                e
            ))
        })?;
        let mode = basis.get("mode").and_then(Value::as_str).unwrap_or("");
        if mode == "verdict_chain" {
            return recheck_chain_refs(tx, task_id, &basis);
        }
        if mode == "verdict_waiver" {
            // R2 整改 N1：basis 与 verdict_waiver 事件由 apply/close 同事务成对
            // 写入；复核事件在账且 reason 与 basis 留存的豁免理由逐字一致
            //（事件被删/被换成其他理由即依据不足暂停）。
            let basis_reason = basis
                .get("waiver_reason")
                .and_then(Value::as_str)
                .unwrap_or("");
            if basis_reason.trim().is_empty() {
                return Err(DaemonRpcError::new(
                    "E_REVIEW_CHAIN_BASIS_MISSING",
                    format!(
                        "任务 {} 的 apply 验收依据声明 verdict_waiver 但未留存豁免理由，\
                         applied→close 暂停",
                        task_id
                    ),
                ));
            }
            let waiver_count: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM task_events \
                     WHERE task_id = ?1 AND reason_code = 'verdict_waiver' \
                       AND to_status = 'applied' AND reason = ?2",
                    params![task_id, format!("verdict waiver: {basis_reason}")],
                    |r| r.get(0),
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("verdict_waiver 查询失败: {}", e))
                })?;
            if waiver_count > 0 {
                // R1-B（AC-B2）：waiver basis 须与本轮绑定——复核当前最新有效
                // 投影非 BLOCKED/UNVERIFIED（旧错误放行路径签发的 waiver 不得
                // 续关，最新否决同样不可豁免），且当前无未被整改闭环消费的
                // pass verdict（出现新轮次 PASS 即 waiver 不再绑定本轮，须走
                // 完整正式交接链）。任一不满足即依据不足，applied→close 暂停。
                let verdicts =
                    crate::daemon::task_loop::verdict_evidence_gate::read_effective_verdicts(
                        tx, task_id,
                    )?;
                if let Some(latest) = verdicts.last() {
                    if latest.normalized_overall != "pass" {
                        return Err(DaemonRpcError::new(
                            "E_REVIEW_CHAIN_BASIS_MISSING",
                            format!(
                                "任务 {} 的 apply 验收依据声明 verdict_waiver 但最新\
                                 verdict {} 投影为 {}，waiver 不覆盖最新 BLOCKED/UNVERIFIED\
                                 结论，applied→close 暂停",
                                task_id, latest.verdict_id, latest.normalized_overall
                            ),
                        ));
                    }
                }
                for v in verdicts.iter().rev() {
                    if v.normalized_overall != "pass" {
                        continue;
                    }
                    let consumed =
                        crate::daemon::task_loop::next_action::pass_verdict_has_completed_remediation(
                            tx, task_id, &v.verdict_id,
                        )?;
                    if !consumed {
                        return Err(DaemonRpcError::new(
                            "E_REVIEW_CHAIN_BASIS_MISSING",
                            format!(
                                "任务 {} 的 apply 验收依据声明 verdict_waiver 但存在\
                                 未消费 pass verdict {}（新一轮评审已开始），waiver 不再\
                                 绑定本轮，applied→close 暂停（须走完整正式交接链）",
                                task_id, v.verdict_id
                            ),
                        ));
                    }
                }
                return Ok(());
            }
            return Err(DaemonRpcError::new(
                "E_REVIEW_CHAIN_BASIS_MISSING",
                format!(
                    "任务 {} 的 apply 验收依据声明 verdict_waiver 豁免但豁免事件缺失\
                     （或与留存理由不一致），applied→close 暂停",
                    task_id
                ),
            ));
        }
        if mode == "gov_handoff_exemption" {
            // R2 整改 N1：豁免凭据 apply 时同事务留存 basis——复核对应
            // gov_handoff_exemption 事件在账且轮次与 basis 一致（豁免事件被删/
            // 被换成其他轮次即依据不足暂停，防「豁免落账后被抹除」绕过）。
            let basis_round = basis.get("round").and_then(Value::as_str).unwrap_or("");
            if basis_round.trim().is_empty() {
                return Err(DaemonRpcError::new(
                    "E_REVIEW_CHAIN_BASIS_MISSING",
                    format!(
                        "任务 {} 的 apply 验收依据声明 gov_handoff_exemption 但未留存\
                         轮次引用，applied→close 暂停",
                        task_id
                    ),
                ));
            }
            let env_raw: Option<String> = tx
                .query_row(
                    "SELECT reason FROM task_events \
                     WHERE task_id = ?1 AND reason_code = 'gov_handoff_exemption' \
                       AND to_status = 'applied' \
                     ORDER BY event_id DESC LIMIT 1",
                    params![task_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("gov_handoff_exemption 查询失败: {}", e))
                })?;
            let Some(env_raw) = env_raw else {
                return Err(DaemonRpcError::new(
                    "E_REVIEW_CHAIN_BASIS_MISSING",
                    format!(
                        "任务 {} 的 apply 验收依据声明 gov_handoff_exemption 但豁免事件\
                         缺失，applied→close 暂停",
                        task_id
                    ),
                ));
            };
            let env: Value = serde_json::from_str(&env_raw).map_err(|e| {
                DaemonRpcError::internal_error(format!(
                    "gov_handoff_exemption 事件解析失败: {}",
                    e
                ))
            })?;
            if env.get("round").and_then(Value::as_str) != Some(basis_round) {
                return Err(DaemonRpcError::new(
                    "E_REVIEW_CHAIN_BASIS_MISSING",
                    format!(
                        "任务 {} 的豁免事件轮次与验收依据不一致（basis={}），\
                         applied→close 暂停",
                        task_id, basis_round
                    ),
                ));
            }
            return Ok(());
        }
        return Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_BASIS_MISSING",
            format!(
                "任务 {} 的 apply 验收依据 mode 无法识别（{}），applied→close 暂停",
                task_id, mode
            ),
        ));
    }

    // 2. 无 basis：以最新 applied 事件为时点锚，有界重放链扫描（存量/旧二进制）
    let applied: Option<(i64, f64)> = tx
        .query_row(
            "SELECT event_id, authoritative_timestamp FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'applied' AND to_status = 'applied' \
             ORDER BY event_id DESC LIMIT 1",
            params![task_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| DaemonRpcError::internal_error(format!("applied 锚点查询失败: {}", e)))?;
    // R2 整改 F3（AC-R1-3）：无 applied 事件时无法构造有界重放时点锚——
    // 存在任何 verdict 历史痕迹即 fail-closed（无界扫描永不执行）；完全零痕迹
    // （直接 seed 的纯夹具）才允许祖父放行。
    if applied.is_none() {
        let traces = count_verdict_history_traces(tx, task_id)?;
        if traces > 0 {
            return Err(DaemonRpcError::new(
                "E_REVIEW_CHAIN_BASIS_MISSING",
                format!(
                    "任务 {} 无 apply 留存验收依据且无 applied 事件锚点，但存在 \
                     {traces} 条 verdict 历史痕迹（verdict 行 / source_verdict_id \
                     handoff / fix_defect metadata / review_chain_basis），\
                     applied→close 依据不足暂停",
                    task_id
                ),
            ));
        }
        return Ok(());
    }
    let applied_event_id = applied.as_ref().map(|(id, _)| *id);
    let applied_ts = applied.as_ref().map(|(_, ts)| *ts);

    let verdicts =
        crate::daemon::task_loop::verdict_evidence_gate::read_effective_verdicts(tx, task_id)?;
    let mut current_round: Option<crate::daemon::task_loop::verdict_evidence_gate::VerdictProjection> =
        None;
    for v in verdicts.iter().rev() {
        // apply 之后新提交的 verdict 不属于本轮验收依据
        if let Some(ts) = applied_ts {
            if v.submitted_at > ts {
                continue;
            }
        }
        if v.normalized_overall != "pass" {
            continue;
        }
        let consumed =
            crate::daemon::task_loop::next_action::pass_verdict_has_completed_remediation(
                tx, task_id, &v.verdict_id,
            )?;
        if !consumed {
            current_round = Some(v.clone());
            break;
        }
    }
    if let Some(v) = current_round {
        // verdict 在场而链不全 → OBS-001 型依据不足，暂停（AC-R1-4）
        verify_reviewer_pass_chain(
            tx,
            task_id,
            &v.verdict_id,
            v.submitted_at,
            applied_event_id,
        )?;
        return Ok(());
    }
    // 无未消费 pass verdict：R2 整改 F3——祖父放行前核对 verdict 历史痕迹。
    // verdict 行可被删除，但 handoff envelope 的 source_verdict_id、fix_defect
    // metadata、review_chain_basis 是删不掉的旁证；痕迹 > 0 说明曾有 verdict
    // 参与验收，现状（无 verdict 可复核）即依据不足，拒绝祖父放行。
    let traces = count_verdict_history_traces(tx, task_id)?;
    if traces > 0 {
        return Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_BASIS_MISSING",
            format!(
                "任务 {} 无未消费 pass verdict 但存在 {traces} 条 verdict 历史痕迹\
                 （verdict 行 / source_verdict_id handoff / fix_defect metadata / \
                 review_chain_basis），applied→close 依据不足暂停",
                task_id
            ),
        ));
    }
    // 完全零痕迹 → 祖父放行（不扩大历史入口权限）
    Ok(())
}

/// 复核 apply 留存的链引用：verdict 仍未被消费、两条 handoff 事件仍在账且
/// envelope 关键字段与 basis 一致（ledger append-only，被篡改/缺失即拒）。
fn recheck_chain_refs(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
    basis: &Value,
) -> Result<(), DaemonRpcError> {
    let str_field = |key: &str| -> String {
        basis.get(key).and_then(Value::as_str).unwrap_or("").to_string()
    };
    let verdict_id = str_field("verdict_id");
    let vp_handoff_event_id = str_field("reviewer_pass_handoff_event_id");
    let vp_request_id = str_field("reviewer_pass_request_id");
    let acc_handoff_event_id = str_field("adjudicator_accepted_handoff_event_id");
    let acc_request_id = str_field("adjudicator_accepted_request_id");
    if verdict_id.is_empty()
        || vp_handoff_event_id.is_empty()
        || vp_request_id.is_empty()
        || acc_handoff_event_id.is_empty()
        || acc_request_id.is_empty()
    {
        return Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_BASIS_MISSING",
            format!(
                "任务 {} 的 apply 验收依据链引用不完整，applied→close 暂停",
                task_id
            ),
        ));
    }
    // verdict 仍在账且未被整改闭环消费（消费即本轮凭据已失效，须新一轮）
    let verdict_count: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM task_verdict_events \
             WHERE task_id = ?1 AND verdict_id = ?2",
            params![task_id, verdict_id],
            |r| r.get(0),
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("verdict 复核查询失败: {}", e)))?;
    if verdict_count == 0 {
        return Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_BASIS_MISSING",
            format!(
                "任务 {} 的 apply 验收依据引用的 verdict {} 不在账，applied→close 暂停",
                task_id, verdict_id
            ),
        ));
    }
    let consumed = crate::daemon::task_loop::next_action::pass_verdict_has_completed_remediation(
        tx, task_id, &verdict_id,
    )?;
    if consumed {
        return Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_BASIS_MISSING",
            format!(
                "任务 {} 的 apply 验收依据引用的 verdict {} 已被整改闭环消费，\
                 applied→close 暂停（须新一轮评审）",
                task_id, verdict_id
            ),
        ));
    }
    // 两条 handoff 事件仍在账且 envelope 关键字段一致
    let envelopes = load_handoff_envelopes(tx, task_id)?;
    let find_by_handoff_event_id = |handoff_event_id: &str, outcome: &str| -> Result<Value, DaemonRpcError> {
        for (_event_id, _role, envelope) in &envelopes {
            if envelope.get("handoff_event_id").and_then(Value::as_str) == Some(handoff_event_id) {
                if envelope.get("outcome").and_then(Value::as_str) != Some(outcome) {
                    return Err(DaemonRpcError::new(
                        "E_REVIEW_CHAIN_BASIS_MISSING",
                        format!(
                            "任务 {} 的 apply 验收依据引用的 handoff {} outcome 不符，\
                             applied→close 暂停",
                            task_id, handoff_event_id
                        ),
                    ));
                }
                return Ok(envelope.clone());
            }
        }
        Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_BASIS_MISSING",
            format!(
                "任务 {} 的 apply 验收依据引用的 handoff {} 不在账，applied→close 暂停",
                task_id, handoff_event_id
            ),
        ))
    };
    let vp_env = find_by_handoff_event_id(&vp_handoff_event_id, "reviewer_pass")?;
    let acc_env = find_by_handoff_event_id(&acc_handoff_event_id, "adjudicator_accepted")?;
    if vp_env.get("source_verdict_id").and_then(Value::as_str) != Some(verdict_id.as_str())
        || vp_env.get("request_id").and_then(Value::as_str) != Some(vp_request_id.as_str())
        || acc_env.get("request_id").and_then(Value::as_str) != Some(acc_request_id.as_str())
    {
        return Err(DaemonRpcError::new(
            "E_REVIEW_CHAIN_BASIS_MISSING",
            format!(
                "任务 {} 的 apply 验收依据链引用与 ledger 不一致，applied→close 暂停",
                task_id
            ),
        ));
    }
    Ok(())
}

/// F3：verdict 历史痕迹计数——verdict 行 / 带 source_verdict_id 的 handoff
/// envelope / fix_defect metadata（result 列）/ review_chain_basis 事件。
/// verdict 行可被删，但 handoff envelope、fix_defect metadata、basis 是删不掉
/// 的旁证；痕迹 > 0 即曾有 verdict 参与验收，祖父放行前必须核对。
fn count_verdict_history_traces(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
) -> Result<i64, DaemonRpcError> {
    let verdict_rows: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM task_verdict_events WHERE task_id = ?1",
            params![task_id],
            |r| r.get(0),
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("verdict 痕迹查询失败: {}", e)))?;
    let handoff_traces: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'handoff_structured' \
               AND reason LIKE '%source_verdict_id%'",
            params![task_id],
            |r| r.get(0),
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("handoff 痕迹查询失败: {}", e)))?;
    let fix_traces: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM task_steps \
             WHERE task_id = ?1 AND action = 'fix_defect' \
               AND result LIKE '%source_verdict_id%'",
            params![task_id],
            |r| r.get(0),
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("fix_defect 痕迹查询失败: {}", e)))?;
    let basis_traces: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'review_chain_basis'",
            params![task_id],
            |r| r.get(0),
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("basis 痕迹查询失败: {}", e)))?;
    Ok(verdict_rows + handoff_traces + fix_traces + basis_traces)
}

/// F4：本次 review 进入时刻（最近一次 to_status='review' 事件）。
fn review_entry_ts(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
) -> Result<Option<f64>, DaemonRpcError> {
    let row: Option<f64> = tx
        .query_row(
            "SELECT authoritative_timestamp FROM task_events \
             WHERE task_id = ?1 AND to_status = 'review' \
             ORDER BY event_id DESC LIMIT 1",
            params![task_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| DaemonRpcError::internal_error(format!("review 进入时刻查询失败: {}", e)))?;
    Ok(row)
}

/// F4（AC-R1-4）：「界线前已在本次 review 且缺历史交接」的独立显式豁免资格
/// 判定。全部通过返回豁免凭据（调用方原子落账 gov_handoff_exemption 事件）；
/// 任一不满足即结构化拒绝（伪造=E_EXEMPTION_INVALID / 界线未知=
/// E_GATE_BOUNDARY_UNKNOWN / 越权=E_EXEMPTION_NOT_ELIGIBLE / 链失败类型不符=
/// E_EXEMPTION_NOT_ELIGIBLE）。未携带豁免请求时原样返回 None（链错误不受影响）。
fn try_legacy_handoff_exemption(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
    params: &Value,
    verdict_id: &str,
    verdict_submitted_at: f64,
    chain_err: &DaemonRpcError,
    _ts: f64,
) -> Result<Option<GovHandoffExemption>, DaemonRpcError> {
    // 1) 请求必须显式携带 gov_handoff_exemption（否则不介入，原链错误返回）
    let req = match params.get("gov_handoff_exemption") {
        Some(v) if v.is_object() => v,
        _ => return Ok(None),
    };
    let approval_basis = req
        .get("approval_basis")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let reason = req
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if approval_basis.is_empty() || reason.is_empty() {
        return Err(DaemonRpcError::new(
            "E_EXEMPTION_INVALID",
            format!(
                "任务 {} 的 gov_handoff_exemption 缺 approval_basis 或 reason（均须非空）",
                task_id
            ),
        ));
    }
    // 2) 链失败必须是「缺历史交接」型（缺 reviewer_pass / 缺 adjudicator_accepted）；
    //    断链/歧义/陈旧/provenance 不完整属真实治理缺陷，不得豁免
    let missing = match chain_err.code.as_str() {
        "E_REVIEWER_PASS_HANDOFF_REQUIRED" => "reviewer_pass",
        "E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED" => "adjudicator_accepted",
        _ => {
            return Err(DaemonRpcError::new(
                "E_EXEMPTION_NOT_ELIGIBLE",
                format!(
                    "任务 {} 的链失败类型（{}）不属「缺历史交接」型，不得豁免",
                    task_id, chain_err.code
                ),
            ));
        }
    };
    // 3) workspace 绑定必须唯一（界线未知 → 拒绝）
    let (workspace_id, _root_path) = match resolve_task_workspace(tx, task_id)? {
        Some(v) => v,
        None => {
            return Err(DaemonRpcError::new(
                "E_GATE_BOUNDARY_UNKNOWN",
                format!(
                    "任务 {} 无唯一 workspace 绑定，门禁界线未知，豁免不可用",
                    task_id
                ),
            ));
        }
    };
    // 4) 界线必须已在账（首启由首个严格链迁移触发；豁免本身不触发首启）
    let (boundary_event_id, boundary_ts) = match read_gate_boundary(tx, workspace_id)? {
        Some(b) => b,
        None => {
            return Err(DaemonRpcError::new(
                "E_GATE_BOUNDARY_UNKNOWN",
                format!("workspace {workspace_id} 尚无门禁界线事件，豁免不可用"),
            ));
        }
    };
    // 5) 越权拒绝：本次 review 必须早于界线（「界线前已在本次 review」）
    let entry = review_entry_ts(tx, task_id)?.unwrap_or(verdict_submitted_at);
    if entry >= boundary_ts {
        return Err(DaemonRpcError::new(
            "E_EXEMPTION_NOT_ELIGIBLE",
            format!(
                "任务 {} 的本次 review 晚于门禁界线（entry={entry} >= \
                 boundary={boundary_ts}），须完成完整正式交接链，不得豁免",
                task_id
            ),
        ));
    }
    Ok(Some(GovHandoffExemption {
        approval_basis: approval_basis.to_string(),
        reason: reason.to_string(),
        missing: missing.to_string(),
        round: verdict_id.to_string(),
        gate_boundary_event_id: boundary_event_id,
    }))
}
