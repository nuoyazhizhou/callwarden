# AC-RG-03-1 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-03-1 |
| 所属 REQ | REQ-RG-03 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T6 |
| AC 断言 | 0 pending staging entries 的 workspace 启动恢复不构建 snapshot（回归锁） |

## 2 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows-11-10.0.26300-SP0 |
| rustc | rustc 1.93.1 (01f6ddf75 2026-02-11) |
| cargo | cargo 1.93.1 (083ac5135 2025-12-15) |
| Python（脚本宿主） | 3.13.14 |
| 仓库 HEAD（run_revision） | `d028e60bb94d3aaaf960b7976f3bab955a52f58b` |
| 证据 worktree | `C:\git_work\callwarden-wt-tester`（独立 worktree + 独立 CARGO_TARGET_DIR） |
| 测试包/target | `callwarden-core` / bin（`--bin cw-daemon`） |

## 3 命令原文

在 `C:\git_work\callwarden-wt-tester\rust_ext` 下执行：

```bash
cargo test -p callwarden-core --bin cw-daemon startup_recover_tests::ac_rg_03_1_zero_pending_workspace_no_snapshot_build -- --exact
cargo test -p callwarden-core --bin cw-daemon startup_recover_tests::ac_rg_03_1b_empty_staging_log_zero_pending -- --exact
cargo test -p callwarden-core --bin cw-daemon startup_recover_tests::ac_rg_03_1c_pending_without_publisher_deferred_no_build -- --exact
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
| 3 | 3 | 0 | 0 | 0 | 0 | 0 | 216.1s |

required 条数 = 3；collected = 3（选集方式 `bin:per_nodeid_exact`）。

## 5 必需 nodeid 完成表

> 本表由 `evidence/tools/ac_runner.py` 从 `cargo test -- --list` 索引解析 + 执行输出解析生成，非手工编辑。

| # | nodeid | 结果 |
|---|---|---|
| 1 | `bin::startup_recover_tests::ac_rg_03_1_zero_pending_workspace_no_snapshot_build` | passed |
| 2 | `bin::startup_recover_tests::ac_rg_03_1b_empty_staging_log_zero_pending` | passed |
| 3 | `bin::startup_recover_tests::ac_rg_03_1c_pending_without_publisher_deferred_no_build` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
test bin::startup_recover_tests::ac_rg_03_1_zero_pending_workspace_no_snapshot_build ... ok
test bin::startup_recover_tests::ac_rg_03_1b_empty_staging_log_zero_pending ... ok
test bin::startup_recover_tests::ac_rg_03_1c_pending_without_publisher_deferred_no_build ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-1.bin.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-1.bin.startup_recover_tests_ac_rg_03_1_zero_pending_workspace_no_snapshot_build.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-1.bin.startup_recover_tests_ac_rg_03_1b_empty_staging_log_zero_pending.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-1.bin.startup_recover_tests_ac_rg_03_1c_pending_without_publisher_deferred_no_build.log`

## 7 判读

### 覆盖依据

AC 是回归锁，需要锁住三种「不该构建」的启动形态，故三条 nodeid（全部 bin，全部走生产 `recover_all_workspaces_with_snapshot`）：`src/bin/cw_daemon.rs:597 ac_rg_03_1_zero_pending_workspace_no_snapshot_build`（注册 ws 但无 staging entry → recovered==0 且 cache.get(ws).is_none() 且 len==0）为主锁；`:617 ac_rg_03_1b_empty_staging_log_zero_pending` 锁「staging.log 存在但 0 条 entry」这一形态；`:658 ac_rg_03_1c_pending_without_publisher_deferred_no_build` 锁 deferred 分支（有 pending 但 publisher 不可用 → 不构建、且 pending 保留 3 条不丢数据）。三条覆盖「0-pending 的两种形态 + deferred」全集，任一劣化为启动构建都会红。

### 六条件逐条结论

| # | 条件 | 结论 | 依据 |
|---|---|---|---|
| 1 | run_revision == code_revision 且改动文件零漂移 | PASS | run_revision=d028e60bb94d3aaaf960b7976f3bab955a52f58b；code_revision(HEAD of evidence worktree)=d028e60bb94d3aaaf960b7976f3bab955a52f58b；worktree 未提交改动=0 个（无）；feature 相关改动文件漂移=0 个（无） |
| 2 | required nodeid 全部 passed | PASS | required 3 条，passed 3 条 |
| 3 | failures / errors / collection_errors 均为 0 | PASS | failures=0, errors=0, collection_errors=0 |
| 4 | required 集合内 skipped / xfail 为 0 | PASS | required 集合内 skipped/xfail=0 |
| 5 | deselected ∩ required = ∅ | PASS | deselected=∅；deselected ∩ required=∅（本批次用 --exact 精确列举，无排除机制；libtest filtered_out=0 为「本批次未选中其他 AC 的用例」，不属于被排除的 required 项） |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | PASS | rc=0, collected=3, len(required)=3 |

## 8 附件指针

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-03-1.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-1.bin.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-1.bin.startup_recover_tests_ac_rg_03_1_zero_pending_workspace_no_snapshot_build.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-1.bin.startup_recover_tests_ac_rg_03_1b_empty_staging_log_zero_pending.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-1.bin.startup_recover_tests_ac_rg_03_1c_pending_without_publisher_deferred_no_build.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
