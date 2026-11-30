# AC-RG-01-4 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-01-4 |
| 所属 REQ | REQ-RG-01 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T1 |
| AC 断言 | 侦测 API 失败 → fail-soft 回退 16GB 档 + WARN，进程不 panic |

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
cargo test -p callwarden-core --lib daemon::resources::tests::apply_profile_detect_failure_takes_tier1 -- --exact
cargo test -p callwarden-core --lib daemon::resources::tests::detect_host_profile_smoke_current_platform -- --exact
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
| 1 | `lib::daemon::resources::tests::apply_profile_detect_failure_takes_tier1` | passed |
| 2 | `lib::daemon::resources::tests::detect_host_profile_smoke_current_platform` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
test lib::daemon::resources::tests::apply_profile_detect_failure_takes_tier1 ... ok
test lib::daemon::resources::tests::detect_host_profile_smoke_current_platform ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-01-4.lib.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-01-4.lib.daemon_resources_tests_apply_profile_detect_failure_takes_tier1.log`
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-01-4.lib.daemon_resources_tests_detect_host_profile_smoke_current_platform.log`

## 7 判读

### 覆盖依据

AC 明确允许「feature 无法 mock 时以返回值兜底分支覆盖」。`src/daemon/resources.rs:1624 apply_profile_detect_failure_takes_tier1` 用 `HostProfile{total_ram_bytes:0, cpu_cores:1, disk_type:Unknown}`（侦测失败的返回值形态）驱动 apply_profile，断言落到 16GB 档（TIER1_CACHE_MAX_BYTES/WORKSPACES/PARSE_THREADS）+ memory_soft_limit 取 2GB 下限（RAM=0 → 20% 为 0 → 下限兜底），即 fail-soft 映射链成立。`src/daemon/resources.rs:1479 detect_host_profile_smoke_current_platform` 断言真实侦测在当前平台不 panic 且返回值域合法（cpu_cores>=1、disk_type ∈ 合法枚举；Windows 上 RAM>0），守住「进程不 panic」半句。二者合成 AC 全貌：失败输入→保守档（确定性单测）+ 真实 API 不炸（平台 smoke）。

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

- 「+ WARN」半句同样依赖 eprintln（resources.rs:474 GlobalMemoryStatusEx 失败分支 / :1642 apply_profile 0-RAM 判定），无断言捕获；与 AC-RG-01-3 同一类缺口。

## 8 附件指针

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-01-4.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-01-4.lib.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-01-4.lib.daemon_resources_tests_apply_profile_detect_failure_takes_tier1.log`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-01-4.lib.daemon_resources_tests_detect_host_profile_smoke_current_platform.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
