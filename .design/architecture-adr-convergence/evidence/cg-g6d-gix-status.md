# CG-G6D：gix 进程内 status（overlay 变更路径 + capture-diff 状态收集）

- 任务：`T-1796449205970-eae4499c`
- 前置：CG-G6A（`T-1796439254296-dce4a5a0`）、CG-G6B（`T-1796440646162-ee9e3c44`）、
  CG-G6C（`T-1796443613820-e4ca4054`，均已 closed）。
- 边界：本卡只收敛**状态收集**（`git status`）两处子进程：`daemon::graph_store::overlay`
  的 `refresh_overlay` 与 `cli::task` 的 `collect_workspace_changes`。
  `get_dirty_diff_hash`（`git diff HEAD`）与 `git diff --name-status <base>`
  属 diff 内容能力，不在本卡范围。
- 允许路径（Contract `TC-T-1796449205970-eae4499c`）4 项：`rust_ext/Cargo.toml`、
  `rust_ext/src/daemon/graph_store/overlay.rs`、`rust_ext/src/cli/task.rs`、本证据文件。

## 1. 依赖决策

| 项 | 决策 |
| --- | --- |
| feature | `gix` 追加 `status`（`default-features = false` 不变） |
| 隐式依赖 | `status` 隐式带 `dirwalk` / `index` / `blob-diff`（`blob-diff` 已在 CG-G6B 引入同一 fork 的 diff 实现，无第二份算法） |
| Cargo.lock | 新增 `gix-status 0.37.0` 及其 dirwalk 链，共 +147 行，无既有版本漂移 |
| 未采用 | 在 `daemon::git_repo` 增补 status API：该文件不在本卡 `allowed_edit_scope` 内；为免复制实现，`worktree_status` 落在 `daemon::graph_store::overlay`（`pub mod`，CLI 直接复用同一函数） |

## 2. 新增 API（`rust_ext/src/daemon/graph_store/overlay.rs`）

| 项 | 语义 |
| --- | --- |
| `StatusEntry { rel_path, index, worktree, untracked }` | 一条状态：`rel_path` 恒 `/` 分隔；`index`/`worktree` 等价 porcelain v1 的 `X`/`Y` |
| `StatusEntry::xy() -> (char, char)` | 未跟踪恒 `('?','?')`，否则空侧为 `' '` |
| `StatusEntry::porcelain_v1_line()` | `XY <path>`，供 `cli::task` 重建 `git_status_hash` 文本 |
| `worktree_status(root) -> Result<Vec<StatusEntry>, OverlayError>` | `gix::discover` + `status(Discard)`；失败映射既有 `E_OVERLAY_FAILED`（不明文降级） |

gix 配置与 git 选项的对应：

| porcelain v1 选项 | gix 配置 |
| --- | --- |
| `--untracked-files=all` | `.untracked_files(gix::status::UntrackedFiles::Files)`（逐个文件，不折叠目录） |
| `--no-renames`（index↔worktree） | `.index_worktree_rewrites(None)` |
| `--no-renames`（tree↔index） | `.tree_index_track_renames(TrackRenames::Disabled)` |
| 忽略规则 | gix dirwalk 求值 `.gitignore` / `.git/info/exclude` / `core.excludesFile`，不列出 |
| 同路径既暂存又有工作区改动 | 以 `BTreeMap` 按路径合并为一行 `XY`（与 porcelain v1 一致） |

状态字符映射（`Item` → `X`/`Y`）：

- `Item::TreeIndex`：`Addition → A`、`Deletion → D`、`Modification → M`、
  `Rewrite { copy } → C | R`；
- `Item::IndexWorktree`（`summary()`）：`Removed →  D`、`Added → 未跟踪`、
  `Modified → M`、`TypeChange → T`、`Renamed → R`、`Copied → C`、
  `IntentToAdd →  A`（实测 git 对 `git add -N` 亦报 ` A`）、`Conflict → UU`、
  `None`（`NeedsUpdate`，非真实变更）跳过。

输出按路径字典序排序，同一工作区状态多次调用字节稳定（`git_status_hash` 依赖）。

## 3. 消费方改造

| 文件 | 改动 |
| --- | --- |
| `daemon/graph_store/overlay.rs` | `refresh_overlay` 的变化路径集合改由 `worktree_status` 提供；删除 `parse_status_porcelain_v2` 与 `run_git` 依赖；忽略规则 + 语言过滤、磁盘存在性驱动、mtime+size 跳过、剪除逻辑均不变 |
| `cli/task.rs` | `collect_workspace_changes` 的 status 收集改由 `worktree_status` 提供；新增 `status_from_entry` 保持旧口径（`untracked` / `staged+worktree` / `staged-X` / `worktree-Y` / `modified`）；删除 `parse_git_porcelain_line`；非 git 分支与 `rev-parse --is-inside-work-tree` 守卫不变；`git diff --name-status <base>` 保持子进程（tree diff，范围外） |

