# task-map · GOV-HANDOFF 审计整改（REQ-15）

- feature: `govhandoff-remediation`
- R 阶段: R4（建单映射；task_id 建单后回填）
- 生成时间: 2026-12-15（UTC）
- 建单基线 HEAD: `def7e4f89232e80bedd69973879f6118725226c8`（建单时以 daemon 回执时刻实际 HEAD 为准，回执记录见 §5）
- 唯一追溯映射（REQ ↔ 卡片 ↔ task_id ↔ 报告章节）；其他工件引用本表，不另建映射。

## 1. 映射总表

| 卡 | 报告章节 | 标题（建单 title） | action | 优先级 | task_id（回填） |
|---|---|---|---|---|---|
| R1 | §6 R1 / §3.2 | [REQ15-GOVHANDOFF-R1] rust_ext/src/daemon/task_collab_lifecycle_apply.rs:handle_task_apply implement review 态 apply/close 前置校验 reviewer_pass/adjudicator_accepted handoff 事件 | implement | P1 | `T-1797389495976-3eb50af4` |
| R2 | §6 R2 / §2.1-2.2 | [REQ15-GOVHANDOFF-R2] rust_ext/src/daemon/task_collab_lifecycle.rs:handle_task_handoff implement handoff 证据绝对路径落库、跨 handoff 哈希漂移拒绝 | implement | P1 | `T-1797389569363-54e74f60` |
| R6 | §6 R6 / §1.4 | [REQ15-GOVHANDOFF-R6] server/tools/_categories.py:task 类别 implement MCP task_handoff 同构写入口与 CLI 指引 | implement | P2 | `T-1797389604188-70a50884` |
| R5 | §6 R5 / §4.1 | [REQ15-GOVHANDOFF-R5] rust_ext/src/daemon/task_collab_verdict.rs:verdict submit implement verdict 提交事件读面暴露 | implement | P2 | `T-1797389630341-877efb54` |
| R4 | §6 R4 / §4.2-4.3 | [REQ15-GOVHANDOFF-R4] rust_ext/src/daemon/assignment_queue.rs:complete_assignments implement assignment 投影回填实际执行者与 lease-driven 标注 | implement | P2 | `T-1797389661962-e4366da8` |
| R3 | §6 R3 / §5 | [REQ15-GOVHANDOFF-R3] evidence/T-1797329735638-34f331e8/tester/r1 test 三案例只读补验（OBS-001/P3-D/P3-C Tester 站） | test | P2 | `T-1797389700468-db582ca4` |
| R-F1 | §6 R-F1 / §1.1 | [REQ15-GOVHANDOFF-R-F1] docs/reports/REQ-15-handoff-evidence-audit.md:§1.1 fix 事件 24269 时间笔误勘误（07:21:29→07:48:09） | fix | P3 | `T-1797389757459-205017b0` |

R7/R8：不立卡（治理维护路径观察；R8 结合 R6 修复后观察）。

## 2. 批次与依赖（放行证据制）

> `blocked-by:` 仅为文本约定，daemon 不强制；放行由主理人按本表核对前序实际状态/回执后执行。

