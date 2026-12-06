# PyO3（`callwarden_core`）生产调用点清单

> 任务：T-1796109168740-d49b904c Step #9（tasks.md 1.10）；任务 20.1（T-1796110768178-3a8e23cc）登记缺失 RPC 独立任务
> 状态：现状清单（迁移排期基线）+ 缺失 RPC 独立任务登记（§7，2026-12-06）
> 日期：2026-12-01（基线）/ 2026-12-06（任务 20.1 登记）
> 依据：`.kiro/specs/architecture-adr-convergence/design.md` §2 ADR-003、§12 F-11；[adr-003-daemon-authority.md](adr-003-daemon-authority.md)
> 扫描基线：主仓 `c:\git_work\callwarden`，HEAD `3788febbd2beed5055847ef7e98066527ea8d880` + 阶段 0 分支

## 0. 统计口径与实测数字

### 0.1 扫描口径

- 检索词：`callwarden_core`（含 `import callwarden_core`、`from callwarden_core import …`、`callwarden_core.<symbol>`、`_callwarden_core.<symbol>`、`_rust_core.<symbol>`）。
- 计入：`server/`、`db/`、`cli/`、`cicd/`。
- 排除：`tests/`、`rust_ext/`、`evidence/`、`archive/`、`deliverables/`、`node_modules/`、`.venv*/`、`docs/`、`.design/`、`.agents/`、`.trae-cn/`。
- `analyzers/`、`parsers/`、`i18n/`、`bin/`、`cw.py`、`config.py`、`install.py`：实测 **0 命中**。
- 打包/发布脚本（`release/build.py`、`release/inspect_pyinstaller_bundle.py`、`release/verify_upgrade_rollback_supply_chain.py`、`setup.py`、`.github/workflows/e2e/run_platform_e2e.py`）单独归类为「打包/CI ABI 面」，**不计入**本节调用点，但属于删除扩展时必须一并处理的外部 ABI 消费者（§4.3）。

### 0.2 实测数字

| 度量 | 实测值 | 说明 |
| --- | --- | --- |
| 含 `callwarden_core` 的文本行（grep 口径） | **181 行 / 23 文件** | `server 99/10` + `db 76/11` + `cli 4/1` + `cicd 2/1`，与 design F-11 的「181 处 / 23 个生产文件」一致 |
| **可执行调用点**（本清单主体） | **87 个 / 19 文件** | `db 37` + `server 48` + `cli 2` |
| 仅文本提及、无可执行调用 | 4 文件 | `db/db_query.py`、`db/schema.py`、`server/health_check.py`、`cicd/artifact_e2e.py` |

### 0.3 三种口径不可混用

1. **grep 文本行口径 181 / 23**：包含注释、docstring、`t()` 错误文案、`hasattr`/`import` 可用性探测行，以及被合并进同一调用点的 import 行。它是 design F-11 的验收基线。
2. **可执行调用点口径 87 / 19**：每个「能力调用」记一次，import 行与紧随其后的探测行合并到调用行。它是**排期与改造的工作量基线**。
3. **AST use-site 口径**（仓库既有审计 `deliverables/software-company/aprime2/pyo3_import_use_audit.md`，103 个 import 文件 / 生产 AST use 83 处）：按 from-import 与属性访问分别计数，且不含 `cicd/`。

本清单采用口径 2；如验收方要求对齐 181，须显式声明口径转换，不能直接比对数字。

---

## 1. `db/` 层调用点（37 个）

### 1.1 `db/rust_parser_facade.py`（13 个）

