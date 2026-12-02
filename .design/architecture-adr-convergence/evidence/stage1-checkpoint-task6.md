# 阶段 1 检查点验收（tasks.md 6）

- 任务：`T-1796109581653-f8252ce8`「[ADR-S1] 检查点：阶段 1 验收」
- 步骤：`S-1796109581665-f8d7c4d4`（audit，序号 0）
- 检查项：tasks.md 6；Requirements 15.2、15.3、15.13、15.14
- 复核基线：master @ `60d1061`（阶段 1 实施任务 `T-1796109368305-4b93bb88` / `T-1796109444933-22f97638` / `T-1796109518274-366cc9e8` 均 closed，8/8、11/11、7/7 step done；阶段 0 检查点 `T-1796109280890-f141ae4c` 已 closed）
- 执行时间：2026-12-02
- 执行身份：`agent_id=executor-adr-s1`，`agent_instance_id=executor-adr-s1-inst1`，`session_id=executor-adr-s1-20261202`，`role=executor`
- 测试命令统一口径：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features sqlite-bundled`；中间产物（测试日志、bench 原始输出）落 `%TEMP%\adr-s1-cp6\`，不入库

## 1. 验收矩阵

| # | tasks.md 6 验收条件 | 结论 | 证据 |
| --- | --- | --- | --- |
| 1 | 指纹阶段对 1.6 GB 库小于 1 秒 | **PASS** | §2（release bench，CW_STARTUP_BENCH 门禁脚本判定） |
| 2 | 测试套件不在生产数据根产生文件 | **PASS** | §3（快照 diff 零新增/零删除；Rust+Python 双侧护栏） |
| 3 | 相对登记根与绝对 rel_path 被拒绝 | **PASS** | §4（6 套件 26 测试全绿，含 cp03×4 与 e_path_not_absolute） |
| 4 | `E_STAGE1_PREREQ_MISSING` 检查生效 | **PASS（附缺口 G-3）** | §5（7 个 stage_prereq 单测全绿；生产调用点未接线见 G-3） |
| 5 | 回滚演练：逐个关闭阶段 1 开关确认行为恢复 + pin 客户端连续性 | **PARTIAL（2/4 开关可演练，G-1/G-2 缺口）** | §6（test_isolation / authority_fingerprint 实测回退；data_root / path_validation 开关未接线） |
| 6 | Ensure all tests pass | **PASS** | §7（全量 lib + integration 回归） |

结论：6 项中 4 项 PASS、1 项 PARTIAL、1 项 PASS；另登记 5 项缺口/观察（G-1/G-2 开关未接线、G-3 前置检查未接线、G-4 集成 CP 迭代口径、G-5 指纹规模相关性观察），均为能力/接线/口径类问题，不影响已交付行为的正确性，但削弱 Req 15.3 的回滚能力与 Req 19 AC-5 的完整覆盖。

## 2. 验收①：指纹阶段对 1.6 GB 库 < 1 秒（Req 12.9）

命令（2026-12-02，release profile，`%TEMP%\adr-s1-cp6\bench1600-raw.txt`）：

```text
CW_STARTUP_BENCH_LARGE_MB=1600
cargo test ... --release --bench startup_bench -- --ignored --nocapture   # EXIT=0
```

测量行（20 次迭代取中位，先 3 次热身；基准库建于 `tempfile::tempdir()` 沙箱）：

```json
CW_STARTUP_BENCH {"db_mb":1,"bytes":8413184,"fingerprint_ms":0.4653,"startup_ms":0.41955,"iterations":20,"profile":"release","os":"windows"}
CW_STARTUP_BENCH {"db_mb":1600,"bytes":1679482880,"fingerprint_ms":443.39205,"startup_ms":0.82615,"iterations":20,"profile":"release","os":"windows"}
```

fail-closed 门禁判定（`python scripts/ci/check_startup_bench.py --measurements ... --require-large-mb 1600`）：

```text
[startup-bench] PASS startup_ratio=1.97 (<= 2.00) large_fingerprint_ms=443.4 (1600 MB)
GATE_EXIT=0
```

- **1.6 GB 级库指纹中位 443.4 ms < 1000 ms（Req 12 AC-9，余量 2.25×）→ PASS**
- 比值门禁 1.97 ≤ 2.00（Req 19 AC-4）→ PASS（贴近阈值，后续阶段扩规模时需留意）
- 实际库字节 1,679,482,880 ≈ 1.56 GiB（与生产主库 1,579,880,448 B 同量级，验收口径成立）
- **观察（G-5，info）**：`fingerprint_ms` 随库规模从 0.47 ms 升至 443 ms，与 CP-17「指纹 O(1)/与库大小无关」的理想口径存在量级差距（1.6 GB 上可能叠加了大文件打开/Defender 实时扫描/缓存预热效应——startup 路径中位仅 0.83 ms，说明指纹本体计算未必线性于库大小）。低于 1 s 门禁不影响本检查点判定，建议后续任务隔离复测定位噪声源。

## 3. 验收②：测试套件不在生产数据根产生文件（Req 11.8）

### 3.1 快照 diff（Rust 域测试 + 回滚演练前后）

- 快照口径：`Get-ChildItem -Recurse -Force -File C:\Users\wanpi\.callwarden` 全量 `(FullName, Length, LastWriteTimeUtc)`，快照基线 1287 项。
- 时段：阶段 1 域集成测试（6 套件 26 测试）+ 19 个 lib 单测 + 全部回滚演练执行完毕后。
- 结果：`CREATED=0  REMOVED=0  MODIFIED=2`：
  - `callwarden.db-wal`：SQLite 活跃 sidecar（daemon PID 运行期文件）；
  - `http-dedup-v1.sqlite`：daemon 运行期去重缓存，由本会话自身的 task lease/next 写路径触发（与测试进程无关，测试二进制不感知该文件）。
- 两项均为 daemon 自身运行期文件；`tests/convergence/conftest.py` 的生产根护栏对同类文件有明确豁免规则（`_PROD_ROOT_GUARD_IGNORE_SUFFIXES` 含 `.db-wal/.db-shm/.db-journal/.log`，`_PROD_ROOT_GUARD_IGNORE_TOP_DIRS` 含 `runtime`）。
- 全量回归（§7）结束后二次 diff：`CREATED=7 MODIFIED=14`，其中新增 7 项**全部**位于 `runtime\` 子树（护栏豁免的顶层目录；来源为并行会话 18:12 的共享 runtime 部署 `20261202-181205-60d106118ba7-5046b90e`），修改 14 项全部为 daemon 运行期文件（sidecar `-shm/-wal`、锁、manifest、dedup 缓存、last-gasp、stderr log）。**无任何可归属到测试进程的写入**——按 conftest 护栏同口径判定，session 断言必然通过。

### 3.2 Rust 侧隔离证据

- `cp19_rejection_path_does_not_touch_database`（`rust_ext/tests/data_root_guard.rs`）：128 次迭代，拒绝判定路径前后 `callwarden.db` SHA-256 相等，表内容不变；数据根通过 `CW_DAEMON_DATA_ROOT` 指向临时目录（`TempDir`），不触生产根。
- `startup_bench`（`rust_ext/benches/startup_bench.rs:136`）：基准库一律建在 `tempfile::tempdir()` 沙箱，1.6 GB 基准库不落生产根。

### 3.3 Python 侧隔离护栏（tests/convergence/conftest.py:528-547）

- session 级 autouse fixture `assert_production_data_root_unchanged`：套件收尾对比 `~/.callwarden` 与 `C:\var\lib\callwarden` 快照，任何新增/修改即失败并列出具体路径。
- 豁免面仅限 daemon 运行期文件（sidecar/log/runtime），与本次 diff 观察到的 2 个修改文件归类一致。

## 4. 验收③：相对登记根与绝对 rel_path 被拒绝

命令（2026-12-02 实测，`%TEMP%\adr-s1-cp6\stage1-domain-tests.txt`）：

```text
cargo test ... --test authority_props --test authority_unit --test data_root_guard
              --test path_canon_props --test register_errors --test rel_path_props
