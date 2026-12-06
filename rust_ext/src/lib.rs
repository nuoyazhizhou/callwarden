//! Call Warden Core — 纯 Rust 核心层（daemon 与集成测试共用）
//!
//! P29: parse 热路径下沉 Rust
//! - 用 rayon 数据并行替代 Python ProcessPoolExecutor
//! - grammar 单份共享（Arc），避免多进程重复加载
//! - 结果存 Rust 侧 Vec，由 daemon 进程内直接消费（阶段 4 起不再导出 Python 扩展）
//!
//! 对比 Python 多进程：
//!   内存：8 worker × (Python 30MB + grammar 80MB) = 880MB → 1 份共享 = 80MB
//!   pickle：10-14GB 副本 → 零拷贝
//!   主进程持有：10-14GB → 流式 ~100MB

use rayon::prelude::*;
use std::sync::Arc;
use tree_sitter::{Language, Node, Parser};

// F11 方案 A：build_graph_from_c_files 需要访问 graph 模块的 build_csr_public / build_callee_name_index_public / GraphStore::new_with_data
mod abi_contract;
pub mod canonicalize;
// CI-DEBT 深水区：Rust 侧 DB 连接管理——每次调用独立短连接 + 写后 WAL drain，
// 消除同进程 Python 主连接与 Rust 连接的 WAL-index 双实例 hazard
// （database disk image is malformed，CI ubuntu 独有；见 db_conn 模块文档）。
// 【v4 现状】v4 起 Linux 上 ext 链接系统 libsqlite3 ⇒ 双实例前提已解除
// （CI run 39814732618 h7 与 p15 同时全绿）；非 Linux 平台仍是双实例，
// 故本模块的防御机制仍保留。
pub mod db_conn;
// Phase 0 子任务 3 Step 2: Python/Rust 差分对照基线数据结构
mod differential_baseline;
// R7: daemon/snapshot 模块需对 cw_daemon binary 可见（bin 与 lib 在同一 crate，但
// 默认 mod 是私有的。改为 pub mod 让 binary 入口能 use callwarden_core::daemon::*
pub mod daemon;
mod delta;
mod diff;
mod frontier;
mod graph;
// Phase 0 Step 2: 迁移状态程序化基线（数据结构 + trait，不暴露 PyO3）
mod metrics;
mod migration_manifest;
pub mod storage;
// Phase 1-1: SQLite 只读查询 API（schema_version 查询，不写入）
mod sqlite_query;
// Phase 1-2: CAS 只读查询 API（lookup/get_state/count_files/get_file_generation + 纯函数）
// Phase 1-2: CAS Rust 生产写 facade（legacy Python replicator 兼容入口）
// Phase 1-3: workspace manifest 只读查询 API（manifest_get/list/count + snapshot_get_files + verify_raw_hash）
// Phase 1-4: Replicator 只读查询 API（replicator_get_pending_count）
// Phase 2-1: CAS->CodeGraph merge PyO3 入口
// Phase 2-2: 批量 symbols 写入 PyO3 暴露层（batch_save_symbols）
// Phase 2-3: 调用边 resolve + 批量写入 PyO3 暴露层（batch_resolve_and_save_calls）
// Phase 2-4: 批量文件历史版本写入 PyO3 暴露层（batch_save_file_versions）
// Phase 2-6-3: 批量文件注册 PyO3 暴露层（batch_register_files）
// Phase 3-4-1: StagingLog PyO3 暴露层（append/read/read_pending/mark_applied_batch/mark_failed/
//             truncate/compact_applied/stats/next_lsn）
// Phase 3-4-2: ParseRetryLog PyO3 暴露层（append/read/read_pending/read_retryable/
//              mark_applied/mark_exhausted/increment_retry/compact/next_lsn）
// Phase 2-6-1: 增量构建 PyO3 暴露层（compute_and_apply_symbol_diff + load_file_result_from_db）
// P0-C Step 0: multi_lang 改为 pub(crate) 以便 languages 子模块复用类型
// (LangConfig/SymbolRule/CallRule/NameStrategy 等)
pub(crate) mod multi_lang;
// R1-P0-2: ParseDiagnostics 由 multi_lang 模块定义，lib.rs 的 ParseResult 引用之
pub(crate) use multi_lang::ParseDiagnostics;
// P0-C Step 0: 按语言拆分的配置模块（languages/typescript.rs 等）
mod languages;
// R7: cw_daemon 需要 SnapshotCache 类型（daemon/snapshot_state.rs 中使用）
pub mod snapshot;
pub mod symbol_query;
pub mod watcher;
// Phase 6-2: MinHash/LSH clone detection 核心计算（FNV-1a + 128 perm + LSH 分桶）
// 契约：docs/design/phase6-2-minhash-lsh-clone-detection-contract.md
mod clone_detection;
// Phase 6-1 P2/P3: cross_layer_impact + defect_correlation Rust 核心
mod impact;
// Phase 6-3 P1: 向量加载 + TopK 排序 + 阈值过滤 Rust 核心
// 契约：docs/design/phase6-3-vector-cosine-test-association-contract.md
// Phase 4-1: UDS framing/SO_PEERCRED/RPC dispatch PyO3 暴露层（protocol_constants/
//            protocol_encode_payload/protocol_decode_payload/protocol_build_frame/
//            protocol_parse_header/protocol_validate_message_size/protocol_parse_response/
//            protocol_make_ok_response/protocol_make_error_response/peercred_is_available/
//            peercred_info/dispatch_list_methods/dispatch_list_error_codes/dispatch_is_admin_method）
mod daemon_query;
// Phase 8: 完整 backup/restore 核心（DB 一致性快照、CAS/audit/snapshots、校验与恢复）
// Phase 5-1: CLI 配置加载 + 只读命令识别 PyO3 暴露层
// 契约：docs/design/phase5-1-cli-config-contract.md
pub mod cli;

