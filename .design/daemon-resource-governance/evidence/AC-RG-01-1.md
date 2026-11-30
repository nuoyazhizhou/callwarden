# AC-RG-01-1 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-01-1 |
| 所属 REQ | REQ-RG-01 |
| feature | daemon-resource-governance |
| 判定 | **PASS** |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T2 |
| AC 断言 | 16GB 档机器首次启动后 daemon.toml 出现 [resources]，cache_max_bytes=536870912、build_parse_threads=2 |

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
cargo test -p callwarden-core --bin cw-daemon resources_assembly_tests::ac_rg_01_1_assembly_writes_tier1_resources_to_daemon_toml -- --exact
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
| 1 | 1 | 0 | 0 | 0 | 0 | 16 | 2.1s |

required 条数 = 1；collected = 1（选集方式 `bin:multi_filter_exact`）。

## 5 必需 nodeid 完成表

> 本表由 `evidence/tools/ac_runner.py` 从 `cargo test -- --list` 索引解析 + 执行输出解析生成，非手工编辑。

| # | nodeid | 结果 |
|---|---|---|
| 1 | `bin::resources_assembly_tests::ac_rg_01_1_assembly_writes_tier1_resources_to_daemon_toml` | passed |

## 6 关键输出

通过标志（libtest 结果行）：

```
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 16 filtered out
test bin::resources_assembly_tests::ac_rg_01_1_assembly_writes_tier1_resources_to_daemon_toml ... ok
```

原始日志（含完整 libtest 输出）：
- `C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-01-1.bin.log`

## 7 判读

### 覆盖依据

ac-map 要求「临时 HOME + 注入 HostProfile（mock 侦测值）→ 启动 → 读文件断言」。`src/bin/cw_daemon.rs:712 ac_rg_01_1_assembly_writes_tier1_resources_to_daemon_toml` 用 tempfile 注入配置路径（避免 HOME 竞态）+ `tier1_profile()` mock 16GB/8核/SSD 档，走生产装配函数 `assemble_resources_at`，断言 ①写回结果 Written ②文件含 `[resources]` ③文件含 `cache_max_bytes = 536870912` ④文件含 `build_parse_threads = 2` ⑤生效值 effective 同为 536870912/2。五条断言逐字对应 AC 文本，单条即可覆盖，无需补测。

### 六条件逐条结论

| # | 条件 | 结论 | 依据 |
|---|---|---|---|
| 1 | run_revision == code_revision 且改动文件零漂移 | PASS | run_revision=d028e60bb94d3aaaf960b7976f3bab955a52f58b；code_revision(HEAD of evidence worktree)=d028e60bb94d3aaaf960b7976f3bab955a52f58b；worktree 未提交改动=0 个（无）；feature 相关改动文件漂移=0 个（无） |
| 2 | required nodeid 全部 passed | PASS | required 1 条，passed 1 条 |
| 3 | failures / errors / collection_errors 均为 0 | PASS | failures=0, errors=0, collection_errors=0 |
| 4 | required 集合内 skipped / xfail 为 0 | PASS | required 集合内 skipped/xfail=0 |
| 5 | deselected ∩ required = ∅ | PASS | deselected=∅；deselected ∩ required=∅（本批次用 --exact 精确列举，无排除机制；libtest filtered_out=16 为「本批次未选中其他 AC 的用例」，不属于被排除的 required 项） |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | PASS | rc=0, collected=1, len(required)=1 |

## 8 附件指针

- junit 原件：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence\junit\AC-RG-01-1.xml`
- 运行日志：`C:/git_work/callwarden/.design/daemon-resource-governance/evidence/runs\AC-RG-01-1.bin.log`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 执行脚本：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\tools\ac_runner.py`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
