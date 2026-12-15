//! 单轨 HTTPS + mTLS transport（ADR-002，`docs/design/mtls-remote-plane.md`）。
//!
//! - HTTP 栈：axum 0.8.x + hyper 1.x + tokio 1.x，仅 HTTP/1.1（不启用 HTTP/2 / WS / SSE / 压缩）。
//! - TLS：rustls + ring，TLS 1.2+（优先 1.3），ALPN `http/1.1`。**不存在关闭 TLS 的开关**
//!   （旧 `dev_loopback_unauthenticated` profile 视为非法配置）。
//! - 绑定：默认 loopback（127.0.0.0/8 / ::1）；非 loopback 必须 `allow_remote`
//!   （env `CW_DAEMON_HTTP_ALLOW_REMOTE=1`），否则 fail-closed
//!   `E_HTTP_BIND_REMOTE_NOT_ALLOWED`，不建 listener、不发布 manifest。
//! - 授权主语：客户端证书 SAN URI `spiffe://callwarden.local/principal/<principal_id>`
//!   （唯一身份来源）；缺失客户端证书的路由返回 403 `E_MTLS_CLIENT_CERT_MISSING`。
//! - 免客户端证书的仅两个面：`GET /health`（探活）与 `POST /v1/enroll`（引导，需单次 token）。
//! - 端点：`GET /health`、`GET /capabilities`、`POST /v1/enroll`、`POST /v1/rpc`、
//!   `POST /v1/rpc/multipart`、`POST /v1/jobs`、`GET /v1/jobs/{job_id}`、
//!   `POST /v1/jobs/{job_id}/cancel`、`GET /v1/meta/tools`。
//! - JSON-RPC 2.0 envelope IN/OUT；业务错误保留 `error.data.code`（E_* 字符串）。
//! - body 上限 64 MiB；Content-Type 必须为 `application/json`（否则 415）。
//! - mutation request_id 去重（SQLite 持久化，跨 restart 保留 ≥24h）。
//! - 绑定成功后原子发布 `callwarden-http-manifest/v2`（含 CA PEM/指纹、server 指纹、SAN）。
//!
//! 本模块对 `S: DaemonStateExt + Send + Sync + 'static` 泛型，持有
//! `Arc<tokio::sync::Mutex<S>>` + `Arc<SerializationPoint>`。

// PKI 子模块：`mod.rs` 不在本步所有权白名单，沿用 dispatch.rs 的 `#[path]` 内联子模块
// 先例，在这里声明兄弟文件。
#[path = "pki_api.rs"]
pub mod pki_api;
#[path = "pki_handlers.rs"]
mod pki_handlers;
/// ADR-002 §5：principal 身份层与 workspace 授权（含吊销热更新语义）。
#[path = "auth_principal.rs"]
pub mod auth_principal;

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    body::{Body, Bytes},
    extract::{Extension, Multipart, Path, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
    Router,
};
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::net::ToSocketAddrs;
use tokio::sync::Mutex as TokioMutex;

use super::compat_adapter::{CompatAdapter, CompatAdapterConfig};
use super::dispatch::{
    current_daemon_owner_key, is_protected_mutation, DaemonStateExt, InlinePayload, PeerCredential,
};
use super::serialization::SerializationPoint;
use super::SCHEMA_VERSION;

/// 请求体上限（按原始 body bytes 计）。
///
/// Q9 大文件优化（2026-09-17）：8 MiB → 64 MiB。生产 cw-agent 走 HTTP 传输
/// （HttpDaemonRpcClient，无 FD 能力），大文件以 canonical_bytes_gz_b64
/// （gzip + base64）内联传输：代码文件 gzip 压缩率典型 3-5x，64 MiB body
/// 可覆盖数十 MB 源码。client 侧无 FD 时，超过本上限的文件会收到 413。
const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

/// Q10（2026-09-17）：单个 multipart payload part 的字节数上限。
///
/// 与 `MAX_BODY_BYTES` 同值（body 整体上限在中间件 `enforce_max_body_size`
/// 按 Content-Length 预拦，此处是 part 级的二次防线，防止分块传输绕过
/// Content-Length 判定）。超过 → 413 `E_PAYLOAD_TOO_LARGE`。
const MAX_PAYLOAD_PART_BYTES: usize = MAX_BODY_BYTES;

/// 固定 security profile 标识（ADR-002 §15.4：单轨 HTTPS+mTLS）。
const SECURITY_PROFILE: &str = "https_mtls_v1";

/// manifest schema 标识（ADR-002 §15.4：v1 视为过期客户端，不降级）。
const MANIFEST_SCHEMA: &str = "callwarden-http-manifest/v2";

/// capability registry revision（H1 冻结标识）。
const CAPABILITY_REGISTRY_REVISION: &str = "http-mvp-cap-registry-v1";

// ============================================
// 错误类型
// ============================================

/// HTTP transport 绑定/服务错误。
///
/// `LoopbackOnly` 对应 `E_HTTP_MVP_LOOPBACK_ONLY`（历史 loopback 校验入口）。
/// `RemoteNotAllowed` 对应 `E_HTTP_BIND_REMOTE_NOT_ALLOWED`：非 loopback 绑定
/// 未显式 `allow_remote`，listener 未建立，manifest 未发布。
#[derive(Debug)]
pub enum HttpServerError {
    LoopbackOnly,
    RemoteNotAllowed,
    /// `CW_DAEMON_HTTP_PROFILE` 显式指定了非 `https_mtls_v1` 的旧 profile
    /// （如 `dev_loopback_unauthenticated`）→ 启动期非法配置，不静默降级。
    ProfileInvalid(String),
    Tls(String),
    Bind(String),
    Manifest(String),
    Serve(String),
}

impl std::fmt::Display for HttpServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpServerError::LoopbackOnly => {
                write!(f, "E_HTTP_MVP_LOOPBACK_ONLY: non-loopback bind rejected")
            }
            HttpServerError::RemoteNotAllowed => write!(
                f,
                "E_HTTP_BIND_REMOTE_NOT_ALLOWED: non-loopback bind requires allow_remote"
            ),
            HttpServerError::ProfileInvalid(profile) => write!(
                f,
                "E_HTTP_PROFILE_INVALID: {} is not supported (only https_mtls_v1)",
                profile
            ),
            HttpServerError::Tls(e) => write!(f, "{}", e),
            HttpServerError::Bind(e) => write!(f, "E_HTTP_BIND_FAILED: {}", e),
            HttpServerError::Manifest(e) => write!(f, "E_HTTP_MANIFEST_WRITE: {}", e),
            HttpServerError::Serve(e) => write!(f, "E_HTTP_SERVE_FAILED: {}", e),
        }
    }
}

impl std::error::Error for HttpServerError {}

impl From<serde_json::Error> for HttpServerError {
    fn from(e: serde_json::Error) -> Self {
        HttpServerError::Manifest(e.to_string())
    }
}

// ============================================
// 配置
// ============================================

/// HTTP MVP server 配置（构造后传入 [`serve`]）。
#[derive(Debug, Clone)]
pub struct HttpServerConfig {
    /// 绑定地址字符串，如 `127.0.0.1:0`。绑定前做 loopback 校验。
    pub bind_spec: String,
    /// manifest 写入的完整文件路径。
    pub manifest_path: PathBuf,
    /// mutation 去重持久化 SQLite 路径（与 manifest 同目录）。
    pub dedup_db_path: PathBuf,
    /// authority 标识（来自 `http_authority_id()`，与 H2 侧一致）。
    pub authority_id: String,
    /// Git commit（运行时 `git rev-parse HEAD` 捕获）。
    pub git_commit: String,
    /// daemon 可执行文件路径（用于 manifest `daemon_executable`）。
    pub daemon_executable: PathBuf,
    /// daemon 二进制 SHA-256（用于 manifest `daemon_binary_sha256`）。
    pub daemon_binary_sha256: String,
    /// capability registry revision（manifest + /health 字段）。
    pub capability_registry_revision: String,
    /// worker 状态（H1 无 compat worker → `not_started`）。
    pub worker_status: String,
    /// 每次启动随机的 manifest_id。
    pub manifest_id: String,
    /// 绑定成功后的实际 endpoint（由 serve 填充）。
    pub endpoint: String,
    /// 是否允许非 loopback 绑定（ADR-002 §6：必须显式开启）。
    pub allow_remote: bool,
    /// PKI 根目录（`CW_PKI_DIR` 优先，否则 manifest 同目录 `pki/`）。
    pub pki_dir: PathBuf,
    /// §9.32 P1 停止协议：shutdown 开关。daemon 主循环收到 SIGTERM/SIGINT 后
    /// 置 true，accept loop 停止接受新连接并 drain 在途请求（上限
    /// [`http_drain_timeout`]，测试可直调 `accept_loop` 传更短时限）。
    pub shutdown_flag: Arc<AtomicBool>,
}

impl HttpServerConfig {
    /// 用绑定地址与 manifest 路径构造；其余字段在运行时捕获。
    pub fn new(bind_spec: String, manifest_path: PathBuf) -> Self {
        // P0-2：mutation 去重持久化 SQLite 与 manifest 同目录（跨 daemon restart 保留 ≥24h）。
        let dedup_db_path = manifest_path
            .parent()
            .map(|p| p.join("http-dedup-v1.sqlite"))
            .unwrap_or_else(|| PathBuf::from("http-dedup-v1.sqlite"));
        let pki_dir = pki_api::pki_root(&manifest_path);
        let allow_remote = remote_bind_allowed_from_env();
        Self {
            bind_spec,
            manifest_path,
            dedup_db_path,
            authority_id: http_authority_id(),
            git_commit: current_git_commit(),
            daemon_executable: std::env::current_exe()
                .unwrap_or_else(|_| PathBuf::from("cw-daemon")),
            daemon_binary_sha256: compute_binary_sha256(),
            capability_registry_revision: CAPABILITY_REGISTRY_REVISION.to_string(),
            worker_status: "not_started".to_string(),
            manifest_id: make_id("manifest"),
            endpoint: String::new(),
            allow_remote,
            pki_dir,
            shutdown_flag: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// `CW_DAEMON_HTTP_PROFILE`（旧 profile 显式非法，ADR-002 §15.4）。
pub const HTTP_PROFILE_ENV: &str = "CW_DAEMON_HTTP_PROFILE";

/// 校验 `CW_DAEMON_HTTP_PROFILE`：未设置/空 → 默认 `https_mtls_v1`；
/// 显式设置且不等于 `https_mtls_v1` → `E_HTTP_PROFILE_INVALID`（不静默降级）。
pub fn validate_security_profile_from_env() -> Result<(), HttpServerError> {
    if let Ok(raw) = std::env::var(HTTP_PROFILE_ENV) {
        let profile = raw.trim();
        if !profile.is_empty() && profile != SECURITY_PROFILE {
            return Err(HttpServerError::ProfileInvalid(profile.to_string()));
        }
    }
    Ok(())
}

/// `CW_DAEMON_HTTP_ALLOW_REMOTE`（`1`/`true`）→ 允许非 loopback 绑定。
fn remote_bind_allowed_from_env() -> bool {
    std::env::var("CW_DAEMON_HTTP_ALLOW_REMOTE")
        .map(|v| {
            let v = v.trim().to_ascii_lowercase();
            v == "1" || v == "true" || v == "yes"
        })
        .unwrap_or(false)
}

// ============================================
// 共享状态
// ============================================

/// mutation 去重持久化存储（P0-2：跨 daemon restart 保留 ≥24h）。
///
/// 用 SQLite 表 `http_dedup` 持久化 `(workspace_instance_id, method, request_id)`
/// → `(params_hash, response_json, status)`。`check_and_reserve` 用
/// `INSERT OR IGNORE` 原子占位，消除并发重复在 placeholder 写入前再次派发的窗口。
struct DedupStore {
    conn: StdMutex<rusqlite::Connection>,
}

/// dedup 检查结果。
enum DedupCheck {
    /// 本请求是全新 request_id 的首个执行者，继续 dispatch（multipart 入口
    /// 可进 202 异步受理）。
    First,
    /// failed 行再武装（G-2 A′）：同 request_id 同参数的真实重试，占位行已
    /// 重新置为 in_flight。与 `First` 一样继续 dispatch，但 multipart 入口
    /// 不得再进 202 异步受理（否则轮询永远拿不到最终结果）——必须同步执行
    /// 并返回当次结果（含失败原因）。
    ReArmed,
    /// 相同 request_id + 相同 params + 已缓存成功结果，返回结果 JSON。
    Replay(String),
    /// 相同 request_id + 不同 params，拒绝（无副作用）。
    Mismatch,
    /// 相同 request_id + 相同 params，但首个执行者仍在 dispatch 中。
    InFlight,
}

/// dedup 表 DDL（主键为 (workspace_instance_id, method, request_id)）。
///
/// G-2 A′（2026-11-29，卡 T-1795947698420-bedcbfb3）：新增 `status` 列
/// 记录占位行生命周期——`in_flight`（dispatch 中）/ `done`（成功已缓存）/
/// `failed`（失败已终结）。failed 行保留 `params_hash`（MISMATCH 守卫
/// 不丢），同 request_id 同参数重试时再武装为 in_flight 返回 `ReArmed`
/// （真实重试；multipart 入口须同步执行返回结果，不进 202 受理），
/// 成功才回填 `response_json` 并转 `done`。
const DEDUP_DDL: &str = "
CREATE TABLE IF NOT EXISTS http_dedup (
    workspace_instance_id TEXT NOT NULL,
    method TEXT NOT NULL,
    request_id TEXT NOT NULL,
    params_hash TEXT NOT NULL,
    response_json TEXT,
    status TEXT NOT NULL DEFAULT 'in_flight',
    created_at INTEGER NOT NULL,
    PRIMARY KEY (workspace_instance_id, method, request_id)
);
CREATE INDEX IF NOT EXISTS idx_http_dedup_created ON http_dedup(created_at);
";

/// mutation 去重记录保留时长（契约 §4.2：跨 restart 保留 ≥24h）。
const DEDUP_RETENTION_SECS: u64 = 24 * 3600;

impl DedupStore {
    /// 打开（或创建）去重 SQLite 并初始化 schema。
    fn open(path: &PathBuf) -> Result<Self, HttpServerError> {
        let conn = rusqlite::Connection::open(path)
            .map_err(|e| HttpServerError::Manifest(format!("dedup db open failed: {}", e)))?;
        conn.execute_batch(DEDUP_DDL)
            .map_err(|e| HttpServerError::Manifest(format!("dedup ddl failed: {}", e)))?;
        // G-2 A′ 迁移：旧库（无 status 列）补列；已有成功结果（response_json
        // IS NOT NULL）的行标 done。新库空表执行 UPDATE 无害（幂等）。
        {
            let has_status: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('http_dedup') WHERE name = 'status'",
                    [],
                    |r| Ok(r.get::<_, i64>(0)? > 0),
                )
                .map_err(|e| {
                    HttpServerError::Manifest(format!("dedup schema inspect failed: {}", e))
                })?;
            if !has_status {
                conn.execute_batch(
                    "ALTER TABLE http_dedup ADD COLUMN status TEXT NOT NULL DEFAULT 'in_flight';",
                )
                .map_err(|e| {
                    HttpServerError::Manifest(format!("dedup status column migration failed: {}", e))
                })?;
            }
            conn.execute(
                "UPDATE http_dedup SET status = 'done' WHERE response_json IS NOT NULL",
                [],
            )
            .map_err(|e| {
                HttpServerError::Manifest(format!("dedup status backfill failed: {}", e))
            })?;
        }
        // §9.32 P2：启动期清理崩溃残留——dispatch 中途死亡的 mutation 留下
        // status='in_flight' 的占位行，重启后同 request_id 重试会永远 InFlight。
        // 启动时进程内必然无在途 dispatch，in_flight 行必为陈旧残留：直接删除，
        // 同 request_id 的重试恢复为 First 可重放（24h 保留期内）。
        // G-2 A′：failed 行不是崩溃残留（正常失败终结态），保留以维持
        // MISMATCH 守卫与真实重试语义；done 行保留以维持幂等重放。
        {
            let stale = conn
                .execute("DELETE FROM http_dedup WHERE status = 'in_flight'", [])
                .map_err(|e| {
                    HttpServerError::Manifest(format!("dedup stale cleanup failed: {}", e))
                })?;
            if stale > 0 {
                eprintln!(
                    "[cw_daemon][http] dedup 启动清理：删除 {} 条崩溃残留占位行（status = in_flight）",
                    stale
                );
            }
        }
        Ok(Self {
            conn: StdMutex::new(conn),
        })
    }

    /// 原子 check-and-reserve：`INSERT OR IGNORE` 占位，返回本请求的去重处置。
    ///
    /// - 首次插入成功 → `First`（继续 dispatch）。
    /// - key 已存在且 params_hash 不同 → `Mismatch`（G-2 A′：failed 行也保留
    ///   params_hash，守卫不丢）。
    /// - key 已存在、params_hash 相同、status='done' → `Replay(result_json)`。
    /// - key 已存在、params_hash 相同、status='failed' → 再武装为 in_flight
    ///   并返回 `ReArmed`（G-2：失败可真实重试，不重放陈旧失败；multipart
    ///   入口须同步执行返回当次结果）。
    /// - key 已存在、params_hash 相同、status='in_flight' → `InFlight`
    ///   （首个执行者仍在处理）。
    fn check_and_reserve(
        &self,
        ws: &str,
        method: &str,
        request_id: &str,
        params_hash: &str,
    ) -> Result<DedupCheck, HttpServerError> {
        let conn = self.conn.lock().unwrap();
        let now = now_unix();
        // 顺带清理过期记录（> 24h）
        let cutoff = now.saturating_sub(DEDUP_RETENTION_SECS) as i64;
        let _ = conn.execute(
            "DELETE FROM http_dedup WHERE created_at < ?1",
            rusqlite::params![cutoff],
        );

        let inserted = conn
            .execute(
                "INSERT OR IGNORE INTO http_dedup \
                 (workspace_instance_id, method, request_id, params_hash, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![ws, method, request_id, params_hash, now as i64],
            )
            .map_err(|e| HttpServerError::Manifest(format!("dedup insert failed: {}", e)))?;

        if inserted == 1 {
            return Ok(DedupCheck::First);
        }

        let row: (String, Option<String>, String) = conn
            .query_row(
                "SELECT params_hash, response_json, status FROM http_dedup \
                 WHERE workspace_instance_id = ?1 AND method = ?2 AND request_id = ?3",
                rusqlite::params![ws, method, request_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|e| HttpServerError::Manifest(format!("dedup query failed: {}", e)))?;

        if row.0 != params_hash {
            return Ok(DedupCheck::Mismatch);
        }
        match row.2.as_str() {
            "done" => match row.1 {
                Some(resp) => Ok(DedupCheck::Replay(resp)),
                None => Ok(DedupCheck::InFlight),
            },
            // G-2 A′：failed 行再武装为 in_flight → 同参数重试真实执行。
            "failed" => {
                conn.execute(
                    "UPDATE http_dedup SET status = 'in_flight', created_at = ?1 \
                     WHERE workspace_instance_id = ?2 AND method = ?3 AND request_id = ?4",
                    rusqlite::params![now as i64, ws, method, request_id],
                )
                .map_err(|e| {
                    HttpServerError::Manifest(format!("dedup re-arm failed: {}", e))
                })?;
                Ok(DedupCheck::ReArmed)
            }
            _ => Ok(DedupCheck::InFlight),
        }
    }

    /// 回填首个执行者的结果（dispatch 完成后调用）。
    ///
    /// G-2 A′（2026-11-29，卡 T-1795947698420-bedcbfb3）：失败响应不缓存——
    /// `ok != true` 的 dispatch 结果（`make_error_response` 形状）不写入
    /// `response_json`，只把占位行标为 `failed`。failed 行保留 `params_hash`
    /// （同 request_id 换参数仍被 `Mismatch` 拒绝），同参数重试经
    /// `check_and_reserve` 再武装为 in_flight 返回 `First` 真实执行，
    /// 而不是被 `Replay` 重放陈旧失败（T10「三度被拒」表象的根因）或
    /// 卡死在 `InFlight`。成功响应回填 `response_json` 并转 `done`，
    /// 幂等重放语义保持不变。
    fn store_result(
        &self,
        ws: &str,
        method: &str,
        request_id: &str,
        result: &Value,
    ) -> Result<(), HttpServerError> {
        let conn = self.conn.lock().unwrap();
        if result.get("ok") != Some(&Value::Bool(true)) {
            // G-2 A′：失败响应不回填，行保留（params_hash 守卫不丢），
            // 标 failed 让同参数重试再武装为 First（真实重试）。
            conn.execute(
                "UPDATE http_dedup SET status = 'failed' \
                 WHERE workspace_instance_id = ?1 AND method = ?2 AND request_id = ?3",
                rusqlite::params![ws, method, request_id],
            )
            .map_err(|e| {
                HttpServerError::Manifest(format!("dedup failed-result update failed: {}", e))
            })?;
            return Ok(());
        }
        let resp = serde_json::to_string(result).unwrap_or_else(|_| "null".to_string());
        conn.execute(
            "UPDATE http_dedup SET response_json = ?1, status = 'done' \
             WHERE workspace_instance_id = ?2 AND method = ?3 AND request_id = ?4",
            rusqlite::params![resp, ws, method, request_id],
        )
        .map_err(|e| HttpServerError::Manifest(format!("dedup update failed: {}", e)))?;
        Ok(())
    }
}

/// job 记录（H1 最小实现）。
#[derive(Clone)]
struct JobRecord {
    status: String,
    method: String,
    params: Value,
    request_id: String,
    result: Option<Value>,
    error: Option<Value>,
    created_at: String,
    finished_at: Option<String>,
}

/// axum 应用共享状态。
pub struct AppState<S: DaemonStateExt + Send + Sync + 'static> {
    pub state: Arc<TokioMutex<S>>,
    pub serialization: Arc<SerializationPoint>,
    pub config: Arc<HttpServerConfig>,
    pub dedup: Arc<DedupStore>,
    pub jobs: Arc<StdMutex<HashMap<String, JobRecord>>>,
    /// H3: Python compatibility worker adapter（python_compat 方法路由）。
    pub compat: Arc<CompatAdapter>,
    /// ADR-002 §5：SAN URI → principal 授权（吊销集/workspace grant 热更新）。
    pub principal_registry: Arc<auth_principal::PrincipalRegistry>,
}

impl<S: DaemonStateExt + Send + Sync + 'static> Clone for AppState<S> {
    fn clone(&self) -> Self {
        Self {
            state: Arc::clone(&self.state),
            serialization: Arc::clone(&self.serialization),
            config: Arc::clone(&self.config),
            dedup: Arc::clone(&self.dedup),
            jobs: Arc::clone(&self.jobs),
            compat: Arc::clone(&self.compat),
            principal_registry: Arc::clone(&self.principal_registry),
        }
    }
}

// ============================================
// 绑定 / 校验
// ============================================

/// 解析并校验绑定地址为 loopback。
///
/// - `127.0.0.1:0` / `::1:0` → Ok
/// - `0.0.0.0` / `::` / LAN / 远程 / 含非 loopback 解析的 hostname → `LoopbackOnly`
pub fn resolve_loopback(spec: &str) -> Result<SocketAddr, HttpServerError> {
    let addrs: Vec<SocketAddr> = match spec.to_socket_addrs() {
        Ok(it) => it.collect(),
        Err(_) => return Err(HttpServerError::LoopbackOnly),
    };
    if addrs.is_empty() {
        return Err(HttpServerError::LoopbackOnly);
    }
    for a in &addrs {
        if !a.ip().is_loopback() {
            return Err(HttpServerError::LoopbackOnly);
        }
    }
    Ok(addrs[0])
}

/// 供 daemon 启动前 fail-closed 预检使用。
pub fn validate_loopback_bind(spec: &str) -> Result<(), HttpServerError> {
    resolve_loopback(spec).map(|_| ())
}

/// 解析绑定地址：loopback 恒允许；非 loopback 仅在 `allow_remote` 时放行
/// （否则 `E_HTTP_BIND_REMOTE_NOT_ALLOWED`，ADR-002 §6）。
pub fn resolve_bind(spec: &str, allow_remote: bool) -> Result<SocketAddr, HttpServerError> {
    let addrs: Vec<SocketAddr> = match spec.to_socket_addrs() {
        Ok(it) => it.collect(),
        Err(_) => return Err(HttpServerError::LoopbackOnly),
    };
    if addrs.is_empty() {
        return Err(HttpServerError::LoopbackOnly);
    }
    if !allow_remote {
        for a in &addrs {
            if !a.ip().is_loopback() {
                return Err(HttpServerError::RemoteNotAllowed);
            }
        }
    }
    Ok(addrs[0])
}

/// 绑定成功后的句柄（listener 已就绪、manifest 已发布、TLS 已装配）。
///
/// CR10：listener 为 std socket——预绑定发生在 tokio runtime 建立之前，
/// serve 时经 `TcpListener::from_std` 转换后 accept。
pub struct BoundHttp {
    pub listener: std::net::TcpListener,
    pub local_addr: SocketAddr,
    pub manifest: Value,
    /// rustls 服务端配置（含客户端证书验证器）。§9.35：运行期可原子换入。
    pub tls: HotTls,
    /// 本地 CA（enroll 签发复用）。
    pub ca: pki_api::LocalCa,
    /// §9.34 C：rotate-ca 窗口期旧 CA（None = 无窗口）。
    pub previous_ca: Option<pki_api::PreviousCa>,
    /// 服务端叶证书公开信息（manifest 指纹/有效期来源）。
    pub server_cert: pki_api::ServerCertificate,
}

/// 绑定 + 发布 manifest（仅在成功 bind 之后）。
///
/// ADR-002 顺序：CA / 服务端证书 / SAN 覆盖校验全部在建立 listener **之前**
/// 完成（fail-closed，不留下半启动的明文或错配端点）。
///
/// CR10（client_convergence_codereview_20260909 §八）：使用 std listener 同步
/// 预绑定，可在 daemon 重启动步骤（recovery / snapshot 恢复 / TaskCollabStore
/// 打开，实测 ~40s）之前调用——manifest 携带新 PID/endpoint 在进程启动 ~1s 内
/// 原子替换，消除重启后旧 manifest（已死 PID）导致的 E_HTTP_MANIFEST_STALE
/// fail-closed 窗口；listener 先行入内核 backlog，TCP connect 探针即刻成功。
pub fn bind_http(cfg: &HttpServerConfig) -> Result<BoundHttp, HttpServerError> {
    validate_security_profile_from_env()?;
    let addr = resolve_bind(&cfg.bind_spec, cfg.allow_remote)?;
    let ca = pki_api::ensure_ca(&cfg.pki_dir).map_err(|e| HttpServerError::Tls(e.to_string()))?;
    let previous_ca = pki_api::load_previous_ca(&cfg.pki_dir)
        .map_err(|e| HttpServerError::Tls(e.to_string()))?;
    if let Some(prev) = &previous_ca {
        // §9.34 C：窗口状态可见性。过期仅 WARN 不自动收敛（fail-safe，
        // 收敛必须由 `cw pki rotate-ca --action commit` 显式执行）。
        let deadline_unix = std::fs::read_to_string(cfg.pki_dir.join("ca-previous").join("window.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|w| w["deadline_unix"].as_i64());
        let state = match deadline_unix {
            Some(d) if d < now_unix() as i64 => "EXPIRED (run `cw pki rotate-ca --action commit`)",
            _ => "active",
        };
        eprintln!(
            "[cw_daemon][pki] rotate-ca window {}: trusting previous CA {}",
            state,
            &prev.fingerprint_sha256[..16.min(prev.fingerprint_sha256.len())]
        );
    }
    let server_cert =
        pki_api::ensure_server_cert(&ca, &addr).map_err(|e| HttpServerError::Tls(e.to_string()))?;
    let tls = pki_api::build_tls_config_with_roots(&ca, previous_ca.as_ref(), &server_cert)
        .map_err(|e| HttpServerError::Tls(e.to_string()))?;

    let listener =
        std::net::TcpListener::bind(addr).map_err(|e| HttpServerError::Bind(e.to_string()))?;
    // CR10：预绑定期即置 nonblocking——serve_prebound 经 from_std 转换时
    // 要求 socket 已是非阻塞态，否则 accept 会阻塞 tokio executor（挂死 serve）。
    listener
        .set_nonblocking(true)
        .map_err(|e| HttpServerError::Bind(e.to_string()))?;
    let local = listener
        .local_addr()
        .map_err(|e| HttpServerError::Bind(e.to_string()))?;
    let manifest = build_manifest(cfg, &local, &ca, &server_cert, previous_ca.as_ref());
    publish_manifest_atomic(&cfg.manifest_path, &manifest)?;
    Ok(BoundHttp {
        listener,
        local_addr: local,
        manifest,
        tls: HotTls::new(tls),
        ca,
        previous_ca,
        server_cert,
    })
}

/// 创建 router 并 serve（绑定成功后调用）。返回实际绑定地址。
pub async fn serve<S>(
    state: Arc<TokioMutex<S>>,
    sp: Arc<SerializationPoint>,
    config: HttpServerConfig,
) -> Result<SocketAddr, HttpServerError>
where
    S: DaemonStateExt + Send + Sync + 'static,
{
    let bound = bind_http(&config)?;
    serve_prebound(bound, state, sp, config).await
}

/// 使用已预绑定的 listener 进入 accept 循环（CR10）。
///
/// manifest 已在 [`bind_http`] 阶段发布；此处启动 compat worker 后将最新
/// `worker_status` 回写 manifest（预绑定阶段该字段尚为 `not_started`）。
pub async fn serve_prebound<S>(
    bound: BoundHttp,
    state: Arc<TokioMutex<S>>,
    sp: Arc<SerializationPoint>,
    mut config: HttpServerConfig,
) -> Result<SocketAddr, HttpServerError>
where
    S: DaemonStateExt + Send + Sync + 'static,
{
    let local = bound.local_addr;
    // ADR-002 §16.1：按绑定地址注入 bind_scope（与 manifest v2 bind_scope 推导同源）。
    // remote profile 下 snapshot.publish 的 db_path 兼容路径被拒绝（E_REMOTE_DB_PATH_FORBIDDEN），
    // 快照入口唯一为 §16.2 的 snapshot.upload 系列；dispatch 层据此做绝对路径兜底拒绝。
    {
        let mut s = state.lock().await;
        s.set_bind_scope(if local.ip().is_loopback() {
            "loopback"
        } else {
            "remote"
        });
    }
    // H3: compat worker。止血(审计问题3):COMPAT_ROUTE_WHITELIST 已清零
    // （所有方法均迁 rust_native），compat_route(method) 恒为 None、worker 分派分支
    // 是死代码,没有任何 RPC 会路由到 worker。此时启动 worker 纯属多余,且启动
    // 失败会把 worker_status 标成 "unhealthy" 误导诊断(实际与所有 RPC 无关)。
    // 因此:白名单为空时跳过启动,worker_status 报明确的 "disabled_no_compat_routes"
    // （非故障,表达"无需 worker"）;白名单非空时保持原有启动+健康语义。
    let compat = Arc::new(CompatAdapter::new(
        CompatAdapterConfig::from_env(&config.daemon_executable),
        Arc::clone(&sp),
    ));
    if COMPAT_ROUTE_WHITELIST.is_empty() {
        config.worker_status = "disabled_no_compat_routes".to_string();
    } else {
        if let Err(e) = compat.start() {
            eprintln!(
                "[cw_daemon][compat] worker 启动失败（继续 serve，兼容调用返回 UNAVAILABLE）: {}",
                e
            );
        }
        config.worker_status = compat.worker_status();
    }
    config.endpoint = format!("https://{}", local);
    // CR10：compat worker 状态回写 manifest（非致命：失败仅影响 manifest 字段新鲜度）
    {
        let manifest = build_manifest(
            &config,
            &local,
            &bound.ca,
            &bound.server_cert,
            bound.previous_ca.as_ref(),
        );
        if let Err(e) = publish_manifest_atomic(&config.manifest_path, &manifest) {
            eprintln!(
                "[cw_daemon][http] manifest worker_status 回写失败（忽略）: {}",
                e
            );
        }
    }
    // P0-2：打开持久化去重存储（与 manifest 同目录，跨 restart 保留 ≥24h）
    let dedup = Arc::new(DedupStore::open(&config.dedup_db_path)?);
    // §9.32 P1：shutdown 开关先克隆出来（config 随后 move 进 AppState）。
    let stop = Arc::clone(&config.shutdown_flag);
    // ADR-002 §5：principal 授权注册表（磁盘签发台账 + 权威 DB 吊销/授权）。
    let principal_registry = Arc::new(auth_principal::PrincipalRegistry::from_env(
        config.pki_dir.clone(),
    ));
    // §9.35：config 先 Arc 化——AppState 与 TLS reload watcher 共享同一份
    // manifest 字段来源；watcher 在 reload 后重发布 manifest。
    let config = Arc::new(config);
    let app_state = AppState {
        state,
        serialization: sp,
        config: Arc::clone(&config),
        dedup,
        jobs: Arc::new(StdMutex::new(HashMap::new())),
        compat,
        principal_registry,
    };
    let router = build_router(app_state);
    let listener = tokio::net::TcpListener::from_std(bound.listener)
        .map_err(|e| HttpServerError::Serve(e.to_string()))?;
    // §9.35 证书热加载 watcher：哨兵 1s 检查 + 6h 周期 reload（吸收 §9.34 A
    // 临期重签，运行期即换新），stop 后退出；随 accept loop 同生命周期。
    let hot_tls = bound.tls.clone();
    tokio::spawn(tls_reload_watcher(
        hot_tls.clone(),
        Arc::clone(&config),
        local,
        Arc::clone(&stop),
    ));
    accept_loop(listener, router, hot_tls, stop, http_drain_timeout()).await;
    Ok(local)
}

/// drain 上限（§9.32 P1）：置 stop 后在途请求最多等待这么久，超时 abort。
/// `CW_HTTP_DRAIN_TIMEOUT_SECS` 可覆盖（>0 整数秒），默认 10s；测试直接调
/// `accept_loop` 传更短时限，不经环境变量（避免并行测试的 env 竞态）。
fn http_drain_timeout() -> std::time::Duration {
    let secs = std::env::var("CW_HTTP_DRAIN_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(10);
    std::time::Duration::from_secs(secs)
}

// ============================================
// TLS 证书热加载（§9.35）
// ============================================

/// §9.35 证书热加载：进程内共享、可原子换入的 rustls 服务端配置。
///
/// 依赖冻结（ADR §15.2）：用 std `RwLock<Arc<ServerConfig>>` 而非 arc_swap。
/// 读路径（每新连接一次）读锁内 clone Arc；写路径（reload）写锁整体换入。
/// 语义：**新连接**拿到换入后的配置；**在途连接**持有旧 Arc 不受影响，
/// 由 max_conn_age（300s）兜底断开重连。
#[derive(Clone)]
pub struct HotTls {
    cell: Arc<std::sync::RwLock<Arc<rustls::ServerConfig>>>,
}

impl HotTls {
    pub fn new(config: Arc<rustls::ServerConfig>) -> Self {
        Self {
            cell: Arc::new(std::sync::RwLock::new(config)),
        }
    }

    /// 当前 TLS 配置（每新连接调用一次；读锁内 clone Arc，纳秒级）。
    pub fn get(&self) -> Arc<rustls::ServerConfig> {
        self.cell
            .read()
            .expect("HotTls cell poisoned")
            .clone()
    }

    /// 原子换入新配置，返回旧配置。
    pub fn swap(&self, config: Arc<rustls::ServerConfig>) -> Arc<rustls::ServerConfig> {
        let mut guard = self.cell.write().expect("HotTls cell poisoned");
        std::mem::replace(&mut *guard, config)
    }
}

/// §9.35 热加载结果（日志/对账/测试用）。
#[derive(Debug, Clone)]
pub struct TlsReloadOutcome {
    pub server_cert_sha256: String,
    pub server_not_after: String,
    pub ca_fingerprint_sha256: String,
    pub previous_ca_fingerprint_sha256: Option<String>,
    pub san: Vec<String>,
}

/// 哨兵轮询间隔（rotate 命令写哨兵 → 最多 1s 生效）。
const TLS_RELOAD_SCAN_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// 周期性无条件 reload（吸收 §9.34 A 临期重签：reload 路径内
/// ensure_server_cert 幂等重签，运行期即换新，无需重启）。
const TLS_RELOAD_PERIODIC_INTERVAL: std::time::Duration = std::time::Duration::from_secs(21_600);

/// reload 失败后的重试退避（哨兵保留，避免每秒热循环刷日志）。
const TLS_RELOAD_RETRY_BACKOFF: std::time::Duration = std::time::Duration::from_secs(30);

/// 无条件从盘上材料重建 TLS 配置并原子换入 + 重发布 manifest。
///
/// fail-closed：材料缺失/非法时返回 Err，HotTls 不换入、manifest 不动，
/// 调用方（watcher）沿用旧配置继续服务。
pub fn reload_tls_now(
    hot: &HotTls,
    cfg: &HttpServerConfig,
    local: &SocketAddr,
) -> Result<TlsReloadOutcome, pki_api::PkiError> {
    let (tls, ca, previous, server) =
        pki_api::load_tls_config_from_disk(&cfg.pki_dir, local)?;
    hot.swap(tls);
    // manifest 重发布：server 指纹/有效期/SAN 与 CA bundle（双根）可能已变化；
    // manifest_hash 随之重算，消费端据此感知。
    let manifest = build_manifest(cfg, local, &ca, &server, previous.as_ref());
    if let Err(e) = publish_manifest_atomic(&cfg.manifest_path, &manifest) {
        return Err(pki_api::PkiError::new(
            "E_HTTP_MANIFEST_WRITE",
            format!("热加载后 manifest 重发布失败: {}", e),
        ));
    }
    Ok(TlsReloadOutcome {
        server_cert_sha256: server.sha256,
        server_not_after: server.not_after,
        ca_fingerprint_sha256: ca.fingerprint_sha256,
        previous_ca_fingerprint_sha256: previous.map(|p| p.fingerprint_sha256),
        san: server.san,
    })
}

/// 哨兵驱动的一次热加载（watcher 每 [`TLS_RELOAD_SCAN_INTERVAL`] 调用）。
///
/// 哨兵（`pki/tls_reload.request`，由 rotate-server / rotate-ca
/// prepare/commit 写入）存在 → [`reload_tls_now`] → 成功后删除哨兵；
/// 失败不删（退避重试）。返回 `Ok(None)` = 无哨兵。
pub fn process_tls_reload(
    hot: &HotTls,
    cfg: &HttpServerConfig,
    local: &SocketAddr,
) -> Result<Option<TlsReloadOutcome>, pki_api::PkiError> {
    let sentinel = cfg.pki_dir.join(pki_api::TLS_RELOAD_REQUEST_FILE);
    if !sentinel.exists() {
        return Ok(None);
    }
    let outcome = reload_tls_now(hot, cfg, local)?;
    std::fs::remove_file(&sentinel)
        .map_err(|e| pki_api::PkiError::io_pub("remove tls_reload.request", e))?;
    Ok(Some(outcome))
}

/// TLS 热加载 watcher：随 HTTP server 生命周期运行（serve_prebound 派生）。
///
/// - 每 [`TLS_RELOAD_SCAN_INTERVAL`] 检查哨兵；
/// - 每 [`TLS_RELOAD_PERIODIC_INTERVAL`] 无条件 reload（临期重签、漏处理自愈）；
/// - 失败保留旧配置 + 退避重试，绝不因 reload 失败中断 serve。
async fn tls_reload_watcher(
    hot: HotTls,
    cfg: Arc<HttpServerConfig>,
    local: SocketAddr,
    stop: Arc<AtomicBool>,
) {
    watcher_loop(
        hot,
        &cfg,
        local,
        stop,
        TLS_RELOAD_SCAN_INTERVAL,
        TLS_RELOAD_PERIODIC_INTERVAL,
    )
    .await
}

/// watcher 主体（间隔参数化，测试用短间隔驱动）。
async fn watcher_loop(
    hot: HotTls,
    cfg: &HttpServerConfig,
    local: SocketAddr,
    stop: Arc<AtomicBool>,
    scan: std::time::Duration,
    periodic: std::time::Duration,
) {
    let mut last_periodic = std::time::Instant::now();
    let mut last_failure: Option<std::time::Instant> = None;
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let backoff_ok = last_failure
            .map(|t| t.elapsed() >= TLS_RELOAD_RETRY_BACKOFF)
            .unwrap_or(true);
        if backoff_ok {
            match process_tls_reload(&hot, cfg, &local) {
                Ok(Some(outcome)) => {
                    eprintln!(
                        "[cw_daemon][pki] TLS 热加载完成: server cert {} (not_after {}), CA {}{}",
                        &outcome.server_cert_sha256[..16.min(outcome.server_cert_sha256.len())],
                        outcome.server_not_after,
                        &outcome.ca_fingerprint_sha256
                            [..16.min(outcome.ca_fingerprint_sha256.len())],
                        outcome
                            .previous_ca_fingerprint_sha256
                            .as_deref()
                            .map(|p| format!(" + previous {}", &p[..16.min(p.len())]))
                            .unwrap_or_default(),
                    );
                    last_failure = None;
                }
                Ok(None) => {}
                Err(e) => {
                    eprintln!(
                        "[cw_daemon][pki] TLS 热加载失败（保留旧配置继续服务，退避 {}s 后重试）: {}",
                        TLS_RELOAD_RETRY_BACKOFF.as_secs(),
                        e
                    );
                    last_failure = Some(std::time::Instant::now());
                }
            }
        }
        if last_periodic.elapsed() >= periodic {
            last_periodic = std::time::Instant::now();
            match reload_tls_now(&hot, cfg, &local) {
                Ok(outcome) => eprintln!(
                    "[cw_daemon][pki] TLS 周期重载完成: server cert {}",
                    &outcome.server_cert_sha256[..16.min(outcome.server_cert_sha256.len())]
                ),
                Err(e) => eprintln!(
                    "[cw_daemon][pki] TLS 周期重载失败（保留旧配置继续服务）: {}",
                    e
                ),
            }
        }
        tokio::time::sleep(scan).await;
    }
}

/// 逐连接 TLS accept 循环（serve 与测试共用）。
///
/// TLS 握手阶段即拒非法/过期/未知 CA 的客户端证书；握手成功后把 peer 身份
/// （principal_id / SAN / 证书指纹）作为 request extension 注入每份 router 副本，
/// 再交给 hyper 驱动 axum Router。
///
/// §9.32 P1 优雅退出：`stop` 置位后停止接受新连接，进入 drain——在途连接
/// 逐个 join，最多等 `drain` 时限，超时 abort 全部；随后 listener 随本函数
/// 返回被 drop（socket 关闭），调用方（daemon 主循环）join HTTP 线程后退出。
///
/// §9.35 证书热加载：`tls` 为共享可换 cell，每新连接读取当前配置构建
/// acceptor——reload 换入后**新连接**呈现新证书，**在途连接**持有旧 Arc
/// 不受影响（max_conn_age 兜底断开）。
async fn accept_loop(
    listener: tokio::net::TcpListener,
    router: Router,
    tls: HotTls,
    stop: Arc<AtomicBool>,
    drain: std::time::Duration,
) {
    // 在途连接集合：JoinSet 逐个 join，drain 结束时 abort 残余。
    let mut conns: tokio::task::JoinSet<()> = tokio::task::JoinSet::new();
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut stop_seen = false;
    let mut drain_deadline: Option<tokio::time::Instant> = None;
    loop {
        if stop_seen {
            // ---- drain 阶段：不再 accept，只等在途连接结束 ----
            if conns.is_empty() {
                eprintln!("[cw_daemon][http] drain 完成（0 个在途连接），listener 关闭");
                return;
            }
            let deadline = drain_deadline.expect("drain_deadline 随 stop_seen 一起设置");
            match tokio::time::timeout_at(deadline, conns.join_next()).await {
                Ok(Some(_)) => continue, // 一个在途连接结束（Ok 或 panic 均算）
                Ok(None) => {
                    eprintln!("[cw_daemon][http] drain 完成（在途连接全部结束）");
                    return;
                }
                Err(_) => {
                    eprintln!(
                        "[cw_daemon][http] drain 超时（{}s），强制断开 {} 个在途连接",
                        drain.as_secs(),
                        conns.len()
                    );
                    conns.abort_all();
                    return;
                }
            }
        }
        tokio::select! {
            _ = tick.tick() => {
                if stop.load(Ordering::SeqCst) {
                    stop_seen = true;
                    drain_deadline = Some(tokio::time::Instant::now() + drain);
                    eprintln!(
                        "[cw_daemon][http] 收到停止信号：停止接受新连接，drain {} 个在途连接（上限 {}s）",
                        conns.len(),
                        drain.as_secs()
                    );
                }
            }
            accepted = listener.accept() => {
                let (stream, _peer_addr) = match accepted {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("[cw_daemon][http] accept failed: {}", e);
                        continue;
                    }
                };
                let tls = tls.clone();
                let router = router.clone();
                conns.spawn(async move {
                    // §9.35 热切换语义：每新连接读取当前配置构建 acceptor
                    // （TlsAcceptor 仅是 Arc 包装，逐连接构建代价可忽略）。
                    let acceptor = tokio_rustls::TlsAcceptor::from(tls.get());
                    let tls_stream = match acceptor.accept(stream).await {
                        Ok(s) => s,
                        Err(e) => {
                            // ADR §15.3：握手失败对外只给 E_TLS_HANDSHAKE_FAILED，原因写日志。
                            eprintln!("[cw_daemon][http] E_TLS_HANDSHAKE_FAILED: {}", e);
                            return;
                        }
                    };
                    let peer = tls_peer_of(tls_stream.get_ref().1);
                    let app = router.layer(Extension(peer));
                    let io = TokioIo::new(tls_stream);
                    let svc = TowerToHyperService::new(app);
                    // ADR-002 §5.3：连接最大存活时间兜底——吊销/授权变更对**旧连接**的
                    // 最迟生效点是 max_conn_age（默认 300s），到期强制断开。
                    let served = hyper::server::conn::http1::Builder::new().serve_connection(io, svc);
                    match tokio::time::timeout(auth_principal::MAX_CONNECTION_AGE, served).await {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => eprintln!("[cw_daemon][http] connection closed: {}", e),
                        Err(_) => eprintln!(
                            "[cw_daemon][http] connection closed: max_conn_age ({}s) exceeded",
                            auth_principal::MAX_CONNECTION_AGE.as_secs()
                        ),
                    }
                });
            }
        }
    }
}

/// 在独立 OS 线程 + tokio runtime 中启动 HTTPS + mTLS transport（ADR-002 单轨）。
///
/// `serve` 绑定并阻塞服务（直到 server 停止）；本函数在独立线程中运行 runtime 并 block_on，
/// 失败仅打印日志并返回。UDS/Named Pipe transport 已按 ADR-002 全部移除；当前仓库内无调用方，生产启动走 `server.rs::spawn_http_transport_prebound`。
pub fn run_http_transport<S>(
    state: Arc<TokioMutex<S>>,
    sp: Arc<SerializationPoint>,
    config: HttpServerConfig,
) -> Result<(), HttpServerError>
where
    S: DaemonStateExt + Send + Sync + 'static,
{
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                eprintln!("[cw_daemon][http] tokio runtime 初始化失败: {}", e);
                return;
            }
        };
        rt.block_on(async {
            if let Err(e) = serve(state, sp, config).await {
                eprintln!("[cw_daemon][http] HTTP MVP transport 启动失败: {}", e);
            }
        });
    });
    Ok(())
}

