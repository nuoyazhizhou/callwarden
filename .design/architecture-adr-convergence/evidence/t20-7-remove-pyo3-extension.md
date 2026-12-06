# 20.7 证据：移除 cdylib、PyO3、numpy 与扩展部署步骤

- 任务：T-1796110768178-3a8e23cc（阶段 4 / 20.7）
- 步骤：S-1796110768207-3c402b84
- 执行者：trae-executor / inst-1793414579172-exec / sess-1793414579172 / DeepSeek-V4.1-Flash
- 日期：2026-12-06
- 需求：REQ-ADR-2.8（`tasks.md` 20.7）

## 一、验收口径

| 来源 | 要求 |
| --- | --- |
| tasks.md 20.7 | 目标文件 `rust_ext/Cargo.toml`、`scripts/refresh_shared_runtime.ps1`；移除 cdylib、pyo3、numpy 与扩展部署步骤；串行于 19.4、20.8 |
| 后续门禁（21.1） | `check_cargo_bins.py` 将校验 `crate-type` 不含 `cdylib`、`autobins=false`、`[[bin]]` 数量 |

## 二、变更内容

### 1. `rust_ext/Cargo.toml`

- `[lib] crate-type`：`["cdylib", "rlib"]` → `["rlib"]`（Python 扩展产物不再构建）。
- 删除依赖：`pyo3 = "0.29"`、`numpy = "0.29"`、`ndarray = "0.16"`。
- 删除 feature `extension-module = ["pyo3/extension-module"]`；`default = ["sqlite-bundled"]`。
- `Cargo.lock` 同步移除 pyo3/pyo3-ffi/numpy/ndarray/matrixmultiply/num-complex/rawpointer 等 122 行。
- 生产入口只剩纯 Rust daemon（无 Python 同进程共存），`sqlite-bundled` 成为唯一 SQLite 口径。

### 2. `rust_ext/src/**`：删除 PyO3 绑定层

移除 pyo3 依赖后，Rust 侧所有 `#[pymodule]` / `#[pyfunction]` / `#[pyclass]` /
`#[pymethods]` 绑定必须同时删除，否则 crate 无法编译。这是「移除 pyo3」的机械实现，
不改变任何 Rust 生产路径的纯函数逻辑：

