# CG-G6H 证据：共享工作树 rustfmt 漂移归档 + runtime 部署解阻

- 任务：`T-1796457164661-f1da7980`（CG-G6H：共享工作树 rustfmt 漂移归档 + runtime 部署解阻）
- 仓库 HEAD（master）：`372678f9932cad1ef21d37984eb7cc99c4a2aa3d`（`372678f`）
- 采集时间：2026-12-05 16:08:07（Asia/Shanghai）
- 前置：CG-G6F 因 `DIRTY_WORKTREE` 门禁（146 项构建输入改动）未能部署 runtime

## 1. 漂移取证（归档前）

`git status --porcelain` 共 433 项：已跟踪改动 144 项 + 未跟踪 289 项。

| 类别 | 数量 | 说明 |
| --- | --- | --- |
| `rust_ext/**/*.rs` | 140 | 见 §1.1 rustfmt 等价校验 |
| `AGENTS.md` | 1 | 仅 1 行空行差异 |
| `.design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md` | 1 | 仅 EOL 差异（`git add` 归一后无 diff，未入提交） |
| `tests/acceptance/mcp/evidence/mcp_http_gateway_evidence.json` | 1 | 12-04 重跑生成：`generated_at` / `port` 9624→5363 / url 同步 |
| `deliverables/software-company/server_authority_residue_audit.json` | 1 | `scanned_files` 58→60 |

### 1.1 rustfmt 等价校验（关键判据）

对每个 modified `.rs`：`git show HEAD:<path>` 取原始内容 → `rustfmt --edition 2021 --emit stdout
--config skip_children=true`（stdin 模式）→ 与工作树文件按 LF 归一后逐字节比较。

```
rustfmt 1.9.0-stable (ac68faa20c 2026-05-25)   # 仓库无 rustfmt.toml，使用默认配置
total 140  equivalent 136  different 4  errors 0
```

4 个非等价文件的实际差异（均已逐 hunk 核对）：

| 文件 | 差异 |
| --- | --- |
| `rust_ext/src/daemon/graph_store/overlay.rs` | 2 处换行边界（`gix::discover(...)` 链式、`.args([...])` 展开），纯格式 |
| `rust_ext/src/daemon/snapshot_state.rs` | 换行边界 + 1 处 doc 注释 `worktree_status` → `[`worktree_status`]` |
| `rust_ext/src/daemon/query_compat_handlers.rs` | 换行边界 + 1 处 doc 注释改为「CG-G2 起为进程内 gix」表述 |
| `rust_ext/src/daemon/job_runner.rs` | 删除 1 处未使用的 `let now = now_ts();`（该函数其余路径仍正常编译，`cargo test` 全绿） |

结论：140 个 rust 漂移中 136 个是 HEAD 的 rustfmt 重排结果，其余 4 个只含格式 + 2 处文档注释 + 1 处未用变量删除，**无业务逻辑变更**。

## 2. 归档动作（用户决策：归档到本地分支）

```powershell
git checkout -b wip/rustfmt-drift-20261205
git add -u -- rust_ext AGENTS.md tests/acceptance/mcp/evidence/mcp_http_gateway_evidence.json \
    .design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md \
    deliverables/software-company/server_authority_residue_audit.json
git commit -m "chore(wip): 归档共享工作树 rustfmt 漂移与证据刷新（非主线，CG-G6H）"
git checkout master
```

结果：

| 项 | 值 |
| --- | --- |
| 归档分支 | `wip/rustfmt-drift-20261205` |
| 归档提交 | `5367588`（143 files changed, +18032 / −12454） |
| `git diff --stat master wip/...` | 143 个文件（与归档前一致，内容零丢失） |
| master 已跟踪改动 | **0** |
| master 未跟踪 | **289**（按用户决策保持不动；不在构建输入目录，不阻断部署） |

## 3. runtime 部署

```powershell
pwsh -File .\scripts\refresh_shared_runtime.ps1 -TaskId T-1796457164661-f1da7980 -RunSmokeTests:$false
```

关键输出：

