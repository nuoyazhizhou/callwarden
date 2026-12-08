# CG-D1P-FTS verify：FTS5 生产落地测试与披露

- 任务：`T-1796686658959-3ffdd30c`「[ADR-S3] CG-D1P-FTS：生产 graph.db 建 FTS5」
- 步骤：`S-1796686658981-414d4d78`（test，序号 2）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 脚本：`cgd1p_fts_smoke.py`（双轮重启冒烟）+ 本步只读 SQL 复核

## 1. 双轮重启冒烟（CLI 观测面）

用 `cgd1p_fts_smoke.py` 分别以 graph / 默认（legacy）两种 `CW_CODEGRAPH_SOURCE` 重启 daemon：

| 轮次 | 配置 | daemon pid | `cw status` 观测 |
| --- | --- | --- | --- |
| graph | `CW_CODEGRAPH_SOURCE=graph` | 21636 | `codegraph_source: graph (configured=graph, commands=all, workspaces=all, graph_db=ok)` |
| legacy | 无该 env（默认） | 10780（当前在运） | `codegraph_source: legacy (configured=default, …)` |

两轮 `cw search handler / graph / query` 均返回 50 条，且**结果完全相同**
（如 `c:/git_work/callwarden/cli/main._agent_start._signal_handler` 等）。

**披露（重要）**：两轮结果一致说明 `cw search` CLI **不传 `workspace_instance_id`**，
search 灰度 fail-closed 回落 legacy——CLI 冒烟只能证明 legacy 回退稳定，**不能证明
FTS graph 路径**。因此本步以直接 SQL 只读验证作为 FTS graph 路径的权威证据（§2）。

## 2. 直接 SQL 验证（权威证据，`mode=ro`）

对 `blob_symbols_fts`（trigram，索引 `name`/`local_qualified_name`/`signature` 三列）
与源表三列 `LIKE` 做集合等价性核验：

| 查询词 | FTS MATCH | LIKE（三列） | 判定 |
| --- | --- | --- | --- |
| `graph` | 575 | 575 | 一致 |
| `query` | 726 | 726 | 一致 |
| `search` | 143 | 143 | 一致 |
| `handler` | 239 | 239 | 一致 |
| `query_graph_search`（复合词） | 0 | 0 | 集合相等（均空） |
| `fn`（2 字符） | 0 | 6,043 | 设计回退（见下） |

- `>=3` 字符 ASCII 词：MATCH 与 LIKE **集合完全一致**，FTS 路径可用；
- 复合词 `query_graph_search` 双方均为 0：该复合词不是任何符号三列的连续子串，
  precheck §6 中「MATCH > 0」的期望对复合词不成立，属**验收口径偏差**而非 FTS 缺陷，如实披露；
- `fn`（<3 字符）：trigram 分词器不索引 <3 字符 ⇒ MATCH=0；按设计由
  `query_graph_search` 内部 LIKE 回退承接（`build_fts_query` 对 CJK / <3 字符返回 Err，
  `rust_ext/src/daemon/services/search.rs:91-116`），与 legacy 语义一致。

## 3. FTS 状态与行数

| 检查 | 实测 |
| --- | --- |
| `graph_fts_state` | `('blob_symbols_fts', 25166, 1796687198.783196)` |
| `SELECT COUNT(*) FROM blob_symbols_fts` | **25,166** |
| `SELECT COUNT(*) FROM blob_symbols` | 25,166（未变） |
| graph.db SHA-256 | `660B87040F266BF084DB7FA89EBC80B7E130232E2EC4BF74B83BA29B129C611A` |

## 4. 未达成项披露：`cw status files` 未切 K 层计数

precheck §6 验收期望「graph 模式下 `files` 由 legacy 2301 切到 K 层计数（~1479 量级）」。

**实测**：graph 模式下 `cw status files` 仍为 2301，未切 K 层。

**归因**：`k_layer_file_count` 依赖治理库 `workspaces.repo_id / scope_prefix` 扩展列，
而当前任务库 `callwarden.db` 为 legacy schema、缺这些列 ⇒ 该链路 fail-soft 回落 legacy 计数。
这是治理 schema 与任务库分裂的**既有问题**（本卡 build 步 §7 已披露的
`E_GOVERNANCE_DB_UNAVAILABLE: no such table: repos` 同源），登记为
**G-D1P-GOV-1（owner_route=planner）**，非本卡可修。

**结论**：该项标记为「**未达成（外部依赖 G-D1P-GOV-1）**」，不计入本卡 PASS 范围；
本卡目标（FTS5 建表/回填/触发器/幂等）已全部达成。

## 5. 不变性

| 对象 | 值 | 判定 |
| --- | --- | --- |
| `cas.db` | `5A571FC8FA76015D6EE97CC6E964B04925B298EDA47B1D985EFD1155E7EC355A` | 未变 |
| 备份 `graph.db.pre-fts-20261208_074632` | `38304578568EAC7841176B87A70D4D2B85F1E3E20833FF5BD688F596BF172ADC` | 与写前一致 |
| `blob_symbols` / `snapshots` / `paths` | 25,166 / 1 / 1,479 | 未变（仅新增 FTS 对象） |

## 6. 结论

- FTS5 建表、回填（25,166 行）、三触发器、只读幂等：**全部达成**；
- graph 读路径：MATCH/LIKE 集合等价（575/575、726/726、143/143、239/239），
  短词按设计 LIKE 回退：**达成**；
- CLI 冒烟：证明 legacy 回退稳定；CLI 不传 `workspace_instance_id` 属既有灰度限制，已披露；
- `files` 切 K 层计数：**未达成**，归因 G-D1P-GOV-1（外部依赖），已披露。

## 7. 红线核对

- 全程 `mode=ro` 复核；未改任何库数据/代码；
- 未删除任何库文件（备份保留）；未触碰 EPIC；未 claim D1/D3。
