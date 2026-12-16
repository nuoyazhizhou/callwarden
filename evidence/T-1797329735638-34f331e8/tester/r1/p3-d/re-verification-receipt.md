# P3-D 复验回执 · T-1797319853748-666ccba4

- Tester：workbuddy-r3-tester-20261215 / inst workbuddy-r3-tester-inst-20261215 / sess sess-r3-tester-20261215-01 / Sage-S2.1-Flash / role=tester（独立身份，daemon 无原生 tester 路由，本回执为独立只读补验，非历史站补建）
- 复验时间：2026-12-16（UTC，daemon 权威时钟）；查询通道：daemon 只读 RPC（task.events / task.governance_projection.get / task.assignment.status / lease.list_events / task.contract_body.get）+ 文件 SHA256 复算 + 全树检索
- 版本钉住：候选提交 `160c2c0b8a82d7bd3c74dbf0672dd36eb0e8b9e0`（git log --grep=T-1797319853748-666ccba4 命中 "Merge P3-D context session tool (isolated worktree candidate)"，git rev-parse 全长一致）；verdict `V-f2955d816c406ec24945e2b8`；合同 `TC-T-1797319853748-666ccba4` rev1 `sha256:70d7b7d93e903b930d46bdb901969b1cdac14df3c9e126045875c012a1b25391`（task.contract_body.get 与 projection.task_contract 双路径读回一致）

## 1. 逐项判定表

### 1.1 已证（今日可核验范围内成立）

| # | 项 | 实测 | 判定 |
|---|---|---|---|
| 1 | 事件流区间 | task.events 返回 15 条：24263/24264/24267/24268/24277/24278/24279/24280/24285/24286/24287/24288/24289/24293/24294，覆盖 24263–24294 全序列（区间内其余 event_id 属其他任务） | ✓ 与审计 §1.2 一致 |
| 2 | 事件 24285（reviewer_pass） | 09:09:24.046Z，role=reviewer，session=`workbuddy-p3d-reviewer-r1-sess-8f3c21`，outcome=reviewer_pass，evidence_path=绝对路径（…/P3-D/evidence/T-1797319853748-666ccba4/review-report-r1.md），evidence_hash=`ed1a3230010b0e846e715c07882ed3dd664972216b4099223d0ab60e98c79b73` | ✓ 事件行与审计记载一致 |
| 3 | 事件 24288（adjudicator_accepted） | 09:32:37.393Z，role=adjudicator，session=`workbuddy-p3d-adjudicator-r1-sess-a1f4927b`，outcome=adjudicator_accepted，evidence_path=`review-report-r1.md`（**相对文件名**），evidence_hash=`fa8568765561904f8f6cc14e4ebb48b4bceabe9efcf52d4dcdf305d0e04de645` | ✓ 事件行与审计记载一致（相对路径问题复现） |
| 4 | 24288 证据复算 | 现文件 `…/P3-D/evidence/T-1797319853748-666ccba4/review-report-r1.md` SHA256=`fa856876…de645` = 24288 记录值 ✓；但该版本为**后来回执版**：全文 88 行，第 81–88 行「治理回执」节引用 event 24285、verdict `V-f2955d81…`、lease `L-1b9dc740…` 等 24285 之后（或当时）才发生的事实，证明该节为后来追加；mtime 2026-12-15 01:10:10 PST（=09:10:10Z），晚于 24285（09:09:24Z）约 46 秒 | ✓ 可复算但须注明为后来回执版（与 24285 分别核算，不混同） |
| 5 | 24285 证据缺口 | 现文件复算=fa856876… ≠ ed1a3230…；全树检索 `ed1a3230010b…` 仅命中文字引用与查询导出（本卡 events-raw.json、审计报告快照、先例卡 tester/executor 导出、报告自身治理回执节），**无任何文件内容复算为旧版哈希** | **缺口保留：24285 旧版原件可证明已不存在（被覆盖），不拼凑、不以新版代替、不写回历史** |
| 6 | evidence-manifest.json（24277 引用） | SHA256=`10a35b636faee3da0e98bc818c2ef9060df1589d6480f50fe6a3eaaccb51c6c4` = 24277/24280 记录值 | ✓ 复算一致 |
| 7 | verdict | projection.verdicts[] = V-f2955d816c406ec24945e2b8，overall=pass，submitted_at 1797325706.0 → 09:08:26Z；报告自述 phase=blind_first_pass（现文件 :84） | ✓ 与审计一致 |
| 8 | 租约（lease.list_events 实读） | executor×3：fencing 1（07:45:20 acquire→07:45:48 expire）、2（07:45:48 acquire→07:46:05 expire）、3（07:46:05 acquire→08:38:36 release，最终会话 …-sess-39b9f6e290c2）；reviewer `L-1b9dc740883ed933` fencing=1（09:06:51–09:09:58Z，workbuddy-p3d-reviewer-r1，verdict 09:08:26Z 与 handoff 24285 09:09:24Z 均在期内 ✓）；adjudicator `L-ade0ba1d5d02f679` fencing=1（09:32:37–09:33:59Z，24288 在 acquire 时刻 ✓）；reviewer 作用域 `L-3ccd144a55e7ac43` fencing=2（09:34:54–09:34:55Z，workbuddy-p3d-adjudicator-r1，apply 24293/close 24294 均在期内 ✓）；**全租约流无 tester 租约** | ✓ 与审计一致（executor 前两次租约以 expire 事件收尾，审计表述为 holder_registration_missing 自动恢复，事件类型名措辞差异见 §1.3） |
| 9 | 合同 | rev1、hash 70d7b7d9…，双读路径一致 | ✓ 与审计一致 |
| 10 | assignment | executor `A-27b8503af04913bf21ecfc8d` 有 holder（sess …-39b9f6e290c2）；reviewer `A-683d4a90cb49bb31da9897e3`、adjudicator `A-e5f6fddda76f26b84e412451` holder 全空、claimed_at=null（adjudicator 队列 source_event_id=24285，由 reviewer 会话代排队）；**无 tester assignment** | ✓ 影子队列复现 |
| 11 | 角色/会话独立性 | executor（workbuddy-p3d-executor-20261214）/ reviewer（workbuddy-p3d-reviewer-r1）/ adjudicator（workbuddy-p3d-adjudicator-r1）三组 instance/session 均不同 | ✓ |

