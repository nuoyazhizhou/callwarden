# 未跟踪证据整理与分批入库（20261205）

- 任务：`T-1796467582680-9425fcc8`
- 执行者：`trae-executor / inst-1793414579172-exec / sess-untracked-20261205`
- 用户决策：清理垃圾 + 证据分批入库（推荐方案）
- 提交：`19b80f4`（批次 A，291 文件）、`bd7f00a`（台账）、`670fe81`（批次 B，204 文件）

## 1. 盘点（整理前）

`git status --porcelain -uall` 共 **585 个未跟踪文件**（折叠路径 289，与部署脚本告警数量一致）：

| 分组 | 文件数 | 体积 | 性质 |
| --- | --- | --- | --- |
| `evidence/`（52 个任务目录） | 291 | 3.67 MB | 历史卡片验收/评审/测试证据 |
| `.design/` | 225 | 0.84 MB | 设计卡证据 + 32 个 `tmp*.json` 报告载荷 |
| `.agents/tasks/` | 29 | 0.08 MB | 一次性 ps1/flag/探针输出 + 4 个 findings/复盘 md |
| `artifact/worktree-cleanup-20261130/` | 15 | 0.15 MB | 一次性验收产物（3 patch + 7 junit xml + AC md） |
| `docs/` | 5 | 0.08 MB | 2 份 evidence + 3 份 reports |
| `deliverables/` | 1 | 0.01 MB | 治理验证文档 |
| 根目录 | 18 | — | `tmp_*.json` / `cw-*.txt` 构建日志与 changes-json |
| `Microsoft/Windows/PowerShell/ModuleAnalysisCache` | 1 | — | 误建工具缓存 |

敏感串扫描（`token` / `password` / `ghp_` / `sk-` / `PRIVATE KEY` / `Authorization: Bearer`，
覆盖 json/txt/md/log/jsonl/ps1/py/patch/xml）：**0 命中**。体积异常仅 1 个
（`evidence/T-1795665512729-1da61188/cli_main_py_at_b663011-r1.txt`，790 KB）。

## 2. 处置

### 2.1 删除（75 个，进回收站，不入库）

- 根目录 18 个：`tmp-*.json`、`tmp_changes_s*.json`、`tmp_t7_*.json`、`cw-build-log.txt`、
  `cw-debug-out.txt`、`.tmp_s17_prompt.json`
- `.design/architecture-adr-convergence/evidence/` 31 个 `tmp-*.json`（changes/prompt/projection 载荷）
- `Microsoft/Windows/PowerShell/ModuleAnalysisCache`（误建缓存）
- `.agents/tasks/` 25 个一次性文件（ps1 脚本、reviewer/adjudicator flag、step 输出、events dump）

保留 `.agents/tasks/` 4 个治理知识 md：`identity-session-mismatch-findings.md`、
`investigate-close-actor-13de2d74.md`、`planner-contract-author-visibility.md`、
`task-contract-read-path-findings.md`。

### 2.2 入库批次 A（`19b80f4`，291 文件）

`evidence/` 全部历史卡片证据（52 个任务目录，3.67 MB）。仓库此前已跟踪 67 个同类
证据文件，本次为同口径补齐。

### 2.3 入库批次 B（`670fe81`，204 文件）

`.design/` 证据与载荷 194 个、`docs/` 5 个、`deliverables/` 1 个、`.agents/tasks/` 4 个
findings/复盘 md。仓库此前已跟踪 388 个 `.design/` 文件，本次为同口径补齐。

### 2.4 不入库（15 个，保留本地）

`artifact/worktree-cleanup-20261130/`：一次性验收产物（AC-01..06、junit xml、3 个 patch、
manifest）。该目录为临时验收快照，与 `evidence/` 的长期证据职责不同；若后续需要长期
保留，建议另开卡移入 `evidence/` 或在 `.gitignore` 显式声明（本卡未改 `.gitignore`）。

## 3. 验证

```
整理前：git status -uall = 585 未跟踪
清理后：510（evidence 291 / .design 194 / artifact 15 / docs 5 / .agents 4 / deliverables 1）
批次 A 提交后：219（.design 194 + artifact 15 + docs 5 + .agents 4 + deliverables 1）
批次 B 提交后：15（仅 artifact/worktree-cleanup-20261130）
已跟踪工作树：clean（无 modified/staged 残留）
台账：T-1796467582680-9425fcc8:s1 → 19b80f4、:s2 → 670fe81
```

## 4. 残留与建议

1. `artifact/worktree-cleanup-20261130/` 15 个文件仍为未跟踪（用户确认不入库）；如需彻底
   消除部署脚本告警，可在后续卡中移出仓库或加入 `.gitignore`。
2. 历史 `evidence/` 与 `.design/` 证据已全部入库，工作树不再存在“半入库”证据目录。
3. 后续新卡请沿用「证据落到 `evidence/T-<task>/` 或 `.design/<slug>/evidence/` 并在收口
   提交」的约定，避免再次堆积。
