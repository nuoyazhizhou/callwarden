//! 数据根标记 `data_root.json` 与平台默认数据根（tasks.md 3.2 / design §5.5、§8.1）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §5.5「测试 workspace
//! 隔离」与 Requirements 11.1、11.4：
//!
//! - 数据根带标记文件 `data_root.json`，内容
//!   `{ "data_class": "production" | "test", "created_by": ..., "created_at": ... }`；
//!   daemon 启动时读取，**缺失时按生产处理并创建**（Req 11.1）。
//! - Windows 默认数据根为 `%USERPROFILE%\.callwarden\daemon`，不得解析到
//!   `C:\var\lib\callwarden`（Req 11.4 / F-04）；非 Windows 沿用
//!   `/var/lib/callwarden`。
//!
//! 语义边界：
//! - 只有**缺失**标记时才创建；已存在的标记（尤其是 `test`）绝不被覆盖，
//!   否则测试数据根会被启动流程「洗白」成生产根。
//! - Windows 上主目录不可用时返回空路径（fail-closed），而不是回退到
//!   `/var/lib/callwarden`——后者在 Windows 会解析成 `C:\var\lib\callwarden`，
//!   正是本需求要消除的行为。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

// ============================================
// 常量
// ============================================

/// 数据根标记文件名（design §5.5）。
pub const DATA_ROOT_MARKER_FILE: &str = "data_root.json";

/// 非 Windows 平台的默认数据根（systemd `StateDirectory=callwarden`）。
pub const DEFAULT_DATA_ROOT_UNIX: &str = "/var/lib/callwarden";

/// Windows 默认数据根在用户主目录下的相对路径（`.callwarden/daemon`）。
pub const DEFAULT_DATA_ROOT_WINDOWS_REL: [&str; 2] = [".callwarden", "daemon"];

/// 创建者来源环境变量（可选，便于测试与 CI 标注来源）。
pub const DATA_ROOT_CREATED_BY_ENV: &str = "CW_DATA_ROOT_CREATED_BY";

// ============================================
// 数据分类
// ============================================

/// 数据根分类（design §5.5）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataClass {
    /// 生产数据根
    Production,
    /// 测试 / 基准数据根
    Test,
}

impl Default for DataClass {
    fn default() -> Self {
        // 缺失标记按生产处理（Req 11.1）
        DataClass::Production
    }
}

impl DataClass {
    /// 稳定字符串（与 `data_root.json` 字面量一致）。
    pub fn as_str(&self) -> &'static str {
        match self {
            DataClass::Production => "production",
            DataClass::Test => "test",
        }
    }
}

// ============================================
// 标记
// ============================================

/// `data_root.json` 内容（design §5.5）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRootMarker {
    /// 数据分类
    pub data_class: DataClass,
    /// 创建者（环境变量、登录名或 `daemon`）
    pub created_by: String,
    /// 创建时间（Unix 秒）
    pub created_at: i64,
}

impl DataRootMarker {
    /// 按生产分类构造标记（缺失文件时的默认值）。
    pub fn production(created_by: impl Into<String>, created_at: i64) -> Self {
        Self {
            data_class: DataClass::Production,
            created_by: created_by.into(),
            created_at,
        }
    }

    /// 按测试分类构造标记（测试夹具用）。
    pub fn test(created_by: impl Into<String>, created_at: i64) -> Self {
        Self {
            data_class: DataClass::Test,
            created_by: created_by.into(),
            created_at,
        }
    }
}

// ============================================
// 错误类型
// ============================================

