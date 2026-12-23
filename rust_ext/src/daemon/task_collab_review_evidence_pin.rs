//! R2 证据钉扎域：report/handoff 首次写入前的证据校验、受控归档、版本与
//! 归属分离、幂等复用（REQ-15 · T-1797728137302-c2cc69ac ·
//! S-1797728461506-ceb96f18）。
//!
//! 本模块自 task_collab_lifecycle.rs 迁入原 R2 私有类型（R2EvidenceRevision /
//! R2GateActivation）、版本账本、归档、归属与幂等逻辑；lifecycle 只经
//! [`PreparedEvidence`] 不透明句柄消费（字段私有，revision 与激活态不离开本
//! 模块，见 design-02 §3）。
//!
//! 六条语义（design-02 §4 + principal-review-02，签发冻结）：
//! 1. 新写拒绝裸名与 `./裸名`（即使存在且哈希正确 → E_REVIEW_EVIDENCE_PATH_INVALID）；
//!    合法子目录缺件 → E_REVIEW_EVIDENCE_MISSING。拒绝位于 R2 钉扎入口，
//!    R1 read_evidence_bytes 读约定行为不动（R1 自身语义零变化）。
//! 2. 归档根一律服务端 resolve_task_workspace 解析，不信任请求提供的任何
//!    归档根字段；归档相对路径 evidence-archive/{task_id}/v{n}/{declared_path}。
//! 3. 有界读：单件 8 MiB（EVIDENCE_SINGLE_OBJECT_LIMIT，复用 R1 读约定），
//!    单 workspace+task 已提交唯一归档对象累计 64 MiB（精确同物理对象只计
//!    一次）；流式读取最多限额+1 字节；配额检查与钉扎事件同一写事务（提交
//!    事务内防并发超额）。旧合法证据保持可受控流式核验，不强加新写配额。
//! 4. 同目录唯一临时文件（排他创建）→ 原子不覆盖发布（hard_link，目标存在
//!    即失败）；账本感知冲突（已提交异哈希 → E_EVIDENCE_ARCHIVE_CONFLICT）；
//!    未引用孤儿不生效、不可误删，异内容孤儿同样拒绝并原样保留（AC-R）；
//!    同内容验真复用与本次归属分离；同内容并发只形成一个版本。
//! 5. 同路径同哈希 → 字节与归档复用（不新建版本、不重复归档），但必须另写
//!    本次归属记录（evidence_attributed，与 evidence_pinned 版本记录分离，
//!    不污染 r2_load_revisions 版本枚举）；跨动作/角色另记本次已核归属，
//!    不沿用首位身份。
//! 6. 归档 I/O 发生在写事务调用期间，文件系统不随数据库回滚；事务失败残留
//!    的磁盘孤儿 ≠ 生效 pin（账本为权威），重试按账本判定。

use super::*;
use super::task_collab_lifecycle_apply::{
    normalize_declared_sha256, read_evidence_bytes, read_gate_boundary,
    resolve_task_workspace, verify_evidence_unchanged, EvidenceRef,
};

/// R2 钉扎事件 reason_code（task_events 账本内持久对象；版本枚举只认本事件）。
const R2_EVIDENCE_PINNED_EVENT: &str = "evidence_pinned";

/// R2 归属事件 reason_code：同路径同哈希复用已钉扎字节时的「本次使用归属」。
/// 与 evidence_pinned 分离——r2_load_revisions 的版本枚举只认 pin 事件，
/// 归属事件不参与版本判定；与 R4 的真实 assignment 完成归属无关。
const R2_EVIDENCE_ATTRIBUTED_EVENT: &str = "evidence_attributed";

/// R2 归档目录名（相对任务绑定 workspace 根；候选树外的持久副本）。
const R2_EVIDENCE_ARCHIVE_DIR: &str = "evidence-archive";

/// R2 单 workspace+task 全部已提交唯一归档对象累计上限 = 64 MiB
///（8*1048576 * 8）。精确同物理对象只计一次；检查与 pin 事件同事务。
const EVIDENCE_TASK_TOTAL_LIMIT: u64 = 64 * 1048576;

/// 归档临时文件序号（进程内单调，保证同目录唯一）。
static R2_ARCHIVE_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// R2 单条证据的钉扎版本记录（与钉扎事件 reason 列 JSON 一一对应）。
#[derive(Debug, Clone)]
struct R2EvidenceRevision {
    /// 版本号（同一 canonical 绝对路径从 1 起单调递增，只追加不覆盖）。
    version: i64,
    /// 任务绑定 workspace id。
    workspace_id: i64,
    /// 归档根（workspace 根绝对路径字符串）。
    archive_root: String,
    /// 调用方声明的相对路径（词法规范化后形式）。
    declared_path: String,
    /// 原件 canonical 绝对路径（钉扎键；Windows 大小写别名归一）。
    absolute_path: String,
    /// 归档副本相对 workspace 根的路径（R1 消费端读这里）。
    archive_path: String,
    /// 该版本实际字节 SHA256（小写 64 hex）。
    sha256: String,
    /// 钉扎操作角色（executor/reviewer/adjudicator）。
    role: String,
    /// 轮次标识（handoff request_id 或 report_request_id）。
    round: String,
    /// 证据来源（report/executor_ready_for_review/reviewer_pass/adjudicator_accepted）。
    origin: String,
}

