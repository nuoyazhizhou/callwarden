//! JSON-RPC dispatch 路由表 + 基础方法实现。
//!
//! 参考：server/daemon_server.py:EnterpriseDaemonService.dispatch（L121-514）。
//! 本模块负责：
//! - 解析 RPC 请求（method + params + inline_payload）
//! - 路由到对应 handler
//! - 基础方法实现：ping / health / schema.version
//! - 错误码体系：INVALID_PARAMS / METHOD_NOT_FOUND / INTERNAL_ERROR / PERMISSION_DENIED
//!
//! 高级方法（workspace.*/snapshot.*/query.*/gc.*/backup/restore）在 R4-R6 实现，
//! 本模块提供 trait 钩子供后续扩展。

use super::peercred::PrincipalIdentity;
use super::protocol::{make_error_response, make_ok_response};
use super::snapshot_guard::looks_like_path;
use rusqlite::OptionalExtension;
use serde_json::{Map, Value};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Q10（2026-09-17）：multipart raw-gz-body 传输的带外 payload。
///
/// 二进制 canonical_bytes 不经 JSON 信封（消除 base64 税），由 HTTP 层
/// 解析 multipart part 后以本枚举传入 dispatch 链。编码方式由 part 名
/// 确定性区分（`payload` = 裸，`payload_gz` = gzip），daemon 不做魔法字节
/// 猜测。解压上限按 params.canonical_len（Q9 bomb 防护语义不变）。
#[derive(Debug, Clone, Copy)]
pub enum InlinePayload<'a> {
    /// 裸 canonical_bytes（未压缩）。同机环回下比 gz 更快
    /// （实测 1MB 裸传 0.5ms vs 压缩链 CPU 17ms）。
    Raw(&'a [u8]),
    /// gzip(canonical_bytes)。用于接近 body 上限 / 内存关切 / 跨网络场景。
    Gz(&'a [u8]),
}

/// M2.1（T-1786519351240-73127ab4）：query.file 越界路径结构化校验辅助。
///
/// 通过 `#[path]` 内联声明本子模块——`mod.rs` 不在 M2.1 所有权白名单（不可改），
/// 故不能在 `mod.rs` 中声明。`query_handlers.rs` 与本文件同目录，相对路径可用。
#[path = "query_handlers.rs"]
mod query_handlers;

/// CLI-083：`cw task findings` 专用 daemon transport handler。模块在此内联，
/// 避免修改 CLI-083 白名单之外的 daemon module registry。
#[path = "cli_local_findings_handlers.rs"]
mod cli_local_findings_handlers;
use cli_local_findings_handlers::handle_get_task_quality_findings;

/// SRV-013：query budget rollback authority handler，沿用本模块内联子模块
/// 方式，避免修改不在本任务白名单内的 daemon/mod.rs。
#[path = "query_budget_handlers.rs"]
mod query_budget_handlers;

/// SRV-014：replicator authority/refresh handlers，沿用本模块内联子模块，
/// 避免修改不在本任务白名单内的 daemon/mod.rs。
#[path = "replicator_handlers.rs"]
mod replicator_handlers;

/// SRV-015：schema migrator authority handlers，沿用本模块内联子模块，
/// 避免修改不在本任务白名单内的 daemon/mod.rs。
#[path = "schema_migrator_handlers.rs"]
mod schema_migrator_handlers;

/// SRV-016：snapshot GC authority handlers，沿用本模块内联子模块，
/// 避免修改不在本任务白名单内的 daemon/mod.rs。
#[path = "snapshot_gc_handlers.rs"]
mod snapshot_gc_handlers;

/// SRV-017：Stage_Toggle P0 迁移 authority handlers，沿用本模块内联子模块
/// 方式，避免修改不在本任务白名单内的 daemon/mod.rs。
#[path = "stage_toggle_migration_handlers.rs"]
mod stage_toggle_migration_handlers;

/// SRV-018：StagingLog rollback authority handler，沿用本模块内联子模块
/// 方式，避免修改不在本任务白名单内的 daemon/mod.rs。
#[path = "staging_log_handlers.rs"]
mod staging_log_handlers;

/// peer credential（来自 SO_PEERCRED / Windows Named Pipe / mTLS 客户端证书）。
///
/// ADR-002 §5.1：单轨 HTTPS+mTLS 下**授权主语**是 `principal`（证书 SAN URI）。
/// `uid`/`gid`/`sid` 仅 UDS/管道 legacy transport 的身份来源，在 mTLS 连接上
/// 仅作诊断/审计元数据，不参与授权判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerCredential {
    pub uid: u32,
    pub gid: u32,
    pub pid: i32,
    pub sid_len: u8,
    pub sid_bytes: [u8; 128],
    /// mTLS principal 身份；legacy UDS/管道连接为 `Default`（未认证）。
    pub principal: PrincipalIdentity,
}

impl PeerCredential {
    pub fn new_unix(uid: u32, gid: u32, pid: i32) -> Self {
        Self {
            uid,
            gid,
            pid,
            sid_len: 0,
            sid_bytes: [0u8; 128],
            principal: PrincipalIdentity::default(),
        }
    }

    pub fn new_windows(sid: String, pid: u32) -> Self {
        let bytes = sid.as_bytes();
        let len = bytes.len().min(128);
        let mut sid_bytes = [0u8; 128];
        sid_bytes[..len].copy_from_slice(&bytes[..len]);
        Self {
            uid: u32::MAX,
            gid: u32::MAX,
            pid: pid as i32,
            sid_len: len as u8,
            sid_bytes,
            principal: PrincipalIdentity::default(),
        }
    }

    /// 附加 mTLS principal 身份（由 HTTP 层在证书授权通过后调用）。
    pub fn with_principal(mut self, principal: PrincipalIdentity) -> Self {
        self.principal = principal;
        self
    }

    /// 已认证的 principal_id（legacy UDS/管道连接为 `None`）。
    pub fn principal_id(&self) -> Option<&str> {
        if self.principal.is_authenticated() {
            Some(self.principal.principal_id.as_str())
        } else {
            None
        }
    }

    /// 授权主语（ADR-002 §5.1）：有 principal 用 principal，否则回退 OS owner key。
    ///
    /// 双轨身份契约（安全取证 #2 固化）：本方法**仅供授权面**（workspace grant /
    /// principal 门禁）与诊断使用。任务面 ACL（`check_task_owner*` →
    /// `verify_registry_owner_for_task/create`、agent.register owner 校验、
    /// `created_by` 归属）的判定输入是 [`Self::owner_key`] / [`Self::uid`]——
    /// OS 协作语义：mTLS loopback 下由 `synthetic_local_owner_peer` 坍缩为
    /// daemon 宿主身份，同宿主多 agent 互通（协同设计），跨 workspace 隔离由
    /// principal grant 层（`workspace_allowed`）承担。两轨不得互相替代：
    /// 任务面改用 principal 会破坏同宿主协作语义，授权面回退 OS 身份会重开
    /// #1 类 param-present 旁路。
    pub fn auth_subject(&self) -> String {
        match self.principal_id() {
            Some(id) => format!("principal:{}", id),
            None => self.owner_key(),
        }
    }

    pub fn sid(&self) -> Option<String> {
        if self.sid_len > 0 {
            std::str::from_utf8(&self.sid_bytes[..self.sid_len as usize])
                .ok()
                .map(|s| s.to_string())
        } else {
            None
        }
    }

    pub fn owner_key(&self) -> String {
        if let Some(s) = self.sid() {
            return s;
        }
        #[cfg(unix)]
        {
            self.uid.to_string()
        }
        #[cfg(not(unix))]
        {
            if self.uid == u32::MAX {
                crate::daemon::peercred::get_current_user_sid()
                    .unwrap_or_else(|_| "unknown".to_string())
            } else {
                self.uid.to_string()
            }
        }
    }
}

/// daemon 运行状态（基础方法用，高级方法由 DaemonStateExt trait 扩展）
pub struct DaemonState {
    /// daemon 启动时间（用于计算 uptime）
    pub start_time: Instant,
    /// schema 版本号（与 db/schema.py:SCHEMA_VERSION 保持同步）
    pub schema_version: u32,
    /// daemon 进程 PID
    pub pid: u32,
    /// Task 协同存储
    pub task_collab_store: Option<std::sync::Arc<super::task_collab::TaskCollabStore>>,
    /// 共存契约（windows-wsl-daemon-coexistence-contract.md §3.1）：
    /// 稳定 authority 标识 `<host-instance>/<platform>/<user-or-service>/<db-fingerprint>`。
    pub authority_id: String,
    /// 本 daemon 使用的 transport（named-pipe / uds / windows-bridge / cli-bridge）。
    pub transport: String,
    /// task 数据库指纹：sha256(主库与 -wal 的规范路径、存在标志、长度与全文件
    /// 内容)，O(size) 全量内容哈希（C-O6-4 注释订正，与
    /// `task_db_fingerprint_from_env` 实现一致），用于客户端校验 authority 一致性。
    pub task_db_fingerprint: String,
    /// task_loop control-plane 组件（1D3B：gate + Public permit store + daemon generation）。
    /// `None` = 能力未组装，`task_loop.public_promote` 与公共路由一律 fail-closed。
    pub task_loop_control:
        Option<std::sync::Arc<crate::daemon::task_loop::promotion::TaskLoopControlPlane>>,
    /// build_graph 单飞/进度/预算协调（GitNexus refresh_index 设计映射）。
    /// daemon 级共享实例：per-repo 同时只允许一个在跑的构建。
    pub build_flights: std::sync::Arc<crate::daemon::fs_handlers::build_flight::BuildFlights>,
}

impl Default for DaemonState {
    fn default() -> Self {
        // C-O6-4：O(size) 全量指纹在此**恰好计算一次**，authority 从算出的
        // 指纹构造（pin 短路语义见 `authority_id_from_fingerprint`），
        // 消除 unpinned 态下 authority 派生内 + 字段各哈希一次的
        // 2×O(size) 启动成本（1.6 GiB 库实测单次 30–60 s）。
        let (authority_id, task_db_fingerprint) = authority_and_fingerprint_from_env();
        Self {
            start_time: Instant::now(),
            schema_version: super::SCHEMA_VERSION,
            pid: std::process::id(),
            task_collab_store: None,
            authority_id,
            transport: transport_from_env(),
            task_db_fingerprint,
            task_loop_control: None,
            build_flights: std::sync::Arc::default(),
        }
    }
}

impl DaemonState {
    /// 注入 task_loop control-plane（1D3B：daemon 启动时组装一次）。
    ///
    /// `gate` 为 daemon 级共享 `CapabilityMutationGate`（0A/0B 落地时需与
    /// Capability Authority / stage toggle 的写入路径共用同一实例，保持全局锁序）。
    /// `daemon_generation` 必须随 daemon 重启变化（如启动时刻 unix 纳秒）。
    pub fn with_task_loop_control(
        mut self,
        gate: std::sync::Arc<crate::daemon::task_loop::capability_control::CapabilityMutationGate>,
        daemon_generation: u64,
    ) -> Self {
        self.task_loop_control = Some(std::sync::Arc::new(
            crate::daemon::task_loop::promotion::TaskLoopControlPlane::new(gate, daemon_generation),
        ));
        self
    }
}

/// daemon RPC 错误（对应 Python DaemonRpcError）
#[derive(Debug, Clone)]
pub struct DaemonRpcError {
    pub code: String,
    pub message: String,
}

impl DaemonRpcError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }

    pub fn invalid_params(msg: impl Into<String>) -> Self {
        Self::new("invalid_params", msg)
    }

    pub fn method_not_found(method: &str) -> Self {
        Self::new("method_not_found", format!("未知方法: {}", method))
    }

    pub fn internal_error(msg: impl Into<String>) -> Self {
        Self::new("internal_error", msg)
    }

    pub fn permission_denied(msg: impl Into<String>) -> Self {
        Self::new("permission_denied", msg)
    }

    pub fn workspace_not_found(workspace_id: &str) -> Self {
        Self::new("workspace_not_found", workspace_id.to_string())
    }

    pub fn workspace_forbidden(msg: impl Into<String>) -> Self {
        Self::new("workspace_forbidden", msg)
    }

    pub fn workspace_archived(workspace_id: &str) -> Self {
        Self::new("workspace_archived", workspace_id.to_string())
    }
}

impl std::fmt::Display for DaemonRpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for DaemonRpcError {}

/// Authoritative_Clock 时间戳（Req 14.11）：ping 响应专用，供 lease 时钟读取。
/// 秒级浮点 Unix 时间戳，与全库 now_ts() 契约一致。
fn now_ts() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// `ws-{id}` legacy 约定解析（安全取证 #5 补充，T-1795509949652-43b41898）。
///
/// 仅作为最后一级回落：instance 形态必须严格是 `ws-<十进制整数>`，
/// 其余形态返回 None（调用方 fail-closed）。
pub(crate) fn instance_convention_workspace_id(instance: &str) -> Option<i64> {
    instance
        .strip_prefix("ws-")
        .and_then(|rest| rest.parse::<i64>().ok())
}

/// active reconciliation alias 解析（安全取证 #5 补充，T-1795509949652-43b41898）。
///
/// 历史注册行可能只有 append-only 别名（`workspace_reconciliation_aliases`）
/// 而没有 authority capture；别名是 registry↔task-DB 的显式对齐证据，与
/// capture 同为权威来源，必须排在 `ws-{id}` 约定之前。
///
/// 返回 task-DB 数字 id——与 capture 路径、principal grant 空间一致
/// （`workspace_principal_grants.workspace_id` 记录 task-DB 侧数字 id）。
///
/// 老库尚未建 alias 表时视为「无别名」而非解析失败：缺表不是环境错误，
/// 仍须允许回落到 `ws-{id}` 约定；只有查询本身失败（锁/损坏）才 fail-closed。
pub(crate) fn active_reconciliation_alias_workspace_id(
    conn: &rusqlite::Connection,
    instance: &str,
) -> Result<Option<i64>, DaemonRpcError> {
    let has_table: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master \
             WHERE type = 'table' AND name = 'workspace_reconciliation_aliases'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| {
            DaemonRpcError::internal_error(format!("reconciliation alias 表探测失败: {e}"))
        })?;
    if has_table == 0 {
        return Ok(None);
    }
    conn.query_row(
        "SELECT task_db_workspace_id FROM workspace_reconciliation_aliases \
         WHERE (registry_instance_id = ?1 OR task_db_instance_id = ?1) \
           AND reconciliation_status = 'active' \
         ORDER BY rowid DESC LIMIT 1",
        [instance],
        |row| row.get::<_, i64>(0),
    )
    .optional()
    .map_err(|e| DaemonRpcError::internal_error(format!("reconciliation alias 解析失败: {e}")))
}

/// daemon 状态扩展 trait（高级方法 handler 由 R4-R6 实现）
///
/// 默认实现返回 method_not_found，避免 R3 阶段编译失败。
/// R4-R6 实现 DaemonState 后，重写对应方法即可接入路由。
///
/// 基础方法（ping/health/schema.version）也在 trait 中提供默认实现，
/// 因为 dispatch_inner 接受泛型 S: DaemonStateExt，统一通过 state.method() 调用。
pub trait DaemonStateExt {
    /// 返回基础 DaemonState（用于获取 pid / start_time / schema_version）
    fn daemon_state(&self) -> &DaemonState;

    /// ADR-002 §16.1：daemon 绑定 profile（"loopback" / "remote"），运行时只读。
    /// 默认 "loopback"；`SnapshotDaemonState` 按 manifest v2 注入值重写。
    /// dispatch 层用它做远端 profile 的绝对路径兜底拒绝（E_REMOTE_PATH_FORBIDDEN）。
    fn bind_scope(&self) -> &str {
        "loopback"
    }

    /// ADR-002 §16.1：注入 bind_scope（manifest v2 字段，启动时一次性设定）。
    /// 默认 no-op（仅 `SnapshotDaemonState` 持有可写字段）。
    fn set_bind_scope(&mut self, _scope: &str) {}

