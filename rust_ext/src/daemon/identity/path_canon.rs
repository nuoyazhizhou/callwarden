//! 路径规范化（design §5.3 / §6.1，Req 9.1–9.4, 9.6, 9.8, 9.9）。
//!
//! 两个入口：
//! - [`canonicalize_root`]：把客户端送来的 workspace root 规范化为 canonical path（R1–R6）；
//! - [`canonicalize_rel_path`]：把 repo 内路径规范化为 rel_path（P1–P3）。
//!
//! # 规则（design §5.3）
//!
//! | 规则 | 内容 |
//! | ---- | ---- |
//! | R1 | 输入必须是绝对路径；相对路径直接拒绝 `E_PATH_NOT_ABSOLUTE`，不用 daemon cwd 解析 |
//! | R2 | realpath：解析符号链接、junction、`.`、`..`；Windows 用 `GetFinalPathNameByHandleW`（展开 8.3 短名） |
//! | R3 | 去掉 `\\?\`、`\??\`；`\\?\UNC\server\share` 转为 `//server/share` |
//! | R4 | `\` → `/`；合并连续 `/`（保留 UNC 前导 `//`） |
//! | R5 | Windows 整体 ASCII 小写；macOS 首版按大小写不敏感处理；Linux 保持原样 |
//! | R6 | 去掉尾部 `/`（根路径除外）；Unicode NFC |
//!
//! # macOS 大小写敏感性（Req 9.9，首版假设）
//!
//! macOS 上 APFS 默认大小写不敏感（但可格式化为敏感卷）。首版**统一按大小写不敏感**
//! 处理（见 [`host_is_case_insensitive`]），不做卷敏感性探测：宁可把敏感卷上两个仅大小写
//! 不同的目录合并成同一 canonical path（保守去重），也不产生同一目录的多份身份。
//! 该假设在阶段 5 存储引擎评估时复核。
//!
//! # 幂等与写法无关
//!
//! `canonicalize_root(canonicalize_root(x)) == canonicalize_root(x)`（CP-01）；
//! 同一目录的不同写法（大小写、分隔符、`\\?\` 前缀、尾斜杠、`.`/`..` 段、8.3 短名、
//! 符号链接）得到同一结果（CP-02）。已登记 root 的比较使用存储的 canonical 字符串，
//! 不重复 realpath（design §6.1）。

use std::fmt;

use unicode_normalization::UnicodeNormalization;

/// 登记 root 不是绝对路径（R1）。
pub const E_PATH_NOT_ABSOLUTE: &str = "E_PATH_NOT_ABSOLUTE";
/// 登记 root 不存在或不可访问（R2）。
pub const E_PATH_NOT_FOUND: &str = "E_PATH_NOT_FOUND";
/// rel_path 是绝对路径（P1）。
pub const E_REL_PATH_ABSOLUTE: &str = "E_REL_PATH_ABSOLUTE";
/// rel_path 含 `.` / `..` 段（P2）。
pub const E_REL_PATH_TRAVERSAL: &str = "E_REL_PATH_TRAVERSAL";
/// rel_path 规范化后为空。
pub const E_REL_PATH_EMPTY: &str = "E_REL_PATH_EMPTY";

/// 路径规范化错误（稳定错误码 + 人类可读消息）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathError {
    code: &'static str,
    message: String,
}

impl PathError {
    /// 构造身份服务错误（`identity` 各子模块共用同一错误结构，错误码由调用方给定）。
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// 稳定错误码（`E_` 前缀，见 `daemon::error_codes`）。
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// 人类可读消息（包含原始输入，便于定位客户端问题）。
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PathError {}

impl From<PathError> for super::super::dispatch::DaemonRpcError {
    fn from(err: PathError) -> Self {
        Self::new(err.code, err.message)
    }
}

/// 平台抽象：仅用于 R5 的大小写策略（便于跨平台单测）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
}

impl Platform {
    /// 当前编译目标平台。
    pub fn host() -> Self {
        if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Linux
        }
    }

    /// R5：该平台是否按大小写不敏感规范化路径。
    pub fn is_case_insensitive(self) -> bool {
        matches!(self, Platform::Windows | Platform::MacOs)
    }
}

