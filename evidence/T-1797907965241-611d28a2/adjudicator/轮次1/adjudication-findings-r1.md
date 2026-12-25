# G4-STREAM-BARRIER · Adjudicator 裁决核验报告（轮次 1 · 第一段）

- task_id: T-1797907965241-611d28a2
- step_id: S-1797908016994-d3c3b878
- dispatch_id: REQ15-G4-STREAM-BARRIER-611d28a2
- assignment_id: A-cffcd8278b83851b564e03fa（adjudicator / queued，来源事件 25142 / req-g4-reviewer-handoff-r1）
- 裁决官: 裴定论（wb-adj-g4-611d28a2 / inst-wb-adj-g4-611d28a2-20261222 / sess-wb-adj-g4-611d28a2-20261222-c8fe6ca5 / workbuddy / adjudicator）
- 核验日期: 2026-12-22
- 候选树: C:/Users/wanpi/.codex/worktrees/g4-stream-barrier-611d28a2/callwarden（分支 codex/g4-stream-barrier-611d28a2）

## 结论：门禁全过，写 adjudicator_accepted（第一段；apply/close 留待主理人回读批准后的第二段）

## 0. 绑定与身份

- daemon 授权投影（task next-action --json，2026-12-22 实读）：lifecycle=review、workflow=adjudication_pending、current_role=adjudicator、next_action=adjudicate_current_verdict、decision=READY、action=ADJUDICATE、blocking_reasons=[]；authorization.acting_role=adjudicator、lease_role=reviewer、lease_required=true、fencing_required=true；allowed_paths=final review and protected task finalization within daemon authority；forbidden_paths=production edits; local SQLite fallback; status forgery。与派工绑定逐字一致。
- Task Contract：TC-T-1797907965241-611d28a2 rev1 sha256:c53f92b32992437ab21b47fc325d0f69deaaf8b9884d251b6abfa4537fc7073c（contract-show 实读，验收条款与冻结 gates.json 逐条一致：G4-1/G4-2/G4-3/C1/C2）。
- Adjudicator Role Contract：rcl-T-1797907965241-611d28a2-adjudicator rev1（rcr-T-1797907965241-611d28a2-adjudicator-r1）sha256:aecf02d22d60e8b18209ba4476b787671e89e10e1b48c115e60d98efc50b6f4c，模板 cw.aprime.adjudicator.startup.v5（next-action 实读一致）。
- 本棒身份新注册（agent.register 回执 identity-register.json）：五字段齐全，与 executor（wb-executor-g4-611d28a2 / inst-wb-executor-g4-611d28a2-20261222 / sess-wb-executor-g4-611d28a2-20261222）、reviewer（wb-reviewer-g4-611d28a2 / inst-wb-reviewer-g4-611d28a2-20261222 / sess-wb-reviewer-g4-611d28a2-20261222）及 daemon 全部已注册身份零重叠；tester 为树外验收（daemon 无 G4 tester 注册行，无五元组可撞）。

## 1. 同版 HEAD 与干净树（实读）

- `git rev-parse HEAD` = f1318e797082b58214f99cf06c9f4c2dce7d0f24（Reviewer 盲审 PASS 同版、Tester 锁定同版）。
- `git status --porcelain` = 空（干净），分支未切。
- 两目标文件 SHA256：task_collab_review_evidence.rs=cfd2e1fc…92d0、task_collab_tests_receipt_proof.rs=6b034e8d…601c，与 canonical@f1318e79 blob、Tester gate-observe/positive-evidence/ 副本三方一致。

## 2. Reviewer PASS verdict 同版有效（独立复核 daemon verdict ledger）

