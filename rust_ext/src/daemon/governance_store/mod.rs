//! 治理库存储层（design §5.1「治理库中的身份表」，tasks.md 7.1）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §5.1。
//!
//! 子模块：
//! - [`schema`]：`governance.db` DDL——五张新增表、`workspaces` 追加列、
//!   active 行部分唯一索引、唯一性收窄记录（tasks.md 7.1）
//! - [`graph_access`]：图谱库访问降级层——`graph_unavailable` 门、无跨库事务、
//!   图谱库禁外键引用治理表守卫（tasks.md 9.1）
//! - [`resolve`]：别名与 tombstone 解析及来源标记（tasks.md 9.2）

pub mod graph_access;
pub mod resolve;
pub mod schema;
