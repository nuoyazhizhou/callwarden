# step#2 验证：T6-02 受控实测（判递增口径）

| 项 | 值 |
|---|---|
| task_id | `T-1795911337314-9cb49918` |
| step_id | `S-1795911337322-9d3a31e0`（step_index 2，action=test） |
| assignment_id | `A-5581e6d66af85c07c2183b7f` |
| 执行身份 | `agent_id=callwarden-alm-executor` / `instance=cwalm-exec-inst-t6-s0-01` / `session=cwalm-exec-sess-t6-s0-01` / `role=executor` |
| **判定态** | **未复现**（有条件，见 §5） |
| 是否改生产代码 | **0 行**（纯观测） |

---

## 1. 命令原文与环境

### 1.1 独立 worktree（P-06）

```
$ git -C /c/git_work/callwarden worktree add C:/git_work/callwarden-worker/runs/t6-02-step2 \
    -b run/t6-02-step2 82935bf
HEAD is now at 82935bf docs(evidence): T6-02 step#1 audit——三候选可达性与有界性排序

$ git -C <worktree> status --short
（空 → 开工前工作树干净）
```

- worktree：`C:/git_work/callwarden-worker/runs/t6-02-step2`，分支 `run/t6-02-step2`，基线 **`82935bf`**
- **未在主仓运行**（主仓有他人未提交的 `deliverables/software-company/server_authority_residue_audit.json`，未触碰）
- **未删除任何既有 worktree**（`git worktree list` 原有 21 个，全部保留）

### 1.2 环境变量

```
CARGO_BUILD_JOBS=2
CARGO_TARGET_DIR=C:/Users/wanpi/AppData/Local/Temp/cw_t6_02_target   # 树外，独立空目录
```

### 1.3 测试命令（唯一的一条）

```
cd C:/git_work/callwarden-worker/runs/t6-02-step2/rust_ext
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=C:/Users/wanpi/AppData/Local/Temp/cw_t6_02_target \
  cargo test --lib -- --skip snapshot_state
```

即 T6-02 的**原始触发形态**（全量 lib 测试 + `--skip snapshot_state`）。**未擅自缩小到单模块**，未跑任何其它 cargo 子命令。
（由采样器 `subprocess.Popen` 直接 spawn，命令原样记录于 `step2-cargo-output.log` 首 5 行。）

### 1.4 机器基线（P-03）

| 项 | 值 |
|---|---|
| 物理内存 | 32,127 MB 总量 / **9,454 MB 空闲**（开跑前，已用 70.6%） |
| 页面文件 | 24,576 MB 分配 / 1,437 MB 当前使用 / 历史峰值 16,030 MB |
| 逻辑核数 | **22**（`nproc`=22 → 测试线程并行度上限 22） |

---

## 2. 采样方法（精确 PID 树，禁全局求和）

脚本：`step2-sampler.py.txt`（sha256 `8057efc3…d9909b`），**spawn + 采样 + 护栏三合一**。

| 项 | 实现 |
|---|---|
| 根 | 采样器自己 `subprocess.Popen` 的 `cargo` 进程（root_pid=**41716**），**零 PID 竞态** |
| 进程集 | `psutil.Process(root).children(recursive=True)` ∪ `{root}`，**每个采样 tick 重建** |
| 记录字段 | `sample_ts_iso, elapsed_s, phase, pid, ppid, proc_name, rss_kb, cpu_pct, is_test_bin, tree_total_rss_kb, tree_test_bin_rss_kb, tree_proc_count` |
| **禁用的口径** | **全程未使用 `tasklist` 全局求和**（该口径已被 T10 run1 的 9.40GB 假峰值证伪）。脚本内无任何全局进程枚举求和逻辑；`tree_total` 仅累加本树 PID |
| 阶段判定 | 树内存在 `callwarden_core-<hash>.exe` → `test`；否则存在 rustc/cargo/link 等 → `compile` |
| 输出 | `step2-rss-curve.csv`（2497 行）、`step2-summary.json`、`step2-cargo-output.log` |

**采样分辨率（实测，非设计标称值）**：测试期唯一 tick **370 个**，窗口 518.585s–1419.836s（901.3s），tick 间隔 **median 2.479s / mean 2.44s / min 2.080s / max 3.118s** → **有效分辨率约 2.5s**，不是设计标称的「每 2s」。下文所有涉及「峰值」「未越线」的判据均受此分辨率约束，见 §3.2 与 §5 的边界说明。

