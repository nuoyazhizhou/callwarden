# OBS-001 复验回执 · T-1797319854579-97f1d64c

- Tester：workbuddy-r3-tester-20261215 / inst workbuddy-r3-tester-inst-20261215 / sess sess-r3-tester-20261215-01 / Sage-S2.1-Flash / role=tester（独立身份，daemon 无原生 tester 路由，本回执为独立只读补验，非历史站补建）
- 复验时间：2026-12-16（UTC，daemon 权威时钟）；查询通道：daemon 只读 RPC（task.events / task.governance_projection.get / task.assignment.status / lease.list_events / task.contract_body.get）+ 文件 SHA256 复算 + 源码只读 grep
- 版本钉住：候选提交 `1eb18989bd7e9ab58255c2216653ceb721fa4d53`（git log --grep=T-1797319854579-97f1d64c 命中 "evidence: 回收 OBS-001 追溯矩阵、原始验收及集成回执"，与 closeout `obs001-commit.json` 的 commit 字段互证一致）；verdict `V-76700c4a07956b2f281bfb68`；合同 `TC-T-1797319854579-97f1d64c` rev1 `sha256:e862f944935db77113acdf95c6fdb94dc1a814853891c5af8a0c7c4f678d0e33`（task.contract_body.get 与 projection.task_contract 双路径读回一致）

## 1. 逐项判定表

### 1.1 已证（今日可核验范围内成立）

| # | 项 | 实测 | 判定 |
|---|---|---|---|
| 1 | 事件流区间 | task.events 返回 11 条：24265/24266/24269/24270/24271/24272/24273/24274/24290/24291/24292；24275–24289 零事件 | ✓ 与审计 §1.1 一致 |
| 2 | 全流无 reviewer_pass / adjudicator_accepted | 全流仅 1 条 handoff_structured（24274，outcome=executor_ready_for_review，executor 会话）；0 条 reviewer_pass、0 条 adjudicator_accepted | ✓ 可证明缺失（审计 §1.4 口径） |
| 3 | 24290/24291 终态身份 | 24290 review→applied、24291 applied→closed，role=adjudicator，agent_session_id 空 | ✓ 与审计一致 |
| 4 | 24292 影子队列收口 | assignment_completed reviewer `A-ffea942f28f39c65a673847a`，session=`sess-obs001-adjudicator-independent-1797325500`（adjudicator 会话代收口，S6 finalize_task_assignments 机制，assignment_queue.rs:557 以 close 调用者 session 批量完成） | ✓ 与审计 §4.3 一致 |
| 5 | 24269 权威时间 | authoritative_timestamp=1797320889.9353347 → **2026-12-15 07:48:09.935Z**；原审计报告记 07:21:29 = **笔误**，本回执采用权威 UTC（对照 R-F1 勘误卡背景） | ✓ 权威时间复算一致 |
| 6 | verdict | projection.verdicts[] = V-76700c4a07956b2f281bfb68，overall=pass，submitted_at 1797325311.0 → 09:01:51Z | ✓ 与审计一致 |
| 7 | 租约（lease.list_events 实读） | executor `L-4f7d34138b878442` fencing=1（**实测 07:48:03–08:00:07Z**，agent=workbuddy-obs001-executor-20261214/sess-20261214-obs001-executor-01）；reviewer `L-e54a16ee4fbfd33a` fencing=1（08:56:13–09:03:30Z，callwarden-alm-reviewer/sess-obs001-reviewer-independent，verdict 09:01:51Z 在期内 ✓）；reviewer 作用域 `L-a8786b04a3956dcf` fencing=2（09:32:18–09:34:27Z，callwarden-alm-adjudicator/sess-obs001-adjudicator-independent-1797325500，apply 09:33:45Z、close 09:34:09Z 在期内 ✓）；**全租约流无 tester 租约** | ✓（executor 租约时间见 §1.3 差异） |
| 8 | 证据复算 | 原位置 `WorkBuddy/Worktrees/callwarden/master-aa37a096/` **已删除**（实测目录不存在）；原件从 closeout 备份 `worktree-closeout-20261215-1812/backup/24/evidence/T-1797319854579-97f1d64c/evidence-summary.md` 逐字节复算 SHA256=`008346a3290b13cdd0ac7319bcff9c11b425e6aabc92f9567ef2cf3a29283e1b` = 事件 24271/24274 记录值；备份文件 mtime 2026-12-14 23:55:05 PST（=07:55:05Z，早于 reported 07:57:08Z，时序自洽） | ✓ 归档副本复算一致（原位置已删的事实本身已记录） |
| 9 | 合同 | rev1、hash e862f944…，双读路径一致；无后续修订（projection.task_contract） | ✓ 与审计一致 |
| 10 | assignment | executor `A-6d4b63617f8050699576951a` 有 holder（sess-20261214-obs001-executor-01）；reviewer `A-ffea942f28f39c65a673847a` holder 全空、claimed_at=null、last_event_id=24292（影子队列）；**无 tester assignment** | ✓ 与审计 §4.2 一致 |
| 11 | 门禁语义（源码只读） | `rust_ext/src/daemon/task_collab_lifecycle_apply.rs` grep "handoff" 仅 1 处命中且为文档注释（:13），代码零命中 → apply/close 不读 handoff_structured 事件；S3 租约门禁（:150-191 require_lease_params/validate_lease_for_mutation/active_lease_is_ambiguous/validate_reviewer_holder_cross_role_independence）+ S4 verdict 门禁（:209/:414 require_verdict_or_waiver）+ S6 finalize_task_assignments（:453→assignment_queue.rs:557，按 close 调用者 session 批量收口）结构核对无误 | ✓ 复现审计 §3.2/§3.3 结论：缺两条正式交接事件仍可 apply/close（OBS-001 即实测样本） |
| 12 | 角色/会话独立性 | executor（workbuddy-obs001-executor-20261214）/ reviewer（callwarden-alm-reviewer）/ adjudicator（callwarden-alm-adjudicator）三组 agent/instance/session 均不同 | ✓ |