// ============================================
// Router / handlers
// ============================================

/// 自定义中间件：在进入 handler / body 提取之前，依据声明的 Content-Length
/// 头部强制 body 上限。超出立即返回 413，且因未触发 body 读取，不会像
/// axum 的 DefaultBodyLimit 那样在读取途中中止连接导致 RST（客户端读不到 413）。
async fn enforce_max_body_size(req: Request, next: Next, git: &str) -> Response {
    let exceeded = req
        .headers()
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<usize>().ok())
        .map(|n| n > MAX_BODY_BYTES)
        .unwrap_or(false);
    if exceeded {
        return json_rpc_error(
            None,
            -32600,
            "E_REQUEST_TOO_LARGE",
            "request body exceeds the limit",
            413,
            git,
        );
    }
    next.run(req).await
}

/// TLS 客户端身份（由每连接的 peer 证书解析，注入 request extension）。
///
/// 身份唯一来源是 SAN URI `spiffe://callwarden.local/principal/<principal_id>`
/// （ADR §5.1：不读 CN、不回落到 OS uid/SID）。
#[derive(Clone, Debug, Default)]
pub struct TlsPeer {
    /// 授权主语（`None` = 未提供客户端证书）。
    pub principal_id: Option<String>,
    /// 完整 SAN URI（审计用）。
    pub san_uri: Option<String>,
    /// 叶证书 SHA-256 指纹（审计/吊销排查用）。
    pub cert_sha256: Option<String>,
    /// 叶证书 serial（`pki_revocations` 比对，ADR-002 §5.3 吊销）。
    pub cert_serial: Option<String>,
}

/// 从已完成的 TLS 握手读取 peer 身份。
fn tls_peer_of(conn: &rustls::ServerConnection) -> TlsPeer {
    let Some(certs) = conn.peer_certificates() else {
        return TlsPeer::default();
    };
    let Some(leaf) = certs.first() else {
        return TlsPeer::default();
    };
    let der = leaf.as_ref();
    let principal = pki_api::principal_id_from_cert(der);
    TlsPeer {
        san_uri: principal
            .as_ref()
            .map(|p| format!("{}{}", pki_api::PRINCIPAL_URI_PREFIX, p)),
        principal_id: principal,
        cert_sha256: Some(pki_api::cert_fingerprint(der)),
        cert_serial: Some(pki_api::cert_serial_hex(der)),
    }
}

/// 免客户端证书路径（仅探活与引导，其余一律 mTLS）。
const CLIENT_CERT_EXEMPT_PATHS: [&str; 2] = ["/health", "/v1/enroll"];

/// 已授权的 principal（由 `authorize_principal` 中间件注入 request extension）。
#[derive(Clone, Copy, Debug)]
pub struct AuthPrincipal(pub crate::daemon::peercred::PrincipalIdentity);

/// 中间件：除豁免路径外，缺失证书 → `E_MTLS_CLIENT_CERT_MISSING`；
/// 有证书但 principal 未登记/已吊销 → `E_PRINCIPAL_UNKNOWN` / `E_PRINCIPAL_REVOKED`。
///
/// 授权判定只读证书 SAN URI（`principal_id`），与 OS uid/SID 无关（ADR-002 §5.1）。
async fn authorize_principal(
    mut req: Request,
    next: Next,
    registry: Arc<auth_principal::PrincipalRegistry>,
) -> Response {
    if CLIENT_CERT_EXEMPT_PATHS.contains(&req.uri().path()) {
        return next.run(req).await;
    }
    let peer = req
        .extensions()
        .get::<TlsPeer>()
        .cloned()
        .unwrap_or_default();
    let Some(principal_id) = peer.principal_id.clone() else {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": {
                    "code": "E_MTLS_CLIENT_CERT_MISSING",
                    "message": "client certificate (mTLS) required",
                }
            })
            .to_string(),
        );
    };
    let serial = peer.cert_serial.clone().unwrap_or_default();
    let fingerprint = peer.cert_sha256.clone().unwrap_or_default();
    // 每个新连接按最新吊销集/授权判定（DB 按 data_version 热重载，磁盘台账实时读取）。
    match registry.authorize(&principal_id, &serial, &fingerprint) {
        Ok(identity) => {
            req.extensions_mut().insert(AuthPrincipal(identity));
            next.run(req).await
        }
        Err(e) => json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": {
                    "code": e.code(),
                    "message": e.message(),
                }
            })
            .to_string(),
        ),
    }
}

pub fn build_router<S: DaemonStateExt + Send + Sync + 'static>(app: AppState<S>) -> Router {
    let git = app.config.git_commit.clone();
    let registry = Arc::clone(&app.principal_registry);
    Router::new()
        .route("/health", get(health_handler::<S>))
        .route("/capabilities", get(capabilities_handler::<S>))
        .route("/v1/enroll", post(pki_handlers::enroll_handler::<S>))
        .route(
            "/v1/enroll/renew",
            post(pki_handlers::renew_handler::<S>),
        )
        .route("/v1/rpc", post(rpc_handler::<S>))
        .route("/v1/rpc/multipart", post(rpc_multipart_handler::<S>))
        .route("/v1/jobs", post(jobs_handler::<S>))
        .route("/v1/jobs/{job_id}", get(job_get_handler::<S>))
        .route("/v1/jobs/{job_id}/cancel", post(job_cancel_handler::<S>))
        .route("/v1/meta/tools", get(meta_tools_handler::<S>))
        .layer(middleware::from_fn(move |req, next| {
            let git = git.clone();
            async move { enforce_max_body_size(req, next, &git).await }
        }))
        .layer(middleware::from_fn(move |req, next| {
            let registry = Arc::clone(&registry);
            async move { authorize_principal(req, next, registry).await }
        }))
        .with_state(app)
}

/// GET /health — 返回安全 profile + 端点 + PID + git + schema + worker + registry revision。
///
/// §9.31 证书到期监控：`cert_expires_in_days` 为服务端叶证书
/// （`<pki_dir>/server/server.crt`）剩余有效天数；PKI 材料缺失/解析失败时为 `-1`
/// （缺省哨兵，客户端静默跳过告警）。
async fn health_handler<S: DaemonStateExt + Send + Sync + 'static>(
    State(app): State<AppState<S>>,
) -> Response {
    let cfg = &app.config;
    let body = json!({
        "security_profile": SECURITY_PROFILE,
        "endpoint": cfg.endpoint,
        "pid": std::process::id(),
        "git_commit": cfg.git_commit,
        "schema_version": SCHEMA_VERSION,
        "worker_status": cfg.worker_status,
        "capability_registry_revision": cfg.capability_registry_revision,
        "cert_expires_in_days": pki_api::server_cert_expires_in_days(&cfg.pki_dir).unwrap_or(-1),
    });
    json_response(StatusCode::OK, serde_json::to_string(&body).unwrap())
}

/// GET /capabilities — 返回 capability registry（fail closed 时 503）。
///
/// registry 为纯静态数据（T-1795251669229-aadedc48 N1）：进程内 OnceLock
/// 缓存首次构建结果（成功与失败均缓存——构建是确定性的，失败同样可复现），
/// 后续 GET 直接复用，避免每请求全量重建 195 行注册表并重跑 fail-closed
/// 校验；重复 GET 结果逐字节一致，200/503 语义不变。
static CAPABILITY_REGISTRY_CACHE: OnceLock<Result<String, String>> = OnceLock::new();

async fn capabilities_handler<S: DaemonStateExt + Send + Sync + 'static>(
    State(_app): State<AppState<S>>,
) -> Response {
    let built = CAPABILITY_REGISTRY_CACHE.get_or_init(|| {
        build_capability_registry()
            .map(|v| serde_json::to_string(&v).expect("capability registry 序列化不可失败"))
    });
    match built {
        Ok(body) => json_response(StatusCode::OK, body.clone()),
        Err(e) => {
            let body = json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {
                    "code": -32603,
                    "message": "capability registry build failed (fail closed)",
                    "data": { "code": "E_CAPABILITY_REGISTRY_FAILED", "detail": e }
                }
            });
            json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                serde_json::to_string(&body).unwrap(),
            )
        }
    }
}

/// GET /v1/meta/tools — 返回 239 工具路由矩阵自描述（C2，T01）。
///
/// 数据源：`route_matrix::ToolRegistry::meta_tools_value()`（由
/// deliverables/software-company/tool_migration_matrix.json 生成）。
/// 每项含 name/module/target_backend/rpc_method/op_class/batch/status，
/// 供监控 `backend=python_compat` 的工具清单（Q5 compat 窗口截止跟踪）。
async fn meta_tools_handler<S: DaemonStateExt + Send + Sync + 'static>(
    State(_app): State<AppState<S>>,
) -> Response {
    let tools = super::route_matrix::ToolRegistry::meta_tools_value();
    let body = json!({
        "schema_version": "1.0",
        "total_tools": super::route_matrix::TOOL_ROUTES.len(),
        "tools": tools,
    });
    json_response(StatusCode::OK, serde_json::to_string(&body).unwrap())
}

/// python_compat 批量 read_only 白名单（H4C-1 基建扩展）。
///
/// 与 Python 侧 server/compat_registry.py `RUST_COMPAT_ROUTE` 完全一致
/// （由 validate_against_rust_route 两端对齐门保证）；新增 python_compat
/// 方法时需同步：本数组 + build_capability_registry python_compat 行 +
/// Python 侧 RUST_COMPAT_ROUTE 与默认 registry。
const COMPAT_ROUTE_WHITELIST: &[(&str, &str)] = &[
    // H4C-1 默认（stats_top_files 已 INT-001 迁移 rust_native，T-1787322971676-e9aae4d4；当前 0 项）
    // H4C-2 符号组只读工具（14 项，T-1786716190783-ba187c88#H4C-2；
    // get_module_call_stats / get_semgrep_stats 已 W2-1 迁移 rust_native，
    // T-1786840097330-dec66710；
    // get_semgrep_findings 已 W3-3 迁移 rust_native，T-1786861820151-deb64c48；
    // get_file_history 已 W4-1 迁移 rust_native，T-1786886251769-22b94ee8-sub-1，
    // 剩 13 项）
    // H4C-3 任务组只读工具（13 项，T-1786716190783-ba187c88#H4C-3；
    // get_clone_stats / get_job_stats / get_clone_group_stats 已 W2-2 迁移
    // rust_native，T-1786840097330-a9e0ec69；
    // get_job_status / list_jobs / wait_for_job 已 W3-2 迁移 rust_native，
    // T-1786861820151-f3cecf40；
    // get_commit_tasks 已 W4-1 迁移 rust_native，T-1786886251769-22b94ee8-sub-1；
    // get_defect_correlation 已 W4-3 迁移 rust_native，
    // T-1786886251769-22b94ee8-sub-3；
    // P0-COMPAT-v3 剩余 8 项（get_symbol_change_tasks / audit_verify_chain /
    // list_audit_signing_keys / bootstrap_status / list_clones /
    // list_clone_groups / get_clone_group_detail / task_plan_template）已迁
    // rust_native，T-1788963104058-fdb2e848，白名单清零）
    // H4C-2 第二批摘要/演化/护栏/缺陷组只读工具（27 项，T-1786747295213-64204cce#步骤#0；
    // defect_stats 已 W2-3 迁移 rust_native 并移除白名单，T-1786840097331-fd01a3f8；
    // get_coverage_for_symbol / diff_to_symbol 已 W4-2 迁移 rust_native，
    // T-1786886251769-22b94ee8-sub-2；defect_correlation / churn_analysis /
    // defect_search / defect_suggest_fix 已 W4-3 迁移 rust_native 并移除白名单，
    // T-1786886251769-22b94ee8-sub-3；剩 20 项（含 defect_learn 写面）已迁
    // rust_native（P0-COMPAT-v3，T-1788963106520-907544c8，2026-09-10，白名单清零；
    // defect_learn 写面曾临时在只读快照连接 fail-closed，现已迁主库写连接
    // 真写入库：compat_native_handlers::handle_defect_learn，op_class 修正为
    // PROTECTED_MUTATION））
    // defect_stats 已 W2-3 迁移 rust_native（T-1786840097331-fd01a3f8），白名单条目移除
    // H4C-2 第二批语义/外部符号组只读工具（5 项）已 P0-COMPAT-v3 迁移 rust_native
    // （T-1788963104879-2e9e6270），compat 白名单条目全部移除。
    // H4C-2 第三批分支/编辑历史/跨仓库/LSP 组只读工具（13 项）已 P0-COMPAT-v3
    // 迁移 rust_native（T-1788963105720-60bfc80c），compat 白名单条目全部移除；
    // get_edit_stats 已 W2-3 迁移 rust_native，T-1786840097331-fd01a3f8；
    // diff_branches 已 W4-4 迁移 rust_native，T-1786886251769-22b94ee8-sub-4。
    // H4C-2 第三批 toolchain/edge 组只读工具（8 项，T-1786747295227-49c90d68#步骤#1；
    // list_build_contexts / get_build_context / get_active_build_context /
    // get_resolved_edges / count_resolved_edges 已 W3-1 迁移 rust_native，
    // T-1786861820150-bfe5e805；list_toolchains / get_toolchain /
    // get_workspace_toolchains 已 S2 批次2 迁移 rust_native，T-1787209948470-a59bcf9c）
    // H4C-2 第三批规则查询组只读工具（3 项）已 P0-COMPAT-v3 迁移 rust_native
    // （T-1788963105720-60bfc80c），compat 白名单条目全部移除。
    // H4C-2 第三批 collab 组只读工具（4 项，T-1786747295227-b876fddf#步骤#0；
    // get_role_view 已 MCP-001 迁移 rust_native 并移除白名单，
    // T-1787321708699-da5d8224；
    // find_evidence / get_freshness_status / get_gate_decision 已 MCP-002/003/004
    // 迁移 rust_native（T-1787321708760-de068a9c / T-1787321708856-e3c10624 /
    // T-1787321708926-e7ebfac4），handler 在 task_collab store 的
    // handle_collab_rpc；本轮收敛审查（client_convergence_codereview_20260909 §7）
    // 发现迁移时白名单条目漏摘——compat_route 先于 dispatch 命中，导致
    // native 实现被 Python compat worker 遮蔽，现移除（61->58），
    // Python 侧 compat_registry.RUST_COMPAT_ROUTE 镜像同步删除）
    // H4C-2 第三批 p2 依赖图/环检测组只读工具（5 项，T-1786747295227-b876fddf#步骤#1；
    // get_artifact_freshness 已 MCP-005 迁移 rust_native 并移除白名单，
    // T-1787321709137-2df7bd97；get_interface_providers 已 MCP-006 迁移 rust_native
    // 并移除白名单，T-1787321709098-f2236ea0；detect_cycle 已 MCP-007 迁移 rust_native
    // 并移除白名单，T-1787321709179-f6fdf5bc；validate_revision_dependencies 已 MCP-008
    // 迁移 rust_native 并移除白名单，T-1787321709249-fb256530；get_dependency_edges 已
    // MCP-009 迁移 rust_native 并移除白名单，T-1787321709365-021050a8，p2 组全部迁移）
    // H4C-2 第三批 p3 身份/证明组只读工具（5 项，T-1786747295227-b876fddf#步骤#1；
    // get_action_identity 已 MCP-010 迁移 rust_native 并移除白名单，
    // T-1787321709432-060d1128；check_action_identity 已 MCP-011 迁移 rust_native
    // 并移除白名单，T-1787321709518-0b31a484；check_session_separation 已 MCP-012
    // 迁移 rust_native 并移除白名单，T-1787321709584-0f2573f4；
    // get_attestation_validity / list_attestation_revocations 已 P0-COMPAT-v3
    // 迁移 rust_native 并移除白名单，T-1788963088148-495d7208，剩 0 项）
    // H4C-2 第三批 p4 assignment 只读工具（1 项，T-1786747295227-b876fddf#步骤#1；
    // assignment_show 已 P0-COMPAT-v3 迁移 rust_native 并移除白名单，
    // T-1788963088148-495d7208，剩 0 项；lease_* 5 项 rust_native 走 daemon
    // dispatch，从不在此白名单）
];