Rust 解析能力的**唯一 Python 门面**，本地 build / refresh 路径的全部解析入口。

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| db/rust_parser_facade.py | 61 | `core_version` | 读取扩展版本号做可用性/兼容自检 | unknown（无版本探测 RPC；`schema.version` 是 DB schema 版本，语义不同） | missing |
| db/rust_parser_facade.py | 121 | `import callwarden_core` | 解析器可用性探测（`_ensure_rust_available`） | 无（daemon 存活用 `health`/`mcp.health_check.*`，非解析能力探测） | missing |
| db/rust_parser_facade.py | 158 | `supported_languages` | 取 Rust 侧支持语言列表，决定走 Rust 还是 Python 解析 | 无（`workspace.*` 无 language-capability 查询） | missing |
| db/rust_parser_facade.py | 176 | `batch_parse_c_files_pool` | 批量解析 C 文件（线程池形态）可用性探测 | 无（整流程替代见 `workspace.build_directory`） | missing |
| db/rust_parser_facade.py | 181 | `batch_parse_c_files` | 批量解析 C 文件（一次性返回）可用性探测 | 无（同上） | missing |
| db/rust_parser_facade.py | 214 | `canonicalize_source_py` | 源码规范化（去注释/空白），供 CAS key 与解析使用 | 无（`workspace.file.refresh` 内部做，未暴露） | missing |
| db/rust_parser_facade.py | 244 | `parse_c_file` | 单文件解析 → ParseResult dict | 无（`workspace.file.refresh_file` 内部解析并落库，不返回 ParseResult） | missing |
| db/rust_parser_facade.py | 264 | `parse_file_lang` | 按语言解析单文件 → ParseResult dict | 无（同上） | missing |
| db/rust_parser_facade.py | 304 | `parse_canonical_bytes_py` | 解析 canonical_bytes（replicator 回放链路） | 无 | missing |
| db/rust_parser_facade.py | 350 | `batch_parse_files_lang_pool` | 多语言批量解析（非 C 语言） | 无（整流程替代 `workspace.build_graph`） | missing |
| db/rust_parser_facade.py | 383 | `batch_parse_c_files_stream` | 流式批量解析 C（按完成顺序回传） | 无 | missing |
| db/rust_parser_facade.py | 392 | `batch_parse_c_files_pool` | 线程池批量解析 C | 无 | missing |
| db/rust_parser_facade.py | 401 | `batch_parse_c_files` | 一次性批量解析 C | 无 | missing |

### 1.2 `db/db_build.py`（12 个）

本地建图流水线的批量落库/增量能力。

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| db/db_build.py | 530 | `batch_parse_files_lang_pool` | 非 C 语言批量解析短路 | 无（整流程替代 `workspace.build_graph`） | missing |
| db/db_build.py | 1559 | `supported_languages` | 判断语言是否由 Rust 解析，决定分组 | 无 | missing |
| db/db_build.py | 1606 | `batch_parse_c_files_stream` | C 文件流式批量解析（首选路径） | 无（整流程替代 `workspace.build_directory`） | missing |
| db/db_build.py | 1637 | `batch_parse_c_files_pool` | C 文件线程池批量解析（次选） | 无 | missing |
| db/db_build.py | 1661 | `batch_parse_c_files` | C 文件一次性批量解析（P29 兜底） | 无 | missing |
| db/db_build.py | 2221 | `load_file_result_from_db` | 从 DB 反载单文件 parse 结果（增量构建） | 无（`workspace.refresh.plan` 只出计划） | missing |
| db/db_build.py | 2385 | `batch_resolve_and_save_calls` | 批量解析并写入调用边（单事务） | 无（`workspace.file.refresh` 整文件级） | missing |
| db/db_build.py | 3049 | `batch_register_files` | 批量注册文件实例/版本（单事务） | 无（同上） | missing |
| db/db_build.py | 3252 | `batch_save_file_versions` | 写文件版本 + file_contents | 无（同上） | missing |
| db/db_build.py | 3662 | `compute_and_apply_symbol_diff` | 版本间符号 diff 计算并落库 | 无 | missing |
| db/db_build.py | 3797 | `batch_save_symbols` | 批量写符号（content_hash 预算） | 无（同上） | missing |
| db/db_build.py | 4299 | `GraphStore` | 加载全库图并跑 Kahn BFS 重算 call depth | 无（`query.topological_order` 不写回 depth） | missing |

### 1.3 `db/db_base.py`（4 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| db/db_base.py | 4144 | `GraphStore` | 内存图查询短路（callers/callees/call_chain 等） | `query.callers` / `query.callees` / `query.call_chain_down` / `query.topological_order` / `query.detect_cycles` | exists |
| db/db_base.py | 4366 | `storage_initialize_or_migrate` | 库初始化 + schema 迁移（幂等全量 DDL） | `mcp.schema_migrator.apply_migrations` | exists |
| db/db_base.py | 4408 | `sqlite_migrate_schema` | 版本链迁移执行 | `mcp.schema_migrator.apply_migrations` | exists |
| db/db_base.py | 4618 | `sqlite_query_schema_version` | 读当前 schema 版本 | `mcp.schema_migrator.get_current_version` | exists |

### 1.4 `db/db_audit_chain.py`（2 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| db/db_audit_chain.py | 156 | `audit_compute_signature` | 审计链 HMAC/SHA256 签名计算 | 无（`mcp.audit_log.append` 是日志落库，不含签名原语；`audit_verify_chain` 只校验） | missing |
| db/db_audit_chain.py | 208 | `audit_canonical_json` | 审计 payload 规范化 JSON（签名前置） | 无 | missing |

### 1.5 `db/db_clone_detection.py`（1 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| db/db_clone_detection.py | 338（导入 317） | `py_detect_clones_core` | MinHash/LSH 克隆检测核心计算 | `detect_clones` | exists |

