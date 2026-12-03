# 任务 17.4 交付证据：图模型适配与阶段 3 切换文档

- 任务：T-1796110548799-26828ea0（[ADR-S3] 阶段 3：RPC、CLI、MCP 适配与文档）
- 步骤：S-1796110548835-28ac20b0（17.4 更新文档）
- 提交：6afedf477e3a264ed30bc6e76b9129464382b86b
- 日期：2026-12-04
- 需求：Req 1.5

## 交付物

- `docs/cli_reference.md`：新增 `## cw graph-model` 一节（9 个子命令，各含
  用法 / 参数表 / 退出码 / 示例四段式），并声明薄适配边界（业务全在 daemon）。
- `docs/mcp_tools.md`：工具总数 244 → **257**（rust_native 201→214 + task_rpc 43），
  同步 `257/257` 调用链、自描述接口与一致性门禁表述；分类概览表、CLI↔MCP
  命名映射表由 `scripts/gen_category_overview.py --emit-mcp/--emit-mapping/--emit-cli`
  重新生成（含 9 个 `graph_model_*` 的 CLI 映射行）。
- `docs/architecture.md`：新增「ADR 图模型适配层（repo / workspace view / project /
  snapshot）」章节，含 9 个 `graph_model.*` RPC 表、处理器与 dispatch 位置、
  不变量（治理不依赖图谱库）、客户端薄适配分层、路由矩阵门禁、阶段 3 切换与
  回退（Req 15.8/15.9）。

## 文档口径核对

| 项 | 文档值 | 事实源 |
| --- | --- | --- |
| MCP 工具总数 | 257 | `scripts/gen_route_matrix.py --report`（rust_native 214 + task_rpc 43） |
| CLI 顶层命令数 | 88（`graph-model` 新增） | `cli/categories.py` / `_SUBCOMMANDS` |
| 图模型方法 | 9 | `GRAPH_MODEL_METHODS`（Rust）与 CLI/MCP 映射 |
| 生成块 | 由脚本写回，勿手改 | `gen_category_overview.py` / `gen_route_matrix.py` |

## 验收

- `python scripts/gen_category_overview.py --emit-mcp/--emit-mapping/--emit-cli` 成功；
- `python -m pytest tests/test_cli_reference_sections.py tests/test_category_source.py tests/test_route_matrix_generation.py -q`
  → 41 passed（文档四段式、分类覆盖、矩阵计数一致）；
- 提交 3 文件（+358/-16），无生成块手改（概览/映射表均为脚本写回）。