// ============================================
// P29: 数据结构定义
// ============================================

/// 单个文件的 parse 结果
/// 紧凑布局，1.5M 符号 ~ 4-6GB（vs Python dict 10-14GB）
#[derive(Clone, Debug)]
pub struct ParseResult {
    pub rel_path: String,
    pub abs_path: String,
    pub module_path: String,
    pub content_hash: String,
    pub total_lines: u32,
    pub language: String,
    pub symbols: Vec<SymbolInfo>,
    pub calls: Vec<RawCall>,
    pub imports: Vec<String>,
    /// P0-D: 引用关系（HCL attribute traversal 等声明式引用）
    /// 与 raw_calls 区别：references 记录语义化引用（resource 地址），
    /// raw_calls 记录完整 traversal 文本（向后兼容 Python parser 行为）
    pub references: Vec<RawReference>,
    pub error: Option<String>,
    /// R1-P0-2: ParseFact ABI 诊断字段（syntax error / unsupported / partial / fatal）
    /// 替代旧 `error` 字段用于结构化诊断；`error` 保留以兼容旧调用方。
    pub diagnostics: ParseDiagnostics,
}

/// P0-D: 声明式引用（HCL attribute traversal）
/// 如 `value = aws_instance.web.private_ip` 引用了 `aws_instance.web` 资源块
#[derive(Clone, Debug)]
pub struct RawReference {
    /// 引用者符号名（当前所在 block 的 qualified name 末段）
    pub caller_name: String,
    /// 被引用资源地址（如 "aws_instance.web"，不含尾部 attribute）
    pub callee_name: String,
    pub call_line: u32,
    /// 引用类型（如 "attribute_traversal"）
    pub reference_kind: String,
    /// 完整 traversal 源文本（如 "aws_instance.web.private_ip"）
    pub source_text: String,
}

/// 符号信息（紧凑 struct，对应 Python 侧的 dict）
#[derive(Clone, Debug)]
pub struct SymbolInfo {
    pub name: String,
    pub qualified_name: String,
    pub kind: String, // "function" / "struct" / "enum" / "union"
    pub start_line: u32,
    pub end_line: u32,
    pub module_path: String,
    pub symbol_hash: String, // 内容哈希
    pub depth: i32,          // 调用深度（-1 未计算）
    pub has_comment: bool,
    pub visibility: String,
    pub content: String, // 符号源码内容
    pub signature: String,
    /// R1-P0-2 / R7-P0-3: ParseFact ABI — 文件内稳定符号 ID（1-based，0 保留给
    /// synthetic module symbol）。按 byte_start 排序后从 1 递增。
    pub local_id: u32,
    /// R14-P0-2: 词法父符号的 local_id（None = 顶层，无词法父；
    /// Some(x) = 真实父符号的 local_id，x>=1）
    ///
    /// 企业设计 enterprise-phase1-phase3-detail.md:1075 要求用 NULL（Option<u32>）
    /// 表示"无父节点"，不用 0。SQLite UNIQUE 约束对 NULL 视为 distinct，
    /// 所以多个 lexical_parent_local_id=NULL 的符号靠 local_id 区分。
    pub lexical_parent_local_id: Option<u32>,
    /// R1-P0-2: 符号在文件字节流中的起始偏移（canonical bytes 偏移）
    pub byte_start: u32,
    /// R1-P0-2: 符号在文件字节流中的结束偏移（exclusive）
    pub byte_end: u32,
}

