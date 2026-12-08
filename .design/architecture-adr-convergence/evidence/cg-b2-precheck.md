# CG-B2 precheck：impact/evolution/tests 三族只读面切 K 层

- 任务：`T-1796733220237-246c41cc`（[ADR-S3] CG-B2 impact/evolution/tests 三族只读面切 K 层）
- 日期：2026-12-08
- 依据：cutover-plan §5 B2 行（验收：对拍差异 0；blast radius 集合级完全一致）、
  L145-146（B2 依赖 G1，G1 已由 CG-B0 closed 满足）、§9 决策 5（灰度顺序
  symbol/file → callers/callees → impact/evolution/tests → search/stats）。

## 1. 现状与切面定位

| RPC | 旧路径 | 目标 |
| --- | --- | --- |
| `query.impact`（`cw impact`） | `snapshot_state.rs::handle_query_impact` → `services/impact.rs::query_impact_with_store`（legacy CSR `blast_radius_ids_rust` + legacy 表元数据 + `cross_layer_impact_core`） | K 层 `view_api` impact 视图（BFS 复用 `daemon/impact.rs::blast_radius`） |
| `query.tests`（`cw tests` 三 mode） | `snapshot_state.rs::handle_query_tests` → `services/issues_tests.rs::query_local_test_cases/tested_functions/stability`（`test_case_relations` + `test_runs`） | K 层 tests 视图（读 `test_runs`） |
| `query.evolution --defects`（`cw evolution`） | `snapshot_state.rs::handle_query_defect_correlation` → `query_local_defect_correlation`（Python `db_evolution.py` 复刻：file_versions 变更点 + semgrep_findings + defect_fixes） | K 层 evolution 视图（读 `file_versions`+`defect_fixes`） |
| `query.churn` | `snapshot_state.rs::handle_query_churn_analysis` → `query_local_churn_analysis`（file_versions 按文件聚合） | 同上 evolution 视图 |

白名单偏离计划示例（`daemon/*impact*`、`cli/issues_tests.rs`）的理由：CLI
issues_tests 逻辑已迁移至 `services/issues_tests.rs`，impact 在
`services/impact.rs`，而两族的 K 层读路径与 B1 同构（`view_api.rs` 视图 +
`snapshot_state.rs` 切面），计划表白名单列标注为「示例」。

## 2. 生产数据面实测（precheck 核心结论）

只读 URI 抽样 `~/.callwarden/graph.db`（K 层）与 `~/.callwarden/callwarden.db`
（legacy），探测脚本 `cg_b2_probe.py` / `cg_b2_probe2.py` / `cg_b2_probe3.py`：

| 数据面 | K 层 | legacy |
| --- | --- | --- |
| resolved_edges / resolution_scopes | **0 / 0** | calls=2574465（cross_file=414205） |
| file_versions / file_symbol_versions | **0 / 0** | 41944（is_current=41929）/ 有数据 |
| call_versions / comments | **0 / 0** | 234 / 0 |
| test_runs / test_case_relations | **0 / 表不存在** | 0 / 0 |
| defect_fixes / defect_patterns / semgrep_findings | **0 / 0 / 表不存在** | 0 / 0 / 0 |
| blob_raw_calls | 189744（callee_text 为名字，未解析） | — |
| symbols（ws1 active） | blob_symbols=25166 | 38906 |

**结论**：

1. **tests 族两边恒空**：legacy `test_case_relations=0`+`test_runs=0` →
   `cw tests` 三 mode 生产输出恒空；K 层 `test_runs=0` 且
   `test_case_relations` 表不存在 → K 视图读空，与 legacy 空对拍等价。
2. **evolution 族仅 file_versions 有数据**（legacy 41944 行）：K 层
   `file_versions=0` → K 视图无数据可读，必须 `Ok(None)` 回落 legacy
   （服务连续，行为不变）；K 视图代码在重索引补数后生效。
3. **impact 族 legacy 有真数据**（calls 257 万）：K 层
   `resolved_edges=0` → K BFS 生产必然空结果。若直接切换会造成回归
   （legacy 有影响半径、K 层空）→ K 边为空时 `Ok(None)` 回落 legacy；
   对拍在 **temp copy 上物化边后**做集合级比较（证明 K BFS 正确性），
   生产态不切换。
4. **哈希空间不兼容**：K `symbol_hash`=64-hex sha256 vs legacy 16-hex
   （probe3 实测，归 CG-C3）。K 视图必须以 QN（B1 冻结口径）为解析键，
   输出映射回 legacy 兼容身份。