/// R2 门禁激活上下文（唯一绑定 + 界线已立 + 轮次 post-boundary）。
#[derive(Debug, Clone)]
struct R2GateActivation {
    workspace_id: i64,
    root: std::path::PathBuf,
    /// workspace 界线事件 id。
    #[allow(dead_code)]
    boundary_event_id: i64,
    /// 界线时刻（轮次起点须 >= 此值才激活）。
    #[allow(dead_code)]
    boundary_ts: f64,
}

/// 一次证据提交的准备结果（不透明句柄）。父模块内可见、字段私有：
/// lifecycle 只能经方法消费，不得触达 revision 与激活态（design-02 §3：
/// pub(super) 结构 + 私有字段 + 方法，类型推断持有不具名字段）。
pub(super) struct PreparedEvidence {
    /// 私有：workspace_id / root / 界线。
    activation: R2GateActivation,
    /// 私有：本轮绑定引用。
    refs: Vec<EvidenceRef>,
    /// 私有：Gate 相逐条实际哈希。
    gate_hashes: Vec<String>,
    /// 私有：本次生效版本（含复用来源）。
    revision: R2EvidenceRevision,
    /// 私有：是否复用已钉扎字节（复用路径已另写归属记录）。
    #[allow(dead_code)]
    reused: bool,
}

impl PreparedEvidence {
    /// envelope 填充（原 lifecycle 2703–2723 块收进模块）：写 evidence_versions
    ///（path=归档相对路径）与 evidence_archive；legacy 形态（未激活）不调用本
    /// 方法、不携带归档字段。归档根来自服务端 resolve_task_workspace，不信任
    /// 请求提供的任何归档根字段。
    pub(super) fn attach_to_envelope(&self, envelope: &mut serde_json::Map<String, Value>) {
        envelope.insert(
            "evidence_versions".to_string(),
            Value::Array(vec![serde_json::json!({
                "path": self.revision.archive_path,
                "sha256": self.revision.sha256,
                "version": self.revision.version,
                "declared_path": self.revision.declared_path,
                "origin": self.revision.origin,
            })]),
        );
        envelope.insert(
            "evidence_archive".to_string(),
            serde_json::json!({
                "workspace_id": self.activation.workspace_id,
                "archive_root": self.activation.root.to_string_lossy(),
            }),
        );
    }

    /// 提交前复验（原 lifecycle commit 相两处 4 行块收进模块；两条独立检查、
    /// 分别报错）：①原件改动——内部调 R1 verify_evidence_unchanged
    ///（E_REVIEW_EVIDENCE_CHANGED）；②归档篡改——归档副本哈希须等于本次
    /// 钉扎 sha256（E_EVIDENCE_ARCHIVE_DRIFT_REJECTED）。归档副本读走 R1
    /// read_evidence_bytes 有界读约定（最多限额+1 字节，不复制校验栈）。
    pub(super) fn verify_unchanged(&self) -> Result<(), DaemonRpcError> {
        // ①原件改动检查（TOCTOU 截止线之一）
        verify_evidence_unchanged(&self.activation.root, &self.refs, &self.gate_hashes)?;
        // ②归档篡改检查（独立报错）——归档副本哈希须等于本次钉扎 sha256
        let archive_ref = EvidenceRef {
            origin: "archive_recheck".to_string(),
            path: self.revision.archive_path.clone(),
            sha256: self.revision.sha256.clone(),
        };
        let archived =
            read_evidence_bytes(&self.activation.root, &archive_ref)?;
        let archived_hash = sha256_hex(&archived);
        if archived_hash != self.revision.sha256 {
            return Err(DaemonRpcError::new(
                "E_EVIDENCE_ARCHIVE_DRIFT_REJECTED",
                format!(
                    "归档副本 {} 在验证到提交期间被替换（TOCTOU），事务整体回滚",
                    self.revision.archive_path
                ),
            ));
        }
        Ok(())
    }
}

/// R2：证据声明路径形式规范化——去 "./" 前缀；空路径拒绝；**裸名拒绝**：
/// `./` 剥离后必须仍含至少一个目录组件（可信根下子目录），裸名与 `./裸名`
/// 一律 E_REVIEW_EVIDENCE_PATH_INVALID（即使文件存在且哈希正确）——不得以
/// 「缺件」代替裸名拒绝（P3-D 24288 教训）。词法安全校验（反斜杠/绝对/…/
/// 盘符）仍交由 R1 read_evidence_bytes 统一执行。
fn r2_normalize_declared_path(raw: &str) -> Result<String, DaemonRpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_PATH_INVALID",
            "证据路径为空",
        ));
    }
    let mut p = trimmed;
    while let Some(stripped) = p.strip_prefix("./") {
        p = stripped;
    }
    if p.is_empty() {
        return Err(DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_PATH_INVALID",
            format!("证据路径规范化后为空: {raw}"),
        ));
    }
    let rel = std::path::Path::new(p);
    let normal_count = rel
        .components()
        .filter(|c| matches!(c, std::path::Component::Normal(_)))
        .count();
    if normal_count < 2 {
        return Err(DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_PATH_INVALID",
            format!("证据路径必须位于可信根下子目录，拒绝裸名: {raw}"),
        ));
    }
    Ok(p.to_string())
}

