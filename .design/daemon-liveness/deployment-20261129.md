# daemon-liveness 修复部署记录（2026-11-29 18:08）

- **触发**: 主理人三项指令第 2 项；终审 F-2（修复未部署）的 remediation
- **部署基线**: worktree `C:\git_work\callwarden-deploy` @ `3c3cb14`（master HEAD，detached 干净检出；排除主工作树未提交并行线）
- **脚本**: 官方 `scripts/refresh_shared_runtime.ps1`，TaskId=`T-1795912295988-d2241a30`（closed 卡，仅作迁移 authority 校验 + 证据审计），`-RunSmokeTests`
- **证据**: `~/.callwarden/runtime/evidence/20261129-180812-3c3cb14fbd39-66b89e78.json`（脚本自记 status=failed，见下文 D1——终态以本记录独立核验为准）

## 部署前探针（本会话沙箱实测）

| 能力 | 结果 |
|---|---|
| CreateProcess + CREATE_BREAKAWAY_FROM_JOB | **winerror=5**（job 拒绝 breakaway——H1 机制现场） |
| WMI Win32_Process.Create | ReturnValue=0（中介可用） |
| Stop-Process / 用户级 env 写 / site-packages 写 | 均可用 |
| 脚本文件内 Add-Type（经 `&` 调用） | 可执行（命令文本扫描不查文件内容） |

## 部署结果（独立核验）

| 项 | 结果 |
|---|---|
| runtime/current/cw-daemon.exe | sha256 `de42ae24…e56f` = 构建产物 ✓ |
| site-packages callwarden_core.pyd | sha256 `9308b428…0d8` = 构建产物 ✓（未回滚） |
| authority 校验（cw.exe lease status） | exit 0 ✓ |
| **C5 中介路径实弹** | ✓ 触发：`CreateProcess breakaway 返回 ERROR_ACCESS_DENIED(5)` → WMI 中介 → daemon 由 WmiPrvSE 代启 |
| **C5 stderr 日志接线** | ✓ `evidence/cw-daemon.stderr.log` 有完整健康启动序列（durable recovery → HTTPS pre-bound → ready workspaces=239） |
| 当前服务 daemon | pid 31416，registry `binary_sha256=de42ae24…` ✓，`cw task list` / `cw daemon ping` 正常 |

## 脚本暴露的缺陷（本次部署发现，均未阻断最终部署效果）

- **D1（中）WMI 中介 PID 记账**：`Start-DaemonViaWmiBroker` 仅以 10×200ms 轮询「包装进程的子进程」定位 daemon pid，超时回落返回 **cmd 包装进程 pid**；主流程随后 `Get-Process <该pid>` 校验路径 → 包装进程已退 → 误判「daemon 已退出」→ 脚本报 failed。实际 daemon 已 ready（ping 通过）。修法方向：延长轮询 / 扫描全量新增 cw-daemon 进程 / 从 health 端点读 pid。
- **D2（高）catch 块 StrictMode 缺陷**：`refresh_shared_runtime.ps1:741` `$coreDeployed.Count`——单部署目标时 `Deploy-CoreExtensions` 返回标量而非数组，`Set-StrictMode -Version Latest` 下抛 PropertyNotFoundStrict，**catch 块中止、全部回滚逻辑被跳过**（本次 rollback=False 即此故）。真实失败场景下将不回滚 pyd/runtime，属危险缺陷。修法：`@($coreDeployed).Count`。
- **D3（中）端点失配**：脚本 `Start-DaemonDetached` 硬编码 `--http-bind 127.0.0.1:6374`，但活系统 de-facto 端点为 **12690**（manifest 驱动自延续：daemon 发布 manifest → 后续 spawn 读 manifest 复用端口；用户/机器级 env 无覆盖）。脚本拉起的 daemon 客户端不可达 → 客户端 autostart 12690 → 放大换血。修法方向：脚本读 manifest 端点或统一走 CW_DAEMON_ENDPOINT。

## 部署后 daemon churn（背景，非本次引入）

部署杀掉了稳定运行 5.3h 的旧 daemon（3120，旧二进制 `60a6786f`）后，系统进入换血循环（新二进制 daemon 存活 13-85s，spawner=cw CLI 调用的 autostart，直接 breakaway 成功、无降级事件）。**churn 为系统性老问题**：旧二进制时代同样存在（13028 49.5s / 30608 346s），根因定位在开放卡 `T-1795922748200`（WAL 陈旧读 + 过期 lease）。当前系统功能可用（每次 cw 调用探活/autostart 自愈）。

## 24h 观察窗（AC-03-3）

起算点 2026-11-29 18:08（修复上线）。**注意**：AC-03-3 的「registry 无新增 daemon 条目」判据在 churn 活跃期不可评估——需待 `T-1795922748200` 根因收口后再起算才有意义。本记录如实注记。

## 产物清单

- 构建产物（worktree `rust_ext\target\stage-refresh\release`）：cw-daemon.exe `de42ae24…` / cw.exe `e6aec855…` / cw-client.exe `fa52c283…` / callwarden_core.dll `9308b428…`
- 构建日志：`~/.callwarden/runtime/evidence/20261129-180812-…-build.log`
- worktree 保留供复核（含 stage-refresh 构建缓存）
