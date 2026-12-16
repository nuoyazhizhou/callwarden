# REQ-15 · GOV-HANDOFF 交接缺失、证据版本与 Tester 路由审计

- task_id `T-1797329735638-34f331e8` · step `S-1797329735649-35a24c78` · assignment `A-a2c304d216053f8d01c000e2`（首步队列 `A-aaacabaa6d119ab99fe22a44` 认领后轮转）
- dispatch_id `REQ15-160c2c0b-GOV-HANDOFF` · 基线 `160c2c0b8a82d7bd3c74dbf0672dd36eb0e8b9e0`
- 冻结说明 SHA256 `814fdebd830dacc2488bf8f709b7e4a2bdd124f8254d0fad5cf34d3e5f3812bd`（复算一致）
- 执行身份 `workbuddy-govhandoff-executor-20261215` / inst `workbuddy-govhandoff-executor-inst-20261215` / sess `sess-govhandoff-executor-20261215-01` / model `sage-s2.1-flash` / role `implementer`；lease `L-e2aceac7cb47a4dd` fencing=1
- 审计对象：OBS-001 `T-1797319854579-97f1d64c`（事件 24265–24292）、P3-D `T-1797319853748-666ccba4`（事件 24263–24294）；对照 P3-C `T-1797300807963-f52d2118`（事件 24248–24262）
- 方法：daemon 只读入口（`task_status` / `task_governance_projection` / `task_assignment_status` / `lease_status` / `lease.list_events` / `task.events` / `task.contract_body.get`）+ 文件 SHA256 复算 + 源码只读追踪。全程未写共享 daemon、未改历史任务、未合并/推送/部署。
- 时间标注均为 UTC（daemon `authoritative_timestamp` 换算）。

## 0. 结论摘要

1. **OBS-001 在缺两条正式交接事件（`reviewer_pass`、`adjudicator_accepted`）的情况下完成了 apply/close**（事件 24274 → 24290 → 24291）。放行路径已证：`handle_task_apply/close` 的硬门禁只有「reviewer 作用域 active lease + holder 独立性 + pass verdict/豁免」，不校验 handoff 事件（详见 §4）。这是协议要求与代码实效之间的已证差距，非观察误差。
2. **P3-D 两条 handoff 事件齐全（24285/24288），但 24285 的证据原件已被覆盖**：`review-report-r1.md` 当前 SHA256=`fa856876…de645`（=24288 记录值，可复算），而 24285 记录的 `ed1a3230…9b73` 对应的旧版正文已不存在，且现文件含 24285 之后追加的「治理回执」节（其内容引用 24285 事件本身），证明文件在两次 handoff 之间被修改。24288 的 `evidence_path` 仅为相对文件名 `review-report-r1.md`，daemon 未规范化、未做版本钉死（详见 §3）。
3. **三案例均无 Tester 站**：OBS-001/P3-D 冻结说明明确要求「Tester 复验」，P3-C AC4 亦要求「独立 Reviewer、Tester、Adjudicator 完成回读」；实测三案例均无 tester assignment、tester lease、tester 事件或 tester 证据。原生路由 `executor→reviewer→adjudicator→complete` 不产生 tester 站（详见 §5）。
4. **reviewer/adjudicator assignment 队列是「影子队列」**：三案例的 reviewer/adjudicator assignment 均 `holder` 全空、`claimed_at=null`，角色实际经 lease 执行；close 时 S6 `finalize_task_assignments` 批量收口（OBS-001 事件 24292 的 reviewer assignment 由 adjudicator 会话完成，即此机制）（详见 §4.3）。
5. 审计通过仅代表本卡核查充分；上述风险为现存风险，不因本报告消失。

## 1. 逐事件矩阵（AC1）

### 1.1 OBS-001 `T-1797319854579-97f1d64c`（任务自有事件，24265–24292）

