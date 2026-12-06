//! daemon 复用的查询/签名/PKI 库能力（tasks.md 19.1 自 `cli/` 迁入，行为不变）。
//!
//! 来源：`rust_ext/src/cli/{external,file_query,grep,impact,issues_tests,pki,search,security,status,task}.rs`。
//! daemon RPC handler（snapshot_state / query_compat_handlers / fs_handlers 等）
//! 与 `cw-daemon` bin 直接经 `crate::daemon::services::*` 引用；旧 `cli::*` 路径
//! 由 cli/mod.rs 过渡 re-export 兼容（tasks.md 19.4 删除 `cw` bin 后移除）。

pub mod external;
pub mod file_query;
pub mod grep;
pub mod impact;
pub mod issues_tests;
pub mod pki;
pub mod search;
pub mod security;
pub mod status;
pub mod task;
