# 代码图谱读路径切库规划（legacy `callwarden.db` → K 层 `graph.db`）

- 任务：`T-1796376421782-8739fbf4`（父 `T-1796110611001-a2144a64`，检查点验收 #6 的前置）
- 角色：Executor（`executor-adr-s3`），只读清点 + 设计，**不改任何生产读路径**
- 日期：2026-12-04
- 结论口径：本文件只给事实与分层建议；任何实现卡在本文 §5 任务树被 Planner 复核、用户确认后才可开工

---

## 1. 现状事实

### 1.1 库与规模（2026-12-04 实测）

| 库 | 体积 | 角色 |
| --- | --- | --- |
| `~/.callwarden/callwarden.db` | 1.71 GB | legacy 单库：代码图谱（**仍是权威**）+ 历史任务表 |
| `~/.callwarden/governance.db` | 74 MB | G 层：任务/PKI/lease/verdict（2026-12-04 已切为 daemon 权威任务库） |
| `~/.callwarden/graph.db` | 150 MB | K 层：blob/snapshot/解析产物 + H 层 11 表（列与旧库一致，**外键降级为值引用**） |

### 1.2 legacy 读点分布（近似命中数，含注释/子串匹配）

| 表 | `rust_ext/src` | `db/` | `server/` | `analyzers/` | `cicd/` | `cli/` |
| --- | --- | --- | --- | --- | --- | --- |
| `file_instances` | 731 | 292 | 7 | 31 | 2 | 0 |
| `file_contents` | 89 | 34 | 0 | 0 | 0 | 0 |
| `symbol_contents` | 249 | 105 | 8 | 12 | 0 | 2 |
| `symbols` | 1985 | 1009 | 140 | 25 | 0 | 117 |
| `calls` | 1215 | 342 | 46 | 39 | 0 | 68 |
| `files` | 827 | 721 | 107 | 28 | 44 | 147 |
| `file_versions` | 255 | 181 | 3 | 21 | 0 | 5 |
| `file_symbol_versions` | 145 | 88 | 1 | 14 | 0 | 1 |
| `call_versions` | 96 | 69 | 1 | 8 | 0 | 1 |
| `resolved_edges` | 233 | 0 | 45 | 4 | 0 | 12 |
| `blob_symbols` | 35 | 0 | 0 | 0 | 0 | 0 |
| `paths` | 797 | 61 | 45 | 144 | 8 | 86 |
| `snapshots` | 144 | 2 | 39 | 0 | 1 | 7 |

> `paths` / `snapshots` / `resolved_edges` / `blob_symbols` 的命中是**目标侧**（已用 K 层），其余为待迁的 legacy 侧。

### 1.3 Rust 侧 Top 12 热点文件（legacy 表总命中）

| 命中 | 文件 | 主要承载 |
| --- | --- | --- |
| 600 | `rust_ext/src/graph.rs` | 图构建/查询门面 |
| 582 | `daemon/fs_handlers.rs` | `fs.*` / publish / 注册 |
| 515 | `daemon/snapshot_state.rs` | snapshot 状态与文件清单 |
| 499 | `daemon/cas_merge.rs` | CAS 合并/去重 |
| 412 | `daemon/query_compat_handlers.rs` | `query.*` compat（callers/callees/orphan/heatmap/coverage） |
| 292 | `cli/external.rs` | 外部依赖/符号 |
| 194 | `lib.rs` | PyO3 导出面 |
| 182 | `storage.rs` | 存储服务 |
| 134 | `batch_calls_query.rs` | 批量调用查询 |
| 133 | `daemon/compat_native_handlers.rs` | compat 原生批处理 |
| 129 | `daemon/migration/reindex_compare.rs` | 迁移对拍 |
| 122 | `daemon/daemon_client_handlers.rs` | CLI 侧 RPC |

### 1.4 Python 侧 Top 文件