| event_id | 时间(UTC) | 变迁 | role | session | evidence_path / hash（原文照录） | 核验 |
|---|---|---|---|---|---|---|
| 24265 | 07:30:54 | none→open created | — | — | — | ✓ |
| 24266 | 07:30:54 | assignment_queued executor `A-6d4b63617f8050699576951a` | executor | — | — | ✓ |
| 24269 | 07:48:09 | open→in_progress claimed | executor | `sess-20261214-obs001-executor-01` | — | ✓ |
| 24270 | 07:21:29 | assignment_claimed | executor | 同上 | — | ✓ |
| 24271 | 07:57:08 | in_progress→review reported | executor | 同上 | `C:/Users/wanpi/WorkBuddy/Worktrees/callwarden/master-aa37a096/evidence/T-1797319854579-97f1d64c/evidence-summary.md` / `sha256:008346a3290b13cdd0ac7319bcff9c11b425e6aabc92f9567ef2cf3a29283e1b` | 原件复算一致 ✓ |
| 24272 | 07:57:08 | assignment_completed executor | executor | 同上 | — | ✓ |
| 24273 | 07:57:08 | assignment_queued reviewer `A-ffea942f28f39c65a673847a` | reviewer | （executor 会话代排队） | — | ✓ |
| 24274 | 07:59:49 | review→review handoff_structured `executor_ready_for_review` | executor | 同上 | 同 24271 | ✓ |
| **24275–24289** | — | **OBS-001 无任何事件（期间为其他任务事件）** | — | — | — | **缺口** |
| 24290 | 09:33:45 | review→applied applied | adjudicator | （空） | — | ✓（见 §4 门禁） |
| 24291 | 09:34:09 | applied→closed closed | adjudicator | （空） | — | ✓ |
| 24292 | 09:34:09 | assignment_completed reviewer | reviewer | `sess-obs001-adjudicator-independent-1797` | — | ⚠ reviewer assignment 由 adjudicator 会话收口（S6 机制，§4.3） |

**读回补充（daemon 实测）：**

- 合同：`TC-T-1797319854579-97f1d64c` rev1 `sha256:e862f944935db77113acdf95c6fdb94dc1a814853891c5af8a0c7c4f678d0e33`，无后续修订。合同 `allowed_edit_scope.files=["TOOLS.md"]`（generated_from task steps），brief 白名单实为 `TOOLS.md;docs/architecture.md` —— 部分投影，与风险声明 `partial projection is forbidden` 并存，由 brief 授权的 step 粒度解释兜底。
- brief SHA256 `8f7c0686fbda8169b1d4320e79c4af8cb5a65b3accb85245653c1ff6cd62f6b3` 复算一致 ✓。
- verdict（**入口未暴露于 task.events**，经 `task_governance_projection.verdicts[]` 读回）：`V-76700c4a07956b2f281bfb68`，overall=pass，submitted_at 09:01:51Z。
- lease（`lease.list_events` 实读）：
  - executor `L-4f7d34138b878442` fencing=1，`workbuddy-obs001-executor-20261214`/`sess-20261214-obs001-executor-01`，07:21:23–07:59:07Z（acquire/release）；
  - reviewer `L-e54a16ee4fbfd33a` fencing=1，`callwarden-alm-reviewer`/`sess-obs001-reviewer-independent`，08:56:13–09:03:30Z（verdict 09:01:51Z 在期内 ✓）；
  - reviewer 作用域 `L-a8786b04a3956dcf` fencing=2，`callwarden-alm-adjudicator`/`sess-obs001-adjudicator-independent-1797325500`，09:32:18–09:34:27Z（apply 09:33:45Z、close 09:34:09Z 在期内 ✓）。
- assignment：executor `A-6d4b63617f8050699576951a` 有 holder（`sess-20261214-obs001-executor-01`）；reviewer `A-ffea942f28f39c65a673847a` **holder 全空、claimed_at=null**，last_event_id=24292。
- 角色与会话独立性：executor（`workbuddy-obs001-executor-20261214`）/ reviewer（`callwarden-alm-reviewer`）/ adjudicator（`callwarden-alm-adjudicator`）三组 agent_id、instance、session 均不同 ✓。
- 文件系统证据：executor 侧齐全（`evidence-summary.md`、`final-state.md`、`reports/`，worktree `master-aa37a096`）；**reviewer/adjudicator 会话产物在证据目录中未观察到**（verdict 仅存 daemon 表；`V-76700c4a…` 与两个 session 字符串在文件系统检索无命中，检索范围为 `.codex/visualizations/2026/12/09/…/P3-C` 全树）。

### 1.2 P3-D `T-1797319853748-666ccba4`（任务自有事件，24263–24294）

