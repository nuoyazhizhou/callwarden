# Reviewer Verdict r1 — T-1796190905326-9cc4683c（柯明察 / closefix-rev-r1）

结论：**PASS**（盲审 blind_first_pass；无 🔴 blocker；🟡×1 / 💭×3 已登记）

## 审查对象

- canonical 工作区 c:/git_work/callwarden，基线 14192a7 → HEAD 25bc377（3 笔提交）：
  - 5ddde92 step#1：close 两处 S2 门禁 stepless 放行（lifecycle_lease.rs write_close + task_collab_lifecycle_apply.rs handle_task_close）+ 存量断言适配 3 文件
  - b82b24e step#2：next_action 评估器第四入口 stepless 臂（next_action.rs review_verdict_provenance_ok）+ 双臂单测
  - 25bc377 step#3：stepless 全链路收口回归（task_collab_tests_governance.rs test_task_stepless_full_chain_apply_and_close）
- task_contract TC-T-1796190905326-9cc4683c r1 sha256:0ffda8f96dbcc09868c2b83155f6cc5fb270235e75d3dde4d4b3ccfb9b926965（daemon 投影亲自复读一致）
- reviewer role_contract RC-T-1796190905326-9cc4683c-reviewer-1 r1 rcr-…-reviewer-r1 sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b
- snapshot：collab publish gen 19 snapshot_id=813cc786b78be4d7

## Scope 实查