`db/db_build.py`(646)、`db/db_base.py`(350)、`db/db_gc.py`(285)、`db/db_query.py`(215)、
`db/db_external.py`(167)、`db/schema.py`(161)、`db/db_impact.py`(150)、
`server/tools/tools_workspace.py`(62)、`server/daemon_client.py`(51)、`analyzers/resolved_edges_engine.py`(95)、
`cli/main.py`(409)。

> Python `db/*` 多数已是 daemon 的 fallback / local 模式路径；`analyzers/resolved_edges_engine.py` 仍是解析权威。

---

## 2. K 层 schema 事实（`rust_ext/src/daemon/graph_store/schema.rs`）

### 2.1 表分层

- **K 层 12 表**：`snapshots` / `paths` / `snapshot_entries`(WITHOUT ROWID) / `overlay_entries` /
  `blobs` / `git_oid_cache` / `blob_parses` / `blob_symbols` / `blob_raw_calls` / `blob_imports` /
  `resolution_scopes` / `resolved_edges`
- **H 层 11 表**：`file_versions` / `file_symbol_versions` / `call_versions` / `comments` /
  `symbol_summaries` / `symbol_embeddings` / `symbol_rationale` / `test_runs` / `defect_patterns` /
  `defect_fixes` / `archived_files`（列与旧库一致，**全库零外键**）

### 2.2 关键列

- `paths(path_id, rel_path UNIQUE)`；`snapshot_entries(snapshot_id, path_id, blob_id, mode)`
- `blobs(blob_id, blob_hash UNIQUE, size, total_lines)` —— **无内容列**
- `blob_parses(parse_id, blob_id, language, parser_fingerprint, status, failure_reason)`
- `blob_symbols(parse_id, local_id, symbol_hash, name, local_qualified_name, lexical_parent_local_id,
  kind, visibility, start_line/end_line/start_col/end_col, signature, depth)`
- `blob_raw_calls(parse_id, caller_local_id, callee_text, call_line, call_ordinal)` —— **未解析**
- `resolved_edges(scope_id, caller_snapshot_id, caller_path_id, caller_parse_id, caller_local_id,
  callee_symbol_hash | callee_external_text, confidence)`
- `file_versions(id, file_instance_id, version_num, content_hash, mtime, is_current, ...)`
- `file_symbol_versions(id, file_version_id, symbol_hash, qualified_name, start_line, end_line, ...)`
- `call_versions(id, file_version_id, caller_qualified, callee_name, callee_module, call_line, ...)`

---

## 3. legacy → K 层映射矩阵与缺口

| legacy | K 层对应 | 判定 | 说明 |
| --- | --- | --- | --- |
| `file_instances(workspace_id, rel_path, file_id)` | `paths(rel_path)` + `snapshot_entries(snapshot_id, path_id, blob_id)` + `overlay_entries(workspace_id, path_id, ...)` | **部分覆盖** | workspace→base snapshot 绑定在 registry/workspace 侧，不在 graph.db 内；旧查询的 `fi.id` 无对应 |
| `file_instances.mtime` | `overlay_entries.observed_mtime_ns`；`file_versions.mtime` | **部分覆盖** | 已提交文件在 K 层无"当前 mtime"，`db_bootstrap` 的非 Git 变化检测会失源 |
| `files(path, language, size, lines)` | `blobs(size,total_lines)` + `blob_parses.language` | **部分覆盖** | 无"每路径单一语言"视图；同一 blob 多语言 parse 时需规则裁决 |
| `file_contents(content_hash, content)` | `blobs(blob_hash, size, total_lines)` | **缺列** | `blobs` 不存正文，读正文需回源磁盘/CAS |
| `symbols(id, qualified_name, kind, lines, parent)` | `blob_symbols(parse_id, local_id, symbol_hash, ...)` | **部分覆盖** | 符号身份改为 `(parse_id, local_id)` + `symbol_hash`；旧 `symbols.id` 数值 id 不具跨版本稳定性 |
| `calls(caller, callee, line, file_id)` | `blob_raw_calls`（未解析）+ `resolved_edges`（已解析，按 scope） | **部分覆盖** | 未解析态按 `callee_text`；解析态按 `callee_symbol_hash`，两者语义不同 |
| `file_versions` / `file_symbol_versions` / `call_versions` | H 层同名表 | **可覆盖（同一份列）** | 但 `file_version_id` 关联链见缺口 G1 |
| FTS5 符号/内容检索 | 无 | **无对应** | `cw search`、`search_symbols` 的模糊检索无等价物 |
| `file_instances.id` 作为 H 层外键落点 | 无 | **无对应** | graph.db 里 `file_versions.file_instance_id` 是**悬空 legacy id** |

