//! 治理库 `governance.db` schema（tasks.md 7.1 / design §5.1、§8.2）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §5.1「治理库中的身份表」
//! 与 §8.2「workspaces 例外校验」。Requirements 覆盖：4.5、5.2、5.7、10.9、16.5、16.8。
//!
//! 本模块只负责 DDL 定义与建表/追加列，不读写业务行：
//!
//! - 新增五张表（Requirement 16.5 新增表白名单）：[`repos`]、[`workspace_aliases`]、
//!   [`projects`]、[`project_members`]、[`authority_meta`]；
//! - `workspaces` 保留旧表名与旧 id（治理外键不变），旧七列原样保留（§8.2），
//!   §5.1 新字段以追加列形式加入；
//! - `(canonical_root, scope_prefix)` 的 active 行部分唯一索引（Requirement 10.9）；
//! - 唯一性收窄（旧列 UNIQUE → 部分唯一索引）作为 schema 变更记入 `schema_version`
//!   表（Requirement 16.8）。
//!
//! 两条建表路径：
//!
//! 1. **全新建库**：[`create_governance_schema`] 一次性建齐全部表与索引；
//! 2. **迁移路径**（阶段 2）：旧 `workspaces` 行先复制进新库，再由
//!    [`append_workspaces_columns`] 追加 §5.1 新列，最后
//!    [`create_workspaces_active_unique_index`] 建部分唯一索引。
//!
//! 已知 SQLite 约束（迁移路径）：`ALTER TABLE ADD COLUMN` 不支持带 `UNIQUE` /
//! `CHECK`，故迁移路径的 `workspace_instance_id` 唯一性与 kind/status 枚举约束由
//! 迁移工具（tasks.md 8.1）在写入前校验；全新建库路径由本模块 DDL 完整表达。

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

// ============================================
// 常量
// ============================================

/// 治理库 schema 版本（G 层自己的版本，design §4.1 规则与配置行）。
pub const GOVERNANCE_SCHEMA_VERSION: &str = "governance-1";

/// 新增表白名单（Requirement 16.5）：`governance.db` 相对旧库只允许新增这五张表。
pub const GOVERNANCE_ADDED_TABLES: [&str; 5] = [
    "repos",
    "workspace_aliases",
    "projects",
    "project_members",
    "authority_meta",
];

/// 旧 `workspaces` 七列（design §8.2 / Requirement 16.3）：迁移后同 id、同值不变。
pub const WORKSPACES_LEGACY_COLUMNS: [&str; 7] = [
    "name",
    "root_path",
    "created_at",
    "is_active",
    "description",
    "active_task_id",
    "runtime_policy",
];

/// §5.1 追加列（列名，ALTER DDL 片段）。迁移路径逐条 `ALTER TABLE ADD COLUMN`；
/// 顺序与 design §5.1 结构声明一致。
pub const WORKSPACES_ADDED_COLUMNS: [(&str, &str); 12] = [
    ("repo_id", "INTEGER"),
    ("canonical_root", "TEXT NOT NULL DEFAULT ''"),
    ("display_root", "TEXT NOT NULL DEFAULT ''"),
    ("git_dir", "TEXT"),
    ("scope_prefix", "TEXT NOT NULL DEFAULT ''"),
    ("head_ref", "TEXT"),
    ("base_snapshot_id", "INTEGER"),
    // SQLite ADD COLUMN 不支持 UNIQUE：迁移路径以唯一索引替代（见 create_governance_schema）
    ("workspace_instance_id", "TEXT"),
    (
        "kind",
        "TEXT NOT NULL DEFAULT 'checkout' CHECK (kind IN ('checkout','scoped_view','tombstone'))",
    ),
    (
        "status",
        "TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','archived','tombstone'))",
    ),
    ("alias_of", "INTEGER"),
    ("last_active_at", "REAL NOT NULL DEFAULT 0"),
];

/// active 行部分唯一索引名（Requirement 10.9）。
pub const WORKSPACES_ACTIVE_UNIQUE_INDEX: &str = "idx_workspaces_active_root_scope";

/// `workspace_instance_id` 唯一索引名（迁移路径，ALTER 无法带 UNIQUE）。
pub const WORKSPACES_INSTANCE_ID_INDEX: &str = "idx_workspaces_instance_id";

