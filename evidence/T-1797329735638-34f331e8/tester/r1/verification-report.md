# Tester 总报告 · T-1797389700468-db582ca4（R3 整改卡：三案例 Tester 站只读补验）

- Tester 五字段身份（全新，未复用任何历史身份）：agent_id=`workbuddy-r3-tester-20261215` / agent_instance_id=`workbuddy-r3-tester-inst-20261215` / session_id=`sess-r3-tester-20261215-01` / model_id=`Sage-S2.1-Flash` / role=`tester`（注册回执：`identity-register.json`）
- 复验方式（显式声明，AC-R3-2）：daemon 无原生 tester 路由（原生路由 executor→reviewer→adjudicator→complete）。本卡复验由独立 Tester 以独立 agent_id/instance/session 执行**同版只读补验**：不虚造 assignment、不虚构原生 Tester 站，结论以独立只读补验回执形式落盘。沿审计卡 T-1797329735638-34f331e8 tester/r1 先例模式。派工说明：executor/r1/tester-brief.md。
- 租约（CLI 通道，C-24 归一化 tester→executor 治理作用域）：`L-36c8df9758d1a865`，fencing=2，acquired 2026-12-16 06:06:45Z / released 06:52:22Z（回执：`lease-acquire.json`、`lease-release.json`；一次性 token 仅存于回执文件）。注：release 首次尝试因错误 cwd 报 E_PRINCIPAL_WORKSPACE_FORBIDDEN（无治理副作用），改在 C:/git_work/callwarden cwd 下成功；全程 CLI 通道，未用 MCP。
- 查询通道：daemon 只读 RPC（task.events / task.governance_projection.get / task.assignment.status / lease.list_events / task.contract_body.get，经 server.daemon_client.HttpDaemonRpcClient）+ 文件 SHA256 复算 + 源码只读 grep + git log 只读互证。脚本：`query_readonly_tester.py`、`register_identity_tester.py`（均落本目录）。
- 只读纪律（AC-R3-3）：全程未触碰任何代码、未改任何历史任务状态（三案例已 closed，未 reopen/apply/close/report/handoff/supersede）、未产生任何写路径事件。唯一治理写路径事件为 Tester 自身的 agent.register 与 tester 租约 acquire/release（各留回执）。未碰 executor/reviewer/adjudicator 目录。

## 1. 三案结论汇总

