//! repo 数据分类守卫（tasks.md 13.5 / design §5.2、§5.5、Req 5.8、11.6、11.7）。
//!
//! 设计基线：
//! - Req 5.8：THE Daemon SHALL index only Repos with `data_class=production`
//!   into the production Graph_DB；
//! - Req 11.6：`data_class=external` 的 repo 不建 snapshot、不写 graph.db；
//! - Req 11.7：`testcode/` 第三方仓库只进基准数据根（`data_class=test`），
//!   不进生产 graph.db；
//! - design §5.5：「production daemon 对 `data_class=external` 的 repo 不建
//!   snapshot、不写 graph.db」；`repos.data_class = external` 用于用户确实想
//!   索引的第三方仓库（如 `testcode/` 基准仓库），它们只进入独立基准数据根。
//!
//! 语义：守卫判定「daemon 数据根分类 × repo 数据分类」二元组：
//! - 数据根 = production（生产 graph.db）：只允许 `production` repo；`test` /
//!   `external` 一律拒绝（fail-closed，先于任何 snapshot/overlay/写路径）。
//! - 数据根 = test（基准数据根）：允许全部分类——这正是「testcode/ 只进
//!   基准数据根」的落点。
//!
//! # 决策披露（交 13.6 / Planner 复核）
//!
//! 1. **graph.db 无 repos 表**（Layer_K 12 表，repo 身份在治理库）：守卫接收
//!    [`RepoDataClass`] 入参，不跨库读治理库，保持 graph_store 纯 K 层、零跨库
//!    依赖；data_class 的权威来源是治理库 `repos.data_class`（调用方传入）。
//! 2. **错误码 `E_REPO_NOT_PRODUCTION` 为本任务新设**（design 未钉死该门禁的
//!    错误码）；拒绝发生在任何写路径之前，不产生任何图谱数据。
//! 3. **根分类与 repo 分类分离**：root=production 只允许 production repo；
//!    root=test 允许 test/external repo 入库。Req 5.8 的「production Graph_DB」
//!    即生产数据根的 graph.db，基准数据根的 graph.db 不受此限。
//! 4. **`classify_repo_data_class`**：路径段精确等于 `testcode`（ASCII 大小写
//!    不敏感，Windows 路径约定）→ External，与迁移层 Req 17.11 的标记规则
//!    一致，供 14.1 注册接线共用。
//! 5. **`ensure_indexable_for_daemon` 不做单测**：依赖进程级 OnceLock 缓存的
//!    数据根分类（共享测试二进制内无法确定性重置环境）；纯函数
//!    [`ensure_indexable`] 全覆盖。
//! 6. **接线归属**：本任务只交付守卫决策函数；snapshot_git / snapshot_plain /
//!    overlay 调用点接线归 14.x（tasks.md 依赖批次 21：13.3+13.5+14.2），调用
//!    方必须在进入任何写路径前先过守卫。

use std::path::Path;

use crate::daemon::data_root::DataClass;

// ============================================
// 错误
// ============================================

/// 非 production repo 拒绝写入生产 graph.db 的稳定错误码。
pub const E_REPO_NOT_PRODUCTION: &str = "E_REPO_NOT_PRODUCTION";

/// 数据分类守卫错误。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct DataClassGuardError {
    /// 稳定错误码（恒为 [`E_REPO_NOT_PRODUCTION`]）
    pub code: String,
    /// 人读信息
    pub message: String,
}

// ============================================
// repo 数据分类
// ============================================

/// repo 数据分类（治理库 `repos.data_class` 的枚举形态，
/// CHECK 约束只认 `production` / `test` / `external` 三值）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoDataClass {
    /// 生产 repo：进入生产 graph.db
    Production,
    /// 测试 repo：只进基准数据根
    Test,
    /// 第三方基准仓库（如 `testcode/`）：只进基准数据根
    External,
}

impl RepoDataClass {
    /// 稳定字符串（与治理库 `repos.data_class` 字面量一致）。
    pub fn as_str(&self) -> &'static str {
        match self {
            RepoDataClass::Production => "production",
            RepoDataClass::Test => "test",
            RepoDataClass::External => "external",
        }
    }

    /// 解析治理库字面量；未知取值按 `None`（不采信，fail-closed 由调用方处理）。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "production" => Some(RepoDataClass::Production),
            "test" => Some(RepoDataClass::Test),
            "external" => Some(RepoDataClass::External),
            _ => None,
        }
    }
}

// ============================================
// 路径分类
// ============================================

/// `testcode/` 基准仓库目录名（Req 11.7 / Req 17.11）。
pub const TESTCODE_DIR: &str = "testcode";

/// 按路径分类 repo 数据分类：路径含 `testcode` 段 → [`RepoDataClass::External`]，
/// 否则 [`RepoDataClass::Production`]。
///
/// 与迁移层 Req 17.11（`testcode/` 下的 legacy workspace → repo 标记
/// `external`）同一规则；供 14.1 `register_workspace` 注册接线共用。
pub fn classify_repo_data_class(root: &Path) -> RepoDataClass {
    for comp in root.components() {
        if let std::path::Component::Normal(seg) = comp {
            if seg.to_string_lossy().to_ascii_lowercase() == TESTCODE_DIR {
                return RepoDataClass::External;
            }
        }
    }
    RepoDataClass::Production
}

// ============================================
// 门禁
// ============================================

