//! 治理增量导出（tasks.md 10.1 / design §8.6、§8.6.1）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.6.1
//! 「治理增量捕获与导回」的 `export_governance_delta` 伪代码；Requirements
//! 18.3（daemon 停机 + `wal_checkpoint(TRUNCATE)` 前置）与 18.4（以 B2 为基线
//! 按主键比较，得出各表插入、更新、删除）。
//!
//! ```pascal
//! PROCEDURE export_governance_delta(base: ReadOnlyConn /* B2 */, cur: ReadOnlyConn /* governance.db */,
//!                                   tables: List OF String) -> Delta
//!   PRECONDITION: daemon 已停机；cur 已执行 wal_checkpoint(TRUNCATE)
//!   POSTCONDITION: 对每张表 t，apply(base_t, delta_t) 的行集合 = cur_t 的行集合
//!   SEQUENCE
//!     FOR each t IN tables DO                       // tables 不含 repos / workspace_aliases / projects / project_members / authority_meta
//!       key ← primary_key_columns(cur, t)          // 无声明主键的表用全部列作为多重集键
//!       delta[t].inserted ← rows IN cur NOT IN base BY key
//!       delta[t].deleted  ← keys IN base NOT IN cur
//!       delta[t].updated  ← rows WITH key IN both AND canonical_encode(row_cur) ≠ canonical_encode(row_base)
//!     END FOR
//!     RETURN delta
//!   END SEQUENCE
//! END PROCEDURE
//! ```
//!
//! ## 语义要点
//!
//! - **表清单**：G 层全部表（`table_classification` 的 8 组 `LAYER_G_*` 常量 +
//!   迁移身份特判 `authority_meta`）减去 [`DELTA_EXCLUDED_TABLES`]。排除表
//!   （repos / workspace_aliases / projects / project_members / authority_meta）
//!   在旧模型中没有对应表，不导回，随 `governance.db` 存档（design §8.6.1）。
//! - **键**：有声明主键的表按主键列（`pragma_table_info` 的 `pk` 序）比较；
//!   无声明主键的表用全部列作为多重集键——同一行的份数差即插入/删除，
//!   `updated` 恒为空（键 = 整行 ⇒ 键相同则内容必相同）。
//! - **更新判定**：键相同但整行规范编码不同（与 [`super::digest`] 同一套类型
//!   标签编码：INTEGER / REAL 位模式 / TEXT / BLOB / NULL 互不相等，`+0.0` 与
//!   `-0.0` 不同）。digest 相等 ⇔ 增量为空，这一等价关系由测试钉住。
//! - **checkpoint**：入口对当前 `governance.db` 执行 `PRAGMA
//!   wal_checkpoint(TRUNCATE)`（Req 18.3）；daemon 在跑（探测失败）或 checkpoint
//!   返回 busy 即 fail-closed。B2 只读打开，不做任何写操作。
//! - **行值表示**：[`DeltaValue`] 无损可序列化（REAL 存 IEEE754 位模式、BLOB 存
//!   hex），供 10.2 导回按原值应用与回滚证据落盘。
//! - **摘要**：每表附带当前 `governance.db` 的 [`TableDigest`]，供导回校验
//!   （Req 18.7：导回后旧库摘要须与当前治理库一致）与回滚证据（Req 18.11）。
//!
//! 只读性：除 checkpoint（Req 18.3 明确要求的前置）外，比较阶段只执行
//! `SELECT` 与 `PRAGMA` 读查询；B2 永不写入。

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use super::cli::E_DAEMON_RUNNING;
use super::digest::governance_table_digest;
use super::digest::TableDigest;
use super::split_governance::GOVERNANCE_IDENTITY_EXTRA_TABLES;

// ============================================
// 错误
// ============================================

/// base（B2）或 cur（governance.db）文件不存在。
pub const E_DELTA_DB_MISSING: &str = "E_DELTA_DB_MISSING";
/// `wal_checkpoint(TRUNCATE)` 失败或返回 busy。
pub const E_DELTA_CHECKPOINT_FAILED: &str = "E_DELTA_CHECKPOINT_FAILED";
/// G 层表在 base 或 cur 中不存在。
pub const E_DELTA_TABLE_MISSING: &str = "E_DELTA_TABLE_MISSING";
/// 同名表在 base 与 cur 的列集合不一致（schema 漂移，fail-closed）。
pub const E_DELTA_SCHEMA_MISMATCH: &str = "E_DELTA_SCHEMA_MISMATCH";
/// 有主键表出现重复键（SQLite 非 INTEGER 主键允许 NULL 重复，无法按键比较）。
pub const E_DELTA_DUPLICATE_KEY: &str = "E_DELTA_DUPLICATE_KEY";
/// 行集合守恒校验失败（内部不变量，fail-closed）。
pub const E_DELTA_INVARIANT: &str = "E_DELTA_INVARIANT";
/// TEXT 列含非法 UTF-8 字节（无法无损表示）。
pub const E_DELTA_TEXT_NOT_UTF8: &str = "E_DELTA_TEXT_NOT_UTF8";

/// 增量导出错误（fail-closed：调用方据此中止回滚流程）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct DeltaExportError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl DeltaExportError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

// ============================================
// 排除表
// ============================================

