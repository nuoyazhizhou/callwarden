//! daemon 诊断能力（design §3 组件 7 `Diagnostics`）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §3
//! （性能问题诊断方法）与 §3 组件 7。
//!
//! 子模块：
//! - [`timing`]：命令耗时四段拆分与 `TimingReport`（tasks.md 1.2）
//! - [`db_stats`]：只读数据库统计（行数 / 页 / 副本上的 dbstat 占用，tasks.md 1.4）

pub mod db_stats;
pub mod timing;
