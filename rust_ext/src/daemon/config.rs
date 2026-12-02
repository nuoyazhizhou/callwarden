//! R7: cw_daemon binary 配置加载。
//!
//! 对应 Python `server/daemon_config.py:DaemonConfig`（L103-319）的 Rust 最小子集，
//! 仅覆盖启动所需字段。完整 Python 版还包含 tcp/resources/security/jobs 等子配置，
//! 留给后续任务按需补齐。
//!
//! ## 字段优先级（高 → 低）
//! 1. CLI 参数（--socket / --workers / --registry）
//! 2. 环境变量（CW_DAEMON_SOCKET / CW_DAEMON_REGISTRY_DB / CW_DAEMON_DATA_ROOT）
//! 3. 配置文件（--config 指定的 JSON）
//! 4. 内置默认值

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// 默认 UDS socket 路径（systemd RuntimeDirectory=callwarden → /run/callwarden/）
///
/// 注意：与 release/linux/deb/daemon.{preinst,postinst,prerm} 一致，
/// 不使用旧版 /var/run/callwarden.sock（server.rs:ServerConfig 默认值需同步修正）
pub const DEFAULT_SOCKET_PATH: &str = "/run/callwarden/callwarden.sock";

/// 非 Windows 平台默认数据根目录（systemd StateDirectory=callwarden → /var/lib/callwarden/）
///
/// Windows 默认值不是本常量：见 [`super::data_root::default_data_root`]
/// （`%USERPROFILE%\.callwarden\daemon`，Req 11.4）。本常量仅作为非 Windows
/// 默认值，以及主目录不可用时的兜底字面量保留。
pub const DEFAULT_DATA_ROOT: &str = "/var/lib/callwarden";

/// 默认 registry DB 路径（<data_root>/registry.db）
pub fn default_registry_db_path() -> PathBuf {
    super::data_root::default_data_root().join("registry.db")
}

/// 默认 snapshot cache 容量（最多同时缓存的 workspace 数）
pub const DEFAULT_SNAPSHOT_CACHE_CAPACITY: usize = 32;

/// cw_daemon 配置（最小集，仅覆盖启动所需字段）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonConfig {
    /// UDS socket 路径
    pub socket_path: PathBuf,
    /// registry DB 路径（daemon_workspaces + daemon_state + container_mount_mappings 表）
    pub registry_db_path: PathBuf,
    /// 数据根目录（CAS / staging_log / snapshot 等存储根）
    pub data_root: PathBuf,
    /// 工作线程数
    pub max_workers: usize,
    /// 单请求超时
    pub request_timeout_secs: u64,
    /// socket 文件权限（八进制，如 0o660）
    pub socket_mode: u32,
    /// snapshot cache 容量
    pub snapshot_cache_capacity: usize,
    /// G11: CodeGraph DB 路径模板（用于 Replicator 发布 snapshot）
    ///
    /// 占位符 `{workspace_instance_id}` 在运行时按当前 workspace 替换。
    /// P0-2 修复（2026-07-22 完整复审）：默认值改为非空，启用 save-to-query 数据链。
    /// daemon 首次打开 CodeGraph DB 时自动创建目录。
    pub codegraph_db_path_template: String,
    /// P0-3 修复：socket 文件组名（用于多用户 UDS 访问）
    ///
    /// 非空时，socket bind 后 chown 到该组。空表示不 chown（使用进程 GID）。
    /// 典型值：`callwarden-clients`（Linux 多用户安装）
    #[serde(default)]
    pub socket_group: String,
    /// Stage_Toggle 配置存储路径（D0 3.12，Req 13.11）
    ///
    /// daemon 拥有的配置存储，持久化 P0–P4 Stage_Toggle 与 Independence_Policy。
    /// 默认位于 data_root 下。
    #[serde(default = "default_stage_toggle_db_path")]
    pub stage_toggle_db_path: PathBuf,
    /// Task 协同存储路径（TaskCollabStore 打开的任务库）
    ///
    /// 必须指向 Call Warden 权威任务库 `~/.callwarden/callwarden.db`
    /// （Python `config.py:DB_PATH`），daemon 与 Python `cw task` CLI 才能
    /// 共享同一套任务状态。
    /// 默认值即权威路径（`default_authority_task_db_path()`）：旧配置 JSON 缺
    /// 少该字段时由 `#[serde(default)]` 落到权威路径，直接启动（不注入、不设
    /// 环境变量）也走权威路径；`CW_DAEMON_TASK_DB` 环境变量仍可显式覆盖。
    /// 不再回退 `registry_db_path.parent()/callwarden.db`（旧行为会退到
    /// `~/.callwarden/daemon/callwarden.db`，与 Python 权威库分裂，已废弃）。
    #[serde(default = "default_authority_task_db_path")]
    pub task_db_path: PathBuf,
    /// SRV-002：审计日志 DB 路径（daemon 权威写库）
    ///
    /// 与 Python daemon 的 `audit.db`（由 `schema_migrator` 迁移、建 `audit_log` 表）
    /// 指向同一文件：`/var/log/callwarden/audit.log`（以 SQLite 打开）。
    /// 为空时由 `handle_init_db`/`handle_get_conn` 做 fail-closed 兜底。
    #[serde(default = "default_audit_db_path")]
    pub audit_db_path: PathBuf,
    /// G1 Layer 2：ToolchainStore 打开的工具链库路径。
    ///
    /// CLI local 模式与 daemon enterprise 模式必须读同一个库，否则
    /// `cw toolchain list --mode enterprise` 与 `--mode local` 列表不一致
    /// （F-004：生产 daemon 曾因 `with_toolchain_store` 无调用点而 toolchain.*
    /// 全部 internal_error）。默认即权威单库 `~/.callwarden/callwarden.db`
    /// （与 CLI `RuntimeOptions::db_path` 默认值一致：toolchain 表由
    /// `ToolchainStore::open` 在该库内以幂等 DDL 初始化），环境变量
    /// `CW_DAEMON_TOOLCHAIN_DB` 可显式覆盖。
    #[serde(default = "default_authority_task_db_path")]
    pub toolchain_db_path: PathBuf,
}

