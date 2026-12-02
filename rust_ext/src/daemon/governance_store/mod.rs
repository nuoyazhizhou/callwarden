//! 治理库存储层（design §5.1「治理库中的身份表」，tasks.md 7.1）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §5.1。
//!
//! 子模块：
//! - [`schema`]：`governance.db` DDL——五张新增表、`workspaces` 追加列、
//!   active 行部分唯一索引、唯一性收窄记录（tasks.md 7.1）

pub mod schema;
