# step#1 fix 证据 — cw_daemon.rs 接线（C2 + C3）

- task: T-1795945067436-04adf1c4
- step: #1 (fix), Step ID S-1795945067445-0531dae8
- executor: executor-lastgasp-01 (inst-lastgasp-20261129-01)
- 基线 HEAD: 8bf91ca（step#0 提交后）
- 日期: 2026-11-29

## 改动（`rust_ext/src/bin/cw_daemon.rs`，共 5 处）

1. **`fn main()` 首行**（平台中立）：加 `callwarden_core::daemon::last_gasp::install_panic_hook();`
   + 2 行注释——unix/windows 同时覆盖，先于任何线程创建（AC-1-1）。
2. **unix `Command` 枚举**：加 `#[command(hide = true)] LastgaspSelftest` 变体（C3）。
3. **unix `main` match**：加 `Some(Command::LastgaspSelftest)` 分支——
   `panic!("lastgasp selftest: intentional panic")`（固定标记，exit 101）。
4. **unix `serve` 主循环两断点**（AC-1-2）：
   - `stop_flag` 断点 → `record_exit("signal", "SIGTERM/SIGINT")`
   - `http_stop` 断点 → `record_exit("exit", "daemon.shutdown RPC")`
5. **windows `Command` 枚举 + `main` match**：对称加 hidden `LastgaspSelftest`（C3）。
6. **windows `serve` 主循环两断点**（AC-1-2）：
   - `STOP_FLAG` 断点 → `record_exit("signal", "console ctrl event (Ctrl+C/Ctrl+Break)")`
   - `http_stop` 断点 → `record_exit("exit", "daemon.shutdown RPC")`

零侵入核对：serve 其余路径字节级不变；early `return 1`（配置/bind/schema 启动失败）
不写 last-gasp（边界由 C1 daemon-stderr.log 承载）；selftest 分支不进 serve 路径。

## 验证

```
$ cd rust_ext && cargo check --bin cw-daemon
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1.79s
```

- 编译通过；告警均为既有（task_supersede.rs / gate_session.rs / _mcp_common_handlers.rs
  等未用 import），无 last_gasp / cw_daemon.rs 本次改动相关告警。
- `git diff` 核对：仅 cw_daemon.rs 一个文件、5 处插入（main 首行 3 行、
  unix enum+match+2 断点、windows enum+match+2 断点）。

## 风险

- E2(b) 依赖 selftest 子命令 panic 语义 exit code 101——由 step#3 实验实测承载。
- 隐藏子命令两平台各一份（cfg 隔离），本机仅编译 windows 侧；unix 侧语法由
  cfg(unix) 条件编译保证（本次无 linux 环境实测，属平台对称性设计）。
