# Step 2 Executor Evidence — 文档同步

- 任务：`T-1796342273492-c2868f48`
- 步骤：`S-1796342273502-c31e3a3c`（step#2 implement，目标文件 `docs/architecture.md`）

## 变更

1. `docs/architecture.md`
   - 「RPC 面（`graph_model.*`，9 个）」→ **15 个**：主面 9 个表格保留，新增
     `graph_model.migration.*` 6 个方法表（类型 + 委托实现）；
   - 补充阶段 3 路径参数显式化不变量（`legacy_path`/`graph_path`/`governance_path`/`config_path`
     由调用方传入，daemon 不推导生产数据根）；
   - 「客户端适配」CLI 行由 9 个命令更新为 15 个（9 主面 + 6 migration），MCP 仍 9 个工具；
   - 「阶段 3 切换与回退」新增执行入口步骤表（status/plan/execute/compare/switch/rollback），
     写明 `execute` 只读旧库（Req 15.12）、`switch`/`rollback` fail-closed 条件。
2. `docs/cli_reference.md`（**步骤文件外**，任务验收要求 "docs/cli_reference 与 docs/architecture 同步"）
   - `cw graph-model` 章节末尾新增 `graph-model migration` 小节：RPC/OP 分类表、
     6 条用法、参数表、fail-closed 语义、退出码与示例（含 `migrate`/`reindex-compare` 别名与顶层快捷写法）。

## 一致性核对

| 文档声明 | 代码事实 |
| --- | --- |
| 15 个 `graph_model.*` RPC | 9（`graph_model.rs`）+ 6（`graph_model_migration.rs`） |
| 写方法 3 个 | `dispatch.rs` `PROTECTED_MUTATION_METHODS` 含 execute/switch/rollback |
| CLI 15 条命令 | `_collect` 分支：9 主面 + `migration.{status,plan,execute,compare,switch,rollback}` |
| 偏差阈值默认 1% | `DEFAULT_SYMBOL_COUNT_TOLERANCE = 0.01` |

未修改冻结的 `requirements.md` / `design.md`；未新增 MCP 工具（矩阵仍 257）。
