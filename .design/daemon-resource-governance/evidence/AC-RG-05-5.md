# AC-RG-05-5 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-05-5 |
| 所属 REQ | REQ-RG-05 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T8 |
| AC 断言 | RSS 读取跨平台可用（Windows GetProcessMemoryInfo / Linux /proc），失败返回 None 不 panic |

## 2 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows-11-10.0.26300-SP0 |
| rustc | rustc 1.93.1 (01f6ddf75 2026-02-11) |
| cargo | cargo 1.93.1 (083ac5135 2025-12-15) |
| Python（脚本宿主） | 3.13.14 |
| 仓库 HEAD（run_revision） | `d028e60bb94d3aaaf960b7976f3bab955a52f58b` |
| 证据 worktree | `C:\git_work\callwarden-wt-tester`（独立 worktree + 独立 CARGO_TARGET_DIR） |
| 测试包/target | `callwarden-core` / lib（`--lib`） |

## 3 命令原文

在 `C:\git_work\callwarden-wt-tester\rust_ext` 下执行：

```bash
cargo test -p callwarden-core --lib daemon::resources::tests::current_rss_bytes_never_panics_on_current_platform -- --exact
cargo test -p callwarden-core --lib daemon::resources::tests::current_rss_bytes_reads_nonzero_on_windows -- --exact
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
| 2 | 2 | 0 | 0 | 0 | 0 | 0 | 3.8s |

required 条数 = 2；collected = 2（选集方式 `lib:per_nodeid_exact`）。

## 5 必需 nodeid 完成表

> 本表由 `evidence/tools/ac_runner.py` 从 `cargo test -- --list` 索引解析 + 执行输出解析生成，非手工编辑。

| # | nodeid | 结果 |
|---|---|---|
| 1 | `lib::daemon::resources::tests::current_rss_bytes_never_panics_on_current_platform` | passed |
| 2 | `lib::daemon::resources::tests::current_rss_bytes_reads_nonzero_on_windows` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
test lib::daemon::resources::tests::current_rss_bytes_never_panics_on_current_platform ... ok
test lib::daemon::resources::tests::current_rss_bytes_reads_nonzero_on_windows ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-5.lib.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-5.lib.daemon_resources_tests_current_rss_bytes_never_panics_on_current_platform.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-5.lib.daemon_resources_tests_current_rss_bytes_reads_nonzero_on_windows.log`

## 7 判读

### 覆盖依据

两条 nodeid：`src/daemon/resources.rs:1880 current_rss_bytes_never_panics_on_current_platform` 用 catch_unwind 断言当前平台采样不 panic 且返回 Option<u64>（Some 或 None 都合法，正是 AC 的「失败返回 None 不 panic」契约）；`src/daemon/resources.rs:1889 current_rss_bytes_reads_nonzero_on_windows`（`#[cfg(windows)]`）断言 Windows 一线平台 GetProcessMemoryInfo 读到正数（证明不是恒 None 的空实现）。二者联立可排除「永远 None」与「panic」两种假实现。

### 六条件逐条结论

| # | 条件 | 结论 | 依据 |
|---|---|---|---|
| 1 | run_revision == code_revision 且改动文件零漂移 | PASS | run_revision=d028e60bb94d3aaaf960b7976f3bab955a52f58b；code_revision(HEAD of evidence worktree)=d028e60bb94d3aaaf960b7976f3bab955a52f58b；worktree 未提交改动=0 个（无）；feature 相关改动文件漂移=0 个（无） |
| 2 | required nodeid 全部 passed | PASS | required 2 条，passed 2 条 |
| 3 | failures / errors / collection_errors 均为 0 | PASS | failures=0, errors=0, collection_errors=0 |
| 4 | required 集合内 skipped / xfail 为 0 | PASS | required 集合内 skipped/xfail=0 |
| 5 | deselected ∩ required = ∅ | PASS | deselected=∅；deselected ∩ required=∅（本批次用 --exact 精确列举，无排除机制；libtest filtered_out=0 为「本批次未选中其他 AC 的用例」，不属于被排除的 required 项） |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | PASS | rc=0, collected=2, len(required)=2 |

### 覆盖缺口（不阻断本 AC 判定的部分断言）

- Linux /proc 分支在本平台（Windows）不可执行，属**未测**（非测了没过）；需 Linux 环境或 CI 矩阵补齐。

## 8 附件指针

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-05-5.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-5.lib.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-5.lib.daemon_resources_tests_current_rss_bytes_never_panics_on_current_platform.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-5.lib.daemon_resources_tests_current_rss_bytes_reads_nonzero_on_windows.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
