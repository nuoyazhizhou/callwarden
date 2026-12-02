//! 路径规范化属性测试（tasks.md 4.8）。
//!
//! - **Property 1: 路径规范化幂等（CP-01）** — `canonicalize_root(x)` 再作用于自身
//!   输出返回同一值；`canonicalize_rel_path` 同理。
//! - **Property 2: 写法无关（CP-02）** — 同一目录的大小写、分隔符、`\\?\` 前缀、
//!   尾斜杠、`.`/`..` 段、重复分隔符等写法收敛到同一 canonical path。
//!
//! **Validates: Requirements 9.1, 9.2**
//!
//! 本文件不引入 proptest（`Cargo.toml` 不在本 step 白名单），改用固定种子的
//! 确定性伪随机序列生成 128 轮输入；每轮都在真实临时目录上跑真实 realpath，
//! 因此覆盖的是 OS 语义而不是纯字符串假设。

use std::path::{Path, PathBuf};

use callwarden_core::daemon::identity::path_canon::{
    canonicalize_rel_path, canonicalize_root, normalize_canonical_string, Platform,
};

const ITERATIONS: usize = 128;

/// 固定种子 LCG（跨平台可复现，不依赖 rand crate）。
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

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next() as usize) % items.len()]
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next() as usize) % upper
    }
}

/// 在临时目录下造一条指定深度的目录链，返回其路径。
fn random_nested_dir(root: &Path, depth: usize) -> PathBuf {
    let mut current = root.to_path_buf();
    for level in 0..depth {
        let name = format!("lvl{}", level);
        current.push(name);
    }
    std::fs::create_dir_all(&current).expect("创建随机嵌套目录");
    current
}

/// 为同一目录生成一个等价写法。
fn spelling_variant(path: &Path, rng: &mut Lcg) -> String {
    let raw = path.to_string_lossy().to_string();
    let mut value = raw.clone();
    match rng.range(6) {
        0 => {
            // 尾斜杠 + 重复分隔符
            value = format!("{}//", value.trim_end_matches('/'));
        }
        1 => {
            // 尾随 `/.`
            value = format!("{}/.", value.trim_end_matches('/'));
        }
        2 => {
            // 反斜杠分隔：仅 Windows 视 `\` 为分隔符；POSIX 上 `\` 是合法文件名字符，
            // 改用「重复分隔符」保持等价性
            if cfg!(windows) {
                value = value.replace('/', "\\");
            } else {
                value = value.replace('/', "//");
            }
        }
        3 => {
            // 大小写变换（仅大小写不敏感平台合法）
            if Platform::host().is_case_insensitive() {
                value = value.to_ascii_uppercase();
            } else {
                value = format!("{}/./", value.trim_end_matches('/'));
            }
        }
        4 => {
            // 尾部插入 `<leaf>/../<leaf>`，解析后回到原目录
            let leaf = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            value = format!("{}/../{}", value.trim_end_matches('/'), leaf);
        }
        _ => {
            // Windows verbatim 前缀
            if cfg!(windows) && value.len() > 2 && value.as_bytes()[1] == b':' {
                value = format!("\\\\?\\{}", value);
            } else {
                value = format!("{}/", value.trim_end_matches('/'));
            }
        }
    }
    value
}

#[test]
fn cp01_canonicalize_root_is_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut rng = Lcg::new(0x5EED_0001);
    for _ in 0..ITERATIONS {
        let depth = 1 + rng.range(3);
        let nested = random_nested_dir(dir.path(), depth);
        let raw = nested.to_string_lossy().to_string();
        let once = canonicalize_root(&raw).expect("首次规范化");
        let twice = canonicalize_root(&once).expect("再次规范化");
        assert_eq!(once, twice, "CP-01：canonicalize_root 必须幂等（{raw}）");
    }
}

#[test]
fn cp01_canonicalize_rel_path_is_idempotent() {
    let mut rng = Lcg::new(0x5EED_0002);
    let segments = ["src", "daemon", "identity", "a.rs", "mod.rs", "x-y", "_z"];
    for _ in 0..ITERATIONS {
        let count = 1 + rng.range(4);
        let mut parts = Vec::with_capacity(count);
        for _ in 0..count {
            parts.push(*rng.pick(&segments));
        }
        let raw = parts.join("/");
        let once = canonicalize_rel_path(&raw).expect("首次规范化");
        let twice = canonicalize_rel_path(&once).expect("再次规范化");
        assert_eq!(once, twice, "CP-01：canonicalize_rel_path 必须幂等（{raw}）");
    }
}

#[test]
fn cp02_spelling_variants_converge() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut rng = Lcg::new(0x5EED_0003);
    for _ in 0..ITERATIONS {
        let depth = 1 + rng.range(3);
        let nested = random_nested_dir(dir.path(), depth);
        let expected = canonicalize_root(&nested.to_string_lossy()).expect("基准规范化");
        let variant = spelling_variant(&nested, &mut rng);
        let actual = canonicalize_root(&variant)
            .unwrap_or_else(|err| panic!("变体 {variant:?} 应可规范化: {err}"));
        assert_eq!(actual, expected, "CP-02：写法无关（变体 {variant:?}）");
    }
}

#[test]
fn cp02_unc_and_verbatim_normalization_is_stable() {
    // 纯字符串层（不触碰文件系统）：verbatim / UNC / 重复分隔符 / 尾斜杠
    let cases = [
        (r"\\?\C:\Git_Work\Callwarden\", "c:/git_work/callwarden"),
        (r"\??\C:\Git_Work", "c:/git_work"),
        (r"\\?\UNC\srv\share\dir", "//srv/share/dir"),
        ("C:/a//b///", "c:/a/b"),
    ];
    for (raw, expected) in cases {
        let once = normalize_canonical_string(raw, Platform::Windows);
        assert_eq!(once, expected, "input={raw}");
        assert_eq!(
            normalize_canonical_string(&once, Platform::Windows),
            once,
            "CP-01：字符串层同样幂等（{raw}）"
        );
    }
}
