//! CG-D2：`CW_CODEGRAPH_SOURCE` 灰度开关（`codegraph-cutover-plan.md` §5 D 组 / §9 决策 5）。
//!
//! ## 口径
//!
//! - `CW_CODEGRAPH_SOURCE=legacy|graph`，**默认 `legacy`**；
//! - `CW_CODEGRAPH_SOURCE_COMMANDS`：命令级白名单（逗号分隔）。未设置/空 = 全部已接入命令；
//! - `CW_CODEGRAPH_SOURCE_WORKSPACES`：workspace 级灰度（`workspace_instance_id` 逗号分隔，
//!   大小写敏感）。未设置/空 = 全部 workspace；
//! - `CW_CODEGRAPH_GRAPH_DB`：`graph.db` 路径覆盖；未设置 = `<codegraph 单库目录>/graph.db`
//!   （即 `~/.callwarden/graph.db`，受 `CALLWARDEN_HOME` 影响）。
//!
//! ## fail-closed 规则
//!
//! 1. `CW_CODEGRAPH_SOURCE` 取值非法 → `legacy` + `invalid_reason`（不静默当 graph）；
//! 2. 白名单含未接入 graph 的命令（如 `callers`）→ 整体 `legacy` + `invalid_reason`，
//!    避免"以为灰度了、实际没切"；
//! 3. 命令不在 [`GRAPH_CAPABLE_COMMANDS`] → `legacy`；
//! 4. 配置了 workspace 白名单但请求没有 `workspace_instance_id` → `legacy`；
//! 5. `graph.db` 不存在 → `legacy`（[`resolve_graph_db_for`] 返回 `None`），服务不中断。
//!
//! ## 不变式
//!
//! - 解析只读环境变量与文件系统元数据，**不打开、不写任何库文件**；
//! - 切回 legacy 只改解析结果，不重建库（§8「回滚=改开关」）；
//! - 观测面：[`status_json`]（由 `query.status` 返回 `codegraph_source` 字段）；
//! - 回退事件（G-D3-4）：仅当显式配置 `CW_CODEGRAPH_SOURCE=graph` 且实际决策回落 legacy
//!   （含 `graph.db` 缺失）时，向 `<data_root>/telemetry/codegraph_rollback_events.jsonl`
//!   追加一行事件；[`aggregate_daily`] 提供 `day → reason → 次数` 的只读聚合，
//!   用于观察期判定「零回退」。

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{json, Value};

/// 灰度总开关环境变量。
pub const ENV_SOURCE: &str = "CW_CODEGRAPH_SOURCE";
/// 命令级白名单环境变量。
pub const ENV_COMMANDS: &str = "CW_CODEGRAPH_SOURCE_COMMANDS";
/// workspace 级灰度环境变量。
pub const ENV_WORKSPACES: &str = "CW_CODEGRAPH_SOURCE_WORKSPACES";
/// `graph.db` 路径覆盖环境变量。
pub const ENV_GRAPH_DB: &str = "CW_CODEGRAPH_GRAPH_DB";

/// 回退事件文件名（位于 `<data_root>/telemetry/` 下）。
pub const ROLLBACK_TELEMETRY_FILE: &str = "codegraph_rollback_events.jsonl";

/// 串行化 telemetry 追加，避免并发请求的事件行交错。
static ROLLBACK_LOCK: Mutex<()> = Mutex::new(());

/// 已接入 graph 读路径的命令（与 §5 A/C 组 live 交付一致）。
///
/// - `symbol` / `file`：CG-A1 `query.file` + CG-C1 正文/符号正文；
/// - `search`：CG-C2 `sql_fallback_search_symbols`；
/// - `stats`：CG-A3 `query.status` / `query.metrics_summary` 的 `file_count`。
pub const GRAPH_CAPABLE_COMMANDS: &[&str] = &["symbol", "file", "search", "stats"];

/// §9 决策 5 灰度顺序（只读展示，供观测；未接入命令在放量前必须先由实现卡落地）。
pub const GRAY_LEVELS: &[&[&str]] = &[
    &["symbol", "file"],
    &["callers", "callees"],
    &["impact", "evolution", "tests"],
    &["search", "stats"],
];