| event_id | 时间(UTC) | 变迁 | role | session | evidence_path / hash（原文照录） | 核验 |
|---|---|---|---|---|---|---|
| 24263 | 07:30:53 | none→open created | — | — | — | ✓ |
| 24264 | 07:30:53 | assignment_queued executor `A-27b8503af04913bf21ecfc8d` | executor | — | — | ✓ |
| 24267 | 07:46:05 | open→in_progress claimed | executor | `workbuddy-p3d-executor-sess-39b9f6e290c2` | — | ✓ |
| 24268 | 07:46:05 | assignment_claimed | executor | 同上 | — | ✓ |
| 24277 | 08:10:58 | in_progress→review reported | executor | 同上 | `C:/Users/wanpi/.codex/…/P3-D/evidence/T-1797319853748-666ccba4/evidence-manifest.json` / `10a35b636faee3da0e98bc818c2ef9060df1589d6480f50fe6a3eaaccb51c6c4` | 原件复算一致 ✓ |
| 24278 | 08:10:58 | assignment_completed executor | executor | 同上 | — | ✓ |
| 24279 | 08:10:58 | assignment_queued reviewer `A-683d4a90cb49bb31da9897e3` | reviewer | （executor 会话代排队） | — | ✓ |
| 24280 | 08:11:45 | handoff_structured `executor_ready_for_review` | executor | 同上 | 同 24277 | ✓ |
| **24285** | 09:09:24 | handoff_structured `reviewer_pass` | reviewer | `workbuddy-p3d-reviewer-r1-sess-8f3c21` | `C:/Users/wanpi/.codex/…/P3-D/evidence/T-1797319853748-666ccba4/review-report-r1.md` / `ed1a3230010b0e846e715c07882ed3dd664972216b4099223d0ab60e98c79b73` | **原件已被覆盖，复算失配（见 §3）** |
| 24286 | 09:09:24 | assignment_completed reviewer | reviewer | 同上 | — | ✓ |
| 24287 | 09:09:24 | assignment_queued adjudicator `A-e5f6fddda76f26b84e412451` | adjudicator | （reviewer 会话代排队，source_event_id=24285） | — | ✓ |
| **24288** | 09:32:37 | handoff_structured `adjudicator_accepted` | adjudicator | `workbuddy-p3d-adjudicator-r1-sess-a1f4927b` | `review-report-r1.md`（**相对文件名**）/ `fa8568765561904f8f6cc14e4ebb48b4bceabe9efcf52d4dcdf305d0e04de645` | 当前文件复算一致 ✓，但为改版后文件（见 §3） |
| 24289 | 09:32:37 | assignment_completed adjudicator | adjudicator | 同上 | — | ✓ |
| 24293 | 09:34:54 | review→applied applied | adjudicator | （空） | — | ✓ |
| 24294 | 09:34:54 | applied→closed closed | adjudicator | （空） | — | ✓ |

**读回补充（daemon 实测）：**

- 合同：`TC-T-1797319853748-666ccba4` rev1 `sha256:70d7b7d93e903b930d46bdb901969b1cdac14df3c9e126045875c012a1b25391`，无后续修订；`allowed_edit_scope.files=["scripts/cw_context_session.py"]`（部分投影，brief 白名单三文件）。brief SHA256 `22867cb5f9b09ef540164dfaa40a81caad5428e5472bf088a0e6ad5dde9cfcad` 复算一致 ✓。
- verdict（入口未暴露于 task.events）：`V-f2955d816c406ec24945e2b8`，overall=pass，submitted_at 09:08:26Z（reviewer 报告自述 phase=blind_first_pass、request_id `req-p3d-review-r1-verdict-20261214-01`）。
- lease：executor 三次 acquire（fencing 1→2→3，前两次因 `holder_registration_missing` 自动恢复后由最终会话 `…-sess-39b9f6e290c2` 持有并 release）；reviewer `L-1b9dc740883ed933` 09:06:51–09:09:58Z（verdict 09:08:26Z、handoff 24285 09:09:24Z 均在期内 ✓）；adjudicator `L-ade0ba1d5d02f679` 09:32:37–09:33:59Z（24288 在 acquire 时刻 ✓）；reviewer 作用域 `L-3ccd144a55e7ac43` fencing=2，09:34:54–09:34:55Z（apply 24293、close 24294 均在期内 ✓）。
- assignment：executor 有 holder；**reviewer `A-683d4a90…` 与 adjudicator `A-e5f6fddd…` holder 全空、claimed_at=null**。
- 独立性：executor（`workbuddy-p3d-executor-20261214`）/ reviewer（`workbuddy-p3d-reviewer-r1`）/ adjudicator（`workbuddy-p3d-adjudicator-r1`）三组 instance/session 均不同 ✓（model：executor=sage-2.1-flash，reviewer/adjudicator=Tencent-Hunyuan-Hy）。