/// 原始调用关系（parse 阶段提取，未解析）
#[derive(Clone, Debug)]
pub struct RawCall {
    pub callee_name: String,
    pub callee_module: String, // 可能空
    pub caller_name: String,
    pub caller_qualified: String,
    pub call_line: u32,
    pub is_cross_file: bool,
    /// R14-P0-2: 调用者符号的 local_id（None = 顶层裸调用，无词法容器；
    /// Some(x) = 真实调用者 local_id，x>=1）
    ///
    /// 企业设计 enterprise-phase1-phase3-detail.md:1076 要求用 NULL（Option<u32>）
    /// 表示"顶层裸调用"（无词法容器）。顶层裸调用仍保留在 cas_raw_calls 中，
    /// caller_name 为 "__module__"（synthetic）或源码中实际出现的表达式。
    /// SQLite UNIQUE 约束对 NULL 视为 distinct，所以多个 caller_local_id=NULL
    /// 的同行同 callee 调用靠 call_ordinal 区分。
    pub caller_local_id: Option<u32>,
    /// R1-P0-2: 同一调用者内 call 序号（0-based，按 byte_start 排序）
    pub ordinal: u32,
    /// R1-P0-2: call 表达式的字节起始偏移
    pub byte_start: u32,
    /// R1-P0-2: call 表达式的字节结束偏移（exclusive）
    pub byte_end: u32,
}

// ============================================
// P29: tree-sitter C 语言 parse
// ============================================

/// C 语言 parser（grammar 共享，Arc 引用计数）
pub struct CParser {
    language: Language,
}

impl CParser {
    pub fn new() -> Self {
        // tree-sitter-c 0.24: 用 LANGUAGE 常量
        let language = Language::from(tree_sitter_c::LANGUAGE);
        Self { language }
    }

    /// parse 单个 C 文件，提取函数符号 + 调用关系
    pub fn parse_file(&self, abs_path: &str, module_path: &str) -> ParseResult {
        let source = match std::fs::read(abs_path) {
            Ok(s) => s,
            Err(e) => {
                return ParseResult {
                    rel_path: String::new(),
                    abs_path: abs_path.to_string(),
                    module_path: module_path.to_string(),
                    content_hash: String::new(),
                    total_lines: 0,
                    language: "c".to_string(),
                    symbols: Vec::new(),
                    calls: Vec::new(),
                    imports: Vec::new(),
                    references: Vec::new(),
                    error: Some(format!("read error: {}", e)),
                    diagnostics: ParseDiagnostics::failed(&format!("read error: {}", e)),
                };
            }
        };

        let mut parser = Parser::new();
        if parser.set_language(&self.language).is_err() {
            return ParseResult {
                rel_path: String::new(),
                abs_path: abs_path.to_string(),
                module_path: module_path.to_string(),
                content_hash: String::new(),
                total_lines: 0,
                language: "c".to_string(),
                symbols: Vec::new(),
                calls: Vec::new(),
                imports: Vec::new(),
                references: Vec::new(),
                error: Some("set_language failed".to_string()),
                diagnostics: ParseDiagnostics::failed("set_language failed"),
            };
        }

        let tree = match parser.parse(&source, None) {
            Some(t) => t,
            None => {
                return ParseResult {
                    rel_path: String::new(),
                    abs_path: abs_path.to_string(),
                    module_path: module_path.to_string(),
                    content_hash: String::new(),
                    total_lines: 0,
                    language: "c".to_string(),
                    symbols: Vec::new(),
                    calls: Vec::new(),
                    imports: Vec::new(),
                    references: Vec::new(),
                    error: Some("parse returned None".to_string()),
                    diagnostics: ParseDiagnostics::failed("parse returned None"),
                };
            }
        };

        let content_hash = format!("{:x}", blake_hash(&source));
        let total_lines = source.iter().filter(|&&b| b == b'\n').count() as u32 + 1;

        // 提取符号和调用（tree 持有所有权，root_node 借用 tree）
        let mut symbols = Vec::new();
        let mut calls = Vec::new();
        let mut imports = Vec::new();
        let root = tree.root_node();
        walk_c_node(
            &root,
            &source,
            module_path,
            "",
            &mut symbols,
            &mut calls,
            &mut imports,
        );

        // R1-P0-2: ParseFact ABI 后处理 — 赋值 local_id / lexical_parent_local_id /
        // caller_local_id / ordinal（按 byte_start 排序，通过 byte range 包含关系
        // 推导父子与调用者）
        assign_local_ids(&mut symbols, &mut calls);

        // R1-P0-2: 计算语法错误数（has_error 节点计数），构造 ParseDiagnostics
        let syntax_error_count = count_syntax_errors(&root);
        let diagnostics = ParseDiagnostics::from_syntax_count(syntax_error_count, None);

        ParseResult {
            rel_path: String::new(),
            abs_path: abs_path.to_string(),
            module_path: module_path.to_string(),
            content_hash,
            total_lines,
            language: "c".to_string(),
            symbols,
            calls,
            imports,
            references: Vec::new(),
            error: None,
            diagnostics,
        }
    }
}

// ============================================
// R1-P0-2 / R7-P0-3: ParseFact ABI 后处理 — local_id / parent / ordinal 赋值
// ============================================

