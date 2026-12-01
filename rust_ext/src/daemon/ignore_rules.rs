//! 忽略规则唯一实现（design §7，Req 7.6）。
//!
//! 阶段 1 起，snapshot 生成与文件扫描的忽略判定只允许走本模块；Python
//! `analyzers/ignore_spec.py` 与 Rust CLI（`cli::status` / `daemon::fs_handlers`）
//! 中的既有副本保留到阶段 4 一并删除（本文件是它们的目标收敛点）。
//!
//! # 语法（gitignore 子集）
//!
//! | 写法 | 语义 |
//! | ---- | ---- |
//! | `name` / `*.pyc` | 匹配任意深度**同名段**（basename 规则） |
//! | `dir/` | 目录规则：匹配任意深度的同名目录段，其下所有文件一并忽略 |
//! | `/build/` | 锚定规则：只匹配仓库根下的 `build/` |
//! | `src/**/*.pb.go` | 含 `/` 即锚定；`**` 跨目录、`*` 不跨 `/`、`?` 单字符 |
//! | `!keep.log` | 否定规则（后出现的规则覆盖先出现的） |
//!
//! 简化点（与 git 的差异，均按「更保守地纳入索引」处理）：否定规则不区分
//! 「父目录被排除时的 re-include」；空段与 `#` 注释行按 gitignore 语义跳过。
//!
//! # 默认基线
//!
//! [`DEFAULT_BASELINE`] 含 `.venv*/` 与 `venv*/`（Req 7.6 显式要求，覆盖
//! `.venv`、`.venv311`、`venv2` 等变体），并与现行 Rust CLI 默认清单保持一致。
//!
//! # 指纹
//!
//! [`IgnoreRules::ignore_rules_hash`] 是规则集（含默认基线）的 SHA-256，
//! 供 `snapshots.ignore_rules_hash` 使用：同一规则集 → 同一 hash → 同一 tree
//! 的 snapshot 可复用（Req 7.1）。

use std::path::Path;

use sha2::{Digest, Sha256};

/// 默认忽略基线（含 Req 7.6 要求的 `.venv*/` 与 `venv*/`）。
pub const DEFAULT_BASELINE: &[&str] = &[
    ".git/",
    "node_modules/",
    ".next/",
    "__pycache__/",
    ".venv*/",
    "venv*/",
    "env/",
    ".tox/",
    "*.egg-info/",
    "target/",
    "dist/",
    "build/",
    "out/",
    "output/",
    "outputs/",
    "obj/",
    "bin/",
    "rootfs/",
    "staging/",
    "sysroot/",
    "ccache/",
    "prebuilt/",
    "prebuilts/",
    "blob/",
    "toolchain/",
    "toolchains/",
    "ndk/",
    "jdk/",
    "thirdParty/",
    "third_party/",
    "vendor/",
    "autogen/",
    "auto_gen/",
    "generated/",
    "gen/",
    "generated_src/",
    "proto_gen/",
    "protobuf_gen/",
    "grpc_gen/",
    "moc/",
    "*.pb.cc",
    "*.pb.h",
    "*.pb.go",
    "*_pb2.py",
    "*_pb2.pyi",
    "*_pb2_grpc.py",
    "*.grpc.cc",
    "*.grpc.h",
    "moc_*.cpp",
    "ui_*.h",
    "qrc_*.cpp",
    "*.pyc",
    "*.pyo",
    ".repo/",
];

/// 单条已编译规则。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    /// 去掉 `!`、前导 `/`、尾部 `/` 后的模式
    pattern: String,
    /// `!` 前缀：重新纳入索引
    negated: bool,
    /// 尾部 `/`：只匹配目录
    dir_only: bool,
    /// 含 `/`：锚定到 root；否则按段名匹配
    anchored: bool,
}

/// 编译后的忽略规则集。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoreRules {
    rules: Vec<Rule>,
    hash: String,
}

impl IgnoreRules {
    /// 仅默认基线（无仓库级 ignore 文件）。
    pub fn default_baseline() -> Self {
        Self::from_patterns(DEFAULT_BASELINE.iter().map(|p| p.to_string()))
    }