## 4. 语义对拍

单测 `daemon::graph_store::overlay::tests::worktree_status_matches_git_porcelain_v1`：
同一临时仓库上构造 **同路径暂存+工作区改动（`MM`）、工作区删除（` D`）、暂存新增（`A `）、
未跟踪（`??`）、`git add -N`（` A`）、被忽略文件（`*.tmp`）、含空格路径**，
断言 `worktree_status` 渲染的 `XY <path>` 与 `git status --porcelain=v1 -z
--untracked-files=all` 的 NUL 记录**排序后逐行相等**，且忽略文件不进入集合。

其他语义钉：

- `worktree_status_non_git_dir_errors` / `non_git_dir_errors`：非 git 目录 fail-closed 为
  `E_OVERLAY_FAILED`；
- `overlay_*` 既有 6 条用例（未跟踪+修改、删除、剪除、mtime+size 跳过、忽略/语言过滤、hash 敏感）
  全部走新的 gix 路径并通过；
- `status_from_entry_matches_porcelain_v1_semantics` 钉住 capture-diff 的状态字符串口径。

**非 UTF-8 路径**：Windows NTFS 文件名为 UTF-16，无法构造非法 UTF-8 路径，故本机不可对拍；
两侧（旧 `parse_status_porcelain_v2` 与新 `worktree_status`）同样使用
`String::from_utf8_lossy`，lossy 口径未变，偏差面为零（Linux 上仍为 lossy，披露）。

## 5. 体积

| 阶段 | 基线二进制 | 被测二进制 | 增量 | 门禁 |
| --- | --- | --- | --- | --- |
| 预检（干净部署树 `C:\git_work\cw-deploy\callwarden`，git e89b558，仅 Cargo.toml 加 `status`） | 54,225,408 B | 54,272,000 B | +46,592 B（+0.086%） | ≤ +3MB ✅ |
| **最终树（主工作树，同命令同 feature 集，判定口径）** | **54,225,408 B** | **55,939,072 B** | **+1,713,664 B（+3.16%）** | **≤ +3MB ✅** |

- 最终树命令：`cargo build --release --bin cw-daemon`（11m15s，2 个既有 warning），基线
  54,225,408 B 为 CG-G6B 用**同一命令**产出的 release 产物，故为可比口径。
- 两次测量差异披露：预检（部署树增量重建，仅 Cargo.toml 变更）测得 +46,592 B，最终树
  （主树全量重建，含本卡代码）测得 +1,713,664 B。`status` 隐式拉入
  `gix-dir` / `gix-ignore` / `gix-pathspec` / `gix-attributes` / `gix-filter` 等
  dirwalk 与 blob-diff 链，最终树数字更接近真实链接结果；本卡以**较大值**作为门禁判定口径
  （+1.63MB ≤ +3MB），预检值仅作前置可行性信号。

## 6. 验收命令与结果

| 命令 | 结果 |
| --- | --- |
| `cargo check --lib` | ✅ 通过（59s） |
| `cargo test --no-default-features --features sqlite-bundled --lib overlay::tests` | ✅ 9 passed |
| `cargo test --no-default-features --features sqlite-bundled --lib cli::task` | ✅ 42 passed（含 `capture_diff_dry_run_is_read_only_and_apply_is_atomic`） |
| `cargo test --no-default-features --features sqlite-bundled --lib daemon::` | 2291 passed / 4 failed / 1 ignored；4 项失败与本卡前基线**完全一致** |
| `cargo build --release --bin cw-daemon` | ✅ 完成（11m15s，2 个既有 warning）；体积见 §5 |

4 项既有失败（与本卡无关，基线同集）：

1. `daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance`
2. `daemon::route_matrix::tests::test_coverage_is_248`
3. `daemon::route_matrix::tests::test_meta_tools_length`
4. `daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard`

## 7. 披露与遗留

1. **`git_status_hash` 数值变化**：`workspace_scan_runs.git_status_hash` 现由
   `StatusEntry::porcelain_v1_line` 重建的 status 文本参与哈希；文本已不含 git 的引号/重命名
   原路径等细节，故同状态下哈希值与旧值不同。该列只写不读（Rust/Python 均无比较方），
   语义桶（dirty/clean 判定来源）不变。
2. **仓库粒度**：gix status 恒按仓库根出状态；`git status` 在子目录运行时只列 cwd 之下。
   workspace root 均为注册的仓库根（`workspace.register` 校验），差异面不触发；
   若未来允许子目录 workspace，需加 pathspec。
3. **Python 侧仍在起子进程**：`db/db_bootstrap.py::_compute_git_status_hash`
   （bootstrap drift 口径，独立于 `workspace_scan_runs`）与 `get_dirty_diff_hash`
   （`git diff HEAD`）属后续卡范围。
4. **子模块**：保持 gix 默认 `Submodule::AsConfigured`，与 `git status` 一致地报告子模块改动；
   未做额外禁用。