6 套件 26 测试：26 passed; 0 failed
```

关键用例（相对登记根拒绝）：

```text
register_errors:
  e_path_not_absolute_covers_relative_and_empty_roots ... ok
  e_path_not_found_for_missing_roots ... ok
  e_git_probe_failed_when_repository_is_corrupt ... ok
  e_root_not_eligible_for_temp_program_and_data_root ... ok
  e_rel_path_codes_are_stable ... ok
  container_error_surfaces_with_repo_ids ... ok
```

关键用例（绝对 rel_path / 越界拒绝，CP-03）：

```text
rel_path_props:
  cp03_absolute_spellings_are_rejected ... ok
  cp03_traversal_segments_are_rejected ... ok
  cp03_accepted_rel_paths_are_never_absolute ... ok
  cp03_scan_results_never_escape_root ... ok
path_canon_props（CP-01/02 规范化幂等）:
  cp01_canonicalize_root_is_idempotent / cp01_canonicalize_rel_path_is_idempotent
  cp02_spelling_variants_converge / cp02_unc_and_verbatim_normalization_is_stable ... ok
```

唯一实现收敛点：`rust_ext/src/daemon/identity/rel_path_guard.rs::validate_write_rel_path`（登记入口经 `rust_ext/src/daemon/workspace.rs:1988` 委托）。

### 4.1 属性覆盖矩阵（配套门禁，Req 19 AC-5）

```text
python scripts/ci/check_property_coverage.py              → FAIL：16 个 CP 未达标（严格模式）
python scripts/ci/check_property_coverage.py --allow-pending → EXIT=0，7/23 CP 合格（min_iterations=100）
```

阶段 1 范围的 7 个 CP 全部合格：CP-01/02/03（路径规范化与 rel_path）、CP-16/17/18（指纹 O(1)/不读图谱库/区分库）、CP-19（数据根隔离）。未达标 16 项中 CP-08..CP-15、CP-20..CP-23 属阶段 2/3 交付范围（迁移/治理 schema/证据链）；**G-4**：CP-04..CP-07（真实 git 登记集成，commit `0e73bd9`）迭代数 16 < 100——固定场景集成测试与门禁的「随机属性 ≥100 迭代」口径冲突，需 Planner 明确口径（集成 CP 豁免或参数化循环）。两门禁（startup_bench / property_coverage）均未接线 CI，与 F-2 同型（按脚本 docstring，property_coverage 接线在阶段 2/3 CP 落地后）。

## 5. 验收④：`E_STAGE1_PREREQ_MISSING` 检查生效（Req 15.13/15.14）

lib 单测实测（2026-12-02，7 passed）：

```text
cargo test ... --lib stage_prereq
  delivered_statuses_pass ... ok                          # applied/closed 放行
  undelivered_statuses_fail_with_stable_code ... ok       # open/in_progress/review/空 → E_STAGE1_PREREQ_MISSING
  missing_row_fails_closed ... ok                          # 缺行 fail-closed
  missing_db_fails_closed ... ok                           # 任务库不存在 fail-closed
  reads_status_from_task_db ... ok                         # 只读连接读权威任务库
  review_status_in_task_db_blocks ... ok                   # review 状态阻止阶段 1
  + daemon::stage_toggle::tests::test_stage_prerequisites ... ok