/// 当前主机是否按大小写不敏感处理路径（Windows / macOS 首版假设）。
pub fn host_is_case_insensitive() -> bool {
    Platform::host().is_case_insensitive()
}

/// 规范化 workspace root（R1–R6）。
///
/// 失败返回 [`PathError`]，可直接 `?` 转换为 `DaemonRpcError`（同码传递）。
pub fn canonicalize_root(raw: &str) -> Result<String, PathError> {
    canonicalize_root_for(raw, Platform::host())
}

/// 指定平台策略的 [`canonicalize_root`]（测试与迁移工具用）。
pub fn canonicalize_root_for(raw: &str, platform: Platform) -> Result<String, PathError> {
    let path = std::path::Path::new(raw);
    if raw.is_empty() || !is_platform_absolute(path) {
        return Err(PathError::new(
            E_PATH_NOT_ABSOLUTE,
            format!("registration root is not an absolute path: {:?}", raw),
        ));
    }
    let real = os_realpath(raw).map_err(|err| {
        PathError::new(
            E_PATH_NOT_FOUND,
            format!("cannot resolve registration root {:?}: {}", raw, err),
        )
    })?;
    Ok(normalize_canonical_string(&real, platform))
}

/// 平台绝对路径判定（R1）。
///
/// Windows 上 `Path::is_absolute` 要求「盘符/UNC 前缀 + 根」，因此 `/foo`、`C:foo`
/// 都被拒绝（它们依赖 daemon 自身驱动器的 cwd，正是 R1 要禁止的隐式解析）。
fn is_platform_absolute(path: &std::path::Path) -> bool {
    path.is_absolute()
}

/// 纯字符串规范化（R3–R6）：不做文件系统访问，便于跨平台单测。
///
/// `case_insensitive = true` 时按 R5 做 ASCII 小写（Windows 盘符与路径、macOS 首版）。
pub fn normalize_canonical_string(real: &str, platform: Platform) -> String {
    let mut s = strip_verbatim_prefix(real);
    s = s.replace('\\', "/");
    s = collapse_slashes(&s);
    if platform.is_case_insensitive() {
        s = s.to_ascii_lowercase();
    }
    s = strip_trailing_slash_except_root(&s);
    s.nfc().collect()
}

/// R3：去掉 `\\?\`、`\??\` 前缀；`\\?\UNC\server\share` → `//server/share`。
fn strip_verbatim_prefix(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!("//{}", rest);
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return rest.to_string();
    }
    if let Some(rest) = s.strip_prefix(r"\??\") {
        return rest.to_string();
    }
    s.to_string()
}

/// R4：合并连续 `/`，但保留 UNC 的前导 `//`（否则 `//server/share` 会被压成 `/server`）。
fn collapse_slashes(s: &str) -> String {
    let (head, body) = if let Some(rest) = s.strip_prefix("//") {
        ("//", rest)
    } else {
        ("", s)
    };
    let mut out = String::with_capacity(s.len());
    out.push_str(head);
    let mut prev_slash = false;
    for ch in body.chars() {
        if ch == '/' {
            if prev_slash {
                continue;
            }
            prev_slash = true;
        } else {
            prev_slash = false;
        }
        out.push(ch);
    }
    if out.is_empty() && !head.is_empty() {
        return "/".to_string();
    }
    out
}

/// R6：去掉尾部 `/`，但保留根路径（`/`、`c:/`、UNC 根 `//server/share`）。
fn strip_trailing_slash_except_root(s: &str) -> String {
    if s == "/" {
        return s.to_string();
    }
    // 盘符根：`c:/`
    let bytes = s.as_bytes();
    if bytes.len() == 3 && bytes[1] == b':' && bytes[2] == b'/' {
        return s.to_string();
    }
    let trimmed = s.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_string();
    }
    // UNC 根 `//server/share` 去掉尾斜杠后仍是根，无需保留尾部斜杠
    trimmed.to_string()
}

