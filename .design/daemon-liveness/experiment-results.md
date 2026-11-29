# daemon-liveness step#0 实验结果（E1 / E3）

- **task**: `T-1795912295988-d2241a30` step#0（audit）
- **executor**: executor-daemonlive（agent-id=session-id=agent-instance-id=`executor-daemonlive`，model-id=`Sage-S2.1-Flash`）
- **执行时间**: 2026-11-29 08:40–08:57 +0800
- **解释器**: `C:/Python314/python.exe`（Python 3.14，Windows 11 Home China）
- **依据 HEAD**: `d5eef90`（spawn 链源码 `server/daemon_autostart.py:76-101` 与简报核对一致，未改动）
- **纪律声明**: 纯用户态哑进程实验 + 只读观察。未触碰共享 daemon（127.0.0.1:6374）——不重启、不杀、不写其 manifest/registry/DB；未改任何生产代码。实验前后 `cw daemon health` 均报 pid 33172 健康；实验后 registry 仍为 93 条 daemon 记录、无新增。

---

## 0. 实验总览

| 实验 | 脚本 | 轮次 | 一句话结论 |
|---|---|---|---|
| E1 原版 | `payloads/e1_job_mechanism.py`（未改动） | 2 组 × 3 | 结果失真（脚本 ctypes 缺陷），不作机制证据，见 §1 |
| E1b 逐环诊断 | `payloads/e1b_job_diagnose.py`（新建） | 4 组 × 2 | **H1 机制链六环全部成立**，见 §2 |
| E1c 外层探针 | `payloads/e1c_outer_job_probe.py`（新建） | 2 组 × 2 | 外层 job 拒绝 breakaway（winerror=5 复现）；嵌套 breakaway 由最内层主导，见 §3 |
| E3 被动观察 | `payloads/e3_passive_watch.py`（未改动） | 10min / 20 采样 | pid 33172 全程存活、未重启；spawner 为活着的 worker 会话进程，见 §4 |

---

## 1. E1 原版脚本：结果与失真判定

按任务指示先正常跑（bash 沙箱内，未被拦截），再以 PowerShell `dangerouslyDisableSandbox=true` 非沙箱重跑，两轮结果**完全一致**：

| 组 | 沙箱内 | 非沙箱 | H1 预测 |
|---|---|---|---|
| no-breakaway（KILL_ON job 无 BREAKAWAY_OK，无 flag spawn） | spawn OK，孙进程宿主退出后 **存活 3/3** | 同左 3/3 | 应被连坐**杀死** |
| breakaway-ok（job 带 BREAKAWAY_OK，带 flag spawn） | **winerror=5 3/3** | 同左 3/3 | 应 spawn 成功且存活 |

**判定：结果失真，不可作为机制证据。** 根因（E1b 诊断反推证实）：脚本未设 ctypes `argtypes`/`restype`——
1. `CreateJobObjectW` 返回的 64 位句柄按 `c_int`（32 位）截断回传，`SetInformationJobObject`/`AssignProcessToJobObject` 拿到的是无效句柄，**静默失败**（脚本不查返回值）；
2. `GetCurrentProcess()` 伪句柄同样按 `c_int` 返回（`-1`），经 32 位传参零扩展后不再是合法伪句柄，`AssignProcessToJobObject` 因此失败。

于是 no-breakaway 组实际是「无 KILL_ON 生效的 job」（孙进程自然存活），breakaway-ok 组的 host 实际只留在外层 job 中（无 BREAKAWAY_OK → winerror=5）。两组异常都由此而来。

原始 JSON：`payloads/e1-results.json`（末次）、`payloads/e1-results-sandbox-run1.json`（沙箱首跑副本）。

---

## 2. E1b 逐环诊断（权威结果）

设计：coordinator 为每个用例拉起独立 host 进程，host 逐环记录 API 返回值（已设完整 argtypes/restype），host 退出 3s 后由 coordinator 判定孙进程生死。coordinator 自身探测 `coordinator_in_some_job = 1`（工具进程树整体在 job 中）。

