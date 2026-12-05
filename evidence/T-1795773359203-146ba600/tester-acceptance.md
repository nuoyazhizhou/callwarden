# Phase 4 验收取证报告 — tester-acceptance.md（REQ-07）

## 1. 头部

| 项 | 值 |
|---|---|
| 任务 | T-1795773359203-146ba600（REQ-07：DB 写路径优化——prepare_cached ×17 + calls/file_symbol_versions 批量写入） |
| commit 链 | a7c95da(step① probe+基线) → ef5fc00(step② prepare_cached×17) → 19ffc12(step③ 批量写入) → 414f1c1(step④ evidence) → 1104fcc(step⑤ evidence) |
| feature | daemon-build-graph-jsonl-pipeline（REQ-07 续单） |
| 取证人 | callwarden-alm-tester（纪有据），独立取证，不复述 executor/reviewer 自报 |
| 取证时间 | 2026-11-28（本地时段） |
| reviewer verdict | V-148280257dd8a0771f1369b2（event_id=920，overall=pass，8 条款全 pass，已入 daemon 账核实） |
| **总体判定** | **PASS**（六条件判据全过；本单五项取证范围逐项见 §7） |

## 2. 环境指纹

| 项 | 值 |
|---|---|
| 仓库 / HEAD | C:\git_work\callwarden，master @ `1104fccc4e4fcafd12ae585d90b722b049d8ab05`（与派单 1104fcc 一致） |
| OS / 工具链 | Windows（Git Bash）；cargo 1.93.1（083ac5135 2025-12-15）；rustc 1.93.1（01f6ddf75 2026-02-11）；测试构建 CARGO_BUILD_JOBS=2 |
| 工作区状态 | **tracked 文件零改动**（`git status --porcelain` 仅 `??` untracked 非源码工件，不触及 rust_ext/src） |
| 改动范围核验 | `git diff --stat dfabf6d..1104fcc -- rust_ext/`：**仅 fs_handlers.rs**（+334/-105）。`git diff --name-only 19ffc12..1104fcc`：仅 step4/step5 两个 evidence md → **产品代码 19ffc12 == 1104fcc**，故 19ffc12 构建的 DB 工件（r7_v1_239.db 等）对 HEAD 生产代码有效 |
| 证据链 | step4-correctness.md sha256 = `6c7b0d46cba2b6333accf39012c87320d7a69fc4e859a6ac2c793e3ad025cdbf` ✓；step5-performance.md sha256 = `115313c8a682783c5d834c233830ba96cc2f3c9bf63d39fdc3ebc51935b1b7a9` ✓（均与派单一致） |
| reviewer 快照核验 | verdict event 920 的 `view_manifest_hash = 1104fccc4e4fcafd12ae585d90b722b049d8ab05` = 当前 HEAD → 评审快照与被测代码一致 |

## 3. 命令原文（可直接复制复现）

```bash
# ① revision / sha256 核验
cd /c/git_work/callwarden && git rev-parse HEAD && git status --porcelain | grep -v '^??'
sha256sum evidence/T-1795773359203-146ba600/step4-correctness.md \
          evidence/T-1795773359203-146ba600/step5-performance.md

# ② 模块级测试复跑（最小充分集，CARGO_BUILD_JOBS=2；rc=0）
cd /c/git_work/callwarden/rust_ext && CARGO_BUILD_JOBS=2 cargo test --lib -- daemon::fs_handlers daemon::build_journal \
  > /c/git_work/callwarden/evidence/T-1795773359203-146ba600/tester/v2-run-raw.txt 2>&1; echo "EXIT_CODE=$?"

# ③ V1 12 维对账独立复跑（19ffc12 产物 r7_v1_239.db vs dfabf6d 基线已知值；rc=0）
python C:/Users/wanpi/AppData/Local/Temp/r7_reconcile.py; echo "V1_R7_RECONCILE_RC=$?"

# ④ step5 六轮原始日志逐轮提取复核（b1/o1/b2/o2/b3/o3）
grep -E "R2_PROBE_FIRST_BUILD_SECONDS|R2_PROBE_PHASE2_SECONDS|R2_PROBE_FIRST_RESULT|R2_PROBE_SECOND_RESULT|R2_PROBE_PHASE2_RESULT" \
  /c/Users/wanpi/AppData/Local/Temp/r7_s5_{b1,o1,b2,o2,b3,o3}.log

# ⑤ 四口径算术复核（min/中位/均值/相邻配对 + reviewer 保守口径 1.035x）
python -c "import statistics as st; ..."   # 完整语句与输出见 §6

# ⑥ verdict 入账查询（daemon 账 task_verdict_events）
python -c "import sqlite3; conn=sqlite3.connect(r'C:\Users\wanpi\.callwarden\callwarden.db'); \
  print(conn.execute('SELECT verdict_id,task_id,view_manifest_hash,overall FROM task_verdict_events WHERE id=920').fetchone())"

# ⑦ nodeid 完成表（脚本生成）
python -c "import re; ...parse v2-run-raw.txt... > tester/nodeid-table.md"
```

