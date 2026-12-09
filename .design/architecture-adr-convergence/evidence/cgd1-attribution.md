# CG-D1 差异归因报告（attribution）

- 任务：`T-1796655786003-145dc7b4`「[ADR-S3] CG-D1：全量双读对拍回归（A+B+C 命令矩阵）」
- 日期：2026-12-09
- 依据：`cgd1-full-matrix-diff.md` 的全部非零差异项，经 `.tmp/d1_probe4..8.py` 五轮
  只读探针逐项归因。**无未归因差异。**

## 归因总表

| # | 差异项 | 规模 | 根因类别 | owner_route | 可本卡修复 |
| --- | --- | --- | --- | --- | --- |
| 1 | A1 clean only_legacy=14 | 2 文件 14 符号 | K 解析能力缺口 | planner | 否 |
| 2 | A1/B1 drift 域全部差异 | 434 文件 | 观察期冻结（M3 红线） | —（环境约束） | 否 |
| 3 | B1 field_diff=1,252（clean）/ 2,039（drift） | 全部 `depth` | K 字段缺口（恒 -1） | planner | 否 |
| 4 | B1 callers / B2 / B3 全空 | 结构性 | K 数据面未灌满 | planner | 否 |
| 5 | C1 13/107 正文差 | 12.15% | 正文切分约定差异（by-design） | —（设计如此） | 否 |
| 6 | C2 clean only_legacy=4 → **0** | 归零 | legacy 陈旧重复行伪影 | —（口径修正） | 已修正 |
| 7 | C2 only_graph=58（clean）/ 32（样本归类） | 索引字段约定 | K FTS 多索引 signature/lqn | —（约定差异） | 否 |
| 8 | C2 unrestricted 25/50 | 污染 | legacy FTS 全库不分 workspace | —（口径差异） | 否 |
| 9 | C3 93.75% 16-hex vs K 100% 64-hex | 标识约定 | hash 口径差异 | —（约定差异） | 否 |
| 10 | legacy_only_tracked=168 / k_only=3 | 覆盖口径 | 点目录默认跳过 vs git-tracked 基座 | —（覆盖口径） | 否 |
| 11 | A1 clean only_graph=9（drift 域） | 9 符号 | overlay 未跟踪 .design 文件解析 | —（覆盖口径） | 否 |

## §A1 — clean 域 only_legacy=14（cli/journal.py 6 + db/db_daemon.py 8）

- 现象：两文件在 K 层 `blob_parses(status='ok')` 但 `blob_symbols` 为 0；
  legacy 分别有 6 / 8 个 fn 符号（`cli/journal.py`：`default_db_path` / `_now_iso` /
  `_connect_writable` / `_normalize_since` / `append_event` / `list_events`；
  `db/db_daemon.py`：`init_daemon_schema` / `register_workspace` / `list_workspaces` /
  `get_workspace_status` / `update_workspace_status` / `register_mount_mapping` /
  `list_mount_mappings` / `delete_mount_mapping`）。
- 根因：K 层 Python 解析器对这两个文件产 0 符号——**真实解析能力缺口**。
- 排除项：probe6 核实其余生产 0 符号文件（`__init__.py` / `conftest.py` / 部分 mod.rs）
  在 legacy 同样 0 符号（一致，非缺口）；`db/db_cas.py` / `db/db_toolchain.py` 属 drift 域
  （见 §2）；13 个 rust mod.rs 在 legacy 全部 MISSING（legacy 未扫到，非 K 缺口）。
- 结论：能力缺口 2 文件 14 符号，**owner_route=planner**（后续修复卡），本卡白名单内不可修。

## §A1-drift — drift 域全部差异（434 文件）

- 根因：M3 观察期红线禁止 `cw refresh --all`、callwarden.db 零写入 ⇒ legacy 内容哈希
  停留在观察期开始时点，而工作树已前进；K 侧 blob 停在 snapshot 提交
  `8a87e2a0…`。两侧都对「各自的冻结基线」正确。
- 判定：**环境约束（观察期冻结），非 K 缺陷、非 legacy 缺陷**。D3 退休（2026-12-16 满期）
  后重新索引即可消除。

## §B1 — field_diff 全部为 depth（clean 1,252 / drift 2,039，190+ 文件）

- 现象：`blob_symbols.depth` 22,661 行恒 -1；legacy `symbols.depth` 有真实嵌套深度。
- 根因：K 层 depth 字段未实现（写死 -1）——**K 字段缺口，owner_route=planner**。
- 其余字段（name/kind/start/end/signature/qualified_name）对拍无 field_diff。

## §B1-callers/B2/B3 — 结构性空数据

- `blob_raw_calls` 189,744 行但 `resolved_edges=0`（G-D1-8）：调用边未解析，
  callers 无 graph 读数据。
- H 层 `file_versions=0`、`file_symbol_versions=0`、`defect_patterns`/`test_runs` 0/0、
  `resolution_scopes=0`、comments 0/0（G-D1-9）。
