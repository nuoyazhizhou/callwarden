//! 任务交付生命周期域：apply、close 与 capture diff。
//! 保留原有 lease、子任务门禁、证据和事务语义。

use super::*;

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
fn require_verdict_or_waiver(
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
    // 未通过即本轮验收未通过，直接落入下方豁免判定（无显式豁免即拒绝）。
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
fn load_handoff_envelopes(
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

/// 把显式豁免写入 task_events（审计轨迹：谁在什么状态下豁免了 verdict 门禁）。
fn record_verdict_waiver_event(
    store: &TaskCollabStore,
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
    current_status: &str,
    target_status: &str,
    reason: &str,
    owner_key: &str,
    role: &str,
    ts: f64,
) -> Result<(), DaemonRpcError> {
    let seq = store.next_seq();
    tx.execute(
        "INSERT INTO task_events
         (task_id, from_status, to_status, reason_code, reason, actor_identity, role, monotonic_seq, authoritative_timestamp)
         VALUES (?1, ?2, ?3, 'verdict_waiver', ?4, ?5, ?6, ?7, ?8)",
        params![
            task_id,
            current_status,
            target_status,
            format!("verdict waiver: {}", reason),
            owner_key,
            role,
            seq,
            ts
        ],
    )
    .map_err(|e| {
        DaemonRpcError::internal_error(format!("verdict_waiver 事件写入失败: {}", e))
    })?;
    Ok(())
}

/// R1（AC-R1-3）：apply/close 同事务留存可恢复的验收依据——把本轮凭据（链引用
/// 或豁免）固定为独立 append-only 审计事件，供 applied→closed 复核与后续审计回放。
fn record_review_chain_basis_event(
    store: &TaskCollabStore,
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
    from_status: &str,
    target_status: &str,
    basis: &Value,
    owner_key: &str,
    role: &str,
    ts: f64,
) -> Result<(), DaemonRpcError> {
    let seq = store.next_seq();
    tx.execute(
        "INSERT INTO task_events
         (task_id, from_status, to_status, reason_code, reason, actor_identity, role, monotonic_seq, authoritative_timestamp)
         VALUES (?1, ?2, ?3, 'review_chain_basis', ?4, ?5, ?6, ?7, ?8)",
        params![task_id, from_status, target_status, basis.to_string(), owner_key, role, seq, ts],
    )
    .map_err(|e| {
        DaemonRpcError::internal_error(format!("review_chain_basis 事件写入失败: {}", e))
    })?;
    Ok(())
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
fn require_applied_chain_recheck(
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

// ===========================================================================
// R2 整改（REQ15-GOVHANDOFF-R1-REV2 · T-1797389495976-3eb50af4 ·
// S-59f9ffe3355336afbb8aea05 · fix_defect，来源 verdict
// V-d82673df33e731d953e77af4 F1/F2/F3/F4）
//
// F1（AC-R1-5）：受控证据校验——apply 与恢复 close 复核本轮绑定各版本原件与
// SHA256；只认任务绑定 workspace 的可信持久根；拒绝任意路径/只信声明；
// Gate+Commit 双相复核覆盖「验证到提交期间替换」（TOCTOU）。
// 契约详见证据目录 hook-contract.md（单列交付）。
// F3（AC-R1-3）：无 applied 事件时 fail-closed（无界扫描永不执行）；「无链
// 痕迹→祖父放行」前核对 verdict 历史痕迹，防删 verdict 绕过。
// F4（AC-R1-4）：workspace 级「首次启用」持久界线（重启不漂移）+「界线前已
// 在本次 review 且缺历史交接」的独立显式豁免（伪造/界线未知/越权均拒绝）。
// ===========================================================================

/// F1：单条受控证据引用（来源 handoff envelope 或 basis 留存）。
#[derive(Debug, Clone)]
pub(crate) struct EvidenceRef {
    /// 证据来源：'reviewer_pass' / 'adjudicator_accepted' / 'basis'。
    pub origin: String,
    /// 相对可信根的路径（词法校验通过后才允许解析）。
    pub path: String,
    /// 声明哈希（规范化为小写 64 位十六进制）。
    pub sha256: String,
}

/// F1：证据门禁上下文（apply/close 同事务内一次 Gate 相的结果）。
#[derive(Debug, Clone, Default)]
pub(crate) struct EvidenceGateContext {
    /// 可信根（None = 门禁未激活：无唯一绑定或界线前 grace）。
    pub root: Option<std::path::PathBuf>,
    /// 本轮绑定的全部证据引用（激活且 post-boundary 时非空）。
    pub refs: Vec<EvidenceRef>,
    /// Gate 相逐条实际字节哈希（Commit 相比对基准）。
    pub gate_hashes: Vec<String>,
    /// workspace 界线事件 id（首启时为本次写入的 id）。
    pub gate_boundary_event_id: Option<i64>,
    /// 本次迁移是否执行了严格证据校验（post-boundary）。
    pub verified: bool,
}

/// F1：规范化声明哈希——接受 `sha256:<64位十六进制>` 或裸 64 位十六进制，
/// 大小写不敏感；其余格式一律 E_REVIEW_EVIDENCE_HASH_MISMATCH（含格式非法）。
/// R2（T-1797389569363-54e74f60）：pub(crate) 跨模块复用（可见性启用，零逻辑变更）。
pub(crate) fn normalize_declared_sha256(raw: &str) -> Result<String, DaemonRpcError> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("sha256:")
        .unwrap_or(trimmed)
        .trim()
        .to_ascii_lowercase();
    let valid = hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    if !valid {
        return Err(DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_HASH_MISMATCH",
            format!(
                "证据声明哈希格式非法（须为 sha256:<64位十六进制> 或裸 64 位十六进制）：{raw}"
            ),
        ));
    }
    Ok(hex)
}

/// F1：证据路径违反读取约定的结构化拒绝。
fn evidence_path_invalid(r: &EvidenceRef) -> DaemonRpcError {
    DaemonRpcError::new(
        "E_REVIEW_EVIDENCE_PATH_INVALID",
        format!(
            "证据路径违反读取约定（须为可信根下相对路径，禁绝对/盘符/UNC/../反斜杠）: {}",
            r.path
        ),
    )
}

/// F1：解析任务绑定的唯一 workspace 可信根——恰好 1 条绑定才可解析；
/// 0 条返回 None（门禁不激活，legacy 零变化）；>1 条属异常态，R2 整改 N3
/// 改为结构化拒绝（fail-closed 纵深防御，异常态不再静默关闭安全门）。
/// R2（T-1797389569363-54e74f60）：pub(crate) 跨模块复用（可见性启用，零逻辑变更）。
pub(crate) fn resolve_task_workspace(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
) -> Result<Option<(i64, String)>, DaemonRpcError> {
    let mut stmt = tx
        .prepare(
            "SELECT w.id, w.root_path FROM workspaces w \
             JOIN task_workspace_bindings b ON b.workspace_id = w.id \
             WHERE b.task_id = ?1 ORDER BY w.id",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("工作区绑定查询失败: {}", e)))?;
    let rows = stmt
        .query_map(params![task_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("工作区绑定遍历失败: {}", e)))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| DaemonRpcError::internal_error(format!("工作区绑定读取失败: {}", e)))?;
    if rows.len() > 1 {
        return Err(DaemonRpcError::new(
            "E_WORKSPACE_BINDING_AMBIGUOUS",
            format!(
                "任务 {} 存在 {} 条 workspace 绑定（须恰好 1 条），证据门禁可信根\
                 未知，fail-closed 拒绝（daemon 写路径仅允许单条不可变绑定，\
                 多绑定属数据异常，须先治理修复）",
                task_id,
                rows.len()
            ),
        ));
    }
    Ok(rows.into_iter().next())
}

/// F4：workspace 界线事件的合成锚 task_id（真实任务 id 均为 T- 前缀，无碰撞）。
pub(crate) fn ws_gate_anchor(workspace_id: i64) -> String {
    format!("__ws_gate__:{workspace_id}")
}

