# CG-D1 全量双读对拍差异报告（full-matrix-diff）

- 任务：`T-1796655786003-145dc7b4`「[ADR-S3] CG-D1：全量双读对拍回归（A+B+C 命令矩阵）」
- 日期：2026-12-09
- 方法：全只读 SQL 探针（`mode=ro` + `PRAGMA query_only=ON`）重建两路输出，规范化后做集合差
  （`only_legacy` / `only_graph` / `field_diff`）；漂移判定以
  `sha256(git blob @ snapshot 8a87e2a048c62a3d649d0f66a0d3baeac506c1c3)` vs legacy
  `current_content_hash` 为准
- 数据面：legacy `~/.callwarden/callwarden.db`（workspace_id=1）vs K `~/.callwarden/graph.db`
- 工具：`.tmp/d1_matrix.py`（权威矩阵）+ `.tmp/d1_probe4..8.py`（归因探针）；结果 JSON
  `.tmp/d1_matrix_result.json`、`.tmp/d1_probe4_result.json` … `.tmp/d1_probe8_result.json`
- 零写入声明：本轮未对 callwarden.db / graph.db / governance.db 做任何写操作；
  callwarden.db sha256 保持 `a03ba6c99b5cd5b606ae51f8c239f75953f26842a77a829d3e60d541821a9e56`
  （1,712,381,952 bytes，M3 观察期红线）

## 1. 基座（S0）

| 指标 | 值 |
| --- | --- |
| snapshot commit（漂移判定基线） | `8a87e2a048c62a3d649d0f66a0d3baeac506c1c3` |
| git tracked（受支持语言后缀） | 1,464 |
| K 可见路径（snapshot_entries + overlay_entries） | 1,465 |
| legacy 非 archived 文件（norm 后） | 1,323 |
| 三方交集 common（tracked ∩ K ∩ legacy） | **1,294** |
| clean（内容哈希一致，无漂移） | **860** |
| drift（legacy 内容 ≠ snapshot blob） | **434** |
| K-only（vs tracked） | 3（`cgd13_backup.py` / `cgd13_precheck_probe.py` / `cgd13_rebuild.py`，overlay 吸入的未跟踪 .design 文件） |
| legacy-only（tracked 中 legacy 零行） | 168（**全部** `.design/`，见 §7） |

## 2. A 组对拍

### 2.1 A1 `query.file` 符号集合（name/kind/start_line/end_line 规范化）

| 域 | only_legacy | only_graph | field_diff | 差异文件数 |
| --- | --- | --- | --- | --- |
| clean（860 文件） | **14** | 0 | 0 | 2（`cli/journal.py` 6、`db/db_daemon.py` 8，均 fn） |
| drift（434 文件） | 1,516 | 9 | 1,962 | — |

- clean 域 only_legacy=14：K 层 Python 解析对这 2 个文件 parse ok 但产 0 符号
  （能力缺口，owner_route=planner，见 cgd1-attribution.md §A1）。
- drift 域差异：legacy 冻结在观察期（M3 红线禁止 refresh），内容已前进而 K 侧 blob 停在
  snapshot 提交——归因为观察期冻结，非 K 缺陷（cgd1-attribution.md §A1-drift）。

### 2.2 A3 stats 计数

| 指标 | 值 |
| --- | --- |
| 容差判定 | **within_tolerance=true** |
| deviation | **0.0032**（阈值内） |
| legacy_symbols（common 基座） | 22,443 |
| graph_symbols | 22,372 |
| exceeded_count | 0（daemon 只读 RPC 权威输出） |

## 3. B 组对拍

### 3.1 B1 symbol_detail（含 depth/signature/qualified_name）

| 域 | only_legacy | only_graph | field_diff | 差异字段 |
| --- | --- | --- | --- | --- |
| clean | **14** | 0 | **1,252**（190 文件） | 全部为 `depth` |
| drift | 1,494 | 0 | 2,039 | 全部为 `depth` |

- K `blob_symbols.depth` 恒 -1（22,661 行全为 -1），legacy depth 有真实值——
  K 层字段缺口（owner_route=planner，cgd1-attribution.md §B1）。

### 3.2 B1 callers

| 指标 | 值 |
| --- | --- |
| legacy calls（全量 live） | 291,398 |
| legacy calls（common 基座） | 171,110 |
| K `resolved_edges` | **0** |

K 层调用边未解析（G-D1-8），callers 无 graph 读数据可对拍（结构性缺口，非集合差）。

### 3.3 B2 / B3

| 能力 | legacy | K |
| --- | --- | --- |
| file_versions（total / current） | 213,298 / 1,263 | **0** |
| file_symbol_versions | — | **0** |
| defect_patterns | 0 | 0 |
| test_runs | 0 | 0 |
| resolution_scopes | — | **0** |
| comments | 0 | 0 |

B2/B3 的 graph 读数据面为空（G-D1-9），无可对拍数据；登记结构性缺口（owner_route=planner）。

## 4. C 组对拍

### 4.1 C1 符号正文（抽 107 符号）

| 指标 | 值 |
| --- | --- |
| equal_no_trailing_nl | 94 |
| equal_with_trailing_nl | 0 |
| diff | **13（12.15%）** |
| 差异形态 | 全部为行首缩进差异 |

