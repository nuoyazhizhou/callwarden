# CG-G6J-1：`log_with_changes` rename 检测 + porcelain `old_path`

- 任务：`T-1796469575868-a76c64d0`
- 执行者：`trae-executor / inst-1793414579172-exec / sess-cg-g6j-20261205`
- 代码提交：`eac6c54`
- 部署 runtime：`20261205-192553-eac6c542082d-a7f2d188`
- 二进制：`cw-daemon.exe sha256 = b78d84ae21450387bc490f2cccae0fe21897920bb823337feb74152f8dfdc3e3`
  （daemon PID 24916；上一 runtime `20261205-180754` 为 `2488546c…`）

## 1. 背景

CG-G6I（`cg-g6i-rename-detection.md` §5）披露两项未覆盖缺口：

1. `git.log` / `log_with_changes` 仍不做 rename 检测，重命名在 `git_file_changes`
   里呈现为旧路径 `D` + 新路径 `A`，与 `git log --name-status -M` 不一致；
2. `_parse_git_porcelain` 丢弃 `R  old -> new` 的源路径，capture-diff 无法对
   未提交暂存重命名走 old→new diff。

本卡补齐这两项。

## 2. 契约变化

| 位置 | 变化 | 兼容性 |
| --- | --- | --- |
| `git_repo::FileChange` | 新增 `old_path: Option<String>` / `score: Option<u32>`；`status` 可为 `R` | Rust 内部结构；`git.log` RPC 响应**不变**（仍只返回提交元数据） |
| `git_repo::log_with_changes` | 每个非合并提交改用 gix rewrite tracking（50% / limit 1000，与 `git -M` 默认一致） | `git import` / `jobs` 历史导入的 `change_type` 由 `D+A` 变为单条 `R`（新路径） |
| `git_repo::NameStatusEntry` | 改为 `FileChange` 的类型别名（同构，删除重复映射实现） | `git.name_status` RPC 字段与形状不变 |
| `BootstrapMixin._parse_git_porcelain` | `R  old -> new` → `status="R"` + `old_path`；无 `->` 的 `R` 行保持 `staged-R` 旧口径 | 非重命名条目形状不变；仅重命名条目新增可选键 |

`git.log` RPC **刻意不改**：其消费方 `db_impact.get_file_history` 以
`max_commits=10000` 调用，若每提交附带 `changes` 会使响应体积膨胀两个数量级；
文件级变更仍由 `git.numstat` / `log_with_changes`（导入路径）承担。

## 3. 实现

### 3.1 `log_with_changes`（`rust_ext/src/daemon/git_repo.rs`）

- 抽出 `tree_changes_with_rewrites(repo, path, old: Option<ObjectId>, new: ObjectId)`：
  `diff_tree_to_tree` + `gix::diff::Rewrites::default()`，映射
  `Addition/Deletion/Modification → A/D/M`、`Rewrite{copy:false} → R`，
  `score = round(similarity*100)`（精确重命名 gix 不计算行统计时记 100），
  目录级 `Rewrite` 过滤，只保留 blob 叶子。
- `name_status_between` 与该 helper 共用同一映射，仅保留「两棵提交树直接 diff +
  按新路径排序」的差异；`NameStatusEntry` 收敛为 `FileChange` 别名。
- `log_with_changes`：根提交 `old=None`（全部 `A`）；合并提交仍不展开；
  其余提交调用 helper 后按新路径排序。
- 旧的 `diff_trees`（无 rewrite）保留给 `commit_numstat` / `changed_paths_between` /
  `last_change_per_path`，语义未变。

### 3.2 导入消费方

`rust_ext/src/cli/external.rs::run_git_import` 与
`rust_ext/src/daemon/job_runner.rs::exec_git_history` 均把 `change.status` 原样写入
`git_file_changes.change_type`，新增 `R` 无需改逻辑；仅更新注释披露语义：
重命名记单条 `R` + 新路径（表无 `old_path` 列，源路径不入库）。

### 3.3 porcelain（`db/db_bootstrap.py`）

- `R  old -> new` / `RM old -> new` / ` R old -> new`：保留 `old_path`，`status` 统一为 `R`；
- daemon `git.status` 仍是 `--no-renames`，只给新路径（`R  new`），无箭头时保持
  `staged-R`，不改变既有指纹/展示口径；
- `entry` 仅在重命名时追加 `old_path` 键，非重命名条目字节不变；
- capture-diff 的 `_compute_file_diff(status="R", old_path=...)` 已有 CG-G6I 通路，
  无需改动即可走 `commit_range`/`worktree` 的 old→new diff。

## 4. 验证

### 4.1 单测

```
cargo test --no-default-features --features sqlite-bundled --lib git_
→ 66 passed; 0 failed（基线 65 + 新增 1）

cargo test --no-default-features --features sqlite-bundled --lib
→ 2799 passed; 4 failed（均为本卡之前既有失败：
   graph_model_migration::compare_uses_governance_baseline_and_tolerance、
   route_matrix::test_coverage_is_248、route_matrix::test_meta_tools_length、
   task_collab::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard）

python -m pytest tests/test_bootstrap_capture.py tests/test_git_client_convergence.py tests/test_bootstrap_status.py -q
→ 90 passed
```

