//! 受控证据域：workspace 可信根解析（含多绑定 fail-closed）、门禁界线持久化、
//! 证据引用绑定与 Gate/Commit 双相字节复核（TOCTOU）。
//! R1-A 自 task_collab_lifecycle_apply.rs 拆出，行为零变化
//! （REQ-15 · T-1797501978381-35510a73）。

use super::*;
use super::review_gate::{load_handoff_envelopes, ReviewChainRefs, ReviewCredential};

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
// （F2/F3/F4 判定逻辑拆至 task_collab_review_gate.rs；本文件保留界线持久化
// 与全部字节复核职责。）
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

/// R2（T-1797728137302-c2cc69ac · S-1797728461506-ceb87194）：单件证据
/// 有界读上限 = 8 MiB（8*1048576 字节）。
///
/// 读流最多读取「限额+1」字节：metadata 预检或流式累计任一发现超过限额，
/// 即 E_EVIDENCE_SIZE_LIMIT 结构化拒绝（异常沿调用链整体回滚，无部分提交）。
/// R1 兼容性：限额高于既有合法证据体量，R1 自身调用语义零变化（合法输入
/// 不受限额影响）；本限额是读侧界限，不给历史记录强加新写配额。
/// 单 workspace+task 累计 64 MiB 配额由 R2 归档层（evidence pin 模块）按
/// 已提交唯一归档对象计量（精确同物理对象只计一次），本文件不承担。
pub(crate) const EVIDENCE_SINGLE_OBJECT_LIMIT: u64 = 8 * 1048576;

/// R2：单件证据超限的结构化拒绝（AC-4 有界读：上限内/等值放行，超一字节即拒）。
fn evidence_size_limit(path: &str, observed: u64) -> DaemonRpcError {
    DaemonRpcError::new(
        "E_EVIDENCE_SIZE_LIMIT",
        format!(
            "证据 {path} 单件超出有界读限额 {EVIDENCE_SINGLE_OBJECT_LIMIT} 字节\
             （读取观测 {observed} 字节），整体拒绝、不部分提交"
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
/// 解析 + 前缀逃逸检查 → 有界读（metadata 预检 + 流式读取最多「限额+1」字节）。
/// 禁止任意路径读取：仅可信根下的相对路径可读，调用者声明不构成读取依据。
/// 哈希比对由调用方分相执行。
/// R2（T-1797389569363-54e74f60）：pub(crate) 跨模块复用（可见性启用，零逻辑变更）。
/// R2（T-1797728137302-c2cc69ac · S-1797728461506-ceb87194）：第 4 步由一次性
/// 全读（std::fs::read）改为真实限流——metadata 预检单件上限，流式读取累计
/// 超过 EVIDENCE_SINGLE_OBJECT_LIMIT 即拒绝（同时覆盖 metadata 与实际不符、
/// 读取期间文件增长两种情形）；每次 read 调用按「剩余可读=限额+1-已读」截断，
/// 全程至多读入限额+1 字节，绝不全量读入超大对象。错误语义保持 R1 原样
/// （缺失/不可读 → E_REVIEW_EVIDENCE_MISSING），仅新增超限错误码
/// E_EVIDENCE_SIZE_LIMIT。声明原件、归档副本与提交前复验共用本读约定，
/// 限额对三者一致生效。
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
    // 4a) metadata 预检：超限直接结构化拒绝（不打开读流）
    let meta = std::fs::metadata(&resolved_canon).map_err(|_| {
        DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_MISSING",
            format!("证据原件不可读: {}", r.path),
        )
    })?;
    if meta.len() > EVIDENCE_SINGLE_OBJECT_LIMIT {
        #[cfg(test)]
        g4_stream_barrier::record_precheck_reject(&resolved_canon, r, meta.len());
        return Err(evidence_size_limit(r.path.as_str(), meta.len()));
    }
    // 4b) 有界流式读取：每次 read 按「限额+1-已读」截断请求长度，全程至多
    //     读入限额+1 字节；累计超过限额即拒绝（metadata 谎报/读中增长均在此
    //     被捕获）。错误语义与旧版一致：不可读 → E_REVIEW_EVIDENCE_MISSING。
    use std::io::Read as _;
    let mut file = std::fs::File::open(&resolved_canon).map_err(|_| {
        DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_MISSING",
            format!("证据原件不可读: {}", r.path),
        )
    })?;
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 256 * 1024];
    #[cfg(test)]
    let mut g4_first_chunk_done = false;
    loop {
        let remaining = EVIDENCE_SINGLE_OBJECT_LIMIT as usize + 1 - buf.len();
        let want = chunk.len().min(remaining);
        let n = file.read(&mut chunk[..want]).map_err(|_| {
            DaemonRpcError::new(
                "E_REVIEW_EVIDENCE_MISSING",
                format!("证据原件不可读: {}", r.path),
            )
        })?;
        if n == 0 {
            break;
        }
        if buf.len() + n > EVIDENCE_SINGLE_OBJECT_LIMIT as usize {
            return Err(evidence_size_limit(
                r.path.as_str(),
                (buf.len() + n) as u64,
            ));
        }
        buf.extend_from_slice(&chunk[..n]);
        #[cfg(test)]
        {
            if n > 0 && !g4_first_chunk_done {
                g4_first_chunk_done = true;
                g4_stream_barrier::pause_after_first_chunk(&resolved_canon, r, meta.len(), n);
            }
        }
    }
    Ok(buf)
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