### 3.1 硬缺口（按阻塞强度排序）

- **G1（最高）**：graph.db 内缺 `file_instance ↔ path` 映射。H 层三表（`file_versions` /
  `file_symbol_versions` / `call_versions`）全部以 `file_version_id → file_instance_id` 组织，
  而 `file_instances` 不在 graph.db，`file_versions` 也没有 `path_id`。
  ⇒ **任何"workspace W 的 rel_path P 的当前符号/调用"查询都无法从 H 层回答**，
  影响 `impact`、`evolution`、`tests`、orphan/heatmap/comment-coverage、`cw callers` 的版本化路径。
- **G2**：`blobs` 无正文列 ⇒ `cw file`、`get_file_content`、RAG 上下文回填需回源磁盘或 CAS。
- **G3**：无 FTS5 ⇒ 文本/名字模糊检索能力无法等价迁移（需新建索引或改为 K 层前缀扫描）。
- **G4**：符号身份重定义 ⇒ 所有对外返回 `symbol_id` 的 RPC/MCP 工具需重新约定稳定性口径
  （`(parse_id, local_id)` 是否可跨 snapshot 复用）。
- **G5**：语言/元数据视角差异（§3 第 3 行）。
- **G6**：语义模型差异——legacy `file_instances` 是**可变当前态**，K 层是**不可变 snapshot + overlay**；
  `workspace_view::files_of()` 已提供合并视图，但 H 层版本化表不在该视图内。

### 3.2 已可用的 K 层读取 API（不必新写）

| API | 位置 | 能力 |
| --- | --- | --- |
| `files_of(store, workspace_id, base_snapshot_id, scope_prefix)` | `graph_store/workspace_view.rs:111` | base snapshot ⊕ overlay 的按 rel_path 文件集合 |
| `blob_symbols` / `blob_raw_calls` 批量读 | `graph_store/scope_resolver.rs:541-584` | 按 `parse_id` 批量取符号与原始调用 |
| 解析产物写入 `blob_symbols` / `blob_raw_calls` | `graph_store/blob_store.rs:26-40` | 已落库，symbol_hash 口径固定 |

> 即：**"文件清单 + 符号清单 + 原始调用"这条 K-native 链已具备**（paths→snapshot_entries→blob→parse→symbols），
> 缺的是 H 层（版本化/影响面）与正文/FTS。

---

## 4. 由此得出的分层结论（供 §5 任务树使用）

1. **可先切（K-native，不依赖 G1）**：文件清单、符号清单、原始调用、基础计数类只读面
   （`cw file` 的清单部分、`cw symbol` 的名字检索、`get_file_symbols`、stats 基础计数）。
2. **必须等 G1 解决才能切**：一切以 `file_versions` 为起点的版本化查询
   （impact / evolution / tests / orphan / heatmap / comment-coverage / 版本化 callers）。
3. **必须先做数据侧决策**：G2 正文回源策略、G3 检索替代方案、G4 符号 id 口径。
4. 因此**不建议**把 #6「移动旧库」当作本规划的终点条件——本规划只决定"怎么切"，
   真正可移库要等 §5 的 A/B 两组任务全部闭环。

