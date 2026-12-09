# CG-D3-1 test：冷加载 fail-closed 回归（cargo test）

- 任务：`T-1796780928827-29fc00d4`
- 步骤：`S-1796780928848-2b250a3c`（test，序号 2）
- Executor：`executor-adr-s3`
- 时间：2026-12-09
- 命令目录：`c:\git_work\callwarden\rust_ext`

## 1. 用例与结果

| 命令 | 结果 | 覆盖 |
| --- | --- | --- |
| `cargo test --lib cold_load_` | **3 passed / 0 failed** | `test_cold_load_missing_db_fails_closed_without_creating_file`（新增，B1）、`test_cold_load_build_failure_returns_snapshot_not_ready`（B3）、`test_cold_load_...single_flight`（B3 不回归） |
| `cargo test --lib wal_checkpoint` | **4 passed / 0 failed** | `wal_checkpoint_missing_db_errors_without_creating_file`（新增，B2，属 D3-1b 文件）与 3 个既有 checkpoint 用例 |
| `cargo test --lib snapshot` | **206 passed / 0 failed** | `snapshot_state` + `snapshot` 两个模块全量，确认 fail-closed 改动未影响既有冷加载/发布路径 |

- 编译期：`cargo test` 构建成功，0 error；新增代码无 `unwrap()`（单测内的 `unwrap` 仅用于测试断言准备）。

## 2. 用例断言要点

### B1 `test_cold_load_missing_db_fails_closed_without_creating_file`

1. `make_cold_load_fixture(0)` 建出正常 legacy 库 → `fs::remove_file(&f.db_path)`；
2. `dispatch(query.stats)` 断言 `ok == false` 且 `error.code == "codegraph_db_unavailable"`；
3. **断言 `!f.db_path.exists()`**——fail-closed 路径不得自动重建空库（阶段 3 §19.3 事故回归门禁）。

### B2 `wal_checkpoint_missing_db_errors_without_creating_file`

1. 临时目录下取不存在路径 → `wal_checkpoint_passive(path)`；
2. 断言错误以 `db_missing` 开头；
3. 断言文件仍不存在（SQLite 未被触发创建）。

### B3 既有语义

- 主库存在但 `symbols` 表缺失 → 仍返回 `snapshot_not_ready`（可重试），未误报 `codegraph_db_unavailable`；
- 冷加载单飞（single-flight）与自愈用例保持通过。

## 3. 未运行项与原因

- 未运行 `cargo test --lib` 全量（2.7k+ 用例）：本卡仅触及冷加载前判据与 checkpoint 打开方式，
  已用 `snapshot` 过滤器覆盖两个受影响模块的 206 个用例；全量回归留给发布前流水线。
- 未做端到端「移走生产旧库」演练：本卡红线为零生产库写入/不启停 daemon，端到端演练属 D3-3 停写拦截卡。
