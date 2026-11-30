# AC-RG-04-1 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-04-1 |
| 所属 REQ | REQ-RG-04 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T7 |
| AC 断言 | cw-build-graph 线程与解析 worker 线程优先级低于 normal（Windows BELOW_NORMAL / Unix nice>0） |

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
cargo test -p callwarden-core --lib daemon::resources::tests::build_thread_priority_low_is_thread_scoped_and_below_normal -- --exact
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
| 1 | 1 | 0 | 0 | 0 | 0 | 2264 | 1.9s |

required 条数 = 1；collected = 1（选集方式 `lib:multi_filter_exact`）。

## 5 必需 nodeid 完成表

> 本表由 `evidence/tools/ac_runner.py` 从 `cargo test -- --list` 索引解析 + 执行输出解析生成，非手工编辑。

| # | nodeid | 结果 |
|---|---|---|
| 1 | `lib::daemon::resources::tests::build_thread_priority_low_is_thread_scoped_and_below_normal` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2264 filtered out
test lib::daemon::resources::tests::build_thread_priority_low_is_thread_scoped_and_below_normal ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-04-1.lib.log`

## 7 判读

### 覆盖依据

`src/daemon/resources.rs:1845 build_thread_priority_low_is_thread_scoped_and_below_normal`（`#[cfg(windows)]`，当前平台为 Windows 故存在）在**独立线程内**调用 `set_build_thread_priority_low()` 并用 `GetThreadPriority(GetCurrentThread())` 读回，断言 priority < THREAD_PRIORITY_NORMAL。判别力关键：读回用线程级 API，若实现误用进程级 `SetPriorityClass` 本用例会失败（测试注释明示为红线），故能有效区分「线程作用域」与「进程作用域」。

### 六条件逐条结论

| # | 条件 | 结论 | 依据 |
|---|---|---|---|
| 1 | run_revision == code_revision 且改动文件零漂移 | PASS | run_revision=d028e60bb94d3aaaf960b7976f3bab955a52f58b；code_revision(HEAD of evidence worktree)=d028e60bb94d3aaaf960b7976f3bab955a52f58b；worktree 未提交改动=0 个（无）；feature 相关改动文件漂移=0 个（无） |
| 2 | required nodeid 全部 passed | PASS | required 1 条，passed 1 条 |
| 3 | failures / errors / collection_errors 均为 0 | PASS | failures=0, errors=0, collection_errors=0 |
| 4 | required 集合内 skipped / xfail 为 0 | PASS | required 集合内 skipped/xfail=0 |
| 5 | deselected ∩ required = ∅ | PASS | deselected=∅；deselected ∩ required=∅（本批次用 --exact 精确列举，无排除机制；libtest filtered_out=2264 为「本批次未选中其他 AC 的用例」，不属于被排除的 required 项） |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | PASS | rc=0, collected=1, len(required)=1 |

### 覆盖缺口（不阻断本 AC 判定的部分断言）

- Unix 侧（nice>0）在本平台不可执行（`#[cfg(windows)]` 门控），本轮无 Unix 证据；AC 的 Unix 半句在本工作环境属未测（不是测了没过）。若要补齐需 Linux/CI 环境执行同一用例的 unix 变体。

## 8 附件指针

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-04-1.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-04-1.lib.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
