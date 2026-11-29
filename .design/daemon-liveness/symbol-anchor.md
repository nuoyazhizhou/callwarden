# daemon 反复被回收 — 符号锚定（R0）

- **feature**: daemon-liveness
- **阶段**: R0（初版锚定）
- **生成时间**: 2026-11-29 08:20 +0800
- **依据 HEAD**: `d5eef90`
- **判定口径**: `reuse`（原样复用既有符号）/ `extend`（在既有符号上扩参或扩分支）/ `new`（新建符号）

---

## 1. 锚定表

| # | 设计元素 | 判定 | 锚定符号 | 证据 | 文件:行（阅读辅助，不用于 title） |
|---|---|---|---|---|---|
| E1 | Windows 分离 spawn + breakaway 降级（本卡主修点） | **extend** | `daemon_autostart._popen_detached_win32` | 源码核对：try breakaway → winerror∈{5,801} → logger.warning → 无 breakaway 重试；降级无持久记录 | `server/daemon_autostart.py:76-101` |
| E2 | HTTP daemon 自愈 spawn 入口（判活/互斥/注册/health） | **reuse**（临界区不动，仅替换其中 win32 spawn 调用的失败分支） | `daemon_autostart.spawn_http_daemon` | 源码核对：host mutex → `_popen_detached_win32` → reconcile_stale → register_process → health 等待 | `server/daemon_autostart.py:545-700` |
| E3 | `cw daemon start` CLI 入口 | **reuse** | `cli.daemon_commands.run_daemon_command`（start 分支） | 源码核对：探活 → spawn_http_daemon → E_DAEMON_START_FAILED | `cli/daemon_commands.py:623-644` |
| E4 | host 级 daemon 启动互斥 | **reuse** | `daemon_mutex.acquire_host_daemon_mutex` | 源码核对：锁标识 = authority(SID)+task_db，仅 spawn 临界区持有；实验隔离依据之一 | `server/daemon_mutex.py:275-318` |
| E5 | 进程注册表（启动记录 + stale 回填） | **extend**（stale 回填时补死亡口径字段） | `host_process_registry.reconcile_stale` / `register_process` | 源码核对：status 翻转无死亡时间/存活时长 | `server/host_process_registry.py:264,323` |
| E6 | 判活双键口径 | **reuse** | `host_process_registry.is_process_alive` | pid + process_start_time 双键（PID 复用防护，F5 既有结论） | `server/host_process_registry.py:120` |
| E7 | refresh 脚本 spawn 段（同型修复） | **extend** | `Start-DaemonDetached`（PowerShell） | 源码核对：仅兜底 801；winerror=5 throw（= 07:22 部署失败报错原文）；`$LogPath` 未用于重定向 | `scripts/refresh_shared_runtime.ps1:458-506` |
| E8 | daemon 单实例锁（实验隔离依据） | **reuse**（不动） | `single_instance`（Rust） | 锁文件 = manifest 同目录 `daemon-instance.<authority>.lock`；manifest 目录读 USERPROFILE/HOME → USERPROFILE 重定向即隔离 | `rust_ext/src/daemon/single_instance.rs:36-120`、`rust_ext/src/daemon/http_server.rs:2288-2297` |
| E9 | daemon 二进制定位 | **reuse** | `daemon_autostart._find_daemon_binary` | CW_DAEMON_BIN / CW_DAEMON_BINARY 环境变量优先 → 实验可指向隔离副本 | `server/daemon_autostart.py:414-424` |
| E10 | spawn 冷却与 manifest 判活守卫（D3/F6 既有防线） | **reuse** | `D3_SPAWN_COOLDOWN` / `authority_daemon_diagnostic` | 1s 抖动不重复 spawn；manifest 权威判活。本卡不碰 | `server/daemon_autostart.py:50-60,488-544` |
| E11 | 降级事件持久化（新增） | **new** | 拟新增模块级 helper（建议名 `_record_degrade_event`，JSONL 追加写） | 反证：`grep -rn "degrade" server/daemon_autostart.py` 仅 logger.warning 注释语义，无持久化符号 | 待建（`server/daemon_autostart.py` 内私有函数） |
| E12 | daemon last-gasp 退出日志（新增，Rust 侧） | **new** | 拟新增 daemon 启动期 stderr 重定向 + panic hook（具体符号由实现者按 rust_ext 既有 panic/log 基建择位） | 反证：spawn 侧 `stdout=DEVNULL, stderr=DEVNULL`（`server/daemon_autostart.py:85-91`）；PS 侧 `$LogPath` 未接线 | 待建（`server/daemon_autostart.py` + `rust_ext/src/daemon/`） |
| E13 | 中介启动（新增） | **new** | 拟新增 `_spawn_via_broker_win32`（WMI `Win32_Process.Create`，ctypes/wmi 调用；schtasks 备选） | 反证：全仓无 WMI spawn 先例（`grep -rn "Win32_Process" server/ scripts/` 零命中） | 待建（`server/daemon_autostart.py`） |
| E14 | E1/E2 实验脚本（新增） | **new** | `payloads/e1_job_mechanism.py`、`payloads/e2_daemon_lifecycle.py` | 无既有实验基建可复用 | 待建（`.design/daemon-liveness/payloads/`） |

## 2. 影响面与不改清单

```
改动面（step#1/#2）：
  server/daemon_autostart.py        降级分支改造 + 降级事件持久化 + stderr 重定向 + 中介 spawn
  server/host_process_registry.py   stale 回填补死亡口径字段
  scripts/refresh_shared_runtime.ps1 Start-DaemonDetached 同款修复 + LogPath 接线
  tests/test_host_process_registry.py      降级事件/死亡口径用例
  tests/test_daemon_autostart_windows.py   中介分支/801 兼容用例
  rust_ext/src/daemon/…              last-gasp panic hook（E12，实现者按既有 log 基建择位）

明确不动：
  server/daemon_mutex.py            host 互斥（D3 根修成果）
  cli/daemon_commands.py            start 入口（走 spawn_http_daemon，自动继承修复）
  rust_ext/src/daemon/task_collab*  治理面
  daemon 判活/冷却/manifest 权威（D3/F6 既有防线 E10）
```

## 3. 调用图留痕

```
cw daemon start (cli/daemon_commands.py:623)
  └─> spawn_http_daemon (server/daemon_autostart.py:545)
        ├─> authority_daemon_diagnostic   # manifest 判活（reuse）
        ├─> acquire_host_daemon_mutex     # host 互斥（reuse）
        ├─> _popen_detached_win32         # ★ 本卡主修点（extend）
        │     ├─ [成功] breakaway 脱离 job
        │     ├─ [winerror=5/801] logger.warning → 降级 Popen   # 静默连坐入口
        │     └─ [修复后] winerror=5 → _spawn_via_broker_win32（new）/ 显式失败
        ├─> reconcile_stale               # stale 回填（extend：补死亡口径）
        ├─> register_process              # 启动记录
        └─> health 等待窗口

scripts/refresh_shared_runtime.ps1 Start-DaemonDetached   # 同型修复（extend）
```

行号口径：`d5eef90` 实测；spawn 链在 `dbc9994`→`d5eef90` 间未变。锚定一律用符号名。