/// 为 symbols 和 calls 赋值 ParseFact ABI 的 local_id / lexical_parent_local_id /
/// caller_local_id / ordinal 字段。
///
/// R14-P0-2 NULL ABI 修复（企业设计 enterprise-phase1-phase3-detail.md:1074-1077）：
/// - `local_id` 从 **1** 开始（1-based），0 保留给 synthetic module symbol
/// - `lexical_parent_local_id` 用 **None** 表示顶层（无词法父），
///   Some(x) 表示真实父符号的 local_id（x>=1）
/// - `caller_local_id` 用 **None** 表示顶层裸调用（无词法容器），
///   Some(x) 表示真实调用者符号的 local_id（x>=1）
///
/// 这样第一个真实符号 local_id=1 与"未解析/synthetic"哨兵 0 不再冲突，
/// 同时 NULL 语义清晰区分"顶层/未解析"与"local_id=0 的 synthetic module symbol"。
///
/// 算法：
/// 1. 按 (byte_start, byte_end) 升序排序 symbols（稳定排序）
/// 2. local_id = 排序后的索引 + 1（1-based，0 保留给 synthetic module symbol）
/// 3. 对每个 symbol S，找词法父：byte_start < S.byte_start 且 byte_end > S.byte_end
///    且自身 byte 范围最小的 symbol（最内层包含者）；未找到则置 None（顶层）
/// 4. 对每个 call C，按 caller_qualified 匹配找到对应 symbol，写入 caller_local_id；
///    未匹配则置 None（未解析/顶层裸调用）
/// 5. 对每个 caller_local_id，按 byte_start 升序赋值 ordinal（0-based）
///
/// 设计要点：通过 byte range 包含关系推导父子，避免在递归 walk 中传递状态。
pub(crate) fn assign_local_ids(symbols: &mut Vec<SymbolInfo>, calls: &mut Vec<RawCall>) {
    if symbols.is_empty() {
        return;
    }

    // 1. 按 (byte_start, byte_end) 排序并赋 local_id（1-based）
    symbols.sort_by(|a, b| {
        a.byte_start
            .cmp(&b.byte_start)
            .then(a.byte_end.cmp(&b.byte_end))
    });
    for (idx, sym) in symbols.iter_mut().enumerate() {
        // R7-P0-3: 1-based，0 保留给 synthetic module symbol
        sym.local_id = (idx + 1) as u32;
    }

    // 2. 对每个 symbol，找最内层包含者作为词法父
    //    O(n^2) 但 n 通常为文件级符号数（< 1000），可接受
    for i in 0..symbols.len() {
        let (cur_start, cur_end) = (symbols[i].byte_start, symbols[i].byte_end);
        // R14-P0-2: None 表示顶层（无词法父）
        let mut best_parent: Option<u32> = None;
        let mut best_parent_end: u32 = u32::MAX;
        for j in 0..symbols.len() {
            if i == j {
                continue;
            }
            let (p_start, p_end) = (symbols[j].byte_start, symbols[j].byte_end);
            // 父必须严格包含 cur（byte_start < cur.byte_start 且 byte_end >= cur.byte_end）
            // 严格 < 避免同位置重叠；end 可以等于（同位置起止）
            if p_start < cur_start && p_end >= cur_end && p_end < best_parent_end {
                best_parent = Some(symbols[j].local_id);
                best_parent_end = p_end;
            }
        }
        symbols[i].lexical_parent_local_id = best_parent;
    }

    // 3. 构造 caller_qualified -> local_id 映射
    use std::collections::HashMap;
    let mut caller_map: HashMap<String, u32> = HashMap::new();
    for s in symbols.iter() {
        // 用第一个匹配的 local_id（按 byte_start 排序后是最靠前的）
        caller_map
            .entry(s.qualified_name.clone())
            .or_insert(s.local_id);
    }

    // 4. 为每个 call 赋 caller_local_id 和 ordinal
    //    先按 caller_local_id 分组，组内按 byte_start 排序赋 ordinal
    for c in calls.iter_mut() {
        if let Some(&lid) = caller_map.get(&c.caller_qualified) {
            c.caller_local_id = Some(lid);
        } else {
            // R14-P0-2: None 表示未解析到调用者（顶层裸调用）
            c.caller_local_id = None;
        }
    }
    // 组内按 byte_start 排序赋 ordinal
    // R14-P0-2: Option<u32> 排序——None 排在最前（视为 0），Some(x) 按 x 升序
    calls.sort_by(|a, b| {
        a.caller_local_id
            .cmp(&b.caller_local_id)
            .then(a.byte_start.cmp(&b.byte_start))
    });
    // R14-P0-2: 用 Option<u32> 跟踪当前 caller 组（None 是独立组）
    let mut current_caller: Option<u32> = None;
    let mut current_caller_initialized = false;
    let mut ordinal_counter: u32 = 0;
    for c in calls.iter_mut() {
        if !current_caller_initialized || c.caller_local_id != current_caller {
            current_caller = c.caller_local_id;
            current_caller_initialized = true;
            ordinal_counter = 0;
        }
        c.ordinal = ordinal_counter;
        ordinal_counter += 1;
    }
}

