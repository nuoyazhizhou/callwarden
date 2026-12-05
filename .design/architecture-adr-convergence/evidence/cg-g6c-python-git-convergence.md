# CG-G6C：Python 侧 git 子进程切到 daemon RPC / 纯文件

- 任务：`T-1796443613820-e4ca4054`
- 前置：CG-G6A（`git.log` / `git.last_change` / `git.merge_base` / `git.changed_paths`）、
  CG-G6B（`git.numstat` / `git.changed_lines`），两者均已 closed。
- 目标：client 侧不再依赖 `git` 可执行文件完成生产路径的只读查询；daemon 不可用
  （local/test 模式）时保留显式回退。

## 1. 改动清单

| 文件 | 改动 |
| --- | --- |
| `server/daemon_client.py` | `_workspace_snapshot_metadata` 三次 git 子进程改为纯文件解析（`.git` 目录/指针文件 → `commondir` → `HEAD` → loose ref → `packed-refs` → `config` 的 `[remote "origin"] url`）；新增 `_is_git_oid` / `_read_git_config_url`；新增公有 `HttpDaemonRpcClient.call_git_rpc(method, root_path, **params)`（经 `_resolve_workspace_instance` 注入权威 `workspace_instance_id`，非对象响应抛 `DaemonUnavailableError`） |
| `db/db_impact.py` | `_count_recent_commits` 优先 `git.log` RPC（`max_commits=10000`、`path=rel_path`），异常回退原 `git log --oneline` |
| `db/db_ownership.py` | 逐文件 `git log -1` 改为**一次批量** `git.last_change`（paths 去重且顺序稳定），异常回退逐文件子进程；写库逻辑复用 |
| `db/db_git.py` | `import_git_history` → `git.log`；每个 commit 的 name-status + numstat → 一次 `git.numstat`；符号行范围 → `git.changed_lines`（删除型空 ranges 跳过）；`check_force_push` → `git.merge_base.is_ancestor`；全部保留子进程回退 |
| `db/task_snapshot.py` | `get_head_commit` 复用 `db_base.read_git_head_sha`（worktree/commondir/packed-refs，零子进程）；`get_dirty_diff_hash` 保留 `git diff` 并注释例外原因 |
| `tests/test_git_client_convergence.py`（新建） | 16 用例：纯文件 provenance（含「零 subprocess」断言、worktree main_root、空 `.git`）、`call_git_rpc` 注入与非对象拒绝、churn RPC/回退、ownership 批量与回退、db_git 三 RPC 写库（含二进制与空 ranges）、merge-base、task_snapshot HEAD |

## 2. 回退边界（显式）

- 生产（auto/http/enterprise，daemon 可用）：全部走 RPC/纯文件，**不再 spawn git**（`get_dirty_diff_hash` 除外）。
- daemon 不可用 / local / test 模式：`except` 回退到改动前的子进程实现，代码保留并注明用途；
  回退不改变写库结果结构。

## 3. 语义差异（已披露）

| 项 | 差异 | 影响 |
| --- | --- | --- |
| 重命名状态 | `git.numstat` 只给 A/M/D，旧 name-status 可给 `R` | `git_file_changes.change_type` 对 rename 记为 M/A/D；行数仍正确 |
| 纯删除变更 | `changed_lines` 返回空 ranges，不再写符号级变更 | 新文件中已无对应符号，旧实现的 `+` 行匹配同样无结果 |
| churn 计数 | RPC 上限 10000 次提交（旧实现全量） | 单文件历史远小于上限，语义等价 |
| 工作区 dirty diff | 仍用 `git diff` 子进程 | 需 gix `status` 能力，属后续单独卡 |

## 4. 验收

| 命令 | 结果 |
| --- | --- |
| `python -m py_compile`（5 个改动文件） | exit 0 |
| `python -m pytest tests/test_git_client_convergence.py -q` | **16 passed** |
| `tests/test_worktree_identity_e2e.py` + `tests/test_p0_bugfixes.py` | **11 passed** |
| 既有相关套件（`test_workspace_identity` / `test_snapshot_identity_roundtrip` / `test_db_tests` / `test_collab_direct_read` 等） | 70 passed |
| `test_workspace_rpc_http` / `test_workspace_write_rpc_http` / `test_p0_bugfixes` / `test_git_read_rpc_http` | 64 passed |
| `test_e2e_triangle_demo` / `test_cli_036_http_rpc` / `test_phase6_1_*_diff` | 28 passed |
| `test_git_hook_capture` / `test_task_next_action_e2e` | 33 passed / 1 skipped |
| `test_task_attribution` | 8 passed |
| `ruff check`（改动文件） | 通过 |

已知既有失败（与本次改动无关，本卡未新增 MCP 工具）：`test_integration_full_matrix.py::test_mcp_tool_count`
硬编码断言 244，实际 257（与 CG-G6A 记录的 `route_matrix::test_coverage_is_248` 同源）。

## 5. 提交卫生

仅改 5 个源文件 + 1 个新测试文件。工作树存在他人未提交漂移（约 400+ 项），
提交时只 `git add` 本卡文件，禁止 `git add -A`，不得回退他人改动。

## 6. 回滚

纯代码回滚：`git revert <本卡提交>`。RPC 与纯文件 helper 均为新增调用路径，
回退后自动恢复原子进程实现；无 schema / 数据迁移。