归因：legacy `symbol_contents.content` = tree-sitter 节点字节区间（`parsers/base.py`
`_node_text`，从 def 关键字起、无行首缩进）；K 侧 `fs_body_read.rs` 按行区间切片（含缩进）。
C1 冻结设计明确「符号正文按文件正文+行范围重切」⇒ by-design 约定差异。
C1 交付证据未覆盖嵌套符号场景——登记 finding 供 reviewer 裁决（cgd1-attribution.md §C1）。

### 4.2 C2 FTS 检索（20 查询，`Random(42)` 从 `blob_symbols` name≥4 采样）

| 口径 | only_legacy | only_graph |
| --- | --- | --- |
| 矩阵 unrestricted（LIMIT 200） | 25 | 50 |
| clean 域（probe4，含 legacy 全部行） | 4 | 58 |
| **clean 域（probe8，最后行胜出）** | **0** | **58** |
| all 域（probe4/8，LIMIT 200 截断） | 150 | 167 |

- **clean 域权威口径（最后行胜出）only_legacy=0**：probe4 的 4 个命中是 legacy 陈旧重复行
  伪影（如 `tests/test_internal_stats_top_files_http_rpc.py` fid 120117 旧行 4 符号 vs
  fid 134728 新行 2 符号=当前内容；K=2 与新行一致）。
- only_graph=58：K FTS 索引字段为 `name + local_qualified_name + signature`，legacy 仅
  `name + qualified_name`——索引字段约定差异（召回更宽）。32 个样本归类：in_name=0、
  only_via_sig=28、仅经 local_qualified_name=0（4 个 in_sig=false 系 LIMIT 1 取到同名任意行）。
- unrestricted 25/50 被 legacy 全库 FTS 污染（`symbols_fts` 432,325 行跨约 30 个 workspace，
  不分 workspace）。

### 4.3 C3 符号 id 口径

| 库 | 样本 | 64-hex | 16-hex | 其他长度 |
| --- | --- | --- | --- | --- |
| K `symbol_hash` | 22,661 | 22,661（100%） | 0 | 0 |
| legacy `symbols.symbol_hash` | 432,325 | 87（0.02%） | 405,310（93.75%） | 26,928（6.23%） |

标识约定差异：K 统一 sha256 64-hex；legacy 混用 git-oid 风格 16-hex（93.75%），
另有 26,928 行（6.23%）为 11-15 字符其他长度（多代格式并存）。

> 审校修正（fix_defect S-628b14f5f474c8db499002b9）：初稿本表 64-hex/16-hex 两列数字
> 转写颠倒（121,394/310,931 与矩阵 JSON 不符），已按冻结库两次独立重算真值更正
> （87 / 405,310 / 26,928）。矩阵 JSON `C3_identity` 一直正确，未改。

## 5. 结构核对（S9）

| 指标 | 值 |
| --- | --- |
| `file_instance_map` 生产缺表 | **true**（G-D1-7） |
| K `file_versions` | 0 |
| K `resolved_edges` | 0 |
| K `resolution_scopes` | 0 |
| overlay_entries | 3 |
| 同 blob 多 ok parse | 0 |

## 6. 解析面补充（probe4 P1）

| 指标 | 值 |
| --- | --- |
| ok parse blob | 1,462 |
| 0 符号 blob | **135**（python 122 + rust 13） |
| 0 符号文件 | 136（.design 67 / 生产 69） |

生产 0 符号文件中：`__init__.py` / `conftest.py` / 部分 mod.rs 在 legacy 同样为 0 符号
（一致，非缺口）；13 个 rust mod.rs 在 legacy 全部 MISSING（legacy 未扫到）；
`db/db_cas.py`（12 符号）/ `db/db_toolchain.py`（45 符号）属 drift 域；
**clean 域真实解析缺口仅 `cli/journal.py` + `db/db_daemon.py`（14 符号）**。

## 7. 覆盖口径差异

- legacy_only_tracked=168 **全部** `.design/` 下文件，legacy `file_instances` 零行：
  `.callwardenignore` 未列 `.design`，但 `db/ignore_spec.py` L394 对点开头目录默认跳过
  ⇒ legacy 从未扫描 `.design/`；K 以 git-tracked 为基座（含 `.design/`）。
- k_only=3：overlay 吸入的未跟踪 `.design` 文件。

## 8. 验收判定

按合同验收口径「差异报告全绿（集合级差异必须为 0），或偏差均在既定阈值内且有归因
（禁止用阈值掩盖集合级差异）」：

- 本报告**不声称全绿**：A1/B1 clean 域存在 14 符号的 only_legacy 集合差、
  B1 存在 1,252 个 depth field_diff、C2 存在 58 个 only_graph、C1 存在 13/107 正文差。
- 走「**偏差均有归因**」路径：上述全部集合级差异已在 `cgd1-attribution.md` 逐项归因
  （解析缺口 / 字段缺口 / 索引字段约定 / 正文切分约定 / hash 约定 / 陈旧行伪影 /
  观察期冻结 / 覆盖口径），**无未归因差异**；缺口 owner_route=planner 留待后续修复卡。
- A3 在容差内（deviation=0.0032，exceeded_count=0）。
- 无阈值掩盖：所有集合级差异均给出精确计数与文件级清单（`.tmp/d1_matrix_result.json`）。