/// 规范化 repo 内相对路径（P1–P3）。
///
/// P1 拒绝绝对路径写法（`/` 开头、`^[A-Za-z]:`、`//` 开头）；
/// P2 拒绝 `.` / `..` 段（含 `./` 开头）；P3 保留大小写并做 NFC。
pub fn canonicalize_rel_path(raw: &str) -> Result<String, PathError> {
    let s: String = raw
        .replace('\\', "/")
        .nfc()
        .collect::<String>()
        .to_string();
    if s.starts_with('/') || has_drive_prefix(&s) {
        return Err(PathError::new(
            E_REL_PATH_ABSOLUTE,
            format!("rel_path must be relative: {:?}", raw),
        ));
    }
    let mut segments: Vec<&str> = Vec::new();
    for seg in s.split('/') {
        if seg.is_empty() {
            continue;
        }
        if seg == "." || seg == ".." {
            return Err(PathError::new(
                E_REL_PATH_TRAVERSAL,
                format!("rel_path contains traversal segment: {:?}", raw),
            ));
        }
        segments.push(seg);
    }
    if segments.is_empty() {
        return Err(PathError::new(
            E_REL_PATH_EMPTY,
            format!("rel_path is empty after normalization: {:?}", raw),
        ));
    }
    Ok(segments.join("/"))
}

/// P1：`^[A-Za-z]:`（驱动器前缀，含 `c:foo` 这类驱动器相对写法）。
fn has_drive_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// R2：realpath。
///
/// - Windows：`CreateFileW` + `GetFinalPathNameByHandleW(FILE_NAME_NORMALIZED|VOLUME_NAME_DOS)`，
///   同时解析 junction、符号链接与 8.3 短名；
/// - 其他平台：`std::fs::canonicalize`。
#[cfg(windows)]
fn os_realpath(raw: &str) -> std::io::Result<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFinalPathNameByHandleW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    let wide: Vec<u16> = OsStr::new(raw)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut buf = vec![0u16; 32768];
    // SAFETY: 所有指针指向本函数内有效缓冲区；handle 在成功时由 CloseHandle 释放。
    unsafe {
        let handle = CreateFileW(
            wide.as_ptr(),
            0, // 只需要路径信息，不请求读写权限
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS, // 允许目录句柄
            std::ptr::null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        let len = GetFinalPathNameByHandleW(handle, buf.as_mut_ptr(), buf.len() as u32, 0);
        let err = if len == 0 {
            Some(std::io::Error::last_os_error())
        } else if len as usize > buf.len() {
            // 缓冲区不足：按需扩容重试一次
            buf.resize(len as usize + 1, 0);
            let len2 = GetFinalPathNameByHandleW(handle, buf.as_mut_ptr(), buf.len() as u32, 0);
            if len2 == 0 || len2 as usize > buf.len() {
                Some(std::io::Error::last_os_error())
            } else {
                let out = String::from_utf16_lossy(&buf[..len2 as usize]);
                CloseHandle(handle);
                return Ok(out);
            }
        } else {
            None
        };
        CloseHandle(handle);
        let text = String::from_utf16_lossy(&buf[..len as usize]);
        match err {
            Some(e) => Err(e),
            None => Ok(text),
        }
    }
}

