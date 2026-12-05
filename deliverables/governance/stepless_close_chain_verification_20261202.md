# Stepless Close 链路验证报告（REQ-GOV-STEPLESS-CLOSE）

| 项 | 值 |
| --- | --- |
| 验证日期 | 2026-12-02 |
| 验证会话 | executor-adr-s1 / reviewer-adr-s1 / adjudicator-adr-s1（DeepSeek-V4.1-Flash，session 三分离） |
| runtime 版本 | `20261202-145734-25bc3779d5d4-cbfe0369`（release 构建） |
| 验证时 git HEAD | master `25bc3779d5d47e3a1dc1e2fb06c9923d9bb9e1f8` |
| 修复实现任务 | `T-1796190905326-9cc4683c`（closed/completed） |
| 实战关单对象 | `T-1795665512729-1da61188`（clireg 卡，closed/completed） |
| 本报告归属任务 | `T-1796200396311-678e1cf8` |
| runtime 证据文件 | `C:\Users\wanpi\.callwarden\runtime\evidence\20261202-145734-25bc3779d5d4-cbfe0369.json`（schema `cw.runtime_refresh.v1`，status=passed） |

---

## 1. 背景：缺口根因

0 步骤（stepless）叶任务在治理链路上存在两处确定性死锁，实测受害任务是 clireg 卡
`T-1795665512729-1da61188`——apply 成功后卡在 `applied_pending_close` 无法关单：

| # | 缺口 | 位置 | 表现 |
| --- | --- | --- | --- |
| G1 | close 双 S2 门禁拒绝 0 步骤任务 | `task_loop/lifecycle_lease.rs` write_close（~886-910 行）+ `task_collab_lifecycle_apply.rs:293` | `E_NO_STEPS` 确定性拒绝（裁决回执 `clireg-adjudicator-a1`） |
| G2 | next_action 评估器拒绝 stepless verdict | `task_loop/next_action.rs:1455-1462` `review_verdict_provenance_ok` 终判 `!step_id.trim().is_empty() && step_exists==1` | task-level verdict（step_id 空串）被投影误判 `governance_blocked`，误导派工（R3-N2，评审回执 `clireg-reviewer-r3`） |

上游三卡（`T-1796177372737` / `T-1796180848061` closed、clireg 卡）实测收敛出第五+第四入口缺口，
由 `T-1796190905326-9cc4683c` 修复（已 closed/completed）。

## 2. 修复内容（三提交，均标注 REQ-GOV-STEPLESS-CLOSE）

| 提交 | step | 内容 | 防伪造语义 |
| --- | --- | --- | --- |
| `5ddde92` | step#1 | close 两处 S2 门禁在**事务内** `COUNT(task_steps)==0` 时放行 task-level close；`CloseInput` 无 step_id 入参、不存在伪造 step 引用面；存量旧语义断言适配（`lifecycle_lease_test`、`task_collab_tests_lease`、`tests/test_task_close_gate.py` CLI E2E 改断言放行+closed_at 写入） | stepless 携带非空 step_id → 拒绝；stepful 任务维持步骤完成度门禁**零变化**（pending/failed/blocked 与 unresolved failed 仍拒） |
| `b82b24e` | step#2 | next_action 评估器第四入口 stepless 臂：task_steps 为空的任务放行空 step_id（事务内 COUNT 权威判定，与 `b59cac6` verdict 侧同风格）；修复 lease 释放后 stepless pass verdict 误投影 governance_blocked | stepless 任务携带非空 step_id → `governance_blocked` fail-closed 不回退；新增评估器投影双臂单测 |
| `25bc377` | step#3 | 全链路收口回归 179 行（`task_collab_tests_governance.rs`）：reviewer_pass（task-level verdict step_id=null）→ adjudicator_accepted（task-level handoff）→ task.apply（pass verdict 过 S4 无需豁免）→ task.close 收口臂（**closed_at 真实非零写入**）；复用 `seed_stepless_review_task` 夹具，0 步骤夹具内建 COUNT 断言 | — |

completion-review 零步骤 blocked 门禁（`task_collab_planning.rs`）与本卡无关，保持不变。

## 3. 部署验证（runtime refresh，维护窗口）

**执行**：`scripts/refresh_shared_runtime.ps1 -MaintenanceWindow -MaintenanceReason '部署 stepless close 放行与评估器修复（25bc377）：clireg 卡续跑 close 正式关单'`（TaskId=T-1795665512729-1da61188）

