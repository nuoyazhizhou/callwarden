# AC3 证据：异常与 fail closed 覆盖（批次 A 异常用例 + 批次 B task_loop 全模块回归）

## 1 头部

| 项 | 值 |
|---|---|
| AC-id | AC3（work order 原文冻结） |
| feature | `pass_verdict_has_completed_remediation` 异常路径 fail closed：错绑/未完成/无交接/交接错配/活动租约/无关任务均不消费 PASS；常规 PASS、Reviewer BLOCK、无步骤任务投影零变化 |
| 判定 | **PASS** |
| 执行时间 | 2026-12-15T10:21Z（批次 A 执行 10:17Z，批次 B 执行 10:18Z，证据落盘 10:21Z） |
| dispatch_id | DISP-T-1797288387879-2e7ae880-test-r1 |
| task_id / step | T-1797288387879-2e7ae880 / S-1797288387893-2f573434 |
| 代码版本 | commit `42d09f394e306e482e7add1ed1e3f7fd1851c859`（基线 `499d19cdcabf8f5929d6db39b62f2ed3e9376a8b`） |

**AC 原文**：覆盖二次退回、来源缺失错绑、未完成步骤、活动租约、常规 PASS、Reviewer BLOCK、无步骤及无关任务，异常沿用 fail closed。禁止按时间或快照值单独判定。

## 2 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows 11（MINGW64_NT-10.0-26300 x86_64） |
| rustc | 1.96.0 (ac68faa20 2026-05-25)，由 worktree 根 `rust-toolchain.toml` 钉定 |
| cargo | 1.96.0 (30a34c682 2026-05-25) |
| Python（解析脚本） | 3.13.14 |
| 仓库 HEAD | `42d09f394e306e482e7add1ed1e3f7fd1851c859`（= run_revision） |
| 隔离 | 同 AC1：独立 detached worktree `C:/git_work/cw-test-t1797288387879` + 私有 `CARGO_TARGET_DIR=…/target-cw-test` |

## 3 命令原文

```bash
# 批次 A（异常用例直接证据）
cd C:/git_work/cw-test-t1797288387879/rust_ext && CARGO_TARGET_DIR=C:/git_work/cw-test-t1797288387879/target-cw-test cargo test --manifest-path C:/git_work/cw-test-t1797288387879/rust_ext/Cargo.toml --lib next_action_test > C:/git_work/cw-test-t1797288387879/evidence/logs/test-batchA-next_action_test.log 2>&1
# BATCH_A_EXIT=0

# 批次 B（task_loop 全模块回归保护）
cd C:/git_work/cw-test-t1797288387879/rust_ext && CARGO_TARGET_DIR=C:/git_work/cw-test-t1797288387879/target-cw-test cargo test --manifest-path C:/git_work/cw-test-t1797288387879/rust_ext/Cargo.toml --lib task_loop > C:/git_work/cw-test-t1797288387879/evidence/logs/test-batchB-task_loop.log 2>&1
# BATCH_B_EXIT=0
```

## 4 统计

| 项 | 批次 A（next_action_test） | 批次 B（task_loop 全模块） |
|---|---|---|
| collected | 64 | 294 |
| passed | 64 | 294 |
| failed | 0 | 0 |
| ignored | 0 | 0 |
| filtered out | 2744 | 2514 |
| rc | 0 | 0 |
| 用时 | 2.26s | 9.75s |

两批次交叉校验均 `OK`（脚本 `parse_libtest.py`：解析行数与 libtest 汇总逐项一致）。批次 A 的 64 个 nodeid 与批次 B 中 `daemon::task_loop::next_action_test::` 子集**集合相等**（脚本 `verify_sets.py`，`set-verification.json`）。

## 5 必需 nodeid 完成表（脚本生成）

AC3 必需子集 12 个（9 新增异常/边界用例 + 3 既有基线用例），批次 A 中全部 `ok`（完整 64 行表见 `nodeids-batchA-next_action_test.md`；批次 B 完整 294 行表见 `nodeids-batchB-task_loop.md`）：