| 用例 | 关键观测（JSON 字段） | 结果 |
|---|---|---|
| no-job（不创建 job，基线） | `self_in_some_job=1`；spawn OK；孙进程宿主退出后存活 | 外层 job 存在；无内层 job 时无连坐 |
| no-breakaway（KILL_ON 无 BREAKAWAY_OK，无 flag spawn） | `create_job_ok=true, set_limits_ok=true, assign_ok=true, self_in_new_job=1, queried_limit_flags=0x2000`；`child_in_new_job=1`；孙进程宿主退出后 **死亡 2/2** | 自挂成功、KILL_ON 生效、子进程确实入 job、随 job 关闭被杀 |
| **trigger（H1 完整链：KILL_ON 无 BREAKAWAY_OK + 带 flag spawn）** | 带 `CREATE_BREAKAWAY_FROM_JOB` spawn → **`first_winerror=5` 2/2** → 降级重试成功（`downgraded=true`）→ `child_in_new_job=1` → 宿主退出后孙进程 **死亡 2/2** | **winerror=5 → 降级 → 留在 job → 连坐，全链复现** |
| breakaway-ok（对照：job 带 BREAKAWAY_OK + flag） | `queried_limit_flags=0x2800`；spawn OK；`child_in_new_job=0`；宿主退出后孙进程 **存活 2/2** | breakaway 成功即脱离，不被连坐 |

与生产代码的对应：trigger 组的降级重试与 `server/daemon_autostart.py:92-101`（`_popen_detached_win32`）逐行同款——先带 breakaway（`:84,:93`），`winerror ∈ {5,801}` 时仅 `logger.warning`（`:98-100`，随父进程退出丢失）后无 breakaway 重试（`:101`）。

原始 JSON：`payloads/e1b-results.json`。

---

## 3. E1c 外层 job 探针（闭合 E1 的 winerror=5 疑点）

E1 的 `breakaway-ok` 组报 5 而 E1b 同组成功，差异在 E1 的 host 自挂静默失败（§1）。定点验证：

| 探针 | host 所在 job | 带 flag spawn 结果 | 孙进程 job 归属 |
|---|---|---|---|
| P1 | 仅外层 job（`self_in_some_job=1`） | **winerror=5 2/2** | — |
| P2 | 外层 + 内层（0x2800，自挂成功） | 成功 2/2 | `child_in_inner_job=0`，**`child_in_any_job=1`** |

结论：
1. **外层 job（本机工具运行环境）拒绝 breakaway**（无 `JOB_OBJECT_LIMIT_BREAKAWAY_OK`）——P1 的 5 与生产部署失败 JSON（`~/.callwarden/runtime/evidence/20261129-070837-dbc9994c8458-10f0c143.json` 的 `error: "CreateProcess 失败 Win32Error=5"`，`processes_after` 为空）同码同机制，H1 前置条件在本机实锤。
2. **嵌套 job 的 breakaway 检查由最内层 job 主导**：内层允许即成功；但子进程**脱离内层后仍留在外层 job 中**（P2 `child_in_any_job=1`）。含义：即使某内层 job 允许 breakaway，只要外层 job 在会话结束时被终止，子进程仍会被连坐——这对 H1 是加强而非削弱，也说明仅靠内层 breakaway 位（F6 修复）不足以彻底脱离宿主 job 体系。

原始 JSON：`payloads/e1c-results.json`。

---

## 4. E3 被动观察（只读，零干扰）

- **对象**: registry active daemon **pid 33172**（`process_start_time=1795908438` = 2026-11-29 07:27:18 +0800；binary `98c2c663dc78…`，与简报 §2#3 一致；`cw-daemon.exe --http-bind 127.0.0.1:6374`）。
- **存活**: 08:47:15–08:56:45 共 **20 个采样**（30s 间隔，pid+start_time 双键口径，与 `host_process_registry.is_process_alive` 一致）**全部 alive**；观察结束时 `cw daemon health` 仍报 pid 33172；registry 自 07:27:18 起**无新增 daemon 条目**（仍 93 条）→ **观察窗内未重启**。
- **spawner 链**（观察时点）:
  ```
  23288  WorkBuddy.exe
    └─ 10188  python.exe  C:\Python314\python.exe C:\git_work\callwarden\cw.py server --transport stdio   [观察时存活]
         └─ 33172  cw-daemon.exe --http-bind 127.0.0.1:6374                                    [观察时存活]
  ```