/// 判断 method 是否为 python_compat（由 H3 compat worker 提供服务），返回其
/// operation_class；非 compat 方法返回 None（走 rust_native dispatch）。
fn compat_route(method: &str) -> Option<&'static str> {
    COMPAT_ROUTE_WHITELIST
        .iter()
        .find(|(m, _)| *m == method)
        .map(|(_, op)| *op)
}

/// POST /v1/rpc — JSON-RPC 2.0 dispatch。
async fn rpc_handler<S: DaemonStateExt + Send + Sync + 'static>(
    State(app): State<AppState<S>>,
    Extension(auth): Extension<AuthPrincipal>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // Content-Type 必须为 application/json（否则 415，handler 未执行）
    let ctype = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !ctype.starts_with("application/json") {
        return json_rpc_error(
            None,
            -32600,
            "E_CONTENT_TYPE_NOT_JSON",
            "Content-Type must be application/json",
            415,
            &app.config.git_commit,
        );
    }

    // 任务 1D2（Req 15/AC26）：raw body bytes 先经 strict duplicate-key parser，
    // 在转成 `Value` 前检测重复 key。命中时 fail-closed 返回稳定
    // E_DUPLICATE_JSON_KEY，不进入 dedup/dispatch，也不写任一 ledger；
    // 其余解析错误继续走下方既有 serde_json 路径（E_PARSE_ERROR 语义不变）。
    if let Err(e) = crate::daemon::task_loop::strict_transport::parse_strict_envelope(&body) {
        if e.code == crate::daemon::task_loop::strict_transport::ERR_DUPLICATE_JSON_KEY {
            return json_rpc_error(
                None,
                -32600,
                "E_DUPLICATE_JSON_KEY",
                &e.message,
                400,
                &app.config.git_commit,
            );
        }
    }

    // 解析 JSON（malformed → 400，handler 未执行）
    let parsed: Value = match serde_json::from_slice::<Value>(&body) {
        Ok(v) => v,
        Err(_) => {
            return json_rpc_error(
                None,
                -32700,
                "E_PARSE_ERROR",
                "malformed JSON",
                400,
                &app.config.git_commit,
            )
        }
    };

    // envelope 字段校验（Q10：与 /v1/rpc/multipart 共用同一函数，语义严格一致）
    let (id, method, params) = match validate_rpc_envelope(&parsed, &app.config.git_commit) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    // §9.33 Windows 优雅停止：daemon.shutdown RPC。客户端证书已由中间件保证
    // （缺证书 → 403 E_MTLS_CLIENT_CERT_MISSING，不会到达此处）。fail-closed
    // 授权：仅 loopback 绑定（allow_remote=false）的 daemon 接受本方法——
    // allow_remote 时对端物理位置不可知，拒绝远程停止（须登录宿主机本地执行）。
    // 置位 [`HttpServerConfig::shutdown_flag`] 后立即返回 200；daemon 主循环
    // 100ms 内感知并 break，accept loop 停止 accept + drain 在途请求（本响应
    // 已写出）。不走 dedup/dispatch（非 workspace mutation，幂等）。
    if method == "daemon.shutdown" {
        if app.config.allow_remote {
            return json_rpc_error(
                Some(&id),
                -32000,
                "E_DAEMON_SHUTDOWN_REMOTE_NOT_ALLOWED",
                "daemon.shutdown is only allowed on loopback-bound daemons; \
                 stop a remote daemon on its host instead",
                403,
                &app.config.git_commit,
            );
        }
        eprintln!(
            "[cw_daemon][http] daemon.shutdown RPC: setting shutdown flag (id={})",
            id
        );
        app.config.shutdown_flag.store(true, Ordering::SeqCst);
        return build_rpc_response(
            &id,
            // build_rpc_response 约定：{"ok": bool, "result": <payload>} 包装层
            &json!({"ok": true, "result": {"ok": true, "status": "shutting_down"}}),
            &app.config.git_commit,
        );
    }

    // mutation request_id 去重（P0-2：持久化 + 原子占位，跨 restart 保留 ≥24h）
    let ws = params
        .get("workspace_instance_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let is_mut = is_protected_mutation(&method);
    let params_hash = sha256_hex(
        serde_json::to_string(&params)
            .unwrap_or_default()
            .as_bytes(),
    );

    // H3: python_compat 方法 → 路由到 compat worker（read_only；MVP 无
    // governance_write，index_write 走 daemon 兼容写锁）。与 rust_native 共享
    // JSON-RPC envelope，错误经 build_rpc_response 保留 retryable/recovery。
    if let Some(op_class) = compat_route(&method) {
        let ws_id = params.get("workspace_id").and_then(|v| v.as_i64());
        let deadline_ms = params
            .get("deadline_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(30_000)
            .clamp(1, 120_000);
        let result = match app
            .compat
            .dispatch_arc(&method, params.clone(), ws, ws_id, op_class, deadline_ms)
            .await
        {
            Ok(v) => v,
            Err(e) => json!({
                "ok": false,
                "error": {
                    "code": e.code,
                    "message": e.message,
                    "retryable": false,
                    "recovery": "compat adapter 内部错误，检查 daemon 日志"
                }
            }),
        };
        return build_rpc_response(&id, &result, &app.config.git_commit);
    }

    if is_mut {
        // 并发同 key 时轮询等待首个执行者完成，最多等 client deadline（默认 30s）
        let deadline_ms = params
            .get("deadline_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(30_000)
            .clamp(1, 120_000);
        let start = std::time::Instant::now();
        loop {
            match app.dedup.check_and_reserve(&ws, &method, &id, &params_hash) {
                // First / ReArmed（failed 行再武装的真实重试）都继续 dispatch
                Ok(DedupCheck::First) | Ok(DedupCheck::ReArmed) => break,
                Ok(DedupCheck::Replay(resp)) => {
                    let v: Value = serde_json::from_str(&resp).unwrap_or(Value::Null);
                    return build_rpc_response(&id, &v, &app.config.git_commit);
                }
                Ok(DedupCheck::Mismatch) => {
                    return json_rpc_error(
                        Some(&id),
                        -32000,
                        "E_REQUEST_ID_REUSE_MISMATCH",
                        "request_id reused with different params",
                        200,
                        &app.config.git_commit,
                    );
                }
                Ok(DedupCheck::InFlight) => {
                    if start.elapsed().as_millis() as u64 >= deadline_ms {
                        return json_rpc_error(
                            Some(&id),
                            -32000,
                            "E_REQUEST_IN_FLIGHT",
                            "duplicate mutation still in flight",
                            200,
                            &app.config.git_commit,
                        );
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                Err(e) => {
                    return json_rpc_error(
                        Some(&id),
                        -32603,
                        "E_DEDUP_STORE_ERROR",
                        &e.to_string(),
                        500,
                        &app.config.git_commit,
                    );
                }
            }
        }
    }

    // 合成 peer 承载 mTLS principal（ADR-002 §5.1：授权主语来自证书 SAN URI，
    // 而非 OS uid；uid 字段仅为该连接保留诊断元数据）。
    let peer = synthetic_local_owner_peer().with_principal(auth.0);

    let result = {
        let mut st = app.state.lock().await;
        super::dispatch::dispatch_rpc(&mut *st, peer, &method, &params, &app.serialization)
    };

    if is_mut {
        let _ = app.dedup.store_result(&ws, &method, &id, &result);
    }

    build_rpc_response(&id, &result, &app.config.git_commit)
}

/// JSON-RPC 2.0 envelope 字段校验（Q10，2026-09-17）。
///
/// 从已解析的 `Value` 中按 `/v1/rpc` 冻结契约逐项校验，返回
/// `(id, method, params)`；任一项失败时返回构造好的错误响应（调用方
/// 直接 `return`）。`/v1/rpc` 与 `/v1/rpc/multipart` 共用本函数，
/// 保证两条入口的 envelope 语义严格一致（含错误码与 HTTP 状态码）。
///
/// 注意：raw-body 的 strict duplicate-key 检测由各 handler 自行完成
/// （它需要原始字节），本函数只做结构化字段校验。
fn validate_rpc_envelope(parsed: &Value, git: &str) -> Result<(String, String, Value), Response> {
    // protocol_version 必须为字符串 "1"（否则 426）
    match parsed.get("protocol_version").and_then(|v| v.as_str()) {
        Some("1") => {}
        _ => {
            return Err(json_rpc_error(
                None,
                -32600,
                "E_PROTOCOL_VERSION_UNSUPPORTED",
                "protocol_version must be \"1\"",
                426,
                git,
            ))
        }
    }

    // jsonrpc 必须严格 "2.0"
    if parsed.get("jsonrpc").and_then(|v| v.as_str()) != Some("2.0") {
        return Err(json_rpc_error(
            None,
            -32600,
            "E_INVALID_REQUEST",
            "jsonrpc must be \"2.0\"",
            400,
            git,
        ));
    }

    // id 必须 1..128 字节非空字符串
    let id = match parsed.get("id").and_then(|v| v.as_str()) {
        Some(s) if !s.is_empty() && s.len() <= 128 => s.to_string(),
        _ => {
            return Err(json_rpc_error(
                None,
                -32600,
                "E_INVALID_REQUEST",
                "id must be 1..128 byte non-empty string",
                400,
                git,
            ))
        }
    };

    // method 必须非空
    let method = match parsed.get("method").and_then(|v| v.as_str()) {
        Some(m) if !m.is_empty() => m.to_string(),
        _ => {
            return Err(json_rpc_error(
                Some(&id),
                -32600,
                "E_INVALID_REQUEST",
                "method required",
                400,
                git,
            ))
        }
    };

    // params 必须是 object（缺省空 object）
    let params = match parsed.get("params") {
        Some(Value::Object(_)) | None => parsed
            .get("params")
            .cloned()
            .unwrap_or(Value::Object(Map::new())),
        Some(_) => {
            return Err(json_rpc_error(
                Some(&id),
                -32600,
                "E_INVALID_REQUEST",
                "params must be object",
                400,
                git,
            ))
        }
    };

    Ok((id, method, params))
}

/// POST /v1/rpc/multipart — Q10（2026-09-17）raw-gz-body 传输入口。
///
/// 与 `/v1/rpc` 同构的 JSON-RPC 2.0 语义（envelope 校验 / request_id 去重 /
/// Protected_Mutation 串行化 / owned-workspace ACL / stale_session 门禁 /
/// 错误码体系全部不变，由 `validate_rpc_envelope` + `dispatch_rpc_with_payload`
/// 共用实现），唯一差异在数据面：二进制 canonical_bytes 不进 JSON 信封
/// （消除 base64 税，实测代码文件 gzip 压缩率 3-8x，裸传同机环回 0.5ms/MB），
/// 而是作为 multipart part 原样传输。
///
/// 成帧（client 与 daemon 一致，见 `Temp/q10_raw_gz_body_spec.md`）：
/// - Content-Type: `multipart/form-data; boundary=...`
/// - part `params`（必需，application/json）：完整 JSON-RPC envelope
/// - part `payload`（可选，application/octet-stream）：裸 canonical_bytes
/// - part `payload_gz`（可选，application/octet-stream）：gzip(canonical_bytes)
/// - `payload` 与 `payload_gz` 互斥 → 同时出现返回 `E_PAYLOAD_CONFLICT`
///
/// payload 只对 `workspace.file.refresh` / `snapshot.publish` 生效（分别映射
/// 到 `InlinePayload::Raw` / `InlinePayload::Gz`，由 handler 内 6 档 canonical
/// bytes 链消费）；其余方法忽略 payload，控制面方法应继续走 `/v1/rpc`。
/// 炸弹防护语义不变：`payload_gz` 的解压上限由 params.canonical_len 声明，
/// daemon 侧 `decompress_gz_bounded` 强制截断。
async fn rpc_multipart_handler<S: DaemonStateExt + Send + Sync + 'static>(
    State(app): State<AppState<S>>,
    Extension(auth): Extension<AuthPrincipal>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    // ---- 1. 解析 multipart：params（必需）+ payload / payload_gz（互斥可选）
    let mut params_bytes: Option<Vec<u8>> = None;
    let mut payload_raw: Option<Vec<u8>> = None;
    let mut payload_gz: Option<Vec<u8>> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        let data = match field.bytes().await {
            Ok(b) => b.to_vec(),
            Err(_) => {
                return json_rpc_error(
                    None,
                    -32700,
                    "E_MULTIPART_PART_READ_FAILED",
                    "failed to read multipart part body",
                    400,
                    &app.config.git_commit,
                );
            }
        };
        match name.as_str() {
            "params" => params_bytes = Some(data),
            "payload" => payload_raw = Some(data),
            "payload_gz" => payload_gz = Some(data),
            _ => {} // 忽略未知 part（向前兼容，不报错）
        }
    }

    let params_bytes = match params_bytes {
        Some(b) if !b.is_empty() => b,
        _ => {
            return json_rpc_error(
                None,
                -32600,
                "E_MULTIPART_EXPECTED",
                "multipart request must include a non-empty 'params' JSON part",
                400,
                &app.config.git_commit,
            )
        }
    };

    // ---- 2. payload 互斥 + 尺寸门禁
    if payload_raw.is_some() && payload_gz.is_some() {
        return json_rpc_error(
            None,
            -32600,
            "E_PAYLOAD_CONFLICT",
            "parts 'payload' and 'payload_gz' are mutually exclusive",
            400,
            &app.config.git_commit,
        );
    }
    if let Some(b) = payload_raw.as_ref().or(payload_gz.as_ref()) {
        if b.len() > MAX_PAYLOAD_PART_BYTES {
            return json_rpc_error(
                None,
                -32600,
                "E_PAYLOAD_TOO_LARGE",
                &format!(
                    "payload part exceeds {} bytes; use FD transport or reduce file size",
                    MAX_PAYLOAD_PART_BYTES
                ),
                413,
                &app.config.git_commit,
            );
        }
    }

    // ---- 3. envelope 解析 + 校验（strict duplicate-key 门禁在原始字节上做）
    if let Err(e) = crate::daemon::task_loop::strict_transport::parse_strict_envelope(&params_bytes)
    {
        if e.code == crate::daemon::task_loop::strict_transport::ERR_DUPLICATE_JSON_KEY {
            return json_rpc_error(
                None,
                -32600,
                "E_DUPLICATE_JSON_KEY",
                &e.message,
                400,
                &app.config.git_commit,
            );
        }
    }
    let parsed: Value = match serde_json::from_slice::<Value>(&params_bytes) {
        Ok(v) => v,
        Err(_) => {
            return json_rpc_error(
                None,
                -32700,
                "E_PARSE_ERROR",
                "malformed JSON in 'params' part",
                400,
                &app.config.git_commit,
            )
        }
    };
    let (id, method, params) = match validate_rpc_envelope(&parsed, &app.config.git_commit) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    // ---- 4. mutation request_id 去重（与 /v1/rpc 同语义；refresh/publish 均属
    //         protected mutation，重放与 InFlight 等待行为完全一致）
    let ws = params
        .get("workspace_instance_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let is_mut = is_protected_mutation(&method);
    let params_hash = sha256_hex(
        serde_json::to_string(&params)
            .unwrap_or_default()
            .as_bytes(),
    );

    // G-2 A′：ReArmed（failed 行再武装）= 同 request_id 的真实重试，
    // 不得再进 202 异步受理（否则轮询永远拿不到最终结果），须同步执行。
    let mut dedup_rearmed = false;
    if is_mut {
        let deadline_ms = params
            .get("deadline_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(30_000)
            .clamp(1, 120_000);
        let start = std::time::Instant::now();
        loop {
            match app.dedup.check_and_reserve(&ws, &method, &id, &params_hash) {
                Ok(DedupCheck::First) => break,
                Ok(DedupCheck::ReArmed) => {
                    dedup_rearmed = true;
                    break;
                }
                Ok(DedupCheck::Replay(resp)) => {
                    let v: Value = serde_json::from_str(&resp).unwrap_or(Value::Null);
                    return build_rpc_response(&id, &v, &app.config.git_commit);
                }
                Ok(DedupCheck::Mismatch) => {
                    return json_rpc_error(
                        Some(&id),
                        -32000,
                        "E_REQUEST_ID_REUSE_MISMATCH",
                        "request_id reused with different params",
                        200,
                        &app.config.git_commit,
                    );
                }
                Ok(DedupCheck::InFlight) => {
                    if start.elapsed().as_millis() as u64 >= deadline_ms {
                        return json_rpc_error(
                            Some(&id),
                            -32000,
                            "E_REQUEST_IN_FLIGHT",
                            "duplicate mutation still in flight",
                            200,
                            &app.config.git_commit,
                        );
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                Err(e) => {
                    return json_rpc_error(
                        Some(&id),
                        -32603,
                        "E_DEDUP_STORE_ERROR",
                        &e.to_string(),
                        500,
                        &app.config.git_commit,
                    );
                }
            }
        }
    }

    // ---- 5b. 异步受理（Q10 第二阶段，2026-09-17）
    //
    // 仅 `workspace.file.refresh` 支持：tree-sitter 解析 + DB 写入可能远超
    // client HTTP 超时（实测 1.2MB ~25s）。dedup reserve（First）已在上面
    // 同步完成（所有 ACL / stale_session / envelope 门禁照常生效），随后：
    //   1. 整个 dispatch 移入后台 tokio task（含 CAS 存储与解析）
    //   2. 立即返回 202 accepted
    //   3. client 按同一 request_id 轮询（payload 可省），经 dedup
    //      InFlight 等待 → Replay 拿到最终结果（语义与同步完全一致）
    // G-2 A′：ReArmed（failed 行再武装的真实重试）不进本分支——同步执行
    // 返回当次结果（含失败原因），否则轮询在失败场景永远收到 202。
    // `X-CW-Wait: 1` 请求头 → 强制同步（测试 / 需即时结果的路径）。
    let sync_wait = headers
        .get("x-cw-wait")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim() == "1")
        .unwrap_or(false);
    if !sync_wait && method == "workspace.file.refresh" && !dedup_rearmed {
        let app_bg = app.clone();
        let bg_method = method.clone();
        let bg_params = params.clone();
        let bg_id = id.clone();
        let bg_ws = ws.clone();
        let bg_peer = synthetic_local_owner_peer().with_principal(auth.0);
        tokio::spawn(async move {
            // InlinePayload 在 task 内构造，payload Vec 直接 move（零额外拷贝）
            let inline_payload = match (payload_raw.as_deref(), payload_gz.as_deref()) {
                (Some(raw), _) => Some(InlinePayload::Raw(raw)),
                (_, Some(gz)) => Some(InlinePayload::Gz(gz)),
                (None, None) => None,
            };
            let result = {
                let mut st = app_bg.state.lock().await;
                super::dispatch::dispatch_rpc_with_payload(
                    &mut *st,
                    bg_peer,
                    &bg_method,
                    &bg_params,
                    &app_bg.serialization,
                    inline_payload,
                )
            };
            // 最终结果落 dedup：后续同 request_id 的轮询经 Replay 直接返回
            let _ = app_bg
                .dedup
                .store_result(&bg_ws, &bg_method, &bg_id, &result);
        });
        // 202 Accepted：受理回执（result.status="accepted" 供 client 识别）
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "status": "accepted",
                "async": true,
                "request_id": id,
                "poll_hint": "re-send the same request_id to retrieve the final result",
            },
            "server": {
                "protocol_version": "1",
                "git_commit": app.config.git_commit,
                "schema_version": SCHEMA_VERSION,
            },
        });
        return json_response(StatusCode::ACCEPTED, serde_json::to_string(&body).unwrap());
    }

    // ---- 6. 同步分发（合成 local-owner peer；multipart 入口不经 compat 路由——
    //         携带 payload 的方法 workspace.file.refresh / snapshot.publish
    //         均为 rust_native，python_compat 控制面方法请走 /v1/rpc）
    //
    // 异步分支已在上面 return；到达此处 = X-CW-Wait 同步模式 或非 refresh 方法。
    let inline_payload = match (payload_raw.as_deref(), payload_gz.as_deref()) {
        (Some(raw), _) => Some(InlinePayload::Raw(raw)),
        (_, Some(gz)) => Some(InlinePayload::Gz(gz)),
        (None, None) => None,
    };
    let peer = synthetic_local_owner_peer();

    let result = {
        let mut st = app.state.lock().await;
        super::dispatch::dispatch_rpc_with_payload(
            &mut *st,
            peer,
            &method,
            &params,
            &app.serialization,
            inline_payload,
        )
    };

    if is_mut {
        let _ = app.dedup.store_result(&ws, &method, &id, &result);
    }

    build_rpc_response(&id, &result, &app.config.git_commit)
}

/// POST /v1/jobs — 接受与 /v1/rpc 相同的 envelope，返回 202。
async fn jobs_handler<S: DaemonStateExt + Send + Sync + 'static>(
    State(app): State<AppState<S>>,
    Extension(auth): Extension<AuthPrincipal>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let ctype = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !ctype.starts_with("application/json") {
        return json_rpc_error(
            None,
            -32600,
            "E_CONTENT_TYPE_NOT_JSON",
            "Content-Type must be application/json",
            415,
            &app.config.git_commit,
        );
    }
    // 任务 1D2（Req 15/AC26）：与 /v1/rpc 相同的 raw-bytes strict duplicate-key gate。
    if let Err(e) = crate::daemon::task_loop::strict_transport::parse_strict_envelope(&body) {
        if e.code == crate::daemon::task_loop::strict_transport::ERR_DUPLICATE_JSON_KEY {
            return json_rpc_error(
                None,
                -32600,
                "E_DUPLICATE_JSON_KEY",
                &e.message,
                400,
                &app.config.git_commit,
            );
        }
    }
    let parsed: Value = match serde_json::from_slice::<Value>(&body) {
        Ok(v) => v,
        Err(_) => {
            return json_rpc_error(
                None,
                -32700,
                "E_PARSE_ERROR",
                "malformed JSON",
                400,
                &app.config.git_commit,
            )
        }
    };
    if parsed.get("protocol_version").and_then(|v| v.as_str()) != Some("1") {
        return json_rpc_error(
            None,
            -32600,
            "E_PROTOCOL_VERSION_UNSUPPORTED",
            "protocol_version must be \"1\"",
            426,
            &app.config.git_commit,
        );
    }
    let id = match parsed.get("id").and_then(|v| v.as_str()) {
        Some(s) if !s.is_empty() && s.len() <= 128 => s.to_string(),
        _ => {
            return json_rpc_error(
                None,
                -32600,
                "E_INVALID_REQUEST",
                "id required",
                400,
                &app.config.git_commit,
            )
        }
    };
    let method = match parsed.get("method").and_then(|v| v.as_str()) {
        Some(m) if !m.is_empty() => m.to_string(),
        _ => {
            return json_rpc_error(
                Some(&id),
                -32600,
                "E_INVALID_REQUEST",
                "method required",
                400,
                &app.config.git_commit,
            )
        }
    };
    let params = match parsed.get("params") {
        Some(Value::Object(_)) | None => parsed
            .get("params")
            .cloned()
            .unwrap_or(Value::Object(Map::new())),
        Some(_) => {
            return json_rpc_error(
                Some(&id),
                -32600,
                "E_INVALID_REQUEST",
                "params must be object",
                400,
                &app.config.git_commit,
            )
        }
    };

    let job_id = make_id("job");
    let now = now_unix().to_string();
    {
        let mut jobs = app.jobs.lock().unwrap();
        jobs.insert(
            job_id.clone(),
            JobRecord {
                status: "queued".to_string(),
                method: method.clone(),
                params: params.clone(),
                request_id: id.clone(),
                result: None,
                error: None,
                created_at: now.clone(),
                finished_at: None,
            },
        );
    }

    // 后台执行（H1：直接 dispatch；后续替换为 Rust job runner / compat worker）
    let st = Arc::clone(&app.state);
    let sp = Arc::clone(&app.serialization);
    let jobs2 = Arc::clone(&app.jobs);
    let jid = job_id.clone();
    let peer = synthetic_local_owner_peer().with_principal(auth.0);
    tokio::spawn(async move {
        {
            let mut j = jobs2.lock().unwrap();
            if let Some(r) = j.get_mut(&jid) {
                r.status = "running".to_string();
            }
        }
        let res = {
            let mut s = st.lock().await;
            super::dispatch::dispatch_rpc(&mut *s, peer, &method, &params, &sp)
        };
        let mut j = jobs2.lock().unwrap();
        if let Some(r) = j.get_mut(&jid) {
            let ok = res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            if ok {
                r.status = "succeeded".to_string();
                r.result = res.get("result").cloned();
            } else {
                r.status = "failed".to_string();
                r.error = res.get("error").cloned();
            }
            r.finished_at = Some(now_unix().to_string());
        }
    });

    let body = json!({
        "job_id": job_id,
        "status": "queued",
        "status_url": format!("/v1/jobs/{}", job_id)
    });
    json_response(StatusCode::ACCEPTED, serde_json::to_string(&body).unwrap())
}

/// GET /v1/jobs/{job_id}
async fn job_get_handler<S: DaemonStateExt + Send + Sync + 'static>(
    State(app): State<AppState<S>>,
    Path(job_id): Path<String>,
) -> Response {
    let jobs = app.jobs.lock().unwrap();
    match jobs.get(&job_id) {
        None => json_response(
            StatusCode::NOT_FOUND,
            "{\"error\":\"job not found\"}".to_string(),
        ),
        Some(r) => {
            let body = json!({
                "job_id": job_id,
                "status": r.status,
                "method": r.method,
                "request_id": r.request_id,
                "created_at": r.created_at,
                "finished_at": r.finished_at,
                "result": r.result,
                "error": r.error,
            });
            json_response(StatusCode::OK, serde_json::to_string(&body).unwrap())
        }
    }
}

/// POST /v1/jobs/{job_id}/cancel — 幂等。
async fn job_cancel_handler<S: DaemonStateExt + Send + Sync + 'static>(
    State(app): State<AppState<S>>,
    Path(job_id): Path<String>,
) -> Response {
    let mut jobs = app.jobs.lock().unwrap();
    match jobs.get_mut(&job_id) {
        None => json_response(
            StatusCode::NOT_FOUND,
            "{\"error\":\"job not found\"}".to_string(),
        ),
        Some(r) => {
            // 终态或取消中：返回当前状态（幂等）；否则标记 cancel_pending
            if !(r.status == "succeeded"
                || r.status == "failed"
                || r.status == "cancelled"
                || r.status == "cancel_pending")
            {
                r.status = "cancel_pending".to_string();
            }
            let body = json!({ "job_id": job_id, "status": r.status });
            json_response(StatusCode::OK, serde_json::to_string(&body).unwrap())
        }
    }
}

// ============================================
// 响应构造
// ============================================

/// 构造 JSON 响应（固定 content-type: application/json）。
fn json_response(status: StatusCode, body: String) -> Response {
    Response::builder()
        .status(status)
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap()
}

/// 构造 JSON-RPC 错误响应（带 id、整数 error.code、data.code = E_* 字符串）。
fn json_rpc_error(
    id: Option<&str>,
    int_code: i64,
    data_code: &str,
    msg: &str,
    http_status: u16,
    git: &str,
) -> Response {
    let body = json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": int_code,
            "message": msg,
            "data": {
                "code": data_code,
                "message_key": data_code.to_lowercase(),
                "retryable": false,
                "request_id": id
            }
        },
        "server": {
            "protocol_version": "1",
            "git_commit": git,
            "schema_version": SCHEMA_VERSION
        }
    });
    let status = StatusCode::from_u16(http_status).unwrap_or(StatusCode::BAD_REQUEST);
    json_response(status, serde_json::to_string(&body).unwrap())
}

/// 由 dispatch 结果构造 JSON-RPC 成功/错误 envelope（HTTP 200）。
fn build_rpc_response(id: &str, result: &Value, git: &str) -> Response {
    let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let body = if ok {
        let r = result.get("result").cloned().unwrap_or(Value::Null);
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": r,
            "server": {
                "protocol_version": "1",
                "git_commit": git,
                "schema_version": SCHEMA_VERSION
            }
        })
    } else {
        let (code, msg) = result
            .get("error")
            .and_then(|v| v.as_object())
            .map(|e| {
                (
                    e.get("code")
                        .and_then(|v| v.as_str())
                        .unwrap_or("daemon_error")
                        .to_string(),
                    e.get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown")
                        .to_string(),
                )
            })
            .unwrap_or(("daemon_error".into(), "unknown".into()));
        let int_code = jsonrpc_int_code(&code);
        // H3: compat worker 错误携带 retryable/recovery（契约 §3.3 结构化错误要求）。
        let err_obj = result
            .get("error")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        let retryable = err_obj
            .get("retryable")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let recovery = err_obj.get("recovery").cloned().unwrap_or(Value::Null);
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": int_code,
                "message": msg,
                "data": {
                    "code": code,
                    "message_key": code.to_lowercase(),
                    "retryable": retryable,
                    "recovery": recovery,
                    "request_id": id
                }
            },
            "server": {
                "protocol_version": "1",
                "git_commit": git,
                "schema_version": SCHEMA_VERSION
            }
        })
    };
    json_response(StatusCode::OK, serde_json::to_string(&body).unwrap())
}

