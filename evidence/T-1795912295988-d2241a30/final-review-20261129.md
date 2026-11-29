# T-1795912295988-d2241a30 终审证据（blind first pass）

- **终审人**: agent-id=session-id=agent-instance-id=`reviewer-daemonlive-f1` / model-id=`Sage-S2.1-Flash` / role=`reviewer`（五元组全新，与全部 executor 严格隔离）
- **终审时间**: 2026-11-29 12:30–12:50 +0800
- **终审对象**: daemon-liveness 卡全量交付，commit 时序 `53fd4cd`（planner 工件）→ `39b34f3`（step#0 audit）→ `eecd04d`（step#1 instrument）→ `019c5c6`（step#2 fix）→ `c3d1fc7`（step#3 test）→ `db30482`（收尾测试修复）→ `eaab140`（收尾 §10 + 偏差登记）
- **契约源**: `.design/daemon-liveness/contracts.md` C1–C5 + `.design/daemon-liveness/ac-map.md` + `.design/daemon-liveness/task-map.md` §2/§5
- **原则**: 不采信 executor 自报；代码逐行读、测试独立复跑、E2 结果 JSON 逐字段回溯、现场只读实查。

---

## 1. 契约符合性（C1–C5 逐条）

| 契约 | 核查方式 | 结果 |
|---|---|---|
| **C1** `_record_degrade_event`：JSONL 追加 `{ts,pid,winerror,downgraded,cmd,...}`，写失败不阻断 spawn，cmd 不含敏感 env 值 | 读 `server/daemon_autostart.py:94-118`（实现）+ `tests/test_host_process_registry.py:786-867`（断言字段齐备）+ `tests/test_daemon_autostart_windows.py:133-163` | **PASS**。实现含 ts/pid/winerror/downgraded/cmd + 扩展 `via` 字段（契约允许实现者扩展语义等价字段）；OSError 捕获记 logger 不阻断（:117-118）；cmd 仅含命令行不含 env。生产实证：`runtime/degrade-events.jsonl` 5 条真实事件落盘（§10.3），父进程退出后可读 |
| **C1 附带**：spawn stderr 不再裸 DEVNULL → runtime 持久日志 | 读 `:121-133`（`_open_spawn_log`，失败退回 DEVNULL）+ `:157-165`（stdout/stderr 接持久句柄）+ `test_spawn_stderr_redirected_to_persistent_log` | **PASS**。生产实证 `daemon-stderr.log` 捕获完整启动序列（§10.4） |
| **C2** `_spawn_via_broker_win32`：首选 WMI Win32_Process.Create、备选 schtasks、双失败抛结构化 OSError、**绝不回落无 breakaway Popen** | 读 `:487-505`（broker 编排）+ `:424-484`（WMI/schtasks 实现）+ `:394-401`（_BrokerProcess Popen 兼容形状）+ 单测 `test_broker_wmi_success_returns_popen_like` / `test_broker_falls_back_to_schtasks_when_wmi_fails` / `test_broker_both_unavailable_raises_structured`（断言 `popen_calls == []`） | **PASS**。fail-closed 语义由测试锁定（中介全失败时零 Popen 调用）；E2(b) 活体验证 WMI 全链 3/3（`spawn.method=wmi`、`daemon_in_host_job=0`） |
| **C3** `_popen_detached_win32` 语义：5→中介 fail-closed / 801→保留降级 + C1 落盘 / 其他 OSError 原样抛 / breakaway 成功路径不变 | 读 `:136-204` 逐行 + 单测 `test_winerror_5_goes_to_broker_never_degrade`（断言 `len(popen_calls)==1` 且带 BREAKAWAY 位 + broker 调用 1 次）、`test_winerror_5_broker_unavailable_fails_closed`、`test_winerror_801_degrade_compat_with_event`（两次 Popen、第二次无 breakaway 位、事件 downgraded=True）、`test_spawn_breakaway_job_flags_and_fallback` (c) winerror=2 原样抛 | **PASS**。四分支语义与契约逐条对应；breakaway 成功路径 flags 字节级不变（`with_breakaway` 常量未动）。一处代码可读性小瑕疵见 F-3 |
| **C4** `reconcile_stale` 死亡口径：回填 stale 时追加 `died_detected_at` + `lifetime_seconds`（start_time 缺失/非法置 null），只增字段 | 读 `server/host_process_registry.py:323-356` + `test_reconcile_stale_records_death_metrics` / `test_reconcile_stale_lifetime_null_when_start_time_missing` | **PASS**。生产实证：33172 条目 `died_detected_at=1795923700.4 / lifetime_seconds=15262.4`（§10.1），终审实测 registry 中 13028/25416 均已带死亡口径字段 |
| **C5** `Start-DaemonDetached`：winerror=5 走同款 WMI 中介（失败显式抛，不静默）、`$LogPath` 真正接线（可继承句柄 + STARTF_USESTDHANDLES） | 读 `scripts/refresh_shared_runtime.ps1:467-551` + `Start-DaemonViaWmiBroker:557-590` + 静态断言 `test_refresh_script_broker_and_logpath_wiring`（断言 `$err -eq 5` 分支、WMI broker 函数、`$logHandle`/`STARTF_USESTDHANDLES`/hStdOutput/hStdError/CreateFile、fail-closed） | **PASS**。LogPath 打不开不阻断（退回无重定向）；801 降级保留；5 → WMI 中介；其余 throw。AC-02-3 的「临时 endpoint 干跑」按契约可 N/A 留证——本卡以静态断言 + 语法校验（PARSE OK）交付，干跑未做（部署线未执行），如实记录 |