/// 递归统计 tree-sitter AST 中的 ERROR / MISSING 节点数（语法错误指标）
///
/// 使用 has_error() 快速剪枝：子树无 error 时直接跳过。
/// tree-sitter 的 ERROR 节点 unnamed，需用 children() 而非 named_children() 遍历。
pub(crate) fn count_syntax_errors(root: &Node) -> u32 {
    let mut count = 0u32;
    let mut stack = vec![*root];
    while let Some(node) = stack.pop() {
        if !node.has_error() {
            continue;
        }
        // 当前节点是 ERROR 或 MISSING → 计数
        if node.kind() == "ERROR" || node.is_missing() {
            count += 1;
            continue; // ERROR 子节点通常是 token，不再深入
        }
        // 遍历所有子节点（含 unnamed，因为 ERROR 是 unnamed）
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    count
}

/// 递归遍历 C AST，提取符号和调用关系
fn walk_c_node(
    node: &Node,
    source: &[u8],
    module_path: &str,
    parent_qualified: &str,
    symbols: &mut Vec<SymbolInfo>,
    calls: &mut Vec<RawCall>,
    imports: &mut Vec<String>,
) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        let kind = child.kind();

        match kind {
            "function_definition" => {
                if let Some(sym) = parse_c_function(&child, source, module_path, parent_qualified) {
                    // 在函数体内提取调用
                    extract_calls_from_function(
                        &child,
                        source,
                        &sym.qualified_name,
                        &sym.name,
                        calls,
                    );
                    symbols.push(sym);
                }
            }
            "struct_specifier" => {
                if let Some(sym) = parse_c_struct(
                    &child,
                    source,
                    module_path,
                    parent_qualified,
                    "struct",
                    None,
                ) {
                    let qname = sym.qualified_name.clone();
                    symbols.push(sym);
                    // 递归处理结构体内部
                    if let Some(body) = find_child(&child, "field_declaration_list") {
                        walk_c_node(&body, source, module_path, &qname, symbols, calls, imports);
                    }
                }
            }
            "enum_specifier" => {
                if let Some(sym) = parse_c_enum(&child, source, module_path, parent_qualified, None)
                {
                    symbols.push(sym);
                }
            }
            "union_specifier" => {
                if let Some(sym) =
                    parse_c_struct(&child, source, module_path, parent_qualified, "union", None)
                {
                    symbols.push(sym);
                }
            }
            // P32: typedef 声明 — 提取其中的 struct/enum/union，用 typedef 名称
            // 修复 P29 缺失的 857 个 typedef 符号（与 Python c_parser.py 行为对齐）
            "type_definition" => {
                let struct_node = find_child(&child, "struct_specifier");
                let enum_node = find_child(&child, "enum_specifier");
                let union_node = find_child(&child, "union_specifier");
                // 最后一个 type_identifier 是 typedef 的名称
                let type_name = find_last_child_by_kind(&child, "type_identifier")
                    .map(|n| node_text(&n, source).to_string());

                if let (Some(sn), Some(name)) = (struct_node.as_ref(), type_name.as_ref()) {
                    if let Some(sym) = parse_c_struct(
                        sn,
                        source,
                        module_path,
                        parent_qualified,
                        "struct",
                        Some(name),
                    ) {
                        let qname = sym.qualified_name.clone();
                        symbols.push(sym);
                        // 递归处理结构体内部字段
                        if let Some(body) = find_child(sn, "field_declaration_list") {
                            walk_c_node(
                                &body,
                                source,
                                module_path,
                                &qname,
                                symbols,
                                calls,
                                imports,
                            );
                        }
                    }
                } else if let (Some(en), Some(name)) = (enum_node.as_ref(), type_name.as_ref()) {
                    if let Some(sym) =
                        parse_c_enum(en, source, module_path, parent_qualified, Some(name))
                    {
                        symbols.push(sym);
                    }
                } else if let (Some(un), Some(name)) = (union_node.as_ref(), type_name.as_ref()) {
                    if let Some(sym) = parse_c_struct(
                        un,
                        source,
                        module_path,
                        parent_qualified,
                        "union",
                        Some(name),
                    ) {
                        symbols.push(sym);
                    }
                } else {
                    // 其他 typedef 情况（如 typedef int MyInt），递归处理子节点
                    walk_c_node(
                        &child,
                        source,
                        module_path,
                        parent_qualified,
                        symbols,
                        calls,
                        imports,
                    );
                }
            }
            "preproc_include" => {
                // #include 语句
                if let Some(path_node) = find_child(&child, "string_literal") {
                    let path = node_text(&path_node, source);
                    imports.push(path.trim_matches('"').to_string());
                } else if let Some(path_node) = find_child(&child, "system_lib_string") {
                    let path = node_text(&path_node, source);
                    imports.push(format!("<{}>", path.trim_matches('<').trim_matches('>')));
                }
            }
            _ => {}
        }
    }
}

