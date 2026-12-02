//! 测试客户端写生产数据根拒绝（tasks.md 3.4 / Requirements 11.2、design §5.5）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §5.5：
//!
//! > IF a request from a client with `client_class=test` (detected by
//! > `PYTEST_CURRENT_TEST`, `CW_TEST_MODE=1`, or the hello declaration) is a write
//! > RPC to a Daemon with `data_class=production`, THEN THE Daemon SHALL reject it
//! > with `E_TEST_CLIENT_ON_PRODUCTION` and SHALL leave all tables unchanged.
//!
//! 判定三方来源：
//! - 数据根分类 [`DataClass`]：`CW_DAEMON_DATA_ROOT`（未设则平台默认数据根）下的
//!   `data_root.json`；标记缺失按 production 处理（Req 11.1），但本模块**只读**，
//!   不在请求热路径创建标记。
//! - 客户端分类 [`ClientClass`]：`PYTEST_CURRENT_TEST`、`CW_TEST_MODE=1`，或请求
//!   参数顶层 `client_class` 声明；任一信号为 test 即按 test 处理（取并集，fail-safe）。
//! - 操作类别：复用 [`crate::daemon::route_matrix::ToolRegistry`] 的 `OpClass`；
//!   **未知 method 按写处理**（fail-closed），避免未登记的新写接口成为绕过口。
//!
//! 拒绝点在 `dispatch_inner` 入口，先于任何 handler，因此不会改动任何表。

use std::path::PathBuf;
use std::sync::OnceLock;

use serde_json::Value;

use crate::daemon::data_root::{self, DataClass};
use crate::daemon::route_matrix::ToolRegistry;

/// 测试客户端写生产数据根的稳定错误码。
pub const E_TEST_CLIENT_ON_PRODUCTION: &str = "E_TEST_CLIENT_ON_PRODUCTION";

/// 请求参数中声明客户端分类的字段名（hello/请求元数据的扁平化形态）。
pub const CLIENT_CLASS_PARAM: &str = "client_class";

/// pytest 运行时注入的环境变量。
pub const PYTEST_CURRENT_TEST_ENV: &str = "PYTEST_CURRENT_TEST";

/// 显式测试模式环境变量。
pub const CW_TEST_MODE_ENV: &str = "CW_TEST_MODE";

/// 数据根覆盖环境变量（与 `DaemonConfig::apply_env_overrides` 一致）。
pub const CW_DAEMON_DATA_ROOT_ENV: &str = "CW_DAEMON_DATA_ROOT";

// ============================================
// 客户端分类
// ============================================

/// 客户端分类（design §5.5 的 `client_class`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientClass {
    /// 生产客户端
    Production,
    /// 测试客户端
    Test,
}

impl ClientClass {
    /// 稳定字符串。
    pub fn as_str(&self) -> &'static str {
        match self {
            ClientClass::Production => "production",
            ClientClass::Test => "test",
        }
    }

    /// 解析声明值；未知取值按 `None`（不采信）。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "test" => Some(ClientClass::Test),
            "production" | "prod" => Some(ClientClass::Production),
            _ => None,
        }
    }
}

/// 拒绝信息（由 `dispatch_inner` 转成 `DaemonRpcError`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardViolation {
    /// 稳定错误码（恒为 [`E_TEST_CLIENT_ON_PRODUCTION`]）
    pub code: &'static str,
    /// 人类可读说明
    pub message: String,
}

/// 环境变量是否表明当前进程是测试进程。
pub fn env_is_test() -> bool {
    let pytest = std::env::var(PYTEST_CURRENT_TEST_ENV)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    let mode = std::env::var(CW_TEST_MODE_ENV)
        .map(|v| v.trim() == "1")
        .unwrap_or(false);
    pytest || mode
}

/// 从请求参数读取客户端声明。
pub fn declared_client_class(params: &Value) -> Option<ClientClass> {
    params
        .get(CLIENT_CLASS_PARAM)
        .and_then(Value::as_str)
        .and_then(ClientClass::parse)
}

/// 综合判定客户端分类：任一路径为 test 即 test（fail-safe）。
pub fn classify_client(params: &Value, env_is_test: bool) -> ClientClass {
    if env_is_test || declared_client_class(params) == Some(ClientClass::Test) {
        ClientClass::Test
    } else {
        ClientClass::Production
    }
}

// ============================================
// 数据根分类
// ============================================

/// 解析数据根路径：`CW_DAEMON_DATA_ROOT` 优先，否则平台默认。
pub fn data_root_path() -> PathBuf {
    match std::env::var(CW_DAEMON_DATA_ROOT_ENV) {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v),
        _ => data_root::default_data_root(),
    }
}

