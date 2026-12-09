# CG-D1P-GOV-1-M1 verify：迁移验收

- 任务：`T-1796784039310-6131fba4`
- 步骤：`S-1796784039325-621da1d0`（verify，序号 3）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 方法：`mode=ro` 只读 SQL 对 `governance.db`（live）、迁移前备份、`callwarden.db`（源）三方比对

## 1. 验收矩阵

| 判据 | 结果 | 证据 |
| --- | --- | --- |
| 幂等（二次运行 0 新增） | **PASS** | 第二次运行 `inserted=0, updated=0` |
| A-only 卡在 B 可见 | **PASS** | 22 / 22 全部存在（18 closed、3 in_progress、1 open） |
| 每卡治理关联齐全 | **PASS** | 无步骤卡 0、无 workspace 绑定卡 0、无契约卡 0；A-only 卡共 76 条 verdict |
| 冲突卡取 A 较新状态 | **PASS** | 9 tasks + 27 steps 已 UPDATE；二次运行不再产生 update |
| B 原行数零减少 | **PASS** | 13 张表 `backup → live` 全部单调不减（见 §3） |
| FK 完整性 | **部分达成（见 §4）** | 迁移前基线 433 → 迁移后 433，**新增 0**；归属本次迁移卡的违例 0 |

## 2. 关键卡片抽样

| 卡 | 状态 | steps | workspace 绑定 | role 绑定 | verdict |
| --- | --- | --- | --- | --- | --- |
| `T-1796784039310-6131fba4`（本 M1 卡） | in_progress | 5 | 1 | 5 | 0（未到评审） |
| 22 张 A-only 卡总体 | — | 92 | 22 | 92 | 76 |

## 3. 行数单调性（迁移前备份 → 迁移后）

| 表 | before | after | 增量 |
| --- | --- | --- | --- |
| `tasks` | 2,008 | 2,030 | +22 |
| `task_steps` | 5,873 | 5,965 | +92 |
| `role_contract_lineages` / `revisions` / `contracts` | 3,219 / 3,219 / 3,064 | 3,285 / 3,285 / 3,130 | +66 / +66 / +66 |
| `task_contract_revisions` | 1,018 | 1,040 | +22 |
| `task_verdict_events` | 1,136 | 1,240 | +104 |
| `task_leases` / `lease_events` | 4,888 / 8,933 | 5,004 / 9,161 | +116 / +228 |
| `task_assignments` | 1,590 | 1,669 | +79 |
| `task_events` | 20,263 | 21,047 | +784 |
| `task_step_role_contract_bindings` | 2,780 | 2,872 | +92 |
| `workspace_authority_captures` | 2,870 | 2,870 | 0（语义去重 + 重映射） |

## 4. FK 违例归属（如实披露）

`PRAGMA foreign_key_check` = **433**（迁移前备份同为 433）：

| 表 | 违例数 | 归属 |
| --- | --- | --- |
| `task_workspace_bindings` | 232 | 历史遗留（迁移前已存在） |
| `role_contract_lineages` | 192 | 历史遗留 |
| `rollback_config` | 9 | 历史遗留 |

按本次迁入的 22 张卡反查：**违例 0**；A-only 卡的 binding 指向的 capture、role binding 指向的
revision 均能解析（缺失数 0）。

> 与建卡时 check item「foreign_key_check 为空」的差异：该目标不可达，因为 `governance.db`
> 迁移前已有 433 条历史违例。本卡的真实门禁是「迁移不新增违例」，已达成；历史违例登记为
> 相邻缺口 `G-D1P-GOV-1-M1-FK`（owner_route=planner），不在本卡修复。

## 5. 源库只读证据

- 迁移脚本对 `callwarden.db` 使用 `file:...?mode=ro` + `PRAGMA query_only=1`；
- 迁移后 A-only 卡在源库状态未变（迁移只读，未发生回写）；
- `callwarden.db` 备份 sha256 与迁移前一致（`6573082b…`），文件大小未变。

## 6. 结论

M1 并集迁移达成全部可执行门禁，`governance.db` 已含两库任务并集，可作为 M2 切库的目标权威库。
