//! G-D3-3（停写拦截）：legacy codegraph 写路径的统一拦截与写入事件计数。
//!
//! - 模式由环境变量 `CW_LEGACY_WRITE_GUARD` 控制：
//!   - `off`：完全不介入；
//!   - `observe`（**默认**）：记录写入事件后放行，用于观察期取证「旧库零写入」；
//!   - `enforce`：拒绝写入并返回稳定错误码 `legacy_write_blocked`。
//! - 事件以 JSONL 追加到 `<data_root>/telemetry/legacy_write_events.jsonl`，
//!   字段含 `entry` / `caller`（`#[track_caller]` 记录到的真实写路径位置）/
//!   `decision` / `db_path` / `pid` / `ts`。
//! - **telemetry 失败绝不影响请求本身**（写日志错误只吞并降级为 no-op），
//!   避免观测设施成为新的可用性单点。
//! - 拦截点必须位于「打开连接 / `initialize_or_migrate` 建 schema」**之前**，
//!   否则 enforce 模式下仍可能因初始化而改动旧库文件。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::dispatch::DaemonRpcError;

/// 模式环境变量。
pub const ENV_MODE: &str = "CW_LEGACY_WRITE_GUARD";
/// enforce 模式拒绝写入的稳定错误码（见 `docs/design/abi-error-code-contract.md` §4.1.1）。
pub const E_LEGACY_WRITE_BLOCKED: &str = "legacy_write_blocked";

static TELEMETRY_LOCK: Mutex<()> = Mutex::new(());

/// 停写拦截模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyWriteMode {
    /// 不介入。
    Off,
    /// 记录事件后放行。
    Observe,
    /// 记录事件并拒绝。
    Enforce,
}

impl LegacyWriteMode {
    /// 解析环境变量取值；未知值按 `observe` 处理（fail-safe：宁可多记日志，不误拦）。
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "0" | "false" | "none" => Self::Off,
            "enforce" | "block" | "deny" => Self::Enforce,
            _ => Self::Observe,
        }
    }

    /// 稳定字符串（写入事件与日志）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Observe => "observe",
            Self::Enforce => "enforce",
        }
    }
}

/// 当前进程生效的模式（每次读取，便于运维按请求粒度热切换与测试隔离）。
pub fn current_mode() -> LegacyWriteMode {
    LegacyWriteMode::parse(&std::env::var(ENV_MODE).unwrap_or_default())
}

/// telemetry 事件文件路径：`<data_root>/telemetry/legacy_write_events.jsonl`。
///
/// `cfg(test)` 下改写为系统临时目录，避免测试向真实数据根追加事件
/// （测试进程内所有用例共用同一临时文件即可，单测本身用 `guard_with_telemetry` 注入）。
pub fn telemetry_path() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir()
            .join("callwarden-test-telemetry")
            .join("legacy_write_events.jsonl");
    }
    super::data_root::default_data_root()
        .join("telemetry")
        .join("legacy_write_events.jsonl")
}

/// 写路径拦截入口（`entry` 为写路径入口名，`db_path` 为目标旧库）。
///
/// `#[track_caller]` 让事件里的 `caller` 精确指向真实调用位置，
/// 从而在不改动 20+ 个调用点签名的前提下仍可区分 `file.refresh` / `file.build`
/// / `build_context.*` / `resolved_edges.*` 等具体写路径。
#[track_caller]
pub fn guard_legacy_write(entry: &str, db_path: &Path) -> Result<(), DaemonRpcError> {
    guard_with_mode(current_mode(), entry, db_path)
}

/// 显式指定模式的拦截入口（供单测与运维脚本使用，不读环境变量）。
#[track_caller]
pub fn guard_with_mode(
    mode: LegacyWriteMode,
    entry: &str,
    db_path: &Path,
) -> Result<(), DaemonRpcError> {
    guard_with_telemetry(mode, entry, db_path, &telemetry_path())
}

