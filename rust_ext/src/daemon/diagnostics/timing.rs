//! daemon 计时诊断——命令耗时四段拆分与 `TimingReport`（tasks.md 1.2）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §3.1
//! （四段拆分表 + `TimingReport` 结构）、§3 组件 7（`Diagnostics.with_timing`）；
//! Requirements 13.1（S1–S4 四段可测）、13.3（诊断标志关闭时不采集 `sql_statements`）。
//!
//! 核心职责：
//! - 识别诊断标志：请求头 `X-CW-Timing: 1`（客户端把 `CW_TIMING=1` 转成该请求头，
//!   转换由 Python 薄客户端负责，见 tasks.md 1.3；daemon 侧只认请求头）
//! - 采集 S2/S3/S4 相关的四个时间点（S1 由客户端采集，本模块不参与）
//! - 按 SQL 指纹聚合 `sql_statements`（次数 + 累计纳秒）
//! - 产出 design §3.1 的 `TimingReport`
//!
//! 关闭语义（Req 13.3）：标志关闭时 [`TimingSpan::begin`] 返回 `None`，
//! 调用方因此根本拿不到采集器，`sql_statements` 不可能被收集，
//! 正常请求也不会多付指纹格式化的开销。
//!
//! 实现边界（本 step 的 scope）：HTTP 层接线需要 `http_server.rs` 的
//! 「请求体读完 / handler 入口 / handler 出口 / 响应写出」四个锚点，以及
//! `db_conn.rs` 里 rusqlite `profile` 回调的累加点；这两处都不在本 step 冻结的
//! `allowed_edit_scope` 内，已在 `task.report` 登记为 scope 缺口。
//! [`TimingSpan`] 就是后续接线的唯一注入点（`with_timing(request, handler)`
//! 只需在其首尾调用本模块的 `mark_*`）。
//!
//! 时间口径：四个时间点均为 **Unix epoch 纳秒**（墙钟），因为 design §3.1 要求
//! 与客户端时间戳相减得到 S2；进程内单调时钟（`Instant`）只用于计算本模块内部的
//! 差值（`lock_wait_ns` 等），避免墙钟回拨造成负时长。

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 诊断请求头名（design §3.1，HTTP 头大小写不敏感，axum 侧按小写取值）
pub const TIMING_HEADER: &str = "x-cw-timing";

/// 客户端环境变量名（由客户端转成请求头，daemon 侧不直接读取，仅作文档与日志对齐用）
pub const TIMING_ENV: &str = "CW_TIMING";

/// SQL 指纹最大字符数：超出截断，避免单条超长语句把报告撑大
const SQL_FINGERPRINT_MAX_LEN: usize = 160;

// ============================================
// 标志解析
// ============================================

/// 诊断标志（`X-CW-Timing`）的解析结果
///
/// 只认 `1` 与 `true`（大小写不敏感）为开启；缺失、空串、`0`、`false`
/// 及其他取值一律视为关闭——诊断开关不得因为异常取值而意外打开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimingFlag(bool);

impl TimingFlag {
    /// 从请求头取值解析；`None` 表示请求未携带该头
    pub fn from_header_value(value: Option<&str>) -> Self {
        let enabled = match value {
            Some(raw) => {
                let trimmed = raw.trim();
                trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
            }
            None => false,
        };
        Self(enabled)
    }

    /// 标志是否开启
    pub fn is_enabled(&self) -> bool {
        self.0
    }
}

// ============================================
// TimingReport
// ============================================

/// 单条 SQL 指纹的聚合统计（design §3.1 `sql_statements` 元素）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SqlStatementStat {
    /// 归一化后的 SQL 指纹（空白折叠 + 超长截断）
    pub sql_fingerprint: String,
    /// 执行次数
    pub count: u64,
    /// 累计纳秒
    pub total_ns: u64,
}

