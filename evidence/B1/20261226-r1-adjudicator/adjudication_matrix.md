# B1 裁决矩阵 · 独立 Adjudicator 终审（T-1798280087755-42563be8）

- dispatch_id: DSP-B1-FIX-20261226-01-ADJ1
- task_id: T-1798280087755-42563be8 · step S-1798280238201-549cf244
- adjudicator identity: wb-adj-b1-42563be8-r1 / inst-wb-adj-b1-42563be8-20261226 / sess-wb-adj-b1-42563be8-20261226-r1（model sage-2.1-flash，role adjudicator）
- lease: L-804ec6f7786b6d80（外层 scope=reviewer，identity.role=adjudicator，fencing_counter=4，TTL 7200s）
- 结论: **接受 Reviewer PASS，apply/close 关单**
- 独立性: 与 executor（wb-exec-b1-42563be8-r1）、reviewer（wb-rev-b1-42563be8-r1）为不同 agent_id/instance/session，三方证据链互不借用

## 1. 投影复读（mutation recheck，本裁决会话 daemon 实时读回）

| 项 | 读回值 | 判定 |
|---|---|---|
| decision / action | READY / ADJUDICATE | 一致 |
| lifecycle / workflow | review / adjudication_pending | 一致 |
| review.state / verdict_id / findings_count | passed / V-709e12a829bcfed6b1e7b953 / 0 | 一致 |
| authorization | acting_role=adjudicator，lease_role=reviewer，lease_required+fencing_required=true | 一致 |
| assignment A-58be24c74c07d54ffea963a6 | queued，holder 三字段全空（无占用） | 一致，可领 |
| task_contract TC rev1 hash | sha256:c4c97c6d…d1ec | 与任务绑定一致 |

## 2. 逐条对齐（REQ → 卡片 → task_id → AC-id → evidence → 状态）

| # | REQ/AC 要求 | 卡片/task_id | AC-id | 证据（只读核验） | 状态 |
|---|---|---|---|---|---|
| 1 | B1 修复：显式 (name, meta) 取代 **kwargs 变参（AC-B1 条款 1） | B1 修复卡 / T-1798280087755-42563be8 | AC-B1 条款 1 | 候选 diff 仅 tests/test_http_compat_read_cutover.py +5/-1：tool_capture(name=None, meta=None)，无 VAR_KEYWORD（reviewer r05 负向签名断言 + tester neg1 双重实证） | 闭环 |
| 2 | 先复现 TypeError，逐名复验 4 用例，全文件 10 项（w3_live 三项真实进程） | 同上 | AC-B1 条款 2 | reviewer 同版复跑逐名 4/4、全文件 10/10（r04）；tester 同版独立复跑 4/4、10/10，t03 harness 实测树内 cw-daemon.exe sha256=2ee78746… 一致、w3_live 三项真实进程零跳过 | 闭环 |
| 3 | 未知关键字仍拒绝；伪路由/错误路由检出；daemon 缺失 fail-closed；禁 SQLite 回落；禁改产品注册 | 同上 | AC-B1 条款 3 | reviewer 独立负向 7/7（r05）；tester 独立负向 5/5（t04）：neg1 TypeError 拒绝吞参、neg2 伪路由注入被源码断言检出且真实模块干净、neg3 E_HTTP_MANIFEST_MISSING 无 get_db 门面 | 闭环 |
| 4 | 六条件判据（命令真实执行/同版代码/原始输出在档/正负例齐备/无跳过回落/结论可复现） | tester 验收 DSP-B1-FIX-20261226-01-TEST1 | AC-B1 六条件 ①-⑥ | tester ac_b1.md 六条件 6/6 PASS；候选文件 sha256=4660086a… 与 executor manifest 登记值一致（同版确认）；全部日志普通文件在档 | 闭环 |
| 5 | Reviewer 同版 PASS（verdict 绑定、findings 处理） | reviewer DSP-B1-FIX-20261226-01-REV1 | verdict V-709e12a829bcfed6b1e7b953 | daemon 投影 review.state=passed、findings_count=0；reviewer manifest（sha256=f40c5584…）结论 pass、产物 sha256 与归档一致 | 闭环 |
| 6 | 角色与独立性（adjudicator 独立于 executor/reviewer） | 本卡独立注册 | — | 本 adjudicator 五字段身份与 executor/reviewer 完全不同；只读核验，未借用他人身份/租约 | 闭环 |
| 7 | 租约/fencing 在位、投影一致 | 本裁决会话 | — | lease L-804ec6f7786b6d80 fencing=4 在位；apply/close 前后均实时读回投影 | 闭环 |