/// 默认 Stage_Toggle 配置存储路径（<data_root>/stage_toggle.db）
pub fn default_stage_toggle_db_path() -> PathBuf {
    super::data_root::default_data_root().join("stage_toggle.db")
}

/// Call Warden 权威任务库路径（对齐 Python `config.py:DB_PATH`）
///
/// 解析 `~/.callwarden/callwarden.db`：Windows 用 `USERPROFILE`，其余用 `HOME`。
/// 两者都缺失时返回空 `PathBuf`，由 `resolve_task_db_path()` 做 fail-closed 兜底。
pub fn default_authority_task_db_path() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .unwrap_or_default();
    if home.is_empty() {
        // fail-closed：主目录未知时返回空路径，由调用方报配置错误
        return PathBuf::new();
    }
    PathBuf::from(home)
        .join(".callwarden")
        .join("callwarden.db")
}

/// 主机级 CodeGraph 单库默认路径（`~/.callwarden/callwarden.db`）。
///
/// 对齐 Python `config.py:DB_PATH` 与 `daemon_config.resolve_codegraph_db_path()`
/// 的空模板回退分支。
///
/// 设计前提（2026-09-05 修正）：CodeGraph 已演进为**整台主机一个数据库**——
/// 库内 `workspaces` 表区分不同项目，`file_instances.workspace_id` 承载项目维度
/// （`UNIQUE(workspace_id, rel_path)`），`file_contents` / `symbol_contents` 按
/// 内容哈希全局去重、跨 workspace 共享。因此：
///
/// 1. 不再需要 `{workspace_instance_id}` 维度的 per-workspace 数据库文件
///    （那是"每个 workspace 一个数据库"时代的产物）；
/// 2. 任何平台都不应硬编码 `/var/lib/callwarden` 之类的系统目录作为
///    codegraph 存储位置。
///
/// 主目录未知时返回空 `PathBuf`，由调用方 fail-closed。
pub fn default_codegraph_db_path() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .unwrap_or_default();
    if home.is_empty() {
        return PathBuf::new();
    }
    PathBuf::from(home)
        .join(".callwarden")
        .join("callwarden.db")
}

/// 默认审计日志 DB 路径（对齐 Python `daemon_config.py:audit_log_path`）
///
/// 与 Python daemon 的 `audit.db`（由 `schema_migrator` 迁移、建 `audit_log` 表）
/// 指向同一文件：`/var/log/callwarden/audit.log`（以 SQLite 打开）。
/// 为空时由 `handle_init_db`/`handle_get_conn` 做 fail-closed 兜底。
pub fn default_audit_db_path() -> PathBuf {
    PathBuf::from("/var/log/callwarden/audit.log")
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            socket_path: PathBuf::from(DEFAULT_SOCKET_PATH),
            registry_db_path: default_registry_db_path(),
            // Req 11.4：Windows 默认数据根为 %USERPROFILE%\.callwarden\daemon，
            // 非 Windows 为 /var/lib/callwarden（见 data_root::default_data_root）
            data_root: super::data_root::default_data_root(),
            max_workers: 16,
            request_timeout_secs: 30,
            socket_mode: 0o660,
            snapshot_cache_capacity: DEFAULT_SNAPSHOT_CACHE_CAPACITY,
            // 2026-09-05 修正：默认**不再使用** per-workspace codegraph 模板。
            // 空模板 → resolve_codegraph_db_path() 回退主机级单库
            // ~/.callwarden/callwarden.db（与 Python daemon_config.py 默认 "" 语义
            // 完全一致）。旧默认 `/var/lib/callwarden/workspaces/{id}/codegraph.db`
            // 是"每个 workspace 一个数据库"时代的残留：① 任何平台硬编码 Linux
            // 系统目录在 Windows 上必然打不开；② codegraph schema 本身就是
            // 单库多 workspace 设计（workspaces 表 + file_instances.workspace_id），
            // per-workspace 文件与 schema 自相矛盾。
            // 需要隔离测试时仍可显式注入 CW_DAEMON_CODEGRAPH_DB_TEMPLATE。
            codegraph_db_path_template: String::new(),
            // P0-3 修复：默认 socket 组为 callwarden-clients（多用户 UDS 访问）
            socket_group: String::from("callwarden-clients"),
            // D0 3.12：Stage_Toggle 配置存储
            stage_toggle_db_path: default_stage_toggle_db_path(),
            // P0 修复：默认即 Python 权威任务库 ~/.callwarden/callwarden.db
            task_db_path: default_authority_task_db_path(),
            // SRV-002：默认审计日志 DB 路径 /var/log/callwarden/audit.log
            audit_db_path: default_audit_db_path(),
            // G1 Layer 2（F-004）：默认即权威单库 ~/.callwarden/callwarden.db
            // （与 CLI local 默认 --db 同库，保证 local/enterprise 列表一致）
            toolchain_db_path: default_authority_task_db_path(),
        }
    }
}