- git diff 14192a7..25bc377 --stat：8 文件，与合同/提交清单一致；`.kiro/specs/**` 零改动
- 工作树他人脏文件（AGENTS.md、deliverables/*、task_collab_lifecycle.rs、tools_task.py、gen_route_matrix.py 等）未吸入本卡提交；git status 实查确认脏文件仍在工作树未提交
- origin/master 实查 = 25bc377（=本卡 HEAD），与 executor 披露一致；本人未执行 push/fetch/pull，环境观察如实记录，不阻塞

## 逐项审查结论

1. **close 双门禁 fail-closed 不回退** ✅
   - lifecycle_lease.rs write_close（~886-910）：事务内 COUNT(task_steps)==0 → 放行 task-level close；step_count>0 时原 pending/failed/blocked 未完成计数门禁原样保留（嵌套进 if，逻辑等价改写无语义漂移）；closed_at 真实时间戳写入路径未动
   - task_collab_lifecycle_apply.rs handle_task_close（~346-380）：同一模式；pending/blocked + unresolved_failed（经 unresolved_failed_step_ids）门禁原样保留；两处均为事务内权威判定
   - close 无 step_id 入参（CloseInput 无字段），不存在伪造 step 引用面——executor 披露项 2 的负例归属论证成立：防伪造负例落在评估器臂（step#2）与 verdict/adjudicator 入口（上游 b59cac6/3ca07c9 已覆盖），合理
2. **评估器双臂** ✅ next_action.rs review_verdict_provenance_ok：新增事务内 COUNT(task_steps)；==0 → `Ok(step_id.trim().is_empty())`（空串放行、非空伪造拒）；>0 → 原 `!empty && step_exists==1` 零变化。单测覆盖投影双臂：stepless pass → READY/ADJUDICATE（夹具内建 COUNT==0 断言）；伪造 S-FAKE-STEP → BLOCKED/governance_blocked fail-closed
3. **全链路测试真实性** ✅ test_task_stepless_full_chain_apply_and_close：真实 reviewer/adjudicator 双身份注册 → reviewer lease → task-level verdict（step_id=null）→ reviewer_pass handoff → adjudicator_accepted（task-level）→ task.apply（pass verdict 过 S4 无需豁免）→ task.close 收口 + `closed_at.is_some_and(|ts| ts > 0.0)` 断言；seed_stepless_review_task 夹具内建 COUNT==0 断言（亲自读源确认）
4. **存量断言适配合理性** ✅ close_rejects_leaf_task_without_steps → close_allows_stepless_leaf_task（放行 + closed_at 断言）；新增 close_rejects_stepful_task_with_pending_step 负例（ERR_STEPS_NOT_DONE + 状态不变断言）；test_task_close_rejects_zero_steps → test_task_close_allows_stepless_task（夹具 COUNT==0 + closed 落库断言）；pytest E2E test_cli_close_zero_step_task_allowed（断言 E_NO_STEPS 不出现 + DB status=closed）。改写如实反映新语义、无弱化（负例保留且补强落库验证）
5. **manifest 复算** ✅ sha256(step2-evaluator-manifest.json)=153bd64189bf3df4c8e5c43e6c67965b0536dd98bf47d42b0ad20f0eb12cfee9，与订正 report 披露值一致；step1/step3 manifest 均实存（3119573f…/52d2acc0…）；full-lib-cargo-test.log 尾行 ok. 2338 passed 实查一致
6. **占位符订正纪律** ✅ step#2 首条 report evidence-hash 误带 PLACEHOLDER2 字面量，订正 report（req-de224a4e864e）以真实 SHA-256 补发；append-only 未篡改历史（daemon report 面无改写入口，订正为追加条目）——订正条目在库性经 handoff-receipt 回执链记录交叉印证，daemon 侧 report 列表无 CLI 只读入口，标注为替代证据核验

## 调用图证据

- callers(write_close) → apply_close（task.close 领域回调，唯一生产调用方）
- callers(review_verdict_provenance_ok) → evaluate_next_action_inner（投影评估唯一入口）
- callers(handle_task_close) → dispatch.rs:1687 单一路由 + 测试；graph 中 test_task_close_rejects_zero_steps 条目为图滞后（源码已改名 test_task_close_allows_stepless_task，实查 grep 确认），已在评审核验中纠正

## 测试复跑（评审员亲自执行）

| 命令 | 结果 |
| --- | --- |
| cargo test --no-default-features --features sqlite-bundled --lib -- close_ stepless_ verdict_ adjudicator | ok. 70 passed; 0 failed（2269 filtered） |
| cargo test --no-default-features --features sqlite-bundled --lib（两次） | ok. 2338 passed; 0 failed; 1 ignored（97.66s/127.99s，exit=0） |
| pytest tests/test_task_close_gate.py | 9 passed（122.88s） |

## Findings

- 🟡 F1 tests/test_task_close_gate.py:test_close_has_zero_steps_and_not_done_gate —— 静态断言 `'"E_NO_STEPS"' in src` 现在仅因 task_collab_planning.rs:542（completion-review 门禁，与本卡无关）含该字符串而偶然通过；close S2 门禁已不再产生 E_NO_STEPS，该断言与其 docstring（"叶子任务必须至少一个步骤且全部 done/skipped 才能关闭"）已不反映新语义。建议：仿照 test_completion_review_zero_steps_blocked 的切片风格把断言限定到 handle_task_close 作用域并更新 docstring 为 stepless 放行语义。不阻断本卡（测试仍全绿、无误导性行为），留待测试债卡
- 💭 F2 rust_ext/src/daemon/task_loop/lifecycle_lease.rs:74 ERR_NO_STEPS（"E_NO_STEPS"）pub 常量在生产 close 路径已无引用（completion-review 用字面量字符串），成为死常量；建议后续清理或注明保留原因
- 💭 F3 live daemon RPC 端到端缺口——共享 daemon 为旧构建（不含本卡修复），"部署后 clireg 卡续跑 close" 合同实测目标本轮无法验证；以 handler 级 + CLI E2E 覆盖为准，缺口如实登记
- 💭 F4 相邻观察（预存、非本卡引入）：write_close 未完成判定集合为 pending/failed/blocked，handle_task_close 为 pending/blocked + unresolved_failed（failed 经 step_resolved 解决后两门禁判定可能分叉）；本卡各自零变化未统一，建议后续卡对齐语义

## 未覆盖路径

- live daemon RPC 端到端：stepless close / 评估器投影经真实 HTTP daemon（旧构建不可行）
- 部署后 clireg 卡 T-1795665512729-1da61188 实际续跑 close 正式关单（合同实测目标，待新构建部署后由主理人收口）
- stepless 任务 completion-review（S4 零步骤 blocked 门禁）与本卡 close 放行的组合行为无专项测试（本卡明确不动 planning.rs，边界未交叉验证）
- post_reveal_amendment phase 与 stepless close 组合
