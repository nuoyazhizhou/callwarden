# T-1796342273492-c2868f48 Executor Evidence（executor_ready_for_review）

## 概要

REQ-ADR-1.3、1.5、15.5、15.9：为阶段 3 的 H 层迁移（16.1）、重新索引比对（16.2）、图谱切换/回退（16.3）
补上 daemon RPC + CLI 执行入口，闭合阶段 3 检查点 `T-1796110611001-a2144a64` 的缺口 G-1/G-4。
基线 master HEAD=`85a…前序`；本卡新增 commit `fcde79b`，4 个步骤全部 `task.report` 入账。

## Commits

1. `fcde79b` — T-1796342273492-c2868f48：阶段 3 执行入口（RPC + CLI + docs + 收敛测试）
   - 新增 `rust_ext/src/daemon/handlers/graph_model_migration.rs`（6 RPC，薄适配）
   - `rust_ext/src/daemon/handlers/mod.rs`、`rust_ext/src/daemon/dispatch.rs`（6 臂 + 3 个 Protected_Mutation）
   - `cli/graph_model_commands.py`（migration 组 + 别名 + 顶层快捷）
   - `docs/architecture.md`、`docs/cli_reference.md`
   - `tests/convergence/test_graph_model_migration_adapters.py`

## 步骤与 report 回执（daemon 真值）

| step | id | report request_id | 证据 |
| --- | --- | --- | --- |
| #0 implement | `S-1796342273501-c3125744` | `req-31c50d4e6eb4` | step0-implement-evidence.md |
| #1 implement | `S-1796342273502-c31db6fc` | `req-e91e5e12634c` | step1-cli-evidence.md |
| #2 implement | `S-1796342273502-c31e3a3c` | `req-fa5526bfbb53` | step2-docs-evidence.md |
| #3 test | `S-1796342273502-c31e60e8` | `req-0895871f6d96` | step3-test-evidence.md |

## 测试证据

- `cargo test --manifest-path rust_ext/Cargo.toml --lib graph_model_migration` → **8 passed; 0 failed**
  （step0-cargo-test.log）
- `pytest tests/convergence/test_graph_model_migration_adapters.py -q` → **16 passed**
  （step3-pytest.log）
- `python scripts/verify_route_matrix.py` → **核对通过，KNOWN_DRIFT=0**
  （step3-route-matrix.log；`D - rpc_method(M)` 165 → 171，门禁 6 允许超集）
- `pytest tests/test_category_source.py tests/convergence/test_graph_model_adapters.py -q` → **45 passed**
  （step3-regression.log）

## 交付面摘要

| 方法 | 类型 | 委托 |
| --- | --- | --- |
| `graph_model.migration.status` | 只读 | 三库存在性 + H 层逐表行数（`SQLITE_OPEN_READ_ONLY`） |
| `graph_model.migration.plan` | 只读 | 迁移表清单 + blockers/can_execute |
| `graph_model.migration.execute` | PROTECTED_MUTATION | `migrate_h_layer_from_paths` + `compare_h_layer_counts` |
| `graph_model.migration.compare` | 只读 | `compare_from_paths`（默认 1%） |
| `graph_model.migration.switch` | PROTECTED_MUTATION | `DaemonConfig::switch_stage3_config_file` |
| `graph_model.migration.rollback` | PROTECTED_MUTATION | `DaemonConfig::rollback_stage3_config_file` |

CLI：`cw graph-model migration {status,plan,execute,compare,switch,rollback}`，别名
`migrate`/`reindex-compare`，顶层快捷 `cw graph-model migrate|reindex-compare|switch|rollback`。

## 白名单外接线/改动披露（供 Reviewer 重点核对）

1. **`rust_ext/src/daemon/handlers/mod.rs`、`rust_ext/src/daemon/dispatch.rs`**（step#0 目标文件外）：
   无 dispatch 臂则 RPC 一律 `method_not_found`；6 个臂各自独立一行（满足路由矩阵生成器
   `"name"\s*=>` 识别），并登记 `execute/switch/rollback` 为 Protected_Mutation。
2. **`docs/cli_reference.md`**（step#2 目标文件外）：任务验收要求 "docs/cli_reference 与
   docs/architecture 同步"。report 的 `changes` 只能声明步骤白名单内文件（daemon
   `E_CHANGE_PATH_NOT_ALLOWED` 强制），故此处显式披露。
3. 未修改冻结的 `.kiro/specs/.../requirements.md`、`design.md`；未新增 MCP 工具（矩阵仍 257）；
   未触碰生产数据根（所有测试用 `tempfile::tempdir()`）。

## 数据安全与环境观察

- 全部用例在临时目录库/配置文件上执行，未打开、未创建、未移动 `~/.callwarden/**`。
- 环境观察（非本卡动作）：本机 daemon 侧 `git` 子进程偶发被终止
  （`git config --get remote.origin.url` exit=`-1073741510`），会使 `cw lease acquire` /
  `route_task_write` 的自动 workspace 注册偶发 `E_GIT_PROBE_FAILED`；本次通过重试恢复，
  该环境问题不在本卡修复范围。
- 工作树存在他人并发脏文件，本卡只 `git add` 精确路径（11 个文件），未吸入无关变更。