    /// 由模式列表编译规则集（输入顺序即优先级，后者覆盖前者）。
    pub fn from_patterns<I>(patterns: I) -> Self
    where
        I: IntoIterator<Item = String>,
    {
        let mut rules = Vec::new();
        let mut canonical: Vec<String> = Vec::new();
        for raw in patterns {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let negated = trimmed.starts_with('!');
            let mut pattern = trimmed.trim_start_matches('!').to_string();
            let dir_only = pattern.ends_with('/');
            pattern = pattern.trim_end_matches('/').to_string();
            if pattern.is_empty() {
                continue;
            }
            let anchored = pattern.starts_with('/') || pattern.contains('/');
            let pattern = pattern.trim_start_matches('/').to_string();
            canonical.push(format!(
                "{}{}{}",
                if negated { "!" } else { "" },
                pattern,
                if dir_only { "/" } else { "" }
            ));
            rules.push(Rule {
                pattern,
                negated,
                dir_only,
                anchored,
            });
        }
        let mut hasher = Sha256::new();
        for line in &canonical {
            hasher.update(line.as_bytes());
            hasher.update(b"\n");
        }
        let hash = format!("{:x}", hasher.finalize());
        Self { rules, hash }
    }

    /// 默认基线 + 仓库根 `.gitignore` + `.callwardenignore`（后者覆盖前者）。
    ///
    /// 只读取 root 下的两个契约文件；读失败按「无该文件」处理（不阻断索引）。
    pub fn load_for_workspace(root: &Path) -> Self {
        let mut patterns: Vec<String> = DEFAULT_BASELINE.iter().map(|p| p.to_string()).collect();
        for fname in [".gitignore", ".callwardenignore"] {
            if let Ok(text) = std::fs::read_to_string(root.join(fname)) {
                patterns.extend(text.lines().map(|line| line.to_string()));
            }
        }
        Self::from_patterns(patterns)
    }

    /// 规则集指纹（`snapshots.ignore_rules_hash`）。
    pub fn ignore_rules_hash(&self) -> &str {
        &self.hash
    }

    /// 已编译规则条数（含默认基线，便于诊断）。
    pub fn rules_len(&self) -> usize {
        self.rules.len()
    }

    /// `rel_path` 是否被忽略。`is_dir` 用于区分同名文件与目录（`dir/` 规则）。
    pub fn is_ignored(&self, rel_path: &str, is_dir: bool) -> bool {
        let path = rel_path.replace('\\', "/");
        let path = path.trim_matches('/');
        if path.is_empty() {
            return false;
        }
        let segments: Vec<&str> = path.split('/').filter(|seg| !seg.is_empty()).collect();
        if segments.is_empty() {
            return false;
        }
        let mut ignored = false;
        for rule in &self.rules {
            if rule_matches(rule, &segments, is_dir) {
                ignored = !rule.negated;
            }
        }
        ignored
    }
}

/// 单条规则是否命中该路径。
fn rule_matches(rule: &Rule, segments: &[&str], is_dir: bool) -> bool {
    if rule.anchored {
        // 锚定：对每个前缀（目录）+ 全路径（文件或目录）尝试匹配
        for len in 1..=segments.len() {
            let is_full = len == segments.len();
            if rule.dir_only && is_full && !is_dir {
                continue;
            }
            let candidate = segments[..len].join("/");
            if glob_match(&rule.pattern, &candidate) {
                return true;
            }
        }
        return false;
    }
    // basename：任意一段匹配即命中（目录规则同样作用于该段之下的所有文件）
    for (idx, segment) in segments.iter().enumerate() {
        let is_full = idx + 1 == segments.len();
        if rule.dir_only && is_full && !is_dir {
            continue;
        }
        if glob_match(&rule.pattern, segment) {
            return true;
        }
    }
    false
}

/// `*` 不跨 `/`，`**` 跨 `/`，`?` 匹配单个非 `/` 字符。
fn glob_match(pattern: &str, text: &str) -> bool {
    glob_match_bytes(pattern.as_bytes(), text.as_bytes())
}

