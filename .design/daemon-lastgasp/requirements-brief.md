# daemon last-gasp 退出记录 — 需求简报（R0）

- **feature**: daemon-lastgasp
- **阶段**: R0（F-1 承接立项 + 方案对比 + 异常矩阵）
- **生成时间**: 2026-11-29 17:35 +0800
- **依据 HEAD**: `fb212dc`
- **来源**: daemon-liveness 卡 `T-1795912295988-d2241a30`（closed/completed，终审 PASS，verdict V-30fefc75）终审 **F-1（中）**：AC-01-2 的 last-gasp panic hook 未实现，且该卡 task-map §2 各 step 均未承载——规划层映射缺口。主理人已批准立项承接。
- **需求编号**: **REQ-GAP**（现有需求只定义「daemon 必须分离启动」与 F6/breakaway 根修，daemon-liveness 卡补了「死亡可观测」的 registry 口径与 stderr 落盘，但未覆盖「daemon 进程退出前写结构化 last-gasp 记录」这一要求；AC-01-2 原文见 `.design/daemon-liveness/ac-map.md:31`）
- **与 daemon-liveness 卡的关系**: **续卡/补强，非 supersede**。该卡已 closed，不重开；本卡只承接其 AC-01-2 中**未落地的 last-gasp 半边**。AC-01-2 的另一半（stderr 不再裸 DEVNULL，重定向到 runtime 下日志文件）已由该卡 C1 落地并生产实证（`server/daemon_autostart.py` `_open_spawn_log` + PS 侧 `$LogPath` 接线，daemon-stderr.log 生效）——本卡**引用不重复建设**。

---

## 0. REQ 判定（REQ-GAP）

| 判定要素 | 结论 |
|---|---|
| 现有 REQ 是否覆盖 | **否**。Req 14.24（分离启动）与 F6 根修卡均不涉及退出记录；daemon-liveness 卡 REQ-GAP 只补了「降级事件/registry 死亡口径/stderr 重定向」，其 ac-map.md:31 的 AC-01-2 虽写了 last-gasp，但 task-map §2 无 step 承载（终审 F-1 核实：7 个 commit 零 rust_ext 改动、全仓 grep `last-gasp` 仅设计文档命中） |
| 缺口性质 | daemon（Rust cw-daemon.exe）退出时无结构化记录：panic 无 hook、优雅退出无埋点。死亡原因只剩 daemon-stderr.log 文本日志可翻（C1 成果），无 ts/pid/reason/version 结构化字段，H3（daemon 自身 panic）类假设的排除缺最后一环 |
| 判定 | **REQ-GAP**，由本卡承接。原 AC-01-2 记 PARTIAL 的续办单 |

## 1. 现状复核（planner 独立核实，未采信二手结论）

| # | 环节 | 复核结论 | 证据 |
|---|---|---|---|
| 1 | last-gasp 零实现 | **确认**：全仓 `grep last-gasp` 仅 `.design/` 文档命中；Rust 侧 `grep "set_hook\|panic::"` 无 daemon panic hook（仅 cw_cli.rs:1109 `resume_unwind`，与 daemon 无关） | 全仓 grep |
| 2 | 优雅退出路径 | **确认**：Windows daemon 停止来源仅两个——主循环 `STOP_FLAG`（控制台 Ctrl 事件，cw_daemon.rs:3854）与 `http_stop`（daemon.shutdown RPC，cw_daemon.rs:3860）；断点后走 graceful shutdown（cw_daemon.rs:3921-3930）返回 0。无任何退出记录 | `rust_ext/src/bin/cw_daemon.rs:3849-3931` |
| 3 | Windows 后台停止语义 | **确认**：`cw daemon stop` 优先 daemon.shutdown RPC（优雅，`cli/daemon_commands.py:540-545`），失败回退 `taskkill /F`（硬杀，`cli/daemon_commands.py:420-446`）。DETACHED_PROCESS 启动的 daemon 无控制台，Ctrl 事件不可达 | 源码核对 |
| 4 | 日志/版本基建可复用 | **确认**：Rust 侧已有 `http_manifest_dir()`（`http_server.rs:2288`，USERPROFILE/HOME → `~/.callwarden`）、`current_git_commit()`（`http_server.rs:2300`，health 端点生产实证返回真实 hash）、`compute_binary_sha256()`（`http_server.rs:2317`）、`sha2` crate 依赖（`Cargo.toml:91`） | 源码核对 |
| 5 | runtime 目录同根 | **确认**：Python `_RUNTIME_DIR = ~/.callwarden/runtime`（`host_process_registry.py:39`），registry/degrade-events.jsonl/daemon-stderr.log 均在此；Rust 按 USERPROFILE 重定向即随 manifest/单实例锁同根隔离（E2 实验先例） | 源码核对 |
| 6 | 并行线提示 | `rust_ext/src/bin/cw_daemon.rs` 工作树有未提交改动（T8 资源治理整改，121 insertions），与本卡改动点（main 首行 / serve 断点 / 新子命令）不重叠但同文件——executor 开工前须确认并行线已提交或协调 rebase | `git status` |

