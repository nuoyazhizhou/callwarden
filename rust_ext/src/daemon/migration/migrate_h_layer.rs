//! `migrate_h_layer`：H 层数据迁移（tasks.md 16.1 / design §8.1 阶段 3）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.1 阶段 3
//! 「H 层按 `symbol_hash` / `blob_hash` 迁移」，连接键口径见 §6.3 规则 B2
//! （`symbol_hash` 与旧库 `symbol_contents.content_hash` 一致，`blob_hash` 与
//! 旧库 `file_contents.content_hash` 一致）。
//!
//! Requirements 覆盖：
//! - **4.10**：`defect_patterns` / `defect_fixes` 属 Layer_H，必须随 H 层迁移；
//! - **15.5**：输出逐表迁移计数，供阶段 3 验收「Layer_H 迁移计数一致」比对
//!   （[`HLayerMigrationReport::counts_match`]）。
//!
//! ## 迁移语义
//!
//! - 旧库以**只读**连接读取（阶段 3 迁移工具约定，Req 15.12）；本模块只执行
//!   `SELECT`，不写旧库文件；
//! - 逐表整行复制（列全部保留，含 `id`），保证 H 层内部引用
//!   （`file_symbol_versions.file_version_id` → `file_versions.id`、
//!   `call_versions.file_version_id`）在目标库仍然成立；
//! - `file_versions.content_hash` 与 `symbol_*` 系列的 `symbol_hash` 原值搬运，
//!   不与目标 `blobs` / `blob_symbols` 做存在性过滤——H 层是不可从源码再生
//!   的派生数据（design §4.1），丢行比保留孤儿引用更危险；孤儿键由 16.2 的
//!   比对工具报告；
//! - **幂等**：目标表为空时走批量直插（快路径）；非空时逐行按自然键
//!   `WHERE NOT EXISTS` 去重（重跑/补跑不会重复计数）。
//!
//! 已知披露：`file_versions.ast_cache` 等 BLOB 列原样复制；迁移不校验内容，
//! 校验由任务 8.2（治理库）/16.2（符号数）承担。

use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection, OpenFlags};

use crate::daemon::graph_store::schema::ensure_graph_schema;

// ============================================
// 错误
// ============================================

/// 旧库无法读取（打开失败或表结构不可读）。
pub const E_H_LAYER_SOURCE_UNREADABLE: &str = "E_H_LAYER_SOURCE_UNREADABLE";
/// 源/目标表结构不符合 H 层列定义（fail-closed，拒绝部分复制）。
pub const E_H_LAYER_SCHEMA_MISMATCH: &str = "E_H_LAYER_SCHEMA_MISMATCH";
/// 目标库写入失败。
pub const E_H_LAYER_WRITE_FAILED: &str = "E_H_LAYER_WRITE_FAILED";
/// 目标图库路径不可用（无法打开/初始化 schema）。
pub const E_H_LAYER_TARGET_UNAVAILABLE: &str = "E_H_LAYER_TARGET_UNAVAILABLE";

/// H 层迁移错误（fail-closed：调用方据此中止阶段 3，不进入图谱切换）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct HLayerError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息（含表名）
    pub message: String,
}

impl HLayerError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

// ============================================
// 表清单
// ============================================

/// 单表迁移规格：列清单（旧库列全保留）+ 幂等去重自然键。
#[derive(Debug, Clone, Copy)]
pub struct HLayerTableSpec {
    /// 表名
    pub table: &'static str,
    /// 复制列（与旧库/目标库列名一致，顺序即插入顺序）
    pub columns: &'static [&'static str],
    /// 幂等去重键（重跑时按这些列 `IS` 判等，NULL 安全）
    pub key_columns: &'static [&'static str],
}

