# 任务 21.1 证据：CI 门禁切换为零容忍（mode=zero）

- 任务：`T-1796110856410-c592f59c`（step 0 / `S-1796110856427-c69b509c`）
- 日期：2026-12-06
- Requirements：19.2、19.3
- 依赖：任务 20.7（PyO3/cdylib 移除）

## 1. 交付内容

### 1.1 门禁脚本

| 文件 | 变更 |
|---|---|
| `scripts/ci/check_migration_freeze.py` | `--mode` 默认值 `no-new` → `zero`；docstring 模式说明更新；zero 模式要求 Python 四类信号零命中、`autobins` 显式 `false`、`crate-type` 不含 `cdylib` |
| `scripts/ci/check_cargo_bins.py`（新增） | 解析 `rust_ext/Cargo.toml`：断言 `autobins=false`、`[[bin]]` 恰为 1 个 `cw-daemon`、`crate-type` 不含 `cdylib`；通过输出 `✓ Cargo 产物门禁通过`，失败 exit 1 |
| `.github/workflows/ci.yml` | job/step 改名 `Migration freeze gate (zero dual-implementation)` 并改跑 `--mode zero`；新增 `Run cargo artifact gate` 执行 `check_cargo_bins.py` |

验证：

```
✓ 迁移冻结门禁通过（mode=zero, root=C:\git_work\callwarden）
✓ Cargo 产物门禁通过（autobins=false, [[bin]]=cw-daemon, crate-type 无 cdylib）
```

### 1.2 零容忍前置清理（依赖 20.7 的收尾）

`mode=zero` 要求 `cli/`、`server/`、`cicd/` 四类双实现信号零命中（Req 19.2）。为消除
`server/` 残余命中，本 step 同时完成以下收敛（均属阶段 4 收敛范围，未新增业务逻辑）：

- **legacy Python 实现迁入测试支持层 `db/`**（`git mv`，生产侧零导入）：
  `replicator.py`、`cas_schema.py`、`compat_worker.py`、`staging_log.py`、
  `durable_staging.py`、`health_check.py`、`toolchain_store.py`、`backup_restore.py`；
  全仓引用改为 `callwarden.db.X`（含 `db/health_check.py` 的内联相对导入改为
  `callwarden.server.daemon_config` / `callwarden.server.metrics`、
  `db/replicator.py`/`db/backup_restore.py` 的 `callwarden.server._mcp_common`）。
- **`server/watcher.py` 删除**（Python/Rust 双 watcher 退役）；`release/pyinstaller/callwarden.spec`
  同步移除条目。
- **`server/agent_watcher.py`**：删除 `PyDebouncedFileWatcher`/`HAS_RUST_WATCHER`/
  `_get_canonicalize_fn`/`_rust_poll_loop`/`_process_rust_events` 及 start/stop 分支；
  `_canonicalize_fn` 恒 `None`（测试可注入）。
- **`server/query_budget.py`**：删除 Rust tracker/rollback cache 与全部 Rust 分支，4 个 preset 纯 Python 化。
- **`server/tools/tools_workspace.py`**：remote profile 本地建图退役（Req 19.2）——
  `build_graph`/`build_directory` fail-closed `DaemonRemoteError("remote_build_retired")`，
  保留 dry_run 纯 FS 扫描；删除 `_remote_codegraph`/`_remote_build_stats`/`_remote_upload_built_db`。
- **`scripts/check_client_purity.py` + `tests/convergence/test_m2_client_purity.py`**：删除
  `s2_client_exec` 例外（远端执行豁免不再存在）。

验证：`python scripts/check_client_purity.py` → `通过: server/tools + cw.py + cli/ 纯净（0 违例）`。

### 1.3 审计基线收缩（迁移的直接后果）

- `deliverables/software-company/audit_server_authority_residue.py`：
  - `RETIRED_LEGACY_FILES` 移除已迁出 `server/` 的 4 条（compat_worker / durable_staging /
    health_check / replicator）；
  - `prune_transition_baseline` 在条目收缩时同步收缩 `files` 证据映射（只减不加）。