| 环节 | 结果 |
| --- | --- |
| 维护窗口 | 授权 ✓，通告写入 `maintenance.json` → 结束后删除 ✓（14:57:34 – 15:14:26 CST，含 MSVC 构建） |
| 构建 | release 配置，`rust_ext/target/stage-refresh`；三二进制落位 `~\.callwarden\runtime\current\`（cw-daemon.exe / cw.exe / cw-client.exe，sha256 已记录且与 expected 一致） |
| daemon 切换 | 旧 PID 4528 → shutdown RPC（**drain + 退出确认**，E2：RPC 不可达 ≠ 进程退出）→ 新 PID 47452 detached 启动（breakaway from job） |
| 就绪探针 | ping exit 0：status=ok、transport=https、protocol_version=1、task_db_fingerprint 与 authority_id 一致 |
| PyO3 core | `callwarden_core.pyd`（sha256 `afa2d9b7…`）双路径更新 + 备份，python_dependency_mode=python314_direct |
| authority CLI | `cw.exe` lease status exit 0 |
| 回滚 | rollback=false，error=null，status=passed |

MCP 进程（4 个 `cw.py server`）全程未停止，由 IDE supervisor 重连——符合「先构建新 runtime，不停止现有 MCP/daemon」纪律。

## 4. 实战关单验证（生产链路闭环）

**对象**：`T-1795665512729-1da61188`（CLI 启动注册 daemon 权威解析，0 步骤叶任务，卡 `applied_pending_close`）

**关单前客观核实**（AGENTS 规则 7：无步骤任务按证据关单）：

| 核验项 | 结果 |
| --- | --- |
| 修复提交在位 | `747ab9a` / `b663011` fix(cli) + ledger 登记 `2628ab1` / `b463184` |
| 验收复跑 | `cw refresh config.py` 成功 |
| workspace 分裂根治 | `[1193] callwarden [活动]`，1194 保持 archived |
| 子任务 | 0（status-tree 仅自身） |

**close 执行**（2026-12-02 15:17:06 CST）：

- adjudicator-adr-s1 以 reviewer 作用域租约（`L-a34228202ff61d70`，fencing counter=7）调用 `cw task close`
- **一次通过**：applied → closed，closed_at 真实非零写入，结构化身份（agent/session/model/role）入库
- 终态投影：`lifecycle_status=closed`、`workflow_status=completed`、`next_action=finalize`
- 租约即时释放 ✓

至此 25bc377 的完整链路在生产环境验证闭环：
**放行实现（close 双门禁 + 评估器第四入口）→ 单测/回归全绿 → release 部署 → 生产实测关单成功**。

## 5. 踩坑与治理记录

1. **`E_LEASE_TOKEN_MISMATCH`（已知坑重现）**：租约 token「仅此一次返回」，用 `Select-String` 对 acquire 输出做正则解析曾取错 token。处置：重取租约、查看完整原始输出、逐字复制传入。经验已在本会话 AGENTS 契约中，本次再次确认——**lease acquire 输出必须原文保存，不得中间过滤**。
2. **孤儿子租约无害**：F-2 任务遗留 counter=1 无 token 孤儿 reviewer 租约按约 1h 自然过期，未阻塞任何门禁。
3. stepless close 语义纪律：0 步骤 ≠ 跳过核实——本次关单前仍完成规则 7 的四项客观证据核验；stepless 放行只是移除「无步骤即拒」的确定性死锁，不降低关闭证据标准。

## 6. 结论

| 维度 | 判定 |
| --- | --- |
| 功能正确性 | PASS（0 步骤叶任务全链路 reviewer_pass → adjudicator_accepted → apply → close 一次通过） |
| 防伪造 | PASS（stepless + 非空 step_id fail-closed；stepful 门禁零变化） |
| 部署完整性 | PASS（二进制 sha256 对账、drain 退出、ping 探针、维护窗口证据链完整） |
| 生产验证 | PASS（clireg 卡正式关单，closed_at 真实写入） |

**遗留**：无。REQ-GOV-STEPLESS-CLOSE 家族第四（评估器）+ 第五（close）入口收敛完成，任务系统不再存在 0 步骤叶任务关单死锁。

---

*报告生成：T-1796200396311-678e1cf8 · 2026-12-02 · 全部事实均有命令输出 / git 提交 / runtime 证据文件出处。*