## 2. 目标（本卡边界）

**做**：
1. Rust daemon 启动时安装 panic hook：任意线程 panic 时向 `<runtime>/last-gasp.jsonl` 追加结构化记录（ts/pid/reason/message/version），链式调用保留默认 panic 输出（stderr → daemon-stderr.log，C1 成果）。
2. 优雅退出路径埋点：daemon.shutdown RPC → reason="exit"；控制台 Ctrl 事件 / unix SIGTERM/SIGINT → reason="signal"，message 标明来源。
3. E2 隔离实验三场景验证（优雅停 / 注入 panic / 强杀负对照）+ cargo 单测。

**不做**（防扩卡）：
- 不动 stderr 重定向（C1 已落地）；不动 `server/daemon_autostart.py`（Rust 侧从 USERPROFILE 自派生路径，无需 Python 传 env）。
- 不动 registry 死亡口径（daemon-liveness C4 已落地 `died_detected_at`/`lifetime_seconds`）；强杀场景由该口径兜底，两层互补。
- 不碰 `task_collab*` 治理面、`daemon_mutex`/judgment 既有防线、schema、role_prompts。
- 不碰共享 daemon（当前 pid 3120 / 127.0.0.1:12690，处于更替期）：只读 health 留痕，不重启不杀。
- 启动期早期失败（配置/bind/schema `return 1`）**不写** last-gasp：这些输出已被 C1 的 daemon-stderr.log 持久捕获，重复埋点属过度工程（约 15 个 return 点）——边界如实声明。

## 3. 方案对比（G6 门禁：≥2 方案 + 被否决理由）

### 方案 A（推荐）：进程内 panic hook + 优雅退出埋点，落 runtime/last-gasp.jsonl

`std::panic::set_hook`（std 标准能力，零新依赖）在 daemon main 首行安装；hook 写一行 JSONL（reason="panic"，含 message/location/thread），随后链式调用先前 hook 保留默认 stderr 行为。优雅退出两个断点各加一行 `record_exit`。

- 失效模式：(a) 强杀（TerminateProcess/taskkill /F）hook 不执行 → 能力边界，由 registry 死亡口径（C4）+ daemon-stderr.log 兜底，两层互补；(b) hook 内写盘失败 → best-effort 仅 eprintln，绝不 panic、不阻断退出；(c) 多线程同时 panic → Mutex 串行追加；(d) 非 repo CWD 下 `current_git_commit()` 返回 "unknown" → 与 manifest/health 同源同退化，仅诊断信息降级不影响 AC。
- 为何推荐：进程内自省能拿到**只有进程自己知道的信息**（panic message、location、线程名）；零新进程、零部署面；与 C1 stderr 文本日志形成「结构化 + 文本」互补。

### 方案 B（否决）：外部 watchdog 轮询进程存活 + 退出码

否决理由：(1) 只能记录「死了」，拿不到「为什么死」（无 panic message/location）；(2) watchdog 自身的生命周期/部署/看护问题无解（谁看 watchdog），治理面扩大；(3) daemon-liveness C4 的 registry reconcile 已承担「死了」的记录口径，重复建设。

### 方案 C（否决）：仅依赖 C1 的 stderr 文本日志 + 人工翻查

否决理由：非结构化、无 schema、无 pid/version 字段、死亡时序与日志行需人工对齐——正是 F-1 指出的缺口。但其价值保留：panic hook 链式调用让默认 panic 输出继续进 daemon-stderr.log，作为 last-gasp 写盘失败时的兜底层。

## 4. 异常场景矩阵（≥8，共 12）

