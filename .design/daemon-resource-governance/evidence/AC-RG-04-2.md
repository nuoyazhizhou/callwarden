# AC-RG-04-2 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-04-2 |
| 所属 REQ | REQ-RG-04 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T7 |
| AC 断言 | 优先级设置失败不阻断 build（fail-soft，返回 false 继续） |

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
cargo test -p callwarden-core --lib daemon::resources::tests::build_thread_priority_low_never_panics_and_returns_bool -- --exact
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
| 1 | 1 | 0 | 0 | 0 | 0 | 2264 | 1.7s |

required 条数 = 1；collected = 1（选集方式 `lib:multi_filter_exact`）。

## 5 必需 nodeid 完成表

> 本表由 `evidence/tools/ac_runner.py` 从 `cargo test -- --list` 索引解析 + 执行输出解析生成，非手工编辑。

| # | nodeid | 结果 |
|---|---|---|
| 1 | `lib::daemon::resources::tests::build_thread_priority_low_never_panics_and_returns_bool` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2264 filtered out
test lib::daemon::resources::tests::build_thread_priority_low_never_panics_and_returns_bool ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-04-2.lib.log`

## 7 判读

### 覆盖依据

`src/daemon/resources.rs:1870 build_thread_priority_low_never_panics_and_returns_bool` 用 `catch_unwind` 包住调用，断言不 panic 且返回类型为 bool（`let _: bool = ...` 类型级断言）。这正对应 AC 的 fail-soft 契约：调用方只看 bool，无论 true/false 都继续 build，函数本身不得 panic 或改变其他状态。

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

- 「build 路径不受影响」用的是类型/契约层证据（返回 bool、调用方忽略返回值），无「注入失败后 build 仍成功」的注入式端到端用例。当前平台正常路径返回 true，失败分支不可注入，属结构性论证（symbol-anchor A10 明确 spawn 语句不改结构、fail-soft）。

## 8 附件指针

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-04-2.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-04-2.lib.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
