//! 只读数据库统计（tasks.md 1.4 / design §3.2）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §3.2
//! 「数据库只读统计」与 §3 组件 7（`Diagnostics.db_table_stats`）；
//! Requirements 13.4（只读、单语句、30 秒预算）、13.5（空间统计只在副本上跑）。
//!
//! 三条硬约束（违反其一即失去诊断资格）：
//!
//! 1. **只读**：`file:...?mode=ro` URI + `SQLITE_OPEN_READ_ONLY` +
//!    `PRAGMA query_only=1`；连接不会创建缺失的库文件，也不会写 WAL。
//! 2. **单条语句 + 30 秒预算**：统计按「每个表一条 `SELECT count(*)`」展开，
//!    不跑跨表聚合大查询，不开长事务——长读事务虽不阻塞 WAL 写者，却会阻止
//!    checkpoint 回收 WAL（design §3.2 原话）。每条语句执行前检查截止时间，
//!    超预算即 `BudgetExceeded`。
//! 3. **`dbstat` 只在副本上跑**：表/索引空间统计要求 SQLite 启用 `DBSTAT`，
//!    生产库上直接跑会拉长读时间；因此 [`dbstat_space_stats`] 必须传入在线备份
//!    副本路径，并可用 `production_path` 做「不得是生产库」的硬校验。
//!
//! 已知缺口（登记，未越界实施）：单条语句的**硬中断**需要 rusqlite `hooks`
//! feature 的 `progress_handler`，本 crate 的 `rusqlite` 未启用该 feature，
//! `Cargo.toml` 不在本 step 冻结白名单，因此当前只能靠「逐语句 + 语句前检查
//! 截止时间」控制预算，无法打断已在执行的单条语句。

use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

/// 单次统计查询的总预算（design §3.2：30 秒，超时即中止）
pub const STATS_QUERY_BUDGET: Duration = Duration::from_secs(30);

/// 只读连接的 busy 等待上限（与 `cli_admin_handlers::open_readonly` 的 3s 对齐）
pub const READONLY_BUSY_TIMEOUT: Duration = Duration::from_secs(3);

// ============================================
// 错误类型
// ============================================

/// 只读统计错误
#[derive(Debug, thiserror::Error)]
pub enum DbStatsError {
    /// 底层 SQLite 错误
    #[error("sqlite 错误: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// 统计预算耗尽（`op` 为超时的操作名）
    #[error("统计预算超时（操作 {op}，预算 {budget:?}）")]
    BudgetExceeded {
        /// 操作名（如 `table_row_counts`）
        op: String,
        /// 预算时长
        budget: Duration,
    },
    /// 当前 SQLite 构建未启用 `DBSTAT` 虚拟表
    #[error("dbstat 不可用: {0}")]
    DbstatUnavailable(String),
    /// 调用方把生产库当成副本传给了 `dbstat` 统计
    #[error("拒绝在生产库上运行 dbstat: {0}")]
    NotACopy(String),
}

impl DbStatsError {
    /// 预算超时错误
    fn budget(op: &str, budget: Duration) -> Self {
        Self::BudgetExceeded {
            op: op.to_string(),
            budget,
        }
    }
}

// ============================================
// 统计结果
// ============================================

/// 页级统计（`PRAGMA page_size` / `page_count` / `freelist_count`）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageStats {
    /// 页大小（字节）
    pub page_size: u64,
    /// 总页数
    pub page_count: u64,
    /// 空闲链表页数（可回收空间）
    pub freelist_count: u64,
}

/// 单表行数
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRowCount {
    /// 表名（不含引号）
    pub name: String,
    /// 行数
    pub row_count: u64,
}

/// 单表/索引占用（来自副本上的 `dbstat`）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableSpaceStat {
    /// 表名或索引名
    pub name: String,
    /// 占用字节数（`sum(pgsize)`）
    pub pg_size: u64,
}

// ============================================
// 只读连接
// ============================================

/// 打开只读连接（`mode=ro` + `SQLITE_OPEN_READ_ONLY` + `PRAGMA query_only=1`）
///
/// 库文件不存在时直接报错，不会新建空库——诊断工具绝不能因为路径写错
/// 在生产目录里制造一个空 `callwarden.db`。
pub fn open_readonly(path: &Path) -> Result<Connection, DbStatsError> {
    let uri = format!("file:{}?mode=ro", path.to_string_lossy());
    let conn = Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    conn.busy_timeout(READONLY_BUSY_TIMEOUT)?;
    // query_only=1：即使调用方后续代码有写语句也会被 SQLite 拒绝，
    // 与 READ_ONLY 标志形成双重保证（design §3.2 明确要求两者同用）。
    conn.execute_batch("PRAGMA query_only=1")?;
    Ok(conn)
}