/// F1（AC-R1-5）：handler 挂点——Chain 凭据迁移的 Gate 相准备。
///
/// 1. 解析唯一 workspace 可信根（无绑定 → 门禁不激活，legacy 零变化）；
/// 2. 读界线；无界线 → 懒式首启（本次迁移即界线，同事务写入）；
/// 3. verdict 提交时刻早于界线 → grace（不验证据，basis 不写 evidence）；
/// 4. post-boundary → 收集本轮绑定证据引用并执行 Gate 相校验（任何写入前）。
pub(crate) fn prepare_round_evidence_gate(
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
pub(crate) fn recheck_round_evidence_for_close(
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

// ===========================================================================
// G4-STREAM-BARRIER（REQ15-G4 · T-1797907965241-611d28a2 ·
// S-1797908016994-d3c29f38）：仅 cfg(test) 的单次、定向、文件信号同步观测点。
// 测试把 EvidenceRef.origin 设为 MARKER 即完成定向：
// - metadata 预检拒绝分支：写 `<目标>.g4precheck`（记录预检观测长度）；
// - 流式读取首个非空块完成后：写 `<目标>.g4paused`（记录预检长度与首块
//   字节数）并暂停，有界等待测试在「追加 1 字节并 flush」后创建的
//   `<目标>.g4release`，再继续读取；超时放行（由测试断言转红，不死锁）。
// 未标记目标零介入；正常（非 test）构建本模块整体不存在——生产逻辑与签名
// 零变化、无新增生产接口。
// ===========================================================================
#[cfg(test)]
mod g4_stream_barrier {
    use super::EvidenceRef;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// 测试专用 origin 标记（仅 cfg(test) 代码检查；生产构建不存在）。
    const ORIGIN_MARKER: &str = "g4-stream-barrier";

    /// G4-3 有界等待上限：超时放行，读者不无限阻塞（异常释放、无死锁）。
    const RELEASE_WAIT: Duration = Duration::from_secs(60);
    /// 信号轮询间隔（事件驱动有界等待，正确性不依赖轮询时序）。
    const POLL_INTERVAL: Duration = Duration::from_millis(1);

    fn is_target(r: &EvidenceRef) -> bool {
        r.origin == ORIGIN_MARKER
    }

    fn sidecar(resolved: &Path, suffix: &str) -> PathBuf {
        let mut s = resolved.as_os_str().to_os_string();
        s.push(suffix);
        PathBuf::from(s)
    }

    /// 预检拒绝分支记录：`<目标>.g4precheck` 内容 `precheck_len=<字节>`。
    pub(super) fn record_precheck_reject(
        resolved: &Path,
        r: &EvidenceRef,
        precheck_len: u64,
    ) {
        if !is_target(r) {
            return;
        }
        std::fs::write(
            sidecar(resolved, ".g4precheck"),
            format!("precheck_len={precheck_len}"),
        )
        .expect("g4_stream_barrier: 写预检记录失败");
    }

    /// 首个非空块完成后的同步暂停：写 `<目标>.g4paused`
    ///（`precheck_len=<字节>,first_chunk=<字节>`），有界等待
    /// `<目标>.g4release` 出现（测试追加并 flush 后创建）后放行。
    pub(super) fn pause_after_first_chunk(
        resolved: &Path,
        r: &EvidenceRef,
        precheck_len: u64,
        first_chunk_len: usize,
    ) {
        if !is_target(r) {
            return;
        }
        std::fs::write(
            sidecar(resolved, ".g4paused"),
            format!("precheck_len={precheck_len},first_chunk={first_chunk_len}"),
        )
        .expect("g4_stream_barrier: 写暂停信号失败");
        let release = sidecar(resolved, ".g4release");
        let deadline = Instant::now() + RELEASE_WAIT;
        while !release.exists() {
            if Instant::now() >= deadline {
                // 超时放行：测试侧将因结果不符转红，读者不无限阻塞
                break;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }
}
