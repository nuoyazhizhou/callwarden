# CG-D1 检查点（checkpoint / audit）

- 任务：`T-1796655786003-145dc7b4`「[ADR-S3] CG-D1：全量双读对拍回归（A+B+C 命令矩阵）」
- 日期：2026-12-09
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1`（identity 见租约
  `L-6f964b5f2c23fa2b`，fencing_counter=2）
- 合同：`TC-T-1796655786003-145dc7b4` rev=1
  （hash `sha256:72cdbb13be4951397f63efae30136f036ccff5eedb71afc094ef79438cbdd7fe`，
  workspace binding `tb-T-1796655786003-145dc7b4-4baea3ff12c2ea5c`）

## 1. 步骤完成状态

| 步骤 | 内容 | 状态 |
| --- | --- | --- |
| step0 precheck（`S-1796655786010-14cae8d0`） | 前置与数据面预检 | done（首轮 FAILED，复检 **PASSED**，见 `cgd1-precheck.md` §9） |
| step1 test | 全量双读对拍（A+B+C 矩阵） | done（`cgd1-full-matrix-diff.md`） |
| step2 verify | 差异归因 | done（`cgd1-attribution.md`，11 类全归因，无未归因差异） |
| step3 audit | 检查点与本文件 | done |

## 2. 证据清单

| 文件 | 内容 |
| --- | --- |
| `cgd1-precheck.md` | 首轮 precheck FAILED（G-D1-1..6）+ §9 复检 PASSED + §9.2 新发现 G-D1-7..9 |
| `cgd1-full-matrix-diff.md` | 全量矩阵差异：S0 基座 / A1 / A3 / B1 / B2 / B3 / C1 / C2 / C3 / S9 / 解析面 / 覆盖口径 |
| `cgd1-attribution.md` | 11 类差异逐项归因 + 残留缺口清单（owner_route=planner） |
| `cgd1-checkpoint.md` | 本文件 |
| 过程数据（工作区 `.tmp/`，非白名单交付物） | `d1_matrix_result.json`、`d1_probe4..8_result.json` |

## 3. 验收结论

合同验收口径：「差异报告全绿（集合级差异必须为 0），或偏差均在既定阈值内且有归因
（禁止用阈值掩盖集合级差异）」。

- **不声称全绿**（详见 full-matrix-diff §8）。
- **走归因路径**：全部集合级差异（A1 clean 14 符号解析缺口、B1 depth 字段缺口、
  B1/B2/B3 结构性空数据、C1 正文约定、C2 索引字段约定与陈旧行伪影、C3 hash 约定、
  drift 观察期冻结、覆盖口径差异）均有根因、证据与 owner_route，**无未归因差异**。
- C2 clean 域经「最后行胜出」口径修正后 only_legacy=**0**（陈旧行伪影归零）。
- A3 在容差内（deviation=0.0032，exceeded_count=0）。
- **判定：验收通过（归因路径）**；残留缺口 owner_route=planner 留待后续修复卡，
  不在本卡白名单内。

## 4. 红线合规

| 红线 | 合规 |
| --- | --- |
| 不删除任何库/数据行 | ✔ 零删除 |
| 不改 `graph_db_path` / `audit_db_path` / `data_root` / `registry_db_path` / `task_db_path` | ✔ 未触碰 |
| 不执行 `cw refresh --all` | ✔ 未执行 |
| callwarden.db 零写入（sha256/mtime 不变） | ✔ 全程 `mode=ro` + `query_only`；基线 sha256 `a03ba6c99b5cd5b606ae51f8c239f75953f26842a77a829d3e60d541821a9e56`（1,712,381,952 bytes） |
| 不吸收 3 个无关 untracked `deliverables/software-company/*.md` | ✔ 提交将按白名单逐路径 add |

## 5. 交接

- Executor 交付完成 → **Reviewer**（`required`）：对 `T-1796655786003-145dc7b4`
  做盲审（blind_first_pass），证据为本目录 4 个 md。
- 残留缺口（K Python 解析 0 符号 / depth 恒 -1 / resolved_edges 与 H 层空表 /
  file_instance_map 缺表 / C1 嵌套符号验收覆盖）不阻断本卡验收，owner_route=planner，
  留待 D3 退休（2026-12-16 观察期满期）后的重建/修复卡。