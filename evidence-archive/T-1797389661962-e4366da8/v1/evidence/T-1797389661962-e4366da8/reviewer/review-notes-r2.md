# R4 独立评审纪要（第二棒 blind_first_pass）

- 任务卡：T-1797389661962-e4366da8（派工单 REQ15-GOVHANDOFF-R4-IMPLEMENT-e4366da8，合同 TC-T-1797389661962-e4366da8 rev2，hash sha256:a49c31c73eb71eafdb4db2f9a245344e7de7d517b8f2bcbab22e3e3cd4e7c392）
- 评审轮次：r2（blind_first_pass），评审人未参与实现
- 评审人身份：agent_id=wb-review-r4-e4366da8-r2，agent_instance_id=inst-wb-review-r4-e4366da8-r2-20261225，session_id=sess-wb-review-r4-e4366da8-r2-20261225-20d6b3a9，model=kinfra-office-agent，role=reviewer（与实现者身份不同，已核验）
- 租约：L-ccd7570dde49c051，fencing_counter=2
- 候选树：C:/Users/wanpi/.codex/worktrees/r4-e4366da8/callwarden（分支 codex/r4-e4366da8，baseline 69ec8a0b，HEAD 4f1eacf5，git status clean）

## 0. 范围与改动点核验

三个提交均触碰且仅触碰白名单三文件（`git diff HEAD~3 --stat` 复核）：

| 提交 | 步骤 | 文件 | 变更 |
| --- | --- | --- | --- |
| 4817c4b1 | step#0 | rust_ext/src/daemon/assignment_queue.rs | +791 |
| 48f51935 | step#1 | rust_ext/src/daemon/task_collab_lifecycle.rs | +20/-3 |
| 4f1eacf5 | step#2 | rust_ext/src/daemon/task_collab_tests_core.rs | +1792 |

无跨文件扩权、无白名单外改动。git blob SHA-256（git cat-file blob 复核）：
- assignment_queue.rs = d0b09e89…4d1c5
- task_collab_lifecycle.rs = 3f72bb3c…570b
- task_collab_tests_core.rs = 0ac5d4c5…b6753c（LF 规范化后；见 F-02）

生产调用点 grep 复核（assignment_queue::complete_assignments*）：
1. lifecycle.rs:677 report → report_anchor("report", …)（免租约动作，仅披露可核验身份）
2. lifecycle.rs:2390 handoff 退回批量收敛分支 → via_only("handoff_batch_return")
3. lifecycle.rs:2404 handoff 正常分支 → with_lease("handoff", fencing_counter)（fencing 取自 :1476 require_lease_params）
4. assignment_queue.rs 内部 finalize/close_s6 → via_only("close_s6")
5. lease.rs:1211 旧签名调用方零改动（白名单外文件未触碰，旧签名薄委托保留）

与设计 §5.1 五处调用点一一对应。

## 1. AC 逐条核验

