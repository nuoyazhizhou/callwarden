# HOTFIX 全卡验收证据：部署脚本停 daemon 止血（deploy-stop-hotfix）

- 任务：T-1796049599272-3ba58568（5 步 HOTFIX 卡）
- 交付卡：CWALM-DISP-20261201-HOTFIX-01（step#0-#2 fix）+ CWALM-DISP-20261201-HOTFIX-02（step#3-#4 test）
- 执行：callwarden-alm-executor / callwarden-alm-executor-inst / sess_3417aa15-520f-4825-8c36-f42d51f033b3 / workbuddy / implementer
- 日期：2026-12-01

---

## 1. 基线记录（开工 HEAD 实测）

- 开工实测 worktree HEAD = **38d5601**（`git rev-parse HEAD`，工作区干净）；任务卡引用基线 HEAD 472f856 与行号（:345-359/:360-378/:385-426/:747/:755）**已漂移**，全部行号以实读为准：
  - Stop-Owned 原 :345-358 → 实测 :345（fix 后 :349-395）
  - Get-AllDaemons :360-377 → 语义未动
  - Ensure-DaemonSingleInstance :385-425 → 语义未动
  - 回滚 :747/:755 → 实测 :839 区域（fix 后自动继承优雅停止）
- 唯一生产文件 scripts/refresh_shared_runtime.ps1 终态 979 行，PS Parser::ParseFile PARSE_OK errors=0（每步自验）。

## 2. 三步改动摘要（commit / 符号 / 设计点）

| Step | Commit | 台账 | 符号 | 设计点 |
|---|---|---|---|---|
| #0 fix | `5ddac7f` | `28bb17a` | Stop-Owned（+新增 Test-DaemonEndpointAlive、Invoke-DaemonShutdownRpc、$script:DaemonStopLog） | 健康且 Endpoint pid 归属确认的 daemon 先走 daemon.shutdown 等价 RPC；E1 拒绝 / E2 超时回退既有 Stop-Process（10s→Force 保留）；mechanism（shutdown_rpc/stop_process/force + detail）台账入 evidence JSON（$result.daemon_stops） |
| #1 fix | `c48fc38` | `867bc7c` | param + try 首段预检 | -MaintenanceWindow/-MaintenanceReason；健康 daemon 存在且未授权 → MAINTENANCE_WINDOW_REQUIRED 非零退出（先于构建/替换/停止）；maintenance{authorized,reason,task_id,started_at,ended_at} 入 evidence；E3 僵尸不要求授权 |
| #2 fix | `c028a68` | `66c3d7c` | Atomic-Json 模式（新增 Write-MaintenanceNotice） | maintenance.json（~/.callwarden/runtime/maintenance.json）原子写：同目录临时文件+rename + 写后回读校验 task_id；E5 写失败 fail-closed 中止（未停 daemon）；E6 finally 标记 ended_at 后删除（删除失败保留标记版、不吞原始错误） |
| #3 test | `7c1b9ae` | `b4c8d5a` | tests/test_refresh_shared_runtime_maintenance.py（new，258 行 15 断言函数） | 静态/解析级验收（绝不执行脚本、不触 daemon/registry） |
| #4 test | 本文件 | （本步台账） | docs/evidence/deploy-stop-hotfix-acceptance.md | 全卡证据 |

### 三项设计决策声明（Executor 自列，随实现登记）

1. **不用 `cw daemon stop`**：其 CLI 在 daemon.shutdown 被拒（含 allow_remote）时内部 `taskkill /F` 硬停（cli/daemon_commands.py:540-555 实证），会抢走脚本层"10s → -Force"分级语义——改用任务卡授权的"等价 RPC"路径（Python inline 经 HttpDaemonRpcClient 直发 daemon.shutdown），E1 回退决策留在脚本层记录。
2. **-MaintenanceWindow 必须搭配 -MaintenanceReason**（缺则最早期 throw，位于 try 之前）：卡片未明说，按"授权可追溯"补 fail-closed。
3. **authorized 而无健康 daemon 时也写 maintenance.json**（首启竞态下本运行维护窗口事实成立），写失败同样 E5 中止——比卡片字面略严，安全一致。

## 3. 自验证据汇总（step#0-#2）