/// 配置加载错误
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("配置文件读取失败: {path}: {source}")]
    FileRead {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("配置文件解析失败: {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("环境变量 {name} 解析失败: {reason}")]
    EnvVar { name: String, reason: String },
    /// 共存契约子任务4：daemon 存储路径冲突（跨 authority 或单 daemon 内部）
    #[error("E_AUTHORITY_STORAGE_CONFLICT: {0}")]
    StorageConflict(String),
}

impl DaemonConfig {
    /// 从 JSON 配置文件加载（对应 Python DaemonConfig.load_from_file）
    ///
    /// 文件格式示例：
    /// ```json
    /// {
    ///   "socket_path": "/run/callwarden/callwarden.sock",
    ///   "registry_db_path": "/var/lib/callwarden/registry.db",
    ///   "data_root": "/var/lib/callwarden",
    ///   "max_workers": 16,
    ///   "request_timeout_secs": 30,
    ///   "socket_mode": 432,
    ///   "snapshot_cache_capacity": 32
    /// }
    /// ```
    pub fn load_from_file(path: &Path) -> Result<Self, ConfigError> {
        let content = std::fs::read_to_string(path).map_err(|e| ConfigError::FileRead {
            path: path.to_path_buf(),
            source: e,
        })?;
        let cfg: Self = serde_json::from_str(&content).map_err(|e| ConfigError::Parse {
            path: path.to_path_buf(),
            source: e,
        })?;
        Ok(cfg)
    }

    /// 应用环境变量覆盖（仅在字段仍为默认值时覆盖，与 CLI 参数互斥）
    ///
    /// - `CW_DAEMON_SOCKET` → socket_path
    /// - `CW_DAEMON_REGISTRY_DB` → registry_db_path
    /// - `CW_DAEMON_DATA_ROOT` → data_root
    /// - `CW_DAEMON_WORKERS` → max_workers
    /// - `CW_DAEMON_CODEGRAPH_DB_TEMPLATE` → codegraph_db_path_template（G11）
    pub fn apply_env_overrides(&mut self) -> Result<(), ConfigError> {
        if let Ok(v) = std::env::var("CW_DAEMON_SOCKET") {
            if !v.is_empty() {
                self.socket_path = PathBuf::from(v);
            }
        }
        if let Ok(v) = std::env::var("CW_DAEMON_REGISTRY_DB") {
            if !v.is_empty() {
                self.registry_db_path = PathBuf::from(v);
            }
        }
        if let Ok(v) = std::env::var("CW_DAEMON_DATA_ROOT") {
            if !v.is_empty() {
                self.data_root = PathBuf::from(v);
                // 如果 registry_db_path 仍是默认值，跟随 data_root 重新计算
                if self.registry_db_path == default_registry_db_path() {
                    self.registry_db_path = self.data_root.join("registry.db");
                }
                // stage_toggle 同理跟随（2026-09-05：消除与 registry 同构的
                // 非对称遗漏——否则覆盖 data_root 后 stage_toggle 仍落
                // /var/lib/callwarden/stage_toggle.db，Windows 上不可写）
                if self.stage_toggle_db_path == default_stage_toggle_db_path() {
                    self.stage_toggle_db_path = self.data_root.join("stage_toggle.db");
                }
            }
        }
        if let Ok(v) = std::env::var("CW_DAEMON_WORKERS") {
            if !v.is_empty() {
                self.max_workers = v.parse::<usize>().map_err(|e| ConfigError::EnvVar {
                    name: "CW_DAEMON_WORKERS".to_string(),
                    reason: e.to_string(),
                })?;
            }
        }
        // G11: CodeGraph DB 路径模板（用于 Replicator 发布 snapshot）
        if let Ok(v) = std::env::var("CW_DAEMON_CODEGRAPH_DB_TEMPLATE") {
            if !v.is_empty() {
                self.codegraph_db_path_template = v;
            }
        }
        // P0 修复：Task 协同存储路径（显式注入权威任务库 ~/.callwarden/callwarden.db）
        if let Ok(v) = std::env::var("CW_DAEMON_TASK_DB") {
            if !v.is_empty() {
                self.task_db_path = PathBuf::from(v);
            }
        }
        // SRV-002：审计日志 DB 路径（daemon 权威写库，对齐 Python audit_log_path）
        if let Ok(v) = std::env::var("CW_DAEMON_AUDIT_DB") {
            if !v.is_empty() {
                self.audit_db_path = PathBuf::from(v);
            }
        }
        // G1 Layer 2（F-004）：ToolchainStore 库路径
        if let Ok(v) = std::env::var("CW_DAEMON_TOOLCHAIN_DB") {
            if !v.is_empty() {
                self.toolchain_db_path = PathBuf::from(v);
            }
        }
        Ok(())
    }

    /// G11: 解析 workspace 的 CodeGraph DB 路径
    ///
    /// 解析顺序（与 Python `daemon_config.resolve_codegraph_db_path` 完全对齐）：
    /// 1. 模板为空 → 回退**主机级单库** `~/.callwarden/callwarden.db`
    ///    （默认部署形态：一台主机一个数据库，`{workspace_instance_id}` 维度
    ///    已由库内 `workspaces` 表 + `file_instances.workspace_id` 承载）；
    /// 2. 模板含 `{workspace_instance_id}` 占位符 → 替换为实际 ID
    ///    （仅显式注入模板的隔离测试场景使用）；
    /// 3. 模板无占位符 → 原样返回。
    ///
    /// 主目录未知（HOME/USERPROFILE 均缺失）且模板为空时返回空字符串，
    /// 调用方应判断空值 fail-closed 跳过。
    pub fn resolve_codegraph_db_path(&self, workspace_instance_id: &str) -> String {
        if self.codegraph_db_path_template.is_empty() {
            return default_codegraph_db_path().to_string_lossy().to_string();
        }
        self.codegraph_db_path_template
            .replace("{workspace_instance_id}", workspace_instance_id)
    }

    /// 确保 data_root 和 registry_db_path 的父目录存在（不报错，启动时再检查）
    pub fn ensure_directories(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_root)?;
        if let Some(parent) = self.registry_db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        if let Some(parent) = self.socket_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        // P0 修复：确保任务库父目录存在（直接启动时 ~/.callwarden 可能尚未创建）
        if let Some(parent) = self.task_db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        Ok(())
    }

    /// 解析 Task 协同存储路径（TaskCollabStore 使用的任务库）
    ///
    /// 优先使用显式注入的 `task_db_path`（`CW_DAEMON_TASK_DB` 或配置 JSON）；
    /// 为空时兜底到 Python 权威路径 `~/.callwarden/callwarden.db`
    /// （`default_authority_task_db_path()`）。HOME/USERPROFILE 均缺失时
    /// fail-closed：返回空路径，由调用方报配置错误，绝不回退 registry 父目录。
    pub fn resolve_task_db_path(&self) -> PathBuf {
        if !self.task_db_path.as_os_str().is_empty() {
            self.task_db_path.clone()
        } else {
            default_authority_task_db_path()
        }
    }

    /// G1 Layer 2（F-004）：解析 ToolchainStore 打开的工具链库路径
    ///
    /// 优先使用显式注入的 `toolchain_db_path`（`CW_DAEMON_TOOLCHAIN_DB` 或
    /// 配置 JSON）；为空时兜底权威单库 `~/.callwarden/callwarden.db`
    /// （与 CLI local 默认 `--db` 一致，保证 enterprise 与 local 模式
    /// `toolchain.list` 结果相同）。HOME/USERPROFILE 均缺失时 fail-closed：
    /// 返回空路径，由调用方跳过注入，toolchain.* RPC 由
    /// `require_toolchain_store` 兜底报 internal_error。
    pub fn resolve_toolchain_db_path(&self) -> PathBuf {
        if !self.toolchain_db_path.as_os_str().is_empty() {
            self.toolchain_db_path.clone()
        } else {
            default_authority_task_db_path()
        }
    }

    /// request_timeout 转换为 Duration（便利方法）
    pub fn request_timeout(&self) -> Duration {
        Duration::from_secs(self.request_timeout_secs)
    }

    /// 返回本 daemon 的存储路径集合（用于共存契约子任务4 的冲突检测）。
    ///
    /// 包含：task_db_path、registry_db_path、data_root、codegraph 模板推导的
    /// codegraph.db、stage_toggle_db_path。每个元素为 (角色名, 规范化路径)。
    ///
    /// 规范化：尽量 realpath（存在时），否则使用原始路径的绝对化形式。
    /// 不存在的路径无法 realpath，用 `std::path::absolute` 兜底，保证跨 daemon
    /// 比较不因相对/绝对差异产生假冲突或漏报。
    pub fn storage_paths(&self) -> Vec<(&'static str, PathBuf)> {
        let mut out: Vec<(&'static str, PathBuf)> = Vec::new();
        let normalize = |p: &std::path::Path| -> PathBuf {
            std::fs::canonicalize(p)
                .unwrap_or_else(|_| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()))
        };
        let task_db = self.resolve_task_db_path();
        if !task_db.as_os_str().is_empty() {
            out.push(("task_db", normalize(&task_db)));
        }
        out.push(("registry", normalize(&self.registry_db_path)));
        // data_root 覆盖 CAS（<data_root>/cas.db）、staging_log、snapshot 等派生存储。
        // CAS/staging 无独立配置字段，永远位于 data_root 之下；因此校验 data_root
        // 即校验 CAS/staging 的父目录——另一 daemon 若与 data_root 或其子目录冲突，
        // paths_conflict 的父子目录检测会判定冲突。
        out.push(("data_root", normalize(&self.data_root)));
        // codegraph：无论模板是否配置都纳入冲突检测，保证单库落点与
        // task_db / registry 的关系始终被校验。
        let codegraph_path = if self.codegraph_db_path_template.is_empty() {
            // 主机级单库（~/.callwarden/callwarden.db）
            self.resolve_codegraph_db_path("")
        } else {
            // 模板含 {workspace_instance_id} 占位符，取模板目录作为代表性路径
            let template_dir = self
                .codegraph_db_path_template
                .split(['/', '\\'])
                .take_while(|seg| *seg != "{workspace_instance_id}")
                .collect::<Vec<_>>()
                .join("/");
            template_dir
        };
        if !codegraph_path.is_empty() {
            out.push((
                "codegraph",
                normalize(std::path::Path::new(&codegraph_path)),
            ));
        }
        if !self.stage_toggle_db_path.as_os_str().is_empty() {
            out.push(("stage_toggle", normalize(&self.stage_toggle_db_path)));
        }
        // G1 Layer 2（F-004）：ToolchainStore 库（默认与权威单库同路径）
        let toolchain_db = self.resolve_toolchain_db_path();
        if !toolchain_db.as_os_str().is_empty() {
            out.push(("toolchain", normalize(&toolchain_db)));
        }
        out
    }

    /// 校验本 daemon 内部存储路径无自冲突。
    ///
    /// 例如 task_db 与 registry 指向同一路径（角色不同但落点相同）属于配置错误。
    /// 例外：task_db / codegraph / toolchain 允许同路径——默认部署下三者都是
    /// 权威单库 `~/.callwarden/callwarden.db` 的不同角色（同一文件同时承载
    /// 任务协同、CodeGraph 与 toolchain 表，与 Python `config.py:DB_PATH`
    /// 单库设计一致），属设计而非配置错误。
    /// 冲突时返回 `E_AUTHORITY_STORAGE_CONFLICT`。
    pub fn validate_internal_storage(&self) -> Result<(), ConfigError> {
        let paths = self.storage_paths();
        // 权威单库三角色同路径豁免
        let same_authority_db = |a: &str, b: &str| {
            matches!(
                (a, b),
                ("task_db", "codegraph")
                    | ("codegraph", "task_db")
                    | ("task_db", "toolchain")
                    | ("toolchain", "task_db")
                    | ("codegraph", "toolchain")
                    | ("toolchain", "codegraph")
            )
        };
        for i in 0..paths.len() {
            for j in (i + 1)..paths.len() {
                if paths[i].1 == paths[j].1 && !same_authority_db(paths[i].0, paths[j].0) {
                    return Err(ConfigError::StorageConflict(format!(
                        "本 daemon 存储路径冲突: {} == {} == {}",
                        paths[i].0,
                        paths[j].0,
                        paths[i].1.display()
                    )));
                }
            }
        }
        Ok(())
    }

    /// 校验与另一个 daemon 的存储路径无交集（共存契约 §4.4 / 子任务4）。
    ///
    /// 两个 authority 的 task/registry/data_root/codegraph/stage_toggle 路径
    /// 任一同等于另一方的任一路径、或互为父子目录（如 `C:\data` 与
    /// `C:\data\workspaces`），即视为冲突，返回 `E_AUTHORITY_STORAGE_CONFLICT`。
    pub fn validate_no_storage_overlap(&self, other: &DaemonConfig) -> Result<(), ConfigError> {
        let mine = self.storage_paths();
        let theirs = other.storage_paths();
        for (my_role, my_path) in &mine {
            for (their_role, their_path) in &theirs {
                if paths_conflict(my_path, their_path) {
                    return Err(ConfigError::StorageConflict(format!(
                        "跨 authority 存储路径冲突: 本 daemon {my_role} {} 与 对方 {their_role} {} \
                         相等或互为父子目录",
                        my_path.display(),
                        their_path.display()
                    )));
                }
            }
        }
        Ok(())
    }
}