| # | nodeid | status | 覆盖 |
|---|---|---|---|
| 1 | `daemon::task_loop::next_action_test::second_adjudicator_return_consumes_new_pass_and_returns_to_reviewer` | ok | 二次退回 |
| 2 | `daemon::task_loop::next_action_test::remediation_bound_to_other_verdict_does_not_consume_pass` | ok | 来源缺失错绑（绑其他 verdict）→ 保持 ADJUDICATE |
| 3 | `daemon::task_loop::next_action_test::reviewer_blocked_outcome_remediation_does_not_consume_pass` | ok | 错绑 source_outcome=reviewer_blocked → 不消费 PASS |
| 4 | `daemon::task_loop::next_action_test::incomplete_remediation_step_does_not_consume_pass` | ok | 未完成步骤（step 非 done）→ 不消费 |
| 5 | `daemon::task_loop::next_action_test::active_non_reviewer_lease_still_waits_despite_consumed_pass` | ok | 活动租约：规则 6 优先，WAITING 不被绕过 |
| 6 | `daemon::task_loop::next_action_test::report_without_handoff_does_not_consume_pass` | ok | 上报无交接 → 不消费 |
| 7 | `daemon::task_loop::next_action_test::handoff_for_another_report_does_not_consume_pass` | ok | 交接错配（report_request_id 不匹配）→ 不消费 |
| 8 | `daemon::task_loop::next_action_test::unrelated_task_remediation_does_not_consume_pass` | ok | 无关任务闭环不跨任务消费 |
| 9 | `daemon::task_loop::next_action_test::reviewer_blocked_remediation_does_not_shadow_later_pass_adjudicate` | ok | 混合轮次：BLOCK 闭环后的新 PASS → ADJUDICATE |
| 10 | `daemon::task_loop::next_action_test::reviewer_pass_yields_adjudicate_with_reviewer_lease_role`（既有） | ok | 常规 PASS → ADJUDICATE（零变化） |
| 11 | `daemon::task_loop::next_action_test::reviewer_blocked_yields_revise_with_readonly_hint`（既有） | ok | Reviewer BLOCK → REVISE（零变化） |
| 12 | `daemon::task_loop::next_action_test::stepless_pass_verdict_yields_adjudicate_not_governance_blocked`（既有） | ok | 无步骤任务 PASS → ADJUDICATE（零变化） |

## 6 关键输出

批次 A 汇总行：

```
test result: ok. 64 passed; 0 failed; 0 ignored; 0 measured; 2744 filtered out; finished in 2.26s
```

批次 B 汇总行：

```
test result: ok. 294 passed; 0 failed; 0 ignored; 0 measured; 2514 filtered out; finished in 9.75s
```

fail closed 机理（实现侧，静态读码 42d09f39）：`next_action.rs:959-1035` 检测函数对以下情形一律返回 `Ok(false)`（PASS 不被消费、路由不变）——step 非 done 或 action 非 fix_defect（967 行 WHERE 条件）；metadata `source_outcome != 'adjudicator_returned'` 或 `source_verdict_id` 不匹配（981-988 行 continue）；无 `reported` 事件或 `handoff_structured` 事件 envelope 五字段任一不匹配（1021-1027 行）；跨任务（查询以 task_id 为界，972/998/1010 行参数绑定）。活动租约由规则 6 在 PASS 臂之前独立拦截（`applied_with_adjudicator_lease_yields_adjudicate_not_waiting` 等既有用例族持续守护）。**判定只依赖三段持久化记录，不读时间戳差值、不读 snapshot 值**——same/different snapshot 两用例（AC1）与 source_outcome 错绑用例共同证明。

## 7 判读（六条件逐条）

以批次 A 为直接证据批次、批次 B 为回归保护批次，两批次分别满足：

| # | 条件 | 批次 A | 批次 B |
|---|---|---|---|
| 1 | run_revision=HEAD、零漂移、交接符合冻结版本 | 满足（同 AC1 条件 1） | 满足（同一 worktree/HEAD/合同版本） |
| 2 | required 全部 passed | 满足：12/12 `ok` | 满足：294/294 `ok` |
| 3 | failures/errors/collection_errors=0 | 满足：failed=0，rc=0 | 满足：failed=0，rc=0 |
| 4 | required 内 skipped/xfail=0 | 满足：ignored=0 | 满足：ignored=0 |
| 5 | deselected ∩ required = ∅ | 满足：无 deselect，filtered out=2744 全部模块外 | 满足：无 deselect，filtered out=2514 全部 task_loop 之外 |
| 6 | rc=0 且 collected>0 且 collected==len(required) | 满足：rc=0，collected=64==len(required)=64 | 满足：rc=0，collected=294==len(required)=294 |

**AC3 判定：PASS**。AC3 所列全部异常与边界情形均有对应隔离用例且全绿；异常路径沿用 fail closed（检测函数对不完整链条返回 false，路由不变）；判定不依赖时间或快照值。task_loop 全模块 294 用例零回归，next_action 改动未破坏同模块其他行为。

## 8 附件指针

| 附件 | 路径 |
|---|---|
| 批次 A 原始日志 | `C:/git_work/cw-test-t1797288387879/evidence/logs/test-batchA-next_action_test.log` |
| 批次 B 原始日志 | `C:/git_work/cw-test-t1797288387879/evidence/logs/test-batchB-task_loop.log` |
| 批次 A nodeid 表（脚本生成） | `C:/git_work/cw-test-t1797288387879/evidence/nodeids-batchA-next_action_test.md` / `.json` |
| 批次 B nodeid 表（脚本生成） | `C:/git_work/cw-test-t1797288387879/evidence/nodeids-batchB-task_loop.md` / `.json` |
| 集合核验（脚本生成） | `C:/git_work/cw-test-t1797288387879/evidence/set-verification.json` |
| 解析脚本 | `C:/git_work/cw-test-t1797288387879/evidence/scripts/parse_libtest.py`、`scripts/verify_sets.py` |
