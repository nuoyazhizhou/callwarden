# CG-G6I：rename 检测增强（name_status / worktree_diff / file_diff old_path）

- 任务：`T-1796464651239-0caec178`
- 执行者：`trae-executor / inst-1793414579172-exec / sess-cg-g6i-20261205`
- 代码提交：`891ecb5`
- 部署 runtime：`20261205-180754-80579e367c0a-a3bd7a46`（daemon PID 2592）
- 二进制：`cw-daemon.exe sha256 = 2488546c56ccb442b05464b8df5ae6e1cd9a40a6ec38be8c5edea3427081a655`
  （上一 runtime `20261205-170758` 为 `a07c1a6d…305e`）

## 1. 背景

CG-G6G（`cg-g6g-diff-rpc-convergence.md`）把 `git.name_status` / `git.worktree_diff` /
`git.file_diff` 收敛为进程内 gix 只读 RPC，并在证据中**披露**：三个 RPC 都不做 rename
检测，重命名呈现为旧路径 `D` + 新路径 `A`，与 `git diff --name-status` 的默认行为
（`diff.renames = true`，精确重命名 `R100`）不一致。本卡补齐该缺口。

## 2. 契约变化（仅新增可选字段，向后兼容）

| RPC | 新增 | 说明 |
| --- | --- | --- |
| `git.name_status` | `files[].status` 可含 `R`；新增可选 `files[].old_path` / `files[].score` | 非重命名条目**不携带**新键（键序与 CG-G6F 完全一致）；`score` 为 0-100 整数，精确重命名恒 100 |
| `git.worktree_diff` | 新增可选 `files[].old_path`；`status` 可含 `R` | 仅「内容完全一致的已跟踪重命名」（`git mv` 已暂存）合并为 `R100`；`hash` 仅对重命名条目追加 `old_path` 键，非重命名状态的指纹字节不变 |
| `git.file_diff` | 新增可选请求参数 `old_path`，响应新增可选 `old_path` | `commit_range` / `worktree` 模式下 old 侧从 `old_path` 取内容，header 渲染为 `diff --git a/<old> b/<new>`；`untracked` 模式忽略该参数 |

`git.log` / `log_with_changes`（`FileChange`）**未改动**，仍不做 rename 检测（见 §5）。

## 3. 实现

### 3.1 `git.name_status`（`git_repo.rs::name_status_between`）

- 改用 `Repository::diff_tree_to_tree(Some(old), Some(new), Some(Options))`，并注入
  `gix::diff::Rewrites::default()`：similarity 阈值 50%、rename limit 1000、不检测
  copy、不跟踪空文件——与 git 默认 `-M` 口径一致（`gix` 的 `status` feature 已包含
  `blob-diff`，**未新增** Cargo 依赖或 feature）。
- 映射 `ChangeDetached`：`Addition/Deletion/Modification → A/D/M`；
  `Rewrite { copy: false } → R`，`old_path = source_location`，
  `score = diff.map(|s| round(s.similarity * 100)).unwrap_or(100)`
  （精确重命名 gix 不计算行统计，按 git 口径记 100）。
- 目录重命名：gix rewrite tracker 会额外产出 `entry_mode.is_tree()` 的 tree 级
  `Rewrite`，本实现过滤，只保留 blob 叶子（git `--name-status` 同样只列文件）。
- 输出按**新侧路径**升序，保证字节稳定。

### 3.2 `git.worktree_diff`（`git_repo.rs::worktree_diff`）

- 现状：只覆盖已跟踪文件（排除纯 untracked），`gix status` 的 tree-index rename 跟踪
  已显式关闭，因此 staged rename 呈现 `D old` + `A new`。
- 本卡在清单生成后做**精确重命名配对**：按路径顺序扫描删除项，与首个未被消费、内容
  字节完全一致的新增项合并为一条 `status = R`、`old_path = 旧路径`，保留 `old_oid`
  （base blob）与 `new_sha256`（工作树内容）。空文件不参与配对（git 默认不跟踪空文件
  重命名）；同内容多候选时按路径顺序贪心，结果确定。
- 纯工作树 `mv`（新路径仍 untracked）不配对，与 `git diff HEAD` 一致。
- 指纹 payload：`[{path,status,old_oid,new_sha256}]`，仅重命名条目追加 `old_path`，
  因此非重命名工作区的 `hash` 与 CG-G6F 完全相同（无全量指纹漂移）。

### 3.3 `git.file_diff`（`git_repo.rs::file_diff`）

- 新增 `old_path: Option<&str>` 参数（在函数内再次 `normalize_repo_rel_path` 校验）；
  `commit_range` / `worktree` 的 old 侧改用该路径，未提供时回落到 `rel_path`。
- header：`old_path != rel_path` 时 `diff --git a/<old> b/<new>`，`--- a/<old>`；
  `D` 分支的 `---` 也使用 old 侧路径；`untracked` 模式忽略 `old_path` 并在响应中
  不回填（语义无 old 侧）。
- 与 git 的差异仅在文本形式：git 会输出 `similarity index / rename from / rename to`
  三行，本 RPC 不输出（语义等价，只用于行级 diff 消费）。

