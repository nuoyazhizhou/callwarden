# P3-C 复验回执 · T-1797300807963-f52d2118（完整链对照样本）

- Tester：workbuddy-r3-tester-20261215 / inst workbuddy-r3-tester-inst-20261215 / sess sess-r3-tester-20261215-01 / Sage-S2.1-Flash / role=tester（独立身份，daemon 无原生 tester 路由，本回执为独立只读补验，非历史站补建）
- 复验时间：2026-12-16（UTC，daemon 权威时钟）；查询通道：daemon 只读 RPC（task.events / task.governance_projection.get / task.assignment.status / lease.list_events / task.contract_body.get）+ 文件 SHA256 复算
- 版本钉住：候选提交 `902e040c5ca385e3917d1ba1c3f006dc8fd66399`（git log --grep=T-1797300807963-f52d2118 命中 "Merge P3-C context compaction (codex/p3-c-context)"，git rev-parse 全长一致）；verdict `V-a73e0926e0ca3535281d6f82`；合同 `TC-T-1797300807963-f52d2118` rev1 `sha256:49e11e9e4a595d60d87a910ae75fa060bf034178530a7528016d500654393b99`（task.contract_body.get 与 projection.task_contract 双路径读回一致）

## 1. 逐项判定表

### 1.1 已证（今日可核验范围内成立）

| # | 项 | 实测 | 判定 |
|---|---|---|---|
| 1 | 事件流区间 | task.events 返回 15 条：24248–24262 全序列（24248/24249/24250/24251/24252/24253/24254/24255/24256/24257/24258/24259/24260/24261/24262） | ✓ 与审计 §1.3 一致 |
| 2 | 完整交接链 | 24252 reported（executor，workbuddy-p3c-executor-sess-20261214）→ 24255 handoff_structured executor_ready_for_review（同会话）→ 24256 handoff_structured reviewer_pass（reviewer，sess-20261214-reviewer-01）→ 24259 handoff_structured adjudicator_accepted（adjudicator，sess-20261214-adjudicator-01）→ 24261 applied（adjudicator，session 空）→ 24262 closed（adjudicator，session 空） | ✓ 与审计一致：executor→reviewer→adjudicator→complete 齐全 |
| 3 | 四次引用同一 evidence hash | 24252/24255/24256/24259 四条事件 evidence_hash 均为 `dbe3c6a3aa65ab459dbf9687df49f59d3fa3ffc3d2b5f2a4f171ea067c529d8c`，同一字节版本贯穿、无漂移 | ✓ 与审计一致 |
| 4 | 证据复算 | `…/P3-C/evidence/T-1797300807963-f52d2118/evidence-manifest.json` SHA256=`dbe3c6a3…9d8c` = 四次引用值 | ✓ 复算一致 |
| 5 | verdict | projection.verdicts[] = V-a73e0926e0ca3535281d6f82，overall=pass，submitted_at 1797312054.0 → 05:20:54Z | ✓ 与审计一致 |
| 6 | 租约（lease.list_events 实读） | executor×2：`L-45ffb19bf4f21af7` fencing=1（02:34:43–02:34:44Z）、`L-79a69a6c03ce97e3` fencing=2（04:13:06–04:13:08Z，均 workbuddy-p3c-executor-20261214/sess-20261214）；reviewer `L-e4476951327c3d86` fencing=1（04:49:38–05:37:16Z，workbuddy-p3c-reviewer-20261214/sess-20261214-reviewer-01，verdict 05:20:54Z 在期内 ✓）；adjudicator `L-eb0877c1c46efe33` fencing=1（06:38:19–06:38:21Z，workbuddy-p3c-adjudicator-20261214/sess-20261214-adjudicator-01，24259 在期内 ✓）；reviewer 作用域 `L-d644896487caeebf` fencing=2（06:39:12–06:39:16Z，adjudicator 持有，apply 06:39:13Z/close 06:39:15Z 在期内 ✓）；**全租约流无 tester 租约** | ✓ 与审计一致（executor 租约审计未逐条列出，实测补充，不构成差异） |
| 7 | 合同 | rev1、hash 49e11e9e…，双读路径一致 | ✓ 与审计一致 |
| 8 | assignment | executor `A-1290a09d0beda53701e049ea` 有 holder（sess-20261214）；reviewer `A-99a7133a0ce80b14a486c63e`、adjudicator `A-222646ef2d18808b66e61ca4` holder 全空、claimed_at=null（adjudicator 队列 source_event_id=24256，由 reviewer 会话代排队）；**无 tester assignment** | ✓ 影子队列复现 |
| 9 | 角色/会话独立性 | executor（workbuddy-p3c-executor-20261214）/ reviewer（workbuddy-p3c-reviewer-20261214）/ adjudicator（workbuddy-p3c-adjudicator-20261214）三组 agent/instance/session 均不同 | ✓ |

### 1.2 无法复原（缺口，如实保留）

| # | 项 | 说明 |
|---|---|---|
| 1 | reviewer 独立报告文件 | 沿审计结论：reviewer 证据仅见 verdict 投影 + adjudicator 报告转述，独立报告文件未在证据树观察到（未观察到，不排除存放他处） |
| 2 | 历史当时 Tester 站 | 本案例历史无 tester assignment/lease/事件/证据（P3-C AC4 曾要求「独立 Reviewer、Tester、Adjudicator 完成回读」，实测 Tester 站缺失，审计 R3 已证）。本卡只补"今日独立 Tester 只读复验"证据，**不追认历史案例当时已做 Tester** |

### 1.3 差异（与审计报告不一致的实测，如实记录）

| # | 项 | 审计报告所记 | daemon 实测（权威） | 判定 |
|---|---|---|---|---|
| 1 | 事件 24248–24255 时间 | 07:26:47 / 07:41:23 / 07:59:47（12-14） | **2026-12-15 02:13:27.963Z / 02:34:43.748Z / 04:13:07.074Z（24255=04:13:07.867Z）**（authoritative_timestamp 实读） | 审计时间标注笔误（非时区平移，偏移量不恒定），以权威 UTC 为准。旁证：task_id 内嵌 epoch 1797300807963ms=02:13:27.963Z 与 24248 完全一致；executor lease acquire event_at 02:34:43 与 24250 claimed 同刻；24256 起审计时间与实测一致 |

除上述时间标注外，审计 §1.3 对 P3-C 的其余记载（事件序列、hash、verdict、三条租约、合同）与本复验实测零差异。

## 2. 与审计报告 §1–§3 逐项对照结论

- §1.3 逐事件矩阵：15/15 事件逐条核对一致（唯 24248–24255 时间以权威 UTC 更正）；完整链 24252→24255→24256→24259→24261→24262 顺序与身份核对无误。
- §2.3 证据复算：dbe3c6a3… 复算一致 ✓，同字节版本贯穿四次引用、无漂移。
- §3.4 正对照样本：P3-C 完整链在 apply/close 门禁下全链通过（closed/completed/COMPLETE 投影复现），作为 OBS-001 缺失链的对照样本成立。
- §5 Tester 站：本案例历史无 tester 站（复验确认）；本回执即整改卡 R3 的独立 Tester 补验证据。

## 3. 边界声明

- 本复验全程只读：仅产生 Tester 自身 agent.register 与 tester 租约 acquire/release（另有回执），未触碰任何代码、历史任务状态或写路径。
- 补验只证明 2026-12-16（daemon 权威时钟）能核验的范围；不追认 P3-C 当时已做 Tester。
- 时间标注均为 daemon authoritative_timestamp/event_at 的 UTC 换算；与审计报告的差异已如实列入 §1.3，未掩盖。
