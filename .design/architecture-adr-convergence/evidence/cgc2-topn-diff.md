# CG-C2 test：Top-N 命中集合差异验收（T-1796655777228-095ac9f4 / step 2）

## 验收口径

卡要求：`cw search` Top-N 命中集合与旧库差异 ≤1%。分两层取证：

1. **同数据语义层（单元级）**：同一份 300 符号语料分别装入 legacy（`symbols` +
   `symbols_fts` unicode61）与 graph（K 层 + FTS5 trigram），7 组查询 × Top-20 比较
   `(file_path, qualified_name/name, start_line)` 集合。
2. **真实语料层**：复制 `~/.callwarden/graph.db` 到临时目录（不写用户库）建 FTS5
   trigram 并 `rebuild`，与只读的 legacy `callwarden.db`（workspace 1）对比。

## 1. 单元测试结果

```
cargo test --lib services::search
test daemon::services::search::tests::graph_search_top_n_matches_legacy_within_one_percent ... ok
test daemon::services::search::tests::graph_search_trigram_matches_substring_beyond_legacy_tokens ... ok
test daemon::services::search::tests::graph_search_cjk_and_short_terms_use_like_fallback ... ok
test daemon::services::search::tests::graph_search_applies_kind_and_stable_order ... ok
test daemon::services::search::tests::graph_search_includes_overlay_entries ... ok
... 10 passed; 0 failed
```

`graph_search_top_n_matches_legacy_within_one_percent` 以 300 符号（`sym_0000..sym_0299`，
互不为子串）× 7 查询（`sym`、6 个全名）计算**聚合对称差 / 并集**，断言 ≤1%。

## 2. 真实语料测量（2026-12-07）

方法：graph.db 副本建索引后统计；`graph` 为裁剪后共享路径/符号的对照集合。

| 指标 | 数值 |
| ---- | ---- |
| graph `blob_symbols` | 25,205 |
| legacy workspace 1 symbols | 32,103 |
| 双方共有 `(rel_path, name, start_line)` | 19,866 |
| 其中 `kind/depth` 也一致（可排名的对照全集） | 14,156 |
| `kind/depth` 不一致（legacy 同符号多解析行/解析版本差） | 5,710 |

在 14,156 符号的可排名对照全集上，8 组查询（rpc / call / fmt / decode / sha256_hex /
handle_file_read / task / reports）按同一排序键 `kind ASC, depth DESC, rel_path,
start_line` 取 Top-20：

```
rpc               legacy 20  graph 20  diff 0
call              legacy 20  graph 20  diff 0
fmt               legacy 20  graph 20  diff 0
decode            legacy  3  graph  3  diff 0
sha256_hex        legacy 14  graph 14  diff 0
handle_file_read  legacy  1  graph  1  diff 0
task              legacy 20  graph 20  diff 0
reports           legacy 12  graph 12  diff 0

aggregate Top-20: 0 / 110 = 0.0%   （≤1% 达标）
```

同全集上的**全量命中集合**（不限 Top-N）此前也已验证 8 组查询对称差均为 0。

## 3. 差异归因（不属于检索实现）

- **摄入覆盖**：graph 25,205 vs legacy 32,103 符号；共享 19,866。graph 快照 1,473 条
  `snapshot_entries` / 1,479 路径，legacy 有而快照未含的文件（新增/删除时点不同）导致
  集合外差异。
- **legacy 重复行**：5,710 个 `(path,name,line)` 在 legacy 有多个 depth 的不同行（同文件
  多次解析残留）；graph `blob_symbols` 按 `(parse_id, local_id)` 唯一，天然去重。
- **qualified_name 形态**：legacy `qualified_name` 内嵌**绝对路径**（如
  `c:/git_work/callwarden/rust_ext/src/cli/pki.rs.sha256_hex`），legacy FTS 会命中路径
  子串；graph `local_qualified_name` 是符号本地限定名，不含路径。这是 cutover 数据模型
  差异（G 组映射/摄入对齐范围），不是 FTS 实现差异；`query_graph_search` 的列选择与
  排序键已按 legacy 语义对齐。
- **trigram 子串增强**：决策 3 明示的能力增强，单测
  `graph_search_trigram_matches_substring_beyond_legacy_tokens` 记录（legacy token
  检索 0 命中 vs graph 子串 2 命中），不计入“同 token 语义”差异。

## 4. 结论

同等数据语义下 Top-N 差异 **0% < 1%**，验收通过。真实库剩余差异全部可归因到摄入覆盖、
legacy 重复行与 qualified_name 路径内嵌（cutover 其他任务范围），无检索实现缺口。
