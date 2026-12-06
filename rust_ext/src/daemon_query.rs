//! Phase 4-1: UDS framing、SO_PEERCRED 与 RPC dispatch PyO3 暴露层
//!
//! 对应 Python `server/daemon_protocol.py`：
//! - `protocol_constants` — 协议常量查询
//! - `protocol_encode_payload` / `protocol_decode_payload` — 帧编解码
//! - `protocol_build_frame` / `protocol_parse_header` — 完整帧构造/解析
//! - `protocol_validate_message_size` — 消息大小验证
//! - `protocol_parse_response` — RPC 响应解析
//! - `protocol_make_ok_response` / `protocol_make_error_response` — 响应构造
//! - `peercred_is_available` / `peercred_info` — peercred 跨平台查询
//! - `dispatch_list_methods` / `dispatch_list_error_codes` / `dispatch_is_admin_method` — 路由表查询
//!
//! 设计原则（见 docs/design/phase4-1-uds-framing-contract.md §2）：
//! - socket IO 不通过 PyO3 暴露（send_message/recv_message 保留 Python）
//! - 仅暴露纯计算 API（帧编解码、响应解析、常量查询）
//! - peercred 跨平台降级（Windows 返回 available=false）
//! - JSON 序列化与 Python json.dumps(ensure_ascii=False, separators=(",", ":")) 一致
//!
//! 不在范围（由 Python 调用方或 daemon binary 处理）：
//! - UDS socket 连接管理（UnixStream::connect/accept）
//! - SCM_RIGHTS FD 传递的 socket 操作
//! - daemon binary 的 RPC dispatch 执行

use serde_json::Value;

use crate::daemon::dispatch::ADMIN_ONLY_METHODS;
use crate::daemon::protocol::{DEFAULT_MAX_MESSAGE_BYTES, HEADER_SIZE};

/// 默认最大 FD 数量（SCM_RIGHTS 传输已按 ADR-002 退役；该常量仅为
/// 保持协议常量查询兼容 Python `daemon_protocol.DEFAULT_MAX_FDS` 断言）。
const DEFAULT_MAX_FDS: usize = 1;

// ===========================================================================
// 协议常量查询
// ===========================================================================


// ===========================================================================
// 帧编解码
// ===========================================================================






// ===========================================================================
// 响应解析
// ===========================================================================




// ===========================================================================
// peercred 跨平台查询
// ===========================================================================



// ===========================================================================
// dispatch 路由表查询
// ===========================================================================

/// RPC 方法信息
struct MethodInfo {
    method: &'static str,
    description: &'static str,
    admin_only: bool,
}