/// F4：读 workspace 门禁界线（持久事件，重启不漂移）——(event_id, 界线时刻)。
/// R2（T-1797389569363-54e74f60）：pub(crate) 跨模块复用（可见性启用，零逻辑变更）。
pub(crate) fn read_gate_boundary(
    tx: &rusqlite::Transaction<'_>,
    workspace_id: i64,
) -> Result<Option<(i64, f64)>, DaemonRpcError> {
    let row: Option<(i64, f64)> = tx
        .query_row(
            "SELECT event_id, authoritative_timestamp FROM task_events \
             WHERE task_id = ?1 AND reason_code = 'gov_gate_boundary' \
             ORDER BY event_id DESC LIMIT 1",
            params![ws_gate_anchor(workspace_id)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| DaemonRpcError::internal_error(format!("门禁界线查询失败: {}", e)))?;
    Ok(row)
}

/// F4：懒式首启——本 workspace 首次走到严格链门禁且无界线事件时，同一事务
/// 写入界线（ts=本次迁移时刻）。界线一经落账，后续所有严格迁移读取同一界线
///（不重算、不漂移）。若本次校验失败整体回滚，界线不落账。
/// R2（T-1797389569363-54e74f60）：pub(crate) 跨模块复用（可见性启用，零逻辑变更）。
pub(crate) fn record_gate_boundary_event(
    store: &TaskCollabStore,
    tx: &rusqlite::Transaction<'_>,
    workspace_id: i64,
    root_path: &str,
    owner_key: &str,
    role: &str,
    ts: f64,
) -> Result<i64, DaemonRpcError> {
    let envelope = serde_json::json!({
        "workspace_id": workspace_id,
        "workspace_root_path": root_path,
        "gate": "req15-govhandoff-r1/rev2",
        "activated_at": ts,
        "activated_by": owner_key,
        "trigger": "first_strict_chain_transition",
    });
    let seq = store.next_seq();
    tx.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          role, monotonic_seq, authoritative_timestamp) \
         VALUES (?1, '', '', 'gov_gate_boundary', ?2, ?3, ?4, ?5, ?6)",
        params![
            ws_gate_anchor(workspace_id),
            envelope.to_string(),
            owner_key,
            role,
            seq,
            ts
        ],
    )
    .map_err(|e| DaemonRpcError::internal_error(format!("门禁界线事件写入失败: {}", e)))?;
    Ok(tx.last_insert_rowid())
}

/// F1：从单条 handoff envelope 提取证据引用——优先 `evidence_versions` 数组
///（逐元素 path/sha256 必填），否则旧版单字段 `evidence_path`+`evidence_hash`；
/// 门禁激活时两者均缺失即 E_REVIEW_EVIDENCE_REQUIRED（不信任调用者声明）。
fn evidence_refs_from_envelope(
    origin: &str,
    envelope: &Value,
) -> Result<Vec<EvidenceRef>, DaemonRpcError> {
    if let Some(versions) = envelope.get("evidence_versions").and_then(Value::as_array) {
        if !versions.is_empty() {
            let mut refs = Vec::new();
            for (i, v) in versions.iter().enumerate() {
                let path = v.get("path").and_then(Value::as_str).unwrap_or("").trim();
                let sha = v.get("sha256").and_then(Value::as_str).unwrap_or("").trim();
                if path.is_empty() || sha.is_empty() {
                    return Err(DaemonRpcError::new(
                        "E_REVIEW_EVIDENCE_REQUIRED",
                        format!("evidence_versions[{i}] 缺 path 或 sha256（{origin}）"),
                    ));
                }
                refs.push(EvidenceRef {
                    origin: origin.to_string(),
                    path: path.to_string(),
                    sha256: normalize_declared_sha256(sha)?,
                });
            }
            return Ok(refs);
        }
    }
    let path = envelope
        .get("evidence_path")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let sha = envelope
        .get("evidence_hash")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if path.is_empty() || sha.is_empty() {
        return Err(DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_REQUIRED",
            format!(
                "{origin} 交接 envelope 未绑定证据（evidence_path/evidence_hash 缺失）"
            ),
        ));
    }
    Ok(vec![EvidenceRef {
        origin: origin.to_string(),
        path: path.to_string(),
        sha256: normalize_declared_sha256(sha)?,
    }])
}

/// F1：收集本轮绑定证据引用——本轮正式交接链两条 handoff envelope
///（reviewer_pass + adjudicator_accepted）的证据字段均须非空。
fn collect_round_evidence_refs(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
    refs: &ReviewChainRefs,
) -> Result<Vec<EvidenceRef>, DaemonRpcError> {
    let envelopes = load_handoff_envelopes(tx, task_id)?;
    let find = |handoff_event_id: &str| -> Result<Value, DaemonRpcError> {
        for (_id, _role, envelope) in &envelopes {
            if envelope.get("handoff_event_id").and_then(Value::as_str)
                == Some(handoff_event_id)
            {
                return Ok(envelope.clone());
            }
        }
        Err(DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_REQUIRED",
            format!(
                "任务 {} 的交接 {} 不在账，无法绑定证据",
                task_id, handoff_event_id
            ),
        ))
    };
    let vp_env = find(&refs.reviewer_pass_handoff_event_id)?;
    let acc_env = find(&refs.adjudicator_accepted_handoff_event_id)?;
    let mut out = evidence_refs_from_envelope("reviewer_pass", &vp_env)?;
    out.extend(evidence_refs_from_envelope("adjudicator_accepted", &acc_env)?);
    Ok(out)
}

/// F1 读约定（hook-contract §3）前置部分：词法校验 → 可信根 canonicalize →
/// 解析 + 前缀逃逸检查 → 读全部字节。禁止任意路径读取：仅可信根下的相对路径
/// 可读，调用者声明不构成读取依据。哈希比对由调用方分相执行。
/// R2（T-1797389569363-54e74f60）：pub(crate) 跨模块复用（可见性启用，零逻辑变更）。
pub(crate) fn read_evidence_bytes(
    root: &std::path::Path,
    r: &EvidenceRef,
) -> Result<Vec<u8>, DaemonRpcError> {
    // 1) 词法校验：非空、无反斜杠、非绝对、components 无 ParentDir/RootDir/Prefix
    if r.path.is_empty() || r.path.contains('\\') {
        return Err(evidence_path_invalid(r));
    }
    let rel = std::path::Path::new(&r.path);
    if rel.is_absolute() {
        return Err(evidence_path_invalid(r));
    }
    for comp in rel.components() {
        match comp {
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => return Err(evidence_path_invalid(r)),
            std::path::Component::Normal(_) | std::path::Component::CurDir => {}
        }
    }
    // 2) 可信根自身必须可解析
    let root_canon = std::fs::canonicalize(root).map_err(|_| {
        DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_PATH_INVALID",
            format!("可信根不可解析: {}", root.display()),
        )
    })?;
    // 3) 解析 + 逃逸检查（符号链接/重解析点指向根外即拒）
    let resolved = root.join(&r.path);
    let resolved_canon = std::fs::canonicalize(&resolved).map_err(|_| {
        DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_MISSING",
            format!("证据原件不存在或不可读: {}", r.path),
        )
    })?;
    if !resolved_canon.starts_with(&root_canon) {
        return Err(evidence_path_invalid(r));
    }
    // 4) 读全部字节
    std::fs::read(&resolved_canon).map_err(|_| {
        DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_MISSING",
            format!("证据原件不可读: {}", r.path),
        )
    })
}

/// F1 Gate 相单条校验（读约定 §3 完整流程）：读取 + 声明哈希比对，
/// 返回实际字节哈希（Gate 相记录用）。
/// R2（T-1797389569363-54e74f60）：pub(crate) 跨模块复用（可见性启用，零逻辑变更）。
pub(crate) fn verify_evidence_ref(root: &std::path::Path, r: &EvidenceRef) -> Result<String, DaemonRpcError> {
    let bytes = read_evidence_bytes(root, r)?;
    let actual = sha256_hex(&bytes);
    if actual != r.sha256 {
        return Err(DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_HASH_MISMATCH",
            format!(
                "证据 {} 声明哈希与实际字节不符（声明 {} 实际 {}）",
                r.path, r.sha256, actual
            ),
        ));
    }
    Ok(actual)
}

/// F1 Gate 相（任何写入前）：按读约定复核全部证据引用，记录逐条实际哈希。
pub(crate) fn gate_round_evidence(
    root: &std::path::Path,
    refs: &[EvidenceRef],
) -> Result<Vec<String>, DaemonRpcError> {
    let mut hashes = Vec::with_capacity(refs.len());
    for r in refs {
        hashes.push(verify_evidence_ref(root, r)?);
    }
    Ok(hashes)
}

