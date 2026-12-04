//! 表分类与迁移阻断检查（tasks.md 7.2 / design §4.1「表归属」）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §4.1。
//! Requirements 覆盖：4.3、4.4、4.10。
//!
//! - **4.3**：表清单从实际库 `sqlite_master` 生成（不是写死），再与 design §4.1
//!   的分类表对照；
//! - **4.4**：实际库中出现 §4.1 未分类的表 → 迁移被阻断并逐表上报
//!   （fail-closed：宁可阻断也不猜测归属）；
//! - **4.10**：`defect_patterns` / `defect_fixes` 归 H 层，`token_savings_ledger`
//!   归 O 层（design §4.1 与 §12 U-05 待确认项的最终归属，随本模块固化）。
//!
//! 层级语义（design §4.1）：
//! - **G（治理，不可再生）**：迁入 `governance.db`，迁移零丢失；
//! - **K（图谱，可再生）**：放 `graph.db`，可整体丢弃重建；
//! - **H（图谱侧派生）**：放 `graph.db`，按内容键迁移、独立备份；
//! - **O（运行态，可丢弃）**：不迁移。
//!
//! 只读性：本模块只执行 `SELECT` / `PRAGMA`，不写任何表。

use std::fmt;

use rusqlite::Connection;

// ============================================
// design §4.1 分类表清单（单源）
// ============================================

/// G 层：身份（workspaces 改造为 workspace_views、别名、注册表并入、容器挂载）。
///
/// `daemon_branches`（2026-12-04 生产二跑补齐）：daemon 侧分支注册，与
/// `daemon_workspaces` 同属治理身份，不可再生。
pub const LAYER_G_IDENTITY: &[&str] = &[
    "workspaces",
    "workspace_reconciliation_aliases",
    "daemon_workspaces",
    "daemon_branches",
    "container_mount_mappings",
];

/// G 层：任务与步骤。
pub const LAYER_G_TASKS: &[&str] = &[
    "tasks",
    "task_steps",
    "task_events",
    "change_audit",
    "task_dependencies",
    "task_assignments",
    "task_supersede_relations",
    "task_supersede_events",
    "task_symbol_changes",
    "task_quality_findings",
];

/// G 层：Role Contract 与身份。
pub const LAYER_G_ROLE_CONTRACT: &[&str] = &[
    "agent_registrations",
    "role_contracts",
    "role_workers",
    "role_worker_instances",
    "role_runtime_provenance",
    "role_contract_lineages",
    "role_contract_revisions",
    "task_step_role_contract_bindings",
    "task_contract_revisions",
    "task_role_view_events",
];

/// G 层：verdict、证据、门禁。
pub const LAYER_G_VERDICT_GATE: &[&str] = &[
    "task_verdict_events",
    "task_evidence_events",
    "task_gate_decisions",
    "verifier_registry",
    "verifier_revocation_records",
    "evidence_retention_config",
    "verdict_normalization_rules",
    "verdict_normalization_rule_revocations",
];

/// G 层：P3 identity 与 attestation。
pub const LAYER_G_P3_IDENTITY: &[&str] = &[
    "artifact_identities",
    "interface_identities",
    "interface_provider_selections",
    "dependency_edges",
    "action_identities",
    "attestation_records",
    "attestation_revocation_records",
];

/// G 层：lease 与账本。
pub const LAYER_G_LEASE_LEDGER: &[&str] = &[
    "task_leases",
    "task_lease_events",
    "task_operation_ledger",
    "canonicalization_rule_sets",
    "canonicalization_rule_revocations",
    "workspace_authority_captures",
    "task_workspace_bindings",
    "task_loop_capability_promotion_events",
];

/// G 层：审计与授权。
pub const LAYER_G_AUDIT_AUTH: &[&str] = &[
    "audit_chain",
    "audit_key_rotations",
    "file_edit_audit",
    "destructive_operations",
    "pki_principals",
    "pki_issued_certs",
    "pki_revocations",
    "pki_enrollment_tokens",
    "workspace_principal_grants",
    "write_grants",
    "write_audit_events",
];