## 3. 治理披露（如实记录）

- **evidence_hash 漂移**：reviewer handoff envelope（he-db4030deaaa8b4dfdf6f4796）提交时点绑定的 evidence_hash 指向旧版 manifest（sha256:1f3238a2…），随后 manifest 被 finalize 改写（现 f40c5584…）。核验以 verdict V-709e12a + 现版 manifest 为准；该漂移属 finalize 时序产物，未影响 verdict 有效性（verdict 绑定 finalize 后版本），作为披露项记录，不阻断关单。
- **相邻缺陷（不阻断，另立卡）**：tests/test_query_stats_rpc_http.py 12 failed，同款 _register_tools 旧替身 TypeError: meta，白名单外预存在（reviewer r06 定性，owner_route=executor），建议另立修复卡。

## 4. 裁决结论

REQ→AC 逐条闭环，无断链；同版 PASS + 六条件验收 + 独立性 + 租约 fencing 全部核验通过。**实体裁决：接受（ACCEPT）**。

## 5. 关单阻断（E_* 保留现场，如实回传）

apply 尝试（lease L-804ec6f7786b6d80，fencing=4，identity.role=adjudicator）被 daemon 结构化拒绝：

```
E_REVIEWER_PASS_HANDOFF_REQUIRED: 任务 T-1798280087755-42563be8 处于 review 态且
verdict V-709e12a829bcfed6b1e7b953 无对应 reviewer_pass handoff_structured 事件
（OBS-001 型缺正式交接），禁止 apply/close
```

**根因（只读取证，governance.db task_events/task_verdict_events）**：
- verdict V-072ddeda2f28890b8f26f9ba（event 25619，req-…-verdict-1）→ handoff_structured event 25621（req-…-handoff-3，source_verdict_id=V-072ddeda）→ assignment completed（event 25622）→ adjudicator assignment queued（event 25623）。
- 其后 reviewer 提交**第二条 verdict V-709e12a829bcfed6b1e7b953**（event 25628，req-…-verdict-3，绑定 finalize 后 manifest f40c5584…，即现行投影绑定的 verdict），但**未再提交对应 reviewer_pass handoff**——handoff envelope 仍绑定旧 verdict V-072ddeda。
- 现行链门禁（rust_ext task_collab_review_gate.rs verify_reviewer_pass_chain）要求 reviewer_pass envelope 的 source_verdict_id 精确绑定**当前** verdict（V-709e12a），故链断。

**豁免路径已探明不可用**：携带 gov_handoff_exemption 探测 → `E_EXEMPTION_NOT_ELIGIBLE`（本次 review 进入时刻 1798296883.99 晚于 workspace 门禁界线 1798041489.33，界线后任务必须完成完整正式交接链，不得豁免）。

**唯一修复路径（须由 reviewer 执行，adjudicator 不得代借 reviewer 身份）**：
1. reviewer（wb-rev-b1-42563be8-r1 / inst-wb-rev-b1-42563be8-20261226 / sess-wb-rev-b1-42563be8-20261226-r1）以 reviewer 作用域租约重新提交 reviewer_pass handoff（新 request_id，如 rq-DIS-B1-42563be8-R1-20261226-handoff-4；evidence_hash 指向现版 manifest sha256:f40c5584…）——daemon 会将其绑定到当前 verdict V-709e12a；
2. 本 adjudicator（新会话）提交 adjudicator_accepted handoff（adjudicator→complete）；
3. 随后 apply/close 即可走通（本会话已验证租约/fencing/身份路径可用，仅缺链上环）。

本 adjudicator 已完成：注册、reviewer 作用域租约 L-804ec6f7786b6d80（fencing=4）、实体裁决（接受）、矩阵取证；apply/close 未落账，任务保持 review/adjudication_pending 原状，lease 用毕释放。