/// 判断两个规范化路径是否冲突：相等或互为祖先/后代目录。
///
/// 兼容 Windows 盘符/反斜杠（`C:\data` 与 `C:\data\workspaces`）与 Unix。
/// 依赖路径已由 `storage_paths()` 规范化（realpath 或 absolute）。
fn paths_conflict(a: &std::path::Path, b: &std::path::Path) -> bool {
    if a == b {
        return true;
    }
    // 逐组件比较祖先关系（避免字符串前缀误判，如 /data/foo 与 /data/foobar）
    let a_components: Vec<_> = a.components().collect();
    let b_components: Vec<_> = b.components().collect();
    let short = a_components.len().min(b_components.len());
    if a_components[..short] == b_components[..short] {
        return true; // 一方是另一方的祖先（或相同）
    }
    false
}

/// 测试专用：daemon 环境变量隔离的全局锁（`#[cfg(test)]`，生产编译不可见）。
///
/// `config.rs` 的 `IsolatedDaemonEnv` 与 `workspace.rs` 的 `TempTaskDbEnv`
/// 共用同一把锁，保证任一测试的 env 改写窗口内不被跨模块并发改写
/// （U-08：`CW_DAEMON_TASK_DB` 裸竞态会让其他测试永久持有错路径指纹）。
///
/// **不可嵌套获取**：`Mutex` 非重入，同一线程嵌套获取（如 `IsolatedDaemonEnv`
/// 持锁期间再构造 `TempTaskDbEnv`，或反之）会永久死锁；两 guard 只能
/// 顺序获取（前一个 drop 释放后再取）。
///
/// 锁藏于 test-only 模块内：模块级裸 `#[cfg(test)] pub(crate) static` 的符号名
/// 会被 rustc 记入生产 rlib 的 rmeta 符号名表（实测），mod 内项则不会——
/// 满足「生产 rlib grep DAEMON_ENV_LOCK == 0」验收。
#[cfg(test)]
pub(crate) mod test_env_lock {
    /// 见模块级 doc：与 `IsolatedDaemonEnv` / `TempTaskDbEnv` 共用；不可嵌套获取。
    pub(crate) static DAEMON_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::sync::MutexGuard;

