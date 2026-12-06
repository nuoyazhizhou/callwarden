//! CLI 模块（Phase 5-1 + 5-3 收敛后残留基础设施）
//!
//! 任务 19.4（ADR 收敛阶段 4）：Rust `cw` bin（`src/bin/cw_cli.rs`）与仅服务它的
//! 业务模块（build_context/graph_query/graph_traversal/refresh/symbol/
//! task_enterprise/workspace）已删除；生产 `cw` 是 Python entry point
//! （pyproject.toml: cw = cli.main:main）。本模块只剩 daemon 复用的基础设施：
//! - `config`: 分层配置加载器（TOML + env + CLI 三层优先级）
//! - `readonly`: 只读命令识别（`_is_readonly_command` / `_is_readonly_args`）
//! - `router`: local/enterprise/auto 路由决策（Phase 5-1 B）
//! - `output`: 兼容输出层（彩色文本 + 格式化 + JSON）（Phase 5-3）
//! - `runtime`: 统一执行上下文与数据源路由
//! - `stats`: stats 查询本地实现（daemon services/status 复用）
//!
//! 10 个共享业务实现（external/file_query/grep/impact/issues_tests/pki/
//! search/security/status/task）已迁入 `daemon::services`（任务 19.1），daemon
//! 侧直接使用 `crate::daemon::services::*`。
//!
//! 契约：
//! - docs/design/phase5-1-cli-config-contract.md
//! - docs/design/phase5-1b-router-contract.md
//! - docs/design/phase5-3-output-layer-contract.md

pub mod config;
pub mod output;
pub mod readonly;
pub mod router;
pub mod runtime;
pub mod stats;