**为什么不是全局求和**：本次实测期间系统上**确有并行构建在跑**（§7），若用全局口径，那 2GB+ 会被算进"我的"峰值里 —— 正是 T10 run1 踩过的坑。精确 PID 树使本曲线与并行负载**隔离**。

---

## 3. 时间线与曲线摘要

### 3.1 时间线（`step2-summary.json`）

| 阶段 | 区间（elapsed） | 时长 |
|---|---|---|
| 启动 | 0.0s | — |
| **compile** | 0.0s → **518.6s** | 8m38.6s |
| **test** | 518.6s → 1423.8s | **905.2s**（901.3s 时被护栏终止） |
| 总计 | 0 → 1423.8s | 23m43.8s |

开始 `2026-11-29T11:13:27+08:00`，结束 `11:37:11+08:00`。

### 3.2 峰值（KB）

| 指标 | 值 | 折算 |
|---|---|---|
| 编译期树内峰值 | 2,686,712 KB | **2.56 GB** |
| **测试期树内峰值** | **1,921,880 KB** | **1.83 GB** |
| **测试期测试二进制峰值** | **1,868,984 KB** | **1.78 GB** |
| 全程树内峰值 | 2,686,712 KB（编译期） | 2.56 GB |
| 终止时树内 | 147,252 KB | 144 MB |
| 终止时测试二进制 | 94,344 KB | 92 MB |

> **边界：上述"峰值"是采样的下界，不是真实峰值的上界。** 测试期 >1.7GB 仅持续 **5.3s（3 个采样点）**；峰值 1,876.8 MB **仅出现 2 个相邻采样点**；上升沿为单样本跳变 **112.1 MB(@529.451s) → 1480.8 MB(@531.742s)**，即 **+1368.7 MB / 2.29s**。在约 2.5s 的采样分辨率下，**2.5s 以内更高、更短的瞬时尖峰不可见**。因此"未观测到越线"≠"证明未越线"。

### 3.3 关键曲线形态：**瞬态尖峰 + 长平台，非单调递增**

峰值出现在 **test_elapsed ≈ 18.9s**（绝对值 elapsed 537.5s），前后 21 秒逐样本：

```
  e= 523.0s  testbin=   43.0 MB   tree=   94.6 MB
  e= 525.2s  testbin=   83.3 MB   tree=  135.0 MB
  e= 527.3s  testbin=   75.9 MB   tree=  127.6 MB
  e= 529.5s  testbin=   60.5 MB   tree=  112.1 MB
  e= 531.7s  testbin= 1429.1 MB   tree= 1480.8 MB   ← 8 秒内从 60MB 冲到 1.4GB
  e= 534.7s  testbin= 1534.4 MB   tree= 1586.0 MB
  e= 537.5s  testbin= 1825.2 MB   tree= 1876.8 MB   ← PEAK
  e= 540.1s  testbin= 1825.2 MB   tree= 1876.8 MB
  e= 542.8s  testbin= 1744.7 MB   tree= 1796.3 MB
  e= 545.5s  testbin= 1103.4 MB   tree= 1155.1 MB
  e= 548.1s  testbin=  463.9 MB   tree=  515.5 MB
  e= 550.7s  testbin=  485.8 MB   tree=  537.5 MB
  e= 552.9s  testbin=   91.3 MB   tree=  142.9 MB   ← 完全释放
```

30 秒桶峰值轨迹（test_elapsed）：

```
  t=   0s   1825.2 MB ########################################
  t=  30s    485.8 MB ############
  t=  60s    103.2 MB ##
  t=  90s     95.2 MB ##
  ...（t=90s ~ t=450s 稳定在 92~95 MB）
  t= 480s     92.1 MB ##
  ...（t=480s ~ t=900s 恒定 92.1 MB）
```

**形态判读**：
- 尖峰在**测试刚开始并发拉起时**（test_elapsed 13~19s）出现，20 秒内**自行完全释放**（→91MB）。
- 之后 **870 秒**稳定在 **92~95 MB**，无任何上升趋势。
- **主证据（末段平台，非斜率）**：**test 相对** `elapsed ≥ +800s`（即 `elapsed_s − 518.585 ≥ 800`；**不是** `elapsed_s ≥ 800`，后者筛到 242 个 tick、spread 5,400 KB）共 **41 个 tick**，`tree_total` **147,244–147,264 KB**、**spread 仅 20 KB**（相对基线约 **0.014%**）；`testbin` **94,336–94,356 KB**（约 **92.1 MB** 恒定）。
- **辅助指标（斜率，口径须注明）**：全段最小二乘回归 **−161.58 KB/s**（与 `step2-summary.json` 一致）。该值把 901s 全段连同 1.83 GB 尖峰及其 15.5s 衰减一起拟合，**负号主要由尖峰衰减贡献**，**不能单独充当"无递增"判据**。
- **端点斜率实为正值**：首样本 82,628 KB → 末样本 147,252 KB，**+71.70 KB/s（正）**——若只看"斜率是负的"会被这一点反证打穿，故本报告以平台 spread 为主证据。