    const DAEMON_ENV_KEYS: [&str; 7] = [
        "CW_DAEMON_SOCKET",
        "CW_DAEMON_REGISTRY_DB",
        "CW_DAEMON_DATA_ROOT",
        "CW_DAEMON_WORKERS",
        "CW_DAEMON_CODEGRAPH_DB_TEMPLATE",
        "CW_DAEMON_TASK_DB",
        "CW_DAEMON_TOOLCHAIN_DB",
    ];
    /// 权威任务库路径依赖的主目录环境变量（测试中一并隔离）
    const HOME_ENV_KEYS: [&str; 2] = ["USERPROFILE", "HOME"];

    /// 隔离 daemon 环境变量的测试守卫（持 `DAEMON_ENV_LOCK` 覆盖全生命周期）。
    ///
    /// **不可嵌套获取**：锁为模块级 `DAEMON_ENV_LOCK`（Mutex 非重入），持锁
    /// 期间不得再构造任何同锁 guard（含 workspace.rs 的 `TempTaskDbEnv`），
    /// 否则永久死锁；只能顺序获取。
    struct IsolatedDaemonEnv {
        saved: Vec<(&'static str, Option<OsString>)>,
        _lock: MutexGuard<'static, ()>,
    }

    impl IsolatedDaemonEnv {
        fn new() -> Self {
            let lock = test_env_lock::DAEMON_ENV_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let keys = DAEMON_ENV_KEYS.iter().chain(HOME_ENV_KEYS.iter());
            let saved = keys.map(|key| (*key, std::env::var_os(key))).collect();
            for key in DAEMON_ENV_KEYS.iter().chain(HOME_ENV_KEYS.iter()) {
                std::env::remove_var(key);
            }
            Self { saved, _lock: lock }
        }

        fn set(&self, key: &'static str, value: &str) {
            std::env::set_var(key, value);
        }

        /// 将主目录统一指向指定路径（同时设置 USERPROFILE 与 HOME）
        fn set_home(&self, path: &str) {
            self.set("USERPROFILE", path);
            self.set("HOME", path);
        }
    }

