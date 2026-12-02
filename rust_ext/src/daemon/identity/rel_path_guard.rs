//! rel_path 写入校验与扫描越界丢弃（design §5.3 P1–P4，Req 9.3, 9.4, 9.5）。
//!
//! # 冻结的接入点
//!
//! 符号检索确认的现行「文件路径写入」入口只有一个（阶段 1）：
//! `daemon::workspace::validate_refresh_rel_path`——它服务于
//! `workspace.refresh.plan` 的 manifest 分片（`files[].rel_path`），并在
//! `workspace.file.refresh` 的写入链路之前。本模块是该入口的唯一校验实现，
//! 入口已改为委托 [`validate_write_rel_path`]（错误码随之统一为 `E_REL_PATH_*`）。
//!
//! # 规则
//!
//! | 情形 | 结果 |
//! | ---- | ---- |
//! | 以 `/` 开头、`^[A-Za-z]:`、UNC `//`、任一段含 `:` | `E_REL_PATH_ABSOLUTE` |
//! | 含 `.` / `..` 段（含 `./` 开头） | `E_REL_PATH_TRAVERSAL` |
//! | 规范化后为空 | `E_REL_PATH_EMPTY` |
//! | 含 NUL 控制字符 | `E_REL_PATH_INVALID` |
//! | 扫描出的绝对路径解析后越出 root | 丢弃并记录 `E_REL_PATH_TRAVERSAL` |
//!
//! 由 `git ls-tree` / `git status` 产出的路径已满足 P1–P3，可直接使用（P4）；
//! 由文件系统扫描产出的路径必须经 [`scan_rel_path`] 折算，越界即拒绝。

use super::path_canon::{canonicalize_rel_path, canonicalize_root, PathError};
use super::register_decision::relative_under;

/// rel_path 含 NUL 等无法安全传给 OS 的字符。
pub const E_REL_PATH_INVALID: &str = "E_REL_PATH_INVALID";

/// 校验并规范化一个待写入的 rel_path（P1–P3）。
pub fn validate_write_rel_path(raw: &str) -> Result<String, PathError> {
    if raw.contains('\0') {
        return Err(PathError::new(
            E_REL_PATH_INVALID,
            format!("rel_path 含 NUL 字符: {:?}", raw),
        ));
    }
    let normalized = canonicalize_rel_path(raw)?;
    if let Some(segment) = normalized.split('/').find(|seg| seg.contains(':')) {
        // Windows 不允许文件名含 `:`；段内出现即盘符 / ADS 形式，按绝对路径拒绝
        return Err(PathError::new(
            super::path_canon::E_REL_PATH_ABSOLUTE,
            format!("rel_path 段含 ':'（盘符或 ADS 形式）: {:?}", segment),
        ));
    }
    Ok(normalized)
}

/// 把文件系统扫描出的绝对路径折算为 rel_path。
///
/// 先 realpath 再与 canonical root 比较，因此指向 root 之外的符号链接也会被
/// 判为越界；越界返回 `E_REL_PATH_TRAVERSAL`（Req 9.5）。
pub fn scan_rel_path(canonical_root: &str, scanned_path: &str) -> Result<String, PathError> {
    let canonical_scanned = canonicalize_root(scanned_path)?;
    if canonical_scanned == canonical_root {
        return Err(PathError::new(
            super::path_canon::E_REL_PATH_EMPTY,
            format!("扫描路径等于 root 本身: {:?}", scanned_path),
        ));
    }
    let relative = relative_under(canonical_root, &canonical_scanned).ok_or_else(|| {
        PathError::new(
            super::path_canon::E_REL_PATH_TRAVERSAL,
            format!(
                "扫描路径 {:?} 解析后越出 root {:?}，丢弃该条目",
                canonical_scanned, canonical_root
            ),
        )
    })?;
    validate_write_rel_path(&relative)
}

/// 被丢弃的扫描条目（调用方负责写日志/指标，库代码不直接打印）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscardedEntry {
    /// 原始扫描路径
    pub scanned_path: String,
    /// 稳定错误码（越界为 `E_REL_PATH_TRAVERSAL`）
    pub code: &'static str,
    /// 人类可读原因
    pub message: String,
}

/// 扫描结果过滤结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanFilterOutcome {
    /// 通过校验的 rel_path（已规范化，按输入顺序）
    pub accepted: Vec<String>,
    /// 越界或非法的条目（已丢弃并记录原因）
    pub discarded: Vec<DiscardedEntry>,
}