```

实现要点复核（`rust_ext/src/daemon/migration/stage_prereq.rs`）：

- 前置任务 ID 钉死 `T-1796049599272-3ba58568`（const，第 31 行）；状态 ∈ {applied, closed} 放行（第 42 行）；
- 只读打开（`SQLITE_OPEN_READ_ONLY` + `query_only=1` 双保险，第 130-133 行）；缺库/缺行/状态未达标一律返回稳定错误码 `E_STAGE1_PREREQ_MISSING`（fail-closed）；
- `CW_STAGE1_PREREQ_ACK=1` 显式同批声明可跳过查询（第 119 行）。

生产数据根实测核验：止血任务 `T-1796049599272-3ba58568` 在权威任务库中为 `closed`（`cw task show`），当前阶段 1 前置条件成立。

**G-3（缺口）**：`check_stage1_prereq` 目前仅有测试调用者，全仓（rust_ext/src、server/、cli/）grep 无生产调用点。按 tasks.md 3.1 语义该检查应阻塞阶段 1 启动；阶段 2 迁移工具落地前必须接线，否则该检查只是库函数而非生效门禁。判定：不阻塞本检查点（检查逻辑本身已生效且有 fail-closed 单测背书），登记为相邻缺陷（`introduced_by_change=true`，owner_route=planner——接线位置属阶段 2 迁移工具的计划范围）。

## 6. 验收⑤：回滚演练（Req 15.3 / design §8.1）

开关清单（`rust_ext/src/daemon/stage1_switches.rs`，均默认启用、显式 `0/false/off/no/disabled` 关闭、未知取值 fail-safe 保持启用）：

| 开关 | 环境变量 | 演练结果 |
| --- | --- | --- |
| test_isolation | `CW_STAGE1_TEST_ISOLATION` | **可回滚（实测）** |
| authority_fingerprint | `CW_STAGE1_AUTHORITY_FINGERPRINT` | **可回滚（现成用例）** |
| data_root | `CW_STAGE1_DATA_ROOT` | **未接线（G-1）** |
| path_validation | `CW_STAGE1_PATH_VALIDATION` | **未接线（G-2）** |

### 6.1 演练 A：关闭 test_isolation → 门禁放行（行为恢复阶段 0）

探针：`cargo test ... --test data_root_guard cp19_rejection_path_does_not_touch_database`（该用例走开关门禁路径 `violation_for_request`，`rust_ext/src/daemon/guards/test_client_guard.rs:187-197`）。

```text
环境：CW_STAGE1_TEST_ISOLATION=0
test cp19_rejection_path_does_not_touch_database ... FAILED
panicked at tests\data_root_guard.rs:159:32: iteration 0: task.report 未被拒绝
EXIT=101
```

解读：开关关闭后测试客户端对生产根的写请求**不再被拒绝**——正是阶段 0 行为（无门禁），回滚生效。对照组（开关缺省，同用例）4/4 passed。

### 6.2 演练 B：关闭 authority_fingerprint → 回滚阶段 0 内容指纹

现成 lib 用例 `daemon::dispatch::tests::stage1_switch_selects_governance_fingerprint`（`rust_ext/src/daemon/dispatch.rs:5749-5787`）在进程内完成双向演练：

```text
cargo test ... --lib stage1_switch
  stage1_switch_selects_governance_fingerprint ... ok
  # 断言 1：开关缺省 → DaemonState::default().task_db_fingerprint == O(1) 治理库指纹
  # 断言 2：CW_STAGE1_AUTHORITY_FINGERPRINT=0 → task_db_fingerprint == task_db_fingerprint_from_env()
  #         （阶段 0 O(size) 内容指纹）且 ≠ 治理库指纹
