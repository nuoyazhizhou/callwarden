# REQ-15 · 合同及依赖

## R1-A · T-1797501978381-35510a73

保持 R1 行为及 R2 接口，解决跨线技术债，独立验收拆分前后等价。

blocked-by: T-1797389495976-3eb50af4。原卡已关单但未合入，只从 ce1d8290ff6a09d960408050e800d26dc5223e9d 建本卡唯一候选。

1. implement rust_ext/src/daemon/task_collab_review_gate.rs::require_verdict_or_waiver · 1) AC-A1 移入本轮判定、交接匹配、豁免与依据恢复，保留调用边界。
2. implement rust_ext/src/daemon/task_collab_review_evidence.rs::gate_round_evidence · 1) AC-A1 移入受控归档、可信根、字节复核、证据界线相关职责。
3. implement rust_ext/src/daemon/task_collab_lifecycle_apply.rs::handle_task_apply · 1) AC-A1 在原模块接线并保留 handle_task_apply、handle_task_close、级联、capture 与事务边界。
4. test rust_ext/src/daemon/task_collab_tests_gate_evidence.rs::test_evidence_gate_post_boundary_apply_passes · 1) AC-A2 迁移证据、边界和多绑定测试。
5. test rust_ext/src/daemon/task_collab_tests_gate_waiver.rs::test_n1_waiver_apply_then_close_roundtrip · 1) AC-A2 迁移豁免及恢复域，保留 N2 原回归作为对照。
6. test rust_ext/src/daemon/task_collab_tests_verdict_gate.rs::test_task_apply_from_review_requires_verdict_or_waiver · 1) AC-A2/A3 接线两测试模块，保留基础链和共用夹具，六文件计行及51项对照。

接口及失败去向见 symbol-anchor.md 和 R1-A-envelope.json。

## R1-B · T-1797501978381-a4438298

执行冻结 AC-R1-1 和 AC-G2，拒绝最新 BLOCKED/UNVERIFIED 误放行并验证候选进程。

blocked-by: T-1797501978381-35510a73。必须另有原主理人复读 A 关单并签发的完整 SHA 放行记录。READY 不解锁，放行前不建树不领取。以放行的 A 候选为唯一基线。

1. fix rust_ext/src/daemon/task_collab_review_gate.rs::require_verdict_or_waiver · 1) AC-B1/B2 最新不通过先拒绝，核两写入口及 require_applied_chain_recheck。
2. test rust_ext/src/daemon/task_collab_tests_gate_waiver.rs::test_n1_waiver_apply_then_close_roundtrip · 1) AC-B3/B4 将原冲突夹具改作拒绝负例，另建合法往返，完成两类 verdict 全矩阵与隔离 RPC 同版验收。

接口及失败去向见 symbol-anchor.md 和 R1-B-envelope.json。
