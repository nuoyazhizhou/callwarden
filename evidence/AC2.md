# AC2 证据：旧 PASS 留作历史；闭环完整 + 无本轮 verdict → READY/REVIEW；重复读无写入

## 1 头部

| 项 | 值 |
|---|---|
| AC-id | AC2（work order 原文冻结） |
| feature | `evaluate_next_action_inner` PASS 臂：旧 PASS 被 adjudicator_returned 整改闭环完整消费后改投 READY/REVIEW，不再遮蔽新 Reviewer 派工 |
| 判定 | **PASS** |
| 执行时间 | 2026-12-15T10:21Z（测试执行 10:17–10:18Z，证据落盘 10:21Z） |
| dispatch_id | DISP-T-1797288387879-2e7ae880-test-r1 |
| task_id / step | T-1797288387879-2e7ae880 / S-1797288387893-2f573434 |
| 代码版本 | commit `42d09f394e306e482e7add1ed1e3f7fd1851c859`（基线 `499d19cdcabf8f5929d6db39b62f2ed3e9376a8b`） |

**AC 原文**：原 PASS 留作历史。完整来源整改已重新上报且无本轮有效 verdict 时 READY/REVIEW，核对 Reviewer 合同、assignment、bundle 和 handoff 一致。新独立 PASS 后才允许投影 ADJUDICATE，重复读无写入。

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
cd C:/git_work/cw-test-t1797288387879/rust_ext && CARGO_TARGET_DIR=C:/git_work/cw-test-t1797288387879/target-cw-test cargo test --manifest-path C:/git_work/cw-test-t1797288387879/rust_ext/Cargo.toml --lib next_action_test > C:/git_work/cw-test-t1797288387879/evidence/logs/test-batchA-next_action_test.log 2>&1
# BATCH_A_EXIT=0
```

## 4 统计（批次 A：next_action_test 全模块）

| 项 | 值 |
|---|---|
| collected | 64 |
| passed | 64 |
| failed | 0 |
| ignored | 0 |
| filtered out | 2744 |
| rc | 0 |
| 用时 | 2.26s |

## 5 必需 nodeid 完成表（脚本生成）

本 AC 必需子集 3 个，均 `ok`（完整 64 行表见 `nodeids-batchA-next_action_test.md`）：

| nodeid | status |
|---|---|
| `daemon::task_loop::next_action_test::adjudicator_returned_pass_with_completed_remediation_returns_to_reviewer` | ok |
| `daemon::task_loop::next_action_test::new_independent_pass_with_same_snapshot_projects_adjudicate` | ok |
| `daemon::task_loop::next_action_test::new_independent_pass_with_different_snapshot_projects_adjudicate` | ok |

## 6 关键输出

批次 A 汇总行：

```
test result: ok. 64 passed; 0 failed; 0 ignored; 0 measured; 2744 filtered out; finished in 2.26s
```

AC2 逐项覆盖（用例断言与实现双向核对，静态读码 42d09f39）：

1. **旧 PASS 留作历史**：核心用例在断言投影后复核 `task_verdict_events` / `task_events` 行数——verdict ledger 不增行、不修改（用例 1097-1102 行断言）。
2. **闭环完整 + 无本轮 verdict → READY/REVIEW**：核心用例断言 `decision=READY`、`action=REVIEW`、`required_role=reviewer`、`workflow_status=review_pending`、`review.state=pending`、`routing.next_role=reviewer`、`next_session.role=reviewer`（1087-1094 行）。实现侧（`next_action.rs:1982-1994`）经 `resolve_lineage_role_contract(..., "reviewer")` 取 Reviewer 合同后投 `review_outcome`；合同缺失时 fail closed 投 BLOCKED（1986-1992 行）。
3. **核对 Reviewer 合同、assignment、bundle 和 handoff 一致**：`review_outcome` 投影由实现统一组装（role contract / routing / handoff 元数据同源）；用例对 `routing.next_role`、`next_session.role` 的断言覆盖投影一致性；REQ-15 真实事件链的 envelope 同型核验由 reviewer 已完成（daemon 只读探针复核 inbound_handoff：`he-a45f4fadfa49491f08d9c930`，`from_role=reviewer`、`target_role=adjudicator`、`outcome=reviewer_pass`、`matches_current_routing=true`）。
4. **新独立 PASS 才允许投影 ADJUDICATE**：same/different snapshot 两用例断言 `action=ADJUDICATE`、`required_role=adjudicator`、`workflow_status=adjudication_pending`、`review.verdict_id=V-round-2`（1118-1122 行）；实现侧闭环检测为 false 时走原 `adjudicate_outcome` 路径（1996-2017 行）。
5. **重复读无写入**：核心用例二次 `evaluate_next_action` 后断言 `action=REVIEW` 且 `task_verdict_events`、`task_events` 行数与首次读时完全一致（1099-1102 行）。既有用例 `evaluate_is_strictly_read_only` 持续守护全函数只读性。

## 7 判读（六条件逐条）

| # | 条件 | 结论 |
|---|---|---|
| 1 | run_revision=HEAD、code_revision 可验证、零漂移、交接符合冻结版本 | **满足**（同 AC1 条件 1：HEAD=`42d09f39` 复核一致；改动文件零漂移；合同/verdict 同版核对匹配） |
| 2 | required 全部 passed | **满足**：3/3 `ok`（全模块 64/64） |
| 3 | failures/errors/collection_errors=0 | **满足**：failed=0；build rc=0、test rc=0，无 collection error |
| 4 | required 内 skipped/xfail=0 | **满足**：ignored=0 |
| 5 | deselected ∩ required = ∅ | **满足**：无 deselect；filtered out=2744 全部在 required 模块之外 |
| 6 | rc=0 且 collected>0 且 collected==len(required) | **满足**：rc=0；collected=64==len(required)=64 |

**AC2 判定：PASS**。旧 PASS 仅作历史记录；完整整改闭环且无本轮有效 verdict 时投影 READY/REVIEW/reviewer；新独立 PASS（相同或不同 snapshot）才投 ADJUDICATE；重复读零写入有行数断言证据。

## 8 附件指针

| 附件 | 路径 |
|---|---|
| 批次 A 原始日志 | `C:/git_work/cw-test-t1797288387879/evidence/logs/test-batchA-next_action_test.log` |
| nodeid 完成表（脚本生成） | `C:/git_work/cw-test-t1797288387879/evidence/nodeids-batchA-next_action_test.md` / `.json` |
| 解析脚本 | `C:/git_work/cw-test-t1797288387879/evidence/scripts/parse_libtest.py` |