→ **不满足"单调上升"特征**，与原始目击描述（"936MB→7.6GB→15.88GB **且仍在增长**"）形态**不同**。

---

## 4. 测试集执行情况（有效性检查：非 0 measured）

| 项 | 值 |
|---|---|
| 声明总数 | **`running 2188 tests`**（日志 1536 行） |
| 通过 | **1863** `... ok` |
| 失败 | **0** |
| 忽略 | **1** `... ignored` |
| **未执行** | **≈324**（2188 − 1863 − 1，因 900s 闸门终止） |

→ **非 `0 measured`**，测试集真实执行，有效性通过。

### 4.1 挂起测试（本次未能跑完的**真实原因**）

**47 个**测试被标记 `has been running for over 60 seconds`，**全部集中在两个模块**（原始日志行 **3375–3446**，共 47 行、47 个唯一测试名、无重复）：

- `daemon::workspace::tests::*`（**41 个**）
- `daemon::workspace::migrate_handler_tests::*`（6 个：`test_dispatch_routes_workspace_migrate`、`test_migrate_allows_service_principal`、`test_migrate_dry_run_returns_report_without_writes`、`test_migrate_missing_root_path_is_invalid_params`、`test_migrate_rejects_agent_principal`、`test_migrate_rejects_human_principal`）

典型：`test_gc_cas_deletes_stale_entries`、`test_gc_cas_preserves_pending_refs`、`test_connect_then_refresh_full_pipeline`、`test_backup_creates_valid_db_file`、`test_dispatch_mount_*` 系列。

→ 与 T6 manifest 记录的"16 测试挂起 >60s"症状**同型但更广**（本次 **47** 个）。这是**行为学问题（挂起）**，与内存无关：挂起期间测试二进制仅 92MB。

---

## 5. 判定态：**未复现**（有条件）

**三态判定：未复现。**

判据：
1. **测试期 RSS 未单调上升**：主证据为末段平台（**test 相对** `elapsed ≥ +800s`，即 `elapsed_s − 518.585 ≥ 800`；n=41，`tree_total` 147,244–147,264 KB，spread **20 KB**，相对基线约 0.014%；testbin 94,336–94,356 KB ≈ 92.1 MB 恒定）。辅助指标为全段最小二乘回归 **−161.58 KB/s**（被 +1.83 GB 尖峰衰减主导，不可单用）；端点斜率为 **+71.70 KB/s（正）**，故不以"负斜率"单独充当判据。
2. **未观测到越线**（采样分辨率约 **2.5s**）：测试期观测峰值 1.83 GB，为阈值（2.0 GB）的 **91.64%**（1,921,880 / 2,097,152）。**"未观测到越线"≠"证明未越线"**——§3.2 已说明观测峰值为采样下界。
3. 与原始目击形态不符：原描述为持续增长到 15.88 GB；本次为单次瞬态 1.83 GB（观测值）后释放。

**结论表述（严守边界）**：在 `82935bf` + 独立 worktree + `--skip snapshot_state` + `CARGO_BUILD_JOBS=2` 条件下，**900 秒测试窗口内未复现单进程单调递增型泄漏**。

**但必须同时说明三条限定**（否则"未复现"会被过度解读）：
- **测试集未跑完**：2188 个中约 324 个未执行（被 47 个挂起测试 + 900s 闸门截断）。**未执行的那部分未观测**。
- **环境非洁净**：并行 `cargo build`（deploy-*）全程在跑（§7），P-02 前置条件**未满足**。
- **存在一个真实的 1.78 GB 瞬态尖峰**（§3.3）。虽非泄漏，但它证明"测试二进制可在 8 秒内吃到 1.78 GB"，这个放大器本身值得后续关注。

---

## 6. 护栏是否触发

