# AC1 证据：REQ-15 事件链同型隔离重放（24169→24172→24180→24182→24183）

## 1 头部

| 项 | 值 |
|---|---|
| AC-id | AC1（work order 原文冻结） |
| feature | `next_action.rs::pass_verdict_has_completed_remediation` — 裁决退回整改闭环完整消费旧 PASS 后改投 READY/REVIEW |
| 判定 | **PASS** |
| 执行时间 | 2026-12-15T10:21Z（测试执行 10:17–10:18Z，证据落盘 10:21Z） |
| dispatch_id | DISP-T-1797288387879-2e7ae880-test-r1 |
| task_id / step | T-1797288387879-2e7ae880 / S-1797288387893-2f573434 |
| 代码版本 | commit `42d09f394e306e482e7add1ed1e3f7fd1851c859`（基线 `499d19cdcabf8f5929d6db39b62f2ed3e9376a8b`） |

**AC 原文**：建立 24169→24172→24180→24182→24183 同型隔离用例，含空 source_findings、相同及不同 snapshot；以真实关联的整改、上报和 verdict 事件区分前后轮。

## 2 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows 11（MINGW64_NT-10.0-26300 x86_64） |
| rustc | 1.96.0 (ac68faa20 2026-05-25)，由 worktree 根 `rust-toolchain.toml` channel=1.96.0 钉定 |
| cargo | 1.96.0 (30a34c682 2026-05-25) |
| Python（解析脚本） | 3.13.14 |
| 仓库 HEAD | `42d09f394e306e482e7add1ed1e3f7fd1851c859`（= run_revision，见第 7 段条件 1） |
| 隔离 | 独立 detached worktree `C:/git_work/cw-test-t1797288387879`（`git worktree add --detach` 自 canonical 仓 pin 42d09f39）；私有 `CARGO_TARGET_DIR=C:/git_work/cw-test-t1797288387879/target-cw-test`（未复用 executor 的 `target-t1797288`）；未触碰 executor worktree、canonical 工作区与共享 runtime |

## 3 命令原文

```bash
cd C:/git_work/cw-test-t1797288387879/rust_ext && CARGO_TARGET_DIR=C:/git_work/cw-test-t1797288387879/target-cw-test cargo test --manifest-path C:/git_work/cw-test-t1797288387879/rust_ext/Cargo.toml --lib next_action_test > C:/git_work/cw-test-t1797288387879/evidence/logs/test-batchA-next_action_test.log 2>&1
# BATCH_A_EXIT=0
```

（批次 A 为本 AC 直接证据；批次 B `--lib task_loop` 为回归保护，见 AC3 证据文件。）

## 4 统计（批次 A：next_action_test 全模块）

| 项 | 值 |
|---|---|
| collected | 64 |
| passed | 64 |
| failed | 0 |
| ignored（skipped 等价） | 0 |
| measured | 0 |
| filtered out（模块外过滤，非 deselect） | 2744 |
| rc | 0 |
| 用时 | 2.26s |

解析脚本交叉校验：解析行数 64 = 汇总 passed 64 + failed 0 + ignored 0，逐项一致（`cross_check=OK`）。

## 5 必需 nodeid 完成表（脚本生成）

批次 A 完整 64 行表由 `scripts/parse_libtest.py` 生成：`nodeids-batchA-next_action_test.md`（同名 `.json` 为机器可读版）。本 AC 的必需子集为 4 个事件链同型用例，均 `ok`：

| nodeid | status |
|---|---|
| `daemon::task_loop::next_action_test::adjudicator_returned_pass_with_completed_remediation_returns_to_reviewer` | ok |
| `daemon::task_loop::next_action_test::new_independent_pass_with_same_snapshot_projects_adjudicate` | ok |
| `daemon::task_loop::next_action_test::new_independent_pass_with_different_snapshot_projects_adjudicate` | ok |
| `daemon::task_loop::next_action_test::second_adjudicator_return_consumes_new_pass_and_returns_to_reviewer` | ok |