```
[runtime-refresh] 另有 289 项未跟踪文件不在构建输入目录，不阻断（仅告警）
[runtime-refresh] 停止 Call Warden daemon: PID 10936
[runtime-refresh] daemon.shutdown 已受理 PID 10936，等待 drain + 退出（E2）
[runtime-refresh] daemon 由 WMI 直接派生 PID=41132（无 shell 包装）
[runtime-refresh] runtime 切换成功；daemon 已就绪
Runtime refresh completed: 20261205-155326-372678f9932c-4c826e95
```

部署证据文件：`C:\Users\wanpi\.callwarden\runtime\evidence\20261205-155326-372678f9932c-4c826e95.json`

| 项 | 值 |
| --- | --- |
| status | `passed`（`error=null`，`rollback=false`） |
| git_head | `372678f9932cad1ef21d37984eb7cc99c4a2aa3d` |
| configuration / target_dir | `release` / `rust_ext/target/stage-refresh` |
| worktree 门禁 | `tracked_modified=[]`、`untracked_in_build_input=[]`、`untracked_other_count=289` |
| 旧 daemon | PID 10936，`shutdown_rpc` + drain 退出 |
| 新 daemon | PID **41132**，executable `~/.callwarden/runtime/current/cw-daemon.exe` |
| 二进制 sha256 | 构建 = 安装 = 运行 = `0913f6200941b662d4b632d464b33095236b08fac5448439047d6573307b2291` |
| cw-daemon.exe 体积 | 55,950,848 B（含 CG-G6E `git.status`） |
| 安装文件 | `cw.exe` 43,556,864 B / `cw-client.exe` 31,997,952 B / `cw-daemon.exe` 55,950,848 B |
| `cw daemon ping` | `status=ok`，`pid=41132` |
| `cw daemon health` | `security_profile=https_mtls_v1`，`endpoint=https://127.0.0.1:6374`，`pid=41132`，`schema_version=62` |

## 4. `git.status` 端到端实测（本工作区）

部署后 Python 消费方（CG-G6F）不再回退子进程，实测：

```
rpc_count 585  lines 585  git_lines 585
set_equal True  order_equal True
only_rpc []  only_git []
py_lines 585  hash 59c5938249327303
```

- RPC `porcelain_lines` 与 `git status --porcelain=v1 --untracked-files=all` **集合与顺序完全一致**；
- `db_bootstrap._get_git_status_porcelain()` 命中 RPC 分支（无 `method_not_found`、无回退）；
- 与 CG-G6F 现场回退实测（731 行）对比：行数下降是因为漂移已归档、已跟踪改动归零；585 行全部为 `??`（`git status` 默认折叠目录为 289 个条目，`-uall` 展开为 585 个文件行）。

## 5. 复现命令

```powershell
git branch --list 'wip/*'
git diff --stat master wip/rustfmt-drift-20261205
git status --porcelain | Measure-Object -Line          # 期望 289（全部 ??）
pwsh -File .\scripts\refresh_shared_runtime.ps1 -TaskId T-1796457164661-f1da7980 -RunSmokeTests:$false
cw daemon ping
python -c "from callwarden.server.daemon_client import HttpDaemonRpcClient as C; r=C.get_instance().call_git_rpc('git.status', r'c:\git_work\callwarden'); print(r['count'], len(r['porcelain_lines']))"
```

## 6. 遗留与说明

| 项 | 说明 |
| --- | --- |
| 289 项未跟踪产物 | 用户决策保持不动；`.agents/tasks/`、`.design/*/evidence`、`evidence/T-*`、`docs/reports` 等为历史卡片证据，后续按卡片逐批提交或清理 |
| `wip/rustfmt-drift-20261205` 分支 | 仅本地归档，未推送；确认无用后可 `git branch -D`，需要其中 2 处文档注释时用 `git checkout wip/... -- <path>` 取回 |
| `Microsoft/Windows/PowerShell/ModuleAnalysisCache` | 误建的 PowerShell 缓存目录（13,724 B），按用户决策本轮未删除 |
| `cw daemon health.git_commit` | 显示 `unknown`（构建未注入版本号），不影响部署校验；三端 sha256 已一致 |
| CG-G6G（diff 子进程收敛） | 仍待开卡：`db/task_snapshot.get_dirty_diff_hash` + `db_bootstrap` 的 diff 调用 |
