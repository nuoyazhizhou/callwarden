# 根修卡 step#4 行为级验收证据（T-1795507699058-41d9fcbc）

- step：#4 test / S-1795507699843-70a17d40
- 验收标准（D1）：全仓构建期间 /api/health 与只读 RPC 端到端延迟 <2s
- executor：executor-roofix-alm01 / sess-executor-roofix-alm01-20261125
- target_file：tests/test_refresh_build_availability.py

## 隔离合规（约束 2）

测试全程用 `w3_live` fixture 的隔离 daemon，绝不触碰共享 daemon（PID 28728）：
- `setup_w3_client` → `spawn_isolated_daemon(bin, data_root, http_bind="127.0.0.1:0")`：
  动态端口、USERPROFILE 重定向到 `data_root/userhome`、独立 task.db/registry.db、
  独立 mTLS 身份；teardown `proc.kill()` + `restore_w3_env()`。
- 实测日志两次 `find_daemon_binary -> rust_ext/target/debug/cw-daemon.exe
  sha256=90B0E78B85158DB8FA8807F18E1D1BAB8DBAAC5958CE4D02B1B03ECB860E075C`。

## 二进制核验（约束 3：无需重编译共享 runtime）

字节级核验各候选二进制的 Step2 修复标记 `read_conn`：
| 二进制 | mtime | read_conn |
|---|---|---|
| rust_ext/target/release/cw-daemon.exe（测试顶部 CW_DAEMON_BIN 指向） | 11-24 21:47 | 0（旧，无 Step2） |
| rust_ext/target/debug/cw-daemon.exe | 11-26 17:35 | 1（含 Step2） |
| rust_ext/target/stage-refresh/release/cw-daemon.exe | 11-27 00:22 | 1（含 Step2） |

`find_daemon_binary` 按 mtime 取最新候选，实测选中 **debug 二进制**（11-26 17:35，
含 Step1/Step2 修复；Stage1 标记「后台线程提前退出」=1、Step2 标记 read_conn=1）。
因此隔离 daemon 跑的是含 D1/D2 修复的构建，**无需 cargo build、无需
refresh_shared_runtime.ps1、未重启任何共享 daemon**——约束 3 不触发。

## 测试改动（commit fea9339）

- 原测试仅断言「探测零超时」（客户端超时 5s），不足以证明 <2s 硬线，且无延迟
  实测数据。
- 新增 `_AVAILABILITY_BOUND_SECS=2.0`；`_probe_loop` 逐次记录 health/rpc 端到端
  延迟到 `health_latencies`/`rpc_latencies`。
- 新增 `_assert_availability(stats, phase)`：断言零失败 + 探测次数充足（防假绿）+
  最大延迟 <2s；两处测试改用它并 `print` 实测数据。5s 客户端超时仅作兜底。

## 实测数据（本次运行）

- 单测 refresh（`test_refresh_large_repo_probes_stay_alive`）：
  `/health max=0.343s` / `/v1/rpc max=0.557s`（health_ok=12 rpc_ok=12）。
- 单测 build（`test_build_graph_timeout_background_probes_stay_alive`）：
  `/health max=0.100s` / `/v1/rpc max=0.070s`（health_ok=125 rpc_ok=125）。
- 完整文件合并跑（`pytest -s tests/test_refresh_build_availability.py`，共享 module
  fixture，EXIT=0）：
  - refresh：`/health max=0.387s` / `/v1/rpc max=0.333s`（13 次探测各）
  - build：`/health max=0.113s` / `/v1/rpc max=0.119s`（206 次探测各）
- 全部远低于 2s 验收硬线（最坏 0.557s，余量 ~3.6x）。

## 回归

- 全量回归（7 文件基线组：host_process_registry + daemon_mutex + mcp_daemon_startup
  + http_autostart_selfheal + http_daemon_default_transport + daemon_autostart +
  daemon_autostart_windows）：89 passed / 10 skipped / 0 failed（与 F7 基线一致，零破坏）。
- py_compile OK。

## commit

`fea9339`，仅 tests/test_refresh_build_availability.py，+47/-19，git add -f 精确路径。

## 风险 / open 项

- 隔离 daemon 用的是 debug 构建（11-26 17:35），晚于 Step1(11-25 14:25)/Step2(11-26
  07:35) commit 且字节含修复标记；但当前 HEAD 的 fs_handlers.rs 又经另一任务线
  (T-1795682155369) 于 11-28 更新，debug 二进制不等于当前 HEAD 全量源码——本验收
  只针对 D1/D2 修复版二进制，符合 step#4「验证修复后行为」的目标。
- 延迟为隔离环境实测，机器负载会影响绝对值；断言用 <2s 硬线而非固定基线，抗环境波动。
- 未碰 task.apply/close/supersede、schema、role_prompts；未重启共享 daemon。