---

## 5. 分层任务树（每张卡独立白名单 + 独立验收，禁止合并）

> 命名：`CG-A*`（K-native 可先切）/ `CG-B*`（H 层，需 G1 前置）/ `CG-C*`（能力补全）/
> `CG-D*`（收口与灰度）。每卡遵循现有三/四角色闭环，禁止跨卡改文件。

### A 组：K-native 只读切面（不依赖 G1，可先做）

| 卡 | 范围（单卡） | 白名单（示例） | 验收 |
| --- | --- | --- | --- |
| **CG-A0** | daemon 只读视图：封装 `path_id → blob_id → parse_id` 批量解析（复用 `files_of` + `scope_resolver`），不新增表 | `rust_ext/src/daemon/graph_store/view_api.rs`（新增） | 单测：给定 snapshot+workspace，返回 path 列表与每 path 的 parse_id 集合 |
| **CG-A1** | `query.symbols_in_file` 走 K 层（替代 `file_symbol_versions` 读） | `daemon/query_handlers.rs`、`graph_store/view_api.rs` | 双读对拍：同 workspace 同 path 的符号集合（name/kind/start/end）差异 **0** |
| **CG-A2** | `query.raw_calls` 走 `blob_raw_calls`（未解析态替代 `calls`） | `daemon/query_compat_handlers.rs` | 对拍：caller 归属 + callee_text + 行号差异 0；解析态差异另记（属 B 组） |
| **CG-A3** | stats 基础计数（files/symbols/calls）走 K 层 | `daemon/metrics_handlers.rs` | 聚合偏差 **≤1%**（口径见 §7） |

### B 组：H 层版本化读（必须先解决 G1）

| 卡 | 范围 | 白名单（示例） | 验收 |
| --- | --- | --- | --- |
| **CG-B0（前置，阻塞全组）** | G1 方案落地：二选一（见 §9 决策 1）——① 给 `file_versions` 增 `path_id`；② 新增 `file_instance_map(path_id, file_instance_id)` 映射表。含回填迁移 + 唯一约束 + 迁移校验扩展 | `daemon/graph_store/schema.rs`、`daemon/migration/*` | 迁移后 100% `file_versions.file_instance_id` 可解析到 path_id；迁移校验新增该不变量 |
| **CG-B1** | 版本化符号/调用查询改为 `(path_id, snapshot)` 起点 | `daemon/query_compat_handlers.rs` | 对拍：`cw symbol`/`cw callers` 版本化路径差异 0 |
| **CG-B2** | impact / evolution / tests 三族只读面 | `daemon/*impact*`、`cli/impact.rs`、`cli/issues_tests.rs` | 对拍差异 0；blast radius 集合级完全一致 |
| **CG-B3** | orphan / heatmap / comment-coverage / top-callers / deepest | `daemon/query_compat_handlers.rs`、`daemon/compat_native_handlers.rs` | 对拍差异 0 |

### C 组：能力补全（决定能否"完全停止打开旧库"）

| 卡 | 范围 | 验收 |
| --- | --- | --- |
| **CG-C1** | 正文读取策略（G2）：`cw file` 正文回源磁盘/CAS，或 `blobs` 增 `content` 列（见 §9 决策 2） | 正文读取与旧库逐字节相等 |
| **CG-C2** | 检索替代（G3）：FTS5 建到 graph.db / 前缀索引 / 内存索引 三方案对比 + 落地（见 §9 决策 3） | `cw search` Top-N 命中集合与旧库差异 ≤1% |
| **CG-C3** | 符号 id 口径（G4）：对外返回的 symbol 身份约定 + 兼容层 | 契约测试：同 snapshot 内 id 稳定、跨 snapshot 有明确语义 |

### D 组：收口与灰度

