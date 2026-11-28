# T8 独立评审报告：work_next 派工过滤（REQ-PREQ-05 / preq 卡6）

- **任务**：T-1795837037942-710955b4（action=implement）
- **评审对象**：run/preq-t6-integration @ **99cc716**（parent 0dc8992，即 T11 基线）
- **评审人**：reviewer-t1-t7（独立身份，instance `reviewer-t1-t7-inst` ≠ session `sess-reviewer-t1-t7-t8`）
- **评审日期**：2026-11-29
- **结论**：**PASS**（0 blocker / 1 major / 2 nit）

---

## 结论先行

T8 在 `handle_task_work_next` 单点注入派工过滤（+61/-1 生产）：候选卡必经前置条件判定引擎——无 binding 整体报错（与 next_action 同构错误码）、引擎 DB 失败经 `?` 上抛不降级、hard_unmet 非空卡不派工（`next_step_id=null` + `next_action=blocked` + `prerequisites` 显式暴露 + steps 保留）；无卡可派分支不调引擎，存量行为不变。红轮 3 FAILED 精确命中三个被测行为且回归测试 mutation 下仍绿，绿轮 4 passed，独立复跑 4 passed / RC=0 与绿轮一致，全量 2110 passed / 0 failed / 62 filtered（2106+4 对账闭合）零回归。**代码与测试质量全部核验通过，结论 PASS**。1 条 major 为证据治理缺陷（handoff sealing hash 与盘上 manifest 不一致，见 findings），不阻塞代码结论但需主理人在派 adjudicator 前处置。

## 评审输入

| 输入 | 值 |
|---|---|
| 提交 | 99cc716（task_collab_lease.rs +61/-1 / task_collab_tests_lease.rs +164，共 4 测试） |
| 证据 | AC.md、red-test.log、green-test.log、full-test.log、tests-keylines.txt、evidence-manifest.md（6 份） |
| 证据自洽性 | manifest 内部声明的 5 份证据 sha256 与文件复算**全部一致** |
| 治理链 | 18359(created)→18580(claimed)→18602(reported, step S-1795837037949-7177df5c, snapshot fc8357602c841629)→18605(handoff_structured) |
| 租约链 | fencing 1（L-4f6fcfaf82aa4391，00:45 acquire，01:45 过期）→ fencing 2（L-0ef847d66d3f22b0，03:15:49 acquire→03:16:39 released） |

## 核验项逐项

### 1. 提交核验 ✓
`git show 99cc716`：parent 恰为 0dc8992；恰 2 files，+224/-1；生产改动单点（`handle_task_work_next` 过滤块），测试 +4。集成 worktree HEAD 即 99cc716，源码无未提交改动。

### 2. 生产逻辑三分支源码核验 ✓（@99cc716 逐行）
- **过滤主路径**：`next_step_id.is_some()` 时查不可变 `task_workspace_bindings`；无 binding → `E_WORKSPACE_AUTHORITY_UNAVAILABLE`——引用 `next_action` 模块**同一常量**（同构性实证，非新造字符串）；引擎 `evaluate_task_prerequisites` 经 `?` 上抛（DB 失败不降级）；`hard_unmet` 非空 → `prerequisite_blocked=true` + `prerequisites` 五字段数组（provider_task_id/lifecycle_status/dep_type/unmet_reason/freshness_status）+ `next_step_id=None` + `next_action=blocked`。
- **优先级**：`blocked` > `revide`(remediation) > `work`——前置条件不满足时不引导 revise，正确。
- **回归分支**：`next_step_id` 为 None（全部 step done）不进判定块，存量形态不变。
- **assignment 时序**：assignment 在过滤前按原 step 计算，blocked 卡保留活跃租约投影——反映「当前负责者」而非「推荐派工」，信息不丢，合理。