### 1.2 无法复原（缺口，如实保留）

| # | 项 | 说明 |
|---|---|---|
| 1 | reviewer_pass / adjudicator_accepted 两条交接事件 | 可证明缺失（非"未观察到"）：事件流 24274→24290 连续空洞且 apply/close 成功执行。本复验不补建、不追认 |
| 2 | reviewer/adjudicator 会话报告文件 | 沿审计结论：verdict 仅存 daemon 表；本复验未在证据树检索到 reviewer/adjudicator 原件（未观察到，不排除存放他处） |
| 3 | 原执行工作树原件 | master-aa37a096 已删除，evidence-summary.md 仅能从 closeout 备份复算（复算一致，但"原位置原件"不可再触） |
| 4 | 历史当时Tester站 | 三案例当时均无 tester assignment/lease/事件/证据（审计 R3 已证事实）。本卡只补"今日独立 Tester 只读复验"证据，**不追认历史案例当时已做 Tester** |

### 1.3 差异（与审计报告不一致的实测，如实记录）

| # | 项 | 审计报告所记 | daemon 实测（权威） | 判定 |
|---|---|---|---|---|
| 1 | 事件 24269/24270 时间 | 07:21:29 | **07:48:09.935Z**（authoritative_timestamp=1797320889.9353347） | 审计笔误（派工说明 §5 已预告），以权威 UTC 为准 |
| 2 | executor 租约 L-4f7d34138b878442 起止 | 07:21:23–07:59:07Z | **07:48:03–08:00:07Z**（event_at 实读） | 审计笔误；实测与事件流自洽（acquire 07:48:03 → claim 24269 07:48:09；handoff 24274 07:59:49 → release 08:00:07，handoff 在期内）。若按审计所记 07:59:07 release，则 24274（07:59:49）将落在租约外，与 handoff 门禁矛盾，反证审计所记有误 |

除上述两项时间标注外，审计 §1.1/§2.3/§3 对 OBS-001 的其余记载（事件序列、hash、verdict、reviewer/adjudicator 租约、assignment、门禁语义）与本复验实测零差异。

## 2. 与审计报告 §1–§3 逐项对照结论

- §1.1 逐事件矩阵：11/11 事件逐条核对一致（唯 24269/24270 时间以权威 UTC 更正为 07:48:09）。
- §2.3 证据复算：008346a3… 复算一致 ✓（经 closeout 归档副本）。
- §3.2/§3.3 门禁判定：源码复现——apply/close 硬门禁仅 S3 租约 + S4 verdict（+close 的 S1/S2），不读 handoff_structured；"缺两条正式交接仍放行"的代码实效结论成立。
- §4.2/§4.3：影子队列与 S6 收口机制复现（24292 即机制产物）。
- §5 Tester 站：本案例历史无 tester assignment/lease/事件（复验确认）；本回执即整改卡 R3 的独立 Tester 补验证据。

## 3. 边界声明

- 本复验全程只读：仅产生 Tester 自身 agent.register 与 tester 租约 acquire/release（另有回执），未触碰任何代码、历史任务状态或写路径。
- 补验只证明 2026-12-16（daemon 权威时钟）能核验的范围；不追认 OBS-001 当时已做 Tester。
- 时间标注均为 daemon authoritative_timestamp/event_at 的 UTC 换算；与审计报告的差异已如实列入 §1.3，未掩盖。
