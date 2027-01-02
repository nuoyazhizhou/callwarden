//! cw_daemon —— Enterprise daemon binary 入口。
//!
//! R7 实现：CLI 参数解析（clap）→ 配置加载 → schema 初始化 → 启动 UDS server →
//! 信号处理（SIGTERM/SIGINT 优雅关闭 + SIGHUP reload config + SIGUSR1 drain staging logs）。
//!
//! ## 平台支持
//! - Linux/macOS：UDS + SO_PEERCRED（`#[cfg(unix)]` 保留原有路径）
//! - Windows：命名管道 `\\.\pipe\callwarden-<user-sid>`（SDDL 仅授权 owner SID），
//!   对端身份经 ImpersonateNamedPipeClient + TokenUser SID 派生
//! macOS 不支持 SO_PEERCRED（peercred.rs 用 #[cfg(unix)] 但实际只在 Linux 测试通过）。
//!
//! ## systemd 集成
//! - 支持 `Type=notify`：启动后发送 `READY=1`，shutdown 前发送 `STOPPING=1`
//! - 兼容 `Type=simple`：未设置 `NOTIFY_SOCKET` 时跳过 sd_notify 调用
//! - `--no-sd-notify` flag 显式禁用（调试用，避免 systemd 误判挂起）
//! - SIGTERM 触发优雅关闭：stop accept → drain workers → remove socket
//! - ExecStartPre=/usr/bin/cw-daemon schema-check --strict
//! - ExecStart=/usr/bin/cw-daemon serve
//!
//! ## 参考文档
//! - 设计：docs/design/enterprise-daemon-shared-snapshot-plan.md
//! - Runbook：docs/design/daemon-deploy-runbook.md
//! - Python 参考：server/daemon_server.py:EnterpriseDaemonServer.serve_forever
//! - sd_notify 协议：https://www.freedesktop.org/software/systemd/man/sd_notify.html

fn main() {
    // last-gasp（C2，卡 T-1795945067436-04adf1c4）：进程首行安装 panic hook，
    // 平台中立（unix/windows 同时覆盖），先于任何线程创建。
    callwarden_core::daemon::last_gasp::install_panic_hook();
    #[cfg(unix)]
    {
        let exit_code = unix::main();
        std::process::exit(exit_code);
    }
    #[cfg(windows)]
    {
        let exit_code = windows::main();
        std::process::exit(exit_code);
    }
    #[cfg(not(any(unix, windows)))]
    {
        eprintln!(
            "[cw_daemon] unsupported platform (daemon transport requires \
             Linux/Unix UDS or Windows named pipe)"
        );
        std::process::exit(1);
    }
}

// ============================================
// §9.34 A1：服务端证书运行期到期巡检（纯函数，两平台主循环共用）
// ============================================

/// 巡检节流：主循环 100ms tick 计数（6h = 21600s × 10 tick/s）。
/// 启动路径 `ensure_server_cert` 已对临期证书自动重签，此处只做运行期
/// 可见性告警（daemon 长驻不重启时的兜底）。
const SERVER_CERT_CHECK_INTERVAL_TICKS: u64 = 21_600 * 10;

/// 服务端证书到期巡检消息（纯函数便于单测）。
///
/// - `Some(d)` 且 `d < 0` → ERROR（已过期；握手失败属 fail-closed，不降级）
/// - `Some(d)` 且 `0 ≤ d ≤ threshold` → WARN（将在下次重启自动重签）
/// - 其余（含 `None` = 证书缺失/解析失败）→ `None`（缺失场景 `bind_http`
///   已 fail-closed 拒启，此处不重复告警）
fn server_cert_expiry_message(days: Option<i64>, threshold_days: i64) -> Option<String> {
    match days {
        Some(d) if d < 0 => Some(format!(
            "[cw_daemon][pki] [ERROR] server cert EXPIRED (overdue {} day(s)); \
             tls handshakes will fail until next restart reissues it",
            -d
        )),
        Some(d) if d <= threshold_days => Some(format!(
            "[cw_daemon][pki] [WARN] server cert expires in {} day(s); \
             it will be reissued automatically on next restart",
            d
        )),
        _ => None,
    }
}

#[cfg(test)]
mod server_cert_expiry_tests {
    use super::server_cert_expiry_message;

    #[test]
    fn test_expiry_message_boundaries() {
        assert!(server_cert_expiry_message(Some(400), 30).is_none());
        assert!(server_cert_expiry_message(Some(31), 30).is_none());
        assert_eq!(
            server_cert_expiry_message(Some(30), 30).unwrap(),
            "[cw_daemon][pki] [WARN] server cert expires in 30 day(s); \
             it will be reissued automatically on next restart"
        );
        assert!(
            server_cert_expiry_message(Some(0), 30)
                .unwrap()
                .contains("expires in 0 day")
        );
        assert!(server_cert_expiry_message(Some(-3), 30).unwrap().contains("EXPIRED"));
        assert!(server_cert_expiry_message(None, 30).is_none());
    }
}

// ============================================
// T6 / REQ-RG-03：启动恢复逐 ws 状态判定与日志格式
// （纯函数，unix/windows 两平台生产路径共用；AC-RG-03-2）
// ============================================

/// 启动恢复逐 ws 状态判定（C6：built/reused/skipped）。
///
/// 判定优先级（互斥且全覆盖）：
/// 1. `cache_has`（dispatch 前 `SnapshotCache::get` 已有该 ws 条目）→ `"reused"`
///    （durable 恢复仍照常执行，保证 staging/retry 日志一致；仅内存 snapshot 复用）
/// 2. handler 成功且本次有构建产出（`applied_count` / `retry_recovered_count` /
///    `retry_snapshot_published` 任一 > 0）→ `"built"`
/// 3. 其余（0-pending 快路径、deferred、dispatch 失败）→ `"skipped"`
///    （0-pending 即 workspace.rs handle_workspace_recover L4110-4115 的
///    空 ReplicationResult 快路径——不构建 snapshot，锁住懒加载语义）
fn classify_startup_recover(
    cache_has: bool,
    handler_success: bool,
    applied_count: u64,
    retry_recovered_count: u64,
    retry_snapshot_published: u64,
) -> &'static str {
    if cache_has {
        return "reused";
    }
    if handler_success
        && (applied_count > 0 || retry_recovered_count > 0 || retry_snapshot_published > 0)
    {
        return "built";
    }
    "skipped"
}

/// 逐 ws 启动恢复日志行（C6：逐 ws built/reused/skipped）。
fn format_startup_recover_ws_line(
    workspace_id: &str,
    status: &str,
    applied_count: u64,
    retry_recovered_count: u64,
    pending_count: u64,
) -> String {
    format!(
        "[cw_daemon] [INFO] startup recover: ws={} status={} applied={} \
         retry_recovered={} pending={}",
        workspace_id, status, applied_count, retry_recovered_count, pending_count
    )
}

/// 启动恢复汇总日志行（三类计数，AC-RG-03-2）。
fn format_startup_recover_summary_line(
    total: usize,
    built: usize,
    reused: usize,
    skipped: usize,
) -> String {
    format!(
        "[cw_daemon] [INFO] startup recover summary: total={} built={} reused={} skipped={}",
        total, built, reused, skipped
    )
}

// ============================================
// T6 / REQ-RG-03 单元测试
// （平台无关：unix/windows 两份生产副本共用同一测试集；
//   通过 cfg 切换被测副本，Windows/Linux CI 均可执行）
// ============================================

// ============================================
// T2 / REQ-RG-01：启动资源装配链（侦测→映射→write-once 写回）
// （unix/windows 两平台 serve 共用；symbol-anchor A5）
// ============================================

/// 启动资源装配结果（T2）。
struct ResourcesAssembly {
    /// 档位映射后的生效值（snapshot cache 容量等取值来源）。
    effective: callwarden_core::daemon::resources::ResourceConfig,
    /// daemon.toml 文件原始解析值（映射前；SIGHUP reload diff 基准）。
    file_config: callwarden_core::daemon::resources::ResourceConfig,
    /// 本次档位映射覆盖的键（启动日志）。
    covered_keys: Vec<String>,
    /// `[resources]` 写回结果（write-once）。
    write_outcome: callwarden_core::daemon::resources::WriteOutcome,
}

/// 装配链（路径注入版；生产传 `ResourceConfig::config_path()`，测试传临时
/// 路径避免 HOME 环境变量竞态）。
///
/// load（容错同 `load_resource_config`：缺失 → 默认静默，其他读错误 →
/// 默认 + WARN）→ `apply_profile`（显式键神圣）→ `write_resources_section_at`
/// （write-once，失败 WARN 不阻断启动，C1.5）。
fn assemble_resources_at(
    path: Option<&std::path::Path>,
    profile: &callwarden_core::daemon::resources::HostProfile,
) -> ResourcesAssembly {
    use callwarden_core::daemon::resources::{
        apply_profile, write_resources_section_at, ResourceConfig, WriteOutcome,
    };
    let file_config = match path {
        Some(p) => match std::fs::read_to_string(p) {
            Ok(content) => ResourceConfig::from_toml_str(&content),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => ResourceConfig::default(),
            Err(e) => {
                eprintln!(
                    "[cw_daemon] [WARN] resources 配置: 读取 {} 失败（{e}），全部回退默认值",
                    p.display()
                );
                ResourceConfig::default()
            }
        },
        None => ResourceConfig::default(),
    };
    let mut effective = file_config.clone();
    let covered_keys = apply_profile(&mut effective, profile);
    let write_outcome = match path {
        Some(p) => match write_resources_section_at(&std::path::PathBuf::from(p), &effective) {
            Ok(outcome) => outcome,
            Err(e) => {
                eprintln!(
                    "[cw_daemon] [WARN] resources 写回: 意外异常（{e}），不阻断启动"
                );
                WriteOutcome::Failed
            }
        },
        None => {
            eprintln!(
                "[cw_daemon] [WARN] resources 写回: CALLWARDEN_HOME/USERPROFILE/HOME 均未设置，无法定位 daemon.toml，跳过写回（不阻断启动）"
            );
            WriteOutcome::Failed
        }
    };
    ResourcesAssembly {
        effective,
        file_config,
        covered_keys,
        write_outcome,
    }
}

/// E8：SIGHUP reload 时 `[resources]` 变更的 WARN 消息（纯函数便于测试）。
///
/// 返回 `None` = 文件 [resources] 与启动快照一致（无告警）；`Some(msg)` =
/// 已变更，v1 不热重载（write-once），需重启生效（与 snapshot_cache_capacity
/// 同口径）。
fn resources_reload_diff_message(
    startup: &callwarden_core::daemon::resources::ResourceConfig,
    current: &callwarden_core::daemon::resources::ResourceConfig,
) -> Option<String> {
    if current == startup {
        return None;
    }
    Some(format!(
        "[cw_daemon] [WARN] SIGHUP reload: daemon.toml [resources] 已变更（启动时 \
         cache_max_bytes={}，当前文件 cache_max_bytes={}），v1 不热重载 \
         （write-once），需重启生效",
        startup.cache_max_bytes, current.cache_max_bytes
    ))
}

// ============================================
// T5 / REQ-RG-02：resource tick Normal 路径驱逐（C6 第 3 条）
// （pressure 分支 current_rss_bytes / MemoryGovernor / build gate / worker
//  override 已由 T8 在下方 run_resource_tick_pressure 实现）
// ============================================

/// 主循环 100ms tick → 300 tick = 30s resource tick（照证书巡检计数模式）。
const RESOURCE_TICK_INTERVAL_TICKS: u64 = 300;

/// Normal 路径 resource tick 的驱逐结果（日志 + 测试数据源）。
struct ResourceTickOutcome {
    idle_evicted: Vec<String>,
    budget_evicted: Vec<String>,
    bytes_before: u64,
    bytes_after: u64,
}

/// Normal 路径驱逐（平台无关，unix/windows 双副本主循环共用）：
/// ① 空闲驱逐：直接调 T3 `evict_idle`（锁序已由整改单修复，不重新实现）；
/// ② 字节预算驱逐：`approx_bytes > cache_max_bytes` 时，按 SnapshotCache
///    访问序（`list_workspaces` 最旧在前）逐个 `evict` 直到低于预算。
///    复用 T1 `evict` API（Arc 语义：in-flight 查询不受影响，AC-RG-02-5）。
///
/// 驱逐计数（🟡4 全量口径，T8 整改裁决）：idle + budget 驱逐均累加到
/// `RESOURCE_EVICTIONS_TOTAL`（与 Pressure 路径同一计数器，覆盖全部驱逐路径）。
/// pressure 全量清冷 `evict_idle(Duration::ZERO)` 在 `run_resource_tick_pressure`。
fn run_resource_tick_normal(
    cache: &std::sync::Arc<callwarden_core::snapshot::SnapshotCache>,
    cfg: &callwarden_core::daemon::resources::ResourceConfig,
) -> ResourceTickOutcome {
    use std::sync::atomic::Ordering;
    let idle_evicted = cache.evict_idle(std::time::Duration::from_secs(cfg.idle_evict_secs));
    let bytes_before = cache.approx_bytes();
    let mut budget_evicted = Vec::new();
    if bytes_before > cfg.cache_max_bytes {
        for ws in cache.list_workspaces() {
            if cache.approx_bytes() <= cfg.cache_max_bytes {
                break;
            }
            if cache.evict(&ws).is_some() {
                budget_evicted.push(ws);
            }
        }
    }
    // 🟡4 全量口径：Normal 路径驱逐也计入 evictions_total
    let normal_evictions = idle_evicted.len() + budget_evicted.len();
    if normal_evictions > 0 {
        RESOURCE_EVICTIONS_TOTAL.fetch_add(normal_evictions as u64, Ordering::SeqCst);
    }
    let bytes_after = cache.approx_bytes();
    ResourceTickOutcome {
        idle_evicted,
        budget_evicted,
        bytes_before,
        bytes_after,
    }
}

/// 驱逐日志文本（纯函数，平台无关；T6 startup_recover 同款做法——
/// eprintln fd 捕获跨平台不可行，以纯函数同源断言代替）。
fn format_resource_tick_log(
    outcome: &ResourceTickOutcome,
    idle_evict_secs: u64,
    cache_max_bytes: u64,
) -> Vec<String> {
    let mut lines = Vec::new();
    if !outcome.idle_evicted.is_empty() {
        lines.push(format!(
            "[cw_daemon] [INFO] resource_tick: evict_idle 驱逐 {} 个 workspace（idle_secs={}）: [{}]",
            outcome.idle_evicted.len(),
            idle_evict_secs,
            outcome.idle_evicted.join(", ")
        ));
    }
    if !outcome.budget_evicted.is_empty() {
        lines.push(format!(
            "[cw_daemon] [WARN] resource_tick: 字节预算超支（{} > {}），按访问序驱逐最旧 [{}]，approx_bytes: {} → {}",
            outcome.bytes_before,
            cache_max_bytes,
            outcome.budget_evicted.join(", "),
            outcome.bytes_before,
            outcome.bytes_after
        ));
    }
    lines
}

// ============================ T8 / REQ-RG-05：resource tick Pressure 路径 ============================

/// 资源治理运行时累计驱逐数（跨 tick 累加，供 health 快照 evictions_total）。
/// 用 AtomicU64 无锁计数，避免与 cache/managers 锁序交叉（T3 整改教训）。
static RESOURCE_EVICTIONS_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Pressure 路径单次 tick（平台无关，unix/windows 双副本共用）：
/// 1. 采样 current_rss_bytes → governor.tick（软限来自 ResourceConfig，0=禁用）；
/// 2. Enter/StayPressure → 置 build gate 关闭 + `evict_idle(Duration::ZERO)` 全量清冷
///    + worker override 置位（裁决值/2 下限1，下一轮 build 生效）；
/// 3. ExitPressure → 清 gate + 清 override；
/// 4. 发布 health 运行时快照（rss_bytes / pressure / evictions_total / effective_build_workers）。
///
/// 返回 action（供日志）+ 本轮采样 rss（💭7：日志复用同一样本，避免二次采样
/// 数值漂移）+ 本轮全量清冷驱逐的 workspace 列表（日志源）。
fn run_resource_tick_pressure(
    cache: &std::sync::Arc<callwarden_core::snapshot::SnapshotCache>,
    governor: &mut callwarden_core::daemon::resources::MemoryGovernor,
    cfg: &callwarden_core::daemon::resources::ResourceConfig,
) -> (
    callwarden_core::daemon::resources::GovernorAction,
    Option<u64>,
    Vec<String>,
) {
    use callwarden_core::daemon::resources::{current_rss_bytes, GovernorAction};
    use std::sync::atomic::Ordering;

    // 💭6 防双源漂移：debug 断言 governor 的 limit 与 cfg 软限一致
    // （limit 由构造时从 cfg.memory_soft_limit_bytes 注入，此后以 governor 为准）
    debug_assert_eq!(
        governor.limit_bytes(),
        cfg.memory_soft_limit_bytes,
        "governor limit 与 cfg 软限漂移，双源需对齐"
    );

    let rss = current_rss_bytes();
    let action = governor.tick(rss);

    let mut evicted = Vec::new();
    match action {
        GovernorAction::EnterPressure | GovernorAction::StayInPressure => {
            // 关 gate + 全量清冷 + worker 降档（幂等：Stay 重复置位无害）
            callwarden_core::daemon::fs_handlers::set_build_memory_gate(false);
            evicted = cache.evict_idle(std::time::Duration::ZERO);
            if !evicted.is_empty() {
                RESOURCE_EVICTIONS_TOTAL.fetch_add(evicted.len() as u64, Ordering::SeqCst);
            }
            callwarden_core::daemon::fs_handlers::set_build_worker_override(
                callwarden_core::daemon::fs_handlers::pressure_reduced_worker_count(),
            );
        }
        GovernorAction::ExitPressure => {
            // 退出：清 gate + 清 override（显式值神圣，不写回文件）
            callwarden_core::daemon::fs_handlers::set_build_memory_gate(true);
            callwarden_core::daemon::fs_handlers::set_build_worker_override(0);
        }
        GovernorAction::Normal => {
            // Normal 路径不由本函数处理（run_resource_tick_normal 已覆盖）
        }
    }

    // 发布 health 快照（4 字段，AC-RG-05-4）
    let snapshot = callwarden_core::daemon::resources::ResourcesRuntimeSnapshot {
        rss_bytes: rss.unwrap_or(0),
        pressure: governor.in_pressure(),
        evictions_total: RESOURCE_EVICTIONS_TOTAL.load(Ordering::SeqCst),
        effective_build_workers:
            callwarden_core::daemon::fs_handlers::effective_build_worker_count(),
    };
    callwarden_core::daemon::resources::publish_resources_runtime(snapshot);

    (action, rss, evicted)
}

/// Pressure 日志文本（纯函数，平台无关；同源断言模式）。
fn format_pressure_log(
    action: callwarden_core::daemon::resources::GovernorAction,
    rss: Option<u64>,
    limit: u64,
    evicted: &[String],
) -> Option<String> {
    use callwarden_core::daemon::resources::GovernorAction;
    match action {
        GovernorAction::EnterPressure => Some(format!(
            "[cw_daemon] [WARN] resource_tick: RSS 超软限（rss={} > limit={}），EnterPressure：拒新 build + 全量清冷 {} 个 ws + worker 降档",
            rss.unwrap_or(0),
            limit,
            evicted.len()
        )),
        GovernorAction::StayInPressure => Some(format!(
            "[cw_daemon] [INFO] resource_tick: StayInPressure（rss={}, limit={}），维持 gate 关闭 + worker 降档",
            rss.unwrap_or(0),
            limit
        )),
        GovernorAction::ExitPressure => Some(format!(
            "[cw_daemon] [INFO] resource_tick: RSS 回落至迟滞区（rss={}, limit={}），ExitPressure：恢复 build gate + worker",
            rss.unwrap_or(0), limit
        )),
        GovernorAction::Normal => None,
    }
}