/// 预算检查：超过截止时间返回 `BudgetExceeded`
fn check_budget(start: Instant, budget: Duration, op: &str) -> Result<(), DbStatsError> {
    if start.elapsed() > budget {
        return Err(DbStatsError::budget(op, budget));
    }
    Ok(())
}

/// 标识符加双引号（内部的 `"` 转义为 `""`），防止表名注入
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

// ============================================
// 页统计
// ============================================

/// 读取页级统计（三条独立 PRAGMA 语句）
pub fn page_stats(path: &Path) -> Result<PageStats, DbStatsError> {
    let conn = open_readonly(path)?;
    let page_size: i64 = conn.query_row("PRAGMA page_size", [], |row| row.get(0))?;
    let page_count: i64 = conn.query_row("PRAGMA page_count", [], |row| row.get(0))?;
    let freelist_count: i64 = conn.query_row("PRAGMA freelist_count", [], |row| row.get(0))?;
    Ok(PageStats {
        page_size: page_size.max(0) as u64,
        page_count: page_count.max(0) as u64,
        freelist_count: freelist_count.max(0) as u64,
    })
}

// ============================================
// 行数统计
// ============================================

/// 按默认 30 秒预算统计各表行数
pub fn table_row_counts(path: &Path) -> Result<Vec<TableRowCount>, DbStatsError> {
    table_row_counts_with_budget(path, STATS_QUERY_BUDGET)
}

/// 按指定预算统计各表行数（预算参数化便于单测验证超时路径）
///
/// 实现要点：先取表名清单（一条语句），再**逐表一条** `SELECT count(*)`，
/// 每条语句执行前检查预算；不拼接 UNION 大查询，避免长时间占住读事务。
pub fn table_row_counts_with_budget(
    path: &Path,
    budget: Duration,
) -> Result<Vec<TableRowCount>, DbStatsError> {
    const OP: &str = "table_row_counts";
    let start = Instant::now();
    let conn = open_readonly(path)?;

    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master \
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )?;
    let names: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let mut out = Vec::with_capacity(names.len());
    for name in names {
        check_budget(start, budget, OP)?;
        // 每个表一条独立语句：`SELECT count(*) FROM "表名"`
        let sql = format!("SELECT count(*) FROM {}", quote_ident(&name));
        let count: i64 = conn.query_row(&sql, [], |row| row.get(0))?;
        out.push(TableRowCount {
            name,
            row_count: count.max(0) as u64,
        });
    }
    check_budget(start, budget, OP)?;
    Ok(out)
}

// ============================================
// 空间统计（仅副本）
// ============================================