/// R2：verdict 提交时刻（轮次起点用）。
fn r2_verdict_submitted_at(
    tx: &Transaction<'_>,
    task_id: &str,
    verdict_id: &str,
) -> Result<Option<f64>, DaemonRpcError> {
    tx.query_row(
        "SELECT submitted_at FROM task_verdict_events \
         WHERE verdict_id = ?1 AND task_id = ?2",
        params![verdict_id, task_id],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| {
        DaemonRpcError::internal_error(format!("R2 verdict submitted_at 查询失败: {}", e))
    })
}

/// R2 轮次起点：executor_ready_for_review 用对应 report 事件时刻；
/// reviewer_pass 用本轮 pass verdict 的 submitted_at；adjudicator_accepted
/// 用最近 reviewer_pass envelope 绑定 verdict 的 submitted_at。无法定位时
/// 返回 None（不激活，保持 legacy 行为）。
fn r2_round_start_ts(
    tx: &Transaction<'_>,
    task_id: &str,
    outcome: &str,
    report_request_id: &str,
    reviewer_pass_verdict_id: Option<&str>,
) -> Result<Option<f64>, DaemonRpcError> {
    match outcome {
        "executor_ready_for_review" => {
            tx.query_row(
                "SELECT authoritative_timestamp FROM task_events \
                 WHERE task_id = ?1 AND reason_code = 'reported' AND request_id = ?2 \
                 ORDER BY event_id DESC LIMIT 1",
                params![task_id, report_request_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("R2 轮次 report 时刻查询失败: {}", e))
            })
        }
        "reviewer_pass" => match reviewer_pass_verdict_id {
            Some(vid) => r2_verdict_submitted_at(tx, task_id, vid),
            None => Ok(None),
        },
        "adjudicator_accepted" => {
            let mut stmt = tx
                .prepare(
                    "SELECT reason FROM task_events \
                     WHERE task_id = ?1 AND reason_code = 'handoff_structured' \
                       AND role = 'reviewer' \
                     ORDER BY event_id DESC",
                )
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("R2 reviewer_pass 账本查询失败: {}", e))
                })?;
            let rows: Vec<String> = stmt
                .query_map(params![task_id], |r| r.get::<_, String>(0))
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("R2 reviewer_pass 账本遍历失败: {}", e))
                })?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| {
                    DaemonRpcError::internal_error(format!("R2 reviewer_pass 账本读取失败: {}", e))
                })?;
            drop(stmt);
            for raw in rows {
                if let Ok(env) = serde_json::from_str::<Value>(&raw) {
                    if env.get("outcome").and_then(Value::as_str) == Some("reviewer_pass") {
                        if let Some(vid) =
                            env.get("source_verdict_id").and_then(Value::as_str)
                        {
                            return r2_verdict_submitted_at(tx, task_id, vid);
                        }
                    }
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// R2 激活判定：仅正式链 outcome（executor_ready_for_review/reviewer_pass/
/// adjudicator_accepted）与进入 review 的 report 参与门禁；唯一绑定缺失或
/// workspace 界线未立 → 不激活（legacy 零变化）；轮次起点早于界线 → grace
/// 不激活（R1 界线语义复用）。多绑定由 resolve_task_workspace fail-closed 拒绝。
fn r2_evidence_gate_activation(
    tx: &Transaction<'_>,
    task_id: &str,
    outcome: &str,
    round_start_ts: Option<f64>,
) -> Result<Option<R2GateActivation>, DaemonRpcError> {
    if !matches!(
        outcome,
        "executor_ready_for_review" | "reviewer_pass" | "adjudicator_accepted" | "report"
    ) {
        return Ok(None);
    }
    let Some((workspace_id, root_path)) = resolve_task_workspace(tx, task_id)? else {
        return Ok(None);
    };
    let Some((boundary_event_id, boundary_ts)) = read_gate_boundary(tx, workspace_id)? else {
        return Ok(None);
    };
    let Some(start) = round_start_ts else {
        return Ok(None);
    };
    if start < boundary_ts {
        return Ok(None);
    }
    Ok(Some(R2GateActivation {
        workspace_id,
        root: std::path::PathBuf::from(root_path),
        boundary_event_id,
        boundary_ts,
    }))
}

/// R2：解析显式改版声明 evidence_revision——{reason, previous_sha256} 均必填
/// 非空；声明存在但字段缺失/为空即结构化拒绝（改版只能显式追加，同名覆盖或
/// 只改声明无效）。previous_sha256 经 R1 normalize_declared_sha256 规范化。
fn r2_parse_evidence_revision(params: &Value) -> Result<Option<(String, String)>, DaemonRpcError> {
    let Some(obj) = params.get("evidence_revision") else {
        return Ok(None);
    };
    if obj.is_null() {
        return Ok(None);
    }
    let Some(obj) = obj.as_object() else {
        return Err(DaemonRpcError::new(
            "E_EVIDENCE_REVISION_INVALID",
            "evidence_revision 必须是 JSON object（{reason, previous_sha256}）",
        ));
    };
    let reason = obj
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let previous_raw = obj
        .get("previous_sha256")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if reason.is_empty() || previous_raw.is_empty() {
        return Err(DaemonRpcError::new(
            "E_EVIDENCE_REVISION_INVALID",
            "evidence_revision 的 reason 与 previous_sha256 均必填非空（显式改版声明不完整即拒绝）",
        ));
    }
    let previous = normalize_declared_sha256(previous_raw)?;
    Ok(Some((reason.to_string(), previous)))
}

/// R2：从钉扎事件 reason 列解析版本记录。
fn r2_revision_from_envelope(raw: &str) -> Option<R2EvidenceRevision> {
    let v: Value = serde_json::from_str(raw).ok()?;
    Some(R2EvidenceRevision {
        version: v.get("version")?.as_i64()?,
        workspace_id: v.get("workspace_id")?.as_i64()?,
        archive_root: v.get("archive_root")?.as_str()?.to_string(),
        declared_path: v.get("declared_path")?.as_str()?.to_string(),
        absolute_path: v.get("absolute_path")?.as_str()?.to_string(),
        archive_path: v.get("archive_path")?.as_str()?.to_string(),
        sha256: v.get("sha256")?.as_str()?.to_string(),
        role: v.get("role").and_then(Value::as_str).unwrap_or("").to_string(),
        round: v.get("round").and_then(Value::as_str).unwrap_or("").to_string(),
        origin: v.get("origin").and_then(Value::as_str).unwrap_or("").to_string(),
    })
}

/// R2：读取某任务全部钉扎版本（event_id 升序；只认 evidence_pinned，
/// evidence_attributed 归属事件不参与版本枚举）。
fn r2_load_all_revisions(
    tx: &Transaction<'_>,
    task_id: &str,
) -> Result<Vec<R2EvidenceRevision>, DaemonRpcError> {
    let mut stmt = tx
        .prepare(
            "SELECT reason FROM task_events \
             WHERE task_id = ?1 AND reason_code = ?2 \
             ORDER BY event_id ASC",
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("R2 钉扎账本查询失败: {}", e)))?;
    let rows = stmt
        .query_map(params![task_id, R2_EVIDENCE_PINNED_EVENT], |r| {
            r.get::<_, String>(0)
        })
        .map_err(|e| DaemonRpcError::internal_error(format!("R2 钉扎账本遍历失败: {}", e)))?;
    let mut out = Vec::new();
    for row in rows {
        let raw = row
            .map_err(|e| DaemonRpcError::internal_error(format!("R2 钉扎账本读取失败: {}", e)))?;
        if let Some(rev) = r2_revision_from_envelope(&raw) {
            out.push(rev);
        }
    }
    Ok(out)
}

/// R2：读取某任务某 canonical 绝对路径的全部钉扎版本（event_id 升序）。
fn r2_load_revisions(
    tx: &Transaction<'_>,
    task_id: &str,
    absolute_path: &str,
) -> Result<Vec<R2EvidenceRevision>, DaemonRpcError> {
    Ok(r2_load_all_revisions(tx, task_id)?
        .into_iter()
        .filter(|rev| rev.absolute_path == absolute_path)
        .collect())
}

/// R2：查某任务某归档相对路径的已提交 pin 版本（账本为权威）。
/// 无已提交事件 → None（该路径上的磁盘对象只是未引用孤儿，不生效）。
fn r2_committed_archive_revision(
    tx: &Transaction<'_>,
    task_id: &str,
    archive_rel: &str,
) -> Result<Option<R2EvidenceRevision>, DaemonRpcError> {
    Ok(r2_load_all_revisions(tx, task_id)?
        .into_iter()
        .filter(|rev| rev.archive_path == archive_rel)
        .next())
}

/// R2：单 workspace+task 已提交唯一归档对象累计字节数。账本为权威：只统计
/// evidence_pinned 事件引用的归档对象，按归档绝对路径归一（Windows 大小写
/// 别名）去重——精确同物理对象只计一次；对象缺失按 0 计（不扫描目录、
/// 不补造、不全部无界读——metadata 计量，不读内容）。
fn r2_total_committed_archive_bytes(
    tx: &Transaction<'_>,
    task_id: &str,
) -> Result<u64, DaemonRpcError> {
    let revisions = r2_load_all_revisions(tx, task_id)?;
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut total: u64 = 0;
    for rev in &revisions {
        let key = format!("{}/{}", rev.archive_root, rev.archive_path).to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let abs = std::path::PathBuf::from(&rev.archive_root).join(&rev.archive_path);
        if let Ok(meta) = std::fs::metadata(&abs) {
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

/// R2：新归档对象提交前的累计配额检查（提交事务内防并发超额——检查与 pin
/// 事件插入同处一个写事务，SQLite 单写者串行）。等值放行，超一字节即拒。
fn r2_check_task_total_quota(
    tx: &Transaction<'_>,
    task_id: &str,
    new_object_bytes: u64,
) -> Result<(), DaemonRpcError> {
    let total = r2_total_committed_archive_bytes(tx, task_id)?;
    if total.saturating_add(new_object_bytes) > EVIDENCE_TASK_TOTAL_LIMIT {
        return Err(DaemonRpcError::new(
            "E_EVIDENCE_SIZE_LIMIT",
            format!(
                "任务 {task_id} 已提交唯一归档对象累计 {total} 字节，\
                 新对象 {new_object_bytes} 字节后超出单 workspace+task 上限 \
                 {EVIDENCE_TASK_TOTAL_LIMIT} 字节（64 MiB），整体拒绝、不部分提交"
            ),
        ));
    }
    Ok(())
}

/// R2：写入钉扎事件（evidence_path 列=canonical 绝对路径，evidence_hash 列=
/// 该版 SHA256，reason 列=版本 envelope JSON）。与业务写入同事务。
fn r2_insert_evidence_pin_event(
    store: &TaskCollabStore,
    tx: &Transaction<'_>,
    task_id: &str,
    rev: &R2EvidenceRevision,
    previous_sha256: Option<&str>,
    revision_reason: Option<&str>,
    owner_key: &str,
    ts: f64,
) -> Result<i64, DaemonRpcError> {
    let envelope = serde_json::json!({
        "version": rev.version,
        "workspace_id": rev.workspace_id,
        "archive_root": rev.archive_root,
        "declared_path": rev.declared_path,
        "absolute_path": rev.absolute_path,
        "archive_path": rev.archive_path,
        "sha256": rev.sha256,
        "role": rev.role,
        "round": rev.round,
        "origin": rev.origin,
        "previous_sha256": previous_sha256,
        "revision_reason": revision_reason,
    });
    let seq = store.next_seq();
    tx.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          role, monotonic_seq, authoritative_timestamp, evidence_path, evidence_hash) \
         VALUES (?1, '', '', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            task_id,
            R2_EVIDENCE_PINNED_EVENT,
            envelope.to_string(),
            owner_key,
            rev.role,
            seq,
            ts,
            rev.absolute_path,
            rev.sha256,
        ],
    )
    .map_err(|e| DaemonRpcError::internal_error(format!("R2 钉扎事件写入失败: {}", e)))?;
    Ok(tx.last_insert_rowid())
}

/// R2（S-3）：写入本次使用归属事件——同路径同哈希复用已钉扎字节时，字节与
/// 归档复用（不新建版本、不重复归档），但必须另记本次归属：
/// workspace/task/角色/轮次/step/请求/复用来源（版本号+sha256）/origin/
/// owner_key/ts。role/round/origin 取**本次请求操作者**（调用方传入的当前值），
/// 不取 rev 中的首钉身份——不同角色共用同一报告→各自归属记录，
/// 不沿用首个提交人身份（design-02 §4.3）。rev 仅提供对象身份
/// （路径/哈希/版本/归档位置）与复用来源版本号。
/// 归属事件与 evidence_pinned 版本记录分离，不污染 r2_load_revisions。
fn r2_insert_evidence_attribution_event(
    store: &TaskCollabStore,
    tx: &Transaction<'_>,
    task_id: &str,
    rev: &R2EvidenceRevision,
    role: &str,
    round: &str,
    origin: &str,
    step_id: &str,
    request_id: &str,
    owner_key: &str,
    ts: f64,
) -> Result<i64, DaemonRpcError> {
    let envelope = serde_json::json!({
        "version": rev.version,
        "workspace_id": rev.workspace_id,
        "archive_root": rev.archive_root,
        "declared_path": rev.declared_path,
        "absolute_path": rev.absolute_path,
        "archive_path": rev.archive_path,
        "sha256": rev.sha256,
        "role": role,
        "round": round,
        "origin": origin,
        "step_id": step_id,
        "request_id": request_id,
        "reused_from_version": rev.version,
        "owner_key": owner_key,
        "ts": ts,
    });
    let seq = store.next_seq();
    tx.execute(
        "INSERT INTO task_events \
         (task_id, from_status, to_status, reason_code, reason, actor_identity, \
          role, monotonic_seq, authoritative_timestamp, evidence_path, evidence_hash) \
         VALUES (?1, '', '', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            task_id,
            R2_EVIDENCE_ATTRIBUTED_EVENT,
            envelope.to_string(),
            owner_key,
            role,
            seq,
            ts,
            rev.absolute_path,
            rev.sha256,
        ],
    )
    .map_err(|e| DaemonRpcError::internal_error(format!("R2 归属事件写入失败: {}", e)))?;
    Ok(tx.last_insert_rowid())
}

/// R2：归档副本受控发布（相对 workspace 根）。
///
/// 账本感知冲突判定（事务内、触 FS 之前）：
/// - (task_id, archive_path) 已提交 pin 且 sha256 不同 → E_EVIDENCE_ARCHIVE_CONFLICT；
/// - 已提交且 sha256 相同 → 复用路径，不重复写（归属由调用方另记）；
/// - 无已提交事件（未引用孤儿）：同内容验真复用；异内容拒绝并原样保留
///   （不覆盖、不误删、不沿用为有效 pin——AC-R 整改）。
///
/// 已存在物理对象（含未引用孤儿）：
/// - 尺寸不同、内容不符或无法验真（不可读/超限/逃逸/并发删除）→
///   E_EVIDENCE_ARCHIVE_CONFLICT，现有对象原样保留，本次请求整体失败、
///   不产生任何事件；
/// - 同尺寸且经 R1 有界读约定比对同内容 → 复用，不重写。
///
/// 原子不覆盖发布：同目录唯一临时文件（create_new 排他创建，名字含 pid+序号）
/// → 写入全部字节 → hard_link 到最终对象（目标存在即失败，绝不覆盖既有文件，
/// 消除 rename 替换语义的覆盖窗口）→ 删除临时文件。hard_link 报目标已存在
///（exists 检查后的并发窗口）：验真同内容 → 复用；异内容 → 冲突并保留现有对象。
///
/// 回滚语义明示：归档 I/O 发生在写事务调用期间，文件系统不随数据库回滚；
/// 事务失败残留的磁盘孤儿 ≠ 生效 pin（账本为权威），重试按账本判定；
/// 异内容孤儿拒绝后原样保留，等待治理处置，不得由后续发布静默替换。
fn r2_archive_bytes(
    tx: &Transaction<'_>,
    task_id: &str,
    root: &std::path::Path,
    archive_rel: &str,
    bytes: &[u8],
) -> Result<(), DaemonRpcError> {
    // 1) 账本感知冲突判定（触 FS 之前）
    let actual = sha256_hex(bytes);
    if let Some(committed) = r2_committed_archive_revision(tx, task_id, archive_rel)? {
        if committed.sha256 != actual {
            return Err(DaemonRpcError::new(
                "E_EVIDENCE_ARCHIVE_CONFLICT",
                format!(
                    "归档冲突：{archive_rel} 已提交钉扎版本 v{}（sha256:{}），\
                     与本次校验 sha256:{actual} 不符（归档受控不可覆盖）",
                    committed.version, committed.sha256
                ),
            ));
        }
        // 已提交同哈希：复用，不重复写
        return Ok(());
    }
    // 2) 已存在物理对象：同内容验真复用；异内容（含未引用孤儿）拒绝并保留
    let archive_abs = root.join(archive_rel);
    if archive_abs.exists() {
        if r2_archive_object_matches(root, archive_rel, &actual, bytes) {
            return Ok(());
        }
        return Err(r2_archive_conflict_error(
            archive_rel,
            &actual,
            "已存在异内容对象且无已提交钉扎版本（未引用孤儿同样不可覆盖、\
             不可误删、不沿用为有效 pin）",
        ));
    }
    // 3) 原子不覆盖发布：同目录唯一临时文件（排他创建）→ 写入 →
    //    hard_link（目标存在即失败，不覆盖）→ 删除临时文件
    if let Some(parent) = archive_abs.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            DaemonRpcError::new(
                "E_EVIDENCE_ARCHIVE_UNAVAILABLE",
                format!("归档目录创建失败 {archive_rel}: {e}"),
            )
        })?;
    }
    let tmp_name = format!(
        ".evidence-tmp-{}-{}",
        std::process::id(),
        R2_ARCHIVE_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    );
    let tmp_path = archive_abs
        .parent()
        .map(|p| p.join(&tmp_name))
        .unwrap_or_else(|| std::path::PathBuf::from(&tmp_name));
    use std::io::Write as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)
        .map_err(|e| {
            DaemonRpcError::new(
                "E_EVIDENCE_ARCHIVE_UNAVAILABLE",
                format!("归档临时文件创建失败 {tmp_name}: {e}"),
            )
        })?;
    let write_result = file
        .write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| {
            DaemonRpcError::new(
                "E_EVIDENCE_ARCHIVE_UNAVAILABLE",
                format!("归档临时文件写入失败 {tmp_name}: {e}"),
            )
        });
    drop(file);
    if let Err(e) = write_result {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    match std::fs::hard_link(&tmp_path, &archive_abs) {
        Ok(()) => {
            let _ = std::fs::remove_file(&tmp_path);
            Ok(())
        }
        // 目标在本函数 exists 检查之后被并发创建：验真同内容 → 复用；
        // 异内容 → 冲突并保留现有对象（不覆盖）。
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = std::fs::remove_file(&tmp_path);
            if r2_archive_object_matches(root, archive_rel, &actual, bytes) {
                Ok(())
            } else {
                Err(r2_archive_conflict_error(
                    archive_rel,
                    &actual,
                    "并发发布窗口内出现异内容对象（不可覆盖，现有对象原样保留）",
                ))
            }
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            Err(DaemonRpcError::new(
                "E_EVIDENCE_ARCHIVE_UNAVAILABLE",
                format!("归档原子发布失败 {archive_rel}: {e}"),
            ))
        }
    }
}