/// 生效数据源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodegraphSource {
    /// 旧库（`callwarden.db`），默认值。
    Legacy,
    /// K 层图库（`graph.db`）。
    Graph,
}

impl CodegraphSource {
    /// 稳定字符串表示（观测面/测试共用）。
    pub fn as_str(self) -> &'static str {
        match self {
            CodegraphSource::Legacy => "legacy",
            CodegraphSource::Graph => "graph",
        }
    }
}

/// 一次解析的生效决策。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceDecision {
    /// 生效数据源。
    pub source: CodegraphSource,
    /// 稳定原因码（`source_legacy` / `command_not_graph_capable:<cmd>` / `graph` 等）。
    pub reason: String,
}

impl SourceDecision {
    /// 是否允许走 graph 读路径。
    pub fn use_graph(&self) -> bool {
        self.source == CodegraphSource::Graph
    }
}

fn legacy(reason: impl Into<String>) -> SourceDecision {
    SourceDecision {
        source: CodegraphSource::Legacy,
        reason: reason.into(),
    }
}

/// 解析逗号分隔的命令白名单（trim + 小写；空集合视为未设置）。
fn parse_commands(raw: Option<&str>) -> Option<BTreeSet<String>> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let set: BTreeSet<String> = raw
        .split(',')
        .map(|item| item.trim().to_ascii_lowercase())
        .filter(|item| !item.is_empty())
        .collect();
    if set.is_empty() {
        None
    } else {
        Some(set)
    }
}

/// 解析逗号分隔的 workspace 灰度名单（trim，保留大小写；空集合视为未设置）。
fn parse_workspaces(raw: Option<&str>) -> Option<BTreeSet<String>> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let set: BTreeSet<String> = raw
        .split(',')
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect();
    if set.is_empty() {
        None
    } else {
        Some(set)
    }
}

/// 灰度开关配置（解析结果，可在测试中直接构造）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSpec {
    source: CodegraphSource,
    commands: Option<BTreeSet<String>>,
    workspaces: Option<BTreeSet<String>>,
    /// 配置非法原因（非空时 `source` 已降级为 `legacy`）。
    invalid: Option<String>,
    /// 原始 `CW_CODEGRAPH_SOURCE` 文本（观测面展示，便于发现配置漂移）。
    configured_source: Option<String>,
}

impl SourceSpec {
    /// 从显式值构造（测试与 [`SourceSpec::from_env`] 共用）。
    pub fn from_values(
        source: Option<&str>,
        commands: Option<&str>,
        workspaces: Option<&str>,
    ) -> Self {
        let configured = source.map(|value| value.trim().to_string());
        let mut invalid: Option<String> = None;
        let parsed_source = match configured.as_deref() {
            None | Some("") => CodegraphSource::Legacy,
            Some(value) if value.eq_ignore_ascii_case("legacy") => CodegraphSource::Legacy,
            Some(value) if value.eq_ignore_ascii_case("graph") => CodegraphSource::Graph,
            Some(value) => {
                invalid = Some(format!("invalid_value:{ENV_SOURCE}={value}"));
                CodegraphSource::Legacy
            }
        };
        let commands = parse_commands(commands);
        if let Some(set) = &commands {
            if let Some(bad) = set
                .iter()
                .find(|item| !GRAPH_CAPABLE_COMMANDS.contains(&item.as_str()))
            {
                invalid = Some(format!("unsupported_command:{bad}"));
            }
        }
        let workspaces = parse_workspaces(workspaces);
        let source = if invalid.is_some() {
            CodegraphSource::Legacy
        } else {
            parsed_source
        };
        Self {
            source,
            commands,
            workspaces,
            invalid,
            configured_source: configured.filter(|value| !value.is_empty()),
        }
    }

    /// 从环境变量构造（每次调用重新读取，切回 legacy 无需重建库）。
    pub fn from_env() -> Self {
        let source = std::env::var(ENV_SOURCE).ok();
        let commands = std::env::var(ENV_COMMANDS).ok();
        let workspaces = std::env::var(ENV_WORKSPACES).ok();
        Self::from_values(
            source.as_deref(),
            commands.as_deref(),
            workspaces.as_deref(),
        )
    }