- **解读**: daemon 当前由一个**活着的 worker 会话进程**（`cw.py server --transport stdio`，宿主 WorkBuddy.exe）收养——与 H1 预测的「daemon 寿命 ≈ 收养会话寿命」结构一致。该会话（10188）退出时 33172 是否被连坐，是 H1 端到端定论的关键观测点，留给 E3 长窗观察与 step#1 instrument。
- 原始记录：`payloads/e3-watch.jsonl`（20 行）。

---

## 5. H1 定论

**H1 证实（机制层）。** 三条支柱：

1. **机制链六环全部实验复现，无一环断裂**（E1b/E1c，哑进程层）：
   | # | 环节 | 证据 | 判定 |
   |---|---|---|---|
   | 1 | 调用方进程树被包在 job 中 | `self_in_some_job=1`（8/8 host + coordinator） | 成立 |
   | 2 | 该 job 无 BREAKAWAY_OK | E1c P1 winerror=5（2/2）；生产部署 JSON Win32Error=5 | 成立 |
   | 3 | 带 flag CreateProcess → winerror=5 | E1b trigger 2/2 | 成立 |
   | 4 | winerror=5 静默降级 → 子进程留在调用方 job | E1b trigger `child_in_new_job=1`（2/2）+ 源码 `daemon_autostart.py:92-101` | 成立 |
   | 5 | 调用方退出 → job 关闭 → KILL_ON_JOB_CLOSE 连坐 | E1b no-breakaway + trigger 孙进程死亡 4/4 | 成立 |
   | 6 | 对照：BREAKAWAY_OK 时子进程脱离且存活 | E1b breakaway-ok 存活 2/2 | 成立 |
2. **前置条件在本机实锤**：winerror=5 不是推测——生产部署刷新 JSON（2026-11-29 07:08–07:22）与 E1c P1 双重复现。
3. **与存量观察自洽**：F6 加 breakaway 后死亡照旧——job 拒绝 breakaway 时加位只会触发降级，行为不变；死亡簇与 worker 活动强相关——daemon 寿命 ≈ 收养会话寿命（E3 的 spawner 结构与之吻合）。

**端到端定论待闭合（如实声明）**：H1 作为「registry 93 例死亡的根因」的完整因果，还缺三项——
1. **真实 daemon 的 job 归属直接观测**（对真实 cw-daemon 做 `IsProcessInJob`，属 E2/step#3）；
2. **daemon 死亡时点与 spawner 会话退出的一致性记录**（E3 长窗 / step#1 instrument 后的死亡口径）；
3. **退出码 / killer 证据**以排除 H2（宿主按进程树显式杀）与 H3（daemon 自身 panic）。注意：H1 成立不自动证伪 H2/H3，三者可叠加。

**可证伪预测（brief §3）**：E2 中「无 BREAKAWAY_OK 的 job 内降级启动的 daemon」在宿主退出后**仍存活** → H1 证伪。E1b 在哑进程层的对应结果是死亡 4/4，与该证伪条件相反，H1 当前站得住。

---

## 6. 对后续 step 的输入

- **step#1（instrument）**: 降级事件必须持久化——E1b trigger 已复现「降级发生但父进程退出即无痕」（生产 `logger.warning` 走父进程，子进程 stderr=DEVNULL，两条路都不落盘）；registry 需补死亡口径（当前死亡靠下一次启动推断）；daemon stderr 需落盘以覆盖 H3。
- **step#2（fix）**: 方案 A（中介启动 + fail-closed）前提成立——winerror=5 本机真实出现且降级路径确实连坐。E1c P2 进一步提示：仅靠 breakaway 位（F6 路径）即使成功也仍留在外层 job，**中介（WMI/schtasks）是唯一彻底解**，与 brief §5 推荐一致。
- **step#3（E2）**: 按 brief §4 执行隔离 daemon 生命周期实验（USERPROFILE+DB+endpoint 三重隔离）。预期：降级启动的 daemon 随宿主死（H1 预测）；无 job / 中介启动的 daemon 存活。

---

## 7. 产物清单

