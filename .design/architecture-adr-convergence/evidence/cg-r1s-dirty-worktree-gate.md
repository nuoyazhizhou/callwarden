# CG-R1-S：部署脚本脏工作树 fail-closed 门禁 —— 交付证据

- 任务：`T-1796396388483-6353f1f0`
- 改动文件：`scripts/refresh_shared_runtime.ps1`（唯一）
- 起因：CG-R1-D（`T-1796393867020-50704040`）事故——脚本从 `$RepoRoot` 工作树构建、evidence 只记
  `git_head`，实际编译输入含 432 项他人未提交改动，把 ADR-S3 在途切库改动编进生产，触发任务权威
  切换并被迫回滚。

## 1. 改动内容

### 1.1 新增参数

```powershell
[switch]$AllowDirtyWorkTree,
[string]$DirtyWorkTreeReason = "",
```

豁免与维护窗口同构：**必须带原因**，否则在参数校验阶段直接抛错（`-AllowDirtyWorkTree 必须搭配
-DirtyWorkTreeReason '<原因>'`），不给「把未提交改动编进生产」留永久后门。

### 1.2 `Get-WorkTreeDirtyStatus`

`git -C $RepoRoot -c core.quotepath=false status --porcelain=v1`，按三条规则分类：

| 分类 | 判定 | 处置 |
| ---- | ---- | ---- |
| 已跟踪改动（`M`/`A`/`D`/`R`/`C`、已暂存、冲突） | XY 非 `??` | **阻断**（正是事故形态） |
| 未跟踪且路径落在构建输入目录 | 前缀匹配 `$script:BuildInputPrefixes` | **阻断**（会真的被编译/打包） |
| 未跟踪且不在构建输入目录 | 其余 | 仅告警（任务流常态产生 evidence/tmp 文件） |

构建输入前缀：`rust_ext/src/`、`rust_ext/benches/`、`rust_ext/build.rs`、`rust_ext/Cargo.toml`、
`cli/`、`server/`、`db/`、`parsers/`、`analyzers/`、`cicd/`、`callwarden/`、`callwarden_core.pyd`、
`config.py`、`cw.py`。

`core.quotepath=false` 是必要的：否则中文路径被 git 转义成 `\346\226\207`，前缀归属判定失效。
`R/C` 行形如 `R  old -> new`，按**目标**路径判定归属。

### 1.3 执行位置：try 段最前

放在维护窗口预检、维护通告写入、构建、停进程**之前**。理由写进代码注释：维护预检只回答「能否打断
共享 daemon」，不回答「要部署的是什么代码」；脏输入的部署本身就不该开始。

### 1.4 evidence 可审计

`$result.worktree` 写入 runtime evidence JSON：`git_head`、`tracked_modified`、
`untracked_in_build_input`、`untracked_other_count`/`_sample`、`blocking_count`、`waiver_reason`、
`build_input_prefixes`。这样「这次部署的构建输入到底是什么」有了机器可读记录，而不再只有一个提交号。

## 2. 回归验证

| # | 场景 | 命令要点 | 实测结果 |
| - | ---- | -------- | -------- |
| 0 | 语法 | `[Parser]::ParseFile` | `PARSE_OK` |
| 1 | 脏树默认拒绝 | 无额外参数 | `DIRTY_WORKTREE: 存在 146 项会进入构建输入的改动…本次未构建、未替换、未停止任何进程` |
| 2 | 豁免缺原因 | `-AllowDirtyWorkTree` | 参数校验期抛错：`-AllowDirtyWorkTree 必须搭配 -DirtyWorkTreeReason` |
| 3 | 豁免带原因 | `-AllowDirtyWorkTree -DirtyWorkTreeReason '…'` | 打印「脏工作树已显式豁免：146 项」，随后被既有 `MAINTENANCE_WINDOW_REQUIRED` 拦截 → 证明脏检查**先于**维护预检生效 |
| 4 | 未跟踪且落在构建输入目录 | 临时建 `rust_ext/src/__dirty_probe_tmp.rs` | 阻断数 146 → **147**，消息含「构建输入目录内未跟踪 1 项」；探针已删除，`git status` 无残留 |
| 5 | 未跟踪但不在构建输入目录 | 现状 288 项 | 仅告警「另有 288 项未跟踪文件不在构建输入目录，不阻断」 |

### 2.1 无副作用证明（场景 1/2/3/4 全部）

| 断言 | 实测 |
| ---- | ---- |
| 未写维护通告 | `maintenance.json` 不存在 |
| 未停/未换 daemon | PID 13340，启动时间 22:49:31（早于全部测试） |
| 未构建 | 无新 stage 产物，日志止于门禁 |
| 失败仍留证 | 每次失败写 evidence JSON，`status=failed`，`worktree.blocking_count/tracked/untracked_other_count/waiver_reason` 齐全（例：`20261204-230041-…json`、`20261204-230054-…json`） |

### 2.2 未执行的分支（说明）

**干净工作树 → `blocking_count = 0` → 直接放行**这条分支未在本机实跑：当前工作树有 146 项他人在途
改动，清洗或 stash 会破坏他人工作，属禁止动作。该分支是可核验的单条件：

```powershell
if ($worktree.blocking_count -gt 0 -and -not $AllowDirtyWorkTree) { throw ... }
```

即 `blocking_count = 0` 时两个 `if` 都不进入，后续逻辑与改动前完全一致（无新增分支副作用）。
`blocking_count` 的三类输入来源已分别由场景 1/4/5 覆盖。

## 3. 边界声明

- 只改部署脚本，未触碰 daemon / CLI / Python / Rust 源码，未改动维护窗口语义；
- 不改变「从工作树构建」这一现状（改成从指定 commit 构建属于更大的流程改造，不在本卡）；
- 门禁是**提示性 fail-closed**：提供显式豁免开关，但豁免必须留原因并写入 evidence。