/// G 层：规则与配置（schema_version 为治理库自己的版本）。
pub const LAYER_G_RULES_CONFIG: &[&str] = &[
    "agent_rule_candidates",
    "agent_rules",
    "agent_rule_sync_log",
    "guardrail_rules",
    "rollback_config",
    "gc_policies",
    "stage_toggles",
    "toggle_audit_log",
    "independence_policies",
    "schema_version",
];

/// K 层：内容与快照（含 CAS 表，Requirement 4.11 吸收 cas.db / global-cas.db）。
pub const LAYER_K_CONTENT: &[&str] = &[
    "file_contents",
    "file_instances",
    "symbols",
    "calls",
    "symbol_contents",
    "cas_file_cache",
    "cas_symbols",
    "cas_symbol_contents",
    "cas_raw_calls",
    "cas_imports",
    "cas_pending_refs",
    "file_generations",
    "workspace_manifests",
    "workspace_snapshot_map",
    "resolved_edges",
];

/// K 层：扫描与分析结果。
///
/// `clone_groups` / `clone_group_members`（2026-12-04 生产二跑补齐）：
/// `clone_pairs` 的聚合视图，随扫描结果整体可再生。
pub const LAYER_K_SCAN: &[&str] = &[
    "semgrep_findings",
    "semgrep_scans",
    "guardrail_findings",
    "change_impacts",
    "evolution_metrics",
    "clone_pairs",
    "clone_groups",
    "clone_group_members",
    "cross_repo_deps",
    "external_symbols",
    "package_versions",
    "file_ownership",
    "coverage_data",
    "test_case_relations",
    "workspace_scan_runs",
];

/// K 层：git 镜像（可从 git 历史重放）。
pub const LAYER_K_GIT: &[&str] = &["git_commits", "git_file_changes", "git_symbol_changes"];

/// K 层：工具链（可重新探测）。
pub const LAYER_K_TOOLCHAIN: &[&str] = &[
    "toolchains",
    "workspace_toolchains",
    "workspace_build_contexts",
];

/// H 层：图谱侧派生（Requirement 4.10：defect_patterns / defect_fixes 固定归 H）。
pub const LAYER_H: &[&str] = &[
    "file_versions",
    "file_symbol_versions",
    "call_versions",
    "comments",
    "symbol_summaries",
    "symbol_embeddings",
    "symbol_rationale",
    "test_runs",
    "defect_patterns",
    "defect_fixes",
    "archived_files",
];

/// O 层：运行态，可丢弃、不迁移（Requirement 4.10：token_savings_ledger 固定归 O）。
///
/// `schema_migrations`（旧迁移版本记录）与 `task_symbol_changes_bak_<ts>`（历史
/// 时间戳备份表）由 2026-12-04 生产二跑补齐：均属不可迁移的运行/备份态。
pub const LAYER_O: &[&str] = &[
    "token_savings_ledger",
    "gc_runs",
    "jobs",
    "staging_entries",
    "backup_history",
    "schema_migrations_log",
    "schema_migrations",
    "task_symbol_changes_bak_1785855292",
    "http_dedup",
    "agent_sessions",
    "workspace_active_session",
    "daemon_state",
];

/// SQLite FTS5 影子表后缀（虚表 `<name>_fts` + 4 张影子表）。
///
/// 全文索引是**可从主表重建的派生数据**，不随治理库迁移（否则会把可再生产物
/// 带进不可再生的 `governance.db`）。用确定性后缀识别，避免按业务语义猜测；
/// 非此后缀的未知表仍按 §4.4 fail-closed 阻断。
pub const FTS_SHADOW_SUFFIXES: &[&str] = &[
    "_fts",
    "_fts_config",
    "_fts_data",
    "_fts_docsize",
    "_fts_idx",
];

/// 是否为 SQLite FTS5 虚表/影子表（`messages_fts`、`messages_fts_data` 等）。
pub fn is_fts_shadow_table(name: &str) -> bool {
    FTS_SHADOW_SUFFIXES
        .iter()
        .any(|suffix| name.len() > suffix.len() && name.ends_with(suffix))
}

