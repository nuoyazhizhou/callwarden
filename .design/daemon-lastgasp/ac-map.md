# daemon last-gasp 退出记录 — AC 映射（R0）

- **feature**: daemon-lastgasp
- **阶段**: R0（初版）
- **生成时间**: 2026-11-29 17:35 +0800
- **依据 HEAD**: `fb212dc`
- **REQ**: REQ-GAP（详见 `requirements-brief.md` §0）
- **承接**: daemon-liveness 卡 `T-1795912295988-d2241a30` 终审 F-1——原 AC-01-2（`.design/daemon-liveness/ac-map.md:31`）的 last-gasp 半边。stderr 重定向半边已由该卡 C1 落地，不在本卡。
- **追溯单源**: 任务映射只在 `task-map.md`；本文件只定义 AC 与证据采集方式。

---

## 0. 验收原则

一条 AC 只有在**能给出机器可复现的证据**时才算可验收。证据三类（沿用 daemon-liveness 口径）：

- **[EXP]** 实验脚本（payloads/ 内）在受控环境跑出 JSON 结果（隔离 daemon，USERPROFILE+DB+endpoint 三重隔离）。
- **[UNIT]** 单测（cargo test），断言记录落盘、schema 字段、best-effort 行为。
- **[READ]** 源码/配置静态断言（防回归，不作唯一证据）。

禁止把「读代码觉得对」当 PASS；未落地的 AC 记 FAIL 或 N/A 并说明理由。共享 daemon（当前 pid 3120 / 127.0.0.1:12690）只读探活（`cw daemon health`），任何 AC 不得要求重启/杀共享实例。**能力边界如实验收**：强杀（TerminateProcess/taskkill /F）场景 hook 不执行是设计边界，负对照「无新记录」即 PASS，不由本卡记 FAIL。

---

## 1. AC 列表

### step#1 rust 实装（fix）

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-1-1** | panic hook：daemon 启动即安装（`cw_daemon.rs` main 首行，平台中立）；任意线程 panic 时向 `<runtime>/last-gasp.jsonl` 追加一行 reason="panic" 记录，message 含 panic 信息、location 含 file:line；随后链式调用先前 hook（默认 stderr panic 输出保留，进 C1 的 daemon-stderr.log） | [UNIT] hook 端到端单测（catch_unwind + 临时路径）；[READ] main 首行安装点 + 链式调用源码断言 | 必过 |
| **AC-1-2** | 优雅退出埋点：windows serve 的 `STOP_FLAG` 断点写 reason="signal"（console ctrl）、`http_stop` 断点写 reason="exit"（daemon.shutdown RPC）；unix serve 对称接线（SIGTERM/SIGINT → signal，RPC → exit）；记录在进程退出前落盘 | [READ] 两平台断点源码断言；[EXP] E2(a) RPC 优雅停止场景 | 必过 |
| **AC-1-3** | 记录 schema：单行 JSON，必填字段 `ts`（unix 秒）/`pid`/`reason`（panic\|exit\|signal）/`message`/`version`（git hash，不可得时 "unknown"）；可选字段 `exe_sha256`/`location`/`thread`；写失败不 panic、不阻断退出、不影响 daemon 启动（启动路径零新增阻塞） | [UNIT] schema 断言 + 只读目录 best-effort 用例 | 必过 |

### step#2 测试（test）

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-2-1** | cargo 单测：记录函数 JSONL 落盘字段齐备；`CW_DAEMON_LAST_GASP_PATH` env 覆盖路径隔离；只读/缺失目录 best-effort 不 panic；panic hook 端到端（catch_unwind + 临时路径，串行化） | [UNIT] `cargo test` last_gasp 模块全绿 | 必过 |
| **AC-2-2** | E2 三场景（隔离 daemon：USERPROFILE 重定向 + 临时 DB + 独立 endpoint，不碰共享实例）：(a) daemon.shutdown RPC 优雅停止 → 出现 reason="exit" 记录；(b) lastgasp-panic-selftest 注入 panic → 出现 reason="panic" 记录；(c) taskkill /F 强杀 → **无新记录**（能力边界负对照） | [EXP] `payloads/e2_lastgasp.py` JSON 结果（e2-lastgasp-results.json） | 必过（(c) 无记录即 PASS） |
| **AC-2-3** | selftest 子命令：hidden（clap `hide = true`）、不进 serve 生产路径、panic 消息含固定标记（便于 E2 断言） | [READ] 子命令定义源码断言；[EXP] 由 AC-2-2(b) 承载 | 必过 |

### step#3 回归与纪律（test）

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-3-1** | 回归不劣化：`cargo check` + daemon 相关测试套件无新红；生产 serve 路径除 hook 安装与断点埋点外无行为变化 | [UNIT] 指定测试集合；[READ] diff 范围核对（仅白名单文件） | 必过 |
| **AC-3-2** | 全程不碰共享 daemon（pid 3120 / 12690）：无重启、无杀进程、无 task.apply/close/supersede；E2 三重隔离；实验前后 `cw daemon health` 留痕 | [READ] 实验脚本审查（脚本内不得出现共享实例写操作）；health 前后留痕 | 必过 |
| **AC-3-3** | 工件与提交纪律：工件入 `.design/daemon-lastgasp/`，`git add -f` 精确路径，提交信息带 `(planner)` 标记；不碰工作树并行线未提交文件 | [READ] `git status --short` 暂存区核对 + commit 记录 | 必过 |

---

## 2. AC ↔ 原 AC-01-2 ↔ 假设覆盖矩阵

| 本卡 AC | 承接的原 AC-01-2 语义 | 验证的假设 |
|---|---|---|
| AC-1-1 / AC-2-1 / AC-2-2(b) | 「退出前写 last-gasp 记录（退出原因/pid/时间）」的 panic 分支 | H3（daemon 自身 panic）从此可排除/坐实——daemon-liveness 卡 H3 反证点「需 instrument 后的 last-gasp 日志才能定论」在本卡闭合 |
| AC-1-2 / AC-2-2(a) | 同上的优雅退出/信号分支 | 优雅退出有据可查；与 registry `died_detected_at` 互证 |
| AC-2-2(c) | 能力边界声明 | 强杀无记录是设计边界，由 registry 死亡口径兜底（两层互补） |
| （不在本卡） | AC-01-2 的 stderr 重定向半边 | 已由 daemon-liveness C1 落地并生产实证，引用不重复建设 |
