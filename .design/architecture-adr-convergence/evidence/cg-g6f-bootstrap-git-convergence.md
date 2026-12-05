# CG-G6F 证据：Python git 子进程收敛（db_bootstrap head/status）

- 任务：`T-1796455210432-f0bffe94`（CG-G6F：Python git 子进程收敛（db_bootstrap head/status））
- 仓库 HEAD：`ddbbff9de7e80f8b1c909692337e33593454c26c`（`ddbbff9`）
- 采集时间：2026-12-05 15:36:52（Asia/Shanghai）
- 前置卡片：CG-G6C（Python 消费方切 RPC/纯文件）、CG-G6D（gix 进程内 status）、CG-G6E（`git.status` 只读 RPC）

## 1. 改动范围（allowed paths）

| 文件 | 改动 |
| --- | --- |
| `db/db_bootstrap.py` | `_get_git_head` 改纯文件 `read_git_head_sha`；`_get_git_status_porcelain` 优先 `git.status` RPC，异常回退子进程；`_compute_git_status_hash` 增量口径披露 |
| `tests/test_git_client_convergence.py` | 新增第 6 段（CG-G6F）7 个用例 |

排除项（另开 Card CG-G6G，本卡未触碰）：

- `db/task_snapshot.py::get_dirty_diff_hash` 仍为 `git diff HEAD`（无 diff 内容 RPC）；
- `db/db_bootstrap.py::_get_git_diff_files` / `_compute_file_diff` 仍为 `git diff` 子进程；
- `rust_ext/**` 零改动（G6E 已交付 `git.status`，本卡只消费）。

## 2. 实现要点

### 2.1 HEAD：纯文件读取（零子进程）

```python
def _get_git_head(self) -> str:
    return read_git_head_sha(getattr(self, "workspace_root", ""))
```

`read_git_head_sha`（`db/db_base.py`，CG-G5 交付）按 `HEAD` → loose ref → `packed-refs`
解析，worktree 经 `.git` 指针文件 + `commondir` 定位主仓 refs。

### 2.2 工作区状态：daemon `git.status` 优先

```python
root = getattr(self, "workspace_root", "")
if root:
    try:
        res = _daemon_git_rpc("git.status", root)
    except Exception:
        res = None
    if isinstance(res, dict):
        lines = res.get("porcelain_lines")
        if isinstance(lines, list):
            return "\n".join(str(line) for line in lines)
# 回退：local/test 模式或 daemon 报错
return self._run_git(["status", "--porcelain=v1", "--untracked-files=all"])
```

判定语义：

- daemon 成功且 `porcelain_lines == []` → 工作区干净，返回 `""`，**不**回退子进程；
- daemon 抛异常（不可达 / `method_not_found` / 业务错误）或响应缺字段 → 回退子进程（fail-soft，保持既有行为）；
- 首行前导空格原样保留（`_run_git` 的 `rstrip("\r\n")` 口径一致）。

## 3. 测试证据

### 3.1 Python 单测

```
python -m pytest tests/test_git_client_convergence.py -q
23 passed

python -m pytest tests/test_bootstrap_capture.py tests/test_bootstrap_status.py -q
55 passed

python -m pytest tests -q -k "bootstrap or capture_diff or workspace_scan"
96 passed
```

新增 7 个用例（`tests/test_git_client_convergence.py` §6）：

| 用例 | 断言 |
| --- | --- |
| `test_bootstrap_head_pure_file_zero_subprocess` | HEAD 与 `git rev-parse HEAD` 一致，且 `subprocess.run` 被 patch 为抛错仍通过 |
| `test_bootstrap_status_uses_daemon_rpc` | `porcelain_lines` 原样拼接；首行前导空格保留；调用 `git.status`、root 透传 |
| `test_bootstrap_status_clean_rpc_empty_list_skips_fallback` | 空列表 → `""`，不回退子进程 |
| `test_bootstrap_status_falls_back_to_subprocess` | daemon 异常 → 子进程回退，`?? new.txt` 可见 |
| `test_bootstrap_status_non_repo_empty` | 非 git 目录 → `""`，不抛异常 |
| `test_bootstrap_status_hash_matches_daemon_lines` | `sha256("\n".join(lines))[:16]` 口径 |
| `test_bootstrap_status_parses_daemon_lines` | `--no-renames` 的 `R  new` 可被 `_parse_git_porcelain` 解析 |

### 3.2 Rust 侧（gix ↔ git 逐行对拍、RPC 序列化）

```
cargo test --no-default-features --features sqlite-bundled --lib git_status
3 passed（含 test_git_status_returns_sorted_entries_and_porcelain_lines）

cargo test --no-default-features --features sqlite-bundled --lib worktree_status
2 passed（含 worktree_status_matches_git_porcelain_v1）
```

`worktree_status_matches_git_porcelain_v1` 在临时仓库覆盖 `MM`（同路径暂存+工作区）、
工作区删除、暂存新增、untracked、`git add -N`、被忽略文件、含空格路径，断言 gix 输出与
`git status --porcelain=v1 -z` 逐行一致。

