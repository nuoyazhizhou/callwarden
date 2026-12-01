//! 迁移基础设施（design §8）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8「迁移路径」。
//!
//! 子模块：
//! - [`baseline_backup`]：阶段 0 备份与基线清单（tasks.md 1.7 / design §8.1）
//! - [`digest`]：治理表摘要 `governance_table_digest`（tasks.md 1.6 / design §8.2）

pub mod baseline_backup;
pub mod digest;
