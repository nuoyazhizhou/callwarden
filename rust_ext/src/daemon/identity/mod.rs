//! Identity_Service：路径规范化、git 探测、登记判定与 rel_path 校验。
//!
//! 对应 design §5.3 / §5.4 / §6.1–§6.4 与 Req 9、Req 10（阶段 1）。
//! 纯逻辑与只读文件系统/git 探测不写任何表；写表仅发生在
//! [`register_workspace`]（governance.db 的 repo/workspace 注册，任务 14.1）。

pub mod git_probe;
pub mod path_canon;
pub mod project_store;
pub mod register_decision;
pub mod rel_path_guard;
pub mod register_workspace;

/// 身份服务共享错误类型（`PathError` 结构同时承载 git 探测与登记判定错误码）。
pub use path_canon::PathError as IdentityError;
