//! 基准语料与基准数据根（tasks.md 23.2 / Requirements 14.2、11.7）
//!
//! design §7.2：语料固定在 commit 上（callwarden 自身、TokenSlim、`testcode/` 中的
//! hermes-agent / orca / GitNexus，外加一个合成的多 repo 固件 project），且**只在
//! 基准数据根（`data_class=test`）中索引**；Requirement 11.7 明确 `testcode/` 的第三方
//! 仓库不得进入生产图谱库。
//!
//! 本模块把这两条约束落成可执行代码：
//!
//! 1. [`CorpusManifest`]：读取 [`CORPUS_MANIFEST`]（`manifest.json`）并校验「固定 commit」
//!    ——pinned 条目只接受 40 位十六进制 commit 或 `synthetic:` 前缀，`not_cloned`
//!    条目必须没有 commit，且至少有一个 ≥2 个 C repo 的合成固件 project 带跨仓库头文件引用；
//! 2. [`BenchmarkDataRoot`]：解析/初始化基准数据根，拒绝生产数据根，标记文件
//!    `data_root.json` 必须声明 `data_class=test`（缺失时按基准根创建，已存在且为
//!    production 时 fail-closed）；
//! 3. [`materialize_synthetic_firmware`]：在基准数据根内生成多 repo C 固件语料
//!    （`fw-app/src/main.c` 跨仓库 include `../fw-core/include/fw_core.h`）。
//!
//! 本模块只操作基准数据根，**绝不写生产数据根**。

use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 清单文件（编译期嵌入，保证报告与清单同版本）
pub const CORPUS_MANIFEST: &str = include_str!("manifest.json");

/// 基准数据根的环境变量名（与清单声明一致）
pub const BENCH_ROOT_ENV: &str = "CW_ADR_BENCH_DATA_ROOT";

/// 数据根标记文件名（design §5.5）
pub const MARKER_FILE: &str = "data_root.json";

/// 基准语料的数据类
pub const DATA_CLASS_TEST: &str = "test";

/// 错误码：基准数据根与生产数据根重合
pub const E_BENCH_ROOT_PRODUCTION: &str = "E_BENCH_ROOT_PRODUCTION";
/// 错误码：数据根标记不是 test
pub const E_BENCH_ROOT_NOT_TEST: &str = "E_BENCH_ROOT_NOT_TEST";
/// 错误码：语料清单非法（含 commit 漂移）
pub const E_CORPUS_MANIFEST_INVALID: &str = "E_CORPUS_MANIFEST_INVALID";

/// 语料清单错误
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusError {
    /// 固定错误码
    pub code: &'static str,
    /// 人类可读原因
    pub message: String,
}

impl CorpusError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for CorpusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for CorpusError {}

// ============================================
// 语料清单
// ============================================

/// 基准数据根的声明（清单内）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BenchRootSpec {
    /// 覆盖用环境变量名
    pub env: String,
    /// Windows 默认值（含占位符，仅作文档）
    pub default_windows: String,
    /// Unix 默认值（仅作文档）
    pub default_unix: String,
    /// 标记文件名
    pub marker_file: String,
}

/// 一个语料条目
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpusEntry {
    /// 语料名（报告里的 label）
    pub label: String,
    /// `git` 或 `synthetic`
    pub kind: String,
    /// `pinned` 或 `not_cloned`
    pub status: String,
    /// 固定 commit；`not_cloned` 必须为空
    pub commit: Option<String>,
    /// 参与的 repo
    pub repos: Vec<String>,
    /// 大致文件数（仅文档，不参与判定）
    pub approx_files: u64,
    /// 来源说明
    pub source: String,
}

/// 合成多 repo project 的跨仓库头文件引用
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossInclude {
    /// 发起引用的 repo
    pub from: String,
    /// 相对 include 路径（必须指向另一个 repo 的头文件）
    pub header: String,
    /// 被引用的 repo
    pub to: String,
}

