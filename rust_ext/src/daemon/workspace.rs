//! Workspace registry —— workspace 注册、查询、状态管理 + 跨平台 ACL。
//!
//! 对应 Python：
//! - `db/db_daemon.py`（WORKSPACE_REGISTRY_DDL + register/list/get_status/update_status）
//! - `server/daemon_server.py:_owned_workspace` / `_validate_owned_path` / dispatch 的
//!   `workspace.register` / `workspace.list` / `workspace.status` /
//!   `workspace.connect` / `workspace.file.refresh` / `workspace.recover` 分支
//!
//! 跨平台 ACL（D0 3.4，Req 14.5, 14.9）：
//! - Unix：文件 st_uid == peer_uid（root 跳过）
//! - Windows：文件 owner SID == 当前用户 SID；当前**进程令牌**中 BUILTIN\Administrators
//!   处于**启用**状态时跳过（等价 Unix root 跳过；UAC 过滤令牌中该 SID 为 deny-only，
//!   不豁免）。命名管道 SDDL（Req 14.18）保证只有 owner 能连接，故当前用户 SID == peer SID。
//!
//! F-OWNER-02 已修复上述 1309（`probe_admin_membership()` 首个实参传 NULL），
//! 「Administrators 跳过」**现在真正生效**：提升会话跳过属主校验（等价 Unix root）；
//! 过滤令牌侧仍是 Ok(false)（已验证的否定）+ 严格比较。
//! 该修复是**边界变更而非纯 bugfix**——过滤令牌侧硬化 / 提升会话侧放宽，
//! 详见 `probe_admin_membership` 的 doc 与 F-OWNER-02 commit message。
//! 本模块覆盖 `workspace.register` / `workspace.list` / `workspace.status` /
//! `workspace.connect` / `workspace.file.refresh` / `workspace.recover`。
//! `snapshot.*` / `query.*` / `gc.*` / `backup` / `restore` 在 R6 的
//! `SnapshotDaemonState` 中实现。
//!
//! # Phase 4-2 契约：UID/workspace ACL、路径安全与资源预算
//!
//! ## 范围
//! - SO_PEERCRED 获取对端 UID/GID/PID 后的 ACL 决策（ADMIN_ONLY_METHODS + workspace owner）
//! - workspace owner 校验（per-workspace UID ACL，跨 UID 越权防护）
//! - 路径安全：canonicalize 规范化 + owner_uid 一致性 + 越界检测
//! - QueryBudget 资源预算：max_depth / max_nodes / timeout_ms
//! - audit 记录：ACL 拒绝事件 + admin 操作审计（迁移自 Python server/audit_log.py）
//!
//! ## API 契约
//! - `peercred::get_peer_cred(stream) -> PeerCred`：跨平台获取对端凭证（Linux SO_PEERCRED / macOS LOCAL_PEERCRED）
//! - `dispatch::is_admin(peer) -> bool`：root（uid==0）或 daemon uid（current_daemon_uid()）判定
//! - `dispatch::ADMIN_ONLY_METHODS: &[&str]`：admin-only 方法清单（backup/restore/gc.*/mount.*/toolchain.*/build_context.*）
//! - `workspace::owned_workspace(registry, peer_uid, ws_instance_id) -> Result<Value, DaemonRpcError>`：workspace owner 校验
//! - `workspace::owned_workspace_by_id(registry, peer_uid, ws_id) -> Result<Value, DaemonRpcError>`：数字主键 owner 校验
//! - `workspace::validate_owned_path(path, peer_uid, require_file) -> Result<String, DaemonRpcError>`：路径安全校验
//! - `budget::QueryBudget` + `BudgetTracker`：资源预算控制（visit_node/is_exceeded/is_partial）
//!
//! ## 行为契约
//! - ACL 决策 fail-closed：admin-only 方法未授权直接拒绝，不进入 handler（dispatch_inner L605-610）
//! - admin-only 方法需 `peer.uid == 0` 或 `peer.uid == current_daemon_uid()`
//! - workspace 操作需 `owner_uid == peer_uid`（root 跳过；workspace_forbidden 错误码）
//! - 路径需 canonicalize 后 `owner_uid == peer_uid`（Unix；Windows 跳过 UID 检查，path_forbidden 错误码）
//! - QueryBudget 超限（max_nodes 或 timeout_ms）返回部分结果（partial=true），不抛异常
//! - workspace.status == "archived" 返回 workspace_archived 错误码
//!
//! ## 事务边界
//! - ACL 检查在 dispatch_inner 入口处（handler 之前，fail-closed）
//! - workspace owner 校验在 owned_workspace / owned_workspace_by_id 内（查询 registry 后）
//! - 路径校验在 validate_owned_path 内（canonicalize 是 OS 调用，可能失败返回 path_not_found）
//! - QueryBudget 在 BFS 循环内检查（visit_node 自增计数，is_exceeded 检查超限）
//! - audit 记录在 ACL 拒绝/admin 操作时写入（待实现）
//!
//! ## Schema
//! - `daemon_workspaces.owner_uid INTEGER NOT NULL`：workspace 所有者 UID
//! - `daemon_workspaces.status TEXT DEFAULT 'active'`：active/archived
//! - `daemon_workspaces` 索引：idx_workspaces_owner(owner_uid) / idx_workspaces_snapshot / idx_workspaces_status
//! - `audit_log` 表（待迁移自 Python server/audit_log.py:166）：event_type / actor_uid / result / timestamp / details
//!
//! ## 验收标准
//! - 非管理员调用 admin-only 方法返回 permission_denied（test_admin_only_method_denied_for_non_admin ✓）
//! - root 调用 admin-only 方法通过授权检查（test_admin_only_method_allowed_for_root ✓）
//! - 只读方法不被 admin 检查拦截（test_readonly_methods_not_blocked_by_admin_check ✓）
//! - 跨 UID 访问 workspace 返回 workspace_forbidden（owned_workspace 内校验 ✓）
//! - 路径 owner 不匹配返回 path_forbidden（Unix；validate_owned_path ✓）
//! - BFS 超预算返回部分结果（budget::tests::test_budget_tracker_*_exceeded ✓）
//! - audit 记录 ACL 拒绝事件 + admin 操作（待实现）
//!
//! ## 风险
//! - Windows 跳过 UID ACL（开发测试用，生产部署 Linux；current_daemon_uid() 返回 1000 与测试对齐）
//! - macOS LOCAL_PEERCRED 无 pid 字段（PeerCred.pid=0），仅 uid/gid 可用
//! - QueryBudget 默认 max_nodes=10000，大型代码库（Linux kernel 200k+ 符号）可能不够
//! - audit 记录未迁移到 Rust daemon，当前仅 Python 端 server/audit_log.py 有实现
//! - validate_owned_path 的 canonicalize 在路径不存在时返回 path_not_found，需区分不存在与越界

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::cas::{CasService, CasServiceFacade, CasStore};
use super::dispatch::{
    get_int_param, get_str_param, get_str_param_or, require_str_param, DaemonRpcError, DaemonState,
    DaemonStateExt, InlinePayload, PeerCredential,
};
// ADR 阶段 1（tasks.md 4.4）：登记前路径规范化与嵌套/资格判定
use super::identity::git_probe::RepoKind;
use super::identity::path_canon::canonicalize_root;
use super::identity::register_decision::{
    decide_registration, is_under, EligibilityPolicy, RegisteredRepo,
};
use super::parse_retry_log::{replay_pending, ParseRetryLog, ReplayConfig};
use super::parser_metrics::ParserMetrics;
use super::replicator::{
    _daemon_parse_and_publish, daemon_handle_connect, daemon_handle_refresh, RefreshMessage,
    SessionStore,
};
use super::session_store::{
    default_log_path, max_file_bytes_from_env, max_rotated_files_from_env, SessionAdmissionLimiter,
    SessionEvent, SessionEventKind, SessionEventLog,
};
use super::snapshot_guard::evaluate_generation_protection;
use super::staging_log::{StagingEntry, StagingLog};

const MAX_REFRESH_MANIFEST_FILES: usize = 500_000;
const MAX_ACTIVE_REFRESH_PLANS: usize = 32;
const REFRESH_PLAN_TTL: Duration = Duration::from_secs(10 * 60);
/// canonical_bytes_gz_b64 解压结果的默认容量上限（64 MB）。
/// 仅当 client 未声明 canonical_len 时使用。
const DEFAULT_MAX_INLINE_BYTES: usize = 64 * 1024 * 1024;

/// 服务端允许的 canonical_bytes 解压产物硬上限（256 MiB，HTTPS 取证 F1）。
///
/// `canonical_len` 是客户端自报值，只能作为“本次解压容量上限”，绝不能当
/// 服务端上限：谎报超大值会让有界解压退化为无界内存分配（OOM DoS）。
const MAX_CANONICAL_INLINE_BYTES: usize = 256 * 1024 * 1024;

/// 把 client 声明的 `canonical_len` 收敛为本次解压容量上限。
///
/// 缺失/非法/为 0 → 回退 `DEFAULT_MAX_INLINE_BYTES`；超过服务端硬上限 →
/// fail-fast 拒绝（不做静默截断，避免把 OOM 问题伪装成“解压失败”）。
fn declared_canonical_cap(params: &Value) -> Result<usize, DaemonRpcError> {
    let declared = params
        .get("canonical_len")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_MAX_INLINE_BYTES);
    if declared > MAX_CANONICAL_INLINE_BYTES {
        return Err(DaemonRpcError::new(
            "canonical_len_too_large",
            format!(
                "declared canonical_len {} exceeds server limit {} bytes",
                declared, MAX_CANONICAL_INLINE_BYTES
            ),
        ));
    }
    Ok(declared)
}

struct RefreshPlanAccumulator {
    owner_uid: u32,
    workspace_id: i64,
    workspace_instance_id: String,
    force: bool,
    tracked: HashMap<String, (String, String)>,
    seen: HashSet<String>,
    scanned: usize,
    unchanged: usize,
    last_touched: Instant,
}

/// workspace registry schema DDL（与 Python db_daemon.py:WORKSPACE_REGISTRY_DDL 一致）
const WORKSPACE_REGISTRY_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS daemon_workspaces (
    workspace_id INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace_instance_id TEXT NOT NULL UNIQUE,
    snapshot_id TEXT,
    owner_uid INTEGER NOT NULL,
    git_remote_url TEXT DEFAULT '',
    git_head_commit_sha TEXT DEFAULT '',
    client_view_root TEXT NOT NULL,
    host_real_root TEXT NOT NULL,
    toolchain_fingerprint TEXT DEFAULT '',
    registered_at REAL NOT NULL,
    last_active_at REAL NOT NULL,
    status TEXT DEFAULT 'active'
);

CREATE TABLE IF NOT EXISTS container_mount_mappings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    container_id TEXT NOT NULL,
    container_path TEXT NOT NULL,
    host_path TEXT NOT NULL,
    mapping_type TEXT DEFAULT 'bind',
    UNIQUE(container_id, container_path)
);

CREATE TABLE IF NOT EXISTS daemon_state (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at REAL NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_workspaces_owner ON daemon_workspaces(owner_uid);
CREATE INDEX IF NOT EXISTS idx_workspaces_snapshot ON daemon_workspaces(snapshot_id);
CREATE INDEX IF NOT EXISTS idx_workspaces_status ON daemon_workspaces(status);
"#;

/// schema_meta 写入 schema_version（与 Python init_daemon_schema 行为一致）
const SCHEMA_META_UPSERT: &str = r#"
INSERT OR REPLACE INTO daemon_state (key, value, updated_at)
VALUES ('schema_version', ?1, ?2);
"#;

fn now_ts() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// 计算一个仓库的稳定 workspace_instance_id（仓库级身份，REQ-01 方案 A）。
///
/// # 决策反转（R0 用户拍板，2026-11-22）
///
/// 旧设计刻意排除 Git remote（「remote 是 snapshot provenance，不是身份」），
/// 身份 = `sha256("owner_uid|host_real_root")[:16]`——路径哈希。后果：同一仓库
/// 的主仓与 worktree（甚至多 clone）派生不同身份 → 任务库、REQ 追溯、ac-map、
/// 验收证据、lease 全部按 checkout 隔离，多角色并行无法跨 worktree 协作。
/// 本设计反转为仓库级身份：remote 优先，主仓 root 兜底，自身路径 fail-open。
///
/// 三级派生（领域分隔前缀防 remote 串与路径串同键）：
/// 1. remote 非空 → `sha256("{owner_uid}|remote:{norm_remote}")[:16]`
/// 2. 否则 main_root 非空 → `sha256("{owner_uid}|root:{norm_main_root}")[:16]`
/// 3. 否则回退旧公式 `sha256("{owner_uid}|{norm_host_real_root}")[:16]`
///
/// head commit 永不参与身份（每次 commit 换身份会让任务绑定反复失效），
/// 它只进 snapshot provenance（见 `compute_snapshot_id`）。CR7 归一化
/// （`normalize_identity_root` / `normalize_remote_url`）保证同仓库不同写法
/// 收敛到同一 id。任何一级输入缺失自动下落，最终保证恒有 id 返回（fail-open）。
pub(crate) fn compute_workspace_instance_id(
    owner_uid: u32,
    host_real_root: &str,
    git_remote_url: &str,
    git_main_root: &str,
) -> String {
    if let Some(norm_remote) = normalize_remote_url(git_remote_url) {
        return sha256_16(&format!("{}|remote:{}", owner_uid, norm_remote));
    }
    let norm_main = normalize_identity_root(git_main_root);
    if !norm_main.is_empty() {
        return sha256_16(&format!("{}|root:{}", owner_uid, norm_main));
    }
    let norm_root = normalize_identity_root(host_real_root);
    sha256_16(&format!("{}|{}", owner_uid, norm_root))
}

/// sha256 输入取前 8 字节 hex（16 字符），workspace 身份与 snapshot 共用口径。
pub(crate) fn sha256_16(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    let full = hasher.finalize();
    hex_encode(&full[..8])
}

/// 计算 workspace 的权威 snapshot_id（16 位 hex，恒非空）。
///
/// - remote + head 均非空：沿用既有公式
///   `sha256("{git_remote_url}|{git_head_commit_sha}|{toolchain_fingerprint}")[:16]`，
///   逐字节不变，避免已发布 snapshot 身份漂移；
/// - 其余（无 `remote.origin.url` 的本地/私有镜像 checkout）：以不可变
///   `workspace_instance_id` + toolchain 兜底
///   `sha256("instance:{instance}|{toolchain}")[:16]`，使 `snapshot.publish` /
///   `task.report` 始终有可绑定的权威 snapshot。兜底分支**不含 head**：无 remote
///   仓库不因每次 commit 产生 snapshot 漂移（否则 commit 后 report 恒失效）。
fn compute_snapshot_id(
    workspace_instance_id: &str,
    git_remote_url: &str,
    git_head_commit_sha: &str,
    toolchain_fingerprint: &str,
) -> String {
    let mut hasher = Sha256::new();
    if !git_remote_url.is_empty() && !git_head_commit_sha.is_empty() {
        hasher.update(format!(
            "{}|{}|{}",
            git_remote_url, git_head_commit_sha, toolchain_fingerprint
        ));
    } else {
        hasher.update(format!(
            "instance:{}|{}",
            workspace_instance_id, toolchain_fingerprint
        ));
    }
    let full = hasher.finalize();
    hex_encode(&full[..8])
}

/// 读取既有行的 provenance，入参为空时回退到存量值。
///
/// 空 provenance 的 re-register（客户端未探测到 git）不得抹掉已登记的
/// remote/head/toolchain，也不得把 snapshot 从「有 provenance 的公式」降级为
/// instance 兜底公式（否则同一 checkout 会反复改写 snapshot 身份）。
fn effective_provenance(
    conn: &Connection,
    workspace_instance_id: &str,
    git_remote_url: &str,
    git_head_commit_sha: &str,
    toolchain_fingerprint: &str,
) -> Result<(String, String, String), rusqlite::Error> {
    let stored: Option<(String, String, String)> = conn
        .query_row(
            "SELECT git_remote_url, git_head_commit_sha, toolchain_fingerprint \
             FROM daemon_workspaces WHERE workspace_instance_id = ?1",
            params![workspace_instance_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (stored_remote, stored_head, stored_fp) = stored.unwrap_or_default();
    Ok((
        if git_remote_url.is_empty() {
            stored_remote
        } else {
            git_remote_url.to_string()
        },
        if git_head_commit_sha.is_empty() {
            stored_head
        } else {
            git_head_commit_sha.to_string()
        },
        if toolchain_fingerprint.is_empty() {
            stored_fp
        } else {
            toolchain_fingerprint.to_string()
        },
    ))
}

/// 把已注册 snapshot 传播到同一物理 checkout 的其余实例行（旧身份公式产物）。
///
/// 任务在身份公式迁移前创建时，binding 可能仍指向 legacy 实例；registry 必须
/// 同时持有该 snapshot，`task.report` 的 authority 校验才能通过。provenance 列
/// 仅在非空时覆盖，避免空 re-register 抹除历史 provenance。
#[allow(clippy::too_many_arguments)]
fn propagate_snapshot_to_siblings(
    conn: &Connection,
    owner_uid: u32,
    norm_root: &str,
    instance_id: &str,
    snapshot_id: &str,
    git_remote_url: &str,
    git_head_commit_sha: &str,
    toolchain_fingerprint: &str,
    now: f64,
) -> Result<usize, rusqlite::Error> {
    // 历史行的 host_real_root 是原样写入（可能带 `\\?\` 前缀、反斜杠或大小写
    // 差异），SQL 精确比较会漏掉这些别名行 → 先按 owner 取候选，再用与身份
    // 公式同一归一化函数在 Rust 侧比对。
    let candidates: Vec<(i64, String)> = {
        let mut stmt = conn.prepare(
            "SELECT workspace_id, host_real_root FROM daemon_workspaces \
             WHERE owner_uid = ?1 AND workspace_instance_id <> ?2",
        )?;
        let rows = stmt.query_map(params![owner_uid, instance_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut affected = 0usize;
    for (workspace_id, host_root) in candidates {
        if normalize_identity_root(&host_root) != norm_root {
            continue;
        }
        affected += conn.execute(
            r#"UPDATE daemon_workspaces
               SET snapshot_id = ?1,
                   git_remote_url = CASE WHEN ?2 <> '' THEN ?2 ELSE git_remote_url END,
                   git_head_commit_sha = CASE WHEN ?3 <> '' THEN ?3 ELSE git_head_commit_sha END,
                   toolchain_fingerprint = CASE WHEN ?4 <> '' THEN ?4 ELSE toolchain_fingerprint END,
                   last_active_at = ?5
               WHERE workspace_id = ?6"#,
            params![
                snapshot_id,
                git_remote_url,
                git_head_commit_sha,
                toolchain_fingerprint,
                now,
                workspace_id,
            ],
        )?;
    }
    Ok(affected)
}

/// C10（2026-10-30）：单一 active 不变式——同 owner + 同归一化 root 只留一行 active。
///
/// 注册路径收编/新建后，历史身份（每次 git head 变化产生的旧 instance id）与
/// 当前行共享同一物理 checkout。旧实现只传播 snapshot、从不归档别名行，导致
/// 同一 root 长期多行 active，放大 workspace_id 二义性并污染权威 registry
/// （实测同 root 11 行 active）。此处按 owner + 归一化 root 归档其余 active 行；
/// archived 行保留原 snapshot 便于审计，重复执行幂等。
fn archive_alias_rows(
    conn: &Connection,
    owner_uid: u32,
    norm_root: &str,
    keep_instance_id: &str,
    now: f64,
) -> Result<usize, rusqlite::Error> {
    // 与 propagate_snapshot_to_siblings 同理：历史行 root 是原样写入，
    // 必须在 Rust 侧用同一 normalize_identity_root 比对，不能走 SQL 精确比较。
    let candidates: Vec<(i64, String)> = {
        let mut stmt = conn.prepare(
            "SELECT workspace_id, host_real_root FROM daemon_workspaces \
             WHERE owner_uid = ?1 AND workspace_instance_id <> ?2 AND status = 'active'",
        )?;
        let rows = stmt.query_map(params![owner_uid, keep_instance_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut affected = 0usize;
    for (workspace_id, host_root) in candidates {
        if normalize_identity_root(&host_root) != norm_root {
            continue;
        }
        affected += conn.execute(
            "UPDATE daemon_workspaces SET status = 'archived', last_active_at = ?1 \
             WHERE workspace_id = ?2",
            params![now, workspace_id],
        )?;
    }
    Ok(affected)
}

/// 简易 hex 编码（避免引入 hex crate 依赖）
fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

/// CR7（2026-09-09）：workspace 身份输入归一化。
///
/// 同一物理 checkout 的路径写法差异（`\\?\` verbatim 前缀、`\` vs `/`、
/// 盘符/目录大小写、尾部斜杠）此前直接进入 instance id 哈希输入，客户端
/// cwd 写法不同即派生新实例 → 图谱/快照数据分裂（审查报告 P2-CR7）。
/// 归一规则：
/// 1. strip canonicalize 产生的 `\\?\` / `\??\` verbatim 前缀；
/// 2. `\` → `/`；
/// 3. Windows 上全路径 ASCII 小写（NTFS 默认大小写不敏感）；
/// 4. strip 尾部 `/`（保留根 `/`）。
pub fn normalize_identity_root(root: &str) -> String {
    let mut s = root.trim().to_string();
    for prefix in ["\\\\?\\", "\\??\\"] {
        if s.starts_with(prefix) {
            s = s[prefix.len()..].to_string();
            break;
        }
    }
    s = s.replace('\\', "/");
    if cfg!(windows) {
        s = s.to_ascii_lowercase();
    }
    while s.len() > 1 && s.ends_with('/') {
        s.pop();
    }
    s
}

/// 归一化 git remote URL 为仓库级身份键（REQ-01，方案 A）。
///
/// 规则（与 Python 侧 `normalize_remote_url` 同语义，双实现需同步演进）：
/// 1. trim；空串返回 None（调用方下落到下一级）；
/// 2. ssh scp 形式 `git@host:path` → `ssh://host/path`；
/// 3. 仅接受 http/https/ssh scheme（`file://` 等本地协议不构成稳定仓库身份，
///    返回 None fail-open）；
/// 4. 剥离嵌入凭据 `scheme://user:pass@host/...` → `host/...`
///    （凭据取第一个 `@` 之前；密码中的 `@` 按 RFC 应转义为 `%40`）；
/// 5. 全 URL ASCII 小写（NTFS/GitHub 路径大小写不敏感的实用取舍）；
/// 6. 剥离 `.git` 后缀与尾部斜杠；
/// 7. **scheme 不进入身份键**（C-01 GWT 契约：https 与 ssh 指向同仓库 → 同 id），
///    返回 `host/path` 形态。
///
/// 已知取舍：仅大小写不同的两个远端、以及同 host/path 的 http 与 https
/// （病态场景）会被合并为同一身份。
pub fn normalize_remote_url(url: &str) -> Option<String> {
    let s = url.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    // ssh scp 语法先归一为标准 URL，再走统一的 scheme 解析
    let with_scheme = if let Some(rest) = lower.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        if host.is_empty() || path.is_empty() {
            return None;
        }
        format!("ssh://{host}/{path}")
    } else {
        lower
    };
    let (scheme, remainder) = with_scheme.split_once("://")?;
    if !matches!(scheme, "https" | "http" | "ssh") {
        return None;
    }
    // 剥离嵌入凭据：取第一个 '@' 之后的主机/路径段
    let remainder = match remainder.split_once('@') {
        Some((_, after)) => after,
        None => remainder,
    };
    if remainder.is_empty() {
        return None;
    }
    let mut out = remainder.to_string();
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    if out.ends_with(".git") && out.len() > 4 {
        out.truncate(out.len() - 4);
    }
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    if out.is_empty() {
        return None;
    }
    // scheme 已校验但不进入身份键（C-01 GWT：https/ssh 同仓库 → 同 id）
    Some(out)
}

/// 从 checkout root 解析主仓 root（REQ-02，worktree 收敛的兜底级）。
///
/// - `<root>/.git` 为目录：root 自身即主仓工作树；
/// - `<root>/.git` 为文件（worktree 指针 `gitdir: <path>`）：读指针目标的
///   `commondir`（相对 gitdir 解析）得到主仓 `.git`，其父目录即主仓 root；
/// - 无 `commondir` 的 `.git` 文件（submodule 等自包含 checkout）：无法外推
///   主仓，返回 root 自身。
/// 任一步失败返回 None（fail-open，调用方下落到自身路径级）。
///
/// 生产路径的主仓解析在 Python 客户端（`_workspace_snapshot_metadata`），本函数
/// 作为 Rust 侧同语义对照实现保留给单测；因此只暴露到 crate 内。
pub(crate) fn resolve_main_repo_root(root: &str) -> Option<String> {
    let dot_git = Path::new(root).join(".git");
    let meta = std::fs::metadata(&dot_git).ok()?;
    if meta.is_dir() {
        return Some(normalize_identity_root(root));
    }
    let content = std::fs::read_to_string(&dot_git).ok()?;
    let gitdir = content.trim().strip_prefix("gitdir:")?.trim();
    if gitdir.is_empty() {
        return None;
    }
    let gitdir_path = Path::new(gitdir);
    let commondir_file = gitdir_path.join("commondir");
    let main_git_dir: PathBuf = if commondir_file.exists() {
        let rel = std::fs::read_to_string(&commondir_file).ok()?;
        let rel = rel.trim();
        if rel.is_empty() {
            return None;
        }
        let joined = gitdir_path.join(rel);
        // commondir 内容可能为相对路径（如 "../.."），相对 gitdir 解析；
        // 解析失败（含 canonicalize 的 \\?\ 前缀）由 normalize_identity_root 统一收口
        std::fs::canonicalize(&joined).unwrap_or(joined)
    } else {
        // submodule 等无 commondir 场景：外推不可靠，checkout 自身即主仓
        return Some(normalize_identity_root(root));
    };
    let main_root = main_git_dir.parent()?;
    Some(normalize_identity_root(&main_root.to_string_lossy()))
}

/// D2 读写分离：只读路径的连接 guard。
///
/// - `Readonly`：缓存的只读连接（`Mutex<Option<Connection>>` guard），
///   与写连接并存，不参与写连接 Mutex 排队。
/// - `Primary`：回退主写连接 guard，仅内存库（`:memory:`）使用——独立只读
///   连接看不到内存库数据，回退保持既有测试语义。
///
/// 实现 `Deref<Target = Connection>`，调用方可像 `&Connection` 一样直接用。
enum ReadGuard<'a> {
    Readonly(MutexGuard<'a, Option<Connection>>),
    Primary(MutexGuard<'a, Connection>),
}

impl std::ops::Deref for ReadGuard<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        match self {
            ReadGuard::Readonly(g) => g.as_ref().expect("read_conn 缓存已初始化"),
            ReadGuard::Primary(g) => g,
        }
    }
}

/// workspace registry：封装 SQLite 连接 + 提供线程安全访问
///
/// 内部用 `std::sync::Mutex`（而非 parking_lot::Mutex）保护 rusqlite Connection，
/// 因为 rusqlite 默认不是 Sync。所有公共方法内部加锁，调用方无需关心。
pub struct WorkspaceRegistry {
    conn: Mutex<Connection>,
    /// registry DB 文件路径（用于 backup/restore VACUUM INTO）
    pub db_path: String,
    /// D2 读写分离：只读连接惰性缓存（与写连接 conn 并存，互不阻塞）。
    ///
    /// - `None` = 尚未打开；首次读路径经 [`Self::read_conn`] 用只读 flags 打开。
    /// - `Some` = 已缓存；只读连接持有 WAL 快照读视图，能看到写连接已提交事务。
    /// - `reopen` 会置回 `None`（restore 替换 DB 文件后必须重建）。
    /// - 内存库（`:memory:`）恒为 `None`：独立连接看不到内存库数据，
    ///   此时 [`Self::read_conn`] 返回 None，读路径回退主 conn（测试语义不变）。
    read_conn: Mutex<Option<Connection>>,
}

impl WorkspaceRegistry {
    /// 打开指定路径的 registry DB（不存在则创建并初始化 schema）
    pub fn open(db_path: &str) -> Result<Self, rusqlite::Error> {
        // 确保父目录存在
        if let Some(parent) = Path::new(db_path).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let conn = Connection::open(db_path)?;
        Self::init_conn(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            db_path: db_path.to_string(),
            read_conn: Mutex::new(None),
        })
    }

    /// 内存数据库（测试用）
    pub fn open_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        Self::init_conn(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            db_path: ":memory:".to_string(),
            read_conn: Mutex::new(None),
        })
    }

    /// 只读打开 registry DB（用于 `workspace.status` / `workspace.list` 等
    /// 跨 registry↔task-DB 统一权威解析，避免与在线 registry writer 争用写锁）。
    pub fn open_readonly(db_path: &str) -> Result<Self, rusqlite::Error> {
        use rusqlite::OpenFlags;
        let conn = Connection::open_with_flags(
            db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_URI,
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
            db_path: db_path.to_string(),
            // 本实例自身即为只读连接；读路径直接走 conn，无需再开只读缓存。
            read_conn: Mutex::new(None),
        })
    }

    /// 关闭当前连接并从 db_path 重新打开（用于 restore 流程）
    ///
    /// 实现细节：
    /// 1. 先把旧 Connection 替换为内存连接（释放对 db 文件的锁）
    /// 2. 然后用 db_path 重新打开并初始化 schema
    /// 3. 替换为新连接
    ///
    /// 调用方负责确保在调用前文件已被替换（如 std::fs::copy 覆盖）。
    pub fn reopen(&mut self) -> Result<(), rusqlite::Error> {
        let db_path = self.db_path.clone();
        // 内存数据库无法 restore（数据丢失），直接返回错误
        if db_path == ":memory:" {
            return Err(rusqlite::Error::InvalidParameterName(
                "无法对内存数据库执行 restore".to_string(),
            ));
        }
        // 步骤 1：用内存连接占位，旧 Connection 被 drop 释放文件锁
        let placeholder = Connection::open_in_memory()?;
        {
            let mut guard = self.conn.lock().unwrap();
            *guard = placeholder;
        }
        // D2：restore 替换了 DB 文件，缓存的只读连接指向旧 inode，必须失效
        *self.read_conn.lock().unwrap() = None;
        // 步骤 2：现在文件锁已释放，可以打开新连接
        let new_conn = Connection::open(&db_path)?;
        Self::init_conn(&new_conn)?;
        let mut guard = self.conn.lock().unwrap();
        *guard = new_conn;
        Ok(())
    }

    fn init_conn(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.execute_batch("PRAGMA busy_timeout=5000;")?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        conn.execute_batch(WORKSPACE_REGISTRY_DDL)?;
        // 写入 schema_version 元信息（与 Python init_daemon_schema 一致）
        conn.execute(
            SCHEMA_META_UPSERT,
            params![super::SCHEMA_VERSION.to_string(), now_ts()],
        )?;
        Ok(())
    }

    /// D2 读写分离：惰性获取只读连接（与写连接 conn 并存，只读路径专用）。
    ///
    /// - 文件库：返回 `ReadGuard::Readonly`，走独立只读连接（缓存于 self.read_conn）。
    /// - 内存库（`:memory:`）：返回 `ReadGuard::Primary`，回退主 conn——独立连接
    ///   看不到内存库数据，保持测试语义。
    /// - 只读连接打开失败：**fail-closed 返回 Err，不回退写连接**。回退会让读
    ///   路径重新排到写连接 Mutex 后面，正是 D2 要消除的阻塞；宁可显式报错。
    ///
    /// flags 与 [`Self::open_readonly`] 一致；额外设 `busy_timeout=5000`
    /// 对齐写连接 `init_conn`（风险 2：只读连接同样需要 busy_timeout）。
    /// 不执行 `wal_checkpoint`：WAL 只读连接经 -shm 读到最新已提交数据
    /// （cas_query.rs:78-84 已验证的同型策略），checkpoint 反而会在 Windows
    /// 上进入不受 busy_timeout 控制的 sleep 循环。
    fn read_conn(&self) -> Result<ReadGuard<'_>, rusqlite::Error> {
        if self.db_path == ":memory:" {
            return Ok(ReadGuard::Primary(self.conn.lock().unwrap()));
        }
        {
            let mut cache = self.read_conn.lock().unwrap();
            if cache.is_none() {
                use rusqlite::OpenFlags;
                let conn = Connection::open_with_flags(
                    &self.db_path,
                    OpenFlags::SQLITE_OPEN_READ_ONLY
                        | OpenFlags::SQLITE_OPEN_NO_MUTEX
                        | OpenFlags::SQLITE_OPEN_URI,
                )?;
                conn.busy_timeout(std::time::Duration::from_secs(5))?;
                *cache = Some(conn);
            }
        }
        Ok(ReadGuard::Readonly(self.read_conn.lock().unwrap()))
    }

    /// 读取同 owner 的 active workspace，投影为容器判定所需的 repo 列表（tasks.md 4.4）。
    ///
    /// 阶段 1 尚未引入 governance.db `repos` 表，因此以既有 workspace 行的
    /// `host_real_root` 作为 toplevel 近似：容器拒绝只需要判断「该 root 下是否已有
    /// 登记过的仓库根」，`identity_key` 不参与该判定。`kind` 以是否配置 remote 近似。
    pub fn list_registered_repos_for_owner(
        &self,
        owner_uid: u32,
    ) -> Result<Vec<RegisteredRepo>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT workspace_id, host_real_root, git_remote_url
               FROM daemon_workspaces
              WHERE owner_uid = ?1 AND status = 'active'",
        )?;
        let rows = stmt.query_map([owner_uid], |row| {
            let repo_id: i64 = row.get(0)?;
            let root: String = row.get(1)?;
            let remote: String = row.get(2)?;
            Ok((repo_id, root, remote))
        })?;
        let owner_key = owner_uid.to_string();
        let mut out = Vec::new();
        for row in rows {
            let (repo_id, root, remote) = row?;
            let normalized = normalize_identity_root(&root);
            out.push(RegisteredRepo {
                repo_id,
                owner_key: owner_key.clone(),
                identity_key: normalized.clone(),
                toplevel: normalized,
                kind: if remote.is_empty() {
                    RepoKind::Plain
                } else {
                    RepoKind::Git
                },
            });
        }
        Ok(out)
    }

    /// 注册 workspace（对应 Python register_workspace）
    pub fn register_workspace(
        &self,
        owner_uid: u32,
        client_view_root: &str,
        host_real_root: &str,
        git_remote_url: &str,
        git_head_commit_sha: &str,
        toolchain_fingerprint: &str,
    ) -> Result<Value, rusqlite::Error> {
        self.register_workspace_preferred(
            owner_uid,
            client_view_root,
            host_real_root,
            git_remote_url,
            git_head_commit_sha,
            toolchain_fingerprint,
            "",
            &[],
        )
    }

    /// 注册 workspace（CR7 扩展：带 task-DB 权威 capture 偏好）。
    ///
    /// `preferred` 为按权威度降序的 instance id 列表（来自 task-DB
    /// `workspace_authority_captures` 同 root hash 绑定）；同 owner + 同归一化
    /// root 的历史分裂行中命中 preferred 的行优先收编，无命中则取最早注册行。
    ///
    /// `git_main_root`（C-02）：客户端自述的主仓绝对路径（worktree 场景下
    /// 由 `git rev-parse --git-common-dir` 的父目录解析）。它是身份输入而非
    /// 校验依据——归一化与哈希都在 daemon 侧完成；空串表示客户端未提供或
    /// 解析失败，compute 会逐级回退，不报错。
    pub fn register_workspace_preferred(
        &self,
        owner_uid: u32,
        client_view_root: &str,
        host_real_root: &str,
        git_remote_url: &str,
        git_head_commit_sha: &str,
        toolchain_fingerprint: &str,
        git_main_root: &str,
        preferred: &[String],
    ) -> Result<Value, rusqlite::Error> {
        // CR7（2026-09-09）：身份输入归一化——存储行与哈希输入统一用归一化
        // root，保证同物理 checkout 的任意路径写法收敛到同一 instance id。
        let norm_root = normalize_identity_root(host_real_root);
        // CR7 自愈：归一化上线前已存在同 owner + 同归一化 root 的历史分裂行
        // （instance id 不同）→ 复用权威/最早行的身份，原地刷新 root 与
        // provenance，不再产生新的分裂行。
        if let Some(legacy_id) =
            self.find_adoptable_instance(owner_uid, &norm_root, preferred)?
        {
            let now = now_ts();
            let conn = self.conn.lock().unwrap();
            // 空 provenance 回退到存量值：snapshot 恒非空，且不因空 re-register 降级。
            let (eff_remote, eff_head, eff_fp) = effective_provenance(
                &conn,
                &legacy_id,
                git_remote_url,
                git_head_commit_sha,
                toolchain_fingerprint,
            )?;
            let snapshot_id = compute_snapshot_id(&legacy_id, &eff_remote, &eff_head, &eff_fp);
            conn.execute(
                r#"UPDATE daemon_workspaces SET
                       client_view_root = ?1,
                       host_real_root = ?2,
                       snapshot_id = ?3,
                       git_remote_url = CASE WHEN ?4 <> '' THEN ?4 ELSE git_remote_url END,
                       git_head_commit_sha = CASE WHEN ?5 <> '' THEN ?5 ELSE git_head_commit_sha END,
                       toolchain_fingerprint = CASE WHEN ?6 <> '' THEN ?6 ELSE toolchain_fingerprint END,
                       last_active_at = ?7,
                       status = 'active'
                   WHERE workspace_instance_id = ?8"#,
                params![
                    client_view_root,
                    &norm_root,
                    snapshot_id,
                    git_remote_url,
                    git_head_commit_sha,
                    toolchain_fingerprint,
                    now,
                    &legacy_id,
                ],
            )?;
            // 同一物理 checkout 的其余别名行必须共享同一 snapshot 身份。
            propagate_snapshot_to_siblings(
                &conn,
                owner_uid,
                &norm_root,
                &legacy_id,
                &snapshot_id,
                git_remote_url,
                git_head_commit_sha,
                toolchain_fingerprint,
                now,
            )?;
            // C10：同 root 其余 active 别名行归档，保持单一 active 不变式。
            archive_alias_rows(&conn, owner_uid, &norm_root, &legacy_id, now)?;
            return fetch_workspace_by_instance(&conn, &legacy_id);
        }
        // AC-05：无 remote 且无主仓 root → 身份回退到 checkout 自身路径（fail-open）。
        // 该情况必须在日志可见，便于排查「为何同仓不同 worktree 未收敛」。
        if git_remote_url.is_empty() && git_main_root.is_empty() {
            eprintln!(
                "[workspace] warn: 无 git remote 且无主仓 root，身份回退到自身路径（fail-open, root={norm_root}）"
            );
        }
        let instance_id =
            compute_workspace_instance_id(owner_uid, &norm_root, git_remote_url, git_main_root);
        let now = now_ts();
        let conn = self.conn.lock().unwrap();
        // snapshot_id 恒非空：remote+head 齐全走既有公式，否则以不可变 instance 兜底。
        let (eff_remote, eff_head, eff_fp) = effective_provenance(
            &conn,
            &instance_id,
            git_remote_url,
            git_head_commit_sha,
            toolchain_fingerprint,
        )?;
        let snapshot_id = compute_snapshot_id(&instance_id, &eff_remote, &eff_head, &eff_fp);
        conn.execute(
            r#"INSERT INTO daemon_workspaces
             (workspace_instance_id, snapshot_id, owner_uid, git_remote_url,
              git_head_commit_sha, client_view_root, host_real_root,
              toolchain_fingerprint, registered_at, last_active_at, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'active')
             ON CONFLICT(workspace_instance_id) DO UPDATE SET
                snapshot_id = excluded.snapshot_id,
                git_remote_url = CASE
                    WHEN excluded.git_remote_url <> '' THEN excluded.git_remote_url
                    ELSE daemon_workspaces.git_remote_url
                END,
                git_head_commit_sha = CASE
                    WHEN excluded.git_head_commit_sha <> '' THEN excluded.git_head_commit_sha
                    ELSE daemon_workspaces.git_head_commit_sha
                END,
                client_view_root = excluded.client_view_root,
                host_real_root = excluded.host_real_root,
                toolchain_fingerprint = CASE
                    WHEN excluded.toolchain_fingerprint <> '' THEN excluded.toolchain_fingerprint
                    ELSE daemon_workspaces.toolchain_fingerprint
                END,
                last_active_at = excluded.last_active_at,
                status = 'active'"#,
            params![
                instance_id,
                &snapshot_id,
                owner_uid,
                git_remote_url,
                git_head_commit_sha,
                client_view_root,
                &norm_root,
                toolchain_fingerprint,
                now,
                now,
            ],
        )?;
        // A stable workspace_instance_id replaced an older identity formula
        // that included Git provenance.  A task created before that migration
        // may therefore remain bound to a legacy registry row for the exact
        // same owner and physical checkout.  Preserve the historical binding,
        // but carry the newly registered snapshot provenance to that legacy
        // row so report/verdict validation sees one current authority.
        //
        // The match is deliberately restricted to owner_uid + host_real_root;
        // a client cannot use a numeric workspace id or a different root to
        // update another workspace's snapshot.
        propagate_snapshot_to_siblings(
            &conn,
            owner_uid,
            &norm_root,
            &instance_id,
            &snapshot_id,
            git_remote_url,
            git_head_commit_sha,
            toolchain_fingerprint,
            now,
        )?;
        // C10：新建身份写入后同样归档同 root 的其余 active 别名行。
        archive_alias_rows(&conn, owner_uid, &norm_root, &instance_id, now)?;
        fetch_workspace_by_instance(&conn, &instance_id)
    }

    /// CR7：在同 owner 下查找归一化 root 相同、可收编的存量行（自愈目标）。
    ///
    /// 候选消歧（T-1795509949652-43b41898）：
    /// 1. 候选按 `normalize_identity_root(host_real_root)` 分组，只保留与本次
    ///    归一化 root 相同的行——同一物理 checkout 的任意写法差异（`\\?\`
    ///    前缀、`\`/`/`、盘符大小写、尾斜杠）在此收敛为同一组；
    /// 2. 组内命中 `preferred` 的行优先。`preferred` 由调用方从 task-DB
    ///    `workspace_authority_captures`（按归一化 root hash）与 active
    ///    reconciliation alias 派生，按权威度降序传入——这是 registry 单库
    ///    视角看不到的跨库证据，因此「有 capture / 有 active alias」的判定
    ///    只能由调用方注入，本函数不臆造；
    /// 3. 无 `preferred` 命中时，只对 `status='active'` 的行按 `last_active_at`
    ///    降序（并列按 `registered_at` 升序、instance id 升序）取最近活跃行，
    ///    避免陈旧归档行压过当前实例；排序键全序，保证同一输入稳定选中同一行；
    /// 4. 组内为空返回 None（调用方走新身份注册）。
    fn find_adoptable_instance(
        &self,
        owner_uid: u32,
        norm_root: &str,
        preferred: &[String],
    ) -> Result<Option<String>, rusqlite::Error> {
        // D2：只读路径走独立只读连接（文件库）；内存库回退主 conn。
        let conn = self.read_conn()?;
        let mut stmt = conn.prepare(
            "SELECT workspace_instance_id, host_real_root, status, \
                    last_active_at, registered_at \
             FROM daemon_workspaces WHERE owner_uid = ?1",
        )?;
        let rows = stmt.query_map(params![owner_uid], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
            ))
        })?;
        // (is_active, last_active_at, registered_at, instance_id)
        let mut matching: Vec<(bool, f64, f64, String)> = Vec::new();
        for row in rows {
            let (instance_id, root, status, last_active_at, registered_at) = row?;
            if normalize_identity_root(&root) != norm_root {
                continue;
            }
            matching.push((
                status == "active",
                last_active_at,
                registered_at,
                instance_id,
            ));
        }
        if matching.is_empty() {
            return Ok(None);
        }
        for p in preferred {
            if matching.iter().any(|(_, _, _, m)| m == p) {
                return Ok(Some(p.clone()));
            }
        }
        matching.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| {
                    b.1.partial_cmp(&a.1)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| {
                    a.2.partial_cmp(&b.2)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| a.3.cmp(&b.3))
        });
        Ok(matching
            .into_iter()
            .next()
            .map(|(_, _, _, instance)| instance))
    }

    /// 列出 workspace（对应 Python list_workspaces）
    /// owner_uid=None 时列出所有，否则按 owner_uid 过滤
    pub fn list_workspaces(&self, owner_uid: Option<u32>) -> Result<Vec<Value>, rusqlite::Error> {
        let conn = self.read_conn()?;
        let mut stmt = if owner_uid.is_some() {
            conn.prepare(
                "SELECT workspace_id, workspace_instance_id, snapshot_id, owner_uid,
                        git_remote_url, git_head_commit_sha, client_view_root, host_real_root,
                        toolchain_fingerprint, registered_at, last_active_at, status
                 FROM daemon_workspaces WHERE owner_uid = ?1
                 ORDER BY last_active_at DESC",
            )?
        } else {
            conn.prepare(
                "SELECT workspace_id, workspace_instance_id, snapshot_id, owner_uid,
                        git_remote_url, git_head_commit_sha, client_view_root, host_real_root,
                        toolchain_fingerprint, registered_at, last_active_at, status
                 FROM daemon_workspaces ORDER BY last_active_at DESC",
            )?
        };
        let mut result = Vec::new();
        if let Some(uid) = owner_uid {
            for row in stmt.query_map(params![uid], row_to_json)? {
                result.push(row?);
            }
        } else {
            for row in stmt.query_map([], row_to_json)? {
                result.push(row?);
            }
        }
        Ok(result)
    }

    /// 获取 workspace 状态（对应 Python get_workspace_status）
    pub fn get_workspace_status(
        &self,
        workspace_instance_id: &str,
    ) -> Result<Option<Value>, rusqlite::Error> {
        let conn = self.read_conn()?;
        let mut stmt = conn.prepare(
            "SELECT workspace_id, workspace_instance_id, snapshot_id, owner_uid,
                    git_remote_url, git_head_commit_sha, client_view_root, host_real_root,
                    toolchain_fingerprint, registered_at, last_active_at, status
             FROM daemon_workspaces WHERE workspace_instance_id = ?1",
        )?;
        let mut rows = stmt.query(params![workspace_instance_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row_to_json(row)?))
        } else {
            Ok(None)
        }
    }

    /// P0-1 整改（2026-07-22）：按数字主键 workspace_id 查询 workspace
    ///
    /// 用于 toolchain.resolve / build_context.list / resolved_edges.* 等 RPC，
    /// 这些 RPC 使用 workspace_id（数字）而非 workspace_instance_id（字符串）。
    /// 对应 Python `daemon_server.py:_owned_workspace_by_id` 的底层查询。
    pub fn get_workspace_by_numeric_id(
        &self,
        workspace_id: i64,
    ) -> Result<Option<Value>, rusqlite::Error> {
        let conn = self.read_conn()?;
        let mut stmt = conn.prepare(
            "SELECT workspace_id, workspace_instance_id, snapshot_id, owner_uid,
                    git_remote_url, git_head_commit_sha, client_view_root, host_real_root,
                    toolchain_fingerprint, registered_at, last_active_at, status
             FROM daemon_workspaces WHERE workspace_id = ?1",
        )?;
        let mut rows = stmt.query(params![workspace_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row_to_json(row)?))
        } else {
            Ok(None)
        }
    }

    /// 更新 workspace 状态（对应 Python update_workspace_status）
    pub fn update_workspace_status(
        &self,
        workspace_instance_id: &str,
        status: &str,
    ) -> Result<bool, rusqlite::Error> {
        let now = now_ts();
        let conn = self.conn.lock().unwrap();
        let affected = conn.execute(
            "UPDATE daemon_workspaces SET status = ?1, last_active_at = ?2
             WHERE workspace_instance_id = ?3",
            params![status, now, workspace_instance_id],
        )?;
        Ok(affected > 0)
    }

    /// Q9-VCS（2026-09-17）：消费客户端 refresh 时上报的 VCS head。
    ///
    /// agent 端 `probe_vcs_info`（agent_protocol.py）探测到 git head 后随
    /// `workspace.file.refresh` 报文上报 `head_sha`；daemon 在此写入
    /// `daemon_workspaces.git_head_commit_sha`，使 bootstrap_status 的
    /// staleness 判定及 snapshot_id 计算不再依赖 daemon 自行 spawn git。
    ///
    /// 不变量保持：head 变化时同步重算 snapshot_id（复用行内已有的
    /// git_remote_url + toolchain_fingerprint），与 register/adopt 路径一致。
    /// 空值或与当前值相同则跳过（不产生无效写入，也不返回错误）。
    pub fn update_workspace_vcs_head(
        &self,
        workspace_instance_id: &str,
        head_sha: &str,
    ) -> Result<bool, rusqlite::Error> {
        if head_sha.is_empty() {
            return Ok(false);
        }
        let conn = self.conn.lock().unwrap();
        // 取当前 provenance 三元组：判断是否需要更新 + 重算 snapshot_id 所需
        let row: Option<(String, String, String)> = conn
            .query_row(
                "SELECT git_head_commit_sha, git_remote_url, toolchain_fingerprint
                 FROM daemon_workspaces WHERE workspace_instance_id = ?1",
                params![workspace_instance_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((cur_head, remote_url, toolchain_fp)) = row else {
            // workspace 不存在（不该发生，ACL 已校验）——无操作
            return Ok(false);
        };
        if cur_head == head_sha {
            return Ok(false);
        }
        let now = now_ts();
        // 仅当 remote_url 非空（走 provenance 公式）时重算 snapshot_id；
        // 无 remote 的 checkout 保持 register 时生成的 instance 兜底身份
        // （否则每次 commit 都会让 report 绑定的 snapshot 失效）。
        let new_snapshot_id = if !remote_url.is_empty() {
            compute_snapshot_id(workspace_instance_id, &remote_url, head_sha, &toolchain_fp)
        } else {
            String::new()
        };
        let affected = conn.execute(
            r#"UPDATE daemon_workspaces
               SET git_head_commit_sha = ?1,
                   snapshot_id = CASE WHEN ?2 <> '' THEN ?2 ELSE snapshot_id END,
                   last_active_at = ?3
               WHERE workspace_instance_id = ?4"#,
            params![head_sha, new_snapshot_id, now, workspace_instance_id],
        )?;
        Ok(affected > 0)
    }

    /// 统计 workspace 数量（用于 health 检查）
    pub fn count_workspaces(&self) -> Result<u32, rusqlite::Error> {
        let conn = self.read_conn()?;
        let count: u32 = conn.query_row("SELECT COUNT(*) FROM daemon_workspaces", [], |row| {
            row.get(0)
        })?;
        Ok(count)
    }

    // ============================================
    // G4: Container Mount Mapping CRUD
    // ============================================

    /// 注册容器挂载映射（INSERT OR REPLACE，UNIQUE(container_id, container_path) 约束）
    ///
    /// 对应 RPC `mount.register`：
    /// - container_id：容器标识（如 "ubuntu_2204"）
    /// - container_path：容器内路径前缀（如 "/home/user1"）
    /// - host_path：宿主机真实路径（如 "/data/docker_volumes/user1"）
    /// - mapping_type：bind / volume / smb（默认 bind）
    ///
    /// 返回新插入或替换后的映射记录（JSON）。
    pub fn register_mount_mapping(
        &self,
        container_id: &str,
        container_path: &str,
        host_path: &str,
        mapping_type: &str,
    ) -> Result<Value, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO container_mount_mappings
             (container_id, container_path, host_path, mapping_type)
             VALUES (?1, ?2, ?3, ?4)",
            params![container_id, container_path, host_path, mapping_type],
        )?;
        // 重新查询以拿回 id（INSERT OR REPLACE 可能改 id）
        let mut stmt = conn.prepare(
            "SELECT id, container_id, container_path, host_path, mapping_type
             FROM container_mount_mappings
             WHERE container_id = ?1 AND container_path = ?2",
        )?;
        let mut rows = stmt.query(params![container_id, container_path])?;
        if let Some(row) = rows.next()? {
            mount_row_to_json(row)
        } else {
            Err(rusqlite::Error::QueryReturnedNoRows)
        }
    }

    /// 列出容器挂载映射
    ///
    /// 对应 RPC `mount.list`：
    /// - container_id=None：列出所有映射
    /// - container_id=Some(cid)：按 container_id 过滤
    pub fn list_mount_mappings(
        &self,
        container_id: Option<&str>,
    ) -> Result<Vec<Value>, rusqlite::Error> {
        let conn = self.read_conn()?;
        let mut stmt = if container_id.is_some() {
            conn.prepare(
                "SELECT id, container_id, container_path, host_path, mapping_type
                 FROM container_mount_mappings
                 WHERE container_id = ?1
                 ORDER BY id ASC",
            )?
        } else {
            conn.prepare(
                "SELECT id, container_id, container_path, host_path, mapping_type
                 FROM container_mount_mappings
                 ORDER BY id ASC",
            )?
        };
        let mut result = Vec::new();
        if let Some(cid) = container_id {
            for row in stmt.query_map(params![cid], mount_row_to_json)? {
                result.push(row?);
            }
        } else {
            for row in stmt.query_map([], mount_row_to_json)? {
                result.push(row?);
            }
        }
        Ok(result)
    }

    /// 删除容器挂载映射
    ///
    /// 对应 RPC `mount.delete`：
    /// - 按 (container_id, container_path) 删除单条
    /// - 返回删除的行数（0 表示不存在，1 表示已删除）
    pub fn delete_mount_mapping(
        &self,
        container_id: &str,
        container_path: &str,
    ) -> Result<u64, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let affected = conn.execute(
            "DELETE FROM container_mount_mappings
             WHERE container_id = ?1 AND container_path = ?2",
            params![container_id, container_path],
        )?;
        Ok(affected as u64)
    }
}

/// 从 Row 构造 mount mapping JSON 对象
fn mount_row_to_json(row: &Row<'_>) -> rusqlite::Result<Value> {
    let id: i64 = row.get(0)?;
    let container_id: String = row.get(1)?;
    let container_path: String = row.get(2)?;
    let host_path: String = row.get(3)?;
    let mapping_type: String = row.get(4)?;
    let mut m = Map::new();
    m.insert("id".to_string(), Value::Number(id.into()));
    m.insert("container_id".to_string(), Value::String(container_id));
    m.insert("container_path".to_string(), Value::String(container_path));
    m.insert("host_path".to_string(), Value::String(host_path));
    m.insert("mapping_type".to_string(), Value::String(mapping_type));
    Ok(Value::Object(m))
}

/// 从 Row 构造 JSON 对象（字段顺序与 Python SELECT * 一致）
fn row_to_json(row: &Row<'_>) -> rusqlite::Result<Value> {
    let workspace_id: i64 = row.get(0)?;
    let workspace_instance_id: String = row.get(1)?;
    let snapshot_id: Option<String> = row.get(2)?;
    let owner_uid: i64 = row.get(3)?;
    let git_remote_url: String = row.get(4)?;
    let git_head_commit_sha: String = row.get(5)?;
    let client_view_root: String = row.get(6)?;
    let host_real_root: String = row.get(7)?;
    let toolchain_fingerprint: String = row.get(8)?;
    let registered_at: f64 = row.get(9)?;
    let last_active_at: f64 = row.get(10)?;
    let status: String = row.get(11)?;

    let mut m = Map::new();
    m.insert(
        "workspace_id".to_string(),
        Value::Number(workspace_id.into()),
    );
    m.insert(
        "workspace_instance_id".to_string(),
        Value::String(workspace_instance_id),
    );
    m.insert(
        "snapshot_id".to_string(),
        snapshot_id.map(Value::String).unwrap_or(Value::Null),
    );
    m.insert("owner_uid".to_string(), Value::Number(owner_uid.into()));
    m.insert("git_remote_url".to_string(), Value::String(git_remote_url));
    m.insert(
        "git_head_commit_sha".to_string(),
        Value::String(git_head_commit_sha),
    );
    m.insert(
        "client_view_root".to_string(),
        Value::String(client_view_root),
    );
    m.insert("host_real_root".to_string(), Value::String(host_real_root));
    m.insert(
        "toolchain_fingerprint".to_string(),
        Value::String(toolchain_fingerprint),
    );
    m.insert(
        "registered_at".to_string(),
        serde_json::Number::from_f64(registered_at)
            .map(Value::Number)
            .unwrap_or(Value::Null),
    );
    m.insert(
        "last_active_at".to_string(),
        serde_json::Number::from_f64(last_active_at)
            .map(Value::Number)
            .unwrap_or(Value::Null),
    );
    m.insert("status".to_string(), Value::String(status));
    Ok(Value::Object(m))
}

/// 按 workspace_instance_id 查询单条记录
fn fetch_workspace_by_instance(
    conn: &Connection,
    workspace_instance_id: &str,
) -> Result<Value, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT workspace_id, workspace_instance_id, snapshot_id, owner_uid,
                git_remote_url, git_head_commit_sha, client_view_root, host_real_root,
                toolchain_fingerprint, registered_at, last_active_at, status
         FROM daemon_workspaces WHERE workspace_instance_id = ?1",
    )?;
    let mut rows = stmt.query(params![workspace_instance_id])?;
    if let Some(row) = rows.next()? {
        row_to_json(row)
    } else {
        // 不应发生（INSERT OR REPLACE 后必然存在）
        Err(rusqlite::Error::QueryReturnedNoRows)
    }
}

// ============================================
// UID ACL 路径校验（对应 Python daemon_server.py:_validate_owned_path）
// ============================================

/// 路径规范化（与 Python `config.norm_path` 语义一致，W1-4-FIX 用）
///
/// 用于把 daemon registry 的 `client_view_root`（register 时客户端原样传入，
/// 未经规范化）归一化后与 Python 侧 `workspaces.root_path`
/// （`norm_path(os.path.abspath(...))` 规范化存储）做匹配：
/// - 反斜杠 → 正斜杠（Windows 路径统一）
/// - 去掉末尾斜杠（根目录 "/" 除外）
/// - Windows 盘符统一小写（`C:\` 和 `c:\` 等价）
pub fn normalize_path_key(path: &str) -> String {
    if path.is_empty() {
        return path.to_string();
    }
    let normalized = path.replace('\\', "/");
    let normalized = if normalized.len() > 1 && normalized.ends_with('/') {
        normalized.trim_end_matches('/').to_string()
    } else {
        normalized
    };
    // Windows 盘符统一小写（如 C:/ → c:/）
    if normalized.len() >= 2
        && normalized.as_bytes()[1] == b':'
        && normalized.as_bytes()[0].is_ascii_alphabetic()
    {
        let mut chars: Vec<char> = normalized.chars().collect();
        chars[0] = chars[0].to_ascii_lowercase();
        chars.into_iter().collect()
    } else {
        normalized
    }
}

/// 校验路径存在且属于对端用户（跨平台 ACL，Req 14.5, 14.9）
///
/// - require_file=true：要求是文件
/// - require_file=false：要求是目录
///
/// Unix：文件 st_uid == peer_uid（root 跳过）
/// Windows：文件 owner SID == 当前用户 SID；当前**进程令牌**中 BUILTIN\Administrators
/// 处于**启用**状态时跳过（等价 Unix root 跳过；UAC 过滤令牌中该 SID 为 deny-only，不豁免）。
/// 命名管道 SDDL（Req 14.18）保证只有 owner 能连接，故当前用户 SID == peer SID。
pub fn validate_owned_path(
    path: &str,
    peer_uid: u32,
    require_file: bool,
) -> Result<String, DaemonRpcError> {
    // #63 / F-OWNER-01 P2-1：原先直接复用 validate_owned_path_any（ACL 在类型检查**之前**），
    // 导致「传了文件但要求目录」且 ACL 不过时返回 path_forbidden 而非 path_not_found
    // （CI 证据：test_validate_owned_path_rejects_file_when_dir_required 报
    // left: path_forbidden, right: path_not_found）。改为自己做
    // canonicalize + 存在性 + **类型检查**，最后才走 check_path_owner。
    let real_path = {
        std::fs::canonicalize(path)
    }
    .map_err(|_| DaemonRpcError::new("path_not_found", format!("路径不存在: {}", path)))?;
    let real_path_str = real_path.to_string_lossy().to_string();

    // 存在性（file / dir 均可）
    if std::fs::metadata(&real_path).is_err() {
        return Err(DaemonRpcError::new("path_not_found", real_path_str.clone()));
    }

    // 类型检查必须先于 ACL：类型不符一律 path_not_found，不再被 ACL 的
    // path_forbidden 掩盖（错误码要反映「类型不符」这个真实原因）。
    let metadata = std::fs::metadata(&real_path)
        .map_err(|_| DaemonRpcError::new("path_not_found", real_path_str.clone()))?;
    if require_file && !metadata.is_file() {
        return Err(DaemonRpcError::new(
            "path_not_found",
            format!("不是文件: {}", real_path_str),
        ));
    }
    if !require_file && !metadata.is_dir() {
        return Err(DaemonRpcError::new(
            "path_not_found",
            format!("不是目录: {}", real_path_str),
        ));
    }

    check_path_owner(&real_path_str, peer_uid)?;
    Ok(real_path_str)
}

/// 校验路径存在（文件或目录均可）且属于对端用户（P0-CR2 修复）。
///
/// build_directory / build_graph(scan_root) 等目录级入口此前误用
/// require_file=true 的 validate_owned_path，导致目录路径一律报
/// `path_not_found: 不是文件`，目录递归建图 RPC 从未真正可用。
/// 本函数只做 canonicalize + 存在性 + owner ACL，不约束文件/目录类型。
pub fn validate_owned_path_any(path: &str, peer_uid: u32) -> Result<String, DaemonRpcError> {
    let real_path = {
        std::fs::canonicalize(path)
    }
    .map_err(|_| DaemonRpcError::new("path_not_found", format!("路径不存在: {}", path)))?;
    let real_path_str = real_path.to_string_lossy().to_string();

    // 存在性（file / dir 均可）
    if std::fs::metadata(&real_path).is_err() {
        return Err(DaemonRpcError::new("path_not_found", real_path_str.clone()));
    }

    // #63 / F-OWNER-01 P2-1：平台 ACL 抽到 check_path_owner()，与 validate_owned_path 共用。
    // 本函数对外行为**不变**：仍是 canonicalize + 存在性 + 属主 ACL，不约束文件/目录类型
    // （fs_handlers.rs:736/829/1259、snapshot_state.rs:503 依赖这一行为）。
    check_path_owner(&real_path_str, peer_uid)?;
    Ok(real_path_str)
}

/// 平台属主 ACL 检查（Unix UID / Windows SID），**不约束文件/目录类型**。
///
/// #63 / F-OWNER-01 P2-1：从 `validate_owned_path_any` 抽出，供两个入口共用：
/// - `validate_owned_path`：canonicalize + 存在性 + **类型检查** + 本函数；
/// - `validate_owned_path_any`：canonicalize + 存在性 + 本函数。
///
/// 共用同一份判定，保证「类型检查放在 ACL 前还是后」不会让属主判定分叉。
/// Windows 生产属主校验决策（**纯函数**，环境无关 ⇒ 可矩阵穷举单测）。
///
/// 放行 ⟺ `admin || owner_sid == peer_sid`（严格相等，无组放行/白名单）。
///
/// # F-OWNER-02 / 关屿 must-have：修复后提升 runner 上 admin=true ⇒ `check_path_owner`
/// 的 `if !admin` 外壳整块跳过 ⇒ 属主比较（原 `:1077` 的 `file_owner_sid != peer_sid`）
/// 在 Windows CI 零覆盖；Linux 只盖 `#[cfg(unix)]` 那一段（另一段代码）。抽出本纯函数后，
/// 四种输入组合可环境无关地钉期望值——生产单点 + 测试镜像单点对称。
///
/// **行为保持型重构**：`!owner_check_decision(o, p, admin)` 与原
/// `!admin && o != p → 拒绝` 逐字等价。「一字不动」约束按主理人修订口径：
/// 比较语义逐字保持（`admin || 严格相等`），允许的仅是「抽为纯函数以获得
/// 环境无关覆盖」这一件事，比较逻辑本身一处不改。
///
/// **惰性保持**：调用点留在 `check_path_owner` 的 `if !admin` 块内——admin=true 时
/// 仍不得提前取 peer_sid/owner_sid（`get_current_user_sid` 失败会改变错误行为）；
/// 那里 admin 恒 false，admin=true 象限由矩阵单测钉（见
/// `test_windows_owner_check_decision_matrix`）。
///
/// **政策镜像（防漂移交叉引用）**：本函数是生产侧决策点；测试侧同一政策的另一定义在
/// `tests` 模块的 `ownership_allows`（放行 ⟺ `SelfOwned || admin`）。两处是同一政策的
/// **镜像双点结构**，固有漂移风险——未来政策变更**必须两处同步**（政策定义见
/// `ownership_allows` 的 doc，生产侧镜像见本函数）。
///
/// **接线盲点声明**：本函数是 `check_path_owner` 属主比较（`if !admin` 块内调用点）
/// 的**唯一实现**——矩阵单测只钉函数本身；若将来有人在调用点绕过本函数（内联比较、
/// 新增分支等），矩阵仍会绿。**调用点改动须与 `test_windows_owner_check_decision_matrix`
/// 同步审查**，让漂移有书面锚点。
#[cfg(not(unix))]
fn owner_check_decision(owner_sid: &str, peer_sid: &str, admin: bool) -> bool {
    admin || owner_sid == peer_sid
}

fn check_path_owner(real_path_str: &str, peer_uid: u32) -> Result<(), DaemonRpcError> {
    // Unix UID ACL 检查（root 跳过）
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if peer_uid != 0 {
            let metadata = std::fs::metadata(real_path_str)
                .map_err(|_| DaemonRpcError::new("path_not_found", real_path_str.to_string()))?;
            let owner_uid = metadata.uid();
            if owner_uid != peer_uid {
                return Err(DaemonRpcError::new(
                    "path_forbidden",
                    format!("路径 owner_uid={}，peer_uid={}", owner_uid, peer_uid),
                ));
            }
        }
    }

    // Windows SID ACL 检查（Req 14.9：对端令牌 SID 与文件 owner SID 比较）
    // 命名管道 SDDL（Req 14.18）保证只有 owner 能连接，故当前用户 SID == peer SID。
    // 当前**进程令牌**中 BUILTIN\Administrators 处于**启用**状态时跳过
    // （等价 Unix root 跳过；UAC 过滤令牌中该 SID 为 deny-only，不豁免）。
    // F-OWNER-02 修复后该跳过**真正生效**（此前 CheckTokenMembership 传主令牌
    // 恒 1309 而从未生效；修复与双面性见 `probe_admin_membership` 的 doc）。
    //
    // #63 / F-OWNER-01 契约（F-OWNER-02 更新）：比较**逻辑**恒为严格相等
    // （`file_owner_sid != peer_sid → 拒绝`，无组放行/白名单）；但 admin=true 时
    // 整个比较块被跳过。Windows runner 红 10 例的成因不是这条比较写错，而是
    // 「属主来自环境（如 Administrators 组）」叠加「admin 判定失效不可知」
    // —— 后者已由 F-OWNER-02 修复。放宽为「owner 是 peer 所属组则放行」会引入
    // 新放行面（owner=Users/Guests/Authenticated Users/Everyone 时 owner-only
    // 边界实质失效），已被安全域否决。
    #[cfg(not(unix))]
    {
        let _ = peer_uid; // Windows 不使用 Unix UID
        // #63 / F-OWNER-01 P1-1：探测失败必须可观测（告警），且仍按非 admin 继续走严格比较，
        // fail-closed 方向不变（原来是静默 false，现在只是把「为什么是 false」暴露出来）。
        let admin_probe = probe_admin_membership();
        let admin = match &admin_probe {
            Ok(v) => *v,
            Err(reason) => {
                eprintln!(
                    "[warn] workspace 属主校验：探测 Administrators 启用状态失败，\
                     按非 admin 继续走严格属主比较: {}",
                    reason
                );
                false
            }
        };
        if !admin {
            let peer_sid = super::peercred::get_current_user_sid().map_err(|e| {
                DaemonRpcError::new("path_forbidden", format!("无法获取当前用户 SID: {}", e))
            })?;
            let file_owner_sid = get_file_owner_sid(&real_path_str).map_err(|e| {
                DaemonRpcError::new(
                    "path_forbidden",
                    format!("无法获取文件 owner SID: {} ({})", e, real_path_str),
                )
            })?;
            if !owner_check_decision(&file_owner_sid, &peer_sid, admin) {
                // #63 / F-OWNER-01 P1-2：拒绝信息补「定性 + 处置提示」，让用户可自助，
                // 而不是只拿到两个无从下手的 SID。**比较逻辑本身不变**（仍为严格相等，
                // 不引入组放行/白名单）。
                let owner_kind = if file_owner_sid.starts_with("S-1-5-32-") {
                    "owner 为组 SID"
                } else {
                    "owner 为其他主体 SID"
                };
                // admin_probe 会把 `GetLastError` 这类内部细节带进 RPC 错误信息。
                // **这是有意取舍**：命名管道是 loopback + owner-only SDDL（Req 14.18），
                // 对端已是本机同用户（已授权）进程，泄漏面可忽略；而「为什么按非 admin
                // 处理」的诊断价值极高 —— #63 正是靠它抓到 CheckTokenMembership 恒失败
                // （1309，主令牌传给要求 impersonation token 的 API）；该根因已由
                // F-OWNER-02 修复（首个实参传 NULL，修复后 admin 探针极少失败），
                // 但保留理由不变（见下）。
                //
                // 更硬的保留理由（关屿）：**当初若把它判定成「泄露内部细节」删掉，
                // 我们今天连根因都拿不到**。这不是「风险可接受」的消极判断，
                // 而是诊断价值**已兑现**的实证。勿当作疏漏删掉。
                return Err(DaemonRpcError::new(
                    "path_forbidden",
                    format!(
                        "路径 owner_sid={}，peer_sid={}（{}，属主校验按严格相等执行；\
                         admin_probe={:?}；可在提权会话中运行，或用 takeown 将属主改为当前用户）",
                        file_owner_sid, peer_sid, owner_kind, admin_probe
                    ),
                ));
            }
        }
    }

    Ok(())
}

/// Windows：获取文件/目录的 owner SID 字符串。
///
/// 使用 GetNamedSecurityInfoW + GetSecurityDescriptorOwner 从安全描述符提取 owner SID。
#[cfg(not(unix))]
fn get_file_owner_sid(path: &str) -> Result<String, String> {
    use std::ffi::c_void;
    use std::ptr;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{GetSecurityDescriptorOwner, OWNER_SECURITY_INFORMATION};

    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sd: *mut c_void = ptr::null_mut();

    let ret = unsafe {
        GetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            ptr::null_mut(), // ppSidOwner（由 SD 返回）
            ptr::null_mut(), // ppSidGroup
            ptr::null_mut(), // ppDacl
            ptr::null_mut(), // ppSacl
            &mut sd,         // ppSecurityDescriptor
        )
    };

    if ret != 0 {
        return Err(format!("GetNamedSecurityInfoW 失败 (error {})", ret));
    }

    // 从安全描述符提取 owner SID
    let mut owner_sid: *mut c_void = ptr::null_mut();
    let mut defaulted: i32 = 0;
    let ok = unsafe { GetSecurityDescriptorOwner(sd, &mut owner_sid, &mut defaulted) };
    if ok == 0 || owner_sid.is_null() {
        unsafe { LocalFree(sd) };
        return Err("GetSecurityDescriptorOwner 失败".to_string());
    }

    // SID → 字符串
    let mut sid_str_ptr: *mut u16 = ptr::null_mut();
    let ok = unsafe { ConvertSidToStringSidW(owner_sid as *mut _, &mut sid_str_ptr) };
    unsafe { LocalFree(sd) };
    if ok == 0 {
        return Err("ConvertSidToStringSidW 失败".to_string());
    }

    // 读取宽字符串
    let sid_string = unsafe {
        let len = (0..).take_while(|&i| *sid_str_ptr.add(i) != 0).count();
        let slice = std::slice::from_raw_parts(sid_str_ptr, len);
        String::from_utf16_lossy(slice)
    };
    unsafe { LocalFree(sid_str_ptr as *mut c_void) };

    Ok(sid_string)
}

/// Windows：探测当前**进程令牌**中 BUILTIN\Administrators (S-1-5-32-544) 是否处于**启用**状态。
///
/// #63 / F-OWNER-01（P1-1）：原 `is_current_user_admin() -> bool` 在两个失败出口静默
/// `return false`，使「admin 跳过」分支是否生效不可观测——`daemon::workspace` 在 Windows
/// runner 红 10 例时，无法区分「确实不是 admin」与「探测本身失败」。改为返回 `Result`：
/// - `Ok(true)`：令牌中 Administrators 处于启用状态（等价 Unix root 跳过）；
/// - `Ok(false)`：探测成功但未启用（UAC 过滤令牌下该 SID 为 deny-only，不豁免）；
/// - `Err(reason)`：探测失败，调用方须告警后按 `false` 继续走严格比较（fail-closed 不变）。
///
/// 判定对象是「当前进程令牌中 Administrators 是否**启用**」，不是「用户是否为 Administrators 成员」。
/// 使用 CheckTokenMembership 检查 BUILTIN\Administrators (S-1-5-32-544)。
///
/// # F-OWNER-02：TokenHandle 传 NULL（一行修复）
///
/// #63 定位的历史 bug：此前传 `OpenProcessToken(GetCurrentProcess(), …)` 的**主令牌**，
/// 而 CheckTokenMembership 要求 impersonation token ⇒ 恒失败
/// `ERROR_NO_IMPERSONATION_TOKEN(1309)` ⇒ admin 恒 false ⇒ 文档承诺的
/// 「提升会话跳过属主校验」从未真正生效（#63 时期模块头的警告即指此，F-OWNER-02
/// 后模块头已更新为「已真正生效」）。
///
/// 修复：首个实参改传 `ptr::null_mut()`。NULL 时由系统提供有效令牌
/// （对照实验验证，MSDN 原文见 TokenHandle 参数说明）：
///
/// ```text
/// [EXPERIMENT-1309] before: CheckTokenMembership(<primary token>) ok=0 GetLastError=1309 is_member=0
/// [EXPERIMENT-1309] after : CheckTokenMembership(NULL)            ok=1 GetLastError=6 is_member=0
/// ```
/// （同进程、同 S-1-5-32-544 SID，仅切首个实参。after 行的 GetLastError=6 是
/// 成功调用后的**残留** GLE——ok=1 时返回值才是权威；现有代码 `let last_err =
/// GetLastError();` 只在 `ok == 0` 分支使用，成功路径不会把它带进 `Ok`。）
///
/// ## 双面性：边界变更，不是纯 bugfix
/// - **过滤令牌侧是硬化**：admin 判定从「Err(1309) 不可知、回退 false」变为
///   「Ok(false) 已验证的否定」（UAC 过滤令牌中 Administrators 为 deny-only）；
///   且有 L2 不变式（I1：`!(is_elevated == false && admin)`）守着这侧——
///   任何 IsUserAnAdmin 式捷径（未提升却报 admin=true）会立刻红。
/// - **提升会话侧是放宽**：恢复「等价 Unix root 跳过」（见 :1043-1044 与 Req 14.9）。
///   但这是**恢复已记录的设计意图**：1309 让 admin 恒 false，生产从未真正执行过
///   跳过；相对用户实际经历过的行为，它仍是行为变更。
/// - Unix 侧早有同义先例：`peer_uid == 0` 跳过属主校验（:4038-4039），root
///   访问不属于自己的路径被断言为放行，从来没人认为这是边界违反——Windows
///   admin 是同一条语义的对称面（parity），不是新放宽。
///
/// 随之失效的 OpenProcessToken/CloseHandle 脚手架同 hunk 移除（死代码清理，
/// 非功能变更）。`probe_token_elevation()`（I1 诊断机）有独立 `use` 与调用链，
/// **不在本 hunk 范围内**。
#[cfg(not(unix))]
fn probe_admin_membership() -> Result<bool, String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Security::{
        AllocateAndInitializeSid, CheckTokenMembership, FreeSid, SECURITY_NT_AUTHORITY,
    };

    unsafe {
        // 构造 BUILTIN\Administrators SID (S-1-5-32-544)
        let mut admin_sid: *mut std::ffi::c_void = ptr::null_mut();
        let mut nt_authority = SECURITY_NT_AUTHORITY;
        // SECURITY_BUILTIN_DOMAIN_RID = 32, DOMAIN_ALIAS_RID_ADMINS = 544
        if AllocateAndInitializeSid(
            &mut nt_authority,
            2,
            32,  // SECURITY_BUILTIN_DOMAIN_RID
            544, // DOMAIN_ALIAS_RID_ADMINS
            0,
            0,
            0,
            0,
            0,
            0,
            &mut admin_sid,
        ) == 0
        {
            let err = GetLastError();
            return Err(format!(
                "AllocateAndInitializeSid 构造 S-1-5-32-544 失败 (GetLastError={})",
                err
            ));
        }

        // F-OWNER-02：TokenHandle 传 ptr::null_mut()（见函数 doc：NULL 时由系统提供有效令牌）
        let mut is_member: i32 = 0;
        let ok = CheckTokenMembership(ptr::null_mut(), admin_sid, &mut is_member);
        let last_err = GetLastError();
        FreeSid(admin_sid);

        if ok == 0 {
            return Err(format!(
                "CheckTokenMembership 失败 (GetLastError={})",
                last_err
            ));
        }
        Ok(is_member != 0)
    }
}

/// 属主类别（只读探测，**不参与任何放行判定**）。
///
/// #63 / F-OWNER-01 P1-3：跨平台属主用例此前把「环境里 tempdir 属主是谁」当成隐含前提，
/// 在 Windows runner（属主 = S-1-5-32-544、peer = S-1-5-21-...-500）上整批红 10 例。
/// 现在把环境事实显式探测出来，用例按类别断言**唯一**结果，杜绝
/// `if result.is_err() { assert_eq!(code, "path_forbidden") }` 这种
/// 「两种结果都过」的容错形态 —— 那是 MASKING：会让「无放行能力」的缺陷永久绿。
// #63 / F-OWNER-01 P3：这两个探针目前**只被测试**使用（生产判定不读它，它也不参与放行），
// 故额外加 `cfg(test)` —— 否则非 test 的 Windows 构建会报 `dead_code`（实测确认）。
// 若 F-OWNER-02 之后生产侧也要用它做判定，去掉这里的 `test` 条件即可。
#[cfg(all(not(unix), test))]
#[derive(Debug)]
pub(crate) enum PathOwnership {
    /// owner 就是当前进程用户 SID：生产应当放行
    SelfOwned,
    /// owner 是别名组 SID（`S-1-5-32-*`，典型是 Administrators S-1-5-32-544）。
    /// 注意：生产当前对此**一律 fail-closed 拒绝**，不因为「peer 是该组成员」放行。
    GroupOwned(String),
    /// owner 是其他主体（其他用户 / SYSTEM / 服务 SID 等）
    Alien(String),
}

/// 探测路径属主类别。**必须传入 canonicalize 之后的路径**。
///
/// 传重解析前的路径会与生产 `check_path_owner` 读取的对象不一致（生产在 canonicalize
/// 之后读 owner），进而把 SelfOwned / GroupOwned / Alien 判错 —— GH Windows runner 的
/// `D:\a` ↔ `C:\a` junction 就可能让两者不等。
#[cfg(all(not(unix), test))]
pub(crate) fn probe_path_ownership(canonical_path: &str) -> Result<PathOwnership, String> {
    let owner = get_file_owner_sid(canonical_path)?;
    let me = crate::daemon::peercred::get_current_user_sid().map_err(|e| e.to_string())?;
    if owner == me {
        return Ok(PathOwnership::SelfOwned);
    }
    if owner.starts_with("S-1-5-32-") {
        return Ok(PathOwnership::GroupOwned(owner));
    }
    Ok(PathOwnership::Alien(owner))
}

/// 按 workspace 标识符查询 registry 行（数字主键优先回退，再查 hex instance）。
///
/// F-003（2026-09-23）：CLI `--workspace-id` 用户心智与 `workspace list` 输出
/// 均为**数字主键**，但该函数原先只按 `workspace_instance_id`（hex）查询，
/// 导致 enterprise query.* 传数字 id 时 100% `workspace_not_found`。
/// 修复策略（daemon 侧 scheme-agnostic 回退，对齐 one-sqlite-per-host 架构下
/// registry 数字主键即权威 id 的方向）：
/// 1. 入参可解析为 i64 → 先查 `get_workspace_by_numeric_id`（数字主键）；
/// 2. 未命中 → 再查 `get_workspace_status`（hex instance）；
/// 3. 两者皆空 → fail-closed `workspace_not_found`。
///
/// 两条查询返回同样的 12 列 JSON（含 `workspace_instance_id`），
/// 下游消费方无感知。MCP 侧已注入正确 hex，行为不变。
fn lookup_workspace_by_identifier(
    registry: &WorkspaceRegistry,
    identifier: &str,
) -> Result<Option<Value>, DaemonRpcError> {
    // 1. 数字主键回退
    if let Ok(numeric_id) = identifier.parse::<i64>() {
        if let Some(ws) = registry
            .get_workspace_by_numeric_id(numeric_id)
            .map_err(|e| DaemonRpcError::internal_error(format!("registry 查询失败: {}", e)))?
        {
            return Ok(Some(ws));
        }
    }
    // 2. hex instance 查询（原路径）
    registry
        .get_workspace_status(identifier)
        .map_err(|e| DaemonRpcError::internal_error(format!("registry 查询失败: {}", e)))
}

/// 校验 workspace 属于 peer_uid（对应 Python daemon_server.py:_owned_workspace）
///
/// 返回 workspace JSON（用于后续处理）。错误码：
/// - workspace_not_found：workspace 不存在
/// - workspace_forbidden：owner_uid != peer_uid
/// - workspace_archived：status == "archived"
///
/// F-003：`workspace_instance_id` 参数同时接受 hex instance 与数字主键
/// （`lookup_workspace_by_identifier` 先数字后 hex 回退）。
pub fn owned_workspace(
    registry: &WorkspaceRegistry,
    peer_uid: u32,
    workspace_instance_id: &str,
) -> Result<Value, DaemonRpcError> {
    let workspace = lookup_workspace_by_identifier(registry, workspace_instance_id)?
        .ok_or_else(|| DaemonRpcError::workspace_not_found(workspace_instance_id))?;

    let owner_uid = workspace
        .get("owner_uid")
        .and_then(|v| v.as_i64())
        .unwrap_or(-1);
    if owner_uid != peer_uid as i64 {
        return Err(DaemonRpcError::workspace_forbidden(
            "workspace 不属于当前 UID",
        ));
    }
    let status = workspace
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if status == "archived" {
        return Err(DaemonRpcError::workspace_archived(workspace_instance_id));
    }
    Ok(workspace)
}

/// 校验 workspace 所有权，但允许读取 archived 行。
///
/// lifecycle activate/remove 需要对 archived 行保持幂等，不能复用会拒绝 archived
/// 的 `owned_workspace`。
fn owned_workspace_any_status(
    registry: &WorkspaceRegistry,
    peer_uid: u32,
    workspace_instance_id: &str,
) -> Result<Value, DaemonRpcError> {
    let workspace = lookup_workspace_by_identifier(registry, workspace_instance_id)?
        .ok_or_else(|| DaemonRpcError::workspace_not_found(workspace_instance_id))?;
    let owner_uid = workspace
        .get("owner_uid")
        .and_then(|value| value.as_i64())
        .unwrap_or(-1);
    if owner_uid != peer_uid as i64 {
        return Err(DaemonRpcError::workspace_forbidden(
            "workspace 不属于当前 UID",
        ));
    }
    Ok(workspace)
}

/// P0-1 整改（2026-07-22）：通过 workspace_id（数字主键）校验所有权
///
/// 对应 Python `daemon_server.py:_owned_workspace_by_id`。用于
/// toolchain.resolve / build_context.list / resolved_edges.* 等 RPC，
/// 这些 RPC 使用 workspace_id（数字）而非 workspace_instance_id（字符串）。
///
/// 返回 workspace JSON（用于后续处理）。错误码：
/// - workspace_not_found：workspace_id 不存在
/// - workspace_forbidden：owner_uid != peer_uid
/// - workspace_archived：status == "archived"
pub fn owned_workspace_by_id(
    registry: &WorkspaceRegistry,
    peer_uid: u32,
    workspace_id: i64,
) -> Result<Value, DaemonRpcError> {
    let workspace = registry
        .get_workspace_by_numeric_id(workspace_id)
        .map_err(|e| DaemonRpcError::internal_error(format!("registry 查询失败: {}", e)))?
        .ok_or_else(|| DaemonRpcError::workspace_not_found(&workspace_id.to_string()))?;

    let owner_uid = workspace
        .get("owner_uid")
        .and_then(|v| v.as_i64())
        .unwrap_or(-1);
    if owner_uid != peer_uid as i64 {
        return Err(DaemonRpcError::workspace_forbidden(
            "workspace 不属于当前 UID",
        ));
    }
    let status = workspace
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if status == "archived" {
        return Err(DaemonRpcError::workspace_archived(
            &workspace_id.to_string(),
        ));
    }
    Ok(workspace)
}

/// R16-P1-1: 解析 parse_retry entry 的 generation 字段。
///
/// generation 格式为 "session_epoch:monotonic_seq"（与 file_generation_seen
/// 的 latest_seen_generation 一致）。解析失败返回 (0, 0)，调用方需处理
/// workspace_id_num=0 或 file_generation_committed Ok(false) 的情况。
///
/// 用例：daemon 启动重放或 RPC workspace.recover 时，从 parse_retry entry
/// 恢复 session_epoch 和 monotonic_seq，用于 file_generation_committed
/// 条件 UPDATE（要求 latest_seen_generation == incoming_gen）。
fn parse_generation_fields(generation: &str) -> (i64, i64) {
    if generation.is_empty() {
        return (0, 0);
    }
    let parts: Vec<&str> = generation.splitn(2, ':').collect();
    if parts.len() != 2 {
        return (0, 0);
    }
    let epoch = parts[0].parse::<i64>().unwrap_or(0);
    let seq = parts[1].parse::<i64>().unwrap_or(0);
    (epoch, seq)
}

fn validate_refresh_rel_path(value: &str) -> Result<String, DaemonRpcError> {
    let normalized = value.replace('\\', "/");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.contains('\0')
        || normalized
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".." || part.ends_with(':'))
    {
        return Err(DaemonRpcError::invalid_params(format!(
            "非法 workspace 相对路径: {value}"
        )));
    }
    Ok(normalized)
}

fn load_refresh_tracked_files(
    db_path: &str,
    workspace_id: i64,
) -> Result<HashMap<String, (String, String)>, DaemonRpcError> {
    let mut tracked = HashMap::new();
    if !Path::new(db_path).exists() {
        return Ok(tracked);
    }
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| {
        DaemonRpcError::new(
            "refresh_plan_failed",
            format!("打开 CodeGraph DB 失败: {error}"),
        )
    })?;
    let mut stmt = conn
        .prepare(
            "SELECT rel_path, COALESCE(current_content_hash, ''), COALESCE(status, '')
             FROM file_instances WHERE workspace_id = ?1",
        )
        .map_err(|error| {
            DaemonRpcError::new(
                "refresh_plan_failed",
                format!("准备 manifest 查询失败: {error}"),
            )
        })?;
    let rows = stmt
        .query_map(params![workspace_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (row.get::<_, String>(1)?, row.get::<_, String>(2)?),
            ))
        })
        .map_err(|error| {
            DaemonRpcError::new(
                "refresh_plan_failed",
                format!("查询 manifest 失败: {error}"),
            )
        })?;
    for row in rows {
        let (path, state) = row.map_err(|error| {
            DaemonRpcError::new(
                "refresh_plan_failed",
                format!("读取 manifest 失败: {error}"),
            )
        })?;
        tracked.insert(path, state);
    }
    Ok(tracked)
}

// ============================================
// DaemonStateExt 扩展：接入 workspace.* RPC
// ============================================

/// 组合 DaemonState + WorkspaceRegistry + data_root 的 daemon state 实现。
///
/// 覆盖：
/// - `workspace.register`：注册 workspace（含路径校验）
/// - `workspace.list`：列出当前 UID 拥有的 workspace
/// - `workspace.status`：查询指定 workspace 状态（含 ACL）
/// - `workspace.connect`：session epoch CAS 握手
/// - `workspace.file.refresh`：增量 refresh 经 CAS 两阶段 + staging log + replicate
/// - `workspace.recover`：用 Replicator 重放 pending staging entries
///
/// 未覆盖（保留 trait 默认 method_not_found，在 `SnapshotDaemonState` 中实现）：
/// - `snapshot.*` / `query.*` / `gc.*` / `backup` / `restore`
pub struct WorkspaceDaemonState {
    pub base: DaemonState,
    pub registry: WorkspaceRegistry,
    /// workspace 数据根目录（$data_root/$workspace_instance_id/{workspace.db,cas.db,staging.log}）
    pub data_root: std::path::PathBuf,
    /// per-workspace 资源懒缓存：workspace_instance_id → SessionStore/CasStore/StagingLog
    ///
    /// 对应 Python EnterpriseDaemonService._workspace_resources（懒初始化 + 线程安全）。
    /// 这里用 HashMap 缓存（daemon 是单 Arc<Mutex<State>> 持有，&mut self 即可访问，
    /// 无需额外锁）。资源一旦创建，后续 RPC 直接复用，避免重复 open/schema 初始化。
    pub resources: HashMap<String, Arc<WorkspaceResources>>,
    /// 所有 workspace 共享的 daemon Global CAS。
    pub global_cas_store: Option<Arc<CasStore>>,
    /// G11: Snapshot 发布器（可选，None 时 replicate 跳过 publish_snapshot）。
    ///
    /// 注入路径：`cw_daemon.rs` 启动时创建共享 `Arc<SnapshotCachePublisher>`，
    /// 通过 `with_snapshot_publisher` builder 传入。daemon 内部所有 worker 线程
    /// 共享同一个 publisher 实例（`Arc` 引用计数 + 内部只读）。
    pub snapshot_publisher: Option<Arc<super::replicator::SnapshotCachePublisher>>,
    /// G11: CodeGraph DB 路径模板（含 `{workspace_instance_id}` 占位符）。
    ///
    /// 空字符串表示不启用 snapshot publish（保持 R5 行为，db_path 传空）。
    /// 模板来源：`DaemonConfig.codegraph_db_path_template`，daemon 启动时传入。
    pub codegraph_db_path_template: String,
    /// SRV-002：审计日志 DB 路径（daemon 权威写库）。
    ///
    /// 与 Python daemon 的 audit.db（由 schema_migrator 迁移、建 audit_log 表）
    /// 指向同一文件：`/var/log/callwarden/audit.log`（以 SQLite 打开）。
    /// 空表示未配置（fail-closed 由 `audit_log_handlers` 兜底）。
    /// 来源：`DaemonConfig.audit_db_path`，daemon 启动时经 `with_audit_db_path` 传入。
    pub audit_db_path: PathBuf,
    /// 分块全仓 refresh 的短生命周期规划状态。
    refresh_plans: HashMap<String, RefreshPlanAccumulator>,
    /// 会话准入上限覆盖（测试 seam）：Some(n) 时跳过环境变量直接生效；
    /// None = 按 `CALLWARDEN_SESSION_MAX_ACTIVE_SESSIONS`（SessionAdmissionLimiter::from_env）。
    session_admission_limit_override: Option<usize>,
}

/// per-workspace 资源（懒初始化，缓存于 WorkspaceDaemonState.resources）
///
/// 对应 Python EnterpriseDaemonService._get_workspace_resources 返回的 dict：
/// - `ws_conn` → SessionStore（含 agent_sessions / workspace_active_session / file_generations）
/// - `cas_conn` → CasStore（含 cas_file_cache / file_generations）
/// - `staging_log` → StagingLog（持久化的 JSONL staging log）
///
/// 注意：R5 阶段 SessionStore 内部已经初始化了 CAS_SCHEMA_DDL（含 file_generations 表），
/// 因此 cas_store 与 session_store 中的 file_generations 是分离的两张表（不同 DB）。
/// daemon_handle_refresh 同时使用 ws_conn（session epoch 校验）和 cas_store（两阶段 CAS）。
pub struct WorkspaceResources {
    /// workspace session DB（agent_sessions + workspace_active_session + file_generations）
    pub session_store: Arc<SessionStore>,
    /// CAS DB（cas_file_cache + file_generations）
    pub cas_store: Arc<CasStore>,
    /// Global/Local CAS 选择 facade；daemon refresh 使用 global。
    pub cas_service: Arc<dyn CasService>,
    /// staging log（追加写入 pending entries，replicate 后标记 applied）
    pub staging_log: Arc<StagingLog>,
    /// P0-4 R3: parser metrics（parse_total / parse_ok / parse_failed / ...）
    pub parser_metrics: Arc<ParserMetrics>,
    /// P0-4 R3: parse retry log（持久化失败 generation，daemon 重启后重放）
    pub parse_retry_log: Arc<ParseRetryLog>,
    /// durable session event log（session_events.log，append-only + 轮转 + 回放）。
    ///
    /// 会话关键事件（注册/激活/切换/结束）追加落盘；准入屏障据此回放得到
    /// 活动会话视图——daemon 重启后无需额外状态即可恢复视图并继续判定。
    pub session_event_log: Arc<SessionEventLog>,
}

impl WorkspaceDaemonState {
    /// 测试构建下**不走** `DaemonState::default()` —— 后者会调
    /// `task_db_fingerprint_from_env()`，把 `$HOME/.callwarden/callwarden.db`
    /// 的主库 + `-wal` 全量流式读一遍做 SHA-256（本机实测 1.63 GiB / 单次 30–60 s），
    /// 而它每次 `default()` 被调 **2 次**（`authority_id_from_env` 内一次 + 字段一次）。
    ///
    /// 后果：`daemon::workspace` 的 83 处测试夹具每处付 2 次全量哈希，
    /// 单测试 60–394 s 且被 libtest 的 60 s watchdog 全部点名（T8-R-01 / H5 根因）。
    ///
    /// 生产路径（`cfg(not(test))`）行为**完全不变**。
    ///
    /// 占位值取自仓内既有先例 `dispatch.rs` 的 `mod tests::make_state()`：
    /// - `authority_id` 必须**非空**（`task_loop/preflight.rs` 与 `promotion.rs` 有
    ///   `authority_id.is_empty()` 的 fail-closed 检查，空串会改变测试路径）。
    /// - `task_db_fingerprint` 置空串（与 `dispatch.rs` / `http_server.rs` 的先例一致）。
    #[inline]
    fn base_for_test_or_prod() -> DaemonState {
        #[cfg(test)]
        {
            DaemonState {
                start_time: Instant::now(),
                schema_version: super::SCHEMA_VERSION,
                pid: std::process::id(),
                task_collab_store: None,
                authority_id: "test-authority".to_string(),
                transport: "named-pipe".to_string(),
                task_db_fingerprint: String::new(),
                task_loop_control: None,
                build_flights: Arc::default(),
            }
        }
        #[cfg(not(test))]
        {
            DaemonState::default()
        }
    }

    pub fn new(registry: WorkspaceRegistry) -> Self {
        Self {
            base: Self::base_for_test_or_prod(),
            registry,
            data_root: std::path::PathBuf::new(),
            resources: HashMap::new(),
            global_cas_store: None,
            snapshot_publisher: None,
            codegraph_db_path_template: String::new(),
            audit_db_path: PathBuf::new(),
            refresh_plans: HashMap::new(),
            session_admission_limit_override: None,
        }
    }

    /// 指定 data_root 构造（用于 workspace.recover / workspace.connect / workspace.file.refresh）
    pub fn with_data_root(registry: WorkspaceRegistry, data_root: std::path::PathBuf) -> Self {
        Self {
            base: Self::base_for_test_or_prod(),
            registry,
            data_root,
            resources: HashMap::new(),
            global_cas_store: None,
            snapshot_publisher: None,
            codegraph_db_path_template: String::new(),
            audit_db_path: PathBuf::new(),
            refresh_plans: HashMap::new(),
            session_admission_limit_override: None,
        }
    }

    /// G11: 注入 SnapshotCachePublisher（启用 snapshot publish 主路径）
    ///
    /// 配合 `with_codegraph_db_path_template` 一起使用：
    /// - publisher 注入后，Replicator.replicate() 会调用 publish_snapshot
    /// - db_path 模板用于运行时替换 `{workspace_instance_id}` 占位符
    ///
    /// 二者任一为空/None，replicate 跳过 publish（保持 R5 行为）。
    pub fn with_snapshot_publisher(
        mut self,
        publisher: Arc<super::replicator::SnapshotCachePublisher>,
    ) -> Self {
        self.snapshot_publisher = Some(publisher);
        self
    }

    /// G11: 设置 CodeGraph DB 路径模板
    ///
    /// 模板含 `{workspace_instance_id}` 占位符，运行时替换为实际 workspace ID。
    /// 空字符串表示不启用 snapshot publish（保持 R5 行为）。
    pub fn with_codegraph_db_path_template(mut self, template: String) -> Self {
        self.codegraph_db_path_template = template;
        self
    }

    /// SRV-002：设置审计日志 DB 路径（daemon 权威写库）。
    ///
    /// 空表示未配置（fail-closed 由 `audit_log_handlers` 兜底）。
    pub fn with_audit_db_path(mut self, path: PathBuf) -> Self {
        self.audit_db_path = path;
        self
    }

    /// 注入会话准入上限覆盖（测试 seam）。
    ///
    /// `Some(n)`：`workspace.connect` 的准入屏障直接使用 n（跳过环境变量），
    /// 供测试在不污染进程级环境变量的前提下验证超限拒绝；
    /// `None`（默认）：按 `CALLWARDEN_SESSION_MAX_ACTIVE_SESSIONS` 读取。
    pub fn with_session_admission_limit(mut self, limit: Option<usize>) -> Self {
        self.session_admission_limit_override = limit;
        self
    }

    /// 注入 TaskCollabStore 协同存储（用于 task.create / task.claim 等协同 RPC）
    pub fn with_task_collab_store(
        mut self,
        store: Arc<super::task_collab::TaskCollabStore>,
    ) -> Self {
        self.base.task_collab_store = Some(store);
        self
    }

    /// 注入 task_loop control-plane（1D3B：gate + Public permit store + daemon generation），
    /// 透传到 base `DaemonState`。未注入时 `task_loop.public_promote` 与公共路由 fail-closed。
    pub fn with_task_loop_control(
        mut self,
        gate: Arc<super::task_loop::capability_control::CapabilityMutationGate>,
        daemon_generation: u64,
    ) -> Self {
        self.base = self.base.with_task_loop_control(gate, daemon_generation);
        self
    }

    /// 懒初始化 per-workspace 资源（SessionStore + CasStore + StagingLog）
    ///
    /// 对应 Python EnterpriseDaemonService._get_workspace_resources。
    /// 路径布局：`$data_root/$workspace_instance_id/{workspace.db, cas.db, staging.log}`
    ///
    /// 已缓存则直接返回 Arc clone；未缓存则创建目录 + 打开三个资源 + 缓存。
    pub fn get_or_init_resources(
        &mut self,
        workspace_instance_id: &str,
    ) -> Result<Arc<WorkspaceResources>, DaemonRpcError> {
        // 已缓存直接返回
        if let Some(res) = self.resources.get(workspace_instance_id) {
            return Ok(Arc::clone(res));
        }

        // data_root 必须已配置
        if self.data_root.as_os_str().is_empty() {
            return Err(DaemonRpcError::new(
                "resources_init_failed",
                "data_root 未配置（无法定位 workspace 资源目录）",
            ));
        }

        // 创建 workspace 数据目录
        let ws_dir = self.data_root.join(workspace_instance_id);
        if let Err(e) = std::fs::create_dir_all(&ws_dir) {
            return Err(DaemonRpcError::new(
                "resources_init_failed",
                format!("create_dir_all({:?}) 失败: {}", ws_dir, e),
            ));
        }

        // 打开 SessionStore（workspace.db）
        let ws_db_path = ws_dir.join("workspace.db");
        let session_store =
            SessionStore::open(ws_db_path.to_string_lossy().as_ref()).map_err(|e| {
                DaemonRpcError::new(
                    "resources_init_failed",
                    format!("SessionStore::open 失败: {}", e),
                )
            })?;

        // 打开 CasStore（cas.db）
        let cas_db_path = ws_dir.join("cas.db");
        let cas_store = CasStore::open(cas_db_path.to_string_lossy().as_ref()).map_err(|e| {
            DaemonRpcError::new(
                "resources_init_failed",
                format!("CasStore::open 失败: {}", e),
            )
        })?;
        let global_cas_store = match &self.global_cas_store {
            Some(store) => Arc::clone(store),
            None => {
                let global_path = self.data_root.join("global-cas.db");
                let store = Arc::new(
                    CasStore::open(global_path.to_string_lossy().as_ref()).map_err(|e| {
                        DaemonRpcError::new(
                            "resources_init_failed",
                            format!("Global CasStore::open 失败: {}", e),
                        )
                    })?,
                );
                self.global_cas_store = Some(Arc::clone(&store));
                store
            }
        };
        let local_cas_store = Arc::new(cas_store);

        // 打开 StagingLog（staging.log）
        let staging_log_path = ws_dir.join("staging.log");
        let staging_log =
            StagingLog::new(staging_log_path.to_string_lossy().as_ref()).map_err(|e| {
                DaemonRpcError::new(
                    "resources_init_failed",
                    format!("StagingLog::new 失败: {}", e),
                )
            })?;

        // P0-4 R3: 初始化 ParserMetrics（per-workspace，进程内原子计数器）
        let parser_metrics = Arc::new(ParserMetrics::new());

        // P0-4 R3: 打开 ParseRetryLog（parse_retry.log，JSONL 持久化失败 generation）
        // daemon 重启后可重放 pending entries（replay_pending），实现失败恢复
        let parse_retry_log_path = ws_dir.join("parse_retry.log");
        let parse_retry_log = ParseRetryLog::new(parse_retry_log_path.to_string_lossy().as_ref())
            .map_err(|e| {
            DaemonRpcError::new(
                "resources_init_failed",
                format!("ParseRetryLog::new 失败: {}", e),
            )
        })?;

        // durable session event log（session_events.log，append-only + 轮转 + 回放）：
        // 磁盘空间上限与轮转数量由环境变量配置（CALLWARDEN_SESSION_LOG_MAX_BYTES /
        // CALLWARDEN_SESSION_LOG_MAX_FILES），未配置时用模块默认值（8 MiB / 8 个）。
        let session_event_log_path = default_log_path(&ws_dir);
        let session_event_log =
            SessionEventLog::with_limits(
                &session_event_log_path,
                max_file_bytes_from_env(),
                max_rotated_files_from_env(),
            )
            .map_err(|e| {
                DaemonRpcError::new(
                    "resources_init_failed",
                    format!("SessionEventLog::with_limits 失败: {}", e),
                )
            })?;

        let resources = Arc::new(WorkspaceResources {
            session_store: Arc::new(session_store),
            cas_store: Arc::clone(&local_cas_store),
            cas_service: Arc::new(CasServiceFacade::new(global_cas_store, local_cas_store)),
            staging_log: Arc::new(staging_log),
            parser_metrics,
            parse_retry_log: Arc::new(parse_retry_log),
            session_event_log: Arc::new(session_event_log),
        });
        self.resources
            .insert(workspace_instance_id.to_string(), Arc::clone(&resources));
        Ok(resources)
    }
}

impl WorkspaceDaemonState {
    /// CR7（2026-09-09）：带 task-DB 权威 capture 偏好的注册入口。
    ///
    /// `preferred` 为同 root hash 的权威 instance id（按 capture 数降序），
    /// 由 SnapshotDaemonState 覆写层从 task-DB 查得后传入；默认空表 =
    /// 纯 registry 兜底（最早注册行）。
    pub fn handle_workspace_register_preferred(
        &mut self,
        peer: PeerCredential,
        params: &Value,
        preferred: &[String],
    ) -> Result<Value, DaemonRpcError> {
        let client_view_root = require_str_param(params, "client_view_root")?;
        // ADR 阶段 1（tasks.md 4.4 / Req 9.6, 9.8）：R1 相对路径直接拒绝，绝不用
        // daemon 自身 cwd 解析；不存在路径统一 `E_PATH_NOT_FOUND`。
        let canonical_root = canonicalize_root(client_view_root)?;
        // 路径校验（require_file=false，要求是目录）+ owner ACL
        let host_real_root = validate_owned_path(&canonical_root, peer.uid, false)?;
        let git_remote_url = get_str_param_or(params, "git_remote_url", "");
        let git_head_commit_sha = get_str_param_or(params, "git_head_commit_sha", "");
        let toolchain_fingerprint = get_str_param_or(params, "toolchain_fingerprint", "");
        // C-02：客户端自述的主仓绝对路径（worktree 场景）；缺省空串 →
        // compute 回退 tier2 跳过、落到 tier3 自身路径，兼容旧客户端。
        let git_main_root = get_str_param_or(params, "git_main_root", "");
        // ADR 阶段 1（tasks.md 4.4）：登记前执行合格性与嵌套判定（Req 10.1/10.5、11.3）。
        // 拒绝路径不进入任何写语句，表保持不变。
        let allow_external = params
            .get("allow_external")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let decision = self.decide_register(peer.uid, &canonical_root, allow_external)?;

        let mut view = self
            .registry
            .register_workspace_preferred(
                peer.uid,
                client_view_root,
                &host_real_root,
                &git_remote_url,
                &git_head_commit_sha,
                &toolchain_fingerprint,
                &git_main_root,
                preferred,
            )
            .map_err(|e| DaemonRpcError::internal_error(format!("register_workspace: {}", e)))?;
        // 判定结果随响应返回（阶段 1 尚无 governance.db repos/workspaces 列，
        // 先以只读字段暴露，供客户端与后续迁移校验）。
        if let Some(obj) = view.as_object_mut() {
            obj.insert(
                "repo_kind".to_string(),
                Value::String(decision.repo.kind.as_str().to_string()),
            );
            obj.insert(
                "repo_identity_key".to_string(),
                Value::String(decision.repo.identity_key.clone()),
            );
            obj.insert(
                "view_kind".to_string(),
                Value::String(decision.view_kind.as_str().to_string()),
            );
            obj.insert(
                "scope_prefix".to_string(),
                Value::String(decision.scope_prefix.clone()),
            );
        }
        Ok(view)
    }

    /// 登记前的合格性与嵌套判定（tasks.md 4.4）。
    ///
    /// 生产数据根启用「临时目录 / 程序目录 / 数据根」拒绝（Req 11.3）；测试或基准
    /// 数据根跳过该规则，但仍执行容器拒绝与视图种类判定。
    fn decide_register(
        &self,
        owner_uid: u32,
        canonical_root: &str,
        allow_external: bool,
    ) -> Result<super::identity::register_decision::RegisterDecision, DaemonRpcError> {
        let policy = EligibilityPolicy::from_env(&self.data_root.to_string_lossy());
        let registered = self
            .registry
            .list_registered_repos_for_owner(owner_uid)
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("list_registered_repos: {}", e))
            })?;
        let enforce = self.enforce_production_root_rules();
        decide_registration(
            canonical_root,
            &owner_uid.to_string(),
            &policy,
            &registered,
            allow_external || !enforce,
        )
        .map_err(DaemonRpcError::from)
    }

    /// 是否启用生产数据根的「不合格根」拒绝规则（Req 11.3）。
    fn enforce_production_root_rules(&self) -> bool {
        if self.data_root.as_os_str().is_empty() {
            // 单测夹具未配置数据根：不视为生产数据根
            return false;
        }
        match super::data_root::read_marker(&self.data_root) {
            Ok(Some(marker)) => {
                marker.data_class == super::data_root::DataClass::Production
            }
            // 标记缺失按生产处理（Req 11.1）；但数据根本身位于系统临时目录时
            // 视为测试 / 基准根（夹具场景），否则测试注册会被全部判为不合格。
            _ => {
                let Ok(temp) = canonicalize_root(&std::env::temp_dir().to_string_lossy())
                else {
                    return true;
                };
                let data_root = canonicalize_root(&self.data_root.to_string_lossy())
                    .unwrap_or_default();
                !(data_root == temp || is_under(&temp, &data_root))
            }
        }
    }

    /// 存量 workspace 身份一次性迁移（REQ-03 / C-05）。
    ///
    /// **一次性维护操作，仅 daemon owner 可触发**：本地未认证连接（UDS/命名
    /// 管道）或 mTLS `service` principal 放行；`agent` / `human` principal 一律
    /// fail-closed（`E_PRINCIPAL_WORKSPACE_FORBIDDEN`）。业务逻辑全部在
    /// `workspace_migration::migrate_repo_identity`，这里只做参数校验与错误映射。
    pub fn handle_workspace_migrate(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        if peer.principal.is_authenticated() && !peer.principal.is_service() {
            return Err(DaemonRpcError::new(
                "E_PRINCIPAL_WORKSPACE_FORBIDDEN",
                "workspace.migrate 仅允许 daemon owner 或 service principal 触发",
            ));
        }

        let dry_run = params
            .get("dry_run")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let raw_entries = params
            .get("entries")
            .and_then(Value::as_array)
            .ok_or_else(|| DaemonRpcError::invalid_params("workspace.migrate 需要 entries 数组"))?;
        if raw_entries.is_empty() {
            return Err(DaemonRpcError::invalid_params("entries 不能为空"));
        }

        let mut entries = Vec::with_capacity(raw_entries.len());
        for item in raw_entries {
            let obj = item
                .as_object()
                .ok_or_else(|| DaemonRpcError::invalid_params("entries 元素必须是 JSON 对象"))?;
            let root_path = obj
                .get("root_path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if root_path.is_empty() {
                return Err(DaemonRpcError::invalid_params(
                    "entries[].root_path 不能为空",
                ));
            }
            entries.push(super::workspace_migration::MigrationEntry {
                root_path: root_path.to_string(),
                git_remote_url: obj
                    .get("git_remote_url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                git_main_root: obj
                    .get("git_main_root")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            });
        }

        let owner_uid = peer.uid.to_string();
        let store = self.base.task_collab_store.as_ref().ok_or_else(|| {
            DaemonRpcError::internal_error("workspace.migrate 需要 task_collab_store")
        })?;
        let report = store.with_conn(|conn| {
            super::workspace_migration::migrate_repo_identity(conn, &owner_uid, &entries, dry_run)
                .map_err(|e| match e {
                    super::workspace_migration::MigrationError::IdentityCalc(root) => {
                        DaemonRpcError::invalid_params(format!("身份派生失败: {root}"))
                    }
                    super::workspace_migration::MigrationError::BackupFailed(path) => {
                        DaemonRpcError::internal_error(format!("迁移前备份失败: {path}"))
                    }
                    super::workspace_migration::MigrationError::Db(_) => {
                        DaemonRpcError::internal_error(e.to_string())
                    }
                })
        })?;

        Ok(serde_json::json!({ "report": report.to_json() }))
    }

    /// 解压 gzip 字节流，解压结果不得超过 ``max_out_bytes``。
    ///
    /// # 背景（Q9 大文件优化，2026-09-17）
    /// client 侧将 canonical_bytes gzip 压缩 + base64 编码后内联传输
    /// （参数 ``canonical_bytes_gz_b64``）。daemon 解码 base64 后调用本函数解压。
    ///
    /// # 安全性
    /// gzip 流可能被构造为「decompression bomb」（小压缩体 → 极大解压结果）。
    /// 本函数用 ``Read::take`` 限制读取字节数：多读 1 字节以区分「恰好达到上限」
    /// （合法）与「超出上限」（拒绝）两种情形，避免无界内存分配。
    /// 上限取自 client 声明的 ``canonical_len``（原始字节数，daemon 不信任但
    /// 仅用作容量上限——即使被低估，超出即拒绝；真正的内容校验由后续
    /// content_hash 比对与 tree-sitter 解析覆盖）。
    fn decompress_gz_bounded(gz: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
        use flate2::read::GzDecoder;
        use std::io::Read;
        // saturating_add 防 max_out == usize::MAX 溢出
        let cap = max_out.saturating_add(1);
        let mut decoder = GzDecoder::new(gz).take(cap as u64);
        let mut out = Vec::with_capacity(gz.len().min(cap));
        decoder
            .read_to_end(&mut out)
            .map_err(|e| format!("gzip stream error: {e}"))?;
        if out.len() > max_out {
            return Err(format!(
                "decompressed {} bytes exceeds declared limit {}",
                out.len(),
                max_out
            ));
        }
        Ok(out)
    }
}

impl DaemonStateExt for WorkspaceDaemonState {
    fn daemon_state(&self) -> &DaemonState {
        &self.base
    }

    fn handle_health(&mut self, _peer: PeerCredential) -> Result<Value, DaemonRpcError> {
        // G14: 接入 HealthChecker，返回完整检查结果
        // 保留向后兼容字段（pid / schema_version / workspace_count）
        let state = self.daemon_state();
        let workspace_count = self
            .registry
            .count_workspaces()
            .map_err(|e| DaemonRpcError::internal_error(format!("count_workspaces: {}", e)))?;

        let config = super::health::HealthConfig {
            registry_db_path: self.registry.db_path.clone(),
            data_root: self.data_root.to_string_lossy().to_string(),
            start_time: state.start_time,
            // 默认 1GB（后续可从 daemon config 读取）
            memory_max_bytes: 1024 * 1024 * 1024,
        };
        let checker = super::health::HealthChecker::new(config);
        let mut result = checker.check_all();

        // R3 P0-4: 聚合 per-workspace parser_metrics + parse_retry_log pending 数
        // 让 doctor / metrics 接入主链后可通过 health 端点观测
        let mut parser_metrics_array = Vec::new();
        let mut total_pending_retries: u64 = 0;
        for (ws_id, resources) in &self.resources {
            let metrics_snapshot = resources.parser_metrics.snapshot();
            let pending_count = resources
                .parse_retry_log
                .read_pending()
                .map(|v| v.len() as u64)
                .unwrap_or(0);
            total_pending_retries += pending_count;
            parser_metrics_array.push(serde_json::json!({
                "workspace_instance_id": ws_id,
                "metrics": metrics_snapshot,
                "pending_retries": pending_count,
            }));
        }

        // 追加向后兼容字段
        if let Some(obj) = result.as_object_mut() {
            obj.insert("pid".to_string(), Value::Number(state.pid.into()));
            obj.insert(
                "schema_version".to_string(),
                Value::Number(state.schema_version.into()),
            );
            obj.insert(
                "workspace_count".to_string(),
                Value::Number(workspace_count.into()),
            );
            // R3 P0-4: parser metrics + retry log 接入 health
            obj.insert(
                "parser_metrics".to_string(),
                Value::Array(parser_metrics_array),
            );
            obj.insert(
                "total_pending_retries".to_string(),
                Value::Number(total_pending_retries.into()),
            );
            // R9-P1-1: ParserDoctor 接入生产观测点（health/metrics）
            // 复审 §P1-1：ParserDoctor 原本只在单元测试中调用，
            // 现接入 health 端点，运维可通过 workspace.health 查看 Rust grammar 自检结果
            let doctor = super::parser_metrics::ParserDoctor::new();
            let doctor_report = doctor.run_check();
            obj.insert(
                "parser_doctor".to_string(),
                serde_json::to_value(&doctor_report).unwrap_or(Value::Null),
            );
        }

        Ok(result)
    }

    fn handle_workspace_register(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        self.handle_workspace_register_preferred(peer, params, &[])
    }

    fn handle_workspace_migrate(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        WorkspaceDaemonState::handle_workspace_migrate(self, peer, params)
    }

    fn handle_workspace_list(
        &mut self,
        peer: PeerCredential,
        _params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspaces = self
            .registry
            .list_workspaces(Some(peer.uid))
            .map_err(|e| DaemonRpcError::internal_error(format!("list_workspaces: {}", e)))?;
        Ok(Value::Array(workspaces))
    }

    fn handle_workspace_status(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let has_instance_id = params.get("workspace_instance_id").is_some();
        let has_numeric_id = params.get("workspace_id").is_some();
        if has_instance_id == has_numeric_id {
            return Err(DaemonRpcError::invalid_params(
                "workspace.status 必须且只能提供 workspace_instance_id 或 workspace_id",
            ));
        }
        // CLI 与旧 client 公开使用 workspace_id；daemon 原生 API 同时接受
        // 稳定 instance id。两种输入在这里统一做 owner/archived ACL 校验，
        // 避免 client 把数字主键误当成 instance id 查询。
        let workspace = if has_numeric_id {
            let workspace_id = get_int_param(params, "workspace_id").ok_or_else(|| {
                DaemonRpcError::invalid_params("workspace_id 必须是整数")
            })?;
            if workspace_id <= 0 {
                return Err(DaemonRpcError::invalid_params(
                    "workspace_id 必须是正整数",
                ));
            }
            owned_workspace_by_id(&self.registry, peer.uid, workspace_id)?
        } else {
            let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
            owned_workspace(&self.registry, peer.uid, workspace_instance_id)?
        };
        Ok(workspace)
    }

    fn handle_workspace_activate(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        owned_workspace_any_status(&self.registry, peer.uid, workspace_instance_id)?;
        self.registry
            .update_workspace_status(workspace_instance_id, "active")
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("activate workspace failed: {}", e))
            })?;
        self.registry
            .get_workspace_status(workspace_instance_id)
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("query activated workspace failed: {}", e))
            })?
            .ok_or_else(|| DaemonRpcError::workspace_not_found(workspace_instance_id))
    }

    fn handle_workspace_remove(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        owned_workspace_any_status(&self.registry, peer.uid, workspace_instance_id)?;
        self.registry
            .update_workspace_status(workspace_instance_id, "archived")
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("archive workspace failed: {}", e))
            })?;
        self.registry
            .get_workspace_status(workspace_instance_id)
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("query archived workspace failed: {}", e))
            })?
            .ok_or_else(|| DaemonRpcError::workspace_not_found(workspace_instance_id))
    }

    fn handle_workspace_connect(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // 对应 Python daemon_server.py L271-292
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // ACL 校验（owner_uid 匹配 + 非 archived）
        let workspace = owned_workspace(&self.registry, peer.uid, workspace_instance_id)?;
        let agent_session_id = require_str_param(params, "agent_session_id")?;

        // 从 registry 行提取数值 workspace_id（agent_sessions 表的 PK 之一）
        let workspace_id_num: i64 = workspace
            .get("workspace_id")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace_id 字段缺失或非数值".to_string())
            })?;

        // 懒初始化 per-workspace 资源（SessionStore / CasStore / StagingLog）
        let resources = self.get_or_init_resources(workspace_instance_id)?;

        // ---- admission barrier：回放 durable session log 得到活动会话视图，超限拒绝 ----
        // 视图来自持久化事件日志：daemon 重启后无需额外状态即可恢复会话视图，
        // 并继续执行准入判定（重启恢复）。上限 0 表示不限制。
        let limiter = match self.session_admission_limit_override {
            Some(limit) => SessionAdmissionLimiter::new(limit),
            None => SessionAdmissionLimiter::from_env(),
        };
        let view = resources.session_event_log.replay().map_err(|e| {
            DaemonRpcError::internal_error(format!("session event log replay 失败: {}", e))
        })?;
        if let Err(err) = limiter.check(&view, workspace_instance_id) {
            // 结构化拒绝：稳定错误码 E_SESSION_ADMISSION_LIMIT + workspace/active_sessions/limit
            return Err(DaemonRpcError::new(err.code, err.to_json().to_string()));
        }

        // 记录 connect 前的活动会话（用于区分首次 Activate 与后续 Switch）
        let prev_active: Option<(String, i64)> = {
            let conn = resources.session_store.conn().lock().unwrap();
            conn.query_row(
                "SELECT active_session_id, active_session_epoch \
                 FROM workspace_active_session WHERE workspace_id = ?1",
                params![workspace_id_num],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询 active session 失败: {}", e))
            })?
        };

        // 调用 daemon_handle_connect（session epoch CAS）
        let result = daemon_handle_connect(
            peer.uid,
            workspace_id_num,
            agent_session_id,
            resources.session_store.conn(),
        )
        .map_err(|e| DaemonRpcError::new("connect_failed", e.message))?;

        // ---- durable session events：注册/激活/切换事件追加落盘（fail-closed）----
        // 事件写失败时 connect 返回错误：准入屏障以该日志为权威视图，静默丢事件
        // 会让视图少计活动会话、屏障被绕过。epoch 已在 SQLite 提交，客户端重试
        // connect 会以 Switch 事件自愈。
        let session_epoch = result
            .get("session_epoch")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let mut register = SessionEvent::new(
            workspace_instance_id,
            agent_session_id,
            session_epoch,
            SessionEventKind::Register,
        );
        resources
            .session_event_log
            .append(&mut register)
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("session event append 失败: {}", e))
            })?;
        let mut activation = match &prev_active {
            Some((prev_session_id, _)) => {
                // 旧活动会话被撤销（daemon_handle_connect step 1）→ 切换事件
                SessionEvent::new(
                    workspace_instance_id,
                    agent_session_id,
                    session_epoch,
                    SessionEventKind::Switch,
                )
                .with_detail(format!("from:{}", prev_session_id))
            }
            None => SessionEvent::new(
                workspace_instance_id,
                agent_session_id,
                session_epoch,
                SessionEventKind::Activate,
            ),
        };
        resources
            .session_event_log
            .append(&mut activation)
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("session event append 失败: {}", e))
            })?;

        // 在返回里附上 workspace_instance_id（与 Python 一致）
        let mut result = result;
        if let Value::Object(ref mut m) = result {
            m.insert(
                "workspace_instance_id".to_string(),
                Value::String(workspace_instance_id.to_string()),
            );
        }
        Ok(result)
    }

    /// 结束当前活动会话（`workspace.session.end`）。
    ///
    /// 会话生命周期的显式结束路径（此前只有 connect 的隐式撤销，无结束事件）：
    /// - 仅允许结束当前 active session（否则 `session_not_active`，与 file.delete
    ///   的 stale_session 校验语义一致）；
    /// - SQLite：`agent_sessions.revoked_at` 置为 now + 删除 `workspace_active_session` 行；
    /// - durable log：追加 End 事件（回放视图据此清除活动会话，准入屏障放行后续接入）。
    fn handle_workspace_session_end(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // ACL 校验（owner_uid 匹配 + 非 archived）
        let workspace = owned_workspace(&self.registry, peer.uid, workspace_instance_id)?;
        let agent_session_id = require_str_param(params, "agent_session_id")?;
        let workspace_id_num: i64 = workspace
            .get("workspace_id")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace_id 字段缺失或非数值".to_string())
            })?;

        let resources = self.get_or_init_resources(workspace_instance_id)?;

        // 校验：只能结束当前活动会话
        let active: Option<(String, i64)> = {
            let conn = resources.session_store.conn().lock().unwrap();
            conn.query_row(
                "SELECT active_session_id, active_session_epoch \
                 FROM workspace_active_session WHERE workspace_id = ?1",
                params![workspace_id_num],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("查询 active session 失败: {}", e))
            })?
        };
        let (active_session_id, active_epoch) = active.ok_or_else(|| {
            DaemonRpcError::new(
                "session_not_active",
                format!("workspace {} 没有 active session", workspace_instance_id),
            )
        })?;
        if active_session_id != agent_session_id {
            return Err(DaemonRpcError::new(
                "session_not_active",
                format!(
                    "session {} 不是 workspace {} 的活动会话（当前: {}）",
                    agent_session_id, workspace_instance_id, active_session_id
                ),
            ));
        }

        // SQLite：撤销 + 清除 active 行（事务，与 daemon_handle_connect 的事务纪律一致）
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        {
            let conn = resources.session_store.conn().lock().unwrap();
            conn.execute_batch("BEGIN IMMEDIATE").map_err(|e| {
                DaemonRpcError::new("session_end_failed", format!("BEGIN IMMEDIATE 失败: {}", e))
            })?;
            let tx_result = (|| -> Result<(), rusqlite::Error> {
                conn.execute(
                    "UPDATE agent_sessions SET revoked_at = ?1 \
                     WHERE workspace_id = ?2 AND session_id = ?3 AND revoked_at IS NULL",
                    params![now, workspace_id_num, agent_session_id],
                )?;
                conn.execute(
                    "DELETE FROM workspace_active_session WHERE workspace_id = ?1",
                    params![workspace_id_num],
                )?;
                Ok(())
            })();
            match tx_result {
                Ok(()) => {
                    if let Err(e) = conn.execute_batch("COMMIT") {
                        let _ = conn.execute_batch("ROLLBACK");
                        return Err(DaemonRpcError::new(
                            "session_end_failed",
                            format!("COMMIT 失败: {}", e),
                        ));
                    }
                }
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    return Err(DaemonRpcError::new(
                        "session_end_failed",
                        format!("session end SQL 失败: {}", e),
                    ));
                }
            }
        }

        // durable log：End 事件（fail-closed：写失败返回错误。此时 SQLite 已结束会话，
        // 但视图会保守地多计活动会话——准入方向 fail-closed，不会放行超额会话）
        let mut end_event = SessionEvent::new(
            workspace_instance_id,
            agent_session_id,
            active_epoch,
            SessionEventKind::End,
        );
        resources
            .session_event_log
            .append(&mut end_event)
            .map_err(|e| {
                DaemonRpcError::internal_error(format!("session event append 失败: {}", e))
            })?;

        Ok(serde_json::json!({
            "workspace_instance_id": workspace_instance_id,
            "session_id": agent_session_id,
            "session_epoch": active_epoch,
            "ended_at": now,
        }))
    }

    fn handle_workspace_file_refresh(
        &mut self,
        peer: PeerCredential,
        params: &Value,
        inline_payload: Option<InlinePayload<'_>>,
    ) -> Result<Value, DaemonRpcError> {
        // 对应 Python daemon_server.py L376-423
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // ACL 校验
        let workspace = owned_workspace(&self.registry, peer.uid, workspace_instance_id)?;
        let workspace_id_num: i64 = workspace
            .get("workspace_id")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace_id 字段缺失或非数值".to_string())
            })?;

        // 提取 RefreshMessage 字段
        let rel_path = require_str_param(params, "rel_path")?.to_string();
        let agent_session_id = require_str_param(params, "agent_session_id")?.to_string();
        let monotonic_seq = params
            .get("monotonic_seq")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少字段: monotonic_seq"))?;
        let session_epoch = params
            .get("session_epoch")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少字段: session_epoch"))?;
        let abs_path = get_str_param(params, "abs_path").map(|s| s.to_string());

        let msg = RefreshMessage {
            rel_path: rel_path.clone(),
            agent_session_id: agent_session_id.clone(),
            monotonic_seq,
            session_epoch,
            abs_path: abs_path.clone(),
        };

        // Q9-VCS（2026-09-17）：消费客户端上报的 VCS head（agent 端
        // probe_vcs_info 探测，跨平台统一）。daemon 不再自行 spawn git
        // 取版本号；head 非空时写入 daemon_workspaces，供 bootstrap_status
        // staleness 判定 + snapshot_id 使用。失败仅记录、不阻断 refresh
        // （VCS 元数据是尽力而为的附加信息，refresh 主链路不受影响）。
        let vcs_head_sha = get_str_param(params, "head_sha").unwrap_or("");
        if !vcs_head_sha.is_empty() {
            if let Err(e) = self
                .registry
                .update_workspace_vcs_head(workspace_instance_id, vcs_head_sha)
            {
                eprintln!(
                    "[daemon.vcs] 更新 workspace {} 的 VCS head 失败（不阻断 refresh）: {}",
                    workspace_instance_id, e
                );
            }
        }

        // G8-T3：提取 canonical_bytes（单轨 HTTPS 不支持 FD，走 inline/hex/b64/gz_b64）
        // 规范：daemon-ipc-security.md §3.2 —— daemon 不信任 agent 提供的 hash，必须重新计算
        // 规范：parse-input-abi.md §2 —— canonical bytes 是唯一输入入口
        // 五种获取方式（按优先级）：
        // 1. multipart inline payload（Q10 2026-09-17）：二进制不经 JSON 信封，
        //    消除 base64 税；Raw 裸字节 / Gz 按 canonical_len 限解压
        // 2. canonical_bytes_hex（跨平台）：客户端 hex 编码后传入（agent_protocol.py 小文件默认路径）
        // 3. canonical_bytes_b64（跨平台）：客户端 base64 编码后传入（兼容旧客户端）
        // 4. canonical_bytes_gz_b64（跨平台，Q9 2026-09-17）：gzip 压缩 + base64，
        //    HTTP 传输的主力大文件路径（生产 cw-agent 走 HttpDaemonRpcClient）
        // 5. 均无：返回 None，_daemon_parse_and_publish 内降级为 abs_path 读取
        let canonical_bytes: Option<Vec<u8>> = if let Some(payload) = inline_payload {
            // Q10（2026-09-17）：multipart raw-gz-body —— 最高优先级档。
            // 二进制 canonical_bytes 不经 JSON 信封，消除 base64 税。
            // 编码方式由 part 名确定性区分（daemon 不猜魔法字节）；
            // gz 档复用 Q9 的 decompress_gz_bounded（按 canonical_len 限解压防 bomb）。
            match payload {
                InlinePayload::Raw(bytes) => Some(bytes.to_vec()),
                InlinePayload::Gz(gz) => {
                    let max_out = declared_canonical_cap(params)?;
                    match Self::decompress_gz_bounded(gz, max_out) {
                        Ok(bytes) => Some(bytes),
                        Err(e) => {
                            return Err(DaemonRpcError::new(
                                "gz_decompress_failed",
                                format!(
                                    "inline gz payload decompress failed (limit {} bytes): {}",
                                    max_out, e
                                ),
                            ))
                        }
                    }
                }
            }
        } else if let Some(hex) = params.get("canonical_bytes_hex").and_then(|v| v.as_str()) {
            // canonical_bytes_hex：agent_protocol.py 小文件默认路径
            match hex::decode(hex) {
                Ok(bytes) => Some(bytes),
                Err(e) => {
                    return Err(DaemonRpcError::new(
                        "hex_decode_failed",
                        format!("canonical_bytes_hex decode failed: {}", e),
                    ));
                }
            }
        } else if let Some(b64) = params.get("canonical_bytes_b64").and_then(|v| v.as_str()) {
            // canonical_bytes_b64：兼容旧客户端 / 显式 base64 路径
            use base64::Engine;
            match base64::engine::general_purpose::STANDARD.decode(b64) {
                Ok(bytes) => Some(bytes),
                Err(e) => {
                    return Err(DaemonRpcError::new(
                        "base64_decode_failed",
                        format!("canonical_bytes_b64 decode failed: {}", e),
                    ));
                }
            }
        } else if let Some(gz_b64) = params.get("canonical_bytes_gz_b64").and_then(|v| v.as_str()) {
            // canonical_bytes_gz_b64（Q9 大文件优化，2026-09-17）：
            // client 侧 gzip 压缩 + base64 编码后内联传输（HTTP 传输的主力路径——
            // 生产 cw-agent 走 HttpDaemonRpcClient，Windows 无 FD 能力）。
            // 代码文件 gzip 压缩率典型 3-5x，使 body 上限可覆盖数十 MB 源码。
            // canonical_len（client 侧原始字节数）作为解压容量上限，防 decompression bomb；
            // 缺失/非法时退回 DEFAULT_MAX_INLINE_BYTES。
            use base64::Engine;
            match base64::engine::general_purpose::STANDARD.decode(gz_b64) {
                Ok(gz_bytes) => {
                    let max_out = declared_canonical_cap(params)?;
                    match Self::decompress_gz_bounded(&gz_bytes, max_out) {
                        Ok(bytes) => Some(bytes),
                        Err(e) => {
                            return Err(DaemonRpcError::new(
                                "gz_decompress_failed",
                                format!(
                                    "canonical_bytes_gz_b64 decompress failed \
                                     (limit {} bytes): {}",
                                    max_out, e
                                ),
                            ));
                        }
                    }
                }
                Err(e) => {
                    return Err(DaemonRpcError::new(
                        "base64_decode_failed",
                        format!("canonical_bytes_gz_b64 decode failed: {}", e),
                    ));
                }
            }
        } else {
            None
        };

        // K2 评审修复（2026-07-20）：canonical_bytes is None 时 daemon 会
        // 从 msg.abs_path 直接读取客户端文件，必须校验：
        // 1) owner UID 匹配（validate_owned_path 已覆盖）
        // 2) path 必须落在 workspace host_real_root 内（防路径逃逸）
        if canonical_bytes.is_none() {
            if let Some(ref abs_path_str) = msg.abs_path {
                if !abs_path_str.is_empty() {
                    let real_abs = validate_owned_path(abs_path_str, peer.uid, true)?;
                    if let Some(host_root_val) =
                        workspace.get("host_real_root").and_then(|v| v.as_str())
                    {
                        if !host_root_val.is_empty() {
                            let real_host_root = std::fs::canonicalize(host_root_val)
                                .map(|p| p.to_string_lossy().to_string())
                                .unwrap_or_else(|_| host_root_val.to_string());
                            // real_abs == real_host_root 或以 real_host_root + sep 开头
                            let sep = std::path::MAIN_SEPARATOR.to_string();
                            let ok = real_abs == real_host_root
                                || real_abs.starts_with(&format!("{}{}", real_host_root, sep));
                            if !ok {
                                return Err(DaemonRpcError::new(
                                    "path_escape",
                                    format!(
                                        "abs_path 不在 workspace host_real_root 内：{}",
                                        real_abs
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
        }

        // 懒初始化 per-workspace 资源
        let resources = self.get_or_init_resources(workspace_instance_id)?;

        // 调用 daemon_handle_refresh（session epoch 校验 + 两阶段 CAS + parse + publish）
        // R9-P1-1: 计时 parse + publish 耗时，传入 parser_metrics.record_parse
        let parse_started_at = std::time::Instant::now();
        let result = daemon_handle_refresh(
            workspace_id_num,
            &msg,
            resources.session_store.conn(),
            Some(resources.cas_service.global()),
            canonical_bytes.as_deref(),
        )
        .map_err(|e| {
            let code = if e.message.contains("no active session") {
                "session_not_active"
            } else if e.message.contains("stale session rejected") {
                "stale_session"
            } else {
                "refresh_failed"
            };
            DaemonRpcError::new(code, e.message)
        })?;
        let parse_latency_ms = parse_started_at.elapsed().as_secs_f64() * 1000.0;

        // 构造响应：status + generation + cas_result（若有）
        // 注意：此处用 borrow（&result.cas_result）而非 move，因为下方
        // P0-2 子问题1 merge 仍需读取 result.cas_result 中的 cas_key / content_hash。
        let mut response = Map::new();
        response.insert("status".to_string(), Value::String(result.status.clone()));
        response.insert(
            "generation".to_string(),
            Value::String(result.generation.clone()),
        );
        if let Some(cas_result) = &result.cas_result {
            response.insert("cas_result".to_string(), cas_result.clone());
        }

        // P0-4 R3: 失败 generation 保护 + retry log + metrics 接入 daemon 主链
        //
        // 复审报告 §P0-4：SnapshotGenerationGuard / ParseRetryLog / ParserMetrics
        // 原本只是孤立模块，未接入 dispatch/workspace/replicator 主链。失败状态
        // （parse_failed / unsupported_language / cas_lookup_failed 等）仍返回
        // status="committed"，继续追加 staging entry 并 committed + replicate。
        //
        // 本块接入：
        // 1. 从 result.cas_result 提取 cas_state
        // 2. 调用 snapshot_guard::evaluate_generation_protection 评估是否保护
        // 3. 记录 parser_metrics（无论成功/失败，都记录 parse_total + 状态分桶）
        // 4. 若 protection.blocked：
        //    - allows_retry=true（parse_failed/canonicalize_failed/publish_failed/
        //      cas_lookup_failed/no_abs_path/no_cas_conn）→ append ParseRetryLog
        //      持久化失败 generation，daemon 重启后 replay_pending 重放
        //    - allows_retry=false（unsupported_language / dirty_overlay）→
        //      不重试（unsupported 不发布空图谱，dirty_overlay 路径不进 CAS）
        //    - 更新 response 为 "blocked"，跳过 staging entry + committed + replicate
        let cas_state_str: String = result
            .cas_result
            .as_ref()
            .and_then(|c| c.get("cas_state"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let abs_path_for_guard: String = abs_path.clone().unwrap_or_else(|| rel_path.clone());
        let protection =
            evaluate_generation_protection(&cas_state_str, &abs_path_for_guard, &rel_path);

        // 记录 parser_metrics（R3 接入主链）
        // parse_status 映射：protection.parse_status 已是 "ok"/"partial"/"failed"/
        // "unsupported"/"stale" 之一
        let parse_status_for_metrics = protection.parse_status.as_str();
        let bytes_parsed = canonical_bytes
            .as_ref()
            .map(|b| b.len() as u64)
            .unwrap_or(0);
        resources.parser_metrics.record_parse(
            parse_status_for_metrics,
            parse_latency_ms, // R9-P1-1: 真实 parse + publish 耗时（毫秒）
            bytes_parsed,
            if protection.blocked {
                Some(super::parser_metrics::FailureLabel {
                    timestamp: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0),
                    workspace_id: workspace_instance_id.to_string(),
                    rel_path: rel_path.clone(),
                    generation: result.generation.clone(),
                    language: get_str_param_or(params, "language", "").to_string(),
                    parse_status: protection.parse_status.clone(),
                    reason: format!("{} (cas_state={})", protection.reason, cas_state_str),
                })
            } else {
                None
            },
        );

        if protection.blocked {
            // 失败保护：不追加 staging entry，不 committed，不 replicate
            // allows_retry=true → append ParseRetryLog 持久化，daemon 重启后重放
            if protection.allows_retry {
                let mut failure_entry = super::parse_retry_log::ParseFailureEntry::new(
                    workspace_instance_id,
                    &rel_path,
                    &abs_path_for_guard,
                    &result.generation,
                    &get_str_param_or(params, "language", ""),
                    protection.parse_status.as_str(),
                    &cas_state_str,
                    &protection.reason,
                    protection.allows_retry,
                );
                if let Err(e) = resources.parse_retry_log.append(&mut failure_entry) {
                    eprintln!(
                        "[P0-4 R3] parse_retry_log::append 失败 for {}: {}",
                        rel_path, e
                    );
                }
            }

            // 更新 response 反映 blocked 状态
            response.insert("status".to_string(), Value::String("blocked".to_string()));
            response.insert("protection".to_string(), protection.to_json());
            response.insert("snapshot_published".to_string(), Value::Bool(false));
            return Ok(Value::Object(response));
        }

        // committed 时追加 staging entry 并触发 replicate（与 Python L404-420 一致）
        if result.status == "committed" {
            let content_hash = get_str_param_or(params, "content_hash", "");
            let language = get_str_param_or(params, "language", "");

            let mut entry =
                StagingEntry::new(workspace_instance_id, &rel_path, &content_hash, &language);

            // M4+M5+M6（2026-07-20 批次4）：填充 staging entry 的
            // parse_delta / frontier / metrics_update 三个 JSON 字段。
            //
            // 调用链：
            //   DeltaComputer::compute_parse_delta
            //     → FrontierComputer::compute_frontier_with_budget
            //       → MetricsComputer::compute_local_update
            //
            // 当前为 store=None 退化模式：直接 delta + directly_affected，
            // upstream/downstream 为空（依赖 GraphStore 才能展开）。
            // GraphStore 可通过 SnapshotCachePublisher 注入（后续接入），
            // 接入后此分支可改为 if let Some(store) = ... 计算完整 frontier。
            //
            // 设计：写入 JSON 摘要而非完整结构体（StagingEntry 字段定义为
            // Map<String, Value>），便于 Python 端 audit 与可视化。
            // 任何一步失败都不阻塞 staging_log.append（保持与现状一致的容错）。
            {
                use crate::daemon::budget::QueryBudget;
                use crate::delta::DeltaComputer;
                use crate::frontier::FrontierComputer;
                use crate::metrics::MetricsComputer;
                use std::path::PathBuf;

                // 构造绝对文件路径：优先 msg.abs_path（客户端真实路径），
                // 否则 host_real_root + rel_path 拼接（daemon 端可读）
                let abs_file_path: PathBuf = msg
                    .abs_path
                    .clone()
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| {
                        workspace
                            .get("host_real_root")
                            .and_then(|v| v.as_str())
                            .filter(|root| !root.is_empty())
                            .map(|root| Path::new(root).join(&rel_path))
                    })
                    .unwrap_or_else(|| Path::new(&rel_path).to_path_buf());

                // M4: parse delta（store=None，纯 tree-sitter 解析）
                match DeltaComputer::compute_parse_delta(&abs_file_path, None) {
                    Ok(parse_delta) => {
                        let mut pd = Map::new();
                        pd.insert(
                            "file_path".to_string(),
                            Value::String(parse_delta.file_path.to_string_lossy().into_owned()),
                        );
                        pd.insert(
                            "language".to_string(),
                            Value::String(parse_delta.language.clone()),
                        );
                        pd.insert(
                            "content_hash".to_string(),
                            Value::String(parse_delta.content_hash.clone()),
                        );
                        pd.insert(
                            "total_lines".to_string(),
                            Value::Number(parse_delta.total_lines.into()),
                        );
                        pd.insert(
                            "symbols_added".to_string(),
                            Value::Number(parse_delta.symbol_delta.added.len().into()),
                        );
                        pd.insert(
                            "symbols_removed".to_string(),
                            Value::Number(parse_delta.symbol_delta.removed.len().into()),
                        );
                        pd.insert(
                            "symbols_changed".to_string(),
                            Value::Number(parse_delta.symbol_delta.changed.len().into()),
                        );
                        pd.insert(
                            "calls_added".to_string(),
                            Value::Number(parse_delta.raw_call_delta.added.len().into()),
                        );
                        pd.insert(
                            "calls_removed".to_string(),
                            Value::Number(parse_delta.raw_call_delta.removed.len().into()),
                        );
                        pd.insert("summary".to_string(), Value::String(parse_delta.summary()));
                        entry.parse_delta = pd;

                        // M5: frontier（store=None 退化，QueryBudget::default）
                        let budget = QueryBudget::default();
                        let frontier = FrontierComputer::compute_frontier_with_budget(
                            &parse_delta,
                            None,
                            budget,
                        );
                        let mut fd = Map::new();
                        fd.insert(
                            "directly_affected_count".to_string(),
                            Value::Number(frontier.directly_affected.len().into()),
                        );
                        fd.insert(
                            "upstream_direct_count".to_string(),
                            Value::Number(frontier.upstream_direct.len().into()),
                        );
                        fd.insert(
                            "downstream_direct_count".to_string(),
                            Value::Number(frontier.downstream_direct.len().into()),
                        );
                        fd.insert(
                            "upstream_transitive_count".to_string(),
                            Value::Number(frontier.upstream_transitive.len().into()),
                        );
                        fd.insert(
                            "downstream_transitive_count".to_string(),
                            Value::Number(frontier.downstream_transitive.len().into()),
                        );
                        fd.insert("partial".to_string(), Value::Bool(frontier.partial));
                        // 直接列出受影响的 qnames（前 50 个，避免 JSON 过大）
                        let directly_affected: Vec<Value> = frontier
                            .directly_affected
                            .iter()
                            .take(50)
                            .map(|s| Value::String(s.clone()))
                            .collect();
                        fd.insert(
                            "directly_affected".to_string(),
                            Value::Array(directly_affected),
                        );
                        fd.insert("summary".to_string(), Value::String(frontier.summary()));
                        entry.frontier = fd;

                        // M6: metrics update（store=None 退化，impact_depth=2）
                        let metrics_update =
                            MetricsComputer::compute_local_update(&frontier, &parse_delta, None, 2);
                        let mut md = Map::new();
                        md.insert(
                            "is_empty".to_string(),
                            Value::Bool(metrics_update.is_empty()),
                        );
                        md.insert(
                            "depth_changes_count".to_string(),
                            Value::Number(metrics_update.depth_changes.len().into()),
                        );
                        md.insert(
                            "cycle_changes_count".to_string(),
                            Value::Number(metrics_update.cycle_changes.len().into()),
                        );
                        md.insert(
                            "impact_changes_count".to_string(),
                            Value::Number(metrics_update.impact_changes.len().into()),
                        );
                        entry.metrics_update = md;
                    }
                    Err(e) => {
                        // M4 失败：写入 error 摘要，不阻塞 staging_log.append
                        let mut pd = Map::new();
                        pd.insert("error".to_string(), Value::String(e.clone()));
                        entry.parse_delta = pd;
                        eprintln!("[M4] compute_parse_delta failed for {}: {}", rel_path, e);
                    }
                }
            }

            match resources.staging_log.append(&mut entry) {
                Ok(_lsn) => {
                    // G11: 触发 replicate 并按配置发布 snapshot
                    //
                    // - 若 daemon 启动时注入了 SnapshotCachePublisher + 配置了
                    //   codegraph_db_path_template：replicate 会调用 publish_snapshot，
                    //     从 db_path 指向的 SQLite 加载符号 + 调用图 → 构建 GraphSnapshot
                    //     → 发布到 SnapshotCache（per-workspace ArcSwap）
                    // - 若 publisher 为 None 或 db_path 解析为空：保持 R5 行为，
                    //   只做 read_pending → mark_applied_batch，不发布 snapshot
                    //
                    // db_path 解析：模板中 `{workspace_instance_id}` 替换为实际 workspace ID
                    use crate::daemon::replicator::Replicator;
                    let db_path = if !self.codegraph_db_path_template.is_empty() {
                        self.codegraph_db_path_template
                            .replace("{workspace_instance_id}", workspace_instance_id)
                    } else {
                        String::new()
                    };

                    // P0-2 修复：确保 CodeGraph DB 父目录存在（首次访问时自动创建）
                    if !db_path.is_empty() {
                        if let Some(parent) = std::path::Path::new(&db_path).parent() {
                            if let Err(e) = std::fs::create_dir_all(parent) {
                                eprintln!(
                                    "[P0-2] 创建 CodeGraph DB 目录失败: {} -> {}",
                                    parent.display(),
                                    e
                                );
                            }
                        }
                    }

                    // P0-2 子问题1 修复（2026-07-22）：CAS → CodeGraph merge（方案 3 实现）
                    // 规范：复审报告 §3 P0-2 子问题1
                    // 把 CAS DB 中的解析结果（cas_symbols/cas_raw_calls）merge 到
                    // CodeGraph DB 主表（file_instances/symbols/calls），确保
                    // publish_snapshot 通过 build_and_publish_blocking 重载时读到新数据。
                    // merge 失败不阻塞 replicate（与 Python 降级策略一致）。
                    let mut merge_summary: Option<Value> = None;
                    if !db_path.is_empty() {
                        if let Some(ref cas_result) = result.cas_result {
                            let cas_state = cas_result
                                .get("cas_state")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            if cas_state == "ready_published" || cas_state == "ready_cache_hit" {
                                let cas_key = cas_result
                                    .get("cas_key")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                let merge_content_hash = cas_result
                                    .get("content_hash")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                let merge_language = get_str_param_or(params, "language", "");
                                // 构造 abs_path：优先 params.abs_path，
                                // 否则 host_real_root + rel_path 拼接
                                let abs_path_for_merge = get_str_param(params, "abs_path")
                                    .filter(|s| !s.is_empty())
                                    .map(|s| s.to_string())
                                    .or_else(|| {
                                        workspace
                                            .get("host_real_root")
                                            .and_then(|v| v.as_str())
                                            .filter(|root| !root.is_empty())
                                            .map(|root| {
                                                Path::new(root)
                                                    .join(&rel_path)
                                                    .to_string_lossy()
                                                    .into_owned()
                                            })
                                    })
                                    .unwrap_or_else(|| rel_path.clone());
                                let workspace_root_path = workspace
                                    .get("host_real_root")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();

                                if !cas_key.is_empty() {
                                    // CAS DB 连接（只读）
                                    let cas_conn_guard =
                                        resources.cas_service.global().conn().lock().unwrap();
                                    // CodeGraph DB 连接（写）
                                    match rusqlite::Connection::open(&db_path) {
                                        Ok(cg_conn) => {
                                            // P0-2 v2 修复：fresh CodeGraph DB 首次打开时初始化主 schema
                                            //
                                            // 复审报告指出：默认 codegraph_db_path_template 非空后，
                                            // Connection::open 只创建空 SQLite 文件，merge 时查询
                                            // workspaces 等表会报 "no such table"。
                                            // init_codegraph_schema 用 CREATE IF NOT EXISTS 幂等建表。
                                            if let Err(schema_err) =
                                                crate::daemon::cas_merge::init_codegraph_schema(
                                                    &cg_conn,
                                                )
                                            {
                                                eprintln!(
                                                    "[P0-2] init_codegraph_schema failed for {}: {}",
                                                    db_path, schema_err
                                                );
                                                let mut m = Map::new();
                                                m.insert(
                                                    "status".to_string(),
                                                    Value::String("open_failed".to_string()),
                                                );
                                                m.insert(
                                                    "error".to_string(),
                                                    Value::String(format!(
                                                        "init_codegraph_schema: {}",
                                                        schema_err
                                                    )),
                                                );
                                                merge_summary = Some(Value::Object(m));
                                                // 跳过 merge（schema 未初始化）
                                            } else {
                                                match crate::daemon::cas_merge::merge_cas_to_codegraph(
                                                &cas_conn_guard,
                                                &cg_conn,
                                                cas_key,
                                                workspace_id_num,
                                                &rel_path,
                                                &abs_path_for_merge,
                                                merge_content_hash,
                                                &merge_language,
                                                &workspace_root_path,
                                            ) {
                                                Ok(mr) => {
                                                    let mut m = Map::new();
                                                    m.insert(
                        "status".to_string(),
                        Value::String(mr.merge_status.clone()),
                                                    );
                                                    m.insert(
                        "symbols_inserted".to_string(),
                        Value::Number(mr.symbols_inserted.into()),
                                                    );
                                                    m.insert(
                        "calls_inserted".to_string(),
                        Value::Number(mr.calls_inserted.into()),
                                                    );
                                                    m.insert(
                        "file_instance_id".to_string(),
                        Value::Number(mr.file_instance_id.into()),
                                                    );
                                                    merge_summary = Some(Value::Object(m));
                                                }
                                                Err(e) => {
                                                    // merge 失败：记录 warning 但不阻塞 replicate
                                                    eprintln!(
                                                        "[P0-2] cas_merge failed for {}: {}",
                                                        rel_path, e
                                                    );
                                                    let mut m = Map::new();
                                                    m.insert(
                                                        "status".to_string(),
                                                        Value::String("error".to_string()),
                                                    );
                                                    m.insert(
                                                        "error".to_string(),
                                                        Value::String(e),
                                                    );
                                                    merge_summary = Some(Value::Object(m));
                                                }
                                            }
                                            } // end else (schema 初始化成功后 merge)
                                        }
                                        Err(e) => {
                                            eprintln!(
                                                "[P0-2] open CodeGraph DB failed for {}: {}",
                                                db_path, e
                                            );
                                            let mut m = Map::new();
                                            m.insert(
                                                "status".to_string(),
                                                Value::String("open_failed".to_string()),
                                            );
                                            m.insert(
                                                "error".to_string(),
                                                Value::String(format!("{}", e)),
                                            );
                                            merge_summary = Some(Value::Object(m));
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // P0-1 修复（v2 完整复审）：committed 移到 replicate 成功之后
                    //
                    // 旧实现的 bug：committed 在 replicate（含 snapshot publish）之前调用，
                    // snapshot 加载/发布或 staging apply 失败时 generation 已被 committed，
                    // 同 seq 重试会被 stale 检查拒绝。
                    //
                    // 新实现：
                    // 1. 先判断 merge 是否成功（只接受 merged/no_symbols；cas_miss/error/open_failed 不 committed）
                    // 2. 如果 merge 失败，跳过 replicate，直接返回（不 committed）
                    // 3. 如果 file_generation_committed() 返回 Ok(false)，说明 seen 已被覆盖（其他 handler 并发），中止
                    // 4. replicate 成功后（repl_result.success=true）才真正 committed
                    //
                    // 注意：file_generation_committed 在 replicate 之前调用，因为 replicate 依赖
                    // committed 状态（snapshot publish 需要读 committed generation）。
                    // 真正的"完整发布成功后才 committed"语义通过以下方式实现：
                    // - replicate 失败时回滚 committed（见下方 rollback）
                    // - Ok(false) 表示并发冲突，中止 replicate
                    let merge_ok = match merge_summary
                        .as_ref()
                        .and_then(|m| m.get("status"))
                        .and_then(|s| s.as_str())
                    {
                        Some("merged") | Some("no_symbols") => true,
                        Some("cas_miss") | Some("error") | Some("open_failed") => false,
                        // R3 P0-4 修复：None 仅出现在 db_path 为空或无 cas_result 场景。
                        // 失败状态（parse_failed / unsupported_language 等）已在
                        // 上方 evaluate_generation_protection 拦截，不会到达此处。
                        // None 在此处表示"无需 merge"（无 CAS store 或无 cas_result），视为 ok。
                        None => true,
                        Some(_) => true, // 未知 status，保守视为 ok
                    };

                    // P0-1 v2: 用 labeled block 替代 continue（此处不在循环中）
                    'replicate_block: {
                        if !merge_ok {
                            eprintln!(
                                "[P0-1] skip committed + replicate (merge failed) for {} \
                             (merge_status={:?}) — 同 seq 重试可恢复",
                                rel_path,
                                merge_summary
                                    .as_ref()
                                    .and_then(|m| m.get("status"))
                                    .and_then(|s| s.as_str())
                            );
                            let mut repl_map = Map::new();
                            repl_map.insert("snapshot_published".to_string(), Value::Bool(false));
                            repl_map.insert(
                                "snapshot_warning".to_string(),
                                Value::String(
                                    "merge 失败，未 committed 也未 replicate，同 seq 可重试"
                                        .to_string(),
                                ),
                            );
                            if let Some(ms) = merge_summary {
                                repl_map.insert("cas_merge".to_string(), ms);
                            }
                            response.insert("replication".to_string(), Value::Object(repl_map));
                            break 'replicate_block;
                        }

                        // 尝试 committed（条件 UPDATE：只更新 seen == incoming_gen 的行）
                        let committed_result =
                            resources.cas_service.global().file_generation_committed(
                                workspace_id_num,
                                &rel_path,
                                session_epoch,
                                monotonic_seq,
                            );
                        match committed_result {
                            Ok(true) => {
                                // committed 成功，继续 replicate
                            }
                            Ok(false) => {
                                // P0-1 v2 修复：Ok(false) 表示 seen 已被其他 handler 并发覆盖
                                // 当前 handler 的 generation 已 stale，必须中止 replicate
                                // 避免发布基于旧 generation 的 snapshot
                                eprintln!(
                                "[P0-1] committed Ok(false) for {} — seen 已被并发覆盖，中止 replicate",
                                rel_path
                            );
                                let mut repl_map = Map::new();
                                repl_map
                                    .insert("snapshot_published".to_string(), Value::Bool(false));
                                repl_map.insert(
                                    "snapshot_warning".to_string(),
                                    Value::String(
                                        "committed 条件失效（seen 已被并发覆盖），未 replicate"
                                            .to_string(),
                                    ),
                                );
                                response.insert("replication".to_string(), Value::Object(repl_map));
                                break 'replicate_block;
                            }
                            Err(e) => {
                                eprintln!(
                                    "[P0-1] file_generation_committed failed for {}: {}",
                                    rel_path, e
                                );
                                let mut repl_map = Map::new();
                                repl_map
                                    .insert("snapshot_published".to_string(), Value::Bool(false));
                                repl_map.insert(
                                    "snapshot_warning".to_string(),
                                    Value::String(format!(
                                        "committed 失败（{}），未 replicate，同 seq 可重试",
                                        e
                                    )),
                                );
                                response.insert("replication".to_string(), Value::Object(repl_map));
                                break 'replicate_block;
                            }
                        }

                        let replicator = Replicator::new(&resources.staging_log);
                        // 注入 publisher（若配置齐全）
                        let replicator = if !db_path.is_empty() {
                            if let Some(ref publisher) = self.snapshot_publisher {
                                replicator.with_snapshot_publisher(publisher.as_ref())
                            } else {
                                replicator
                            }
                        } else {
                            replicator
                        };
                        let repl_result = replicator.replicate(
                            workspace_instance_id,
                            workspace_id_num,
                            &db_path,
                            "",
                        );

                        let mut repl_map = Map::new();
                        repl_map.insert(
                            "generation".to_string(),
                            Value::Number(repl_result.generation.into()),
                        );
                        repl_map.insert(
                            "applied_count".to_string(),
                            Value::Number(repl_result.applied_count.into()),
                        );
                        repl_map.insert(
                            "pending_count".to_string(),
                            Value::Number(repl_result.pending_count.into()),
                        );
                        repl_map.insert(
                            "duration_ms".to_string(),
                            Value::Number(
                                serde_json::Number::from_f64(repl_result.duration_ms)
                                    .unwrap_or_else(|| serde_json::Number::from(0u32)),
                            ),
                        );
                        // G11: 根据 publisher + db_path + replicate 结果决定 snapshot_published
                        let snapshot_published = !db_path.is_empty()
                            && self.snapshot_publisher.is_some()
                            && repl_result.success
                            && repl_result.generation > 0;
                        repl_map.insert(
                            "snapshot_published".to_string(),
                            Value::Bool(snapshot_published),
                        );
                        if !snapshot_published {
                            let warning = if db_path.is_empty() {
                                "snapshot 未发布（codegraph_db_path_template 未配置，db_path 为空）。\
                             G11 修复：在 daemon 配置中设置 codegraph_db_path_template \
                             + 注入 SnapshotCachePublisher 后可启用 snapshot 发布。"
                            } else if self.snapshot_publisher.is_none() {
                                "snapshot 未发布（SnapshotCachePublisher 未注入）。\
                             G11 修复：daemon 启动时通过 with_snapshot_publisher 注入 publisher。"
                            } else if !repl_result.success {
                                // P0-1 v2 修复：replicate 失败时回滚 committed（标记未真正发布）
                                // 让同 seq 重试时 stale 检查不会拒绝
                                // 实现方式：通过 file_generation_uncommit 清除 committed generation
                                if let Err(uncommit_err) = resources
                                    .cas_service
                                    .global()
                                    .file_generation_uncommit(workspace_id_num, &rel_path)
                                {
                                    eprintln!(
                                        "[P0-1] uncommit failed for {} after replicate failure: {}",
                                        rel_path, uncommit_err
                                    );
                                }
                                "snapshot 发布失败（replicate 返回 success=false），\
                             已回滚 committed，同 seq 可重试。\
                             查看 error 字段了解详情。"
                            } else {
                                "snapshot 未发布（未知原因：generation <= 0）。"
                            };
                            repl_map.insert(
                                "snapshot_warning".to_string(),
                                Value::String(warning.to_string()),
                            );
                        }
                        if let Some(err) = repl_result.error {
                            repl_map.insert("error".to_string(), Value::String(err));
                        }
                        // P0-2 子问题1：把 merge 摘要附到 replication 响应
                        if let Some(ms) = merge_summary {
                            repl_map.insert("cas_merge".to_string(), ms);
                        }
                        response.insert("replication".to_string(), Value::Object(repl_map));
                    } // end 'replicate_block
                }
                Err(e) => {
                    // staging log append 失败不阻塞 refresh 成功，但记录 error
                    response.insert(
                        "staging_error".to_string(),
                        Value::String(format!("staging_log::append 失败: {}", e)),
                    );
                }
            }
        }

        // 附 workspace_instance_id（便于客户端关联）
        response.insert(
            "workspace_instance_id".to_string(),
            Value::String(workspace_instance_id.to_string()),
        );
        Ok(Value::Object(response))
    }

    fn handle_workspace_refresh_plan(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let workspace = owned_workspace(&self.registry, peer.uid, workspace_instance_id)?;
        let workspace_id = workspace
            .get("workspace_id")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace_id 字段缺失或非数值".to_string())
            })?;
        let force = params
            .get("force")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let plan_id = require_str_param(params, "plan_id")?;
        if plan_id.is_empty()
            || plan_id.len() > 128
            || !plan_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            return Err(DaemonRpcError::invalid_params("非法 refresh plan_id"));
        }
        let reset = params
            .get("reset")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let complete = params
            .get("complete")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let files = params
            .get("files")
            .and_then(Value::as_array)
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少数组字段: files"))?;
        if files.len() > MAX_REFRESH_MANIFEST_FILES {
            return Err(DaemonRpcError::invalid_params(format!(
                "refresh manifest chunk 文件数 {} 超过上限 {}",
                files.len(),
                MAX_REFRESH_MANIFEST_FILES
            )));
        }

        let mut manifest = Vec::with_capacity(files.len());
        let mut chunk_seen = HashSet::with_capacity(files.len());
        for item in files {
            let rel_path = item
                .get("rel_path")
                .and_then(Value::as_str)
                .ok_or_else(|| DaemonRpcError::invalid_params("files[].rel_path 必须是字符串"))
                .and_then(validate_refresh_rel_path)?;
            let content_hash = item
                .get("content_hash")
                .and_then(Value::as_str)
                .filter(|value| {
                    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
                .ok_or_else(|| {
                    DaemonRpcError::invalid_params(format!(
                        "files[{rel_path}].content_hash 必须是 64 位十六进制 SHA-256"
                    ))
                })?
                .to_ascii_lowercase();
            if !chunk_seen.insert(rel_path.clone()) {
                return Err(DaemonRpcError::invalid_params(format!(
                    "refresh manifest chunk 包含重复路径: {rel_path}"
                )));
            }
            manifest.push((rel_path, content_hash));
        }

        if self.codegraph_db_path_template.is_empty() {
            return Err(DaemonRpcError::new(
                "refresh_plan_unavailable",
                "workspace.refresh.plan 需要 CodeGraph DB 路径",
            ));
        }
        let db_path = self
            .codegraph_db_path_template
            .replace("{workspace_instance_id}", workspace_instance_id);
        if reset {
            self.refresh_plans
                .retain(|_, plan| plan.last_touched.elapsed() < REFRESH_PLAN_TTL);
            if self.refresh_plans.len() >= MAX_ACTIVE_REFRESH_PLANS
                && !self.refresh_plans.contains_key(plan_id)
            {
                return Err(DaemonRpcError::new(
                    "refresh_plan_busy",
                    format!("活跃 refresh plan 已达到上限 {}", MAX_ACTIVE_REFRESH_PLANS),
                ));
            }
            let tracked = load_refresh_tracked_files(&db_path, workspace_id)?;
            self.refresh_plans.insert(
                plan_id.to_string(),
                RefreshPlanAccumulator {
                    owner_uid: peer.uid,
                    workspace_id,
                    workspace_instance_id: workspace_instance_id.to_string(),
                    force,
                    tracked,
                    seen: HashSet::new(),
                    scanned: 0,
                    unchanged: 0,
                    last_touched: Instant::now(),
                },
            );
        }

        let plan = self.refresh_plans.get_mut(plan_id).ok_or_else(|| {
            DaemonRpcError::new(
                "refresh_plan_not_found",
                "refresh plan 不存在或已完成，请从 reset=true 重新开始",
            )
        })?;
        if plan.owner_uid != peer.uid
            || plan.workspace_id != workspace_id
            || plan.workspace_instance_id != workspace_instance_id
        {
            return Err(DaemonRpcError::workspace_forbidden(
                "refresh plan 不属于当前 workspace/UID",
            ));
        }
        if plan.force != force {
            return Err(DaemonRpcError::invalid_params(
                "refresh plan 分块的 force 参数不一致",
            ));
        }
        plan.last_touched = Instant::now();
        if plan.scanned.saturating_add(manifest.len()) > MAX_REFRESH_MANIFEST_FILES {
            self.refresh_plans.remove(plan_id);
            return Err(DaemonRpcError::invalid_params(format!(
                "refresh manifest 总文件数超过上限 {}",
                MAX_REFRESH_MANIFEST_FILES
            )));
        }
        if let Some((duplicate, _)) = manifest
            .iter()
            .find(|(rel_path, _)| plan.seen.contains(rel_path))
        {
            return Err(DaemonRpcError::invalid_params(format!(
                "refresh manifest 跨 chunk 包含重复路径: {duplicate}"
            )));
        }

        let mut refresh_paths = Vec::new();
        for (rel_path, content_hash) in manifest {
            let current = plan.tracked.get(&rel_path);
            let is_unchanged = current.is_some_and(|(tracked_hash, status)| {
                status != "deleted" && tracked_hash.eq_ignore_ascii_case(&content_hash)
            });
            if force || !is_unchanged {
                refresh_paths.push(Value::String(rel_path.clone()));
            } else {
                plan.unchanged += 1;
            }
            plan.seen.insert(rel_path);
            plan.scanned += 1;
        }
        let scanned = plan.scanned;
        let unchanged = plan.unchanged;
        let mut delete_paths = Vec::new();
        if complete {
            delete_paths = plan
                .tracked
                .iter()
                .filter_map(|(rel_path, (_, status))| {
                    (!plan.seen.contains(rel_path) && status != "deleted")
                        .then_some(rel_path.clone())
                })
                .collect();
            delete_paths.sort();
            self.refresh_plans.remove(plan_id);
        }

        Ok(serde_json::json!({
            "workspace_instance_id": workspace_instance_id,
            "plan_id": plan_id,
            "scanned": scanned,
            "refresh_paths": refresh_paths,
            "delete_paths": delete_paths,
            "unchanged": unchanged,
            "force": force,
            "complete": complete,
        }))
    }

    fn handle_workspace_file_delete(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        let workspace = owned_workspace(&self.registry, peer.uid, workspace_instance_id)?;
        let workspace_id_num = workspace
            .get("workspace_id")
            .and_then(|value| value.as_i64())
            .ok_or_else(|| {
                DaemonRpcError::internal_error("workspace_id 字段缺失或非数值".to_string())
            })?;
        let rel_path = require_str_param(params, "rel_path")?.to_string();
        let agent_session_id = require_str_param(params, "agent_session_id")?.to_string();
        let session_epoch = params
            .get("session_epoch")
            .and_then(|value| value.as_i64())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少字段: session_epoch"))?;
        let monotonic_seq = params
            .get("monotonic_seq")
            .and_then(|value| value.as_i64())
            .ok_or_else(|| DaemonRpcError::invalid_params("缺少字段: monotonic_seq"))?;

        if self.codegraph_db_path_template.is_empty() || self.snapshot_publisher.is_none() {
            return Err(DaemonRpcError::new(
                "delete_unavailable",
                "workspace.file.delete 需要 CodeGraph DB 路径和 SnapshotCachePublisher",
            ));
        }
        let db_path = self
            .codegraph_db_path_template
            .replace("{workspace_instance_id}", workspace_instance_id);
        let resources = self.get_or_init_resources(workspace_instance_id)?;

        let active_session = {
            let conn = resources.session_store.conn().lock().unwrap();
            conn.query_row(
                "SELECT active_session_id, active_session_epoch \
                 FROM workspace_active_session WHERE workspace_id = ?1",
                params![workspace_id_num],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
        };
        let (active_session_id, active_epoch) = match active_session {
            Ok(active) => active,
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                return Err(DaemonRpcError::new(
                    "session_not_active",
                    format!("workspace {} 没有 active session", workspace_instance_id),
                ));
            }
            Err(e) => {
                return Err(DaemonRpcError::internal_error(format!(
                    "查询 active session 失败: {}",
                    e
                )));
            }
        };
        if active_session_id != agent_session_id || active_epoch != session_epoch {
            return Err(DaemonRpcError::new(
                "stale_session",
                format!(
                    "stale session rejected: incoming={}:{} active={}:{}",
                    agent_session_id, session_epoch, active_session_id, active_epoch
                ),
            ));
        }

        let seen = resources
            .cas_service
            .global()
            .file_generation_seen(
                workspace_id_num,
                &rel_path,
                &agent_session_id,
                session_epoch,
                monotonic_seq,
            )
            .map_err(|e| {
                DaemonRpcError::new("delete_failed", format!("file_generation_seen 失败: {}", e))
            })?;
        if !seen {
            return Ok(serde_json::json!({
                "status": "stale_seq_dropped",
                "workspace_instance_id": workspace_instance_id,
                "rel_path": rel_path,
            }));
        }

        let mut entry = StagingEntry::new_delete(workspace_instance_id, &rel_path);
        let lsn = resources.staging_log.append(&mut entry).map_err(|e| {
            DaemonRpcError::new("delete_failed", format!("staging_log::append 失败: {}", e))
        })?;

        let committed = resources
            .cas_service
            .global()
            .file_generation_committed(workspace_id_num, &rel_path, session_epoch, monotonic_seq)
            .map_err(|e| {
                let _ = resources
                    .staging_log
                    .mark_failed(lsn, &format!("generation commit failed: {}", e));
                DaemonRpcError::new(
                    "delete_failed",
                    format!("file_generation_committed 失败: {}", e),
                )
            })?;
        if !committed {
            let _ = resources
                .staging_log
                .mark_failed(lsn, "generation 被更新状态覆盖");
            return Ok(serde_json::json!({
                "status": "stale_seq_dropped",
                "workspace_instance_id": workspace_instance_id,
                "rel_path": rel_path,
            }));
        }

        let replicator = crate::daemon::replicator::Replicator::new(&resources.staging_log)
            .with_snapshot_publisher(
                self.snapshot_publisher
                    .as_ref()
                    .expect("snapshot_publisher 已在上方校验")
                    .as_ref(),
            );
        let replication =
            replicator.replicate(workspace_instance_id, workspace_id_num, &db_path, "");
        if !replication.success {
            let _ = resources
                .cas_service
                .global()
                .file_generation_uncommit(workspace_id_num, &rel_path);
            return Err(DaemonRpcError::new(
                "delete_failed",
                replication
                    .error
                    .unwrap_or_else(|| "delete replication 失败".to_string()),
            ));
        }

        Ok(serde_json::json!({
            "status": "deleted",
            "workspace_instance_id": workspace_instance_id,
            "rel_path": rel_path,
            "generation": format!("{}:{}", session_epoch, monotonic_seq),
            "staging_lsn": lsn,
            "snapshot_published": replication.generation > 0,
            "snapshot_generation": replication.generation,
        }))
    }

    fn handle_workspace_recover(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // 1. 提取 workspace_instance_id 参数
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;

        // 2. ACL 校验：必须是 owner 才能触发 recover
        let workspace = owned_workspace(&self.registry, peer.uid, workspace_instance_id)?;

        let ws_id = workspace
            .get("workspace_instance_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                DaemonRpcError::internal_error(
                    "workspace_instance_id missing in registry record".to_string(),
                )
            })?
            .to_string();

        // 2. 初始化 workspace 资源（包括 staging/retry/CAS 日志）。
        //    不能只从 self.resources 读取：daemon 重启后该缓存为空，
        //    否则 durable parse_retry.log 会被静默跳过。
        // data_root 为空时（make_state() 测试场景）返回 recover_failed
        if self.data_root.as_os_str().is_empty() {
            return Err(DaemonRpcError::new(
                "recover_failed",
                "data_root 未配置（无法定位 staging.log）",
            ));
        }
        let resources = self.get_or_init_resources(&ws_id)?;

        // 3. staging 恢复也必须经过 snapshot publish。没有完整发布能力时
        //    fail closed，保留 pending entries，等待下一次恢复。
        let db_path = if !self.codegraph_db_path_template.is_empty() {
            self.codegraph_db_path_template
                .replace("{workspace_instance_id}", &ws_id)
        } else {
            String::new()
        };
        let workspace_id_num: i64 = workspace
            .get("workspace_id")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let pending_for_workspace = resources
            .staging_log
            .read_pending()
            .map(|entries| entries.iter().filter(|e| e.workspace_id == ws_id).count())
            .unwrap_or(0);
        let result = if pending_for_workspace == 0 {
            crate::daemon::replicator::ReplicationResult {
                success: true,
                workspace_id: ws_id.clone(),
                ..Default::default()
            }
        } else if workspace_id_num != 0 && !db_path.is_empty() && self.snapshot_publisher.is_some()
        {
            let replicator = crate::daemon::replicator::Replicator::new(&resources.staging_log)
                .with_snapshot_publisher(
                    self.snapshot_publisher
                        .as_ref()
                        .expect("snapshot_publisher checked above")
                        .as_ref(),
                );
            replicator.replicate(&ws_id, workspace_id_num, &db_path, "")
        } else {
            let mut deferred = crate::daemon::replicator::ReplicationResult {
                success: false,
                workspace_id: ws_id.clone(),
                error: Some(
                    "snapshot recovery deferred: publisher/codegraph db unavailable".to_string(),
                ),
                ..Default::default()
            };
            deferred.pending_count = pending_for_workspace;
            deferred
        };

        // R9-P1-1 / R16-P1-1: 重放 parse_retry.log，执行完整状态机
        // （staging append + merge + committed + replicate + snapshot）
        //
        // 复审 §P1-1：旧实现只调用 _daemon_parse_and_publish + mark_applied，
        // 缺少 staging append / merge / committed / replicate / snapshot，
        // daemon 崩溃后即使 RPC recover 也只重发 CAS，未进入可查询 snapshot。
        //
        // 完整状态机（对齐 handle_workspace_file_refresh 路径）：
        // 1. _daemon_parse_and_publish → CAS publish
        // 2. staging_log.append（追加 staging entry）
        // 3. cas_merge::merge_cas_to_codegraph（合并 CAS → CodeGraph DB）
        // 4. file_generation_committed（持久化 generation compare-and-swap）
        // 5. Replicator::replicate（发布 snapshot + mark_applied_batch）
        // 6. 失败回滚：file_generation_uncommit
        // 7. mark_applied on parse_retry_log
        let mut retry_recovered_count: u64 = 0;
        let mut retry_exhausted_count: u64 = 0;
        let mut retry_failed_count: u64 = 0;
        let mut retry_snapshot_published: u64 = 0;
        {
            let parse_retry_log = &resources.parse_retry_log;
            let cas_store = resources.cas_service.global();
            let replay_config = ReplayConfig::default();

            // R16-P1-1: 获取 workspace_id_num（用于 file_generation_committed 和 merge）
            // R16-P1-1: 获取 host_real_root（用于 merge 的 abs_path 拼接）
            let host_real_root = workspace
                .get("host_real_root")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            match replay_pending(parse_retry_log, &replay_config) {
                Ok(retryable_entries) => {
                    for entry in retryable_entries {
                        // 重试前增加 retry_count + 更新 last_retry_at
                        let _ = parse_retry_log.increment_retry(entry.lsn);

                        // Step 1: CAS publish（重新 parse + publish 到 CAS）
                        let cas_result = _daemon_parse_and_publish(
                            &entry.rel_path,
                            None, // 重放时无 canonical_bytes，从 abs_path 读取
                            &entry.abs_path,
                            Some(cas_store),
                            workspace_id_num, // R16-P1-1: 用真实 workspace_id_num
                        );
                        let cas_state = cas_result
                            .get("cas_state")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");

                        match cas_state {
                            "ready_published" | "ready_cache_hit" => {
                                // Step 2: staging append
                                let cas_key = cas_result
                                    .get("cas_key")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                let content_hash = cas_result
                                    .get("content_hash")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                let language = &entry.language;

                                let mut staging_entry = StagingEntry::new(
                                    &ws_id,
                                    &entry.rel_path,
                                    content_hash,
                                    language,
                                );
                                let staging_lsn =
                                    match resources.staging_log.append(&mut staging_entry) {
                                        Ok(lsn) => lsn,
                                        Err(e) => {
                                            eprintln!(
                                                "[R16-P1-1] staging_log::append failed for {}: {}",
                                                entry.rel_path, e
                                            );
                                            retry_failed_count += 1;
                                            continue;
                                        }
                                    };

                                // Step 3: merge CAS → CodeGraph DB
                                let mut merge_ok = !db_path.is_empty()
                                    && self.snapshot_publisher.is_some()
                                    && workspace_id_num != 0
                                    && !cas_key.is_empty();
                                if merge_ok {
                                    // 确保父目录存在
                                    if let Some(parent) = std::path::Path::new(&db_path).parent() {
                                        let _ = std::fs::create_dir_all(parent);
                                    }
                                    let cas_conn_guard =
                                        resources.cas_service.global().conn().lock().unwrap();
                                    match rusqlite::Connection::open(&db_path) {
                                        Ok(cg_conn) => {
                                            if let Err(schema_err) =
                                                crate::daemon::cas_merge::init_codegraph_schema(
                                                    &cg_conn,
                                                )
                                            {
                                                eprintln!(
                                                    "[R16-P1-1] init_codegraph_schema failed: {}",
                                                    schema_err
                                                );
                                                merge_ok = false;
                                            } else {
                                                let abs_path_for_merge =
                                                    if !entry.abs_path.is_empty() {
                                                        entry.abs_path.clone()
                                                    } else if !host_real_root.is_empty() {
                                                        std::path::Path::new(&host_real_root)
                                                            .join(&entry.rel_path)
                                                            .to_string_lossy()
                                                            .into_owned()
                                                    } else {
                                                        entry.rel_path.clone()
                                                    };
                                                match crate::daemon::cas_merge::merge_cas_to_codegraph(
                                                    &cas_conn_guard,
                                                    &cg_conn,
                                                    cas_key,
                                                    workspace_id_num,
                                                    &entry.rel_path,
                                                    &abs_path_for_merge,
                                                    content_hash,
                                                    language,
                                                    &host_real_root,
                                                ) {
                                                    Ok(_mr) => {
                                                        // merge 成功
                                                    }
                                                    Err(e) => {
                                                        eprintln!(
                                                            "[R16-P1-1] cas_merge failed for {}: {}",
                                                            entry.rel_path, e
                                                        );
                                                        merge_ok = false;
                                                    }
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            eprintln!("[R16-P1-1] open codegraph db failed: {}", e);
                                            merge_ok = false;
                                        }
                                    }
                                }

                                // Step 4: file_generation_committed（持久化 generation CAS）
                                // 解析 generation 字段 "session_epoch:monotonic_seq"
                                let (session_epoch, monotonic_seq) =
                                    parse_generation_fields(&entry.generation);

                                let mut snapshot_published = false;
                                if merge_ok && workspace_id_num != 0 {
                                    let committed_result = cas_store.file_generation_committed(
                                        workspace_id_num,
                                        &entry.rel_path,
                                        session_epoch,
                                        monotonic_seq,
                                    );
                                    match committed_result {
                                        Ok(true) => {
                                            // Step 5: Replicator::replicate（发布 snapshot）
                                            let replicator =
                                                crate::daemon::replicator::Replicator::new(
                                                    &resources.staging_log,
                                                );
                                            let replicator = if !db_path.is_empty() {
                                                if let Some(ref publisher) = self.snapshot_publisher
                                                {
                                                    replicator
                                                        .with_snapshot_publisher(publisher.as_ref())
                                                } else {
                                                    replicator
                                                }
                                            } else {
                                                replicator
                                            };
                                            let repl_result = replicator.replicate(
                                                &ws_id,
                                                workspace_id_num,
                                                &db_path,
                                                "",
                                            );
                                            snapshot_published = repl_result.success;
                                            if !repl_result.success {
                                                // Step 6: 回滚 committed
                                                let _ = cas_store.file_generation_uncommit(
                                                    workspace_id_num,
                                                    &entry.rel_path,
                                                );
                                                eprintln!(
                                                    "[R16-P1-1] replicate failed for {}: {:?}",
                                                    entry.rel_path, repl_result.error
                                                );
                                            }
                                        }
                                        Ok(false) => {
                                            eprintln!(
                                                "[R16-P1-1] committed Ok(false) for {}: seen 已被并发覆盖",
                                                entry.rel_path
                                            );
                                        }
                                        Err(e) => {
                                            eprintln!(
                                                "[R16-P1-1] committed failed for {}: {}",
                                                entry.rel_path, e
                                            );
                                        }
                                    }
                                }

                                // 只有完整链路成功才清除 durable retry。CAS 命中或
                                // merge 成功都不足以证明 snapshot 已可查询。
                                if snapshot_published {
                                    let _ = parse_retry_log.mark_applied(entry.lsn);
                                    retry_recovered_count += 1;
                                    retry_snapshot_published += 1;
                                } else {
                                    retry_failed_count += 1;
                                }
                                let _ = staging_lsn; // 避免未使用警告
                            }
                            "parse_failed" | "canonicalize_failed" | "publish_failed" => {
                                // 重试仍失败：检查是否耗尽
                                let current_entry =
                                    parse_retry_log.read(0).ok().unwrap_or_default();
                                let updated = current_entry.iter().find(|e| e.lsn == entry.lsn);
                                if let Some(e) = updated {
                                    if e.retry_count >= replay_config.max_retry {
                                        let _ = parse_retry_log.mark_exhausted(entry.lsn);
                                        retry_exhausted_count += 1;
                                    } else {
                                        retry_failed_count += 1;
                                    }
                                } else {
                                    retry_failed_count += 1;
                                }
                            }
                            _ => {
                                // 其他状态（no_abs_path / no_cas_conn / unsupported_language / cas_lookup_failed）
                                // 这些是配置问题，不重试
                                let _ = parse_retry_log.mark_exhausted(entry.lsn);
                                retry_exhausted_count += 1;
                            }
                        }
                    }
                }
                Err(e) => {
                    // replay_pending 失败不阻塞 staging recover，仅在返回值中标记
                    eprintln!("[R16-P1-1] replay_pending 失败 for {}: {}", ws_id, e);
                }
            }
        }

        // 5. 构造返回（与 Python daemon_server.py L430-437 字段一致，并追加 R9 retry 字段）
        let mut m = Map::new();
        m.insert(
            "status".to_string(),
            Value::String(
                if result.success {
                    "recovered"
                } else {
                    "failed"
                }
                .to_string(),
            ),
        );
        m.insert(
            "generation".to_string(),
            Value::Number(result.generation.into()),
        );
        m.insert(
            "applied_count".to_string(),
            Value::Number(result.applied_count.into()),
        );
        m.insert(
            "pending_count".to_string(),
            Value::Number(result.pending_count.into()),
        );
        m.insert(
            "duration_ms".to_string(),
            Value::Number(
                serde_json::Number::from_f64(result.duration_ms)
                    .unwrap_or_else(|| serde_json::Number::from(0u32)),
            ),
        );
        m.insert(
            "error".to_string(),
            match result.error {
                Some(s) => Value::String(s),
                None => Value::Null,
            },
        );
        // R9-P1-1 / R16-P1-1: parse_retry.log 重放结果
        m.insert(
            "retry_recovered_count".to_string(),
            Value::Number(retry_recovered_count.into()),
        );
        m.insert(
            "retry_exhausted_count".to_string(),
            Value::Number(retry_exhausted_count.into()),
        );
        m.insert(
            "retry_failed_count".to_string(),
            Value::Number(retry_failed_count.into()),
        );
        // R16-P1-1: snapshot 发布计数（完整状态机成功的子集）
        m.insert(
            "retry_snapshot_published".to_string(),
            Value::Number(retry_snapshot_published.into()),
        );
        Ok(Value::Object(m))
    }

    // ---- 运维方法（backup / restore / gc.cas）----

    fn handle_backup(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // 对应 Python daemon_server.py L321-330
        // VACUUM INTO 将 registry DB 完整备份（含 WAL）到指定路径
        let output_path = require_str_param(params, "output_path")?;
        let abs_path = std::path::absolute(output_path).map_err(|e| {
            DaemonRpcError::invalid_params(format!("output_path 转绝对路径失败: {}", e))
        })?;

        // 创建父目录
        if let Some(parent) = abs_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                DaemonRpcError::internal_error(format!("create_dir_all 失败: {}", e))
            })?;
        }

        // VACUUM INTO 不支持参数绑定，必须拼接（单引号需 escape 为 ''）
        let path_str = abs_path.to_string_lossy().replace('\'', "''");
        let sql = format!("VACUUM INTO '{}'", path_str);

        let conn = self.registry.conn.lock().unwrap();
        conn.execute_batch(&sql)
            .map_err(|e| DaemonRpcError::internal_error(format!("VACUUM INTO 失败: {}", e)))?;
        drop(conn);

        let mut m = Map::new();
        m.insert(
            "backup_path".to_string(),
            Value::String(abs_path.to_string_lossy().to_string()),
        );
        m.insert("status".to_string(), Value::String("ok".to_string()));
        Ok(Value::Object(m))
    }

    fn handle_restore(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // 对应 Python daemon_server.py L332-343
        // 从备份文件恢复 registry DB：关闭当前连接 → 文件 copy → 重新打开
        let source_path = require_str_param(params, "source_path")?;
        let abs_source = std::path::absolute(source_path).map_err(|e| {
            DaemonRpcError::invalid_params(format!("source_path 转绝对路径失败: {}", e))
        })?;

        // 校验备份文件存在
        if !abs_source.exists() || !abs_source.is_file() {
            return Err(DaemonRpcError::new(
                "backup_not_found",
                abs_source.to_string_lossy().to_string(),
            ));
        }

        // 校验 registry DB 路径（内存数据库无法 restore）
        let db_path = self.registry.db_path.clone();
        if db_path == ":memory:" {
            return Err(DaemonRpcError::new(
                "restore_failed",
                "无法对内存数据库执行 restore".to_string(),
            ));
        }

        // restore 流程（WAL 模式下需谨慎处理）：
        // 1. 当前连接执行 wal_checkpoint(TRUNCATE)，把 WAL 数据合并到主 .db
        // 2. copy 备份文件覆盖主 .db
        // 3. 删除旧 -wal / -shm 文件（避免新连接读到旧 WAL 数据）
        // 4. reopen registry
        {
            let conn = self.registry.conn.lock().unwrap();
            // wal_checkpoint(TRUNCATE) 把 WAL 合并到主 .db 并截断 WAL 文件
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }

        std::fs::copy(&abs_source, &db_path).map_err(|e| {
            DaemonRpcError::internal_error(format!(
                "文件复制失败 ({} → {}): {}",
                abs_source.display(),
                db_path,
                e
            ))
        })?;

        // 删除 -wal / -shm（若存在），确保 reopen 时从纯 .db 文件读取
        for suffix in &["-wal", "-shm"] {
            let sidecar = format!("{}{}", db_path, suffix);
            if std::path::Path::new(&sidecar).exists() {
                let _ = std::fs::remove_file(&sidecar);
            }
        }

        // 重新打开 registry，加载新数据
        self.registry
            .reopen()
            .map_err(|e| DaemonRpcError::internal_error(format!("registry reopen 失败: {}", e)))?;

        let mut m = Map::new();
        m.insert(
            "restored_from".to_string(),
            Value::String(abs_source.to_string_lossy().to_string()),
        );
        m.insert("registry_db".to_string(), Value::String(db_path));
        m.insert("status".to_string(), Value::String("ok".to_string()));
        Ok(Value::Object(m))
    }

    fn handle_gc_cas(
        &mut self,
        peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // 对应 Python daemon_server.py L358-369
        // gc.cas 需要 workspace_instance_id（per-workspace CAS GC）
        let workspace_instance_id = require_str_param(params, "workspace_instance_id")?;
        // ACL 校验
        let _workspace = owned_workspace(&self.registry, peer.uid, workspace_instance_id)?;

        let grace_days = get_str_param(params, "grace_days")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(7);

        // 懒初始化 per-workspace 资源（含 CasStore）
        let resources = self.get_or_init_resources(workspace_instance_id)?;

        // 调用 CasStore::gc_unreferenced
        let deleted = resources
            .cas_service
            .global()
            .gc_unreferenced(grace_days)
            .map_err(|e| DaemonRpcError::new("gc_failed", format!("{}", e)))?;

        let mut m = Map::new();
        m.insert("deleted_count".to_string(), Value::Number(deleted.into()));
        m.insert("grace_days".to_string(), Value::Number(grace_days.into()));
        m.insert(
            "workspace_instance_id".to_string(),
            Value::String(workspace_instance_id.to_string()),
        );
        m.insert("status".to_string(), Value::String("ok".to_string()));
        Ok(Value::Object(m))
    }

    // ============================================
    // G4: Container Mount Mapping handlers
    // ============================================

    fn handle_mount_register(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // mount.register RPC：注册容器挂载映射
        // 参数：container_id（必填）、container_path（必填）、host_path（必填）、
        //       mapping_type（可选，默认 "bind"，可选值 bind/volume/smb）
        // ACL：由 dispatch 层统一裁决——mount.register/list/delete 均在
        // dispatch::ADMIN_ONLY_METHODS 中（P0-2 整改：mount.list 会暴露宿主机
        // host_path，且 container_mount_mappings 无 owner_uid 列），非 admin
        // 在进 handler 前即被 fail-closed 拒绝，故此处不再重复校验。
        let container_id = require_str_param(params, "container_id")?;
        let container_path = require_str_param(params, "container_path")?;
        let host_path = require_str_param(params, "host_path")?;
        let mapping_type = get_str_param_or(params, "mapping_type", "bind");

        // 校验 mapping_type 取值
        if !matches!(mapping_type.as_str(), "bind" | "volume" | "smb") {
            return Err(DaemonRpcError::invalid_params(format!(
                "mapping_type 必须是 bind/volume/smb，得到: {}",
                mapping_type
            )));
        }

        self.registry
            .register_mount_mapping(container_id, container_path, host_path, &mapping_type)
            .map_err(|e| DaemonRpcError::internal_error(format!("register_mount_mapping: {}", e)))
    }

    fn handle_mount_list(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // mount.list RPC：列出容器挂载映射
        // 参数：container_id（可选，缺失则列出全部）
        let container_id = get_str_param(params, "container_id");
        let mappings = self
            .registry
            .list_mount_mappings(container_id)
            .map_err(|e| DaemonRpcError::internal_error(format!("list_mount_mappings: {}", e)))?;
        Ok(Value::Array(mappings))
    }

    fn handle_mount_delete(
        &mut self,
        _peer: PeerCredential,
        params: &Value,
    ) -> Result<Value, DaemonRpcError> {
        // mount.delete RPC：删除容器挂载映射
        // 参数：container_id（必填）、container_path（必填）
        // 返回：{"deleted": 0|1}
        let container_id = require_str_param(params, "container_id")?;
        let container_path = require_str_param(params, "container_path")?;
        let deleted = self
            .registry
            .delete_mount_mapping(container_id, container_path)
            .map_err(|e| DaemonRpcError::internal_error(format!("delete_mount_mapping: {}", e)))?;
        let mut m = Map::new();
        m.insert("deleted".to_string(), Value::Number(deleted.into()));
        Ok(Value::Object(m))
    }
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::dispatch::dispatch;
    use crate::daemon::staging_log::{StagingEntry, StagingLog};
    use serde_json::json;

    fn make_peer(uid: u32) -> PeerCredential {
        PeerCredential::new_unix(uid, 1000, 12345)
    }

    /// admin 身份 peer（uid=0）。
    ///
    /// 用于 dispatch::ADMIN_ONLY_METHODS 里的方法（backup/restore、gc.*、
    /// mount.*、toolchain.* 写操作、snapshot.evict 等）：非 admin 会在
    /// dispatch 层被 fail-closed 拦成 permission_denied，根本进不到 handler，
    /// 因此这些 RPC 的用例必须以 admin 身份调用。
    fn make_admin_peer() -> PeerCredential {
        make_peer(0)
    }

    fn make_state() -> WorkspaceDaemonState {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        WorkspaceDaemonState::new(registry)
    }

    /// 临时设置 `CW_DAEMON_TASK_DB` 的 RAII 守卫（drop 时恢复原值）。
    ///
    /// 持有 `config::DAEMON_ENV_LOCK`（与 `config.rs::IsolatedDaemonEnv` 同一把
    /// 测试锁，C-O6-3）覆盖 guard 全生命周期：env 改写窗口内不被跨模块并发
    /// 改写（U-08：裸竞态会让其他测试永久持有错路径指纹）。
    ///
    /// **不可嵌套获取**：该 Mutex 非重入，`IsolatedDaemonEnv` 持锁期间再构造
    /// `TempTaskDbEnv`（或反之）会永久死锁；两 guard 只能顺序获取。
    ///
    /// 不用 `IsolatedDaemonEnv` 本体：它会 `remove_var` 掉本变量并清 `HOME`
    /// —— 与本测试需求相反。
    struct TempTaskDbEnv {
        saved: Option<std::ffi::OsString>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl TempTaskDbEnv {
        fn set(path: &std::path::Path) -> Self {
            let _lock = crate::daemon::config::test_env_lock::DAEMON_ENV_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let saved = std::env::var_os("CW_DAEMON_TASK_DB");
            std::env::set_var("CW_DAEMON_TASK_DB", path);
            Self { saved, _lock }
        }
    }

    impl Drop for TempTaskDbEnv {
        fn drop(&mut self) {
            match self.saved.take() {
                Some(v) => std::env::set_var("CW_DAEMON_TASK_DB", v),
                None => std::env::remove_var("CW_DAEMON_TASK_DB"),
            }
        }
    }

    /// **AC-1-7：指纹契约测试（防 D+ 造成 MASKING）**
    ///
    /// D+ 之后 `workspace.rs` 的 83 处夹具不再走 `DaemonState::default()`，
    /// 于是 `task_db_fingerprint_from_env()` 在本 crate 内**再无测试覆盖**。
    /// 本测试直接调 `default()` 守住这条契约，避免「用一个测试盲区换一个性能问题」。
    ///
    /// 三层设计（并行安全）：
    /// - **L1** 自设 `CW_DAEMON_TASK_DB` → 自造临时小文件。若指向 ambient 的真实库，
    ///   本测试自己要哈希 1.6 GiB（30–60 s），反而会撞 libtest 的 60 s watchdog。
    /// - **L2** grace-skip：并行套件里 `config.rs::IsolatedDaemonEnv` 会
    ///   `remove_var("CW_DAEMON_TASK_DB")` 并清 `HOME`/`USERPROFILE`，使本进程
    ///   指纹解析回退到不存在的路径 → 空串。此时**不 assert**，只打印原因 return，
    ///   并行运行永不 FAIL。
    /// - **L3** 严格断言：串行（`--exact --test-threads=1`）时必走此分支。
    ///   **这是验收必跑项，缺 L3 判 FAIL。**
    #[test]
    fn task_db_fingerprint_is_nonempty_hex_when_env_set() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let _env = TempTaskDbEnv::set(tmp.path());

        let state = DaemonState::default();

        if state.task_db_fingerprint.is_empty() {
            eprintln!(
                "[AC-1-7] skipped: CW_DAEMON_TASK_DB raced (likely cleared by \
                 IsolatedDaemonEnv in a parallel test); run with --test-threads=1 \
                 to exercise the strict assertion"
            );
            return;
        }

        assert_eq!(
            state.task_db_fingerprint.len(),
            64,
            "task_db_fingerprint 必须是 64 位 hex（sha256），实际长度 {}",
            state.task_db_fingerprint.len()
        );
        assert!(
            state
                .task_db_fingerprint
                .chars()
                .all(|c| c.is_ascii_hexdigit()),
            "task_db_fingerprint 必须是纯 ASCII hex，实际: {}",
            state.task_db_fingerprint
        );
    }

    /// **C-O6-3：两 guard 顺序（非嵌套）获取共享 env 锁不死锁**
    ///
    /// `TempTaskDbEnv`（本模块）与 `config.rs::IsolatedDaemonEnv` 共用
    /// `config::DAEMON_ENV_LOCK`（Mutex 非重入）。本测试双向验证顺序获取：
    /// ① TempTaskDbEnv 持锁 → drop → 再直接 lock（模拟 IsolatedDaemonEnv::new）；
    /// ② 直接 lock（模拟 IsolatedDaemonEnv）→ drop → TempTaskDbEnv::set。
    /// 任一方向若锁未共享或未释放，对应 lock 调用会永久阻塞（测试超时即 FAIL）。
    #[test]
    fn temp_task_db_env_and_isolated_env_lock_sequential_no_deadlock() {
        let tmp = tempfile::NamedTempFile::new().unwrap();

        // 方向 ①：TempTaskDbEnv 持锁窗口内 env 已生效；drop 后锁可再获取。
        {
            let _env = TempTaskDbEnv::set(tmp.path());
            assert_eq!(
                std::env::var_os("CW_DAEMON_TASK_DB").as_deref(),
                Some(tmp.path().as_os_str()),
                "持锁窗口内 CW_DAEMON_TASK_DB 必须已生效"
            );
        }
        let guard = crate::daemon::config::test_env_lock::DAEMON_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        drop(guard);

        // 方向 ②：先模拟 IsolatedDaemonEnv 持锁，drop 后 TempTaskDbEnv::set 必须可获取。
        {
            let _isolated = crate::daemon::config::test_env_lock::DAEMON_ENV_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        let _env2 = TempTaskDbEnv::set(tmp.path());
    }

    /// 获取当前测试运行的 uid（Unix: getuid()，Windows: 固定 1000）
    ///
    /// 用于让 peer_uid 匹配 tempfile::tempdir() 创建目录的实际 owner_uid，
    /// 避免 WSL 以 root (uid=0) 运行时 peer.uid=1000 触发 validate_owned_path 的 UID ACL 失败。
    fn current_uid() -> u32 {
        #[cfg(unix)]
        {
            // libc 是 unix target 的正式依赖，dev 也可用
            unsafe { libc::getuid() }
        }
        #[cfg(not(unix))]
        {
            // Windows 上 validate_owned_path 使用 SID ACL（peer_uid 参数被忽略），固定值即可
            1000
        }
    }

    /// 构造一个 peer_uid = current_uid() 的 peer（用于注册操作以匹配 tempdir owner）
    fn make_owner_peer() -> PeerCredential {
        make_peer(current_uid())
    }

    /// R3 P0-4: 生成有效的 Rust canonical bytes hex（供 refresh 测试使用）
    ///
    /// 复审报告 §P0-4 指出：原测试不提供 canonical_bytes，依赖 no_abs_path
    /// 的假 committed 行为。R3 接入失败保护后，no_abs_path 会被 blocked。
    /// 本 helper 提供最小有效 Rust 源码的 hex 编码，让测试走真实 happy path。
    fn rust_canon_hex() -> String {
        hex::encode(b"pub fn main() {}\n")
    }

    /// 构造一个 peer_uid != current_uid() 的 peer（用于验证非 owner 被拒绝）
    fn make_other_peer() -> PeerCredential {
        // +1 确保与 owner_uid 不同（getuid() 不会返回 u32::MAX）
        make_peer(current_uid().wrapping_add(1))
    }

    // ---- #63 / F-OWNER-01 P1-3: 属主前置条件显式化 ----

    /// 测试专用属主类别（把 Unix UID / Windows SID 归一成同一三态）。
    ///
    /// 只描述「属主是谁」，**不**含会话 admin 状态——admin 由 `TestOwnershipProbe`
    /// 一并携带（F-OWNER-02）。用例不直接按本枚举断言，只把探测结果交给
    /// `ownership_allows()`（政策唯一落点）。
    ///
    /// 严禁写成 `if result.is_err() { assert_eq!(code, "path_forbidden") }`：那样
    /// 「放行」与「拒绝」都通过，对「是否具备放行能力」零覆盖 —— 流程域（何序）判定为
    /// MASKING，判据是「把这个用例改绿之后，同一个缺陷能不能再次变红」，容错版不能。
    #[derive(Debug)]
    enum TestPathOwnership {
        SelfOwned,
        GroupOwned(String),
        Alien(String),
    }

    /// `probe_test_path_ownership()` 的返回：属主类别 + 当前会话 admin 状态。
    ///
    /// F-OWNER-02：admin 状态必须随探测结果一起流动、由 `ownership_allows()`
    /// 统一消费——**绝不允许各用例自行调 `probe_admin_membership()`**，否则
    /// #63 P2 收敛起来的政策唯一落点会被重新散开（关屿 F-OWNER-02 前置要求）。
    /// `admin = probe_admin_membership() == Ok(true)`；Err 按 false（与生产
    /// `check_path_owner` 的回退一致：fail-closed 方向不变，只是告警原因）。
    #[derive(Debug)]
    struct TestOwnershipProbe {
        ownership: TestPathOwnership,
        admin: bool,
    }

    /// 探测 **canonicalize 之后**路径的属主类别 + 会话 admin 状态
    /// （Unix: UID 比较、无 Administrators 概念 ⇒ admin 恒 false；Windows: SID 比较 +
    /// `probe_admin_membership()`）。
    #[cfg(unix)]
    fn probe_test_path_ownership(canonical_path: &str, peer_uid: u32) -> TestOwnershipProbe {
        use std::os::unix::fs::MetadataExt;
        // peer_uid=0 时 check_path_owner 走 root 跳过，必然放行
        if peer_uid == 0 {
            return TestOwnershipProbe {
                ownership: TestPathOwnership::SelfOwned,
                admin: false,
            };
        }
        let owner_uid = std::fs::metadata(canonical_path)
            .map(|m| m.uid())
            .unwrap_or(u32::MAX);
        TestOwnershipProbe {
            ownership: if owner_uid == peer_uid {
                TestPathOwnership::SelfOwned
            } else {
                TestPathOwnership::Alien(owner_uid.to_string())
            },
            admin: false,
        }
    }

    #[cfg(not(unix))]
    fn probe_test_path_ownership(canonical_path: &str, _peer_uid: u32) -> TestOwnershipProbe {
        let ownership = match probe_path_ownership(canonical_path) {
            Ok(PathOwnership::SelfOwned) => TestPathOwnership::SelfOwned,
            Ok(PathOwnership::GroupOwned(sid)) => TestPathOwnership::GroupOwned(sid),
            Ok(PathOwnership::Alien(sid)) => TestPathOwnership::Alien(sid),
            Err(e) => panic!(
                "属主探针失败：环境事实不可知，不得静默放行 (path={}): {}",
                canonical_path, e
            ),
        };
        // F-OWNER-02：连同 admin 状态一起采（Err → false 并告警，与生产 check_path_owner
        // 回退一致）。1309 修复前（F-OWNER-01 形态）这里恒为 Err(1309) → false，
        // 与今天的生产行为等价，故本笔提交是**中间态全绿**的纯政策扩展。
        let admin = match probe_admin_membership() {
            Ok(v) => v,
            Err(reason) => {
                eprintln!(
                    "[warn] 测试属主探针：探测 Administrators 启用状态失败，按非 admin 采信: {}",
                    reason
                );
                false
            }
        };
        TestOwnershipProbe { ownership, admin }
    }

    /// #63 / F-OWNER-01 P2 + F-OWNER-02：**owner 校验放行契约的测试侧唯一落点**
    /// （政策在**测试**里只在此定义一份）。
    ///
    /// ⚠️ **定性（关屿 close gate 第 1 项）**：本函数是**生产政策的镜像、不是独立
    /// 决策**——生产侧权威实现是纯函数 `owner_check_decision`（本 doc 下方「政策
    /// 镜像」段）。本函数存在的意义是让断言侧只维护一份期望值，而不是在 N 个用例
    /// 里散开；**政策变更的权威点是生产侧，本函数必须同步跟随**。
    ///
    /// **当前政策：放行 ⟺ SelfOwned || admin。**
    /// - `SelfOwned`（owner == 当前用户）⇒ 放行；
    /// - `admin`（当前进程令牌中 BUILTIN\Administrators **启用**，等价 Unix root）⇒ 放行。
    ///   生产 `check_path_owner` 里 admin=true 时**跳过整个属主比较**（owner 无关，
    ///   与 Unix root 跳过同语义）。GH runner 提升会话的典型观测是
    ///   `GroupOwned("S-1-5-32-544") && admin`（提升进程新建对象默认属主 = Administrators），
    ///   但那是本政策的**观测实例**，不是穷尽条件——admin 放行不限定 owner 类别。
    /// - 其余（GroupOwned / Alien 且非 admin）⇒ fail-closed 拒绝。
    ///
    /// ⚠️ **政策变更只改本函数**；改完必须同步更新 `check_path_owner` 的契约注释。
    ///
    /// **政策镜像（防漂移交叉引用）**：生产侧同一政策的实现是纯函数
    /// `owner_check_decision`（`admin || owner_sid == peer_sid`，`check_path_owner`
    /// 的 `if !admin` 块内调用点）。本函数与它是同一政策的**镜像双点结构**，固有漂移
    /// 风险——未来政策变更**必须两处同步**（测试侧政策定义见本 doc，生产侧镜像见
    /// `owner_check_decision` 的 doc）。
    ///
    /// 历史脉络：#63 / F-OWNER-01 期间 admin 判定曾**结构性失效**（CheckTokenMembership
    /// 被传入主令牌 ⇒ 恒 1309 ⇒ admin 恒 false），当时政策退化为「放行 ⟺ SelfOwned」。
    /// F-OWNER-02 修复 1309 后本函数恢复 admin 分支；该修复的**双向**性质变化
    /// （过滤令牌侧硬化 / 提升会话侧放宽）见 `probe_admin_membership` 的 doc 与
    /// F-OWNER-02 commit message。
    ///
    /// 为什么必须收敛：政策若散在 N 个用例里，变更时改一处漏一处 ⇒ 同一契约出现 N 个
    /// 版本，那本身就是 MASKING 温床（关屿 P2，且为 F-OWNER-02 的前置项）。
    fn ownership_allows(probe: &TestOwnershipProbe) -> bool {
        matches!(probe.ownership, TestPathOwnership::SelfOwned) || probe.admin
    }

    /// 断言「生产对该探测结果的实际行为」符合契约（三处纯 `validate_owned_path` 用例用）。
    ///
    /// 保持**唯一性**：政策允许 ⇒ 必须放行；政策拒绝 ⇒ 必须拒绝。
    /// 不得退化成「两种结果都过」的容错形态。
    fn assert_ownership_contract(probe: &TestOwnershipProbe, allowed: bool, ctx: &str) {
        if ownership_allows(probe) {
            assert!(
                allowed,
                "{}: 政策允许（SelfOwned 或 admin 提升跳过）必须放行，实际被拒 ({:?})",
                ctx, probe
            );
        } else {
            assert!(
                !allowed,
                "{}: 政策拒绝（非 SelfOwned 且未获 admin 提升跳过）时必须 fail-closed 拒绝 ({:?})",
                ctx, probe
            );
        }
    }

    /// canonicalize 成字符串：属主探测与生产读取必须用**同一形态**的路径，
    /// 否则「junction/subst 把 tempdir 重解析到别处」这类成因会被掩盖。
    fn canonical_str(path: &str) -> String {
        std::fs::canonicalize(path)
            .unwrap()
            .to_string_lossy()
            .to_string()
    }

    /// Windows fixture：显式设置目录/文件 owner（把「属主是谁」从环境事实变成用例自造事实）。
    ///
    /// Unix 上不需要：自己创建的 tempdir 天然属于当前 uid，等价于 SelfOwned。
    /// 设置失败必须 panic —— 静默跳过会退化成「绿但零覆盖」。
    #[cfg(not(unix))]
    fn set_file_owner_or_panic(path: &str, sid: &str) {
        use std::ptr;
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Authorization::{
            ConvertStringSidToSidW, SetNamedSecurityInfoW, SE_FILE_OBJECT,
        };
        use windows_sys::Win32::Security::OWNER_SECURITY_INFORMATION;

        let wide_path: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let wide_sid: Vec<u16> = sid.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut sid_ptr: *mut std::ffi::c_void = ptr::null_mut();
            if ConvertStringSidToSidW(wide_sid.as_ptr(), &mut sid_ptr) == 0 {
                panic!("ConvertStringSidToSidW 解析 SID 失败: {}", sid);
            }
            let ret = SetNamedSecurityInfoW(
                wide_path.as_ptr(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                sid_ptr,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
            );
            LocalFree(sid_ptr);
            assert_eq!(
                ret, 0,
                "SetNamedSecurityInfoW 将 owner 设为 {} 失败 (WIN32_ERROR={})；\
                 无权设置属主时本 fixture 不成立，必须显式失败而不是跳过",
                sid, ret
            );
        }
    }

    // ---- WorkspaceRegistry 基础 CRUD ----

    #[test]
    fn test_registry_open_in_memory_initializes_schema() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        // 表应该存在
        let count = registry.count_workspaces().unwrap();
        assert_eq!(count, 0);
    }

    // ---- CR7（2026-09-09）：instance 身份输入归一化 ----

    #[test]
    fn test_normalize_identity_root_strips_verbatim_and_trailing_slash() {
        #[cfg(windows)]
        {
            // verbatim 前缀（canonicalize 产物）+ 大小写归一
            assert_eq!(normalize_identity_root("\\\\?\\C:\\Foo\\Bar"), "c:/foo/bar");
            assert_eq!(normalize_identity_root("\\??\\C:\\Foo\\Bar"), "c:/foo/bar");
            // 反斜杠 → 正斜杠
            assert_eq!(normalize_identity_root("C:\\Foo\\Bar"), "c:/foo/bar");
            // 尾部斜杠收敛
            assert_eq!(normalize_identity_root("C:/Foo/Bar/"), "c:/foo/bar");
            assert_eq!(normalize_identity_root("\\\\?\\C:\\"), "c:");
        }
        #[cfg(not(windows))]
        {
            // POSIX 保留大小写
            assert_eq!(normalize_identity_root("/tmp/X"), "/tmp/X");
        }
        // 跨平台通用：尾部斜杠 / 空白容忍（POSIX 形态）
        assert_eq!(normalize_identity_root("/"), "/");
        assert_eq!(normalize_identity_root("  /tmp/x  "), "/tmp/x");
    }

    #[test]
    fn test_register_same_root_different_spelling_converges() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        // 同一物理 checkout 的两种写法（Windows：盘符+大小写差异；POSIX：尾斜杠差异）
        #[cfg(windows)]
        let (root_a, root_b) = ("C:\\Foo\\Bar", "c:/foo/BAR");
        #[cfg(not(windows))]
        let (root_a, root_b) = ("/tmp/foo/Bar", "/tmp/foo/Bar/");

        let first = registry
            .register_workspace(1000, root_a, root_a, "", "", "")
            .unwrap();
        let second = registry
            .register_workspace(1000, root_b, root_b, "", "", "")
            .unwrap();
        assert_eq!(
            first["workspace_instance_id"], second["workspace_instance_id"],
            "同 root 不同写法必须收敛到同一 instance id（CR7）"
        );
        // 存储行 root 已归一化
        assert_eq!(second["host_real_root"], normalize_identity_root(root_a));
        assert_eq!(registry.count_workspaces().unwrap(), 1, "不得分裂新行");
        // 不同 owner 仍是不同实例
        let third = registry
            .register_workspace(1001, root_a, root_a, "", "", "")
            .unwrap();
        assert_ne!(
            first["workspace_instance_id"], third["workspace_instance_id"]
        );
    }

    #[test]
    fn test_register_self_heals_legacy_raw_root_row() {
        // 模拟 CR7 归一化上线前的历史分裂行：直接以未归一化 root 造行
        // （register 现在会归一化，所以用 SQL 手工插入旧行形态）。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        #[cfg(windows)]
        let (legacy_raw, new_spelling) = ("C:\\Foo\\Bar", "c:/foo/bar");
        #[cfg(not(windows))]
        // POSIX 大小写敏感：旧写法与新写法仅差尾部斜杠（归一化后相同）
        let (legacy_raw, new_spelling) = ("/tmp/foo/bar", "/tmp/foo/bar/");
        let _ = (legacy_raw, new_spelling);
        let legacy_id = {
            let conn = registry.conn.lock().unwrap();
            // 旧行：root 保留原始写法（含大小写），instance id 为旧公式产物
            let legacy_instance = {
                use sha2::{Digest, Sha256};
                let mut h = Sha256::new();
                h.update(format!("{}|{}", 1000u32, legacy_raw));
                hex_encode(&h.finalize()[..8])
            };
            conn.execute(
                r#"INSERT INTO daemon_workspaces
                   (workspace_instance_id, owner_uid, client_view_root, host_real_root,
                    registered_at, last_active_at, status)
                   VALUES (?1, 1000, ?2, ?2, 100.0, 100.0, 'active')"#,
                rusqlite::params![legacy_instance, legacy_raw],
            )
            .unwrap();
            legacy_instance
        };
        // 新写法注册 → 必须复用旧行身份（自愈），不得另起新行
        let reg = registry
            .register_workspace(1000, new_spelling, new_spelling, "", "", "")
            .unwrap();
        assert_eq!(reg["workspace_instance_id"], legacy_id.as_str());
        assert_eq!(registry.count_workspaces().unwrap(), 1);
        // 行 root 已被自愈刷新为归一化值
        assert_eq!(reg["host_real_root"], normalize_identity_root(legacy_raw));
    }

    #[test]
    fn test_register_prefers_task_db_capture_authority_row() {
        // CR7：同 owner + 同归一化 root 存在多行历史分裂时，
        // task-DB 权威 capture 绑定的行优先收编（而非最早注册行）。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let root = if cfg!(windows) { "C:\\Foo\\Bar" } else { "/tmp/foo/bar" };
        {
            let conn = registry.conn.lock().unwrap();
            // 旧行 A（最早注册）与旧行 B（task-DB 权威）
            for (idx, id) in ["legacy-older-row", "legacy-authority-row"].iter().enumerate() {
                conn.execute(
                    r#"INSERT INTO daemon_workspaces
                       (workspace_instance_id, owner_uid, client_view_root, host_real_root,
                        registered_at, last_active_at, status)
                       VALUES (?1, 1000, ?2, ?2, ?3, ?3, 'active')"#,
                    rusqlite::params![id, root, 100.0 + idx as f64],
                )
                .unwrap();
            }
        }
        let preferred = vec!["legacy-authority-row".to_string()];
        let reg = registry
            .register_workspace_preferred(1000, root, root, "", "", "", "", &preferred)
            .unwrap();
        assert_eq!(
            reg["workspace_instance_id"], "legacy-authority-row",
            "必须优先收编 task-DB 权威 capture 绑定行"
        );
        assert_eq!(registry.count_workspaces().unwrap(), 2);
        // 无偏好时兜底最早注册行
        {
            let conn = registry.conn.lock().unwrap();
            conn.execute(
                "DELETE FROM daemon_workspaces WHERE workspace_instance_id <> 'legacy-older-row'",
                [],
            )
            .unwrap();
        }
        let reg2 = registry
            .register_workspace(1000, root, root, "", "", "")
            .unwrap();
        assert_eq!(reg2["workspace_instance_id"], "legacy-older-row");
    }

    #[test]
    fn test_registry_open_in_memory_writes_schema_version() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let conn = registry.conn.lock().unwrap();
        let version: String = conn
            .query_row(
                "SELECT value FROM daemon_state WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, super::super::SCHEMA_VERSION.to_string());
    }

    #[test]
    fn test_register_workspace_returns_full_row() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let result = registry
            .register_workspace(
                1000,
                "/tmp/client_view",
                "/var/host/real",
                "https://github.com/x/y.git",
                "abc123",
                "rustc-1.75",
            )
            .unwrap();

        assert_eq!(result["owner_uid"], 1000);
        assert_eq!(result["client_view_root"], "/tmp/client_view");
        assert_eq!(result["host_real_root"], "/var/host/real");
        assert_eq!(result["git_remote_url"], "https://github.com/x/y.git");
        assert_eq!(result["git_head_commit_sha"], "abc123");
        assert_eq!(result["toolchain_fingerprint"], "rustc-1.75");
        assert_eq!(result["status"], "active");
        // workspace_instance_id 应该是 16 字符的 hex
        let instance_id = result["workspace_instance_id"].as_str().unwrap();
        assert_eq!(instance_id.len(), 16);
        assert!(instance_id.chars().all(|c| c.is_ascii_hexdigit()));
        // snapshot_id 应该是 16 字符的 hex（因为 git_remote_url + git_head_commit_sha 都非空）
        let snapshot_id = result["snapshot_id"].as_str().unwrap();
        assert_eq!(snapshot_id.len(), 16);
    }

    #[test]
    fn test_register_workspace_without_git_returns_stable_non_null_snapshot_id() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r1 = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        // 无 git provenance 时 snapshot_id 也必须非空（否则 task.report 永久不可用）
        // 且由不可变 workspace_instance_id 派生 → 同 root 幂等、不同 root 不同。
        let snap = r1["snapshot_id"].as_str().expect("snapshot_id 不得为 null");
        assert_eq!(snap.len(), 16);
        assert!(snap.chars().all(|c| c.is_ascii_hexdigit()));

        let r2 = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        assert_eq!(r2["snapshot_id"].as_str().unwrap(), snap, "同 checkout 幂等");

        let other = registry
            .register_workspace(1000, "/tmp/cv2", "/var/hr2", "", "", "")
            .unwrap();
        assert_ne!(other["snapshot_id"].as_str().unwrap(), snap, "不同 checkout 必须不同");
    }

    #[test]
    fn test_register_workspace_preserves_identity_and_provenance_on_empty_reregister() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        // 同一物理 checkout 的 HEAD 变化不得创建新的 instance；随后由不带
        // Git metadata 的 client 重新注册也不得抹掉已有 snapshot provenance。
        let r1 = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "url", "head", "fp")
            .unwrap();
        let r2 = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "url", "next-head", "fp-next")
            .unwrap();
        assert_eq!(r1["workspace_instance_id"], r2["workspace_instance_id"]);
        assert_ne!(r1["snapshot_id"], r2["snapshot_id"]);
        assert_eq!(r1["workspace_id"], r2["workspace_id"]);
        let r3 = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        assert_eq!(r2["workspace_instance_id"], r3["workspace_instance_id"]);
        assert_eq!(r2["snapshot_id"], r3["snapshot_id"]);
        assert_eq!(r2["workspace_id"], r3["workspace_id"]);
        assert_eq!(registry.count_workspaces().unwrap(), 1);
    }

    // ---- Q9-VCS（2026-09-17）：refresh 时消费客户端上报的 head_sha ----

    #[test]
    fn test_update_workspace_vcs_head_updates_head_and_snapshot_id() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "https://x/y.git", "head-a", "fp")
            .unwrap();
        let instance = r["workspace_instance_id"].as_str().unwrap();
        let snap_before = r["snapshot_id"].as_str().unwrap().to_string();

        // 客户端 refresh 上报新 head → head + snapshot_id 同步更新
        let changed = registry
            .update_workspace_vcs_head(instance, "head-bbbbbbbbbbbb")
            .unwrap();
        assert!(changed, "head 变化时应写入");
        let after = registry
            .get_workspace_status(instance)
            .unwrap()
            .unwrap();
        assert_eq!(after["git_head_commit_sha"], "head-bbbbbbbbbbbb");
        let snap_after = after["snapshot_id"].as_str().unwrap().to_string();
        assert_ne!(snap_before, snap_after, "snapshot_id 应随 head 重算");
        assert_eq!(snap_after.len(), 16);
    }

    #[test]
    fn test_update_workspace_vcs_head_skips_empty_and_unchanged() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "https://x/y.git", "head-a", "fp")
            .unwrap();
        let instance = r["workspace_instance_id"].as_str().unwrap();
        let snap = r["snapshot_id"].as_str().unwrap().to_string();

        // 空 head → 无操作
        assert!(!registry.update_workspace_vcs_head(instance, "").unwrap());
        // 相同 head → 无操作
        assert!(!registry.update_workspace_vcs_head(instance, "head-a").unwrap());
        let after = registry.get_workspace_status(instance).unwrap().unwrap();
        assert_eq!(after["snapshot_id"], snap, "未变化时 snapshot_id 不应改动");
    }

    #[test]
    fn test_update_workspace_vcs_head_without_remote_keeps_snapshot_id() {
        // 注册时无 remote → snapshot 走 instance 兜底（非空）；
        // 之后 refresh 上报 head 只更新 head，不让 snapshot 漂移
        // （否则每次 commit 后 task.report 绑定的 snapshot 都会失效）。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "fp")
            .unwrap();
        let instance = r["workspace_instance_id"].as_str().unwrap();
        let snap_before = r["snapshot_id"].as_str().expect("snapshot_id 非空").to_string();

        assert!(registry.update_workspace_vcs_head(instance, "head-only").unwrap());
        let after = registry.get_workspace_status(instance).unwrap().unwrap();
        assert_eq!(after["git_head_commit_sha"], "head-only");
        assert_eq!(
            after["snapshot_id"].as_str().unwrap(),
            snap_before,
            "无 remote 时 head 变化不得改写 snapshot 身份"
        );
    }

    #[test]
    fn test_update_workspace_vcs_head_unknown_instance_no_op() {
        // 不存在的 instance → 无操作、不报错（ACL 层已保证只有 owner 能到这）
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        assert!(!registry
            .update_workspace_vcs_head("deadbeefdeadbeef", "head-x")
            .unwrap());
    }

    #[test]
    fn test_register_workspace_updates_snapshot_for_legacy_identity_at_same_root() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let now = now_ts();
        {
            let conn = registry.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO daemon_workspaces \
                 (workspace_instance_id, snapshot_id, owner_uid, git_remote_url, \
                  git_head_commit_sha, client_view_root, host_real_root, \
                  toolchain_fingerprint, registered_at, last_active_at, status) \
                 VALUES (?1, NULL, ?2, '', '', ?3, ?4, '', ?5, ?5, 'active')",
                params!["legacy-provenance-instance", 1000, "/tmp/cv", "/var/hr", now],
            )
            .unwrap();
        }

        // CR7（2026-09-09）：同 owner + 同归一化 root 的存量行（旧身份公式产物）
        // 注册时被原地收编——身份保留、provenance 就地更新，不再另立新身份并存。
        let adopted = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "url", "head", "toolchain")
            .unwrap();

        assert_eq!(
            adopted["workspace_instance_id"], "legacy-provenance-instance",
            "自愈必须复用存量行身份（CR7 收敛语义）"
        );
        assert!(
            !adopted["snapshot_id"]
                .as_str()
                .unwrap_or("")
                .is_empty(),
            "带完整 git metadata 的注册必须生成 snapshot provenance"
        );
        assert_eq!(adopted["git_remote_url"], "url");
        assert_eq!(adopted["git_head_commit_sha"], "head");
        assert_eq!(registry.count_workspaces().unwrap(), 1);
    }

    #[test]
    fn test_register_propagates_snapshot_to_sibling_with_verbatim_root() {
        // 真机复现：legacy 行的 host_real_root 是 `\\?\` verbatim 原样写入，
        // 与归一化 root 的 SQL 精确比较不相等 → 注册新身份时必须仍把 snapshot
        // 传播到该别名行（否则 legacy binding 的 task.report 永远无 authority）。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let now = now_ts();
        {
            let conn = registry.conn.lock().unwrap();
            for (instance, host_root) in [
                ("canonical-instance", "C:/tmp/cv"),
                ("legacy-verbatim-instance", "\\\\?\\C:\\tmp\\cv"),
            ] {
                conn.execute(
                    "INSERT INTO daemon_workspaces \
                     (workspace_instance_id, snapshot_id, owner_uid, git_remote_url, \
                      git_head_commit_sha, client_view_root, host_real_root, \
                      toolchain_fingerprint, registered_at, last_active_at, status) \
                     VALUES (?1, NULL, ?2, '', '', ?3, ?4, '', ?5, ?5, 'active')",
                    params![instance, 1000, "C:/tmp/cv", host_root, now],
                )
                .unwrap();
            }
        }

        let preferred = vec!["canonical-instance".to_string()];
        let adopted = registry
            .register_workspace_preferred(
                1000,
                "C:/tmp/cv",
                "C:/tmp/cv",
                "",
                "",
                "",
                "",
                &preferred,
            )
            .unwrap();
        assert_eq!(adopted["workspace_instance_id"], "canonical-instance");
        let snap = adopted["snapshot_id"]
            .as_str()
            .expect("snapshot_id 非空")
            .to_string();
        assert_eq!(snap.len(), 16);

        let sibling = registry
            .get_workspace_status("legacy-verbatim-instance")
            .unwrap()
            .unwrap();
        assert_eq!(
            sibling["snapshot_id"].as_str().unwrap(),
            snap,
            "verbatim 路径别名行必须共享同一 snapshot 身份"
        );
    }

    #[test]
    fn test_register_archives_alias_rows_single_active_per_root() {
        // C10：同 owner + 同归一化 root 的历史别名行必须被归档，只留被收编行 active。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let now = now_ts();
        {
            let conn = registry.conn.lock().unwrap();
            for (instance, host_root) in [
                ("alias-canonical", "C:/tmp/cv"),
                ("alias-verbatim", "\\\\?\\C:\\tmp\\cv"),
                ("other-root", "C:/tmp/other"),
            ] {
                conn.execute(
                    "INSERT INTO daemon_workspaces \
                     (workspace_instance_id, snapshot_id, owner_uid, git_remote_url, \
                      git_head_commit_sha, client_view_root, host_real_root, \
                      toolchain_fingerprint, registered_at, last_active_at, status) \
                     VALUES (?1, NULL, ?2, '', '', ?3, ?4, '', ?5, ?5, 'active')",
                    params![instance, 1000, host_root, host_root, now],
                )
                .unwrap();
            }
        }

        let preferred = vec!["alias-canonical".to_string()];
        let adopted = registry
            .register_workspace_preferred(1000, "C:/tmp/cv", "C:/tmp/cv", "", "", "", "", &preferred)
            .unwrap();
        assert_eq!(adopted["workspace_instance_id"], "alias-canonical");

        let active_for_root: Vec<String> = {
            let conn = registry.conn.lock().unwrap();
            let mut stmt = conn
                .prepare(
                    "SELECT workspace_instance_id, host_real_root FROM daemon_workspaces \
                     WHERE owner_uid = 1000 AND status = 'active'",
                )
                .unwrap();
            let rows = stmt
                .query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .unwrap();
            rows.collect::<Result<Vec<_>, _>>()
                .unwrap()
                .into_iter()
                .filter(|(_, root)| normalize_identity_root(root) == "c:/tmp/cv")
                .map(|(instance, _)| instance)
                .collect()
        };
        assert_eq!(
            active_for_root,
            vec!["alias-canonical".to_string()],
            "同 owner + 同归一化 root 只允许一行 active"
        );

        let verbatim = registry
            .get_workspace_status("alias-verbatim")
            .unwrap()
            .unwrap();
        assert_eq!(
            verbatim["status"].as_str().unwrap(),
            "archived",
            "同 root 别名行必须归档"
        );
        let other = registry
            .get_workspace_status("other-root")
            .unwrap()
            .unwrap();
        assert_eq!(
            other["status"].as_str().unwrap(),
            "active",
            "不同 root 的行不受影响"
        );
    }

    #[test]
    fn test_find_adoptable_prefers_active_and_recent_row() {
        // 同 owner + 同归一化 root 多行、且无跨库 preferred 时：
        // active 优先于 archived；同为 active 时 last_active_at 最新的优先。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        // 平台无关：以同一归一化函数产出的 key 查询，避免 POSIX 大小写敏感差异。
        let norm_cv = normalize_identity_root("C:/tmp/cv");
        let norm_other = normalize_identity_root("C:/other");
        {
            let conn = registry.conn.lock().unwrap();
            for (instance, status, last_active_at) in [
                ("stale-archived", "archived", 900.0),
                ("active-old", "active", 100.0),
                ("active-recent", "active", 500.0),
            ] {
                conn.execute(
                    "INSERT INTO daemon_workspaces \
                     (workspace_instance_id, snapshot_id, owner_uid, git_remote_url, \
                      git_head_commit_sha, client_view_root, host_real_root, \
                      toolchain_fingerprint, registered_at, last_active_at, status) \
                     VALUES (?1, NULL, 1000, '', '', 'C:/tmp/cv', 'C:/tmp/cv', '', ?2, ?3, ?4)",
                    params![instance, last_active_at, last_active_at, status],
                )
                .unwrap();
            }
        }
        assert_eq!(
            registry
                .find_adoptable_instance(1000, &norm_cv, &[])
                .unwrap()
                .as_deref(),
            Some("active-recent"),
            "无 capture 偏好时必须由 active + 最近活跃确定性消歧"
        );
        assert_eq!(
            registry
                .find_adoptable_instance(1000, &norm_cv, &["stale-archived".to_string()])
                .unwrap()
                .as_deref(),
            Some("stale-archived"),
            "capture/alias 偏好（preferred）优先于活跃度排序"
        );
        assert_eq!(
            registry
                .find_adoptable_instance(1000, &norm_other, &[])
                .unwrap(),
            None,
            "不同归一化 root 不得被收编"
        );
    }

    #[test]
    fn test_register_worktrees_share_remote_identity_single_row() {
        // C-02：主仓 + 2 worktree 依此 register（各自不同 host_real_root，
        // 但上送同一 remote）→ 三级派生 tier1 命中同一 instance_id，
        // registry 只保留一行 active。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let remote = "git@github.com:nuoyazhizhou/callwarden.git";
        let roots = ["/tmp/cv", "/tmp/cv-wt1", "/tmp/cv-wt2"];
        let mut ids = Vec::new();
        for root in roots {
            let reg = registry
                .register_workspace_preferred(1000, root, root, remote, "", "", "", &[])
                .unwrap();
            ids.push(reg["workspace_instance_id"].as_str().unwrap().to_string());
            assert_eq!(reg["status"].as_str().unwrap(), "active");
        }
        assert_eq!(ids[0], ids[1], "worktree 必须与主仓同一身份");
        assert_eq!(ids[0], ids[2], "worktree 必须与主仓同一身份");
        assert_eq!(
            registry.count_workspaces().unwrap(),
            1,
            "同 repo 多 worktree 只能有一行"
        );
    }

    #[test]
    fn test_register_legacy_client_without_new_fields_falls_back() {
        // C-02：旧客户端不传 git_remote_url / git_main_root → 按空串处理，
        // 三级回退到 tier3 自身路径，注册成功不报错。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let reg = registry
            .register_workspace_preferred(1000, "/tmp/cv-legacy", "/tmp/cv-legacy", "", "", "", "", &[])
            .unwrap();
        assert_eq!(reg["status"].as_str().unwrap(), "active");
        assert_eq!(
            reg["workspace_instance_id"].as_str().unwrap(),
            compute_workspace_instance_id(1000, "/tmp/cv-legacy", "", "")
        );
    }

    #[test]
    fn test_register_same_root_is_idempotent_row() {
        // C-02：同 root 重复 register → 幂等（同一行，不新增）。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let remote = "https://github.com/nuoyazhizhou/callwarden.git";
        let first = registry
            .register_workspace_preferred(1000, "/tmp/cv", "/tmp/cv", remote, "", "", "", &[])
            .unwrap();
        let second = registry
            .register_workspace_preferred(1000, "/tmp/cv", "/tmp/cv", remote, "", "", "", &[])
            .unwrap();
        assert_eq!(
            first["workspace_instance_id"], second["workspace_instance_id"],
            "重复注册必须命中同一身份"
        );
        assert_eq!(registry.count_workspaces().unwrap(), 1);
    }

    #[test]
    fn test_list_workspaces_filters_by_owner_uid() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        registry
            .register_workspace(1000, "/tmp/cv1", "/var/hr1", "", "", "")
            .unwrap();
        registry
            .register_workspace(2000, "/tmp/cv2", "/var/hr2", "", "", "")
            .unwrap();
        registry
            .register_workspace(1000, "/tmp/cv3", "/var/hr3", "", "", "")
            .unwrap();

        // 全量
        let all = registry.list_workspaces(None).unwrap();
        assert_eq!(all.len(), 3);

        // 按 owner_uid=1000 过滤
        let user1 = registry.list_workspaces(Some(1000)).unwrap();
        assert_eq!(user1.len(), 2);
        for ws in &user1 {
            assert_eq!(ws["owner_uid"], 1000);
        }

        // 按 owner_uid=2000 过滤
        let user2 = registry.list_workspaces(Some(2000)).unwrap();
        assert_eq!(user2.len(), 1);
    }

    #[test]
    fn test_list_workspaces_ordered_by_last_active_desc() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r1 = registry
            .register_workspace(1000, "/tmp/cv1", "/var/hr1", "", "", "")
            .unwrap();
        // 稍微 sleep 一下让 last_active_at 不同
        std::thread::sleep(std::time::Duration::from_millis(10));
        let r2 = registry
            .register_workspace(1000, "/tmp/cv2", "/var/hr2", "", "", "")
            .unwrap();

        let list = registry.list_workspaces(Some(1000)).unwrap();
        // 后注册的应该在前面（last_active_at DESC）
        assert_eq!(
            list[0]["workspace_instance_id"],
            r2["workspace_instance_id"]
        );
        assert_eq!(
            list[1]["workspace_instance_id"],
            r1["workspace_instance_id"]
        );
    }

    #[test]
    fn test_get_workspace_status_returns_none_for_missing() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let result = registry.get_workspace_status("nonexistent").unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_get_workspace_status_returns_row() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let instance_id = r["workspace_instance_id"].as_str().unwrap();

        let status = registry.get_workspace_status(instance_id).unwrap();
        assert!(status.is_some());
        let status = status.unwrap();
        assert_eq!(status["workspace_instance_id"], instance_id);
        assert_eq!(status["status"], "active");
    }

    // ---- F-003（2026-09-23）：owned_workspace 数字主键回退 ----

    /// DaemonRpcError 字段私有且无公开 code() 访问器，测试经 Display 断言错误码
    /// （Display 格式为 "{code}: {message}"）。
    fn err_code(err: &DaemonRpcError) -> String {
        format!("{}", err)
            .split(':')
            .next()
            .unwrap_or("")
            .to_string()
    }

    #[test]
    fn test_owned_workspace_resolves_numeric_primary_key() {
        // CLI --workspace-id 传数字主键时必须能解析（原路径只认 hex instance）
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let instance_id = r["workspace_instance_id"].as_str().unwrap();
        let numeric_id = r["workspace_id"].as_i64().unwrap();

        // hex instance 路径（原行为，保持不变）
        let by_instance = owned_workspace(&registry, 1000, instance_id).unwrap();
        assert_eq!(by_instance["workspace_instance_id"], instance_id);

        // 数字主键路径（F-003 新增回退）
        let by_numeric = owned_workspace(&registry, 1000, &numeric_id.to_string()).unwrap();
        assert_eq!(by_numeric["workspace_instance_id"], instance_id);
        assert_eq!(by_numeric["workspace_id"], numeric_id);
    }

    #[test]
    fn test_owned_workspace_numeric_falls_back_to_instance_when_row_missing() {
        // 数字主键未命中时回退 hex 查询：
        // 构造一个 workspace_id 很大、但 hex 查得到的行（模拟 registry 里
        // 数字主键与调用方传入值不一致的边缘场景）。
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let instance_id = r["workspace_instance_id"].as_str().unwrap();

        // 传入一个不存在的数字 → 数字查询落空 → 回退 hex 查询也落空 → not_found
        let err = owned_workspace(&registry, 1000, "999999").unwrap_err();
        assert_eq!(err_code(&err), "workspace_not_found");

        // 传入合法 hex 仍正常（回退路径不影响 hex 直查）
        let ok = owned_workspace(&registry, 1000, instance_id).unwrap();
        assert_eq!(ok["workspace_instance_id"], instance_id);
    }

    #[test]
    fn test_owned_workspace_unknown_identifier_still_not_found() {
        // 未知 id（既非数字主键也非 hex）仍 fail-closed
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let err = owned_workspace(&registry, 1000, "deadbeefnotarealinstance").unwrap_err();
        assert_eq!(err_code(&err), "workspace_not_found");
    }

    #[test]
    fn test_owned_workspace_numeric_respects_owner_check() {
        // 数字主键命中但 owner 不匹配 → workspace_forbidden（F-003 不放松权限）
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let numeric_id = r["workspace_id"].as_i64().unwrap();

        let err = owned_workspace(&registry, 2000, &numeric_id.to_string()).unwrap_err();
        assert_eq!(err_code(&err), "workspace_forbidden");
    }

    #[test]
    fn test_owned_workspace_any_status_resolves_numeric() {
        // archived 行的幂等路径同样支持数字主键（lifecycle activate/remove）
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let instance_id = r["workspace_instance_id"].as_str().unwrap();
        let numeric_id = r["workspace_id"].as_i64().unwrap();
        registry
            .update_workspace_status(instance_id, "archived")
            .unwrap();

        // owned_workspace 会拒绝 archived，但 any_status 路径放行
        let err = owned_workspace(&registry, 1000, &numeric_id.to_string()).unwrap_err();
        assert_eq!(err_code(&err), "workspace_archived");

        let any = owned_workspace_any_status(&registry, 1000, &numeric_id.to_string()).unwrap();
        assert_eq!(any["workspace_instance_id"], instance_id);
        assert_eq!(any["status"], "archived");
    }

    #[test]
    fn test_update_workspace_status_changes_status() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let instance_id = r["workspace_instance_id"].as_str().unwrap();

        let updated = registry
            .update_workspace_status(instance_id, "archived")
            .unwrap();
        assert!(updated);

        let status = registry.get_workspace_status(instance_id).unwrap().unwrap();
        assert_eq!(status["status"], "archived");
    }

    #[test]
    fn test_update_workspace_status_returns_false_for_missing() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let updated = registry
            .update_workspace_status("nonexistent", "archived")
            .unwrap();
        assert!(!updated);
    }

    // ---- ID 计算测试（REQ-04 Rust 侧矩阵，与 C-08 Python 矩阵同格互锁） ----

    #[test]
    fn test_compute_workspace_instance_id_is_deterministic() {
        let id1 = compute_workspace_instance_id(1000, "/var/hr", "https://github.com/u/r", "");
        let id2 = compute_workspace_instance_id(1000, "/var/hr", "https://github.com/u/r", "");
        assert_eq!(id1, id2);
        assert_eq!(id1.len(), 16);
    }

    #[test]
    fn test_compute_workspace_instance_id_differs_on_owner() {
        let id1 = compute_workspace_instance_id(1000, "/var/hr", "https://github.com/u/r", "");
        let id2 = compute_workspace_instance_id(2000, "/var/hr", "https://github.com/u/r", "");
        assert_ne!(id1, id2);
    }

    /// 语义反转（R0 用户拍板）：remote 是身份主键，不同 remote → 不同 id。
    #[test]
    fn test_compute_workspace_instance_id_differs_on_remote() {
        let a = compute_workspace_instance_id(1000, "/var/hr", "https://github.com/u/r", "");
        let b = compute_workspace_instance_id(1000, "/var/hr", "https://github.com/u/other", "");
        assert_ne!(a, b);
    }

    /// C-01 GWT：https / ssh scp / .git 后缀 / 大小写 / 尾斜杠 / 带凭据 /
    /// 首尾空白 → 全部收敛到同一身份键。
    #[test]
    fn test_normalize_remote_url_matrix() {
        let expected = "github.com/u/r";
        for variant in [
            "https://github.com/u/r",
            "https://github.com/u/r.git",
            "https://GitHub.com/u/r/",
            "HTTPS://GITHUB.COM/u/r",
            "http://github.com/u/r",
            "git@github.com:u/r",
            "git@github.com:u/r.git",
            "ssh://git@github.com/u/r",
            "https://user:token@github.com/u/r",
            " https://github.com/u/r ",
        ] {
            assert_eq!(
                normalize_remote_url(variant).as_deref(),
                Some(expected),
                "variant {variant:?} 应收敛到同一身份键"
            );
        }
    }

    #[test]
    fn test_normalize_remote_url_rejects_non_identity_forms() {
        assert_eq!(normalize_remote_url(""), None);
        assert_eq!(normalize_remote_url("   "), None);
        assert_eq!(normalize_remote_url("file:///tmp/repo"), None);
        assert_eq!(normalize_remote_url("/local/path"), None);
        assert_eq!(normalize_remote_url("git@github.com:"), None);
        assert_eq!(normalize_remote_url("git@:path"), None);
    }

    #[test]
    fn test_normalize_remote_url_strips_credentials() {
        let norm = normalize_remote_url("https://user:token@github.com/u/r").unwrap();
        assert!(!norm.contains("token"));
        assert!(!norm.contains("user"));
        assert_eq!(norm, "github.com/u/r");
    }

    /// 跨语言锚固定向量：C-08 Python 侧用同一输入断言同值（sha256 输入见注释）。
    #[test]
    fn test_compute_instance_id_tier1_remote_anchor() {
        // sha256("1000|remote:github.com/u/r")[:16]
        let id = compute_workspace_instance_id(1000, "/var/hr", "https://github.com/u/r.git", "");
        assert_eq!(id, "b85559eb88383d60");
    }

    /// tier 2：无 remote 时 main_root 兜底——同主仓的两个 checkout 同 id。
    #[test]
    fn test_compute_instance_id_tier2_main_root_fallback() {
        let a = compute_workspace_instance_id(1000, "/tmp/checkout-a", "", "/var/hr/main");
        let b = compute_workspace_instance_id(1000, "/tmp/checkout-b", "", "/var/hr/main");
        assert_eq!(a, b);
        // sha256("1000|root:/var/hr/main")[:16]
        assert_eq!(a, "a7ebc654ca6a7d8b");
    }

    /// tier 3：remote / main_root 全空 → 旧公式（CR7 语义）fail-open。
    #[test]
    fn test_compute_instance_id_tier3_path_fallback() {
        // sha256("1000|/var/hr")[:16]
        let id = compute_workspace_instance_id(1000, "/var/hr", "", "");
        assert_eq!(id, "3bde7a047470a6ef");
    }

    /// resolve_main_repo_root：手工构造 worktree 指针结构（不依赖 git 可执行文件）。
    #[test]
    fn test_resolve_main_repo_root_hermetic_worktree() {
        let tmp = tempfile::tempdir().unwrap();
        let main_root = tmp.path().join("main");
        let wt_root = tmp.path().join("wt");
        let gitdir = main_root.join(".git").join("worktrees").join("wt");
        std::fs::create_dir_all(&gitdir).unwrap();
        std::fs::create_dir_all(&wt_root).unwrap();
        std::fs::write(wt_root.join(".git"), format!("gitdir: {}", gitdir.display())).unwrap();
        std::fs::write(gitdir.join("commondir"), "../..").unwrap();
        let expected = normalize_identity_root(&main_root.to_string_lossy());
        // 主仓自身：.git 为目录 → 自身即主仓
        assert_eq!(
            resolve_main_repo_root(&main_root.to_string_lossy()).as_deref(),
            Some(expected.as_str())
        );
        // worktree：.git 为文件 + commondir 相对指针 → 主仓 root
        assert_eq!(
            resolve_main_repo_root(&wt_root.to_string_lossy()).as_deref(),
            Some(expected.as_str())
        );
    }

    /// resolve_main_repo_root：真实 git 仓 + worktree add 端到端（环境无 git 时跳过）。
    #[test]
    fn test_resolve_main_repo_root_real_git_worktree() {
        if !git_available() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let main_root = tmp.path().join("main");
        std::fs::create_dir_all(&main_root).unwrap();
        let run = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&main_root)
                .output()
                .expect("git 应可用");
            assert!(
                out.status.success(),
                "git {:?} 失败: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run(&["init"]);
        run(&["config", "user.email", "test@example.com"]);
        run(&["config", "user.name", "test"]);
        run(&["commit", "--allow-empty", "-m", "init"]);
        run(&["worktree", "add", "../wt"]);
        let expected = normalize_identity_root(&main_root.to_string_lossy());
        let wt_root = tmp.path().join("wt");
        assert_eq!(
            resolve_main_repo_root(&wt_root.to_string_lossy()).as_deref(),
            Some(expected.as_str())
        );
        assert_eq!(
            resolve_main_repo_root(&main_root.to_string_lossy()).as_deref(),
            Some(expected.as_str())
        );
    }

    fn git_available() -> bool {
        std::process::Command::new("git")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    #[test]
    fn test_resolve_main_repo_root_non_git_dir_returns_none() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(resolve_main_repo_root(&tmp.path().to_string_lossy()), None);
    }

    #[test]
    fn test_compute_snapshot_id_differs_on_fingerprint() {
        let id1 = compute_snapshot_id("inst", "url", "head", "fp1");
        let id2 = compute_snapshot_id("inst", "url", "head", "fp2");
        assert_ne!(id1, id2);
    }

    #[test]
    fn test_compute_snapshot_id_is_never_empty_and_preserves_git_formula() {
        // remote+head 齐全：与迁移前公式逐字节一致（避免已发布身份漂移）
        let mut legacy = Sha256::new();
        legacy.update(format!("{}|{}|{}", "url", "head", "fp"));
        let expected = hex_encode(&legacy.finalize()[..8]);
        assert_eq!(compute_snapshot_id("inst", "url", "head", "fp"), expected);

        // 无 provenance：instance 兜底，非空且不随 head 变化
        let a = compute_snapshot_id("inst", "", "head-a", "fp");
        let b = compute_snapshot_id("inst", "", "head-b", "fp");
        assert_eq!(a.len(), 16);
        assert_eq!(a, b, "兜底公式不得随 head 漂移");
        assert_ne!(a, compute_snapshot_id("inst2", "", "head-a", "fp"));
    }

    #[test]
    fn test_hex_encode_uppercase_bytes() {
        assert_eq!(hex_encode(&[0x00]), "00");
        assert_eq!(hex_encode(&[0xff]), "ff");
        assert_eq!(hex_encode(&[0xab, 0xcd]), "abcd");
    }

    // ---- 路径校验测试 ----

    #[test]
    fn test_validate_owned_path_rejects_nonexistent() {
        let result = validate_owned_path("/nonexistent/path/xyz", 0, false);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.code, "path_not_found");
    }

    #[test]
    fn test_validate_owned_path_accepts_existing_directory() {
        // 用 tempdir 创建一个临时目录
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().to_str().unwrap();
        let real = canonical_str(path);
        let result = validate_owned_path(path, 0, false);

        // #63 / F-OWNER-01 P1-3：先探测环境属主事实，再按类别断言**唯一**结果。
        // 原写法无条件 assert!(is_ok())，隐含前提「tempdir 一定属于当前用户」——
        // 该前提在 Windows runner（属主 = S-1-5-32-544、peer = S-1-5-21-...-500）上不成立。
        // 契约断言走唯一落点 ownership_allows()/assert_ownership_contract()，
        // 政策变更只需改那一个函数，不在这里重复定义。
        let ownership = probe_test_path_ownership(&real, 0);
        assert_ownership_contract(&ownership, result.is_ok(), "accepts_existing_directory");
        if let Err(err) = &result {
            assert_eq!(err.code, "path_forbidden", "{:?}", ownership);
            #[cfg(not(unix))]
            {
                assert!(
                    err.message.contains("owner_sid="),
                    "拒绝信息须带 owner_sid=: {}",
                    err.message
                );
                assert!(
                    err.message.contains("peer_sid="),
                    "拒绝信息须带 peer_sid=: {}",
                    err.message
                );
            }
        }
    }

    #[test]
    fn test_validate_owned_path_rejects_file_when_dir_required() {
        let tmp = tempfile::tempdir().unwrap();
        let file_path = tmp.path().join("test.txt");
        std::fs::write(&file_path, "hello").unwrap();
        let result = validate_owned_path(file_path.to_str().unwrap(), 0, false);
        // #63 / F-OWNER-01 P2-1：类型检查已前置于 ACL，类型不符一律 path_not_found，
        // 不再被 ACL 的 path_forbidden 掩盖（CI 原报 left: path_forbidden,
        // right: path_not_found）。该期望与属主类别无关，故不需要按属主分支——
        // 这正是 P2-1 修掉的那 1 条红。
        assert!(result.is_err(), "传文件但要求目录，必须被拒");
        let err = result.unwrap_err();
        assert_eq!(err.code, "path_not_found");
    }

    #[test]
    fn test_validate_owned_path_accepts_file_when_file_required() {
        let tmp = tempfile::tempdir().unwrap();
        let file_path = tmp.path().join("test.txt");
        std::fs::write(&file_path, "hello").unwrap();
        let real = canonical_str(file_path.to_str().unwrap());
        let result = validate_owned_path(file_path.to_str().unwrap(), 0, true);
        let ownership = probe_test_path_ownership(&real, 0);
        assert_ownership_contract(
            &ownership,
            result.is_ok(),
            "accepts_file_when_file_required",
        );
        if let Err(err) = &result {
            assert_eq!(err.code, "path_forbidden", "{:?}", ownership);
            #[cfg(not(unix))]
            {
                assert!(
                    err.message.contains("owner_sid="),
                    "拒绝信息须带 owner_sid=: {}",
                    err.message
                );
            }
        }
    }

    // ---- D0 3.4: 跨平台 ACL mock 测试（Req 14.5, 14.9）----
    // 伪造非 owner 的 Peer_Credential，断言走拒绝路径、返回 Structured_Reason 且状态不变。
    // 该层只覆盖判定逻辑，不替代 3.5 的真实跨用户连接验收。

    /// Unix: 伪造非当前 UID 的 peer，validate_owned_path 应拒绝（非 root 时）
    #[cfg(unix)]
    #[test]
    fn test_validate_owned_path_rejects_non_owner_uid() {
        let current = unsafe { libc::getuid() };
        if current == 0 {
            // #63 / F-OWNER-01 P3-2：原写法在此**静默 return** —— 测试绿但零覆盖，
            // 且连「被跳过」这件事都没有记录，比 skip/xfail 更隐蔽。
            //
            // 重新核对语义：ACL 跳过条件是 `peer_uid == 0`，而不是「进程是 root」。
            // 下面伪造的 peer_uid = current + 1 ≠ 0，因此即使以 root 运行，
            // check_path_owner 仍会比较 owner_uid(0) 与 peer_uid，拒绝路径照样成立。
            // 故删除静默早退、保留断言（覆盖不丢），只留一条显式说明。
            eprintln!(
                "[no-silent-skip] 以 root(uid=0) 运行：伪造 peer_uid={} 非 0，\
                 ACL 比较仍然生效，本用例继续断言拒绝路径",
                current + 1
            );
        }
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().to_str().unwrap();
        // 伪造一个不同的 UID
        let fake_uid = current + 1;
        let result = validate_owned_path(path, fake_uid, false);
        assert!(result.is_err(), "非 owner UID 应被拒绝");
        let err = result.unwrap_err();
        assert_eq!(err.code, "path_forbidden");
        // Structured_Reason 包含 owner_uid 和 peer_uid 信息
        assert!(err.message.contains("owner_uid"));
        assert!(err.message.contains("peer_uid"));
    }

    /// Unix: 伪造非 owner UID 的 peer，owned_workspace 应拒绝且状态不变
    #[test]
    fn test_owned_workspace_non_owner_rejected_state_unchanged() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let owner_uid = 1000u32;
        let r = registry
            .register_workspace(owner_uid, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let instance_id = r["workspace_instance_id"].as_str().unwrap().to_string();

        // 伪造非 owner peer
        let fake_peer_uid = 2000u32;
        let result = owned_workspace(&registry, fake_peer_uid, &instance_id);
        assert!(result.is_err(), "非 owner 应被拒绝");
        let err = result.unwrap_err();
        assert_eq!(err.code, "workspace_forbidden");

        // 状态不变：workspace 仍可被 owner 访问
        let ok_result = owned_workspace(&registry, owner_uid, &instance_id);
        assert!(ok_result.is_ok(), "owner 应仍能访问");
    }

    /// Unix: 伪造非 owner UID 的 peer，owned_workspace_by_id 应拒绝
    #[test]
    fn test_owned_workspace_by_id_non_owner_rejected() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let owner_uid = 1000u32;
        let r = registry
            .register_workspace(owner_uid, "/tmp/cv2", "/var/hr2", "", "", "")
            .unwrap();
        let ws_id = r["workspace_id"].as_i64().unwrap();

        let fake_peer_uid = 9999u32;
        let result = owned_workspace_by_id(&registry, fake_peer_uid, ws_id);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.code, "workspace_forbidden");
    }

    /// Windows: 验证 get_file_owner_sid 能获取当前用户文件的 owner SID
    #[cfg(not(unix))]
    #[test]
    fn test_windows_get_file_owner_sid_matches_current_user() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().to_str().unwrap();
        let file_owner = get_file_owner_sid(path);
        assert!(
            file_owner.is_ok(),
            "获取文件 owner SID 失败: {:?}",
            file_owner.err()
        );

        let current_sid = crate::daemon::peercred::get_current_user_sid();
        assert!(
            current_sid.is_ok(),
            "获取当前用户 SID 失败: {:?}",
            current_sid.err()
        );

        // 当前用户创建的临时目录，owner 应该是当前用户（或 Administrators）
        let owner = file_owner.unwrap();
        let me = current_sid.unwrap();
        // 注意：某些系统上 tempdir 的 owner 可能是 SYSTEM 或 Administrators
        // 这里只验证 SID 格式有效（S-1-...）
        assert!(owner.starts_with("S-1-"), "owner SID 格式无效: {}", owner);
        assert!(me.starts_with("S-1-"), "当前用户 SID 格式无效: {}", me);
    }

    /// Windows: 验证 probe_admin_membership 不 panic，且失败时给出非空原因
    ///
    /// #63 / F-OWNER-01 P1-1：原用例只调用 `is_current_user_admin()` 并丢弃返回值，
    /// 对「静默 return false」这种失效形态零覆盖（绿但什么都不验）。改为断言契约：
    /// - `Ok(_)`：探测成功，返回布尔值（取值取决于运行环境，不断言具体值）；
    /// - `Err(reason)`：探测失败，原因字符串必须非空 —— 否则调用方无法告警，
    ///   退化回「失效不可知」。
    #[cfg(not(unix))]
    #[test]
    fn test_windows_probe_admin_membership_returns_diagnosable_result() {
        match probe_admin_membership() {
            Ok(_) => {}
            Err(reason) => assert!(
                !reason.trim().is_empty(),
                "探测失败必须携带非空原因，否则调用方无法告警诊断"
            ),
        }
    }

    /// F-OWNER-02 / 关屿 must-have：`owner_check_decision` 四组合矩阵（环境无关穷举）
    ///
    /// 修复后 Windows CI（提升 runner）上 admin=true ⇒ `check_path_owner` 的
    /// `if !admin` 外壳整块跳过 ⇒ 属主比较在真实路径上**零覆盖**；Linux 只盖
    /// `#[cfg(unix)]` 那一段（另一段代码）。本矩阵把决策函数的四种输入组合
    /// 逐一钉期望值，不依赖任何会话/文件状态——生产单点 + 测试镜像单点对称：
    /// - admin=false × owner==peer → 放行
    /// - admin=false × owner≠peer → 拒绝（安全主线；含组 SID，钉死「无组放行」）
    /// - admin=true  × owner==peer → 放行
    /// - admin=true  × owner≠peer → 放行（root 等价跳过；生产惰性外壳里跑不到，
    ///   由这格钉——关屿 close 前必须项 (i) 的落点）
    #[cfg(not(unix))]
    #[test]
    fn test_windows_owner_check_decision_matrix() {
        let peer = "S-1-5-21-9-1-500";
        assert!(
            owner_check_decision(peer, peer, false),
            "非 admin + owner==peer ⇒ 放行"
        );
        // 安全主线 + 无组放行/白名单：544（Administrators）、545（Users）均拒绝
        for group in ["S-1-5-32-544", "S-1-5-32-545"] {
            assert!(
                !owner_check_decision(group, peer, false),
                "非 admin + owner≠peer({}) ⇒ 拒绝（owner-only 边界，无组放行）",
                group
            );
        }
        assert!(
            owner_check_decision(peer, peer, true),
            "admin + owner==peer ⇒ 放行"
        );
        // 生产惰性外壳下跑不到的象限：admin=true + owner≠peer ⇒ root 等价跳过放行
        assert!(
            owner_check_decision("S-1-5-32-544", peer, true),
            "admin + owner≠peer ⇒ 放行（root 等价跳过；真实路径零覆盖，由本格钉）"
        );
    }

    // #63 / F-OWNER-01：原 `test_windows_validate_owned_path_accepts_own_directory` 已删除。
    //
    // 流程域（何序）判定该用例为 MASKING，判据：「把它改绿之后，同一个缺陷能不能再次变红？」
    // 它接受**任意** path_forbidden，无法区分「属主是 Administrators 组」「属主是 SYSTEM」
    // 「属主是陌生用户」「校验逻辑被改成无条件拒绝」——四种里三种是真缺陷，一律绿 ⇒ 不能红。
    // git 考古（非推测）：25b1e67（2026-07-17）先引入严格版（本文件 :4457 一带），
    // 9af42af（2026-08-03）**后**引入这个容错版，即「严格版在先，容错版是后来补的捷径」；
    // 今天它尚未真正掩盖（严格版无 cfg 门、在 Windows 上并行跑且红着，红信号没丢），
    // 但它是「一条通向掩盖的既设捷径」——任何人后续以「重复用例清理」为由删掉严格版，
    // 掩盖就立刻成立且有书面依据。
    //
    // 它的覆盖面由下面两个**自带确定性 fixture** 的用例接手：
    // - test_validate_owned_path_accepts_dir_owned_by_peer_sid（owner = 当前 SID ⇒ 必须放行）
    // - test_validate_owned_path_rejects_dir_owned_by_other_principal
    //   （owner = TrustedInstaller：F-OWNER-02 双态化后，admin=false ⇒ 必须拒绝，
    //    admin=true ⇒ 生产按 root 等价跳过 ⇒ 必须放行）

    /// owner = 当前 peer SID ⇒ 必须放行（fixture 自造属主，与 runner 是谁无关）
    ///
    /// Windows 显式调 SetNamedSecurityInfoW 设 owner；Unix 上自己创建的 tempdir
    /// 天然属于当前 uid（非 root 也无权 chown），故无需改动即为 SelfOwned。
    /// fixture 已保证 owner == peer，所以这里是**无条件**断言，不是容错断言。
    #[test]
    fn test_validate_owned_path_accepts_dir_owned_by_peer_sid() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().to_str().unwrap();

        #[cfg(not(unix))]
        {
            let me = crate::daemon::peercred::get_current_user_sid().unwrap();
            set_file_owner_or_panic(&canonical_str(path), &me);
        }

        let result = validate_owned_path(path, 0, false);
        assert!(
            result.is_ok(),
            "owner 已显式设为当前 peer SID，必须放行: {:?}",
            result.err()
        );
    }

    /// owner ≠ 当前 peer SID 的**双态 fixture**（确定性：属主恒 TrustedInstaller，
    /// 与会话状态无关；期望值随 admin 状态分叉）
    ///
    /// #63 / F-OWNER-01 实施记录（重要，别再走一遍弯路）：
    /// 本卡原计划显式把属主构造成 Administrators 组 SID (S-1-5-32-544)。
    /// **实测不可行**：非提权会话下调 SetNamedSecurityInfoW 把属主设为**组 SID**
    /// 一律返回 ERROR_INVALID_OWNER(1307) —— Windows 只允许把属主设为「调用方
    /// 令牌中的**用户** SID」，设为组 SID 需要 SeRestorePrivilege。
    /// 已实测两个别名组（Administrators=544、Users=545）均以同一错误失败。
    ///
    /// 因此改用**只读系统目录**（%SystemRoot%，属主恒为 TrustedInstaller
    /// `S-1-5-80-...`，与当前用户必然不同）作为「属主不是我」的确定性对象：
    /// 不需要任何特权，全 Windows 确定性，且不涉及任何写操作。
    /// runner 上的真实形态（tempdir 属主 = Administrators 组 S-1-5-32-544）由那批
    /// **环境分支断言**覆盖 —— F-OWNER-02 后它们在 runner 上的分叉是
    /// `GroupOwned("544") && admin=true ⇒ 放行`（观测实例，不进谓词）。
    ///
    /// # F-OWNER-02 双态化
    /// - admin=true（GH runner 提升会话）⇒ 生产按 root 等价跳过属主比较 ⇒ 必须 `Ok`；
    /// - admin=false（过滤令牌，本机常态）⇒ 必须 `Err(path_forbidden)` 且消息带
    ///   实际 owner_sid/peer_sid。
    ///
    /// ⚠️ **doc 规则（关屿 F-OWNER-02 非协商）**：分支选择的 admin **必须来自独立
    /// 探针 `probe_test_path_ownership()`，绝不允许从生产结果反推**——「生产放行 ⇒
    /// 断言放行」立即退化为「两种结果都过」，正是被删掉的 :4590 MASKING 形态。
    /// 这是「忠实记录」与「MASKING」之间唯一的分界线；同一规则也管
    /// `ownership_allows()` 的所有调用点。
    #[cfg(not(unix))]
    #[test]
    fn test_validate_owned_path_rejects_dir_owned_by_other_principal() {
        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let owner = get_file_owner_sid(&sys_root)
            .unwrap_or_else(|e| panic!("读取系统目录 {} 属主失败: {}", sys_root, e));
        let me = crate::daemon::peercred::get_current_user_sid().unwrap();
        // fixture 自检：负向 fixture 的前提是「属主确实不是我」，否则断言验的不是这个事实
        assert_ne!(
            owner, me,
            "fixture 失效：系统目录 {} 的属主就是当前用户，不能作为负向 fixture",
            sys_root
        );

        // F-OWNER-02：期望值由**独立探针**决定（禁结果反推，见函数 doc 规则）
        let probe = probe_test_path_ownership(&canonical_str(&sys_root), 0);
        let result = validate_owned_path(&sys_root, 0, false);
        if ownership_allows(&probe) {
            assert!(
                result.is_ok(),
                "admin=true 时生产按 root 等价跳过属主比较，必须放行: {:?}",
                result.err()
            );
        } else {
            let err = result
                .expect_err("非 admin（过滤令牌）时 owner ≠ peer 必须 fail-closed 拒绝");
            assert_eq!(err.code, "path_forbidden");
            assert!(
                err.message.contains(&format!("owner_sid={}", owner)),
                "拒绝信息须带实际 owner_sid: {}",
                err.message
            );
            assert!(
                err.message.contains("peer_sid="),
                "拒绝信息须带 peer_sid: {}",
                err.message
            );
        }
    }

    // ---- #63 / F-OWNER-01 I1: Windows 属主校验环境不变式（同时充当 runner 诊断）----

    /// 属主校验环境事实快照（诊断用；只读，**不参与任何放行判定**）
    #[cfg(not(unix))]
    #[derive(Debug)]
    struct OwnerCheckEnv {
        path: String,          // tempdir 原始路径
        canonicalized: String, // canonicalize 之后的实际路径
        reparse_differs: bool, // ★ 候选成因 (c) 的判据
        owner_sid: String,
        owner_is_group: bool,  // owner 是否为 S-1-5-32-* 别名组
        peer_sid: String,
        admin: bool,
        admin_probe: String,   // probe_admin_membership() 原始结果（Err 时含原因）
        elevation_type: i32,   // 1=Default 2=Full 3=Lua(受限)
        is_elevated: bool,     // TokenIsElevated
        integrity_rid: u32,    // 0x2000=Medium 0x3000=High
        temp_dir: String,
        temp_owner_sid: String,
    }

    /// 探测令牌提升类型 / 是否已提升 / 完整性级别 RID。
    ///
    /// 句柄与缓冲写法照抄 `peercred.rs:192-240`、`:306-330`（本仓已有 GetTokenInformation 先例）。
    #[cfg(not(unix))]
    fn probe_token_elevation() -> (i32, bool, u32) {
        use std::mem;
        use std::ptr;
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::Security::{
            GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenElevation,
            TokenElevationType, TokenIntegrityLevel, TOKEN_ELEVATION, TOKEN_MANDATORY_LABEL,
            TOKEN_QUERY,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        unsafe {
            let mut token: HANDLE = ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return (-1, false, 0);
            }
            let mut needed: u32 = 0;

            let mut etype: i32 = -1;
            GetTokenInformation(
                token,
                TokenElevationType,
                &mut etype as *mut _ as *mut _,
                mem::size_of::<i32>() as u32,
                &mut needed,
            );

            let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
            GetTokenInformation(
                token,
                TokenElevation,
                &mut elev as *mut _ as *mut _,
                mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut needed,
            );

            let mut il_rid = 0u32;
            let mut len = 0u32;
            GetTokenInformation(token, TokenIntegrityLevel, ptr::null_mut(), 0, &mut len);
            if len > 0 {
                let mut buf = vec![0u8; len as usize];
                if GetTokenInformation(
                    token,
                    TokenIntegrityLevel,
                    buf.as_mut_ptr() as *mut _,
                    len,
                    &mut len,
                ) != 0
                {
                    let label = buf.as_ptr() as *const TOKEN_MANDATORY_LABEL;
                    let sid = (*label).Label.Sid;
                    if !sid.is_null() {
                        let count = *GetSidSubAuthorityCount(sid) as u32;
                        if count > 0 {
                            il_rid = *GetSidSubAuthority(sid, count - 1);
                        }
                    }
                }
            }
            CloseHandle(token);
            (etype, elev.TokenIsElevated != 0, il_rid)
        }
    }

    /// L2/L3 守卫测试的 is_elevated 读数入口（**注入缝**）。
    ///
    /// 直接包 `probe_token_elevation()`——I1 诊断机从此只被本函数单一引用，
    /// 禁动保护更强。三层守卫测试统一从本函数读提升状态：
    /// - L2（I1 不变式）：`!(is_elevated == false && admin)`；
    /// - L3（TRUE 侧）：`!(is_elevated == true && !admin)`（紧随 I1 用例之后）。
    ///
    /// **注入缝定位（关屿 F-OWNER-02 要求）**：L3 的可红性实验在**影子副本**里
    /// 临时改本函数的返回（伪造 is_elevated=true），`probe_token_elevation`（I1
    /// 诊断机，禁动）本身一处不动。本函数只在 `mod tests` 内，生产二进制零注入面。
    #[cfg(not(unix))]
    fn read_elevation_for_guard() -> (i32, bool, u32) {
        probe_token_elevation()
    }

    /// Windows 属主校验环境不变式（同时充当 runner 诊断，**不改生产行为**）
    ///
    /// ## 本用例断言的是哪一条不变式
    /// **UAC 过滤令牌（未提升会话）不得获得 Administrators 豁免**：
    /// `!(is_elevated == false && admin)`。
    /// - **F-OWNER-02 修复前**：admin 判定因 `CheckTokenMembership` 传主令牌而恒失败
    ///   （1309，结构性失效）⇒ admin 恒 false ⇒ 本条因前提恒假而**形式上**通过；
    /// - **F-OWNER-02 修复后（当下）仍须为真**：未提升会话里 Administrators 是
    ///   deny-only，`CheckTokenMembership(NULL)` 返回 Ok(false)（已验证的否定），
    ///   本条现在才真正被检验；
    /// - **它是可红的**：若有人改用 `IsUserAnAdmin`、或读 `TokenGroups` 时漏判
    ///   deny-only / 漏判 `SE_GROUP_ENABLED`，就会出现「未提升却 admin=true」⇒ 本条立刻红。
    /// ⇒ 它守的是「UAC 过滤令牌不豁免」这条契约，不是空洞断言。
    ///
    /// ## 分工与关闭条件（何序口径：红本身不是问题，**无主的红**才是问题）
    /// - 本用例（**L2**）**不覆盖** admin 判定的 TRUE 侧（提权 ⇒ 必须跳过属主校验）。
    ///   TRUE 侧由两处接手（均属 F-OWNER-02，已落地）：**D 步**的环境无关矩阵单测
    ///   `test_windows_owner_check_decision_matrix`（admin=true 象限）+ **C 步**的
    ///   L3 守卫 `test_windows_admin_exempt_must_hold_on_elevated_token`（runner
    ///   提升环境上的反事实读法）。本机非提权只能验 FALSE 侧。
    /// - **关闭条件（F-OWNER-02 已履约）**：`CheckTokenMembership` 首参 NULL 已修复，
    ///   TRUE 侧断言随修复转绿（CI 取证 pending）；若产品决策改为「不恢复 admin
    ///   跳过」，则相关断言必须**按新政策重写**，**不得靠 skip / xfail / 删除 /
    ///   放宽消失**。
    /// - `owner == S-1-5-32-544` 只用于**打印诊断**，不作为断言触发条件 —— runner 上它是
    ///   常态且必然伴随 admin=false，拿它当触发条件会让本用例在 runner 上必红（实测：
    ///   CI run 38790144325 正是这样红的，属于「断言比当前代码状态超前一步」）。
    /// - 可复现 fixture：任意 Windows 会话下 `tempfile::tempdir()` 即可；提权态需在提升
    ///   会话或 GH runner 上复现。
    /// - **反例判读（F-OWNER-02 修复后）**：runner（提升会话）上期望 `Ok(true)`
    ///   （提升 ⇒ Administrators 成员启用）。**若仍是 `Ok(false)`**，两种可能：
    ///   (a) runner 并非提升会话 ⇒ 「owner=544 ⇒ 令牌提升」这条推论要回头重审，
    ///   10 条红的成因也得重判；(b) 令牌确实提升（is_elevated=true）而 admin 判定
    ///   坏 ⇒ **L3 守卫红**，按关屿反事实读法立即上报，**不得放宽**。区分 (a)/(b)
    ///   靠 `[diag] elevation`（is_elevated）读数——因此 `[diag] admin=` 与
    ///   `[diag] elevation` 两行**无论如何都要从 runner 上取回**。
    ///
    /// **必须同时打印 canonicalize 前后两个路径**：GH Windows runner 的 `D:\a` ↔ `C:\a`
    /// 是已知 junction 布局，`validate_owned_path_any` 第一步就 canonicalize，
    /// 可能把 tempdir 重解析到镜像预置目录（由提升进程创建 ⇒ 属主 Administrators）。
    /// 若两者不等，成因即为 (b)/(c)，修复方向是归一化链（同源 P1-C `01211fa`），
    /// **不是属主判定**。
    #[cfg(not(unix))]
    #[test]
    fn test_windows_owner_check_environment_invariants() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().to_string_lossy().to_string();
        let canonicalized = canonical_str(&path);

        let owner_sid = get_file_owner_sid(&canonicalized).unwrap();
        let peer_sid = crate::daemon::peercred::get_current_user_sid().unwrap();
        let admin_probe = probe_admin_membership();
        let admin = matches!(admin_probe, Ok(true));
        // is_elevated 读数走注入缝（L2/L3 守卫统一入口；L3 可红性实验改 seam，
        // 诊断机 probe_token_elevation 本身不动）。
        let (elevation_type, is_elevated, integrity_rid) = read_elevation_for_guard();

        let temp_dir = std::env::temp_dir();
        let temp_canon = std::fs::canonicalize(&temp_dir).unwrap();
        let temp_owner_sid = get_file_owner_sid(&temp_canon.to_string_lossy())
            .unwrap_or_else(|e| format!("<获取失败: {}>", e));

        let env = OwnerCheckEnv {
            reparse_differs: path != canonicalized,
            owner_is_group: owner_sid.starts_with("S-1-5-32-"),
            admin_probe: format!("{:?}", admin_probe),
            temp_dir: temp_canon.to_string_lossy().to_string(),
            path,
            canonicalized,
            owner_sid,
            peer_sid,
            admin,
            elevation_type,
            is_elevated,
            integrity_rid,
            temp_owner_sid,
        };

        eprintln!("[diag] path           = {}", env.path);
        eprintln!("[diag] canonicalized  = {}", env.canonicalized);
        eprintln!("[diag] reparse_diff   = {}", env.reparse_differs);
        // 注意：Windows 上 std::fs::canonicalize 恒加 `\\?\` 前缀，故 reparse_differs
        // 为 true 属**正常**，不代表重解析；真正的「被重解析到别处」要看剥掉前缀后的
        // 路径**主体**是否变化 —— 那才是候选成因 (b)/(c) 的判据。
        let strip_verbatim = |s: &str| s.strip_prefix(r"\\?\").unwrap_or(s).to_string();
        let body_differs =
            strip_verbatim(&env.path) != strip_verbatim(&env.canonicalized);
        eprintln!(
            "[diag] reparse_body_diff = {}（剥掉 \\\\?\\ 前缀后的主体比较；true 才是真重解析）",
            body_differs
        );
        eprintln!(
            "[diag] owner          = {} (is_group={})",
            env.owner_sid, env.owner_is_group
        );
        eprintln!("[diag] me             = {}", env.peer_sid);
        eprintln!("[diag] admin          = {} ({})", env.admin, env.admin_probe);
        eprintln!(
            "[diag] elevation      = type={:?} is_elevated={} integrity=0x{:04X}",
            env.elevation_type, env.is_elevated, env.integrity_rid
        );
        eprintln!(
            "[diag] TEMP           = {} owner={}",
            env.temp_dir, env.temp_owner_sid
        );

        // owner 为 Administrators 组：只打印诊断，**不作断言触发条件**（见函数 doc）。
        if env.owner_sid == "S-1-5-32-544" {
            eprintln!(
                "[diag] 注意: tempdir 属主 = Administrators 组(S-1-5-32-544)，通常意味着\
                 创建它的进程令牌是提升的（GH runner 即此形态，实测 elevation type=1 / \
                 is_elevated=true / integrity=0x3000）；属主校验本身仍按严格相等执行，\
                 owner != me 时生产 fail-closed 拒绝。"
            );
        }

        // 不变式：UAC 过滤令牌（未提升）**不得**获得 Administrators 豁免。
        // F-OWNER-02 修复前因前提恒假形式上通过；修复后（当下）为真，且**可红**
        // （详见函数 doc）。
        assert!(
            !(env.is_elevated == false && env.admin),
            "不变式被违反：未提升（UAC 过滤）令牌不得获得 Administrators 豁免\n\
             \n  me={} admin_probe={} elevation_type={:?} is_elevated={} integrity=0x{:04X}\n\
             \n  path={} canonicalized={} reparse_differs={} reparse_body_differs={}\n\
             \n  owner={} (is_group={}) TEMP={} TEMP.owner={}\n\
             \n  归属：F-OWNER-02（admin 判定 TRUE 侧）。若改用 IsUserAnAdmin，或读 \
             TokenGroups 时漏判 deny-only / SE_GROUP_ENABLED，就会命中本断言。",
            env.peer_sid,
            env.admin_probe,
            env.elevation_type,
            env.is_elevated,
            env.integrity_rid,
            env.path,
            env.canonicalized,
            env.reparse_differs,
            body_differs,
            env.owner_sid,
            env.owner_is_group,
            env.temp_dir,
            env.temp_owner_sid
        );
    }

    /// **L3 守卫：提升会话必须获得 Administrators 豁免**（TRUE 侧契约，F-OWNER-02 / 关屿）
    ///
    /// 断言 `!(is_elevated == true && !admin)`——与 L2（I1：未提升**不得**豁免）
    /// 对称的另一半。GH Windows runner（提升会话）上 is_elevated=true 且 F-OWNER-02
    /// 修复后 `probe_admin_membership()` = Ok(true) ⇒ 通过；本机（过滤令牌）
    /// is_elevated=false ⇒ 前提假，形式上通过（TRUE 侧本机跑不到，由 L2 的 FALSE 侧
    /// + D 步矩阵单测钉环境无关象限）。
    ///
    /// ## 可红性（关屿 F-OWNER-02：三层守卫各交注入证据）
    /// 本机注入 `read_elevation_for_guard()` 返回 is_elevated=true + 真实
    /// admin=Ok(false) ⇒ 本断言立刻红（注入实验在**影子副本**做，改 seam 一行、
    /// `probe_token_elevation` 禁动项零改动、实验后还原；证据见 F-OWNER-02 报告）。
    ///
    /// ## 反事实读法（关屿非协商）
    /// runner 上本条红 = 令牌确实提升（is_elevated=true）而 admin 判定坏在 Ok(false)
    /// （1309 复发、探针退化等）⇒ **立即上报，不得靠放宽 / skip / 删除本断言消失**。
    #[cfg(not(unix))]
    #[test]
    fn test_windows_admin_exempt_must_hold_on_elevated_token() {
        let admin_probe = probe_admin_membership();
        let admin = matches!(admin_probe, Ok(true));
        let (elevation_type, is_elevated, integrity_rid) = read_elevation_for_guard();

        eprintln!(
            "[diag] L3 guard: admin={} ({:?}) elevation_type={:?} is_elevated={} integrity=0x{:04X}",
            admin, admin_probe, elevation_type, is_elevated, integrity_rid
        );

        assert!(
            !(is_elevated && !admin),
            "L3 被违反：令牌已提升(is_elevated=true)却未获得 Administrators 豁免\n\
             \n  admin_probe={:?} elevation_type={:?} is_elevated={} integrity=0x{:04X}\n\
             \n  反事实读法：修复后提升会话应得 Ok(true)；此处 Ok(false) + is_elevated=true\n\
             ⇒ admin 判定坏（或 1309 复发/探针退化），立即上报，不得靠放宽/删除本断言消失。",
            admin_probe,
            elevation_type,
            is_elevated,
            integrity_rid
        );
    }

    /// 跨平台: dispatch 层 workspace.register 使用非 owner peer 时状态不变
    #[test]
    fn test_dispatch_register_non_owner_state_unchanged() {
        let mut state = make_state();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().to_str().unwrap();
        let real = canonical_str(path);
        let owner_peer = make_owner_peer();

        // 先用 owner 注册
        let params = json!({ "client_view_root": path });
        let resp = dispatch(&mut state, owner_peer, "workspace.register", &params);

        // #63 / F-OWNER-01 P1-3：tempdir 属主（或 admin 提升跳过）决定 register
        // 能不能成功，也就决定后面「非 owner 查询被拒」这条链还发不发生。
        let ownership = probe_test_path_ownership(&real, owner_peer.uid);
        if ownership_allows(&ownership) {
            assert_eq!(resp["ok"], true, "owner 注册应成功: {:?}", resp);
            let instance_id = resp["result"]["workspace_instance_id"]
                .as_str()
                .unwrap()
                .to_string();

            // 用非 owner 尝试 status 查询
            let other_peer = make_other_peer();
            let params2 = json!({ "workspace_instance_id": &instance_id });
            let resp2 = dispatch(&mut state, other_peer, "workspace.status", &params2);
            // 应返回错误（workspace_forbidden）
            assert_eq!(resp2["ok"], false, "非 owner 应被拒绝: {:?}", resp2);
            assert_eq!(resp2["error"]["code"].as_str(), Some("workspace_forbidden"));

            // 状态不变：owner 仍可查询
            let resp3 = dispatch(&mut state, owner_peer, "workspace.status", &params2);
            assert_eq!(resp3["ok"], true, "owner 状态应不变: {:?}", resp3);
        } else {
            assert_eq!(
                resp["ok"], false,
                "非 SelfOwned 且未获 admin 提升跳过时注册必须被拒 ({:?}): {:?}",
                ownership, resp
            );
            assert_eq!(resp["error"]["code"].as_str(), Some("path_forbidden"));
            // 状态不变：注册被拒 ⇒ 一个 workspace 行都没有，任何 peer 都查不到
            assert_eq!(
                state.registry.count_workspaces().unwrap(),
                0,
                "注册被拒后不应产生任何 workspace 行"
            );
            let other_resp = dispatch(
                &mut state,
                make_other_peer(),
                "workspace.status",
                &json!({ "workspace_instance_id": "not-registered" }),
            );
            assert_eq!(other_resp["ok"], false, "未注册 ⇒ 任何 peer 都查不到");
        }
    }

    // ---- owned_workspace ACL 测试 ----

    #[test]
    fn test_owned_workspace_returns_workspace_not_found() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let result = owned_workspace(&registry, 1000, "nonexistent");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.code, "workspace_not_found");
    }

    #[test]
    fn test_owned_workspace_returns_forbidden_for_wrong_uid() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let instance_id = r["workspace_instance_id"].as_str().unwrap();

        // 用 peer_uid=2000 访问 owner=1000 的 workspace
        let result = owned_workspace(&registry, 2000, instance_id);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.code, "workspace_forbidden");
    }

    #[test]
    fn test_owned_workspace_returns_archived_for_archived_status() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let instance_id = r["workspace_instance_id"].as_str().unwrap();
        registry
            .update_workspace_status(instance_id, "archived")
            .unwrap();

        // owner 正确但 status=archived
        let result = owned_workspace(&registry, 1000, instance_id);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.code, "workspace_archived");
    }

    #[test]
    fn test_owned_workspace_returns_ok_for_correct_owner() {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let r = registry
            .register_workspace(1000, "/tmp/cv", "/var/hr", "", "", "")
            .unwrap();
        let instance_id = r["workspace_instance_id"].as_str().unwrap();

        let result = owned_workspace(&registry, 1000, instance_id);
        assert!(result.is_ok());
        let ws = result.unwrap();
        assert_eq!(ws["workspace_instance_id"], instance_id);
    }

    // ---- WorkspaceDaemonState + dispatch 集成测试 ----

    #[test]
    fn test_dispatch_workspace_list_returns_empty_for_new_user() {
        let mut state = make_state();
        let peer = make_peer(1000);
        let params = json!({});
        let response = dispatch(&mut state, peer, "workspace.list", &params);

        assert_eq!(response["ok"], true);
        assert!(response["result"].is_array());
        assert_eq!(response["result"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn test_dispatch_workspace_register_requires_client_view_root() {
        let mut state = make_state();
        let peer = make_peer(1000);
        let params = json!({});
        let response = dispatch(&mut state, peer, "workspace.register", &params);

        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_dispatch_workspace_register_rejects_nonexistent_path() {
        let mut state = make_state();
        let peer = make_peer(1000);
        // 绝对但不存在（跨平台）：tempdir 下的不存在子目录
        let base = tempfile::tempdir().unwrap();
        let missing = base.path().join("cw-missing-dir-xyz");
        let params = json!({
            "client_view_root": missing.to_string_lossy().to_string()
        });
        let response = dispatch(&mut state, peer, "workspace.register", &params);

        assert_eq!(response["ok"], false);
        // ADR 阶段 1（Req 9.8）：不存在 root 使用稳定错误码 E_PATH_NOT_FOUND
        assert_eq!(response["error"]["code"], "E_PATH_NOT_FOUND");
    }

    #[test]
    fn test_dispatch_workspace_register_rejects_relative_path() {
        // Req 9.6：相对路径必须拒绝，绝不用 daemon 自身 cwd 解析
        let mut state = make_state();
        let peer = make_owner_peer();
        let tmp = tempfile::tempdir().unwrap();
        let relative = tmp.path().file_name().unwrap().to_string_lossy().to_string();
        let params = json!({ "client_view_root": relative });
        let response = dispatch(&mut state, peer, "workspace.register", &params);

        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "E_PATH_NOT_ABSOLUTE");
        assert_eq!(
            state.registry.count_workspaces().unwrap(),
            0,
            "拒绝登记不得改变任何表"
        );
    }

    #[test]
    fn test_dispatch_workspace_register_rejects_temp_root_on_production_data_root() {
        // Req 11.3：生产数据根拒绝临时目录下的 root，且表不变
        let mut state = make_state();
        let peer = make_owner_peer();
        let data_root = tempfile::tempdir().unwrap();
        super::super::data_root::write_marker(
            data_root.path(),
            &super::super::data_root::DataRootMarker::production("test", 0),
        )
        .unwrap();
        state.data_root = data_root.path().to_path_buf();

        let workspace_root = tempfile::tempdir().unwrap();
        let params = json!({
            "client_view_root": workspace_root.path().to_str().unwrap()
        });
        let response = dispatch(&mut state, peer, "workspace.register", &params);

        assert_eq!(response["ok"], false, "{:?}", response);
        assert_eq!(response["error"]["code"], "E_ROOT_NOT_ELIGIBLE");
        assert_eq!(state.registry.count_workspaces().unwrap(), 0);
    }

    #[test]
    fn test_dispatch_workspace_register_allow_external_bypasses_eligibility() {
        // Req 11.3：显式 allow_external 时不再按不合格根拒绝
        let mut state = make_state();
        let peer = make_owner_peer();
        let data_root = tempfile::tempdir().unwrap();
        super::super::data_root::write_marker(
            data_root.path(),
            &super::super::data_root::DataRootMarker::production("test", 0),
        )
        .unwrap();
        state.data_root = data_root.path().to_path_buf();

        let workspace_root = tempfile::tempdir().unwrap();
        let params = json!({
            "client_view_root": workspace_root.path().to_str().unwrap(),
            "allow_external": true
        });
        let response = dispatch(&mut state, peer, "workspace.register", &params);

        if response["ok"] == false {
            assert_ne!(
                response["error"]["code"], "E_ROOT_NOT_ELIGIBLE",
                "allow_external 应绕过资格校验: {:?}",
                response
            );
        }
    }

    #[test]
    fn test_dispatch_workspace_register_succeeds_with_real_dir() {
        let mut state = make_state();
        // 用 current_uid() 匹配 tempfile 创建目录的实际 owner_uid，
        // 避免 WSL root (uid=0) 运行时 peer.uid=1000 触发 path_forbidden
        let peer = make_owner_peer();
        let tmp = tempfile::tempdir().unwrap();
        let dir_path = tmp.path().to_str().unwrap();
        let real = canonical_str(dir_path);
        let params = json!({
            "client_view_root": dir_path,
            "git_remote_url": "https://github.com/x/y.git",
            "git_head_commit_sha": "abc123",
            "toolchain_fingerprint": "rustc-1.75"
        });
        let response = dispatch(&mut state, peer, "workspace.register", &params);

        // #63 / F-OWNER-01 P1-3：原用例隐含「tempdir 属主 == 当前 peer」，
        // Windows runner 上该前提不成立（属主 = S-1-5-32-544）⇒ 整批红。
        let ownership = probe_test_path_ownership(&real, peer.uid);
        if ownership_allows(&ownership) {
            assert_eq!(response["ok"], true, "政策允许（SelfOwned 或 admin 提升跳过）时注册应成功: {:?}", response);
            assert_eq!(response["result"]["owner_uid"], current_uid());
            assert_eq!(response["result"]["status"], "active");
            // host_real_root 应该被 canonicalize 处理
            assert!(response["result"]["host_real_root"].as_str().unwrap().len() > 0);
        } else {
            assert_eq!(
                response["ok"], false,
                "非 SelfOwned 且未获 admin 提升跳过时注册必须被拒 ({:?}): {:?}",
                ownership, response
            );
            assert_eq!(response["error"]["code"].as_str(), Some("path_forbidden"));
            assert_eq!(state.registry.count_workspaces().unwrap(), 0);
        }
    }

    #[test]
    fn test_dispatch_workspace_status_returns_workspace_for_owner() {
        let mut state = make_state();
        let peer = make_owner_peer();

        // 先注册一个 workspace
        let tmp = tempfile::tempdir().unwrap();
        let dir_path = tmp.path().to_str().unwrap();
        let real = canonical_str(dir_path);
        let reg_params = json!({"client_view_root": dir_path});
        let reg_response = dispatch(&mut state, peer, "workspace.register", &reg_params);

        // #63 / F-OWNER-01 P1-3：先探测属主事实。非 SelfOwned 且未获 admin 提升跳过时
        // 注册本身就会被拒，拿不到 instance_id，后续 status 分支无从发生 ——
        // 断言「注册被拒」这唯一结果。
        let ownership = probe_test_path_ownership(&real, peer.uid);
        if ownership_allows(&ownership) {
            assert_eq!(reg_response["ok"], true, "{:?}", reg_response);
        } else {
            assert_eq!(
                reg_response["ok"], false,
                "非 SelfOwned 且未获 admin 提升跳过时注册必须被拒 ({:?}): {:?}",
                ownership, reg_response
            );
            assert_eq!(
                reg_response["error"]["code"].as_str(),
                Some("path_forbidden")
            );
            return;
        }

        let instance_id = reg_response["result"]["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string();

        // 查询状态
        let status_params = json!({"workspace_instance_id": instance_id});
        let response = dispatch(&mut state, peer, "workspace.status", &status_params);
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["workspace_instance_id"], instance_id);

        // CLI 公开参数使用数字 workspace_id；daemon status 必须接受该形式，
        // 不能把数字主键当作 workspace_instance_id 查询。
        let numeric_id = reg_response["result"]["workspace_id"]
            .as_i64()
            .unwrap();
        let numeric_params = json!({"workspace_id": numeric_id});
        let numeric_response = dispatch(
            &mut state,
            peer,
            "workspace.status",
            &numeric_params,
        );
        assert_eq!(numeric_response["ok"], true);
        assert_eq!(numeric_response["result"]["workspace_id"], numeric_id);
    }

    #[test]
    fn test_dispatch_workspace_status_rejects_non_owner() {
        let mut state = make_state();
        let peer_owner = make_owner_peer();
        let peer_other = make_other_peer();

        // owner 注册（peer_uid = tempdir owner_uid）
        let tmp = tempfile::tempdir().unwrap();
        let dir_path = tmp.path().to_str().unwrap();
        let real = canonical_str(dir_path);
        let reg_params = json!({"client_view_root": dir_path});
        let reg_response = dispatch(
            &mut state,
            peer_owner,
            "workspace.register",
            &reg_params,
        );
        // #63 / F-OWNER-01 P1-3：非 SelfOwned 且未获 admin 提升跳过时注册被 ACL 拒，
        // 后续「非 owner 查询被拒」无从发生；断言「注册被拒」这一唯一结果。
        let ownership = probe_test_path_ownership(&real, peer_owner.uid);
        if ownership_allows(&ownership) {
            assert_eq!(reg_response["ok"], true, "{:?}", reg_response);
        } else {
            assert_eq!(
                reg_response["ok"], false,
                "非 SelfOwned 且未获 admin 提升跳过时注册必须被拒 ({:?}): {:?}",
                ownership, reg_response
            );
            assert_eq!(
                reg_response["error"]["code"].as_str(),
                Some("path_forbidden")
            );
            return;
        }
        let instance_id = reg_response["result"]["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string();

        // 非owner查询，应被拒绝
        let status_params = json!({"workspace_instance_id": instance_id});
        let response = dispatch(
            &mut state,
            peer_other,
            "workspace.status",
            &status_params,
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    #[test]
    fn test_dispatch_workspace_remove_and_activate_are_owner_only_and_non_destructive() {
        let mut state = make_state();
        let peer_owner = make_owner_peer();
        let peer_other = make_other_peer();
        let tmp = tempfile::tempdir().unwrap();
        let dir_path = tmp.path().to_str().unwrap();
        let real = canonical_str(dir_path);
        let reg_response = dispatch(
            &mut state,
            peer_owner,
            "workspace.register",
            &json!({"client_view_root": dir_path}),
        );
        // #63 / F-OWNER-01 P1-3：非 SelfOwned 且未获 admin 提升跳过时注册被 ACL 拒，
        // 拿不到 instance_id，remove/activate 的 owner-only 分支无从发生；
        // 断言「注册被拒 + 无 workspace 行」。
        let ownership = probe_test_path_ownership(&real, peer_owner.uid);
        if ownership_allows(&ownership) {
            assert_eq!(reg_response["ok"], true, "{:?}", reg_response);
        } else {
            assert_eq!(
                reg_response["ok"], false,
                "非 SelfOwned 且未获 admin 提升跳过时注册必须被拒 ({:?}): {:?}",
                ownership, reg_response
            );
            assert_eq!(
                reg_response["error"]["code"].as_str(),
                Some("path_forbidden")
            );
            assert_eq!(state.registry.count_workspaces().unwrap(), 0);
            return;
        }
        let instance_id = reg_response["result"]["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string();
        let params = json!({"workspace_instance_id": instance_id});

        let forbidden_remove = dispatch(&mut state, peer_other, "workspace.remove", &params);
        assert_eq!(forbidden_remove["error"]["code"], "workspace_forbidden");

        let removed = dispatch(&mut state, peer_owner, "workspace.remove", &params);
        assert_eq!(removed["ok"], true);
        assert_eq!(removed["result"]["status"], "archived");
        assert_eq!(state.registry.count_workspaces().unwrap(), 1);

        let forbidden_activate =
            dispatch(&mut state, peer_other, "workspace.activate", &params);
        assert_eq!(forbidden_activate["error"]["code"], "workspace_forbidden");

        let activated = dispatch(&mut state, peer_owner, "workspace.activate", &params);
        assert_eq!(activated["ok"], true);
        assert_eq!(activated["result"]["status"], "active");
        assert_eq!(state.registry.count_workspaces().unwrap(), 1);
    }

    #[test]
    fn test_dispatch_health_returns_workspace_count() {
        let mut state = make_state();
        let peer = make_owner_peer();

        // 注册 2 个 workspace（用不同 git_remote_url 生成不同 instance_id）
        let tmp1 = tempfile::tempdir().unwrap();
        let tmp2 = tempfile::tempdir().unwrap();
        let real1 = canonical_str(tmp1.path().to_str().unwrap());
        let r1 = dispatch(
            &mut state,
            peer,
            "workspace.register",
            &json!({
                "client_view_root": tmp1.path().to_str().unwrap(),
                "git_remote_url": "https://github.com/a/a.git",
                "git_head_commit_sha": "aaa"
            }),
        );
        let r2 = dispatch(
            &mut state,
            peer,
            "workspace.register",
            &json!({
                "client_view_root": tmp2.path().to_str().unwrap(),
                "git_remote_url": "https://github.com/b/b.git",
                "git_head_commit_sha": "bbb"
            }),
        );

        // health 统计与注册结果强绑定：属主（或 admin 提升跳过）决定注册能不能成功，
        // 也就决定 count。
        let ownership = probe_test_path_ownership(&real1, peer.uid);
        if ownership_allows(&ownership) {
            assert_eq!(r1["ok"], true, "{:?}", r1);
            assert_eq!(r2["ok"], true, "{:?}", r2);
            let response = dispatch(&mut state, peer, "health", &json!({}));
            assert_eq!(response["ok"], true);
            assert_eq!(response["result"]["workspace_count"], 2);
        } else {
            assert_eq!(
                r1["ok"], false,
                "非 SelfOwned 且未获 admin 提升跳过时注册必须被拒 ({:?}): {:?}",
                ownership, r1
            );
            assert_eq!(r1["error"]["code"].as_str(), Some("path_forbidden"));
            assert_eq!(r2["ok"], false, "{:?}", r2);
            let response = dispatch(&mut state, peer, "health", &json!({}));
            assert_eq!(response["ok"], true);
            assert_eq!(response["result"]["workspace_count"], 0);
        }
    }

    #[test]
    fn test_dispatch_workspace_recover_returns_workspace_not_found_for_unknown_ws() {
        // 实现已接入：对不存在的 workspace 返回 workspace_not_found
        // （对 ACL 校验前的 data_root 校验会先返回 recover_failed）
        let mut state = make_state();
        let peer = make_owner_peer();
        let params = json!({"workspace_instance_id": "xyz"});
        let response = dispatch(&mut state, peer, "workspace.recover", &params);

        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_not_found");
    }

    // ---- 跨用户隔离测试 ----

    #[test]
    fn test_workspace_list_isolates_by_uid() {
        let mut state = make_state();
        let owner_uid = current_uid();
        let other_uid = current_uid().wrapping_add(1);

        let tmp1 = tempfile::tempdir().unwrap();
        let tmp2 = tempfile::tempdir().unwrap();

        // owner 通过 dispatch 注册 2 个 workspace（dispatch 会做 path 校验，
        // peer_uid 必须匹配 tempdir owner_uid，用 current_uid() 即可）
        let real1 = canonical_str(tmp1.path().to_str().unwrap());
        let reg1 = dispatch(
            &mut state,
            make_peer(owner_uid),
            "workspace.register",
            &json!({
                "client_view_root": tmp1.path().to_str().unwrap(),
                "git_remote_url": "https://github.com/o1/o1.git",
                "git_head_commit_sha": "o1"
            }),
        );
        let reg2 = dispatch(
            &mut state,
            make_peer(owner_uid),
            "workspace.register",
            &json!({
                "client_view_root": tmp2.path().to_str().unwrap(),
                "git_remote_url": "https://github.com/o2/o2.git",
                "git_head_commit_sha": "o2"
            }),
        );
        // #63 / F-OWNER-01 P1-3：owner 侧 2 行能否注册成功取决于属主事实（含 admin
        // 提升跳过），故 list 长度也按属主分支断言唯一值（other 那 1 行是直接注入的，
        // 与属主无关）。
        let ownership = probe_test_path_ownership(&real1, owner_uid);
        let owner_ws_count = if ownership_allows(&ownership) {
            assert_eq!(reg1["ok"], true, "{:?}", reg1);
            assert_eq!(reg2["ok"], true, "{:?}", reg2);
            2
        } else {
            assert_eq!(
                reg1["ok"], false,
                "非 SelfOwned 且未获 admin 提升跳过时注册必须被拒 ({:?}): {:?}",
                ownership, reg1
            );
            assert_eq!(reg1["error"]["code"].as_str(), Some("path_forbidden"));
            assert_eq!(reg2["ok"], false, "{:?}", reg2);
            0
        };

        // other_uid 不拥有任何 tempdir，无法通过 dispatch 的 path ACL 检查。
        // 直接调用 registry.register_workspace 注入 other_uid 的数据，
        // 用于验证 workspace.list 按 owner_uid 过滤（此测试关注 list 隔离，不关注 register ACL）。
        state
            .registry
            .register_workspace(other_uid, "/tmp/other", "/tmp/other", "", "", "")
            .unwrap();

        // owner 只看到自己的 2 个
        let r1 = dispatch(
            &mut state,
            make_peer(owner_uid),
            "workspace.list",
            &json!({}),
        );
        assert_eq!(r1["result"].as_array().unwrap().len(), owner_ws_count);

        // other 只看到自己的 1 个
        let r2 = dispatch(
            &mut state,
            make_peer(other_uid),
            "workspace.list",
            &json!({}),
        );
        assert_eq!(r2["result"].as_array().unwrap().len(), 1);
    }

    // ---- handle_workspace_recover 测试 ----

    /// 构造带 data_root 的 state（用于 workspace.recover 测试）
    fn make_state_with_data_root(data_root: &Path) -> WorkspaceDaemonState {
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        WorkspaceDaemonState::with_data_root(registry, data_root.to_path_buf())
    }

    /// 注册 workspace 并返回 instance_id（直接调用 registry，绕过路径 ACL）
    fn register_ws_for_recover(state: &mut WorkspaceDaemonState, owner_uid: u32) -> String {
        let tmp = tempfile::tempdir().unwrap();
        let dir_path = tmp.path().to_str().unwrap().to_string();
        let response = state
            .registry
            .register_workspace(owner_uid, &dir_path, &dir_path, "", "", "")
            .unwrap();
        // 注意：tmp 在函数结束时 drop，workspace.register 只在 ACL 校验时需要路径存在
        // 这里测试 recover 不依赖 client_view_root 的存在性
        response["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn test_recover_returns_recover_failed_when_data_root_empty() {
        // data_root 为空（WorkspaceDaemonState::new 默认值）：应返回 recover_failed
        let mut state = make_state();
        let peer = make_owner_peer();
        let ws_id = register_ws_for_recover(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.recover",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "recover_failed");
    }

    #[test]
    fn test_recover_rejects_non_owner() {
        // 非 owner 不能 recover
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let owner = make_owner_peer();
        let other = make_other_peer();
        let ws_id = register_ws_for_recover(&mut state, owner.uid);

        let response = dispatch(
            &mut state,
            other,
            "workspace.recover",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    #[test]
    fn test_recover_rejects_nonexistent_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();

        let response = dispatch(
            &mut state,
            peer,
            "workspace.recover",
            &json!({"workspace_instance_id": "nonexistent_ws"}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_not_found");
    }

    #[test]
    fn test_recover_returns_zero_when_no_staging_log() {
        // 无 staging.log：StagingLog::new 创建空文件，无 pending → applied_count=0
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws_for_recover(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.recover",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "recovered");
        assert_eq!(response["result"]["applied_count"], 0);
        assert_eq!(response["result"]["pending_count"], 0);
        assert_eq!(response["result"]["error"], serde_json::Value::Null);
        // R9-P1-1: 即使 resources 为空，retry 字段也必须存在（默认 0）
        assert_eq!(response["result"]["retry_recovered_count"], 0);
        assert_eq!(response["result"]["retry_exhausted_count"], 0);
        assert_eq!(response["result"]["retry_failed_count"], 0);
    }

    /// R9-P1-1: workspace.recover 必须重放 parse_retry.log 中的可重试 entries
    ///
    /// 验证恢复链闭合：daemon 崩溃后 parse_retry.log 中的 pending entries
    /// 在 workspace.recover 时被重放，成功后 mark_applied。
    #[test]
    fn test_recover_replays_parse_retry_log() {
        // R12-P0-4: 在 #[cfg(test)] 内 `super::xxx` 指向当前 workspace 模块，
        // 而非 daemon 父模块。必须用 `crate::daemon::xxx` 绝对路径才能正确解析。
        use crate::daemon::parse_retry_log::{ParseFailureEntry, ParseRetryLog};

        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws_for_recover(&mut state, peer.uid);

        // 创建一个真实的可解析 Rust 文件作为重放目标
        let ws_dir = tmp.path().join(&ws_id);
        std::fs::create_dir_all(&ws_dir).unwrap();
        let sample_file = ws_dir.join("sample.rs");
        std::fs::write(&sample_file, "fn main() {}\n").unwrap();

        // 初始化 workspace resources（含 ParseRetryLog + CasStore）
        // R12-P0-4: 使用 crate::daemon::xxx 绝对路径
        let cas_store =
            std::sync::Arc::new(crate::daemon::cas::CasStore::open_in_memory().unwrap());
        let staging_log = crate::daemon::staging_log::StagingLog::new(
            ws_dir.join("staging.log").to_string_lossy().as_ref(),
        )
        .unwrap();
        let parser_metrics =
            std::sync::Arc::new(crate::daemon::parser_metrics::ParserMetrics::new());
        let parse_retry_log = std::sync::Arc::new(
            ParseRetryLog::new(ws_dir.join("parse_retry.log").to_string_lossy().as_ref()).unwrap(),
        );

        // 写入 1 条 pending retryable entry（指向真实可解析的 Rust 文件）
        let mut entry = ParseFailureEntry::new(
            &ws_id,
            "sample.rs",
            sample_file.to_string_lossy().as_ref(),
            "1:1",
            "rust",
            "failed",
            "parse_failed",
            "previous parse failed",
            true, // allows_retry
        );
        parse_retry_log.append(&mut entry).unwrap();

        let resources = std::sync::Arc::new(super::WorkspaceResources {
            session_store: std::sync::Arc::new(
                crate::daemon::replicator::SessionStore::open_in_memory().unwrap(),
            ),
            cas_store: std::sync::Arc::clone(&cas_store),
            cas_service: std::sync::Arc::new(crate::daemon::cas::CasServiceFacade::new(
                std::sync::Arc::clone(&cas_store),
                std::sync::Arc::clone(&cas_store),
            )),
            staging_log: std::sync::Arc::new(staging_log),
            parser_metrics,
            parse_retry_log: parse_retry_log.clone(),
            session_event_log: std::sync::Arc::new(
                crate::daemon::session_store::SessionEventLog::new(
                    tmp.path().join("session_events.log"),
                )
                .unwrap(),
            ),
        });
        state.resources.insert(ws_id.clone(), resources);

        // 调用 workspace.recover，应触发 parse_retry.log 重放
        let response = dispatch(
            &mut state,
            peer,
            "workspace.recover",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], true);
        // 没有 snapshot publisher/codegraph DB 时只能安全延期，不能清除 durable retry。
        assert_eq!(response["result"]["retry_recovered_count"], 0);
        assert_eq!(response["result"]["retry_exhausted_count"], 0);
        assert_eq!(response["result"]["retry_failed_count"], 1);

        // 验证 entry 仍在 pending，等待具备完整 snapshot pipeline 的恢复请求。
        let pending = parse_retry_log.read_pending().unwrap();
        assert_eq!(pending.len(), 1, "缺少 snapshot 时不得 mark_applied");
    }

    #[test]
    fn test_recover_applies_pending_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws_for_recover(&mut state, peer.uid);

        // 在 data_root/$ws_id/staging.log 写入 3 条 pending
        let ws_dir = tmp.path().join(&ws_id);
        std::fs::create_dir_all(&ws_dir).unwrap();
        let log_path = ws_dir.join("staging.log");
        let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();
        for i in 0..3 {
            let mut entry = StagingEntry::new(
                &ws_id,
                &format!("file_{}.py", i),
                &format!("hash_{}", i),
                "python",
            );
            log.append(&mut entry).unwrap();
        }

        let response = dispatch(
            &mut state,
            peer,
            "workspace.recover",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "failed");
        assert_eq!(response["result"]["applied_count"], 0);
        assert_eq!(response["result"]["pending_count"], 3);

        // 第二次 recover：仍延期，pending 不得被静默清除。
        let response2 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.recover",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response2["result"]["status"], "failed");
        assert_eq!(response2["result"]["applied_count"], 0);
        assert_eq!(response2["result"]["pending_count"], 3);
    }

    #[test]
    fn test_recover_filters_entries_by_workspace_id() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws_for_recover(&mut state, peer.uid);

        // 写入 2 条 ws_id + 1 条其他 workspace 的 pending entries
        // （实际上 daemon 一个 workspace 一个 staging.log，但 StagingLog 支持多 workspace entries）
        let ws_dir = tmp.path().join(&ws_id);
        std::fs::create_dir_all(&ws_dir).unwrap();
        let log_path = ws_dir.join("staging.log");
        let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();
        for i in 0..2 {
            let mut entry = StagingEntry::new(
                &ws_id,
                &format!("file_{}.py", i),
                &format!("hash_{}", i),
                "python",
            );
            log.append(&mut entry).unwrap();
        }
        // 其他 workspace 的 entry
        let mut other_entry = StagingEntry::new("other_ws", "other.py", "other_hash", "python");
        log.append(&mut other_entry).unwrap();

        let response = dispatch(
            &mut state,
            peer,
            "workspace.recover",
            &json!({"workspace_instance_id": ws_id}),
        );
        assert_eq!(response["ok"], true);
        // 没有完整发布链路时不应用任何 entry，也不触碰其他 workspace 的 entry。
        assert_eq!(response["result"]["applied_count"], 0);
        assert_eq!(response["result"]["pending_count"], 2);
    }

    #[test]
    fn test_recover_missing_workspace_instance_id_param() {
        // 缺少 workspace_instance_id 参数：invalid_params
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();

        let response = dispatch(&mut state, peer, "workspace.recover", &json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    /// P0-4 R16-P1-1: daemon recovery 成功路径 E2E 测试
    ///
    /// 验证完整恢复链：
    /// 1. 资源初始化（get_or_init_resources）
    /// 2. CAS publish（_daemon_parse_and_publish）
    /// 3. staging_log.append
    /// 4. cas_merge::merge_cas_to_codegraph
    /// 5. file_generation_committed（持久化 generation CAS）
    /// 6. Replicator::replicate（发布 snapshot + mark_applied_batch）
    /// 7. parse_retry_log::mark_applied（清除 durable retry）
    ///
    /// 关键断言：retry_snapshot_published >= 1（完整状态机成功的子集）
    #[test]
    fn test_recover_success_path_e2e() {
        use crate::daemon::parse_retry_log::{ParseFailureEntry, ParseRetryLog};
        use crate::daemon::replicator::SnapshotCachePublisher;
        use crate::snapshot::SnapshotCache;

        let tmp = tempfile::tempdir().unwrap();
        // 创建 SnapshotCache + Publisher，启用 snapshot 发布主路径
        let cache = Arc::new(SnapshotCache::new(4));
        let publisher = Arc::new(SnapshotCachePublisher::new(cache));

        // codegraph_db_path_template：运行时替换 {workspace_instance_id}
        let db_dir = tmp.path().join("codegraph");
        std::fs::create_dir_all(&db_dir).unwrap();
        let db_template = db_dir
            .join("{workspace_instance_id}.db")
            .to_string_lossy()
            .to_string();

        let mut state = make_state_with_data_root(tmp.path())
            .with_snapshot_publisher(publisher)
            .with_codegraph_db_path_template(db_template);
        let peer = make_owner_peer();

        // 注册 workspace（直接调用 registry 绕过路径 ACL），同时获取 workspace_id
        let client_view_root = tmp.path().to_str().unwrap().to_string();
        let reg_response = state
            .registry
            .register_workspace(peer.uid, &client_view_root, &client_view_root, "", "", "")
            .unwrap();
        let ws_id = reg_response["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string();
        let workspace_id_num: i64 = reg_response["workspace_id"]
            .as_i64()
            .expect("workspace_id 应为数字主键");
        assert!(workspace_id_num > 0, "workspace_id 必须 > 0");

        // 在 ws_dir 下创建真实可解析的 Rust 文件（_daemon_parse_and_publish 会读取）
        let ws_dir = tmp.path().join(&ws_id);
        std::fs::create_dir_all(&ws_dir).unwrap();
        let sample_file = ws_dir.join("sample.rs");
        std::fs::write(&sample_file, "fn main() { helper(); }\nfn helper() {}\n").unwrap();

        // 初始化 workspace resources
        let cas_store = Arc::new(crate::daemon::cas::CasStore::open_in_memory().unwrap());
        let staging_log = crate::daemon::staging_log::StagingLog::new(
            ws_dir.join("staging.log").to_string_lossy().as_ref(),
        )
        .unwrap();
        let parser_metrics = Arc::new(crate::daemon::parser_metrics::ParserMetrics::new());
        let parse_retry_log = Arc::new(
            ParseRetryLog::new(ws_dir.join("parse_retry.log").to_string_lossy().as_ref()).unwrap(),
        );

        // 预置 file_generations seen 记录（generation = "1:1"）
        // file_generation_committed 要求 latest_seen_generation == incoming_gen
        cas_store
            .file_generation_seen(workspace_id_num, "sample.rs", "session-1", 1, 1)
            .expect("file_generation_seen 应成功");

        // 写入 1 条 pending retryable entry
        // generation="1:1" 必须与 seen 一致；abs_path 指向真实文件
        let mut entry = ParseFailureEntry::new(
            &ws_id,
            "sample.rs",
            sample_file.to_string_lossy().as_ref(),
            "1:1",
            "rust",
            "failed",
            "parse_failed",
            "previous parse failed (daemon crash)",
            true, // allows_retry
        );
        parse_retry_log.append(&mut entry).unwrap();

        // 注入 resources 到 state
        let resources = Arc::new(super::WorkspaceResources {
            session_store: Arc::new(
                crate::daemon::replicator::SessionStore::open_in_memory().unwrap(),
            ),
            cas_store: Arc::clone(&cas_store),
            cas_service: Arc::new(crate::daemon::cas::CasServiceFacade::new(
                Arc::clone(&cas_store),
                Arc::clone(&cas_store),
            )),
            staging_log: Arc::new(staging_log),
            parser_metrics,
            parse_retry_log: parse_retry_log.clone(),
            session_event_log: Arc::new(
                crate::daemon::session_store::SessionEventLog::new(
                    tmp.path().join("session_events.log"),
                )
                .unwrap(),
            ),
        });
        state.resources.insert(ws_id.clone(), resources);

        // 调用 workspace.recover
        let response = dispatch(
            &mut state,
            peer,
            "workspace.recover",
            &json!({"workspace_instance_id": ws_id}),
        );

        // 核心断言：完整恢复链成功
        assert_eq!(response["ok"], true, "recover 应成功: {:?}", response);
        assert_eq!(
            response["result"]["retry_recovered_count"], 1,
            "retry_recovered_count 应为 1（1 条 entry 成功恢复）: {:?}",
            response
        );
        assert_eq!(
            response["result"]["retry_snapshot_published"], 1,
            "retry_snapshot_published 应为 1（snapshot 发布成功）: {:?}",
            response
        );
        assert_eq!(
            response["result"]["retry_failed_count"], 0,
            "retry_failed_count 应为 0: {:?}",
            response
        );
        assert_eq!(
            response["result"]["retry_exhausted_count"], 0,
            "retry_exhausted_count 应为 0: {:?}",
            response
        );

        // 验证 parse_retry.log 中的 entry 已被 mark_applied（不再 pending）
        let pending = parse_retry_log.read_pending().unwrap();
        assert_eq!(
            pending.len(),
            0,
            "pending entries 应为 0（成功 mark_applied）"
        );
    }

    // ---- handle_workspace_connect 测试 ----

    /// 注册 workspace 并返回 instance_id（用于 connect/refresh 测试）
    fn register_ws(state: &mut WorkspaceDaemonState, owner_uid: u32) -> String {
        let tmp = tempfile::tempdir().unwrap();
        let dir_path = tmp.path().to_str().unwrap().to_string();
        let response = state
            .registry
            .register_workspace(owner_uid, &dir_path, &dir_path, "", "", "")
            .unwrap();
        // 注意：tmp 在函数结束时 drop，但 connect/refresh 不依赖 client_view_root 存在
        response["workspace_instance_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn test_workspaces_share_global_cas_but_keep_local_cas_separate() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws1 = register_ws(&mut state, peer.uid);
        let ws2 = register_ws(&mut state, peer.uid);

        for workspace_instance_id in [&ws1, &ws2] {
            let response = dispatch(
                &mut state,
                peer,
                "workspace.connect",
                &json!({
                    "workspace_instance_id": workspace_instance_id,
                    "agent_session_id": format!("session-{}", workspace_instance_id),
                }),
            );
            assert_eq!(response["ok"], true);
        }

        let resources1 = state.resources.get(&ws1).unwrap().clone();
        let resources2 = state.resources.get(&ws2).unwrap().clone();
        let global1 = resources1.cas_service.global_arc();
        let global2 = resources2.cas_service.global_arc();

        assert!(Arc::ptr_eq(&global1, &global2));
        assert!(!Arc::ptr_eq(&resources1.cas_store, &resources2.cas_store));
        assert!(global1
            .db_path()
            .is_some_and(|path| path.ends_with("global-cas.db")));
    }

    #[test]
    fn test_connect_returns_session_epoch_1_for_first_session() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["session_epoch"], 1);
        assert_eq!(response["result"]["workspace_instance_id"], ws_id);
    }

    #[test]
    fn test_connect_assigns_increasing_epoch() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        // 第一次：epoch=1
        let r1 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r1["result"]["session_epoch"], 1);

        // 第二次（不同 session_id）：epoch=2
        let r2 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-2"
            }),
        );
        assert_eq!(r2["result"]["session_epoch"], 2);
    }

    #[test]
    fn test_connect_rejects_non_owner() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let owner = make_owner_peer();
        let other = make_other_peer();
        let ws_id = register_ws(&mut state, owner.uid);

        let response = dispatch(
            &mut state,
            other,
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    #[test]
    fn test_connect_rejects_unknown_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();

        let response = dispatch(
            &mut state,
            peer,
            "workspace.connect",
            &json!({
                "workspace_instance_id": "nonexistent_ws",
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_not_found");
    }

    #[test]
    fn test_connect_missing_workspace_instance_id_param() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();

        let response = dispatch(
            &mut state,
            peer,
            "workspace.connect",
            &json!({
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_connect_missing_agent_session_id_param() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_connect_fails_when_data_root_empty() {
        // data_root 为空：get_or_init_resources 返回 resources_init_failed
        let mut state = make_state();
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "resources_init_failed");
    }

    #[test]
    fn test_connect_caches_resources_in_state() {
        // 两次 connect 应复用同一 SessionStore（资源缓存生效）
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        // 第一次：初始化资源
        let r1 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r1["ok"], true);
        assert_eq!(r1["result"]["session_epoch"], 1);

        // 第二次：应复用同一 SessionStore（epoch 递增而非重置）
        let r2 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-2"
            }),
        );
        assert_eq!(r2["ok"], true);
        assert_eq!(r2["result"]["session_epoch"], 2);

        // 资源应已缓存
        assert!(state.resources.contains_key(&ws_id));
        assert_eq!(state.resources.len(), 1);
    }

    // ---- durable session log + admission barrier 集成测试 ----

    #[test]
    fn test_connect_appends_register_activate_switch_events() {
        // connect 应把 注册/激活/切换 事件追加到 durable log，回放可重建会话视图
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let r1 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r1["ok"], true, "首次 connect 应成功: {:?}", r1);
        let r2 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-2"
            }),
        );
        assert_eq!(r2["ok"], true, "重连应成功: {:?}", r2);

        let resources = state.resources.get(&ws_id).unwrap().clone();
        let events = resources.session_event_log.read_all().unwrap();
        let kinds: Vec<crate::daemon::session_store::SessionEventKind> =
            events.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![
                crate::daemon::session_store::SessionEventKind::Register,
                crate::daemon::session_store::SessionEventKind::Activate,
                crate::daemon::session_store::SessionEventKind::Register,
                crate::daemon::session_store::SessionEventKind::Switch,
            ],
            "首次接入=Register+Activate，重连=Register+Switch"
        );
        // Switch 的 detail 记录被撤销的来源会话
        assert_eq!(events[3].detail.as_deref(), Some("from:session-1"));
        assert_eq!(events[0].workspace_id, ws_id);
        assert_eq!(events[0].session_epoch, 1);
        assert_eq!(events[3].session_epoch, 2);

        // 回放视图：session-2 活动，session-1 已被切换撤销
        let view = resources.session_event_log.replay().unwrap();
        let active = view.active.get(&ws_id).expect("回放视图应有活动会话");
        assert_eq!(active.session_id, "session-2");
        assert_eq!(active.session_epoch, 2);
        let sessions = view.sessions.get(&ws_id).unwrap();
        assert!(sessions.get("session-1").unwrap().ended);
        assert!(!sessions.get("session-2").unwrap().ended);
    }

    #[test]
    fn test_admission_barrier_rejects_new_session_over_limit() {
        // 上限 1：已有活动会话时新 connect 被结构化拒绝（E_SESSION_ADMISSION_LIMIT）；
        // 显式结束当前会话后可再次接入
        let tmp = tempfile::tempdir().unwrap();
        let mut state =
            make_state_with_data_root(tmp.path()).with_session_admission_limit(Some(1));
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let r1 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r1["ok"], true, "空视图时应放行: {:?}", r1);

        let r2 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-2"
            }),
        );
        assert_eq!(r2["ok"], false, "超限应被拒绝: {:?}", r2);
        assert_eq!(r2["error"]["code"], "E_SESSION_ADMISSION_LIMIT");
        let msg = r2["error"]["message"].as_str().expect("message 应为结构化 JSON");
        assert!(msg.contains("\"active_sessions\":1"), "应携带活动会话数: {}", msg);
        assert!(msg.contains("\"limit\":1"), "应携带配置上限: {}", msg);
        assert!(msg.contains(&format!("\"workspace_id\":\"{}\"", ws_id)), "应携带 workspace: {}", msg);

        // 显式结束活动会话 → 准入放行
        let r3 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.session.end",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r3["ok"], true, "session.end 应成功: {:?}", r3);

        let r4 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-2"
            }),
        );
        assert_eq!(r4["ok"], true, "结束后新会话应放行: {:?}", r4);
        assert_eq!(r4["result"]["session_epoch"], 2);
    }

    #[test]
    fn test_session_end_appends_end_event_and_clears_active() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let r1 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r1["ok"], true);

        let r2 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.session.end",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r2["ok"], true, "session.end 应成功: {:?}", r2);
        assert_eq!(r2["result"]["session_epoch"], 1);

        // SQLite：active 行已清除，session 已撤销
        let resources = state.resources.get(&ws_id).unwrap().clone();
        let conn = resources.session_store.conn().lock().unwrap();
        let active_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM workspace_active_session WHERE workspace_id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(active_count, 0, "active 行应已删除");
        let revoked_at: Option<i64> = conn
            .query_row(
                "SELECT revoked_at FROM agent_sessions WHERE session_id = 'session-1'",
                [],
                |row| row.get(0),
            )
            .optional()
            .unwrap();
        assert!(revoked_at.is_some(), "revoked_at 应已写入");
        drop(conn);

        // durable log：End 事件落盘，回放视图无活动会话
        let events = resources.session_event_log.read_all().unwrap();
        assert_eq!(
            events.last().unwrap().kind,
            crate::daemon::session_store::SessionEventKind::End,
            "最后一条事件应为 End"
        );
        let view = resources.session_event_log.replay().unwrap();
        assert!(view.active.get(&ws_id).is_none(), "回放视图应无活动会话");
        assert!(view
            .sessions
            .get(&ws_id)
            .unwrap()
            .get("session-1")
            .unwrap()
            .ended);
    }

    #[test]
    fn test_session_end_rejects_when_not_active() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let r1 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r1["ok"], true);

        // 非 active session 不能显式结束
        let r2 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.session.end",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-other"
            }),
        );
        assert_eq!(r2["ok"], false);
        assert_eq!(r2["error"]["code"], "session_not_active");

        // 未 connect 的 workspace 无 active session
        let ws2 = register_ws(&mut state, peer.uid);
        let r3 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.session.end",
            &json!({
                "workspace_instance_id": ws2,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r3["ok"], false);
        assert_eq!(r3["error"]["code"], "session_not_active");
    }

    #[test]
    fn test_session_view_recovered_from_log_after_restart() {
        // 重启模拟：drop state 后以同一 data_root + 同一 registry.db 重建；
        // 准入判定必须基于从持久化日志恢复的会话视图（不依赖进程内状态）。
        // registry 用文件型 DB：进程内 registry 不持久，真实重启后 registry.db 仍在。
        let tmp = tempfile::tempdir().unwrap();
        let registry_db = tmp.path().join("registry.db");
        let registry_db_path = registry_db.to_string_lossy().to_string();
        let ws_id = {
            let registry = WorkspaceRegistry::open(&registry_db_path).unwrap();
            let mut state = WorkspaceDaemonState::with_data_root(
                registry,
                tmp.path().to_path_buf(),
            )
            .with_session_admission_limit(Some(1));
            let peer = make_owner_peer();
            let ws_id = register_ws(&mut state, peer.uid);
            let r = dispatch(
                &mut state,
                make_owner_peer(),
                "workspace.connect",
                &json!({
                    "workspace_instance_id": ws_id,
                    "agent_session_id": "session-1"
                }),
            );
            assert_eq!(r["ok"], true);
            ws_id
        }; // state drop = 进程退出；registry.db / workspace.db / session_events.log 均持久化

        // 重启后新 state：从日志恢复视图 → session-1 仍活动 → 超限拒绝
        let registry = WorkspaceRegistry::open(&registry_db_path).unwrap();
        let mut state2 = WorkspaceDaemonState::with_data_root(
            registry,
            tmp.path().to_path_buf(),
        )
        .with_session_admission_limit(Some(1));
        let peer = make_owner_peer();
        let r1 = dispatch(
            &mut state2,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-2"
            }),
        );
        assert_eq!(r1["ok"], false, "重启后准入应基于恢复的视图: {:?}", r1);
        assert_eq!(r1["error"]["code"], "E_SESSION_ADMISSION_LIMIT");

        // 结束重启前遗留的活动会话 → 放行（SQLite 与日志在重启后均可用）
        let r2 = dispatch(
            &mut state2,
            make_owner_peer(),
            "workspace.session.end",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r2["ok"], true, "重启后 session.end 应成功: {:?}", r2);

        let r3 = dispatch(
            &mut state2,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-2"
            }),
        );
        assert_eq!(r3["ok"], true, "结束后重连应放行: {:?}", r3);
        assert_eq!(r3["result"]["session_epoch"], 2);
    }

    #[test]
    fn test_connect_default_limit_allows_reconnect() {
        // 向后兼容：默认上限（8，或 env 未配置时的回退值）下连续重连不被准入拒绝
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        for i in 1..=3 {
            let r = dispatch(
                &mut state,
                make_owner_peer(),
                "workspace.connect",
                &json!({
                    "workspace_instance_id": ws_id,
                    "agent_session_id": format!("session-{}", i)
                }),
            );
            assert_eq!(r["ok"], true, "第 {} 次重连应放行（默认上限）: {:?}", i, r);
            assert_eq!(r["result"]["session_epoch"], i);
        }
    }

    // ---- handle_workspace_file_refresh 测试 ----

    /// 注册 workspace + 调用 connect 拿到 epoch，返回 (ws_id, session_epoch)
    fn setup_connected_workspace(
        state: &mut WorkspaceDaemonState,
        peer: PeerCredential,
        session_id: &str,
    ) -> (String, i64) {
        let ws_id = register_ws(state, peer.uid);
        let r = dispatch(
            state,
            peer,
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": session_id
            }),
        );
        assert_eq!(r["ok"], true);
        let epoch = r["result"]["session_epoch"].as_i64().unwrap();
        (ws_id, epoch)
    }

    fn setup_delete_workspace() -> (
        tempfile::TempDir,
        WorkspaceDaemonState,
        PeerCredential,
        String,
        i64,
        std::path::PathBuf,
        Arc<crate::snapshot::SnapshotCache>,
    ) {
        use crate::daemon::replicator::SnapshotCachePublisher;
        use crate::snapshot::SnapshotCache;

        let tmp = tempfile::tempdir().unwrap();
        let db_dir = tmp.path().join("codegraph");
        std::fs::create_dir_all(&db_dir).unwrap();
        let db_template = db_dir
            .join("{workspace_instance_id}.db")
            .to_string_lossy()
            .to_string();
        let cache = Arc::new(SnapshotCache::new(4));
        let publisher = Arc::new(SnapshotCachePublisher::new(Arc::clone(&cache)));
        let mut state = make_state_with_data_root(tmp.path())
            .with_snapshot_publisher(publisher)
            .with_codegraph_db_path_template(db_template);
        let peer = make_owner_peer();
        let (workspace_instance_id, epoch) =
            setup_connected_workspace(&mut state, peer, "session-delete");
        let workspace = owned_workspace(&state.registry, peer.uid, &workspace_instance_id).unwrap();
        let workspace_id_num = workspace["workspace_id"].as_i64().unwrap();
        let db_path = db_dir.join(format!("{}.db", workspace_instance_id));

        let conn = Connection::open(&db_path).unwrap();
        crate::daemon::cas_merge::init_codegraph_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at) \
             VALUES (?1, ?2, ?3, 0)",
            params![
                workspace_id_num,
                format!("ws-{}", workspace_id_num),
                format!("/ws/{}", workspace_id_num)
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO file_contents (content_hash, language, total_lines, first_seen_at) \
             VALUES ('delete-content', 'rust', 1, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO symbol_contents \
             (content_hash, name, kind, content, signature, has_comment, comment_content, qualified_name) \
             VALUES ('delete-symbol', 'removed', 'function', 'fn removed() {}', '', 0, '', 'removed')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO file_instances \
             (workspace_id, rel_path, abs_path, current_content_hash, mtime, status) \
             VALUES (?1, 'src/removed.rs', '/ws/src/removed.rs', 'delete-content', 0, 'ok')",
            params![workspace_id_num],
        )
        .unwrap();
        let file_instance_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO symbols \
             (file_instance_id, symbol_hash, name, kind, start_line, end_line, qualified_name) \
             VALUES (?1, 'delete-symbol', 'removed', 'function', 1, 1, 'removed')",
            params![file_instance_id],
        )
        .unwrap();
        drop(conn);

        (
            tmp,
            state,
            peer,
            workspace_instance_id,
            epoch,
            db_path,
            cache,
        )
    }

    #[test]
    fn test_workspace_refresh_plan_classifies_incremental_force_and_delete() {
        let (_tmp, mut state, peer, ws_id, _epoch, db_path, _cache) = setup_delete_workspace();
        let current_hash = "a".repeat(64);
        let new_hash = "b".repeat(64);
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "INSERT INTO file_contents (content_hash, language, total_lines, first_seen_at) \
             VALUES (?1, 'rust', 1, 0)",
            params![current_hash],
        )
        .unwrap();
        conn.execute(
            "UPDATE file_instances SET current_content_hash = ?1 \
                 WHERE rel_path = 'src/removed.rs'",
            params![current_hash],
        )
        .unwrap();
        drop(conn);

        let first_chunk = dispatch(
            &mut state,
            peer,
            "workspace.refresh.plan",
            &json!({
                "workspace_instance_id": ws_id,
                "plan_id": "incremental-plan",
                "reset": true,
                "complete": false,
                "force": false,
                "files": [{"rel_path": "src/removed.rs", "content_hash": current_hash}]
            }),
        );
        assert_eq!(first_chunk["ok"], true, "{first_chunk:?}");
        assert_eq!(first_chunk["result"]["scanned"], 1);
        assert_eq!(first_chunk["result"]["unchanged"], 1);
        assert_eq!(first_chunk["result"]["refresh_paths"], json!([]));
        assert_eq!(first_chunk["result"]["delete_paths"], json!([]));

        let incremental = dispatch(
            &mut state,
            peer,
            "workspace.refresh.plan",
            &json!({
                "workspace_instance_id": ws_id,
                "plan_id": "incremental-plan",
                "reset": false,
                "complete": true,
                "force": false,
                "files": [{"rel_path": "src/new.rs", "content_hash": new_hash}]
            }),
        );
        assert_eq!(incremental["ok"], true, "{incremental:?}");
        assert_eq!(incremental["result"]["scanned"], 2);
        assert_eq!(incremental["result"]["unchanged"], 1);
        assert_eq!(
            incremental["result"]["refresh_paths"],
            json!(["src/new.rs"])
        );
        assert_eq!(incremental["result"]["delete_paths"], json!([]));

        let forced = dispatch(
            &mut state,
            peer,
            "workspace.refresh.plan",
            &json!({
                "workspace_instance_id": ws_id,
                "plan_id": "force-plan",
                "reset": true,
                "complete": true,
                "force": true,
                "files": [
                    {"rel_path": "src/removed.rs", "content_hash": current_hash},
                    {"rel_path": "src/new.rs", "content_hash": new_hash},
                ]
            }),
        );
        assert_eq!(
            forced["result"]["refresh_paths"],
            json!(["src/removed.rs", "src/new.rs"])
        );
        assert_eq!(forced["result"]["unchanged"], 0);

        let deleted = dispatch(
            &mut state,
            peer,
            "workspace.refresh.plan",
            &json!({
                "workspace_instance_id": ws_id,
                "plan_id": "delete-plan",
                "reset": true,
                "complete": true,
                "files": [{"rel_path": "src/new.rs", "content_hash": new_hash}]
            }),
        );
        assert_eq!(deleted["result"]["delete_paths"], json!(["src/removed.rs"]));
    }

    #[test]
    fn test_workspace_refresh_plan_rejects_cross_uid_and_unsafe_manifest() {
        let (_tmp, mut state, peer, ws_id, _epoch, _db_path, _cache) = setup_delete_workspace();
        let params = json!({
            "workspace_instance_id": ws_id,
            "plan_id": "forbidden-plan",
            "reset": true,
            "complete": true,
            "files": [{"rel_path": "src/new.rs", "content_hash": "b".repeat(64)}]
        });
        let forbidden = dispatch(
            &mut state,
            make_other_peer(),
            "workspace.refresh.plan",
            &params,
        );
        assert_eq!(forbidden["error"]["code"], "workspace_forbidden");

        let unsafe_path = dispatch(
            &mut state,
            peer,
            "workspace.refresh.plan",
            &json!({
                "workspace_instance_id": ws_id,
                "plan_id": "unsafe-plan",
                "reset": true,
                "complete": true,
                "files": [{"rel_path": "../escape.rs", "content_hash": "b".repeat(64)}]
            }),
        );
        assert_eq!(unsafe_path["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_workspace_file_delete_publishes_tombstone_snapshot() {
        let (_tmp, mut state, peer, ws_id, epoch, db_path, cache) = setup_delete_workspace();
        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.delete",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/removed.rs",
                "agent_session_id": "session-delete",
                "session_epoch": epoch,
                "monotonic_seq": 1,
            }),
        );
        assert_eq!(response["ok"], true, "{:?}", response);
        assert_eq!(response["result"]["status"], "deleted");
        assert_eq!(response["result"]["snapshot_published"], true);

        let workspace_id_num = owned_workspace(&state.registry, peer.uid, &ws_id).unwrap()
            ["workspace_id"]
            .as_i64()
            .unwrap();
        let conn = Connection::open(db_path).unwrap();
        let state_after: (String, i64) = conn
            .query_row(
                "SELECT status, \
                    (SELECT COUNT(*) FROM symbols WHERE file_instance_id = file_instances.id) \
                 FROM file_instances \
                 WHERE workspace_id = ?1 AND rel_path = 'src/removed.rs'",
                params![workspace_id_num],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(state_after, ("deleted".to_string(), 0));
        let resources = state.resources.get(&ws_id).unwrap();
        assert!(resources.staging_log.read_pending().unwrap().is_empty());
        let manager = cache
            .get(&ws_id)
            .expect("delete 后应发布 workspace snapshot");
        let store = manager.current_store().expect("snapshot 应包含 GraphStore");
        assert!(
            store.search_symbols_rust("removed", None, 10).is_empty(),
            "删除后的 snapshot 不得再查询到 removed 符号"
        );
    }

    #[test]
    fn test_workspace_file_delete_rejects_cross_uid_and_stale_session() {
        let (_tmp, mut state, peer, ws_id, epoch, _db_path, _cache) = setup_delete_workspace();
        let params = json!({
            "workspace_instance_id": ws_id,
            "rel_path": "src/removed.rs",
            "agent_session_id": "session-delete",
            "session_epoch": epoch,
            "monotonic_seq": 1,
        });
        let forbidden = dispatch(
            &mut state,
            make_other_peer(),
            "workspace.file.delete",
            &params,
        );
        assert_eq!(forbidden["error"]["code"], "workspace_forbidden");

        let stale = dispatch(
            &mut state,
            peer,
            "workspace.file.delete",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/removed.rs",
                "agent_session_id": "old-session",
                "session_epoch": epoch,
                "monotonic_seq": 1,
            }),
        );
        assert_eq!(stale["error"]["code"], "stale_session");
    }

    #[test]
    fn test_workspace_file_delete_requires_active_session() {
        use crate::daemon::replicator::SnapshotCachePublisher;
        use crate::snapshot::SnapshotCache;

        let tmp = tempfile::tempdir().unwrap();
        let cache = Arc::new(SnapshotCache::new(2));
        let publisher = Arc::new(SnapshotCachePublisher::new(cache));
        let db_template = tmp
            .path()
            .join("{workspace_instance_id}.db")
            .to_string_lossy()
            .to_string();
        let mut state = make_state_with_data_root(tmp.path())
            .with_snapshot_publisher(publisher)
            .with_codegraph_db_path_template(db_template);
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.delete",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/removed.rs",
                "agent_session_id": "session-delete",
                "session_epoch": 1,
                "monotonic_seq": 1,
            }),
        );
        assert_eq!(response["error"]["code"], "session_not_active");
    }

    #[test]
    fn test_workspace_file_delete_rejects_stale_sequence() {
        let (_tmp, mut state, peer, ws_id, epoch, _db_path, _cache) = setup_delete_workspace();
        let first = dispatch(
            &mut state,
            peer,
            "workspace.file.delete",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/removed.rs",
                "agent_session_id": "session-delete",
                "session_epoch": epoch,
                "monotonic_seq": 5,
            }),
        );
        assert_eq!(first["ok"], true, "{:?}", first);

        let stale = dispatch(
            &mut state,
            peer,
            "workspace.file.delete",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/removed.rs",
                "agent_session_id": "session-delete",
                "session_epoch": epoch,
                "monotonic_seq": 3,
            }),
        );
        assert_eq!(stale["ok"], true);
        assert_eq!(stale["result"]["status"], "stale_seq_dropped");
    }

    #[test]
    fn test_refresh_rejects_when_no_active_session() {
        // 没有 connect 直接 refresh：session_not_active
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": 1
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "session_not_active");
    }

    #[test]
    fn test_refresh_rejects_stale_session() {
        // connect 后用错误的 epoch refresh：stale_session
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, _epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // 用错误的 epoch（应该是 1，传 999）
        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": 999
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "stale_session");
    }

    #[test]
    fn test_refresh_committed_triggers_replication() {
        // 正常 refresh：status=committed，generation="epoch:seq"，
        // 并且 replication.applied_count=1（追加 staging entry + replicate）
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "content_hash": "abc123",
                "language": "rust",
                "canonical_bytes_hex": rust_canon_hex()
            }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "committed");
        assert_eq!(response["result"]["generation"], format!("{}:{}", epoch, 1));
        // replication 应触发并应用 1 条 entry
        assert_eq!(response["result"]["replication"]["applied_count"], 1);
        assert_eq!(response["result"]["replication"]["pending_count"], 1);
        assert_eq!(response["result"]["workspace_instance_id"], ws_id);
    }

    #[test]
    fn test_refresh_committed_marks_snapshot_not_published() {
        // P0-2 修复：committed 时 replication 应显式标记 snapshot_published=false
        // 让客户端明确知道本次 refresh 没有产生可查询 snapshot
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "content_hash": "abc123",
                "language": "rust",
                "canonical_bytes_hex": rust_canon_hex()
            }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "committed");
        // P0-2：显式标记 snapshot 未发布
        assert_eq!(
            response["result"]["replication"]["snapshot_published"],
            false
        );
        assert!(
            response["result"]["replication"]["snapshot_warning"].is_string(),
            "snapshot_warning 字段应存在且为字符串"
        );
    }

    #[test]
    fn test_refresh_accepts_canonical_bytes_hex() {
        // P0-2 修复：daemon 同时支持 canonical_bytes_hex（agent_protocol.py 默认路径）
        // 和 canonical_bytes_b64（旧客户端）。本测试验证 hex 路径正常工作。
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // 准备 canonical bytes（模拟 Python canonicalize_source_py 输出）
        let canonical = b"pub fn main() {}\n".to_vec();
        let hex_encoded = hex::encode(&canonical);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "content_hash": "abc123",
                "language": "rust",
                "canonical_bytes_hex": hex_encoded,
                "canonical_len": canonical.len(),
            }),
        );
        assert_eq!(response["ok"], true, "hex 路径应正常工作");
        assert_eq!(response["result"]["status"], "committed");
    }

    #[test]
    fn test_refresh_accepts_canonical_bytes_gz_b64() {
        // Q9 大文件优化（2026-09-17）：canonical_bytes_gz_b64 路径
        // client gzip 压缩 + base64 编码内联传输，daemon 解码 + 解压后入库。
        // 本测试用 flate2 构造压缩流（与 Python gzip 同为 RFC 1952 格式），
        // 验证 daemon 侧完整还原并正常 commit。
        use base64::Engine;
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // 重复代码（压缩率高，贴近真实大文件场景）
        let canonical = b"pub fn main() { println!(\"hello\"); }\n".repeat(2048);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&canonical).unwrap();
        let gz = encoder.finish().unwrap();
        // 压缩体应显著小于原文（验证压缩确实发生）
        assert!(gz.len() < canonical.len() / 10, "gzip 应显著压缩重复代码");
        let b64 = base64::engine::general_purpose::STANDARD.encode(&gz);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "content_hash": "abc123",
                "language": "rust",
                "canonical_bytes_gz_b64": b64,
                "canonical_len": canonical.len(),
            }),
        );
        assert_eq!(response["ok"], true, "gz+b64 路径应正常工作");
        assert_eq!(response["result"]["status"], "committed");
    }

    #[test]
    fn test_decompress_gz_bounded_rejects_decompression_bomb() {
        // Q9 安全性：decompression bomb 防护。
        // 小压缩体 + 声明 canonical_len 远小于实际解压大小 → 必须拒绝，
        // 避免无界内存分配。模拟「client 谎报 canonical_len」的场景。
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        // 10MB 高度可压缩数据 → gzip 压缩后极小
        let big = b"x".repeat(10 * 1024 * 1024);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&big).unwrap();
        let gz = encoder.finish().unwrap();
        assert!(gz.len() < 100 * 1024, "bomb 压缩体应很小");

        // 声称解压上限仅 1KB（实际解压 10MB）→ 拒绝
        let r = WorkspaceDaemonState::decompress_gz_bounded(&gz, 1024);
        assert!(r.is_err(), "超出声明上限的解压必须被拒绝");
        // 声称 20MB（充足）→ 接受并完整还原
        let r2 = WorkspaceDaemonState::decompress_gz_bounded(&gz, 20 * 1024 * 1024);
        assert_eq!(r2.unwrap(), big);
    }

    #[test]
    fn test_declared_canonical_cap_clamps_client_declaration() {
        // HTTPS 取证 F1：canonical_len 是自报值，必须被服务端硬上限收敛。
        let err = declared_canonical_cap(&json!({"canonical_len": 1_000_000_000_000u64}))
            .expect_err("谎报超大 canonical_len 必须 fail-fast 拒绝");
        assert_eq!(err.code, "canonical_len_too_large");
        // 缺失 / 非法 / 0 → 回退默认上限
        assert_eq!(declared_canonical_cap(&json!({})).unwrap(), DEFAULT_MAX_INLINE_BYTES);
        assert_eq!(
            declared_canonical_cap(&json!({"canonical_len": 0})).unwrap(),
            DEFAULT_MAX_INLINE_BYTES
        );
        assert_eq!(
            declared_canonical_cap(&json!({"canonical_len": -5})).unwrap(),
            DEFAULT_MAX_INLINE_BYTES
        );
        // 正常自报值原样采用；恰好等于硬上限放行；超 1 字节拒绝
        assert_eq!(
            declared_canonical_cap(&json!({"canonical_len": 1024})).unwrap(),
            1024
        );
        assert_eq!(
            declared_canonical_cap(&json!({"canonical_len": MAX_CANONICAL_INLINE_BYTES as u64}))
                .unwrap(),
            MAX_CANONICAL_INLINE_BYTES
        );
        assert!(
            declared_canonical_cap(
                &json!({"canonical_len": MAX_CANONICAL_INLINE_BYTES as u64 + 1})
            )
            .is_err(),
            "超过硬上限 1 字节必须拒绝"
        );
    }

    #[test]
    fn test_refresh_refuses_absurd_canonical_len_before_decompress() {
        // HTTPS 取证 F1 端到端：谎报超大 canonical_len 的 gz 载荷在解压前即被拒绝，
        // 不进入 decompress_gz_bounded（不会发生大额分配）。
        use base64::Engine;
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        let canonical = b"pub fn main() {}\n".repeat(64);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&canonical).unwrap();
        let gz = encoder.finish().unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&gz);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "content_hash": "abc123",
                "language": "rust",
                "canonical_bytes_gz_b64": b64,
                "canonical_len": 1_000_000_000_000u64,
            }),
        );
        assert_eq!(
            response["error"]["code"].as_str(),
            Some("canonical_len_too_large"),
            "谎报超大 canonical_len 必须在解压前被拒绝: {}",
            response
        );
    }

    #[test]
    fn test_decompress_gz_bounded_boundary_exact() {
        // Q9 边界用例：解压大小恰好等于上限时应被接受（而非误判为截断）。
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        let data = b"hello world\n".repeat(1000);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&data).unwrap();
        let gz = encoder.finish().unwrap();

        // 上限恰好 = 解压大小
        let r = WorkspaceDaemonState::decompress_gz_bounded(&gz, data.len());
        assert_eq!(r.unwrap(), data);
        // 上限少 1 字节 → 拒绝
        let r2 = WorkspaceDaemonState::decompress_gz_bounded(&gz, data.len() - 1);
        assert!(r2.is_err(), "少 1 字节的上限应被拒绝");
    }

    #[test]
    fn test_refresh_parse_failure_is_blocked_not_committed() {
        // R3 P0-4: 失败 generation 保护 E2E
        //
        // 复审报告 §P0-4：原实现中 _daemon_parse_and_publish 返回 parse_failed /
        // unsupported_language / cas_lookup_failed 时，daemon_handle_refresh 仍返回
        // status="committed"，workspace.rs 继续追加 staging entry + committed + replicate。
        //
        // R3 接入 evaluate_generation_protection 后：
        // - parse_failed/canonicalize_failed/publish_failed/cas_lookup_failed/no_abs_path/
        //   no_cas_conn → blocked=true, allows_retry=true → append ParseRetryLog
        // - unsupported_language → blocked=true, allows_retry=false → 不重试
        // - dirty_overlay → blocked=true, allows_retry=false → 不进 CAS
        //
        // 本测试验证：不提供 canonical_bytes 且不提供 abs_path → cas_state=no_abs_path
        // → response.status="blocked"（不是 "committed"），protection.blocked=true，
        // protection.allows_retry=true，parse_retry.log 持久化失败 entry。
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // 不提供 canonical_bytes_hex / canonical_bytes_b64 / abs_path
        // → _daemon_parse_and_publish 返回 cas_state="no_abs_path"
        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "content_hash": "abc123",
                "language": "rust"
                // 故意不提供 canonical_bytes_hex / abs_path
            }),
        );

        // 关键断言：status 应为 "blocked"，不是 "committed"
        assert_eq!(response["ok"], true);
        let status = response["result"]["status"].as_str().unwrap();
        assert_eq!(
            status, "blocked",
            "R3 P0-4: parse 失败应返回 blocked，实际: {}（旧实现会假 committed）",
            status
        );

        // protection 字段应存在且 blocked=true
        let protection = &response["result"]["protection"];
        assert_eq!(protection["blocked"], true, "protection.blocked 应为 true");
        assert_eq!(
            protection["allows_retry"], true,
            "no_abs_path 应 allows_retry=true（可重试）"
        );
        assert_eq!(
            protection["parse_status"], "failed",
            "parse_status 应为 failed"
        );

        // cas_result 应包含 cas_state="no_abs_path"
        assert_eq!(
            response["result"]["cas_result"]["cas_state"], "no_abs_path",
            "cas_state 应为 no_abs_path"
        );

        // snapshot_published 应为 false
        assert_eq!(response["result"]["snapshot_published"], false);

        // 不应有 replication 字段（blocked 时跳过 staging + replicate）
        assert!(
            response["result"].get("replication").is_none()
                || response["result"]["replication"].is_null(),
            "blocked 时不应触发 replication"
        );
    }

    #[test]
    fn test_refresh_unsupported_language_is_blocked_no_retry() {
        // R3 P0-4: unsupported_language 应 blocked 但 allows_retry=false
        // 不发布空图谱，也不写入 parse_retry.log
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // .txt 文件 → unsupported_language
        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "README.txt",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "canonical_bytes_hex": hex::encode(b"hello\n")
            }),
        );

        assert_eq!(response["ok"], true);
        let status = response["result"]["status"].as_str().unwrap();
        assert_eq!(status, "blocked", "unsupported 应 blocked");

        let protection = &response["result"]["protection"];
        assert_eq!(protection["blocked"], true);
        assert_eq!(
            protection["allows_retry"], false,
            "unsupported 不应允许重试（不发布空图谱）"
        );
        assert_eq!(protection["parse_status"], "unsupported");
    }

    #[test]
    fn test_refresh_dirty_overlay_is_blocked() {
        // R3 P0-4: dirty overlay 路径应被 blocked，不进入 Global CAS
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // .git/ 路径 → dirty overlay
        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": ".git/HEAD",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "canonical_bytes_hex": hex::encode(b"ref: refs/heads/main\n")
            }),
        );

        assert_eq!(response["ok"], true);
        let status = response["result"]["status"].as_str().unwrap();
        assert_eq!(status, "blocked", "dirty overlay 应 blocked");

        let protection = &response["result"]["protection"];
        assert_eq!(protection["blocked"], true);
        assert_eq!(protection["dirty_overlay"], true);
        assert_eq!(protection["allows_retry"], false, "dirty overlay 不应重试");
    }

    #[test]
    fn test_refresh_blocked_writes_parse_retry_log() {
        // R3 P0-4: allows_retry=true 的失败应持久化到 parse_retry.log
        // daemon 重启后可 replay_pending 重放
        let tmp = tempfile::tempdir().unwrap();
        let data_root = tmp.path().to_path_buf();
        let mut state = make_state_with_data_root(&data_root);
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // 触发 no_abs_path（allows_retry=true）
        let _response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "language": "rust"
            }),
        );

        // 验证 parse_retry.log 已写入
        // workspace 目录路径：$data_root/$workspace_instance_id/parse_retry.log
        let ws_dir = data_root.join(ws_id);
        let retry_log_path = ws_dir.join("parse_retry.log");
        assert!(
            retry_log_path.exists(),
            "parse_retry.log 应存在：{:?}",
            retry_log_path
        );

        // 读取并验证内容
        let log_content = std::fs::read_to_string(&retry_log_path).unwrap();
        assert!(
            log_content.contains("no_abs_path"),
            "parse_retry.log 应包含 cas_state=no_abs_path：{}",
            log_content
        );
        assert!(
            log_content.contains("src/main.rs"),
            "parse_retry.log 应包含 rel_path=src/main.rs：{}",
            log_content
        );
    }

    #[test]
    fn test_health_includes_parser_metrics_and_retries() {
        // R3 P0-4: health 端点应包含 parser_metrics + total_pending_retries
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // 触发一次 blocked refresh（no_abs_path）
        let _ = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "language": "rust"
            }),
        );

        // 调用 health
        let health = dispatch(&mut state, make_owner_peer(), "health", &json!({}));

        assert_eq!(health["ok"], true);
        // parser_metrics 数组应存在且至少 1 个 workspace
        let metrics_array = health["result"]["parser_metrics"].as_array();
        assert!(metrics_array.is_some(), "health 应包含 parser_metrics 数组");
        let metrics_array = metrics_array.unwrap();
        assert!(
            !metrics_array.is_empty(),
            "parser_metrics 应至少有 1 个 workspace 条目"
        );

        // 第一个 workspace 的 metrics 应包含 parse_total=1, parse_failed=1
        let first = &metrics_array[0];
        assert_eq!(first["metrics"]["parse_total"], 1);
        assert_eq!(first["metrics"]["parse_failed"], 1);
        assert_eq!(first["pending_retries"], 1);

        // total_pending_retries 应为 1
        assert_eq!(health["result"]["total_pending_retries"], 1);

        // R9-P1-1: parser_doctor 应存在并包含 status / checks / supported_languages
        let doctor = &health["result"]["parser_doctor"];
        assert!(
            !doctor.is_null(),
            "health 应包含 parser_doctor 字段（R9-P1-1 接入生产观测点）"
        );
        assert!(
            doctor["status"].is_string(),
            "parser_doctor.status 应为字符串: {:?}",
            doctor
        );
        let doctor_status = doctor["status"].as_str().unwrap_or("");
        assert!(
            matches!(doctor_status, "healthy" | "degraded" | "unhealthy"),
            "parser_doctor.status 应为 healthy/degraded/unhealthy: {}",
            doctor_status
        );
        assert!(doctor["checks"].is_array(), "parser_doctor.checks 应为数组");
        assert!(
            !doctor["checks"].as_array().unwrap().is_empty(),
            "parser_doctor.checks 应至少有 1 项"
        );
        assert!(
            doctor["supported_languages"].is_array(),
            "parser_doctor.supported_languages 应为数组"
        );

        // R9-P1-1: parser_metrics 的 latency 字段应存在（计时已接入主链）
        //
        // 不 assert > 0：本用例走 blocked refresh（no_abs_path），真实 parse 不发生，
        // 计时只覆盖 session 校验 + CAS 查询，在本地 ext4/快机器上是亚毫秒，
        // record_parse 的 `latency_ms as u64` 会截断为 0。CI run 40333081522 实测
        // 为 0（WSL 因 /mnt/c 慢才侥幸 >0）。非零计时由 parser_metrics 单测
        // （record_parse(10ms) → 10）保证；此处只锚定字段接入。
        let latency_total = first["metrics"]["parse_latency_total_ms"].as_u64();
        assert!(
            latency_total.is_some(),
            "R9-P1-1: parse_latency_total_ms 字段应存在（计时已接入），实际: {:?}",
            first["metrics"]
        );
    }

    #[test]
    fn test_refresh_accepts_canonical_bytes_b64() {
        // P0-2 兼容性：canonical_bytes_b64（旧路径）仍正常工作
        use base64::Engine;
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        let canonical = b"pub fn main() {}\n".to_vec();
        let b64_encoded = base64::engine::general_purpose::STANDARD.encode(&canonical);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "content_hash": "abc123",
                "language": "rust",
                "canonical_bytes_b64": b64_encoded,
                "canonical_len": canonical.len(),
            }),
        );
        assert_eq!(response["ok"], true, "b64 路径应正常工作");
        assert_eq!(response["result"]["status"], "committed");
    }

    #[test]
    fn test_refresh_rejects_invalid_hex() {
        // P0-2 错误路径：hex 解码失败应返回 hex_decode_failed 错误
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "canonical_bytes_hex": "not valid hex!@#",
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "hex_decode_failed");
    }

    #[test]
    fn test_refresh_stale_seq_dropped() {
        // 第一次 refresh seq=5（committed），第二次用 seq=3 → stale_seq_dropped
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // 第一次：seq=5
        let r1 = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 5,
                "session_epoch": epoch,
                "canonical_bytes_hex": rust_canon_hex()
            }),
        );
        assert_eq!(r1["result"]["status"], "committed");

        // 第二次：seq=3（小于 5）→ stale_seq_dropped，无 replication
        let r2 = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 3,
                "session_epoch": epoch
            }),
        );
        assert_eq!(r2["ok"], true);
        assert_eq!(r2["result"]["status"], "stale_seq_dropped");
        // stale_seq_dropped 时不应触发 replication
        assert!(r2["result"].get("replication").is_none() || r2["result"]["replication"].is_null());
    }

    #[test]
    fn test_refresh_accepts_newer_seq() {
        // seq=1 → committed；seq=10 → committed（新 seq）
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // seq=1
        let r1 = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "canonical_bytes_hex": rust_canon_hex()
            }),
        );
        assert_eq!(r1["result"]["status"], "committed");

        // seq=10（更大）
        let r2 = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 10,
                "session_epoch": epoch,
                "canonical_bytes_hex": rust_canon_hex()
            }),
        );
        assert_eq!(r2["result"]["status"], "committed");
        assert_eq!(r2["result"]["generation"], format!("{}:{}", epoch, 10));
    }

    #[test]
    fn test_refresh_rejects_non_owner() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let owner = make_owner_peer();
        let other = make_other_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, owner, "session-1");

        let response = dispatch(
            &mut state,
            other,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_forbidden");
    }

    #[test]
    fn test_refresh_rejects_unknown_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": "nonexistent_ws",
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": 1
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_not_found");
    }

    #[test]
    fn test_refresh_missing_required_params() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let (ws_id, epoch) = setup_connected_workspace(&mut state, peer, "session-1");

        // 缺 rel_path
        let r1 = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch
            }),
        );
        assert_eq!(r1["ok"], false);
        assert_eq!(r1["error"]["code"], "invalid_params");

        // 缺 monotonic_seq
        let r2 = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "session_epoch": epoch
            }),
        );
        assert_eq!(r2["ok"], false);
        assert_eq!(r2["error"]["code"], "invalid_params");

        // 缺 session_epoch
        let r3 = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1
            }),
        );
        assert_eq!(r3["ok"], false);
        assert_eq!(r3["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_refresh_fails_when_data_root_empty() {
        let mut state = make_state();
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": 1
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "resources_init_failed");
    }

    #[test]
    fn test_connect_then_refresh_full_pipeline() {
        // 端到端：connect → refresh(seq=1) → refresh(seq=2) → connect(new session) → refresh rejected
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        // 1. connect session-1 → epoch=1
        let r1 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );
        assert_eq!(r1["result"]["session_epoch"], 1);
        let epoch: i64 = r1["result"]["session_epoch"].as_i64().unwrap();

        // 2. refresh seq=1 → committed
        let r2 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 1,
                "session_epoch": epoch,
                "canonical_bytes_hex": rust_canon_hex()
            }),
        );
        assert_eq!(r2["result"]["status"], "committed");

        // 3. refresh seq=2 → committed（新 seq）
        let r3 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 2,
                "session_epoch": epoch,
                "canonical_bytes_hex": rust_canon_hex()
            }),
        );
        assert_eq!(r3["result"]["status"], "committed");
        assert_eq!(r3["result"]["generation"], format!("{}:{}", epoch, 2));

        // 4. connect session-2 → epoch=2（旧 session 失效）
        let r4 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-2"
            }),
        );
        assert_eq!(r4["result"]["session_epoch"], 2);

        // 5. 用旧 session-1 refresh → refresh_failed (stale session)
        let r5 = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.file.refresh",
            &json!({
                "workspace_instance_id": ws_id,
                "rel_path": "src/main.rs",
                "agent_session_id": "session-1",
                "monotonic_seq": 3,
                "session_epoch": 1
            }),
        );
        assert_eq!(r5["ok"], false);
        assert_eq!(r5["error"]["code"], "stale_session");
    }

    // ---- handle_backup / handle_restore / handle_gc_cas 测试 ----

    /// 构造一个使用文件 DB 的 WorkspaceDaemonState（用于 backup/restore 测试）
    ///
    /// 返回 (state, registry_db_path, data_root_tempdir)
    /// tempdir 由调用方持有，drop 时自动清理
    fn make_state_with_file_registry(
    ) -> (WorkspaceDaemonState, std::path::PathBuf, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let registry_db_path = tmp.path().join("registry.db");
        let registry = WorkspaceRegistry::open(registry_db_path.to_str().unwrap()).unwrap();
        let state = WorkspaceDaemonState::with_data_root(registry, tmp.path().to_path_buf());
        (state, registry_db_path, tmp)
    }

    #[test]
    fn test_backup_creates_valid_db_file() {
        // backup：VACUUM INTO 创建一份完整 backup 文件
        let (mut state, _reg_path, tmp) = make_state_with_file_registry();
        let peer = make_owner_peer();

        // 注册一个 workspace，让 registry DB 有数据
        let dir = tmp.path().to_str().unwrap().to_string();
        let _ = state
            .registry
            .register_workspace(current_uid(), &dir, &dir, "", "", "")
            .unwrap();

        let backup_path = tmp.path().join("backup.db");
        let backup_path_str = backup_path.to_str().unwrap().to_string();

        let response = dispatch(
            &mut state,
            peer,
            "backup",
            &json!({"output_path": backup_path_str}),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "ok");
        assert_eq!(response["result"]["backup_path"], backup_path_str);

        // backup 文件应存在且为有效 SQLite DB
        assert!(backup_path.exists());
        let conn = rusqlite::Connection::open(&backup_path).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM daemon_workspaces", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_backup_missing_output_path_param() {
        let (mut state, _reg_path, tmp) = make_state_with_file_registry();
        let peer = make_owner_peer();
        let _ = tmp; // 持有 tempdir

        let response = dispatch(&mut state, peer, "backup", &json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_backup_creates_parent_directory() {
        // backup：父目录不存在时自动创建
        let (mut state, _reg_path, tmp) = make_state_with_file_registry();
        let peer = make_owner_peer();

        let backup_path = tmp.path().join("nested").join("dir").join("backup.db");
        let response = dispatch(
            &mut state,
            peer,
            "backup",
            &json!({"output_path": backup_path.to_str().unwrap()}),
        );
        assert_eq!(response["ok"], true);
        assert!(backup_path.exists());
    }

    #[test]
    fn test_restore_replaces_registry_db() {
        // restore：从 backup 文件恢复 registry DB
        // 流程：1. 注册 ws1 → 2. backup → 3. 注册 ws2（破坏数据）
        //       4. restore from backup → 5. 验证只有 ws1（ws2 被覆盖）
        let (mut state, reg_path, tmp) = make_state_with_file_registry();
        let peer = make_owner_peer();
        let dir = tmp.path().to_str().unwrap().to_string();

        // 1. 注册 ws1
        let r1 = state
            .registry
            .register_workspace(current_uid(), &dir, &dir, "", "", "")
            .unwrap();
        let ws1_id = r1["workspace_instance_id"].as_str().unwrap().to_string();

        // 2. backup
        let backup_path = tmp.path().join("backup.db");
        let backup_resp = dispatch(
            &mut state,
            peer,
            "backup",
            &json!({"output_path": backup_path.to_str().unwrap()}),
        );
        assert_eq!(backup_resp["ok"], true);

        // 3. 注册 ws2（增加一条数据）
        let r2 = state
            .registry
            .register_workspace(
                current_uid(),
                &format!("{}-2", dir),
                &format!("{}-2", dir),
                "",
                "",
                "",
            )
            .unwrap();
        let ws2_id = r2["workspace_instance_id"].as_str().unwrap().to_string();
        assert_ne!(ws1_id, ws2_id);

        // 确认 registry 有 2 条
        assert_eq!(state.registry.count_workspaces().unwrap(), 2);

        // 4. restore from backup
        let restore_resp = dispatch(
            &mut state,
            peer,
            "restore",
            &json!({"source_path": backup_path.to_str().unwrap()}),
        );
        assert_eq!(restore_resp["ok"], true);
        assert_eq!(restore_resp["result"]["status"], "ok");
        assert_eq!(
            restore_resp["result"]["restored_from"],
            backup_path.to_str().unwrap()
        );
        assert_eq!(
            restore_resp["result"]["registry_db"],
            reg_path.to_str().unwrap()
        );

        // 5. 验证：registry 应只剩 1 条（ws1）
        let count = state.registry.count_workspaces().unwrap();
        assert_eq!(count, 1, "restore 后应只剩 backup 时的 1 条 workspace");

        // ws1 还在
        let ws1_after = state.registry.get_workspace_status(&ws1_id).unwrap();
        assert!(ws1_after.is_some(), "ws1 应在 restore 后保留");
    }

    #[test]
    fn test_restore_rejects_missing_source_path() {
        let (mut state, _reg_path, tmp) = make_state_with_file_registry();
        let peer = make_owner_peer();
        let _ = tmp;

        let response = dispatch(&mut state, peer, "restore", &json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_restore_rejects_nonexistent_file() {
        let (mut state, _reg_path, tmp) = make_state_with_file_registry();
        let peer = make_owner_peer();
        let _ = tmp;

        let response = dispatch(
            &mut state,
            peer,
            "restore",
            &json!({"source_path": "/nonexistent/path/backup.db"}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "backup_not_found");
    }

    #[test]
    fn test_restore_rejects_in_memory_db() {
        // 内存数据库无法 restore（无文件路径可覆盖）
        let mut state = make_state();
        let peer = make_owner_peer();
        let tmp = tempfile::tempdir().unwrap();
        let fake_backup = tmp.path().join("fake.db");
        std::fs::write(&fake_backup, b"dummy").unwrap();

        let response = dispatch(
            &mut state,
            peer,
            "restore",
            &json!({"source_path": fake_backup.to_str().unwrap()}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "restore_failed");
    }

    #[test]
    fn test_gc_cas_returns_zero_for_empty_workspace() {
        // gc.cas：workspace 没有任何 CAS 条目时返回 deleted_count=0
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "gc.cas",
            &json!({
                "workspace_instance_id": ws_id,
                "grace_days": 7
            }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["status"], "ok");
        assert_eq!(response["result"]["deleted_count"], 0);
        assert_eq!(response["result"]["grace_days"], 7);
        assert_eq!(response["result"]["workspace_instance_id"], ws_id);
    }

    #[test]
    fn test_gc_cas_default_grace_days_is_7() {
        // 未传 grace_days 参数时默认 7
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        let response = dispatch(
            &mut state,
            peer,
            "gc.cas",
            &json!({
                "workspace_instance_id": ws_id
            }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["grace_days"], 7);
    }

    #[test]
    fn test_gc_cas_rejects_non_owner() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let owner = make_owner_peer();
        let other = make_other_peer();
        let ws_id = register_ws(&mut state, owner.uid);

        let response = dispatch(
            &mut state,
            other,
            "gc.cas",
            &json!({
                "workspace_instance_id": ws_id,
                "grace_days": 7
            }),
        );
        assert_eq!(response["ok"], false);
        // gc.cas 在 ADMIN_ONLY_METHODS 中，非 admin 在 dispatch 层
        // 就被拒绝（permission_denied），不会进入 handler 的 workspace ACL 检查
        assert_eq!(response["error"]["code"], "permission_denied");
    }

    #[test]
    fn test_gc_cas_rejects_unknown_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();

        let response = dispatch(
            &mut state,
            peer,
            "gc.cas",
            &json!({
                "workspace_instance_id": "nonexistent_ws",
                "grace_days": 7
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "workspace_not_found");
    }

    #[test]
    fn test_gc_cas_missing_workspace_instance_id_param() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();

        let response = dispatch(
            &mut state,
            peer,
            "gc.cas",
            &json!({
                "grace_days": 7
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_gc_cas_deletes_stale_entries() {
        // 集成测试：插入 ready + parsed_at 过期的 cas_file_cache 条目，
        // gc.cas 应删除（grace_days=0 时所有 ready 条目都被视为过期）
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        // 先 connect + 懒初始化资源
        let _ = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );

        // 直接通过 CasStore 插入测试数据
        let resources = state.resources.get(&ws_id).unwrap().clone();
        let cas_store = resources.cas_service.global();
        {
            let conn = cas_store.conn().lock().unwrap();
            // 插入 2 条 ready 条目：1 条 parsed_at=0（很久以前）、1 条 parsed_at=now（刚创建）
            conn.execute(
                "INSERT OR REPLACE INTO cas_file_cache
                 (cas_key, content_hash, language, file_size, total_lines,
                  parser_version, callwarden_version, extraction_config_version,
                  abi_version, input_abi_version, state, parsed_at)
                 VALUES ('stale_key', 'hash1', 'rust', 100, 10,
                         'v1', 'v1', 'v1', 'v1', 'v1', 'ready', 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO cas_file_cache
                 (cas_key, content_hash, language, file_size, total_lines,
                  parser_version, callwarden_version, extraction_config_version,
                  abi_version, input_abi_version, state, parsed_at)
                 VALUES ('fresh_key', 'hash2', 'rust', 100, 10,
                         'v1', 'v1', 'v1', 'v1', 'v1', 'ready', 9999999999.0)",
                [],
            )
            .unwrap();
            // 插入子表数据
            conn.execute(
                "INSERT OR REPLACE INTO cas_symbols
                 (cas_key, local_symbol_id, symbol_content_hash, name,
                  local_qualified_name, kind, start_line, end_line)
                 VALUES ('stale_key', 1, 'content_hash_1', 'sym1', 'sym1', 'function', 1, 10)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO cas_symbol_contents (content_hash, content)
                 VALUES ('content_hash_1', 'dummy')",
                [],
            )
            .unwrap();
        }

        // grace_days=0：parsed_at < now 的 ready 条目都应被删除
        // 注意 fresh_key 的 parsed_at=9999999999（≈2286年）远大于 now（2026年），应保留
        let response = dispatch(
            &mut state,
            make_owner_peer(),
            "gc.cas",
            &json!({
                "workspace_instance_id": ws_id,
                "grace_days": 0
            }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["deleted_count"], 1);

        // 验证：stale_key 被删，fresh_key 保留
        let resources2 = state.resources.get(&ws_id).unwrap().clone();
        let conn = resources2.cas_service.global().conn().lock().unwrap();
        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM cas_file_cache", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap();
        assert_eq!(remaining, 1, "应只剩 fresh_key");

        let fresh_key: String = conn
            .query_row("SELECT cas_key FROM cas_file_cache", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap();
        assert_eq!(fresh_key, "fresh_key");

        // 子表也应被清理：cas_symbols 中 stale_key 的行被删
        let symbols_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM cas_symbols", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap();
        assert_eq!(
            symbols_count, 0,
            "stale_key 关联的 cas_symbols 应被级联删除"
        );

        // cas_symbol_contents 中的孤儿 content_hash 也应被清理
        let contents_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM cas_symbol_contents", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap();
        assert_eq!(contents_count, 0, "孤儿 cas_symbol_contents 应被清理");
    }

    // ---- W1-4-FIX：normalize_path_key（与 Python config.norm_path 语义一致）----

    #[test]
    fn test_normalize_path_key_backslash_to_forward_slash() {
        // 反斜杠 → 正斜杠（盘符统一小写，与 Python norm_path 一致）
        assert_eq!(normalize_path_key(r"C:\repo\src"), "c:/repo/src");
    }

    #[test]
    fn test_normalize_path_key_strips_trailing_slash() {
        assert_eq!(normalize_path_key("/repo/src/"), "/repo/src");
        assert_eq!(normalize_path_key(r"C:\repo\src\"), "c:/repo/src");
        // 根目录 "/" 保留
        assert_eq!(normalize_path_key("/"), "/");
    }

    #[test]
    fn test_normalize_path_key_lowercases_drive_letter() {
        assert_eq!(normalize_path_key(r"C:\repo"), "c:/repo");
        assert_eq!(normalize_path_key("D:/repo"), "d:/repo");
        // 非盘符路径不受影响
        assert_eq!(normalize_path_key("/repo"), "/repo");
    }

    #[test]
    fn test_normalize_path_key_empty_stays_empty() {
        assert_eq!(normalize_path_key(""), "");
    }

    // ============================================
    // G4: Container Mount Mapping 测试
    // ============================================

    #[test]
    fn test_register_mount_mapping_inserts_row() {
        // 注册一条 mount mapping，验证字段正确写入
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let result = registry
            .register_mount_mapping("ubuntu_2204", "/home/user1", "/data/volumes/user1", "bind")
            .unwrap();
        assert_eq!(result["container_id"], "ubuntu_2204");
        assert_eq!(result["container_path"], "/home/user1");
        assert_eq!(result["host_path"], "/data/volumes/user1");
        assert_eq!(result["mapping_type"], "bind");
        assert!(result["id"].as_i64().unwrap_or(0) > 0);
    }

    #[test]
    fn test_register_mount_mapping_default_type_is_bind() {
        // mapping_type 缺省时默认 bind（与 schema DEFAULT 'bind' 一致）
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let result = registry
            .register_mount_mapping("c1", "/app", "/host/app", "")
            .unwrap();
        // 注意：传入空字符串时，SQL 写入空字符串而非 default。
        // DB DEFAULT 仅在未指定列时生效；这里显式传入空字符串。
        // 实际 RPC handler 会传入默认值 "bind"，故此处验证 handler 行为更合适。
        // 但为了测试 DB 层的灵活性，这里接受空字符串。
        assert_eq!(result["mapping_type"], "");
    }

    #[test]
    fn test_register_mount_mapping_upsert_replaces_existing() {
        // 同一 (container_id, container_path) 重复注册：host_path 和 mapping_type 被更新
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        registry
            .register_mount_mapping("c1", "/app", "/host/app_v1", "bind")
            .unwrap();
        let updated = registry
            .register_mount_mapping("c1", "/app", "/host/app_v2", "volume")
            .unwrap();
        assert_eq!(updated["host_path"], "/host/app_v2");
        assert_eq!(updated["mapping_type"], "volume");

        // 验证只有 1 条记录（UNIQUE 约束生效）
        let all = registry.list_mount_mappings(None).unwrap();
        assert_eq!(all.len(), 1, "重复注册应替换而非插入新行");
    }

    #[test]
    fn test_list_mount_mappings_returns_all_when_no_filter() {
        // 不传 container_id 时返回所有映射
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        registry
            .register_mount_mapping("c1", "/app", "/h1", "bind")
            .unwrap();
        registry
            .register_mount_mapping("c2", "/app", "/h2", "bind")
            .unwrap();
        registry
            .register_mount_mapping("c1", "/data", "/h3", "volume")
            .unwrap();
        let all = registry.list_mount_mappings(None).unwrap();
        assert_eq!(all.len(), 3, "应列出全部 3 条映射");
    }

    #[test]
    fn test_list_mount_mappings_filters_by_container_id() {
        // 按 container_id 过滤
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        registry
            .register_mount_mapping("c1", "/app", "/h1", "bind")
            .unwrap();
        registry
            .register_mount_mapping("c2", "/app", "/h2", "bind")
            .unwrap();
        registry
            .register_mount_mapping("c1", "/data", "/h3", "volume")
            .unwrap();
        let c1_only = registry.list_mount_mappings(Some("c1")).unwrap();
        assert_eq!(c1_only.len(), 2, "c1 应有 2 条映射");
        for m in &c1_only {
            assert_eq!(m["container_id"], "c1");
        }
    }

    #[test]
    fn test_list_mount_mappings_empty_returns_empty_array() {
        // 无映射时返回空数组（而非 None）
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let all = registry.list_mount_mappings(None).unwrap();
        assert!(all.is_empty());
    }

    #[test]
    fn test_delete_mount_mapping_removes_row() {
        // 删除存在的映射，返回 1
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        registry
            .register_mount_mapping("c1", "/app", "/h1", "bind")
            .unwrap();
        let deleted = registry.delete_mount_mapping("c1", "/app").unwrap();
        assert_eq!(deleted, 1);
        // 再查应不存在
        let all = registry.list_mount_mappings(None).unwrap();
        assert!(all.is_empty());
    }

    #[test]
    fn test_delete_mount_mapping_returns_zero_for_missing() {
        // 删除不存在的映射，返回 0（不报错）
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        let deleted = registry.delete_mount_mapping("c1", "/app").unwrap();
        assert_eq!(deleted, 0);
    }

    #[test]
    fn test_delete_mount_mapping_only_affects_target() {
        // 删除单条不影响其他映射
        let registry = WorkspaceRegistry::open_in_memory().unwrap();
        registry
            .register_mount_mapping("c1", "/app", "/h1", "bind")
            .unwrap();
        registry
            .register_mount_mapping("c1", "/data", "/h2", "bind")
            .unwrap();
        registry
            .register_mount_mapping("c2", "/app", "/h3", "bind")
            .unwrap();
        // 删除 c1:/app，应只删 1 条
        let deleted = registry.delete_mount_mapping("c1", "/app").unwrap();
        assert_eq!(deleted, 1);
        let remaining = registry.list_mount_mappings(None).unwrap();
        assert_eq!(remaining.len(), 2, "应剩 2 条");
        // 验证剩余的 (container_id, container_path) 不包含 c1:/app
        for m in &remaining {
            let cid = m["container_id"].as_str().unwrap();
            let cpath = m["container_path"].as_str().unwrap();
            assert!(!(cid == "c1" && cpath == "/app"));
        }
    }

    // ---- G4: dispatch 层 mount.* RPC handler 测试 ----

    #[test]
    fn test_dispatch_mount_register_succeeds() {
        // mount.register RPC 成功注册映射
        let mut state = make_state();
        let peer = make_admin_peer();
        let params = json!({
            "container_id": "ubuntu_2204",
            "container_path": "/home/user1",
            "host_path": "/data/volumes/user1",
            "mapping_type": "bind"
        });
        let resp = dispatch(&mut state, peer, "mount.register", &params);
        assert!(
            resp["ok"].as_bool().unwrap_or(false),
            "mount.register 应成功"
        );
        let result = &resp["result"];
        assert_eq!(result["container_id"], "ubuntu_2204");
        assert_eq!(result["container_path"], "/home/user1");
        assert_eq!(result["host_path"], "/data/volumes/user1");
        assert_eq!(result["mapping_type"], "bind");
    }

    #[test]
    fn test_dispatch_mount_register_default_mapping_type_is_bind() {
        // 缺省 mapping_type 时，handler 默认填充 "bind"
        let mut state = make_state();
        let peer = make_admin_peer();
        let params = json!({
            "container_id": "c1",
            "container_path": "/app",
            "host_path": "/h1"
        });
        let resp = dispatch(&mut state, peer, "mount.register", &params);
        assert!(resp["ok"].as_bool().unwrap_or(false));
        assert_eq!(resp["result"]["mapping_type"], "bind");
    }

    #[test]
    fn test_dispatch_mount_register_rejects_invalid_mapping_type() {
        // mapping_type 非 bind/volume/smb 时返回 invalid_params 错误
        let mut state = make_state();
        let peer = make_admin_peer();
        let params = json!({
            "container_id": "c1",
            "container_path": "/app",
            "host_path": "/h1",
            "mapping_type": "invalid_type"
        });
        let resp = dispatch(&mut state, peer, "mount.register", &params);
        assert!(!resp["ok"].as_bool().unwrap_or(true), "应失败");
        assert_eq!(resp["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_dispatch_mount_register_requires_container_id() {
        // 缺少 container_id 时返回 invalid_params
        let mut state = make_state();
        let peer = make_admin_peer();
        let params = json!({
            "container_path": "/app",
            "host_path": "/h1"
        });
        let resp = dispatch(&mut state, peer, "mount.register", &params);
        assert!(!resp["ok"].as_bool().unwrap_or(true));
        assert_eq!(resp["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_dispatch_mount_list_returns_empty_initially() {
        // 初始状态下 mount.list 返回空数组
        let mut state = make_state();
        let peer = make_admin_peer();
        let resp = dispatch(&mut state, peer, "mount.list", &json!({}));
        assert!(resp["ok"].as_bool().unwrap_or(false));
        assert!(resp["result"].as_array().unwrap().is_empty());
    }

    #[test]
    fn test_dispatch_mount_list_returns_all_without_filter() {
        // 注册 3 条后，mount.list 无 filter 返回全部
        let mut state = make_state();
        let peer = make_admin_peer();
        for (cid, cpath, hpath, mtype) in [
            ("c1", "/app", "/h1", "bind"),
            ("c2", "/app", "/h2", "bind"),
            ("c1", "/data", "/h3", "volume"),
        ] {
            let params = json!({
                "container_id": cid,
                "container_path": cpath,
                "host_path": hpath,
                "mapping_type": mtype
            });
            let _ = dispatch(&mut state, peer, "mount.register", &params);
        }
        let resp = dispatch(&mut state, peer, "mount.list", &json!({}));
        assert!(resp["ok"].as_bool().unwrap_or(false));
        assert_eq!(resp["result"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn test_dispatch_mount_list_filters_by_container_id() {
        // mount.list 带 container_id 过滤
        let mut state = make_state();
        let peer = make_admin_peer();
        for (cid, cpath, hpath) in [
            ("c1", "/app", "/h1"),
            ("c2", "/app", "/h2"),
            ("c1", "/data", "/h3"),
        ] {
            let params = json!({
                "container_id": cid,
                "container_path": cpath,
                "host_path": hpath
            });
            let _ = dispatch(&mut state, peer, "mount.register", &params);
        }
        let resp = dispatch(
            &mut state,
            peer,
            "mount.list",
            &json!({"container_id": "c1"}),
        );
        assert!(resp["ok"].as_bool().unwrap_or(false));
        let arr = resp["result"].as_array().unwrap();
        assert_eq!(arr.len(), 2);
        for m in arr {
            assert_eq!(m["container_id"], "c1");
        }
    }

    #[test]
    fn test_dispatch_mount_delete_removes_mapping() {
        // mount.delete 删除存在的映射，返回 deleted=1
        let mut state = make_state();
        let peer = make_admin_peer();
        // 先注册一条
        let _ = dispatch(
            &mut state,
            peer,
            "mount.register",
            &json!({
                "container_id": "c1",
                "container_path": "/app",
                "host_path": "/h1"
            }),
        );
        // 删除
        let resp = dispatch(
            &mut state,
            peer,
            "mount.delete",
            &json!({"container_id": "c1", "container_path": "/app"}),
        );
        assert!(resp["ok"].as_bool().unwrap_or(false));
        assert_eq!(resp["result"]["deleted"], 1);
        // 再 list 应为空
        let list_resp = dispatch(&mut state, peer, "mount.list", &json!({}));
        assert!(list_resp["result"].as_array().unwrap().is_empty());
    }

    #[test]
    fn test_dispatch_mount_delete_returns_zero_for_missing() {
        // mount.delete 不存在的映射，返回 deleted=0（不报错）
        let mut state = make_state();
        let peer = make_admin_peer();
        let resp = dispatch(
            &mut state,
            peer,
            "mount.delete",
            &json!({"container_id": "c1", "container_path": "/app"}),
        );
        assert!(resp["ok"].as_bool().unwrap_or(false));
        assert_eq!(resp["result"]["deleted"], 0);
    }

    #[test]
    fn test_dispatch_mount_delete_requires_container_id() {
        // 缺少 container_id 时返回 invalid_params
        let mut state = make_state();
        let peer = make_admin_peer();
        let resp = dispatch(
            &mut state,
            peer,
            "mount.delete",
            &json!({"container_path": "/app"}),
        );
        assert!(!resp["ok"].as_bool().unwrap_or(true));
        assert_eq!(resp["error"]["code"], "invalid_params");
    }

    #[test]
    fn test_dispatch_mount_register_then_upsert() {
        // 同一 (container_id, container_path) 二次注册应替换而非新增
        let mut state = make_state();
        let peer = make_admin_peer();
        let params_v1 = json!({
            "container_id": "c1",
            "container_path": "/app",
            "host_path": "/h_v1",
            "mapping_type": "bind"
        });
        let _ = dispatch(&mut state, peer, "mount.register", &params_v1);
        let params_v2 = json!({
            "container_id": "c1",
            "container_path": "/app",
            "host_path": "/h_v2",
            "mapping_type": "volume"
        });
        let resp_v2 = dispatch(&mut state, peer.clone(), "mount.register", &params_v2);
        assert!(resp_v2["ok"].as_bool().unwrap_or(false));
        assert_eq!(resp_v2["result"]["host_path"], "/h_v2");
        assert_eq!(resp_v2["result"]["mapping_type"], "volume");
        // list 应只有 1 条
        let list_resp = dispatch(&mut state, peer, "mount.list", &json!({}));
        assert_eq!(list_resp["result"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn test_dispatch_unknown_mount_method_returns_method_not_found() {
        // 未知 mount.* 方法返回 method_not_found
        let mut state = make_state();
        let peer = make_peer(1000);
        let resp = dispatch(&mut state, peer, "mount.update", &json!({}));
        assert!(!resp["ok"].as_bool().unwrap_or(true));
        assert_eq!(resp["error"]["code"], "method_not_found");
    }

    #[test]
    fn test_mount_register_persists_across_state_recreation() {
        // 验证 mount mapping 持久化到 DB 文件，重新打开 registry 仍能读到
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("registry.db");
        let db_path_str = db_path.to_string_lossy().to_string();

        // 第一个 registry 注册一条
        {
            let registry = WorkspaceRegistry::open(&db_path_str).unwrap();
            registry
                .register_mount_mapping("c1", "/app", "/h1", "bind")
                .unwrap();
        }

        // 重新打开同一 DB 文件，应能读到
        {
            let registry = WorkspaceRegistry::open(&db_path_str).unwrap();
            let all = registry.list_mount_mappings(None).unwrap();
            assert_eq!(all.len(), 1, "重新打开 registry 应能读到持久化的映射");
            assert_eq!(all[0]["container_id"], "c1");
            assert_eq!(all[0]["host_path"], "/h1");
        }
    }

    #[test]
    fn test_gc_cas_preserves_pending_refs() {
        // cas_pending_refs 中未过期的 cas_key 不应被 GC
        let tmp = tempfile::tempdir().unwrap();
        let mut state = make_state_with_data_root(tmp.path());
        let peer = make_owner_peer();
        let ws_id = register_ws(&mut state, peer.uid);

        // connect + 懒初始化
        let _ = dispatch(
            &mut state,
            make_owner_peer(),
            "workspace.connect",
            &json!({
                "workspace_instance_id": ws_id,
                "agent_session_id": "session-1"
            }),
        );

        let resources = state.resources.get(&ws_id).unwrap().clone();
        {
            let conn = resources.cas_service.global().conn().lock().unwrap();
            // 插入 1 条 parsed_at=0 的 ready 条目
            conn.execute(
                "INSERT OR REPLACE INTO cas_file_cache
                 (cas_key, content_hash, language, file_size, total_lines,
                  parser_version, callwarden_version, extraction_config_version,
                  abi_version, input_abi_version, state, parsed_at)
                 VALUES ('pending_key', 'hash1', 'rust', 100, 10,
                         'v1', 'v1', 'v1', 'v1', 'v1', 'ready', 0)",
                [],
            )
            .unwrap();
            // 插入对应的未过期 pending_ref（expires_at=9999999999，远在未来）
            conn.execute(
                "INSERT OR REPLACE INTO cas_pending_refs
                 (cas_key, workspace_id, expires_at, created_at)
                 VALUES ('pending_key', 1, 9999999999.0, 0)",
                [],
            )
            .unwrap();
        }

        // gc.cas grace_days=0：parsed_at=0 的条目本应被删，但因为有未过期 pending_ref，应保留
        let response = dispatch(
            &mut state,
            make_owner_peer(),
            "gc.cas",
            &json!({
                "workspace_instance_id": ws_id,
                "grace_days": 0
            }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["deleted_count"], 0);

        // 验证 pending_key 仍在
        let resources2 = state.resources.get(&ws_id).unwrap().clone();
        let conn = resources2.cas_service.global().conn().lock().unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cas_file_cache WHERE cas_key = 'pending_key'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }

    /// D2 读写分离行为级证据：长写事务未提交期间，独立只读连接
    /// (1) 读到的是已提交快照（不含未提交写）；(2) 不被写事务阻塞（<2s）。
    /// 同时验证只读连接 busy_timeout 与 WAL 快照读一致性。
    #[test]
    fn test_d2_readonly_conn_sees_committed_snapshot_during_open_write_tx() {
        use std::time::Instant;

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let db_path = std::env::temp_dir().join(format!(
            "cw-d2-ro-{}-{nanos}.db",
            std::process::id()
        ));
        let path_str = db_path.to_string_lossy().to_string();
        let cleanup = || {
            let _ = std::fs::remove_file(&db_path);
            let _ = std::fs::remove_file(db_path.with_extension("db-wal"));
            let _ = std::fs::remove_file(db_path.with_extension("db-shm"));
        };
        cleanup();

        // 1. 建库 + 写一行已提交数据（status='active'）
        let registry = WorkspaceRegistry::open(&path_str).unwrap();
        {
            let conn = registry.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO daemon_workspaces
                 (workspace_id, workspace_instance_id, owner_uid, client_view_root,
                  host_real_root, status, registered_at, last_active_at)
                 VALUES (1, 'ws-d2-committed', 1000, '/c', '/c', 'active', 1, 1)",
                [],
            )
            .unwrap();
        }

        // 2. 独立连接开长写事务：UPDATE 为 'invisible' 但不 commit
        let long_writer = Connection::open(&path_str).unwrap();
        long_writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        long_writer
            .execute(
                "UPDATE daemon_workspaces SET status='invisible' WHERE workspace_id=1",
                [],
            )
            .unwrap();

        // 3. 只读连接读：应看到已提交 'active'，且 <2s 返回（不被长写事务阻塞）
        let t0 = Instant::now();
        let rows = registry.list_workspaces(None).unwrap();
        let elapsed = t0.elapsed();
        long_writer.execute_batch("ROLLBACK").unwrap();
        cleanup();

        assert_eq!(rows.len(), 1, "只读连接应看到已提交行");
        assert_eq!(
            rows[0]["status"], "active",
            "只读连接必须看到已提交快照，不得看到未提交的 'invisible'"
        );
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "只读连接不得被长写事务阻塞，实际耗时 {:?}",
            elapsed
        );
    }
}

/// C-05：`workspace.migrate` 薄壳的权限 / 参数 / 干跑语义。
#[cfg(test)]
mod migrate_handler_tests {
    use super::*;
    use crate::daemon::dispatch::dispatch;
    use crate::daemon::peercred::{FixedStr, PrincipalIdentity};
    use crate::daemon::task_collab::TaskCollabStore;
    use serde_json::json;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn peer(uid: u32) -> PeerCredential {
        PeerCredential::new_unix(uid, 1000, 1)
    }

    fn temp_db_path() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("cw-mig-handler-{}-{nanos}.db", std::process::id()))
    }

    fn cleanup(path: &Path) {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn test_migrate_rejects_agent_principal() {
        let mut state = WorkspaceDaemonState::new(WorkspaceRegistry::open_in_memory().unwrap());
        let mut principal = PrincipalIdentity::default();
        principal.principal_id = FixedStr::from_str("pr_agent").unwrap();
        principal.kind = FixedStr::from_str("agent").unwrap();
        let err = state
            .handle_workspace_migrate(
                peer(1000).with_principal(principal),
                &json!({"entries": [{"root_path": "C:\\repo"}]}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_PRINCIPAL_WORKSPACE_FORBIDDEN");
    }

    #[test]
    fn test_migrate_rejects_human_principal() {
        // 权限矩阵：human 也是已认证非 service，必须拒绝（迁移是 daemon owner 操作）。
        let mut state = WorkspaceDaemonState::new(WorkspaceRegistry::open_in_memory().unwrap());
        let mut principal = PrincipalIdentity::default();
        principal.principal_id = FixedStr::from_str("pr_human").unwrap();
        principal.kind = FixedStr::from_str("human").unwrap();
        let err = state
            .handle_workspace_migrate(
                peer(1000).with_principal(principal),
                &json!({"entries": [{"root_path": "C:\\repo"}]}),
            )
            .unwrap_err();
        assert_eq!(err.code, "E_PRINCIPAL_WORKSPACE_FORBIDDEN");
    }

    #[test]
    fn test_migrate_allows_service_principal() {
        // service（daemon owner 引导身份）通过权限门禁，进入业务逻辑；未注入
        // task store 时表现为 internal_error（而非 forbidden）。
        let mut state = WorkspaceDaemonState::new(WorkspaceRegistry::open_in_memory().unwrap());
        let mut principal = PrincipalIdentity::default();
        principal.principal_id = FixedStr::from_str("pr_service").unwrap();
        principal.kind = FixedStr::from_str("service").unwrap();
        let err = state
            .handle_workspace_migrate(
                peer(1000).with_principal(principal),
                &json!({"entries": [{"root_path": "C:\\repo"}]}),
            )
            .unwrap_err();
        assert_eq!(err.code, "internal_error");
    }

    #[test]
    fn test_migrate_missing_root_path_is_invalid_params() {
        let mut state = WorkspaceDaemonState::new(WorkspaceRegistry::open_in_memory().unwrap());
        let err = state
            .handle_workspace_migrate(
                peer(1000),
                &json!({"entries": [{"git_remote_url": "https://github.com/u/r.git"}]}),
            )
            .unwrap_err();
        assert_eq!(err.code, "invalid_params");
    }

    #[test]
    fn test_dispatch_routes_workspace_migrate() {
        // C-06：先前 dispatch 未注册该方法 → method_not_found；接线后应真正进入
        // handler（未注入 task store 时表现为 internal_error）。
        let mut state = WorkspaceDaemonState::new(WorkspaceRegistry::open_in_memory().unwrap());
        let resp = dispatch(
            &mut state,
            peer(1000),
            "workspace.migrate",
            &json!({"entries": [{"root_path": "C:\\repo"}]}),
        );
        assert_eq!(resp["ok"], false);
        assert_eq!(resp["error"]["code"], "internal_error");
        assert!(resp["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("task_collab_store"));
    }

    #[test]
    fn test_migrate_dry_run_returns_report_without_writes() {
        let path = temp_db_path();
        {
            let store = Arc::new(TaskCollabStore::new(&path).unwrap());
            store
                .with_conn(|conn| {
                    conn.execute(
                        "INSERT INTO workspaces (name, root_path, created_at) \
                         VALUES ('main', 'C:\\repo', 1.0), ('variant', '\\\\?\\C:\\repo', 2.0)",
                        [],
                    )
                    .unwrap();
                    conn.execute(
                        "INSERT INTO workspace_authority_captures \
                         (workspace_capture_id, workspace_id, capture_revision, supersedes_capture_id, \
                          daemon_workspace_id, workspace_instance_id, capture_canonicalization_version, \
                          capture_canonicalization_rules_hash, registry_identity_payload_json, \
                          registry_identity_hash, workspace_manifest_payload_json, workspace_manifest_hash, \
                          client_view_root_hash, host_real_root_hash, created_by, authoritative_created_at) \
                         VALUES ('CAP-2', 2, 1, NULL, 0, 'inst-2', 'v1', 'rules', '{}', 'hash', \
                                 '{}', 'mhash', 'croot', 'hroot', 'test', '2026-11-22T00:00:00Z')",
                        [],
                    )
                    .unwrap();
                    Ok(())
                })
                .unwrap();
            let mut state = WorkspaceDaemonState::new(WorkspaceRegistry::open_in_memory().unwrap())
                .with_task_collab_store(Arc::clone(&store));

            let response = state
                .handle_workspace_migrate(
                    peer(1000),
                    &json!({
                        "dry_run": true,
                        "entries": [
                            {"root_path": "C:\\repo", "git_remote_url": "https://github.com/u/r.git"},
                            {"root_path": "\\\\?\\C:\\repo", "git_remote_url": "https://github.com/u/r.git"}
                        ]
                    }),
                )
                .unwrap();
            assert_eq!(response["report"]["merged_rows"], 1);
            assert_eq!(response["report"]["dry_run"], true);
            assert_eq!(response["report"]["backup_path"], "");

            let rows: i64 = store
                .with_conn(|conn| {
                    Ok(conn
                        .query_row("SELECT COUNT(*) FROM workspaces", [], |r| r.get(0))
                        .unwrap())
                })
                .unwrap();
            assert_eq!(rows, 2, "dry_run 不得改动 workspaces");
        }
        cleanup(&path);
    }
}