/// parse C 函数定义
fn parse_c_function(
    node: &Node,
    source: &[u8],
    module_path: &str,
    parent_qualified: &str,
) -> Option<SymbolInfo> {
    // 查找 function_declarator
    let declarator = find_child(node, "function_declarator")?;
    let name_node = find_child(&declarator, "identifier")
        .or_else(|| find_child(&declarator, "field_identifier"))
        .or_else(|| {
            // 处理指针声明符
            let ptr = find_child(&declarator, "pointer_declarator")?;
            find_child(&ptr, "identifier").or_else(|| find_child(&ptr, "field_identifier"))
        })?;

    let name = node_text(&name_node, source).to_string();
    let qualified = if !parent_qualified.is_empty() {
        format!("{}.{}", parent_qualified, name)
    } else if !module_path.is_empty() {
        format!("{}.{}", module_path, name)
    } else {
        name.clone()
    };

    let start_line = node.start_position().row as u32 + 1;
    let end_line = node.end_position().row as u32 + 1;
    let content = node_text(node, source).to_string();
    let signature = c_signature(node, source, true);

    Some(SymbolInfo {
        name,
        qualified_name: qualified,
        kind: "fn".to_string(), // 与 Python c_parser.py 保持一致：函数用 "fn"
        start_line,
        end_line,
        module_path: module_path.to_string(),
        symbol_hash: format!("{:x}", blake_hash(content.as_bytes())),
        depth: -1,
        has_comment: false,
        visibility: "public".to_string(),
        content,
        signature,
        // R1-P0-2: ParseFact ABI — byte range 直接从 AST 节点取；
        // local_id / lexical_parent_local_id 由 assign_local_ids 后处理填入
        // R14-P0-2: lexical_parent_local_id 改为 None（Option<u32>，None=顶层）
        local_id: 0,
        lexical_parent_local_id: None,
        byte_start: node.start_byte() as u32,
        byte_end: node.end_byte() as u32,
    })
}

/// parse C 结构体/联合体
///
/// name_override：P32 typedef 时传入 typedef 名称（type_definition 的最后一个
/// type_identifier），None 时从节点自身 type_identifier 提取名称。
fn parse_c_struct(
    node: &Node,
    source: &[u8],
    module_path: &str,
    parent_qualified: &str,
    kind: &str,
    name_override: Option<&str>,
) -> Option<SymbolInfo> {
    let name = match name_override {
        Some(n) => n.to_string(),
        None => {
            let name_node = find_child(node, "type_identifier")?;
            node_text(&name_node, source).to_string()
        }
    };
    let qualified = make_qualified(module_path, parent_qualified, &name);

    let signature = c_signature(node, source, false);

    Some(SymbolInfo {
        name,
        qualified_name: qualified,
        kind: kind.to_string(),
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        module_path: module_path.to_string(),
        symbol_hash: format!("{:x}", blake_hash(node_text(node, source).as_bytes())),
        depth: -1,
        has_comment: false,
        visibility: "public".to_string(),
        content: node_text(node, source).to_string(),
        signature,
        // R1-P0-2: ParseFact ABI 字段
        // R14-P0-2: lexical_parent_local_id 改为 None（Option<u32>，None=顶层）
        local_id: 0,
        lexical_parent_local_id: None,
        byte_start: node.start_byte() as u32,
        byte_end: node.end_byte() as u32,
    })
}

/// parse C 枚举
///
/// name_override：P32 typedef 时传入 typedef 名称，None 时从节点自身 type_identifier 提取。
fn parse_c_enum(
    node: &Node,
    source: &[u8],
    module_path: &str,
    parent_qualified: &str,
    name_override: Option<&str>,
) -> Option<SymbolInfo> {
    let name = match name_override {
        Some(n) => n.to_string(),
        None => {
            let name_node = find_child(node, "type_identifier")?;
            node_text(&name_node, source).to_string()
        }
    };
    let qualified = make_qualified(module_path, parent_qualified, &name);

    let signature = c_signature(node, source, false);

    Some(SymbolInfo {
        name,
        qualified_name: qualified,
        kind: "enum".to_string(),
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        module_path: module_path.to_string(),
        symbol_hash: format!("{:x}", blake_hash(node_text(node, source).as_bytes())),
        depth: -1,
        has_comment: false,
        visibility: "public".to_string(),
        content: node_text(node, source).to_string(),
        signature,
        // R1-P0-2: ParseFact ABI 字段
        // R14-P0-2: lexical_parent_local_id 改为 None（Option<u32>，None=顶层）
        local_id: 0,
        lexical_parent_local_id: None,
        byte_start: node.start_byte() as u32,
        byte_end: node.end_byte() as u32,
    })
}

