# Reviewer 治理回执（脱敏）· 轮次 1 · T-1797907965241-611d28a2

- 身份：wb-reviewer-g4-611d28a2 / inst-wb-reviewer-g4-611d28a2-20261222 / sess-wb-reviewer-g4-611d28a2-20261222 / sage-2.1-flash / reviewer（与 Executor 五元组零重叠）
- 本棒：reviewer（独立盲审），verdict=PASS（phase=blind_first_pass）
- 下一棒：adjudicator，动作=adjudicate（daemon 权威路由 reviewer_pass → adjudicator/required）

## 权威事件（daemon governance.db，只读核对）

| 项 | 值 |
| --- | --- |
| verdict_id | V-5ed054de3eab05bc67333281 |
| verdict event_id（task_verdict_events.id） | 1391 |
| verdict request_id | req-g4-reviewer-verdict-r1 |
| phase / overall | blind_first_pass / pass |
| snapshot_id | 907e2a2288309637（与 executor 两步 report 事件 25133/25136 绑定的 daemon-issued snapshot 一致，registry daemon_workspaces 行同值） |
| view_manifest_hash | c65c650a405f45905a0a216499324102ba8783803d85ed540240fca6ba7e3b16（role_view.get） |
| handoff event_id | 25142（handoff_event_id=he-18ab239c101838d21f7e9eaf） |
| handoff request_id | req-g4-reviewer-handoff-r1 |
| handoff outcome / next | reviewer_pass / adjudicator·adjudicate·independence=required |
| reviewer assignment | A-90cbd2c4dfd9e3f6be964b20 → completed（event 25143） |
| adjudicator assignment | A-cffcd8278b83851b564e03fa → queued（event 25144，下一棒待领） |
| evidence_path | evidence/T-1797907965241-611d28a2/reviewer/轮次1/manifest.sha256 |
| evidence_hash | sha256:42bc7e1b397edc94c9250ef6569d117adef0cafe9515e9ff01b8bdc981977f39 |

## lease 回执（raw token 未落盘、未输出）

| lease_id | role | fencing_counter | 状态 | 说明 |
| --- | --- | --- | --- | --- |
| L-46cb12507cc3640b | reviewer | 1 | expired | 首次 acquire；进程退出 token 失，因注册心跳超 900s stale 窗口被孤儿回收（EVT-1180fb65ec871425） |
| L-ba8ed33be8f75372 | reviewer | 2 | expired | 二次 acquire（stale 回收后新签），本棒 verdict+handoff 均以该 lease+fencing=2 通过校验 |
| L-8202b661a744c463 | reviewer | 3 | released | 收尾 reclaim+release（与上一轮 reviewer 交棒后释放同型），路由不再被 reviewer active lease 阻塞 |

## 流程偏离说明（daemon 权威）

派工单「认领 assignment 并心跳」在 review 态任务上结构性不可满足，已按「角色说明服从目标 daemon 权威」执行：

1. task.claim 在 current_status=review 时拒绝（task_conflict，实跑复现；源码 task_collab_lease.rs:275 仅放行 open/in_progress/waiting）。
2. assignment 心跳要求 status=claimed 且 holder session 匹配（assignment_queue.rs:607），未 claim 即不可心跳。
3. 全 governance 历史 reviewer claimed/assignment_claimed/assignment_heartbeat 事件为 0；上一轮 T-1797288387879 reviewer 流程即 register → lease.acquire → verdict.submit → task.handoff，handoff 事务内直接完成 reviewer assignment（complete_assignments 不区分 claimed/queued）。
4. 本棒按同一权威链路执行，verdict 与 handoff 均落库，reviewer assignment 已由 handoff 收敛为 completed。

## findings（2 条建议，非阻断，均 owner_route=executor）

1. task_collab_tests_receipt_proof.rs wait_for_path 30s 等待窗口与观测点 RELEASE_WAIT=60s 不对称，极慢机存在误报路径；建议等待上限不低于 RELEASE_WAIT 或常量联动。
2. 组3 .g4paused 断言 first_chunk=262144 隐含首块单次满读 256KiB 假设；若实现改小块读取需与块大小常量联动。

## 审查结论摘要

两提交（b4872877 / f1318e79）均恰一文件、全 cfg(test)、生产零变化；观测点 origin 定向、sidecar 语义、三组测试改写、E_EVIDENCE_SIZE_LIMIT 转红路径、断言强度与旧 6 测试逐名保留逐项核验通过（G4-1/G4-2/G4-3、C1、C2 全 pass）；独立复跑 r2proof 6 passed（并行/串行）、gate_evidence 12 passed、cargo check dev profile 通过。候选树 HEAD f1318e797082b58214f99cf06c9f4c2dce7d0f24 干净。