12 个新增用例全量状态核对见 `set-verification.json`（`new12_all_ok: true`，逐条 `ok`）。

## 6 关键输出

批次 A 汇总行（日志 `logs/test-batchA-next_action_test.log`）：

```
test result: ok. 64 passed; 0 failed; 0 ignored; 0 measured; 2744 filtered out; finished in 2.26s
```

AC1 覆盖机理（实现与用例双向核对，静态读码 42d09f39）：

- 实现侧：`next_action.rs:959-1035` `pass_verdict_has_completed_remediation` 只认三段持久化记录——done 的 `fix_defect` step（metadata `source_outcome='adjudicator_returned'` 且 `source_verdict_id` 精确匹配该轮 verdict）→ `reported` 事件（step_id 关联）→ `handoff_structured` 事件（envelope `from_role=executor`、`outcome=executor_ready_for_review`、`next_role=reviewer`、`step_id`、`report_request_id` 全部匹配）。与 REQ-15 真实链 24169（PASS）→24172（adjudicator_returned）→24180（reported）→24182（Reviewer 入队）→24183（handoff_structured）同型。
- 用例侧：4 个 AC1 用例以 `insert_completed_adjudicator_returned_chain` 等真实事件写入构造同型链；`source_verdict_id` 逐轮绑定（区分前后轮）；含空 source_findings（核心用例）；相同/不同 snapshot 两用例证明 snapshot 值不参与判定；二次退回用例证明第二轮 PASS 同样被消费。

## 7 判读（六条件逐条）

| # | 条件 | 结论 |
|---|---|---|
| 1 | run_revision=执行 HEAD，code_revision 可验证，改动文件零漂移，交接符合冻结版本 | **满足**：worktree HEAD=`42d09f39`（`git rev-parse` 复核）；`git status --porcelain` 仅含本方 `evidence/`、`target-cw-test/` 未跟踪项，`next_action.rs`/`next_action_test.rs` 零漂移；diff 对基线 `499d19cd` 为 +111/+526，与派工绑定一致；task contract TC-… rev1（hash `4ddfd30f…`）与 verdict `V-40f56c9a8b4770fe1322157c` 经 daemon 只读探针核对匹配 |
| 2 | required nodeid 全部 passed | **满足**：4/4 `ok`（全模块 64/64 `ok`） |
| 3 | failures/errors/collection_errors=0 | **满足**：failed=0；libtest 无独立 collection 阶段，编译失败即非零退出——build rc=0 且 test rc=0，无 collection error |
| 4 | required 内 skipped/xfail=0 | **满足**：ignored=0（libtest 无 xfail，ignored 即等价物） |
| 5 | deselected ∩ required = ∅ | **满足**：libtest 无 deselect 机制；filtered out=2744 均为 next_action_test 模块之外（`daemon::task_loop::*` 其他模块及全库其余测试），与 required（模块内 64 个）无交集 |
| 6 | rc=0 且 collected>0 且 collected==len(required) | **满足**：rc=0；collected=64>0；required=next_action_test 全模块 64 个（含 12 新增），collected==64==len(required) |

**AC1 判定：PASS**。同型隔离用例建立，空 source_findings、相同/不同 snapshot、真实关联事件区分前后轮均有用例且全绿；判定只依赖三段持久化记录，不依赖时间或快照值。

## 8 附件指针

| 附件 | 路径 |
|---|---|
| 批次 A 原始日志 | `C:/git_work/cw-test-t1797288387879/evidence/logs/test-batchA-next_action_test.log` |
| nodeid 完成表（脚本生成） | `C:/git_work/cw-test-t1797288387879/evidence/nodeids-batchA-next_action_test.md` / `.json` |
| 集合核验（脚本生成） | `C:/git_work/cw-test-t1797288387879/evidence/set-verification.json` |
| 解析脚本 | `C:/git_work/cw-test-t1797288387879/evidence/scripts/parse_libtest.py` |
| 构建日志 | `C:/git_work/cw-test-t1797288387879/evidence/logs/build.log` |
