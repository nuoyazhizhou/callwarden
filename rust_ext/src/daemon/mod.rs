//! Enterprise daemon 模块——跨平台传输 + Peer_Credential + workspace registry。
//! D0 3.2：移除 Unix-only 编译门，Windows 通过命名管道提供等价能力。

/// JSON-RPC 协议层（跨平台，纯逻辑）
pub mod protocol;

/// JSON-RPC dispatch 路由表 + 基础方法（跨平台，纯逻辑）
pub mod dispatch;

/// daemon RPC 薄适配层（图模型等，tasks.md 17.1）
pub mod handlers;

pub mod assignment_queue;
/// Task 协同 RPC 模块（multi-llm-contract-collaboration D0/P1）
pub mod task_collab;

/// Task 替代（supersede）治理 RPC 模块（T-1787203926824-9f873bfc-sub-1）
pub mod task_supersede;

/// task_loop_public 能力 foundation（1D0：模块声明 / foundation 私有类型 /
/// fail-closed stubs / 禁用 shim，cutover 前能力禁用）
pub mod task_loop;

/// Role Prompt Compiler v1 domain（RP-03：单 snapshot authority context；
/// renderer/RPC 由 RP-04/RP-05 后续接入）
pub mod task_prompt;

/// Daemon RPC Client（Phase 5-2 Slice 1）
/// 跨平台协议层 + Unix UDS Client（`#[cfg(unix)]`）
/// 契约：docs/design/phase5-2-slice1-daemon-client-contract.md
pub mod client;

/// Workspace registry + UID ACL（跨平台，rusqlite 数据层）
/// R4：实现 workspace.register / list / status + 路径校验 + owned_workspace ACL
pub mod workspace;
pub mod workspace_migration;
pub mod workspace_reconciliation;

/// CAS（Content-Addressable Storage）+ file_generations 两阶段 CAS（跨平台）
/// R5：实现 compute_cas_key_v1 + cas_publish 四阶段原子发布 + cas_pin + cas_gc +
///     file_generation_seen / file_generation_committed
pub mod cas;

/// S3（ADR-S3 §5.6）：graph.db 独立图谱库 schema（12 张 K 表 + 11 张 H 层表，零外键）
pub mod graph_store;

/// S3（tasks.md 15.2 / Req 8.3 / U-09）：K 层 resolved_edges 影响半径——
/// 默认排除 `name_only` 边，`include_name_only` 参数可开启。
pub mod impact;

/// G1 Layer 2: Toolchain DB（独立 toolchain.db，与 CasStore / WorkspaceRegistry 对称）
/// 实现 toolchain CRUD + build_context CRUD + resolved_edges CRUD + workspace 绑定 + ATTACH
pub mod toolchain;

/// StagingLog——持久化 staging log（append-only + JSON Lines，崩溃安全，跨平台）
/// R5：实现 StagingEntry + StagingLog（append/read/read_pending/mark_applied_batch/
///     mark_failed/truncate/compact_applied）
pub mod staging_log;

/// SessionEventLog——durable session log（append-only JSONL + 文件轮转 + 回放）
/// 记录会话注册 / 激活 / 切换 / 结束事件，供重启恢复与审计。
pub mod session_store;

/// Replicator——Session 管理 + daemon_handle_connect + daemon_handle_refresh +
/// Replicator（跨平台，rusqlite + CasStore + StagingLog）
/// R5：实现 SESSION_SCHEMA_DDL + daemon_handle_connect（session epoch CAS）+
///     daemon_handle_refresh（两阶段 CAS）+ Replicator（replicate / recover /
///     get_pending_count）+ SnapshotPublisher trait（R6 扩展点）
pub mod replicator;

/// CAS → CodeGraph DB merge（P0-2 子问题1 修复，2026-07-22）
/// 把 CAS DB 中的解析结果（cas_symbols/cas_raw_calls）merge 到 CodeGraph DB
/// 主表（file_instances/symbols/calls），对应 Python db_cas_merge.py
pub mod cas_merge;

/// 对端凭证 → Peer_Identity 派生（三平台：Linux SO_PEERCRED / macOS LOCAL_PEERCRED / Windows 命名管道 SID）
/// D0 3.3：内部按 cfg 分流，跨平台 PeerIdentity 枚举始终可用
pub mod peercred;