/// 不参与增量导出/导回的治理身份表（Req 18.4；design §8.6.1）。
///
/// 这些表在旧模型（单库 callwarden.db）中没有对应表，窗口内写入不导回，
/// 原样随 `governance.db` 存档并在回滚证据中列出行数（Req 18.9）。
pub const DELTA_EXCLUDED_TABLES: &[&str] = &[
    "repos",
    "workspace_aliases",
    "projects",
    "project_members",
    "authority_meta",
];

// ============================================
// 值与行
// ============================================

/// 无损行值（JSON 可序列化，供导回应用与证据落盘）。
///
/// REAL 存 IEEE754 位模式（保留 `-0.0` 与 NaN 载荷差异，与摘要编码一致）；
/// BLOB 存小写 hex。类型互不相等，与 [`super::digest`] 的规范编码语义一致。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DeltaValue {
    /// NULL
    Null,
    /// INTEGER
    Int(i64),
    /// REAL 的 IEEE754 位模式（大端编码进摘要）
    RealBits(u64),
    /// TEXT（UTF-8）
    Text(String),
    /// BLOB 的小写 hex
    Blob(String),
}

/// 一次更新：键值 + 当前治理库的整行新值。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeltaUpdate {
    /// 键值（与 [`TableDelta::key_columns`] 对齐）
    pub key: Vec<DeltaValue>,
    /// 当前治理库整行（与 [`TableDelta::columns`] 对齐）
    pub row: Vec<DeltaValue>,
}

/// 单表增量。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableDelta {
    /// 表名
    pub table: String,
    /// 排序后的声明列（base 与 cur 已核验一致）
    pub columns: Vec<String>,
    /// 键列：主键列（声明序）或全部列（无主键多重集模式）
    pub key_columns: Vec<String>,
    /// 插入行（与 [`TableDelta::columns`] 对齐）
    pub inserted: Vec<Vec<DeltaValue>>,
    /// 更新（键在两侧都存在但整行编码不同）
    pub updated: Vec<DeltaUpdate>,
    /// 删除行的键值（与 [`TableDelta::key_columns`] 对齐；多重集模式下为整行）
    pub deleted: Vec<Vec<DeltaValue>>,
    /// 当前 `governance.db` 该表摘要（导回校验 Req 18.7 / 回滚证据 Req 18.11）
    pub cur_digest: TableDigest,
}

/// 增量导出报告。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeltaExportReport {
    /// 各表增量（按给定表清单顺序）
    pub tables: Vec<TableDelta>,
}

impl DeltaExportReport {
    /// 按表名取单表增量
    pub fn table(&self, name: &str) -> Option<&TableDelta> {
        self.tables.iter().find(|t| t.table == name)
    }
}

// ============================================
// 表清单
// ============================================

/// 增量导出的默认表清单（design §8.6.1：G 层全部表减排除集）。
pub fn delta_table_names() -> Vec<String> {
    let groups: [&[&str]; 8] = [
        super::table_classification::LAYER_G_IDENTITY,
        super::table_classification::LAYER_G_TASKS,
        super::table_classification::LAYER_G_ROLE_CONTRACT,
        super::table_classification::LAYER_G_VERDICT_GATE,
        super::table_classification::LAYER_G_P3_IDENTITY,
        super::table_classification::LAYER_G_LEASE_LEDGER,
        super::table_classification::LAYER_G_AUDIT_AUTH,
        super::table_classification::LAYER_G_RULES_CONFIG,
    ];
    let mut names: Vec<String> = groups
        .into_iter()
        .flatten()
        .map(|s| s.to_string())
        .collect();
    names.extend(
        GOVERNANCE_IDENTITY_EXTRA_TABLES
            .iter()
            .map(|s| s.to_string()),
    );
    names.retain(|name| !DELTA_EXCLUDED_TABLES.contains(&name.as_str()));
    names.sort();
    names.dedup();
    names
}

// ============================================
// 编排入口
// ============================================

/// 导出治理增量（默认表清单；Req 18.3、18.4）。
///
/// # 前提
/// - daemon 已停机（`daemon_probe` 失败即 `E_DAEMON_RUNNING`）；
/// - `base_path` 为 B2（迁移校验完成后的在线备份），`cur_path` 为当前
///   `governance.db`；两者都必须存在。
pub fn export_governance_delta(
    base_path: &Path,
    cur_path: &Path,
    daemon_probe: &dyn Fn() -> Result<(), String>,
) -> Result<DeltaExportReport, DeltaExportError> {
    export_governance_delta_with_tables(base_path, cur_path, daemon_probe, &delta_table_names())
}

/// 导出治理增量（显式表清单，测试与局部回滚用）。
pub fn export_governance_delta_with_tables(
    base_path: &Path,
    cur_path: &Path,
    daemon_probe: &dyn Fn() -> Result<(), String>,
    tables: &[String],
) -> Result<DeltaExportReport, DeltaExportError> {
    // 1. daemon 停机门禁（Req 18.3）
    daemon_probe().map_err(|m| DeltaExportError::new(E_DAEMON_RUNNING, m))?;

    // 2. 两侧库文件必须存在
    for (label, path) in [("B2", base_path), ("治理库", cur_path)] {
        if !path.exists() {
            return Err(DeltaExportError::new(
                E_DELTA_DB_MISSING,
                format!("{label}不存在: {}", path.display()),
            ));
        }
    }

    // 3. 当前治理库 checkpoint（Req 18.3：wal_checkpoint(TRUNCATE)）
    checkpoint_truncate(cur_path)?;

    // 4. 只读打开两侧
    let ro = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let base = Connection::open_with_flags(base_path, ro).map_err(|err| {
        DeltaExportError::new(E_DELTA_DB_MISSING, format!("只读打开 B2 失败: {err}"))
    })?;
    let cur = Connection::open_with_flags(cur_path, ro).map_err(|err| {
        DeltaExportError::new(E_DELTA_DB_MISSING, format!("只读打开治理库失败: {err}"))
    })?;

    // 5. 逐表比较
    let mut deltas = Vec::with_capacity(tables.len());
    for table in tables {
        deltas.push(compare_table(&base, &cur, table)?);
    }

    Ok(DeltaExportReport { tables: deltas })
}