/// F1 Commit 相（tx.commit() 前最后一步）：重新读取同一批路径并复算哈希，
/// 与 Gate 相记录比对——任一不符即 E_REVIEW_EVIDENCE_CHANGED（事务整体回滚，
/// 无部分推进）。刻意不做声明比对：Commit 相的语义是「与验证时刻的字节一致」
///（TOCTOU 截止线），字节被替换时无论声明如何都必须以 CHANGED 拒绝。
pub(crate) fn verify_evidence_unchanged(
    root: &std::path::Path,
    refs: &[EvidenceRef],
    gate_hashes: &[String],
) -> Result<(), DaemonRpcError> {
    if refs.len() != gate_hashes.len() {
        return Err(DaemonRpcError::internal_error("证据复核基准长度不一致"));
    }
    for (r, gate) in refs.iter().zip(gate_hashes) {
        let bytes = read_evidence_bytes(root, r)?;
        let current = sha256_hex(&bytes);
        if &current != gate {
            return Err(DaemonRpcError::new(
                "E_REVIEW_EVIDENCE_CHANGED",
                format!(
                    "证据 {} 在验证到提交期间被替换（TOCTOU），事务整体回滚",
                    r.path
                ),
            ));
        }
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

/// F4：豁免凭据原子落账——审批依据/actor/轮次/缺项/理由/界线引用一次性写入
/// task_events（reason_code='gov_handoff_exemption'），供审计回放。
fn record_gov_handoff_exemption_event(
    store: &TaskCollabStore,
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
    from_status: &str,
    target_status: &str,
    exemption: &GovHandoffExemption,
    owner_key: &str,
    role: &str,
    ts: f64,
) -> Result<(), DaemonRpcError> {
    let envelope = serde_json::json!({
        "mode": "gov_handoff_exemption",
        "approval_basis": exemption.approval_basis,
        "actor": owner_key,
        "round": exemption.round,
        "missing": exemption.missing,
        "reason": exemption.reason,
        "gate_boundary_event_id": exemption.gate_boundary_event_id,
    });
    let seq = store.next_seq();
    tx.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          role, monotonic_seq, authoritative_timestamp) \
         VALUES (?1, ?2, ?3, 'gov_handoff_exemption', ?4, ?5, ?6, ?7, ?8)",
        params![
            task_id,
            from_status,
            target_status,
            envelope.to_string(),
            owner_key,
            role,
            seq,
            ts
        ],
    )
    .map_err(|e| {
        DaemonRpcError::internal_error(format!("gov_handoff_exemption 事件写入失败: {}", e))
    })?;
    Ok(())
}

/// F1（AC-R1-5）：handler 挂点——Chain 凭据迁移的 Gate 相准备。
///
/// 1. 解析唯一 workspace 可信根（无绑定 → 门禁不激活，legacy 零变化）；
/// 2. 读界线；无界线 → 懒式首启（本次迁移即界线，同事务写入）；
/// 3. verdict 提交时刻早于界线 → grace（不验证据，basis 不写 evidence）；
/// 4. post-boundary → 收集本轮绑定证据引用并执行 Gate 相校验（任何写入前）。
fn prepare_round_evidence_gate(
    store: &TaskCollabStore,
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
    credential: &Option<ReviewCredential>,
    owner_key: &str,
    role: &str,
    ts: f64,
) -> Result<EvidenceGateContext, DaemonRpcError> {
    let refs = match credential {
        Some(ReviewCredential::Chain(r)) => r.clone(),
        _ => return Ok(EvidenceGateContext::default()),
    };
    let Some((workspace_id, root_path)) = resolve_task_workspace(tx, task_id)? else {
        return Ok(EvidenceGateContext::default());
    };
    let (boundary_event_id, boundary_ts) = match read_gate_boundary(tx, workspace_id)? {
        Some(b) => b,
        None => {
            let id = record_gate_boundary_event(
                store, tx, workspace_id, &root_path, owner_key, role, ts,
            )?;
            (id, ts)
        }
    };
    if refs.verdict_submitted_at < boundary_ts {
        // 界线前 review：grace——历史轮次零行为变化（证据校验不激活）
        return Ok(EvidenceGateContext {
            root: None,
            refs: Vec::new(),
            gate_hashes: Vec::new(),
            gate_boundary_event_id: Some(boundary_event_id),
            verified: false,
        });
    }
    let evidence_refs = collect_round_evidence_refs(tx, task_id, &refs)?;
    let root = std::path::PathBuf::from(&root_path);
    let gate_hashes = gate_round_evidence(&root, &evidence_refs)?;
    Ok(EvidenceGateContext {
        root: Some(root),
        refs: evidence_refs,
        gate_hashes,
        gate_boundary_event_id: Some(boundary_event_id),
        verified: true,
    })
}

/// F1：applied→closed 恢复 close 的证据复核（Gate 相）——读 apply 留存的
/// basis：mode != verdict_chain（waiver/exemption）无绑定证据可复核；未声明
/// evidence_verified=true（grace/存量）同样放行；声明了但缺 evidence 数组即
/// 依据不足暂停；声明且在账 → 按声明逐条复核（哈希不符即拒）。
/// 返回 Some((root, refs, gate_hashes)) 供 tx.commit() 前 Commit 相复核。
fn recheck_round_evidence_for_close(
    tx: &rusqlite::Transaction<'_>,
    task_id: &str,
) -> Result<Option<(std::path::PathBuf, Vec<EvidenceRef>, Vec<String>)>, DaemonRpcError> {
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
    let Some(raw) = basis_raw else {
        return Ok(None);
    };
    let basis: Value = serde_json::from_str(&raw).map_err(|e| {
        DaemonRpcError::internal_error(format!("review_chain_basis 事件解析失败: {}", e))
    })?;
    if basis.get("mode").and_then(Value::as_str) != Some("verdict_chain") {
        return Ok(None);
    }
    if basis.get("evidence_verified").and_then(Value::as_bool) != Some(true) {
        return Ok(None);
    }
    let items = match basis.get("evidence").and_then(Value::as_array) {
        Some(a) if !a.is_empty() => a.clone(),
        _ => {
            return Err(DaemonRpcError::new(
                "E_REVIEW_EVIDENCE_REQUIRED",
                format!(
                    "任务 {} 的 apply 验收依据声明 evidence_verified=true 但未留存\
                     证据数组，恢复 close 暂停",
                    task_id
                ),
            ));
        }
    };
    let mut refs = Vec::new();
    for item in &items {
        let path = item
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let sha = item
            .get("sha256")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let origin = item
            .get("origin")
            .and_then(Value::as_str)
            .unwrap_or("basis");
        if path.is_empty() || sha.is_empty() {
            return Err(DaemonRpcError::new(
                "E_REVIEW_EVIDENCE_REQUIRED",
                format!("任务 {} 的 basis 证据条目缺 path/sha256", task_id),
            ));
        }
        refs.push(EvidenceRef {
            origin: origin.to_string(),
            path: path.to_string(),
            sha256: normalize_declared_sha256(sha)?,
        });
    }
    let (_ws_id, root_path) = resolve_task_workspace(tx, task_id)?.ok_or_else(|| {
        DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_PATH_INVALID",
            format!("任务 {} 无唯一 workspace 绑定，证据复核不可用", task_id),
        )
    })?;
    let root = std::path::PathBuf::from(&root_path);
    let gate_hashes = gate_round_evidence(&root, &refs)?;
    Ok(Some((root, refs, gate_hashes)))
}

impl TaskCollabStore {
    pub fn handle_task_apply(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(cached) = self.check_dedup(params) {
            return Ok(cached);
        }
        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 task_id"))?;
        let reviewer = params
            .get("reviewer")
            .and_then(|v| v.as_str())
            .unwrap_or("reviewer");
        let identity = parse_action_identity(params)?;
        let owner_key = peer.owner_key();
        let ts = task_now_ts();

        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| DaemonRpcError::internal_error(format!("开启事务失败: {}", e)))?;