| 文件 | 内容 |
|---|---|
| `payloads/e1_job_mechanism.py` | E1 原版脚本（planner 提供，未改动） |
| `payloads/e1-results.json` | E1 原版末次结果 |
| `payloads/e1-results-sandbox-run1.json` | E1 沙箱首跑副本 |
| `payloads/e1b_job_diagnose.py` / `e1b-results.json` | E1b 逐环诊断脚本与结果 |
| `payloads/e1c_outer_job_probe.py` / `e1c-results.json` | E1c 外层 job 探针脚本与结果 |
| `payloads/e3_passive_watch.py` | E3 观察脚本（planner 提供，未改动） |
| `payloads/e3-watch.jsonl` | E3 观察原始记录（20 行） |
| `tests/test_daemon_liveness_experiment.py` | E2 实验自动化壳（step#3 新建；pytest 门控默认 skip，`python` 直跑全量） |
| `payloads/e2-results.json` | E2 全量结果（schema `cw.e2.daemon-lifecycle.v1`，3 组 × 3 轮） |

---

## 8. E2 隔离 daemon 生命周期实验（step#3）

- **executor**: executor-daemonlive-2
- **执行时间**: 2026-11-29 10:41–11:26 +0800（冒烟 1 轮 10:41–10:52 + 全量 3 轮 10:53–11:26）
- **壳**: `tests/test_daemon_liveness_experiment.py`（新建；AC-02-2 / AC-03-2 / AC-04-1）
- **隔离**（requirements-brief §4 三重隔离）: 每轮独立临时目录 `USERPROFILE=<tmp>` + `CW_DAEMON_TASK_DB=<tmp>\task.db` + `--http-bind 127.0.0.1:6399`；daemon 的 manifest/PKI/DB/日志全落 `<tmp>\.callwarden`；**全程不碰 6374**——实验代码无任何 6374 写操作，实验前后各一次只读 `GET /health` 留痕共享实例（pid 33172 前后一致，未受扰）。
- **daemon 二进制**: 生产 runtime 同款 `~/.callwarden/runtime/current/cw-daemon.exe`（只读执行）。
- **轮次**: 每组 3 轮（reviewer observation #1：提高轮次支撑终审归因）；冒烟 1 轮先行验证机制。
- **观察窗**: legacy-degrade 60s（死后提前结束 + 10s 复核）；broker / breakaway-ok 300s（AC-02-2 要求），30s 间隔采样 alive + /health。

### 8.1 场景设计

| 组 | host 环境 | daemon 启动方式 | 预期（H1/修复预测） |
|---|---|---|---|
| (a) legacy-degrade | KILL_ON job（无 BREAKAWAY_OK，`0x2000`）自挂 | 复现修复前生产路径：带 flag spawn → winerror=5 → 无 breakaway 降级 | **死**（连坐；若活即 H1 证伪） |
| (b) broker | 同款 job（`0x2000`）自挂 | 生产 `_spawn_via_broker_win32`（WMI 中介，WmiPrvSE 代启） | **活** ≥300s 且 /health 可用（AC-02-2） |
| (c) breakaway-ok | KILL_ON + BREAKAWAY_OK job（`0x2800`）自挂 | 带 flag spawn（F6 保留路径） | **活**（对照） |

每组 host 退出前等 daemon `/health` 就绪（三组 daemon 均达可用态后 host 才退出，保证对照公平）；host 退出即内层 job 最后句柄关闭。

### 8.2 结果（全量 3 轮，e2-results.json）

| 组 | 轮次判定 | daemon_in_host_job | host 退出后 | /health |
|---|---|---|---|---|
| (a) legacy-degrade | **died 3/3**（died_at 4.1/4.1/4.2s） | **1**（daemon 留在 host job） | 存活=False | 不可达 |
| (b) broker | **survived 3/3** | **0**（WmiPrvSE 代启，不在调用方 job） | 存活=True，300s 窗 10 采样点全程 alive | 全程 ok（ready 仅 0.5–0.7s） |
| (c) breakaway-ok | **survived 3/3** | **0**（breakaway 脱离内层 job） | 存活=True，300s 窗 10 采样点全程 alive | 全程 ok（ready 3.0–9.6s） |

