# CG-B3 证据清单（task-bound evidence manifest）

- 任务：`T-1796749122061-92fe4e44`（[ADR-S3] CG-B3 orphan/heatmap/comment-coverage/top-callers/deepest 切 K 层）
- 执行身份：`executor-adr-s3` / `executor-adr-s3-inst1`（lease `L-ee798786122fa6ef`，fencing 1）
- 快照：`fb4e594cfa220cf1`（`snapshot.publish` generation 3）
- 依据：`codegraph-cutover-plan.md` §5 B3 行（验收「对拍差异 0」）
- 日期：2026-12-09

## 证据文件（sha256 为落盘实算值，2026-12-09）

| 路径 | sha256 | 说明 |
| --- | --- | --- |
| `.design/architecture-adr-convergence/evidence/cg-b3-precheck.md` | `cad0cf92d7673fe7b51c3962601471a268506e88bc69e703a7df2b2cc0fbad5d` | precheck：legacy 五族 SQL 依赖 + K/legacy 数据面实测 + 逐族回落判定 + 缺口登记 |
| `.design/architecture-adr-convergence/evidence/cg-b3-test.md` | `015ba63e28bf83a15ef7fc78d43042c228231034bcc376fd7fb4a4f4a0634d91` | test：6 个新单测断言要点 + 105 passed + 生产只读探针五族回落 PASS |
| `.design/architecture-adr-convergence/evidence/cg-b3-audit.md` | `cfda1c5390a23121f2e205c9a1846dd40a5cd031002647c3388fed2f21a44927` | audit：白名单/口径复核/红线/回滚/范围外处置 |
| `.design/architecture-adr-convergence/evidence/cg_b3_probe.py` | `0c34fc063692e1eb565647b2ffcf67a77f25588f893ce749c5c7b8344921fb2e` | precheck 只读探针（`mode=ro`） |
| `.design/architecture-adr-convergence/evidence/cg_b3_test_probe.py` | `4aa0e76c55c8f5451233edbf5acd2b791107fbee3e2937f7f8bde83c52335c64` | 五族回落验证探针（`mode=ro` + `query_only=ON`） |
| `rust_ext/src/daemon/graph_store/view_api.rs` | `cc85db11d00216b3c1980f56a6ac729ac4c2d6ca6e273d5ac49100c185926a6c` | 五视图 + LIKE 复刻 + ready scope 收敛 + 6 个单测 |
| `rust_ext/src/daemon/snapshot_state.rs` | `e3637d1be34fccb3ac85204541b1891fd9eeadd638373c4c341d6b46434a2629` | 5 个 `*_via_graph` helper + 5 处 `level_allows` 接线 |

## 交付摘要

1. `view_api.rs`（+701/-15）：`top_callers` / `call_heatmap` / `orphan_symbols` /
   `deepest_functions` / `comment_coverage`；不可等价产出统一 `Ok(None)`；
   `call_heatmap` 保留 legacy 同文件 join 口径；`orphan`/`deepest` 以 `BTreeSet` 复刻 DISTINCT + legacy 排序；
   `ready_snapshot_scope_id` 收敛 B1/B2 既有 scope 查询为单一入口（行为不变）。
2. `snapshot_state.rs`（+171）：5 个切面 helper（复用 `open_graph_view_for_query`，`Err` → `Ok(None)`）
   + 5 处 `level_allows` 门控，未命中或 `Ok(None)` 落回既有 `query_compat` 实现。
3. 对拍差异 0 的构造性证明：生产态 `k_ready_scopes=[]` / `k_resolved_edges=0` /
   `k_symbol_depth_ge0=0` / `k_comments=0`，而 legacy ws1 的 orphan=17203 行、deepest=83 行、
   comment-coverage=22078 符号（均非空）⇒ 五族全部回落，实际输出即 legacy 输出。

## 复现命令

```
cargo check --lib
cargo test --lib -- view_api snapshot_state          # 105 passed / 0 failed
python .design/architecture-adr-convergence/evidence/cg_b3_probe.py
python .design/architecture-adr-convergence/evidence/cg_b3_test_probe.py   # verdict=PASS
cargo fmt -- --check                                 # 本卡新增区间零 diff
```
