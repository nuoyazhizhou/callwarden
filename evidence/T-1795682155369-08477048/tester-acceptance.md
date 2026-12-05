# Phase 4 验收取证报告 — tester-acceptance.md

## 1. 头部

| 项 | 值 |
|---|---|
| 主任务 | T-1795682155369-08477048（daemon build_graph 两阶段 jsonl 流水线重构，REQ-01~06） |
| 整改单 | R1=0d0e44c（F1）/ R3=e38a376（F3）/ R4=fd9fefe（F4）/ R5=9dfc63a（F8/F9）/ R2=dfabf6d（F2+F5 取证） |
| feature | daemon-build-graph-jsonl-pipeline |
| 取证人 | callwarden-alm-tester（纪有据），独立取证，不复述 executor/reviewer 自报 |
| 取证时间 | 2026-11-27 17:57~18:05（UTC+8） |
| 复评结论参照 | reviewer verdict V-8911330d1dd269ac7a221c22 = PASS（F1-F12 关闭；N1🟡 V3 接受 1.26x；N2💭 V4 备查） |
| **总体判定** | **PASS**（六条件判据全过；V1~V6 逐项矩阵见 §7） |

## 2. 环境指纹

| 项 | 值 |
|---|---|
| 仓库 / HEAD | C:\git_work\callwarden，master @ `dfabf6d45cf0140c754d9aa402e3bacd8cdfbc60`（与派单一致） |
| OS / 工具链 | Windows（Git Bash）；cargo 1.93.1（083ac5135 2025-12-15）；rustc 1.93.1（01f6ddf75 2026-02-11） |
| 工作区状态 | **tracked 文件零改动**（`git status --porcelain` 仅 `??` untracked：`.design/`、`evidence/`、`.trae_*`、`.cw_query.py` 等非源码工件，均不触及 `rust_ext/src`，不污染测试执行） |
| 代码对应性核验 | `git diff fd9fefe..dfabf6d -- rust_ext/` = fs_handlers.rs +230 行（全部位于 `mod tests` 内，即 r2_full_build_probe）+ Cargo.toml +1 行（windows-sys feature `Win32_System_ProcessStatus`，probe 内存采样用）。**生产构建路径 fd9fefe == dfabf6d**，故 r2_new.db（构建于 fd9fefe）对 HEAD 生产代码有效 |
| 证据链 | r2-verification-log.md sha256 = `532d6667bf366293f93656e501607d5527d7f39a6eebf9b7c0fbcd2048a6eda7`（复算一致，与派单值相符） |
| 语料 | r2_corpus（rust_ext 源码副本 239 个 .rs）/ 10 倍语料（2530 个 .rs）/ r2_corpus3（230 个 .rs，kill 场景） |

## 3. 命令原文（可直接复制复现）

```bash
# V1 复跑：真实语料双路径等价单测（rc=0）
cd /c/git_work/callwarden/rust_ext && cargo test --lib test_equivalence_real_repo_sources_old_vs_new -- --nocapture \
  > /c/git_work/callwarden/evidence/T-1795682155369-08477048/tester/v1-run-raw.txt 2>&1; echo "EXIT_CODE=$?"

# V2 最小充分集：fs_handlers 模块级 + 受影响模块 build_journal（libtest 多 filter OR 语义；rc=0）
cd /c/git_work/callwarden/rust_ext && cargo test --lib -- daemon::fs_handlers daemon::build_journal \
  > /c/git_work/callwarden/evidence/T-1795682155369-08477048/tester/v2-run-raw.txt 2>&1; echo "EXIT_CODE=$?"

# V1 SQL 对账独立复跑（留存 DB 工件，rc=0）
python C:/Users/wanpi/AppData/Local/Temp/r2_reconcile.py; echo "V1_RECONCILE_RC=$?"

# V5 kill 恢复对账独立复跑（留存 DB 工件，rc=0）
python C:/Users/wanpi/AppData/Local/Temp/r2_kill_reconcile.py; echo "V5_RECONCILE_RC=$?"

# V3/V4 佐证：2530 文件大语料两库统计一致性（sqlite3 直查）
python -c "import sqlite3; [print(t, c.execute('SELECT COUNT(*) FROM symbols').fetchone()[0], ...) for ...]"
# 完整语句见 tester 附件与 §6 输出

# nodeid 完成表 + V3 算术（脚本生成，非手工编辑）
python /c/git_work/callwarden/evidence/T-1795682155369-08477048/tester/parse_cargo_output.py
```