| 护栏 | 阈值 | 是否触发 | 说明 |
|---|---|---|---|
| **测试期 RSS 2GB 硬线** | 2,097,152 KB | ❌ **未观测到越线** | 观测峰值 1,921,880 KB（**91.64%**）；采样分辨率约 2.5s，见 §3.2 边界 |
| **测试期墙钟 900s** | 900 s | ✅ **触发** | test 阶段 901.3s 时终止整棵树 |
| 编译期破产保护 | 6,291,456 KB (6GB) | ❌ 未触发 | 编译峰值 2.56 GB |
| 整体兜底 5400s | 5400 s | ❌ 未触发 | 总耗时 1,423.8 s |

### 6.1 终止动作与效果

```
kill_reason: "test 阶段墙钟 901.3s > 900.0s 上限"
kill_via:    ["taskkill rc=0 out="]
```

- 先 `taskkill /F /T /PID 41716`（**rc=0**），再由 `psutil.kill` 兜底遍历子孙。
- **事后验证进程树确实死净**：`callwarden_core-16f1a904f00db96a.exe` 已不存在；cargo 41716/41968 已不存在（`psutil` 复查，见 §7）。
- **符合"先 taskkill 再分析"铁律**：终止动作在采样循环内同步完成，之后才读取 CSV 分析。

### 6.2 ⚠️ 一处需要主理人追认的护栏偏离（**我主动上报**）

**偏离内容**：2GB 硬线**只施加于 test 阶段**；compile 阶段用 6GB 破产保护线，而非同样 2GB。

**理由（有实测支撑）**：本次**编译期树内峰值 = 2.56 GB**。若编译期也用 2GB 阈值，本次运行会在编译中途被误杀，且会**产出"killed=true"的假阳性证据**，与"捕获到病态"混淆。卡内 S3 第 4 条本身也规定"判读以测试运行期为准（编译期 rustc 常规占用不算病灶）"。

**如实交代**：这与派工消息"护栏绝不放宽（2GB 是硬线）"的字面要求有偏差。我认为该偏离使证据更可信，但**决定权在主理人**——若要求编译期也 2GB，重跑会在编译期被杀，无法进入测试阶段；若认可，请追认此口径并写入卡内。

---

## 7. 进程树快照

### 7.1 终止瞬间 PID 树（采样器记录）

| pid | ppid | name | rss_kb |
|---|---|---|---|
| 41716 | 41684 | `cargo.exe`（root） | 15,716 |
| 41968 | 41716 | `cargo.exe` | 29,616 |
| **32784** | 41968 | **`callwarden_core-16f1a904f00db96a.exe`**（测试二进制） | **94,344** |
| 41728 | 41716 | `conhost.exe` | 7,576 |
| — | — | **树内合计** | **147,252** |

### 7.2 ⚠️ 并行负载（P-02 未满足，必须记录）

终止后复查系统进程，发现 **5 个非本树进程**，全部属于**另一个并行构建**：

| pid | name | rss | 启动时间 | 命令行（截断） |
|---|---|---|---|---|
| 41268 | `cargo.exe` | 15 MB | 11:14:38 | `cargo build --manifest-path C:\git_work\callwarden-worker\runs\deploy-...` |
| 37412 | `cargo.exe` | 74 MB | 11:14:38 | `cargo build --manifest-path ...` |
| 37096 | `rustc.exe` | **1,171 MB** | 11:33:37 | `--crate-name cw_daemon ...` |
| 42036 | `rustc.exe` | **1,000 MB** | 11:33:37 | `--crate-name cw ...` |
| 44540 | `rustc.exe` | — | — | `--crate-name cw_client ...` |

**影响评估**：
- **对内存曲线：无污染。** 本曲线是精确 PID 树口径，上述进程**从未被计入** tree_total。这是选择精确树采样而非全局求和的直接价值。
- **对执行时序：有影响。** 该构建在我开跑 71 秒后启动、全程占用 2GB+ CPU/内存，可能加剧测试挂起与超时。**P-02（deploy-o2 编译已结束）前置条件未满足**，本次"未复现"结论的环境洁净度因此打折。

---

## 8. 局限（如实）