/// daemon 侧计时报告（design §3.1，字段顺序与设计一致）
///
/// `sql_statements` 为 `None` 表示「标志关闭、未采集」（Req 13.3）；
/// `Some(vec)` 表示已采集（可为空列表）。该字段始终出现在 JSON 中
/// （未采集时为 `null`），以保证开启时字段齐全且两种状态可区分。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimingReport {
    /// 请求标识（JSON-RPC 请求 id 或 HTTP 请求 id）
    pub request_id: String,
    /// daemon 收到完整请求体的时间点（epoch 纳秒）
    pub t_recv_complete_ns: u64,
    /// handler 开始执行业务逻辑的时间点（epoch 纳秒）
    pub t_handler_start_ns: u64,
    /// handler 返回的时间点（epoch 纳秒）
    pub t_handler_end_ns: u64,
    /// 响应写完的时间点（epoch 纳秒）
    pub t_response_written_ns: u64,
    /// 等待 SQLite 写锁或进程内互斥锁的累计纳秒
    pub lock_wait_ns: u64,
    /// SQL 时间合计（rusqlite `profile` 回调累加）
    pub sql_total_ns: u64,
    /// SQL 指纹聚合；`None` = 标志关闭未采集
    pub sql_statements: Option<Vec<SqlStatementStat>>,
    /// 扫描行数提示（EXPLAIN QUERY PLAN / stmt_status），不可得时为 `None`
    pub rows_scanned_hint: Option<u64>,
}

// ============================================
// TimingSpan：一次请求的采集器
// ============================================

/// 一次请求的时间线采集器
///
/// 只能通过 [`TimingSpan::begin`] 创建，且标志关闭时返回 `None`——
/// 这是「关闭即零采集」的结构性保证，而不是靠调用方自觉判断。
#[derive(Debug)]
pub struct TimingSpan {
    /// 请求标识
    request_id: String,
    /// 收到完整请求体的单调时刻（用于内部差值）
    t_recv_complete: Instant,
    /// 收到完整请求体的墙钟纳秒
    t_recv_complete_wall_ns: u64,
    /// handler 开始（单调时刻 + 墙钟纳秒）
    handler_start: Option<(Instant, u64)>,
    /// handler 结束（单调时刻 + 墙钟纳秒）
    handler_end: Option<(Instant, u64)>,
    /// 响应写出（单调时刻 + 墙钟纳秒）
    response_written: Option<(Instant, u64)>,
    /// 锁等待累计纳秒
    lock_wait_ns: u64,
    /// SQL 指纹 → (次数, 累计纳秒)；BTreeMap 保证输出顺序稳定
    sql_stats: BTreeMap<String, (u64, u64)>,
    /// SQL 累计纳秒
    sql_total_ns: u64,
    /// 扫描行数提示
    rows_scanned_hint: Option<u64>,
}

impl TimingSpan {
    /// 按标志开启采集；标志关闭返回 `None`（Req 13.3：关闭时不采集 `sql_statements`）
    pub fn begin(request_id: impl Into<String>, flag: TimingFlag) -> Option<Self> {
        if !flag.is_enabled() {
            return None;
        }
        let now_wall = SystemTime::now();
        Some(Self {
            request_id: request_id.into(),
            t_recv_complete: Instant::now(),
            t_recv_complete_wall_ns: wall_ns(now_wall),
            handler_start: None,
            handler_end: None,
            response_written: None,
            lock_wait_ns: 0,
            sql_stats: BTreeMap::new(),
            sql_total_ns: 0,
            rows_scanned_hint: None,
        })
    }

    /// 标记 handler 开始执行业务逻辑（S3/S4 分界）
    pub fn mark_handler_start(&mut self) {
        self.handler_start = Some((Instant::now(), wall_ns(SystemTime::now())));
    }

    /// 标记 handler 返回（S4 终点）
    pub fn mark_handler_end(&mut self) {
        self.handler_end = Some((Instant::now(), wall_ns(SystemTime::now())));
    }

    /// 标记响应写完（S2 后半段的 daemon 侧终点）
    pub fn mark_response_written(&mut self) {
        self.response_written = Some((Instant::now(), wall_ns(SystemTime::now())));
    }

    /// 累加一次锁等待时长
    pub fn add_lock_wait(&mut self, waited: Duration) {
        self.lock_wait_ns = self.lock_wait_ns.saturating_add(duration_ns(waited));
    }

    /// 记录一次 SQL 执行（按指纹聚合）
    pub fn record_sql(&mut self, sql: &str, elapsed: Duration) {
        self.record_sql_ns(sql, duration_ns(elapsed));
    }

    /// 记录一次 SQL 执行（纳秒口径，便于直接接 rusqlite `profile` 回调）
    pub fn record_sql_ns(&mut self, sql: &str, elapsed_ns: u64) {
        let fingerprint = fingerprint_sql(sql);
        let entry = self.sql_stats.entry(fingerprint).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = entry.1.saturating_add(elapsed_ns);
        self.sql_total_ns = self.sql_total_ns.saturating_add(elapsed_ns);
    }

