# CG-G6G 证据：diff 子进程收敛（git.name_status / git.worktree_diff / git.file_diff）

- 任务：`T-1796460656621-fadc2350`（CG-G6G：diff 子进程收敛）
- 代码提交：`b98663a`（6 文件，+1220/−31）；台账：`d6869af`
- 部署 runtime：`20261205-170758-d6869af86af1-cf3c9637`（HEAD `d6869af`）
- 采集时间：2026-12-05 17:22:41（Asia/Shanghai）

## 1. 交付内容

### 1.1 Rust daemon（3 个只读 RPC，进程内 gix，零子进程）

| RPC | 参数 | 返回 |
| --- | --- | --- |
| `git.name_status` | `base`, `head` | `{base, head, files:[{path,status:"A\|M\|D"}], count}`，按 path 升序 |
| `git.worktree_diff` | `base`（默认 `HEAD`） | `{base:<sha>, count, hash:"sha256:…", files:[{path,status,old_oid,new_sha256,binary}]}` |
| `git.file_diff` | `mode`, `base`, `head`（默认 `HEAD`）, `path`, `context`（默认 3）, `max_chars`（默认 200000） | `{path, mode, status, diff, truncated, binary}` |

实现位置：

- `rust_ext/src/daemon/git_repo.rs`：`name_status_between`(792)、`worktree_diff`(847)、`file_diff`(944)、
  `normalize_repo_rel_path`(1058)、`worktree_file_bytes`(1087)、`unified_diff_hunks`(1141)；
  复用既有 `diff_trees` / `entry_at` / `blob_bytes` / `looks_binary`，diff 算法用既有依赖 `gix-imara-diff`。
- `rust_ext/src/daemon/snapshot_state.rs`：`handle_git_name_status`(2169)、`handle_git_worktree_diff`(2198)、
  `handle_git_file_diff`(2230)；ACL 走 `git_workspace_root`，错误经 `git_repo_error_to_rpc`。
- `rust_ext/src/daemon/dispatch.rs`：三条路由（3800-3802）+ trait 默认 `method_not_found`（943/953/963）。

语义要点：

- `worktree_diff` 对齐 `git diff HEAD`：仅已跟踪文件（排除 untracked），staged + unstaged 合并；
  `hash` = 按 path 排序的 `[{path,status,old_oid,new_sha256}]` 固定键序紧凑 JSON 的 sha256；
- `file_diff` 文本为 `diff --git a/p b/p` + `---`/`+++`（新增/删除用 `/dev/null`）+ `@@ -a,b +c,d @@`
  hunk（1-based），**语义等价而非逐字节一致**；二进制返回空 diff 且 `binary=true`；
- 路径安全：拒绝绝对路径 / UNC / 盘符 / `.` / `..`，工作树读取 canonicalize 后必须仍在仓库根内（fail-closed）。

### 1.2 Python 消费方（RPC 优先 + 原回退链）

| 位置 | 改动 |
| --- | --- |
| `db/task_snapshot.py::get_dirty_diff_hash` | 优先 `git.worktree_diff`（校验 `^sha256:[0-9a-f]{64}$`），异常回退 `git diff HEAD` |
| `db/db_bootstrap.py::_get_git_diff_files` | `git.merge_base`（还原 `base...HEAD` 三点语义）→ `git.name_status`，异常回退 `--name-status` |
| `db/db_bootstrap.py::_compute_file_diff` | 新增 `_file_diff_via_daemon`：A/M/R+base → `commit_range`；无 base → `worktree`；untracked → `untracked`；二进制（`binary=true`）视为未命中以保留子进程 `Binary files ... differ` 文本 |

## 2. 测试证据

```
cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features sqlite-bundled --lib git_
62 passed; 0 failed; 0 ignored; 2738 filtered out
```

新增 Rust 用例（`git_repo.rs` tests）：

| 用例 | 断言 |
| --- | --- |
| `name_status_matches_git_diff_and_is_sorted` | A/M/D + 路径升序，且与 `git diff --name-status HEAD~1 HEAD` 完全一致 |
| `worktree_diff_covers_staged_and_unstaged_and_excludes_untracked` | staged/unstaged/删除均覆盖、untracked 排除、文件集合等于 `git diff --name-only HEAD`、连续两次 hash 相同、内容变更后 hash 变化 |
| `file_diff_commit_range_worktree_untracked_and_binary` | commit_range 含 `-old`/`+new`、untracked 头为 `--- /dev/null`、二进制 `binary=true` 且 diff 为空 |