| # | 场景 | 现行为 | 期望行为（本卡后） | 覆盖 |
|---|---|---|---|---|
| 1 | daemon 任意线程 panic（H3 场景） | 仅默认 stderr 输出（C1 后落 daemon-stderr.log，无结构） | hook 追加 reason="panic" 记录（message/location/thread）+ 链式保留默认输出 | AC-1-1 / E2(b) |
| 2 | panic 时磁盘只读/目录缺失 | — | best-effort 失败仅 eprintln，进程仍按原样退出，不影响退出码 | AC-1-3 / 单测 |
| 3 | 优雅退出（daemon.shutdown RPC） | 无记录 | reason="exit"、message 标明 RPC 来源 | AC-1-2 / E2(a) |
| 4 | 控制台 Ctrl+C/Ctrl+Break（有控制台场景） | 无记录 | reason="signal"、message 标明 console ctrl | AC-1-2 |
| 5 | unix SIGTERM/SIGINT | 无记录 | reason="signal"（对称接线，验收以 Windows 为主） | AC-1-2 |
| 6 | taskkill /F / TerminateProcess 强杀 | 无记录 | **hook 不执行、无记录**（能力边界，如实声明）；由 registry 死亡口径 + daemon-stderr.log 兜底 | E2(c) 负对照 |
| 7 | last-gasp.jsonl 不存在/首次写入 | — | 自动创建父目录，append 模式追加 | AC-1-3 / 单测 |
| 8 | 多线程同时 panic | — | Mutex 串行追加，不丢行、不重入 panic | 单测 |
| 9 | last-gasp 写入失败不阻断退出 | — | 退出流程照常完成（graceful shutdown 不被观测失败拖死） | AC-1-3 / 单测 |
| 10 | 实验实例与共享 daemon 并存 | — | USERPROFILE 重定向使 last-gasp 与 manifest/单实例锁同根隔离；`CW_DAEMON_LAST_GASP_PATH` 测试缝双保险 | E2 / AC-3-2 |
| 11 | git 不可得（非 repo CWD / broker 启动） | — | version="unknown"，记录照写（与 health 端点同源同退化） | 单测 / E2 实测 |
| 12 | panic hook 自身缺陷 panic | — | 风险控制：hook 内零 unwrap、全 best-effort；hook 路径单测覆盖 | 单测 |

## 5. 未决项（三态）

| 项 | 状态 | 说明 |
|---|---|---|
| AC-01-2 last-gasp 半边未实现、无 step 承载 | **confirmed** | 终审 F-1 核实 + planner 独立 grep 复核（§1#1） |
| Rust daemon 无 panic hook、优雅退出无埋点 | **confirmed** | 源码核对（§1#2） |
| runtime 目录与隔离机制 | **confirmed** | `~/.callwarden/runtime` + USERPROFILE 重定向同根隔离（§1#5） |
| panic hook 可覆盖绝大多数 daemon 崩溃（除 abort/强杀） | **assumption** | Rust panic 语义保证走 hook；E2(b) selftest 验证机制层 |
| 强杀场景死亡记录是否需要本卡补 | **open**（建议不补） | C4 registry 死亡口径已有 `died_detected_at`/`lifetime_seconds`；本卡上线后观察其是否够用，不够另立 adjacent 单 |
| `current_git_commit()` 在 broker（WMI/schtasks）启动链下的实际取值 | **open** | 依赖 daemon CWD；E2 实测确认。退化为 "unknown" 不影响 AC，仅诊断信息降级 |
| E2(c) taskkill 负对照在 executor 沙箱是否可执行 | **open** | 与 daemon-liveness E1 同类沙箱限制（嵌套进程创建可能被拦截）；不可执行则记 N/A 留证，由主理人裁定补跑环境 |
| cw_daemon.rs 并行线（T8 整改未提交）与本卡的落地顺序 | **open** | executor 开工前与主理人确认：并行线先提交则无冲突；否则本卡改动点与其不重叠，按行级 rebase 处理 |

## 6. 验收口径摘要（详见 ac-map.md）

- **panic 可观测**：注入 panic 后 last-gasp.jsonl 出现 reason="panic" 记录，字段齐备（ts/pid/reason/message/version）。
- **优雅退出可观测**：RPC 优雅停止后出现 reason="exit" 记录；强杀后无新记录（负对照，边界如实）。
- **零侵入**：生产 serve 路径除 hook 安装与断点埋点外字节级不变；selftest 子命令不进 serve 路径。
- **共享实例不受扰**：E2 走 USERPROFILE+DB+endpoint 三重隔离；全程只读共享 daemon。
