# daemon 进程反复被回收 — 需求简报（R0）

- **feature**: daemon-liveness
- **阶段**: R0（独立复核 + 假设排序 + 方案对比）
- **生成时间**: 2026-11-29 08:20 +0800
- **依据 HEAD**: `d5eef90`（注意：主理人给的证据基于 `ff7314a`，当前 master 已前进；本卡 spawn 链代码在两版本间未变）
- **来源**: 线上事故——共享 daemon（127.0.0.1:6374）在多 worker 活动时段反复死亡，11-29 单日 45 个实例，相邻启动间隔中位 44s；上一张根修卡 T-1795507699058-41d9fcbc（closed）的 F6 子卡加过 breakaway 脱离，但死亡照旧。
- **需求编号**: **REQ-GAP**（现有需求只定义「daemon 必须分离启动」（Req 14.24）与 F6 的 breakaway 修复，未覆盖「分离启动在 job 拒绝 breakaway 时静默降级 → 仍被连坐」的失效模式，也无 daemon 死亡的可观测要求）
- **与上一张卡的关系**: **续卡/补强，非 supersede**。T-1795507699058-41d9fcbc 已 closed（22/22，7 子任务全闭环），不重开；本卡承接其 F6 子卡（T-1795829524399-0ef7f8ac）明示接受的残留风险 O-R6「死因是否 job object 连坐未实证」，用实证 + 修复关闭该残留。

---

## 1. 现象（主理人原话复述 + 独立复核数字）

「daemon 进程反复被回收」：registry 记录 daemon 启动史 98 实例，仅 11-29 一天 45 个；相邻启动间隔中位 44s；死亡簇与多 worker 活动时段强相关；安静期单实例可活 4000s+。全链路 spawn 都走了带 breakaway 的脱离 helper，但照样死。

## 2. 独立复核结论（逐条，未采信二手数字）

复核方式：自己跑 registry 统计脚本 + 逐文件读 spawn 链源码 + 核对上一张卡 evidence 与部署失败 JSON。

