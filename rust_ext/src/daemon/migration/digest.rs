//! 治理表摘要 `governance_table_digest`（tasks.md 1.6 / design §8.2）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.2
//! 「治理数据零丢失校验」与 Property 14（CP-14）；Requirements 16.1。
//!
//! ```pascal
//! PROCEDURE governance_table_digest(conn: ReadOnlyConn, table: String) -> TableDigest
//!   POSTCONDITION: 结果与行的物理顺序、rowid、页布局无关；只由行内容决定
//!   cols ← declared_columns(conn, table) SORTED BY name
//!   rows ← SELECT cols FROM table
//!   encoded.append(canonical_encode(row, cols))  // 类型标签 + 长度前缀 + 字节；NULL 独立标签；REAL 用 IEEE754 位模式
//!   SORT encoded BYTEWISE
//!   RETURN TableDigest(table, row_count = length(encoded), sha256 = sha256(concat(encoded)))
//! ```
//!
//! 三个必须成立的等价关系（CP-14）：
//!
//! - 行的**插入顺序**不同 ⇒ 摘要相同（排序后拼接，与读取顺序无关）；
//! - **rowid 重编号**、`VACUUM`、页布局变化 ⇒ 摘要相同（不读取 rowid，也不读页）；
//! - **列声明顺序**不同 ⇒ 摘要相同（列按名字排序后编码）。
//!
//! 反向要求同样重要：值或类型变化必须改变摘要。因此编码带类型标签
//! （INTEGER / REAL / TEXT / BLOB / NULL 各自独立），TEXT 与 BLOB 即便字节相同也不
//! 相等，REAL 用 IEEE754 位模式（`+0.0` 与 `-0.0` 因此不同）。
//!
//! 只读性：本模块只执行 `SELECT` 与 `PRAGMA` 读查询，不写库；调用方负责用只读连接
//! （`mode=ro` + `PRAGMA query_only=1`，见 [`super::super::diagnostics::db_stats::open_readonly`]）。

use rusqlite::types::ValueRef;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

// ============================================
// 错误类型
// ============================================

/// 摘要计算错误
#[derive(Debug, thiserror::Error)]
pub enum DigestError {
    /// 底层 SQLite 错误
    #[error("sqlite 错误: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// 表不存在（不是普通表）
    ///
    /// 迁移校验里「表不见了」必须显式失败，绝不能返回一个空表摘要冒充「零丢失」。
    #[error("表不存在或不是普通表: {0}")]
    TableNotFound(String),
    /// 表没有可见列（无法定义摘要）
    #[error("表 {table} 没有可见列")]
    NoColumns {
        /// 表名
        table: String,
    },
}

// ============================================
// 结果
// ============================================

/// 单表摘要（design §8.2 的 `TableDigest`）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableDigest {
    /// 表名
    pub table: String,
    /// 行数
    pub row_count: u64,
    /// 行规范编码排序后拼接的 SHA-256（小写 hex）
    pub sha256: String,
}

// ============================================
// 编码标签
// ============================================

const TAG_NULL: u8 = 0x00;
const TAG_INTEGER: u8 = 0x01;
const TAG_REAL: u8 = 0x02;
const TAG_TEXT: u8 = 0x03;
const TAG_BLOB: u8 = 0x04;

// ============================================
// 摘要
// ============================================

/// 计算单表治理摘要
///
/// 与行物理顺序、rowid、`VACUUM`、页布局无关；只由「列名集合 + 每行每列的
/// 类型与值」决定。
pub fn governance_table_digest(
    conn: &Connection,
    table: &str,
) -> Result<TableDigest, DigestError> {
    let mut columns = declared_columns(conn, table)?;
    // 列按名字排序：列声明顺序不参与摘要
    columns.sort();

    let select = format!(
        "SELECT {} FROM {}",
        columns
            .iter()
            .map(|column| quote_ident(column))
            .collect::<Vec<_>>()
            .join(", "),
        quote_ident(table)
    );

    let column_count = columns.len();
    let mut encoded: Vec<Vec<u8>> = Vec::new();
    {
        let mut stmt = conn.prepare(&select)?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let mut buffer = Vec::new();
            for index in 0..column_count {
                encode_value(&row.get_ref(index)?, &mut buffer);
            }
            encoded.push(buffer);
        }
    }

    // 行字节序排序：与读取顺序（物理顺序/rowid 顺序）无关
    encoded.sort();

    let mut hasher = Sha256::new();
    for row in &encoded {
        hasher.update(row);
    }

    Ok(TableDigest {
        table: table.to_string(),
        row_count: encoded.len() as u64,
        sha256: hex::encode(hasher.finalize()),
    })
}

