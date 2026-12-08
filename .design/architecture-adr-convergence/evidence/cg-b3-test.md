# CG-B3 测试证据

- 任务：`T-1796749122061-92fe4e44`
- 执行身份：`executor-adr-s3` / `executor-adr-s3-inst1`（lease `L-ee798786122fa6ef`，fencing 1）
- 快照：`fb4e594cfa220cf1`（`snapshot.publish` generation 3）
- 改动规模：`view_api.rs +701/-15`、`snapshot_state.rs +171`（`git diff --stat`，均在白名单内）
- 日期：2026-12-09

## 1. 焦点单测（合成 fixture，temp store）

命令与结果：

```
cargo test --lib -- view_api snapshot_state
test result: ok. 105 passed; 0 failed; 0 ignored; 0 measured; 2665 filtered out;
```

（B2 基线 99 例，本卡新增 6 例 ⇒ 105。）

新增用例与断言要点：

| 用例 | 断言 |
| --- | --- |
| `b3_like_matcher_matches_sqlite_semantics` | `%filter%` 子串、ASCII 大小写不敏感、非 ASCII 精确、filter 含 `%`/`\` 按字面量、filter 含 `_` 保留通配（结尾无字符时不匹配） |
| `b3_top_callers_aggregates_ready_scope_edges` | 复用 `fixture_with_edges`（ready scope 2 条边）：`lib.callee` → `caller_count=2`/`call_count=2`，仅 1 行；`module_filter="zzz"` → 空数组（ready scope 已证明物化完成，不退化为 None） |
| `b3_call_heatmap_keeps_legacy_same_file_scope` | module 分组仅 `lib`（跨文件 `other.second → lib.callee` 按 legacy 同文件 join 口径不计入）：`total_calls=1`/`unique_callers=1`/`unique_callees=1`；file 分组 group=`lib.rs`；`group_by="weird"` → `None` 回落 |
| `b3_orphan_symbols_excludes_called_set` | 孤儿 = `lib.caller`、`other.second`（`lib.callee` 被调排除），排序 `(module_path, qualified_name)`；`module_filter="other"` 只剩 1 行 |
| `b3_deepest_functions_requires_materialized_depth` | depth 全 -1 → `None`；`UPDATE blob_symbols SET depth` 物化后按 `depth DESC, qn ASC` 返回 `lib.callee(3)`、`other.second(1)` |
| `b3_five_facets_fall_back_without_ready_scope` | 无 `resolution_scopes` 时 top_callers / heatmap / orphan / deepest 全 `None`（**orphan 不得把全部符号误判为孤儿**）；`comment_coverage()` 恒 `None`（缺口 G-B3-3） |

## 2. 生产只读探针（对拍差异 0 的构造性证明）

脚本：`.design/architecture-adr-convergence/evidence/cg_b3_test_probe.py`（全部 `file:...?mode=ro` + `PRAGMA query_only=ON`）

实测输出（摘要）：

| 项 | 值 |
| --- | --- |
| `k_ready_scopes` | `[]`（无任何 ready 解析 scope） |
| `k_resolved_edges` | 0 |
| `k_max_symbol_depth` / `k_symbol_depth_ge0` | -1 / 0 |
| `k_comments` | 0 |
| `legacy_current_file_versions`（ws=1, is_current） | 1265 |
| `legacy_current_calls`（ws=1, is_current, callee≠''） | 0 |
| `legacy_top_callers_rows` | 0 |
| `legacy_heatmap_groups` | 0 |
| `legacy_orphan_fn_rows` | **17203** |
| `legacy_deepest_fn_rows` | **83** |
| `legacy_comment_coverage_total / commented` | **22078 / 0** |
| `decisions` | 五族全部 `fallback` |
| `verdict` | **PASS** |

结论：legacy 侧 orphan(17203 行) / deepest(83 行) / comment-coverage(22078 符号) 均**非空**，
而 K 层无 ready scope、depth 全 -1、无注释列 ⇒ 若 K 原生返回空集必然与 legacy 不等价。
本卡实现统一 `Ok(None)` 回落 ⇒ **生产态实际返回 legacy 结果，对拍差异 0（构造性保证）**。

补充披露：ws=1 的 `legacy_top_callers_rows`/`legacy_heatmap_groups` 本身为 0
（该 workspace 当前态 `call_versions` 为 0，全库 current 调用边仅 ws10 有 234 条）；
即便 legacy 为空，K 侧仍按 fail-closed 回落（无法区分「确实无调用」与「未物化」）。

## 3. 未覆盖项与归属

| 未覆盖 | 原因 | 归属 |
| --- | --- | --- |
| 真实边物化后的 K↔legacy 逐行对拍 | 查询路径内 lazy 物化违反「读不锁」，`resolution_scopes`/`resolved_edges` 需由重索引任务物化 | **G-D1-3 全量重索引卡** |
| comment-coverage K 原生口径 | K 无解析期注释列 | **CG-C3 / schema 扩展卡**（G-B3-3） |
| kind 词表差异（legacy `function` vs K `fn`） | 词表映射需随 G-D1-3 核对 | G-D1-3（已披露 G-B3-4） |
| `find_uncovered_functions` | 依赖 `coverage_data`（legacy 亦 0 行） | 不在本卡范围（B3 行未列） |

## 4. 静态检查

- `cargo check --lib`：通过（0 error；既有 warning 与本卡无关）；
- `cargo fmt -- --check`：新增区间（view_api L1590-2200、snapshot_state L4370-4420 与 helper 段）**零 diff**，
  存量偏差位于更早已提交区域（与 B2 audit 结论一致，不属本卡）。