- 每步 PowerShell AST `Parser::ParseFile` PARSE_OK errors=0；终态全文 979 行 PARSE_OK。
- step#0：4 个 Stop-Owned 调用点核对（Ensure-DaemonSingleInstance :447/:451 语义未改、RestartMcp :748、回滚 :839）；只读 `HttpDaemonRpcClient().health()` 实证 RPC client 可用（pid=43568）；E1/E2/E4 逻辑走查。
- step#1：AST 参数清单核对（8 既有 + 2 新增）；拒绝路径走查（无回滚状态、非零退出、拒绝可审计入 evidence）。
- step#2：函数/模式核对（E5 双出口、schema、-ErrorAction Stop 的 Move-Item、ended_at、StrictMode 旗标）；**ATOMIC_JSON_UNCHANGED_OK**（Atomic-Json 本体无 -ErrorAction Stop，AST 核对）。

## 4. step#3 测试结果

命令原文（runner 内 pytest.main 等价 CLI；runner 与 junction bootstrap 留临时目录 `cw_exec_wt_8ff34791/`，不入库）：

```
python C:/Users/wanpi/AppData/Local/Temp/cw_exec_wt_8ff34791/run_hotfix_step3.py
# 内部等价：
# pytest tests/test_refresh_shared_runtime_maintenance.py
#        tests/test_daemon_autostart_windows.py
#        tests/test_refresh_shared_runtime_task_id.py
#        -v --tb=short -p no:cacheprovider --import-mode=importlib
```

bootstrap：junction `cw_exec_wt_8ff34791/callwarden` → worktree master-8ff34791；移除 editable path_hooks（`__editable___callwarden_0_2_0_finder`，探测 `__self__.__module__`）；`--import-mode=importlib` 规避根 conftest 在飞导入期被 rebind 清 sys.modules 的 KeyError。callwarden origin 实证解析到 junction 副本。

结果：**74 passed / 0 failed / 0 skipped**（PYTEST_RC=0；新文件 15 + 回归 test_daemon_autostart_windows.py 57 + test_refresh_shared_runtime_task_id.py 2）。

首轮 3 failed 如实记录：均为**测试断言自身缺陷**（①`Stop-Owned $_` 文本首命中是 Ensure-DaemonSingleInstance 函数定义体而非主流程调用点；②`finally {` 全局计数误含各 helper 函数自有 finally；③"daemon stop" 命中实现说明注释文字），修正断言以匹配其文档化意图后全绿——断言对象语义未变，非凑绿改断言；生产脚本零缺陷零改动。

### 逐覆盖点对照表（5 重点 + E1-E6）

| 覆盖点 | 测试函数（tests/test_refresh_shared_runtime_maintenance.py） | 结果 |
|---|---|---|
| 1-E1 拒绝回退+记录 | test_e1_shutdown_rejection_falls_back_with_recorded_detail | passed |
| 2-E2 受理等待/超时回退 | test_e2_shutdown_accepted_wait_then_timeout_fallback | passed |
| 3-E3 健康判定=探活+归属 | test_e3_precheck_healthy_means_endpoint_alive_not_mere_process | passed |
| 3-预检 fail-closed 先于构建 | test_e3_unauthorized_with_healthy_daemon_fails_closed_before_build | passed |
| 3-窗口缺 reason 最早期 throw | test_maintenance_window_requires_reason_earliest_guard | passed |
| 4-E5 写失败 fail-closed | test_e5_notice_write_failure_fails_closed | passed |
| 4-通告先于构建/停止 | test_e5_notice_written_before_any_stop_or_build | passed |
| 4-E6 finally 标记后删除不吞错 | test_e6_finally_marks_ended_at_then_deletes_without_masking | passed |
| 5-Atomic-Json 本体不变 | test_atomic_json_body_unchanged_no_erroraction_stop | passed |
| 5-pid 归属防错杀 | test_endpoint_pid_ownership_guard_prevents_wrong_kill | passed |
| 5-不经 cw daemon stop（决策①） | test_no_cw_daemon_stop_invocation_design_decision_1 | passed |
| 排除项-全量枚举不变 | test_get_all_daemons_enumeration_semantics_unchanged | passed |
| 排除项-reuse/start 不变 | test_single_instance_reuse_start_decision_unchanged | passed |
| E4 回滚同走优雅停 | test_e4_rollback_paths_route_through_graceful_stop_owned | passed |
| 通告 schema/载荷 | test_maintenance_notice_schema_and_payload | passed |

## 5. 任务卡异常场景 E1-E6 → 实现位置 → 测试覆盖状态

