# 真实部署记录：合并 master + 上线停 daemon 止血脚本（2026-12-01）

- 任务：T-1796049599272-3ba58568（[HOTFIX] 部署脚本停 daemon 止血）合并后的首次真实部署
- 授权：用户明确下令（维护窗口；脚本侧 `-MaintenanceWindow -MaintenanceReason` 已记录于证据）
- 结论：**部署成功**，runtime 已切换到合并提交构建，优雅停止首次在真实部署中生效

## 1. 合并

| 项 | 值 |
|---|---|
| 源分支 | `workbuddy/master-8ff34791`（HEAD `70cd3d9`） |
| 目标 | `master` |
| 合并提交 | `6a1d58c`（merge，ort 策略，**零冲突**） |
| 改动 | 5 文件 +777 / -2（`scripts/refresh_shared_runtime.ps1` +198、`tests/test_refresh_shared_runtime_maintenance.py` 新增 257、`docs/evidence/deploy-stop-hotfix-acceptance.md` 新增、`evidence/round-trip.md` 新增、`cw_task_commit_ledger.json` +69） |

合并前用 `git merge-tree --write-tree` 预演，确认两侧改动文件不相交（master 独有 11 个提交均未触碰上述 5 个文件）。

## 2. 部署树的选取（为什么不在 canonical 里构建）

canonical 工作树当时有**另一个会话在途的 6 个未提交 Rust 文件**（`task_collab_*.rs`，跨角色独立性门禁 §9.2 生产接线，500+ 行）。在 canonical 直接 `cargo build` 会把这些未验证实现编进共享 runtime。

因此新建干净部署树 `C:/git_work/callwarden-deploy`（detached 于 `6a1d58c`），从零构建；部署前把 canonical 的 `callwarden_core.pyd` 播种到部署树，使脚本的两个 pyd 目标（仓库根 + site-packages）都被覆盖。

## 3. 四次尝试

| 轮次 | 结果 | 耗时 | 失败点 | 根因 |
|---|---|---|---|---|
| #1 | 失败 | 19m04s | cargo build exit=101 | `rustc.exe` 崩溃 `STATUS_ACCESS_VIOLATION(0xc0000005)`，崩溃模块 `iertutil.dll`（系统日志 Event 1000，01:06:42）。环境噪声，非代码问题；`winapi` 与 `thiserror` 各崩/挂一次 |
| #2 | 失败 | 14m04s | `daemon 已退出或无法读取 executable path` | 脚本缺陷：启动器返回的是已退出的 shell 包装进程 pid（37604），真实 daemon 已就绪并通过 ping → 误判回滚 |
| #3 | 失败 | ~9m | `E_HTTP_MANIFEST_STALE: manifest PID 31380 已不存活` | 脚本缺陷：WMI 路径经 shell 包装 + 多层引号，daemon 未被派生且无任何启动日志 → manifest 永不更新 |
| #4 | **成功** | **77s** | — | 脚本两轮修复后通过（构建已增量缓存） |

#1 的重试策略：`CARGO_BUILD_JOBS=2` 降并发后，#2 中 `winapi` / `thiserror` 均重编成功（01:23 产物落地），确认属偶发崩溃而非确定性失败。

## 4. 修复的三处真实脚本缺陷

均在 `scripts/refresh_shared_runtime.ps1`：

### 4.1 `Invoke-DaemonShutdownRpc` 引号被 PowerShell 吞掉（提交 `94e1f9c`）

- 现象：`daemon_stops[0].detail = shutdown_rejected: NameError: name 'daemon' is not defined`
- 根因：脚本内容经 `& python -c $py` 传参时，PS 5.1 吞掉内层双引号，`call("daemon.shutdown", {})` 到达解释器变成 `call(daemon.shutdown, {})`
- 后果：**优雅停止从未生效**，恒走 E1 回退 `Stop-Process`（即 HOTFIX 卡的核心能力实际未落地）
- 修复：写临时 `.py` 文件后执行，`finally` 删除

### 4.2 shutdown 结果 JSON 变成两行（提交 `84625be`）

- 现象：`{"ok": true}` 后紧跟 `{"ok": false, "error": "SystemExit", "detail": "0"}`
- 根因：内联脚本把 `sys.exit(0)` 放在 `try` 内，被 `except BaseException` 捕获后再打一行
- 后果：`ConvertFrom-Json` 失败 → 已受理的 shutdown 被判为"未受理"→ 退化为强杀
- 修复：只打印一行 JSON，不在 `try` 内 `sys.exit`

### 4.3 WMI 中介启动路径不可靠（提交 `94e1f9c` + `84625be`）

- 现象 A：`未定位到 daemon 子进程 pid，返回 cmd 包装进程 pid=37604` → 校验阶段查不到进程 → 误判"daemon 已退出"
- 现象 B：WMI 启动的 daemon **从未写过任何启动日志**，且 manifest 不更新
- 根因：原实现 `cmd /c ""exe" args >> log 2>&1"` 形成「exe 路径引号 + 外壳引号」多层嵌套；且仅查"包装进程直接子进程"、窗口 2s
- 修复：
  - 改为 WMI **直接 Create 二进制本体**（无 shell、无引号嵌套）
  - pid 定位双策略（直接子进程 / 镜像名+构建路径+启动时间）+ 窗口放宽到 6s，记录 `pid_source`
  - 主流程改为三级判据解析真实 daemon pid：启动器 pid → Endpoint ping 的 pid → `runtime/current` 路径定位；新增证据字段 `daemon_pid_resolved`
  - 新增**启动存活闸门**：进程出现后再验 2s 存活，把"起来即退"（典型：6374 被旧实例占用）从 120s 空转改成快速明确报错
  - `Create` 后先确认进程镜像名即 daemon，命中标 `pid_source=wmi_direct`（提交 `1da8d8e`，避免证据里误称"包装进程"）