说明：e2e 集成测试（tests/daemon_e2e.rs、p1_f_recovery_e2e.rs）经 grep 核实 **0 处引用** build_graph/import_shards/commit_batch，不纳入最小充分集；用户已授权不跑 2143 全量（当前库内总数 2149，增量来自整改新增测试）。

## 4. 统计

| 批次 | collected | passed | failed | ignored | filtered out | rc | 耗时 |
|---|---|---|---|---|---|---|---|
| V1（等价单测） | 1 | 1 | 0 | 0 | 2148 | 0 | 3.23s |
| V2（最小充分集） | 61 | 60 | 0 | 1 | 2088 | 0 | 12.51s |

- required 集 = **60** 条（V2 全部可执行测试；V1 单测含于其中且双跑均 ok）。
- 唯一 ignored = `daemon::fs_handlers::tests::r2_full_build_probe`（`#[ignore]` 手动 probe，设计上不在 required 集，详见 §7 条件 4）。
- 库内测试总数核验：2148+1 = 2088+61 = **2149**，两批一致。

## 5. 必需 nodeid 完成表

完整表（61 行，脚本生成，非手工编辑）：`tester/nodeid-table.md`。构成：`daemon::fs_handlers::build_flight::tests` 7 条 + `daemon::fs_handlers::build_journal::tests` 9 条 + `daemon::fs_handlers::tests` 44 条 + `r2_full_build_probe`（ignored，1 条）。**60/60 required 全部 `ok`，0 failed**。

整改/验收关键 nodeid 摘录（全部 ok）：

| nodeid | 覆盖 |
|---|---|
| `daemon::fs_handlers::tests::test_equivalence_real_repo_sources_old_vs_new` | V1（V1+V2 双跑均 ok） |
| `daemon::fs_handlers::tests::test_pipeline_equivalence_old_vs_new` | REQ-02 等价 |
| `daemon::fs_handlers::tests::test_apply_file_events_empty_symbols_preserves_old_rows` | F1/R1 空符号语义 |
| `daemon::fs_handlers::tests::test_import_shards_file_group_reconciliation` | F3/R3、V6 fail-closed 双向 |
| `daemon::fs_handlers::tests::test_import_shards_normal_and_missing_shard` | R3 缺失分片 |
| `daemon::fs_handlers::tests::test_import_shards_batch_boundary` | R3 批边界 |
| `daemon::fs_handlers::tests::test_import_shards_truncated_tail_dropped` | R3 截断容忍 |
| `daemon::fs_handlers::tests::test_commit_batch_db_error_rolls_back_and_replays` | F4/R4 批回滚+幂等重放 |
| `daemon::fs_handlers::tests::test_commit_batch_normal_multi_file` | F4/R4 |
| `daemon::fs_handlers::tests::test_commit_batch_error_event_pending_and_err` | F4/R4 |
| `daemon::fs_handlers::build_journal::tests::pipeline_config_*`（4 条） | REQ-05 配置面 |
| `daemon::fs_handlers::build_journal::tests::roundtrip_events` 等（9 条） | REQ-01 分片读写/清理 |

## 6. 关键输出

**V1 单测复跑**（v1-run-raw.txt:1302-1306，与 r2-verification-log.md 第 23-26 行逐字一致）：

```
R2_EQUIV_REAL_OLD=(symbols,calls,resolved,raw,versions,status)=(163, 2323, 393, 1930, 3, [("parsed", 3)])
R2_EQUIV_REAL_NEW=(symbols,calls,resolved,raw,versions,status)=(163, 2323, 393, 1930, 3, [("parsed", 3)])
R2_EQUIV_REAL_EMPTY_OLD=(163, 2323, 393, 1930, 3, [("parsed", 3)])
R2_EQUIV_REAL_EMPTY_NEW=(163, 2323, 393, 1930, 3, [("parsed", 3)])
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2148 filtered out; finished in 3.23s
```

**V1 全量 build SQL 对账（独立复跑 r2_reconcile.py，rc=0）**：

```
  [OK] symbols: old=5644 new=5644          [OK] calls_total: old=65750 new=65750
  [OK] calls_resolved: old=15836 new=15836  [OK] calls_raw: old=49914 new=49914
  [OK] file_versions: old=233 new=233       [OK] file_instances: old=237 new=237
  [OK] file_contents: old=239 new=239       [OK] status_dist: old=[('parsed', 237)] new=[('parsed', 237)]
  [OK] symbol name->count map identical: 4526 distinct names
  [OK] parsed rel_path set: 237 files
== 对账结论: PASS（全维度一致） ==
```