### 3. 红轮语义 ✓
red-test.log RC=101，3 FAILED + 1 passed，mutation 为过滤块条件短路（`if next_step_id.is_some()` → `if false && ...`）：
- `work_next_filters_hard_unmet_card` 红于 `next_step_id=String("T8-WN-FILTER-s1") ≠ Null`（mutation 下 hard_unmet 卡照常派工）；
- `work_next_unbound_task_fails_closed` / `work_next_engine_db_failure_fails_closed` 红于 expect_err 失败（无 binding / 引擎失败被静默放行）；红轮响应含 `"prerequisites": Null` 证明 res.insert 在短路块外——mutation 边界与测试断言精确对应；
- `work_next_card_without_hard_dependency_unchanged` mutation 下仍绿——**回归分支独立于过滤逻辑的实证**。

### 4. 绿轮与独立复跑 ✓
- green-test.log：4 passed / 0 failed / RC=0 / 2.06s；
- 评审独立复跑（集成 worktree，增量构建 8.58s）：`cargo test --lib -- work_next` → **4 passed / 0 failed / 2168 filtered / 0.78s / RC=0**，与绿轮完全一致。

### 5. 全量对账 ✓
full-test.log：2110 passed / 0 failed / 62 filtered / 5432.39s / RC=0（单线程）。T11 基线 2106 + T8 新增 4 = 2110 对账闭合；snapshot_state 62 与 T8 改动零交集，skip 系 T10-01 病灶且已登记。

### 6. executor 核验点①：无 binding 行为变化 ✓
从「静默返回正常派工」变为「整体报错 `E_WORKSPACE_AUTHORITY_UNAVAILABLE`」系 fail-closed 的**预期修复**（静默放行正是本单要修的 bug，与 next_action 同构）。调用方影响：claim 门禁 `E_TASK_BINDING_MISSING` 本就先拒无 binding 任务，正常 claim→work_next 链路必有 binding，**实际派工链路不受影响**；仅直接查询无 binding 任务的调用方（若有）会感知变化。破坏性 API 变化但属修复本意，接受。

### 7. executor 核验点②：workspace 并行病态与 T10-01 同族性 ✓（判定：**非同族**）
- T10-01：snapshot_state **模块内**资源病态——solo 也挂、RSS 14–21GB、栈溢出；
- T8 新病态：workspace 模块**仅并行时**批量 60s+ hang 后进程崩溃（两次复现，停于输出 1968/1846 行）、**单线程完整跑通** 2110/0——并行资源竞争型（内存峰值/测试间共享状态方向）。
- 两者同属「资源压力型环境病态」大类，但机理不同族；与 T8/T11 改动均无交集。**建议新立候选单，不并入 T10-01**。

### 8. executor 核验点③：无卡可派分支无判定覆盖 ✓（语义正确非缺口）
全部 step done → `next_step_id=None` → 判定对象不存在，调引擎无意义。红轮回归测试 mutation 下仍绿 + 全量 2110 零回归佐证该分支独立于过滤逻辑。不补测试是合理取舍。

### 9. 治理链 ✓（但 sealing hash 见 findings）
事件序列与派工单一致；lease fencing 1→2（首次过期后重取，release 于 report 后 31 秒，顺序正常）；评审身份五元组独立。

## Findings

- 🟡 **task_events 18602/18605 evidence_hash 与盘上 manifest 不一致**：handoff sealing 的 `3338c464b3fb…`（reported 与 handoff 一致）≠ 盘上 manifest 实际 sha256 `678254ea8c6e…`。已查明：manifest mtime 03:09:05 早于 report 03:16:08 且此后未变；manifest 内部 5 份证据 hash 与文件复算全部一致（**证据本体自洽可信**）；T10/T11 先例证明 daemon sealing 机制与文件 sha256 一致。最可能根因：executor report 时传参错误（旧草稿 hash 误传；已试 24 个草稿变体重构均未命中）。影响：adjudicator 关单时机械校验 handoff 三元组会失败。**处置建议**：executor 澄清 3338c464 来源（若为旧草稿可闭环）或主理人裁定以盘上自洽证据为准并在裁决记录注明 sealing hash 异常。
- 💭 **崩溃现场无日志**：workspace 并行 hang/崩溃两次复现仅 AC 文字记载（停于输出 1968/1846 行），现场日志未落盘（同 T10 attempt2 RSS 数字教训）。单线程全量已隔离该变量，不影响本单结论；建议候选单补现场证据（内存/句柄采样）。
- 💭 **lease 记录未回填**：AC.md §2 与 manifest 治理记录停留在 fencing=1（已过期），未记 fencing=2 重取（03:15:49→03:16:39 released）；文档写于 re-acquire 之前。轻微文档漂移，真实状态以 daemon task_lease_events 为准（已核验）。