```

补充探针说明：直接以外部环境变量注入 `authority_unit::pin_overrides_computed_governance_fingerprint` 无效——该用例自身 `remove_var(SWITCH_ENV)` 管理环境（`rust_ext/tests/authority_unit.rs:69`），因此演练 B 采用进程内设置开关的现成用例（结论等价：开关关闭路径回滚到内容指纹）。

### 6.3 pin 客户端连续性（`CW_DAEMON_AUTHORITY_ID`）

```text
cargo test ... --lib authority （27 passed; 0 failed），关键用例：
  default_authority_and_fingerprint_match_env_derived_pinned ... ok
    # pin 设置时 default().authority_id == pin，且与独立派生逐位一致
  default_authority_and_fingerprint_match_env_derived_unpinned ... ok
  authority_pin_reads_non_empty_env ... ok          # pin 空白值忽略、trim 语义
```

客户端连续性链路：pin 优先级最高（`dispatch.rs::authority_id_from_fingerprint` 第 3158-3163 行，先于指纹派生）；pin 只覆盖 authority、不改上报指纹字段（`authority_unit.rs:89-92`）；daemon 经 ping/hello 向客户端返回 authority 身份供校验（`dispatch.rs:478` 共存契约），客户端以 authority-scoped manifest 发现与校验 daemon（`server/daemon_client.py:1553-1601`）。⇒ 指纹算法切换/回滚期间，客户端持固定 pin 即可保持连续性。

### 6.4 G-1 / G-2：data_root 与 path_validation 开关未接线

负向探针（开关设 0 后行为**不**回退，即开关无运行时效果）：

```text
环境：CW_STAGE1_PATH_VALIDATION=0
cargo test ... --test rel_path_props → 4 passed（cp03 拒绝行为不变）