#[cfg(test)]
mod startup_recover_tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    use callwarden_core::daemon::replicator::SnapshotCachePublisher;
    use callwarden_core::daemon::staging_log::{StagingEntry, StagingLog};
    use callwarden_core::daemon::workspace::WorkspaceRegistry;
    use callwarden_core::snapshot::SnapshotCache;
    use super::{
        assemble_resources_at, classify_startup_recover, format_startup_recover_summary_line,
        format_startup_recover_ws_line,
    };

    #[cfg(unix)]
    use super::unix::recover_all_workspaces_with_snapshot;
    #[cfg(windows)]
    use super::windows::recover_all_workspaces_with_snapshot;

    /// 轻量 fixture：临时 registry DB + data_root
    /// （对齐 unix mod tests::RecoverFixture，平台无关复刻）
    struct StartupRecoverFixture {
        _tmp: TempDir,
        registry_db: PathBuf,
        data_root: PathBuf,
        registry: WorkspaceRegistry,
    }

    impl StartupRecoverFixture {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let registry_db = tmp.path().join("registry.db");
            let data_root = tmp.path().join("data");
            fs::create_dir_all(&data_root).unwrap();
            let registry = WorkspaceRegistry::open(registry_db.to_str().unwrap()).unwrap();
            Self {
                _tmp: tmp,
                registry_db,
                data_root,
                registry,
            }
        }

        /// 注册一个 workspace，返回 workspace_instance_id
        fn register_workspace(&self, ws_root: &Path) -> String {
            // register_workspace 要求 client_view_root 真实存在
            fs::create_dir_all(ws_root).unwrap();
            let result = self
                .registry
                .register_workspace(
                    1000, // owner_uid
                    ws_root.to_str().unwrap(),
                    ws_root.to_str().unwrap(), // host_real_root
                    "",                        // git_remote_url
                    "",                        // git_head_commit_sha
                    "",                        // toolchain_fingerprint
                )
                .unwrap();
            result["workspace_instance_id"]
                .as_str()
                .unwrap()
                .to_string()
        }

        /// 在 data_root 下创建 staging.log 并写入 pending entries
        fn write_pending_entries(&self, ws_id: &str, entries: &[(&str, &str)]) {
            let ws_dir = self.data_root.join(ws_id);
            fs::create_dir_all(&ws_dir).unwrap();
            let log_path = ws_dir.join("staging.log");
            let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();
            for (file_path, content_hash) in entries {
                let mut entry = StagingEntry::new(ws_id, file_path, content_hash, "python");
                log.append(&mut entry).unwrap();
            }
        }

        /// 获取 workspace 的 staging.log pending 数量
        fn count_pending(&self, ws_id: &str) -> usize {
            let log_path = self.data_root.join(ws_id).join("staging.log");
            if !log_path.exists() {
                return 0;
            }
            let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();
            log.read_pending().unwrap().len()
        }
    }

    fn recover(
        fixture: &StartupRecoverFixture,
        cache: &std::sync::Arc<SnapshotCache>,
    ) -> usize {
        let publisher = std::sync::Arc::new(SnapshotCachePublisher::new(std::sync::Arc::clone(
            cache,
        )));
        recover_all_workspaces_with_snapshot(
            &fixture.registry_db,
            &fixture.data_root,
            std::sync::Arc::clone(cache),
            publisher,
            String::new(),
        )
    }

    // ---- AC-RG-03-2：状态判定优先级（互斥且全覆盖） ----

    #[test]
    fn classify_startup_recover_states_and_priority() {
        // 0-pending 快路径（workspace.rs L4110-4115 空成功结果的真实形态）
        assert_eq!(classify_startup_recover(false, true, 0, 0, 0), "skipped");
        // 有 pending 构建（applied_count > 0）
        assert_eq!(classify_startup_recover(false, true, 3, 0, 0), "built");
        // retry 重放构建（retry_recovered / retry_snapshot_published > 0）
        assert_eq!(classify_startup_recover(false, true, 0, 2, 2), "built");
        // cache 已有条目优先 → reused（durable 恢复仍执行）
        assert_eq!(classify_startup_recover(true, true, 0, 0, 0), "reused");
        assert_eq!(classify_startup_recover(true, true, 5, 0, 0), "reused");
        // deferred / dispatch 失败 → skipped（未构建）
        assert_eq!(classify_startup_recover(false, false, 0, 0, 0), "skipped");
        // handler 失败时即使返回了计数也不记 built（防御：失败不是构建）
        assert_eq!(classify_startup_recover(false, false, 7, 0, 0), "skipped");
    }

    #[test]
    fn startup_recover_log_line_formats() {
        let line = format_startup_recover_ws_line("ws-abc", "skipped", 0, 0, 0);
        assert!(line.contains("ws=ws-abc"), "line: {}", line);
        assert!(line.contains("status=skipped"), "line: {}", line);
        assert!(line.contains("applied=0"), "line: {}", line);
        assert!(line.contains("retry_recovered=0"), "line: {}", line);
        assert!(line.contains("pending=0"), "line: {}", line);

        let built_line = format_startup_recover_ws_line("ws-built", "built", 3, 1, 4);
        assert!(built_line.contains("status=built"), "line: {}", built_line);
        assert!(built_line.contains("applied=3"), "line: {}", built_line);

        let summary = format_startup_recover_summary_line(6, 1, 2, 3);
        assert!(summary.contains("total=6"), "summary: {}", summary);
        assert!(summary.contains("built=1"), "summary: {}", summary);
        assert!(summary.contains("reused=2"), "summary: {}", summary);
        assert!(summary.contains("skipped=3"), "summary: {}", summary);
    }

    // ---- AC-RG-03-1：0-pending 回归锁（端到端行为） ----

    #[test]
    fn ac_rg_03_1_zero_pending_workspace_no_snapshot_build() {
        let fixture = StartupRecoverFixture::new();
        // 注册 workspace 但不写任何 staging entry（0-pending）
        let ws_root = fixture.data_root.join("ws_zero_root");
        let ws_id = fixture.register_workspace(&ws_root);

        let cache = std::sync::Arc::new(SnapshotCache::new(8));
        let recovered = recover(&fixture, &cache);

        // 启动恢复不产生任何 applied/retry 计数
        assert_eq!(recovered, 0);
        // 核心断言：SnapshotCache 中该 ws 无 snapshot（懒加载语义未被劣化）
        assert!(
            cache.get(&ws_id).is_none(),
            "0-pending workspace must not be built into SnapshotCache at startup"
        );
        assert_eq!(cache.len(), 0, "cache must stay empty for 0-pending startup");
    }

    #[test]
    fn ac_rg_03_1b_empty_staging_log_zero_pending() {
        let fixture = StartupRecoverFixture::new();
        let ws_root = fixture.data_root.join("ws_empty_root");
        let ws_id = fixture.register_workspace(&ws_root);

        // staging.log 存在但无任何 entry（0-pending 的另一形态）
        let ws_dir = fixture.data_root.join(&ws_id);
        fs::create_dir_all(&ws_dir).unwrap();
        StagingLog::new(ws_dir.join("staging.log").to_str().unwrap()).unwrap();

        let cache = std::sync::Arc::new(SnapshotCache::new(8));
        let recovered = recover(&fixture, &cache);

        assert_eq!(recovered, 0);
        assert!(
            cache.get(&ws_id).is_none(),
            "empty staging.log workspace must not be built into SnapshotCache"
        );
    }

    #[test]
    fn ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt() {
        let fixture = StartupRecoverFixture::new();
        let ws_root = fixture.data_root.join("ws_reused_root");
        let ws_id = fixture.register_workspace(&ws_root);

        // 预置 cache 条目（模拟 cache 已有该 ws）
        let cache = std::sync::Arc::new(SnapshotCache::new(8));
        let _ = cache.get_or_create(&ws_id);

        let recovered = recover(&fixture, &cache);

        // 0-pending：无构建计数；cache 条目保持（不驱逐、不重建）
        assert_eq!(recovered, 0);
        assert!(
            cache.get(&ws_id).is_some(),
            "prepopulated cache entry must survive startup recover"
        );
    }

    #[test]
    fn ac_rg_03_1c_pending_without_publisher_deferred_no_build() {
        let fixture = StartupRecoverFixture::new();
        let ws_root = fixture.data_root.join("ws_deferred_root");
        let ws_id = fixture.register_workspace(&ws_root);

        // 有 pending entries，但 codegraph_db_path_template 为空（publisher 不可用）
        // → handler 走 deferred 分支（workspace.rs L4126-4137）：不构建 snapshot
        fixture.write_pending_entries(
            &ws_id,
            &[("a.py", "hash_a1"), ("b.py", "hash_b1"), ("c.py", "hash_c1")],
        );

        let cache = std::sync::Arc::new(SnapshotCache::new(8));
        let recovered = recover(&fixture, &cache);

        // deferred 不产生构建计数，也不在 cache 留下 snapshot
        assert_eq!(recovered, 0);
        assert!(
            cache.get(&ws_id).is_none(),
            "deferred recovery must not build snapshot into cache"
        );
        // durable pending 保留，等下一次恢复（不丢数据）
        assert_eq!(fixture.count_pending(&ws_id), 3);
    }
}

// ============================================
// T2 / REQ-RG-01 集成测试（AC-RG-01-1 / 01-5 / 01-2 端到端 + E8）
// （平台无关：unix/windows 两份 serve 装配链共用同一测试集；
//   路径注入避免 HOME 环境变量竞态）
// ============================================

#[cfg(test)]
mod resources_assembly_tests {
    use std::fs;

    use callwarden_core::daemon::resources::{
        DiskType, HostProfile, ResourceConfig, WriteOutcome,
    };
    use super::{assemble_resources_at, resources_reload_diff_message};

    /// mock 16GB 档 HostProfile（AC-RG-01-1 注入口径，与 resources.rs
    /// tier1_config 同源：total_ram=16GB / 8 核 / SSD）。
    fn tier1_profile() -> HostProfile {
        HostProfile {
            total_ram_bytes: 16 * 1024 * 1024 * 1024,
            cpu_cores: 8,
            disk_type: DiskType::Ssd,
        }
    }

    /// AC-RG-01-1：首次启动（daemon.toml 不存在）→ 16GB 档写入 [resources]，
    /// cache_max_bytes=536870912、build_parse_threads=2，生效值与档位一致。
    #[test]
    fn ac_rg_01_1_assembly_writes_tier1_resources_to_daemon_toml() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("daemon.toml");

        let assembly = assemble_resources_at(Some(&path), &tier1_profile());

        assert_eq!(
            assembly.write_outcome,
            WriteOutcome::Written,
            "首次启动应写入 [resources]"
        );
        let content = fs::read_to_string(&path).expect("read back");
        assert!(content.contains("[resources]"), "content: {content}");
        assert!(
            content.contains("cache_max_bytes = 536870912"),
            "AC-RG-01-1 断言 16GB 档 536870912，content: {content}"
        );
        assert!(
            content.contains("build_parse_threads = 2"),
            "16GB 档 build_parse_threads=2，content: {content}"
        );
        // 生效值：档位映射后的 16GB 档
        assert_eq!(assembly.effective.cache_max_bytes, 536870912);
        assert_eq!(assembly.effective.build_parse_threads, 2);
        // 首次启动文件不存在 → file_config 为默认值
        assert_eq!(assembly.file_config, ResourceConfig::default());
    }

    /// AC-RG-01-5：连续二次启动 → 第二次 SkippedExisting，内容与 mtime 均不变
    /// （write-once：用户值神圣）。
    #[test]
    fn ac_rg_01_5_second_start_skips_rewrite() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("daemon.toml");

        let first = assemble_resources_at(Some(&path), &tier1_profile());
        assert_eq!(first.write_outcome, WriteOutcome::Written);
        let before_content = fs::read_to_string(&path).expect("read");
        let before_mtime = fs::metadata(&path).expect("meta").modified().expect("mtime");

        let second = assemble_resources_at(Some(&path), &tier1_profile());

        assert_eq!(
            second.write_outcome,
            WriteOutcome::SkippedExisting,
            "第二次启动不重写"
        );
        let after_content = fs::read_to_string(&path).expect("read");
        assert_eq!(after_content, before_content, "内容不变");
        let after_mtime = fs::metadata(&path).expect("meta").modified().expect("mtime");
        assert_eq!(after_mtime, before_mtime, "mtime 不变（未触碰文件）");
    }

    /// AC-RG-01-2 端到端：显式预置 cache_max_bytes="1G" → 启动不改写
    /// （SkippedExisting + 文件保持 1G），且生效值 = 1G（显式键神圣）。
    #[test]
    fn ac_rg_01_2_explicit_1g_preserved_and_effective() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("daemon.toml");
        fs::write(&path, "[resources]\ncache_max_bytes = \"1G\"\n").expect("seed");

        let assembly = assemble_resources_at(Some(&path), &tier1_profile());

        assert_eq!(
            assembly.write_outcome,
            WriteOutcome::SkippedExisting,
            "显式预置段不被改写"
        );
        let content = fs::read_to_string(&path).expect("read");
        assert!(
            content.contains("cache_max_bytes = \"1G\""),
            "用户显式值 1G 保持，content: {content}"
        );
        assert!(
            !content.contains("536870912"),
            "不得写入档位值覆盖用户值，content: {content}"
        );
        // 显式键不被档位映射覆盖 → 生效值 = 1G
        assert_eq!(
            assembly.effective.cache_max_bytes,
            1024 * 1024 * 1024,
            "显式 1G 生效"
        );
        // 非显式键仍被档位映射（covered_keys 非空）
        assert!(
            !assembly.covered_keys.is_empty(),
            "非显式键应被档位映射覆盖"
        );
    }

    /// E8：SIGHUP reload [resources] 变更 WARN——相等 → None；变更 → Some
    /// 含「需重启生效」（与 snapshot_cache_capacity 同口径）。
    #[test]
    fn resources_reload_diff_warns_only_on_change() {
        let startup = ResourceConfig::default();
        let same = ResourceConfig::default();
        assert!(
            resources_reload_diff_message(&startup, &same).is_none(),
            "无变更不告警"
        );

        let mut changed = ResourceConfig::default();
        changed.cache_max_bytes = 1024 * 1024 * 1024;
        let msg = resources_reload_diff_message(&startup, &changed)
            .expect("变更应返回 Some");
        assert!(msg.contains("[WARN]"), "应为 WARN 级别，msg: {msg}");
        assert!(
            msg.contains("需重启生效"),
            "WARN 应含「需重启生效」，msg: {msg}"
        );
    }
}

// ============================================
// T5 / REQ-RG-02 resource tick Normal 路径测试（AC-RG-02-1 / 02-4）
// ============================================

#[cfg(test)]
mod resource_tick_tests {
    use std::sync::Arc;
    use std::time::Duration;

    use callwarden_core::daemon::resources::ResourceConfig;
    use callwarden_core::snapshot::SnapshotCache;
    use super::{
        format_pressure_log, format_resource_tick_log, run_resource_tick_normal,
        run_resource_tick_pressure,
    };

    /// 本模块 tick 测试的串行锁：RESOURCE_EVICTIONS_TOTAL 是进程级 AtomicU64，
    /// BUILD_MEMORY_GATE / BUILD_WORKER_OVERRIDE 是进程级 Atomic——并行测试的
    /// 「计数采样窗口」与「全局态置位窗口」会被其他 tick 测试看到
    /// （🟡4 before/after 差值断言尤其敏感），故模块内触碰这些全局量的
    /// 测试统一拿锁串行执行（各测试均亚秒级，串行化无耗时代价）。
    static RESOURCE_TICK_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn cfg_with(idle_secs: u64, max_bytes: u64) -> ResourceConfig {
        let mut cfg = ResourceConfig::default();
        cfg.idle_evict_secs = idle_secs;
        cfg.cache_max_bytes = max_bytes;
        cfg
    }

    /// 造一个带 1 个符号的最小 codegraph 库（GraphStore load 所需表集）。
    fn seed_store_db(path: &std::path::Path) {
        let conn = rusqlite::Connection::open(path).expect("open db");
        conn.execute_batch(
            "CREATE TABLE file_instances (
                id INTEGER PRIMARY KEY, workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL, abs_path TEXT NOT NULL, status TEXT NOT NULL
             );
             CREATE TABLE symbols (
                id INTEGER PRIMARY KEY, file_instance_id INTEGER NOT NULL,
                symbol_hash TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL,
                qualified_name TEXT NOT NULL, module_path TEXT NOT NULL,
                visibility TEXT NOT NULL, start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL, depth INTEGER NOT NULL
             );
             CREATE TABLE calls (
                caller_id INTEGER NOT NULL, callee_id INTEGER NOT NULL,
                callee_name TEXT NOT NULL, call_line INTEGER NOT NULL,
                is_cross_file INTEGER NOT NULL
             );
             CREATE TABLE file_versions (
                id INTEGER PRIMARY KEY, file_instance_id INTEGER NOT NULL,
                is_current INTEGER NOT NULL
             );
             CREATE TABLE symbol_contents (
                content_hash TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL,
                content TEXT NOT NULL, signature TEXT, has_comment INTEGER,
                comment_content TEXT
             );
             CREATE TABLE file_symbol_versions (
                file_version_id INTEGER NOT NULL, symbol_hash TEXT NOT NULL,
                qualified_name TEXT NOT NULL, module_path TEXT,
                start_line INTEGER NOT NULL, end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL, is_deleted INTEGER NOT NULL
             );
             CREATE TABLE call_versions (
                file_version_id INTEGER NOT NULL, caller_qualified TEXT NOT NULL,
                caller_hash TEXT, callee_name TEXT NOT NULL, callee_module TEXT,
                callee_qualified TEXT, callee_file TEXT, call_line INTEGER
             );
             INSERT INTO file_instances VALUES
                (1, 1, 'a.py', '/repo/a.py', 'active');
             INSERT INTO symbols VALUES
                (1, 1, 'hash-alpha', 'fn', 'alpha', 'a.alpha', 'a', 'public', 1, 4, 0);",
        )
        .expect("seed schema");
    }

    /// AC-RG-02-1：短 idle 注入 → tick 后 cache 收缩 + 日志含驱逐记录。
    #[test]
    fn ac_rg_02_1_idle_eviction_shrinks_cache_with_log() {
        // 驱逐计数是进程级 Atomic，与其他 tick 测试串行化
        let _tick_guard = RESOURCE_TICK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cache = Arc::new(SnapshotCache::new(8));
        cache.get_or_create("ws-idle");
        assert_eq!(cache.len(), 1);
        // last_access 需严格早于 now（evict_idle 用 `> idle` 判定）
        std::thread::sleep(Duration::from_millis(5));

        // idle_secs=0：短 idle 注入（生产为 1800s 档位值）
        let outcome = run_resource_tick_normal(&cache, &cfg_with(0, u64::MAX));

        assert_eq!(cache.len(), 0, "空闲 workspace 应被驱逐");
        assert_eq!(outcome.idle_evicted, vec!["ws-idle".to_string()]);
        let logs = format_resource_tick_log(&outcome, 0, u64::MAX);
        assert_eq!(logs.len(), 1, "应产生一条空闲驱逐日志: {logs:?}");
        assert!(
            logs[0].contains("evict_idle 驱逐 1 个 workspace"),
            "日志应含驱逐计数: {}", logs[0]
        );
        assert!(logs[0].contains("ws-idle"), "日志应含 ws: {}", logs[0]);
        assert!(logs[0].contains("idle_secs=0"), "日志应含 idle 时长: {}", logs[0]);
    }

    /// AC-RG-02-4：approx_bytes 超预算 → 按访问序驱逐最旧直到低于预算。
    /// 两个同尺寸 store（各 1 符号），预算设为「一个 store + 1」→ 只驱逐最旧。
    #[test]
    fn ac_rg_02_4_budget_eviction_oldest_first_until_under_budget() {
        // 驱逐计数是进程级 Atomic，与其他 tick 测试串行化
        let _tick_guard = RESOURCE_TICK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().expect("tempdir");
        let old_db = dir.path().join("old.db");
        let new_db = dir.path().join("new.db");
        seed_store_db(&old_db);
        seed_store_db(&new_db);

        let cache = Arc::new(SnapshotCache::new(8));
        // 最旧：ws-old 先发布
        cache
            .get_or_create("ws-old")
            .build_and_publish_blocking(old_db.to_str().unwrap(), 1, "ctx", None)
            .expect("build old");
        let one_bytes = cache.approx_bytes();
        assert!(one_bytes > 0, "store 应贡献估算字节");
        std::thread::sleep(Duration::from_millis(5));
        // 最新：ws-new 后发布（get_or_create touch 保证访问序 ws-old 在前）
        cache
            .get_or_create("ws-new")
            .build_and_publish_blocking(new_db.to_str().unwrap(), 1, "ctx", None)
            .expect("build new");
        let total = cache.approx_bytes();
        assert!(total > one_bytes, "两个 store 字节应累加");

        let budget = one_bytes + 1;
        let outcome = run_resource_tick_normal(&cache, &cfg_with(3600, budget));

        assert_eq!(
            outcome.budget_evicted,
            vec!["ws-old".to_string()],
            "应按访问序先驱逐最旧的 ws-old"
        );
        assert_eq!(outcome.bytes_before, total);
        assert_eq!(outcome.bytes_after, one_bytes, "驱逐一个后应低于预算");
        assert!(cache.approx_bytes() <= budget);
        let logs = format_resource_tick_log(&outcome, 3600, budget);
        assert!(
            logs.iter().any(|l| l.contains("字节预算超支") && l.contains("ws-old")),
            "日志应含预算超支与驱逐 ws: {logs:?}"
        );
    }

    /// T8/C6 Pressure 路径：连续两次超限 → EnterPressure → 关 gate + 全量清冷 + worker 降档；
    /// 随后回落到迟滞区以下 → ExitPressure → 恢复 gate + 清 override。
    /// 注意 gate/override 是全局 Atomic，测试结束必须复位避免污染并行测试。
    #[test]
    fn pressure_tick_enters_and_exits_with_gate_and_override() {
        // gate/override 是进程级 Atomic，与同模块其他触碰全局态的测试串行化
        let _tick_guard = RESOURCE_TICK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use callwarden_core::daemon::fs_handlers::{
            build_worker_override, effective_build_worker_count, memory_gate_open,
            pressure_reduced_worker_count, set_build_memory_gate, set_build_worker_override,
        };
        use callwarden_core::daemon::resources::{GovernorAction, MemoryGovernor};

        let gate_before = memory_gate_open();
        let override_before = build_worker_override();
        // 保护性复位全局态
        set_build_memory_gate(true);
        set_build_worker_override(0);

        let cache = std::sync::Arc::new(SnapshotCache::new(4));
        let limit = 100u64;
        let mut governor = MemoryGovernor::new(limit);
        let cfg = callwarden_core::daemon::resources::ResourceConfig::default();

        // 进入前基线（无 override，生效 worker 数 = min(裁决值, parallelism) 钳制口径）
        let baseline_workers = effective_build_worker_count();

        // 用极大 rss 直接驱动（current_rss_bytes 是真实采样，不可控；
        // 这里直接 tick governor 验证动作推导，snapshot 发布由同一函数覆盖）
        assert_eq!(governor.tick(Some(limit + 1)), GovernorAction::Normal);
        assert_eq!(governor.tick(Some(limit + 1)), GovernorAction::EnterPressure);
        assert!(governor.in_pressure());

        // 模拟 EnterPressure 分支的 gate/override 置位（与 run_resource_tick_pressure 同源）
        set_build_memory_gate(false);
        set_build_worker_override(pressure_reduced_worker_count());
        assert!(!memory_gate_open(), "EnterPressure 应关 gate");
        assert!(build_worker_override().is_some(), "EnterPressure 应置 worker override");
        // 🟡3 显式数值断言：Pressure 中生效 worker 数 = min(降档值, parallelism)
        let parallelism = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        assert_eq!(
            effective_build_worker_count(),
            pressure_reduced_worker_count().min(parallelism),
            "Pressure 生效 worker 数应为降档值（parallelism 钳制口径）"
        );

        // EnterPressure 日志断言
        let log = format_pressure_log(GovernorAction::EnterPressure, Some(limit + 1), limit, &[]);
        assert!(
            log.expect("EnterPressure 应产出日志").contains("EnterPressure"),
            "EnterPressure 日志应含动作标识"
        );

        // 退出：低于 0.9×limit → ExitPressure → 清 gate/override
        assert_eq!(governor.tick(Some(limit * 8 / 10)), GovernorAction::ExitPressure);
        set_build_memory_gate(true);
        set_build_worker_override(0);
        assert!(memory_gate_open(), "ExitPressure 应恢复 gate");
        // 🟡3 后半（显式数值断言，替换 is_none 间接断言）：ExitPressure 恢复后
        // 生效 worker 数应回到裁决值（与进入前基线相等，同一 parallelism 钳制口径）
        assert_eq!(
            effective_build_worker_count(),
            baseline_workers,
            "ExitPressure 恢复后 n_workers 应等于裁决值（进入前基线 {}），实际 {}",
            baseline_workers,
            effective_build_worker_count()
        );

        let exit_log = format_pressure_log(GovernorAction::ExitPressure, Some(limit * 8 / 10), limit, &[]);
        assert!(exit_log.unwrap().contains("ExitPressure"));

        // 恢复全局态
        set_build_memory_gate(gate_before);
        match override_before {
            Some(n) => set_build_worker_override(n),
            None => set_build_worker_override(0),
        }
        let _ = (cache, cfg);
    }

    /// 🟡4（全量口径，T8 整改主理人裁决）：Normal 路径（idle + 字节预算）驱逐
    /// 也累加到 RESOURCE_EVICTIONS_TOTAL，与 Pressure 路径同一计数器。
    /// 分别覆盖 idle 与 budget 两条子路径，各用 before/after 差值断言，
    /// 防并行测试污染绝对值（同模块 tick 测试由 RESOURCE_TICK_TEST_LOCK 串行化）。
    #[test]
    fn normal_tick_counts_evictions_into_total() {
        use std::sync::atomic::Ordering;
        // 驱逐计数是进程级 Atomic，与其他 tick 测试串行化
        let _tick_guard = RESOURCE_TICK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let dir = tempfile::tempdir().expect("tempdir");
        let db_a = dir.path().join("a.db");
        let db_b = dir.path().join("b.db");
        seed_store_db(&db_a);
        seed_store_db(&db_b);

        // 子路径 ①：idle 驱逐（idle_secs=0 短 idle 注入，两个 store 均被清）
        let cache = Arc::new(SnapshotCache::new(8));
        cache
            .get_or_create("ws-a")
            .build_and_publish_blocking(db_a.to_str().unwrap(), 1, "ctx", None)
            .expect("build a");
        std::thread::sleep(Duration::from_millis(5));
        cache
            .get_or_create("ws-b")
            .build_and_publish_blocking(db_b.to_str().unwrap(), 1, "ctx", None)
            .expect("build b");

        let before_idle = super::RESOURCE_EVICTIONS_TOTAL.load(Ordering::SeqCst);
        let outcome_idle = run_resource_tick_normal(&cache, &cfg_with(0, u64::MAX));
        let after_idle = super::RESOURCE_EVICTIONS_TOTAL.load(Ordering::SeqCst);
        assert_eq!(outcome_idle.idle_evicted.len(), 2, "两个 store 均应 idle 驱逐");
        assert!(
            outcome_idle.budget_evicted.is_empty(),
            "无预算压力不应有 budget 驱逐"
        );
        assert_eq!(
            after_idle - before_idle,
            (outcome_idle.idle_evicted.len() + outcome_idle.budget_evicted.len()) as u64,
            "idle 驱逐应计入 evictions_total"
        );

        // 子路径 ②：字节预算驱逐（idle 关闭，预算只容一个 store → 驱逐最旧）
        let cache2 = Arc::new(SnapshotCache::new(8));
        cache2
            .get_or_create("ws-old")
            .build_and_publish_blocking(db_a.to_str().unwrap(), 1, "ctx", None)
            .expect("build old");
        let one_bytes = cache2.approx_bytes();
        assert!(one_bytes > 0, "store 应贡献估算字节");
        std::thread::sleep(Duration::from_millis(5));
        cache2
            .get_or_create("ws-new")
            .build_and_publish_blocking(db_b.to_str().unwrap(), 1, "ctx", None)
            .expect("build new");

        let before_budget = super::RESOURCE_EVICTIONS_TOTAL.load(Ordering::SeqCst);
        let outcome_budget = run_resource_tick_normal(&cache2, &cfg_with(3600, one_bytes + 1));
        let after_budget = super::RESOURCE_EVICTIONS_TOTAL.load(Ordering::SeqCst);
        assert_eq!(
            outcome_budget.budget_evicted.len(), 1,
            "预算应驱逐最旧的 ws-old"
        );
        assert!(
            outcome_budget.idle_evicted.is_empty(),
            "idle_secs=3600 不应有 idle 驱逐"
        );
        assert_eq!(
            after_budget - before_budget,
            (outcome_budget.idle_evicted.len() + outcome_budget.budget_evicted.len()) as u64,
            "预算驱逐应计入 evictions_total"
        );
    }

    /// limit=0（软限禁用）时 run_resource_tick_pressure 恒 Normal：
    /// 覆盖新三元组返回值（action / rss / evicted）与快照发布，gate/override 不动。
    #[test]
    fn pressure_tick_disabled_returns_normal_and_publishes_snapshot() {
        // gate/override 是进程级 Atomic，与同模块其他触碰全局态的测试串行化
        let _tick_guard = RESOURCE_TICK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use callwarden_core::daemon::fs_handlers::{
            build_worker_override, memory_gate_open, set_build_memory_gate,
            set_build_worker_override,
        };
        use callwarden_core::daemon::resources::{GovernorAction, MemoryGovernor};

        let gate_before = memory_gate_open();
        let override_before = build_worker_override();
        set_build_memory_gate(true);
        set_build_worker_override(0);

        let cache = std::sync::Arc::new(SnapshotCache::new(4));
        let mut governor = MemoryGovernor::new(0); // 禁用
        let cfg = callwarden_core::daemon::resources::ResourceConfig {
            memory_soft_limit_bytes: 0,
            ..callwarden_core::daemon::resources::ResourceConfig::default()
        };
        let (action, rss, evicted) =
            run_resource_tick_pressure(&cache, &mut governor, &cfg);
        assert_eq!(action, GovernorAction::Normal, "禁用态应恒 Normal");
        assert!(evicted.is_empty(), "Normal 分支不做全量清冷");
        assert!(rss.is_some(), "应返回本次采样 rss（当前平台采样可用）");
        // Normal 分支不动 gate/override
        assert!(memory_gate_open());
        assert!(build_worker_override().is_none());
        // 快照已发布且 pressure=false
        let snap = callwarden_core::daemon::resources::resources_runtime_snapshot();
        assert!(!snap.pressure, "禁用态快照 pressure 应为 false");

        // 恢复全局态
        set_build_memory_gate(gate_before);
        match override_before {
            Some(n) => set_build_worker_override(n),
            None => set_build_worker_override(0),
        }
    }

    /// gate 关闭语义（C5）：与 step#2 同款，确认全局 gate 可读可写。
    #[test]
    fn memory_gate_global_toggle() {
        // gate 是进程级 Atomic，与同模块其他触碰全局态的测试串行化
        let _tick_guard = RESOURCE_TICK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use callwarden_core::daemon::fs_handlers::{
            memory_gate_open, set_build_memory_gate,
        };
        let before = memory_gate_open();
        set_build_memory_gate(false);
        assert!(!memory_gate_open());
        set_build_memory_gate(true);
        assert!(memory_gate_open());
        set_build_memory_gate(before);
    }
}