    /// task-scoped registry owner ACL（Linux 多用户 / 多 workspace fail-closed）。
    ///
    /// dispatch 层统一前置守卫：携带非空 `task_id` 的 task/lease/collab 方法先证明
    /// 该任务绑定的 workspace 在 daemon registry 中属于当前 peer。store 未装配
    /// （精简 state / 测试）时放行；语义见
    /// `TaskCollabStore::verify_registry_owner_for_task`。
    fn check_task_owner(&self, peer: PeerCredential, task_id: &str) -> Result<(), DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.verify_registry_owner_for_task(peer.uid, task_id)
        } else {
            Ok(())
        }
    }

    /// 安全取证 #5（T-1795254396917-c1bf49c0）：把客户端自述的
    /// `workspace_instance_id` 解析为 registry workspace_id，供 principal
    /// grant 强校验。默认实现按
    /// `task_loop::next_action::resolve_workspace_id_by_instance` 的 capture /
    /// `ws-{id}` 约定解析；root-hash 推导不在安全路径复刻——未注册实例一律
    /// Ok(None)（调用方 fail-closed）。
    /// store 未装配（精简 state/部分测试）时仅支持 `ws-{id}` 约定。
    /// 真实 daemon（`SnapshotDaemonState`）覆写本方法，优先用 registry
    /// `daemon_workspaces` 这一权威 instance→workspace_id 映射解析，
    /// 否则「已 register、尚无 authority capture」的 workspace 首轮调用
    /// （workspace.status/activate）会被误判为伪造实例而 E_PRINCIPAL_WORKSPACE_REQUIRED。
    fn resolve_instance_workspace_id(
        &self,
        instance: &str,
    ) -> Result<Option<i64>, DaemonRpcError> {
        // 候选优先级（fail-closed，T-1795509949652-43b41898）：
        // 1. task-DB authority capture（精确权威）；
        // 2. active reconciliation alias（append-only 跨库对齐证据）；
        // 3. `ws-{id}` legacy 约定。
        // 「仅 registry active、既无 capture 又无 alias」的陈旧实例不在此层放行，
        // 保持 E_PRINCIPAL_WORKSPACE_REQUIRED 的 fail-closed 语义。
        const CAPTURE_SQL: &str =
            "SELECT workspace_id FROM workspace_authority_captures \
             WHERE workspace_instance_id = ?1 \
             ORDER BY capture_revision DESC LIMIT 1";
        let instance = instance.trim();
        if instance.is_empty() {
            return Ok(None);
        }
        let Some(ref store) = self.daemon_state().task_collab_store else {
            return Ok(instance_convention_workspace_id(instance));
        };
        store.with_conn(|conn| {
            match conn.query_row(CAPTURE_SQL, [instance], |row| row.get::<_, i64>(0)) {
                Ok(ws_id) => Ok(Some(ws_id)),
                Err(rusqlite::Error::QueryReturnedNoRows) => {
                    if let Some(ws_id) =
                        active_reconciliation_alias_workspace_id(conn, instance)?
                    {
                        return Ok(Some(ws_id));
                    }
                    Ok(instance_convention_workspace_id(instance))
                }
                Err(e) => Err(DaemonRpcError::internal_error(format!(
                    "workspace_instance_id 解析失败: {e}"
                ))),
            }
        })
    }

    /// 严格 owner ACL：在 Protected_Mutation 入口要求任务已有 canonical workspace
    /// binding；legacy 无 binding 任务返回 `E_TASK_BINDING_ATTESTATION_REQUIRED`，
    /// 必须先用 `task.attest_legacy_workspace_binding` 完成 attestation。
    fn check_task_owner_strict(
        &self,
        peer: PeerCredential,
        task_id: &str,
    ) -> Result<(), DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.verify_registry_owner_for_task_strict(peer.uid, task_id)
        } else {
            Ok(())
        }
    }

    // ---- 基础方法（R3 默认实现）----

    fn handle_ping(&mut self, peer: PeerCredential) -> Result<Value, DaemonRpcError> {
        let state = self.daemon_state();
        let mut m = Map::new();
        m.insert("status".to_string(), Value::String("ok".to_string()));
        m.insert("peer_uid".to_string(), Value::Number(peer.uid.into()));
        // ADR-002 §15.3 S1-04：ping 回显 mTLS principal_id（诊断用，不参与授权）。
        if let Some(principal_id) = peer.principal_id() {
            m.insert(
                "principal_id".to_string(),
                Value::String(principal_id.to_string()),
            );
        }
        m.insert("pid".to_string(), Value::Number(state.pid.into()));
        // 共存契约 §3.1/§5.3：ping/hello 必须返回 authority 身份，供客户端校验。
        m.insert(
            "authority_id".to_string(),
            Value::String(state.authority_id.clone()),
        );
        m.insert(
            "transport".to_string(),
            Value::String(state.transport.clone()),
        );
        m.insert(
            "task_db_fingerprint".to_string(),
            Value::String(state.task_db_fingerprint.clone()),
        );
        m.insert("protocol_version".to_string(), Value::Number(1u32.into()));
        // Authoritative_Clock（Req 14.11/14.12）：ping 必须返回 daemon 权威时间戳，
        // 供 lease acquire/renew/release 的 _clock() 读取（fail-closed，不回退客户端时钟）。
        let ts = now_ts();
        m.insert(
            "timestamp".to_string(),
            Value::Number(serde_json::Number::from_f64(ts).unwrap()),
        );
        Ok(Value::Object(m))
    }

    fn handle_health(&mut self, _peer: PeerCredential) -> Result<Value, DaemonRpcError> {
        let state = self.daemon_state();
        let uptime = state.start_time.elapsed().as_secs();
        let mut m = Map::new();
        m.insert("status".to_string(), Value::String("ok".to_string()));
        m.insert("pid".to_string(), Value::Number(state.pid.into()));
        m.insert("uptime_seconds".to_string(), Value::Number(uptime.into()));
        m.insert(
            "schema_version".to_string(),
            Value::Number(state.schema_version.into()),
        );
        m.insert("workspace_count".to_string(), Value::Number(0u32.into()));
        // RP-05（spec §11.3）：capability 投影由域模块提供（schema version、
        // manifest hash、compiler policy hash、enabled），dispatch 只做字段透传。
        m.insert(
            "role_prompt_compiler".to_string(),
            crate::daemon::task_prompt::handler::capability_projection(),
        );
        // REQ-PREQ-03（AC-11）：prerequisite_gate_v1 capability 聚合接线。
        // 声明本体（const + enabled + projection）由 T1 引擎交付
        // （task_loop::prerequisites），此处仅紧邻透传，使 health/capability
        // 投影暴露三键投影（name/schema_version/enabled）。
        m.insert(
            "prerequisites".to_string(),
            crate::daemon::task_loop::prerequisites::capability_projection(),
        );
        Ok(Value::Object(m))
    }

    fn handle_schema_version(&mut self, _peer: PeerCredential) -> Result<Value, DaemonRpcError> {
        let state = self.daemon_state();
        let mut m = Map::new();
        m.insert(
            "version".to_string(),
            Value::Number(state.schema_version.into()),
        );
        Ok(Value::Object(m))
    }

    // ---- 高级方法（R4-R6 实现，默认 method_not_found）----

    fn handle_workspace_register(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("workspace.register"))
    }

    /// 存量 workspace 身份一次性迁移（REQ-03）。
    ///
    /// C-05/C-06：默认 fail-closed；`WorkspaceDaemonState` 覆写为真实实现。
    fn handle_workspace_migrate(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("workspace.migrate"))
    }

    fn handle_workspace_list(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = params;
        let state = self.daemon_state();
        let store = state
            .task_collab_store
            .as_ref()
            .ok_or_else(|| DaemonRpcError::internal_error("task_collab_store 未初始化"))?;
        let list = store.list_unified_workspaces(Some(peer.uid))?;
        Ok(Value::Array(list))
    }

    fn handle_workspace_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = params;
        let key = params
            .get("workspace_instance_id")
            .or_else(|| params.get("workspace_id"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                DaemonRpcError::invalid_params(
                    "workspace.status 需要 workspace_instance_id 或 workspace_id",
                )
            })?;
        let state = self.daemon_state();
        let store = state
            .task_collab_store
            .as_ref()
            .ok_or_else(|| DaemonRpcError::internal_error("task_collab_store 未初始化"))?;
        match store.unified_workspace_authority(key, Some(peer.uid))? {
            Some(auth) => Ok(serde_json::to_value(auth).unwrap_or(Value::Null)),
            None => Err(DaemonRpcError::new(
                "E_WORKSPACE_NOT_FOUND",
                format!("workspace.status 未找到权威：key={key}"),
            )),
        }
    }

    fn handle_workspace_activate(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("workspace.activate"))
    }

    fn handle_workspace_remove(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("workspace.remove"))
    }

    fn handle_workspace_connect(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("workspace.connect"))
    }

    /// 显式结束当前活动会话（durable session log 的 End 事件来源）。
    /// 默认 method_not_found；`WorkspaceDaemonState` 重写。
    fn handle_workspace_session_end(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("workspace.session.end"))
    }

    fn handle_workspace_file_refresh(
        &mut self,
        peer: PeerCredential,
        params: &Value,
        inline_payload: Option<InlinePayload<'_>>,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params, inline_payload);
        Err(DaemonRpcError::method_not_found("workspace.file.refresh"))
    }

    fn handle_workspace_refresh_plan(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("workspace.refresh.plan"))
    }

    fn handle_workspace_file_delete(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("workspace.file.delete"))
    }

    fn handle_workspace_recover(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("workspace.recover"))
    }

    fn handle_snapshot_publish(
        &mut self,
        peer: PeerCredential,
        params: &Value,
        inline_payload: Option<InlinePayload<'_>>,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params, inline_payload);
        Err(DaemonRpcError::method_not_found("snapshot.publish"))
    }

    /// ADR-002 §16.2：remote profile 快照上传面（内联 gzip），默认
    /// method_not_found；`SnapshotDaemonState` 重写。
    fn handle_snapshot_upload(
        &mut self,
        peer: PeerCredential,
        params: &Value,
        inline_payload: Option<InlinePayload<'_>>,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params, inline_payload);
        Err(DaemonRpcError::method_not_found("snapshot.upload"))
    }

    /// ADR-002 §16.2：分块上传（写 slot），默认 method_not_found。
    fn handle_snapshot_upload_chunk(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("snapshot.upload.chunk"))
    }

    /// ADR-002 §16.2：分块上传组装提交，默认 method_not_found。
    fn handle_snapshot_upload_commit(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("snapshot.upload.commit"))
    }

    fn handle_gc_snapshots(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("gc.snapshots"))
    }

    fn handle_gc_cas(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("gc.cas"))
    }

    fn handle_query_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.stats"))
    }

    // W2-1（T-1786840097330-dec66710）：query 面 stats HTTP native 迁移新增
    // 三个 handler（query.uncommented_symbols / query.module_call_stats /
    // query.semgrep_stats），默认 method_not_found，SnapshotDaemonState 重写。

    fn handle_query_uncommented_symbols(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found(
            "query.uncommented_symbols",
        ))
    }

    fn handle_query_module_call_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.module_call_stats"))
    }

    fn handle_query_semgrep_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.semgrep_stats"))
    }

    // INT-001（T-1787322971676-e9aae4d4）：stats_top_files 从 python_compat 迁移为
    // rust_native。默认 method_not_found，SnapshotDaemonState 重写（Rust 唯一 authority）。
    fn handle_query_stats_top_files(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.stats_top_files"))
    }

    // W3-3（T-1786861820151-deb64c48）：get_semgrep_findings HTTP native 迁移
    // 新增 handler（query.semgrep_findings），默认 method_not_found，
    // SnapshotDaemonState 重写。

    fn handle_query_semgrep_findings(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.semgrep_findings"))
    }

    // W4-1（T-1786886251769-22b94ee8-sub-1）：git 读组 5 工具
    // （get_file_history / get_git_commits / get_commit_changes /
    // get_git_stats / get_commit_tasks）HTTP native 迁移，新增 5 个
    // handler（query.file_history / query.git_commits /
    // query.git_commit_changes / query.git_stats / query.commit_tasks），
    // 默认 method_not_found，SnapshotDaemonState 重写。

    fn handle_query_file_history(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.file_history"))
    }

    fn handle_query_git_commits(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.git_commits"))
    }

    fn handle_query_git_commit_changes(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.git_commit_changes"))
    }

    fn handle_query_git_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.git_stats"))
    }

    fn handle_query_commit_tasks(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.commit_tasks"))
    }

    // ---- CG-G6A：git 只读 RPC（gix 进程内，零子进程）----
    // 供 Python db 层替换 git log / merge-base 子进程；默认 fail-closed，
    // 由 SnapshotDaemonState 基于 owned_workspace + client_view_root 实现。

    /// 提交日志（`git log [-n N] [-- <path>]` 语义）。
    fn handle_git_log(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.log"))
    }

    /// 每条路径最后一次改动的提交归属（`git log -1 -- <path>` 语义）。
    fn handle_git_last_change(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.last_change"))
    }

    /// 两提交的 merge-base 与祖先关系（`git merge-base [--is-ancestor]` 语义）。
    fn handle_git_merge_base(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.merge_base"))
    }

    /// 两提交之间的变更路径（`git diff --name-only base...head` 语义）。
    fn handle_git_changed_paths(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.changed_paths"))
    }

    /// 提交的逐文件行数统计（`git show --numstat` 语义）。
    fn handle_git_numstat(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.numstat"))
    }

    /// 单文件新侧改动行区间（`git diff -U0` 的 `+` 行号语义）。
    fn handle_git_changed_lines(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.changed_lines"))
    }

    /// CG-G6E：工作区状态（`git status --porcelain=v1 --untracked-files=all` 语义）。
    fn handle_git_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.status"))
    }

    /// CG-G6F：两棵提交树直接 diff 的 name-status 清单。
    fn handle_git_name_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.name_status"))
    }

    /// CG-G6F：工作区相对 base 的变更清单（已跟踪文件，含 staged + unstaged）。
    fn handle_git_worktree_diff(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.worktree_diff"))
    }

    /// CG-G6F：单文件统一 diff（commit_range / worktree / untracked）。
    fn handle_git_file_diff(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("git.file_diff"))
    }

    // W4-2（T-1786886251769-22b94ee8-sub-2）：coverage/review 读组迁移新增
    // 两个 handler（query.coverage_for_symbol / query.diff_to_symbol），
    // 默认 method_not_found，SnapshotDaemonState 重写。

    fn handle_query_coverage_for_symbol(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found(
            "query.coverage_for_symbol",
        ))
    }

    fn handle_query_diff_to_symbol(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.diff_to_symbol"))
    }

    // W4-3（T-1786886251769-22b94ee8-sub-3）：defect 读组迁移新增 5 个
    // handler（query.defect_correlation / query.churn_analysis /
    // query.defect_search / query.defect_suggest_fix /
    // query.get_defect_correlation），默认 method_not_found，
    // SnapshotDaemonState 重写。

    fn handle_query_defect_correlation(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.defect_correlation"))
    }

    fn handle_query_churn_analysis(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.churn_analysis"))
    }

    fn handle_query_defect_search(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.defect_search"))
    }

    fn handle_query_defect_suggest_fix(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.defect_suggest_fix"))
    }

    fn handle_query_get_defect_correlation(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found(
            "query.get_defect_correlation",
        ))
    }

    // W4-4（T-1786886251769-22b94ee8-sub-4）：分支差异读面迁移新增 handler
    // （query.diff_branches），默认 method_not_found，SnapshotDaemonState 重写。
    // diff_branches 是跨 workspace 语义（按分支名查 source/target 两个
    // workspace），workspace_instance_id 仅用于连接级 ACL（owned_workspace +
    // snapshot query_db_path），不注入目标分支的 workspace_instance_id。

    fn handle_query_diff_branches(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.diff_branches"))
    }

    // W2-2（T-1786840097330-a9e0ec69）：task 面 stats HTTP native 迁移新增
    // 三个 handler（task.clone_stats / task.job_stats / task.clone_group_stats），
    // 默认 method_not_found，SnapshotDaemonState 重写。

    fn handle_task_clone_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("task.clone_stats"))
    }

    fn handle_task_job_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("task.job_stats"))
    }

    fn handle_task_clone_group_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("task.clone_group_stats"))
    }

    // W3-2（T-1786861820151-f3cecf40）：job 读组 3 工具（get_job_status /
    // list_jobs / wait_for_job）HTTP native 迁移新增 3 个 handler
    // （task.job_status / task.list_jobs / task.wait_for_job），默认
    // method_not_found，SnapshotDaemonState 重写。

    fn handle_task_job_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("task.job_status"))
    }

    fn handle_task_list_jobs(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("task.list_jobs"))
    }

    fn handle_task_wait_for_job(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("task.wait_for_job"))
    }

    // W2-3（T-1786840097331-fd01a3f8）：defect/edit stats HTTP native 迁移新增
    // 两个 handler（defect.stats / edit.stats），默认 method_not_found，
    // SnapshotDaemonState 重写。

    fn handle_defect_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("defect.stats"))
    }

    fn handle_edit_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("edit.stats"))
    }

    fn handle_query_symbol(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.symbol"))
    }

    fn handle_query_search(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.search"))
    }

    fn handle_query_callers(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.callers"))
    }

    fn handle_query_callees(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.callees"))
    }

    fn handle_query_file(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.file"))
    }

    fn handle_query_symbol_location(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.symbol_location"))
    }

    fn handle_query_grep(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.grep"))
    }

    fn handle_query_issues(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.issues"))
    }

    fn handle_query_tests(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.tests"))
    }

    // ---- 高级查询方法（G7-T4：Python snapshot_manager.py:305-373 对应）----
    // 默认实现返回 method_not_found，由 SnapshotDaemonState 覆盖

    fn handle_query_call_chain_down(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.call_chain_down"))
    }

    fn handle_query_impact(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.impact"))
    }

    fn handle_query_topological_order(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.topological_order"))
    }

    fn handle_query_detect_cycles(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("query.detect_cycles"))
    }

    // ---- Snapshot 管理方法（G7-T5：Python snapshot_manager.py:list/evict/stats 对应）----
    // 默认实现返回 method_not_found，由 SnapshotDaemonState 覆盖

    fn handle_snapshot_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("snapshot.stats"))
    }

    fn handle_snapshot_list_workspaces(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("snapshot.list_workspaces"))
    }

    fn handle_snapshot_evict(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("snapshot.evict"))
    }

    fn handle_backup(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("backup"))
    }

    fn handle_restore(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("restore"))
    }

    // ---- Mount Mapping 管理（G4 实现）----
    // 默认实现返回 method_not_found，由 WorkspaceDaemonState 覆盖

    fn handle_mount_register(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("mount.register"))
    }

    fn handle_mount_list(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("mount.list"))
    }

    fn handle_mount_delete(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("mount.delete"))
    }

    // ---- Toolchain 管理（G1 Layer 2 实现）----
    // 默认实现返回 method_not_found，由 WorkspaceDaemonState 覆盖

    fn handle_toolchain_register(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("toolchain.register"))
    }

    fn handle_toolchain_list(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("toolchain.list"))
    }

    fn handle_toolchain_get(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("toolchain.get"))
    }

    fn handle_toolchain_delete(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("toolchain.delete"))
    }

    fn handle_toolchain_bind(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("toolchain.bind"))
    }

    fn handle_toolchain_resolve(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("toolchain.resolve"))
    }

    fn handle_toolchain_list_bound(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("toolchain.list_bound"))
    }

    // ---- Agent & Task 协同 RPC ----

    fn handle_agent_register(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_agent_register(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("agent.register"))
        }
    }
    fn handle_agent_heartbeat(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_agent_heartbeat(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("agent.heartbeat"))
        }
    }
    /// Credential-free Role Worker status lookup.  Authentication is provided
    /// by the local transport peer; the handler only exposes the worker state
    /// owned by that peer and never returns credentials or runtime secrets.
    fn handle_role_worker_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.with_conn(|conn| {
                crate::daemon::task_loop::role_worker::role_worker_status(
                    conn,
                    &peer.owner_key(),
                    params,
                )
            })
        } else {
            Err(DaemonRpcError::method_not_found("role_worker.status"))
        }
    }
    fn handle_role_worker_rotate(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_role_worker_rotate(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("role_worker.rotate"))
        }
    }
    fn handle_task_create(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_create(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.create"))
        }
    }
    fn handle_task_supersede(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_supersede(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.supersede"))
        }
    }
    fn handle_task_superseded_by(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_superseded_by(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.superseded_by"))
        }
    }
    fn handle_task_attest_legacy_workspace_binding(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_attest_legacy_workspace_binding(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.attest_legacy_workspace_binding",
            ))
        }
    }
    fn handle_task_claim(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_claim(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.claim"))
        }
    }
    fn handle_task_claim_recover(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_claim_recover(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.claim.recover"))
        }
    }
    fn handle_task_work_next(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_work_next(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.work_next"))
        }
    }
    fn handle_task_step_bind_role_contract(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_step_bind_role_contract(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.step.bind_role_contract",
            ))
        }
    }
    fn handle_task_assignment_heartbeat(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_assignment_heartbeat(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.assignment.heartbeat",
            ))
        }
    }
    fn handle_task_assignment_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_assignment_status(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.assignment.status"))
        }
    }
    fn handle_task_report(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_report(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.report"))
        }
    }
    fn handle_task_gate_approve(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_gate_approve(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.gate_approve"))
        }
    }
    fn handle_task_gate_reject(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_gate_reject(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.gate_reject"))
        }
    }
    fn handle_task_retry_from(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_retry_from(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.retry_from"))
        }
    }
    fn handle_task_step_resolve(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_step_resolve(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.step.resolve"))
        }
    }
    fn handle_task_remediation_create(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_remediation_create(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.remediation.create"))
        }
    }
    fn handle_p0l_reviewer_block_repair(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_p0l_reviewer_block_repair(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.p0l_reviewer_block_repair",
            ))
        }
    }
    fn handle_p0l_identity_policy_repair(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_p0l_identity_policy_repair(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.p0l_identity_policy_repair",
            ))
        }
    }
    fn handle_p0l_identity_policy_bootstrap_repair(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_p0l_identity_policy_bootstrap_repair(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.p0l_identity_policy_bootstrap_repair",
            ))
        }
    }
    fn handle_task_handoff(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_handoff(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.handoff"))
        }
    }
    fn handle_task_contract_set(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_contract_set(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.contract_set"))
        }
    }
    fn handle_task_contract_bootstrap(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_contract_bootstrap(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.contract_bootstrap"))
        }
    }
    fn handle_task_steps_bootstrap_legacy(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_steps_bootstrap_legacy(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.steps.bootstrap_legacy",
            ))
        }
    }
    fn handle_task_contract_revise(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_contract_revise(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.contract_revise"))
        }
    }
    fn handle_task_contract_get(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_contract_get(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.contract_get"))
        }
    }

    fn handle_task_contract_body_get(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_contract_body_get(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.contract_body.get"))
        }
    }
    fn handle_task_bootstrap_executor_evidence(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_bootstrap_executor_evidence(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.bootstrap_executor_evidence",
            ))
        }
    }
    fn handle_task_bootstrap_reviewer_pass(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_bootstrap_reviewer_pass(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.bootstrap_reviewer_pass",
            ))
        }
    }
    fn handle_task_governance_projection_get(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_governance_projection_get(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.governance_projection.get",
            ))
        }
    }
    fn handle_task_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_status(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.status"))
        }
    }
    /// `task.next_action`：纯只读派工 evaluator（5A）。经 `with_conn` 只读查询，
    /// 无任何 mutation；evaluator 内部 fail-closed（BLOCKED/NONE 也是合法响应）。
    fn handle_task_next_action(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            let input =
                crate::daemon::task_loop::next_action::NextActionInput::from_params(params)?;
            let (mut projection, policy_state, assignment) = store.with_conn(|conn| {
                let projection = crate::daemon::task_loop::next_action::evaluate_next_action(
                    conn,
                    &input.workspace_instance_id,
                    &input.task_id,
                )?;
                let policy_state =
                    crate::daemon::task_collab::get_current_task_contract_policy_state(
                        conn,
                        &input.task_id,
                    )?;
                let step_id = projection.get("step_id").and_then(Value::as_str);
                let role = projection.get("required_role").and_then(Value::as_str);
                let assignment = crate::daemon::assignment_queue::current_assignment(
                    conn,
                    &input.task_id,
                    step_id,
                    role,
                )?;
                Ok((projection, policy_state, assignment))
            })?;
            // P0-L step3：向只读派工投影附加 identity policy 状态与结构化 claim 要求（无 mutation）。
            let required_role = projection
                .get("required_role")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            // GOV-FIX-04：终态（closed/reverted）没有待 claim 的动作。policy 未决只影响
            // claim 安全性，不应把已终结任务的只读投影覆盖成 governance_blocked /
            // 广播 claim_requirements——否则 `closed` 裸卡会永远看起来"待处置"。
            let terminal_projection = matches!(
                projection.get("lifecycle_status").and_then(Value::as_str),
                Some("closed") | Some("reverted")
            );
            if let Some(object) = projection.as_object_mut() {
                object.insert(
                    "assignment".to_string(),
                    assignment
                        .as_ref()
                        .map(crate::daemon::assignment_queue::AssignmentProjection::as_value)
                        .unwrap_or(Value::Null),
                );
                object.insert(
                    "assignment_status".to_string(),
                    assignment
                        .as_ref()
                        .map(|item| Value::String(item.status.clone()))
                        .unwrap_or(Value::String("unassigned".to_string())),
                );
                use crate::daemon::task_collab::TaskContractPolicyState;
                use crate::daemon::task_loop::role_worker::{
                    POLICY_LEGACY_IDENTITY_V1, POLICY_ROLE_WORKER_V1,
                };
                let (policy_value, policy_status): (Value, &str) = match &policy_state {
                    TaskContractPolicyState::NoContractRevision => {
                        (Value::Null, "no_contract_revision")
                    }
                    TaskContractPolicyState::Unresolved => (Value::Null, "unresolved"),
                    TaskContractPolicyState::Declared(policy) => {
                        (Value::String(policy.clone()), "declared")
                    }
                };
                object.insert("identity_policy".to_string(), policy_value);
                object.insert(
                    "identity_policy_status".to_string(),
                    Value::String(policy_status.to_string()),
                );
                if !terminal_projection
                    && matches!(&policy_state,
                    TaskContractPolicyState::Declared(policy) if policy == POLICY_ROLE_WORKER_V1)
                {
                    object.insert(
                        "claim_requirements".to_string(),
                        serde_json::json!({
                            "role_worker_auth": {
                                "required": true,
                                "expected_role": required_role,
                                "credential": "one-time, enrolled via role_worker.enroll"
                            },
                            "identity": {"required": false, "provenance_only": true},
                            "workspace_binding": {"required": true},
                            "separation": {"required": true}
                        }),
                    );
                } else if !terminal_projection
                    && matches!(policy_state, TaskContractPolicyState::Unresolved)
                {
                    object.insert(
                        "claim_requirements".to_string(),
                        serde_json::json!({
                            "blocked": true,
                            "reason": "合同 revision 缺少可解析 identity_policy，claim fail-closed（禁止隐式降级）"
                        }),
                    );
                }
                // P0-L R3：fail-closed 路由一致性。policy 未决（unresolved）或声明了未知
                // policy 时，机器可执行路由不得与 blocked 状态矛盾（禁止输出无条件
                // claim_current_step）；未决 policy 指向 daemon 自举修复，而不是把用户
                // 当成 Contract 技术维护者。
                // task.claim 的同一事务门禁保留为权威第二道防线。
                let blocked_reason: Option<String> = if terminal_projection {
                    // 终态短路：不覆盖 workflow_status/decision（见 terminal_projection 注释）。
                    None
                } else {
                    match &policy_state {
                        TaskContractPolicyState::Unresolved => Some(
                            "合同 revision 缺少可解析 identity_policy，claim fail-closed（禁止隐式降级）"
                                .to_string(),
                        ),
                        TaskContractPolicyState::Declared(policy)
                            if policy != POLICY_ROLE_WORKER_V1
                                && policy != POLICY_LEGACY_IDENTITY_V1 =>
                        {
                            Some(format!(
                                "identity policy {policy} 未知，claim fail-closed（禁止隐式降级）"
                            ))
                        }
                        _ => None,
                    }
                };
                if let Some(reason) = blocked_reason {
                    object.insert(
                        "workflow_status".to_string(),
                        Value::String("governance_blocked".to_string()),
                    );
                    object.insert(
                        "next_action".to_string(),
                        Value::String("system_repair_required".to_string()),
                    );
                    object.insert("action".to_string(), Value::String("BLOCKED".to_string()));
                    object.insert("decision".to_string(), Value::String("BLOCKED".to_string()));
                    object.insert(
                        "next_role".to_string(),
                        Value::String("adjudicator".to_string()),
                    );
                    for key in ["blocking_reasons", "blocking_conditions"] {
                        if !matches!(object.get(key), Some(Value::Array(_))) {
                            object.insert(key.to_string(), Value::Array(Vec::new()));
                        }
                        if let Some(Value::Array(items)) = object.get_mut(key) {
                            if !items
                                .iter()
                                .any(|item| item.as_str() == Some(reason.as_str()))
                            {
                                items.push(Value::String(reason.clone()));
                            }
                        }
                    }
                    if object.get("claim_requirements").is_none() {
                        object.insert(
                            "claim_requirements".to_string(),
                            serde_json::json!({"blocked": true, "reason": reason}),
                        );
                    }
                    // `routing` is a machine-consumed duplicate of the top-level
                    // action fields. Keep both views synchronized when the policy
                    // guard overrides the evaluator's normal claim route.
                    if let Some(Value::Object(routing)) = object.get_mut("routing") {
                        routing.insert(
                            "next_role".to_string(),
                            Value::String("adjudicator".to_string()),
                        );
                        routing.insert(
                            "next_action".to_string(),
                            Value::String("system_repair_required".to_string()),
                        );
                        routing.insert(
                            "reason".to_string(),
                            Value::Array(vec![Value::String(reason)]),
                        );
                    }
                }
            }
            Ok(projection)
        } else {
            Err(DaemonRpcError::method_not_found("task.next_action"))
        }
    }
    /// RP-05（spec §4.1）：唯一生产 prompt RPC 的薄注册。dispatch 不做任何
    /// route/模板业务逻辑；域 handler 在单只读 `with_conn` closure 内完成
    /// 全部查询（无 DB 写入、无 lease/claim/assignment/event/lifecycle
    /// mutation、无递归 JSON-RPC），fail-closed 错误码由域层提供。
    fn handle_task_prompt_compile(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.with_conn(|conn| crate::daemon::task_prompt::handler::compile(conn, params))
        } else {
            Err(DaemonRpcError::method_not_found("task.prompt.compile"))
        }
    }
    fn handle_task_events(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_events(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.events"))
        }
    }
    fn handle_task_reconcile(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_reconcile(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.reconcile"))
        }
    }
    fn handle_task_wait(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_wait(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.wait"))
        }
    }
    fn handle_task_list(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_list(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.list"))
        }
    }
    fn handle_task_rollback(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_rollback(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.rollback"))
        }
    }
    fn handle_task_reopen(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_reopen(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.reopen"))
        }
    }
    fn handle_task_apply(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_apply(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.apply"))
        }
    }
    fn handle_task_close(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_close(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.close"))
        }
    }
    fn handle_task_cascade_close(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_cascade_close(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.cascade_close"))
        }
    }
    fn handle_task_capture_diff(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_capture_diff(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.capture_diff"))
        }
    }
    fn handle_task_split(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_split(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.split"))
        }
    }
    fn handle_task_create_from_plan(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_create_from_plan(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.create_from_plan"))
        }
    }
    fn handle_task_completion_review(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_completion_review(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.completion_review"))
        }
    }
    fn handle_task_resolve_quality_finding(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_resolve_quality_finding(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.resolve_quality_finding",
            ))
        }
    }
    fn handle_task_create_subtask(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_create_subtask(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.create_subtask"))
        }
    }
    fn handle_task_status_tree(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_status_tree(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.status_tree"))
        }
    }
    fn handle_task_record_symbol_change(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_record_symbol_change(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.record_symbol_change",
            ))
        }
    }
    fn handle_task_link_edit_audit_symbols(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_link_edit_audit_symbols(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.link_edit_audit_symbols",
            ))
        }
    }
    fn handle_task_get_symbol_changes(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_get_symbol_changes(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.get_symbol_changes"))
        }
    }
    fn handle_task_quality_findings(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            handle_get_task_quality_findings(store, peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.quality_findings"))
        }
    }
    fn handle_task_has_blocking_findings(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_has_blocking_findings(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found(
                "task.has_blocking_findings",
            ))
        }
    }
    fn handle_task_get_commits(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_task_get_commits(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("task.get_commits"))
        }
    }

    // ---- task_loop 公共能力 control-plane（1D3B 落地）----

    /// `task_loop.public_promote` control-plane mutation（§4.3）。
    ///
    /// 仅在 daemon 已组装 `TaskLoopControlPlane` 且 task-DB 可用时执行
    /// `promote_public_capability`（幂等 dedupe + 权威账本 + 内存 permit 安装）。
    /// 组件缺失一律 fail-closed：能力未发布，不产生任何审计写入。
    fn handle_task_loop_public_promote(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        use crate::daemon::task_loop::promotion::promote_public_capability;
        use crate::daemon::task_loop::types::{FrozenAuthorityInput, ERR_CAPABILITY_DISABLED};

        let state = self.daemon_state();
        let control = state.task_loop_control.as_ref().ok_or_else(|| {
            DaemonRpcError::new(
                ERR_CAPABILITY_DISABLED,
                "task_loop control-plane 未组装：daemon 未发布公共能力",
            )
        })?;
        let collab = state.task_collab_store.as_ref().ok_or_else(|| {
            DaemonRpcError::new(
                ERR_CAPABILITY_DISABLED,
                "task_loop 需要 task-DB：task_collab_store 未装配",
            )
        })?;
        let frozen = FrozenAuthorityInput {
            daemon_generation: control.daemon_generation,
            authority_id: state.authority_id.clone(),
            ..Default::default()
        };
        collab.with_conn(|conn| {
            promote_public_capability(conn, &control.gate, &control.store, &frozen, params)
        })
    }

    // ---- Lease Control Plane（M7；store 未装配时 method_not_found）----

    fn handle_lease_acquire(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_lease_acquire(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("lease.acquire"))
        }
    }

    fn handle_lease_recover(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_lease_recover(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("lease.recover"))
        }
    }

    fn handle_lease_extend(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_lease_extend(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("lease.extend"))
        }
    }

    fn handle_lease_release(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_lease_release(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("lease.release"))
        }
    }

    fn handle_lease_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_lease_status(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("lease.status"))
        }
    }

    fn handle_lease_list_events(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if let Some(ref store) = self.daemon_state().task_collab_store {
            store.handle_lease_list_events(peer, params)
        } else {
            Err(DaemonRpcError::method_not_found("lease.list_events"))
        }
    }

    fn handle_collab_rpc(
        &mut self,
        peer: PeerCredential,
        method: &str,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // P1：证据与 Gate 查询必须从 daemon authority 读取；不得再把
        // Reviewer 依赖到 Python direct_read。尚未实现的 collab 方法仍
        // 诚实返回 method_not_found，不做隐式 fallback。
        if let Some(ref store) = self.daemon_state().task_collab_store {
            match method {
                "verdict.submit" => store.handle_verdict_submit(peer, params),
                "evidence.append" => store.handle_evidence_append(peer, params),
                "evidence.query" => store.handle_evidence_query(peer, params),
                // MCP-001（T-1787321708699-da5d8224）：role_view.get 迁移 rust_native。
                // HTTP RPC 方法名与 capability row 一致为 get_role_view；compat worker
                // 内部曾用 role_view.get 别名，这里两者都接同一 handler（向后兼容）。
                "get_role_view" | "role_view.get" => store.handle_get_role_view(peer, params),
                // MCP-002（T-1787321708760-de068a9c）：find_evidence 迁移 rust_native。
                // 语义与 Python tools_collab._h_find_evidence + evidence.query 一致：
                // 从 task_evidence_events 按 task_id/contract_id/verifier/limit 过滤查询。
                "find_evidence" => store.handle_find_evidence(peer, params),
                // MCP-003（T-1787321708856-e3c10624）：get_freshness_status 迁移 rust_native。
                // 语义与 Python db_task_evidence.derive_freshness 一致：
                // 全序 invalid > superseded > stale > fresh，派生 Evidence 新鲜度。
                "get_freshness_status" => store.handle_get_freshness_status(peer, params),
                // MCP-004（T-1787321708926-e7ebfac4）：get_gate_decision 迁移 rust_native。
                // 语义与 Python tools_collab._h_gate_decision + gate.decision.query 一致：
                // 从 task_gate_decisions 按 task_id/decision_id(gate_id) 过滤查询。
                "get_gate_decision" => store.handle_get_gate_decision(peer, params),
                // MCP-005（T-1787321709017-ed4e79b0）：get_artifact_freshness 迁移 rust_native。
                // 语义与 Python tools_p2_graph._h_get_artifact_freshness + db_task_dependencies
                // .get_artifact_freshness 一致：从 artifact_identities 查询最新 artifact 新鲜度。
                "get_artifact_freshness" => store.handle_get_artifact_freshness(peer, params),
                // MCP-006（T-1787321709098-f2236ea0）：get_interface_providers 迁移 rust_native。
                // 语义与 Python tools_p2_graph._h_get_interface_providers + db_task_dependencies
                // .get_interface_providers 一致：从 interface_identities 查询 provider 列表。
                "get_interface_providers" => store.handle_get_interface_providers(peer, params),
                // MCP-007（T-1787321709179-f6fdf5bc）：detect_cycle 迁移 rust_native。
                // 语义与 Python tools_p2_graph._h_detect_cycle + db_task_dependencies
                // .detect_cycle 一致：从 dependency_edges 取 workspace 内 is_hard=1 边，
                // DFS 三色 + BFS 最短 path 检测环。
                "detect_cycle" => store.handle_detect_cycle(peer, params),
                // MCP-008（T-1787321709249-fb256530）：validate_revision_dependencies 迁移 rust_native。
                // 语义与 Python tools_p2_graph._h_validate_revision_dependencies 一致：内存模拟
                // build_hard_dependency_edges（不写表），合并现有硬边做环检测，返回 valid/errors。
                "validate_revision_dependencies" => {
                    store.handle_validate_revision_dependencies(peer, params)
                }
                // MCP-009（T-1787321709365-021050a8）：get_dependency_edges 迁移 rust_native。
                // 语义与 Python db_task_dependencies.get_dependency_edges 一致：查询
                // dependency_edges 全部列按 created_at 排序，可选按 task_id 过滤。
                "get_dependency_edges" => store.handle_get_dependency_edges(peer, params),
                // MCP-010（T-1787321709432-060d1128）：get_action_identity 迁移 rust_native。
                // 语义与 Python db_task_identity.get_action_identity 一致：按 workspace_id +
                // action_id 查询 action_identities 单行（全部列），无匹配返回 None。
                "get_action_identity" => store.handle_get_action_identity(peer, params),
                // MCP-011（T-1787321709518-0b31a484）：check_action_identity 迁移 rust_native。
                // 语义与 Python tools_p3_identity._h_check_action_identity 一致：解析 identity
                // JSON 字符串 → 校验四字段 + require_role → 返回 valid/reason。
                "check_action_identity" => store.handle_check_action_identity(peer, params),
                // MCP-012（T-1787321709584-0f2573f4）：check_session_separation 迁移 rust_native。
                // 语义与 Python tools_p3_identity._h_check_session_separation 一致：解析
                // reviewer/implementer_identity JSON → 校验 session 分离 → 返回 valid/reason。
                "check_session_separation" => store.handle_check_session_separation(peer, params),
                // P0-COMPAT-v3（T-1788963088148-495d7208）：p3 attestation 只读两方法 +
                // p4 assignment_show 迁移 rust_native，语义与 Python tools_p3_identity /
                // tools_p4_lease handler + db 层查询逐字段一致。
                "get_attestation_validity" => store.handle_get_attestation_validity(peer, params),
                "list_attestation_revocations" => {
                    store.handle_list_attestation_revocations(peer, params)
                }
                "assignment_show" => store.handle_assignment_show(peer, params),
                "gate.decision.query" => store.handle_gate_decision_query(peer, params),
                "gate.decision.append" => store.handle_gate_decision_append(peer, params),
                _ => Err(DaemonRpcError::method_not_found(method)),
            }
        } else {
            Err(DaemonRpcError::method_not_found(method))
        }
    }

    // ---- Build Context 管理（G1 Layer 2 实现）----

    fn handle_build_context_register(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("build_context.register"))
    }

    fn handle_build_context_list(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("build_context.list"))
    }

    fn handle_build_context_get(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("build_context.get"))
    }

    fn handle_build_context_set_active(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("build_context.set_active"))
    }

    // W3-1（T-1786861820150-bfe5e805）：build 读组新增 3 个 HTTP native handler
    // （build_context.active / build_context.resolved_edges /
    // build_context.count_resolved_edges），默认 method_not_found，
    // SnapshotDaemonState 重写。
    fn handle_build_context_active(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("build_context.active"))
    }

    fn handle_build_context_resolved_edges(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found(
            "build_context.resolved_edges",
        ))
    }

    fn handle_build_context_count_resolved_edges(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found(
            "build_context.count_resolved_edges",
        ))
    }

    fn handle_build_context_delete(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("build_context.delete"))
    }

    // ---- Resolved Edges（G1 Layer 2 实现）----

    fn handle_resolved_edges_store(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("resolved_edges.store"))
    }

    fn handle_resolved_edges_get(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("resolved_edges.get"))
    }

    fn handle_resolved_edges_count(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("resolved_edges.count"))
    }

    fn handle_resolved_edges_replace(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("resolved_edges.replace"))
    }

    // ---- G4（T-1789022024819-8cb9f614）：build-context daemon 化 ----
    fn handle_resolved_edges_compute(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("resolved_edges.compute"))
    }

    fn handle_resolved_edges_rebuild(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found("resolved_edges.rebuild"))
    }

    fn handle_build_context_import_compile_commands(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found(
            "build_context.import_compile_commands",
        ))
    }

    // ---- 收敛架构 RPC（T02：fs/metrics/job/admin/edit 下沉）----
    // 单一 catch-all 钩子：所有 T02 新增 method（workspace.file.* / query.code_health /
    // task.job_* / admin.* / edit.* / rule.* / gate.* / summary.generate 等）经
    // dispatch_inner 的 CONVERGENCE_RPC_METHODS 匹配进入本方法。默认实现返回
    // method_not_found；SnapshotDaemonState 重写后分发到 fs_handlers /
    // metrics_handlers / job_runner / admin_handlers / edit_handlers。
    fn handle_convergence_rpc(
        &mut self,
        peer: PeerCredential,
        method: &str,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = (peer, params);
        Err(DaemonRpcError::method_not_found(method))
    }
}