**AC 对照小结**（终审范围清单）：AC-01-1 ✓ / AC-01-3 ✓ / AC-01-4 ✓（E3 + §10 registry diff 互证）/ AC-02-1 ✓ / AC-02-2 ✓（E2(b) 3/3 存活 ≥300s + health + 不在 job）/ AC-02-3 ✓（静态断言；干跑 N/A 留证）/ AC-02-4 ✓（801/breakaway/非 job 三场景绿 + 全套件 82 passed 1 skipped）/ AC-03-2 ✓（E2 三场景×3 轮）/ AC-03-3 PARTIAL（§9，符合 task-map §5 续观察约定）/ AC-03-4 ✓。**AC-01-2 未纳入本卡终审清单（task-map §2 各 step 均未承载），其 last-gasp panic hook 部分未实现——见 F-1。**

---

## 2. 测试独立复跑

独立执行（`C:/Python314/python.exe -m pytest`，2026-11-29 12:31）：

```
pytest tests/test_daemon_autostart.py tests/test_daemon_autostart_windows.py tests/test_host_process_registry.py tests/test_daemon_mutex.py -q
→ 83 项：82 passed, 1 skipped（进度条 72+11，1 个 s）
```

与预期「82 passed 1 skipped」一致。skip 为既有平台条件跳过。

**断言质量抽查**（非形式断言，均为真实 wire 断言）：

- `test_winerror_5_goes_to_broker_never_degrade`：记录 Popen 实际调用次数与 creationflags 位（断言恰 1 次且带 `CREATE_BREAKAWAY_FROM_JOB`）+ broker 调用参数整体相等——若实现回退降级重试，`len(popen_calls)==1` 即红。
- `test_broker_both_unavailable_raises_structured`：断言错误消息同时含 wmi/schtasks 两级错误 + `popen_calls == []`——锁定「绝不回落 Popen」。
- `test_winerror_801_degrade_compat_with_event`：断言两次 Popen 的 flags 位差异 + 读回 JSONL 断言 `winerror==801 / downgraded is True`。
- `test_degrade_event_jsonl_persisted_on_fallback`：断言 5/801 两事件字段齐备（ts/pid/winerror/downgraded/cmd）+ via 语义。
- `test_reconcile_stale_records_death_metrics`：died_detected_at 落窗口内、lifetime 正数、既有字段不变。
- `test_refresh_script_broker_and_logpath_wiring`：对 PS1 源码的静态断言（utf-8-sig 读取），覆盖 C5 全部接线点。

