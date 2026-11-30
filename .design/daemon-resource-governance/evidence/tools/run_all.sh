#!/usr/bin/env bash
# AC 批量取证驱动（daemon-resource-governance Phase 4）
#
# 用法：
#   bash run_all.sh                 # 跑全部 20 条自动化 AC（AC-RG-03-3 为文档审阅类，无 nodeid）
#   bash run_all.sh AC-RG-05-2 ...  # 只跑指定 AC
#
# 前置：lib / bin 测试二进制已编译，nodeid 索引已生成（见本目录 00-prepare.sh）
set -u

EVID="C:/git_work/callwarden/.design/daemon-resource-governance/evidence"
WT="C:/git_work/callwarden-wt-tester"
REV="$(git -C "$WT" rev-parse HEAD)"
LIB="$EVID/nodeid-index-lib.txt"
BIN="$EVID/nodeid-index-bin.txt"
RUNNER="python $EVID/tools/ac_runner.py"

run_ac() {
  local ac="$1"; shift
  echo "=== $ac ==="
  $RUNNER run --ac "$ac" --rev "$REV" \
    --index-lib "$LIB" --index-bin "$BIN" \
    --outdir "$EVID" --logdir "$EVID/runs" "$@"
  echo "--- exit=$? ---"
}

want() { [ $# -eq 0 ] && return 0; for a in "$@"; do [ "$a" = "$CUR" ] && return 0; done; return 1; }

CUR="AC-RG-01-1"; want "$@" && run_ac "$CUR" \
  --suffix-bin ac_rg_01_1_assembly_writes_tier1_resources_to_daemon_toml
CUR="AC-RG-01-2"; want "$@" && run_ac "$CUR" \
  --suffix-lib ac_rg_01_2_explicit_overrides_mapping \
  --suffix-bin ac_rg_01_2_explicit_1g_preserved_and_effective
CUR="AC-RG-01-3"; want "$@" && run_ac "$CUR" \
  --suffix-lib ac_rg_01_3_corrupt_toml_falls_back_to_default \
  --suffix-lib single_invalid_key_falls_back_per_key
CUR="AC-RG-01-4"; want "$@" && run_ac "$CUR" \
  --suffix-lib apply_profile_detect_failure_takes_tier1 \
  --suffix-lib detect_host_profile_smoke_current_platform
CUR="AC-RG-01-5"; want "$@" && run_ac "$CUR" \
  --suffix-bin ac_rg_01_5_second_start_skips_rewrite

CUR="AC-RG-02-1"; want "$@" && run_ac "$CUR" \
  --suffix-lib ac_rg_02_1_evict_idle_short_timeout \
  --suffix-bin ac_rg_02_1_idle_eviction_shrinks_cache_with_log
CUR="AC-RG-02-2"; want "$@" && run_ac "$CUR" \
  --suffix-lib test_query_symbol_self_heals_after_eviction
CUR="AC-RG-02-3"; want "$@" && run_ac "$CUR" \
  --suffix-lib ac_rg_02_3_eviction_by_access_order_not_insertion
CUR="AC-RG-02-4"; want "$@" && run_ac "$CUR" \
  --suffix-bin ac_rg_02_4_budget_eviction_oldest_first_until_under_budget
CUR="AC-RG-02-5"; want "$@" && run_ac "$CUR" \
  --suffix-lib ac_rg_02_5_guard_survives_evict
CUR="AC-RG-02-6"; want "$@" && run_ac "$CUR" \
  --suffix-lib test_cold_load_concurrent_single_flight

CUR="AC-RG-03-1"; want "$@" && run_ac "$CUR" \
  --suffix-bin ac_rg_03_1_zero_pending_workspace_no_snapshot_build \
  --suffix-bin ac_rg_03_1b_empty_staging_log_zero_pending \
  --suffix-bin ac_rg_03_1c_pending_without_publisher_deferred_no_build
CUR="AC-RG-03-2"; want "$@" && run_ac "$CUR" \
  --suffix-bin classify_startup_recover_states_and_priority \
  --suffix-bin startup_recover_log_line_formats \
  --suffix-bin ac_rg_03_2_cache_prepopulated_is_reused_not_rebuilt

CUR="AC-RG-04-1"; want "$@" && run_ac "$CUR" \
  --suffix-lib build_thread_priority_low_is_thread_scoped_and_below_normal
CUR="AC-RG-04-2"; want "$@" && run_ac "$CUR" \
  --suffix-lib build_thread_priority_low_never_panics_and_returns_bool

CUR="AC-RG-05-1"; want "$@" && run_ac "$CUR" \
  --suffix-lib test_async_gate_closed_rejects_build_with_memory_pressure_code
CUR="AC-RG-05-2"; want "$@" && run_ac "$CUR" \
  --suffix-lib governor_action_derives_three_flags \
  --suffix-lib pressure_reduced_worker_count_for_direct_values \
  --suffix-bin pressure_tick_enters_and_exits_with_gate_and_override
CUR="AC-RG-05-3"; want "$@" && run_ac "$CUR" \
  --suffix-lib governor_hysteresis_sequence \
  --suffix-bin pressure_tick_enters_and_exits_with_gate_and_override
CUR="AC-RG-05-4"; want "$@" && run_ac "$CUR" \
  --suffix-lib test_handle_health_exposes_resources_section_four_fields
CUR="AC-RG-05-5"; want "$@" && run_ac "$CUR" \
  --suffix-lib current_rss_bytes_never_panics_on_current_platform \
  --suffix-lib current_rss_bytes_reads_nonzero_on_windows