关键原始字段（legacy-degrade 三轮一致）：`first_winerror=5` → `downgraded=true` → `daemon_in_host_job=1` → `died_at≈4.1s`；broker 三轮 `spawn.method=wmi`、`daemon_in_host_job=0`、`alive_after_host_exit=true`、`final_health_ok=true`；breakaway-ok 三轮 `queried_limit_flags=0x2800`、`daemon_in_host_job=0`、存活。

### 8.3 结论

1. **H1 端到端闭合（真实 daemon 层）**：E2(a) 在真实 cw-daemon.exe 上完整复现「job 拒绝 breakaway（winerror=5）→ 静默降级 → daemon 留在调用方 job → host 退出 4.1s 内被 KILL_ON_JOB_CLOSE 连坐」——与 E1b 哑进程层结论（§2/§5）及生产失败 JSON（Win32Error=5）三方一致。H1 作为机制根因成立；可证伪预测未被触发（若降级启动的 daemon 在 host 退出后存活即证伪，实测 3/3 死亡）。
2. **修复有效（AC-02-2 / AC-03-2 PASS）**：E2(b) 生产 `_spawn_via_broker_win32` 启动的 daemon 在 host 退出后 **3/3 存活 ≥300s 且 /health 全程可用**，且 `daemon_in_host_job=0`（不在调用方 job 中——中介去 job 化的直接证据）。WMI 中介活体链路（Create → cmd.exe /c 包装 → pid 轮询定位）全链验证通过，daemon 就绪仅 0.5–0.7s。
3. **F6 保留路径不回归（对照）**：E2(c) BREAKAWAY_OK 场景 3/3 存活，与 F6 版本行为一致（AC-02-4）。
4. **H2/H3 边界（如实声明）**：E2 证明「job 连坐」足以杀死降级启动的 daemon 并被中介根除；不直接排除 H2（宿主按树显式杀）/H3（daemon panic）在存量 93 例中的叠加贡献——那需要 step#1 instrument 的 last-gasp/退出码数据（已落地，待生产数据积累）。

### 8.4 已知限制（如实声明）

1. E2 的 host 是实验进程（python），非生产 spawner（MCP worker / refresh 脚本）；job 机制与 spawn 链与生产同构（同 ctypes 语义、同 `_spawn_via_broker_win32`、同 daemon 二进制），但生产 spawner 的具体 job 形态未逐一枚举。
2. E2(b) 的 WMI 中介在本机策略下可用；WMI 被组策略禁用的环境走 schtasks 备选（单元测试覆盖其回退逻辑，未做 E2 级活体验证）。
3. 观察窗 300s 为 AC-02-2 下限；更长窗（小时级）由 §9 的 24h 观察承担。

---

## 9. 24h 跨会话观察（AC-03-3）——PARTIAL

**状态：PARTIAL（观察窗未起算）。** 修复尚未部署上线（`refresh_shared_runtime.ps1` 部署线未执行，共享 daemon 仍是修复前启动的 pid 33172），AC-03-3 要求的「修复上线后 ≥24h、跨 ≥3 个 worker 会话更替、registry 无新增 daemon 条目」观察窗尚未开始。

**当前基线（修复前，E2 实验时点留痕）**：
- pid 33172（07:27:18 启动）在 2026-11-29 10:53:55 与 11:26:04（E2 全量前后）两次只读探活均健康；自启动起 ~4h，跨多次 worker 会话活动未重启（E3 §4 的 10min 窗 + 本次前后留痕）。
- registry 93 条 daemon 记录、active 1 条（reviewer 09:40 复核口径）。

**续观察约定**（按 task-map §5：卡 close 后以补充 evidence 形式续记）：
1. **起算点**: 修复随 `refresh_shared_runtime.ps1` 部署上线、共享 daemon 以新代码重启（或自然更替为新 pid）之日起算 24h。
2. **判定口径**: registry daemon 角色条目无新增（无重启）；pid 33172 或其后继持续存活；跨 ≥3 个 worker 会话更替（worker 会话进程 pid 变化 ≥3 次）；中位寿命 > 单 worker 会话时长。
3. **采集方式**: 沿用 E3 被动观察脚本口径（pid+start_time 双键，`is_process_alive` 同源签名），30s 间隔采样落 JSONL + registry 前后快照；只读，零干扰。
4. **记录位置**: 补充 evidence 追加至本文件 §9（或 `evidence/T-1795912295988-d2241a30/` 下续观察文件）。

