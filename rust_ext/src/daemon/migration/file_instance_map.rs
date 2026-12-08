//! `file_instance_map`：legacy `file_instance_id` → K 层 `path_id` 桥接表回填
//! （cutover-plan §9 决策 1 / CG-B0）。
//!
//! ## 设计基线（冻结，不得改写）
//!
//! - 新增映射表 `file_instance_map(file_instance_id PK, workspace_id, path_id,
//!   archived, UNIQUE(workspace_id, path_id))` + `idx_fim_ws_path`，
//!   **不扩** `file_versions`（H 层「列与旧库逐列一致」为冻结决策，
//!   `migrate_h_layer` 有「不漂移」单测）；
//! - 回填语义：读旧库 `file_instances(id, workspace_id, rel_path, status)`，
//!   按 `rel_path` 解析 `paths.path_id`，`INSERT OR IGNORE` 写入（去重由
//!   `UNIQUE(workspace_id, path_id)` 保证），`archived = (status='archived')`；
//! - 迁移校验扩展：迁移后 **100%** `file_versions.file_instance_id` 必须经映射表
//!   解析到 `path_id`（fail-closed：任一未解析即失败，不返回部分通过）。
//!
//! ## 职责边界
//!
//! - 旧库以**只读**连接读取（迁移工具约定，Req 15.12）；本模块只执行 `SELECT`，
//!   不写旧库文件；
//! - `rel_path` 在 `paths` 中全局唯一（`schema.rs` paths DDL），旧库
//!   `UNIQUE(workspace_id, rel_path)` 的 workspace 维度由映射表的
//!   `workspace_id` 列承载；
//! - 未解析的行（rel_path 无对应 path_id）计入报告但**不中断**回填——路径被删
//!   属合法状态；不变量校验由 [`verify_file_instance_map_invariant`] 独立承担；
//! - 幂等：重复回填 `mapped=0`、`already_present=N`，不产生重复行。
//!
//! 生产回填的 RPC/CLI 接线不在 CG-B0 白名单（`handlers/*`），由全量重索引卡承接。

use rusqlite::Connection;

// ============================================
// 错误
// ============================================

/// 旧库 `file_instances` 不可读（表缺失或查询失败）。
pub const E_FIM_SOURCE_UNREADABLE: &str = "E_FIM_SOURCE_UNREADABLE";
/// 图库读写失败（paths/file_instance_map 查询或写入失败）。
pub const E_FIM_GRAPH_UNREADABLE: &str = "E_FIM_GRAPH_UNREADABLE";
/// 迁移不变量被违反（存在无法解析到 path_id 的 `file_versions.file_instance_id`）。
pub const E_FIM_INVARIANT_VIOLATED: &str = "E_FIM_INVARIANT_VIOLATED";

/// 回填/校验错误（fail-closed：调用方据此中止，不进入后续读切换）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct FileInstanceMapError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息（含样本明细）
    pub message: String,
}

impl FileInstanceMapError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

// ============================================
// 报告
// ============================================

/// 回填报告（逐项计数，供 16.2 比对与验收取证）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileInstanceMapReport {
    /// 读到的旧库 `file_instances` 行数
    pub scanned: u64,
    /// 本次新插入的映射行数（首跑 = 解析成功数）
    pub mapped: u64,
    /// 已存在（幂等重跑命中）的映射行数
    pub already_present: u64,
    /// `rel_path` 无法解析到 `paths.path_id` 的行数
    pub unresolved: u64,
    /// 写入 `archived=1` 的行数（旧库 `status='archived'`）
    pub archived: u64,
}

/// 不变量校验报告（fail-closed 依据）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileInstanceMapInvariantReport {
    /// H 层 `file_versions` 总行数
    pub file_versions_total: u64,
    /// 其中无法经映射表解析到 `path_id` 的行数（必须为 0）
    pub unresolved_file_versions: u64,
    /// 映射表中 `path_id` 无法解析到 `paths` 的行数（必须为 0）
    pub dangling_path_ids: u64,
    /// 未解析样本（最多 10 条，便于归因）
    pub samples: Vec<String>,
}