### 1.3 对照 P3-C `T-1797300807963-f52d2118`（事件 24248–24262，完整链样本）

| event_id | 时间(UTC) | 变迁 | role | session | evidence / hash |
|---|---|---|---|---|---|
| 24248 | 07:26:47(12-14) | created | — | — | — |
| 24249 | 同上 | assignment_queued executor `A-1290a09d0beda53701e049ea` | executor | — | — |
| 24250 | 07:41:23(12-14) | claimed | executor | `workbuddy-p3c-executor-sess-20261214` | — |
| 24252 | 07:59:47(12-14) | reported | executor | 同上 | `…\P3-C\evidence\T-1797300807963-f52d2118\evidence-manifest.json` / `sha256:dbe3c6a3aa65ab459dbf9687df49f59d3fa3ffc3d2b5f2a4f171ea067c529d8c`（原件复算一致 ✓） |
| 24255 | 07:59:47(12-14) | handoff_structured `executor_ready_for_review` | executor | 同上 | 同 24252 |
| 24256 | 05:23:17 | handoff_structured `reviewer_pass` | reviewer | `sess-20261214-reviewer-01` | 同 24252（同一 hash，报告正文未改版） |
| 24257 | 05:23:17 | assignment_completed reviewer | reviewer | 同上 | — |
| 24258 | 05:23:17 | assignment_queued adjudicator `A-222646ef2d18808b66e61ca4` | adjudicator | （reviewer 会话代排队） | — |
| 24259 | 06:38:20 | handoff_structured `adjudicator_accepted` | adjudicator | `sess-20261214-adjudicator-01` | 同 24252 |
| 24261 | 06:39:13 | applied | adjudicator | （空） | — |
| 24262 | 06:39:15 | closed | adjudicator | （空） | — |

- verdict `V-a73e0926e0ca3535281d6f82` pass，submitted_at 05:20:54Z（reviewer lease `L-e4476951327c3d86` 04:49:38–05:37:16Z 内 ✓）；adjudicator lease `L-eb0877c1c46efe33` 06:38:19–06:38:21Z（24259 在期内 ✓）；reviewer 作用域 `L-d644896487caeebf` fencing=2 06:39:12–06:39:16Z（apply/close 在期内 ✓）。
- 合同 rev1 `sha256:49e11e9e4a595d60d87a910ae75fa060bf034178530a7528016d500654393b99`；brief SHA256 `0effae956708dcb25798c111a3f2213620a0cffe300cb7245166ac1e3f13e0fd` 复算一致 ✓。
- adjudicator 证据齐全：`P3-C/evidence/T-1797300807963-f52d2118-adjudicator/`（ADJUDICATION-REPORT.md、00_register.py、10_handoff_accept.py、20_apply_close.py、回执 artifacts）。reviewer 独立报告文件未在证据树观察到（verdict 仅 daemon 表 + adjudicator 报告转述）。

### 1.4 分类口径：未观察到 / 入口未暴露 / 可证明缺失

| 观察 | 分类 | 依据 |
|---|---|---|
| OBS-001 reviewer_pass / adjudicator_accepted 交接事件 | **可证明缺失** | 事件流 24274→24290 连续空洞；apply/close 成功执行证明当时无前置拦截（§4） |
| OBS-001 reviewer/adjudicator 会话报告文件 | **未观察到** | 指定证据树内检索无命中；不排除存放于其他目录 |
| verdict 明细（OBS-001 全部、P3-C/P3-D phase 字段） | **入口未暴露** | verdict 提交写 `task_verdict_events`，不产生 task_events 行；仅 `task_governance_projection.verdicts[]` 摘要可读 |
| reviewer/adjudicator assignment 无 holder | **已证系统行为** | 三案例一致；close S6 批量 finalize（§4.3） |
| Tester 站（三案例） | **可证明缺失** | 无 tester assignment/lease/事件；协议明确要求（§5） |
| `task.handoff` 的 MCP 工具 | **入口未暴露** | capability registry 无声明；P3-D reviewer 报告亦记录「MCP 未暴露 task.handoff 工具，handoff 只能走 CLI」 |
| `query_write_audit_events` 读面 | **入口未暴露/空返回** | 本 workspace 查询无输出，无法据此核 apply/close 审计行 |