    impl Drop for IsolatedDaemonEnv {
        fn drop(&mut self) {
            for (key, value) in self.saved.drain(..) {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    #[test]
    fn test_default_config_paths() {
        let cfg = DaemonConfig::default();
        assert_eq!(cfg.socket_path, PathBuf::from(DEFAULT_SOCKET_PATH));
        assert_eq!(cfg.data_root, super::super::data_root::default_data_root());
        assert_eq!(
            cfg.registry_db_path,
            super::super::data_root::default_data_root().join("registry.db")
        );
        assert_eq!(cfg.max_workers, 16);
        assert_eq!(cfg.socket_mode, 0o660);
    }

    #[test]
    fn test_load_from_file_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("daemon.json");
        let original = DaemonConfig {
            socket_path: PathBuf::from("/tmp/test.sock"),
            registry_db_path: PathBuf::from("/tmp/registry.db"),
            data_root: PathBuf::from("/tmp/data"),
            max_workers: 8,
            request_timeout_secs: 15,
            socket_mode: 0o600,
            snapshot_cache_capacity: 4,
            codegraph_db_path_template: String::from(
                "/var/lib/callwarden/{workspace_instance_id}/codegraph.db",
            ),
            socket_group: String::from("callwarden-clients"),
            stage_toggle_db_path: PathBuf::from("/tmp/stage_toggle.db"),
            task_db_path: PathBuf::from("/tmp/tasks.db"),
            audit_db_path: PathBuf::from("/tmp/audit.log"),
            toolchain_db_path: PathBuf::from("/tmp/toolchain.db"),
        };
        let json = serde_json::to_string_pretty(&original).unwrap();
        std::fs::write(&cfg_path, json).unwrap();
        let loaded = DaemonConfig::load_from_file(&cfg_path).unwrap();
        assert_eq!(loaded.socket_path, original.socket_path);
        assert_eq!(loaded.max_workers, 8);
        assert_eq!(loaded.socket_mode, 0o600);
        assert_eq!(
            loaded.codegraph_db_path_template,
            original.codegraph_db_path_template
        );
        assert_eq!(loaded.task_db_path, PathBuf::from("/tmp/tasks.db"));
    }

    #[test]
    fn test_old_config_without_task_db_path_still_loads() {
        // P0 修复：旧配置 JSON 没有 task_db_path 字段，serde default 落到权威路径
        let env = IsolatedDaemonEnv::new();
        env.set_home("/home/e2e");
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("old_daemon.json");
        std::fs::write(
            &cfg_path,
            r#"{"socket_path":"/tmp/x.sock","registry_db_path":"/tmp/reg.db","data_root":"/tmp/d","max_workers":4,"request_timeout_secs":30,"socket_mode":420,"snapshot_cache_capacity":8,"codegraph_db_path_template":"/tmp/cg/{workspace_instance_id}/codegraph.db"}"#,
        )
        .unwrap();
        let loaded = DaemonConfig::load_from_file(&cfg_path).unwrap();
        // 旧配置反序列化后 task_db_path 直接就是权威路径（不再是空 / registry 父目录回退）
        assert_eq!(
            loaded.task_db_path,
            PathBuf::from("/home/e2e/.callwarden/callwarden.db")
        );
        assert_eq!(
            loaded.resolve_task_db_path(),
            PathBuf::from("/home/e2e/.callwarden/callwarden.db")
        );
    }

    #[test]
    fn test_resolve_task_db_path_prefers_explicit() {
        let env = IsolatedDaemonEnv::new();
        env.set_home("/home/e2e");
        let mut cfg = DaemonConfig::default();
        cfg.registry_db_path = PathBuf::from("/tmp/reg/registry.db");
        // 未注入 → 权威路径（不再回退 registry 父目录 /tmp/reg/callwarden.db）
        assert_eq!(
            cfg.resolve_task_db_path(),
            PathBuf::from("/home/e2e/.callwarden/callwarden.db")
        );
        // 显式注入 → 优先使用
        cfg.task_db_path = PathBuf::from("/home/user/.callwarden/callwarden.db");
        assert_eq!(
            cfg.resolve_task_db_path(),
            PathBuf::from("/home/user/.callwarden/callwarden.db")
        );
    }

    #[test]
    fn test_default_task_db_path_is_authority() {
        // 直接启动（无配置注入、无环境变量）时默认值即权威路径
        let env = IsolatedDaemonEnv::new();
        env.set_home("/home/e2e");
        let cfg = DaemonConfig::default();
        assert_eq!(
            cfg.task_db_path,
            PathBuf::from("/home/e2e/.callwarden/callwarden.db")
        );
        assert_eq!(
            cfg.resolve_task_db_path(),
            PathBuf::from("/home/e2e/.callwarden/callwarden.db")
        );
    }

    #[test]
    fn test_resolve_task_db_path_fail_closed_without_home() {
        // HOME/USERPROFILE 均缺失且未注入 → resolve 返回空路径（fail-closed），
        // 绝不回退 registry 父目录的旧错误路径
        let env = IsolatedDaemonEnv::new(); // 已清理 USERPROFILE/HOME
        let mut cfg = DaemonConfig::default();
        cfg.task_db_path = PathBuf::new();
        cfg.registry_db_path = PathBuf::from("/tmp/reg/registry.db");
        assert!(cfg.resolve_task_db_path().as_os_str().is_empty());
    }

    #[test]
    fn test_apply_env_overrides_task_db() {
        let env = IsolatedDaemonEnv::new();
        env.set("CW_DAEMON_TASK_DB", "/home/user/.callwarden/callwarden.db");
        let mut cfg = DaemonConfig::default();
        cfg.apply_env_overrides().unwrap();
        assert_eq!(
            cfg.task_db_path,
            PathBuf::from("/home/user/.callwarden/callwarden.db")
        );
        assert_eq!(
            cfg.resolve_task_db_path(),
            PathBuf::from("/home/user/.callwarden/callwarden.db")
        );
    }

    #[test]
    fn test_default_toolchain_db_path_is_authority() {
        // F-004：默认与权威单库同路径，保证 enterprise 与 local 列表一致
        let env = IsolatedDaemonEnv::new();
        env.set_home("/home/e2e");
        let cfg = DaemonConfig::default();
        assert_eq!(
            cfg.toolchain_db_path,
            PathBuf::from("/home/e2e/.callwarden/callwarden.db")
        );
        assert_eq!(
            cfg.resolve_toolchain_db_path(),
            PathBuf::from("/home/e2e/.callwarden/callwarden.db")
        );
    }

    #[test]
    fn test_apply_env_overrides_toolchain_db() {
        let env = IsolatedDaemonEnv::new();
        env.set(
            "CW_DAEMON_TOOLCHAIN_DB",
            "/home/user/.callwarden/toolchain.db",
        );
        let mut cfg = DaemonConfig::default();
        cfg.apply_env_overrides().unwrap();
        assert_eq!(
            cfg.toolchain_db_path,
            PathBuf::from("/home/user/.callwarden/toolchain.db")
        );
        assert_eq!(
            cfg.resolve_toolchain_db_path(),
            PathBuf::from("/home/user/.callwarden/toolchain.db")
        );
    }

    #[test]
    fn test_resolve_toolchain_db_path_fail_closed_without_home() {
        // HOME/USERPROFILE 均缺失且未注入 → 空路径（fail-closed）
        let env = IsolatedDaemonEnv::new();
        let mut cfg = DaemonConfig::default();
        cfg.toolchain_db_path = PathBuf::new();
        assert!(cfg.resolve_toolchain_db_path().as_os_str().is_empty());
    }

    #[test]
    fn test_old_config_without_toolchain_db_path_still_loads() {
        // F-004：旧配置 JSON 没有 toolchain_db_path 字段，serde default 落到权威路径
        let env = IsolatedDaemonEnv::new();
        env.set_home("/home/e2e");
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("old_daemon_tc.json");
        std::fs::write(
            &cfg_path,
            r#"{"socket_path":"/tmp/x.sock","registry_db_path":"/tmp/reg.db","data_root":"/tmp/d","max_workers":4,"request_timeout_secs":30,"socket_mode":420,"snapshot_cache_capacity":8,"codegraph_db_path_template":"/tmp/cg/{workspace_instance_id}/codegraph.db"}"#,
        )
        .unwrap();
        let loaded = DaemonConfig::load_from_file(&cfg_path).unwrap();
        assert_eq!(
            loaded.toolchain_db_path,
            PathBuf::from("/home/e2e/.callwarden/callwarden.db")
        );
    }

    #[test]
    fn test_validate_internal_storage_allows_toolchain_on_authority_db() {
        // F-004：默认部署下 toolchain 与 task_db/codegraph 同为权威单库角色，
        // 同路径不应判冲突
        let env = IsolatedDaemonEnv::new();
        env.set_home("/home/cgtest");
        let cfg = DaemonConfig::default();
        cfg.validate_internal_storage()
            .expect("toolchain 与 task_db/codegraph 同为权威单库不应判冲突");
    }

    #[test]
    fn test_resolve_codegraph_db_path_empty_template() {
        // 2026-09-05 修正：空模板回退**主机级单库** ~/.callwarden/callwarden.db
        // （与 Python daemon_config.resolve_codegraph_db_path 语义对齐），
        // 不再返回空串。用 IsolatedDaemonEnv 固定 HOME 保证断言确定性。
        // 期望值用 PathBuf::join 构造，避免 Windows 下分隔符差异导致误报。
        let env = IsolatedDaemonEnv::new();
        env.set_home("/home/cgtest");
        let cfg = DaemonConfig::default();
        assert!(cfg.codegraph_db_path_template.is_empty());
        let expected = PathBuf::from("/home/cgtest")
            .join(".callwarden")
            .join("callwarden.db");
        assert_eq!(
            PathBuf::from(cfg.resolve_codegraph_db_path("ws-123")),
            expected
        );

        // 主目录未知（USERPROFILE/HOME 均为空）→ 空路径，由调用方 fail-closed
        env.set_home("");
        let cfg_no_home = DaemonConfig::default();
        assert_eq!(cfg_no_home.resolve_codegraph_db_path("ws-123"), "");
    }

    #[test]
    fn test_validate_internal_storage_allows_single_authority_db() {
        // 2026-09-05 修正：默认部署下 task_db 与 codegraph 都是权威单库
        // ~/.callwarden/callwarden.db 的不同角色，同路径属设计而非冲突。
        let env = IsolatedDaemonEnv::new();
        env.set_home("/home/cgtest");
        let cfg = DaemonConfig::default();
        // 默认模板为空 → codegraph 解析到单库，与 task_db 同路径 → 必须豁免
        cfg.validate_internal_storage()
            .expect("task_db 与 codegraph 同为权威单库不应判冲突");
    }

    #[test]
    fn test_resolve_codegraph_db_path_placeholder_substitution() {
        let mut cfg = DaemonConfig::default();
        cfg.codegraph_db_path_template =
            "/var/lib/callwarden/{workspace_instance_id}/codegraph.db".to_string();
        assert_eq!(
            cfg.resolve_codegraph_db_path("ws-abc-123"),
            "/var/lib/callwarden/ws-abc-123/codegraph.db"
        );
    }

    #[test]
    fn test_apply_env_overrides_codegraph_db_template() {
        let env = IsolatedDaemonEnv::new();
        env.set(
            "CW_DAEMON_CODEGRAPH_DB_TEMPLATE",
            "/tmp/ws_{workspace_instance_id}/cg.db",
        );
        let mut cfg = DaemonConfig::default();
        cfg.apply_env_overrides().unwrap();
        assert_eq!(
            cfg.codegraph_db_path_template,
            "/tmp/ws_{workspace_instance_id}/cg.db"
        );
        assert_eq!(cfg.resolve_codegraph_db_path("xyz"), "/tmp/ws_xyz/cg.db");
    }

    #[test]
    fn test_apply_env_overrides_socket() {
        let env = IsolatedDaemonEnv::new();
        env.set("CW_DAEMON_SOCKET", "/tmp/env_override.sock");
        let mut cfg = DaemonConfig::default();
        cfg.apply_env_overrides().unwrap();
        assert_eq!(cfg.socket_path, PathBuf::from("/tmp/env_override.sock"));
    }

    #[test]
    fn test_apply_env_overrides_workers_invalid() {
        let env = IsolatedDaemonEnv::new();
        env.set("CW_DAEMON_WORKERS", "not-a-number");
        let mut cfg = DaemonConfig::default();
        let result = cfg.apply_env_overrides();
        assert!(result.is_err());
    }

    #[test]
    fn test_apply_env_overrides_data_root_updates_registry() {
        let env = IsolatedDaemonEnv::new();
        env.set("CW_DAEMON_DATA_ROOT", "/tmp/custom_data");
        let mut cfg = DaemonConfig::default();
        cfg.apply_env_overrides().unwrap();
        assert_eq!(cfg.data_root, PathBuf::from("/tmp/custom_data"));
        // registry_db_path 应跟随 data_root
        assert_eq!(
            cfg.registry_db_path,
            PathBuf::from("/tmp/custom_data/registry.db")
        );
    }

    #[test]
    fn test_ensure_directories_creates_data_root() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = DaemonConfig {
            socket_path: tmp.path().join("subdir/socket.sock"),
            registry_db_path: tmp.path().join("regdir/registry.db"),
            data_root: tmp.path().join("dataroot"),
            ..DaemonConfig::default()
        };
        cfg.ensure_directories().unwrap();
        assert!(tmp.path().join("dataroot").exists());
        assert!(tmp.path().join("regdir").exists());
        assert!(tmp.path().join("subdir").exists());
    }

