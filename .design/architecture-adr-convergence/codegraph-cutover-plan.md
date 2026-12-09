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
- `blobs(blob_id, blob_hash UNIQUE, size, total_lines)` —— **无内容列**（与 legacy
  `file_contents` 一致，非缺口，见 §9 决策 2）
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
| `file_contents(content_hash, language, total_lines)` | `blobs(blob_hash, size, total_lines)` + `blob_parses.language` | **可覆盖（同一口径）** | legacy `file_contents` 本身不存文件正文（`db/schema.py:26-31`），K 层不存正文与现状一致；正文统一按 §9 决策 2 三级回源 |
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
- **G2（已降级为非缺口，2026-12-04 更正）**：`blobs` 无正文列，但 legacy `file_contents`
  （`db/schema.py:26-31`）同样只有 `content_hash/language/total_lines`，**从不存文件正文**
  ⇒ 与现状一致，无需新增列；`cw file`、`get_file_content`、RAG 上下文回填按 §9 决策 2
  的三级回源（磁盘 → `git show` → CAS）实现。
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
3. **数据侧决策已定稿（§9）**：正文走三级回源、检索走 graph.db FTS5(trigram)、符号 id 对外用
   `symbol_hash` + locator；实现分别落在 CG-C1 / CG-C2 / CG-C3，不再在实现卡内重开选项。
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
| **CG-A2（已剔除，2026-12-09 用户决策）** | ~~`query.raw_calls` 走 `blob_raw_calls`（未解析态替代 `calls`）~~ → 仅保留 K 层读路径 `view_api::raw_calls(path)` + 单测（已在 `40cae55` 落地）。**不新建** `query.raw_calls` RPC：dispatch / snapshot_state / Python / CLI / MCP 五处均无该路由与消费方，计划原验收假定的旧读路径不存在，无对拍对象，新增即死代码面 | 已落地：`daemon/graph_store/view_api.rs`；后续归属：E 组接线时开独立 `CG-A2-RPC` 卡 | 本行**移出 D1 对拍矩阵**（缺口编号 G-D1-6，决策与复开条件见 `evidence/cg-a2-exclusion.md`） |
| **CG-A3** | stats 基础计数（files/symbols/calls）走 K 层 | `daemon/metrics_handlers.rs` | 聚合偏差 **≤1%**（口径见 §7） |

### B 组：H 层版本化读（必须先解决 G1）

| 卡 | 范围 | 白名单（示例） | 验收 |
| --- | --- | --- | --- |
| **CG-B0（前置，阻塞全组）** | G1 方案落地（§9 决策 1 已定稿）：新增 `file_instance_map(file_instance_id PK, workspace_id, path_id, archived, UNIQUE(workspace_id,path_id))` + `idx_fim_ws_path` 映射表，**不扩** `file_versions`。含回填迁移 + 唯一约束 + 迁移校验扩展 | `daemon/graph_store/schema.rs`、`daemon/migration/*` | 迁移后 100% `file_versions.file_instance_id` 可解析到 path_id；迁移校验新增该不变量 |
| **CG-B1** | 版本化符号/调用查询改为 `(path_id, snapshot)` 起点 | `daemon/query_compat_handlers.rs` | 对拍：`cw symbol`/`cw callers` 版本化路径差异 0 |
| **CG-B2** | impact / evolution / tests 三族只读面 | `daemon/*impact*`、`cli/impact.rs`、`cli/issues_tests.rs` | 对拍差异 0；blast radius 集合级完全一致 |
| **CG-B3** | orphan / heatmap / comment-coverage / top-callers / deepest | `daemon/query_compat_handlers.rs`、`daemon/compat_native_handlers.rs` | 对拍差异 0 |

### C 组：能力补全（决定能否"完全停止打开旧库"）

| 卡 | 范围 | 验收 |
| --- | --- | --- |
| **CG-C1** | 正文读取（§9 决策 2 已定稿）：不加 `content` 列，`cw file` / `get_file_content` 走三级回源（磁盘 → `git show` → CAS），符号正文按文件正文 + 行范围重切 | 正文读取与旧库逐字节相等 |
| **CG-C2** | 检索替代（§9 决策 3 已定稿）：graph.db 建 FTS5 `tokenize='trigram'` 外部内容表（源 `blob_symbols`），CJK 走 LIKE 回退 | `cw search` Top-N 命中集合与旧库差异 ≤1% |
| **CG-C3** | 符号 id 口径（§9 决策 4 已定稿）：对外 `symbol_hash` + `locator{path,start_line,end_line}`，字段名保留 `symbol_id` 走 1 个版本 deprecation | 契约测试：同 snapshot 内 id 稳定、跨 snapshot 有明确语义 |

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
   （§9 决策 5 已定稿顺序：`symbol`/`file` → `callers`/`callees` → `impact`/`evolution`/`tests`
   → `search`/`stats` → 全量）。**每一级需连续 ≥3 天零回退事件**才允许进入下一级。