/// Authoritative_Clock —— daemon 进程唯一权威时间源（D0 3.8，Req 14.11, 14.12）
/// 单调不回退，供 Lease/verdict/Evidence/Attestation/gate decision 使用
pub mod clock;

/// Protected_Mutation 串行化点（D0 3.7，Req 14.6, 14.7, 14.14）
/// daemon 进程内唯一写操作入口，带请求超时
pub mod serialization;
/// daemon 侧子进程统一构造（Windows 下 `CREATE_NO_WINDOW`，不弹控制台窗口）
pub mod subprocess;

/// CG-G1：只读 git 仓库探针（gix / gitoxide，纯 Rust，零子进程）
/// 提供 open_repo / toplevel / common_dir / head_oid，fail-closed 两档稳定错误码。
/// 本卡只新增能力、不替换任何现有 git 子进程调用点（替换在 CG-G2..G5 分卡推进）。
pub mod git_repo;

/// CG-G6K 拆分：git 历史语义（log / name-status / numstat / merge-base / 行区间）
pub mod git_repo_history;

/// CG-G6K 拆分：工作区与单文件 diff（worktree_diff / file_diff / 行相似度）
pub mod git_repo_diff;

/// Daemon 侧 Attestation 签发与校验（D0 3.9，Req 14.13）
/// 基于 Peer_Credential 派生 Identity + Authoritative_Clock 签发，HMAC-SHA256 签名
pub mod attestation;

/// 并发 gate 判定隔离（D0 3.10，Req 14.15）
/// 每个 gate 判定绑定独立 Gate_Snapshot，未提交中间态互不可见
pub mod gate_session;

/// Stage_Toggle 存储与前置阶段校验（D0 3.12，Req 13.11–13.21）
/// P0–P4 三级作用域 + 前置阶段校验 + Independence_Policy 存取
pub mod stage_toggle;

/// Daemon server（单轨 HTTPS + mTLS：只保留 HTTP(S) accept loop 启动器）
pub mod server;

/// P0 single-instance 守卫：authority-scoped 跨进程文件锁（fs2 flock），
/// 防止重复启动导致端点抢占 / manifest 覆盖 / lease-authority 分裂。
/// 详见模块内文档与 `cw_daemon.rs` 启动序列。
pub mod single_instance;

/// HTTPS + mTLS transport（ADR-002，security_profile = https_mtls_v1）
/// 冻结栈：axum 0.8 + hyper 1 + tokio 1 + rustls 0.23（ring），仅 HTTP/1.1；
/// 默认 loopback-only，非 loopback 需显式 allow_remote。
pub mod http_server;

/// H3 Python compatibility worker adapter
/// daemon 管理 worker 生命周期 + 帧协议 IPC + 兼容写锁
/// 契约：docs/design/http-daemon-mvp-compatibility-contract.md §3.3
pub mod compat_adapter;

/// R6: SnapshotDaemonState —— 集成 SnapshotCache 的 daemon state 实现
/// 实现 snapshot.publish / gc.snapshots / query.* handler
/// 跨平台：query.* 和 gc.snapshots 纯逻辑，snapshot.publish 的 FD 模式仅 Unix
pub mod snapshot_state;
/// G-D3-3（停写拦截）：legacy codegraph 写路径统一拦截 + 写入事件计数
pub mod legacy_write_guard;
/// G14: Health Check + Recovery Handler
/// 实现 HealthChecker（4 项检查）+ RecoveryHandler（4 步恢复）
/// 跨平台：rusqlite + fs2 + std，内存检查仅 Linux（读 /proc/self/status）
pub mod health;

/// R7: cw_daemon binary 配置加载（DaemonConfig + 环境变量覆盖 + 文件加载）
pub mod config;

/// ADR 阶段 1（tasks.md 3.2）：数据根标记 `data_root.json` 与平台默认数据根
/// （Windows = %USERPROFILE%\.callwarden\daemon，Req 11.1/11.4）
pub mod data_root;

/// ADR 阶段 1（tasks.md 3.4）：请求级护栏（测试客户端写生产数据根拒绝，Req 11.2）
pub mod guards;

/// ADR 阶段 1（tasks.md 3.8）：阶段 1 变更开关与 `CW_DAEMON_AUTHORITY_ID` 过渡 pin
/// （Req 15.3）
pub mod stage1_switches;