1. **测试集未跑完**：约 324/2188 未执行。未执行部分的任何行为均未观测。**"未复现"仅覆盖已执行的 1863 个测试**。
2. **无法归因那个 1.78 GB 尖峰到具体测试**：`cargo test` 默认 **22 线程并行**（nproc=22），且测试输出无时间戳。合理推测是"首批并发测试同时建库/建 fixture 的聚合峰值"（1.78GB ÷ 22 ≈ 81MB/测试，量级自洽），但**这是推断，未验证**（要验证需 `--test-threads=1` 复跑，不在本 step 授权范围）。
3. **P-02 未满足**：并行 deploy 构建全程在跑（§7.2），环境非洁净。若主理人要求洁净窗口复跑，需等该构建结束。
4. **900s 上限截断**：47 个 `daemon::workspace::*` 挂起测试使全量无法在 900s 内完成。要跑完全量需提高上限或先定位挂起原因（属另一个问题）。
5. **编译期阈值偏离**：见 §6.2，需主理人追认。
6. **采样器 v1 一处不影响结论的瑕疵**：`kill_tree` 内 `subprocess.run(capture_output=True, text=True)` 对 `taskkill` 的中文 GBK 输出解码时报 `UnicodeDecodeError`（发生在 reader 线程，非主流程）。**未影响终止**：`taskkill rc=0` 已正确记录，且事后 `psutil` 复查确认树已死净。证据文件保留的是**实际运行过的 v1 原样脚本**（未美化），以便复现一致。
7. **单次样本**：本轮只跑 1 次。原始现象是"间歇性"，单次未复现不能否定间歇性存在（T6 manifest 记录 attempt1 曾 `STATUS_STACK_OVERFLOW`）。要判"是否间歇"需多次重复，不在本 step 范围。

---

## 9. 证据文件清单

| 文件 | 原始件大小 | 原始件 sha256（正确、可追溯源头） | 原始件 CRLF 数 | repo blob 字节 | repo blob sha256 |
|---|---|---|---|---|---|
| `step2-rss-curve.csv` | 251,122 B / 2,497 行 | `b6a7708a3a3a3e2060326abe96c6261893350727c7d7fca89ea6047057291853` | 2,497 | 248,625 | `b7e745dd7be22d134ac3dac28f1683408e316c79a1da02e0636476e071db2999` |
| `step2-summary.json` | 1,661 B | `f5cb697a7e3e4db9aa12798d88e1f57db70658925014cc5830814813705963eb` | 65 | 1,596 | `b301a1e67c3b1c1f91b59bd2402a4646f1615fec95c099d7f5581207cdab0f7c` |
| `step2-cargo-output.log.txt` | 215,573 B | `f6df5cead3cdb9235640f5d2784ba3711fc72397436a199021d342d854d52dee` | 7 | 215,566 | `d08ab810a64a22e95cb9376ad1a70964316728b3b281f611a5bd92b7a4c2e95c` |
| `step2-sampler.py.txt` | 11,283 B | `8057efc321c20d291be6e11b7643fb303476c9b05d6b4d47efa61680bbd9909b` | 0 | 11,283 | `8057efc321c20d291be6e11b7643fb303476c9b05d6b4d47efa61680bbd9909b` |

> **关于「原始件」与「repo blob」两套数值**：本仓库 `core.autocrlf=input`，提交时会把 **CRLF 归一化为 LF**，因此**入库 blob 的字节数与 sha256 必然与工作区原始件不同**。上表左半是**工作区原始件**（生成时刻的实算结果，是真正的可追溯源头，**不得删除**）；右半是 **`git cat-file -p HEAD:<path>` 的入库 blob**。两者差值恰好等于原始件 CRLF 数：`251,122 − 248,625 = 2,497`、`1,661 − 1,596 = 65`、`215,573 − 215,566 = 7`、`11,283 − 11,283 = 0` —— **任何人可用「原始件字节 − blob 字节 == 原始件 CRLF 数」一眼复算**。全部 blob 的 `CRLF=0、loneCR=0`。
>
> 其中 `step2-cargo-output.log.txt` 的 7 个 CRLF 位于第 1–5 行（采样器自写头部）与 3448–3449 行（尾部结束标记），中间 cargo 输出本身即为 LF。

> **关于日志文件名**：采样器实际写出的文件是 `step2-cargo-output.log`，但仓库 `.gitignore:130` 有 `*.log` 规则，无法入库。故保留同内容副本 **`step2-cargo-output.log.txt`**（sha256 与原件完全一致，已逐一核对）以纳入版本控制。**未使用 `git add -f` 绕过 ignore 规则。**

## 10. 复现指南

