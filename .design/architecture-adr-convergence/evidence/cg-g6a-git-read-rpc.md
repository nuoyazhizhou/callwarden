# CG-G6A：daemon git 只读 RPC（gix 进程内：log / last_change / merge_base / changed_paths）

- 任务：`T-1796439254296-dce4a5a0`
- 前置：CG-G5（`T-1796403590708-49688344`，已 closed）；G5 证据 §4 要求把
  `db_git.py` / `db_impact.py` / `db_ownership.py` 的 git log/show/merge-base 子进程
  收敛到 daemon（用户选定「全量收敛，含新 RPC」）。
- 本卡边界：**只加 daemon 只读 RPC 与 gix 能力**；不启用 gix `blob-diff`/`status`
  feature（diff 行数/工作区 diff 属 CG-G6B），不改 Python 消费方（属 CG-G6C），
  不改 `Cargo.toml`、`route_matrix`、MCP 工具表。

## 1. RPC 契约（只读，`/v1/rpc` 通用 dispatch）

| method | 参数 | 返回 | 旧调用等价 |
| --- | --- | --- | --- |
| `git.log` | `workspace_instance_id`（必填）、`max_commits`（默认 100，负数 `invalid_params`）、`path`（可选，单路径过滤） | `{commits:[{commit_hash,subject,author,email,timestamp}]}` | `git log -n N --format=%H\|%an\|%ae\|%at\|%s [-- <path>]` |
| `git.last_change` | `workspace_instance_id`、`paths:[str]` | `{changes:{<path>:{commit_hash,author,email,timestamp}}}`；`paths` 空返回 `{}` | 逐文件 `git log -1 --format=%H\|%an\|%ae\|%ct -- <path>` |
| `git.merge_base` | `workspace_instance_id`、`base`、`head` | `{merge_base:str\|null, is_ancestor:bool}` | `git merge-base` + `git merge-base --is-ancestor base head` |
| `git.changed_paths` | `workspace_instance_id`、`base`、`head` | `{paths:[str]}` | `git diff --name-only base...head` |

ACL：`owned_workspace(registry, peer.uid, workspace_instance_id)`（owner_uid 校验 +
archived 拒绝）→ `client_view_root` 作为仓库根；空根 fail-closed `internal_error`。
`GitRepoError` 经 `git_repo_error_to_rpc` 映射为稳定错误码
`E_GIT_REPO_NOT_FOUND` / `E_GIT_REPO_CORRUPT`，不降级、不静默返回空。

## 2. 新增 gix 能力（`rust_ext/src/daemon/git_repo.rs`）

| API | 语义 | 实现要点 |
| --- | --- | --- |
| `LogEntry` | 一条提交日志（oid/author/email/author_time/subject） | 复用 `rev_walk`（提交时间倒序） |
| `commit_log(path, rev, max_commits, path_filter)` | `git log [-n N] [-- <path>]` | 路径过滤按 TREESAME(任一父) —— 与 `last_change_per_path` 同规则 |
| `commit_count_for_path(path, rev, rel_path)` | `git log --oneline -- <path>` 行数 | `commit_log(.., usize::MAX, Some(path))` |
| `MergeBaseResult` / `merge_base_between(path, base, head)` | merge-base + 祖先关系 | `repo.merge_base`；`is_ancestor = (merge_base == base)` |
| `path_changed_at_commit` | 提交相对父提交的路径条目变化 | `entry_at` 逐级下降，根提交按“条目存在”判定 |

已知口径差（与 git 一致范围内的披露）：

1. `git log -- <path>` 默认做历史简化（TREESAME 到任一父的合并提交被省略）；
   本实现保留这类合并提交，因此**结果集合可能更宽**。对拍口径设为
   “git 命中的提交必须全部包含，计数不窄于 git”，不做逐提交相等断言。
2. 本卡无 diff 行数（numstat）与工作区 diff 能力，仍留 CG-G6B。

## 3. 接线点

| 文件 | 改动 |
| --- | --- |
| `rust_ext/src/daemon/dispatch.rs` | `DaemonStateExt` 新增 4 个默认 `method_not_found` handler；`dispatch_inner` 在 `query.commit_tasks` 之后注册 4 个显式 match 臂（位于 `is_convergence_rpc` 兜底之前） |
| `rust_ext/src/daemon/snapshot_state.rs` | 新增自由函数 `git_workspace_root` + `git_repo_error_to_rpc`；`SnapshotDaemonState` 实现 4 个 handler；参数校验：`max_commits<0` → `invalid_params`，`paths` 空 → `{changes:{}}` |

说明：`git_workspace_root` 保持为**自由函数**而非 trait 方法，避免污染
`DaemonStateExt` 公共契约（trait 只暴露 RPC 方法）。

## 4. 验收

| 命令 | 结果 |
| --- | --- |
| `cargo check --lib` | Finished，0 error |
| `cargo test --lib daemon::git_repo::tests` | **26 passed / 0 failed**（新增 3 例：`commit_log_matches_git_log_limit`、`commit_log_path_filter_matches_git_log_path`、`merge_base_between_matches_git_merge_base`） |
| `cargo test --lib daemon::` | **2287 passed / 4 failed / 1 ignored**（基线 `13ce667` 为 2284/4/1，+3 为本卡新增） |

4 处失败均为既有缺陷（与 `13ce667` 干净基线逐项一致，非本卡引入）：
`route_matrix::tests::test_coverage_is_248`、`route_matrix::tests::test_meta_tools_length`、
`graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance`、
`task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard`。

单测对拍基线（git 仅作测试夹具，生产路径零子进程）：

- `commit_log`：提交集合与顺序 = `git log -n 3 --format=%H`；`%s`/`%at` 逐值一致。
- 路径过滤：`a.rs` / `src/b.py` / `note.txt` 三路径，git 命中集合 ⊆ 实现集合，计数一致。
- `merge_base_between`：`merge_base` = `git merge-base feature main`；
  `feature` 是 `main` 祖先为 true，反向 false。

## 5. 提交卫生

本卡只改 3 个 Rust 文件 + 本证据文件。工作树存在他人未提交漂移
（`git status --porcelain` 约 432 项，含 `snapshot_state.rs` 的第三方 hunk），
提交时必须按 hunk/区域精确暂存，禁止 `git add -A`，不得回退他人漂移。

## 6. 回滚

纯代码回滚：`git revert <本卡提交>`。无 schema / 数据迁移；新 RPC 是新增方法，
旧路径仍保留直到 CG-G6C 切换消费方，因此回滚无兼容负担。