| 类别 | 处理 |
| --- | --- |
| 纯 PyO3 暴露层模块（16 个文件，Python 侧已由 20.2–20.6 清零） | 整文件删除：`cas_query.rs`、`cas_write_query.rs`、`manifest_query.rs`、`replicator_query.rs`、`cas_merge_query.rs`、`batch_build_query.rs`、`batch_calls_query.rs`、`batch_file_versions_query.rs`、`batch_register_query.rs`、`staging_log_query.rs`、`parse_retry_log_query.rs`、`incremental_build_query.rs`、`backup_restore.rs`、`hash_diff.rs`、`vector_topk.rs`、`toolchain.rs` |
| 核心模块（graph/storage/snapshot/multi_lang/delta/frontier/metrics/diff/clone_detection/impact/watcher/sqlite_query/cli/*/daemon/client） | 仅删除 PyO3 绑定项与 `py:` 参数辅助函数；纯 Rust API 与业务逻辑原样保留 |
| `lib.rs` | 删除 `#[pymodule] callwarden_core` 与全部 pyfunction/pyclass（约 1.29k 行）；保留 `CParser`、`ParseResult`/`SymbolInfo`/`RawCall` 等纯数据结构与 C 解析实现 |
| `daemon_query.rs` | 仅保留 daemon 复用的纯函数 `audit_compute_signature`（审计链签名）；删除协议/路由表的 Python 导出壳 |
| `graph.rs` | `GraphStore` 移入纯 Rust `impl`（`new()` 保留），删除 Python 查询壳与 `CallersBatch`/`SymbolSearchBatch`/`BlastRadiusBatch` 包装类 |
| `daemon/client.rs`、`cli/router.rs` | 删除 `*_py` 兼容壳；其单元测试改为直接断言纯 Rust 函数 |

合计差异：**40 文件，+69 / −14071 行**。

### 3. `scripts/refresh_shared_runtime.ps1`

- 删除 `Resolve-CoreRuntimeTargets`、`Deploy-CoreExtensions`、`Restore-CoreExtensions` 三个函数（约 3.9 KB）。
- 部署主流程删除 `callwarden_core.dll` 产物校验、扩展目标解析、扩展备份/替换、`core_runtime` 证据字段。
- cargo 构建参数去掉 `--lib`，只构建 `--bin cw-daemon`。
- 删除 `PYO3_PYTHON` 环境注入与 `pyo3_python` 证据字段。
- 回滚路径删除 `Restore-CoreExtensions` 分支（保留 `runtime/current` 切换回滚）。
- `BuildInputPrefixes` 移除已不再作为构建输入的 `callwarden_core.pyd`。
- 权威 CLI 校验仍保留：`python cw.py lease status`（薄客户端经 daemon RPC，fail-closed 报 `DaemonUnavailableError`）。

### 4. 计划口径说明（供 Reviewer 核对）

`20.7` 的 step 文件白名单为 `rust_ext/Cargo.toml` + `scripts/refresh_shared_runtime.ps1`。
仅改这两个文件无法满足「移除 pyo3」——Cargo 去掉 pyo3 后，`rust_ext/src/**` 中的
PyO3 绑定会直接编译失败。因此本次按「移除 pyo3」的机械必要条件同步删除了 `src/**`
下的绑定层（不新增业务逻辑、不修改纯 Rust 行为）。前序 handoff 计划（20.7 关键约束）
已明确要求改造 `rust_ext/src/lib.rs` 的 `#[pymodule]`/`#[pyfunction]`。

未纳入本步骤（保持白名单边界）：

- `release/build.py`（仍按 Python wheel + `.pyd` 老路径构建）与 `setup.py`/`pyproject.toml`
  的 `ext-modules` 配置 —— 属发布物检查（任务 21.2）与 Python 打包退役范围。
- `tests/test_external_cli.rs` 仍引用 `callwarden_core::cli::external`（该模块在任务 19.4
  已迁入 `daemon::services`），属 20.8「迁移引用 callwarden_core 的测试」。
  该文件在 HEAD 基线即编译失败，非本步骤引入。

## 三、验收结果

### 1. 配置口径

```
$ rg -n "^(pyo3|numpy|ndarray) *=" rust_ext/Cargo.toml
（无输出）
$ rg -n "crate-type|^default =" rust_ext/Cargo.toml
19:crate-type = ["rlib"]
33:default = ["sqlite-bundled"]
$ rg -n "callwarden_core\.dll|Deploy-CoreExtensions|Resolve-CoreRuntimeTargets" scripts/refresh_shared_runtime.ps1
（无输出）
```

`rg "pyo3|numpy" rust_ext/src` 仅剩描述历史行为的注释与 clone_detection 的算法注释，
无任何代码/依赖引用。

### 2. 编译与测试

| 命令 | 结果 |
| --- | --- |
| `cargo check --lib` | exit 0（仅 warning） |
| `cargo build --bin cw-daemon` | `Finished dev profile ... in 1m 39s`（部署产物可构建） |
| `cargo test --lib` | **2705 passed / 6 failed / 1 ignored** |
| `cargo check --all-targets` | 仅 `tests/test_external_cli.rs` 失败（20.8 范围，HEAD 基线同样失败） |
| PowerShell AST 解析 `refresh_shared_runtime.ps1` | `errors=0` |

### 3. 6 个 `cargo test --lib` 失败为既有基线（非本步骤引入）

在 HEAD（`676c697`，仍含 pyo3）临时 worktree 用相同测试名复跑，结果完全一致：

```
test result: FAILED. 0 passed; 6 failed; 0 ignored; 0 measured; 2775 filtered out
    cli::router::tests::test_d3_5_https_unreachable_endpoint_false
    daemon::dispatch::tests::test_task_create_strict_field_registration_is_thin_and_frozen
    daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance
    daemon::route_matrix::tests::test_coverage_is_248
    daemon::route_matrix::tests::test_meta_tools_length
    daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard
```

基线命令：`cargo test --no-default-features --features sqlite-bundled --lib -- <6 个测试名>`。
本分支复跑同一 6 个测试名，失败集合与断言值逐项一致。

## 四、回滚

单提交逆序 revert 即可恢复：`Cargo.toml`/`Cargo.lock` 恢复依赖与 cdylib，`src/**`
按 diff 恢复 PyO3 绑定文件，脚本恢复三个部署函数。无数据层、无 schema、无 daemon
协议变更。
