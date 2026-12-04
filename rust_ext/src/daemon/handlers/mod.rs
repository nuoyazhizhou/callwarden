//! daemon RPC 适配层模块（薄 handler：参数校验 + 服务调用 + JSON 组装）。
//!
//! - [`graph_model`]：ADR 图模型 RPC（tasks.md 17.1 / design §5 组件 1/2）
//! - [`graph_model_migration`]：阶段 3 执行入口 RPC（tasks.md 18-remediation-A / design §8.1）
//! - [`governance_migration`]：阶段 2 治理库 bootstrap RPC（stage3-checkpoint-G5 整改）

pub mod governance_migration;
pub mod graph_model;
pub mod graph_model_migration;