### 3.3 现场行为（当前生产 daemon 未含 `git.status`）

生产 daemon（PID 10936，`~/.callwarden/runtime/current/cw-daemon.exe`，54,225,408 B，
2026-12-05 13:25）**不含** `git.status`，实测：

```
DaemonRemoteError: method_not_found: 未知方法: git.status
```

因此本卡代码在当前运行时走**回退子进程**分支，实测与本卡改动前行为一致：

```
lines 731
hash d15768743290006f
head ddbbff9de7e80f8b1c909692337e33593454c26c
matches_git_exactly True      # 与 git status --porcelain=v1 -uall 完全一致
head_matches True             # 与 git rev-parse HEAD 完全一致
```

结论：**未部署新 runtime 时不产生回归**（RPC 失败 → 子进程回退）；`git.status` 命中
路径由 3.1 的 mock 用例与 3.2 的 Rust 用例覆盖。

## 4. 部署尝试与门禁阻断（重要）

按 TOOLS.md 要求执行：

```
pwsh -File .\scripts\refresh_shared_runtime.ps1 -TaskId T-1796455210432-f0bffe94 -RunSmokeTests:$false
```

结果 **fail-closed，未构建、未替换、未停止任何进程**：

```
DIRTY_WORKTREE: 工作树存在 146 项会进入构建输入的改动，本次部署会把未提交内容
（而非 git_head ddbbff9de7e8）编译进生产：已跟踪改动 146 项 / 构建输入目录内未跟踪 0 项。
样例: M .design/...; M AGENTS.md; M db/db_bootstrap.py; M deliverables/...; M rust_ext/src/cli/external.rs; ...
```

证据文件：`C:\Users\wanpi\.callwarden\runtime\evidence\20261205-153536-ddbbff9de7e8-a70fd71e.json`

**未使用** `-AllowDirtyWorkTree` 豁免，理由：

1. 146 项中仅 2 项属于本卡（`db/db_bootstrap.py`、`tests/test_git_client_convergence.py`），
   其余为共享工作树中的他人未提交改动，本卡无所有权，无法代为提交；
2. 该漂移**不是纯格式**：`git diff -w --stat -- rust_ext` 仍为 139 文件 / 9,214 insertions /
   3,637 deletions（忽略空白后仍有实质差异），豁免等于把未知语义改动编进生产 daemon；
3. 仓库已有先例证据（`cg-r1s-dirty-worktree-gate.md`）明确该门禁就是为阻止“未提交内容进生产”。

现存构建产物（未部署，供后续使用）：`rust_ext/target/release/cw-daemon.exe`
（55,950,848 B，2026-12-05 15:04，含 CG-G6E `git.status`）。

**后续项（不属于本卡 scope）**：待共享工作树漂移由其所有者提交/清理后，执行
`refresh_shared_runtime.ps1` 完成部署，并用下列脚本对真实工作区做端到端 RPC ↔ git 对拍：

```python
from callwarden.db.db_bootstrap import BootstrapMixin
# 期望：daemon 命中时不再触发 method_not_found，且 porcelain 行集合与 git 一致
```

## 5. 口径披露（`git_status_hash` 数值变化）

CG-G6E 的 `git.status` 由 gix 进程内产出，语义为 `--no-renames` 且路径为原始 UTF-8
（不做 `core.quotePath` 引用）；git 子进程默认开启 rename 检测并对非 ASCII 路径加引号。
因此，当工作区存在**重命名**或**非 ASCII dirty 路径**时：

- `porcelain_lines` 与 `git status` 原文不逐字节等价（一行 `R  new` vs `R  old -> new`；
  `"\346\226\207"` vs 原始 UTF-8）；
- `workspace_scan_runs.git_status_hash` / `get_workspace_changes_since().status_hash`
  数值会与旧口径不同。

影响评估：`git_status_hash` **只写不读**（全仓 `*.py` 检索仅见 DDL 与 INSERT，无比较方），
属一次性基线指纹变化；`changed_files` 侧由 `_parse_git_porcelain` 同时兼容 `R  new` 与
`R  old -> new` 两种形态，路径归并结果一致。

## 6. 复现命令

```powershell
python -m pytest tests/test_git_client_convergence.py tests/test_bootstrap_capture.py tests/test_bootstrap_status.py -q
cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features sqlite-bundled --lib git_status
cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features sqlite-bundled --lib worktree_status
pwsh -File .\scripts\refresh_shared_runtime.ps1 -TaskId T-1796455210432-f0bffe94 -RunSmokeTests:$false
```

## 7. 遗留与下一步

| 项 | 归属 |
| --- | --- |
| `git.status` 生产部署 + 真实工作区端到端对拍 | 待共享工作树漂移清理后的部署卡 |
| `db/task_snapshot.py::get_dirty_diff_hash`（`git diff HEAD`） | CG-G6G（需 diff 内容 RPC） |
| `db_bootstrap._get_git_diff_files` / `_compute_file_diff`（`git diff --name-status` / `git diff`） | CG-G6G |