/// 基础方法清单（对应 daemon/dispatch.rs dispatch 函数中路由的方法）
///
/// 注意：这里只列出基础方法（ping/health/schema.version）和高级方法名（workspace.*/snapshot.*/gc.*/query.*/mount.*/toolchain.*/build_context.*/resolved_edges.*/backup/restore）。
/// 高级方法的参数和返回值由具体 DaemonStateExt 实现决定，此处只做方法清单查询。
const METHODS: &[MethodInfo] = &[
    MethodInfo {
        method: "ping",
        description: "心跳检测",
        admin_only: false,
    },
    MethodInfo {
        method: "health",
        description: "健康检查（返回 daemon 状态、uptime、连接数）",
        admin_only: false,
    },
    MethodInfo {
        method: "schema.version",
        description: "查询当前 schema 版本号",
        admin_only: false,
    },
    MethodInfo {
        method: "workspace.register",
        description: "注册新 workspace",
        admin_only: false,
    },
    MethodInfo {
        method: "workspace.list",
        description: "列出 workspaces（按 UID 过滤）",
        admin_only: false,
    },
    MethodInfo {
        method: "workspace.status",
        description: "查询 workspace 状态",
        admin_only: false,
    },
    MethodInfo {
        method: "workspace.connect",
        description: "连接 workspace（分配 epoch）",
        admin_only: false,
    },
    MethodInfo {
        method: "workspace.file.refresh",
        description: "刷新单个文件",
        admin_only: false,
    },
    MethodInfo {
        method: "workspace.file.delete",
        description: "删除 workspace 文件当前图",
        admin_only: false,
    },
    MethodInfo {
        method: "workspace.refresh.plan",
        description: "规划 workspace 全量刷新",
        admin_only: false,
    },
    MethodInfo {
        method: "workspace.recover",
        description: "workspace 崩溃恢复",
        admin_only: false,
    },
    MethodInfo {
        method: "snapshot.publish",
        description: "发布 snapshot",
        admin_only: false,
    },
    MethodInfo {
        method: "snapshot.stats",
        description: "snapshot 统计",
        admin_only: false,
    },
    MethodInfo {
        method: "snapshot.list_workspaces",
        description: "列出 snapshot 中的 workspaces",
        admin_only: false,
    },
    MethodInfo {
        method: "gc.snapshots",
        description: "GC snapshots（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "gc.cas",
        description: "GC CAS（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "snapshot.evict",
        description: "驱逐 snapshot cache（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "query.stats",
        description: "查询统计",
        admin_only: false,
    },
    MethodInfo {
        method: "query.symbol",
        description: "符号查询",
        admin_only: false,
    },
    MethodInfo {
        method: "query.search",
        description: "符号搜索",
        admin_only: false,
    },
    MethodInfo {
        method: "query.callers",
        description: "调用者查询",
        admin_only: false,
    },
    MethodInfo {
        method: "query.callees",
        description: "被调用者查询",
        admin_only: false,
    },
    MethodInfo {
        method: "query.file",
        description: "文件符号查询",
        admin_only: false,
    },
    MethodInfo {
        method: "query.symbol_location",
        description: "文件内符号定位",
        admin_only: false,
    },
    MethodInfo {
        method: "query.grep",
        description: "带符号上下文的文本搜索",
        admin_only: false,
    },
    MethodInfo {
        method: "query.issues",
        description: "符号问题查询",
        admin_only: false,
    },
    MethodInfo {
        method: "query.tests",
        description: "符号测试关联查询",
        admin_only: false,
    },
    MethodInfo {
        method: "query.call_chain_down",
        description: "向下调用链",
        admin_only: false,
    },
    MethodInfo {
        method: "query.topological_order",
        description: "拓扑排序",
        admin_only: false,
    },
    MethodInfo {
        method: "query.detect_cycles",
        description: "循环检测",
        admin_only: false,
    },
    MethodInfo {
        method: "backup",
        description: "数据库备份（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "restore",
        description: "数据库还原（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "mount.register",
        description: "注册 mount 映射（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "mount.list",
        description: "列出 mount 映射（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "mount.delete",
        description: "删除 mount 映射（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "toolchain.register",
        description: "注册 toolchain（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "toolchain.list",
        description: "列出 toolchain",
        admin_only: false,
    },
    MethodInfo {
        method: "toolchain.get",
        description: "查询 toolchain",
        admin_only: false,
    },
    MethodInfo {
        method: "toolchain.delete",
        description: "删除 toolchain（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "toolchain.bind",
        description: "绑定 toolchain（admin-only）",
        admin_only: true,
    },
    MethodInfo {
        method: "toolchain.resolve",
        description: "解析 toolchain",
        admin_only: false,
    },
    MethodInfo {
        method: "toolchain.list_bound",
        description: "列出 workspace 绑定的 toolchain",
        admin_only: false,
    },
    MethodInfo {
        method: "build_context.register",
        description: "注册 build context（workspace owner）",
        admin_only: true,
    },
    MethodInfo {
        method: "build_context.list",
        description: "列出 build contexts",
        admin_only: false,
    },
    MethodInfo {
        method: "build_context.get",
        description: "查询 build context",
        admin_only: false,
    },
    MethodInfo {
        method: "build_context.set_active",
        description: "切换激活 build context（workspace owner）",
        admin_only: true,
    },
    MethodInfo {
        method: "build_context.delete",
        description: "删除 build context（workspace owner）",
        admin_only: true,
    },
    MethodInfo {
        method: "resolved_edges.store",
        description: "存储 resolved edge",
        admin_only: false,
    },
    MethodInfo {
        method: "resolved_edges.get",
        description: "查询 resolved edge",
        admin_only: false,
    },
    MethodInfo {
        method: "resolved_edges.count",
        description: "resolved edge 计数",
        admin_only: false,
    },
    MethodInfo {
        method: "resolved_edges.replace",
        description: "原子替换 resolved edge 缓存（workspace owner）",
        admin_only: false,
    },
    // ---- 审计 20261009（9 个 CLI 接线断修复）：补注册的 CLI 缺失方法 ----
    MethodInfo {
        method: "get_project_dashboard",
        description: "项目综合驾驶舱（overview/code_scale/code_quality/call_graph/task_risk/audit 聚合）",
        admin_only: false,
    },
    MethodInfo {
        method: "find_symbols_at_lines",
        description: "批量行号→符号归属匹配（文件内最内层符号）",
        admin_only: false,
    },
    MethodInfo {
        method: "task.get_changed_files",
        description: "按 task_id 查询任务变更文件列表（change_audit 去重）",
        admin_only: false,
    },
    MethodInfo {
        method: "rebuild_fts_index",
        description: "FTS5 全文索引全量重建（含触发器重建，PROTECTED_MUTATION）",
        admin_only: false,
    },
    MethodInfo {
        method: "gc_archive",
        description: "归档清理执行（候选筛选→归档/激活，PROTECTED_MUTATION）",
        admin_only: false,
    },
    MethodInfo {
        method: "detect_clones",
        description: "MinHash/LSH 克隆检测并落库 clone_pairs（PROTECTED_MUTATION）",
        admin_only: false,
    },
    MethodInfo {
        method: "list_rollback_configs",
        description: "批量查询回滚配置（按 phase/rollback_flag 过滤）",
        admin_only: false,
    },
];

