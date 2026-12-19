# symbol-anchor · GOV-HANDOFF 审计整改（REQ-15）

- feature: `govhandoff-remediation`
- R 阶段: R2（符号锚定）
- 生成时间: 2026-12-15（UTC）
- 依据 HEAD: `def7e4f89232e80bedd69973879f6118725226c8`（源码只读追踪）
- 锚定方法声明: **源码实读**（Read/Grep 逐段核验，行号引自当前工作区）。cw 代码图谱（get_symbol/search_symbols）本轮未执行：MCP 通道绑定的 cwd（worktree master-c8a06f7d）与已注册 workspace 不匹配（fail-closed 报错原文见 §4），CLI 无等价符号查询子命令。按角色规范记录源码依据与核验范围；权威图谱锚定留为 `open`（不阻塞建单——所有接触面均有审计报告 §3/§4 + 本次实读双重源码依据）。

## 1. R1 · apply/close 门禁读 handoff 事件

| 元素 | 判定 | 源码依据 |
|---|---|---|
| `handle_task_apply`（task_collab_lifecycle_apply.rs:121） | **extend** | 现有门禁序列 S3 租约（:150-191）→ S4 verdict（:208-222）→ 状态跳变（:223-227）。在 S4 后、状态跳变前插入 handoff 事件前置校验（新函数，仿 `require_verdict_or_waiver` 结构） |
| `handle_task_close`（同文件:263） | **extend** | 门禁序列 S1/S2（:344-407）→ S4（:413-427）→ S5（:430）→ S6（:446-460）。同样在 S4 后插入 `adjudicator_accepted` 校验 |
| `require_verdict_or_waiver`（同文件:24-84） | **reuse**（结构先例） | 事务内查询 + fail-closed + 显式豁免落账（`record_verdict_waiver_event` :87-118）的既有模式，新校验复用同款异常路径与豁免审计语义 |
| `pass_verdict_has_completed_remediation`（task_loop/next_action.rs，经 :56 调用） | **reuse**（调用） | R1 校验不改变其语义；仅在 verdict 有效前提下追加 handoff 事件存在性检查 |

接触面判定：**同一文件两函数 extend**，不改 verdict 门禁语义、不改 S1/S2/S6。风险面：review→closed 直跳路径（S4 注释 :20-21 声称「applied→closed 的 close 已在 apply 阶段把过关」）——R1 的 close 校验必须覆盖两条进入路径，见 contracts.md C-R1。

## 2. R2 · handoff 证据落库规范

| 元素 | 判定 | 源码依据 |
|---|---|---|
| `handle_task_handoff`（task_collab_lifecycle.rs:1323） | **extend** | envelope 校验段（:1328-1376）追加 evidence_path 绝对路径规范化；handoff ledger 写入段（:2122-2146）前追加跨 handoff 哈希漂移检测 |
| handoff_structured 事件 INSERT（同文件:2123-2146） | **extend** | `evidence_path`/`evidence_hash` 直接入库（:2138-2139），当前无规范化、无漂移校验——P3-D 24288 相对文件名 `review-report-r1.md` 即此缺口（审计 §2.2） |
| executor_ready_for_review report 三元组校验（同文件:1472-1516） | **reuse**（模式先例） | `E_HANDOFF_REPORT_PROVENANCE_MISMATCH` 的三元组比对模式；R2 的哈希漂移检测同构（同路径跨 handoff 的 hash 比对） |
| `redaction::normalize_bare_sha256_refs`（:1348 调用） | **reuse**（先例） | 写入侧规范化先例——R2 的路径规范化同位置处理 |

接触面判定：**单函数 extend**。风险面：handoff 是受保护写（:1437 begin_immediate + :1440 validate_lease_for_mutation），新增校验必须在校验段（写入前）完成，保持 fail-closed 时机。

## 3. R6 · MCP 面 task.handoff

