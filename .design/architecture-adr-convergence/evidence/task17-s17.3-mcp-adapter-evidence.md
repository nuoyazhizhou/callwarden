# 任务 17.3 交付证据：MCP 薄适配工具（`graph_model_*`）

- 任务：T-1796110548799-26828ea0（[ADR-S3] 阶段 3：RPC、CLI、MCP 适配与文档）
- 步骤：S-1796110548834-29026b57（17.3 实现 MCP 薄适配）
- 提交：8b269b4f85a2e1e8c4723ae910320ed6f2640f42
- 日期：2026-12-04
- 需求：Req 1.3、1.5；设计：design §5 组件 1/2

## 交付物

- `server/tools/tools_graph_model.py`（新增，115 行，9 个工具）
- `server/tools/__init__.py`（模块清单 + `graph` profile 集合）
- `server/tools/_categories.py`（分类归入 workspace_database + 9 条 TOOL_CLI_MAPPING）
- `scripts/gen_route_matrix.py`（TOOL_MODULES + 9 条 ROUTE_OVERRIDES：rust_native / graph_model.*）
- `deliverables/software-company/tool_migration_matrix.json`（重生成，257 工具）
- `rust_ext/src/daemon/route_matrix.rs`（重生成 mirror 段，257 条目）
- `rust_ext/src/daemon/dispatch.rs`（graph_model 分支改为 9 个独立臂，供矩阵生成器静态识别）
- `cli/categories.py`（`graph-model` 命令归类，CLI 覆盖审计必需）
- `tests/test_category_source.py`、`tests/test_route_matrix_generation.py`（计数 248→257、命令 87→88、提取范围含 cli/graph_model_commands.py）

## 工具面（9 个）

| 工具 | RPC | OP |
| --- | --- | --- |
| `graph_model_repo_identify` | `graph_model.repo.identify` | READ_ONLY |
| `graph_model_repo_list` | `graph_model.repo.list` | READ_ONLY |
| `graph_model_workspace_register` | `graph_model.workspace.register` | PROTECTED_MUTATION |
| `graph_model_workspace_resolve` | `graph_model.workspace.resolve` | READ_ONLY |
| `graph_model_workspace_list` | `graph_model.workspace.list` | READ_ONLY |
| `graph_model_project_create` | `graph_model.project.create` | PROTECTED_MUTATION |
| `graph_model_project_list` | `graph_model.project.list` | READ_ONLY |
| `graph_model_snapshot_build` | `graph_model.snapshot.build` | PROTECTED_MUTATION |
| `graph_model_snapshot_refresh_overlay` | `graph_model.snapshot.refresh_overlay` | PROTECTED_MUTATION |

## 设计要点

1. **薄适配（Req 1.3）**：每个工具仅 `_route("graph_model.*", params, op)`；
   无路径规范化/去重/忽略规则逻辑。daemon 不可用时 `_route` fail-closed。
2. **工具命名**：统一 `graph_model_` 前缀，避免与既有 `register_workspace` 等
   legacy 工具撞名。
3. **路由矩阵一致性**：`ROUTE_OVERRIDES` 声明 `rpc_method`/`backend=rust_native`/
   `op`，矩阵生成器可从 dispatch 静态识别 9 个方法；`verify_route_matrix.py`
   三向核对通过（dispatch / 白名单 / compat registry）。
4. **审计门禁同步**：分类完全覆盖、CLI 映射指向真实 `cw graph-model ...` 子命令、
   CLI 命令归类包含 `graph-model`；计数断言同步为 257 工具 / 88 命令。

## 白名单外披露

除目标文件外，本次改动包含 MCP/CLI 注册与验收矩阵的**必需接线**：
`server/tools/__init__.py`（注册清单）、`_categories.py`（分类与 CLI 映射，
`tests/test_category_source.py` 硬门禁）、`scripts/gen_route_matrix.py` +
生成的 JSON/Rust mirror（路由矩阵三向一致性校验）、`cli/categories.py`（命令分类
审计）、两个审计测试的计数同步。未修改任何业务实现。

## 验收

- `python scripts/gen_route_matrix.py --emit-json` → 257 工具；
  `--emit-rust` → mirror 257 条目；
- `python scripts/verify_route_matrix.py` → 三向一致，KNOWN_DRIFT=0；
- `python -m pytest tests/test_category_source.py tests/test_route_matrix_generation.py -q`
  → 33 passed；
- `python -c "...tools_graph_model.register(FastMCP('x'))..."` → 注册成功；
- `cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled handlers::graph_model`
  → 7/7 passed（dispatch 9 臂改写后无回归）；
- 提交 10 文件，+323/-45，其中业务新增仅 `tools_graph_model.py`。
