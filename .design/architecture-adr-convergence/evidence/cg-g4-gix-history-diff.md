# CG-G4：历史 / diff / 归属切到进程内 gix —— 交付证据

- 任务：`T-1796401970624-14dbbd78`
- 前置：CG-G3（`T-1796400643985-330e4bfc`，快照对象读取切 gix）
- 规格：`.design/architecture-adr-convergence/codegraph-cutover-plan.md` 的 CG-G 系列
- 目标：把 daemon 侧三处 git 历史/diff 子进程换成 `daemon::git_repo` 的进内 gix 实现

## 1. 调用点与归属

| # | 位置 | 旧调用 | 本卡处理 |
| - | ---- | ------ | -------- |
| 1 | `job_runner.rs::exec_git_history` | `git log --format=%H\|%an\|%ae\|%at\|%s --name-status -n N` | **替换** 为 `git_repo::log_with_changes` |
| 2 | `job_runner.rs::exec_git_blame` | 逐文件 `git log -1 --format=... -- <path>`（子进程数 = 文件数） | **替换** 为一次 `git_repo::last_change_per_path` |
| 3 | `semgrep_handlers.rs::git_diff_changed` | `git diff --name-only <base>...<head>` | **替换** 为 `git_repo::changed_paths_between` |

daemon 侧至此仅剩 `snapshot_git.rs::run_git`（供 `overlay.rs` 的 `git status --porcelain=v2` 使用）
一处 git 子进程，属 gix `status` feature 范围，本卡不承诺（体积代价单独评估）。

## 2. `git_repo` 新增能力

| API | 语义等价 | 实现要点 |
| --- | -------- | -------- |
| `log_with_changes(path, rev, max)` | `git log --format=%H\|%an\|%ae\|%at\|%s --name-status` | `rev_walk` + `Sorting::ByCommitTime(NewestFirst)`（对齐 git log 默认序）；每个提交用自实现 tree diff 对比**首个父提交**；合并提交不输出变更（git 默认行为） |
| `last_change_per_path(path, rev, paths)` | `git log -1 --format=... -- <path>` | 单次 revwalk，按提交时间倒序把「相对**所有**父提交都不同」的路径归属给当前提交（git 的 TREESAME 规则），命中全部目标路径即提前结束 |
| `changed_paths_between(path, base, head)` | `git diff --name-only <base>...<head>` | `repo.merge_base(base, head)` → 对 head 做 tree diff；无共同祖先返回错误，调用方按旧行为降级为空列表 |

辅助：`diff_trees`（递归比较两个 tree，子树 oid 相同即剪枝）、`entry_at`（按路径逐级下降 O(depth)）、
`tree_entries`（`Tree::decode()`，与 CG-G3 同一非 feature 门路径）。

**未新增 gix feature**：仍为 `revision, sha1, sha256`。revwalk 由 `revision` 提供；
tree diff 用自实现递归（不启用 `blob-diff` / `tree-diff`）；merge-base 由 `revision` 提供。

## 3. 语义保持与披露

1. **状态字母**：输出 `A` / `M` / `D`。git 的 `T`（typechange，如文件↔symlink）在本实现归为 `M`——
   `git_file_changes.change_type` 只用于统计口径，无消费方按 `T` 分支；
2. **重命名**：旧命令未带 `-M`，git 也不输出 `R`，本实现同样只输出 A/D（删除 + 新增）；
3. **合并提交**：`log_with_changes` 不展开（与 git 默认一致）；`last_change_per_path` 按 TREESAME
   规则，evil merge 会被正确归属；
4. **blame 的 email**：旧实现解析后未使用（`_email`），本实现同样只写 author；
5. **blame 语义**：旧实现是「逐文件 `git log -1`」，本实现是「一次 revwalk 汇总」；
   两者对**线性历史**逐字一致（对拍用例守护），对合并历史按 TREESAME 规则判定，
   与 `git log -1 -- <path>` 的简化规则一致；
6. **部分解析器缺陷顺带修复**：旧 `exec_git_history` 用 `"\n\n"` 切分 `git log --name-status` 输出，
   但 git 只在「有变更行」时才插空行——**合并提交的头部紧跟下一个提交头部**，导致合并提交后的
   第一个提交被当成变更行丢弃。改为结构化 `CommitRecord` 后该缺陷消失。