/// ADR 阶段 1（tasks.md 4.1–4.7）：Identity_Service——路径规范化 / git 探测 /
/// 登记判定 / rel_path 校验（design §5.3–§5.4、§6.1–§6.4；Req 9、Req 10）
pub mod identity;

/// ADR 阶段 1（tasks.md 4.7）：忽略规则唯一实现（含 `.venv*/`、`venv*/` 基线，Req 7.6）
pub mod ignore_rules;

/// ADR 阶段 1（tasks.md 5.1）：治理库指纹与 authority 元数据（O(1)、不读 graph.db；
/// design §6.6，Req 12.1–12.5, 12.7, 12.8, 12.10）
pub mod authority_service;

/// REQ-RG-01: daemon 资源治理面——[resources] 配置解析 + 主机环境侦测 + 档位映射
/// 契约：.design/daemon-resource-governance/contracts.md C1.1-C1.4
pub mod resources;

/// G29: QueryBudget + BudgetTracker——查询预算控制（max_depth + max_nodes + timeout）
/// 防止 BFS/DFS 在大型代码库中指数爆炸
pub mod budget;

/// P1-F Step 2: 失败 generation 保护 + dirty overlay 隔离（设计 §5.3 + §9.3）
/// 提供 `evaluate_generation_protection` / `should_replace_snapshot` /
/// `is_dirty_overlay`，供 daemon 在 publish_snapshot 前显式检查失败状态
pub mod snapshot_guard;

/// P1-F Step 3: Parse 失败 durable log + daemon 重启重放（设计 §8 Phase 4）
/// 提供 `ParseRetryLog`（append-only + JSON Lines + 崩溃安全）记录 failed/partial/
/// unsupported/stale 状态，`replay_pending` 只重放 allows_retry=true 的 generation
pub mod parse_retry_log;

/// 3.11: 昂贵 verifier 执行——SQLite 写事务外运行（Req 14.16, 6.18）
/// 提供 `VerifierExecutor`（S0/S1 TOCTOU 防护 + 事务外执行）和
/// `ScopedHasher`（作用域内容 hash，不默认全仓库）
pub mod verifier_exec;

/// 3.13: 稳定错误码目录 + 双语 message key（Req 1.12, 5.14–5.15, 7.16, 10.12, 14.30, 14.36）
/// 覆盖 D0 拒绝路径 + 警告码 + 跨类操作 + Independence_Policy + Revocation_Mode
pub mod error_codes;

/// daemon last-gasp 退出记录（C1，卡 T-1795945067436-04adf1c4）：
/// panic hook + 优雅退出埋点 → `<runtime>/last-gasp.jsonl` 结构化记录。
pub mod last_gasp;

/// P1-F Step 4: Parser metrics + doctor 自检（设计 §8 Phase 4）
/// 提供 `ParserMetrics`（AtomicU64 计数器 + 有界 recent_failures）和
/// `ParserDoctor`（Rust grammar/ABI 自检），任何 parse 失败可定位到
/// workspace/file/generation/language
pub mod parser_metrics;

/// Diagnostics 组件（design §3 组件 7）：计时诊断 `TimingReport`（tasks.md 1.2）。
/// 声明是 tasks.md 1.2 的必要条件：1.11 `rust_ext/tests/timing_flag.rs` 需要
/// `callwarden_core::daemon::diagnostics::timing` 对集成测试可见；不声明会让
/// `timing.rs` 成为从未参与编译的死代码（仓库已有同类事故，见下方 semgrep_handlers 注）。
pub mod diagnostics;

/// 治理库存储层（design §5.1）：`governance.db` schema 与身份表（tasks.md 7.1）。
/// 声明是 7.1 的必要条件：后续迁移/解析模块与集成测试需要
/// `callwarden_core::daemon::governance_store::schema` 对外可见。
pub mod governance_store;

/// 迁移基础设施（design §8）：治理表摘要 `governance_table_digest`（tasks.md 1.6）。
/// 声明是 1.6/1.13 的必要条件：1.13 `rust_ext/tests/digest_props.rs` 需要
/// `callwarden_core::daemon::migration::digest` 对集成测试可见。
pub mod migration;