- task_verdict_events.id=1391：verdict_id=V-5ed054de3eab05bc67333281、phase=blind_first_pass、overall=pass、normalization=verdict-normalization/v1（governance-projection 显示 state=verdict-normalization/v1、revoked=False）。
- 同版绑定：contract_id=TC-T-1797907965241-611d28a2 rev1、contract_hash=sha256:c53f92b3…7073c（与绑定一致）、snapshot_id=907e2a2288309637（与 executor 两步 report 事件 25133/25136 及 reviewer handoff 25142 的 snapshot 一致）、step_id=S-1797908016994-d3c3b878、workspace_id=1。
- Reviewer 身份（verdict reviewer_identity 实读）：wb-reviewer-g4-611d28a2 / inst-wb-reviewer-g4-611d28a2-20261222 / sess-wb-reviewer-g4-611d28a2-20261222 / sage-2.1-flash / reviewer，request_id=req-g4-reviewer-verdict-r1；与 Executor 五元组零重叠，与本棒零重叠。
- clause_results 5/5 pass（G4-1、G4-2、G4-3、C1、C2）；findings 2 条均为 suggestion、owner_route=executor、非阻断（wait_for_path 30s 与 RELEASE_WAIT 60s 不对称；first_chunk=262144 隐含满读假设），与本卡 AC 无冲突，保留为后续整改建议。

## 3. 事件账本入账（task.events 实读）

| event_id | reason_code | 要点 |
| --- | --- | --- |
| 25127 | created | 建单 |
| 25128 | assignment_queued | executor A-35738ee31227503f684fb7f6 |
| 25133 | reported | step S-…-d3c29f38 完成，snapshot_id=907e2a2288309637，session=sess-wb-executor-g4-611d28a2-20261222 |
| 25136 | reported | step S-…-d3c3b878 完成（in_progress→review），snapshot 同上，evidence=executor-manifest-r1.md sha256:aabd4a51…0bf4 |
| 25138 | handoff_structured | executor_ready_for_review，request_id=req-g4-exec-handoff-r1，handoff_event_id=he-c038ec1d7364c3ff2b9ccc15，fencing=1 |
| 25142 | handoff_structured | reviewer_pass，request_id=req-g4-reviewer-handoff-r1，handoff_event_id=he-18ab239c101838d21f7e9eaf，source_verdict_id=V-5ed054de3eab05bc67333281，snapshot=907e2a2288309637，evidence=reviewer/轮次1/manifest.sha256 sha256:42bc7e1b…77f39，fencing=2 |
| 25143 | assignment_completed | reviewer A-90cbd2c4dfd9e3f6be964b20 |
| 25144 | assignment_queued | adjudicator A-cffcd8278b83851b564e03fa（本棒排棒，status=queued 实读一致） |

## 4. Tester 证据逐 AC 复核（N/A 不算绿；本卡 AC 无 N/A）

