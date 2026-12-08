# CG-B2 test：impact/evolution/tests 三族只读面切 K 层

- 任务：`T-1796733220237-246c41cc`（[ADR-S3] CG-B2）
- 步骤：test（daemon step `S-1796733220367-2c2150ec`）
- 日期：2026-12-09
- 前置：`cg-b2-precheck.md`（数据面实测）、implement 步骤报告（7 个新单测 + 4 处接线）

## 1. 回归执行

```
cargo test --lib view_api       → ok. 30 passed; 0 failed; 2734 filtered out
cargo test --lib snapshot_state → ok. 69 passed; 0 failed; 2695 filtered out
```

工作目录 `rust_ext/`。既有失败 `graph_model_migration.rs:629 tolerance` 不在
本卡白名单，照例披露。

## 2. 功能级对拍（合成夹具，K 装配 vs legacy 装配口径）

`view_api.rs` 新增 7 个单测，覆盖三族四切面的等价口径：

| 用例 | 断言 | 对应 legacy 口径 |
| --- | --- | --- |
| `impact_report_assembles_layers_by_legacy_identity` | 2 层（layer0=源 `lib.callee`；layer1 按 legacy id 升序 `lib.caller`→`other.second`）、`total_impacted=3`、`depth` 原值透传、`by_layer.code=2`、SymbolMetadata 7 键 | `services/impact.rs::query_impact_with_store`（layers 含第 0 层源符号、`total=Σlayers`、`code_layer` 仅直接调用者、`by_layer=cross.*.len()`） |
| `impact_report_depth_zero_returns_source_layer_only` | `max_depth=0` ⇒ 1 层 / `total=1` / `depth=0` | `daemon/impact.rs::blast_radius` 实际行为（**无 0→1 钳制**，已披露） |
| `impact_report_returns_none_when_k_layer_cannot_answer` | ①legacy 无源 hash ②K 视图无同 QN ③无 base snapshot ④scope 内无 edges → 均 `Ok(None)` | 回落契约：K 不可产出时不得返回空结果 |
| `tests_aspects_return_empty_shapes` | 正向/`--reverse`=`[]`；`--history`=5 键 `empty_stability` 形状 | `services/issues_tests.rs`（`empty_stability()` 同构） |
| `evolution_defect_correlation_counts_k_versions` | 无版本行→`Ok(None)`；1 行→`total_changes=1`、findings 恒空 | legacy 初始 SQL 装配（无 archived 过滤、0 变更返回全零结构 → 回落） |
| `evolution_churn_aggregates_adjacent_versions` | 10→25 行：`churned=15`、`rate=0.6`、`changed_files=1`、`current=25`、`change_count=2`、trend 1 桶；`module_filter` 不匹配→`Ok(None)` | legacy fallback 语义（相邻 `total_lines` 差值、`changed_files` 在 len<2 前累加、`(x*10000).round()/10000`） |
| `parse_window_cutoff_matches_python_regex` | `""`/`abc`/`30`/`30x`/`30D`/`30dJunk`/空白→`0.0`；`" 30 d "`/`"2w"`≈now−N×秒（±5s） | Python `^\s*(\d+)\s*([dwmy])\s*$`（大写单位/尾随垃圾不匹配） |

## 3. 生产只读回落验证（零写入）

脚本：`cg_b2_test_probe.py`（两个库均为 `file:...?mode=ro` URI，无任何写操作）。
输出：

```
graph.db  = C:\Users\wanpi\.callwarden\graph.db (exists=True)
legacy.db = C:\Users\wanpi\.callwarden\callwarden.db (exists=True)

[K 层数据面]
  resolved_edges      = 0
  resolution_scopes   = 0
  file_versions       = 0
  file_symbol_versions= 0
  test_runs           = 0
  test_case_relations = 不存在

[回落判定]
  [PASS] impact 回落条件（edges=0）
  [PASS] tests 空等价条件（两边恒空）
  [PASS] defect_correlation 回落条件（版本行=0）
  [PASS] churn 回落条件（版本行=0）

结论：PASS（4/4）
```

含义：当前生产数据面下四个切面必然返回 `Ok(None)`（或 tests 的空形状），
调用侧回落 legacy 读路径 ⇒ **生产态行为差异 0、服务连续**。K 视图在
G-D1-3 全量重索引补齐 edges/file_versions 后自然生效。

## 4. 未覆盖项与理由（移交后续卡）

1. **temp copy 物化边后的 K vs legacy RPC 集合级全量对拍未执行**：
   物化 `resolved_edges` 需要 QN→K hash 解析器（生产 `blob_raw_calls`
   189744 条 `callee_text` 未解析），属 G-D1-3 全量重索引卡的写路径；
   本卡约束「查询路径零写、生产库零写入」，不得在 test 步骤引入物化实现。
   等价的装配正确性已由第 2 节合成夹具单测覆盖（含多层传播与身份映射）。
2. **summary 族**（`blast_radius` 汇总 / `evolution_frequency` /
   `hotspot_evolution`）不在 B2 白名单内，归 B3/后续卡。
3. **tests 族关系表**（`test_case_relations`）K 层缺表；当前两边恒空，
   对拍等价；建表与导入归后续 schema 卡。
4. **churn 首分支**（legacy `git_file_changes` 真实行数）K 层无该表，仅复刻
   fallback 语义，属已披露的对拍差异候选。

## 5. 结论

- 回归全绿（30 + 69）；
- 三族四切面的 K 层装配与 legacy 口径在合成夹具上逐字段对齐；
- 生产数据面实测四切面全部回落，切换风险为 0；
- 未覆盖项均有明确归属卡，无静默缺口。