/// R2：验真已存在归档对象与本次字节是否同内容——尺寸预检（尺寸不同直接判
/// 异内容，避免无界读）+ R1 有界读约定（最多限额+1 字节）逐字节比对。
/// 读取失败（不可读/超限/逃逸/并发删除）视同不同内容：fail-closed，不覆盖。
fn r2_archive_object_matches(
    root: &std::path::Path,
    archive_rel: &str,
    actual_sha: &str,
    bytes: &[u8],
) -> bool {
    let archive_abs = root.join(archive_rel);
    let same_size = std::fs::metadata(&archive_abs)
        .map(|m| m.len() == bytes.len() as u64)
        .unwrap_or(false);
    if !same_size {
        return false;
    }
    let archive_ref = EvidenceRef {
        origin: "archive_orphan_check".to_string(),
        path: archive_rel.to_string(),
        sha256: actual_sha.to_string(),
    };
    matches!(read_evidence_bytes(root, &archive_ref), Ok(existing) if existing.as_slice() == bytes)
}

/// R2：归档冲突结构化拒绝（统一错误码与可审计信息；不携带任何删除动作）。
fn r2_archive_conflict_error(archive_rel: &str, actual_sha: &str, why: &str) -> DaemonRpcError {
    DaemonRpcError::new(
        "E_EVIDENCE_ARCHIVE_CONFLICT",
        format!(
            "归档冲突：{archive_rel} {why}；本次校验 sha256:{actual_sha}；\
             归档受控不可覆盖，现有对象原样保留，整体拒绝、无部分事件"
        ),
    )
}