        // S3: lease 受保护写门禁（强制）—— daemon 权威路径下 apply 必须持有完整
        // reviewer lease 凭证，缺失/不完整 fail-closed 返回 E_LEASE_REQUIRED。

        // 校验失败在任何写入前拒绝，不改变 task data（与 Python task_apply 对齐）。
        let (token, counter) = Self::require_lease_params(params)?;
        self.validate_lease_for_mutation(
            &tx,
            task_id,
            "reviewer",
            &token,
            counter,
            identity.as_ref(),
        )?;
        // A1 第三入口生产接线（adjudicator-independence-gap 设计 §4.2-3/§9.2）：
        // reviewer lease holder agent_id 不得有本 task 的 implementer 类历史 lease
        // （任意 status，含 released），与 contract-revise 路径同款门禁。
        if active_lease_is_ambiguous(&tx, task_id, None, "reviewer").map_err(|e| {
            DaemonRpcError::internal_error(format!("歧义租约检测失败: {e}"))
        })? {
            return Err(DaemonRpcError::new(
                ERR_LEASE_AMBIGUOUS_ACTIVE,
                ambiguous_lease_message(task_id, "reviewer"),
            ));
        }
        let (holder_sql, holder_params) = role_in_match("reviewer");
        let mut holder_args: Vec<&dyn rusqlite::ToSql> = vec![&task_id];
        for v in &holder_params {
            holder_args.push(v);
        }
        let reviewer_holder_agent_id: String = tx
            .query_row(
                &format!(
                    "SELECT agent_id FROM task_leases \
                     WHERE task_id = ?1 AND {holder_sql} AND status = 'active' \
                     ORDER BY id ASC LIMIT 1"
                ),
                rusqlite::params_from_iter(holder_args),
                |r| r.get(0),
            )
            .map_err(|_| {
                DaemonRpcError::new(
                    "E_LEASE_NOT_FOUND",
                    format!("task={task_id} 无 active reviewer lease，task.apply 必须先独立 review"),
                )
            })?;
        self.validate_reviewer_holder_cross_role_independence(&tx, task_id, &reviewer_holder_agent_id)?;

