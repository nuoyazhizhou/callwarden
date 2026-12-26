# T-1797300767880-a0067788 Adjudication Matrix（同版复核矩阵）

- 任务: `T-1797300767880-a0067788`「[CG-D3-HO] 交接 DA/R4 未完成治理与外部失败修复」
- 唯一 step: `S-1797300767903-a165c96c`（handoff 接收核验）
- Adjudicator: `wb-adj-t1797300767880-ho-r1` / `inst-wb-adj-t1797300767880-ho-r1-20261226` / `sess-wb-adj-t1797300767880-ho-r1-20261226-25da`（全新独立会话，sage-2.1-flash，role=adjudicator）
- 裁决日期: 2026-12-26
- 待裁 verdict: `V-eee76526db5427abe8ddc639`（Reviewer 柯明察 wb-rev-t1797300767880-ho-r1，blind_first_pass，PASS，3 findings）
- 裁决脚本: `a20_independent_checks.py`（32 项机器断言全 PASS，原始输出见 `raw/a08_independent_checks.json`）

## 1. 投影复读（daemon 权威，非缓存）

| 项 | 值 | 断言 |
|---|---|---|
| lifecycle_status / workflow_status | `review` / `adjudication_pending` | ✅ |
| decision / action / next_action | `READY` / `ADJUDICATE` / `adjudicate_current_verdict` | ✅ |
| review.state / verdict_id / findings_count | `passed` / `V-eee76526db5427abe8ddc639` / `3` | ✅ 与Reviewer回执同版 |
| authorization | acting_role=**adjudicator**，lease_role=**reviewer**（apply/close 外层作用域），lease_required=true，fencing_required=true | ✅ |
| task_contract | `TC-T-1797300767880-a0067788` rev1 sha256:06857044…17193 | ✅ 与派工一致 |
| role_contract | `rcl-T-1797300767880-a0067788-adjudicator` / `rcr-…-adjudicator-r1` rev1 sha256:3a0004bb…b21b25，skill_id=none，prompt_template_id=cw.aprime.adjudicator.startup.v1 | ✅ 与派工一致 |
| inbound_handoff | `he-fef5c71eb9c9a4934d212925`，from=reviewer，outcome=reviewer_pass，request_id=`rq-t1797300767880-ho-rev-handoff-2`，step_id 匹配，matches_current_routing=true | ✅ |
| blocking_conditions / blocking_reasons | 均 `[]` | ✅ |

## 2. 步骤门禁

- Progress **1/1 (100.00%)**；Steps(1)：`#0 [done] handoff`（`cw task show` 原文 `raw/a06_task_show.txt`）。
- 无 `pending` / `blocked` / `failed` 步骤；无子任务。
- stepless 断言：本任务 step_id 唯一且 done，满足关单门禁「无未完成步骤」。

## 3. 独立性核验（三棒 instance + session 互不相同）

| 棒 | agent_instance_id | session_id | 证据来源 |
|---|---|---|---|
| Executor | `inst-wb-exec-t1797300767880-ho-r1-20261226` | `sess-wb-exec-t1797300767880-ho-r1-20261226-h0a1` | v1/raw/05 回执 + daemon event 25541 |
| Reviewer | `inst-wb-rev-t1797300767880-ho-r1-20261226` | `sess-wb-rev-t1797300767880-ho-r1-20261226-c7d2` | r90 manifest + daemon events 25542/25544 |
| Adjudicator（本棒） | `inst-wb-adj-t1797300767880-ho-r1-20261226` | `sess-wb-adj-t1797300767880-ho-r1-20261226-25da` | raw/a01_register_receipt.json（daemon 注册回执） |

- 3 instance 互不相同、3 session 互不相同（机器断言 c2/c3）。
- daemon `task.events` 15 条事件中 executor/reviewer session 与证据文件逐一吻合（c4）；本 adjudicator session 不出现在任何先前事件中（c5）——确为全新会话。

## 4. Reviewer 证据抽查（不直接采信，全部独立复算）

| 项 | 复核方法 | 结果 |
|---|---|---|
| r40 verdict 与投影同版 | verdict_id/findings_count/overall/task_event_id=25542/request_id 断言 | ✅ d1 |
| reviewer_pass handoff（event 25544） | r40 SUCCESS attempt event_id=25544、request_id=`rq-t1797300767880-ho-rev-handoff-2`、persisted=true，与 daemon event 25544 一致 | ✅ d2/d3 |
| reviewer lease 已释放 | r40 final release：`L-bbd471329d4c475b` fencing=4 released；daemon `lease.status` 实时复读同值 | ✅ d4/f1 |
| r90 manifest 完整性 | 文件 sha256 复算 = `87a1aff1…cfe01`（= view_manifest_hash = handoff evidence_hash） | ✅ d5 |
| r90 manifest 内 11 文件 | 逐一 sha256 复算，0 mismatch | ✅ d6 |
| canonical 提交白名单 | `373aff41`（12 文件）+ `30af7ca3`（4 文件）`git show --name-only` 全部位于 `evidence/T-1797300767880-a0067788/` 前缀内，0 越界 | ✅ d7 |

## 5. Executor 证据抽查