| 场景 | 实现位置（脚本，终态行号区） | 覆盖状态 |
|---|---|---|
| E1 shutdown 被拒（allow_remote）→ 回退 Stop-Process 并记录 | Stop-Owned else 分支（detail="shutdown_rejected: …"）+ 回退段保留 10s→Force | 静态覆盖（test_e1_…）；**运行时行为未测**（禁令：不真停 daemon） |
| E2 受理后 RPC 不可达但 pid 存活 → 等待，超时才强停 | Stop-Owned 受理分支 Wait-Process 20s + shutdown_accepted_then_fallback | 静态覆盖（test_e2_…）；运行时行为未测（同上） |
| E3 不健康但进程存在 → 僵尸不要求授权走 Stop-Owned | 预检健康判定复用 Test-DaemonEndpointAlive（探活+pid 归属） | 静态覆盖（test_e3_…） |
| E4 回滚路径同样优雅停止 | 回滚两分支 Get-AllDaemons \| Stop-Owned（Stop-Owned 内优雅逻辑自动继承） | 静态覆盖（test_e4_…） |
| E5 maintenance.json 写失败 → fail-closed 中止不停 daemon | Write-MaintenanceNotice 双 E5 出口（写失败/校验失败）+ 调用点先于构建/停止 | 静态覆盖（test_e5_… ×2） |
| E6 异常中途退出 → finally 标记 ended_at | finally：evidence ended_at + 文件标记 ended_at 后删除（失败保留标记版、catch 不抛） | 静态覆盖（test_e6_…） |

**运行时行为验证缺口声明**：E1/E2 的真实 RPC 交互、E5 的真实写失败注入、E6 的真实异常路径均属动态行为，任务卡明确"验收期间不得真实执行部署（会中断共享 daemon）；验证用静态解析测试 + -WhatIf 风格的预检分支测试"——故仅静态锁定实现结构与次序；真实部署由用户另行授权后按 §7 说明执行。

## 6. 排除项遵守声明（AST/静态核对记录）

| 排除项 | 核对方式 | 结论 |
|---|---|---|
| Get-AllDaemons 全量枚举语义 | test_get_all_daemons_enumeration_semantics_unchanged（仍 `-Filter "Name='cw-daemon.exe'"`、无 repo/runtime 路径过滤） | 零改动 ✓ |
| Ensure-DaemonSingleInstance reuse/start 判定 | test_single_instance_reuse_start_decision_unchanged（探针复用 / 冗余清理 / Start-DaemonDetached 结构不变） | 零改动 ✓ |
| daemon Rust 代码 | 本卡 commits 触及文件仅 scripts/refresh_shared_runtime.ps1、tests/、docs/evidence/、台账（git diff --stat 每步单文件） | 零改动 ✓ |
| cli/daemon_commands.py stop 语义 | 同上（只调用判定：代码行剥离注释后无 "daemon stop" 调用） | 零改动 ✓ |
| Atomic-Json 本体 | AST 核对 ATOMIC_JSON_UNCHANGED_OK + test_atomic_json_body_unchanged… | 零改动 ✓ |
| 真实执行部署 / git add . / -A / stash / 未跟踪文件 | 每步 `git add -f` 精确单文件；worktree 终态干净 | 遵守 ✓ |

## 6.1 计数订正声明

step#3 的 task report 文本（req-d1713b675086）中"257 行，13 用例"与实际不符：tests/test_refresh_shared_runtime_maintenance.py 实为 **258 行、15 个测试函数**（74 = 15 + autostart 57 + task_id 2）。偏差源于撰写 report 时按首轮收集推断未逐文件复核；测试执行与断言内容不受影响，以本文件计数为准。

## 7. 真实部署未执行声明 + 授权使用说明

**本卡验收期间未真实执行部署、未真停任何 daemon**（禁令遵守；健康探活仅用只读 `daemon ping` / `client.health()`）。

后续真实部署使用说明：本机共享单 daemon（127.0.0.1:6374）上存在其他 worker 在途 RPC/lease 时，需显式授权维护窗口后部署：

```powershell
pwsh scripts/refresh_shared_runtime.ps1 -TaskId T-<真实任务ID> -MaintenanceWindow -MaintenanceReason "<授权原因>"
```

未授权且存在健康 daemon 时脚本将拒绝执行（MAINTENANCE_WINDOW_REQUIRED，不构建、不替换、不停进程）；无运行中 daemon（首次部署/已停机）或仅僵尸/冗余实例（探活不通）时无需授权。授权后脚本会先写 `~/.callwarden/runtime/maintenance.json` 维护通告，再以 daemon.shutdown 优雅排空优先停止健康 daemon（失败才回退 Stop-Process，10s 后 Force），全程 mechanism 台账写入 evidence JSON，结束时自动清理通告文件。