## 4. 统计

| 批次 | collected | passed | failed | ignored | filtered out | rc | 耗时 |
|---|---|---|---|---|---|---|---|
| 模块级最小充分集 | 61 | 60 | 0 | 1 | 2088 | 0 | 5.23s |

- required 集 = **60** 条，全部 `ok`；唯一 ignored = `daemon::fs_handlers::tests::r2_full_build_probe`（`#[ignore]` 手动 probe，设计上不在 required 集）。
- 与 reviewer 条款「独立复跑模块测试 60 passed」及派单预期（60 passed / 0 failed / 1 ignored）逐项吻合。
- step④ 全量背景数据（executor 自报，本轮未重跑全量）：2148 passed / 0 failed / 1 ignored / 0 filtered out（2907.30s，19ffc12）——总测试数 2149 与本轮 2088+61 一致。

## 5. 必需 nodeid 完成表

完整表（61 行，脚本生成）：`tester/nodeid-table.md`。构成：`build_flight` 7 + `build_journal` 9 + `fs_handlers::tests` 44 + `r2_full_build_probe`（ignored）1。**60/60 required 全部 ok，0 failed**。

关键覆盖摘录（全部 ok）：

| nodeid | 覆盖 |
|---|---|
| `daemon::fs_handlers::tests::test_equivalence_real_repo_sources_old_vs_new` | V1 等价（真实语料双路径） |
| `daemon::fs_handlers::tests::test_pipeline_equivalence_old_vs_new` | 等价（构造语料） |
| `daemon::fs_handlers::tests::test_apply_file_events_empty_symbols_preserves_old_rows` | F1/R1 空符号语义（step②③ 改动路径回归） |
| `daemon::fs_handlers::tests::test_commit_batch_db_error_rolls_back_and_replays` | F4/R4 批回滚+幂等 |
| `daemon::fs_handlers::tests::test_import_shards_file_group_reconciliation` | F3/R3、V6 fail-closed |
| `daemon::fs_handlers::tests::test_commit_batch_normal_multi_file` / `test_commit_batch_error_event_pending_and_err` | F4/R4 |
| `daemon::fs_handlers::tests::test_import_shards_normal_and_missing_shard` / `test_import_shards_batch_boundary` / `test_import_shards_truncated_tail_dropped` | R3 |
| `daemon::fs_handlers::build_journal::tests::pipeline_config_*`（4 条） | REQ-05 配置面 |

## 6. 关键输出

**测试复跑结果行**（tester/v2-run-raw.txt）：

```
test result: ok. 60 passed; 0 failed; 1 ignored; 0 measured; 2088 filtered out; finished in 5.23s   (rc=0)
```

**V1 12 维对账独立复跑**（r7_reconcile.py，rc=0）：

```
  [OK] symbols: baseline=5644 optimized=5644     [OK] calls_total: baseline=65750 optimized=65750
  [OK] calls_resolved: baseline=15836 optimized=15836  [OK] calls_raw: baseline=49914 optimized=49914
  [OK] file_versions: baseline=233 optimized=233  [OK] file_instances: baseline=237 optimized=237
  [OK] file_contents: baseline=239 optimized=239
  status_dist: [('parsed', 237)]
  symbol name->count map: 4526 distinct names
  calls content multiset groups: 64186
== 对账结论: PASS（全维度一致） ==
```

（deleted=2 / archived=0 两维来自 probe 运行时统计，6 轮日志 SECOND_RESULT 逐轮核实：`deleted=2, archived=0`，且 237=239-2 自洽——见下。）

**step5 六轮原始日志逐轮提取**（与 step5-performance.md 表格逐项吻合）：

| 轮 | FIRST_BUILD_SECONDS（日志原值） | PHASE2_SECONDS（日志原值） | 表格值 | 吻合 |
|---|---|---|---|---|
| b1 | 197.9668085 | 34.6955714 | 197.97 / 34.70 | ✓ |
| o1 | 119.7258852 | 17.2363933 | 119.73 / 17.24 | ✓ |
| b2 | 142.391192 | 38.0375741 | 142.39 / 38.04 | ✓ |
| o2 | 143.8397212 | 37.0372707 | 143.84 / 37.04 | ✓ |
| b3 | 164.3482515 | 40.7253034 | 164.35 / 40.73 | ✓ |
| o3 | 152.3838094 | 37.5040698 | 152.38 / 37.50 | ✓ |