### 3.4 Python 消费方（`db/db_bootstrap.py`）

- `_get_git_diff_files_via_daemon`：重命名条目映射 `old_path`；其余条目形状不变。
- `_get_git_diff_files` 子进程回退：修正既有缺陷——原实现只按 `\t` 切一刀，把
  `R100\told\tnew` 的 `old\tnew` 当成单一路径；现改为按 tab 解析三段并把状态归一化为
  首字母（`R100 → R`），与 daemon 契约一致。
- `_compute_file_diff` / `_file_diff_via_daemon`：新增 `old_path` 透传（`untracked`
  模式不发送）；`task_capture_diff` 循环使用 `f.get("old_path", "")`。
- `status = R` 的 `change_type` 归入 `modified`（既有映射未变）。

## 4. 验证

### 4.1 单测

```
cargo test --no-default-features --features sqlite-bundled --lib git_
→ 65 passed; 0 failed（基线 62 + 新增 3）

python -m pytest tests/test_git_client_convergence.py -q
→ 34 passed（基线 31 + 新增 3）

python -m pytest tests/test_bootstrap_capture.py tests/test_bootstrap_status.py -q
→ 55 passed
```

新增 Rust 用例：

- `name_status_detects_renames_like_git`：精确重命名 `R100` + 相似重命名（50-99），
  重命名配对 `(old, new)` 与 `git diff --name-status` 全等，旧路径不再出现。
- `worktree_diff_detects_exact_staged_rename_as_r100`：`git mv` 合并为单条 `R`，
  `old_path`/`old_oid` 保留；未 add 的工作树 mv 仍为 `D`；hash 连续两次一致。
- `file_diff_old_path_renders_rename_diff`：`a/old b/new` header、`±` 行正确；
  不提供 `old_path` 时同路径按 `A` 处理（旧行为）。

新增 Python 用例：

- RPC `status=R + old_path` 映射；非重命名条目形状不变。
- 子进程回退解析 `R100\told\tnew`。
- `_compute_file_diff(status="R", old_path=...)` 透传参数到 `git.file_diff`。

### 4.2 部署后真实工作区对拍

以仓库内真实重命名提交 `63f47b1`（`docs/role-loop-templates/角色提示词模版.md`
→ `archive/docs-legacy/角色提示词模版.md`）为样本：

```
git.name_status {base: 63f47b1~1, head: 63f47b1}
rpc_renames = [('docs/role-loop-templates/角色提示词模版.md',
                'archive/docs-legacy/角色提示词模版.md', 100)]
git_renames = [同上]
rename_pairs_equal True
non_rename_shape_ok True            # 非 R 条目无 old_path / score

git.file_diff {mode: commit_range, base: 63f47b1~1, head: 63f47b1,
               path: archive/docs-legacy/角色提示词模版.md,
               old_path: docs/role-loop-templates/角色提示词模版.md}
→ diff = "diff --git a/docs/.../角色提示词模版.md b/archive/docs-legacy/角色提示词模版.md
          --- a/docs/... -+++ b/archive/..." ，hunk 数 0
git diff -M 同区间同路径 → "similarity index 100%" + rename from/to，无 hunk（语义一致）

git.worktree_diff {base: HEAD}（干净工作区）
→ count 0；两次调用 hash 一致 sha256:4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945
task_snapshot.get_dirty_diff_hash（禁用 subprocess.run）→ 同一 hash，零子进程
```

### 4.3 证据边界

`worktree_diff` 的 rename 配对在干净工作区无样本可测（无 dirty 文件），其
`git mv` 场景由 Rust 单测（真实 git 子进程对照）覆盖；部署后 RPC 与单测走同一函数。

## 5. 已知偏差与边界（披露）

1. **相似度分值算法**：`score` 来自 gix rewrite tracker（行相似度），与 git
   `diffcore-rename` 的分值在**部分重命名**场景可能相差若干分；重命名**配对决策**在
   多候选歧义时可能与 git 不同（gix 文档明确其算法比 git 简单）。精确重命名
   （oid 相同）恒为 `R100`，与 git 一致。
2. **worktree_diff 仅精确重命名**：已暂存且内容有改动的重命名仍呈现 `D + A`
   （工作树侧无法用 tree rewrite tracker 计算相似度，且不引入 untracked 候选）。
3. **未提交的纯工作树 mv**：`git status` 层（`_parse_git_porcelain`）仍按
   `staged-R`/`untracked` 输出，不带 `old_path`；capture-diff 主要走
   `name_status`（提交区间），不受影响。
4. **name_status 现在需要 index/attributes 平台**：`diff_tree_to_tree` 会加载
   `.git/index` 与 attributes（gix `Mode::ToGit`）。index 损坏时该 RPC 现在 fail-closed
   报错，而 CG-G6G 版本只读两棵树不会失败。
5. **git.log 未增强**：`log_with_changes` 仍输出 `D + A`，供文件历史/影响面消费方
   保持既有语义；如需对齐 `git log --name-status` 的 `R`，另开卡。