删除感知终态佐证：239 scanned → 237 file_instances 全 parsed，即 cas.rs/canonicalize.rs 2 文件实例被删（deleted=2）、0 归档（archived=0），与 log 中 probe JSON `R2_PROBE_SECOND_RESULT` 一致。

**V2 结果行**：`test result: ok. 60 passed; 0 failed; 1 ignored; 0 measured; 2088 filtered out; finished in 12.51s`

**V5 kill 恢复对账（独立复跑 r2_kill_reconcile.py，rc=0）**：

```
  [OK] symbols: kill_replay=5579 clean_ref=5579    [OK] calls_total: kill_replay=64999 clean_ref=64999
  [OK] calls_resolved: kill_replay=15579 clean_ref=15579  [OK] calls_raw: kill_replay=49420 clean_ref=49420
  [OK] file_versions: kill_replay=226 clean_ref=226 [OK] file_instances: kill_replay=230 clean_ref=230
  [OK] status_dist: identical=True  [OK] sym_names: identical=True (n=4469)  [OK] parsed_paths: identical=True (n=230)
== KILL RECOVERY: PASS ==
```

log 另记录 kill 编排：`KILL_AT_ROWS=70 TESTPID=10332 / CARGO_EXIT=1 / KILLED_MID_IMPORT rows=70`，重跑 `inserted=230`（无重复导入，幂等成立）、`R2_PROBE_BUILD_TMP_JSONL_LEFTOVER=4`（旧 runid 孤儿分片，cleanup_expired_shards 仅回收 >24h，设计行为，probe 以 `R2_PROBE_STRICT_SHARDS` 区分场景——源码 fs_handlers.rs:7034 核实）。

**V3 算术复核（脚本计算）**：

```
Amdahl: 1/(0.75+0.25/4) = 1.230769 ≈ 1.23x（与 log 论证一致）
239 文件:  33.4983451/29.2292062  = 1.146057 ≈ 1.15x（与 log 一致）
2530 文件: 201.6907511/159.498924 = 1.264527 ≈ 1.26x（与 log 一致）
```

**V3/V4 佐证（2530 文件大语料两库 sqlite3 直查）**：OLD_BIG 与 NEW_BIG 均 symbols=61369 / calls=714989 / resolved=77451 / file_instances=2530——统计完全一致，与 log §c 记录相符（V4 内存采样 25MB@239 / 160MB@2530，源码接口 fs_handlers.rs:6963 r2_current_private_bytes + :7059 输出核实）。

**V6 源码核实**：`import_shards(expected_files: usize)`（fs_handlers.rs:2038）→ 阶段一累加 `expected_files += stats.files`（:2160/:2406）→ 导入后 `if imported_file_groups != expected_files { ...Err("build_graph 分片对账失败: 实际导入 file 组数 … != 阶段一解析文件数 …（存在静默丢文件，拒绝静默通过）") }`（:2118-2121）→ fail-closed 成立；双向单测 `test_import_shards_file_group_reconciliation`（一致→Ok / 少导→Err）在 V2 批次 ok。

## 7. 判读

### 六条件判据矩阵（V1+V2 批次）

| # | 条件 | 结论 | 依据 |
|---|---|---|---|
| 1 | run_revision 与 code_revision 一致、改动文件零漂移 | **PASS** | 测试运行于 HEAD=dfabf6d（run revision）；tracked 文件零改动；生产路径与 fd9fefe 逐字节一致（§2 已证），DB 工件有效 |
| 2 | required nodeid 全部 passed | **PASS** | 60/60 ok（§5） |
| 3 | failures / errors / collection_errors = 0 | **PASS** | 两批 `test result: ok`，failed=0，无编译错误（仅既有 warning） |
| 4 | required 集内 skipped / xfail = 0 | **PASS** | 唯一 ignored 为 `r2_full_build_probe`（#[ignore] 手动大语料 probe，设计上不属于 required 集；其功能由 V1/V5 的 DB 工件独立复核覆盖）。required 集内 0 skip / 0 xfail |
| 5 | deselected ∩ required = ∅ | **PASS** | cargo filter 语义无 deselect；filtered out 2088/2148 均为 filter 外非 required 测试；required 60 条全部实际执行 |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | **PASS** | rc=0（两批 EXIT_CODE=0）；collected=61 = required 60 + 设计内 ignored 1；required 60 条全部执行并 ok |

### V1~V6 逐项矩阵