/// H 层迁移表清单（顺序满足 H 层内部引用：`file_versions` 先于其子表）。
///
/// 与 [`crate::daemon::graph_store::schema::H_LAYER_TABLES`] 一一对应，
/// 单测钉住两处清单不得漂移。
pub const H_LAYER_MIGRATION_TABLES: &[HLayerTableSpec] = &[
    HLayerTableSpec {
        table: "file_versions",
        columns: &[
            "id",
            "file_instance_id",
            "version_num",
            "content_hash",
            "mtime",
            "total_lines",
            "parsed_at",
            "is_current",
            "is_deleted",
            "commit_hash",
            "ast_cache",
        ],
        // 一个文件实例在一个版本号下只应有一个版本行
        key_columns: &["file_instance_id", "version_num"],
    },
    HLayerTableSpec {
        table: "file_symbol_versions",
        columns: &[
            "id",
            "file_version_id",
            "symbol_hash",
            "qualified_name",
            "start_line",
            "end_line",
            "module_path",
            "depth",
            "is_deleted",
        ],
        key_columns: &[
            "file_version_id",
            "symbol_hash",
            "qualified_name",
            "start_line",
        ],
    },
    HLayerTableSpec {
        table: "call_versions",
        columns: &[
            "id",
            "file_version_id",
            "caller_qualified",
            "caller_hash",
            "callee_name",
            "callee_module",
            "callee_qualified",
            "callee_file",
            "call_line",
            "is_cross_file",
        ],
        key_columns: &[
            "file_version_id",
            "caller_qualified",
            "caller_hash",
            "callee_name",
            "call_line",
        ],
    },
    HLayerTableSpec {
        table: "comments",
        columns: &["id", "symbol_hash", "comment_type", "content", "created_at"],
        key_columns: &["symbol_hash", "comment_type", "content", "created_at"],
    },
    HLayerTableSpec {
        table: "symbol_summaries",
        columns: &[
            "id",
            "symbol_hash",
            "summary",
            "model",
            "version",
            "is_current",
            "created_at",
        ],
        key_columns: &["symbol_hash", "version", "model", "summary"],
    },
    HLayerTableSpec {
        table: "symbol_embeddings",
        columns: &[
            "symbol_hash",
            "embedding",
            "model_version",
            "dim",
            "embedded_at",
        ],
        // 目标表主键即 symbol_hash
        key_columns: &["symbol_hash"],
    },
    HLayerTableSpec {
        table: "symbol_rationale",
        columns: &[
            "id",
            "file_version_id",
            "file_instance_id",
            "symbol_hash",
            "qualified_name",
            "line",
            "prefix",
            "text",
        ],
        key_columns: &["file_version_id", "symbol_hash", "qualified_name", "line"],
    },
    HLayerTableSpec {
        table: "test_runs",
        columns: &[
            "id",
            "workspace_id",
            "test_fn_id",
            "test_name",
            "test_class",
            "test_file",
            "status",
            "duration_ms",
            "error_message",
            "error_type",
            "ci_run_id",
            "ci_url",
            "run_at",
        ],
        key_columns: &["workspace_id", "test_fn_id", "test_name", "run_at"],
    },
    HLayerTableSpec {
        table: "defect_patterns",
        columns: &[
            "pattern_id",
            "category",
            "description",
            "detection_rule",
            "fix_template",
            "severity",
            "learned_from",
            "case_count",
            "created_at",
        ],
        key_columns: &["pattern_id"],
    },
    HLayerTableSpec {
        table: "defect_fixes",
        columns: &[
            "id",
            "pattern_id",
            "symbol_hash",
            "before_hash",
            "after_hash",
            "fix_diff",
            "effectiveness",
            "created_at",
        ],
        key_columns: &[
            "pattern_id",
            "symbol_hash",
            "before_hash",
            "after_hash",
            "created_at",
        ],
    },
    HLayerTableSpec {
        table: "archived_files",
        columns: &[
            "id",
            "file_instance_id",
            "workspace_id",
            "rel_path",
            "abs_path",
            "content_hash",
            "symbol_count",
            "call_count",
            "archive_reason",
            "archived_at",
        ],
        key_columns: &[
            "file_instance_id",
            "workspace_id",
            "rel_path",
            "archived_at",
        ],
    },
];

// ============================================
// 结果
// ============================================

/// 单表迁移计数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableMigrationCount {
    /// 表名
    pub table: String,
    /// 旧库是否存在该表（旧库版本较老时可能缺失）
    pub source_table_present: bool,
    /// 旧库行数
    pub source_rows: u64,
    /// 本次新写入行数
    pub inserted_rows: u64,
    /// 目标库已存在而跳过的行数（重跑/补跑）
    pub skipped_rows: u64,
    /// 迁移后目标表总行数
    pub target_rows_after: u64,
}

