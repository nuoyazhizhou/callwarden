# step#1 instrument 证据（卡 #1-#3，C1 + C4）

- **task**: `T-1795912295988-d2241a30` step#1/#2/#3（instrument 组）
- **executor**: executor-daemonlive-2
- **执行时间**: 2026-11-29 +0800
- **依据 HEAD**: `a74b24a`（H1 确认门 CONFIRM 后）

## 改动摘要

### C1 — `server/daemon_autostart.py`

1. 新增 `_degrade_events_path()`：降级事件 JSONL 落盘路径
   `<runtime_dir>/degrade-events.jsonl`（延迟引用
   `host_process_registry._RUNTIME_DIR` 保持单一来源，可被测试重定向）。
2. 新增 `_daemon_spawn_log_path()`：daemon 子进程 stdout/stderr 持久日志路径
   `<runtime_dir>/daemon-stderr.log`。
3. 新增 `_record_degrade_event(winerror, cmd, downgraded)`：JSONL 追加一行
   `{ts, pid, winerror, downgraded, cmd}`；写失败捕获 OSError 记 logger，
   不阻断 spawn 主流程（契约 C1 异常路径）。
4. 新增 `_open_spawn_log()`：append 模式打开持久日志句柄；失败返回 None
   退回 DEVNULL。
5. `_popen_detached_win32` 改造：
   - stdout/stderr 从 `DEVNULL` 改为持久日志句柄（两处 spawn 点
     `_start_daemon_windows` / `spawn_http_daemon` 均经此 helper，自动覆盖）；
   - 降级分支（winerror∈{5,801}）重试成功/失败均调用
     `_record_degrade_event` 落盘（downgraded=True/False）；
   - breakaway 成功路径 flags 字节级不变。

### C4 — `server/host_process_registry.py`

`reconcile_stale` 回填 stale 时追加：
- `died_detected_at`：本次 reconcile 时间（epoch 秒）；
- `lifetime_seconds`：`died_detected_at - process_start_time`（start_time
  缺失/非法时置 null，取值异常不阻断 reconcile）。

只增字段不改既有字段；`read_all`/`compare_with_manifest` 消费方向后兼容
（已核实 Rust 侧不消费该文件，无严格反序列化风险）。

### 测试 — `tests/test_host_process_registry.py`

新增 5 个用例（8b 节）：
- `test_degrade_event_jsonl_persisted_on_fallback`：winerror=5/801 各触发一次
  降级，断言 JSONL 恰 2 行、字段齐备、801 downgraded=True；
- `test_degrade_event_write_failure_does_not_block_spawn`：落盘路径父目录为
  文件 → 写失败，spawn 仍成功；
- `test_spawn_stderr_redirected_to_persistent_log`：stdout/stderr 为同一
  持久日志句柄且落在 runtime 目录；
- `test_reconcile_stale_records_death_metrics`：died_detected_at 落在
  reconcile 窗口内、lifetime_seconds 为正数、既有字段不变；
- `test_reconcile_stale_lifetime_null_when_start_time_missing`：start_time
  缺失 → lifetime_seconds 为 null。

## 测试结果

- `tests/test_host_process_registry.py`：29 passed（含新增 5 例）
- `tests/test_daemon_autostart_windows.py`：passed（1 skip 为平台标记）
- 合并输出见 `step1-test-output.txt`

## 红线遵守

- 未触碰共享 daemon（6374）：无重启、无杀、无 manifest/registry/DB 写入。
- 生产代码仅改白名单文件 `server/daemon_autostart.py`、
  `server/host_process_registry.py`。