    /// 记录扫描行数提示（可选指标）
    pub fn set_rows_scanned_hint(&mut self, rows: u64) {
        self.rows_scanned_hint = Some(rows);
    }

    /// 请求标识
    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    /// 已采集的 SQL 指纹数量
    pub fn sql_statement_count(&self) -> usize {
        self.sql_stats.len()
    }

    /// 收尾产出报告
    ///
    /// 未标记的时间点回落到上一个已知点（保证四个时间点非递减），
    /// 这样即使接线时漏掉某个锚点，报告也不会出现负时长。
    pub fn finalize(self) -> TimingReport {
        let recv_wall = self.t_recv_complete_wall_ns;
        let handler_start = self
            .handler_start
            .unwrap_or((self.t_recv_complete, recv_wall));
        let handler_end = self.handler_end.unwrap_or(handler_start);
        let response_written = self.response_written.unwrap_or(handler_end);

        // 四个时间点的墙钟纳秒做单调修正（墙钟回拨时不倒挂）
        let t_handler_start_ns = handler_start.1.max(recv_wall);
        let t_handler_end_ns = handler_end.1.max(t_handler_start_ns);
        let t_response_written_ns = response_written.1.max(t_handler_end_ns);

        let sql_statements = Some(
            self.sql_stats
                .into_iter()
                .map(|(sql_fingerprint, (count, total_ns))| SqlStatementStat {
                    sql_fingerprint,
                    count,
                    total_ns,
                })
                .collect(),
        );

        TimingReport {
            request_id: self.request_id,
            t_recv_complete_ns: recv_wall,
            t_handler_start_ns,
            t_handler_end_ns,
            t_response_written_ns,
            lock_wait_ns: self.lock_wait_ns,
            sql_total_ns: self.sql_total_ns,
            sql_statements,
            rows_scanned_hint: self.rows_scanned_hint,
        }
    }
}

// ============================================
// 工具函数
// ============================================