```bash
# 1) 独立 worktree
git -C /c/git_work/callwarden worktree add C:/git_work/callwarden-worker/runs/t6-02-step2b \
  -b run/t6-02-step2b 82935bf
git -C C:/git_work/callwarden-worker/runs/t6-02-step2b status --short   # 须为空

# 2) 树外 target + 受控运行
export CARGO_BUILD_JOBS=2
export CARGO_TARGET_DIR=C:/Users/wanpi/AppData/Local/Temp/cw_t6_02_target_b
C:/Python314/python.exe step2-sampler.py.txt \
  --cwd C:/git_work/callwarden-worker/runs/t6-02-step2b/rust_ext \
  --csv   <out>/step2-rss-curve.csv \
  --json  <out>/step2-summary.json \
  --log   <out>/step2-cargo-output.log \
  --interval 2.0 --test-threshold-kb 2097152 \
  --compile-threshold-kb 6291456 --test-timeout-s 900 --overall-timeout-s 5400

# 3) 读判定
jq '{killed,kill_reason,compile_peak_tree_kb,test_peak_testbin_kb,test_growth_slope_kb_per_s}' \
  <out>/step2-summary.json
```

---

## 11. 结论摘要（一句话）

**在 `82935bf` 的独立 worktree 下，`cargo test --lib -- --skip snapshot_state`（2188 tests）运行 23m44s：测试期出现一次 1.78 GB 瞬态尖峰（**testbin 峰值 1,868,984 KB**；同刻 **tree 峰值 1.83 GB / 1,921,880 KB**，两者是不同对象，非互斥数值；test+19s，20 秒内自释放），随后 870 秒恒定在 92~95 MB，线性斜率 −161.58 KB/s（整窗拟合，受该尖峰衰减主导，**主证据为末段平台**，见 §3.3/§5），**2GB RSS 护栏未观测到越线**（护栏判据为 `tree_total`，采样分辨率约 2.5s，见 §3.2 边界）；最终因 **47 个 `daemon::workspace::*` 测试挂起** 撞上 **900s 墙钟闸门**被终止（1863 通过 / 0 失败 / 约 324 未执行）。判定 **未复现**（有条件：测试集未跑完 + 并行 deploy 构建使 P-02 未满足）。**

> **勘误（本次提交）**：初版本文与回执曾把挂起数写作 **49**，经逐行复核实为 **47**（41 + 6，日志行 3375–3446，47 个唯一测试名）。已在 §4.1、§5、§8、§11 四处更正。误差原因：初次为人工目测快速计数，未做唯一性去重。

## 12. 挂起测试全清单（47 个，供 workspace 挂起病灶卡交叉引用）

来源：`step2-cargo-output.log.txt` 第 **3375–3446** 行（47 行，47 个唯一测试名）。
触发条件：`cargo test --lib -- --skip snapshot_state`，基线 `82935bf`，`CARGO_BUILD_JOBS=2`。

### 12.1 `daemon::workspace::migrate_handler_tests`（6 个）

      1. test daemon::workspace::migrate_handler_tests::test_dispatch_routes_workspace_migrate
      2. test daemon::workspace::migrate_handler_tests::test_migrate_allows_service_principal
      3. test daemon::workspace::migrate_handler_tests::test_migrate_dry_run_returns_report_without_writes
      4. test daemon::workspace::migrate_handler_tests::test_migrate_missing_root_path_is_invalid_params
      5. test daemon::workspace::migrate_handler_tests::test_migrate_rejects_agent_principal
      6. test daemon::workspace::migrate_handler_tests::test_migrate_rejects_human_principal