/// 唯一性收窄的 schema 变更说明（Requirement 16.8：记入迁移证据）。
pub const UNIQUENESS_NARROWING_NOTE: &str = "workspaces 唯一性收窄：旧 (root_path) 单列唯一/\
active 标志改为 (canonical_root, scope_prefix) 的 active 行部分唯一索引 \
idx_workspaces_active_root_scope（WHERE status = 'active'）；tombstone 行不再受唯一约束，\
别名行规范化后相同也能共存；该 schema 变更记入迁移证据（Requirement 16.8）";

// ============================================
// DDL
// ============================================

/// 全新建库 DDL：五张新增表 + `workspaces` 全形态（旧七列 + 追加列）+ 索引 +
/// `schema_version`。全部 `IF NOT EXISTS`，可重复执行。
const GOVERNANCE_SCHEMA_DDL: &str = "
CREATE TABLE IF NOT EXISTS repos (
    repo_id      INTEGER PRIMARY KEY AUTOINCREMENT,
    kind         TEXT NOT NULL CHECK (kind IN ('git','plain')),
    identity_key TEXT NOT NULL UNIQUE,
    origin_key   TEXT,
    hash_algo    TEXT CHECK (hash_algo IS NULL OR hash_algo IN ('sha1','sha256')),
    owner_key    TEXT NOT NULL,
    data_class   TEXT NOT NULL DEFAULT 'production'
                 CHECK (data_class IN ('production','test','external')),
    status       TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','missing','retired')),
    created_at   REAL NOT NULL,
    UNIQUE (owner_key, identity_key)
);

CREATE TABLE IF NOT EXISTS workspaces (
    id                    INTEGER PRIMARY KEY,
    name                  TEXT NOT NULL,
    root_path             TEXT NOT NULL,
    created_at            REAL NOT NULL,
    is_active             INTEGER NOT NULL DEFAULT 1,
    description           TEXT,
    active_task_id        TEXT,
    runtime_policy        TEXT NOT NULL DEFAULT 'standard',
    repo_id               INTEGER REFERENCES repos(repo_id),
    canonical_root        TEXT NOT NULL DEFAULT '',
    display_root          TEXT NOT NULL DEFAULT '',
    git_dir               TEXT,
    scope_prefix          TEXT NOT NULL DEFAULT '',
    head_ref              TEXT,
    base_snapshot_id      INTEGER,
    workspace_instance_id TEXT UNIQUE,
    kind                  TEXT NOT NULL DEFAULT 'checkout'
                          CHECK (kind IN ('checkout','scoped_view','tombstone')),
    status                TEXT NOT NULL DEFAULT 'active'
                          CHECK (status IN ('active','archived','tombstone')),
    alias_of              INTEGER REFERENCES workspaces(id),
    last_active_at        REAL NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS workspace_aliases (
    alias_id      INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace_id  INTEGER NOT NULL REFERENCES workspaces(id),
    legacy_source TEXT NOT NULL
                  CHECK (legacy_source IN ('main_db_workspaces','daemon_registry')),
    legacy_key    TEXT NOT NULL,
    raw_root      TEXT NOT NULL,
    reason        TEXT NOT NULL CHECK (reason IN (
                      'path_alias','nested_scope','worktree_of','test_residue',
                      'dangling_reference','relative_path','path_missing')),
    migrated_at   REAL NOT NULL,
    UNIQUE (legacy_source, legacy_key)
);

CREATE TABLE IF NOT EXISTS projects (
    project_id INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL UNIQUE,
    created_at REAL NOT NULL
);

CREATE TABLE IF NOT EXISTS project_members (
    project_id   INTEGER NOT NULL REFERENCES projects(project_id),
    repo_id      INTEGER NOT NULL REFERENCES repos(repo_id),
    ref_selector TEXT NOT NULL,
    PRIMARY KEY (project_id, repo_id)
);

CREATE TABLE IF NOT EXISTS authority_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS schema_version (
    version    TEXT NOT NULL,
    note       TEXT,
    applied_at REAL NOT NULL
);
";

/// 索引 DDL（与表 DDL 分开，迁移路径可单独调用）。
const GOVERNANCE_INDEX_DDL: &str = "
CREATE UNIQUE INDEX IF NOT EXISTS idx_workspaces_active_root_scope
    ON workspaces (canonical_root, scope_prefix) WHERE status = 'active';
CREATE UNIQUE INDEX IF NOT EXISTS idx_workspaces_instance_id
    ON workspaces (workspace_instance_id) WHERE workspace_instance_id IS NOT NULL;
";

// ============================================
// 建表 / 追加列
// ============================================

/// 全新建库：一次性建齐全部表、索引与 `schema_version` 版本行。可重复执行（幂等）。
pub fn create_governance_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(GOVERNANCE_SCHEMA_DDL)?;
    conn.execute_batch(GOVERNANCE_INDEX_DDL)?;
    record_schema_version(conn, GOVERNANCE_SCHEMA_VERSION, Some(UNIQUENESS_NARROWING_NOTE))
}

