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
//! - 观测面：[`status_json`]（由 `query.status` 返回 `codegraph_source` 字段）。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// 灰度总开关环境变量。
pub const ENV_SOURCE: &str = "CW_CODEGRAPH_SOURCE";
/// 命令级白名单环境变量。
pub const ENV_COMMANDS: &str = "CW_CODEGRAPH_SOURCE_COMMANDS";
/// workspace 级灰度环境变量。
pub const ENV_WORKSPACES: &str = "CW_CODEGRAPH_SOURCE_WORKSPACES";
/// `graph.db` 路径覆盖环境变量。
pub const ENV_GRAPH_DB: &str = "CW_CODEGRAPH_GRAPH_DB";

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
        Self::from_values(source.as_deref(), commands.as_deref(), workspaces.as_deref())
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

/// 同一灰度级内多个命令名任一命中即放行（`symbol`/`file` 同属第 1 级）。
///
/// 用于只暴露一个 RPC、但语义覆盖同级的读点（如 `query.file`）。
pub fn level_allows(commands: &[&str], workspace_instance_id: Option<&str>) -> bool {
    commands
        .iter()
        .any(|command| resolve(command, workspace_instance_id).use_graph())
}

/// 命令级 graph 库路径：仅当决策为 graph 且 `graph.db` 存在时返回。
///
/// 返回 `None` 表示调用方**必须**走 legacy 路径（默认态、灰度未命中、
/// 配置非法或图库缺失），服务不中断。
pub fn resolve_graph_db_for(command: &str, workspace_instance_id: Option<&str>) -> Option<PathBuf> {
    if !resolve(command, workspace_instance_id).use_graph() {
        return None;
    }
    graph_db_path().filter(|path| path.is_file())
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
        assert!(d.reason.starts_with("invalid_config:invalid_value:"), "reason={}", d.reason);
        let status = s.status_json();
        assert_eq!(status["source"], json!("legacy"));
        assert!(status["invalid_reason"].as_str().unwrap().contains("invalid_value"));
    }

    #[test]
    fn unsupported_command_in_allowlist_fails_closed() {
        let s = spec("graph", Some("symbol,callers"), None);
        assert_eq!(s.source, CodegraphSource::Legacy);
        let d = s.resolve("symbol", Some("ws-1"));
        assert!(!d.use_graph());
        assert!(
            d.reason.starts_with("invalid_config:unsupported_command:callers"),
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
        assert_eq!(status["graph_capable_commands"], json!(GRAPH_CAPABLE_COMMANDS));
        assert_eq!(
            status["gray_levels"],
            json!([["symbol", "file"], ["callers", "callees"], ["impact", "evolution", "tests"], ["search", "stats"]])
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
}
