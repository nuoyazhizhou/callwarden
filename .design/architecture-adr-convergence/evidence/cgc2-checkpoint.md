# CG-C2 checkpoint：graph.db FTS5 trigram 交付审计（T-1796655777228-095ac9f4 / step 3）

## 交付提交

| 项 | 值 |
| ---- | ---- |
| 代码+证据提交 | `8e4cec496d9d37eef2f46def3cfb276d5aebfaff`（message 含 task_id `T-1796655777228-095ac9f4`） |
| 变更规模 | 6 files changed, 864 insertions(+), 4 deletions(-) |
| 生产文件 | `graph_store/schema.rs`、`services/search.rs`、`daemon_client_handlers.rs` |

## 与卡口径逐条对账

| 卡要求 | 落地 | 证据 |
| ---- | ---- | ---- |
| graph.db 建 FTS5 trigram（external-content，源 blob_symbols，索引 name/local_qualified_name/signature） | `GRAPH_FTS_DDL`：`content='blob_symbols'`, `content_rowid='rowid'`, `tokenize='trigram'`；3 个同步触发器；`graph_fts_state` 一次性 rebuild | `cgc2-fts5.md`、schema 测试 13 绿 |
| CJK 与 <3 字符走 LIKE 回退（build_fts_query 现状抛错如实处理） | `build_fts_query` 语义保留；Err 或 FTS 执行失败 → `LIKE '%q%'` | `graph_search_cjk_and_short_terms_use_like_fallback` |
| Top-N 命中集合与旧库差异 ≤1% | 同语料 300 符号×7 查询聚合差异 ≤1%（单测）；真实库对照全集 8 查询 Top-20 差异 0/110 = 0% | `cgc2-topn-diff.md` |
| 不得在卡内重开方案选项 | 未改口径；trigram 子串增强按决策 3 记录并单测钉住 | `graph_search_trigram_matches_substring_beyond_legacy_tokens` |

## 验证摘要

- `cargo test --lib services::search`：10 passed / 0 failed。
- `cargo test --lib graph_store::schema`：13 passed / 0 failed。
- `cargo test --lib daemon_client_handlers`：26 passed / 0 failed。
- 真实验收：graph.db 副本（不写用户库）建索引后，14,156 个 `kind/depth` 一致的对照符号
  上 8 组查询 Top-20 集合差异 0%。
- 未新增依赖；FTS5/trigram 由 bundled SQLite 3.45 提供（单测实证可创建）。

## 披露 / 遗留

1. **索引成本**：trigram 索引体积/构建时间随符号数线性增长；本卡只实现 schema +
   一次性回填机制，全量迁移成本评估属迁移任务（precheck 已登记风险）。
2. **真实库残差归因**：摄入覆盖（graph 25,205 vs legacy 32,103 符号）、legacy 同符号
   多解析重复行（5,710 键）、legacy `qualified_name` 内嵌绝对路径——均非检索实现差异，
   属 G 组摄入/映射对齐范围。
3. **接线范围**：`query_local_search` 与 `handle_sql_fallback_search_symbols` 已按库
   探测分派；`query.search`（GraphStore 内存检索）在 graph 模式下需要 GraphStore 从
   graph.db 装载的能力，属后续接线任务，不在本卡白名单内。
4. 无 adjacent_defect。

## 状态

executor 侧 4/4 步骤完成，交付待独立 Reviewer 盲审（PASS/BLOCKED）→ Adjudicator 裁决。
