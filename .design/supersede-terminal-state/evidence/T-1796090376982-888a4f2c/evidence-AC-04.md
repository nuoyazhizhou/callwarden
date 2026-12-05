# AC-04 · 异常分支（DB 失败上抛 / 成环不递归 / 非 ASCII 透传）

## 头部

- AC：`AC-4`（contract r3）
- REQ：`REQ-SUPERSEDE-TERMINAL`
- 承接任务：`T-1796090376982-888a4f2c`（Phase 4 tester）
- `run_revision` / `code_revision`：`2e8d991a67d56cd183947b2f1e19dface4a0ed08`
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
| `supersede_pointer_query_failure_is_infra_error_not_blocked` | supersedence 表查询失败 → infra_error 上抛而非 BLOCKED（防静默洗白） | passed |
| `supersede_pointer_reason_transfers_non_ascii_id_verbatim` | 超长/非 ASCII `superseding_task_id` 原样透传无截断、无 SQL 拼接 | passed |
| `supersede_pointer_takes_precedence_over_binding_and_contract` | 直接指针权威（成环/多级时只取直接指针、不递归——实现 `SELECT ... LIMIT 1` 单跳，见 `next_action.rs` 卡片 1 异常路径 3） | passed |

成环不递归的实现层核对：`evaluate_next_action_inner` 仅执行单行 `SELECT superseding_task_id ... LIMIT 1`，命中即返回，不解析替代卡的指针（无递归调用点，`next_action.rs` 卡片 1 异常路径 3 + 实测用例通过）。

## 关键输出

```
test daemon::task_loop::next_action_test::supersede_pointer_query_failure_is_infra_error_not_blocked ... ok
test daemon::task_loop::next_action_test::supersede_pointer_reason_transfers_non_ascii_id_verbatim ... ok
test result: ok. 51 passed; 0 failed; 0 ignored; 0 measured; 2268 filtered out
```

## 判读

**PASS** —— 三类异常分支均有测试且全绿；实现层核对与卡片 1 异常矩阵一致。

## 附件

- `test-next_action-2e8d991.log`