/// 3.14: 路由矩阵——239 工具单一真相源 Rust 镜像（T01 收敛架构）
/// 数据来自 deliverables/software-company/tool_migration_matrix.json
/// （由 scripts/gen_route_matrix.py --emit-json 生成，禁止手改）。
pub mod route_matrix;

/// 3.15: 文件/构建面 handler（workspace.build_graph / workspace.file.* 家族）
/// 对应 18 个纯本地 SQL 工具中的文件面 9 个（T02-fs 批次）。
pub mod fs_handlers;

/// 3.16: 度量/状态面 handler（query.code_health / query.metrics_summary 等）
/// 对应 18 个纯本地 SQL 工具中的度量面 9 个（T02-metrics 批次）。
pub mod metrics_handlers;

/// CG-D2：`CW_CODEGRAPH_SOURCE` 灰度开关（`legacy|graph`，命令级白名单 + workspace 级灰度）。
/// 解析只读环境变量，不打开、不写任何库文件；切回 legacy 只改解析结果（不重建库）。
pub mod codegraph_source;

/// 3.20: MCP common 面 handler（SRV-001：server mcp common Python authority → Rust daemon）
/// 对应 `server/_mcp_common.py::_get_db_path_for_daemon` 的 Rust 下沉
///（`mcp.common.get_db_path_for_daemon` 返回 daemon 权威任务库路径）。
pub mod _mcp_common_handlers;

/// 3.21: audit log 面 handler（SRV-002：server audit log Python authority → Rust daemon）
/// 对应 `server/audit_log.py::AuditLogger` 的 SQLite 权威下沉
///（`mcp.audit_log.{get_conn,init_db,append,query,count,clear,get_stats}`）。
pub mod audit_log_handlers;
/// 3.22: backup/restore 面 handler（SRV-003：server backup restore Python authority → Rust daemon）
/// 对应 `server/backup_restore.py` 的 `_backup_file` / `_is_rust_backup_rolled_back` Rust 下沉
///（`mcp.backup_restore.backup_file` / `mcp.backup_restore.is_rust_backup_rolled_back`）。
/// 注：handler 已实现并通过单测，RPC 路由接线为后续独立动作（不在本次冒险改动 v60 构建）。
pub mod backup_restore_handlers;
/// S2: 查询面 compat → Rust native handler（get_top_callers / get_orphan_symbols 等
/// P0-compat 批次 1 的 6 个纯 SQL 只读工具）。
pub mod query_compat_handlers;

/// 3.23: CLI admin 面 handler（SRV-004：server cli admin Python authority → Rust daemon）
/// 对应 `server/cli_admin.py` 五个只读 SQLite 权威函数的 Rust 下沉
///（`mcp.cli_admin.{connection_test,open_readonly_conn,read_pragmas,read_task_dependencies,scan_hash_databases}`）。
pub mod cli_admin_handlers;

/// 3.23b: CLI tests 面 handler（SRV-004b：db/db_tests.py → Rust daemon）。
/// 复刻 `build_test_relations` / `import_test_results`（quick-xml 解析 JUnit
/// 写入 test_runs）。🔴 该文件此前**未在 mod.rs 声明、未进 dispatch 路由**，
/// 导致 CLI `tests --import` 与 `tests compute` 报 method_not_found
///（TP-10C C1 预检 DEFECT，2026-10-13 定性为「写好的 handler 是死代码」）。
pub mod cli_handle_tests_handlers;

/// 3.24: daemon autostart 面 handler（SRV-005：server daemon autostart Python authority → Rust daemon）
/// 对应 `server/daemon_autostart.py` 三个 socket connect 权威探测函数的 Rust 下沉
///（`mcp.daemon_autostart.{try_connect_tcp,try_connect_unix,try_http_connect}`，探测语义）。
pub mod daemon_autostart_handlers;

/// 3.25: daemon client 面 handler（SRV-006：server daemon_client Python authority → Rust daemon）
/// 对应 `server/daemon_client.py` 12 个 DB authority 符号的 Rust 下沉
///（`mcp.daemon_client.{get_db,inject_workspace_id,sql_fallback_*,call_with_fd,publish_snapshot}`）。
pub mod daemon_client_handlers;