2. **数据回滚**：切读不改旧库数据；`graph.db` 只读使用，回滚=改开关。
3. **移库回滚**（#6 之后）：旧库仅改名进 `backups/`，回滚=改开关 + 改回文件名（已在
   `T-1796368918742-9733db08` 的治理层切库中实测过一次同型回滚）。
4. **禁止**在 D1 未全绿前执行 #6。移库前观察期 **≥7 天**（§9 决策 5）；
   旧库移入 `backups/` 后**保留 30 天**再评估清理。

---

## 9. 决策项（已定稿 2026-12-04，用户逐项批准）

> 以下 5 项原为产品/架构待决项，已于 2026-12-04 由用户逐项批准并定稿。实现卡（A/B/C/D 组）
> 直接按此口径落地，**不得在卡内重新开选项**；如需变更，走新决策任务并回写本节。

### 决策 1：G1 落点 = 新增 `file_instance_map` 映射表（不扩 `file_versions`）

```sql
CREATE TABLE IF NOT EXISTS file_instance_map (
    file_instance_id INTEGER PRIMARY KEY,
    workspace_id     INTEGER NOT NULL,
    path_id          INTEGER NOT NULL,
    archived         INTEGER NOT NULL DEFAULT 0,
    UNIQUE (workspace_id, path_id)
);
CREATE INDEX IF NOT EXISTS idx_fim_ws_path ON file_instance_map (workspace_id, path_id);
```

**依据**

- 实测 525 个 `rel_path` 跨多 workspace（同一路径最多 9 个 `file_instance`）⇒ 必须用
  `(workspace_id, path_id)` 表达"每 workspace 每路径一个当前实例"；只给 `file_versions`
  加 `path_id` 会丢掉 workspace 归属维度。
- `paths.path_id` 仅按 `rel_path` 全局唯一（`rust_ext/src/daemon/graph_store/schema.rs:120-123`），
  `path_id` 本身不含 workspace。
- `file_versions` 42052 行 / 42037 个 `file_instance` ⇒ 一行版本只对应一个实例，映射表以
  `file_instance_id` 作主键即可，1:1 足够。
- H 层「列与旧库逐列一致」是冻结决策（`schema.rs` 决策披露 1，`migrate_h_layer` 有"不漂移"单测），
  扩 `file_versions` 列会破坏该不变量与迁移校验。

### 决策 2：正文不加 `content` 列，三级回源；符号正文重切

- `blobs` **不新增** `content` 列。
- 文件正文读取顺序：① workspace 磁盘当前文件 → ② `git show <commit>:<path>`（历史版本）→
  ③ CAS 命中（`cas.db` 的 `cas_file_cache`）。
- 符号正文 = 文件正文 + `[start_line, end_line]` 行范围重切。

**依据**

- legacy `file_contents` 只有 `content_hash / language / total_lines / first_seen_at`
  （`db/schema.py:26-31`），**从不存文件正文**；只有 `symbol_contents.content`
  （`db/schema.py:116-125`）存符号级正文。
- `cas.db` 仅 `cas_file_cache` 2403 / `cas_symbol_contents` 25218，是**增量缓存**而非权威全文库。
- 因此 graph.db 不存正文 = 与现状一致（原 G2"缺列"表述已更正为非缺口），`cw file` 行为不变。

### 决策 3：检索替代 = graph.db 内建 FTS5 `trigram` 外部内容表

- 新增 FTS5 external-content 表（`content='blob_symbols'`，源表是普通 rowid 表），
  `tokenize='trigram'`；索引列：`name`、`local_qualified_name`、`signature`。
- CJK / 短查询（<3 字符）走 `LIKE` 回退——trigram 对此类查询无效，且 `cli/search.rs` 的
  `build_fts_query("中文")` 现状本就抛错。
- 口径对齐 legacy `symbols_fts`（`db/schema.py:1080-1084`）。

### 决策 4：符号 id 对外 = `symbol_hash` + `locator`，不暴露自增 id

- 对外稳定身份：`symbol_hash` + `locator{path, start_line, end_line}`。
- 字段名仍叫 `symbol_id`（值改为 `symbol_hash`），保留 **1 个版本 deprecation 期**；
  兼容层读旧值时按 `locator` 反查。
- 内部身份仍是 `(parse_id, local_id)`，不外泄。

### 决策 5：灰度顺序与观察期

- `CW_CODEGRAPH_SOURCE` 默认 `legacy`。
- 灰度顺序：`symbol`/`file` → `callers`/`callees` → `impact`/`evolution`/`tests` →
  `search`/`stats` → 全量。
- 每级需 **≥3 天零回退事件**；移库（#6）前总观察期 **≥7 天**；旧库在 `backups/`
  保留 **30 天**。