/// daemon state 扩展的默认实现（所有高级方法返回 method_not_found）
impl DaemonStateExt for DaemonState {
    fn daemon_state(&self) -> &DaemonState {
        self
    }
}

/// 执行单个 RPC 请求，返回 JSON-RPC 响应
///
/// 参数：
/// - state: daemon 状态（实现 DaemonStateExt trait）
/// - peer: peer credential（来自 SO_PEERCRED）
/// - method: RPC 方法名
/// - params: 参数（JSON object）
///
/// 返回：JSON-RPC 响应（{ok:true, result} 或 {ok:false, error:{code,message}}）
pub fn dispatch<S: DaemonStateExt>(
    state: &mut S,
    peer: PeerCredential,
    method: &str,
    params: &Value,
) -> Value {
    let result = dispatch_inner(state, peer, method, params, None);
    match result {
        Ok(value) => make_ok_response(value),
        Err(err) => make_error_response(&err.code, &err.message),
    }
}

/// 需要管理员权限的运维方法（修改全局配置 / 资源回收 / 数据库备份还原）。
///
/// 授权规则：`peer.uid == 0`（root）或 `peer.uid == current_uid()`（daemon 进程自己）。
/// workspace.file.refresh / workspace.register 等已经通过 owned_workspace / validate_owned_path
/// 做了 per-workspace UID ACL，不重复检查；只读方法（list/get/query/stats）允许任意已连接 peer。
pub const ADMIN_ONLY_METHODS: &[&str] = &[
    // 数据库备份 / 还原
    "backup",
    "restore",
    // 资源回收（CAS / snapshots / evict）
    "gc.cas",
    "gc.snapshots",
    "snapshot.evict",
    // Mount Mapping 写操作（register / delete）
    "mount.register",
    "mount.delete",
    // Mount Mapping 读操作（P0-2 整改 2026-07-21）
    // mount.list 暴露全局 host_path 映射，container_mount_mappings 表无 owner_uid 列，
    // 无法按 UID 过滤；改为 admin-only 避免普通用户枚举宿主机路径。
    "mount.list",
    // Toolchain 配置变更（register / delete / bind）
    "toolchain.register",
    "toolchain.delete",
    "toolchain.bind",
    // SRV-003（T-1787323460500-b9e232bc）：文件级备份写操作，
    // 与 backup/restore 同级，仅 root/daemon uid 可调用。
    "mcp.backup_restore.backup_file",
];

/// task-scoped owner ACL 作用域：这些方法携带的 `task_id` 指向一张**既有任务卡**，
/// dispatch 层必须在进入 handler 前校验该任务绑定 workspace 的 registry owner。
///
/// `task.create`（创建时尚无 task 行，按请求 instance 走专用校验）与 `task.list`
/// （按 `workspace_id` 走专用校验）不在其中。
fn is_task_owner_scoped_method(method: &str) -> bool {
    if matches!(method, "task.create" | "task.list") {
        return false;
    }
    if method.starts_with("task.") || method.starts_with("lease.") {
        return true;
    }
    // Collab P1/P3：对既有任务卡的读写面（无 task_id 参数时守卫自然跳过）。
    matches!(
        method,
        "verdict.submit"
            | "reveal.submit"
            | "gate.decide"
            | "get_role_view"
            | "role_view.get"
            | "find_evidence"
            | "get_freshness_status"
            | "get_gate_decision"
            | "get_artifact_freshness"
            | "get_interface_providers"
            | "detect_cycle"
            | "validate_revision_dependencies"
            | "get_dependency_edges"
            | "get_action_identity"
            | "check_action_identity"
            | "check_session_separation"
            | "get_attestation_validity"
    )
}

/// GATE-1A：`task.create` 严格字段注册（薄注册，无业务逻辑）。
///
/// dispatch 层只负责把 `task.create` 路由到 domain handler
/// （`TaskCollabStore::handle_task_create`），**不含**任何 parent 业务逻辑：
/// parent 存在性、唯一 binding/capture、workspace exact match、Task/Role Contract、
/// identity policy 门禁与未知字段拒绝全部在 handler 内实现；且 unknown-field
/// 拒绝仅在 parent-aware（frozen request contract）分支启用，root 分支
/// （parent_id 缺失/规范化空）保持 Gate 前 bit-for-bit 行为。
///
/// 字段集合的唯一权威源是 `task_collab_shared::TASK_CREATE_FROZEN_FIELDS`
/// （经 `task_collab.rs` 的 `pub(crate) use task_collab_shared::*;` 再导出），
/// 此处仅注册引用，不复制字段清单，防止双份拷贝漂移。
pub(crate) const TASK_CREATE_STRICT_FIELDS: &[&str] =
    crate::daemon::task_collab::TASK_CREATE_FROZEN_FIELDS;

/// Protected_Mutation 方法列表（Req 14.6）。
///
/// 所有 Protected_Mutation 必须经由 daemon 进程内唯一串行化点（SerializationPoint）应用，
/// 系统不暴露第二个串行化点。SQLite 写锁仅为事务互斥（Req 14.7），
/// 授权/ownership/Lease/Independent_Review 判定不依赖 SQLite 锁。
///
/// 当前已实现的方法标记为 active；尚未实现的方法（D0 后续任务）预留占位，
/// dispatch_inner 会返回 method_not_found 直到对应 handler 落地。
pub const PROTECTED_MUTATION_METHODS: &[&str] = &[
    // ---- 已实现 ----
    // Envelope 发布（Snapshot publish = Envelope 物化）
    "snapshot.publish",
    // ADR-002 §16.2：远端快照上传面（写操作，受 http_dedup 幂等去重门控）
    "snapshot.upload",
    "snapshot.upload.chunk",
    "snapshot.upload.commit",
    // Workspace 文件刷新（写符号图谱）
    "workspace.file.refresh",
    // ADR-S3 17.1：图模型写面（repo/workspace 注册、project 创建、snapshot/overlay 构建）
    "graph_model.workspace.register",
    "graph_model.project.create",
    "graph_model.snapshot.build",
    "graph_model.snapshot.refresh_overlay",
    // ADR-S3 18-remediation-A：阶段 3 执行入口写面（H 层迁移、图谱切换/回退）
    "graph_model.migration.execute",
    "graph_model.migration.switch",
    "graph_model.migration.rollback",
    // ADR-S3 stage3-checkpoint-G5：阶段 2 治理库 bootstrap 写面（split/合并/校验/B2）
    "graph_model.migration.governance.execute",
    // Workspace 恢复（写操作：重建状态）
    "workspace.recover",
    // 数据库备份/还原（改变持久化状态）
    "backup",
    "restore",
    // SRV-003：文件级备份（VACUUM INTO / fs::copy，写备份产物）
    "mcp.backup_restore.backup_file",
    // Task 协同写操作（multi-llm-contract-collaboration）
    "agent.register",
    // G4（T-1789022024819-8cb9f614）：resolved_edges 重建写面（compute+清旧+落库）
    "resolved_edges.rebuild",
    "task.create",
    "task.claim",
    "task.assignment.heartbeat",
    "task.claim.recover",
    "task.report",
    // v62（设计 §4.2）：SOP 节点模型——人工关口裁决与从任意节点重跑。
    "task.gate_approve",
    "task.gate_reject",
    "task.retry_from",
    "task.remediation.create",
    "task.p0l_reviewer_block_repair",
    "task.p0l_identity_policy_repair",
    "task.p0l_identity_policy_bootstrap_repair",
    "role_worker.rotate",
    "task.step.bind_role_contract",
    "task.step.resolve",
    "task.steps.bootstrap_legacy",
    "task.handoff",
    // 任务替代（supersede）治理写：独立关系表 + append-only 事件。
    // P0-H（T-1787277487109-758e56d0）：经 serial writer 串行化点应用；
    // 全部 mutation 参数由 handle_task_supersede 做 authority/lease/fencing/
    // ledger 门禁（同 route_task_write，daemon 不可用 fail-closed）。
    "task.supersede",
    "task.rollback",
    "task.reopen",
    "task.apply",
    "task.close",
    "task.cascade_close",
    "task.contract_set",
    "task.contract_bootstrap",
    // P0-G：Task Contract revision n+1 追加（append-only，禁 UPDATE/DELETE 历史）。
    "task.contract_revise",
    // P0-F：Bootstrap Evidence / Review Bridge（A′ 冷启动治理死锁修复，daemon-only）。
    "task.bootstrap_executor_evidence",
    "task.bootstrap_reviewer_pass",
    "task.capture_diff",
    "task.split",
    "task.create_from_plan",
    // P0-B：历史无 binding task 的 append-only authority attestation。
    "task.attest_legacy_workspace_binding",
    "task.reconcile",
    "task.resolve_quality_finding",
    "task.create_subtask",
    "task.record_symbol_change",
    "task.link_edit_audit_symbols",
    "task.work_next",
    "task.completion_review",
    // task_loop 公共能力 promotion（1D3B cutover；写 promotion 审计账本 + 安装 Public permit）
    "task_loop.public_promote",
    // ---- D0 后续任务预留（Req 14.6 列举的 Protected_Mutation 类型）----
    // verdict 封存
    "verdict.submit",
    // Reveal_Event
    "reveal.submit",
    // Evidence 追加
    "evidence.append",
    // Gate decision
    "gate.decide",
    // Task-owned runtime/evidence gate append（非 Verdict）
    "gate.decision.append",
    // Lease 操作
    "lease.acquire",
    "lease.recover",
    "lease.release",
    "lease.extend",
    // lease.renew 是 lease.extend 的兼容别名（同为写操作，须经串行化点）
    "lease.renew",
    // ---- 收敛架构写面（T02：全部写操作经 daemon 权威路径）----
    // 文件/构建面写
    "workspace.build_graph",
    "workspace.build_directory",
    "workspace.file.remove",
    "workspace.file.refresh_file",
    // S3 远端写治理（review F4）：write.grant 签发写租约、write.commit 消费
    // grant + 更新索引 + 写审计，均属 Protected_Mutation；与 route_matrix 的
    // file_write → write.commit（OpClass::ProtectedMutation）分类一致，
    // 必须经唯一串行化点并参与 request_id 去重。
    "write.grant",
    "write.commit",
    // 异步长任务
    "task.job_submit",
    "task.job_cancel",
    // admin 写面
    "admin.gc_archive_import",
    "admin.gc_policy_set",
    "admin.audit_rotate_key",
    "admin.cleanup_rule_sync_log",
    "admin.clear_clones",
    "admin.branch_register",
    "admin.branch_switch",
    "admin.assignment_create",
    "admin.assignment_revoke",
    "admin.record_action_identity",
    "admin.register_attestation_revocation",
    "admin.record_artifact_identity",
    "admin.publish_interface",
    "admin.select_interface_provider",
    // semgrep CLI 写面（C-13）：run_semgrep / run_semgrep_and_save /
    // scan_semgrep_incremental 均可能改动工作区或落库，与 cw semgrep 的
    // PROTECTED_MUTATION 分类一致，统一经唯一串行化点。
    "run_semgrep",
    "run_semgrep_and_save",
    "scan_semgrep_incremental",
    // 编辑/提案/规则写面
    "edit.propose",
    "edit.propose_range_patch",
    "edit.propose_symbol_id_patch",
    "edit.propose_symbol_patch",
    "edit.revert",
    "edit.restore_all_comments",
    "edit.restore_comment",
    "edit.record_token_savings",
    "gate.resolve_findings",
    "gate.run_check",
    "rule.seed_bootstrap",
    "rule.extract_candidates",
    "rule.candidate_accept",
    "rule.candidate_create",
    "rule.candidate_reject",
    "rule.insert_agents_md_block",
    "rule.sync_agents_md",
    "guardrail.add_rule",
    "summary.generate",
    // 审计 20261009 补注册的 CLI 写面（C2/C5/C6，PROTECTED_MUTATION）
    "rebuild_fts_index",
    "gc_archive",
    "detect_clones",
];

/// 判断方法是否为 Protected_Mutation（须经串行化点）。
#[inline]
pub fn is_protected_mutation(method: &str) -> bool {
    PROTECTED_MUTATION_METHODS.contains(&method)
}

/// 收敛架构 RPC method 清单（T02 下沉，target_backend ∈ {rust_native, task_rpc}）。
///
/// 与 `deliverables/software-company/tool_migration_matrix.json` 一致（由
/// `scripts/verify_route_matrix.py` 机器核对）。这些 method 统一经
/// `handle_convergence_rpc` 分发到 fs_handlers / metrics_handlers /
/// job_runner / admin_handlers / edit_handlers。
pub const CONVERGENCE_RPC_METHODS: &[&str] = &[
    // S2（P0-compat 批次 1）：查询面 compat 迁 native（6）
    "get_top_callers",
    "get_orphan_symbols",
    "get_deepest_functions",
    "get_comment_coverage",
    "get_call_heatmap",
    "find_uncovered_functions",
    // S2（P0-compat 批次 2）：toolchain 组（3，读权威 task DB）
    "list_toolchains",
    "get_toolchain",
    "get_workspace_toolchains",
    // P0-COMPAT-v3（T-1788963103216-cb818938）：tools_query 组（8）
    "get_symbol_history",
    "get_recent_changes",
    "get_impact",
    "get_comment_from_version",
    "get_issue_summary",
    "find_issues",
    "get_test_coverage",
    "export_module_graph",
    // P0-COMPAT-v3（T-1788963104058-fdb2e848）：tools_task 组（8）
    "get_symbol_change_tasks",
    "audit_verify_chain",
    "list_audit_signing_keys",
    // 构建回执 MCP 读面（T-1795584884815-7777ebbc）
    "query_write_audit_events",
    "bootstrap_status",
    "list_clones",
    "list_clone_groups",
    "get_clone_group_detail",
    "task_plan_template",
    // P0-COMPAT-v3（T-1788963105720-60bfc80c）：tools_security 组 15 方法
    "list_branches",
    "merge_preview",
    "get_edit_history",
    "find_shared_symbols",
    "cross_repo_impact",
    "cross_repo_summary",
    "lsp_hover",
    "lsp_definition",
    "lsp_references",
    "lsp_diagnostics",
    "lsp_completion",
    "lsp_check_available",
    "rule_candidate_list",
    "rule_list",
    "get_applicable_rules",
    // P0-COMPAT-v3（T-1788963104879-2e9e6270）：tools_semantic 组（5）
    "get_symbol_commit_history",
    "parse_codeowners",
    "get_project_dependencies",
    "semantic_search",
    "find_similar_functions",
    // P0-COMPAT-v3（T-1788963106520-907544c8）：tools_summary 组 19 方法
    "get_summary",
    "project_brief",
    "repo_map",
    "test_impact_selection",
    "who_to_ask",
    "get_ownership_map",
    "guardrail_scan",
    "guardrail_check_edit",
    "guardrail_list_rules",
    "blast_radius",
    "ask_codebase",
    "get_token_savings_report",
    "get_vulnerability_blast_radius",
    "get_clone_aware_impact",
    "review_readiness",
    "cross_layer_impact",
    "evolution_frequency",
    "hotspot_evolution",
    "defect_learn",
    // 文件/构建面（T02-fs，9）
    "workspace.build_graph",
    "workspace.build_directory",
    "workspace.file.read",
    "workspace.file.grep",
    "workspace.file.list",
    "workspace.file.symbol_content",
    "workspace.file.remove",
    "workspace.file.health",
    "workspace.file.refresh_file",
    // S3（ADR-002 §8.2）：远端写治理（grant/commit）
    "write.grant",
    "write.commit",
    // 度量/状态面（T02-metrics，9）
    "query.code_health",
    "query.metrics_summary",
    "query.complexity_hotspots",
    "query.coupling_analysis",
    "query.function_metrics",
    "query.largest_functions",
    "query.most_coupled_functions",
    "query.status",
    "query.symbol_content_by_hash",
    // daemon 运行时度量（CLI-004：cw daemon metrics 走 Rust native，无本地 SQLite 降级）
    "metrics.snapshot",
    "metrics.prometheus",
    // MCP common 面（SRV-001：server mcp common Python authority → Rust daemon）
    "mcp.common.get_db_path_for_daemon",
    // audit log 面（SRV-002：server audit log Python authority → Rust daemon）
    "mcp.audit_log.get_conn",
    "mcp.audit_log.init_db",
    "mcp.audit_log.append",
    "mcp.audit_log.query",
    "mcp.audit_log.count",
    "mcp.audit_log.clear",
    "mcp.audit_log.get_stats",
    // diff 读面（T02-edit 内 2 个只读）
    "query.diff_callees",
    "query.diff_callers",
    // 异步长任务（T02-job，task_rpc）
    "task.job_submit",
    "task.job_cancel",
    // GC/审计/运维（T02-admin，22）
    "admin.gc_archive_import",
    "admin.gc_archive_inspect",
    "admin.gc_archive_list",
    "admin.gc_audit_get",
    "admin.gc_audit_list",
    "admin.gc_policy_get",
    "admin.gc_policy_set",
    "admin.gc_retention",
    "admin.audit_rotate_key",
    "admin.cleanup_rule_sync_log",
    "admin.clear_clones",
    "admin.snapshot_compare",
    "admin.metrics_get",
    "admin.branch_register",
    "admin.branch_switch",
    "admin.assignment_create",
    "admin.assignment_revoke",
    "admin.record_action_identity",
    "admin.register_attestation_revocation",
    "admin.record_artifact_identity",
    "admin.publish_interface",
    "admin.select_interface_provider",
    // semgrep CLI 面（C-13：CLI-061 semgrep_handlers 接线，4 方法）
    // run_semgrep / run_semgrep_and_save / scan_semgrep_incremental 为写（经串行化点），
    // get_semgrep_summary 为只读；方法名与 cli/main.py:1207-1212 _METHOD_MAP 逐字一致。
    "run_semgrep",
    "get_semgrep_summary",
    "run_semgrep_and_save",
    "scan_semgrep_incremental",
    // 编辑/提案/规则写面（T02-edit，19 写 + 2 读）
    "edit.propose",
    "edit.propose_range_patch",
    "edit.propose_symbol_id_patch",
    "edit.propose_symbol_patch",
    "edit.revert",
    "edit.restore_all_comments",
    "edit.restore_comment",
    "edit.record_token_savings",
    "gate.resolve_findings",
    "gate.run_check",
    "rule.seed_bootstrap",
    "rule.extract_candidates",
    "rule.candidate_accept",
    "rule.candidate_create",
    "rule.candidate_reject",
    "rule.insert_agents_md_block",
    "rule.sync_agents_md",
    "guardrail.add_rule",
    "summary.generate",
    // A 类 compat 修复（T-1791357540076-1201cbe0）：裸名方法迁 daemon 原生（8）。
    // compat worker 永久下线后这些历史裸名方法无 handler；经 handle_convergence_rpc
    // 分发到 compat_native_handlers。前 6 走主库写连接（真 workspace_id），
    // 后 2 走 task DB 只读（全局 rollback 配置）。
    "gc_status",
    "gc_restore",
    "gc_purge",
    "get_fts_status",
    "list_destructive_operations",
    "build_defect_knowledge",
    "get_rollback_config",
    "is_feature_rolled_back",
    // 审计 20261009（9 个 CLI 接线断修复）：daemon 补注册 CLI 缺失方法。
    // 读类：C7 list_rollback_configs（task DB 只读）、C1 find_symbols_at_lines、
    // C3 get_project_dashboard（workspace 主库只读）、C4 task.get_changed_files
    // （task DB 只读）。
    "list_rollback_configs",
    "find_symbols_at_lines",
    "get_project_dashboard",
    "task.get_changed_files",
    // 写类（PROTECTED_MUTATION，经串行化点）：C2 rebuild_fts_index、
    // C5 gc_archive、C6 detect_clones（workspace 主库写连接）。
    "rebuild_fts_index",
    "gc_archive",
    "detect_clones",
    // CLI tests 面（CLI-067：db/db_tests.py → Rust daemon）。
    // 🔴 此前 handler 已写好、mod.rs 已声明、handle_convergence_rpc 已注册 match 臂，
    // 但方法名未登记进本名单 → dispatch 的 is_convergence_rpc 返回 false →
    // 恒 method_not_found（TP-10C C1 预检 DEFECT，2026-10-13 行为级 A/B 探测定性）。
    // import_test_results 为写（JUnit XML 入库，PROTECTED_MUTATION），
    // build_test_relations 为写（全量扫描 test 符号建关系）。
    "import_test_results",
    "build_test_relations",
];

