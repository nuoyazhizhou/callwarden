//! 计时开关集成测试（tasks.md 1.12 / Requirements 13.1、13.3）
//!
//! 契约（design §3.1）：
//!
//! - 开关关闭（未携带 `X-CW-Timing`、`0`、空串、其它任何值）时**零采集**：
//!   `TimingSpan::begin` 返回 `None`，响应里不出现 `timing` 也就不会有 `sql_statements`；
//! - 开关开启（`1` / `true`，大小写不敏感）时报告字段齐全：九个字段全部出现，
//!   `sql_statements` 按 SQL 指纹聚合，四个时间点非递减。
//!
//! 注：本 step 只验证「标志 → 采集器 → 报告 → JSON」这一层契约。HTTP 层接入点
//! （`http_server.rs`）不在 1.12 的 target_file 白名单内，已在 step 1.2 的 report 中
//! 登记为治理缺口；因此这里不启动真实 HTTP 服务。

use std::time::Duration;

use callwarden_core::daemon::diagnostics::timing::{
    fingerprint_sql, TimingFlag, TimingReport, TimingSpan, TIMING_ENV, TIMING_HEADER,
};
use serde::Serialize;

/// 模拟 daemon 响应：`timing` 为 `None` 时不序列化该字段
#[derive(Debug, Serialize)]
struct Response {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    timing: Option<TimingReport>,
}

/// 关闭态：只认 `1` 与 `true`，其余全部关闭（诊断开关不得被异常值意外打开）
#[test]
fn flag_is_off_for_any_non_enabling_value() {
    for value in [
        None,
        Some(""),
        Some("   "),
        Some("0"),
        Some("false"),
        Some("off"),
        Some("yes"),
        Some("2"),
    ] {
        let flag = TimingFlag::from_header_value(value);
        assert!(!flag.is_enabled(), "取值 {value:?} 必须视为关闭");
    }
    for value in [Some("1"), Some("true"), Some("TRUE"), Some(" True ")] {
        let flag = TimingFlag::from_header_value(value);
        assert!(flag.is_enabled(), "取值 {value:?} 必须视为开启");
    }
}

/// 关闭态：不创建采集器，响应里没有 `timing`，也就不会有 `sql_statements`
#[test]
fn disabled_flag_collects_nothing() {
    let flag = TimingFlag::from_header_value(None);
    assert!(TimingSpan::begin("req-off", flag).is_none(), "关闭时必须零采集");

    let body = serde_json::to_string(&Response {
        ok: true,
        timing: None,
    })
    .expect("序列化必须成功");
    assert!(!body.contains("sql_statements"), "关闭态不得出现 sql_statements: {body}");
    assert!(!body.contains("timing"), "关闭态不得出现 timing: {body}");
}

/// 开启态：九个字段齐全，SQL 按指纹聚合，时间点非递减
#[test]
fn enabled_flag_reports_all_fields() {
    let flag = TimingFlag::from_header_value(Some("1"));
    let mut span = TimingSpan::begin("req-on-1", flag).expect("开启时必须创建采集器");

    span.mark_handler_start();
    // 同一形状的语句（空白不同）必须聚到同一指纹
    span.record_sql("SELECT * FROM symbols WHERE id = ?", Duration::from_micros(120));
    span.record_sql("SELECT   *\n FROM symbols\n  WHERE id = ?", Duration::from_micros(80));
    span.record_sql("SELECT COUNT(*) FROM calls", Duration::from_micros(40));
    span.add_lock_wait(Duration::from_millis(3));
    span.set_rows_scanned_hint(2_048);
    span.mark_handler_end();
    span.mark_response_written();
    let report = span.finalize();

    assert_eq!(report.request_id, "req-on-1");
    assert!(
        report.t_recv_complete_ns <= report.t_handler_start_ns
            && report.t_handler_start_ns <= report.t_handler_end_ns
            && report.t_handler_end_ns <= report.t_response_written_ns,
        "四个时间点必须非递减: {:?}",
        (
            report.t_recv_complete_ns,
            report.t_handler_start_ns,
            report.t_handler_end_ns,
            report.t_response_written_ns
        )
    );
    assert!(report.lock_wait_ns >= 3_000_000, "锁等待必须累计");
    assert_eq!(report.rows_scanned_hint, Some(2_048));

    let statements = report
        .sql_statements
        .clone()
        .expect("开启态必须采集 sql_statements");
    assert_eq!(statements.len(), 2, "两条不同指纹，第一条聚合两次: {statements:?}");
    let aggregated = statements
        .iter()
        .find(|stat| stat.sql_fingerprint == "SELECT * FROM symbols WHERE id = ?")
        .expect("聚合后的指纹必须存在");
    assert_eq!(aggregated.count, 2);
    assert_eq!(aggregated.total_ns, 200_000);
    assert_eq!(
        report.sql_total_ns,
        statements.iter().map(|stat| stat.total_ns).sum::<u64>(),
        "sql_total_ns 必须等于各指纹累计之和"
    );

    let body = serde_json::to_value(&Response {
        ok: true,
        timing: Some(report),
    })
    .expect("序列化必须成功");
    let timing = body.get("timing").expect("开启态必须包含 timing");
    for key in [
        "request_id",
        "t_recv_complete_ns",
        "t_handler_start_ns",
        "t_handler_end_ns",
        "t_response_written_ns",
        "lock_wait_ns",
        "sql_total_ns",
        "sql_statements",
        "rows_scanned_hint",
    ] {
        assert!(timing.get(key).is_some(), "报告缺少字段 {key}: {timing}");
    }
    assert!(
        timing["sql_statements"].is_array(),
        "sql_statements 必须是数组: {timing}"
    );
}

/// 未标记任何时间点时，报告仍然字段齐全且时间点非递减（回落而非倒挂）
#[test]
fn unmarked_span_falls_back_monotonically() {
    let flag = TimingFlag::from_header_value(Some("true"));
    let span = TimingSpan::begin("req-bare", flag).expect("开启时必须创建采集器");
    let report = span.finalize();
    assert_eq!(report.request_id, "req-bare");
    assert_eq!(report.t_recv_complete_ns, report.t_handler_start_ns);
    assert_eq!(report.t_handler_start_ns, report.t_handler_end_ns);
    assert_eq!(report.t_handler_end_ns, report.t_response_written_ns);
    assert_eq!(report.sql_statements, Some(Vec::new()));
    assert_eq!(report.sql_total_ns, 0);
    assert_eq!(report.rows_scanned_hint, None);
}

/// SQL 指纹：空白折叠、去首尾、超长截断到 160 字符
#[test]
fn sql_fingerprint_is_stable_and_bounded() {
    assert_eq!(
        fingerprint_sql("  SELECT  *\n\tFROM   symbols  "),
        "SELECT * FROM symbols"
    );
    let long = "SELECT ".to_string() + &"a".repeat(400);
    let fingerprint = fingerprint_sql(&long);
    assert_eq!(fingerprint.chars().count(), 160, "必须截断到 160 字符");
    assert!(fingerprint.starts_with("SELECT aaaa"));
    // 大小写不做归一：指纹只做形状聚合，不引入语义判断
    assert_ne!(fingerprint_sql("SELECT 1"), fingerprint_sql("select 1"));
}

/// 请求头与环境变量名是客户端对齐契约，不得随手改名
#[test]
fn header_and_env_names_are_fixed() {
    assert_eq!(TIMING_HEADER, "x-cw-timing");
    assert_eq!(TIMING_ENV, "CW_TIMING");
}