/// R2 核心：校验 + 钉扎 + 归档单条证据（含归属与幂等复用）。
///
/// 流程：声明路径/哈希规范化（含裸名拒绝）→ R1 读约定（词法/可信根
/// canonicalize/解析/逃逸检查/有界读）→ 实际字节 SHA256 与声明比对 →
/// canonical 绝对路径查钉扎账本（幂等/漂移/别名判定）→ 版本号追加（首钉
/// v1 或显式追加 v{n+1}）→ 归档副本受控发布 → 钉扎事件同事务落账。
/// 同路径同哈希 → 字节与归档复用 + 另写本次归属记录（不新建版本）。
/// 返回（本次生效版本记录, 是否复用已钉扎字节）。
#[allow(clippy::too_many_arguments)]
fn r2_validate_and_pin_evidence(
    store: &TaskCollabStore,
    tx: &Transaction<'_>,
    task_id: &str,
    activation: &R2GateActivation,
    declared_path_raw: &str,
    declared_hash_raw: &str,
    role: &str,
    round: &str,
    origin: &str,
    revision: Option<(String, String)>,
    step_id: &str,
    request_id: &str,
    owner_key: &str,
    ts: f64,
) -> Result<(R2EvidenceRevision, bool), DaemonRpcError> {
    let declared_path = r2_normalize_declared_path(declared_path_raw)?;
    let declared_hash = normalize_declared_sha256(declared_hash_raw)?;
    let evidence_ref = EvidenceRef {
        origin: origin.to_string(),
        path: declared_path.clone(),
        sha256: declared_hash,
    };
    // R1 读约定 + 实际字节复算（有界读一次，字节同时用于归档）
    let bytes = read_evidence_bytes(&activation.root, &evidence_ref)?;
    let actual = sha256_hex(&bytes);
    if actual != evidence_ref.sha256 {
        return Err(DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_HASH_MISMATCH",
            format!(
                "证据 {} 声明哈希与实际字节不符（声明 {} 实际 {}）",
                declared_path, evidence_ref.sha256, actual
            ),
        ));
    }
    // canonical 绝对路径（read_evidence_bytes 已做逃逸检查，此处取规范化形式）
    let canonical = std::fs::canonicalize(activation.root.join(&declared_path)).map_err(|_| {
        DaemonRpcError::new(
            "E_REVIEW_EVIDENCE_MISSING",
            format!("证据原件不可解析: {declared_path}"),
        )
    })?;
    let canonical_str = canonical.to_string_lossy().to_string();
    let existing = r2_load_revisions(tx, task_id, &canonical_str)?;
    if existing.is_empty() {
        // 显式改版声明指向不存在的钉扎版本：首钉不得携带改版声明（fail-closed）
        if revision.is_some() {
            return Err(DaemonRpcError::new(
                "E_EVIDENCE_DRIFT_REJECTED",
                format!(
                    "显式改版拒绝：{declared_path} 无任何钉扎版本，previous_sha256 声明无对应对象；\
                     改版只能对已钉扎版本显式追加"
                ),
            ));
        }
        // 首钉 v1：累计配额检查（提交事务内）→ 归档 → 钉扎事件
        r2_check_task_total_quota(tx, task_id, bytes.len() as u64)?;
        let archive_rel =
            format!("{R2_EVIDENCE_ARCHIVE_DIR}/{task_id}/v1/{declared_path}");
        let rev = R2EvidenceRevision {
            version: 1,
            workspace_id: activation.workspace_id,
            archive_root: activation.root.to_string_lossy().to_string(),
            declared_path: declared_path.clone(),
            absolute_path: canonical_str,
            archive_path: archive_rel,
            sha256: actual,
            role: role.to_string(),
            round: round.to_string(),
            origin: origin.to_string(),
        };
        r2_archive_bytes(tx, task_id, &activation.root, &rev.archive_path, &bytes)?;
        r2_insert_evidence_pin_event(store, tx, task_id, &rev, None, None, owner_key, ts)?;
        return Ok((rev, false));
    }
    let latest = existing
        .last()
        .ok_or_else(|| DaemonRpcError::internal_error("R2 钉扎版本账本为空"))?;
    if latest.declared_path != declared_path {
        return Err(DaemonRpcError::new(
            "E_EVIDENCE_PATH_ALIAS_REJECTED",
            format!(
                "路径别名拒绝：{declared_path} 与已钉扎 {} 指向同一文件（{canonical_str}）\
                 但声明形式不同",
                latest.declared_path
            ),
        ));
    }
    if latest.sha256 == actual {
        // 幂等（S-3）：同路径同版同哈希——字节与归档复用，不新建版本、不重复
        // 归档；必须另写本次归属记录（不沿用首个提交人身份），随后由调用方
        // 按本次引用背书 envelope。
        r2_insert_evidence_attribution_event(
            store,
            tx,
            task_id,
            latest,
            role,
            round,
            origin,
            step_id,
            request_id,
            owner_key,
            ts,
        )?;
        return Ok((latest.clone(), true));
    }
    // 同版异哈希：仅显式改版声明（previous_sha256 匹配当前钉扎）可追加
    let Some((reason, previous)) = &revision else {
        return Err(DaemonRpcError::new(
            "E_EVIDENCE_DRIFT_REJECTED",
            format!(
                "证据漂移拒绝：{declared_path} 已钉扎 v{}（sha256:{}），\
                 当前实际 sha256:{actual}，且无显式改版声明；\
                 同名覆盖或只改声明无效",
                latest.version, latest.sha256
            ),
        ));
    };
    if *previous != latest.sha256 {
        return Err(DaemonRpcError::new(
            "E_EVIDENCE_DRIFT_REJECTED",
            format!(
                "显式改版拒绝：previous_sha256 {previous} 与当前钉扎版本 \
                 sha256 {} 不一致",
                latest.sha256
            ),
        ));
    }
    let version = latest.version + 1;
    r2_check_task_total_quota(tx, task_id, bytes.len() as u64)?;
    let archive_rel = format!(
        "{R2_EVIDENCE_ARCHIVE_DIR}/{task_id}/v{version}/{declared_path}"
    );
    let rev = R2EvidenceRevision {
        version,
        workspace_id: activation.workspace_id,
        archive_root: activation.root.to_string_lossy().to_string(),
        declared_path: declared_path.clone(),
        absolute_path: canonical_str,
        archive_path: archive_rel,
        sha256: actual,
        role: role.to_string(),
        round: round.to_string(),
        origin: origin.to_string(),
    };
    r2_archive_bytes(tx, task_id, &activation.root, &rev.archive_path, &bytes)?;
    r2_insert_evidence_pin_event(
        store,
        tx,
        task_id,
        &rev,
        Some(latest.sha256.as_str()),
        Some(reason.as_str()),
        owner_key,
    ts,
    )?;
    Ok((rev, false))
}