#[cfg(not(windows))]
fn os_realpath(raw: &str) -> std::io::Result<String> {
    std::fs::canonicalize(raw).map(|p| p.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rel_path_rejects_absolute_and_traversal() {
        for raw in ["/etc/passwd", "\\\\server\\share\\x", "C:/Windows", "c:foo"] {
            let err = canonicalize_rel_path(raw).expect_err(raw);
            assert_eq!(err.code(), E_REL_PATH_ABSOLUTE, "input={raw}");
        }
        for raw in ["a/../b", "a/./b", "./a", "../a", "a/.."] {
            let err = canonicalize_rel_path(raw).expect_err(raw);
            assert_eq!(err.code(), E_REL_PATH_TRAVERSAL, "input={raw}");
        }
        assert_eq!(
            canonicalize_rel_path("a//b/").unwrap(),
            "a/b",
            "空段与尾斜杠被合并"
        );
        assert_eq!(
            canonicalize_rel_path("Src/Main.rs").unwrap(),
            "Src/Main.rs",
            "P3 保留大小写"
        );
        assert_eq!(
            canonicalize_rel_path(".").expect_err(".").code(),
            E_REL_PATH_TRAVERSAL
        );
        assert_eq!(
            canonicalize_rel_path("").expect_err("empty").code(),
            E_REL_PATH_EMPTY
        );
    }

    #[test]
    fn rel_path_is_idempotent() {
        let once = canonicalize_rel_path("a\\b//c").unwrap();
        assert_eq!(once, "a/b/c");
        assert_eq!(canonicalize_rel_path(&once).unwrap(), once);
    }

    #[test]
    fn rel_path_normalizes_to_nfc() {
        // U+0065 U+0301（e + 组合重音符）→ U+00E9（é）
        let input = "docs/e\u{0301}cole.md";
        assert_eq!(canonicalize_rel_path(input).unwrap(), "docs/\u{00E9}cole.md");
    }

    #[test]
    fn canonical_string_applies_r3_to_r6() {
        assert_eq!(
            normalize_canonical_string(r"\\?\C:\Git_Work\Callwarden\", Platform::Windows),
            "c:/git_work/callwarden"
        );
        assert_eq!(
            normalize_canonical_string(r"\??\C:\Temp", Platform::Windows),
            "c:/temp"
        );
        assert_eq!(
            normalize_canonical_string(r"\\?\UNC\server\share\dir", Platform::Windows),
            "//server/share/dir",
            "UNC 前导 // 必须保留"
        );
        assert_eq!(
            normalize_canonical_string("C:/Git_Work//Callwarden///", Platform::Linux),
            "C:/Git_Work/Callwarden",
            "Linux 保持大小写，仅合并分隔符"
        );
        assert_eq!(
            normalize_canonical_string("/var/lib/callwarden/", Platform::Linux),
            "/var/lib/callwarden"
        );
        assert_eq!(
            normalize_canonical_string("/", Platform::Linux),
            "/",
            "根路径保留"
        );
        assert_eq!(
            normalize_canonical_string("C:\\", Platform::Windows),
            "c:/",
            "盘符根保留尾斜杠"
        );
    }

    #[test]
    fn canonical_string_is_idempotent() {
        for (raw, platform) in [
            (r"\\?\C:\Git_Work\Callwarden\", Platform::Windows),
            ("/var/lib//callwarden/", Platform::Linux),
            (r"\\?\UNC\srv\share\", Platform::Windows),
        ] {
            let once = normalize_canonical_string(raw, platform);
            assert_eq!(normalize_canonical_string(&once, platform), once);
        }
    }

    #[test]
    fn relative_root_is_rejected() {
        for raw in ["", ".", "callwarden", "./callwarden", "../callwarden"] {
            let err = canonicalize_root(raw).expect_err(raw);
            assert_eq!(err.code(), E_PATH_NOT_ABSOLUTE, "input={raw:?}");
        }
    }

    #[test]
    fn missing_root_returns_not_found() {
        let missing = std::env::temp_dir().join("cw-adr-s1-path-canon-does-not-exist-12345");
        let raw = missing.to_string_lossy().to_string();
        let err = canonicalize_root(&raw).expect_err("不存在路径必须拒绝");
        assert_eq!(err.code(), E_PATH_NOT_FOUND);
    }

    #[test]
    fn canonicalize_root_is_idempotent_on_real_dir() {
        let dir = tempfile::tempdir().expect("tempdir");
        let raw = dir.path().to_string_lossy().to_string();
        let once = canonicalize_root(&raw).expect("首次规范化");
        let twice = canonicalize_root(&once).expect("再次规范化");
        assert_eq!(once, twice, "CP-01 幂等");
        assert!(!once.contains('\\'), "R4 分隔符统一为 /");
        assert!(!once.ends_with('/') || once == "/", "R6 去掉尾斜杠");
    }

    #[test]
    fn case_and_separator_spellings_converge() {
        let dir = tempfile::tempdir().expect("tempdir");
        let raw = dir.path().to_string_lossy().to_string();
        let canonical = canonicalize_root(&raw).expect("canonical");
        let mut alternate = raw.clone();
        if cfg!(windows) {
            alternate = alternate.to_ascii_uppercase();
        }
        if !alternate.ends_with('/') {
            alternate.push('/');
        }
        assert_eq!(
            canonicalize_root(&alternate).expect("alternate"),
            canonical,
            "CP-02 写法无关"
        );
    }
}
