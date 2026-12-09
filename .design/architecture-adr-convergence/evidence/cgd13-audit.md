# CG-D1-3 audit：全量重索引收口（G-D1-3 关闭依据）

- 任务：`T-1796779655930-cb5fc214`
- 步骤：`S-1796779655957-ccfd576c`（audit，序号 4）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1`
- 日期：2026-12-09
- 结论：**G-D1-3 缺口证据面闭合**（真实 commit SHA + 同口径覆盖校验 + 回滚可执行），
  相邻缺口按 §4 交 Planner

## 1. A1-A5 证据汇总

| 门禁 | 结论 | 证据 |
| --- | --- | --- |
| A1 真实 SHA | PASS | `snapshots` 单行 `commit_sha=8a87e2a048c62a3d649d0f66a0d3baeac506c1c3`（40 hex）== 重建时 `git rev-parse HEAD`（校验基线固定为该 commit，见 §6）；`tree_sha=d459549813ea4cbc7562232595ee68b50cdf1205` |
| A2 文件集合 | PASS（2/1464 = 0.14% 已知差异） | `git_minus_graph=[bin/cw.js, rust_ext/src/bin/cw_daemon.rs]`，均为 `DEFAULT_BASELINE` 的 `bin/` 规则；`graph_minus_git` 3 个为本卡未提交证据脚本（overlay） |
| A3 符号偏差 | PASS | `graph_model.migration.compare` tolerance=0.01 → repo 1 `deviation=0.003164`（0.32%），`exceeded_count=0` |
| A4 FTS | PASS | `blob_symbols_fts=22661` == `blob_symbols=22661` |
| A5 回滚 | PASS | 备份 sha256 一致；备份副本 `integrity_check=ok`，恢复后形态 = 重建前（HEAD snapshot / 1479 paths / 25166 symbols） |

## 2. 数据面变化（重建前 → 后）

| 指标 | 前 | 后 |
| --- | --- | --- |
| `snapshots` | 1 行，`commit_sha='HEAD'`（字面） | 1 行，`commit_sha=8a87e2a…`（真实 40 hex） |
| 路径覆盖率（同口径 `git∩16语言`） | 91.19%（1335/1464） | **99.9%**（1462/1464 入 snapshot，另 2 个为 `bin/` 设计排除） |
| `blob_symbols` | 25166（旧 tree 139c7cec） | 22661（HEAD tree d4595498） |
| `blob_raw_calls` | 189744 | 174053 |
| FTS 行数 | 25166 | 22661（与源表一致） |
| graph.db 体积 | 27.8 MB | 25.2 MB |
| legacy codegraph 面 | live 2302 / symbols 38961 / last_parsed 1796752436.5 | **完全相同**（零写入） |

## 3. 交付物清单

| 文件 | 说明 |
| --- | --- |
| `evidence/cgd13_precheck_probe.py` | 三源只读基数探针（可重复执行） |
| `evidence/cgd13-precheck.md` | 重建前事实与同口径分母定义 |
| `evidence/cgd13_backup.py` | 停 daemon → 备份 → 哈希校验 → 重启 |
| `evidence/cgd13-backup.md` | 指纹、备份路径、回滚命令 |
| `evidence/cgd13_rebuild.py` | 删库 → 重启 → `snapshot.build(真实 SHA)` → `refresh_overlay` |
| `evidence/cgd13-rebuild.md` | 执行序列、RPC 响应与库内事实差异披露 |
| `evidence/cgd13_coverage_verify.py` | A1-A5 自动判定（只读） |
| `evidence/cgd13-coverage.md` | 门禁总表、差异归因、回滚演练、零写入证明 |
| `evidence/cgd13-audit.md` | 本文件 |

## 4. 相邻缺口（owner_route=planner，本卡未实施）

| 编号 | 缺口 | 影响 |
| --- | --- | --- |
| G-D1-3-ADJ-1 | 生产 runtime 构建（2026-12-08 00:20）早于 B0/B1/B2/B3/C3；重建后 `graph.db` 仍无 `file_instance_map` | B 组读路径与 H 层迁移外键在生产不可用 |
| G-D1-3-ADJ-2 | `resolved_edges=0`、H 层 `file_versions=0` | 解析态调用/版本化查询无数据面 |
| G-D1-3-ADJ-3 | legacy 979 条绝对路径重复行 | legacy 符号计数被放大（A3 已用共有路径口径规避） |
| G-D1-3-ADJ-4 | `DEFAULT_BASELINE` 的 `bin/` 规则排除源码目录（2 文件） | 覆盖上限 1462/1464；需独立决策卡才能覆盖 |

## 5. 未执行与原因

- **未执行 `cw refresh --all`**：该命令经 `workspace.build_graph` 写 legacy `callwarden.db`，
  与本卡「legacy 零写入」红线冲突；改用 `cgd13_coverage_verify.py` 只读复核替代。
- 未部署 runtime、未执行 H 层迁移、未创建子任务卡、未触碰 EPIC `T-1796108999469-6b442af4`。
- 未吸收 3 个无关 untracked `deliverables/software-company/*.md`。

## 6. 本轮阻断与修复（F1，reviewer 提出 → executor 已修复）

| 项 | 内容 |
| --- | --- |
| finding | F1（high）：`cgd13_coverage_verify.py` 以**当前 HEAD** 为 A1/A2 基线，证据提交后重跑必然 `all_pass=false` |
| 性质 | 判据缺陷（K 层 snapshot 按 commit 内容寻址，不应随 HEAD 前移失效），**非数据面缺陷** |
| 修复 | 基线改为 `snapshots.commit_sha`（并反查该 commit 的 tree 校验）；HEAD 漂移降级为 `info` |
| 复跑 | 2026-12-09，`HEAD=c574ade` 下 `all_pass=true`（A1 baseline 8a87e2a/tree d4595498；A2 缺 2 个 bin/ 文件 0.14%、多 3 个基线后新增证据脚本；A3 0.32%；A4 22661；A5 备份哈希一致） |
| 证据 | `cgd13-coverage.md` §8、`cgd13_coverage_verify.py` 头部 F1 说明 |
| 数据面影响 | 无：graph.db / legacy 均未再写入，A3-A5 与 legacy 零写入计数不变 |
