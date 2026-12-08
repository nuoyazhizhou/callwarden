//! 迁移基础设施（design §8）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8「迁移路径」。
//!
//! 子模块：
//! - [`baseline_backup`]：阶段 0 备份与基线清单（tasks.md 1.7 / design §8.1）
//! - [`digest`]：治理表摘要 `governance_table_digest`（tasks.md 1.6 / design §8.2）
//! - [`stage_prereq`]：阶段 1 前置检查 `E_STAGE1_PREREQ_MISSING`（tasks.md 3.1）
//! - [`legacy_root_inventory`]：旧数据根迁移清单（tasks.md 3.3）
//! - [`table_classification`]：表分类与迁移阻断检查（tasks.md 7.2 / design §4.1）
//! - [`workspace_merge`]：遗留 workspace 合并去重计划（tasks.md 7.3 / design §6.4、§8.3）
//! - [`plan_report`]：迁移计划呈现与确认门（tasks.md 7.4 / design §8.3）
//! - [`split_governance`]：治理表迁移执行（tasks.md 8.1 / design §8）
//! - [`verify`]：迁移校验（tasks.md 8.2 / design §8.2）
//! - [`b2_backup`]：B2 增量基线备份（tasks.md 8.3 / design §8.6）
//! - [`cli`]：迁移与回滚子命令入口（tasks.md 8.4 / design §8.1 阶段 2 编排）
//! - [`migrate_h_layer`]：H 层数据迁移（tasks.md 16.1 / design §8.1 阶段 3）
//! - [`reindex_compare`]：重新索引后符号数比对（tasks.md 16.2 / design §8.1 阶段 3）

pub mod b2_backup;
pub mod baseline_backup;
pub mod cli;
pub mod delta_export;
pub mod delta_import;
pub mod digest;
pub mod legacy_root_inventory;
pub mod file_instance_map;
pub mod migrate_h_layer;
pub mod plan_report;
pub mod reindex_compare;
pub mod rollback_window;
pub mod split_governance;
pub mod stage_prereq;
pub mod table_classification;
pub mod verify;
pub mod workspace_merge;