/// RPC 错误码信息
struct ErrorCodeInfo {
    code: &'static str,
    description: &'static str,
}

const ERROR_CODES: &[ErrorCodeInfo] = &[
    ErrorCodeInfo {
        code: "invalid_params",
        description: "参数不合法",
    },
    ErrorCodeInfo {
        code: "method_not_found",
        description: "未知方法",
    },
    ErrorCodeInfo {
        code: "internal_error",
        description: "内部错误",
    },
    ErrorCodeInfo {
        code: "permission_denied",
        description: "权限不足（非 admin 调用 admin-only 方法）",
    },
    ErrorCodeInfo {
        code: "workspace_not_found",
        description: "workspace 不存在",
    },
    ErrorCodeInfo {
        code: "workspace_forbidden",
        description: "workspace 跨 UID 越权",
    },
];




// ===========================================================================
// Phase 4-2: UID/workspace ACL、路径安全与资源预算 PyO3 暴露层
// ===========================================================================
// 对应 Python `server/daemon_server.py` 和 `server/query_budget.py`：
// - validate_owned_path / check_path_within_workspace — 路径安全校验
// - is_admin_uid / current_daemon_uid_py — admin UID 判定
// - check_workspace_owner — workspace owner 校验
// - budget_create / budget_preset — 资源预算配置
// - budget_tracker_new / visit_node / truncate_results — 运行时跟踪
//
// 设计原则（见 docs/design/phase4-2-acl-path-budget-contract.md）：
// - 纯计算 API，不涉及 DB 连接管理（WorkspaceRegistry 保持 Python）
// - 路径校验复用 daemon::workspace::validate_owned_path
// - admin 判定不含 admin_uids 配置扩展（Python 调用方补充）
// - QueryBudget 用 dict 而非 pyclass（简化 PyO3 暴露）

use crate::daemon::dispatch::current_daemon_uid;
use crate::daemon::workspace::validate_owned_path as rust_validate_owned_path;