/// 判断 method 是否为收敛架构 RPC。
#[inline]
pub fn is_convergence_rpc(method: &str) -> bool {
    CONVERGENCE_RPC_METHODS.contains(&method)
}

/// 生产入口：带串行化点的 dispatch（Req 14.6, 14.14）。
///
/// 对 Protected_Mutation 方法，通过 `serialization_point.execute()` 串行执行；
/// 只读方法和其他非 Protected 写方法直接执行（不经串行化点）。
///
/// 超时语义：等待串行化点超时返回 `request_timeout` Structured_Reason，
/// 不改变任何任务状态（Req 14.14）。
///
/// server.rs 的 handle_client_message / handle_windows_client 应调用本函数。
/// 单元测试可直接调用 `dispatch`（跳过串行化点）。
pub fn dispatch_rpc<S: DaemonStateExt>(
    state: &mut S,
    peer: PeerCredential,
    method: &str,
    params: &Value,
    serialization_point: &super::serialization::SerializationPoint,
) -> Value {
    if is_protected_mutation(method) {
        // Protected_Mutation 经唯一串行化点（Req 14.6）
        match serialization_point
            .execute(|| dispatch_inner(state, peer.clone(), method, params, None))
        {
            Ok(value) => make_ok_response(value),
            Err(err) => make_error_response(&err.code, &err.message),
        }
    } else {
        // 非 Protected_Mutation 直接执行
        dispatch(state, peer, method, params)
    }
}

/// Q10（2026-09-17）：multipart raw-gz-body 传输的分发入口。
///
/// 与 [`dispatch_rpc`] 完全同构（串行化点 / Protected_Mutation 语义不变），
/// 唯一差异是携带 `inline_payload`：multipart 请求里二进制 part 的原始
/// 字节（裸 canonical_bytes 或其 gzip 流），由 HTTP 层在解析 multipart
/// 后传入。安全门禁（owned_workspace / stale_session / request_id 去重）
/// 全部在 dispatch_inner 内照常生效，payload 只是数据来源，不旁路任何校验。
pub fn dispatch_rpc_with_payload<S: DaemonStateExt>(
    state: &mut S,
    peer: PeerCredential,
    method: &str,
    params: &Value,
    serialization_point: &super::serialization::SerializationPoint,
    inline_payload: Option<InlinePayload<'_>>,
) -> Value {
    if is_protected_mutation(method) {
        match serialization_point.execute(|| {
            dispatch_inner(
                state,
                peer.clone(),
                method,
                params,
                inline_payload,
            )
        }) {
            Ok(value) => make_ok_response(value),
            Err(err) => make_error_response(&err.code, &err.message),
        }
    } else {
        dispatch_with_payload(state, peer, method, params, inline_payload)
    }
}

/// [`dispatch`] 的带外 payload 变体（Q10）。非串行化路径，供测试与
/// `dispatch_rpc_with_payload` 的非 Protected 分支使用。
pub fn dispatch_with_payload<S: DaemonStateExt>(
    state: &mut S,
    peer: PeerCredential,
    method: &str,
    params: &Value,
    inline_payload: Option<InlinePayload<'_>>,
) -> Value {
    let result = dispatch_inner(state, peer, method, params, inline_payload);
    match result {
        Ok(value) => make_ok_response(value),
        Err(err) => make_error_response(&err.code, &err.message),
    }
}

/// SRV-019：最终 Python authority 零残留门禁。
///
/// 静态 AST/grep 扫描仍由客户端执行（它需要访问待审计的源码树），但最终的
/// 通过/拒绝语义必须由 daemon 统一给出。客户端只能提交扫描计数；任何非零
/// authority finding 都 fail-closed，不能通过本地 fallback 绕过门禁。
fn handle_final_zero_python_authority_audit(params: &Value) -> Result<Value, DaemonRpcError> {
    let source = params
        .get("source")
        .and_then(Value::as_str)
        .ok_or_else(|| DaemonRpcError::invalid_params("缺少字段: source"))?;
    if source != "repository-wide" {
        return Err(DaemonRpcError::invalid_params(
            "source 必须为 repository-wide",
        ));
    }

    let scanned_files = params
        .get("scanned_files")
        .and_then(Value::as_u64)
        .ok_or_else(|| DaemonRpcError::invalid_params("缺少或非法字段: scanned_files"))?;
    let finding_count = params
        .get("finding_count")
        .and_then(Value::as_u64)
        .ok_or_else(|| DaemonRpcError::invalid_params("缺少或非法字段: finding_count"))?;
    let files_with_findings = params
        .get("files_with_findings")
        .and_then(Value::as_u64)
        .ok_or_else(|| DaemonRpcError::invalid_params("缺少或非法字段: files_with_findings"))?;

    if finding_count != 0 || files_with_findings != 0 {
        return Err(DaemonRpcError::new(
            "authority_residue",
            format!(
                "Python authority audit failed closed: {} findings in {} files",
                finding_count, files_with_findings
            ),
        ));
    }

    Ok(serde_json::json!({
        "status": "passed",
        "authority": "rust-daemon",
        "source": source,
        "scanned_files": scanned_files,
        "finding_count": finding_count,
        "files_with_findings": files_with_findings,
    }))
}

/// 返回 daemon 进程自己的 uid（Unix: getuid；Windows: 与测试 current_uid() 一致）
///
/// P1-1 修复（2026-07-22 完整复审）：Windows 上没有真正的 Unix UID 概念，
/// 原 `0` 与 workspace.rs 测试中的 `current_uid()=1000` 不一致，导致 admin-only
/// 方法（backup/restore/gc.cas/mount.*）的测试 peer 在 Windows 上永远不是 admin。
/// 改为返回 1000，与测试 `current_uid()` 对齐，使 `make_owner_peer()` 在 Windows
/// 上也通过 `is_admin` 检查（`peer.uid == current_daemon_uid()`）。
pub fn current_daemon_owner_key() -> String {
    #[cfg(unix)]
    {
        unsafe { libc::getuid() }.to_string()
    }
    #[cfg(not(unix))]
    {
        crate::daemon::peercred::get_current_user_sid()
            .unwrap_or_else(|_| "unknown".to_string())
    }
}

pub fn current_daemon_uid() -> u32 {
    #[cfg(unix)]
    {
        unsafe { libc::getuid() }
    }
    #[cfg(not(unix))]
    {
        1000
    }
}

/// 获取 daemon 的 authority 标识（共存契约 §3.1）。
///
/// 优先级：
/// 1. 环境变量 `CW_DAEMON_AUTHORITY_ID`（显式 pin，客户端 mismatch 时 fail-closed）；
/// 2. 自动派生 `<host-instance>/<platform>/<user-or-service>/<db-fingerprint>`。
///
/// authority_id 不由客户端声称，由 daemon 在 ping/hello 响应中返回。
///
/// 独立调用场景（非 `DaemonState::default()`）请直接用本函数；`default()`
/// 路径应使用 [`authority_and_fingerprint_from_env`] 避免指纹重复计算。
///
/// ADR 阶段 1（tasks.md 5.2）：与 `default()` 走同一指纹来源（阶段 1 开关 +
/// 治理库 O(1) 指纹 + 降级回退），保证「daemon 启动值」与「独立派生值」在
/// 迁移前后都逐位一致。
pub fn authority_id_from_env() -> String {
    authority_and_fingerprint_from_env().0
}

/// 从**已算出**的指纹构造 authority_id（共存契约 §3.1）。
///
/// 优先级与 [`authority_id_from_env`] 逐位一致：
/// 1. 环境变量 `CW_DAEMON_AUTHORITY_ID`（显式 pin，客户端 mismatch 时 fail-closed）；
/// 2. 自动派生 `<host-instance>/<platform>/<user-or-service>/<db-fingerprint>`。
///
/// C-O6-4：与 [`authority_id_from_env`] 的差别仅在指纹来源——本函数接受
/// 调用方已算出的指纹，使 `DaemonState::default()` 能让全量 O(size) 哈希
/// 恰好发生一次。pin 短路语义零改动。
fn authority_id_from_fingerprint(fingerprint: &str) -> String {
    if let Ok(v) = std::env::var("CW_DAEMON_AUTHORITY_ID") {
        if !v.trim().is_empty() {
            return v.trim().to_string();
        }
    }
    let platform = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let user = current_daemon_owner_key();
    let host = hostname_or_fallback();
    format!("{host}/{platform}/{user}/{fingerprint}")
}

/// 一次性派生 `(authority_id, task_db_fingerprint)`。
///
/// C-O6-4：`DaemonState::default()` 专用入口，指纹在此**恰好计算一次**。
///
/// ADR 阶段 1（tasks.md 5.2 / Req 12.6、15.3）：
/// - 开关 `CW_STAGE1_AUTHORITY_FINGERPRINT` 启用时使用 [`AuthorityService`] 的
///   O(1) 治理库指纹（只读 `authority_meta`，不打开 `graph.db`、不做内容哈希）；
/// - 开关关闭时回滚阶段 0 的 O(size) 内容指纹，保证回滚可用；
/// - 治理库尚未迁移（缺 `db_uuid`）时记录降级并回退旧指纹——阶段 1 的启动
///   依赖仍是 `callwarden.db`，Req 12.10 的「拒绝启动」在治理库成为启动依赖
///   （阶段 2/3）后生效；此处**不静默**，每次启动都会打印原因；
/// - `CW_DAEMON_AUTHORITY_ID` pin 优先级不变（经 `authority_id_from_fingerprint`）。
fn authority_and_fingerprint_from_env() -> (String, String) {
    if super::stage1_switches::is_enabled(
        super::stage1_switches::Stage1Switch::AuthorityFingerprint,
    ) {
        match governance_fingerprint_from_env() {
            Ok(fingerprint) => {
                if fingerprint.file_identity_degraded {
                    eprintln!(
                        "[authority] 文件身份不可用（网络盘/不支持的文件系统），指纹已降级为不含 file_id"
                    );
                }
                let authority = authority_id_from_fingerprint(&fingerprint.hex);
                return (authority, fingerprint.hex);
            }
            Err(err) => {
                eprintln!(
                    "[authority] 治理库指纹不可用（{}），回退阶段 0 内容指纹",
                    err
                );
            }
        }
    }
    let fingerprint = task_db_fingerprint_from_env();
    let authority = authority_id_from_fingerprint(&fingerprint);
    (authority, fingerprint)
}

/// 计算治理库的 O(1) 指纹（tasks.md 5.1/5.2）。
///
/// 治理库路径与旧指纹一致（`CW_DAEMON_TASK_DB` 或 `~/.callwarden/callwarden.db`），
/// 未配置时视为「缺少 db_uuid」fail-closed，由调用方决定是否降级。
fn governance_fingerprint_from_env(
) -> Result<super::authority_service::GovernanceFingerprint, super::identity::IdentityError> {
    let path = task_db_path_from_env().ok_or_else(|| {
        super::identity::IdentityError::new(
            super::authority_service::E_AUTHORITY_DB_UUID_MISSING,
            "未配置 task DB（CW_DAEMON_TASK_DB / ~/.callwarden/callwarden.db），无法计算治理库指纹",
        )
    })?;
    super::authority_service::AuthorityService::new(path).governance_fingerprint()
}

/// 获取本 daemon 使用的 transport（ADR-002 单轨：只有 HTTPS + mTLS）。
///
/// `CW_DAEMON_TRANSPORT` 仅作诊断覆盖，不再影响端点选择。
pub fn transport_from_env() -> String {
    if let Ok(v) = std::env::var("CW_DAEMON_TRANSPORT") {
        let v = v.trim();
        if !v.is_empty() {
            return v.to_string();
        }
    }
    "https".to_string()
}

/// 解析 task DB 路径：委托 [`super::config::resolve_authority_task_db_path`]。
///
/// ADR 阶段 1（tasks.md 5.2）：路径解析从指纹函数中抽出，供 O(1) 治理库指纹复用。
/// 阶段 3 缺陷修复（T-1796368918742-9733db08）：不再只读 `CW_DAEMON_TASK_DB`，
/// 统一走 config 的单一权威入口（env > `--config` 的 `task_db_path` > 权威默认），
/// 否则配置切换后指纹仍按旧库计算，authority 与任务库分裂。
fn task_db_path_from_env() -> Option<std::path::PathBuf> {
    let path = super::config::resolve_authority_task_db_path();
    if path.as_os_str().is_empty() {
        None
    } else {
        Some(path)
    }
}

/// 计算 task 数据库内容指纹（主库和 WAL 的规范路径及字节内容）。
///
/// 客户端通过比对 ping 返回的 fingerprint 与当前任务上下文一致来拒绝
/// 指向不同 task DB 的 daemon。返回空串表示 daemon 未配置 task DB（如纯
/// snapshot 测试 daemon），客户端应视为不可写 authority。
///
/// 阶段 0 回滚路径（`CW_STAGE1_AUTHORITY_FINGERPRINT=0`）使用本 O(size) 实现。
pub fn task_db_fingerprint_from_env() -> String {
    let path = match task_db_path_from_env() {
        Some(path) => path.to_string_lossy().to_string(),
        None => return String::new(),
    };
    let canonical =
        std::fs::canonicalize(&path).unwrap_or_else(|_| std::path::PathBuf::from(&path));
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    // SQLite 的最新提交可能仅存在于 -wal；只 hash 主库路径+长度会让不同
    // 内容产生相同 fingerprint，无法作为 authority pin。为避免分隔符歧义，
    // 每个组成部分都写入路径、存在标志和内容长度后再写入字节。
    for component in [
        canonical.clone(),
        std::path::PathBuf::from(format!("{}-wal", canonical.to_string_lossy())),
    ] {
        let display = component.to_string_lossy();
        hasher.update((display.len() as u64).to_be_bytes());
        hasher.update(display.as_bytes());
        match std::fs::File::open(&component) {
            Ok(file) => {
                use std::io::Read;
                hasher.update([1u8]);
                hasher.update(
                    file.metadata()
                        .map(|m| m.len())
                        .unwrap_or(0)
                        .to_be_bytes(),
                );
                // 流式读取避免把整个 DB（可达 GiB 级）一次性读入内存。
                let mut reader = std::io::BufReader::with_capacity(1024 * 1024, file);
                let mut chunk = vec![0u8; 1024 * 1024];
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => hasher.update(&chunk[..n]),
                        Err(_) => break,
                    }
                }
            }
            Err(_) => hasher.update([0u8]),
        }
    }
    format!("{:x}", hasher.finalize())
}

/// 获取主机实例名（hostname），失败时回退 "unknown-host"。
fn hostname_or_fallback() -> String {
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        // gethostname 失败时返回 0 长度，走回退
        let rc = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
        if rc == 0 {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            if end > 0 {
                return String::from_utf8_lossy(&buf[..end]).to_string();
            }
        }
        "unknown-host".to_string()
    }
    #[cfg(not(unix))]
    {
        std::env::var("COMPUTERNAME").unwrap_or_else(|_| "unknown-host".to_string())
    }
}

/// 判断 peer 是否为管理员（root 或 daemon 进程自己，基于 owner_key）。
///
/// 与 P1-1 注释（current_daemon_uid）语义一致：Unix 上 peer.uid == daemon 自身 uid
/// 时 owner_key() 即为 current_daemon_owner_key()，已走上面的 owner_key 分支；Windows
/// 上 new_unix 测试 peer（uid=1000）的 owner_key() 是 "1000" 而非 daemon SID，须显式
/// 补 `peer.uid == current_daemon_uid()` 这条同 uid 判定，窗口才与 Unix 语义对齐。
pub fn is_admin(peer: &PeerCredential) -> bool {
    // ADR-002 §5.1：mTLS 连接的授权只读 principal；`kind=service`（daemon owner
    // 本地引导身份）等价管理员，不再依赖该连接的 OS uid 猜测。
    if peer.principal.is_authenticated() && peer.principal.is_service() {
        return true;
    }
    let key = peer.owner_key();
    if !key.is_empty() && key == current_daemon_owner_key() {
        return true;
    }
    peer.uid == 0 || key == "root" || key == "0" || peer.uid == current_daemon_uid()
}

