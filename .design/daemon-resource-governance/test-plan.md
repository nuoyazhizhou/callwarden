# daemon 资源治理面 — 执行选集映射（test-plan）

- **feature**: daemon-resource-governance
- **阶段**: Phase 4（本文件由 tester 纪有据在 Phase 4 自建；此前不存在 test-plan.md）
- **冻结输入**: ac-map.md（21 条 AC）+ symbol-anchor.md + 代码基线 d028e60
- **证据 worktree**: C:/git_work/callwarden-wt-tester（独立 worktree + 独立 CARGO_TARGET_DIR，HEAD=d028e60bb94d3aaaf960b7976f3bab955a52f58b，零漂移）
- **生成方式**: 本文件由脚本（tools/gen_test_plan.py）从 runs/*.summary.json + ac-judgments.json 汇总生成（nodeid 不手写）

## 执行选集映射（21 条 AC）

| AC | REQ | 判定方式 | nodeid（required） | collected/required | rc | 判定 |
|---|---|---|---|---|---|---|
| AC-RG-01-1 | REQ-RG-01 | 自动化（lib/bin 精确选集） | `bin::resources_assembly_tests::ac_rg_01_1_assembly_writes_tier1_resources_to_daemon_toml` | 1/1 | 0 | PASS |
| AC-RG-01-2 | REQ-RG-01 | 自动化（lib/bin 精确选集） | `lib::daemon::resources::tests::ac_rg_01_2_explicit_overrides_mapping`<br>`bin::resources_assembly_tests::ac_rg_01_2_explicit_1g_preserved_and_effective` | 2/2 | 0 | PASS |
| AC-RG-01-3 | REQ-RG-01 | 自动化（lib/bin 精确选集） | `lib::daemon::resources::tests::ac_rg_01_3_corrupt_toml_falls_back_to_default`<br>`lib::daemon::resources::tests::single_invalid_key_falls_back_per_key` | 2/2 | 0 | PASS |
| AC-RG-01-4 | REQ-RG-01 | 自动化（lib/bin 精确选集） | `lib::daemon::resources::tests::apply_profile_detect_failure_takes_tier1`<br>`lib::daemon::resources::tests::detect_host_profile_smoke_current_platform` | 2/2 | 0 | PASS |
| AC-RG-01-5 | REQ-RG-01 | 自动化（lib/bin 精确选集） | `bin::resources_assembly_tests::ac_rg_01_5_second_start_skips_rewrite` | 1/1 | 0 | PASS |
| AC-RG-02-1 | REQ-RG-02 | 自动化（lib/bin 精确选集） | `lib::snapshot::tests::ac_rg_02_1_evict_idle_short_timeout`<br>`bin::resource_tick_tests::ac_rg_02_1_idle_eviction_shrinks_cache_with_log` | 2/2 | 0 | PASS |
| AC-RG-02-2 | REQ-RG-02 | 自动化（lib/bin 精确选集） | `lib::daemon::snapshot_state::tests::test_query_symbol_self_heals_after_eviction` | 1/1 | 0 | PASS |
| AC-RG-02-3 | REQ-RG-02 | 自动化（lib/bin 精确选集） | `lib::snapshot::tests::ac_rg_02_3_eviction_by_access_order_not_insertion` | 1/1 | 0 | PASS |
| AC-RG-02-4 | REQ-RG-02 | 自动化（lib/bin 精确选集） | `bin::resource_tick_tests::ac_rg_02_4_budget_eviction_oldest_first_until_under_budget` | 1/1 | 0 | PASS |
| AC-RG-02-5 | REQ-RG-02 | 自动化（lib/bin 精确选集） | `lib::snapshot::tests::ac_rg_02_5_guard_survives_evict` | 1/1 | 0 | PASS |
| AC-RG-02-6 | REQ-RG-02 | 自动化（lib/bin 精确选集） | `lib::daemon::snapshot_state::tests::test_cold_load_concurrent_single_flight` | 1/1 | 0 | PASS |
| AC-RG-03-1 | REQ-RG-03 | 自动化（lib/bin 精确选集） | `bin::startup_recover_tests::ac_rg_03_1_zero_pending_workspace_no_snapshot_build`<br>`bin::startup_recover_tests::ac_rg_03_1b_empty_staging_log_zero_pending`<br>`bin::startup_recover_tests::ac_rg_03_1c_pending_without_publisher_deferred_no_build` | 3/3 | 0 | PASS |
| AC-RG-03-2 | REQ-RG-03 | 自动化（lib/bin 精确选集） | `bin::startup_recover_tests::classify_startup_recover_states_and_priority`<br>`bin::startup_recover_tests::startup_recover_log_line_formats`<br>`bin::startup_recover_tests::ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt` | 3/3 | 0 | PASS |
| AC-RG-04-1 | REQ-RG-04 | 自动化（lib/bin 精确选集） | `lib::daemon::resources::tests::build_thread_priority_low_is_thread_scoped_and_below_normal` | 1/1 | 0 | PASS |
| AC-RG-04-2 | REQ-RG-04 | 自动化（lib/bin 精确选集） | `lib::daemon::resources::tests::build_thread_priority_low_never_panics_and_returns_bool` | 1/1 | 0 | PASS |
| AC-RG-05-1 | REQ-RG-05 | 自动化（lib/bin 精确选集） | `lib::daemon::fs_handlers::tests::test_async_gate_closed_rejects_build_with_memory_pressure_code` | 1/1 | 0 | PASS |
| AC-RG-05-2 | REQ-RG-05 | 自动化（lib/bin 精确选集） | `lib::daemon::resources::tests::governor_action_derives_three_flags`<br>`lib::daemon::fs_handlers::tests::pressure_reduced_worker_count_for_direct_values`<br>`bin::resource_tick_tests::pressure_tick_enters_and_exits_with_gate_and_override` | 3/3 | 0 | PASS |
| AC-RG-05-3 | REQ-RG-05 | 自动化（lib/bin 精确选集） | `lib::daemon::resources::tests::governor_hysteresis_sequence`<br>`bin::resource_tick_tests::pressure_tick_enters_and_exits_with_gate_and_override` | 2/2 | 0 | PASS |
| AC-RG-05-4 | REQ-RG-05 | 自动化（lib/bin 精确选集） | `lib::daemon::snapshot_state::tests::test_handle_health_exposes_resources_section_four_fields` | 1/1 | 0 | PASS |
| AC-RG-05-5 | REQ-RG-05 | 自动化（lib/bin 精确选集） | `lib::daemon::resources::tests::current_rss_bytes_never_panics_on_current_platform`<br>`lib::daemon::resources::tests::current_rss_bytes_reads_nonzero_on_windows` | 2/2 | 0 | PASS |
| AC-RG-03-3 | REQ-RG-03 | 人工审阅（文档 audit） | 不适用（无 nodeid） | — | — | PASS |

## 选集原则

- 三源反查：ac-map 断言文本 → symbol-anchor 符号 → 测试文件实际 nodeid（`cargo test -- --list` 索引，脚本生成）
- 每条 AC 取最小充分集：断言文本逐句对应 nodeid 断言；一条 AC 覆盖不到的半句（如「进行中 build 不受影响」）如实记 coverage_gaps，不硬凑
- 精确选集（--exact）：collected 必须等于 required 数（六条件第 6 条），杜绝「跑一小撮声称全绿」
- AC-RG-03-3 为 ac-map 冻结的文档审阅类，走人工审阅流程（判据与实读记录见 AC-RG-03-3.md）

## 汇总

- 自动化 20 条：全部 rc=0、collected==required、passed==required、六条件全 PASS
- 人工审阅 1 条（AC-RG-03-3）：PASS（判据 1/2/3 成立，行号漂移已记录不推翻结论）
- 合计 21/21 PASS，0 FAIL / 0 BLOCKED / 0 N/A（RG-03-3 的六条件 N/A 属文档审阅类预期，判定本身为 PASS）

## 覆盖缺口登记（不阻断判定，需后续排期）

| AC | 缺口 | 性质 |
|---|---|---|
| AC-RG-01-3 / 01-4 | 「日志 WARN」半句无自动化断言（eprintln 直出，libtest 不捕获 stderr）；容错行为本身已断言 | 断言面缺口 |
| AC-RG-04-1 | Unix 侧 nice>0 在 Windows 不可执行（#[cfg(windows)] 门控），属未测非测了没过；需 Linux/CI | 平台覆盖缺口 |
| AC-RG-04-2 | 「build 不受影响」为类型/契约层证据，无注入式端到端用例；失败分支当前平台不可注入 | 结构性论证 |
| AC-RG-05-1 | 「进行中 build 不受影响」缺并发对撞用例（gate 在 begin 前检查已间接保证）；触发条件「RSS 连续超软限」的因果链由 05-2/05-3 联立覆盖 | GAP-RG05-1 |
| AC-RG-05-4 | 断言字段存在+类型（契约层），未断言取值随压力联动（联动由 05-2/05-3 覆盖） | 断言面缺口 |
| AC-RG-05-5 | Linux /proc 分支在 Windows 不可执行，属未测；需 Linux/CI 矩阵 | 平台覆盖缺口 |

## 工具与复现

- 执行器：`evidence/tools/ac_runner.py`（list/run 两模式；精确选集；libtest 输出解析生成 junit + summary）
- 渲染器：`evidence/tools/render_evidence.py`（八段证据渲染；nodeid 表/统计/命令全部来自 summary JSON）
- 批量驱动：`evidence/tools/run_all.sh`（20 条自动化 AC）
- 漂移核验：`evidence/tools/verify_revision.py` → `revision.json`（worktree 干净、HEAD 一致、feature 文件零漂移）
- 批量重跑日志：`evidence/runs/resume-all.log`、`evidence/runs/rerun-02-1.log`
