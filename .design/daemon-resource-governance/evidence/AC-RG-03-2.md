# AC-RG-03-2 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-03-2 |
| 所属 REQ | REQ-RG-03 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T6 |
| AC 断言 | 启动日志逐 workspace 报告 built/reused/skipped 计数 |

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
cargo test -p callwarden-core --bin cw-daemon startup_recover_tests::classify_startup_recover_states_and_priority -- --exact
cargo test -p callwarden-core --bin cw-daemon startup_recover_tests::startup_recover_log_line_formats -- --exact
cargo test -p callwarden-core --bin cw-daemon startup_recover_tests::ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt -- --exact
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
| 3 | 3 | 0 | 0 | 0 | 0 | 0 | 71.5s |

required 条数 = 3；collected = 3（选集方式 `bin:per_nodeid_exact`）。

## 5 必需 nodeid 完成表

> 本表由 `evidence/tools/ac_runner.py` 从 `cargo test -- --list` 索引解析 + 执行输出解析生成，非手工编辑。

| # | nodeid | 结果 |
|---|---|---|
| 1 | `bin::startup_recover_tests::classify_startup_recover_states_and_priority` | passed |
| 2 | `bin::startup_recover_tests::startup_recover_log_line_formats` | passed |
| 3 | `bin::startup_recover_tests::ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
test bin::startup_recover_tests::classify_startup_recover_states_and_priority ... ok
test bin::startup_recover_tests::startup_recover_log_line_formats ... ok
test bin::startup_recover_tests::ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-2.bin.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-2.bin.startup_recover_tests_classify_startup_recover_states_and_priority.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-2.bin.startup_recover_tests_startup_recover_log_line_formats.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-2.bin.startup_recover_tests_ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt.log`

## 7 判读

### 覆盖依据

AC 含「逐 ws 报告」与「三类计数」两部分，三条 bin nodeid 合成：`src/bin/cw_daemon.rs:558 classify_startup_recover_states_and_priority` 断言状态判定互斥且覆盖（0-pending→skipped、applied>0→built、retry 重放→built、cache 已有→reused、deferred/handler 失败→skipped，含「失败即使有计数也不记 built」的防御分支）；`:577 startup_recover_log_line_formats` 断言逐 ws 行含 ws=/status=/applied=/retry_recovered=/pending= 五字段，且**汇总行**含 total=/built=/reused=/skipped= 三类计数（即 AC 的计数报告）；`:638 ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt` 端到端锁 reused 分支的真实行为（预置 cache → recover 后条目存活、无构建计数）。以日志文本为断言对象，符合 AC 的「日志报告」口径。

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

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-03-2.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-2.bin.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-2.bin.startup_recover_tests_classify_startup_recover_states_and_priority.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-2.bin.startup_recover_tests_startup_recover_log_line_formats.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-03-2.bin.startup_recover_tests_ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