/// 数据根标记读写错误。
#[derive(Debug, thiserror::Error)]
pub enum DataRootError {
    /// 读取已有标记失败（存在但不可读）
    #[error("数据根标记读取失败: {path}: {source}")]
    Read {
        /// 标记文件路径
        path: PathBuf,
        /// 底层 IO 错误
        #[source]
        source: std::io::Error,
    },
    /// 标记 JSON 解析失败
    #[error("数据根标记解析失败: {path}: {source}")]
    Parse {
        /// 标记文件路径
        path: PathBuf,
        /// 底层解析错误
        #[source]
        source: serde_json::Error,
    },
    /// 标记写入失败（含创建目录）
    #[error("数据根标记写入失败: {path}: {source}")]
    Write {
        /// 标记文件路径
        path: PathBuf,
        /// 底层 IO 错误
        #[source]
        source: std::io::Error,
    },
}

// ============================================
// 平台默认路径
// ============================================

/// 用户主目录（`CALLWARDEN_HOME`（trim 后非空）优先，其余按平台默认）。
///
/// CG-D1N：与 `daemon::config::user_home_root()` 同口径——隔离 harness 只设
/// `CALLWARDEN_HOME` 时，数据根/registry/stage_toggle 不再回落到生产主目录。
/// 空白值视为未设置，继续按平台默认解析。
pub fn user_home() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("CALLWARDEN_HOME") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    let raw = if cfg!(windows) {
        std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
    } else {
        std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    }?;
    if raw.is_empty() {
        return None;
    }
    Some(PathBuf::from(raw))
}

/// 平台默认数据根。
///
/// - Windows：`%USERPROFILE%\.callwarden\daemon`（Req 11.4）；
///   主目录不可用时返回空路径（fail-closed，绝不回退 `C:\var\lib\callwarden`）。
/// - 其他平台：`/var/lib/callwarden`。
pub fn default_data_root() -> PathBuf {
    if cfg!(windows) {
        let Some(home) = user_home() else {
            return PathBuf::new();
        };
        let mut root = home;
        for segment in DEFAULT_DATA_ROOT_WINDOWS_REL {
            root = root.join(segment);
        }
        root
    } else {
        PathBuf::from(DEFAULT_DATA_ROOT_UNIX)
    }
}

/// 标记文件路径（`<data_root>/data_root.json`）。
pub fn marker_path(data_root: &Path) -> PathBuf {
    data_root.join(DATA_ROOT_MARKER_FILE)
}

/// 创建者标识：`CW_DATA_ROOT_CREATED_BY` > `USERNAME`/`USER` > `daemon`。
pub fn created_by() -> String {
    for key in [DATA_ROOT_CREATED_BY_ENV, "USERNAME", "USER"] {
        if let Ok(v) = std::env::var(key) {
            let v = v.trim();
            if !v.is_empty() {
                return v.to_string();
            }
        }
    }
    "daemon".to_string()
}

/// 当前 Unix 秒（标记 `created_at` 用；不引入额外时间依赖）。
pub fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ============================================
// 读写
// ============================================

/// 读取已有标记；文件不存在返回 `Ok(None)`。
pub fn read_marker(data_root: &Path) -> Result<Option<DataRootMarker>, DataRootError> {
    let path = marker_path(data_root);
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(DataRootError::Read { path, source }),
    };
    let marker =
        serde_json::from_str(&content).map_err(|source| DataRootError::Parse { path, source })?;
    Ok(Some(marker))
}

