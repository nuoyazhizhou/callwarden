# H1 确认门复评（reviewer-daemonlive-r1）

- **task**: `T-1795912295988-d2241a30` step#0 → step#1 门禁（H1 机制层证实确认）
- **reviewer**: `reviewer-daemonlive-r1`（独立复核，与 executor-daemonlive 严格隔离）
- **复评时间**: 2026-11-29 09:20–09:40 +0800
- **复核对象**: commit `39b34f3`（`.design/daemon-liveness/experiment-results.md`，HEAD）+ 磁盘未提交实验脚本与结果 JSON + 生产源码 `server/daemon_autostart.py` + 生产前置条件证据 JSON
- **依据 HEAD**: `39b34f3`（= executor 报告 commit；其实验依据 `d5eef90` 为其祖先，已验证存在）

---

## 1. 复核方法

不信任 executor 自报，逐项独立核验：

1. **通读报告** `experiment-results.md`（39b34f3，134 行）与全部四个实验脚本（e1 / e1b / e1c / e3）磁盘版；
2. **脚本 vs 入库版比对**: `git diff 53fd4cd -- payloads/e1_job_mechanism.py payloads/e3_passive_watch.py` 为空 → planner 原版脚本未被改动（与报告声明一致）；e1b/e1c 为 executor 新建（53fd4cd 未含，磁盘 untracked），逐行审读其 API 签名与逻辑；
3. **数据逐环回溯**: 将报告 §5 六环表逐环对照 `e1b-results.json` / `e1c-results.json` / `e1-results.json` / `e1-results-sandbox-run1.json` / `e3-watch.jsonl` 原始字段；
4. **时间戳独立验算**: 用 epoch 手工换算 e3-watch.jsonl 首末采样（1795913235→08:47:15、1795913805→08:56:45 +0800）与 manifest `process_start_time=1795908438`→07:27:18 +0800，与报告一致；生产证据 JSON `started_at=2026-11-28T23:08:37Z`→07:08:37 +0800、`finished_at=23:22:29Z`→07:22:29 +0800，与报告「07:08–07:22」一致；
5. **生产代码逐行核对**: 亲自读 `server/daemon_autostart.py`，核对报告引用的 `:84 / :93 / :94-97 / :98-100 / :101` 及 `_WIN32_BREAKAWAY_FALLBACK_ERRORS={5,801}`（`:73`）；
6. **复跑验证**: 以 `C:/Python314/python.exe` 重跑 `e1b_job_diagnose.py --rounds 2`（先备份 executor 原始 JSON 为 `e1b-results-executor-original.json`，复跑结果存 `e1b-results-reviewer-repro.json`，原文件已还原），复跑前后各执行一次 `cw daemon health` 确认共享 daemon 未受扰，并只读核对 registry daemon 条目数。

---

## 2. 逐环评估表

| # | 环节 | 报告声称的证据 | 独立核验结果 | 判定 |
|---|---|---|---|---|
| 1 | 调用方进程树被包在 job 中 | `self_in_some_job=1`（8/8 host + coordinator） | e1b JSON：8/8 host 字段 `self_in_some_job: 1`，`coordinator_in_some_job: 1` ✓ | 成立 |
| 2 | 该 job 无 BREAKAWAY_OK | E1c P1 winerror=5（2/2）；生产 JSON Win32Error=5 | e1c JSON：P1 两轮 `winerror: 5`；生产证据 JSON `error: "CreateProcess 失败 Win32Error=5"` 且 `processes_after` 为空 ✓ | 成立 |
| 3 | 带 flag CreateProcess → winerror=5 | E1b trigger 2/2 | e1b JSON：trigger 两轮 `first_winerror: 5` ✓（本次复跑同样 2/2） | 成立 |
| 4 | winerror=5 静默降级 → 子进程留在调用方 job | E1b trigger `child_in_new_job=1`（2/2）+ 源码 | e1b JSON：trigger 两轮 `downgraded: true` + `child_in_new_job: 1` ✓；源码 `daemon_autostart.py:92-101` 降级逻辑逐行属实 ✓ | 成立 |
| 5 | 调用方退出 → job 关闭 → KILL_ON_JOB_CLOSE 连坐 | E1b no-breakaway + trigger 孙进程死亡 4/4 | e1b JSON：no-breakaway 2/2 + trigger 2/2 `grandchild_alive_after_host_exit: false` ✓ | 成立 |
| 6 | 对照：BREAKAWAY_OK 时子进程脱离且存活 | E1b breakaway-ok 存活 2/2 | e1b JSON：breakaway-ok 2/2 `queried_limit_flags: "0x2800"`、`child_in_new_job: 0`、`grandchild_alive_after_host_exit: true` ✓ | 成立 |

