//! CLI 模块（Phase 5-1 + 5-3）
//!
//! 对齐 Python `cli/main.py`、`release/config_loader.py` 和 `cli/console.py`：
//! - `config`: 分层配置加载器（TOML + env + CLI 三层优先级）
//! - `readonly`: 只读命令识别（`_is_readonly_command` / `_is_readonly_args`）
//! - `router`: local/enterprise/auto 路由决策（Phase 5-1 B）
//! - `output`: 兼容输出层（彩色文本 + 格式化 + JSON）（Phase 5-3）
//! - `stats`: stats 子命令业务逻辑（Phase 5-1 C 垂直切片）
//!
//! 契约：
//! - docs/design/phase5-1-cli-config-contract.md
//! - docs/design/phase5-1b-router-contract.md
//! - docs/design/phase5-3-output-layer-contract.md
//! - docs/design/phase5-1c-stats-vertical-slice-contract.md

pub mod build_context;
pub mod config;
pub mod graph_query;
pub mod graph_traversal;
pub mod output;
pub mod readonly;
pub mod refresh;
pub mod router;
pub mod runtime;
pub mod stats;
pub mod symbol;
pub mod task_enterprise;
pub mod workspace;

// —— 过渡 re-export（tasks.md 19.1）——
// 以下 10 个库模块已迁入 `daemon::services`（daemon 复用的查询/签名/PKI 能力下沉，
// daemon 侧引用已改为 `crate::daemon::services::*`）。`cw` bin（src/bin/cw_cli.rs）
// 仍经 `cli::` 路径引用，故此处保留 re-export 作为过渡；tasks.md 19.4 删除 `cw`
// bin 后一并移除。
pub use crate::daemon::services::external;
pub use crate::daemon::services::file_query;
pub use crate::daemon::services::grep;
pub use crate::daemon::services::impact;
pub use crate::daemon::services::issues_tests;
pub use crate::daemon::services::pki;
pub use crate::daemon::services::search;
pub use crate::daemon::services::security;
pub use crate::daemon::services::status;
pub use crate::daemon::services::task;