/// 取表的声明列（`PRAGMA table_info` 的 `name`，未排序）
fn declared_columns(conn: &Connection, table: &str) -> Result<Vec<String>, DigestError> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )?;
    if exists == 0 {
        return Err(DigestError::TableNotFound(table.to_string()));
    }
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let columns = stmt
        .query_map([table], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    if columns.is_empty() {
        return Err(DigestError::NoColumns {
            table: table.to_string(),
        });
    }
    Ok(columns)
}

/// 单值规范编码：类型标签 +（长度前缀 +）字节
///
/// - `NULL`：仅标签，无长度前缀；
/// - `INTEGER`：8 字节大端补码（等价于 `i64::to_be_bytes`）；
/// - `REAL`：IEEE754 位模式 8 字节大端（保留 `-0.0` 与 NaN 载荷的差异）；
/// - `TEXT` / `BLOB`：8 字节大端长度前缀 + 原始字节（TEXT 不重新编码、不做 NFC）。
fn encode_value(value: &ValueRef<'_>, out: &mut Vec<u8>) {
    match value {
        ValueRef::Null => out.push(TAG_NULL),
        ValueRef::Integer(number) => {
            out.push(TAG_INTEGER);
            out.extend_from_slice(&number.to_be_bytes());
        }
        ValueRef::Real(number) => {
            out.push(TAG_REAL);
            out.extend_from_slice(&number.to_bits().to_be_bytes());
        }
        ValueRef::Text(bytes) => {
            out.push(TAG_TEXT);
            push_length_prefixed(out, bytes);
        }
        ValueRef::Blob(bytes) => {
            out.push(TAG_BLOB);
            push_length_prefixed(out, bytes);
        }
    }
}

