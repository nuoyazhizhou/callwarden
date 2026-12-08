# CG-B1 precheck：版本化符号/调用查询改 (path_id, snapshot) 起点

- 任务：`[ADR-S3] CG-B1 版本化符号/调用查询改 (path_id, snapshot) 起点`
- 日期：2026-12-08
- 依据：cutover-plan §5 B1 行（`对拍：cw symbol/cw callers 版本化路径差异 0`）、
  cgd1-precheck §3（B 组 4 缺口定位）、决策 5（灰度顺序 symbol/file → callers/callees）。

## 1. 现状与切面定位

| RPC | 旧路径 | 目标 |
| --- | --- | --- |
| `query.symbol`（`cw symbol`） | `snapshot_state.rs::handle_query_symbol` → legacy `query_symbol_detail`（读 `file_symbol_versions`/`call_versions`/`symbol_contents`/`file_instances`） | K 层 `view_api::symbol_detail` |
| `query.callers`（`cw callers`） | `snapshot_state.rs::handle_query_callers` → GraphStore 内存（**自 legacy 库冷加载**，G-D3-1 范围） | K 层 `view_api::symbol_callers` |

白名单偏离计划示例（`query_compat_handlers.rs`）的理由：两个 RPC 实际路由在
`snapshot_state.rs`，与 A1 先例（`query.file` 切面同文件）一致；计划表白名单列
标注为「示例」。

## 2. 生产 QN 口径实测（precheck 核心结论）

只读抽样 `~/.callwarden/callwarden.db`（legacy）与 `~/.callwarden/graph.db`（K 层）：

| 数据面 | 实测 |
| --- | --- |
| legacy `file_symbol_versions.qualified_name` | `db/db_build.BuildMixin`、`rust_ext/src/daemon/snapshot_state.BranchSymbol`、`cw.main`、`server/mcp_server._ensure_semgrep_rules_cache`——**斜杠保留** |
| legacy `file_symbol_versions.module_path` | `db/db_build`（= rel_path 去扩展名，斜杠保留） |
| K 层 `blob_symbols.local_qualified_name` | `BuildMixin._batch_register_files_via_rust`、`BranchSymbol`——**纯 local 名** |
| legacy `call_versions` | 仅 234 行（174 条 callee_qualified 为空），覆盖 6 个边缘文件；`db/db_build.py` 的 calls 表有 2334 条但 call_versions 为 0 |
| K 层 `resolved_edges` | 0 行（B0 实测，本次复核不变） |
| `call_versions.caller_qualified` | 全点分、0 条含斜杠（与 fsv.qualified_name 斜杠形式不同源，生产 JOIN 命中率极低） |

**结论**：

1. legacy 生产 QN 派生 = `rel_path 去扩展名 + "." + local_qualified_name`（斜杠保留、
   `.` 拼接），与 Rust `view_paths::module_path_from_rel`（剥 `src/` 前缀点分 / rust
   `lib::` 形式）**完全不同**。B1 不得复用 view_paths 派生，必须在 K 层复现 legacy
   派生规则才能对拍 0 差异。
2. 生产 `cw symbol` 的 calls_out/called_by 数据源（call_versions）近乎全空；
   K 层 resolved_edges=0 → 两边都空，对拍差异 0（结构对拍 + 空集一致）。
3. 生产 `cw callers` 走 GraphStore 冷加载（legacy calls 表 165211 条）→ 有数据；
   K 层 resolved_edges=0 → 空。**缺口登记**：K 层 callers 生产不可用（回退 legacy，
   与 A1 同构的 Ok(None) 回落，服务连续），待全量重索引任务补数据。

## 3. 设计决策

1. **view_api.rs 新增**（纯只读，不改现有视图）：
   - `legacy_view_qn(rel_path, local_qn) -> String`：`rel_path 去扩展名 + "." + local_qn`
     （`Path::with_extension("")` 语义；复现 legacy 口径，单测覆盖多扩展名/嵌套目录/无扩展名）；
   - `symbol_detail(store, ws, base, scope, qn) -> Result<Option<ViewSymbolDetail>, ViewApiError>`：
     scope 内 `snapshot_entries × blob_parses(ok) × blob_symbols` 全量 JOIN（25k 行级，
     单次查询），内存派生 legacy QN 精确匹配；多匹配取 `(rel_path, local_id)` 最小
     （确定性披露；legacy LIMIT 1 无排序，夹具避免重复 QN）；
   - `symbol_callers(store, ws, base, scope, callee_name, qualified_name) -> Result<Vec<ViewCallerEdge>, ViewApiError>`：
     `qualified_name` 有值 → 先 `symbol_detail` 定位目标符号；否则按短名 `name = callee_name`
     匹配 view 内全部同名列；入边按 resolved_edges `(callee_path_id, callee_parse_id,
     callee_local_id)` 匹配；输出**裸数组** 8 字段，按 `(caller_file, call_line)` 排序。