fn glob_match_bytes(pattern: &[u8], text: &[u8]) -> bool {
    if pattern.is_empty() {
        return text.is_empty();
    }
    match pattern[0] {
        b'*' => {
            if pattern.len() >= 2 && pattern[1] == b'*' {
                let rest = &pattern[2..];
                let rest = rest.strip_prefix(b"/").unwrap_or(rest);
                // `**` 可匹配任意（含空、跨段）前缀
                for i in 0..=text.len() {
                    if glob_match_bytes(rest, &text[i..]) {
                        return true;
                    }
                }
                false
            } else {
                let rest = &pattern[1..];
                if glob_match_bytes(rest, text) {
                    return true;
                }
                for i in 0..text.len() {
                    if text[i] == b'/' {
                        break;
                    }
                    if glob_match_bytes(rest, &text[i + 1..]) {
                        return true;
                    }
                }
                false
            }
        }
        b'?' => {
            !text.is_empty() && text[0] != b'/' && glob_match_bytes(&pattern[1..], &text[1..])
        }
        byte => !text.is_empty() && text[0] == byte && glob_match_bytes(&pattern[1..], &text[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_covers_virtualenv_variants() {
        // Req 7.6 显式要求：`.venv*/` 与 `venv*/`
        let rules = IgnoreRules::default_baseline();
        for dir in [".venv", ".venv311", ".venv-backup", "venv", "venv2"] {
            assert!(rules.is_ignored(dir, true), "{dir} 应被默认基线忽略");
        }
        assert!(
            rules.is_ignored(".venv/lib/python3.14/site-packages/x.py", false),
            "venv 内文件随目录被忽略"
        );
        assert!(rules.is_ignored("rust_ext/src/.venv/x.py", false), "任意深度生效");
        assert!(!rules.is_ignored("src/main.rs", false));
        assert!(!rules.is_ignored("venv_not_a_dir.rs", false));
    }

    #[test]
    fn dir_rule_does_not_hide_same_named_file() {
        let rules = IgnoreRules::default_baseline();
        assert!(rules.is_ignored("target", true));
        assert!(!rules.is_ignored("target", false), "同名普通文件不受 dir/ 规则影响");
        assert!(rules.is_ignored("target/debug/app", false));
    }

    #[test]
    fn anchored_pattern_only_matches_root() {
        let rules = IgnoreRules::from_patterns(["/build/".to_string()]);
        assert!(rules.is_ignored("build", true));
        assert!(rules.is_ignored("build/x.o", false));
        assert!(!rules.is_ignored("src/build", true));
        assert!(!rules.is_ignored("src/build/x.o", false));
    }

    #[test]
    fn double_star_crosses_segments_single_star_does_not() {
        let rules = IgnoreRules::from_patterns(["src/**/*.pb.go".to_string()]);
        assert!(rules.is_ignored("src/a/b/x.pb.go", false));
        assert!(rules.is_ignored("src/x.pb.go", false));
        assert!(!rules.is_ignored("src/a/b/x.go", false));

        let single = IgnoreRules::from_patterns(["src/*.rs".to_string()]);
        assert!(single.is_ignored("src/main.rs", false));
        assert!(!single.is_ignored("src/deep/main.rs", false));
    }

    #[test]
    fn negation_reinstates_later_match() {
        let rules = IgnoreRules::from_patterns(["*.log".to_string(), "!keep.log".to_string()]);
        assert!(rules.is_ignored("debug.log", false));
        assert!(!rules.is_ignored("keep.log", false));
        assert!(rules.is_ignored("nested/other.log", false));
    }

    #[test]
    fn hash_is_stable_and_order_sensitive() {
        let a = IgnoreRules::from_patterns(["*.log".to_string(), "!keep.log".to_string()]);
        let b = IgnoreRules::from_patterns(["*.log".to_string(), "!keep.log".to_string()]);
        let c = IgnoreRules::from_patterns(["!keep.log".to_string(), "*.log".to_string()]);
        assert_eq!(a.ignore_rules_hash(), b.ignore_rules_hash());
        assert_ne!(a.ignore_rules_hash(), c.ignore_rules_hash());
        assert_eq!(a.ignore_rules_hash().len(), 64, "SHA-256 hex");
    }

    #[test]
    fn comments_and_blank_lines_are_skipped() {
        let rules = IgnoreRules::from_patterns([
            "# 注释".to_string(),
            "".to_string(),
            "  ".to_string(),
            "tmp".to_string(),
        ]);
        assert_eq!(rules.rules_len(), 1);
        assert!(rules.is_ignored("tmp", true));
    }

    #[test]
    fn workspace_files_are_merged_on_top_of_baseline() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(".callwardenignore"), "secret/\n!keep.pyc\n")
            .expect("write ignore");
        let rules = IgnoreRules::load_for_workspace(dir.path());
        assert!(rules.is_ignored("secret/token.txt", false));
        assert!(
            !rules.is_ignored("keep.pyc", false),
            "仓库级否定规则覆盖默认基线的 *.pyc"
        );
        assert!(rules.is_ignored("node_modules/x.js", false), "默认基线保留");
    }

    #[test]
    fn backslash_input_is_normalized() {
        let rules = IgnoreRules::default_baseline();
        assert!(rules.is_ignored(r"rust_ext\target\debug", false));
    }
}
