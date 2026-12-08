# CG-B3 audit 报告

- 任务：`T-1796749122061-92fe4e44`
- 执行身份：`executor-adr-s3` / `executor-adr-s3-inst1`（lease `L-ee798786122fa6ef`，fencing 1）
- 快照：`fb4e594cfa220cf1`
- 日期：2026-12-09

## 1. 步骤与产物

| step | 状态 | 产物 |
| --- | --- | --- |
| precheck | done | `cg-b3-precheck.md`、`cg_b3_probe.py` |
| implement | done | `rust_ext/src/daemon/graph_store/view_api.rs`、`rust_ext/src/daemon/snapshot_state.rs` |
| test | done | `cg-b3-test.md`、`cg_b3_test_probe.py` |
| audit | done | 本文件 + `cg-b3-evidence-manifest.md` |

## 2. 白名单核对

`git status --porcelain` 实况：

```
 M rust_ext/src/daemon/graph_store/view_api.rs
 M rust_ext/src/daemon/snapshot_state.rs
?? .design/architecture-adr-convergence/evidence/cg-b3-precheck.md
?? .design/architecture-adr-convergence/evidence/cg-b3-test.md
?? .design/architecture-adr-convergence/evidence/cg_b3_probe.py
?? .design/architecture-adr-convergence/evidence/cg_b3_test_probe.py
?? deliverables/software-company/adr_epic_audit_evidence_correction_20261207.md   ← 无关，未吸收
?? deliverables/software-company/adr_epic_closure_audit_evidence_20261207.md       ← 无关，未吸收
?? deliverables/software-company/r43_f1_reviewer_evidence_20261207.md              ← 无关，未吸收
```

改动规模：`view_api.rs +701/-15`、`snapshot_state.rs +171`，另新增 4 个证据文件（本文件与
manifest 未计入上表）。**越界文件：无**。

## 3. 实现要点复核（自审清单）

1. **五视图齐备**：`top_callers` / `call_heatmap` / `orphan_symbols` / `deepest_functions` /
   `comment_coverage`（`view_api.rs` CG-B3 节）。
2. **五处接线齐备**：`snapshot_state.rs` 在 `get_top_callers|get_orphan_symbols|get_deepest_functions|`
   `get_comment_coverage|get_call_heatmap` 分支开头 `level_allows([...], Some(ws))` 门控，
   未命中或 `Ok(None)` 一律落回既有 `query_compat` 实现（`find_uncovered_functions` 不在本卡范围，
   走 `_ => None` 不拦截）。
3. **fail-closed 口径**：
   - 无 ready `resolution_scopes` → `Ok(None)`（top_callers/heatmap/orphan）；
   - ready scope 但边集为空 → `Ok(None)`（无法区分「无调用」与「未产出」）；
   - 端点身份（`blob_symbols`/`paths`）缺失 → `Ok(None)`（不静默丢行）；
   - `blob_symbols.depth` 全 < 0 → `Ok(None)`（deepest）；
   - 注释无等价来源 → 恒 `Ok(None)`（comment_coverage，缺口 G-B3-3）。
4. **legacy 口径一致性**：
   - `%filter%` 子串 LIKE 用 DP 复刻（`%`/`_`/`\` 转义 + 仅 ASCII 大小写不敏感），与
     `query_compat_handlers` 的 `module_filter.replace('\\',"\\\\").replace('%',"\\%")` 同构；
   - `top_callers` 计数口径 `COUNT(DISTINCT caller)` / `COUNT(*)`；并列补确定性排序（非语义变更，已注明）；
   - `call_heatmap` **保留 legacy 同文件 join 口径**（`fsv.file_version_id = fv.id` ⇒ 跨文件调用不计入），
     这是 legacy 既有行为，K 侧按 `caller_path_id == callee_path_id` 复刻并注释；
   - `orphan`/`deepest` 用 `BTreeSet` 复刻 `SELECT DISTINCT` + legacy `ORDER BY`。
5. **无新增表、无写操作**：仅读 `paths`/`snapshot_entries`/`overlay_entries`/`blobs`/`blob_parses`/
   `blob_symbols`/`resolution_scopes`/`resolved_edges`；`ready_snapshot_scope_id` 把
   `load_resolved_edges` 的既有 scope 查询收敛为单一入口（行为不变，B1/B2 用例仍全绿）。
6. **代码卫生**：新增区间无 `TODO`/`FIXME`/`println!`/`dbg!`（`git diff | Select-String` 为空）；
   新增区间 `cargo fmt` 零 diff。

## 4. 红线核验

| 红线 | 核验方式 | 结果 |
| --- | --- | --- |
| 零生产库写入 | 两个探针均 `file:...?mode=ro` + `PRAGMA query_only=ON`；未执行 refresh/写 RPC | 通过 |
| EPIC `T-1796108999469-6b442af4` 未触碰 | 无任何 task 写操作指向该树 | 通过 |
| D1/D3 卡未触碰 | git 改动仅白名单 2 源文件 + 证据目录 | 通过 |
| 3 个无关 untracked 未吸收 | 见 §2，未 `git add` | 通过 |
| 回滚 | 纯增量：`git checkout -- <2 源文件>` + 删除 4 个新增证据文件即可 | 成立 |

## 5. 范围外事项处置

| 事项 | 处置 |
| --- | --- |
| 边物化（`resolution_scopes`/`resolved_edges`） | 查询路径内 lazy 物化违反「读不锁」⇒ **G-D1-3 全量重索引卡** |
| `blob_symbols.depth` 计算 | 同批归 G-D1-3 |
| 解析期注释列（`has_comment`/`comment_content`） | **CG-C3 / schema 扩展卡**（G-B3-3） |
| kind 词表差异（legacy `function` vs K `fn`） | 披露为 G-B3-4，随 G-D1-3 核对，不在本卡自改词表 |
| `find_uncovered_functions`（依赖 `coverage_data`） | B3 行未列，不在本卡范围 |
| `file_instance_map` 表在本机 graph.db 缺失 | 与五族无关（五族不读 H 层版本表），仅记录，归 CG-B0 迁移执行侧 |

## 6. 附加观察（不构成阻断）

1. `level_allows` 使用的 5 个命令名（`top_callers`/`orphan`/`deepest`/`coverage`/`heatmap`）当前均未登记
   进 `GRAPH_CAPABLE_COMMANDS`，故生产态门控恒 false、五族稳定走 legacy——与 B1（`callers`）、
   B2（`impact`/`evolution`/`tests`）一致。灰度放量需由后续灰度卡统一登记，避免各卡私改白名单。
2. legacy `handle_get_call_heatmap` 的同文件 join 口径会让跨文件调用整体缺席；本卡按「对拍差异 0」
   复刻而非修正，若后续判定该行为是缺陷，应另开缺陷卡并同时修改两侧。
3. ws=1 当前态 `call_versions` 为 0（全库仅 ws10 有 234 条），故在本仓库上 `top_callers`/`heatmap`
   两侧都为空；orphan/deepest/comment-coverage 才是本轮真正的等价性约束（见 test 证据 §2）。
