# Stage1 提取：B3-preq-evidence

处理文件数：19

## 已处理文件

- .design/preq/evidence/T-1795584884815-7777ebbc-review-mcpreceipt-r1.md
- .design/preq/evidence/T-1795466680543-e3d7b7e4-review-deepseek-r1.md
- .design/preq/evidence/T-1795331166364-09564dc0-fix-evidence.md
- .design/preq/evidence/ua_r2_review_20261201.md
- .design/preq/evidence/T-1795837037942-710955b4-evidence-manifest.md
- .design/preq/evidence/T-1795837037942-710955b4-AC.md
- .design/preq/evidence/T-1795837031464-eef45a20-evidence-manifest.md
- .design/preq/evidence/T-1795837031464-eef45a20-AC.md
- .design/preq/evidence/T-1795663535104-aa05bd64-AC-06.md
- .design/preq/evidence/T-1795663535104-aa05bd64-evidence-manifest.md
- .design/preq/evidence/T-1795663549865-19deda64-AC-07.md
- .design/preq/evidence/T-1795663549865-19deda64-AC-08.md
- .design/preq/evidence/T-1795663549865-19deda64-AC-09.md
- .design/preq/evidence/T-1795663549865-19deda64-AC-10.md
- .design/preq/evidence/T-1795663549865-19deda64-evidence-manifest.md
- .design/preq/evidence/T-1795663552556-ba42830c-AC-11.md
- .design/preq/evidence/T-1795663552556-ba42830c-evidence-manifest.md
- .design/preq/evidence/T-1795663571791-34b69f20-e2e.md
- .design/preq/evidence/T-1795663571791-34b69f20-evidence-manifest.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| write_audit_events 只读查询面（query_write_audit_events handler + dispatch/http_server/route_matrix 四处接线 + MCP 工具面注册） | 已实现 | .design/preq/evidence/T-1795584884815-7777ebbc-review-mcpreceipt-r1.md | 独立评审 PASS（0🔴/1🟡/3💭），6 项 AC 全✅；cargo test daemon:: 1829 passed；已知缺口：RPC 层端到端无运行时调用测试 |
| `cw workspace migrate` 子命令（help 三要素文案、对账表标签 total/merged groups、workspace_snapshot_metadata 公有别名） | 已实现 | .design/preq/evidence/T-1795331166364-09564dc0-fix-evidence.md | fix_defect 整改 commit a72624c；关联 70 项测试全部通过；`cw workspace migrate --help` 复验三要素可见 |
| deepseek-harness 仓库深读借鉴分析（26 条借鉴点锚点核对与报告回填） | 已实现 | .design/preq/evidence/T-1795466680543-e3d7b7e4-review-deepseek-r1.md | 评审 PASS（3 verdict 全 pass）；26/26 锚点命中；属文档型交付物（非产品功能） |
| Understand-Anything 深读分析报告整改（change-classifier 分档/增量符号验证/SKILL.md 行号/依赖名/agents 清单等 8 条 findings） | 已实现 | .design/preq/evidence/ua_r2_review_20261201.md | R2 复评 PASS，R1 全部 8 条 findings 已关闭；文档型交付物（docs/reports/testcode-11-repo-analysis-2026-11-23.md） |
| work_next 派工过滤（hard_unmet 卡不派工 + 引擎失败 fail-closed + 无依赖卡回归不变） | 已实现 | .design/preq/evidence/T-1795837037942-710955b4-AC.md | 红绿验证（mutation 短路→3 FAILED→恢复 4 passed）；全量回归 2110 passed / 0 failed（skip snapshot_state 62 项） |
| work_next provider 推荐与排序 | 未开发 | .design/preq/evidence/T-1795837037942-710955b4-AC.md | 文档明确「未实现、未断言（deferred）」，brief O4 排序规则 open |
| 前置条件投影测试补强（closed/reverted 终态投影 []、多依赖投影、无 binding 两层 fail-closed） | 已实现 | .design/preq/evidence/T-1795837031464-eef45a20-AC.md | 纯 test-only；三处 mutation 红绿验证；定向 10 passed；全量 2105 passed + 1 环境性假失败单独重跑 ok |
| task.status 治理投影 prerequisites 同构（tree_governance_projection 与 evaluate_next_action 同构） | 已实现 | .design/preq/evidence/T-1795663535104-aa05bd64-AC-06.md | 3 passed / CARGO_RC=0；缺口：仅定向测试，未跑全量 --lib（2150 filtered） |
| claim 硬依赖未满足 → E_PREREQUISITE_NOT_MET 阻断（零副作用） | 已实现 | .design/preq/evidence/T-1795663549865-19deda64-AC-07.md | AC-07 PASS；57/57 全绿；红→绿首轮原件丢失、以二手证据支撑（已如实登记） |
| claim 硬依赖满足（provider closed）→ 正常放行 | 已实现 | .design/preq/evidence/T-1795663549865-19deda64-AC-08.md | AC-08 PASS；artifact fresh/stale 端到端未注入（由 T1 引擎单测覆盖，既知边界） |
| claim 仅信息性依赖未满足 → 放行并附 prerequisite_warnings | 已实现 | .design/preq/evidence/T-1795663549865-19deda64-AC-09.md | AC-09 PASS；缺口：prerequisite_warnings 经 MCP/CLI 端到端透传未测 |
| capability 未启用 → claim 行为与存量一致（回归零破坏） | 已实现 | .design/preq/evidence/T-1795663549865-19deda64-AC-10.md | AC-10 PASS；存量 claim 套 57/57 全绿；disabled 路径生产运行时不可达（v1 编译期常量，设计如此） |
| capability 聚合接线（handle_health 暴露 prerequisites 键，prerequisite_gate_v1 三键投影） | 已实现 | .design/preq/evidence/T-1795663552556-ba42830c-AC-11.md | AC-11 PASS；定向 16 passed / CARGO_RC=0；全量回归日志因会话中断截断（如实登记，不声称全量通过） |
| 前置条件告知全链路端到端集成（claim 门禁 + status/next_action/status_tree 三处投影同构 + capability 投影） | 已实现 | .design/preq/evidence/T-1795663571791-34b69f20-e2e.md | 定向 27 passed；全量 2163 passed / 1 环境性失败（单独重跑 ok）；覆盖边界：assignment 层 handle_task_claim 不经过 gate |
| （执行/验证记录，无独立功能点） | - | .design/preq/evidence/T-1795837037942-710955b4-evidence-manifest.md | T8 work_next 派工过滤证据清单（5 文件 sha256 + 治理记录） |
| （执行/验证记录，无独立功能点） | - | .design/preq/evidence/T-1795837031464-eef45a20-evidence-manifest.md | T11 测试补强证据清单（7 文件 sha256 + 治理记录） |
| （执行/验证记录，无独立功能点） | - | .design/preq/evidence/T-1795663535104-aa05bd64-evidence-manifest.md | T3 AC-06 证据清单（源文件与证据文件 sha256） |
| （执行/验证记录，无独立功能点） | - | .design/preq/evidence/T-1795663549865-19deda64-evidence-manifest.md | T4 claim 门禁证据清单（含 57 测试完整表与六条件判定） |
| （执行/验证记录，无独立功能点） | - | .design/preq/evidence/T-1795663552556-ba42830c-evidence-manifest.md | T5 capability 接线证据清单（含全量截断件登记） |
| （执行/验证记录，无独立功能点） | - | .design/preq/evidence/T-1795663571791-34b69f20-evidence-manifest.md | T6 端到端集成证据清单（5 文件 sha256 + 测试结论） |