## 4. 验收：单元测试

| 命令 | 结果 |
| ---- | ---- |
| `cargo test ... --lib git_repo::` | **23 passed / 0 failed** |
| `cargo test ... --lib job_runner::` | **5 passed / 0 failed** |
| `cargo test ... --lib semgrep` | **6 passed / 0 failed** |

对拍用例（同一夹具：c1 → c2 → (feature c3)；c4；c5 = --no-ff merge）：

| 用例 | 断言 |
| ---- | ---- |
| `log_with_changes_matches_git_log` | 提交数量、oid、作者名/邮箱/时间、主题、`status\tpath` 列表**逐项**与 `git log --name-status` 一致；合并提交 changes 为空 |
| `log_with_changes_respects_limit` | `max_commits` 生效且按提交时间倒序 |
| `last_change_per_path_matches_git_log` | `a.rs` / `src/b.py` / `note.txt` 的最后改动提交与 `git log -1 --format=%H` 一致；未提交路径不产生归属 |
| `changed_paths_between_matches_git_diff` | 与 `git diff --name-only feature...main` 一致，且等于 `["note.txt"]` |

## 5. release 产物体积

命令：`cargo build --release --no-default-features --features sqlite-bundled --bin cw-daemon`

| 指标 | 值 |
| ---- | -- |
| CG-G3 基线 | 54,011,904 字节 |
| 本卡产物 | **54,131,712 字节**（构建 10m32s，2 warnings） |
| 净增 | **+119,808 字节 ≈ +117 KiB（+0.22%）** |
| 门禁 | ≤ +3 MB ⇒ **通过** |

说明：本卡零新增 feature、仅新增 tree diff / revwalk 调用面，边际 +117 KiB 基本等于新增代码与
单态化实例化开销；不含依赖树变化。

## 6. 提交卫生

改动文件：`rust_ext/src/daemon/git_repo.rs`、`rust_ext/src/daemon/job_runner.rs`、
`rust_ext/src/daemon/semgrep_handlers.rs`、本文件。工作树存在他人未提交漂移，按 hunk 白名单选择性暂存。

## 7. 回滚

纯代码回滚 `git revert <本卡提交>`；无 schema / 数据迁移。

## 8. 遗留

- `overlay.rs` 的 `git status`（需 gix `status` feature）：单独评估；
- CG-G5：CLI + Python 侧 git 子进程。

## 9. 更正（append-only）：选择性暂存缺陷与 CG-G4F 修复

本节为事后追加的事实更正，**不修改**上文任何已提交结论。

### 9.1 缺陷

本卡提交 `4de8a1f` 使用「`git diff -U0` + 旧行号白名单」选择性暂存（工作树有他人未提交漂移，
禁止整文件 add）。暂存脚本漏选了 `exec_git_history` 的插入 hunk

```text
@@ -819,0 +909,5 @@
+        let now = ...
+        let rel_paths = ...
+        let owners = ...
```

并把其中 4 行误插到 `exec_codeowners` 尾部。结果：提交 `4de8a1f` 在**默认 features** 下不可编译
（`E0425: cannot find value owners` / `E0425: cannot find value now` / `E0382: borrow of moved value: files`）。

**为什么本卡测试没发现**：本卡的验收构建/测试命令是
`--no-default-features --features sqlite-bundled`，与生产/部署构建（默认 features）不是同一 feature 集，
且 `cargo test --lib` 走的编译单元不含该分支的默认 feature 路径。

### 9.2 发现与修复

- 发现于 CG-D1 首次部署（构建 exit=101，日志
  `~/.callwarden/runtime/evidence/20261205-012446-0f83d9ab8ce7-21593b11-build.log`）；
- 修复卡：CG-G4F `T-1796405799412-8a763c38`（closed），以 HEAD blob 为基线补 5 行、删 4 行，
  经 `git update-index --cacheinfo` 落 index（不动工作树），提交 `49ca6d6`；
- 复验：干净 worktree 在 `49ca6d6` 用**默认 features** 构建通过，随后部署成功。

### 9.3 教训（流程）

按 hunk 暂存后，必须在**干净 worktree + 默认 features** 至少构建一次再声明完成；
`--no-default-features` 的测试通过不能替代默认 features 的编译验证。