---

## 3. E2 结果有效性核验

不重跑 E2（45 分钟），以结果 JSON + 全量输出日志 + 实验壳代码三方交叉核验。

**结果数据**（`payloads/e2-results.json`，schema `cw.e2.daemon-lifecycle.v1`，3 组 × 3 轮逐字段回溯）：

| 组 | 轮次判定 | daemon_in_host_job | 关键原始字段 | AC 映射 |
|---|---|---|---|---|
| legacy-degrade | **died 3/3**（died_at 4.2/4.1/4.1s） | **1** | first_winerror=5 → downgraded=true → alive_after_host_exit=false | H1 端到端闭合（可证伪预测未触发） |
| broker | **survived 3/3** | **0** | spawn.method=wmi、alive_after_host_exit=true、final_health_ok=true、300s 窗全程 | AC-02-2 / AC-03-2 |
| breakaway-ok | **survived 3/3** | **0** | queried_limit_flags=0x2800、存活 | AC-02-4 对照 |

**实验隔离核验**（读 `tests/test_daemon_liveness_experiment.py` 全文）：

- 三重隔离落地：每轮 `tempfile.mkdtemp` → host_env 与 daemon env 均注入 `USERPROFILE=<tmp>` + `CW_DAEMON_TASK_DB=<tmp>/task.db`；`--http-bind 127.0.0.1:6399`（BIND 常量硬编码）；daemon manifest/PKI/DB/日志全落 tmp。
- 6374 零写操作：仅 `shared_daemon_health_snapshot()` 前后各一次只读 `GET /health` 留痕；结果 JSON 中 before/after pid 均 33172（10:53:55 → 11:26:04），未受扰。
- 清理：`kill_tree` 仅实验 pid（taskkill /T /F）+ 死亡 10s 复核 + tmp 删除重试；9 轮 cleanup 字段全 true（killed/confirmed_dead/tmp_removed）。
- 全量输出日志 `step3-e2-full-output.txt` 与结果 JSON 逐轮一致（9 行 verdict 行 + summary 三组 match=true + 前后留痕）。

**结论**：E2 结果真实、隔离合规、清理彻底，三场景×3 轮与 AC 映射成立。

---

## 4. 三处白名单偏差独立裁定

读 `evidence/T-1795912295988-d2241a30/whitelist-deviations.md` + 对应 diff。裁定标准：①是否属修复被迫/证据保全而非扩卡；②是否显式声明；③是否有生产代码风险。

| # | 文件 | 独立裁定 | 理由 |
|---|---|---|---|
| 1 | `tests/test_host_process_registry.py`（step#2 `019c5c6`，并集内、单步白名单外） | **接受** | C3 语义变更（5→中介）使 step#1 的 F6 用例（断言 5→降级）**必红**——属修复的必然连带对齐，非扩卡；改动为最小对齐（5 断言改走 broker、801 保留降级断言，`step2-fix-evidence.md` §测试-registry 显式声明）；纯测试零生产风险。AC-02-4 要求套件全绿，此对齐是契约要求 |
| 2 | `.design/daemon-liveness/payloads/e2-results.json`（step#3 `c3d1fc7`，并集外） | **接受** | 实验壳 `RESULTS_PATH` 硬编码落盘路径，是 §8 引用数据的**原始证据**（AC 验收原则要求机器可复现证据）——属证据保全而非扩卡；纯 JSON 数据零代码风险；已在偏差登记显式声明。建议后续卡模板把 payloads 结果文件纳入 step 白名单 |
| 3 | `tests/test_daemon_autostart.py`（收尾 `db30482`，并集外） | **接受** | readiness probe 测试以 1.0s 窗口跑真实 spawn 链，隐含「winerror=5 降级快速成功」假设——修复后 WMI 中介 >1s + 沙箱拦 schtasks → fail-closed → 必失败，属**修复引入的预期行为变化**在该测试上的体现；修法为同文件 6 处既有 mock 先例（:44/:88/:124/:135/:145/:152）1 行解耦，保留原全部断言；流程合规：step3-test-evidence.md 提请裁决 → 主理人复现批准 → 偏差登记；纯测试零生产风险 |