impl FileInstanceMapInvariantReport {
    /// 不变量是否成立（三项计数全 0）。
    pub fn holds(&self) -> bool {
        self.unresolved_file_versions == 0 && self.dangling_path_ids == 0
    }
}

// ============================================
// 回填
// ============================================

/// 回填 `file_instance_map`（幂等）。
///
/// - `legacy`：旧库只读连接（须含 `file_instances`）；
/// - `graph`：图库连接（须已 `ensure_graph_schema`）。
///
/// 未解析行不中断（计入 [`FileInstanceMapReport::unresolved`]）；
/// 写入失败（含唯一约束以外的 SQL 错误）整体失败。
pub fn backfill_file_instance_map(
    graph: &Connection,
    legacy: &Connection,
) -> Result<FileInstanceMapReport, FileInstanceMapError> {
    let mut report = FileInstanceMapReport::default();

    // 读旧库实例（只 SELECT，不写旧库）
    let mut stmt = legacy
        .prepare("SELECT id, workspace_id, rel_path, status FROM file_instances")
        .map_err(|e| {
            FileInstanceMapError::new(
                E_FIM_SOURCE_UNREADABLE,
                format!("旧库 file_instances 不可读: {e}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(|e| {
            FileInstanceMapError::new(
                E_FIM_SOURCE_UNREADABLE,
                format!("旧库 file_instances 读取失败: {e}"),
            )
        })?;
    let instances: Vec<(i64, i64, String, String)> =
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| {
            FileInstanceMapError::new(
                E_FIM_SOURCE_UNREADABLE,
                format!("旧库 file_instances 行读取失败: {e}"),
            )
        })?;
    report.scanned = instances.len() as u64;

    for (file_instance_id, workspace_id, rel_path, status) in instances {
        // rel_path → path_id（paths 全局唯一）
        let path_id: Option<i64> = graph
            .query_row(
                "SELECT path_id FROM paths WHERE rel_path = ?1",
                [&rel_path],
                |row| row.get(0),
            )
            .ok();
        let Some(path_id) = path_id else {
            report.unresolved += 1;
            continue;
        };
        let archived: i64 = if status == "archived" { 1 } else { 0 };
        let inserted = graph
            .execute(
                "INSERT OR IGNORE INTO file_instance_map
                     (file_instance_id, workspace_id, path_id, archived)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![file_instance_id, workspace_id, path_id, archived],
            )
            .map_err(|e| {
                FileInstanceMapError::new(
                    E_FIM_GRAPH_UNREADABLE,
                    format!("file_instance_map 写入失败 (id={file_instance_id}): {e}"),
                )
            })?;
        if inserted > 0 {
            report.mapped += 1;
            report.archived += archived as u64;
        } else {
            report.already_present += 1;
        }
    }
    Ok(report)
}

// ============================================
// 迁移校验扩展
// ============================================

/// 校验迁移不变量（fail-closed）：
///
/// 1. H 层 `file_versions` 全部 `file_instance_id` 经 `file_instance_map`
///    100% 解析到 `path_id`；
/// 2. `file_instance_map` 全部 `path_id` 可解析到 `paths`（无悬空引用）。
///
/// 任一不满足即返回 [`E_FIM_INVARIANT_VIOLATED`]，不返回部分通过。
pub fn verify_file_instance_map_invariant(
    graph: &Connection,
) -> Result<FileInstanceMapInvariantReport, FileInstanceMapError> {
    let mut report = FileInstanceMapInvariantReport::default();

    report.file_versions_total = graph
        .query_row("SELECT COUNT(*) FROM file_versions", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|e| {
            FileInstanceMapError::new(
                E_FIM_GRAPH_UNREADABLE,
                format!("file_versions 计数失败: {e}"),
            )
        })? as u64;

    // 未解析的 file_versions（样本最多 10 条）
    let mut stmt = graph
        .prepare(
            "SELECT fv.file_instance_id, COUNT(*) FROM file_versions fv
             WHERE NOT EXISTS (
                 SELECT 1 FROM file_instance_map m
                 WHERE m.file_instance_id = fv.file_instance_id
             )
             GROUP BY fv.file_instance_id
             ORDER BY fv.file_instance_id
             LIMIT 10",
        )
        .map_err(|e| {
            FileInstanceMapError::new(
                E_FIM_GRAPH_UNREADABLE,
                format!("file_versions 未解析查询失败: {e}"),
            )
        })?;
    let samples = stmt
        .query_map([], |row| {
            Ok(format!(
                "file_instance_id={} unresolved_versions={}",
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?
            ))
        })
        .map_err(|e| {
            FileInstanceMapError::new(
                E_FIM_GRAPH_UNREADABLE,
                format!("file_versions 未解析枚举失败: {e}"),
            )
        })?;
    for sample in samples {
        report.samples.push(sample.map_err(|e| {
            FileInstanceMapError::new(
                E_FIM_GRAPH_UNREADABLE,
                format!("file_versions 未解析样本读取失败: {e}"),
            )
        })?);
    }

    report.unresolved_file_versions = graph
        .query_row(
            "SELECT COUNT(*) FROM file_versions fv
             WHERE NOT EXISTS (
                 SELECT 1 FROM file_instance_map m
                 WHERE m.file_instance_id = fv.file_instance_id
             )",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|e| {
            FileInstanceMapError::new(
                E_FIM_GRAPH_UNREADABLE,
                format!("file_versions 未解析计数失败: {e}"),
            )
        })? as u64;

    // 悬空 path_id（映射表 → paths）
    report.dangling_path_ids = graph
        .query_row(
            "SELECT COUNT(*) FROM file_instance_map m
             WHERE NOT EXISTS (SELECT 1 FROM paths p WHERE p.path_id = m.path_id)",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|e| {
            FileInstanceMapError::new(
                E_FIM_GRAPH_UNREADABLE,
                format!("file_instance_map 悬空 path_id 计数失败: {e}"),
            )
        })? as u64;

    if !report.holds() {
        return Err(FileInstanceMapError::new(
            E_FIM_INVARIANT_VIOLATED,
            format!(
                "file_instance_map 不变量被违反: unresolved_file_versions={}, \
                 dangling_path_ids={}, samples={:?}",
                report.unresolved_file_versions, report.dangling_path_ids, report.samples
            ),
        ));
    }
    Ok(report)
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::graph_store::schema::ensure_graph_schema;
    use rusqlite::OpenFlags;

    /// 构造内存旧库（file_instances 最小列集）
    fn legacy_db() -> Connection {
        let conn = Connection::open_in_memory().expect("内存旧库");
        conn.execute_batch(
            "CREATE TABLE file_instances (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL,
                status TEXT DEFAULT 'pending',
                UNIQUE(workspace_id, rel_path)
            );
            INSERT INTO file_instances (workspace_id, rel_path, status) VALUES
                (1, 'src/a.rs', 'parsed'),
                (1, 'src/b.rs', 'archived'),
                (2, 'src/a.rs', 'pending'),
                (1, 'docs/gone.md', 'parsed');",
        )
        .expect("旧库种子");
        conn
    }

    /// 构造内存图库（ensure_graph_schema + paths 种子）
    fn graph_db() -> Connection {
        let conn = Connection::open_in_memory().expect("内存图库");
        ensure_graph_schema(&conn).expect("图库 schema");
        conn.execute_batch(
            "INSERT INTO paths (path_id, rel_path) VALUES
                (101, 'src/a.rs'),
                (102, 'src/b.rs');",
        )
        .expect("paths 种子");
        conn
    }

    /// 全量解析：3 个可解析实例入库，1 个未解析计数；archived 标记正确
    #[test]
    fn backfill_maps_all_resolvable_instances() {
        let legacy = legacy_db();
        let graph = graph_db();
        let report = backfill_file_instance_map(&graph, &legacy).expect("回填成功");
        assert_eq!(report.scanned, 4);
        assert_eq!(report.mapped, 3, "3 个可解析实例必须入库");
        assert_eq!(report.unresolved, 1, "docs/gone.md 无 path_id");
        assert_eq!(report.archived, 1, "src/b.rs 为 archived");

        let archived: i64 = graph
            .query_row(
                "SELECT archived FROM file_instance_map WHERE file_instance_id = 2",
                [],
                |row| row.get(0),
            )
            .expect("archived 标记");
        assert_eq!(archived, 1, "status='archived' 必须映射为 1");
    }

    /// 幂等：重跑 mapped=0、already_present=N、行数不变
    #[test]
    fn backfill_is_idempotent() {
        let legacy = legacy_db();
        let graph = graph_db();
        let first = backfill_file_instance_map(&graph, &legacy).expect("首跑");
        assert_eq!(first.mapped, 3);
        let second = backfill_file_instance_map(&graph, &legacy).expect("重跑");
        assert_eq!(second.mapped, 0, "重跑不得新增");
        assert_eq!(second.already_present, 3, "重跑必须命中已存在行");
        let total: i64 = graph
            .query_row("SELECT COUNT(*) FROM file_instance_map", [], |row| row.get(0))
            .expect("行数");
        assert_eq!(total, 3, "不得产生重复行");
    }

    /// 不变量：H 层为空 + 无悬空 path_id 时成立
    #[test]
    fn invariant_holds_on_clean_db() {
        let legacy = legacy_db();
        let graph = graph_db();
        backfill_file_instance_map(&graph, &legacy).expect("回填");
        let report = verify_file_instance_map_invariant(&graph).expect("不变量成立");
        assert_eq!(report.file_versions_total, 0);
        assert_eq!(report.unresolved_file_versions, 0);
        assert_eq!(report.dangling_path_ids, 0);
        assert!(report.holds());
    }

    /// 不变量：file_versions 存在未映射实例时 fail-closed
    #[test]
    fn invariant_fails_on_unmapped_file_versions() {
        let legacy = legacy_db();
        let graph = graph_db();
        backfill_file_instance_map(&graph, &legacy).expect("回填");
        // docs/gone.md 未入库，但其 file_versions 行存在 → 必须失败
        graph
            .execute_batch(
                "INSERT INTO file_versions
                     (file_instance_id, version_num, content_hash, mtime, parsed_at)
                 VALUES (4, 1, 'h4', 0.0, 0.0);",
            )
            .expect("插入未映射版本");
        let err = verify_file_instance_map_invariant(&graph).unwrap_err();
        assert_eq!(err.code, E_FIM_INVARIANT_VIOLATED, "必须 fail-closed");
    }

    /// 不变量：映射表悬空 path_id 时 fail-closed
    #[test]
    fn invariant_fails_on_dangling_path_id() {
        let legacy = legacy_db();
        let graph = graph_db();
        backfill_file_instance_map(&graph, &legacy).expect("回填");
        graph
            .execute(
                "INSERT INTO file_instance_map
                     (file_instance_id, workspace_id, path_id, archived)
                 VALUES (99, 1, 99999, 0)",
                [],
            )
            .expect("插入悬空映射");
        let err = verify_file_instance_map_invariant(&graph).unwrap_err();
        assert_eq!(err.code, E_FIM_INVARIANT_VIOLATED, "悬空 path_id 必须失败");
    }

    /// 旧库不可读时 fail-closed（表缺失）
    #[test]
    fn backfill_fails_when_legacy_unreadable() {
        let graph = graph_db();
        let empty = Connection::open_with_flags(
            "file::memory:",
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )
        .expect("只读空库");
        let err = backfill_file_instance_map(&graph, &empty).unwrap_err();
        assert_eq!(err.code, E_FIM_SOURCE_UNREADABLE, "表缺失必须报源不可读");
    }
}