| 批次 | 卡 | 前置（blocked-by） | 放行证据 | 文件所有权（相交范围串行） |
|---|---|---|---|---|
| B1 | R1 | none | 审计卡已 closed（T-1797329735638-34f331e8），.design 工件齐 | task_collab_lifecycle_apply.rs 独占 |
| B2 | R2 | R1 候选提交已固定（同构建域串行） | R1 的 commit 回执 + 隔离测试回执 | task_collab_lifecycle.rs 独占（R1 不碰此文件） |
| B3 | R6 | none（Python 域，可与 B2 并行，构建/验收串行） | .design 工件齐 | server/tools/*、tests/test_mcp_* 独占 |
| B3' | R5 | none（Rust 读面域，可与 B2 并行，构建/验收串行） | .design 工件齐 | task_collab_verdict.rs、task_collab_query.rs 独占 |
| B4 | R4 | R2 候选提交已固定（同文件 handoff 事务段，R2 先改证据落库，R4 再改 assignment 回填，避免同段冲突） | R2 的 commit 回执 + 隔离测试回执 | assignment_queue.rs + task_collab_lifecycle.rs（R2 已完成段之后） |
| B5 | R3 | none（只读补验，与代码卡无文件依赖；按主理人优先级排后） | 三案例 daemon 只读投影可达 + 审计证据根可读 | evidence/…/tester/r1/ 新目录独占（只读新增） |
| B6 | R-F1 | none（独立单行勘误） | 报告原件可读 | docs/reports/REQ-15-handoff-evidence-audit.md 独占（单行） |

依赖环检查：无（B4→B2 单向；其余无相交）。重复任务检查：`cw task list` 全表检索无 [REQ15-GOVHANDOFF-*] 前缀既有单（2026-12-15 核对，Total tasks 200）；审计卡本身已 closed 不复用。

## 3. 每卡 steps 与 check_items（建单原文）

> G6 契约：title 符号名定位；description 首行 REQ-15；check_items 字符串；action ∈ implement/fix/test/audit；steps 非空。

### R1 steps
1. fix · task_collab_lifecycle_apply.rs · handle_task_apply — review 态 task.apply 前置校验同 task 必须存在 reviewer_pass handoff_structured 事件，缺失时在任何写入前结构化拒绝（fail-closed）；查询失败按 internal_error 上抛不静默放行
2. fix · task_collab_lifecycle_apply.rs · handle_task_close — close 前置校验同 task 必须存在 adjudicator_accepted handoff_structured 事件（applied→closed 与 review→closed 两条路径均覆盖）；如实现显式豁免参数，豁免写入 task_events 审计落账（verdict_waiver 同款），绝不静默放行
3. test · task_collab_tests_verdict_gate.rs · test_task_apply_requires_reviewer_pass_handoff（语义名，实现名归 Executor）— 负例复演 OBS-001（verdict 在账+reviewer 作用域 lease 有效+无 reviewer_pass 事件）apply 必须结构化拒绝；正例 P3-C 全链 apply/close 成功；构建后二进制字符串核验含新增错误码且 SHA256 记入 evidence

### R2 steps
1. fix · task_collab_lifecycle.rs · handle_task_handoff — envelope 校验段追加 evidence_path 绝对路径规范化（拒绝裸相对文件名，P3-D 24288 形态）；规范化在写入前生效
2. fix · task_collab_lifecycle.rs · handle_task_handoff — ledger 写入前追加跨 handoff 哈希漂移检测：同 task 后续 handoff 引用同路径但 evidence_hash 变化时结构化拒绝（附显式新版本声明出口，落审计事件）；历史 handoff 事件不追溯改写
3. test · （同域测试文件，归 Executor 定）· test_handoff_evidence_drift_rejected（语义名）— 负例复演 P3-D 24285→24288（handoff 后修改 evidence 文件再次 handoff）漂移被拦截；正例同版本文件多次 handoff 不受影响；构建核验同 AC-G1

### R6 steps
1. implement · server/tools/_categories.py · task 工具类别 — tools 清单注册 task_handoff（与 task_apply/task_close 同类别）
2. implement · server/tools/tools_task.py · task_handoff — 实现 MCP 工具：参数透传 RPC task.handoff（含 lease/fencing/identity），错误码一致；描述含 CLI 等价命令（cw task handoff）与 workspace 解析注意项
3. test · tests/test_mcp_tools_naming.py · registry 一致性 — task_handoff 出现在 task 类别且命名/参数契约与 RPC 同构；既有 MCP 测试不破

### R5 steps
1. implement · task_collab_verdict.rs · verdict.submit handler — INSERT task_verdict_events 同事务追加 verdict_submitted 事件到 task_events（verdict_id/phase/reviewer identity 摘要；append-only 不追溯历史行）
2. implement · task_collab_query.rs · handle_task_events — task.events 读面兼容：新事件直接返回；历史 verdict 无事件行时读面 join task_verdict_events 补摘要
3. test · （同域测试文件，归 Executor 定）· test_verdict_submission_visible_in_task_events（语义名）— 按 OBS-001/P3-D 事件序列构造夹具：verdict.submit 后 task.events 可读出 verdict 提交且与 handoff 对齐；历史 task_verdict_events 行不变

### R4 steps
1. implement · assignment_queue.rs · complete_assignments/project_task_assignments — 事件投影 reason JSON 增实际执行者字段（holder_agent_id/holder_session_id 取自实际 lease 持有者）；投影标注 lease-driven/claim-driven；JSON 增字段向后兼容
2. fix · task_collab_lifecycle.rs · handle_task_handoff — handoff 事务 complete_assignments 段回填实际执行者身份（不再仅以发起者 session 代写）；close S6 finalize_task_assignments 收口语义不变
3. test · （同域测试文件，归 Executor 定）· test_assignment_reflects_actual_lease_holder（语义名）— handoff 后 assignment 读回断言 holder/执行者字段与 lease 事件一致；close 收敛测试不破

### R3 steps（全 action=test）
1. test · evidence/T-1797329735638-34f331e8/tester/r1/ · OBS-001 复验 — 独立 Tester 身份注册（独立 agent_id/instance/session）；对 T-1797319854579-97f1d64c 同版只读补验（证据 SHA256 复算/事件流核对/门禁语义复核）；回执落 tester/r1/；无原生 tester 路由不虚造 assignment，派工说明显式声明复验方式
2. test · 同上 · P3-D 复验 — 对 T-1797319853748-666ccba4 同版只读补验；证据复算含 24285 缺口声明（不拼凑）；回执落 tester/r1/
3. test · 同上 · P3-C 复验 — 对 T-1797300807963-f52d2118 同版只读补验（完整链对照样本）；回执落 tester/r1/

### R-F1 steps
1. fix · docs/reports/REQ-15-handoff-evidence-audit.md · §1.1 事件 24269 行 — 单行修正 07:21:29 → 07:48:09；新 commit（不改已回归版本 f20f741c… 语义）
2. test · 同文件 · 勘误复核 — SHA256 重算记录；事件 24269 authoritative_timestamp epoch 换算复核 = UTC 07:48:09；diff 确认仅 1 行变更

## 4. 身份与证据要求（每卡通用）

- Executor/Reviewer/Tester/Adjudicator 各自五字段身份注册，独立 agent_id/instance/session；租约/fencing 按 daemon 门禁。
- 证据落 `evidence/<task_id>/executor|reviewer|tester|adjudicator/r1/`，含构建/测试/复算原始回执（daemon 回执 + git commit SHA + SHA256）。
- R3 复验方式显式声明（无原生 tester 路由）：只读补验 + 回执另存，不虚造 assignment/复验回执。

## 5. 建单回执（daemon 绑定核对结果）

- 建单时刻 master HEAD: `def7e4f89232e80bedd69973879f6118725226c8`（2026-12-15，建单前 git rev-parse 复核；建单后立即读回时 HEAD 未前进）
- 建单通道: CLI（`python cw.py task create`，canonical 工作区根 C:/git_work/callwarden；MCP 探针 fail-closed 未用于写——MCP server cwd 绑定 worktree master-c8a06f7d，与已注册 workspace 不匹配）
- 全部 7 卡绑定同一 workspace pair：`workspace_id=1`、`workspace_instance_id=4baea3ff12c2ea5c`（daemon 建单回执自动解析，与 canonical root c:/git_work/callwarden 一致）

| 卡 | task_id | 绑定回执 | 读回核对 |
|---|---|---|---|
| R1 | `T-1797389495976-3eb50af4` | binding `tb-T-1797389495976-3eb50af4-4baea3ff12c2ea5c`；capture `wc-4baea3ff12c2ea5c-1120844012`；assignment `A-88d9d1dd608acf8653e445c3` | open / 3 步 ✓ |
| R2 | `T-1797389569363-54e74f60` | binding `tb-T-1797389569363-54e74f60-4baea3ff12c2ea5c`；capture `wc-4baea3ff12c2ea5c-1437603580`；assignment `A-8eb08745a9602fd538f2c14c` | open / 3 步 ✓ |
| R6 | `T-1797389604188-70a50884` | workspace pair 同上 | open / 3 步 ✓ |
| R5 | `T-1797389630341-877efb54` | workspace pair 同上 | open / 3 步 ✓ |
| R4 | `T-1797389661962-e4366da8` | workspace pair 同上 | open / 3 步 ✓ |
| R3 | `T-1797389700468-db582ca4` | workspace pair 同上 | open / 3 步 ✓ |
| R-F1 | `T-1797389757459-205017b0` | workspace pair 同上 | open / 2 步 ✓ |

- 重复任务核对：建单前 `cw task list --flat` 全表检索无 [REQ15-GOVHANDOFF-*] 前缀既有单；审计卡 T-1797329735638-34f331e8 保持 closed 未触碰。
- G6 契约自检：title 符号名定位 ✓；description 首行 `REQ-15` ✓；check_items 全部字符串（单引号 JSON 数组提交，daemon 回执 Step List 正常解析）✓；action 仅 implement/fix/test ✓；steps 非空（6×3 + 1×2）✓；无 parent-id（不设父卡，预检结论见 requirements-brief §4）✓。