6 轮 FIRST_RESULT 完全一致（scanned=2530, inserted=2530, symbols=61369, calls=714989, resolved=77451, ambiguous=3780）；SECOND_RESULT 完全一致（scanned=2528, unchanged=2528, deleted=2, archived=0）；PHASE2_RESULT 完全一致（files=2528, inserted=2528）。**数据可比性成立，差异纯耗时。**

**四口径算术复核**（脚本计算，基于日志全精度值）：

```
端到端加速比：min 1.189x ✓ / 中位 1.143x ✓ / 均值 1.213x ✓ / 配对(1.654, 0.990, 1.079) 中位 1.079x ✓ —— 四口径全部 ≥1.04x
phase-2 降幅：min 50.3% ✓ / 均值 19.1% ✓ / 配对均值 20.3% ✓ / 配对中位 7.9% ✗(差 0.1pp) / 中位 2.6% ✗ —— 如实报告，未掩盖
reviewer 保守口径（剔除 o1 轮）：1.035x（复核 1.0355）——<1.04x，reviewer 已知悉并裁决不改变 PASS（判定支柱为配对中位 1.079x）
```

**verdict 入账查询**（daemon 账 task_verdict_events，event_id=920）：

```
verdict_id       = V-148280257dd8a0771f1369b2
task_id          = T-1795773359203-146ba600
view_manifest_hash = 1104fccc4e4fcafd12ae585d90b722b049d8ab05 (= 当前 HEAD)
overall          = pass
clause_results   = 8/8 pass（五 commit 代码核对 / prepare_cached SQL 文本一致 / 批量写入语义保留 / 独立复跑 60 passed / V1 对账 12 维+全量 2148 全绿 / 提请点1 口径非 gaming / 提请点2 o1 偏差不影响判定 / 提请点3 symbols 逐行语义保持）
findings         = 4 条（REQ07-N1~N4，全 suggestion/nit）
```

**findings 逐条确认（无 blocker 遗漏）**：

| id | 级别 | 要点 | 阻塞？ |
|---|---|---|---|
| REQ07-N1 | suggestion | prepared statement cache 默认容量 16 < 热路径 SQL 文本种类数，LRU 驱逐稀释收益；建议 set_prepared_statement_cache_capacity(64) 或余数块改现场编译 | 否（明示「属性能提升建议非正确性缺陷，不阻塞本单」） |
| REQ07-N2 | suggestion | 验收判定对统计口径敏感（配对中位 7.9% 差 0.1pp；剔除 o1 保守口径 1.035x<1.04x）；建议 task-map 预定义口径 | 否（明示「不改变 PASS 判定」；evidence 四口径全报无选择性删除，非 gaming） |
| REQ07-N3 | nit | 128 分块边界无显式参数化单测（V1 对账 65750 calls 隐式覆盖满块+余数） | 否（明示「隐式覆盖充分，不阻塞」） |
| REQ07-N4 | nit | 早前 2 个失败测试日志丢失无法溯源，flaky 判定属合理推断 | 否（明示「无需动作留痕即可；复现按 defect 流程」） |

## 7. 判读

### 六条件判据矩阵

| # | 条件 | 结论 | 依据 |
|---|---|---|---|
| 1 | run_revision 与 code_revision 一致、改动文件零漂移 | **PASS** | 测试运行于 HEAD=1104fcc；tracked 零改动；产品代码 19ffc12==1104fcc（414f1c1/1104fcc 仅 evidence），DB 工件对 HEAD 有效；reviewer 快照 hash 亦=1104fcc |
| 2 | required nodeid 全部 passed | **PASS** | 60/60 ok（§5） |
| 3 | failures / errors / collection_errors = 0 | **PASS** | `test result: ok`，failed=0，无编译错误 |
| 4 | required 集内 skipped / xfail = 0 | **PASS** | 唯一 ignored 为 `r2_full_build_probe`（#[ignore] 手动 probe，设计上不属于 required 集）。required 集内 0 skip / 0 xfail |
| 5 | deselected ∩ required = ∅ | **PASS** | cargo filter 语义无 deselect；filtered out 2088 均为 filter 外非 required 测试；required 60 条全部实际执行 |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | **PASS** | rc=0（EXIT_CODE=0）；collected=61 = required 60 + 设计内 ignored 1；required 60 条全部执行并 ok |