- `file_instance_map` 生产缺表（G-D1-7）：DDL 已链入建表链
  （`rust_ext/src/daemon/graph_store/schema.rs` L232-244/L471），但 D1-3 重建所用
  daemon 二进制早于 B0 代码。
- 结论：**已交付能力的生产数据面未灌满**，owner_route=planner（后续灌数/重索引修复卡）。

## §C1 — 13/107 符号正文差（12.15%，全部行首缩进）

- 根因：legacy `symbol_contents.content` = tree-sitter 节点字节区间
  （`parsers/base.py` `_node_text`：`source[node.start_byte:node.end_byte]`，从 def 关键字起、
  无行首缩进）；K 侧 `fs_body_read.rs` 按行区间切片（含缩进）。
- 判定：C1 冻结设计明确「符号正文按文件正文+行范围重切」⇒ **by-design 约定差异**。
- finding（供 reviewer 裁决）：C1 交付证据（`cgc1-byte-equality.md` 等）未覆盖
  **嵌套符号**场景；13/107 差异全部为嵌套符号缩进形态。不影响 C1 卡结论（其验收口径
  为三级回源可用性），但记录为验收覆盖缺口。

## §C2 — FTS 差异（三层）

1. **clean 域 only_legacy：4 → 0（口径修正）**。probe4 把同 norm 路径的 legacy 所有行
   （含陈旧重复行）算入 clean_fids；probe7 实证
   `tests/test_internal_stats_top_files_http_rpc.py` 存在 fid 120117 旧行（4 符号）与
   fid 134728 新行（2 符号=当前内容），K=2 与新行一致，clean=true。
   legacy 共 979 个路径存在多行（clean 域内 540 个），旧行未 archive。
   矩阵 lmap「最后行胜出」为正确口径；probe8 按每 norm 路径取最大 fid 重算
   ⇒ **clean 域 only_legacy=0**。
2. **only_graph=58（clean 域）**：K `blob_symbols_fts` 索引
   `name + local_qualified_name + signature`，legacy `symbols_fts` 仅
   `name + qualified_name`。32 个样本归类：in_name=0 / only_via_sig=28 /
   仅经 local_qualified_name=0（4 个 in_sig=false 系 LIMIT 1 取到同名任意行的探针口径
   限制）。**索引字段约定差异（召回更宽），非数据错误**。
3. **unrestricted 25/50**：legacy `symbols_fts` 432,325 行跨约 30 个 workspace 全库不分
   （ws1 parsed=38,961、ws1791=200,581 等），unrestricted 查询被其他 workspace 命中污染；
   clean 域限定后即消除（only_legacy 归零）。
4. only_legacy 样本（probe5/6）：`_fallback` / `fake_get_db` /
   `test_int001_route_worker_call_fail_closed_after_retirement` /
   `test_local_governed_route_never_calls_fallback`——全部位于 `tests/*.py` 的 fn，
   经 §1 陈旧行伪影归零。

## §C3 — symbol_hash 口径

- K `symbol_hash` 22,661 行全 64-hex（sha256）；legacy 432,325 行中 16-hex 405,310（93.75%，
  git-oid 风格）/ 64-hex 87（0.02%）/ 其他长度 26,928（6.23%，11-15 字符）。
- 判定：**标识约定差异**（K 统一 sha256，legacy 混用两代格式），非数据错误；
  C3 卡已交付口径文档（`cg-c3-*.md`）。

## §覆盖口径 — legacy_only_tracked=168 / k_only=3

- 168 个 tracked 文件**全部**在 `.design/` 下，legacy `file_instances` 零行：
  `.callwardenignore`（testcode/、tests/_perf_db/、tests/_perf_*.json、tests/_gen/、
  tests/_gen_db/）**未列 .design**；但 `db/ignore_spec.py` L394
  `if dirname in skip_dirs or dirname.startswith("."): continue` 对点开头目录默认跳过
  ⇒ legacy 从未扫描 `.design/`。K 以 git-tracked 为基座（含 `.design/`）。
- k_only=3（`cgd13_backup.py` / `cgd13_precheck_probe.py` / `cgd13_rebuild.py`）：
  overlay 吸入的未跟踪 `.design` 文件。
- 判定：**覆盖口径差异**（目录扫描策略 vs git-tracked 基座），非数据错误。

## 残留缺口清单（owner_route=planner，供后续建卡）

| 缺口 | 证据 | 建议去向 |
| --- | --- | --- |
| K Python 解析 0 符号（cli/journal.py、db/db_daemon.py） | §A1 | 解析器修复卡 |
| `blob_symbols.depth` 恒 -1 | §B1 | 字段实现卡 |
| `resolved_edges=0` / H 层空表 / `file_instance_map` 缺表 | §B1-callers/B2/B3 | 灌数/重索引卡（D3 退休后） |
| C1 嵌套符号正文验收覆盖缺口 | §C1 | finding，随 C1 复审裁决 |