## 2. 证据链与原件复算（AC3）

### 2.1 P3-D 24285（`ed1a3230…`）—— 原件缺失，列缺口

- 事件记录：`evidence_path=C:/Users/wanpi/.codex/…/P3-D/evidence/T-1797319853748-666ccba4/review-report-r1.md`，`evidence_hash=ed1a3230010b0e846e715c07882ed3dd664972216b4099223d0ab60e98c79b73`（09:09:24Z）。
- 当前该路径文件 SHA256=`fa8568765561904f8f6cc14e4ebb48b4bceabe9efcf52d4dcdf305d0e04de645` ≠ `ed1a3230…`。
- 全树检索 `ed1a3230…`：仅命中本审计的查询导出与该文件自身对 24285 的文字引用，**无旧版副本**。文件 mtime（本地 01:10 PST = 09:10Z）晚于 24285（09:09:24Z）约 36 秒，与「handoff 后追加了内容」吻合。
- 内容证据：现文件第 81–88 行「治理回执」节引用了 event 24285、verdict `V-f2955d81…`、lease `L-1b9dc740…` 等**发生在 24285 时刻或之后的事实**，证明该节为后来追加，即现文件 = 报告正文 + 后来回执，而 24285 落库时引用的是追加前的正文。
- **判定：24285 对应原件（`ed1a3230…` 版本）可证明已不存在（被覆盖），本审计不覆盖、不拼凑，列证据缺口。** 24285 事件本身的治理效力不受影响（verdict provenance 由 daemon 在 handoff 时校验通过），但「该次 handoff 引用的报告正文」不可再复算。

### 2.2 P3-D 24288（`fa856876…`）—— 可复算，但为「后来回执版」

- 当前 `review-report-r1.md` SHA256=`fa8568765561904f8f6cc14e4ebb48b4bceabe9efcf52d4dcdf305d0e04de645`，与 24288 记录一致 ✓。
- 但该版本含 24285 之后追加的治理回执节；即 adjudicator_accepted 引用的证据不是 reviewer_pass 时的同一字节版本，而是改版后文件。两次 handoff 的 evidence_hash 不同（`ed1a3230…` → `fa856876…`），daemon 未对「同一报告文件跨 handoff 的哈希漂移」做任何告警或拦截。
- 24288 的 `evidence_path` 仅为相对文件名 `review-report-r1.md`（对比 24285 的绝对路径），daemon 未规范化路径；仅凭事件行无法定位原件，需借助目录上下文。

### 2.3 OBS-001 与 P3-C 原件复算

- OBS-001 `evidence-summary.md`（24271/24274 引用）：SHA256=`008346a3290b13cdd0ac7319bcff9c11b425e6aabc92f9567ef2cf3a29283e1b`，复算一致 ✓。
- P3-C `evidence-manifest.json`（24252/24255/24256/24259 引用）：SHA256=`dbe3c6a3aa65ab459dbf9687df49f59d3fa3ffc3d2b5f2a4f171ea067c529d8c`，复算一致 ✓（同一字节版本贯穿四次引用，无漂移）。
- 三案例 brief 哈希均复算一致（OBS-001 `8f7c0686…`、P3-D `22867cb5…`、P3-C `0effae95…`）；三案例合同均 rev1、无修订。

### 2.4 已批准例外与范围裁定

- 三案例均无正式「已批准例外」事件或文档。P3-D 的范围差异（brief 白名单三文件 vs 合同 `allowed_edit_scope` 仅步骤主文件）由 reviewer 在报告「范围裁定（已披露事项）」中裁定合规（「步骤 target_file 仅列主文件属步骤粒度，另两文件经 brief 授权」）；`cw_task_commit_ledger.json` 保持已披露未提交变更，裁定符合白名单纪律。此为 reviewer 报告内的裁定，非 daemon 持久化的例外记录。

## 3. 门禁判定与代码实效（AC2）

### 3.1 `handle_task_handoff`（rust_ext/src/daemon/task_collab_lifecycle.rs:1323 起）

只读追踪确认的结构化校验：