| # | 环节 | 复核结论 | 证据 |
|---|---|---|---|
| 1 | 死亡规模 | **确认，口径微调**：registry 98 条 = **93 daemon + 5 webui**；daemon 93 个（11-27 21:48 起）。11-29 单日 45 实例、44 间隔、中位 44.0s、31 个 <120s——与主理人数字完全吻合。全史 92 间隔：中位 67.7s、55 个 <120s、45 个 <60s、9 个 >3600s | `C:\Users\wanpi\.callwarden\runtime\host-process-registry.json`（本机独立扫描） |
| 2 | 时间分布 | **确认**：11-28 00 时 23 个、11-29 01 时 18 个、03 时 14 个、07 时 10 个——00-03 时两日合计 57 个。安静期（间隔 >1800s）共 10 段，最长 37772s（11-28 00:45→11:15），其次 21623s、12425s（11-29 03:31→06:58）。**死亡只在 worker 活动时段发生** | 同上 |
| 3 | 二进制分代 | **确认**：`7fa209fab78e` ×90（11-27 21:48 → 11-29 07:16）、`98c2c663dc78` ×3（11-29 07:26-07:27）。当前 active pid 33172 跑 `98c2c663`，与 `runtime/current/cw-daemon.exe` 实测 sha256 一致（mtime 07:22，构建自 worker 仓 dbc9994，落后 master） | registry + 实测二进制哈希 |
| 4 | spawn 链 | **确认**：`cw daemon start`（`cli/daemon_commands.py` run_daemon_command start 分支）→ `spawn_http_daemon`（`server/daemon_autostart.py:545`）→ host 级互斥 + manifest 判活 + 显式 bind → `_popen_detached_win32`（`server/daemon_autostart.py:76-101`）→ 注册表 upsert → health 等待 | 源码逐行核对 |
| 5 | 静默降级 | **确认**：`_popen_detached_win32` 先带 `CREATE_BREAKAWAY_FROM_JOB` 启动；`winerror ∈ {5, 801}` 时仅 `logger.warning` 后**降级为无 breakaway 重试**。降级告警走父进程 logger——父进程是短命 CLI/worker，其日志随进程退出丢失；子进程 stdout/stderr = DEVNULL。**降级是否发生过，系统里没有任何持久记录** | `server/daemon_autostart.py:92-101` |
| 6 | refresh 脚本同型 | **确认且更脆**：`scripts/refresh_shared_runtime.ps1` `Start-DaemonDetached` 同款 CreateProcess 带 breakaway，但**只兜底 801，winerror=5 直接 throw**；`$LogPath` 参数声明了但从未用于重定向，daemon stderr 同样丢失 | `scripts/refresh_shared_runtime.ps1:458-506` |
| 7 | **winerror=5 在本环境真实出现** | **新证据（主理人未列为 H1 证据）**：今早部署刷新失败 JSON（本地 07:08-07:22）`error: "CreateProcess 失败 Win32Error=5"`、`processes_after` 为空。这正是「调用方所在 job 无 BREAKAWAY_OK 权限时 CreateProcess 带 breakaway 返回 ERROR_ACCESS_DENIED(5)」的实锤——**H1 的前置条件在本机成立，不是推测** | `C:\Users\wanpi\.callwarden\runtime\evidence\20261129-070837-dbc9994c8458-10f0c143.json` |
| 8 | 上一张卡定性 | **确认**：F6 reviewer 裁决原文「死因是否 job object 连坐未实证」，属防御性修复 + 残留风险 O-R6 接受。reviewer 当时无 registry 死亡数据可用 | `evidence/T-1795829524399-0ef7f8ac/reviewer-verdict-f6.json` |
| 9 | 死亡记录口径 | **缺陷确认**：registry 只记「启动」，死亡靠**下一次启动推断**（status=stale 由下一次 spawn 的 `reconcile_stale` 回填）。无退出码、无 killer、无 daemon stderr。死亡时间精度 = 相邻启动间隔，误差可达分钟级 | `server/host_process_registry.py:323 reconcile_stale` |

### 2.1 与主理人结论的差异（必须点明）

| 主理人表述 | 复核结论 | 影响 |
|---|---|---|
| 「总共 98 实例」 | 98 条记录中 93 daemon + 5 webui；daemon 口径 93 | 验收基数用 93，不用 98 |
| 「相邻启动间隔中位 44s，44 个间隔里 31 个 <120s」 | 44s 是 **11-29 单日**口径（45 实例 44 间隔）；全史中位 67.7s、55/92 <120s | 两种口径都成立；卡里写明口径 |
| 「降级告警只写进程 stderr，worker 退出即丢」 | 方向正确，更准确说是走父进程 `logger.warning`（logging 体系），且子进程 stderr=DEVNULL；两条路都无持久落盘 | 修复面：降级事件必须持久化到文件，不只改 stderr |
| 「部署失败是否入卡由你判断」 | **判定：作为 H1 的关键前置证据登记（§2#7），但部署线修复不并入本卡 fix 范围**——refresh 脚本的 spawn 修复随本卡 step#2 顺带覆盖（同款中介），构建/发布线的其他问题不在本卡 | 相邻发现登记，不扩卡 |

---

## 3. 根因假设排序（可证伪）

### H1（主假设）：job object 拒绝 breakaway → 静默降级 → daemon 留在调用方 job 里被 kill-on-close 连坐