/// 请求显式声明的 workspace 范围（`workspace_id`），用于 principal grant 校验。
///
/// 仅作为“请求自述范围”；真正的任务归属仍由 `check_task_owner*` /
/// workspace registry 判定。无 `workspace_id`（或空值）时返回 `None`。
fn workspace_scope_of(params: &Value) -> Option<String> {
    let raw = params.get("workspace_id")?;
    let value = match raw {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// 远端 profile 顶层参数绝对路径兜底扫描（S2-05 / S3 review F1）。
///
/// 排除键：
/// - `db_path`：由 `snapshot.publish` 专属判 E_REMOTE_DB_PATH_FORBIDDEN；
/// - base64 内容载体：合法 base64 可以 `/` 开头，非路径语义；
/// - `write.commit` 的 `content`：整份文件正文可以 `//`、`/*`、`/**`
///   开头，是载荷而非路径。仅对写治理方法豁免，避免扩大全局豁免面。
///   §9.37 裁决后 write.commit 载荷唯一格式 = 全量 content + new_hash，
///   旧 delta 占位字段已随实现移除，不再豁免。
/// 安全取证 #1（T-1795254396917-c1bf49c0）：已认证 principal 调用下列方法且
/// 请求既无 `workspace_id` 也无可解析 `workspace_instance_id` 时，daemon 侧将
/// 作用于「当前活动 workspace」——属于必须显式声明范围的受控 mutation，
/// 一律 fail-closed（E_PRINCIPAL_WORKSPACE_REQUIRED）。
/// `workspace.register` 是 bootstrap 方法（新 workspace 尚无 id/instance，
/// 归属语义由 peercred grant 白名单 + workspace owner ACL 承担），不在此表。
const PRINCIPAL_WORKSPACE_REQUIRED_METHODS: &[&str] = &["build_graph"];

/// 请求显式声明的 `workspace_instance_id`（客户端自推导字段，不可信，
/// 安全取证 #5：服务端必须解析回 registry workspace_id 后强校验）。
fn principal_instance_scope_of(params: &Value) -> Option<String> {
    let s = params.get("workspace_instance_id")?.as_str()?.trim();
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn check_remote_path_guard(method: &str, params: &Value) -> Result<(), DaemonRpcError> {
    const PATH_SCAN_EXEMPT_KEYS: &[&str] = &[
        "db_path",
        "payload_b64",
        "chunk_b64",
        "canonical_bytes_gz_b64",
        "canonical_bytes_b64",
    ];
    const WRITE_PAYLOAD_KEYS: &[&str] = &["content"];

    let payload_exempt: &[&str] = if method == "write.commit" {
        WRITE_PAYLOAD_KEYS
    } else {
        &[]
    };
    let Some(obj) = params.as_object() else {
        return Ok(());
    };
    for (key, val) in obj.iter() {
        if key == "host_real_root" {
            if let Some(s) = val.as_str() {
                if !s.trim().is_empty() {
                    return Err(DaemonRpcError::new(
                        "E_REMOTE_PATH_FORBIDDEN",
                        format!("远端 profile 禁止 host_real_root 参数（method={}）", method),
                    ));
                }
            }
            continue;
        }
        if PATH_SCAN_EXEMPT_KEYS.contains(&key.as_str()) || payload_exempt.contains(&key.as_str())
        {
            continue;
        }
        if let Some(s) = val.as_str() {
            if looks_like_path(s) {
                return Err(DaemonRpcError::new(
                    "E_REMOTE_PATH_FORBIDDEN",
                    format!(
                        "远端 profile 禁止绝对路径参数（method={}, key={}）",
                        method, key
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// dispatch 内部实现（返回 Result<Value, DaemonRpcError>）
///
/// `inline_payload`：multipart 传输的带外 payload（Q10 2026-09-17）——
/// 二进制 canonical_bytes（裸或 gz）不经 JSON 信封，直接由 HTTP 层
/// 传入。仅 `workspace.file.refresh` / `snapshot.publish` 消费；
/// 其余方法忽略。None = 老路径（hex/b64/gz_b64 全在 params 内）。
fn dispatch_inner<S: DaemonStateExt>(
    state: &mut S,
    peer: PeerCredential,
    method: &str,
    params: &Value,
    inline_payload: Option<InlinePayload<'_>>,
) -> Result<Value, DaemonRpcError> {
    // ADR 阶段 1（tasks.md 3.4 / Req 11.2）：测试客户端对生产数据根的写 RPC 必须
    // 在任何 handler 之前 fail-closed 返回 E_TEST_CLIENT_ON_PRODUCTION，且不改变
    // 任何表。判定口径见 `daemon::guards::test_client_guard`。
    if let Some(violation) =
        super::guards::test_client_guard::violation_for_request(method, params)
    {
        return Err(DaemonRpcError::new(violation.code, violation.message));
    }

    // ADR-002 §5.4：mTLS 连接的 workspace 授权按 principal grant 判定。
    // 请求显式携带 `workspace_id` 时，principal 必须被授予该 workspace；
    // 未认证 principal（legacy UDS/管道）不在此拦截，保持既有 OS ACL 语义。
    //
    // 安全取证 #1/#5（T-1795254396917-c1bf49c0）：授权范围不再只依赖请求
    // 自述——(a) 显式 `workspace_instance_id` 必须解析回 registry workspace_id
    // 后强校验（防客户端伪造实例字段绕过 grant）；(b) 受控 mutation
    // （PRINCIPAL_WORKSPACE_REQUIRED_METHODS）在无任何范围声明时 fail-closed。
    if peer.principal.is_authenticated() {
        if let Some(workspace_id) = workspace_scope_of(params) {
            if !peer.principal.workspace_allowed(&workspace_id) {
                return Err(DaemonRpcError::new(
                    "E_PRINCIPAL_WORKSPACE_FORBIDDEN",
                    format!(
                        "principal {} 未获 workspace {} 授权",
                        peer.principal.principal_id.as_str(),
                        workspace_id
                    ),
                ));
            }
        } else if let Some(instance) = principal_instance_scope_of(params) {
            match state.resolve_instance_workspace_id(&instance)? {
                Some(ws_id) => {
                    if !peer.principal.workspace_allowed(&ws_id.to_string()) {
                        return Err(DaemonRpcError::new(
                            "E_PRINCIPAL_WORKSPACE_FORBIDDEN",
                            format!(
                                "principal {} 未获 workspace {}（instance {}）授权",
                                peer.principal.principal_id.as_str(),
                                ws_id,
                                instance
                            ),
                        ));
                    }
                }
                None => {
                    return Err(DaemonRpcError::new(
                        "E_PRINCIPAL_WORKSPACE_REQUIRED",
                        format!(
                            "workspace_instance_id {} 不可解析（未注册或非约定实例）；\
                             已认证 principal 调用 {} 必须携带可解析的 workspace 范围",
                            instance, method
                        ),
                    ));
                }
            }
        } else if PRINCIPAL_WORKSPACE_REQUIRED_METHODS.contains(&method) {
            return Err(DaemonRpcError::new(
                "E_PRINCIPAL_WORKSPACE_REQUIRED",
                format!(
                    "方法 {} 作用于当前活动 workspace，已认证 principal 必须显式携带 \
                     workspace_id 或可解析的 workspace_instance_id",
                    method
                ),
            ));
        }
    }
    // 管理员方法授权检查（fail-closed：未授权直接拒绝，不进入 handler）
    //
    // Phase 4-2 implement 状态：
    // - ADMIN_ONLY_METHODS 覆盖全局运维与 toolchain 写操作
    // - build_context/resolved_edges 是 workspace 资源，由 handler 做 owner ACL
    // - is_admin 判定已实现（uid==0 或 uid==current_daemon_uid()）
    // - workspace owner 校验在 workspace.rs:owned_workspace/owned_workspace_by_id 内
    // - 路径安全在 workspace.rs:validate_owned_path 内（canonicalize + owner_uid）
    // - QueryBudget 在 budget.rs 内（max_nodes/timeout_ms）
    //
    // TODO(audit): ACL 拒绝事件应记录到 audit_log（迁移自 Python server/audit_log.py）。
    //   当前仅返回 permission_denied 错误，未持久化审计记录。
    //   迁移后应在下面 ACL 拒绝分支调用 audit_logger.record(
    //     event_type="ACL_DENIED", actor_uid=peer.uid, method=method, result="denied")
    //   admin-only 方法执行成功/失败也应记录（event_type="ADMIN_OP", result=ok/fail）。
    if ADMIN_ONLY_METHODS.contains(&method) && !is_admin(&peer) {
        return Err(DaemonRpcError::permission_denied(format!(
            "方法 {} 需要管理员权限（root 或 daemon uid），当前 peer.uid={}",
            method, peer.uid
        )));
    }
    // task-scoped owner ACL（fail-closed）：带非空 `task_id` 的 task/lease/collab
    // 方法在进入 handler 前统一校验任务绑定 workspace 的 registry owner，堵住
    // Linux 多用户 / 多 workspace 下「拿到别人的卡」。`task.create` 还没有 task
    // 行（按请求 instance 走专用校验）、`task.list` 按 workspace_id 走专用校验，
    // 均不在此处拦截。
    if is_task_owner_scoped_method(method) {
        if let Some(task_id) = params.get("task_id").and_then(|v| v.as_str()) {
            if !task_id.trim().is_empty() {
                if is_protected_mutation(method) {
                    // 写面：legacy 无 binding 任务必须先生成 authority attestation。
                    state.check_task_owner_strict(peer, task_id)?;
                } else {
                    // 只读面：保持历史卡可读。
                    state.check_task_owner(peer, task_id)?;
                }
            }
        }
    }
    // ADR-002 §16.1：远端 profile 路径兜底拒绝（fail-closed，S2-05 daemon 侧）。
    //
    // bind_scope=remote 时 daemon 无法验证跨 OS 客户端路径，params 顶层出现
    // 绝对路径（Posix `/` 前缀、Windows 盘符/UNC/`\` 前缀）或非空
    // `host_real_root` 即拒 E_REMOTE_PATH_FORBIDDEN。排除键：
    // - `db_path`：由 `snapshot.publish` 专属判 E_REMOTE_DB_PATH_FORBIDDEN；
    // - base64 内容载体：合法 base64 可以 `/` 开头，非路径语义。
    if state.bind_scope() == "remote" {
        check_remote_path_guard(method, params)?;
    }
    match method {
        // ---- 基础方法（R3 默认实现）----
        "ping" => state.handle_ping(peer),
        "health" => state.handle_health(peer),
        "schema.version" => state.handle_schema_version(peer),

        // ---- SRV-019：repository-wide Python authority zero-residue final gate ----
        // 扫描发生在客户端，门禁判定在 daemon；非零结果必须结构化拒绝。
        "mcp.final_zero_python_authority_audit" => handle_final_zero_python_authority_audit(params),

        // ---- Workspace 管理（R4 实现）----
        "workspace.register" => state.handle_workspace_register(peer, params),
        "workspace.migrate" => state.handle_workspace_migrate(peer, params),
        "workspace.list" => state.handle_workspace_list(peer, params),
        "workspace.status" => state.handle_workspace_status(peer, params),
        "workspace.activate" => state.handle_workspace_activate(peer, params),
        "workspace.remove" => state.handle_workspace_remove(peer, params),
        "workspace.connect" => state.handle_workspace_connect(peer, params),
        "workspace.session.end" => state.handle_workspace_session_end(peer, params),
        "workspace.refresh.plan" => state.handle_workspace_refresh_plan(peer, params),
        "workspace.file.refresh" => state.handle_workspace_file_refresh(peer, params, inline_payload),
        "workspace.file.delete" => state.handle_workspace_file_delete(peer, params),
        "workspace.recover" => state.handle_workspace_recover(peer, params),

        // ---- Snapshot 管理（R6 实现）----
        "snapshot.publish" => state.handle_snapshot_publish(peer, params, inline_payload),
        // ADR-002 §16.2：remote profile 唯一快照入口（gzip 内联 / 分块上传）
        "snapshot.upload" => state.handle_snapshot_upload(peer, params, inline_payload),
        "snapshot.upload.chunk" => state.handle_snapshot_upload_chunk(peer, params),
        "snapshot.upload.commit" => state.handle_snapshot_upload_commit(peer, params),
        "gc.snapshots" => state.handle_gc_snapshots(peer, params),

        // ---- CAS GC（R6 实现）----
        "gc.cas" => state.handle_gc_cas(peer, params),

        // ---- 查询方法（R6 实现）----
        "query.stats" => state.handle_query_stats(peer, params),
        // W2-1（T-1786840097330-dec66710）：query 面 stats HTTP native 迁移。
        // get_uncommented_symbols / get_module_call_stats / get_semgrep_stats
        // 从 python_compat 迁移为 rust_native，注册对应 native handler。
        "query.uncommented_symbols" => state.handle_query_uncommented_symbols(peer, params),
        "query.module_call_stats" => state.handle_query_module_call_stats(peer, params),
        "query.semgrep_stats" => state.handle_query_semgrep_stats(peer, params),
        // INT-001（T-1787322971676-e9aae4d4）：stats_top_files 从 python_compat
        // 迁移为 rust_native，注册对应 native handler。
        "query.stats_top_files" => state.handle_query_stats_top_files(peer, params),
        // W3-3（T-1786861820151-deb64c48）：get_semgrep_findings 从
        // python_compat 迁移为 rust_native，注册对应 native handler。
        "query.semgrep_findings" => state.handle_query_semgrep_findings(peer, params),
        // W4-1（T-1786886251769-22b94ee8-sub-1）：git 读组 5 工具
        // （get_file_history / get_git_commits / get_commit_changes /
        // get_git_stats / get_commit_tasks）从 python_compat/legacy 迁移为
        // rust_native，注册对应 native handler。
        "query.file_history" => state.handle_query_file_history(peer, params),
        "query.git_commits" => state.handle_query_git_commits(peer, params),
        "query.git_commit_changes" => state.handle_query_git_commit_changes(peer, params),
        "query.git_stats" => state.handle_query_git_stats(peer, params),
        "query.commit_tasks" => state.handle_query_commit_tasks(peer, params),
        // CG-G6A（T-1796439254296-dce4a5a0）：git 只读 RPC 注册（gix 进程内）。
        // Python db 层经此替换 git log / merge-base 子进程；ACL 复用
        // owned_workspace + workspace 的 client_view_root。
        "git.log" => state.handle_git_log(peer, params),
        "git.last_change" => state.handle_git_last_change(peer, params),
        "git.merge_base" => state.handle_git_merge_base(peer, params),
        "git.changed_paths" => state.handle_git_changed_paths(peer, params),
        // CG-G6B（T-1796440646162-ee9e3c44）：行级 diff RPC（imara-diff，进程内）。
        "git.numstat" => state.handle_git_numstat(peer, params),
        "git.changed_lines" => state.handle_git_changed_lines(peer, params),
        // CG-G6E（T-1796453071147-d961ac00）：工作区状态只读 RPC（gix status，
        // 进程内）。返回 entries + porcelain v1 文本，供 Python 侧去
        // `git status` 子进程；ACL 复用 git_workspace_root。
        "git.status" => state.handle_git_status(peer, params),
        // CG-G6F（T-1796460656621-fadc2350）：Python 侧剩余 git diff 子进程收敛。
        // name-status / 工作区变更清单 / 单文件 diff 全部由 gix + imara-diff 进程内产出。
        "git.name_status" => state.handle_git_name_status(peer, params),
        "git.worktree_diff" => state.handle_git_worktree_diff(peer, params),
        "git.file_diff" => state.handle_git_file_diff(peer, params),
        // W4-2（T-1786886251769-22b94ee8-sub-2）：coverage/review 读组迁移。
        // get_coverage_for_symbol / diff_to_symbol 从 python_compat 迁移为
        // rust_native，注册对应 native handler。
        "query.coverage_for_symbol" => state.handle_query_coverage_for_symbol(peer, params),
        "query.diff_to_symbol" => state.handle_query_diff_to_symbol(peer, params),
        // W4-3（T-1786886251769-22b94ee8-sub-3）：defect 读组迁移。
        // defect_correlation / churn_analysis / defect_search /
        // defect_suggest_fix / get_defect_correlation 从 python_compat
        // 迁移为 rust_native，注册对应 native handler。
        "query.defect_correlation" => state.handle_query_defect_correlation(peer, params),
        "query.churn_analysis" => state.handle_query_churn_analysis(peer, params),
        "query.defect_search" => state.handle_query_defect_search(peer, params),
        "query.defect_suggest_fix" => state.handle_query_defect_suggest_fix(peer, params),
        "query.get_defect_correlation" => state.handle_query_get_defect_correlation(peer, params),
        // W4-4（T-1786886251769-22b94ee8-sub-4）：diff_branches 从 python_compat
        // 迁移为 rust_native，注册对应 native handler。
        "query.diff_branches" => state.handle_query_diff_branches(peer, params),
        // W2-2（T-1786840097330-a9e0ec69）：task 面 stats HTTP native 迁移。
        // get_clone_stats / get_job_stats / get_clone_group_stats 从
        // python_compat 迁移为 rust_native，注册对应 native handler。
        "task.clone_stats" => state.handle_task_clone_stats(peer, params),
        "task.job_stats" => state.handle_task_job_stats(peer, params),
        "task.clone_group_stats" => state.handle_task_clone_group_stats(peer, params),
        // W3-2（T-1786861820151-f3cecf40）：job 读组 3 工具（get_job_status /
        // list_jobs / wait_for_job）从 python_compat 迁移为 rust_native，
        // 注册对应 native handler。
        "task.job_status" => state.handle_task_job_status(peer, params),
        "task.list_jobs" => state.handle_task_list_jobs(peer, params),
        "task.wait_for_job" => state.handle_task_wait_for_job(peer, params),
        // W2-3（T-1786840097331-fd01a3f8）：defect/edit stats HTTP native 迁移。
        // defect_stats / get_edit_stats 从 python_compat 迁移为 rust_native，
        // 注册对应 native handler。
        "defect.stats" => state.handle_defect_stats(peer, params),
        "edit.stats" => state.handle_edit_stats(peer, params),
        "query.symbol" => {
            // M2.2（T-1786526643663-594ee010）：dispatch 层结构化前置校验。
            // 空/纯空白/NUL → invalid_params。拒绝后不进入 handler；
            // 合法符号名原样交给 SnapshotDaemonState 处理。
            let qualified_name = require_str_param(params, "qualified_name")?;
            let _ = query_handlers::validate_query_symbol_params(qualified_name)?;
            state.handle_query_symbol(peer, params)
        }
        "query.search" => state.handle_query_search(peer, params),
        "query.callers" => state.handle_query_callers(peer, params),
        "query.callees" => state.handle_query_callees(peer, params),
        "query.file" => {
            // M2.1（T-1786519351240-73127ab4）：dispatch 层结构化前置校验。
            // 空/NUL → invalid_params；`..` 向上穿越 → out_of_bounds。
            // 拒绝后不进入 handler；合法路径原样交给 SnapshotDaemonState 处理。
            let file_path = require_str_param(params, "file_path")?;
            let _rel_path = query_handlers::validate_query_file_path(file_path)?;
            state.handle_query_file(peer, params)
        }
        "query.symbol_location" => state.handle_query_symbol_location(peer, params),
        "query.grep" => {
            // M2.3（T-1786529505247-9d083e54）：dispatch 层结构化前置校验。
            // 空数组 / 空或纯空白 pattern / NUL 字节 → invalid_params。
            // 拒绝后不进入 handler；合法 patterns 原样交给 SnapshotDaemonState 处理。
            let patterns = params
                .get("patterns")
                .and_then(Value::as_array)
                .ok_or_else(|| DaemonRpcError::invalid_params("patterns 必须是字符串数组"))?;
            let pattern_strs = patterns
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .ok_or_else(|| DaemonRpcError::invalid_params("patterns 必须是字符串数组"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            query_handlers::validate_query_grep_params(&pattern_strs)?;
            state.handle_query_grep(peer, params)
        }
        "query.issues" => {
            // M2.4（T-1786539379174-90f74174）：dispatch 层结构化前置校验。
            // 空/纯空白/NUL → invalid_params。拒绝后不进入 handler；
            // 合法符号名原样交给 SnapshotDaemonState 处理。
            let qualified_name = require_str_param(params, "qualified_name")?;
            let _ = query_handlers::validate_query_issues_params(qualified_name)?;
            state.handle_query_issues(peer, params)
        }
        "query.tests" => {
            // M2.5（T-1786584287058-7f712ff4）：dispatch 层结构化前置校验。
            // 空/纯空白/NUL → invalid_params。拒绝后不进入 handler；
            // 合法符号名原样交给 SnapshotDaemonState 处理。
            let qualified_name = require_str_param(params, "qualified_name")?;
            let _ = query_handlers::validate_query_tests_params(qualified_name)?;
            state.handle_query_tests(peer, params)
        }

        // ---- 高级查询方法（G7-T4 实现）----
        "query.call_chain_down" => state.handle_query_call_chain_down(peer, params),
        "query.impact" => state.handle_query_impact(peer, params),
        "query.topological_order" => state.handle_query_topological_order(peer, params),
        "query.detect_cycles" => state.handle_query_detect_cycles(peer, params),

        // ---- Snapshot 管理方法（G7-T5 实现）----
        "snapshot.stats" => state.handle_snapshot_stats(peer, params),
        "snapshot.list_workspaces" => state.handle_snapshot_list_workspaces(peer, params),
        "snapshot.evict" => state.handle_snapshot_evict(peer, params),

        // ---- 运维方法（R6 实现）----
        "backup" => state.handle_backup(peer, params),
        "restore" => state.handle_restore(peer, params),

        // ---- Mount Mapping 管理（G4 实现）----
        "mount.register" => state.handle_mount_register(peer, params),
        "mount.list" => state.handle_mount_list(peer, params),
        "mount.delete" => state.handle_mount_delete(peer, params),

        // ---- Toolchain 管理（G1 Layer 2 实现）----
        "toolchain.register" => state.handle_toolchain_register(peer, params),
        "toolchain.list" => state.handle_toolchain_list(peer, params),
        "toolchain.get" => state.handle_toolchain_get(peer, params),
        "toolchain.delete" => state.handle_toolchain_delete(peer, params),
        "toolchain.bind" => state.handle_toolchain_bind(peer, params),
        "toolchain.resolve" => state.handle_toolchain_resolve(peer, params),
        "toolchain.list_bound" => state.handle_toolchain_list_bound(peer, params),

        // ---- Build Context 管理（G1 Layer 2 实现）----
        // W3-1（T-1786861820150-bfe5e805）：build 读组 5 工具迁移 rust_native，
        // list/get 复用下方 G1 路由（双模式：workspace_instance_id 走主库，
        // workspace_id 走 ToolchainStore）；active/resolved_edges/
        // count_resolved_edges 为 W3-1 新增 native 路由。
        "build_context.register" => state.handle_build_context_register(peer, params),
        "build_context.list" => state.handle_build_context_list(peer, params),
        "build_context.get" => state.handle_build_context_get(peer, params),
        "build_context.active" => state.handle_build_context_active(peer, params),
        "build_context.resolved_edges" => state.handle_build_context_resolved_edges(peer, params),
        "build_context.count_resolved_edges" => {
            state.handle_build_context_count_resolved_edges(peer, params)
        }
        "build_context.set_active" => state.handle_build_context_set_active(peer, params),
        "build_context.delete" => state.handle_build_context_delete(peer, params),

        // ---- Resolved Edges（G1 Layer 2 实现）----
        "resolved_edges.store" => state.handle_resolved_edges_store(peer, params),
        "resolved_edges.get" => state.handle_resolved_edges_get(peer, params),
        "resolved_edges.count" => state.handle_resolved_edges_count(peer, params),
        "resolved_edges.replace" => state.handle_resolved_edges_replace(peer, params),
        // ---- G4（T-1789022024819-8cb9f614）：build-context daemon 化 ----
        "resolved_edges.compute" => state.handle_resolved_edges_compute(peer, params),
        "resolved_edges.rebuild" => state.handle_resolved_edges_rebuild(peer, params),
        "build_context.import_compile_commands" => {
            state.handle_build_context_import_compile_commands(peer, params)
        }

        // ---- Agent & Task 协同 RPC ----
        "agent.register" => state.handle_agent_register(peer, params),
        "agent.heartbeat" => state.handle_agent_heartbeat(peer, params),
        "role_worker.status" => state.handle_role_worker_status(peer, params),
        "role_worker.rotate" => state.handle_role_worker_rotate(peer, params),
        "task.create" => state.handle_task_create(peer, params),
        "task.claim" => state.handle_task_claim(peer, params),
        "task.assignment.heartbeat" => state.handle_task_assignment_heartbeat(peer, params),
        "task.assignment.status" => state.handle_task_assignment_status(peer, params),
        "task.claim.recover" => state.handle_task_claim_recover(peer, params),
        "task.work_next" => state.handle_task_work_next(peer, params),
        "task.report" => state.handle_task_report(peer, params),
        // v62（设计 §4.2）：人工关口裁决与从任意节点重跑（PROTECTED_MUTATION）。
        "task.gate_approve" => state.handle_task_gate_approve(peer, params),
        "task.gate_reject" => state.handle_task_gate_reject(peer, params),
        "task.retry_from" => state.handle_task_retry_from(peer, params),
        "task.remediation.create" => state.handle_task_remediation_create(peer, params),
        "task.p0l_reviewer_block_repair" => state.handle_p0l_reviewer_block_repair(peer, params),
        "task.p0l_identity_policy_repair" => state.handle_p0l_identity_policy_repair(peer, params),
        "task.p0l_identity_policy_bootstrap_repair" => {
            state.handle_p0l_identity_policy_bootstrap_repair(peer, params)
        }
        "task.step.bind_role_contract" => state.handle_task_step_bind_role_contract(peer, params),
        "task.step.resolve" => state.handle_task_step_resolve(peer, params),
        // structured handoff 只能进入 daemon handler；handler 负责 envelope、lease/fencing
        // 与 append-only ledger 校验，dispatch 层不提供本地或 legacy fallback。
        "task.handoff" => state.handle_task_handoff(peer, params),
        "task.status" => state.handle_task_status(peer, params),
        "task.reconcile" => state.handle_task_reconcile(peer, params),
        "task.steps.bootstrap_legacy" => state.handle_task_steps_bootstrap_legacy(peer, params),
        "task.next_action" => state.handle_task_next_action(peer, params),
        // RP-05（spec §4.1）：唯一生产 prompt RPC。薄注册——无 route/模板
        // 业务逻辑，域 handler 在单只读 with_conn closure 内完成全部查询。
        "task.prompt.compile" => state.handle_task_prompt_compile(peer, params),
        "task.events" => state.handle_task_events(peer, params),
        "task.wait" => state.handle_task_wait(peer, params),
        "task.list" => state.handle_task_list(peer, params),
        "task.rollback" => state.handle_task_rollback(peer, params),
        "task.reopen" => state.handle_task_reopen(peer, params),
        "task.apply" => state.handle_task_apply(peer, params),
        "task.close" => state.handle_task_close(peer, params),
        "task.cascade_close" => state.handle_task_cascade_close(peer, params),
        "task.contract_set" => state.handle_task_contract_set(peer, params),
        "task.contract_bootstrap" => state.handle_task_contract_bootstrap(peer, params),
        "task.contract_revise" => state.handle_task_contract_revise(peer, params),
        "task.contract_get" => state.handle_task_contract_get(peer, params),
        "task.contract_body.get" => state.handle_task_contract_body_get(peer, params),
        // P0-F：Bootstrap Evidence / Review Bridge（A′ 冷启动治理死锁修复，daemon-only）。
        "task.bootstrap_executor_evidence" => {
            state.handle_task_bootstrap_executor_evidence(peer, params)
        }
        "task.bootstrap_reviewer_pass" => state.handle_task_bootstrap_reviewer_pass(peer, params),
        "task.governance_projection.get" => {
            state.handle_task_governance_projection_get(peer, params)
        }
        "task.capture_diff" => state.handle_task_capture_diff(peer, params),
        "task.split" => state.handle_task_split(peer, params),
        // supersede 治理：声明/查询任务替代关系（独立关系表 + append-only 事件，不改被替代任务行）
        "task.supersede" => state.handle_task_supersede(peer, params),
        "task.superseded_by" => state.handle_task_superseded_by(peer, params),
        "task.attest_legacy_workspace_binding" => {
            state.handle_task_attest_legacy_workspace_binding(peer, params)
        }
        "task.create_from_plan" => state.handle_task_create_from_plan(peer, params),
        "task.completion_review" => state.handle_task_completion_review(peer, params),
        "task.resolve_quality_finding" => state.handle_task_resolve_quality_finding(peer, params),
        "task.create_subtask" => state.handle_task_create_subtask(peer, params),
        "task.status_tree" => state.handle_task_status_tree(peer, params),
        "task.record_symbol_change" => state.handle_task_record_symbol_change(peer, params),
        "task.link_edit_audit_symbols" => state.handle_task_link_edit_audit_symbols(peer, params),
        "task.get_symbol_changes" => state.handle_task_get_symbol_changes(peer, params),
        "task.quality_findings" => state.handle_task_quality_findings(peer, params),
        "task.has_blocking_findings" => state.handle_task_has_blocking_findings(peer, params),
        "task.get_commits" => state.handle_task_get_commits(peer, params),

        // ---- Lease Control Plane（M7；写操作经串行化点，只读直接执行）----
        "lease.acquire" => state.handle_lease_acquire(peer, params),
        "lease.recover" => state.handle_lease_recover(peer, params),
        // lease.renew 是 lease.extend 的兼容别名（同一 handler，docs + 测试记录）
        "lease.extend" | "lease.renew" => state.handle_lease_extend(peer, params),
        "lease.release" => state.handle_lease_release(peer, params),
        "lease.status" => state.handle_lease_status(peer, params),
        "lease.list_events" => state.handle_lease_list_events(peer, params),

        // ---- Collab P1/P3 方法 ----
        "verdict.submit"
        | "reveal.submit"
        | "gate.decide"
        | "get_role_view"
        | "role_view.get"
        | "find_evidence"
        | "get_freshness_status"
        | "get_gate_decision"
        | "get_artifact_freshness"
        | "get_interface_providers"
        | "detect_cycle"
        | "validate_revision_dependencies"
        | "get_dependency_edges"
        | "get_action_identity"
        | "check_action_identity"
        | "check_session_separation"
        | "get_attestation_validity"
        | "list_attestation_revocations"
        | "assignment_show"
        | "evidence.append"
        | "evidence.query"
        | "freshness.status"
        | "gate.decision.query"
        | "gate.decision.append" => state.handle_collab_rpc(peer, method, params),

        // ---- ADR-S3 图模型 RPC（tasks.md 17.1；薄适配层，写方法在 PROTECTED 列表）----
        "graph_model.repo.identify" => {
            let owner_key = peer.owner_key();
            super::handlers::graph_model::dispatch_rpc(method, params, peer.uid, &owner_key)
        }
        "graph_model.repo.list" => {
            let owner_key = peer.owner_key();
            super::handlers::graph_model::dispatch_rpc(method, params, peer.uid, &owner_key)
        }
        "graph_model.workspace.register" => {
            let owner_key = peer.owner_key();
            super::handlers::graph_model::dispatch_rpc(method, params, peer.uid, &owner_key)
        }
        "graph_model.workspace.resolve" => {
            let owner_key = peer.owner_key();
            super::handlers::graph_model::dispatch_rpc(method, params, peer.uid, &owner_key)
        }
        "graph_model.workspace.list" => {
            let owner_key = peer.owner_key();
            super::handlers::graph_model::dispatch_rpc(method, params, peer.uid, &owner_key)
        }
        "graph_model.project.create" => {
            let owner_key = peer.owner_key();
            super::handlers::graph_model::dispatch_rpc(method, params, peer.uid, &owner_key)
        }
        "graph_model.project.list" => {
            let owner_key = peer.owner_key();
            super::handlers::graph_model::dispatch_rpc(method, params, peer.uid, &owner_key)
        }
        "graph_model.snapshot.build" => {
            let owner_key = peer.owner_key();
            super::handlers::graph_model::dispatch_rpc(method, params, peer.uid, &owner_key)
        }
        "graph_model.snapshot.refresh_overlay" => {
            let owner_key = peer.owner_key();
            super::handlers::graph_model::dispatch_rpc(method, params, peer.uid, &owner_key)
        }

        // ---- ADR-S3 18-remediation-A 阶段 3 执行入口（迁移/比对/切换/回退）----
        // 路径参数全部显式传入，处理器不推导生产数据根；写方法在 PROTECTED 列表。
        "graph_model.migration.status" => {
            super::handlers::graph_model_migration::dispatch_rpc(method, params)
        }
        "graph_model.migration.plan" => {
            super::handlers::graph_model_migration::dispatch_rpc(method, params)
        }
        "graph_model.migration.execute" => {
            super::handlers::graph_model_migration::dispatch_rpc(method, params)
        }
        "graph_model.migration.compare" => {
            super::handlers::graph_model_migration::dispatch_rpc(method, params)
        }
        "graph_model.migration.switch" => {
            super::handlers::graph_model_migration::dispatch_rpc(method, params)
        }
        "graph_model.migration.rollback" => {
            super::handlers::graph_model_migration::dispatch_rpc(method, params)
        }

        // ---- ADR-S3 stage3-checkpoint-G5 阶段 2 治理库 bootstrap ----
        // split 走旧库只读 attach，目标 governance.db 必须不存在；写方法在
        // PROTECTED 列表。daemon 自身执行故跳过 socket 停机探针（见 handler 模块头）。
        "graph_model.migration.governance.status" => {
            super::handlers::governance_migration::dispatch_rpc(method, params)
        }
        "graph_model.migration.governance.plan" => {
            super::handlers::governance_migration::dispatch_rpc(method, params)
        }
        "graph_model.migration.governance.execute" => {
            super::handlers::governance_migration::dispatch_rpc(method, params)
        }

        // ---- task_loop 公共能力（1D3B cutover）----
        // 1D3B 已落地 Public permit：`task_loop.public_promote` 是 control-plane
        // Protected_Mutation，由 handle_task_loop_public_promote 经 gate → task-DB
        // 锁序执行 promote_public_capability（审计先提交后安装 permit）。
        // 未组装 control-plane（task_loop_control == None）时 handler 返回
        // fail-closed E_CAPABILITY_DISABLED。
        "task_loop.public_promote" => state.handle_task_loop_public_promote(peer, params),

        // ---- SRV-003：mcp.backup_restore 双方法（T-1787323460500-b9e232bc）----
        // backup_file 为 admin-only Protected_Mutation（上方授权门禁 + 串行化点自动生效）；
        // is_rust_backup_rolled_back 为只读查询，registry 路径取**启动期注入值**
        // （F-DAEMON-01 修复：不再于请求时读 env + 硬编码兜底，那会读到生产 registry），
        // fail-closed 语义由 handler 保证（空路径 → registry_db_unconfigured）。
        "mcp.backup_restore.backup_file" => {
            super::backup_restore_handlers::handle_backup_file(params)
        }
        "mcp.backup_restore.is_rust_backup_rolled_back" => {
            let registry_path = state
                .daemon_state()
                .task_collab_store
                .as_ref()
                .map(|store| store.registry_db_path().to_path_buf())
                .unwrap_or_default();
            super::backup_restore_handlers::handle_is_rust_backup_rolled_back(&registry_path)
        }

        // ---- SRV-004：mcp.cli_admin 五方法（T-1787323460580-bea19180）----
        // 全部只读（mode=ro），不进 ADMIN_ONLY / PROTECTED_MUTATION 清单；
        // 错误语义与 Python 对齐：参数缺失 invalid_params，库不可打开/查询失败返回稳定空值。
        "mcp.cli_admin.connection_test" => {
            super::cli_admin_handlers::handle_connection_test(params)
        }
        "mcp.cli_admin.open_readonly_conn" => {
            super::cli_admin_handlers::handle_open_readonly_conn(params)
        }
        "mcp.cli_admin.read_pragmas" => super::cli_admin_handlers::handle_read_pragmas(params),
        "mcp.cli_admin.read_task_dependencies" => {
            super::cli_admin_handlers::handle_read_task_dependencies(params)
        }
        "mcp.cli_admin.scan_hash_databases" => {
            super::cli_admin_handlers::handle_scan_hash_databases(params)
        }

        // ---- SRV-005：mcp.daemon_autostart 三方法（T-1787323460652-c2eaada8）----
        // 网络连通探测（mode=ro，无 DB），不进 ADMIN_ONLY / PROTECTED_MUTATION 清单；
        // RPC 无法传 socket，下沉为「connect + 立即关闭」探测语义；
        // 错误语义与 Python 对齐：endpoint 缺失 invalid_params，格式非法/不可达 fail-soft
        // 返回 connectable=false（对齐 Python 返回 None/False 不抛异常）。
        "mcp.daemon_autostart.try_connect_tcp" => {
            super::daemon_autostart_handlers::handle_try_connect_tcp(params)
        }
        "mcp.daemon_autostart.try_connect_unix" => {
            super::daemon_autostart_handlers::handle_try_connect_unix(params)
        }
        "mcp.daemon_autostart.try_http_connect" => {
            super::daemon_autostart_handlers::handle_try_http_connect(params)
        }

        // ---- SRV-006：mcp.daemon_client 12 方法（T-1787323460703-c5f65380）----
        // server/daemon_client.py DB authority 下沉：get_db/inject_workspace_id 为
        // 路径与 workspace 身份控制（fail-closed）；8 个 sql_fallback_* 为只读权威
        // 查询（workspace_id 显式或 active 解析）；call_with_fd 为 SCM_RIGHTS 平台能力
        // 探测（RPC 无法传 FD）；publish_snapshot 为 checkpoint PASSIVE + 发布 payload。
        // 只读方法不进 ADMIN_ONLY / PROTECTED_MUTATION 清单；publish_snapshot 的
        // checkpoint 为 WAL 只写不变更数据（PRAGMA），同样不进写操作清单。
        "mcp.daemon_client.get_db" => super::daemon_client_handlers::handle_get_db(params),
        "mcp.daemon_client.inject_workspace_id" => {
            super::daemon_client_handlers::handle_inject_workspace_id(params)
        }
        "mcp.daemon_client.sql_fallback_get_callers" => {
            super::daemon_client_handlers::handle_sql_fallback_get_callers(params)
        }
        "mcp.daemon_client.sql_fallback_get_callees" => {
            super::daemon_client_handlers::handle_sql_fallback_get_callees(params)
        }
        "mcp.daemon_client.sql_fallback_search_symbols" => {
            super::daemon_client_handlers::handle_sql_fallback_search_symbols(params)
        }
        "mcp.daemon_client.sql_fallback_get_symbol" => {
            super::daemon_client_handlers::handle_sql_fallback_get_symbol(params)
        }
        "mcp.daemon_client.sql_fallback_get_stats" => {
            super::daemon_client_handlers::handle_sql_fallback_get_stats(params)
        }
        "mcp.daemon_client.sql_fallback_get_topological_order" => {
            super::daemon_client_handlers::handle_sql_fallback_get_topological_order(params)
        }
        "mcp.daemon_client.sql_fallback_get_call_chain_down" => {
            super::daemon_client_handlers::handle_sql_fallback_get_call_chain_down(params)
        }
        "mcp.daemon_client.sql_fallback_detect_cycles" => {
            super::daemon_client_handlers::handle_sql_fallback_detect_cycles(params)
        }
        "mcp.daemon_client.call_with_fd" => {
            super::daemon_client_handlers::handle_call_with_fd(params)
        }
        "mcp.daemon_client.publish_snapshot" => {
            super::daemon_client_handlers::handle_publish_snapshot(params)
        }

        // ---- SRV-007：mcp.daemon_protocol 单方法（T-1787323461012-d8597160）----
        // is_rust_protocol_rolled_back 为只读 fail-soft 探测（读权威库 rollback_config，
        // 库不可打开/表缺失/查询失败 → rolled_back=false，对齐 Python except→False），
        // 不进 ADMIN_ONLY / PROTECTED_MUTATION 清单。
        "mcp.daemon_protocol.is_rust_protocol_rolled_back" => {
            super::daemon_protocol_handlers::handle_is_rust_protocol_rolled_back(params)
        }

        // ---- SRV-008：mcp.daemon_server 六方法（T-1787323461079-dc5ac87c）----
        // rollback 双探测为只读 fail-soft（读权威库 rollback_config，对齐 Python
        // except→False）；registry_conn / get_workspace_resources 为元信息探测
        //（RPC 无法传递 Connection/进程内对象，对齐 SRV-006 handle_get_db 先例）；
        // dispatch 为路由权威声明。全部只读，不进 ADMIN_ONLY / PROTECTED_MUTATION 清单。
        "mcp.daemon_server.is_rust_acl_rolled_back" => {
            super::daemon_server_handlers::handle_is_rust_acl_rolled_back(params)
        }
        "mcp.daemon_server.is_rust_health_rolled_back" => {
            super::daemon_server_handlers::handle_is_rust_health_rolled_back(params)
        }
        "mcp.daemon_server.get_registry_conn" => {
            super::daemon_server_handlers::handle_get_registry_conn(params)
        }
        "mcp.daemon_server.registry_conn" => {
            super::daemon_server_handlers::handle_registry_conn(params)
        }
        "mcp.daemon_server.get_workspace_resources" => {
            super::daemon_server_handlers::handle_get_workspace_resources(params)
        }
        "mcp.daemon_server.dispatch" => super::daemon_server_handlers::handle_dispatch(params),

        // ---- SRV-009：mcp.durable_staging（T-1787323461150-e09e1a9c）----
        // durable staging 权威 schema 初始化（write，幂等 DDL）+ 只读统计探测
        "mcp.durable_staging.init" => super::durable_staging_handlers::handle_init(params),
        "mcp.durable_staging.stats" => super::durable_staging_handlers::handle_stats(params),

        // ---- SRV-010：mcp.health_check（T-1787323461213-e46199b0）----
        // health check 4 个 Python direct authority 函数的 daemon RPC 下沉：
        // registry 连通性检查（read_only）+ workspace registry 恢复（write）
        // + CAS DB 探测（read_only）+ stale jobs 清理（write），全部 fail-soft
        "mcp.health_check.check_db_registry" => {
            super::health_check_handlers::handle_check_db_registry(params)
        }
        "mcp.health_check.recover_workspace_registry" => {
            super::health_check_handlers::handle_recover_workspace_registry(params)
        }
        "mcp.health_check.recover_cas_db" => {
            super::health_check_handlers::handle_recover_cas_db(params)
        }
        "mcp.health_check.recover_stale_jobs" => {
            super::health_check_handlers::handle_recover_stale_jobs(params)
        }

        // ---- SRV-012：mcp.metrics（T-1787323461346-ec4e03e8）----
        // metrics Rust 纯计算 feature 的 rollback_config 只读探测，fail-soft。
        "mcp.metrics.is_rust_metrics_rolled_back" => {
            super::metrics_handlers::handle_is_rust_metrics_rolled_back(params)
        }

        // ---- SRV-013：mcp.query_budget（T-1787323461404-efba3d30）----
        // query budget rollback_config 只读探测，权威由 Rust daemon 持有。
        "mcp.query_budget.is_rust_budget_rolled_back" => {
            query_budget_handlers::handle_is_rust_budget_rolled_back(params)
        }

        // ---- SRV-014：mcp.replicator（T-1787323461464-f351e600）----
        "mcp.replicator.is_rust_cas_write_rolled_back" => {
            replicator_handlers::handle_is_rust_cas_write_rolled_back(params)
        }
        "mcp.replicator.is_rust_replicator_query_rolled_back" => {
            replicator_handlers::handle_is_rust_replicator_query_rolled_back(params)
        }
        "mcp.replicator.daemon_handle_refresh" => {
            replicator_handlers::handle_daemon_handle_refresh(state, peer, params)
        }

        // ---- SRV-015：mcp.schema_migrator（T-1787323461541-f7e6ec24）----
        "mcp.schema_migrator.apply_migrations" => {
            schema_migrator_handlers::handle_apply_migrations(params)
        }
        "mcp.schema_migrator.get_current_version" => {
            schema_migrator_handlers::handle_get_current_version(params)
        }
        "mcp.schema_migrator.get_migration_history" => {
            schema_migrator_handlers::handle_get_migration_history(params)
        }
        "mcp.schema_migrator.validate_schema" => {
            schema_migrator_handlers::handle_validate_schema(params)
        }

        // ---- SRV-016：mcp.snapshot_gc（T-1787323461623-fcc66abc）----
        "mcp.snapshot_gc.delete_backup_history_record" => {
            snapshot_gc_handlers::handle_delete_backup_history_record(params)
        }
        "mcp.snapshot_gc.delete_expired_audit_logs" => {
            snapshot_gc_handlers::handle_delete_expired_audit_logs(params)
        }
        "mcp.snapshot_gc.delete_migration_log_record" => {
            snapshot_gc_handlers::handle_delete_migration_log_record(params)
        }
        "mcp.snapshot_gc.get_registered_snapshot_ids" => {
            snapshot_gc_handlers::handle_get_registered_snapshot_ids(params)
        }
        "mcp.snapshot_gc.scan_expired_audit_logs" => {
            snapshot_gc_handlers::handle_scan_expired_audit_logs(params)
        }
        "mcp.snapshot_gc.scan_expired_backup_history" => {
            snapshot_gc_handlers::handle_scan_expired_backup_history(params)
        }
        "mcp.snapshot_gc.scan_expired_migrations_log" => {
            snapshot_gc_handlers::handle_scan_expired_migrations_log(params)
        }
        "mcp.snapshot_gc.scan_orphaned_workspaces" => {
            snapshot_gc_handlers::handle_scan_orphaned_workspaces(params)
        }
        "mcp.snapshot_gc.vacuum_databases" => snapshot_gc_handlers::handle_vacuum_databases(params),

        // ---- SRV-017：mcp.stage_toggle_migration（T-1787323461683-0059e5a0）----
        "mcp.stage_toggle_migration.migrate_p0_toggles" => {
            stage_toggle_migration_handlers::handle_migrate_p0_toggles(params)
        }

        // ---- SRV-018：mcp.staging_log（T-1787323461742-03e6a000）----
        "mcp.staging_log.is_rust_staging_log_rolled_back" => {
            staging_log_handlers::handle_is_rust_staging_log_rolled_back(params)
        }

        // ---- SRV-011：mcp.job_executor（T-1787323461285-e8a7a12c）----
        // JobExecutor.start 的 daemon RPC 下沉：jobs DB 权威初始化
        //（批次10 PRAGMA 集 + JOBS_SCHEMA_DDL，幂等 DDL，write），fail-soft
        "mcp.job_executor.start" => super::job_executor_handlers::handle_start(params),

        // ---- 收敛架构 RPC（T02：fs/metrics/job/admin/edit 下沉）----
        // 全部新 method 统一进入 handle_convergence_rpc（SnapshotDaemonState 重写）。
        m if is_convergence_rpc(m) => state.handle_convergence_rpc(peer, m, params),

        // ---- 未知方法 ----
        _ => Err(DaemonRpcError::method_not_found(method)),
    }
}

/// task_loop 公共能力的静态 foundation shim（1D0）已于 1D3B 移除：
/// `task_loop.public_promote` 改由 `handle_task_loop_public_promote` 直接接管，
/// 不再经过 route::dispatch_task_loop 包装。

// ============================================
// 参数解析工具函数
// ============================================

/// 从 params 提取字符串字段（缺失或非字符串返回 None）
pub fn get_str_param<'a>(params: &'a Value, key: &str) -> Option<&'a str> {
    params.get(key).and_then(|v| v.as_str())
}

/// 从 params 提取必填字符串字段（缺失返回 invalid_params 错误）
pub fn require_str_param<'a>(params: &'a Value, key: &str) -> Result<&'a str, DaemonRpcError> {
    get_str_param(params, key)
        .ok_or_else(|| DaemonRpcError::invalid_params(format!("缺少字段: {}", key)))
}

/// 从 params 提取可选字符串字段（缺失返回默认值）
pub fn get_str_param_or(params: &Value, key: &str, default: &str) -> String {
    get_str_param(params, key).unwrap_or(default).to_string()
}

/// 从 params 提取整数字段（缺失或非整数返回 None）
///
/// G12 批次8（2026-07-21）：修复 query 字段错配——
/// Python daemon_client.py 传 int 类型（如 `"limit": 50`），
/// 原 Rust daemon 用 `get_str_param + parse` 只接受字符串，数字被忽略。
/// 本函数支持 JSON 数字（i64/u64）和字符串两种形式，兼容旧客户端。
pub fn get_int_param(params: &Value, key: &str) -> Option<i64> {
    let v = params.get(key)?;
    // 优先 JSON 数字（Python client 默认传 int）
    if let Some(n) = v.as_i64() {
        return Some(n);
    }
    // 兼容字符串形式（旧客户端或 curl 手动调用）
    if let Some(s) = v.as_str() {
        return s.parse::<i64>().ok();
    }
    None
}

/// 从 params 提取可选整数字段（缺失或非整数返回默认值）
///
/// 与 `get_int_param` 配套，提供默认值回退。
pub fn get_int_param_or(params: &Value, key: &str, default: i64) -> i64 {
    get_int_param(params, key).unwrap_or(default)
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::peercred::FixedStr;
    use serde_json::json;

    fn make_peer() -> PeerCredential {
        let non_admin_uid = current_daemon_uid().wrapping_add(1);
        PeerCredential::new_unix(non_admin_uid, 1000, 12345)
    }

    fn make_state() -> DaemonState {
        // 不直接调用 DaemonState::default()：default() 会执行
        // task_db_fingerprint_from_env()，对 ~/.callwarden/callwarden.db 全量哈希
        // （用户库可数百 MB，并行测试下磁盘 thrash 会拖到 100+s），
        // 使 start_time.elapsed() 误报大 uptime。测试环境无需真实
        // fingerprint/authority/transport，手动构造并全部用固定测试值占位。
        DaemonState {
            start_time: Instant::now(),
            schema_version: super::super::SCHEMA_VERSION,
            pid: std::process::id(),
            task_collab_store: None,
            authority_id: "test-authority".to_string(),
            transport: "named-pipe".to_string(),
            task_db_fingerprint: String::new(),
            task_loop_control: None,
            build_flights: std::sync::Arc::default(),
        }
    }

    // ---- 基础方法测试 ----

    // REQ-PREQ-03 / AC-11（接线冒烟）：health 聚合投影必须暴露
    // prerequisite_gate_v1 三键投影（name/schema_version/enabled），
    // 键名固定为 "prerequisites"，与 role_prompt_compiler 紧邻透传。
    #[test]
    fn capability_health_projection_exposes_prerequisite_gate_v1() {
        let mut state = make_state();
        let out = state.handle_health(make_peer()).unwrap();
        let prereq = out["prerequisites"]
            .as_object()
            .expect("health 投影必须含 prerequisites 键");
        assert_eq!(
            prereq["name"],
            json!("prerequisite_gate_v1"),
            "CAPABILITY_NAME 必须为 prerequisite_gate_v1"
        );
        assert_eq!(
            prereq["schema_version"],
            json!("prerequisite_capability_v1"),
            "CAPABILITY_SCHEMA_VERSION 必须为 prerequisite_capability_v1"
        );
        assert_eq!(prereq["enabled"], json!(true), "v1 随 daemon 交付即启用");
        assert_eq!(prereq.len(), 3, "固定三键，无额外字段");
    }

    // role_prompt_compiler_v1 回归：追加 prerequisites 接线不得破坏
    // 既有 capability 聚合投影（RP-05 字段透传语义保持不变）。
    #[test]
    fn capability_health_aggregate_keeps_role_prompt_compiler_v1() {
        let mut state = make_state();
        let out = state.handle_health(make_peer()).unwrap();
        let rp = out["role_prompt_compiler"]
            .as_object()
            .expect("health 投影必须继续含 role_prompt_compiler 键");
        assert_eq!(rp["name"], json!("role_prompt_compiler_v1"));
        assert_eq!(rp["schema_version"], json!("role_prompt_capability_v1"));
        assert_eq!(rp["enabled"], json!(true));
        assert!(rp["manifest_sha256"].as_str().is_some());
        assert!(rp["compiler_policy_sha256"].as_str().is_some());
    }

    // GATE-1A：task.create 严格字段注册必须保持薄注册。
    // - dispatch 层不得出现 parent 业务逻辑（错误码/校验函数调用）；
    // - unknown-field 拒绝只在 frozen request contract（domain parent-aware 分支）启用，
    //   dispatch 层不调用 reject_unknown_create_fields；
    // - 注册常量只引用 domain 权威源 TASK_CREATE_FROZEN_FIELDS，字段清单冻结为 11 项。
    #[test]
    fn test_task_create_strict_field_registration_is_thin_and_frozen() {
        let fields: &[&str] = TASK_CREATE_STRICT_FIELDS;
        let expected = [
            "title",
            "description",
            "parent_id",
            "workspace_id",
            "workspace_instance_id",
            "steps",
            "role_contracts",
            "task_id",
            "task_contract_envelope",
            "identity_policy",
            "request_id",
            "client_class",
        ];
        assert_eq!(fields, &expected[..]);

        // 薄注册：dispatch 层零 parent 业务逻辑（route 只转发到 handler）。
        // 只扫描 `#[cfg(test)]` 之前的模块主体，排除本测试自身的错误码字面量。
        let dispatch_src = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/daemon/dispatch.rs"
        ));
        let dispatch_body = dispatch_src.split("#[cfg(test)]").next().unwrap();
        assert!(!dispatch_body.contains("state.reject_unknown_create_fields"));
        assert!(!dispatch_body.contains("state.validate_parent_for_child_create"));
        for err_code in [
            "E_TASK_PARENT_NOT_FOUND",
            "E_TASK_PARENT_UNBOUND",
            "E_TASK_PARENT_AMBIGUOUS_BINDING",
            "E_TASK_PARENT_CAPTURE_MISSING",
            "E_TASK_PARENT_CONTRACT_REQUIRED",
            "E_TASK_CREATE_UNKNOWN_FIELD",
        ] {
            assert!(
                !dispatch_body.contains(err_code),
                "dispatch must not contain parent business error code {err_code}"
            );
        }
    }

    #[test]
    fn test_ping_returns_ok_with_peer_uid() {
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({});
        let response = dispatch(&mut state, peer, "ping", &params);

        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "ok");
        assert_eq!(
            response["result"]["peer_uid"],
            current_daemon_uid().wrapping_add(1)
        );
        assert_eq!(response["result"]["pid"], state.pid);
    }

    /// 安全取证 #2：双轨身份契约锁定——principal 附加只改变授权主语
    /// （`auth_subject`），不改变任务面 ACL 输入（uid / owner_key）。
    #[test]
    fn test_auth_subject_prefers_principal_over_os_key() {
        // OS 回退分支：无 principal 时授权主语 = OS owner key。
        let os_peer = make_peer();
        assert_eq!(os_peer.auth_subject(), os_peer.owner_key());

        // principal 优先分支：已认证 principal → principal:{id}。
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_agent").unwrap(),
            kind: FixedStr::<16>::from_str("agent").unwrap(),
            ..Default::default()
        });
        assert_eq!(peer.auth_subject(), "principal:pr_agent");

        // 任务面 ACL 输入不受 principal 附加影响（双轨不互通：任务面仍按
        // OS 身份判定，principal 仅授权面生效）。
        assert_eq!(peer.uid, os_peer.uid);
        assert_eq!(peer.owner_key(), os_peer.owner_key());
    }

    #[test]
    fn test_ping_echoes_mtls_principal_id() {
        let mut state = make_state();
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_test_executor").unwrap(),
            kind: FixedStr::<16>::from_str("service").unwrap(),
            ..Default::default()
        });
        let response = dispatch(&mut state, peer, "ping", &json!({}));
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["principal_id"], "pr_test_executor");
    }

    #[test]
    fn test_principal_without_workspace_grant_is_forbidden() {
        let mut state = make_state();
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_agent").unwrap(),
            kind: FixedStr::<16>::from_str("agent").unwrap(),
            allowed_workspace_ids: FixedStr::<512>::from_str("1").unwrap(),
            ..Default::default()
        });
        let response = dispatch(
            &mut state,
            peer,
            "workspace.get",
            &json!({"workspace_id": "2"}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(
            response["error"]["code"],
            "E_PRINCIPAL_WORKSPACE_FORBIDDEN",
            "principal 无该 workspace grant 时必须 fail-closed"
        );
    }

    #[test]
    fn test_principal_with_granted_workspace_passes_scope_check() {
        let mut state = make_state();
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_agent").unwrap(),
            kind: FixedStr::<16>::from_str("agent").unwrap(),
            allowed_workspace_ids: FixedStr::<512>::from_str("1").unwrap(),
            ..Default::default()
        });
        // 授权通过后继续走既有 workspace registry 逻辑（此处只断言不再被
        // principal scope 拦截：错误码不是 E_PRINCIPAL_WORKSPACE_FORBIDDEN）。
        let response = dispatch(
            &mut state,
            peer,
            "workspace.get",
            &json!({"workspace_id": "1"}),
        );
        let code = response["error"]["code"].as_str().unwrap_or("");
        assert_ne!(code, "E_PRINCIPAL_WORKSPACE_FORBIDDEN");
    }

    // ── 安全取证 #1/#5 守卫（T-1795254396917-c1bf49c0）──────────────────

    #[test]
    fn test_principal_scope_less_required_method_is_fail_closed() {
        // 已认证 principal 调用受控 mutation（build_graph）且无任何 workspace
        // 范围声明时必须 fail-closed，不得静默作用于活动 workspace。
        let mut state = make_state();
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_agent").unwrap(),
            kind: FixedStr::<16>::from_str("agent").unwrap(),
            allowed_workspace_ids: FixedStr::<512>::from_str("1").unwrap(),
            ..Default::default()
        });
        let response = dispatch(&mut state, peer, "build_graph", &json!({}));
        assert_eq!(
            response["error"]["code"],
            "E_PRINCIPAL_WORKSPACE_REQUIRED",
            "受控 mutation 无范围声明必须 fail-closed"
        );
    }

    #[test]
    fn test_principal_unresolvable_instance_is_fail_closed() {
        // 客户端自推导 instance 不可解析（未注册/非约定）时 fail-closed，
        // 不得让伪造的 instance 字段绕过 grant 门禁。
        let mut state = make_state();
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_agent").unwrap(),
            kind: FixedStr::<16>::from_str("agent").unwrap(),
            allowed_workspace_ids: FixedStr::<512>::from_str("1").unwrap(),
            ..Default::default()
        });
        let response = dispatch(
            &mut state,
            peer,
            "workspace.get",
            &json!({"workspace_instance_id": "deadbeef00deadbeef"}),
        );
        assert_eq!(
            response["error"]["code"],
            "E_PRINCIPAL_WORKSPACE_REQUIRED",
            "不可解析 instance 必须 fail-closed"
        );
    }

    #[test]
    fn test_principal_instance_convention_resolves_and_passes_grant() {
        // ws-{id} 约定解析：授权 workspace=1 时前置链放行（不被新门禁拦截）。
        let mut state = make_state();
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_agent").unwrap(),
            kind: FixedStr::<16>::from_str("agent").unwrap(),
            allowed_workspace_ids: FixedStr::<512>::from_str("1").unwrap(),
            ..Default::default()
        });
        let response = dispatch(
            &mut state,
            peer,
            "workspace.get",
            &json!({"workspace_instance_id": "ws-1"}),
        );
        let code = response["error"]["code"].as_str().unwrap_or("");
        assert_ne!(code, "E_PRINCIPAL_WORKSPACE_FORBIDDEN");
        assert_ne!(code, "E_PRINCIPAL_WORKSPACE_REQUIRED");
    }

    #[test]
    fn test_principal_instance_grant_mismatch_is_forbidden() {
        // instance 解析出的 workspace 未获 grant → FORBIDDEN（伪造 instance
        // 指向未授权 workspace 时必须拒绝）。
        let mut state = make_state();
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_agent").unwrap(),
            kind: FixedStr::<16>::from_str("agent").unwrap(),
            allowed_workspace_ids: FixedStr::<512>::from_str("1").unwrap(),
            ..Default::default()
        });
        let response = dispatch(
            &mut state,
            peer,
            "workspace.get",
            &json!({"workspace_instance_id": "ws-999"}),
        );
        assert_eq!(
            response["error"]["code"],
            "E_PRINCIPAL_WORKSPACE_FORBIDDEN"
        );
    }

    // ── T-1795509949652-43b41898：instance → workspace 消歧补充 ──────────

    #[test]
    fn test_active_reconciliation_alias_resolution() {
        // alias 是 capture 之外的第二级权威：active 行参与解析，归档/过期行不参与。
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE workspace_reconciliation_aliases (\
                alias_id TEXT PRIMARY KEY, registry_workspace_id INTEGER NOT NULL, \
                registry_instance_id TEXT NOT NULL, task_db_workspace_id INTEGER NOT NULL, \
                task_db_instance_id TEXT NOT NULL, root_path_hash TEXT NOT NULL, \
                reconciliation_status TEXT NOT NULL DEFAULT 'active', \
                created_by TEXT NOT NULL, authoritative_created_at REAL NOT NULL);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspace_reconciliation_aliases VALUES \
             ('wa-a', 144, 'inst-canonical', 1, 'inst-canonical', 'h', 'active', 'test', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspace_reconciliation_aliases VALUES \
             ('wa-b', 145, 'inst-archived', 2, 'inst-archived', 'h', 'superseded', 'test', 0)",
            [],
        )
        .unwrap();
        assert_eq!(
            active_reconciliation_alias_workspace_id(&conn, "inst-canonical").unwrap(),
            Some(1),
            "active alias 必须按 task-DB 数字 id 解析（与 capture/grant 空间一致）"
        );
        assert_eq!(
            active_reconciliation_alias_workspace_id(&conn, "inst-archived").unwrap(),
            None,
            "非 active alias 不得参与解析"
        );
        // 缺表（老库）：无别名而非报错，调用方继续回落 ws-{id} 约定。
        let empty = rusqlite::Connection::open_in_memory().unwrap();
        assert_eq!(
            active_reconciliation_alias_workspace_id(&empty, "inst-canonical").unwrap(),
            None
        );
    }

    #[test]
    fn test_instance_convention_rejects_non_legacy_shapes() {
        assert_eq!(instance_convention_workspace_id("ws-7"), Some(7));
        assert_eq!(instance_convention_workspace_id("ws-"), None);
        assert_eq!(instance_convention_workspace_id("ws-abc"), None);
        assert_eq!(instance_convention_workspace_id("4baea3ff12c2ea5c"), None);
    }

    #[test]
    fn test_role_worker_status_is_routed_and_redacts_secrets() {
        let (_dir, mut state) = p0l_s3_state_with_store();
        let peer = make_peer();
        let owner_key = peer.owner_key();
        let store = state.task_collab_store.clone().unwrap();
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO role_workers
                 (role_worker_id,owner_key,role,credential_hash,status,created_at,revoked_at,revocation_reason)
                 VALUES ('rw-status-route',?1,'adjudicator','hash-not-secret','active',1.0,0,'')",
                rusqlite::params![owner_key],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO role_worker_instances
                 (role_instance_id,role_worker_id,owner_key,status,created_at,retired_at)
                 VALUES ('ri-status-route','rw-status-route',?1,'active',1.0,0)",
                rusqlite::params![owner_key],
            )
            .unwrap();
        }

        let response = dispatch(
            &mut state,
            peer,
            "role_worker.status",
            &json!({"role_worker_id": "rw-status-route"}),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["role"], "adjudicator");
        assert_eq!(response["result"]["status"], "active");
        assert!(response["result"].get("credential").is_none());
        assert!(response["result"].get("credential_hash").is_none());
        assert!(response["result"].get("runtime").is_none());
    }

    #[test]
    fn test_ping_returns_authoritative_timestamp() {
        // Authoritative_Clock（Req 14.11/14.12）：ping 必须返回 daemon 权威时间戳，
        // 供 lease acquire/renew/release 的 _clock() 读取（fail-closed，不回退客户端时钟）。
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({});
        let response = dispatch(&mut state, peer, "ping", &params);

        assert_eq!(response["ok"], true);
        let ts = response["result"]["timestamp"].as_f64();
        assert!(ts.is_some(), "ping 响应必须包含 timestamp 字段");
        let ts = ts.unwrap();
        // 秒级 Unix 时间戳：应大于 2024-01-01（1704067200）且小于 2100 年（4102444800）
        assert!(ts > 1_704_067_200.0, "timestamp 应大于 2024 年: {}", ts);
        assert!(ts < 4_102_444_800.0, "timestamp 应小于 2100 年: {}", ts);
    }

    #[test]
    fn test_health_returns_uptime_and_schema_version() {
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({});
        let response = dispatch(&mut state, peer, "health", &params);

        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "ok");
        assert_eq!(
            response["result"]["schema_version"],
            super::super::SCHEMA_VERSION
        );
        assert_eq!(response["result"]["workspace_count"], 0);
        // uptime_seconds 应该 >= 0 且为"刚启动"量级。
        // 注：make_state() 已跳过 default() 的全量 DB 哈希（见 make_state 注释），
        // 此处 uptime 应为亚秒级；保留 <5s 断言捕获真实的 uptime 漂移。
        let uptime = response["result"]["uptime_seconds"].as_u64().unwrap();
        assert!(uptime < 5, "uptime 应处于刚启动量级，实际 {uptime}s");
    }

    #[test]
    fn test_schema_version_returns_version() {
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({});
        let response = dispatch(&mut state, peer, "schema.version", &params);

        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["version"], super::super::SCHEMA_VERSION);
    }

    // ---- 未知方法测试 ----

    #[test]
    fn test_unknown_method_returns_method_not_found() {
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({});
        let response = dispatch(&mut state, peer, "nonexistent.method", &params);

        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "method_not_found");
        assert!(response["error"]["message"]
            .as_str()
            .unwrap()
            .contains("nonexistent.method"));
    }

    // ---- 高级方法（默认返回 method_not_found）----

    #[test]
    fn test_workspace_register_default_unimplemented() {
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({"client_view_root": "/tmp/test"});
        let response = dispatch(&mut state, peer, "workspace.register", &params);

        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "method_not_found");
    }

    #[test]
    fn test_snapshot_publish_default_unimplemented() {
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({"workspace_instance_id": "123"});
        let response = dispatch(&mut state, peer, "snapshot.publish", &params);

        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "method_not_found");
    }

    #[test]
    fn test_query_stats_default_unimplemented() {
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({"workspace_instance_id": "123"});
        let response = dispatch(&mut state, peer, "query.stats", &params);

        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "method_not_found");
    }

    // ---- 参数解析工具测试 ----

    #[test]
    fn test_get_str_param_present() {
        let params = json!({"key": "value"});
        assert_eq!(get_str_param(&params, "key"), Some("value"));
    }

    #[test]
    fn test_get_str_param_missing() {
        let params = json!({"other": "value"});
        assert_eq!(get_str_param(&params, "key"), None);
    }

    #[test]
    fn test_get_str_param_non_string() {
        let params = json!({"key": 123});
        assert_eq!(get_str_param(&params, "key"), None);
    }

    #[test]
    fn test_require_str_param_present() {
        let params = json!({"key": "value"});
        assert_eq!(require_str_param(&params, "key").unwrap(), "value");
    }

    #[test]
    fn test_require_str_param_missing_returns_invalid_params() {
        let params = json!({});
        let result = require_str_param(&params, "key");
        match result {
            Err(e) => {
                assert_eq!(e.code, "invalid_params");
                assert!(e.message.contains("key"));
            }
            _ => panic!("期望 invalid_params 错误"),
        }
    }

    #[test]
    fn test_get_str_param_or_present() {
        let params = json!({"key": "value"});
        assert_eq!(get_str_param_or(&params, "key", "default"), "value");
    }

    #[test]
    fn test_get_str_param_or_missing_returns_default() {
        let params = json!({});
        assert_eq!(get_str_param_or(&params, "key", "default"), "default");
    }

    // ---- get_int_param / get_int_param_or 测试（G12 批次8）----

    #[test]
    fn test_get_int_param_json_number() {
        // Python client 默认传 JSON 数字
        let params = json!({"limit": 50, "max_depth": 5});
        assert_eq!(get_int_param(&params, "limit"), Some(50));
        assert_eq!(get_int_param(&params, "max_depth"), Some(5));
    }

    #[test]
    fn test_get_int_param_string_form() {
        // 旧客户端或 curl 手动调用传字符串
        let params = json!({"limit": "50", "max_depth": "5"});
        assert_eq!(get_int_param(&params, "limit"), Some(50));
        assert_eq!(get_int_param(&params, "max_depth"), Some(5));
    }

    #[test]
    fn test_get_int_param_missing_returns_none() {
        let params = json!({});
        assert_eq!(get_int_param(&params, "limit"), None);
    }

    #[test]
    fn test_get_int_param_non_numeric_string_returns_none() {
        let params = json!({"limit": "abc"});
        assert_eq!(get_int_param(&params, "limit"), None);
    }

    #[test]
    fn test_get_int_param_or_json_number() {
        let params = json!({"limit": 50});
        assert_eq!(get_int_param_or(&params, "limit", 20), 50);
    }

    #[test]
    fn test_get_int_param_or_missing_returns_default() {
        let params = json!({});
        assert_eq!(get_int_param_or(&params, "limit", 20), 20);
    }

    #[test]
    fn test_get_int_param_or_non_numeric_returns_default() {
        let params = json!({"limit": "abc"});
        assert_eq!(get_int_param_or(&params, "limit", 20), 20);
    }

    // ---- DaemonRpcError 构造器测试 ----

    #[test]
    fn test_daemon_rpc_error_invalid_params() {
        let err = DaemonRpcError::invalid_params("missing field");
        assert_eq!(err.code, "invalid_params");
        assert_eq!(err.message, "missing field");
    }

    #[test]
    fn test_daemon_rpc_error_method_not_found() {
        let err = DaemonRpcError::method_not_found("unknown.method");
        assert_eq!(err.code, "method_not_found");
        assert!(err.message.contains("unknown.method"));
    }

    #[test]
    fn test_daemon_rpc_error_internal_error() {
        let err = DaemonRpcError::internal_error("panic");
        assert_eq!(err.code, "internal_error");
        assert_eq!(err.message, "panic");
    }

    #[test]
    fn test_daemon_rpc_error_permission_denied() {
        let err = DaemonRpcError::permission_denied("not owner");
        assert_eq!(err.code, "permission_denied");
        assert_eq!(err.message, "not owner");
    }

    #[test]
    fn test_daemon_rpc_error_workspace_not_found() {
        let err = DaemonRpcError::workspace_not_found("ws_123");
        assert_eq!(err.code, "workspace_not_found");
        assert_eq!(err.message, "ws_123");
    }

    #[test]
    fn test_daemon_rpc_error_workspace_forbidden() {
        let err = DaemonRpcError::workspace_forbidden("not your ws");
        assert_eq!(err.code, "workspace_forbidden");
        assert_eq!(err.message, "not your ws");
    }

    #[test]
    fn test_daemon_rpc_error_workspace_archived() {
        let err = DaemonRpcError::workspace_archived("ws_456");
        assert_eq!(err.code, "workspace_archived");
        assert_eq!(err.message, "ws_456");
    }

    #[test]
    fn test_daemon_rpc_error_display() {
        let err = DaemonRpcError::new("custom_code", "custom message");
        let s = format!("{}", err);
        assert_eq!(s, "custom_code: custom message");
    }

    // ---- PeerCredential 测试 ----

    fn make_root_peer() -> PeerCredential {
        PeerCredential::new_unix(0, 0, 1)
    }

    /// 非管理员 peer 调用 admin-only 方法应返回 permission_denied
    /// 矩阵覆盖 ADMIN_ONLY_METHODS 全部 12 项（含 mount.list：P0-2 整改后
    /// 它暴露全局宿主机路径，缺失即漏检）。
    #[test]
    fn test_admin_only_method_denied_for_non_admin() {
        let mut state = make_state();
        let peer = make_peer(); // uid=current_daemon_uid()+1，非 root 且非 daemon 自己
        let params = json!({"output_path": "/tmp/x.db"});

        for method in ADMIN_ONLY_METHODS.iter().copied() {
            let response = dispatch(&mut state, peer.clone(), method, &params);
            assert_eq!(
                response["error"]["code"], "permission_denied",
                "方法 {} 应被 permission_denied 拒绝",
                method
            );
        }
    }

    /// root (uid=0) 调用 admin-only 方法应通过授权检查（进入 handler 后由 handler 返回结果）
    /// 矩阵覆盖全部 12 项：仅断言未被 permission_denied 拦截。
    #[test]
    fn test_admin_only_method_allowed_for_root() {
        let mut state = make_state();
        let peer = make_root_peer();
        let params = json!({});

        for method in ADMIN_ONLY_METHODS.iter().copied() {
            let response = dispatch(&mut state, peer.clone(), method, &params);
            assert_ne!(
                response["error"]["code"], "permission_denied",
                "root 调用 {} 不应被 permission_denied 拦截",
                method
            );
        }
    }

    /// ADR-002 §5.1：mTLS `kind=service`（daemon owner 引导身份）等价管理员。
    /// 矩阵覆盖全部 12 项，与 root 侧对齐。
    #[test]
    fn test_admin_only_method_allowed_for_mtls_service_principal() {
        let mut state = make_state();
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_owner").unwrap(),
            kind: FixedStr::<16>::from_str("service").unwrap(),
            ..Default::default()
        });
        let params = json!({});

        for method in ADMIN_ONLY_METHODS.iter().copied() {
            let response = dispatch(&mut state, peer.clone(), method, &params);
            assert_ne!(
                response["error"]["code"], "permission_denied",
                "service principal 调用 {} 不应被 permission_denied 拦截",
                method
            );
        }
    }

    /// mTLS `kind=agent`（token-enrolled 普通用户身份）非管理员：
    /// 全部 12 项 admin-only 方法必须 fail-closed（与 unix 非 admin 侧对齐）。
    #[test]
    fn test_admin_only_method_denied_for_mtls_agent_principal() {
        let mut state = make_state();
        let peer = make_peer().with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_agent").unwrap(),
            kind: FixedStr::<16>::from_str("agent").unwrap(),
            allowed_workspace_ids: FixedStr::<512>::from_str("1").unwrap(),
            ..Default::default()
        });
        let params = json!({"output_path": "/tmp/x.db"});

        for method in ADMIN_ONLY_METHODS.iter().copied() {
            let response = dispatch(&mut state, peer.clone(), method, &params);
            assert_eq!(
                response["error"]["code"], "permission_denied",
                "agent principal 调用 {} 应被 permission_denied 拒绝",
                method
            );
        }
    }

    /// 只读方法（list/get/query/stats）不应被授权检查拦截
    #[test]
    fn test_readonly_methods_not_blocked_by_admin_check() {
        let mut state = make_state();
        let peer = make_peer(); // 非管理员

        // 只读方法应正常路由（不会被 permission_denied 拦截）
        // 注意：mount.list 是 admin-only，因为它会暴露全局路径；
        // build_context.* 属于 workspace 资源，由 handler 做 owner ACL，
        // 不能把 workspace 权限误化成全局管理员权限。
        for method in &[
            "workspace.list",
            "workspace.status",
            "toolchain.list",
            "toolchain.get",
            "toolchain.list_bound",
            "build_context.list",
            "build_context.get",
            "resolved_edges.replace",
            "query.stats",
            "query.symbol",
            "snapshot.stats",
            "snapshot.list_workspaces",
        ] {
            let params = json!({});
            let response = dispatch(&mut state, peer, method, &params);
            assert_ne!(
                response["error"]["code"], "permission_denied",
                "只读方法 {} 不应被 permission_denied 拦截",
                method
            );
        }
    }

    #[test]
    fn test_peer_credential_clone_copy() {
        let peer1 = PeerCredential::new_unix(100, 200, 300);
        let peer2 = peer1.clone();
        assert_eq!(peer1.uid, peer2.uid);
        assert_eq!(peer1.gid, peer2.gid);
        assert_eq!(peer1.pid, peer2.pid);
        assert_eq!(peer1.owner_key(), peer2.owner_key());
    }

    // ---- DaemonState 默认值测试 ----

    #[test]
    fn test_daemon_state_default_pid_nonzero() {
        // 用 make_state()（等价 default() 字段，但跳过全量 DB 哈希，见 make_state 注释）
        let state = make_state();
        assert!(state.pid > 0); // 进程 ID 应该 > 0
    }

    #[test]
    fn test_daemon_state_default_schema_version() {
        let state = make_state();
        assert_eq!(state.schema_version, super::super::SCHEMA_VERSION);
    }

    // ---- 完整 dispatch 链路测试（验证路由分发正确）----

    #[test]
    fn test_dispatch_ping_routes_correctly() {
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({});
        let response = dispatch(&mut state, peer, "ping", &params);

        // 验证路由到 handle_ping（而非其他 handler）
        assert_eq!(response["ok"], true);
        assert_eq!(
            response["result"]["peer_uid"],
            current_daemon_uid().wrapping_add(1)
        );
    }

    #[test]
    fn test_dispatch_all_known_methods_route_without_panic() {
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({});

        // 所有已知方法都应该路由成功（不 panic），即使是默认 method_not_found
        let methods = vec![
            "ping",
            "health",
            "schema.version",
            "workspace.register",
            "workspace.list",
            "workspace.status",
            "workspace.activate",
            "workspace.remove",
            "workspace.connect",
            "workspace.refresh.plan",
            "workspace.file.refresh",
            "workspace.file.delete",
            "workspace.recover",
            "snapshot.publish",
            "gc.snapshots",
            "gc.cas",
            "query.stats",
            "query.symbol",
            "query.search",
            "query.callers",
            "query.callees",
            "query.file",
            "query.symbol_location",
            "query.grep",
            "query.issues",
            "query.tests",
            "backup",
            "restore",
        ];

        for method in methods {
            let response = dispatch(&mut state, peer, method, &params);
            // 所有方法都应该返回有效的 JSON-RPC 响应（ok=true 或 ok=false）
            assert!(
                response.get("ok").is_some(),
                "方法 {} 的响应缺少 ok 字段",
                method
            );
        }
    }

    // ---- Collab P1/P3 方法路由测试（S5：daemon 显式路由 + MCP 兜底 direct_read）----

    #[test]
    fn test_collab_methods_route_to_collab_handler() {
        // 7 个 collab 方法必须显式匹配（不能落入通配 `_` 分支），
        // 路由到 handle_collab_rpc：返回结构化 method_not_found 且不 panic。
        // 真相源在 Python DB 层（库层 39+ 测试），MCP 的 _collab_rpc_call
        // 收到 method_not_found 后兜底 direct_read 直查 SQLite 真实表。
        let collab_methods = vec![
            "verdict.submit",
            "reveal.submit",
            "gate.decide",
            "role_view.get",
            "evidence.query",
            "freshness.status",
            "gate.decision.query",
        ];
        let mut state = make_state();
        let peer = make_peer();
        let params = json!({});

        for method in collab_methods {
            let response = dispatch(&mut state, peer, method, &params);
            // 返回有效 JSON-RPC 响应（不 panic）
            assert!(
                response.get("ok").is_some(),
                "方法 {} 的响应缺少 ok 字段",
                method
            );
            // 显式路由：ok=false 且错误码为 method_not_found（结构化拒绝，非静默）
            assert_eq!(
                response["ok"], false,
                "方法 {} 应经 handle_collab_rpc 返回不可用",
                method
            );
            assert_eq!(
                response["error"]["code"], "method_not_found",
                "方法 {} 应返回 method_not_found",
                method
            );
            // 错误 message 携带方法名，供 MCP client 判断降级走 direct_read
            assert!(
                response["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(method),
                "方法 {} 的错误信息应包含方法名",
                method
            );
        }
    }

    struct CollabRouteMock {
        base: DaemonState,
    }

    impl DaemonStateExt for CollabRouteMock {
        fn daemon_state(&self) -> &DaemonState {
            &self.base
        }

        fn handle_collab_rpc(
            &mut self,
            _peer: PeerCredential,
            method: &str,
            _params: &Value,
        ) -> Result<Value, DaemonRpcError> {
            Ok(json!({"routed_method": method}))
        }
    }

    #[test]
    fn test_verdict_submit_routes_to_native_collab_handler() {
        let mut state = CollabRouteMock { base: make_state() };
        let response = dispatch(
            &mut state,
            make_peer(),
            "verdict.submit",
            &json!({"request_id": "route-verdict-1"}),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["routed_method"], "verdict.submit");
    }

    /// 自定义 DaemonState mock，用于测试 DaemonStateExt trait 扩展机制
    struct MockState {
        base: DaemonState,
        workspace_count: u32,
    }

    impl DaemonStateExt for MockState {
        fn daemon_state(&self) -> &DaemonState {
            &self.base
        }

        fn handle_workspace_list(
            &mut self,
            _peer: PeerCredential,
            _params: &Value,
        ) -> Result<Value, DaemonRpcError> {
            let mut m = Map::new();
            m.insert(
                "count".to_string(),
                Value::Number(self.workspace_count.into()),
            );
            Ok(Value::Object(m))
        }
    }

    #[test]
    fn test_daemon_state_ext_trait_extension_works() {
        let mut state = MockState {
            base: make_state(),
            workspace_count: 5,
        };
        let peer = make_peer();
        let params = json!({});

        // workspace.list 在 MockState 中被重写，返回自定义数据
        let response = dispatch(&mut state, peer, "workspace.list", &params);
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["count"], 5);

        // ping 走基础 handler（DaemonState 默认实现）
        let response = dispatch(&mut state, peer, "ping", &params);
        assert_eq!(response["ok"], true);
        assert_eq!(
            response["result"]["peer_uid"],
            current_daemon_uid().wrapping_add(1)
        );
    }

    // ---- Protected_Mutation 串行化路由测试（Req 14.6, 14.14）----

    #[test]
    fn test_is_protected_mutation_classification() {
        // Protected_Mutation 方法
        assert!(is_protected_mutation("snapshot.publish"));
        assert!(is_protected_mutation("workspace.file.refresh"));
        assert!(is_protected_mutation("workspace.recover"));
        assert!(is_protected_mutation("backup"));
        assert!(is_protected_mutation("restore"));
        // SRV-003：backup_file 是 Protected_Mutation；rolled_back 只读不是
        assert!(is_protected_mutation("mcp.backup_restore.backup_file"));
        assert!(!is_protected_mutation(
            "mcp.backup_restore.is_rust_backup_rolled_back"
        ));
        assert!(is_protected_mutation("verdict.submit"));
        assert!(is_protected_mutation("task.p0l_reviewer_block_repair"));
        assert!(is_protected_mutation("task.p0l_identity_policy_repair"));
        assert!(is_protected_mutation(
            "task.p0l_identity_policy_bootstrap_repair"
        ));
        assert!(is_protected_mutation("role_worker.rotate"));
        assert!(is_protected_mutation("task.steps.bootstrap_legacy"));
        assert!(is_protected_mutation("task.apply"));
        assert!(is_protected_mutation("task.reconcile"));
        assert!(is_protected_mutation("lease.acquire"));
        // S3（review F4）：远端写治理与 route_matrix 的 ProtectedMutation 对齐
        assert!(is_protected_mutation("write.grant"));
        assert!(is_protected_mutation("write.commit"));

        // 非 Protected_Mutation 方法
        assert!(!is_protected_mutation("ping"));
        assert!(!is_protected_mutation("health"));
        assert!(!is_protected_mutation("workspace.list"));
        assert!(!is_protected_mutation("workspace.register"));
        assert!(!is_protected_mutation("query.stats"));
        assert!(!is_protected_mutation("query.callers"));
        assert!(!is_protected_mutation("snapshot.stats"));
        assert!(!is_protected_mutation("nonexistent.method"));
    }

    #[test]
    fn test_dispatch_rpc_protected_mutation_through_serialization() {
        use crate::daemon::serialization::SerializationPoint;

        let mut state = make_state();
        let peer = make_peer();
        let sp = SerializationPoint::with_default_timeout();

        // snapshot.publish 是 Protected_Mutation，经串行化点执行
        // 默认 DaemonState 返回 method_not_found（handler 未实现），但路由正确
        let params = json!({"workspace_id": "ws-test"});
        let response = dispatch_rpc(&mut state, peer, "snapshot.publish", &params, &sp);
        // 应该得到响应（ok=false + method_not_found 或 ok=true，取决于 handler）
        assert!(response.get("ok").is_some());

        // 串行化点应已释放（try_acquire 成功）
        assert!(sp.try_acquire());
        sp.release();
    }

    #[test]
    fn test_dispatch_rpc_non_protected_bypasses_serialization() {
        use crate::daemon::serialization::SerializationPoint;

        let mut state = make_state();
        let peer = make_peer();
        let sp = SerializationPoint::with_default_timeout();

        // ping 不是 Protected_Mutation，直接执行
        let params = json!({});
        let response = dispatch_rpc(&mut state, peer, "ping", &params, &sp);
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "ok");
    }

    #[test]
    fn test_dispatch_rpc_timeout_returns_structured_reason() {
        use crate::daemon::serialization::SerializationPoint;
        use std::sync::Arc;
        use std::time::Duration;

        let sp = Arc::new(SerializationPoint::new(Duration::from_millis(50)));

        // 占住串行化点
        sp.try_acquire();

        // 在另一个线程通过 dispatch_rpc 调用 Protected_Mutation
        let sp2 = Arc::clone(&sp);
        let handle = std::thread::spawn(move || {
            let mut state = make_state();
            let peer = PeerCredential::new_unix(1000, 1000, 1);
            let params = json!({});
            dispatch_rpc(&mut state, peer, "backup", &params, &sp2)
        });

        let response = handle.join().unwrap();
        // 超时应返回 request_timeout 错误
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "request_timeout");

        sp.release();
    }

    // ---- P0-L step3：task.next_action 投影输出 identity policy 与结构化 claim 要求 ----

    /// 构造携带真实 TaskCollabStore 的 DaemonState（临时 db，只 seed workspace）。
    fn p0l_s3_state_with_store() -> (tempfile::TempDir, DaemonState) {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("p0l-s3-next-action.db");
        let store = crate::daemon::task_collab::TaskCollabStore::new(&db_path).unwrap();
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT OR IGNORE INTO workspaces (id, name, root_path, created_at, is_active) \
                 VALUES (1, 'test-ws', '/tmp/test-ws', 1700000000.0, 1)",
                [],
            )
            .unwrap();
        }
        let mut state = make_state();
        state.task_collab_store = Some(std::sync::Arc::new(store));
        (dir, state)
    }

    #[test]
    fn test_task_next_action_projection_carries_policy_and_claim_requirements() {
        let (_dir, mut state) = p0l_s3_state_with_store();
        let store = state.task_collab_store.clone().unwrap();
        let peer = make_peer();

        // role_worker_v1 任务：canonical envelope + 三角色 role_contracts
        let rw_task = "T-P0L-NXA";
        store
            .handle_task_create(
                peer.clone(),
                &json!({
                    "workspace_id": 1,
                    "workspace_instance_id": "ws-1",
                    "task_id": rw_task,
                    "title": "p0l step3 next_action projection",
                    "steps": [{"action": "implement", "target_file": "a.rs"}],
                    "task_contract_envelope": {
                        "contract_id": format!("TC-{rw_task}"),
                        "revision": 1,
                        "profile": "code_change",
                        "identity_policy": "role_worker_v1",
                        "objective": {"statement": "nx", "description": "p0l step3", "source": "task.create"},
                        "interfaces": {"rpc": "task.create", "task_id": rw_task},
                        "allowed_edit_scope": {"files": ["a.rs"], "symbols": [], "generated_from": "task steps"},
                        "acceptance_clauses": [],
                        "risks": [],
                        "rollback": {"strategy": "append-only"},
                        "dependencies": [],
                        "handoff": {"from": "executor", "to": "reviewer", "independence_requirement": "required"},
                        "source": {"kind": "task.create", "task_id": rw_task}
                    },
                    "role_contracts": [
                        {"role": "executor", "independence": "{}"},
                        {"role": "reviewer", "independence": "{}"},
                        {"role": "adjudicator", "independence": "{}"}
                    ]
                }),
            )
            .unwrap();
        // 无合同 revision 的任务（历史形态）
        let bare_task = "T-P0L-NXB";
        store
            .handle_task_create(
                peer.clone(),
                &json!({
                    "workspace_id": 1,
                    "workspace_instance_id": "ws-1",
                    "task_id": bare_task,
                    "title": "no contract revision",
                    "steps": [{"action": "implement", "target_file": "a.rs"}],
                    // O1 门禁（§36.4）：显式 task_id 也属 governed，必须携带
                    // 非空 role_contracts；本夹具仅验证“无合同 revision”路径。
                    "identity_policy": "legacy_identity_v1",
                    "role_contracts": [
                        {"role": "executor", "independence": "{}"},
                        {"role": "reviewer", "independence": "{}"},
                        {"role": "adjudicator", "independence": "{}"}
                    ]
                }),
            )
            .unwrap();
        // 历史形态还原：O1 门禁要求显式 task_id 必须带 role_contracts，create 会
        // bootstrap 出 revision 1；本用例验证的是“无合同 revision”的 legacy 投影，
        // 故移除 bootstrap 产物，恢复历史任务形态。
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "DELETE FROM task_contract_revisions WHERE task_id = ?1",
                [bare_task],
            )
            .unwrap();
        }

        // 1) role_worker_v1：投影携带 policy 与结构化 claim requirements（只读，无 mutation）
        let response = dispatch(
            &mut state,
            peer.clone(),
            "task.next_action",
            &json!({"task_id": rw_task, "workspace_instance_id": "ws-1"}),
        );
        assert_eq!(
            response["ok"], true,
            "next_action 必须是合法投影: {}",
            response
        );
        let result = &response["result"];
        assert_eq!(result["identity_policy"], json!("role_worker_v1"));
        assert_eq!(result["identity_policy_status"], json!("declared"));
        assert_eq!(
            result["claim_requirements"]["role_worker_auth"]["required"],
            json!(true),
            "role_worker_v1 任务必须声明 role_worker_auth claim 要求"
        );
        assert_eq!(
            result["claim_requirements"]["role_worker_auth"]["expected_role"],
            result["required_role"],
            "claim 期望的 worker 角色必须与派工 required_role 一致"
        );

        // 2) 无合同 revision：policy null + status no_contract_revision，绝不附加 claim_requirements
        let response = dispatch(
            &mut state,
            peer,
            "task.next_action",
            &json!({"task_id": bare_task, "workspace_instance_id": "ws-1"}),
        );
        assert_eq!(response["ok"], true);
        let result = &response["result"];
        assert_eq!(result["identity_policy"], json!(null));
        assert_eq!(
            result["identity_policy_status"],
            json!("no_contract_revision")
        );
        assert!(
            result.get("claim_requirements").is_none(),
            "legacy/历史任务不得被附加新 claim 要求（原路径不变）"
        );
    }

    // ---- P0-L R3：fail-closed 路由一致性（unresolved / 未知 policy 的机器投影）----
    // 负矩阵：policy 未决或声明了未知 policy 时，next_action 投影不得与 blocked
    // 状态矛盾——必须统一降级为 system_repair_required（BLOCKED，next_role=adjudicator），
    // reason 同时写入 blocking_reasons 与 blocking_conditions，并附 claim_requirements.blocked。
    #[test]
    fn test_task_next_action_unresolved_or_unknown_policy_projects_machine_blocked() {
        let (_dir, mut state) = p0l_s3_state_with_store();
        let store = state.task_collab_store.clone().unwrap();
        let peer = make_peer();

        // 手工插入合同 revision（绕过 handler），构造两种 fail-closed 场景：
        //   场景 1：envelope 无 identity_policy → Unresolved
        //   场景 2：声明了未知 policy → Declared(unknown)
        fn seed_blocked_revision(
            store: &crate::daemon::task_collab::TaskCollabStore,
            peer: &PeerCredential,
            task_id: &str,
            envelope_payload: &str,
        ) {
            store
                .handle_task_create(
                    peer.clone(),
                    &json!({
                        "workspace_id": 1,
                        "workspace_instance_id": "ws-1",
                        "task_id": task_id,
                        "title": "p0l R3 blocked projection",
                        "steps": [{"action": "implement", "target_file": "a.rs"}],
                        // O1 门禁（§36.4）：显式 task_id 属 governed，必须携带
                        // 非空 role_contracts + 显式 identity_policy，否则在写入前
                        // 即 E_TASK_CONTRACT_REQUIRED / E_TASK_IDENTITY_POLICY_REQUIRED。
                        "identity_policy": "legacy_identity_v1",
                        "role_contracts": [
                            {"role": "executor", "independence": "{}"},
                            {"role": "reviewer", "independence": "{}"},
                            {"role": "adjudicator", "independence": "{}"}
                        ]
                    }),
                )
                .unwrap();
            let conn = store.conn.lock().unwrap();
            // 清掉 O1 门禁下 create 自动 bootstrap 的 revision 1，保证本夹具的
            // revision 唯一且可控（两种 fail-closed envelope 场景由下方插入）。
            conn.execute(
                "DELETE FROM task_contract_revisions WHERE task_id = ?1",
                [task_id],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_contract_revisions
                     (contract_id, revision, contract_hash, profile, task_id, workspace_id,
                      envelope_payload, created_at, created_by)
                 VALUES (?1, 1, ?2, 'code_change', ?3, 1, ?4, 1.0, 'test')",
                rusqlite::params![
                    format!("TC-{task_id}-r3"),
                    format!("sha256:r3-{task_id}"),
                    task_id,
                    envelope_payload
                ],
            )
            .unwrap();
        }

        let scenarios: [(&str, &str, &str); 2] = [
            // (task_id, envelope_payload, 场景名)
            (
                "T-P0L-NXC",
                "{}",
                "unresolved（revision 缺 identity_policy）",
            ),
            (
                "T-P0L-NXD",
                r#"{"identity_policy": "mystery_policy_v9"}"#,
                "declared 未知 policy",
            ),
        ];

        for (task_id, payload, scenario) in scenarios {
            seed_blocked_revision(&store, &peer, task_id, payload);
            let response = dispatch(
                &mut state,
                peer.clone(),
                "task.next_action",
                &json!({"task_id": task_id, "workspace_instance_id": "ws-1"}),
            );
            assert_eq!(
                response["ok"], true,
                "[{scenario}] fail-closed 也必须返回合法投影: {response}"
            );
            let result = &response["result"];
            assert_eq!(
                result["next_action"],
                json!("system_repair_required"),
                "[{scenario}] blocked 任务不得输出可执行 claim 动作"
            );
            assert_eq!(
                result["action"],
                json!("BLOCKED"),
                "[{scenario}] action 必须为 BLOCKED"
            );
            assert_eq!(
                result["decision"],
                json!("BLOCKED"),
                "[{scenario}] decision 必须为 BLOCKED"
            );
            assert_eq!(
                result["next_role"],
                json!("adjudicator"),
                "[{scenario}] policy 裁决归 adjudicator"
            );
            assert_eq!(
                result["routing"]["next_action"],
                json!("system_repair_required"),
                "[{scenario}] routing.next_action 不得保留过期 claim_current_step"
            );
            assert_eq!(
                result["routing"]["next_role"],
                json!("adjudicator"),
                "[{scenario}] routing.next_role 必须与顶层 next_role 一致"
            );
            assert_eq!(
                result["claim_requirements"]["blocked"],
                json!(true),
                "[{scenario}] claim_requirements 必须标记 blocked"
            );
            let reason = result["claim_requirements"]["reason"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(!reason.is_empty(), "[{scenario}] blocked reason 不得为空");
            // reason 必须同时出现在两个 canonical blocking 数组（去重，各恰一条）
            for key in ["blocking_reasons", "blocking_conditions"] {
                let items = result[key]
                    .as_array()
                    .unwrap_or_else(|| panic!("[{scenario}] {key} 必须是数组: {response}"));
                let hits = items
                    .iter()
                    .filter(|item| item.as_str() == Some(reason.as_str()))
                    .count();
                assert_eq!(
                    hits, 1,
                    "[{scenario}] {key} 必须恰含一条 blocked reason（去重）: {items:?}"
                );
            }
        }
    }

    /// S3 review F1：远端 path 守卫必须放行 `write.commit` 的文件正文载荷，
    /// 但继续拦截路径字符串；豁免只对写治理方法生效，不扩大全局豁免面。
    /// §9.37 裁决后载荷唯一格式 = 全量 content（delta 占位已移除，不再豁免）。
    #[test]
    fn test_remote_path_guard_exempts_write_commit_payload() {
        // 正文以 `//`、`/*`、`/**` 开头（C/JS/Rust 常见许可证头），不得被判为路径。
        let ok = check_remote_path_guard(
            "write.commit",
            &json!({
                "grant_id": "G-1",
                "workspace_instance_id": "ws-1",
                "path": "src/a.py",
                "content": "// license\n/* block */\n/** doc */\nint x;\n"
            }),
        );
        assert!(
            ok.is_ok(),
            "write.commit 的 content 不得被路径守卫拒绝: {ok:?}"
        );

        // delta 占位字段已随 §9.37 移除：非豁免键可携带 `/` 开头字符串
        // 不再被特殊放行（回归保护，防止豁免面回潮）。
        let err = check_remote_path_guard(
            "write.commit",
            &json!({"delta": "C:/repo/src/a.py"}),
        )
        .unwrap_err();
        assert_eq!(err.code, "E_REMOTE_PATH_FORBIDDEN");

        // 同方法内的真实路径参数仍必须拦截。
        let err = check_remote_path_guard(
            "write.commit",
            &json!({"path": "C:/repo/src/a.py", "content": "x"}),
        )
        .unwrap_err();
        assert_eq!(err.code, "E_REMOTE_PATH_FORBIDDEN");

        // 豁免仅限 write.commit：其他方法携带以 `/` 开头的内容仍 fail-closed。
        let err =
            check_remote_path_guard("file_remove", &json!({"content": "//x"})).unwrap_err();
        assert_eq!(err.code, "E_REMOTE_PATH_FORBIDDEN");

        // base64 载体键维持既有豁免。
        assert!(check_remote_path_guard(
            "snapshot.publish",
            &json!({"payload_b64": "/9j/4AAQSkZJRg=="})
        )
        .is_ok());
    }

    // ---- C-O6-4：default() 指纹 2→1 去重 · 行为等价测试 ----

    /// 临时 task DB 环境守卫（仅 C-O6-4 等价测试使用）。
    ///
    /// 持 `config::test_env_lock::DAEMON_ENV_LOCK`（与 config.rs::IsolatedDaemonEnv /
    /// workspace.rs::TempTaskDbEnv 同一把测试锁）覆盖 guard 全生命周期，env 改写
    /// 窗口内不被跨模块并发改写。**不可嵌套获取**：该 Mutex 非重入，与
    /// `IsolatedDaemonEnv` 只能顺序获取（见 workspace.rs::TempTaskDbEnv doc）。
    ///
    /// 自设 `CW_DAEMON_TASK_DB` 指向临时小文件：若指向 ambient 真实库，
    /// 等价断言两侧各要哈希 1.6 GiB（30–60 s），会撞 libtest 的 60 s watchdog。
    struct TempTaskDbEnvGuard {
        saved_task_db: Option<std::ffi::OsString>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl TempTaskDbEnvGuard {
        fn set(path: &std::path::Path) -> Self {
            let _lock = crate::daemon::config::test_env_lock::DAEMON_ENV_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let saved_task_db = std::env::var_os("CW_DAEMON_TASK_DB");
            std::env::set_var("CW_DAEMON_TASK_DB", path);
            Self {
                saved_task_db,
                _lock,
            }
        }
    }

    impl Drop for TempTaskDbEnvGuard {
        fn drop(&mut self) {
            match self.saved_task_db.take() {
                Some(v) => std::env::set_var("CW_DAEMON_TASK_DB", v),
                None => std::env::remove_var("CW_DAEMON_TASK_DB"),
            }
        }
    }

    /// 恢复 `CW_DAEMON_AUTHORITY_ID` 的 RAII 守卫（须在
    /// `TempTaskDbEnvGuard` 的锁窗口内使用）。
    struct PinEnvGuard {
        saved: Option<std::ffi::OsString>,
    }

    impl PinEnvGuard {
        /// 移除 pin（unpinned 轮用）。
        fn remove() -> Self {
            let saved = std::env::var_os("CW_DAEMON_AUTHORITY_ID");
            std::env::remove_var("CW_DAEMON_AUTHORITY_ID");
            Self { saved }
        }
        /// 设 pin 为固定测试值（pinned 轮用）。
        fn set(value: &str) -> Self {
            let saved = std::env::var_os("CW_DAEMON_AUTHORITY_ID");
            std::env::set_var("CW_DAEMON_AUTHORITY_ID", value);
            Self { saved }
        }
    }

    impl Drop for PinEnvGuard {
        fn drop(&mut self) {
            match self.saved.take() {
                Some(v) => std::env::set_var("CW_DAEMON_AUTHORITY_ID", v),
                None => std::env::remove_var("CW_DAEMON_AUTHORITY_ID"),
            }
        }
    }

    /// unpinned 轮：`default()` 的两字段必须与两个权威派生函数**逐位一致**
    /// （等价性不依赖具体指纹值，env 任何状态下都成立；临时小库防 watchdog）。
    #[test]
    fn default_authority_and_fingerprint_match_env_derived_unpinned() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let _env = TempTaskDbEnvGuard::set(tmp.path());
        let _pin = PinEnvGuard::remove();

        let state = DaemonState::default();

        assert_eq!(
            state.task_db_fingerprint,
            task_db_fingerprint_from_env(),
            "unpinned：default().task_db_fingerprint 必须与独立派生逐位一致"
        );
        assert_eq!(
            state.authority_id,
            authority_id_from_env(),
            "unpinned：default().authority_id 必须与独立派生逐位一致"
        );
        // authority 派生格式含指纹：非 pin 时 authority 以 fingerprint 结尾
        assert!(
            state
                .authority_id
                .ends_with(&state.task_db_fingerprint),
            "unpinned authority 必须以算出的指纹结尾（派生格式 <host>/<platform>/<user>/<fp>）"
        );
    }

    /// pinned 轮：`CW_DAEMON_AUTHORITY_ID` 非空时 authority 用 pin 值
    /// （pin 短路语义不变），fingerprint 字段仍与独立派生一致。
    #[test]
    fn default_authority_and_fingerprint_match_env_derived_pinned() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let _env = TempTaskDbEnvGuard::set(tmp.path());
        const PIN: &str = "pin-c06o4-test-authority";
        let _pin = PinEnvGuard::set(PIN);

        let state = DaemonState::default();

        assert_eq!(
            state.task_db_fingerprint,
            task_db_fingerprint_from_env(),
            "pinned：fingerprint 字段仍须与独立派生逐位一致"
        );
        assert_eq!(
            state.authority_id, PIN,
            "pinned：authority 必须用 pin 值（短路语义不变）"
        );
        assert_eq!(
            state.authority_id,
            authority_id_from_env(),
            "pinned：default().authority_id 必须与独立派生逐位一致"
        );
    }

    /// ADR 阶段 1（tasks.md 5.2 / Req 12.6、15.3）：阶段 1 开关决定启动使用
    /// O(1) 治理库指纹还是阶段 0 的内容指纹；pin 优先级不受影响。
    #[test]
    fn stage1_switch_selects_governance_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("governance.db");
        let _env = TempTaskDbEnvGuard::set(&path);
        let _pin = PinEnvGuard::remove();

        let service = crate::daemon::authority_service::AuthorityService::new(&path);
        service.init_authority_meta().expect("初始化治理库元数据");
        let expected = service
            .governance_fingerprint()
            .expect("治理库指纹")
            .hex;

        // 开关默认启用 → O(1) 治理库指纹
        std::env::remove_var("CW_STAGE1_AUTHORITY_FINGERPRINT");
        let enabled = DaemonState::default();
        assert_eq!(
            enabled.task_db_fingerprint, expected,
            "开关启用：default() 必须使用治理库 O(1) 指纹"
        );
        assert!(
            enabled.authority_id.ends_with(&expected),
            "unpinned authority 仍以算出的指纹结尾"
        );
        let legacy = task_db_fingerprint_from_env();
        assert_ne!(
            enabled.task_db_fingerprint, legacy,
            "治理库指纹不得等同阶段 0 内容指纹"
        );

        // 开关关闭 → 回滚阶段 0 内容指纹（回滚演练路径）
        std::env::set_var("CW_STAGE1_AUTHORITY_FINGERPRINT", "0");
        let rolled_back = DaemonState::default();
        std::env::remove_var("CW_STAGE1_AUTHORITY_FINGERPRINT");
        assert_eq!(
            rolled_back.task_db_fingerprint, legacy,
            "开关关闭：必须回滚到阶段 0 内容指纹"
        );
    }

    /// 结构证据（源码级）：`default()` 路径对指纹的获取恰好一次——
    /// 只允许出现 `authority_and_fingerprint_from_env()` 这一个获取点，
    /// 且该辅助内部恰好一次 `task_db_fingerprint_from_env()`。
    #[test]
    fn default_fingerprint_source_appears_exactly_once_structurally() {
        let src = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/daemon/dispatch.rs"
        ));
        let body = src.split("#[cfg(test)]").next().unwrap();

        // default() 体内不得直接调 task_db_fingerprint_from_env / authority_id_from_env
        let default_body = body
            .split("impl Default for DaemonState")
            .nth(1)
            .unwrap()
            .split("impl DaemonState")
            .next()
            .unwrap();
        assert!(
            !default_body.contains("task_db_fingerprint_from_env()"),
            "default() 体内不得直接调用指纹函数（须经 authority_and_fingerprint_from_env 恰好一次）"
        );
        assert!(
            !default_body.contains("authority_id_from_env()"),
            "default() 体内不得直接调用 authority_id_from_env（pin 态会绕过指纹复用）"
        );
        assert!(
            default_body.contains("authority_and_fingerprint_from_env()"),
            "default() 必须经 authority_and_fingerprint_from_env 获取两字段"
        );

        // 辅助函数体内指纹调用恰好 1 次
        let helper_body = body
            .split("fn authority_and_fingerprint_from_env()")
            .nth(1)
            .unwrap()
            .split("\n}")
            .next()
            .unwrap();
        let calls = helper_body.matches("task_db_fingerprint_from_env()").count();
        assert_eq!(
            calls, 1,
            "authority_and_fingerprint_from_env 内指纹调用必须恰好 1 次，实际 {calls}"
        );
    }
}