/// 提取 C declaration signature：函数去掉 compound_statement，类型声明保留完整声明。
fn c_signature(node: &Node, source: &[u8], function: bool) -> String {
    let end = if function {
        find_child(node, "compound_statement")
            .map(|body| body.start_byte())
            .unwrap_or_else(|| node.end_byte())
    } else {
        node.end_byte()
    };
    let text = std::str::from_utf8(&source[node.start_byte()..end]).unwrap_or("");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 从函数体内提取调用关系（call_expression）
fn extract_calls_from_function(
    func_node: &Node,
    source: &[u8],
    caller_qualified: &str,
    caller_name: &str,
    calls: &mut Vec<RawCall>,
) {
    // 遍历函数体的所有 call_expression
    let mut stack = vec![*func_node];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "call_expression" {
                // 提取被调用函数名
                let func_node = find_child(&child, "identifier")
                    .or_else(|| find_child(&child, "field_expression"));
                if let Some(fn_node) = func_node {
                    let callee_name = node_text(&fn_node, source).to_string();
                    // 简单判断：含 . 或 -> 的是方法调用
                    let is_method = callee_name.contains('.') || callee_name.contains("->");
                    let simple_name = if is_method {
                        // 取 . 或 -> 后的部分
                        callee_name
                            .rsplit(['.', '-'])
                            .next()
                            .unwrap_or(&callee_name)
                            .to_string()
                    } else {
                        callee_name.clone()
                    };
                    calls.push(RawCall {
                        callee_name: simple_name,
                        callee_module: if is_method {
                            callee_name
                                .split(['.', '-'])
                                .next()
                                .unwrap_or("")
                                .to_string()
                        } else {
                            String::new()
                        },
                        caller_name: caller_name.to_string(),
                        caller_qualified: caller_qualified.to_string(),
                        call_line: child.start_position().row as u32 + 1,
                        is_cross_file: false,
                        // R1-P0-2: ParseFact ABI 字段
                        // caller_local_id / ordinal 由 assign_local_ids 后处理填入
                        // R14-P0-2: caller_local_id 改为 None（Option<u32>，None=未解析）
                        caller_local_id: None,
                        ordinal: 0,
                        byte_start: child.start_byte() as u32,
                        byte_end: child.end_byte() as u32,
                    });
                }
            }
            stack.push(child);
        }
    }
}

// ============================================
// P29: 工具函数
// ============================================

pub(crate) fn find_child<'a>(node: &Node<'a>, kind: &str) -> Option<Node<'a>> {
    // tree-sitter 0.26: cursor 必须在循环外创建
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == kind {
            // cursor drop 前返回 child 的 clone（Node 是 Copy）
            return Some(child);
        }
    }
    None
}

pub(crate) fn node_text<'a>(node: &Node<'a>, source: &'a [u8]) -> &'a str {
    let start = node.start_byte();
    let end = node.end_byte();
    std::str::from_utf8(&source[start..end]).unwrap_or("")
}

/// P32: 构造限定名（qualified_name）
/// 优先级：parent_qualified > module_path > 裸名
pub(crate) fn make_qualified(module_path: &str, parent_qualified: &str, name: &str) -> String {
    if !parent_qualified.is_empty() {
        format!("{}.{}", parent_qualified, name)
    } else if !module_path.is_empty() {
        format!("{}.{}", module_path, name)
    } else {
        name.to_string()
    }
}

/// P32: 查找指定 kind 的最后一个命名子节点（用于 typedef 提取最后一个 type_identifier）
pub(crate) fn find_last_child_by_kind<'a>(node: &Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    let mut last: Option<Node<'a>> = None;
    for child in node.named_children(&mut cursor) {
        if child.kind() == kind {
            last = Some(child);
        }
    }
    last
}