| 案例 | 任务 ID | 事件流 | 证据复算 | verdict | 租约 | assignment | 门禁语义 | 结论 |
|---|---|---|---|---|---|---|---|---|
| OBS-001 | T-1797319854579-97f1d64c | 11 条（24265–24292），24275–24289 空洞，全流仅 24274 一条 handoff_structured，reviewer_pass/adjudicator_accepted 可证明缺失 | evidence-summary.md 经 closeout 归档副本复算=008346a3…✓（原工作树 master-aa37a096 已删，事实已记录） | V-76700c4a07956b2f281bfb68 pass 09:01:51Z ✓ | executor L-4f7d34138b878442 fencing=1（实测 07:48:03–08:00:07Z）、reviewer L-e54a16ee4fbfd33a（08:56:13–09:03:30Z）、reviewer 作用域 L-a8786b04a3956dcf fencing=2（09:32:18–09:34:27Z）；无 tester 租约 ✓ | reviewer A-ffea942f28f39c65a673847a holder 全空（影子队列，24292 由 adjudicator 会话 sess-obs001-adjudicator-independent-1797325500 收口）；无 tester assignment ✓ | apply/close grep "handoff" 仅文档注释命中（:13），代码零命中；S3+S4+S6 结构核对复现审计 §3.2/§3.3 | 已证：缺两条正式交接仍 apply/close（代码实效）；差异：24269/24270 及 executor 租约时间笔误（详见案目回执 §1.3） |
| P3-D | T-1797319853748-666ccba4 | 15 条（24263–24294），24285/24288 两次 handoff 齐全 | 现文件 review-report-r1.md=fa856876…✓（=24288，后来回执版：第 81–88 行治理回执节引用 24285/V-f2955d81/L-1b9dc740 等后发事实；mtime 09:10:10Z 晚于 24285 约 46s）；**24285 旧版 ed1a3230… 可证明已被覆盖，全树无副本，缺口保留**；evidence-manifest.json=10a35b63…✓ | V-f2955d816c406ec24945e2b8 pass 09:08:26Z ✓ | executor×3（fencing 1→2→3）、reviewer L-1b9dc740883ed933（09:06:51–09:09:58Z）、adjudicator L-ade0ba1d5d02f679（09:32:37–09:33:59Z）、reviewer 作用域 L-3ccd144a55e7ac43 fencing=2（09:34:54–09:34:55Z）；无 tester 租约 ✓ | reviewer/adjudicator holder 全空；无 tester assignment ✓ | 同上（跨 handoff 哈希漂移 ed1a3230…→fa856876… 无门禁拦截，实测样本复现） | 已证：24288 可复算但为后来回执版、24285 缺口成立；差异：24277–24280 时间笔误、executor 前两次租约收尾事件类型措辞（expire）差异（详见案目回执 §1.3） |
| P3-C（对照样本） | T-1797300807963-f52d2118 | 15 条（24248–24262），完整链 24252→24255→24256→24259→24261→24262 | evidence-manifest.json=dbe3c6a3…✓，四次引用（24252/24255/24256/24259）同一字节版本无漂移 | V-a73e0926e0ca3535281d6f82 pass 05:20:54Z ✓ | reviewer L-e4476951327c3d86（04:49:38–05:37:16Z）、adjudicator L-eb0877c1c46efe33（06:38:19–06:38:21Z）、reviewer 作用域 L-d644896487caeebf fencing=2（06:39:12–06:39:16Z）；无 tester 租约 ✓ | reviewer/adjudicator holder 全空；无 tester assignment ✓ | 完整链在 apply/close 门禁下全链通过（正对照样本成立） | 已证：完整链样本成立；差异：24248–24255 时间笔误（详见案目回执 §1.3） |

三案共同结论：**历史当时均无 Tester 站**（无 tester assignment / tester lease / tester 事件 / tester 证据，复验确认审计 R3 结论）；本卡为整改卡补"今日独立 Tester 同版只读复验"证据，**不是给历史案例补站、不追认当时已做 Tester**。

## 2. 特别项复核结论

1. **事件 24269 权威时间**：authoritative_timestamp=1797320889.9353347 → **2026-12-15 07:48:09.935Z**（复算一致）。原审计报告所记 07:21:29 = **笔误**，已标注并采用权威 UTC（对照 R-F1 勘误卡背景）。旁证：executor 租约 acquire event_at 07:48:03Z 与 claim 07:48:09Z 时序自洽；审计所记租约止点 07:59:07Z 若成立则 handoff 24274（07:59:49Z）将落在租约外、与门禁矛盾，反证审计所记有误。
2. **P3-D 24285/24288 分别核算**：24285（ed1a3230…，09:09:24Z，绝对路径）——现文件复算失配，全树检索无旧版副本，**缺口保留，不拼凑、不以新版代替、不写回历史**；24288（fa856876…，09:32:37Z，相对文件名）——现文件可复算一致，但为后来回执版（第 81–88 行治理回执节实证），与 24285 分记不混同。两次 handoff 的 evidence_hash 漂移如实记录。

## 3. AC-R3-1～4 逐项结论