/// 对当前治理库执行 `wal_checkpoint(TRUNCATE)`（Req 18.3）。
fn checkpoint_truncate(cur_path: &Path) -> Result<(), DeltaExportError> {
    let conn = Connection::open(cur_path).map_err(|err| {
        DeltaExportError::new(E_DELTA_CHECKPOINT_FAILED, format!("打开治理库失败: {err}"))
    })?;
    let (busy, _log, _checkpointed): (i64, i64, i64) = conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(|err| {
            DeltaExportError::new(
                E_DELTA_CHECKPOINT_FAILED,
                format!("wal_checkpoint(TRUNCATE) 失败: {err}"),
            )
        })?;
    if busy != 0 {
        return Err(DeltaExportError::new(
            E_DELTA_CHECKPOINT_FAILED,
            "wal_checkpoint(TRUNCATE) 返回 busy，存在未释放的连接；回滚前必须确认 daemon 已停机",
        ));
    }
    Ok(())
}

// ============================================
// 单表比较
// ============================================

/// 聚合行：键编码 → 整行值、整行编码与份数（多重集模式计数，主键模式恒为 1）。
struct AggRow {
    values: Vec<DeltaValue>,
    full_enc: Vec<u8>,
    count: u64,
}

/// 比较单表，产出 [`TableDelta`]。
fn compare_table(
    base: &Connection,
    cur: &Connection,
    table: &str,
) -> Result<TableDelta, DeltaExportError> {
    // 5.1 列集合核验（两侧一致，fail-closed）
    let base_columns = declared_columns_sorted(base, table)?;
    let cur_columns = declared_columns_sorted(cur, table)?;
    if base_columns != cur_columns {
        return Err(DeltaExportError::new(
            E_DELTA_SCHEMA_MISMATCH,
            format!(
                "表 {table} 在 B2 与治理库的列集合不一致: [{base_columns:?}] vs [{cur_columns:?}]"
            ),
        ));
    }

    // 5.2 键列：主键列（pk 序）；无声明主键 → 全部列多重集键
    let key_columns = primary_key_columns(cur, table);
    let multiset = key_columns.is_empty();
    let key_columns = if multiset {
        cur_columns.clone()
    } else {
        key_columns
    };
    let key_indices: Vec<usize> = key_columns
        .iter()
        .map(|c| cur_columns.iter().position(|x| x == c))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            DeltaExportError::new(
                E_DELTA_SCHEMA_MISMATCH,
                format!("表 {table} 的键列不在列集合中: {key_columns:?}"),
            )
        })?;

    // 5.3 两侧加载（键编码 → 聚合行）
    let base_state = load_table_state(base, table, &cur_columns, &key_indices, multiset)?;
    let cur_state = load_table_state(cur, table, &cur_columns, &key_indices, multiset)?;

    // 5.4 比较（design §8.6.1 伪代码的三个集合）
    let mut inserted: Vec<(Vec<u8>, Vec<DeltaValue>)> = Vec::new();
    let mut updated: Vec<(Vec<u8>, DeltaUpdate)> = Vec::new();
    let mut deleted: Vec<(Vec<u8>, Vec<DeltaValue>)> = Vec::new();

    for (key_enc, cur_row) in &cur_state {
        let base_row = base_state.get(key_enc);
        match base_row {
            None => {
                for _ in 0..cur_row.count {
                    inserted.push((key_enc.clone(), cur_row.values.clone()));
                }
            }
            Some(b) => {
                // 多重集模式：键在两侧都存在但 cur 份数超出 base 的部分即插入
                // （主键模式 count 恒为 1，不会触发）；键=整行 ⇒ full_enc 必同
                if cur_row.count > b.count {
                    for _ in 0..(cur_row.count - b.count) {
                        inserted.push((key_enc.clone(), cur_row.values.clone()));
                    }
                }
                if b.full_enc != cur_row.full_enc {
                    // 多重集模式下键即整行，键相同 ⇒ 编码必同，不会进入本分支
                    let key: Vec<DeltaValue> = key_indices
                        .iter()
                        .map(|&i| cur_row.values[i].clone())
                        .collect();
                    for _ in 0..cur_row.count.min(b.count) {
                        updated.push((
                            key_enc.clone(),
                            DeltaUpdate {
                                key: key.clone(),
                                row: cur_row.values.clone(),
                            },
                        ));
                    }
                }
            }
        }
    }
    for (key_enc, base_row) in &base_state {
        let in_cur = cur_state.get(key_enc);
        let cur_count = in_cur.map(|r| r.count).unwrap_or(0);
        if base_row.count > cur_count {
            // 主键模式：count 恒为 1，缺键即删除；多重集模式：份数差即删除
            let key: Vec<DeltaValue> = key_indices
                .iter()
                .map(|&i| base_row.values[i].clone())
                .collect();
            for _ in 0..(base_row.count - cur_count) {
                deleted.push((key_enc.clone(), key.clone()));
            }
        }
    }

    // 5.5 行集合守恒（POSTCONDITION 的必要条件）：base 行数 − 删除数
    //     == cur 行数 − 插入数（更新 1:1 替换，不影响计数）
    let base_total: u64 = base_state.values().map(|r| r.count).sum();
    let cur_total: u64 = cur_state.values().map(|r| r.count).sum();
    if base_total - deleted.len() as u64 != cur_total - inserted.len() as u64 {
        return Err(DeltaExportError::new(
            E_DELTA_INVARIANT,
            format!(
                "表 {table} 增量违反行集合守恒: base {base_total} − 删 {} != cur {cur_total} − 插 {}",
                deleted.len(),
                inserted.len()
            ),
        ));
    }

    // 5.6 确定性输出：按编码排序
    inserted.sort_by(|a, b| a.0.cmp(&b.0));
    updated.sort_by(|a, b| a.0.cmp(&b.0));
    deleted.sort_by(|a, b| a.0.cmp(&b.0));

    // 5.7 当前治理库摘要（Req 18.7 导回校验 / Req 18.11 证据）
    let cur_digest = governance_table_digest(cur, table).map_err(|err| {
        DeltaExportError::new(
            E_DELTA_TABLE_MISSING,
            format!("表 {table} 摘要计算失败: {err}"),
        )
    })?;

    Ok(TableDelta {
        table: table.to_string(),
        columns: cur_columns,
        key_columns,
        inserted: inserted.into_iter().map(|(_, v)| v).collect(),
        updated: updated.into_iter().map(|(_, u)| u).collect(),
        deleted: deleted.into_iter().map(|(_, v)| v).collect(),
        cur_digest,
    })
}