### 1.6 `db/db_evolution.py`（1 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| db/db_evolution.py | 582（导入 481） | `py_defect_correlation` | 变更-缺陷关联计算 | `query.defect_correlation` / `query.get_defect_correlation` | exists |

### 1.7 `db/db_impact.py`（1 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| db/db_impact.py | 765（导入 747） | `py_cross_layer_impact` | 跨层（transport/schema 等）影响半径计算 | `cross_layer_impact` | exists |

### 1.8 `db/db_vector.py`（2 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| db/db_vector.py | 82（模块级导入 38） | `batch_cosine_similarity` | 批量余弦相似度（numpy 回退之上的加速） | `semantic_search` / `find_similar_functions`（整操作粒度） | exists |
| db/db_vector.py | 481（导入 465） | `py_vector_topk` | 相似度 + 排序 + TopK 截断一体化 | `find_similar_functions` / `semantic_search` | exists |

### 1.9 `db/db_workspace_manifest.py`（1 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| db/db_workspace_manifest.py | 80/83（动态 `getattr` 于 93/101） | `callwarden_core`（`manifest_get/list/upsert/verify_raw_hash` 等） | manifest/snapshot 查询写入 facade（按 rollback_config 开关） | 无 | missing |

---

## 2. `server/` 层调用点（48 个）

### 2.1 `server/backup_restore.py`（11 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| server/backup_restore.py | 203 | `backup_full` | 全量备份（DB + CAS + snapshots） | 无（`backup` RPC 仅 `VACUUM INTO` registry DB） | missing |
| server/backup_restore.py | 296 | `backup_db_only` | 仅备份主库 | 无（同上，语义不等价） | missing |
| server/backup_restore.py | 345 | `list_backups` | 列出备份条目 | 无 | missing |
| server/backup_restore.py | 404 | `delete_backup` | 删除单个备份 | 无 | missing |
| server/backup_restore.py | 423 | `cleanup_backups` | 按 keep_count 清理旧备份 | 无 | missing |
| server/backup_restore.py | 494 | `backup_compute_file_sha256` | 计算备份文件 SHA256（校验用） | 无 | missing |
| server/backup_restore.py | 518 | `backup_compute_meta_checksum` | 计算备份 meta 校验和 | 无 | missing |
| server/backup_restore.py | 569 | `restore_backup` | 从备份还原（含 CAS/snapshots） | 无（`restore` RPC 仅 registry DB 文件回拷） | missing |
| server/backup_restore.py | 701 | `verify_backup` | 备份完整性校验 | 无 | missing |
| server/backup_restore.py | 813 | `backup_compute_file_sha256` | 还原后校验文件哈希 | 无 | missing |
| server/backup_restore.py | 835 | `backup_compute_meta_checksum` | 还原后校验 meta 校验和 | 无 | missing |

> `mcp.backup_restore.backup_file`（SRV-003）只做**单文件**备份，不能替代上述 DB/CAS 级备份族。

### 2.2 `server/staging_log.py`（9 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| server/staging_log.py | 210 | `staging_log_append` | 追加 staging 日志条目 | 无（`mcp.durable_staging.*` 只有 `init`/`stats`） | missing |
| server/staging_log.py | 245 | `staging_log_read` | 按 LSN 读取条目 | 无 | missing |
| server/staging_log.py | 279 | `staging_log_read_pending` | 读取待应用条目 | 无 | missing |
| server/staging_log.py | 295 | `staging_log_mark_applied_batch` | 标记单条已应用 | 无 | missing |
| server/staging_log.py | 314 | `staging_log_mark_applied_batch` | 批量标记已应用 | 无 | missing |
| server/staging_log.py | 345 | `staging_log_mark_failed` | 标记失败 + 错误信息 | 无 | missing |
| server/staging_log.py | 387 | `staging_log_truncate` | 截断到指定 LSN | 无 | missing |
| server/staging_log.py | 424 | `staging_log_compact_applied` | 压缩已应用条目 | 无 | missing |
| server/staging_log.py | 470 | `staging_log_stats` | 统计（条数/水位） | `mcp.durable_staging.stats`（仅 durable staging 子集，参数/语义需核对） | missing |