- **机制链**：worker/CLI 进程被宿主包在 job object 中（job 无 `JOB_OBJECT_LIMIT_BREAKAWAY_OK`）→ `CreateProcess` 带 breakaway 失败 winerror=5 → `_popen_detached_win32` 静默降级 → daemon 成为调用方 job 成员 → 调用方会话/进程退出，job 关闭（kill-on-close）→ daemon 被连坐。
- **支持证据**：(a) 部署失败实锤 winerror=5（§2#7），前置条件成立；(b) 死亡簇与 worker 活动强相关、安静期活 4000s+——daemon 寿命 ≈ 收养它的那个会话的寿命；(c) 11-29 07:26-07:27 两次快速死亡后 07:27 起的实例存活 40min+——与「某个长命会话收养」吻合；(d) F6 修复（加 breakaway）后死亡照旧——若 job 拒绝 breakaway，加位只会触发降级，行为不变。
- **可证伪预测**：E1/E2 实验（§4）中，若「无 BREAKAWAY_OK 的 job 内降级启动的子进程」在 job 关闭后**仍存活**，H1 被证伪，H2 升级为主。

### H2（备选）：宿主/沙箱按进程树枚举显式杀（非 job 机制）

- 机制：沙箱周期性枚举进程树，杀掉「会话结束后仍存活的孤儿」。
- 支持证据：无直接证据；能解释「worker 退出即死」的时序相关性。
- 反证点：安静期单实例可活 37772s——若有周期性枚举扫描，长命实例应同样被杀。E2 实验（daemon 在宿主退出后存活观察）可区分。

### H3（备选）：daemon 自身 panic/退出

- 机制：并发负载下 daemon 自身崩溃（如资源治理新路径、OOM）。
- 支持证据：无；且**解释不了「安静期反而活得久」**——若为随机崩溃，寿命分布应与活动无关。
- 反证点：需 instrument 后的退出码/last-gasp 日志才能定论；当前 DEVNULL 使该假设无法排除。instrument 步骤（step#1）直接服务于此。

**排序理由**：H1 有实锤前置条件（winerror=5）+ 时序相关 + 修复后行为不变的旁证；H2/H3 缺直接证据且与安静期存活矛盾（H3 尤其）。若实验推翻 H1，按上述判据重排。

---

## 4. 最小充分实验设计（不碰共享 daemon 6374）

隔离条件（源码核实）：Rust daemon 的单实例锁与 manifest 都在 `$USERPROFILE/.callwarden`（`rust_ext/src/daemon/http_server.rs:2288 http_manifest_dir` 读 `USERPROFILE`/`HOME` 环境变量）；Python host 互斥锁派生自 authority(SID)+DB_PATH，且只在 spawn 临界区持有、不伴随 daemon 生命周期。因此：