/// H 层迁移报告（Req 15.5「迁移计数」证据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HLayerMigrationReport {
    /// 逐表计数（顺序同 [`H_LAYER_MIGRATION_TABLES`]）
    pub tables: Vec<TableMigrationCount>,
}

impl HLayerMigrationReport {
    /// 旧库行数合计
    pub fn total_source_rows(&self) -> u64 {
        self.tables.iter().map(|t| t.source_rows).sum()
    }

    /// 本次写入行数合计
    pub fn total_inserted_rows(&self) -> u64 {
        self.tables.iter().map(|t| t.inserted_rows).sum()
    }

    /// 去重跳过行数合计
    pub fn total_skipped_rows(&self) -> u64 {
        self.tables.iter().map(|t| t.skipped_rows).sum()
    }

    /// 按表名取计数
    pub fn table(&self, table: &str) -> Option<&TableMigrationCount> {
        self.tables.iter().find(|t| t.table == table)
    }

    /// Req 15.5：迁移计数一致 = 每张表 `source_rows == inserted + skipped`。
    ///
    /// 源表缺失时三项均为 0，同样视为一致（旧库无该表即无数据可丢）。
    pub fn counts_match(&self) -> bool {
        self.tables
            .iter()
            .all(|t| t.source_rows == t.inserted_rows + t.skipped_rows)
    }
}

// ============================================
// 入口
// ============================================

/// 从路径执行 H 层迁移：旧库只读打开，目标图库打开/初始化 schema 后迁移。
///
/// 阶段 3 编排入口（CLI 由任务 17 承接）：调用方保证 daemon 已停机。
pub fn migrate_h_layer_from_paths(
    legacy_path: &Path,
    graph_path: &Path,
) -> Result<HLayerMigrationReport, HLayerError> {
    let source = Connection::open_with_flags(
        legacy_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| {
        HLayerError::new(
            E_H_LAYER_SOURCE_UNREADABLE,
            format!("无法以只读方式打开旧库 {}: {err}", legacy_path.display()),
        )
    })?;
    let mut target = Connection::open(graph_path).map_err(|err| {
        HLayerError::new(
            E_H_LAYER_TARGET_UNAVAILABLE,
            format!("无法打开目标图库 {}: {err}", graph_path.display()),
        )
    })?;
    ensure_graph_schema(&target).map_err(|err| {
        HLayerError::new(
            E_H_LAYER_TARGET_UNAVAILABLE,
            format!("目标图库 schema 初始化失败 {}: {err}", graph_path.display()),
        )
    })?;
    migrate_h_layer(&source, &mut target)
}

/// 执行 H 层迁移（旧库 → 图库），返回逐表计数。
///
/// # 前提
/// - `source` 为旧库只读连接（本函数只发 `SELECT`）；
/// - `target` 已初始化 graph.db schema（[`ensure_graph_schema`]）。
pub fn migrate_h_layer(
    source: &Connection,
    target: &mut Connection,
) -> Result<HLayerMigrationReport, HLayerError> {
    let mut tables = Vec::with_capacity(H_LAYER_MIGRATION_TABLES.len());
    for spec in H_LAYER_MIGRATION_TABLES {
        tables.push(migrate_table(source, target, spec)?);
    }
    Ok(HLayerMigrationReport { tables })
}

// ============================================
// 单表迁移
// ============================================

fn migrate_table(
    source: &Connection,
    target: &mut Connection,
    spec: &HLayerTableSpec,
) -> Result<TableMigrationCount, HLayerError> {
    if !table_exists(source, spec.table)? {
        return Ok(TableMigrationCount {
            table: spec.table.to_string(),
            source_table_present: false,
            source_rows: 0,
            inserted_rows: 0,
            skipped_rows: 0,
            target_rows_after: count_rows(target, spec.table)?,
        });
    }
    verify_columns(source, spec, E_H_LAYER_SCHEMA_MISMATCH)?;
    verify_columns(target, spec, E_H_LAYER_SCHEMA_MISMATCH)?;

    let source_rows = count_rows(source, spec.table)?;
    let target_before = count_rows(target, spec.table)?;
    // 目标为空 → 批量直插快路径；非空 → 自然键去重（重跑幂等）
    let (inserted_rows, skipped_rows) = if target_before == 0 {
        (copy_rows_bulk(source, target, spec)?, 0)
    } else {
        copy_rows_deduped(source, target, spec)?
    };

    Ok(TableMigrationCount {
        table: spec.table.to_string(),
        source_table_present: true,
        source_rows,
        inserted_rows,
        skipped_rows,
        target_rows_after: count_rows(target, spec.table)?,
    })
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool, HLayerError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .map_err(|err| {
            HLayerError::new(
                E_H_LAYER_SOURCE_UNREADABLE,
                format!("读取 sqlite_master 失败（{table}）: {err}"),
            )
        })?;
    Ok(count > 0)
}

