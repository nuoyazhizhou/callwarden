# 阶段 0 检查点验收（tasks.md 2）

- 任务：`T-1796109280890-f141ae4c`「[ADR-S0] 检查点：阶段 0 验收」
- 步骤：`S-1796109280931-f3b70988`（audit，序号 0）
- 检查项：tasks.md 2；Requirements 3.3、13.6、15.1
- 复核基线：分支 `run/adr-s0-task1` @ `5b6af3ee826ed06df1558a63818b1c2e4bed207e`（阶段 0 实施任务 `T-1796109168740-d49b904c` 已 closed，14/14 step done）
- 执行时间：2026-12-02（Unix 1796176929）
- 执行身份：`agent_id=executor-adr-s1`，`agent_instance_id=executor-adr-s1-inst1`，`session_id=executor-adr-s1-20261202`，`role=executor`
- 采集位置：`C:\Users\wanpi\.callwarden\backups\stage0-adr-baseline-20261202\`（1.5 GiB，不入库，按清单 sha256 归档）

## 1. 验收矩阵

| # | tasks.md 2 验收条件 | 结论 | 证据 |
| --- | --- | --- | --- |
| 1 | 备份文件可打开且 `integrity_check = ok` | **PASS**（4/4 库） | 见 §2 与 §2.1 的读写连接复核；工具内置只读校验存在缺陷，见 F-1 |
| 2 | 摘要清单已产出 | **PASS** | 62 张 G 层表 `{table,row_count,sha256}`，见 §3 |
| 3 | workspace 分布表已产出 | **PASS** | 36 行分布表 + 8 项指标，见 §4 |
| 4 | 冻结门禁在 CI 运行 | **GAP** | 脚本本地通过，但无任何 workflow 引用，见 §5 与 F-2 |
| 5 | ADR 已落档 | **PASS** | `adr-003`~`adr-006` 四个文件，commit `4af7756`，见 §6 |
| 6 | PyO3 清单已产出 | **PASS** | `docs/design/pyo3-callsite-inventory.md`，commit `9c9e036` |
| 7 | 性能定性文档已产出 | **PASS** | `docs/design/perf-diagnosis-baseline.md`，commit `1babba0` |
| 8 | 阶段 0 无写入，无需回滚 | **N/A（符合设计）** | 阶段 0 仅只读采集 + 备份副本写入；回滚演练属阶段 1 检查点（task 6） |

结论：8 项中 6 项 PASS、1 项 GAP、1 项 N/A；另登记 1 项实现缺陷（F-1）与 1 项计划/契约缺口（F-2）。

## 2. 备份产物（生产数据根 4 类库）

采集方式：`daemon::migration::baseline_backup::build_baseline_manifest`（`VACUUM INTO` 一致性快照），
参数 `busy_timeout=15s / probe_git=true / distribution_budget=30s`。源库为生产数据根
`C:\Users\wanpi\.callwarden\`，备份写入上述采集目录（不覆盖、不删除任何生产文件）。

| 源库 | 备份文件 | 大小（字节） | 备份 SHA-256 | 源库备份前后 SHA-256（应相等） |
| --- | --- | --- | --- | --- |
| `callwarden.db` | `callwarden.db` | 1,579,880,448 | `3db0347fb774cee0a5a41762b8942c432be8baa124446806a93302a58c5f3c64` | `d86121e6…f60c1e`（前=后） |
| `registry.db` | `registry.db` | 45,056 | `9ae9a4e598406a930824ea7a04f65a04521b98bf4ab971d0c8e54c202be89242` | `165b3046…2bd1a2`（前=后） |
| `cas.db` | `cas.db` | 119,324,672 | `61483fa9ba058d7a3f6532f013bf9150a603a8d65212e16764c2bb73fbeb4055` | `5a571fc8…7ec355a`（前=后） |
| `global-cas.db` | `global-cas.db` | 94,208 | `c6f6ca88aca0a0d2ce8757e83c01480d80016c033d603a6f1ac7b654faa26cbd` | `0ef3dc34…730a2a`（前=后） |

- 清单文件：`baseline-manifest.json`，31,615 字节，SHA-256
  `6acbbc2d40c3e976aff520759e6ce635ef34624029f7077761042915da84eb4e`，`generated_at_unix=1796176929`。
- 源库前后哈希完全相等：采集期间未改动生产库（`VACUUM INTO` 不持写锁）。

### 2.1 `PRAGMA integrity_check` 复核（读写连接）

工具内置校验（`verify_integrity`）在默认参数下对含 FTS5 的库误判失败（F-1），因此本检查点改用
**读写连接**对每个备份副本复核，结果均为单行 `ok`：

```text
CW_CP_INTEGRITY ...\callwarden.db  verdict=ok
CW_CP_INTEGRITY ...\registry.db    verdict=ok
CW_CP_INTEGRITY ...\cas.db         verdict=ok
CW_CP_INTEGRITY ...\global-cas.db  verdict=ok
```

复核后 `callwarden.db` 备份哈希仍为 `3db0347f…5f3c64`（与清单记录一致），校验未篡改证据。

## 3. 治理表摘要清单（62 张 G 层表）

按 design §4.1 的 G 层清单逐表计算 `governance_table_digest`（与行物理顺序 / rowid / 页布局无关，CP-14）。
样例（完整 62 条见清单 `governance_digests`）：

| table | row_count | sha256 |
| --- | --- | --- |
| `workspaces` | 30 | `5f7541e4a4787639d3820ac41bdc029da8bc47807de563c132c84c01ce1307b1` |
| `workspace_reconciliation_aliases` | 3 | `33492ec3fc774d86a8f5b0fc078567e2e126f4e5653b01d5e006ef68ce9c95fb` |
| `tasks` | 1,928 | `b6bb3f024e02459140cde4760a5f42fe4686d2f02208486084619946279077bb` |

摘要是在**备份副本**上计算的，保证清单与备份是同一份数据（阶段 2 的零丢失校验以此为基线）。

## 4. workspace 分布表（36 行 + 8 项指标）

`workspace_distribution.metrics`：

| 指标 | 值 |
| --- | --- |
| `registry_rows` | 6 |
| `distinct_canonical_roots` | 2 |
| `path_alias_rate` | 0.6667（2/3 别名率，对应 F-12/M-07/M-08 的路径身份问题） |
| `file_instances_rows` | 54,488 |
| `distinct_content_hashes` | 52,083 |
| `content_duplication_rate` | 0.0441 |
| `total_symbols` | 435,922 |
| `out_of_bound_symbols` | 382,396 |
| `out_of_bound_symbol_rate` | 0.8772（对应 M-02/M-04 的收录越界） |

分布表 36 行按 `source=registry|graph` 列出每个 workspace 的 `canonical_root`、`category`、
`repo_common_dir`、文件/符号/调用计数、`abs_path_rel_rows`、`governance_refs`。

## 5. 冻结门禁（本地通过，CI 未接线）

命令（仓库根 = `run/adr-s0-task1`）：

```text
python scripts/ci/check_migration_freeze.py --mode no-new
✓ 迁移冻结门禁通过（mode=no-new, root=C:\git_work\callwarden-worker\runs\adr-s0-task1）
EXIT=0
```

基线清单存在：`scripts/ci/baselines/python_authority_refs.txt`（1,149 B）、
`scripts/ci/baselines/cargo_bins.txt`（80 B，`bin_count=3`、`autobins=absent`）。

**CI 接线核对**：`.github/workflows/` 下 11 个 workflow（含 `ci.yml`、`acceptance-gates.yml`）
全文检索 `scripts/ci`、`check_migration_freeze`、`check_` 均无该脚本调用；脚本仅被
`docs/design/perf-diagnosis-baseline.md:113` 与提交账本引用。⇒ tasks.md 2 的
「冻结门禁在 CI 运行」未达成（F-2）。

## 6. 阶段 0 实施任务 step → commit 对照（`T-1796109168740-d49b904c`）

| step | 内容 | commit |
| --- | --- | --- |
| 1.1 | 迁移冻结门禁 + 基线清单 | `92546c2` |
| 1.2 | `TimingReport` 与 `X-CW-Timing` | `e88cc3f` |
| 1.3 | CLI `--timing` | `a5600e9` |
| 1.4 | 只读库统计 `db_stats` | `2e54ec7` |
| 1.5 | workspace 分布表 | `c44ac5f` |
| 1.6 | `governance_table_digest` | `e609837` |
| 1.7 | 阶段 0 基线备份工具 | `8062d8c` |
| 1.8 | Benchmark_Harness W1–W9 | `65a2cda` |
| 1.9 | 性能诊断基线文档 | `1babba0` |
| 1.10 | PyO3 生产调用点清单（181 行/23 文件 grep 口径；87 调用点/19 文件排期口径） | `9c9e036` |
| 1.11 | ADR-003~006 落档 | `4af7756` |
| 1.12 | 计时开关集成测试 | `594cda6` |
| 1.13 | 摘要属性测试 CP-14 | `0c8dc3b` |
| 1.14 | 备份工具集成测试 | `64d7d5b` |

测试复核（本次重跑，`--no-default-features --features sqlite-bundled`）：

```text
tests\baseline_backup.rs  running 6 tests  test result: ok. 6 passed; 0 failed
tests\digest_props.rs     running 6 tests  test result: ok. 6 passed; 0 failed
tests\timing_flag.rs      running 6 tests  test result: ok. 6 passed; 0 failed
```

任务 1 的全量测试日志：`evidence\T-1796109168740-d49b904c\s0-full-test-run.log`
（271,616 B，SHA-256 `6816937082bc214541079aef9dbbb1d70578f5ecf0a75f53ad9c36e116b1b415`）。

## 7. 发现（findings）

### F-1（实现缺陷，owner：阶段 0 实施任务 1 的 `baseline_backup::verify_integrity`）

- 现象：用工具默认参数（`verify_integrity=true`）采集基线，主库备份校验失败并中止整批：

  ```text
  IntegrityFailed { path: "...\stage0-adr-baseline-20261202\callwarden.db",
    messages: ["unable to validate the inverted index for FTS5 table main.messages_fts:
               attempt to write a readonly database",
               "... main.sessions_fts ...", "... main.symbols_fts ..."] }
  ```

- 根因：`verify_integrity` 通过 `db_stats::open_readonly`（`mode=ro` + `query_only=1`）打开备份副本，
  而 SQLite 的 FTS5 `integrity-check` 需要向影子表写入校验数据，只读连接必然报错。
- 影响面：`callwarden.db` 含 `messages_fts`、`sessions_fts`、`symbols_fts`，因此阶段 0 基线工具在
  生产数据根上用默认参数**必然失败**，无法自证 tasks.md 2 的第 1 条验收；后续阶段 2 的零丢失校验
  若复用同一函数会重复踩到。
- 已核验：同一备份副本用**读写连接**执行 `PRAGMA integrity_check` 返回 `ok`（§2.1），⇒ 备份本身无损，
  缺陷在只读校验方式。
- 修复方向（本检查点 step 的 allowed path 仅限本证据文件，不得在检查点内改代码）：对**备份副本**用
  读写连接校验（备份不可变、允许写）；或在只读校验命中 FTS5 错误时 fail-closed 地报告
  「校验方式不支持」而不是判定备份损坏。修复属实现任务，须由 daemon 追加 `fix_defect` step 承载。

### F-2（计划/契约缺口，owner：Planner / 治理路径）

- 缺口：tasks.md 2 要求「冻结门禁在 CI 运行」，但阶段 0 全部 24 个顶层任务的白名单中没有任何一条包含
  `.github/workflows/**`；任务 1 的 allowed paths 只有 `scripts/ci/check_migration_freeze.py` 与
  `scripts/ci/baselines/*`。⇒ 门禁脚本已交付且本地通过，但**没有任务拥有 CI 接线权**。
- 影响：Requirement 3.3（CI_Gate 拒绝新增 `callwarden_core` 引用）与 19.AC-1 目前只靠人工执行，
  冻结约束在 CI 层面不成立。
- 处置建议：由 Planner 在阶段 4「门禁收紧、发布物检查与文档」（`T-1796110856410-c592f59c`）或新增
  Go/No-Go 子任务中显式加入 `.github/workflows/**` 白名单与门禁步骤；本检查点不越权修改。

## 8. 本次未覆盖（按 tasks.md 分工）

- 1.6 GB 库指纹 < 1 秒、测试不在生产数据根产生文件、相对登记根 / 绝对 `rel_path` 被拒绝、
  `E_STAGE1_PREREQ_MISSING` 生效：属**阶段 1 检查点**（`T-1796109581653-f8252ce8`）。
- 阶段 1 开关逐个关闭的回滚演练与 `CW_DAEMON_AUTHORITY_ID` pin 客户端连续性：同属阶段 1 检查点。
- 阶段 0 本身无写入，因此本次无回滚动作（符合 tasks.md 2「阶段 0 无写入，无需回滚」）。


## 9. 整改闭环（fix_defect step S-0406ab8562b3e6ce50ef2f52）

- 来源：reviewer block verdict `V-8410f0d9def0d406707cfb4f`（source step `S-1796109280931-f3b70988`），
  Finding1（F-2 CI 未接线）与 Finding2（F-1 verify_integrity 只读误判）均 owner_route=planner。
- 桥接结果：两项 finding 经内部 Planner/治理路径拆分为独立修复任务，均以完整 Contract 实施、
  reviewer pass、adjudicator closed：
  - F-1 → `T-1796184267022-0300b0fc`（closed）：verify_integrity 改读写连接，fix commit `2874d52`，
    pass verdict `V-62e9387be2205b342d35043e`；
  - F-2 → `T-1796184256035-7423bebc`（closed）：ci.yml 新增 migration-freeze-gate job，fix commit
    `fd1ea09`，pass verdict `V-65b44b22f6ccd55cab3b947d`。
- 合并（用户批准）：`run/adr-fix-f1` fast-forward 至 `8aa3c61` 后与 `run/adr-fix-f2` 合入
  `run/adr-s0-task1`（merge `c2fef7c`）；`run/adr-s0-task1` 再合入 `run/adr-s1-task1`（merge
  `9b2464a`），ledger 冲突按「保留双方条目」解决，JSON 校验 163 entries OK。
- 合并后验证：`check_migration_freeze.py --mode no-new` exit 0；`cargo test --test baseline_backup`
  7 passed（含 `fts5_database_backup_and_integrity_ok` 回归用例）。
- tasks.md 2 验收口径更新：「冻结门禁在 CI 运行」已由 migration-freeze-gate job 达成（合并后 ci.yml
  生效）；「备份可打开且 integrity ok」在 F-1 修复后于生产数据根成立。