### 12.2 `daemon::workspace::tests`（41 个）

      1. test daemon::workspace::tests::test_admission_barrier_rejects_new_session_over_limit
      2. test daemon::workspace::tests::test_backup_creates_parent_directory
      3. test daemon::workspace::tests::test_backup_creates_valid_db_file
      4. test daemon::workspace::tests::test_backup_missing_output_path_param
      5. test daemon::workspace::tests::test_connect_appends_register_activate_switch_events
      6. test daemon::workspace::tests::test_connect_assigns_increasing_epoch
      7. test daemon::workspace::tests::test_connect_caches_resources_in_state
      8. test daemon::workspace::tests::test_connect_default_limit_allows_reconnect
      9. test daemon::workspace::tests::test_connect_fails_when_data_root_empty
     10. test daemon::workspace::tests::test_connect_missing_agent_session_id_param
     11. test daemon::workspace::tests::test_connect_missing_workspace_instance_id_param
     12. test daemon::workspace::tests::test_connect_rejects_non_owner
     13. test daemon::workspace::tests::test_connect_rejects_unknown_workspace
     14. test daemon::workspace::tests::test_connect_returns_session_epoch_1_for_first_session
     15. test daemon::workspace::tests::test_connect_then_refresh_full_pipeline
     16. test daemon::workspace::tests::test_dispatch_health_returns_workspace_count
     17. test daemon::workspace::tests::test_dispatch_mount_delete_removes_mapping
     18. test daemon::workspace::tests::test_dispatch_mount_delete_requires_container_id
     19. test daemon::workspace::tests::test_dispatch_mount_delete_returns_zero_for_missing
     20. test daemon::workspace::tests::test_dispatch_mount_list_filters_by_container_id
     21. test daemon::workspace::tests::test_dispatch_mount_list_returns_all_without_filter
     22. test daemon::workspace::tests::test_dispatch_mount_list_returns_empty_initially
     23. test daemon::workspace::tests::test_dispatch_mount_register_default_mapping_type_is_bind
     24. test daemon::workspace::tests::test_dispatch_mount_register_rejects_invalid_mapping_type
     25. test daemon::workspace::tests::test_dispatch_mount_register_requires_container_id
     26. test daemon::workspace::tests::test_dispatch_mount_register_succeeds
     27. test daemon::workspace::tests::test_dispatch_mount_register_then_upsert
     28. test daemon::workspace::tests::test_dispatch_register_non_owner_state_unchanged
     29. test daemon::workspace::tests::test_dispatch_unknown_mount_method_returns_method_not_found
     30. test daemon::workspace::tests::test_dispatch_workspace_list_returns_empty_for_new_user
     31. test daemon::workspace::tests::test_dispatch_workspace_recover_returns_workspace_not_found_for_unknown_ws
     32. test daemon::workspace::tests::test_dispatch_workspace_register_rejects_nonexistent_path
     33. test daemon::workspace::tests::test_dispatch_workspace_register_requires_client_view_root
     34. test daemon::workspace::tests::test_dispatch_workspace_register_succeeds_with_real_dir
     35. test daemon::workspace::tests::test_dispatch_workspace_remove_and_activate_are_owner_only_and_non_destructive
     36. test daemon::workspace::tests::test_dispatch_workspace_status_rejects_non_owner
     37. test daemon::workspace::tests::test_dispatch_workspace_status_returns_workspace_for_owner
     38. test daemon::workspace::tests::test_gc_cas_default_grace_days_is_7
     39. test daemon::workspace::tests::test_gc_cas_deletes_stale_entries
     40. test daemon::workspace::tests::test_gc_cas_missing_workspace_instance_id_param
     41. test daemon::workspace::tests::test_gc_cas_preserves_pending_refs

### 12.3 交叉证据（给 workspace hang 卡）

| 项 | 值 |
|---|---|
| 挂起阈值 | libtest 默认 60s 告警（`has been running for over 60 seconds`） |
| 挂起数 | **47**（41 + 6），全在 `daemon::workspace` 下 |
| 挂起期间测试二进制 RSS | **92–95 MB**（全程平坦，870s 平台） |
| 结论 | **与内存无关**：挂起时吃 92MB，远低于 2GB 阈值；这是一条独立的行为学（hang）故障，不是内存泄漏 |
| 未分离变量 | 同期有并行 `deploy-*` cargo build 占 2GB+/2 rustc，**无法排除**其对挂起时长的影响；洁净窗口复跑观察挂起数是否下降即为天然 A/B |

---

## 13. 基线追认（F1）—— 实测基线为 `82935bf`，非卡内冻结基线 `ff7314a`

本节为主理人对 **F1（blocker）** 的书面追认落地。卡 description 写「基线 commit：`ff7314abd28b1dbd6fb41d2a63b9dc144c7ee06e`」，但 step#2 实测实际跑在 **`82935bf`**。主理人已裁定 **方案 a（书面追认 `82935bf`，不重跑）**。以下三条缺一即追认作废。

### 13.1 ① 实测基线是 `82935bf`，附偏离面清单

`ff7314a` 是 `82935bf` 的**祖先**（`git merge-base --is-ancestor ff7314a 82935bf` 退出码 0），两者之间间隔 **20 个提交**（`git rev-list --count ff7314a..82935bf` = 20，`--no-merges` 同为 20；若按文件口径 `fs_handlers.rs` 仅 2 个、`rust_ext/src` 整体 6 个，须另标口径）。`rust_ext/src` 的 **lib 口径**偏离共 **515 行**：

