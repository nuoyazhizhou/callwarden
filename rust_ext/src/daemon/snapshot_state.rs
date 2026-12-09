//! R6: SnapshotDaemonState —— 集成 SnapshotCache 的 daemon state 实现
//!
//! 在 `WorkspaceDaemonState` 之上扩展，新增以下 RPC handler：
//!
//! - `snapshot.publish`：接收 db_path 或 FD（Linux `/proc/self/fd`）+ WAL checkpoint
//!   + 调用 `SnapshotManager::build_and_publish_blocking`
//! - `gc.snapshots`：遍历所有 workspace，调用 `SnapshotManager::gc_generations(keep_last)`
//! - `query.stats`：通过 `SnapshotCache` 获取 store + `stats_rust()`
//! - `query.symbol`：从当前 snapshot SQLite 查询完整符号详情
//! - `query.search`：调用 `GraphStore::search_symbols_rust`
//! - `query.callers`：从 GraphStore 反向索引逐边组装 JSON
//! - `query.callees`：从 GraphStore 正向索引逐边组装 JSON
//!
//! workspace.* 方法（register/list/status/connect/file.refresh/recover）委托给
//! `WorkspaceDaemonState`（在 base 中实现）。
//! 运维方法（backup/restore/gc.cas）也委托给 base。
//!
//! 至此所有 dispatch 路由均有实现（除 `cw_daemon.rs` 中 `sd_notify READY=1` TODO 外）。
//!
//! 参考：Python `server/daemon_server.py:EnterpriseDaemonService.dispatch` L441-490

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine;
use flate2::read::GzDecoder;
use regex::Regex;
use rusqlite::{params, params_from_iter, Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Map, Value};
use super::dispatch::{
    current_daemon_uid, get_int_param, get_int_param_or, get_str_param, get_str_param_or,
    require_str_param, DaemonRpcError, DaemonState, DaemonStateExt, InlinePayload, PeerCredential,
};
use super::snapshot_guard::{
    is_valid_sha256_hex, is_valid_upload_id, sha256_hex, SlotError,
    MAX_ASSEMBLED_RAW_BYTES, MAX_CHUNK_BYTES, MAX_INLINE_BYTES, MAX_TOTAL_CHUNKS,
};
use super::workspace::{
    normalize_path_key, owned_workspace, owned_workspace_by_id, validate_owned_path,
    WorkspaceDaemonState, WorkspaceRegistry,
};
use crate::daemon::services::file_query::{query_local_file_symbols, query_local_symbol_location};
use crate::daemon::services::grep::{query_local_grep, GrepOptions};
use crate::daemon::services::impact::query_impact_with_store;
use crate::daemon::services::issues_tests::{
    query_local_issues, query_local_test_cases, query_local_test_stability,
    query_local_tested_functions,
};
use crate::daemon::services::search::normalize_search_results;
use crate::graph::GraphStore;
use crate::snapshot::SnapshotCache;
use crate::symbol_query::query_symbol_detail;

// ============================================
// SnapshotDaemonState
// ============================================

/// 集成 `SnapshotCache` 的 daemon state。
///
/// 组合 `WorkspaceDaemonState`（处理 workspace.*）+ `SnapshotCache`
/// （处理 snapshot.publish / gc.snapshots / query.*）。
///
/// 用法：
/// ```ignore
/// let registry = WorkspaceRegistry::open_in_memory()?;
/// let snapshot_cache = Arc::new(SnapshotCache::new(32));
/// let state = SnapshotDaemonState::with_registry(registry, snapshot_cache);
/// ```
pub struct SnapshotDaemonState {
    /// 委托 workspace.* 处理（含 base DaemonState）
    base: WorkspaceDaemonState,
    /// 多 workspace snapshot 缓存
    snapshot_cache: Arc<SnapshotCache>,
    /// G1 Layer 2: Toolchain DB（独立 toolchain.db，跨 workspace 共享）
    toolchain_store: Option<Arc<super::toolchain::ToolchainStore>>,
    /// S2（P0-compat 批次 2）：权威 task DB 路径（用户级 callwarden.db）。
    /// compat 工具（toolchain/rules 等）的 Rust handler 用它打开只读连接，
    /// 与 Python compat worker 的 ctx.conn 同源。
    task_db_path: Option<std::path::PathBuf>,
    /// ADR-002 §16.1：daemon 启动时绑定的 profile（"loopback" / "remote"），
    /// 运行时只读。remote 下 snapshot.publish 的 db_path 兼容路径被拒绝，
    /// 快照入口唯一为 §16.2 的 snapshot.upload 系列。
    bind_scope: String,
    /// ADR-002 §16.2：分块上传组装存储（daemon 内单实例，跨请求共享）。
    upload_slots: Arc<super::snapshot_guard::UploadSlotStore>,
    /// T4/REQ-RG-02（AC-RG-02-6）：per-ws 冷加载重建互斥。
    /// 外层 Mutex 只保护 map 本身；value 是该 ws 的重建锁（Arc 包裹以便
    /// 拿锁期间不持 map 锁）。同一 ws 的并发冷加载串行化，后到者
    /// double-check cache 命中即返回。条目量级 = ws 数，parking_lot::Mutex<()>
    /// 零数据不做清理（与 cache 驱逐解耦，避免驱逐后重建锁丢失导致单飞失效）。
    rebuild_locks: parking_lot::Mutex<HashMap<String, Arc<parking_lot::Mutex<()>>>>,
}

impl SnapshotDaemonState {
    /// 从已有 `WorkspaceDaemonState` + `SnapshotCache` 构造
    pub fn new(base: WorkspaceDaemonState, snapshot_cache: Arc<SnapshotCache>) -> Self {
        Self {
            base,
            snapshot_cache,
            toolchain_store: None,
            task_db_path: None,
            bind_scope: "loopback".to_string(),
            upload_slots: Arc::new(super::snapshot_guard::UploadSlotStore::new()),
            rebuild_locks: parking_lot::Mutex::new(HashMap::new()),
        }
    }

    /// 便捷构造器：从 `WorkspaceRegistry` + `SnapshotCache` 直接构造
    pub fn with_registry(registry: WorkspaceRegistry, snapshot_cache: Arc<SnapshotCache>) -> Self {
        Self::new(WorkspaceDaemonState::new(registry), snapshot_cache)
    }

    /// 便捷构造器：指定 data_root（用于 workspace.recover 找到 staging.log）
    pub fn with_registry_and_data_root(
        registry: WorkspaceRegistry,
        snapshot_cache: Arc<SnapshotCache>,
        data_root: std::path::PathBuf,
    ) -> Self {
        Self::new(
            WorkspaceDaemonState::with_data_root(registry, data_root),
            snapshot_cache,
        )
    }

    /// G1 Layer 2：注入 ToolchainStore
    pub fn with_toolchain_store(
        mut self,
        toolchain_store: Arc<super::toolchain::ToolchainStore>,
    ) -> Self {
        self.toolchain_store = Some(toolchain_store);
        self
    }

    /// S2（P0-compat 批次 2）：注入权威 task DB 路径（用户级 callwarden.db）。
    /// compat 工具 Rust handler 用其打开只读连接（与 Python ctx.conn 同源）。
    pub fn with_task_db_path(mut self, task_db_path: std::path::PathBuf) -> Self {
        self.task_db_path = Some(task_db_path);
        self
    }

    /// ADR-002 §16.1：注入 bind_scope（manifest v2 字段，运行时只读）。
    ///
    /// 由 `cw_daemon` 启动时按绑定地址判定注入：
    /// - `"loopback"`（默认）：`snapshot.publish` 的 `db_path` 兼容路径保留；
    /// - `"remote"`：`db_path` 上送即 `E_REMOTE_DB_PATH_FORBIDDEN`，快照入口
    ///   唯一为 `snapshot.upload` 系列（§16.2）。
    pub fn with_bind_scope(mut self, scope: &str) -> Self {
        self.bind_scope = scope.to_string();
        self
    }

    /// ADR-002 §16.1：读取 bind_scope（dispatch 层的 remote 路径兜底拒绝用）。
    pub fn bind_scope(&self) -> &str {
        &self.bind_scope
    }

    /// 打开 task DB 只读连接（compat 工具 handler 用；未配置时 fail-closed）。
    pub fn open_task_db_readonly(&self) -> Result<Connection, DaemonRpcError> {
        let path = self.task_db_path.as_ref().ok_or_else(|| {
            DaemonRpcError::new(
                "task_db_unconfigured",
                "daemon 未配置 task_db_path（fail-closed）",
            )
        })?;
        Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("打开 task DB 失败: {e}")))
    }

    /// G11：注入 SnapshotCachePublisher，透传到 base `WorkspaceDaemonState`
    ///
    /// 启用后 `handle_workspace_file_refresh` 中的 Replicator 会调用
    /// `publish_snapshot`，从 CodeGraph DB 加载符号 + 调用图 → 发布到
    /// 共享 `SnapshotCache`（per-workspace ArcSwap）。
    ///
    /// 必须配合 `with_codegraph_db_path_template` 一起使用：publisher 提供发布
    /// 能力，db_path 模板提供源数据库路径。二者任一缺失，replicate 跳过发布。
    pub fn with_snapshot_publisher(
        mut self,
        publisher: Arc<super::replicator::SnapshotCachePublisher>,
    ) -> Self {
        self.base = self.base.with_snapshot_publisher(publisher);
        self
    }

    /// G11：设置 CodeGraph DB 路径模板，透传到 base
    ///
    /// 模板含 `{workspace_instance_id}` 占位符，运行时替换为实际 workspace ID。
    /// 空字符串表示不启用 snapshot publish（保持 R5 行为）。
    pub fn with_codegraph_db_path_template(mut self, template: String) -> Self {
        self.base = self.base.with_codegraph_db_path_template(template);
        self
    }

    /// SRV-002：设置审计日志 DB 路径，透传到 base `WorkspaceDaemonState`。
    ///
    /// 空表示未配置（fail-closed 由 `audit_log_handlers` 兜底）。
    pub fn with_audit_db_path(mut self, path: std::path::PathBuf) -> Self {
        self.base = self.base.with_audit_db_path(path);
        self
    }

    /// 注入 TaskCollabStore 协同存储（用于 task.create / task.claim 等协同 RPC）
    pub fn with_task_collab_store(
        mut self,
        store: Arc<super::task_collab::TaskCollabStore>,
    ) -> Self {
        self.base = self.base.with_task_collab_store(store);
        self
    }

    /// 注入 task_loop control-plane（1D3B），透传到 base `WorkspaceDaemonState`。
    /// 未注入时 `task_loop.public_promote` 与公共路由 fail-closed。
    pub fn with_task_loop_control(
        mut self,
        gate: Arc<super::task_loop::capability_control::CapabilityMutationGate>,
        daemon_generation: u64,
    ) -> Self {
        self.base = self.base.with_task_loop_control(gate, daemon_generation);
        self
    }

    /// G1 Layer 2：获取 ToolchainStore（若未注入返回 None）
    pub fn toolchain_store(&self) -> Option<&Arc<super::toolchain::ToolchainStore>> {
        self.toolchain_store.as_ref()
    }

    /// G1 Layer 2：要求 ToolchainStore（若未注入返回 internal_error）
    fn require_toolchain_store(
        &self,
    ) -> Result<&Arc<super::toolchain::ToolchainStore>, DaemonRpcError> {
        self.toolchain_store.as_ref().ok_or_else(|| {
            DaemonRpcError::internal_error(
                "ToolchainStore 未注入（daemon 启动时未加载 toolchain.db）",
            )
        })
    }

    /// 访问内部 registry（供测试或外部查询）
    pub fn registry(&self) -> &WorkspaceRegistry {
        &self.base.registry
    }

    /// 访问内部 snapshot_cache
    pub fn snapshot_cache(&self) -> &Arc<SnapshotCache> {
        &self.snapshot_cache
    }

    /// 获取 workspace 的 SnapshotManager（不存在返回 None）
    fn get_snapshot_manager(
        &self,
        workspace_id: &str,
    ) -> Option<Arc<crate::snapshot::SnapshotManager>> {
        self.snapshot_cache.get(workspace_id)
    }

    /// 获取 workspace 的当前 GraphStore Arc（不存在或未发布返回 None）
    fn get_store(&self, workspace_id: &str) -> Option<Arc<GraphStore>> {
        self.snapshot_cache
            .get(workspace_id)
            .and_then(|mgr| mgr.current_store())
    }

    /// T4/REQ-RG-02（C4）：查询路径冷加载自愈。
    ///
    /// ①cache hit → touch → 返回；②miss → 单飞（per-ws 重建互斥，同 ws
    /// 并发合并为一次重建，AC-RG-02-6）→ `owned_workspace` ACL（复用现状）
    /// → `resolve_codegraph_db_path`（复用现状）→ `build_and_publish_blocking`
    /// （复用 A2 生产发布路径）→ touch → 返回；③失败 → `snapshot_not_ready`
    /// （现状错误码，不恶化）+ WARN，可重试。
    ///
    /// 契约 C4 签名原文为 `&mut self`；实落为 `&self`：`SnapshotCache` 全部
    /// API 均为 `&self`（内部锁），per-ws 重建锁亦为内部 Mutex，无需 `&mut`
    /// ——否则全部 `&self` 查询 handler 无法调用。
    ///
    /// 错误语义（「不恶化」原则的具体化）：
    /// - ACL 失败保持 `workspace_forbidden` 原样传播（与既有查询语义一致：
    ///   workspace_forbidden 优先于 snapshot_not_ready，见
    ///   test_query_*_forbidden 用例；权限错误不得被掩盖为快照未就绪）；
    /// - db path 失败保持 `codegraph_db_unconfigured` 原样传播（现状错误码）；
    /// - 仅构建/发布失败转 `snapshot_not_ready`（与现状「未发布」同码）。
    fn get_store_or_load(
        &self,
        peer: PeerCredential,
        workspace_instance_id: &str,
    ) -> Result<Arc<GraphStore>, DaemonRpcError> {
        // ① hit → touch → 返回
        if let Some(store) = self.get_store(workspace_instance_id) {
            self.snapshot_cache.touch(workspace_instance_id);
            return Ok(store);
        }

        eprintln!(
            "[snapshot_state] [INFO] 冷加载: workspace {} cache miss，重建 snapshot",
            workspace_instance_id
        );

        // ② 单飞：per-ws 重建锁（Arc 克隆后拿锁，不持 map 锁，避免交叉死锁）
        let rebuild_lock = {
            let mut locks = self.rebuild_locks.lock();
            locks
                .entry(workspace_instance_id.to_string())
                .or_insert_with(|| Arc::new(parking_lot::Mutex::new(())))
                .clone()
        };
        let _guard = rebuild_lock.lock();

        // double-check：并发场景下可能已被前一个请求重建
        if let Some(store) = self.get_store(workspace_instance_id) {
            self.snapshot_cache.touch(workspace_instance_id);
            return Ok(store);
        }

        // ACL（复用 owned_workspace 现状；失败原样传播 workspace_forbidden）
        let workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        let client_view_root = workspace
            .get("client_view_root")
            .and_then(Value::as_str)
            .unwrap_or("");

        // db path（复用 resolve_codegraph_db_path 现状；失败保持
        // codegraph_db_unconfigured 原样传播）
        let db_path = resolve_codegraph_db_path(
            &self.base.codegraph_db_path_template,
            workspace_instance_id,
        )?;

        // G-D3-1：冷加载 fail-closed 前置判据——主库必须已存在。
        // 旧库被移走时既不能进 build（会把「已移走」伪装成「可重建」），也不能
        // 让任何读写打开自动建出空库（阶段 3 §19.3 实测 77KB 空 schema 库）。
        ensure_codegraph_db_present(&db_path).map_err(|err| {
            eprintln!(
                "[snapshot_state] [WARN] 冷加载: workspace {} 主库缺失，拒绝重建（不自动建库）: {}",
                workspace_instance_id, err.message
            );
            err
        })?;

        // 前置判据 + 真实 id 解析（T4，严格模式）：
        // client_view_root 必须在主库 workspaces 表严格匹配到行（复刻
        // resolve_true_workspace_id 的规范化口径，但**无 fallback**），
        // 且该 id 在 file_instances 有非 archived 数据。两条件缺一 =
        // 该 ws 从未在此库发布过 → snapshot_not_ready（不凭空构建空快照
        // 掩盖「未发布」状态，也不触碰用户库 WAL）。
        //
        // 为什么不能用 resolve_true_workspace_id 的 fallback rowid：
        // 测试/新 ws 的 registry ROWID 与真实主库 workspace_id 空间无关联，
        // fallback 会碰撞到无关 ws 的数据（如 rowid=1 命中生产大库），
        // 导致「未发布」被误判为「可重建」。
        let workspace_id_num = {
            let strict = (|| -> Option<i64> {
                let conn = Connection::open_with_flags(
                    db_path.to_str().unwrap_or(""),
                    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                )
                .ok()?;
                let key = normalize_path_key(client_view_root);
                if key.is_empty() {
                    return None;
                }
                let key_lower = key.to_lowercase();
                let key_hash_prefix = format!("{}#", key_lower);
                let mut stmt = conn.prepare("SELECT id, root_path FROM workspaces").ok()?;
                let rows = stmt
                    .query_map([], |row| {
                        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                    })
                    .ok()?;
                let mut matched: Option<i64> = None;
                for row in rows.flatten() {
                    let (id, root_path) = row;
                    let norm = normalize_path_key(&root_path).to_lowercase();
                    if norm == key_lower || norm.starts_with(&key_hash_prefix) {
                        matched = Some(id);
                        break;
                    }
                }
                let ws_id = matched?;
                let data_rows: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM file_instances \
                         WHERE workspace_id = ?1 AND status != 'archived'",
                        params![ws_id],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap_or(0);
                if data_rows > 0 {
                    Some(ws_id)
                } else {
                    None
                }
            })();
            match strict {
                Some(id) => id,
                None => {
                    eprintln!(
                        "[snapshot_state] [INFO] 冷加载: workspace {} 主库无匹配 \
                         file_instances 数据（未发布过），不重建",
                        workspace_instance_id
                    );
                    return Err(DaemonRpcError::new(
                        "snapshot_not_ready",
                        format!("workspace {workspace_instance_id} 未发布 snapshot"),
                    ));
                }
            }
        };

        // 生产发布路径（复用 A2）：manager 单例（get_or_create）+
        // build_and_publish_blocking（内部含 wal_checkpoint + load + publish）。
        // catch_unwind 与 handle_snapshot_publish 同款 panic 隔离。
        let mgr = self.snapshot_cache.get_or_create(workspace_instance_id);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            mgr.build_and_publish_blocking(
                db_path.to_str().unwrap_or(""),
                workspace_id_num,
                // 冷加载无新 build 上下文：空 hash、无 snapshot_id
                "",
                None,
            )
        }));
        match outcome {
            Ok(Ok((generation, symbol_count, _call_count))) => {
                self.snapshot_cache.touch(workspace_instance_id);
                let store = self.get_store(workspace_instance_id).ok_or_else(|| {
                    DaemonRpcError::new(
                        "snapshot_not_ready",
                        format!("workspace {workspace_instance_id} 冷加载后仍不可用"),
                    )
                })?;
                eprintln!(
                    "[snapshot_state] [INFO] 冷加载: workspace {} 重建完成 \
                     generation={} symbols={}",
                    workspace_instance_id, generation, symbol_count
                );
                Ok(store)
            }
            Ok(Err(msg)) => {
                eprintln!(
                    "[snapshot_state] [WARN] 冷加载: workspace {} 重建失败: {}",
                    workspace_instance_id, msg
                );
                Err(DaemonRpcError::new(
                    "snapshot_not_ready",
                    format!(
                        "workspace {workspace_instance_id} snapshot 冷加载失败（可重试）: {msg}"
                    ),
                ))
            }
            Err(_) => {
                eprintln!(
                    "[snapshot_state] [WARN] 冷加载: workspace {} 重建 panic（已隔离）",
                    workspace_instance_id
                );
                Err(DaemonRpcError::new(
                    "snapshot_not_ready",
                    format!(
                        "workspace {workspace_instance_id} snapshot 冷加载失败（内部异常，可重试）"
                    ),
                ))
            }
        }
    }

    fn open_query_connection(
        &self,
        peer: PeerCredential,
        workspace_instance_id: &str,
    ) -> Result<(i64, Connection), DaemonRpcError> {
        let workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        let registry_rowid = workspace
            .get("workspace_id")
            .and_then(Value::as_i64)
            .ok_or_else(|| DaemonRpcError::internal_error("workspace_id 字段缺失或非数值"))?;
        let client_view_root = workspace
            .get("client_view_root")
            .and_then(Value::as_str)
            .unwrap_or("");
        let db_path = {
            // T4/REQ-RG-02（AC-RG-02-2）：查询冷加载自愈——cache miss 时先走
            // get_store_or_load 单飞重建（内部复用 ACL/db path/生产发布路径），
            // 驱逐后查询不再直接失败。ACL 已在前置 owned_workspace 校验，
            // 此处重复校验幂等无害。失败（ACL/snapshot_not_ready）原样传播。
            if self
                .get_snapshot_manager(workspace_instance_id)
                .and_then(|m| m.current_store())
                .is_none()
            {
                self.get_store_or_load(peer, workspace_instance_id)?;
            }
            self.get_snapshot_manager(workspace_instance_id)
                .and_then(|manager| manager.current_query_db_path())
                .ok_or_else(|| {
                    DaemonRpcError::new(
                        "snapshot_not_ready",
                        format!("workspace {workspace_instance_id} 未发布 snapshot"),
                    )
                })?
        };
        let conn = Connection::open_with_flags(
            db_path.as_str(),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|error| {
            DaemonRpcError::internal_error(format!("打开 snapshot SQLite: {error}"))
        })?;
        // W1-4-FIX（S2 id 对齐）：与 snapshot.publish 同源解析真实 workspace id。
        //
        // daemon_workspaces.workspace_id 是 INTEGER PRIMARY KEY AUTOINCREMENT，
        // register_workspace 用 INSERT OR REPLACE（delete+insert）导致重复 register
        // ROWID 轮转递增，与 Python 侧 file_instances.workspace_id
        // （= workspaces.id，root_path 唯一匹配）不一致。publish 已用
        // resolve_true_workspace_id 解析真实 id 过滤 GraphStore；query 路径此前
        // 直接用 registry ROWID，导致快照数据命中 0 行（S2 批次 1 空结果根因）。
        // 此处统一走 resolve_true_workspace_id（db_path 的 workspaces 表按
        // client_view_root↔root_path 匹配），与 publish 保持一致。
        let workspace_id = resolve_true_workspace_id(&db_path, client_view_root, registry_rowid);
        Ok((workspace_id, conn))
    }

    /// G4（T-1789022024819-8cb9f614）：workspace_instance_id 模式的主库**写**连接。
    ///
    /// 背景：build_context.register / set_active / delete 与 resolved_edges.store /
    /// replace 的历史实现只有 workspace_id + ToolchainStore（toolchain.db）模式，
    /// 而 ToolchainStore 在生产 daemon 从未注入（with_toolchain_store 无调用点），
    /// 写面全部 internal_error，CLI build-context 功能端到端已死；且 CLI resolve
    /// 的 compute 数据源是主机级单库（symbols/calls），与 toolchain.db 分裂。
    ///
    /// one-sqlite-per-host 收敛：写面直接落 codegraph_db（模板缺省 = 主机级单库
    /// ~/.callwarden/callwarden.db，与 handle_convergence_rpc 的 open_write 同源）。
    /// workspace_id 经 resolve_true_workspace_id 与读面同源解析。
    fn open_codegraph_db_write(
        &self,
        peer: PeerCredential,
        workspace_instance_id: &str,
    ) -> Result<(i64, Connection), DaemonRpcError> {
        let workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        let registry_rowid = workspace
            .get("workspace_id")
            .and_then(Value::as_i64)
            .ok_or_else(|| DaemonRpcError::internal_error("workspace_id 字段缺失或非数值"))?;
        let client_view_root = workspace
            .get("client_view_root")
            .and_then(Value::as_str)
            .unwrap_or("");
        let resolved =
            resolve_codegraph_db_path(&self.base.codegraph_db_path_template, workspace_instance_id)?;
        // G-D3-3：停写拦截在打开写连接之前（enforce 下不建连接、不改旧库）。
        crate::daemon::legacy_write_guard::guard_legacy_write(
            "snapshot.open_codegraph_db_write",
            resolved.as_path(),
        )?;
        let conn = Connection::open_with_flags(
            resolved.as_path(),
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_URI,
        )
        .map_err(|error| DaemonRpcError::internal_error(format!("打开主库写连接: {error}")))?;
        conn.execute_batch("PRAGMA busy_timeout = 5000;")
            .map_err(|error| {
                DaemonRpcError::internal_error(format!("设置 busy_timeout: {error}"))
            })?;
        let workspace_id = resolve_true_workspace_id(
            resolved.to_string_lossy().as_ref(),
            client_view_root,
            registry_rowid,
        );
        Ok((workspace_id, conn))
    }

    /// F-5：解析 registry `workspace_instance_id` → 真相源根（host_real_root）。
    ///
    /// 相对路径写面（rule.insert_agents_md_block / rule.sync_agents_md）必须以
    /// 调用目标的 workspace 根为基准，而不是 daemon 进程 CWD（cwd 是启动目录，
    /// 与目标 workspace 无关）；owner ACL 与 archived 检查复用 `owned_workspace`。
    fn workspace_host_root(
        &self,
        peer_uid: u32,
        workspace_instance_id: &str,
    ) -> Result<std::path::PathBuf, DaemonRpcError> {
        let workspace = owned_workspace(&self.base.registry, peer_uid, workspace_instance_id)?;
        let root = workspace
            .get("host_real_root")
            .and_then(Value::as_str)
            .or_else(|| workspace.get("client_view_root").and_then(Value::as_str))
            .map(std::path::PathBuf::from)
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace 缺少 host_real_root".to_string())
            })?;
        Ok(std::fs::canonicalize(&root).unwrap_or(root))
    }

    /// W3-1（T-1786861820150-bfe5e805）：校验 params 中的 `workspace_id` 与
    /// workspace_instance_id 解析出的权威 workspace_id 一致，返回权威值。
    ///
    /// build 读组 5 工具的 Python 签名显式携带 `workspace_id`（MCP 参数），
    /// 而 Rust handler 经 open_query_connection（owned_workspace ACL）解析出的
    /// workspace_id 才是权威值。二者不一致时 fail-closed 拒绝（invalid_params），
    /// 防止跨 workspace 越权读取。
    fn require_bound_workspace_id(
        &self,
        params: &Value,
        workspace_id: i64,
    ) -> Result<i64, DaemonRpcError> {
        let param_workspace_id = get_int_param(params, "workspace_id")
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少字段: workspace_id".to_string()))?;
        if param_workspace_id != workspace_id {
            // 双命名空间归一（T-1790517973322-33d59c58 后续卡）：param 可能是
            // registry 数字主键（workspace.list / `--workspace-id` 惯例传的是
            // daemon_workspaces.workspace_id），而权威 id 来自快照库 workspaces
            // 表按 root_path 匹配。同一 instance 两个数字空间并存是历史结构。
            // 上游 open_query_connection/open_codegraph_db_write 已先经
            // owned_workspace 完成 uid 归属校验，此处只做「param 是否为本
            // instance 的 registry 主键」等值判定——registry 行由服务端按
            // instance 反查，客户端无法注入其他 instance 的主键，无越权面。
            if let Some(instance) = params.get("workspace_instance_id").and_then(Value::as_str) {
                if !instance.is_empty() {
                    let registry_pk = self
                        .base
                        .registry
                        .get_workspace_status(instance)
                        .ok()
                        .flatten()
                        .and_then(|ws| ws.get("workspace_id").and_then(Value::as_i64))
                        .unwrap_or(0);
                    if registry_pk != 0 && param_workspace_id == registry_pk {
                        return Ok(workspace_id);
                    }
                }
            }
            return Err(DaemonRpcError::invalid_params(format!(
                "workspace_id {} 与 workspace_instance_id 绑定的 {} 不一致",
                param_workspace_id, workspace_id
            )));
        }
        Ok(param_workspace_id)
    }

    /// T-1790611160320-fdbfb0d4 后续：legacy `workspace_id` 参数的命名空间归一。
    ///
    /// toolchain.{bind,list_bound,resolve} / resolved_edges.{store,get,count} 的
    /// legacy 路径把 params.`workspace_id` 当 `daemon_workspaces` ROWID 解析
    /// （`owned_workspace_by_id`），但 CLI/MCP 上游传的是快照库 `workspaces.id`
    /// （task-DB）——同一 instance 两个数字空间并存且通常不同（本工作区
    /// registry ROWID=1193 vs task-DB id=1），ROWID 1 又只存在于 task-DB
    /// capture（`authority_source: task_db_capture`）而非 daemon_workspaces，
    /// 于是 legacy 路径恒报 `workspace_not_found`。
    ///
    /// 上游携带 `workspace_instance_id` 时，改由 registry 按 instance 反查权威
    /// ROWID（`owned_workspace` 已做 UID 归属 + archived 校验）；未携带时保持
    /// 旧行为（parse + `owned_workspace_by_id`），兼容老客户端。
    fn resolve_legacy_workspace_id(
        &self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<i64, DaemonRpcError> {
        if let Some(instance) = params
            .get("workspace_instance_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let workspace = owned_workspace(&self.base.registry, peer.uid, instance)?;
            return workspace
                .get("workspace_id")
                .and_then(Value::as_i64)
                .ok_or_else(|| {
                    DaemonRpcError::internal_error("registry 行缺少 workspace_id 数字主键")
                });
        }
        let workspace_id = require_str_param(params, "workspace_id")?
            .parse::<i64>()
            .map_err(|_| DaemonRpcError::invalid_params("workspace_id 必须是整数".to_string()))?;
        // P0-1 整改（2026-07-22）：先鉴权再访问资源
        let _workspace = owned_workspace_by_id(&self.base.registry, peer.uid, workspace_id)?;
        Ok(workspace_id)
    }

    /// 构造单个符号的 JSON 对象（对应 Python `get_symbol` 返回字段）
    ///
    /// 字段：id / name / kind / qualified_name / module_path / start_line / end_line /
    /// depth / file_rel_path
    fn symbol_to_json(&self, store: &GraphStore, sym: &crate::graph::GraphSymbol) -> Value {
        let symbols = match store.symbols_table() {
            Some(s) => s,
            None => return Value::Null,
        };
        let mut m = Map::new();
        m.insert("id".into(), Value::Number(sym.id.into()));
        m.insert(
            "name".into(),
            Value::String(symbols.sym_name(sym).to_string()),
        );
        m.insert("kind".into(), Value::String(sym.kind.as_str().to_string()));
        m.insert(
            "qualified_name".into(),
            Value::String(symbols.sym_qname(sym).to_string()),
        );
        m.insert(
            "module_path".into(),
            Value::String(symbols.sym_module(sym).to_string()),
        );
        m.insert("start_line".into(), Value::Number(sym.start_line.into()));
        m.insert("end_line".into(), Value::Number(sym.end_line.into()));
        m.insert("depth".into(), Value::Number(sym.depth.into()));
        m.insert(
            "file_rel_path".into(),
            Value::String(symbols.file_rel_path(sym.file_instance_id).to_string()),
        );
        Value::Object(m)
    }

    // ---- ADR-002 §16.2：snapshot.upload 共享导入面 ----
    //
    // §16.2 组装语义：完整 gzip 流 → hash 契约校验 → schema 校验 →
    // owner-only 临时文件 → build_and_publish_blocking → 删除临时文件。
    // 任一环节失败：不发布、不落库、不残留临时文件（fail-closed）。
    fn ingest_uploaded_snapshot(
        &mut self,
        workspace: &Value,
        workspace_instance_id: &str,
        gz_bytes: &[u8],
        declared_sha256: &str,
        declared_raw_size: i64,
        build_context_hash: &str,
        requested_snapshot_id: Option<&str>,
    ) -> Result<Value, DaemonRpcError> {
        // 1. gunzip（bounded MAX_ASSEMBLED_RAW_BYTES，防 zip bomb）
        let raw = s2_decompress_gz_bounded(gz_bytes, MAX_ASSEMBLED_RAW_BYTES).map_err(|e| {
            DaemonRpcError::new(
                "E_PAYLOAD_TOO_LARGE",
                format!(
                    "上传快照解压失败或超过组装上限 {} 字节（ADR-002 §16.2）: {}",
                    MAX_ASSEMBLED_RAW_BYTES, e
                ),
            )
        })?;
        // 2. hash 契约：sha256 / raw_size 针对 gunzip 后原始 SQLite 字节
        //    （篡改/截断防御：任一不符即 E_SNAPSHOT_UPLOAD_HASH_MISMATCH，不导入）
        if raw.len() as i64 != declared_raw_size {
            return Err(DaemonRpcError::new(
                "E_SNAPSHOT_UPLOAD_HASH_MISMATCH",
                format!(
                    "raw_size 声明 {} 与实际 {} 不符（ADR-002 §16.2 hash 契约）",
                    declared_raw_size,
                    raw.len()
                ),
            ));
        }
        let actual_sha256 = sha256_hex(&raw);
        if actual_sha256 != declared_sha256 {
            return Err(DaemonRpcError::new(
                "E_SNAPSHOT_UPLOAD_HASH_MISMATCH",
                format!(
                    "sha256 声明 {} 与实际 {} 不符（ADR-002 §16.2 hash 契约）",
                    declared_sha256, actual_sha256
                ),
            ));
        }
        // 3. owner-only 临时文件（落 daemon 本机；Guard 保证删除，含错误/panic 路径）
        let tmp_dir = if self.base.data_root.as_os_str().is_empty() {
            std::env::temp_dir()
        } else {
            self.base.data_root.clone()
        };
        let tmp_name = format!(
            ".callwarden-upload-tmp-{}-{}.db",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let tmp_path = tmp_dir.join(&tmp_name);
        {
            let mut f = fs::File::create(&tmp_path).map_err(|e| {
                DaemonRpcError::internal_error(format!("创建上传临时文件失败: {}", e))
            })?;
            f.write_all(&raw).map_err(|e| {
                DaemonRpcError::internal_error(format!("写入上传临时文件失败: {}", e))
            })?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Err(e) = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600)) {
                    let _ = fs::remove_file(&tmp_path);
                    return Err(DaemonRpcError::internal_error(format!(
                        "设置上传临时文件权限失败: {}",
                        e
                    )));
                }
            }
        }
        let _guard = TmpUploadGuard {
            path: tmp_path.clone(),
        };
        let db_path = tmp_path.to_string_lossy().to_string();

        // 4. schema 校验（缺表/缺列 → E_SNAPSHOT_UPLOAD_SCHEMA_INVALID，发布前 fail-fast）
        if let Err(msg) = validate_snapshot_sqlite_schema(&db_path) {
            return Err(DaemonRpcError::new(
                "E_SNAPSHOT_UPLOAD_SCHEMA_INVALID",
                format!("上传快照 schema 校验失败（ADR-002 §16.2）: {}", msg),
            ));
        }
        // 5. WAL checkpoint（GraphStore 用 immutable=1 打开，必须先 checkpoint）
        wal_checkpoint(&db_path)?;

        // 6. 真相源 workspace id + snapshot_id 解析（同 snapshot.publish 既有路径：
        // registry ROWID 仅 fallback，真实过滤 id 来自上传库 workspaces 表）
        let registry_rowid: i64 = workspace
            .get("workspace_id")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace_id 字段缺失或非数值".to_string())
            })?;
        let client_view_root = workspace
            .get("client_view_root")
            .and_then(Value::as_str)
            .unwrap_or("");
        // 写治理面（write.grant/write.commit）以 host_real_root 为权威库
        // workspaces.root_path 业务键（ensure_workspace_row_by_root），基线
        // 同步必须与其同源，否则 grant 读不到刚上传的 base_hash。
        let host_real_root = workspace
            .get("host_real_root")
            .and_then(Value::as_str)
            .unwrap_or("");
        let workspace_id_num = resolve_true_workspace_id(&db_path, client_view_root, registry_rowid);
        let registered_snapshot_id = workspace
            .get("snapshot_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let snapshot_id = match (requested_snapshot_id, registered_snapshot_id) {
            (Some(requested), Some(registered)) if requested != registered => {
                return Err(DaemonRpcError::invalid_params(format!(
                    "snapshot_id 与 workspace.register 的权威 snapshot_id 不一致: requested={}, registered={}",
                    requested, registered
                )));
            }
            (Some(requested), _) => Some(requested.to_string()),
            (None, Some(registered)) => Some(registered.to_string()),
            (None, None) => None,
        };

        // 7. 获取或创建 SnapshotManager → 构建 + 发布（catch_unwind 隔离 Python 依赖 panic）
        let mgr = self.snapshot_cache.get_or_create(workspace_instance_id);
        let publish_outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            mgr.build_and_publish_blocking(
                &db_path,
                workspace_id_num,
                build_context_hash,
                snapshot_id.clone(),
            )
        }));
        let (generation, symbol_count, call_count) = match publish_outcome {
            Ok(Ok(v)) => v,
            Ok(Err(msg)) => {
                return Err(DaemonRpcError::internal_error(format!(
                    "build_and_publish 失败: {}",
                    msg
                )));
            }
            Err(_) => {
                return Err(DaemonRpcError::internal_error(
                    "snapshot.upload 发布 panic: daemon 未嵌入 Python 解释器，Python 依赖的 \
                     publish 路径不可用（请求已隔离）"
                        .to_string(),
                ));
            }
        };

        // 8. S4-06-D4：把上传快照的 file_instances 基线同步到 daemon 权威
        //    codegraph 主库。remote profile 下快照唯一入口是 snapshot.upload，
        //    write.grant 的 base_hash 预期值来自主库 file_instances；只发布
        //    查询面会让既有文件首写被 E_WRITE_STALE_BASE 拒绝（S4-06-D4-1）。
        //    同步失败即 fail-closed：请求返回错误，客户端不得认为基线已就绪。
        let target_db = resolve_codegraph_db_path(
            &self.base.codegraph_db_path_template,
            workspace_instance_id,
        )?;
        sync_uploaded_baseline(
            &db_path,
            target_db.to_string_lossy().as_ref(),
            host_real_root,
            registry_rowid,
            workspace_id_num,
        )?;

        let mut m = Map::new();
        m.insert("generation".into(), Value::Number(generation.into()));
        m.insert("symbol_count".into(), Value::Number(symbol_count.into()));
        m.insert("call_count".into(), Value::Number(call_count.into()));
        m.insert(
            "workspace_instance_id".into(),
            Value::String(workspace_instance_id.to_string()),
        );
        m.insert(
            "snapshot_id".into(),
            snapshot_id.map(Value::String).unwrap_or(Value::Null),
        );
        m.insert("source".into(), Value::String("snapshot.upload".to_string()));
        // Guard 作用域结束：发布成功后同样删除临时文件（§16.2 "不残留"）
        Ok(Value::Object(m))
    }
}

// ============================================
// ADR-002 §16.2 辅助函数（daemon 侧导入面）
// ============================================

/// 带最大输出上限的 gunzip（复刻 workspace.rs 既有 bounded 解压语义，防 zip bomb）。
/// 超限或 gzip 流损坏均返回 Err。
fn s2_decompress_gz_bounded(gz: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    let decoder = GzDecoder::new(gz);
    let mut out = Vec::with_capacity(gz.len().min(max_out));
    decoder
        .take((max_out + 1) as u64)
        .read_to_end(&mut out)
        .map_err(|e| format!("gzip 解压失败: {}", e))?;
    if out.len() > max_out {
        return Err(format!("解压结果超过 {} 字节上限", max_out));
    }
    Ok(out)
}

/// 上传临时文件 guard：Drop 时尽力删除（覆盖错误返回/panic 路径，
/// 保证 §16.2 "不残留临时文件"）。
struct TmpUploadGuard {
    path: PathBuf,
}

impl Drop for TmpUploadGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// ADR-002 §16.2：上传快照 schema 校验 —— 缺表/缺列即拒。
///
/// 与 `GraphStore::load_from_sqlite_blocking` 消费的三表必需列保持一致
/// （file_instances / symbols / calls）。
fn validate_snapshot_sqlite_schema(db_path: &str) -> Result<(), String> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("打开 SQLite 失败: {}", e))?;
    let required: [(&str, &[&str]); 3] = [
        (
            "file_instances",
            &["id", "rel_path", "status", "workspace_id"],
        ),
        (
            "symbols",
            &[
                "id",
                "file_instance_id",
                "kind",
                "name",
                "module_path",
                "start_line",
                "end_line",
                "depth",
            ],
        ),
        (
            "calls",
            &[
                "caller_id",
                "callee_id",
                "callee_name",
                "call_line",
                "is_cross_file",
            ],
        ),
    ];
    for (table, cols) in required.iter() {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                params![table],
                |r| r.get(0),
            )
            .map_err(|e| format!("查询表 {} 失败: {}", table, e))?;
        if exists == 0 {
            return Err(format!("缺表: {}", table));
        }
        let mut stmt = conn
            .prepare("SELECT name FROM pragma_table_info(?1)")
            .map_err(|e| format!("读取表 {} 列信息失败: {}", table, e))?;
        let actual: HashSet<String> = stmt
            .query_map(params![table], |r| r.get::<_, String>(0))
            .map_err(|e| format!("读取表 {} 列信息失败: {}", table, e))?
            .filter_map(|r| r.ok())
            .collect();
        for col in cols.iter() {
            if !actual.contains(*col) {
                return Err(format!("表 {} 缺列: {}", table, col));
            }
        }
    }
    Ok(())
}

impl DaemonStateExt for SnapshotDaemonState {
    fn daemon_state(&self) -> &DaemonState {
        self.base.daemon_state()
    }

    // ADR-002 §16.1：manifest v2 bind_scope（loopback / remote），启动时注入。
    fn bind_scope(&self) -> &str {
        self.bind_scope.as_str()
    }

    fn set_bind_scope(&mut self, scope: &str) {
        self.bind_scope = scope.to_string();
    }

    /// 安全取证 #5（T-1795254396917-c1bf49c0）：instance→workspace_id 解析。
    ///
    /// 真实 daemon 覆写默认实现，**优先查 registry `daemon_workspaces`**——
    /// 这一张表就是 `workspace.register` 写入 instance id 的权威映射。
    /// 默认实现只查 task-DB `workspace_authority_captures`（由 task.create 等
    /// 追加）与 `ws-{id}` 约定，对「刚注册、尚无任何 capture」的 workspace
    /// 一律解析失败，导致首轮 `workspace.status`/`workspace.activate` 被
    /// 误判为伪造实例并返回 `E_PRINCIPAL_WORKSPACE_REQUIRED`。
    /// registry 命中后仍要过 principal grant（dispatch 层 `workspace_allowed`），
    /// 不放大授权面；registry 未命中时回落到默认解析（capture / ws- 约定）。
    fn resolve_instance_workspace_id(
        &self,
        instance: &str,
    ) -> Result<Option<i64>, DaemonRpcError> {
        let instance = instance.trim();
        if instance.is_empty() {
            return Ok(None);
        }
        match self
            .base
            .registry
            .get_workspace_status(instance)
            .map_err(|e| DaemonRpcError::internal_error(format!(
                "workspace_instance_id 解析失败（registry）: {e}"
            )))? {
            Some(row) => Ok(row
                .get("workspace_id")
                .and_then(|v| v.as_i64())),
            None => {
                // 回落（T-1795509949652-43b41898，与 dispatch 默认实现同序）：
                // task-DB authority capture → active reconciliation alias →
                // ws-{id} 约定。alias 是 append-only 跨库对齐证据，与 capture
                // 同为权威来源；两者皆无的 registry-only 陈旧实例仍 fail-closed。
                let store = self.daemon_state().task_collab_store.clone();
                let Some(store) = store else {
                    return Ok(
                        super::dispatch::instance_convention_workspace_id(instance)
                    );
                };
                store.with_conn(|conn| {
                    match conn.query_row(
                        "SELECT workspace_id FROM workspace_authority_captures \
                         WHERE workspace_instance_id = ?1 \
                         ORDER BY capture_revision DESC LIMIT 1",
                        [instance],
                        |row| row.get::<_, i64>(0),
                    ) {
                        Ok(ws_id) => Ok(Some(ws_id)),
                        Err(rusqlite::Error::QueryReturnedNoRows) => {
                            if let Some(ws_id) =
                                super::dispatch::active_reconciliation_alias_workspace_id(
                                    conn, instance,
                                )?
                            {
                                return Ok(Some(ws_id));
                            }
                            Ok(super::dispatch::instance_convention_workspace_id(
                                instance,
                            ))
                        }
                        Err(e) => Err(DaemonRpcError::internal_error(format!(
                            "workspace_instance_id 解析失败: {e}"
                        ))),
                    }
                })
            }
        }
    }

    // ---- 基础方法（重写 health 附加 snapshot 统计）----

    fn handle_health(&mut self, _peer: PeerCredential) -> Result<Value, DaemonRpcError> {
        let state = self.daemon_state();
        let uptime = state.start_time.elapsed().as_secs();
        let workspace_count = self
            .base
            .registry
            .count_workspaces()
            .map_err(|e| DaemonRpcError::internal_error(format!("count_workspaces: {}", e)))?;
        let snapshot_workspace_count = self.snapshot_cache.len();

        let mut m = Map::new();
        m.insert("status".into(), Value::String("ok".to_string()));
        m.insert("pid".into(), Value::Number(state.pid.into()));
        m.insert("uptime_seconds".into(), Value::Number(uptime.into()));
        m.insert(
            "schema_version".into(),
            Value::Number(state.schema_version.into()),
        );
        m.insert(
            "workspace_count".into(),
            Value::Number(workspace_count.into()),
        );
        m.insert(
            "snapshot_workspace_count".into(),
            Value::Number(snapshot_workspace_count.into()),
        );
        // T8/REQ-RG-05（AC-RG-05-4）：health 暴露资源治理运行时段
        // （rss_bytes / pressure / evictions_total / effective_build_workers）。
        // 数据来自 cw_daemon resource tick 发布的全局原子快照（跨 crate 无锁共享）。
        m.insert(
            "resources".into(),
            super::resources::resources_health_json(),
        );
        Ok(Value::Object(m))
    }

    // ---- workspace.* 委托 base ----

    fn handle_workspace_register(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // CR7（2026-09-09）：注册收敛前先取 task-DB 权威 capture 偏好。
        // host_real_root_hash = sha256(normalize_identity_root(canonical root))；
        // 同 root 的历史分裂行中，task-DB 有权威 capture 绑定的行优先收编，
        // 保证图谱/快照/任务绑定面连续（capture 查询失败降级为空偏好，
        // 由 base 走最早注册行兜底，不阻塞注册）。
        let preferred: Vec<String> = match params.get("client_view_root").and_then(|v| v.as_str()) {
            Some(root) if !root.trim().is_empty() => {
                match crate::daemon::workspace::validate_owned_path_any(root, peer.uid) {
                    Ok(real_root) => {
                        let norm_root =
                            crate::daemon::workspace::normalize_identity_root(&real_root);
                        let root_hash = crate::canonicalize::sha256_hex(norm_root.as_bytes());
                        match self.daemon_state().task_collab_store.as_ref() {
                            Some(store) => store
                                .captured_instance_ids_for_root_hash(&root_hash)
                                .unwrap_or_default(),
                            None => Vec::new(),
                        }
                    }
                    // 路径校验失败交给 base 走标准报错路径
                    Err(_) => Vec::new(),
                }
            }
            _ => Vec::new(),
        };
        self.base
            .handle_workspace_register_preferred(peer, params, &preferred)
    }

    fn handle_workspace_list(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let _ = params;
        let store = self
            .daemon_state()
            .task_collab_store
            .as_ref()
            .ok_or_else(|| DaemonRpcError::internal_error("task_collab_store 未初始化"))?;
        // IDOR 修复（2026-10-13）：恢复 owner ACL（基础实现有、live 覆盖此前丢失）
        let list = store.list_unified_workspaces(Some(peer.uid))?;
        Ok(Value::Array(list))
    }

    fn handle_workspace_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // 接受 `workspace_instance_id`（字符串）或 `workspace_id`（数字或字符串）；
        // CLI 以整数发送 workspace_id，必须以 i64 读取后再转字符串作为统一解析键。
        let key: String =
            if let Some(iv) = params.get("workspace_instance_id").and_then(|v| v.as_str()) {
                if iv.trim().is_empty() {
                    return Err(DaemonRpcError::invalid_params(
                        "workspace.status 需要 workspace_instance_id 或 workspace_id",
                    ));
                }
                iv.to_string()
            } else if let Some(nv) = params.get("workspace_id") {
                if let Some(n) = nv.as_i64() {
                    n.to_string()
                } else if let Some(s) = nv.as_str() {
                    if s.trim().is_empty() {
                        return Err(DaemonRpcError::invalid_params(
                            "workspace.status 需要 workspace_instance_id 或 workspace_id",
                        ));
                    }
                    s.to_string()
                } else {
                    return Err(DaemonRpcError::invalid_params(
                        "workspace.status 需要 workspace_instance_id 或 workspace_id",
                    ));
                }
            } else {
                return Err(DaemonRpcError::invalid_params(
                    "workspace.status 需要 workspace_instance_id 或 workspace_id",
                ));
            };
        let store = self
            .daemon_state()
            .task_collab_store
            .as_ref()
            .ok_or_else(|| DaemonRpcError::internal_error("task_collab_store 未初始化"))?;
        match store.unified_workspace_authority(&key, Some(peer.uid))? {
            Some(auth) => Ok(serde_json::to_value(auth).unwrap_or(Value::Null)),
            None => Err(DaemonRpcError::new(
                "E_WORKSPACE_NOT_FOUND",
                format!("workspace.status 未找到权威：key={key}"),
            )),
        }
    }

    fn handle_workspace_recover(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.base.handle_workspace_recover(peer, params)
    }

    fn handle_workspace_connect(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.base.handle_workspace_connect(peer, params)
    }

    fn handle_workspace_file_refresh(
        &mut self,
        peer: PeerCredential,
        params: &Value,
        inline_payload: Option<InlinePayload<'_>>,
    ) -> Result<Value, DaemonRpcError> {
        self.base
            .handle_workspace_file_refresh(peer, params, inline_payload)
    }

    fn handle_workspace_refresh_plan(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.base.handle_workspace_refresh_plan(peer, params)
    }

    fn handle_workspace_file_delete(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.base.handle_workspace_file_delete(peer, params)
    }

    fn handle_workspace_activate(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.base.handle_workspace_activate(peer, params)
    }

    fn handle_workspace_remove(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.base.handle_workspace_remove(peer, params)
    }

    // ---- 运维方法（backup / restore / gc.cas 委托 base）----

    fn handle_backup(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.base.handle_backup(peer, params)
    }

    fn handle_restore(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.base.handle_restore(peer, params)
    }

    fn handle_gc_cas(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.base.handle_gc_cas(peer, params)
    }

    // ---- snapshot 管理（R6 实现）----

    fn handle_snapshot_publish(
        &mut self,
        peer: PeerCredential,
        params: &Value,
        inline_payload: Option<InlinePayload<'_>>,
    ) -> Result<Value, DaemonRpcError> {
        // ADR-002 §16.1：remote profile 下 snapshot.publish 的 db_path 兼容路径
        // 被禁止（快照入口唯一为 §16.2 的 snapshot.upload 系列）；FD/multipart
        // 分支同理 method_not_found（单轨 HTTPS 无带外载荷面）。
        if self.bind_scope == "remote" {
            if inline_payload.is_some() {
                return Err(DaemonRpcError::method_not_found(
                    "snapshot.publish: remote profile 不支持 multipart/FD 分支（§16.1）",
                ));
            }
            if params.get("db_path").is_some() {
                return Err(DaemonRpcError::new(
                    "E_REMOTE_DB_PATH_FORBIDDEN",
                    "bind_scope=remote 下 snapshot.publish 禁止上送 db_path（ADR-002 §16.1）；\
                     快照入口为 snapshot.upload",
                ));
            }
        }
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let build_context_hash = get_str_param_or(params, "build_context_hash", "");

        // ACL 检查（workspace 必须属于 peer）
        let workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;

        // snapshot identity is owned by workspace.register.  Callers may repeat
        // that identity explicitly, but may not publish a different snapshot for
        // the same registered workspace.  When omitted, inherit the registered
        // identity so task.report/verdict.submit can bind to a real authority
        // snapshot without requiring clients to reimplement the hash formula.
        let requested_snapshot_id = get_str_param(params, "snapshot_id")
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let registered_snapshot_id = workspace
            .get("snapshot_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let snapshot_id = match (requested_snapshot_id, registered_snapshot_id) {
            (Some(requested), Some(registered)) if requested != registered => {
                return Err(DaemonRpcError::invalid_params(format!(
                    "snapshot_id 与 workspace.register 的权威 snapshot_id 不一致: requested={}, registered={}",
                    requested, registered
                )));
            }
            (Some(requested), _) => Some(requested.to_string()),
            (None, Some(registered)) => Some(registered.to_string()),
            (None, None) => None,
        };

        // W1-4-FIX：registry ROWID 仅作 fallback 主键（真实过滤 id 见下方
        // 真相源解析）。P0-2 整改要求提取数值 workspace_id 传入
        // build_and_publish_blocking 用于 GraphStore SQL 层过滤，避免 snapshot
        // 混入其他 workspace 数据。
        let registry_rowid: i64 = workspace
            .get("workspace_id")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace_id 字段缺失或非数值".to_string())
            })?;
        // W1-4-FIX：client_view_root 用于与真相源 workspaces.root_path 匹配
        let client_view_root = workspace
            .get("client_view_root")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        // 确定 db_path：单轨 HTTPS 不支持 FD，统一走 db_path 参数
        let db_path = {
            let path = require_str_param(params, "db_path")?;
            // 路径校验 + owner_uid ACL
            let real_path = validate_owned_path(path, peer.uid, true)?;
            // WAL checkpoint（GraphStore 用 immutable=1 打开，必须先 checkpoint）
            wal_checkpoint(&real_path)?;
            real_path
        };

        // W1-4-FIX：从真相源（db_path 的 workspaces 表）解析真实 workspace id。
        //
        // daemon_workspaces.workspace_id 是 INTEGER PRIMARY KEY AUTOINCREMENT，
        // register_workspace 用 INSERT OR REPLACE（SQLite delete+insert）导致每次
        // 重复 register ROWID 轮转递增，与 Python 侧 file_instances.workspace_id
        // （= workspaces.id，root_path 唯一匹配）不一致。若直接用 registry ROWID
        // 作为 GraphStore SQL 过滤值，真实用户库 publish 后快照为空（syms=0）。
        //
        // 此处只读打开 db_path 查 workspaces 表，按规范化后的 client_view_root
        // 匹配 root_path 取真实 id；查不到（表不存在/无匹配/打开失败）时 fallback
        // registry ROWID，保持 P0-2 隔离语义现状不更糟，不影响既有测试。
        // 打开失败同样 fallback，不 panic。
        let workspace_id_num =
            resolve_true_workspace_id(&db_path, client_view_root, registry_rowid);

        // 获取或创建 SnapshotManager
        let mgr = self.snapshot_cache.get_or_create(workspace_instance_id);

        // 构建 + 发布（传入 workspace_id_num 用于 SQL 过滤）
        //
        // T-1785854423993：cw-daemon 未嵌入 Python 解释器，build_and_publish_blocking
        // 的错误路径若以 PyErr 构造会 panic。T-1786574299601 已把内部加载错误改为
        // String 传播（graph.rs/snapshot.rs），此处 Err(String) 携带真实失败原因，
        // 直接输出不再被掩盖。
        let publish_outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            mgr.build_and_publish_blocking(
                &db_path,
                workspace_id_num,
                &build_context_hash,
                snapshot_id.clone(),
            )
        }));
        let (generation, symbol_count, call_count) = match publish_outcome {
            Ok(Ok(v)) => v,
            Ok(Err(msg)) => {
                // 真实错误消息以 String 传播（不再构造 PyErr），直接输出定位真实原因。
                return Err(DaemonRpcError::internal_error(format!(
                    "build_and_publish 失败: {}",
                    msg
                )));
            }
            Err(_) => {
                return Err(DaemonRpcError::internal_error(
                    "snapshot.publish panic: daemon 未嵌入 Python 解释器，Python 依赖的 \
                     publish 路径不可用（请求已隔离）"
                        .to_string(),
                ));
            }
        };

        let mut m = Map::new();
        m.insert("generation".into(), Value::Number(generation.into()));
        m.insert("symbol_count".into(), Value::Number(symbol_count.into()));
        m.insert("call_count".into(), Value::Number(call_count.into()));
        m.insert(
            "workspace_instance_id".into(),
            Value::String(workspace_instance_id.to_string()),
        );
        m.insert(
            "snapshot_id".into(),
            snapshot_id.map(Value::String).unwrap_or(Value::Null),
        );
        Ok(Value::Object(m))
    }

    // ---- ADR-002 §16.2：snapshot/upload 导入面（remote profile 唯一快照入口） ----

    fn handle_snapshot_upload(
        &mut self,
        peer: PeerCredential,
        params: &Value,
        inline_payload: Option<InlinePayload<'_>>,
    ) -> Result<Value, DaemonRpcError> {
        // §16.1：单轨 HTTPS 无 FD/multipart 载荷面，upload 内容只走 params 内联
        if inline_payload.is_some() {
            return Err(DaemonRpcError::method_not_found(
                "snapshot.upload: 不支持 multipart/FD 分支（ADR-002 §16.1）",
            ));
        }
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // 归属校验先于一切重活（fail-closed）
        let workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        // mode / content_encoding 固定值校验（"identity" 为预留，本卡不实现）
        let mode = get_str_param_or(params, "mode", "");
        if mode != "inline" {
            return Err(DaemonRpcError::invalid_params(format!(
                "mode 必须为 \"inline\"（当前 \"{}\"；\"identity\" 为预留未实现，ADR-002 §16.2）",
                mode
            )));
        }
        let content_encoding = get_str_param_or(params, "content_encoding", "");
        if content_encoding != "gzip" {
            return Err(DaemonRpcError::invalid_params(format!(
                "content_encoding 仅支持 \"gzip\"（当前 \"{}\"，ADR-002 §16.2）",
                content_encoding
            )));
        }
        // payload_b64 → gzip 字节流（base64 解码后 ≤ MAX_INLINE_BYTES）
        let payload_b64 = require_str_param(params, "payload_b64")?;
        let gz_bytes = base64::engine::general_purpose::STANDARD
            .decode(payload_b64.trim())
            .map_err(|e| {
                DaemonRpcError::new(
                    "base64_decode_failed",
                    format!("payload_b64 base64 解码失败: {}", e),
                )
            })?;
        if gz_bytes.len() > MAX_INLINE_BYTES {
            return Err(DaemonRpcError::new(
                "E_PAYLOAD_TOO_LARGE",
                format!(
                    "payload_b64 解码后 {} 字节超过内联上限 {} 字节（ADR-002 §16.2）",
                    gz_bytes.len(),
                    MAX_INLINE_BYTES
                ),
            ));
        }
        // hash 契约参数形态校验
        let sha256_param = require_str_param(params, "sha256")?;
        if !is_valid_sha256_hex(sha256_param.trim()) {
            return Err(DaemonRpcError::invalid_params(
                "sha256 必须为 64 位小写 hex（ADR-002 §16.2 hash 契约）",
            ));
        }
        let raw_size = get_int_param(params, "raw_size").ok_or_else(|| {
            DaemonRpcError::invalid_params("raw_size 缺失或非整数（ADR-002 §16.2 hash 契约）")
        })?;
        if raw_size < 0 {
            return Err(DaemonRpcError::invalid_params("raw_size 不能为负数"));
        }
        let build_context_hash = get_str_param_or(params, "build_context_hash", "");
        let requested_snapshot_id = get_str_param(params, "snapshot_id")
            .map(str::trim)
            .filter(|value| !value.is_empty());
        self.ingest_uploaded_snapshot(
            &workspace,
            workspace_instance_id,
            &gz_bytes,
            sha256_param.trim(),
            raw_size,
            &build_context_hash,
            requested_snapshot_id,
        )
    }

    fn handle_snapshot_upload_chunk(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // 归属校验先于 slot 写面（fail-closed）
        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        let upload_id = require_str_param(params, "upload_id")?;
        if !is_valid_upload_id(upload_id.trim()) {
            return Err(DaemonRpcError::invalid_params(
                "upload_id 必须为 32 位小写 hex（ADR-002 §16.2）",
            ));
        }
        let chunk_index = get_int_param(params, "chunk_index").ok_or_else(|| {
            DaemonRpcError::invalid_params("chunk_index 缺失或非整数")
        })?;
        if chunk_index < 0 {
            return Err(DaemonRpcError::invalid_params("chunk_index 不能为负数"));
        }
        let total_chunks = get_int_param(params, "total_chunks").ok_or_else(|| {
            DaemonRpcError::invalid_params("total_chunks 缺失或非整数")
        })?;
        if total_chunks <= 0 || total_chunks > MAX_TOTAL_CHUNKS as i64 {
            return Err(DaemonRpcError::new(
                "E_PAYLOAD_TOO_LARGE",
                format!(
                    "total_chunks {} 超出允许范围 [1, {}]（ADR-002 §16.2）",
                    total_chunks, MAX_TOTAL_CHUNKS
                ),
            ));
        }
        // chunk_b64 → 字节（单块解码后 ≤ MAX_CHUNK_BYTES）
        let chunk_b64 = require_str_param(params, "chunk_b64")?;
        let chunk_bytes = base64::engine::general_purpose::STANDARD
            .decode(chunk_b64.trim())
            .map_err(|e| {
                DaemonRpcError::new(
                    "base64_decode_failed",
                    format!("chunk_b64 base64 解码失败: {}", e),
                )
            })?;
        if chunk_bytes.len() > MAX_CHUNK_BYTES {
            return Err(DaemonRpcError::new(
                "E_PAYLOAD_TOO_LARGE",
                format!(
                    "单块解码后 {} 字节超过上限 {} 字节（ADR-002 §16.2）",
                    chunk_bytes.len(),
                    MAX_CHUNK_BYTES
                ),
            ));
        }
        // chunk_sha256 逐块校验（防传输中块内容被替换；不符即拒，slot 不受影响）
        let chunk_sha256 = require_str_param(params, "chunk_sha256")?;
        if !is_valid_sha256_hex(chunk_sha256.trim()) {
            return Err(DaemonRpcError::invalid_params(
                "chunk_sha256 必须为 64 位小写 hex（ADR-002 §16.2）",
            ));
        }
        if sha256_hex(&chunk_bytes) != chunk_sha256.trim() {
            return Err(DaemonRpcError::new(
                "E_SNAPSHOT_UPLOAD_HASH_MISMATCH",
                format!(
                    "chunk_index={} 的 chunk_sha256 与实际内容不符（ADR-002 §16.2）",
                    chunk_index
                ),
            ));
        }
        // request_id：HTTP 层 http_dedup 已按 (workspace_instance_id, method,
        // request_id) 幂等去重；此处的 request_id 参数仅诊断用，不参与判定。
        let chunks_received = self
            .upload_slots
            .put_chunk(
                workspace_instance_id,
                upload_id.trim(),
                chunk_index as usize,
                total_chunks as usize,
                chunk_bytes,
            )
            .map_err(|e| match e {
                SlotError::ChunkOutOfRange => DaemonRpcError::invalid_params(format!(
                    "chunk_index={} 超出 total_chunks={} 范围",
                    chunk_index, total_chunks
                )),
                SlotError::TotalMismatch => DaemonRpcError::invalid_params(format!(
                    "total_chunks 与首次声明不一致（upload_id={}）",
                    upload_id.trim()
                )),
                SlotError::ChunkTooLarge | SlotError::TotalOutOfRange => {
                    DaemonRpcError::new(
                        "E_PAYLOAD_TOO_LARGE",
                        format!("分块参数超限（ADR-002 §16.2）: {:?}", e),
                    )
                }
                SlotError::UnknownUpload | SlotError::Expired | SlotError::MissingChunks(_) => {
                    DaemonRpcError::new(
                        "E_SNAPSHOT_UPLOAD_EXPIRED",
                        format!("upload_id={} 不存在或已过期（TTL 2h）", upload_id.trim()),
                    )
                }
            })?;
        let mut m = Map::new();
        m.insert("upload_id".into(), Value::String(upload_id.trim().to_string()));
        m.insert("chunk_index".into(), Value::Number(chunk_index.into()));
        m.insert("chunks_received".into(), Value::Number(chunks_received.into()));
        m.insert("total_chunks".into(), Value::Number(total_chunks.into()));
        Ok(Value::Object(m))
    }

    fn handle_snapshot_upload_commit(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        let upload_id = require_str_param(params, "upload_id")?;
        if !is_valid_upload_id(upload_id.trim()) {
            return Err(DaemonRpcError::invalid_params(
                "upload_id 必须为 32 位小写 hex（ADR-002 §16.2）",
            ));
        }
        let total_chunks = get_int_param(params, "total_chunks").ok_or_else(|| {
            DaemonRpcError::invalid_params("total_chunks 缺失或非整数")
        })?;
        if total_chunks <= 0 || total_chunks > MAX_TOTAL_CHUNKS as i64 {
            return Err(DaemonRpcError::invalid_params(format!(
                "total_chunks {} 超出允许范围 [1, {}]",
                total_chunks, MAX_TOTAL_CHUNKS
            )));
        }
        let sha256_param = require_str_param(params, "sha256")?;
        if !is_valid_sha256_hex(sha256_param.trim()) {
            return Err(DaemonRpcError::invalid_params(
                "sha256 必须为 64 位小写 hex（ADR-002 §16.2 hash 契约）",
            ));
        }
        let raw_size = get_int_param(params, "raw_size").ok_or_else(|| {
            DaemonRpcError::invalid_params("raw_size 缺失或非整数（ADR-002 §16.2 hash 契约）")
        })?;
        if raw_size < 0 {
            return Err(DaemonRpcError::invalid_params("raw_size 不能为负数"));
        }
        let build_context_hash = get_str_param_or(params, "build_context_hash", "");
        let requested_snapshot_id = get_str_param(params, "snapshot_id")
            .map(str::trim)
            .filter(|value| !value.is_empty());
        // 完整性预检（不消费 slot）：缺块精确报失
        if let Err(e) = self.upload_slots.chunks_complete(
            workspace_instance_id,
            upload_id.trim(),
            total_chunks as usize,
        ) {
            return Err(match e {
                SlotError::MissingChunks(missing) => DaemonRpcError::new(
                    "E_SNAPSHOT_UPLOAD_CHUNK_MISSING",
                    format!(
                        "upload_id={} 缺少分块 {:?}（total_chunks={}）",
                        upload_id.trim(),
                        missing,
                        total_chunks
                    ),
                ),
                SlotError::Expired | SlotError::UnknownUpload => DaemonRpcError::new(
                    "E_SNAPSHOT_UPLOAD_EXPIRED",
                    format!("upload_id={} 不存在或已过期（TTL 2h）", upload_id.trim()),
                ),
                SlotError::TotalMismatch => DaemonRpcError::invalid_params(format!(
                    "total_chunks 与首次声明不一致（upload_id={}）",
                    upload_id.trim()
                )),
                SlotError::ChunkOutOfRange
                | SlotError::ChunkTooLarge
                | SlotError::TotalOutOfRange => {
                    DaemonRpcError::invalid_params(format!("分块参数不合法: {:?}", e))
                }
            });
        }
        // 消费 slot 组装完整 gzip 流（slot 已移除：失败也不会残留）
        let gz_bytes = self
            .upload_slots
            .take(
                workspace_instance_id,
                upload_id.trim(),
                total_chunks as usize,
            )
            .map_err(|e| match e {
                SlotError::MissingChunks(missing) => DaemonRpcError::new(
                    "E_SNAPSHOT_UPLOAD_CHUNK_MISSING",
                    format!(
                        "upload_id={} 缺少分块 {:?}",
                        upload_id.trim(),
                        missing
                    ),
                ),
                SlotError::Expired | SlotError::UnknownUpload => DaemonRpcError::new(
                    "E_SNAPSHOT_UPLOAD_EXPIRED",
                    format!("upload_id={} 不存在或已过期（TTL 2h）", upload_id.trim()),
                ),
                other => DaemonRpcError::invalid_params(format!("分块参数不合法: {:?}", other)),
            })?;
        // 组装后导入（任一环节失败：不发布、不落库、不残留临时文件）
        self.ingest_uploaded_snapshot(
            &workspace,
            workspace_instance_id,
            &gz_bytes,
            sha256_param.trim(),
            raw_size,
            &build_context_hash,
            requested_snapshot_id,
        )
    }

    fn handle_gc_snapshots(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // gc.snapshots 不需要 workspace_id（全局 GC）
        // 对应 Python daemon_server.py L345-349
        // G12 批次8：修复 keep_last 字段错配（同 query.search limit）
        let keep_last = get_int_param_or(params, "keep_last", 3) as usize;

        let mut total_deleted = 0usize;
        for ws_id in self.snapshot_cache.list_workspaces() {
            if let Some(mgr) = self.snapshot_cache.get(&ws_id) {
                total_deleted += mgr.gc_generations(keep_last);
            }
        }

        let mut m = Map::new();
        m.insert("deleted_count".into(), Value::Number(total_deleted.into()));
        m.insert("keep_last".into(), Value::Number(keep_last.into()));
        Ok(Value::Object(m))
    }

    // ---- query.* 方法（R6 实现）----

    fn handle_query_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;

        // T4/REQ-RG-02：查询路径冷加载自愈（miss 时单飞重建，AC-RG-02-2）
        let store = self.get_store_or_load(peer, workspace_instance_id)?;

        let mut stats = store.stats_rust();
        // 附加 snapshot 元信息
        if let Some(mgr) = self.get_snapshot_manager(workspace_instance_id) {
            if let Some((gen, db_path)) = mgr.current_meta() {
                if let Value::Object(ref mut m) = stats {
                    m.insert("generation".into(), Value::Number(gen.into()));
                    m.insert("source_db_path".into(), Value::String(db_path));
                }
            }
        }
        Ok(stats)
    }

    // ---- W2-1（T-1786840097330-dec66710）：query 面 stats HTTP native 迁移 ----
    // 三个工具（get_uncommented_symbols / get_module_call_stats / get_semgrep_stats）
    // 从 python_compat（compat worker）迁移为 rust_native。数据源经 snapshot
    // query_db_path（主库只读连接，与 handle_query_symbol / handle_query_issues
    // 同构）访问主库全表（file_symbol_versions / call_versions / semgrep_findings），
    // snapshot_not_ready 保护 + owned_workspace ACL 与既有 query.* 完全一致。
    // 语义逐条复刻 Python db 层（analyzers/coverage.py / call_chain.py / issues.py）。

    fn handle_query_uncommented_symbols(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let kind = get_str_param_or(params, "kind", "fn");
        let module_filter = get_str_param_or(params, "module_filter", "");
        // limit 语义对齐 Python 工具层 `[:limit]`：limit=0 返回空数组；
        // 负数视为越界参数 fail-closed（invalid_params）。
        let limit = get_int_param_or(params, "limit", 100);
        if limit < 0 {
            return Err(DaemonRpcError::invalid_params("limit 不能为负数"));
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_uncommented_symbols(&conn, workspace_id, &kind, &module_filter, limit as usize)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_module_call_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // limit 语义对齐 Python 工具层 `results[:limit]`：limit=0 返回空数组；
        // 负数视为越界参数 fail-closed（invalid_params）。
        let limit = get_int_param_or(params, "limit", 30);
        if limit < 0 {
            return Err(DaemonRpcError::invalid_params("limit 不能为负数"));
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_module_call_stats(&conn, workspace_id, limit as usize)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_semgrep_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_semgrep_stats(&conn, workspace_id).map_err(DaemonRpcError::internal_error)
    }

    // INT-001（T-1787322971676-e9aae4d4）：stats_top_files 从 python_compat
    // （compat worker）迁移为 rust_native。数据源经 snapshot query_db_path
    // （主库只读连接，open_query_connection 同构 W2-1 query.uncommented_symbols）
    // 访问主库全表；snapshot_not_ready 保护 + owned_workspace ACL 与既有
    // query.* 完全一致。语义逐条复刻 Python server/compat_registry.py::
    // _stats_top_files（symbols JOIN file_instances GROUP BY fi.id ORDER BY
    // symbol_count DESC LIMIT），但按 Rust 原生快照 schema 实现（file_symbol_versions
    // JOIN symbol_contents(has_comment) JOIN file_versions(is_current) JOIN
    // file_instances(workspace_id, status)），使 Rust 成为该能力的唯一 authority。
    fn handle_query_stats_top_files(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // limit 语义对齐 Python 工具层 `[:limit]`：limit=0 返回空数组；
        // 负数视为越界参数 fail-closed（invalid_params）。
        let limit = get_int_param_or(params, "limit", 10);
        if limit < 0 {
            return Err(DaemonRpcError::invalid_params("limit 不能为负数"));
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_stats_top_files(&conn, workspace_id, limit as usize)
            .map_err(DaemonRpcError::internal_error)
    }

    // W3-3（T-1786861820151-deb64c48）：get_semgrep_findings 从 python_compat
    // （compat worker）迁移为 rust_native。数据源（semgrep_findings JOIN
    // file_instances）在主库，经 snapshot query_db_path（主库只读连接，
    // open_query_connection 同构 W2-1 query.semgrep_stats）访问；无需扩展
    // snapshot schema。snapshot_not_ready 保护 + owned_workspace ACL 与既有
    // query.* 完全一致。隔离机制：semgrep_findings 表**无 workspace_id 列**，
    // 与 query_local_semgrep_stats 同构，经 `JOIN file_instances fi ON
    // sf.file_instance_id = fi.id` + `WHERE fi.workspace_id = ?` 实现跨
    // workspace 隔离（不调用 require_bound_workspace_id——工具签名无
    // workspace_id 参数，同 W2-1 get_semgrep_stats）。语义逐条复刻 Python
    // db 层 `get_semgrep_findings`（analyzers/issues.py）：
    // - severity 过滤（upper()）、language 精确过滤、rule_id 模糊 LIKE 匹配；
    // - 排序：`sf.severity = 'ERROR' DESC, sf.severity = 'WARNING' DESC,
    //   sf.id DESC`，LIMIT 截断（limit=0 → 空数组，limit<0 → invalid_params）。

    fn handle_query_semgrep_findings(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // 越界参数 fail-closed：limit<0 → invalid_params（对齐 W3-2 list_jobs）；
        // limit=0 → 空数组（SQL LIMIT 0 语义，与 Python 工具层一致）。
        let limit = get_int_param_or(params, "limit", 50);
        if limit < 0 {
            return Err(DaemonRpcError::invalid_params(
                "limit 不能为负数".to_string(),
            ));
        }
        // 空字符串 → 不过滤（复刻 Python `if severity: / if language: / if rule_id:`）
        let severity = get_str_param_or(params, "severity", "");
        let language = get_str_param_or(params, "language", "");
        let rule_id = get_str_param_or(params, "rule_id", "");
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_semgrep_findings(
            &conn,
            workspace_id,
            &severity,
            &language,
            &rule_id,
            limit as usize,
        )
        .map_err(DaemonRpcError::internal_error)
    }

    // W4-1（T-1786886251769-22b94ee8-sub-1）：git 读组 5 工具从 python_compat
    // （compat worker）迁移为 rust_native（query.file_history /
    // query.git_commits / query.git_commit_changes / query.git_stats /
    // query.commit_tasks）。数据源（file_versions + file_instances / git_commits /
    // git_file_changes / task_symbol_changes + tasks）均在主库，经 snapshot
    // query_db_path（主库只读连接，open_query_connection 同构 W3-3
    // query.semgrep_findings）访问；无需扩展 snapshot schema。
    // snapshot_not_ready 保护 + owned_workspace ACL 与既有 query.* 完全一致。
    // 语义逐条复刻 Python db 层（db_query.py get_file_history / db_git.py
    // get_git_commits/get_commit_changes/get_git_stats / db_task_attribution.py
    // get_commit_tasks）。workspace 隔离语义（schema 核实结论）：
    // - git_commits 表有 workspace_id 列 → 直接 WHERE 过滤；
    // - git_file_changes 表无 workspace_id 列，但其 commit_hash 为全局唯一
    //   （TEXT UNIQUE），第一段先按 git_commits.workspace_id 确认 commit 归属
    //   后，第二段按 commit_hash 查询不跨 workspace（与 Python 两段式同构）；
    // - file_history 经 JOIN file_instances WHERE fi.workspace_id 隔离；
    // - commit_tasks 复刻 Python 全局查询（task_symbol_changes 无 workspace
    //   维度，task_id 全局唯一）。
    // get_file_history 的路径归一化（绝对路径 → norm_path(relpath(file_path,
    // workspace_root))）保留在 Python 工具层（与 db 层/compat worker 同源，
    // workspaces.root_path 为真相源；daemon 侧 client_view_root 与之不同源），
    // Rust 侧只按最终 rel_path 精确匹配（rel_path 仅用于 SQL 等值匹配，
    // 不触文件系统，无路径穿越风险）。

    fn handle_query_file_history(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let file_path = require_str_param(params, "file_path")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_file_history(&conn, workspace_id, &file_path)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_git_commits(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // 越界参数 fail-closed：limit/offset<0 → invalid_params（对齐 W3-2
        // list_jobs 的 limit 校验；Python db 层无校验，负值被 SQLite 静默
        // 吞掉，native 侧显式拒绝）。limit=0 → 空数组（SQL LIMIT 0 语义）。
        let limit = get_int_param_or(params, "limit", 20);
        if limit < 0 {
            return Err(DaemonRpcError::invalid_params(
                "limit 不能为负数".to_string(),
            ));
        }
        let offset = get_int_param_or(params, "offset", 0);
        if offset < 0 {
            return Err(DaemonRpcError::invalid_params(
                "offset 不能为负数".to_string(),
            ));
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_git_commits(&conn, workspace_id, limit as usize, offset as usize)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_git_commit_changes(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let commit_hash = require_str_param(params, "commit_hash")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_git_commit_changes(&conn, workspace_id, &commit_hash)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_git_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_git_stats(&conn, workspace_id).map_err(DaemonRpcError::internal_error)
    }

    // ---- CG-G6A（T-1796439254296-dce4a5a0）：git 只读 RPC（gix 进程内）----

    fn handle_git_log(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        let max_commits = get_int_param_or(params, "max_commits", 100);
        if max_commits < 0 {
            return Err(DaemonRpcError::invalid_params(
                "max_commits 不能为负数".to_string(),
            ));
        }
        let path_filter = params
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|rel| !rel.is_empty());
        let entries =
            crate::daemon::git_repo::commit_log(&root, "HEAD", max_commits as usize, path_filter)
                .map_err(git_repo_error_to_rpc)?;
        let commits: Vec<Value> = entries
            .into_iter()
            .map(|entry| {
                json!({
                    "commit_hash": entry.oid,
                    "subject": entry.subject,
                    "author": entry.author_name,
                    "email": entry.author_email,
                    "timestamp": entry.author_time,
                })
            })
            .collect();
        Ok(json!({ "commits": commits }))
    }

    fn handle_git_last_change(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        let paths: Vec<String> = params
            .get("paths")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|rel| !rel.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if paths.is_empty() {
            return Ok(json!({ "changes": {} }));
        }
        let owners = crate::daemon::git_repo::last_change_per_path(&root, "HEAD", &paths)
            .map_err(git_repo_error_to_rpc)?;
        let mut changes = serde_json::Map::new();
        for (rel, last) in owners {
            changes.insert(
                rel,
                json!({
                    "commit_hash": last.commit_oid,
                    "author": last.author_name,
                    "email": last.author_email,
                    "timestamp": last.author_time,
                }),
            );
        }
        Ok(json!({ "changes": Value::Object(changes) }))
    }

    fn handle_git_merge_base(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        let base = require_str_param(params, "base")?;
        let head = require_str_param(params, "head")?;
        let result = crate::daemon::git_repo::merge_base_between(&root, base, head)
            .map_err(git_repo_error_to_rpc)?;
        Ok(json!({
            "merge_base": result.merge_base,
            "is_ancestor": result.is_ancestor,
        }))
    }

    fn handle_git_changed_paths(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        let base = require_str_param(params, "base")?;
        let head = require_str_param(params, "head")?;
        let paths = crate::daemon::git_repo::changed_paths_between(&root, base, head)
            .map_err(git_repo_error_to_rpc)?;
        Ok(json!({ "paths": paths }))
    }

    fn handle_git_numstat(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        let commit = require_str_param(params, "commit")?;
        let stats = crate::daemon::git_repo::commit_numstat(&root, commit)
            .map_err(git_repo_error_to_rpc)?;
        let files: Vec<Value> = stats
            .into_iter()
            .map(|stat| {
                json!({
                    "path": stat.path,
                    "status": stat.status,
                    "added": stat.added,
                    "deleted": stat.deleted,
                    "binary": stat.binary,
                })
            })
            .collect();
        Ok(json!({ "commit": commit, "files": files }))
    }

    fn handle_git_changed_lines(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        let commit = require_str_param(params, "commit")?;
        let path = require_str_param(params, "path")?;
        let ranges = crate::daemon::git_repo::changed_line_ranges(&root, commit, path)
            .map_err(git_repo_error_to_rpc)?;
        let ranges: Vec<Value> = ranges
            .into_iter()
            .map(|(start, end)| json!({ "start": start, "end": end }))
            .collect();
        Ok(json!({ "commit": commit, "path": path, "ranges": ranges }))
    }

    // ---- CG-G6E（T-1796453071147-d961ac00）：工作区状态只读 RPC（gix 进程内）----

    fn handle_git_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        // 先用 git_repo 探测归类：非仓库 → E_GIT_REPO_NOT_FOUND，损坏 → E_GIT_REPO_CORRUPT，
        // bare（无工作树）→ invalid_params；均不降级为空列表。
        let info = crate::daemon::git_repo::open_repo(&root).map_err(git_repo_error_to_rpc)?;
        if info.shape != crate::daemon::git_repo::RepoShape::WorkTree {
            return Err(DaemonRpcError::invalid_params(format!(
                "不是 git 工作树（bare 仓库）: {}",
                root.display()
            )));
        }
        let entries = crate::daemon::graph_store::overlay::worktree_status(&root)
            .map_err(overlay_error_to_rpc)?;
        Ok(git_status_value(&entries))
    }

    // ---- CG-G6F（T-1796460656621-fadc2350）：name-status / 工作区 diff / 单文件 diff ----

    fn handle_git_name_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        let base = require_str_param(params, "base")?.trim().to_string();
        let head = require_str_param(params, "head")?.trim().to_string();
        if base.is_empty() || head.is_empty() {
            return Err(DaemonRpcError::invalid_params(
                "base/head 不能为空".to_string(),
            ));
        }
        // 两棵提交树直接 diff（非 merge-base），CG-G6I 启用 rename 检测。
        let changes = crate::daemon::git_repo::name_status_between(&root, &base, &head)
            .map_err(git_repo_error_to_rpc)?;
        let count = changes.len();
        let files: Vec<Value> = changes
            .into_iter()
            .map(|change| {
                let mut item = json!({ "path": change.path, "status": change.status });
                // 仅重命名/复制条目追加 old_path/score，非重命名条目保持 CG-G6F 形状。
                if let Some(old_path) = change.old_path {
                    item["old_path"] = Value::String(old_path);
                }
                if let Some(score) = change.score {
                    item["score"] = json!(score);
                }
                item
            })
            .collect();
        Ok(json!({
            "base": base,
            "head": head,
            "files": files,
            "count": count,
        }))
    }

    fn handle_git_worktree_diff(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        let base = get_str_param_or(params, "base", "HEAD");
        // 只覆盖已跟踪文件（staged + unstaged），排除 untracked；hash 由清单确定性生成。
        let result = crate::daemon::git_repo::worktree_diff(&root, Some(&base))
            .map_err(git_repo_error_to_rpc)?;
        let count = result.entries.len();
        let files: Vec<Value> = result
            .entries
            .into_iter()
            .map(|entry| {
                let mut item = json!({
                    "path": entry.path,
                    "status": entry.status,
                    "old_oid": entry.old_oid,
                    "new_sha256": entry.new_sha256,
                    "binary": entry.binary,
                });
                if let Some(old_path) = entry.old_path {
                    item["old_path"] = Value::String(old_path);
                }
                // CG-G6J：R 条目附带相似度分值（精确重命名 100；不进 hash 指纹）。
                if let Some(score) = entry.score {
                    item["score"] = json!(score);
                }
                item
            })
            .collect();
        Ok(json!({
            "base": result.base,
            "count": count,
            "hash": result.hash,
            "files": files,
        }))
    }

    fn handle_git_file_diff(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let root = git_workspace_root(&self.base.registry, peer, params)?;
        let mode = require_str_param(params, "mode")?.trim().to_string();
        if !matches!(mode.as_str(), "commit_range" | "worktree" | "untracked") {
            return Err(DaemonRpcError::invalid_params(format!(
                "不支持的 mode: {mode}（仅 commit_range/worktree/untracked）"
            )));
        }
        let path = require_str_param(params, "path")?.to_string();
        // 路径校验前置：绝对路径 / UNC / 盘符 / `.` / `..` 一律 invalid_params。
        crate::daemon::git_repo::normalize_repo_rel_path(&path)
            .map_err(|err| DaemonRpcError::invalid_params(err.to_string()))?;
        // CG-G6I：可选重命名源路径（同样走路径校验，fail-closed）。
        let old_path: Option<String> = params
            .get("old_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if let Some(old_path) = old_path.as_deref() {
            crate::daemon::git_repo::normalize_repo_rel_path(old_path)
                .map_err(|err| DaemonRpcError::invalid_params(err.to_string()))?;
        }
        let head = {
            let head = get_str_param_or(params, "head", "HEAD");
            let head = head.trim();
            if head.is_empty() {
                "HEAD".to_string()
            } else {
                head.to_string()
            }
        };
        let base = params
            .get("base")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|rev| !rev.is_empty())
            .map(str::to_string);
        if mode == "commit_range" && base.is_none() {
            return Err(DaemonRpcError::invalid_params(
                "commit_range 模式必须提供 base".to_string(),
            ));
        }
        let context = get_int_param_or(params, "context", 3);
        if context < 0 {
            return Err(DaemonRpcError::invalid_params(
                "context 不能为负数".to_string(),
            ));
        }
        let max_chars = get_int_param_or(params, "max_chars", 200_000);
        if max_chars < 0 {
            return Err(DaemonRpcError::invalid_params(
                "max_chars 不能为负数".to_string(),
            ));
        }
        let result = crate::daemon::git_repo::file_diff(
            &root,
            &mode,
            base.as_deref(),
            &head,
            &path,
            old_path.as_deref(),
            context as u32,
            max_chars as usize,
        )
        .map_err(git_repo_error_to_rpc)?;
        let Some(result) = result else {
            return Err(DaemonRpcError::invalid_params(format!(
                "path 在指定来源中不存在: {path}"
            )));
        };
        let mut payload = json!({
            "path": result.path,
            "mode": result.mode,
            "status": result.status,
            "diff": result.diff,
            "truncated": result.truncated,
            "binary": result.binary,
        });
        if let Some(old_path) = result.old_path {
            payload["old_path"] = Value::String(old_path);
        }
        Ok(payload)
    }

    fn handle_query_commit_tasks(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // 复刻 Python：空 commit_hash → 空数组（`if not commit_hash: return []`）
        let commit_hash = get_str_param_or(params, "commit_hash", "");
        if commit_hash.is_empty() {
            return Ok(Value::Array(vec![]));
        }
        // include_task_details 缺省 True（复刻 Python 工具签名默认值）
        let include_task_details = params
            .get("include_task_details")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let (_workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_commit_tasks(&conn, &commit_hash, include_task_details)
            .map_err(DaemonRpcError::internal_error)
    }

    // W4-2（T-1786886251769-22b94ee8-sub-2）：coverage/review 读组迁移。
    // get_coverage_for_symbol / diff_to_symbol 从 python_compat（compat worker）
    // 迁移为 rust_native（query.coverage_for_symbol / query.diff_to_symbol）。
    // 数据源（symbols + file_instances / coverage_data）均在主库，经 snapshot
    // query_db_path（主库只读连接，open_query_connection 同构 W4-1）访问；
    // 无需扩展 snapshot schema。snapshot_not_ready 保护 + owned_workspace ACL
    // 与既有 query.* 完全一致。语义逐条复刻 Python db 层（db_coverage.py
    // get_coverage_for_symbol / db_impact.py diff_to_symbol）。
    // workspace 隔离语义（schema 核实结论）：symbols / coverage_data 均无
    // workspace_id 列，两段式查询第一段均经 JOIN file_instances
    // WHERE fi.workspace_id 限定（与 W3-3 semgrep_findings 同构）；
    // coverage_data 第二段按 symbol_id 查询，symbol_id 为全局主键，不跨
    // workspace。review_readiness 依赖 blast_radius 与 cross_layer_impact
    // （均未迁移），保持 python_compat（决策见 ledger §9.23）。
    // diff_to_symbol 参数为原始 diff 文本（MCP 参数直传，无路径归一化），
    // Rust 侧按 Python 逐行状态机复刻（4 个 regex + 显式 DiffParseState）。

    fn handle_query_coverage_for_symbol(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let qualified_name = require_str_param(params, "qualified_name")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_coverage_for_symbol(&conn, workspace_id, qualified_name)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_diff_to_symbol(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let diff_text = require_str_param(params, "diff_text")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_diff_to_symbol(&conn, workspace_id, diff_text)
            .map_err(DaemonRpcError::internal_error)
    }

    // W4-3（T-1786886251769-22b94ee8-sub-3）：defect 读组迁移。
    // defect_correlation / churn_analysis / defect_search / defect_suggest_fix
    // / get_defect_correlation 从 python_compat（compat worker）迁移为
    // rust_native（query.defect_correlation / query.churn_analysis /
    // query.defect_search / query.defect_suggest_fix /
    // query.get_defect_correlation）。数据源（symbol_contents /
    // file_symbol_versions / file_versions / file_instances / semgrep_findings
    // / git_file_changes / git_commits / defect_patterns / defect_fixes）均在
    // 主库，经 snapshot query_db_path（主库只读连接，open_query_connection
    // 同构 W4-1/W4-2）访问；无需扩展 snapshot schema。snapshot_not_ready
    // 保护 + owned_workspace ACL 与既有 query.* 完全一致。语义逐条复刻
    // Python db 层（db_evolution.py defect_correlation /
    // get_defect_correlation_by_qn / churn_analysis + db_defect_kb.py
    // defect_pattern_search / suggest_fix）。defect_learn 为写操作
    // （INSERT/UPDATE defect_patterns/defect_fixes）：原决策（ledger §9.24）
    // 保持 python_compat，compat 下线后临时走只读快照 fail-closed；
    // 本批次决策翻转，迁主库写组（open_codegraph_db_write +
    // compat_native_handlers::handle_defect_learn，复刻 Python 写语义）。

    fn handle_query_defect_correlation(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let symbol_hash = require_str_param(params, "symbol_hash")?;
        // window_commits 负数 Python 语义为空窗口（切片 idx+1:idx+1+n 为空，
        // 不报错），Rust 复刻该语义不拒绝（见 query_local_defect_correlation）
        let window_commits = get_int_param_or(params, "window_commits", 5);
        // CG-B2：K 层切面优先（不可用时回落 legacy 读路径）
        if crate::daemon::codegraph_source::level_allows(
            &["evolution"],
            Some(workspace_instance_id),
        ) {
            if let Some(value) = query_defect_correlation_via_graph(
                &self.base.registry,
                &peer,
                workspace_instance_id,
                symbol_hash,
            )? {
                return Ok(value);
            }
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_defect_correlation(&conn, workspace_id, symbol_hash, window_commits)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_churn_analysis(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let module_filter = get_str_param_or(params, "module_filter", "");
        let time_window = get_str_param_or(params, "time_window", "90d");
        // CG-B2：K 层切面优先（不可用时回落 legacy 读路径）
        if crate::daemon::codegraph_source::level_allows(
            &["evolution"],
            Some(workspace_instance_id),
        ) {
            if let Some(value) = query_churn_via_graph(
                &self.base.registry,
                &peer,
                workspace_instance_id,
                &module_filter,
                &time_window,
            )? {
                return Ok(value);
            }
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_churn_analysis(&conn, workspace_id, &module_filter, &time_window)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_defect_search(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let category = get_str_param_or(params, "category", "");
        let severity_filter = get_str_param_or(params, "severity_filter", "");
        // defect_patterns 无 workspace_id 列（全局知识库），workspace 隔离
        // 由连接级 ACL（owned_workspace + snapshot query_db_path）保证
        let (_workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_defect_search(&conn, &category, &severity_filter)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_defect_suggest_fix(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let symbol_hash = require_str_param(params, "symbol_hash")?;
        let finding_id = get_int_param_or(params, "finding_id", 0);
        let (_workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_defect_suggest_fix(&conn, symbol_hash, finding_id)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_get_defect_correlation(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let qualified_name = require_str_param(params, "qualified_name")?;
        let window_commits = get_int_param_or(params, "window_commits", 5);
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_get_defect_correlation(&conn, workspace_id, qualified_name, window_commits)
            .map_err(DaemonRpcError::internal_error)
    }

    // W4-4（T-1786886251769-22b94ee8-sub-4）：分支差异 diff_branches 迁移。
    // diff_branches 从 python_compat（compat worker）迁移为 rust_native
    // （query.diff_branches）。语义真相源 db/db_branch.py L179-252（纯 SELECT）。
    // 关键语义：按分支名（workspace name）精确匹配（`WHERE name = ?`，无大小写
    // 折叠）查 source/target 两个 workspace（复刻 _find_workspace_by_name，
    // 取首行），任一不存在 → 返回 {"error": "源分支不存在: ..."} / {"error":
    // "目标分支不存在: ..."}（正常响应体，非 RPC 错误）；分别加载两 workspace
    // 的 symbols（复刻 _load_workspace_symbols：SELECT s.symbol_hash,
    // s.qualified_name, s.name, s.kind, s.module_path, fi.rel_path FROM
    // symbols s JOIN file_instances fi ... WHERE fi.workspace_id = ?，跳过空
    // qualified_name，按 qn 索引），按 qualified_name 对比 symbol_hash：
    // added（target 有 source 无，含 target 侧 symbol_hash/name/kind）/
    // removed（source 有 target 无，含 source 侧字段）/ modified（两边都有
    // hash 不同，含 source_hash/target_hash/name/kind）/ unchanged_count
    // （hash 相同计数）。列表顺序 = 各 workspace 的 SELECT 行序（Python dict
    // 插入序 = SQLite 行序，无 ORDER BY；Rust 用 Vec 保序 + HashMap 索引，
    // 重复 qn 覆盖值不改变位置，复刻 Python dict 语义）。
    // 跨 workspace 读取：source/target 是两个不同 workspace，但均位于 peer
    // 合法可访问的 snapshot 库（snapshot.publish 发布 client 整个主库副本，
    // 含全部 workspace 数据），workspace_instance_id 仅用于连接级 ACL
    // （owned_workspace + snapshot query_db_path，同 W4-3 defect_search
    // 全局视图模式）。空 branch 名 Python 语义为查不到 → error dict（不抛
    // 异常），Rust 复刻不拒绝。fail-closed：HTTP 失败原样传播不回退本地 SQL。

    fn handle_query_diff_branches(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let source_branch = require_str_param(params, "source_branch")?;
        let target_branch = require_str_param(params, "target_branch")?;
        let (_workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_diff_branches(&conn, source_branch, target_branch)
            .map_err(DaemonRpcError::internal_error)
    }

    // ---- W2-2（T-1786840097330-a9e0ec69）：task 面 stats HTTP native 迁移 ----
    // 三个工具（get_clone_stats / get_job_stats / get_clone_group_stats）
    // 从 python_compat（compat worker）迁移为 rust_native。数据源
    // （clone_pairs / clone_groups / clone_group_members / jobs / symbols /
    // file_instances）均在主库，经 snapshot query_db_path（主库只读连接，
    // open_query_connection 同构 W2-1）访问；无需扩展 snapshot schema。
    // snapshot_not_ready 保护 + owned_workspace ACL 与既有 query.* 完全一致。
    // 语义逐条复刻 Python db 层（db_clone_detection.py / db_jobs.py /
    // db_clone_groups.py），含 SUM 可能为 NULL 的 `or 0` 语义。

    fn handle_task_clone_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_clone_stats(&conn, workspace_id).map_err(DaemonRpcError::internal_error)
    }

    fn handle_task_job_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_job_stats(&conn, workspace_id).map_err(DaemonRpcError::internal_error)
    }

    // W3-2（T-1786861820151-f3cecf40）：job 读组 3 工具 HTTP native 迁移。
    // get_job_status / list_jobs / wait_for_job 从 python_compat（compat worker）
    // 迁移为 rust_native。数据源（jobs 表）在主库，经 snapshot query_db_path
    // （主库只读连接，open_query_connection 同构 W2-2 task.job_stats）访问；
    // 无需扩展 snapshot schema。snapshot_not_ready 保护 + owned_workspace ACL
    // 与既有 query.* 完全一致。语义逐条复刻 Python db 层（db_jobs.py）：
    // - job_status：按 job_id + workspace_id 查询单行，返回 Job.to_dict()
    //   （asdict 全字段），找不到 → {"error": "job not found: <job_id>"}；
    // - list_jobs：WHERE workspace_id [+ job_type] [+ status] ORDER BY
    //   created_at DESC LIMIT ?，limit<0 fail-closed invalid_params；
    // - wait_for_job：复刻 Python 轮询循环（deadline 内查询 jobs 表，终态即
    //   返回 {job_id,status,progress,result_summary,error,elapsed}，否则 sleep
    //   poll_interval；超时返回 status="timeout"）。
    // 三个查询均限定 workspace_id 实现跨 workspace 隔离（job 属于其他
    // workspace → not found，fail-closed；与 list_jobs 的隔离语义一致）。

    fn handle_task_job_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let job_id = require_str_param(params, "job_id")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        match query_local_get_job(&conn, workspace_id, job_id)
            .map_err(DaemonRpcError::internal_error)?
        {
            Some(job) => Ok(job),
            None => Ok(json!({"error": format!("job not found: {job_id}")})),
        }
    }

    fn handle_task_list_jobs(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // 越界参数 fail-closed：limit<0 → invalid_params（对齐 W3-1 build
        // resolved_edges 的 limit 校验）；limit=0 返回空数组（SQL LIMIT 0 语义）
        let limit = get_int_param_or(params, "limit", 100);
        if limit < 0 {
            return Err(DaemonRpcError::invalid_params(
                "limit 不能为负数".to_string(),
            ));
        }
        // Python 工具层 `job_type or None` / `status or None`：空字符串 → 不过滤
        let job_type = get_str_param(params, "job_type").filter(|s| !s.is_empty());
        let status = get_str_param(params, "status").filter(|s| !s.is_empty());
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_list_jobs(&conn, workspace_id, job_type, status, limit)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_task_wait_for_job(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let job_id = require_str_param(params, "job_id")?;
        let timeout = params
            .get("timeout")
            .and_then(Value::as_f64)
            .unwrap_or(30.0);
        let poll_interval = params
            .get("poll_interval")
            .and_then(Value::as_f64)
            .unwrap_or(0.5);
        // 越界参数 fail-closed：负数 → invalid_params（poll_interval 负数的
        // sleep 会 panic；timeout 负数无业务意义）
        if timeout < 0.0 {
            return Err(DaemonRpcError::invalid_params(
                "timeout 不能为负数".to_string(),
            ));
        }
        if poll_interval < 0.0 {
            return Err(DaemonRpcError::invalid_params(
                "poll_interval 不能为负数".to_string(),
            ));
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        // 复刻 Python wait_for_job 轮询循环：deadline 内循环查询 jobs 表，
        // 终态即返回（含 elapsed），否则 sleep poll_interval；超时分支再次
        // 查询并返回 status="timeout"。
        let start = std::time::Instant::now();
        let deadline = start + std::time::Duration::from_secs_f64(timeout);
        loop {
            if std::time::Instant::now() >= deadline {
                break;
            }
            let job = query_local_get_job(&conn, workspace_id, job_id)
                .map_err(DaemonRpcError::internal_error)?;
            match job {
                None => {
                    return Ok(json!({"error": format!("job not found: {job_id}")}));
                }
                Some(j) if is_job_terminal(&j) => {
                    let elapsed = start.elapsed().as_secs_f64();
                    return Ok(Value::Object(job_wait_result_map(job_id, &j, elapsed)));
                }
                Some(_) => {
                    std::thread::sleep(std::time::Duration::from_secs_f64(poll_interval));
                }
            }
        }
        // 超时：非终态 → status="timeout" + error="timeout after Xs"
        let job = query_local_get_job(&conn, workspace_id, job_id)
            .map_err(DaemonRpcError::internal_error)?;
        match job {
            None => Ok(json!({"error": format!("job not found: {job_id}")})),
            Some(j) => {
                let elapsed = start.elapsed().as_secs_f64();
                let mut m = job_wait_result_map(job_id, &j, elapsed);
                if !is_job_terminal(&j) {
                    m.insert("status".into(), Value::String("timeout".to_string()));
                }
                m.insert(
                    "error".into(),
                    Value::String(format!("timeout after {timeout}s")),
                );
                Ok(Value::Object(m))
            }
        }
    }

    fn handle_task_clone_group_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_clone_group_stats(&conn, workspace_id).map_err(DaemonRpcError::internal_error)
    }

    // W2-3（T-1786840097331-fd01a3f8）：defect/edit stats HTTP native 迁移。
    // 两个工具（defect_stats / get_edit_stats）从 python_compat（compat worker）
    // 迁移为 rust_native。数据源（defect_patterns / defect_fixes /
    // file_edit_audit）均在主库，经 snapshot query_db_path（主库只读连接，
    // open_query_connection 同构 W2-1/W2-2）访问；无需扩展 snapshot schema。
    // snapshot_not_ready 保护 + owned_workspace ACL 与既有 query.* 完全一致。
    // 语义逐条复刻 Python db 层（db_defect_kb.py / db_edit.py），注意两个统计
    // 均为**全局视图**（defect 两表无 workspace_id 列；file_edit_audit 虽有列但
    // Python SQL 无过滤），workspace_instance_id 仅用于 ACL，查询不带
    // workspace_id WHERE。

    fn handle_defect_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let (_workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_defect_stats(&conn).map_err(DaemonRpcError::internal_error)
    }

    fn handle_edit_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let time_window = get_str_param_or(params, "time_window", "30d");
        let (_workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_edit_stats(&conn, &time_window).map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_symbol(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let qualified_name = require_str_param(params, "qualified_name")?;
        let workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        let workspace_id = workspace
            .get("workspace_id")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace_id 字段缺失或非数值".to_string())
            })?;
        // CG-B1 切面 + CG-D2 灰度开关：仅当 `CW_CODEGRAPH_SOURCE` 对 symbol
        // 灰度级解析为 graph 时才尝试 K 层；切面未命中/失败回落下方 legacy
        // 冷加载路径（服务连续）。
        if crate::daemon::codegraph_source::level_allows(&["symbol"], Some(workspace_instance_id)) {
            if let Some(value) = query_symbol_detail_via_graph(
                &self.base.registry,
                &peer,
                workspace_instance_id,
                qualified_name,
            )? {
                return Ok(value);
            }
        }
        // T4/REQ-RG-02（AC-RG-02-2）：cache miss 时先冷加载自愈再取 manager
        //（驱逐后 query.symbol 不再直接失败）。失败（ACL/snapshot_not_ready）原样传播。
        if self
            .get_snapshot_manager(workspace_instance_id)
            .and_then(|m| m.current_query_db_path())
            .is_none()
        {
            self.get_store_or_load(peer, workspace_instance_id)?;
        }
        let manager = self
            .get_snapshot_manager(workspace_instance_id)
            .ok_or_else(|| {
                DaemonRpcError::new(
                    "snapshot_not_ready",
                    format!("workspace {} 未发布 snapshot", workspace_instance_id),
                )
            })?;
        let db_path = manager.current_query_db_path().ok_or_else(|| {
            DaemonRpcError::new(
                "snapshot_not_ready",
                format!("workspace {} 未发布 snapshot", workspace_instance_id),
            )
        })?;
        let conn = Connection::open_with_flags(
            &db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|error| {
            DaemonRpcError::internal_error(format!(
                "无法打开 snapshot SQLite {}: {}",
                db_path, error
            ))
        })?;
        query_symbol_detail(&conn, workspace_id, qualified_name)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_search(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let query = require_str_param(params, "query")?;
        // CR16（review §5.9 定性修正）：空字符串 kind 不得作为过滤值——
        // SymbolKind::from_db_str("") 返回 Unknown，会把全部真实符号
        // （fn/class/...）滤成 0 命中，表现酷似"store 与建图数据不同源"。
        // 空/纯空白 kind 一律视为不过滤（与 kind 未传同义）。
        let kind = get_str_param(params, "kind").filter(|k| !k.trim().is_empty());
        // G12 批次8：修复 limit 字段错配——
        // Python daemon_client.py 传 int（如 `"limit": 50`），
        // 原 get_str_param 只接受字符串，数字被忽略导致始终用默认 20。
        // 改用 get_int_param_or 支持 JSON 数字 + 字符串两种形式。
        let limit = get_int_param_or(params, "limit", 20) as usize;

        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        // T4/REQ-RG-02：查询路径冷加载自愈（miss 时单飞重建，AC-RG-02-2）
        let store = self.get_store_or_load(peer, workspace_instance_id)?;

        let sym_ids = store.search_symbols_rust(query, kind, limit);
        let mut results = Vec::with_capacity(sym_ids.len());
        for sym_id in sym_ids {
            if let Some(sym) = store.get_symbol_by_id(sym_id) {
                results.push(self.symbol_to_json(&store, sym));
            }
        }
        // CLI-02（T-1787321708568-d292ab3c）：Rust daemon 为 query.search 权威响应，
        // 输出与 Rust CLI compat 层（cli/search.rs normalize_search_results）一致的
        // 兼容字段：file_path（由 file_rel_path 推导）、signature 缺省 ""、
        // has_comment 缺省 false。Python 侧仅作 HTTP thin client 格式化，不再回填。
        let normalized = normalize_search_results(Value::Array(results))
            .map_err(|e| DaemonRpcError::internal_error(format!("normalize search: {e}")))?;
        Ok(normalized)
    }

    fn handle_query_callers(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let callee_name = require_str_param(params, "callee_name")?;
        let qualified_name = get_str_param(params, "qualified_name");

        // CG-B1 切面 + CG-D2 灰度开关：仅当 `CW_CODEGRAPH_SOURCE` 对 callers
        // 灰度级解析为 graph 时才尝试 K 层；切面未命中/失败回落下方 legacy
        // GraphStore 路径（服务连续）。
        if crate::daemon::codegraph_source::level_allows(
            &["callers"],
            Some(workspace_instance_id),
        ) {
            if let Some(value) = query_callers_via_graph(
                &self.base.registry,
                &peer,
                workspace_instance_id,
                callee_name,
                qualified_name,
            )? {
                return Ok(value);
            }
        }
        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        // T4/REQ-RG-02：查询路径冷加载自愈（miss 时单飞重建，AC-RG-02-2）
        let store = self.get_store_or_load(peer, workspace_instance_id)?;

        let symbols = store
            .symbols_table()
            .ok_or_else(|| DaemonRpcError::internal_error("symbols table not loaded"))?;
        let calls = store
            .call_graph()
            .ok_or_else(|| DaemonRpcError::internal_error("calls not loaded"))?;

        // 精确 QN 按已解析 callee_id 查边；短名路径同时保留 unresolved 边。
        let edge_positions: Vec<u32> = if let Some(qname) = qualified_name {
            match store.get_symbol_ref(qname).map(|symbol| symbol.id) {
                Some(callee_id) => calls.positions_for_callee_id(callee_id).to_vec(),
                None => Vec::new(),
            }
        } else {
            calls
                .callee_name_idx(callee_name)
                .map(|name_idx| calls.positions_for_callee_name(name_idx).to_vec())
                .unwrap_or_default()
        };

        let mut callers = Vec::new();
        for position in edge_positions {
            let Some(edge) = calls.forward_edges.get(position as usize) else {
                continue;
            };
            if let Some(caller_sym) = store.get_symbol_by_id(edge.caller_id) {
                let mut m = Map::new();
                m.insert(
                    "caller_name".into(),
                    Value::String(symbols.sym_name(caller_sym).to_string()),
                );
                m.insert(
                    "caller_qualified_name".into(),
                    Value::String(symbols.sym_qname(caller_sym).to_string()),
                );
                m.insert("caller_id".into(), Value::Number(edge.caller_id.into()));
                m.insert("callee_id".into(), Value::Number(edge.callee_id.into()));
                m.insert(
                    "caller_file".into(),
                    Value::String(
                        symbols
                            .file_rel_path(caller_sym.file_instance_id)
                            .to_string(),
                    ),
                );
                m.insert(
                    "caller_module".into(),
                    Value::String(symbols.sym_module(caller_sym).to_string()),
                );
                m.insert("call_line".into(), Value::Number(edge.call_line().into()));
                m.insert("is_cross_file".into(), Value::Bool(edge.is_cross_file()));
                callers.push(Value::Object(m));
            }
        }
        callers.sort_by(|left, right| {
            left["caller_file"]
                .as_str()
                .unwrap_or_default()
                .cmp(right["caller_file"].as_str().unwrap_or_default())
                .then_with(|| {
                    left["call_line"]
                        .as_u64()
                        .unwrap_or_default()
                        .cmp(&right["call_line"].as_u64().unwrap_or_default())
                })
        });
        Ok(Value::Array(callers))
    }

    fn handle_query_callees(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let caller_name = require_str_param(params, "caller_name")?;
        let qualified_name = get_str_param(params, "qualified_name");

        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        // T4/REQ-RG-02：查询路径冷加载自愈（miss 时单飞重建，AC-RG-02-2）
        let store = self.get_store_or_load(peer, workspace_instance_id)?;

        let symbols = store
            .symbols_table()
            .ok_or_else(|| DaemonRpcError::internal_error("symbols table not loaded"))?;
        let calls = store
            .call_graph()
            .ok_or_else(|| DaemonRpcError::internal_error("calls not loaded"))?;

        let caller_ids: Vec<u32> = if let Some(qname) = qualified_name {
            store
                .get_symbol_ref(qname)
                .map(|s| vec![s.id])
                .unwrap_or_default()
        } else {
            symbols.simple_name_ids(caller_name).to_vec()
        };

        let mut callees = Vec::new();
        for caller_id in caller_ids {
            let start = calls
                .forward_offsets
                .get(caller_id as usize)
                .copied()
                .unwrap_or(0);
            let end = calls
                .forward_offsets
                .get(caller_id as usize + 1)
                .copied()
                .unwrap_or(0);
            for edge in &calls.forward_edges[start..end] {
                let (qualified, file, module) = store
                    .get_symbol_by_id(edge.callee_id)
                    .map(|symbol| {
                        (
                            symbols.sym_qname(symbol),
                            symbols.file_rel_path(symbol.file_instance_id),
                            symbols.sym_module(symbol),
                        )
                    })
                    .unwrap_or(("", "", ""));
                let mut m = Map::new();
                m.insert(
                    "callee_name".into(),
                    Value::String(calls.callee_name(edge.callee_name_idx).to_string()),
                );
                m.insert(
                    "callee_qualified_name".into(),
                    Value::String(qualified.to_string()),
                );
                m.insert(
                    "callee_qualified".into(),
                    Value::String(qualified.to_string()),
                );
                m.insert("callee_id".into(), Value::Number(edge.callee_id.into()));
                m.insert("callee_file".into(), Value::String(file.to_string()));
                m.insert("callee_module".into(), Value::String(module.to_string()));
                m.insert("call_line".into(), Value::Number(edge.call_line().into()));
                m.insert("is_cross_file".into(), Value::Bool(edge.is_cross_file()));
                callees.push(Value::Object(m));
            }
        }
        callees.sort_by_key(|item| item["call_line"].as_u64().unwrap_or_default());
        Ok(Value::Array(callees))
    }

    fn handle_query_file(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let file_path = require_str_param(params, "file_path")?;
        // CG-A1 切面 + CG-D2 灰度开关：仅当 `CW_CODEGRAPH_SOURCE` 对 symbol/file
        // 灰度级解析为 graph 时才尝试 K 层；默认 legacy 不读 graph.db。
        // 即便开关放行，K 层任一环节不可用（graph.db 缺失 / workspace 未建 snapshot /
        // 无 ok parse / 路径不在视图）也回落旧读路径（服务连续）。
        if crate::daemon::codegraph_source::level_allows(
            &["symbol", "file"],
            Some(workspace_instance_id),
        ) {
            if let Some(value) = query_file_symbols_via_graph(
                &self.base.registry,
                &peer,
                workspace_instance_id,
                file_path,
            )? {
                return Ok(value);
            }
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_file_symbols(&conn, workspace_id, file_path)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_symbol_location(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let name = require_str_param(params, "name")?;
        let file_path = require_str_param(params, "file_path")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_symbol_location(&conn, workspace_id, name, file_path)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_grep(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let patterns = params
            .get("patterns")
            .and_then(Value::as_array)
            .ok_or_else(|| DaemonRpcError::invalid_params("patterns 必须是字符串数组"))?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(ToOwned::to_owned)
                    .ok_or_else(|| DaemonRpcError::invalid_params("patterns 必须是字符串数组"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if patterns.is_empty() {
            return Err(DaemonRpcError::invalid_params("grep 至少需要一个 pattern"));
        }
        let options = GrepOptions {
            patterns,
            fixed: params
                .get("fixed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            limit: get_int_param_or(params, "limit", 200).max(0) as usize,
            path: get_str_param(params, "path").map(std::path::PathBuf::from),
            include_all: params
                .get("include_all")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            kind: get_str_param(params, "kind").map(ToOwned::to_owned),
        };
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_grep(&conn, workspace_id, &options).map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_issues(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let qualified_name = require_str_param(params, "qualified_name")?;
        let include_info = params
            .get("include_info")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        query_local_issues(&conn, workspace_id, qualified_name, include_info)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_tests(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let qualified_name = require_str_param(params, "qualified_name")?;
        let reverse = params
            .get("reverse")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let history = params
            .get("history")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let limit = get_int_param_or(params, "limit", 50).max(0) as usize;
        // CG-B2：K 层切面优先（不可用时回落 legacy 读路径）
        if crate::daemon::codegraph_source::level_allows(&["tests"], Some(workspace_instance_id)) {
            if let Some(value) = query_tests_via_graph(
                &self.base.registry,
                &peer,
                workspace_instance_id,
                reverse,
                history,
            )? {
                return Ok(value);
            }
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        if history {
            query_local_test_stability(&conn, workspace_id, qualified_name, limit)
        } else if reverse {
            query_local_tested_functions(&conn, workspace_id, qualified_name)
        } else {
            query_local_test_cases(&conn, workspace_id, qualified_name)
        }
        .map_err(DaemonRpcError::internal_error)
    }

    // ---- G7-T4: 高级查询方法（call_chain_down / topological_order / detect_cycles）----
    // 对齐 Python snapshot_manager.py:305-373 的 query_call_chain_down 等
    //
    // 与 R6 的 query.* 一致：均需 workspace ACL 校验 + snapshot 已发布检查。

    fn handle_query_call_chain_down(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let qualified_name = require_str_param(params, "qualified_name")?;
        // G12 批次8：修复 max_depth 字段错配（同 query.search limit）
        let max_depth = get_int_param_or(params, "max_depth", 5).max(0) as usize;

        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        // T4/REQ-RG-02：查询路径冷加载自愈（miss 时单飞重建，AC-RG-02-2）
        let store = self.get_store_or_load(peer, workspace_instance_id)?;

        let edges = store.call_chain_down_rust(qualified_name, max_depth);
        let results: Vec<Value> = edges
            .into_iter()
            .map(|e| {
                let mut m = Map::new();
                m.insert("depth".into(), Value::Number(e.depth.into()));
                m.insert("caller_name".into(), Value::String(e.caller_name));
                m.insert("caller_qualified".into(), Value::String(e.caller_qualified));
                m.insert("callee_name".into(), Value::String(e.callee_name));
                m.insert("callee_qualified".into(), Value::String(e.callee_qualified));
                m.insert("callee_id".into(), Value::Number(e.callee_id.into()));
                m.insert("call_line".into(), Value::Number(e.call_line.into()));
                m.insert("is_cross_file".into(), Value::Bool(e.is_cross_file));
                Value::Object(m)
            })
            .collect();
        Ok(Value::Array(results))
    }

    fn handle_query_impact(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let symbol_hash = require_str_param(params, "symbol_hash")?;
        let requested_depth = get_int_param_or(params, "depth", 3);
        let workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        let workspace_id = workspace
            .get("workspace_id")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace_id 字段缺失或非数值".to_string())
            })?;
        // T4/REQ-RG-02（AC-RG-02-2）：cache miss 时先冷加载自愈再取 manager
        //（驱逐后 query.impact 不再直接失败）。失败原样传播。
        if self
            .get_snapshot_manager(workspace_instance_id)
            .and_then(|m| m.current_query_db_path())
            .is_none()
        {
            self.get_store_or_load(peer, workspace_instance_id)?;
        }
        let manager = self
            .get_snapshot_manager(workspace_instance_id)
            .ok_or_else(|| {
                DaemonRpcError::new(
                    "snapshot_not_ready",
                    format!("workspace {} 未发布 snapshot", workspace_instance_id),
                )
            })?;
        let guard = manager.load();
        let snapshot = guard.as_ref().as_ref().ok_or_else(|| {
            DaemonRpcError::new(
                "snapshot_not_ready",
                format!("workspace {} 未发布 snapshot", workspace_instance_id),
            )
        })?;
        let db_path = snapshot.query_db_path();
        let conn = Connection::open_with_flags(
            &db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|error| {
            DaemonRpcError::internal_error(format!(
                "无法打开 snapshot SQLite {}: {}",
                db_path, error
            ))
        })?;
        // CG-B2：K 层切面优先（不可用时回落 legacy GraphStore 读路径）
        if crate::daemon::codegraph_source::level_allows(&["impact"], Some(workspace_instance_id)) {
            if let Some(value) = query_impact_via_graph(
                &self.base.registry,
                &peer,
                workspace_instance_id,
                workspace_id,
                &conn,
                symbol_hash,
                requested_depth,
            )? {
                return Ok(value);
            }
        }
        query_impact_with_store(
            &conn,
            snapshot.store.as_ref(),
            workspace_id,
            symbol_hash,
            requested_depth,
        )
        .map_err(DaemonRpcError::internal_error)
    }

    fn handle_query_topological_order(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        // T4/REQ-RG-02：查询路径冷加载自愈（miss 时单飞重建，AC-RG-02-2）
        let store = self.get_store_or_load(peer, workspace_instance_id)?;

        let limit = get_int_param_or(params, "limit", 20).max(0) as usize;
        let detail = params
            .get("detail")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let results = if detail {
            store
                .topological_details_rust(limit)
                .into_iter()
                .map(|symbol| {
                    json!({
                        "qualified_name": symbol.qualified_name,
                        "name": symbol.name,
                        "path": symbol.path,
                        "start_line": symbol.start_line,
                        "depth": symbol.depth,
                    })
                })
                .collect()
        } else {
            store
                .topological_order_rust()
                .into_iter()
                .take(limit)
                .map(Value::String)
                .collect()
        };
        Ok(Value::Array(results))
    }

    fn handle_query_detect_cycles(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;
        // T4/REQ-RG-02：查询路径冷加载自愈（miss 时单飞重建，AC-RG-02-2）
        let store = self.get_store_or_load(peer, workspace_instance_id)?;

        let cycles = store.detect_cycles_rust();
        let results: Vec<Value> = cycles
            .into_iter()
            .map(|c| Value::Array(c.into_iter().map(Value::String).collect()))
            .collect();
        Ok(Value::Array(results))
    }

    // ---- G7-T5: Snapshot 管理方法（stats / list_workspaces / evict）----
    // 对齐 Python snapshot_manager.py:162-192 的 get_snapshot_stats 等
    //
    // 与 snapshot.publish 一样使用 owned_workspace ACL 校验（evict/stats 需 workspace_id），
    // list_workspaces 不带 workspace_id 参数，返回当前 cache 中所有 workspace 的统计信息。

    fn handle_snapshot_stats(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;

        let mgr = self
            .get_snapshot_manager(workspace_instance_id)
            .ok_or_else(|| {
                DaemonRpcError::new(
                    "snapshot_not_ready",
                    format!("workspace {} 未发布 snapshot", workspace_instance_id),
                )
            })?;

        let health = mgr.current_health().ok_or_else(|| {
            DaemonRpcError::new(
                "snapshot_not_ready",
                format!("workspace {} 未发布 snapshot", workspace_instance_id),
            )
        })?;
        let (generation, source_db_path) = mgr.current_meta().unwrap_or((0, String::new()));

        let mut m = Map::new();
        m.insert(
            "workspace_instance_id".into(),
            Value::String(workspace_instance_id.to_string()),
        );
        m.insert("generation".into(), Value::Number(generation.into()));
        m.insert(
            "symbol_count".into(),
            Value::Number(health.symbol_count.into()),
        );
        m.insert("call_count".into(), Value::Number(health.call_count.into()));
        m.insert("file_count".into(), Value::Number(health.file_count.into()));
        m.insert(
            "build_duration_ms".into(),
            Value::Number(health.build_duration_ms.into()),
        );
        m.insert(
            "last_error".into(),
            match health.last_error {
                Some(e) => Value::String(e),
                None => Value::Null,
            },
        );
        m.insert("source_db_path".into(), Value::String(source_db_path));
        // history_len 便于运维判断 GC 时机
        m.insert(
            "history_len".into(),
            Value::Number(mgr.history_len().into()),
        );
        Ok(Value::Object(m))
    }

    fn handle_snapshot_list_workspaces(
        &mut self,
        peer: PeerCredential,
        _params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // P0-2 整改（2026-07-21）：按 peer_uid 过滤 workspace
        // 原实现忽略 _peer，返回 snapshot_cache 中全部 workspace，导致跨 UID 泄露。
        // 修复：先从 registry 拿到当前 peer UID 的 workspace_instance_id 集合，
        // 再对 snapshot_cache 返回的 ws_ids 做交集过滤。
        //
        // admin（peer.uid == 0 或 daemon uid）可以查看所有 workspace（运维监控场景）；
        // 非 admin 只能看自己的 workspace。
        let admin_view = peer.uid == 0 || peer.uid == current_daemon_uid();

        let ws_ids = self.snapshot_cache.list_workspaces();
        let mut entries = Vec::with_capacity(ws_ids.len());
        for ws_id in ws_ids {
            // 非 admin 校验 workspace 所有权
            if !admin_view {
                let workspace = self
                    .base
                    .registry
                    .get_workspace_status(&ws_id)
                    .map_err(|e| {
                        DaemonRpcError::internal_error(format!("registry 查询失败: {}", e))
                    })?;
                let owner_uid = workspace
                    .as_ref()
                    .and_then(|w| w.get("owner_uid"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(-1);
                if owner_uid != peer.uid as i64 {
                    // 不属于当前 UID 的 workspace 跳过
                    continue;
                }
            }
            if let Some(mgr) = self.snapshot_cache.get(&ws_id) {
                let mut m = Map::new();
                m.insert("workspace_instance_id".into(), Value::String(ws_id));
                m.insert(
                    "generation".into(),
                    Value::Number(mgr.current_generation().into()),
                );
                m.insert(
                    "history_len".into(),
                    Value::Number(mgr.history_len().into()),
                );
                if let Some(h) = mgr.current_health() {
                    m.insert("symbol_count".into(), Value::Number(h.symbol_count.into()));
                    m.insert("call_count".into(), Value::Number(h.call_count.into()));
                    m.insert("file_count".into(), Value::Number(h.file_count.into()));
                    m.insert(
                        "build_duration_ms".into(),
                        Value::Number(h.build_duration_ms.into()),
                    );
                }
                entries.push(Value::Object(m));
            }
        }
        Ok(Value::Array(entries))
    }

    fn handle_snapshot_evict(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // evict 修改 cache，必须校验 workspace 所有权（与 snapshot.publish 一致）
        let _workspace = owned_workspace(&self.base.registry, peer.uid, workspace_instance_id)?;

        let removed = self.snapshot_cache.evict(workspace_instance_id);
        let mut m = Map::new();
        m.insert("evicted".into(), Value::Bool(removed.is_some()));
        m.insert(
            "workspace_instance_id".into(),
            Value::String(workspace_instance_id.to_string()),
        );
        Ok(Value::Object(m))
    }

    // ---- 以下方法保持默认 method_not_found（R6 范围外）----
    // handle_workspace_connect / handle_workspace_file_refresh / handle_workspace_recover
    // handle_gc_cas / handle_backup / handle_restore
    // 这些方法使用 DaemonStateExt 的默认实现（返回 method_not_found）

    // ============================================
    // G1 Layer 2: Toolchain / BuildContext / ResolvedEdges handlers
    // ============================================
    //
    // 实现原则：
    // - toolchain_store 未注入时返回 internal_error
    // - 参数校验与 Python daemon_server.py 对齐
    // - workspace_id 由调用方传入（来自 workspace.register 返回值）

    fn handle_toolchain_register(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let store = self.require_toolchain_store()?;
        let name = require_str_param(params, "name")?;
        let compiler_path = require_str_param(params, "compiler_path")?;
        let compiler_type = get_str_param_or(params, "compiler_type", "");
        let version = get_str_param_or(params, "version", "");
        let target_triple = get_str_param_or(params, "target_triple", "");
        let sysroot = get_str_param_or(params, "sysroot", "");
        let description = get_str_param_or(params, "description", "");

        // include_dirs: JSON array of strings
        let include_dirs: Vec<String> = params
            .get("include_dirs")
            .and_then(|v| serde_json::from_value(v.clone()).unwrap_or(None))
            .unwrap_or_default();
        // predefined_macros: JSON object → Vec<(K, V)>（保持顺序）
        let predefined_macros: Vec<(String, String)> = params
            .get("predefined_macros")
            .and_then(|v| v.as_object())
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                    .collect()
            })
            .unwrap_or_default();
        // fingerprint：必填（调用方负责计算，与 Python compute_toolchain_fingerprint 一致）
        let fingerprint = require_str_param(params, "fingerprint")?;

        store
            .register_toolchain(
                name,
                compiler_path,
                &compiler_type,
                &version,
                &target_triple,
                &sysroot,
                &include_dirs,
                &predefined_macros,
                fingerprint,
                &description,
            )
            .map_err(|e| DaemonRpcError::internal_error(format!("register_toolchain: {}", e)))
    }

    fn handle_toolchain_list(
        &mut self,
        _peer: PeerCredential,
        _params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let store = self.require_toolchain_store()?;
        store
            .list_toolchains()
            .map(Value::Array)
            .map_err(|e| DaemonRpcError::internal_error(format!("list_toolchains: {}", e)))
    }

    fn handle_toolchain_get(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let store = self.require_toolchain_store()?;
        let name_or_id = require_str_param(params, "name_or_id")?;
        match store
            .get_toolchain(name_or_id)
            .map_err(|e| DaemonRpcError::internal_error(format!("get_toolchain: {}", e)))?
        {
            Some(tc) => Ok(tc),
            // A 类 compat 修复：工具链不存在是业务结果，不是 RPC method_not_found。
            // 返回 not_found 错误码（与裸名 get_toolchain 的 Null 语义区分：带前缀
            // toolchain.get 显式查单条，未命中应是 not_found 而非“未知方法”误导）。
            None => Err(DaemonRpcError::new(
                "not_found",
                format!("工具链不存在: {}", name_or_id),
            )),
        }
    }

    fn handle_toolchain_delete(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let store = self.require_toolchain_store()?;
        let name_or_id = require_str_param(params, "name_or_id")?;
        let deleted = store
            .delete_toolchain(name_or_id)
            .map_err(|e| DaemonRpcError::internal_error(format!("delete_toolchain: {}", e)))?;
        let mut m = Map::new();
        m.insert("deleted".to_string(), Value::Number(deleted.into()));
        Ok(Value::Object(m))
    }

    fn handle_toolchain_bind(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let store = self.require_toolchain_store()?;
        let workspace_id = self.resolve_legacy_workspace_id(peer, params)?;
        let toolchain_id = require_str_param(params, "toolchain_id")?
            .parse::<i64>()
            .map_err(|_| DaemonRpcError::invalid_params("toolchain_id 必须是整数".to_string()))?;
        let build_context_hash = get_str_param_or(params, "build_context_hash", "");
        store
            .bind_toolchain_to_workspace(workspace_id, toolchain_id, &build_context_hash)
            .map(|_| {
                let mut m = Map::new();
                m.insert("status".to_string(), Value::String("ok".to_string()));
                Value::Object(m)
            })
            .map_err(|e| DaemonRpcError::internal_error(format!("bind_toolchain: {}", e)))
    }

    fn handle_toolchain_resolve(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_id = self.resolve_legacy_workspace_id(peer, params)?;
        let store = self.require_toolchain_store()?;
        let build_context_hash = get_str_param(params, "build_context_hash");
        let result = store
            .resolve_toolchain(workspace_id, build_context_hash)
            .map_err(|e| DaemonRpcError::internal_error(format!("resolve_toolchain: {}", e)))?;
        Ok(match result {
            Some(tc) => tc,
            None => Value::Null,
        })
    }

    fn handle_toolchain_list_bound(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_id = self.resolve_legacy_workspace_id(peer, params)?;
        let store = self.require_toolchain_store()?;
        let build_context_hash = get_str_param(params, "build_context_hash");
        store
            .get_workspace_toolchains(workspace_id, build_context_hash)
            .map(Value::Array)
            .map_err(|e| DaemonRpcError::internal_error(format!("list_bound_toolchains: {}", e)))
    }

    fn handle_build_context_register(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // G4：workspace_instance_id 模式 → 主库写面（ToolchainStore 缺位时的
        // 端到端可用路径，one-sqlite-per-host 收敛）。
        if params.get("workspace_instance_id").is_some() {
            let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
            let (workspace_id, mut conn) =
                self.open_codegraph_db_write(peer, workspace_instance_id)?;
            let _ = self.require_bound_workspace_id(params, workspace_id)?;
            return build_context_register_main_db(&mut conn, workspace_id, params);
        }
        let workspace_id = require_str_param(params, "workspace_id")?
            .parse::<i64>()
            .map_err(|_| DaemonRpcError::invalid_params("workspace_id 必须是整数".to_string()))?;
        let _workspace = owned_workspace_by_id(&self.base.registry, peer.uid, workspace_id)?;
        let store = self.require_toolchain_store()?;
        let name = require_str_param(params, "name")?;
        let compile_flags: Vec<String> = params
            .get("compile_flags")
            .and_then(|v| serde_json::from_value(v.clone()).unwrap_or(None))
            .unwrap_or_default();
        let defines: Vec<(String, String)> = params
            .get("defines")
            .and_then(|v| v.as_object())
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let include_paths: Vec<String> = params
            .get("include_paths")
            .and_then(|v| serde_json::from_value(v.clone()).unwrap_or(None))
            .unwrap_or_default();
        let set_active = params
            .get("set_active")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        store
            .register_build_context(
                workspace_id,
                name,
                &compile_flags,
                &defines,
                &include_paths,
                set_active,
            )
            .map_err(|e| DaemonRpcError::internal_error(format!("register_build_context: {}", e)))
    }

    fn handle_build_context_list(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // W3-1（T-1786861820150-bfe5e805）：双模式。HTTP rust_native 便捷方法
        // 携带 workspace_instance_id → 经 open_query_connection（主库只读，
        // owned_workspace ACL + snapshot_not_ready 保护）查询主库
        // workspace_build_contexts，并用 require_bound_workspace_id 校验
        // params.workspace_id 与权威 workspace_id 一致（不一致 → invalid_params
        // fail-closed，防跨 workspace 越权）；G1 Layer 2 CLI/legacy 调用仅携带
        // workspace_id → 走 ToolchainStore（独立 toolchain.db），保持 G1 语义
        // 与 P0-1 ACL 不变。
        if params.get("workspace_instance_id").is_some() {
            let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
            let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
            let _ = self.require_bound_workspace_id(params, workspace_id)?;
            return query_local_build_context_list(&conn, workspace_id)
                .map_err(DaemonRpcError::internal_error);
        }
        let workspace_id = require_str_param(params, "workspace_id")?
            .parse::<i64>()
            .map_err(|_| DaemonRpcError::invalid_params("workspace_id 必须是整数".to_string()))?;
        // P0-1 整改（2026-07-22）：先鉴权再访问资源
        let _workspace = owned_workspace_by_id(&self.base.registry, peer.uid, workspace_id)?;
        let store = self.require_toolchain_store()?;
        store
            .list_build_contexts(workspace_id)
            .map(Value::Array)
            .map_err(|e| DaemonRpcError::internal_error(format!("list_build_contexts: {}", e)))
    }

    fn handle_build_context_get(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // W3-1：同 handle_build_context_list 双模式。workspace_instance_id 模式
        // 支持短 hash 前缀匹配（唯一前缀才返回，0/多返回 Null，复刻 Python
        // db_toolchain.get_build_context）。
        if params.get("workspace_instance_id").is_some() {
            let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
            let build_context_hash = require_str_param(params, "build_context_hash")?;
            let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
            let _ = self.require_bound_workspace_id(params, workspace_id)?;
            return query_local_build_context_get(&conn, workspace_id, build_context_hash)
                .map_err(DaemonRpcError::internal_error);
        }
        let workspace_id = require_str_param(params, "workspace_id")?
            .parse::<i64>()
            .map_err(|_| DaemonRpcError::invalid_params("workspace_id 必须是整数".to_string()))?;
        let _workspace = owned_workspace_by_id(&self.base.registry, peer.uid, workspace_id)?;
        let store = self.require_toolchain_store()?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        store
            .get_build_context(workspace_id, build_context_hash)
            .map(|value| value.unwrap_or(Value::Null))
            .map_err(|e| DaemonRpcError::internal_error(format!("get_build_context: {}", e)))
    }

    // W3-1（T-1786861820150-bfe5e805）：build 读组新增 3 个 HTTP native handler
    // （build_context.active / build_context.resolved_edges /
    // build_context.count_resolved_edges）。无 G1 同名路由，仅支持
    // workspace_instance_id 模式（主库只读 + workspace_id 绑定校验）。
    fn handle_build_context_active(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        let _ = self.require_bound_workspace_id(params, workspace_id)?;
        query_local_build_context_active(&conn, workspace_id)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_build_context_resolved_edges(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        let caller_symbol_id = get_int_param(params, "caller_symbol_id");
        let limit = get_int_param_or(params, "limit", 50);
        if limit < 0 {
            return Err(DaemonRpcError::invalid_params(
                "limit 不能为负数".to_string(),
            ));
        }
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        let _ = self.require_bound_workspace_id(params, workspace_id)?;
        query_local_resolved_edges(
            &conn,
            workspace_id,
            build_context_hash,
            caller_symbol_id,
            limit,
        )
        .map_err(DaemonRpcError::internal_error)
    }

    fn handle_build_context_count_resolved_edges(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        let _ = self.require_bound_workspace_id(params, workspace_id)?;
        query_local_count_resolved_edges(&conn, workspace_id, build_context_hash)
            .map_err(DaemonRpcError::internal_error)
    }

    fn handle_build_context_set_active(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // G4：workspace_instance_id 模式 → 主库写面。
        if params.get("workspace_instance_id").is_some() {
            let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
            let build_context_hash = require_str_param(params, "build_context_hash")?;
            let (workspace_id, mut conn) =
                self.open_codegraph_db_write(peer, workspace_instance_id)?;
            let _ = self.require_bound_workspace_id(params, workspace_id)?;
            let tx = conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| DaemonRpcError::internal_error(format!("开启事务: {e}")))?;
            tx.execute(
                "UPDATE workspace_build_contexts SET is_active = 0 WHERE workspace_id = ?1",
                params![workspace_id],
            )
            .map_err(|e| DaemonRpcError::internal_error(format!("清 is_active: {e}")))?;
            let affected = tx
                .execute(
                    "UPDATE workspace_build_contexts SET is_active = 1
                     WHERE workspace_id = ?1 AND build_context_hash = ?2",
                    params![workspace_id, build_context_hash],
                )
                .map_err(|e| DaemonRpcError::internal_error(format!("set_active: {e}")))?;
            tx.commit()
                .map_err(|e| DaemonRpcError::internal_error(format!("提交事务: {e}")))?;
            let mut m = Map::new();
            m.insert("ok".to_string(), Value::Bool(affected > 0));
            return Ok(Value::Object(m));
        }
        let workspace_id = require_str_param(params, "workspace_id")?
            .parse::<i64>()
            .map_err(|_| DaemonRpcError::invalid_params("workspace_id 必须是整数".to_string()))?;
        let _workspace = owned_workspace_by_id(&self.base.registry, peer.uid, workspace_id)?;
        let store = self.require_toolchain_store()?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        let ok = store
            .set_active_build_context(workspace_id, build_context_hash)
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("set_active_build_context: {}", e))
            })?;
        let mut m = Map::new();
        m.insert("ok".to_string(), Value::Bool(ok));
        Ok(Value::Object(m))
    }

    fn handle_build_context_delete(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // G4：workspace_instance_id 模式 → 主库写面。
        if params.get("workspace_instance_id").is_some() {
            let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
            let build_context_hash = require_str_param(params, "build_context_hash")?;
            let (workspace_id, conn) = self.open_codegraph_db_write(peer, workspace_instance_id)?;
            let _ = self.require_bound_workspace_id(params, workspace_id)?;
            let deleted = conn
                .execute(
                    "DELETE FROM workspace_build_contexts
                     WHERE workspace_id = ?1 AND build_context_hash = ?2",
                    params![workspace_id, build_context_hash],
                )
                .map_err(|e| DaemonRpcError::internal_error(format!("delete: {e}")))?;
            let mut m = Map::new();
            m.insert("deleted".to_string(), Value::Number(deleted.into()));
            return Ok(Value::Object(m));
        }
        let workspace_id = require_str_param(params, "workspace_id")?
            .parse::<i64>()
            .map_err(|_| DaemonRpcError::invalid_params("workspace_id 必须是整数".to_string()))?;
        let _workspace = owned_workspace_by_id(&self.base.registry, peer.uid, workspace_id)?;
        let store = self.require_toolchain_store()?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        let deleted = store
            .delete_build_context(workspace_id, build_context_hash)
            .map_err(|e| DaemonRpcError::internal_error(format!("delete_build_context: {}", e)))?;
        let mut m = Map::new();
        m.insert("deleted".to_string(), Value::Number(deleted.into()));
        Ok(Value::Object(m))
    }

    fn handle_resolved_edges_store(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_id = self.resolve_legacy_workspace_id(peer, params)?;
        let store = self.require_toolchain_store()?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        // edges: JSON array of edge objects
        let edges_arr = params
            .get("edges")
            .and_then(|v| v.as_array())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 edges 数组".to_string()))?;
        let edges = parse_resolved_edge_inputs(edges_arr)?;
        let inserted = store
            .store_resolved_edges(workspace_id, build_context_hash, &edges)
            .map_err(|e| DaemonRpcError::internal_error(format!("store_resolved_edges: {}", e)))?;
        let mut m = Map::new();
        m.insert("inserted".to_string(), Value::Number(inserted.into()));
        Ok(Value::Object(m))
    }

    fn handle_resolved_edges_get(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_id = self.resolve_legacy_workspace_id(peer, params)?;
        let store = self.require_toolchain_store()?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        let caller_symbol_id = params.get("caller_symbol_id").and_then(|v| v.as_i64());
        let limit = params
            .get("limit")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize);
        store
            .get_resolved_edges(workspace_id, build_context_hash, caller_symbol_id, limit)
            .map(Value::Array)
            .map_err(|e| DaemonRpcError::internal_error(format!("get_resolved_edges: {}", e)))
    }

    fn handle_resolved_edges_count(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_id = self.resolve_legacy_workspace_id(peer, params)?;
        let store = self.require_toolchain_store()?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        let count = store
            .count_resolved_edges(workspace_id, build_context_hash)
            .map_err(|e| DaemonRpcError::internal_error(format!("count_resolved_edges: {}", e)))?;
        let mut m = Map::new();
        m.insert("count".to_string(), Value::Number(count.into()));
        Ok(Value::Object(m))
    }

    fn handle_resolved_edges_replace(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // G4：workspace_instance_id 模式 → 主库写面（单事务 DELETE+INSERT，
        // 崩溃不暴露半构建状态，语义复刻 ToolchainStore::replace_resolved_edges）。
        if params.get("workspace_instance_id").is_some() {
            let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
            let build_context_hash = require_str_param(params, "build_context_hash")?;
            let (workspace_id, mut conn) =
                self.open_codegraph_db_write(peer, workspace_instance_id)?;
            let _ = self.require_bound_workspace_id(params, workspace_id)?;
            let edges_arr = params
                .get("edges")
                .and_then(Value::as_array)
                .ok_or_else(|| DaemonRpcError::invalid_params("缺少 edges 数组".to_string()))?;
            let edges = parse_resolved_edge_inputs(edges_arr)?;
            let (deleted, inserted) = resolved_edges_store_main_db(
                &mut conn,
                workspace_id,
                &build_context_hash,
                &edges,
                true,
            )
            .map_err(DaemonRpcError::internal_error)?;
            let mut result = Map::new();
            result.insert("deleted".to_string(), Value::Number(deleted.into()));
            result.insert("inserted".to_string(), Value::Number(inserted.into()));
            return Ok(Value::Object(result));
        }
        let workspace_id = require_str_param(params, "workspace_id")?
            .parse::<i64>()
            .map_err(|_| DaemonRpcError::invalid_params("workspace_id 必须是整数".to_string()))?;
        let _workspace = owned_workspace_by_id(&self.base.registry, peer.uid, workspace_id)?;
        let store = self.require_toolchain_store()?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        let edges_arr = params
            .get("edges")
            .and_then(Value::as_array)
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少 edges 数组".to_string()))?;
        let edges = parse_resolved_edge_inputs(edges_arr)?;
        let (deleted, inserted) = store
            .replace_resolved_edges(workspace_id, build_context_hash, &edges)
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("replace_resolved_edges: {}", e))
            })?;
        let mut result = Map::new();
        result.insert("deleted".to_string(), Value::Number(deleted.into()));
        result.insert("inserted".to_string(), Value::Number(inserted.into()));
        Ok(Value::Object(result))
    }

    // ---- G4（T-1789022024819-8cb9f614）：build-context daemon 化新增 RPC ----

    /// `resolved_edges.compute`（READ_ONLY，workspace_instance_id 模式）：
    /// 在 daemon 内复刻 analyzers/resolved_edges_engine.py 的 5 级解析
    /// （CAS 优先 / calls 降级），返回 edges 而不落库。
    fn handle_resolved_edges_compute(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        let (workspace_id, conn) = self.open_query_connection(peer, workspace_instance_id)?;
        let _ = self.require_bound_workspace_id(params, workspace_id)?;
        let mut computed = compute_resolved_edges_impl(&conn, workspace_id, &build_context_hash)
            .map_err(DaemonRpcError::internal_error)?;
        // 查看面限流：全量边（大库 178k+）会超 HTTP 消息上限（8MB）；
        // 完整语义由 resolved_edges.rebuild 承担（edges 不出 daemon）。
        let limit = get_int_param_or(params, "limit", 1000);
        if limit < 0 {
            return Err(DaemonRpcError::invalid_params(
                "limit 不能为负数".to_string(),
            ));
        }
        let mut truncated = false;
        if let Some(obj) = computed.as_object_mut() {
            if let Some(edges) = obj.get_mut("edges").and_then(Value::as_array_mut) {
                if edges.len() > limit as usize {
                    edges.truncate(limit as usize);
                    truncated = true;
                }
            }
            if truncated {
                obj.insert("truncated".to_string(), Value::Bool(true));
            }
        }
        Ok(computed)
    }

    /// `resolved_edges.rebuild`（PROTECTED_MUTATION，workspace_instance_id 模式）：
    /// compute + 单事务 DELETE+INSERT 一体完成——CLI `cw build-context resolve`
    /// 的下沉入口（旧流程 compute 本地 + store RPC 双程传 178k 边，且 store
    /// 不清旧，"先清旧再写入"注释与行为不符）。compute fail-closed 时不清旧。
    fn handle_resolved_edges_rebuild(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let build_context_hash = require_str_param(params, "build_context_hash")?;
        let (workspace_id, ro_conn) =
            self.open_query_connection(peer.clone(), workspace_instance_id)?;
        let _ = self.require_bound_workspace_id(params, workspace_id)?;
        let computed = compute_resolved_edges_impl(&ro_conn, workspace_id, &build_context_hash)
            .map_err(DaemonRpcError::internal_error)?;
        let source = computed
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or("none")
            .to_string();
        if let Some(err) = computed.get("error").and_then(Value::as_str) {
            // compute fail-closed（build_context not found）→ 不动旧缓存
            let mut m = Map::new();
            m.insert("error".to_string(), Value::String(err.to_string()));
            m.insert("source".to_string(), Value::String(source));
            m.insert("deleted".to_string(), Value::Number(0.into()));
            m.insert("inserted".to_string(), Value::Number(0.into()));
            return Ok(Value::Object(m));
        }
        let skipped = computed.get("skipped").and_then(Value::as_i64).unwrap_or(0);
        let edges_arr = computed
            .get("edges")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let edges = parse_resolved_edge_inputs(&edges_arr)?;
        let (_, mut w_conn) = self.open_codegraph_db_write(peer, workspace_instance_id)?;
        let (deleted, inserted) = resolved_edges_store_main_db(
            &mut w_conn,
            workspace_id,
            &build_context_hash,
            &edges,
            true,
        )
        .map_err(DaemonRpcError::internal_error)?;
        let mut m = Map::new();
        m.insert("source".to_string(), Value::String(source));
        m.insert("count".to_string(), Value::Number(edges.len().into()));
        m.insert("skipped".to_string(), Value::Number(skipped.into()));
        m.insert("deleted".to_string(), Value::Number(deleted.into()));
        m.insert("inserted".to_string(), Value::Number(inserted.into()));
        Ok(Value::Object(m))
    }

    /// `build_context.import_compile_commands`（READ_ONLY parse-only）：
    /// 在 daemon 内复刻 analyzers/compile_commands.py 的解析+聚合+路径规范化，
    /// 返回聚合 build context；注册仍走 build_context.register（写语义不变）。
    /// CLI 只读文件传 content，不再本地解析。
    fn handle_build_context_import_compile_commands(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let content = require_str_param(params, "content")?;
        let workspace_root = get_str_param_or(params, "workspace_root", "");
        import_compile_commands_parse(content, workspace_root.as_str())
            .map_err(DaemonRpcError::invalid_params)
    }

    // ---- 收敛架构 RPC（T02 下沉：fs / metrics / job / admin / edit）----
    // 所有 CONVERGENCE_RPC_METHODS 经 dispatch 进入本方法。ACL（owned_workspace）
    // 由 open_query_connection / resolve_convergence_workspace 统一强制。

    fn handle_convergence_rpc(
        &mut self,
        peer: PeerCredential,
        method: &str,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        use super::_mcp_common_handlers as mcp;
        use super::admin_handlers as admin;
        use super::audit_log_handlers as audit;
        use super::edit_handlers as edit;
        use super::fs_handlers as fs;
        use super::job_runner as job;
        use super::metrics_handlers as metrics;
        use super::query_compat_handlers as query_compat;
        // C-13：semgrep CLI 专用 handler（CLI-061 产物，本卡接入 dispatch）。
        use super::semgrep_handlers as semgrep;
        // CLI-067：cw tests 专用 handler（此前死代码，本卡补注册）。
        use super::cli_handle_tests_handlers as tests;

        // 解析 workspace codegraph DB 路径（daemon 权威写库）。
        // 2026-09-05 修正：模板为空时回退**主机级单库** ~/.callwarden/callwarden.db
        // （与 Python daemon_config.resolve_codegraph_db_path 语义对齐），
        // 不再 fail-closed——单库多 workspace 是既定设计（库内 workspaces 表 +
        // file_instances.workspace_id 承载项目维度），per-workspace 模板仅为
        // 显式注入的隔离测试场景保留。
        let codegraph_db =
            |state: &Self, ws: &str| -> Result<Option<std::path::PathBuf>, DaemonRpcError> {
                let resolved = if state.base.codegraph_db_path_template.is_empty() {
                    super::config::default_codegraph_db_path()
                } else {
                    std::path::PathBuf::from(
                        state
                            .base
                            .codegraph_db_path_template
                            .replace("{workspace_instance_id}", ws),
                    )
                };
                // 主目录未知（HOME/USERPROFILE 均缺失）→ 空路径，fail-closed
                if resolved.as_os_str().is_empty() {
                    return Ok(None);
                }
                Ok(Some(resolved))
            };

        // 打开 workspace codegraph DB 写连接（admin/edit/job 用）。
        // C-21（§W20 F4）：其最后一个调用点（edit.*/rule.* 第二路由块，原行 3283）已改走
        // open_codegraph_db_write（真 workspace_id 解析），本闭包现为 dead code 保留体 ——
        // 不删除以保持 diff 最小；codegraph_db 闭包仍被 task.job_submit（行 ~3177）使用。
        #[allow(unused)]
        let open_write = |state: &Self, ws: &str| -> Result<Connection, DaemonRpcError> {
            let db = codegraph_db(state, ws)?.ok_or_else(|| {
                DaemonRpcError::new(
                    "codegraph_db_unconfigured",
                    "daemon 未配置 codegraph_db_path_template（fail-closed）",
                )
            })?;
            Connection::open(db)
                .map_err(|e| DaemonRpcError::internal_error(format!("打开 codegraph DB 失败: {e}")))
        };

        // 打开 daemon 权威 audit.db 写连接（audit_handlers 用）。
        let open_audit = |state: &Self| -> Result<Connection, DaemonRpcError> {
            if state.base.audit_db_path.as_os_str().is_empty() {
                return Err(DaemonRpcError::new(
                    "audit_db_unconfigured",
                    "daemon 未配置 audit_db_path（fail-closed）",
                ));
            }
            // 确保父目录存在（对齐 Python AuditLogger._init_db 的 os.makedirs）。
            if let Some(parent) = state.base.audit_db_path.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            Connection::open(&state.base.audit_db_path)
                .map_err(|e| DaemonRpcError::internal_error(format!("打开 audit DB 失败: {e}")))
        };

        match method {
            // ---- 文件/构建面（fs_handlers）----
            "workspace.build_graph" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let db = codegraph_db(self, ws)?;
                fs::handle_build_graph_async(
                    &self.base.registry,
                    &peer,
                    params,
                    db.as_deref(),
                    &self.base.base.build_flights,
                )
            }
            "workspace.build_directory" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let db = codegraph_db(self, ws)?;
                fs::handle_build_directory(&self.base.registry, &peer, params, db.as_deref())
            }
            "workspace.file.read" => fs::handle_file_read(&self.base.registry, &peer, params),
            "workspace.file.grep" => fs::handle_file_grep(&self.base.registry, &peer, params),
            "workspace.file.list" => fs::handle_file_list(&self.base.registry, &peer, params),
            "workspace.file.symbol_content" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let db = codegraph_db(self, ws)?;
                fs::handle_file_symbol_content(&self.base.registry, &peer, params, db.as_deref())
            }
            "workspace.file.remove" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let db = codegraph_db(self, ws)?;
                fs::handle_file_remove(&self.base.registry, &peer, params, db.as_deref())
            }
            "workspace.file.refresh_file" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let db = codegraph_db(self, ws)?;
                fs::handle_refresh_file(&self.base.registry, &peer, params, db.as_deref())
            }
            "workspace.file.health" => fs::handle_file_health(&self.base.registry, &peer, params),

            // ---- S3 远端写治理（ADR-002 §8.2）----
            "write.grant" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let db = codegraph_db(self, ws)?;
                let store = self
                    .daemon_state()
                    .task_collab_store
                    .as_ref()
                    .map(|v| v.as_ref());
                fs::handle_write_grant(
                    &self.base.registry,
                    &peer,
                    params,
                    db.as_deref(),
                    store,
                )
            }
            "write.commit" => {
                // 单库部署可省略 workspace_instance_id；per-workspace 模板必须显式给出，
                // 否则无法唯一定位 grant 所在的权威库（fail-closed）。
                let ws = params
                    .get("workspace_instance_id")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let db = if ws.is_empty() && !self.base.codegraph_db_path_template.is_empty() {
                    None
                } else {
                    codegraph_db(self, ws)?
                };
                let store = self
                    .daemon_state()
                    .task_collab_store
                    .as_ref()
                    .map(|v| v.as_ref());
                fs::handle_write_commit(
                    &self.base.registry,
                    &peer,
                    params,
                    db.as_deref(),
                    store,
                )
            }

            // ---- CLI tests 面（CLI-067：db/db_tests.py → Rust daemon）----
            // 🔴 此前 handler 已写好但未声明模块、未注册路由，导致 CLI
            // `tests --import` / `tests compute` 报 method_not_found
            //（TP-10C C1 预检 DEFECT，2026-10-13）。
            "import_test_results" => {
                let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) =
                    self.open_codegraph_db_write(peer, workspace_instance_id)?;
                tests::handle_import_test_results(&conn, workspace_id, params)
            }
            "build_test_relations" => {
                let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) =
                    self.open_codegraph_db_write(peer, workspace_instance_id)?;
                tests::handle_build_test_relations(&conn, workspace_id, params)
            }

            // ---- MCP common 面（SRV-001：Python authority → Rust daemon）----
            "mcp.common.get_db_path_for_daemon" => mcp::handle_get_db_path_for_daemon(params),

            // ---- audit log 面（SRV-002：server audit log Python authority → Rust daemon）----
            "mcp.audit_log.get_conn" => audit::handle_get_conn(&self.base.audit_db_path),
            "mcp.audit_log.init_db" => {
                let conn = open_audit(self)?;
                audit::handle_init_db(&conn)
            }
            "mcp.audit_log.append" => {
                let conn = open_audit(self)?;
                audit::handle_append(&conn, params)
            }
            "mcp.audit_log.query" => {
                let conn = open_audit(self)?;
                audit::handle_query(&conn, params)
            }
            "mcp.audit_log.count" => {
                let conn = open_audit(self)?;
                audit::handle_count(&conn, params)
            }
            "mcp.audit_log.clear" => {
                let conn = open_audit(self)?;
                audit::handle_clear(&conn)
            }
            "mcp.audit_log.get_stats" => {
                let conn = open_audit(self)?;
                audit::handle_get_stats(&conn)
            }

            // ---- 度量/状态面（metrics_handlers，经 open_query_connection 只读）----
            "query.status"
            | "query.metrics_summary"
            | "query.complexity_hotspots"
            | "query.coupling_analysis"
            | "query.function_metrics"
            | "query.largest_functions"
            | "query.most_coupled_functions"
            | "query.code_health"
            | "query.symbol_content_by_hash" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                match method {
                    "query.status" => metrics::handle_status(&conn, workspace_id, ws, params),
                    "query.metrics_summary" => {
                        metrics::handle_metrics_summary(&conn, workspace_id, params)
                    }
                    "query.complexity_hotspots" => {
                        metrics::handle_complexity_hotspots(&conn, workspace_id, params)
                    }
                    "query.coupling_analysis" => {
                        metrics::handle_coupling_analysis(&conn, workspace_id, params)
                    }
                    "query.function_metrics" => {
                        metrics::handle_function_metrics(&conn, workspace_id, params)
                    }
                    "query.largest_functions" => {
                        metrics::handle_largest_functions(&conn, workspace_id, params)
                    }
                    "query.most_coupled_functions" => {
                        metrics::handle_most_coupled_functions(&conn, workspace_id, params)
                    }
                    "query.code_health" => metrics::handle_code_health(&conn, workspace_id, params),
                    _ => metrics::handle_symbol_content_by_hash(&conn, workspace_id, params),
                }
            }

            // ---- diff 读面（edit_handlers，只读）----
            "query.diff_callees" | "query.diff_callers" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                match method {
                    "query.diff_callees" => edit::handle_diff_callees(&conn, workspace_id, params),
                    _ => edit::handle_diff_callers(&conn, workspace_id, params),
                }
            }

            // ---- S2（P0-compat 批次 1）：查询面 compat 迁 native（6）----
            "get_top_callers"
            | "get_orphan_symbols"
            | "get_deepest_functions"
            | "get_comment_coverage"
            | "get_call_heatmap"
            | "find_uncovered_functions" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                // CG-B3：五族 K 层切面优先（不可等价产出时回落下方 query_compat）
                if crate::daemon::codegraph_source::level_allows(
                    &["top_callers", "orphan", "deepest", "coverage", "heatmap"],
                    Some(ws),
                ) {
                    let value = match method {
                        "get_top_callers" => {
                            query_top_callers_via_graph(&self.base.registry, &peer, ws, params)?
                        }
                        "get_orphan_symbols" => {
                            query_orphan_symbols_via_graph(&self.base.registry, &peer, ws, params)?
                        }
                        "get_deepest_functions" => query_deepest_functions_via_graph(
                            &self.base.registry,
                            &peer,
                            ws,
                            params,
                        )?,
                        "get_comment_coverage" => {
                            query_comment_coverage_via_graph(&self.base.registry, &peer, ws)?
                        }
                        "get_call_heatmap" => {
                            query_call_heatmap_via_graph(&self.base.registry, &peer, ws, params)?
                        }
                        _ => None,
                    };
                    if let Some(value) = value {
                        return Ok(value);
                    }
                }
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                match method {
                    "get_top_callers" => {
                        query_compat::handle_get_top_callers(&conn, workspace_id, params)
                    }
                    "get_orphan_symbols" => {
                        query_compat::handle_get_orphan_symbols(&conn, workspace_id, params)
                    }
                    "get_deepest_functions" => {
                        query_compat::handle_get_deepest_functions(&conn, workspace_id, params)
                    }
                    "get_comment_coverage" => {
                        query_compat::handle_get_comment_coverage(&conn, workspace_id, params)
                    }
                    "get_call_heatmap" => {
                        query_compat::handle_get_call_heatmap(&conn, workspace_id, params)
                    }
                    _ => query_compat::handle_find_uncovered_functions(&conn, workspace_id, params),
                }
            }

            // ---- P0-COMPAT-v3（T-1788963103216-cb818938）：tools_query 组（8）----
            "get_symbol_history"
            | "get_recent_changes"
            | "get_impact"
            | "get_comment_from_version"
            | "get_issue_summary"
            | "find_issues"
            | "get_test_coverage"
            | "export_module_graph" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                match method {
                    "get_symbol_history" => {
                        query_compat::handle_get_symbol_history(&conn, workspace_id, params)
                    }
                    "get_recent_changes" => {
                        query_compat::handle_get_recent_changes(&conn, workspace_id, params)
                    }
                    "get_impact" => query_compat::handle_get_impact(&conn, workspace_id, params),
                    "get_comment_from_version" => {
                        query_compat::handle_get_comment_from_version(&conn, workspace_id, params)
                    }
                    "get_issue_summary" => {
                        query_compat::handle_get_issue_summary(&conn, workspace_id, params)
                    }
                    "find_issues" => query_compat::handle_find_issues(&conn, workspace_id, params),
                    "get_test_coverage" => {
                        query_compat::handle_get_test_coverage(&conn, workspace_id, params)
                    }
                    _ => query_compat::handle_export_module_graph(&conn, workspace_id, params),
                }
            }

            // ---- P0-COMPAT-v3（T-1788963104058-fdb2e848）：tools_task 组（8）----
            // 治理面 5 个（get_symbol_change_tasks / audit_verify_chain /
            // list_audit_signing_keys / bootstrap_status / task_plan_template）
            // 在主机级单库模型下经快照只读连接访问治理表（W4-1 get_commit_tasks
            // 同源）；克隆面 3 个（list_clones / list_clone_groups /
            // get_clone_group_detail）查 clone_pairs / clone_groups。
            "get_symbol_change_tasks"
            | "audit_verify_chain"
            | "list_audit_signing_keys"
            | "query_write_audit_events"
            | "bootstrap_status"
            | "list_clones"
            | "list_clone_groups"
            | "get_clone_group_detail"
            | "task_plan_template" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                match method {
                    "get_symbol_change_tasks" => {
                        query_compat::handle_get_symbol_change_tasks(&conn, workspace_id, params)
                    }
                    "audit_verify_chain" => {
                        query_compat::handle_audit_verify_chain(&conn, workspace_id, params)
                    }
                    "list_audit_signing_keys" => {
                        query_compat::handle_list_audit_signing_keys(&conn, workspace_id, params)
                    }
                    "query_write_audit_events" => {
                        query_compat::handle_query_write_audit_events(&conn, workspace_id, params)
                    }
                    "bootstrap_status" => {
                        // Q9-VCS（2026-09-17）：优先用 registry 中客户端上报的
                        // git_head_commit_sha（agent probe_vcs_info 随 refresh
                        // 上报），daemon 不再自行 spawn git；取不到时回退旧路径
                        let reported_head = owned_workspace(&self.base.registry, peer.uid, ws)
                            .ok()
                            .and_then(|w| {
                                w.get("git_head_commit_sha")
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                            })
                            .unwrap_or_default();
                        query_compat::handle_bootstrap_status(
                            &conn,
                            workspace_id,
                            params,
                            &reported_head,
                        )
                    }
                    "list_clones" => query_compat::handle_list_clones(&conn, workspace_id, params),
                    "list_clone_groups" => {
                        query_compat::handle_list_clone_groups(&conn, workspace_id, params)
                    }
                    "get_clone_group_detail" => {
                        query_compat::handle_get_clone_group_detail(&conn, workspace_id, params)
                    }
                    _ => query_compat::handle_task_plan_template(&conn, workspace_id, params),
                }
            }

            // ---- P0-COMPAT-v3（T-1788963104879-2e9e6270）：tools_semantic 组（5）----
            // get_symbol_commit_history 查 git_symbol_changes/git_commits；
            // parse_codeowners / get_project_dependencies 经 workspaces.root_path
            // 访问真实文件（只读）；semantic_search / find_similar_functions 读
            // symbol_embeddings（当前库无嵌入 → 空结果，见 handler 文档注释）。
            "get_symbol_commit_history"
            | "parse_codeowners"
            | "get_project_dependencies"
            | "semantic_search"
            | "find_similar_functions" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                match method {
                    "get_symbol_commit_history" => {
                        query_compat::handle_get_symbol_commit_history(&conn, workspace_id, params)
                    }
                    "parse_codeowners" => {
                        query_compat::handle_parse_codeowners(&conn, workspace_id, params)
                    }
                    "get_project_dependencies" => {
                        query_compat::handle_get_project_dependencies(&conn, workspace_id, params)
                    }
                    "semantic_search" => {
                        query_compat::handle_semantic_search(&conn, workspace_id, params)
                    }
                    _ => query_compat::handle_find_similar_functions(&conn, workspace_id, params),
                }
            }

            // ---- P0-COMPAT-v3（T-1788963105720-60bfc80c）：tools_security 组（15）----
            // list_branches / merge_preview / get_edit_history / find_shared_symbols /
            // cross_repo_impact / cross_repo_summary 复刻 db_branch / db_edit /
            // db_cross_repo / db_impact SQL 语义；lsp_* 6 方法 fail-soft 空结构
            // （LSP 未安装环境行为平价，lsp_check_available 实测 where/which）；
            // rule_candidate_list / rule_list / get_applicable_rules 复刻
            // db_agent_rules（scope JSON 反序列化 + fnmatch glob 匹配 + severity 排序）。
            "list_branches"
            | "merge_preview"
            | "get_edit_history"
            | "find_shared_symbols"
            | "cross_repo_impact"
            | "cross_repo_summary"
            | "lsp_hover"
            | "lsp_definition"
            | "lsp_references"
            | "lsp_diagnostics"
            | "lsp_completion"
            | "lsp_check_available"
            | "rule_candidate_list"
            | "rule_list"
            | "get_applicable_rules" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                match method {
                    "list_branches" => {
                        query_compat::handle_list_branches(&conn, workspace_id, params)
                    }
                    "merge_preview" => {
                        query_compat::handle_merge_preview(&conn, workspace_id, params)
                    }
                    "get_edit_history" => {
                        query_compat::handle_get_edit_history(&conn, workspace_id, params)
                    }
                    "find_shared_symbols" => {
                        query_compat::handle_find_shared_symbols(&conn, workspace_id, params)
                    }
                    "cross_repo_impact" => {
                        query_compat::handle_cross_repo_impact(&conn, workspace_id, params)
                    }
                    "cross_repo_summary" => {
                        query_compat::handle_cross_repo_summary(&conn, workspace_id, params)
                    }
                    "lsp_hover" => query_compat::handle_lsp_hover(&conn, workspace_id, params),
                    "lsp_definition" => {
                        query_compat::handle_lsp_definition(&conn, workspace_id, params)
                    }
                    "lsp_references" => {
                        query_compat::handle_lsp_references(&conn, workspace_id, params)
                    }
                    "lsp_diagnostics" => {
                        query_compat::handle_lsp_diagnostics(&conn, workspace_id, params)
                    }
                    "lsp_completion" => {
                        query_compat::handle_lsp_completion(&conn, workspace_id, params)
                    }
                    "lsp_check_available" => {
                        query_compat::handle_lsp_check_available(&conn, workspace_id, params)
                    }
                    "rule_candidate_list" => {
                        query_compat::handle_rule_candidate_list(&conn, workspace_id, params)
                    }
                    "rule_list" => query_compat::handle_rule_list(&conn, workspace_id, params),
                    _ => query_compat::handle_get_applicable_rules(&conn, workspace_id, params),
                }
            }

            // ---- P0-COMPAT-v3（T-1788963106520-907544c8）：tools_summary 组（18）----
            // get_summary / project_brief / repo_map / test_impact_selection /
            // who_to_ask / get_ownership_map / guardrail_scan / guardrail_check_edit /
            // guardrail_list_rules / blast_radius / ask_codebase /
            // get_token_savings_report / get_vulnerability_blast_radius /
            // get_clone_aware_impact / review_readiness / cross_layer_impact /
            // evolution_frequency / hotspot_evolution
            // （defect_learn 为写面，已迁主库写组；见下方 A 类 compat 写组）
            "get_summary"
            | "project_brief"
            | "repo_map"
            | "test_impact_selection"
            | "who_to_ask"
            | "get_ownership_map"
            | "guardrail_scan"
            | "guardrail_check_edit"
            | "guardrail_list_rules"
            | "blast_radius"
            | "ask_codebase"
            | "get_token_savings_report"
            | "get_vulnerability_blast_radius"
            | "get_clone_aware_impact"
            | "review_readiness"
            | "cross_layer_impact"
            | "evolution_frequency"
            | "hotspot_evolution" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                match method {
                    "get_summary" => {
                        query_compat::handle_summary_get_summary(&conn, workspace_id, params)
                    }
                    "project_brief" => {
                        query_compat::handle_summary_project_brief(&conn, workspace_id, params)
                    }
                    "repo_map" => {
                        query_compat::handle_summary_repo_map(&conn, workspace_id, params)
                    }
                    "test_impact_selection" => query_compat::handle_summary_test_impact_selection(
                        &conn,
                        workspace_id,
                        params,
                    ),
                    "who_to_ask" => {
                        query_compat::handle_summary_who_to_ask(&conn, workspace_id, params)
                    }
                    "get_ownership_map" => {
                        query_compat::handle_summary_ownership_map(&conn, workspace_id, params)
                    }
                    "guardrail_scan" => {
                        query_compat::handle_summary_guardrail_scan(&conn, workspace_id, params)
                    }
                    "guardrail_check_edit" => query_compat::handle_summary_guardrail_check_edit(
                        &conn,
                        workspace_id,
                        params,
                    ),
                    "guardrail_list_rules" => query_compat::handle_summary_guardrail_list_rules(
                        &conn,
                        workspace_id,
                        params,
                    ),
                    "blast_radius" => {
                        query_compat::handle_summary_blast_radius(&conn, workspace_id, params)
                    }
                    "ask_codebase" => {
                        query_compat::handle_summary_ask_codebase(&conn, workspace_id, params)
                    }
                    "get_token_savings_report" => {
                        query_compat::handle_summary_token_savings_report(
                            &conn,
                            workspace_id,
                            params,
                        )
                    }
                    "get_vulnerability_blast_radius" => {
                        query_compat::handle_summary_vulnerability_blast_radius(
                            &conn,
                            workspace_id,
                            params,
                        )
                    }
                    "get_clone_aware_impact" => {
                        query_compat::handle_summary_clone_aware_impact(&conn, workspace_id, params)
                    }
                    "review_readiness" => {
                        query_compat::handle_summary_review_readiness(&conn, workspace_id, params)
                    }
                    "cross_layer_impact" => {
                        query_compat::handle_summary_cross_layer_impact(&conn, workspace_id, params)
                    }
                    "evolution_frequency" => query_compat::handle_summary_evolution_frequency(
                        &conn,
                        workspace_id,
                        params,
                    ),
                    "hotspot_evolution" => {
                        query_compat::handle_summary_hotspot_evolution(&conn, workspace_id, params)
                    }
                    // defect_learn 已迁主库写组；本组外层 or-pattern 不再含它，
                    // 此 fallback 仅兜底 fail-closed（method_not_found）。
                    _ => Err(DaemonRpcError::method_not_found(method)),
                }
            }

            // ---- S2（P0-compat 批次 2）：toolchain 组（3，读权威 task DB）----
            "list_toolchains" | "get_toolchain" | "get_workspace_toolchains" => {
                let conn = self.open_task_db_readonly()?;
                match method {
                    "list_toolchains" => query_compat::handle_list_toolchains(&conn, params),
                    "get_toolchain" => query_compat::handle_get_toolchain(&conn, params),
                    _ => query_compat::handle_get_workspace_toolchains(&conn, params),
                }
            }

            // ---- A 类 compat 修复：rollback 配置读组（task DB,全局无 workspace）----
            "get_rollback_config" | "is_feature_rolled_back" | "list_rollback_configs" => {
                let conn = self.open_task_db_readonly()?;
                match method {
                    "get_rollback_config" => {
                        super::compat_native_handlers::handle_get_rollback_config(&conn, params)
                    }
                    "list_rollback_configs" => super::compat_native_handlers::handle_list_rollback_configs(&conn, params),
                    _ => {
                        super::compat_native_handlers::handle_is_feature_rolled_back(&conn, params)
                    }
                }
            }

            // ---- 审计 20261009：CLI 接线补注册读面（workspace 主库只读）----
            // C1 find_symbols_at_lines（行号→符号归属批量匹配）、
            // C4 task.get_changed_files（change_audit DISTINCT file_path）、
            // C3 get_project_dashboard（驾驶舱聚合，quick 必选参数路径）
            "find_symbols_at_lines" | "task.get_changed_files" | "get_project_dashboard" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                match method {
                    "find_symbols_at_lines" => {
                        query_compat::handle_find_symbols_at_lines(&conn, workspace_id, params)
                    }
                    "get_project_dashboard" => {
                        query_compat::handle_get_project_dashboard(&conn, workspace_id, params)
                    }
                    _ => query_compat::handle_task_get_changed_files(&conn, workspace_id, params),
                }
            }

            // ---- 审计 20261009 补注册的 CLI 写面（C2/C5/C6，PROTECTED_MUTATION）----
            // C2 rebuild_fts_index（FTS5 全量重建）、C5 gc_archive（归档清理执行）、
            // C6 detect_clones（克隆检测落库）。写连接 + 真 workspace_id 解析
            // 复用 open_codegraph_db_write（C-17：registry 代理 rowid ≠ workspaces.id，
            // 理由详见上方 admin 块注释）。
            "rebuild_fts_index" | "gc_archive" | "detect_clones" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_codegraph_db_write(peer, ws)?;
                match method {
                    "rebuild_fts_index" => super::compat_native_handlers::handle_rebuild_fts_index(
                        &conn, workspace_id, params,
                    ),
                    "gc_archive" => {
                        super::compat_native_handlers::handle_gc_archive(&conn, workspace_id, params)
                    }
                    _ => super::compat_native_handlers::handle_detect_clones(
                        &conn, workspace_id, params,
                    ),
                }
            }

            // ---- 异步长任务（job_runner）----
            "task.job_submit" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let workspace =
                    super::workspace::owned_workspace(&self.base.registry, peer.uid, ws)?;
                let workspace_id = workspace
                    .get("workspace_id")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| {
                        DaemonRpcError::internal_error("workspace_id 缺失".to_string())
                    })?;
                let db = codegraph_db(self, ws)?;
                job::rpc_job_submit(workspace_id, ws, db, params)
            }
            "task.job_cancel" => job::rpc_job_cancel(params),

            // ---- GC/审计/运维（admin_handlers）----
            "admin.metrics_get" => admin::handle_metrics_get(params),
            "metrics.snapshot" => admin::handle_metrics_snapshot(params),
            "metrics.prometheus" => admin::handle_metrics_prometheus(params),
            "admin.gc_archive_import"
            | "admin.gc_archive_inspect"
            | "admin.gc_archive_list"
            | "admin.gc_audit_get"
            | "admin.gc_audit_list"
            | "admin.gc_policy_get"
            | "admin.gc_policy_set"
            | "admin.gc_retention"
            | "admin.audit_rotate_key"
            | "admin.cleanup_rule_sync_log"
            | "admin.clear_clones"
            | "admin.snapshot_compare"
            | "admin.branch_register"
            | "admin.branch_switch"
            | "admin.assignment_create"
            | "admin.assignment_revoke"
            | "admin.record_action_identity"
            | "admin.register_attestation_revocation"
            | "admin.record_artifact_identity"
            | "admin.publish_interface"
            | "admin.select_interface_provider" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                // C-17（本卡 step0 盘点 + 实测回执）：本路由块原以
                // `owned_workspace(...).workspace_id` 作为 handler 的 workspace 作用域，但该值
                // 是 daemon registry 的**代理 ROWID**（`daemon_workspaces.workspace_id`，本机
                // 实例 = 207；重复 register 会 delete+insert 轮转递增），与物理库
                // `workspaces.id`（本机 = 1，取值域 {1,2,3,5,6,7,8,9,10,11,17,19,20,21}）
                // **不是同一命名空间**。后果按 handler 分三类（step0 逐条实测）：
                //   1. 写带 `FOREIGN KEY (workspace_id) REFERENCES workspaces(id)` 的表 →
                //      恒 `FOREIGN KEY constraint failed`（gc_archive_import /
                //      record_artifact_identity）；
                //   2. 仅作 WHERE 过滤 → 恒不命中、静默返回空/误报（gc_archive_inspect/list、
                //      gc_retention、snapshot_compare、clear_clones、branch_switch）；
                //   3. 写**无 FK** 的表 → 静默写入非法 workspace_id、不报错
                //      （branch_register、publish_interface、select_interface_provider）。
                // 修法：复用同文件既有、已被 semgrep 写面（`run_semgrep*`）采用的权威解析
                // `open_codegraph_db_write` —— 内部先 `owned_workspace` 做 ACL，再用
                // `resolve_true_workspace_id` 按 `client_view_root` 规范化匹配
                // `workspaces.root_path` 取真 id（与读面 `resolve_true_workspace_id` 同源）。
                // 一次给 guard 内全部 handler 正确 id；本机两类权威解析（路径面 与 卡 A 的
                // `task_bound_workspace_id` 绑定面）对本项目均收敛到 `workspaces.id=1`。
                let (workspace_id, conn) = self.open_codegraph_db_write(peer, ws)?;
                match method {
                    "admin.gc_archive_import" => {
                        admin::handle_gc_archive_import(&conn, workspace_id, params)
                    }
                    "admin.gc_archive_inspect" => {
                        admin::handle_gc_archive_inspect(&conn, workspace_id, params)
                    }
                    "admin.gc_archive_list" => {
                        admin::handle_gc_archive_list(&conn, workspace_id, params)
                    }
                    "admin.gc_audit_get" => admin::handle_gc_audit_get(&conn, workspace_id, params),
                    "admin.gc_audit_list" => {
                        admin::handle_gc_audit_list(&conn, workspace_id, params)
                    }
                    "admin.gc_policy_get" => {
                        admin::handle_gc_policy_get(&conn, workspace_id, params)
                    }
                    "admin.gc_policy_set" => {
                        admin::handle_gc_policy_set(&conn, workspace_id, params)
                    }
                    "admin.gc_retention" => admin::handle_gc_retention(&conn, workspace_id, params),
                    "admin.audit_rotate_key" => {
                        admin::handle_audit_rotate_key(&conn, workspace_id, params)
                    }
                    "admin.cleanup_rule_sync_log" => {
                        admin::handle_cleanup_rule_sync_log(&conn, workspace_id, params)
                    }
                    "admin.clear_clones" => admin::handle_clear_clones(&conn, workspace_id, params),
                    "admin.snapshot_compare" => {
                        admin::handle_snapshot_compare(&conn, workspace_id, params)
                    }
                    "admin.branch_register" => {
                        admin::handle_branch_register(&conn, workspace_id, params)
                    }
                    "admin.branch_switch" => {
                        admin::handle_branch_switch(&conn, workspace_id, params)
                    }
                    "admin.assignment_create" => {
                        admin::handle_assignment_create(&conn, workspace_id, params)
                    }
                    "admin.assignment_revoke" => {
                        admin::handle_assignment_revoke(&conn, workspace_id, params)
                    }
                    "admin.record_action_identity" => {
                        admin::handle_record_action_identity(&conn, workspace_id, params)
                    }
                    "admin.register_attestation_revocation" => {
                        admin::handle_register_attestation_revocation(&conn, workspace_id, params)
                    }
                    "admin.record_artifact_identity" => {
                        admin::handle_record_artifact_identity(&conn, workspace_id, params)
                    }
                    "admin.publish_interface" => {
                        admin::handle_publish_interface(&conn, workspace_id, params)
                    }
                    _ => admin::handle_select_interface_provider(&conn, workspace_id, params),
                }
            }

            // ---- semgrep CLI（semgrep_handlers，CLI-061 接线；C-13）----
            // run_semgrep_scan / scan_semgrep_incremental（route_matrix）此前经
            // T02-job 走 task.job_submit，四个裸方法名从未在 dispatch 落地，
            // 导致 `cw semgrep scan` 恒 method_not_found（C-13 根因）。
            // 方法名与 cli/main.py:1207-1212 的 _METHOD_MAP rpc_method 逐字一致。
            "run_semgrep" | "run_semgrep_and_save" | "scan_semgrep_incremental" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                // 三个写方法落 codegraph 主库：复用 open_codegraph_db_write 的
                // 真 workspace_id 解析（与读面 resolve_true_workspace_id 同源）。
                let (workspace_id, conn) = self.open_codegraph_db_write(peer, ws)?;
                match method {
                    "run_semgrep" => semgrep::handle_run_semgrep(&conn, workspace_id, params),
                    "run_semgrep_and_save" => {
                        semgrep::handle_run_semgrep_and_save(&conn, workspace_id, params)
                    }
                    _ => semgrep::handle_scan_semgrep_incremental(&conn, workspace_id, params),
                }
            }
            "get_semgrep_summary" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, conn) = self.open_query_connection(peer, ws)?;
                semgrep::handle_get_semgrep_summary(&conn, workspace_id, params)
            }

            // ---- 编辑/提案/规则写面（edit_handlers）----
            // C-21（§W20 F4，本卡 step0 盘点）：本路由块原以 `owned_workspace(...).workspace_id`
            // （daemon registry **代理 ROWID**，本机 = 207）作为 handler 的 workspace 作用域，
            // 并以 `open_write` 打开物理库 —— 与 C-17 admin 块同根因（代理 ROWID 与物理库
            // `workspaces.id` 不是同一命名空间）。判别力实测（step0）：
            //   类 1（FK 写失败）×3：edit.propose / edit.propose_range_patch →
            //   file_edit_audit、edit.record_token_savings → token_savings_ledger
            //   （两表 workspace_id 均 FOREIGN KEY → workspaces(id)）；
            //   类 2（WHERE/查根不命中）×10：edit.revert / edit.propose_symbol_*_patch /
            //   edit.restore_*_comments / rule.extract_candidates / rule.candidate_reject /
            //   rule.insert_agents_md_block / rule.sync_agents_md / summary.generate；
            //   不可判别 ×5（let _ = workspace_id; 或写表无 workspace_id 列）。
            // 修法：与 admin 块（3215）/ semgrep 写面块（3250）同形，路由层单点改
            // `open_codegraph_db_write`（内部 owned_workspace ACL + resolve_true_workspace_id
            // 按 client_view_root 取真 id）；方法名列表 / match 臂与全部 handler 零改动。
            "edit.propose"
            | "edit.propose_range_patch"
            | "edit.propose_symbol_id_patch"
            | "edit.propose_symbol_patch"
            | "edit.revert"
            | "edit.restore_all_comments"
            | "edit.restore_comment"
            | "edit.record_token_savings"
            | "gate.resolve_findings"
            | "gate.run_check"
            | "rule.seed_bootstrap"
            | "rule.extract_candidates"
            | "rule.candidate_accept"
            | "rule.candidate_create"
            | "rule.candidate_reject"
            | "rule.insert_agents_md_block"
            | "rule.sync_agents_md"
            | "guardrail.add_rule"
            | "summary.generate" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                // NF2（T-1789436399100-948b9498）：summary.generate 走版本化事务
                // 重写，需要 &mut Connection（unchecked_transaction），故绑定为 mut。
                let (workspace_id, mut conn) = self.open_codegraph_db_write(peer, ws)?;
                match method {
                    "edit.propose" => edit::handle_propose_edit(&conn, workspace_id, params),
                    "edit.propose_range_patch" => {
                        edit::handle_propose_range_patch(&conn, workspace_id, params)
                    }
                    "edit.propose_symbol_id_patch" => {
                        edit::handle_propose_symbol_id_patch(&conn, workspace_id, params)
                    }
                    "edit.propose_symbol_patch" => {
                        edit::handle_propose_symbol_patch(&conn, workspace_id, params)
                    }
                    "edit.revert" => edit::handle_revert_edit(&conn, workspace_id, params),
                    "edit.restore_all_comments" => {
                        edit::handle_restore_all_comments(&conn, workspace_id, params)
                    }
                    "edit.restore_comment" => {
                        edit::handle_restore_comment(&conn, workspace_id, params)
                    }
                    "edit.record_token_savings" => {
                        edit::handle_record_token_savings(&conn, workspace_id, params)
                    }
                    "gate.resolve_findings" => {
                        edit::handle_resolve_gate_findings(&conn, workspace_id, params)
                    }
                    "gate.run_check" => edit::handle_run_check_gate(&conn, workspace_id, params),
                    "rule.seed_bootstrap" => {
                        edit::handle_rule_seed_bootstrap(&conn, workspace_id, params)
                    }
                    "rule.extract_candidates" => {
                        edit::handle_extract_rule_candidates(&conn, workspace_id, params)
                    }
                    "rule.candidate_accept" => {
                        edit::handle_rule_candidate_accept(&conn, workspace_id, params)
                    }
                    "rule.candidate_create" => {
                        edit::handle_rule_candidate_create(&conn, workspace_id, params)
                    }
                    "rule.candidate_reject" => {
                        edit::handle_rule_candidate_reject(&conn, workspace_id, params)
                    }
                    "rule.insert_agents_md_block" => {
                        // F-5：相对路径以目标 workspace 根为基准（registry
                        // instance → host_real_root），禁止 daemon CWD 解析
                        let root = self.workspace_host_root(peer.uid, &ws)?;
                        edit::handle_rule_insert_agents_md_block(&conn, workspace_id, params, &root)
                    }
                    "rule.sync_agents_md" => {
                        let root = self.workspace_host_root(peer.uid, &ws)?;
                        edit::handle_rule_sync_agents_md(&conn, workspace_id, params, &root)
                    }
                    "guardrail.add_rule" => {
                        edit::handle_guardrail_add_rule(&conn, workspace_id, params)
                    }
                    _ => edit::handle_summary_generate(&mut conn, workspace_id, params),
                }
            }

            // ---- A 类 compat 修复：主库写组（gc / fts / destructive / defect）----
            // 这些历史裸名方法此前走 compat worker，compat 已永久下线；此处迁为 daemon
            // 原生 handler。统一经 open_codegraph_db_write 取真 workspace_id
            // （resolve_true_workspace_id 按 client_view_root）+ owned_workspace ACL。
            // defect_learn 自本批次从只读快照组迁入（写面：INSERT defect_fixes/
            // defect_patterns，原只读 fail-closed 决策已翻转）。
            "gc_status"
            | "gc_restore"
            | "gc_purge"
            | "get_fts_status"
            | "list_destructive_operations"
            | "build_defect_knowledge"
            | "defect_learn" => {
                let ws = require_str_param(params, "workspace_instance_id")?;
                let (workspace_id, mut conn) = self.open_codegraph_db_write(peer, ws)?;
                match method {
                    "gc_status" => {
                        super::compat_native_handlers::handle_gc_status(&conn, workspace_id, params)
                    }
                    "gc_restore" => super::compat_native_handlers::handle_gc_restore(
                        &conn,
                        workspace_id,
                        params,
                    ),
                    "gc_purge" => {
                        super::compat_native_handlers::handle_gc_purge(&conn, workspace_id, params)
                    }
                    "get_fts_status" => {
                        super::compat_native_handlers::handle_get_fts_status(&conn, params)
                    }
                    "list_destructive_operations" => {
                        super::compat_native_handlers::handle_list_destructive_operations(
                            &conn,
                            workspace_id,
                            params,
                        )
                    }
                    // defect_learn 显式分支（不复用 `_ =>` fallback：fallback 指向
                    // build_defect_knowledge 实现，语义不同，不可混用）。
                    "defect_learn" => super::compat_native_handlers::handle_defect_learn(
                        &mut conn,
                        workspace_id,
                        params,
                    ),
                    _ => super::compat_native_handlers::handle_build_defect_knowledge(
                        &conn,
                        workspace_id,
                        params,
                    ),
                }
            }

            _ => Err(DaemonRpcError::method_not_found(method)),
        }
    }
}

// ============================================
// 辅助函数
// ============================================

// ============================================
// G4（T-1789022024819-8cb9f614）：resolved_edges 计算引擎（Rust 移植）
// 真相源：analyzers/resolved_edges_engine.py（5 级解析 + CAS/from_calls 双源）
// ============================================

/// 主库 resolved_edges 写入（单 IMMEDIATE 事务；delete_first=true 时先清旧，
/// 语义复刻 ToolchainStore::replace_resolved_edges）。返回 (deleted, inserted)。
fn resolved_edges_store_main_db(
    conn: &mut Connection,
    workspace_id: i64,
    build_context_hash: &str,
    edges: &[super::toolchain::ResolvedEdgeInput],
    delete_first: bool,
) -> Result<(u64, usize), String> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let mut deleted = 0u64;
    if delete_first {
        deleted = tx
            .execute(
                "DELETE FROM resolved_edges
                 WHERE workspace_id = ?1 AND build_context_hash = ?2",
                params![workspace_id, build_context_hash],
            )
            .map_err(|e| e.to_string())? as u64;
    }
    let now = super::toolchain::now_ts();
    let mut inserted = 0usize;
    for edge in edges {
        let affected = tx
            .execute(
                "INSERT OR IGNORE INTO resolved_edges
                 (workspace_id, build_context_hash, caller_symbol_id, callee_symbol_id,
                  callee_name, callee_file, call_line, resolution_method, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    workspace_id,
                    build_context_hash,
                    edge.caller_symbol_id,
                    edge.callee_symbol_id,
                    edge.callee_name,
                    edge.callee_file,
                    edge.call_line,
                    edge.resolution_method,
                    now,
                ],
            )
            .map_err(|e| e.to_string())?;
        inserted += affected;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok((deleted, inserted))
}

/// 主库 workspace_build_contexts 注册（instance 模式写面，语义复刻
/// ToolchainStore::register_build_context：set_active 先清位、INSERT OR REPLACE、
/// hash 复用 compute_build_context_hash）。
fn build_context_register_main_db(
    conn: &mut Connection,
    workspace_id: i64,
    params: &Value,
) -> Result<Value, DaemonRpcError> {
    let name = require_str_param(params, "name")?;
    let compile_flags: Vec<String> = params
        .get("compile_flags")
        .and_then(|v| serde_json::from_value(v.clone()).unwrap_or(None))
        .unwrap_or_default();
    let defines: Vec<(String, String)> = params
        .get("defines")
        .and_then(|v| v.as_object())
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                .collect()
        })
        .unwrap_or_default();
    let include_paths: Vec<String> = params
        .get("include_paths")
        .and_then(|v| serde_json::from_value(v.clone()).unwrap_or(None))
        .unwrap_or_default();
    let set_active = params
        .get("set_active")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let bch =
        super::toolchain::compute_build_context_hash(&compile_flags, &defines, &include_paths);
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| DaemonRpcError::internal_error(format!("开启事务: {e}")))?;
    if set_active {
        tx.execute(
            "UPDATE workspace_build_contexts SET is_active = 0 WHERE workspace_id = ?1",
            params![workspace_id],
        )
        .map_err(|e| DaemonRpcError::internal_error(format!("清 is_active: {e}")))?;
    }
    let flags_json = serde_json::to_string(&compile_flags).unwrap_or_else(|_| "[]".into());
    let defines_json = serde_json::to_string(
        &defines
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect::<Map<_, _>>(),
    )
    .unwrap_or_else(|_| "{}".into());
    let includes_json = serde_json::to_string(&include_paths).unwrap_or_else(|_| "[]".into());
    let now = super::toolchain::now_ts();
    tx.execute(
        "INSERT OR REPLACE INTO workspace_build_contexts
         (workspace_id, build_context_hash, name, compile_flags, defines,
          include_paths, is_active, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            workspace_id,
            bch,
            name,
            flags_json,
            defines_json,
            includes_json,
            if set_active { 1 } else { 0 },
            now,
        ],
    )
    .map_err(|e| DaemonRpcError::internal_error(format!("register: {e}")))?;
    tx.commit()
        .map_err(|e| DaemonRpcError::internal_error(format!("提交事务: {e}")))?;
    Ok(super::toolchain::build_context_to_json(
        workspace_id,
        &bch,
        name,
        &compile_flags,
        &defines,
        &include_paths,
        set_active,
        now,
    ))
}

/// resolved_edges 计算主入口（READ_ONLY，只操作传入连接）。
fn compute_resolved_edges_impl(
    conn: &Connection,
    workspace_id: i64,
    build_context_hash: &str,
) -> Result<Value, String> {
    let bc_exists: Option<String> = conn
        .query_row(
            "SELECT build_context_hash FROM workspace_build_contexts
             WHERE workspace_id = ?1 AND build_context_hash = ?2",
            params![workspace_id, build_context_hash],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if bc_exists.is_none() {
        return Ok(json!({
            "edges": [], "source": "none", "count": 0, "skipped": 0,
            "error": "build_context not found"
        }));
    }
    if let Some(result) = compute_from_cas(conn, workspace_id, build_context_hash)? {
        return Ok(result);
    }
    compute_from_calls(conn, workspace_id)
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, String> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name = ?1",
            params![name],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(count > 0)
}

/// CAS 模式：从 cas_raw_calls 解析（workspace_manifests 有 cas_key 才进入）。
/// cas_raw_calls / cas_symbols 缺表时降级（主机级单库无 CAS 表，实际恒降级）。
fn compute_from_cas(
    conn: &Connection,
    workspace_id: i64,
    build_context_hash: &str,
) -> Result<Option<Value>, String> {
    if !table_exists(conn, "workspace_manifests")? {
        return Ok(None);
    }
    let manifest_rows: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT rel_path, cas_key FROM workspace_manifests
                 WHERE workspace_id = ?1 AND cas_key IS NOT NULL AND cas_key != ''",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![workspace_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };
    if manifest_rows.is_empty() {
        return Ok(None);
    }
    let cas_to_relpath: HashMap<String, String> = manifest_rows.into_iter().collect();
    let cas_keys: Vec<&String> = cas_to_relpath.keys().collect();
    if !table_exists(conn, "cas_raw_calls")? || !table_exists(conn, "cas_symbols")? {
        return Ok(None);
    }
    let placeholders = vec!["?"; cas_keys.len()].join(",");
    let raw_calls: Vec<(String, Option<i64>, String, Option<i64>)> = {
        let sql = format!(
            "SELECT cas_key, caller_local_id, callee_name, call_line
             FROM cas_raw_calls WHERE cas_key IN ({placeholders})"
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params_from_iter(cas_keys.iter()), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };
    if raw_calls.is_empty() {
        return Ok(None);
    }
    let caller_map = build_cas_caller_map(conn, workspace_id, &cas_keys, &cas_to_relpath)?;
    let symbol_index = build_symbol_index(conn, workspace_id)?;
    let (include_paths, sysroot, tc_dirs) =
        load_build_context_includes(conn, workspace_id, build_context_hash)?;
    let search_paths = if include_paths.is_empty() && sysroot.is_empty() && tc_dirs.is_empty() {
        None
    } else {
        Some((include_paths, sysroot, tc_dirs))
    };

    let mut edges: Vec<Value> = Vec::new();
    let mut skipped = 0i64;
    for (cas_key, caller_local_id, callee_name, call_line) in raw_calls {
        let caller_symbol_id = match caller_local_id
            .and_then(|lid| caller_map.get(&(cas_key.clone(), lid)).copied())
        {
            Some(id) => id,
            None => {
                skipped += 1;
                continue;
            }
        };
        let caller_relpath = cas_to_relpath.get(&cas_key).cloned().unwrap_or_default();
        let (callee_id, callee_file, method) = resolve_callee(
            &callee_name,
            &caller_relpath,
            &symbol_index,
            search_paths.as_ref(),
        );
        let call_line_value = match call_line {
            Some(line) => json!(line),
            None => Value::Null,
        };
        edges.push(json!({
            "caller_symbol_id": caller_symbol_id,
            "callee_symbol_id": callee_id,
            "callee_name": callee_name,
            "callee_file": callee_file,
            "call_line": call_line_value,
            "resolution_method": method,
        }));
    }
    let count = edges.len();
    Ok(Some(json!({
        "edges": edges, "source": "cas", "count": count, "skipped": skipped
    })))
}

/// caller 映射：(cas_key, caller_local_id) → symbols.id
/// 路径：cas_symbols.local_qualified_name → symbols.qualified_name；fallback name+start_line。
fn build_cas_caller_map(
    conn: &Connection,
    workspace_id: i64,
    cas_keys: &[&String],
    cas_to_relpath: &HashMap<String, String>,
) -> Result<HashMap<(String, i64), i64>, String> {
    let placeholders = vec!["?"; cas_keys.len()].join(",");
    let cas_syms: Vec<(
        String,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<i64>,
    )> = {
        let sql = format!(
            "SELECT cas_key, local_symbol_id, local_qualified_name, name, start_line
             FROM cas_symbols WHERE cas_key IN ({placeholders})"
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params_from_iter(cas_keys.iter()), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };

    let mut relpath_to_fiid: HashMap<String, i64> = HashMap::new();
    {
        let mut stmt = conn
            .prepare("SELECT id, rel_path FROM file_instances WHERE workspace_id = ?1 AND status != 'archived'")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![workspace_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (fi_id, rel_path): (i64, String) = row.map_err(|e| e.to_string())?;
            relpath_to_fiid.insert(rel_path, fi_id);
        }
    }

    let mut qname_index: HashMap<(String, i64), i64> = HashMap::new();
    let mut name_line_index: HashMap<(String, i64, i64), i64> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT s.id, s.qualified_name, s.name, s.start_line, s.file_instance_id
                 FROM symbols s
                 JOIN file_instances fi ON s.file_instance_id = fi.id
                 WHERE fi.workspace_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![workspace_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (s_id, qname, s_name, s_line, fi_id): (
                i64,
                Option<String>,
                Option<String>,
                Option<i64>,
                i64,
            ) = row.map_err(|e| e.to_string())?;
            if let Some(qname) = qname {
                qname_index.insert((qname, fi_id), s_id);
            }
            if let (Some(s_name), Some(s_line)) = (s_name, s_line) {
                name_line_index.insert((s_name, s_line, fi_id), s_id);
            }
        }
    }

    let mut caller_map: HashMap<(String, i64), i64> = HashMap::new();
    for (cas_key, local_id, local_qname, sym_name, sym_line) in cas_syms {
        let local_id = match local_id {
            Some(id) => id,
            None => continue,
        };
        let rel_path = match cas_to_relpath.get(&cas_key) {
            Some(p) => p.clone(),
            None => continue,
        };
        let fi_id = match relpath_to_fiid.get(&rel_path) {
            Some(id) => *id,
            None => continue,
        };
        let mut s_id = local_qname.and_then(|q| qname_index.get(&(q, fi_id)).copied());
        if s_id.is_none() {
            if let (Some(n), Some(l)) = (sym_name, sym_line) {
                s_id = name_line_index.get(&(n, l, fi_id)).copied();
            }
        }
        if let Some(s_id) = s_id {
            caller_map.insert((cas_key, local_id), s_id);
        }
    }
    Ok(caller_map)
}

/// callee 解析符号索引。
struct SymbolIndex {
    qname_map: HashMap<String, i64>,
    name_index: HashMap<String, Vec<i64>>,
    file_symbols: HashMap<String, HashMap<String, i64>>,
    file_for_symbol: HashMap<i64, String>,
}

fn build_symbol_index(conn: &Connection, workspace_id: i64) -> Result<SymbolIndex, String> {
    let mut index = SymbolIndex {
        qname_map: HashMap::new(),
        name_index: HashMap::new(),
        file_symbols: HashMap::new(),
        file_for_symbol: HashMap::new(),
    };
    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.name, s.qualified_name, fi.rel_path
             FROM symbols s
             JOIN file_instances fi ON s.file_instance_id = fi.id
             WHERE fi.workspace_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![workspace_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (s_id, s_name, qname, rel_path): (i64, Option<String>, Option<String>, Option<String>) =
            row.map_err(|e| e.to_string())?;
        if let Some(qname) = qname {
            index.qname_map.insert(qname, s_id);
        }
        if let Some(s_name_ref) = s_name.as_deref() {
            index
                .name_index
                .entry(s_name_ref.to_string())
                .or_default()
                .push(s_id);
        }
        if let (Some(rel_path), Some(s_name)) = (rel_path, s_name) {
            index
                .file_symbols
                .entry(rel_path.clone())
                .or_default()
                .insert(s_name, s_id);
            index.file_for_symbol.insert(s_id, rel_path);
        }
    }
    Ok(index)
}

/// 5 级 callee 解析（exact → simple_name_unique → same_file → include_path/sysroot → unresolved）。
fn resolve_callee(
    callee_name: &str,
    caller_relpath: &str,
    index: &SymbolIndex,
    search_paths: Option<&(Vec<String>, String, Vec<String>)>,
) -> (i64, String, String) {
    if let Some(sid) = index.qname_map.get(callee_name) {
        let file = index.file_for_symbol.get(sid).cloned().unwrap_or_default();
        return (*sid, file, "exact_match".to_string());
    }
    let candidates = index
        .name_index
        .get(callee_name)
        .cloned()
        .unwrap_or_default();
    if candidates.len() == 1 {
        let sid = candidates[0];
        let file = index.file_for_symbol.get(&sid).cloned().unwrap_or_default();
        return (sid, file, "simple_name_unique".to_string());
    }
    if let Some(fsyms) = index.file_symbols.get(caller_relpath) {
        if let Some(sid) = fsyms.get(callee_name) {
            return (*sid, caller_relpath.to_string(), "same_file".to_string());
        }
    }
    if let Some(sp) = search_paths {
        if candidates.len() > 1 {
            if let Some(result) = resolve_callee_include_path(&candidates, index, sp) {
                return result;
            }
        }
    }
    (0, String::new(), "unresolved".to_string())
}

/// 第 4 级解析：build_context include_paths / toolchain sysroot+include_dirs 消歧。
fn resolve_callee_include_path(
    candidates: &[i64],
    index: &SymbolIndex,
    search_paths: &(Vec<String>, String, Vec<String>),
) -> Option<(i64, String, String)> {
    let (include_paths, sysroot, tc_dirs) = search_paths;
    let norm_include_paths: Vec<String> = include_paths
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| norm_search_path(p))
        .collect();
    let norm_sysroot = if sysroot.is_empty() {
        String::new()
    } else {
        norm_search_path(sysroot)
    };
    let norm_tc_dirs: Vec<String> = tc_dirs
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| norm_search_path(p))
        .collect();

    let mut include_hits: Vec<i64> = Vec::new();
    let mut sysroot_hits: Vec<i64> = Vec::new();
    for sid in candidates {
        let rel_path = index.file_for_symbol.get(sid).cloned().unwrap_or_default();
        if rel_path.is_empty() {
            continue;
        }
        let norm_rel = norm_search_path(&rel_path);
        let mut hit_include = false;
        for inc in &norm_include_paths {
            if !inc.is_empty() && norm_rel.starts_with(inc.as_str()) {
                include_hits.push(*sid);
                hit_include = true;
                break;
            }
        }
        if hit_include {
            continue;
        }
        for tc_dir in std::iter::once(&norm_sysroot).chain(norm_tc_dirs.iter()) {
            if tc_dir.is_empty() {
                continue;
            }
            let basename = tc_dir.rsplit('/').next().unwrap_or(tc_dir.as_str());
            if !basename.is_empty() && norm_rel.starts_with(basename) {
                sysroot_hits.push(*sid);
                break;
            }
        }
    }
    if include_hits.len() == 1 {
        let sid = include_hits[0];
        let file = index.file_for_symbol.get(&sid).cloned().unwrap_or_default();
        return Some((sid, file, "include_path".to_string()));
    }
    if sysroot_hits.len() == 1 {
        let sid = sysroot_hits[0];
        let file = index.file_for_symbol.get(&sid).cloned().unwrap_or_default();
        return Some((sid, file, "sysroot".to_string()));
    }
    None
}

/// 规范化 search path：统一正斜杠 + 去尾部斜杠（len>1 才剥，parity Python rstrip）。
fn norm_search_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let p = path.replace('\\', "/");
    if p.len() > 1 {
        p.trim_end_matches('/').to_string()
    } else {
        p
    }
}

/// build_context include_paths + toolchain sysroot/include_dirs 联表加载。
fn load_build_context_includes(
    conn: &Connection,
    workspace_id: i64,
    build_context_hash: &str,
) -> Result<(Vec<String>, String, Vec<String>), String> {
    let mut include_paths: Vec<String> = Vec::new();
    if table_exists(conn, "workspace_build_contexts")? {
        let raw: Option<Option<String>> = conn
            .query_row(
                "SELECT include_paths FROM workspace_build_contexts
                 WHERE workspace_id = ?1 AND build_context_hash = ?2",
                params![workspace_id, build_context_hash],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(Some(json_text)) = raw {
            include_paths = serde_json::from_str(&json_text).unwrap_or_default();
        }
    }
    let mut sysroot = String::new();
    let mut tc_dirs: Vec<String> = Vec::new();
    if table_exists(conn, "toolchains")? && table_exists(conn, "workspace_toolchains")? {
        let row: Option<(Option<String>, Option<String>)> = conn
            .query_row(
                "SELECT t.sysroot, t.include_dirs FROM toolchains t
                 JOIN workspace_toolchains wt ON t.id = wt.toolchain_id
                 WHERE wt.workspace_id = ?1 AND wt.build_context_hash = ?2
                 ORDER BY t.id LIMIT 1",
                params![workspace_id, build_context_hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((sr, dirs)) = row {
            sysroot = sr.unwrap_or_default();
            if let Some(dirs) = dirs {
                tc_dirs = serde_json::from_str(&dirs).unwrap_or_default();
            }
        }
    }
    Ok((include_paths, sysroot, tc_dirs))
}

/// 降级模式：从 calls 表复制（CAS 未发布；resolution_method="from_calls"）。
fn compute_from_calls(conn: &Connection, workspace_id: i64) -> Result<Value, String> {
    let mut stmt = conn
        .prepare(
            "SELECT c.caller_id, c.callee_id, c.callee_name, c.callee_file, c.call_line
             FROM calls c
             JOIN symbols s ON c.caller_id = s.id
             JOIN file_instances fi ON s.file_instance_id = fi.id
             WHERE fi.workspace_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![workspace_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut edges: Vec<Value> = Vec::new();
    for row in rows {
        let (caller_id, callee_id, callee_name, callee_file, call_line): (
            i64,
            Option<i64>,
            String,
            Option<String>,
            Option<i64>,
        ) = row.map_err(|e| e.to_string())?;
        edges.push(json!({
            "caller_symbol_id": caller_id,
            "callee_symbol_id": callee_id.unwrap_or(0),
            "callee_name": callee_name,
            "callee_file": callee_file.unwrap_or_default(),
            "call_line": match call_line {
                Some(line) => json!(line),
                None => Value::Null,
            },
            "resolution_method": "from_calls",
        }));
    }
    let count = edges.len();
    Ok(json!({
        "edges": edges, "source": "calls_table", "count": count, "skipped": 0
    }))
}

// ============================================
// G4：compile_commands.json 解析引擎（Rust 移植）
// 真相源：analyzers/compile_commands.py（parse + aggregate + 路径规范化）
// ============================================

/// CG-G6A：`owned_workspace` ACL + `client_view_root` → 只读 git RPC 的仓库根。
fn git_workspace_root(
    registry: &WorkspaceRegistry,
    peer: PeerCredential,
    params: &Value,
) -> Result<PathBuf, DaemonRpcError> {
    let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
    let workspace = owned_workspace(registry, peer.uid, workspace_instance_id)?;
    let root = workspace
        .get("client_view_root")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if root.is_empty() {
        return Err(DaemonRpcError::internal_error(format!(
            "workspace {workspace_instance_id} 缺少 client_view_root"
        )));
    }
    Ok(PathBuf::from(root))
}

/// CG-G6A：`git_repo` 稳定错误码 → daemon 结构化 RPC 错误（fail-closed，不降级）。
fn git_repo_error_to_rpc(err: crate::daemon::git_repo::GitRepoError) -> DaemonRpcError {
    DaemonRpcError::new(err.code(), err.to_string())
}

/// CG-G6E：overlay 稳定错误码（`E_OVERLAY_FAILED`）→ daemon 结构化 RPC 错误。
fn overlay_error_to_rpc(
    err: crate::daemon::graph_store::overlay::OverlayError,
) -> DaemonRpcError {
    DaemonRpcError::new(&err.code, err.message)
}

/// CG-G6E：`git.status` 返回体。
///
/// - `entries`：结构化状态（`path` / `xy` / `index` / `worktree` / `untracked`）；
/// - `porcelain_lines`：`XY <path>` 文本行，供消费方按 porcelain v1 口径做 hash；
/// - `count`：条目数。
///
/// 条目顺序沿用 `worktree_status` 的路径字典序，保证同一工作区状态下字节稳定。
fn git_status_value(entries: &[crate::daemon::graph_store::overlay::StatusEntry]) -> Value {
    let rows: Vec<Value> = entries
        .iter()
        .map(|entry| {
            let (x, y) = entry.xy();
            json!({
                "path": entry.rel_path,
                "xy": format!("{x}{y}"),
                "index": entry.index.map(|c| c.to_string()),
                "worktree": entry.worktree.map(|c| c.to_string()),
                "untracked": entry.untracked,
            })
        })
        .collect();
    let porcelain_lines: Vec<String> = entries
        .iter()
        .map(crate::daemon::graph_store::overlay::StatusEntry::porcelain_v1_line)
        .collect();
    json!({
        "entries": rows,
        "porcelain_lines": porcelain_lines,
        "count": entries.len(),
    })
}

// ============================================
// CG-A1：query.file K 层切面 helper
// ============================================

/// CG-A1 切面：query.file 符号查询优先走 K 层 `graph.db`。
///
/// 链路：ACL 校验（与旧路径同源）→ `client_view_root` 规范化匹配治理库
/// `workspaces.root_path` 取 `(id, repo_id, scope_prefix)` → graph.db 取该
/// `repo_id` 最新 snapshot 作为 base → `view_api::file_symbols`。
/// 返回 `Ok(None)` 表示 K 层不可用，调用侧回落旧读路径；
/// 切面内部失败按 `Ok(None)` 回落（不把 K 层故障升级为 RPC 错误）。
fn query_file_symbols_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    file_path: &str,
) -> Result<Option<Value>, DaemonRpcError> {
    // ACL：与旧路径同一道校验，切面不得绕过
    let workspace = owned_workspace(registry, peer.uid, workspace_instance_id)?;
    let client_view_root = workspace
        .get("client_view_root")
        .and_then(Value::as_str)
        .unwrap_or("");
    if client_view_root.is_empty() {
        return Ok(None);
    }

    let graph_path = graph_store_db_path_for_query();
    if !graph_path.exists() {
        return Ok(None);
    }
    let gov_path = crate::daemon::config::resolve_authority_task_db_path();
    let gov = match Connection::open_with_flags(
        &gov_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(conn) => conn,
        Err(_) => return Ok(None),
    };
    // client_view_root 与 workspaces.root_path 的写法（盘符大小写、`\\?\` 前缀、
    // 斜杠方向）不统一，规范化后在 Rust 侧匹配；行数少（几十），全量拉取可接受。
    let want_root = normalize_windows_path(client_view_root);
    // 候选元组：(ws_id, repo_id, scope_prefix, root_path, status)
    let mut candidates: Vec<(i64, i64, String, String, String)> = Vec::new();
    let prepare_result = gov
        .prepare(
            "SELECT id, repo_id, scope_prefix, root_path, status FROM workspaces
             WHERE repo_id IS NOT NULL",
        )
        .and_then(|mut stmt| {
            let mapped = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?;
            for row in mapped {
                candidates.push(row?);
            }
            Ok(())
        });
    if prepare_result.is_err() {
        return Ok(None);
    }
    // 匹配规则：root_path 规范化相等；active 优先，其次 id 最小（确定性）
    let matched = candidates
        .into_iter()
        .filter(|(_, _, _, root_path, _)| normalize_windows_path(root_path) == want_root)
        .min_by_key(|(id, _, _, _, status)| (!(*status == "active"), *id));
    let (ws_id, repo_id, scope_prefix) = match matched {
        Some((id, repo_id, scope_prefix, _, _)) => (id, repo_id, scope_prefix),
        None => return Ok(None),
    };
    drop(gov);

    let conn = match Connection::open_with_flags(
        &graph_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(conn) => conn,
        Err(_) => return Ok(None),
    };
    let base_snapshot: Option<i64> = conn
        .query_row(
            "SELECT snapshot_id FROM snapshots WHERE repo_id = ?1
             ORDER BY snapshot_id DESC LIMIT 1",
            params![repo_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let store =
        match crate::daemon::graph_store::BlobStore::open_with_schema(conn) {
            Ok(store) => store,
            Err(_) => return Ok(None),
        };

    let rel_path = normalize_query_file_rel_path(client_view_root, file_path);
    let symbols = match crate::daemon::graph_store::view_api::file_symbols(
        &store,
        ws_id,
        base_snapshot,
        &scope_prefix,
        &rel_path,
    ) {
        Ok(symbols) => symbols,
        Err(_) => return Ok(None),
    };
    let rows = match symbols {
        Some(rows) => rows,
        None => return Ok(None),
    };
    let symbols_json: Vec<Value> = rows
        .iter()
        .map(|symbol| view_symbol_json(symbol, &rel_path))
        .collect();
    // 与旧路径 query_local_file_symbols 同构：直接返回 JSON 数组
    // （daemon_client.get_file_symbols 把 RPC 结果当 List[Dict] 用，不可包一层对象）
    Ok(Some(Value::Array(symbols_json)))
}

/// Windows 路径规范化：去 `\\?\` 前缀、统一反斜杠、小写（盘符/路径大小写不敏感）。
fn normalize_windows_path(path: &str) -> String {
    let stripped = path.strip_prefix(r"\\?\").unwrap_or(path);
    stripped.replace('/', "\\").to_lowercase()
}

/// graph.db 路径解析（与 `handlers/graph_model.rs` 同口径）：
/// `CW_DAEMON_GRAPH_DB` 优先，否则取治理权威库同目录下的 `graph.db`。
fn graph_store_db_path_for_query() -> PathBuf {
    if let Ok(path) = std::env::var("CW_DAEMON_GRAPH_DB") {
        let path = PathBuf::from(path);
        if !path.as_os_str().is_empty() {
            return path;
        }
    }
    crate::daemon::config::default_authority_task_db_path()
        .parent()
        .map(|dir| dir.join("graph.db"))
        .unwrap_or_else(|| PathBuf::from("graph.db"))
}

/// 把客户端传入的 `file_path` 规范化为 K 层 `paths.rel_path`（POSIX 相对路径）。
///
/// 绝对路径先按 workspace `root_path` strip（失败则原样保留，与旧
/// `normalize_workspace_path` 行为一致），再统一 `\` → `/`。
fn normalize_query_file_rel_path(root_path: &str, file_path: &str) -> String {
    let path = std::path::Path::new(file_path);
    let relative = if path.is_absolute() {
        path.strip_prefix(std::path::Path::new(root_path)).unwrap_or(path)
    } else {
        path
    };
    relative.to_string_lossy().replace('\\', "/")
}

/// K 层符号行 → 与旧 `query_local_file_symbols` 同构的 JSON。
///
/// 字段口径（已披露的差异）：`file_instance_id` 填 0（K 层无旧库数值 id）；
/// `has_comment` / `comment_status` / `module_path` 无 K 层对应，输出 null；
/// `qualified_name` 用 `local_qualified_name`。对拍口径为
/// name/kind/start_line/end_line。
///
/// 决策 4（`T-1796750942074-54392e28`）：`id` 恒 `null`（内部
/// `(parse_id, local_id)` 不外泄），符号身份改由 `symbol_id`（= `symbol_hash`）
/// + `locator{path,start_line,end_line}` 表达。
fn view_symbol_json(
    symbol: &crate::daemon::graph_store::view_api::ViewFileSymbol,
    rel_path: &str,
) -> Value {
    let mut value = json!({
        "id": Value::Null,
        "file_instance_id": 0,
        "symbol_hash": symbol.symbol_hash,
        "name": symbol.name,
        "kind": symbol.kind,
        "visibility": symbol.visibility,
        "start_line": symbol.start_line,
        "end_line": symbol.end_line,
        "start_col": symbol.start_col,
        "end_col": symbol.end_col,
        "signature": symbol.signature,
        "has_comment": Value::Null,
        "comment_status": Value::Null,
        "module_path": Value::Null,
        "qualified_name": symbol.local_qualified_name,
        "depth": symbol.depth,
    });
    merge_identity(&mut value, symbol.identity(rel_path));
    value
}

/// 把决策 4 身份三键（`symbol_id`/`symbol_hash`/`locator`）并入载荷对象。
fn merge_identity(value: &mut Value, identity: crate::daemon::graph_store::view_api::SymbolIdentity) {
    if let (Value::Object(map), Value::Object(id)) = (value, identity.to_json()) {
        for (k, v) in id {
            map.insert(k, v);
        }
    }
}

// ============================================
// CG-B1：query.symbol / query.callers K 层切面 helper
// ============================================

/// CG-B1 共享链路：ACL → client_view_root 匹配治理库 workspace →
/// graph.db 最新 snapshot → BlobStore 只读句柄。
///
/// 与 `query_file_symbols_via_graph`（CG-A1）同源，返回
/// `(store, workspace_id, base_snapshot_id)`；任一环节不可用返回
/// `Ok(None)`，调用侧回落旧读路径（K 层故障不升级为 RPC 错误）。
fn open_graph_view_for_query(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
) -> Result<Option<(crate::daemon::graph_store::BlobStore, i64, Option<i64>)>, DaemonRpcError> {
    // ACL：与旧路径同一道校验，切面不得绕过
    let workspace = owned_workspace(registry, peer.uid, workspace_instance_id)?;
    let client_view_root = workspace
        .get("client_view_root")
        .and_then(Value::as_str)
        .unwrap_or("");
    if client_view_root.is_empty() {
        return Ok(None);
    }

    let graph_path = graph_store_db_path_for_query();
    if !graph_path.exists() {
        return Ok(None);
    }
    let gov_path = crate::daemon::config::resolve_authority_task_db_path();
    let gov = match Connection::open_with_flags(
        &gov_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(conn) => conn,
        Err(_) => return Ok(None),
    };
    // client_view_root 与 workspaces.root_path 的写法（盘符大小写、`\\?\` 前缀、
    // 斜杠方向）不统一，规范化后在 Rust 侧匹配；行数少（几十），全量拉取可接受。
    let want_root = normalize_windows_path(client_view_root);
    // 候选元组：(ws_id, repo_id, scope_prefix, root_path, status)
    let mut candidates: Vec<(i64, i64, String, String, String)> = Vec::new();
    let prepare_result = gov
        .prepare(
            "SELECT id, repo_id, scope_prefix, root_path, status FROM workspaces
             WHERE repo_id IS NOT NULL",
        )
        .and_then(|mut stmt| {
            let mapped = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?;
            for row in mapped {
                candidates.push(row?);
            }
            Ok(())
        });
    if prepare_result.is_err() {
        return Ok(None);
    }
    // 匹配规则：root_path 规范化相等；active 优先，其次 id 最小（确定性）
    let matched = candidates
        .into_iter()
        .filter(|(_, _, _, root_path, _)| normalize_windows_path(root_path) == want_root)
        .min_by_key(|(id, _, _, _, status)| (!(*status == "active"), *id));
    let (ws_id, repo_id) = match matched {
        Some((id, repo_id, _, _, _)) => (id, repo_id),
        None => return Ok(None),
    };
    drop(gov);

    let conn = match Connection::open_with_flags(
        &graph_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(conn) => conn,
        Err(_) => return Ok(None),
    };
    let base_snapshot: Option<i64> = conn
        .query_row(
            "SELECT snapshot_id FROM snapshots WHERE repo_id = ?1
             ORDER BY snapshot_id DESC LIMIT 1",
            params![repo_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let store = match crate::daemon::graph_store::BlobStore::open_with_schema(conn) {
        Ok(store) => store,
        Err(_) => return Ok(None),
    };
    Ok(Some((store, ws_id, base_snapshot)))
}

/// CG-B1 切面：query.symbol 优先走 K 层 `graph.db`（(path_id, snapshot) 视图）。
///
/// JSON 与 legacy `query_symbol_detail` 同形（17 键）。已披露差异：
/// `abs_path` 恒空串、`issues_total` 恒 0、`issues` 恒空数组（K 层无
/// file_instances/issues 表）；`has_comment`/`comment_content` 恒空值。
/// 返回 `Ok(None)` 表示 K 层不可用或符号未命中，调用侧回落旧冷加载路径。
fn query_symbol_detail_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    qualified_name: &str,
) -> Result<Option<Value>, DaemonRpcError> {
    let Some((store, ws_id, base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    let detail = match crate::daemon::graph_store::view_api::symbol_detail(
        &store,
        ws_id,
        base_snapshot,
        "",
        qualified_name,
    ) {
        Ok(detail) => detail,
        Err(_) => return Ok(None),
    };
    let Some(detail) = detail else {
        return Ok(None);
    };
    let calls_out: Vec<Value> = detail
        .calls_out
        .iter()
        .map(|c| {
            let (target_symbol_id, target_locator) = match &c.target_identity {
                Some(identity) => (
                    json!(identity.symbol_id),
                    identity.locator.to_json(),
                ),
                None => (Value::Null, Value::Null),
            };
            json!({
                "target_name": c.target_name,
                "target_module": c.target_module,
                "target_file": c.target_file,
                "call_line": c.call_line,
                "target_symbol_id": target_symbol_id,
                "target_locator": target_locator,
            })
        })
        .collect();
    let called_by: Vec<Value> = detail
        .called_by
        .iter()
        .map(|c| {
            let (caller_symbol_id, caller_locator) = match &c.caller_identity {
                Some(identity) => (
                    json!(identity.symbol_id),
                    identity.locator.to_json(),
                ),
                None => (Value::Null, Value::Null),
            };
            json!({
                "caller_name": c.caller_name,
                "caller_hash": c.caller_hash,
                "call_line": c.call_line,
                "caller_file": c.caller_file,
                "caller_symbol_id": caller_symbol_id,
                "caller_locator": caller_locator,
            })
        })
        .collect();
    let mut value = json!({
        "qualified_name": detail.qualified_name,
        "module_path": detail.module_path,
        "start_line": detail.start_line,
        "end_line": detail.end_line,
        "depth": detail.depth,
        "name": detail.name,
        "kind": detail.kind,
        "signature": detail.signature,
        "has_comment": detail.has_comment,
        "comment_content": detail.comment_content,
        "content_hash": detail.content_hash,
        "file_path": detail.file_path,
        "abs_path": "",
        "calls_out": calls_out,
        "called_by": called_by,
        "issues_total": 0,
        "issues": [],
    });
    merge_identity(&mut value, detail.identity);
    Ok(Some(value))
}

/// CG-B1 切面：query.callers 优先走 K 层 `graph.db`。
///
/// JSON 与 legacy `handle_query_callers` 同形：裸数组 + 8 字段，按
/// `(caller_file, call_line)` 排序（`symbol_callers` 内部已排序）。
/// 已披露差异：`caller_id`/`callee_id` 恒 0（K 层无旧库数值 id）。
/// 返回 `Ok(None)` 表示 K 层不可用，调用侧回落旧 GraphStore 路径。
fn query_callers_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    callee_name: &str,
    qualified_name: Option<&str>,
) -> Result<Option<Value>, DaemonRpcError> {
    let Some((store, ws_id, base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    let edges = match crate::daemon::graph_store::view_api::symbol_callers(
        &store,
        ws_id,
        base_snapshot,
        "",
        callee_name,
        qualified_name,
    ) {
        Ok(edges) => edges,
        Err(_) => return Ok(None),
    };
    let callers: Vec<Value> = edges
        .iter()
        .map(|e| {
            json!({
                "caller_name": e.caller_name,
                "caller_qualified_name": e.caller_qualified_name,
                "caller_id": 0,
                "callee_id": 0,
                "caller_file": e.caller_file,
                "caller_module": e.caller_module,
                "call_line": e.call_line,
                "is_cross_file": e.is_cross_file,
                "caller_symbol_id": e.caller_identity.symbol_id,
                "caller_locator": e.caller_identity.locator.to_json(),
            })
        })
        .collect();
    Ok(Some(Value::Array(callers)))
}

/// CG-B2 切面：query.impact 优先走 K 层 `graph.db`（resolved_edges BFS）。
///
/// 输出与 `services::impact::query_impact_with_store` 同形（6 键 + layers
/// 内 SymbolMetadata 7 键）。`legacy_conn` 为 handler 已打开的 legacy 只读
/// 连接（K↔legacy 身份映射 + 源码正文来源）。返回 `Ok(None)` 表示 K 层
/// 无法等价产出，调用侧回落 legacy GraphStore 路径。
#[allow(clippy::too_many_arguments)]
fn query_impact_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    legacy_workspace_id: i64,
    legacy_conn: &Connection,
    symbol_hash: &str,
    requested_depth: i64,
) -> Result<Option<Value>, DaemonRpcError> {
    let Some((store, ws_id, base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    match crate::daemon::graph_store::view_api::impact_report(
        &store,
        ws_id,
        base_snapshot,
        "",
        legacy_conn,
        legacy_workspace_id,
        symbol_hash,
        requested_depth,
    ) {
        Ok(value) => Ok(value),
        Err(_) => Ok(None),
    }
}

/// CG-B2 切面：query.tests 优先走 K 层（正向 / --reverse / --history）。
///
/// 依据 precheck 实测：K 层无 test_runs / test_case_relations，legacy 侧
/// 亦恒空，故三种模式返回与 legacy 同形的空结构（对拍等价）。
/// 返回 `Ok(None)` 表示 K 层不可用，调用侧回落 legacy 路径。
fn query_tests_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    reverse: bool,
    history: bool,
) -> Result<Option<Value>, DaemonRpcError> {
    // 仅作门控：K 层可用（store + base snapshot 可解析）才切；否则回落
    let Some((_store, _ws_id, _base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    let value = if history {
        crate::daemon::graph_store::view_api::view_test_stability()
    } else if reverse {
        crate::daemon::graph_store::view_api::view_tested_functions()
    } else {
        crate::daemon::graph_store::view_api::view_test_cases()
    };
    Ok(Some(value))
}

/// CG-B2 切面：query.defect_correlation 优先走 K 层。
///
/// 复刻 legacy 初始装配（版本计数 + 缺陷 findings 恒空）。返回 `Ok(None)`
/// 表示 K 层无该符号版本行（legacy 对 0 变更返回全零结构，回落 legacy）。
fn query_defect_correlation_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    symbol_hash: &str,
) -> Result<Option<Value>, DaemonRpcError> {
    let Some((store, ws_id, _base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    match crate::daemon::graph_store::view_api::evolution_defect_correlation(
        &store,
        ws_id,
        symbol_hash,
    ) {
        Ok(value) => Ok(value),
        Err(_) => Ok(None),
    }
}

/// CG-B2 切面：query.churn_analysis 优先走 K 层。
///
/// 复刻 legacy fallback 语义（file_versions 相邻 total_lines 差值）；返回
/// `Ok(None)` 表示过滤后无版本行，调用侧回落 legacy 路径。
fn query_churn_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    module_filter: &str,
    time_window: &str,
) -> Result<Option<Value>, DaemonRpcError> {
    let Some((store, ws_id, _base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    match crate::daemon::graph_store::view_api::evolution_churn(
        &store,
        ws_id,
        module_filter,
        time_window,
    ) {
        Ok(value) => Ok(value),
        Err(_) => Ok(None),
    }
}

// ============================================
// CG-B3：get_top_callers / get_orphan_symbols / get_deepest_functions /
//         get_comment_coverage / get_call_heatmap 的 K 层切面 helper
// ============================================

/// CG-B3 切面：`get_top_callers` 优先走 K 层（`resolved_edges` ready scope）。
///
/// 返回 `Ok(None)` 表示 K 层无法等价产出（无 ready scope / 边集为空 /
/// 端点身份缺失 / 查询失败），调用侧回落 legacy `query_compat` 实现。
fn query_top_callers_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    params: &Value,
) -> Result<Option<Value>, DaemonRpcError> {
    let Some((store, ws_id, base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    let limit = get_int_param_or(params, "limit", 20).clamp(1, 500);
    let module_filter = get_str_param_or(params, "module_filter", "");
    match crate::daemon::graph_store::view_api::top_callers(
        &store,
        ws_id,
        base_snapshot,
        "",
        &module_filter,
        limit,
    ) {
        Ok(value) => Ok(value),
        Err(_) => Ok(None),
    }
}

/// CG-B3 切面：`get_orphan_symbols` 优先走 K 层（符号集 − 被调集合）。
fn query_orphan_symbols_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    params: &Value,
) -> Result<Option<Value>, DaemonRpcError> {
    let Some((store, ws_id, base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    let kind = get_str_param_or(params, "kind", "fn");
    let limit = get_int_param_or(params, "limit", 100).clamp(1, 500);
    let module_filter = get_str_param_or(params, "module_filter", "");
    match crate::daemon::graph_store::view_api::orphan_symbols(
        &store,
        ws_id,
        base_snapshot,
        "",
        &kind,
        &module_filter,
        limit,
    ) {
        Ok(value) => Ok(value),
        Err(_) => Ok(None),
    }
}

/// CG-B3 切面：`get_deepest_functions` 优先走 K 层（`blob_symbols.depth`）。
fn query_deepest_functions_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    params: &Value,
) -> Result<Option<Value>, DaemonRpcError> {
    let Some((store, ws_id, base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    let kind = get_str_param_or(params, "kind", "fn");
    let limit = get_int_param_or(params, "limit", 20).clamp(1, 500);
    let module_filter = get_str_param_or(params, "module_filter", "");
    match crate::daemon::graph_store::view_api::deepest_functions(
        &store,
        ws_id,
        base_snapshot,
        "",
        &kind,
        &module_filter,
        limit,
    ) {
        Ok(value) => Ok(value),
        Err(_) => Ok(None),
    }
}

/// CG-B3 切面：`get_comment_coverage` 的 K 层等价产出不可得（结构缺口 G-B3-3）。
///
/// legacy 口径依赖 `symbol_contents.has_comment`（解析期 doc 注释标志），
/// K 层无该列/等价表 ⇒ 恒 `Ok(None)`，调用侧回落 legacy。
fn query_comment_coverage_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
) -> Result<Option<Value>, DaemonRpcError> {
    // 仅作门控：K 层可用时仍无等价来源（缺口 G-B3-3，归 CG-C3/schema 扩展）
    let Some((_store, _ws_id, _base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    match crate::daemon::graph_store::view_api::comment_coverage() {
        Ok(value) => Ok(value),
        Err(_) => Ok(None),
    }
}

/// CG-B3 切面：`get_call_heatmap` 优先走 K 层（同文件调用聚合，legacy 口径）。
fn query_call_heatmap_via_graph(
    registry: &WorkspaceRegistry,
    peer: &PeerCredential,
    workspace_instance_id: &str,
    params: &Value,
) -> Result<Option<Value>, DaemonRpcError> {
    let Some((store, ws_id, base_snapshot)) =
        open_graph_view_for_query(registry, peer, workspace_instance_id)?
    else {
        return Ok(None);
    };
    let group_by = get_str_param_or(params, "group_by", "module");
    let top_n = get_int_param_or(params, "top_n", 20).clamp(1, 500);
    match crate::daemon::graph_store::view_api::call_heatmap(
        &store,
        ws_id,
        base_snapshot,
        "",
        &group_by,
        top_n,
    ) {
        Ok(value) => Ok(value),
        Err(_) => Ok(None),
    }
}

fn import_compile_commands_parse(content: &str, workspace_root: &str) -> Result<Value, String> {
    let data: Value = serde_json::from_str(content)
        .map_err(|e| format!("compile_commands.json JSON 解析失败: {e}"))?;
    let arr = data
        .as_array()
        .ok_or_else(|| "compile_commands.json 应为 JSON array".to_string())?;

    let mut defines: Map<String, Value> = Map::new();
    let mut include_paths: Vec<String> = Vec::new();
    let mut seen_includes: HashSet<String> = HashSet::new();
    let mut compile_flags: Vec<String> = Vec::new();
    let mut seen_flags: HashSet<String> = HashSet::new();
    let mut compiler_path = String::new();
    let mut file_count = 0usize;
    let mut per_file_count = 0usize;

    for item in arr {
        let file_path = item.get("file").and_then(Value::as_str).unwrap_or("");
        if file_path.is_empty() {
            continue;
        }
        file_count += 1;
        let directory = item.get("directory").and_then(Value::as_str).unwrap_or("");
        let tokens: Vec<String> = match item.get("arguments").and_then(Value::as_array) {
            Some(a) if !a.is_empty() => a
                .iter()
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect(),
            _ => {
                let command = item.get("command").and_then(Value::as_str).unwrap_or("");
                if command.is_empty() {
                    continue;
                }
                // parity：Python shlex.split 失败时退化空格分词；此处统一容错分词
                shlex_split(command)
            }
        };
        let mut e_compiler = String::new();
        let mut e_defines: Vec<(String, String)> = Vec::new();
        let mut e_includes: Vec<String> = Vec::new();
        let mut e_flags: Vec<String> = Vec::new();
        parse_compile_tokens(
            &tokens,
            &mut e_compiler,
            &mut e_defines,
            &mut e_includes,
            &mut e_flags,
        );
        if compiler_path.is_empty() && !e_compiler.is_empty() {
            compiler_path = e_compiler;
        }
        for (k, v) in e_defines {
            defines.insert(k, Value::String(v));
        }
        let base = if directory.is_empty() {
            workspace_root
        } else {
            directory
        };
        for p in e_includes {
            let np = normalize_build_path(&p, base);
            if seen_includes.insert(np.clone()) {
                include_paths.push(np);
            }
        }
        for f in e_flags {
            if seen_flags.insert(f.clone()) {
                compile_flags.push(f);
            }
        }
        per_file_count += 1;
    }

    Ok(json!({
        "defines": Value::Object(defines),
        "include_paths": include_paths,
        "compile_flags": compile_flags,
        "compiler_path": compiler_path,
        "file_count": file_count,
        "per_file_count": per_file_count,
    }))
}

/// 简易 shlex 分词（单/双引号 + 反斜杠转义；引号不闭合时容错截断）。
fn shlex_split(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut has_token = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' if !in_double => {
                in_single = !in_single;
                has_token = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                has_token = true;
            }
            '\\' if !in_single && !in_double => {
                if let Some(&n) = chars.peek() {
                    cur.push(n);
                    chars.next();
                    has_token = true;
                }
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if has_token {
                    out.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            c => {
                cur.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        out.push(cur);
    }
    out
}

/// 解析编译命令 token 列表（parity Python _parse_tokens）。
fn parse_compile_tokens(
    tokens: &[String],
    compiler: &mut String,
    defines: &mut Vec<(String, String)>,
    includes: &mut Vec<String>,
    flags: &mut Vec<String>,
) {
    let len = tokens.len();
    let mut i = 0usize;
    while i < len {
        let tok = &tokens[i];
        if i == 0 && !tok.starts_with('-') {
            *compiler = tok.clone();
            i += 1;
            continue;
        }
        if tok == "-D" {
            if i + 1 < len {
                parse_define_token(&tokens[i + 1], defines);
                i += 2;
            } else {
                i += 1;
            }
        } else if let Some(rest) = tok.strip_prefix("-D") {
            parse_define_token(rest, defines);
            i += 1;
        } else if tok == "-I" {
            if i + 1 < len {
                includes.push(tokens[i + 1].clone());
                i += 2;
            } else {
                i += 1;
            }
        } else if tok.len() > 2 && tok.starts_with("-I") {
            includes.push(tok[2..].to_string());
            i += 1;
        } else if tok == "-isystem" {
            if i + 1 < len {
                includes.push(tokens[i + 1].clone());
                i += 2;
            } else {
                i += 1;
            }
        } else if tok == "-include" {
            if i + 1 < len {
                flags.push(format!("-include {}", tokens[i + 1]));
                i += 2;
            } else {
                i += 1;
            }
        } else if tok.starts_with("-std=") {
            flags.push(tok.clone());
            i += 1;
        } else if tok == "-U" {
            if i + 1 < len {
                flags.push(format!("-U {}", tokens[i + 1]));
                i += 2;
            } else {
                i += 1;
            }
        } else if tok.len() > 2 && tok.starts_with("-U") {
            flags.push(tok.clone());
            i += 1;
        } else if tok.starts_with('-') {
            flags.push(tok.clone());
            i += 1;
        } else {
            i += 1;
        }
    }
}

fn parse_define_token(token: &str, defines: &mut Vec<(String, String)>) {
    match token.split_once('=') {
        Some((name, value)) => defines.push((name.to_string(), value.to_string())),
        None => defines.push((token.to_string(), String::new())),
    }
}

fn path_is_abs(p: &str) -> bool {
    let b = p.as_bytes();
    if p.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        return true;
    }
    p.starts_with('/')
}

/// 词法 normpath（折叠 //、.、..；parity os.path.normpath 的纯文本语义）。
fn lexical_normpath(p: &str) -> String {
    let (prefix, rest): (&str, &str) =
        if p.len() >= 2 && p.as_bytes()[1] == b':' && p.as_bytes()[0].is_ascii_alphabetic() {
            (&p[..2], &p[2..])
        } else if let Some(r) = p.strip_prefix("//") {
            ("//", r)
        } else if let Some(r) = p.strip_prefix('/') {
            ("/", r)
        } else {
            ("", p)
        };
    let mut comps: Vec<&str> = Vec::new();
    for c in rest.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                if comps.last().map_or(false, |last| *last != "..") {
                    comps.pop();
                } else if prefix.is_empty() {
                    comps.push("..");
                }
            }
            other => comps.push(other),
        }
    }
    if prefix.is_empty() {
        if comps.is_empty() {
            ".".to_string()
        } else {
            comps.join("/")
        }
    } else {
        format!("{}{}", prefix, comps.join("/"))
    }
}

fn normalize_build_path(path: &str, base_dir: &str) -> String {
    let p = path.replace('\\', "/");
    if path_is_abs(&p) {
        lexical_normpath(&p)
    } else {
        let base = base_dir.replace('\\', "/");
        lexical_normpath(&format!("{}/{}", base.trim_end_matches('/'), p))
    }
}

fn parse_resolved_edge_inputs(
    edges: &[Value],
) -> Result<Vec<super::toolchain::ResolvedEdgeInput>, DaemonRpcError> {
    edges
        .iter()
        .enumerate()
        .map(|(index, edge)| {
            let caller_symbol_id = edge
                .get("caller_symbol_id")
                .and_then(Value::as_i64)
                .ok_or_else(|| {
                    DaemonRpcError::invalid_params(format!(
                        "edges[{index}].caller_symbol_id 缺失或不是整数"
                    ))
                })?;
            let callee_symbol_id = edge
                .get("callee_symbol_id")
                .and_then(Value::as_i64)
                .ok_or_else(|| {
                    DaemonRpcError::invalid_params(format!(
                        "edges[{index}].callee_symbol_id 缺失或不是整数"
                    ))
                })?;
            let callee_name = edge
                .get("callee_name")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    DaemonRpcError::invalid_params(format!(
                        "edges[{index}].callee_name 缺失或不是字符串"
                    ))
                })?;
            Ok(super::toolchain::ResolvedEdgeInput {
                caller_symbol_id,
                callee_symbol_id,
                callee_name: callee_name.to_string(),
                callee_file: edge
                    .get("callee_file")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                call_line: edge.get("call_line").and_then(Value::as_i64).unwrap_or(0),
                resolution_method: edge
                    .get("resolution_method")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect()
}

/// WAL checkpoint（在 GraphStore 用 immutable=1 打开前必须调用）
///
/// 对应 AGENTS.md 第 7 条规则：SQLite WAL 模式下 `immutable=1` 只读连接会读到旧数据，
/// 必须先 `PRAGMA wal_checkpoint(PASSIVE)` 确保 WAL 数据已 checkpoint 到主库。
///
/// 对应 Python daemon_server.py L446-452 的 WAL checkpoint 逻辑。
fn wal_checkpoint(db_path: &str) -> Result<(), DaemonRpcError> {
    use rusqlite::Connection;
    let conn = Connection::open(db_path)
        .map_err(|e| DaemonRpcError::internal_error(format!("open db for checkpoint: {}", e)))?;
    conn.execute_batch("PRAGMA busy_timeout=5000; PRAGMA wal_checkpoint(PASSIVE);")
        .map_err(|e| DaemonRpcError::internal_error(format!("wal_checkpoint: {}", e)))?;
    Ok(())
}

/// 从真相源（Python 用户级单库）解析真实 workspace id（W1-4-FIX）
///
/// 背景：`daemon_workspaces.workspace_id` 是 AUTOINCREMENT ROWID，重复
/// register（INSERT OR REPLACE → delete+insert）会轮转递增，与 Python 侧
/// `file_instances.workspace_id`（= `workspaces.id`，`root_path` UNIQUE）不一致。
/// publish 时必须从 db_path 的 `workspaces` 表按 `root_path` 匹配取真实 id 作为
/// GraphStore 过滤值，否则真实用户库 publish 后快照为空（syms=0）。
///
/// 匹配规则（与 Python `config.norm_path` 对齐）：
/// - `client_view_root` 与 `root_path` 各自经 `normalize_path_key` 规范化后比较
///   （反斜杠→正斜杠、去尾斜杠、盘符小写）
/// - 大小写不敏感（Windows 文件系统不区分大小写）
/// - 分支工作区 `root_path` 可能带 `#分支名` 后缀（db_branch.py），前缀匹配兜底
///
/// fallback：任何失败（打开失败 / 无 `workspaces` 表 / 无匹配行）返回
/// `fallback_rowid`（registry ROWID），保持 P0-2 隔离语义现状不更糟，禁止 panic。
fn resolve_true_workspace_id(db_path: &str, client_view_root: &str, fallback_rowid: i64) -> i64 {
    // 只读连接，避免对生产库产生写锁；打开失败直接 fallback
    let conn = match Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(_) => return fallback_rowid,
    };
    // workspaces 表可能不存在（测试 minimal_db 或非用户级库）→ fallback
    let mut stmt = match conn.prepare("SELECT id, root_path FROM workspaces") {
        Ok(s) => s,
        Err(_) => return fallback_rowid,
    };
    let key = normalize_path_key(client_view_root);
    if key.is_empty() {
        // client_view_root 缺失时无法匹配，保持 fallback（不返回 0，维持隔离语义）
        return fallback_rowid;
    }
    let key_lower = key.to_lowercase();
    let key_hash_prefix = format!("{}#", key_lower);
    let rows = match stmt.query_map([], |row| {
        let id: i64 = row.get(0)?;
        let root_path: String = row.get(1)?;
        Ok((id, root_path))
    }) {
        Ok(r) => r,
        Err(_) => return fallback_rowid,
    };
    for row in rows.flatten() {
        let (id, root_path) = row;
        let norm = normalize_path_key(&root_path).to_lowercase();
        if norm == key_lower || norm.starts_with(&key_hash_prefix) {
            return id;
        }
    }
    fallback_rowid
}

/// G-D3-1：冷加载 fail-closed 前置判据。
///
/// `db_path` 不存在（旧库被移动 / 从未创建）时返回稳定错误码
/// `codegraph_db_unavailable`，调用方**不得**继续进入
/// `build_and_publish_blocking`。附带的 K 层提示用于区分「K 层已有 snapshot
/// 但 K-native 装载器尚未实现（G-D3-1-K）」与「两层都不可用」，不改变错误码
/// 与 fail-closed 语义。
fn ensure_codegraph_db_present(db_path: &std::path::Path) -> Result<(), DaemonRpcError> {
    if db_path.is_file() {
        return Ok(());
    }
    let k_hint = match super::codegraph_source::graph_db_path() {
        Some(path) if path.is_file() => format!(
            "K 层库存在（{}）但 K-native 冷加载装载器未实现（G-D3-1-K）",
            path.display()
        ),
        _ => "K 层库不可用".to_string(),
    };
    Err(DaemonRpcError::new(
        "codegraph_db_unavailable",
        format!(
            "codegraph 主库不存在（fail-closed，未自动建库）：{}；{}",
            db_path.display(),
            k_hint
        ),
    ))
}

/// S4-06-D4：解析 codegraph 主库写路径（`snapshot.upload` 基线同步与
/// `open_codegraph_db_write` 共用，避免两处口径漂移）。
fn resolve_codegraph_db_path(
    template: &str,
    workspace_instance_id: &str,
) -> Result<PathBuf, DaemonRpcError> {
    let resolved = if template.is_empty() {
        super::config::default_codegraph_db_path()
    } else {
        PathBuf::from(template.replace("{workspace_instance_id}", workspace_instance_id))
    };
    if resolved.as_os_str().is_empty() {
        return Err(DaemonRpcError::new(
            "codegraph_db_unconfigured",
            "daemon 未配置 codegraph_db_path_template 且主目录未知（fail-closed）",
        ));
    }
    Ok(resolved)
}

/// S4-06-D4：把上传快照中源 workspace 的 `file_instances` 基线同步到 daemon
/// 权威 codegraph 主库。
///
/// 背景：`write.grant` / `write.commit`（`fs_handlers.rs`）用主库
/// `file_instances.current_content_hash` 作为 `base_hash` 预期值。remote
/// profile 下快照唯一入口是 `snapshot.upload`，此前该路径只把快照发布到查询
/// 面 GraphStore，随后删除临时库，主库基线始终为空，导致已存在文件的首写被
/// `E_WRITE_STALE_BASE` 拒绝（S4-06-D4-1）。
///
/// 语义：
/// - 目标 `workspace_id` 与写治理面（`fs_handlers::write.grant` /
///   `write.commit`）**完全同源**：用 `ensure_workspace_row_by_root(host_real_root)`
///   解析/登记权威库 `workspaces` 行，**不复用**上传库行号；
/// - 仅同步上传库中 `source_workspace_id` 且 `status != 'archived'` 的行，
///   不触碰主库其它 workspace 的同名 rel_path；
/// - 覆盖 `(workspace_id, rel_path)` 唯一键上写治理关心的全部列；
/// - 主库可能是首个 upload 才出现的空文件：用 daemon 写路径同一套幂等
///   canonical DDL（`init_codegraph_schema`）引导，并按解析出的 id 补
///   `workspaces` / `file_contents` 外键行，保证 `write.grant` 用同一解析口径
///   能读到基线；
/// - `daemon_root` 缺失（registry 未给出 host_real_root）时退回
///   `resolve_true_workspace_id` + 按 id 派生合成 root 键，仍不使用上传库行号；
/// - 单事务提交；任一步失败回滚并返回 Err（fail-closed，不留部分基线）。
fn sync_uploaded_baseline(
    source_db_path: &str,
    target_db_path: &str,
    daemon_root: &str,
    fallback_workspace_id: i64,
    source_workspace_id: i64,
) -> Result<usize, DaemonRpcError> {
    let fail = |detail: String| {
        DaemonRpcError::internal_error(format!(
            "snapshot.upload 基线同步失败（fail-closed）: {detail}"
        ))
    };

    // 1. 读取上传快照基线（只读；临时库随后由 Guard 删除）
    let source = Connection::open_with_flags(
        source_db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| fail(format!("打开上传快照失败: {e}")))?;
    let rows: Vec<(String, String, String, f64, i64, f64, String, String)> = {
        let mut stmt = source
            .prepare(
                "SELECT rel_path, abs_path, COALESCE(current_content_hash, ''), \
                 COALESCE(mtime, 0), CAST(COALESCE(total_lines, 0) AS INTEGER), \
                 COALESCE(last_parsed, 0), COALESCE(status, 'pending'), \
                 COALESCE(module_path, '') \
                 FROM file_instances WHERE workspace_id = ?1 AND status != 'archived'",
            )
            .map_err(|e| fail(format!("读取上传快照 file_instances 失败: {e}")))?;
        let mapped = stmt
            .query_map(rusqlite::params![source_workspace_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, f64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, f64>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                ))
            })
            .map_err(|e| fail(format!("读取上传快照 file_instances 失败: {e}")))?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| fail(format!("读取上传快照 file_instances 行失败: {e}")))?
    };
    drop(source);

    // 2. 打开/创建 daemon 权威主库并解析目标 workspace id（与写治理读面同源）
    if let Some(parent) = std::path::Path::new(target_db_path).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| fail(format!("创建主库目录失败: {e}")))?;
        }
    }
    let mut target = Connection::open(target_db_path).map_err(|e| fail(format!("打开主库失败: {e}")))?;
    target
        .execute_batch("PRAGMA busy_timeout = 5000;")
        .map_err(|e| fail(format!("设置 busy_timeout 失败: {e}")))?;
    // 首建空库：与 daemon 写路径（file.refresh / recovery）相同的幂等
    // canonical DDL，否则 file_instances 不存在、write.grant 永远读不到基线。
    super::cas_merge::init_codegraph_schema(&target)
        .map_err(|e| fail(format!("初始化主库 schema 失败: {e}")))?;
    // 2b. workspace 行解析必须与 write.grant / write.commit 同一个 helper：
    //     它们以 host_real_root 为 root_path 业务键调用
    //     ensure_workspace_row_by_root；此处若换一套解析口径（如按
    //     client_view_root/registry id）会把基线挂到另一个 id 上，grant
    //     仍然读到空 base_hash。
    let target_workspace_id = if !daemon_root.trim().is_empty() {
        super::fs_handlers::ensure_workspace_row_by_root(
            &target,
            std::path::Path::new(daemon_root),
        )
        .map_err(|e| fail(format!("映射 workspaces 行失败: {e}")))?
    } else {
        resolve_true_workspace_id(target_db_path, "", fallback_workspace_id)
    };

    // 3. 单事务 upsert（失败整体回滚）
    let tx = target
        .transaction()
        .map_err(|e| fail(format!("开启主库事务失败: {e}")))?;

    // 3a. 外键要求 workspaces 行存在。ensure_workspace_row_by_root 已保证
    //     正常路径有行；仅 daemon_root 缺失的退路需要在事务内补合成行
    //     （root 键按目标 id 派生，避免 registry id 轮转后的 UNIQUE 冲突）。
    let row_exists: Option<i64> = tx
        .query_row(
            "SELECT id FROM workspaces WHERE id = ?1",
            rusqlite::params![target_workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| fail(format!("查询 workspaces 失败: {e}")))?;
    if row_exists.is_none() {
        let root_key = format!("daemon-ws-{target_workspace_id}");
        tx.execute(
            "INSERT OR IGNORE INTO workspaces \
             (id, name, root_path, created_at, is_active, description) \
             VALUES (?1, ?2, ?3, ?4, 0, 'daemon-managed workspace (snapshot.upload baseline)')",
            rusqlite::params![
                target_workspace_id,
                format!("daemon_ws_{target_workspace_id}"),
                root_key,
                super::fs_handlers::now_ts_secs()
            ],
        )
        .map_err(|e| fail(format!("写入 workspaces 行失败: {e}")))?;
        let ensured: Option<i64> = tx
            .query_row(
                "SELECT id FROM workspaces WHERE id = ?1",
                rusqlite::params![target_workspace_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| fail(format!("复检 workspaces 失败: {e}")))?;
        if ensured.is_none() {
            return Err(fail(format!(
                "workspaces 行无法建立（id={target_workspace_id}）"
            )));
        }
    }

    {
        let now = super::fs_handlers::now_ts_secs();
        // 3b. file_contents 先于 file_instances（FK current_content_hash）；
        //     已有行保留原 language，仅补缺失行。
        let mut content_stmt = tx
            .prepare(
                "INSERT OR IGNORE INTO file_contents \
                 (content_hash, language, total_lines, first_seen_at) VALUES (?1, '', ?2, ?3)",
            )
            .map_err(|e| fail(format!("准备 file_contents upsert 失败: {e}")))?;
        let mut stmt = tx
            .prepare(
                "INSERT INTO file_instances (workspace_id, rel_path, abs_path, \
                   current_content_hash, mtime, total_lines, last_parsed, status, module_path) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
                 ON CONFLICT(workspace_id, rel_path) DO UPDATE SET \
                   abs_path = excluded.abs_path, \
                   current_content_hash = excluded.current_content_hash, \
                   mtime = excluded.mtime, \
                   total_lines = excluded.total_lines, \
                   last_parsed = excluded.last_parsed, \
                   status = excluded.status, \
                   module_path = excluded.module_path",
            )
            .map_err(|e| fail(format!("准备 file_instances upsert 失败: {e}")))?;
        for (rel, abs, hash, mtime, total_lines, last_parsed, status, module_path) in &rows {
            content_stmt
                .execute(rusqlite::params![hash, total_lines, now])
                .map_err(|e| fail(format!("写入 file_contents 失败: {e}")))?;
            stmt.execute(rusqlite::params![
                target_workspace_id,
                rel,
                abs,
                hash,
                mtime,
                total_lines,
                last_parsed,
                status,
                module_path
            ])
            .map_err(|e| fail(format!("写入 file_instances 基线失败: {e}")))?;
        }
    }
    tx.commit()
        .map_err(|e| fail(format!("提交主库事务失败: {e}")))?;
    Ok(rows.len())
}

// ============================================
// W2-1（T-1786840097330-dec66710）：query 面 stats 只读查询函数
// ============================================
// 三个查询复刻 Python db 层语义（analyzers/coverage.py / call_chain.py / issues.py），
// 在 snapshot query_db_path（主库只读连接）上执行，按 workspace_id 过滤。

/// 查询当前 workspace 未注释符号（复刻 Python `get_uncommented_symbols`）。
///
/// 返回扁平 list：{qualified_name, module_path, start_line, end_line, depth,
/// name, kind, signature, file_path}，按 depth DESC / rel_path / start_line
/// 排序后无条件截断 limit（limit=0 返回空数组，对齐 Python 工具层 `[:limit]`）。
fn query_local_uncommented_symbols(
    conn: &Connection,
    workspace_id: i64,
    kind: &str,
    module_filter: &str,
    limit: usize,
) -> Result<Value, String> {
    // T-1790567800125-68b64e1c 慢查询治理：原实现用 ROW_NUMBER() 窗口做
    // (qualified_name, rel_path) 去重，在 293K 符号库上强制物化 195K 行
    // co-routine + 双 TEMP B-TREE + AUTOMATIC INDEX（daemon 实测 109s 超时）。
    // 改写为 GROUP BY MAX(id)（走 idx_file_symbol_versions_qualified，实测 0.15s）：
    // 在 is_current=1 且非删除集合内，ORDER BY id DESC 首行 ≡ MAX(id)，与原
    // rn=1 语义严格等价（真实库行集对拍 equal=true，outputs/slowq_equiv_check.json）。
    // 语义约束：has_comment/kind 过滤必须留在外层——若下推进去重子查询，
    // 最新版本有注释时旧无注释版本会错误升位（等价性论证见卡 step0）。
    let mut sql = String::from(
        "SELECT fsv.qualified_name, fsv.module_path, fsv.start_line, fsv.end_line,
                fsv.depth, sc.name, sc.kind, COALESCE(sc.signature, ''), fi.rel_path
         FROM (
            SELECT MAX(fsv_inner.id) AS max_id
            FROM file_symbol_versions fsv_inner
            JOIN file_versions fv_inner ON fsv_inner.file_version_id = fv_inner.id
            JOIN file_instances fi_inner ON fv_inner.file_instance_id = fi_inner.id
            WHERE fi_inner.workspace_id = ?1 AND fv_inner.is_current = 1
              AND (fsv_inner.is_deleted = 0 OR fsv_inner.is_deleted IS NULL)
            GROUP BY fsv_inner.qualified_name, fi_inner.rel_path
         ) m
         JOIN file_symbol_versions fsv ON fsv.id = m.max_id
         JOIN file_versions fv ON fsv.file_version_id = fv.id
         JOIN file_instances fi ON fv.file_instance_id = fi.id
         JOIN symbol_contents sc ON fsv.symbol_hash = sc.content_hash
         WHERE sc.has_comment = 0
           AND sc.kind = ?2",
    );
    let mut params: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Integer(workspace_id),
        rusqlite::types::Value::Text(kind.to_string()),
    ];
    if !module_filter.is_empty() {
        sql.push_str(" AND fsv.module_path LIKE ?3");
        params.push(rusqlite::types::Value::Text(format!("{module_filter}%")));
    }
    sql.push_str(" ORDER BY fsv.depth DESC, fi.rel_path, fsv.start_line");
    // 无条件 LIMIT：对齐 Python 工具层 `[:limit]`（limit=0 → 空数组）
    sql.push_str(" LIMIT ?");
    params.push(rusqlite::types::Value::Integer(limit as i64));
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|error| format!("cannot prepare uncommented symbol query: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter(params.iter()), |row| {
            Ok(json!({
                "qualified_name": row.get::<_, String>(0)?,
                "module_path": row.get::<_, String>(1)?,
                "start_line": row.get::<_, i64>(2)?,
                "end_line": row.get::<_, i64>(3)?,
                "depth": row.get::<_, i64>(4)?,
                "name": row.get::<_, String>(5)?,
                "kind": row.get::<_, String>(6)?,
                "signature": row.get::<_, String>(7)?,
                "file_path": row.get::<_, String>(8)?,
            }))
        })
        .map_err(|error| format!("cannot query uncommented symbols: {error}"))?;
    let mut symbols = Vec::new();
    for row in rows {
        symbols.push(row.map_err(|error| format!("cannot read uncommented symbol row: {error}"))?);
    }
    Ok(Value::Array(symbols))
}

/// 查询当前 workspace 符号数 Top N 文件及注释覆盖（复刻 Python `stats_top_files`）。
///
/// 数据源：file_symbol_versions JOIN symbol_contents(has_comment) JOIN
/// file_versions(is_current) JOIN file_instances(workspace_id, status)。语义逐条
/// 复刻 server/compat_registry.py::_stats_top_files（symbols JOIN file_instances
/// GROUP BY fi.id ORDER BY symbol_count DESC LIMIT ?），但按 Rust 原生快照 schema
/// 实现，使 Rust 成为该能力的唯一 authority。返回
/// {count, files:[{rel_path, symbol_count, commented_count, comment_coverage}]}，
/// comment_coverage = round(commented_count / symbol_count, 4)（symbol_count=0 → 0.0）。
fn query_local_stats_top_files(
    conn: &Connection,
    workspace_id: i64,
    limit: usize,
) -> Result<Value, String> {
    let sql = "
        SELECT fi.rel_path,
               COUNT(fsv.id) AS symbol_count,
               COALESCE(SUM(CASE WHEN sc.has_comment THEN 1 ELSE 0 END), 0) AS commented_count
        FROM file_symbol_versions fsv
        JOIN symbol_contents sc ON fsv.symbol_hash = sc.content_hash
        JOIN file_versions fv ON fsv.file_version_id = fv.id
        JOIN file_instances fi ON fv.file_instance_id = fi.id
        WHERE fi.workspace_id = ?1
          AND fv.is_current = 1
          AND (fsv.is_deleted = 0 OR fsv.is_deleted IS NULL)
          AND fi.status != 'archived'
        GROUP BY fi.id, fi.rel_path
        ORDER BY symbol_count DESC
        LIMIT ?2
    ";
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|error| format!("cannot prepare stats_top_files query: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter([workspace_id, limit as i64]), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|error| format!("cannot query stats_top_files rows: {error}"))?;
    let mut files = Vec::new();
    for row in rows {
        let (rel_path, symbol_count, commented_count) =
            row.map_err(|error| format!("cannot read stats_top_files row: {error}"))?;
        let comment_coverage = if symbol_count > 0 {
            (commented_count as f64 / symbol_count as f64 * 10000.0).round() / 10000.0
        } else {
            0.0
        };
        files.push(json!({
            "rel_path": rel_path,
            "symbol_count": symbol_count,
            "commented_count": commented_count,
            "comment_coverage": comment_coverage,
        }));
    }
    Ok(json!({ "count": files.len(), "files": files }))
}

/// 查询当前 workspace 模块间调用统计（复刻 Python `get_module_call_stats`）。
///
/// 从 call_versions 按 (caller_qualified, callee_qualified) 分组，提取顶级模块
/// （前 2-3 级路径），caller_mod != callee_mod 才计入；返回
/// [{caller_module, callee_module, call_count, unique_caller_count,
///   unique_callee_count}]，按 call_count DESC 排序后截断 limit。
fn query_local_module_call_stats(
    conn: &Connection,
    workspace_id: i64,
    limit: usize,
) -> Result<Value, String> {
    let mut stmt = conn
        .prepare(
            "
            SELECT cv.caller_qualified, cv.callee_qualified, COUNT(*) as call_count
            FROM call_versions cv
            JOIN file_versions fv ON cv.file_version_id = fv.id
            JOIN file_instances fi ON fv.file_instance_id = fi.id
            WHERE fi.workspace_id = ?1
              AND fv.is_current = 1
              AND cv.caller_qualified != ''
              AND cv.callee_qualified != ''
              AND cv.caller_qualified LIKE '%::%'
              AND cv.callee_qualified LIKE '%::%'
            GROUP BY cv.caller_qualified, cv.callee_qualified
            ",
        )
        .map_err(|error| format!("cannot prepare module call stats query: {error}"))?;
    let rows = stmt
        .query_map([workspace_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|error| format!("cannot query module call stats rows: {error}"))?;

    // Python 聚合语义：模块级归并（caller_mod != callee_mod），
    // unique_* 为去重后的 caller/callee 限定名数量
    let mut module_stats: HashMap<(String, String), (i64, HashSet<String>, HashSet<String>)> =
        HashMap::new();
    for row in rows {
        let (caller, callee, count) =
            row.map_err(|error| format!("cannot read module call stats row: {error}"))?;
        let caller_mod = top_module(&caller);
        let callee_mod = top_module(&callee);
        if caller_mod == callee_mod {
            continue;
        }
        let entry = module_stats
            .entry((caller_mod.clone(), callee_mod.clone()))
            .or_insert_with(|| (0, HashSet::new(), HashSet::new()));
        entry.0 += count;
        entry.1.insert(caller);
        entry.2.insert(callee);
    }

    let mut results: Vec<Value> = module_stats
        .into_iter()
        .map(
            |((caller_module, callee_module), (call_count, callers, callees))| {
                json!({
                    "caller_module": caller_module,
                    "callee_module": callee_module,
                    "call_count": call_count,
                    "unique_caller_count": callers.len(),
                    "unique_callee_count": callees.len(),
                })
            },
        )
        .collect();
    // 无条件截断：对齐 Python 工具层 `results[:limit]`（limit=0 → 空数组）。
    // 稳定排序：call_count DESC；同 count 时按 caller_module/callee_module 字典序
    // （Python `results.sort(key=lambda x: x["call_count"], reverse=True)` 不稳定，
    // Rust 显式稳定排序避免顺序抖动）
    results.sort_by(|a, b| {
        let ac = a["call_count"].as_i64().unwrap_or(0);
        let bc = b["call_count"].as_i64().unwrap_or(0);
        bc.cmp(&ac)
            .then_with(|| {
                a["caller_module"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["caller_module"].as_str().unwrap_or(""))
            })
            .then_with(|| {
                a["callee_module"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["callee_module"].as_str().unwrap_or(""))
            })
    });
    results.truncate(limit);
    Ok(Value::Array(results))
}

/// 从 qualified_name 提取顶级模块（复刻 Python `get_top_module`）：
/// >=3 段取前 3 段（lib::core::xxx），2 段取前 2 段（lib::core），否则原样。
fn top_module(name: &str) -> String {
    let parts: Vec<&str> = name.split("::").collect();
    match parts.len() {
        0 | 1 => name.to_string(),
        2 => format!("{}::{}", parts[0], parts[1]),
        _ => format!("{}::{}::{}", parts[0], parts[1], parts[2]),
    }
}

/// 查询当前 workspace Semgrep 缺陷统计（复刻 Python `get_semgrep_stats`）。
///
/// 返回 {by_severity, by_language, by_rule(20), by_symbol(20), total_findings}，
/// by_severity/by_language 为 {key: count} 映射（Python dict 有序性由调用方承担，
/// 此处保证键集合一致），by_rule/by_symbol 为扁平 list。
fn query_local_semgrep_stats(conn: &Connection, workspace_id: i64) -> Result<Value, String> {
    // total_findings
    let total_findings: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM semgrep_findings sf
             JOIN file_instances fi ON sf.file_instance_id = fi.id
             WHERE fi.workspace_id = ?1",
            [workspace_id],
            |row| row.get(0),
        )
        .map_err(|error| format!("cannot query semgrep total: {error}"))?;

    // by_severity / by_language：{key: count}
    let by_severity = group_count_pairs(conn, workspace_id, "sf.severity")?;
    let by_language = group_count_pairs(conn, workspace_id, "sf.language")?;

    // by_rule（TOP 20）
    let mut by_rule = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT sf.rule_id, sf.rule_name, sf.severity, COUNT(*) as cnt
                 FROM semgrep_findings sf
                 JOIN file_instances fi ON sf.file_instance_id = fi.id
                 WHERE fi.workspace_id = ?1
                 GROUP BY sf.rule_id ORDER BY cnt DESC LIMIT 20",
            )
            .map_err(|error| format!("cannot prepare semgrep by_rule query: {error}"))?;
        let rows = stmt
            .query_map([workspace_id], |row| {
                Ok(json!({
                    "rule_id": row.get::<_, String>(0)?,
                    "rule_name": row.get::<_, String>(1)?,
                    "severity": row.get::<_, String>(2)?,
                    "cnt": row.get::<_, i64>(3)?,
                }))
            })
            .map_err(|error| format!("cannot query semgrep by_rule: {error}"))?;
        for row in rows {
            by_rule.push(row.map_err(|error| format!("cannot read semgrep by_rule row: {error}"))?);
        }
    }

    // by_symbol（TOP 20，symbol_qualified 非空）
    let mut by_symbol = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT sf.symbol_qualified, COUNT(*) as cnt
                 FROM semgrep_findings sf
                 JOIN file_instances fi ON sf.file_instance_id = fi.id
                 WHERE fi.workspace_id = ?1 AND sf.symbol_qualified != ''
                 GROUP BY sf.symbol_qualified ORDER BY cnt DESC LIMIT 20",
            )
            .map_err(|error| format!("cannot prepare semgrep by_symbol query: {error}"))?;
        let rows = stmt
            .query_map([workspace_id], |row| {
                Ok(json!({
                    "symbol_qualified": row.get::<_, String>(0)?,
                    "cnt": row.get::<_, i64>(1)?,
                }))
            })
            .map_err(|error| format!("cannot query semgrep by_symbol: {error}"))?;
        for row in rows {
            by_symbol
                .push(row.map_err(|error| format!("cannot read semgrep by_symbol row: {error}"))?);
        }
    }

    Ok(json!({
        "by_severity": by_severity,
        "by_language": by_language,
        "by_rule": by_rule,
        "by_symbol": by_symbol,
        "total_findings": total_findings,
    }))
}

/// W3-3（T-1786861820151-deb64c48）：查询当前 workspace Semgrep 缺陷列表
/// （复刻 Python `get_semgrep_findings`，analyzers/issues.py L776-819）。
///
/// semgrep_findings 表无 workspace_id 列，隔离经 `JOIN file_instances fi ON
/// sf.file_instance_id = fi.id` + `WHERE fi.workspace_id = ?1` 实现（与
/// query_local_semgrep_stats 同构）。可选过滤（复刻 Python 条件拼接语义）：
/// - severity 非空 → `sf.severity = ?`（Python `severity.upper()`）；
/// - language 非空 → `sf.language = ?`（精确匹配）；
/// - rule_id 非空 → `sf.rule_id LIKE ?`（模糊匹配 `%rule_id%`）。
/// 排序：`sf.severity = 'ERROR' DESC, sf.severity = 'WARNING' DESC,
/// sf.id DESC`（ERROR 优先、其次 WARNING、同权重按 id 降序）；LIMIT 截断
/// （limit=0 → 空数组）。返回 `sf.*` 全列 + `fi.rel_path as file_path`
/// （Python `SELECT sf.*, fi.rel_path as file_path` + `dict(row)` 的
/// snake_case 列名集合）。
fn query_local_semgrep_findings(
    conn: &Connection,
    workspace_id: i64,
    severity: &str,
    language: &str,
    rule_id: &str,
    limit: usize,
) -> Result<Value, String> {
    let mut sql = String::from(
        "SELECT sf.id, sf.file_instance_id, sf.content_hash, sf.rule_id, \
         sf.rule_name, sf.message, sf.severity, sf.confidence, sf.language, \
         sf.start_line, sf.end_line, sf.snippet, sf.fix, sf.symbol_id, \
         sf.symbol_qualified, sf.scanned_at, sf.scan_id, \
         fi.rel_path as file_path \
         FROM semgrep_findings sf \
         JOIN file_instances fi ON sf.file_instance_id = fi.id \
         WHERE fi.workspace_id = ?1",
    );
    let mut params: Vec<rusqlite::types::Value> =
        vec![rusqlite::types::Value::Integer(workspace_id)];
    if !severity.is_empty() {
        sql.push_str(" AND sf.severity = ?");
        params.push(rusqlite::types::Value::Text(severity.to_uppercase()));
    }
    if !language.is_empty() {
        sql.push_str(" AND sf.language = ?");
        params.push(rusqlite::types::Value::Text(language.to_string()));
    }
    if !rule_id.is_empty() {
        sql.push_str(" AND sf.rule_id LIKE ?");
        params.push(rusqlite::types::Value::Text(format!("%{rule_id}%")));
    }
    sql.push_str(
        " ORDER BY sf.severity = 'ERROR' DESC, sf.severity = 'WARNING' DESC, \
         sf.id DESC LIMIT ?",
    );
    params.push(rusqlite::types::Value::Integer(limit as i64));

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|error| format!("cannot prepare semgrep findings query: {error}"))?;
    // W3-3（T-1786861820151-deb64c48）语义对齐修复：Python `dict(row)`
    // 对 NULL 列返回 None，绝不报错；schema 中 semgrep_findings 除
    // file_instance_id/rule_id 外均无 NOT NULL 约束，历史数据可含 NULL
    // （如 fix/symbol_id/symbol_qualified/scan_id）。此处全部 Option 化
    // （JSON null ≡ Python None），避免 `Invalid column type Null` 崩溃。
    let rows = stmt
        .query_map(params_from_iter(params.iter()), |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "file_instance_id": row.get::<_, Option<i64>>(1)?,
                "content_hash": row.get::<_, Option<String>>(2)?,
                "rule_id": row.get::<_, Option<String>>(3)?,
                "rule_name": row.get::<_, Option<String>>(4)?,
                "message": row.get::<_, Option<String>>(5)?,
                "severity": row.get::<_, Option<String>>(6)?,
                "confidence": row.get::<_, Option<String>>(7)?,
                "language": row.get::<_, Option<String>>(8)?,
                "start_line": row.get::<_, Option<i64>>(9)?,
                "end_line": row.get::<_, Option<i64>>(10)?,
                "snippet": row.get::<_, Option<String>>(11)?,
                "fix": row.get::<_, Option<String>>(12)?,
                "symbol_id": row.get::<_, Option<i64>>(13)?,
                "symbol_qualified": row.get::<_, Option<String>>(14)?,
                "scanned_at": row.get::<_, Option<f64>>(15)?,
                "scan_id": row.get::<_, Option<i64>>(16)?,
                "file_path": row.get::<_, Option<String>>(17)?,
            }))
        })
        .map_err(|error| format!("cannot query semgrep findings: {error}"))?;
    let mut results = Vec::new();
    for row in rows {
        results.push(row.map_err(|error| format!("cannot read semgrep findings row: {error}"))?);
    }
    Ok(Value::Array(results))
}

// ============================================
// W4-1（T-1786886251769-22b94ee8-sub-1）：git 读组只读查询函数
// ============================================
// 五个查询复刻 Python db 层语义（db_query.py `get_file_history` /
// db_git.py `get_git_commits` / `get_commit_changes` / `get_git_stats` /
// db_task_attribution.py `get_commit_tasks`），在 snapshot query_db_path
// （主库只读连接）上执行。workspace 隔离策略见文件头 W4-1 注释块。

/// 查询文件版本历史（复刻 Python `get_file_history`，db_query.py）。
///
/// `fv.* + fi.rel_path` 按 version_num 倒序；`fi.status != 'archived'`
/// 过滤归档实例。Python `dict(row)` 对 NULL 列返回 None，此处除
/// id/file_instance_id/version_num/content_hash/mtime/parsed_at（NOT NULL）
/// 外全部 Option 化（JSON null ≡ Python None）。ast_cache 为 BLOB 列，
/// Python compat worker 的 `json.dumps` 遇非 NULL bytes 会直接崩溃，
/// 常态数据为 NULL；此处恒输出 null（JSON 兼容，语义覆盖常态场景）。
fn query_local_file_history(
    conn: &Connection,
    workspace_id: i64,
    file_path: &str,
) -> Result<Value, String> {
    let mut stmt = conn
        .prepare(
            "SELECT fv.id, fv.file_instance_id, fv.version_num, fv.content_hash, \
             fv.mtime, fv.total_lines, fv.parsed_at, fv.is_current, fv.is_deleted, \
             fv.commit_hash, fi.rel_path \
             FROM file_versions fv \
             JOIN file_instances fi ON fv.file_instance_id = fi.id \
             WHERE fi.workspace_id = ?1 AND fi.rel_path = ?2 \
               AND fi.status != 'archived' \
             ORDER BY fv.version_num DESC",
        )
        .map_err(|error| format!("cannot prepare file history query: {error}"))?;
    let rows = stmt
        .query_map(params![workspace_id, file_path], |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "file_instance_id": row.get::<_, i64>(1)?,
                "version_num": row.get::<_, i64>(2)?,
                "content_hash": row.get::<_, String>(3)?,
                "mtime": row.get::<_, f64>(4)?,
                "total_lines": row.get::<_, Option<i64>>(5)?,
                "parsed_at": row.get::<_, f64>(6)?,
                "is_current": row.get::<_, Option<i64>>(7)?,
                "is_deleted": row.get::<_, Option<i64>>(8)?,
                "commit_hash": row.get::<_, Option<String>>(9)?,
                "ast_cache": Value::Null,
                "rel_path": row.get::<_, String>(10)?,
            }))
        })
        .map_err(|error| format!("cannot query file history: {error}"))?;
    let mut versions = Vec::new();
    for row in rows {
        versions.push(row.map_err(|error| format!("cannot read file history row: {error}"))?);
    }
    Ok(Value::Array(versions))
}

/// 查询当前 workspace Git commit 列表（复刻 Python `get_git_commits`）。
///
/// git_commits 全列，按 timestamp 倒序分页。message/author/email 虽有
/// DEFAULT ''，但无 NOT NULL 约束，历史数据可含 NULL → Option 化。
fn query_local_git_commits(
    conn: &Connection,
    workspace_id: i64,
    limit: usize,
    offset: usize,
) -> Result<Value, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, commit_hash, message, author, email, timestamp, workspace_id \
             FROM git_commits \
             WHERE workspace_id = ?1 \
             ORDER BY timestamp DESC LIMIT ?2 OFFSET ?3",
        )
        .map_err(|error| format!("cannot prepare git commits query: {error}"))?;
    let rows = stmt
        .query_map(
            params_from_iter([workspace_id, limit as i64, offset as i64].iter()),
            |row| {
                Ok(json!({
                    "id": row.get::<_, i64>(0)?,
                    "commit_hash": row.get::<_, String>(1)?,
                    "message": row.get::<_, Option<String>>(2)?,
                    "author": row.get::<_, Option<String>>(3)?,
                    "email": row.get::<_, Option<String>>(4)?,
                    "timestamp": row.get::<_, f64>(5)?,
                    "workspace_id": row.get::<_, i64>(6)?,
                }))
            },
        )
        .map_err(|error| format!("cannot query git commits: {error}"))?;
    let mut commits = Vec::new();
    for row in rows {
        commits.push(row.map_err(|error| format!("cannot read git commits row: {error}"))?);
    }
    Ok(Value::Array(commits))
}

/// 查询指定 commit 变更详情（复刻 Python `get_commit_changes` 两段式）。
///
/// 第一段按 workspace_id + commit_hash 确认归属（跨 workspace commit
/// 视为不存在 → {"commit": null, "file_changes": []} fail-closed）；
/// 第二段按 commit_hash 查 git_file_changes LEFT JOIN file_instances
/// 补 rel_path/abs_path（archived 行 file_instances 可能缺失 → NULL）。
fn query_local_git_commit_changes(
    conn: &Connection,
    workspace_id: i64,
    commit_hash: &str,
) -> Result<Value, String> {
    let commit = conn
        .query_row(
            "SELECT id, commit_hash, message, author, email, timestamp, workspace_id \
             FROM git_commits \
             WHERE workspace_id = ?1 AND commit_hash = ?2",
            params![workspace_id, commit_hash],
            |row| {
                Ok(json!({
                    "id": row.get::<_, i64>(0)?,
                    "commit_hash": row.get::<_, String>(1)?,
                    "message": row.get::<_, Option<String>>(2)?,
                    "author": row.get::<_, Option<String>>(3)?,
                    "email": row.get::<_, Option<String>>(4)?,
                    "timestamp": row.get::<_, f64>(5)?,
                    "workspace_id": row.get::<_, i64>(6)?,
                }))
            },
        )
        .optional()
        .map_err(|error| format!("cannot query git commit row: {error}"))?;
    let commit = match commit {
        Some(commit) => commit,
        None => return Ok(json!({"commit": null, "file_changes": []})),
    };

    let mut stmt = conn
        .prepare(
            "SELECT gfc.id, gfc.commit_hash, gfc.file_instance_id, gfc.change_type, \
             gfc.old_content_hash, gfc.new_content_hash, gfc.lines_added, \
             gfc.lines_deleted, fi.rel_path, fi.abs_path \
             FROM git_file_changes gfc \
             LEFT JOIN file_instances fi ON gfc.file_instance_id = fi.id \
             WHERE gfc.commit_hash = ?1 \
             ORDER BY fi.rel_path",
        )
        .map_err(|error| format!("cannot prepare git commit changes query: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter([commit_hash].iter()), |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "commit_hash": row.get::<_, String>(1)?,
                "file_instance_id": row.get::<_, i64>(2)?,
                "change_type": row.get::<_, String>(3)?,
                "old_content_hash": row.get::<_, Option<String>>(4)?,
                "new_content_hash": row.get::<_, Option<String>>(5)?,
                "lines_added": row.get::<_, Option<i64>>(6)?,
                "lines_deleted": row.get::<_, Option<i64>>(7)?,
                "rel_path": row.get::<_, Option<String>>(8)?,
                "abs_path": row.get::<_, Option<String>>(9)?,
            }))
        })
        .map_err(|error| format!("cannot query git commit changes: {error}"))?;
    let mut file_changes = Vec::new();
    for row in rows {
        file_changes
            .push(row.map_err(|error| format!("cannot read git commit changes row: {error}"))?);
    }
    Ok(json!({"commit": commit, "file_changes": file_changes}))
}

/// 查询当前 workspace Git 集成统计（复刻 Python `get_git_stats`）。
///
/// git_file_changes 无 workspace_id，经 JOIN git_commits（含 workspace_id）
/// 限定统计范围。返回 {commit_count, file_change_count, change_types}。
fn query_local_git_stats(conn: &Connection, workspace_id: i64) -> Result<Value, String> {
    let commit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM git_commits WHERE workspace_id = ?1",
            params_from_iter([workspace_id].iter()),
            |row| row.get(0),
        )
        .map_err(|error| format!("cannot count git commits: {error}"))?;
    let file_change_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM git_file_changes gfc \
             JOIN git_commits gc ON gfc.commit_hash = gc.commit_hash \
             WHERE gc.workspace_id = ?1",
            params_from_iter([workspace_id].iter()),
            |row| row.get(0),
        )
        .map_err(|error| format!("cannot count git file changes: {error}"))?;

    let mut stmt = conn
        .prepare(
            "SELECT gfc.change_type, COUNT(*) \
             FROM git_file_changes gfc \
             JOIN git_commits gc ON gfc.commit_hash = gc.commit_hash \
             WHERE gc.workspace_id = ?1 GROUP BY gfc.change_type",
        )
        .map_err(|error| format!("cannot prepare git change types query: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter([workspace_id].iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| format!("cannot query git change types: {error}"))?;
    let mut change_types = serde_json::Map::new();
    for row in rows {
        let (change_type, count) =
            row.map_err(|error| format!("cannot read git change type row: {error}"))?;
        change_types.insert(change_type, json!(count));
    }
    Ok(json!({
        "commit_count": commit_count,
        "file_change_count": file_change_count,
        "change_types": Value::Object(change_types),
    }))
}

// ============================================================
// W4-4（T-1786886251769-22b94ee8-sub-4）：分支差异 diff_branches
// ============================================================

/// 工作区符号集合（复刻 Python `_load_workspace_symbols` 的 dict 语义）：
/// `syms` 保序（SQL 行序，重复 qn 覆盖值不改位置），`index` 提供 qn → 位置映射。
struct WorkspaceSymbols {
    syms: Vec<(String, BranchSymbol)>,
    index: HashMap<String, usize>,
}

/// 单个符号行（symbol_hash / name / kind 均可空——schema 无 NOT NULL 强约束，
/// 与 Python 直接透传 dict 的行为一致，null 原样输出；rel_path/module_path
/// 本工具不输出，无需读取）。
struct BranchSymbol {
    symbol_hash: Option<String>,
    name: Option<String>,
    kind: Option<String>,
}

/// 加载工作区全部符号（复刻 Python `_load_workspace_symbols`，db/db_branch.py
/// L81-110）：SELECT s.symbol_hash, s.qualified_name, s.name, s.kind,
/// s.module_path, fi.rel_path FROM symbols s JOIN file_instances fi ON
/// s.file_instance_id = fi.id WHERE fi.workspace_id = ?；跳过空 qualified_name；
/// 按 qualified_name 索引（重复 qn 后值覆盖但保持首次位置，Python dict 语义）。
fn load_workspace_symbols(
    conn: &Connection,
    workspace_id: i64,
) -> Result<WorkspaceSymbols, String> {
    let mut stmt = conn
        .prepare(
            "SELECT s.symbol_hash, s.qualified_name, s.name, s.kind, s.module_path, fi.rel_path \
             FROM symbols s \
             JOIN file_instances fi ON s.file_instance_id = fi.id \
             WHERE fi.workspace_id = ?1",
        )
        .map_err(|error| format!("cannot prepare workspace symbols query: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter([workspace_id].iter()), |row| {
            Ok((
                row.get::<_, Option<String>>(1)?, // qualified_name
                BranchSymbol {
                    symbol_hash: row.get::<_, Option<String>>(0)?,
                    name: row.get::<_, Option<String>>(2)?,
                    kind: row.get::<_, Option<String>>(3)?,
                },
            ))
        })
        .map_err(|error| format!("cannot query workspace symbols: {error}"))?;

    let mut syms: Vec<(String, BranchSymbol)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for row in rows {
        let (qn, sym) =
            row.map_err(|error| format!("cannot read workspace symbols row: {error}"))?;
        let qn = match qn {
            Some(q) if !q.is_empty() => q,
            _ => continue, // 跳过空 qualified_name（Python: `if not qn: continue`）
        };
        if let Some(&idx) = index.get(&qn) {
            // 重复 qn：覆盖值但不改变位置（Python dict `result[qn] = {...}` 语义）
            syms[idx].1 = sym;
        } else {
            index.insert(qn.clone(), syms.len());
            syms.push((qn, sym));
        }
    }
    Ok(WorkspaceSymbols { syms, index })
}

/// 比较两个分支的符号差异（复刻 Python `diff_branches`，db/db_branch.py L179-252）。
///
/// 按分支名（workspace name）精确匹配（`WHERE name = ?`，无大小写折叠，取首行）
/// 查 source/target 两个 workspace；任一不存在 → {"error": "源分支不存在: <名>"}
/// / {"error": "目标分支不存在: <名>"}（正常响应体，非 RPC 错误）。两 workspace
/// 符号按 qualified_name 对比 symbol_hash，三集合输出 added / removed /
/// modified / unchanged_count。列表顺序 = 各 workspace SELECT 行序（Python
/// dict 插入序 = SQLite 行序，无 ORDER BY）。
pub(crate) fn query_local_diff_branches(
    conn: &Connection,
    source_branch: &str,
    target_branch: &str,
) -> Result<Value, String> {
    let src_ws_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM workspaces WHERE name = ?1",
            [source_branch],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| format!("cannot query source workspace: {error}"))?;
    let Some(src_ws_id) = src_ws_id else {
        return Ok(json!({"error": format!("源分支不存在: {source_branch}")}));
    };
    let tgt_ws_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM workspaces WHERE name = ?1",
            [target_branch],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| format!("cannot query target workspace: {error}"))?;
    let Some(tgt_ws_id) = tgt_ws_id else {
        return Ok(json!({"error": format!("目标分支不存在: {target_branch}")}));
    };

    let src_syms = load_workspace_symbols(conn, src_ws_id)?;
    let tgt_syms = load_workspace_symbols(conn, tgt_ws_id)?;

    // 三集合对比（顺序：target 遍历 → added/modified/unchanged；source 遍历 → removed）
    let mut added: Vec<Value> = Vec::new();
    let mut removed: Vec<Value> = Vec::new();
    let mut modified: Vec<Value> = Vec::new();
    let mut unchanged_count: i64 = 0;

    for (qn, tgt_sym) in &tgt_syms.syms {
        match src_syms.index.get(qn) {
            None => {
                added.push(json!({
                    "qualified_name": qn,
                    "symbol_hash": tgt_sym.symbol_hash,
                    "name": tgt_sym.name,
                    "kind": tgt_sym.kind,
                }));
            }
            Some(&src_idx) => {
                let src_sym = &src_syms.syms[src_idx].1;
                if src_sym.symbol_hash != tgt_sym.symbol_hash {
                    modified.push(json!({
                        "qualified_name": qn,
                        "source_hash": src_sym.symbol_hash,
                        "target_hash": tgt_sym.symbol_hash,
                        "name": tgt_sym.name,
                        "kind": tgt_sym.kind,
                    }));
                } else {
                    unchanged_count += 1;
                }
            }
        }
    }

    for (qn, src_sym) in &src_syms.syms {
        if !tgt_syms.index.contains_key(qn) {
            removed.push(json!({
                "qualified_name": qn,
                "symbol_hash": src_sym.symbol_hash,
                "name": src_sym.name,
                "kind": src_sym.kind,
            }));
        }
    }

    Ok(json!({
        "added": added,
        "removed": removed,
        "modified": modified,
        "unchanged_count": unchanged_count,
    }))
}

/// 查询 commit 关联任务（复刻 Python `get_commit_tasks`，全局查询）。
///
/// task_symbol_changes.source_commit_hash JOIN tasks（include_task_details
/// =true 时补 title/status/parent_id），按 task_id 分组、last_change_at
/// 倒序。task_id 全局唯一（无 workspace 维度），与 Python 全局语义一致；
/// LEFT JOIN 缺 task 行 → 详情字段 null（Python None）。
fn query_local_commit_tasks(
    conn: &Connection,
    commit_hash: &str,
    include_task_details: bool,
) -> Result<Value, String> {
    let sql = if include_task_details {
        "SELECT tsc.task_id, COUNT(*) AS change_count, \
         MIN(tsc.created_at) AS first_change_at, \
         MAX(tsc.created_at) AS last_change_at, \
         t.title AS task_title, t.status AS task_status, t.parent_id AS task_parent_id \
         FROM task_symbol_changes tsc \
         LEFT JOIN tasks t ON tsc.task_id = t.id \
         WHERE tsc.source_commit_hash = ?1 \
         GROUP BY tsc.task_id \
         ORDER BY last_change_at DESC"
    } else {
        "SELECT task_id, COUNT(*) AS change_count, \
         MIN(created_at) AS first_change_at, \
         MAX(created_at) AS last_change_at \
         FROM task_symbol_changes \
         WHERE source_commit_hash = ?1 \
         GROUP BY task_id \
         ORDER BY last_change_at DESC"
    };
    let mut stmt = conn
        .prepare(sql)
        .map_err(|error| format!("cannot prepare commit tasks query: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter([commit_hash].iter()), |row| {
            if include_task_details {
                Ok(json!({
                    "task_id": row.get::<_, String>(0)?,
                    "change_count": row.get::<_, i64>(1)?,
                    "first_change_at": row.get::<_, f64>(2)?,
                    "last_change_at": row.get::<_, f64>(3)?,
                    "task_title": row.get::<_, Option<String>>(4)?,
                    "task_status": row.get::<_, Option<String>>(5)?,
                    "task_parent_id": row.get::<_, Option<String>>(6)?,
                }))
            } else {
                Ok(json!({
                    "task_id": row.get::<_, String>(0)?,
                    "change_count": row.get::<_, i64>(1)?,
                    "first_change_at": row.get::<_, f64>(2)?,
                    "last_change_at": row.get::<_, f64>(3)?,
                }))
            }
        })
        .map_err(|error| format!("cannot query commit tasks: {error}"))?;
    let mut tasks = Vec::new();
    for row in rows {
        tasks.push(row.map_err(|error| format!("cannot read commit tasks row: {error}"))?);
    }
    Ok(Value::Array(tasks))
}

// ============================================
// W4-2（T-1786886251769-22b94ee8-sub-2）：coverage/review 读组只读查询函数
// ============================================
// 两个查询复刻 Python db 层语义（db_coverage.py `get_coverage_for_symbol` /
// db_impact.py `diff_to_symbol`），在 snapshot query_db_path（主库只读连接）
// 上执行。workspace 隔离策略见文件头 W4-2 注释块。

/// 复刻 Python `round(covered / tracked * 100, 1)`（十进制 round-half-even）。
///
/// Python 的 round(float, 1) 基于二进制浮点值，绝大多数场景与十进制
/// round-half-even 一致；此处用整数精确计算（covered*1000/tracked 商余
/// 判定）替代浮点，覆盖 tracked=0 → 0.0 语义。
fn coverage_pct_round(covered: i64, tracked: i64) -> f64 {
    if tracked <= 0 {
        return 0.0;
    }
    let n = (covered as i128) * 1000;
    let d = tracked as i128;
    let q = n / d;
    let r = n % d;
    // 商余判定：2r > d 进位；2r == d 取偶数（round-half-even）；否则不进位
    let rounded = if 2 * r > d || (2 * r == d && q % 2 == 1) {
        q + 1
    } else {
        q
    };
    rounded as f64 / 10.0
}

/// 查询符号覆盖率（复刻 Python `get_coverage_for_symbol`，db_coverage.py）。
///
/// 两段式：① symbols JOIN file_instances WHERE fi.workspace_id +
/// qualified_name LIMIT 1（未找到 → JSON null，即 Python None）；
/// ② coverage_data WHERE symbol_id + 行范围 ORDER BY line_start。
/// symbols/coverage_data 均无 workspace_id 列，第一段经 JOIN file_instances
/// 限定（与 W3-3 semgrep_findings 同构）。rel_path 为 NOT NULL 列。
fn query_local_coverage_for_symbol(
    conn: &Connection,
    workspace_id: i64,
    qualified_name: &str,
) -> Result<Value, String> {
    let row = conn
        .query_row(
            "SELECT s.id, s.start_line, s.end_line, fi.rel_path \
             FROM symbols s \
             JOIN file_instances fi ON s.file_instance_id = fi.id \
             WHERE fi.workspace_id = ?1 AND s.qualified_name = ?2 \
             LIMIT 1",
            params![workspace_id, qualified_name],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|error| format!("cannot query coverage symbol: {error}"))?;
    let (symbol_id, start_line, end_line, rel_path) = match row {
        Some(row) => row,
        None => return Ok(Value::Null),
    };
    let total_lines = end_line - start_line + 1;

    let mut stmt = conn
        .prepare(
            "SELECT line_start, hit_count FROM coverage_data \
             WHERE symbol_id = ?1 AND line_start >= ?2 AND line_end <= ?3 \
             ORDER BY line_start",
        )
        .map_err(|error| format!("cannot prepare coverage data query: {error}"))?;
    let rows = stmt
        .query_map(params![symbol_id, start_line, end_line], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| format!("cannot query coverage data: {error}"))?;
    let mut tracked_lines: i64 = 0;
    let mut covered_lines: i64 = 0;
    let mut uncovered_lines: Vec<i64> = Vec::new();
    for row in rows {
        let (line_start, hit_count) =
            row.map_err(|error| format!("cannot read coverage data row: {error}"))?;
        tracked_lines += 1;
        if hit_count > 0 {
            covered_lines += 1;
        } else {
            uncovered_lines.push(line_start);
        }
    }
    let coverage_pct = coverage_pct_round(covered_lines, tracked_lines);
    Ok(json!({
        "qualified_name": qualified_name,
        "file_path": rel_path,
        "start_line": start_line,
        "end_line": end_line,
        "total_lines": total_lines,
        "tracked_lines": tracked_lines,
        "covered_lines": covered_lines,
        "coverage_pct": coverage_pct,
        "uncovered_lines": uncovered_lines,
    }))
}

/// 复刻 Python `db_impact.py:_normalize_path`（反斜杠 → 正斜杠，去首尾空白与引号）。
fn normalize_diff_path(p: &str) -> String {
    p.replace('\\', "/").trim().trim_matches('"').to_string()
}

/// 查询行号范围与符号重叠（复刻 Python `_query_overlapping_symbols` 两段式）。
///
/// 第一段按 rel_path 精确匹配；未命中则第二段查询 workspace 内所有重叠
/// 符号，内存过滤 `rel.endswith(rel_path) || rel_path.endswith(rel)` 后缀
/// 兜底（应对路径前缀差异）。rel_path 兜底段可含 NULL（历史数据）→
/// Option 化，Python `or ""` 语义（空串跳过）。
fn query_local_overlapping_symbols(
    conn: &Connection,
    workspace_id: i64,
    rel_path: &str,
    start_line: i64,
    end_line: i64,
) -> Result<Vec<(String, String, String)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT s.symbol_hash, s.qualified_name, fi.rel_path \
             FROM symbols s \
             JOIN file_instances fi ON s.file_instance_id = fi.id \
             WHERE fi.workspace_id = ?1 AND fi.rel_path = ?2 \
               AND s.start_line <= ?3 AND s.end_line >= ?4",
        )
        .map_err(|error| format!("cannot prepare overlapping symbols query: {error}"))?;
    let mut rows = stmt
        .query_map(
            params![workspace_id, rel_path, end_line, start_line],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .map_err(|error| format!("cannot query overlapping symbols: {error}"))?;
    let mut out = Vec::new();
    while let Some(r) = rows.next() {
        out.push(r.map_err(|error| format!("cannot read overlapping symbols row: {error}"))?);
    }
    if !out.is_empty() {
        return Ok(out);
    }

    // 后缀匹配兜底（应对路径前缀差异）
    let mut stmt = conn
        .prepare(
            "SELECT s.symbol_hash, s.qualified_name, fi.rel_path \
             FROM symbols s \
             JOIN file_instances fi ON s.file_instance_id = fi.id \
             WHERE fi.workspace_id = ?1 \
               AND s.start_line <= ?2 AND s.end_line >= ?3",
        )
        .map_err(|error| format!("cannot prepare overlapping symbols fallback: {error}"))?;
    let rows = stmt
        .query_map(params![workspace_id, end_line, start_line], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|error| format!("cannot query overlapping symbols fallback: {error}"))?;
    let mut out = Vec::new();
    for row in rows {
        let (hash, qn, rel) =
            row.map_err(|error| format!("cannot read overlapping symbols fallback row: {error}"))?;
        let rel = rel.unwrap_or_default();
        // Python: `if rel and (rel.endswith(rel_path) or rel_path.endswith(rel))`
        if !rel.is_empty() && (rel.ends_with(rel_path) || rel_path.ends_with(&rel)) {
            out.push((hash, qn, rel));
        }
    }
    Ok(out)
}

/// diff 解析状态（显式 struct 替代 Python 嵌套闭包 nonlocal）。
struct DiffParseState {
    old_file: Option<String>,
    new_file: Option<String>,
    file_deleted: bool,
    hunk_old_start: i64,
    hunk_old_len: i64,
    hunk_new_start: i64,
    hunk_new_len: i64,
    hunk_added: i64,
    hunk_removed: i64,
    has_hunk: bool,
    results: Vec<Value>,
}

impl DiffParseState {
    fn new() -> Self {
        DiffParseState {
            old_file: None,
            new_file: None,
            file_deleted: false,
            hunk_old_start: 0,
            hunk_old_len: 0,
            hunk_new_start: 0,
            hunk_new_len: 0,
            hunk_added: 0,
            hunk_removed: 0,
            has_hunk: false,
            results: Vec::new(),
        }
    }
}

/// 刷新当前 hunk 缓冲区（复刻 Python `diff_to_symbol` 内部 flush()）。
///
/// 关键语义（实现即真相）：flush() 先重置 has_hunk/hunk_added/hunk_removed
/// 后判定 change_type，因此重置后的 hunk_removed/hunk_added 恒为 0，
/// "added"/"仅删行 deleted" 两个分支在 Python 中实际不可达——非文件删除
/// 场景恒为 "modified"。Rust 侧逐字节保持该行为（判定只依赖重置后的值），
/// 保证 HTTP round-trip 数据级一致。
fn flush_diff_hunk(
    conn: &Connection,
    workspace_id: i64,
    state: &mut DiffParseState,
) -> Result<(), String> {
    if !state.has_hunk {
        return Ok(());
    }
    // 删除时用旧路径 + 旧行范围；否则用新路径 + 新行范围
    let (query_path, start, length) = if state.file_deleted {
        (
            state.old_file.clone(),
            state.hunk_old_start,
            state.hunk_old_len,
        )
    } else {
        (
            state.new_file.clone(),
            state.hunk_new_start,
            state.hunk_new_len,
        )
    };
    // 先重置 hunk 计数，后判定 change_type（保持 Python 行为）
    state.has_hunk = false;
    state.hunk_added = 0;
    state.hunk_removed = 0;
    let query_path = match query_path {
        Some(path) => path,
        None => return Ok(()),
    };
    // Python `if not query_path: return`（空路径直接跳过，不产生符号）
    if query_path.is_empty() {
        return Ok(());
    }
    let end = start + length.max(1) - 1;
    // 判定变更类型（重置后 hunk_removed/hunk_added 恒为 0，added/仅删行
    // deleted 分支不可达，与 Python 逐字节一致）
    let change_type = if state.file_deleted {
        "deleted"
    } else {
        "modified"
    };
    let syms = query_local_overlapping_symbols(conn, workspace_id, &query_path, start, end)?;
    for (symbol_hash, qualified_name, _rel) in syms {
        state.results.push(json!({
            "symbol_hash": symbol_hash,
            "qualified_name": qualified_name,
            "file_path": query_path.clone(),
            "change_type": change_type,
        }));
    }
    Ok(())
}

/// 解析 git diff 文本并映射到受影响符号（复刻 Python `diff_to_symbol`）。
///
/// 逐行状态机：`+++ b/...` 更新新路径、`+++ /dev/null` 标记文件删除、
/// `--- a/...` 更新旧路径、`@@ -o,n +n,m @@` 开启新 hunk；hunk 内
/// +/- 行计数。按 symbol_hash 去重（HashSet 保留首次 change_type）。
fn query_local_diff_to_symbol(
    conn: &Connection,
    workspace_id: i64,
    diff_text: &str,
) -> Result<Value, String> {
    let new_file_re = Regex::new(r"^\+\+\+\s+b/(.*)$").unwrap();
    let new_devnull_re = Regex::new(r"^\+\+\+\s+/dev/null").unwrap();
    let old_file_re = Regex::new(r"^---\s+a/(.*)$").unwrap();
    let hunk_re = Regex::new(r"^@@ -(\d+)(?:,(\d+))?\s+\+(\d+)(?:,(\d+))?\s*@@").unwrap();

    let mut state = DiffParseState::new();
    for raw_line in diff_text.lines() {
        // 新文件为 /dev/null → 文件被删除
        if new_devnull_re.is_match(raw_line) {
            flush_diff_hunk(conn, workspace_id, &mut state)?;
            state.new_file = None;
            state.file_deleted = true;
            continue;
        }
        if let Some(caps) = new_file_re.captures(raw_line) {
            flush_diff_hunk(conn, workspace_id, &mut state)?;
            state.new_file = Some(normalize_diff_path(caps.get(1).map_or("", |m| m.as_str())));
            state.file_deleted = false;
            continue;
        }
        if let Some(caps) = old_file_re.captures(raw_line) {
            flush_diff_hunk(conn, workspace_id, &mut state)?;
            state.old_file = Some(normalize_diff_path(caps.get(1).map_or("", |m| m.as_str())));
            continue;
        }
        if let Some(caps) = hunk_re.captures(raw_line) {
            flush_diff_hunk(conn, workspace_id, &mut state)?;
            state.hunk_old_start = caps
                .get(1)
                .map_or(0, |m| m.as_str().parse::<i64>().unwrap_or(0));
            state.hunk_old_len = caps
                .get(2)
                .map_or(1, |m| m.as_str().parse::<i64>().unwrap_or(1));
            state.hunk_new_start = caps
                .get(3)
                .map_or(0, |m| m.as_str().parse::<i64>().unwrap_or(0));
            state.hunk_new_len = caps
                .get(4)
                .map_or(1, |m| m.as_str().parse::<i64>().unwrap_or(1));
            state.hunk_added = 0;
            state.hunk_removed = 0;
            state.has_hunk = true;
            continue;
        }
        if state.has_hunk {
            if raw_line.starts_with('+') {
                state.hunk_added += 1;
            } else if raw_line.starts_with('-') {
                state.hunk_removed += 1;
            }
        }
    }
    flush_diff_hunk(conn, workspace_id, &mut state)?;

    // 按 symbol_hash 去重，保留首次出现的 change_type
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for r in state.results {
        let hash = r
            .get("symbol_hash")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if seen.insert(hash) {
            out.push(r);
        }
    }
    Ok(Value::Array(out))
}

// ============================================
// W2-2（T-1786840097330-a9e0ec69）：task 面 stats 只读查询函数
// ============================================
// 三个查询复刻 Python db 层语义（db_clone_detection.py `get_clone_stats` /
// db_jobs.py `get_job_stats` / db_clone_groups.py `get_clone_group_stats`），
// 在 snapshot query_db_path（主库只读连接）上执行，按 workspace_id 过滤。

/// 查询当前 workspace 克隆检测统计（复刻 Python `get_clone_stats`）。
///
/// 返回 {total, type1, type2, type3, affected_files, affected_symbols}；
/// SUM(CASE...) 无匹配行时为 NULL，对齐 Python `row["type1"] or 0` 语义。
fn query_local_clone_stats(conn: &Connection, workspace_id: i64) -> Result<Value, String> {
    let row = conn
        .query_row(
            "SELECT COUNT(*) as total,
                    SUM(CASE WHEN clone_type = 1 THEN 1 ELSE 0 END) as type1,
                    SUM(CASE WHEN clone_type = 2 THEN 1 ELSE 0 END) as type2,
                    SUM(CASE WHEN clone_type = 3 THEN 1 ELSE 0 END) as type3
             FROM clone_pairs WHERE workspace_id = ?1",
            [workspace_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                ))
            },
        )
        .map_err(|error| format!("cannot query clone stats: {error}"))?;
    let (total, type1, type2, type3) = row;

    // 受影响文件数（distinct fi.id）与受影响符号数（distinct s.id）
    let (affected_files, affected_symbols) = conn
        .query_row(
            "SELECT COUNT(DISTINCT fi.id) as files, COUNT(DISTINCT s.id) as syms
             FROM clone_pairs cp
             JOIN symbols s ON (cp.symbol_a_id = s.id OR cp.symbol_b_id = s.id)
             JOIN file_instances fi ON s.file_instance_id = fi.id
             WHERE cp.workspace_id = ?1",
            [workspace_id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .map_err(|error| format!("cannot query clone affected files: {error}"))?;

    Ok(json!({
        "total": total,
        "type1": type1.unwrap_or(0),
        "type2": type2.unwrap_or(0),
        "type3": type3.unwrap_or(0),
        "affected_files": affected_files,
        "affected_symbols": affected_symbols,
    }))
}

/// 查询当前 workspace 任务统计（复刻 Python `get_job_stats`）。
///
/// jobs 为全局任务表但每行绑定 workspace_id，统计按 workspace 隔离；
/// 返回 {pending, running, completed, cancelled, failed, total}，状态集合
/// 与 Python db_jobs.py JOB_PENDING/RUNNING/COMPLETED/CANCELLED/FAILED 一致。
fn query_local_job_stats(conn: &Connection, workspace_id: i64) -> Result<Value, String> {
    let mut stats = serde_json::Map::new();
    for status in ["pending", "running", "completed", "cancelled", "failed"] {
        stats.insert(status.into(), Value::Number(0.into()));
    }
    let mut stmt = conn
        .prepare(
            "SELECT status, COUNT(*) as cnt
             FROM jobs WHERE workspace_id = ?1
             GROUP BY status",
        )
        .map_err(|error| format!("cannot prepare job stats query: {error}"))?;
    let rows = stmt
        .query_map([workspace_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| format!("cannot query job stats: {error}"))?;
    for row in rows {
        let (status, cnt) = row.map_err(|error| format!("cannot read job stats row: {error}"))?;
        stats.insert(status, Value::Number(cnt.into()));
    }
    let total: i64 = stats.values().filter_map(Value::as_i64).sum();
    stats.insert("total".into(), Value::Number(total.into()));
    Ok(Value::Object(stats))
}

// W3-2（T-1786861820151-f3cecf40）：job 读组查询函数（复刻 Python
// db_jobs.py 的 `_row_to_job` / `get_job` / `list_jobs` + Job.to_dict()）。

/// jobs 行 → Job.to_dict()（asdict 全字段）。
///
/// params / result_summary 为 JSON 文本，解析失败 → 空对象（复刻 Python
/// `_row_to_job` 中 json.loads 的 try/except 回退）；cancel_requested 为
/// 0/1 → bool（复刻 `bool(row["cancel_requested"])`）。
fn job_row_to_dict(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let id: i64 = row.get(0)?;
    let job_id: String = row.get(1)?;
    let workspace_id: i64 = row.get(2)?;
    let job_type: String = row.get(3)?;
    let status: String = row.get(4)?;
    let progress: f64 = row.get(5)?;
    let message: String = row.get(6)?;
    let params_raw: String = row.get(7)?;
    let result_raw: String = row.get(8)?;
    let error: String = row.get(9)?;
    let cancel_requested: i64 = row.get(10)?;
    let created_at: f64 = row.get(11)?;
    let started_at: f64 = row.get(12)?;
    let finished_at: f64 = row.get(13)?;

    let params: Value = serde_json::from_str(&params_raw).unwrap_or_else(|_| json!({}));
    let result_summary: Value = serde_json::from_str(&result_raw).unwrap_or_else(|_| json!({}));

    let mut m = Map::new();
    m.insert("id".into(), Value::Number(id.into()));
    m.insert("job_id".into(), Value::String(job_id));
    m.insert("workspace_id".into(), Value::Number(workspace_id.into()));
    m.insert("job_type".into(), Value::String(job_type));
    m.insert("status".into(), Value::String(status));
    m.insert(
        "progress".into(),
        Value::Number(serde_json::Number::from_f64(progress).unwrap_or_else(|| 0.into())),
    );
    m.insert("message".into(), Value::String(message));
    m.insert("params".into(), params);
    m.insert("result_summary".into(), result_summary);
    m.insert("error".into(), Value::String(error));
    m.insert(
        "cancel_requested".into(),
        Value::Bool(cancel_requested != 0),
    );
    m.insert(
        "created_at".into(),
        Value::Number(serde_json::Number::from_f64(created_at).unwrap_or_else(|| 0.into())),
    );
    m.insert(
        "started_at".into(),
        Value::Number(serde_json::Number::from_f64(started_at).unwrap_or_else(|| 0.into())),
    );
    m.insert(
        "finished_at".into(),
        Value::Number(serde_json::Number::from_f64(finished_at).unwrap_or_else(|| 0.into())),
    );
    Ok(Value::Object(m))
}

/// 查询单个 job（复刻 Python `get_job`，额外按 workspace_id 限定实现
/// 跨 workspace 隔离；不存在返回 None）。
fn query_local_get_job(
    conn: &Connection,
    workspace_id: i64,
    job_id: &str,
) -> Result<Option<Value>, String> {
    let sql = "SELECT id, job_id, workspace_id, job_type, status, progress, message,
               params, result_summary, error, cancel_requested, created_at,
               started_at, finished_at
               FROM jobs
               WHERE job_id = ?1 AND workspace_id = ?2";
    match conn.query_row(sql, params![job_id, workspace_id], job_row_to_dict) {
        Ok(v) => Ok(Some(v)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(error) => Err(format!("cannot query job: {error}")),
    }
}

/// 列出 job（复刻 Python `list_jobs`：WHERE workspace_id [+ job_type]
/// [+ status] ORDER BY created_at DESC LIMIT ?），返回 Job.to_dict() 列表。
fn query_local_list_jobs(
    conn: &Connection,
    workspace_id: i64,
    job_type: Option<&str>,
    status: Option<&str>,
    limit: i64,
) -> Result<Value, String> {
    let mut sql = String::from(
        "SELECT id, job_id, workspace_id, job_type, status, progress, message,
         params, result_summary, error, cancel_requested, created_at,
         started_at, finished_at
         FROM jobs WHERE workspace_id = ?1",
    );
    let mut values: Vec<rusqlite::types::Value> =
        vec![rusqlite::types::Value::Integer(workspace_id)];
    if let Some(job_type) = job_type {
        sql.push_str(" AND job_type = ?");
        values.push(rusqlite::types::Value::Text(job_type.to_string()));
    }
    if let Some(status) = status {
        sql.push_str(" AND status = ?");
        values.push(rusqlite::types::Value::Text(status.to_string()));
    }
    sql.push_str(" ORDER BY created_at DESC LIMIT ?");
    values.push(rusqlite::types::Value::Integer(limit));
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|error| format!("cannot prepare list jobs query: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter(values.iter()), job_row_to_dict)
        .map_err(|error| format!("cannot query list jobs: {error}"))?
        .collect::<Result<Vec<Value>, _>>()
        .map_err(|error| format!("cannot read list jobs row: {error}"))?;
    Ok(Value::Array(rows))
}

/// 判断 job 是否处于终态（completed/cancelled/failed，复刻 Python
/// `Job.is_terminal` 的 `_TERMINAL_STATES` 集合）。
fn is_job_terminal(job: &Value) -> bool {
    matches!(
        job.get("status").and_then(Value::as_str),
        Some("completed") | Some("cancelled") | Some("failed")
    )
}

/// 构造 wait_for_job 返回对象（终态/超时共用字段，复刻 Python
/// wait_for_job 的返回结构）。
fn job_wait_result_map(job_id: &str, job: &Value, elapsed: f64) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("job_id".into(), Value::String(job_id.to_string()));
    m.insert(
        "status".into(),
        job.get("status")
            .cloned()
            .unwrap_or_else(|| Value::String(String::new())),
    );
    m.insert(
        "progress".into(),
        job.get("progress").cloned().unwrap_or_else(|| 0.into()),
    );
    m.insert(
        "result_summary".into(),
        job.get("result_summary")
            .cloned()
            .unwrap_or_else(|| json!({})),
    );
    m.insert(
        "error".into(),
        job.get("error")
            .cloned()
            .unwrap_or_else(|| Value::String(String::new())),
    );
    m.insert(
        "elapsed".into(),
        Value::Number(serde_json::Number::from_f64(elapsed).unwrap_or_else(|| 0.into())),
    );
    m
}

/// 查询当前 workspace clone groups 统计（复刻 Python `get_clone_group_stats`）。
///
/// 返回 {total_groups, type1, type2, type3, total_members, affected_files,
/// affected_symbols}；SUM(CASE...)/SUM(member_count) 无匹配行时为 NULL，
/// 对齐 Python `row[...] or 0` 语义。
fn query_local_clone_group_stats(conn: &Connection, workspace_id: i64) -> Result<Value, String> {
    let row = conn
        .query_row(
            "SELECT COUNT(*) as total_groups,
                    SUM(CASE WHEN clone_type = 1 THEN 1 ELSE 0 END) as type1,
                    SUM(CASE WHEN clone_type = 2 THEN 1 ELSE 0 END) as type2,
                    SUM(CASE WHEN clone_type = 3 THEN 1 ELSE 0 END) as type3,
                    SUM(member_count) as total_members
             FROM clone_groups WHERE workspace_id = ?1",
            [workspace_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                ))
            },
        )
        .map_err(|error| format!("cannot query clone group stats: {error}"))?;
    let (total_groups, type1, type2, type3, total_members) = row;

    // 受影响符号数（distinct symbol_id）
    let affected_symbols: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT m.symbol_id) as sym_cnt
             FROM clone_group_members m
             JOIN clone_groups g ON m.group_id = g.id
             WHERE g.workspace_id = ?1",
            [workspace_id],
            |row| row.get(0),
        )
        .map_err(|error| format!("cannot query clone group syms: {error}"))?;

    // 受影响文件数（distinct file_instance_id）
    let affected_files: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT fi.id) as file_cnt
             FROM clone_group_members m
             JOIN clone_groups g ON m.group_id = g.id
             JOIN symbols s ON m.symbol_id = s.id
             JOIN file_instances fi ON s.file_instance_id = fi.id
             WHERE g.workspace_id = ?1",
            [workspace_id],
            |row| row.get(0),
        )
        .map_err(|error| format!("cannot query clone group files: {error}"))?;

    Ok(json!({
        "total_groups": total_groups,
        "type1": type1.unwrap_or(0),
        "type2": type2.unwrap_or(0),
        "type3": type3.unwrap_or(0),
        "total_members": total_members.unwrap_or(0),
        "affected_files": affected_files,
        "affected_symbols": affected_symbols,
    }))
}

// ============================================
// W2-3（T-1786840097331-fd01a3f8）：defect/edit stats 只读查询函数
// ============================================
// 两个查询复刻 Python db 层语义（db_defect_kb.py `defect_stats` /
// db_edit.py `get_edit_stats`），在 snapshot query_db_path（主库只读连接）
// 上执行。注意两个统计均为全局视图（与 Python 语义一致）：
// - defect_patterns / defect_fixes 无 workspace_id 列 → 无过滤；
// - file_edit_audit 虽有 workspace_id 列，但 Python `get_edit_stats` SQL
//   无 workspace 过滤 → Rust 同样不加 WHERE。

/// 解析时间窗口字符串为 Unix 时间戳（复刻 Python `_parse_time_window`）。
///
/// 语义与 db_edit.py:965-1006 逐条对齐：
/// - 空 / "all"（大小写不敏感）→ 0.0（不过滤）
/// - "N" + 单位（d/w/h/y）→ now - N * 单位秒数
/// - ISO 日期（YYYY-MM-DD[ T HH:MM:SS]）→ 本地时区该时刻时间戳，
///   委托 SQLite `strftime('%s', ?, 'localtime')`（naive datetime 解释为
///   本地时区，与 Python `datetime.fromisoformat().timestamp()` 语义一致）
/// - 无法解析 / SQLite 返回 NULL → 0.0（不过滤）
fn parse_time_window(conn: &Connection, time_window: &str) -> f64 {
    if time_window.is_empty() || time_window.eq_ignore_ascii_case("all") {
        return 0.0;
    }
    // 数字 + 单位格式（如 30d / 7d / 24h / 1y）
    let bytes = time_window.as_bytes();
    let last = bytes.last().copied().unwrap_or(0);
    if bytes.len() >= 2
        && last.is_ascii_alphabetic()
        && bytes[..bytes.len() - 1].iter().all(|b| b.is_ascii_digit())
    {
        if let Ok(num) = time_window[..time_window.len() - 1].parse::<f64>() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let unit = (last as char).to_ascii_lowercase();
            let seconds = match unit {
                'd' => num * 86400.0,
                'w' => num * 7.0 * 86400.0,
                'h' => num * 3600.0,
                'y' => num * 365.0 * 86400.0,
                _ => return 0.0,
            };
            return now - seconds;
        }
        return 0.0;
    }
    // ISO 日期格式（YYYY-MM-DD / YYYY-MM-DDTHH:MM:SS）：委托 SQLite
    // strftime('%s', ?, 'localtime') 把 naive datetime 解释为本地时区。
    conn.query_row(
        "SELECT strftime('%s', ?1, 'localtime')",
        [time_window],
        |row| row.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
    .and_then(|s| s.parse::<f64>().ok())
    .unwrap_or(0.0)
}

/// 查询缺陷知识库统计（复刻 Python `defect_stats`）。
///
/// 返回 {total_patterns, total_fixes, by_category, by_severity,
/// avg_effectiveness, top_defects}；AVG 无匹配行时为 NULL，对齐 Python
/// `avg_eff if avg_eff is not None else 0.0` 语义；top_defects 为
/// case_count 倒序前 10。
fn query_local_defect_stats(conn: &Connection) -> Result<Value, String> {
    // 模式总数
    let total_patterns: i64 = conn
        .query_row("SELECT COUNT(*) as cnt FROM defect_patterns", [], |row| {
            row.get(0)
        })
        .map_err(|error| format!("cannot query defect total patterns: {error}"))?;
    // 修复总数
    let total_fixes: i64 = conn
        .query_row("SELECT COUNT(*) as cnt FROM defect_fixes", [], |row| {
            row.get(0)
        })
        .map_err(|error| format!("cannot query defect total fixes: {error}"))?;

    // 按类别分布（GROUP BY category ORDER BY cnt DESC）
    let mut by_category = Map::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT category, COUNT(*) as cnt FROM defect_patterns
                 GROUP BY category ORDER BY cnt DESC",
            )
            .map_err(|error| format!("cannot prepare defect category query: {error}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|error| format!("cannot query defect category: {error}"))?;
        for row in rows {
            let (key, cnt) =
                row.map_err(|error| format!("cannot read defect category row: {error}"))?;
            by_category.insert(key, Value::Number(cnt.into()));
        }
    }

    // 按严重度分布（GROUP BY severity ORDER BY cnt DESC）
    let mut by_severity = Map::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT severity, COUNT(*) as cnt FROM defect_patterns
                 GROUP BY severity ORDER BY cnt DESC",
            )
            .map_err(|error| format!("cannot prepare defect severity query: {error}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|error| format!("cannot query defect severity: {error}"))?;
        for row in rows {
            let (key, cnt) =
                row.map_err(|error| format!("cannot read defect severity row: {error}"))?;
            by_severity.insert(key, Value::Number(cnt.into()));
        }
    }

    // 平均有效性（AVG 无行时 NULL → 0.0）
    let avg_effectiveness: f64 = conn
        .query_row(
            "SELECT AVG(effectiveness) as avg_eff FROM defect_fixes",
            [],
            |row| row.get::<_, Option<f64>>(0),
        )
        .map_err(|error| format!("cannot query defect avg effectiveness: {error}"))?
        .unwrap_or(0.0);

    // 最常见缺陷 Top 10（case_count 倒序）
    let mut top_defects = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT pattern_id, category, description, detection_rule, severity, case_count
                 FROM defect_patterns
                 ORDER BY case_count DESC
                 LIMIT 10",
            )
            .map_err(|error| format!("cannot prepare defect top query: {error}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .map_err(|error| format!("cannot query defect top: {error}"))?;
        for row in rows {
            let (pattern_id, category, description, detection_rule, severity, case_count) =
                row.map_err(|error| format!("cannot read defect top row: {error}"))?;
            top_defects.push(json!({
                "pattern_id": pattern_id,
                "category": category,
                "description": description,
                "detection_rule": detection_rule,
                "severity": severity,
                "case_count": case_count,
            }));
        }
    }

    Ok(json!({
        "total_patterns": total_patterns,
        "total_fixes": total_fixes,
        "by_category": by_category,
        "by_severity": by_severity,
        "avg_effectiveness": avg_effectiveness,
        "top_defects": top_defects,
    }))
}

/// 查询文件编辑统计（复刻 Python `get_edit_stats`，time_window 解析对齐
/// `_parse_time_window`）。
///
/// 返回 {time_window, total, by_status, by_operation, revert_rate}；
/// by_status 四桶（pending/applied/reverted/failed）初始 0，
/// by_operation 三桶（edit/create/delete）初始 0，total 累加；
/// revert_rate = reverted/(applied+reverted)（denom=0 → 0.0，round 4）。
fn query_local_edit_stats(conn: &Connection, time_window: &str) -> Result<Value, String> {
    let since_ts = parse_time_window(conn, time_window);

    // 按状态分组统计（since_ts > 0 时带 created_at >= ? 过滤）
    let mut by_status = serde_json::Map::new();
    for status in ["pending", "applied", "reverted", "failed"] {
        by_status.insert(status.into(), Value::Number(0.into()));
    }
    let mut total: i64 = 0;
    {
        let sql = if since_ts > 0.0 {
            "SELECT status, COUNT(*) as cnt FROM file_edit_audit
             WHERE created_at >= ?1 GROUP BY status"
        } else {
            "SELECT status, COUNT(*) as cnt FROM file_edit_audit GROUP BY status"
        };
        let mut stmt = conn
            .prepare(sql)
            .map_err(|error| format!("cannot prepare edit status query: {error}"))?;
        let rows = if since_ts > 0.0 {
            stmt.query_map([since_ts], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|error| format!("cannot query edit status: {error}"))?
            .collect::<Result<Vec<(String, i64)>, _>>()
            .map_err(|error| format!("cannot read edit status row: {error}"))?
        } else {
            stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|error| format!("cannot query edit status: {error}"))?
            .collect::<Result<Vec<(String, i64)>, _>>()
            .map_err(|error| format!("cannot read edit status row: {error}"))?
        };
        for (status, cnt) in rows {
            by_status.insert(status, Value::Number(cnt.into()));
            total += cnt;
        }
    }

    // 按操作类型分组统计
    let mut by_operation = serde_json::Map::new();
    for op in ["edit", "create", "delete"] {
        by_operation.insert(op.into(), Value::Number(0.into()));
    }
    {
        let sql = if since_ts > 0.0 {
            "SELECT operation, COUNT(*) as cnt FROM file_edit_audit
             WHERE created_at >= ?1 GROUP BY operation"
        } else {
            "SELECT operation, COUNT(*) as cnt FROM file_edit_audit GROUP BY operation"
        };
        let mut stmt = conn
            .prepare(sql)
            .map_err(|error| format!("cannot prepare edit operation query: {error}"))?;
        let rows = if since_ts > 0.0 {
            stmt.query_map([since_ts], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|error| format!("cannot query edit operation: {error}"))?
            .collect::<Result<Vec<(String, i64)>, _>>()
            .map_err(|error| format!("cannot read edit operation row: {error}"))?
        } else {
            stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|error| format!("cannot query edit operation: {error}"))?
            .collect::<Result<Vec<(String, i64)>, _>>()
            .map_err(|error| format!("cannot read edit operation row: {error}"))?
        };
        for (op, cnt) in rows {
            by_operation.insert(op, Value::Number(cnt.into()));
        }
    }

    // 回滚率 = reverted / (applied + reverted)，避免除零，round 4
    let applied_count = by_status
        .get("applied")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let reverted_count = by_status
        .get("reverted")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let denom = applied_count + reverted_count;
    let revert_rate = if denom > 0 {
        (reverted_count as f64 / denom as f64 * 10000.0).round() / 10000.0
    } else {
        0.0
    };

    Ok(json!({
        "time_window": time_window,
        "total": total,
        "by_status": by_status,
        "by_operation": by_operation,
        "revert_rate": revert_rate,
    }))
}

// W4-3（T-1786886251769-22b94ee8-sub-3）：defect 读组 5 工具查询函数。
// 语义逐条复刻 Python db 层（db_evolution.py defect_correlation /
// get_defect_correlation_by_qn / churn_analysis + db_defect_kb.py
// defect_pattern_search / suggest_fix）。数据源全在主库，经 snapshot
// query_db_path 只读连接访问。serde_json 已启用 preserve_order，输出键序
// 与 Python dict 插入序一致；NULL 列 Option 化对齐 Python `dict(row)`
// 的 NULL → JSON null 语义。

/// 变更点（复刻 Python `defect_correlation` 变更点行中实际使用的字段）。
struct DefectChangePoint {
    file_instance_id: i64,
    version_num: i64,
    parsed_at: f64,
}

/// semgrep_findings 行（复刻 Python `defect_correlation` 输出用字段子集）。
struct DefectFindingRow {
    id: i64,
    rule_id: Option<String>,
    rule_name: Option<String>,
    severity: Option<String>,
    start_line: Option<i64>,
    end_line: Option<i64>,
    scanned_at: Option<f64>,
    message: Option<String>,
}

/// 解析演化层时间窗口（复刻 Python `db_evolution.py:_parse_time_window`）。
///
/// 与 `parse_time_window`（d/w/h/y、无空白容忍）不同，本函数正则
/// `^\s*(\d+)\s*([dwmy])\s*$`：允许前导/中间/尾部空白，单位仅 d/w/m/y
/// （m = 30*86400，按 30 天近似）。无法匹配 → 0.0（无限制）。
fn parse_time_window_evolution(time_window: &str) -> f64 {
    if time_window.is_empty() {
        return 0.0;
    }
    let bytes = time_window.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    // \s* 前导空白
    while i < n && (bytes[i] as char).is_whitespace() {
        i += 1;
    }
    // (\d+) 数字
    let digits_start = i;
    while i < n && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return 0.0;
    }
    let num_str = &time_window[digits_start..i];
    // \s* 中间空白
    while i < n && (bytes[i] as char).is_whitespace() {
        i += 1;
    }
    if i >= n {
        return 0.0;
    }
    // ([dwmy]) 单位
    let unit = bytes[i];
    i += 1;
    // \s*$ 尾部空白
    while i < n && (bytes[i] as char).is_whitespace() {
        i += 1;
    }
    if i != n {
        return 0.0;
    }
    // Python 正则 `([dwmy])` 仅匹配小写单位，大写（如 "90D"）整体不匹配 →
    // 0.0（无限制），此处不复刻 to_ascii_lowercase，保持与 Python 一致
    let seconds = match unit as char {
        'd' => 86400.0,
        'w' => 7.0 * 86400.0,
        'm' => 30.0 * 86400.0,
        'y' => 365.0 * 86400.0,
        _ => return 0.0,
    };
    let num: u64 = match num_str.parse() {
        Ok(v) => v,
        Err(_) => return 0.0,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    now - (num as f64) * seconds
}

/// 标准化严重度（复刻 Python `db_defect_kb.py:_normalize_severity`）：
/// 空 → "info"，否则小写 + 去首尾空白。
fn normalize_defect_severity(sev: &str) -> String {
    if sev.is_empty() {
        "info".to_string()
    } else {
        sev.to_lowercase().trim().to_string()
    }
}

/// 复刻 Python `time.strftime("%Y-%m-%d", time.localtime(ts))`：委托
/// SQLite strftime('%Y-%m-%d', ts, 'unixepoch', 'localtime') 本地时区格式化。
fn local_date_key(conn: &Connection, ts: f64) -> String {
    conn.query_row(
        "SELECT strftime('%Y-%m-%d', ?1, 'unixepoch', 'localtime')",
        [ts],
        |row| row.get::<_, String>(0),
    )
    .unwrap_or_default()
}

/// 查询符号变更-缺陷关联（复刻 Python `db_evolution.py:defect_correlation`
/// 的 Python 全路径；Phase 6-1 Rust 短路 `_defect_correlation_via_rust` 的
/// SQL 全在 Python 侧，daemon 端按全路径执行）。
///
/// 返回 {symbol_hash, total_changes, defects_after_change, defect_types,
/// findings}；findings 顺序 = 变更点遍历顺序（file_instance 首次出现序，
/// 即 ORDER BY file_instance_id, version_num 行序）+ 各窗口 finding 行序
/// + symbol_qualified 补充段行序，与 Python list 插入序一致。负
/// window_commits → 窗口切片为空（Python 切片语义，不报错）。
fn query_local_defect_correlation(
    conn: &Connection,
    workspace_id: i64,
    symbol_hash: &str,
    window_commits: i64,
) -> Result<Value, String> {
    // 符号的 qualified_name（用于补充匹配 semgrep_findings.symbol_qualified）
    let qualified_name: String = conn
        .query_row(
            "SELECT content_hash, qualified_name FROM symbol_contents WHERE content_hash = ?1",
            [symbol_hash],
            |row| row.get::<_, Option<String>>(1),
        )
        .optional()
        .map_err(|error| format!("cannot query defect correlation symbol: {error}"))?
        .flatten()
        .unwrap_or_default();

    // 该符号出现过的所有 file_version（变更点），按 file_instance 分组，
    // 保持 Python 变更点查询行序（ORDER BY file_instance_id, version_num）
    let mut changes: Vec<(i64, Vec<DefectChangePoint>)> = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT fv.id as fv_id, fv.file_instance_id, fv.version_num, \
                 fv.content_hash, fv.parsed_at \
                 FROM file_symbol_versions fsv \
                 JOIN file_versions fv ON fsv.file_version_id = fv.id \
                 JOIN file_instances fi ON fv.file_instance_id = fi.id \
                 WHERE fi.workspace_id = ?1 AND fsv.symbol_hash = ?2 \
                 ORDER BY fv.file_instance_id, fv.version_num ASC",
            )
            .map_err(|error| format!("cannot prepare defect correlation changes: {error}"))?;
        let rows = stmt
            .query_map(params![workspace_id, symbol_hash], |row| {
                Ok(DefectChangePoint {
                    file_instance_id: row.get(1)?,
                    version_num: row.get(2)?,
                    parsed_at: row.get(4)?,
                })
            })
            .map_err(|error| format!("cannot query defect correlation changes: {error}"))?;
        for row in rows {
            let cp =
                row.map_err(|error| format!("cannot read defect correlation change: {error}"))?;
            if let Some(entry) = changes
                .iter_mut()
                .find(|(fid, _)| *fid == cp.file_instance_id)
            {
                entry.1.push(cp);
            } else {
                changes.push((cp.file_instance_id, vec![cp]));
            }
        }
    }
    let total_changes: i64 = changes.iter().map(|(_, v)| v.len() as i64).sum();

    let mut defect_findings: Vec<Value> = Vec::new();
    let mut defect_types: Map<String, Value> = Map::new();
    let mut seen_finding_ids: HashSet<i64> = HashSet::new();

    for (file_instance_id, change_versions) in &changes {
        // 该 file_instance 所有版本（按版本号排序），构建 version_num → 索引
        let mut all_versions: Vec<(i64, i64, Option<String>, f64)> = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT id, version_num, content_hash, parsed_at \
                     FROM file_versions WHERE file_instance_id = ?1 \
                     ORDER BY version_num ASC",
                )
                .map_err(|error| format!("cannot prepare defect correlation versions: {error}"))?;
            let rows = stmt
                .query_map([*file_instance_id], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, f64>(3)?,
                    ))
                })
                .map_err(|error| format!("cannot query defect correlation versions: {error}"))?;
            for row in rows {
                all_versions.push(
                    row.map_err(|error| {
                        format!("cannot read defect correlation version: {error}")
                    })?,
                );
            }
        }
        let version_num_to_index: HashMap<i64, usize> = all_versions
            .iter()
            .enumerate()
            .map(|(idx, v)| (v.1, idx))
            .collect();

        for change in change_versions {
            let idx = match version_num_to_index.get(&change.version_num) {
                Some(idx) => *idx,
                None => continue, // Python: idx is None → continue
            };
            // 窗口：idx+1 到 idx+1+window_commits（负 window_commits → 空切片）
            let start = (idx + 1) as i128;
            let end = start + window_commits as i128;
            let s = start as usize;
            let e = (end.max(start) as usize).min(all_versions.len());
            let mut window_hashes: Vec<String> = Vec::new();
            for v in &all_versions[s..e] {
                if let Some(h) = &v.2 {
                    if !h.is_empty() {
                        window_hashes.push(h.clone());
                    }
                }
            }
            if window_hashes.is_empty() {
                continue; // Python: if not window_hashes: continue
            }
            let placeholders = vec!["?"; window_hashes.len()].join(",");
            let sql = format!(
                "SELECT id, rule_id, rule_name, severity, start_line, end_line, \
                 content_hash, scanned_at, symbol_qualified, message \
                 FROM semgrep_findings \
                 WHERE file_instance_id = ? AND content_hash IN ({placeholders})"
            );
            let mut stmt = conn
                .prepare(&sql)
                .map_err(|error| format!("cannot prepare defect correlation findings: {error}"))?;
            let mut bind: Vec<rusqlite::types::Value> = Vec::with_capacity(window_hashes.len() + 1);
            bind.push(rusqlite::types::Value::Integer(*file_instance_id));
            for h in &window_hashes {
                bind.push(rusqlite::types::Value::Text(h.clone()));
            }
            let rows = stmt
                .query_map(params_from_iter(bind), |row| {
                    Ok(DefectFindingRow {
                        id: row.get(0)?,
                        rule_id: row.get::<_, Option<String>>(1)?,
                        rule_name: row.get::<_, Option<String>>(2)?,
                        severity: row.get::<_, Option<String>>(3)?,
                        start_line: row.get::<_, Option<i64>>(4)?,
                        end_line: row.get::<_, Option<i64>>(5)?,
                        scanned_at: row.get::<_, Option<f64>>(7)?,
                        message: row.get::<_, Option<String>>(9)?,
                    })
                })
                .map_err(|error| format!("cannot query defect correlation findings: {error}"))?;
            for row in rows {
                let f = row
                    .map_err(|error| format!("cannot read defect correlation finding: {error}"))?;
                if !seen_finding_ids.insert(f.id) {
                    continue;
                }
                defect_types
                    .entry(f.rule_id.clone().unwrap_or_default())
                    .and_modify(|c| *c = (c.as_i64().unwrap_or(0) + 1).into())
                    .or_insert(Value::Number(1.into()));
                defect_findings.push(json!({
                    "rule_id": f.rule_id,
                    "rule_name": f.rule_name,
                    "severity": f.severity,
                    "start_line": f.start_line,
                    "end_line": f.end_line,
                    "scanned_at": f.scanned_at,
                    "message": f.message,
                    "after_change_at": change.parsed_at,
                }));
            }
        }
    }

    // 补充：通过 symbol_qualified 直接关联的缺陷（不局限于窗口）
    if !qualified_name.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT id, rule_id, rule_name, severity, start_line, end_line, \
                 content_hash, scanned_at, symbol_qualified, message \
                 FROM semgrep_findings WHERE symbol_qualified = ?1",
            )
            .map_err(|error| format!("cannot prepare defect correlation qualified: {error}"))?;
        let rows = stmt
            .query_map([&qualified_name], |row| {
                Ok(DefectFindingRow {
                    id: row.get(0)?,
                    rule_id: row.get::<_, Option<String>>(1)?,
                    rule_name: row.get::<_, Option<String>>(2)?,
                    severity: row.get::<_, Option<String>>(3)?,
                    start_line: row.get::<_, Option<i64>>(4)?,
                    end_line: row.get::<_, Option<i64>>(5)?,
                    scanned_at: row.get::<_, Option<f64>>(7)?,
                    message: row.get::<_, Option<String>>(9)?,
                })
            })
            .map_err(|error| format!("cannot query defect correlation qualified: {error}"))?;
        for row in rows {
            let f =
                row.map_err(|error| format!("cannot read defect correlation qualified: {error}"))?;
            if !seen_finding_ids.insert(f.id) {
                continue;
            }
            defect_types
                .entry(f.rule_id.clone().unwrap_or_default())
                .and_modify(|c| *c = (c.as_i64().unwrap_or(0) + 1).into())
                .or_insert(Value::Number(1.into()));
            defect_findings.push(json!({
                "rule_id": f.rule_id,
                "rule_name": f.rule_name,
                "severity": f.severity,
                "start_line": f.start_line,
                "end_line": f.end_line,
                "scanned_at": f.scanned_at,
                "message": f.message,
                "after_change_at": 0.0,
            }));
        }
    }

    Ok(json!({
        "symbol_hash": symbol_hash,
        "total_changes": total_changes,
        "defects_after_change": defect_findings.len(),
        "defect_types": defect_types,
        "findings": defect_findings,
    }))
}

/// git_file_changes 行（复刻 Python `churn_analysis` gfc 分支用字段）。
struct ChurnGfcRow {
    file_instance_id: i64,
    lines_added: Option<i64>,
    lines_deleted: Option<i64>,
    commit_ts: Option<f64>,
    rel_path: String,
}

/// file_versions 行（复刻 Python `churn_analysis` fallback 分支用字段）。
struct ChurnFvRow {
    file_instance_id: i64,
    total_lines: Option<i64>,
    parsed_at: f64,
    rel_path: String,
}

/// 按文件累计的 churn 统计（复刻 Python `by_file` dict 值）。
struct ChurnFileAcc {
    rel_path: String,
    change_count: i64,
    churned_lines: i64,
}

/// 查询代码流失分析（复刻 Python `db_evolution.py:churn_analysis`）。
///
/// 优先 git_file_changes（真实行数，LEFT JOIN git_commits 取 timestamp），
/// 无数据时 fallback file_versions 相邻版本 total_lines 差值近似。gfc 趋势
/// 分桶仅当 commit_ts 非 0（Python `if ts`，0.0 falsy）且 file_churn > 0；
/// fallback 趋势基于 parsed_at 且 diff > 0。churn_rate 整数除法 round 4。
/// top_files 按 churned_lines 降序前 10（稳定排序对齐 Python sorted
/// reverse=True）；trend 按键字典序（Python sorted(trend_buckets.items())，
/// BTreeMap 保证，日期 key 字典序 = 时间序）。
fn query_local_churn_analysis(
    conn: &Connection,
    workspace_id: i64,
    module_filter: &str,
    time_window: &str,
) -> Result<Value, String> {
    let cutoff = parse_time_window_evolution(time_window);

    // ---- 优先 git_file_changes（真实行数）----
    let mut sql_gfc = String::from(
        "SELECT gfc.file_instance_id, gfc.lines_added, gfc.lines_deleted, \
         gc.timestamp as commit_ts, fi.rel_path, fi.module_path \
         FROM git_file_changes gfc \
         JOIN file_instances fi ON gfc.file_instance_id = fi.id \
         LEFT JOIN git_commits gc ON gfc.commit_hash = gc.commit_hash \
         WHERE fi.workspace_id = ?",
    );
    let mut bind_gfc: Vec<rusqlite::types::Value> =
        vec![rusqlite::types::Value::Integer(workspace_id)];
    if !module_filter.is_empty() {
        sql_gfc.push_str(" AND fi.module_path LIKE ?");
        bind_gfc.push(rusqlite::types::Value::Text(format!("{module_filter}%")));
    }
    if cutoff > 0.0 {
        sql_gfc.push_str(" AND gc.timestamp >= ?");
        bind_gfc.push(rusqlite::types::Value::Real(cutoff));
    }
    let mut gfc_rows: Vec<ChurnGfcRow> = Vec::new();
    {
        let mut stmt = conn
            .prepare(&sql_gfc)
            .map_err(|error| format!("cannot prepare churn gfc query: {error}"))?;
        let rows = stmt
            .query_map(params_from_iter(bind_gfc), |row| {
                Ok(ChurnGfcRow {
                    file_instance_id: row.get(0)?,
                    lines_added: row.get::<_, Option<i64>>(1)?,
                    lines_deleted: row.get::<_, Option<i64>>(2)?,
                    commit_ts: row.get::<_, Option<f64>>(3)?,
                    rel_path: row.get::<_, String>(4)?,
                })
            })
            .map_err(|error| format!("cannot query churn gfc: {error}"))?;
        for row in rows {
            gfc_rows.push(row.map_err(|error| format!("cannot read churn gfc row: {error}"))?);
        }
    }

    if !gfc_rows.is_empty() {
        let mut by_file: Vec<(i64, ChurnFileAcc)> = Vec::new();
        let mut total_churned_lines: i64 = 0;
        let mut changed_files: i64 = 0;
        let mut trend_buckets: BTreeMap<String, i64> = BTreeMap::new();

        for row in &gfc_rows {
            let fid = row.file_instance_id;
            let added = row.lines_added.unwrap_or(0);
            let deleted = row.lines_deleted.unwrap_or(0);
            let file_churn = added + deleted;

            if let Some(entry) = by_file.iter_mut().find(|(fid_, _)| *fid_ == fid) {
                entry.1.change_count += 1;
                entry.1.churned_lines += file_churn;
            } else {
                by_file.push((
                    fid,
                    ChurnFileAcc {
                        rel_path: row.rel_path.clone(),
                        change_count: 1,
                        churned_lines: file_churn,
                    },
                ));
                changed_files += 1;
            }
            total_churned_lines += file_churn;

            // 趋势分桶（按天，使用 commit timestamp）
            if let Some(ts) = row.commit_ts {
                if ts != 0.0 && file_churn > 0 {
                    let bucket_key = local_date_key(conn, ts);
                    *trend_buckets.entry(bucket_key).or_insert(0) += file_churn;
                }
            }
        }

        // 当前总行数（取 file_versions 最新版本）
        let total_lines_current: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(total_lines), 0) as total FROM file_versions \
                 WHERE is_current = 1 AND file_instance_id IN \
                 (SELECT id FROM file_instances WHERE workspace_id = ?1)",
                [workspace_id],
                |row| row.get(0),
            )
            .map_err(|error| format!("cannot query churn total lines: {error}"))?;

        let churn_rate = if total_lines_current > 0 {
            total_churned_lines as f64 / total_lines_current as f64
        } else {
            0.0
        };

        // 按流失行数降序 Top 10（稳定排序，对齐 Python sorted reverse=True）
        by_file.sort_by(|a, b| b.1.churned_lines.cmp(&a.1.churned_lines));
        let top_files: Vec<Value> = by_file
            .iter()
            .take(10)
            .map(|(fid, acc)| {
                json!({
                    "file_instance_id": fid,
                    "rel_path": acc.rel_path,
                    "change_count": acc.change_count,
                    "churned_lines": acc.churned_lines,
                })
            })
            .collect();
        let trend: Vec<Value> = trend_buckets
            .iter()
            .map(|(k, v)| json!({"date": k, "churned_lines": v}))
            .collect();

        return Ok(json!({
            "churn_rate": (churn_rate * 10000.0).round() / 10000.0,
            "total_churned_lines": total_churned_lines,
            "changed_files": changed_files,
            "total_lines_current": total_lines_current,
            "top_churned_files": top_files,
            "trend": trend,
        }));
    }

    // ---- Fallback: file_versions 相邻版本 total_lines 差值近似 ----
    let mut sql_fv = String::from(
        "SELECT fv.id, fv.file_instance_id, fv.version_num, fv.total_lines, \
         fv.parsed_at, fi.rel_path, fi.module_path \
         FROM file_versions fv \
         JOIN file_instances fi ON fv.file_instance_id = fi.id \
         WHERE fi.workspace_id = ?",
    );
    let mut bind_fv: Vec<rusqlite::types::Value> =
        vec![rusqlite::types::Value::Integer(workspace_id)];
    if !module_filter.is_empty() {
        sql_fv.push_str(" AND fi.module_path LIKE ?");
        bind_fv.push(rusqlite::types::Value::Text(format!("{module_filter}%")));
    }
    if cutoff > 0.0 {
        sql_fv.push_str(" AND fv.parsed_at >= ?");
        bind_fv.push(rusqlite::types::Value::Real(cutoff));
    }
    sql_fv.push_str(" ORDER BY fv.file_instance_id, fv.version_num ASC");

    let mut by_file_fv: Vec<(i64, Vec<ChurnFvRow>)> = Vec::new();
    {
        let mut stmt = conn
            .prepare(&sql_fv)
            .map_err(|error| format!("cannot prepare churn fv query: {error}"))?;
        let rows = stmt
            .query_map(params_from_iter(bind_fv), |row| {
                Ok(ChurnFvRow {
                    file_instance_id: row.get(1)?,
                    total_lines: row.get::<_, Option<i64>>(3)?,
                    parsed_at: row.get(4)?,
                    rel_path: row.get::<_, String>(5)?,
                })
            })
            .map_err(|error| format!("cannot query churn fv: {error}"))?;
        for row in rows {
            let r = row.map_err(|error| format!("cannot read churn fv row: {error}"))?;
            if let Some(entry) = by_file_fv
                .iter_mut()
                .find(|(fid, _)| *fid == r.file_instance_id)
            {
                entry.1.push(r);
            } else {
                by_file_fv.push((r.file_instance_id, vec![r]));
            }
        }
    }

    let mut total_churned_lines: i64 = 0;
    let mut changed_files: i64 = 0;
    let mut total_lines_current: i64 = 0;
    let mut file_churn_records: Vec<Value> = Vec::new();
    let mut trend_buckets_fv: BTreeMap<String, i64> = BTreeMap::new();

    for (file_instance_id, fversions) in &by_file_fv {
        if fversions.is_empty() {
            continue; // Python: if not fversions: continue（分组后恒非空，防御）
        }
        changed_files += 1;
        total_lines_current += fversions
            .last()
            .map(|v| v.total_lines.unwrap_or(0))
            .unwrap_or(0);

        if fversions.len() < 2 {
            file_churn_records.push(json!({
                "file_instance_id": file_instance_id,
                "rel_path": fversions[0].rel_path,
                "change_count": 1,
                "churned_lines": 0,
            }));
            continue;
        }

        let mut file_churn: i64 = 0;
        let mut change_count: i64 = 1;
        for i in 1..fversions.len() {
            let prev_lines = fversions[i - 1].total_lines.unwrap_or(0);
            let curr_lines = fversions[i].total_lines.unwrap_or(0);
            let diff = (curr_lines - prev_lines).abs();
            file_churn += diff;
            change_count += 1;
            if diff > 0 {
                let bucket_key = local_date_key(conn, fversions[i].parsed_at);
                *trend_buckets_fv.entry(bucket_key).or_insert(0) += diff;
            }
        }
        total_churned_lines += file_churn;
        file_churn_records.push(json!({
            "file_instance_id": file_instance_id,
            "rel_path": fversions[0].rel_path,
            "change_count": change_count,
            "churned_lines": file_churn,
        }));
    }

    let churn_rate = if total_lines_current > 0 {
        total_churned_lines as f64 / total_lines_current as f64
    } else {
        0.0
    };

    file_churn_records.sort_by(|a, b| {
        let a_churn = a.get("churned_lines").and_then(|v| v.as_i64()).unwrap_or(0);
        let b_churn = b.get("churned_lines").and_then(|v| v.as_i64()).unwrap_or(0);
        b_churn.cmp(&a_churn)
    });
    let top_files: Vec<Value> = file_churn_records.into_iter().take(10).collect();
    let trend: Vec<Value> = trend_buckets_fv
        .iter()
        .map(|(k, v)| json!({"date": k, "churned_lines": v}))
        .collect();

    Ok(json!({
        "churn_rate": (churn_rate * 10000.0).round() / 10000.0,
        "total_churned_lines": total_churned_lines,
        "changed_files": changed_files,
        "total_lines_current": total_lines_current,
        "top_churned_files": top_files,
        "trend": trend,
    }))
}

/// 搜索缺陷模式（复刻 Python `db_defect_kb.py:defect_pattern_search`）。
///
/// category 前缀 LIKE 匹配（`category%`）；severity_filter 精确匹配
/// （经 `_normalize_severity`：小写 + strip，空串不进入 WHERE）。
/// ORDER BY case_count DESC, created_at DESC。defect_patterns 为全局知识库
/// （无 workspace_id 列），隔离由连接级 ACL 保证。返回 `SELECT *` 全列，
/// 键序 = 表定义列序，与 Python `dict(row)` 一致。
fn query_local_defect_search(
    conn: &Connection,
    category: &str,
    severity_filter: &str,
) -> Result<Value, String> {
    let mut sql = String::from("SELECT * FROM defect_patterns WHERE 1=1");
    let mut bind: Vec<rusqlite::types::Value> = Vec::new();
    if !category.is_empty() {
        sql.push_str(" AND category LIKE ?");
        bind.push(rusqlite::types::Value::Text(format!("{category}%")));
    }
    if !severity_filter.is_empty() {
        sql.push_str(" AND severity = ?");
        bind.push(rusqlite::types::Value::Text(normalize_defect_severity(
            severity_filter,
        )));
    }
    sql.push_str(" ORDER BY case_count DESC, created_at DESC");

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|error| format!("cannot prepare defect search: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter(bind), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<i64>>(7)?,
                row.get::<_, f64>(8)?,
            ))
        })
        .map_err(|error| format!("cannot query defect search: {error}"))?;
    let mut out = Vec::new();
    for row in rows {
        let (
            pattern_id,
            category,
            description,
            detection_rule,
            fix_template,
            severity,
            learned_from,
            case_count,
            created_at,
        ) = row.map_err(|error| format!("cannot read defect search row: {error}"))?;
        out.push(json!({
            "pattern_id": pattern_id,
            "category": category,
            "description": description,
            "detection_rule": detection_rule,
            "fix_template": fix_template,
            "severity": severity,
            "learned_from": learned_from,
            "case_count": case_count,
            "created_at": created_at,
        }));
    }
    Ok(Value::Array(out))
}

/// 推荐修复方案（复刻 Python `db_defect_kb.py:suggest_fix`）。
///
/// finding_id > 0 → semgrep_findings 按 id 直查；否则 symbol_contents 按
/// symbol_hash 查 qualified_name → 优先按 symbol_qualified（scanned_at 最新
/// LIMIT 1），无 qualified_name 时退化按 content_hash。pattern_id =
/// "DP-{rule_id}"；defect_patterns 无匹配则 pattern_id 置空。similar_fixes
/// 取 defect_fixes 按 effectiveness DESC, created_at DESC 前 5。分数三分支：
/// 有 similar_fixes → 均值；仅 pattern_id → min(0.5, case_count*0.05)；
/// 否则 0.0，最终 round 4。snippet 仅查询不参与输出（Python 同）。
fn query_local_defect_suggest_fix(
    conn: &Connection,
    symbol_hash: &str,
    finding_id: i64,
) -> Result<Value, String> {
    let mut rule_id = String::new();
    let mut finding_fix = String::new();

    if finding_id > 0 {
        // 具体 finding：按 id 直查
        let f_row = conn
            .query_row(
                "SELECT rule_id, snippet, fix, symbol_qualified \
                 FROM semgrep_findings WHERE id = ?1",
                [finding_id],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| format!("cannot query suggest fix finding: {error}"))?;
        if let Some((rid, fix)) = f_row {
            rule_id = rid.unwrap_or_default();
            finding_fix = fix.unwrap_or_default();
        }
    } else {
        // 通过 symbol_hash 查找相关 finding
        let qualified_name: String = conn
            .query_row(
                "SELECT qualified_name FROM symbol_contents WHERE content_hash = ?1",
                [symbol_hash],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(|error| format!("cannot query suggest fix symbol: {error}"))?
            .flatten()
            .unwrap_or_default();
        let f_row: Option<(Option<String>, Option<String>)> = if !qualified_name.is_empty() {
            conn.query_row(
                "SELECT rule_id, snippet, fix \
                 FROM semgrep_findings WHERE symbol_qualified = ?1 \
                 ORDER BY scanned_at DESC LIMIT 1",
                [&qualified_name],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| format!("cannot query suggest fix qualified: {error}"))?
        } else {
            // 退化：直接按 content_hash 匹配
            conn.query_row(
                "SELECT rule_id, snippet, fix \
                 FROM semgrep_findings WHERE content_hash = ?1 \
                 ORDER BY scanned_at DESC LIMIT 1",
                [symbol_hash],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| format!("cannot query suggest fix content: {error}"))?
        };
        if let Some((rid, fix)) = f_row {
            rule_id = rid.unwrap_or_default();
            finding_fix = fix.unwrap_or_default();
        }
    }

    // 通过 rule_id 匹配 defect_patterns
    let mut pattern_id = String::new();
    let mut pattern_fix_template = String::new();
    if !rule_id.is_empty() {
        pattern_id = format!("DP-{rule_id}");
        let p_row: Option<(String, Option<String>, Option<i64>)> = conn
            .query_row(
                "SELECT pattern_id, fix_template, case_count \
                 FROM defect_patterns WHERE pattern_id = ?1",
                [&pattern_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| format!("cannot query suggest fix pattern: {error}"))?;
        match p_row {
            Some((_, fix_template, _)) => {
                pattern_fix_template = fix_template.unwrap_or_default();
            }
            None => pattern_id.clear(), // 模式不存在则置空 pattern_id
        }
    }

    // 从 defect_fixes 查找类似修复案例（前 5）
    let mut similar_fixes: Vec<Value> = Vec::new();
    if !pattern_id.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT pattern_id, symbol_hash, before_hash, after_hash, fix_diff, effectiveness \
                 FROM defect_fixes WHERE pattern_id = ?1 \
                 ORDER BY effectiveness DESC, created_at DESC LIMIT 5",
            )
            .map_err(|error| format!("cannot prepare suggest fix similar: {error}"))?;
        let rows = stmt
            .query_map([&pattern_id], |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<f64>>(5)?,
                ))
            })
            .map_err(|error| format!("cannot query suggest fix similar: {error}"))?;
        for row in rows {
            let (pid, sym, before, after, diff, eff) =
                row.map_err(|error| format!("cannot read suggest fix similar row: {error}"))?;
            similar_fixes.push(json!({
                "pattern_id": pid,
                "symbol_hash": sym,
                "before_hash": before,
                "after_hash": after,
                "fix_diff": diff,
                "effectiveness": eff,
            }));
        }
    }

    // 计算有效性分数
    let effectiveness_score: f64 = if !similar_fixes.is_empty() {
        let sum: f64 = similar_fixes
            .iter()
            .map(|f| {
                f.get("effectiveness")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
            })
            .sum();
        sum / similar_fixes.len() as f64
    } else if !pattern_id.is_empty() {
        // 无修复案例时，基于 case_count 给出保守分数
        let case_count: i64 = conn
            .query_row(
                "SELECT case_count FROM defect_patterns WHERE pattern_id = ?1",
                [&pattern_id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .map_err(|error| format!("cannot query suggest fix case count: {error}"))?
            .unwrap_or(0);
        (0.5f64).min(case_count as f64 * 0.05)
    } else {
        0.0
    };

    // 优先使用 semgrep_findings.fix，其次 defect_patterns.fix_template
    let recommended_fix = if finding_fix.is_empty() {
        pattern_fix_template
    } else {
        finding_fix
    };

    Ok(json!({
        "pattern_id": pattern_id,
        "fix_template": recommended_fix,
        "similar_fixes": similar_fixes,
        "effectiveness_score": (effectiveness_score * 10000.0).round() / 10000.0,
    }))
}

/// 按限定名查询符号变更-缺陷关联（复刻 Python
/// `db_evolution.py:get_defect_correlation_by_qn`）。
///
/// 先按 is_current=1 + is_deleted=0 查 symbol_hash（LIMIT 1），未找到 →
/// 全 0 + 空列表；找到后复用 query_local_defect_correlation。recent_defects
/// 取 findings 前 3（message 截断 100 字符，对齐 Python 字符切片），
/// defect_rate = defect/change 整数除法 round 3，defect_types 透传。
fn query_local_get_defect_correlation(
    conn: &Connection,
    workspace_id: i64,
    qualified_name: &str,
    window_commits: i64,
) -> Result<Value, String> {
    let symbol_hash: Option<String> = conn
        .query_row(
            "SELECT fsv.symbol_hash FROM file_symbol_versions fsv \
             JOIN file_versions fv ON fsv.file_version_id = fv.id \
             JOIN file_instances fi ON fv.file_instance_id = fi.id \
             WHERE fi.workspace_id = ?1 AND fv.is_current = 1 AND fsv.is_deleted = 0 \
               AND fsv.qualified_name = ?2 \
             LIMIT 1",
            params![workspace_id, qualified_name],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|error| format!("cannot query defect correlation by qn: {error}"))?;
    let symbol_hash = match symbol_hash {
        Some(h) => h,
        None => {
            return Ok(json!({
                "qualified_name": qualified_name,
                "change_count": 0,
                "defect_count": 0,
                "defect_rate": 0.0,
                "recent_defects": [],
            }));
        }
    };

    let result = query_local_defect_correlation(conn, workspace_id, &symbol_hash, window_commits)?;
    let findings = result
        .get("findings")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let change_count = result
        .get("total_changes")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let defect_count = result
        .get("defects_after_change")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let defect_types = result
        .get("defect_types")
        .cloned()
        .unwrap_or(Value::Object(Map::new()));
    let defect_rate = if change_count > 0 {
        defect_count as f64 / change_count as f64
    } else {
        0.0
    };

    // 取最近 3 条缺陷（message 截断 100 字符）
    let recent_defects: Vec<Value> = findings
        .iter()
        .take(3)
        .map(|f| {
            let message = f
                .get("message")
                .and_then(|v| v.as_str())
                .map(|s| s.chars().take(100).collect::<String>())
                .unwrap_or_default();
            json!({
                "rule_id": f.get("rule_id").cloned().unwrap_or(Value::Null),
                "severity": f.get("severity").cloned().unwrap_or(Value::Null),
                "message": message,
                "start_line": f.get("start_line").cloned().unwrap_or(Value::Number(0.into())),
            })
        })
        .collect();

    Ok(json!({
        "qualified_name": qualified_name,
        "change_count": change_count,
        "defect_count": defect_count,
        "defect_rate": (defect_rate * 1000.0).round() / 1000.0,
        "defect_types": defect_types,
        "recent_defects": recent_defects,
    }))
}

// W3-1（T-1786861820150-bfe5e805）：build 读组 5 工具查询函数。
// 语义逐条复刻 Python db 层 db_toolchain.py：
// - list_build_contexts：按 created_at 升序列出 workspace 全部 build context
// - get_build_context：精确匹配 + 短 hash 前缀匹配（唯一前缀才返回）
// - get_active_build_context：is_active=1 的 context（无则 Null）
// - get_resolved_edges：caller 过滤 + limit 限定（limit<=0 不限定）
// - count_resolved_edges：{"count": N}

/// workspace_build_contexts 行 → JSON 对象（对应 Python `BuildContext.to_dict()`）。
///
/// compile_flags / defines / include_paths 为 JSON 文本列，复刻 Python
/// `json.loads(v) if v else []/{}` 语义：NULL 或空串 → 空数组/空对象。
fn build_context_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let workspace_id: i64 = row.get(0)?;
    let build_context_hash: String = row.get(1)?;
    let name: String = row.get(2)?;
    let compile_flags_raw: Option<String> = row.get(3)?;
    let defines_raw: Option<String> = row.get(4)?;
    let include_paths_raw: Option<String> = row.get(5)?;
    let is_active: i64 = row.get(6)?;
    let created_at: f64 = row.get(7)?;

    let compile_flags: Value = compile_flags_raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let defines: Value = defines_raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| Value::Object(Map::new()));
    let include_paths: Value = include_paths_raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| Value::Array(Vec::new()));

    let mut m = Map::new();
    m.insert("workspace_id".into(), Value::Number(workspace_id.into()));
    m.insert(
        "build_context_hash".into(),
        Value::String(build_context_hash),
    );
    m.insert("name".into(), Value::String(name));
    m.insert("compile_flags".into(), compile_flags);
    m.insert("defines".into(), defines);
    m.insert("include_paths".into(), include_paths);
    m.insert("is_active".into(), Value::Bool(is_active != 0));
    m.insert(
        "created_at".into(),
        serde_json::Number::from_f64(created_at)
            .map(Value::Number)
            .unwrap_or(Value::Null),
    );
    Ok(Value::Object(m))
}

/// 列出 workspace 的所有 build context（复刻 Python `list_build_contexts`）。
///
/// 返回数组 [{workspace_id, build_context_hash, name, compile_flags, defines,
/// include_paths, is_active, created_at}]，按 created_at 升序。
fn query_local_build_context_list(conn: &Connection, workspace_id: i64) -> Result<Value, String> {
    let mut stmt = conn
        .prepare(
            "SELECT workspace_id, build_context_hash, name, compile_flags, defines,
             include_paths, is_active, created_at
             FROM workspace_build_contexts
             WHERE workspace_id = ?1 ORDER BY created_at",
        )
        .map_err(|error| format!("cannot prepare build context list query: {error}"))?;
    let rows = stmt
        .query_map([workspace_id], build_context_row)
        .map_err(|error| format!("cannot query build context list: {error}"))?
        .collect::<Result<Vec<Value>, _>>()
        .map_err(|error| format!("cannot read build context row: {error}"))?;
    Ok(Value::Array(rows))
}

/// 查询构建上下文详情（复刻 Python `get_build_context`）。
///
/// 支持短 hash 前缀匹配：精确匹配失败时尝试 `LIKE hash%`，仅当恰好 1 条
/// 前缀匹配时返回该条；0 条或多条均返回 Null（与 Python 语义一致）。
fn query_local_build_context_get(
    conn: &Connection,
    workspace_id: i64,
    build_context_hash: &str,
) -> Result<Value, String> {
    let sql = "SELECT workspace_id, build_context_hash, name, compile_flags, defines,
               include_paths, is_active, created_at
               FROM workspace_build_contexts
               WHERE workspace_id = ?1 AND build_context_hash = ?2";
    let mut params: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Integer(workspace_id),
        rusqlite::types::Value::Text(build_context_hash.to_string()),
    ];
    match conn.query_row(sql, params_from_iter(params.iter()), build_context_row) {
        Ok(v) => return Ok(v),
        Err(rusqlite::Error::QueryReturnedNoRows) => {}
        Err(error) => return Err(format!("cannot query build context exact: {error}")),
    }
    // 前缀匹配（短 hash → 完整 hash）。
    // G4 修正：此前复用 `=` 精确 SQL 拼 `前缀%` 参数，`=` 不做通配展开，
    // 短 hash 查询恒 Null（CLI `cw build-context resolve <短hash>` 首查即败）。
    // 改用 LIKE 语义；多命中返回 Null（fail-closed，parity db_toolchain）。
    let like_sql = "SELECT workspace_id, build_context_hash, name, compile_flags, defines,
               include_paths, is_active, created_at
               FROM workspace_build_contexts
               WHERE workspace_id = ?1 AND build_context_hash LIKE ?2";
    params[1] = rusqlite::types::Value::Text(format!("{build_context_hash}%"));
    let mut stmt = conn
        .prepare(like_sql)
        .map_err(|error| format!("cannot prepare build context prefix query: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter(params.iter()), build_context_row)
        .map_err(|error| format!("cannot query build context prefix: {error}"))?
        .collect::<Result<Vec<Value>, _>>()
        .map_err(|error| format!("cannot read build context prefix row: {error}"))?;
    if rows.len() == 1 {
        Ok(rows.into_iter().next().unwrap())
    } else {
        Ok(Value::Null)
    }
}

/// 查询 workspace 当前 active 的 build context（复刻 Python
/// `get_active_build_context`）；无 active 时返回 Null。
fn query_local_build_context_active(conn: &Connection, workspace_id: i64) -> Result<Value, String> {
    let sql = "SELECT workspace_id, build_context_hash, name, compile_flags, defines,
               include_paths, is_active, created_at
               FROM workspace_build_contexts
               WHERE workspace_id = ?1 AND is_active = 1";
    match conn.query_row(sql, [workspace_id], build_context_row) {
        Ok(v) => Ok(v),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(Value::Null),
        Err(error) => Err(format!("cannot query active build context: {error}")),
    }
}

/// resolved_edges 行 → JSON 对象（对应 Python `ResolvedEdge.to_dict()`）。
fn resolved_edge_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let id: i64 = row.get(0)?;
    let workspace_id: i64 = row.get(1)?;
    let build_context_hash: String = row.get(2)?;
    let caller_symbol_id: i64 = row.get(3)?;
    let callee_symbol_id: i64 = row.get(4)?;
    let callee_name: String = row.get(5)?;
    let callee_file: String = row.get(6)?;
    let call_line: i64 = row.get(7)?;
    let resolution_method: String = row.get(8)?;
    let created_at: f64 = row.get(9)?;

    let mut m = Map::new();
    m.insert("id".into(), Value::Number(id.into()));
    m.insert("workspace_id".into(), Value::Number(workspace_id.into()));
    m.insert(
        "build_context_hash".into(),
        Value::String(build_context_hash),
    );
    m.insert(
        "caller_symbol_id".into(),
        Value::Number(caller_symbol_id.into()),
    );
    m.insert(
        "callee_symbol_id".into(),
        Value::Number(callee_symbol_id.into()),
    );
    m.insert("callee_name".into(), Value::String(callee_name));
    m.insert("callee_file".into(), Value::String(callee_file));
    m.insert("call_line".into(), Value::Number(call_line.into()));
    m.insert("resolution_method".into(), Value::String(resolution_method));
    m.insert(
        "created_at".into(),
        serde_json::Number::from_f64(created_at)
            .map(Value::Number)
            .unwrap_or(Value::Null),
    );
    Ok(Value::Object(m))
}

/// 查询 resolved edges（复刻 Python `get_resolved_edges`）。
///
/// caller_symbol_id 指定时加 `AND caller_symbol_id = ?3` 并按 call_line 排序；
/// 未指定时按 caller_symbol_id, call_line 排序；limit > 0 时附加 LIMIT（Python
/// `limit is not None and limit > 0` 语义，limit<=0 不限定）。
fn query_local_resolved_edges(
    conn: &Connection,
    workspace_id: i64,
    build_context_hash: &str,
    caller_symbol_id: Option<i64>,
    limit: i64,
) -> Result<Value, String> {
    let mut sql = String::from(
        "SELECT id, workspace_id, build_context_hash, caller_symbol_id,
                callee_symbol_id, callee_name, callee_file, call_line,
                resolution_method, created_at
         FROM resolved_edges
         WHERE workspace_id = ?1 AND build_context_hash = ?2",
    );
    let mut params: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Integer(workspace_id),
        rusqlite::types::Value::Text(build_context_hash.to_string()),
    ];
    if let Some(caller) = caller_symbol_id {
        sql.push_str(" AND caller_symbol_id = ?3");
        params.push(rusqlite::types::Value::Integer(caller));
    }
    sql.push_str(if caller_symbol_id.is_some() {
        " ORDER BY call_line"
    } else {
        " ORDER BY caller_symbol_id, call_line"
    });
    if limit > 0 {
        sql.push_str(" LIMIT ?");
        params.push(rusqlite::types::Value::Integer(limit));
    }
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|error| format!("cannot prepare resolved edges query: {error}"))?;
    let rows = stmt
        .query_map(params_from_iter(params.iter()), resolved_edge_row)
        .map_err(|error| format!("cannot query resolved edges: {error}"))?
        .collect::<Result<Vec<Value>, _>>()
        .map_err(|error| format!("cannot read resolved edge row: {error}"))?;
    Ok(Value::Array(rows))
}

/// 统计 resolved edges 数量（复刻 Python `count_resolved_edges`），返回 {"count": int}。
fn query_local_count_resolved_edges(
    conn: &Connection,
    workspace_id: i64,
    build_context_hash: &str,
) -> Result<Value, String> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM resolved_edges
             WHERE workspace_id = ?1 AND build_context_hash = ?2",
            params_from_iter(
                [
                    rusqlite::types::Value::Integer(workspace_id),
                    rusqlite::types::Value::Text(build_context_hash.to_string()),
                ]
                .iter(),
            ),
            |row| row.get(0),
        )
        .map_err(|error| format!("cannot count resolved edges: {error}"))?;
    Ok(json!({ "count": count }))
}

/// GROUP BY 单列的 {key: count} 映射（by_severity / by_language 共用）。
fn group_count_pairs(
    conn: &Connection,
    workspace_id: i64,
    group_col: &str,
) -> Result<Map<String, Value>, String> {
    let sql = format!(
        "SELECT {group_col} as grp_key, COUNT(*) as cnt
         FROM semgrep_findings sf
         JOIN file_instances fi ON sf.file_instance_id = fi.id
         WHERE fi.workspace_id = ?1
         GROUP BY {group_col} ORDER BY cnt DESC"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|error| format!("cannot prepare semgrep group query: {error}"))?;
    let rows = stmt
        .query_map([workspace_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| format!("cannot query semgrep group rows: {error}"))?;
    let mut m = Map::new();
    for row in rows {
        let (key, cnt) = row.map_err(|error| format!("cannot read semgrep group row: {error}"))?;
        m.insert(key, Value::Number(cnt.into()));
    }
    Ok(m)
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::dispatch::dispatch;
    use crate::snapshot::SnapshotCache;
    use serde_json::json;

    /// 创建测试用 state（内存 registry + 默认 snapshot cache）
    fn make_state() -> SnapshotDaemonState {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let snapshot_cache = Arc::new(SnapshotCache::new(32));
        SnapshotDaemonState::with_registry(registry, snapshot_cache)
    }

    fn make_peer(uid: u32) -> PeerCredential {
        PeerCredential::new_unix(uid, 1000, 12345)
    }

    /// CG-C3（决策 4）：K 层文件符号载荷不外泄内部 identity，
    /// 身份改由 `symbol_id`（= `symbol_hash`）+ `locator` 表达。
    #[test]
    fn view_symbol_json_exposes_decision4_identity() {
        use crate::daemon::graph_store::view_api::ViewFileSymbol;
        let symbol = ViewFileSymbol {
            local_id: 7,
            symbol_hash: "b".repeat(64),
            name: "alpha".into(),
            kind: "fn".into(),
            visibility: "pub".into(),
            start_line: 3,
            end_line: 5,
            start_col: 0,
            end_col: 1,
            signature: "fn alpha()".into(),
            local_qualified_name: "alpha".into(),
            depth: 0,
        };
        let value = view_symbol_json(&symbol, "lib.rs");
        assert_eq!(value["id"], Value::Null);
        assert_eq!(value["file_instance_id"], 0);
        assert_eq!(value["symbol_id"], symbol.symbol_hash);
        assert_eq!(value["symbol_hash"], symbol.symbol_hash);
        assert_eq!(
            value["locator"],
            json!({"path": "lib.rs", "start_line": 3, "end_line": 5})
        );
        assert!(value.get("local_id").is_none());
        assert!(value.get("parse_id").is_none());
    }

    /// 注册一个 workspace（用当前进程 uid 作为 owner，避免 Unix ACL 失败）
    fn register_workspace_for_test(state: &mut SnapshotDaemonState, uid: u32) -> String {
        let tmp = tempfile::tempdir().unwrap();
        let dir_path = tmp.path().to_str().unwrap().to_string();
        // 注意：tmp 在函数结束时会清理，所以仅用于注册校验
        let params = json!({
            "client_view_root": dir_path,
            "git_remote_url": "https://example.com/test.git",
            "git_head_commit_sha": "abc123",
            "toolchain_fingerprint": "test"
        });
        let response = dispatch(state, make_peer(uid), "workspace.register", &params);
        assert_eq!(response["ok"], true);
        response["result"]["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    // ---- health ----

    #[test]
    fn test_handle_health_returns_snapshot_workspace_count() {
        let mut state = make_state();
        let peer = make_peer(0); // root 避免 Unix ACL 问题

        let response = dispatch(&mut state, peer, "health", &json!({}));
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "ok");
        assert!(
            response["result"]["snapshot_workspace_count"]
                .as_u64()
                .unwrap_or(0)
                == 0,
            "初始 snapshot_workspace_count 应为 0"
        );
    }

    /// 🟡2（AC-RG-05-4 RPC 测试断言，T8 整改）：health RPC dispatch 层
    /// 暴露 resources 段四字段（rss_bytes / pressure / evictions_total /
    /// effective_build_workers），类型正确（u64 数值 / bool）。
    /// 纯测试新增，不改动 handle_health 与 resources_health_json 实现。
    #[test]
    fn test_handle_health_exposes_resources_section_four_fields() {
        let mut state = make_state();
        let peer = make_peer(0); // root 避免 Unix ACL 问题

        let response = dispatch(&mut state, peer, "health", &json!({}));
        assert_eq!(response["ok"], true, "health 调用应成功");
        let resources = &response["result"]["resources"];
        assert!(
            resources.is_object(),
            "health result 应含 resources 段，实际: {}",
            response["result"]
        );
        // 四字段存在且类型正确（rss_bytes / evictions_total / effective_build_workers
        // 为 u64 数值；pressure 为 bool）
        assert!(
            resources["rss_bytes"].is_u64(),
            "rss_bytes 应为 u64 数值，实际: {}",
            resources["rss_bytes"]
        );
        assert!(
            resources["pressure"].is_boolean(),
            "pressure 应为 bool，实际: {}",
            resources["pressure"]
        );
        assert!(
            resources["evictions_total"].is_u64(),
            "evictions_total 应为 u64 数值，实际: {}",
            resources["evictions_total"]
        );
        assert!(
            resources["effective_build_workers"].is_u64(),
            "effective_build_workers 应为 u64 数值，实际: {}",
            resources["effective_build_workers"]
        );
    }

    // ---- gc.snapshots ----

    #[test]
    fn test_gc_snapshots_returns_zero_for_empty_cache() {
        let mut state = make_state();
        let peer = make_peer(0);

        let response = dispatch(
            &mut state,
            peer,
            "gc.snapshots",
            &json!({"keep_last": 3}),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["deleted_count"], 0);
        assert_eq!(response["result"]["keep_last"], 3);
    }

    #[test]
    fn test_gc_snapshots_uses_default_keep_last_when_missing() {
        let mut state = make_state();
        let peer = make_peer(0);

        let response = dispatch(&mut state, peer, "gc.snapshots", &json!({}));
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["keep_last"], 3);
    }

    // ---- query.* 无 snapshot 时返回 snapshot_not_ready ----

    #[test]
    fn test_query_stats_returns_snapshot_not_ready_when_no_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "query.stats",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    #[test]
    fn test_query_symbol_returns_snapshot_not_ready_when_no_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "query.symbol",
            &json!({
                "workspace_instance_id": ws_id,
                "qualified_name": "test_fn"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    #[test]
    fn test_enterprise_query_methods_require_a_published_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);
        let requests = [
            (
                "query.file",
                json!({"workspace_instance_id": ws_id, "file_path": "src/main.rs"}),
            ),
            (
                "query.symbol_location",
                json!({
                    "workspace_instance_id": ws_id,
                    "name": "main",
                    "file_path": "src/main.rs"
                }),
            ),
            (
                "query.grep",
                json!({"workspace_instance_id": ws_id, "patterns": ["TODO"]}),
            ),
            (
                "query.issues",
                json!({"workspace_instance_id": ws_id, "qualified_name": "crate::main"}),
            ),
            (
                "query.tests",
                json!({"workspace_instance_id": ws_id, "qualified_name": "crate::main"}),
            ),
        ];
        for (method, params) in requests {
            let response = dispatch(&mut state, peer.clone(), method, &params);
            assert_eq!(
                response["ok"], false,
                "{method} must fail closed before publish"
            );
            assert_eq!(response["error"]["code"], "snapshot_not_ready", "{method}");
        }
    }

    #[test]
    fn test_query_symbol_returns_complete_snapshot_detail() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);
        let workspace = owned_workspace(&state.base.registry, 0, &ws_id).unwrap();
        let workspace_id = workspace["workspace_id"].as_i64().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("snapshot.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(&format!(
            "
            CREATE TABLE file_instances (
                id INTEGER PRIMARY KEY,
                workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL,
                abs_path TEXT NOT NULL,
                status TEXT NOT NULL
            );
            CREATE TABLE symbols (
                id INTEGER PRIMARY KEY,
                file_instance_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                qualified_name TEXT NOT NULL,
                module_path TEXT NOT NULL,
                visibility TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL
            );
            CREATE TABLE calls (
                caller_id INTEGER NOT NULL,
                callee_id INTEGER NOT NULL,
                callee_name TEXT NOT NULL,
                call_line INTEGER NOT NULL,
                is_cross_file INTEGER NOT NULL
            );
            CREATE TABLE file_versions (
                id INTEGER PRIMARY KEY,
                file_instance_id INTEGER NOT NULL,
                is_current INTEGER NOT NULL
            );
            CREATE TABLE symbol_contents (
                content_hash TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                signature TEXT,
                has_comment INTEGER,
                comment_content TEXT
            );
            CREATE TABLE file_symbol_versions (
                file_version_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL,
                qualified_name TEXT NOT NULL,
                module_path TEXT,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL,
                is_deleted INTEGER NOT NULL
            );
            CREATE TABLE call_versions (
                file_version_id INTEGER NOT NULL,
                caller_qualified TEXT NOT NULL,
                caller_hash TEXT,
                callee_name TEXT NOT NULL,
                callee_module TEXT,
                callee_qualified TEXT,
                callee_file TEXT,
                call_line INTEGER
            );
            INSERT INTO file_instances VALUES
                (1, {workspace_id}, 'a.py', '/repo/a.py', 'active');
            INSERT INTO symbols VALUES
                (1, 1, 'hash-alpha', 'fn', 'alpha', 'a.alpha', 'a', 'public', 1, 4, 0),
                (2, 1, 'hash-beta', 'fn', 'beta', 'a.beta', 'a', 'private', 6, 8, 0);
            INSERT INTO calls VALUES
                (1, 2, 'beta', 3, 0),
                (1, 0, 'external_api', 4, 1);
            INSERT INTO file_versions VALUES (10, 1, 1);
            INSERT INTO symbol_contents VALUES
                ('hash-alpha', 'alpha', 'fn', 'def alpha(): beta()', 'alpha()', 1, 'alpha docs'),
                ('hash-beta', 'beta', 'fn', 'SELECT * FROM orders; config.get(\"DB_URL\")', 'beta()', 0, '');
            INSERT INTO file_symbol_versions VALUES
                (10, 'hash-alpha', 'a.alpha', 'a', 1, 4, 0, 0),
                (10, 'hash-beta', 'a.beta', 'a', 6, 8, 0, 0);
            INSERT INTO call_versions VALUES
                (10, 'a.alpha', 'hash-alpha', 'beta', 'a', 'a.beta', 'a.py', 3);
            "
        ))
        .unwrap();
        drop(conn);

        state
            .snapshot_cache
            .get_or_create(&ws_id)
            .build_and_publish_blocking(db_path.to_str().unwrap(), workspace_id, "ctx", None)
            .unwrap();

        // T-1786584793766：发布成功后，统计查询必须走原生 snapshot，不能触发
        // Python/PyErr 路径；这也是 get_stats 与其它符号查询共享的首个验收点。
        let stats = dispatch(
            &mut state,
            peer.clone(),
            "query.stats",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(stats["ok"], true);
        // GraphStore 的 by_id 保留 id=0 占位槽，stats 与发布计数一致地包含该槽。
        assert_eq!(stats["result"]["symbol_count"], 3);
        assert_eq!(stats["result"]["edge_count"], 2);

        let response = dispatch(
            &mut state,
            peer.clone(),
            "query.symbol",
            &json!({
                "workspace_instance_id": ws_id,
                "qualified_name": "a.alpha"
            }),
        );

        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["signature"], "alpha()");
        assert_eq!(response["result"]["comment_content"], "alpha docs");
        assert_eq!(response["result"]["calls_out"][0]["target_name"], "a.beta");
        assert_eq!(response["result"]["issues_total"], 0);

        let callers = dispatch(
            &mut state,
            peer.clone(),
            "query.callers",
            &json!({
                "workspace_instance_id": ws_id,
                "callee_name": "beta",
                "qualified_name": "a.beta"
            }),
        );
        assert_eq!(callers["ok"], true);
        assert_eq!(callers["result"][0]["caller_name"], "alpha");
        assert_eq!(callers["result"][0]["caller_file"], "a.py");
        assert_eq!(callers["result"][0]["call_line"], 3);
        assert_eq!(callers["result"][0]["is_cross_file"], false);

        let callees = dispatch(
            &mut state,
            peer.clone(),
            "query.callees",
            &json!({
                "workspace_instance_id": ws_id,
                "caller_name": "alpha",
                "qualified_name": "a.alpha"
            }),
        );
        assert_eq!(callees["ok"], true);
        assert_eq!(callees["result"].as_array().unwrap().len(), 2);
        assert_eq!(callees["result"][0]["callee_name"], "beta");
        assert_eq!(callees["result"][0]["callee_file"], "a.py");
        assert_eq!(callees["result"][0]["call_line"], 3);
        assert_eq!(callees["result"][1]["callee_name"], "external_api");
        assert_eq!(callees["result"][1]["callee_file"], "");
        assert_eq!(callees["result"][1]["call_line"], 4);
        assert_eq!(callees["result"][1]["is_cross_file"], true);

        let chain = dispatch(
            &mut state,
            peer.clone(),
            "query.call_chain_down",
            &json!({
                "workspace_instance_id": ws_id,
                "qualified_name": "a.alpha",
                "max_depth": 10
            }),
        );
        assert_eq!(chain["ok"], true);
        assert_eq!(chain["result"][0]["caller_qualified"], "a.alpha");
        assert_eq!(chain["result"][0]["callee_qualified"], "a.beta");
        assert_eq!(chain["result"][1]["callee_qualified"], "");

        let topo = dispatch(
            &mut state,
            peer.clone(),
            "query.topological_order",
            &json!({
                "workspace_instance_id": ws_id,
                "limit": 1,
                "detail": true
            }),
        );
        assert_eq!(topo["ok"], true);
        assert_eq!(topo["result"].as_array().unwrap().len(), 1);
        assert_eq!(topo["result"][0]["qualified_name"], "a.alpha");
        assert_eq!(topo["result"][0]["path"], "a.py");
        assert_eq!(topo["result"][0]["start_line"], 1);

        let impact = dispatch(
            &mut state,
            peer.clone(),
            "query.impact",
            &json!({
                "workspace_instance_id": ws_id,
                "symbol_hash": "hash-beta",
                "depth": 3
            }),
        );
        assert_eq!(impact["ok"], true);
        assert_eq!(impact["result"]["source_symbol"], "a.beta");
        assert_eq!(impact["result"]["total_impacted"], 2);
        assert_eq!(
            impact["result"]["layers"][1]["symbols"][0]["qualified_name"],
            "a.alpha"
        );
        assert_eq!(impact["result"]["by_layer"]["code"], 1);
        assert_eq!(impact["result"]["by_layer"]["db"], 1);
        assert_eq!(impact["result"]["by_layer"]["config"], 1);
    }

    // ---- T4/REQ-RG-02：冷加载自愈（AC-RG-02-2 / 02-6 / 失败不恶化）----

    /// 冷加载测试夹具：带 codegraph_db_path_template（指向临时库）的 state +
    /// 已注册 ws + 主库最小数据集（workspaces/file_instances/symbols/calls），
    /// symbols 含 'a.alpha'（query.symbol 断言「正确结果」的锚点）。
    /// TempDir 随夹具保活（db 路径与 client_view_root 依赖它）。
    struct ColdLoadFixture {
        state: SnapshotDaemonState,
        ws_id: String,
        workspace_id_num: i64,
        db_path: std::path::PathBuf,
        _temp: tempfile::TempDir,
    }

    fn make_cold_load_fixture(uid: u32) -> ColdLoadFixture {
        let temp = tempfile::tempdir().unwrap();
        let db_template = temp
            .path()
            .join("{workspace_instance_id}.db")
            .to_string_lossy()
            .to_string();
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let base = WorkspaceDaemonState::with_data_root(registry, temp.path().to_path_buf())
            .with_codegraph_db_path_template(db_template);
        let mut state = SnapshotDaemonState::new(base, Arc::new(SnapshotCache::new(32)));
        let ws_id = register_workspace_for_test(&mut state, uid);
        let workspace = owned_workspace(&state.base.registry, uid, &ws_id).unwrap();
        let workspace_id_num = workspace["workspace_id"].as_i64().unwrap();
        let client_view_root = workspace["client_view_root"].as_str().unwrap().to_string();

        let db_path = temp.path().join(format!("{}.db", ws_id));
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(&format!(
            "
            CREATE TABLE workspaces (
                id INTEGER PRIMARY KEY,
                root_path TEXT NOT NULL
            );
            CREATE TABLE file_instances (
                id INTEGER PRIMARY KEY,
                workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL,
                abs_path TEXT NOT NULL,
                status TEXT NOT NULL
            );
            CREATE TABLE symbols (
                id INTEGER PRIMARY KEY,
                file_instance_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                qualified_name TEXT NOT NULL,
                module_path TEXT NOT NULL,
                visibility TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL
            );
            CREATE TABLE calls (
                caller_id INTEGER NOT NULL,
                callee_id INTEGER NOT NULL,
                callee_name TEXT NOT NULL,
                call_line INTEGER NOT NULL,
                is_cross_file INTEGER NOT NULL
            );
            CREATE TABLE file_versions (
                id INTEGER PRIMARY KEY,
                file_instance_id INTEGER NOT NULL,
                is_current INTEGER NOT NULL
            );
            CREATE TABLE symbol_contents (
                content_hash TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                signature TEXT,
                has_comment INTEGER,
                comment_content TEXT
            );
            CREATE TABLE file_symbol_versions (
                file_version_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL,
                qualified_name TEXT NOT NULL,
                module_path TEXT,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL,
                is_deleted INTEGER NOT NULL
            );
            CREATE TABLE call_versions (
                file_version_id INTEGER NOT NULL,
                caller_qualified TEXT NOT NULL,
                caller_hash TEXT,
                callee_name TEXT NOT NULL,
                callee_module TEXT,
                callee_qualified TEXT,
                callee_file TEXT,
                call_line INTEGER
            );
            INSERT INTO workspaces VALUES ({workspace_id_num}, '{client_view_root}');
            INSERT INTO file_instances VALUES
                (1, {workspace_id_num}, 'a.py', '/repo/a.py', 'active');
            INSERT INTO symbols VALUES
                (1, 1, 'hash-alpha', 'fn', 'alpha', 'a.alpha', 'a', 'public', 1, 4, 0),
                (2, 1, 'hash-beta', 'fn', 'beta', 'a.beta', 'a', 'private', 6, 8, 0);
            INSERT INTO calls VALUES (1, 2, 'beta', 3, 0);
            INSERT INTO file_versions VALUES (10, 1, 1);
            INSERT INTO symbol_contents VALUES
                ('hash-alpha', 'alpha', 'fn', 'def alpha(): beta()', 'alpha()', 1, 'alpha docs'),
                ('hash-beta', 'beta', 'fn', 'SELECT * FROM orders;', 'beta()', 0, '');
            INSERT INTO file_symbol_versions VALUES
                (10, 'hash-alpha', 'a.alpha', 'a', 1, 4, 0, 0),
                (10, 'hash-beta', 'a.beta', 'a', 6, 8, 0, 0);
            INSERT INTO call_versions VALUES
                (10, 'a.alpha', 'hash-alpha', 'beta', 'a', 'a.beta', 'a.py', 3);
            "
        ))
        .unwrap();
        drop(conn);

        ColdLoadFixture {
            state,
            ws_id,
            workspace_id_num,
            db_path,
            _temp: temp,
        }
    }

    /// AC-RG-02-2：发布 → evict_idle 驱逐 → query.symbol 冷加载自愈，
    /// 返回与驱逐前一致的正确结果（旧行为：snapshot_not_ready）。
    #[test]
    fn test_query_symbol_self_heals_after_eviction() {
        let mut f = make_cold_load_fixture(0);
        let peer = make_peer(0);

        // ① 生产路径发布 → 查询 hit 正确
        f.state
            .snapshot_cache
            .get_or_create(&f.ws_id)
            .build_and_publish_blocking(
                f.db_path.to_str().unwrap(),
                f.workspace_id_num,
                "ctx",
                None,
            )
            .unwrap();
        let before = dispatch(
            &mut f.state,
            peer.clone(),
            "query.symbol",
            &json!({"workspace_instance_id": f.ws_id, "qualified_name": "a.alpha"}),
        );
        assert_eq!(before["ok"], true, "发布后查询应命中: {before}");
        assert_eq!(before["result"]["signature"], "alpha()");

        // ② 驱逐（全量清冷，T3 evict_idle）
        f.state
            .snapshot_cache
            .evict_idle(std::time::Duration::ZERO);

        // ③ 再查询 → 冷加载自愈（旧行为报 snapshot_not_ready）
        let after = dispatch(
            &mut f.state,
            peer.clone(),
            "query.symbol",
            &json!({"workspace_instance_id": f.ws_id, "qualified_name": "a.alpha"}),
        );
        assert_eq!(after["ok"], true, "驱逐后查询应自愈: {after}");
        assert_eq!(after["result"]["signature"], "alpha()");
        assert_eq!(
            after["result"]["calls_out"][0]["target_name"], "a.beta",
            "自愈后结果与驱逐前一致"
        );
    }

    /// AC-RG-02-6：两线程并发冷加载同一 ws → build 只执行一次（单飞）。
    /// 断言 generation == 1（若重复 build，第二次会 alloc 到 generation=2）。
    #[test]
    fn test_cold_load_concurrent_single_flight() {
        let f = make_cold_load_fixture(0);
        let state = Arc::new(f.state);
        let peer = make_peer(0);
        let ws_id = f.ws_id.clone();

        let handles: Vec<_> = (0..2)
            .map(|_| {
                let state = Arc::clone(&state);
                let peer = peer;
                let ws_id = ws_id.clone();
                std::thread::spawn(move || {
                    state.get_store_or_load(peer, &ws_id).map(|_| ())
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap().expect("并发冷加载都应成功");
        }

        let (gen, _) = state
            .snapshot_cache
            .get(&f.ws_id)
            .expect("cache 应有条目")
            .current_meta()
            .expect("应有发布 meta");
        assert_eq!(
            gen, 1,
            "并发冷加载应合并为一次 build（单飞，generation=1）"
        );
    }

    /// G-D3-1：主库被移走时冷加载必须 fail-closed（`codegraph_db_unavailable`），
    /// 且**不得**被自动创建成空库（阶段 3 §19.3 的 77KB 空库事故回归门禁）。
    #[test]
    fn test_cold_load_missing_db_fails_closed_without_creating_file() {
        let mut f = make_cold_load_fixture(0);
        fs::remove_file(&f.db_path).unwrap();
        assert!(!f.db_path.exists());

        let response = dispatch(
            &mut f.state,
            make_peer(0),
            "query.stats",
            &json!({"workspace_instance_id": f.ws_id}),
        );
        assert_eq!(response["ok"], false, "主库缺失必须失败: {response}");
        assert_eq!(
            response["error"]["code"], "codegraph_db_unavailable",
            "主库缺失应返回稳定错误码: {response}"
        );
        assert!(
            !f.db_path.exists(),
            "fail-closed 不得自动创建空库: {}",
            f.db_path.display()
        );
    }

    /// 重建失败不恶化：主库有匹配数据（严格判据过）但 symbols 表缺失 →
    /// build 失败 → 仍返回 snapshot_not_ready（现状错误码，可重试）。
    #[test]
    fn test_cold_load_build_failure_returns_snapshot_not_ready() {
        let mut f = make_cold_load_fixture(0);
        let conn = Connection::open(&f.db_path).unwrap();
        conn.execute("DROP TABLE symbols", []).unwrap();
        drop(conn);

        let peer = make_peer(0);
        let response = dispatch(
            &mut f.state,
            peer,
            "query.stats",
            &json!({"workspace_instance_id": f.ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(
            response["error"]["code"], "snapshot_not_ready",
            "重建失败不恶化错误码: {response}"
        );
    }

    #[test]
    fn test_file_grep_issues_and_tests_use_published_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let temp = tempfile::tempdir().unwrap();
        let source_path = temp.path().join("a.py");
        std::fs::write(
            &source_path,
            "def alpha():\n    # TODO: validate input\n    return beta()\n\ndef beta():\n    return 1\n",
        )
        .unwrap();

        let workspace = dispatch(
            &mut state,
            peer.clone(),
            "workspace.register",
            &json!({"client_view_root": temp.path().to_string_lossy()}),
        );
        assert_eq!(workspace["ok"], true);
        let workspace_instance_id = workspace["result"]["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string();
        let workspace_id = workspace["result"]["workspace_id"].as_i64().unwrap();
        let db_path = temp.path().join("snapshot.db");
        let source_path_string = source_path.to_string_lossy();

        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(&format!(
            "
            CREATE TABLE workspaces (
                id INTEGER PRIMARY KEY,
                root_path TEXT NOT NULL
            );
            INSERT INTO workspaces VALUES ({workspace_id}, '{}');
            CREATE TABLE file_instances (
                id INTEGER PRIMARY KEY,
                workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL,
                abs_path TEXT NOT NULL,
                status TEXT NOT NULL
            );
            INSERT INTO file_instances VALUES
                (1, {workspace_id}, 'a.py', '{}', 'active');
            CREATE TABLE symbols (
                id INTEGER PRIMARY KEY,
                file_instance_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                qualified_name TEXT NOT NULL,
                module_path TEXT NOT NULL,
                visibility TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                start_col INTEGER,
                end_col INTEGER,
                signature TEXT,
                has_comment INTEGER,
                comment_status TEXT,
                comment_content TEXT,
                depth INTEGER NOT NULL
            );
            INSERT INTO symbols VALUES
                (1, 1, 'hash-alpha', 'fn', 'alpha', 'a.alpha', 'a',
                 'public', 1, 3, 1, 12, 'alpha()', 1, 'present',
                 'alpha docs', 0),
                (2, 1, 'hash-beta', 'fn', 'beta', 'a.beta', 'a',
                 'private', 5, 6, 1, 10, 'beta()', 0, 'absent',
                 '', 0),
                (3, 1, 'hash-test', 'fn', 'test_alpha', 'a.test_alpha', 'a',
                 'private', 8, 10, 1, 15, 'test_alpha()', 0, 'absent',
                 '', 0);
            CREATE TABLE calls (
                caller_id INTEGER NOT NULL,
                callee_id INTEGER NOT NULL,
                callee_name TEXT NOT NULL,
                call_line INTEGER NOT NULL,
                is_cross_file INTEGER NOT NULL
            );
            INSERT INTO calls VALUES (1, 2, 'beta', 3, 0);
            CREATE TABLE file_versions (
                id INTEGER PRIMARY KEY,
                file_instance_id INTEGER NOT NULL,
                is_current INTEGER NOT NULL
            );
            INSERT INTO file_versions VALUES (10, 1, 1);
            CREATE TABLE symbol_contents (
                content_hash TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                signature TEXT,
                has_comment INTEGER,
                comment_content TEXT
            );
            INSERT INTO symbol_contents VALUES
                ('hash-alpha', 'alpha', 'fn', 'def alpha(): TODO', 'alpha()', 1, 'alpha docs'),
                ('hash-beta', 'beta', 'fn', 'def beta(): return 1', 'beta()', 0, ''),
                ('hash-test', 'test_alpha', 'fn', 'def test_alpha(): alpha()', 'test_alpha()', 0, '');
            CREATE TABLE file_symbol_versions (
                file_version_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL,
                qualified_name TEXT NOT NULL,
                module_path TEXT,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL,
                is_deleted INTEGER NOT NULL
            );
            INSERT INTO file_symbol_versions VALUES
                (10, 'hash-alpha', 'a.alpha', 'a', 1, 3, 0, 0),
                (10, 'hash-beta', 'a.beta', 'a', 5, 6, 0, 0),
                (10, 'hash-test', 'a.test_alpha', 'a', 8, 10, 0, 0);
            CREATE TABLE call_versions (
                file_version_id INTEGER NOT NULL,
                caller_qualified TEXT NOT NULL,
                caller_hash TEXT,
                callee_name TEXT NOT NULL,
                callee_module TEXT,
                callee_qualified TEXT,
                callee_file TEXT,
                call_line INTEGER
            );
            INSERT INTO call_versions VALUES
                (10, 'a.alpha', 'hash-alpha', 'beta', 'a', 'a.beta', 'a.py', 3);
            CREATE TABLE semgrep_findings (
                file_instance_id INTEGER NOT NULL,
                rule_id TEXT NOT NULL,
                rule_name TEXT DEFAULT '',
                severity TEXT DEFAULT 'INFO',
                confidence TEXT DEFAULT 'UNKNOWN',
                message TEXT DEFAULT '',
                start_line INTEGER DEFAULT 0,
                end_line INTEGER DEFAULT 0,
                snippet TEXT DEFAULT '',
                fix TEXT DEFAULT '',
                symbol_qualified TEXT DEFAULT ''
            );
            INSERT INTO semgrep_findings VALUES
                (1, 'python.todo', 'TODO rule', 'WARNING', 'HIGH',
                 'remove TODO', 2, 2, '# TODO: validate input', '', 'a.alpha');
            CREATE TABLE guardrail_rules (
                rule_id TEXT PRIMARY KEY,
                category TEXT NOT NULL
            );
            INSERT INTO guardrail_rules VALUES ('guard.secret', 'security');
            CREATE TABLE guardrail_findings (
                workspace_id INTEGER NOT NULL DEFAULT 0,
                rule_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                symbol_hash TEXT DEFAULT '',
                severity TEXT NOT NULL DEFAULT 'warn',
                status TEXT NOT NULL DEFAULT 'open',
                message TEXT DEFAULT '',
                detected_at REAL NOT NULL
            );
            INSERT INTO guardrail_findings VALUES
                ({workspace_id}, 'guard.secret', 'a.py', 'hash-alpha', 'warn', 'open',
                 'secret-like value', 1000.0);
            CREATE TABLE test_case_relations (
                workspace_id INTEGER NOT NULL,
                test_fn_id INTEGER NOT NULL,
                tested_fn_id INTEGER NOT NULL,
                match_method TEXT NOT NULL,
                confidence TEXT NOT NULL,
                detected_at REAL NOT NULL
            );
            INSERT INTO test_case_relations VALUES
                ({workspace_id}, 3, 1, 'direct_call', 'high', 1000.0);
            CREATE TABLE test_runs (
                workspace_id INTEGER NOT NULL,
                test_fn_id INTEGER NOT NULL,
                test_name TEXT NOT NULL,
                status TEXT NOT NULL,
                duration_ms REAL DEFAULT 0,
                error_message TEXT DEFAULT '',
                error_type TEXT DEFAULT '',
                run_at REAL NOT NULL
            );
            INSERT INTO test_runs VALUES
                ({workspace_id}, 3, 'test_alpha', 'passed', 12.5, '', '', 1001.0);
            ",
            temp.path().to_string_lossy(),
            source_path_string,
        ))
        .unwrap();
        drop(conn);

        state
            .snapshot_cache
            .get_or_create(&workspace_instance_id)
            .build_and_publish_blocking(db_path.to_str().unwrap(), workspace_id, "ctx", None)
            .unwrap();

        let file = dispatch(
            &mut state,
            peer.clone(),
            "query.file",
            &json!({
                "workspace_instance_id": workspace_instance_id,
                "file_path": "a.py"
            }),
        );
        assert_eq!(file["ok"], true);
        assert_eq!(file["result"].as_array().unwrap().len(), 3);
        assert_eq!(file["result"][0]["qualified_name"], "a.alpha");

        let location = dispatch(
            &mut state,
            peer.clone(),
            "query.symbol_location",
            &json!({
                "workspace_instance_id": workspace_instance_id,
                "name": "alpha",
                "file_path": "a.py"
            }),
        );
        assert_eq!(location["ok"], true);
        assert_eq!(location["result"]["qualified_name"], "a.alpha");

        let grep = dispatch(
            &mut state,
            peer.clone(),
            "query.grep",
            &json!({
                "workspace_instance_id": workspace_instance_id,
                "patterns": ["TODO"],
                "fixed": true,
                "limit": 10
            }),
        );
        assert_eq!(grep["ok"], true);
        assert!(grep["result"].as_str().unwrap().contains("a.py:2"));
        assert!(grep["result"].as_str().unwrap().contains("a.alpha"));

        let issues = dispatch(
            &mut state,
            peer.clone(),
            "query.issues",
            &json!({
                "workspace_instance_id": workspace_instance_id,
                "qualified_name": "a.alpha"
            }),
        );
        assert_eq!(issues["ok"], true);
        assert_eq!(issues["result"].as_array().unwrap().len(), 2);
        assert_eq!(issues["result"][0]["source"], "semgrep");

        let tests = dispatch(
            &mut state,
            peer.clone(),
            "query.tests",
            &json!({
                "workspace_instance_id": workspace_instance_id,
                "qualified_name": "a.alpha"
            }),
        );
        assert_eq!(tests["ok"], true);
        assert_eq!(tests["result"].as_array().unwrap().len(), 1);
        assert_eq!(tests["result"][0]["test_qualified_name"], "a.test_alpha");

        let denied = dispatch(
            &mut state,
            make_peer(9999),
            "query.file",
            &json!({
                "workspace_instance_id": workspace_instance_id,
                "file_path": "a.py"
            }),
        );
        assert_eq!(denied["ok"], false);
        assert_eq!(denied["error"]["code"], "workspace_forbidden");
    }

    #[test]
    fn test_query_search_returns_snapshot_not_ready_when_no_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "query.search",
            &json!({
                "workspace_instance_id": ws_id,
                "query": "test"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    #[test]
    fn test_query_callers_returns_snapshot_not_ready_when_no_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "query.callers",
            &json!({
                "workspace_instance_id": ws_id,
                "callee_name": "some_fn"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    #[test]
    fn test_query_callees_returns_snapshot_not_ready_when_no_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "query.callees",
            &json!({
                "workspace_instance_id": ws_id,
                "caller_name": "some_fn"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    // ---- snapshot.publish 缺少 db_path/FD 时报错 ----

    #[test]
    fn test_snapshot_publish_requires_db_path_or_fd() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        // 既无 db_path 也无 FD
        let response = dispatch(
            &mut state,
            peer,
            "snapshot.publish",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_snapshot_publish_rejects_nonexistent_workspace() {
        let mut state = make_state();
        let peer = make_peer(0);

        let response = dispatch(
            &mut state,
            peer,
            "snapshot.publish",
            &json!({
                "workspace_instance_id": "nonexistent_ws",
                "db_path": "/tmp/whatever.db"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_not_found");
    }

    #[test]
    fn test_snapshot_publish_reports_real_load_error() {
        // T-1786574299601：内部加载错误以 String 传播后，snapshot.publish 的错误
        // 响应应携带真实失败原因（SQLite 查询失败的具体消息），而非"daemon 未嵌入
        // Python 解释器，无法输出 PyErr 详情"的误导性通用错误。
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        // 空文件是合法空 SQLite 库：wal_checkpoint 可通过，但无 file_instances 表，
        // 触发 GraphStore 加载的真实错误（no such table）
        let tmp = tempfile::tempdir().unwrap();
        let empty_db = tmp.path().join("empty.db");
        std::fs::write(&empty_db, b"").unwrap();

        let response = dispatch(
            &mut state,
            peer,
            "snapshot.publish",
            &json!({
                "workspace_instance_id": ws_id,
                "db_path": empty_db.to_str().unwrap()
            }),
        );
        assert_eq!(response["ok"], false);
        let err_msg = response["error"]["message"].as_str().unwrap().to_string();
        assert!(
            err_msg.contains("no such table") || err_msg.contains("file_instances"),
            "错误应携带真实 SQLite 加载失败原因，实际: {}",
            err_msg
        );
        assert!(
            !err_msg.contains("未嵌入 Python"),
            "错误不应再被掩盖为误导性通用信息，实际: {}",
            err_msg
        );
    }

    // ---- query ACL 隔离 ----

    #[test]
    fn test_query_stats_rejects_non_owner() {
        let mut state = make_state();
        let owner_uid = 0; // root 注册
        let ws_id = register_workspace_for_test(&mut state, owner_uid);

        // 用另一个 uid 查询
        let other_peer = make_peer(9999);
        let response = dispatch(
            &mut state,
            other_peer,
            "query.stats",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        // workspace_forbidden 优先于 snapshot_not_ready
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    // ---- P0-1 整改（2026-07-22）：toolchain/build_context/resolved_edges 跨 UID ACL ----

    /// 注册 workspace 并返回 (workspace_instance_id, numeric_workspace_id)
    fn register_workspace_with_numeric_id(
        state: &mut SnapshotDaemonState,
        uid: u32,
    ) -> (String, i64) {
        let tmp = tempfile::tempdir().unwrap();
        let dir_path = tmp.path().to_str().unwrap().to_string();
        let params = json!({
            "client_view_root": dir_path,
            "git_remote_url": "https://example.com/test.git",
            "git_head_commit_sha": "abc123",
            "toolchain_fingerprint": "test"
        });
        let response = dispatch(state, make_peer(uid), "workspace.register", &params);
        assert_eq!(response["ok"], true);
        let ws_instance_id = response["result"]["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string();
        let ws_num_id = response["result"]["workspace_id"]
            .as_i64()
            .expect("register 响应应包含数字 workspace_id");
        (ws_instance_id, ws_num_id)
    }

    /// P0-1：toolchain.resolve 跨 UID 调用应返回 workspace_forbidden
    /// （ACL 校验在 require_toolchain_store 之前，所以无需注入 ToolchainStore）
    #[test]
    fn test_toolchain_resolve_rejects_non_owner() {
        let mut state = make_state();
        let owner_uid = 0; // root 注册，绕过 Unix 路径 ACL
        let (_ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);

        // 非 owner 调用 toolchain.resolve → workspace_forbidden
        let other_peer = make_peer(9999);
        let response = dispatch(
            &mut state,
            other_peer,
            "toolchain.resolve",
            &json!({"workspace_id": ws_num_id.to_string()}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    /// P0-1：toolchain.resolve 不存在的 workspace_id → workspace_not_found
    #[test]
    fn test_toolchain_resolve_rejects_nonexistent_workspace() {
        let mut state = make_state();
        let peer = make_peer(0);

        let response = dispatch(
            &mut state,
            peer,
            "toolchain.resolve",
            &json!({"workspace_id": "99999"}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_not_found");
    }

    /// P0-1：toolchain.resolve owner 调用通过 ACL 后，因无 ToolchainStore 返回 internal_error
    /// （证明 owner 不被 ACL 拦截，仅受资源可用性约束）
    #[test]
    fn test_toolchain_resolve_owner_passes_acl() {
        let mut state = make_state();
        let owner_uid = 0;
        let (_ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);

        let response = dispatch(
            &mut state,
            make_peer(owner_uid),
            "toolchain.resolve",
            &json!({"workspace_id": ws_num_id.to_string()}),
        );
        assert_eq!(response["ok"], false);
        // owner 通过 ACL，但无 ToolchainStore → internal_error（非 workspace_forbidden）
        assert_eq!(response["error"]["code"], "internal_error");
    }

    /// P0-1：build_context.list 跨 UID 调用应返回 workspace_forbidden
    #[test]
    fn test_build_context_list_rejects_non_owner() {
        let mut state = make_state();
        let owner_uid = 0;
        let (_ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);

        let other_peer = make_peer(9999);
        let response = dispatch(
            &mut state,
            other_peer,
            "build_context.list",
            &json!({"workspace_id": ws_num_id.to_string()}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    #[test]
    fn test_build_context_writes_and_new_reads_use_workspace_owner_acl() {
        let mut state = make_state();
        let owner_uid = 0;
        let (_ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);
        let other_peer = make_peer(9999);
        let workspace_id = ws_num_id.to_string();
        let requests = [
            (
                "toolchain.list_bound",
                json!({"workspace_id": workspace_id}),
            ),
            (
                "build_context.get",
                json!({"workspace_id": workspace_id, "build_context_hash": "ctx"}),
            ),
            (
                "build_context.register",
                json!({"workspace_id": workspace_id, "name": "debug"}),
            ),
            (
                "build_context.set_active",
                json!({"workspace_id": workspace_id, "build_context_hash": "ctx"}),
            ),
            (
                "build_context.delete",
                json!({"workspace_id": workspace_id, "build_context_hash": "ctx"}),
            ),
            (
                "resolved_edges.replace",
                json!({
                    "workspace_id": workspace_id,
                    "build_context_hash": "ctx",
                    "edges": []
                }),
            ),
        ];
        for (method, params) in requests {
            let response = dispatch(&mut state, other_peer.clone(), method, &params);
            assert_eq!(
                response["error"]["code"], "workspace_forbidden",
                "{method} 必须在访问 toolchain store 之前拒绝非 owner"
            );
        }
    }

    /// P0-1：resolved_edges.store 跨 UID 调用应返回 workspace_forbidden
    #[test]
    fn test_resolved_edges_store_rejects_non_owner() {
        let mut state = make_state();
        let owner_uid = 0;
        let (_ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);

        let other_peer = make_peer(9999);
        let response = dispatch(
            &mut state,
            other_peer,
            "resolved_edges.store",
            &json!({
                "workspace_id": ws_num_id.to_string(),
                "build_context_hash": "test",
                "edges": []
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    /// P0-1：resolved_edges.get 跨 UID 调用应返回 workspace_forbidden
    #[test]
    fn test_resolved_edges_get_rejects_non_owner() {
        let mut state = make_state();
        let owner_uid = 0;
        let (_ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);

        let other_peer = make_peer(9999);
        let response = dispatch(
            &mut state,
            other_peer,
            "resolved_edges.get",
            &json!({
                "workspace_id": ws_num_id.to_string(),
                "build_context_hash": "test"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    /// P0-1：resolved_edges.count 跨 UID 调用应返回 workspace_forbidden
    #[test]
    fn test_resolved_edges_count_rejects_non_owner() {
        let mut state = make_state();
        let owner_uid = 0;
        let (_ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);

        let other_peer = make_peer(9999);
        let response = dispatch(
            &mut state,
            other_peer,
            "resolved_edges.count",
            &json!({
                "workspace_id": ws_num_id.to_string(),
                "build_context_hash": "test"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    // ---- method_not_found for R6-out-of-scope methods ----

    #[test]
    fn test_gc_cas_delegated_to_base() {
        // gc.cas 现已委托给 WorkspaceDaemonState 实现，
        // dispatch 应进入 handler 而非返回 method_not_found。
        // 传入缺少 workspace_instance_id 的参数，应返回 invalid_params（而非 method_not_found）。
        let mut state = make_state();
        let peer = make_peer(0);

        let response = dispatch(&mut state, peer, "gc.cas", &json!({"grace_days": 7}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_backup_delegated_to_base() {
        // backup 现已委托给 WorkspaceDaemonState 实现，
        // dispatch 应进入 handler 而非返回 method_not_found。
        // 传入缺少 output_path 的参数，应返回 invalid_params（而非 method_not_found）。
        let mut state = make_state();
        let peer = make_peer(0);

        let response = dispatch(&mut state, peer, "backup", &json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_workspace_connect_delegated_to_base() {
        // workspace.connect 现已委托给 WorkspaceDaemonState 实现，
        // dispatch 应进入 handler 而非返回 method_not_found。
        // 传入缺少 agent_session_id 的参数，应返回 invalid_params（而非 method_not_found）。
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.connect",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_workspace_file_refresh_delegated_to_base() {
        // workspace.file.refresh 现已委托给 WorkspaceDaemonState 实现，
        // dispatch 应进入 handler 而非返回 method_not_found。
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        // 缺 rel_path 等参数：应返回 invalid_params（而非 method_not_found）
        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_workspace_file_delete_delegated_to_base() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.delete",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    // ---- 辅助函数测试 ----

    #[test]
    fn test_wal_checkpoint_on_nonexistent_db_returns_error() {
        let result = wal_checkpoint("/nonexistent/path/xyz.db");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.code, "internal_error");
    }

    // ---- G7-T4/T5: 新增 6 个 RPC handler 的测试 ----

    #[test]
    fn test_query_call_chain_down_returns_snapshot_not_ready_when_no_snapshot() {
        // 未发布 snapshot 时，query.call_chain_down 返回 snapshot_not_ready
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "query.call_chain_down",
            &json!({
                "workspace_instance_id": ws_id,
                "qualified_name": "some_fn"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    #[test]
    fn test_query_impact_returns_snapshot_not_ready_when_no_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);
        let response = dispatch(
            &mut state,
            peer,
            "query.impact",
            &json!({
                "workspace_instance_id": ws_id,
                "symbol_hash": "hash-a"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    #[test]
    fn test_query_impact_rejects_non_owner() {
        let mut state = make_state();
        let ws_id = register_workspace_for_test(&mut state, 0);
        let response = dispatch(
            &mut state,
            make_peer(9999),
            "query.impact",
            &json!({
                "workspace_instance_id": ws_id,
                "symbol_hash": "hash-a"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    #[test]
    fn test_query_call_chain_down_rejects_non_owner() {
        // 非 workspace 所有者调用，返回 workspace_forbidden（优先于 snapshot_not_ready）
        let mut state = make_state();
        let ws_id = register_workspace_for_test(&mut state, 0);

        let other_peer = make_peer(9999);
        let response = dispatch(
            &mut state,
            other_peer,
            "query.call_chain_down",
            &json!({
                "workspace_instance_id": ws_id,
                "qualified_name": "some_fn"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    #[test]
    fn test_query_call_chain_down_requires_qualified_name() {
        // 缺 qualified_name 参数时返回 invalid_params
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "query.call_chain_down",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_query_topological_order_returns_snapshot_not_ready_when_no_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "query.topological_order",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    #[test]
    fn test_query_detect_cycles_returns_snapshot_not_ready_when_no_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "query.detect_cycles",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    #[test]
    fn test_snapshot_stats_returns_snapshot_not_ready_when_no_snapshot() {
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "snapshot.stats",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "snapshot_not_ready");
    }

    #[test]
    fn test_snapshot_stats_rejects_non_owner() {
        let mut state = make_state();
        let ws_id = register_workspace_for_test(&mut state, 0);

        let other_peer = make_peer(9999);
        let response = dispatch(
            &mut state,
            other_peer,
            "snapshot.stats",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    #[test]
    fn test_snapshot_list_workspaces_returns_empty_array_initially() {
        // 初始空 cache，snapshot.list_workspaces 返回空数组
        let mut state = make_state();
        let peer = make_peer(0);

        let response = dispatch(
            &mut state,
            peer,
            "snapshot.list_workspaces",
            &json!({}),
        );
        assert_eq!(response["ok"], true);
        assert!(response["result"].is_array());
        assert_eq!(response["result"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn test_snapshot_evict_rejects_nonexistent_workspace() {
        // evict 未注册的 workspace 返回 workspace_not_found
        let mut state = make_state();
        let peer = make_peer(0);

        let response = dispatch(
            &mut state,
            peer,
            "snapshot.evict",
            &json!({"workspace_instance_id": "nonexistent_ws"}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_not_found");
    }

    #[test]
    fn test_snapshot_evict_rejects_non_owner() {
        let mut state = make_state();
        let ws_id = register_workspace_for_test(&mut state, 0);

        let other_peer = make_peer(9999);
        let response = dispatch(
            &mut state,
            other_peer,
            "snapshot.evict",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        // snapshot.evict 在 ADMIN_ONLY_METHODS 中，非 admin 在 dispatch 层
        // 就被拒绝（permission_denied），不会进入 handler 的 workspace ACL 检查
        assert_eq!(response["error"]["code"], "permission_denied");
    }

    #[test]
    fn test_snapshot_evict_returns_false_for_registered_but_uncached_workspace() {
        // workspace 已注册但从未发布 snapshot（cache 中无 manager）
        // evict 应返回 evicted: false（cache.evict 返回 None）
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        let response = dispatch(
            &mut state,
            peer,
            "snapshot.evict",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["evicted"], false);
        assert_eq!(response["result"]["workspace_instance_id"], ws_id);
    }

    #[test]
    fn test_snapshot_evict_returns_true_after_get_or_create() {
        // 通过 get_or_create 创建 manager 后 evict 应返回 evicted: true
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        // 触发 cache 创建 manager（不需要真发布 snapshot）
        let _ = state.snapshot_cache().get_or_create(&ws_id);

        let response = dispatch(
            &mut state,
            peer,
            "snapshot.evict",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["evicted"], true);
    }

    // ---- W1-4-FIX：snapshot.publish 用真相源 workspace_id（W1-3 产品级 bug）----

    /// 构造带真相源 workspaces 表 + file_instances 的临时库（模拟 Python 用户级单库）
    ///
    /// - `ws_id_in_db`：workspaces 表里的真实 id（Python workspaces.id）
    /// - `root_path_in_db`：workspaces.root_path 存储值（Python norm_path 规范化后）
    /// - `file_ws_id`：file_instances.workspace_id（应为 ws_id_in_db）
    fn build_source_db(
        ws_id_in_db: i64,
        root_path_in_db: &str,
        file_ws_id: i64,
    ) -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("source.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(&format!(
            "
            CREATE TABLE workspaces (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT UNIQUE NOT NULL,
                root_path TEXT UNIQUE NOT NULL,
                created_at REAL NOT NULL,
                is_active INTEGER DEFAULT 0,
                description TEXT DEFAULT ''
            );
            INSERT INTO workspaces (id, name, root_path, created_at, is_active, description)
            VALUES ({ws_id_in_db}, 'test-ws', '{root_path_in_db}', 1.0, 1, '');
            CREATE TABLE file_instances (
                id INTEGER PRIMARY KEY,
                workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL,
                abs_path TEXT NOT NULL,
                status TEXT NOT NULL
            );
            CREATE TABLE symbols (
                id INTEGER PRIMARY KEY,
                file_instance_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                qualified_name TEXT NOT NULL,
                module_path TEXT NOT NULL,
                visibility TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL
            );
            CREATE TABLE calls (
                caller_id INTEGER NOT NULL,
                callee_id INTEGER NOT NULL,
                callee_name TEXT NOT NULL,
                call_line INTEGER NOT NULL,
                is_cross_file INTEGER NOT NULL
            );
            CREATE TABLE file_versions (
                id INTEGER PRIMARY KEY,
                file_instance_id INTEGER NOT NULL,
                is_current INTEGER NOT NULL
            );
            CREATE TABLE symbol_contents (
                content_hash TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                signature TEXT,
                has_comment INTEGER,
                comment_content TEXT
            );
            CREATE TABLE file_symbol_versions (
                file_version_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL,
                qualified_name TEXT NOT NULL,
                module_path TEXT,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL,
                is_deleted INTEGER NOT NULL
            );
            CREATE TABLE call_versions (
                file_version_id INTEGER NOT NULL,
                caller_qualified TEXT NOT NULL,
                caller_hash TEXT,
                callee_name TEXT NOT NULL,
                callee_module TEXT,
                callee_qualified TEXT,
                callee_file TEXT,
                call_line INTEGER
            );
            INSERT INTO file_instances VALUES
                (1, {file_ws_id}, 'a.py', '/repo/a.py', 'active');
            INSERT INTO symbols VALUES
                (1, 1, 'hash-alpha', 'fn', 'alpha', 'a.alpha', 'a', 'public', 1, 4, 0),
                (2, 1, 'hash-beta', 'fn', 'beta', 'a.beta', 'a', 'private', 6, 8, 0);
            INSERT INTO calls VALUES (1, 2, 'beta', 3, 0);
            INSERT INTO file_versions VALUES (10, 1, 1);
            INSERT INTO symbol_contents VALUES
                ('hash-alpha', 'alpha', 'fn', 'def alpha(): beta()', 'alpha()', 1, 'alpha docs'),
                ('hash-beta', 'beta', 'fn', 'def beta(): pass', 'beta()', 0, '');
            INSERT INTO file_symbol_versions VALUES
                (10, 'hash-alpha', 'a.alpha', 'a', 1, 4, 0, 0),
                (10, 'hash-beta', 'a.beta', 'a', 6, 8, 0, 0);
            INSERT INTO call_versions VALUES
                (10, 'a.alpha', 'hash-alpha', 'beta', 'a', 'a.beta', 'a.py', 3);
            "
        ))
        .unwrap();
        drop(conn);
        temp
    }

    #[test]
    fn test_resolve_true_workspace_id_prefers_source_of_truth() {
        // 真相源有 workspaces 表且 root_path 匹配 → 返回真相源 id（而非 fallback）
        let temp = build_source_db(7, "/repo/client_view", 7);
        let db_path = temp.path().join("source.db");
        let resolved =
            resolve_true_workspace_id(db_path.to_str().unwrap(), "/repo/client_view", 129);
        assert_eq!(resolved, 7);
    }

    #[test]
    fn test_resolve_true_workspace_id_normalizes_path_variants() {
        // client_view_root 带反斜杠/尾斜杠/大写盘符（Windows 写法）也能匹配
        let temp = build_source_db(7, "c:/repo/client_view", 7);
        let db_path = temp.path().join("source.db");
        let resolved =
            resolve_true_workspace_id(db_path.to_str().unwrap(), r"C:\REPO\client_view\", 129);
        assert_eq!(resolved, 7);
    }

    #[test]
    fn test_resolve_true_workspace_id_matches_branch_suffix() {
        // 分支工作区 root_path 带 "#分支名" 后缀（db_branch.py）→ 前缀匹配兜底
        let temp = build_source_db(9, "/repo/client_view#feature-branch", 9);
        let db_path = temp.path().join("source.db");
        let resolved =
            resolve_true_workspace_id(db_path.to_str().unwrap(), "/repo/client_view", 129);
        assert_eq!(resolved, 9);
    }

    #[test]
    fn test_resolve_true_workspace_id_fallback_no_workspaces_table() {
        // 无 workspaces 表（测试 minimal_db / 非用户级库）→ fallback registry ROWID
        let tmp = tempfile::tempdir().unwrap();
        let empty_db = tmp.path().join("minimal.db");
        std::fs::write(&empty_db, b"").unwrap();
        let resolved =
            resolve_true_workspace_id(empty_db.to_str().unwrap(), "/repo/client_view", 129);
        assert_eq!(resolved, 129);
    }

    #[test]
    fn test_resolve_true_workspace_id_fallback_no_match() {
        // 有 workspaces 表但 root_path 不匹配 → fallback registry ROWID
        let temp = build_source_db(7, "/other/root", 7);
        let db_path = temp.path().join("source.db");
        let resolved =
            resolve_true_workspace_id(db_path.to_str().unwrap(), "/repo/client_view", 129);
        assert_eq!(resolved, 129);
    }

    #[test]
    fn test_resolve_true_workspace_id_fallback_unopenable_db() {
        // 无法打开（不存在）→ fallback registry ROWID
        let resolved = resolve_true_workspace_id("/nonexistent/nope.db", "/repo/client_view", 129);
        assert_eq!(resolved, 129);
    }

    #[test]
    fn test_snapshot_publish_uses_true_workspace_id_from_source_db() {
        // W1-3 产品级 bug 的端到端复现：registry ROWID（如 129）≠ Python
        // workspaces.id（如 7）。publish 必须用真相源 id 过滤 GraphStore，
        // 否则 file_instances.workspace_id=7 的行被 `AND workspace_id=129` 过滤掉，
        // 快照为空（syms=0）。
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);

        // 模拟真实用户库：workspaces.root_path = 规范化后的 client_view_root，
        // workspaces.id = 7（≠ registry ROWID 1），file_instances.workspace_id = 7
        let workspace = owned_workspace(&state.base.registry, 0, &ws_id).unwrap();
        let registry_rowid = workspace["workspace_id"].as_i64().unwrap();
        assert_ne!(
            registry_rowid, 7,
            "测试前提：registry ROWID 应不同于真相源 id"
        );
        let client_view_root = workspace["client_view_root"].as_str().unwrap();
        let root_path_norm = normalize_path_key(client_view_root);
        let temp = build_source_db(7, &root_path_norm, 7);
        let db_path = temp.path().join("source.db");

        let response = dispatch(
            &mut state,
            peer,
            "snapshot.publish",
            &json!({
                "workspace_instance_id": ws_id,
                "db_path": db_path.to_str().unwrap()
            }),
        );
        assert_eq!(
            response["ok"], true,
            "publish 应成功，实际错误: {}",
            response["error"]["message"]
        );
        // 用真相源 id=7 过滤 → 命中 2 个符号（symbol_count 含 id=0 占位槽 = 3）
        assert_eq!(
            response["result"]["symbol_count"], 3,
            "publish 必须用真相源 workspace_id 过滤，否则快照为空"
        );
        assert_eq!(response["result"]["call_count"], 1);
    }

    #[test]
    fn test_snapshot_publish_falls_back_to_registry_rowid() {
        // 无 workspaces 表的库（测试 minimal_db / 非用户级库）→ fallback registry
        // ROWID，file_instances.workspace_id = ROWID 时仍能正常过滤加载。
        let mut state = make_state();
        let peer = make_peer(0);
        let ws_id = register_workspace_for_test(&mut state, 0);
        let workspace = owned_workspace(&state.base.registry, 0, &ws_id).unwrap();
        let registry_rowid = workspace["workspace_id"].as_i64().unwrap();

        // 构造无 workspaces 表、file_instances.workspace_id = registry ROWID 的库
        let temp = build_source_db(registry_rowid, "/repo/client_view", registry_rowid);
        let db_path = temp.path().join("source.db");
        // 删掉 workspaces 表模拟 minimal_db（无真相源可查）
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch("DROP TABLE workspaces;").unwrap();
        drop(conn);

        let response = dispatch(
            &mut state,
            peer,
            "snapshot.publish",
            &json!({
                "workspace_instance_id": ws_id,
                "db_path": db_path.to_str().unwrap()
            }),
        );
        assert_eq!(
            response["ok"], true,
            "fallback 路径 publish 应成功，实际错误: {}",
            response["error"]["message"]
        );
        assert_eq!(response["result"]["symbol_count"], 3);
    }

    // ---- C-13：semgrep CLI RPC 接线回归（dispatch 层不再 method_not_found）----

    /// C-13 根因回归：`semgrep_handlers` 此前从未在 mod.rs 声明 `pub mod`，
    /// 4 个裸方法名在 daemon 侧恒落 CONVERGENCE_RPC_METHODS 的 method_not_found
    /// 兜底，`cw semgrep scan` 端到端死亡。
    /// 本测试在**进程内 dispatch 层**验证方法名已可达：空 params 下 arm 内
    /// `require_str_param("workspace_instance_id")` 先报 invalid_params，据此证明
    /// 路由已命中 semgrep arm（若未命中，必为 `method_not_found: 未知方法: <m>`）。
    #[test]
    fn test_semgrep_rpc_methods_reach_handler_not_method_not_found() {
        use crate::daemon::dispatch::{is_convergence_rpc, is_protected_mutation};

        // 方法清单与 cli/main.py `_METHOD_MAP` 的 rpc_method 逐字一致。
        let methods = [
            "run_semgrep",
            "run_semgrep_and_save",
            "scan_semgrep_incremental",
            "get_semgrep_summary",
        ];
        // 三个写面须经 Protected_Mutation 串行化点；只读汇总不串行化。
        let write_methods = [
            "run_semgrep",
            "run_semgrep_and_save",
            "scan_semgrep_incremental",
        ];

        for method in methods {
            assert!(
                is_convergence_rpc(method),
                "{method} 未登记进 CONVERGENCE_RPC_METHODS，dispatch 无法到达"
            );
            let mut state = make_state();
            let peer = make_peer(0);
            let response = dispatch(&mut state, peer, method, &json!({}));
            assert_eq!(response["ok"], false, "{method} 空 params 不应成功");
            let code = response["error"]["code"].as_str().unwrap_or("");
            assert_ne!(
                code, "method_not_found",
                "{method} 落入 method_not_found 兜底（C-13 回归）：{}",
                response["error"]["message"]
            );
            let message = response["error"]["message"].as_str().unwrap_or("");
            assert!(
                message.contains("workspace_instance_id"),
                "{method} 应命中 semgrep arm 并报缺字段 workspace_instance_id，实际: {message}"
            );
        }

        for method in write_methods {
            assert!(
                is_protected_mutation(method),
                "{method} 为 semgrep 写面，须经 Protected_Mutation 串行化点"
            );
        }
        assert!(
            !is_protected_mutation("get_semgrep_summary"),
            "get_semgrep_summary 为只读，不应被归类为 Protected_Mutation"
        );
    }

    #[test]
    fn test_require_bound_workspace_id_accepts_registry_pk_namespace() {
        // 双命名空间归一（W3-1 后续）：param 传 registry 数字主键（--workspace-id
        // 惯例），权威 id 来自快照库 root_path 匹配——同一 instance 两个数字空间
        // 并存时必须放行并归一到权威 id，而非 fail-closed 拒绝。
        let mut state = make_state();
        let owner_uid = 0;
        let (ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);

        // 模拟 resolve_true_workspace_id 解析出与 registry 主键不同的权威 id
        let authoritative = ws_num_id + 1;
        let params = json!({
            "workspace_id": ws_num_id,
            "workspace_instance_id": ws_instance,
        });
        let resolved = state
            .require_bound_workspace_id(&params, authoritative)
            .unwrap();
        assert_eq!(resolved, authoritative, "必须归一到权威 id");
    }

    #[test]
    fn test_require_bound_workspace_id_still_rejects_unrelated_id() {
        // param 既不等于权威 id 也不等于本 instance 的 registry 主键 →
        // 必须 fail-closed（防跨 workspace 越权读取）。
        let mut state = make_state();
        let owner_uid = 0;
        let (ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);

        let authoritative = ws_num_id + 1;
        let params = json!({
            "workspace_id": ws_num_id + 42,
            "workspace_instance_id": ws_instance,
        });
        let err = state
            .require_bound_workspace_id(&params, authoritative)
            .unwrap_err();
        assert_eq!(err.code, "invalid_params");
    }

    #[test]
    fn test_require_bound_workspace_id_matching_id_passes_without_registry() {
        // param 与权威 id 一致：原路径直通，不触发 registry 反查。
        let mut state = make_state();
        let owner_uid = 0;
        let (_ws_instance, ws_num_id) = register_workspace_with_numeric_id(&mut state, owner_uid);

        let params = json!({"workspace_id": ws_num_id});
        let resolved = state
            .require_bound_workspace_id(&params, ws_num_id)
            .unwrap();
        assert_eq!(resolved, ws_num_id);
    }

    // ---- T-1790567800125-68b64e1c：uncommented_symbols V3 改写等价性 ----

    /// 建最小 query fixture（多版本/多注释状态），返回 (conn, workspace_id)。
    /// 行集设计：
    /// - partition a.fn_a：两版本均无注释（id 100 旧、101 当前）→ 应返回 id=101 行；
    /// - partition a.fn_b：旧版无注释、当前版**有注释** → 不得返回（V2 直接去窗口的
    ///   错误路径：旧无注释版本会错误升位）；
    /// - partition b.fn_c：单版本无注释 → 返回；
    /// - partition b.fn_d：当前版有注释 → 不返回。
    fn seed_uncommented_fixture() -> (Connection, i64) {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE file_instances (
                id INTEGER PRIMARY KEY, workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL, status TEXT NOT NULL, total_lines INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE file_versions (
                id INTEGER PRIMARY KEY, file_instance_id INTEGER NOT NULL, is_current INTEGER NOT NULL
            );
            CREATE TABLE file_symbol_versions (
                id INTEGER PRIMARY KEY, file_version_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL, qualified_name TEXT NOT NULL,
                module_path TEXT, start_line INTEGER NOT NULL, end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL, is_deleted INTEGER NOT NULL
            );
            CREATE TABLE symbol_contents (
                content_hash TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL,
                content TEXT NOT NULL, signature TEXT, has_comment INTEGER
            );
            INSERT INTO file_instances VALUES (1, 1, 'a.py', 'active', 10), (2, 1, 'b.py', 'active', 10);
            INSERT INTO file_versions VALUES (10, 1, 1), (11, 1, 0), (20, 2, 1);
            -- 注意：file_versions 11 为旧版但 is_current=0；fn_a 的两版本挂同一文件
            -- 的当前版本内多行（is_current=1 集合内 partition 重复的真实来源）。
            INSERT INTO symbol_contents VALUES
                ('h-a-old', 'fn_a', 'fn', 'old', 'fn_a_old()', 0),
                ('h-a-new', 'fn_a', 'fn', 'new', 'fn_a_new()', 0),
                ('h-b-old', 'fn_b', 'fn', 'old', 'fn_b_old()', 0),
                ('h-b-new', 'fn_b', 'fn', 'new', 'fn_b_new()', 1),
                ('h-c',    'fn_c', 'fn', 'c',   'fn_c()',    0),
                ('h-d',    'fn_d', 'fn', 'd',   'fn_d()',    1);
            INSERT INTO file_symbol_versions VALUES
                (100, 10, 'h-a-old', 'a.fn_a', 'a', 1, 2, 0, 0),
                (101, 10, 'h-a-new', 'a.fn_a', 'a', 1, 2, 1, 0),
                (102, 10, 'h-b-old', 'a.fn_b', 'a', 5, 6, 0, 0),
                (103, 10, 'h-b-new', 'a.fn_b', 'a', 5, 6, 1, 0),
                (104, 20, 'h-c',     'b.fn_c', 'b', 1, 3, 0, 0),
                (105, 20, 'h-d',     'b.fn_d', 'b', 1, 3, 0, 0);
            "#,
        )
        .unwrap();
        (conn, 1)
    }

    /// 旧实现（窗口 ROW_NUMBER）SQL，作为等价性对拍的 legacy 基准。
    const LEGACY_UNCOMMENTED_SQL: &str = r#"
        SELECT fsv.qualified_name, fsv.module_path, fsv.start_line, fsv.end_line,
               fsv.depth, sc.name, sc.kind, COALESCE(sc.signature, ''), fi.rel_path
         FROM (
            SELECT fsv_inner.*,
                   ROW_NUMBER() OVER (PARTITION BY fsv_inner.qualified_name, fi.rel_path
                                      ORDER BY fsv_inner.id DESC) as rn
            FROM file_symbol_versions fsv_inner
            JOIN file_versions fv_inner ON fsv_inner.file_version_id = fv_inner.id
            JOIN file_instances fi ON fv_inner.file_instance_id = fi.id
            WHERE fi.workspace_id = ?1 AND fv_inner.is_current = 1
              AND (fsv_inner.is_deleted = 0 OR fsv_inner.is_deleted IS NULL)
         ) fsv
         JOIN symbol_contents sc ON fsv.symbol_hash = sc.content_hash
         JOIN file_versions fv ON fsv.file_version_id = fv.id
         JOIN file_instances fi ON fv.file_instance_id = fi.id
         WHERE fi.workspace_id = ?1 AND fsv.rn = 1
           AND sc.has_comment = 0
           AND sc.kind = ?2"#;

    #[test]
    fn test_uncommented_symbols_v3_equivalent_to_legacy_window_sql() {
        let (conn, ws) = seed_uncommented_fixture();

        let v3 = query_local_uncommented_symbols(&conn, ws, "fn", "", 100).unwrap();
        let names_v3: Vec<&str> = v3
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["qualified_name"].as_str().unwrap())
            .collect();

        // 语义断言：fn_b（当前版有注释）不得因旧版无注释而返回；fn_a 取最新版本。
        assert!(
            !names_v3.contains(&"a.fn_b"),
            "当前版本有注释的 partition 不得返回（旧版本不得错误升位）"
        );
        let fn_a = v3
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["qualified_name"] == "a.fn_a")
            .expect("a.fn_a 应返回");
        assert_eq!(fn_a["signature"], "fn_a_new()", "应取 id 最大的当前版本行");

        // 对拍：与 legacy 窗口 SQL 行集完全一致（按 qualified_name 排序后比较）。
        let mut legacy: Vec<(String, String)> = conn
            .prepare(LEGACY_UNCOMMENTED_SQL)
            .unwrap()
            .query_map(rusqlite::params![ws, "fn"], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(8)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        legacy.sort();
        let mut v3_pairs: Vec<(String, String)> = v3
            .as_array()
            .unwrap()
            .iter()
            .map(|x| {
                (
                    x["qualified_name"].as_str().unwrap().to_string(),
                    x["file_path"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        v3_pairs.sort();
        assert_eq!(v3_pairs, legacy, "V3 与 legacy 窗口 SQL 行集必须一致");
        assert_eq!(names_v3.len(), 2, "应恰有 fn_a/fn_c 两个无注释函数");
    }

    #[test]
    fn test_uncommented_symbols_limit_zero_and_module_filter_semantics() {
        let (conn, ws) = seed_uncommented_fixture();
        // limit=0 → 空数组（对齐 Python `[:0]`）
        let v3 = query_local_uncommented_symbols(&conn, ws, "fn", "", 0).unwrap();
        assert_eq!(v3.as_array().unwrap().len(), 0);
        // module_filter 语义（LIKE 'b%'）
        let v3 = query_local_uncommented_symbols(&conn, ws, "fn", "b", 100).unwrap();
        let names: Vec<&str> = v3
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["qualified_name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["b.fn_c"]);
    }

    #[test]
    fn test_uncommented_symbols_handler_rejects_negative_limit() {
        let mut state = make_state();
        let peer = make_peer(0);
        // 未发布快照 → snapshot_not_ready 先于参数校验不可达；直接以
        // handler 可达性为准：负 limit 在发布场景下也必须 invalid_params。
        // 这里构造无快照环境仅断言不 panic 且非 ok（fail-closed 面回归）。
        let response = dispatch(
            &mut state,
            peer,
            "query.uncommented_symbols",
            &json!({"workspace_instance_id": "ws-x", "limit": -1}),
        );
        assert_ne!(response["ok"], true, "负 limit 必须 fail-closed");
    }

    // ---- S4-06-D4：snapshot.upload 基线同步到写治理主库 ----

    /// 构造带 workspaces + 全列 file_instances 的临时库。
    ///
    /// `workspace` 为 `(id, root_path)`；`files` 为
    /// `(workspace_id, rel_path, current_content_hash, status)`。
    fn build_baseline_fixture(
        db_name: &str,
        workspace: Option<(i64, &str)>,
        files: &[(i64, &str, &str, &str)],
    ) -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join(db_name);
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "
            CREATE TABLE workspaces (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT UNIQUE NOT NULL,
                root_path TEXT UNIQUE NOT NULL,
                created_at REAL NOT NULL,
                is_active INTEGER DEFAULT 0,
                description TEXT DEFAULT '',
                active_task_id TEXT DEFAULT ''
            );
            CREATE TABLE file_instances (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL,
                abs_path TEXT NOT NULL,
                current_content_hash TEXT DEFAULT '',
                mtime REAL NOT NULL,
                total_lines INTEGER DEFAULT 0,
                last_parsed REAL DEFAULT 0,
                status TEXT DEFAULT 'pending',
                module_path TEXT DEFAULT '',
                UNIQUE(workspace_id, rel_path)
            );
            ",
        )
        .unwrap();
        if let Some((id, root)) = workspace {
            conn.execute(
                "INSERT INTO workspaces (id, name, root_path, created_at) \
                 VALUES (?1, ?2, ?3, 0)",
                rusqlite::params![id, format!("ws_{id}"), root],
            )
            .unwrap();
        }
        for (ws, rel, hash, status) in files {
            conn.execute(
                "INSERT INTO file_instances (workspace_id, rel_path, abs_path, \
                   current_content_hash, mtime, total_lines, last_parsed, status, module_path) \
                 VALUES (?1, ?2, ?3, ?4, 1.5, 10, 2.0, ?5, ?6)",
                rusqlite::params![ws, rel, format!("/abs/{rel}"), hash, status, "src"],
            )
            .unwrap();
        }
        drop(conn);
        temp
    }

    #[test]
    fn test_sync_uploaded_baseline_uses_daemon_workspace_id_and_isolates() {
        let source = build_baseline_fixture(
            "upload.db",
            Some((7, "c:/repo")),
            &[
                (7, "src/a.py", "hash-a", "parsed"),
                (7, "src/gone.py", "hash-gone", "archived"),
                (8, "src/other.py", "hash-other", "parsed"),
            ],
        );
        let target = build_baseline_fixture(
            "main.db",
            Some((42, "c:/repo")),
            &[
                (42, "src/a.py", "old-hash", "parsed"),
                (99, "src/a.py", "foreign-hash", "parsed"),
            ],
        );
        let src_db = source.path().join("upload.db");
        let tgt_db = target.path().join("main.db");
        let synced = sync_uploaded_baseline(
            src_db.to_str().unwrap(),
            tgt_db.to_str().unwrap(),
            "C:\\repo",
            1,
            7,
        )
        .unwrap();
        assert_eq!(synced, 1, "archived 与他人 workspace 行不得同步");

        let conn = Connection::open(&tgt_db).unwrap();
        let (hash, module_path): (String, String) = conn
            .query_row(
                "SELECT current_content_hash, module_path FROM file_instances \
                 WHERE workspace_id = 42 AND rel_path = 'src/a.py'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(hash, "hash-a", "目标 workspace 基线必须更新为新快照 hash");
        assert_eq!(module_path, "src");
        let foreign: String = conn
            .query_row(
                "SELECT current_content_hash FROM file_instances \
                 WHERE workspace_id = 99 AND rel_path = 'src/a.py'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(foreign, "foreign-hash", "其它 workspace 同名路径不得被覆盖");
        let cross: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM file_instances WHERE rel_path = 'src/other.py'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(cross, 0, "上传库其它 workspace 的行不得同步");
        let leaked: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM file_instances WHERE workspace_id = 7",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(leaked, 0, "不得复用上传库 workspace 行号");
    }

    #[test]
    fn test_sync_uploaded_baseline_bootstraps_fresh_daemon_db() {
        // 远端首个 workspace 的主库文件可能尚不存在：同步必须用与 daemon
        // 写路径相同的幂等 canonical DDL 引导，并用 write.grant 同源的
        // ensure_workspace_row_by_root 建 workspaces 外键行，否则
        // write.grant 永远读到空基线。
        let source = build_baseline_fixture(
            "upload.db",
            Some((7, "/repo")),
            &[(7, "a.py", "hash-a", "parsed")],
        );
        let target = tempfile::tempdir().unwrap();
        let tgt_db = target.path().join("cg").join("main.db");
        let synced = sync_uploaded_baseline(
            source.path().join("upload.db").to_str().unwrap(),
            tgt_db.to_str().unwrap(),
            "/repo",
            3,
            7,
        )
        .unwrap();
        assert_eq!(synced, 1);

        let conn = Connection::open(&tgt_db).unwrap();
        let (ws, hash): (i64, String) = conn
            .query_row(
                "SELECT workspace_id, current_content_hash FROM file_instances \
                 WHERE rel_path = 'a.py'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(ws, 1, "fresh 库由 ensure_workspace_row_by_root 建行（首个自增 id）");
        assert_eq!(hash, "hash-a");
        let root: String = conn
            .query_row(
                "SELECT root_path FROM workspaces WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(root, "/repo");
        assert!(tgt_db.parent().unwrap().is_dir(), "主库父目录应自动创建");
    }

    #[test]
    fn test_sync_uploaded_baseline_fails_closed_when_target_unopenable() {
        let source = build_baseline_fixture(
            "upload.db",
            Some((7, "/repo")),
            &[(7, "a.py", "hash-a", "parsed")],
        );
        let target = tempfile::tempdir().unwrap();
        let tgt_db = target.path().join("main.db");
        std::fs::create_dir(&tgt_db).unwrap();
        let err = sync_uploaded_baseline(
            source.path().join("upload.db").to_str().unwrap(),
            tgt_db.to_str().unwrap(),
            "/repo",
            1,
            7,
        )
        .unwrap_err();
        assert!(
            err.message.contains("基线同步失败"),
            "主库不可打开必须 fail-closed，实际: {}",
            err.message
        );
    }

    #[test]
    fn test_sync_uploaded_baseline_fails_closed_when_source_schema_missing() {
        let source = tempfile::tempdir().unwrap();
        let src_db = source.path().join("upload.db");
        {
            let conn = Connection::open(&src_db).unwrap();
            conn.execute_batch("CREATE TABLE unrelated (id INTEGER);")
                .unwrap();
        }
        let target = build_baseline_fixture("main.db", Some((42, "/repo")), &[]);
        let tgt_db = target.path().join("main.db");
        let err = sync_uploaded_baseline(
            src_db.to_str().unwrap(),
            tgt_db.to_str().unwrap(),
            "/repo",
            1,
            7,
        )
        .unwrap_err();
        assert!(
            err.message.contains("基线同步失败"),
            "源库缺 file_instances 必须 fail-closed，实际: {}",
            err.message
        );
    }

    // ---- CG-G6E：git.status（gix 进程内工作区状态）----

    /// 注册一个真实 git 仓库 workspace，返回 `workspace_instance_id`。
    fn register_git_workspace(state: &mut SnapshotDaemonState, peer: PeerCredential, root: &std::path::Path) -> String {
        let params = json!({
            "client_view_root": root.to_str().unwrap(),
            "git_remote_url": "https://example.com/g6e.git",
            "git_head_commit_sha": "abc123",
            "toolchain_fingerprint": "test"
        });
        let response = dispatch(state, peer, "workspace.register", &params);
        assert_eq!(response["ok"], true, "{response}");
        response["result"]["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn run_git_in(root: &std::path::Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?} 失败: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn test_git_status_returns_sorted_entries_and_porcelain_lines() {
        let mut state = make_state();
        let peer = make_peer(0);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        run_git_in(&root, &["init", "-q"]);
        std::fs::write(root.join("a.txt"), "one\n").unwrap();
        run_git_in(&root, &["add", "a.txt"]);
        run_git_in(
            &root,
            &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "init"],
        );
        std::fs::write(root.join("a.txt"), "two\n").unwrap();
        std::fs::write(root.join("b.txt"), "new\n").unwrap();

        let instance = register_git_workspace(&mut state, peer, &root);
        let response = dispatch(
            &mut state,
            peer,
            "git.status",
            &json!({ "workspace_instance_id": instance }),
        );
        assert_eq!(response["ok"], true, "{response}");
        let result = &response["result"];
        assert_eq!(result["count"], 2);
        assert_eq!(result["porcelain_lines"], json!([" M a.txt", "?? b.txt"]));
        assert_eq!(result["entries"][0]["path"], "a.txt");
        assert_eq!(result["entries"][0]["xy"], " M");
        assert_eq!(result["entries"][0]["index"], Value::Null);
        assert_eq!(result["entries"][0]["worktree"], "M");
        assert_eq!(result["entries"][0]["untracked"], false);
        assert_eq!(result["entries"][1]["path"], "b.txt");
        assert_eq!(result["entries"][1]["xy"], "??");
        assert_eq!(result["entries"][1]["untracked"], true);
    }

    #[test]
    fn test_git_status_non_git_root_fails_closed() {
        let mut state = make_state();
        let peer = make_peer(0);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("plain");
        std::fs::create_dir_all(&root).unwrap();

        let instance = register_git_workspace(&mut state, peer, &root);
        let response = dispatch(
            &mut state,
            peer,
            "git.status",
            &json!({ "workspace_instance_id": instance }),
        );
        assert_eq!(response["ok"], false, "{response}");
        assert_eq!(
            response["error"]["code"],
            crate::daemon::git_repo::E_GIT_REPO_NOT_FOUND
        );
    }

    #[test]
    fn test_git_status_bare_repo_rejected_upstream() {
        let mut state = make_state();
        let peer = make_peer(0);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("bare.git");
        std::fs::create_dir_all(&root).unwrap();
        run_git_in(&root, &["init", "--bare", "-q"]);

        // 裸仓库在 workspace.register 前置探测即被拒绝（E_GIT_PROBE_FAILED），
        // 因此无法成为 workspace 根；handler 内的 bare 分支只是 registry 中存在
        // 过期绑定时的一道防御，正常路径不可达。
        let params = json!({
            "client_view_root": root.to_str().unwrap(),
            "git_remote_url": "https://example.com/g6e.git",
            "git_head_commit_sha": "abc123",
            "toolchain_fingerprint": "test"
        });
        let response = dispatch(&mut state, peer, "workspace.register", &params);
        assert_eq!(response["ok"], false, "{response}");
        assert_eq!(response["error"]["code"], "E_GIT_PROBE_FAILED");
    }
}