/// R2（report 路径）：进入 review 的 report 证据钉扎。next_status != "review"
/// → Ok(None)；界线前 report grace（report 自身不建立界线，legacy 零变化）；
/// 激活后裸名拒绝→归属→钉扎→归档全在本模块内，gate 相在任何写入前。
/// 返回 PreparedEvidence（envelope 填充 + 提交前复验两方法）。
#[allow(clippy::too_many_arguments)]
pub(super) fn pin_report_evidence(
    store: &TaskCollabStore,
    tx: &Transaction<'_>,
    task_id: &str,
    params: &Value,
    evidence_path: &str,
    evidence_hash: &str,
    round_role: &str,
    report_request_id: &str,
    next_status: &str,
    owner_key: &str,
    ts: f64,
) -> Result<Option<PreparedEvidence>, DaemonRpcError> {
    if next_status != "review" {
        return Ok(None);
    }
    let Some(activation) = r2_evidence_gate_activation(tx, task_id, "report", Some(ts))?
    else {
        return Ok(None);
    };
    let revision = r2_parse_evidence_revision(params)?;
    let step_id = params
        .get("step_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let (rev, reused) = r2_validate_and_pin_evidence(
        store,
        tx,
        task_id,
        &activation,
        evidence_path,
        evidence_hash,
        round_role,
        report_request_id,
        "report",
        revision,
        step_id,
        report_request_id,
        owner_key,
        ts,
    )?;
    Ok(Some(PreparedEvidence {
        refs: vec![EvidenceRef {
            origin: "report".to_string(),
            path: rev.declared_path.clone(),
            sha256: rev.sha256.clone(),
        }],
        gate_hashes: vec![rev.sha256.clone()],
        activation,
        revision: rev,
        reused,
    }))
}