/// 合成多 repo 固件 project
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyntheticProject {
    /// project 名
    pub label: String,
    /// 固定为 `synthetic`
    pub kind: String,
    /// `pinned`
    pub status: String,
    /// 固定标识（`synthetic:` 前缀）
    pub commit: Option<String>,
    /// 参与 repo
    pub repos: Vec<String>,
    /// C repo 数（必须 ≥2）
    pub c_repos: u64,
    /// 跨仓库头文件引用
    pub cross_includes: Vec<CrossInclude>,
}

/// 语料清单根
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpusManifest {
    /// 清单 schema 版本
    pub schema_version: u32,
    /// 说明
    pub description: String,
    /// 数据类（必须为 test）
    pub data_class: String,
    /// 基准数据根声明
    pub benchmark_data_root: BenchRootSpec,
    /// git 语料
    pub corpus: Vec<CorpusEntry>,
    /// 合成 project
    pub synthetic_projects: Vec<SyntheticProject>,
}

impl CorpusManifest {
    /// 解析内嵌清单
    pub fn load() -> Result<Self, CorpusError> {
        let manifest: Self = serde_json::from_str(CORPUS_MANIFEST).map_err(|err| {
            CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                format!("manifest.json 解析失败: {err}"),
            )
        })?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// 校验固定 commit 与合成 project 约束
    pub fn validate(&self) -> Result<(), CorpusError> {
        if self.schema_version != 1 {
            return Err(CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                format!("schema_version 必须为 1，实际 {}", self.schema_version),
            ));
        }
        if self.data_class != DATA_CLASS_TEST {
            return Err(CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                format!(
                    "语料只能声明 data_class={DATA_CLASS_TEST}，实际 {}",
                    self.data_class
                ),
            ));
        }
        if self.benchmark_data_root.marker_file != MARKER_FILE {
            return Err(CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                format!(
                    "marker_file 必须为 {MARKER_FILE}，实际 {}",
                    self.benchmark_data_root.marker_file
                ),
            ));
        }
        if self.corpus.is_empty() {
            return Err(CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                "corpus 不得为空",
            ));
        }

        for entry in &self.corpus {
            if entry.label.trim().is_empty() || entry.repos.is_empty() {
                return Err(CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    format!("语料条目 label/repos 不得为空: {entry:?}"),
                ));
            }
            match (entry.status.as_str(), entry.commit.as_deref()) {
                ("pinned", Some(commit)) => check_fixed_commit(&entry.label, commit)?,
                ("pinned", None) => {
                    return Err(CorpusError::new(
                        E_CORPUS_MANIFEST_INVALID,
                        format!("语料 {} 标记 pinned 但缺少 commit", entry.label),
                    ))
                }
                ("not_cloned", None) => {}
                ("not_cloned", Some(commit)) => {
                    return Err(CorpusError::new(
                        E_CORPUS_MANIFEST_INVALID,
                        format!(
                            "语料 {} 标记 not_cloned 却带 commit {commit}（不得用分支/未克隆语料评估）",
                            entry.label
                        ),
                    ))
                }
                (other, _) => {
                    return Err(CorpusError::new(
                        E_CORPUS_MANIFEST_INVALID,
                        format!("语料 {} 的 status 非法: {other}", entry.label),
                    ))
                }
            }
        }

        let firmware = self
            .synthetic_projects
            .iter()
            .find(|project| project.c_repos >= 2);
        let Some(firmware) = firmware else {
            return Err(CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                "缺少 ≥2 个 C repo 的合成多 repo 固件 project（design §7.2）",
            ));
        };
        if firmware.cross_includes.is_empty() {
            return Err(CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                format!(
                    "合成 project {} 必须包含跨仓库头文件引用",
                    firmware.label
                ),
            ));
        }
        for cross in &firmware.cross_includes {
            if !cross.header.ends_with(".h") {
                return Err(CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    format!("跨仓库引用必须指向头文件: {}", cross.header),
                ));
            }
            if !firmware.repos.contains(&cross.from) || !firmware.repos.contains(&cross.to) {
                return Err(CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    format!(
                        "跨仓库引用 {} -> {} 的 repo 不在合成 project 的 repos 中",
                        cross.from, cross.to
                    ),
                ));
            }
            if cross.from == cross.to {
                return Err(CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    format!("跨仓库引用不得指向自身: {}", cross.from),
                ));
            }
        }
        Ok(())
    }

    /// 本轮可参与评估的固定语料（`pinned`）
    pub fn pinned_entries(&self) -> Vec<&CorpusEntry> {
        self.corpus
            .iter()
            .filter(|entry| entry.status == "pinned")
            .collect()
    }

    /// 本轮可参与评估的合成 project
    pub fn pinned_synthetic_projects(&self) -> Vec<&SyntheticProject> {
        self.synthetic_projects
            .iter()
            .filter(|project| project.status == "pinned")
            .collect()
    }
}

