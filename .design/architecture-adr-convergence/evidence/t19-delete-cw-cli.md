# 任务 19.4 证据：删除 Rust cw bin 与仅服务 CLI 的模块

## 1. 改动（11 files, +34/-10530）

| 文件 | 改动 |
| ---- | ---- |
| `rust_ext/src/bin/cw_cli.rs` | git rm，-7000+ 行（Phase 5-1 A.2 的 59 子命令 clap 骨架） |
| `rust_ext/src/cli/build_context.rs` | git rm（仅 cw_cli 引用） |
| `rust_ext/src/cli/graph_query.rs` | git rm（仅 cw_cli 引用） |
| `rust_ext/src/cli/graph_traversal.rs` | git rm（仅 cw_cli 引用） |
| `rust_ext/src/cli/symbol.rs` | git rm（仅 cw_cli 引用） |
| `rust_ext/src/cli/task_enterprise.rs` | git rm（仅 cw_cli 引用） |
| `rust_ext/src/cli/workspace.rs` | git rm（仅 cw_cli 引用） |
| `rust_ext/src/cli/refresh.rs` | git rm（仅 cw_cli 引用） |
| `rust_ext/src/cli/mod.rs` | 重写：保留 daemon 复用的 6 个模块（config/output/readonly/router/runtime/stats），移除 10 个过渡 re-export |
| `rust_ext/Cargo.toml` | 删除 `[[bin]] name = "cw"`；autobins 注释更新为只编译 cw-daemon |
| `scripts/refresh_shared_runtime.ps1` | 构建参数去 `--bin cw`；产物清单去 `cw.exe`；Resolve-CoreRuntimeTargets 去 cw.exe 探测；Verify-AuthorityCli 改用 `python cw.py lease status` |

## 2. 依据

- 生产 `cw` 是 Python entry point（`pyproject.toml`: `cw = cli.main:main`），
  Rust `cw` bin 仅服务本仓库部署链（refresh_shared_runtime.ps1），从未进入
  PATH / 用户 Scripts 目录。
- 仅服务 CLI 的模块判定：grep `use crate::cli::<module>` 全仓，7 个模块仅
  cw_cli.rs 引用；daemon 侧引用的 router/runtime/config/stats 与 lib.rs PyO3
  导出的 output/readonly 保留。
- PATH 遮蔽风险：部署清单移除 cw.exe 后，下次部署 current 整体替换（旧目录
  归档 previous-*），Rust cw.exe 从 current 消失；本机 PATH 中 cw.exe 解析到
  Python entry point（`AppData\Roaming\Python\Python314\Scripts\cw.exe`），
  不受影响。
- Verify-AuthorityCli 语义保持：`python cw.py lease status <task> --role
  implementer` 加载同一 callwarden_core.pyd、打开同一权威库；daemon 可达走
  RPC，不可达回退本地只读打开——两条路径都能探测 schema 迁移错误
  （MIGRATION_FAILED/SCHEMA_TOO_NEW/INTEGRITY_FAILED/DB_OPEN_FAILED/
  ImportError/SCHEMA_CREATE_FAILED fail-closed；E_TASK_WORKSPACE_UNBOUND
  等业务错误仅记录不阻断，语义与 v58 迁移注释一致）。

## 3. 验证

- `cargo check --manifest-path rust_ext/Cargo.toml --bins`：exit 0（1m18s），
  只剩 cw-daemon 2 个既有 warning（file_config never read、
  resources_reload_diff_message never used）。
- `cargo test --lib --no-default-features --features sqlite-bundled`：
  2776 passed / 4 failed / 1 ignored（142.75s）。4 失败与基线逐项同名：
  1. `daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance`
  2. `daemon::route_matrix::tests::test_coverage_is_248`
  3. `daemon::route_matrix::tests::test_meta_tools_length`
  4. `daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard`
  相比基线 2818 passed 减少 42 个：删除的 cw_cli.rs + 7 个 cli 模块自带测试，
  非回归。
- PATH 解析：`Get-Command cw` → Python entry point，Rust cw.exe 不在 PATH。

## 4. 提交

- commit 74888231084ef818564a9d9fac39b055ae3f0d51（11 files, +34/-10530）