/// 过滤一批扫描结果：越界条目丢弃并记录 `E_REL_PATH_TRAVERSAL`（Req 9.5）。
pub fn filter_scan_entries<I>(canonical_root: &str, entries: I) -> ScanFilterOutcome
where
    I: IntoIterator<Item = String>,
{
    let mut outcome = ScanFilterOutcome::default();
    for entry in entries {
        match scan_rel_path(canonical_root, &entry) {
            Ok(rel_path) => outcome.accepted.push(rel_path),
            Err(err) => outcome.discarded.push(DiscardedEntry {
                scanned_path: entry,
                code: err.code(),
                message: err.message().to_string(),
            }),
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_absolute_forms() {
        for raw in ["/etc/passwd", "C:/Windows", "c:foo", r"\\server\share\x", "a/b:c"] {
            let err = validate_write_rel_path(raw).expect_err(raw);
            assert_eq!(
                err.code(),
                super::super::path_canon::E_REL_PATH_ABSOLUTE,
                "input={raw}"
            );
        }
    }

    #[test]
    fn rejects_traversal_and_empty() {
        for raw in ["../x", "a/../../b", "./a", "."] {
            let err = validate_write_rel_path(raw).expect_err(raw);
            assert_eq!(
                err.code(),
                super::super::path_canon::E_REL_PATH_TRAVERSAL,
                "input={raw}"
            );
        }
        assert_eq!(
            validate_write_rel_path("").expect_err("empty").code(),
            super::super::path_canon::E_REL_PATH_EMPTY
        );
    }

    #[test]
    fn rejects_nul_character() {
        let err = validate_write_rel_path("src/\0main.rs").expect_err("NUL");
        assert_eq!(err.code(), E_REL_PATH_INVALID);
    }

    #[test]
    fn accepts_and_normalizes_relative_paths() {
        assert_eq!(
            validate_write_rel_path("src\\daemon//mod.rs").unwrap(),
            "src/daemon/mod.rs"
        );
        // 幂等
        let once = validate_write_rel_path("src/daemon/mod.rs").unwrap();
        assert_eq!(validate_write_rel_path(&once).unwrap(), once);
    }

    #[test]
    fn scan_path_inside_root_is_relative() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = canonicalize_root(&dir.path().to_string_lossy()).expect("root");
        let nested = dir.path().join("src").join("main.rs");
        std::fs::create_dir_all(nested.parent().unwrap()).expect("mkdir");
        std::fs::write(&nested, b"fn main() {}").expect("write");
        assert_eq!(
            scan_rel_path(&root, &nested.to_string_lossy()).unwrap(),
            "src/main.rs"
        );
    }

    #[test]
    fn scan_path_outside_root_is_discarded_with_traversal_code() {
        let root_dir = tempfile::tempdir().expect("root dir");
        let other_dir = tempfile::tempdir().expect("other dir");
        let root = canonicalize_root(&root_dir.path().to_string_lossy()).expect("root");
        let outside = other_dir.path().join("escape.rs");
        std::fs::write(&outside, b"x").expect("write");

        let err = scan_rel_path(&root, &outside.to_string_lossy()).expect_err("越界必须拒绝");
        assert_eq!(
            err.code(),
            super::super::path_canon::E_REL_PATH_TRAVERSAL
        );

        let outcome = filter_scan_entries(
            &root,
            vec![
                outside.to_string_lossy().to_string(),
                root_dir.path().join("").to_string_lossy().to_string(),
            ],
        );
        assert!(outcome.accepted.is_empty(), "越界条目不得进入快照");
        assert_eq!(outcome.discarded.len(), 2);
        assert!(outcome
            .discarded
            .iter()
            .all(|entry| entry.code == super::super::path_canon::E_REL_PATH_TRAVERSAL
                || entry.code == super::super::path_canon::E_REL_PATH_EMPTY));
    }

    #[test]
    fn filter_keeps_inside_entries_in_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = canonicalize_root(&dir.path().to_string_lossy()).expect("root");
        let a = dir.path().join("a.rs");
        let b = dir.path().join("sub").join("b.rs");
        std::fs::create_dir_all(b.parent().unwrap()).expect("mkdir");
        std::fs::write(&a, b"a").expect("write a");
        std::fs::write(&b, b"b").expect("write b");

        let outcome = filter_scan_entries(
            &root,
            vec![a.to_string_lossy().to_string(), b.to_string_lossy().to_string()],
        );
        assert_eq!(outcome.accepted, vec!["a.rs".to_string(), "sub/b.rs".to_string()]);
        assert!(outcome.discarded.is_empty());
    }
}
