# 20.8 证据：迁移引用 callwarden_core 的测试

- 任务：T-1796110768178-3a8e23cc（阶段 4 / 20.8）
- 步骤：S-1796110768207-3c427894
- 执行者：trae-executor / inst-1793414579172-exec / sess-1793414579172 / DeepSeek-V4.1-Flash
- 日期：2026-12-06
- 需求：REQ-ADR-2.6、2.8（`tasks.md` 20.8，依赖 20.6）

## 一、分类口径（tasks.md 三类）

| 类别 | 判定条件 | 处理 |
| --- | --- | --- |
| 迁到 Rust 单元测试 | 被测核心算法仍在 Rust（clone_detection/impact/metrics/canonicalize/graph） | 核心模块的 `#[cfg(test)]` 单元测试已存在且保留（20.7 仅删 Python 绑定）；Python 侧对照测试随 Python 实现退役删除 |
| 改为调用 daemon | 测试主体是 daemon/CLI 行为，`callwarden_core` 仅用于构造 fixture | 删除依赖 Rust 的断言片段，保留 daemon e2e 主体（`test_process_level_e2e_recovery.py`） |
| 随功能删除 | 直接调用 PyO3 API，或对照的 Python 实现已在 19/20 阶段删除 | 整文件删除 |

## 二、变更内容

### 1. 删除（93 个文件）

| 组 | 代表文件 | 数量 |
| --- | --- | --- |
| Rust/Python 差分与行为对齐 | `test_phase1..6_*_diff.py`、`test_phase*_behavioral_diff.py`、`test_c3/c4/c5_*diff` | 33 |
| PyO3 解析/图 API | `test_p29_rust_parse.py`、`test_p30_streaming.py`、`test_p31_multi_lang.py`、`test_p32_typedef.py`、`test_l9_rust_multilang.py`、`test_b_graph_store.py`、`test_graphstore_*.py`、`test_f11_rust_build_graph.py`、`test_rust_python_alignment.py`、`test_rust_storage_service.py`、`parser_contract/*` | 20 |
| 旧打包/发布物断言（断言 bundle 必须含 `.pyd`） | `test_release_bundle_inspector.py`、`test_p0_3_cross_platform_package.py`、`test_p0_3_release_packaging.py` | 3 |
| 基准/探测脚本 | `_bench_*`、`_perf_p29_rust_vs_python.py`、`_discover_alignment_diffs.py`、`_p31_validate_realworld.py`、`bench_phase2_6_3_register.py` | 9 |
| 其余 PyO3 直连（phase4/5/6 查询、快照、watcher、health、refresh 回归等） | — | 28 |

### 2. 保留并改造（6 个文件）

| 文件 | 改造 |
| --- | --- |
| `tests/test_process_level_e2e_recovery.py` | 删除 `from callwarden_core import staging_log_*` 与 `test_durable_log_crash_recovery_flow`（staging log 已下沉 daemon 内部）；保留 daemon 进程级崩溃恢复 e2e |
| `tests/test_migration_manifest.py` | 删除 `test_rust_parser_facade_is_production_entry`（facade 不再是生产入口）、`test_manifest_other_rust_modules_exist`（含已删 `hash_diff.rs`）、PyO3 API/pyclass 注册一致性 2 个用例、`migration_manifest` emoji 导入用例；保留 manifest 文档结构/入口存在性检查（21.3 更新 manifest 后继续生效） |
| `tests/test_p1_f_frozen_strict_mode.py` | 删除 `test_spec_collects_callwarden_core`（spec 不再收集扩展），类文档同步更新 |
| `tests/test_mcp_server_full.py` | 移除 `get_db` 导入（20.6 已删）与 3 个 `_db_instance` 单例用例；`reset_mcp_db_singleton` fixture 在单例不存在时退化为空操作；两处 `patch(...get_db)` 改为 `_no_local_get_db(tools_workspace)` |
| `tests/acceptance/cli/cli_acceptance_harness.py` | 模块级 skip 文案去掉「cp314 PyO3 扩展」表述，保留冻结解释器跳过语义 |
| `rust_ext/tests/test_external_cli.rs` | `callwarden_core::cli::external` → `callwarden_core::daemon::services::external`（模块在任务 19.4 已迁入 daemon 命名空间） |

### 3. 合法基线（保留的非 import 提及，5 个文件）

| 文件 | 性质 |
| --- | --- |
| `tests/test_srv_007.py` | 守卫断言 `"import callwarden_core" not in src`（证明短路层已拆除） |
| `tests/test_cli_062_http_rpc.py` | 注入 `ImportError("callwarden_core")` 的 fail-closed 守卫 |
| `tests/test_srv_010.py` | 设计历史说明注释 |
| `tests/test_rust_only_parser_boundary.py` | 模块边界说明注释 |
| `tests/test_p1_f_frozen_strict_mode.py` | 类文档说明「不再收集 callwarden_core」 |

`rg "^\s*(import callwarden_core|from callwarden_core|pytest.importorskip\(.callwarden_core)" tests` → **0 命中**。

## 三、验收结果

| 命令 | 结果 |
| --- | --- |
| `python -m pytest tests/ --collect-only -p no:warnings` | **8457 tests collected, exit 0**（0 collection error） |
| `python -m pytest tests/test_mcp_server_full.py tests/test_migration_manifest.py tests/test_p1_f_frozen_strict_mode.py tests/test_srv_007.py tests/test_cli_062_http_rpc.py tests/test_rust_only_parser_boundary.py tests/test_process_level_e2e_recovery.py -q` | **55 passed** |
| `cargo check --all-targets`（rust_ext） | exit 0（0 error；`test_external_cli.rs` 迁移后可编译） |
| `cargo test --test test_external_cli` | **5 passed** |

注：`tests/` 收集数从 20.6 的约 1.1 万降为 8457，差额为本次删除的 93 个文件（Rust/PyO3 对照测试），
其覆盖的纯算法行为由 `rust_ext/src/**` 的 `#[cfg(test)]` 单元测试承担（20.7 已保留）。

## 四、未纳入本步骤

- `db/rust_parser_facade.py` 仍保留对 `callwarden_core` 的懒加载（`db/` 已是仅测试支持层，
  生产零引用）；其物理清理由后续 db 退休任务处理，不属 20.8「tests/」范围。
- `docs/design/migration-manifest.md` 的经删模块条目由任务 21.3 更新（本步骤只解除测试对旧条目的强制断言）。
- 21.2 将新增发布物「不含 `callwarden_core` / `cw.exe` / `cw-client.exe`」检查，替代本次删除的旧打包断言。

## 五、回滚

单提交 revert：恢复 93 个删除文件与 6 个改造文件的原始内容即可；无数据层、无 Rust 编译面变更。