/// 简单哈希（PoC 用，生产应换 SHA-256）
pub(crate) fn blake_hash(data: &[u8]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 辅助函数：构造 SymbolInfo（仅填必要字段，byte range 用于推导父子关系）
    fn make_symbol(name: &str, qualified: &str, byte_start: u32, byte_end: u32) -> SymbolInfo {
        SymbolInfo {
            name: name.to_string(),
            qualified_name: qualified.to_string(),
            kind: "fn".to_string(),
            start_line: 1,
            end_line: 1,
            module_path: "test".to_string(),
            symbol_hash: "h".to_string(),
            depth: -1,
            has_comment: false,
            visibility: "public".to_string(),
            content: String::new(),
            signature: String::new(),
            local_id: 0,
            lexical_parent_local_id: None,
            byte_start,
            byte_end,
        }
    }

    /// 辅助函数：构造 RawCall（caller_qualified 决定是否解析到调用者）
    fn make_call(caller_qualified: &str, byte_start: u32) -> RawCall {
        RawCall {
            callee_name: "callee".to_string(),
            callee_module: String::new(),
            caller_name: caller_qualified.to_string(),
            caller_qualified: caller_qualified.to_string(),
            call_line: 1,
            is_cross_file: false,
            caller_local_id: None,
            ordinal: 0,
            byte_start,
            byte_end: byte_start + 1,
        }
    }

    /// R14-P0-2 回归测试：NULL ABI 语义验证
    ///
    /// 企业设计 enterprise-phase1-phase3-detail.md:1074-1077 要求：
    /// - `lexical_parent_local_id` 用 None（NULL）表示顶层，不用 0
    /// - `caller_local_id` 用 None（NULL）表示顶层裸调用，不用 0
    ///
    /// 复审 §P0-2 指出原实现用 u32 + 0 哨兵，无法区分"顶层"与
    /// "synthetic module symbol local_id=0"。本测试验证 Option<u32> 实现：
    /// 1. 顶层符号 lexical_parent_local_id == None
    /// 2. 嵌套符号 lexical_parent_local_id == Some(父 local_id)
    /// 3. 已解析调用 caller_local_id == Some(调用者 local_id)
    /// 4. 未解析调用（caller_qualified 不匹配任何符号）caller_local_id == None
    #[test]
    fn test_r14_null_abi_for_parent_and_caller() {
        // 构造 2 个符号：outer (byte 0-100) 包含 inner (byte 10-50)
        // outer 是顶层 → lexical_parent_local_id == None
        // inner 嵌套在 outer 中 → lexical_parent_local_id == Some(outer.local_id)
        let mut symbols = vec![
            make_symbol("outer", "mod.outer", 0, 100),
            make_symbol("inner", "mod.outer.inner", 10, 50),
        ];
        // 构造 2 个调用：
        // call1: caller_qualified="mod.outer" → 解析到 outer，caller_local_id=Some(1)
        // call2: caller_qualified="mod.unknown" → 未解析，caller_local_id=None
        let mut calls = vec![make_call("mod.outer", 20), make_call("mod.unknown", 70)];

        assign_local_ids(&mut symbols, &mut calls);

        // 验证 local_id（1-based，按 byte_start 排序）
        // outer (byte_start=0) → local_id=1
        // inner (byte_start=10) → local_id=2
        assert_eq!(symbols[0].local_id, 1, "outer.local_id 应为 1（1-based）");
        assert_eq!(symbols[1].local_id, 2, "inner.local_id 应为 2");

        // 验证 lexical_parent_local_id（NULL ABI）
        assert_eq!(
            symbols[0].lexical_parent_local_id, None,
            "R14-P0-2: outer 是顶层，lexical_parent_local_id 应为 None（NULL），不是 0"
        );
        assert_eq!(
            symbols[1].lexical_parent_local_id,
            Some(1),
            "R14-P0-2: inner 嵌套在 outer 中，lexical_parent_local_id 应为 Some(1)"
        );

        // 验证 caller_local_id（NULL ABI）
        // calls 按 caller_local_id 排序：None 排在最前，Some(1) 排在后
        // 排序后：call2 (None) → ordinal=0, call1 (Some(1)) → ordinal=0
        let call_with_none = calls
            .iter()
            .find(|c| c.caller_local_id.is_none())
            .expect("应有一个 caller_local_id=None 的调用（未解析）");
        assert_eq!(
            call_with_none.caller_qualified, "mod.unknown",
            "未解析调用的 caller_qualified 应为 mod.unknown"
        );

        let call_with_some = calls
            .iter()
            .find(|c| c.caller_local_id == Some(1))
            .expect("应有一个 caller_local_id=Some(1) 的调用（解析到 outer）");
        assert_eq!(
            call_with_some.caller_qualified, "mod.outer",
            "已解析调用的 caller_qualified 应为 mod.outer"
        );
    }

    /// R14-P0-2 回归测试：所有符号都在顶层时，lexical_parent_local_id 全为 None
    #[test]
    fn test_r14_all_top_level_symbols_have_none_parent() {
        // 两个不重叠的符号都是顶层
        let mut symbols = vec![
            make_symbol("foo", "mod.foo", 0, 10),
            make_symbol("bar", "mod.bar", 20, 30),
        ];
        let mut calls: Vec<RawCall> = vec![];

        assign_local_ids(&mut symbols, &mut calls);

        for s in &symbols {
            assert_eq!(
                s.lexical_parent_local_id, None,
                "R14-P0-2: 顶层符号 {} 的 lexical_parent_local_id 应为 None",
                s.name
            );
        }
    }

    /// R14-P0-2 回归测试：所有调用都未解析时，caller_local_id 全为 None
    #[test]
    fn test_r14_all_unresolved_calls_have_none_caller() {
        let mut symbols = vec![make_symbol("foo", "mod.foo", 0, 10)];
        // caller_qualified 不匹配任何符号
        let mut calls = vec![make_call("mod.unknown1", 5), make_call("mod.unknown2", 6)];

        assign_local_ids(&mut symbols, &mut calls);

        for c in &calls {
            assert_eq!(
                c.caller_local_id, None,
                "R14-P0-2: 未解析调用 {} 的 caller_local_id 应为 None",
                c.caller_qualified
            );
        }
    }
}