/// 3.26: daemon protocol 面 handler（SRV-007：server daemon_protocol Python authority → Rust daemon）
/// 对应 `server/daemon_protocol.py` rollback_config 权威查询的 Rust 下沉
///（`mcp.daemon_protocol.is_rust_protocol_rolled_back`，fail-soft 只读探测）。
pub mod daemon_protocol_handlers;

/// 3.27: daemon server 面 handler（SRV-008：server daemon_server Python authority → Rust daemon）
/// 对应 `server/daemon_server.py` 六符号的 Rust 下沉：rollback 双探测（fail-soft）
/// + registry/resources 元信息探测 + dispatch 路由权威声明
///（`mcp.daemon_server.{is_rust_acl_rolled_back,is_rust_health_rolled_back,get_registry_conn,registry_conn,get_workspace_resources,dispatch}`）。
pub mod daemon_server_handlers;

/// 3.28: durable staging 面 handler（SRV-009：server durable staging Python authority → Rust daemon）
/// 对应 `server/durable_staging.py` `DurableStagingLog` 的 Rust 下沉：
/// 权威 schema 初始化 + 只读统计探测（`mcp.durable_staging.{init,stats}`）。
pub mod durable_staging_handlers;

/// 3.29: health check 面 handler（SRV-010：server health check Python authority → Rust daemon）
/// 对应 `server/health_check.py` 4 个 direct authority 函数的 Rust 下沉：
/// registry 连通性检查 / workspace registry 恢复 / CAS DB 探测 / stale jobs 清理
///（`mcp.health_check.{check_db_registry,recover_workspace_registry,recover_cas_db,recover_stale_jobs}`）。
pub mod health_check_handlers;

/// 3.30: job executor 面 handler（SRV-011：server job executor Python authority → Rust daemon）
/// 对应 `server/job_executor.py::JobExecutor.start` 的 Rust 下沉：
/// jobs DB 权威初始化（批次10 PRAGMA 集 + JOBS_SCHEMA_DDL，幂等）
///（`mcp.job_executor.start`）。
pub mod job_executor_handlers;

/// 3.17: 异步长任务 job 状态机（task.job_submit / task.job_cancel / job 执行器）
/// 对应 61 个拒止工具中的异步长任务组 18 个（T02-job 批次，target_backend=task_rpc）。
pub mod job_runner;

/// 3.18: GC/审计/运维 handler（admin.gc_* / admin.audit_* / admin.branch_* 等）
/// 对应 61 个拒止工具中的 GC/审计/运维/协同写面（T02-admin 批次）。
pub mod admin_handlers;

/// 3.19: 编辑/提案/规则写面 handler（edit.propose* / rule.* / gate.* / summary.generate）
/// 对应 61 个拒止工具中的编辑/规则写面（T02-edit 批次，经 CAS + SerializationPoint）。
pub mod edit_handlers;

/// A 类 compat 连锁修复：8 个此前依赖已下线 Python compat worker 的裸名方法迁
/// rust_native（gc_status/gc_restore/gc_purge/get_fts_status/
/// list_destructive_operations/get_rollback_config/is_feature_rolled_back/
/// build_defect_knowledge；T-1791357540076-1201cbe0）。
pub mod compat_native_handlers;

/// 3.20: semgrep CLI 专用 handler（run_semgrep / run_semgrep_and_save /
/// scan_semgrep_incremental / get_semgrep_summary）。
/// CLI-061（T-1787322798303-8bd1779c）产物；本模块此前从未声明，导致文件虽在仓库
/// 但从未参与编译，四个方法在 daemon 侧始终 method_not_found（C-13）。
pub mod semgrep_handlers;

/// daemon schema 版本号（与 db/schema.py:SCHEMA_VERSION 保持同步）
/// 用于 schema.version RPC 方法返回，以及 daemon 启动时 schema 兼容性检查。
/// 更新 schema 时记得同步修改。
pub const SCHEMA_VERSION: u32 = 62;

/// daemon 复用的查询/签名/PKI 库能力（tasks.md 19.1：自 `cli/` 迁入，行为不变）。
/// 原路径 `cli::{external,file_query,grep,impact,issues_tests,pki,search,security,status,task}`
/// 由 cli/mod.rs 保留过渡 re-export（19.4 删除 `cw` bin 后移除）。
pub mod services;
