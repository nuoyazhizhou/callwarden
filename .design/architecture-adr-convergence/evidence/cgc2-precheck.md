# CG-C2 precheck：graph.db FTS5 trigram 检索（T-1796655777228-095ac9f4 / step 0）

## 口径来源（不得在卡内重开）

`.design/architecture-adr-convergence/codegraph-cutover-plan.md` §9 决策 3：
graph.db 建 **FTS5 trigram**（external-content，源表 `blob_symbols`，索引
`name` / `local_qualified_name` / `signature`）；CJK 与 <3 字符查询走 **LIKE 回退**
（`build_fts_query` 现状对中文抛错，需如实处理）；验收 = `cw search` Top-N 命中集合
与旧库差异 ≤1%。

## 现状勘察

| 位置 | 现状 | 差距 |
| ---- | ---- | ---- |
| `rust_ext/src/daemon/services/search.rs:10` `query_local_search` | 仅 legacy：`symbols_fts MATCH`，失败回落 `symbols.name/qualified_name LIKE` | 无 graph.db 分支；`symbols`/`symbols_fts` 在 graph.db 不存在 |
| `services/search.rs:142` `build_fts_query` | 只保留 ASCII 字母数字/下划线且长度 ≥3 的 token；中文/短词返回 Err → LIKE 回退 | 行为需保留（CJK 由 LIKE 承接），不得改成写死的中文分词 |
| `daemon/daemon_client_handlers.rs:487` `handle_sql_fallback_search_symbols` | 同样只查 legacy `symbols_fts` + `symbols` | graph.db 下应转向 FTS5 trigram |
| `daemon/graph_store/schema.rs` | K 层 12 表（`blob_symbols` 为普通 rowid 表，复合主键 `(parse_id, local_id)`，非 WITHOUT ROWID） | 无 FTS5 虚表与同步触发器 |
| 真实 `~/.callwarden/graph.db` | `blob_symbols` 25,149 行；`snapshots/paths/snapshot_entries/blob_parses/overlay_entries` 均存在 | 可用于结构核验（只读抽样） |

## 实现设计（冻结）

1. **schema（`graph_store/schema.rs`）**
   ```sql
   CREATE VIRTUAL TABLE IF NOT EXISTS blob_symbols_fts USING fts5(
       name, local_qualified_name, signature,
       content='blob_symbols', content_rowid='rowid', tokenize='trigram'
   );
   ```
   + `AFTER INSERT/UPDATE/DELETE ON blob_symbols` 三个同步触发器（external-content
   的 `'delete'` 命令写回旧值）+ `rebuild_blob_symbols_fts(conn)`：`INSERT INTO
   blob_symbols_fts(blob_symbols_fts) VALUES('rebuild')`，用于存量库一次性回填。
2. **检索（`services/search.rs`）** 新增 `query_graph_search`：
   - 可见集 = 每 repo 最新 `snapshots` 的 `snapshot_entries` ∪ `overlay_entries`
     （`blob_id IS NOT NULL`），经 `blob_parses(status='ok')` 关联 `blob_symbols`，
     经 `paths` 取 `rel_path`；`DISTINCT` 去重（同一 blob 多 parse）。
   - 有有效 token（`build_fts_query` Ok）→ `blob_symbols_fts MATCH`；
     Err（CJK/<3）→ `name/local_qualified_name LIKE '%q%'` 回退。
   - 输出字段与 legacy 对齐（`qualified_name/module_path/start_line/end_line/depth/
     name/kind/signature/has_comment/file_path`），排序 `kind, depth DESC, rel_path,
     start_line`（与 legacy 同序）。
3. **接线**：`query_local_search` 检测到 `blob_symbols` 即走 graph 分支；
   `handle_sql_fallback_search_symbols` 同样先探测（graph.db 无 `workspaces` 表，
   因此 graph 分支不解析 workspace_id）。

## 验收与测试计划

1. **同步性**：insert/update/delete `blob_symbols` 后 FTS 匹配结果同步变化；
   `rebuild` 后结果不变。
2. **Top-N 差异 ≤1%**：同一 fixture 分别建 legacy（`symbols`+`symbols_fts`）与 graph
   （K 表+FTS）两库，对多组查询词比较 Top-N 的
   `(file_path, qualified_name, start_line)` 集合，差异比例 ≤ 1%。
3. **CJK/<3 回退**：中文查询与 `id` 这类 2 字符查询走 LIKE 并命中，不因
   `build_fts_query` Err 返回空。
4. `cargo test --lib` 相关模块全绿；`cargo check --lib` 通过。

## 风险

- trigram 索引体积/构建时间随符号数线性增长（真实 graph.db 25k 行量级可控；全量库需
  在迁移任务中评估，不属于本卡验收范围）。
- `overlay_entries` 多 workspace 共存时可能重复：用 `DISTINCT` 去重；per-workspace
  库是主线部署形态。
- FTS5/trigram 依赖 bundled SQLite（3.45.0，libsqlite3-sys bundled 默认启用 FTS5，
  trigram 自 3.34 起内建）；实现后以单测实证可创建。
