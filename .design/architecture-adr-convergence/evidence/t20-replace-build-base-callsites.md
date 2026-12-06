# 任务 20.2 证据：db/db_base.py Rust 调用点替换

- 任务：`T-1796110768178-3a8e23cc`（PyO3 替代与 Python 薄客户端收敛）
- Step：`S-1796110768207-3c3cff68`（20.2）
- 日期：2026-12-06
- 执行身份：trae-executor（租约 L-0d6bed618864e473，fencing 1）

## 1. 范围与依据

- tasks.md 20.2：替换 db/db_build.py、db/db_base.py、db/rust_parser_facade.py 调用点；
  本步骤只做 RPC 语义对齐与调用点替换，不改变 RPC 行为。
- ADR-003：Python 薄客户端不得 import callwarden_core、不得打开 Call Warden 数据库文件；
  生产查询/写路径权威在 Rust daemon。
- 20.1 登记（pyo3-callsite-inventory.md §7）：db_base.py 的 4 处 exists 调用点
  （`_get_graph_store`、`_init_schema`×2、`_get_current_version`）在本步替换；
  db_build.py（12 处 missing）与 rust_parser_facade.py（13 处 missing）按 20.1 登记保留，
  待 D-INV-01/02/03 RPC 就位后另行处理。

## 2. 代码变更（db/db_base.py，单文件）

| 方法 | 变更 | 理由 |
| ---- | ---- | ---- |
| `_get_graph_store` | 方法体改为恒定 `return None`；删除 rollback 检查、callwarden_core.GraphStore 导入、快照加载与后台构建线程启动 | 生产查询走 daemon `query.*` RPC；调用方（analyzers/call_chain.py、db_query.py、db_impact.py）全部已实现 None → SQL 降级语义，恒定 None 即选择 SQL 路径 |
| `_init_schema` | 删除 `storage_initialize_or_migrate` Rust 短路块与 `sqlite_migrate_schema` 调用块；删除 `CW_USE_RUST_STORAGE` / `is_feature_rolled_back("rust_storage_service")` 分支；compat 校验（`_ensure_compat_columns`）与辅助 schema 幂等补齐（toolchain/jobs/clone_groups/role_worker/pki/write_governance/rationale/session_fts）保留在 Python 迁移路径中无条件执行 | 纯 Python 迁移路径原样保留（schema_version 表 → 版本比较 → 新库建表 / 旧库 `_migrate_schema`），本地 CodeGraphDB（测试）功能不变；daemon 生产路径 schema 权威在 Rust daemon 侧，互不影响 |
| `_get_current_version` | 删除 `sqlite_query_version`（callwarden_core）Rust 短路，直接走 `SELECT MAX(version) FROM schema_version` | SQL 降级路径成为唯一路径 |
| `_connect` 中 `PRAGMA foreign_keys` | **未改动**：保留 `CW_USE_RUST_STORAGE` 环境变量开关（默认 ON） | 该开关是行为保留的环境语义（显式关闭时保留历史 bulk-build 优化），非 callwarden_core 调用点；改动会破坏依赖 FK=OFF 的测试路径，超出 20.2 最小变更 |

- 死代码处理：`_load_full_graph_store`、`_sweep_stale_snapshot_tmp`、`_graph_store_status`、
  `_wait_for_calls_ready`、`_write_snapshot_stamp`、`_snapshot_is_fresh`、
  `_read_snapshot_generation` 成为不可达辅助方法，但均不 import callwarden_core，
  保留至 20.6 随 db/ 包一并删除；`_invalidate_graph_store` 仍被 db_build.py/db_gc.py
  调用，保留原实现（仅标 dirty，无副作用）。
- 变更后 db_base.py 中 callwarden_core 实际导入/调用为 **0**（残余匹配仅为注释/docstring）。

## 3. 验证

1. 编译与导入：`python -m py_compile db/db_base.py` 通过；
   `from callwarden.db import CodeGraphDB` 导入成功。
2. 冒烟（`.design/architecture-adr-convergence/evidence/t202_smoke.py`，PASS）：
   - 临时库初始化后 schema 版本 == SCHEMA_VERSION（纯 Python 迁移路径生效）；
   - `_get_graph_store()` 恒定返回 None；
   - 空库 `search_symbols()` 走 SQL 降级返回空列表无异常；
   - 辅助 schema（role_workers 表）与 compat 列（workspaces.runtime_policy）存在。
3. 测试子集（`t202_pytest_subset.txt`）：test_audit_chain.py + test_multi_llm_contract_p4_lease.py
   + test_db_risk.py + test_p0_4_rollback_config.py —— **109 passed, 0 failed**。
4. 预期失败确认（`t202_expected_fail.txt`）：test_graphstore_staged_loading.py +
   test_b_p7b_integration.py 共 **5 failed**，失败原因全部为
   `AssertionError: unexpectedly None`（断言 GraphStore 应加载）或后台 full graph
   线程未启动（`full_started.wait` 超时）——与 `_get_graph_store` 恒定 None 的预期
   完全一致，无其他失败模式。该 5 项归入 20.8 测试迁移（callwarden_core 测试随
   Python 本地路径一并处理），不构成本步回归。

## 4. 边界与未决

- db_build.py / rust_parser_facade.py 调用点未替换（20.1 登记保留，见 §1）。
- `CW_USE_RUST_STORAGE` 环境变量仍被 `_connect` 的 foreign_keys 开关读取（行为保留）。
- rollback_config 中 `rust_graph_query` / `rust_storage_service` /
  `sqlite_query_schema_version` / `sqlite_schema_migration` 四个 feature 的 flag
  从此对 db_base.py 不再产生分支效果（调用点已删除，无回滚语义可降级）；
  flag 本身存于 callwarden.db，本步未写。
