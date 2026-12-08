# CG-B2 audit：executor 自审

- 任务：`T-1796733220237-246c41cc`（[ADR-S3] CG-B2）
- 步骤：audit（daemon step `S-1796733220367-2c219868`）
- 日期：2026-12-09
- 审计对象：白名单内两文件 diff（`git diff --stat`：view_api.rs +904/−1，snapshot_state.rs +171）

## 1. 范围合规

| 检查项 | 结果 |
| --- | --- |
| 变更文件 ⊆ 白名单（view_api.rs / snapshot_state.rs / evidence 目录） | PASS |
| 生产库写入 | 无（探针 `mode=ro`；查询路径零写） |
| 未吸收无关 untracked（`deliverables/software-company/*.md` 三件） | PASS（未 add） |
| 未触碰 EPIC `T-1796108999469-6b442af4`、D1/D3 卡 | PASS |
| 新增行含 TODO/FIXME/println!/dbg! | 无 |
| 既有 handler 语义被改写 | 无：仅在 4 处 handler 开头插入 level_allows 切面，`Ok(None)` 原路回落 |

## 2. 代码审计要点

1. **切面权威模式一致（对齐 B1）**：4 个 `*_via_graph` 全部经
   `open_graph_view_for_query` 门控（ACL → client_view_root → graph.db →
   最新 snapshot → BlobStore），任何 `Err` 转 `Ok(None)`，不把 K 层故障
   升级为 RPC 错误。
2. **impact 身份映射 fail-closed**：K hash → `(rel_path, name)` → legacy 行，
   任一跳缺失 `Err` → 切面 `Ok(None)` 回落；不静默丢符号。
3. **输出形状以代码为权威**：`services/impact.rs` 实际为
   `{source_symbol, source_hash, depth, layers, total_impacted, by_layer}`，
   与 precheck 文档早期草稿的键名（`symbol_id`/`reached_depth`/`total_affected`/
   `cross_layer_impact`）不一致，实现按代码装配（已披露）。
4. **深拷贝/移动**：`json!` 内 place 表达式统一先 `clone()` 到局部变量
   （`by_file` 的 `file_instance_id`、`rel_path` 等），无 move-out 风险。
5. **只读性**：`impact_report`/`evolution_*` 仅在 `store.conn()` 上执行
   SELECT；无 INSERT/UPDATE/物化。

## 3. 门禁与披露

1. **单文件行数门禁**：`view_api.rs` 1614→2513 行，`snapshot_state.rs`
   12498 行（本卡 +171）。**拆分方案**（提交后续卡执行，本卡不扩范围）：
   - `view_api.rs` 按族拆为 `view_impact.rs`（LegacySymbolRow /
     load_legacy_symbol_index / scan_view_maps / map_k_hash_to_legacy /
     impact_report）与 `view_evolution.rs`（defect_correlation /
     parse_window_cutoff / local_date_key / evolution_churn）+
     `view_tests.rs`（三模式空形状），`view_api.rs` 保留 view_files /
     file_symbols / raw_calls / symbol_detail / symbol_callers；
   - `snapshot_state.rs` 拆分已有独立跟踪（冷加载解耦 G-D3-1 卡），本卡不新增。
2. **rustfmt**：本卡新增区域已对齐（`cargo fmt -- --check` 复查仅余既有非本卡
   区域差异，如 B1 测试块与 benches）。
3. **既有失败**：`graph_model_migration.rs:629 tolerance` 与本卡无关，照例披露。

## 4. 结论

- 变更严格限定在白名单与冻结设计内；
- 回落契约、输出同形、只读约束均满足；
- 无阻塞项；交 Reviewer 独立复核（预期 4 verdict，blind_first_pass）。
