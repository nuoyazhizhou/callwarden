# AC1-AC4 隔离回归测试证据

- 任务卡：T-1797288387879-2e7ae880（step S-1797288387893-2f573434）
- 基线：`499d19cdcabf8f5929d6db39b62f2ed3e9376a8b`（隔离 worktree C:/git_work/cw-t1797288387879）
- 测试命令（私有 CARGO_TARGET_DIR，无生产活动）：
  - `CARGO_TARGET_DIR=<worktree>/target-t1797288 cargo test --manifest-path <worktree>/rust_ext/Cargo.toml --lib next_action_test`
  - `CARGO_TARGET_DIR=<worktree>/target-t1797288 cargo test --manifest-path <worktree>/rust_ext/Cargo.toml --lib task_loop`
- 结果：`next_action_test` 64 passed / 0 failed（52 既有 + 12 新增）；
  `task_loop` 全模块 294 passed / 0 failed（17.64s）。全部既有用例零回归。

## 改动内容（白名单内）

1. `rust_ext/src/daemon/task_loop/next_action.rs`
   - 新增 `pass_verdict_has_completed_remediation`（镜像
     `block_verdict_has_completed_remediation` 的三段持久化事件链检测，并加严：
     remediation metadata 必须 `source_outcome == "adjudicator_returned"`——
     只有裁决退回消费 PASS）。
   - `evaluate_next_action_inner` review 分支 PASS 臂：投影 ADJUDICATE 前先调用
     该检测；闭环完整 → `resolve_lineage_role_contract(..., "reviewer")` +
     `review_outcome`（READY/REVIEW）；否则保持原 ADJUDICATE 路径。判定只依赖
     done 的 fix_defect step + 'reported' + 'handoff_structured' 三个持久化
     记录，禁止按时间或快照值判定。
2. `rust_ext/src/daemon/task_loop/next_action_test.rs` — 新增 12 个用例（下表）。

## AC1 → 用例映射（事件链 24169→24172→24180→24182→24183 同型隔离重放）

| 用例 | 覆盖 |
|---|---|
| `adjudicator_returned_pass_with_completed_remediation_returns_to_reviewer` | 核心链路：PASS→裁决退回→整改上报→交回 reviewer，含空 source_findings；断言 READY/REVIEW/reviewer/review_pending，重复读投影稳定且 verdict/task_events 行数不变（AC2 无写入） |
| `new_independent_pass_with_same_snapshot_projects_adjudicate` | 新独立 PASS、**相同 snapshot 值** → ADJUDICATE（判定按 verdict 逐条，不按 snapshot） |
| `new_independent_pass_with_different_snapshot_projects_adjudicate` | 新独立 PASS、**不同 snapshot** → ADJUDICATE |
| `second_adjudicator_return_consumes_new_pass_and_returns_to_reviewer` | 二次退回：第二轮 PASS 再次被消费 → 再次 REVIEW |

以真实关联事件区分前后轮：每轮 remediation step metadata 的
`source_verdict_id` 精确绑定该轮 verdict，reported/handoff 事件的
step_id/report_request_id 与该轮 step 精确关联。

## AC2 → 用例映射

- 旧 PASS 留作历史：核心用例中 verdict ledger 不增行、不修改。
- 完整整改闭环 + 无本轮 verdict → READY/REVIEW：核心用例。
- 新独立 PASS 才 ADJUDICATE：same/different snapshot 两用例。
- 重复读无写入：核心用例二次 evaluate 断言行数不变。

## AC3 → 用例映射（fail closed）

| 用例 | 覆盖 |
|---|---|
| `second_adjudicator_return_consumes_new_pass_and_returns_to_reviewer` | 二次退回 |
| `remediation_bound_to_other_verdict_does_not_consume_pass` | 来源缺失错绑（绑其他 verdict）→ 保持 ADJUDICATE，旧 PASS 仍是有效 verdict |
| `reviewer_blocked_outcome_remediation_does_not_consume_pass` | 错绑 source_outcome=reviewer_blocked 指向 PASS → 不消费 |
| `incomplete_remediation_step_does_not_consume_pass` | 未完成步骤（step 非 done）→ 不消费 |
| `report_without_handoff_does_not_consume_pass` | 上报无交接 → 不消费 |
| `handoff_for_another_report_does_not_consume_pass` | 交接错配（report_request_id 不匹配）→ 不消费 |
| `active_non_reviewer_lease_still_waits_despite_consumed_pass` | 活动租约：规则 6 优先，WAITING 不被绕过 |
| `reviewer_pass_yields_adjudicate_with_reviewer_lease_role`（既有） | 常规 PASS → ADJUDICATE（零变化） |
| `reviewer_blocked_yields_revise_with_readonly_hint`（既有） | Reviewer BLOCK → REVISE（零变化） |
| `stepless_pass_verdict_yields_adjudicate_not_governance_blocked`（既有） | 无步骤任务 PASS → ADJUDICATE（零变化） |
| `unrelated_task_remediation_does_not_consume_pass` | 无关任务闭环（即使 metadata 伪造指向本任务 verdict）不跨任务消费 |
| `reviewer_blocked_remediation_does_not_shadow_later_pass_adjudicate` | 混合轮次：BLOCK 闭环后的新 PASS → ADJUDICATE（source_outcome 区分退回来源） |

AC3 禁止按时间或快照值单独判定：实现只读三段持久化记录；same/different
snapshot 两用例证明 snapshot 值不参与判定。

## AC4 → 证据文件

见同目录 `ac4-apply-close-old-pass-risk.md`：`task_collab_lifecycle_apply.rs`
的 `require_verdict_or_waiver`（18-58 行，调用点 183/388）确认存在旧 PASS
放行风险；该文件不在白名单，按卡要求保留证据、阻断并单独重规划，本卡未改动。

## 隔离与约束核对

- 隔离 worktree：`git worktree add --detach` 自基线 499d19cd；私有
  CARGO_TARGET_DIR（`target-t1797288`），未触碰共享 runtime/生产库。
- 白名单外零改动：`git status` 仅上述两文件 + evidence/ 新增。
- evaluate 只读性由既有用例 `evaluate_is_strictly_read_only` 持续守护。
