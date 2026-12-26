# 架构设计

先读现行生产路径。历次 schema、Python Mixin 和 PyO3 的设计记录按所需章节追溯。

## 整体架构

```text
AI Agent → CLI / MCP adapter → Rust cw-daemon → SQLite、Git 与图谱
```

### 分层说明

| 层 | 职责和入口 |
|---|---|
| 客户端 | [CLI](../cli/main.py) 提供命令解析。[FastMCP](../server/mcp_server.py) 组装 [工具 adapter](../server/tools)。工具和命令以当版 [CLI](cli_reference.md) 和 [MCP](mcp_tools.md) 清单为准。 |
| 核心 | [Rust daemon](../rust_ext/src/daemon) 负责解析、图谱、治理和数据写入。[daemon 架构](#daemon-架构d0-跨平台-daemon-化)记录服务设计。 |
| 数据 | 连接到 daemon 后按[工作区及数据源](agent-lessons.md#workspace-source-readback)分别读回活动图谱、治理库、工具链库与注册表。 |
| 兼容和测试 | [Python db/](../db)保留 schema 源及测试支持，默认生产 wheel 排除。旧客户端直连、Mixin 与 PyO3 架构可用 `git show 58787776:docs/architecture.md` 追溯。 |

## 数据库架构

### 用户级单库 + workspace 逻辑隔离

以下小节记录旧 Python 存储拓扑。现行数据源按[工作区及数据源](agent-lessons.md#workspace-source-readback)读回。

每个用户使用一个统一的 SQLite 数据库，路径格式：

```
$HOME/.callwarden/callwarden.db
```

- 一个用户一个数据库，所有项目共用
- 项目间通过 `workspaces` 表的 `workspace_id` 字段在所有业务表中逻辑隔离
- 所有查询自动带 `WHERE workspace_id = ?` 过滤
- 相同文件跨项目只解析一次（Global CAS 共享）
- 实现见 `config.py:get_project_db_path()`
- 旧版多库迁移：`cw gc db-migrate-single` 已退役，手工 `sqlite3 ATTACH` 指引见 [cli_reference.md](cli_reference.md)

### Schema 版本

当前 Schema 版本：**v62**

```
v4  Git 集成表（git_commits / git_file_changes / git_symbol_changes）
v5  向量嵌入表（symbol_embeddings，BLOB 存储 + Rust/numpy 余弦相似度，sqlite-vec 待落地）
v6  符号摘要表（symbol_summaries，AI 摘要版本化）
v7  任务管理表（tasks / task_steps / change_audit）
v8  文件所有权表（file_ownership）
v9  覆盖率数据表（coverage_data，LCOV/Cobertura 行级覆盖率）
v10 守护者架构表（guardrail_rules/findings + change_impacts + evolution_metrics + defect_patterns/fixes）
v11 Token 节省账本表（token_savings_ledger）
v12 安全文件编辑审计表（file_edit_audit，propose_edit 流水线）
v13 跨仓库分析表（cross_repo_deps）
v14 归档文件表（archived_files，GC 可恢复归档闭环）
v15 父子任务表（tasks 加 parent_id / depth / sort_order 字段，支持任务树）
v16 外部依赖表（external_symbols + package_versions，追踪外部包符号）
v17 任务-符号变更归因表（task_symbol_changes，任务编辑与符号变更的关联）
v18 package_versions 增强（加 last_seen_at / last_used_at / import_source，冷数据追踪）
v19 GC 策略表（gc_policies，retention 策略配置）
v20 GC 运行审计表（gc_runs，GC 运行记录与归档明细）
v21 任务质量门禁表（task_quality_findings，阻塞/警告级别 finding）
v22 审计签名链表（audit_chain，HMAC 签名的审计链）
v23 Agent Rule Memory 表（agent_rule_candidates / agent_rules / agent_rule_sync_log）
v24 任务状态机完整化（tasks 加 applied_at 字段，支持 review → applied → closed 流转）
v25 自举闭环扫描基线表（workspace_scan_runs，扫描运行记录与变化检测）
v26 symbols 表 UNIQUE 索引（file_instance_id, name, start_line）+ UPSERT，防止重复符号、支持并发安全写入
v27 重复代码对表（clone_pairs，记录 Type-1/2/3 克隆检测结果，支持重构决策）
v28 file_versions 表 ast_cache BLOB 字段（tree-sitter AST 序列化，支持 AST 级增量解析）
v29 审计签名密钥轮换表（audit_key_rotations，记录密钥轮换时间点，支持按 key_id 验证旧记录）
v30 workspaces 表 active_task_id 字段（active task 持久化，替代 CALLWARDEN_TASK_ID 环境变量）
v31 FTS5 全文索引（symbols_fts 虚拟表 + 同步触发器，search_symbols 从 LIKE 改为 FTS5 子串匹配）
v32 删除 calls(callee_name) 索引，当前调用查询优先使用 Rust GraphStore
v33 用 calls(callee_id) resolved 部分整数索引替代 calls(callee_qualified) 长文本索引
v37 L2 破坏性 git 操作记录表 destructive_operations（force push 等记录，软门禁）
v38 get_stats 加速索引（by_kind / depth_distribution GROUP BY 优化，部分索引 + ANALYZE）
v39 call_chain_up/down 加速索引 idx_call_versions_callee_current（BFS 按 callee_qualified 走索引）
v40 A14 增量扫描 — semgrep_findings 加 scan_id 字段 + 索引（关联 finding 到 scan，支持增量清理）
v41 P1-2 修复 — 跨仓库依赖去重 UNIQUE 索引（detect_cross_repo_deps 五元组幂等）
v42 迁移回滚配置表（rollback_config，全量 Rust 迁移自举计划用：每个功能子任务 wire-production step 登记生产入口/回滚入口/回滚窗口）
v43 P1 契约驱动事件表（task_contract_revisions / task_role_view_events / task_verdict_events / task_evidence_events / task_gate_decisions + verifier_registry / verifier_revocation_records / evidence_retention_config，append-only）
v44 P2 依赖图与环检测表（task_dependencies / artifact_identities / interface_identities / interface_provider_selections / dependency_edges + 索引，artifact/interface identity 与 freshness）
v45 P3 Identity/Attestation 表（action_identities / attestation_records / attestation_revocation_records，Agent 身份审计：agent_id/session_id/model_id/role + 撤销账本 Revocation_Mode CHECK 约束）
v46 P4 assignment/lease 表（task_assignments / task_leases / task_lease_events，token 只存 hash，同 task+role 单一当前 lease 部分唯一索引）
v47 Agent 协同任务表（task_events 加 role/agent_session_id/contract_hash，agent_registrations 表，daemon TaskCollabStore 权威单写）
v48 guardrail_findings workspace_id 归属（0 → 真实 workspace，避免 orphan 隔离失败）
v49 复审 P0-1 修复（v48 陈旧二进制抢先打标缺列自愈 + storage.rs 列级校验短路）
v50 Agent Identity + Role Contract（agent_registrations 扩展 identity 最小字段：agent_instance_id/client_id/provider/model_id/model_mode/system_fingerprint/runtime_hash/session_id/role；新增 role_contracts 冻结合同表：skill/prompt hash、allowed/forbidden paths、commands、acceptance_checks、required_evidence、handoff_to、independence、revision/is_current）
```

### v62 变更摘要（SOP 节点模型扩展）

v62（T-1795466678317-5f23dbcc，设计 `docs/design/sop-node-model-extension-design.md` §2）：
`task_steps` 加列 `node_type/gate_prompt/sub_task_id/reject_to_step_id/max_reworks/max_attempts/retry_strategy/attempt/rework_count/feedback/gate_result`；`change_audit` 加列 `attempt`。旧行默认 `agent/0`，行为与 v61 完全一致（向后兼容）；迁移 `_migrate_v61_to_v62` 幂等可重跑。

源码依据：`db/schema.py` 版本注释与 `SCHEMA_VERSION = 62`；`rust_ext/src/abi_contract.rs` `pub const SCHEMA_VERSION: u32 = 62`（Rust 侧镜像常量，真相源在 `db/schema.py`）；迁移函数见 `db/db_base.py:_migrate_v61_to_v62`。

Schema 迁移在 `db_base.py` 中自动执行（启动时检测版本并增量 ALTER TABLE）。每个版本迁移函数命名为 `_migrate_v<N>_to_v<N+1>`，使用 `CREATE TABLE IF NOT EXISTS` + `ALTER TABLE ADD COLUMN` 保证幂等性。

### WAL 模式

SQLite 启用 WAL（Write-Ahead Logging）模式：
- 多读者并发，单写者排队
- 读写不互相阻塞
- 适合 MCP Server 长连接场景

## 核心表结构

### 内容寻址存储（Hash 去重）

Call Warden 采用**内容寻址**设计：相同内容只存一次，通过 hash 关联。

```
file_contents (content_hash PK)  ←─── file_instances (path 维度)
        │
        └─── file_versions (历史版本)

symbol_contents (content_hash PK) ←─── symbols (当前快照)
        │
        ├─── file_symbol_versions (版本关联)
        ├─── comments (注释)
        ├─── symbol_embeddings (向量)
        └─── symbol_summaries (摘要)
```

### file_contents（文件内容表）

按 content_hash 唯一存储，相同内容只存一次。

| 字段          | 类型    | 说明                        |
| ------------- | ------- | --------------------------- |
| content_hash  | TEXT PK | SHA-256 内容哈希            |
| language      | TEXT    | 语言（rust/typescript/...） |
| total_lines   | INTEGER | 总行数                      |
| first_seen_at | REAL    | 首次发现时间戳              |

### file_instances（文件实例表）

一个内容可出现在多个工作区的多个路径（path 为副键）。

| 字段                 | 类型       | 说明                         |
| -------------------- | ---------- | ---------------------------- |
| id                   | INTEGER PK | 实例 ID                      |
| workspace_id         | INTEGER FK | 工作区 ID                    |
| rel_path             | TEXT       | 相对路径                     |
| abs_path             | TEXT       | 绝对路径                     |
| current_content_hash | TEXT FK    | 当前内容 hash                |
| mtime                | REAL       | 修改时间                     |
| status               | TEXT       | pending/parsed/stale/deleted |
| module_path          | TEXT       | 模块路径                     |

UNIQUE 约束：`(workspace_id, rel_path)`

### symbol_contents（符号内容表）

按 content_hash 唯一，相同函数体只存一次（跨文件/跨仓库去重）。

| 字段            | 类型    | 说明                              |
| --------------- | ------- | --------------------------------- |
| content_hash    | TEXT PK | 符号内容 SHA-256                  |
| name            | TEXT    | 符号名                            |
| kind            | TEXT    | fn/method/class/struct/enum/trait |
| content         | TEXT    | 完整源代码                        |
| signature       | TEXT    | 签名                              |
| has_comment     | INTEGER | 是否有注释                        |
| comment_content | TEXT    | 注释内容                          |
| qualified_name  | TEXT    | 限定名                            |

### symbols（符号表 — 当前快照）

查询优化用的当前快照表。

| 字段                  | 类型       | 说明           |
| --------------------- | ---------- | -------------- |
| id                    | INTEGER PK | 符号 ID        |
| file_instance_id      | INTEGER FK | 文件实例       |
| symbol_hash           | TEXT FK    | 符号内容 hash  |
| name                  | TEXT       | 符号名         |
| kind                  | TEXT       | 类型           |
| visibility            | TEXT       | public/private |
| start_line / end_line | INTEGER    | 位置           |
| signature             | TEXT       | 签名           |
| has_comment           | INTEGER    | 注释标志       |
| qualified_name        | TEXT       | 限定名         |
| depth                 | INTEGER    | 调用深度       |

### calls（调用关系表 — 当前快照）

| 字段             | 类型       | 说明                      |
| ---------------- | ---------- | ------------------------- |
| caller_id        | INTEGER FK | 调用者符号 ID             |
| caller_name      | TEXT       | 调用者名                  |
| callee_name      | TEXT       | 被调用者名                |
| callee_qualified | TEXT       | 被调用者限定名            |
| callee_file      | TEXT       | 被调用者文件              |
| callee_id        | INTEGER    | 被调用者符号 ID（解析后） |
| call_line        | INTEGER    | 调用行号                  |
| is_cross_file    | INTEGER    | 是否跨文件调用            |

### file_versions（文件版本表）

记录每个文件实例的所有历史版本。

| 字段             | 类型       | 说明                                                   |
| ---------------- | ---------- | ------------------------------------------------------ |
| file_instance_id | INTEGER FK | 文件实例                                               |
| version_num      | INTEGER    | 版本号（递增）                                         |
| content_hash     | TEXT FK    | 内容 hash                                              |
| mtime            | REAL       | 修改时间                                               |
| parsed_at        | REAL       | 解析时间                                               |
| is_current       | INTEGER    | 是否当前版本                                           |
| is_deleted       | INTEGER    | 是否已删除                                             |
| commit_hash      | TEXT       | 关联 commit                                            |
| ast_cache        | BLOB       | tree-sitter AST 序列化字节流（v28 新增，支持增量解析） |

### file_symbol_versions（文件-符号关联表）

记录每个文件版本包含哪些符号及位置，用于历史回溯和注释恢复。

| 字段                  | 类型       | 说明          |
| --------------------- | ---------- | ------------- |
| file_version_id       | INTEGER FK | 文件版本      |
| symbol_hash           | TEXT FK    | 符号内容 hash |
| qualified_name        | TEXT       | 限定名        |
| start_line / end_line | INTEGER    | 位置          |
| module_path           | TEXT       | 模块路径      |
| depth                 | INTEGER    | 调用深度      |
| is_deleted            | INTEGER    | 是否已删除    |

### 守护者架构表（v10）

| 表                 | 说明                                     |
| ------------------ | ---------------------------------------- |
| guardrail_rules    | 安全护栏规则定义（DB/API/Incident 三类） |
| guardrail_findings | 规则扫描结果（open/resolved/wontfix）    |
| change_impacts     | 跨层影响分析结果                         |
| evolution_metrics  | 演化指标缓存（变更频率、缺陷数、热点分） |
| defect_patterns    | 缺陷模式库                               |
| defect_fixes       | 缺陷修复案例                             |

### 任务与编辑审计表（v7 + v12 + v15 + v24）

| 表              | 说明                                                                                                                                                                             |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| tasks           | 任务（open/in_progress/review/applied/closed/reverted）。v15 加 `parent_id` / `depth` / `sort_order` 支持父子任务树；v24 加 `applied_at` 字段支持 review → applied → closed 流转 |
| task_steps      | 任务步骤（pending/in_progress/done/failed/blocked）                                                                                                                              |
| change_audit    | 变更审计日志（hash + diff）                                                                                                                                                      |
| file_edit_audit | propose_edit 审计流水线（pending/applied/reverted/failed）                                                                                                                       |

### 归档与 GC 表（v14 + v19 + v20）

| 表             | 说明                                                                                                                                                                                                                 |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| archived_files | 归档文件元数据（v14）。`file_instances.status='archived'` 时记录归档原因、符号/调用数快照、归档时间戳，便于 GC 可恢复归档闭环                                                                                        |
| gc_policies    | GC 策略配置（v19）。每个 workspace 一行，包含 `older_than_days` / `keep_versions` / `include_external` / `backup_enabled` 等 retention 参数                                                                          |
| gc_runs        | GC 运行审计（v20）。每次 retention/archive/purge 记一行，含 `policy_json`（策略参数）/ `candidate_counts`（候选明细）/ `deleted_counts`（实删明细）/ `backup_path`（备份路径）/ `status`（running/completed/failed） |

### 外部依赖表（v16 + v18）

| 表               | 说明                                                                                                                                                                                                                     |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| external_symbols | 外部符号表（v16）。存储标准库和第三方包的函数/类/常量，用于跨文件调用解析时查找项目外的被调符号。`qualified_name` 唯一，关联 `package_versions`                                                                          |
| package_versions | 包版本表（v16，v18 增强）。`package_name` + `package_version` 联合主键。v18 加 `last_seen_at`（依赖清单最近看到时间）/ `last_used_at`（最近被调用解析命中时间）/ `import_source`（manifest/manual/stdlib）用于冷数据追踪 |

### 任务-符号变更归因表（v17）

| 表                  | 说明                                                                                                                                                                                                                                                                    |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| task_symbol_changes | 任务-符号变更归因（v17）。记录一次任务/步骤/编辑行为为什么导致某个符号版本变化，含 `task_id` / `step_id` / `edit_audit_id` / `symbol_hash_before` / `symbol_hash_after` / `change_type` / `source`。事实层仍是 `file_symbol_versions` / `symbol_contents`，本表只做归因 |

### 任务质量门禁表（v21）

| 表                    | 说明                                                                                                                                                                                                                                                                          |
| --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| task_quality_findings | 任务质量门禁发现（v21）。把 Semgrep、复杂度、调用链一致性、scope violation、i18n 硬编码等质量问题挂到 task/step 上。`severity`：info/warn/error/block（block 阻止任务进入 done）；`status`：open/resolved/wontfix；`source`：semgrep/file_health/call_chain/scope/i18n/manual |

### 审计签名链表（v22 + v29）

| 表                  | 说明                                                                                                                                                                                                                                                                                                                                                   |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| audit_chain         | 审计签名链（v22）。为 `task_quality_findings` / `change_audit` / `file_edit_audit` 等关键审计表生成可验证的 hash/HMAC 链。每条记录含 `payload_hash` + `prev_signature` + `record_signature`，形成链式结构。`signing_key_id`：`'local'` 表示本地 SHA-256 链；可通过环境变量 `CALLWARDEN_AUDIT_HMAC_KEY` 或 `~/.callwarden/audit.key` 切换到 HMAC-SHA256 |
| audit_key_rotations | 审计签名密钥轮换表（v29）。记录每次密钥轮换的 `key_id` / `key_secret` / `rotated_at` / `is_active`，支持按时间点选择对应密钥验证旧记录。轮换后新记录用新 key 签名，旧记录保持原签名；验证时按 `signing_key_id` 查找对应密钥                                                                                                                            |

### Agent Rule Memory 表（v23）

| 表                    | 说明                                                                                    |
| --------------------- | --------------------------------------------------------------------------------------- |
| agent_rule_candidates | 候选规则（pending/accepted/rejected），由 Agent 观察或从 task_quality_findings 自动提取 |
| agent_rules           | 已生效规则（active/deprecated/removed），accept 后写入，按 scope 匹配注入到上下文       |
| agent_rule_sync_log   | AGENTS.md 同步日志（dry_run/apply 都记录，含 before/after hash）                        |

### 自举闭环与代码克隆表（v25 + v27）

| 表                  | 说明                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| workspace_scan_runs | 工作区扫描基线记录（id / workspace_id / purpose / task_id / step_id / baseline_type / git_head / git_merge_base / git_status_hash / root_mtime / file_count / manifest_hash / changed_files_json / metadata_json / started_at / completed_at / status）。`purpose` 取值 `bootstrap`（启动时基线）/ `task_capture`（task_capture_diff 触发）；`status` 走 `running → completed/failed`；三个索引 `idx_workspace_scan_runs_workspace/task/git_head` |
| clone_pairs         | 重复代码检测对（id / workspace_id / symbol_a_id / symbol_b_id / clone_type / similarity / token_hash / lines_a / lines_b / detected_at）。`clone_type` 取值 1=Type-1 完全相同 / 2=Type-2 重命名 / 3=Type-3 微调；`similarity` 0.0-1.0；五个索引 `idx_clone_pairs_workspace/symbol_a/symbol_b/type` + `idx_clone_pairs_unique`（UNIQUE）                                                                                                           |

## Mixin 架构（测试支持层）

### 定位：仅测试支持

`db/` 包是**仅测试支持层（test-support only）**：业务/DB 逻辑已 100% 下沉 Rust daemon，生产侧（cli / server / cicd）零 `db` 导入，`import callwarden` 不加载任何 `callwarden.db.*` 模块（由 `tests/convergence/test_db_retire_prod_purity.py` 守卫锁定）。遗留类 `CodeGraphDB` 仍被 tests/ 直接使用来构造离线测试夹具；生产代码不得导入本包（`db/__init__.py` 明示）。本节清单描述的是**测试夹具的 Mixin 组装**，不代表生产查询或写入路径。

### 设计原理

`CodeGraphDB` 通过 **43 个功能 Mixin + 1 个基类（CodeGraphBase）** 多继承组装，共 **44 个直接基类**（其中 CallChainMixin、IssueAnalyzerMixin 来自 `analyzers/`），每个 Mixin 负责一个功能领域。这种设计：

- **单一职责**：每个 Mixin 只关心自己的表和查询
- **按需组合**：主类只需声明继承即可获得功能
- **易于扩展**：新增功能只需添加新 Mixin
- **避免上帝类**：`db.py` 仅 146 行，职责分散在 44 个直接基类模块中（42 个 `db/` 模块 + 2 个 `analyzers/` 模块）

### Mixin 列表（43 个功能 Mixin + 1 基类 = 44 项）

下表按 `db/db.py` 中 `class CodeGraphDB` 基类声明顺序逐项对应（名称与来源文件以源码为权威，由 `tests/test_architecture_doc.py::test_doc_lists_all_mixins` 以 AST 静态核对）。

| #   | Mixin                  | 文件                                   | 职责                                                                                                     |
| --- | ---------------------- | -------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| 1   | CodeGraphBase          | db_base.py                             | 核心基类：连接、schema 迁移、工作区管理                                                                  |
| 2   | BuildMixin             | db_build.py                            | 构建：文件扫描、解析、调用图构建                                                                         |
| 3   | QueryMixin             | db_query.py                            | 查询：符号查询、状态、模块图                                                                             |
| 4   | CommentMixin           | db_comment.py                          | 注释恢复                                                                                                 |
| 5   | GitMixin               | db_git.py                              | Git 集成                                                                                                 |
| 6   | MetricsMixin           | db_metrics.py                          | 代码度量（圈复杂度、耦合度、健康检查）                                                                   |
| 7   | SummaryMixin           | db_summary.py                          | 代码摘要与项目简报                                                                                       |
| 8   | VectorMixin            | db_vector.py                           | 向量嵌入与语义搜索                                                                                       |
| 9   | OwnershipMixin         | db_ownership.py                        | 文件所有权（CODEOWNERS + git blame）                                                                     |
| 10  | TaskMixin              | db_tasks.py                            | 任务驱动 MCP（任务/步骤/审计）                                                                           |
| 11  | CallChainMixin         | analyzers/call_chain.py                | 调用链分析                                                                                               |
| 12  | IssueAnalyzerMixin     | analyzers/issues.py                    | 缺陷检测                                                                                                 |
| 13  | CoverageMixin          | db_coverage.py                         | 覆盖率统计与智能分析（继承并包装 analyzers/coverage.py 的注释覆盖率启发式）                              |
| 14  | GuardrailMixin         | db_guardrail.py                        | 生产安全护栏                                                                                             |
| 15  | ImpactMixin            | db_impact.py                           | 变更影响智能（blast_radius、跨层）                                                                       |
| 16  | EvolutionMixin         | db_evolution.py                        | 代码演化智能（频率、热点、churn）                                                                        |
| 17  | DefectKbMixin          | db_defect_kb.py                        | 缺陷知识库                                                                                               |
| 18  | TokenSavingsMixin      | db_token_savings.py                    | Token 节省账本                                                                                           |
| 19  | BranchMixin            | db_branch.py                           | 分支感知图谱                                                                                             |
| 20  | EditSafetyMixin        | db_edit.py                             | 安全文件编辑（propose_edit）                                                                             |
| 21  | CrossRepoMixin         | db_cross_repo.py                       | 跨仓库分析                                                                                               |
| 22  | LspMixin               | db_lsp.py                              | LSP 集成                                                                                                 |
| 23  | CheckGateMixin         | db_check_gate.py                       | 检查门禁（F6）                                                                                           |
| 24  | GCMixin                | db_gc.py                               | 代码图谱 GC：分代回收机制（新生代/老年代）                                                               |
| 25  | StdlibMixin            | db_stdlib.py                           | 标准库符号表：管理 Python 标准库符号信息，用于跨文件调用解析                                             |
| 26  | ExternalMixin          | db_external.py                         | 第三方包解析（多语言通用版）：从已安装包提取函数/类/常量符号                                             |
| 27  | TaskAttributionMixin   | db_task_attribution.py                 | 任务-符号变更归因层：链接 edit audit 到符号版本变更                                                      |
| 28  | TaskQualityMixin       | db_task_quality.py                     | 任务质量门禁：承载任务完成门禁发现                                                                       |
| 29  | AuditChainMixin        | db_audit_chain.py                      | 审计签名链：关键审计表的签名记录与验证                                                                   |
| 30  | AgentRulesMixin        | db_agent_rules.py                      | Agent Rule Memory：候选规则审核、scope 匹配注入、AGENTS.md 同步                                          |
| 31  | BootstrapMixin         | db_bootstrap.py                        | 自举闭环：扫描基线检测（workspace_scan_runs）、task_capture_diff 闭环入口、bootstrap_status 健康摘要     |
| 32  | CloneDetectionMixin    | db_clone_detection.py                  | 重复代码检测：基于 tree-sitter token 序列检测 Type-1/2/3 克隆                                            |
| 33  | JobMixin               | db_jobs.py                             | 后台任务系统：clone/vector/semgrep 等耗时操作异步执行                                                    |
| 34  | CloneGroupMixin        | db_clone_groups.py                     | Clone Groups 存储：替代 clone_pairs 的分组存储                                                           |
| 35  | TestRelationMixin      | db_tests.py                            | 测试关联：建立 test_fn ↔ 被测 fn 的关联关系                                                              |
| 36  | DashboardMixin         | db_dashboard.py                        | 项目综合状态报表：聚合各 Mixin 查询输出项目级驾驶舱数据（`cw dashboard` / `get_project_dashboard`）      |
| 37  | RollbackConfigMixin    | db_rollback_config.py                  | 迁移回滚配置：rollback_config 表注册/查询/紧急回滚开关（schema v42，全量 Rust 迁移自举计划用）           |
| 38  | TaskContractsMixin     | db_task_contracts.py                   | P1 契约驱动协作：Canonical Envelope、revision 发布、Contract_Hash（schema v43）                          |
| 39  | TaskReviewsMixin       | db_task_reviews.py                     | P3 独立审核证明：blind verdict/reveal/amendment、reviewer/implementer Identity（Req 10.1-10.5）          |
| 40  | TaskEvidenceMixin      | db_task_evidence.py                    | P1 Evidence 账本：快照绑定、追加式 Evidence 与 freshness（schema v43）                                   |
| 41  | TaskGateMixin          | db_task_gate.py                        | Evidence Gate 判定内核：Blocking Clause、Profile_Policy_Matrix、Identity fail-closed（P1+P3）            |
| 42  | TaskDependenciesMixin  | db_task_dependencies.py                | P2 依赖模型：四类依赖、artifact/interface identity、环检测（schema v44）                                 |
| 43  | TaskIdentityMixin      | db_task_identity.py                    | P3 Identity/Attestation：action 身份记录、会话/家族分离、daemon Attestation 校验、撤销派生（schema v45） |
| 44  | LeaseMixin             | db_task_leases.py                      | P4 安全 Lease：assignment、token hash、fencing counter、append-only 事件（schema v46）                   |

### 退役或未继承项（不计入现行清单）

以下条目曾出现在历史清单中，当前 `CodeGraphDB` **不再继承**，不计入上面 44 项，也不代表生产查询或写入路径：

| 条目                   | 文件                                     | 状态                                                                                          |
| ---------------------- | ---------------------------------------- | --------------------------------------------------------------------------------------------- |
| ~~MigrateMixin~~       | ~~db_migrate.py~~（已删除）              | 已退役（KR-2026-10-23-A），手工 `sqlite3 ATTACH` 指引见 [cli_reference.md](cli_reference.md)  |
| CasMixin               | db_cas.py（现为兼容垫片，无 Mixin 类）   | 未继承：CAS 建表/键计算已下沉 `cas_schema.py` 与 Rust daemon                                  |
| DaemonMixin            | db_daemon.py（现为兼容垫片）             | 未继承：workspace registry 已下沉 `server/daemon_registry.py` 与 Rust daemon                  |
| ToolchainMixin         | db_toolchain.py（现为兼容垫片）          | 未继承：工具链存储已下沉 `toolchain_store.py` 与 Rust daemon                                  |
| WorkspaceManifestMixin | db_workspace_manifest.py（现为兼容垫片） | 未继承：manifest 查询已下沉 Rust daemon（`rust_manifest_query`）                              |

历史命名勘误（以 `db/db.py` 实际基类名为准）：`CloneGroupsMixin → CloneGroupMixin`、`JobsMixin → JobMixin`、`TestsMixin → TestRelationMixin`、`GcMixin → GCMixin`。

### 组装方式

`db/db.py` 的核心实现（44 个直接基类，按声明顺序，与上表逐行对应）：

```python
class CodeGraphDB(
    CodeGraphBase,
    BuildMixin,
    QueryMixin,
    CommentMixin,
    GitMixin,
    MetricsMixin,
    SummaryMixin,
    VectorMixin,
    OwnershipMixin,
    TaskMixin,
    CallChainMixin,
    IssueAnalyzerMixin,
    CoverageMixin,
    GuardrailMixin,
    ImpactMixin,
    EvolutionMixin,
    DefectKbMixin,
    TokenSavingsMixin,
    BranchMixin,
    EditSafetyMixin,
    CrossRepoMixin,
    LspMixin,
    CheckGateMixin,
    GCMixin,
    StdlibMixin,
    ExternalMixin,
    TaskAttributionMixin,
    TaskQualityMixin,
    AuditChainMixin,
    AgentRulesMixin,
    BootstrapMixin,
    CloneDetectionMixin,
    JobMixin,
    CloneGroupMixin,
    TestRelationMixin,
    DashboardMixin,
    RollbackConfigMixin,
    TaskContractsMixin,
    TaskReviewsMixin,
    TaskEvidenceMixin,
    TaskGateMixin,
    TaskDependenciesMixin,
    TaskIdentityMixin,
    LeaseMixin,
):
    """代码知识图谱数据库 - 整合所有功能模块的主类"""

    def __init__(self, db_path: str = "", workspace_root: Optional[str] = None):
        super().__init__(db_path=db_path, workspace_root=workspace_root)
```

所有 Mixin 共享同一个 SQLite 连接和游标（由 CodeGraphBase 提供），通过 `self.conn` 和 `self.cursor` 访问数据库。

## P3 Identity 与 Attestation 架构（Req 10.1-10.18, 13.4）

P3 把「谁以哪个 agent/session/model 执行动作」与任务授权解耦：

- **Identity**：`action_identities` 表记录每次 contract/view/verdict/evidence/gate/
  state_transition 动作的 `agent_id/session_id/model_id/role`（Req 10.1），四字段
  必填、缺失即 fail closed，**不得**由 reviewer 自由文本或 ownership 补齐（Req 10.5）。
- **分离校验**：`validate_session_separation`（Reviewer ≠ Implementer session，
  Req 10.2）、`validate_agent_family_separation` / `validate_model_family_separation`
  （high_risk 策略，Req 10.4）。
- **Attestation**：`attestation_records` 表保存 daemon 签发的 Attestation（Req 10.8,
  14.13），绑定 Peer_Identity 派生的 Identity、记录标识、View_Manifest hash 与
  Contract_Hash；客户端自签、issuer 非 daemon、绑定失败或越窗一律判 `invalid`（Req 10.9）。
- **撤销**：`attestation_revocation_records` 是不可变、只追加的账本；每次撤销只追加
  **一条**记录（issuer + 签名密钥键控），`Revocation_Mode` 必填且无默认值
  （`compromised` / `rotated`，Req 10.12）。`invalid` 由查询层按模式语义派生
  （`compromised` 忽略签发时间全量失效；`rotated` 仅晚于撤销时间的记录失效，
  Req 10.13-10.15），**不写入**逐条失效事件（Req 10.10），既有 payload 逐字节不变
  （Req 10.17）；个体失效仍按 Req 6.6 追加事件（Req 10.18）。
- **边界**：Identity 只作 actor attribution，**不等于** assignment、lease、
  ownership 或 SQLite 写锁（Req 10.7, 13.4）；workspace `active_task_id` 仅作 UX 光标，
  不转移身份或授权。
- **调用面**：写操作（任务状态转换、撤销）走 CLI / MCP 写工具；只读查询
  （`get_action_identity` / `check_action_identity` / `check_session_separation` /
  `get_attestation_validity` / `list_attestation_revocations`）返回查询时刻的派生值，
  不持久化派生状态。

## Agent Rule Memory 架构

Agent Rule Memory 是 Call Warden 的项目规则记忆系统，让 Agent 能够把任务执行中观察到的规律沉淀为可复用的规则，并在后续任务中按上下文自动注入，形成"观察 → 沉淀 → 审核 → 注入 → 同步"的闭环。

### 数据流

```
[Agent 观察]                     [自动提取]
     │                               │
     ▼                               ▼
 rule_candidate_create     extract_rule_candidates_from_quality_findings
     │                               │
     └──────────┬────────────────────┘
                ▼
   agent_rule_candidates (pending)
                │
       ┌────────┴────────┐
       ▼                 ▼
 rule_candidate_     rule_candidate_
 accept              reject
       │
       ▼
   agent_rules (active)
       │
       ├──► get_applicable_rules(context) ──► 注入到 task_next_step /
       │                                         work_next_job /
       │                                         get_symbol /
       │                                         file_symbol_content
       │
       └──► rule_sync_agents_md(dry_run/apply) ──► AGENTS.md 标记区
                                                    + agent_rule_sync_log
```

### Scope 匹配

`agent_rules.scope_json` 是一个 JSON 对象，支持以下字段：

| 字段              | 类型        | 匹配方式                                     |
| ----------------- | ----------- | -------------------------------------------- |
| `languages`       | `list[str]` | 上下文 `languages` 任一命中即匹配（OR）      |
| `file_patterns`   | `list[str]` | glob 匹配（如 `src/api/**/*.py`）            |
| `symbol_kinds`    | `list[str]` | `fn` / `method` / `class` / `struct` 等      |
| `actions`         | `list[str]` | `edit` / `delete` / `create` 等              |
| `finding_types`   | `list[str]` | 与 `task_quality_findings.finding_type` 对齐 |
| `module_prefixes` | `list[str]` | 前缀匹配（如 `crate::payment::`）            |

**匹配规则**：
- 空 scope = 全局匹配
- 同字段内多值 OR
- 不同字段间 AND
- 命中字段越多，匹配精度越高

**排序**：severity 优先级（`critical > error > warning > info`）→ 命中字段数（越多越靠前）→ `updated_at` 倒序。

### 注入点（fail-soft）

规则注入采用 **fail-soft** 模式：规则查询失败时降级为空列表，不阻塞主流程。已接入的注入点：

| 注入点                         | 返回字段                                     | 上下文来源                  |
| ------------------------------ | -------------------------------------------- | --------------------------- |
| `task_next_step`               | `applicable_rules`                           | 任务关联的 file/symbol/kind |
| `work_next_job`                | `project_rules` + `context.applicable_rules` | 当前 job 的符号上下文       |
| `build_structured_instruction` | `project_rules`                              | 全局 active 规则            |
| `get_symbol`                   | `applicable_rules`                           | 符号的语言/类型/文件        |
| `file_symbol_content`          | `applicable_rules`                           | 文件的语言/路径             |

### AGENTS.md 同步

`rule_sync_agents_md` 把 active 规则同步到 AGENTS.md 的标记区（`<!-- CALLWARDEN_RULES_START -->` ~ `<!-- CALLWARDEN_RULES_END -->`），不触碰人工维护区域。

**安全策略**：
- `dry_run=True`（默认）：只返回 `preview`，不写文件
- `dry_run=False`（apply）：只替换标记区之间内容，保留标记区外的人工内容
- 标记区不存在时返回 `error` + `suggested_block`（需先调用 `rule_insert_agents_md_block`）
- 每次同步写入 `agent_rule_sync_log`，记录 `before_hash` / `after_hash` / `rule_count`

### 启动时自动同步（C2）

Call Warden 在以下两个入口点自动触发 `rule_sync_agents_md(dry_run=False)`，让规则无需手动同步即可生效：

| 入口点                        | actor                | 触发时机                                        | fail-soft                         |
| ----------------------------- | -------------------- | ----------------------------------------------- | --------------------------------- |
| `cw server` (MCP Server 启动) | `mcp_server_startup` | `create_mcp_server()` 之后、`server.run()` 之前 | 同步失败不阻断启动，输出到 stderr |
| `cw refresh --all` (CLI 刷新) | `cli_refresh_all`    | `db.build_full_graph()` 之后                    | 同步失败不阻断 refresh            |

**设计要点**：
- **fail-soft 原则**：同步失败（标记区不存在、权限不足、DB 异常等）不阻断主流程，仅输出提示
- **stdio 协议安全**：MCP Server 启动时的同步摘要输出到 `stderr`，避免污染 stdio 协议输出
- **幂等性**：多次调用结果一致，`after_hash` 在内容未变时保持相同
- **日志追溯**：每次同步写入 `agent_rule_sync_log`，通过 `actor` 字段区分触发来源

## 自举闭环架构（Bootstrap Closure）

自举闭环（Bootstrap Closure）是 Call Warden 把"外部 Agent 真实文件改动"反向
同步回任务/变更/符号/审计事实层的闭环机制，让 Call Warden 自身也能作为"被观测
对象"接受完整性校验。

### 解决的问题

| 场景                                            | 没有 capture-diff 时                  | 有 capture-diff 后                                                     |
| ----------------------------------------------- | ------------------------------------- | ---------------------------------------------------------------------- |
| 外部 Agent（Claude Code/Codex）直接编辑磁盘文件 | 图谱与磁盘脱节，task 无法归因真实变更 | 自动捕获变更、归因到 task/step、生成 quality findings                  |
| 任务完成审查                                    | 只靠 Agent 自报 `task_report`，缺验证 | `task_capture_diff` 提供磁盘事实，与 Agent 声明交叉验证                |
| 跨会话审计                                      | 多个 Agent 改动难以追溯               | 每次 capture 写 `workspace_scan_runs` + `change_audit` + `audit_chain` |
| 规则注入空转                                    | active_rules 表为空，注入点返回空列表 | `rule_seed_bootstrap --apply` 写入 5 条核心规约，注入稳定              |

### 数据流

```
[work_next_job]                    [外部 Agent 编辑]
     │                                   │
     ▼                                   ▼
 task_next_step                     磁盘文件变更
     │                                   │
     │     ┌─────────────────────────────┘
     │     │
     │     ▼
     │  task_capture_diff(task_id, step_id, dry_run=False)
     │     │
     │     ├─► get_workspace_changes_since(scan_baseline)
     │     │       └─► 变更文件清单
     │     │
     │     ├─► workspace_scan_runs（status: running → completed）
     │     │       └─► 新基线 git_head / manifest_hash
     │     │
     │     ├─► change_audit（每文件一条，hash_before/after）
     │     │       └─► audit_chain（签名链：payload_hash + prev_sig + record_sig）
     │     │
     │     ├─► task_symbol_changes（best-effort 关联）
     │     │
     │     └─► run_task_completion_review
     │             └─► task_quality_findings（scope / call_chain / file_health / i18n）
     │
     ▼
 [quality_decision]                 [next_action]
   pass / warn / block               review / fix / noop / commit
     │
     ▼
 task_report_step（Agent 声明完成）→ task_apply → task_close
```

### 关键表与字段

- `workspace_scan_runs`（v25）：扫描基线记录，17 个字段
  - `purpose`：`bootstrap`（启动时基线）/ `task_capture`（task_capture_diff 触发）
  - `baseline_type`：`git`（默认）/ `manifest` / `mtime`
  - `git_head` / `git_merge_base` / `git_status_hash`：基线锚点
  - `changed_files_json`：本次扫描检测到的变更文件清单
  - `status`：`running → completed/failed`
  - 三个索引：`idx_workspace_scan_runs_workspace/task/git_head`

- `change_audit`：每文件一条变更记录
  - `hash_before` / `hash_after`：内容哈希前后对比
  - `author`：`capture-diff` 标识本条由 task_capture_diff 写入

- `audit_chain`：每条 change_audit 对应一条签名记录
  - `payload_hash`：当前记录内容的 SHA-256
  - `prev_signature`：上一条记录的 `record_signature`
  - `record_signature`：本条签名（SHA-256 链或 HMAC-SHA256）
  - `signing_key_id`：`local` / `hmac`
  - `security_level`：`hash_only` / `hmac`

### 闭环命令映射

| 阶段     | CLI                                     | MCP                                          | 说明                                                      |
| -------- | --------------------------------------- | -------------------------------------------- | --------------------------------------------------------- |
| 种子规则 | `cw rule seed-bootstrap --apply`        | `rule_seed_bootstrap(dry_run=False)`         | 写入 5 条 `AR-bootstrap-*`                                |
| 健康摘要 | `cw bootstrap status`                   | `bootstrap_status()`                         | 一行汇总 db_stale/规则/质量发现/审计链/扫描基线/任务/推荐 |
| 捕获改动 | `cw task capture-diff <T> --apply`      | `task_capture_diff(task_id, dry_run=False)`  | 写 scan_runs + change_audit + audit_chain + findings      |
| 审计验证 | `cw audit verify`                       | `audit_chain_verify(table_name, limit)`      | 验证签名链完整性与签名匹配                                |
| 任务报告 | `cw task report <T> <S> --result "..."` | `task_report_step(task_id, step_id, result)` | Agent 声明完成 step                                       |
| 任务应用 | `cw task apply <T> --reviewer <S>`      | `task_apply(task_id, reviewer)`              | review → applied                                          |
| 任务关闭 | `cw task close <T> --reviewer <S>`      | `task_close(task_id, reviewer)`              | applied → closed（带级联）                                |

### BootstrapMixin 职责

`BootstrapMixin`（第 31 个 Mixin，`db/db_bootstrap.py`）承载自举闭环的核心方法：
- `bootstrap_status()`：聚合 health 摘要（不写库）
- `task_capture_diff()`：捕获磁盘变更到任务上下文（写库）
- `get_workspace_changes_since()`：检测自基线以来的变更文件（只读）

`rule_seed_bootstrap()` 在 `AgentRulesMixin`（`db/db_agent_rules.py`）中实现，
通过固定 ID `AR-bootstrap-*` 实现幂等。

### 与其他闭环的关系

- **Agent Rule Memory 闭环**：自举闭环负责"种子化"和"注入稳定数据源"，
  Agent Rule Memory 闭环负责"自动沉淀"和"scope 匹配注入"。二者共同构成
  Call Warden 的行为约束系统。
- **任务状态机**：自举闭环的 `task_capture_diff` 在 `task_report_step`
  之前调用，提供磁盘事实；任务状态机的 `apply/close` 依赖 quality findings
  决策。
- **审计链**：自举闭环写入的 `change_audit` 与 `task_quality_findings`
  都会被 `sign_audit_record` 签名，纳入 `audit_chain`，统一由
  `audit_chain_verify` 验证。

## 安全机制

### 1. 原子写入（atomic_write_file）

所有文件写入走 `config.py:atomic_write_file()`：

1. 在同目录创建临时文件（保证同一文件系统）
2. 写入内容并 `flush` + `fsync` 确保落盘
3. `os.replace` 原子替换目标文件（Windows/Linux 均支持）
4. 失败时清理临时文件

避免半写入状态导致数据损坏（SEC-001 安全修复）。

### 2. 路径校验

所有涉及文件路径的操作（propose_edit、restore_comment 等）都进行：
- 路径规范化（`norm_path` 统一正斜杠）
- 工作区边界检查（防止越权访问）
- 绝对路径解析（消除 `..` 等相对路径歧义）

### 3. 编辑审计（propose_edit 流水线）

Agent 每次编辑文件都记录完整审计：

```
1. 计算编辑前文件 SHA-256 (file_hash_before)
2. 计算编辑后内容 SHA-256 (file_hash_after)
3. 生成 diff 摘要（新增/删除行数）
4. 写入 file_edit_audit 表 (status=pending)
5. dry_run=True → 返回预览
   dry_run=False → 原子写入文件
6. 更新 audit 记录 status=applied, applied_at=now
```

支持回滚（`revert_edit` 标记 status=reverted）和完整历史查询（`get_edit_history`）。

### 4. 护栏阻断（Before-Edit Contract）

任务驱动编排中，编辑类步骤在领取时（`task_next_step`）自动调用护栏检查：

- `decision=block`：步骤状态置为 `blocked`，Agent 必须先处理告警再调用 `task_resolve_block` 恢复
- `decision=warn`：步骤可执行，但返回 `guardrail_warning` 提醒
- `decision=pass`：正常执行

护栏规则分三类：
- `db_safety`：数据库安全（如禁止删除迁移文件）
- `api_compat`：API 兼容性
- `incident`：事故预防

### 5. 检查门禁（F6）

`task_report_step` 在步骤成功且有文件变更时自动触发检查门禁：
- 语法检查
- Semgrep 扫描

失败会自动在任务中插入 `fix_gate_failure` 步骤，Agent 必须修复后才能继续。

### 6. 内容 Hash 去重

所有内容（文件/符号）按 SHA-256 hash 去重存储：
- 防止重复存储相同内容
- 跨文件/跨仓库的相同函数自动关联
- 历史版本通过 hash 关联，不存储完整副本

### 7. 任务级联 close（T-1783309017863-a1b6）

任务状态机 `open → in_progress → review → applied → closed` 实现级联 close 机制：

### 任务生命周期与治理进度投影

`tasks.status` 是机器门禁用的生命周期字段，不能单独表达“当前由谁处理、Reviewer
是否已经作出结论、下一步该做什么”。因此对外状态分为两层：

- `lifecycle_status`：直接对应 `tasks.status`，只允许 daemon 的状态机改变，继续作为
  `apply`/`close` 的权限门禁。
- `workflow_status`：daemon 根据生命周期、active lease、有效 Verdict Ledger 和
  `task.next_action` 只读派生，供 CLI、MCP 和人阅读。客户端不得自行重算。

标准 `workflow_status`：

| workflow_status           | 含义                                                                         | 下一责任方                |
| ------------------------- | ---------------------------------------------------------------------------- | ------------------------- |
| `queued`                  | 已创建但尚未开始执行                                                         | Executor                  |
| `execution_in_progress`   | Executor 正在执行或持有 active lease                                         | Executor                  |
| `remediation_in_progress` | 正在处理 Reviewer/Adjudicator 退回的缺陷                                     | Executor                  |
| `review_pending`          | 已交付，等待 Reviewer                                                        | Reviewer                  |
| `adjudication_pending`    | Reviewer 已 PASS，等待 Adjudicator                                           | Adjudicator               |
| `remediation_pending`     | Reviewer 已 BLOCKED，等待 Executor 修复                                      | Executor                  |
| `applied_pending_close`   | Adjudicator 已 apply，等待最终 close                                         | Adjudicator               |
| `completed`               | 已 closed                                                                    | —                         |
| `reverted`                | 已回退                                                                       | —                         |
| `governance_blocked`      | 缺少可验证的 workspace binding、Task Contract 或其他治理事实；不伪造历史状态 | Executor/用户补齐治理事实 |

统一投影至少包含 `task_id`、`lifecycle_status`、`workflow_status`、`current_role`、
`next_role`、`next_action`、`review.state`、可用时的 `review.verdict_id` /
`review.findings_count`，以及 `blocking_reasons`。旧的 `blocking_conditions` 保留
作为兼容字段。Reviewer 的 PASS/BLOCKED 是 Verdict Ledger 事件，不应被错误理解为
raw `tasks.status` 已经自动变成 `applied`；只有 Adjudicator 的受保护 apply 才推进
生命周期。Reviewer BLOCKED 会进入 `remediation_pending`，领取修复后进入
`remediation_in_progress`，历史 verdict 保持不可变。

`task.next_action` 是该投影的最小实时入口；`task.status`、`task.status_tree` 和
`task.governance_projection.get` 应复用同一 daemon 派生模型，CLI/MCP 只负责展示。

`task.status_tree` 的 `status` 保留为兼容的 raw lifecycle 状态，并同时返回
`lifecycle_status`、`workflow_status` 和 `governance` 投影。历史任务如果缺少不可变
binding/capture 或合同，返回 `workflow_status=governance_blocked` 及
`blocking_reasons`，只读查询不得静默回填、伪造或批量修改历史记录。

任务进度对象中的 `progress` 是历史兼容字段，语义为 0..1 ratio；新客户端应使用
明确带单位的 `ratio` 与 `percent`，其中 `percent` 为 0..100 且四舍五入到两位。

**父任务状态自动推进**：
- `open → in_progress`：第一个子任务被 `task_next_step` 领取时，遍历父任务链推进
- `in_progress → review`：所有子任务都是 review/applied/closed 时，由 `_update_parent_status` 递归推进
- `review → applied → closed`：最后一个子任务 apply 时由 `_cascade_close_if_ready` 原子推进

**级联 close 触发**：最后一个子任务被 `task_apply` 时
1. 子任务自己 review → applied
2. 查询所有兄弟子任务状态
3. 全部 applied/closed → 原子级联 close：
   - close 所有 applied 兄弟任务
   - 父任务 review → applied → closed 一次性推进
   - 递归向上检查祖父层级联

**状态约束**：
- 叶子任务（无子任务）：可手动 apply + close
- 父任务（有子任务）：禁止手动 apply/close，由系统自动级联触发

设计原则：写代码的 Agent 不能自己 apply/close，必须由其他会话的 LLM 审核执行。
详细设计见 [docs/design/task-state-machine.md](design/task-state-machine.md)。

### 7.1 父任务自身步骤完成后自动级联 close（T-1783428495806-71f6）

**问题背景**：当父任务既有自身步骤（如 `verify`/`build`）又有子任务时，存在一个
边缘场景导致父任务卡在 `review` 状态无法 `closed`：

1. 子任务先被 `task_apply` 推到 `applied`
2. `_update_parent_status` 检查时把父任务推到 `review`（所有子任务视为完成）
3. 之后父任务自身步骤完成，`task_report_step` 进入 review 分支
4. 但父任务状态已经是 `review`（不是 `open`/`in_progress`），原 `if` 分支被跳过
5. 级联 close 调用不会触发，父任务永远卡在 `review`

**修复方案**：在 `task_report_step` 中，父任务自身步骤全部完成后，**无论**
`t_status` 是刚推到 `review` 还是已经是 `review`，都重新查询当前状态并检查：

```python
if pending_count == 0:
    if t_status in (OPEN, IN_PROGRESS):
        UPDATE tasks SET status = REVIEW WHERE id = ?
    # 关键：重新查询当前状态（可能已被 _update_parent_status 提前推到 REVIEW）
    current_status = SELECT status FROM tasks WHERE id = ?
    if current_status == REVIEW:
        has_subtasks = SELECT COUNT(*) FROM tasks WHERE parent_id = ?
        if has_subtasks:
            cascaded = _cascade_close_if_ready(task_id, "system", now)
```

**触发条件**（全部满足才级联）：
- 任务自身所有步骤完成（`pending_count == 0`）
- 任务当前状态为 `review`（无论是刚推入还是已被提前推入）
- 任务有子任务（`has_subtasks == True`）
- 所有子任务都是 `applied`/`closed`（由 `_cascade_close_if_ready` 内部检查）

**不影响叶子任务**：叶子任务（无子任务）保持人工 apply/close 流程，不会自动级联。
**不影响失败步骤**：步骤失败（`success=False`）时不进入此分支。

**测试覆盖**：`tests/test_task_parent_cascade_fix.py`（10 个测试）
- 父任务有 verify 步骤 + 单子任务 → 自动 close
- 父任务有多个步骤 + 多个子任务 → 自动 close
- 多层任务树（祖父-父-子）递归级联
- 步骤失败时不会自动 close
- 部分子任务未完成时不会自动 close
- 叶子任务不受影响

<a id="task-reopen-paths"></a>
### 8. 任务 reopen 机制（T-1783413215675-3aae）

| 入口 | 核对范围 |
|---|---|
| `cw task reopen <task_id>` / daemon `task.reopen` | [RPC handler](../rust_ext/src/daemon/task_collab_lifecycle_ops.rs)读取指定任务旧状态，更新该卡为 `in_progress` 并追加 reopen 事件。此 handler 不沿祖先链更新，也不清除该卡的 apply/close 时间戳。 |
| `cw task create --parent-id` / daemon `task.create`，以及 `task.split` / `task.create_subtask` | [建单](../rust_ext/src/daemon/task_collab.rs)和[计划入口](../rust_ext/src/daemon/task_collab_planning.rs)各自核对绑定及执行其事务。挂载成功只证明子任务创建成功，按父任务及每个相关祖先的精确 ID 回读实际状态和事件。 |
| Rust task service | [服务实现](../rust_ext/src/daemon/services/task.rs)维护另一条 reopen 路径。创建子项时首先检查兄弟任务状态；显式 service reopen 要求指定卡处于 `review`、`applied` 或 `closed`，祖先检查不受兄弟状态限制。仅沿处于 `review`、`applied` 或 `closed` 的父链续开，遇到首个不匹配的父任务即停止，并清除该路径上被 reopen 任务的 apply/close 时间戳。 |

旧历史设计中的级联 reopen 只在对应服务路径核验。受保护复开、退回和原任务的 `fix_defect` 各有其授权与事件，参见[计划和整改协议](../.agents/skills/cw-task-loop/references/role-protocol.md#3-计划重规划与双轨整改状态机)。

## 性能优化

### 1. PyO3 加速（rust_ext/）

可选的 Rust 扩展模块，通过 PyO3 暴露给 Python：
- 高频路径（如 hash 计算、路径规范化）用 Rust 实现
- release 构建零开销
- 未编译时自动回退到 Python 实现

构建：`cd rust_ext && maturin develop --release`

### 2. 向量索引（BLOB + Rust/numpy 余弦相似度，sqlite-vec 待落地）

> D1 文档声明修正（评审报告 2026-07-20）：实际实现是 BLOB 存储 + Rust 批量余弦相似度（`callwarden_core.batch_cosine_similarity`），回退到 numpy 矩阵运算。`pyproject.toml` 仍声明 `sqlite-vec>=0.1` 依赖，但 `vec0` 虚拟表尚未在 schema 中落地。

语义搜索使用 BLOB 存储 + Rust/numpy 余弦相似度：
- 768 维向量（jina-v2-base-code 模型）
- `_load_all_embeddings()` 读取全部 embedding 到内存，`_batch_cosine()` 批量计算余弦相似度
- 嵌入结果缓存在 `symbol_embeddings` 表（BLOB 列）
- 向量服务不可用时自动回退到关键词匹配
- 适合中小规模代码库（< 100k 符号）；大规模场景待落地 sqlite-vec vec0 虚拟表 + KNN 查询

### 3. SQLite WAL 模式

- 多读者并发，单写者排队
- 读写不互相阻塞
- 适合 MCP Server 长连接场景

### 4. 索引优化

Schema 中为所有高频查询字段创建索引：
- `idx_symbols_name` / `idx_symbols_qualified` / `idx_symbols_module`
- `idx_calls_caller` / `idx_calls_callee`
- `idx_file_versions_hash` / `idx_file_versions_current`
- 30+ 索引覆盖所有查询路径

### 5. 内容寻址去重

相同内容只存一次（file_contents / symbol_contents），大幅减少存储体积和重复解析。

### 6. 查询路径设计决策（GraphStore vs SQL 路由）

> 对应 [_feature_matrix.md F20](design/_feature_matrix.md) 设计决策项。

Call Warden 同时维护两套查询路径：**Rust GraphStore（CSR 内存索引）** 和 **SQLite SQL**。`DaemonClient` 按查询类型选择最优路径（详见 [server/daemon_client.py](../server/daemon_client.py) `_remote_query` / `_sql_fallback_*`）。

**路由策略**（基于 BR3 实测，1M 符号）：

| 查询                 | GraphStore             | SQL                     | 选用                         | 原因                                                        |
| -------------------- | ---------------------- | ----------------------- | ---------------------------- | ----------------------------------------------------------- |
| `get_callers`        | 0.003ms                | 0.165ms                 | **GraphStore**（54x 加速）   | CSR backward 遍历 + `by_callee_name` 哈希索引，完全跳过 SQL |
| `get_callees`        | 0.000ms                | 0.146ms                 | **GraphStore**（330x 加速）  | CSR forward 遍历，零 SQL                                    |
| `get_symbol`         | 0.008ms                | 0.013ms                 | **GraphStore**（1.66x 加速） | `by_qualified_name` HashMap O(1)                            |
| `call_chain BFS d=5` | 24.4ms                 | 96.4ms                  | **GraphStore**（3.95x 加速） | CSR 内存遍历 vs SQL CTE 递归                                |
| `batch_callers(100)` | 0.29ms                 | 2.45ms                  | **GraphStore**（8.56x 加速） | 单次 CSR 遍历多次查询                                       |
| `search_symbols`     | 3.132ms（memchr 子串） | 2.354ms（FTS5 trigram） | **FTS5**（**1.33x 加速**）   | 见下方根因                                                  |

**F20 设计决策根因**：`search_symbols` 走 SQL 是有意的，不是遗漏：

1. **GraphStore 实现路径**（[rust_ext/src/graph.rs:756 `search_symbols`](../rust_ext/src/graph.rs) + [rust_ext/src/graph.rs:2066 `search_symbols_rust`](../rust_ext/src/graph.rs)）：把所有符号名拼接成 `search_pool_lower`，用 `memchr::memmem::find` SIMD 一次扫描整个池查找 query 子串。复杂度 O(N×L)（N=符号数，L=query 长度），即使有 SIMD 加速，符号表 1M 时仍需扫 1M 次。

2. **SQL 实现路径**（`_sql_fallback_search_symbols` → `db_query.search_symbols`）：实际有三层 fallback：
   - **FTS5 trigram 倒排索引**（主路径，v31 schema 引入）：`symbols_fts MATCH ?`，trigram tokenizer 把 name/qname 切成 3-gram 倒排索引，查询时把 query 切 3-gram 取交集。复杂度 O(log N + M)（M=匹配数），是真正的倒排索引路径
   - **Rust GraphStore memchr 子串扫描**（fallback 1）：FTS5 不可用或 query < 3 字符时启用
   - **LIKE `%query%` 全表扫描**（fallback 2）：FTS5 + Rust 都不可用时启用，O(N) 全表扫描

3. **设计选型依据**：
   - `search_symbols` 是**子串匹配**场景（`LIKE '%query%'`），不是前缀匹配（`LIKE 'query%'`）
   - 子串匹配不能走 B-tree 索引范围扫描（只有前缀匹配可以），必须用倒排索引
   - FTS5 trigram 是真正的倒排索引（3-gram → rowid 列表），Rust memchr 是线性 SIMD 扫描
   - GraphStore 的内存索引结构（CSR + HashMap）适合**精确查找**（`get_callers` 按 callee_name / `get_symbol` 按 qname），不适合范围扫描
   - 强行用 memchr 全扫描做子串搜索，比 FTS5 trigram 倒排索引慢 25%

4. **路由反转决策**（2026-07-19 修正）：
   - **原路由**（2026-07）：Rust memchr 优先 → FTS5 fallback → LIKE fallback
   - **新路由**：FTS5 trigram 优先 → Rust memchr fallback → LIKE fallback
   - **修正原因**：实测 FTS5 trigram 比 Rust memchr 快 25%（1M 符号 2.354ms vs 3.132ms），原路由把更慢的 Rust 放在前面是 B-P7b Rust 短路原则的误用
   - **保留 Rust 作为 fallback**：FTS5 不可用（schema < v31）或 query < 3 字符（trigram 不支持）时启用，Rust memchr 仍比 LIKE 全表快

5. **未来优化方向**（不在当前路线图）：
   - 若追求 daemon 路径一致性，可在 Rust 端构建 trigram 倒排索引（3-gram → symbol_ids HashMap），与 FTS5 等效但跳过 SQL 调用
   - 或保留 FTS5 路径作为永久选择（当前决策），承认 GraphStore 不是银弹

**结论**：`search_symbols` 走 FTS5 trigram 是经过实测验证的设计决策，不是技术债。`DaemonClient.search_symbols` 仍尝试 `_remote_query("query.search")`（如果 daemon 已发布 snapshot 且远端实现了 SQL 路径），fallback 到本地 FTS5/Rust/LIKE。

## 扩展指南

从现有 daemon handler 或语言配置核对接口、错误和验收边界。Python 包最低版本以 [pyproject.toml](../pyproject.toml) 的 `requires-python` 为准，Windows 项目命令环境见 [§6.3](agent-lessons.md#63-windows--wsl--powershell-命令行约定)。

### 添加新 MCP 工具

在拥有该领域的 [daemon handler 与 RPC dispatch](../rust_ext/src/daemon/dispatch.rs) 实现或复用业务方法。在 [server/tools](../server/tools) 对应模块注册 FastMCP adapter，保持参数校验、daemon 路由、guard 与输出形状。[server/tools/__init__.py](../server/tools/__init__.py) 负责聚合，[server/mcp_server.py](../server/mcp_server.py) 负责装配。按 [MCP 参考](mcp_tools.md)及现有测试验证路由、结果和错误。

### 添加新 CLI 命令

在 [CLI parser/dispatch](../cli/main.py) 沿已有命令拓展参数、分发和稳定输出，复用领域 adapter 的 daemon 接口与权限边界。更新 [CLI 参考](cli_reference.md)并覆盖现有入口和新参数的正负行为。

### 添加新语言解析器

将生产 grammar 接入 [Rust 依赖](../rust_ext/Cargo.toml)及[语言注册表](../rust_ext/src/languages/mod.rs)，按 [LangConfig 及通用解析](../rust_ext/src/multi_lang.rs) 配置符号、调用和引用提取。按 [daemon 文件语言识别](../rust_ext/src/daemon/replicator.rs)核对扩展名，验证分析结果及解析错误。Python parser 与 `db/` 的 Mixin 记载可供历史兼容和测试追溯，生产扩展走 Rust 路径。

## 命令风格统一规范（C8）

Call Warden 在 C8 系列改造中确立了 **"subcommand 为主，--flag deprecated 为辅"** 的长期命令风格方向。本节说明总体方向、21 主分类设计、迁移时间线与设计决策。

> 分类真相源：CLI 侧 `cli/categories.py`（21 分类）、MCP 侧 `server/tools/_categories.py`（17 分类）。
> 相关用户文档：[CLI 命令参考 - 命令概览（按 21 大功能分类）](cli_reference.md#命令概览按-21-大功能分类)、[MCP 工具参考 - 按 17 大功能分类](mcp_tools.md#按-17-大功能分类)。

### 总体方向

| 命令风格                                      | 状态     | 长期定位                                                        |
| --------------------------------------------- | -------- | --------------------------------------------------------------- |
| **subcommand**（`cw <subcommand> [options]`） | ✅ 唯一   | 全部命令统一为 subcommand 风格，所有功能以 subcommand 形式提供  |
| **--flag**（`cw --flag [options]`）           | ❌ 已移除 | T10 阶段3 已删除全部 60 个 deprecated 顶层 `--flag`，无兼容入口 |

**原则**：
1. 所有 CLI 命令统一使用 subcommand 风格；顶层仅保留全局 flag（`--lang`/`--workspace`/`--root`/`--force`/`--no-auto-setup`）
2. 旧 `--flag` 风格已在未上线阶段整体移除，不保留同义词，确保分类清晰、零二义性
3. MCP 工具命名不重命名，仅审计与归档

### 21 主分类设计

Call Warden 把 87 个顶层 CLI 命令和 258 个 MCP 工具按功能聚合为 21 个主分类，CLI 与 MCP 共用同一套分类体系（[1]-[17] 同构对齐，[18]-[21] 为 CLI 独有运维面）。

| #   | 主分类                       | CLI 命令数 | MCP 工具数 |
| --- | ---------------------------- | ---------- | ---------- |
| 1   | **Workspace & Database**     | 7          | 26         |
| 2   | **Query & Search**           | 13         | 24         |
| 3   | **Call Chain Analysis**      | 13         | 14         |
| 4   | **Code Health & Metrics**    | 11         | 12         |
| 5   | **Task Orchestration**       | 1          | 40         |
| 6   | **Agent Rule Memory**        | 1          | 11         |
| 7   | **Audit & Bootstrap**        | 4          | 11         |
| 8   | **Git Integration**          | 2          | 6          |
| 9   | **Semgrep & Defects**        | 6          | 18         |
| 10  | **Coverage & Ownership**     | 9          | 19         |
| 11  | **GC**                       | 1          | 11         |
| 12  | **Diagnostics**              | 2          | 27         |
| 13  | **构建上下文感知**           | 2          | 8          |
| 14  | **只读协同查询**             | 1          | 6          |
| 15  | **依赖图与环检测**           | 1          | 10         |
| 16  | **Assignment 与 Lease**      | 2          | 8          |
| 17  | **Identity 与 Attestation**  | 2          | 7          |
| 18  | **Migration Rollback**（CLI 独有） | 1    | —          |
| 19  | **Daemon 运维**（CLI 独有）  | 1          | —          |
| 20  | **安装与初始化**（CLI 独有） | 6          | —          |
| 21  | **盲评实验**（CLI 独有）     | 1          | —          |

> 详细子分类设计见 `cli/categories.py`（`COMMAND_CATEGORIES`）；MCP 工具分组明细见 `server/tools/_categories.py`（`TOOL_CATEGORIES`）。

> 观察项（2026-12-25 实测对齐，OBS003-F1；2026-12-26 A6 CLI 漂移收口）：MCP 工具数已与 `server/tools/_categories.py`（`TOOL_CATEGORIES` 逐分类实测）及 `server/tools/*.py` 的 AST `@mcp.tool()` 实测数三方对齐（声明 = 分类表合计 = 代码实测 = 258）；CLI 侧上表 CLI 列已逐行按 `cli/categories.py`（`COMMAND_CATEGORIES` 逐分类实测）对齐，逐行求和 87 与本段声明的 87 个顶层命令一致（历史漂移：workspace_database 曾记 6、identity 曾记 1，合计少 2，2026-12-25 OBS003-F1 按观察项如实登记，本卡逐行收口；MCP 列与历史记录未改动）。计数门禁见 `tests/test_architecture_doc.py`。

### 迁移时间线（三阶段）

#### 阶段 1：CLI subcommand 改造（✅ 已完成）

| 工作项                         | 状态 | 说明                                                                                           |
| ------------------------------ | ---- | ---------------------------------------------------------------------------------------------- |
| 新增 27 个 subcommand handler  | ✅    | 覆盖 8 个主分类（workspace/db/query/call-chain/metrics/git/semgrep/coverage/diagnostics 部分） |
| 60 个 `--flag` deprecated 警告 | ✅    | 通过 `_DEPRECATED_FLAG_MAPPING` 字典实现，使用 `--flag` 时打印推荐 subcommand                  |
| `cw --help` 21 组分组          | ✅    | main help 按 21 主分类组织 subcommand 列表                                                     |
| 子命令 `--help` 统一模板       | ✅    | 所有 subcommand 共享统一的 help 输出格式                                                       |
| `--refresh` 多 path 支持       | ✅    | `cw --refresh <path1> <path2> ...` 支持同时刷新多文件                                          |
| readonly 命令集合扩展          | ✅    | `_READONLY_*_ACTIONS` 集合覆盖 workspace/git/semgrep/coverage 查询类                           |

> **T10 终态（2026-10）**：上表为 C8 阶段的 subcommand/flag 并存历史。T10 阶段3 已删除全部 60 个 deprecated `--flag`（含 `_DEPRECATED_FLAG_MAPPING`、`deprecated_flag_mapping.json` 与 main help deprecated 清单），阶段2.5 把 14 个原 flag 独立分析能力提升为独立 subcommand。当前 CLI 为纯 subcommand 设计，命令清单见 [CLI 命令参考](cli_reference.md)。

#### 阶段 2：MCP 工具审计与文档（🔄 进行中）

| 工作项                   | 状态 | 说明                                                                         |
| ------------------------ | ---- | ---------------------------------------------------------------------------- |
| MCP 工具命名审计         | ✅    | 258 个 `@mcp.tool()` 全量审计，结论：无严重不一致                              |
| 功能分类分组注释         | ✅    | `server/mcp_server.py` 中用统一注释格式标注每个分类起点                      |
| CLI↔MCP 映射对照表       | ✅    | `docs/mcp_tools.md` 末尾添加 164 条有 CLI 入口的 CLI↔MCP 命名映射（另 94 条 MCP 专属） |
| CLI 命令参考分类重构     | ✅    | `docs/cli_reference.md` 开头概览表替换为功能分类                             |
| MCP 工具参考分类重组     | ✅    | `docs/mcp_tools.md` 开头概览表替换为功能分类                                 |
| 架构规范文档化           | ✅    | 本节（architecture.md 命令风格统一规范）                                     |

#### 阶段 3：深度完善（📋 计划中）

| 工作项                 | 状态 | 说明                                                |
| ---------------------- | ---- | --------------------------------------------------- |
| MCP 工具内部 i18n 改造 | ✅    | MCP 工具的错误消息/提示走 i18n.t()，与 CLI 输出一致（18 条运行时消息收敛到 `mcp.messages.*`，见 backlog §20） |
| 文档深度完善           | ✅    | 三批全收口：首批 8 前缀 44 命令（task / build-context / workspace / query / search / file / status / stats）+ 第二批 6 前缀 24 命令（gc / coverage / defect / semgrep / guardrail / vuln-blast）+ 第三批 62 前缀 86 命令（生命周期 / 图谱查询 / 度量 / 审计与克隆治理 / rule / rollback / git / 语义检索），共 154 命令 155 章节全部补齐四段式（用法 / 参数表 / 退出码 / 示例），门禁 `tests/test_cli_reference_sections.py`；漂移与 rc 残差台账见 backlog §40/§41 |
| 测试覆盖加强           | ✅    | 27 个新增 subcommand handler 端到端测试落地（真实子进程 + 隔离 daemon），门禁 `tests/test_cli_subcommand_e2e.py`（见 backlog §22） |
| `--flag` 移除评估      | 📋    | 评估 deprecated `--flag` 的使用率，制定移除时间表   |

### 设计决策

#### 1. 不修改现有 `--flag` 执行逻辑

**决策**：所有 `--flag` 命令保持原有执行逻辑，仅在入口处添加 `deprecated` 警告。

**理由**：
- 避免破坏向后兼容（已有脚本、CI 配置依赖 `--flag`）
- 降低迁移风险（用户可渐进切换到 subcommand）
- 减少回归测试范围（不触碰已有 `_handle_*` 函数）

**实现**：`cli/main.py` 中的 `_DEPRECATED_FLAG_MAPPING` 字典维护 flag → subcommand 映射，`--flag` 被触发时先打印 `[deprecated] --flag is deprecated, use 'cw <subcommand>' instead`，然后正常执行原逻辑。

#### 2. 不重命名 MCP 工具

**决策**：258 个 MCP 工具的命名保持不变，仅审计和归档。

**理由**：
- MCP 工具名是 Agent 集成的稳定接口，重命名会破坏已部署的 Agent workflow
- 现有命名前缀（`get_` / `list_` / `find_` / `task_` / `gc_` / `rule_` 等）基本符合约定
- 部分工具名（如 `blast_radius` / `who_to_ask` / `bootstrap_status`）使用业务领域术语而非动词前缀，但已成为稳定接口

**实现**：在 `server/mcp_server.py` 中添加 17 分类分组注释（`# === [N] <Category> ===`），不修改任何 `@mcp.tool()` 注册。当前分组真相源为 `server/tools/_categories.py`（17 分类，258 工具）。

#### 3. subcommand 与 `--flag` 并存

**决策**：在兼容期内，subcommand 与 `--flag` 并存，`--flag` 将在未来版本移除。

**理由**：
- 给用户充分的迁移时间
- `--flag` 的 deprecated 警告会引导用户迁移
- 移除时间表将根据使用率数据制定（阶段 3 评估）

**兼容矩阵**：

| 命令类型               | MCP 未激活                   | MCP 激活                                  |
| ---------------------- | ---------------------------- | ----------------------------------------- |
| subcommand（推荐）     | ✅ CLI 执行                   | ✅ CLI 执行（写操作统一走 CLI）            |
| `--flag`（deprecated） | ✅ CLI 执行 + deprecated 警告 | ✅ CLI 执行 + deprecated 警告              |
| MCP 工具（只读）       | ❌ 不可用                     | ✅ MCP 执行（只读，与 CLI 写并发安全）     |
| MCP 工具（写操作）     | ❌ 不可用                     | ⚠️ 写操作走 CLI；客户端经 daemon 访问生产数据，并发风险仍在，不宣称零锁冲突 |

> 数据库锁与只读/写入纪律详见 [AGENTS.md - 代码读取工具按场景分工](../AGENTS.md#默认工作规则强制遵守)。

## Daemon 架构（D0 跨平台 daemon 化）

> **阶段状态**：D0 已交付跨平台传输、Peer_Credential、串行化点、Authoritative_Clock、
> Attestation、Stage_Toggle、稳定错误码、自动唤起与互斥、Degraded_Mode 分流。
> P1–P4 仍标记 **planned/unavailable**（Requirement 13.1），不得声明 P1 门禁可用。
> 本节描述的是 D0 已交付的 daemon 能力，P1 产品化后的契约驱动协作能力以
> `docs/design/multi-llm-contract-driven-collaboration-design.md` 为准。

### 设计目标

D0 daemon 化是 P1 契约驱动协作的前置阶段，与 P0 盲评对照实验相互独立（Requirement 13.17）。
daemon 提供四个不可替代的能力，这些能力是 P1 Protected_Mutation 串行化与 Evidence_Freshness
判定的前提：

1. **唯一串行化点**（Requirement 14.6）：daemon 进程内单一请求队列，保证 Protected_Mutation
   全局串行，避免多客户端并发写引发的状态紊乱。
2. **Peer_Credential → Peer_Identity 派生**（Requirements 14.4–14.5）：内核保证的对端凭据
   （Linux `SO_PEERCRED` / Windows 命名管道 SID）不可伪造，
   是 Identity 校验与授权决策的可信输入。（macOS `LOCAL_PEERCRED` 源码保留，
   平台已于 2026-10-23 收口。）
3. **Authoritative_Clock**（Requirement 14.11）：daemon 单调时钟为 Lease、gate decision、
   Evidence 时间戳提供统一时序基准，客户端时钟不可信。
4. **Attestation 签发**（Requirement 14.13）：daemon 对 verdict/Evidence 签发 Attestation，
   降级路径产物因缺有效 Attestation 判 `invalid`（Requirement 14.31），因此系统**不设物理写屏障**。

### 跨平台端点设计

> **历史边界**：下表与「Windows 端点决策」是 D0 阶段的设计记录，仅作历史出处保留。
> ADR-002（2026-11-04 裁决，见 [design/mtls-remote-plane.md](design/mtls-remote-plane.md)）
> 已将传输收敛为单轨 HTTPS + mTLS：UDS / Windows 命名管道端点及其 `SO_PEERCRED` /
> `ImpersonateNamedPipeClient` 凭证路径已全部移除，不再是任何平台的可用端点。
> 现行有效限制：默认仅绑定 loopback，非 loopback 必须显式 `allow_remote`（否则
> fail-closed `E_HTTP_BIND_REMOTE_NOT_ALLOWED`）；对端身份只来自 mTLS 客户端证书。
> 现行端点、认证与启动路径以 `http_server.rs` 模块说明、本节末「实现」及该 ADR 为准。

| 平台    | 端点类型      | 传输协议                         | Peer_Credential 来源                     | 自动唤起方式         |
| ------- | ------------- | -------------------------------- | ---------------------------------------- | -------------------- |
| Linux   | Unix 域套接字 | UDS (`SO_PEERCRED`)              | UID + GID + PID                          | systemd user service |
| macOS（已收口） | Unix 域套接字 | UDS (`LOCAL_PEERCRED`)           | UID + GID（无 PID）                      | launchd user agent   |
| Windows | 命名管道      | `\\.\pipe\callwarden-<user-sid>` | 对端 SID (`GetNamedPipeClientProcessId`) | detached process     |

> macOS 行描述源码保留能力；平台已于 2026-10-23 收口（bundled SQLite 双实例
> malformed 撕裂面，无修法）。证据：docs/testing/ci_malformed_bisect_evidence.md
> 十三/十四节。

**Windows 端点决策（D0 历史记录，已被 ADR-002 取代）**（Requirements 14.2, 14.18–14.21）：

- 当时选用命名管道，排除 AF_UNIX / 监听 TCP / 本机 HTTPS —— 后三者 OS 不提供
  Peer_Credential，无法满足 Requirement 14.5 的对端身份派生（该约束随后由 ADR-002
  以证书 SAN `principal_id` 方案解决，「排除本机 HTTPS」的决策一并被取代）
- 管道名按 owner SID 派生，每用户独立端点
- SDDL 仅授权 owner SID，等强度于 Unix socket owner + mode 0660（Requirement 14.3）
- 预创建 spare pipe instance 消除 accept 竞态（Requirement 14.19）
- 多实例保活：daemon 退出时由 watcher 重启，单实例互斥防止重复启动

**HTTP MVP Transport Profile v1（历史冻结语义，安全面已被 ADR-002 取代）**：该 profile 曾规定
默认/发布/企业端点继续遵守上表，并允许显式选择 `dev_loopback_unauthenticated` 时由 Rust
daemon 增加动态 IP loopback 明文 HTTP/1.1 JSON-RPC listener。该 listener 不产生 OS
Peer_Credential，因而不提供跨用户 ACL、Attestation issuer、Independent Reviewer 身份证明
或远程安全；曾要求拒绝 wildcard、LAN、remote、proxy/container publish。ADR-002 裁决后，
明文 listener 与 `dev_loopback_unauthenticated` profile 均已不存在（后者视为非法配置，
启动即 fail-closed），现行安全面为单轨 HTTPS + mTLS（`security_profile = https_mtls_v1`）。
manifest、protocol、worker IPC 和 capability registry 的冻结合同见
[HTTP Daemon MVP Compatibility Contract](design/http-daemon-mvp-compatibility-contract.md)，
其安全面以 [design/mtls-remote-plane.md](design/mtls-remote-plane.md)（ADR-002）为现行单源。

```text
MCP / CLI / Agent
        |
        | HTTPS + mTLS（HTTP/1.1 JSON-RPC v1，ADR-002 单轨，默认 loopback）
        v
Rust cw-daemon: TLS listener -> existing dispatch / job registry
        |                              |
        | rust_native                  +-> daemon serialization point
        v
daemon-owned Python child (private length-prefixed stdin/stdout)
        |
        +-- read_only
        +-- index_write (daemon serialized)
        +-- governance_write (forbidden)
```

HTTP manifest 使用 authority-scoped、owner-only 文件，先 canonical SHA-256 校验，再核对
PID/process start、binary hash、Git、schema、profile、protocol 与 `/health`；任何 stale 或
authority mismatch 都 fail closed。compatibility worker frame 不含 DB path，由 daemon 注入并
验证 workspace context，worker 不得自行选择 active workspace。

**实现**：当前唯一传输实现是单轨 HTTPS + mTLS（ADR-002，security profile `https_mtls_v1`）：
[rust_ext/src/daemon/http_server.rs](../rust_ext/src/daemon/http_server.rs) 的 `run_http_transport`
在独立线程 + tokio runtime 中驱动 `serve`，对端身份由 mTLS 客户端证书解析；启动器见
[rust_ext/src/daemon/server.rs](../rust_ext/src/daemon/server.rs) 的 `spawn_http_transport` 与
`spawn_http_transport_prebound`（后者接管 `bind_http` 预绑定 listener）。UDS / Windows 命名管道
已不再是主通路，模块说明见 `server.rs` 顶部。

### 串行化点与请求队列

daemon 进程内维护单一请求队列（FIFO），所有 Protected_Mutation 操作在此排队执行：
- 请求超时由 `request_timeout` 配置项控制，超时返回 `E_DAEMON_REQUEST_TIMEOUT`
- 串行化点仅覆盖 Protected_Mutation（Requirements 14.6, 14.30）；Read_Only 查询与
  Index_Write 可并发执行，不进入串行队列
- 混合类操作（`Mixed_Class_Operation`，Requirement 14.34）按组成部分分级：
  Index_Write 部分直连执行，Governance_Write 部分 fail closed（Requirements 14.35–14.39）

**已知混合类操作**：`task_report_step` 同时刷新文件状态（Index_Write）与运行 Completion_Gate
（Governance_Write），daemon 不可用时 Index_Write 部分执行、Governance_Write 部分被拒，
任务与步骤状态保持请求前状态并返回标识已执行与被拒组成部分的 Structured_Reason（Requirement 14.36）。

### Authoritative_Clock 与 Attestation

**Authoritative_Clock**（Requirement 14.11）：daemon 启动时建立单调时钟基准，所有 Lease、
gate decision、Evidence 时间戳、Stage_Toggle 变更、Independence_Policy 变更均以此时钟为准。
客户端时钟仅用于本地显示，不参与授权决策。

**Attestation 签发**（Requirement 14.13）：daemon 对每条 verdict/Evidence 签发 Attestation，
绑定 Peer_Identity + Authoritative_Clock 时间戳 + payload hash。Attestation 校验规则见
Requirements 10.8–10.9：

- 自签、issuer 不符、绑定或签名失败、越出有效窗口 → 判 `invalid`
- issuer/签名密钥撤销：按 Revocation_Mode 派生（Requirements 10.10–10.18），不逐条写失效事件

**降级产物判 invalid**（Requirement 14.31）：daemon 不可用时直连 SQLite 写入的记录无有效
Attestation，按 Requirements 10.8、10.9、14.13 的校验规则判 `invalid`，因此系统**不设物理写屏障**。
Degraded_Mode 标记（Requirement 14.33）使 daemon 路径与降级路径产物可区分，便于审计。

### Stage_Toggle 存储

Stage_Toggle（Requirements 13.11, 13.18–13.21）控制 P0–P4 阶段启用状态，优先级
`task > workspace > global`，全局默认关闭：

- **daemon 可用时**：Stage_Toggle 存储在 daemon 拥有的配置存储中，变更记录发起者 Peer_Identity
  与 Authoritative_Clock 时间（Requirement 13.11）
- **daemon 不可用时（D0 交付前的 P0 独占期）**：P0 Stage_Toggle 由 Experiment_Batch_Config
  承载，不触发 schema 变更（Requirements 13.18, 12.1）
- **迁移保值**：daemon 配置存储确立后，迁移必须保留既有取值而非重置为默认关闭（Requirement 13.19）
- **P0 与 P1–P4 隔离**：两种存储下的 P0 解析都不读取 P1–P4 开关（Requirement 13.21），
  与 P0 独立于 P1–P4 的原则（Requirement 13.17）一致

**实现**：Stage_Toggle 存储与解析位于 [rust_ext/src/daemon/stage_toggle.rs](../rust_ext/src/daemon/stage_toggle.rs)。

### Independence_Policy 存储

Independence_Policy（Requirements 5.12–5.17）与 Stage_Toggle 同源，存储在 daemon 拥有的配置存储中：

- 默认 `required`，非默认 `solo`；禁止由单次请求参数或客户端自报字段设置（Requirement 5.13）
- 变更记录发起者 Peer_Identity 与 Authoritative_Clock 时间，使开启豁免本身成为可审计动作
- `high_risk` profile 禁用 `solo`（Requirement 5.14）
- `solo` 不放宽任何其他门禁（Requirement 5.16），`solo` 期间产生的 gate decision 在政策改回
  `required` 后不可复用（Requirement 5.17）

### 自动唤起与 Degraded_Mode

**自动唤起**（Requirement 14.22）：客户端无法连接端点时，尝试启动 daemon，在有界等待窗口内
以指数退避重试。窗口默认 10 秒（客户端时钟测量），可通过配置调整。窗口内重试成功则在已建立的
连接上继续原请求。

**单实例互斥**（Requirement 14.23）：每用户端点仅允许一个 daemon 实例，通过跨进程互斥
（Windows named mutex / Linux file lock；macOS file lock 源码保留但平台已收口）保证。互斥确保 Requirement 14.6 的串行化点
唯一性。

**两平台唤起方式**（Requirements 14.24–14.26；macOS 已于 2026-10-23 收口，launchd 源码能力保留但不作为受支持路径）：

| 平台    | 唤起方式                                                    |
| ------- | ----------------------------------------------------------- |
| Linux   | systemd user service（`systemctl --user start callwarden`） |
| Windows | detached process（`Start-Process -WindowStyle Hidden`）     |

**Degraded_Mode 分流**（Requirements 14.27–14.30）：有界等待窗口耗尽后，按操作类型分级处理：

| 操作类型         | Degraded_Mode 行为                                                            | 理由                                          |
| ---------------- | ----------------------------------------------------------------------------- | --------------------------------------------- |
| Read_Only 查询   | 直连只读 SQLite 连接执行并返回结果（Requirement 14.28）                       | 只读不改变状态，安全降级                      |
| Index_Write      | 直连 SQLite 执行（Requirement 14.29）                                         | 派生事实不含授权语义，可从当前 workspace 重算 |
| Governance_Write | **fail closed**，返回 Structured_Reason + 可执行恢复指引（Requirement 14.30） | 授权/门禁决策必须经 daemon 串行化点           |

**Governance_Write 恢复指引**包含平台具体拉起命令（如 `systemctl --user start callwarden` /
`launchctl start <label>` / `Start-Process ...`），便于用户快速恢复 daemon。

**Degraded_Mode 标记审计**（Requirement 14.33）：降级路径产出的记录携带 Degraded_Mode 标记与
原因，daemon 路径与降级路径产物可区分，用于审计与合规分析。

### 稳定错误码与 Structured_Reason

所有失败路径返回 Structured_Reason（Requirement 1.12），包含：

- **稳定错误码**：如 `E_DAEMON_UNAVAILABLE`、`E_GOVERNANCE_WRITE_DEGRADED`、
  `E_DAEMON_REQUEST_TIMEOUT`、`E_COLLAB_QUERY_FAILED` 等，错误码不随文案变化而改变
- **i18n message key**：可在 `zh_CN` 与 `en_US` 两个 catalog 解析（[i18n/zh_CN.json](../i18n/zh_CN.json)、
  [i18n/en_US.json](../i18n/en_US.json)）
- **可执行恢复指引**：针对 Governance_Write fail closed 场景，返回平台具体拉起命令

错误码目录与双语 message key 见 [server/degraded_mode.py](../server/degraded_mode.py) 与
[rust_ext/src/daemon/error_codes.rs](../rust_ext/src/daemon/error_codes.rs)。

### P4 Lease 边界（正面陈述）

> 按 Requirements 14.32、11.13 正面陈述，禁止描述为"Lease 不可绕过"或"Lease 能防止离线改库"。

**Lease 的作用域**（Requirement 14.32）：Lease 是 daemon **在线期间**的并发正确性保证，
确保同一 task + role 的 Protected_Mutation 在串行化点内有序执行，避免并发写冲突。

**防篡改归属**：防篡改能力归属 Attestation 校验（Requirements 10.8–10.9, 14.13, 14.31）与
追加式 Evidence_Ledger（Requirement 1.7），**不归属 Lease**。离线直接修改 SQLite 的产物因
缺有效 Attestation 判 `invalid`，这是 Attestation 校验的结果，不是 Lease 的能力。

**用户面陈述约束**（Requirement 11.13）：任何向用户陈述 Lease 作用时（如 CLI 输出、文档、
代码注释），必须按上述边界表述，不得声称 Lease 能防止离线直接改库。

### 只读 MCP 工具面

D0 已交付 4 个只读协同查询 MCP 工具（Requirement 14.17），通过 daemon `call_with_autostart`
路由，不触发写操作（含 workspace 激活一类隐式 UPDATE）：

| 工具                   | 用途                           | P1 启用后返回                  | P1 未启用返回                |
| ---------------------- | ------------------------------ | ------------------------------ | ---------------------------- |
| `get_role_view`        | 获取 Role_View 投影            | Role_View dict                 | `{"status": "planned", ...}` |
| `find_evidence`        | 查询 Evidence 记录             | `{"items": [...], "count": N}` | `{"status": "planned", ...}` |
| `get_freshness_status` | 查询 Evidence Freshness_Status | `{"items": [...]}`             | `{"status": "planned", ...}` |
| `get_gate_decision`    | 查询 gate decision 历史        | `{"items": [...], "count": N}` | `{"status": "planned", ...}` |

P1 未启用时返回 `planned/unavailable` 结构化响应（Requirement 13.1），不视为错误。
实现见 [server/mcp_server.py](../server/mcp_server.py) `_collab_rpc_call`。

### 相关文档

- [部署指南 - Daemon 跨平台部署](deployment.md#daemon-跨平台部署)：平台支持矩阵、launchd/systemd/Windows 服务托管
- [CLI 命令参考 - 阶段可用性](cli_reference.md#阶段可用性req-131)：D0 已实现、P1 planned/unavailable
- [MCP 工具参考 - 只读协同查询工具](mcp_tools.md#只读协同查询工具multi-llm-contract-collaboration-req-1417)：4 个只读工具详情
- [设计文档](design/multi-llm-contract-driven-collaboration-design.md)：Property 13–28 的形式化定义
- [实施状态](design/implementation-status.md)：D0 各子任务交付状态

## P2 依赖图与环检测架构

P2 阶段实现了 artifact/interface 依赖关系校验与环检测，覆盖 Requirements 9.1-9.10。

### 核心表结构（Schema v44 新增）

| 表                              | 用途                                                                             | Req     |
| ------------------------------- | -------------------------------------------------------------------------------- | ------- |
| `task_dependencies`             | 四类依赖声明（requires_existing/artifact/provides_interface/requires_interface） | 9.1     |
| `artifact_identities`           | artifact identity/hash/freshness（producing/fresh/stale）                        | 9.3     |
| `interface_identities`          | interface identity/version/hash                                                  | 9.4-9.5 |
| `interface_provider_selections` | 多 provider 时的显式选择                                                         | 9.9     |
| `dependency_edges`              | 去重后的硬依赖图边（provider→consumer）                                          | 9.6     |

### 依赖类型与边归一化

```
requires_existing      → 只验证存在性，不建边（Req 9.2）
requires_artifact      → 硬边 provider→consumer，阻断直到 artifact fresh（Req 9.3）
provides_interface     → 记录 interface identity，不建边（Req 9.4）
requires_interface     → 硬边 provider→consumer，必须有匹配的 provider（Req 9.5）
is_informational=true  → 不阻断、不参与排序（Req 9.8）
```

### 环检测与原子拒绝

`publish_envelope_revision` 在写入 revision 后自动：
1. 导入 `Envelope.dependencies` 到 `task_dependencies` 表
2. 调用 `build_hard_dependency_edges` 构建硬依赖图边
3. 调用 `detect_cycle` 检测环
4. 有环则原子回滚（删除刚写入的 revision/dependencies/edges）并抛 `HARD_CYCLE_DETECTED`

### Gate 集成

`evaluate_evidence_gate` 在判定前自动检查：
- `requires_artifact` 依赖：provider artifact 必须 fresh（Req 9.3）
- `requires_interface` 依赖：必须有匹配的 provider（Req 9.5）

### 边界声明（Req 9.10）

P2 **只做**无环校验和诊断，**不提供**：
- 自动排程或 DAG scheduler
- 资源优化或负载均衡
- 自动 assignment 或任务分派
- 抢占或优先级调度

### 相关文档

- [CLI 命令参考 - cw dependency](cli_reference.md#cw-dependencyp2-依赖图与环检测诊断)：5 个子命令详情
- [MCP 工具参考 - 依赖图与环检测工具](mcp_tools.md#依赖图与环检测工具p2-req-91-910)：10 个 MCP 工具详情
- [实施状态 - P2 已实现能力清单](design/implementation-status.md#p2-已实现能力清单)：15 项能力清单

## P3 Agent 身份审计（Schema v45）

P3 阶段实现 Agent 身份审计（Requirements 10.1-10.18），为 contract/view/verdict/evidence/gate/state_transition
动作记录 agent_id/session_id/model_id/role，并引入 daemon 签发的 Attestation 与撤销账本。

### 核心表结构（Schema v45 新增）

| 表                               | 用途                                                                                                            | Req         |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------- | ----------- |
| `action_identities`              | contract/view/verdict/evidence/gate/state_transition 动作的 actor Identity（agent_id/session_id/model_id/role） | 10.1        |
| `attestation_records`            | daemon 签发的 Attestation（issuer/signing_key_id/peer_identity/contract_hash/有效期窗口）                       | 10.8        |
| `attestation_revocation_records` | 撤销账本（单条记录对应一次撤销，Revocation_Mode CHECK 约束：compromised/rotated）                               | 10.10-10.12 |

### Identity 校验与分离策略

```
validate_action_identity     → 四字段（agent_id/session_id/model_id/role）必填，缺失拒绝（Req 10.1）
validate_session_separation  → Reviewer Session != Implementer Session（Req 1.5, 10.2）
validate_agent_family_separation → high_risk：Implementer/Reviewer/Tester 必须来自不同 agent 家族（Req 10.3）
validate_model_family_separation → high_risk：Implementer/Reviewer 必须来自不同 model 家族（Req 10.4）
```

### Attestation 校验与撤销语义

```
issuer 必须为 daemon（Req 14.13）；peer_identity == issuer 判自签 invalid（Req 10.8）
contract_hash / view_manifest_hash 绑定不一致 → invalid
valid_from <= 判定时间 <= valid_until，越窗 → invalid
撤销：compromised → 匹配 issuer+签名密钥的全部记录 invalid；
      rotated → 仅签发时间晚于撤销时间的记录 invalid（例行轮换不判死历史账本）
invalid 由查询时派生（derive_attestation_validity），不写入逐条失效事件
```

### Identity fail-closed 接入 Evidence Gate

`evaluate_evidence_gate` 的 P3 强化（Req 1.5, 10.2, 10.8-10.18）：
- 缺失/不完整的 reviewer_identity → 排除 verdict clause satisfaction（`ERR_IDENTITY_MISSING` / `ERR_IDENTITY_INCOMPLETE`）
- apply session 必须不同于 implementer session（`ERR_IDENTITY_SESSION_NOT_SEPARATED`）
- attestation 越窗/自签/issuer 不符/被撤销 → verdict/Evidence 判 invalid（`ERR_ATTESTATION_INVALID`）
- gate decision 记录 issuer/signing_key_id/issued_at（Req 6.22 对称），保证撤销状态时点可重算

### task mutation 身份审计

`task_report_step` / `task_apply` / `task_close` / `task_reopen` 接受 `identity` 参数（CLI `--agent-id/--session-id/--model-id/--role`，MCP JSON 字符串）。
- `task_apply` 强制 session 分离（同 session 拒绝）
- `task_close`/`task_reopen` 仅记录身份、仍只收尾（close/reopen 不是 apply）
- 缺失 identity 时向后兼容，但不会记录身份审计

## P4 Assignment 与安全 Lease 架构（Req 11.1-11.13, 13.4-13.10, 14.6, 14.11-14.12, 14.30-14.32）

### 核心表结构（Schema v46 新增）

```sql
-- task_assignments：task+role+holder Identity 绑定（Req 11.1）
--   不把 workspace active_task_id 当作 assignment authority（Req 13.4）
CREATE TABLE task_assignments (
    workspace_id INTEGER NOT NULL, assignment_id TEXT UNIQUE, task_id TEXT NOT NULL,
    role TEXT NOT NULL, agent_id TEXT NOT NULL, session_id TEXT NOT NULL,
    model_id TEXT NOT NULL, status TEXT DEFAULT 'active', created_at REAL NOT NULL,
    revoked_at REAL DEFAULT NULL
);

-- task_leases：当前与历史 Lease（Req 11.2-11.9）
--   只存 token_hash（sha256），永不存 raw token；时间一律权威时钟（Req 14.11）；
--   partial UNIQUE 索引保证同 task+role 只有一个当前 lease
CREATE TABLE task_leases (
    workspace_id INTEGER NOT NULL, lease_id TEXT UNIQUE, task_id TEXT NOT NULL,
    role TEXT NOT NULL, agent_id TEXT NOT NULL, session_id TEXT NOT NULL,
    model_id TEXT NOT NULL, token_hash TEXT NOT NULL, fencing_counter INTEGER NOT NULL,
    acquired_at REAL NOT NULL, expires_at REAL NOT NULL, renewed_at REAL DEFAULT NULL,
    released_at REAL DEFAULT NULL, status TEXT DEFAULT 'active'
);
CREATE UNIQUE INDEX idx_task_leases_active_unique
    ON task_leases(workspace_id, task_id, role) WHERE status = 'active';

-- task_lease_events：append-only 审计事件（Req 11.6, 11.12），raw token 永不落库
CREATE TABLE task_lease_events (
    workspace_id INTEGER NOT NULL, event_id TEXT UNIQUE, lease_id TEXT NOT NULL,
    task_id TEXT NOT NULL, role TEXT NOT NULL, event_type TEXT NOT NULL,
    fencing_counter INTEGER NOT NULL, event_at REAL NOT NULL,
    actor_agent_id TEXT NOT NULL, actor_session_id TEXT NOT NULL,
    actor_model_id TEXT NOT NULL, detail TEXT DEFAULT ''
);
```

### Lease 生命周期语义

- **acquire（Req 11.2-11.3）**：`BEGIN IMMEDIATE` 原子比较当前状态——未过期 active lease
  拒绝（`E_LEASE_ACTIVE_EXISTS`），已过期则置 expired 后覆盖；fencing counter 取该
  task+role 全部历史最大 counter + 1（单调递增）。raw token 仅本次响应返回一次。
- **renew（Req 11.4-11.5）**：要求当前 token hash / holder Identity / 未过期；从权威时钟
  设置更晚 expires_at。幂等：重复有效 renew 不递增 counter、不创建新 lease。
- **release（Req 11.6-11.7）**：当前 token 匹配时原子追加 release 事件并置 released。
  幂等：重复 release 返回同一 released 状态（不改变 counter，不创建第二个 active lease）。
- **过期判定**：一律以权威时钟（Authoritative_Clock，Req 14.11）判定；客户端时间戳只作
  参考元数据（Req 14.12）。

### protected mutation 与 fencing（Req 11.8-11.11）

`task_report_step`（implementer）/ `task_apply`/`task_close`/`task_reopen`（reviewer）/
`submit_blind_verdict`（reviewer）/ `trigger_reveal_event`（implementer）/
`append_evidence` / `publish_envelope_revision` 接受可选 `lease_token` + `fencing_counter`：
- 校验项：active lease 存在、token hash 匹配、未过期、fencing counter 等于当前 counter、
  holder Identity 匹配（可选）
- 任一失败在**写入前**拒绝且不改变 task data（`E_LEASE_*` 结构化拒绝，Req 1.12）
- 旧 counter 即使 token 正确也拒绝——旧持有者在新 lease 生效后无法写入（Property 11）
- **Lease 校验通过不代表 mutation 被授权**：角色权限、Independent Review、Evidence Gate
  仍然适用（Req 11.11）；SQLite 写锁只做短事务互斥，不提供业务 ownership（Req 11.10）；
  Protected_Mutation 的全序由 daemon 串行化点应用（daemon 不可用时 Governance_Write fail closed）

### Lease 边界（正面陈述，Req 11.13, 14.32）

- Lease 保证 **daemon 在线期间**的并发正确性（单一持有者 + fencing），
  **不**提供自动 dispatch、抢占或中央调度
- 防篡改保证归属 Attestation 校验与追加式 Evidence_Ledger，**不**防止离线直接改库
- `claimed_by`/`claimed_at` 类字段（若存在）只作非 lease 元数据，不参与安全授权（Req 11.12）

### 相关文档

- [MCP 工具参考 - Assignment 与 Lease 工具](mcp_tools.md#assignment-与-lease-工具p4-req-111-1113-134-1310)：8 个 MCP 工具详情
- [实施状态 - P4 已实现能力清单](design/implementation-status.md#p4-已实现能力清单)：P4 能力清单
- [requirements.md - Requirement 11 Assignment 与 Lease](design/requirements.md)

### 相关文档

- [MCP 工具参考 - Identity 与 Attestation 工具](mcp_tools.md#identity-与-attestation-工具p3-req-101-1018)：7 个 MCP 工具详情
- [实施状态 - P3 已实现能力清单](design/implementation-status.md#p3-已实现能力清单)：11 项能力清单
- [requirements.md - Requirement 10 Identity 与 Attestation](design/requirements.md)

## ADR 图模型适配层（repo / workspace view / project / snapshot）

> 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §5 组件 1/2、
> §8.1 阶段 3；实施任务 tasks.md 17.1–17.4。

图谱模型（repo、workspace view、project、snapshot）的唯一实现是 Rust daemon；
CLI 与 MCP 都是**薄适配层**，只做参数解析/校验、RPC 调用和输出格式化，不含路径
规范化、去重、忽略规则等业务逻辑（Req 1.3、1.5）。

### RPC 面（`graph_model.*`，15 个）

图谱模型主面（9 个）：

| 方法 | 类型 | 实现 |
| --- | --- | --- |
| `graph_model.repo.identify` | 只读 | `identity::git_probe::identify_repo`（先 `canonicalize_root`） |
| `graph_model.repo.list` | 只读 | governance `repos` 查询 |
| `graph_model.workspace.register` | 写 | `identity::register_workspace::register_workspace`（幂等 upsert） |
| `graph_model.workspace.resolve` | 只读 | `governance_store::resolve::resolve_workspace` |
| `graph_model.workspace.list` | 只读 | governance `workspaces` 查询 |
| `graph_model.project.create` | 写 | `identity::project_store::create_project` |
| `graph_model.project.list` | 只读 | governance `projects` 查询 |
| `graph_model.snapshot.build` | 写 | `graph_store::snapshot_git::build_snapshot` |
| `graph_model.snapshot.refresh_overlay` | 写 | `graph_store::overlay::refresh_overlay` |

阶段 3 执行入口（`graph_model.migration.*`，6 个，任务 18-remediation-A）：

| 方法 | 类型 | 实现 |
| --- | --- | --- |
| `graph_model.migration.status` | 只读 | 三库存在性 + H 层逐表 `COUNT(*)`（只读打开，不建库） |
| `graph_model.migration.plan` | 只读 | `H_LAYER_MIGRATION_TABLES` 清单 + blockers/can_execute |
| `graph_model.migration.execute` | 写 | `migration::migrate_h_layer::migrate_h_layer_from_paths` + `compare_h_layer_counts` 复核 |
| `graph_model.migration.compare` | 只读 | `migration::reindex_compare::compare_from_paths`（偏差 ≤1%） |
| `graph_model.migration.switch` | 写 | `DaemonConfig::switch_stage3_config_file`（含 `.stage3-backup`） |
| `graph_model.migration.rollback` | 写 | `DaemonConfig::rollback_stage3_config_file` |

- 处理器位于 `rust_ext/src/daemon/handlers/graph_model.rs` 与
  `rust_ext/src/daemon/handlers/graph_model_migration.rs`，dispatch 主路由在
  `rust_ext/src/daemon/dispatch.rs`；**不变量**：治理方法不因图谱库缺失而失败，
  `snapshot.*` 在图谱库不可用时返回 `E_GRAPH_DB_UNAVAILABLE`，只读方法不创建图库。
- 路径来源：治理库 = daemon 配置 `resolve_task_db_path()`（阶段 2 切换后即
  governance.db）；图谱库 = `CW_DAEMON_GRAPH_DB`，缺省 `<data_root>/graph.db`。
  阶段 3 执行入口的所有数据路径（`legacy_path`/`graph_path`/`governance_path`/`config_path`）
  由调用方**显式传入**，daemon 不推导生产数据根（fail-closed，避免误触生产库）。
- 写方法登记在 Protected_Mutation 列表，经 daemon 唯一串行化点执行（Req 14.6）；
  owner 隔离使用 `PeerCredential` 的 uid/owner_key（Req 5.1）。

### 客户端适配

| 层 | 位置 | 说明 |
| --- | --- | --- |
| CLI | `cli/graph_model_commands.py`（`cw graph-model ...`） | 15 个命令（9 主面 + 6 migration）一一映射 RPC；daemon 不可用 fail-closed，不降级 SQLite |
| MCP | `server/tools/tools_graph_model.py`（`graph_model_*`） | 9 个工具一一映射 RPC；写工具走 `PROTECTED_MUTATION` |

路由矩阵（`deliverables/software-company/tool_migration_matrix.json` +
`rust_ext/src/daemon/route_matrix.rs`）由 `scripts/gen_route_matrix.py` 生成，
`scripts/verify_route_matrix.py` 做 dispatch/白名单/compat 三向一致性核对；
工具分类与 CLI 映射真相源为 `server/tools/_categories.py`。

### 阶段 3 切换与回退

- **执行入口（任务 18-remediation-A）**：`graph_model.migration.*` 6 个 RPC 把 §8.1 阶段 3 的
  迁移/比对/切换/回退串成可执行产品面，CLI 为 `cw graph-model migration <action>`：

  | 步骤 | RPC / CLI | 说明 |
  | --- | --- | --- |
  | 现状 | `migration.status` | 旧库/图库存在性 + H 层逐表行数（只读，不建库） |
  | 计划 | `migration.plan` | 迁移表清单、阻断项、`can_execute` |
  | H 层迁移 | `migration.execute`（别名 `migrate`） | 逐表迁移 + 旧库独立计数复核（Req 15.5） |
  | 重新索引比对 | `migration.compare`（别名 `reindex-compare`） | 生产 repo 符号数偏差 ≤1%（Req 15.5） |
  | 图谱切换 | `migration.switch` | 写配置图谱路径，生成 `<config>.stage3-backup` |
  | 回退 | `migration.rollback` | 从 `.stage3-backup` 字节级恢复配置（Req 15.9） |

  路径参数全部显式传入（不推导生产数据根）；`execute` 只读打开旧库、不修改旧库文件
  （Req 15.12）；`switch` 目标 `graph.db` 不存在或已指向目标时 fail-closed 拒绝；
  `rollback` 无备份时拒绝。
- 图谱路径切换：`DaemonConfig::switch_stage3_graph_db` 只改
  `codegraph_db_path_template`，不动 `task_db_path`（治理库）与 toolchain 路径，
  也不写任何旧库文件（Req 15.8）；
- 回退：`rollback_stage3_graph_db` 按 `Stage3GraphSwitchRecord` 恢复原路径，
  `graph.db` 可删除重建后重新切换；配置文件级别另提供 `<config>.stage3-backup`
  字节级备份/恢复（Req 15.9）。

---

## 下一步

- [MCP 工具参考](mcp_tools.md)：258 个工具详情
- [CLI 命令参考](cli_reference.md)：87 个顶层命令详情
- [部署指南](deployment.md)：Docker 部署与升级
