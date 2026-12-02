//! 图谱批量导入分批提交（tasks.md 12.6 / Req 4.9 / design §5 ADR-003 决定 4）
//!
//! Req 4.9：向 graph.db 导入时按批提交，**单批事务时长不超过 200 ms**
//! （design §12 U-07 待确认参数，默认 200 ms，运行时可调
//! [`BatchWriter::set_max_batch_ms`]）。
//!
//! 机制：写入方逐项投喂（`write_batched`），writer 维护当前事务并在事务
//! 存续时间达到上限时提交、开启下一批。时间口径 = `BEGIN IMMEDIATE` 到
//! 提交决策点（apply 完成时刻）；提交本身的 fsync 不计入（无法在此截断）。
//!
//! ## 语义披露（交 Planner / 13.x 快照构建复核）
//!
//! 1. **上限是软上限**：单条 apply 超时时长（如单行 SQL 极慢）会使该批
//!    观测时长超过上限——批以项为粒度截断，不可能在项中间提交；
//!    `BatchReport.max_batch_ms_observed` 记录观测峰值供审计。
//! 2. **失败回滚粒度 = 当前批**：apply_item 返回 Err 时回滚当前事务，
//!    已提交的历史批保留（Req 4.9 与导入幂等性由调用方保证——13.1 的
//!    snapshot 构建按 blob 内容寻址，重跑天然幂等）。
//! 3. **不跨库**：BatchWriter 只持有一个 graph.db 连接（Req 4.7 跨库事务
//!    禁止；治理库写入不在本模块职责内）。
//! 4. 每批提交后 WAL 增量对读端可见（WAL 模式读不阻塞），分批的目的即
//!    缩短单次写锁持有时间，避免图谱大导入与治理小事务竞争（ADR-003）。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::Connection;

/// 默认单批事务时长上限（design §12 U-07：200 ms）。
pub const DEFAULT_MAX_BATCH_MS: u64 = 200;

/// 批量导入失败。
pub const E_BATCH_WRITE_FAILED: &str = "E_BATCH_WRITE_FAILED";

/// BatchWriter 错误。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct BatchWriterError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
    /// 失败前已成功提交的批数（当前失败批已回滚，不计入）
    pub committed_batches: usize,
}

impl BatchWriterError {
    fn sql(err: rusqlite::Error, committed_batches: usize) -> Self {
        Self {
            code: E_BATCH_WRITE_FAILED.to_string(),
            message: format!("批量导入 SQL 失败: {err}"),
            committed_batches,
        }
    }

    fn apply(err: rusqlite::Error, committed_batches: usize) -> Self {
        Self {
            code: E_BATCH_WRITE_FAILED.to_string(),
            message: format!("导入项写入失败（当前批已回滚）: {err}"),
            committed_batches,
        }
    }
}

/// `write_batched` 结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchReport {
    /// 成功写入的项数
    pub items: usize,
    /// 提交的批数（含尾部批）
    pub batches: usize,
    /// 单批事务观测峰值（毫秒；见模块披露 1 软上限语义）
    pub max_batch_ms_observed: u64,
    /// 全程耗时（毫秒）
    pub total_ms: u64,
}

/// 图谱批量导入分批提交器（Req 4.9）。
pub struct BatchWriter {
    conn: Mutex<Connection>,
    max_batch_ms: AtomicU64,
}

impl BatchWriter {
    /// 包装 graph.db 连接（调用方负责 ensure_graph_schema）。
    ///
    /// 防御性设置 busy_timeout=5s：分批之间的提交间隙允许读端与治理侧并发。
    pub fn new(conn: Connection) -> Self {
        let _ = conn.busy_timeout(Duration::from_secs(5));
        Self {
            conn: Mutex::new(conn),
            max_batch_ms: AtomicU64::new(DEFAULT_MAX_BATCH_MS),
        }
    }

    /// 访问内部 Connection（供调用方做只读核验；镜像 BlobStore::conn）。
    pub fn conn(&self) -> &Mutex<Connection> {
        &self.conn
    }