| AC | 结论 | 证据坐标 |
| --- | --- | --- |
| AC-R4-1 设计阶段交付独立树外报告 | 已验证 | design-02/design.md（sha256 96a1e7ed…c747）、team-lead/design-review-02/implementation-checklist-v2.md（507f26e4…2aa0）、review-and-addendum.md（a1db3598…a84f），三哈希与派工单一致；含三案读回、字段表、来源判定表、时序图、八类异常、兼容回滚 |
| AC-R4-2 可区分 claim-driven/lease-driven/unknown，保留 holder/claimed_at/心跳 | 已验证 | assignment_queue.rs project_task_assignments_basic 原样投影旧字段；project_task_assignments 仅对 completed-without-execution 追加派生归属；test_assignment_reflects_actual_lease_holder（holder 语义保留 + 重放幂等） |
| AC-R4-3 严格校验 task/assignment/步骤/task-level lease+fencing+身份+交接来源；无依据 unknown；不用最新租约倒推 | 已验证 | resolve_execution_attribution（assignment_queue.rs:1067-1190）：锚点域=workspace+task+assignment+step+role+source-chain，时间窗仅用于证伪（R5 三窗反例 test_r4_step_binding_excludes_time_only_windows）；fencing 错配→unknown+operator 空+fencing_mismatch 披露（test_r4_fencing_mismatch_operator_blank）；同秒→same_second_ambiguous（test_r4_same_second_lease_switch_unknown）；claim/lease/动作三方不一致→claim_lease_mismatch/actor_lease_mismatch（test_r4_identity_mismatch_operator_blank） |
| AC-R4-4 仅给本次真实履职 assignment 追加执行依据；批量退回与 close S6 操作人单独保留；历史旧事件不回填 | 已验证 | complete_assignments_attributed 仅对 active 队列项写 execution+finisher；via_only("handoff_batch_return")/via_only("close_s6") 与 operator 分列（FinisherAttribution 独立结构）；test_r4_recover_initiator_not_operator（回收发起人≠operator，via=claim_recover 但 operator 取真实履职者）；test_r4_dual_table_tx_rollback（FK 故障注入双表同事务回滚，无残留） |
| AC-R4-5 隔离数据交叉检查；禁止记录 token/凭据 | 已验证 | ExecutionAttribution/FinisherAttribution 字段表无 token/token_hash/凭据；attribution_source="recorded" 标注来源；test_r4_workspace_missing_unverified（无 workspace 绑定→lease_unverified 披露而非猜测） |
| AC-R4-6 覆盖正常 claim/只持租约/接管/过期/跨任务错配/stepless/批量退回/异人 close/重复 handoff/事务回滚/旧数据 | 已验证（测试存在；执行证据属 Tester 棒） | test_r4_assignment_reflects_actual_lease_holder（claim-driven+只持租约 lease-driven）、test_r4_stepless_task_only_matches_stepless、test_r4_claim_recover_batch_close、test_r4_dual_table_tx_rollback、test_r4_recover_old_signature_compat（旧数据/旧签名）、test_r4_same_step_redispatch_round_boundaries（重复 handoff/跨轮次） |
| AC-G1 仅白名单文件、先 report 再 hunk 提交 | 已验证 | 三提交顺序 step#0→1→2，diff stat 仅三文件 |
| AC-G2 冻结 required+负例、同版隔离 daemon 复演 | 部分（评审棒边界） | 20 个 R4 测试函数全部存在且断言实质（见 §2）；构建与执行证据（junit/原始日志/二进制 SHA256）按棒次分工属 Tester，评审棒不代跑 cargo test |
| AC-G3 executor_ready_for_review→独立 Reviewer 同版 verdict→reviewer_pass→Adjudicator/Tester | 本 verdict 即环节证据 | 本纪要 + verdict-r2.json + handoff |

## 2. V1–V16 逐条核验

