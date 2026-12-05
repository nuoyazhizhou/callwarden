# AC-02 · 反向不放松（无指针裸卡仍 governance_blocked；DB 失败上抛）

## 头部

- AC：`AC-2`（contract r3）
- REQ：`REQ-SUPERSEDE-TERMINAL`
- 承接任务：`T-1796090376982-888a4f2c`（Phase 4 tester）
- `run_revision` / `code_revision`：`2e8d991a67d56cd183947b2f1e19dface4a0ed08`（干净 worktree）
- 执行时间：2026-12-01 04:31 +0800

## 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows 11 / AMD64 |
| Rust | cargo/rustc 1.93.1 |
| 构建树 | `/c/git_work/cw-wt-888a4f2c` @ 2e8d991，0 未提交文件 |

## 命令原文

```bash
cd /c/git_work/cw-wt-888a4f2c/rust_ext
cargo test --lib next_action
```

## 统计

| collected(本集) | passed | failed | ignored | rc |
|---|---|---|---|---|
| 51 | 51 | 0 | 0 | 0 |

## 必需 nodeid 完成表

| nodeid（`daemon::task_loop::next_action_test::`） | 覆盖条款 | outcome |
|---|---|---|
| `no_pointer_missing_task_contract_still_governance_blocked` | 无指针+无合同裸卡仍 BLOCKED/governance_blocked（断言 `action=="NONE"`、workflow_status 不被洗白） | passed |
| `supersede_pointer_query_failure_is_infra_error_not_blocked` | 指针查询 DB 失败 → infra_error 上抛而非 BLOCKED | passed |
| `review_without_contract_still_governance_blocked` | review 态裸卡仍 governance_blocked | passed |
| `missing_binding_yields_blocked_none` | 缺 binding → BLOCKED/NONE（NONE+none 优先臂入口） | passed |

## 关键输出

```
test daemon::task_loop::next_action_test::no_pointer_missing_task_contract_still_governance_blocked ... ok
test daemon::task_loop::next_action_test::supersede_pointer_query_failure_is_infra_error_not_blocked ... ok
test result: ok. 51 passed; 0 failed; 0 ignored; 0 measured; 2268 filtered out
```

代码核对（`next_action.rs:972-974`）：`workflow_status_for` 首分支 `action=="NONE" && next_action=="none" => "governance_blocked"` 位于 `superseded` 臂之前，裸卡 `blocked()` 输出不被新臂吞掉——条款「workflow_status_for(NONE,none) 仍 governance_blocked」实现层成立。

## 判读

**PASS（附 1 条 info 级 GAP-OBS）** —— 条款主体全部满足。观察项（不阻塞）：

- **GAP-OBS-2a（info）**：`workflow_status_for("superseded","NONE","none") → governance_blocked` 这一防御性组合无直接命名的单测。风险评估：该组合在 evaluator 流中不可达（指针命中即走 `superseded_outcome`（action=COMPLETE/next_action=finalize），未命中卡永远不会携带 `superseded` 标签），故为防御性死分支保护，风险有界。建议后续在 `tests/test_cli_governance_gate.py` 或 next_action_test 中补 1 条直接用例（不在本单 scope）。

## 附件

- `test-next_action-2e8d991.log`（sha256=3bf2ef71f6eafd6e2f4289626a2d37fecdad096fa0e4bc2a18ab217d22b248eb）