/// 拦截核心：`telemetry` 可注入，便于单测隔离真实目录。
#[track_caller]
pub fn guard_with_telemetry(
    mode: LegacyWriteMode,
    entry: &str,
    db_path: &Path,
    telemetry: &Path,
) -> Result<(), DaemonRpcError> {
    if mode == LegacyWriteMode::Off {
        return Ok(());
    }
    let caller = std::panic::Location::caller();
    let decision = if mode == LegacyWriteMode::Enforce {
        "deny"
    } else {
        "allow"
    };
    record_event(telemetry, mode, entry, decision, db_path, caller);
    if mode == LegacyWriteMode::Enforce {
        return Err(DaemonRpcError::new(
            E_LEGACY_WRITE_BLOCKED,
            format!(
                "legacy codegraph 写路径已被停写拦截（CW_LEGACY_WRITE_GUARD=enforce）：entry={entry}, db={}",
                db_path.display()
            ),
        ));
    }
    Ok(())
}

/// 追加一条写入事件（best-effort；任何 IO/序列化失败都静默降级）。
fn record_event(
    path: &Path,
    mode: LegacyWriteMode,
    entry: &str,
    decision: &str,
    db_path: &Path,
    caller: &std::panic::Location<'_>,
) {
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    let event = serde_json::json!({
        "ts": super::data_root::now_unix_secs(),
        "pid": std::process::id(),
        "mode": mode.as_str(),
        "entry": entry,
        "decision": decision,
        "caller": format!("{}:{}", caller.file(), caller.line()),
        "db_path": db_path.to_string_lossy(),
    });
    let Ok(line) = serde_json::to_string(&event) else {
        return;
    };
    let _guard = TELEMETRY_LOCK.lock();
    if let Ok(mut fh) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(fh, "{line}");
    }
}

/// 统计事件文件中的写入事件：key = `"<entry>|<decision>"`，value = 次数。
///
/// 供观察期取证与单测使用（只读；文件不存在时返回空表）。
pub fn count_events(path: &Path) -> std::collections::BTreeMap<String, usize> {
    let mut out = std::collections::BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return out;
    };
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let entry = value.get("entry").and_then(|v| v.as_str()).unwrap_or("?");
        let decision = value.get("decision").and_then(|v| v.as_str()).unwrap_or("?");
        *out.entry(format!("{entry}|{decision}")).or_insert(0usize) += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mode_defaults_to_observe() {
        assert_eq!(LegacyWriteMode::parse(""), LegacyWriteMode::Observe);
        assert_eq!(LegacyWriteMode::parse("whatever"), LegacyWriteMode::Observe);
        assert_eq!(LegacyWriteMode::parse("OFF"), LegacyWriteMode::Off);
        assert_eq!(LegacyWriteMode::parse("enforce"), LegacyWriteMode::Enforce);
        assert_eq!(LegacyWriteMode::parse(" deny "), LegacyWriteMode::Enforce);
    }

    #[test]
    fn off_mode_does_not_record_and_allows() {
        let dir = tempfile::tempdir().unwrap();
        let telemetry = dir.path().join("events.jsonl");
        let db = dir.path().join("legacy.db");
        assert!(guard_with_telemetry(LegacyWriteMode::Off, "t.off", &db, &telemetry).is_ok());
        assert!(
            !telemetry.exists(),
            "off 模式不得产生任何 telemetry 事件文件"
        );
    }

    #[test]
    fn observe_mode_allows_and_counts() {
        let dir = tempfile::tempdir().unwrap();
        let telemetry = dir.path().join("events.jsonl");
        let db = dir.path().join("legacy.db");
        assert!(
            guard_with_telemetry(LegacyWriteMode::Observe, "t.observe", &db, &telemetry).is_ok()
        );
        let counts = count_events(&telemetry);
        assert_eq!(counts.get("t.observe|allow"), Some(&1), "counts={counts:?}");
    }

    #[test]
    fn enforce_mode_blocks_with_stable_code() {
        let dir = tempfile::tempdir().unwrap();
        let telemetry = dir.path().join("events.jsonl");
        let db = dir.path().join("legacy.db");
        let err = guard_with_telemetry(LegacyWriteMode::Enforce, "t.enforce", &db, &telemetry)
            .unwrap_err();
        assert_eq!(err.code, E_LEGACY_WRITE_BLOCKED, "错误码必须稳定");
        let counts = count_events(&telemetry);
        assert_eq!(counts.get("t.enforce|deny"), Some(&1), "counts={counts:?}");
    }
}