// ============================================
// 层级
// ============================================

/// 归属层级（design §4.1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
    /// 治理，不可再生，迁移零丢失（→ governance.db）。
    G,
    /// 图谱，可再生（→ graph.db，可整体重建）。
    K,
    /// 图谱侧派生（→ graph.db，按内容键迁移、独立备份）。
    H,
    /// 运行态，可丢弃，不迁移。
    O,
}

impl Layer {
    /// G 层全部分组（分组顺序仅用于遍历展示，不影响判定）。
    pub const fn g_groups() -> [&'static [&'static str]; 8] {
        [
            LAYER_G_IDENTITY,
            LAYER_G_TASKS,
            LAYER_G_ROLE_CONTRACT,
            LAYER_G_VERDICT_GATE,
            LAYER_G_P3_IDENTITY,
            LAYER_G_LEASE_LEDGER,
            LAYER_G_AUDIT_AUTH,
            LAYER_G_RULES_CONFIG,
        ]
    }

    /// K 层全部分组。
    pub const fn k_groups() -> [&'static [&'static str]; 4] {
        [
            LAYER_K_CONTENT,
            LAYER_K_SCAN,
            LAYER_K_GIT,
            LAYER_K_TOOLCHAIN,
        ]
    }
}

impl fmt::Display for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Layer::G => write!(f, "G"),
            Layer::K => write!(f, "K"),
            Layer::H => write!(f, "H"),
            Layer::O => write!(f, "O"),
        }
    }
}

/// 纯查找：按 design §4.1 分类单表。未收录的表返回 `None`（Req 4.4 阻断依据）。
pub fn classify(table: &str) -> Option<Layer> {
    let name = table.trim();
    if name.is_empty() {
        return None;
    }
    for group in Layer::g_groups() {
        if group.contains(&name) {
            return Some(Layer::G);
        }
    }
    for group in Layer::k_groups() {
        if group.contains(&name) {
            return Some(Layer::K);
        }
    }
    if LAYER_H.contains(&name) {
        return Some(Layer::H);
    }
    if LAYER_O.contains(&name) {
        return Some(Layer::O);
    }
    // FTS5 虚表与影子表：可再生派生，按确定性后缀归 O（不迁移）
    if is_fts_shadow_table(name) {
        return Some(Layer::O);
    }
    None
}

// ============================================
// sqlite_master 清单与对照
// ============================================

/// 从实际库 `sqlite_master` 生成用户表清单（Requirement 4.3）。
///
/// 排除 `sqlite_%` 内部表（`sqlite_sequence`、`sqlite_stat1` 等）。 vec1 表名按
/// `sqlite_master` 行序返回，不做排序——分类判定与顺序无关，排序留给报告层。
pub fn list_tables(conn: &Connection) -> Result<Vec<String>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut tables = Vec::new();
    for row in rows {
        tables.push(row?);
    }
    Ok(tables)
}

/// 单库分类报告（Requirement 4.3 / 4.4）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassificationReport {
    /// 实际库中每张用户表及其归属层（按表名排序）。
    pub classified: Vec<(String, Layer)>,
    /// design §4.1 未收录的表（非空 ⇒ 迁移必须阻断）。
    pub unclassified: Vec<String>,
    /// design §4.1 收录但实际库不存在的表（信息项，不阻断：如全新库或 H/O 层未生成）。
    pub declared_but_absent: Vec<String>,
}

impl ClassificationReport {
    /// 迁移是否放行（Requirement 4.4：未分类表非空即阻断）。
    pub fn is_migration_allowed(&self) -> bool {
        self.unclassified.is_empty()
    }

    /// 稳定的人读阻断说明（供迁移计划/证据上报）。
    pub fn blocking_summary(&self) -> String {
        if self.is_migration_allowed() {
            format!(
                "未分类表 0 张，迁移放行（分类 {} 张，声明缺席 {} 张）",
                self.classified.len(),
                self.declared_but_absent.len()
            )
        } else {
            format!(
                "迁移阻断：design §4.1 未分类表 {} 张：{}",
                self.unclassified.len(),
                self.unclassified.join(", ")
            )
        }
    }
}