**三处均接受，与主理人裁决一致，无推翻。** 生产代码改动严格限于白名单 3 文件（daemon_autostart.py / host_process_registry.py / refresh_shared_runtime.ps1），逐 commit `git show --stat` 核对无越界。

---

## 5. 24h 观察 PARTIAL 处理核验

对照 task-map §5 约定（「AC-03-3 的 24h 观察可在卡 close 后以补充 evidence 形式续记（卡内先记 PARTIAL + 续观察约定）」）逐项核 `experiment-results.md` §9：

| 约定 | §9 落实 | 判定 |
|---|---|---|
| 卡内记 PARTIAL | §9 标题即「PARTIAL（观察窗未起算）」+ 原因（修复未部署，refresh 部署线未执行） | ✓ |
| 起算点 | 修复随 refresh_shared_runtime.ps1 部署上线、daemon 以新代码重启之日起算 24h | ✓ |
| 判定口径 | registry daemon 条目无新增 + pid 33172 或其后继持续存活 + 跨 ≥3 worker 会话更替 + 中位寿命 > 单 worker 会话时长 | ✓ |
| 采集方式 | E3 口径（pid+start_time 双键，is_process_alive 同源），30s 采样 JSONL + registry 前后快照，只读零干扰 | ✓ |
| 记录位置 | 补充 evidence 追加 §9 或 evidence 目录续观察文件 | ✓ |

**PASS（按约定处理合规）。** 终审时点现场实测（只读）：25416 已于 12:44:42 死亡（C4 落账 lifetime=3733.1s），30608 同秒自动拉起、manifest 现判不存活——死亡→自动重启链条持续在走，恰好印证 §9「修复未正式部署、24h 观察未起算」的判断与续观察的必要性（见 F-2）。

---

## 6. 红线合规

| 项 | 核验 | 结果 |
|---|---|---|
| 共享 daemon 只读 | 本终审全程仅 3 次只读操作：`cw daemon health` ×2（首次 TLS 握手超时、次次报 manifest PID 30608 不存活）+ registry/degrade-events.jsonl 只读读取。未重启、未杀、未写 manifest/registry/DB | ✓ |
| 无 task.apply/close/supersede | 终审仅调用 task show / governance-projection（只读）；git 历史无越权提交 | ✓ |
| 生产代码白名单 | 7 commit 逐个 `git show --stat`：生产代码仅 `server/daemon_autostart.py`、`server/host_process_registry.py`、`scripts/refresh_shared_runtime.ps1` 3 文件；测试 4 文件均在白名单+已登记偏差内 | ✓ |
| payloads 审计产物未动 | `e1b-results-reviewer-repro.json`（r1 reviewer 复跑件）、`e1b-results-executor-original.json`（原始备份）未出现在任何 commit | ✓ |
| 卡状态 | `cw task show`：status=review，Progress 9/9 done，等待终审 | ✓ |

---

## 7. C-1 防线确认

本卡改动面为 `server/daemon_autostart.py`（spawn/中介/事件层）、`server/host_process_registry.py`（registry 死亡口径）、`scripts/refresh_shared_runtime.ps1`（部署脚本）——纯 Python/PowerShell 进程管理层，**无任何 MCP `_route` params 形状变更**（两文件 grep `_route` 零命中；未触碰 MCP 工具壳、wire schema、RPC params）。**C-1 防线：无覆盖**（无孪生件申报义务）。

---

## 8. H2/H3 排除充分性评估（背景项，独立评估）

