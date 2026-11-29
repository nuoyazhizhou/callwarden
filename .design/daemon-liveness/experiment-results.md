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