```
python -m pytest tests/test_git_client_convergence.py -q          → 31 passed
python -m pytest tests/test_bootstrap_capture.py tests/test_bootstrap_status.py -q → 55 passed
```

新增 Python 用例（`tests/test_git_client_convergence.py` §7，7 条）：RPC 命中且零子进程、RPC 异常回退
（回退 hash 与子进程口径一致）、`merge_base`→`name_status` 顺序与参数、A/M/D 映射、三 mode 映射、回退链可取到 `+` 行。

## 3. 部署与真实工作区对拍

```powershell
pwsh -File .\scripts\refresh_shared_runtime.ps1 -TaskId T-1796460656621-fadc2350 -RunSmokeTests:$false
```

| 项 | 值 |
| --- | --- |
| runtime 版本 | `20261205-170758-d6869af86af1-cf3c9637` |
| status / error / rollback | `passed` / `null` / `false` |
| 旧 daemon | PID 41132，`shutdown_rpc` drain 退出 |
| 新 daemon | PID **22344**（`runtime/current`） |
| 二进制 sha256 / 体积 | `a07c1a6df3dd163220a102e254506aba03657986b0ad7400c34745539fa9305e` / 56,012,800 B（较 G6H 版 +61,952 B） |
| 部署证据 | `C:\Users\wanpi\.callwarden\runtime\evidence\20261205-170758-d6869af86af1-cf3c9637.json` |

真实工作区实测（脚本把 Python 侧 `_run_git` 替换为抛错以证明零子进程）：

```
name_status 1 equal True
  rpc [('cw_task_commit_ledger.json','M')]  git [('cw_task_commit_ledger.json','M')]
worktree_diff count 0 hash_stable True hash sha256:4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945
  base_is_sha True
file_diff status M binary False truncated False
  line_counts rpc (27,3) git (27,3)
_get_git_diff_files rpc_only 7
_compute_file_diff rpc_only chars 1900 has_plus True
dirty_diff_hash sha256:4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945
```

- `git.name_status` 与 `git diff --name-status HEAD~1 HEAD` 完全一致；
- `git.worktree_diff` 在干净工作区返回 count=0，连续两次 hash 稳定；
- `git.file_diff` 的 +/- 行数与 `git diff HEAD~2..HEAD -- db/task_snapshot.py` 完全一致（27/3）；
- 三个 Python 入口在禁用子进程后仍全部返回，确认生产路径已命中 RPC。

## 4. 口径披露（一次性变化）

| 项 | 披露 |
| --- | --- |
| `dirty_diff_hash` / `workspace_scan_runs.git_status_hash` 同类指纹 | 从「diff 文本 sha256」变为「结构化变更清单 sha256」；干净工作区的值由 `sha256(b"")` 变为 `sha256("[]")`=`4f53cda1…`。该字段只写不读（快照相等性由同一版本代码生成，无跨版本比较），属一次性基线指纹变化 |
| rename 检测 | `name_status` / `worktree_diff` 不做 rename 检测：重命名呈现为旧路径 `D` + 新路径 `A`（子进程 `git diff` 会给 `R100\told\tnew`）；`_get_git_diff_files` docstring 已披露 |
| diff 文本格式 | `file_diff` 与 `git diff` 语义等价但不逐字节一致（无 `index`/`similarity` 行，hunk 边界按 imara Myers + 3 行上下文生成）；二进制文件仍回退子进程以保证 `Binary files ... differ` 文本不变 |
| 换行/末行 | 未实现 `\ No newline at end of file` 标记；内容行本身完整 |

## 5. 复现命令

```powershell
cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features sqlite-bundled --lib git_
python -m pytest tests/test_git_client_convergence.py tests/test_bootstrap_capture.py tests/test_bootstrap_status.py -q
python $env:TEMP\g6g_live_parity.py     # 真实工作区对拍脚本（部署后运行）
```

## 6. 遗留

| 项 | 说明 |
| --- | --- |
| rename 检测 | 如后续需要 R/C 状态，可在 `diff_trees` 上加相似度配对；当前由 A/D 表达被下游 `_compute_file_diff` 正确处理 |
| `git.file_diff` 未命中路径 | `commit_range` 两侧都不存在 → handler 返回 `invalid_params`（fail-closed），Python 侧按回退处理 |
| 注释标签 | `git_repo.rs` / `snapshot_state.rs` 新增测试段的注释写成了 “CG-G6F”，属标签笔误，不影响行为 |