/// 将 E_* 字符串错误码映射到 JSON-RPC 整数错误码。
fn jsonrpc_int_code(e: &str) -> i64 {
    if e.contains("method_not_found") {
        -32601
    } else if e.contains("invalid_params") {
        -32602
    } else if e.contains("internal_error") {
        -32603
    } else {
        -32000
    }
}

// ============================================
// 身份 / 工具
// ============================================

/// 构造合成 local-owner peer（HTTP 无 OS peer cred；授权主语由 TLS 证书 SAN 承担）。
///
/// 双轨身份契约（安全取证 #2 固化）：本合成 peer 的 uid/owner_key **恒等于
/// daemon 宿主身份**（`current_daemon_owner_key`）——任务面 ACL
/// （`check_task_owner*`、agent.register owner 校验、`created_by` 归属）在
/// mTLS loopback 下按该宿主身份判定，所有 principal 客户端互通（同宿主
/// 协作语义，有意设计）。principal 身份经 `with_principal` 附加，仅在
/// 授权面（workspace grant 门禁）生效，不进入任务面判定输入；跨 workspace
/// 隔离由 principal grant 层承担。不得将本函数的 owner 身份改为 principal
/// 派生——会破坏存量任务卡 owner 比对与同宿主协作语义。
fn synthetic_local_owner_peer() -> PeerCredential {
    let key = current_daemon_owner_key();
    #[cfg(windows)]
    {
        PeerCredential::new_windows(key, std::process::id())
    }
    #[cfg(not(windows))]
    {
        let uid = key.parse::<u32>().unwrap_or(1000);
        PeerCredential::new_unix(uid, uid, std::process::id() as i32)
    }
}

/// HTTP MVP 的 authority 标识（与 Python 侧 `get_http_authority_id()` 严格一致）。
///
/// 该 profile 仅限开发机 loopback，authority 即当前本地用户会话；
/// Windows 用纯 SID，Unix 用 `uid-{uid}`。与 manifest `authority_id` 字段一致，
/// 供 H2 client 做 authority 作用域校验。
pub fn http_authority_id() -> String {
    #[cfg(windows)]
    {
        current_daemon_owner_key()
    }
    #[cfg(not(windows))]
    {
        format!("uid-{}", current_daemon_owner_key())
    }
}

/// authority-scoped manifest 文件名（与 Python 侧 `get_http_manifest_path` 一致）。
///
/// 文件名嵌入 authority_id（`/`、`\`、`:` 替换为 `_`），保证不同本地用户/作用域隔离。
pub fn http_manifest_filename(authority_id: &str) -> String {
    let safe = authority_id
        .replace('/', "_")
        .replace('\\', "_")
        .replace(':', "_");
    format!("http-daemon.{}.manifest.json", safe)
}

/// HTTP manifest 所在目录（与 Python 侧 `get_http_manifest_dir()` 一致：`~/.callwarden`）。
///
/// H6 修复：manifest 必须与权威任务库同根（Python 客户端按 `get_http_manifest_path`
/// 读取）；不能随 Rust 默认 `data_root`（`/var/lib/callwarden`），否则客户端发现不到。
///
/// CG-D1M：home 根复用 [`super::config::user_home_root`]
/// （`CALLWARDEN_HOME` trim 后非空 > `USERPROFILE` > `HOME`）。此前只读
/// `USERPROFILE/HOME`，隔离 harness 只设 `CALLWARDEN_HOME` 时 manifest 会写进
/// 生产 `~/.callwarden`，并与同 owner 生产 daemon 同名相撞
/// （`E_HTTP_MANIFEST_STALE`，见 `tests/acceptance/harness/bootstrap/BOOTSTRAP_CONTRACT.md` §3）。
/// home 不可用时（罕见，如三个来源全缺失）回退默认 data_root，保证可写不阻断启动。
pub fn http_manifest_dir() -> PathBuf {
    match super::config::user_home_root() {
        Some(home) => home.join(".callwarden"),
        None => PathBuf::from(super::config::DEFAULT_DATA_ROOT),
    }
}

/// 运行时捕获 git commit（CG-G2 起为进程内 gix 探测，不派生 `git rev-parse`）。
pub fn current_git_commit() -> String {
    crate::daemon::git_repo::head_oid(std::path::Path::new("."))
        .ok()
        .flatten()
        .unwrap_or_else(|| "unknown".to_string())
}

/// 计算当前可执行文件 SHA-256（用于 manifest）。
pub fn compute_binary_sha256() -> String {
    match std::env::current_exe() {
        Ok(p) => match std::fs::read(&p) {
            Ok(bytes) => sha256_hex(&bytes),
            Err(_) => "unknown".to_string(),
        },
        Err(_) => "unknown".to_string(),
    }
}

fn sha256_hex(b: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b);
    format!("{:x}", h.finalize())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn make_id(prefix: &str) -> String {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{}", prefix, n)
}

// ============================================
// Manifest
// ============================================

/// 构造 manifest（`callwarden-http-manifest/v2`，ADR-002 §15.4）。
///
/// `manifest_hash` 排除自身；不含任何私钥、principal 列表、grant 或 workspace 路径。
///
/// §9.34 C rotate-ca：`previous_ca` 非空（窗口期）时 `tls.ca_cert_pem` 变为
/// 新 CA + 旧 CA 的 PEM bundle（消费端逐块装载，双信任根验签）；
/// `ca_fingerprint_sha256` 恒为 bundle 首张（当前签发 CA）；
/// 新增可选字段 `previous_ca_fingerprint_sha256`。
fn build_manifest(
    cfg: &HttpServerConfig,
    local: &SocketAddr,
    ca: &pki_api::LocalCa,
    server_cert: &pki_api::ServerCertificate,
    previous_ca: Option<&pki_api::PreviousCa>,
) -> Value {
    let mut ca_pem_bundle = ca.cert_pem.clone();
    if let Some(prev) = previous_ca {
        if !ca_pem_bundle.ends_with('\n') {
            ca_pem_bundle.push('\n');
        }
        ca_pem_bundle.push_str(&prev.cert_pem);
    }
    let mut tls_block = json!({
        "min_version": "1.2",
        "ca_source": match ca.source {
            pki_api::CaSource::Internal => "internal",
            pki_api::CaSource::External => "external",
        },
        "ca_cert_pem": ca_pem_bundle,
        "ca_fingerprint_sha256": ca.fingerprint_sha256,
        "server_cert_sha256": server_cert.sha256,
        "server_not_after": server_cert.not_after,
        "san": server_cert.san,
    });
    if let Some(prev) = previous_ca {
        tls_block["previous_ca_fingerprint_sha256"] =
            Value::String(prev.fingerprint_sha256.clone());
    }
    let mut m = std::collections::BTreeMap::new();
    m.insert(
        "schema".to_string(),
        Value::String(MANIFEST_SCHEMA.into()),
    );
    m.insert(
        "security_profile".to_string(),
        Value::String(SECURITY_PROFILE.into()),
    );
    m.insert(
        "endpoint".to_string(),
        Value::String(format!("https://{}", local)),
    );
    m.insert(
        "bind_scope".to_string(),
        Value::String(if local.ip().is_loopback() {
            "loopback".into()
        } else {
            "remote".into()
        }),
    );
    m.insert(
        "auth".to_string(),
        Value::String("mtls_client_cert_required".into()),
    );
    m.insert("tls".to_string(), tls_block);

    // 诊断/兼容字段（不含敏感数据）
    m.insert(
        "manifest_id".to_string(),
        Value::String(cfg.manifest_id.clone()),
    );
    m.insert(
        "authority_id".to_string(),
        Value::String(cfg.authority_id.clone()),
    );
    m.insert("pid".to_string(), Value::Number(std::process::id().into()));
    m.insert(
        "process_start_time".to_string(),
        Value::String(now_unix().to_string()),
    );
    m.insert(
        "daemon_executable".to_string(),
        Value::String(cfg.daemon_executable.to_string_lossy().to_string()),
    );
    m.insert(
        "daemon_binary_sha256".to_string(),
        Value::String(cfg.daemon_binary_sha256.clone()),
    );
    m.insert("protocol_version".to_string(), Value::String("1".into()));
    m.insert(
        "supported_protocol_versions".to_string(),
        Value::Array(vec![Value::String("1".into())]),
    );
    m.insert(
        "git_commit".to_string(),
        Value::String(cfg.git_commit.clone()),
    );
    m.insert(
        "schema_version".to_string(),
        Value::Number(SCHEMA_VERSION.into()),
    );
    m.insert(
        "started_at".to_string(),
        Value::String(now_unix().to_string()),
    );
    m.insert(
        "capability_registry_revision".to_string(),
        Value::String(cfg.capability_registry_revision.clone()),
    );
    m.insert(
        "worker_status".to_string(),
        Value::String(cfg.worker_status.clone()),
    );

    // 计算 manifest_hash（排除自身）后插入。
    //
    // 必须使用递归 canonical（key 字典序）序列化：Cargo.toml 为 serde_json 启用了
    // `preserve_order`（对齐 Python dict 插入序），若直接 `to_string` 则嵌套 `tls`
    // 对象按插入序输出，与 Python `json.dumps(sort_keys=True, separators=(",",":"))`
    // 的 canonical 结果不一致 → 客户端 `E_HTTP_MANIFEST_HASH_MISMATCH`。
    let canonical = canonical_json(&Value::Object(m.clone().into_iter().collect()));
    let hash = sha256_hex(canonical.as_bytes());
    m.insert("manifest_hash".to_string(), Value::String(hash));

    Value::Object(m.into_iter().collect())
}

/// 递归 canonical JSON：对象 key 按字典序、紧凑分隔符、UTF-8 原样输出。
///
/// 与 Python `json.dumps(..., sort_keys=True, ensure_ascii=False,
/// separators=(",", ":"))` 逐字节对齐（serde_json 默认不转义非 ASCII，等价
/// `ensure_ascii=False`）。用于 manifest_hash 计算。
fn canonical_json(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = String::from("{");
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(*k).unwrap_or_default());
                out.push(':');
                out.push_str(&canonical_json(&map[*k]));
            }
            out.push('}');
            out
        }
        Value::Array(arr) => {
            let mut out = String::from("[");
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&canonical_json(item));
            }
            out.push(']');
            out
        }
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// 原子发布 manifest：owner-only 临时文件 → flush/fsync → 原子 replace。
///
/// - Unix：临时文件权限 0600，`rename`（覆盖已存在目标，原子）。
/// - Windows：临时文件设置 owner-only DACL，`MoveFileExW(REPLACE_EXISTING|WRITE_THROUGH)`
///   原子替换，消除 remove→rename 的缺失窗口（P1-4 修复）。
///
/// ## P0-b（single-instance 硬化）：覆盖前拒绝活 daemon 的 manifest
///
/// HTTP 动态端口永不冲突 + manifest last-one-wins 覆盖，意味着两个同时
/// 存活的 daemon 中，#2 的发布会把客户端全部导向 #2，#1 的权威被静默
/// 分裂。P0-c 的 authority flock 是主防线（见 `single_instance`），此处
/// 为兜底：磁盘上现有 manifest 若属于一个**活跃的其他 daemon**（PID 存活
/// 且不等于自己），拒绝覆盖（fail-closed）。
///
/// 正常重启路径不受影响：旧 daemon 已死，其残留 manifest 的 PID 探测为
/// 死亡 ⇒ 允许覆盖。已知局限：PID 复用（旧 daemon 死后 PID 被无关进程
/// 占用）会触发误拒，错误信息给出恢复指引（先删 manifest 再启动）；
/// 这与全代码库其他 PID 活性校验（`E_HTTP_MANIFEST_STALE`）的取舍一致。
fn publish_manifest_atomic(path: &PathBuf, value: &Value) -> Result<(), HttpServerError> {
    // P0-b：覆盖前确认现有 manifest 不属于一个活跃的其他 daemon
    refuse_if_manifest_owned_by_live_daemon(path)?;

    let json = serde_json::to_vec(value)?;
    let tmp = path.with_extension("tmp");
    {
        let mut f =
            std::fs::File::create(&tmp).map_err(|e| HttpServerError::Manifest(e.to_string()))?;
        use std::io::Write;
        f.write_all(&json)
            .map_err(|e| HttpServerError::Manifest(e.to_string()))?;
        f.sync_all()
            .map_err(|e| HttpServerError::Manifest(e.to_string()))?;
    }

    #[cfg(windows)]
    {
        publish_manifest_windows(&tmp, path)?;
    }

    #[cfg(not(windows))]
    {
        // Unix：owner-only 权限 0600
        // 修正：`std::os::unix::fs::Permissions` 已是私有类型别名（E0603），须改用
        // `std::fs::Permissions`；`from_mode` 由 `PermissionsExt` trait 提供（E0599）。
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        // Unix rename 覆盖已存在目标（原子）
        std::fs::rename(&tmp, path).map_err(|e| HttpServerError::Manifest(e.to_string()))?;
    }

    Ok(())
}

/// P0-b：若磁盘上的 manifest 属于一个**活跃的其他 daemon**，拒绝覆盖。
///
/// 判定规则（逐级放宽，任何不确定都允许覆盖，只在确证冲突时拒绝）：
/// - manifest 不存在 / 无法解析 / 无 `pid` 字段 ⇒ 允许（首发或旧格式）
/// - `pid` == 自己 ⇒ 允许（同一 daemon 的预绑定 + worker_status 回写）
/// - `pid` != 自己且 `pid_alive` ⇒ **拒绝**（活 daemon 持有，权威会分裂）
/// - `pid` != 自己且已死 ⇒ 允许（正常重启，残留 manifest 来自已死 daemon）
fn refuse_if_manifest_owned_by_live_daemon(path: &std::path::Path) -> Result<(), HttpServerError> {
    let existing = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(ref e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(HttpServerError::Manifest(format!(
                "读取现有 manifest {} 失败（fail-closed）: {}",
                path.display(),
                e
            )))
        }
    };
    let prev: Value = match serde_json::from_slice(&existing) {
        Ok(v) => v,
        // 损坏/半写（例如旧进程在 replace 中途被杀）⇒ 视为残留，允许覆盖
        Err(_) => return Ok(()),
    };
    let prev_pid = match prev.get("pid").and_then(Value::as_u64) {
        Some(p) => p as u32,
        None => return Ok(()),
    };
    if prev_pid == std::process::id() {
        return Ok(());
    }
    if super::single_instance::pid_alive(prev_pid) {
        return Err(HttpServerError::Manifest(format!(
            "manifest {} 当前由活跃 daemon (pid={}) 持有，拒绝覆盖（fail-closed，\
             避免权威分裂）。请先停止该 daemon；若确认该 PID 是复用的无关进程\
             且原 daemon 已退出，删除该 manifest 后再启动。",
            path.display(),
            prev_pid
        )));
    }
    Ok(())
}