- **H1**：已闭合到真实 daemon 端到端（E2(a) 3/3 复现「5→降级→留 job→4.1s 连坐」，与 E1b 哑进程层、生产失败 JSON 三方一致）。充分。
- **H3（daemon panic）**：§10.4 stderr 日志完整捕获 33172 启动序列且死亡时无 panic 迹象；stderr 持久落盘已上线（Python/PS 两侧），后续死亡有据可查。**基本充分，但缺结构化 last-gasp（见 F-1）**。
- **H2（宿主按树显式杀）**：E2 证明 job 连坐足以解释死亡且被中介根除；§10 现场 33172 死亡无 panic、stderr 完整，与连坐时序吻合。H2 作为叠加因素的彻底排除仍需 24h 观察数据（退出码/killer 证据），如实保留为 open——不阻断本卡（H1 根治已由 E2(b) 3/3 证明）。

---

## 9. Findings

**F-1（中，不阻断 verdict）AC-01-2 last-gasp panic hook 未实现且未见显式声明。**
ac-map 将 AC-01-2（daemon 退出前写 last-gasp 记录）标为「必过」，symbol-anchor E12 将 rust_ext last-gasp panic hook 列入改动面；但 7 个 commit 无任何 rust_ext 改动，全仓 grep `last-gasp` 仅设计文档命中、代码零实现。已落地的是其另一半（stderr 持久重定向，Python + PS 两侧，生产已生效）。同时 task-map §2 各 step 的 AC 承载均未列 AC-01-2——属规划层映射缺口。§8.3#4「last-gasp/退出码数据（已落地）」表述过宽（实为 stderr 落盘）。**建议**：AC-01-2 记 PARTIAL，补 Rust panic hook 或由主理人显式改写该 AC 口径；H3 排除现依 §10.4 stderr 证据，方向有效但非结构化。

**F-2（观察，转 24h 观察）修复后生产 daemon 仍在更替，死亡路径需在续观察中归因。**
终审实测：25416 死于 12:44:42（lifetime 3733s）、30608 同秒拉起后 manifest 判死；其前 13028 仅活 49s。E1c P2 已证「breakaway 成功仍留外层 job」——若生产 spawn 走的是 breakaway 成功路径（job 有 BREAKAWAY_OK）而非 5→broker，连坐风险仍在。不否定 E2 结论（broker 路径 daemon_in_host_job=0 已证），但 24h 续观察应记录每次死亡的 spawn 路径（degrade-events via 字段）与 job 归属，否则无法归因。当前现象与 §9「修复未正式部署」判断自洽。

**F-3（低）`_WIN32_BREAKAWAY_FALLBACK_ERRORS` 仍含 5。**
`daemon_autostart.py:75` 集合定义为 `{5, 801}`，但 5 已被前置分支拦截、该集合实际只服务 801。语义正确，可读性差、易误读为「5 仍降级」。建议后续小改为 `{801}` 或加注释（不阻断）。

**F-4（低）WMI 中介 cmd 包装的多层引号边界未穷举。**
`cmd.exe /c "... >> log"` 的引号组合在本机路径（含空格）已由 E2 3/3 验证，但含特殊字符（`&`/`^`/中文）路径未穷举。现有 CRT 引用 + base64 注入已覆盖主要注入面（env 过滤换行、spec 不走命令行拼接），风险低，记录备查。

---

## 10. Verdict

## **PASS**

**理由**：
1. 契约 C1–C5 逐条符合（§1），终审清单内 AC 全部 PASS（AC-03-3 按约定 PARTIAL）；
2. 测试独立复跑 82 passed 1 skipped，断言为真实 wire 断言（§2）；
3. E2 三场景×3 轮结果真实有效、隔离合规、清理彻底，H1 端到端闭合 + 修复有效（§3）；
4. 三处白名单偏差独立裁定均接受（§4）；24h PARTIAL 处理符合 task-map §5（§5）；红线合规（§6）；C-1 无覆盖（§7）；
5. Findings 4 项均不阻断（F-1 为规划层映射缺口，建议 AC-01-2 记 PARTIAL 续办；F-2 转 24h 观察；F-3/F-4 低风险备查）。

**落账**：lease（reviewer）→ verdict.submit（v1 枚举 phase=blind_first_pass / overall=pass）→ handoff（本文件 sha256）→ lease release。