1. 完整 envelope（`task_id/from_role/outcome/next_role/next_action/reason/independence_requirement/request_id/step_id/report_request_id/evidence_path/evidence_hash` + `require_lease_params` + `identity`），缺失即 `E_HANDOFF_STRUCTURED_REQUIRED` / `E_IDENTITY_REQUIRED`；
2. outcome 路由三元组白名单（`executor_ready_for_review→(executor,reviewer,required)`、`reviewer_pass→(reviewer,adjudicator,required)`、`adjudicator_accepted→(adjudicator,complete,not_applicable)` 等），不符即 `E_HANDOFF_ROUTE_INVALID`；
3. `from_role` 必须与 `identity.role` 映射一致（`E_HANDOFF_ROLE_IDENTITY_MISMATCH`）；
4. 同事务内 `validate_lease_for_mutation`（active lease + fencing，按 identity.role 作用域）；
5. `executor_ready_for_review` 必须引用已持久化 report 的 step/evidence 三元组（`E_HANDOFF_REPORT_NOT_FOUND` / `E_HANDOFF_REPORT_PROVENANCE_MISMATCH`）；
6. `reviewer_pass` 必须存在同 task 的 pass verdict（`task_verdict_events`），且同 step、非空 snapshot/view_manifest、workspace 绑定一致、reviewer identity 四字段与 handoff identity 一致（`E_HANDOFF_VERDICT_REQUIRED` / `E_HANDOFF_VERDICT_PROVENANCE_MISMATCH` / `E_HANDOFF_VERDICT_IDENTITY_MISMATCH`）；
7. `adjudicator_accepted` 仅做 stepless 步骤检查（:1686-1705），**不校验 reviewer_pass handoff 事件是否存在于 task_events**。

### 3.2 `handle_task_apply` / `handle_task_close`（rust_ext/src/daemon/task_collab_lifecycle_apply.rs:95-235 / :237-467）

apply 与 close 的硬门禁对称：

- S3 租约门禁（强制）：`require_lease_params` + `validate_lease_for_mutation(task_id, "reviewer", …)` + active reviewer lease 查询（`E_LEASE_NOT_FOUND`：「task.apply 必须先独立 review」）+ `active_lease_is_ambiguous` + `validate_reviewer_holder_cross_role_independence`（reviewer lease holder 不得有本 task 的 implementer 类历史 lease）；
- S4 verdict 门禁：`require_verdict_or_waiver`（review 态 apply/close 必须有 pass verdict 入账或显式豁免）；
- close 另有 S1（子任务全 closed）与 S2（叶子步骤全 done/skipped）；
- **两者均不读取、不校验 `handoff_structured` 事件**。close 的 S6 `finalize_task_assignments`（:420-434）把所有 queued/claimed assignment 以 close 调用者 session 批量标 completed。

### 3.3 判定：有效 PASS 下两条正式交接缺失能否放行？

**能（代码实效）。** OBS-001 即实测样本：verdict 在账（`V-76700c4a…` pass）+ apply/close 时持有 reviewer 作用域 active lease（fencing=2）+ holder 独立性满足 → 缺 `reviewer_pass` 与 `adjudicator_accepted` 两条 handoff 事件仍完成 applied/closed。协议面（本卡冻结说明、OBS-001/P3-D brief「正式交接独立 Reviewer…独立 Adjudicator 裁决」、AGENTS.md 规则 7「仅独立 Adjudicator 凭真实身份、有效 verdict、证据、租约、fencing 可执行 apply/close」、共享协议 §5「聊天文本只是通知，不是 authority」）把正式交接定义为必经动作，但 daemon 门禁未把 handoff 事件列为 apply/close 前置 —— **协议要求与代码门禁之间存在已证差距**。

### 3.4 离线正负对照（不触碰共享 daemon，逐条对应代码行号）

| 对照例 | 输入构造（离线推演） | 预期门禁 | 实测/依据 |
|---|---|---|---|
| 正：完整链 | P3-C 实测事件 24255/24256/24259/24261/24262 | 全链通过 | ✓ 已发生（closed/completed/COMPLETE） |
| 负：缺 reviewer_pass | OBS-001 实测（24274→24290 直跳） | apply/close 不查 handoff → 放行 | ✓ 已发生（24290/24291） |
| 负：缺 adjudicator_accepted | 同上（两条全缺） | 同上 → 放行 | ✓ 已发生 |
| 负：错误角色/租约 | executor 身份持 reviewer 作用域 lease 调 apply | `validate_reviewer_holder_cross_role_independence` 拒绝（holder 有 implementer 历史 lease）；`active_lease_is_ambiguous` 拒绝歧义租约 | 代码行 :136-143 / :165；未在共享 daemon 试写（禁令） |
| 负：哈希漂移 | handoff 后改写 evidence 文件再提交下一 handoff | `executor_ready_for_review` 有 report 三元组校验（:1472-1516）；`reviewer_pass` 有 verdict provenance 校验；**但跨 handoff 的 evidence_hash 漂移与相对路径无任何门禁** | ✓ 已发生（P3-D 24285→24288，`ed1a3230…`→`fa856876…`，未拦截） |