/// 固定 commit 规则：40 位十六进制，或 `synthetic:` 前缀的合成标识
fn check_fixed_commit(label: &str, commit: &str) -> Result<(), CorpusError> {
    if let Some(tag) = commit.strip_prefix("synthetic:") {
        if tag.trim().is_empty() {
            return Err(CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                format!("语料 {label} 的合成标识为空"),
            ));
        }
        return Ok(());
    }
    let valid = commit.len() == 40 && commit.chars().all(|ch| ch.is_ascii_hexdigit());
    if !valid {
        return Err(CorpusError::new(
            E_CORPUS_MANIFEST_INVALID,
            format!("语料 {label} 的 commit 不是固定 40 位十六进制: {commit}"),
        ));
    }
    Ok(())
}

// ============================================
// 基准数据根（data_class=test）
// ============================================

/// 数据根标记文件内容
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRootMarker {
    /// `production` 或 `test`
    pub data_class: String,
    /// 创建者
    pub created_by: String,
    /// 创建时间（Unix 秒）
    pub created_at: u64,
}

/// 基准数据根：数据类固定为 `test`，且不得与生产数据根重合
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchmarkDataRoot {
    root: PathBuf,
}

impl BenchmarkDataRoot {
    /// 从 `CW_ADR_BENCH_DATA_ROOT` 解析；未设置时用平台默认值
    pub fn from_env() -> Result<Self, CorpusError> {
        let root = match std::env::var_os(BENCH_ROOT_ENV) {
            Some(raw) if !raw.is_empty() => PathBuf::from(raw),
            _ => default_bench_root().ok_or_else(|| {
                CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    "无法确定用户主目录；请显式设置 CW_ADR_BENCH_DATA_ROOT",
                )
            })?,
        };
        Self::open(root)
    }

    /// 打开（必要时初始化）基准数据根。
    ///
    /// - 与生产数据根重合（相同或位于其内）→ [`E_BENCH_ROOT_PRODUCTION`]；
    /// - 标记文件已存在但 `data_class != test` → [`E_BENCH_ROOT_NOT_TEST`]，
    ///   **不覆盖**原标记；
    /// - 标记缺失 → 按基准根创建 `data_class=test` 标记。
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, CorpusError> {
        let root = root.into();
        for production in production_roots() {
            if is_within(&root, &production) {
                return Err(CorpusError::new(
                    E_BENCH_ROOT_PRODUCTION,
                    format!(
                        "基准数据根 {} 与生产数据根 {} 重合（Req 11.7 禁止）",
                        root.display(),
                        production.display()
                    ),
                ));
            }
        }

        std::fs::create_dir_all(&root).map_err(|err| {
            CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                format!("创建基准数据根 {}: {err}", root.display()),
            )
        })?;

        let marker_path = root.join(MARKER_FILE);
        if marker_path.exists() {
            let raw = std::fs::read_to_string(&marker_path).map_err(|err| {
                CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    format!("读取 {}: {err}", marker_path.display()),
                )
            })?;
            let marker: DataRootMarker = serde_json::from_str(&raw).map_err(|err| {
                CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    format!("解析 {}: {err}", marker_path.display()),
                )
            })?;
            if marker.data_class != DATA_CLASS_TEST {
                return Err(CorpusError::new(
                    E_BENCH_ROOT_NOT_TEST,
                    format!(
                        "基准数据根 {} 的标记为 {}，不是 {}（拒绝在非测试根上建基准）",
                        root.display(),
                        marker.data_class,
                        DATA_CLASS_TEST
                    ),
                ));
            }
        } else {
            let marker = DataRootMarker {
                data_class: DATA_CLASS_TEST.to_string(),
                created_by: "adr-benchmark-harness".to_string(),
                created_at: now_unix(),
            };
            let body = serde_json::to_string_pretty(&marker).map_err(|err| {
                CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    format!("序列化数据根标记: {err}"),
                )
            })?;
            std::fs::write(&marker_path, format!("{body}\n")).map_err(|err| {
                CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    format!("写 {}: {err}", marker_path.display()),
                )
            })?;
        }
        Ok(Self { root })
    }

    /// 数据根路径
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// 数据类（恒为 test）
    pub fn data_class(&self) -> &'static str {
        DATA_CLASS_TEST
    }

    /// 某语料在本轮基准中的索引目录
    pub fn corpus_dir(&self, label: &str) -> PathBuf {
        self.root.join("corpus").join(label)
    }
}

