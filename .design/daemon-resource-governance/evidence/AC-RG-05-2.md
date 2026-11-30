# AC-RG-05-2 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-05-2 |
| 所属 REQ | REQ-RG-05 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T8 |
| AC 断言 | 软限触发时：空闲 cache 被驱逐 + 下一轮 build worker 数下降（parse_threads/2，下限 1） |

## 2 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows-11-10.0.26300-SP0 |
| rustc | rustc 1.93.1 (01f6ddf75 2026-02-11) |
| cargo | cargo 1.93.1 (083ac5135 2025-12-15) |
| Python（脚本宿主） | 3.13.14 |
| 仓库 HEAD（run_revision） | `d028e60bb94d3aaaf960b7976f3bab955a52f58b` |
| 证据 worktree | `C:\git_work\callwarden-wt-tester`（独立 worktree + 独立 CARGO_TARGET_DIR） |
| 测试包/target | `callwarden-core` / lib、bin（`--lib`、`--bin cw-daemon`） |

## 3 命令原文

在 `C:\git_work\callwarden-wt-tester\rust_ext` 下执行：

```bash
cargo test -p callwarden-core --lib daemon::resources::tests::governor_action_derives_three_flags -- --exact
cargo test -p callwarden-core --lib daemon::fs_handlers::tests::pressure_reduced_worker_count_for_direct_values -- --exact ;; cargo test -p callwarden-core --bin cw-daemon resource_tick_tests::pressure_tick_enters_and_exits_with_gate_and_override -- --exact
```

环境变量（第三方复跑须一致）：

```bash
CARGO_TARGET_DIR=C:/git_work/callwarden-wt-tester/.cargo-target
CARGO_BUILD_JOBS=2
RUST_BACKTRACE=1
```

## 4 统计

| collected | passed | failed | skipped | deselected | rc | filtered_out | 耗时 |
|---|---|---|---|---|---|---|---|
| 3 | 3 | 0 | 0 | 0 | 0 | 16 | 5.1s |

required 条数 = 3；collected = 3（选集方式 `lib:per_nodeid_exact,bin:multi_filter_exact`）。

## 5 必需 nodeid 完成表

> 本表由 `evidence/tools/ac_runner.py` 从 `cargo test -- --list` 索引解析 + 执行输出解析生成，非手工编辑。

| # | nodeid | 结果 |
|---|---|---|
| 1 | `lib::daemon::resources::tests::governor_action_derives_three_flags` | passed |
| 2 | `lib::daemon::fs_handlers::tests::pressure_reduced_worker_count_for_direct_values` | passed |
| 3 | `bin::resource_tick_tests::pressure_tick_enters_and_exits_with_gate_and_override` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 16 filtered out
test lib::daemon::resources::tests::governor_action_derives_three_flags ... ok
test lib::daemon::fs_handlers::tests::pressure_reduced_worker_count_for_direct_values ... ok
test bin::resource_tick_tests::pressure_tick_enters_and_exits_with_gate_and_override ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-2.lib.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-2.lib.daemon_resources_tests_governor_action_derives_three_flags.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-2.lib.daemon_fs_handlers_tests_pressure_reduced_worker_count_for_direct_values.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-2.bin.log`

## 7 判读

### 覆盖依据

三条 nodeid 覆盖 AC 的三个组成：`src/daemon/resources.rs:1929 governor_action_derives_three_flags`（lib）断言 Pressure 动作三 bool 全 true（reject_new_builds / evict_cold / reduce_workers）、Normal/Exit 全 false——即「驱逐」与「降档」由同一动作驱动；`src/daemon/fs_handlers.rs:4831 pressure_reduced_worker_count_for_direct_values`（lib）逐一断言降档公式 8→4、3→1、2→1、1→1（下限）、9→4，**lower bound 1 有独立断言**；`src/bin/cw_daemon.rs:980 pressure_tick_enters_and_exits_with_gate_and_override`（bin）走生产 tick 路径验证 Enter 时 set gate=false + override 生效（effective_build_worker_count 与 pressure_reduced_worker_count 对齐）与 Exit 时 gate 恢复 + override 清零。三条合起来才是「驱逐 + worker 降档（含下限）」的完整断言。

### 六条件逐条结论

| # | 条件 | 结论 | 依据 |
|---|---|---|---|
| 1 | run_revision == code_revision 且改动文件零漂移 | PASS | run_revision=d028e60bb94d3aaaf960b7976f3bab955a52f58b；code_revision(HEAD of evidence worktree)=d028e60bb94d3aaaf960b7976f3bab955a52f58b；worktree 未提交改动=0 个（无）；feature 相关改动文件漂移=0 个（无） |
| 2 | required nodeid 全部 passed | PASS | required 3 条，passed 3 条 |
| 3 | failures / errors / collection_errors 均为 0 | PASS | failures=0, errors=0, collection_errors=0 |
| 4 | required 集合内 skipped / xfail 为 0 | PASS | required 集合内 skipped/xfail=0 |
| 5 | deselected ∩ required = ∅ | PASS | deselected=∅；deselected ∩ required=∅（本批次用 --exact 精确列举，无排除机制；libtest filtered_out=16 为「本批次未选中其他 AC 的用例」，不属于被排除的 required 项） |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | PASS | rc=0, collected=3, len(required)=3 |

## 8 附件指针

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-05-2.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-2.lib.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-2.lib.daemon_resources_tests_governor_action_derives_three_flags.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-2.lib.daemon_fs_handlers_tests_pressure_reduced_worker_count_for_direct_values.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-2.bin.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
