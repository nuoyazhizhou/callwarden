//! daemon 诊断能力（design §3 组件 7 `Diagnostics`）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §3
//! （性能问题诊断方法）与 §3 组件 7。
//!
//! 子模块：
//! - [`timing`]：命令耗时四段拆分与 `TimingReport`（tasks.md 1.2）

pub mod timing;