    /// 调整单批事务时长上限（毫秒，design §12 U-07 待确认参数）。
    pub fn set_max_batch_ms(&self, ms: u64) {
        self.max_batch_ms.store(ms, Ordering::SeqCst);
    }

    /// 当前单批时长上限（毫秒）。
    pub fn max_batch_ms(&self) -> u64 {
        self.max_batch_ms.load(Ordering::SeqCst)
    }

    /// 分批写入：逐项调用 `apply_item(&Connection, item)`，事务存续达到
    /// `max_batch_ms` 即提交并开新批（Req 4.9）。
    ///
    /// - 返回 [`BatchReport`]（项数 / 批数 / 单批观测峰值 / 总耗时）；
    /// - `apply_item` 返回 Err 时回滚当前批并传播错误（已提交批数在
    ///   `BatchWriterError.committed_batches`）。
    pub fn write_batched<I, F>(
        &self,
        items: I,
        mut apply_item: F,
    ) -> Result<BatchReport, BatchWriterError>
    where
        I: IntoIterator,
        F: FnMut(&Connection, I::Item) -> Result<(), rusqlite::Error>,
    {
        let start = Instant::now();
        let mut report = BatchReport::default();
        let max = Duration::from_millis(self.max_batch_ms());

        let conn = self.conn.lock().expect("batch writer 连接锁");
        let mut in_tx = false;
        let mut batch_start = Instant::now();
        let mut committed_batches = 0usize;

        for item in items {
            if !in_tx {
                // 显式 BEGIN IMMEDIATE：单写者语义与 blob_store 一致；
                // 语句级管理避免 Transaction 借用横跨循环（E0499）
                conn.execute_batch("BEGIN IMMEDIATE")
                    .map_err(|e| BatchWriterError::sql(e, committed_batches))?;
                in_tx = true;
                batch_start = Instant::now();
            }
            if let Err(e) = apply_item(&conn, item) {
                // 当前批回滚
                let _ = conn.execute_batch("ROLLBACK");
                in_tx = false;
                return Err(BatchWriterError::apply(e, committed_batches));
            }
            report.items += 1;
            if batch_start.elapsed() >= max {
                let observed = batch_start.elapsed().as_millis() as u64;
                report.max_batch_ms_observed = report.max_batch_ms_observed.max(observed);
                conn.execute_batch("COMMIT")
                    .map_err(|e| BatchWriterError::sql(e, committed_batches))?;
                in_tx = false;
                committed_batches += 1;
                report.batches = committed_batches;
            }
        }

        // 尾部批提交
        if in_tx {
            let observed = batch_start.elapsed().as_millis() as u64;
            report.max_batch_ms_observed = report.max_batch_ms_observed.max(observed);
            conn.execute_batch("COMMIT")
                .map_err(|e| BatchWriterError::sql(e, committed_batches))?;
            in_tx = false;
            committed_batches += 1;
        }
        report.batches = committed_batches;
        report.total_ms = start.elapsed().as_millis() as u64;
        Ok(report)
    }
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn writer() -> BatchWriter {
        let conn = Connection::open_in_memory().expect("内存库");
        crate::daemon::graph_store::schema::ensure_graph_schema(&conn).expect("schema");
        BatchWriter::new(conn)
    }

    /// U-07：默认上限 200 ms，可配置
    #[test]
    fn max_batch_duration_default_and_configurable() {
        let w = writer();
        assert_eq!(w.max_batch_ms(), DEFAULT_MAX_BATCH_MS);
        assert_eq!(DEFAULT_MAX_BATCH_MS, 200, "Req 4.9 默认 200ms");
        w.set_max_batch_ms(50);
        assert_eq!(w.max_batch_ms(), 50);
        w.set_max_batch_ms(0);
        assert_eq!(w.max_batch_ms(), 0);
    }