---

## 10. 生产现场印证（收尾时点实查）

- **executor**: executor-daemonlive-3（收尾核验；主理人先行实查核验，executor 复读源文件逐项复核数字后落盘）
- **核验时间**: 2026-11-29 11:41–12:10 +0800（33172 死亡落账 11:41:40）
- **纪律**: 全程只读——registry / degrade-events.jsonl / daemon-stderr.log 均只读；共享 daemon 仅一次只读 `GET /health` 留痕；未重启、未杀、未写 manifest/registry/DB。

### 10.1 33172 死亡 + C4 首次生产落账

`~/.callwarden/runtime/host-process-registry.json` 中 pid 33172（07:27:18 起，§4/E3 的观察对象）条目已转为：

| 字段 | 值 |
|---|---|
| status | `stale` |
| died_detected_at | `1795923700.4`（2026-11-29 11:41:40 +0800） |
| lifetime_seconds | `15262.4`（4h14m22s） |

**意义**：step#1 落地的 C4 死亡口径字段（`died_detected_at` / `lifetime_seconds`）首次捕获**真实生产死亡**——死亡不再靠下一次启动推断，而是独立落账。

### 10.2 25416 重生（H1 现场再现）

- pid 25416 于 **11:42:29** 自动拉起（`process_start_time=1795923749`），`--http-bind 127.0.0.1:6374`，`/health` 200 OK（`pid=25416`、`git_commit=c3d1fc7`——即含本卡全部修复的 step#3 代码），健康。
- 拉起者：活的 worker 会话 pid **556**（`C:\Python314\python.exe C:\git_work\callwarden\cw.py server --transport stdio`，宿主 WorkBuddy.exe）。

**符合 H1「收养会话退出 → 连坐 → 下一个会话自动重启」链条**：33172 死亡（11:41:40，C4 落账）后 ~49s，下一个 worker 会话（556）按新代码 ensure_daemon 自动重启 daemon。「死亡 → 自动恢复」闭环在生产现场首次完整走通。

### 10.3 C1 降级事件生产实证

`~/.callwarden/runtime/degrade-events.jsonl` 捕获 4 条真实事件（回归测试跑真实 spawn 链所留）：

| ts | 本地时间 | pid | winerror | downgraded | via | cmd |
|---|---|---|---|---|---|---|
| 1795922912.5 | 11:28:32 | 40496 | 5 | false | broker_failed | `~/.callwarden/runtime/current/cw-daemon.exe` |
| 1795923008.9 | 11:30:08 | 23520 | 5 | false | broker_failed | 同上 |
| 1795923305.5 | 11:35:05 | 44160 | 5 | false | broker_failed | 同上 |
| 1795923971.9 | 11:46:11 | 42500 | 5 | false | broker_failed | 同上 |

**意义**：证明 C1 核心目标达成——降级事件持久化**不随父进程退出丢失**（修复前 `logger.warning` 走父进程 stdout、子进程 stderr=DEVNULL，两条路都不落盘）。

如实声明：本 executor 收尾复现失败测试（真实 spawn 链）时该文件又新增 1 条同模式事件（ts `1795924793.98` ≈ 11:59:53，pid 44932，与本 executor 复现时点吻合），同为持久化生效的佐证，一并登记。

### 10.4 C1 stderr 重定向生效

`runtime/daemon-stderr.log`（主理人核验时 104062 字节；本 executor 12:10 复核时 104870 字节，差值仅为探活产生的 TLS 握手噪声）捕获 daemon 完整启动序列：

```
[cw_daemon] [INFO] startup recover summary: total=247 built=0 reused=0 skipped=247
[cw_daemon] [INFO] ToolchainStore opened: ...callwarden.db
[cw_daemon] [INFO] HTTPS transport enabled (pre-bound)
[cw_daemon] [INFO] ready (workspaces=247), waiting for connections
```

### 10.5 登记项（非本卡职责）

1. 25416 二进制 sha256 `60a6786f…` ≠ 33172 的 `98c2c663…`——11:26–11:42 间有并行线做了运行时刷新（非本卡职责，仅登记）。
2. 测试触发的 WMI 中介 spawn 未留残留进程（`Get-Process cw-daemon` 仅 25416）。