| AC | 要求 | 结论 |
|---|---|---|
| AC-R3-1 | 三案各一份独立 Tester 同版只读补验回执 | **满足**。obs-001/、p3-d/、p3-c/ 各含 re-verification-receipt.md（已证/无法复原/差异三类分记）+ 5 份原始导出（events/projection/assignment/lease-events/contract-body-raw.json）+ sha256sums.txt |
| AC-R3-2 | 身份/租约要求 + 复验方式显式声明 | **满足**。五字段全新身份（identity-register.json）；tester 租约 acquire/release 回执齐备（C-24 归一化已注明）；复验方式显式声明见本报告头部与 §1，引 tester-brief §1/§2/§10 |
| AC-R3-3 | 只读：不碰代码/历史状态/写路径 | **满足**。全程只读 RPC + 只读 grep + SHA256 复算 + git log 只读；唯一治理写路径事件为 Tester 自身 agent.register 与 tester 租约 acquire/release（各留回执）；未改任何代码/报告/历史任务 |
| AC-R3-4 | 同版证据 SHA256 复算 + 事件流核对 + 门禁语义复核，与审计报告 §1–§3 对照，差异清单零差异或列缺口 | **满足（含缺口与差异清单）**。SHA256 复算：OBS-001 008346a3…✓（经 closeout 归档副本）、P3-D fa856876…✓（后来回执版）/10a35b63…✓、P3-C dbe3c6a3…✓；事件流 41/41 事件逐条核对；门禁语义复现（apply/close 零 handoff 代码命中，S3/S4/S6 结构一致）；三案合同 rev1 hash 双读路径一致；code_revision 三案 git 互证一致。差异清单：审计报告时间标注笔误 6 组（OBS-001 24269/24270+executor 租约、P3-D 24277–24280、P3-C 24248–24255）、P3-D executor 租约收尾事件类型措辞差异——均如实记录、以 daemon 权威数据为准；证据缺口 1 项（P3-D 24285 旧版，永久保留） |

## 4. GAP / BLOCKED 清单

| # | 级别 | 项 | 说明 |
|---|---|---|---|
| GAP-1 | 证据缺口（永久） | P3-D 24285 旧版 review-report-r1.md（ed1a3230…） | 可证明已被覆盖、全树无副本。保留缺口，不拼凑、不写回历史；除非旧版原件重现，否则不可复原 |
| GAP-2 | 未观察到 | OBS-001 reviewer/adjudicator 会话报告文件；P3-C reviewer 独立报告文件 | 沿审计结论（R7）：指定证据树内检索无命中，不排除存放他处 |
| GAP-3 | 入口未暴露 | verdict 明细（phase 等） | verdict 写 task_verdict_events，不产生 task_events 行；仅 projection.verdicts[] 摘要可读（三案 verdict ID/overall/submitted_at 已读回核对一致） |
| DIFF-1 | 差异（已记录） | 审计报告时间标注笔误 6 组 | OBS-001 24269/24270（07:21:29→权威 07:48:09.935Z）及 executor 租约起止；P3-D 24277–24280（08:10:58/08:11:45→权威 08:37:38.613/08:38:25.970Z）；P3-C 24248–24255（12-14 07:26:47/07:41:23/07:59:47→权威 12-15 02:13:27.963/02:34:43.748/04:13:07Z）。均以 daemon authoritative_timestamp/event_at 为准，无 BLOCKED |
| DIFF-2 | 差异（已记录） | P3-D executor 前两次租约收尾事件类型 | 审计表述「holder_registration_missing 自动恢复」，事件表记 `expire`；措辞差异，fencing 1→2→3 与最终会话持有结论不变 |

无 BLOCKED 项：所有查询、复算、源码核对均成功；未发生影响结论的失败。

## 5. 补验边界声明

- 补验只证明 2026-12-16（daemon 权威时钟）能核验的范围：以今日可只读查询到的事件流、租约记录、冻结证据原件、源码为准。
- **不能追认三案例当时已做 Tester**：三案例 Tester 站缺失是审计已证结论（R3）。本卡是给整改卡（T-1797389700468-db582ca4）补 Tester 复验证据，**不是给历史案例补站**；本报告及三案回执均不构成"历史当时已有 Tester"的陈述。
- 与审计报告不一致的实测差异已如实列入 DIFF-1/DIFF-2 及各案回执 §1.3，未掩盖；时间标注均为 daemon 权威时间戳的 UTC 换算。
- 本报告不改变任何任务的 next_action、门禁与终态；补验通过仅代表今日核查充分。

## 6. 文件清单与 SHA256 索引（tester/r1/ 全树）

顶层文件：