/// 只读解析数据根分类；标记缺失/不可读/解析失败一律按 production 处理。
pub fn resolve_data_class() -> DataClass {
    match data_root::read_marker(&data_root_path()) {
        Ok(Some(marker)) => marker.data_class,
        _ => DataClass::Production,
    }
}

/// 进程级缓存的数据根分类（避免每请求读标记文件）。
///
/// 缺失标记按 production 处理；daemon 生命周期内数据根分类不应变化，
/// 变更数据根需要重启，缓存与启动语义一致。
pub fn daemon_data_class() -> DataClass {
    static CACHED: OnceLock<DataClass> = OnceLock::new();
    *CACHED.get_or_init(resolve_data_class)
}

// ============================================
// 写 RPC 判定
// ============================================

/// 是否为写 RPC。
///
/// 命中路由矩阵时取 `OpClass::is_write()`；**未登记 method 按写处理**
/// （fail-closed），避免新写接口绕过测试隔离。
pub fn is_write_rpc(method: &str) -> bool {
    match ToolRegistry::lookup(method) {
        Some(route) => route.op_class.is_write(),
        None => true,
    }
}

// ============================================
// 拒绝判定
// ============================================

/// 纯函数：给定数据根分类、客户端分类与方法，判断是否必须拒绝。
pub fn violation(
    data_class: DataClass,
    client_class: ClientClass,
    method: &str,
) -> Option<GuardViolation> {
    if data_class == DataClass::Production
        && client_class == ClientClass::Test
        && is_write_rpc(method)
    {
        return Some(GuardViolation {
            code: E_TEST_CLIENT_ON_PRODUCTION,
            message: format!(
                "测试客户端禁止向生产数据根发起写 RPC（method={method}）；\
                 请使用 data_class=test 的独立数据根"
            ),
        });
    }
    None
}

/// 请求级判定：解析数据根/客户端分类后调用 [`violation`]。
///
/// 供 `dispatch_inner` 入口调用，先于任何 handler。阶段 1 开关
/// `CW_STAGE1_TEST_ISOLATION=0` 可整体回滚本门禁（Req 15.3）。
pub fn violation_for_request(method: &str, params: &Value) -> Option<GuardViolation> {
    if !crate::daemon::stage1_switches::is_enabled(
        crate::daemon::stage1_switches::Stage1Switch::TestIsolation,
    ) {
        return None;
    }
    violation(
        daemon_data_class(),
        classify_client(params, env_is_test()),
        method,
    )
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn write_classification_uses_route_matrix_and_fails_closed() {
        // 治理写（route matrix 命中且为写）
        assert!(is_write_rpc("task.report"));
        // 只读（route matrix 命中且为读）
        assert!(!is_write_rpc("query.stats"));
        // 未登记方法 fail-closed 视为写
        assert!(is_write_rpc("no.such.method"));
    }

    #[test]
    fn declared_test_client_is_detected() {
        let params = json!({ CLIENT_CLASS_PARAM: "test" });
        assert_eq!(declared_client_class(&params), Some(ClientClass::Test));
        assert_eq!(
            classify_client(&params, false),
            ClientClass::Test,
            "显式声明 test 必须按 test 处理"
        );
    }

    #[test]
    fn env_test_signal_wins_over_declared_production() {
        let params = json!({ CLIENT_CLASS_PARAM: "production" });
        assert_eq!(classify_client(&params, true), ClientClass::Test);
    }

    #[test]
    fn production_client_is_not_rejected() {
        assert_eq!(
            violation(
                DataClass::Production,
                ClientClass::Production,
                "task.report"
            ),
            None
        );
    }

    #[test]
    fn test_client_write_on_production_is_rejected() {
        let v =
            violation(DataClass::Production, ClientClass::Test, "task.report").expect("必须拒绝");
        assert_eq!(v.code, E_TEST_CLIENT_ON_PRODUCTION);
    }

    #[test]
    fn test_client_read_on_production_is_allowed() {
        assert_eq!(
            violation(DataClass::Production, ClientClass::Test, "query.stats"),
            None
        );
    }

    #[test]
    fn test_client_write_on_test_root_is_allowed() {
        assert_eq!(
            violation(DataClass::Test, ClientClass::Test, "task.report"),
            None
        );
    }

    #[test]
    fn unknown_method_from_test_client_on_production_is_rejected() {
        assert_eq!(
            violation(
                DataClass::Production,
                ClientClass::Test,
                "unregistered.write"
            )
            .map(|v| v.code),
            Some(E_TEST_CLIENT_ON_PRODUCTION)
        );
    }
}