/// 生产 graph.db 写入门禁（纯函数）。
///
/// - 数据根 = production：只允许 [`RepoDataClass::Production`]；`test` /
///   `external` 拒绝（Req 5.8 / 11.6 / 11.7）。
/// - 数据根 = test（基准数据根）：全部分类允许（testcode 只进基准数据根）。
///
/// 调用方必须在进入任何 snapshot/overlay/写路径**之前**调用；拒绝即不产生
/// 任何图谱数据（fail-closed）。
pub fn ensure_indexable(
    root_data_class: DataClass,
    repo_data_class: RepoDataClass,
) -> Result<(), DataClassGuardError> {
    if root_data_class == DataClass::Production && repo_data_class != RepoDataClass::Production {
        return Err(DataClassGuardError {
            code: E_REPO_NOT_PRODUCTION.to_string(),
            message: format!(
                "生产数据根拒绝为 data_class={} 的 repo 建 snapshot/写 graph.db \
                 （Req 5.8/11.6/11.7）；该 repo 只允许进入基准数据根",
                repo_data_class.as_str()
            ),
        });
    }
    Ok(())
}

/// daemon 入口便捷判定：解析进程数据根分类（`data_root.json` 标记，进程级
/// 缓存）后调用 [`ensure_indexable`]。
pub fn ensure_indexable_for_daemon(
    repo_data_class: RepoDataClass,
) -> Result<(), DataClassGuardError> {
    ensure_indexable(
        crate::daemon::guards::test_client_guard::daemon_data_class(),
        repo_data_class,
    )
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::data_root::DataClass;

    /// 生产 repo 在生产数据根放行
    #[test]
    fn production_repo_allowed_on_production_root() {
        assert!(ensure_indexable(DataClass::Production, RepoDataClass::Production).is_ok());
    }

    /// external 与 test repo 在生产数据根拒绝（Req 5.8 / 11.6），错误码稳定
    #[test]
    fn external_and_test_repos_rejected_on_production_root() {
        for repo in [RepoDataClass::External, RepoDataClass::Test] {
            let err = ensure_indexable(DataClass::Production, repo).unwrap_err();
            assert_eq!(err.code, E_REPO_NOT_PRODUCTION);
            assert!(
                err.message.contains(repo.as_str()),
                "错误信息应含 repo 分类: {}",
                err.message
            );
        }
    }

    /// 基准数据根放行全部分类（Req 11.7：testcode 只进基准数据根）
    #[test]
    fn benchmark_root_allows_all_repo_classes() {
        for repo in [
            RepoDataClass::Production,
            RepoDataClass::Test,
            RepoDataClass::External,
        ] {
            assert!(ensure_indexable(DataClass::Test, repo).is_ok());
        }
    }

    /// parse 与治理库 CHECK 三值一致；未知值不采信
    #[test]
    fn repo_data_class_parse_matches_governance_check() {
        assert_eq!(
            RepoDataClass::parse("production"),
            Some(RepoDataClass::Production)
        );
        assert_eq!(RepoDataClass::parse("test"), Some(RepoDataClass::Test));
        assert_eq!(
            RepoDataClass::parse("external"),
            Some(RepoDataClass::External)
        );
        assert_eq!(
            RepoDataClass::parse("  EXTERNAL "),
            Some(RepoDataClass::External),
            "去空白且大小写不敏感"
        );
        assert_eq!(RepoDataClass::parse("prod"), None, "治理 CHECK 只认三值");
        assert_eq!(RepoDataClass::parse(""), None);
        assert_eq!(RepoDataClass::parse("unknown"), None);
    }

    /// as_str ↔ parse 往返一致
    #[test]
    fn as_str_roundtrips() {
        for repo in [
            RepoDataClass::Production,
            RepoDataClass::Test,
            RepoDataClass::External,
        ] {
            assert_eq!(RepoDataClass::parse(repo.as_str()), Some(repo));
        }
    }

    /// testcode 路径段 → External（Req 11.7 / 17.11），Windows 大小写不敏感
    #[test]
    fn testcode_path_classifies_external() {
        assert_eq!(
            classify_repo_data_class(Path::new(
                "C:\\git_work\\callwarden\\testcode\\hermes-agent"
            )),
            RepoDataClass::External
        );
        assert_eq!(
            classify_repo_data_class(Path::new("/home/u/testcode/orca")),
            RepoDataClass::External
        );
        assert_eq!(
            classify_repo_data_class(Path::new("D:\\data\\TestCode\\x")),
            RepoDataClass::External,
            "Windows 大小写不敏感"
        );
    }

    /// 非 testcode 路径 → Production；子串不算路径段
    #[test]
    fn non_testcode_path_classifies_production() {
        assert_eq!(
            classify_repo_data_class(Path::new("C:\\git_work\\callwarden")),
            RepoDataClass::Production
        );
        assert_eq!(
            classify_repo_data_class(Path::new("/home/u/repo")),
            RepoDataClass::Production
        );
        assert_eq!(
            classify_repo_data_class(Path::new("/u/testcode2/repo")),
            RepoDataClass::Production,
            "`testcode2` 不是 testcode 段"
        );
        assert_eq!(
            classify_repo_data_class(Path::new("/u/mytestcode/repo")),
            RepoDataClass::Production,
            "`mytestcode` 不是 testcode 段"
        );
    }
}
