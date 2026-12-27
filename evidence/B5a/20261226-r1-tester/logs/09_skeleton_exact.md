## 机检统计（由 cargo_test_evidence.py 生成）

- 命令原文：`tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard -- --exact`
- 统计：executed=1 passed=1 failed=0 skipped=0 bench=0 filtered_out=2936 rc=0
- libtest 汇总：ok. 1 passed; 0 failed; 0 ignored

## 判据机检
- PASS ② required ⊆ 执行结果且全 passed —— missing=∅；non_passed=∅
- PASS ③ failed=0 且无收集错误 —— failed=0
- PASS ④ required 上 ignored=0 —— ignored=∅（libtest 无 xfail；#[ignore] 即 skip）
- PASS ⑤ required 无缺席（deselected∩required=∅） —— 缺席=∅；filtered_out=2936（备查）
- PASS ⑥ rc=0 且 executed>0 且 executed=len(required) —— rc=0 executed=1 len(required)=1

## 全量完成表

| nodeid | outcome |
|---|---|
| `lib#daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard` | passed |

## 必需 nodeid 完成表

| nodeid | outcome |
|---|---|
| `lib#daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard` | passed |