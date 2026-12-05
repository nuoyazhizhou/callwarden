# step#2 fix — 交付证据（卡 #4/#5/#6）

卡：T-1795912295988-d2241a30（daemon-liveness / H1 连坐根因）
executor：executor-daemonlive-2
日期：2026-11-29

## 改动范围（严格 7 文件白名单内 4 个）

### C2 + C3 — `server/daemon_autostart.py`

- **C2 中介启动层**（新增）：
  - `_spawn_via_broker_win32(cmd, child_env)`：首选 WMI `Win32_Process.Create`（由 WmiPrvSE 服务宿主代启，不在调用方 job object 中），备选 schtasks 计划任务（`\CallWarden\daemon-autostart`）；两者均失败时抛结构化 OSError（**fail-closed**，绝不回落无 breakaway 的 Popen）。
  - PS 脚本模板 `_BROKER_WMI_PS_TEMPLATE` / `_BROKER_SCHTASKS_PS_TEMPLATE`：纯 ASCII + base64(JSON) 占位符注入（`__SPEC_B64__`/`__RESULT_PATH__`），规避 OEM 编码、命令行长度与引号转义问题。
  - `_run_powershell_script`：临时 .ps1 文件（UTF-8 BOM）+ `-File` 执行，即用即删。（探针发现 stdin `-Command -` 机制在管道输入下静默不执行但退出码 0，已弃用。）
  - `_quote_win32_arg`（CRT 命令行引用规则）、`_ps_single_quoted`、`_broker_env_pairs`（过滤换行/None/含=键）、`_parse_broker_result`（`OK|pid|wrapper` / `FAIL|code|stage` / `ERR|msg`）。
  - WMI 路径：全量 env 经 `Win32_ProcessStartup.EnvironmentVariables` 直传；stdout/stderr 经 `cmd.exe /c "... >> log 2>&1"` 包装重定向到持久日志；子进程 daemon pid 通过 `Get-CimInstance -Filter "ParentProcessId=<wrapper_pid>"` 轮询定位（10×200ms）。
- **C3 语义改造** `_popen_detached_win32`：
  - `winerror=5`（job 拒绝 breakaway，H1 连坐根因）→ 改走中介，不再静默降级；中介成功记 `via=broker`、失败记 `via=broker_failed` 后抛结构化 OSError（fail-closed）。
  - `winerror=801`（不在任何 job 中，语义等价「无 job 可脱」）→ 保留原有无 breakaway 降级重试 + C1 事件落盘（`downgraded=true`）。
  - 其余 OSError 原样抛出。

### C5 — `scripts/refresh_shared_runtime.ps1`

- `CwDaemonSpawn` C# 类增加 `SECURITY_ATTRIBUTES` / `CreateFile` / `CloseHandle` P/Invoke。
- `Start-DaemonDetached` 增加 `$logHandle` 接线：`FILE_APPEND_DATA` 可继承句柄 + `STARTF_USESTDHANDLES(0x100)` + hStdOutput/hStdError，`$inheritHandles = ($logHandle -ne [IntPtr]::Zero)`；`$LogPath` 参数真正接到子进程重定向。
- `$err -eq 5` 分支改走新增 `Start-DaemonViaWmiBroker`（与 C2 同款：全量 env 直传 + cmd.exe /c 日志包装 + 子进程 pid 轮询；ReturnValue≠0 抛错 fail-closed）。
- 语法校验：PowerShell PARSE OK。

### 测试 — `tests/test_daemon_autostart_windows.py`（新增 9 用例）

`broker_runtime_tmp` fixture 隔离 `_RUNTIME_DIR`：
1. `test_winerror_5_goes_to_broker_never_degrade` — 5 走中介、断言不回落无 breakaway Popen
2. `test_winerror_5_broker_unavailable_fails_closed` — 中介不可用 → 结构化 OSError，不降级
3. `test_winerror_801_degrade_compat_with_event` — 801 保留降级 + C1 事件落盘
4. `test_broker_wmi_success_returns_popen_like` — `_BrokerProcess` .pid/.method/.wrapper_pid
5. `test_broker_falls_back_to_schtasks_when_wmi_fails` — WMI 抛错 → schtasks 接管
6. `test_broker_both_unavailable_raises_structured` — 双失败 → 含 wmi_err/schtasks_err 的结构化消息
7. `test_broker_ps_scripts_are_ascii_with_placeholders` — 模板纯 ASCII + 占位符存在（stdin OEM 解码安全约束）
8. `test_broker_spec_quotes_cmdline_and_filters_env` — CRT 引用规则 + env 过滤（换行/None/含=键）
9. `test_refresh_script_broker_and_logpath_wiring` — C5 静态断言（utf-8-sig 读 PS1，断言 WMI broker 函数、$err -eq 5 接线、$logHandle/STARTF_USESTDHANDLES）

### 测试 — `tests/test_host_process_registry.py`（F6 语义更新）

`test_spawn_breakaway_job_flags_and_fallback` 更新：winerror=5 断言从「降级重试」改为「走 broker」（与 step#2 新语义对齐，保持套件绿色，AC-02-4）。801 分支保留降级断言。

## WMI 中介机制活体探针（evidence/_probe_wmi_broker.py）

- 第一轮：PS `-Command -` stdin 机制在管道输入下**静默不执行**（退出码 0、无输出）→ 促成 `_run_powershell_script` 改为 .ps1 文件 + `-File`。该缺陷属探针与实现共同暴露，修复后重测。
- 第二轮：WMI `Win32_Process.Create` 返回 **ReturnValue=0**（成功），cmd.exe 包装进程已创建；但探针用 `cmd /c echo` 短命命令，子进程 pid 轮询（10×200ms）落空——属探针命令短命的设计限制，非代码缺陷。真实 daemon 长驻场景的 pid 定位与中介全链路由 step#3 的 E2 隔离实验验证。
- 沙箱提示：探针两次出现「命令被安全策略拦截」提示（嵌套进程创建触发），但实际执行完成并产出结果，不影响结论。

## 测试结果（step2-test-output.txt）

```
pytest tests/test_daemon_autostart_windows.py tests/test_host_process_registry.py tests/test_daemon_mutex.py
=> 52 tests, 0 failures, 0 errors, 1 skipped
```

1 skip 为既有 Windows-only 条件跳过，与本次改动无关。

## 红线核对

- 共享 daemon（127.0.0.1:6374）：未触碰（全程只读，无重启/杀/写操作）
- 生产代码：仅白名单文件 `server/daemon_autostart.py`、`scripts/refresh_shared_runtime.ps1`
- 未使用 task.apply/close/supersede
- `.design/daemon-liveness/payloads/` 下 e1b 两个 json 未提交未改动