## 覆盖矩阵

| 改动点 | 调用方 | 覆盖 | 缺口 |
|---|---|---|---|
| hard_unmet 卡不派工（next_step_id=null+blocked+prerequisites） | handle_task_work_next | 红轮1+绿轮+独立复跑 | 无 |
| 无 binding fail-closed（E_WORKSPACE_AUTHORITY_UNAVAILABLE） | handle_task_work_next | 红轮1（expect_err）+绿轮 | 无 |
| 引擎 DB 失败 fail-closed（不降级） | handle_task_work_next | 红轮1（DROP TABLE）+绿轮 | 无 |
| 无硬依赖卡回归不变 | handle_task_work_next | 红轮（mutation 下仍绿）+绿轮+全量 | 无 |
| 无卡可派分支（不调引擎） | handle_task_work_next | 语义审查+全量零回归 | 无直接单测（语义正确，无可派对象） |
| 全量回归（2110 测试） | 全 lib | full-test.log + 独立复跑定向 | snapshot_state 62 skip（T10-01，零交集，已登记） |
| workspace 并行病态 | workspace 模块 | 单线程全量跑通（隔离变量） | 崩溃现场无日志（💭） |

## 未覆盖路径

1. **snapshot_state 模块（62 测试）**：T10-01 病灶 skip，零回归证明不含该模块；与 T8 改动零交集，由 T-1795847624350-48202e98 负责。
2. **无卡可派分支无直接单测**：语义上无可派对象、判定无意义，红轮回归测试 + 全量零回归已佐证其独立性；接受。
3. **workspace 并行崩溃机理**：未排查（新病态，建议候选单）；单线程路径已完整验证。
4. **provider 推荐与排序**：deferred（brief O4 open），不在本单验收范围。

## 证据等级声明

- 全部关键数字（commit diff、红绿链、全量计数、独立复算、治理事件、lease 链）均由评审独立取证或复算，未采信 executor 自报结论；
- manifest 内部 5 份证据 sha256 全量复算匹配（证据本体自洽）；handoff sealing hash 异常已在 findings 如实披露并给出处置建议；
- 独立复跑使用执行器遗留目标目录（增量构建 8.58s），结果与绿轮逐字一致；
- 治理数据经 daemon SQLite 只读查询核验。

## A′ 环治理记录

| 步骤 | 值 |
|---|---|
| 身份注册 | agent_id=reviewer-t1-t7，instance=reviewer-t1-t7-inst，session=sess-reviewer-t1-t7-t8，model=workbuddy-agent（趁 PID 32532 存活窗口注册成功） |
| get_role_view | view_manifest_hash=26ee01c145f39d2cf518465c86a57e3e383d83122adcb5835ef596eab56fc4fa（blind，contract_hash 6c3f977d… 匹配） |
| lease.acquire | L-15b5ec7c1d0bd180，fencing=1，raw token 存档 git 外（/c/Users/wanpi/.callwarden-reviewer/lease_t8_token.txt，600） |
| verdict.submit | blind_first_pass，overall=pass，snapshot_id=fc8357602c841629，request_id=req-reviewer-t1-t7-t8-blind-20261129-01 → **verdict_id V-6c3e6f9603009b73f445fdd2，event id 947，replayed=false** |
| lease.release | status=released，released_at 1795894453 |

**治理事故披露（daemon 不稳定）**：评审期间 daemon 处于崩溃循环（PID 17856→12888→29620→32532→16468，manifest 反复 stale）。按 team-lead 预案以「探测存活进程 → 立即执行 RPC」的抢窗口方式完成 register/lease/verdict/release，全部成功，未损失数据。verdict 一次成功（replayed=false），未遇 E_VERDICT_TASK_NOT_IN_REVIEW。
