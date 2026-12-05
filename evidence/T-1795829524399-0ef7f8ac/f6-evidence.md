# F6 整改证据（T-1795829524399-0ef7f8ac）

- 关联卡：T-1795829524399-0ef7f8ac（parent=根修卡 T-1795507699058-41d9fcbc / D3 scope / 合同 r3 hash c347042f…14e）
- finding：F6 🟡 Windows spawn 缺 CREATE_BREAKAWAY_FROM_JOB，job object 连坐使自愈 daemon 被回收
- executor：executor-roofix-alm01 / sess-executor-roofix-alm01-20261125

## 改动与提交

- commit `0d5f317`，仅 `server/daemon_autostart.py`（+47/-27）+ `tests/test_host_process_registry.py`（+86），133 insertions/-27，无夹带。
- 三步全部落在同一 commit（同文件、严格串行执行，claim/report/lease 逐步留痕）。

### 实现：模块级 helper `_popen_detached_win32`

两处 Windows spawn 点共用同一 helper（避免逻辑重复、行为漂移）：

- flags：`DETACHED(0x8)|NEW_PROCESS_GROUP(0x200)|NO_WINDOW(0x8000000)|BREAKAWAY_FROM_JOB(0x1000000)`。
- fallback：捕获 `OSError`，若 `winerror in {5 ERROR_ACCESS_DENIED, 801 ERROR_NOT_IN_JOB}`
  则降级为原三 flags 重试；其他 OSError 原样 `raise`，交调用方既有 `except OSError`
  处理（不因加守卫让本来能起的 daemon 起失败）。
- 参考 `scripts/refresh_shared_runtime.ps1:461 Start-DaemonDetached`（commit 1af2454）
  的同款逻辑（CreateProcess 带 0x8|0x200|0x1000000，ERROR_NOT_IN_JOB 降级重试）。

### 两处 spawn 点接线

- step#0 `_start_daemon_windows`（原 :319）：删本地三常量 + 裸 Popen，改调 `_popen_detached_win32([daemon_bin], child_env)`。
- step#1 `spawn_http_daemon` win32 分支（原 :618）：改调 `_popen_detached_win32(cmd, child_env)`；
  非 Windows 分支（`start_new_session=True`）不变，`proc` 后续注册表 upsert/health 流程不变。

### 测试（`tests/test_host_process_registry.py`）

- `test_spawn_breakaway_job_flags_and_fallback`：
  (a) 正常路径 flags 含 breakaway 位 + base 三 flags 齐全、Popen 仅一次；
  (b) 降级路径 winerror=5 → 第二次 Popen flags 去掉 breakaway 且等于 base flags；
  (c) 非降级错误 winerror=2 → 原样抛出、不重试（被 `_start_daemon_windows` 捕获返回 False）。
- `test_spawn_http_daemon_uses_breakaway_helper`：inspect 源码确认 spawn_http_daemon
  win32 分支复用 helper（防止只测 helper 却漏接线的假阳性）。

## 实证

- 新测试：`pytest -q tests/test_host_process_registry.py -k breakaway` → 2 passed。
- 单文件：`pytest -q tests/test_host_process_registry.py` → 22 passed（F5 后 20 + 新增 2）。
- 全量回归：`pytest -q tests/test_host_process_registry.py tests/test_daemon_mutex.py
  tests/test_mcp_daemon_startup.py tests/test_http_autostart_selfheal.py
  tests/test_http_daemon_default_transport.py tests/test_daemon_autostart.py
  tests/test_daemon_autostart_windows.py` → 87 passed / 10 skipped / 0 failed。
  10 skip 全为环境性（9 个「隔离 daemon 未发布 manifest returncode=2」+ 1 Unix file lock），与改动无关。
- `py_compile server/daemon_autostart.py` OK。
- test_daemon_autostart.py 既有 flags 断言（flags & DETACHED / NEW_PROCESS_GROUP）仍过——加 breakaway 位不破坏。

## check items

- 两处 spawn 追加 breakaway + 同款 fallback、行为一致：满足。
- 补「IDE job object 内 spawn 存活」测试或人工验证留痕：满足（flags 位 + 降级路径 + 接线测试；真机 IDE job 存活属 O-R6 定性范畴，本单不实机复现）。
- 与 F3/F5 串行（同测试文件）：满足（F5 report 进 review 后才 claim F6）。

## 风险

- 优先级升格 🔴 取决于 6520/46340 死因实锤（O-R6，reviewer/adjudicator 定性），不影响本单执行——本单按 🟡 完成。
- `test_spawn_http_daemon_uses_breakaway_helper` 用 inspect 源码字符串断言，属接线静态校验；若未来重构 helper 名需同步更新该断言。
- 未碰 task.apply/close/supersede、schema、role_prompts；未重启 daemon。
