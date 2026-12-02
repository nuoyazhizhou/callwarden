//! rel_path 属性测试（tasks.md 4.9）。
//!
//! - **Property 3: rel_path 永不为绝对路径（CP-03）** — 接受写入的 rel_path
//!   不以 `/` 开头、不匹配 `^[A-Za-z]:`、不含 `.` / `..` 段；绝对写法一律被
//!   `E_REL_PATH_ABSOLUTE`、穿越段一律被 `E_REL_PATH_TRAVERSAL` 拒绝。
//!
//! **Validates: Requirements 9.3, 9.4**
//!
//! 固定种子 LCG + 128 轮，不引入 proptest（`Cargo.toml` 不在本 step 白名单）。

use callwarden_core::daemon::identity::path_canon::{
    canonicalize_rel_path, E_REL_PATH_ABSOLUTE, E_REL_PATH_TRAVERSAL,
};
use callwarden_core::daemon::identity::rel_path_guard::{
    filter_scan_entries, scan_rel_path, validate_write_rel_path,
};

const ITERATIONS: usize = 128;

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next() as usize) % upper
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next() as usize) % items.len()]
    }
}

/// 断言某字符串满足 P1/P2（即「永不为绝对路径、无穿越段」）。
fn assert_relative_guarantees(value: &str) {
    assert!(!value.starts_with('/'), "CP-03：不得以 / 开头: {value:?}");
    assert!(
        !(value.len() >= 2 && value.as_bytes()[0].is_ascii_alphabetic() && value.as_bytes()[1] == b':'),
        "CP-03：不得含盘符前缀: {value:?}"
    );
    for segment in value.split('/') {
        assert!(!segment.is_empty(), "CP-03：不得含空段: {value:?}");
        assert_ne!(segment, ".", "CP-03：不得含 . 段: {value:?}");
        assert_ne!(segment, "..", "CP-03：不得含 .. 段: {value:?}");
    }
}

#[test]
fn cp03_accepted_rel_paths_are_never_absolute() {
    let mut rng = Lcg::new(0xC903_0001u64.wrapping_add(0));
    let segments = ["src", "daemon", "identity", "a.rs", "mod", "x-y", "_z", "UPPER"];
    for _ in 0..ITERATIONS {
        let count = 1 + rng.range(5);
        let mut parts = Vec::with_capacity(count);
        for _ in 0..count {
            parts.push(*rng.pick(&segments));
        }
        let raw = parts.join("/");
        let canonical = canonicalize_rel_path(&raw).expect("合法 rel_path 必须接受");
        assert_relative_guarantees(&canonical);
        assert_eq!(
            canonicalize_rel_path(&canonical).expect("幂等"),
            canonical,
            "CP-03：规范化结果再次规范化不变"
        );
    }
}

#[test]
fn cp03_absolute_spellings_are_rejected() {
    let mut rng = Lcg::new(0xC903_0002u64.wrapping_add(1));
    let absolute_tails = ["etc/passwd", "Windows/System32", "tmp/x", "x.rs"];
    for _ in 0..ITERATIONS {
        let tail = *rng.pick(&absolute_tails);
        let spellings = [
            format!("/{tail}"),
            format!("//{tail}"),
            format!("C:/{tail}"),
            format!("c:{tail}"),
            format!("d:\\{tail}"),
            format!("\\\\server\\share\\{tail}"),
        ];
        let raw = rng.pick(&spellings).clone();
        for canonicalizer in [canonicalize_rel_path, validate_write_rel_path] {
            let err = canonicalizer(&raw).expect_err(&raw);
            assert_eq!(
                err.code(),
                E_REL_PATH_ABSOLUTE,
                "CP-03：绝对写法必须拒绝（{raw}）"
            );
        }
    }
}

#[test]
fn cp03_traversal_segments_are_rejected() {
    let mut rng = Lcg::new(0xC903_0003u64.wrapping_add(2));
    let heads = ["", "src/", "a/b/", "./"];
    let bad = ["..", ".", "../x", "..\\x"];
    for _ in 0..ITERATIONS {
        let head = *rng.pick(&heads);
        let tail = *rng.pick(&bad);
        let raw = format!("{head}{tail}");
        for canonicalizer in [canonicalize_rel_path, validate_write_rel_path] {
            let err = canonicalizer(&raw).expect_err(&raw);
            assert_eq!(
                err.code(),
                E_REL_PATH_TRAVERSAL,
                "CP-03：穿越段必须拒绝（{raw}）"
            );
        }
    }
}

#[test]
fn cp03_scan_results_never_escape_root() {
    let root_dir = tempfile::tempdir().expect("root dir");
    let other_dir = tempfile::tempdir().expect("other dir");
    let canonical_root = callwarden_core::daemon::identity::path_canon::canonicalize_root(
        &root_dir.path().to_string_lossy(),
    )
    .expect("root canonical");

    for name in ["a.rs", "b/c.rs", "d/e/f.rs"] {
        let path = root_dir.path().join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, b"x").expect("write");
        let rel = scan_rel_path(&canonical_root, &path.to_string_lossy())
            .expect("root 内扫描结果必须接受");
        assert_relative_guarantees(&rel);
        assert_eq!(rel, name, "扫描结果应与相对路径一致");
    }

    let outside = other_dir.path().join("escape.rs");
    std::fs::write(&outside, b"x").expect("write");
    let err = scan_rel_path(&canonical_root, &outside.to_string_lossy())
        .expect_err("root 外扫描结果必须拒绝");
    assert_eq!(err.code(), E_REL_PATH_TRAVERSAL);

    let outcome = filter_scan_entries(
        &canonical_root,
        vec![
            outside.to_string_lossy().to_string(),
            root_dir.path().join("a.rs").to_string_lossy().to_string(),
        ],
    );
    assert_eq!(outcome.accepted, vec!["a.rs".to_string()]);
    assert_eq!(outcome.discarded.len(), 1);
    assert_eq!(outcome.discarded[0].code, E_REL_PATH_TRAVERSAL);
}