**六环全部被原始 JSON 数据逐字段支撑，无一环存在数据缺口。**

---

## 3. 方法论核验

### 3.1 ctypes 签名（E1 失真根因）

- **e1b**（coordinator `:50-69` + host 源码 `:124-139`）与 **e1c**（coordinator `:39-56` + host `:100-113`）均完整设置 `CreateJobObjectW.restype = c_void_p`、`GetCurrentProcess.restype = c_void_p` 及全部相关函数的 `argtypes`/`restype`，句柄不再被 c_int 截断 ✓。这正是 E1 原版缺失的。
- **E1 原版缺陷属实**：`e1_job_mechanism.py` host 源码 `:93-97` 确实未设任何 `argtypes`/`restype`（`CreateJobObjectW` 返回值按默认 c_int 回传、`GetCurrentProcess()` 伪句柄 0xFFFFFFFF… 按 c_int 截为 -1、`SetInformationJobObject`/`AssignProcessToJobObject` 返回值不检查）。**关键失败点是 AssignProcessToJobObject 失败**：host 自挂失败 → 仅在外层 job 中 → no-breakaway 组孙进程继承外层 job（内层 job 即使 KILL_ON 生效也不含孙进程，宿主退出不连坐）、breakaway-ok 组带 flag spawn 被外层 job 拒绝（winerror=5）。该解释同时解释两组异常，且被 E1b（同组成功）与 E1c P1（仅外层 job 时 5）双向定位，逻辑闭环 ✓。

### 3.2 对照组设计

- `no-job` 基线：外层 job 存在（`self_in_some_job=1`）但无内层 job → 无连坐（存活 2/2）✓ 排除「外层 job 本身杀进程」的混淆；
- `breakaway-ok` 阳性对照：仅差 BREAKAWAY_OK 一位（`0x2000` vs `0x2800`，JSON 回读证实）→ 结果反转（存活 2/2）✓ 单变量对照有效；
- `trigger` 组与生产 `_popen_detached_win32` 同款：带 flag → 5 → 降级 → 连坐，完整复现生产路径 ✓。

### 3.3 数据完整性

- e1b/e1c JSON schema 一致、字段齐全、每轮均含 host 全量环记录；`grandchild_killed_by_cleanup=true` 全覆盖说明生死判定后清理到位，无实验进程残留；
- E1 沙箱首跑副本与末次 JSON 结构完全一致（仅 pid 不同）→ 报告「两轮完全一致」属实；
- E3：20 行 JSONL 全部 `alive: true`、30s 间隔无缺口、pid+start_time 双键口径；结论与独立的 `cw daemon health`（不同实现路径）交叉印证。

### 3.4 生产代码对应（逐行核对）

报告声称 trigger 组降级重试与 `daemon_autostart.py:92-101` 逐行同款。核对结果：

- `:84` `with_breakaway = _WIN32_DETACHED_BASE_FLAGS | CREATE_BREAKAWAY_FROM_JOB` ✓
- `:93` `subprocess.Popen(cmd, creationflags=with_breakaway, ...)` ✓
- `:94-97` `except OSError` → `winerror not in {5, 801}` 则 `raise` ✓
- `:98-100` `logger.warning("CREATE_BREAKAWAY_FROM_JOB 不被允许(winerror=%s)，降级原 flags 重试", ...)` ✓（且该日志随父进程退出丢失、子进程 stderr=DEVNULL——报告 §6「降级无痕」判断属实）
- `:101` 无 breakaway 重试 ✓

**轻微差异（不构成缺陷）**：E1b trigger 的降级 flags 为 `DETACHED|NEW_PROCESS_GROUP`，生产 base 另含 `CREATE_NO_WINDOW`；该位只影响窗口显示，与 job 语义无关，不影响结论。「逐行同款」的说法在该 flag 细节上略宽泛，机制层面准确。