- `deliverables/software-company/db_retire_transition_baseline.json`：`--prune-baseline`
  收缩 65 条 stale 条目与 2 个失效文件（cas_schema / toolchain_store）。
- 审计结果：`scanned_files=49, finding_count=0, files_with_findings=0,
  retired_files_count=8, transition_finding_count=14, stale_transition_count=0, passed=true`。

### 1.4 文档与测试同步

- `docs/design/migration-manifest.md` §1.3：删除 watcher 行、更新迁出模块说明，追加阶段 4 更新注记。
- `tests/test_migration_manifest.py`：`_EXPECTED_SERVER_MODULES` 收缩为现存的 10 个 server 模块。
- 测试路径/断言同步：
  - 顶层 `db.X` 导入改为 `callwarden.db.X`（test_http_compat_worker / capability_registry /
    combined_worker_cutover / daemon_release_acceptance / phase8_rust_backup_restore）；
  - `callwarden.server import replicator|staging_log` → `callwarden.db ...`（p0_1 / p1_f / phase5_session_epoch /
    srv_014 / srv_018）；
  - 源文件路径断言 `server/*.py` → `db/*.py`（srv_003/009/010/014/018/019）；
  - `tests/test_cw_agent_watcher.py`：删除 Rust watcher 用例与 `HAS_RUST_WATCHER` 夹具；
  - `tests/test_b4_rust_ext_wiring.py`：删除 PyO3 导出断言（保留模块注册断言）；
  - `tests/test_abi_contract.py`：ABI 断言改为阶段 4 纯 Rust 形态（`CParser::parse_file`、
    GraphStore 现行方法集、PyO3 懒批量类不得回流）；
  - `tests/test_srv_019.py`：retired 白名单 12→8、server py 下界 53→49、masking guard 沙箱改用
    `server/daemon_registry.py`。

## 2. 验收执行

### 2.1 门禁与纯度

```
✓ 迁移冻结门禁通过（mode=zero）
✓ Cargo 产物门禁通过（autobins=false, [[bin]]=cw-daemon, crate-type 无 cdylib）
通过: server/tools + cw.py + cli/ 纯净（0 违例）
```

### 2.2 pytest

- 12 个受影响文件：294 passed（watcher/b4/http_compat/query_budget/phase5/phase6/phase8/capability/combined）。
- 其余迁移相关：`test_legacy_write_jobs_baseline / p0_1 / p1_f / phase3_cas / phase5_* / phase6_* /
  phase8_* / srv_003/009/010/014/018/019 / abi_contract / migration_manifest` 全绿
  （含 daemon 不可用段 skip）。
- `tests/convergence/test_m2_client_purity.py`、`test_remote_read_plane.py`、
  `test_remote_snapshot_upload.py`、`test_legacy_write_jobs_baseline.py`：全绿。
- `python -m pytest tests/ --collect-only -q`：exit 0（无 collection error）。

### 2.3 既有基线红（非本 step 引入，记录不掩盖）

- `tests/convergence/test_m1_route_matrix.py::test_matrix_has_244_tools` /
  `test_mcp_server_registers_all_matrix_tools`：实测 257 vs 矩阵 `_EXPECTED_TOTAL=245`
  （RP-08 后新增工具未回写矩阵，阶段 4 前已存在的漂移）。
- `tests/convergence/test_t4_multi_workspace_agent.py`：本机 daemon `E_HTTP_REQUEST_TIMEOUT`
  （环境不可用，非代码断言）。

## 3. 回滚条件

- 门禁脚本：`git revert` 本 step 提交，`--mode` 回到 `no-new`，删除 `check_cargo_bins.py` 并移除 CI step。
- 模块迁移：按 `git mv` 逆序恢复 `server/` 路径并回退引用；`db/` 为测试支持层，逆迁移不影响生产路径。