/// SQL 指纹：空白折叠为单空格并去首尾，超过 [`SQL_FINGERPRINT_MAX_LEN`] 字符截断
///
/// 只做「同一形状的语句聚成一类」这一件事：不解析 SQL、不改大小写，
/// 避免指纹本身引入语义判断错误。
pub fn fingerprint_sql(sql: &str) -> String {
    let mut out = String::with_capacity(SQL_FINGERPRINT_MAX_LEN);
    let mut pending_space = false;
    let mut chars = 0usize;
    for ch in sql.chars() {
        if ch.is_whitespace() {
            // 首个非空白字符之前的空白直接丢弃，内部连续空白折叠为一个空格
            if chars > 0 {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            out.push(' ');
            chars += 1;
            pending_space = false;
            if chars >= SQL_FINGERPRINT_MAX_LEN {
                break;
            }
        }
        out.push(ch);
        chars += 1;
        if chars >= SQL_FINGERPRINT_MAX_LEN {
            break;
        }
    }
    out
}

/// 墙钟时间转 Unix epoch 纳秒（早于 1970 的异常时钟按 0 处理）
fn wall_ns(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .min(u64::MAX as u128) as u64
}

/// `Duration` 转纳秒（饱和，避免溢出回绕）
fn duration_ns(d: Duration) -> u64 {
    d.as_nanos().min(u64::MAX as u128) as u64
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    /// 标志解析：只认 `1` / `true`，其余一律关闭
    #[test]
    fn timing_flag_parses_only_explicit_enable() {
        assert!(TimingFlag::from_header_value(Some("1")).is_enabled());
        assert!(TimingFlag::from_header_value(Some(" 1 ")).is_enabled());
        assert!(TimingFlag::from_header_value(Some("true")).is_enabled());
        assert!(TimingFlag::from_header_value(Some("TRUE")).is_enabled());

        assert!(!TimingFlag::from_header_value(None).is_enabled());
        assert!(!TimingFlag::from_header_value(Some("")).is_enabled());
        assert!(!TimingFlag::from_header_value(Some("0")).is_enabled());
        assert!(!TimingFlag::from_header_value(Some("false")).is_enabled());
        assert!(!TimingFlag::from_header_value(Some("yes")).is_enabled());
    }

    /// 标志关闭时拿不到采集器——关闭即零采集（Req 13.3）
    #[test]
    fn span_absent_when_flag_off() {
        let flag = TimingFlag::from_header_value(None);
        assert!(TimingSpan::begin("req-off", flag).is_none());
    }

    /// 开启时四个时间点齐全且非递减，SQL 聚合按指纹累计
    #[test]
    fn report_fields_complete_and_monotonic() {
        let flag = TimingFlag::from_header_value(Some("1"));
        let mut span = TimingSpan::begin("req-1", flag).expect("标志开启必须能创建采集器");

        span.mark_handler_start();
        span.record_sql("SELECT 1", Duration::from_nanos(1_000));
        span.record_sql("SELECT   1", Duration::from_nanos(2_000));
        span.record_sql("SELECT count(*) FROM symbols", Duration::from_nanos(500));
        span.add_lock_wait(Duration::from_nanos(700));
        span.mark_handler_end();
        span.mark_response_written();

        let report = span.finalize();
        assert_eq!(report.request_id, "req-1");
        assert!(report.t_recv_complete_ns <= report.t_handler_start_ns);
        assert!(report.t_handler_start_ns <= report.t_handler_end_ns);
        assert!(report.t_handler_end_ns <= report.t_response_written_ns);
        assert_eq!(report.lock_wait_ns, 700);
        assert_eq!(report.sql_total_ns, 3_500);

        let stats = report
            .sql_statements
            .expect("开启时必须采集 sql_statements");
        // 空白差异归一化为同一指纹，「SELECT 1」两处合并
        assert_eq!(stats.len(), 2);
        assert_eq!(stats[0].sql_fingerprint, "SELECT 1");
        assert_eq!(stats[0].count, 2);
        assert_eq!(stats[0].total_ns, 3_000);
        assert_eq!(stats[1].sql_fingerprint, "SELECT count(*) FROM symbols");
        assert_eq!(stats[1].count, 1);
    }

    /// 关闭时报告不含采集结果：`sql_statements` 序列化为 null 而非缺失
    #[test]
    fn report_serializes_null_sql_statements_when_not_collected() {
        let report = TimingReport {
            request_id: "req-2".to_string(),
            t_recv_complete_ns: 10,
            t_handler_start_ns: 20,
            t_handler_end_ns: 30,
            t_response_written_ns: 40,
            lock_wait_ns: 0,
            sql_total_ns: 0,
            sql_statements: None,
            rows_scanned_hint: None,
        };
        let json = serde_json::to_value(&report).expect("TimingReport 必须可序列化");
        assert!(json.get("sql_statements").is_some(), "字段必须存在");
        assert!(json["sql_statements"].is_null());
        // design §3.1 的九个字段齐全
        for field in [
            "request_id",
            "t_recv_complete_ns",
            "t_handler_start_ns",
            "t_handler_end_ns",
            "t_response_written_ns",
            "lock_wait_ns",
            "sql_total_ns",
            "rows_scanned_hint",
        ] {
            assert!(json.get(field).is_some(), "缺少字段 {field}");
        }
    }

    /// 未标记的时间点回落到上一已知点，不产生倒挂
    #[test]
    fn finalize_falls_back_to_previous_known_point() {
        let span = TimingSpan::begin("req-3", TimingFlag::from_header_value(Some("1")))
            .expect("标志开启必须能创建采集器");
        let report = span.finalize();
        assert_eq!(report.t_recv_complete_ns, report.t_handler_start_ns);
        assert_eq!(report.t_handler_start_ns, report.t_handler_end_ns);
        assert_eq!(report.t_handler_end_ns, report.t_response_written_ns);
        assert!(report.t_recv_complete_ns > 0);
    }

    /// 指纹：空白折叠 + 超长截断
    #[test]
    fn fingerprint_collapses_whitespace_and_truncates() {
        assert_eq!(fingerprint_sql("  SELECT\n\t1  "), "SELECT 1");
        assert_eq!(fingerprint_sql("SELECT 1"), "SELECT 1");
        let long = "S".repeat(SQL_FINGERPRINT_MAX_LEN + 40);
        let fp = fingerprint_sql(&long);
        assert_eq!(fp.chars().count(), SQL_FINGERPRINT_MAX_LEN);
    }
}
