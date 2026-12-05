# CG-G6B：daemon 行级 diff 能力（numstat / changed_lines，imara-diff 进程内）

- 任务：`T-1796440646162-ee9e3c44`
- 前置：CG-G6A（`T-1796439254296-dce4a5a0`，已 closed，提供 `git.log` / `git.last_change` /
  `git.merge_base` / `git.changed_paths`）。本卡补齐 G5 遗留清单中唯一需要 diff 算法的两项：
  `git show --numstat`（行数）与 `git show <commit> -- <file>`（符号级变更行范围）。
- 边界：仅 Rust 侧 diff 能力与 RPC；不切换 Python 消费方（CG-G6C），不动 `route_matrix`/MCP 工具表。

## 1. 依赖决策

| 项 | 决策 |
| --- | --- |
| crate | `gix-imara-diff = "0.3.2"`（tuna 索引解析到 **0.3.4**） |
| 理由 | 与 `gix-diff 0.70`（gix 0.90 依赖）使用**同一 fork**，避免引入第二份 diff 实现；`hashbrown` 复用 lock 中既有 0.17.1，无重复版本 |
| 未采用 | gix 的 `blob-diff` feature：会拉入 `attributes → gix-filter / gix-pathspec / gix-attributes / gix-submodule / command` 整条链，体积风险不可控 |
| 算法 | `Algorithm::Myers`，对齐 git 默认 `--diff-algorithm=myers` |

`Cargo.lock` 仅新增 1 个 package（+11 行），无其他版本漂移。

## 2. 新增 gix 能力（`rust_ext/src/daemon/git_repo.rs`）

| API | 语义 | 对齐 git 的实现要点 |
| --- | --- | --- |
| `NumStat` | 单文件 numstat 行（path/status/added/deleted/binary） | — |
| `commit_numstat(path, commit)` | `git show --numstat --format= <commit>` | 相对**首父**；根提交相对空树；合并提交按首父（实测 git 2.4x `show --numstat` 对 merge 输出首父差异，`--diff-merges=off` 才为空，本实现与默认一致） |
| `changed_line_ranges(path, commit, rel)` | `git show -U0 --format= <commit> -- <path>` 的 `+` 行号 | 新侧 1-based 闭区间；删除型 hunk（after 空）不产出区间；二进制与空路径返回空 |
| `commit_and_parent_trees` / `blob_bytes` | 提交 tree + 首父 tree，blob 内容读取 | 首父语义与 `log_with_changes` 一致 |
| `looks_binary` | 二进制判定 | 前 8000 字节含 NUL（git 同口径）→ numstat 记 `-`（added/deleted = 0） |
| `line_diff` / `line_counts` / `line_ranges` | 行级 diff 与统计 | 行 token（`&[u8]` 的 `ByteLines`），计数 = 各 hunk `after.len()` / `before.len()` 之和 |

## 3. RPC 契约

| method | 参数 | 返回 |
| --- | --- | --- |
| `git.numstat` | `workspace_instance_id`、`commit`（必填） | `{commit, files:[{path,status,added,deleted,binary}]}` |
| `git.changed_lines` | `workspace_instance_id`、`commit`、`path`（必填） | `{commit, path, ranges:[{start,end}]}`（1-based 闭区间） |

ACL 与错误映射复用 CG-G6A：`git_workspace_root`（`owned_workspace` + `client_view_root`，空根
`internal_error`）+ `git_repo_error_to_rpc`（`E_GIT_REPO_NOT_FOUND` / `E_GIT_REPO_CORRUPT`）。
接线：`dispatch.rs` 增加 2 个 trait 默认方法 + 2 个显式 match 臂（位于 convergence 兜底之前）。

## 4. 验收

| 命令 | 结果 |
| --- | --- |
| `cargo check --lib` | Finished，0 error |
| `cargo test --lib daemon::git_repo::tests` | **29 passed / 0 failed**（新增 3 例） |
| `cargo test --lib daemon::` | **2290 passed / 4 failed / 1 ignored**（G6A 基线 2287/4/1，+3 为本卡新增） |
| `cargo build --release --bin cw-daemon` | 完成（11m32s，2 个既有 warning） |
| 体积门禁 | 54,225,408 字节 vs CG-D1F 基线 54,131,200 字节 → **+94,208 字节（+92 KB）**，远低于 +3 MB 门禁（该差值同时包含 CG-G6A 的 RPC 代码） |

单测对拍（git 仅作测试基线，生产路径零子进程）：

| 用例 | 对拍口径 | 结果 |
| --- | --- | --- |
| `commit_numstat_matches_git_show_numstat` | `git show --numstat --format= HEAD` 全字段；二进制 `bin.dat` 断言 `-/-` | 一致 |
| `changed_line_ranges_match_git_diff_u0` | `git show -U0 --format= HEAD -- a.txt` 的 `+` 行号；期望 `[(2,2),(5,5)]` | 一致 |
| `commit_numstat_merge_commit_uses_first_parent_like_git` | merge 提交与 `git show --numstat` 首父输出 | 一致 |

4 处既有失败与基线逐项一致（非本卡引入）：`route_matrix::tests::test_coverage_is_248`、
`route_matrix::tests::test_meta_tools_length`、
`graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance`、
`task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard`。

## 5. 提交卫生

改动 6 个文件：`rust_ext/Cargo.toml`、`rust_ext/Cargo.lock`、`rust_ext/src/daemon/git_repo.rs`、
`rust_ext/src/daemon/dispatch.rs`、`rust_ext/src/daemon/snapshot_state.rs`、本证据文件。
`snapshot_state.rs` 工作树存在他人未提交漂移，仅按 hunk 精确暂存本卡 41 行（纯新增），
未吸入也未回退他人改动；禁止 `git add -A`。

## 6. 回滚

纯代码回滚：`git revert <本卡提交>`。移除 `gix-imara-diff` 依赖即可回到 CG-G6A 能力集；
无 schema / 数据迁移；Python 尚未切换（CG-G6C），回滚无消费方兼容负担。