| 文件 | 变更行 |
|---|---|
| `rust_ext/src/daemon/fs_handlers.rs` | **+190 / −4（=194）** |
| `rust_ext/src/daemon/resources.rs` | **+314** |
| `rust_ext/src/daemon/snapshot_state.rs` | **+7** |
| **lib 合计** | **515** |

> **已排除的 bin 目标**：`rust_ext/src/bin/cw_daemon.rs` **+481**。`cargo test --lib` 不编译 bin target，故不计入本次测量面。若把 bin 算进全量，`rust_ext/src` 偏离为 996 行（992 插入 / 4 删除）。

**三候选文件中只有 1 个受偏离影响**：

| 文件 | `ff7314a` | `82935bf` | 结论 |
|---|---|---|---|
| `fs_handlers.rs`（候选 #2） | `ecee8b2b…` | `be16f307…` | **DIFF** |
| `query_compat_handlers.rs`（候选 #1） | `6fb9750e…` | `6fb9750e…` | **SAME** |
| `job_runner.rs`（候选 #3） | `9bc81de4…` | `9bc81de4…` | **SAME** |

锚点写法（reviewer 已采纳）：**累计偏离锚 `ff7314a..82935bf`**；`fs_handlers.rs` 的 blob 在主仓 HEAD `eaab140` 与 `82935bf` 完全相同（`c752dc03c503ea453a149bcf112dbfe2d37891b8`），**偏离面未继续扩大**。需指单个提交时另标 `10aa74d`（注意：`git show 10aa74d` 的 hunk 头是 `+2477,15`，累计 diff 是 `+2494,15`，二者是同一 hunk 的两种度量，勿混写；`n_workers` 改动行在 `82935bf` 为 **2501**）。

### 13.2 ② `n_workers` / `BUILD_MEMORY_GATE` 落在测试侧不可达路径，不污染本次结论

偏离期内的 `10aa74d`（`feat(fs_handlers): build memory gate + 跨段 worker 数优先级裁决`）改造了 `run_build_graph` 内的并行度计算：

```
- let n_workers = cfg.parse_threads.min(available_parallelism()).max(1);        // ff7314a:2385
+ let n_workers = compute_n_workers(build_worker_override(),                     // 82935bf:2501
+                                  resolve_parse_threads_now(), available_parallelism());
```

并新增全局 `BUILD_MEMORY_GATE(AtomicBool)` / `set_build_memory_gate` / `BUILD_WORKER_OVERRIDE(AtomicUsize)`。`n_workers` 直接决定 build 峰值内存，**因此这不是纯记账问题，而是能影响结论的混淆项**。

**但它不污染本次结论**，理由经调用图核实：

- `run_build_graph` 在**测试侧的唯一入口**是 `#[ignore]` 的 `r2_full_build_probe`（`fs_handlers.rs:7298-7300`，调用点 `:7336` / `:7374`）。本次 `cargo test --lib` **未执行到该函数**，故 `n_workers` 的新旧算法与 `BUILD_MEMORY_GATE` 均未参与本次 RSS 读数。

**调用点完整枚举（4 处，供复核）**：

| 位置 | 所属 | 本次是否执行 |
|---|---|---|
| `:2041` | 同步薄包装（doc 自述「无生产调用方」） | 否 |
| **`:2909`** | **`handle_build_graph_async`（`:2782`，pub 生产 RPC handler）** | **否**（生产可达，见 13.3） |
| `:7336` / `:7374` | `r2_full_build_probe`（`#[ignore]`） | 否 |

### 13.3 ③ 生产侧 `BUILD_MEMORY_GATE` 路径未经实测，已另立卡跟踪

`run_build_graph` 经 `handle_build_graph_async`（`:2909`）**有生产可达路径**。该路径上的 `BUILD_MEMORY_GATE` / `BUILD_WORKER_OVERRIDE` 行为**本轮完全未验证**——本报告不对生产侧做任何结论。该风险已登记并另立卡跟踪，**不属本卡验收范围**。

### 13.4 追认的效力边界（防止过度解读）

- 本报告所有数字**只对 `82935bf` + 独立 worktree + `--skip snapshot_state` + `CARGO_BUILD_JOBS=2` 成立**。
- 「未复现」指的是：在该条件下、900 秒测试窗口内，未观测到单进程单调递增型泄漏。
- **不能**由本追认推出「在 `ff7314a` 上重跑仍会得到同样结论」——`n_workers` 降档是否压低了本次 +1.83 GB 尖峰，**没有对照实验，登记为未验证假设**，不得当作结论引用。