/// 平台默认基准数据根：与生产数据根 `%USERPROFILE%\.callwarden` 平级
pub fn default_bench_root() -> Option<PathBuf> {
    let home = home_dir()?;
    Some(home.join(".callwarden-bench"))
}

/// 生产数据根（design §5.5、Req 11.4）：用户目录 `.callwarden` 与遗留 Linux 风格路径
pub fn production_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = home_dir() {
        roots.push(home.join(".callwarden"));
    }
    #[cfg(windows)]
    roots.push(PathBuf::from(r"C:\var\lib\callwarden"));
    #[cfg(not(windows))]
    roots.push(PathBuf::from("/var/lib/callwarden"));
    roots
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|raw| !raw.is_empty())
        .map(PathBuf::from)
}

/// 组件级包含判定（大小写不敏感，避免 `\.callwarden-bench` 被 `\.callwarden` 前缀误伤）
fn is_within(child: &Path, parent: &Path) -> bool {
    let child = normalized_components(child);
    let parent = normalized_components(parent);
    !parent.is_empty() && child.len() >= parent.len() && child[..parent.len()] == parent[..]
}

fn normalized_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| match component {
            Component::Prefix(prefix) => {
                Some(prefix.as_os_str().to_string_lossy().to_lowercase())
            }
            Component::RootDir => Some("/".to_string()),
            Component::Normal(part) => Some(part.to_string_lossy().to_lowercase()),
            Component::CurDir | Component::ParentDir => None,
        })
        .collect()
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

// ============================================
// 多 repo 固件合成语料
// ============================================

/// 已生成的合成固件语料
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntheticFirmware {
    /// 语料根（基准数据根内）
    pub root: PathBuf,
    /// 两个 C repo 的根
    pub repos: Vec<PathBuf>,
}