| 项 | 复核方法 | 结果 |
|---|---|---|
| manifest 完整性 | `v1/manifest.json` 文件 sha256 复算 = `7265a388…1862d`（= daemon event 25541 evidence_hash = reviewer handoff 所引 executor manifest 哈希） | ✅ e1 |
| manifest 内 7 文件 | 逐一 sha256 + bytes 复算，0 mismatch | ✅ e2 |
| handoff 证据绑定 | daemon event 25541 evidence_path/evidence_hash 与 manifest 实际值一致 | ✅ e3 |
| 交付实质 | handoff-receipt.md：7/7 交接任务状态一致；runtime SHA-256 实测 1BF94690…BFD3B3（交接单 6389EC4E… 为 stale fact）；DA capture-diff scan 7 quality pass 0 findings；R4v4 E_TASK_WORKSPACE_UNBOUND 精确复现无写入 | ✅ 复读核对 |

## 6. 无在办租约

- daemon `lease.status`：最新租约 = reviewer `L-bbd471329d4c475b`（fencing=4），status=**released**（released_at 1798283557.0）。
- executor 租约 `L-61eb8dcd39b87b60`（fencing=1）：addendum 权威记录 status=**released**（released_at 1798281770.0）。
- 投影 `blocking_conditions=[]`——daemon 在存在 active lease 时会投影阻塞条件（Executor addendum 中有先例），当前为空，交叉印证无在办租约。

## 7. Reviewer 3 条 findings 非阻断判定

| # | severity | finding（owner_route） | Adjudicator 判定 |
|---|---|---|---|
| 1 | warn | owner_route=executor：台账 e144eb8f 条目 evidence_path 指向 manifest.json 但 evidence_sha256 实为 handoff-receipt.md 哈希 | **非阻断**。daemon 权威绑定正确（task_events 25541 的 evidence_path=manifest.json、evidence_hash=7265a388… 与 manifest 实际复算一致）；仅台账 side-record 元数据瑕疵，证据链权威绑定不受影响。留作 executor 后续台账维护项。 |
| 2 | info | owner_route=executor：raw/05 lease 请求 role=implementer 与响应 role=executor 不一致 | **非阻断**。差异已由 Executor 如实记录；daemon 权威事件（25533-25541）与 addendum lease_release 显示租约完整走完 acquire→claim→report→handoff→release 且 role=executor，无治理影响。 |
| 3 | info | owner_route=planner：交接单三处 stale fact（runtime hash/master HEAD/skill_id），建议交接模板加「事实以 daemon 现场复读为准」条款 | **非阻断**。Executor 已逐条标注并以 daemon 实测为准（handoff-receipt.md §2 对照表 #8、补充 stale facts 节、raw/05 E_CONTRACT_SKILL_MISMATCH resolution），未造成后果；属交接模板改进建议，不属本卡交付缺陷。 |

三条均无 `blocking=true` 语义，均不影响本卡交付；继续按 PASS 关单。

## 8. 同版复核补充（Reviewer 结论抽查）

- Reviewer 独立复算结论（7/7 任务状态一致、runtime SHA-256=1BF94690…BFD3B3、manifest 两树复算一致、5 提交全白名单、空 changes/skill_id=none/canonical 归档合规）已抽查关键项：manifest 哈希两树复算（d5/e1）、提交白名单（d7）、runtime stale fact 在 handoff-receipt.md §2 #8 有实测记录——与 Reviewer 结论一致。
- Reviewer 的 `rq-t1797300767880-ho-rev-handoff-1` FAIL-CLOSED（E_REVIEW_EVIDENCE_MISSING 证据路径为目录 → 改文件原件；同 ID 重试触发 E_REQUEST_ID_REUSE_MISMATCH → 换新 ID 成功）：与 daemon 去重保护设计一致，属合规恢复，不影响 verdict 有效性。

## 9. 裁决结论

**ACCEPTED**。门禁全部满足：投影 READY/ADJUDICATE 同版、唯一 step done、三棒独立、Reviewer PASS 同版有效、证据哈希全部复算一致、无在办租约、无阻塞、3 findings 均非阻断。转入受保护 apply/close（外层 reviewer 作用域 + identity.role=adjudicator）。

## 10. 本目录证据清单

| 文件 | 内容 |
|---|---|
| `a10_register_recheck.py` | 身份注册 + prompt bundle + 初始投影存档 |
| `a20_independent_checks.py` | 32 项独立复核机器断言（本矩阵的执行体） |
| `raw/a01_register_receipt.json` | daemon 注册回执 |
| `raw/a02_prompt_bundle.txt` | role prompt bundle（12116 bytes） |
| `raw/a03_projection_initial.json` | 初始投影 |
| `raw/a04_task_events.json` | daemon task.events 全量 15 条 |
| `raw/a05_projection_recheck.json` | 复核时投影复读 |
| `raw/a06_task_show.txt` | cw task show 原文（Progress 1/1） |
| `raw/a07_lease_status.json` | lease.status 实时复读（reviewer released） |
| `raw/a08_independent_checks.json` | 32 项断言结果汇总 |
| `manifest.json` | 本目录全证据清单 + sha256 |
