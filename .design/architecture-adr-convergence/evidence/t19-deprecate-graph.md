# 19.5 证据：`cw graph` 下线

任务：T-1796110677931-37641a54 / step S-1796110677972-39d7a06c
日期：2026-12-06
executor：trae-executor / inst-1793414579172-exec / sess-1793414579172 / DeepSeek-V4.1-Flash

## 判定：无使用记录 → 下线（任务定义二选一）

`cw graph build-from-c` 使用记录排查：

| 排查面 | 结果 |
| --- | --- |
| 生产代码引用 | 仅 cli/main.py 定义本身（`_handle_graph` + dispatch 分支）与 cli/categories.py 分类描述；无其他模块调用 |
| 测试覆盖 | tests/ 无任何针对 `cw graph` CLI 命令的测试（test_abi_contract.py 测的是 GraphStore Rust 方法，非 CLI 命令；20.7 删 cdylib 后无影响） |
| 示例数据 | cli_reference.md 引用的 `examples/c_project` 目录不存在（examples/ 无 .c 文件） |
| 依赖健康 | 命令唯一入口 `from callwarden_core import build_graph_from_c_files`；20.7 删除 cdylib 构建后该命令将直接 ImportError，保留即为死命令 |

结论：按任务定义「无使用记录则下线」执行。

## 变更表

| 文件 | 变更 |
| --- | --- |
| cli/main.py | 删除 `_SUBCOMMANDS` 中 `"graph"`、`_READONLY_GRAPH_ACTIONS` 集合、argparse `graph` 分支、dispatch `graph` 分支、`_handle_graph` 函数整体（133 行） |
| cli/categories.py | 删除分类 1 的 `_cmd("graph", ...)` 条目；分类 scope 描述移除「C 图构建」 |
| docs/cli_reference.md | 删除 `### graph build-from-c` 完整章节；运行 `scripts/gen_category_overview.py --emit-cli` 重新生成概览表（分类 1 命令数 8→7、合计 88→87、subcommand 列表移除 graph） |
| docs/mcp_tools.md | CLI 表删除 `cw graph` 行 |
| docs/testing/TEST_CASES.md | 测试清单删除 `CLI:graph build-from-c` 行 |
| docs/design/abi-error-code-contract.md | 只读命令表删除 `cw graph build-from-c` 行 |
| tests/test_category_source.py | `test_cli_categories_command_count` 顶层命令总数断言 88→87 |
| tests/test_cli_reference_sections.py | 「已收口命令」清单移除 `graph build-from-c` |

说明：docs/design/feature-matrix-*.md 中的 `graph` 提及为历史审计快照（记录历史状态），不修改。

## 验证

- `python -m py_compile cli/main.py cli/categories.py`：OK
- `python cw.py stats`：exit 0，JSON 输出正常（symbol_count=940815，纯 Python 路径）
- `python cw.py --help`：分类 1 不再列 `graph`（`graph-model` 保留，不受影响）
- `python cw.py graph`：`unrecognized arguments: graph`（符合预期，命令已下线）
- `_SUBCOMMANDS` 解析核验：82 个元素，无 `graph`
- 测试（7 文件 156 passed，全绿）：
  - tests/test_category_source.py
  - tests/test_cli_main_help.py
  - tests/test_cli_reference_sections.py
  - tests/test_cli_docs_structure.py
  - tests/test_phase5_1_cli_diff.py
  - tests/test_cli_task_c9_subcommands.py
  - tests/test_i18n_placeholder_consistency.py

## 影响与后续

- 删除后 cli/main.py 的 callwarden_core 引用归零（20.5 时剩 L11280 的 `cw graph` import 已随本步删除），20.6 的 db/ 生产路径删除与 20.7 的 cdylib 删除不再被 cli 层阻塞。
- 顶层命令总数 88→87；`cli_reference.md` 概览表与 `test_category_source.py` 断言已同步。
- MCP 工具数不受影响（`cw graph` 纯 CLI 命令，无 MCP 工具注册）。
