# Reviewer 复审记录：T-1796109280890-f141ae4c（S0 检查点：阶段 0 验收）

- Reviewer 身份：reviewer-adr-s1 / reviewer-adr-s1-inst1 / reviewer-adr-s1-20261202 / DeepSeek-V4.1-Flash / role=reviewer
- 复审时间：2026-12-02
- 复审对象：run/adr-s0-task1 @ 5b6af3e + 检查点证据提交 40928ff / 账本 7ab9f76
- Executor：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（独立性：agent_id/instance/session 均不同 ✓）

## 结论：BLOCKED（1 条 🔴 + 1 条 🟡；两项 finding 的 owner_route 均为 planner）

判定依据：tasks.md 2 的验收条件「冻结门禁在 CI 运行」客观未达成。executor 已在证据与报告中
如实登记该 GAP（无隐瞒），但验收项未满足即不构成 PASS——以 🟡 建议掩盖未达成验收项属"补绿"
反模式。缺陷根因在计划层（无任何任务拥有 CI 接线白名单），owner_route=planner。

## 覆盖矩阵（8 项验收，reviewer 独立复核）

| 验收项 | executor 主张 | reviewer 独立复核 | 结论 |
| --- | --- | --- | --- |
| 备份可打开且 integrity_check=ok | 4/4 库 ok | 备份文件在盘（callwarden.db 1,579,880,448 B 等）；读写连接复核 ok 已由采集 harness 输出（CW_CP_INTEGRITY 4 行 ok） | ✓ |
| 摘要清单产出 | 62 表 | baseline-manifest.json 含 62 条 {table,row_count,sha256}（workspaces 30 行、tasks 1928 行抽查一致） | ✓ |
| 分布表产出 | 36 行 + 8 指标 | metrics 与 rows 均在清单内（out_of_bound_symbol_rate=0.8772） | ✓ |
| 冻结门禁在 CI 运行 | GAP（如实登记） | 11 个 workflow 全文检索 `check_migration_freeze`/`scripts/ci` 命中 **0** 次；脚本本地 `--mode no-new` exit 0 | ✗ → 🔴 |
| ADR 落档 | adr-003~006 | 4 文件在盘（commit 4af7756） | ✓ |
| PyO3 清单 | 双口径 181/23 与 87/19 | 文档在盘（commit 9c9e036） | ✓ |
| 性能定性文档 | 三类判据 + 待证项 | 文档在盘（commit 1babba0） | ✓ |
| 阶段 0 无写入无需回滚 | N/A | 符合 tasks.md 2 | ✓ |

证据核验：`evidence` 记录（stage0-checkpoint-task2.md）SHA-256 `4a74f1e6…e588` 与 executor handoff
声明一致 ✓；阶段 0 测试复跑（baseline_backup 6、digest_props 6、timing_flag 6 全过）记录在案。

## Findings

1. 🔴（owner_route=planner）`.github/workflows/` 无任何 workflow 引用
   `scripts/ci/check_migration_freeze.py`——tasks.md 2 验收条件「冻结门禁在 CI 运行」未达成，
   Requirement 3.3 的 CI_Gate 仅靠人工执行。
   - 为什么是问题：检查点是阶段推进的门禁，其验收项未满足不能放行；且冻结约束（禁新增双实现）
     在 CI 层面不成立，任何绕过基线的新增引用不会被自动拒绝。
   - 修复条件：Planner 修订任务树——为阶段 4「门禁收紧」任务（T-1796110856410-c592f59c）或新建
     Go/No-Go 任务显式加入 `.github/workflows/**` 白名单并接线 `check_migration_freeze.py`
     （no-new 模式）；接线合入并在 CI 实际运行一次后，本 finding 方可关闭，检查点重新走
     executor → reviewer 复评。
2. 🟡（owner_route=planner）`baseline_backup::verify_integrity` 用只读连接（mode=ro）执行
   `PRAGMA integrity_check`，对含 FTS5 影子表的库（messages_fts/sessions_fts/symbols_fts）必然
   误判 `IntegrityFailed`（attempt to write a readonly database）；默认参数下阶段 0 基线工具在
   生产数据根必然失败（本次采集已实证），备份本体经读写连接复核无损。
   - 为什么是问题：属已 closed 任务 T-1796109168740-d49b904c 的实现缺陷（相邻缺陷）；阶段 2
     零丢失校验复用该函数会重复踩中。
   - 修复条件：新建修复任务（或对该任务 reopen 追加 fix_defect），将备份副本校验改为读写连接，
     或在只读校验命中 FTS5 错误时 fail-closed 报告「校验方式不支持」而非判定备份损坏；带回归
     用例（含 FTS5 表的库）。

## 未覆盖路径

- 阶段 1 验收项（1.6GB 指纹 <1s、测试隔离、rel_path 拒绝、E_STAGE1_PREREQ_MISSING、开关回滚
  演练）属 T-1796109581653-f8252ce8，本检查点未覆盖（符合 tasks.md 分工）。

## Handoff 意向

- outcome=reviewer_blocked → daemon 固定路由 executor（追加 provenance-bound fix_defect）；
  两条 finding 的 owner_route=planner，executor 复查后应按 pre-cutover 桥接改交内部 Planner/
  治理维护路径，不得实施未冻结代码。
