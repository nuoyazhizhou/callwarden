# CG-B3 precheck：orphan / heatmap / comment-coverage / top-callers / deepest 的数据面判定

- 任务：`T-1796749122061-92fe4e44`（[ADR-S3] CG-B3 切 K 层）
- 执行身份：`executor-adr-s3` / `executor-adr-s3-inst1`（lease `L-ee798786122fa6ef`，fencing 1）
- 依据：`codegraph-cutover-plan.md` §5 B3 行（落点 `daemon/query_compat_handlers.rs`、
  `daemon/compat_native_handlers.rs`；验收「对拍差异 0」）
- 探针：`.design/architecture-adr-convergence/evidence/cg_b3_probe.py`（连接全部 `file:...?mode=ro`）
- 日期：2026-12-09

---

## 1. legacy 侧：五族 SQL 的真实依赖（读代码确认，非推测）

全部 5 个 handler 在 [query_compat_handlers.rs](../../../rust_ext/src/daemon/query_compat_handlers.rs)：

| 族 | legacy SQL 依赖 | 关键列 |
| --- | --- | --- |
| `get_top_callers` | `call_versions ⋈ file_versions ⋈ file_instances`（`fv.is_current=1`） | `callee_qualified`、`caller_qualified` |
| `get_call_heatmap` | `call_versions ⋈ file_versions ⋈ file_symbol_versions ⋈ file_instances` | `fsv.module_path` / `fi.rel_path`、callee/caller qn |
| `get_orphan_symbols` | `file_symbol_versions ⋈ file_versions ⋈ file_instances ⋈ symbol_contents`，`NOT IN` 当前态 `call_versions` 的 `callee_qualified` | `sc.kind`、`fsv.qualified_name`、`fsv.module_path` |
| `get_deepest_functions` | 同上（无 NOT IN） | `fsv.depth`、`sc.kind` |
| `get_comment_coverage` | `file_symbol_versions ⋈ symbol_contents ⋈ file_versions ⋈ file_instances` | `sc.has_comment`、`sc.kind`、`fsv.module_path`、`fi.rel_path` |

即：**四族依赖「已解析调用边」或「符号层派生列（depth / has_comment）」**，
一类（comment-coverage）依赖**解析期注释标志**。

## 2. K 层数据面实测（2026-12-09，`~/.callwarden/graph.db`，只读）

| 表 | 行数 | 判定 |
| --- | --- | --- |
| `paths` | 1479 | 可用 |
| `snapshot_entries` | 1473 | 可用 |
| `overlay_entries` | 6 | 可用 |
| `blobs` / `blob_parses` | 1476 / 1476 | 可用（`blobs` 无正文列，与 legacy `file_contents` 一致） |
| `blob_symbols` | 25166 | 可用（kind：fn 19590 / method 1942 / class 1577 / const 815 / struct 615 / impl 423 / enum 124 / static 48） |
| `blob_raw_calls` | 189744 | 可用但**未解析**（`callee_text` 为名字文本） |
| `resolved_edges` | **0** | 无调用边 |
| `resolution_scopes` | **0** | 无 ready scope ⇒ 顶点物化未发生 |
| `comments` | 0 | 空（且 schema 语义为人工注释 `comment_type DEFAULT 'doc'`，非解析期 doc 标志） |
| `symbol_summaries` | 0 | 空 |
| `file_versions` / `file_symbol_versions` / `call_versions` | 0 / 0 / 0 | H 层未物化 |
| `file_instance_map` | **表不存在** | DDL 已定义于 `graph_store/schema.rs`（含 `idx_fim_ws_path`），但本机 `graph.db` 尚未执行含该表的初始化/迁移 |
| `blob_symbols.depth` | 全部 **-1**（25166/25166） | 深度列未计算 |
| `snapshots` | 1 条（`snapshot_id=1`） | 单快照 |

## 3. legacy 侧实测基线（`~/.callwarden/callwarden.db`，只读）

| 表 | 行数 | 备注 |
| --- | --- | --- |
| `file_instances` | 54368 | — |
| `file_versions` | 41944 | `is_current` 按 ws：1→1265、10→784、1711→446、1720→775、1740→363、… |
| `file_symbol_versions` | 402552 | — |
| `call_versions` | 531 | `is_current` 仅 ws10=234（**绝大多数 workspace 的当前态调用边为 0**） |
| `symbol_contents` | 430421 | `has_comment=1` 仅 `fn` 9624 条，其余全 0 |
| `symbols` | 432290 | — |
| `coverage_data` | 0 | `find_uncovered_functions` 无数据（不在本卡范围） |