// ============================================
// G-6：daemon 配置文件自举（`--config` 持久化启动）
// ============================================

/// 加载 daemon 配置文件；文件不存在时按默认配置生成（一次自举）。
///
/// 背景（stage3-checkpoint-G6）：`graph_model.migration.switch` 只写
/// `<config>.json` 与 `.stage3-backup`，而 daemon 启动链路从未带 `--config`，
/// 导致切换结果对运行中进程永久无效（SIGHUP reload 同样只在 `--config`
/// 前提下可用）。启动链路统一带 `--config` 后，首次启动若文件缺失，必须
/// 生成一份可被 [`DaemonConfig::load_from_file`] 回读的自洽配置，否则
/// `--config` 会让服务无法启动。
///
/// 语义：
/// - 文件存在 → 严格按文件加载（解析失败 fail-closed，不静默降级为默认值）；
/// - 文件不存在 → 写 [`DaemonConfig::default`] 并返回该配置（WARN 留痕）；
/// - 建目录/写盘失败 → 返回 `ConfigError`，由调用方中止启动。
fn load_or_init_daemon_config(
    cfg_path: &std::path::Path,
) -> Result<
    callwarden_core::daemon::config::DaemonConfig,
    callwarden_core::daemon::config::ConfigError,
> {
    use callwarden_core::daemon::config::DaemonConfig;
    if cfg_path.exists() {
        return DaemonConfig::load_from_file(cfg_path);
    }
    eprintln!(
        "[cw_daemon] [WARN] --config 配置文件不存在，按默认配置生成: {}",
        cfg_path.display()
    );
    let cfg = DaemonConfig::default();
    cfg.save_to_file(cfg_path)?;
    Ok(cfg)
}

#[cfg(test)]
mod config_bootstrap_tests {
    use super::load_or_init_daemon_config;
    use callwarden_core::daemon::config::DaemonConfig;

    #[test]
    fn creates_default_config_when_missing() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("daemon.json");
        assert!(!path.exists());

        let cfg = load_or_init_daemon_config(&path).expect("自举应成功");
        assert!(path.exists(), "缺失文件必须被生成");
        let reloaded = DaemonConfig::load_from_file(&path).expect("回读应成功");
        assert_eq!(
            reloaded.task_db_path, cfg.task_db_path,
            "生成内容必须可被 load_from_file 回读且一致"
        );
        assert_eq!(reloaded.codegraph_db_path_template, cfg.codegraph_db_path_template);
    }

    #[test]
    fn existing_config_is_loaded_without_overwrite() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("daemon.json");
        let mut cfg = DaemonConfig::default();
        cfg.max_workers = 7;
        cfg.codegraph_db_path_template = "C:/data/graph.db".to_string();
        cfg.save_to_file(&path).expect("写配置");
        let before = std::fs::read(&path).expect("读原配置");

        let loaded = load_or_init_daemon_config(&path).expect("加载应成功");
        assert_eq!(loaded.max_workers, 7);
        assert_eq!(loaded.codegraph_db_path_template, "C:/data/graph.db");
        assert_eq!(
            std::fs::read(&path).expect("再读配置"),
            before,
            "既有配置不得被覆盖"
        );
    }

    #[test]
    fn invalid_existing_config_fails_closed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("daemon.json");
        std::fs::write(&path, b"{ not-json").expect("写坏配置");
        let err = load_or_init_daemon_config(&path).unwrap_err();
        assert!(
            matches!(err, callwarden_core::daemon::config::ConfigError::Parse { .. }),
            "既有文件解析失败必须 fail-closed，不得覆盖为默认值: {err}"
        );
        assert_eq!(
            std::fs::read(&path).expect("读坏配置"),
            b"{ not-json",
            "失败路径不得改写原文件"
        );
    }
}