    /// 解析某个命令 + workspace 的生效数据源（fail-closed，规则见模块文档）。
    pub fn resolve(&self, command: &str, workspace_instance_id: Option<&str>) -> SourceDecision {
        if let Some(invalid) = &self.invalid {
            return legacy(format!("invalid_config:{invalid}"));
        }
        if self.source == CodegraphSource::Legacy {
            return legacy("source_legacy");
        }
        let command = command.trim().to_ascii_lowercase();
        if command.is_empty() {
            return legacy("command_missing");
        }
        if !GRAPH_CAPABLE_COMMANDS.contains(&command.as_str()) {
            return legacy(format!("command_not_graph_capable:{command}"));
        }
        if let Some(set) = &self.commands {
            if !set.contains(&command) {
                return legacy(format!("command_not_in_allowlist:{command}"));
            }
        }
        if let Some(set) = &self.workspaces {
            match workspace_instance_id.map(str::trim) {
                None | Some("") => return legacy("workspace_required_by_allowlist"),
                Some(ws) if !set.contains(ws) => {
                    return legacy(format!("workspace_not_in_allowlist:{ws}"))
                }
                Some(_) => {}
            }
        }
        SourceDecision {
            source: CodegraphSource::Graph,
            reason: "graph".to_string(),
        }
    }

    /// 观测面：开关原文、解析结果、导通命令、灰度顺序与 graph.db 状态。
    pub fn status_json(&self) -> Value {
        let graph_path = graph_db_path();
        json!({
            "source": self.source.as_str(),
            "configured_source": self.configured_source,
            "command_allowlist": self.commands.as_ref().map(|set| set.iter().cloned().collect::<Vec<_>>()),
            "workspace_allowlist": self.workspaces.as_ref().map(|set| set.iter().cloned().collect::<Vec<_>>()),
            "invalid_reason": self.invalid,
            "graph_capable_commands": GRAPH_CAPABLE_COMMANDS,
            "gray_levels": GRAY_LEVELS,
            "graph_db_path": graph_path.as_ref().map(|p| p.to_string_lossy().to_string()),
            "graph_db_exists": graph_path.as_ref().map(|p| p.is_file()).unwrap_or(false),
        })
    }
}

/// 解析 `graph.db` 路径：环境变量覆盖优先，否则同目录 `graph.db`。
///
/// 纯函数版本（[`graph_db_path`] 供测试注入）。未设置时回退
/// `default_codegraph_db_path().parent()/graph.db`（`~/.callwarden/graph.db`）。
pub fn graph_db_path_from(override_value: Option<&str>, legacy_db_path: &Path) -> Option<PathBuf> {
    if let Some(value) = override_value.map(str::trim).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(value));
    }
    legacy_db_path
        .parent()
        .map(|parent| parent.join("graph.db"))
        .filter(|path| !path.as_os_str().is_empty())
}

/// 当前进程视角的 `graph.db` 路径（`CW_CODEGRAPH_GRAPH_DB` > 同目录 `graph.db`）。
pub fn graph_db_path() -> Option<PathBuf> {
    let override_value = std::env::var(ENV_GRAPH_DB).ok();
    let legacy = crate::daemon::config::default_codegraph_db_path();
    graph_db_path_from(override_value.as_deref(), &legacy)
}

/// 以环境变量配置解析生效数据源。
pub fn resolve(command: &str, workspace_instance_id: Option<&str>) -> SourceDecision {
    SourceSpec::from_env().resolve(command, workspace_instance_id)
}

/// 命令所属灰度级（[`GRAY_LEVELS`] 的 1-based 序号；未收录返回 `None`）。
pub fn gray_level_for(command: &str) -> Option<usize> {
    let command = command.trim().to_ascii_lowercase();
    GRAY_LEVELS
        .iter()
        .position(|level| level.contains(&command.as_str()))
        .map(|index| index + 1)
}

/// 是否启用回退事件采集：仅当显式配置值等于 `graph`。
///
/// 默认 `legacy` 期不采集，避免把「尚未灰度」误计为「回退」。
fn observes_rollbacks(spec: &SourceSpec) -> bool {
    spec.configured_source
        .as_deref()
        .map(|value| value.trim().eq_ignore_ascii_case("graph"))
        .unwrap_or(false)
}

/// 记录时刻 `graph.db` 是否存在（只 `stat`，不打开文件）。
fn graph_db_exists_now() -> bool {
    graph_db_path().map(|path| path.is_file()).unwrap_or(false)
}