## 4. 逐族「可等价产出」充要前置与回落判定

| 族 | 充要前置 | 当前生产态 | 结论 |
| --- | --- | --- | --- |
| `get_top_callers` | base snapshot 存在 `resolution_scopes(status='ready')` 且其 `resolved_edges` 非空（否则「无调用」与「未物化」不可区分） | scope=0 | **回落**（Ok(None)） |
| `get_call_heatmap` | 同上 + 被调方符号可解析到 `module_path` / `rel_path` | scope=0 | **回落** |
| `get_orphan_symbols` | 全量符号集 **且** 完整被调集合（无 ready scope 时被调集合不可信，会把全部符号误判为孤儿） | scope=0 | **回落** |
| `get_deepest_functions` | 扫描集内存在 `blob_symbols.depth >= 0` 的符号 | depth 恒 -1 | **回落** |
| `get_comment_coverage` | 解析期注释标志（`has_comment`/`comment_content`）等价来源 | 无该列 / 无该表语义 | **恒回落**（结构缺口） |

> 结论：**B3 的 K 原生视图必须 fail-closed**。任一族在不可等价产出时返回 `Ok(None)`，
> 调用侧回落既有 `query_compat` 实现 ⇒ 生产态对拍差异 **0**（构造性保证）。

## 5. 结构缺口登记（含归属卡）

| 缺口 | 影响 | 归属 |
| --- | --- | --- |
| G-B3-1 `resolution_scopes` / `resolved_edges` 未物化 | top_callers / heatmap / orphan 无法切 | **G-D1-3 全量重索引卡**（查询路径内 lazy 物化违反「读不锁」原则，不在本卡接线） |
| G-B3-2 `blob_symbols.depth` 未计算（恒 -1） | deepest 无法切 | G-D1-3（解析产物物化同批） |
| G-B3-3 K 无解析期注释列（`has_comment`/`comment_content`） | comment-coverage 恒回落 | **CG-C3 / schema 扩展卡**（`blob_symbols` 增列或独立 parse-comment 表） |
| G-B3-4 kind 词表差异：legacy JS/TS 用 `function`，K 统一 `fn` | 边物化后 kind 过滤命中集可能不同 | 随 G-D1-3 一并按词表映射核对（本卡披露，不自行改词表） |
| G-B3-5 `file_instance_map` 未落地 | 与 B3 五族无关（五族不读 H 层版本表），仅记录 | CG-B0 迁移执行侧 |

## 6. 实现口径（本卡冻结）

1. `view_api.rs` 新增 5 个 K 视图，身份口径复用 B1：`legacy_view_qn(rel_path, local_qualified_name)`
   = `rel_path 去扩展名 + "." + lqn`，`legacy_module_path(rel_path)` = `rel_path 去扩展名`；
2. 边来源唯一入口 `load_resolved_edges`（仅 `kind='snapshot' AND scope_key='snapshot:<base>' AND status='ready'`）；
3. 四族前置不满足统一 `Ok(None)`；comment-coverage 因缺口 G-B3-3 恒 `Ok(None)`（函数保留并单测断言，
   避免调用侧出现「以为切了但恒空」的静默差异）；
4. 接线：`snapshot_state.rs` 五分支开头 `level_allows([...], Some(ws))` 门控，`Ok(None)` 落回原实现；
   这些命令未登记进 `GRAPH_CAPABLE_COMMANDS`，灰度未命中时门控恒 false，生产默认行为不变；
5. 输出 JSON 键集/排序/limit/filter 转义逐键对齐 legacy（`%`/`_`/`\\` 转义与 `ESCAPE '\\'` 一致）。

## 7. 零写入核验

- 探针 2 次执行均使用 `sqlite3.connect("file:...?mode=ro", uri=True)`；
- 执行前后 `git status --porcelain` 无库文件变更（库文件不在工作树内，且无 `-wal`/`-shm` 增长）；
- 未执行任何 `cw refresh` / `task report` 之外的写操作；未触碰 EPIC `T-1796108999469-6b442af4` 与 D1/D3 卡。