    // ---- 共存契约子任务4：双 daemon storage guard ----

    fn cfg_with(root: &Path) -> DaemonConfig {
        DaemonConfig {
            socket_path: root.join("sock.sock"),
            registry_db_path: root.join("registry.db"),
            data_root: root.join("data"),
            max_workers: 4,
            request_timeout_secs: 30,
            socket_mode: 0o660,
            snapshot_cache_capacity: 8,
            codegraph_db_path_template: root
                .join("ws/{workspace_instance_id}/codegraph.db")
                .to_string_lossy()
                .to_string(),
            socket_group: String::new(),
            stage_toggle_db_path: root.join("stage_toggle.db"),
            task_db_path: root.join("tasks.db"),
            audit_db_path: root.join("audit.log"),
            // G1 Layer 2（F-004）
            toolchain_db_path: root.join("toolchain.db"),
        }
    }

    #[test]
    fn test_validate_internal_storage_ok() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = cfg_with(tmp.path());
        assert!(cfg.validate_internal_storage().is_ok());
    }

    #[test]
    fn test_validate_internal_storage_conflict_task_registry() {
        // task_db 与 registry 指向同一路径 → 自冲突
        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = cfg_with(tmp.path());
        cfg.task_db_path = cfg.registry_db_path.clone();
        let err = cfg.validate_internal_storage().unwrap_err();
        assert!(
            err.to_string().contains("E_AUTHORITY_STORAGE_CONFLICT"),
            "err={err}"
        );
    }