/// 迁移路径：为已复制的旧 `workspaces` 表逐条追加 §5.1 新列（幂等：跳过已存在列）。
pub fn append_workspaces_columns(conn: &Connection) -> Result<usize, rusqlite::Error> {
    let existing: Vec<String> = {
        let mut stmt = conn.prepare("PRAGMA table_info(workspaces)")?;
        let mut rows = stmt.query([])?;
        let mut cols = Vec::new();
        while let Some(row) = rows.next()? {
            let name: String = row.get(1)?;
            cols.push(name);
        }
        cols
    };
    let mut applied = 0;
    for (name, ddl) in WORKSPACES_ADDED_COLUMNS {
        if existing.iter().any(|c| c.eq_ignore_ascii_case(name)) {
            continue;
        }
        conn.execute_batch(&format!("ALTER TABLE workspaces ADD COLUMN {name} {ddl};"))?;
        applied += 1;
    }
    Ok(applied)
}

/// 迁移路径：为 `workspaces` 建 active 行部分唯一索引与 instance id 唯一索引（幂等）。
pub fn create_workspaces_active_unique_index(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(GOVERNANCE_INDEX_DDL)
}

/// 把一条 schema 版本与说明写入 `schema_version`（Requirement 16.8 的记录动作）。
pub fn record_schema_version(
    conn: &Connection,
    version: &str,
    note: Option<&str>,
) -> Result<(), rusqlite::Error> {
    let applied_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    conn.execute(
        "INSERT INTO schema_version (version, note, applied_at) VALUES (?1, ?2, ?3)",
        rusqlite::params![version, note, applied_at],
    )?;
    Ok(())
}

