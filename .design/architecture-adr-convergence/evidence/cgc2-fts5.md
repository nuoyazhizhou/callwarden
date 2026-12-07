# CG-C2 implement：graph.db FTS5 trigram 检索落地（T-1796655777228-095ac9f4 / step 1）

## 变更清单

| 文件 | 变更 | 说明 |
| ---- | ---- | ---- |
| `rust_ext/src/daemon/graph_store/schema.rs` | 改 | 新增 `GRAPH_FTS_DDL`（FTS5 trigram 虚表 + 3 个同步触发器 + `graph_fts_state` 回填标记表）、`BLOB_SYMBOLS_FTS_INDEX`、`rebuild_blob_symbols_fts`；`ensure_graph_schema` 接入 DDL 并在**首次**创建时一次性 rebuild（有标记后不重复）；更新 2 个受表清单影响的存量测试并新增 3 个 FTS 测试 |
| `rust_ext/src/daemon/services/search.rs` | 改 | `query_local_search` 检测 `blob_symbols` 走 graph 分支；新增 `query_graph_search`（最新快照 ∪ overlay 可见集、FTS trigram 主路径、CJK/<3 字符 LIKE 回退、`module_path` 派生）；新增 5 个 graph 检索测试（含 300 符号 Top-N 差异度量） |
| `rust_ext/src/daemon/daemon_client_handlers.rs` | 改 | `handle_sql_fallback_search_symbols` 探测到 graph 库（无 `workspaces` 表）时转 `query_graph_search`，避免 graph 模式下 `resolve_workspace_id` 失败 |

## 实现要点（§9 决策 3）

- **索引**：`blob_symbols_fts` 为 FTS5 `external-content`（`content='blob_symbols'`,
  `content_rowid='rowid'`），索引列 `name / local_qualified_name / signature`，
  `tokenize='trigram'`（ASCII 子串 + CJK 滑窗）；不复制正文。
- **同步**：`ai/ad/au` 三个触发器维护索引；`au` 先 `'delete'` 旧值再插新值。
- **存量回填**：`ensure_graph_schema` 以 `graph_fts_state` 标记保证全量 `'rebuild'`
  只执行一次（新库为空时 rebuild 是 no-op，后续写入由触发器接管）。
- **可见集**：每 repo 最新 `snapshots` 的 `snapshot_entries` ∪ `overlay_entries`
  （`blob_id IS NOT NULL`）；经 `blob_parses(status='ok')` 关联符号，`paths` 还原
  `rel_path`；`DISTINCT` 去重。
- **回退**：`build_fts_query` 对 CJK/<3 字符返回 Err（现状语义保留）→
  `name/local_qualified_name LIKE '%q%'`；FTS 执行失败同样回落 LIKE。
- **输出**：列序与 legacy `search_row_to_json` 对齐；`module_path` 由 `rel_path`
  去扩展名、分隔符转点派生；排序 `kind ASC, depth DESC, rel_path, start_line`。

## 测试与构建结果（本步骤实跑）

```
cargo test --lib services::search
test result: ok. 10 passed; 0 failed; 0 ignored

cargo test --lib graph_store::schema
test result: ok. 13 passed; 0 failed; 0 ignored

cargo test --lib daemon_client_handlers
test result: ok. 26 passed; 0 failed; 0 ignored
```

新增覆盖：触发器增删改同步、trigram 子串命中、rebuild 幂等与标记、graph kind 过滤与
稳定排序、CJK/<3 字符 LIKE 回退、overlay 进入可见集、300 符号 × 7 查询的 Top-N 聚合
差异 ≤1%、trigram 子串增强（legacy token 检索 0 命中 vs graph 2 命中）。

## 披露

- FTS5 trigram 索引体积/构建成本随符号数线性增长；本次仅定义与回填机制，全量迁移
  成本评估不属于本卡（precheck 已登记风险）。
- 存量 `symbols_fts`（legacy 单库）不动；本卡只新增 graph.db 侧索引。trigram 子串
  语义是有意增强（决策 3 明示），与 legacy token 精确匹配的差异单独测试并记录。