### 2.3 `server/query_budget.py`（8 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| server/query_budget.py | 140 | `budget_create` | 依据 preset 创建查询预算字典 | 无（`mcp.query_budget.*` 只有 rollback 探测） | missing |
| server/query_budget.py | 147 | `budget_tracker_new` | 创建预算跟踪器对象 | 无 | missing |
| server/query_budget.py | 160 | `budget_tracker_visit_node` | 访问节点扣减预算/判超限 | 无 | missing |
| server/query_budget.py | 216 | `budget_tracker_truncate_results` | 按预算截断结果集 | 无 | missing |
| server/query_budget.py | 234 | `budget_preset("default")` | 取 default 预设阈值 | 无 | missing |
| server/query_budget.py | 251 | `budget_preset("deep")` | 取 deep 预设阈值 | 无 | missing |
| server/query_budget.py | 268 | `budget_preset("shallow")` | 取 shallow 预设阈值 | 无 | missing |
| server/query_budget.py | 285 | `budget_preset("unlimited")` | 取 unlimited 预设阈值 | 无 | missing |

### 2.4 `server/replicator.py`（9 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| server/replicator.py | 144 | `compute_cas_key_v1`（`getattr`） | 计算 CAS key（内容/语言/版本组合） | 无（`gc.cas` 只回收） | missing |
| server/replicator.py | 426 | `cas_file_generation_reset` | 重置文件 generation 状态 | 无 | missing |
| server/replicator.py | 657 | `canonicalize_source_py` | 规范化源码（回放链路） | 无 | missing |
| server/replicator.py | 690 | `cas_global_lookup`（`getattr`） | 全局 CAS 命中查询 | 无 | missing |
| server/replicator.py | 691 | `cas_pin`（`getattr`） | CAS 对象 pin（防回收） | 无 | missing |
| server/replicator.py | 692 | `cas_publish_with_retry`（`getattr`） | CAS 发布（带重试） | 无 | missing |
| server/replicator.py | 731 | `parse_canonical_bytes_py` | 解析 canonical_bytes（回放） | 无 | missing |
| server/replicator.py | 740 | `parse_file_lang` | 按语言解析（回放兜底） | 无 | missing |
| server/replicator.py | 991 | `replicator_get_pending_count` | 取待复制条目数 | 无（`mcp.replicator.*` 只有 rollback 探测 + `daemon_handle_refresh`） | missing |

### 2.5 `server/daemon_protocol.py`（5 个）

> 该文件是 Python 侧自建 UDS 协议帧实现；daemon 已有 Rust `protocol.rs`。迁移方向应是**整体删除该 Python 协议层**，而非找 RPC。

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| server/daemon_protocol.py | 94 | `protocol_encode_payload` | 编码请求 payload 帧 | 无（daemon 侧 `protocol.rs` 内部实现，非 RPC 面） | missing |
| server/daemon_protocol.py | 99 | `protocol_build_frame` | 组装完整帧（头 + payload） | 无 | missing |
| server/daemon_protocol.py | 104 | `protocol_parse_header` | 解析帧头（长度/校验） | 无 | missing |
| server/daemon_protocol.py | 109 | `protocol_decode_payload` | 解码响应 payload | 无 | missing |
| server/daemon_protocol.py | 114 | `protocol_parse_response` | 解析响应帧为 dict | 无 | missing |

### 2.6 `server/metrics.py`（2 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| server/metrics.py | 422 | `metrics_percentile` | 计算分位数（P50/P95/P99 指标） | 无（`metrics.snapshot`/`metrics.prometheus` 是导出端点，不含分位数原语） | missing |
| server/metrics.py | 815 | `metrics_format_labels` | 格式化 Prometheus label 串 | 无 | missing |

### 2.7 `server/snapshot_manager.py`（1 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| server/snapshot_manager.py | 40 | `PySnapshotCache` / `PySnapshotManager` / `GraphStore` | 进程内 snapshot 缓存 + 图查询后端（第 81 行 `PySnapshotCache(...)` 实例化，`_rust_stores` 存放 `GraphStore`） | `snapshot.publish` / `snapshot.stats` / `snapshot.list_workspaces` / `snapshot.evict` + `query.callers` 等 | exists |

> `snapshot.publish` 等服务端 RPC 已有，但 Python 侧 `SnapshotManagerService` 的**进程内缓存语义**（同进程零拷贝查询）没有 RPC 等价物；该文件删除后需改为纯 RPC 客户端，性能特征会变化。

### 2.8 `server/agent_watcher.py`（2 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| server/agent_watcher.py | 50 | `PyDebouncedFileWatcher` | Rust 侧防抖文件监听器（替代 watchdog） | 无（daemon 侧是 `agent_protocol` + `workspace.file.refresh` 推送模型） | missing |
| server/agent_watcher.py | 60 | `canonicalize_source_py` | 监听回调里做源码规范化 | 无 | missing |

### 2.9 `server/watcher.py`（1 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| server/watcher.py | 38 | `PyDebouncedFileWatcher` | 本地开发 watcher 的 Rust 防抖实现 | 无 | missing |

---