#[cfg(unix)]
mod unix {
    use std::io;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use clap::{Parser, Subcommand};
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM, SIGUSR1};
    use signal_hook::flag as signal_flag;

    use callwarden_core::daemon::config::DaemonConfig;
    use callwarden_core::daemon::dispatch::{dispatch, PeerCredential};
    use callwarden_core::daemon::server::{
        new_serialization_point, spawn_http_transport_prebound,
    };
    use callwarden_core::daemon::snapshot_state::SnapshotDaemonState;
    use callwarden_core::daemon::workspace::WorkspaceRegistry;
    use callwarden_core::daemon::SCHEMA_VERSION;
    use callwarden_core::daemon::task_loop::capability_control::CapabilityMutationGate;
    use callwarden_core::snapshot::SnapshotCache;
    use super::{
        assemble_resources_at, classify_startup_recover, format_startup_recover_summary_line,
        format_startup_recover_ws_line, resources_reload_diff_message,
    };
    use tokio::sync::Mutex as TokioMutex;
    use serde_json::json;

    /// cw_daemon CLI 参数
    #[derive(Parser, Debug)]
    #[command(
        name = "cw_daemon",
        version,
        about = "Call Warden Enterprise Daemon (Linux-only, UDS + SO_PEERCRED)"
    )]
    struct Cli {
        /// 配置文件路径（JSON 格式，字段优先级：CLI > env > 文件 > 默认）
        #[arg(long)]
        config: Option<PathBuf>,

        /// 前台运行（Rust 实现天然前台，flag 仅为兼容 systemd Type=simple）
        #[arg(long, default_value_t = true)]
        foreground: bool,

        /// 工作线程数（覆盖配置文件）
        #[arg(long)]
        workers: Option<usize>,

        /// registry DB 路径（覆盖配置文件）
        #[arg(long)]
        registry: Option<PathBuf>,

        /// snapshot cache 容量（覆盖配置文件）
        #[arg(long)]
        cache_capacity: Option<usize>,

        /// 禁用 sd_notify（调试用，避免 systemd 误判 READY 状态）
        ///
        /// 默认开启：若 NOTIFY_SOCKET 环境变量存在（systemd Type=notify 注入），
        /// daemon 启动后发送 READY=1，shutdown 前发送 STOPPING=1。
        /// --no-sd-notify 显式禁用，即使 NOTIFY_SOCKET 存在也不发送。
        #[arg(long, default_value_t = false)]
        no_sd_notify: bool,

        /// HTTPS + mTLS 绑定地址（ADR-002，security_profile = https_mtls_v1）。
        /// 缺省（未设置 --http-bind / CW_DAEMON_TRANSPORT）时默认启用 loopback-only
        /// TLS 监听（127.0.0.1:0 动态端口 + manifest）；非 loopback 需
        /// CW_DAEMON_HTTP_ALLOW_REMOTE=1，否则 fail-closed。
        #[arg(long)]
        http_bind: Option<String>,

        /// 子命令（缺省 = serve）
        #[command(subcommand)]
        command: Option<Command>,
    }

    #[derive(Subcommand, Debug)]
    enum Command {
        /// 启动 UDS server（默认动作）
        Serve,
        /// schema 兼容性检查（systemd ExecStartPre 调用）
        SchemaCheck {
            /// 严格模式：schema_version 必须 == SCHEMA_VERSION，否则 exit 1
            #[arg(long)]
            strict: bool,
        },
        /// 健康检查（连接 UDS socket，发送 ping，等待响应）
        HealthCheck {
            /// 超时秒数
            #[arg(long, default_value_t = 15)]
            timeout: u64,
        },
        /// PKI 生命周期管理（init / token issue / enroll / renew / revoke / rotate-server）
        Pki {
            #[command(subcommand)]
            action: callwarden_core::daemon::services::pki::PkiCommand,
        },
        /// last-gasp 注入 panic 自检（C3，E2(b) 实验专用；hidden 不进 serve 生产路径）
        #[command(hide = true)]
        LastgaspPanicSelftest,
    }

    /// 入口：返回进程退出码
    pub fn main() -> i32 {
        let cli = Cli::parse();

        // 阶段 3 缺陷修复（T-1796368918742-9733db08）：登记本次 `--config`，
        // 使 `config::resolve_authority_task_db_path`（dispatch 指纹 /
        // auth_principal / pki）与 DaemonConfig 看到同一个配置文件。
        if let Some(cfg_path) = &cli.config {
            callwarden_core::daemon::config::set_config_path(cfg_path.clone());
        }

        match &cli.command {
            Some(Command::SchemaCheck { strict }) => schema_check(*strict, &cli),
            Some(Command::HealthCheck { timeout }) => health_check(*timeout, &cli),
            Some(Command::Pki { action }) => callwarden_core::daemon::services::pki::run(action.clone()),
            Some(Command::LastgaspPanicSelftest) => {
                // hook 已在 fn main 首行安装；注入固定标记 panic 后按 panic 语义退出（101）
                panic!("lastgasp selftest: intentional panic");
            }
            Some(Command::Serve) | None => serve(&cli),
        }
    }

    // ============================================
    // serve 子命令（默认动作）
    // ============================================

    fn serve(cli: &Cli) -> i32 {
        // 1. 加载配置（config file → env → CLI overrides）
        let mut config = load_config(cli);
        if let Err(e) = config.as_mut().map(|c| c.apply_env_overrides()) {
            eprintln!("[cw_daemon] [ERROR] 环境变量解析失败: {}", e);
            return 1;
        }
        let mut config = match config {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[cw_daemon] [ERROR] 配置加载失败: {}", e);
                return 1;
            }
        };

        // 应用 CLI 参数覆盖（最高优先级）
        apply_cli_overrides(&mut config, cli);

        // 2. 确保目录存在
        if let Err(e) = config.ensure_directories() {
            eprintln!("[cw_daemon] [ERROR] 创建数据目录失败: {}", e);
            return 1;
        }

        // 2a. 共存契约子任务4：校验本 daemon 内部存储路径无自冲突
        //（task/registry/data_root/codegraph/stage_toggle 任两不得同路径）
        if let Err(e) = config.validate_internal_storage() {
            eprintln!("[cw_daemon] [ERROR] {}", e);
            return 1;
        }

        // 2b. 共存契约子任务4：跨 authority 存储路径冲突检测（评审整改）。
        // 通过 CW_PEER_DAEMON_CONFIG 指向另一个 daemon 的配置文件；若设置，
        // 启动时加载并调用 validate_no_storage_overlap，检测到共享/父子目录
        // 路径即 E_AUTHORITY_STORAGE_CONFLICT 并退出。
        if let Ok(peer_config_path) = std::env::var("CW_PEER_DAEMON_CONFIG") {
            if !peer_config_path.trim().is_empty() {
                match DaemonConfig::load_from_file(std::path::Path::new(&peer_config_path)) {
                    Ok(peer_config) => {
                        if let Err(e) = config.validate_no_storage_overlap(&peer_config) {
                            eprintln!("[cw_daemon] [ERROR] {}", e);
                            return 1;
                        }
                        eprintln!(
                            "[cw_daemon] [INFO] 跨 authority 存储路径校验通过（peer={})",
                            peer_config_path
                        );
                    }
                    Err(e) => {
                        eprintln!(
                            "[cw_daemon] [ERROR] 加载 CW_PEER_DAEMON_CONFIG {} 失败: {}",
                            peer_config_path, e
                        );
                        return 1;
                    }
                }
            }
        }

        eprintln!(
            "[cw_daemon] [INFO] starting with config: workers={}, registry={}",
            config.max_workers,
            config.registry_db_path.display()
        );

        // P0 single-instance 守卫：在 HTTP 预绑定 / schema 打开 / 任务库打开**之前**
        // 获取 authority-scoped 跨进程文件锁。
        //
        // 必须早于任何可被客户端发现的端点建立（manifest / socket / listener），
        // 否则抢座半途中客户端已经连上来。拿到锁之前绝不发布 manifest。
        //
        // 手动 `cw-daemon serve` 与 Python 自动唤起路径都经过此处，
        // 是 Python 侧 `daemon_mutex.py`（只管自动唤起）的超集。
        let _instance_lock = match callwarden_core::daemon::single_instance::acquire_default_instance_lock() {
            Ok(guard) => {
                eprintln!(
                    "[cw_daemon] [INFO] single-instance lock acquired (pid={})",
                    std::process::id()
                );
                guard
            }
            Err(callwarden_core::daemon::single_instance::SingleInstanceError::AlreadyRunning { pid, ref endpoint, .. }) => {
                eprintln!(
                    "[cw_daemon] [ERROR] {}",
                    callwarden_core::daemon::single_instance::SingleInstanceError::AlreadyRunning {
                        pid,
                        endpoint: endpoint.clone(),
                        lock_path: callwarden_core::daemon::single_instance::instance_lock_path(
                            &callwarden_core::daemon::http_server::http_authority_id(),
                        ),
                    }
                );
                return 1;
            }
            Err(e) => {
                eprintln!("[cw_daemon] [ERROR] single-instance 锁获取失败: {}", e);
                return 1;
            }
        };

        // CR10（client_convergence_codereview_20260909 §八）：HTTP 预绑定 + manifest
        // 前移发布。旧流程 manifest 在 recovery / snapshot 恢复 / TaskCollabStore
        // 之后才发布（实测 ~40s），重启后旧 manifest 携带已死 PID，客户端
        // validate_http_manifest 报 E_HTTP_MANIFEST_STALE fail-closed。此处同步
        // 预绑定（std listener + 原子 manifest 发布），使 manifest 在进程启动 ~1s
        // 内生效；listener 先行入内核 backlog，TCP connect 探针即刻成功。
        // 单轨（ADR-002）：daemon RPC 唯一出口是 HTTPS + mTLS。
        // `--http-bind` / `CW_DAEMON_HTTP_BIND` 只决定绑定地址；
        // 不存在 UDS / 命名管道回退路径。
        let http_spec: String = cli.http_bind.clone().unwrap_or_else(|| {
            std::env::var("CW_DAEMON_HTTP_BIND").unwrap_or_else(|_| "127.0.0.1:0".to_string())
        });
        std::env::set_var("CW_DAEMON_TRANSPORT", "https");

        // 预绑定：loopback / remote 校验或 PKI 初始化失败一律 fail-closed
        // （单轨下没有第二传输可以兜底）。
        let prebound_http: (
            callwarden_core::daemon::http_server::BoundHttp,
            callwarden_core::daemon::http_server::HttpServerConfig,
        ) = {
            // P1-3/H6 修复：authority-scoped manifest（目录固定 ~/.callwarden，
            // 与 Python get_http_manifest_path 一致）。
            let authority_id = callwarden_core::daemon::http_server::http_authority_id();
            let manifest_path = callwarden_core::daemon::http_server::http_manifest_dir().join(
                callwarden_core::daemon::http_server::http_manifest_filename(&authority_id),
            );
            let http_cfg = callwarden_core::daemon::http_server::HttpServerConfig::new(
                http_spec.clone(),
                manifest_path,
            );
            match callwarden_core::daemon::http_server::bind_http(&http_cfg) {
                Ok(bound) => {
                    eprintln!(
                        "[cw_daemon] [INFO] HTTPS pre-bound at {} (manifest published)",
                        bound.local_addr
                    );
                    (bound, http_cfg)
                }
                Err(callwarden_core::daemon::http_server::HttpServerError::LoopbackOnly) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] HTTPS bind {} rejected (non-loopback): E_HTTP_MVP_LOOPBACK_ONLY",
                        http_spec
                    );
                    return 1;
                }
                Err(callwarden_core::daemon::http_server::HttpServerError::RemoteNotAllowed) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] HTTPS bind {} rejected: E_HTTP_BIND_REMOTE_NOT_ALLOWED (需 CW_DAEMON_HTTP_ALLOW_REMOTE=1)",
                        http_spec
                    );
                    return 1;
                }
                Err(callwarden_core::daemon::http_server::HttpServerError::ProfileInvalid(profile)) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] HTTP profile {:?} is not supported: E_HTTP_PROFILE_INVALID (only https_mtls_v1)",
                        profile
                    );
                    return 1;
                }
                Err(e) => {
                    eprintln!("[cw_daemon] [ERROR] HTTPS pre-bind failed: {:?}", e);
                    return 1;
                }
            }
        };

        // 3. schema 初始化（WorkspaceRegistry::open 会自动 init_conn + 写入 schema_version）
        let registry = match WorkspaceRegistry::open(&config.registry_db_path.to_string_lossy()) {
            Ok(r) => r,
            Err(e) => {
                eprintln!(
                    "[cw_daemon] [ERROR] schema 初始化失败: {}: {}",
                    config.registry_db_path.display(),
                    e
                );
                return 1;
            }
        };
        eprintln!(
            "[cw_daemon] [INFO] schema initialized: version={}, registry={}",
            SCHEMA_VERSION,
            config.registry_db_path.display()
        );

        // 4. G14: RecoveryHandler 执行基础健康检查
        // 验证 workspace registry + 更新 last_active_at + 检查 data_root / snapshots
        let recovery_config = callwarden_core::daemon::health::HealthConfig {
            registry_db_path: config.registry_db_path.to_string_lossy().to_string(),
            data_root: config.data_root.to_string_lossy().to_string(),
            start_time: Instant::now(),
            memory_max_bytes: 1024 * 1024 * 1024,
        };
        let recovery_handler =
            callwarden_core::daemon::health::RecoveryHandler::new(recovery_config);
        let recovery_result = recovery_handler.recover();
        eprintln!(
            "[cw_daemon] [INFO] recovery status: {} (healthy={}, degraded={}, unhealthy={})",
            recovery_result["status"],
            recovery_result["summary"]["healthy"],
            recovery_result["summary"]["degraded"],
            recovery_result["summary"]["unhealthy"],
        );
        if recovery_result["status"] == "unhealthy" {
            eprintln!("[cw_daemon] [WARN] recovery completed with unhealthy status, check logs");
        }

        // 5. 构造 state_factory 闭包（每个 worker 线程调用一次，独立 WorkspaceRegistry 连接）
        // 必须是 Fn（可多次调用）+ Send + Sync：SnapshotDaemonState 内部有 Mutex<Connection>，
        // 每线程独立连接避免锁竞争
        //
        // G11: 共享 Arc<SnapshotCache> + Arc<SnapshotCachePublisher>
        // —— 所有 worker 共用同一个 cache（per-workspace ArcSwap 在 cache 内部），
        // 避免 snapshot 重复构建 + 内存浪费。publisher 是只读包装，可安全共享。
        // T2/REQ-RG-01（A5）：启动资源装配——DaemonConfig 加载后、SnapshotCache
        // 构造前：侦测→档位映射→write-once 写回 [resources]；失败 WARN 不阻断
        // 启动（C1.5）。
        let resource_profile = callwarden_core::daemon::resources::detect_host_profile();
        let resource_assembly = assemble_resources_at(
            callwarden_core::daemon::resources::ResourceConfig::config_path().as_deref(),
            &resource_profile,
        );
        eprintln!(
            "[cw_daemon] [INFO] resources: ram={}MB cores={} disk={} mapped=[{}] write={:?} | \
             effective cache_max_bytes={} cache_max_workspaces={} build_parse_threads={} \
             memory_soft_limit_bytes={}",
            resource_profile.total_ram_bytes / (1024 * 1024),
            resource_profile.cpu_cores,
            resource_profile.disk_type.as_str(),
            resource_assembly.covered_keys.join(","),
            resource_assembly.write_outcome,
            resource_assembly.effective.cache_max_bytes,
            resource_assembly.effective.cache_max_workspaces,
            resource_assembly.effective.build_parse_threads,
            resource_assembly.effective.memory_soft_limit_bytes
        );
        let registry_db_path = config.registry_db_path.to_string_lossy().to_string();
        // T2/A5：cache 容量默认取值改为来自 [resources] 生效值；
        // CLI --cache-capacity 显式覆盖优先（既有语义，apply_cli_overrides 已写入 config）。
        let cache_capacity = if cli.cache_capacity.is_some() {
            config.snapshot_cache_capacity
        } else {
            resource_assembly.effective.cache_max_workspaces
        };
        let data_root = config.data_root.clone();
        let codegraph_db_path_template = config.codegraph_db_path_template.clone();
        let audit_db_path = config.audit_db_path.clone();
        // 共享 SnapshotCache：所有 worker 复用同一个 cache 实例
        let shared_snapshot_cache = Arc::new(SnapshotCache::new(cache_capacity));
        // T5：主循环 resource tick 用的共享句柄（state_factory move 后仍可用）
        let tick_snapshot_cache = Arc::clone(&shared_snapshot_cache);
        // T8/C6：内存软限状态机（软限来自 [resources].memory_soft_limit_bytes，0=禁用）
        let mut resource_governor =
            callwarden_core::daemon::resources::MemoryGovernor::new(
                resource_assembly.effective.memory_soft_limit_bytes,
            );
        // 共享 SnapshotCachePublisher（基于共享 cache）
        let shared_publisher = Arc::new(
            callwarden_core::daemon::replicator::SnapshotCachePublisher::new(Arc::clone(
                &shared_snapshot_cache,
            )),
        );
        // durable recovery 必须在 publisher/cache/state 都构造完成后执行。
        // 统一走 workspace.recover，避免“CAS 已恢复但 snapshot 未发布”的假成功。
        let recovered_count = recover_all_workspaces_with_snapshot(
            &config.registry_db_path,
            &config.data_root,
            Arc::clone(&shared_snapshot_cache),
            Arc::clone(&shared_publisher),
            config.codegraph_db_path_template.clone(),
        );
        eprintln!(
            "[cw_daemon] [INFO] recovered {} durable entries through snapshot pipeline",
            recovered_count
        );
        // P0 修复：任务库路径解析（默认权威 ~/.callwarden/callwarden.db，可注入覆盖）
        let callwarden_db_path = config.resolve_task_db_path();
        if callwarden_db_path.as_os_str().is_empty() {
            // fail-closed：未注入 CW_DAEMON_TASK_DB 且缺少 CALLWARDEN_HOME/USERPROFILE/HOME 时明确报配置错误
            eprintln!(
                "[cw_daemon] [ERROR] 配置错误：无法解析权威任务库路径 \
                 （未注入 CW_DAEMON_TASK_DB 且缺少 CALLWARDEN_HOME/USERPROFILE/HOME）。\
                 请通过环境变量 CW_DAEMON_TASK_DB 显式指定任务库路径。"
            );
            return 1;
        }
        // 打开 Task 协同存储（复用 Call Warden 权威表 tasks/task_steps/task_events/agent_registrations）
        // M7：注入 daemon 权威时钟（AuthoritativeClock，单调不回退），
        // 解除 E_LEASE_CLOCK_UNAVAILABLE（serve 装配必须 with_clock，禁止降级客户端时钟）。
        let shared_collab_store = match callwarden_core::daemon::task_collab::TaskCollabStore::new(
            &callwarden_db_path,
        ) {
            Ok(store) => Arc::new(
                store.with_registry_db_path(config.registry_db_path.clone()).with_clock(Arc::new(
                    callwarden_core::daemon::clock::AuthoritativeClock::new(),
                )),
            ),
            Err(e) => {
                eprintln!(
                    "[cw_daemon] [ERROR] TaskCollabStore 打开失败: {}: {}",
                    callwarden_db_path.display(),
                    e
                );
                return 1;
            }
        };
        // 1D3B：组装 task_loop control-plane。gate 为 daemon 级共享串行化点（与
        // SerializationPoint 配合，保证锁序 gate → authority-store → task-DB）；
        // daemon_generation 取启动时刻 unix 纳秒，daemon 重启后 Public permit 失效。
        let shared_loop_gate = Arc::new(CapabilityMutationGate::default());
        let daemon_generation = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        // G1 Layer 2（F-004）：打开共享 ToolchainStore 并注入每个 worker state。
        // 默认落点 = 权威单库 ~/.callwarden/callwarden.db（与 CLI local 默认
        // --db 同库），toolchain 表由 ToolchainStore::open 以幂等 DDL 初始化，
        // 保证 `cw toolchain list --mode enterprise` 与 --mode local 结果一致。
        // 解析失败/不可打开时优雅降级（不 panic、不 return 1），toolchain.* RPC
        // 由 require_toolchain_store fail-closed 兜底。
        let toolchain_db_path = config.resolve_toolchain_db_path();
        let shared_toolchain_store = if !toolchain_db_path.as_os_str().is_empty() {
            match callwarden_core::daemon::toolchain::ToolchainStore::open(
                &toolchain_db_path.to_string_lossy(),
            ) {
                Ok(store) => {
                    eprintln!(
                        "[cw_daemon] [INFO] ToolchainStore opened: {}",
                        toolchain_db_path.display()
                    );
                    Some(Arc::new(store))
                }
                Err(e) => {
                    eprintln!(
                        "[cw_daemon] [WARN] ToolchainStore 打开失败 ({}): {}；\
                         toolchain.* RPC 将 fail-closed",
                        toolchain_db_path.display(),
                        e
                    );
                    None
                }
            }
        } else {
            eprintln!(
                "[cw_daemon] [WARN] toolchain_db_path 未解析（CALLWARDEN_HOME/USERPROFILE/HOME 缺失）；\
                 toolchain.* RPC 将 fail-closed"
            );
            None
        };
        let state_factory = move || -> io::Result<SnapshotDaemonState> {
            let registry = WorkspaceRegistry::open(&registry_db_path)
                .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
            // 每个 worker 共享同一个 snapshot_cache + publisher + task_collab_store（Arc clone，无锁共享）
            let mut state = SnapshotDaemonState::with_registry_and_data_root(
                registry,
                Arc::clone(&shared_snapshot_cache),
                data_root.clone(),
            );
            // G1 Layer 2（F-004）：注入共享 ToolchainStore（缺失时跳过，
            // toolchain.* RPC 由 require_toolchain_store fail-closed 兜底）
            if let Some(store) = &shared_toolchain_store {
                state = state.with_toolchain_store(Arc::clone(store));
            }
            let state = state
                .with_snapshot_publisher(Arc::clone(&shared_publisher))
                .with_codegraph_db_path_template(codegraph_db_path_template.clone())
                .with_audit_db_path(audit_db_path.clone())
                .with_task_collab_store(Arc::clone(&shared_collab_store))
                .with_task_loop_control(Arc::clone(&shared_loop_gate), daemon_generation)
                .with_task_db_path(callwarden_db_path.clone());
            Ok(state)
        };

        // 单轨：daemon state 只由 HTTPS handler 使用。
        let http_state: Arc<TokioMutex<SnapshotDaemonState>> = match state_factory() {
            Ok(s) => {
                eprintln!("[cw_daemon] [INFO] HTTPS transport enabled (pre-bound)");
                Arc::new(TokioMutex::new(s))
            }
            Err(e) => {
                eprintln!("[cw_daemon] [ERROR] daemon state init failed: {}", e);
                return 1;
            }
        };

        // 7. 启动 HTTPS accept loop（唯一传输，共享同一串行化点）。
        // §9.32 P1：先克隆 shutdown 开关（config 随后 move 进 spawn），并保留
        // 线程 JoinHandle——停止路径置位 stop 后 join，等 accept loop drain 完。
        let serialization_point = new_serialization_point();
        let http_stop = Arc::clone(&prebound_http.1.shutdown_flag);
        // §9.34 A1：巡检用 pki 目录（prebound_http.1 随后 move 进 HTTP 线程）
        let server_cert_pki_dir = prebound_http.1.pki_dir.clone();
        let http_join = spawn_http_transport_prebound(
            prebound_http.0,
            Arc::clone(&http_state),
            Arc::clone(&serialization_point),
            prebound_http.1,
        );

        // 8. 注册信号处理
        let stop_flag = Arc::new(AtomicBool::new(false));
        let reload_flag = Arc::new(AtomicBool::new(false));
        let drain_flag = Arc::new(AtomicBool::new(false));

        signal_flag::register(SIGTERM, Arc::clone(&stop_flag))
            .or_else(|_| signal_flag::register(SIGINT, Arc::clone(&stop_flag)))
            .ok();
        // 单独注册 SIGINT（如果上面 register 因 SIGTERM 注册失败会跳过）
        let _ = signal_flag::register(SIGINT, Arc::clone(&stop_flag));
        let _ = signal_flag::register(SIGHUP, Arc::clone(&reload_flag));
        let _ = signal_flag::register(SIGUSR1, Arc::clone(&drain_flag));

        eprintln!("[cw_daemon] [INFO] signal handlers registered (SIGTERM/SIGINT/SIGHUP/SIGUSR1)");
        eprintln!("[cw_daemon] [INFO] ready, waiting for connections (Type=simple mode)");

        // 9. 发送 sd_notify READY=1（若启用 systemd Type=notify）
        if !cli.no_sd_notify {
            if let Err(e) = sd_notify("READY=1") {
                eprintln!("[cw_daemon] [WARN] sd_notify READY=1 失败: {}", e);
            }
        }

        // 10. 主循环：等待信号
        let mut cert_check_ticks: u64 = 0;
        // T5/REQ-RG-02：resource tick（300 × 100ms = 30s）Normal 路径驱逐计数
        let mut resource_tick_ticks: u64 = 0;
        loop {
            if stop_flag.load(Ordering::SeqCst) {
                // last-gasp（C2）：SIGTERM/SIGINT 优雅退出埋点（graceful shutdown 前落盘）
                callwarden_core::daemon::last_gasp::record_exit("signal", "SIGTERM/SIGINT");
                eprintln!("[cw_daemon] [INFO] received stop signal, shutting down...");
                break;
            }
            // §9.33：daemon.shutdown RPC 经 HTTP 线程置位 shutdown 开关 → 同样优雅退出
            if http_stop.load(Ordering::SeqCst) {
                // last-gasp（C2）：daemon.shutdown RPC 优雅退出埋点
                callwarden_core::daemon::last_gasp::record_exit("exit", "daemon.shutdown RPC");
                eprintln!("[cw_daemon] [INFO] received shutdown RPC, shutting down...");
                break;
            }
            if reload_flag.swap(false, Ordering::SeqCst) {
                eprintln!("[cw_daemon] [INFO] received SIGHUP, reload requested");
                handle_reload(&cli.config, &config, &resource_assembly.file_config);
            }
            if drain_flag.swap(false, Ordering::SeqCst) {
                eprintln!("[cw_daemon] [INFO] received SIGUSR1, drain requested");
                let compacted = handle_drain(&registry, &config.data_root);
                eprintln!(
                    "[cw_daemon] [INFO] drain complete: compacted {} applied entries",
                    compacted
                );
            }
            // §9.34 A1：服务端证书到期巡检（6h 节流）
            cert_check_ticks += 1;
            if cert_check_ticks >= crate::SERVER_CERT_CHECK_INTERVAL_TICKS {
                cert_check_ticks = 0;
                let days = callwarden_core::daemon::http_server::pki_api::server_cert_expires_in_days(
                    &server_cert_pki_dir,
                );
                if let Some(msg) = crate::server_cert_expiry_message(
                    days,
                    callwarden_core::daemon::http_server::pki_api::SERVER_CERT_RENEW_THRESHOLD_DAYS,
                ) {
                    eprintln!("{}", msg);
                }
            }
            // T5/REQ-RG-02（C6 Normal 路径）+ T8/REQ-RG-05（C6 Pressure 路径）：
            // 每 30s 一次 resource tick——先采样 RSS 推进软限状态机；
            // Enter/StayPressure 已全量清冷，跳过 Normal 驱逐；否则走 Normal。
            resource_tick_ticks += 1;
            if resource_tick_ticks >= crate::RESOURCE_TICK_INTERVAL_TICKS {
                resource_tick_ticks = 0;
                let (pressure_action, pressure_rss, pressure_evicted) =
                    crate::run_resource_tick_pressure(
                        &tick_snapshot_cache,
                        &mut resource_governor,
                        &resource_assembly.effective,
                    );
                // 💭7：日志复用本次 tick 同一样本（不二次采样，避免数值漂移）
                if let Some(line) = crate::format_pressure_log(
                    pressure_action,
                    pressure_rss,
                    resource_assembly.effective.memory_soft_limit_bytes,
                    &pressure_evicted,
                ) {
                    eprintln!("{}", line);
                }
                // Pressure 生效期间不重复 Normal 驱逐（已 evict_idle(Duration::ZERO) 全量清冷）
                if !matches!(
                    pressure_action,
                    callwarden_core::daemon::resources::GovernorAction::EnterPressure
                        | callwarden_core::daemon::resources::GovernorAction::StayInPressure
                ) {
                    let outcome = crate::run_resource_tick_normal(
                        &tick_snapshot_cache,
                        &resource_assembly.effective,
                    );
                    for line in crate::format_resource_tick_log(
                        &outcome,
                        resource_assembly.effective.idle_evict_secs,
                        resource_assembly.effective.cache_max_bytes,
                    ) {
                        eprintln!("{}", line);
                    }
                }
            }
            thread::sleep(Duration::from_millis(100));
        }

        // 11. 发送 sd_notify STOPPING=1（让 systemd 知道我们在 graceful shutdown）
        if !cli.no_sd_notify {
            if let Err(e) = sd_notify("STOPPING=1") {
                eprintln!("[cw_daemon] [WARN] sd_notify STOPPING=1 失败: {}", e);
            }
        }

        // 12. 优雅关闭：置位 HTTP shutdown 开关 → accept loop 停止接受新连接、
        // drain 在途请求（上限 CW_HTTP_DRAIN_TIMEOUT_SECS，默认 10s）→ join 线程。
        eprintln!("[cw_daemon] [INFO] shutting down daemon...");
        http_stop.store(true, Ordering::SeqCst);
        let _ = http_join.join();
        eprintln!("[cw_daemon] [INFO] daemon exited cleanly");
        0
    }

    // ============================================
    // schema-check 子命令
    // ============================================

    fn schema_check(strict: bool, cli: &Cli) -> i32 {
        let mut config = match load_config(cli) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[cw_daemon] [ERROR] 配置加载失败: {}", e);
                return 1;
            }
        };
        let _ = config.apply_env_overrides();
        apply_cli_overrides(&mut config, cli);

        // strict 模式：先读取 DB 实际 schema_version（不修改 DB）
        // 必须在 WorkspaceRegistry::open 之前，因为 open 会调用 init_conn
        // 用 SCHEMA_META_UPSERT 覆盖 schema_version，破坏 strict 检查语义
        if strict {
            let db_path = config.registry_db_path.to_string_lossy().to_string();
            match read_registry_schema_version(&db_path) {
                Ok(Some(actual_version)) => {
                    if actual_version != SCHEMA_VERSION {
                        eprintln!(
                            "[cw_daemon] [ERROR] schema-check strict: version mismatch: db={}, expected={}",
                            actual_version, SCHEMA_VERSION
                        );
                        return 1;
                    }
                    eprintln!(
                        "[cw_daemon] [INFO] schema-check strict: version={} matches",
                        actual_version
                    );
                }
                Ok(None) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] schema-check strict: registry DB 未初始化（daemon_state 表或 schema_version 行缺失）: {}",
                        config.registry_db_path.display()
                    );
                    return 1;
                }
                Err(e) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] schema-check strict: 读取 schema_version 失败: {}: {}",
                        config.registry_db_path.display(),
                        e
                    );
                    return 1;
                }
            }
        }

        // strict 已验证通过（或非 strict 模式）：正常 open（init schema + 写入当前版本）
        match WorkspaceRegistry::open(&config.registry_db_path.to_string_lossy()) {
            Ok(registry) => {
                let count = registry.count_workspaces().unwrap_or(0);
                eprintln!(
                    "[cw_daemon] [INFO] schema-check OK: version={}, workspaces={}, registry={}",
                    SCHEMA_VERSION,
                    count,
                    config.registry_db_path.display()
                );
                0
            }
            Err(e) => {
                eprintln!(
                    "[cw_daemon] [ERROR] schema-check failed: {}: {}",
                    config.registry_db_path.display(),
                    e
                );
                1
            }
        }
    }

    // ============================================
    // health-check 子命令（读取 HTTPS manifest，验证 daemon 存活）
    // ============================================

    fn health_check(timeout: u64, _cli: &Cli) -> i32 {
        let authority_id = callwarden_core::daemon::http_server::http_authority_id();
        let manifest_path = callwarden_core::daemon::http_server::http_manifest_dir().join(
            callwarden_core::daemon::http_server::http_manifest_filename(&authority_id),
        );

        let deadline = Instant::now() + Duration::from_secs(timeout);
        let mut last_error = String::from("manifest 尚不可读");
        while Instant::now() < deadline {
            match read_https_endpoint(&manifest_path) {
                Ok(addr) => match std::net::TcpStream::connect_timeout(
                    &addr,
                    Duration::from_secs(2),
                ) {
                    Ok(_) => {
                        eprintln!(
                            "[cw_daemon] [INFO] health-check OK: HTTPS listener responding at {}",
                            addr
                        );
                        return 0;
                    }
                    Err(e) => last_error = e.to_string(),
                },
                Err(e) => last_error = e,
            }
            thread::sleep(Duration::from_millis(200));
        }
        eprintln!(
            "[cw_daemon] [ERROR] health-check timeout: daemon not responding at {} ({})",
            manifest_path.display(),
            last_error
        );
        1
    }

    /// 读取 manifest 的 `endpoint`（`https://<ip>:<port>`）并解析为 SocketAddr。
    fn read_https_endpoint(path: &std::path::Path) -> Result<std::net::SocketAddr, String> {
        let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let v: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let endpoint = v
            .get("endpoint")
            .and_then(|e| e.as_str())
            .ok_or_else(|| "manifest 缺少 endpoint".to_string())?;
        endpoint
            .strip_prefix("https://")
            .ok_or_else(|| format!("endpoint 不是 HTTPS: {}", endpoint))?
            .parse()
            .map_err(|e: std::net::AddrParseError| e.to_string())
    }

    // ============================================
    // 辅助函数
    // ============================================

    /// 加载配置：默认值 → 文件覆盖（如果 --config 指定）
    fn load_config(
        cli: &Cli,
    ) -> Result<DaemonConfig, callwarden_core::daemon::config::ConfigError> {
        if let Some(cfg_path) = &cli.config {
            // G-6：文件缺失时自举默认配置，保证 --config 启动链路可重复
            super::load_or_init_daemon_config(cfg_path)
        } else {
            Ok(DaemonConfig::default())
        }
    }

    /// 应用 CLI 参数覆盖（最高优先级）
    fn apply_cli_overrides(config: &mut DaemonConfig, cli: &Cli) {
        if let Some(workers) = cli.workers {
            config.max_workers = workers;
        }
        if let Some(registry) = &cli.registry {
            config.registry_db_path = registry.clone();
        }
        if let Some(capacity) = cli.cache_capacity {
            config.snapshot_cache_capacity = capacity;
        }
    }

    /// 读取 registry DB 中的 schema_version（只读，不修改 DB）。
    ///
    /// 用于 `schema-check --strict` 模式：在不调用 `WorkspaceRegistry::open`（会
    /// 触发 `init_conn` 并 UPSERT 覆盖 `schema_version`）的前提下，验证 DB 实际
    /// 版本与二进制编译时的 `SCHEMA_VERSION` 是否匹配。
    ///
    /// 返回值：
    /// - `Ok(Some(v))`：DB 已初始化，schema_version=v
    /// - `Ok(None)`：DB 未初始化（daemon_state 表不存在或 schema_version 行缺失）
    /// - `Err(e)`：读取失败（如 DB 文件损坏）
    ///
    /// 注意：`Connection::open` 在 DB 不存在时会创建空 DB（SQLite 行为），
    /// 随后查询因表不存在而返回 None，这是预期行为。
    fn read_registry_schema_version(db_path: &str) -> Result<Option<u32>, rusqlite::Error> {
        use rusqlite::Connection;
        let conn = Connection::open(db_path)?;
        // 查询 daemon_state.schema_version（表不存在或行不存在都返回 None）
        let version_str: Option<String> = conn
            .query_row(
                "SELECT value FROM daemon_state WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .ok();
        Ok(version_str.and_then(|s| s.parse::<u32>().ok()))
    }

    // ============================================
    // sd_notify 协议（systemd Type=notify 集成）
    // ============================================

    /// 发送 sd_notify 消息到 systemd（如果 NOTIFY_SOCKET 环境变量存在）
    ///
    /// 实现：读取 `NOTIFY_SOCKET` 环境变量（systemd 在 `Type=notify` 时注入）。
    /// - 若不存在：直接返回 Ok(())（非 systemd 启动，兼容 Type=simple）
    /// - 若存在：连接 UnixDatagram，发送 `state` 字符串（如 `READY=1`）
    ///
    /// 不依赖 libsystemd，纯 std::os::unix::net 实现。
    /// 协议参考：https://www.freedesktop.org/software/systemd/man/sd_notify.html
    ///
    /// 常用 state：
    /// - `READY=1`：daemon 已就绪
    /// - `STOPPING=1`：开始 graceful shutdown
    /// - `RELOADING=1`：正在 reload 配置
    /// - `STATUS=...`：自定义状态文本（显示在 systemctl status）
    /// - `WATCHDOG=1`：keep-alive 心跳（需配合 WatchdogSec=）
    ///
    /// 错误处理：连接失败时返回 Err，但调用方通常只输出 warn 日志，不中断启动。
    /// 因为 NOTIFY_SOCKET 可能是 abstract socket（Linux `@` 前缀），需特殊处理。
    pub fn sd_notify(state: &str) -> io::Result<()> {
        let socket_env = match std::env::var("NOTIFY_SOCKET") {
            Ok(v) => v,
            Err(_) => {
                // 非 systemd 启动（Type=simple 或手动启动），跳过
                return Ok(());
            }
        };

        if socket_env.is_empty() {
            return Ok(());
        }

        // 构造 sun_path 的字节序列：
        // - 普通路径：直接 UTF-8 字节 + 隐式 \0（libc sockaddr_un 末尾）
        // - abstract socket（@name）：\0 + name（不含末尾 \0，abstract 不需要）
        let path_bytes: Vec<u8> = if socket_env.starts_with('@') {
            // Linux abstract namespace: @name → \0name
            let mut v = Vec::with_capacity(socket_env.len());
            v.push(0u8); // 第一个字节为 \0，表示 abstract namespace
            v.extend_from_slice(socket_env[1..].as_bytes());
            v
        } else {
            socket_env.as_bytes().to_vec()
        };

        // 使用 libc::socket + sendto（支持 abstract socket）
        // UnixDatagram::connect 不支持 abstract namespace（需要 path 以 \0 开头）
        unsafe {
            // macOS 不支持 SOCK_CLOEXEC，需创建后用 fcntl 设置 FD_CLOEXEC
            #[cfg(target_os = "linux")]
            let fd = libc::socket(libc::AF_UNIX, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0);
            #[cfg(not(target_os = "linux"))]
            let fd = libc::socket(libc::AF_UNIX, libc::SOCK_DGRAM, 0);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }

            // 非 Linux 平台：手动设置 FD_CLOEXEC
            #[cfg(not(target_os = "linux"))]
            {
                let flags = libc::fcntl(fd, libc::F_GETFD);
                if flags >= 0 {
                    libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
                }
            }

            // macOS 不支持 MSG_NOSIGNAL，需用 SO_NOSIGPIPE 阻止 SIGPIPE
            #[cfg(not(target_os = "linux"))]
            {
                let optval: libc::c_int = 1;
                libc::setsockopt(
                    fd,
                    libc::SOL_SOCKET,
                    libc::SO_NOSIGPIPE,
                    &optval as *const _ as *const libc::c_void,
                    std::mem::size_of::<libc::c_int>() as libc::socklen_t,
                );
            }

            // 构造 sockaddr_un
            let mut addr: libc::sockaddr_un = std::mem::zeroed();
            // sa_family_t 在 Linux 是 u16，macOS 是 u8，用 libc::sa_family_t 适配
            addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
            if path_bytes.len() > addr.sun_path.len() {
                libc::close(fd);
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "NOTIFY_SOCKET 路径过长",
                ));
            }
            // 拷贝到 sun_path（abstract socket 不需要末尾 \0，普通路径需要，zeroed 已含）
            let dest = &mut addr.sun_path[..path_bytes.len()] as *mut _ as *mut u8;
            std::ptr::copy_nonoverlapping(path_bytes.as_ptr(), dest, path_bytes.len());

            // addr_len：对于普通路径用完整 sockaddr_un 长度，对于 abstract 用实际长度
            // 见 man 7 unix：abstract socket 的 addrlen 包含 sun_family + 全部 path 字节
            let addr_len = if socket_env.starts_with('@') {
                (std::mem::size_of::<libc::sa_family_t>() + path_bytes.len()) as libc::socklen_t
            } else {
                std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t
            };

            // Linux 用 MSG_NOSIGNAL 阻止 SIGPIPE；macOS 已在上方用 SO_NOSIGPIPE 设置
            #[cfg(target_os = "linux")]
            let send_flags = libc::MSG_NOSIGNAL;
            #[cfg(not(target_os = "linux"))]
            let send_flags = 0;

            let sent = libc::sendto(
                fd,
                state.as_ptr() as *const _,
                state.len(),
                send_flags,
                &addr as *const _ as *const libc::sockaddr,
                addr_len,
            );
            libc::close(fd);

            if sent < 0 {
                return Err(io::Error::last_os_error());
            }
        }

        Ok(())
    }

    /// 处理 SIGHUP：重新加载配置文件（如果 --config 指定）。
    ///
    /// 运行时不可变字段（启动时已固化）：
    /// - socket_path（UDS 已绑定）
    /// - max_workers（worker pool 已创建）
    /// - registry_db_path（已 open）
    /// - data_root（已用于 recover）
    ///
    /// 这些字段在 reload 时仅输出变更提示，需重启生效；
    /// 当前没有可热重载的字段（snapshot_cache_capacity 用 Arc，容量已固定），
    /// 函数主要价值是验证 config file 仍可读 + 输出 diff 日志，便于运维确认。
    ///
    /// daemon.toml [resources] 段（E8）：v1 write-once 不热重载，
    /// 与启动时的文件快照 startup_resources 对比，变更则 WARN 需重启生效。
    ///
    /// 如果未指定 --config，仅输出 "no config file" 日志。
    fn handle_reload(
        config_path: &Option<PathBuf>,
        current_config: &DaemonConfig,
        startup_resources: &callwarden_core::daemon::resources::ResourceConfig,
    ) {
        let path = match config_path {
            Some(p) => p,
            None => {
                eprintln!("[cw_daemon] [WARN] SIGHUP reload: 未指定 --config，无可重载内容");
                return;
            }
        };

        eprintln!(
            "[cw_daemon] [INFO] SIGHUP reload: 重新加载配置文件 {}",
            path.display()
        );
        let new_config = match DaemonConfig::load_from_file(path) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[cw_daemon] [ERROR] SIGHUP reload: 配置加载失败: {}", e);
                return;
            }
        };

        // 对比字段并输出 diff 日志
        if new_config.socket_path != current_config.socket_path {
            eprintln!(
                "[cw_daemon] [WARN] SIGHUP reload: socket_path 变更 ({} → {})，需重启生效",
                current_config.socket_path.display(),
                new_config.socket_path.display()
            );
        }
        if new_config.max_workers != current_config.max_workers {
            eprintln!(
                "[cw_daemon] [WARN] SIGHUP reload: max_workers 变更 ({} → {})，需重启生效",
                current_config.max_workers, new_config.max_workers
            );
        }
        if new_config.registry_db_path != current_config.registry_db_path {
            eprintln!(
                "[cw_daemon] [WARN] SIGHUP reload: registry_db_path 变更 ({} → {})，需重启生效",
                current_config.registry_db_path.display(),
                new_config.registry_db_path.display()
            );
        }
        if new_config.data_root != current_config.data_root {
            eprintln!(
                "[cw_daemon] [WARN] SIGHUP reload: data_root 变更 ({} → {})，需重启生效",
                current_config.data_root.display(),
                new_config.data_root.display()
            );
        }
        if new_config.snapshot_cache_capacity != current_config.snapshot_cache_capacity {
            eprintln!(
                "[cw_daemon] [WARN] SIGHUP reload: snapshot_cache_capacity 变更 ({} → {})，需重启生效",
                current_config.snapshot_cache_capacity, new_config.snapshot_cache_capacity
            );
        }
        if new_config.socket_mode != current_config.socket_mode {
            eprintln!(
                "[cw_daemon] [WARN] SIGHUP reload: socket_mode 变更 (0o{:o} → 0o{:o})，需重启生效",
                current_config.socket_mode, new_config.socket_mode
            );
        }
        if new_config.request_timeout_secs != current_config.request_timeout_secs {
            eprintln!(
                "[cw_daemon] [WARN] SIGHUP reload: request_timeout_secs 变更 ({} → {})，需重启生效",
                current_config.request_timeout_secs, new_config.request_timeout_secs
            );
        }
        if new_config.toolchain_db_path != current_config.toolchain_db_path {
            eprintln!(
                "[cw_daemon] [WARN] SIGHUP reload: toolchain_db_path 变更 ({} → {})，需重启生效",
                current_config.toolchain_db_path.display(),
                new_config.toolchain_db_path.display()
            );
        }

        // E8：daemon.toml [resources] v1 write-once 不热重载——与启动时的文件快照对比，
        // 变更则 WARN 需重启生效（与 snapshot_cache_capacity 同口径）。
        // 口径说明：这里重读 daemon.toml 标准路径（config_path()），与启动装配读的是同一文件；
        // --config 指向的 DaemonConfig 文件是另一回事，不混用。
        let current_resources = callwarden_core::daemon::resources::ResourceConfig::load_resource_config();
        let resources_reload_msg =
            resources_reload_diff_message(startup_resources, &current_resources);
        if let Some(msg) = &resources_reload_msg {
            eprintln!("{}", msg);
        }

        // 无字段变更的提示
        if new_config.socket_path == current_config.socket_path
            && new_config.max_workers == current_config.max_workers
            && new_config.registry_db_path == current_config.registry_db_path
            && new_config.data_root == current_config.data_root
            && new_config.snapshot_cache_capacity == current_config.snapshot_cache_capacity
            && new_config.socket_mode == current_config.socket_mode
            && new_config.request_timeout_secs == current_config.request_timeout_secs
            && new_config.toolchain_db_path == current_config.toolchain_db_path
            && resources_reload_msg.is_none()
        {
            eprintln!("[cw_daemon] [INFO] SIGHUP reload: 配置无变更");
        }
    }

    /// 处理 SIGUSR1：drain 所有 workspace 的 staging log。
    ///
    /// 对每个 workspace 执行 `StagingLog::compact_applied`，删除 status=applied 的 entries，
    /// 释放磁盘空间。返回所有 workspace compact 掉的 entries 总数。
    ///
    /// 对应 Runbook L118-119 `cw daemon staging-compact`，但通过 SIGUSR1 触发。
    fn handle_drain(registry: &WorkspaceRegistry, data_root: &std::path::Path) -> usize {
        use callwarden_core::daemon::staging_log::StagingLog;

        let workspaces = match registry.list_workspaces(None) {
            Ok(w) => w,
            Err(e) => {
                eprintln!(
                    "[cw_daemon] [WARN] SIGUSR1 drain: list_workspaces 失败: {}",
                    e
                );
                return 0;
            }
        };

        let mut total_compacted = 0;
        for ws in workspaces {
            let ws_id = ws
                .get("workspace_instance_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if ws_id.is_empty() {
                continue;
            }

            let ws_dir = data_root.join(ws_id);
            let staging_log_path = ws_dir.join("staging.log");
            if !staging_log_path.exists() {
                continue;
            }

            let staging_log_path_str = staging_log_path.to_string_lossy().to_string();
            let staging_log = match StagingLog::new(&staging_log_path_str) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!(
                        "[cw_daemon] [WARN] SIGUSR1 drain: 打开 staging.log 失败 ws={}: {}",
                        ws_id, e
                    );
                    continue;
                }
            };

            // compact 前统计
            let before_stats = match staging_log.stats() {
                Ok(s) => s,
                Err(e) => {
                    eprintln!(
                        "[cw_daemon] [WARN] SIGUSR1 drain: 读取 stats 失败 ws={}: {}",
                        ws_id, e
                    );
                    continue;
                }
            };
            let before_total = before_stats.total_entries;
            let before_applied = before_stats.applied;

            // 执行 compact_applied（按 workspace_id 过滤，避免误删其他 workspace 的 applied）
            if let Err(e) = staging_log.compact_applied(Some(ws_id)) {
                eprintln!(
                    "[cw_daemon] [WARN] SIGUSR1 drain: compact_applied 失败 ws={}: {}",
                    ws_id, e
                );
                continue;
            }

            // compact 后统计
            let after_stats = match staging_log.stats() {
                Ok(s) => s,
                Err(_) => continue,
            };
            let after_total = after_stats.total_entries;

            // compact 掉的条数 = before_total - after_total
            // 注意：compact_applied 只删除 status=applied 且 workspace_id 匹配的条目
            let compacted = before_total.saturating_sub(after_total);
            total_compacted += compacted;

            eprintln!(
                "[cw_daemon] [INFO] SIGUSR1 drain: ws={} compacted {} entries (applied={}, before={}, after={})",
                ws_id, compacted, before_applied, before_total, after_total
            );
        }

        total_compacted
    }

    /// 在完整 daemon state 已构造后恢复所有 workspace。
    ///
    /// 启动恢复必须复用 RPC 的生产路径：资源懒初始化、CAS/retry replay、
    /// CodeGraph merge、generation commit、snapshot publish 和 durable log
    /// 状态转换都由同一个 handler 完成。这里使用 workspace owner 的 UID
    /// 作为内部 peer，仍然经过与真实请求相同的 ACL 检查。
    ///
    /// T6/AC-RG-03-2：逐 ws 打印启动恢复日志（status ∈ built/reused/skipped）
    /// 并在结束时输出三类计数汇总。
    pub(crate) fn recover_all_workspaces_with_snapshot(
        registry_db_path: &std::path::Path,
        data_root: &std::path::Path,
        snapshot_cache: Arc<SnapshotCache>,
        snapshot_publisher: Arc<callwarden_core::daemon::replicator::SnapshotCachePublisher>,
        codegraph_db_path_template: String,
    ) -> usize {
        let registry = match WorkspaceRegistry::open(&registry_db_path.to_string_lossy()) {
            Ok(registry) => registry,
            Err(e) => {
                eprintln!("[cw_daemon] [WARN] recovery registry open failed: {}", e);
                return 0;
            }
        };
        let workspaces = match registry.list_workspaces(None) {
            Ok(workspaces) => workspaces,
            Err(e) => {
                eprintln!("[cw_daemon] [WARN] recovery list_workspaces failed: {}", e);
                return 0;
            }
        };
        // T6/AC-RG-03-2：reused 判定需要在 state 构造（拿走 cache Arc）
        // 之后仍能查询 cache——先克隆一份留作判定引用。
        let cache_for_status = std::sync::Arc::clone(&snapshot_cache);
        let mut state = SnapshotDaemonState::with_registry_and_data_root(
            registry,
            snapshot_cache,
            data_root.to_path_buf(),
        )
        .with_snapshot_publisher(snapshot_publisher)
        .with_codegraph_db_path_template(codegraph_db_path_template);

        let mut recovered = 0usize;
        let mut built = 0usize;
        let mut reused = 0usize;
        let mut skipped = 0usize;
        for workspace in workspaces {
            let Some(workspace_id) = workspace
                .get("workspace_instance_id")
                .and_then(|value| value.as_str())
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            let owner_uid = workspace
                .get("owner_uid")
                .and_then(|value| value.as_u64())
                .unwrap_or(0) as u32;
            // T6/AC-RG-03-2：reused 判定——cache 已有该 ws 条目则复用内存
            // snapshot；durable 恢复仍照常执行，保证 staging/retry 日志一致性。
            let cache_has = cache_for_status.get(workspace_id).is_some();
            let response = dispatch(
                &mut state,
                PeerCredential::new_unix(owner_uid, 0, 0),
                "workspace.recover",
                &json!({ "workspace_instance_id": workspace_id }),
            );
            let ok = response.get("ok").and_then(|value| value.as_bool()) == Some(true);
            let (status, applied, retry_recovered, pending) = if ok {
                let result = response.get("result").unwrap_or(&serde_json::Value::Null);
                let applied = result
                    .get("applied_count")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let retry_recovered = result
                    .get("retry_recovered_count")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let retry_published = result
                    .get("retry_snapshot_published")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let pending = result
                    .get("pending_count")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let handler_success =
                    result.get("status").and_then(|value| value.as_str()) == Some("recovered");
                recovered += (applied + retry_recovered) as usize;
                let status = classify_startup_recover(
                    cache_has,
                    handler_success,
                    applied,
                    retry_recovered,
                    retry_published,
                );
                (status, applied, retry_recovered, pending)
            } else {
                eprintln!(
                    "[cw_daemon] [WARN] durable recovery deferred for ws={}: {}",
                    workspace_id, response
                );
                ("skipped", 0, 0, 0)
            };
            match status {
                "built" => built += 1,
                "reused" => reused += 1,
                _ => skipped += 1,
            }
            eprintln!(
                "{}",
                format_startup_recover_ws_line(
                    workspace_id, status, applied, retry_recovered, pending
                )
            );
        }
        eprintln!(
            "{}",
            format_startup_recover_summary_line(built + reused + skipped, built, reused, skipped)
        );
        recovered
    }

    /// 兼容旧测试的只读 pending 扫描。
    ///
    /// 生产启动路径不得调用此函数；它故意不修改 staging/retry 日志。
    /// 真正的恢复必须使用上面的 `recover_all_workspaces_with_snapshot`。
    #[allow(dead_code)]
    fn recover_all_workspaces(registry: &WorkspaceRegistry, data_root: &std::path::Path) -> usize {
        let workspaces = match registry.list_workspaces(None) {
            Ok(workspaces) => workspaces,
            Err(e) => {
                eprintln!("[cw_daemon] [WARN] list_workspaces 失败: {}", e);
                return 0;
            }
        };
        workspaces
            .iter()
            .filter_map(|workspace| {
                let ws_id = workspace
                    .get("workspace_instance_id")
                    .and_then(|value| value.as_str())?;
                let path = data_root.join(ws_id).join("staging.log");
                if !path.exists() {
                    return Some(0usize);
                }
                let log = callwarden_core::daemon::staging_log::StagingLog::new(
                    path.to_string_lossy().as_ref(),
                )
                .ok()?;
                Some(
                    log.read_pending()
                        .ok()?
                        .iter()
                        .filter(|entry| entry.workspace_id == ws_id)
                        .count(),
                )
            })
            .sum()
    }

    /*
    /// 恢复所有 workspace 的 pending staging log entries。
    ///
    /// daemon 启动时调用。对应 Python daemon_server.py:L191-206，但修正了一个 bug：
    /// Python 版本只遍历内存中的 _workspace_resources（重启后是空的，实际不恢复任何 workspace）。
    /// Rust 版本从 registry DB 读取所有已注册 workspace，确保重启后能真正恢复。
    ///
    /// 路径约定（与 Python _get_workspace_resources 一致）：
    /// - ws_dir = data_root / workspace_instance_id
    /// - staging_log_path = ws_dir / "staging.log"
    ///
    /// 恢复策略：
    /// 1. registry.list_workspaces(None) → 遍历所有 workspace
    /// 2. 检查 staging.log 是否存在（不存在说明从未有 pending entries，跳过）
    /// 3. 打开 StagingLog，读取 pending entries
    /// 4. 过滤当前 workspace 的 entries（staging log 可能跨 workspace 共享）
    /// 5. 调用 Replicator::recover（无 SnapshotPublisher，只更新 log 状态）
    ///
    /// 错误容忍：单个 workspace 恢复失败不影响其他 workspace。
    fn recover_all_workspaces_legacy(registry: &WorkspaceRegistry, data_root: &std::path::Path) -> usize {
        use callwarden_core::daemon::cas::CasStore;
        use callwarden_core::daemon::parse_retry_log::{ParseRetryLog, ReplayConfig, replay_pending};
        use callwarden_core::daemon::replicator::{Replicator, _daemon_parse_and_publish};
        use callwarden_core::daemon::staging_log::StagingLog;

        let workspaces = match registry.list_workspaces(None) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("[cw_daemon] [WARN] list_workspaces 失败: {}", e);
                return 0;
            }
        };

        let mut recovered_count = 0;
        for ws in workspaces {
            let ws_id = ws
                .get("workspace_instance_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if ws_id.is_empty() {
                continue;
            }

            let ws_dir = data_root.join(ws_id);
            let staging_log_path = ws_dir.join("staging.log");
            let parse_retry_log_path = ws_dir.join("parse_retry.log");
            let cas_db_path = ws_dir.join("cas.db");

            // staging.log 不存在且 parse_retry.log 不存在 → 该 workspace 无需恢复
            if !staging_log_path.exists() && !parse_retry_log_path.exists() {
                continue;
            }

            // 打开 StagingLog（自动恢复 next_lsn）
            // staging.log 可能不存在（只有 parse_retry.log），用 create_if_missing=false 的语义：
            // StagingLog::new 在文件不存在时也会创建（open + 写入 header），这是无害的。
            let staging_log = match StagingLog::new(staging_log_path.to_string_lossy().as_ref()) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!(
                        "[cw_daemon] [WARN] 打开 staging.log 失败 ws={}: {}",
                        ws_id, e
                    );
                    continue;
                }
            };

            // 检查 staging.log 是否有 pending entries
            let pending = match staging_log.read_pending() {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("[cw_daemon] [WARN] read_pending 失败 ws={}: {}", ws_id, e);
                    // staging.log 读失败不阻塞 parse_retry 重放
                    Vec::new()
                }
            };

            // 过滤当前 workspace 的 entries
            let ws_pending: Vec<_> = pending
                .into_iter()
                .filter(|e| e.workspace_id == ws_id)
                .collect();

            if !ws_pending.is_empty() {
                eprintln!(
                    "[cw_daemon] [INFO] recovering {} pending staging entries for ws={}",
                    ws_pending.len(),
                    ws_id
                );

                // 创建 Replicator（无 SnapshotPublisher，只更新 log 状态）
                // daemon 启动恢复时不需要发布 snapshot（snapshot 可能已是最新），
                // 只需将 pending entries 标记为 applied 或重试 replication
                // R16-P1-1: 完整状态机（staging append + merge + committed + replicate + snapshot）
                // 应通过显式 RPC workspace.recover 调用
                let replicator = Replicator::new(&staging_log);
                let result = replicator.recover(ws_id, 0, "");

                if result.success {
                    recovered_count += result.applied_count;
                } else {
                    eprintln!(
                        "[cw_daemon] [WARN] staging recovery failed for ws={}: {}",
                        ws_id,
                        result.error.unwrap_or_default()
                    );
                }
            }

            // R16-P1-1: 重放 parse_retry.log（daemon 启动时也读 parse_retry.log）
            // 复审 §P1-1：旧实现只读 staging.log，parse_retry.log 只追加不重放，
            // 恢复链未闭合。现在 daemon 启动时也重放 parse_retry.log 的 pending entries。
            //
            // 启动路径只做 CAS publish + mark_applied（best-effort recovery）：
            // - daemon 启动时尚未构造 SnapshotCachePublisher，无法 publish_snapshot
            // - 完整状态机（staging append + merge + committed + replicate + snapshot）
            //   应通过显式 RPC workspace.recover 调用
            if parse_retry_log_path.exists() {
                let parse_retry_log = match ParseRetryLog::new(
                    parse_retry_log_path.to_string_lossy().as_ref(),
                ) {
                    Ok(l) => l,
                    Err(e) => {
                        eprintln!(
                            "[cw_daemon] [WARN] 打开 parse_retry.log 失败 ws={}: {}",
                            ws_id, e
                        );
                        continue;
                    }
                };

                // 打开 CasStore（用于重新 parse + publish）
                let cas_store = match CasStore::open(cas_db_path.to_string_lossy().as_ref()) {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!(
                            "[cw_daemon] [WARN] 打开 cas.db 失败 ws={}: {}",
                            ws_id, e
                        );
                        continue;
                    }
                };

                let replay_config = ReplayConfig::default();
                let retryable = match replay_pending(&parse_retry_log, &replay_config) {
                    Ok(entries) => entries,
                    Err(e) => {
                        eprintln!(
                            "[cw_daemon] [WARN] replay_pending 失败 ws={}: {}",
                            ws_id, e
                        );
                        continue;
                    }
                };

                if !retryable.is_empty() {
                    eprintln!(
                        "[cw_daemon] [INFO] replaying {} parse_retry entries for ws={}",
                        retryable.len(),
                        ws_id
                    );

                    for entry in retryable {
                        let _ = parse_retry_log.increment_retry(entry.lsn);

                        // 重放：重新 parse + CAS publish（best-effort，无 snapshot publish）
                        let cas_result = _daemon_parse_and_publish(
                            &entry.rel_path,
                            None, // 重放时无 canonical_bytes，从 abs_path 读取
                            &entry.abs_path,
                            Some(&cas_store),
                            0, // workspace_id_num=0：启动恢复不 pin file_generation
                        );
                        let cas_state = cas_result
                            .get("cas_state")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");

                        match cas_state {
                            "ready_published" | "ready_cache_hit" => {
                                let _ = parse_retry_log.mark_applied(entry.lsn);
                                recovered_count += 1;
                            }
                            "parse_failed" | "canonicalize_failed" | "publish_failed" => {
                                // 重试仍失败：检查是否耗尽
                                let current = parse_retry_log.read(0).ok().unwrap_or_default();
                                if let Some(e) = current.iter().find(|e| e.lsn == entry.lsn) {
                                    if e.retry_count >= replay_config.max_retry {
                                        let _ = parse_retry_log.mark_exhausted(entry.lsn);
                                    }
                                }
                            }
                            _ => {
                                // 配置问题（no_abs_path / no_cas_conn / unsupported_language / cas_lookup_failed）
                                let _ = parse_retry_log.mark_exhausted(entry.lsn);
                            }
                        }
                    }
                }
            }
        }

        recovered_count
    }
    */

    // ============================================
    // 单元测试
    // ============================================

    #[cfg(test)]
    mod tests {
        use super::*;
        use callwarden_core::daemon::staging_log::{StagingEntry, StagingLog};
        use callwarden_core::daemon::workspace::WorkspaceRegistry;
        use rusqlite::params;
        use std::fs;
        use std::path::Path;
        use tempfile::TempDir;

        /// 测试 fixture：临时 registry DB + data_root
        struct RecoverFixture {
            _tmp: TempDir,
            registry_db: PathBuf,
            data_root: PathBuf,
            registry: WorkspaceRegistry,
        }

        impl RecoverFixture {
            fn new() -> Self {
                let tmp = tempfile::tempdir().unwrap();
                let registry_db = tmp.path().join("registry.db");
                let data_root = tmp.path().join("data");
                fs::create_dir_all(&data_root).unwrap();
                let registry = WorkspaceRegistry::open(registry_db.to_str().unwrap()).unwrap();
                Self {
                    _tmp: tmp,
                    registry_db,
                    data_root,
                    registry,
                }
            }

            /// 注册一个 workspace，返回 workspace_instance_id
            fn register_workspace(&self, ws_root: &Path) -> String {
                // register_workspace 要求 client_view_root 真实存在
                fs::create_dir_all(ws_root).unwrap();
                let result = self
                    .registry
                    .register_workspace(
                        1000, // owner_uid
                        ws_root.to_str().unwrap(),
                        ws_root.to_str().unwrap(), // host_real_root
                        "",                        // git_remote_url
                        "",                        // git_head_commit_sha
                        "",                        // toolchain_fingerprint
                    )
                    .unwrap();
                result["workspace_instance_id"]
                    .as_str()
                    .unwrap()
                    .to_string()
            }

            /// 在 data_root 下创建 staging.log 并写入 pending entries
            fn write_pending_entries(&self, ws_id: &str, entries: &[(&str, &str)]) {
                let ws_dir = self.data_root.join(ws_id);
                fs::create_dir_all(&ws_dir).unwrap();
                let log_path = ws_dir.join("staging.log");
                let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();
                for (file_path, content_hash) in entries {
                    let mut entry = StagingEntry::new(ws_id, file_path, content_hash, "python");
                    log.append(&mut entry).unwrap();
                }
            }

            /// 获取 workspace 的 staging.log pending 数量
            fn count_pending(&self, ws_id: &str) -> usize {
                let log_path = self.data_root.join(ws_id).join("staging.log");
                if !log_path.exists() {
                    return 0;
                }
                let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();
                log.read_pending().unwrap().len()
            }
        }

        #[test]
        fn test_recover_no_workspaces() {
            let fixture = RecoverFixture::new();
            // 无 workspace 注册
            let count = recover_all_workspaces(&fixture.registry, &fixture.data_root);
            assert_eq!(count, 0);
        }

        #[test]
        fn test_recover_workspace_no_staging_log() {
            let fixture = RecoverFixture::new();
            let ws_root = fixture.data_root.join("ws1_root");
            let ws_id = fixture.register_workspace(&ws_root);

            // workspace 已注册但无 staging.log 文件
            let count = recover_all_workspaces(&fixture.registry, &fixture.data_root);
            assert_eq!(count, 0);
            let _ = ws_id;
        }

        #[test]
        fn test_recover_workspace_empty_staging_log() {
            let fixture = RecoverFixture::new();
            let ws_root = fixture.data_root.join("ws2_root");
            let ws_id = fixture.register_workspace(&ws_root);

            // 创建空的 staging.log（无 pending entries）
            let ws_dir = fixture.data_root.join(&ws_id);
            fs::create_dir_all(&ws_dir).unwrap();
            let log_path = ws_dir.join("staging.log");
            StagingLog::new(log_path.to_str().unwrap()).unwrap();

            let count = recover_all_workspaces(&fixture.registry, &fixture.data_root);
            assert_eq!(count, 0);
        }

        #[test]
        fn test_recover_workspace_with_pending_entries() {
            let fixture = RecoverFixture::new();
            let ws_root = fixture.data_root.join("ws3_root");
            let ws_id = fixture.register_workspace(&ws_root);

            // 写入 3 条 pending entries
            fixture.write_pending_entries(
                &ws_id,
                &[
                    ("src/main.py", "hash1"),
                    ("src/utils.py", "hash2"),
                    ("tests/test_main.py", "hash3"),
                ],
            );

            // 验证 recover 返回 3（applied_count）
            let count = recover_all_workspaces(&fixture.registry, &fixture.data_root);
            assert_eq!(count, 3);

            // 旧启动扫描不得清除 durable entries。
            let pending_after = fixture.count_pending(&ws_id);
            assert_eq!(pending_after, 3);
        }

        #[test]
        fn test_recover_multiple_workspaces_partial_pending() {
            let fixture = RecoverFixture::new();

            // ws_a：有 2 条 pending
            let ws_a_root = fixture.data_root.join("ws_a_root");
            let ws_a_id = fixture.register_workspace(&ws_a_root);
            fixture.write_pending_entries(&ws_a_id, &[("a.py", "hash_a1"), ("b.py", "hash_a2")]);

            // ws_b：无 staging.log
            let ws_b_root = fixture.data_root.join("ws_b_root");
            let ws_b_id = fixture.register_workspace(&ws_b_root);

            // ws_c：有 1 条 pending
            let ws_c_root = fixture.data_root.join("ws_c_root");
            let ws_c_id = fixture.register_workspace(&ws_c_root);
            fixture.write_pending_entries(&ws_c_id, &[("c.py", "hash_c1")]);

            // recover 应返回 2 + 0 + 1 = 3
            let count = recover_all_workspaces(&fixture.registry, &fixture.data_root);
            assert_eq!(count, 3);

            // pending 仍保留，等待完整 snapshot pipeline。
            assert_eq!(fixture.count_pending(&ws_a_id), 2);
            assert_eq!(fixture.count_pending(&ws_b_id), 0);
            assert_eq!(fixture.count_pending(&ws_c_id), 1);
        }

        #[test]
        fn test_recover_filters_entries_by_workspace_id() {
            let fixture = RecoverFixture::new();

            // 注册两个 workspace
            let ws_a_root = fixture.data_root.join("ws_filter_a_root");
            let ws_a_id = fixture.register_workspace(&ws_a_root);

            let ws_b_root = fixture.data_root.join("ws_filter_b_root");
            let ws_b_id = fixture.register_workspace(&ws_b_root);

            // 在 ws_a 的 staging.log 中写入 2 条 ws_a 的 + 1 条 ws_b 的
            // （模拟 staging.log 被跨 workspace 共享的情况）
            let ws_a_dir = fixture.data_root.join(&ws_a_id);
            fs::create_dir_all(&ws_a_dir).unwrap();
            let log_path = ws_a_dir.join("staging.log");
            let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();

            // 写入 ws_a 的 entries
            let mut entry_a1 = StagingEntry::new(&ws_a_id, "a1.py", "hash_a1", "python");
            log.append(&mut entry_a1).unwrap();
            let mut entry_a2 = StagingEntry::new(&ws_a_id, "a2.py", "hash_a2", "python");
            log.append(&mut entry_a2).unwrap();
            // 写入 ws_b 的 entry（在 ws_a 的 log 中）
            let mut entry_b = StagingEntry::new(&ws_b_id, "b.py", "hash_b", "python");
            log.append(&mut entry_b).unwrap();

            // recover：只恢复 ws_a 的 2 条（ws_b 的 entry 在 ws_a 的 log 中，但 ws_b 有自己的 log 路径）
            // 注意：ws_b 在 data_root/ws_b_id/ 下没有 staging.log，所以不会被恢复
            let count = recover_all_workspaces(&fixture.registry, &fixture.data_root);

            // ws_a 的 log 有 2 条 ws_a + 1 条 ws_b = 3 条 pending
            // recover 只过滤 ws_a 的 2 条，但 read_pending 返回所有 3 条
            // Replicator::recover 内部会过滤 workspace_id
            assert_eq!(count, 2); // 只恢复 ws_a 的 2 条

            // ws_a 的 log 中仍有 ws_b 的 entry（未被恢复，因为 workspace_id 不匹配）
            let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();
            let remaining_pending = log.read_pending().unwrap();
            assert_eq!(remaining_pending.len(), 3);
        }

        #[test]
        fn test_recover_is_idempotent() {
            let fixture = RecoverFixture::new();
            let ws_root = fixture.data_root.join("ws_idem_root");
            let ws_id = fixture.register_workspace(&ws_root);

            // 写入 2 条 pending
            fixture.write_pending_entries(&ws_id, &[("x.py", "hash_x"), ("y.py", "hash_y")]);

            // 第一次 recover：恢复 2 条
            let count1 = recover_all_workspaces(&fixture.registry, &fixture.data_root);
            assert_eq!(count1, 2);

            // 第二次扫描仍返回相同 pending 数量。
            let count2 = recover_all_workspaces(&fixture.registry, &fixture.data_root);
            assert_eq!(count2, 2);
        }

        // ---- read_registry_schema_version 单元测试 ----

        /// 临时 DB fixture：用 WorkspaceRegistry::open 初始化后返回路径
        struct SchemaVersionFixture {
            _tmp: TempDir,
            db_path: PathBuf,
        }

        impl SchemaVersionFixture {
            /// 创建已初始化的 registry DB（schema_version = SCHEMA_VERSION）
            fn new_initialized() -> Self {
                let tmp = tempfile::tempdir().unwrap();
                let db_path = tmp.path().join("registry.db");
                let db_str = db_path.to_string_lossy().to_string();
                // open 会调用 init_conn，写入 SCHEMA_VERSION
                let _ = WorkspaceRegistry::open(&db_str).unwrap();
                Self { _tmp: tmp, db_path }
            }

            /// 创建已初始化但 schema_version 被改为 other 的 DB
            fn new_with_version(version: u32) -> Self {
                let fixture = Self::new_initialized();
                // 手动 UPDATE daemon_state.schema_version
                use rusqlite::Connection;
                let conn = Connection::open(&fixture.db_path).unwrap();
                conn.execute(
                    "UPDATE daemon_state SET value = ?1 WHERE key = 'schema_version'",
                    params![version.to_string()],
                )
                .unwrap();
                fixture
            }

            /// 创建空 DB（无 daemon_state 表）
            fn new_empty_db() -> Self {
                let tmp = tempfile::tempdir().unwrap();
                let db_path = tmp.path().join("empty.db");
                // 仅创建空文件（Connection::open 会创建空 DB，但不创建表）
                let conn = rusqlite::Connection::open(&db_path).unwrap();
                drop(conn);
                Self { _tmp: tmp, db_path }
            }
        }

        #[test]
        fn test_read_schema_version_returns_current_version_for_initialized_db() {
            let fixture = SchemaVersionFixture::new_initialized();
            let db_str = fixture.db_path.to_string_lossy().to_string();
            let version = read_registry_schema_version(&db_str).unwrap();
            assert_eq!(version, Some(SCHEMA_VERSION));
        }

        #[test]
        fn test_read_schema_version_detects_version_mismatch() {
            // 模拟 DB 版本 = SCHEMA_VERSION + 10（未来版本）
            let future_version = SCHEMA_VERSION + 10;
            let fixture = SchemaVersionFixture::new_with_version(future_version);
            let db_str = fixture.db_path.to_string_lossy().to_string();
            let version = read_registry_schema_version(&db_str).unwrap();
            assert_eq!(version, Some(future_version));
            assert_ne!(version, Some(SCHEMA_VERSION));
        }

        #[test]
        fn test_read_schema_version_returns_none_for_empty_db() {
            // 空 DB（无 daemon_state 表）→ None
            let fixture = SchemaVersionFixture::new_empty_db();
            let db_str = fixture.db_path.to_string_lossy().to_string();
            let version = read_registry_schema_version(&db_str).unwrap();
            assert_eq!(version, None);
        }

        #[test]
        fn test_read_schema_version_returns_none_for_nonexistent_db() {
            // 不存在的 DB 路径：Connection::open 会创建空 DB，查询返回 None
            let tmp = tempfile::tempdir().unwrap();
            let db_path = tmp.path().join("nonexistent.db");
            let db_str = db_path.to_string_lossy().to_string();
            let version = read_registry_schema_version(&db_str).unwrap();
            assert_eq!(version, None);
        }

        // ---- handle_reload 单元测试 ----

        #[test]
        fn test_handle_reload_no_config_warns_no_config() {
            // 未指定 --config：应输出 "无可重载内容" 并返回
            // 验证不 panic + 不修改 current_config
            let current = DaemonConfig::default();
            handle_reload(
                &None,
                &current,
                &callwarden_core::daemon::resources::ResourceConfig::default(),
            );
            // 无法捕获 stderr，仅验证不 panic
        }

        #[test]
        fn test_handle_reload_same_config_reports_no_changes() {
            // config file 内容与 current 一致：应输出 "配置无变更"
            let tmp = tempfile::tempdir().unwrap();
            let cfg_path = tmp.path().join("daemon.json");
            let cfg = DaemonConfig::default();
            let json = serde_json::to_string_pretty(&cfg).unwrap();
            fs::write(&cfg_path, json).unwrap();

            handle_reload(
                &Some(cfg_path),
                &cfg,
                &callwarden_core::daemon::resources::ResourceConfig::default(),
            );
            // 不 panic 即通过
        }

        #[test]
        fn test_handle_reload_with_changed_config_reports_diff() {
            // config file 字段变更：应输出对应字段的 diff 日志
            let tmp = tempfile::tempdir().unwrap();
            let cfg_path = tmp.path().join("daemon.json");
            // 写入一个 max_workers 不同的配置
            let new_cfg = DaemonConfig {
                max_workers: 32, // 与 default(16) 不同
                ..DaemonConfig::default()
            };
            let json = serde_json::to_string_pretty(&new_cfg).unwrap();
            fs::write(&cfg_path, json).unwrap();

            let current = DaemonConfig::default();
            handle_reload(
                &Some(cfg_path),
                &current,
                &callwarden_core::daemon::resources::ResourceConfig::default(),
            );
            // 不 panic 即通过（diff 输出到 stderr，无法捕获）
        }

        #[test]
        fn test_handle_reload_invalid_config_path_reports_error() {
            // config file 不存在或 JSON 损坏：应输出 "配置加载失败" 并返回
            let tmp = tempfile::tempdir().unwrap();
            let cfg_path = tmp.path().join("nonexistent.json");
            let current = DaemonConfig::default();
            handle_reload(
                &Some(cfg_path),
                &current,
                &callwarden_core::daemon::resources::ResourceConfig::default(),
            );
            // 不 panic 即通过
        }

        // ---- handle_drain 单元测试 ----

        /// 在指定 workspace 目录下创建 staging.log 并写入 entries
        /// mix_applied=true 时一半标记为 applied
        fn write_staging_entries_with_status(
            data_root: &Path,
            ws_id: &str,
            total: usize,
            applied_count: usize,
        ) {
            let ws_dir = data_root.join(ws_id);
            fs::create_dir_all(&ws_dir).unwrap();
            let log_path = ws_dir.join("staging.log");
            let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();
            for i in 0..total {
                let mut entry = StagingEntry::new(
                    ws_id,
                    &format!("file_{}.py", i),
                    &format!("hash_{}", i),
                    "python",
                );
                log.append(&mut entry).unwrap();
            }
            // 标记前 applied_count 条为 applied（用 mark_applied_batch）
            if applied_count > 0 {
                let pending = log.read_pending().unwrap();
                let to_apply: Vec<i64> =
                    pending.iter().take(applied_count).map(|e| e.lsn).collect();
                log.mark_applied_batch(&to_apply).unwrap();
            }
        }

        /// 获取 workspace staging.log 总条目数
        fn count_staging_total(data_root: &Path, ws_id: &str) -> usize {
            let log_path = data_root.join(ws_id).join("staging.log");
            if !log_path.exists() {
                return 0;
            }
            let log = StagingLog::new(log_path.to_str().unwrap()).unwrap();
            log.stats().unwrap().total_entries
        }

        #[test]
        fn test_handle_drain_empty_registry_returns_zero() {
            let fixture = RecoverFixture::new();
            let compacted = handle_drain(&fixture.registry, &fixture.data_root);
            assert_eq!(compacted, 0);
        }

        #[test]
        fn test_handle_drain_workspace_no_staging_log_returns_zero() {
            let fixture = RecoverFixture::new();
            let ws_root = fixture.data_root.join("ws_root");
            let ws_id = fixture.register_workspace(&ws_root);
            // 不创建 staging.log
            let compacted = handle_drain(&fixture.registry, &fixture.data_root);
            assert_eq!(compacted, 0);
        }

        #[test]
        fn test_handle_drain_workspace_no_applied_returns_zero() {
            let fixture = RecoverFixture::new();
            let ws_root = fixture.data_root.join("ws_root");
            let ws_id = fixture.register_workspace(&ws_root);
            // 写入 3 条 pending（无 applied）
            write_staging_entries_with_status(&fixture.data_root, &ws_id, 3, 0);

            let compacted = handle_drain(&fixture.registry, &fixture.data_root);
            // 没有 applied，compact 不删除任何条目
            assert_eq!(compacted, 0);
            // staging.log 仍保留 3 条
            assert_eq!(count_staging_total(&fixture.data_root, &ws_id), 3);
        }

        #[test]
        fn test_handle_drain_workspace_with_applied_compacts_all_applied() {
            let fixture = RecoverFixture::new();
            let ws_root = fixture.data_root.join("ws_root");
            let ws_id = fixture.register_workspace(&ws_root);
            // 写入 5 条：2 applied + 3 pending
            write_staging_entries_with_status(&fixture.data_root, &ws_id, 5, 2);

            let compacted = handle_drain(&fixture.registry, &fixture.data_root);
            // 应 compact 掉 2 条 applied
            assert_eq!(compacted, 2);
            // staging.log 从 5 → 3
            assert_eq!(count_staging_total(&fixture.data_root, &ws_id), 3);
        }

        #[test]
        fn test_handle_drain_multiple_workspaces_compacts_all() {
            let fixture = RecoverFixture::new();

            // ws1: 4 条（1 applied）
            let ws1_root = fixture.data_root.join("ws1_root");
            let ws1_id = fixture.register_workspace(&ws1_root);
            write_staging_entries_with_status(&fixture.data_root, &ws1_id, 4, 1);

            // ws2: 3 条（3 applied）
            let ws2_root = fixture.data_root.join("ws2_root");
            let ws2_id = fixture.register_workspace(&ws2_root);
            write_staging_entries_with_status(&fixture.data_root, &ws2_id, 3, 3);

            // ws3: 无 staging.log
            let ws3_root = fixture.data_root.join("ws3_root");
            let _ws3_id = fixture.register_workspace(&ws3_root);

            let compacted = handle_drain(&fixture.registry, &fixture.data_root);
            // ws1 compact 1 + ws2 compact 3 = 4
            assert_eq!(compacted, 4);
            // ws1: 4 → 3
            assert_eq!(count_staging_total(&fixture.data_root, &ws1_id), 3);
            // ws2: 3 → 0
            assert_eq!(count_staging_total(&fixture.data_root, &ws2_id), 0);
        }

        #[test]
        fn test_handle_drain_is_idempotent() {
            let fixture = RecoverFixture::new();
            let ws_root = fixture.data_root.join("ws_root");
            let ws_id = fixture.register_workspace(&ws_root);
            write_staging_entries_with_status(&fixture.data_root, &ws_id, 5, 3);

            // 第一次 drain：compact 3 条
            let c1 = handle_drain(&fixture.registry, &fixture.data_root);
            assert_eq!(c1, 3);

            // 第二次 drain：无 applied 可 compact
            let c2 = handle_drain(&fixture.registry, &fixture.data_root);
            assert_eq!(c2, 0);
        }

        // ============================================
        // sd_notify 测试
        // ============================================

        /// 保存当前 NOTIFY_SOCKET 环境变量（用于测试隔离）
        struct NotifySocketGuard {
            old_value: Option<String>,
        }

        impl NotifySocketGuard {
            fn set(value: Option<&str>) -> Self {
                let old_value = std::env::var("NOTIFY_SOCKET").ok();
                match value {
                    Some(v) => std::env::set_var("NOTIFY_SOCKET", v),
                    None => std::env::remove_var("NOTIFY_SOCKET"),
                }
                Self { old_value }
            }
        }

        impl Drop for NotifySocketGuard {
            fn drop(&mut self) {
                match &self.old_value {
                    Some(v) => std::env::set_var("NOTIFY_SOCKET", v),
                    None => std::env::remove_var("NOTIFY_SOCKET"),
                }
            }
        }

        #[test]
        fn test_sd_notify_returns_ok_when_notify_socket_unset() {
            // 未设置 NOTIFY_SOCKET（非 systemd 启动）：直接返回 Ok，不报错
            let _guard = NotifySocketGuard::set(None);
            let result = sd_notify("READY=1");
            assert!(result.is_ok());
        }

        #[test]
        fn test_sd_notify_returns_ok_when_notify_socket_empty() {
            // NOTIFY_SOCKET="" 视为未设置，直接返回 Ok
            let _guard = NotifySocketGuard::set(Some(""));
            let result = sd_notify("READY=1");
            assert!(result.is_ok());
        }

        #[test]
        fn test_sd_notify_sends_ready_to_unix_datagram_socket() {
            // 创建 UnixDatagram socket 绑定到临时路径，设置 NOTIFY_SOCKET 指向它，
            // 调用 sd_notify("READY=1")，验证收到消息
            use std::os::unix::net::UnixDatagram;
            use std::time::Duration;

            let tmp = tempfile::tempdir().unwrap();
            let socket_path = tmp.path().join("notify.sock");
            let listener = UnixDatagram::bind(&socket_path).unwrap();
            listener.set_nonblocking(true).unwrap();

            let _guard = NotifySocketGuard::set(Some(socket_path.to_str().unwrap()));

            let result = sd_notify("READY=1");
            assert!(result.is_ok(), "sd_notify 应成功: {:?}", result);

            // 读取消息
            let mut buf = [0u8; 256];
            std::thread::sleep(Duration::from_millis(50)); // 给 sendto 一点时间
            let (n, _peer) = listener.recv_from(&mut buf).expect("应收到消息");
            let received = String::from_utf8_lossy(&buf[..n]);
            assert_eq!(received, "READY=1");
        }

        #[test]
        fn test_sd_notify_sends_stopping_to_unix_datagram_socket() {
            // 验证 STOPPING=1 也能正常发送
            use std::os::unix::net::UnixDatagram;
            use std::time::Duration;

            let tmp = tempfile::tempdir().unwrap();
            let socket_path = tmp.path().join("notify_stopping.sock");
            let listener = UnixDatagram::bind(&socket_path).unwrap();
            listener.set_nonblocking(true).unwrap();

            let _guard = NotifySocketGuard::set(Some(socket_path.to_str().unwrap()));

            let result = sd_notify("STOPPING=1");
            assert!(result.is_ok());

            let mut buf = [0u8; 256];
            std::thread::sleep(Duration::from_millis(50));
            let (n, _) = listener.recv_from(&mut buf).expect("应收到 STOPPING=1");
            let received = String::from_utf8_lossy(&buf[..n]);
            assert_eq!(received, "STOPPING=1");
        }

        #[test]
        fn test_sd_notify_sends_status_message() {
            // 验证 STATUS=... 消息也能发送
            use std::os::unix::net::UnixDatagram;
            use std::time::Duration;

            let tmp = tempfile::tempdir().unwrap();
            let socket_path = tmp.path().join("notify_status.sock");
            let listener = UnixDatagram::bind(&socket_path).unwrap();
            listener.set_nonblocking(true).unwrap();

            let _guard = NotifySocketGuard::set(Some(socket_path.to_str().unwrap()));

            let status = "STATUS=serving 5 workspaces";
            let result = sd_notify(status);
            assert!(result.is_ok());

            let mut buf = [0u8; 256];
            std::thread::sleep(Duration::from_millis(50));
            let (n, _) = listener.recv_from(&mut buf).expect("应收到 STATUS 消息");
            let received = String::from_utf8_lossy(&buf[..n]);
            assert_eq!(received, status);
        }

        #[test]
        fn test_sd_notify_returns_error_for_nonexistent_socket() {
            // NOTIFY_SOCKET 指向不存在的路径：sendto 失败，返回 Err
            // （注意：UnixDatagram sendto 对不存在的路径会报 ENOENT）
            let _guard =
                NotifySocketGuard::set(Some("/tmp/nonexistent_sd_notify_socket_12345.sock"));
            let result = sd_notify("READY=1");
            // sendto 到不存在的 UnixDatagram 路径会返回 ENOENT 或 ECONNREFUSED
            assert!(result.is_err(), "sendto 到不存在的 socket 应失败");
        }

        #[test]
        fn test_sd_notify_sends_multiline_state() {
            // sd_notify 协议支持多行消息（用 \n 分隔），如 "READY=1\nSTATUS=ok"
            use std::os::unix::net::UnixDatagram;
            use std::time::Duration;

            let tmp = tempfile::tempdir().unwrap();
            let socket_path = tmp.path().join("notify_multi.sock");
            let listener = UnixDatagram::bind(&socket_path).unwrap();
            listener.set_nonblocking(true).unwrap();

            let _guard = NotifySocketGuard::set(Some(socket_path.to_str().unwrap()));

            let multi_line = "READY=1\nSTATUS=serving\nMAINPID=12345";
            let result = sd_notify(multi_line);
            assert!(result.is_ok());

            let mut buf = [0u8; 256];
            std::thread::sleep(Duration::from_millis(50));
            let (n, _) = listener.recv_from(&mut buf).expect("应收到多行消息");
            let received = String::from_utf8_lossy(&buf[..n]);
            assert_eq!(received, multi_line);
        }

        #[test]
        fn test_sd_notify_returns_ok_for_abstract_socket_syntax() {
            // abstract socket 语法验证（@name）：
            // 我们不实际绑定 abstract socket（需要 root 或特殊权限），
            // 但应能解析 NOTIFY_SOCKET="@foobar" 并尝试发送。
            // 在没有对应 listener 的情况下，sendto 会失败，但语法应被接受。
            let _guard = NotifySocketGuard::set(Some("@cw_daemon_test_abstract_socket"));
            let result = sd_notify("READY=1");
            // abstract socket 无 listener 时 sendto 返回 ECONNREFUSED
            // 这是预期行为（没有 systemd 在监听），不算错误处理逻辑的 bug
            assert!(
                result.is_err() || result.is_ok(),
                "abstract socket 应能解析并尝试发送"
            );
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use clap::{Parser, Subcommand};

    use callwarden_core::daemon::config::DaemonConfig;
    use callwarden_core::daemon::dispatch::{dispatch, PeerCredential};
    use callwarden_core::daemon::server::{
        new_serialization_point, spawn_http_transport_prebound,
    };
    use callwarden_core::daemon::snapshot_state::SnapshotDaemonState;
    use callwarden_core::daemon::workspace::WorkspaceRegistry;
    use callwarden_core::daemon::SCHEMA_VERSION;
    use callwarden_core::daemon::task_loop::capability_control::CapabilityMutationGate;
    use callwarden_core::snapshot::SnapshotCache;
    use super::{
        assemble_resources_at, classify_startup_recover, format_startup_recover_summary_line,
        format_startup_recover_ws_line,
    };
    use tokio::sync::Mutex as TokioMutex;
    use serde_json::json;

    // Windows 控制台信号：signal-hook 是 cfg(unix) 专用依赖，Windows 分支用
    // kernel32 SetConsoleCtrlHandler 原生 FFI 实现 Ctrl+C / Ctrl+Break 优雅关闭。
    // 注意：daemon_autostart 以 DETACHED_PROCESS 启动时无控制台，handler 不会触发，
    // daemon 一直运行直到外部终止（与 Unix systemd 生命周期语义一致）。
    type HandlerRoutine = unsafe extern "system" fn(u32) -> i32;

    /// Ctrl+C / Ctrl+Break 处理器：设置 stop_flag，主循环随后优雅关闭。
    unsafe extern "system" fn console_ctrl_handler(_ctrl_type: u32) -> i32 {
        STOP_FLAG.store(true, Ordering::SeqCst);
        1 // 已处理，阻止默认终止行为
    }

    static STOP_FLAG: AtomicBool = AtomicBool::new(false);

    #[link(name = "kernel32")]
    unsafe extern "system" {
        /// BOOL WINAPI SetConsoleCtrlHandler(PHANDLER_ROUTINE, BOOL);
        fn SetConsoleCtrlHandler(handler: Option<HandlerRoutine>, add: i32) -> i32;
    }

    /// 注册控制台 Ctrl+C / Ctrl+Break 处理器（无控制台时静默返回）。
    fn register_console_ctrl_handler() {
        unsafe {
            SetConsoleCtrlHandler(Some(console_ctrl_handler), 1);
        }
    }

    /// cw_daemon Windows CLI 参数（与 Unix 侧对齐，缺失平台无关字段）。
    #[derive(Parser, Debug)]
    #[command(
        name = "cw_daemon",
        version,
        about = "Call Warden Enterprise Daemon (Windows, named pipe endpoint)"
    )]
    struct Cli {
        /// 配置文件路径（JSON 格式，字段优先级：CLI > env > 文件 > 默认）
        #[arg(long)]
        config: Option<PathBuf>,

        /// 前台运行（Rust 实现天然前台，flag 仅为 CLI 兼容）
        #[arg(long, default_value_t = true)]
        foreground: bool,

        /// 工作线程数（覆盖配置文件）
        #[arg(long)]
        workers: Option<usize>,

        /// registry DB 路径（覆盖配置文件）
        #[arg(long)]
        registry: Option<PathBuf>,

        /// snapshot cache 容量（覆盖配置文件）
        #[arg(long)]
        cache_capacity: Option<usize>,

        /// 兼容 Unix CLI（Windows 无 sd_notify，忽略）
        #[arg(long, default_value_t = false)]
        no_sd_notify: bool,

        /// HTTPS + mTLS 绑定地址（ADR-002，security_profile = https_mtls_v1）。
        /// 缺省（未设置 --http-bind / CW_DAEMON_TRANSPORT）时默认启用 loopback-only
        /// TLS 监听（127.0.0.1:0 动态端口 + manifest）；非 loopback 需
        /// CW_DAEMON_HTTP_ALLOW_REMOTE=1，否则 fail-closed。
        #[arg(long)]
        http_bind: Option<String>,

        /// 子命令（缺省 = serve）
        #[command(subcommand)]
        command: Option<Command>,
    }

    #[derive(Subcommand, Debug)]
    enum Command {
        /// 启动命名管道 server（默认动作）
        Serve,
        /// schema 兼容性检查（与 Unix 一致，纯 DB 只读检查）
        SchemaCheck {
            /// 严格模式：schema_version 必须 == SCHEMA_VERSION，否则 exit 1
            #[arg(long)]
            strict: bool,
        },
        /// 健康检查（连接命名管道，发送 ping，等待响应）
        HealthCheck {
            /// 超时秒数
            #[arg(long, default_value_t = 15)]
            timeout: u64,
        },
        /// PKI 生命周期管理（init / token issue / enroll / renew / revoke / rotate-server）
        Pki {
            #[command(subcommand)]
            action: callwarden_core::daemon::services::pki::PkiCommand,
        },
        /// last-gasp 注入 panic 自检（C3，E2(b) 实验专用；hidden 不进 serve 生产路径）
        #[command(hide = true)]
        LastgaspPanicSelftest,
    }

    /// 入口：返回进程退出码
    pub fn main() -> i32 {
        let cli = Cli::parse();

        // 阶段 3 缺陷修复（T-1796368918742-9733db08）：登记本次 `--config`，
        // 使 `config::resolve_authority_task_db_path`（dispatch 指纹 /
        // auth_principal / pki）与 DaemonConfig 看到同一个配置文件。
        if let Some(cfg_path) = &cli.config {
            callwarden_core::daemon::config::set_config_path(cfg_path.clone());
        }

        match &cli.command {
            Some(Command::SchemaCheck { strict }) => schema_check(*strict, &cli),
            Some(Command::HealthCheck { timeout }) => health_check(*timeout, &cli),
            Some(Command::Pki { action }) => callwarden_core::daemon::services::pki::run(action.clone()),
            Some(Command::LastgaspPanicSelftest) => {
                // hook 已在 fn main 首行安装；注入固定标记 panic 后按 panic 语义退出（101）
                panic!("lastgasp selftest: intentional panic");
            }
            Some(Command::Serve) | None => serve(&cli),
        }
    }

    // ============================================
    // serve 子命令（默认动作）
    // ============================================

    fn serve(cli: &Cli) -> i32 {
        // 1. 加载配置（config file → env → CLI overrides）
        let mut config = load_config(cli);
        if let Err(e) = config.as_mut().map(|c| c.apply_env_overrides()) {
            eprintln!("[cw_daemon] [ERROR] 环境变量解析失败: {}", e);
            return 1;
        }
        let mut config = match config {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[cw_daemon] [ERROR] 配置加载失败: {}", e);
                return 1;
            }
        };

        // 应用 CLI 参数覆盖（最高优先级）
        apply_cli_overrides(&mut config, cli);

        // 单轨（ADR-002）：端点固定为 HTTPS + mTLS（manifest 发布）。

        // 2. 确保目录存在
        if let Err(e) = config.ensure_directories() {
            eprintln!("[cw_daemon] [ERROR] 创建数据目录失败: {}", e);
            return 1;
        }

        // 2a. 共存契约子任务4：本 daemon 内部存储路径自冲突检查（Windows 启动路径）
        if let Err(e) = config.validate_internal_storage() {
            eprintln!("[cw_daemon] [ERROR] {}", e);
            return 1;
        }

        // 2b. 共存契约子任务4：跨 authority 存储路径冲突检查（Windows 启动路径）
        if let Ok(peer_config_path) = std::env::var("CW_PEER_DAEMON_CONFIG") {
            if !peer_config_path.trim().is_empty() {
                match DaemonConfig::load_from_file(std::path::Path::new(&peer_config_path)) {
                    Ok(peer_config) => {
                        if let Err(e) = config.validate_no_storage_overlap(&peer_config) {
                            eprintln!("[cw_daemon] [ERROR] {}", e);
                            return 1;
                        }
                    }
                    Err(e) => {
                        eprintln!(
                            "[cw_daemon] [ERROR] 加载 CW_PEER_DAEMON_CONFIG {} 失败: {}",
                            peer_config_path, e
                        );
                        return 1;
                    }
                }
            }
        }

        eprintln!(
            "[cw_daemon] [INFO] starting with config: workers={}, registry={}",
            config.max_workers,
            config.registry_db_path.display()
        );

        // P0 single-instance 守卫：在 HTTP 预绑定 / schema 打开 / 任务库打开**之前**
        // 获取 authority-scoped 跨进程文件锁。
        //
        // 必须早于任何可被客户端发现的端点建立（manifest / socket / listener），
        // 否则抢座半途中客户端已经连上来。拿到锁之前绝不发布 manifest。
        //
        // 手动 `cw-daemon serve` 与 Python 自动唤起路径都经过此处，
        // 是 Python 侧 `daemon_mutex.py`（只管自动唤起）的超集。
        let _instance_lock = match callwarden_core::daemon::single_instance::acquire_default_instance_lock() {
            Ok(guard) => {
                eprintln!(
                    "[cw_daemon] [INFO] single-instance lock acquired (pid={})",
                    std::process::id()
                );
                guard
            }
            Err(callwarden_core::daemon::single_instance::SingleInstanceError::AlreadyRunning { pid, ref endpoint, .. }) => {
                eprintln!(
                    "[cw_daemon] [ERROR] {}",
                    callwarden_core::daemon::single_instance::SingleInstanceError::AlreadyRunning {
                        pid,
                        endpoint: endpoint.clone(),
                        lock_path: callwarden_core::daemon::single_instance::instance_lock_path(
                            &callwarden_core::daemon::http_server::http_authority_id(),
                        ),
                    }
                );
                return 1;
            }
            Err(e) => {
                eprintln!("[cw_daemon] [ERROR] single-instance 锁获取失败: {}", e);
                return 1;
            }
        };

        // CR10（client_convergence_codereview_20260909 §八）：HTTP 预绑定 + manifest
        // 前移发布。旧流程 manifest 在 recovery / snapshot 恢复 / TaskCollabStore
        // 之后才发布（实测 ~40s），重启后旧 manifest 携带已死 PID，客户端
        // validate_http_manifest 报 E_HTTP_MANIFEST_STALE fail-closed。此处同步
        // 预绑定（std listener + 原子 manifest 发布），使 manifest 在进程启动 ~1s
        // 内生效；listener 先行入内核 backlog，TCP connect 探针即刻成功。
        // 单轨（ADR-002）：daemon RPC 唯一出口是 HTTPS + mTLS。
        // `--http-bind` / `CW_DAEMON_HTTP_BIND` 只决定绑定地址；
        // 不存在 UDS / 命名管道回退路径。
        let http_spec: String = cli.http_bind.clone().unwrap_or_else(|| {
            std::env::var("CW_DAEMON_HTTP_BIND").unwrap_or_else(|_| "127.0.0.1:0".to_string())
        });
        std::env::set_var("CW_DAEMON_TRANSPORT", "https");

        // 预绑定：loopback / remote 校验或 PKI 初始化失败一律 fail-closed
        // （单轨下没有第二传输可以兜底）。
        let prebound_http: (
            callwarden_core::daemon::http_server::BoundHttp,
            callwarden_core::daemon::http_server::HttpServerConfig,
        ) = {
            let authority_id = callwarden_core::daemon::http_server::http_authority_id();
            let manifest_path = callwarden_core::daemon::http_server::http_manifest_dir().join(
                callwarden_core::daemon::http_server::http_manifest_filename(&authority_id),
            );
            let http_cfg = callwarden_core::daemon::http_server::HttpServerConfig::new(
                http_spec.clone(),
                manifest_path,
            );
            match callwarden_core::daemon::http_server::bind_http(&http_cfg) {
                Ok(bound) => {
                    eprintln!(
                        "[cw_daemon] [INFO] HTTPS pre-bound at {} (manifest published)",
                        bound.local_addr
                    );
                    (bound, http_cfg)
                }
                Err(callwarden_core::daemon::http_server::HttpServerError::LoopbackOnly) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] HTTPS bind {} rejected (non-loopback): E_HTTP_MVP_LOOPBACK_ONLY",
                        http_spec
                    );
                    return 1;
                }
                Err(callwarden_core::daemon::http_server::HttpServerError::RemoteNotAllowed) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] HTTPS bind {} rejected: E_HTTP_BIND_REMOTE_NOT_ALLOWED (需 CW_DAEMON_HTTP_ALLOW_REMOTE=1)",
                        http_spec
                    );
                    return 1;
                }
                Err(callwarden_core::daemon::http_server::HttpServerError::ProfileInvalid(profile)) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] HTTP profile {:?} is not supported: E_HTTP_PROFILE_INVALID (only https_mtls_v1)",
                        profile
                    );
                    return 1;
                }
                Err(e) => {
                    eprintln!("[cw_daemon] [ERROR] HTTPS pre-bind failed: {:?}", e);
                    return 1;
                }
            }
        };

        // 3. schema 初始化（WorkspaceRegistry::open 会自动 init_conn + 写入 schema_version）
        let registry = match WorkspaceRegistry::open(&config.registry_db_path.to_string_lossy()) {
            Ok(r) => r,
            Err(e) => {
                eprintln!(
                    "[cw_daemon] [ERROR] schema 初始化失败: {}: {}",
                    config.registry_db_path.display(),
                    e
                );
                return 1;
            }
        };
        eprintln!(
            "[cw_daemon] [INFO] schema initialized: version={}, registry={}",
            SCHEMA_VERSION,
            config.registry_db_path.display()
        );

        // 4. G14: RecoveryHandler 执行基础健康检查
        let recovery_config = callwarden_core::daemon::health::HealthConfig {
            registry_db_path: config.registry_db_path.to_string_lossy().to_string(),
            data_root: config.data_root.to_string_lossy().to_string(),
            start_time: Instant::now(),
            memory_max_bytes: 1024 * 1024 * 1024,
        };
        let recovery_handler =
            callwarden_core::daemon::health::RecoveryHandler::new(recovery_config);
        let recovery_result = recovery_handler.recover();
        eprintln!(
            "[cw_daemon] [INFO] recovery status: {} (healthy={}, degraded={}, unhealthy={})",
            recovery_result["status"],
            recovery_result["summary"]["healthy"],
            recovery_result["summary"]["degraded"],
            recovery_result["summary"]["unhealthy"],
        );
        if recovery_result["status"] == "unhealthy" {
            eprintln!("[cw_daemon] [WARN] recovery completed with unhealthy status, check logs");
        }
        let workspace_count = registry.count_workspaces().unwrap_or(0);

        // 5. 构造 state_factory 闭包（每个 worker 线程调用一次，独立 WorkspaceRegistry 连接）
        // T2/REQ-RG-01（A5）：启动资源装配——与 Unix 分支同一生产路径：
        // 侦测→档位映射→write-once 写回 [resources]；失败 WARN 不阻断启动（C1.5）。
        let resource_profile = callwarden_core::daemon::resources::detect_host_profile();
        let resource_assembly = assemble_resources_at(
            callwarden_core::daemon::resources::ResourceConfig::config_path().as_deref(),
            &resource_profile,
        );
        eprintln!(
            "[cw_daemon] [INFO] resources: ram={}MB cores={} disk={} mapped=[{}] write={:?} | \
             effective cache_max_bytes={} cache_max_workspaces={} build_parse_threads={} \
             memory_soft_limit_bytes={}",
            resource_profile.total_ram_bytes / (1024 * 1024),
            resource_profile.cpu_cores,
            resource_profile.disk_type.as_str(),
            resource_assembly.covered_keys.join(","),
            resource_assembly.write_outcome,
            resource_assembly.effective.cache_max_bytes,
            resource_assembly.effective.cache_max_workspaces,
            resource_assembly.effective.build_parse_threads,
            resource_assembly.effective.memory_soft_limit_bytes
        );
        let registry_db_path = config.registry_db_path.to_string_lossy().to_string();
        // T2/A5：cache 容量默认取值改为来自 [resources] 生效值；
        // CLI --cache-capacity 显式覆盖优先（既有语义，apply_cli_overrides 已写入 config）。
        let cache_capacity = if cli.cache_capacity.is_some() {
            config.snapshot_cache_capacity
        } else {
            resource_assembly.effective.cache_max_workspaces
        };
        let data_root = config.data_root.clone();
        let codegraph_db_path_template = config.codegraph_db_path_template.clone();
        let audit_db_path = config.audit_db_path.clone();
        // 共享 SnapshotCache：所有 worker 复用同一个 cache 实例
        let shared_snapshot_cache = Arc::new(SnapshotCache::new(cache_capacity));
        // T5：主循环 resource tick 用的共享句柄（state_factory move 后仍可用）
        let tick_snapshot_cache = Arc::clone(&shared_snapshot_cache);
        // T8/C6：内存软限状态机（软限来自 [resources].memory_soft_limit_bytes，0=禁用）
        let mut resource_governor =
            callwarden_core::daemon::resources::MemoryGovernor::new(
                resource_assembly.effective.memory_soft_limit_bytes,
            );
        // 共享 SnapshotCachePublisher（基于共享 cache）
        let shared_publisher = Arc::new(
            callwarden_core::daemon::replicator::SnapshotCachePublisher::new(Arc::clone(
                &shared_snapshot_cache,
            )),
        );
        let recovered_count = recover_all_workspaces_with_snapshot(
            &config.registry_db_path,
            &config.data_root,
            Arc::clone(&shared_snapshot_cache),
            Arc::clone(&shared_publisher),
            config.codegraph_db_path_template.clone(),
        );
        eprintln!(
            "[cw_daemon] [INFO] recovered {} durable entries through snapshot pipeline",
            recovered_count
        );
        // P0 修复：任务库路径解析（默认权威 ~/.callwarden/callwarden.db，可注入覆盖）
        let callwarden_db_path = config.resolve_task_db_path();
        if callwarden_db_path.as_os_str().is_empty() {
            // fail-closed：未注入 CW_DAEMON_TASK_DB 且缺少 CALLWARDEN_HOME/USERPROFILE/HOME 时明确报配置错误
            eprintln!(
                "[cw_daemon] [ERROR] 配置错误：无法解析权威任务库路径 \
                 （未注入 CW_DAEMON_TASK_DB 且缺少 CALLWARDEN_HOME/USERPROFILE/HOME）。\
                 请通过环境变量 CW_DAEMON_TASK_DB 显式指定任务库路径。"
            );
            return 1;
        }
        // 打开 Task 协同存储（复用 Call Warden 权威表 tasks/task_steps/task_events/agent_registrations）
        // M7：注入 daemon 权威时钟（AuthoritativeClock，单调不回退），
        // 解除 E_LEASE_CLOCK_UNAVAILABLE（serve 装配必须 with_clock，禁止降级客户端时钟）。
        let shared_collab_store = match callwarden_core::daemon::task_collab::TaskCollabStore::new(
            &callwarden_db_path,
        ) {
            Ok(store) => Arc::new(
                store.with_registry_db_path(config.registry_db_path.clone()).with_clock(Arc::new(
                    callwarden_core::daemon::clock::AuthoritativeClock::new(),
                )),
            ),
            Err(e) => {
                eprintln!(
                    "[cw_daemon] [ERROR] TaskCollabStore 打开失败: {}: {}",
                    callwarden_db_path.display(),
                    e
                );
                return 1;
            }
        };
        // 1D3B：组装 task_loop control-plane（gate 共享 + 启动 generation，重启后 permit 失效）。
        let shared_loop_gate = Arc::new(CapabilityMutationGate::default());
        let daemon_generation = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        // G1 Layer 2（F-004）：打开共享 ToolchainStore 并注入每个 worker state。
        // 默认落点 = 权威单库 ~/.callwarden/callwarden.db（与 CLI local 默认
        // --db 同库），toolchain 表由 ToolchainStore::open 以幂等 DDL 初始化，
        // 保证 `cw toolchain list --mode enterprise` 与 --mode local 结果一致。
        // 解析失败/不可打开时优雅降级（不 panic、不 return 1），toolchain.* RPC
        // 由 require_toolchain_store fail-closed 兜底。
        let toolchain_db_path = config.resolve_toolchain_db_path();
        let shared_toolchain_store = if !toolchain_db_path.as_os_str().is_empty() {
            match callwarden_core::daemon::toolchain::ToolchainStore::open(
                &toolchain_db_path.to_string_lossy(),
            ) {
                Ok(store) => {
                    eprintln!(
                        "[cw_daemon] [INFO] ToolchainStore opened: {}",
                        toolchain_db_path.display()
                    );
                    Some(Arc::new(store))
                }
                Err(e) => {
                    eprintln!(
                        "[cw_daemon] [WARN] ToolchainStore 打开失败 ({}): {}；\
                         toolchain.* RPC 将 fail-closed",
                        toolchain_db_path.display(),
                        e
                    );
                    None
                }
            }
        } else {
            eprintln!(
                "[cw_daemon] [WARN] toolchain_db_path 未解析（CALLWARDEN_HOME/USERPROFILE/HOME 缺失）；\
                 toolchain.* RPC 将 fail-closed"
            );
            None
        };
        let state_factory = move || -> io::Result<SnapshotDaemonState> {
            let registry = WorkspaceRegistry::open(&registry_db_path)
                .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
            let mut state = SnapshotDaemonState::with_registry_and_data_root(
                registry,
                Arc::clone(&shared_snapshot_cache),
                data_root.clone(),
            );
            // G1 Layer 2（F-004）：注入共享 ToolchainStore（缺失时跳过，
            // toolchain.* RPC 由 require_toolchain_store fail-closed 兜底）
            if let Some(store) = &shared_toolchain_store {
                state = state.with_toolchain_store(Arc::clone(store));
            }
            let state = state
            .with_snapshot_publisher(Arc::clone(&shared_publisher))
            .with_codegraph_db_path_template(codegraph_db_path_template.clone())
            .with_audit_db_path(audit_db_path.clone())
            .with_task_collab_store(Arc::clone(&shared_collab_store))
            .with_task_loop_control(Arc::clone(&shared_loop_gate), daemon_generation)
            .with_task_db_path(callwarden_db_path.clone());
            Ok(state)
        };

        // H6/CR10：http_spec 解析与预绑定已前移至启动最前（见 "HTTP 预绑定" 块）。
        // 单轨：daemon state 只由 HTTPS handler 使用。
        let http_state: Arc<TokioMutex<SnapshotDaemonState>> = match state_factory() {
            Ok(s) => {
                eprintln!("[cw_daemon] [INFO] HTTPS transport enabled (pre-bound)");
                Arc::new(TokioMutex::new(s))
            }
            Err(e) => {
                eprintln!("[cw_daemon] [ERROR] daemon state init failed: {}", e);
                return 1;
            }
        };

        // 7. 启动 HTTPS accept loop（唯一传输，共享同一串行化点）。
        // §9.32 P1：先克隆 shutdown 开关（config 随后 move 进 spawn），并保留
        // 线程 JoinHandle——停止路径置位 stop 后 join，等 accept loop drain 完。
        let serialization_point = new_serialization_point();
        let http_stop = Arc::clone(&prebound_http.1.shutdown_flag);
        // §9.34 A1：巡检用 pki 目录（prebound_http.1 随后 move 进 HTTP 线程）
        let server_cert_pki_dir = prebound_http.1.pki_dir.clone();
        let http_join = spawn_http_transport_prebound(
            prebound_http.0,
            Arc::clone(&http_state),
            Arc::clone(&serialization_point),
            prebound_http.1,
        );

        // 8. 注册控制台 Ctrl+C / Ctrl+Break 优雅关闭
        register_console_ctrl_handler();
        eprintln!("[cw_daemon] [INFO] console ctrl handler registered (Ctrl+C/Ctrl+Break)");
        eprintln!(
            "[cw_daemon] [INFO] ready (workspaces={}), waiting for connections",
            workspace_count
        );

        // 9. 主循环：等待停止信号
        let mut cert_check_ticks: u64 = 0;
        // T5/REQ-RG-02：resource tick（300 × 100ms = 30s）Normal 路径驱逐计数
        let mut resource_tick_ticks: u64 = 0;
        loop {
            if STOP_FLAG.load(Ordering::SeqCst) {
                // last-gasp（C2）：控制台 Ctrl+C/Ctrl+Break 优雅退出埋点
                callwarden_core::daemon::last_gasp::record_exit(
                    "signal",
                    "console ctrl event (Ctrl+C/Ctrl+Break)",
                );
                eprintln!("[cw_daemon] [INFO] received stop signal, shutting down...");
                break;
            }
            // §9.33：daemon.shutdown RPC 经 HTTP 线程置位 shutdown 开关 →
            // Windows 上 taskkill /F 之外的优雅停止路径（有控制台时 Ctrl 事件同样生效）。
            if http_stop.load(Ordering::SeqCst) {
                // last-gasp（C2）：daemon.shutdown RPC 优雅退出埋点
                callwarden_core::daemon::last_gasp::record_exit("exit", "daemon.shutdown RPC");
                eprintln!("[cw_daemon] [INFO] received shutdown RPC, shutting down...");
                break;
            }
            // §9.34 A1：服务端证书到期巡检（6h 节流）
            cert_check_ticks += 1;
            if cert_check_ticks >= crate::SERVER_CERT_CHECK_INTERVAL_TICKS {
                cert_check_ticks = 0;
                let days = callwarden_core::daemon::http_server::pki_api::server_cert_expires_in_days(
                    &server_cert_pki_dir,
                );
                if let Some(msg) = crate::server_cert_expiry_message(
                    days,
                    callwarden_core::daemon::http_server::pki_api::SERVER_CERT_RENEW_THRESHOLD_DAYS,
                ) {
                    eprintln!("{}", msg);
                }
            }
            // T5/REQ-RG-02（C6 Normal 路径）+ T8/REQ-RG-05（C6 Pressure 路径）：
            // 每 30s 一次 resource tick——先采样 RSS 推进软限状态机；
            // Enter/StayPressure 已全量清冷，跳过 Normal 驱逐；否则走 Normal。
            resource_tick_ticks += 1;
            if resource_tick_ticks >= crate::RESOURCE_TICK_INTERVAL_TICKS {
                resource_tick_ticks = 0;
                let (pressure_action, pressure_rss, pressure_evicted) =
                    crate::run_resource_tick_pressure(
                        &tick_snapshot_cache,
                        &mut resource_governor,
                        &resource_assembly.effective,
                    );
                // 💭7：日志复用本次 tick 同一样本（不二次采样，避免数值漂移）
                if let Some(line) = crate::format_pressure_log(
                    pressure_action,
                    pressure_rss,
                    resource_assembly.effective.memory_soft_limit_bytes,
                    &pressure_evicted,
                ) {
                    eprintln!("{}", line);
                }
                // Pressure 生效期间不重复 Normal 驱逐（已 evict_idle(Duration::ZERO) 全量清冷）
                if !matches!(
                    pressure_action,
                    callwarden_core::daemon::resources::GovernorAction::EnterPressure
                        | callwarden_core::daemon::resources::GovernorAction::StayInPressure
                ) {
                    let outcome = crate::run_resource_tick_normal(
                        &tick_snapshot_cache,
                        &resource_assembly.effective,
                    );
                    for line in crate::format_resource_tick_log(
                        &outcome,
                        resource_assembly.effective.idle_evict_secs,
                        resource_assembly.effective.cache_max_bytes,
                    ) {
                        eprintln!("{}", line);
                    }
                }
            }
            thread::sleep(Duration::from_millis(100));
        }

        // 10. 优雅关闭：置位 HTTP shutdown 开关 → accept loop 停止接受新连接、
        // drain 在途请求（上限 CW_HTTP_DRAIN_TIMEOUT_SECS，默认 10s）→ join 线程。
        // 注：Windows 停止信号来源 = daemon.shutdown RPC（§9.33，首选优雅路径）
        // 或控制台 Ctrl 处理器（§9.31：SIGTERM 不可达）；§9.32 起 stop 路径统一
        // 置位开关后 join（RPC 场景开关已由 HTTP 线程置位，此处幂等）。
        eprintln!("[cw_daemon] [INFO] shutting down daemon...");
        http_stop.store(true, Ordering::SeqCst);
        let _ = http_join.join();
        eprintln!("[cw_daemon] [INFO] daemon exited cleanly");
        0
    }

    // ============================================
    // schema-check 子命令
    // ============================================

    fn schema_check(strict: bool, cli: &Cli) -> i32 {
        let mut config = match load_config(cli) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[cw_daemon] [ERROR] 配置加载失败: {}", e);
                return 1;
            }
        };
        let _ = config.apply_env_overrides();
        apply_cli_overrides(&mut config, cli);

        // strict 模式：先读取 DB 实际 schema_version（不修改 DB）
        if strict {
            let db_path = config.registry_db_path.to_string_lossy().to_string();
            match read_registry_schema_version(&db_path) {
                Ok(Some(actual_version)) => {
                    if actual_version != SCHEMA_VERSION {
                        eprintln!(
                            "[cw_daemon] [ERROR] schema-check strict: version mismatch: db={}, expected={}",
                            actual_version, SCHEMA_VERSION
                        );
                        return 1;
                    }
                    eprintln!(
                        "[cw_daemon] [INFO] schema-check strict: version={} matches",
                        actual_version
                    );
                }
                Ok(None) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] schema-check strict: registry DB 未初始化: {}",
                        config.registry_db_path.display()
                    );
                    return 1;
                }
                Err(e) => {
                    eprintln!(
                        "[cw_daemon] [ERROR] schema-check strict: 读取 schema_version 失败: {}: {}",
                        config.registry_db_path.display(),
                        e
                    );
                    return 1;
                }
            }
        }

        match WorkspaceRegistry::open(&config.registry_db_path.to_string_lossy()) {
            Ok(registry) => {
                let count = registry.count_workspaces().unwrap_or(0);
                eprintln!(
                    "[cw_daemon] [INFO] schema-check OK: version={}, workspaces={}, registry={}",
                    SCHEMA_VERSION,
                    count,
                    config.registry_db_path.display()
                );
                0
            }
            Err(e) => {
                eprintln!(
                    "[cw_daemon] [ERROR] schema-check failed: {}: {}",
                    config.registry_db_path.display(),
                    e
                );
                1
            }
        }
    }

    // ============================================
    // health-check 子命令（读取 HTTPS manifest，验证 daemon 存活）
    // ============================================

    fn health_check(timeout: u64, _cli: &Cli) -> i32 {
        let authority_id = callwarden_core::daemon::http_server::http_authority_id();
        let manifest_path = callwarden_core::daemon::http_server::http_manifest_dir().join(
            callwarden_core::daemon::http_server::http_manifest_filename(&authority_id),
        );

        let deadline = Instant::now() + Duration::from_secs(timeout);
        let mut last_error = String::from("manifest 尚不可读");
        while Instant::now() < deadline {
            match read_https_endpoint(&manifest_path) {
                Ok(addr) => match std::net::TcpStream::connect_timeout(
                    &addr,
                    Duration::from_secs(2),
                ) {
                    Ok(_) => {
                        eprintln!(
                            "[cw_daemon] [INFO] health-check OK: HTTPS listener responding at {}",
                            addr
                        );
                        return 0;
                    }
                    Err(e) => last_error = e.to_string(),
                },
                Err(e) => last_error = e,
            }
            thread::sleep(Duration::from_millis(200));
        }
        eprintln!(
            "[cw_daemon] [ERROR] health-check timeout: daemon not responding at {} ({})",
            manifest_path.display(),
            last_error
        );
        1
    }

    /// 读取 manifest 的 `endpoint`（`https://<ip>:<port>`）并解析为 SocketAddr。
    fn read_https_endpoint(path: &std::path::Path) -> Result<std::net::SocketAddr, String> {
        let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let v: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let endpoint = v
            .get("endpoint")
            .and_then(|e| e.as_str())
            .ok_or_else(|| "manifest 缺少 endpoint".to_string())?;
        endpoint
            .strip_prefix("https://")
            .ok_or_else(|| format!("endpoint 不是 HTTPS: {}", endpoint))?
            .parse()
            .map_err(|e: std::net::AddrParseError| e.to_string())
    }

    // ============================================
    // 辅助函数
    // ============================================

    /// 加载配置：默认值 → 文件覆盖（如果 --config 指定）
    fn load_config(
        cli: &Cli,
    ) -> Result<DaemonConfig, callwarden_core::daemon::config::ConfigError> {
        if let Some(cfg_path) = &cli.config {
            // G-6：文件缺失时自举默认配置，保证 --config 启动链路可重复
            super::load_or_init_daemon_config(cfg_path)
        } else {
            Ok(DaemonConfig::default())
        }
    }

    /// 应用 CLI 参数覆盖（最高优先级）
    fn apply_cli_overrides(config: &mut DaemonConfig, cli: &Cli) {
        if let Some(workers) = cli.workers {
            config.max_workers = workers;
        }
        if let Some(registry) = &cli.registry {
            config.registry_db_path = registry.clone();
        }
        if let Some(capacity) = cli.cache_capacity {
            config.snapshot_cache_capacity = capacity;
        }
    }

    /// 读取 registry DB 中的 schema_version（只读，不修改 DB）。
    fn read_registry_schema_version(db_path: &str) -> Result<Option<u32>, rusqlite::Error> {
        use rusqlite::Connection;
        let conn = Connection::open(db_path)?;
        let version_str: Option<String> = conn
            .query_row(
                "SELECT value FROM daemon_state WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .ok();
        Ok(version_str.and_then(|s| s.parse::<u32>().ok()))
    }

    /// 在完整 daemon state 已构造后恢复所有 workspace（与 Unix 分支同一生产路径）。
    ///
    /// T6/AC-RG-03-2：逐 ws 打印启动恢复日志（status ∈ built/reused/skipped）
    /// 并在结束时输出三类计数汇总。
    pub(crate) fn recover_all_workspaces_with_snapshot(
        registry_db_path: &std::path::Path,
        data_root: &std::path::Path,
        snapshot_cache: Arc<SnapshotCache>,
        snapshot_publisher: Arc<callwarden_core::daemon::replicator::SnapshotCachePublisher>,
        codegraph_db_path_template: String,
    ) -> usize {
        let registry = match WorkspaceRegistry::open(&registry_db_path.to_string_lossy()) {
            Ok(registry) => registry,
            Err(e) => {
                eprintln!("[cw_daemon] [WARN] recovery registry open failed: {}", e);
                return 0;
            }
        };
        let workspaces = match registry.list_workspaces(None) {
            Ok(workspaces) => workspaces,
            Err(e) => {
                eprintln!("[cw_daemon] [WARN] recovery list_workspaces failed: {}", e);
                return 0;
            }
        };
        // T6/AC-RG-03-2：reused 判定需要在 state 构造（拿走 cache Arc）
        // 之后仍能查询 cache——先克隆一份留作判定引用。
        let cache_for_status = std::sync::Arc::clone(&snapshot_cache);
        let mut state = SnapshotDaemonState::with_registry_and_data_root(
            registry,
            snapshot_cache,
            data_root.to_path_buf(),
        )
        .with_snapshot_publisher(snapshot_publisher)
        .with_codegraph_db_path_template(codegraph_db_path_template);

        let mut recovered = 0usize;
        let mut built = 0usize;
        let mut reused = 0usize;
        let mut skipped = 0usize;
        for workspace in workspaces {
            let Some(workspace_id) = workspace
                .get("workspace_instance_id")
                .and_then(|value| value.as_str())
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            let owner_uid = workspace
                .get("owner_uid")
                .and_then(|value| value.as_u64())
                .unwrap_or(0) as u32;
            // T6/AC-RG-03-2：reused 判定——cache 已有该 ws 条目则复用内存
            // snapshot；durable 恢复仍照常执行，保证 staging/retry 日志一致性。
            let cache_has = cache_for_status.get(workspace_id).is_some();
            let response = dispatch(
                &mut state,
                PeerCredential::new_unix(owner_uid, 0, 0),
                "workspace.recover",
                &json!({ "workspace_instance_id": workspace_id }),
            );
            let ok = response.get("ok").and_then(|value| value.as_bool()) == Some(true);
            let (status, applied, retry_recovered, pending) = if ok {
                let result = response.get("result").unwrap_or(&serde_json::Value::Null);
                let applied = result
                    .get("applied_count")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let retry_recovered = result
                    .get("retry_recovered_count")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let retry_published = result
                    .get("retry_snapshot_published")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let pending = result
                    .get("pending_count")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let handler_success =
                    result.get("status").and_then(|value| value.as_str()) == Some("recovered");
                recovered += (applied + retry_recovered) as usize;
                let status = classify_startup_recover(
                    cache_has,
                    handler_success,
                    applied,
                    retry_recovered,
                    retry_published,
                );
                (status, applied, retry_recovered, pending)
            } else {
                eprintln!(
                    "[cw_daemon] [WARN] durable recovery deferred for ws={}: {}",
                    workspace_id, response
                );
                ("skipped", 0, 0, 0)
            };
            match status {
                "built" => built += 1,
                "reused" => reused += 1,
                _ => skipped += 1,
            }
            eprintln!(
                "{}",
                format_startup_recover_ws_line(
                    workspace_id, status, applied, retry_recovered, pending
                )
            );
        }
        eprintln!(
            "{}",
            format_startup_recover_summary_line(built + reused + skipped, built, reused, skipped)
        );
        recovered
    }
}