/// R2（handoff 路径）：正式链交接证据钉扎。调用前提：重放识别已在 handler
/// 更早处完成（语义 4，重放不得进入本函数）。outcome 白名单过滤→轮次起点
/// →activation→裸名拒绝→版本判定（复用走归属记录）→归档→pin 事件。
/// 整改类 outcome（reviewer_blocked/adjudicator_returned）不门禁。
#[allow(clippy::too_many_arguments)]
pub(super) fn pin_handoff_evidence(
    store: &TaskCollabStore,
    tx: &Transaction<'_>,
    task_id: &str,
    params: &Value,
    outcome: &str,
    evidence_path: &str,
    evidence_hash: &str,
    from_role: &str,
    request_id: &str,
    report_request_id: &str,
    pass_verdict_id: Option<&str>,
    owner_key: &str,
    ts: f64,
) -> Result<Option<PreparedEvidence>, DaemonRpcError> {
    if !matches!(
        outcome,
        "executor_ready_for_review" | "reviewer_pass" | "adjudicator_accepted"
    ) {
        return Ok(None);
    }
    let round_ts = r2_round_start_ts(
        tx,
        task_id,
        outcome,
        report_request_id,
        pass_verdict_id,
    )?;
    let Some(activation) = r2_evidence_gate_activation(tx, task_id, outcome, round_ts)? else {
        return Ok(None);
    };
    let revision = r2_parse_evidence_revision(params)?;
    let step_id = params
        .get("step_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let (rev, reused) = r2_validate_and_pin_evidence(
        store,
        tx,
        task_id,
        &activation,
        evidence_path,
        evidence_hash,
        from_role,
        request_id,
        outcome,
        revision,
        step_id,
        request_id,
        owner_key,
        ts,
    )?;
    Ok(Some(PreparedEvidence {
        refs: vec![EvidenceRef {
            origin: outcome.to_string(),
            path: rev.declared_path.clone(),
            sha256: rev.sha256.clone(),
        }],
        gate_hashes: vec![rev.sha256.clone()],
        activation,
        revision: rev,
        reused,
    }))
}