5. **K 侧 BFS 已存在但休眠**：`daemon/impact.rs::blast_radius(conn,
   scope_id, source_hash, max_depth, include_name_only)` — BFS 遍历
   `resolved_edges`（confidence 默认 exact/import_resolved，U-09 name_only
   默认排除），返回 `BlastRadiusReport{layers, total_impacted}`；生产无
   scope（resolution_scopes=0）故休眠。
6. **读不锁写才锁**：查询路径内 lazy 物化 `resolved_edges` 会违反只读
   命令不写原则 → 边物化生产接线归 G-D1-3 全量重索引卡（refresh/reindex
   路径），本卡查询路径零写。

## 3. 设计决策

1. **view_api.rs 新增**（纯只读，不改现有视图）：
   - `impact_blast_radius(store, ws, base, scope, source_hash, max_depth,
     include_name_only)`：定位 canonical snapshot scope（同 B1 边读口径）→
     复用 `daemon::impact::blast_radius` → 结果按 K hash 反查
     `blob_symbols`（rel_path/name 经 blob_parses→blobs→snapshot/overlay→paths）
     映射为 legacy 兼容行；源符号经 legacy hash→legacy 行→QN（B1 口径）→
     K 视图解析→K hash。K 无边/无 scope 时返回空标记，由切面决定回落。
   - `test_cases / tested_functions / test_stability`：读 `test_runs`
     （`test_case_relations` 表缺失时按空处理，与 legacy 空等价）。
   - `file_version_history / defect_correlation`：读 `file_versions` +
     `defect_fixes`；K `file_versions=0` 时返回空标记 → 切面 `Ok(None)`
     回落 legacy。
2. **snapshot_state.rs 切面**（照 B1 权威模式）：新增
   `query_impact_via_graph` / `query_tests_via_graph` /
   `query_evolution_via_graph`（ACL → client_view_root →
   `graph_db_path_for_query` → 最新 snapshot → view_api 新函数，任何失败
   `Ok(None)` 回落）；`handle_query_impact` / `handle_query_tests` /
   `handle_query_defect_correlation` / `handle_query_churn_analysis` 开头
   `level_allows(&["impact","evolution","tests"], Some(ws_id))` 命中走 K
   切面，`Ok(Some(v))` 返回、`Ok(None)` 回落。生产默认 legacy。
3. **impact 输出同形**：对齐 `query_impact_with_store` 输出形状
   （source_symbol/symbol_id/reached_depth/total_affected/layers/
   cross_layer_impact）；layers 每符号映射 `rel_path+name → legacy
   symbol_id`（确定性 min id）；cross_layer 复用
   `cross_layer_impact_core`（内容从工作树按 rel_path+start_line..end_line
   读，只读）。
4. **对拍方法**：temp copy 生产 graph.db（只读源，复制到 Temp）→ 物化
   canonical snapshot scope + resolved_edges（scope_resolver 或冻结口径
   直插）→ K RPC vs legacy RPC 集合级比较（源符号抽样 + 全量层展开），
   只读 URI；生产库零写入。

## 4. 验收口径

1. **单测**（view_api tests，temp store 合成图）：impact BFS 多层传播 /
   confidence 过滤 / 未知源空结构 / 输出 legacy 身份映射；tests 三 mode
   空表读；evolution file_versions 空标记。
2. **数据面对拍**（temp copy 物化边）：K vs legacy blast radius 集合级
   一致（差异 0）；tests 两边空等价；evolution K 空回落 legacy 输出一致。
3. **缺口披露**：生产 impact/tests/evolution K 层空（边/表/数据缺口，
   回落 legacy 服务连续）；summary 族（blast_radius 汇总/
   evolution_frequency/hotspot_evolution）排除归 B3/后续卡；边物化归
   G-D1-3；abs_path 类已披露差异沿 B1。
4. **回归**：`cargo test --lib -- view_api` + `cargo test --lib --
   snapshot_state` 全绿；既有失败（graph_model_migration tolerance）不在
   本卡白名单，照例披露。

## 5. 白名单

- `rust_ext/src/daemon/graph_store/view_api.rs`（新增 impact/tests/evolution
  视图 + 测试）
- `rust_ext/src/daemon/snapshot_state.rs`（新增三个切面 + 4 处 level_allows
  接线）
- `.design/architecture-adr-convergence/evidence/`（本 precheck + 探测/对拍
  脚本证据）

禁改：EPIC `T-1796108999469-6b442af4` 相关、D1/D3 卡、任何生产库写入。