- **G4-1（序列证明）**：源码抽核 task_collab_tests_receipt_proof.rs 组3——断言 .g4paused 内容 `precheck_len=8388608,first_chunk=262144`（预检 8 MiB → 首个非空块完成）→ 追加 1 字节并 sync_all → 写 .g4release 释放读者 → join 断言 Err(E_EVIDENCE_SIZE_LIMIT) 且 message 含 8388609（恰读限额+1）→ 文件终态恰为限额+1。单次运行、无 sleep、无重试。机报：r2proof 串行 6 passed（40.80s）、并行 6 passed（16.50s），含该测试逐名 ok。
- **G4-2（三组实证）**：组1 等值不追加完整读且逐字节一致（control==exact）；组2 预存+1 仅 metadata 预检拒绝（.g4precheck=`precheck_len=8388609`、无 .g4paused、无首块事件）；组3 读中增长仅流内拒绝；两拒绝均 E_EVIDENCE_SIZE_LIMIT。转红路径：GATE-B 证伪（去 pause 钩子复跑 exit 101，falsify-nohook-r2proof.log）证明测试真实依赖观测点。
- **G4-3（隔离与回归）**：线程隔离（独立 reader 线程 + wait_for_path 30s 有界等待 + release 信号 + join）；串行/并行各预定一次均 6/6；locked82 --exact 82 passed / 0 failed / 0 ignored（expected76 76 + receipt_proof 6）；全库 --lib 串行差集（2905=2905）：新增失败=0、新增忽略=0、候选失败集 ⊂ 基线失败集（6 个 resolved 为 git 环境差异，源文件两版逐字节一致）；正常构建无钩子（nohook-strings-check：cw-daemon.exe 中 .g4precheck/.g4paused/.g4release/g4-stream-barrier 字面量均 absent）；生产函数签名与逻辑零变化（diff 仅 cfg(test) 钩子 + 测试文件，read_evidence_bytes 预检与有界流式读生产逻辑未动）。
- **C1（单树单步一文件、旧用例保留）**：`git diff --stat 32d10b8..f1318e79` 仅两白名单文件（+91/-0、+139/-64）；每提交恰一文件（b4872877 / f1318e79）；旧 6 个 r2proof 测试名集合基线 vs 候选 diff 为空（逐名保留）；frozen-pername-82.txt 锁定 82 名。
- **C2（按 test-plan 签字、机报一致）**：tester-verdict-r2.md 逐条签字；GATE-A report-positive.json status=PASS 9/9，plan_sha256=62bc5409…b27a 与 plan-positive.json 实算一致、run_sha256=a22e3608…a8bc 与 positive-evidence/run.json 实算一致；GATE-B report-negative.json status=FAIL（预期证伪），plan/run sha256（268bc559…f6cae / 855e8939…2016）与 negative-evidence/run.json 实算一致；run.json binding（candidate_commit=f1318e79、contract_sha256=c53f92b3、verdict_id=V-5ed054de3eab05bc67333281、reviewer_pass_event_id=25142）与权威绑定一致；观察器仅离线辅助，语义/顺序/隔离由源码与机报独立核验。
- **N/A 检查**：本卡五条 AC 均有实证，无 N/A。F2 的 17 个 Python 用例与 G3 的 24h 到期验属边界外未验项（tester-verdict 明示不归本棒），不参与本卡充绿。

## 5. 证据清单完整性（复算）

- reviewer/轮次1/manifest.sha256：自哈希=42bc7e1b397edc94c9250ef6569d117adef0cafe9515e9ff01b8bdc981977f39（与事件 25142 evidence_hash 一致），清单内 5 文件 sha256sum -c 全 OK。
- tester/轮次1/manifest.sha256：自哈希=7f9799d5b751efb35f77cd0c18000b7f386c20728fa1d51b236805bb3f48e604（与派工绑定一致），48 文件 sha256sum -c 全 OK、无失败行。
- executor-manifest-r1.md（canonical evidence 根）：sha256=aabd4a516a6f060b379a8e897190e7375d3716c1e0a52aa55d914ec59d880bf4（与事件 25136/25138 evidence_hash 一致）。
- pername-completion-table.json：4 个实跑 collected=required（6/6、6/6、76/76、82/82）全 ok。

## 6. 排棒认领说明（daemon 权威结构性约束）

task.claim 在 current_status=review 时被 daemon 拒绝（task_conflict，实跑复现；与 Reviewer 轮同型），assignment 队列无独立认领入口。按「角色说明服从目标 daemon 权威」执行：adjudicator assignment A-cffcd8278b83851b564e03fa 由 adjudicator_accepted handoff 事务内收敛（complete_assignments 不区分 claimed/queued，Reviewer 轮 25143 同型先例）。本棒未伪造 claimed/heartbeat 状态。

## 7. 相邻发现（不阻断）

- Reviewer 2 条 suggestion（owner_route=executor）：wait_for_path 30s 窗口与 RELEASE_WAIT 60s 不对称；first_chunk=262144 隐含单次满读 256KiB 假设。均为宁严勿松方向的环境性假失败路径，不阻断本次验收，留作后续独立整改范围。