/// 追加 `u64` 大端长度前缀与字节
fn push_length_prefixed(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

/// 标识符加双引号（内部 `"` 转义为 `""`）
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(conn: &Connection, table: &str) -> TableDigest {
        governance_table_digest(conn, table).expect("摘要必须成功")
    }

    /// 空表的摘要等于空输入的 SHA-256
    #[test]
    fn empty_table_digest_is_sha256_of_empty_input() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch("CREATE TABLE t (a INTEGER, b TEXT)")
            .expect("建表");
        let result = digest(&conn, "t");
        assert_eq!(result.row_count, 0);
        assert_eq!(
            result.sha256,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(result.table, "t");
    }

    /// 插入顺序与 rowid 不同不影响摘要
    #[test]
    fn digest_ignores_insertion_order_and_rowid() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch(
            "CREATE TABLE t (a INTEGER, b TEXT);
             INSERT INTO t (a, b) VALUES (1, 'x'), (2, 'y');",
        )
        .expect("建表并写入");
        let first = digest(&conn, "t");

        conn.execute_batch(
            "DELETE FROM t;
             INSERT INTO t (a, b) VALUES (2, 'y'), (1, 'x');",
        )
        .expect("换序重写");
        let second = digest(&conn, "t");
        assert_eq!(first.sha256, second.sha256, "行的物理顺序不得影响摘要");
        assert_eq!(first.row_count, 2);
        assert_eq!(second.row_count, 2);

        // rowid 确实被重编号（DELETE 后重用），但摘要不变
        let max_rowid: i64 = conn
            .query_row("SELECT MAX(rowid) FROM t", [], |row| row.get(0))
            .expect("取 rowid");
        assert!(max_rowid > 0);
    }

    /// VACUUM 前后摘要不变（页布局无关）
    #[test]
    fn digest_survives_vacuum() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("vacuum.db");
        let conn = Connection::open(&path).expect("文件库");
        conn.execute_batch(
            "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT);
             INSERT INTO t (id, name) VALUES (1, 'a'), (2, 'b'), (3, 'c');
             DELETE FROM t WHERE id = 2;",
        )
        .expect("建表并制造空闲页");
        let before = digest(&conn, "t");
        conn.execute_batch("VACUUM").expect("VACUUM");
        let after = digest(&conn, "t");
        assert_eq!(before.sha256, after.sha256, "页布局变化不得影响摘要");
        assert_eq!(before.row_count, after.row_count);
    }

    /// 列声明顺序不同、内容相同 ⇒ 摘要相同（列按名字排序）
    #[test]
    fn digest_ignores_column_declaration_order() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch(
            "CREATE TABLE t1 (a INTEGER, b TEXT);
             CREATE TABLE t2 (b TEXT, a INTEGER);
             INSERT INTO t1 (a, b) VALUES (1, 'x'), (2, NULL);
             INSERT INTO t2 (a, b) VALUES (1, 'x'), (2, NULL);",
        )
        .expect("建表并写入");
        let d1 = digest(&conn, "t1");
        let d2 = digest(&conn, "t2");
        assert_eq!(d1.sha256, d2.sha256, "列声明顺序不得影响摘要");
    }

    /// 类型不同 ⇒ 摘要不同（INTEGER 1 / REAL 1.0 / TEXT '1' 互不相等）
    #[test]
    fn digest_distinguishes_value_types() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch(
            "CREATE TABLE ti (v);
             CREATE TABLE tr (v);
             CREATE TABLE tt (v);
             INSERT INTO ti (v) VALUES (1);
             INSERT INTO tr (v) VALUES (1.0);
             INSERT INTO tt (v) VALUES ('1');",
        )
        .expect("建表并写入");
        let integer = digest(&conn, "ti").sha256;
        let real = digest(&conn, "tr").sha256;
        let text = digest(&conn, "tt").sha256;
        assert_ne!(integer, real, "INTEGER 与 REAL 必须区分");
        assert_ne!(integer, text, "INTEGER 与 TEXT 必须区分");
        assert_ne!(real, text, "REAL 与 TEXT 必须区分");
    }

    /// NULL 与空文本、空 blob 互不相等
    #[test]
    fn digest_distinguishes_null_and_empty() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch(
            "CREATE TABLE tn (v);
             CREATE TABLE te (v);
             CREATE TABLE tb (v);
             INSERT INTO tn (v) VALUES (NULL);
             INSERT INTO te (v) VALUES ('');
             INSERT INTO tb (v) VALUES (x'');",
        )
        .expect("建表并写入");
        let null = digest(&conn, "tn").sha256;
        let empty_text = digest(&conn, "te").sha256;
        let empty_blob = digest(&conn, "tb").sha256;
        assert_ne!(null, empty_text, "NULL 与空 TEXT 必须区分");
        assert_ne!(empty_text, empty_blob, "TEXT 与 BLOB 必须区分");
        assert_ne!(null, empty_blob, "NULL 与空 BLOB 必须区分");
    }

    /// 值变化 ⇒ 摘要变化；行数变化 ⇒ row_count 变化
    #[test]
    fn digest_changes_when_content_changes() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch(
            "CREATE TABLE t (a INTEGER, b TEXT);
             INSERT INTO t (a, b) VALUES (1, 'x');",
        )
        .expect("建表并写入");
        let before = digest(&conn, "t");
        conn.execute_batch("UPDATE t SET b = 'y' WHERE a = 1;")
            .expect("改值");
        let after = digest(&conn, "t");
        assert_ne!(before.sha256, after.sha256, "值变化必须改变摘要");
        assert_eq!(before.row_count, after.row_count);

        conn.execute_batch("INSERT INTO t (a, b) VALUES (2, 'z');")
            .expect("加行");
        let added = digest(&conn, "t");
        assert_eq!(added.row_count, 2);
        assert_ne!(after.sha256, added.sha256);
    }

    /// 摘要为 64 位小写 hex
    #[test]
    fn digest_is_lowercase_hex() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch("CREATE TABLE t (a INTEGER); INSERT INTO t (a) VALUES (7);")
            .expect("建表并写入");
        let result = digest(&conn, "t");
        assert_eq!(result.sha256.len(), 64);
        assert!(
            result
                .sha256
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "摘要必须是 64 位小写 hex: {}",
            result.sha256
        );
    }

    /// 表不存在显式报错，不返回空摘要
    #[test]
    fn missing_table_is_an_error() {
        let conn = Connection::open_in_memory().expect("内存库");
        match governance_table_digest(&conn, "nope") {
            Err(DigestError::TableNotFound(name)) => assert_eq!(name, "nope"),
            other => panic!("期望 TableNotFound，实际 {other:?}"),
        }
    }

    /// 标识符转义与含引号的表名
    #[test]
    fn digest_handles_quoted_identifiers() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch("CREATE TABLE \"we\"\"ird\" (\"a b\" TEXT);")
            .expect("建表");
        conn.execute_batch("INSERT INTO \"we\"\"ird\" (\"a b\") VALUES ('v');")
            .expect("写入");
        let result = digest(&conn, "we\"ird");
        assert_eq!(result.row_count, 1);
        assert_eq!(result.table, "we\"ird");
    }
}