## 4. 系统性行为核验（补充 AC1/AC2）

### 4.1 verdict 读面

verdict 提交写 `task_verdict_events`，不在 `task_events` 流产生事件；唯一只读出口为 `task_governance_projection.verdicts[]`（仅 verdict_id/overall/normalized_state/submitted_at 四字段）。审计要求的「verdict 与 handoff 对齐」在事件流层面不可见，只能靠投影摘要 + 会话产物交叉。属**入口未暴露**。

### 4.2 assignment 队列与 lease 执行的分离

三案例 reviewer/adjudicator assignment 均 `holder_agent_id=""`、`claimed_at=null`；实际执行由 lease 事件证明（角色 lease + fencing）。assignment 的 queued/completed 事件由 handoff/close 流程代写（排队者 session 记为上一棒）。**队列投影不等于执行记录**：以 assignment 判独立性会漏检，必须核 lease 事件。

### 4.3 close 终局收口

`finalize_task_assignments`（close S6）以 close 调用者 identity.session_id 批量完成未收口 assignment。OBS-001 24292（reviewer assignment completed，session=`sess-obs001-adjudicator-independent-1797`）即该机制产物，**不是 reviewer 本人收口**。P3-D/P3-C 的 reviewer/adjudicator assignment 由 handoff 事务收口（24286/24289、24257/24260），记录的是 handoff 发起者 session，同样非本人 claim。

## 5. Tester 路由与独立复验（AC3）

| 维度 | 协议要求 | 代码实效 | 实测 |
|---|---|---|---|
| Tester 站 | OBS-001 brief:23、P3-D brief:27「正式交接独立 Reviewer，Tester 复验，独立 Adjudicator 裁决」；P3-C AC4「独立 Reviewer、Tester、Adjudicator 完成回读」 | 原生路由 `executor→reviewer→adjudicator→complete`（role_contract handoff_to、next_action 投影），无 tester assignment 产生路径；lease role 枚举含 tester 但 task workflow 不使用 | 三案例均无 tester assignment、tester lease、tester 事件、tester 证据 |
| 独立复验 | 裁决放行前由主理人安排独立 Tester 同版复验（本卡冻结说明同款要求） | 无原生支持，需主理人手工安排并另存回执 | 三案例均无独立 Tester 复验记录；reviewer 报告中的复算属 reviewer 职责内复核，不等同独立 Tester 站 |

**判定：Tester 复验 = 协议要求、代码无原生路由、实测未执行。** 属真实独立复验缺口（非「未观察到」可稀释）：在无原生 Tester 站时不得虚造 assignment 或复验回执，应由主理人在裁决放行前补齐独立复验证据。

## 6. 风险、根因、负责角色、最小整改与回归条件（AC4）

> 分级口径：【已证】= 有 daemon 事件/哈希/源码行号直接支撑；【推断】= 有内容证据但无直接回执；【待核】= 现有入口读不到。已按要求排除 T-1797288387879-2e7ae880 的旧 PASS 覆盖复评问题（不在本卡范围，不列入）。