/// 在基准数据根内生成「两个 C repo 通过头文件互相引用」的固件 project。
///
/// 产物：
///
/// ```text
/// <root>/multi-repo-firmware/fw-core/include/fw_core.h
/// <root>/multi-repo-firmware/fw-core/src/core.c
/// <root>/multi-repo-firmware/fw-app/include/app.h
/// <root>/multi-repo-firmware/fw-app/src/main.c   # include "../fw-core/include/fw_core.h"
/// ```
pub fn materialize_synthetic_firmware(
    data_root: &BenchmarkDataRoot,
) -> Result<SyntheticFirmware, CorpusError> {
    let project_root = data_root.corpus_dir("multi-repo-firmware");
    let core = project_root.join("fw-core");
    let app = project_root.join("fw-app");

    let files: [(PathBuf, &str); 4] = [
        (
            core.join("include").join("fw_core.h"),
            "#ifndef FW_CORE_H\n#define FW_CORE_H\n\nint fw_core_init(void);\n\n#endif\n",
        ),
        (
            core.join("src").join("core.c"),
            "#include \"../include/fw_core.h\"\n\nint fw_core_init(void) { return 0; }\n",
        ),
        (
            app.join("include").join("app.h"),
            "#ifndef APP_H\n#define APP_H\n\nvoid app_run(void);\n\n#endif\n",
        ),
        (
            app.join("src").join("main.c"),
            "#include \"../include/app.h\"\n#include \"../../fw-core/include/fw_core.h\"\n\nvoid app_run(void) { (void)fw_core_init(); }\n",
        ),
    ];

    for (path, body) in files {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| {
                CorpusError::new(
                    E_CORPUS_MANIFEST_INVALID,
                    format!("创建 {}: {err}", parent.display()),
                )
            })?;
        }
        std::fs::write(&path, body).map_err(|err| {
            CorpusError::new(
                E_CORPUS_MANIFEST_INVALID,
                format!("写 {}: {err}", path.display()),
            )
        })?;
    }

    Ok(SyntheticFirmware {
        root: project_root,
        repos: vec![core, app],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 内嵌清单可解析且通过全部固定性校验
    #[test]
    fn manifest_is_valid_and_uses_fixed_commits() {
        let manifest = CorpusManifest::load().expect("清单必须合法");
        assert_eq!(manifest.schema_version, 1);
        assert_eq!(manifest.data_class, DATA_CLASS_TEST);
        assert_eq!(manifest.benchmark_data_root.marker_file, MARKER_FILE);

        let pinned = manifest.pinned_entries();
        assert_eq!(pinned.len(), 4, "4 个已固定 commit 的 git 语料");
        for entry in pinned {
            let commit = entry.commit.as_deref().expect("pinned 必有 commit");
            assert_eq!(commit.len(), 40, "{} 的 commit 必须是 40 位", entry.label);
            assert!(
                commit.chars().all(|ch| ch.is_ascii_hexdigit()),
                "{} 的 commit 必须是十六进制",
                entry.label
            );
        }
        let unpinned: Vec<&str> = manifest
            .corpus
            .iter()
            .filter(|entry| entry.status != "pinned")
            .map(|entry| entry.label.as_str())
            .collect();
        assert_eq!(unpinned, vec!["tokenslim"], "未克隆语料必须显式登记");

        let firmware = manifest
            .pinned_synthetic_projects()
            .into_iter()
            .find(|project| project.c_repos >= 2)
            .expect("必须有 ≥2 C repo 的合成 project");
        assert_eq!(firmware.repos.len(), 2);
        assert_eq!(firmware.cross_includes.len(), 1);
        assert!(firmware.cross_includes[0].header.ends_with(".h"));
    }

    /// commit 漂移（分支名 / 短 hash）必须被拒绝
    #[test]
    fn drifting_commit_is_rejected() {
        let mut manifest = CorpusManifest::load().expect("清单");
        manifest.corpus[0].commit = Some("main".to_string());
        let err = manifest.validate().expect_err("分支名必须被拒绝");
        assert_eq!(err.code, E_CORPUS_MANIFEST_INVALID);
        assert!(err.message.contains("40 位十六进制"), "{err}");

        manifest.corpus[0].commit = Some("43deccd".to_string());
        let err = manifest.validate().expect_err("短 hash 必须被拒绝");
        assert_eq!(err.code, E_CORPUS_MANIFEST_INVALID);

        manifest.corpus[0].commit = None;
        let err = manifest.validate().expect_err("pinned 缺 commit 必须被拒绝");
        assert_eq!(err.code, E_CORPUS_MANIFEST_INVALID);
    }

    /// 合成 project 的跨仓库引用必须指向另一个 repo 的头文件
    #[test]
    fn synthetic_cross_include_must_point_to_other_repo_header() {
        let mut manifest = CorpusManifest::load().expect("清单");
        let project = manifest
            .synthetic_projects
            .iter_mut()
            .find(|project| project.c_repos >= 2)
            .expect("合成 project");
        project.cross_includes[0].from = "fw-core".to_string();
        project.cross_includes[0].to = "fw-core".to_string();
        let err = manifest.validate().expect_err("自引用必须被拒绝");
        assert_eq!(err.code, E_CORPUS_MANIFEST_INVALID);

        let mut manifest = CorpusManifest::load().expect("清单");
        let project = manifest
            .synthetic_projects
            .iter_mut()
            .find(|project| project.c_repos >= 2)
            .expect("合成 project");
        project.cross_includes[0].header = "fw_core.c".to_string();
        assert!(manifest.validate().is_err(), "非头文件引用必须被拒绝");
    }

    /// 基准数据根：初始化 test 标记、可重复打开、不触碰生产根
    #[test]
    fn benchmark_root_initializes_test_marker() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path().join("bench");
        let bench = BenchmarkDataRoot::open(&root).expect("初始化基准根");
        assert_eq!(bench.data_class(), "test");
        let marker_raw = std::fs::read_to_string(root.join(MARKER_FILE)).expect("标记文件");
        let marker: DataRootMarker = serde_json::from_str(&marker_raw).expect("标记可解析");
        assert_eq!(marker.data_class, DATA_CLASS_TEST);
        assert_eq!(marker.created_by, "adr-benchmark-harness");

        let reopened = BenchmarkDataRoot::open(&root).expect("重复打开");
        assert_eq!(reopened.path(), bench.path());
        assert_eq!(bench.corpus_dir("callwarden"), root.join("corpus").join("callwarden"));
    }

    /// 标记为 production 的根必须被拒绝，且原标记不被覆盖
    #[test]
    fn production_marker_is_rejected_without_overwrite() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path().join("prod-like");
        std::fs::create_dir_all(&root).expect("建目录");
        let marker_path = root.join(MARKER_FILE);
        std::fs::write(&marker_path, "{\"data_class\":\"production\",\"created_by\":\"t\",\"created_at\":1}\n")
            .expect("写标记");

        let err = BenchmarkDataRoot::open(&root).expect_err("production 标记必须拒绝");
        assert_eq!(err.code, E_BENCH_ROOT_NOT_TEST);
        let raw = std::fs::read_to_string(&marker_path).expect("标记仍在");
        assert!(raw.contains("production"), "拒绝时不得覆盖原标记: {raw}");
    }

    /// 生产数据根本身（及子目录）必须被拒绝，且不创建任何文件
    #[test]
    fn production_root_is_rejected_without_side_effects() {
        let production = production_roots()
            .into_iter()
            .next()
            .expect("本机必须有用户主目录");
        let marker_before = production.join(MARKER_FILE).exists();
        let err = BenchmarkDataRoot::open(&production).expect_err("生产根必须拒绝");
        assert_eq!(err.code, E_BENCH_ROOT_PRODUCTION);
        assert_eq!(
            marker_before,
            production.join(MARKER_FILE).exists(),
            "拒绝时不得在生产根创建标记"
        );

        let nested = production.join("bench-inside-production");
        let err = BenchmarkDataRoot::open(&nested).expect_err("生产根子目录必须拒绝");
        assert_eq!(err.code, E_BENCH_ROOT_PRODUCTION);
        assert!(!nested.exists(), "拒绝时不得创建目录");
    }

    /// 合成固件语料：两个 C repo，app 跨仓库 include core 的头文件
    #[test]
    fn synthetic_firmware_has_cross_repo_include() {
        let dir = tempfile::tempdir().expect("临时目录");
        let bench = BenchmarkDataRoot::open(dir.path().join("bench")).expect("基准根");
        let firmware = materialize_synthetic_firmware(&bench).expect("生成固件语料");
        assert_eq!(firmware.repos.len(), 2);
        assert!(firmware.root.starts_with(bench.path()), "只能写在基准数据根内");

        let main_c = std::fs::read_to_string(firmware.repos[1].join("src").join("main.c"))
            .expect("main.c 必须存在");
        assert!(
            main_c.contains("../fw-core/include/fw_core.h"),
            "app 必须跨仓库 include core 头文件: {main_c}"
        );
        let core_h = firmware.repos[0].join("include").join("fw_core.h");
        assert!(core_h.exists(), "core 头文件必须存在");
    }
}