| 卡 | 范围 | 验收 |
| --- | --- | --- |
| **CG-D1** | 全量双读对拍回归（A+B+C 全命令矩阵） | 差异报告全绿（或偏差均在阈值内且有归因） |
| **CG-D2** | 灰度开关 `CW_CODEGRAPH_SOURCE=legacy\|graph`（默认 legacy，命令级 + workspace 级） | 切回 legacy 立即生效、无需重建库 |
| **CG-D3** | 停写旧库 → 观察期 → 执行 #6 移库（旧库进 `backups/`） | 观察期内零回退事件；移库后 `cw` 全命令可用 |

---

## 6. 试点（Pilot）方案：两个命令、一张对拍表

**范围**：`cg-a1`（`cw symbol --file`）与 `cg-a2`（`cw callers`），限定 3 个 workspace。

**方法**：
1. 同一 `(workspace_instance_id, rel_path)`，分别从 legacy 与 K 层取结果；
2. 规范化后做集合差：`only_legacy` / `only_graph` / `field_diff`（name/kind/start_line/end_line）；
3. 输出 `pilot-diff.json`，逐 path 记录差异；**集合级差异必须为 0** 才允许进入 A 组实现。

**为什么先试点**：G1 之外还有一个未知量——同一 blob 多语言 parse 时的"当前语言"裁决（G5）。
试点能直接量出该差异规模，避免 A 组返工。

---

## 7. 验收口径

| 指标 | 阈值 | 说明 |
| --- | --- | --- |
| 集合级差异（符号/调用/文件清单） | **0** | name/kind/行号/归属逐项一致 |
| 聚合计数偏差（symbols/files/calls 总数） | **≤1%** | 口径 = 同 workspace + 同 snapshot；偏差须归因到"多语言 parse"或"overlay 未提交文件" |
| 性能 | p95 劣化 ≤20% | 对比同机 legacy |
| 回滚 | 单开关生效 ≤1 次重启 | 不重建库、不迁移数据 |
| 观察期 | 连续 N 天零回退事件 | N 由用户定（建议 ≥7） |

---

## 8. 灰度与回滚

1. **灰度开关**：`CW_CODEGRAPH_SOURCE=legacy|graph`，默认 `legacy`；支持按命令白名单灰度
   （先 `symbol`/`callers`，再 `impact`，最后全量）。
2. **数据回滚**：切读不改旧库数据；`graph.db` 只读使用，回滚=改开关。
3. **移库回滚**（#6 之后）：旧库仅改名进 `backups/`，回滚=改开关 + 改回文件名（已在
   `T-1796368918742-9733db08` 的治理层切库中实测过一次同型回滚）。
4. **禁止**在 D1 未全绿前执行 #6。

---

## 9. 需决策项（进入实现卡前必须关闭）

| # | 决策 | 选项 | 影响 |
| --- | --- | --- | --- |
| 1 | G1 落点 | ① `file_versions` 增 `path_id`（改 H 层列，迁移校验需扩）② 新增 `file_instance_map` 映射表（不改 H 层，多一跳 JOIN） | 决定 B 组全部卡的实现形态 |
| 2 | 正文策略 | ① 回源磁盘/CAS（graph.db 不存正文）② `blobs` 增 `content` 列（体积约翻倍，但读取自洽） | 决定 CG-C1 与 `cw file` 行为 |
| 3 | 检索替代 | ① graph.db 建 FTS5 ② 前缀索引 ③ 内存索引（进程内） | 决定 CG-C2 与 `cw search` 语义 |
| 4 | 符号 id 口径 | ① 保持 `(parse_id, local_id)` 内部身份，对外用 `symbol_hash` ② 对外暴露"路径+行号"稳定键 | 决定 CG-C3 与 MCP 工具契约 |
| 5 | 观察期与灰度默认 | N 天 + 默认 legacy | 决定 CG-D2/D3 排期 |

> 上述 5 项都是**产品/架构决策**，不是 Executor 可自行决定的实现细节；建议由 Planner 复核后
> 交用户裁决，再开 A/B/C/D 各卡。