/// 回退事件文件路径：`<data_root>/telemetry/codegraph_rollback_events.jsonl`。
///
/// `cfg(test)` 下改写为系统临时目录，避免测试污染真实数据根。
pub fn rollback_telemetry_path() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir()
            .join("callwarden-test-telemetry")
            .join(ROLLBACK_TELEMETRY_FILE);
    }
    super::data_root::default_data_root()
        .join("telemetry")
        .join(ROLLBACK_TELEMETRY_FILE)
}

/// 决策终点统一采集入口（使用默认 telemetry 路径）。
fn note_decision(
    spec: &SourceSpec,
    command: &str,
    workspace_instance_id: Option<&str>,
    decision: &SourceDecision,
    graph_db_exists: bool,
) {
    note_decision_with(
        spec,
        command,
        workspace_instance_id,
        decision,
        graph_db_exists,
        &rollback_telemetry_path(),
    );
}

/// 决策终点统一采集入口（`telemetry` 可注入，便于单测隔离真实目录）。
///
/// 判定规则：
/// - 未显式配置 `graph` → 不采集（默认 legacy 期零噪声）；
/// - 决策回落 legacy → 以 `decision.reason` 记录；
/// - 决策为 graph 但 `graph.db` 缺失 → 以 `graph_db_missing` 记录（调用方实际回落）；
/// - 决策为 graph 且库存在 → 非回退，不记录。
fn note_decision_with(
    spec: &SourceSpec,
    command: &str,
    workspace_instance_id: Option<&str>,
    decision: &SourceDecision,
    graph_db_exists: bool,
    telemetry: &Path,
) {
    if !observes_rollbacks(spec) {
        return;
    }
    let reason = match (decision.use_graph(), graph_db_exists) {
        (false, _) => decision.reason.as_str(),
        (true, false) => "graph_db_missing",
        (true, true) => return,
    };
    record_rollback(
        spec,
        command,
        workspace_instance_id,
        reason,
        graph_db_exists,
        telemetry,
    );
}

/// 追加一条回退事件（best-effort；任何 IO/序列化失败静默降级）。
fn record_rollback(
    spec: &SourceSpec,
    command: &str,
    workspace_instance_id: Option<&str>,
    reason: &str,
    graph_db_exists: bool,
    telemetry: &Path,
) {
    if let Some(parent) = telemetry.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    let ts = super::data_root::now_unix_secs();
    let event = json!({
        "ts": ts,
        "day": day_string(ts),
        "pid": std::process::id(),
        "event": "codegraph_rollback",
        "command": command,
        "workspace_instance_id": workspace_instance_id,
        "gray_level": gray_level_for(command),
        "reason": reason,
        "configured_source": spec.configured_source,
        "graph_db_exists": graph_db_exists,
    });
    let Ok(line) = serde_json::to_string(&event) else {
        return;
    };
    let _guard = ROLLBACK_LOCK.lock();
    if let Ok(mut fh) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(telemetry)
    {
        let _ = writeln!(fh, "{line}");
    }
}

/// Unix 秒 → `YYYY-MM-DD`（UTC）。
pub fn day_string(unix_secs: i64) -> String {
    let (year, month, day) = civil_from_days(unix_secs.div_euclid(86_400));
    format!("{year:04}-{month:02}-{day:02}")
}

/// Howard Hinnant civil-from-days：自 1970-01-01 起的天数 → (年, 月, 日)。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// 只读聚合回退事件：`day → reason → 次数`。
///
/// 用于观察期判定「零回退」：文件不存在或损坏行被跳过；合法行按 `day` 分组。
pub fn aggregate_daily(
    path: &Path,
) -> std::collections::BTreeMap<String, std::collections::BTreeMap<String, usize>> {
    let mut out: std::collections::BTreeMap<String, std::collections::BTreeMap<String, usize>> =
        std::collections::BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return out;
    };
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let day = value
            .get("day")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| value.get("ts").and_then(Value::as_i64).map(day_string));
        let Some(day) = day else {
            continue;
        };
        let reason = value
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        *out.entry(day).or_default().entry(reason).or_insert(0usize) += 1;
    }
    out
}