- **E1 哑进程机制复现**（纯用户态，不涉及 daemon）：Python + ctypes 创建 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`（无 BREAKAWAY_OK）的 job 并把自己挂进去 → 带 breakaway spawn 哑子进程（预期 winerror=5）→ 降级 spawn → 关 job 句柄 → 观察子进程死。对照组：job 带 BREAKAWAY_OK → 子进程存活。**判定 H1 机制层真伪**。
- **E2 真实 daemon 生命周期**：临时目录 `USERPROFILE=<tmp>` + `CW_DAEMON_TASK_DB=<tmp>\task.db` + `--http-bind 127.0.0.1:6399` 直启 `cw-daemon.exe`（不经 `spawn_http_daemon`，不读生产 manifest）：
  - (a) 从「无 BREAKAWAY_OK job」内降级启动 → 结束宿主 → 预期 daemon 死（H1 预测）；
  - (b) 从无 job / 有 BREAKAWAY_OK job 内启动 → 结束宿主 → 预期 daemon 存活。
  - 清理：记录实验 pid，仅杀该 pid；删 `<tmp>`。全程不触 6374、不写生产 manifest/registry。
- **E3 被动观察**（audit 步骤内）：轮询 active pid 33172 的存活（`is_process_alive` 双键口径），记录死亡时点与其 spawner 会话生命周期的相关；registry 无新增条目即证「未重启」。只读，零干扰。
- **实验纪律**：实验脚本入 `payloads/`；实验产物（JSON 结果）入 `.design/daemon-liveness/experiment-results.md`；实验前 `cw daemon health` 留痕共享实例未受扰。
- **脚本现状（planner 侧）**：三脚本已通过 `py_compile`；E1 首跑发现 `ctypes.wintypes.ULONG_PTR` 在 Python 3.14 已移除（已修为 `c_size_t`），**实测执行被本机沙箱策略拦截**（嵌套进程创建触发），planner 不重试——E1/E2 的实测执行属 step#0/#3 executor 职责，须在受控（非沙箱）环境跑并留 JSON 证据。

---

## 5. 方案对比（G6 门禁：≥2 方案 + 被否决理由）

### 方案 A（推荐）：启动中介去 job 化 + 显式失败

breakaway 失败（winerror=5）时**不再静默降级**：改由 job 无关的中介代启 daemon——首选 WMI `Win32_Process.Create`（进程由 `WmiPrvSE.exe` 服务宿主创建，天然不在调用方 job 中），备选 Windows 计划任务（schtasks /run，由 Task Scheduler 服务启动）。中介也不可用时报结构化错误（fail-closed），**禁止任何无记录的降级**。

- 失效模式：(a) WMI 被组策略/安全软件禁用 → 显式失败 + 错误码，可观测、可诊断，绝不静默连坐；(b) WmiPrvSE 权限/会话差异（station/desktop、环境变量）→ 显式传 env + E2 实验覆盖；(c) WMI 启动延迟 → 复用既有 health 等待窗口；(d) schtasks 需一次性注册 → 安装期完成，运行期零注册。
- 为何推荐：根治（daemon 与调用方 job 彻底解耦，无论 job 是否允许 breakaway）；同时消灭「静默降级」这类不可观测失效。

### 方案 B（否决）：持久 broker 常驻进程转发 spawn

登录自启的常驻 broker（不在任何 worker job 中），所有 spawn 请求经它转发。
- 否决理由：(1) broker 自身也需要「脱离 job 的启动方式」——鸡生蛋，问题上移未消；(2) broker 成为新的单点（崩溃/升级/资源占用），治理面扩大；(3) 与 daemon 单实例守卫叠加后生命周期状态机复杂化，违反「最小复杂度」。

### 方案 C（否决为独立方案，收编为 step#1 instrument）：仅可观测——降级留痕 + daemon last-gasp 日志

降级事件持久化到 JSONL、daemon 退出前写 last-gasp（退出原因/pid/job 归属检测 `IsProcessInJob`）、registry 增加死亡记录口径。
- 否决理由：只解决「知道怎么死」，不解决「不再这样死」；但不丢弃——全部收编为本卡 step#1（instrument），且是区分 H1/H2/H3 的前提。

### 与 F6 的关系

F6 的 breakaway 位**保留**（job 允许 breakaway 时它仍是最优路径）；本卡改的是它的**失败分支**：从「静默降级」改为「中介 / 显式失败」。

---

## 6. 异常场景矩阵（≥8）

| # | 场景 | 现行为 | 期望行为（修复后） | 覆盖 |
|---|---|---|---|---|
| 1 | 调用方不在任何 job 中 | breakaway 直接成功（无 job 可脱） | 不变（breakaway 成功） | E1 对照组 |
| 2 | job 有 BREAKAWAY_OK | breakaway 成功，daemon 脱离 | 不变 | E1 对照组 |
| 3 | job 无 BREAKAWAY_OK（winerror=5） | **静默降级 → 连坐（本卡主修）** | 走 WMI/schtasks 中介；中介失败则显式报错 | E1/E2 + step#2 单测 |
| 4 | winerror=801（不在 job 中却报错） | 降级重试 | 保留降级（语义等价「无 job」），但**记录降级事件** | step#1 单测 |
| 5 | 中介不可用（WMI 被禁/schtasks 失败） | 无此路径 | 结构化错误码 + 持久事件，fail-closed | step#2 单测 |
| 6 | 多 worker 并发发现 daemon 死、同时 spawn | host 互斥 + manifest 判活 + 冷却（D3 守卫） | 回归确认不退化 | step#3 回归 |
| 7 | daemon 被外部显式杀（H2） | 无任何记录 | 外部 watchdog + registry 死亡记录（时间/pid/killer 推断） | step#1 + E3 |
| 8 | daemon 自身 panic（H3） | stderr=DEVNULL，无记录 | stderr 重定向持久文件 + panic hook last-gasp | step#1 |
| 9 | 降级告警随父进程退出丢失 | logger.warning 一次性 | 降级事件写持久 JSONL（runtime 下） | step#1 |
| 10 | 实验实例与共享 daemon 并存 | —（无实验机制） | USERPROFILE/DB/endpoint 三重隔离，单实例锁随 manifest 目录隔离 | E2 + 实验纪律 |

## 7. 未决项（三态）

| 项 | 状态 | 说明 |
|---|---|---|
| registry 死亡规模与活动相关性 | **confirmed** | 本机独立扫描复核（§2#1-2）；口径缺陷见 §8 |
| winerror=5 在本环境真实出现 | **confirmed** | 部署失败 JSON 实锤（§2#7） |
| spawn 链存在静默降级、无持久记录 | **confirmed** | 源码核对（§2#5-6） |
| H1 主假设（job 连坐） | **assumption** | 前置条件已实锤，因果链待 E1/E2 实证；E1/E2 可证伪 |
| worker 会话 job 为 kill-on-close 且无 BREAKAWAY_OK | **assumption** | 由 winerror=5 反推，未直接读 job limit bit（E1 顺带验证机制，E2 验证本机） |
| pid 33172 死亡时点与 spawner 会话关系 | **open** | E3 被动观察，数据未足 |
| WMI 中介在本机策略下可用性 | **open** | E2(b) 中验证；不可用则切 schtasks 备选 |
| H2/H3 排除 | **open** | 依赖 step#1 instrument 后的退出码/last-gasp 数据 |
| 07:22 部署线刷新失败是否单独立卡 | **open（建议）** | 相邻发现已登记（§2#7）；其 spawn 段随本卡 step#2 覆盖，构建/发布线其余问题建议另立 adjacent 单，本卡不扩 |

## 8. 本扫描口径自身的缺陷（如实声明）

1. **死亡是推断不是记录**：registry 只记启动；「死亡时间」= 下一次启动时间，误差 = 间隔长度（中位 44s-68s，最大可达小时级）。死亡数 93 是「启动次数」上界，不含「从未被复启的死亡」（如安静期最后一次启动后死亡但无人再拉起——当前 active 条目唯一，故此类情况少，但口径上存在）。
2. **无退出码/killer/日志**：DEVNULL + 短命父进程，死因层面零直接证据；本简报的死因结论全部是时序相关 + 机制实锤的推断，最终定论依赖 step#1 instrument。
3. **registry 含他因条目**：5 条 webui 条目混在同一 registry（已按 role 过滤）；webui 的死亡模式未分析，不纳入本卡结论。
4. **时间窗偏差**：本扫描 08:09 完成；active pid 33172 的「存活 42min+」是扫描时点快照，不是最终寿命。11-29 的「45 实例」不含 08:09 后新增。
5. **winerror=5 的归属未直接验证**：部署失败 JSON 证明「refresh 脚本路径上 CreateProcess(breakaway) 返回 5」，但未逐场景区分「job 无 BREAKAWAY_OK」与「权限/策略拒绝」两种可能——E1 的机制实验 + E2 的本机复现负责闭合这一点。

## 9. 验收口径摘要（详见 ac-map.md）

- **可观测**：每次 daemon 死亡有结构化记录（时间、pid、退出码或 killer 推断）；降级事件持久化。
- **可复现**：E1 稳定复现「无 BREAKAWAY_OK → 降级 → 连坐」；修复后同实验不连坐。
- **共享 daemon 跨 worker 会话存活**：修复上线后跨 ≥3 个 worker 会话更替不重启；中位寿命显著大于单 worker 会话时长（观察 ≥24h）。
- **零静默降级**：winerror=5 无记录降级路径在代码中消失（grep + 单测双验）。
- **共享实例不受扰**：全部实验/验证不触碰 6374。
