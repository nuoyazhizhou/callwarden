# daemon last-gasp 退出记录 — 步骤级契约（R0）

- **feature**: daemon-lastgasp
- **阶段**: R0（契约初版）
- **生成时间**: 2026-11-29 17:35 +0800
- **依据 HEAD**: `fb212dc`
- **契约单源**: 本文件是 C1-C5 的唯一契约来源；`task-map.md` 只做卡片↔task 映射，不重复契约正文。

---

## 1. 契约卡片

### C1 — `daemon::last_gasp` 模块（new，step#1）

| 项 | 内容 |
|---|---|
| 落点 | `rust_ext/src/daemon/last_gasp.rs`（新建）+ `rust_ext/src/daemon/mod.rs` 加 `pub mod last_gasp;` |
| 公开签名 | `pub fn install_panic_hook()`；`pub fn record_exit(reason: &str, message: &str)`；`pub fn last_gasp_path() -> std::path::PathBuf`（名称可调，语义不得变） |
| `install_panic_hook` | `std::panic::set_hook` 安装；**幂等**（AtomicBool 守卫，重复调用只装一次）。hook 行为：① 组装记录（reason="panic"，message = panic payload downcast String/&str、兜底 "unknown panic"；location = `PanicHookInfo::location()` 的 file:line:col；thread = `std::thread::current().name()`）→ ② `append_record` 落盘 → ③ **链式调用先前的 hook**（保留默认 stderr panic 输出，被 C1 的 daemon-stderr.log 捕获）。hook 内**零 unwrap、全 best-effort**——hook 自身 panic 会 abort，属红线 |
| `record_exit` | 写一行 reason ∈ {exit, signal} 记录（reason 原样记录，不做枚举校验）；在 serve 主循环断点处调用、graceful shutdown 完成前落盘 |
| `last_gasp_path` | `CW_DAEMON_LAST_GASP_PATH` env 优先（测试/实验隔离缝，生产不设置）；否则 `http_manifest_dir().join("runtime").join("last-gasp.jsonl")`（复用 E3，与 degrade-events.jsonl / daemon-stderr.log / host-process-registry.json 同根） |
| 内部 `append_record` | 单行 JSON（serde_json）+ `\n`，`OpenOptions::append(true).create(true)` 追加，父目录 `create_dir_all`；`Mutex` 串行化（多线程同时 panic 不丢行）；写失败仅 `eprintln!`，**不 panic、不阻断调用方** |
| version 字段 | `install_panic_hook` 时调用 `current_git_commit()`（E4 reuse）一次并缓存 `OnceLock<String>`（启动一次性 git 子进程开销，约 10-30ms）；记录时读缓存。exe_sha256：`compute_binary_sha256()`（E5 reuse）惰性缓存（首次写记录才读 exe，正常启动零开销） |
| 异常路径 | ① 磁盘只读/目录缺失 → append 失败 → eprintln，退出流程继续；② env 指向不可写路径 → 同上；③ git 不可得 → version="unknown"，记录照写；④ 重复安装 → 幂等跳过 |
| 校验归属 | 模块自写自读；落盘格式由本模块单测断言（无外部校验方） |
| 复用/新建 | new（symbol-anchor E6 反证：全仓无 set_hook、无 last-gasp 符号）；内部复用 E3/E4/E5 |
| 测试要点 | AC-1-3 / AC-2-1：schema 字段齐备断言；env 覆盖隔离；只读目录 best-effort 不 panic；hook 端到端（catch_unwind + 临时路径，mutex 串行防测试并发互扰） |

### C2 — `cw_daemon.rs` 接线（extend，step#1）

| 项 | 内容 |
|---|---|
| 现状 | `main`（cw_daemon.rs:26）按 cfg 分发；`windows::serve`（3462）/ `unix::serve`（~1215）主循环两断点后 graceful shutdown 返回，无退出记录 |
| 目标行为 | ① `fn main()` **首行**加 `callwarden_core::daemon::last_gasp::install_panic_hook();`（平台中立，unix/windows 同时覆盖，先于任何线程创建）；② `windows::serve`：`STOP_FLAG` 断点（3854）→ `record_exit("signal", "console ctrl event (Ctrl+C/Ctrl+Break)")`；`http_stop` 断点（3860）→ `record_exit("exit", "daemon.shutdown RPC")`；③ `unix::serve`：`stop_flag` 断点（1730）→ `record_exit("signal", "SIGTERM/SIGINT")`；`http_stop` 断点（1735）→ `record_exit("exit", "daemon.shutdown RPC")` |
| 兼容性 | serve 其余路径字节级不变；early `return 1`（配置/bind/schema 启动失败）**不写** last-gasp——该边界由 C1 的 daemon-stderr.log 承载（requirements-brief §2），不扩 |
| 异常路径 | record_exit 内部失败不影响退出流程（C1 契约保证）；hook 安装失败（set_hook 不失败，幂等守卫） |
| 测试要点 | AC-1-1 / AC-1-2：[READ] 源码断言安装点与断点；[EXP] E2(a)(b) 承载 |

### C3 — `lastgasp-panic-selftest` hidden 子命令（new，step#2）