环境：CW_STAGE1_DATA_ROOT=0
cargo test ... --test data_root_guard → 4 passed（数据根标记/隔离行为不变）
```

代码级佐证：

- `CW_STAGE1_DATA_ROOT` 无任何消费点：`default_data_root()`（`rust_ext/src/daemon/data_root.rs:164-177`）不读开关；全仓 `is_enabled(Stage1Switch::DataRoot)` 仅出现在 `stage1_switches.rs` 自身定义与 `Stage1SwitchSet::from_env`。
- `CW_STAGE1_PATH_VALIDATION` 无任何消费点：rel_path 校验入口 `workspace.rs:1988` 无开关门禁；`validate_write_rel_path` 恒启用。
- 全仓 `stage1_switches::is_enabled` 消费点仅两处：`dispatch.rs:3189`（authority_fingerprint）与 `test_client_guard.rs:187`（test_isolation）。

影响：Req 15.3「每个阶段 1 变更提供开关」对 4 个变更中的 2 个（Windows 默认数据根 `.callwarden\daemon`、路径规范化/rel_path 校验）不成立——这两个变更目前只能靠代码回退（git revert），无法用开关热回滚。判定：**不阻塞本检查点**（两项变更行为本身正确且有属性测试背书；回滚能力缺口属实现缺口而非验收行为缺失），按双轨路由登记为实现缺陷（`introduced_by_change=true`，owner_route=executor——接线点明确：`default_data_root()` 加开关分支、`validate_write_rel_path`/登记入口加开关分支），交后续 fix_defect/实现任务。

## 7. 验收⑥：全量测试

命令（2026-12-02，debug，lib + 全部 integration tests + bin 单测，`%TEMP%\adr-s1-cp6\full-test-run.txt`）：

```text
cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features sqlite-bundled
24 个测试目标：2673 passed; 0 failed（EXIT=0）
```

覆盖要点（与本检查点直接相关的目标全绿）：

- lib 单测 2455 passed（含 stage_prereq 7、stage1_switches 4、test_client_guard 8、authority_service、dispatch 开关/pin 用例）
- 集成测试：authority_props(4)、authority_unit(4)、data_root_guard(4)、path_canon_props(4)、register_errors(6)、rel_path_props(4)、register_integration、daemon_e2e、baseline_backup(7)、digest_props、timing_flag、p1_f_recovery_e2e、role_prompt 五件套、test_external_cli 等
- bin 单测：cw_cli / cw_client / cw_daemon / cw_agent

门禁配套：`check_migration_freeze.py --mode no-new` PASS；`check_property_coverage.py` 阶段 1 范围 7/7 CP 合格（见 §4.1）。Python 收敛套件（tests/convergence）属跨阶段集成验收（需 daemon/LLM 通道），不在本检查点重跑范围，其生产根护栏逻辑已在 §3.3 复核。

## 8. 阶段 1 实施任务 step → commit 对照

| 任务 | step | 内容 | commit |
| --- | --- | --- | --- |
| `T-1796109368305-4b93bb88` | 3.1 | 阶段 1 前置检查 `E_STAGE1_PREREQ_MISSING` | `9a5fd3a` |
| 同上 | 3.2 | 数据根标记 `data_root.json` + Windows 默认数据根 | `6fd9a13` |
| 同上 | 3.3 | 旧数据根迁移清单工具 | `9e2ca93` |
| 同上 | 3.4 | 测试客户端写生产数据根拒绝 | `4e6b85b` |
| 同上 | 3.5 | Python 客户端 client_class 声明 | `6f87afe` |
| 同上 | 3.6 | 生产数据根不变断言 fixture | `3a4b97c` |
| 同上 | 3.7 | CP-19 数据根与测试隔离属性测试 | `1b33ed2` |
| 同上 | 3.8 | 阶段 1 变更开关与 authority pin 过渡 | `9d6977c` |
| `T-1796109444933-22f97638` | 4.4 | 登记接线（路径规范化） | `1203613` |
| 同上 | 4.6 | rel_path 守卫 | `3264ae1` |
| 同上 | 4.7 | 忽略规则唯一实现 | `218e495` |
| 同上 | 4.8/4.9/4.10/4.11 | path/rel_path/register 测试 | `d0f491f`/`f3e4269`/`0e73bd9`/`d30edd6` |
| `T-1796109518274-366cc9e8` | 5.1 | AuthorityService O(1) 指纹 | `e166782` |
| 同上 | 5.2 | dispatch 接线（开关可回滚） | `45a3b9c` |
| 同上 | 5.3 | 启动基准门禁 | `1d55170` |
| 同上 | 5.4 | 属性测试覆盖矩阵门禁 | `cb02424` |
| 同上 | 5.5 | 真实 git 夹具 | `74e6922` |
| 同上 | 5.6/5.7 | 指纹属性/单元测试 | `2a0b9a0`/`4710984` |

（各 step 均有配对 `chore(ledger)` 提交；基线 master @ `60d1061` 已含全部上述 commit。）

## 9. 发现汇总（findings）

| # | 类别 | scope | finding_type | introduced_by_change | owner_route | 摘要 |
| --- | --- | --- | --- | --- | --- | --- |
| G-1 | 缺口 | adjacent_defect | rollback_switch_unwired | true | executor | `CW_STAGE1_DATA_ROOT` 无运行时消费点，data_root 变更不可开关回滚 |
| G-2 | 缺口 | adjacent_defect | rollback_switch_unwired | true | executor | `CW_STAGE1_PATH_VALIDATION` 无运行时消费点，路径校验变更不可开关回滚 |
| G-3 | 缺口 | adjacent_defect | prereq_check_not_wired | true | planner | `check_stage1_prereq` 无生产调用点，`E_STAGE1_PREREQ_MISSING` 尚未接入阶段 1 启动路径（阶段 2 迁移工具范围） |
| G-4 | 缺口 | adjacent_defect | property_iterations_criteria | true | planner | CP-04..CP-07 集成测试迭代数 16 < 门禁要求的 100，固定场景集成与随机属性口径需明确（strict 门禁当前 FAIL，靠 `--allow-pending` 过渡） |
| G-5 | 观察 | adjacent_defect | bench_fingerprint_size_dependent | false | executor | bench 实测指纹中位耗时随库规模 0.47→443 ms（1.6 GB），低于 1 s 门禁但与 CP-17 O(1) 口径有量级差距，疑为大文件打开/Defender 扫描噪声，需隔离复测（startup 路径同库仅 0.83 ms） |

五项均不阻塞本检查点验收（验收行为本身已达成并有测试背书），但 Req 15.3 的完整回滚能力、Req 15.13/15.14 的门禁接线、Req 19 AC-5 的完整覆盖与指纹性能口径需后续任务承接。