fn count_rows(conn: &Connection, table: &str) -> Result<u64, HLayerError> {
    let count: i64 = conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(|err| {
            HLayerError::new(
                E_H_LAYER_SOURCE_UNREADABLE,
                format!("统计行数失败（{table}）: {err}"),
            )
        })?;
    Ok(count.max(0) as u64)
}

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, HLayerError> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|err| {
            HLayerError::new(
                E_H_LAYER_SCHEMA_MISMATCH,
                format!("读取表结构失败（{table}）: {err}"),
            )
        })?;
    let cols = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| {
            HLayerError::new(
                E_H_LAYER_SCHEMA_MISMATCH,
                format!("读取表结构失败（{table}）: {err}"),
            )
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| {
            HLayerError::new(
                E_H_LAYER_SCHEMA_MISMATCH,
                format!("读取列名失败（{table}）: {err}"),
            )
        })?;
    Ok(cols)
}

fn verify_columns(
    conn: &Connection,
    spec: &HLayerTableSpec,
    code: &str,
) -> Result<(), HLayerError> {
    let actual = table_columns(conn, spec.table)?;
    let missing: Vec<&str> = spec
        .columns
        .iter()
        .copied()
        .filter(|c| !actual.iter().any(|a| a == c))
        .collect();
    if !missing.is_empty() {
        return Err(HLayerError::new(
            code,
            format!(
                "表 {} 缺少 H 层列 {:?}，拒绝部分复制（实际列: {:?}）",
                spec.table, missing, actual
            ),
        ));
    }
    Ok(())
}

fn select_sql(spec: &HLayerTableSpec) -> String {
    format!("SELECT {} FROM {}", spec.columns.join(", "), spec.table)
}

fn placeholder_list(count: usize) -> String {
    (1..=count)
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// 批量直插（目标表为空时的快路径，单事务保证失败不残留半表数据）。
fn copy_rows_bulk(
    source: &Connection,
    target: &mut Connection,
    spec: &HLayerTableSpec,
) -> Result<u64, HLayerError> {
    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        spec.table,
        spec.columns.join(", "),
        placeholder_list(spec.columns.len())
    );
    let mut stmt = source.prepare(&select_sql(spec)).map_err(|err| {
        HLayerError::new(
            E_H_LAYER_SOURCE_UNREADABLE,
            format!("准备读取 {} 失败: {err}", spec.table),
        )
    })?;
    let mut rows = stmt.query([]).map_err(|err| {
        HLayerError::new(
            E_H_LAYER_SOURCE_UNREADABLE,
            format!("读取 {} 失败: {err}", spec.table),
        )
    })?;

    let tx = target.transaction().map_err(|err| {
        HLayerError::new(
            E_H_LAYER_WRITE_FAILED,
            format!("开启 {} 迁移事务失败: {err}", spec.table),
        )
    })?;
    let mut inserted: u64 = 0;
    {
        let mut insert = tx.prepare(&sql).map_err(|err| {
            HLayerError::new(
                E_H_LAYER_WRITE_FAILED,
                format!("准备写入 {} 失败: {err}", spec.table),
            )
        })?;
        while let Some(row) = rows.next().map_err(|err| {
            HLayerError::new(
                E_H_LAYER_SOURCE_UNREADABLE,
                format!("逐行读取 {} 失败: {err}", spec.table),
            )
        })? {
            let values = read_values(row, spec)?;
            insert
                .execute(params_from_iter(values.iter()))
                .map_err(|err| {
                    HLayerError::new(
                        E_H_LAYER_WRITE_FAILED,
                        format!("写入 {} 第 {} 行失败: {err}", spec.table, inserted + 1),
                    )
                })?;
            inserted += 1;
        }
    }
    tx.commit().map_err(|err| {
        HLayerError::new(
            E_H_LAYER_WRITE_FAILED,
            format!("提交 {} 迁移事务失败: {err}", spec.table),
        )
    })?;
    Ok(inserted)
}

