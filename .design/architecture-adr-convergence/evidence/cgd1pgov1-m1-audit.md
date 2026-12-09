# CG-D1P-GOV-1-M1 audit：迁移收口核对

- 任务：`T-1796784039310-6131fba4`
- 步骤：`S-1796784039326-621e7010`（audit，序号 4）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 结论：P3（并集迁移）与 P4（冲突裁定）已按决策文档落地；`governance.db` 具备承接 M2 切库的数据完整性。

## 1. 决策条款对照

| 条款 | 落地情况 |
| --- | --- |
| P3 并集迁移（只增不删） | PASS：1763 行插入 + 36 行定向更新，无 DELETE；13 张表行数单调不减 |
| P4 冲突裁定（`created_at` 较新侧胜出、逐条披露） | PASS：`tasks` 9 / `task_steps` 27 采纳 A 侧较新状态并逐表记录；`task_assignments` 26 条同键差异保留 B，理由已披露 |
| P2 两库快照 | PASS：`m1-20261209_104119/`，sha256 已留痕 |
| 幂等 | PASS：二次运行 0/0 |

## 2. 硬门禁

| 门禁 | 结论 | 依据 |
| --- | --- | --- |
| D1 A-only 卡完整 | PASS | 22/22 可见；无步骤/绑定/契约卡 0；76 条 verdict |
| D2 冲突采纳 | PASS | 36 行 UPDATE，二次运行无残余 update |
| D3 B 零删除 / A 只读 | PASS | 行数单调不减；A `mode=ro` + `query_only`，文件大小未变 |
| D4 幂等 | PASS | 第二次运行 `inserted=0/updated=0` |
| D5 FK 完整性 | **PASS（口径修正）** | 迁移前 433 → 迁移后 433，新增 0；本批迁移卡归属违例 0 |

## 3. 与建卡 check item 的差异（如实披露）

建卡时写作「`PRAGMA foreign_key_check` 为空」，实查发现迁移前已有 **433** 条历史违例
（`task_workspace_bindings` 232 / `role_contract_lineages` 192 / `rollback_config` 9）。
本卡采用可达门禁「迁移不新增违例且本批卡归属违例为 0」，并登记：

- `G-D1P-GOV-1-M1-FK`：governance.db 历史 FK 违例 433 条，需独立治理卡（owner_route=planner）；
- 影响评估：这些违例对应历史卡（迁移前即存在），不阻塞 M2 切库；但 M2 验收应记录该基线，
  避免误判为切库引入。

## 4. 实现风险与已处置

| 风险 | 处置 |
| --- | --- |
| 自增主键碰撞（`task_events.event_id`） | 动态取主键列排除，SQLite 重新分配 |
| capture 语义重复导致 UNIQUE / FK 冲突 | 复合键去重，binding capture id 重映射（22 条） |
| 外键顺序（lineages → bindings） | 依赖排序后执行 |
| 失败残留 | 单事务 + rollback；两次失败后核验行数与备份一致再重跑 |

## 5. 红线核对

- 写入对象仅 `~/.callwarden/governance.db`（已声明）与 `~/.callwarden/backups/m1-20261209_104119/`；
- `callwarden.db` 只读；未改 `daemon.json`；未启停 daemon；未执行 `cw refresh --all`；
- 未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1 其它卡；未吸收 3 个无关 untracked。

## 6. 对 M2 的前置提示

- M2 切库前必须**再跑一次本脚本**（幂等增量），以纳入 M1 收尾步骤、M2 卡及其步骤；
- M2 验收基线：`tasks=2030+`、FK 违例=433（或经 M1-FK 治理后更低），不得更高；
- 回滚：保留 `m1-20261209_104119/`，可整库还原 `governance.db`。
