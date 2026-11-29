# daemon 反复被回收 — AC 映射（R0）

- **feature**: daemon-liveness
- **阶段**: R0（初版）
- **生成时间**: 2026-11-29 08:20 +0800
- **依据 HEAD**: `d5eef90`
- **REQ**: REQ-GAP（详见 `requirements-brief.md` §0）
- **追溯单源**: 任务映射只在 `task-map.md`；本文件只定义 AC 与证据采集方式。

---

## 0. 验收原则

一条 AC 只有在**能给出机器可复现的证据**时才算可验收。证据三类：

- **[EXP]** 实验脚本（payloads/ 内）在受控环境跑出 JSON 结果（E1 哑进程 / E2 隔离 daemon）。
- **[UNIT]** 单测（pytest / cargo test），断言 spawn 分支行为与事件落盘。
- **[READ]** 源码/配置静态断言（防回归，不作唯一证据）。

禁止把「读代码觉得对」当 PASS；未落地的 AC 记 FAIL 或 N/A 并说明理由。共享 daemon（6374）只读探活（`cw daemon health`），任何 AC 不得要求重启/杀共享实例。

---

## 1. AC 列表

### step#1 instrument 承载（可观测性）

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-01-1** | `_popen_detached_win32` 降级分支（winerror∈{5,801}）发生时，除 logger.warning 外**追加持久化降级事件**（JSONL：时间、winerror、cmd 摘要、是否降级成功），文件位于 runtime 目录且父进程退出后仍可读 | [UNIT] monkeypatch Popen 抛 winerror=5，断言 JSONL 追加一行且字段齐备；[READ] diff 中降级路径无「仅 logger」残留 | 必过 |
| **AC-01-2** | daemon 进程退出前写 last-gasp 记录（退出原因/信号/pid/时间）到持久文件；stderr 不再裸 DEVNULL（重定向到 runtime 下日志文件） | [UNIT] 触发受控退出路径断言 last-gasp 文件生成；[EXP] E2 中杀实验 daemon 后检查 last-gasp | 必过 |
| **AC-01-3** | registry 死亡记录口径增强：`reconcile_stale` 回填 stale 时记录「发现时间」与「存活时长」（start_time → 发现时间），不再只有 status 翻转 | [UNIT] 断言 stale 条目含 died_detected_at / lifetime_seconds 字段 | 必过 |
| **AC-01-4** | E3 被动观察产出：pid 33172 死亡时点记录（或观察窗口内存活的声明），与 registry diff 互相印证 | [EXP] 轮询脚本 JSON 结果 + registry 前后快照 | 必过（观察窗口内死亡与否均可，记录为准） |

### step#2 fix 承载（根治）

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-02-1** | winerror=5 时**不再存在无记录降级路径**：代码路径改为「中介启动（WMI Win32_Process.Create，备选 schtasks）」；中介失败时报结构化错误（fail-closed），不回落到无 breakaway 的 Popen | [READ] 源码 grep：`_popen_detached_win32` 降级分支不存在或仅保留 801 等价场景；[UNIT] winerror=5 用例断言走中介分支 / 抛结构化错误 | 必过 |
| **AC-02-2** | 中介启动的 daemon 不在调用方 job 中：E2(b) 实验宿主进程退出后 daemon 存活 ≥300s 且 health 可用 | [EXP] E2 实验脚本 JSON：宿主退出后 daemon health ok | 必过 |
| **AC-02-3** | refresh 脚本 `Start-DaemonDetached` 同步修复：winerror=5 走同一中介（或显式失败），`$LogPath` 真正用于重定向 daemon 输出 | [READ] 脚本 diff；[EXP] 可选：临时 endpoint 干跑（不碰 6374） | 必过 |
| **AC-02-4** | 兼容回归：winerror=801 降级、正常 breakaway 成功、非 job 场景行为与 F6 版本一致（既有测试全绿） | [UNIT] `tests/test_host_process_registry.py`、`tests/test_daemon_autostart_windows.py` 既有用例不红 | 必过 |

### step#3 test 承载（复现 + 跨会话存活）

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-03-1** | E1 哑进程实验稳定复现机制：无 BREAKAWAY_OK job 内降级启动的子进程随 job 关闭死亡（≥3 次重复一致）；BREAKAWAY_OK job 内子进程存活 | [EXP] E1 脚本 3 轮 JSON 结果 | 必过 |
| **AC-03-2** | 修复后 E2(a) 场景（降级启动路径已不存在）→ 中介启动的实验 daemon 在宿主退出后存活；E2(b) 对照组一致 | [EXP] E2 脚本 JSON | 必过 |
| **AC-03-3** | 共享 daemon 跨会话存活：修复上线后观察 ≥24h，跨 ≥3 个 worker 会话更替，registry 无新增 daemon 条目（pid 33172 或其后继持续存活）；中位寿命 > 单 worker 会话时长 | [EXP] registry 前后快照 + 被动观察记录（experiment-results.md） | 必过（观察期不足时记 PARTIAL 并留续观察约定） |
| **AC-03-4** | 全量回归不劣化：daemon 相关测试套件（registry/mutex/autostart/gateway）全绿 | [UNIT] pytest 指定文件集合 | 必过 |

### 全局约束（贯穿）

| AC | 断言 | 证据采集方式 | 判定 |
|---|---|---|---|
| **AC-04-1** | 全程不触碰共享 daemon（6374）：无重启、无杀进程、无 task.apply/close/supersede；实验全部走隔离 endpoint/USERPROFILE/DB | [READ] 实验脚本审查（脚本内不得出现 6374 写操作）；`cw daemon health` 前后留痕 | 必过 |
| **AC-04-2** | 工件与提交纪律：工件入 `.design/daemon-liveness/`，`git add -f` 精确路径，提交信息带 `(planner)` 标记 | [READ] `git status --short` 暂存区核对 + commit 记录 | 必过 |

---

## 2. AC ↔ 假设 ↔ 实验覆盖矩阵

| AC | 验证的假设 | 实验 |
|---|---|---|
| AC-01-* | H3 排除 + H1/H2 证据采集 | E2/E3 |
| AC-02-* | H1 修复 | E1/E2 |
| AC-03-1 | H1 机制层证实/证伪（证伪则 H2 升级主假设） | E1 |
| AC-03-2/3 | H1 端到端修复效果 | E2 + 24h 观察 |