/// 自然键去重插入（目标非空时使用；重跑不重复计数）。
fn copy_rows_deduped(
    source: &Connection,
    target: &mut Connection,
    spec: &HLayerTableSpec,
) -> Result<(u64, u64), HLayerError> {
    let key_predicate = spec
        .key_columns
        .iter()
        .map(|key| {
            // 键列都在复制列中，参数序号即其在 spec.columns 中的位置 + 1
            let idx = spec
                .columns
                .iter()
                .position(|c| c == key)
                .expect("key column 必在复制列中");
            format!("{key} IS ?{}", idx + 1)
        })
        .collect::<Vec<_>>()
        .join(" AND ");
    let sql = format!(
        "INSERT INTO {} ({}) SELECT {} WHERE NOT EXISTS (SELECT 1 FROM {} WHERE {})",
        spec.table,
        spec.columns.join(", "),
        placeholder_list(spec.columns.len()),
        spec.table,
        key_predicate
    );
    let mut stmt = source.prepare(&select_sql(spec)).map_err(|err| {
        HLayerError::new(
            E_H_LAYER_SOURCE_UNREADABLE,
            format!("准备读取 {} 失败: {err}", spec.table),
        )
    })?;
    let mut rows = stmt.query([]).map_err(|err| {
        HLayerError::new(
            E_H_LAYER_SOURCE_UNREADABLE,
            format!("读取 {} 失败: {err}", spec.table),
        )
    })?;

    let tx = target.transaction().map_err(|err| {
        HLayerError::new(
            E_H_LAYER_WRITE_FAILED,
            format!("开启 {} 迁移事务失败: {err}", spec.table),
        )
    })?;
    let mut inserted: u64 = 0;
    let mut skipped: u64 = 0;
    {
        let mut insert = tx.prepare(&sql).map_err(|err| {
            HLayerError::new(
                E_H_LAYER_WRITE_FAILED,
                format!("准备写入 {} 失败: {err}", spec.table),
            )
        })?;
        while let Some(row) = rows.next().map_err(|err| {
            HLayerError::new(
                E_H_LAYER_SOURCE_UNREADABLE,
                format!("逐行读取 {} 失败: {err}", spec.table),
            )
        })? {
            let values = read_values(row, spec)?;
            let changed = insert
                .execute(params_from_iter(values.iter()))
                .map_err(|err| {
                    HLayerError::new(
                        E_H_LAYER_WRITE_FAILED,
                        format!(
                            "写入 {} 第 {} 行失败: {err}",
                            spec.table,
                            inserted + skipped + 1
                        ),
                    )
                })?;
            if changed > 0 {
                inserted += 1;
            } else {
                skipped += 1;
            }
        }
    }
    tx.commit().map_err(|err| {
        HLayerError::new(
            E_H_LAYER_WRITE_FAILED,
            format!("提交 {} 迁移事务失败: {err}", spec.table),
        )
    })?;
    Ok((inserted, skipped))
}

