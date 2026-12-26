# A6 21 行对照 — docs/architecture.md 主分类表 CLI 列 vs cli/categories.py COMMAND_CATEGORIES

- task: T-1798254669713-d5f873e3 / step S-1798254744318-92c6a32c / AC-A6
- 代码基线: 05f1a7f6956a95a31866df0f981db19bd54798d1（隔离候选树 C:/git_work/cw-a6-iso/callwarden，detached）
- 候选提交: d15731f780996860725695aaa60c48b50d6df131
- 对照脚本: compare_cli_table.py（本目录，逐行绑定分类 key）

| # | 主分类 | key | 文档 CLI 数 | COMMAND_CATEGORIES 实测 | 判定 |
| --- | --- | --- | --- | --- | --- |
| 1 | Workspace & Database | workspace_database | 7 | 7 | 一致 |
| 2 | Query & Search | query_search | 13 | 13 | 一致 |
| 3 | Call Chain Analysis | call_chain | 13 | 13 | 一致 |
| 4 | Code Health & Metrics | code_health | 11 | 11 | 一致 |
| 5 | Task Orchestration | task | 1 | 1 | 一致 |
| 6 | Agent Rule Memory | rule_memory | 1 | 1 | 一致 |
| 7 | Audit & Bootstrap | audit_bootstrap | 4 | 4 | 一致 |
| 8 | Git Integration | git | 2 | 2 | 一致 |
| 9 | Semgrep & Defects | semgrep_defects | 6 | 6 | 一致 |
| 10 | Coverage & Ownership | coverage_ownership | 9 | 9 | 一致 |
| 11 | GC | gc | 1 | 1 | 一致 |
| 12 | Diagnostics | diagnostics | 2 | 2 | 一致 |
| 13 | 构建上下文感知 | build_context | 2 | 2 | 一致 |
| 14 | 只读协同查询 | collab | 1 | 1 | 一致 |
| 15 | 依赖图与环检测 | dependency | 1 | 1 | 一致 |
| 16 | Assignment 与 Lease | assignment_lease | 2 | 2 | 一致 |
| 17 | Identity 与 Attestation | identity | 2 | 2 | 一致 |
| 18 | Migration Rollback（CLI 独有） | rollback | 1 | 1 | 一致 |
| 19 | Daemon 运维（CLI 独有） | daemon_ops | 1 | 1 | 一致 |
| 20 | 安装与初始化（CLI 独有） | setup_install | 6 | 6 | 一致 |
| 21 | 盲评实验（CLI 独有） | experiment | 1 | 1 | 一致 |

- 文档行数: 21；实测分类数: 21；声明分类数: 21
- 文档 CLI 求和: 87；实测总和: 87；MCP 列求和（未改动）: 258

## 错行负例

### 负例 1：基线版（修复前，历史漂移）
- 输入: git show 05f1a7f6956a95a31866df0f981db19bd54798d1:docs/architecture.md（SHA256 05ad3f1506a1fd3d5e9f7df3103c5ca16b76d83623605a930fe8ccde83db3411）
- 结果: ok=False（退出码 1），doc_cli_sum=85 != actual=87，错行: [1] workspace_database doc=6 vs actual=7; [17] identity doc=1 vs actual=2

### 负例 2：同总数错行突变（总和保持 87，逐行仍拦截）
- 输入: 修复后文档将 row1 7→8、row2 13→12（总和保持 87）
- 结果: ok=False（退出码 1），doc_cli_sum=87 == actual=87 但错行: [1] workspace_database doc=8 vs actual=7; [2] query_search doc=12 vs actual=13

结论: 逐行比对绑定分类 key，非总计换皮；同总数错行仍被拦截。