## 3. `cli/` 层调用点（2 个）

| 文件 | 行号 | 符号 | 用途 | 替代 RPC | 状态 |
| --- | --- | --- | --- | --- | --- |
| cli/main.py | 9304 | `stats_command_run_py` | `cw stats` 输出格式化短路（数据仍来自 `db.get_stats()`），失败 fail-soft 回 Python | 无专用 RPC（纯格式化；数据面可用 `query.stats`） | missing |
| cli/main.py | 11267 | `build_graph_from_c_files` | `cw build-graph`（F11）本地直接从 .c 文件建内存图并可 dump `.cwsnap` | `workspace.build_graph` | exists |

> `cli/main.py:1139` 已有 `route_rpc("workspace.build_graph", …)` 走 daemon 的全量建图路径，说明 `11267` 是并行的本地旁路。

---

## 4. 无现成 RPC 的调用点（76 个 / 12 文件 + 1 类外部 ABI 面）

### 4.1 A 类：无 drop-in RPC（必须先新增 daemon RPC 或删除该 Python 路径）

| 领域 | 文件 | 个数 | 缺口说明 |
| --- | --- | --- | --- |
| 解析原语 | db/rust_parser_facade.py | 13 | 无 `parse.*`/`canonicalize.*` RPC；daemon 只在 `workspace.file.refresh{,_file}`、`workspace.build_*` 内部解析，不返回 ParseResult |
| 批量落库原语 | db/db_build.py | 12 | 无 batch（symbols/calls/versions/register/diff）粒度 RPC，只有整文件/整 workspace 粒度 |
| manifest facade | db/db_workspace_manifest.py | 1 | 无 `manifest.*` RPC |
| 备份还原族 | server/backup_restore.py | 11 | `backup`/`restore` RPC 仅 registry DB 的 `VACUUM INTO`/回拷；`mcp.backup_restore.backup_file` 仅单文件 |
| staging log 族 | server/staging_log.py | 9 | 只有 `init`/`stats`/rollback 探测 |
| 查询预算族 | server/query_budget.py | 8 | 只有 rollback 探测 |
| CAS/replicator 族 | server/replicator.py | 9 | 只有 `gc.cas`（回收）与 rollback 探测；无 CAS lookup/pin/publish/generation reset |
| 审计签名原语 | db/db_audit_chain.py | 2 | 只有审计日志行存储与链校验，无签名/canonical JSON 原语 |
| 协议帧族 | server/daemon_protocol.py | 5 | daemon 内部实现，非 RPC 面（应删除而非映射） |
| metrics 原语 | server/metrics.py | 2 | 只有导出端点 |
| 本地 watcher | server/agent_watcher.py（2）+ server/watcher.py（1） | 3 | 无 RPC 等价物（进程内监听器） |
| CLI 格式化 | cli/main.py:9304 | 1 | 无 RPC（也可直接改回纯 Python 实现） |

### 4.2 B 类：无 drop-in RPC，但存在「整流程替代」（已含在 A 类，仅标注）

- `db/rust_parser_facade.py` + `db/db_build.py` 的解析/落库原语 → 整体由 `workspace.build_graph`、`workspace.build_directory`、`workspace.file.refresh`、`workspace.file.refresh_file` 承担（CLI/MCP 已在用）。
- `server/agent_watcher.py` + `server/replicator.py` 的解析/规范化 → 由 `workspace.file.refresh`（agent_protocol 推送）承担。

### 4.3 C 类：打包/CI 的 ABI 级消费者（不在 87 内，但阻塞「删除扩展现」）

| 文件 | 行 | 信号 |
| --- | --- | --- |
| release/build.py | 117–196 | 构建并强制校验 `callwarden_core.pyd/.so` 存在，否则 fail-fast |
| release/inspect_pyinstaller_bundle.py | 296–430 | 校验 bundle 内扩展存在且不重复，`spec_from_file_location("callwarden_core", …)` 真实加载验证 |
| release/verify_upgrade_rollback_supply_chain.py | 6 处 | 安装包/回滚链校验依赖扩展存在 |
| setup.py | 85 | `ext_modules=[Extension("callwarden_core", sources=[])]`，把根目录 `.pyd/.so` 打入 wheel |
| .github/workflows/e2e/run_platform_e2e.py | 129–301 | `PyInit_callwarden_core` 符号探测 + 真实 parse 验证 |

---

## 5. 结论：阻塞项

**P0（不解决就无法删除 PyO3）**