| 项 | 内容 |
|---|---|
| 落点 | `rust_ext/src/bin/cw_daemon.rs` windows/unix 两份 `Cli`/`Command` 各加一个变体 |
| 签名 | clap `#[command(hide = true)]` 子命令 `LastgaspSelftest`，无参数 |
| 行为 | hook 已在 main 首行安装；子命令体执行 `panic!("lastgasp selftest: intentional panic")` 后进程按 panic 语义退出（exit code 101） |
| 约束 | **不进 serve 生产路径**；仅 E2(b)/实验用；panic 消息含固定标记 `lastgasp selftest:` 便于 E2 断言 |
| 测试要点 | AC-2-3：[READ] hide=true + serve 路径不含该分支；[EXP] 由 AC-2-2(b) 承载 |

### C4 — cargo 单测（new，step#2）

| 项 | 内容 |
|---|---|
| 落点 | `rust_ext/src/daemon/last_gasp.rs` `#[cfg(test)]` |
| 用例清单 | ① `record_exit` 写临时路径 → 读回断言单行 JSON、必填字段（ts/pid/reason/message/version）齐备、ts 为合理 unix 秒、pid 为当前进程；② `CW_DAEMON_LAST_GASP_PATH` 指向 tmp_path → 断言落盘位置随 env、不污染真实 `~/.callwarden`；③ 指向只读/不存在且不可建目录 → 断言不 panic、返回后进程正常；④ hook 端到端：env 指向临时文件 → install → `catch_unwind(|| panic!("test marker"))` → 断言文件含 reason="panic"、message 含 "test marker"、location 非空（用 mutex 串行 + 恢复默认 hook，防并发测试互扰） |
| 环境注意 | env 设置用 `std::env::set_var`（测试进程内）；④ 类用例与其它 panic 相关测试互斥（mutex） |
| 测试要点 | AC-2-1：`cargo test last_gasp` 全绿 |

### C5 — E2 实验 + 结果登记（new，step#3）

| 项 | 内容 |
|---|---|
| 落点 | `payloads/e2_lastgasp.py`（新建）→ `e2-lastgasp-results.json`；结论入 `experiment-results.md`（新建） |
| 隔离 | 沿用 daemon-liveness E2 三重隔离：`USERPROFILE=<tmp>`（manifest/单实例锁/last-gasp 全落 `<tmp>/.callwarden`）+ `CW_DAEMON_TASK_DB=<tmp>\task.db` + `--http-bind 127.0.0.1:<独立端口>`；只杀实验 pid；实验后删 `<tmp>`；不碰共享实例（pid 3120 / 12690） |
| 场景 (a) | 直启隔离 daemon（等 health 就绪）→ `cw daemon stop`（USERPROFILE 同重定向，走 daemon.shutdown RPC 优雅路径，E9 reuse）→ 进程退出后读 `<tmp>/.callwarden/runtime/last-gasp.jsonl` → 断言最后一行 reason="exit"、message 含 "shutdown RPC"、pid 匹配 |
| 场景 (b) | 直启隔离 daemon → 等 health 就绪 → 用同一二进制跑 `lastgasp-panic-selftest`（同 USERPROFILE）→ 进程退出（101）后断言 last-gasp.jsonl 新增 reason="panic"、message 含 "lastgasp selftest:"、location 非空、pid 匹配 |
| 场景 (c) | 直启隔离 daemon → 记录当前 jsonl 行数 → `taskkill /F` → 断言行数**不变**（负对照：能力边界如实声明） |
| 输出 | `e2-lastgasp-results.json`：每场景 {scenario, daemon_pid, records_before, records_after, matched_record, pass} |
| 沙箱限制 | 与 daemon-liveness E1 同类：嵌套进程创建可能被 executor 沙箱拦截；不可执行则记 N/A 留证，由主理人裁定补跑环境（未决项 §5） |
| 测试要点 | AC-2-2 三场景；AC-3-2 health 前后留痕 |

## 2. 门禁核对（G6 四件套）

- 方案对比 ≥2（含失效模式）：requirements-brief §3（A 推荐 / B 否决 3 条理由 / C 否决 + 兜底收编）。
- 被否决理由逐条：requirements-brief §3 方案 B（3 条）、方案 C（1 条 + 兜底说明）。
- 异常场景矩阵 ≥8：requirements-brief §4（12 类）。
- 未决项三态：requirements-brief §5（confirmed 3 / assumption 1 / open 4）。

## 3. 纪律红线（贯穿所有 step）

- 共享 daemon（pid 3120 / 127.0.0.1:12690）只读：禁止重启/杀/写其 manifest/registry/DB；禁止 task.apply/close/supersede。
- 实验三重隔离：USERPROFILE 重定向 + CW_DAEMON_TASK_DB + 独立 endpoint；实验 pid 记录、实验后清理。
- 生产代码改动仅限 symbol-anchor §2 白名单；step target_file 逐条对应。
- 不碰工作树并行线未提交文件（含 `rust_ext/src/bin/cw_daemon.rs` 上的 T8 整改未提交改动——本卡 executor 改同文件前须与主理人确认落地顺序，见 requirements-brief §5 未决项）。
