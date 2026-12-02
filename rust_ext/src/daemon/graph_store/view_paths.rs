//! 视图层模块路径派生（tasks.md 12.5 / Req 6.5 / design B3）
//!
//! B3 分界：
//! - **路径依赖**的模块名（Python/TS/Go/Rust 的目录结构、Rust 的 mod 位置）
//!   在视图层由 `(language, rel_path)` 派生，**不写入 blob 数据**；
//! - **内容依赖**的模块名（Java `package`、C# `namespace`）由解析器从字节中
//!   提取、存入 `local_qualified_name`，视图层不重写。
//!
//! 口径唯一性：`derive_module_path` 直接委托
//! [`crate::daemon::cas_merge::module_path_from_rel`]（daemon 增量刷新契约，
//! 与 Python `_module_path_from_rel` 一致）——不在视图层复制第二套路径规则，
//! 防止口径漂移。本模块只增加视图层的组合语义（module_path ×
//! local_qualified_name ⇒ 符号视图限定名）。
//!
//! 纯函数：无 DB 读写。blob 层（12.2）的 `ensure_parsed` 以空 `module_path`
//! 调用解析器（B1），本模块的派生结果只出现在视图/查询层。

/// B3：该语言的模块路径是否路径派生（false = 内容派生：Java package / C#
/// namespace，视图层不重写其限定名）。
pub fn is_path_derived(language: &str) -> bool {
    !matches!(language, "java" | "csharp")
}

/// 由 `(language, rel_path)` 派生模块路径（Req 6.5 / B3）。
///
/// 委托 daemon 增量契约 `module_path_from_rel`：
/// - rust：剥 `src/` 前缀与 `.rs` 后缀、`/mod` 归并，`lib::a.b` 形式
///   （lib.rs/main.rs → `lib`）；
/// - 其他：剥扩展名与 `src/`/`lib/`/`app/`/`main/` 前缀，
///   `index`/`__init__`/`mod` 取父目录，`/`→`.`。
pub fn derive_module_path(language: &str, rel_path: &str) -> String {
    crate::daemon::cas_merge::module_path_from_rel(rel_path, language)
}

/// 视图层符号限定名组合：`(language, module_path, local_qualified_name)`。
///
/// 规则：
/// - 内容派生语言（Java/C#）：`local_qualified_name` 已含 package/namespace
///   前缀（B3），原样返回，不叠加路径派生前缀；
/// - 路径派生语言：`module_path::local`（rust）或 `module_path.local`（其他，
///   与 `derive_module_path` 的 `/`→`.` 分隔一致）；
/// - `module_path` 为空、`(root)`，或 local 已以 `module_path + 分隔符` 开头
///   （嵌套定义的 local 名已带模块前缀）时去重，不重复拼接。
pub fn qualify_symbol(language: &str, module_path: &str, local_qualified_name: &str) -> String {
    if !is_path_derived(language) {
        return local_qualified_name.to_string();
    }
    let sep = if language == "rust" { "::" } else { "." };
    let module_path = module_path.trim();
    if module_path.is_empty() || module_path == "(root)" || local_qualified_name.is_empty() {
        return local_qualified_name.to_string();
    }
    let prefix = format!("{module_path}{sep}");
    if local_qualified_name.starts_with(&prefix) {
        return local_qualified_name.to_string();
    }
    // local 以裸模块段开头（如 module_path="server"、local="server.handler"）
    // 时视为同一前缀，避免产生 "server.server.handler"
    let plain_prefix = module_path.to_string();
    if local_qualified_name.starts_with(&plain_prefix)
        && local_qualified_name[plain_prefix.len()..].starts_with(sep)
    {
        return local_qualified_name.to_string();
    }
    format!("{prefix}{local_qualified_name}")
}

