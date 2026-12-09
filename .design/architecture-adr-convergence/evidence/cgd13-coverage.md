# CG-D1-3 coverage：A1-A5 硬门禁判定（全 PASS）

- 任务：`T-1796779655930-cb5fc214`
- 步骤：`S-1796779655957-ccfcf36c`（verify，序号 3）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1`
- 时间：2026-12-09 09:34
- 脚本：`evidence/cgd13_coverage_verify.py`（只读；A3 走 `cw graph-model migration compare` 只读 RPC）
- 判定：**all_pass = true**

## 1. 门禁总表

| 门禁 | 结果 | 关键数字 |
| --- | --- | --- |
| **A1** 真实 commit SHA | **PASS** | `snapshots` 仅 1 行：`commit_sha=8a87e2a048c62a3d649d0f66a0d3baeac506c1c3`（40 hex，== `git rev-parse HEAD`），`tree_sha=d459549813ea4cbc7562232595ee68b50cdf1205`（== HEAD tree）；字面 `HEAD` 已不存在 |
| **A2** 文件集合 | **PASS** | git tracked∩16 语言 1464；graph 可见路径 1465；`git_minus_graph=2`（0.14%）、`graph_minus_git=3`，均在归因内 |
| **A3** 符号聚合偏差 | **PASS** | `graph_model.migration.compare(tolerance=0.01)`：repo 1 `deviation=0.003164`（**0.32%**），`graph_symbols=22372` vs `legacy_symbols=22443`，`exceeded_count=0` |
| **A4** FTS 同步 | **PASS** | `blob_symbols_fts=22661` == `blob_symbols=22661` |
| **A5** 备份/回滚可用 | **PASS** | 备份 `backups/graph.db.pre-gd13-20261209_092932` sha256 一致；回滚演练 `integrity_check=ok` |

## 2. A2 差异归因（每个差异都可复核）

### 2.1 `git_minus_graph`（tracked 但未入库）2 个

| 路径 | 归因 |
| --- | --- |
| `bin/cw.js` | 命中 `IgnoreRules::DEFAULT_BASELINE` 的 `bin/` 规则（`rust_ext/src/daemon/ignore_rules.rs:53`） |
| `rust_ext/src/bin/cw_daemon.rs` | 同上（`bin/` 以路径段匹配，嵌套目录同样被排除） |

- 判定口径：plan §7「集合级差异 0」的容忍余量用于**不可归因**残余；本项属唯一实现
  （`DEFAULT_BASELINE` 是 design §6.2 指定的唯一忽略判定）造成的**已知设计差异**，
  比例 2/1464 = **0.14% ≤ 1%**，且不影响后续 B 组语法树查询（`bin/` 下仅 1 个 JS 入口与 1 个 bin 主函数）。
- 复开条件：若需要覆盖 `bin/` 源码，须新增「`DEFAULT_BASELINE` 区分二进制产物目录与源码 `bin/`」
  的独立设计决策卡，不在本卡范围。

### 2.2 `graph_minus_git`（入库但未提交）3 个

- `.design/architecture-adr-convergence/evidence/cgd13_backup.py`
- `.design/architecture-adr-convergence/evidence/cgd13_precheck_probe.py`
- `.design/architecture-adr-convergence/evidence/cgd13_rebuild.py`

三者是**本卡当前未提交的证据脚本**，由 `snapshot.refresh_overlay`（reread=3）纳管；
提交后进入下一轮 snapshot，属 plan §7 允许的「overlay 未提交文件」归因。

## 3. A3 偏差口径说明（为何不是 legacy 全量 38961）

`compare_reindexed_symbols` 只比较**两边同一 rel_path** 的符号（`reindex_compare.rs:298-330`）：

- legacy 全量 `symbols=38961` 含 979 条绝对路径重复行的符号与已删除文件的历史符号，
  **不参与偏差判定**（否则等于拿「历史累积」比「当前 commit」）。
- 共同路径：legacy 22443 / graph 22372，偏差 71 个符号（0.32%），主要来自 Python 解析器对
  `async`/装饰器形态的差异与 3 个 overlay 文件——均 < 1% 阈值，`exceeded_count=0`。
- 未调整阈值（`tolerance=0.01` 与 `DEFAULT_SYMBOL_COUNT_TOLERANCE` 一致）。

## 4. 重建后 K 层事实（只读计数）

| 指标 | 值 |
| --- | --- |
| `paths` / `snapshot_entries` / `overlay_entries` | 1465 / 1462 / 3 |
| `blob_parses(status='ok')` | 1462（**无 failed/skipped**） |
| `blob_symbols` / `blob_raw_calls` | 22661 / 174053 |
| `blob_symbols_fts` | 22661 |
| `resolved_edges` / H 层 `file_versions` | 0 / 0（B 组 + 迁移卡范围，见 §6） |
| graph.db 体积 | 25.2 MB（重建前 27.8 MB，路径集合更准且无历史残留） |

## 5. A5 回滚演练（不动生产库）

```text
备份 → 临时副本 C:\Users\wanpi\AppData\Local\Temp\gd13_rollback_drill.db
PRAGMA integrity_check = ok
snapshots = [(1, 'HEAD', '139c7cec…')]   # 恢复后回到重建前形态
paths = 1479, blob_symbols = 25166
```

- 结论：备份是完好的可恢复快照；回滚命令见 `cgd13-backup.md` §2。

## 6. legacy 零写入证明

- `callwarden.db` **文件级 sha256 会变化**（09:28 `da219114…` → 09:32 `c263b0ad…`），
  原因：`daemon.json.task_db_path` 指向 `callwarden.db`，本卡 `task report/next/lease`
  等治理写入落在同库的 `tasks/task_events` 表——**不是** codegraph 面写入。
- codegraph 面零写入的判定依据（重建前后完全一致）：

| 指标 | 重建前（09:28） | 重建后（09:34） |
| --- | --- | --- |
| `file_instances` live | 2302 | 2302 |
| `symbols`（live） | 38961 | 38961 |
| `MAX(last_parsed)` | 1796752436.5099835（2026-12-09 01:53:56） | 1796752436.5099835 |

## 7. 相邻缺口（承接 precheck §6，owner_route=planner）

| 编号 | 缺口 | 本卡处置 |
| --- | --- | --- |
| G-D1-3-ADJ-1 | 生产 runtime（2026-12-08 00:20）早于 B0..C3；`graph.db` 无 `file_instance_map` | 只登记，未部署、未建表 |
| G-D1-3-ADJ-2 | `resolved_edges=0`、H 层 `file_versions=0` | 只登记 |
| G-D1-3-ADJ-3 | legacy 979 条绝对路径重复行放大符号计数 | 只登记（A3 已按共有路径口径规避） |
| G-D1-3-ADJ-4 | `DEFAULT_BASELINE` 的 `bin/` 规则排除源码目录（2 个文件） | 只登记复开条件 |