/// 同一灰度级内多个命令名任一命中即放行（`symbol`/`file` 同属第 1 级）。
///
/// 用于只暴露一个 RPC、但语义覆盖同级的读点（如 `query.file`）。
/// 仅在「全部命令都未命中」时记一条回退事件（取首个未命中命令），
/// 避免同级多命令中单命令未命中造成假回退。
pub fn level_allows(commands: &[&str], workspace_instance_id: Option<&str>) -> bool {
    let spec = SourceSpec::from_env();
    let observing = observes_rollbacks(&spec);
    let mut fallback: Option<(&str, SourceDecision)> = None;
    for command in commands {
        let decision = spec.resolve(command, workspace_instance_id);
        if decision.use_graph() {
            if observing && !graph_db_exists_now() {
                note_decision(&spec, command, workspace_instance_id, &decision, false);
            }
            return true;
        }
        if fallback.is_none() {
            fallback = Some((command, decision));
        }
    }
    if let Some((command, decision)) = fallback {
        let exists = observing && graph_db_exists_now();
        note_decision(&spec, command, workspace_instance_id, &decision, exists);
    }
    false
}

/// 命令级 graph 库路径：仅当决策为 graph 且 `graph.db` 存在时返回。
///
/// 返回 `None` 表示调用方**必须**走 legacy 路径（默认态、灰度未命中、
/// 配置非法或图库缺失），服务不中断；回落时（且显式配置 `graph`）记回退事件。
pub fn resolve_graph_db_for(command: &str, workspace_instance_id: Option<&str>) -> Option<PathBuf> {
    let spec = SourceSpec::from_env();
    let decision = spec.resolve(command, workspace_instance_id);
    if !decision.use_graph() {
        note_decision(&spec, command, workspace_instance_id, &decision, false);
        return None;
    }
    let path = graph_db_path();
    let exists = path.as_ref().map(|p| p.is_file()).unwrap_or(false);
    if !exists {
        note_decision(&spec, command, workspace_instance_id, &decision, false);
        return None;
    }
    path
}