2. **边读口径**：canonical snapshot scope（`resolution_scopes.kind='snapshot' AND
   scope_key='snapshot:<base>' AND status='ready'`）；已解析对端 → 对端 rel_path +
   local_qn 派生完整 legacy QN，回退 `callee_external_text`；外部边 target_name =
   callee_external_text。
3. **输出同形（已披露差异）**：
   - symbol_detail main：`qualified_name`（输入 QN）、`module_path`（rel_path 去扩展名）、
     start_line/end_line/depth/name/kind/signature、`content_hash`=symbol_hash、
     `file_path`=rel_path、`abs_path=""`（K 层无）、`has_comment=false`/`comment_content=""`
     （H 层 comments 生产为空，对拍无差异）、`issues_total=0`/`issues=[]`（graph.db 无
     semgrep/guardrail 表，静态分析域缺口）；
   - calls_out：`{target_name, target_module, target_file, call_line}`，DISTINCT +
     ORDER BY target_name；called_by：`{caller_name, caller_hash, call_line, caller_file}`，
     DISTINCT + ORDER BY caller_name；
   - callers：`{caller_name, caller_qualified_name, caller_id=null, callee_id=null,
     caller_file, caller_module, call_line, is_cross_file}`（id 置 null，C3 口径）。
4. **snapshot_state.rs 切面**（照 A1 权威模式）：
   - `query_symbol_detail_via_graph(registry, peer, ws_id, qn)` /
     `query_callers_via_graph(registry, peer, ws_id, callee_name, qualified_name)`：
     ACL（切面内部 owned_workspace）→ client_view_root 匹配治理库 workspaces →
     `graph_store_db_path_for_query()` → 最新 snapshot → view_api 新函数；
     任何失败 `Ok(None)` 回落；
   - `handle_query_symbol` 开头：`level_allows(&["symbol"], Some(ws_id))` 命中 → 切面，
     `Ok(Some(v))` 返回；`handle_query_callers` 开头：`level_allows(&["callers"], ...)` 同构。
     生产默认 legacy，不影响现有行为。

## 4. 验收口径

1. **单测**（view_api tests，夹具 = git repo + build_snapshot + 手工 INSERT resolved_edges）：
   - legacy QN 派生（多扩展名/嵌套/无扩展名）；
   - symbol_detail main 字段、calls_out/called_by 结构与排序、未命中 None、scope 外 None；
   - symbol_callers qualified_name / callee_name 两分支、is_cross_file、排序、空结果。
2. **数据面对拍**（只读脚本，生产）：K 层派生 QN（rel_path 去扩展名 + "." + local_qn）
   与 legacy `fsv.qualified_name` 取交集，main 可比字段
   （qualified_name/module_path/start_line/end_line/depth/name/kind/signature/
   content_hash/file_path）差异 0；calls_out/called_by 两边空集差异 0。
3. **缺口披露**：生产 callers K 层空（resolved_edges=0，回退 legacy）；静态分析域
   （issues）与 abs_path 的已披露差异。
4. **回归**：`cargo test --lib -- view_api` + `cargo test --lib -- snapshot_state` 全绿；
   既有失败（graph_model_migration tolerance）不在本卡白名单，照例披露。

## 5. 白名单

- `rust_ext/src/daemon/graph_store/view_api.rs`（新增 symbol_detail/symbol_callers + 测试）
- `rust_ext/src/daemon/snapshot_state.rs`（新增两个切面 + 两处 level_allows 接线）
- `.design/architecture-adr-convergence/evidence/`（本 precheck + build/verify/对拍脚本证据）

禁改：EPIC `T-1796108999469-6b442af4` 相关、D1/D3 卡、任何生产库写入。