/// 迁移路径专用：在已复制的 `workspaces` 上记录唯一性收窄变更（Requirement 16.8）。
pub fn record_uniqueness_narrowing(conn: &Connection) -> Result<(), rusqlite::Error> {
    record_schema_version(conn, GOVERNANCE_SCHEMA_VERSION, Some(UNIQUENESS_NARROWING_NOTE))
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn test_create_governance_schema_creates_all_tables() {
        let conn = Connection::open_in_memory().unwrap();
        create_governance_schema(&conn).unwrap();
        for table in GOVERNANCE_ADDED_TABLES {
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    params![table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "表 {table} 应存在");
        }
        // workspaces 与 schema_version 也在
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='workspaces'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        // schema_version 已写入唯一性收窄说明（Requirement 16.8）
        let (version, note): (String, String) = conn
            .query_row(
                "SELECT version, note FROM schema_version ORDER BY applied_at DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(version, GOVERNANCE_SCHEMA_VERSION);
        assert!(note.contains("唯一性收窄"));
    }

    #[test]
    fn test_create_governance_schema_idempotent() {
        let conn = Connection::open_in_memory().unwrap();
        create_governance_schema(&conn).unwrap();
        create_governance_schema(&conn).unwrap(); // 第二次执行不报错
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2); // 两条版本记录，均为追加而非覆盖
    }

    #[test]
    fn test_active_partial_unique_index() {
        let conn = Connection::open_in_memory().unwrap();
        create_governance_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at, canonical_root,
             display_root, scope_prefix, status)
             VALUES (1, 'w1', 'C:/a', 1.0, 'C:/a', 'C:/a', '', 'active')",
            [],
        )
        .unwrap();
        // 同 (canonical_root, scope_prefix) 的第二个 active 行被拒绝
        let err = conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at, canonical_root,
             display_root, scope_prefix, status)
             VALUES (2, 'w2', 'C:/a', 2.0, 'C:/a', 'C:/a', '', 'active')",
            [],
        )
        .unwrap_err();
        assert!(err.to_string().contains("UNIQUE"), "应触发唯一索引: {err}");
        // tombstone 行不受部分唯一索引约束（别名行规范化后相同也能共存）
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at, canonical_root,
             display_root, scope_prefix, status, alias_of)
             VALUES (3, 'w3', 'C:/a', 3.0, 'C:/a', 'C:/a', '', 'tombstone', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at, canonical_root,
             display_root, scope_prefix, status, alias_of)
             VALUES (4, 'w4', 'C:/a', 4.0, 'C:/a', 'C:/a', '', 'tombstone', 1)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn test_repos_unique_owner_identity() {
        let conn = Connection::open_in_memory().unwrap();
        create_governance_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO repos (kind, identity_key, owner_key, created_at)
             VALUES ('git', 'C:/repo/.git', 'SID-1', 1.0)",
            [],
        )
        .unwrap();
        // 同 (owner_key, identity_key) 二次插入被 UNIQUE(owner_key, identity_key) 拒绝
        let err = conn
            .execute(
                "INSERT INTO repos (kind, identity_key, owner_key, created_at)
                 VALUES ('git', 'C:/repo/.git', 'SID-1', 2.0)",
                [],
            )
            .unwrap_err();
        assert!(err.to_string().contains("UNIQUE"));
    }

    #[test]
    fn test_workspace_aliases_reason_check() {
        let conn = Connection::open_in_memory().unwrap();
        create_governance_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at, status)
             VALUES (1, 'w', 'C:/a', 1.0, 'active')",
            [],
        )
        .unwrap();
        for reason in [
            "path_alias",
            "nested_scope",
            "worktree_of",
            "test_residue",
            "dangling_reference",
            "relative_path",
            "path_missing",
        ] {
            conn.execute(
                "INSERT INTO workspace_aliases
                 (workspace_id, legacy_source, legacy_key, raw_root, reason, migrated_at)
                 VALUES (1, 'main_db_workspaces', ?1, 'C:/a', ?2, 1.0)",
                params![format!("k-{reason}"), reason],
            )
            .unwrap_or_else(|e| panic!("合法 reason {reason} 不应被拒绝: {e}"));
        }
        // 非法 reason 被 CHECK 拒绝
        let err = conn
            .execute(
                "INSERT INTO workspace_aliases
                 (workspace_id, legacy_source, legacy_key, raw_root, reason, migrated_at)
                 VALUES (1, 'main_db_workspaces', 'k-x', 'C:/a', 'bogus', 1.0)",
                [],
            )
            .unwrap_err();
        assert!(err.to_string().contains("CHECK"));
    }

    #[test]
    fn test_append_workspaces_columns_migration_path() {
        let conn = Connection::open_in_memory().unwrap();
        // 旧形态 workspaces（只有旧七列 + id）
        conn.execute_batch(
            "CREATE TABLE workspaces (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 root_path TEXT NOT NULL,
                 created_at REAL NOT NULL,
                 is_active INTEGER NOT NULL DEFAULT 1,
                 description TEXT,
                 active_task_id TEXT,
                 runtime_policy TEXT NOT NULL DEFAULT 'standard'
             );
             INSERT INTO workspaces (id, name, root_path, created_at)
             VALUES (1, 'w1', 'C:/a', 1.0);",
        )
        .unwrap();
        let applied = append_workspaces_columns(&conn).unwrap();
        assert_eq!(applied, WORKSPACES_ADDED_COLUMNS.len());
        // 幂等：第二次调用追加 0 列
        let applied2 = append_workspaces_columns(&conn).unwrap();
        assert_eq!(applied2, 0);
        // 旧列值不变（§8.2）
        let (name, root): (String, String) = conn
            .query_row("SELECT name, root_path FROM workspaces WHERE id = 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((name.as_str(), root.as_str()), ("w1", "C:/a"));
        // 追加列可写
        conn.execute(
            "UPDATE workspaces SET canonical_root = 'C:/a', kind = 'checkout',
             status = 'active' WHERE id = 1",
            [],
        )
        .unwrap();
        create_workspaces_active_unique_index(&conn).unwrap();
        let kind: String = conn
            .query_row("SELECT kind FROM workspaces WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kind, "checkout");
    }

    #[test]
    fn test_record_uniqueness_narrowing() {
        let conn = Connection::open_in_memory().unwrap();
        create_governance_schema(&conn).unwrap();
        let before: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_version", [], |r| r.get(0))
            .unwrap();
        record_uniqueness_narrowing(&conn).unwrap();
        let after: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(after, before + 1);
    }
}