/// 写入标记（覆盖）。
pub fn write_marker(data_root: &Path, marker: &DataRootMarker) -> Result<PathBuf, DataRootError> {
    let path = marker_path(data_root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| DataRootError::Write {
            path: path.clone(),
            source,
        })?;
    }
    let body = serde_json::to_string_pretty(marker).expect("DataRootMarker 可序列化");
    std::fs::write(&path, body + "\n").map_err(|source| DataRootError::Write {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

/// 启动时读取标记；**缺失时按生产处理并创建**（Req 11.1）。
///
/// 已存在的标记原样返回，不做任何「纠正」，保证测试数据根不会被改写。
pub fn load_or_init_marker(data_root: &Path) -> Result<DataRootMarker, DataRootError> {
    if let Some(marker) = read_marker(data_root)? {
        return Ok(marker);
    }
    let marker = DataRootMarker::production(created_by(), now_unix_secs());
    write_marker(data_root, &marker)?;
    Ok(marker)
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_marker_is_treated_as_production_and_created() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path().join("data-root");
        let marker = load_or_init_marker(&root).expect("应创建标记");
        assert_eq!(marker.data_class, DataClass::Production);
        assert!(marker_path(&root).exists(), "标记文件必须被创建");
        // 二次读取拿到同一分类
        assert_eq!(
            load_or_init_marker(&root).expect("应读回").data_class,
            DataClass::Production
        );
    }

    #[test]
    fn existing_test_marker_is_preserved() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path().join("bench-root");
        let original = DataRootMarker::test("pytest", 1_700_000_000);
        write_marker(&root, &original).expect("写标记");
        let loaded = load_or_init_marker(&root).expect("读取");
        assert_eq!(loaded, original, "已存在的 test 标记绝不能被改写");
    }

    #[test]
    fn marker_json_shape_matches_design() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path().join("shape-root");
        write_marker(&root, &DataRootMarker::production("ci", 123)).expect("写标记");
        let raw = std::fs::read_to_string(marker_path(&root)).expect("读原文");
        assert!(raw.contains("\"data_class\": \"production\""));
        assert!(raw.contains("\"created_by\": \"ci\""));
        assert!(raw.contains("\"created_at\": 123"));
    }

    /// CG-D1N：`CALLWARDEN_HOME`（trim 后非空）优先于平台 `USERPROFILE/HOME`。
    #[test]
    fn user_home_prefers_callwarden_home() {
        let _lock = super::super::config::test_env_lock::DAEMON_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let keys = ["CALLWARDEN_HOME", "USERPROFILE", "HOME"];
        let saved: Vec<(&str, Option<std::ffi::OsString>)> = keys
            .iter()
            .map(|key| (*key, std::env::var_os(key)))
            .collect();
        std::env::set_var("CALLWARDEN_HOME", "  /home/run-root  ");
        std::env::set_var("USERPROFILE", "/home/platform");
        std::env::set_var("HOME", "/home/platform");
        let actual = user_home();
        for (key, value) in saved {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        assert_eq!(
            actual,
            Some(PathBuf::from("/home/run-root")),
            "CALLWARDEN_HOME 必须优先并 trim 首尾空白"
        );
    }

    /// CG-D1N：空白 `CALLWARDEN_HOME` 视为未设置，继续按平台主目录解析。
    #[test]
    fn user_home_ignores_blank_callwarden_home() {
        let _lock = super::super::config::test_env_lock::DAEMON_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let keys = ["CALLWARDEN_HOME", "USERPROFILE", "HOME"];
        let saved: Vec<(&str, Option<std::ffi::OsString>)> = keys
            .iter()
            .map(|key| (*key, std::env::var_os(key)))
            .collect();
        std::env::set_var("CALLWARDEN_HOME", "   ");
        std::env::set_var("USERPROFILE", "/home/platform");
        std::env::set_var("HOME", "/home/platform");
        let actual = user_home();
        for (key, value) in saved {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        assert_eq!(actual, Some(PathBuf::from("/home/platform")));
    }

    #[cfg(windows)]
    #[test]
    fn windows_default_root_is_userprofile_daemon() {
        let root = default_data_root();
        let text = root.to_string_lossy().replace('\\', "/");
        assert!(
            text.ends_with("/.callwarden/daemon"),
            "Windows 默认数据根必须为 %USERPROFILE%\\.callwarden\\daemon，实际 {text}"
        );
        assert!(
            !text.starts_with("c:/var/lib/callwarden"),
            "不得解析到 C:\\var\\lib\\callwarden"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn unix_default_root_is_var_lib() {
        assert_eq!(default_data_root(), PathBuf::from(DEFAULT_DATA_ROOT_UNIX));
    }
}