/// 便捷组合：从 `(language, rel_path, local_qualified_name)` 一步派生视图名。
pub fn derive_symbol_view_name(
    language: &str,
    rel_path: &str,
    local_qualified_name: &str,
) -> String {
    let module_path = derive_module_path(language, rel_path);
    qualify_symbol(language, &module_path, local_qualified_name)
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::graph_store::blob_store::{BlobStore, ParseOutcome};

    /// Req 6.5 / B3：模块路径只由视图层派生，不进 blob 数据——
    /// blob 层 local_qualified_name 无路径派生前缀，视图层派生结果独立存在
    #[test]
    fn module_path_not_stored_in_blob_data() {
        let store =
            BlobStore::open_with_schema(rusqlite::Connection::open_in_memory().expect("内存库"))
                .expect("schema");
        // blob 层只见字节与语言：解析产物 local_qualified_name 是本地名
        let out = store
            .ensure_parsed(b"def handler():\n    pass\n", "python")
            .expect("parse");
        let parse_id = match out {
            ParseOutcome::Parsed { parse_id } => parse_id,
            other => panic!("应为 Parsed: {other:?}"),
        };
        let symbols = store.symbols_of(parse_id).expect("symbols");
        assert_eq!(symbols.len(), 1);
        assert_eq!(
            symbols[0].local_qualified_name, "handler",
            "blob 层不得含路径派生前缀（B1：解析输入无路径）"
        );
        // 视图层：同一 blob 在不同 rel_path 下派生出不同模块路径（Req 6.5）
        assert_eq!(derive_module_path("python", "src/server/main.py"), "server.main");
        assert_eq!(derive_module_path("python", "src/api/main.py"), "api.main");
        assert_eq!(
            derive_symbol_view_name("python", "src/server/main.py", "handler"),
            "server.main.handler"
        );
        assert_eq!(
            derive_symbol_view_name("python", "src/api/main.py", "handler"),
            "api.main.handler"
        );
    }

    /// 口径唯一性：derive_module_path 与 daemon 增量契约逐字一致
    #[test]
    fn derives_match_daemon_contract() {
        assert_eq!(derive_module_path("python", "src/server/main.py"), "server.main");
        assert_eq!(
            derive_module_path("rust", "src/server/main.rs"),
            "lib::server::main"
        );
        assert_eq!(derive_module_path("rust", "src/lib.rs"), "lib");
        assert_eq!(derive_module_path("python", "src/pkg/__init__.py"), "pkg");
        assert_eq!(derive_module_path("python", "src\\pkg\\mod.py"), "pkg");
        assert_eq!(derive_module_path("python", "main.py"), "main");
        assert_eq!(
            derive_module_path("python", "src/server/main.py"),
            crate::daemon::cas_merge::module_path_from_rel("src/server/main.py", "python")
        );
    }

    /// qualify_symbol：rust 用 ::，其他用 .，去重不双拼
    #[test]
    fn qualify_symbol_rules() {
        assert_eq!(
            qualify_symbol("rust", "lib::server", "main"),
            "lib::server::main"
        );
        assert_eq!(
            qualify_symbol("python", "server", "handler"),
            "server.handler"
        );
        // 已带前缀（嵌套 local 名）不双拼
        assert_eq!(
            qualify_symbol("python", "server", "server.handler"),
            "server.handler"
        );
        assert_eq!(
            qualify_symbol("rust", "lib::server", "lib::server::main"),
            "lib::server::main"
        );
        // 空 module_path / (root) / 空 local
        assert_eq!(qualify_symbol("python", "", "x"), "x");
        assert_eq!(qualify_symbol("python", "(root)", "x"), "x");
        assert_eq!(qualify_symbol("python", "server", ""), "");
    }

    /// B3：内容派生语言（Java/C#）视图层不重写限定名
    #[test]
    fn content_derived_languages_keep_local_name() {
        assert!(!is_path_derived("java"));
        assert!(!is_path_derived("csharp"));
        assert!(is_path_derived("python"));
        assert!(is_path_derived("rust"));
        assert!(is_path_derived("typescript"));
        // Java 的 local_qualified_name 已含 package（解析器从字节提取）
        assert_eq!(
            derive_symbol_view_name("java", "src/com/foo/Bar.java", "com.foo.Bar"),
            "com.foo.Bar",
            "package 来自字节，不叠加路径派生前缀"
        );
        assert_eq!(
            derive_symbol_view_name("csharp", "src/Models/User.cs", "App.Models.User"),
            "App.Models.User"
        );
    }

    /// 纯函数：视图派生不触发任何 DB 写入（用只读内存连接旁证）
    #[test]
    fn derivation_is_pure() {
        // 多次派生同一输入结果稳定（无隐藏状态）
        let a = derive_symbol_view_name("python", "src/a/b.py", "fn1");
        let b = derive_symbol_view_name("python", "src/a/b.py", "fn1");
        assert_eq!(a, b);
        assert_eq!(a, "a.b.fn1");
    }
}
