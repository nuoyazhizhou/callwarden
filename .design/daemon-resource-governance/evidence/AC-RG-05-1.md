# AC-RG-05-1 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-05-1 |
| 所属 REQ | REQ-RG-05 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T8 |
| AC 断言 | RSS 连续超软限 → 新 build 被拒（错误码 build_memory_pressure），进行中 build 不受影响 |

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
cargo test -p callwarden-core --lib daemon::fs_handlers::tests::test_async_gate_closed_rejects_build_with_memory_pressure_code -- --exact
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
| 1 | `lib::daemon::fs_handlers::tests::test_async_gate_closed_rejects_build_with_memory_pressure_code` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2264 filtered out
test lib::daemon::fs_handlers::tests::test_async_gate_closed_rejects_build_with_memory_pressure_code ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-1.lib.log`

## 7 判读

### 覆盖依据

`src/daemon/fs_handlers.rs:5914 test_async_gate_closed_rejects_build_with_memory_pressure_code` 走真实 RPC 入口 `handle_build_graph_async`：关闭全局 gate → 断言 err.code == "build_memory_pressure"，且 `!flights.is_running(root_key)`（begin 前拒绝、不占单飞）、`flights.last(root_key).is_none()`（不写 lastBuild）；随后复位 gate → 断言不再返回该错误码且落到既有「db 未配置」路径（证明拒绝来源确为 gate 而非其他分支）。gate 检查点位置 `fs_handlers.rs:2842`（`if !memory_gate_open()`）确在 `flights.begin` 之前，满足 AC 的「新 build 被拒」与「不打断进行中 build」的时序前提。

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

- 「进行中 build 不受影响」半句为**结构性覆盖 + 间接断言**：gate 只在 `flights.begin` 前检查（fs_handlers.rs:2842 vs begin 调用 ~:2862），已过 begin 的 build 不会被中断；测试断言了「拒绝路径不占单飞/不写 lastBuild」，但没有「先起一个 build，再关 gate，断言前者仍成功」的并发对撞用例。建议补：并发注入式用例（长 build + 中途关 gate → 前者 rc/结果不变）。属 GAP-RG05-1。
- AC 文本的触发条件是「RSS 连续超软限」，本用例直接操纵 gate（绕过 MemoryGovernor→gate 的因果链）；因果链本身由 AC-RG-05-2/05-3 的 `pressure_tick_enters_and_exits_with_gate_and_override` + `governor_hysteresis_sequence` 覆盖，二者联立才闭合「RSS 超限 → gate 关闭 → 构建被拒」。

## 8 附件指针

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-05-1.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-05-1.lib.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
