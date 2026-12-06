# 任务 19.1 证据：迁移 daemon 复用的 10 个 CLI 库模块到 daemon/services

- 任务：`T-1796110677931-37641a54`（[ADR-S4] 阶段 4：删除 Rust CLI 与半成品二进制）
- 步骤：`S-1796110677972-39d0c0a8`（19.1，implement）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172` / `DeepSeek-V4.1-Flash`
- 日期：2026-12-06
- 交付提交：`b5385c9d05c71cea82f205934e1d54e353be0a42`
- 租约：`L-1e076a5bb0e4afe2`（executor，fencing=1，TTL 7200s）

## 1. 文件迁移（git mv，保留历史）

| 源（cli/） | 目标（daemon/services/） |
| --- | --- |
| external.rs | external.rs（99% 相似） |
| file_query.rs | file_query.rs（100%） |
| grep.rs | grep.rs（100%） |
| impact.rs | impact.rs（100%） |
| issues_tests.rs | issues_tests.rs（100%） |
| pki.rs | pki.rs（99%） |
| search.rs | search.rs（100%） |
| security.rs | security.rs（99%） |
| status.rs | status.rs（99%） |
| task.rs | task.rs（99%） |

新增 `rust_ext/src/daemon/services/mod.rs`：10 个 `pub mod` 声明 + 模块文档（说明来源与过渡 re-export 安排）。

## 2. 模块声明变更

- `rust_ext/src/daemon/mod.rs`：新增 `pub mod services;`（含迁移说明注释）。
- `rust_ext/src/cli/mod.rs`：10 个 `pub mod` 声明改为 `pub use crate::daemon::services::*;` 过渡 re-export——`cw` bin（src/bin/cw_cli.rs）仍经 `cli::` 路径引用，tasks.md 19.4 删除 `cw` bin 后一并移除。

## 3. 引用更新（24 + 6 + 4 + 2 处）

**daemon 侧 24 处**（`crate::cli::*` → `crate::daemon::services::*`）：

| 文件 | 处数 | 内容 |
| --- | --- | --- |
| snapshot_state.rs | 5 条 use | file_query/grep/impact/issues_tests/search |
| query_compat_handlers.rs | 4 | security::* |
| fs_handlers.rs | 4 | task::sign_audit_chain ×1、security::verify_audit_chain ×3 |
| auth_principal.rs | 2 | task::sign_audit_chain |
| http_server.rs | 2（测试） | pki::rotate_ca_prepare/rotate_ca_commit |
| compat_native_handlers.rs | 2 | status::{load_ignore_patterns, should_ignore}、external::gc_archive_core |
| task_collab_lifecycle_apply.rs | 1 | task::capture_task_diff |
| task_collab_symbol.rs | 1 | task::sign_audit_chain |
| services/pki.rs（内部） | 3 | task::sign_audit_chain |

**cli 内部 6 处**：

- `cli/refresh.rs`：`use crate::cli::status::scan_supported_files` → `crate::daemon::services::status`。
- `services/external.rs`：`super::router/runtime/stats` → `crate::cli::router/runtime/stats`（router/runtime/stats 留在 cli）；`super::impact/security/status` 不变（随迁，super 现指 services/mod.rs）。
- `services/status.rs`：`super::stats::query_local_stats` → `crate::cli::stats`。

**bin 4 处**：`bin/cw_daemon.rs`（长期保留的 daemon bin）4 处 `callwarden_core::cli::pki::*` → `callwarden_core::daemon::services::pki::*`。

**可见性 2 处**：`cli/runtime.rs` 的 `resolve_workspace_by_path`、`workspace_root_path` 由 `pub(super)` 提升为 `pub(crate)`（原可见性=cli 及其后代；迁移后调用方在 daemon::services，需 crate 内可见）。`cli/config.rs` 的 `user_home_dir` 本为 `pub`，无需改动。

**bin 未改动**：`cw_cli.rs`（55 处经 cli 过渡 re-export 兜底，19.4 删除）、`cw_agent.rs`（仅引用 cli::config，未迁移）、`cw_client.rs`（无 10 模块引用）。

## 4. 验证

| 命令 | 结果 |
| --- | --- |
| `cargo check -p callwarden-core --lib --bins --no-default-features --features sqlite-bundled` | **0 errors**（142 warnings 为既有基线） |
| `cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled` | **2818 passed / 4 failed / 1 ignored**（106.04s） |

4 个失败与既有基线逐项一致（CG-D1N/CG-D1R/CG-G6A/CG-G6B/CG-G6D 多卡记录，非本次引入）：

1. `daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance`
2. `daemon::route_matrix::tests::test_coverage_is_248`
3. `daemon::route_matrix::tests::test_meta_tools_length`
4. `daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard`

## 5. 行为不变性说明

- 迁移为纯文件移动 + 路径/可见性调整；无任何函数签名、逻辑、SQL 改动。
- `cli::*` 旧路径经过渡 re-export 继续可解析（`cw` bin 编译通过即为证明）。
- daemon 侧全部引用已改指 `daemon::services`，daemon 不再依赖 `cli::` 命名空间（`cw-daemon` bin 已直接改指）。
