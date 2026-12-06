# 20.6-C2 证据：server/ 残余清零——DaemonClient 死方法群 + 进程内 JobExecutor 链 + tools_* 死 compat handler

任务：T-1796110768178-3a8e23cc（架构 ADR 收敛 20.6）
日期：2026-12-06
前置：C1（commit 5802192，cli local/auto 分支删除 + daemon 单轨 fail-closed）

## 删除内容与死亡链依据

### 1. DaemonClient 死方法群（server/daemon_client.py 原 1216-1368）

7 个方法：diff_symbol / diff_signature / diff_callers / diff_callees /
compare_snapshots / count_symbols_in_scope / start_snapshot_diff。

死亡链：20.4 移除 PySnapshotCache 导入后，SnapshotManagerService._cache 恒为
None → `rust_available` 恒 False → 上述方法全部不可达（唯一入口
`DaemonClient._svc.rust_available` 判空后直接抛 unsupported）。
生产侧全仓 Grep 确认无其他调用方。

### 2. 进程内 JobExecutor 链（3 文件物理删除）

- server/job_executor.py（425 行）：依赖 db/db_jobs SQL 状态机
- server/job_handlers.py（332 行）：snapshot_diff_handler（走 Rust cache）+
  semgrep_scan_handler / clone_detect_handler / vector_embed_handler（依赖 db
  Mixin，无生产调用方）
- server/job_executor_singleton.py：单例入口

死亡链：start_snapshot_diff（唯一生产调用链）→ job_executor_singleton →
JobExecutor → job_handlers。job 状态 SQL 的 Rust 权威
（mcp.job_executor.start / job_executor_handlers.rs / job_runner.rs）保留，
acceptance tests（test_storage_recovery、test_external_deps、test_jobs_async、
external/jobs harness）走 RPC 不受影响。

### 3. tools_* 死 compat handler（6 文件）

tools_collab.py / tools_semantic.py / tools_security.py / tools_summary.py /
tools_task.py / tools_dependency_graph.py：

- 删除 _bind_readonly_db、_h_* handler、_XXX_COMPAT_SCOPE、
  `if _XXX_READ_ONLY_METHODS:` 注册块、`from server.compat_registry import`
  旧 import；
- 保留空常量 `_XXX_READ_ONLY_METHODS: Dict[str, Any] = {}`（tests 断言
  == {}；P0-COMPAT-v3 起白名单已清空，handler 从不注册）；
- tools_collab.py 另删 _collab_direct_read（legacy 直查 SQLite 路径）与
  `_h_gate_decision`，docstring 更新为退役说明。

### 4. 测试同步（删生产代码必须同步改受影响测试）

- 物理删除 4 个 phase7 测试文件（全部测进程内 JobExecutor，功能已下沉
  Rust daemon mcp.job_executor.start）：test_phase7_job_executor.py /
  test_phase7_vector_embed.py / test_phase7_semgrep_scan.py /
  test_phase7_job_result.py
- test_phase4_compare_snapshots.py：删除 TestDaemonClientCompareSnapshots +
  TestSnapshotDiffHandler（死方法/死 handler 的锁定测试）；保留
  PySnapshotCache 直测类
- test_legacy_write_jobs_baseline.py：TestJobExecutorRecovery →
  TestJobExecutorRetirement（3 个退役断言）；semgrep handler 测试 → 退役断言
- test_srv_011.py：3 个测试改写为退役断言（三文件不存在 +
  daemon_client 不再引用 job_executor + Rust 权威归属）
- test_phase4_mcp_diff_expose.py：断言 daemon_client.py **不再含**
  diff_callers/diff_callees/compare_snapshots 方法定义
- test_phase4_daemon_client.py：docstring 移除已删方法提及
- test_mcp_compat_tools_{security,semantic,summary}_http_rpc.py：旧策略
  「handler 保留供追溯」→ 反转为「handler 已随本地模式退役删除」断言
- test_srv_019.py + audit_server_authority_residue.py +
  server_authority_residue_audit.json：job_executor.py 物理删除后按审计
  脚本自身政策（「文件被物理删除时条目随之移除」）从 retired 白名单移除，
  13 → 12

## 验证

| 集合 | 结果 |
| --- | --- |
| mcp_compat_{security,semantic,summary,task,query}_http_rpc + m2_client_purity + srv_011 + legacy_write_jobs + phase4_{compare_snapshots,daemon_client,mcp_diff_expose} | 230 tests，0 failed，0 error，8 skipped |
| http_capability_registry + http_combined_worker_cutover + build_read_rpc_http + git_read_rpc_http + mcp_get_artifact_freshness_http_rpc | 125 tests，0 failed，0 error |
| test_srv_019 | 全绿（12 retired 断言） |
| HEAD(a06fb81) worktree 基线：test_phase1_behavioral_diff + test_phase4_multi_workspace + test_phase4_diff | 13 failed（CallChainDown 4 / TopologicalOrder 1 / DetectCycles 1 / QueryStats 2 / multi_workspace 5），与工作树失败**完全同名** → 既有失败（20.4 起 _cache 恒 None 所致），与 C2 无关 |

py_compile：全部改动文件通过。
全仓 Grep：无残留 `job_executor` / `job_handlers` 生产 import；
`_bind_readonly_db` / `_h_*` / `CompatCallContext` / `SCOPE_WORKSPACE` /
`register_compat_routes` 在 6 个 tools 文件代码行中清零。

## 遗留

- get_db 链（_mcp_common.get_db + 5 处 re-export + tests patch 断言）与 db/
  包删除联动 → C4 同 commit 处理。
- t20_*.py 证据脚本随 20.6 闭环提交。