### 1.2 无法复原（缺口，如实保留）

| # | 项 | 说明 |
|---|---|---|
| 1 | **24285 对应旧版报告正文（ed1a3230…）** | 可证明已不存在（被覆盖）。全树无副本。本复验不覆盖、不拼凑、不写回历史；24285 事件本身的治理效力不受影响（verdict provenance 由 daemon 在 handoff 时校验通过），但该次 handoff 引用的报告正文不可再复算 |
| 2 | 历史当时 Tester 站 | 本案例历史无 tester assignment/lease/事件/证据（审计 R3 已证事实）。本卡只补"今日独立 Tester 只读复验"证据，**不追认历史案例当时已做 Tester** |

### 1.3 差异（与审计报告不一致的实测，如实记录）

| # | 项 | 审计报告所记 | daemon 实测（权威） | 判定 |
|---|---|---|---|---|
| 1 | 事件 24277/24278/24279 时间 | 08:10:58 | **08:37:38.613Z**（authoritative_timestamp 实读） | 审计时间标注笔误；以权威 UTC 为准。旁证：reviewer assignment queued_at=1797323858.613464（=08:37:38.613Z）与事件行同源 |
| 2 | 事件 24280 时间 | 08:11:45 | **08:38:25.970Z** | 同上；executor lease release 08:38:36 紧随其后，时序自洽 |
| 3 | executor 前两次租约收尾事件类型 | 「因 holder_registration_missing 自动恢复」 | 事件类型为 `expire`（07:45:48 / 07:46:05） | 措辞差异（审计为机理描述、事件表记 expire），不影响 fencing 1→2→3 与最终会话持有的结论 |

除上述三项外，审计 §1.2/§2.1/§2.2/§3 对 P3-D 的其余记载与本复验实测零差异（含 24285/24288 证据核算、verdict、reviewer/adjudicator/reviewer 作用域租约、assignment、相对路径问题）。

## 2. 与审计报告 §1–§3 逐项对照结论

- §1.2 逐事件矩阵：15/15 事件逐条核对一致（唯 24277–24280 时间以权威 UTC 更正）。
- §2.1：24285 旧版缺失=缺口，复验确认（全树检索无副本）；本回执保留缺口，不拼凑。
- §2.2：24288 可复算但为后来回执版，复验确认（现文件第 81–88 行治理回执节为实证；相对文件名 evidence_path 复现）；两次 handoff evidence_hash 漂移（ed1a3230…→fa856876…）如实分记，未混同。
- §3.1/§3.4：reviewer_pass verdict provenance 校验、adjudicator_accepted stepless 检查等门禁结构沿审计结论；跨 handoff 哈希漂移无门禁的结论由 24285→24288 实测样本再次确认。
- §5 Tester 站：本案例历史无 tester 站（复验确认）；本回执即整改卡 R3 的独立 Tester 补验证据。

## 3. 边界声明

- 本复验全程只读：仅产生 Tester 自身 agent.register 与 tester 租约 acquire/release（另有回执），未触碰任何代码、历史任务状态或写路径；未对 review-report-r1.md 做任何修改。
- 补验只证明 2026-12-16（daemon 权威时钟）能核验的范围；不追认 P3-D 当时已做 Tester。
- 24285 缺口为永久性证据缺口（除非旧版原件重现），本回执不以任何方式填补或淡化。