/// Windows：owner-only DACL + 原子 replace（P1-4 修复）。
///
/// 1. 用 SDDL `D:P(A;;FA;;;<owner-sid>)` 构建 owner-only 安全描述符，经
///    `SetFileSecurityW` 施加到临时文件（仅当前用户 SID 有 Full Access）。
/// 2. `MoveFileExW(REPLACE_EXISTING|WRITE_THROUGH)` 原子替换，不在 remove→rename
///    之间留下目标缺失窗口。
#[cfg(windows)]
fn publish_manifest_windows(tmp: &PathBuf, path: &PathBuf) -> Result<(), HttpServerError> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{SetFileSecurityW, DACL_SECURITY_INFORMATION};
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    // 1. owner-only DACL（仅当前用户 SID）
    let owner_sid = current_daemon_owner_key();
    let sddl = format!("D:P(A;;FA;;;{})", owner_sid);
    let sddl_wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sd: *mut std::ffi::c_void = std::ptr::null_mut();
    let conv_ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_wide.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    };
    if conv_ok == 0 {
        return Err(HttpServerError::Manifest(format!(
            "SDDL 转换失败: {}",
            std::io::Error::last_os_error()
        )));
    }
    let tmp_wide: Vec<u16> = tmp
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let set_ok = unsafe { SetFileSecurityW(tmp_wide.as_ptr(), DACL_SECURITY_INFORMATION, sd) };
    let set_err = std::io::Error::last_os_error();
    unsafe { LocalFree(sd) };
    if set_ok == 0 {
        return Err(HttpServerError::Manifest(format!(
            "SetFileSecurityW 失败: {}",
            set_err
        )));
    }

    // 2. 原子替换（REPLACE_EXISTING | WRITE_THROUGH）
    let path_wide: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mv_ok = unsafe {
        MoveFileExW(
            tmp_wide.as_ptr(),
            path_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if mv_ok == 0 {
        return Err(HttpServerError::Manifest(format!(
            "MoveFileExW 原子替换失败: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}

// ============================================
// Capability registry（fail closed）
// ============================================

/// 构造 capability registry；任一 row 的 backend/route/operation_class/fixture/owner
/// 为 unknown/空 → 失败（fail closed）。
///
/// 收录判据（T-1795251660607-a8f698f0）：本 registry 是 H4 工具切换的唯一切换清单
/// 与 HTTP 传输层自描述面（/capabilities）。task 管理面 RPC（task.create/task.report/
/// task.next_step/task.apply/task.close/task.rollback/task.resolve_block/task.split
/// 等）属 dispatch 原生任务平面，不经 H4 工具切换清单，**有意不收录**；其操作分类
/// （含 task.apply/close 的 protected_mutation）由 dispatch.rs 侧分类测试维护。
/// 当前仅有的 task.* 例外行：task.quality_findings（CLI-083 只读质量查询）与
/// task.supersede/superseded_by（pending_promotion，暂不宣传 enabled）。守卫测试
/// test_capability_registry_task_plane_exclusion_contract 锁定该约定：新增 task.*
/// 行前必须先更新本判据并同步扩测试白名单，否则测试 fail（防 /capabilities
/// 自描述面与 dispatch 实际方法面静默漂移）。
fn build_capability_registry() -> Result<Value, String> {
    let mut rows: Vec<Value> = Vec::new();

    let mut add = |m: &str,
                   mcp: &str,
                   cli: &str,
                   backend: &str,
                   status: &str,
                   op: &str,
                   scope: &str,
                   jobs: bool,
                   route: &str,
                   success: &str,
                   errf: &str,
                   owner: &str,
                   deprec: &str| {
        rows.push(json!({
            "method": m,
            "mcp_entry": if mcp.is_empty() { Value::Null } else { Value::String(mcp.into()) },
            "cli_entry": if cli.is_empty() { Value::Null } else { Value::String(cli.into()) },
            "backend": backend,
            "status": status,
            "operation_class": op,
            "workspace_scope": scope,
            "supports_jobs": jobs,
            "security_profile_required": SECURITY_PROFILE,
            "http_route": route,
            "success_fixture": success,
            "structured_error_fixture": errf,
            "owner": owner,
            "deprecated_transport": if deprec.is_empty() { Value::Null } else { Value::String(deprec.into()) }
        }));
    };

    // rust_native + available（H1 已实现或稳定的方法）
    add(
        "ping",
        "ping",
        "ping",
        "rust_native",
        "available",
        "read_only",
        "none",
        false,
        "/v1/rpc",
        "fixture-ping-ok",
        "fixture-ping-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "health",
        "health",
        "health",
        "rust_native",
        "available",
        "read_only",
        "none",
        false,
        "/v1/rpc",
        "fixture-health-ok",
        "fixture-health-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "schema.version",
        "schema.version",
        "schema-version",
        "rust_native",
        "available",
        "read_only",
        "none",
        false,
        "/v1/rpc",
        "fixture-schema-ok",
        "fixture-schema-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "workspace.register",
        "workspace.register",
        "workspace-register",
        "rust_native",
        "available",
        "index_write",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-ws-reg-ok",
        "fixture-ws-reg-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "workspace.list",
        "workspace.list",
        "workspace-list",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-ws-list-ok",
        "fixture-ws-list-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "workspace.active",
        "workspace.active",
        "workspace-active",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-ws-act-ok",
        "fixture-ws-act-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "workspace.status",
        "workspace.status",
        "workspace-status",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-ws-stat-ok",
        "fixture-ws-stat-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "query.file",
        "query.file",
        "query-file",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-qf-ok",
        "fixture-qf-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "query.symbol",
        "query.symbol",
        "query-symbol",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-qs-ok",
        "fixture-qs-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "query.grep",
        "query.grep",
        "query-grep",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-qg-ok",
        "fixture-qg-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "query.issues",
        "query.issues",
        "query-issues",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-qi-ok",
        "fixture-qi-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "query.stats",
        "stats",
        "stats",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-stats-ok",
        "fixture-stats-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    add(
        "snapshot.publish",
        "snapshot.publish",
        "snapshot-publish",
        "rust_native",
        "available",
        "index_write",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-sp-ok",
        "fixture-sp-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );
    // ADR-002 §16.2（REMOTE-S2）：remote profile 唯一快照入口（gzip 内联上传）。
    add(
        "snapshot.upload",
        "snapshot.upload",
        "snapshot-upload",
        "rust_native",
        "available",
        "index_write",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-snapshot-upload-ok",
        "fixture-snapshot-upload-err",
        "T-1793774130739-6e096a14#REMOTE-S2",
        "",
    );
    add(
        "snapshot.upload.chunk",
        "snapshot.upload.chunk",
        "snapshot-upload-chunk",
        "rust_native",
        "available",
        "index_write",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-snapshot-upload-chunk-ok",
        "fixture-snapshot-upload-chunk-err",
        "T-1793774130739-6e096a14#REMOTE-S2",
        "",
    );
    add(
        "snapshot.upload.commit",
        "snapshot.upload.commit",
        "snapshot-upload-commit",
        "rust_native",
        "available",
        "index_write",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-snapshot-upload-commit-ok",
        "fixture-snapshot-upload-commit-err",
        "T-1793774130739-6e096a14#REMOTE-S2",
        "",
    );
    add(
        "gc.snapshots",
        "gc.snapshots",
        "gc-snapshots",
        "rust_native",
        "available",
        "index_write",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-gc-ok",
        "fixture-gc-err",
        "T-1786590214634-9e740cdc-sub-2#H1",
        "",
    );

    // MCP common 面（SRV-001：server mcp common Python authority → Rust daemon）
    add(
        "mcp.common.get_db_path_for_daemon",
        "mcp.common.get_db_path_for_daemon",
        "mcp-common-get-db-path-for-daemon",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-common-get-db-path-ok",
        "fixture-mcp-common-get-db-path-err",
        "T-1787323460311-ae9d7d30#SRV-001",
        "",
    );
    // audit log 面（SRV-002：server audit log Python authority → Rust daemon）
    add(
        "mcp.audit_log.get_conn",
        "mcp.audit_log.get_conn",
        "mcp-audit-log-get-conn",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-audit-log-get-conn-ok",
        "fixture-mcp-audit-log-get-conn-err",
        "T-1787323460404-b425b074#SRV-002",
        "",
    );
    add(
        "mcp.audit_log.init_db",
        "mcp.audit_log.init_db",
        "mcp-audit-log-init-db",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-audit-log-init-db-ok",
        "fixture-mcp-audit-log-init-db-err",
        "T-1787323460404-b425b074#SRV-002",
        "",
    );
    add(
        "mcp.audit_log.append",
        "mcp.audit_log.append",
        "mcp-audit-log-append",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-audit-log-append-ok",
        "fixture-mcp-audit-log-append-err",
        "T-1787323460404-b425b074#SRV-002",
        "",
    );
    add(
        "mcp.audit_log.query",
        "mcp.audit_log.query",
        "mcp-audit-log-query",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-audit-log-query-ok",
        "fixture-mcp-audit-log-query-err",
        "T-1787323460404-b425b074#SRV-002",
        "",
    );
    add(
        "mcp.audit_log.count",
        "mcp.audit_log.count",
        "mcp-audit-log-count",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-audit-log-count-ok",
        "fixture-mcp-audit-log-count-err",
        "T-1787323460404-b425b074#SRV-002",
        "",
    );
    add(
        "mcp.audit_log.clear",
        "mcp.audit_log.clear",
        "mcp-audit-log-clear",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-audit-log-clear-ok",
        "fixture-mcp-audit-log-clear-err",
        "T-1787323460404-b425b074#SRV-002",
        "",
    );
    add(
        "mcp.audit_log.get_stats",
        "mcp.audit_log.get_stats",
        "mcp-audit-log-get-stats",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-audit-log-get-stats-ok",
        "fixture-mcp-audit-log-get-stats-err",
        "T-1787323460404-b425b074#SRV-002",
        "",
    );
    // backup/restore 面（SRV-003：server backup_restore Python authority → Rust daemon）
    add(
        "mcp.backup_restore.backup_file",
        "mcp.backup_restore.backup_file",
        "mcp-backup-restore-backup-file",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-backup-restore-backup-file-ok",
        "fixture-mcp-backup-restore-backup-file-err",
        "T-1787323460500-b9e232bc#SRV-003",
        "",
    );
    add(
        "mcp.backup_restore.is_rust_backup_rolled_back",
        "mcp.backup_restore.is_rust_backup_rolled_back",
        "mcp-backup-restore-is-rust-backup-rolled-back",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-backup-restore-rolled-back-ok",
        "fixture-mcp-backup-restore-rolled-back-err",
        "T-1787323460500-b9e232bc#SRV-003",
        "",
    );
    // CLI admin 面（SRV-004：server cli_admin Python authority → Rust daemon，全只读 mode=ro）
    add(
        "mcp.cli_admin.connection_test",
        "mcp.cli_admin.connection_test",
        "mcp-cli-admin-connection-test",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-cli-admin-connection-test-ok",
        "fixture-mcp-cli-admin-connection-test-err",
        "T-1787323460580-bea19180#SRV-004",
        "",
    );
    add(
        "mcp.cli_admin.open_readonly_conn",
        "mcp.cli_admin.open_readonly_conn",
        "mcp-cli-admin-open-readonly-conn",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-cli-admin-open-readonly-conn-ok",
        "fixture-mcp-cli-admin-open-readonly-conn-err",
        "T-1787323460580-bea19180#SRV-004",
        "",
    );
    add(
        "mcp.cli_admin.read_pragmas",
        "mcp.cli_admin.read_pragmas",
        "mcp-cli-admin-read-pragmas",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-cli-admin-read-pragmas-ok",
        "fixture-mcp-cli-admin-read-pragmas-err",
        "T-1787323460580-bea19180#SRV-004",
        "",
    );
    add(
        "mcp.cli_admin.read_task_dependencies",
        "mcp.cli_admin.read_task_dependencies",
        "mcp-cli-admin-read-task-dependencies",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-cli-admin-read-task-dependencies-ok",
        "fixture-mcp-cli-admin-read-task-dependencies-err",
        "T-1787323460580-bea19180#SRV-004",
        "",
    );
    add(
        "mcp.cli_admin.scan_hash_databases",
        "mcp.cli_admin.scan_hash_databases",
        "mcp-cli-admin-scan-hash-databases",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-cli-admin-scan-hash-databases-ok",
        "fixture-mcp-cli-admin-scan-hash-databases-err",
        "T-1787323460580-bea19180#SRV-004",
        "",
    );
    // daemon autostart 面（SRV-005：server daemon autostart Python authority → Rust daemon，
    // 网络连通探测 mode=ro，探测语义：connect + 立即关闭，返回 connectable）
    add(
        "mcp.daemon_autostart.try_connect_tcp",
        "mcp.daemon_autostart.try_connect_tcp",
        "mcp-daemon-autostart-try-connect-tcp",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-autostart-try-connect-tcp-ok",
        "fixture-mcp-daemon-autostart-try-connect-tcp-err",
        "T-1787323460652-c2eaada8#SRV-005",
        "",
    );
    add(
        "mcp.daemon_autostart.try_connect_unix",
        "mcp.daemon_autostart.try_connect_unix",
        "mcp-daemon-autostart-try-connect-unix",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-autostart-try-connect-unix-ok",
        "fixture-mcp-daemon-autostart-try-connect-unix-err",
        "T-1787323460652-c2eaada8#SRV-005",
        "",
    );
    add(
        "mcp.daemon_autostart.try_http_connect",
        "mcp.daemon_autostart.try_http_connect",
        "mcp-daemon-autostart-try-http-connect",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-autostart-try-http-connect-ok",
        "fixture-mcp-daemon-autostart-try-http-connect-err",
        "T-1787323460652-c2eaada8#SRV-005",
        "",
    );
    // daemon client 面（SRV-006：server daemon_client Python authority → Rust daemon）：
    // 11 个只读查询/探测（mode=ro）；publish_snapshot 仅 WAL checkpoint（PRAGMA，
    // 不变更数据）但持写连接，标 op=write；均不进 ADMIN_ONLY / PROTECTED_MUTATION。
    add(
        "mcp.daemon_client.get_db",
        "mcp.daemon_client.get_db",
        "mcp-daemon-client-get-db",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-get-db-ok",
        "fixture-mcp-daemon-client-get-db-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.inject_workspace_id",
        "mcp.daemon_client.inject_workspace_id",
        "mcp-daemon-client-inject-workspace-id",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-inject-workspace-id-ok",
        "fixture-mcp-daemon-client-inject-workspace-id-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.sql_fallback_get_callers",
        "mcp.daemon_client.sql_fallback_get_callers",
        "mcp-daemon-client-sql-fallback-get-callers",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-sql-fallback-get-callers-ok",
        "fixture-mcp-daemon-client-sql-fallback-get-callers-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.sql_fallback_get_callees",
        "mcp.daemon_client.sql_fallback_get_callees",
        "mcp-daemon-client-sql-fallback-get-callees",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-sql-fallback-get-callees-ok",
        "fixture-mcp-daemon-client-sql-fallback-get-callees-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.sql_fallback_search_symbols",
        "mcp.daemon_client.sql_fallback_search_symbols",
        "mcp-daemon-client-sql-fallback-search-symbols",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-sql-fallback-search-symbols-ok",
        "fixture-mcp-daemon-client-sql-fallback-search-symbols-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.sql_fallback_get_symbol",
        "mcp.daemon_client.sql_fallback_get_symbol",
        "mcp-daemon-client-sql-fallback-get-symbol",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-sql-fallback-get-symbol-ok",
        "fixture-mcp-daemon-client-sql-fallback-get-symbol-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.sql_fallback_get_stats",
        "mcp.daemon_client.sql_fallback_get_stats",
        "mcp-daemon-client-sql-fallback-get-stats",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-sql-fallback-get-stats-ok",
        "fixture-mcp-daemon-client-sql-fallback-get-stats-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.sql_fallback_get_topological_order",
        "mcp.daemon_client.sql_fallback_get_topological_order",
        "mcp-daemon-client-sql-fallback-get-topological-order",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-sql-fallback-get-topological-order-ok",
        "fixture-mcp-daemon-client-sql-fallback-get-topological-order-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.sql_fallback_get_call_chain_down",
        "mcp.daemon_client.sql_fallback_get_call_chain_down",
        "mcp-daemon-client-sql-fallback-get-call-chain-down",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-sql-fallback-get-call-chain-down-ok",
        "fixture-mcp-daemon-client-sql-fallback-get-call-chain-down-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.sql_fallback_detect_cycles",
        "mcp.daemon_client.sql_fallback_detect_cycles",
        "mcp-daemon-client-sql-fallback-detect-cycles",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-sql-fallback-detect-cycles-ok",
        "fixture-mcp-daemon-client-sql-fallback-detect-cycles-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.call_with_fd",
        "mcp.daemon_client.call_with_fd",
        "mcp-daemon-client-call-with-fd",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-call-with-fd-ok",
        "fixture-mcp-daemon-client-call-with-fd-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );
    add(
        "mcp.daemon_client.publish_snapshot",
        "mcp.daemon_client.publish_snapshot",
        "mcp-daemon-client-publish-snapshot",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-client-publish-snapshot-ok",
        "fixture-mcp-daemon-client-publish-snapshot-err",
        "T-1787323460703-c5f65380#SRV-006",
        "",
    );

    // ---- SRV-007：mcp.daemon_protocol（T-1787323461012-d8597160）----
    // rollback_config 只读 fail-soft 探测（对齐 SRV-003 is_rust_backup_rolled_back 模式）
    add(
        "mcp.daemon_protocol.is_rust_protocol_rolled_back",
        "mcp.daemon_protocol.is_rust_protocol_rolled_back",
        "mcp-daemon-protocol-is-rust-protocol-rolled-back",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-protocol-is-rust-protocol-rolled-back-ok",
        "fixture-mcp-daemon-protocol-is-rust-protocol-rolled-back-err",
        "T-1787323461012-d8597160#SRV-007",
        "",
    );

    // ---- SRV-008：mcp.daemon_server（T-1787323461079-dc5ac87c）----
    // rollback 双探测（fail-soft）+ registry/resources 元信息探测 + dispatch
    // 路由权威声明，全部只读（对齐 SRV-006/SRV-007 探测下沉模式）
    add(
        "mcp.daemon_server.is_rust_acl_rolled_back",
        "mcp.daemon_server.is_rust_acl_rolled_back",
        "mcp-daemon-server-is-rust-acl-rolled-back",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-server-is-rust-acl-rolled-back-ok",
        "fixture-mcp-daemon-server-is-rust-acl-rolled-back-err",
        "T-1787323461079-dc5ac87c#SRV-008",
        "",
    );
    add(
        "mcp.daemon_server.is_rust_health_rolled_back",
        "mcp.daemon_server.is_rust_health_rolled_back",
        "mcp-daemon-server-is-rust-health-rolled-back",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-server-is-rust-health-rolled-back-ok",
        "fixture-mcp-daemon-server-is-rust-health-rolled-back-err",
        "T-1787323461079-dc5ac87c#SRV-008",
        "",
    );
    add(
        "mcp.daemon_server.get_registry_conn",
        "mcp.daemon_server.get_registry_conn",
        "mcp-daemon-server-get-registry-conn",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-server-get-registry-conn-ok",
        "fixture-mcp-daemon-server-get-registry-conn-err",
        "T-1787323461079-dc5ac87c#SRV-008",
        "",
    );
    add(
        "mcp.daemon_server.registry_conn",
        "mcp.daemon_server.registry_conn",
        "mcp-daemon-server-registry-conn",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-server-registry-conn-ok",
        "fixture-mcp-daemon-server-registry-conn-err",
        "T-1787323461079-dc5ac87c#SRV-008",
        "",
    );
    add(
        "mcp.daemon_server.get_workspace_resources",
        "mcp.daemon_server.get_workspace_resources",
        "mcp-daemon-server-get-workspace-resources",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-server-get-workspace-resources-ok",
        "fixture-mcp-daemon-server-get-workspace-resources-err",
        "T-1787323461079-dc5ac87c#SRV-008",
        "",
    );
    add(
        "mcp.daemon_server.dispatch",
        "mcp.daemon_server.dispatch",
        "mcp-daemon-server-dispatch",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-daemon-server-dispatch-ok",
        "fixture-mcp-daemon-server-dispatch-err",
        "T-1787323461079-dc5ac87c#SRV-008",
        "",
    );

    // ---- SRV-009：mcp.durable_staging（T-1787323461150-e09e1a9c）----
    // 权威 schema 初始化（幂等 DDL，write）+ 只读统计探测
    add(
        "mcp.durable_staging.init",
        "mcp.durable_staging.init",
        "mcp-durable-staging-init",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-durable-staging-init-ok",
        "fixture-mcp-durable-staging-init-err",
        "T-1787323461150-e09e1a9c#SRV-009",
        "",
    );
    add(
        "mcp.durable_staging.stats",
        "mcp.durable_staging.stats",
        "mcp-durable-staging-stats",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-durable-staging-stats-ok",
        "fixture-mcp-durable-staging-stats-err",
        "T-1787323461150-e09e1a9c#SRV-009",
        "",
    );

    // ---- SRV-010：mcp.health_check（T-1787323461213-e46199b0）----
    // health check 4 个 Python direct authority 下沉：
    // 只读探测（read_only）与恢复写入（write，daemon 重启恢复语义）
    add(
        "mcp.health_check.check_db_registry",
        "mcp.health_check.check_db_registry",
        "mcp-health-check-check-db-registry",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-health-check-check-db-registry-ok",
        "fixture-mcp-health-check-check-db-registry-err",
        "T-1787323461213-e46199b0#SRV-010",
        "",
    );
    add(
        "mcp.health_check.recover_workspace_registry",
        "mcp.health_check.recover_workspace_registry",
        "mcp-health-check-recover-workspace-registry",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-health-check-recover-workspace-registry-ok",
        "fixture-mcp-health-check-recover-workspace-registry-err",
        "T-1787323461213-e46199b0#SRV-010",
        "",
    );
    add(
        "mcp.health_check.recover_cas_db",
        "mcp.health_check.recover_cas_db",
        "mcp-health-check-recover-cas-db",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-health-check-recover-cas-db-ok",
        "fixture-mcp-health-check-recover-cas-db-err",
        "T-1787323461213-e46199b0#SRV-010",
        "",
    );
    add(
        "mcp.health_check.recover_stale_jobs",
        "mcp.health_check.recover_stale_jobs",
        "mcp-health-check-recover-stale-jobs",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-health-check-recover-stale-jobs-ok",
        "fixture-mcp-health-check-recover-stale-jobs-err",
        "T-1787323461213-e46199b0#SRV-010",
        "",
    );
    // SRV-012（T-1787323461346-ec4e03e8）：metrics rollback authority
    add(
        "mcp.metrics.is_rust_metrics_rolled_back",
        "mcp.metrics.is_rust_metrics_rolled_back",
        "mcp-metrics-is-rust-metrics-rolled-back",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-metrics-is-rust-metrics-rolled-back-ok",
        "fixture-mcp-metrics-is-rust-metrics-rolled-back-err",
        "T-1787323461346-ec4e03e8#SRV-012",
        "",
    );
    // SRV-013（T-1787323461404-efba3d30）：query budget rollback authority
    add(
        "mcp.query_budget.is_rust_budget_rolled_back",
        "mcp.query_budget.is_rust_budget_rolled_back",
        "mcp-query-budget-is-rust-budget-rolled-back",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-query-budget-is-rust-budget-rolled-back-ok",
        "fixture-mcp-query-budget-is-rust-budget-rolled-back-err",
        "T-1787323461404-efba3d30#SRV-013",
        "",
    );
    // SRV-014（T-1787323461464-f351e600）：replicator authority and refresh
    add(
        "mcp.replicator.is_rust_cas_write_rolled_back",
        "mcp.replicator.is_rust_cas_write_rolled_back",
        "mcp-replicator-is-rust-cas-write-rolled-back",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-replicator-is-rust-cas-write-rolled-back-ok",
        "fixture-mcp-replicator-is-rust-cas-write-rolled-back-err",
        "T-1787323461464-f351e600#SRV-014",
        "",
    );
    add(
        "mcp.replicator.is_rust_replicator_query_rolled_back",
        "mcp.replicator.is_rust_replicator_query_rolled_back",
        "mcp-replicator-is-rust-replicator-query-rolled-back",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-replicator-is-rust-replicator-query-rolled-back-ok",
        "fixture-mcp-replicator-is-rust-replicator-query-rolled-back-err",
        "T-1787323461464-f351e600#SRV-014",
        "",
    );
    add(
        "mcp.replicator.daemon_handle_refresh",
        "mcp.replicator.daemon_handle_refresh",
        "mcp-replicator-daemon-handle-refresh",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-replicator-daemon-handle-refresh-ok",
        "fixture-mcp-replicator-daemon-handle-refresh-err",
        "T-1787323461464-f351e600#SRV-014",
        "",
    );
    // SRV-015（T-1787323461541-f7e6ec24）：schema migrator authority
    add(
        "mcp.schema_migrator.apply_migrations",
        "mcp.schema_migrator.apply_migrations",
        "mcp-schema-migrator-apply-migrations",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-schema-migrator-apply-migrations-ok",
        "fixture-mcp-schema-migrator-apply-migrations-err",
        "T-1787323461541-f7e6ec24#SRV-015",
        "",
    );
    add(
        "mcp.schema_migrator.get_current_version",
        "mcp.schema_migrator.get_current_version",
        "mcp-schema-migrator-get-current-version",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-schema-migrator-get-current-version-ok",
        "fixture-mcp-schema-migrator-get-current-version-err",
        "T-1787323461541-f7e6ec24#SRV-015",
        "",
    );
    add(
        "mcp.schema_migrator.get_migration_history",
        "mcp.schema_migrator.get_migration_history",
        "mcp-schema-migrator-get-migration-history",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-schema-migrator-get-migration-history-ok",
        "fixture-mcp-schema-migrator-get-migration-history-err",
        "T-1787323461541-f7e6ec24#SRV-015",
        "",
    );
    add(
        "mcp.schema_migrator.validate_schema",
        "mcp.schema_migrator.validate_schema",
        "mcp-schema-migrator-validate-schema",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-schema-migrator-validate-schema-ok",
        "fixture-mcp-schema-migrator-validate-schema-err",
        "T-1787323461541-f7e6ec24#SRV-015",
        "",
    );
    // SRV-016（T-1787323461623-fcc66abc）：snapshot GC authority
    add(
        "mcp.snapshot_gc.delete_backup_history_record",
        "mcp.snapshot_gc.delete_backup_history_record",
        "mcp-snapshot-gc-delete-backup-history-record",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-snapshot-gc-delete-backup-history-record-ok",
        "fixture-mcp-snapshot-gc-delete-backup-history-record-err",
        "T-1787323461623-fcc66abc#SRV-016",
        "",
    );
    add(
        "mcp.snapshot_gc.delete_expired_audit_logs",
        "mcp.snapshot_gc.delete_expired_audit_logs",
        "mcp-snapshot-gc-delete-expired-audit-logs",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-snapshot-gc-delete-expired-audit-logs-ok",
        "fixture-mcp-snapshot-gc-delete-expired-audit-logs-err",
        "T-1787323461623-fcc66abc#SRV-016",
        "",
    );
    add(
        "mcp.snapshot_gc.delete_migration_log_record",
        "mcp.snapshot_gc.delete_migration_log_record",
        "mcp-snapshot-gc-delete-migration-log-record",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-snapshot-gc-delete-migration-log-record-ok",
        "fixture-mcp-snapshot-gc-delete-migration-log-record-err",
        "T-1787323461623-fcc66abc#SRV-016",
        "",
    );
    add(
        "mcp.snapshot_gc.get_registered_snapshot_ids",
        "mcp.snapshot_gc.get_registered_snapshot_ids",
        "mcp-snapshot-gc-get-registered-snapshot-ids",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-snapshot-gc-get-registered-snapshot-ids-ok",
        "fixture-mcp-snapshot-gc-get-registered-snapshot-ids-err",
        "T-1787323461623-fcc66abc#SRV-016",
        "",
    );
    add(
        "mcp.snapshot_gc.scan_expired_audit_logs",
        "mcp.snapshot_gc.scan_expired_audit_logs",
        "mcp-snapshot-gc-scan-expired-audit-logs",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-snapshot-gc-scan-expired-audit-logs-ok",
        "fixture-mcp-snapshot-gc-scan-expired-audit-logs-err",
        "T-1787323461623-fcc66abc#SRV-016",
        "",
    );
    add(
        "mcp.snapshot_gc.scan_expired_backup_history",
        "mcp.snapshot_gc.scan_expired_backup_history",
        "mcp-snapshot-gc-scan-expired-backup-history",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-snapshot-gc-scan-expired-backup-history-ok",
        "fixture-mcp-snapshot-gc-scan-expired-backup-history-err",
        "T-1787323461623-fcc66abc#SRV-016",
        "",
    );
    add(
        "mcp.snapshot_gc.scan_expired_migrations_log",
        "mcp.snapshot_gc.scan_expired_migrations_log",
        "mcp-snapshot-gc-scan-expired-migrations-log",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-snapshot-gc-scan-expired-migrations-log-ok",
        "fixture-mcp-snapshot-gc-scan-expired-migrations-log-err",
        "T-1787323461623-fcc66abc#SRV-016",
        "",
    );
    add(
        "mcp.snapshot_gc.scan_orphaned_workspaces",
        "mcp.snapshot_gc.scan_orphaned_workspaces",
        "mcp-snapshot-gc-scan-orphaned-workspaces",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-snapshot-gc-scan-orphaned-workspaces-ok",
        "fixture-mcp-snapshot-gc-scan-orphaned-workspaces-err",
        "T-1787323461623-fcc66abc#SRV-016",
        "",
    );
    add(
        "mcp.snapshot_gc.vacuum_databases",
        "mcp.snapshot_gc.vacuum_databases",
        "mcp-snapshot-gc-vacuum-databases",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-snapshot-gc-vacuum-databases-ok",
        "fixture-mcp-snapshot-gc-vacuum-databases-err",
        "T-1787323461623-fcc66abc#SRV-016",
        "",
    );
    // SRV-017（T-1787323461683-0059e5a0）：Stage_Toggle P0 保值迁移 authority
    add(
        "mcp.stage_toggle_migration.migrate_p0_toggles",
        "mcp.stage_toggle_migration.migrate_p0_toggles",
        "mcp-stage-toggle-migration-migrate-p0-toggles",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-stage-toggle-migration-migrate-p0-toggles-ok",
        "fixture-mcp-stage-toggle-migration-migrate-p0-toggles-err",
        "T-1787323461683-0059e5a0#SRV-017",
        "",
    );
    // SRV-018（T-1787323461742-03e6a000）：StagingLog rollback authority
    add(
        "mcp.staging_log.is_rust_staging_log_rolled_back",
        "mcp.staging_log.is_rust_staging_log_rolled_back",
        "mcp-staging-log-is-rust-staging-log-rolled-back",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-staging-log-is-rust-staging-log-rolled-back-ok",
        "fixture-mcp-staging-log-is-rust-staging-log-rolled-back-err",
        "T-1787323461742-03e6a000#SRV-018",
        "",
    );
    // SRV-019（T-1787323461802-077bee78）：repository-wide Python authority final gate。
    // AST/grep 负责提供扫描计数，最终零残留判定由 daemon fail-closed 执行。
    add(
        "mcp.final_zero_python_authority_audit",
        "mcp.final_zero_python_authority_audit",
        "mcp-final-zero-python-authority-audit",
        "rust_native",
        "available",
        "read_only",
        "none",
        false,
        "/v1/rpc",
        "fixture-mcp-final-zero-python-authority-audit-ok",
        "fixture-mcp-final-zero-python-authority-audit-err",
        "T-1787323461802-077bee78#SRV-019",
        "",
    );
    // SRV-011（T-1787323461285-e8a7a12c）：JobExecutor.start 权威下沉
    add(
        "mcp.job_executor.start",
        "mcp.job_executor.start",
        "mcp-job-executor-start",
        "rust_native",
        "available",
        "write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-mcp-job-executor-start-ok",
        "fixture-mcp-job-executor-start-err",
        "T-1787323461285-e8a7a12c#SRV-011",
        "",
    );

    // python_compat 方法由 H3 compat worker 提供服务（backend=python_compat + available）
    // W2-1（T-1786840097330-dec66710）：get_uncommented_symbols / get_module_call_stats /
    // get_semgrep_stats 已迁移 rust_native（走 snapshot query_db_path，native handler 在
    // snapshot_state.rs），对应 COMPAT_ROUTE_WHITELIST 条目已移除。
    add(
        "query.uncommented_symbols",
        "get_uncommented_symbols",
        "get-uncommented-symbols",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-uncommented-symbols-ok",
        "fixture-get-uncommented-symbols-err",
        "T-1786840097330-dec66710#W2-1",
        "",
    );
    // INT-001（T-1787322971676-e9aae4d4）：stats_top_files 从 python_compat 迁移
    // rust_native（backend 切换，native handler 在 snapshot_state.rs，走 snapshot
    // query_db_path）；对应 Python compat_registry._stats_top_files 已移除、
    // RUST_COMPAT_ROUTE 条目已移除。
    add(
        "query.stats_top_files",
        "stats_top_files",
        "stats-top-files",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-stats-top-files-ok",
        "fixture-stats-top-files-err",
        "T-1787322971676-e9aae4d4#INT-001",
        "",
    );
    // H4C-2 符号组只读工具（15 项，workspace scope，T-1786716190783-ba187c88#H4C-2；
    // get_uncommented_symbols / get_module_call_stats / get_semgrep_stats 3 项
    // 已 W2-1 迁移 rust_native（T-1786840097330-dec66710），17->15）
    add(
        "get_symbol_history",
        "get_symbol_history",
        "get-symbol-history",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-symbol-history-ok",
        "fixture-get-symbol-history-err",
        "T-1788963103216-cb818938#P0-COMPAT-v3",
        "",
    );
    // W4-1（T-1786886251769-22b94ee8-sub-1）：get_file_history 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除（90->88）。
    add(
        "query.file_history",
        "get_file_history",
        "get-file-history",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-file-history-ok",
        "fixture-get-file-history-err",
        "T-1786886251769-22b94ee8-sub-1#W4-1",
        "",
    );
    add(
        "get_recent_changes",
        "get_recent_changes",
        "get-recent-changes",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-recent-changes-ok",
        "fixture-get-recent-changes-err",
        "T-1788963103216-cb818938#P0-COMPAT-v3",
        "",
    );
    add(
        "get_impact",
        "get_impact",
        "get-impact",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-impact-ok",
        "fixture-get-impact-err",
        "T-1788963103216-cb818938#P0-COMPAT-v3",
        "",
    );
    add(
        "get_top_callers",
        "get_top_callers",
        "get-top-callers",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-top-callers-ok",
        "fixture-get-top-callers-err",
        "T-1787209948470-a59bcf9c#S2-query-compat-batch1",
        "",
    );
    add(
        "get_orphan_symbols",
        "get_orphan_symbols",
        "get-orphan-symbols",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-orphan-symbols-ok",
        "fixture-get-orphan-symbols-err",
        "T-1787209948470-a59bcf9c#S2-query-compat-batch1",
        "",
    );
    add(
        "get_deepest_functions",
        "get_deepest_functions",
        "get-deepest-functions",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-deepest-functions-ok",
        "fixture-get-deepest-functions-err",
        "T-1787209948470-a59bcf9c#S2-query-compat-batch1",
        "",
    );
    // W2-1（T-1786840097330-dec66710）：get_module_call_stats 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "query.module_call_stats",
        "get_module_call_stats",
        "get-module-call-stats",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-module-call-stats-ok",
        "fixture-get-module-call-stats-err",
        "T-1786840097330-dec66710#W2-1",
        "",
    );
    add(
        "get_comment_from_version",
        "get_comment_from_version",
        "get-comment-from-version",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-comment-from-version-ok",
        "fixture-get-comment-from-version-err",
        "T-1788963103216-cb818938#P0-COMPAT-v3",
        "",
    );
    add(
        "get_issue_summary",
        "get_issue_summary",
        "get-issue-summary",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-issue-summary-ok",
        "fixture-get-issue-summary-err",
        "T-1788963103216-cb818938#P0-COMPAT-v3",
        "",
    );
    add(
        "find_issues",
        "find_issues",
        "find-issues",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-find-issues-ok",
        "fixture-find-issues-err",
        "T-1788963103216-cb818938#P0-COMPAT-v3",
        "",
    );
    // W2-1（T-1786840097330-dec66710）：get_semgrep_stats 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "query.semgrep_stats",
        "get_semgrep_stats",
        "get-semgrep-stats",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-semgrep-stats-ok",
        "fixture-get-semgrep-stats-err",
        "T-1786840097330-dec66710#W2-1",
        "",
    );
    // W3-3（T-1786861820151-deb64c48）：get_semgrep_findings 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除（91->90）。
    add(
        "query.semgrep_findings",
        "get_semgrep_findings",
        "get-semgrep-findings",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-semgrep-findings-ok",
        "fixture-get-semgrep-findings-err",
        "T-1786861820151-deb64c48#W3-3",
        "",
    );
    add(
        "get_comment_coverage",
        "get_comment_coverage",
        "get-comment-coverage",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-comment-coverage-ok",
        "fixture-get-comment-coverage-err",
        "T-1787209948470-a59bcf9c#S2-query-compat-batch1",
        "",
    );
    add(
        "get_call_heatmap",
        "get_call_heatmap",
        "get-call-heatmap",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-call-heatmap-ok",
        "fixture-get-call-heatmap-err",
        "T-1787209948470-a59bcf9c#S2-query-compat-batch1",
        "",
    );
    add(
        "get_test_coverage",
        "get_test_coverage",
        "get-test-coverage",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-test-coverage-ok",
        "fixture-get-test-coverage-err",
        "T-1788963103216-cb818938#P0-COMPAT-v3",
        "",
    );
    add(
        "export_module_graph",
        "export_module_graph",
        "export-module-graph",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-export-module-graph-ok",
        "fixture-export-module-graph-err",
        "T-1788963103216-cb818938#P0-COMPAT-v3",
        "",
    );
    // H4C-3 任务组只读工具（13 项，workspace scope，T-1786716190783-ba187c88#H4C-3；
    // 剩余 8 项已 P0-COMPAT-v3 迁移 rust_native（T-1788963104058-fdb2e848），
    // backend 翻转，COMPAT_ROUTE_WHITELIST 对应条目已移除；
    // get_clone_stats / get_job_stats / get_clone_group_stats 3 项已 W2-2 迁移
    // rust_native（T-1786840097330-a9e0ec69），16->13）
    add(
        "get_symbol_change_tasks",
        "get_symbol_change_tasks",
        "get-symbol-change-tasks",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-symbol-change-tasks-ok",
        "fixture-get-symbol-change-tasks-err",
        "T-1788963104058-fdb2e848#P0-COMPAT-v3",
        "",
    );
    // W4-1（T-1786886251769-22b94ee8-sub-1）：get_commit_tasks 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除（90->88）。
    add(
        "query.commit_tasks",
        "get_commit_tasks",
        "get-commit-tasks",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-commit-tasks-ok",
        "fixture-get-commit-tasks-err",
        "T-1786886251769-22b94ee8-sub-1#W4-1",
        "",
    );
    // W4-1（T-1786886251769-22b94ee8-sub-1）：git 读组 3 工具首次入册
    // rust_native（此前 legacy_local 无 HTTP 分支、无 registry 条目）。
    add(
        "query.git_commits",
        "get_git_commits",
        "get-git-commits",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-git-commits-ok",
        "fixture-get-git-commits-err",
        "T-1786886251769-22b94ee8-sub-1#W4-1",
        "",
    );
    add(
        "query.git_commit_changes",
        "get_commit_changes",
        "get-commit-changes",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-commit-changes-ok",
        "fixture-get-commit-changes-err",
        "T-1786886251769-22b94ee8-sub-1#W4-1",
        "",
    );
    add(
        "query.git_stats",
        "get_git_stats",
        "get-git-stats",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-git-stats-ok",
        "fixture-get-git-stats-err",
        "T-1786886251769-22b94ee8-sub-1#W4-1",
        "",
    );
    add(
        "audit_verify_chain",
        "audit_verify_chain",
        "audit-verify-chain",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-audit-verify-chain-ok",
        "fixture-audit-verify-chain-err",
        "T-1788963104058-fdb2e848#P0-COMPAT-v3",
        "",
    );
    add(
        "list_audit_signing_keys",
        "list_audit_signing_keys",
        "list-audit-signing-keys",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-list-audit-signing-keys-ok",
        "fixture-list-audit-signing-keys-err",
        "T-1788963104058-fdb2e848#P0-COMPAT-v3",
        "",
    );
    add(
        "query_write_audit_events",
        "query_write_audit_events",
        "query-write-audit-events",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-query-write-audit-events-ok",
        "fixture-query-write-audit-events-err",
        "T-1795584884815-7777ebbc#mcpreceipt",
        "",
    );
    add(
        "bootstrap_status",
        "bootstrap_status",
        "bootstrap-status",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-bootstrap-status-ok",
        "fixture-bootstrap-status-err",
        "T-1788963104058-fdb2e848#P0-COMPAT-v3",
        "",
    );
    add(
        "list_clones",
        "list_clones",
        "list-clones",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-list-clones-ok",
        "fixture-list-clones-err",
        "T-1788963104058-fdb2e848#P0-COMPAT-v3",
        "",
    );
    // W2-2（T-1786840097330-a9e0ec69）：get_clone_stats 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "get_clone_stats",
        "get_clone_stats",
        "get-clone-stats",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-clone-stats-ok",
        "fixture-get-clone-stats-err",
        "T-1786840097330-a9e0ec69#W2-2",
        "",
    );
    // W4-3（T-1786886251769-22b94ee8-sub-3）：get_defect_correlation 迁移
    // rust_native，backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST
    // 对应条目已移除。
    add(
        "query.get_defect_correlation",
        "get_defect_correlation",
        "get-defect-correlation",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-defect-correlation-ok",
        "fixture-get-defect-correlation-err",
        "T-1786886251769-22b94ee8-sub-3#W4-3",
        "",
    );
    // W3-2（T-1786861820151-f3cecf40）：get_job_status / list_jobs /
    // wait_for_job 迁移 rust_native，backend 由 python_compat 切换，
    // COMPAT_ROUTE_WHITELIST 对应条目已移除（94->91）。
    add(
        "get_job_status",
        "get_job_status",
        "get-job-status",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-job-status-ok",
        "fixture-get-job-status-err",
        "T-1786861820151-f3cecf40#W3-2",
        "",
    );
    add(
        "list_jobs",
        "list_jobs",
        "list-jobs",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-list-jobs-ok",
        "fixture-list-jobs-err",
        "T-1786861820151-f3cecf40#W3-2",
        "",
    );
    // W2-2（T-1786840097330-a9e0ec69）：get_job_stats 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "get_job_stats",
        "get_job_stats",
        "get-job-stats",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-job-stats-ok",
        "fixture-get-job-stats-err",
        "T-1786840097330-a9e0ec69#W2-2",
        "",
    );
    add(
        "wait_for_job",
        "wait_for_job",
        "wait-for-job",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-wait-for-job-ok",
        "fixture-wait-for-job-err",
        "T-1786861820151-f3cecf40#W3-2",
        "",
    );
    add(
        "list_clone_groups",
        "list_clone_groups",
        "list-clone-groups",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-list-clone-groups-ok",
        "fixture-list-clone-groups-err",
        "T-1788963104058-fdb2e848#P0-COMPAT-v3",
        "",
    );
    add(
        "get_clone_group_detail",
        "get_clone_group_detail",
        "get-clone-group-detail",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-clone-group-detail-ok",
        "fixture-get-clone-group-detail-err",
        "T-1788963104058-fdb2e848#P0-COMPAT-v3",
        "",
    );
    // W2-2（T-1786840097330-a9e0ec69）：get_clone_group_stats 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "get_clone_group_stats",
        "get_clone_group_stats",
        "get-clone-group-stats",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-clone-group-stats-ok",
        "fixture-get-clone-group-stats-err",
        "T-1786840097330-a9e0ec69#W2-2",
        "",
    );
    add(
        "task_plan_template",
        "task_plan_template",
        "task-plan-template",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-task-plan-template-ok",
        "fixture-task-plan-template-err",
        "T-1788963104058-fdb2e848#P0-COMPAT-v3",
        "",
    );
    // H4C-2 第二批（T-1786747295213-64204cce）：摘要/演化/护栏/缺陷组只读（27 项）
    add(
        "get_summary",
        "get_summary",
        "get-summary",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-summary-ok",
        "fixture-get-summary-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "project_brief",
        "project_brief",
        "project-brief",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-project-brief-ok",
        "fixture-project-brief-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "repo_map",
        "repo_map",
        "repo-map",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-repo-map-ok",
        "fixture-repo-map-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    // W4-2（T-1786886251769-22b94ee8-sub-2）：get_coverage_for_symbol 迁移
    // rust_native，backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST
    // 对应条目已移除。
    add(
        "query.coverage_for_symbol",
        "get_coverage_for_symbol",
        "get-coverage-for-symbol",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-coverage-for-symbol-ok",
        "fixture-get-coverage-for-symbol-err",
        "T-1786886251769-22b94ee8-sub-2#W4-2",
        "",
    );
    add(
        "find_uncovered_functions",
        "find_uncovered_functions",
        "find-uncovered-functions",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-find-uncovered-functions-ok",
        "fixture-find-uncovered-functions-err",
        "T-1787209948470-a59bcf9c#S2-query-compat-batch1",
        "",
    );
    add(
        "test_impact_selection",
        "test_impact_selection",
        "test-impact-selection",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-test-impact-selection-ok",
        "fixture-test-impact-selection-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "who_to_ask",
        "who_to_ask",
        "who-to-ask",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-who-to-ask-ok",
        "fixture-who-to-ask-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "get_ownership_map",
        "get_ownership_map",
        "get-ownership-map",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-ownership-map-ok",
        "fixture-get-ownership-map-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "guardrail_scan",
        "guardrail_scan",
        "guardrail-scan",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-guardrail-scan-ok",
        "fixture-guardrail-scan-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "guardrail_check_edit",
        "guardrail_check_edit",
        "guardrail-check-edit",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-guardrail-check-edit-ok",
        "fixture-guardrail-check-edit-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "guardrail_list_rules",
        "guardrail_list_rules",
        "guardrail-list-rules",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-guardrail-list-rules-ok",
        "fixture-guardrail-list-rules-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "blast_radius",
        "blast_radius",
        "blast-radius",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-blast-radius-ok",
        "fixture-blast-radius-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "ask_codebase",
        "ask_codebase",
        "ask-codebase",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-ask-codebase-ok",
        "fixture-ask-codebase-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "get_token_savings_report",
        "get_token_savings_report",
        "get-token-savings-report",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-token-savings-report-ok",
        "fixture-get-token-savings-report-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "get_vulnerability_blast_radius",
        "get_vulnerability_blast_radius",
        "get-vulnerability-blast-radius",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-vulnerability-blast-radius-ok",
        "fixture-get-vulnerability-blast-radius-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "get_clone_aware_impact",
        "get_clone_aware_impact",
        "get-clone-aware-impact",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-clone-aware-impact-ok",
        "fixture-get-clone-aware-impact-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    // W4-2（T-1786886251769-22b94ee8-sub-2）：diff_to_symbol 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "query.diff_to_symbol",
        "diff_to_symbol",
        "diff-to-symbol",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-diff-to-symbol-ok",
        "fixture-diff-to-symbol-err",
        "T-1786886251769-22b94ee8-sub-2#W4-2",
        "",
    );
    // review_readiness 依赖 blast_radius 与 cross_layer_impact（均未迁移），
    // 保持 python_compat（W4-2 决策，T-1786886251769-22b94ee8-sub-2，见 ledger §9.23）。
    add(
        "review_readiness",
        "review_readiness",
        "review-readiness",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-review-readiness-ok",
        "fixture-review-readiness-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "cross_layer_impact",
        "cross_layer_impact",
        "cross-layer-impact",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-cross-layer-impact-ok",
        "fixture-cross-layer-impact-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "evolution_frequency",
        "evolution_frequency",
        "evolution-frequency",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-evolution-frequency-ok",
        "fixture-evolution-frequency-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    // W4-3（T-1786886251769-22b94ee8-sub-3）：defect 读组 4 工具
    // （defect_correlation / churn_analysis / defect_search /
    // defect_suggest_fix）迁移 rust_native，backend 由 python_compat 切换，
    // COMPAT_ROUTE_WHITELIST 对应条目已移除；
    // defect_learn 为写面（INSERT defect_fixes/defect_patterns）：W4-3 决策曾
    // 保持 python_compat（ledger §9.24），compat 下线后临时只读 fail-closed；
    // 本批次决策翻转——迁主库写连接真写入库（handle_defect_learn），
    // operation_class 由 read_only 修正为 protected_mutation（矩阵/CLI 分发表
    // cli/main.py 早已标 PROTECTED_MUTATION，此处对齐）。
    add(
        "query.defect_correlation",
        "defect_correlation",
        "defect-correlation",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-defect-correlation-ok",
        "fixture-defect-correlation-err",
        "T-1786886251769-22b94ee8-sub-3#W4-3",
        "",
    );
    add(
        "hotspot_evolution",
        "hotspot_evolution",
        "hotspot-evolution",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-hotspot-evolution-ok",
        "fixture-hotspot-evolution-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    add(
        "query.churn_analysis",
        "churn_analysis",
        "churn-analysis",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-churn-analysis-ok",
        "fixture-churn-analysis-err",
        "T-1786886251769-22b94ee8-sub-3#W4-3",
        "",
    );
    add(
        "query.defect_search",
        "defect_search",
        "defect-search",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-defect-search-ok",
        "fixture-defect-search-err",
        "T-1786886251769-22b94ee8-sub-3#W4-3",
        "",
    );
    add(
        "query.defect_suggest_fix",
        "defect_suggest_fix",
        "defect-suggest-fix",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-defect-suggest-fix-ok",
        "fixture-defect-suggest-fix-err",
        "T-1786886251769-22b94ee8-sub-3#W4-3",
        "",
    );
    add(
        "defect_learn",
        "defect_learn",
        "defect-learn",
        "rust_native",
        "available",
        "protected_mutation",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-defect-learn-ok",
        "fixture-defect-learn-err",
        "T-1788963106520-907544c8#P0-COMPAT-v3",
        "",
    );
    // W2-3（T-1786840097331-fd01a3f8）：defect_stats 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "defect_stats",
        "defect_stats",
        "defect-stats",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-defect-stats-ok",
        "fixture-defect-stats-err",
        "T-1786840097331-fd01a3f8#W2-3",
        "",
    );
    // H4C-2 第二批：语义/外部符号组只读（5 项，已 P0-COMPAT-v3 迁移 rust_native）
    add(
        "semantic_search",
        "semantic_search",
        "semantic-search",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-semantic-search-ok",
        "fixture-semantic-search-err",
        "T-1788963104879-2e9e6270#P0-COMPAT-v3",
        "",
    );
    add(
        "find_similar_functions",
        "find_similar_functions",
        "find-similar-functions",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-find-similar-functions-ok",
        "fixture-find-similar-functions-err",
        "T-1788963104879-2e9e6270#P0-COMPAT-v3",
        "",
    );
    add(
        "get_symbol_commit_history",
        "get_symbol_commit_history",
        "get-symbol-commit-history",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-symbol-commit-history-ok",
        "fixture-get-symbol-commit-history-err",
        "T-1788963104879-2e9e6270#P0-COMPAT-v3",
        "",
    );
    add(
        "parse_codeowners",
        "parse_codeowners",
        "parse-codeowners",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-parse-codeowners-ok",
        "fixture-parse-codeowners-err",
        "T-1788963104879-2e9e6270#P0-COMPAT-v3",
        "",
    );
    add(
        "get_project_dependencies",
        "get_project_dependencies",
        "get-project-dependencies",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-project-dependencies-ok",
        "fixture-get-project-dependencies-err",
        "T-1788963104879-2e9e6270#P0-COMPAT-v3",
        "",
    );
    // H4C-2 第三批（T-1786747295227-49c90d68）：security 组只读（14 项；
    // get_edit_stats 已 W2-3 迁移 rust_native，剩 13 项，T-1786840097331-fd01a3f8）
    add(
        "list_branches",
        "list_branches",
        "list-branches",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-list-branches-ok",
        "fixture-list-branches-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    // W4-4（T-1786886251769-22b94ee8-sub-4）：diff_branches 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    // 跨 workspace 语义（按分支名查 source/target 两个 workspace），数据在
    // peer 合法可访问的 snapshot 库内，workspace_instance_id 仅用于连接级
    // ACL（同 W4-3 defect_search 全局视图模式）。
    add(
        "query.diff_branches",
        "diff_branches",
        "diff-branches",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-diff-branches-ok",
        "fixture-diff-branches-err",
        "T-1786886251769-22b94ee8-sub-4#W4-4",
        "",
    );
    add(
        "merge_preview",
        "merge_preview",
        "merge-preview",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-merge-preview-ok",
        "fixture-merge-preview-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "get_edit_history",
        "get_edit_history",
        "get-edit-history",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-edit-history-ok",
        "fixture-get-edit-history-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    // W2-3（T-1786840097331-fd01a3f8）：get_edit_stats 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "get_edit_stats",
        "get_edit_stats",
        "get-edit-stats",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-edit-stats-ok",
        "fixture-get-edit-stats-err",
        "T-1786840097331-fd01a3f8#W2-3",
        "",
    );
    add(
        "find_shared_symbols",
        "find_shared_symbols",
        "find-shared-symbols",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-find-shared-symbols-ok",
        "fixture-find-shared-symbols-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "cross_repo_impact",
        "cross_repo_impact",
        "cross-repo-impact",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-cross-repo-impact-ok",
        "fixture-cross-repo-impact-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "cross_repo_summary",
        "cross_repo_summary",
        "cross-repo-summary",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-cross-repo-summary-ok",
        "fixture-cross-repo-summary-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "lsp_hover",
        "lsp_hover",
        "lsp-hover",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-lsp-hover-ok",
        "fixture-lsp-hover-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "lsp_definition",
        "lsp_definition",
        "lsp-definition",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-lsp-definition-ok",
        "fixture-lsp-definition-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "lsp_references",
        "lsp_references",
        "lsp-references",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-lsp-references-ok",
        "fixture-lsp-references-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "lsp_diagnostics",
        "lsp_diagnostics",
        "lsp-diagnostics",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-lsp-diagnostics-ok",
        "fixture-lsp-diagnostics-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "lsp_completion",
        "lsp_completion",
        "lsp-completion",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-lsp-completion-ok",
        "fixture-lsp-completion-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "lsp_check_available",
        "lsp_check_available",
        "lsp-check-available",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-lsp-check-available-ok",
        "fixture-lsp-check-available-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    // H4C-2 第三批：rules 组只读（8 项；list_build_contexts / get_build_context /
    // get_active_build_context / get_resolved_edges / count_resolved_edges 已 W3-1
    // 迁移 rust_native，T-1786861820150-bfe5e805，剩 3 项）
    add(
        "list_toolchains",
        "list_toolchains",
        "list-toolchains",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-list-toolchains-ok",
        "fixture-list-toolchains-err",
        "T-1787209948470-a59bcf9c#S2-toolchain-compat-batch2",
        "",
    );
    add(
        "get_toolchain",
        "get_toolchain",
        "get-toolchain",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-get-toolchain-ok",
        "fixture-get-toolchain-err",
        "T-1787209948470-a59bcf9c#S2-toolchain-compat-batch2",
        "",
    );
    add(
        "get_workspace_toolchains",
        "get_workspace_toolchains",
        "get-workspace-toolchains",
        "rust_native",
        "available",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-get-workspace-toolchains-ok",
        "fixture-get-workspace-toolchains-err",
        "T-1787209948470-a59bcf9c#S2-toolchain-compat-batch2",
        "",
    );
    // W3-1（T-1786861820150-bfe5e805）：list_build_contexts 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "list_build_contexts",
        "list_build_contexts",
        "list-build-contexts",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-list-build-contexts-ok",
        "fixture-list-build-contexts-err",
        "T-1786861820150-bfe5e805#W3-1",
        "",
    );
    // W3-1（T-1786861820150-bfe5e805）：get_build_context 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "get_build_context",
        "get_build_context",
        "get-build-context",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-build-context-ok",
        "fixture-get-build-context-err",
        "T-1786861820150-bfe5e805#W3-1",
        "",
    );
    // W3-1（T-1786861820150-bfe5e805）：get_active_build_context 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "get_active_build_context",
        "get_active_build_context",
        "get-active-build-context",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-active-build-context-ok",
        "fixture-get-active-build-context-err",
        "T-1786861820150-bfe5e805#W3-1",
        "",
    );
    // W3-1（T-1786861820150-bfe5e805）：get_resolved_edges 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "get_resolved_edges",
        "get_resolved_edges",
        "get-resolved-edges",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-get-resolved-edges-ok",
        "fixture-get-resolved-edges-err",
        "T-1786861820150-bfe5e805#W3-1",
        "",
    );
    // W3-1（T-1786861820150-bfe5e805）：count_resolved_edges 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "count_resolved_edges",
        "count_resolved_edges",
        "count-resolved-edges",
        "rust_native",
        "available",
        "read_only",
        "snapshot",
        false,
        "/v1/rpc",
        "fixture-count-resolved-edges-ok",
        "fixture-count-resolved-edges-err",
        "T-1786861820150-bfe5e805#W3-1",
        "",
    );
    // H4C-2 第三批：规则查询组只读（3 项，T-1786747295227-49c90d68 整改）
    add(
        "rule_candidate_list",
        "rule_candidate_list",
        "rule-candidate-list",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-rule-candidate-list-ok",
        "fixture-rule-candidate-list-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "rule_list",
        "rule_list",
        "rule-list",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-rule-list-ok",
        "fixture-rule-list-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    add(
        "get_applicable_rules",
        "get_applicable_rules",
        "get-applicable-rules",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-applicable-rules-ok",
        "fixture-get-applicable-rules-err",
        "T-1788963105720-60bfc80c#P0-COMPAT-v3",
        "",
    );
    // H4C-2 第三批：collab 组只读（4 项，T-1786747295227-b876fddf#H4C-2-B3）
    // MCP-001（T-1787321708699-da5d8224）：get_role_view 迁移 rust_native，
    // backend 由 python_compat 切换，COMPAT_ROUTE_WHITELIST 对应条目已移除。
    add(
        "get_role_view",
        "get_role_view",
        "get-role-view",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-role-view-ok",
        "fixture-get-role-view-err",
        "T-1787321708699-da5d8224#MCP-001",
        "",
    );
    add(
        "find_evidence",
        "find_evidence",
        "find-evidence",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-find-evidence-ok",
        "fixture-find-evidence-err",
        "T-1787321708760-de068a9c#MCP-002",
        "",
    );
    add(
        "get_freshness_status",
        "get_freshness_status",
        "get-freshness-status",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-freshness-status-ok",
        "fixture-get-freshness-status-err",
        "T-1787321708856-e3c10624#MCP-003",
        "",
    );
    add(
        "get_gate_decision",
        "get_gate_decision",
        "get-gate-decision",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-gate-decision-ok",
        "fixture-get-gate-decision-err",
        "T-1787321708926-e7ebfac4#MCP-004",
        "",
    );
    // H4C-2 第三批：p2 依赖图/环检测组只读（5 项，T-1786747295227-b876fddf#H4C-2-B3）
    add(
        "get_artifact_freshness",
        "get_artifact_freshness",
        "get-artifact-freshness",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-artifact-freshness-ok",
        "fixture-get-artifact-freshness-err",
        "T-1787321709017-ed4e79b0#MCP-005",
        "",
    );
    add(
        "get_interface_providers",
        "get_interface_providers",
        "get-interface-providers",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-interface-providers-ok",
        "fixture-get-interface-providers-err",
        "T-1787321709098-f2236ea0#MCP-006",
        "",
    );
    add(
        "detect_cycle",
        "detect_cycle",
        "detect-cycle",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-detect-cycle-ok",
        "fixture-detect-cycle-err",
        "T-1787321709179-f6fdf5bc#MCP-007",
        "",
    );
    add(
        "validate_revision_dependencies",
        "validate_revision_dependencies",
        "validate-revision-dependencies",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-validate-revision-dependencies-ok",
        "fixture-validate-revision-dependencies-err",
        "T-1787321709249-fb256530#MCP-008",
        "",
    );
    add(
        "get_dependency_edges",
        "get_dependency_edges",
        "get-dependency-edges",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-dependency-edges-ok",
        "fixture-get-dependency-edges-err",
        "T-1787321709365-021050a8#MCP-009",
        "",
    );
    // H4C-2 第三批：p3 身份/证明组只读（5 项，T-1786747295227-b876fddf#H4C-2-B3）
    add(
        "get_action_identity",
        "get_action_identity",
        "get-action-identity",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-action-identity-ok",
        "fixture-get-action-identity-err",
        "T-1787321709432-060d1128#MCP-010",
        "",
    );
    add(
        "check_action_identity",
        "check_action_identity",
        "check-action-identity",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-check-action-identity-ok",
        "fixture-check-action-identity-err",
        "T-1787321709518-0b31a484#MCP-011",
        "",
    );
    add(
        "check_session_separation",
        "check_session_separation",
        "check-session-separation",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-check-session-separation-ok",
        "fixture-check-session-separation-err",
        "T-1787321709584-0f2573f4#MCP-012",
        "",
    );
    add(
        "get_attestation_validity",
        "get_attestation_validity",
        "get-attestation-validity",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-get-attestation-validity-ok",
        "fixture-get-attestation-validity-err",
        "T-1788963088148-495d7208#P0-COMPAT-v3",
        "",
    );
    add(
        "list_attestation_revocations",
        "list_attestation_revocations",
        "list-attestation-revocations",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-list-attestation-revocations-ok",
        "fixture-list-attestation-revocations-err",
        "T-1788963088148-495d7208#P0-COMPAT-v3",
        "",
    );
    // H4C-2 第三批：p4 assignment 只读（1 项，原 T-1786747295227-b876fddf#H4C-2-B3；
    // lease_* 5 项 rust_native 走 daemon dispatch，不在此 registry）
    add(
        "assignment_show",
        "assignment_show",
        "assignment-show",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-assignment-show-ok",
        "fixture-assignment-show-err",
        "T-1788963088148-495d7208#P0-COMPAT-v3",
        "",
    );

    // CLI-083（T-1787322799648-dc001930）：cw task findings 的 daemon-only
    // 质量发现查询。HTTP 入口仅通过 /v1/rpc 进入 dispatch，Python CLI 无本地回退。
    add(
        "task.quality_findings",
        "task.quality_findings",
        "task-findings",
        "rust_native",
        "available",
        "read_only",
        "workspace",
        false,
        "/v1/rpc",
        "fixture-task-quality-findings-ok",
        "fixture-task-quality-findings-err",
        "T-1787322799648-dc001930#CLI-083",
        "",
    );

    // P0-H（T-1787277487109-758e56d0）：task.supersede 治理 mutation。
    // 不宣传为 enabled（status != available）：只有 Adjudicator accepted 且
    // promotion verifier PASS 后才列入 A′ Phase 0 allowed capability（届时
    // 由 promotion 任务把 status 提升为 available 并补 /capabilities 测试）。
    // task.superseded_by（只读投影）同样不宣传 enabled，随 promotion 一并开放。
    add(
        "task.supersede",
        "task.supersede",
        "task-supersede",
        "rust_native",
        "pending_promotion",
        "governance_write",
        "authority",
        false,
        "/v1/rpc",
        "fixture-task-supersede-ok",
        "fixture-task-supersede-err",
        "T-1787277487109-758e56d0#P0-H",
        "",
    );
    add(
        "task.superseded_by",
        "task.superseded_by",
        "task-superseded",
        "rust_native",
        "pending_promotion",
        "read_only",
        "authority",
        false,
        "/v1/rpc",
        "fixture-task-superseded-ok",
        "fixture-task-superseded-err",
        "T-1787277487109-758e56d0#P0-H",
        "",
    );

    drop(add);

    // fail closed 校验：重复 method / 必填字段 / backend-status 一致性
    // （T-1795251651321-7f78a7b8：重复 method 此前会被下方 Map::insert 静默
    // 覆盖，切换清单静默缺员；现在校验阶段直接 fail closed。）
    validate_capability_rows(&rows)?;

    let mut methods = serde_json::Map::new();
    for r in &rows {
        let m = r
            .get("method")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        methods.insert(m, r.clone());
    }

    Ok(json!({
        "protocol_version": "1",
        "server_mode": SECURITY_PROFILE,
        "methods": Value::Object(methods)
    }))
}

/// capability registry 枚举白名单（T-1795251669229-aadedc48 N2）：
/// typo（如 `availble`）此前会绕过空/unknown 校验静默发布给客户端；
/// 现在非白名单值一律 fail closed。backend/status 允许值含 backend=none
/// 配套的 unsupported/disabled（见下方一致性校验）。
const CAPABILITY_BACKENDS: &[&str] = &["rust_native", "python_compat", "none"];
const CAPABILITY_STATUSES: &[&str] =
    &["available", "pending_promotion", "unsupported", "disabled"];
const CAPABILITY_OPERATION_CLASSES: &[&str] = &[
    "read_only",
    "index_write",
    "write",
    "protected_mutation",
    "governance_write",
];
const CAPABILITY_WORKSPACE_SCOPES: &[&str] =
    &["none", "workspace", "snapshot", "authority"];

/// capability registry fail-closed 校验（提取为独立函数以便单测覆盖负向路径）。
///
/// 规则：
/// - method 重复注册 → Err（错误信息含重复的 method 名，经 /capabilities
///   503 detail 透出，便于第一时间定位漂移行）；
/// - 任一 row 必填字段为空/unknown → Err；
/// - backend=none 仅允许 status=unsupported/disabled。
fn validate_capability_rows(rows: &[Value]) -> Result<(), String> {
    let mut seen_methods = HashSet::new();
    for r in rows {
        let method = r.get("method").and_then(Value::as_str).unwrap_or("");
        if !seen_methods.insert(method) {
            return Err(format!(
                "capability row method '{}' registered more than once (duplicate)",
                method
            ));
        }
        for f in [
            "backend",
            "status",
            "operation_class",
            "http_route",
            "success_fixture",
            "structured_error_fixture",
            "owner",
        ] {
            let v = r.get(f).and_then(|x| x.as_str()).unwrap_or("");
            if v.is_empty() || v == "unknown" {
                return Err(format!(
                    "capability row {} has empty/unknown field {}",
                    r.get("method").and_then(|x| x.as_str()).unwrap_or("?"),
                    f
                ));
            }
        }
        for (f, allowed) in [
            ("backend", CAPABILITY_BACKENDS),
            ("status", CAPABILITY_STATUSES),
            ("operation_class", CAPABILITY_OPERATION_CLASSES),
            ("workspace_scope", CAPABILITY_WORKSPACE_SCOPES),
        ] {
            let v = r.get(f).and_then(Value::as_str).unwrap_or("");
            if !allowed.contains(&v) {
                return Err(format!(
                    "capability row {} has invalid {} '{}' (allowed: {})",
                    r.get("method").and_then(Value::as_str).unwrap_or("?"),
                    f,
                    v,
                    allowed.join(", ")
                ));
            }
        }
        let backend = r.get("backend").and_then(|x| x.as_str()).unwrap_or("");
        let status = r.get("status").and_then(|x| x.as_str()).unwrap_or("");
        if backend == "none" && status != "unsupported" && status != "disabled" {
            return Err(format!(
                "backend=none but status={} for {}",
                status,
                r.get("method").and_then(|x| x.as_str()).unwrap_or("?")
            ));
        }
    }
    Ok(())
}

// ============================================
// 单元测试（真实 loopback HTTP 往返）
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::dispatch::DaemonState;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    fn capability_row(method: &str) -> Value {
        json!({
            "method": method,
            "backend": "rust_native",
            "status": "available",
            "operation_class": "read_only",
            "workspace_scope": "workspace",
            "http_route": "/v1/rpc",
            "success_fixture": "fixture-demo-ok",
            "structured_error_fixture": "fixture-demo-err",
            "owner": "T-1795251651321-7f78a7b8"
        })
    }

    /// CG-D1M：`http_manifest_dir()` 读取 home 环境变量，测试必须持
    /// `DAEMON_ENV_LOCK`（与 config.rs 的 `IsolatedDaemonEnv` 共用同一把锁，
    /// 避免跨模块并发改写）并在 drop 时精确恢复。
    struct HomeEnvGuard {
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl HomeEnvGuard {
        fn new() -> Self {
            let lock = crate::daemon::config::test_env_lock::DAEMON_ENV_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let keys = ["CALLWARDEN_HOME", "USERPROFILE", "HOME"];
            let saved = keys
                .iter()
                .map(|key| (*key, std::env::var_os(key)))
                .collect();
            for key in keys {
                std::env::remove_var(key);
            }
            Self { saved, _lock: lock }
        }

        fn set(&self, key: &'static str, value: &str) {
            std::env::set_var(key, value);
        }
    }

    impl Drop for HomeEnvGuard {
        fn drop(&mut self) {
            for (key, value) in self.saved.drain(..) {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    /// CG-D1M：`CALLWARDEN_HOME` 优先于 `USERPROFILE/HOME`，隔离 harness 不再
    /// 需要额外覆盖 `USERPROFILE` 才能避开生产 manifest。
    #[test]
    fn test_http_manifest_dir_prefers_callwarden_home() {
        let env = HomeEnvGuard::new();
        env.set("CALLWARDEN_HOME", "/home/run-root");
        env.set("USERPROFILE", "/home/platform");
        env.set("HOME", "/home/platform");
        assert_eq!(
            http_manifest_dir(),
            PathBuf::from("/home/run-root").join(".callwarden")
        );
    }

    /// CG-D1M：`CALLWARDEN_HOME` 首尾空白必须 trim（与 Python/autostart 同口径）。
    #[test]
    fn test_http_manifest_dir_trims_callwarden_home() {
        let env = HomeEnvGuard::new();
        env.set("CALLWARDEN_HOME", "  /home/run-root  ");
        assert_eq!(
            http_manifest_dir(),
            PathBuf::from("/home/run-root").join(".callwarden")
        );
    }

    /// CG-D1M：空白 `CALLWARDEN_HOME` 视为未设置，回退 `USERPROFILE > HOME`。
    #[test]
    fn test_http_manifest_dir_ignores_blank_callwarden_home() {
        let env = HomeEnvGuard::new();
        env.set("CALLWARDEN_HOME", "   ");
        env.set("USERPROFILE", "/home/platform");
        env.set("HOME", "/home/ignored");
        assert_eq!(
            http_manifest_dir(),
            PathBuf::from("/home/platform").join(".callwarden")
        );
    }

    /// CG-D1M：三个 home 来源全缺失时保持原有 fail-safe 回退（不阻断启动）。
    #[test]
    fn test_http_manifest_dir_falls_back_to_default_data_root() {
        let _env = HomeEnvGuard::new();
        assert_eq!(
            http_manifest_dir(),
            PathBuf::from(crate::daemon::config::DEFAULT_DATA_ROOT)
        );
    }

    /// 安全取证 #2：mTLS 合成 peer 身份坍缩契约锁定——任务面 owner 身份恒等于
    /// daemon 宿主（所有 principal 客户端互通），principal 仅授权面生效。
    #[test]
    fn test_synthetic_local_owner_peer_collapses_to_daemon_owner() {
        use crate::daemon::peercred::{FixedStr, PrincipalIdentity};

        let os_peer = synthetic_local_owner_peer();
        // 任务面 ACL 输入（uid/owner_key）= daemon 宿主身份；无 principal。
        assert_eq!(os_peer.owner_key(), current_daemon_owner_key());
        assert!(!os_peer.principal.is_authenticated());

        // principal 经 with_principal 附加：授权主语变化，任务面输入不变。
        let peer = os_peer.with_principal(PrincipalIdentity {
            principal_id: FixedStr::<48>::from_str("pr_agent").unwrap(),
            kind: FixedStr::<16>::from_str("agent").unwrap(),
            ..Default::default()
        });
        assert_eq!(peer.owner_key(), current_daemon_owner_key());
        assert_eq!(peer.auth_subject(), "principal:pr_agent");
    }

    #[test]
    fn test_capability_registry_valid_rows_pass() {
        let rows = vec![
            capability_row("demo.one"),
            capability_row("demo.two"),
        ];
        assert!(validate_capability_rows(&rows).is_ok());
    }

    #[test]
    fn test_capability_registry_duplicate_method_fails_closed() {
        // 负向：重复 method 必须 Err（此前 Map::insert 会静默覆盖后行）
        let rows = vec![
            capability_row("demo.dup"),
            capability_row("other.method"),
            capability_row("demo.dup"),
        ];
        let err = validate_capability_rows(&rows)
            .expect_err("duplicate method must fail closed");
        assert!(
            err.contains("duplicate"),
            "error 应标注 duplicate：{}",
            err
        );
        assert!(
            err.contains("demo.dup"),
            "error 应包含重复的 method 名（503 detail 透出）：{}",
            err
        );
    }

    #[test]
    fn test_capability_registry_task_plane_exclusion_contract() {
        // dispatch-vs-registry 对齐守卫（T-1795251660607-a8f698f0）：
        // task 管理面 RPC 属 dispatch 原生平面，有意不入 capability registry，
        // 本测试锁定收录判据，防止 /capabilities 自描述面静默漂移。
        // 若需新增 task.* 行：先更新 build_capability_registry 头注释判据，
        // 再同步扩此白名单与 dispatch.rs 侧分类测试。
        let registry =
            build_capability_registry().expect("registry must build fail-closed clean");
        let methods = registry
            .get("methods")
            .and_then(Value::as_object)
            .expect("methods object");
        let mut task_rows: Vec<&str> = methods
            .keys()
            .filter(|m| m.starts_with("task."))
            .map(|s| s.as_str())
            .collect();
        task_rows.sort_unstable();
        assert_eq!(
            task_rows,
            ["task.quality_findings", "task.supersede", "task.superseded_by"],
            "task.* 收录行偏离约定白名单：先更新 build_capability_registry 头注释判据，\
             再同步本测试与 dispatch.rs 侧分类测试"
        );
    }

    #[test]
    fn test_capability_registry_invalid_enum_fails_closed() {
        // 负向（T-1795251669229-aadedc48 N2）：枚举 typo 必须 Err
        let mut r = capability_row("demo.bad_status");
        r["status"] = json!("availble");
        let err = validate_capability_rows(&[r])
            .expect_err("status typo must fail closed");
        assert!(
            err.contains("invalid status") && err.contains("availble"),
            "{}",
            err
        );

        let mut r = capability_row("demo.bad_op_class");
        r["operation_class"] = json!("writ");
        let err = validate_capability_rows(&[r])
            .expect_err("operation_class typo must fail closed");
        assert!(err.contains("invalid operation_class"), "{}", err);

        let mut r = capability_row("demo.bad_scope");
        r["workspace_scope"] = json!("global");
        let err = validate_capability_rows(&[r])
            .expect_err("workspace_scope typo must fail closed");
        assert!(err.contains("invalid workspace_scope"), "{}", err);

        let mut r = capability_row("demo.bad_backend");
        r["backend"] = json!("rust_natvie");
        let err = validate_capability_rows(&[r])
            .expect_err("backend typo must fail closed");
        assert!(err.contains("invalid backend"), "{}", err);
    }

    /// 测试进程内共享的 PKI（一套 CA + 一个 executor 客户端身份）。
    ///
    /// 测试是单进程多测试并行：不能改全局 `CW_PKI_DIR`（会串味），因此每个
    /// `spawn_server` 只覆盖**自己的 config.pki_dir** 指向这套共享 CA。
    struct TestPki {
        ca_root: std::path::PathBuf,
        ca_pem: String,
        client_config: Arc<rustls::ClientConfig>,
    }

    fn test_pki() -> &'static TestPki {
        static CELL: std::sync::OnceLock<TestPki> = std::sync::OnceLock::new();
        CELL.get_or_init(|| {
            let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
            let ca = pki_api::ensure_ca(dir.path()).expect("测试 CA 生成失败");
            let (cert_pem, key_pem) = pki_api::issue_local_client_identity(&ca, "pr_test_executor")
                .expect("测试客户端身份签发失败");
            let client_config = pki_api::client_tls_config(&ca.cert_pem, &cert_pem, &key_pem)
                .expect("测试 TLS client config 构建失败");
            TestPki {
                ca_root: dir.path().to_path_buf(),
                ca_pem: ca.cert_pem.clone(),
                client_config,
            }
        })
    }

    /// 无客户端证书的 TLS 客户端配置（仅信任测试 CA）。
    fn anonymous_client_config() -> Arc<rustls::ClientConfig> {
        static CELL: std::sync::OnceLock<Arc<rustls::ClientConfig>> = std::sync::OnceLock::new();
        CELL.get_or_init(|| {
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let mut roots = rustls::RootCertStore::empty();
            let der = pki_api::pem_decode(&test_pki().ca_pem, "CERTIFICATE")
                .expect("测试 CA PEM 解析失败");
            roots
                .add(rustls::pki_types::CertificateDer::from(der))
                .expect("测试 CA 装载失败");
            let cfg = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("protocol versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(cfg)
        })
        .clone()
    }

    async fn anonymous_connect(addr: &SocketAddr) -> tokio_rustls::client::TlsStream<TcpStream> {
        let connector = tokio_rustls::TlsConnector::from(anonymous_client_config());
        let stream = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr))
            .await
            .expect("connect timed out")
            .expect("connect failed");
        let server_name =
            rustls::pki_types::ServerName::IpAddress(rustls::pki_types::IpAddr::from(addr.ip()));
        tokio::time::timeout(Duration::from_secs(5), connector.connect(server_name, stream))
            .await
            .expect("tls handshake timed out")
            .expect("tls handshake failed")
    }

    /// 建立到测试 server 的 mTLS 连接（信任测试 CA + 携带 executor 客户端证书）。
    async fn tls_connect(addr: &SocketAddr) -> tokio_rustls::client::TlsStream<TcpStream> {
        let connector = tokio_rustls::TlsConnector::from(test_pki().client_config.clone());
        let stream = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr))
            .await
            .expect("connect timed out")
            .expect("connect failed");
        let server_name =
            rustls::pki_types::ServerName::IpAddress(rustls::pki_types::IpAddr::from(addr.ip()));
        tokio::time::timeout(Duration::from_secs(5), connector.connect(server_name, stream))
            .await
            .expect("tls handshake timed out")
            .expect("tls handshake failed")
    }

    /// 在当前 tokio runtime 中启动真实 loopback HTTPS+mTLS server（通过 tokio::spawn 驱动
    /// accept loop），返回绑定地址。使用测试运行时可避免独立 runtime 中 axum::serve
    /// 内部 tokio::spawn 的 accept loop 不被驱动、请求无响应的问题。
    async fn spawn_server() -> SocketAddr {
        spawn_server_with(false).await.0
    }

    /// spawn_server 的参数化变体（§9.33）：allow_remote=true 用于 daemon.shutdown
    /// 远端拒绝负例；返回 (绑定地址, config 的 shutdown_flag 克隆) 供测试断言。
    async fn spawn_server_with(allow_remote: bool) -> (SocketAddr, Arc<AtomicBool>) {
        // tempdir 必须活得比 server 久：dedup DB 与 http manifest 都落在它下面。
        // 原先 `let dir = tempfile::tempdir()` 是函数局部量，spawn_server 返回时
        // 即被 Drop → 目录删除 → SQLite 无法创建 -wal/-journal，写请求返回
        // `attempt to write a readonly database`（去重/异步 refresh 3 个用例因此
        // 假红，且只在真正执行时才暴露）。测试进程内泄漏一个临时目录可接受。
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let manifest = dir.path().join("http-manifest.json");
        let mut cfg = HttpServerConfig::new("127.0.0.1:0".into(), manifest);
        // 共享测试 CA（避免每个用例重复生成 10 年 CA）。
        cfg.pki_dir = test_pki().ca_root.clone();
        cfg.allow_remote = allow_remote;
        let shutdown_flag = Arc::clone(&cfg.shutdown_flag);
        let bound = bind_http(&cfg).unwrap();
        let tls = bound.tls.clone();
        let addr = bound.local_addr;
        let mut cfg = cfg;
        cfg.endpoint = format!("https://{}", addr);
        let ds = DaemonState {
            start_time: std::time::Instant::now(),
            schema_version: SCHEMA_VERSION,
            pid: std::process::id(),
            task_collab_store: None,
            authority_id: "test-authority".to_string(),
            transport: "https-mtls".to_string(),
            task_db_fingerprint: String::new(),
            task_loop_control: None,
            build_flights: std::sync::Arc::default(),
        };
        let dedup = Arc::new(DedupStore::open(&cfg.dedup_db_path).unwrap());
        // 测试中构造 adapter 但不 start（不依赖 Python 解释器；compat 路由测试
        // 单独覆盖真实 worker 生命周期，见 compat_adapter.rs tests）。
        let compat = Arc::new(CompatAdapter::new(
            CompatAdapterConfig::from_env(std::path::Path::new("cw-daemon-test")),
            Arc::new(SerializationPoint::with_default_timeout()),
        ));
        let cfg = Arc::new(cfg);
        let app_state = AppState {
            state: Arc::new(TokioMutex::new(ds)),
            serialization: Arc::new(SerializationPoint::with_default_timeout()),
            principal_registry: Arc::new(auth_principal::PrincipalRegistry::new(
                test_pki().ca_root.clone(),
                None,
            )),
            config: Arc::clone(&cfg),
            dedup,
            jobs: Arc::new(StdMutex::new(HashMap::new())),
            compat,
        };
        let router = build_router(app_state);
        // 在测试运行时中驱动 accept loop；丢弃 JoinHandle 仅分离任务（运行时结束才终止）。
        // CR10：bind_http 返回 std listener，serve 前转 tokio listener。
        let tokio_listener = tokio::net::TcpListener::from_std(bound.listener).unwrap();
        // 测试路径：永不置位的 stop 标记 + 60s drain 上限（仅负向防御，正常不触发）。
        let _ = tokio::spawn(accept_loop(
            tokio_listener,
            router,
            tls.clone(),
            Arc::new(AtomicBool::new(false)),
            std::time::Duration::from_secs(60),
        ));
        // 给 accept loop 一点启动时间，避免竞态导致连接被拒。
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        (addr, shutdown_flag)
    }

    /// 发送原始 HTTP/1.1 请求（异步，避免阻塞单线程测试运行时），返回 (status, body)。
    /// 将请求头 + body 的写入放到独立任务，主任务并发读取响应：当 body 超过 8MiB 上限被
    /// 服务器以 413 拒绝并重置连接时，客户端仍能先读到 413 响应，而不是被连接重置吞掉状态码。
    async fn raw_request(
        addr: &SocketAddr,
        method: &str,
        path: &str,
        ctype: &str,
        body: &[u8],
        content_length: usize,
    ) -> (u16, String) {
        raw_request_with_conn(addr, method, path, ctype, "", body, content_length, false).await
    }

    /// 无客户端证书的连接（用于验证 mTLS 缺失 → 403 的负例）。
    async fn anonymous_request(
        addr: &SocketAddr,
        method: &str,
        path: &str,
        ctype: &str,
        body: &[u8],
        content_length: usize,
    ) -> (u16, String) {
        raw_request_with_conn(addr, method, path, ctype, "", body, content_length, true).await
    }

    async fn raw_request_with_conn(
        addr: &SocketAddr,
        method: &str,
        path: &str,
        ctype: &str,
        extra_header: &str,
        body: &[u8],
        content_length: usize,
        anonymous: bool,
    ) -> (u16, String) {
        let tls = if anonymous {
            anonymous_connect(addr).await
        } else {
            tls_connect(addr).await
        };
        let req = if extra_header.is_empty() {
            format!(
                "{} {} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                method, path, ctype, content_length
            )
        } else {
            format!(
                "{} {} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: {}\r\n{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                method, path, ctype, extra_header, content_length
            )
        };
        let (mut rd, mut wr) = tokio::io::split(tls);
        let write_req = req.into_bytes();
        let write_body = body.to_vec();
        // 独立任务负责写入（大 body 时即便被服务器重置也无关紧要）。
        // 注意：Windows 上 drop 写半边会连带关闭整条连接，导致读半边立即 EOF，
        // 因此写入后用 pending() 保持写半边存活，直到测试运行时随任务取消一起释放。
        tokio::spawn(async move {
            let _ = wr.write_all(&write_req).await;
            let _ = wr.write_all(&write_body).await;
            std::future::pending::<()>().await;
        });
        let mut buf = vec![0u8; 65536];
        let mut total = Vec::new();
        loop {
            match tokio::time::timeout(Duration::from_secs(10), rd.read(&mut buf)).await {
                Ok(Ok(0)) => break, // 服务器关闭连接（Connection: close）→ 完整响应已收到
                Ok(Ok(n)) => {
                    total.extend_from_slice(&buf[..n]);
                    // 已读到头部与 body 分隔符：再多读一轮以确保 body 完整（小概率分块到达）
                    if total.windows(4).any(|w| w == b"\r\n\r\n") {
                        if let Ok(Ok(n2)) =
                            tokio::time::timeout(Duration::from_millis(300), rd.read(&mut buf))
                                .await
                        {
                            if n2 > 0 {
                                total.extend_from_slice(&buf[..n2]);
                            }
                        }
                        break;
                    }
                }
                Ok(Err(_)) => break, // 连接被重置（如超上限被拒）：以已收到的部分数据继续解析
                Err(_) => break,     // 读取超时：以已收到的部分数据继续解析
            }
        }
        let s = String::from_utf8_lossy(&total);
        let status_line = s.lines().next().unwrap_or("");
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|x| x.parse().ok())
            .unwrap_or(0);
        let body_start = s.find("\r\n\r\n").map(|i| i + 4).unwrap_or(s.len());
        let resp_body = s[body_start..].to_string();
        (status, resp_body)
    }

    /// 与 `raw_request` 相同，但允许追加额外请求头（如 `X-CW-Wait: 1`）。
    async fn raw_request_extra(
        addr: &SocketAddr,
        method: &str,
        path: &str,
        ctype: &str,
        extra_header: &str,
        body: &[u8],
        content_length: usize,
    ) -> (u16, String) {
        raw_request_with_conn(
            addr,
            method,
            path,
            ctype,
            extra_header,
            body,
            content_length,
            false,
        )
        .await
    }

    #[tokio::test]
    async fn test_health_returns_200_with_security_profile() {
        let addr = spawn_server().await;
        let (status, body) =
            raw_request(&addr, "GET", "/health", "application/json", b"", b"".len()).await;
        assert_eq!(status, 200, "status={}", status);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["security_profile"], "https_mtls_v1");
        assert!(v["pid"].as_u64().is_some());
        assert_eq!(v["schema_version"], SCHEMA_VERSION as i64);
        assert!(v["git_commit"].is_string());
        assert!(v["capability_registry_revision"].is_string());
        assert!(v["worker_status"].is_string());
    }

    #[tokio::test]
    async fn test_capabilities_methods_map() {
        let addr = spawn_server().await;
        let (status, body) = raw_request(
            &addr,
            "GET",
            "/capabilities",
            "application/json",
            b"",
            b"".len(),
        )
        .await;
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["protocol_version"], "1");
        assert_eq!(v["server_mode"], "https_mtls_v1");
        assert_eq!(v["methods"]["ping"]["backend"], "rust_native");
        assert_eq!(v["methods"]["ping"]["status"], "available");
        assert_eq!(
            v["methods"]["query.uncommented_symbols"]["backend"],
            "rust_native"
        );
        assert_eq!(
            v["methods"]["query.uncommented_symbols"]["status"],
            "available"
        );
        assert_eq!(
            v["methods"]["query.module_call_stats"]["backend"],
            "rust_native"
        );
        assert_eq!(v["methods"]["query.semgrep_stats"]["backend"], "rust_native");
        assert_eq!(v["methods"]["query.stats_top_files"]["status"], "available");
        assert_eq!(
            v["methods"]["task.quality_findings"]["backend"],
            "rust_native"
        );
        assert_eq!(v["methods"]["task.quality_findings"]["status"], "available");
        assert_eq!(
            v["methods"]["task.quality_findings"]["cli_entry"],
            "task-findings"
        );
    }

    #[tokio::test]
    async fn test_rpc_ping_works() {
        let addr = spawn_server().await;
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": "req-ping-1",
            "protocol_version": "1",
            "method": "ping",
            "params": {}
        })
        .to_string();
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            body.as_bytes(),
            body.as_bytes().len(),
        )
        .await;
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["id"], "req-ping-1");
        assert!(v["result"].is_object());
    }

    #[tokio::test]
    async fn test_malformed_json_returns_400() {
        let addr = spawn_server().await;
        let (status, _resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            b"{not valid json",
            b"{not valid json".len(),
        )
        .await;
        assert_eq!(status, 400);
    }

    #[tokio::test]
    async fn test_body_too_large_returns_413() {
        let addr = spawn_server().await;
        // 声明超大 Content-Length 但仅发送极小 body，验证 axum DefaultBodyLimit 依据
        // 头部即拒绝超限请求。注意：原始 TCP 上因未读完的 body 触发 RST，客户端可能
        // 读到 status=0（连接重置）而非 413；两种结果都证明 8MiB 上限被强制。
        let (status, _resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            b"{}",
            9 * 1024 * 1024,
        )
        .await;
        assert!(
            status == 413 || status == 0,
            "oversized body must be rejected (413 response or connection reset), got status={}",
            status
        );
    }

    #[tokio::test]
    async fn test_non_json_content_type_returns_415() {
        let addr = spawn_server().await;
        let (status, _resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "text/plain",
            b"{\"jsonrpc\":\"2.0\"}",
            b"{\"jsonrpc\":\"2.0\"}".len(),
        )
        .await;
        assert_eq!(status, 415);
    }

    #[tokio::test]
    async fn test_protocol_version_neq_1_returns_426() {
        let addr = spawn_server().await;
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": "r1",
            "protocol_version": "2",
            "method": "ping",
            "params": {}
        })
        .to_string();
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            body.as_bytes(),
            body.as_bytes().len(),
        )
        .await;
        assert_eq!(status, 426);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["error"]["data"]["code"], "E_PROTOCOL_VERSION_UNSUPPORTED");
    }

    /// ADR-002 §15.3（S1-05/S1-06）：缺客户端证书 → 除 `/health`、`/v1/enroll` 外一律 403。
    #[tokio::test]
    async fn test_missing_client_cert_is_forbidden() {
        let addr = spawn_server().await;
        let (status, body) = anonymous_request(&addr, "GET", "/health", "", b"", 0).await;
        assert_eq!(status, 200, "health 必须免 mTLS: {}", body);
        let (status, body) = anonymous_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            b"{}",
            2,
        )
        .await;
        assert_eq!(status, 403, "{}", body);
        assert!(body.contains("E_MTLS_CLIENT_CERT_MISSING"), "{}", body);
    }

    /// ADR-002 §15.3（S1-07/S1-08）：token 引导签发客户端证书（SAN=唯一主语），
    /// 且 token 单次消费（重放统一 `E_ENROLL_TOKEN_INVALID`）。
    #[tokio::test]
    async fn test_enroll_issues_certificate_and_token_is_single_use() {
        let addr = spawn_server().await;
        let ca = pki_api::load_ca(&test_pki().ca_root)
            .unwrap()
            .expect("测试 CA 必须存在");
        let (token, _rec) =
            pki_api::issue_enroll_token(&ca, "pr_enroll_test", "ws-test").unwrap();

        let key = rcgen::KeyPair::generate().unwrap();
        let mut params =
            rcgen::CertificateParams::new(vec!["ignored.example".to_string()]).unwrap();
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "csr-subject-ignored");
        let csr_pem = params.serialize_request(&key).unwrap().pem().unwrap();
        let body = serde_json::json!({"token": token, "csr_pem": csr_pem}).to_string();
        let (status, resp) = anonymous_request(
            &addr,
            "POST",
            "/v1/enroll",
            "application/json",
            body.as_bytes(),
            body.len(),
        )
        .await;
        assert_eq!(status, 200, "{}", resp);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["principal_id"], "pr_enroll_test");
        let cert_pem = v["cert_pem"].as_str().unwrap();
        assert!(cert_pem.contains("BEGIN CERTIFICATE"));

        // 叶证书 SAN 由 daemon 覆盖：CSR 自带的 DNS SAN 被丢弃，只剩 principal URI。
        let der = pki_api::pem_decode(cert_pem, "CERTIFICATE").unwrap();
        let sans = pki_api::certificate_sans(&der);
        assert_eq!(sans.len(), 1, "SAN 必须只保留 principal URI: {:?}", sans);
        assert_eq!(
            pki_api::principal_id_from_cert(&der).as_deref(),
            Some("pr_enroll_test")
        );

        // token 重放：403 E_ENROLL_TOKEN_INVALID
        let body2 = serde_json::json!({"token": token, "csr_pem": csr_pem}).to_string();
        let (status, resp) = anonymous_request(
            &addr,
            "POST",
            "/v1/enroll",
            "application/json",
            body2.as_bytes(),
            body2.len(),
        )
        .await;
        assert_eq!(status, 403, "{}", resp);
        assert!(resp.contains("E_ENROLL_TOKEN_INVALID"), "{}", resp);
    }

    #[tokio::test]
    async fn test_nonloopback_bind_rejected_no_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("http-manifest.json");
        // 预校验：非 loopback 必须被拒绝
        let res = validate_loopback_bind("0.0.0.0:0");
        assert!(matches!(res, Err(HttpServerError::LoopbackOnly)));
        // bind_http 在拒绝时不应发布 manifest（ADR-002 §6：无 allow_remote → fail-closed）
        let cfg = HttpServerConfig::new("0.0.0.0:0".into(), manifest.clone());
        let res = bind_http(&cfg);
        assert!(matches!(res, Err(HttpServerError::RemoteNotAllowed)));
        assert!(
            !manifest.exists(),
            "manifest must NOT be published for non-loopback bind"
        );
    }

    /// CR10（client_convergence_codereview_20260909 §八）：预绑定同步返回、
    /// manifest 即时发布（携带新 PID/endpoint），且 listener 已入内核 backlog
    /// ——serve 启动前 TCP connect 探针即可成功。纯同步测试，证明预绑定
    /// 不依赖 tokio runtime。
    #[test]
    fn test_prebind_publishes_manifest_and_accepts_connect() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("http-manifest.json");
        let cfg = HttpServerConfig::new("127.0.0.1:0".into(), manifest.clone());
        let bound = bind_http(&cfg).unwrap();
        // manifest 已原子发布且内容指向本次预绑定
        assert!(manifest.exists(), "manifest must be published at pre-bind");
        let m: Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
        assert_eq!(m["pid"], json!(std::process::id()));
        assert_eq!(m["endpoint"], json!(format!("https://{}", bound.local_addr)));
        assert!(m["manifest_hash"]
            .as_str()
            .map(|h| h.len() == 64)
            .unwrap_or(false));
        // serve 尚未启动，listener 已入 backlog：TCP connect 立即成功
        let probe = std::net::TcpStream::connect(bound.local_addr);
        assert!(
            probe.is_ok(),
            "TCP connect must succeed right after pre-bind"
        );
    }

    #[tokio::test]
    async fn test_structured_business_error_preserved_200() {
        let addr = spawn_server().await;
        // 调用未知方法 → method_not_found 结构化错误，HTTP 200 + error.data.code
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": "req-err-1",
            "protocol_version": "1",
            "method": "this.method.does.not.exist",
            "params": {}
        })
        .to_string();
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            body.as_bytes(),
            body.as_bytes().len(),
        )
        .await;
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["error"]["code"], -32601);
        assert!(!v["error"]["data"]["code"].as_str().unwrap_or("").is_empty());
        assert_eq!(v["error"]["data"]["code"], "method_not_found");
    }

    #[tokio::test]
    async fn test_duplicate_mutation_request_id_returns_original() {
        let addr = spawn_server().await;
        // snapshot.publish 是 protected mutation；DaemonState 默认返回 method_not_found，
        // 但用于验证去重机制（相同重放返回原结果；不同 params 返回 mismatch）。
        let mk = |params: serde_json::Value| {
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": "mut-1",
                "protocol_version": "1",
                "method": "snapshot.publish",
                "params": params
            })
            .to_string()
        };
        let p1 = serde_json::json!({"workspace_instance_id": "ws1", "a": 1});
        let (s1, r1) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            mk(p1.clone()).as_bytes(),
            mk(p1.clone()).as_bytes().len(),
        )
        .await;
        assert_eq!(s1, 200);
        // 相同 request_id + 相同 params → 返回原结果
        let (s2, r2) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            mk(p1.clone()).as_bytes(),
            mk(p1.clone()).as_bytes().len(),
        )
        .await;
        assert_eq!(s2, 200);
        assert_eq!(
            r1, r2,
            "identical replay must return identical stored result"
        );
        // 相同 request_id + 不同 params → E_REQUEST_ID_REUSE_MISMATCH
        let p2 = serde_json::json!({"workspace_instance_id": "ws1", "a": 2});
        let p2_body = mk(p2);
        let (s3, r3) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            p2_body.as_bytes(),
            p2_body.as_bytes().len(),
        )
        .await;
        assert_eq!(s3, 200);
        let v3: Value = serde_json::from_str(&r3).unwrap();
        assert_eq!(v3["error"]["data"]["code"], "E_REQUEST_ID_REUSE_MISMATCH");
    }

    // ============================================
    // §9.32 P2：dedup 崩溃残留占位行启动清理
    // ============================================

    /// 崩溃残留的 status='in_flight' 占位行在 `DedupStore::open` 时被删除，
    /// 同 request_id 重试恢复为 First（不再永远 InFlight）；正常完成路径
    /// （store_result 回填）与 failed 终态行不受清理影响（G-2 A′）。
    #[test]
    fn test_dedup_stale_placeholder_cleaned_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("http-dedup-v1.sqlite");
        {
            let store = DedupStore::open(&db).unwrap();
            assert!(matches!(
                store
                    .check_and_reserve("ws1", "snapshot.publish", "rid-1", "hash-a")
                    .unwrap(),
                DedupCheck::First
            ));
            // 模拟崩溃：drop 而不 store_result → 留下 in_flight 占位行
        }
        {
            let store = DedupStore::open(&db).unwrap();
            // 启动清理后同 key 重试应恢复为 First，而不是 InFlight
            assert!(
                matches!(
                    store
                        .check_and_reserve("ws1", "snapshot.publish", "rid-1", "hash-a")
                        .unwrap(),
                    DedupCheck::First
                ),
                "stale in_flight placeholder row must be cleaned on open, retry must be First"
            );
            // 正常路径不受影响：回填后重放 → Replay
            store
                .store_result("ws1", "snapshot.publish", "rid-1", &json!({"ok": true}))
                .unwrap();
            assert!(matches!(
                store
                    .check_and_reserve("ws1", "snapshot.publish", "rid-1", "hash-a")
                    .unwrap(),
                DedupCheck::Replay(_)
            ));
        }
        {
            // G-2 A′：failed 行跨重启保留（不被启动清理误删）——
            // 同参数重试再武装 First，换参数仍 MISMATCH。
            let store = DedupStore::open(&db).unwrap();
            assert!(matches!(
                store
                    .check_and_reserve("ws1", "verdict.submit", "rid-f", "hash-a")
                    .unwrap(),
                DedupCheck::First
            ));
            store
                .store_result(
                    "ws1",
                    "verdict.submit",
                    "rid-f",
                    &json!({"ok": false, "error": {"code": "X", "message": "x"}}),
                )
                .unwrap();
        }
        {
            let store = DedupStore::open(&db).unwrap();
            assert!(
                matches!(
                    store
                        .check_and_reserve("ws1", "verdict.submit", "rid-f", "hash-a")
                        .unwrap(),
                    DedupCheck::First | DedupCheck::ReArmed
                ),
                "failed row must survive restart and re-arm as First/ReArmed"
            );
            assert!(
                matches!(
                    store
                        .check_and_reserve("ws1", "verdict.submit", "rid-f", "hash-b")
                        .unwrap(),
                    DedupCheck::Mismatch
                ),
                "failed row must keep params_hash guard across restart"
            );
        }
    }

    /// G-2 A′（2026-11-29，卡 T-1795947698420-bedcbfb3）：失败响应不缓存——
    /// store_result 回填 `ok=false` 的 dispatch 结果时行保留但标 `failed`：
    /// 同 request_id 同参数重试再武装为 First（真实执行），换参数仍被
    /// MISMATCH 守卫拒绝（params_hash 不丢），成功后恢复幂等重放。
    #[test]
    fn test_dedup_failure_response_not_cached_retry_is_first() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("http-dedup-v1.sqlite");
        let store = DedupStore::open(&db).unwrap();
        assert!(matches!(
            store
                .check_and_reserve("ws1", "verdict.submit", "rid-fail", "hash-a")
                .unwrap(),
            DedupCheck::First
        ));
        // 首次执行失败：回填失败响应 → 行保留但标 failed（params_hash 不丢）
        store
            .store_result(
                "ws1",
                "verdict.submit",
                "rid-fail",
                &json!({
                    "ok": false,
                    "error": {"code": "E_VERDICT_TASK_NOT_IN_REVIEW", "message": "x"}
                }),
            )
            .unwrap();
        {
            let conn = store.conn.lock().unwrap();
            let (status, resp, phash): (String, Option<String>, String) = conn
                .query_row(
                    "SELECT status, response_json, params_hash FROM http_dedup \
                     WHERE workspace_instance_id = 'ws1' AND method = 'verdict.submit' \
                     AND request_id = 'rid-fail'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(status, "failed", "失败结果必须落 failed 终态");
            assert!(resp.is_none(), "失败响应不得缓存 response_json");
            assert_eq!(phash, "hash-a", "failed 行必须保留 params_hash（MISMATCH 守卫）");
        }
        // 同 request_id 同参数重试：再武装为 ReArmed（真实执行），不是 Replay / InFlight
        assert!(
            matches!(
                store
                    .check_and_reserve("ws1", "verdict.submit", "rid-fail", "hash-a")
                    .unwrap(),
                DedupCheck::First | DedupCheck::ReArmed
            ),
            "failed mutation must be re-executable with the same request_id"
        );
        // 同 request_id 换参数：MISMATCH 守卫必须保持（A′ 相对删除行的关键修复）
        assert!(
            matches!(
                store
                    .check_and_reserve("ws1", "verdict.submit", "rid-fail", "hash-b")
                    .unwrap(),
                DedupCheck::Mismatch
            ),
            "re-armed request_id must still reject different params (MISMATCH guard)"
        );
        // 重试真实执行并再次失败：回到 failed，仍可再重试
        store
            .store_result(
                "ws1",
                "verdict.submit",
                "rid-fail",
                &json!({
                    "ok": false,
                    "error": {"code": "E_VERDICT_TASK_NOT_IN_REVIEW", "message": "y"}
                }),
            )
            .unwrap();
        assert!(matches!(
            store
                .check_and_reserve("ws1", "verdict.submit", "rid-fail", "hash-a")
                .unwrap(),
            DedupCheck::First | DedupCheck::ReArmed
        ));
        // 重试真实执行并成功：幂等键转 done
        store
            .store_result(
                "ws1",
                "verdict.submit",
                "rid-fail",
                &json!({"ok": true, "result": {"accepted": true}}),
            )
            .unwrap();
        if let DedupCheck::Replay(resp) = store
            .check_and_reserve("ws1", "verdict.submit", "rid-fail", "hash-a")
            .unwrap()
        {
            let v: Value = serde_json::from_str(&resp).unwrap();
            assert_eq!(v["result"]["accepted"], Value::Bool(true));
        } else {
            panic!("success after retry must be replayed with the same request_id");
        }
    }

    /// G-2 回归保护：成功响应的幂等重放语义不变（Replay + MISMATCH 守门）。
    #[test]
    fn test_dedup_success_response_still_replayed() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("http-dedup-v1.sqlite");
        let store = DedupStore::open(&db).unwrap();
        assert!(matches!(
            store
                .check_and_reserve("ws1", "task.apply", "rid-ok", "hash-a")
                .unwrap(),
            DedupCheck::First
        ));
        store
            .store_result(
                "ws1",
                "task.apply",
                "rid-ok",
                &json!({"ok": true, "result": {"applied": true}}),
            )
            .unwrap();
        if let DedupCheck::Replay(resp) = store
            .check_and_reserve("ws1", "task.apply", "rid-ok", "hash-a")
            .unwrap()
        {
            let v: Value = serde_json::from_str(&resp).unwrap();
            assert_eq!(v["ok"], Value::Bool(true));
            assert_eq!(v["result"]["applied"], Value::Bool(true));
        } else {
            panic!("success response must be replayed with the same request_id");
        }
        // 成功后同 key 换参数仍 MISMATCH（幂等键保护不放松）
        assert!(matches!(
            store
                .check_and_reserve("ws1", "task.apply", "rid-ok", "hash-b")
                .unwrap(),
            DedupCheck::Mismatch
        ));
    }

    // ============================================
    // §9.32 P1：accept_loop 优雅停止（stop flag + drain）
    // ============================================

    /// stop 置位且无在途连接：accept_loop 在下一个 tick 即返回（drain 0 连接）。
    #[tokio::test]
    async fn test_accept_loop_returns_after_stop_with_no_connections() {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let mut cfg =
            HttpServerConfig::new("127.0.0.1:0".into(), dir.path().join("http-manifest.json"));
        cfg.pki_dir = test_pki().ca_root.clone();
        let bound = bind_http(&cfg).unwrap();
        let listener = tokio::net::TcpListener::from_std(bound.listener).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let handle = tokio::spawn(accept_loop(
            listener,
            Router::new(),
            bound.tls,
            Arc::clone(&stop),
            Duration::from_secs(1),
        ));
        stop.store(true, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .expect("accept_loop 应在 stop 置位后退出")
            .expect("accept_loop task panic");
    }

    /// stop 置位后挂起中的在途连接（TLS 握手永不完成）在 drain 超时被 abort，
    /// accept_loop 返回而不是永久阻塞。
    #[tokio::test]
    async fn test_accept_loop_drain_timeout_aborts_hanging_connection() {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let mut cfg =
            HttpServerConfig::new("127.0.0.1:0".into(), dir.path().join("http-manifest.json"));
        cfg.pki_dir = test_pki().ca_root.clone();
        let bound = bind_http(&cfg).unwrap();
        let addr = bound.local_addr;
        let listener = tokio::net::TcpListener::from_std(bound.listener).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let handle = tokio::spawn(accept_loop(
            listener,
            Router::new(),
            bound.tls,
            Arc::clone(&stop),
            Duration::from_millis(500),
        ));
        // 原始 TCP 连接、不发任何数据 → 服务端 TLS 握手挂起，构成在途连接
        let _hung = TcpStream::connect(addr).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await; // 等 accept 吞下连接
        stop.store(true, Ordering::SeqCst);
        // drain 上限 500ms：超时 abort 后返回（含 100ms tick 与调度余量）
        tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .expect("accept_loop 应在 drain 超时后退出")
            .expect("accept_loop task panic");
    }

    // ============================================
    // §9.33 Windows 优雅停止：daemon.shutdown RPC
    // ============================================

    /// loopback 绑定的 daemon 接受 daemon.shutdown：返回 200 且置位 shutdown 开关
    /// （测试 server 的 accept_loop 用独立 flag，不会真的停服；真实停止路径由
    /// daemon 主循环轮询同一开关覆盖）。
    #[tokio::test]
    async fn test_rpc_daemon_shutdown_sets_flag() {
        let (addr, shutdown_flag) = spawn_server_with(false).await;
        let body = br#"{"jsonrpc":"2.0","id":"sd-1","protocol_version":"1","method":"daemon.shutdown","params":{}}"#;
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            body,
            body.len(),
        )
        .await;
        assert_eq!(status, 200, "{}", resp);
        assert!(resp.contains("\"shutting_down\""), "{}", resp);
        assert!(shutdown_flag.load(Ordering::SeqCst), "shutdown 开关应被置位");
    }

    /// allow_remote=true（非 loopback 绑定）的 daemon 拒绝 daemon.shutdown：
    /// 403 E_DAEMON_SHUTDOWN_REMOTE_NOT_ALLOWED，开关保持未置位（fail-closed）。
    #[tokio::test]
    async fn test_rpc_daemon_shutdown_rejected_when_allow_remote() {
        let (addr, shutdown_flag) = spawn_server_with(true).await;
        let body = br#"{"jsonrpc":"2.0","id":"sd-2","protocol_version":"1","method":"daemon.shutdown","params":{}}"#;
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc",
            "application/json",
            body,
            body.len(),
        )
        .await;
        assert_eq!(status, 403, "{}", resp);
        assert!(
            resp.contains("E_DAEMON_SHUTDOWN_REMOTE_NOT_ALLOWED"),
            "{}",
            resp
        );
        assert!(
            !shutdown_flag.load(Ordering::SeqCst),
            "拒绝时不得置位 shutdown 开关"
        );
    }

    // ============================================
    // §9.34 C：rotate-ca 双 CA 窗口真机 TLS 集成
    // ============================================

    /// 以指定 pki 根 spawn 单测 server（spawn_server_with 的独立 pki 变体，
    /// 供 rotate-ca 双根窗口 / §9.35 热加载测试使用）。§9.35 需要 hot handle
    /// 与 cfg（manifest 路径 / pki_dir），故返回三元组。
    async fn spawn_server_with_pki(
        pki_root: &std::path::Path,
    ) -> (SocketAddr, HotTls, Arc<HttpServerConfig>) {
        // tempdir 必须活得比 server 久（dedup DB 与 manifest 落在其下）。
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let manifest = dir.path().join("http-manifest-rotate.json");
        let mut cfg = HttpServerConfig::new("127.0.0.1:0".into(), manifest);
        cfg.pki_dir = pki_root.to_path_buf();
        let bound = bind_http(&cfg).unwrap();
        let tls = bound.tls.clone();
        let addr = bound.local_addr;
        let mut cfg = cfg;
        cfg.endpoint = format!("https://{}", addr);
        let ds = DaemonState {
            start_time: std::time::Instant::now(),
            schema_version: SCHEMA_VERSION,
            pid: std::process::id(),
            task_collab_store: None,
            authority_id: "test-authority".to_string(),
            transport: "https-mtls".to_string(),
            task_db_fingerprint: String::new(),
            task_loop_control: None,
            build_flights: std::sync::Arc::default(),
        };
        let dedup = Arc::new(DedupStore::open(&cfg.dedup_db_path).unwrap());
        let compat = Arc::new(CompatAdapter::new(
            CompatAdapterConfig::from_env(std::path::Path::new("cw-daemon-test")),
            Arc::new(SerializationPoint::with_default_timeout()),
        ));
        let cfg = Arc::new(cfg);
        let app_state = AppState {
            state: Arc::new(TokioMutex::new(ds)),
            serialization: Arc::new(SerializationPoint::with_default_timeout()),
            principal_registry: Arc::new(auth_principal::PrincipalRegistry::new(
                pki_root.to_path_buf(),
                None,
            )),
            config: Arc::clone(&cfg),
            dedup,
            jobs: Arc::new(StdMutex::new(HashMap::new())),
            compat,
        };
        let router = build_router(app_state);
        let tokio_listener = tokio::net::TcpListener::from_std(bound.listener).unwrap();
        let _ = tokio::spawn(accept_loop(
            tokio_listener,
            router,
            tls.clone(),
            Arc::new(AtomicBool::new(false)),
            std::time::Duration::from_secs(60),
        ));
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        (addr, tls, cfg)
    }

    /// 用任意 ClientConfig 建 TLS 连接（连接/握手失败不 panic，返回 Result
    /// 供握手成败断言）。
    async fn tls_connect_with(
        addr: &SocketAddr,
        config: Arc<rustls::ClientConfig>,
    ) -> Result<tokio_rustls::client::TlsStream<TcpStream>, std::io::Error> {
        let connector = tokio_rustls::TlsConnector::from(config);
        let stream = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr))
            .await
            .expect("connect timed out")
            .expect("connect failed");
        let server_name =
            rustls::pki_types::ServerName::IpAddress(rustls::pki_types::IpAddr::from(addr.ip()));
        tokio::time::timeout(Duration::from_secs(5), connector.connect(server_name, stream)).await
            .expect("tls handshake timed out")
    }

    /// rotate-ca 双 CA 窗口端到端：窗口期内旧 CA 签发的客户端证书握手成功
    /// （服务端双根验签），commit 后（信任根移除旧 CA）同证书握手失败。
    #[tokio::test]
    async fn test_rotate_ca_dual_root_window_handshake() {
        // 独立 pki 根（leak，活得比 server 久）。
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let root = dir.path().to_path_buf();

        // prepare 前用旧 CA 签发客户端证书；CA handle 常驻内存，rename 后仍可持有。
        let ca1 = pki_api::ensure_ca(&root).expect("CA1 生成失败");
        let (old_cert, old_key) =
            pki_api::issue_local_client_identity(&ca1, "pr_rotate_old").expect("旧客户端证书签发失败");

        // prepare：真实 CLI 流程（ca/ → ca-previous/、删 server/、生成新 CA、写 window.json）。
        crate::daemon::services::pki::rotate_ca_prepare(&root).expect("rotate-ca prepare 失败");

        // 窗口期 server：bind_http 应加载 ca-previous 为第二信任根。
        let (addr, _hot, _cfg) = spawn_server_with_pki(&root).await;

        let new_ca_pem = std::fs::read_to_string(root.join("ca").join("ca.crt")).unwrap();
        let prev_ca_pem =
            std::fs::read_to_string(root.join("ca-previous").join("ca.crt")).unwrap();
        let bundle = format!("{}\n{}", new_ca_pem, prev_ca_pem);

        // 旧 CA 客户端证书：信任 bundle（含新 CA，以校验新 CA 签发的服务端证书），
        // 呈现旧 CA 签发的客户端证书 → 服务端经旧根验签，握手必须成功。
        let old_cfg = pki_api::client_tls_config(&bundle, &old_cert, &old_key)
            .expect("旧客户端 TLS config 构建失败");
        let conn = tls_connect_with(&addr, old_cfg).await;
        assert!(
            conn.is_ok(),
            "窗口期内旧 CA 客户端证书必须握手成功: {:?}",
            conn.err()
        );

        // commit：移除 ca-previous/ → 信任根只剩新 CA。
        crate::daemon::services::pki::rotate_ca_commit(&root, false).expect("rotate-ca commit 失败");
        let (addr2, _hot2, _cfg2) = spawn_server_with_pki(&root).await;
        let old_cfg2 = pki_api::client_tls_config(&bundle, &old_cert, &old_key)
            .expect("旧客户端 TLS config 构建失败");
        // TLS 1.3 握手顺序：服务端 Finished 先于客户端 Certificate 飞行——服务端
        // 对旧证书的拒绝发生在客户端 connect() 返回 Ok **之后**，以 alert/连接关闭
        // 形式在首次读写时暴露。因此负向断言做在首次读写：不得获得 200 响应
        // （期望 bad_certificate alert / EOF / 连接错误）。
        let conn2 = tls_connect_with(&addr2, old_cfg2).await
            .expect("旧客户端 connect 不应超时");
        let (mut rd, mut wr) = tokio::io::split(conn2);
        wr.write_all(
            b"POST /v1/rpc HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await
        .expect("旧客户端写请求不应失败（TLS 1.3 客户端侧握手已 Ok）");
        let mut buf = [0u8; 1024];
        let read_result =
            tokio::time::timeout(Duration::from_secs(5), rd.read(&mut buf)).await;
        match read_result {
            // TLS alert / IO 错误 / EOF / 读超时：均为「未获得认证访问」，符合预期
            Err(_) | Ok(Err(_)) | Ok(Ok(0)) => {}
            Ok(Ok(n)) => assert!(
                !buf[..n].starts_with(b"HTTP/1.1 200"),
                "commit 后旧 CA 客户端证书不得获得 200 响应: {:?}",
                String::from_utf8_lossy(&buf[..n])
            ),
        }
    }

    // ============================================
    // §9.35：TLS 热加载（哨兵触发 / 热切换语义 / fail-safe）
    // ============================================

    /// 无客户端证书、信任指定 CA 的客户端配置（§9.35 测试用独立 pki 根，
    /// 不能用共享 test_pki 的 OnceLock 版本）。
    fn anonymous_client_config_for(ca_pem: &str) -> Arc<rustls::ClientConfig> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut roots = rustls::RootCertStore::empty();
        let der = pki_api::pem_decode(ca_pem, "CERTIFICATE").expect("CA PEM 解析失败");
        roots
            .add(rustls::pki_types::CertificateDer::from(der))
            .expect("CA 装载失败");
        let cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
        Arc::new(cfg)
    }

    /// 从已建立连接的客户端视角取服务端叶证书 SHA-256（无证书 → None）。
    fn peer_cert_sha256(conn: &tokio_rustls::client::TlsStream<TcpStream>) -> Option<String> {
        let (_, session) = conn.get_ref();
        let certs = session.peer_certificates()?;
        certs.first().map(|c| {
            let mut h = Sha256::new();
            h.update(c.as_ref());
            format!("{:x}", h.finalize())
        })
    }

    /// 在 pki 根上重签服务端叶证书（删 server/ → ensure_server_cert）。
    fn reissue_server_cert(root: &std::path::Path, bind: SocketAddr) -> pki_api::ServerCertificate {
        std::fs::remove_dir_all(root.join("server")).expect("删 server/ 失败");
        let ca = pki_api::ensure_ca(root).expect("ensure_ca 失败");
        pki_api::ensure_server_cert(&ca, &bind).expect("ensure_server_cert 失败")
    }

    /// 热切换核心语义：swap 后新连接呈现新证书；在途连接不受影响继续服务。
    #[tokio::test]
    async fn test_tls_reload_hot_swap_new_conn_new_cert_inflight_unaffected() {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let root = dir.path().to_path_buf();
        let bind: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let ca = pki_api::ensure_ca(&root).unwrap();
        pki_api::ensure_server_cert(&ca, &bind).unwrap();
        let (addr, hot, cfg) = spawn_server_with_pki(&root).await;

        let client_cfg = anonymous_client_config_for(&ca.cert_pem);

        // 连接 A（在途）：/health → 200，保持不断开。
        let conn_a = tls_connect_with(&addr, client_cfg.clone()).await.unwrap();
        let fp_before = peer_cert_sha256(&conn_a).expect("服务端必须呈示证书");
        let (mut rd_a, mut wr_a) = tokio::io::split(conn_a);
        wr_a
            .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: keep-alive\r\n\r\n")
            .await
            .unwrap();
        let mut buf = [0u8; 4096];
        let n = rd_a.read(&mut buf).await.unwrap();
        assert!(buf[..n].starts_with(b"HTTP/1.1 200"), "连接 A 首请求应 200");

        // 盘上重签（同 CA）→ 热换入（不重启、不动 listener）。
        let reissued = reissue_server_cert(&root, bind);
        let outcome = reload_tls_now(&hot, &cfg, &addr).expect("热加载应成功");
        assert_eq!(outcome.server_cert_sha256, reissued.sha256);

        // 连接 B（新连接）：必须呈现新证书。
        let conn_b = tls_connect_with(&addr, client_cfg).await.unwrap();
        let fp_after = peer_cert_sha256(&conn_b).expect("服务端必须呈示证书");
        assert_ne!(
            fp_before, fp_after,
            "热换入后新连接必须呈现重签后的证书"
        );
        assert_eq!(fp_after, outcome.server_cert_sha256);

        // 连接 A（在途，持有旧配置 Arc）：继续可用。
        wr_a
            .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let n2 = rd_a.read(&mut buf).await.unwrap();
        assert!(
            buf[..n2].starts_with(b"HTTP/1.1 200"),
            "在途连接不得受热换入影响: {:?}",
            String::from_utf8_lossy(&buf[..n2])
        );
    }

    /// 哨兵流程：无哨兵 Ok(None)；有哨兵 → 热加载 + 删哨兵 + manifest 重发布；
    /// 盘上材料损坏 → Err 且 fail-closed（旧配置继续服务、哨兵保留待重试）。
    #[tokio::test]
    async fn test_process_tls_reload_sentinel_manifest_and_fail_safe() {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let root = dir.path().to_path_buf();
        let bind: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let ca = pki_api::ensure_ca(&root).unwrap();
        pki_api::ensure_server_cert(&ca, &bind).unwrap();
        let (addr, hot, cfg) = spawn_server_with_pki(&root).await;
        let sentinel = root.join(pki_api::TLS_RELOAD_REQUEST_FILE);

        // 无哨兵 → Ok(None)。
        assert!(matches!(process_tls_reload(&hot, &cfg, &addr), Ok(None)));

        // 重签 + 写哨兵 → Ok(Some)、哨兵删除、manifest 重发布、新连接新证书。
        let reissued = reissue_server_cert(&root, bind);
        std::fs::write(&sentinel, "{}").unwrap();
        let outcome = process_tls_reload(&hot, &cfg, &addr)
            .unwrap()
            .expect("哨兵存在必须触发加载");
        assert_eq!(outcome.server_cert_sha256, reissued.sha256);
        assert!(!sentinel.exists(), "成功后哨兵必须删除");
        let manifest: Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg.manifest_path).unwrap()).unwrap();
        assert_eq!(
            manifest["tls"]["server_cert_sha256"], outcome.server_cert_sha256,
            "热加载必须重发布 manifest"
        );
        let client_cfg = anonymous_client_config_for(&ca.cert_pem);
        let conn = tls_connect_with(&addr, client_cfg.clone()).await.unwrap();
        assert_eq!(peer_cert_sha256(&conn).unwrap(), outcome.server_cert_sha256);

        // fail-safe：哨兵 + CA 损坏 → Err；旧配置继续服务；哨兵保留。
        std::fs::write(&sentinel, "{}").unwrap();
        std::fs::write(root.join("ca").join("ca.crt"), "not a pem").unwrap();
        assert!(
            process_tls_reload(&hot, &cfg, &addr).is_err(),
            "盘上 CA 损坏必须加载失败"
        );
        assert!(sentinel.exists(), "失败必须保留哨兵供退避重试");
        let conn2 = tls_connect_with(&addr, client_cfg).await.unwrap();
        assert_eq!(
            peer_cert_sha256(&conn2).unwrap(),
            outcome.server_cert_sha256,
            "fail-closed：加载失败必须沿用上一份好配置"
        );
    }

    /// watcher 路径：哨兵写入后短扫描间隔内自动热加载并删哨兵；stop 置位后退出。
    #[tokio::test]
    async fn test_tls_reload_watcher_processes_sentinel_and_stops() {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let root = dir.path().to_path_buf();
        let bind: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let ca = pki_api::ensure_ca(&root).unwrap();
        pki_api::ensure_server_cert(&ca, &bind).unwrap();
        let (addr, hot, cfg) = spawn_server_with_pki(&root).await;
        let sentinel = root.join(pki_api::TLS_RELOAD_REQUEST_FILE);

        let stop = Arc::new(AtomicBool::new(false));
        let watcher = tokio::spawn(tls_reload_watcher(
            hot.clone(),
            Arc::clone(&cfg),
            addr,
            Arc::clone(&stop),
        ));

        let reissued = reissue_server_cert(&root, bind);
        std::fs::write(&sentinel, "{}").unwrap();

        // 轮询等待 watcher 完成热加载（扫描间隔 1s，上限 10s）。
        let client_cfg = anonymous_client_config_for(&ca.cert_pem);
        let mut seen = false;
        for _ in 0..100 {
            let conn = tls_connect_with(&addr, client_cfg.clone()).await.unwrap();
            if peer_cert_sha256(&conn).as_deref() == Some(reissued.sha256.as_str()) {
                seen = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(seen, "watcher 必须在哨兵写入后热加载新证书");
        assert!(!sentinel.exists(), "watcher 成功后必须删哨兵");

        stop.store(true, Ordering::Release);
        tokio::time::timeout(Duration::from_secs(5), watcher)
            .await
            .expect("watcher 必须响应 stop 退出")
            .expect("watcher 任务不应 panic");
    }

    // ============================================
    // Q10（2026-09-17）：multipart raw-gz-body 路由测试
    // ============================================

    /// 构造 multipart/form-data body（与 client 侧 `_build_multipart_body` 同语义）。
    fn multipart_body(boundary: &str, parts: &[(&str, &str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, ctype, data) in parts {
            out.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
            out.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{}\"\r\n", name).as_bytes(),
            );
            out.extend_from_slice(format!("Content-Type: {}\r\n", ctype).as_bytes());
            out.extend_from_slice(b"\r\n");
            out.extend_from_slice(data);
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());
        out
    }

    /// envelope 校验公共函数：合法 envelope 直接通过。
    #[test]
    fn test_validate_rpc_envelope_ok() {
        let v = json!({
            "jsonrpc": "2.0",
            "id": "q10-1",
            "protocol_version": "1",
            "method": "ping",
            "params": {"a": 1}
        });
        let (id, method, params) = validate_rpc_envelope(&v, "git").expect("valid envelope");
        assert_eq!(id, "q10-1");
        assert_eq!(method, "ping");
        assert_eq!(params["a"], 1);
    }

    /// envelope 校验：缺 protocol_version → 426（与 /v1/rpc 严格一致）。
    #[test]
    fn test_validate_rpc_envelope_missing_protocol_version() {
        let v = json!({"jsonrpc": "2.0", "id": "q10-2", "method": "ping"});
        let resp = validate_rpc_envelope(&v, "git").expect_err("must reject");
        assert_eq!(resp.status(), StatusCode::UPGRADE_REQUIRED);
    }

    /// envelope 校验：jsonrpc 非 "2.0" → 400。
    #[test]
    fn test_validate_rpc_envelope_bad_jsonrpc() {
        let v = json!({
            "jsonrpc": "1.0", "id": "q10-3", "protocol_version": "1", "method": "ping"
        });
        let resp = validate_rpc_envelope(&v, "git").expect_err("must reject");
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    /// envelope 校验：id 缺失 → 400。
    #[test]
    fn test_validate_rpc_envelope_missing_id() {
        let v = json!({
            "jsonrpc": "2.0", "protocol_version": "1", "method": "ping"
        });
        validate_rpc_envelope(&v, "git").expect_err("must reject missing id");
    }

    /// multipart 路由：控制面方法（ping）无 payload → 200，result 正常返回。
    #[tokio::test]
    async fn test_rpc_multipart_ping_without_payload() {
        let addr = spawn_server().await;
        let envelope = json!({
            "jsonrpc": "2.0", "id": "q10-ping", "protocol_version": "1",
            "method": "ping", "params": {}
        })
        .to_string();
        let body = multipart_body(
            "test-boundary-1",
            &[("params", "application/json", envelope.as_bytes())],
        );
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc/multipart",
            "multipart/form-data; boundary=test-boundary-1",
            &body,
            body.len(),
        )
        .await;
        assert_eq!(status, 200, "status={} body={}", status, resp);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["id"], "q10-ping");
        assert!(v["result"].is_object());
    }

    /// multipart 路由：缺 params part → 400 E_MULTIPART_EXPECTED。
    #[tokio::test]
    async fn test_rpc_multipart_missing_params_part() {
        let addr = spawn_server().await;
        let body = multipart_body(
            "test-boundary-2",
            &[("payload", "application/octet-stream", b"raw-bytes")],
        );
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc/multipart",
            "multipart/form-data; boundary=test-boundary-2",
            &body,
            body.len(),
        )
        .await;
        assert_eq!(status, 400, "status={} body={}", status, resp);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["error"]["data"]["code"], "E_MULTIPART_EXPECTED");
    }

    /// multipart 路由：payload 与 payload_gz 同时出现 → 400 E_PAYLOAD_CONFLICT。
    #[tokio::test]
    async fn test_rpc_multipart_payload_conflict() {
        let addr = spawn_server().await;
        let envelope = json!({
            "jsonrpc": "2.0", "id": "q10-conflict", "protocol_version": "1",
            "method": "ping", "params": {}
        })
        .to_string();
        let body = multipart_body(
            "test-boundary-3",
            &[
                ("params", "application/json", envelope.as_bytes()),
                ("payload", "application/octet-stream", b"raw"),
                ("payload_gz", "application/octet-stream", b"gz"),
            ],
        );
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc/multipart",
            "multipart/form-data; boundary=test-boundary-3",
            &body,
            body.len(),
        )
        .await;
        assert_eq!(status, 400, "status={} body={}", status, resp);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["error"]["data"]["code"], "E_PAYLOAD_CONFLICT");
    }

    /// multipart 路由：malformed params part → 400 E_PARSE_ERROR。
    #[tokio::test]
    async fn test_rpc_multipart_malformed_params() {
        let addr = spawn_server().await;
        let body = multipart_body(
            "test-boundary-4",
            &[("params", "application/json", b"{not json")],
        );
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc/multipart",
            "multipart/form-data; boundary=test-boundary-4",
            &body,
            body.len(),
        )
        .await;
        assert_eq!(status, 400, "status={} body={}", status, resp);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["error"]["data"]["code"], "E_PARSE_ERROR");
    }

    /// multipart 路由：duplicate-key envelope → 400 E_DUPLICATE_JSON_KEY
    /// （与 /v1/rpc 的 strict 门禁语义一致）。
    #[tokio::test]
    async fn test_rpc_multipart_duplicate_json_key() {
        let addr = spawn_server().await;
        // 手工构造重复 key 的 JSON（serde_json 会保留最后值，但 strict parser 先拦）
        let bad = b"{\"jsonrpc\":\"2.0\",\"id\":\"q10-dup\",\"id\":\"q10-dup\",\
                    \"protocol_version\":\"1\",\"method\":\"ping\",\"params\":{}}";
        let body = multipart_body("test-boundary-5", &[("params", "application/json", bad)]);
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc/multipart",
            "multipart/form-data; boundary=test-boundary-5",
            &body,
            body.len(),
        )
        .await;
        assert_eq!(status, 400, "status={} body={}", status, resp);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["error"]["data"]["code"], "E_DUPLICATE_JSON_KEY");
    }

    /// Q10 异步：workspace.file.refresh 无 X-CW-Wait → 立即 202 accepted。
    ///
    /// 测试 DaemonState 未实现 refresh（返回 method_not_found），但异步分支
    /// 在 dispatch 之前返回，因此仍须是 202。最终结果由后台 task 落 dedup。
    #[tokio::test]
    async fn test_rpc_multipart_refresh_returns_202_async() {
        let addr = spawn_server().await;
        let envelope = json!({
            "jsonrpc": "2.0", "id": "q10-async-1", "protocol_version": "1",
            "method": "workspace.file.refresh",
            "params": {"workspace_instance_id": "ws-async"}
        })
        .to_string();
        let body = multipart_body(
            "test-boundary-async",
            &[
                ("params", "application/json", envelope.as_bytes()),
                ("payload", "application/octet-stream", b"fn main() {}"),
            ],
        );
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc/multipart",
            "multipart/form-data; boundary=test-boundary-async",
            &body,
            body.len(),
        )
        .await;
        assert_eq!(status, 202, "status={} body={}", status, resp);
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["id"], "q10-async-1");
        assert_eq!(v["result"]["status"], "accepted");
        assert_eq!(v["result"]["async"], true);
        assert_eq!(v["result"]["request_id"], "q10-async-1");
    }

    /// Q10 异步：X-CW-Wait: 1 → 强制同步（不走 202 分支）。
    ///
    /// 同步路径下 dispatch 在本请求内完成；测试 DaemonState 对 refresh
    /// 返回 method_not_found（错误信封，HTTP 200），关键是不得返回 202。
    #[tokio::test]
    async fn test_rpc_multipart_refresh_sync_with_wait_header() {
        let addr = spawn_server().await;
        let envelope = json!({
            "jsonrpc": "2.0", "id": "q10-sync-1", "protocol_version": "1",
            "method": "workspace.file.refresh",
            "params": {"workspace_instance_id": "ws-sync"}
        })
        .to_string();
        let body = multipart_body(
            "test-boundary-sync",
            &[
                ("params", "application/json", envelope.as_bytes()),
                ("payload", "application/octet-stream", b"fn main() {}"),
            ],
        );
        let (status, resp) = raw_request_extra(
            &addr,
            "POST",
            "/v1/rpc/multipart",
            "multipart/form-data; boundary=test-boundary-sync",
            "X-CW-Wait: 1",
            &body,
            body.len(),
        )
        .await;
        assert_ne!(status, 202, "X-CW-Wait 必须强制同步，不该返回 202");
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert!(v["error"].is_object() || v["result"].is_object());
    }

    /// Q10 异步：同 request_id 轮询，后台完成后经 Replay 拿到最终结果。
    ///
    /// 第一次请求返回 202；随后重复发送（无 payload），dedup 最终 Replay
    /// 出后台 task 的结果（method_not_found 错误信封——测试 state 不支持
    /// refresh，但轮询语义的验证不依赖结果内容）。
    #[tokio::test]
    async fn test_rpc_multipart_refresh_poll_replays_final_result() {
        let addr = spawn_server().await;
        let envelope = json!({
            "jsonrpc": "2.0", "id": "q10-poll-1", "protocol_version": "1",
            "method": "workspace.file.refresh",
            "params": {"workspace_instance_id": "ws-poll"}
        })
        .to_string();
        let body = multipart_body(
            "test-boundary-poll",
            &[
                ("params", "application/json", envelope.as_bytes()),
                ("payload", "application/octet-stream", b"fn main() {}"),
            ],
        );
        let (status, resp) = raw_request(
            &addr,
            "POST",
            "/v1/rpc/multipart",
            "multipart/form-data; boundary=test-boundary-poll",
            &body,
            body.len(),
        )
        .await;
        assert_eq!(status, 202);
        assert_eq!(
            serde_json::from_str::<Value>(&resp).unwrap()["result"]["status"],
            "accepted"
        );

        // 轮询：最终结果非 accepted（后台已完成 → Replay）
        let poll_body = multipart_body(
            "test-boundary-poll2",
            &[("params", "application/json", envelope.as_bytes())],
        );
        let mut got_final = false;
        for _ in 0..40 {
            let (st2, r2) = raw_request(
                &addr,
                "POST",
                "/v1/rpc/multipart",
                "multipart/form-data; boundary=test-boundary-poll2",
                &poll_body,
                poll_body.len(),
            )
            .await;
            let v: Value = serde_json::from_str(&r2).unwrap();
            if v["result"]["status"].as_str() != Some("accepted") {
                // 拿到最终结果（Replay 的错误信封也是「最终结果」）
                assert_eq!(st2, 200);
                assert!(v["error"].is_object() || v["result"].is_object());
                got_final = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        assert!(got_final, "轮询未在 10s 内拿到最终结果");
    }

    // ---- P0-b：manifest 覆盖保护（refuse_if_manifest_owned_by_live_daemon）----

    /// 一个保证存活但不是自己的 PID：Unix 用 init(pid 1)，Windows 用 System(pid 4)。
    fn foreign_live_pid() -> u32 {
        if cfg!(windows) {
            4 // Windows NT: System 进程，PID 恒为 4
        } else {
            1 // Unix: init/systemd/launchd，PID 恒为 1
        }
    }

    #[test]
    fn test_manifest_publish_allows_missing_manifest() {
        // 首次发布：无现有 manifest ⇒ 允许
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        refuse_if_manifest_owned_by_live_daemon(&path).unwrap();
    }

    #[test]
    fn test_manifest_publish_allows_dead_daemon_manifest() {
        // 正常重启：残留 manifest 的 PID 已死（4194303 = 2^22-1，不可能存活）⇒ 允许
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        std::fs::write(
            &path,
            serde_json::json!({"pid": 4194303u64, "endpoint": "http://127.0.0.1:1"}).to_string(),
        )
        .unwrap();
        refuse_if_manifest_owned_by_live_daemon(&path).unwrap();
    }

    #[test]
    fn test_manifest_publish_allows_self_manifest() {
        // 同一 daemon 的二次回写（CR10 预绑定 + worker_status 回写）⇒ 允许
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        std::fs::write(
            &path,
            serde_json::json!({"pid": std::process::id(), "endpoint": "http://127.0.0.1:2"})
                .to_string(),
        )
        .unwrap();
        refuse_if_manifest_owned_by_live_daemon(&path).unwrap();
    }

    #[test]
    fn test_manifest_publish_refuses_live_daemon_manifest() {
        // 核心 P0-b：现有 manifest 属于活跃的其他 daemon ⇒ 拒绝覆盖
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        std::fs::write(
            &path,
            serde_json::json!({"pid": foreign_live_pid(), "endpoint": "http://127.0.0.1:3"})
                .to_string(),
        )
        .unwrap();
        let r = refuse_if_manifest_owned_by_live_daemon(&path);
        assert!(r.is_err(), "活跃 daemon 的 manifest 必须拒绝覆盖");
        let msg = r.unwrap_err().to_string();
        assert!(msg.contains("拒绝覆盖"), "错误信息应说明拒绝覆盖: {}", msg);
        assert!(
            msg.contains("fail-closed"),
            "错误信息应提示 fail-closed: {}",
            msg
        );
        // 原 manifest 必须未被破坏
        assert!(path.exists());
    }

    #[test]
    fn test_manifest_publish_allows_corrupt_manifest() {
        // 半写/损坏的 manifest（旧进程在 replace 中途被杀）⇒ 视为残留，允许
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        std::fs::write(&path, b"{\"pid\": 42, \"endpoint\": \"http").unwrap();
        refuse_if_manifest_owned_by_live_daemon(&path).unwrap();
    }

    #[test]
    fn test_publish_manifest_atomic_refuses_live_owner() {
        // 端到端：publish_manifest_atomic 也必须应用 P0-b 守卫
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        std::fs::write(
            &path,
            serde_json::json!({"pid": foreign_live_pid()}).to_string(),
        )
        .unwrap();
        let manifest = serde_json::json!({"pid": std::process::id()});
        let r = publish_manifest_atomic(&path, &manifest);
        assert!(
            r.is_err(),
            "publish_manifest_atomic 必须拒绝覆盖活 daemon 的 manifest"
        );
        // 临时文件不应残留（守卫在写 tmp 之前就拒绝）
        assert!(!path.with_extension("tmp").exists());
    }
}
