//! 阶段 1 变更开关（tasks.md 3.8 / Requirements 15.3）
//!
//! 设计基线：Requirements 15.3「THE Daemon SHALL provide a switch for each stage 1
//! change, and the fingerprint change SHALL be bridgeable through
//! `CW_DAEMON_AUTHORITY_ID`」，以及 design §8.1 阶段 1 回滚方式「各项均有开关；
//! 指纹算法可通过 `CW_DAEMON_AUTHORITY_ID` pin 维持客户端连续性」。
//!
//! ## 开关语义
//! - 每个阶段 1 变更一个独立开关，互不耦合：
//!   [`Stage1Switch::DataRoot`]、[`Stage1Switch::TestIsolation`]、
//!   [`Stage1Switch::PathValidation`]、[`Stage1Switch::AuthorityFingerprint`]。
//! - 默认**启用**（阶段 1 代码即生效），显式设 `0`/`false`/`off`（大小写不敏感）
//!   关闭 → 回滚到阶段 0 行为。
//! - 取值无法解析时保持启用（fail-safe：不让一个错拼的变量静默关闭门禁）。
//!
//! ## 指纹过渡
//! [`authority_pin`] 读取 `CW_DAEMON_AUTHORITY_ID`：非空时 daemon 以该值替代计算
//! 指纹，保持既有客户端连续性（Req 12.6、15.3）。

use std::sync::OnceLock;

/// 阶段 1 变更开关标识（Req 15.3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage1Switch {
    /// Windows 默认数据根与 `data_root.json`（tasks.md 3.2）
    DataRoot,
    /// 测试客户端写生产数据根拒绝（tasks.md 3.4）
    TestIsolation,
    /// 路径规范化与 rel_path 校验（tasks.md 4.x）
    PathValidation,
    /// 新 authority 指纹算法（tasks.md 5.1）
    AuthorityFingerprint,
}

impl Stage1Switch {
    /// 全部阶段 1 开关。
    pub const ALL: [Stage1Switch; 4] = [
        Stage1Switch::DataRoot,
        Stage1Switch::TestIsolation,
        Stage1Switch::PathValidation,
        Stage1Switch::AuthorityFingerprint,
    ];

    /// 稳定标识（证据/日志用）。
    pub fn as_str(&self) -> &'static str {
        match self {
            Stage1Switch::DataRoot => "data_root",
            Stage1Switch::TestIsolation => "test_isolation",
            Stage1Switch::PathValidation => "path_validation",
            Stage1Switch::AuthorityFingerprint => "authority_fingerprint",
        }
    }

    /// 环境变量名（`CW_STAGE1_<UPPER_SNAKE>`）。
    pub fn env_var(&self) -> &'static str {
        match self {
            Stage1Switch::DataRoot => "CW_STAGE1_DATA_ROOT",
            Stage1Switch::TestIsolation => "CW_STAGE1_TEST_ISOLATION",
            Stage1Switch::PathValidation => "CW_STAGE1_PATH_VALIDATION",
            Stage1Switch::AuthorityFingerprint => "CW_STAGE1_AUTHORITY_FINGERPRINT",
        }
    }
}

/// `CW_DAEMON_AUTHORITY_ID` 过渡 pin 的环境变量名（Req 12.6）。
pub const AUTHORITY_PIN_ENV: &str = "CW_DAEMON_AUTHORITY_ID";

/// 解析开关取值：仅显式否定值关闭；未知取值保持启用（fail-safe）。
pub fn parse_switch_value(raw: Option<&str>) -> bool {
    match raw.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if matches!(v.as_str(), "0" | "false" | "off" | "no" | "disabled") => false,
        _ => true,
    }
}

/// 查询单个开关当前是否启用。
pub fn is_enabled(switch: Stage1Switch) -> bool {
    parse_switch_value(std::env::var(switch.env_var()).ok().as_deref())
}

/// 阶段 1 开关集快照（启动时取一次，供日志/证据落档）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stage1SwitchSet {
    /// 数据根开关
    pub data_root: bool,
    /// 测试隔离开关
    pub test_isolation: bool,
    /// 路径校验开关
    pub path_validation: bool,
    /// 新指纹开关
    pub authority_fingerprint: bool,
}

impl Stage1SwitchSet {
    /// 从当前环境变量读取。
    pub fn from_env() -> Self {
        Self {
            data_root: is_enabled(Stage1Switch::DataRoot),
            test_isolation: is_enabled(Stage1Switch::TestIsolation),
            path_validation: is_enabled(Stage1Switch::PathValidation),
            authority_fingerprint: is_enabled(Stage1Switch::AuthorityFingerprint),
        }
    }

    /// 进程级快照（只取一次）。
    pub fn cached() -> &'static Stage1SwitchSet {
        static CACHED: OnceLock<Stage1SwitchSet> = OnceLock::new();
        CACHED.get_or_init(Stage1SwitchSet::from_env)
    }
}

/// 指纹过渡 pin：`CW_DAEMON_AUTHORITY_ID` 非空时返回其值（Req 12.6、15.3）。
pub fn authority_pin() -> Option<String> {
    std::env::var(AUTHORITY_PIN_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_ids_and_env_vars_are_stable_and_unique() {
        let mut envs = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for switch in Stage1Switch::ALL {
            assert!(envs.insert(switch.env_var()), "环境变量名重复");
            assert!(names.insert(switch.as_str()), "开关标识重复");
            assert!(switch.env_var().starts_with("CW_STAGE1_"));
        }
    }

    #[test]
    fn parse_switch_value_is_fail_safe() {
        for raw in [
            None,
            Some(""),
            Some("1"),
            Some("true"),
            Some("ON"),
            Some("bogus"),
        ] {
            assert!(
                parse_switch_value(raw),
                "raw={raw:?} 应保持启用（fail-safe）"
            );
        }
        for raw in [
            Some("0"),
            Some("false"),
            Some("OFF"),
            Some("no"),
            Some("disabled"),
        ] {
            assert!(!parse_switch_value(raw), "raw={raw:?} 应关闭");
        }
        // 大小写与空白
        assert!(!parse_switch_value(Some("  Off ")));
    }

    #[test]
    fn switch_set_reflects_env_values() {
        // 用独立变量名避免与真实环境冲突：仅在本测试内设置/清理
        std::env::set_var(Stage1Switch::PathValidation.env_var(), "0");
        let set = Stage1SwitchSet::from_env();
        assert!(!set.path_validation, "显式 0 必须关闭");
        std::env::remove_var(Stage1Switch::PathValidation.env_var());
        assert!(is_enabled(Stage1Switch::PathValidation), "默认必须启用");
    }

    #[test]
    fn authority_pin_reads_non_empty_env() {
        std::env::set_var(AUTHORITY_PIN_ENV, "  pinned-authority  ");
        assert_eq!(authority_pin().as_deref(), Some("pinned-authority"));
        std::env::set_var(AUTHORITY_PIN_ENV, "   ");
        assert_eq!(authority_pin(), None);
        std::env::remove_var(AUTHORITY_PIN_ENV);
        assert_eq!(authority_pin(), None);
    }
}