| 文件 | SHA256 |
|---|---|
| identity-register.json | a2624ccde071d5406e7a9987c9f112409823f9fda8f6500018fc8f9192433b55 |
| lease-acquire.json | fd999b8c6d9f7b748b1922af127d46582cb5ba490df8c7121b6ee3b2d3006c0f |
| lease-release.json | aee59eddc1d897b1818877b54d22358742a2c2925aebafcc1622336d0bd13866 |
| register_identity_tester.py | c4a75907aabfbbb4d9d397bf01a77cbe1550f89c4cf874fbf7d3ecf1a419cdcd |
| query_readonly_tester.py | ca835da6618ea10fbdbce09088489eec5c24d35830a6c6a59bb8ec0947353139 |
| verification-report.md | （本文件，自引用不列） |

案目目录（各案 sha256sums.txt 覆盖目录内全部 6 个文件；sha256sums.txt 自身自引用不列）：

| 目录/文件 | SHA256 |
|---|---|
| obs-001/re-verification-receipt.md | 35712778d25c3049af9ca895143bef19a3e3e6b8f4c8c2dba165e2e0df6d4e58 |
| obs-001/events-raw.json | 10ddc9e3a510668ea3ac07140adb2aca7e09e0c18fc95b433c356dc114fa9afe |
| obs-001/projection-raw.json | c53c9a202b3acd66f8017d755093da3007baf8ad5a918d646df27b2c01a0e7e8 |
| obs-001/assignment-raw.json | f779dbca70a98b67e61cc97555227de01f05e1338ce7b86b6f75d8ee8fd4e8b1 |
| obs-001/lease-events-raw.json | d7a96d45a17e0389439fbf8a5d7710a1a47dec070732c33648536de02ba91d57 |
| obs-001/contract-body-raw.json | 7cdb98e9ddd4c0b512e3dae12f5ad941d48e1f81cebed397a182bae3b9c03cd1 |
| p3-d/re-verification-receipt.md | 04a04f390716323e275b31f6c89d197d5462c87ca9befd5b469abbedfc7fd1dc |
| p3-d/events-raw.json | 5a944f140aac7d07ba55a8acfe9808546437a23a7fb4477846f4d98cb81b2831 |
| p3-d/projection-raw.json | 39ca056d3c7b35b161c203adf50ec0fedff513b8d570605e2a3b67851d6cdf95 |
| p3-d/assignment-raw.json | 10815767e608312ec2c3bb1f52f3d9a038221811f1675b8bde82a640d8db59e2 |
| p3-d/lease-events-raw.json | da8861d0cb738737d8f63c5bfb6a73da0ec55aaf6d305df5c337b5a5601dea1e |
| p3-d/contract-body-raw.json | b3ab2bdaf014112e15bb575b508de453bf454c3f1cea716d6c3ebba6f4f3cdd0 |
| p3-c/re-verification-receipt.md | de390239c1f25e6c33dbcb182a644340ea3fd1a7e072d88d28872402e7e7bf34 |
| p3-c/events-raw.json | 35507f4407fb2e501ddb3c300dc5281b4cc1b20120b77d55852e6ba431853991 |
| p3-c/projection-raw.json | 6739f821213ed0d1a53188035772734e33fffb288d4571b845475f8570e65bb3 |
| p3-c/assignment-raw.json | ca967bfdf81f6fa2e84ad978057ea5ab7426896d8537ba9c1a54731745033846 |
| p3-c/lease-events-raw.json | 174f7e52c7bbb611f8e81813592031035d31bac04d12c686a5a792f9523480b2 |
| p3-c/contract-body-raw.json | 98ef534fbb02fe8573521b96cbcd488e410a0cf449f7236f4aca0749a35132f6 |

命名说明：派工说明 §8 将案内回执命名为 verification.md、原始导出置于 query-exports/ 子目录、清单命名为 SHA256SUMS；本落盘按执行指令采用 re-verification-receipt.md、原始导出直置于案目目录（events-raw.json / projection-raw.json / assignment-raw.json / lease-events-raw.json，另增 contract-body-raw.json）、sha256sums.txt。结构语义与说明 §8 一一对应，仅文件名/层级微调，特此注明。