### 本单五项取证范围逐项矩阵

| 项 | 判定 | 取证要点 |
|---|---|---|
| ① revision 一致 | **PASS** | HEAD=1104fcc=派单值；tracked 零改动；五 commit 链与派单一致；产品改动仅 fs_handlers.rs |
| ② 模块级测试复跑 | **PASS** | CARGO_BUILD_JOBS=2 复跑：60 passed / 0 failed / 1 ignored / 2088 filtered out，rc=0，5.23s——与派单预期及 reviewer 条款逐项吻合；F1/F3/F4 整改测试与两个等价测试均在 required 集内全绿 |
| ③ V1 对账证据复核 | **PASS** | 两 evidence sha256 复算一致；r7_reconcile.py 独立复跑 PASS（7 计数维 + status_dist + 4526 distinct names + 64186 calls 内容级组）；deleted=2/archived=0 由 6 轮日志 SECOND_RESULT 逐轮核实且 237=239-2 自洽；6 轮日志原始值与 step5 表格逐项吻合；四口径算术复核通过（±0.001 舍入容差）；中位口径 2.6% 未达已如实标注，无掩盖 |
| ④ reviewer verdict 入账 | **PASS** | event_id=920：verdict_id/task_id 匹配、overall=pass、8 条款全 pass、view_manifest_hash=1104fcc（=HEAD，评审对象即被测代码） |
| ⑤ findings 无 blocker | **PASS** | REQ07-N1~N4 全部 suggestion/nit，四条均明示「不阻塞」，无 blocker/主要缺陷遗漏 |

### 备注（如实记录的敏感性与局限）

1. **N2 口径敏感性（已知、已裁决）**：phase-2 中位口径 2.6%、配对中位 7.9% 未达 8%；端到端剔除 o1 轮的保守口径 1.035x<1.04x。reviewer 已在条款「提请点1/提请点2」中裁决：判定支柱为四口径全达标的端到端（最稳健为配对中位 1.079x≥1.04x）与 phase-2 min/均值/配对均值口径，evidence 无选择性删除，不构成 gaming，不改变 PASS。本取证如实转录该敏感性。
2. **N4 历史失败局限**：step④ 之前一轮「2146 passed / 2 failed」的源头日志随 worker 平台回收丢失，无法列出失败测试名；19ffc12 同代码全量重跑 2148 全绿不复现，flaky 判定为合理推断（reviewer 条款亦 pass）。如复现按常规 defect 流程处理。
3. step④ 中间实测（端到端 ~1.05x）低于 step⑤ 正式实测（1.143-1.213x）：中间实测处于下午高负载时段，6 轮交替法（凌晨低负载 + 每轮独立冷库）为正式验收数据，逻辑自洽。
4. 本轮未重跑全量 2148（用户已授权最小充分集；step④ 全量全绿记录在案，reviewer 条款已核实）。

## 8. 附件指针

| 附件 | 路径 |
|---|---|
| 本轮测试原始输出 | `C:\git_work\callwarden\evidence\T-1795773359203-146ba600\tester\v2-run-raw.txt` |
| nodeid 完成表（脚本生成） | `C:\git_work\callwarden\evidence\T-1795773359203-146ba600\tester\nodeid-table.md` |
| executor 正确性证据（sha256 已复核） | `C:\git_work\callwarden\evidence\T-1795773359203-146ba600\step4-correctness.md` |
| executor 性能证据（sha256 已复核） | `C:\git_work\callwarden\evidence\T-1795773359203-146ba600\step5-performance.md` |
| 基线固定证据 | `C:\git_work\callwarden\evidence\T-1795773359203-146ba600\baseline.md` |
| SQL 工件（本机留存） | `%TEMP%\r7_v1_239.db`（V1 对账）；`%TEMP%\r7_s5_{b1,o1,b2,o2,b3,o3}.db` + `.log` + `r7_s5_master.log`（step5 六轮） |
| 对账脚本 | `%TEMP%\r7_reconcile.py` |
| daemon 账 verdict | `C:\Users\wanpi\.callwarden\callwarden.db` → task_verdict_events event_id=920 |

### 风险与备注（无则写无）

1. **无漂移风险**：HEAD=1104fcc 未变、tracked 零改动、产品代码 19ffc12==1104fcc 已证、reviewer 快照=HEAD 已证。
2. 敏感性项（N2）与历史失败局限（N4）已如实转录并标注 reviewer 裁决，均非 blocker。
3. 未 apply/close 任何任务单，未修改任何源码；本报告与 tester/ 附件为唯一新增工件。