| 项 | 判定 | 取证要点 |
|---|---|---|
| V1 等价对账 | **PASS** | 单测复跑 ok + 四组 R2_EQUIV 与 log 逐字一致；全量 build SQL 对账独立复跑全维度一致（symbols=5644 / calls=65750 / resolved=15836 / raw=49914 / versions=233 / instances=237 / contents=239 / 4526 distinct names / 237 parsed paths；deleted=2、archived=0 由 239→237 终态与 probe JSON 互证） |
| V2 回归 | **PASS** | 最小充分集（fs_handlers 模块级 52 + build_journal 9 = 60 required + 1 设计内 ignored）60/60 ok；e2e 集不涉及改动面（0 引用），不纳入 |
| V3 性能 | **PASS（按 reviewer 裁决记录）** | 1.15x / 1.26x 实测算术复核一致；Amdahl 1/(0.75+0.25/4)=1.23x 论证吻合；大语料两库统计一致。**plan 原目标 ≥2.5x 未达成——如实记录**，reviewer V-8911330d1dd269ac7a221c22 已裁决接受 1.26x 并建议 DB 写优化另立新单（N1🟡） |
| V4 内存 | **PASS（记录复核）** | 25MB（239 文件）/ 160MB（2530 文件）采样记录在 log §c（sha256 校验通过）；采样方法源码核实（GetProcessMemoryInfo PrivateUsage，进程内 50ms）。未重跑（派单明确不要求），按证据链采纳 |
| V5 kill 恢复 | **PASS** | 幂等重放独立复核：kill 中途（70/230 行 taskkill /F，cargo exit 1）→ 同库重跑 inserted=230 无重复 → r2_kill.db vs r2_kill_ref.db 全维度一致（5579/64999/15579/49420/226/230 + 4469 符号名 + 230 路径）；4 个旧 runid 孤儿分片为设计行为（cleanup_expired_shards >24h），源码核实 |
| V6 jsonl 完整性 | **PASS** | import_shards expected_files 对账 fail-closed 源码核实（fs_handlers.rs:2118-2121 拒绝静默丢文件）；缺失分片/批边界/截断尾/组数对账四类单测全绿 |

### REQ 覆盖

REQ-01（分片读写/清理，build_journal 9 单测）✅；REQ-02（parse 拆分等价，V1+pipeline 等价单测+F1 单测）✅；REQ-03（并行流水线，V2+V3）✅；REQ-04（批量导入，V6+V5）✅；REQ-05（配置面，pipeline_config 4 单测）✅；REQ-06（测试回归，V2 全绿）✅；R1/R3/R4/R5 整改对应单测全绿 ✅；R2 取证单 V1/V3/V4/V5 复核 ✅。

## 8. 附件指针

| 附件 | 路径 |
|---|---|
| V1 原始输出 | `C:\git_work\callwarden\evidence\T-1795682155369-08477048\tester\v1-run-raw.txt` |
| V2 原始输出 | `C:\git_work\callwarden\evidence\T-1795682155369-08477048\tester\v2-run-raw.txt` |
| nodeid 完成表 + V3 算术（脚本生成） | `C:\git_work\callwarden\evidence\T-1795682155369-08477048\tester\nodeid-table.md` |
| 解析脚本 | `C:\git_work\callwarden\evidence\T-1795682155369-08477048\tester\parse_cargo_output.py` |
| executor R2 取证日志（sha256 已复核） | `C:\git_work\callwarden\evidence\T-1795682155369-08477048\r2-verification-log.md` |
| SQL 工件（本机留存） | `%TEMP%\r2_old.db`、`r2_new.db`、`r2_old_big.db`、`r2_new_big.db`、`r2_kill.db`、`r2_kill_ref.db` |
| 对账脚本 | `%TEMP%\r2_reconcile.py`、`r2_kill_reconcile.py`、`r2_kill.py` |

### 风险与备注（无则写无）

1. **无漂移风险**：HEAD 未变、rust_ext tracked 零改动、生产路径 fd9fefe==dfabf6d 已证。
2. V3 时序与 V4 内存数值取自 log 记录（sha256 链完整），未重跑（派单明确不要求）；其统计终态已独立 SQL 复核。旧基线 worktree `callwarden-r2-old` 已清理，r2_old.db/r2_old_big.db 为留存对照证据。
3. 库内测试总数 2149（派单备忘 2143 为整改新增测试前的数值），非漂移。
4. 未 apply/close 任何任务单，未修改任何源码；本报告与 tester/ 附件为唯一新增工件。