新增/更新用例：

- `log_with_changes_detects_renames_like_git_log_name_status`：精确重命名 `R100`
  + 相似重命名 `R(50-99)`，`(old, new)` 与 `git diff --name-status -M` 逐条对拍，
  旧路径不再出现。
- `test_parse_git_porcelain_basic`：`R  old -> new` 断言 `status="R"` + `old_path`。
- `test_bootstrap_status_parses_rename_old_path`：`R` 与 `RM` 两种行都保留源路径，
  且 `worktree="M"`。

### 4.2 部署后真实仓库对拍（gix vs git）

脚本：`$TEMP/cg_g6j_compare.py`（对每个非根提交执行
`git diff --name-status -M <c>~1 <c>` 与 daemon `git.name_status {base:c~1,head:c}`，
比较配对集合、全量 name-status 与 R 分值）。

callwarden 全 ref 历史（`git log --all`，扫描 2,281 个提交）：

| 指标 | 结果 |
| --- | --- |
| 含重命名的提交 | 8 |
| 重命名配对总数 | 51 |
| 配对集合完全一致 | 8/8（100%） |
| 全量 name-status 完全一致 | 8/8（100%） |
| R 分值与 git 完全相同 | 50/51（98.04%） |
| 分值差 ≤ 5 | 51/51（100%） |
| 分值差均值 / 最大绝对差 | 0.02 / 1 |
| 配对不一致提交 | 0 |

结论：在真实历史样本上，gix rewrite tracker 的配对决策与 git `-M` 完全一致，
分值最大仅差 1 分（单例外），满足「阈值语义 + 精确重命名一致」的既有披露范围。

### 4.3 对拍样本扩展的受阻记录（披露）

尝试对 `C:\git_work\AI-API\new-api`（82 个 rename 提交）、`C:\git_work\admin`
（68 个）与临时合成仓库扩容样本，均被 daemon 治理门禁拒绝，未取得授权也未写任何
数据库：

| 目标 | 错误 |
| --- | --- |
| `AI-API\new-api` | `E_PRINCIPAL_WORKSPACE_FORBIDDEN`：principal 未获新注册 workspace 授权 |
| `admin` | `path_forbidden`：路径属主为 `S-1-5-32-544`（Administrators 组），严格相等校验拒绝 |
| `%TEMP%\cg-g6j-fixture` | `E_ROOT_NOT_ELIGIBLE`：临时目录不允许登记为 workspace |

扩容需要写 `workspace_principal_grants`（callwarden.db）或更改目录属主，超出本卡
「不写 callwarden.db / 不改用户环境」约束，故按已授权 workspace 样本出证。

### 4.4 部署后工作区核验

- `git.worktree_diff {base:HEAD}` 在干净工作区仍返回 `count=0`，两次调用 hash 一致
  （CG-G6I 同口径，本卡未改 worktree_diff）。
- `git.name_status` 与 CG-G6I 响应形状一致：仅 R 条目携带 `old_path`/`score`。

## 5. 已知偏差与边界

1. **`git_file_changes` 无 `old_path` 列**：重命名只记单条 `R`（新路径），源路径
   不入库；需要 old→new 关系的消费方应走 `git.name_status` RPC（有 `old_path`）。
   历史导入的 `change_types` 统计会从 `D+A` 变为 `R`，属预期口径变化。
2. **daemon `git.status` 仍 `--no-renames`**：生产（daemon）模式下暂存重命名仍以
   `D old` + `A new` 两行出现，porcelain 的 `R + old_path` 只在子进程回退路径生效；
   未提交暂存重命名的 old→new diff 目前由 `git.worktree_diff`（CG-G6J-2 相似度配对）
   承担。若要让 `git.status` 直接输出 `R  old -> new`，需另开卡改造
   `overlay::worktree_status`（会影响 `git_status_hash` 指纹口径与 `worktree_diff`
   输入形状）。
3. **rename limit / 分值算法**：沿用 gix 默认（50%、limit 1000），超过 limit 时
   退化为 `D+A`（与 git 在 limit 超限时的处理一致）；分值算法为 gix 行 diff，
   与 git `diffcore-delta` 在个别提交上可差 1 分（本样本 1/51）。
4. **性能**：`log_with_changes` 现在每提交加载 index/attributes 平台并做 rewrite
   识别；`git import` 属于一次性历史导入，未做基准测试，若后续成为热路径需单独评估。

## 6. 行数门禁说明

`rust_ext/src/daemon/git_repo.rs` 改动后 **2921 行**（改动前 2844），已超
>1500 行硬阈值、逼近 3000 行灾难线。本卡为最小 diff 未拆分，建议立独立技术债卡：
按 domain 拆为 `git_repo_history.rs`（提交遍历 / name-status / numstat，约 L343-930）
与 `git_repo_diff.rs`（worktree_diff / file_diff），`git_repo.rs` 只保留 open/tree/blob
探针。拆分与本次 rename 语义无关，避免在同卡内混入大范围移动。