    #[test]
    fn test_validate_no_storage_overlap_ok() {
        let tmp = tempfile::tempdir().unwrap();
        let a = cfg_with(&tmp.path().join("a"));
        let b = cfg_with(&tmp.path().join("b"));
        // 两个 daemon 使用不同根 → 无交集
        assert!(a.validate_no_storage_overlap(&b).is_ok());
    }

    #[test]
    fn test_validate_no_storage_overlap_conflict() {
        // 两个 daemon 的 task_db 指向同一路径 → 跨 authority 冲突
        let tmp = tempfile::tempdir().unwrap();
        let shared_tasks = tmp.path().join("shared-tasks.db");
        let mut a = cfg_with(&tmp.path().join("a"));
        let mut b = cfg_with(&tmp.path().join("b"));
        a.task_db_path = shared_tasks.clone();
        b.task_db_path = shared_tasks.clone();
        let err = a.validate_no_storage_overlap(&b).unwrap_err();
        assert!(
            err.to_string().contains("E_AUTHORITY_STORAGE_CONFLICT"),
            "err={err}"
        );
        // 对称性
        let err2 = b.validate_no_storage_overlap(&a).unwrap_err();
        assert!(err2.to_string().contains("E_AUTHORITY_STORAGE_CONFLICT"));
    }

    #[test]
    fn test_validate_no_storage_overlap_parent_child_dir() {
        // 父子目录交集：C:\data 与 C:\data\workspaces 应冲突（评审新增）
        let tmp = tempfile::tempdir().unwrap();
        let mut a = cfg_with(&tmp.path().join("a"));
        let mut b = cfg_with(&tmp.path().join("b"));
        // a 的 data_root 是 b 的 data_root 的子目录
        a.data_root = tmp.path().join("data").join("workspaces");
        b.data_root = tmp.path().join("data");
        // 分别规范化，确保二者保留父子关系
        std::fs::create_dir_all(&a.data_root).unwrap();
        std::fs::create_dir_all(&b.data_root).unwrap();
        let err = a.validate_no_storage_overlap(&b).unwrap_err();
        assert!(
            err.to_string().contains("E_AUTHORITY_STORAGE_CONFLICT"),
            "父子目录应判冲突, err={err}"
        );
    }

    #[test]
    fn test_paths_conflict_prefix_not_false_positive() {
        // /data/foo 与 /data/foobar 不应因字符串前缀判冲突
        assert!(!paths_conflict(
            std::path::Path::new("/data/foo"),
            std::path::Path::new("/data/foobar")
        ));
        // 真父子应判冲突
        assert!(paths_conflict(
            std::path::Path::new("/data"),
            std::path::Path::new("/data/workspaces")
        ));
    }

    #[test]
    fn test_storage_paths_are_normalized() {
        // realpath 规范化：相对/绝对差异不应造成假冲突或漏报
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        std::fs::create_dir_all(&root).unwrap();
        let cfg = cfg_with(&root);
        let paths = cfg.storage_paths();
        let roles: Vec<&str> = paths.iter().map(|(r, _)| *r).collect();
        assert!(roles.contains(&"task_db"));
        assert!(roles.contains(&"registry"));
        assert!(roles.contains(&"data_root"));
        assert!(roles.contains(&"codegraph"));
        assert!(roles.contains(&"stage_toggle"));
        // data_root 实际存在，应 realpath 为绝对路径
        assert!(paths
            .iter()
            .any(|(r, p)| *r == "data_root" && p.is_absolute()));
    }
}