1. **解析原语无 RPC（13 + 12 = 25 处）**：`parse_file_lang` / `canonicalize_source_py` / `batch_parse_*` / `load_file_result_from_db` 被本地 build、replicator 回放、agent watcher 三条链路直接调用。daemon 的解析发生在 handler 内部且不返回 ParseResult，**必须先设计 `parse.*`（或 `workspace.parse`）只读 RPC 契约**，否则 local 模式直接断链。
   → **20.1 修订**：本地 build 链路随 20.6 `db/` 生产路径删除，无需 `parse.*` RPC；replicator 回放解析 2 处归 D-INV-03（回放下沉 daemon）；agent_watcher 1 处归 D-INV-05（随推送模型删除）。见 §7.2 C 组。
2. **备份/还原族（11 处）**：`backup`/`restore` RPC 语义仅覆盖 registry DB，`backup_full`（DB+CAS+snapshots）、`list/delete/cleanup/verify_backup` 完全缺失。灾难恢复是治理级能力，不能降级。→ **D-INV-01**。
3. **staging log（9 处）+ CAS/replicator（9 处）**：复制/回放链路是 daemon 权威面，但 Python 侧仍持有 append/read/mark/truncate 与 CAS lookup/pin/publish。这两族缺失会让「Python 只做薄客户端」不成立。→ **D-INV-02 / D-INV-03**。
4. **打包/CI ABI 面（§4.3）**：`setup.py`、`release/build.py`、bundle inspector、E2E workflow 都以「扩展必须存在」为门禁；删除扩展前必须先改这些门禁，否则 CI 与发布直接红。这是发布流程变更，需要 ADR 明确批准。→ 任务 21（发布物检查）承接。

**P1（需新增 RPC 或改造，影响面可控）**

5. `query_budget`（8 处）：若预算控制改为 daemon 内部执行，Python 侧 `QueryBudget` 改为参数透传即可，**无需 RPC**；若保留 Python 侧预算，则需新增 `budget.*` RPC。ADR 必须二选一并写明。→ **D-INV-04**。
6. `audit_compute_signature` / `audit_canonical_json`（2 处）：签名密钥留在 Python 侧是安全反模式，建议下沉 daemon。→ **20.1 修订**：原语仅 `db/db_audit_chain.py` 自身使用，随 20.6 `db/` 删除；签名下沉 daemon 在 20.6 验收确认（§7.2 C 组）。
7. `metrics_percentile` / `metrics_format_labels`（2 处）：纯计算，可直接用 Python 实现替代（不必新增 RPC），但需接受性能差。→ 20.4 就地替换（§7.2 D 组）。
8. `daemon_protocol.py`（5 处）：**应删除该文件**，不是补 RPC。→ 20.4 就地删除 + 20.8 迁移测试（§7.2 D 组）。

**已具备 RPC、可直接替换（11 处，低风险）**

9. `mcp.schema_migrator.*`（3）、`query.*` 图查询（1）、`detect_clones`（1）、`query.defect_correlation`（1）、`cross_layer_impact`（1）、`semantic_search`/`find_similar_functions`（2）、`snapshot.*`（1）、`workspace.build_graph`（1）。

**口径风险**

10. 「181 / 23」与「87 / 19」是同一批代码的两种口径（grep 行 vs 可执行调用点）。排期采用 **87 / 19**，验收若引用 181 需先做口径转换（§0.3）。

**未知项（无法静态判定）**

- `core_version`（rust_parser_facade:61）：仓库内没有等价版本探测 RPC，是否允许删除该自检需设计确认（标 `unknown`）。
- `server/snapshot_manager.py` 的**进程内缓存语义**：RPC 只能提供数据，无法提供「同进程零拷贝」，性能基线需重新测量（非缺失但不可等价替换）。
- 外部插件/第三方对 `callwarden_core` 的直接 import：仓库内无法静态证明为零；仓库既有审计 `aprime2/pyo3_import_use_audit.md` §6.3 已按 fail-closed 记录，ADR-003 保留该风险声明。

---

## 6. 复核记录

- grep 口径复核命令（2026-12-01）：
  `Select-String -Path server\*.py,db\*.py,cli\*.py,cicd\*.py -Pattern 'callwarden_core'` → server 99/10、db 76/11、cli 4/1、cicd 2/1，合计 181 行 / 23 文件。
- 调用点逐个核对方式：读取每个命中文件的上下文，区分 import、`hasattr`/`getattr` 探测、真实调用与注释；import 与其后同一能力的调用合并为一条，计数结果 db 37 + server 48 + cli 2 = 87。
- 替代 RPC 判定依据：`rust_ext/src/daemon/dispatch.rs` 的路由表、`server/tools/` 的 MCP 工具注册、`server/daemon_client.py` 的客户端方法。

---

## 7. 缺失 RPC 独立任务登记（任务 20.1，2026-12-06）

