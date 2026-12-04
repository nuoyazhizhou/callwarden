# CG-G5：CLI + Python 侧 git 子进程收敛 —— 交付证据

- 任务：`T-1796403590708-49688344`
- 前置：CG-G3（`T-1796400643985-330e4bfc`）、CG-G4（`T-1796401970624-14dbbd78`）
- 目标：把 CLI / Python 侧尚存的「只是为了拿元数据」的 git 子进程收敛为进程内实现或纯文件读取

## 1. 调用点与处理

### 1.1 Rust CLI

| # | 位置 | 旧调用 | 处理 |
| - | ---- | ------ | ---- |
| 1 | `cli/refresh.rs::current_git_commit` | `git rev-parse HEAD` | **替换** 为 `git_repo::head_oid`（零子进程） |
| 2 | `cli/security.rs::current_git_head` | `git -C <root> rev-parse HEAD` | **替换** 为 `git_repo::head_oid`（保留 `.git` 存在性前置判断，语义不变） |
| 3 | `cli/external.rs::run_git_import` | `git log --pretty=...` + **逐提交** `git diff-tree --name-status` | **替换** 为 `git_repo::log_with_changes`（1+N 个子进程 → 0） |
| 4 | `cli/external.rs::run_git_show` | `git show --stat` | **保留**（`--stat` 需逐文件增删行统计，属 diff 统计能力，见 §6） |
| 5 | `cli/task.rs::git_stdout` | `git status --porcelain`（capture-diff 前置） | **保留**（需 gix `status` feature，见 §6） |

### 1.2 Python

| # | 位置 | 旧调用 | 处理 |
| - | ---- | ------ | ---- |
| 6 | `server/agent_protocol.py::_probe_git_head` | `git rev-parse HEAD` | **替换** 为纯文件解析：HEAD → loose ref → `packed-refs`，worktree 经 `commondir`；detached HEAD 直接取内联 sha |
| 7 | `db/db_bootstrap.py`（三角关联 HEAD 反查） | `git rev-parse HEAD` | **替换** 为 `db_base.read_git_head_sha` |
| 8 | `db/db_bootstrap.py`（post-commit 取 HEAD） | `git rev-parse HEAD` | **替换** 为 `db_base.read_git_head_sha` |
| 9 | `db/db_bootstrap.py`（post-commit 取 base） | `git rev-parse HEAD~1` | **替换** 为 `db_base.read_git_previous_head_sha`（读 `logs/HEAD` reflog 最后一条的 old sha）；reflog 被关闭时**保留子进程回退** |
| 10 | `db/db_build.py::_get_head_commit_cached` | `git rev-parse HEAD`（每次 build 一次） | **替换** 为 `db_base.read_git_head_sha`（进程内缓存不变） |

`db/db_base.py` 新增模块级函数：`resolve_git_dir` / `read_git_head_sha` / `read_git_previous_head_sha`
（含 `_git_common_dir` / `_read_head_ref_sha` / `_is_hex_sha` 辅助）。全部为纯文件读取，
不引入新依赖，也不改 Python→daemon 的路由（client 侧 VCS 探测按既有 Q9-VCS 设计由 client 读本地仓库）。

## 2. 语义保持与披露

1. **HEAD 解析口径**：loose ref 优先，其次 `packed-refs`；worktree 通过 `<gitdir>/commondir`
   把 refs 定位到主仓；detached HEAD 直接取内联 sha。与 `git rev-parse HEAD` 在上述形态下等价
   （测试覆盖 loose / packed / detached 三种）；
2. **unborn 分支**：返回 `head_sha=""`，与旧实现「rev-parse 失败即空」一致（`test_empty_git_repo_returns_empty_sha` 守护）；
3. **HEAD 不可读**：`probe_vcs_info` 返回 `{"vcs_kind": "none"}`（旧实现是 git 不可用/超时才 none）；
4. **HEAD~1**：reflog 的最后一条 `old` 与 `git rev-parse HEAD~1` 在 post-commit 场景等价；
   `core.logAllRefUpdates=false` 或 reflog 缺失时回退子进程，行为不变；
5. **`security::current_git_head`**：保留 `.git` 存在性前置判断，因此裸仓库仍返回空串（与旧行为逐字一致）；
6. **`run_git_import`**：状态字母仍为 `A`/`M`/`D`（旧 `diff-tree` 未带 `-M`，同样不输出 `R`）；
   合并提交不展开变更（`diff-tree` 默认亦不输出）。

## 3. 验收：测试

| 命令 | 结果 |
| ---- | ---- |
| `cargo test --no-default-features --features sqlite-bundled --lib cli::` | **270 passed / 0 failed** |
| `python -m pytest tests/test_agent_vcs_probe.py -q` | **17 passed**（新增 packed-refs / detached HEAD / HEAD~1 reflog / 非仓库空串 用例） |
| `python -m pytest tests/test_bootstrap_capture.py tests/test_bootstrap_e2e.py tests/test_capture_diff_auto.py tests/test_phase5_git_clean_dirty.py -q` | **59 passed** |
| `python -m py_compile db/db_base.py db/db_bootstrap.py db/db_build.py server/agent_protocol.py install.py` | ok |

## 4. 剩余子进程清单（本卡后）

| 位置 | 用途 | 归类 |
| ---- | ---- | ---- |
| `cli/external.rs:1243` | `git show --stat` | 需 diff 统计（行数）能力，未在 gix 现有 feature 内 |
| `cli/task.rs:3593` | `git status --porcelain` | 需 gix `status` feature |
| `daemon/graph_store/snapshot_git.rs::run_git` | overlay 的 `git status` | 同上 |
| `db/db_bootstrap.py:1040` | `HEAD~1` 回退分支 | 仅 reflog 缺失时触发 |
| `db/db_git.py`（4 处）/ `db/db_impact.py` / `db/db_ownership.py` / `db/task_snapshot.py` / `server/daemon_client.py` | git log/show/numstat/merge-base | **不在本卡范围**，建议作为 CG-G6 单独立项 |

## 5. release 产物体积

| 指标 | 值 |
| ---- | -- |
| CG-G4 基线 | 54,131,712 字节 |
| 本卡产物（`cw-daemon`） | **54,131,200 字节**（构建 9m14s，2 warnings） |
| 净增 | **-512 字节 ≈ -0.0009%** |
| 门禁 | ≤ +3 MB ⇒ **通过** |

口径说明：本卡改动集中在 `cli/*` 与 Python，`cw-daemon` 二进制不链接这些模块，因此体积应基本不变
（实测 -512 字节为代码生成抖动）。CLI 可执行文件 `target/release/cw.exe` = 38,903,808 字节，
历史基线未纳入本系列门禁，故不做前后对比，仅记录当前值。

## 6. 提交卫生

Rust 改动：`cli/refresh.rs`、`cli/security.rs`、`cli/external.rs`；
Python 改动：`db/db_base.py`、`db/db_bootstrap.py`、`db/db_build.py`、`server/agent_protocol.py`、`install.py`；
测试：`tests/test_agent_vcs_probe.py`。工作树仍存在他人未提交漂移，按 hunk 白名单选择性暂存。

## 7. 回滚

纯代码回滚 `git revert <本卡提交>`；无 schema / 数据迁移。