    /// 快导入合并进单批（未超时 → 1 批）
    #[test]
    fn fast_imports_coalesce_into_single_batch() {
        let w = writer();
        let report = w
            .write_batched(0..100, |tx, i| {
                tx.execute(
                    "INSERT INTO blobs (blob_hash, size, total_lines) VALUES (?1, 0, 0)",
                    params![format!("hash-{i}")],
                )?;
                Ok(())
            })
            .expect("write");
        assert_eq!(report.items, 100);
        assert_eq!(report.batches, 1, "200ms 内的 100 行合并为单批");
        assert!(report.max_batch_ms_observed <= 200);
        let count: i64 = {
            let conn = w.conn().lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM blobs", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count, 100, "分批提交不丢数据");
    }

    /// 上限调小 → 时间驱动分批（0ms 上限 = 每项一批，确定性验证）
    #[test]
    fn tiny_limit_splits_per_item() {
        let w = writer();
        w.set_max_batch_ms(0);
        let report = w
            .write_batched(0..50, |tx, i| {
                tx.execute(
                    "INSERT INTO blobs (blob_hash, size, total_lines) VALUES (?1, 0, 0)",
                    params![format!("h-{i}")],
                )?;
                Ok(())
            })
            .expect("write");
        assert_eq!(report.items, 50);
        assert_eq!(report.batches, 50, "0ms 上限 = 每项提交一批");
        let count: i64 = {
            let conn = w.conn().lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM blobs", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count, 50);
    }

    /// 中途失败：当前批回滚，历史批保留；committed_batches 报告准确
    #[test]
    fn failure_rolls_back_current_batch_keeps_committed() {
        // 0ms 上限：每项一批 → 前 59 批已提交，第 60 项失败
        let w = writer();
        w.set_max_batch_ms(0);
        let err = w
            .write_batched(0..100, |tx, i| {
                if i == 60 {
                    return Err(rusqlite::Error::InvalidParameterName("boom".into()));
                }
                tx.execute(
                    "INSERT INTO blobs (blob_hash, size, total_lines) VALUES (?1, 0, 0)",
                    params![format!("f-{i}")],
                )?;
                Ok(())
            })
            .expect_err("第 60 项必须失败");
        assert_eq!(
            err.committed_batches, 60,
            "失败前 60 批已提交（items 0..=59）"
        );
        let count: i64 = {
            let conn = w.conn().lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM blobs", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count, 60, "当前批回滚、历史批保留");

        // 200ms 默认上限：全部在单批内 → 失败回滚全部，0 批提交
        let w2 = writer();
        let err2 = w2
            .write_batched(0..100, |tx, i| {
                if i == 60 {
                    return Err(rusqlite::Error::InvalidParameterName("boom".into()));
                }
                tx.execute(
                    "INSERT INTO blobs (blob_hash, size, total_lines) VALUES (?1, 0, 0)",
                    params![format!("g-{i}")],
                )?;
                Ok(())
            })
            .expect_err("第 60 项必须失败");
        assert_eq!(err2.committed_batches, 0, "单批全回滚");
        let count2: i64 = {
            let conn = w2.conn().lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM blobs", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count2, 0);
    }

    /// 分批导入后零外键守卫仍通过（graph schema 建在 BatchWriter 连接上）
    #[test]
    fn batched_write_preserves_zero_fk_invariant() {
        let conn = Connection::open_in_memory().expect("内存库");
        crate::daemon::graph_store::schema::ensure_graph_schema(&conn).expect("schema");
        let w = BatchWriter::new(conn);
        w.write_batched(0..10, |tx, i| {
            tx.execute(
                "INSERT INTO paths (rel_path) VALUES (?1)",
                params![format!("p/{i}.py")],
            )?;
            Ok(())
        })
        .expect("write");
        {
            let conn = w.conn().lock().unwrap();
            crate::daemon::governance_store::graph_access::ensure_no_governance_foreign_keys(&conn)
                .expect("零外键不变量");
        }
    }

    /// 空输入：0 项 0 批（无空事务）
    #[test]
    fn empty_input_no_transaction() {
        let w = writer();
        let report = w
            .write_batched(std::iter::empty::<i32>(), |_, _| Ok(()))
            .expect("write");
        assert_eq!(report.items, 0);
        assert_eq!(report.batches, 0);
    }
}