/// 取表的声明列（排序），表缺失即 fail-closed。
fn declared_columns_sorted(
    conn: &Connection,
    table: &str,
) -> Result<Vec<String>, DeltaExportError> {
    let exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .map_err(|err| {
            DeltaExportError::new(
                E_DELTA_TABLE_MISSING,
                format!("查询表 {table} 是否存在失败: {err}"),
            )
        })?;
    if exists == 0 {
        return Err(DeltaExportError::new(
            E_DELTA_TABLE_MISSING,
            format!("表 {table} 不存在"),
        ));
    }
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1)")
        .map_err(|err| DeltaExportError::new(E_DELTA_TABLE_MISSING, format!("{err}")))?;
    let columns: Vec<String> = stmt
        .query_map([table], |row| row.get::<_, String>(0))
        .map_err(|err| DeltaExportError::new(E_DELTA_TABLE_MISSING, format!("{err}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| DeltaExportError::new(E_DELTA_TABLE_MISSING, format!("{err}")))?;
    if columns.is_empty() {
        return Err(DeltaExportError::new(
            E_DELTA_SCHEMA_MISMATCH,
            format!("表 {table} 没有可见列"),
        ));
    }
    let mut columns = columns;
    columns.sort();
    Ok(columns)
}

/// 取表的主键列（`pragma_table_info` 的 `pk` 序；无声明主键返回空）。
fn primary_key_columns(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt =
        match conn.prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk") {
            Ok(stmt) => stmt,
            Err(_) => return Vec::new(),
        };
    stmt.query_map([table], |row| row.get::<_, String>(0))
        .ok()
        .map(|rows| rows.filter_map(|r| r.ok()).collect::<Vec<String>>())
        .unwrap_or_default()
}

/// 加载整表：每行算键编码与整行编码，按键聚合并计数。
fn load_table_state(
    conn: &Connection,
    table: &str,
    columns: &[String],
    key_indices: &[usize],
    multiset: bool,
) -> Result<HashMap<Vec<u8>, AggRow>, DeltaExportError> {
    let select = format!(
        "SELECT {} FROM {}",
        columns
            .iter()
            .map(|c| quote_ident(c))
            .collect::<Vec<_>>()
            .join(", "),
        quote_ident(table)
    );
    let mut stmt = conn.prepare(&select).map_err(|err| {
        DeltaExportError::new(E_DELTA_TABLE_MISSING, format!("表 {table}: {err}"))
    })?;
    let mut rows = stmt.query([]).map_err(|err| {
        DeltaExportError::new(E_DELTA_TABLE_MISSING, format!("表 {table}: {err}"))
    })?;

    let mut state: HashMap<Vec<u8>, AggRow> = HashMap::new();
    while let Some(row) = rows
        .next()
        .map_err(|err| DeltaExportError::new(E_DELTA_TABLE_MISSING, format!("表 {table}: {err}")))?
    {
        let mut values = Vec::with_capacity(columns.len());
        for index in 0..columns.len() {
            values.push(read_value(
                &row.get_ref(index).map_err(|err| {
                    DeltaExportError::new(E_DELTA_TABLE_MISSING, format!("表 {table}: {err}"))
                })?,
                table,
            )?);
        }
        let mut full_enc = Vec::new();
        for value in &values {
            encode_value(value, &mut full_enc);
        }
        let mut key_enc = Vec::new();
        for &i in key_indices {
            encode_value(&values[i], &mut key_enc);
        }
        match state.get_mut(&key_enc) {
            Some(existing) => {
                if existing.full_enc != full_enc {
                    // 同键不同内容：主键唯一性被破坏（如 NULL 主键重复），fail-closed
                    return Err(DeltaExportError::new(
                        E_DELTA_DUPLICATE_KEY,
                        format!("表 {table} 存在重复键且内容不同，无法按键比较"),
                    ));
                }
                if !multiset {
                    return Err(DeltaExportError::new(
                        E_DELTA_DUPLICATE_KEY,
                        format!("表 {table} 存在重复主键，无法按键比较"),
                    ));
                }
                existing.count += 1;
            }
            None => {
                state.insert(
                    key_enc,
                    AggRow {
                        values,
                        full_enc,
                        count: 1,
                    },
                );
            }
        }
    }
    Ok(state)
}

/// 读取单值为 [`DeltaValue`]（TEXT 必须 UTF-8，fail-closed）。
fn read_value(
    value: &rusqlite::types::ValueRef<'_>,
    table: &str,
) -> Result<DeltaValue, DeltaExportError> {
    use rusqlite::types::ValueRef;
    match value {
        ValueRef::Null => Ok(DeltaValue::Null),
        ValueRef::Integer(number) => Ok(DeltaValue::Int(*number)),
        ValueRef::Real(number) => Ok(DeltaValue::RealBits(number.to_bits())),
        ValueRef::Text(bytes) => String::from_utf8(bytes.to_vec())
            .map(DeltaValue::Text)
            .map_err(|_| {
                DeltaExportError::new(
                    E_DELTA_TEXT_NOT_UTF8,
                    format!("表 {table} 的 TEXT 值不是合法 UTF-8，无法无损导出"),
                )
            }),
        ValueRef::Blob(bytes) => Ok(DeltaValue::Blob(hex::encode(bytes))),
    }
}

// ============================================
// 规范编码（与 super::digest 同一套语义）
// ============================================

const TAG_NULL: u8 = 0x00;
const TAG_INTEGER: u8 = 0x01;
const TAG_REAL: u8 = 0x02;
const TAG_TEXT: u8 = 0x03;
const TAG_BLOB: u8 = 0x04;

/// 单值规范编码：类型标签 +（长度前缀 +）字节。
///
/// 与 `super::digest::encode_value` 语义一致（同标签、同字节序、同长度前缀），
/// 保证「digest 相等 ⇔ 增量为空」这一等价关系成立（由测试钉住）。
fn encode_value(value: &DeltaValue, out: &mut Vec<u8>) {
    match value {
        DeltaValue::Null => out.push(TAG_NULL),
        DeltaValue::Int(number) => {
            out.push(TAG_INTEGER);
            out.extend_from_slice(&number.to_be_bytes());
        }
        DeltaValue::RealBits(bits) => {
            out.push(TAG_REAL);
            out.extend_from_slice(&bits.to_be_bytes());
        }
        DeltaValue::Text(text) => {
            out.push(TAG_TEXT);
            push_length_prefixed(out, text.as_bytes());
        }
        DeltaValue::Blob(hex_str) => {
            out.push(TAG_BLOB);
            let bytes = hex::decode(hex_str).unwrap_or_default();
            push_length_prefixed(out, &bytes);
        }
    }
}

/// 追加 `u64` 大端长度前缀与字节。
fn push_length_prefixed(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

/// 标识符加双引号（内部 `"` 转义为 `""`）。
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::migration::digest::governance_table_digest;

    const OK_PROBE: fn() -> Result<(), String> = || Ok(());

    /// 建临时库文件
    fn temp_db(dir: &tempfile::TempDir, name: &str) -> std::path::PathBuf {
        dir.path().join(name)
    }

    /// 在库上建表并写入（已存在则跳过建表）
    fn setup(conn: &Connection, ddl: &str, inserts: &[&str]) {
        conn.execute_batch(ddl).expect("建表");
        for sql in inserts {
            conn.execute_batch(sql).expect("写入");
        }
    }

    /// 值构造快捷方式
    fn i(v: i64) -> DeltaValue {
        DeltaValue::Int(v)
    }
    fn t(v: &str) -> DeltaValue {
        DeltaValue::Text(v.to_string())
    }

    /// 排除表不在默认清单，workspaces 在清单内
    #[test]
    fn delta_table_names_excludes_identity_tables() {
        let names = delta_table_names();
        for excluded in DELTA_EXCLUDED_TABLES {
            assert!(
                !names.iter().any(|n| n == excluded),
                "排除表 {excluded} 不得出现在增量清单"
            );
        }
        assert!(names.contains(&"workspaces".to_string()));
        assert!(names.contains(&"tasks".to_string()));
        // 清单确定性：排序去重
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(names, sorted);
    }

    /// 主键表：插入、更新、删除三类各自正确
    #[test]
    fn pk_table_detects_insert_update_delete() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");

        let ddl = "CREATE TABLE tasks (id INTEGER PRIMARY KEY, name TEXT);";
        {
            let base = Connection::open(&base_path).expect("base");
            setup(
                &base,
                ddl,
                &["INSERT INTO tasks VALUES (1, 'a'), (2, 'b');"],
            );
            let cur = Connection::open(&cur_path).expect("cur");
            setup(
                &cur,
                ddl,
                &["INSERT INTO tasks VALUES (1, 'a'), (2, 'b2'), (3, 'c');"],
            );
        }

        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".into()],
        )
        .expect("导出");
        let delta = report.table("tasks").expect("tasks 增量");
        assert_eq!(delta.columns, vec!["id", "name"]);
        assert_eq!(delta.key_columns, vec!["id"]);
        assert_eq!(delta.inserted, vec![vec![i(3), t("c")]]);
        assert_eq!(
            delta.updated,
            vec![DeltaUpdate {
                key: vec![i(2)],
                row: vec![i(2), t("b2")],
            }]
        );
        assert_eq!(delta.deleted, Vec::<Vec<DeltaValue>>::new());
        assert_eq!(delta.cur_digest.row_count, 3);
    }

    /// 无主键表：多重集键，份数差即插入/删除，updated 恒为空
    #[test]
    fn no_pk_table_uses_multiset_key() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");

        let ddl = "CREATE TABLE task_events (kind TEXT, payload TEXT);";
        {
            let base = Connection::open(&base_path).expect("base");
            setup(
                &base,
                ddl,
                &["INSERT INTO task_events VALUES ('x', '1'), ('x', '1'), ('y', '2');"],
            );
            let cur = Connection::open(&cur_path).expect("cur");
            setup(
                &cur,
                ddl,
                &["INSERT INTO task_events VALUES ('x', '1'), ('y', '2'), ('z', '3');"],
            );
        }

        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["task_events".into()],
        )
        .expect("导出");
        let delta = report.table("task_events").expect("增量");
        assert!(delta.updated.is_empty(), "多重集模式 updated 必须为空");
        // ('x','1') 2 份 → 1 份：删 1 份
        assert_eq!(delta.deleted, vec![vec![t("x"), t("1")]]);
        // ('z','3') 新增
        assert_eq!(delta.inserted, vec![vec![t("z"), t("3")],]);
        // key_columns = 全部列（排序后）
        assert_eq!(delta.key_columns, vec!["kind", "payload"]);
    }

    /// 类型变化必须判为更新（INTEGER 1 与 TEXT '1' 互不相等）
    #[test]
    fn type_change_is_detected_as_update() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");

        let ddl = "CREATE TABLE task_steps (id INTEGER PRIMARY KEY, v);";
        {
            let base = Connection::open(&base_path).expect("base");
            setup(&base, ddl, &["INSERT INTO task_steps VALUES (1, 1);"]);
            let cur = Connection::open(&cur_path).expect("cur");
            setup(&cur, ddl, &["INSERT INTO task_steps VALUES (1, '1');"]);
        }

        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["task_steps".into()],
        )
        .expect("导出");
        let delta = report.table("task_steps").expect("增量");
        assert_eq!(delta.updated.len(), 1, "INTEGER 1 → TEXT '1' 必须判为更新");
        assert!(delta.inserted.is_empty() && delta.deleted.is_empty());
    }

    /// REAL 变化判为更新；`-0.0` 与 `0.0` 的区分在编码层成立
    /// （SQLite 存储会把 `-0.0` 归一化为 `0.0`，故 DB 层无法构造该差异）
    #[test]
    fn real_change_is_update_and_encoding_distinguishes_zero_sign() {
        // 编码层：+0.0 与 -0.0 位模式不同（与 digest 编码一致）
        let mut plus = Vec::new();
        encode_value(&DeltaValue::RealBits(0.0f64.to_bits()), &mut plus);
        let mut minus = Vec::new();
        encode_value(&DeltaValue::RealBits((-0.0f64).to_bits()), &mut minus);
        assert_ne!(plus, minus, "编码必须区分 +0.0 与 -0.0");

        // DB 层：REAL 值变化判为更新
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");

        let ddl = "CREATE TABLE task_steps (id INTEGER PRIMARY KEY, v REAL);";
        {
            let base = Connection::open(&base_path).expect("base");
            setup(&base, ddl, &["INSERT INTO task_steps VALUES (1, 1.5);"]);
            let cur = Connection::open(&cur_path).expect("cur");
            setup(&cur, ddl, &["INSERT INTO task_steps VALUES (1, 2.5);"]);
        }

        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["task_steps".into()],
        )
        .expect("导出");
        assert_eq!(
            report.table("task_steps").expect("增量").updated.len(),
            1,
            "REAL 值变化必须判为更新"
        );
    }

    /// BLOB 与 NULL 值无损进出（hex 表示可还原）
    #[test]
    fn blob_and_null_roundtrip() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");

        let ddl = "CREATE TABLE task_steps (id INTEGER PRIMARY KEY, v BLOB);";
        {
            let base = Connection::open(&base_path).expect("base");
            setup(&base, ddl, &["INSERT INTO task_steps VALUES (1, NULL);"]);
            let cur = Connection::open(&cur_path).expect("cur");
            setup(
                &cur,
                ddl,
                &["INSERT INTO task_steps VALUES (1, x'deadaa');"],
            );
        }

        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["task_steps".into()],
        )
        .expect("导出");
        let delta = report.table("task_steps").expect("增量");
        assert_eq!(
            delta.updated,
            vec![DeltaUpdate {
                key: vec![i(1)],
                row: vec![i(1), DeltaValue::Blob("deadaa".into())],
            }]
        );
        // NULL → BLOB 的摘要差异可由 digest 模块独立证实
        let base_digest =
            governance_table_digest(&Connection::open(&base_path).expect("base"), "task_steps")
                .expect("摘要");
        assert_ne!(base_digest.sha256, delta.cur_digest.sha256);
    }

    /// 完全相同的表：增量为空，且两侧摘要相等（digest ⇔ 无增量的等价关系）
    #[test]
    fn identical_tables_yield_empty_delta_and_equal_digest() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");

        let ddl = "CREATE TABLE tasks (id INTEGER PRIMARY KEY, name TEXT);
                   CREATE TABLE task_events (kind TEXT);";
        {
            let base = Connection::open(&base_path).expect("base");
            setup(
                &base,
                ddl,
                &[
                    "INSERT INTO tasks VALUES (1, 'a'), (2, 'b');",
                    "INSERT INTO task_events VALUES ('x'), ('x');",
                ],
            );
            let cur = Connection::open(&cur_path).expect("cur");
            // 故意换插入顺序，摘要与增量都必须不受影响
            setup(
                &cur,
                ddl,
                &[
                    "INSERT INTO task_events VALUES ('x'), ('x');",
                    "INSERT INTO tasks VALUES (2, 'b'), (1, 'a');",
                ],
            );
        }

        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".into(), "task_events".into()],
        )
        .expect("导出");
        for delta in &report.tables {
            assert!(
                delta.inserted.is_empty() && delta.updated.is_empty() && delta.deleted.is_empty(),
                "表 {} 内容相同则增量必须为空",
                delta.table
            );
        }
        let base_conn = Connection::open(&base_path).expect("base");
        let cur_conn = Connection::open(&cur_path).expect("cur");
        for table in ["tasks", "task_events"] {
            assert_eq!(
                governance_table_digest(&base_conn, table)
                    .expect("摘要")
                    .sha256,
                governance_table_digest(&cur_conn, table)
                    .expect("摘要")
                    .sha256,
                "digest 相等 ⇔ 无增量"
            );
        }
    }

    /// 多重集键已存在但份数增加：超出份数必须记为插入（守恒不变量）
    #[test]
    fn multiset_count_increase_is_inserted() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");

        let ddl = "CREATE TABLE task_events (kind TEXT, payload TEXT);";
        {
            let base = Connection::open(&base_path).expect("base");
            setup(
                &base,
                ddl,
                &["INSERT INTO task_events VALUES ('x', '1'), ('x', '1');"],
            );
            let cur = Connection::open(&cur_path).expect("cur");
            setup(
                &cur,
                ddl,
                &[
                    "INSERT INTO task_events VALUES ('x', '1'), ('x', '1'), ('x', '1'), ('y', '2');",
                ],
            );
        }

        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["task_events".into()],
        )
        .expect("导出");
        let delta = report.table("task_events").expect("增量");
        // ('x','1') 2 份 → 3 份：超出 1 份必须记为插入；('y','2') 新增
        assert_eq!(
            delta.inserted.len(),
            2,
            "超出份数必须记为插入: {:?}",
            delta.inserted
        );
        assert!(delta.inserted.contains(&vec![t("x"), t("1")]));
        assert!(delta.inserted.contains(&vec![t("y"), t("2")]));
        assert!(delta.updated.is_empty() && delta.deleted.is_empty());
    }

    /// daemon 探测失败即拒绝导出（Req 18.3 停机门禁）
    #[test]
    fn daemon_running_probe_blocks_export() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");
        Connection::open(&base_path)
            .unwrap()
            .execute_batch("CREATE TABLE tasks (id INTEGER PRIMARY KEY);")
            .unwrap();
        Connection::open(&cur_path)
            .unwrap()
            .execute_batch("CREATE TABLE tasks (id INTEGER PRIMARY KEY);")
            .unwrap();

        let probe = || -> Result<(), String> { Err("daemon 仍在运行".to_string()) };
        let err =
            export_governance_delta_with_tables(&base_path, &cur_path, &probe, &["tasks".into()])
                .expect_err("必须拒绝");
        assert_eq!(err.code, E_DAEMON_RUNNING);
    }

    /// 库文件缺失 fail-closed
    #[test]
    fn missing_db_file_fails_closed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");
        Connection::open(&cur_path)
            .unwrap()
            .execute_batch("CREATE TABLE tasks (id INTEGER PRIMARY KEY);")
            .unwrap();

        let err = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".into()],
        )
        .expect_err("B2 缺失必须报错");
        assert_eq!(err.code, E_DELTA_DB_MISSING);
    }

    /// 表缺失 fail-closed（不静默当作空表）
    #[test]
    fn missing_table_fails_closed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");
        Connection::open(&base_path)
            .unwrap()
            .execute_batch("CREATE TABLE tasks (id INTEGER PRIMARY KEY);")
            .unwrap();
        Connection::open(&cur_path)
            .unwrap()
            .execute_batch("CREATE TABLE task_steps (id INTEGER PRIMARY KEY);")
            .unwrap();

        let err = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".into()],
        )
        .expect_err("cur 缺表必须报错");
        assert_eq!(err.code, E_DELTA_TABLE_MISSING);
    }

    /// 列集合不一致 fail-closed（schema 漂移）
    #[test]
    fn schema_mismatch_fails_closed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");
        Connection::open(&base_path)
            .unwrap()
            .execute_batch("CREATE TABLE tasks (id INTEGER PRIMARY KEY, name TEXT);")
            .unwrap();
        Connection::open(&cur_path)
            .unwrap()
            .execute_batch("CREATE TABLE tasks (id INTEGER PRIMARY KEY);")
            .unwrap();

        let err = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".into()],
        )
        .expect_err("schema 漂移必须报错");
        assert_eq!(err.code, E_DELTA_SCHEMA_MISMATCH);
    }

    /// 重复主键（SQLite 非 INTEGER 主键允许 NULL 重复）fail-closed
    #[test]
    fn duplicate_pk_fails_closed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");
        Connection::open(&base_path)
            .unwrap()
            .execute_batch("CREATE TABLE tasks (id TEXT PRIMARY KEY, name TEXT);")
            .unwrap();
        Connection::open(&cur_path)
            .unwrap()
            .execute_batch("CREATE TABLE tasks (id TEXT PRIMARY KEY, name TEXT);")
            .unwrap();
        Connection::open(&cur_path)
            .unwrap()
            .execute_batch("INSERT INTO tasks VALUES (NULL, 'a'), (NULL, 'b');")
            .unwrap();

        let err = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".into()],
        )
        .expect_err("重复主键必须报错");
        assert_eq!(err.code, E_DELTA_DUPLICATE_KEY);
    }

    /// WAL 模式下导出成功（checkpoint 路径被执行，不报 busy）
    #[test]
    fn wal_mode_cur_exports_cleanly() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");
        let ddl = "CREATE TABLE tasks (id INTEGER PRIMARY KEY, name TEXT);";
        {
            let base = Connection::open(&base_path).expect("base");
            setup(&base, ddl, &["INSERT INTO tasks VALUES (1, 'a');"]);
            let cur = Connection::open(&cur_path).expect("cur");
            cur.execute_batch("PRAGMA journal_mode = WAL;")
                .expect("WAL");
            setup(&cur, ddl, &["INSERT INTO tasks VALUES (1, 'a'), (2, 'b');"]);
        }

        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".into()],
        )
        .expect("WAL 模式导出必须成功");
        assert_eq!(
            report.table("tasks").expect("增量").inserted,
            vec![vec![i(2), t("b")]]
        );
    }

    /// 排除表内容变化不进入增量（Req 18.4：清单构造层排除）
    #[test]
    fn excluded_tables_are_not_compared() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");
        {
            let base = Connection::open(&base_path).expect("base");
            base.execute_batch(
                "CREATE TABLE repos (id INTEGER PRIMARY KEY, identity_key TEXT);
                 CREATE TABLE workspaces (id INTEGER PRIMARY KEY, root TEXT);
                 INSERT INTO repos VALUES (1, 'a');
                 INSERT INTO workspaces VALUES (1, 'w1');",
            )
            .expect("base 建表");
            let cur = Connection::open(&cur_path).expect("cur");
            cur.execute_batch(
                "CREATE TABLE repos (id INTEGER PRIMARY KEY, identity_key TEXT);
                 CREATE TABLE workspaces (id INTEGER PRIMARY KEY, root TEXT);
                 INSERT INTO repos VALUES (1, 'changed-in-window'), (2, 'new');
                 INSERT INTO workspaces VALUES (1, 'w1');",
            )
            .expect("cur 建表");
        }

        // 默认清单已排除 repos（见 delta_table_names_excludes_identity_tables）；
        // 此处显式只传 workspaces，验证 repos 的窗口内变化完全不进入报告
        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["workspaces".into()],
        )
        .expect("导出");
        assert_eq!(report.tables.len(), 1);
        let ws = report.table("workspaces").expect("workspaces 必须在清单内");
        assert!(ws.inserted.is_empty() && ws.updated.is_empty() && ws.deleted.is_empty());
    }

    /// 默认入口对真实 G 层表清单可用（workspaces 与 tasks 同时比较）
    #[test]
    fn default_entry_compares_all_g_tables_present() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");
        {
            let base = Connection::open(&base_path).expect("base");
            base.execute_batch(
                "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT);
                 CREATE TABLE workspaces (id INTEGER PRIMARY KEY, root TEXT);
                 INSERT INTO tasks VALUES (1, 't1');
                 INSERT INTO workspaces VALUES (1, 'w');",
            )
            .expect("base 建表");
            let cur = Connection::open(&cur_path).expect("cur");
            cur.execute_batch(
                "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT);
                 CREATE TABLE workspaces (id INTEGER PRIMARY KEY, root TEXT);
                 INSERT INTO tasks VALUES (1, 't1'), (2, 't2');
                 INSERT INTO workspaces VALUES (1, 'w');",
            )
            .expect("cur 建表");
        }

        // cur 缺其他 G 层表 ⇒ 默认清单必须显式失败（不静默）
        let err = export_governance_delta(&base_path, &cur_path, &OK_PROBE)
            .expect_err("缺表必须 fail-closed");
        assert_eq!(err.code, E_DELTA_TABLE_MISSING);
    }

    /// 摘要一致性抽查：更新后 digest 必须变化、删除后行数必须下降
    #[test]
    fn digest_reflects_delta() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "base.db");
        let cur_path = temp_db(&dir, "cur.db");
        let ddl = "CREATE TABLE tasks (id INTEGER PRIMARY KEY, name TEXT);";
        {
            let base = Connection::open(&base_path).expect("base");
            setup(
                &base,
                ddl,
                &["INSERT INTO tasks VALUES (1, 'a'), (2, 'b');"],
            );
            let cur = Connection::open(&cur_path).expect("cur");
            setup(&cur, ddl, &["INSERT INTO tasks VALUES (1, 'a2');"]);
        }

        let report = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".into()],
        )
        .expect("导出");
        let delta = report.table("tasks").expect("增量");
        assert_eq!(delta.inserted.len(), 0);
        assert_eq!(delta.updated.len(), 1);
        assert_eq!(delta.deleted.len(), 1);
        assert_eq!(delta.cur_digest.row_count, 1, "cur 摘要行数必须反映当前库");
        assert_ne!(
            delta.cur_digest.sha256,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