### 3.5 诚实性核验

- 报告标题与结论均限定「**机制层**」，未声称端到端定论；
- §5 明确列出端到端缺失三项：真实 daemon job 归属直接观测（E2/step#3）、死亡时点与 spawner 会话退出一致性、退出码/killer 证据（排除 H2/H3），并声明「H1 成立不自动证伪 H2/H3，三者可叠加」——**未过度声称覆盖全部 93 例死亡** ✓；
- §1 如实判定 E1 失真并降级为「不作机制证据」，未掩盖脚本缺陷 ✓；
- E3 如实报告「观察窗内未重启」而非暗示已观测到连坐，把端到端关键观测点留给后续 step ✓。

---

## 4. 复跑验证（reviewer 独立执行）

- **命令**: `C:/Python314/python.exe e1b_job_diagnose.py --rounds 2`（payloads 目录）
- **结果**: 8/8 用例与 executor 原始结果完全一致——no-job 存活 2/2；no-breakaway `0x2000` + `child_in_new_job=1` + 死亡 2/2；trigger `first_winerror=5` + `downgraded=true` + `child_in_new_job=1` + 死亡 2/2；breakaway-ok `0x2800` + `child_in_new_job=0` + 存活 2/2。**可复现性确认**。
- **产物**: executor 原始 JSON 已备份为 `payloads/e1b-results-executor-original.json` 并还原主文件；复跑结果保留为 `payloads/e1b-results-reviewer-repro.json`（未提交，供审计）。
- **共享 daemon 全程未受扰**: 复跑前 `cw daemon health` → pid 33172；复跑后 → pid 33172（同一进程，未重启）。registry 只读核对：daemon 角色条目 **93 条**（与报告一致）、active 1 条。实验未触碰 6374 / manifest / registry / DB。

---

## 5. 最终结论

## **CONFIRM**

**理由**：

1. **六环机制链每一环都有原始 JSON 字段级证据支撑**，且本次 reviewer 独立复跑 8/8 完全复现，机制层结论稳固；
2. **方法论无实质缺陷**：完整 ctypes 签名、no-job 基线 + breakaway-ok 阳性单变量对照、E1 失真根因（签名缺失 → 自挂静默失败）被 E1b/E1c 双向定位闭环，E1 被正确降级排除；
3. **生产对应与诚实性达标**：降级路径与 `daemon_autostart.py:92-101` 逐行对应；报告如实限定「机制层」并声明端到端三项缺口，未过度声称。

H1 机制层证实成立，**放行后续 step（step#1 instrument / step#2 fix / step#3 E2）**。终审（含 H2/H3 排除与 93 例死亡归因）仍按卡描述留待 step#3 后统一裁决，本门禁不预支终审结论。

---

## 6. Observations（供后续 step 参考，不阻断本门禁）

1. **样本量**：e1b/e1c 每组 2 轮，样本小但全部一致且机制指向单一，作为机制层证据充分；E2（step#3）应提高轮次以支撑终审归因。
2. **E3 脚本的潜在弱点**：`e3_passive_watch.py`（planner 原版）的 `alive()` 未设 `OpenProcess.restype`（依赖句柄值小、截断无害的巧合），其结论已被 `cw daemon health` 独立印证，不影响本次结论；step#1 长窗观察建议改用与 `host_process_registry.is_process_alive` 同源的签名写法。
3. **E1c P2 的战略含义**：子进程脱离内层 job 后仍留在外层 job（`child_in_any_job=1`）——即便 BREAKAWAY_OK 存在也逃不出外层 job 体系，F6 单点修复不彻底，中介启动（WMI/schtasks）作为唯一彻底解的判断得到加强，与报告 §6 一致。
4. **降级无痕**：生产降级仅 `logger.warning` 走父进程（随父退出丢失），子进程 stderr=DEVNULL——step#1 必须持久化降级事件，报告已正确提出。
5. **实验纪律**：executor 与 reviewer 两轮实验均未触碰共享 daemon（pid 33172 前后一致）、未改生产代码、未留孤儿进程（cleanup 全覆盖），纪律执行合格。