/// 在**在线备份副本**上统计各表/索引占用
///
/// Args:
///     copy_path: 在线备份副本路径（不是生产库）
///     production_path: 生产库路径；给出时做「不得与副本同一文件」的硬校验，
///         防止调用方误在生产库上跑 `dbstat`（Req 13.5）
///
/// 副本的生成属于 [`super::super::migration::baseline_backup`]（tasks.md 1.7）的职责；
/// 本函数只消费副本，不复制库。
pub fn dbstat_space_stats(
    copy_path: &Path,
    production_path: Option<&Path>,
) -> Result<Vec<TableSpaceStat>, DbStatsError> {
    if let Some(prod) = production_path {
        if is_same_file(copy_path, prod) {
            return Err(DbStatsError::NotACopy(copy_path.display().to_string()));
        }
    }

    let conn = open_readonly(copy_path)?;
    let mut stmt = match conn.prepare("SELECT name, sum(pgsize) FROM dbstat GROUP BY name") {
        Ok(stmt) => stmt,
        Err(err) => {
            // 本会话已实证：部分 SQLite 构建未启用 DBSTAT（`no such table: dbstat`），
            // 这种情况必须显式上报，不能静默返回空列表冒充「零占用」。
            return Err(DbStatsError::DbstatUnavailable(err.to_string()));
        }
    };
    let rows = stmt.query_map([], |row| {
        Ok(TableSpaceStat {
            name: row.get::<_, String>(0)?,
            pg_size: row.get::<_, i64>(1).unwrap_or(0).max(0) as u64,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// 两个路径是否指向同一个文件（用于副本/生产库隔离校验）
fn is_same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        // 任一路径不可规范化（不存在等）时按「不同文件」处理：
        // 后续 open_readonly 会因文件缺失直接失败，不会误伤生产库。
        _ => false,
    }
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    /// 建一个含两张表的临时库并返回其路径与 TempDir 句柄
    fn tmp_db() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("创建临时目录");
        let path = dir.path().join("stats.db");
        let conn = Connection::open(&path).expect("创建临时库");
        conn.execute_batch(
            "CREATE TABLE symbols (id INTEGER PRIMARY KEY, name TEXT);
             CREATE TABLE calls (id INTEGER PRIMARY KEY, caller INTEGER);
             INSERT INTO symbols (name) VALUES ('a'), ('b'), ('c');
             INSERT INTO calls (caller) VALUES (1);",
        )
        .expect("写入测试数据");
        (dir, path)
    }

    /// 行数统计：逐表一条语句，数值正确
    #[test]
    fn row_counts_per_table() {
        let (_dir, path) = tmp_db();
        let rows = table_row_counts(&path).expect("行数统计必须成功");
        assert_eq!(
            rows,
            vec![
                TableRowCount {
                    name: "calls".to_string(),
                    row_count: 1
                },
                TableRowCount {
                    name: "symbols".to_string(),
                    row_count: 3
                },
            ]
        );
    }

    /// 页统计：page_size 为正，页数为正
    #[test]
    fn page_stats_readable() {
        let (_dir, path) = tmp_db();
        let stats = page_stats(&path).expect("页统计必须成功");
        assert!(stats.page_size > 0);
        assert!(stats.page_count > 0);
        assert!(stats.freelist_count <= stats.page_count);
    }

    /// 只读性：query_only + READ_ONLY 双重保证下写语句失败
    #[test]
    fn readonly_connection_rejects_write() {
        let (_dir, path) = tmp_db();
        let conn = open_readonly(&path).expect("只读连接必须成功");
        let err = conn
            .execute("INSERT INTO symbols (name) VALUES ('x')", [])
            .expect_err("只读连接不得写入");
        let msg = err.to_string().to_lowercase();
        assert!(
            msg.contains("readonly") || msg.contains("query_only") || msg.contains("read-only"),
            "错误信息应表明只读拒绝: {msg}"
        );
    }

    /// 库文件缺失：不新建空库，直接报错
    #[test]
    fn missing_db_does_not_create_file() {
        let dir = tempfile::tempdir().expect("创建临时目录");
        let missing = dir.path().join("nope.db");
        assert!(open_readonly(&missing).is_err());
        assert!(!missing.exists(), "诊断工具不得创建空库文件");
    }

    /// 预算耗尽：零预算立即返回 BudgetExceeded
    #[test]
    fn zero_budget_reports_exceeded() {
        let (_dir, path) = tmp_db();
        let err = table_row_counts_with_budget(&path, Duration::ZERO).expect_err("零预算必须超时");
        match err {
            DbStatsError::BudgetExceeded { op, .. } => assert_eq!(op, "table_row_counts"),
            other => panic!("期望 BudgetExceeded，实际 {other:?}"),
        }
    }

    /// 副本隔离：生产库与副本同一文件时拒绝跑 dbstat
    #[test]
    fn dbstat_refuses_production_path() {
        let (_dir, path) = tmp_db();
        let err = dbstat_space_stats(&path, Some(&path)).expect_err("必须拒绝生产库");
        match err {
            DbStatsError::NotACopy(_) => {}
            other => panic!("期望 NotACopy，实际 {other:?}"),
        }
    }

    /// dbstat 在该 SQLite 构建上要么可用、要么显式报告不可用，不得静默返回空
    #[test]
    fn dbstat_either_available_or_explicitly_unavailable() {
        let (_dir, path) = tmp_db();
        match dbstat_space_stats(&path, None) {
            Ok(stats) => {
                assert!(
                    stats.iter().any(|s| s.name == "symbols"),
                    "可用时应至少包含 symbols 表: {stats:?}"
                );
            }
            Err(DbStatsError::DbstatUnavailable(msg)) => {
                assert!(!msg.is_empty(), "不可用必须给出原因");
            }
            Err(other) => panic!("非预期错误: {other:?}"),
        }
    }

    /// 标识符转义：双引号成对转义
    #[test]
    fn quote_ident_escapes_double_quotes() {
        assert_eq!(quote_ident("symbols"), "\"symbols\"");
        assert_eq!(quote_ident("we\"ird"), "\"we\"\"ird\"");
    }
}
