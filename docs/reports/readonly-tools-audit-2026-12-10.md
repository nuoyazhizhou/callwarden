# READ_ONLY MCP 工具隐式写副作用审计（2026-12-10）

> 审计人：钟守一（ALM 交付团主理人，只读自审）
> 关联：P1 alwaysLoad 实施；`docs/reports/testcode-11-repo-analysis-2026-11-23.md` 借鉴 41
> 范围：Python MCP 工具层（`server/tools/*.py`），**不含 daemon 侧 RPC 实现**
> 代码版本：HEAD `81a10dbf` + P0 账本修复（工具面 257）

## 结论

**Python MCP 工具层的 166 个 READ_ONLY 工具未发现隐式写副作用**：全部函数体仅做
`_route(rpc_method, params, 'READ_ONLY')` 透传，无本地 SQLite 写、无文件写、无
quarantine/rebuild 分支。因此 `readOnlyHint` 在 Python 工具层成立。

**边界声明**：本审计不证明 daemon 侧对应 RPC 无写副作用。MCP 工具是 daemon 的薄
客户端，真正的读写分类由 daemon 的 RPC 路由裁定。要完整声明 `readOnlyHint`，
需另对 daemon 侧 158 个 `rust_native` + 8 个 `task_rpc` READ_ONLY RPC 做同口径审计。

## 方法

1. 从 `deliverables/software-company/tool_migration_matrix.json` 取 `op_class==READ_ONLY`
   的工具名集合（166 个）。
2. AST 解析 `server/tools/tools_*.py`，对每个带 `@mcp.tool()` 且名字在 READ_ONLY 集合内的
   函数，扫描函数体内所有 `Call` 节点，检测写类调用：
   `execute`/`commit`/`insert`/`update`/`delete`/`get_db`/`_write`/`atomic_write_file`。
3. 结果：命中 0 个。

## 分布（READ_ONLY 166）

| backend | 数量 |
|---|---:|
| rust_native | 158 |
| task_rpc | 8 |

| 模块 | 数量 |
|---|---:|
| tools_task | 30 |
| tools_query | 28 |
| tools_summary | 26 |
| tools_security | 20 |
| tools_workspace | 19 |
| tools_semantic | 11 |
| tools_rules | 9 |
| tools_dependency_graph | 5 |
| tools_identity | 5 |
| tools_graph_model | 5 |
| tools_collab | 4 |
| tools_lease | 3 |
| tools_task_prompt | 1 |

## 排除的误报

字符串扫描曾命中 4 处写关键词，均经人工核验为**写工具自身的文档文字**，非 READ_ONLY
工具体内隐式写：

- `tools_semantic.py:244` `gc_archive_import` — 写工具（INSERT OR IGNORE），文档说明
- `tools_workspace.py:489` `workspace_remove` 文档 — 写工具（archive 软删）
- `tools_workspace.py:706` `import_git_history` — governance_write 工具
- `tools_task.py:1225` rule_sync_cleanup — 写工具（dry-run 默认，DELETE 需显式）

## 未决项

- daemon 侧 READ_ONLY RPC 无副作用审计：未做（超出本次 Python 层范围）
- `readOnlyHint` 注解是否要据此批量加到 166 个工具：**暂不加**。借鉴 41 的教训是
  "只读路径不修复，才能诚实声明 readOnlyHint"；Python 层已满足，但 daemon 层未核，
  加注解等于替 daemon 背书。建议单开任务核 daemon RPC 后再决定。
