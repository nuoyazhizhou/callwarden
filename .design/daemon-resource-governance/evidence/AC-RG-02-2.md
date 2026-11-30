# AC-RG-02-2 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-02-2 |
| 所属 REQ | REQ-RG-02 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T4 |
| AC 断言 | 驱逐后同 workspace 查询自愈：冷加载重建 snapshot 并返回正确结果（不再报 snapshot_not_ready） |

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
cargo test -p callwarden-core --lib daemon::snapshot_state::tests::test_query_symbol_self_heals_after_eviction -- --exact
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
| 1 | 1 | 0 | 0 | 0 | 0 | 0 | 10.4s |

required 条数 = 1；collected = 1（选集方式 `lib:per_nodeid_exact`）。

## 5 必需 nodeid 完成表

> 本表由 `evidence/tools/ac_runner.py` 从 `cargo test -- --list` 索引解析 + 执行输出解析生成，非手工编辑。

| # | nodeid | 结果 |
|---|---|---|
| 1 | `lib::daemon::snapshot_state::tests::test_query_symbol_self_heals_after_eviction` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
test lib::daemon::snapshot_state::tests::test_query_symbol_self_heals_after_eviction ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-02-2.lib.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-02-2.lib.daemon_snapshot_state_tests_test_query_symbol_self_heals_after_eviction.log`

## 7 判读

### 覆盖依据

`src/daemon/snapshot_state.rs:9512 test_query_symbol_self_heals_after_eviction` 是三段式端到端：①生产发布路径 build_and_publish_blocking → dispatch query.symbol 断言 ok=true + signature 正确；②`evict_idle(ZERO)` 全量清冷；③再次 dispatch 同一查询 → 断言 ok=true + signature + calls_out[0].target_name 与驱逐前**逐字段一致**。第三段正是自愈证据（旧行为会返回 snapshot_not_ready），且结果正确性有对照基线。

### 六条件逐条结论

| # | 条件 | 结论 | 依据 |
|---|---|---|---|
| 1 | run_revision == code_revision 且改动文件零漂移 | PASS | run_revision=d028e60bb94d3aaaf960b7976f3bab955a52f58b；code_revision(HEAD of evidence worktree)=d028e60bb94d3aaaf960b7976f3bab955a52f58b；worktree 未提交改动=0 个（无）；feature 相关改动文件漂移=0 个（无） |
| 2 | required nodeid 全部 passed | PASS | required 1 条，passed 1 条 |
| 3 | failures / errors / collection_errors 均为 0 | PASS | failures=0, errors=0, collection_errors=0 |
| 4 | required 集合内 skipped / xfail 为 0 | PASS | required 集合内 skipped/xfail=0 |
| 5 | deselected ∩ required = ∅ | PASS | deselected=∅；deselected ∩ required=∅（本批次用 --exact 精确列举，无排除机制；libtest filtered_out=0 为「本批次未选中其他 AC 的用例」，不属于被排除的 required 项） |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | PASS | rc=0, collected=1, len(required)=1 |

## 8 附件指针

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-02-2.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-02-2.lib.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-02-2.lib.daemon_snapshot_state_tests_test_query_symbol_self_heals_after_eviction.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
