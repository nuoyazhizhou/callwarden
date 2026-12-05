# [ADR-S2] 任务 7 step 7.4 证据：迁移计划呈现与确认门（tasks.md 7.4）

- 任务：T-1796109655764-397e91c8
- step：#3 / S-1796109655777-3a451f78（tasks.md 7.4，依赖 7.3 已交付）
- 交付提交：ceccae88697dfffcdcfa5232bebf6115532cb727（master）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 触碰文件

| 文件 | 性质 |
| --- | --- |
| rust_ext/src/daemon/migration/plan_report.rs | 新增（step 白名单目标文件） |
| rust_ext/src/daemon/migration/mod.rs | 追加 `pub mod plan_report;`（声明接线，机械必要） |

## 验收对照（Requirement 17.12：计划呈现给用户，确认后才执行）

1. **计划呈现**：`render_merge_plan(plan, refs)` 把 7.3 的 `MergePlan` 渲染为人读报告，
   分节：存活 view（survivor/成员/alias reason）、`workspace_aliases` 条目、终局
   tombstone（按 reason 分组计数+逐行）、test_residue 清单（M-09 → 迁移证据）、
   `data_class=external` repo、治理引用映射缺口（非空时输出 `[需人工核对]`）、
   确认提示。
2. **确定性**：同一计划两次渲染逐字节相同（单测实测），供证据落档与 diff。
3. **确认门 fail-closed**：`require_confirmation`——`Unconfirmed` 一律返回稳定错误码
   `E_PLAN_NOT_CONFIRMED`；`Confirmed{confirmed_by, note}` 放行。执行侧（tasks.md 8.1
   `split_governance`、任务 11 前置）必须先过本门；错误码为常量供 dispatch/CLI 接线。
4. **空计划**：显式说明（0 view / 0 tombstone），不输出空串。
5. **端到端**：7.3 注入式环境的真实计划直接进渲染器（view #1 + test_residue x1 +
   引用映射全通过断言）。

## 测试证据

命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features
sqlite-bundled --lib daemon::migration::plan_report`

```
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 2479 filtered out
```

## 披露

- `migration/mod.rs` 声明接线不在 step 白名单内（机械必要，S1 先例）。
- 本模块只读纯函数，不写库；确认门为内存判定，RPC/CLI 接线属任务 8/11 范围。

## 过程披露

- 提交时遇 `.git/index.lock`（并行 git 进程持有），等待约 20s 锁释放后重试成功，
  未强删锁文件。