/// 对照入口：读实际库 `sqlite_master`，与 design §4.1 分类对照（Requirement 4.3/4.4）。
pub fn classify_database(conn: &Connection) -> Result<ClassificationReport, rusqlite::Error> {
    let actual = list_tables(conn)?;
    let mut classified = Vec::new();
    let mut unclassified = Vec::new();
    for table in &actual {
        match classify(table) {
            Some(layer) => classified.push((table.clone(), layer)),
            None => unclassified.push(table.clone()),
        }
    }
    // 排序保证报告确定性（不依赖 sqlite_master 物理序）
    classified.sort_by(|a, b| a.0.cmp(&b.0));
    unclassified.sort();

    // 声明缺席（信息项）：design §4.1 收录、实际库不存在
    let mut declared_but_absent: Vec<String> = Vec::new();
    let mut push_absent = |group: &[&str]| {
        for name in group {
            if !actual.iter().any(|t| t == name) && !declared_but_absent.iter().any(|t| t == name) {
                declared_but_absent.push((*name).to_string());
            }
        }
    };
    for group in Layer::g_groups() {
        push_absent(group);
    }
    for group in Layer::k_groups() {
        push_absent(group);
    }
    push_absent(LAYER_H);
    push_absent(LAYER_O);
    declared_but_absent.sort();

    Ok(ClassificationReport {
        classified,
        unclassified,
        declared_but_absent,
    })
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn test_classify_requirement_4_10_fixed_layers() {
        // Req 4.10：defect_patterns / defect_fixes 归 H，token_savings_ledger 归 O
        assert_eq!(classify("defect_patterns"), Some(Layer::H));
        assert_eq!(classify("defect_fixes"), Some(Layer::H));
        assert_eq!(classify("token_savings_ledger"), Some(Layer::O));
        // 代表性抽查
        assert_eq!(classify("workspaces"), Some(Layer::G));
        assert_eq!(classify("task_operation_ledger"), Some(Layer::G));
        assert_eq!(classify("symbols"), Some(Layer::K));
        assert_eq!(classify("cas_file_cache"), Some(Layer::K));
        assert_eq!(classify("schema_version"), Some(Layer::G));
        assert_eq!(classify("daemon_state"), Some(Layer::O));
    }

    #[test]
    fn test_classify_unknown_and_degenerate() {
        assert_eq!(classify("totally_unknown_table"), None);
        assert_eq!(classify(""), None);
        assert_eq!(classify("   "), None);
        // sqlite 内部表不属于用户表域
        assert_eq!(classify("sqlite_sequence"), None);
    }

    #[test]
    fn test_design_4_1_groups_have_no_duplicates() {
        // 同一张表重复归类会掩盖冲突；分类清单必须互斥且无重复
        let mut seen = std::collections::BTreeMap::new();
        fn check<'a>(group: &[&'a str], seen: &mut std::collections::BTreeMap<&'a str, bool>) {
            for name in group {
                let prev = seen.insert(*name, true);
                assert!(prev.is_none(), "表 {name} 在 design §4.1 清单中重复出现");
            }
        }
        for group in Layer::g_groups() {
            check(group, &mut seen);
        }
        for group in Layer::k_groups() {
            check(group, &mut seen);
        }
        check(LAYER_H, &mut seen);
        check(LAYER_O, &mut seen);
        // 分层之间也不得交叉
        assert_eq!(classify("workspaces"), Some(Layer::G));
        assert!(classify("file_versions") == Some(Layer::H));
    }

    #[test]
    fn test_list_tables_excludes_sqlite_internal() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE workspaces (id INTEGER PRIMARY KEY);
             CREATE TABLE tasks (id TEXT PRIMARY KEY);
             CREATE TABLE something_new (id INTEGER);",
        )
        .unwrap();
        conn.execute("INSERT INTO workspaces (id) VALUES (1)", [])
            .unwrap(); // 触发 sqlite_sequence
        let tables = list_tables(&conn).unwrap();
        assert_eq!(tables, vec!["something_new", "tasks", "workspaces"]);
        assert!(!tables.iter().any(|t| t.starts_with("sqlite_")));
    }

    #[test]
    fn test_classify_database_blocks_unclassified() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE workspaces (id INTEGER PRIMARY KEY);
             CREATE TABLE symbols (id INTEGER PRIMARY KEY);
             CREATE TABLE defect_patterns (id INTEGER PRIMARY KEY);
             CREATE TABLE mystery_table (id INTEGER);",
        )
        .unwrap();
        let report = classify_database(&conn).unwrap();
        assert!(
            !report.is_migration_allowed(),
            "未分类表必须阻断迁移（Req 4.4）"
        );
        assert_eq!(report.unclassified, vec!["mystery_table"]);
        assert!(report.blocking_summary().contains("mystery_table"));
        // 已知表分类正确
        let layer_of = |t: &str| {
            report
                .classified
                .iter()
                .find(|(name, _)| name == t)
                .map(|(_, l)| *l)
                .unwrap()
        };
        assert_eq!(layer_of("workspaces"), Layer::G);
        assert_eq!(layer_of("symbols"), Layer::K);
        assert_eq!(layer_of("defect_patterns"), Layer::H);
    }

    #[test]
    fn test_classify_database_allows_known_tables_and_reports_absent() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE workspaces (id INTEGER PRIMARY KEY);
             CREATE TABLE tasks (id TEXT PRIMARY KEY);",
        )
        .unwrap();
        let report = classify_database(&conn).unwrap();
        assert!(report.is_migration_allowed());
        assert!(report.unclassified.is_empty());
        // 声明缺席为信息项：K/H/O 层大表在全新测试库中不存在，不阻断
        assert!(report.declared_but_absent.contains(&"symbols".to_string()));
        assert!(report
            .declared_but_absent
            .contains(&"token_savings_ledger".to_string()));
        assert!(report
            .blocking_summary()
            .starts_with("未分类表 0 张，迁移放行"));
    }

    #[test]
    fn test_empty_database_report_is_allowed() {
        // 全新空库：没有用户表，也没有未分类表 → 放行（0 表可迁移）
        let conn = Connection::open_in_memory().unwrap();
        let report = classify_database(&conn).unwrap();
        assert!(report.is_migration_allowed());
        assert!(report.classified.is_empty());
        assert!(report.unclassified.is_empty());
    }

    /// 生产二跑回归（2026-12-04）：§4.1 清单未覆盖的实际表补齐。
    #[test]
    fn test_production_schema_drift_tables_are_classified() {
        assert_eq!(classify("clone_groups"), Some(Layer::K));
        assert_eq!(classify("clone_group_members"), Some(Layer::K));
        assert_eq!(classify("daemon_branches"), Some(Layer::G));
        assert_eq!(classify("schema_migrations"), Some(Layer::O));
        assert_eq!(
            classify("task_symbol_changes_bak_1785855292"),
            Some(Layer::O)
        );
    }

    /// FTS5 虚表与影子表按确定性后缀归 O，未知业务表仍 fail-closed。
    #[test]
    fn test_fts_shadow_tables_are_derived_and_unknown_stays_unclassified() {
        for table in [
            "messages_fts",
            "messages_fts_config",
            "messages_fts_data",
            "messages_fts_docsize",
            "messages_fts_idx",
            "sessions_fts",
            "symbols_fts_data",
        ] {
            assert_eq!(classify(table), Some(Layer::O), "{table} 应为 O 层");
            assert!(is_fts_shadow_table(table));
        }
        // 非 FTS 后缀的未知表不得被规则放行
        for table in ["fts", "_fts", "reports", "messages_ftsx", "custom_table"] {
            assert_eq!(classify(table), None, "{table} 必须保持未分类（阻断）");
        }
    }
}