| # | 风险 | 级别 | 根因 | 负责角色 | 最小修复建议 | 回归条件 |
|---|---|---|---|---|---|---|
| R1 | 缺两条正式 handoff 事件仍可 apply/close（OBS-001 实测） | 【已证】高 | apply/close 门禁只看 lease+verdict，不读 handoff_structured 事件 | Planner（立卡）→ Executor（daemon 实现） | apply 前置校验：review 态 apply 必须存在同 task 的 `reviewer_pass` handoff 事件（close 同理校验 `adjudicator_accepted`，或由 apply 校验并传递） | 复演 OBS-001 场景：无 reviewer_pass 时 apply 必须结构化拒绝；P3-C 全链回归不破 |
| R2 | P3-D 24285 证据原件被覆盖，24288 引用改版文件且路径为相对文件名 | 【已证】高 | handoff 后文件可变；daemon 不钉死 evidence 字节版本、不规范化 evidence_path | Planner → Executor（daemon/客户端约定） | handoff 事件落库时对 evidence_path 存绝对路径；对同一证据文件的跨 handoff 哈希漂移做告警或拒绝；评审报告落库后建议只读归档 | 复演 P3-D 场景：handoff 后修改 evidence 文件，下次 handoff/apply 必须告警或拒绝 |
| R3 | Tester 复验三案例均未执行 | 【已证】中 | 协议要求但无原生路由与主理人排程记录 | 主理人（排程）→ 独立 Tester | 裁决放行前补独立 Tester 同版复验并另存回执；无原生站时在派工说明中显式声明复验方式 | 三案例补验或在新卡中执行 Tester 复验流程 |
| R4 | reviewer/adjudicator assignment 为影子队列（无 holder），close 时由 S6 批量收口 | 【已证】中 | assignment 队列只投影 handoff 流转，角色实际经 lease 执行 | Planner → Executor（daemon 投影语义） | assignment 投影区分「lease-driven」与「claim-driven」，或在 handoff 事务中回填实际执行者身份 | 以 assignment 判独立性/执行者的查询应与 lease 事件交叉一致 |
| R5 | verdict 明细入口未暴露（task_events 无 verdict 事件） | 【已证】中 | verdict 写独立表，task.events 不覆盖 | Planner → Executor（读面） | `task.events` 或专用读面暴露 verdict 提交事件（含 verdict_id/phase/reviewer identity 摘要） | OBS-001/P3-D 事件流可读出 verdict 与 handoff 对齐关系 |
| R6 | MCP 未暴露 task.handoff（capability registry 无声明） | 【已证】中 | 治理 RPC 未进 MCP 矩阵；P3-D reviewer 报告亦记录该缺口与 CLI workspace 误解析问题 | Planner → Executor（MCP 面） | MCP 暴露 task.handoff 只读同构写入口或明确 CLI 指引 | Reviewer/Adjudicator 会话可在不依赖 CLI workspace 解析的情况下完成正式交接 |
| R7 | OBS-001 reviewer/adjudicator 会话无文件系统产物 | 【未观察到】低 | 会话产物未归档到指定证据树 | Reviewer/Adjudicator（本人） | 会话报告与回执按 `evidence/<task_id>/` 归档 | 按卡检索可命中 reviewer/adjudicator 原件 |
| R8 | OBS-001 未调 handoff 的动机 | 【推断】低 | 可能与 R6（MCP 无入口、CLI workspace 误解析）相关；无直接回执 | 治理维护路径 | 结合 R6 修复后观察后续卡行为 | 后续卡 reviewer/adjudicator 正常提交 handoff |

## 7. 证据边界声明

- 本审计全程只读：未在共享 daemon 试写、重开、补交接或操作任何历史任务；未改代码、策略、锁规则、MCP 写路径与生产环境。
- 「未观察到」不等于缺失：OBS-001 reviewer/adjudicator 会话产物仅声明检索范围（`.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/P3-C` 全树）内未命中。
- 「入口未暴露」不等于未发生：verdict 均已在 daemon `task_verdict_events` 入账（投影可读）。
- 离线正负对照为基于源码行号的推演 + 已发生实测样本，未在共享 daemon 注入故障。
- 本报告不改变任何任务的 next_action、门禁与终态；审计通过仅代表核查充分。

## 8. 本卡证据清单（executor/r1）

均存于 `…/parallel-160c2c0b/GOV-HANDOFF/evidence/T-1797329735638-34f331e8/executor/r1/`：

| 文件 | SHA256 |
|---|---|
| `register_identity.py` + `identity-register.json`（注册回执） | `61840b4f54f3dd0bed15c192669007958d8a1499c98631caaa428a26c17df029`（回执） |
| `claim.json`（步骤认领回执）、`lease-acquire.json`（租约回执，含一次性 token，按回执原样留存）、`heartbeat.json` | 见目录清单 |
| `query_task_events.py` + `task-events-raw.json` / `task-events-full.json`（三案例事件流原件） | `2fb26445cf724f365a78533a0ff3a8f0b6ad76cfadb25f667943f929e3ed9bbf` / `3ff49d4b09ba294c7e0f736702746bb7d4fc7aea3fa884ceb898682fcccbb7cc` |

MCP 只读回执（task_status / task_governance_projection / task_assignment_status / lease_status / lease_list_events / query_write_audit_events / task_get_role_prompt）随各调用原样留存于会话记录；关键值已逐条写入本报告 §1–§2。