> tasks.md 20.1：「无替代 RPC 的调用点各登记为独立 daemon 任务，实现并验证之后才允许移除对应调用点」；
> tasks.md §依赖关系：「任务 20.2 至 20.5 在执行前需确认各自的替代 RPC 已存在；缺失的 RPC 作为独立 daemon
> 任务另行规划，完成并验证后才能移除调用点」。
> 本节按领域把 76 个 A 类（missing）调用点登记为独立任务（编号 `D-INV-*`）或明确归属。**登记 ≠ 派工**：
> 各 `D-INV-*` 任务后续由 Planner 按 ownership 正式拆分、绑定 Contract 后才可执行。

### 7.0 登记原则

1. **先有 RPC（或明确删除路径），后移调用点**：`D-INV-*` 任务完成并验证前，对应调用点保留，不得先删。
2. **随宿主路径删除的调用点不新增 RPC**：`db/` 生产路径在任务 20.6 删除（含 cli local/auto 模式分支），
   `db/` 内 28 处 missing 调用点随宿主文件消失，无需补 RPC；归属见 §7.2 C 组。
3. **纯计算原语不新增 RPC**：sha256/分位数/label 格式化等纯计算直接用 Python（hashlib/sorted）重实现，
   归入 20.4/20.5 就地替换。
4. **删除文件优先于补 RPC**：`server/daemon_protocol.py` 生产无引用，直接删除 + 迁移测试。

### 7.1 独立任务卡（D-INV-01 ~ D-INV-05）

| 编号 | 优先级 | 领域 | 覆盖调用点 | 实现路径 | 验收门禁 | 依赖 |
| --- | --- | --- | --- | --- | --- | --- |
| D-INV-01 | P0 | 备份还原 RPC 族 | server/backup_restore.py 7 处（backup_full:203、backup_db_only:296、list_backups:345、delete_backup:404、cleanup_backups:423、restore_backup:569、verify_backup:701） | daemon 新增 `backup.full/list/delete/cleanup/verify` + `restore.full` RPC（daemon 持有 DB/CAS/snapshots 路径权威）；Python 侧改薄客户端；4 处 sha256/校验和纯计算改 Python hashlib | 全量备份 → 删除主库/CAS → 还原 → verify_backup 通过；list/delete/cleanup 各自 E2E；Python 侧无 callwarden_core 引用 | 无 |
| D-INV-02 | P0 | staging log RPC 族 | server/staging_log.py 9 处（append:210、read:245、read_pending:279、mark_applied:295/314、mark_failed:345、truncate:387、compact_applied:424、stats:470） | daemon 新增 `staging.append/read/read_pending/mark_applied/mark_failed/truncate/compact/stats`；Python StagingLog 改薄客户端；引用方 replicator.py:23、watcher.py:394/568 一并改造 | 复制回放链路 E2E（append → read_pending → mark_applied → compact）+ 崩溃恢复场景；Python 侧无 callwarden_core 引用 | 与 D-INV-03 串行（staging 是回放的持久化层） |
| D-INV-03 | P0 | CAS/replicator RPC 族 | server/replicator.py 9 处（compute_cas_key_v1:144、cas_file_generation_reset:426、canonicalize_source_py:657、cas_global_lookup:690、cas_pin:691、cas_publish_with_retry:692、parse_canonical_bytes_py:731、parse_file_lang:740、replicator_get_pending_count:991） | daemon 新增 `cas.key/lookup/pin/publish`、`replicator.pending_count`、`replicator.generation_reset`；回放链路（canonicalize + parse）下沉 daemon 内部，Python 侧不再解析；cas_schema.py 一并改造 | 回放 E2E（生成 → 发布 → lookup 命中 → pin 防回收 → gc 后不误删）；Python 侧无 callwarden_core 引用 | D-INV-02 |
| D-INV-04 | P1 | 查询预算（ADR 二选一） | server/query_budget.py 8 处（budget_create:140、tracker_new:147、visit_node:160、truncate_results:216、preset 4 处:234/251/268/285） | 方案 a（推荐）：预算控制在 daemon 查询执行路径内实施，Python QueryBudget 改参数透传（无 RPC）；方案 b：新增 `budget.*` RPC。ADR 必须记录决策与理由 | ADR 决策记录 + 对应改造 + 预算超限行为测试（deep/shallow 预设生效）；引用方 daemon_client.py:71、snapshot_manager.py:28 改造完成 | 无 |
| D-INV-05 | P1 | watcher 原生替代 | server/agent_watcher.py 2 处（PyDebouncedFileWatcher:50、canonicalize_source_py:60）+ server/watcher.py 1 处（PyDebouncedFileWatcher:38） | agent_watcher.py：agent_protocol 推送模型已覆盖其场景，确认无引用后删除；watcher.py（`cw --watch` 本地开发）：防抖逻辑用 Python watchdog 重写（性能可接受） | watcher 文件变更 → 刷新触发回归；agent_watcher 删除后 E2E 不回归；Python 侧无 callwarden_core 引用 | 无 |