| V | 结论 | 测试/证据 |
| --- | --- | --- |
| V1 步骤绑定排除纯时间窗 | 已验证 | test_r4_step_binding_excludes_time_only_windows（R5 三窗反例：窗口内无锚点不归属） |
| V2 角色别名不复制 | 已验证 | test_r4_role_alias_no_copy |
| V3a 提前 release | 已验证 | test_r4_renew_then_release（lease_closed_at=150.0=release 时刻，锚点 120 覆盖、160 不覆盖） |
| V3b 提前 expire（回收者不继承履职身份） | 已验证 | test_r4_expired_holder_not_attributed（expire 于 100、无 release；operator 不取回收者，仅 finisher 可记回收者） |
| V4 续租可延长可缩短、提前终止优先 | 已验证 | test_r4_renew_then_release（renew 80→expires 200，release 150 截断） |
| V5 同秒换租 | 已验证 | test_r4_same_second_lease_switch_unknown（两租约均不采用，same_second_ambiguous，禁 max fencing） |
| V6a fencing 错配 | 已验证 | test_r4_fencing_mismatch_operator_blank（unknown+operator 空+fencing_mismatch，披露双方 lease_id/fencing） |
| V6b fencing 缺失（无 fencing 可核） | 语义已核验，缺专用负例（见 F-01） | 实现：fencing 校验仅在 anchor.fencing_counter 或 source.lease_ref 存在时触发；handoff 生产路径恒带 fencing（require_lease_params），report/close_s6 为免租约动作按设计表照常归属；test_r4_lease_driven_reviewer_attribution 佐证无 fencing 的 verdict 锚点仍 lease-driven（设计表该行 fencing 列=「—」，即 verdict 锚点不要求 fencing），与 V6b「要求租约的动作」限定一致 |
| V6c 同秒不可区分 | 已验证 | test_r4_same_second_lease_switch_unknown（同路径覆盖） |
| V7 claim 冲突三方互异 | 已验证 | test_r4_identity_mismatch_operator_blank |
| V8 历史 claim_recovered 误命中→via=unknown | 已验证 | test_r4_via_unknown_not_guessed（历史旧行不采信；同事务 claim_recovered 才提升 via=claim_recover） |
| V9 迟清理不延长 | 已验证 | test_r4_late_cleanup_not_extended |
| V10 到期等值边界 | 已验证 | test_r4_expiry_equal_boundary（锚点==expires_at 视为覆盖；提前终止优先于等值） |
| V11 report 无租约 | 已验证 | test_r4_report_without_lease_unverified（只披露可核验动作身份与来源，不补写其余身份字段） |
| V12 workspace 无绑定 | 已验证 | test_r4_workspace_missing_unverified（lease_unverified 披露） |
| V13 claim_recover 批量收尾 | 已验证 | test_r4_claim_recover_batch_close |
| V13B 回收发起人≠operator | 已验证 | test_r4_recover_initiator_not_operator（重放幂等：again.len()=0，completed_events=1） |
| V14 旧入口编译兼容 | 已验证 | test_r4_recover_old_signature_compat + lease.rs:1211 零改动 |
| V15 双表同事务回滚 | 已验证 | test_r4_dual_table_tx_rollback（FK 故障注入） |
| V16 重放幂等/轮次边界 | 已验证 | test_r4_same_step_redispatch_round_boundaries（轮内单锚 lease-driven、轮内多锚 anchor_ambiguous、跨轮按轮次分锚） |

未验证项：全部 20 个测试的运行时执行结果（评审棒不跑 cargo test；Tester 同版复演为准）。

## 3. 事件账本只读复核（query-events-r2.py，task.events RPC）

事件 25270–25287 与 Executor 回执一致：assignment_completed/assignment_queued/reported/claimed/assignment_claimed/claim_recovered/assignment_takeover/evidence_pinned；reported 事件 snapshot_id=e66fb017e64f6344。生产事件流不含 execution/finisher 字段属预期（线上 daemon 二进制早于候选代码；候选未部署，与硬线一致）。

## 4. 发现清单（按严重度）

- 🔴 blocker：无。
- 🟡 suggestion：
  - F-01（V6b 缺专用负例测试）：V6b「fencing 缺失→unknown、operator 空」在实现中的触发面为「要求租约的动作（handoff）无 fencing 可核」，该场景生产路径不可达（handoff 恒经 require_lease_params 取 fencing）；现有测试以 lease_driven_reviewer_attribution 佐证非租约动作无 fencing 照常归属，与设计表一致。但缺一个直接构造「handoff 语义动作无 fencing」的负例测试，无法在 CI 中锁死该边界。owner_route=executor。建议：补一个 via=handoff/close 类语义但 source 无 fencing 且租约覆盖的负例，断言 unknown+operator 空（不阻断本轮）。
- 💭 nit：
  - F-02（hash_after 行尾差异）：Executor step2 回执 hash_after=77ea0881… 系对工作区文件（6206 个 CRLF，267972 字节）计算；git blob（LF，261766 字节）sha256=0ac5d4c5…。CRLF→LF 规范化后内容逐字节一致，非内容差异。owner_route=executor。建议回执注明行尾口径。
  - F-03（生产事件流字段滞后）：线上事件无 execution/finisher 字段（线上二进制早于候选代码）。部署后新事件才带字段；R2 原件校验与 R5 展示不受影响。owner_route=planner（部署节奏）。

## 5. 结论

范围、白名单、五调用点、20 个 V1–V16/V13B 测试与设计/清单/附录一致；事件账本与证据链复核通过；无 blocker。overall=pass。