// ===========================================================================
// Phase 4-3: health_check_all PyO3 暴露
// ===========================================================================
// Phase 4-3 implement 状态：metrics / health / audit / admin operations
// ---------------------------------------------------------------------------
// 已实现的 7 个 PyO3 API（lib.rs L1800-1815 已注册）：
// - health_check_all（L894）：聚合 4 项健康检查，返回 JSON 字符串
// - metrics_percentile（L925）：百分位计算（P50/P95/P99）
// - metrics_format_labels（L948）：Prometheus 标签格式化
// - audit_canonical_json（L985）：审计载荷规范化 JSON（字段排序 + 紧凑）
// - audit_compute_signature（L1002）：HMAC-SHA256 签名
// - backup_compute_file_sha256（L1039）：文件 SHA256（流式读取）
// - backup_compute_meta_checksum（L1071）：备份元数据聚合校验和
//
// admin operations（backup/restore/GC/mount/workspace delete）受 dispatch.rs
// ADMIN_ONLY_METHODS ACL 保护（Phase 4-2 已实现 fail-closed 检查）。
// 真实 handler 在 SnapshotDaemonState / WorkspaceDaemonState 中实现（R4-R6）。
// ===========================================================================
// 包装 crate::daemon::health::check_all_py，供 Python daemon_server.py 调用。
// 契约：docs/design/phase4-3-metrics-health-audit-contract.md §3.1
// - 返回 JSON 字符串（与 Python check_all() 格式一致）
// - 通过回退 start_time 模拟 uptime（避免 Instant 从 epoch 构造的限制）
// - Windows 内存检查返回 "unsupported"（status=healthy），Python 有 psutil fallback


// ===========================================================================
// Phase 4-3 P1: metrics 纯计算（percentile / format_labels）
// ===========================================================================
// 契约：docs/design/phase4-3-metrics-health-audit-contract.md §3.2
// - metrics_percentile: 线性插值法分位数
// - metrics_format_labels: Prometheus 标签格式化



// ===========================================================================
// Phase 4-3 P2: audit 纯计算（canonical_json / compute_signature）
// ===========================================================================
// 契约：docs/design/phase4-3-metrics-health-audit-contract.md §3.3
// - audit_canonical_json: 稳定序列化（key 排序 + 紧凑分隔符）
// - audit_compute_signature: HMAC-SHA256 / SHA-256


/// 递归排序 JSON 对象的 key（canonical 形式）。
///
/// - Object：key 按字典序排序，value 递归处理
/// - Array：每个元素递归处理
/// - 其他类型：原样返回
fn sort_json_keys(value: serde_json::Value) -> serde_json::Value {
    use serde_json::{Map, Value};
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            let mut sorted_map = Map::new();
            for (k, v) in entries {
                sorted_map.insert(k, sort_json_keys(v));
            }
            Value::Object(sorted_map)
        }
        Value::Array(arr) => Value::Array(arr.into_iter().map(sort_json_keys).collect()),
        other => other,
    }
}


// ===========================================================================
// Phase 4-3 P3: backup 纯计算（compute_file_sha256 / compute_meta_checksum）
// ===========================================================================
// 契约：docs/design/phase4-3-metrics-health-audit-contract.md §3.4
// - backup_compute_file_sha256: 文件 SHA-256（流式读取）
// - backup_compute_meta_checksum: meta JSON 哈希（排除 checksum 字段）

/// 计算 record_signature（审计链签名）。
///
/// - 有 hmac_key：HMAC-SHA256(key, prev_signature + "|" + payload_hash) → hex
/// - 无 hmac_key：SHA-256(prev_signature + "|" + payload_hash) → hex
pub fn audit_compute_signature(
    prev_signature: &str,
    payload_hash: &str,
    hmac_key: Option<&[u8]>,
) -> String {
    use sha2::{Digest, Sha256};

    let message = format!("{}|{}", prev_signature, payload_hash);
    let message_bytes = message.as_bytes();

    if let Some(key) = hmac_key {
        // HMAC-SHA256
        use hmac::{Hmac, Mac};
        type HmacSha256 = Hmac<Sha256>;
        let mut mac = HmacSha256::new_from_slice(key).expect("HMAC key 长度任意");
        mac.update(message_bytes);
        hex::encode(mac.finalize().into_bytes())
    } else {
        // SHA-256
        let mut hasher = Sha256::new();
        hasher.update(message_bytes);
        hex::encode(hasher.finalize())
    }
}