### 7.2 76 处 missing 调用点归属对账

| 组 | 归属 | 处理方式 | 处数 |
| --- | --- | --- | --- |
| A | D-INV-01 备份还原 RPC 族 | 新增 RPC 后替换 | 11（其中 7 处 RPC + 4 处纯计算改 Python） |
| B | D-INV-02 staging log RPC 族 | 新增 RPC 后替换 | 9 |
| B | D-INV-03 CAS/replicator RPC 族 | 新增 RPC / 回放下沉后替换 | 9 |
| B | D-INV-04 查询预算 | ADR 二选一后改造 | 8 |
| B | D-INV-05 watcher 原生替代 | 删除或 Python watchdog 重写 | 3 |
| C | 随 20.6 `db/` 生产路径删除 | 不新增 RPC，随宿主文件消失 | 28（解析原语 25 + manifest 1 + 审计签名 2） |
| D | 非 RPC 处理（20.4/20.5 就地） | 删除文件 / Python 重实现 | 8（daemon_protocol 5 + metrics 2 + cli stats 1） |
| **合计** | | | **76** |

C 组明细（随 20.6 删除，无需 RPC）：

- `db/rust_parser_facade.py` 13 + `db/db_build.py` 12（解析原语）：本地 build 链路随 cli local/auto 模式与
  `db/` 生产路径删除；daemon 建图走 `workspace.build_*` 内部解析。
- `db/db_workspace_manifest.py` 1（manifest facade）：随 `db/` 删除；manifest 能力由 daemon 权威面承接。
- `db/db_audit_chain.py` 2（审计签名原语）：随 `db/` 删除；审计链签名/校验由 daemon 侧承接，
  20.6 验收必须确认 `audit_log.append` / `audit_verify_chain` 链路在无扩展下完整。

D 组明细（非 RPC，20.4/20.5 就地处理）：

- `server/daemon_protocol.py` 5 处：生产代码无引用（仅 `tests/test_build_graph_async_client.py`、
  `tests/test_phase4_1_daemon_protocol_diff.py`），20.4 删除文件 + 按任务 20.8 迁移测试。
- `server/metrics.py` 2 处（metrics_percentile:422、metrics_format_labels:815）：纯计算，20.4 用 Python
  重实现（sorted + 线性插值；字符串格式化），不新增 RPC。
- `cli/main.py:9304`（stats_command_run_py）1 处：20.5 改 Python 格式化（数据面 `query.stats` RPC 已有）。

### 7.3 与任务 20.2-20.5 的执行边界

- 20.2-20.5 只替换 **替代 RPC 已存在** 的调用点（清单 11 处 exists 类）与 D 组非 RPC 处理项；
  A/B 组（D-INV-01 ~ 05）调用点在 RPC 就绪前保留，不得以「先删后补」方式推进。
- `db/` 内 exists 类调用点（db_base 4、db_vector 2、db_impact 1、db_evolution 1、db_clone_detection 1）
  按 20.2/20.3 替换为 RPC；若其宿主文件随后在 20.6 删除，替换以「生产引用先断开」为准。
- `server/` 残余 `db/` 直连引用（`job_handlers.py` 6 处延迟 import、`job_executor.py:63`、
  `_mcp_common.py:127`、`tools/tools_workspace.py:253`）不在 87 调用点清单内，但属于 20.6
  「不打开任何数据库文件」门禁的阻塞项，由 20.4/20.6 一并清零。
- 20.5 的 `cli/main.py` 串行次序：20.5 → 19.5（`cw graph` 处置）→ 20.6（local/auto 分支删除）。

### 7.4 复核记录（2026-12-06）

- 引用关系核实：`server/` 无 `from callwarden.db import` 顶层引用；残余 5 文件 10 处延迟 import
  （job_handlers 6、job_executor 1、_mcp_common 1、tools_workspace 1、+ cas_schema 对 replicator 的
  server 内引用）；`cli/` 无 db 引用。
- `server/daemon_protocol.py` 生产引用核实：仅 2 个测试文件引用，生产 0 引用 → 删除方向确认。
- `db/db_audit_chain.py` 审计签名原语引用核实：仅自身 + tests → 随 `db/` 删除方向确认。
- 76 处归属对账：A 组 11 + B 组 29 + C 组 28 + D 组 8 = 76，与 §4.1 A 类总数一致。