| 元素 | 判定 | 源码依据 |
|---|---|---|
| `server/tools/_categories.py` task 类别（:110-131） | **extend** | tools 清单（:116-129）含 task_apply/task_close/task_report_step 等，**无 task_handoff**（R6 缺口源码证实） |
| `server/tools/tools_task.py` | **extend** | MCP task 工具实现文件；新增 task_handoff 工具（同构透传 RPC `task.handoff`） |
| RPC `task.handoff` dispatch（dispatch.rs:3976） | **reuse**（已存在） | 治理写方法注册表（:2793）与 dispatch 分支（:3976）齐全，MCP 面只做同构封装，不改 RPC 语义 |
| `tests/test_mcp_tools_naming.py` | **extend** | registry 一致性测试落点（AC-R6-3） |

## 4. R5 · verdict 读面

| 元素 | 判定 | 源码依据 |
|---|---|---|
| `handle_task_events`（task_collab_query.rs:464；dispatch.rs:3984 入口） | **extend** | task.events 读面；verdict 提交事件投影落点（方案 C-R5） |
| `task_verdict_events` INSERT（task_collab_verdict.rs:651-699） | **extend**（如选写事件方案） | verdict.submit 当前只写 verdict 表、不产生 task_events 行（审计 §4.1 证实）；在 INSERT 同事务追加 verdict_submitted 事件为最小改动 |
| `task_governance_projection.verdicts[]` | **reuse**（不动） | 既有摘要读面保持兼容 |

## 5. R4 · assignment 影子队列

| 元素 | 判定 | 源码依据 |
|---|---|---|
| `finalize_task_assignments`（assignment_queue.rs:557-589） | **extend** | close S6 收口（task_collab_lifecycle_apply.rs:453-460 调用）；保留收敛语义，追加实际执行者记录 |
| `complete_assignments`（assignment_queue.rs:520-549） | **extend** | 事件投影 reason JSON（:537-544）追加 holder/执行者字段 |
| handoff 事务 assignment 段（task_collab_lifecycle.rs:2210-2263） | **extend** | `complete_assignments`（:2215-2235，以 `identity.session_id` 收口上一棒）+ `queue_assignment`（:2237-2263，排 next_role）——影子队列根因：代写无 holder。回填实际执行者身份在此段 |
| `project_task_assignments`（assignment_queue.rs，:527/:603 调用） | **extend** | 投影标注 lease-driven/claim-driven（方案 C-R4 的读面半边） |

## 6. R3 · Tester 只读补验

| 元素 | 判定 | 源码依据 |
|---|---|---|
| Tester 站路由 | **new**（流程级，非代码） | 原生路由 `executor→reviewer→adjudicator→complete`（task_collab_planning.rs:24-52 role_contract commands；审计 §5）；lease role 枚举含 tester 但 task workflow 不使用。**不新增代码路由**——只读补验流程 + 回执落 evidence 目录 |
| 复验回执格式 | **new**（先例参照） | 审计卡 executor/r1 证据清单（注册/认领/租约/心跳/查询脚本 + 原始 JSON 回执）为格式先例 |

## 7. R-F1 · 文档勘误

| 元素 | 判定 | 源码依据 |
|---|---|---|
| `docs/reports/REQ-15-handoff-evidence-audit.md` §1.1 事件 24269 行 | **fix**（单行） | 报告第 27 行：`07:21:29` 应为 `07:48:09`（epoch 换算复核见 ac-map AC-RF1-3） |

## 8. 核验范围声明

- 实读文件：task_collab_lifecycle_apply.rs（:1-500）、task_collab_lifecycle.rs（:1300-1749、:2078-2290）、assignment_queue.rs（:520-679）、dispatch.rs（:2760-2839、:3976/:3984 定位）、task_collab_verdict.rs（:590-699）、task_collab_query.rs（:464 定位）、server/tools/_categories.py（:100-144）、AGENTS.md（规则 3/4/7）。
- 行号为 HEAD `def7e4f8` 快照值；Executor 实现时以当时 HEAD 复核为准（title 已按符号名定位，不依赖行号）。
- open：cw 代码图谱权威锚定未执行（方法声明见文件头），Executor 开工前可用 `cw` 图谱工具复核符号定位；不影响本批卡 contract 与 AC 的有效性。