fn read_values(row: &rusqlite::Row<'_>, spec: &HLayerTableSpec) -> Result<Vec<Value>, HLayerError> {
    (0..spec.columns.len())
        .map(|i| {
            row.get::<_, Value>(i).map_err(|err| {
                HLayerError::new(
                    E_H_LAYER_SOURCE_UNREADABLE,
                    format!("读取 {} 第 {} 列失败: {err}", spec.table, i + 1),
                )
            })
        })
        .collect()
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::graph_store::schema::H_LAYER_TABLES;
    use sha2::{Digest, Sha256};

    fn legacy_db() -> Connection {
        let conn = Connection::open_in_memory().expect("内存旧库");
        // 旧库 H 层表与 graph.db H 层 DDL 列一致（tasks.md 12.1 已对齐）
        ensure_graph_schema(&conn).expect("旧库 H 层 schema");
        conn
    }

    fn graph_db() -> Connection {
        let conn = Connection::open_in_memory().expect("内存图库");
        ensure_graph_schema(&conn).expect("图库 schema");
        conn
    }

    /// 向 11 张 H 表各写 1 行（覆盖全部迁移规格）
    fn seed_one_row_per_table(conn: &Connection) {
        conn.execute_batch(
            "INSERT INTO file_versions (id, file_instance_id, version_num, content_hash, mtime, parsed_at)
                 VALUES (7, 3, 1, 'blob-hash-a', 1.0, 2.0);
             INSERT INTO file_symbol_versions (id, file_version_id, symbol_hash, qualified_name, start_line, end_line)
                 VALUES (11, 7, 'sym-hash-a', 'pkg::f', 3, 9);
             INSERT INTO call_versions (id, file_version_id, caller_qualified, callee_name, call_line)
                 VALUES (5, 7, 'pkg::f', 'g', 4);
             INSERT INTO comments (id, symbol_hash, content, created_at)
                 VALUES (2, 'sym-hash-a', 'doc', 5.0);
             INSERT INTO symbol_summaries (id, symbol_hash, summary, created_at)
                 VALUES (3, 'sym-hash-a', '摘要', 6.0);
             INSERT INTO symbol_embeddings (symbol_hash, embedding, embedded_at)
                 VALUES ('sym-hash-a', x'0102', 7.0);
             INSERT INTO symbol_rationale (id, file_version_id, symbol_hash, qualified_name, line)
                 VALUES (4, 7, 'sym-hash-a', 'pkg::f', 5);
             INSERT INTO test_runs (id, workspace_id, test_fn_id, test_name, status, run_at)
                 VALUES (6, 1, 9, 'test_f', 'passed', 8.0);
             INSERT INTO defect_patterns (pattern_id, category, description, created_at)
                 VALUES ('P-1', 'style', '模式', 9.0);
             INSERT INTO defect_fixes (id, pattern_id, symbol_hash, created_at)
                 VALUES (8, 'P-1', 'sym-hash-a', 10.0);
             INSERT INTO archived_files (id, file_instance_id, workspace_id, rel_path, abs_path, archived_at)
                 VALUES (9, 3, 1, 'src/a.py', '/repo/src/a.py', 11.0);",
        )
        .expect("写入旧库样本");
    }

    /// 迁移规格与 graph.db H 层表清单一一对应（Req 4.10 分类不得漂移）
    #[test]
    fn spec_covers_all_h_layer_tables() {
        let spec_tables: Vec<&str> = H_LAYER_MIGRATION_TABLES.iter().map(|s| s.table).collect();
        assert_eq!(
            spec_tables,
            H_LAYER_TABLES.to_vec(),
            "迁移清单必须与 graph_store::schema::H_LAYER_TABLES 同集合同顺序"
        );
        // Req 4.10：缺陷知识库两表属 H 层
        assert!(spec_tables.contains(&"defect_patterns"));
        assert!(spec_tables.contains(&"defect_fixes"));
    }

    /// 全表迁移：计数一致、行内容与主键原样保留（Req 15.5）
    #[test]
    fn migrates_all_tables_with_matching_counts() {
        let source = legacy_db();
        seed_one_row_per_table(&source);
        let mut target = graph_db();

        let report = migrate_h_layer(&source, &mut target).expect("迁移成功");
        assert_eq!(report.tables.len(), H_LAYER_MIGRATION_TABLES.len());
        assert!(report.counts_match(), "逐表 source == inserted + skipped");
        assert_eq!(report.total_source_rows(), 11);
        assert_eq!(report.total_inserted_rows(), 11);
        assert_eq!(report.total_skipped_rows(), 0);
        assert!(report
            .tables
            .iter()
            .all(|t| t.source_table_present && t.target_rows_after == 1));

        // 主键与连接键原样保留（H 层内部引用成立）
        let (fv_id, fv_hash): (i64, String) = target
            .query_row(
                "SELECT id, content_hash FROM file_versions WHERE file_instance_id = 3",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("file_versions 行");
        assert_eq!((fv_id, fv_hash.as_str()), (7, "blob-hash-a"));
        let fsv_version_id: i64 = target
            .query_row(
                "SELECT file_version_id FROM file_symbol_versions WHERE symbol_hash = 'sym-hash-a'",
                [],
                |r| r.get(0),
            )
            .expect("file_symbol_versions 行");
        assert_eq!(
            fsv_version_id, fv_id,
            "子表 file_version_id 必须指向保留的 id"
        );
        let embedding: Vec<u8> = target
            .query_row(
                "SELECT embedding FROM symbol_embeddings WHERE symbol_hash = 'sym-hash-a'",
                [],
                |r| r.get(0),
            )
            .expect("symbol_embeddings 行");
        assert_eq!(embedding, vec![1, 2], "BLOB 列必须原样复制");
    }

    /// 重跑幂等：第二次全部跳过，目标行数不增长（补跑/重试安全）
    #[test]
    fn rerun_is_idempotent() {
        let source = legacy_db();
        seed_one_row_per_table(&source);
        let mut target = graph_db();

        let first = migrate_h_layer(&source, &mut target).expect("首次迁移");
        assert_eq!(first.total_inserted_rows(), 11);

        let second = migrate_h_layer(&source, &mut target).expect("重跑迁移");
        assert_eq!(second.total_inserted_rows(), 0, "重跑不得重复插入");
        assert_eq!(second.total_skipped_rows(), 11, "重跑必须全部按自然键跳过");
        assert!(second.counts_match());
        for table in H_LAYER_MIGRATION_TABLES {
            assert_eq!(
                second.table(table.table).map(|t| t.target_rows_after),
                Some(1),
                "表 {} 重跑后行数必须不变",
                table.table
            );
        }
    }

    /// 旧库缺表：记为 source_table_present=false 且计数为 0，不阻断其他表
    #[test]
    fn missing_source_table_is_reported_not_fatal() {
        let source = Connection::open_in_memory().expect("空旧库");
        let mut target = graph_db();

        let report = migrate_h_layer(&source, &mut target).expect("缺表不得阻断");
        assert!(report.tables.iter().all(|t| !t.source_table_present));
        assert_eq!(report.total_source_rows(), 0);
        assert!(report.counts_match(), "无数据可丢即视为一致");
    }

    /// 旧库形态不符（缺列）：fail-closed，错误码稳定，不做部分复制
    #[test]
    fn schema_mismatch_fails_closed() {
        let source = Connection::open_in_memory().expect("内存旧库");
        source
            .execute_batch(
                "CREATE TABLE comments (id INTEGER PRIMARY KEY, symbol_hash TEXT NOT NULL);",
            )
            .expect("残缺 comments 表");
        let mut target = graph_db();

        let err = migrate_h_layer(&source, &mut target).expect_err("缺列必须失败");
        assert_eq!(err.code, E_H_LAYER_SCHEMA_MISMATCH);
        assert!(err.message.contains("comments"), "错误信息需含表名");
        let comments_rows: i64 = target
            .query_row("SELECT COUNT(*) FROM comments", [], |r| r.get(0))
            .expect("统计");
        assert_eq!(comments_rows, 0, "失败时不得留下部分复制结果");
    }

    /// 路径入口：旧库以只读打开，迁移前后旧库字节哈希不变（Req 15.12）
    #[test]
    fn from_paths_keeps_legacy_file_unchanged() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy_path = dir.path().join("callwarden.db");
        let graph_path = dir.path().join("graph.db");
        {
            let conn = Connection::open(&legacy_path).expect("建旧库");
            ensure_graph_schema(&conn).expect("旧库 schema");
            seed_one_row_per_table(&conn);
        }
        let before = Sha256::digest(std::fs::read(&legacy_path).expect("读旧库")).to_vec();

        let report = migrate_h_layer_from_paths(&legacy_path, &graph_path).expect("迁移成功");
        assert!(report.counts_match());
        assert_eq!(report.total_inserted_rows(), 11);

        let after = Sha256::digest(std::fs::read(&legacy_path).expect("读旧库")).to_vec();
        assert_eq!(before, after, "旧库文件字节必须保持不变（只读迁移）");

        let graph = Connection::open(&graph_path).expect("读图库");
        let count: i64 = graph
            .query_row("SELECT COUNT(*) FROM defect_patterns", [], |r| r.get(0))
            .expect("统计");
        assert_eq!(count, 1);
    }
}