## 5. 最终验证（独立核验，非采信脚本自述）

证据：`~/.callwarden/runtime/evidence/20261201-015327-b7c876965da7-4d038359.json`

| 项 | 值 |
|---|---|
| status | `passed`（`error=null`，`rollback=false`，无 `core_runtime_rollback`） |
| git_head | `b7c8769`（部署树 HEAD，含三处脚本修复；Rust/测试内容 = `6a1d58c`） |
| runtime_version | `20261201-015327-b7c876965da7-4d038359` |
| daemon | pid 19632，路径 `~/.callwarden/runtime/current/cw-daemon.exe` |
| daemon sha256 | `530ad5f6da9cdd7a1ad6c64a699b2ab67005123f18e0e0bccd73e282dfb23313`（与构建产物一致） |
| cw.exe | `30d6277c7fd0b6aecd77628c44736383f1a48f8d648d9055fefa03e662fc1060` |
| cw-client.exe | `3f84d4f6d5f49819709aeafad477835edaf0259cce69ba2a431d603ab5f0a785` |
| callwarden_core.pyd | `53bc46ffe25f2f1a23ee2cc51c60c529df60b01b52b0ed75cddce1f632907690`，三处目标同 hash（部署树仓库根 / Python314 site-packages / canonical 仓库根） |
| 停止机制 | `daemon_stops[0] = {pid:3140, mechanism:"shutdown_rpc", detail:"drain + 退出确认"}` ← **优雅排空首次真实生效** |
| maintenance | `authorized=true`，`started_at/ended_at` 成对 |

CLI 侧复核：`cw daemon ping` → `status: ok, pid: 19632`；`cw status` → `schema_version 61 / files 2405 / symbols 42440`；`cw task list` → `Workspace: callwarden (#1)` 正常，2 张 open 任务可见。

canonical 仓库根 `callwarden_core.pyd` 因部署树不在 canonical，脚本未覆盖，已手工同步为 `53bc46ff`（与 site-packages 一致），避免 `cw.py` 在仓库根加载旧 core。

## 6. 已知限制与后续

1. **WMI 直启后 daemon 的 stdout/stderr 不再落盘**（WMI 无法传句柄）。诊断改由 Endpoint RPC 与 manifest 承担；`~/.callwarden/runtime/evidence/cw-daemon.stderr.log` 只在 CreateProcess 成功（非 job 场景）时才有新内容。
2. **本次 runtime 对应 `6a1d58c`**，而 master 在其后已推进（`ffcb7cf` 等跨角色门禁生产接线）。下次部署会带上这些提交，届时需重新构建。
3. 部署脚本尚未内置并发控制；`rustc` 偶发 `0xc0000005` 时建议以 `CARGO_BUILD_JOBS=2` 重试（本轮已实证有效）。
4. 构建产物缓存位于部署树 `rust_ext/target`；部署树属临时物，清理后下次为全量构建。

## 7. 并发部署事件（01:46-02:03，另一会话）

本次部署完成后，另一个会话在 canonical 工作树发起了自己的部署（起点提交 `94e1f9c`，即仅含第一轮修复的脚本版本），与本次运行时发生竞争：

| 时间 | 事件 |
|---|---|
| 01:46:20 | 对方部署启动（canonical 工作树，Rust 构建约 12 分钟） |
| 01:58:46 | 对方完成 `runtime/current` 替换（`previous-20261201-015846`），开始启 daemon |
| 01:53→02:03 | 本次部署成功后其 daemon（19632）被对方按旧逻辑强杀；对方新 daemon 未派生 |
| 02:03 | 对方证据落盘：`status=failed`，`rollback=true`，回滚**到本次构建 `530ad5f6`** 并重启 daemon |

对方失败证据（`20261201-014620-94e1f9c54c16-b79f4169.json`）恰好复现了本次报告的两处缺陷：

- `daemon_stops[0].detail = shutdown_rejected: {"ok": true} + {"ok": false, "error": "SystemExit"}` → 4.2 的双行 JSON 缺陷（shutdown 实际已受理却被判未受理）
- `error = E_HTTP_MANIFEST_STALE: manifest PID 19632 已不存活` → 4.3 的 WMI 包装路径未派生 daemon

结论：并发窗口内，**只有包含 4.2 / 4.3 修复的脚本版本能成功部署**；当前系统最终收敛为本次成功部署的状态（daemon 16180，runtime `530ad5f6`，pyd `53bc46ff`）。

运维建议：部署前应确认无其他会话在跑 `refresh_shared_runtime.ps1`（脚本尚无跨进程互斥），否则两次部署会互相拆掉对方的 daemon。
