# CG-B2 证据清单（task-bound evidence manifest）

- 任务：`T-1796733220237-246c41cc`（[ADR-S3] CG-B2 impact/evolution/tests 三族只读面切 K 层）
- 执行身份：`executor-adr-s3` / `executor-adr-s3-inst1` / `DeepSeek-V4.1-Flash` / `implementer`
- 步骤：precheck `S-1796733220367-2c206ec0` → implement（同 ID 序列 1）→ test `S-1796733220367-2c2150ec` → audit `S-1796733220367-2c219868`
- 日期：2026-12-09

## 1. 交付物

| 文件 | 变更 | 内容 |
| --- | --- | --- |
| `rust_ext/src/daemon/graph_store/view_api.rs` | +904 / −1（1614→2513 行） | CG-B2 切面：`impact_report` + legacy 身份映射（`LegacySymbolRow` / `load_legacy_symbol_index` / `KSymbolRef` / `scan_view_maps` / `map_k_hash_to_legacy`）、`view_test_cases` / `view_tested_functions` / `view_test_stability`、`evolution_defect_correlation`、`parse_window_cutoff`、`local_date_key`、`evolution_churn`；新增 7 个单测 |
| `rust_ext/src/daemon/snapshot_state.rs` | +171（12498 行） | `query_impact_via_graph` / `query_tests_via_graph` / `query_defect_correlation_via_graph` / `query_churn_via_graph`；`query.impact` / `query.tests` / `query.defect_correlation` / `query.churn_analysis` 四处 `level_allows` 接线 |

## 2. 证据文件与哈希（sha256 全文）

| 证据文件 | sha256 |
| --- | --- |
| `.design/architecture-adr-convergence/evidence/cg-b2-precheck.md` | `49c6571df62610e2189df88c36a22459a748ae7d44e1ba307afa4e9846c1d2bf` |
| `.design/architecture-adr-convergence/evidence/cg-b2-test.md` | `c5125226b2a7900a04950449d3907289bce9d1ccb323a07eb7771b58b5b674ad` |
| `.design/architecture-adr-convergence/evidence/cg-b2-audit.md` | `a703b9a690afe2e7362918805f44d928795e4b2e516ebad0a3d19e17b3df4749` |
| `.design/architecture-adr-convergence/evidence/cg_b2_test_probe.py` | `dcde3d5de63c9bd459fbc07f9dd130199a49e397a10339facd9c685bc4dad909` |
| `.design/architecture-adr-convergence/evidence/cg_b2_probe.py` | `588c199f1c22716308d4aec3b7a924a1ed751f283851ceaa9a01159292381e7e` |
| `.design/architecture-adr-convergence/evidence/cg_b2_probe2.py` | `a7890752448c115a2ab57e6c7f07fda304e6ff6314bbe94c7bae850ec1a7d5fa` |
| `.design/architecture-adr-convergence/evidence/cg_b2_probe3.py` | `9f1638b08c6118e77f83c300dd716e129c7e7a5579fa7721083d5cbe577517e3` |
| `.design/architecture-adr-convergence/evidence/cg_b2_probe_lease.py` | `e55d25223e115551eb650cc7101321262410b0baf3d2d707ae234b21f91d1ba7` |
| `.design/architecture-adr-convergence/evidence/cg_b2_b1_events.py` | `674f8b8b359183f1091c0a2acdd783ebb9cee4e51d30f8264f8721bb427f6527` |

## 3. 门禁结果

1. 回归：`cargo test --lib view_api` → 30 passed / 0 failed；
   `cargo test --lib snapshot_state` → 69 passed / 0 failed。
2. 生产只读回落验证：四切面回落判定 4/4 PASS（K `resolved_edges=0`、
   `file_versions=0`、`file_symbol_versions=0`、`test_runs=0`、
   `test_case_relations` 不存在）⇒ 生产态差异 0。
3. 范围：仅白名单两文件 + evidence 目录；未吸收 3 个无关 untracked；
   生产库零写入；新增行无 TODO/FIXME/println!/dbg!。

## 4. 披露（reviewer 复核要点）

a) `view_api.rs` 超单文件行数门禁，拆分方案见 `cg-b2-audit.md` §3；
b) K 层无缺陷知识库，`defects_after_change` / `defect_types` / `findings` 恒空；
c) impact 的 `legacy_conn` 用于身份映射与 `symbol_contents` 取正文（非工作树）；
d) `module_filter` 以 Rust 侧 `legacy_module_path(...).to_lowercase().starts_with`
   近似 legacy SQL `LIKE` 前缀（ASCII 大小写不敏感一致）；
e) K 侧 defect_correlation 不过滤 archived（忠实 legacy 初始 SQL）；
f) churn 仅复刻 legacy fallback，`git_file_changes` 首分支不可复刻；
g) `daemon::impact` 无 0→1 深度钳制（depth=0 ⇒ 单层 total=1，已单测固定）；
h) temp copy 物化边后的全量 RPC 对拍未执行（物化属 G-D1-3 写路径）；
i) 既有失败 `graph_model_migration.rs:629 tolerance` 与本卡无关。