        let current_status: String = tx
            .query_row(
                "SELECT status FROM tasks WHERE id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .map_err(|_| {
                DaemonRpcError::new("task_not_found", format!("任务不存在: {}", task_id))
            })?;

        // 观察#1 修复：daemon 权威 apply 必须回填 applied_at 列，与 Python
        // db_tasks.task_apply（line 1990）及 CLI apply_task（cli/task.rs:1157）对齐，
        // 否则 auto/enterprise 模式下 applied_at 恒为 NULL，破坏审计轨迹与级联语义。
        // S4: verdict ledger 门禁（T-1790563271814-14566fa4）——review 态 apply 必须
        // 有 pass verdict 入账或显式豁免；豁免先落账再跳变（任何写入前已 fail-closed）。
        // R1（AC-R1-1/2/4/5）：有效 PASS 须同时具备完整 reviewer_pass →
        // adjudicator_accepted 正式交接链（verdict_waiver 不代替交接）；链凭据
        // 同事务固化为 review_chain_basis 事件（AC-R1-3 可恢复验收依据）。
        let credential =
            require_verdict_or_waiver(&tx, task_id, &current_status, params, ts)?;
        // R2 整改 F1（AC-R1-5）：受控证据门禁 Gate 相 + workspace 界线解析/
        // 懒式首启——在任何写入前执行（首启界线亦在 Gate 相之后才落账）。
        let actor_role = identity.as_ref().map(|id| id.role.as_str()).unwrap_or("");
        let evidence_ctx = prepare_round_evidence_gate(
            self,
            &tx,
            task_id,
            &credential,
            &owner_key,
            actor_role,
            ts,
        )?;
        match &credential {
            Some(ReviewCredential::Chain(refs)) => {
                let evidence_json: Vec<Value> = evidence_ctx
                    .refs
                    .iter()
                    .map(|r| {
                        serde_json::json!({
                            "origin": r.origin,
                            "path": r.path,
                            "sha256": r.sha256,
                        })
                    })
                    .collect();
                record_review_chain_basis_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "applied",
                    &serde_json::json!({
                        "mode": "verdict_chain",
                        "verdict_id": refs.verdict_id.clone(),
                        "reviewer_pass_handoff_event_id": refs.reviewer_pass_handoff_event_id.clone(),
                        "reviewer_pass_request_id": refs.reviewer_pass_request_id.clone(),
                        "adjudicator_accepted_handoff_event_id": refs.adjudicator_accepted_handoff_event_id.clone(),
                        "adjudicator_accepted_request_id": refs.adjudicator_accepted_request_id.clone(),
                        "evidence": evidence_json,
                        "gate_boundary_event_id": evidence_ctx.gate_boundary_event_id,
                        "evidence_verified": evidence_ctx.verified,
                    }),
                    &owner_key,
                    actor_role,
                    ts,
                )?;
            }
            Some(ReviewCredential::Exemption(exemption)) => {
                // F4：豁免凭据原子落账（审批依据/actor/轮次/缺项/理由/界线引用）
                record_gov_handoff_exemption_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "applied",
                    exemption,
                    &owner_key,
                    actor_role,
                    ts,
                )?;
                // R2 整改 N1：豁免 apply 同事务留存可恢复验收依据——否则
                // applied→closed 的锚定重放只认链凭据，豁免任务在 close 复现
                // 「缺历史交接」错误必拒（状态机死锁，豁免收敛目的落空）。
                record_review_chain_basis_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "applied",
                    &serde_json::json!({
                        "mode": "gov_handoff_exemption",
                        "round": exemption.round,
                        "missing": exemption.missing,
                        "approval_basis": exemption.approval_basis,
                        "gate_boundary_event_id": exemption.gate_boundary_event_id,
                    }),
                    &owner_key,
                    actor_role,
                    ts,
                )?;
            }
            Some(ReviewCredential::Waiver(reason)) => {
                record_verdict_waiver_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "applied",
                    reason,
                    &owner_key,
                    actor_role,
                    ts,
                )?;
                // R2 整改 N1：waiver apply 同事务留存可恢复验收依据（与豁免
                // 同理——非链凭据必须可在 applied→closed 复核对应事件在账）。
                record_review_chain_basis_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "applied",
                    &serde_json::json!({
                        "mode": "verdict_waiver",
                        "waiver_reason": reason,
                    }),
                    &owner_key,
                    actor_role,
                    ts,
                )?;
            }
            None => {}
        }
        tx.execute(
            "UPDATE tasks SET status = 'applied', applied_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![ts, task_id],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("task_apply 失败: {}", e)))?;

        let seq = self.next_seq();
        tx.execute(
            "INSERT INTO task_events
             (task_id, from_status, to_status, reason_code, reason, actor_identity, role, monotonic_seq, authoritative_timestamp)
             VALUES (?1, ?2, 'applied', 'applied', 'task applied', ?3, ?4, ?5, ?6)",
            params![task_id, current_status, owner_key,
                    identity.as_ref().map(|id| id.role.as_str()).unwrap_or(""), seq, ts],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("task_event append 失败: {}", e)))?;

        if let Some(ref id) = identity {
            record_action_identity(&tx, task_id, id, "state_transition", seq, ts)?;
        }

        // R2 整改 F1（AC-R1-5）：Commit 相（tx.commit() 前最后一步）——重新
        // 读取同一批证据路径并复算哈希，与 Gate 相不符即 E_REVIEW_EVIDENCE_CHANGED，
        // 事务整体回滚（TOCTOU：验证到提交期间替换也拒绝）。
        if evidence_ctx.verified {
            let root = evidence_ctx
                .root
                .as_deref()
                .expect("verified=true 时可信根必已解析");
            verify_evidence_unchanged(root, &evidence_ctx.refs, &evidence_ctx.gate_hashes)?;
        }

        tx.commit().map_err(|e| {
            DaemonRpcError::internal_error(format!("提交 task_apply 事务失败: {}", e))
        })?;

        let mut res = Map::new();
        res.insert("task_id".to_string(), Value::String(task_id.to_string()));
        res.insert("status".to_string(), Value::String("applied".to_string()));
        res.insert(
            "applied_at".to_string(),
            Value::Number(serde_json::Number::from_f64(ts).unwrap()),
        );
        res.insert("reviewer".to_string(), Value::String(reviewer.to_string()));
        if matches!(credential, Some(ReviewCredential::Waiver(_))) {
            res.insert("verdict_waived".to_string(), Value::Bool(true));
        }
        if matches!(credential, Some(ReviewCredential::Exemption(_))) {
            res.insert("gov_handoff_exemption".to_string(), Value::Bool(true));
        }
        let val = Value::Object(res);
        self.save_dedup(params, &val);
        Ok(val)
    }

    pub fn handle_task_close(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(cached) = self.check_dedup(params) {
            return Ok(cached);
        }
        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 task_id"))?;
        let reviewer = params
            .get("reviewer")
            .and_then(|v| v.as_str())
            .unwrap_or("reviewer");
        let identity = parse_action_identity(params)?;
        let owner_key = peer.owner_key();
        let ts = task_now_ts();

        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| DaemonRpcError::internal_error(format!("开启事务失败: {}", e)))?;

        // S3: lease 受保护写门禁（强制）—— daemon 权威路径下 close 必须持有完整
        // reviewer lease 凭证，缺失/不完整 fail-closed 返回 E_LEASE_REQUIRED。
        // 校验失败在任何写入前拒绝，不改变 task data（与 Python task_close 对齐）。
        let (token, counter) = Self::require_lease_params(params)?;
        self.validate_lease_for_mutation(
            &tx,
            task_id,
            "reviewer",
            &token,
            counter,
            identity.as_ref(),
        )?;
        // A1 第三入口生产接线（adjudicator-independence-gap 设计 §4.2-3/§9.2）：
        // reviewer lease holder agent_id 不得有本 task 的 implementer 类历史 lease
        // （任意 status，含 released），与 contract-revise 路径同款门禁。
        if active_lease_is_ambiguous(&tx, task_id, None, "reviewer").map_err(|e| {
            DaemonRpcError::internal_error(format!("歧义租约检测失败: {e}"))
        })? {
            return Err(DaemonRpcError::new(
                ERR_LEASE_AMBIGUOUS_ACTIVE,
                ambiguous_lease_message(task_id, "reviewer"),
            ));
        }
        let (close_holder_sql, close_holder_params) = role_in_match("reviewer");
        let mut close_holder_args: Vec<&dyn rusqlite::ToSql> = vec![&task_id];
        for v in &close_holder_params {
            close_holder_args.push(v);
        }
        let close_holder_agent_id: String = tx
            .query_row(
                &format!(
                    "SELECT agent_id FROM task_leases \
                     WHERE task_id = ?1 AND {close_holder_sql} AND status = 'active' \
                     ORDER BY id ASC LIMIT 1"
                ),
                rusqlite::params_from_iter(close_holder_args),
                |r| r.get(0),
            )
            .map_err(|_| {
                DaemonRpcError::new(
                    "E_LEASE_NOT_FOUND",
                    format!("task={task_id} 无 active reviewer lease，task.close 必须先独立 review"),
                )
            })?;
        self.validate_reviewer_holder_cross_role_independence(&tx, task_id, &close_holder_agent_id)?;

        let current_status: String = tx
            .query_row(
                "SELECT status FROM tasks WHERE id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .map_err(|_| {
                DaemonRpcError::new("task_not_found", format!("任务不存在: {}", task_id))
            })?;

        // S1: 子任务状态门禁 —— 存在任何非 closed 子任务时禁止关闭父任务。
        // 所有子任务均已 closed 时父任务才允许关闭（子任务完成步骤即证据）。
        let child_total: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE parent_id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if child_total > 0 {
            let open_children: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM tasks WHERE parent_id = ?1 AND status != 'closed'",
                    params![task_id],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if open_children > 0 {
                return Err(DaemonRpcError::new(
                    "E_CHILD_TASKS_NOT_CLOSED",
                    format!(
                        "任务 {} 存在 {} 个未关闭子任务，禁止关闭",
                        task_id, open_children
                    ),
                ));
            }
        } else {
            // S2: 叶子任务步骤门禁 —— 必须有步骤且全部 done/skipped 才能关闭。
            // failed 步骤判定与 next_action 对齐（§3.4）：已由 `step_resolved`
            // resolution event 覆盖的 failed step 视为已解决，不计入未完成；
            // 仅 unresolved failed + pending/blocked 阻塞关闭。
            // REQ-GOV-STEPLESS-CLOSE（第五入口收敛）：stepless（task_steps 为空）
            // 任务放行 task-level close —— close 无 step_id 入参，放行条件由事务
            // 内 COUNT(*) 权威判定；task_steps 非空任务维持既有门禁零变化。
            let step_count: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1",
                    params![task_id],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if step_count > 0 {
                let not_done: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1 AND status IN ('pending', 'blocked')",
                        params![task_id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                let unresolved_failed =
                    crate::daemon::task_loop::next_action::unresolved_failed_step_ids(&tx, task_id)?
                        .len() as i64;
                let total_not_done = not_done + unresolved_failed;
                if total_not_done > 0 {
                    return Err(DaemonRpcError::new(
                        "E_STEPS_NOT_DONE",
                        format!(
                            "任务 {} 存在 {} 个未完成步骤，禁止关闭",
                            task_id, total_not_done
                        ),
                    ));
                }
            }
        }

        // R1（AC-R1-3）：applied→closed 复核 apply 留存的同一链验收依据——
        // 「applied_pending_close 只续 close 并复核同一链」；存量 applied
        // 依据不足暂停（OBS-001 型 fail-closed，不扩大历史入口权限）。
        // R2 整改 F1：链复核通过后执行受控证据 Gate 相（按 basis 留存引用），
        // Commit 相在 tx.commit() 前（close_evidence）。
        let mut close_evidence: Option<(std::path::PathBuf, Vec<EvidenceRef>, Vec<String>)> =
            None;
        if current_status == "applied" {
            require_applied_chain_recheck(self, &tx, task_id)?;
            close_evidence = recheck_round_evidence_for_close(&tx, task_id)?;
        }

        // S4: verdict ledger 门禁（T-1790563271814-14566fa4）——review 态直接 close
        // （绕过 apply）必须有 pass verdict 入账或显式豁免；豁免先落账再跳变。
        // 刻意排在 S1/S2 之后：结构门禁（子任务/步骤）先行，verdict 凭据最后把关。
        // R1（AC-R1-3/4/5）：review→closed 直达路径与 apply 复用同一门禁（有效
        // PASS 须完整 reviewer_pass → adjudicator_accepted 正式交接链，豁免不代替
        // 交接），凭据同事务固化为 review_chain_basis 事件；applied→closed 的链
        // 复核见上方 require_applied_chain_recheck。
        let credential =
            require_verdict_or_waiver(&tx, task_id, &current_status, params, ts)?;
        // R2 整改 F1：证据门禁 Gate 相 + 界线解析/懒式首启（review→closed 直达）
        let close_actor_role = identity.as_ref().map(|id| id.role.as_str()).unwrap_or("");
        let evidence_ctx = prepare_round_evidence_gate(
            self,
            &tx,
            task_id,
            &credential,
            &owner_key,
            close_actor_role,
            ts,
        )?;
        match &credential {
            Some(ReviewCredential::Chain(refs)) => {
                let evidence_json: Vec<Value> = evidence_ctx
                    .refs
                    .iter()
                    .map(|r| {
                        serde_json::json!({
                            "origin": r.origin,
                            "path": r.path,
                            "sha256": r.sha256,
                        })
                    })
                    .collect();
                record_review_chain_basis_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "closed",
                    &serde_json::json!({
                        "mode": "verdict_chain",
                        "verdict_id": refs.verdict_id.clone(),
                        "reviewer_pass_handoff_event_id": refs.reviewer_pass_handoff_event_id.clone(),
                        "reviewer_pass_request_id": refs.reviewer_pass_request_id.clone(),
                        "adjudicator_accepted_handoff_event_id": refs.adjudicator_accepted_handoff_event_id.clone(),
                        "adjudicator_accepted_request_id": refs.adjudicator_accepted_request_id.clone(),
                        "evidence": evidence_json,
                        "gate_boundary_event_id": evidence_ctx.gate_boundary_event_id,
                        "evidence_verified": evidence_ctx.verified,
                    }),
                    &owner_key,
                    close_actor_role,
                    ts,
                )?;
            }
            Some(ReviewCredential::Exemption(exemption)) => {
                record_gov_handoff_exemption_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "closed",
                    exemption,
                    &owner_key,
                    close_actor_role,
                    ts,
                )?;
                // R2 整改 N1：review→closed 直达同样留存可恢复验收依据
                //（与 apply 路径同语义，basis to_status='closed'）。
                record_review_chain_basis_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "closed",
                    &serde_json::json!({
                        "mode": "gov_handoff_exemption",
                        "round": exemption.round,
                        "missing": exemption.missing,
                        "approval_basis": exemption.approval_basis,
                        "gate_boundary_event_id": exemption.gate_boundary_event_id,
                    }),
                    &owner_key,
                    close_actor_role,
                    ts,
                )?;
            }
            Some(ReviewCredential::Waiver(reason)) => {
                record_verdict_waiver_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "closed",
                    reason,
                    &owner_key,
                    close_actor_role,
                    ts,
                )?;
                // R2 整改 N1：review→closed 直达同样留存可恢复验收依据。
                record_review_chain_basis_event(
                    self,
                    &tx,
                    task_id,
                    &current_status,
                    "closed",
                    &serde_json::json!({
                        "mode": "verdict_waiver",
                        "waiver_reason": reason,
                    }),
                    &owner_key,
                    close_actor_role,
                    ts,
                )?;
            }
            None => {}
        }

        // S5: closed_at 写入真实非零时间戳
        tx.execute(
            "UPDATE tasks SET status = 'closed', closed_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![ts, task_id],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("task_close 失败: {}", e)))?;

        let seq = self.next_seq();
        tx.execute(
            "INSERT INTO task_events
             (task_id, from_status, to_status, reason_code, reason, actor_identity, role, monotonic_seq, authoritative_timestamp)
             VALUES (?1, ?2, 'closed', 'closed', 'task closed', ?3, ?4, ?5, ?6)",
            params![task_id, current_status, owner_key,
                    identity.as_ref().map(|id| id.role.as_str()).unwrap_or(""), seq, ts],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("task_event append 失败: {}", e)))?;

        // S6: close 终局 assignment 收口（T-1793614942434-83a49fb4）——closed
        // 卡不得残留任何 queued/claimed assignment。事件投影与物理表在同一
        // 事务内收敛；历史 assignment 事件保持不可变。
        let close_session = identity
            .as_ref()
            .map(|id| id.session_id.clone())
            .unwrap_or_default();
        let completed_assignments = assignment_queue::finalize_task_assignments(
            &tx,
            task_id,
            &owner_key,
            &close_session,
            self.next_seq(),
            ts,
        )?;

        if let Some(ref id) = identity {
            record_action_identity(&tx, task_id, id, "state_transition", seq, ts)?;
        }

        // R2 整改 F1（AC-R1-5）：Commit 相——恢复 close（basis 留存引用）与
        // review→closed 直达（本轮绑定）两路证据均在提交前最后复核一次，
        // 验证到提交期间被替换即 E_REVIEW_EVIDENCE_CHANGED，事务整体回滚。
        if let Some((root, refs, hashes)) = &close_evidence {
            verify_evidence_unchanged(root, refs, hashes)?;
        }
        if evidence_ctx.verified {
            let root = evidence_ctx
                .root
                .as_deref()
                .expect("verified=true 时可信根必已解析");
            verify_evidence_unchanged(root, &evidence_ctx.refs, &evidence_ctx.gate_hashes)?;
        }

        tx.commit().map_err(|e| {
            DaemonRpcError::internal_error(format!("提交 task_close 事务失败: {}", e))
        })?;

        let mut res = Map::new();
        res.insert("task_id".to_string(), Value::String(task_id.to_string()));
        res.insert("status".to_string(), Value::String("closed".to_string()));
        res.insert(
            "closed_at".to_string(),
            Value::Number(serde_json::Number::from_f64(ts).unwrap()),
        );
        res.insert("reviewer".to_string(), Value::String(reviewer.to_string()));
        res.insert(
            "completed_assignments".to_string(),
            Value::Array(
                completed_assignments
                    .into_iter()
                    .map(Value::String)
                    .collect(),
            ),
        );
        if matches!(credential, Some(ReviewCredential::Waiver(_))) {
            res.insert("verdict_waived".to_string(), Value::Bool(true));
        }
        if matches!(credential, Some(ReviewCredential::Exemption(_))) {
            res.insert("gov_handoff_exemption".to_string(), Value::Bool(true));
        }
        let val = Value::Object(res);
        self.save_dedup(params, &val);
        Ok(val)
    }

    /// `task.cascade_close` —— 聚合节点级联收尾（树干=纯聚合投影，审计点只在叶子）。
    ///
    /// 架构语义（2026-08-29 用户定调）：功能都在叶子/枝条上，树干不应有独立审计点；
    /// 子树全 closed 即树干 closed。`handle_task_close` 对聚合节点（有子任务）本就不做
    /// verdict 校验（S1 只查子任务全 closed + reviewer lease）——树干卡 review 的根因是
    /// 派工层把聚合节点当普通任务路由到独立生命周期（缺 identity_policy 即 BLOCKED）。
    ///
    /// 本 RPC 由 coordinator（系统收尾者）调用，对 task_id 向上递归：
    /// 1. 直接子任务全 closed（递归到根）→ 该节点可聚合收尾；
    /// 2. 节点 contract 缺 identity_policy → 自动追加 revision 补 `legacy_identity_v1`
    ///    （复用 `append_task_contract_revision`，不再依赖手工 contract_revise 四步）；
    /// 3. 写 closed（系统权威，reason_code=cascade_closed，actor=coordinator）；
    /// 4. 递归向上直到根或遇到未收尾节点。
    ///
    /// **被替代卡豁免（GOV-FIX-03）**：叶子节点若存在 supersede 关系（即已被后继卡
    /// 收编），其 `pending`/`failed` 步骤已被后继卡 scope 承接、属作废遗留，不再阻塞
    /// 收尾；此时 `reason` 记为 `superseded by <superseding_task_id>（leaf steps waived）`。
    /// 动因：`task.supersede` 按设计只写关系不改 status（见 `task_supersede.rs`），
    /// 而缺合同的裸卡又无法走 close S2 / `task.step.resolve`（后者只吃 `failed` 步），
    /// 若不豁免则被替代裸卡永久 open 且无任何 daemon 写路径可收尾。
    ///
    /// 幂等：已 closed 节点跳过；返回实际收尾的节点清单。
    ///
    /// **拒绝语义（GOV-FIX-06）**：门禁不满足时不再静默返回空 `closed`，响应携带
    /// `target_closed`（目标卡本次是否已收尾，含幂等重提）与 `blocked`（首个未满足
    /// 条件的节点：`children_not_closed` 带未闭子卡数 / `leaf_steps_pending` 带未完成
    /// 步数），供 CLI 与脚本以 RC=2 显式拒绝，杜绝“✓ Task closed 但 status 未变”的
    /// 假成功。
    pub fn handle_task_cascade_close(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(cached) = self.check_dedup(params) {
            return Ok(cached);
        }
        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 task_id"))?;
        let identity = parse_action_identity(params)?;
        let owner_key = peer.owner_key();
        let ts = task_now_ts();
        let workspace_id = optional_workspace_id_param(params).unwrap_or(0);

        // 收集祖先链（含自身）：task_id → parent → ... → root
        let mut chain: Vec<String> = Vec::new();
        {
            let conn = self.conn.lock().unwrap();
            let mut cur = task_id.to_string();
            loop {
                chain.push(cur.clone());
                let parent: Option<String> = conn
                    .query_row(
                        "SELECT parent_id FROM tasks WHERE id = ?1",
                        params![cur],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| {
                        DaemonRpcError::internal_error(format!("查询父任务失败: {e}"))
                    })?;
                match parent {
                    Some(p) if !p.is_empty() && p != cur => cur = p,
                    _ => break,
                }
            }
        }

        // 自底向上逐节点聚合判定 + 收尾（chain=[task,parent,...,root] 原序：
        // 从调用方 task_id 开始，先关自身（叶子：步骤 done；聚合：子全 closed），
        // 再逐级向上。切勿 rev()——否则先处理 root 会在自身未满足条件时 break。）
        let mut closed: Vec<String> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        // GOV-FIX-06：门禁拒绝语义。break 时记录首个未满足条件的节点，
        // 让 CLI/脚本可程序化判定“请求成功但目标卡未被收尾”（此前返回
        // closed=[] 却仍是 ok，CLI 打印 ✓ Task closed 且 RC=0 —— 假成功缺陷）。
        let mut blocked: Option<Value> = None;
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| DaemonRpcError::internal_error(format!("开启级联事务失败: {e}")))?;

        for node in chain.iter() {
            // 已 closed → 跳过（幂等）
            let node_status: String = tx
                .query_row("SELECT status FROM tasks WHERE id = ?1", params![node], |r| {
                    r.get(0)
                })
                .map_err(|_| DaemonRpcError::new("task_not_found", format!("任务不存在: {node}")))?;
            if node_status == "closed" {
                skipped.push(node.clone());
                continue;
            }

            // 被替代卡（supersede 收编）判定：存在出边即视为已由后继卡承接 scope。
            let superseded_by: Option<String> = tx
                .query_row(
                    "SELECT superseding_task_id FROM task_supersede_relations \
                     WHERE superseded_task_id = ?1 \
                     ORDER BY authoritative_timestamp DESC LIMIT 1",
                    params![node],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("查询 supersede 关系失败: {e}"))
                })?;

            // S1: 直接子任务全 closed（聚合判定核心）
            let child_total: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM tasks WHERE parent_id = ?1",
                    params![node],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if child_total > 0 {
                let open_children: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM tasks WHERE parent_id = ?1 AND status != 'closed'",
                        params![node],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                if open_children > 0 {
                    // 子树未全 closed → 停止级联（不跳过，直接 break 保留现场）
                    blocked = Some(serde_json::json!({
                        "task_id": node,
                        "reason": "children_not_closed",
                        "open_children": open_children,
                    }));
                    break;
                }
            } else {
                // 叶子节点：步骤必须全 done（复用 close S2 语义）。
                // 被替代卡豁免：步骤已由后继卡 scope 承接，属作废遗留，不阻塞收尾。
                let step_count: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1",
                        params![node],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                if step_count > 0 && superseded_by.is_none() {
                    let not_done: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM task_steps WHERE task_id = ?1 AND status IN ('pending', 'blocked')",
                            params![node],
                            |r| r.get(0),
                        )
                        .unwrap_or(0);
                    let unresolved_failed =
                        crate::daemon::task_loop::next_action::unresolved_failed_step_ids(&tx, node)?
                            .len() as i64;
                    if not_done + unresolved_failed > 0 {
                        blocked = Some(serde_json::json!({
                            "task_id": node,
                            "reason": "leaf_steps_pending",
                            "not_done_steps": not_done,
                            "unresolved_failed_steps": unresolved_failed,
                        }));
                        break;
                    }
                }
            }

            // 自动补 contract：缺 identity_policy → 追加 revision（legacy 默认）
            let has_policy: bool = tx
                .query_row(
                    "SELECT 1 FROM task_contract_revisions WHERE task_id = ?1 \
                     AND envelope_payload LIKE '%identity_policy%' ORDER BY revision DESC LIMIT 1",
                    params![node],
                    |_| Ok(()),
                )
                .optional()
                .map_err(|e| DaemonRpcError::internal_error(format!("查询 contract 失败: {e}")))?
                .is_some();
            if !has_policy {
                // 读最新 revision 构造 rev+1
                let current: Option<(i64, String, String)> = tx
                    .query_row(
                        "SELECT revision, contract_hash, envelope_payload \
                         FROM task_contract_revisions WHERE task_id = ?1 ORDER BY revision DESC LIMIT 1",
                        params![node],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()
                    .map_err(|e| {
                        DaemonRpcError::internal_error(format!("读取 contract 失败: {e}"))
                    })?;
                if let Some((cur_rev, cur_hash, payload)) = current {
                    let mut env: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
                    if let Some(obj) = env.as_object_mut() {
                        obj.insert("revision".into(), Value::Number(serde_json::Number::from(cur_rev + 1)));
                        obj.insert("supersedes_revision".into(), Value::Number(serde_json::Number::from(cur_rev)));
                        obj.insert("supersedes_contract_hash".into(), Value::String(cur_hash.clone()));
                        obj.insert("identity_policy".into(), Value::String("legacy_identity_v1".into()));
                        obj.insert(
                            "source_provenance".into(),
                            Value::String(
                                "task.cascade_close 自动补齐 identity_policy（聚合节点收尾，树干=纯聚合投影）"
                                    .to_string(),
                            ),
                        );
                        obj.remove("contract_hash");
                        obj.remove("created_at");
                        obj.remove("created_by");
                        // task.create 生成的 envelope 可能不含 objective（历史任务尤其如此）；
                        // append_task_contract_revision 强校验 objective 非空字符串，
                        // 缺失时补兜底文案，保证 autofill 构造出的 envelope 合法。
                        let objective_ok = obj
                            .get("objective")
                            .and_then(|v| v.as_str())
                            .map(|s| !s.is_empty())
                            .unwrap_or(false);
                        if !objective_ok {
                            obj.insert(
                                "objective".into(),
                                Value::String(
                                    "cascade_close 聚合收尾（子树全 closed，自动补齐 contract）"
                                        .to_string(),
                                ),
                            );
                        }
                        // append_task_contract_revision 强校验：profile 合法枚举 +
                        // 六类数组字段必须为非空 JSON array（空数组同样拒绝）。
                        let profile_ok = obj
                            .get("profile")
                            .and_then(|v| v.as_str())
                            .map(|s| {
                                matches!(
                                    s.trim(),
                                    "research" | "design" | "code_change" | "high_risk" | "review"
                                )
                            })
                            .unwrap_or(false);
                        if !profile_ok {
                            obj.insert("profile".into(), Value::String("review".into()));
                        }
                        for key in [
                            "interfaces",
                            "allowed_edit_scope",
                            "acceptance_clauses",
                            "risks",
                            "rollback",
                            "dependencies",
                        ] {
                            let array_ok = obj
                                .get(key)
                                .and_then(Value::as_array)
                                .map(|a| {
                                    !a.is_empty()
                                        && a.iter().all(|v| {
                                            v.as_str()
                                                .map(str::trim)
                                                .filter(|s| !s.is_empty())
                                                .is_some()
                                        })
                                })
                                .unwrap_or(false);
                            if !array_ok {
                                obj.insert(
                                    key.into(),
                                    Value::Array(vec![Value::String(
                                        "cascade_close 聚合收尾（自动补齐）".to_string(),
                                    )]),
                                );
                            }
                        }
                    }
                    crate::daemon::task_loop::task_contract_revise::append_task_contract_revision(
                        &tx,
                        &crate::daemon::task_loop::task_contract_revise::ContractReviseInput {
                            task_id: node.clone(),
                            envelope: env,
                            expected_previous_hash: cur_hash,
                            created_by: owner_key.clone(),
                        },
                        workspace_id,
                    )
                    .map_err(|e| {
                        DaemonRpcError::internal_error(format!("自动 contract revise 失败: {e}"))
                    })?;
                }
            }

            // 系统权威 close（聚合投影，无独立 verdict）
            tx.execute(
                "UPDATE tasks SET status = 'closed', closed_at = ?1, updated_at = ?1 WHERE id = ?2",
                params![ts, node],
            )
            .map_err(|e| DaemonRpcError::internal_error(format!("级联 close 失败: {e}")))?;
            let seq = self.next_seq();
            let close_reason = match superseded_by.as_deref() {
                Some(succ) => format!("superseded by {succ} (leaf steps waived)"),
                None => "subtree aggregate closed".to_string(),
            };
            tx.execute(
                "INSERT INTO task_events
                 (task_id, from_status, to_status, reason_code, reason, actor_identity, role, monotonic_seq, authoritative_timestamp)
                 VALUES (?1, ?2, 'closed', 'cascade_closed', ?3, ?4, ?5, ?6, ?7)",
                params![
                    node,
                    node_status,
                    close_reason,
                    owner_key,
                    identity.as_ref().map(|id| id.role.as_str()).unwrap_or("coordinator"),
                    seq,
                    ts
                ],
            )
            .map_err(|e| DaemonRpcError::internal_error(format!("级联事件写入失败: {e}")))?;
            // S6: 级联收尾同样终结该节点的全部 active assignment（与 task.close
            // 同语义），closed 节点不得残留可领取 assignment。
            assignment_queue::finalize_task_assignments(
                &tx,
                node,
                &owner_key,
                identity.as_ref().map(|id| id.session_id.as_str()).unwrap_or(""),
                self.next_seq(),
                ts,
            )?;
            closed.push(node.clone());
        }

        tx.commit().map_err(|e| {
            DaemonRpcError::internal_error(format!("提交级联事务失败: {e}"))
        })?;

        // GOV-FIX-06：目标卡真实收尾判定（含幂等重提：已在 skipped 亦算 closed）。
        let target_closed = closed.iter().any(|n| n == task_id) || skipped.iter().any(|n| n == task_id);
        let mut res = Map::new();
        res.insert("task_id".to_string(), Value::String(task_id.to_string()));
        res.insert(
            "closed".to_string(),
            Value::Array(closed.into_iter().map(Value::String).collect()),
        );
        res.insert(
            "skipped".to_string(),
            Value::Array(skipped.into_iter().map(Value::String).collect()),
        );
        res.insert("target_closed".to_string(), Value::Bool(target_closed));
        res.insert(
            "blocked".to_string(),
            blocked.unwrap_or(Value::Null),
        );
        let val = Value::Object(res);
        self.save_dedup(params, &val);
        Ok(val)
    }

    // ============================================
    // Lease Control Plane（Req 11.2-11.9, 14.11-14.12, 14.30）
    //
    // daemon 权威路径：全部写操作在单一 `self.conn` 互斥下执行（BEGIN IMMEDIATE 事务），
    // 时间字段一律使用 `self.clock()`（AuthoritativeClock，单调不回退）；
    // clock 未注入（None）时 fail-closed 返回 E_LEASE_CLOCK_UNAVAILABLE，绝不降级。
    // raw token 仅在 acquire 成功响应返回一次，数据库只存 sha256（Req 11.2）。
    // 与 Python `db/db_task_leases.py` 语义对齐；MCP 工具经 server/tools/tools_p4_lease.py 路由至此。
    // ============================================

    /// 追加一条 Lease 审计事件（append-only，Req 11.6/11.12；调用方负责 commit；不写 raw token）。
    pub fn handle_task_capture_diff(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(cached) = self.check_dedup(params) {
            return Ok(cached);
        }
        let task_id = params
            .get("task_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 task_id"))?;
        let step_id = params.get("step_id").and_then(|v| v.as_str()).unwrap_or("");
        let base = params
            .get("base")
            .and_then(|v| v.as_str())
            .unwrap_or("HEAD");
        let dry_run = params
            .get("dry_run")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let source_commit_hash = params
            .get("source_commit_hash")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let skip_quality_review = params
            .get("skip_quality_review")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let owner_key = peer.owner_key();
        let ts = task_now_ts();

        let mut conn = self.conn.lock().unwrap();

        // B5（审计 20261009）：daemon 进程 cwd 不属于任何注册工作区，直接把
        // Path::new("") 传给 capture_task_diff 时，内部 active_workspace 会因
        // 多 active workspace 歧义 fail-closed。task_workspace_bindings 绑定
        // 才是任务的工作区权威身份源：显式解析绑定 root_path 传入，走显式
        // workspace 优先路径。
        let mut ws_roots: Vec<String> = conn
            .prepare(
                "SELECT DISTINCT w.root_path FROM workspaces w \
                 JOIN task_workspace_bindings b ON b.workspace_id = w.id \
                 WHERE b.task_id = ?1 ORDER BY w.root_path",
            )
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询任务工作区绑定 prepare 失败: {}", e))
            })?
            .query_map(rusqlite::params![task_id], |r| r.get::<_, String>(0))
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询任务工作区绑定失败: {}", e))
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("读取任务工作区绑定失败: {}", e))
            })?;
        if ws_roots.len() != 1 {
            return Err(DaemonRpcError::invalid_params(format!(
                "任务 {} 的工作区绑定数为 {}（需要恰好 1 个），无法定位 capture-diff 工作区",
                task_id,
                ws_roots.len()
            )));
        }
        let ws_root = ws_roots.remove(0);
        if ws_root.trim().is_empty() {
            return Err(DaemonRpcError::invalid_params(format!(
                "任务 {} 绑定的工作区 root_path 为空，无法执行 capture-diff",
                task_id
            )));
        }

        // 完整 capture-diff：change_audit（真实 schema）+ task_symbol_changes + audit_chain 签名
        let result = crate::daemon::services::task::capture_task_diff(
            &mut conn,
            task_id,
            step_id,
            Path::new(&ws_root),
            base,
            dry_run,
            source_commit_hash,
            skip_quality_review,
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("capture-diff 执行失败: {}", e)))?;

        // 记录 diff_captured 事件（dry_run 不落事件，对齐 Python 语义）
        if !dry_run {
            let seq = self.next_seq();
            conn.execute(
                "INSERT INTO task_events
                 (task_id, from_status, to_status, reason_code, reason, actor_identity, monotonic_seq, authoritative_timestamp)
                 VALUES (?1, 'in_progress', 'in_progress', 'diff_captured', ?2, ?3, ?4, ?5)",
                params![task_id, format!("base={}", base), owner_key, seq, ts],
            )
            .map_err(|e| DaemonRpcError::internal_error(format!("task_event append 失败: {}", e)))?;
        }

        let mut res = Map::new();
        res.insert("task_id".to_string(), Value::String(result.task_id.clone()));
        res.insert("step_id".to_string(), Value::String(result.step_id.clone()));
        res.insert("base".to_string(), Value::String(result.base.clone()));
        res.insert("dry_run".to_string(), Value::Bool(result.dry_run));
        res.insert("scan_id".to_string(), serde_json::json!(result.scan_id));
        let changed_files: Vec<Value> = result
            .changed_files
            .iter()
            .map(|f| {
                let mut m = Map::new();
                m.insert("path".to_string(), Value::String(f.path.clone()));
                m.insert("status".to_string(), Value::String(f.status.clone()));
                Value::Object(m)
            })
            .collect();
        res.insert("changed_files".to_string(), Value::Array(changed_files));
        // linked_symbols 对齐 Python 契约：数组 [{file_path, change_id, linked}]
        let linked_symbols: Vec<Value> = result
            .linked_change_ids
            .iter()
            .map(|(file_path, change_id)| {
                let mut m = Map::new();
                m.insert("file_path".to_string(), Value::String(file_path.clone()));
                m.insert("change_id".to_string(), Value::String(change_id.clone()));
                m.insert("linked".to_string(), Value::Bool(true));
                Value::Object(m)
            })
            .collect();
        res.insert("linked_symbols".to_string(), Value::Array(linked_symbols));
        let findings: Vec<Value> = result
            .quality_findings
            .iter()
            .map(|f| {
                let mut m = Map::new();
                m.insert("id".to_string(), serde_json::json!(f.id));
                m.insert("step_id".to_string(), Value::String(f.step_id.clone()));
                m.insert(
                    "finding_type".to_string(),
                    Value::String(f.finding_type.clone()),
                );
                m.insert("severity".to_string(), Value::String(f.severity.clone()));
                m.insert("status".to_string(), Value::String(f.status.clone()));
                m.insert("message".to_string(), Value::String(f.message.clone()));
                m.insert("source".to_string(), Value::String(f.source.clone()));
                Value::Object(m)
            })
            .collect();
        res.insert("quality_findings".to_string(), Value::Array(findings));
        res.insert(
            "quality_decision".to_string(),
            Value::String(result.quality_decision.clone()),
        );
        res.insert(
            "next_action".to_string(),
            Value::String(result.next_action.clone()),
        );
        res.insert("auto".to_string(), Value::Bool(result.auto));
        res.insert("success".to_string(), Value::Bool(result.success));
        res.insert("reason".to_string(), Value::String(result.reason.clone()));
        res.insert("error".to_string(), Value::String(result.error.clone()));
        let val = Value::Object(res);
        self.save_dedup(params, &val);
        Ok(val)
    }

}