/// 观测面 JSON（`query.status` 的 `codegraph_source` 字段）。
pub fn status_json() -> Value {
    SourceSpec::from_env().status_json()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(source: &str, commands: Option<&str>, workspaces: Option<&str>) -> SourceSpec {
        SourceSpec::from_values(Some(source), commands, workspaces)
    }

    #[test]
    fn default_is_legacy() {
        let s = SourceSpec::from_values(None, None, None);
        assert_eq!(s.source, CodegraphSource::Legacy);
        let d = s.resolve("symbol", Some("ws-1"));
        assert_eq!(d.source, CodegraphSource::Legacy);
        assert_eq!(d.reason, "source_legacy");
        assert!(!d.use_graph());
    }

    #[test]
    fn graph_without_allowlists_enables_known_commands() {
        let s = spec("graph", None, None);
        for command in GRAPH_CAPABLE_COMMANDS {
            let d = s.resolve(command, Some("ws-1"));
            assert!(d.use_graph(), "{command} 应走 graph，实际 {}", d.reason);
            assert_eq!(d.reason, "graph");
        }
    }

    #[test]
    fn unsupported_command_stays_legacy() {
        let s = spec("graph", None, None);
        for command in ["callers", "callees", "impact", "evolution", "tests", ""] {
            let d = s.resolve(command, Some("ws-1"));
            assert!(!d.use_graph(), "{command} 未接入 graph，必须 legacy");
            assert!(
                d.reason.starts_with("command_not_graph_capable:") || d.reason == "command_missing",
                "reason={}",
                d.reason
            );
        }
    }

    #[test]
    fn command_allowlist_hit_and_miss() {
        let s = spec("graph", Some("symbol, file"), None);
        assert!(s.resolve("symbol", Some("ws-1")).use_graph());
        assert!(s.resolve("file", Some("ws-1")).use_graph());
        let miss = s.resolve("search", Some("ws-1"));
        assert!(!miss.use_graph());
        assert_eq!(miss.reason, "command_not_in_allowlist:search");
    }

    #[test]
    fn workspace_allowlist_hit_miss_and_missing() {
        let s = spec("graph", None, Some("ws-a,ws-b"));
        assert!(s.resolve("symbol", Some("ws-a")).use_graph());
        assert!(s.resolve("symbol", Some("ws-b")).use_graph());
        let miss = s.resolve("symbol", Some("ws-c"));
        assert_eq!(miss.reason, "workspace_not_in_allowlist:ws-c");
        let absent = s.resolve("search", None);
        assert_eq!(absent.reason, "workspace_required_by_allowlist");
        assert!(!absent.use_graph());
    }

    #[test]
    fn invalid_source_value_fails_closed_to_legacy() {
        let s = spec("Graph2", None, None);
        assert_eq!(s.source, CodegraphSource::Legacy);
        let d = s.resolve("symbol", Some("ws-1"));
        assert!(!d.use_graph());
        assert!(
            d.reason.starts_with("invalid_config:invalid_value:"),
            "reason={}",
            d.reason
        );
        let status = s.status_json();
        assert_eq!(status["source"], json!("legacy"));
        assert!(status["invalid_reason"]
            .as_str()
            .unwrap()
            .contains("invalid_value"));
    }

    #[test]
    fn unsupported_command_in_allowlist_fails_closed() {
        let s = spec("graph", Some("symbol,callers"), None);
        assert_eq!(s.source, CodegraphSource::Legacy);
        let d = s.resolve("symbol", Some("ws-1"));
        assert!(!d.use_graph());
        assert!(
            d.reason
                .starts_with("invalid_config:unsupported_command:callers"),
            "reason={}",
            d.reason
        );
    }

    #[test]
    fn case_insensitive_source_and_commands() {
        let s = spec("GRAPH", Some("SYMBOL"), Some("ws-a"));
        assert!(s.resolve("Symbol", Some("ws-a")).use_graph());
    }

    #[test]
    fn status_json_surfaces_switch_state() {
        let s = spec("graph", Some("symbol,stats"), Some("ws-a"));
        let status = s.status_json();
        assert_eq!(status["source"], json!("graph"));
        assert_eq!(status["configured_source"], json!("graph"));
        assert_eq!(status["command_allowlist"], json!(["stats", "symbol"]));
        assert_eq!(status["workspace_allowlist"], json!(["ws-a"]));
        assert!(status["invalid_reason"].is_null());
        assert_eq!(
            status["graph_capable_commands"],
            json!(GRAPH_CAPABLE_COMMANDS)
        );
        assert_eq!(
            status["gray_levels"],
            json!([
                ["symbol", "file"],
                ["callers", "callees"],
                ["impact", "evolution", "tests"],
                ["search", "stats"]
            ])
        );
    }

    #[test]
    fn graph_db_path_prefers_env_override() {
        let legacy = PathBuf::from("C:/home/.callwarden/callwarden.db");
        assert_eq!(
            graph_db_path_from(Some("D:/data/custom-graph.db"), &legacy),
            Some(PathBuf::from("D:/data/custom-graph.db"))
        );
        assert_eq!(
            graph_db_path_from(Some("   "), &legacy),
            Some(PathBuf::from("C:/home/.callwarden/graph.db"))
        );
        assert_eq!(graph_db_path_from(None, Path::new("")), None);
    }

    #[test]
    fn resolution_does_not_touch_graph_db() {
        // 指向不存在的路径：解析与观测不得创建文件（切读=改开关，不建库）
        let missing = std::env::temp_dir().join("cgd2-missing-graph-never-created.db");
        let _ = std::fs::remove_file(&missing);
        let resolved = graph_db_path_from(Some(missing.to_string_lossy().as_ref()), Path::new(""));
        assert_eq!(resolved.as_deref(), Some(missing.as_path()));
        let s = spec("graph", None, None);
        let _ = s.resolve("symbol", Some("ws-1"));
        let _ = s.status_json();
        assert!(!missing.exists(), "解析阶段禁止创建/写 graph.db");
    }

    #[test]
    fn default_legacy_config_records_no_rollback_event() {
        let dir = tempfile::tempdir().unwrap();
        let telemetry = dir.path().join("rollback.jsonl");
        let s = SourceSpec::from_values(None, None, None);
        let d = s.resolve("symbol", Some("ws-1"));
        note_decision_with(&s, "symbol", Some("ws-1"), &d, false, &telemetry);
        assert!(!telemetry.exists(), "默认 legacy 配置期不得产生回退事件");
    }

    #[test]
    fn rollback_event_carries_gray_level_command_workspace_and_reason() {
        let dir = tempfile::tempdir().unwrap();
        let telemetry = dir.path().join("rollback.jsonl");
        // 只放行 symbol 级：search 命中「不在白名单」回落
        let s = spec("graph", Some("symbol"), None);
        let d = s.resolve("search", Some("ws-9"));
        assert!(!d.use_graph());
        note_decision_with(&s, "search", Some("ws-9"), &d, true, &telemetry);
        let text = std::fs::read_to_string(&telemetry).unwrap();
        let event: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(event["event"], json!("codegraph_rollback"));
        assert_eq!(event["command"], json!("search"));
        assert_eq!(event["workspace_instance_id"], json!("ws-9"));
        assert_eq!(event["gray_level"], json!(4), "search 属第 4 灰度级");
        assert_eq!(event["reason"], json!("command_not_in_allowlist:search"));
        assert_eq!(event["configured_source"], json!("graph"));
        assert_eq!(event["graph_db_exists"], json!(true));
        assert_eq!(
            event["day"],
            json!(day_string(event["ts"].as_i64().unwrap()))
        );
    }

    #[test]
    fn graph_decision_with_missing_db_is_recorded_as_rollback() {
        let dir = tempfile::tempdir().unwrap();
        let telemetry = dir.path().join("rollback.jsonl");
        let s = spec("graph", None, None);
        let d = s.resolve("symbol", Some("ws-1"));
        assert!(d.use_graph());
        note_decision_with(&s, "symbol", Some("ws-1"), &d, false, &telemetry);
        let text = std::fs::read_to_string(&telemetry).unwrap();
        let event: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(event["reason"], json!("graph_db_missing"));
        assert_eq!(event["graph_db_exists"], json!(false));
        assert_eq!(event["gray_level"], json!(1));
    }

    #[test]
    fn graph_decision_with_existing_db_records_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let telemetry = dir.path().join("rollback.jsonl");
        let s = spec("graph", None, None);
        let d = s.resolve("symbol", Some("ws-1"));
        note_decision_with(&s, "symbol", Some("ws-1"), &d, true, &telemetry);
        assert!(
            !telemetry.exists(),
            "graph 命中且库存在不是回退，不得记事件"
        );
    }

    #[test]
    fn aggregate_daily_groups_by_day_and_reason() {
        let dir = tempfile::tempdir().unwrap();
        let telemetry = dir.path().join("rollback.jsonl");
        let body = concat!(
            "{\"day\":\"2026-12-08\",\"reason\":\"source_legacy\"}\n",
            "{\"day\":\"2026-12-08\",\"reason\":\"source_legacy\"}\n",
            "{\"day\":\"2026-12-09\",\"reason\":\"graph_db_missing\"}\n",
            "not-json\n",
            "{\"ts\":0,\"reason\":\"command_missing\"}\n",
        );
        std::fs::write(&telemetry, body).unwrap();
        let daily = aggregate_daily(&telemetry);
        assert_eq!(daily["2026-12-08"]["source_legacy"], 2);
        assert_eq!(daily["2026-12-09"]["graph_db_missing"], 1);
        assert_eq!(
            daily["1970-01-01"]["command_missing"], 1,
            "缺 day 时按 ts 反推"
        );
        assert_eq!(daily.len(), 3, "损坏行必须跳过");
        assert!(aggregate_daily(&dir.path().join("absent.jsonl")).is_empty());
    }

    #[test]
    fn day_string_matches_known_dates() {
        assert_eq!(day_string(0), "1970-01-01");
        assert_eq!(day_string(1_704_067_200), "2024-01-01");
        assert_eq!(day_string(86_399), "1970-01-01");
        assert_eq!(day_string(86_400), "1970-01-02");
    }

    #[test]
    fn gray_level_for_maps_gray_levels_order() {
        assert_eq!(gray_level_for("symbol"), Some(1));
        assert_eq!(gray_level_for(" FILE "), Some(1));
        assert_eq!(gray_level_for("callers"), Some(2));
        assert_eq!(gray_level_for("evolution"), Some(3));
        assert_eq!(gray_level_for("stats"), Some(4));
        assert_eq!(gray_level_for("top_callers"), None);
    }
}
