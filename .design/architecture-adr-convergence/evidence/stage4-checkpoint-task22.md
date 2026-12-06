# 阶段 4 验收检查点（任务 22）证据

- 任务：`T-1796110936789-7c82c8c4`（step 0 / `S-1796110936798-e801ad5b`）
- 日期：2026-12-06
- 依赖：19.1–19.4、20.1–20.8、21.1–21.4

## 1. 验收项与结果

| # | 验收项 | 命令/证据 | 结果 |
|---|---|---|---|
| 1 | 零容忍 CI 门禁通过 | `python scripts/ci/check_migration_freeze.py --mode zero` | ✅ `✓ 迁移冻结门禁通过（mode=zero）`（cli/server/cicd 四类信号 0 命中） |
| 2 | Cargo 产物收敛 | `python scripts/ci/check_cargo_bins.py` | ✅ `autobins=false, [[bin]]=cw-daemon, crate-type 无 cdylib` |
| 3 | 发布物不含已删除二进制/扩展 | `python -m build --wheel` → `python scripts/ci/check_release_artifacts.py --path dist` | ✅ `callwarden-0.3.23-py3-none-any.whl`；`✓ 无 cw.exe / cw-client.exe / callwarden_core` |
| 4 | 客户端纯度 | `python scripts/check_client_purity.py` | ✅ `server/tools + cw.py + cli/ 纯净（0 违例）` |
| 5 | migration-manifest 已更新 | 任务 21.3（提交 `c9c387d`） | ✅ 阶段 4 收敛状态段 / PyO3 表删除 / Rust CLI 行退役 |
| 6 | 回退演练 | 见 §2 | ✅ 回退态被门禁 fail-closed 拦截 |
| 7 | 测试子集 | `pytest tests/test_migration_manifest.py tests/convergence/test_daemon_unavailable.py tests/convergence/test_m2_client_purity.py tests/convergence/test_db_retire_prod_purity.py tests/test_remote_read_plane.py tests/test_remote_snapshot_upload.py tests/test_legacy_write_jobs_baseline.py -q` | ✅ 98 passed / 1 skipped |

## 2. 回退演练（autobins + cw.exe 部署清理）

用 `git worktree add --detach` 检出历史状态（不改工作树、不改数据库）：

| 检出点 | 观测 | 结论 |
|---|---|---|
| `7488823^`（19.4 删除 Rust `cw` bin 之前，= `3f6a36f`） | `Cargo.toml` 含 `[[bin]] path="src/bin/cw_cli.rs"`；`autobins=false`；`src/bin/` 有 `cw_cli.rs`/`cw_daemon.rs` | 回退会重新引入 Rust `cw` 二进制 |
| `ec67f74^`（19.2 设置 autobins=false 之前，= `40ba7b0`） | 无 `autobins` 声明；`src/bin/` 有 `cw_agent.rs`/`cw_cli.rs`/`cw_client.rs`/`cw_daemon.rs` | 回退会恢复 3 个已删除二进制 + 自动发现 |
| 对回退态执行 `check_cargo_bins.py --manifest <worktree>/rust_ext/Cargo.toml` | `✗ [[bin]] 数量必须为 1（当前 2：['cw-daemon','cw']）`、`✗ crate-type 不得包含 cdylib（当前 ["cdylib","rlib"]）` | **门禁在回退态 fail-closed（exit 1）**，回退不会被静默放行 |

演练结束后两个 worktree 已 `git worktree remove --force`，主工作树无变化。

**部署清理状态：** `scripts/refresh_shared_runtime.ps1` 的部署产物名单已收敛为
`@("cw-daemon.exe")`（19.4 注释明确 Rust cw/cw-client/cw-agent 下线），且每次部署
把 `runtime/current` 整体旋转为 `previous-<时间戳>` 后重建。本机 `~/.callwarden/runtime/current`
仍保留历史 PyInstaller `cw.exe` / `cw-client.exe`（19.4 之前部署的存量文件），属**部署态**
而非仓库发布物；下次执行 refresh 后 current 将只含 `cw-daemon.exe`。未在检查点中直接删除
用户运行时文件（避免破坏其本地 `cw` 命令来源），以 `previous-*` 旋转方式收敛。

## 3. 如实记录的既有基线红（非本阶段引入）

1. `tests/convergence/test_m1_route_matrix.py::test_matrix_has_244_tools` 与
   `::test_mcp_server_registers_all_matrix_tools`：矩阵期望 245，实测注册 **257**。
   `docs/mcp_tools.md` 权威口径亦为 257 —— 矩阵数据文件未随后续 MCP 工具新增回写，
   属 RP-08 之后的既有漂移（任务 21.1 已登记）。
2. `tests/convergence/test_t4_multi_workspace_agent.py::test_lease_in_a_does_not_block_b`：
   本机 daemon `E_HTTP_REQUEST_TIMEOUT`（环境不可用），非代码断言。
3. 全量 `pytest tests/ -n auto` 在本机 xdist worker teardown 阶段报
   `OSError: cannot send (already closed?)`，未产出可信汇总；检查点改用
   阶段 4 相关子集 + 门禁脚本逐项取证（同上表）。

## 4. 相邻缺陷（交后续角色）

- PyInstaller 产物链（`release/pyinstaller/callwarden.spec`、`release/build.py --pyinstaller`、
  `release/inspect_pyinstaller_bundle.py`、`release/windows/callwarden.wxs` 及多个
  `e2e-verify-*.yml`/`enterprise-release.yml`）仍生成/安装 `cw.exe`、`cw-client.exe` 并依赖
  已删除的 `callwarden_core`；owner 归 19.3/19.4/20.7 收尾或独立发布链任务。
- 路由矩阵数据（245）与权威口径（257）漂移；owner 归 MCP 工具注册任务。

## 5. 回滚条件

按 §2 提示：`git revert 7488823 3f6a36f ec67f74`（逆序）会恢复 Rust CLI 二进制与
autobins 自动发现，但三道门禁会立即失败，故回退必须同时回退 21.1 的门禁提交，属显式
人工决策，不允许静默回退。
