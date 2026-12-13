# Stage1 提取：E5-task-7-10

处理文件数：23

## 已处理文件

- .design/architecture-adr-convergence/evidence/task7-executor-handoff-manifest.md
- .design/architecture-adr-convergence/evidence/task7-s7.1-schema-evidence.md
- .design/architecture-adr-convergence/evidence/task7-s7.2-classification-evidence.md
- .design/architecture-adr-convergence/evidence/task7-s7.3-merge-evidence.md
- .design/architecture-adr-convergence/evidence/task7-s7.4-plan-report-evidence.md
- .design/architecture-adr-convergence/evidence/task7-s7.5-props-evidence.md
- .design/architecture-adr-convergence/evidence/task7-s7.6-reasons-evidence.md
- .design/architecture-adr-convergence/evidence/task8-executor-handoff-manifest.md
- .design/architecture-adr-convergence/evidence/task8-s8.1-split-evidence.md
- .design/architecture-adr-convergence/evidence/task8-s8.2-verify-evidence.md
- .design/architecture-adr-convergence/evidence/task8-s8.3-b2-backup-evidence.md
- .design/architecture-adr-convergence/evidence/task8-s8.4-cli-entry-evidence.md
- .design/architecture-adr-convergence/evidence/task8-s8.5-config-switch-evidence.md
- .design/architecture-adr-convergence/evidence/task8-s8.6-zero-loss-evidence.md
- .design/architecture-adr-convergence/evidence/task9-executor-handoff-manifest.md
- .design/architecture-adr-convergence/evidence/task9-s9.1-graph-access-evidence.md
- .design/architecture-adr-convergence/evidence/task9-s9.2-resolve-evidence.md
- .design/architecture-adr-convergence/evidence/task9-s9.3-cross-db-gate-evidence.md
- .design/architecture-adr-convergence/evidence/task10-s10.1-delta-export-evidence.md
- .design/architecture-adr-convergence/evidence/task10-s10.2-delta-import-evidence.md
- .design/architecture-adr-convergence/evidence/task10-s10.3-rollback-window-evidence.md
- .design/architecture-adr-convergence/evidence/task10-s10.4-delta-roundtrip-props-evidence.md
- .design/architecture-adr-convergence/evidence/task10-s10.5-runbook-evidence.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
| --- | --- | --- | --- |
| （执行/验证记录，无独立功能点） | - | .design/architecture-adr-convergence/evidence/task7-executor-handoff-manifest.md | 任务 7（[ADR-S2] 阶段 2 治理库 schema 与迁移规划）六步交付清单，全部 commit 落 master，全量 2713 passed / 0 failed |
| governance.db schema（五张新增表 repos/workspace_aliases/projects/project_members/authority_meta、workspaces 追加 12 列且旧七列保留、active 行部分唯一索引、instance id 唯一索引、唯一性收窄记录） | 已实现 | .design/architecture-adr-convergence/evidence/task7-s7.1-schema-evidence.md | commit ebcd3b7（master），7 个单测全绿 |
| 表分类与迁移阻断检查（sqlite_master 动态清单、未分类表 fail-closed 阻断、defect_patterns/token_savings_ledger 固定归属、declared_but_absent 信息项） | 已实现 | .design/architecture-adr-convergence/evidence/task7-s7.2-classification-evidence.md | commit 516fd90（master），7 个单测全绿 |
| dedupe_legacy_workspaces 工作区合并纯函数（存活 id 选择、别名/tombstone 派生、dangling/test_residue/worktree/testcode 处置、确定性排序） | 已实现 | .design/architecture-adr-convergence/evidence/task7-s7.3-merge-evidence.md | commit 78f2079（master），migration 模块 42 测试全绿 |
| 迁移计划人读呈现与确认门（render_merge_plan 确定性渲染、E_PLAN_NOT_CONFIRMED fail-closed 确认门） | 已实现 | .design/architecture-adr-convergence/evidence/task7-s7.4-plan-report-evidence.md | commit ceccae8（master），5 个单测全绿；确认门为内存判定，RPC/CLI 接线归任务 8/11 |
| 合并计划属性测试（CP-20 完备 / CP-21 确定，64 场景 × 12 排列，固定 seed 可复现） | 已实现 | .design/architecture-adr-convergence/evidence/task7-s7.5-props-evidence.md | commit bd8ad7a（master），4 个属性测试全绿 |
| tombstone reason 定点用例（relative_path/path_missing/nested_scope/test_residue/dangling/worktree/testcode/alias_of 八类逐原因用例） | 已实现 | .design/architecture-adr-convergence/evidence/task7-s7.6-reasons-evidence.md | commit 64f8de1（master），8 个用例全绿 |
| （执行/验证记录，无独立功能点） | - | .design/architecture-adr-convergence/evidence/task8-executor-handoff-manifest.md | 任务 8（[ADR-S2] 阶段 2 迁移执行校验切换）六步交付清单；全量 2507 passed / 5 failed，5 个失败均披露为外部归属（stepless adjudicator 1 + role_worker schema 61/62 4），非本任务回归 |
| split_governance 治理库迁移执行（旧库 ATTACH ro 只读、G 层原 DDL 重建+整行复制、workspaces 同 id 旧七列平价+12 追加列、init_authority_meta、K/H/O 层禁入、失败清理部分文件） | 已实现 | .design/architecture-adr-convergence/evidence/task8-s8.1-split-evidence.md | commit a96507c（master），migration 模块 52 测试全绿；测试实测旧库文件字节 SHA-256 前后相等 |
| verify_governance_migration 迁移校验（G 层摘要逐位平价、integrity_check+foreign_key_check、新增表白名单、K/H/O 禁入、workspaces 旧七列例外校验、失败清理） | 已实现 | .design/architecture-adr-convergence/evidence/task8-s8.2-verify-evidence.md | commit 7a6b698（master），migration 模块 59 测试全绿 |
| B2 增量基线备份（VACUUM INTO 在线备份、integrity_check+G 层摘要基线、SHA-256 记录、E_B2_TARGET_EXISTS 基线不可变） | 已实现 | .design/architecture-adr-convergence/evidence/task8-s8.3-b2-backup-evidence.md | commit 5e318a2（master），4 个单测全绿 |
| 迁移正向编排入口 run_migrate_stage2（daemon 停机门禁 E_DAEMON_RUNNING→合并输入收集→合并计划→确认门→split→apply merge→verify→B2 九步串行编排） | 已实现 | .design/architecture-adr-convergence/evidence/task8-s8.4-cli-entry-evidence.md | commit e12e4e8（master），6/6 测试全绿含端到端用例；cw_cli.rs/daemon 派发接线不在白名单，披露为机械必要后续接入 |
| 回滚完整接线（cli.rs 回滚编排：停机→增量导出→导回→配置切回，解除 E_ROLLBACK_UNAVAILABLE 预留） | 部分实现 | .design/architecture-adr-convergence/evidence/task8-s8.4-cli-entry-evidence.md；.design/architecture-adr-convergence/evidence/task10-s10.3-rollback-window-evidence.md | 8.4 只交付 fail-closed 预留（E_ROLLBACK_UNAVAILABLE）；10.1-10.3 已交付导出/导回/窗口模块，但 10.3 仍注明「编排接线归 cli.rs 回滚接线任务（8.4 预留的解除点）」，本批文档未显示该接线已完成 |
| 阶段 2 配置切换与回退（switch_stage2_task_db/rollback_stage2_task_db 内存级 API + 文件级字节级备份 .stage2-backup 与恢复，E_STAGE_SWITCH_* 错误码族） | 已实现 | .design/architecture-adr-convergence/evidence/task8-s8.5-config-switch-evidence.md | commit dd127eb（master），config 模块 34/34 测试全绿（新增 6 个） |
| 迁移零丢失属性测试（CP-13 零丢失 / CP-15 外键完整，8 组 seed 随机数据集走完整编排） | 已实现 | .design/architecture-adr-convergence/evidence/task8-s8.6-zero-loss-evidence.md | commit 0c7b01d（master），2/2 测试全绿 |
| （执行/验证记录，无独立功能点） | - | .design/architecture-adr-convergence/evidence/task9-executor-handoff-manifest.md | 任务 9（[ADR-S2] 阶段 2 双库运行语义）三步交付清单；governance_store 17/17 全绿，跨库门禁扫描未登记违例 0 |
| 图谱库访问降级层 GraphAccess（mode=ro 探测、require_graph 门 E_GRAPH_UNAVAILABLE、治理操作不依赖图谱库、无跨库事务、图谱库禁治理外键守卫 E_GRAPH_FK_FORBIDDEN） | 已实现 | .design/architecture-adr-convergence/evidence/task9-s9.1-graph-access-evidence.md | commit 570b180a（master），governance_store 13/13 全绿（新增 6） |
| 别名与 tombstone 解析 resolve_workspace（Live/AliasResolved/Tombstoned/Missing 四态、别名链 ≤32 层、E_RESOLVE_ALIAS_CYCLE fail-closed、test_residue 来源标记、check_symbol_refs 图谱缺失不报错） | 已实现 | .design/architecture-adr-convergence/evidence/task9-s9.2-resolve-evidence.md | commit ebd5f02e（master），governance_store 17/17 全绿（新增 4） |
| 跨库 SQL 静态扫描门禁 check_cross_db_sql.py（动态解析表分类常量、SQL 字面量状态机提取、G+K 同现判定、文件级豁免登记、未登记违例 exit 1、内置 --self-test） | 已实现 | .design/architecture-adr-convergence/evidence/task9-s9.3-cross-db-gate-evidence.md | commit 6659df47（master）；首扫 3164 字面量/豁免 32/未登记违例 0/exit 0，self-test OK |
| 运行时跨库查询遗留收敛（fs_handlers.rs / query_compat_handlers.rs 拆分为治理/图谱两库查询并经 resolve 归并） | 部分实现 | .design/architecture-adr-convergence/evidence/task9-s9.3-cross-db-gate-evidence.md | B 类豁免 2 文件 6 处仅登记追踪（Req 4.7 收敛目标），明确待办交 Planner，建议立独立任务；门禁 scope 外未实施 |
| delta_export.rs 增量导出（daemon 停机门禁、wal_checkpoint(TRUNCATE)、B2 基线按主键/多重集比较、inserted/updated/deleted 三集合、排除五表、fail-closed 错误码族、确定性输出） | 已实现 | .design/architecture-adr-convergence/evidence/task10-s10.1-delta-export-evidence.md | commit ec493b7，16 测试全绿；其多重集份数缺陷后被 10.4 属性测试抓出并修复 |
| delta_import.rs 增量导回（stage0 哈希门禁、导入前备份、BEGIN IMMEDIATE 单事务、FK 拓扑排序、删→改→插保留原主键、sqlite_sequence 同步、摘要/投影/FK 三重校验、失败整体回滚、排除表混入拒绝） | 已实现 | .design/architecture-adr-convergence/evidence/task10-s10.2-delta-import-evidence.md | commit 9a36fcaa，11 测试全绿 |
| rollback_window.rs 24 小时回滚窗口（from_switch_record 窗口判定、边界即关闭 fail-closed、E_ROLLBACK_WINDOW_CLOSED 守卫、备份保留只读核验且从不删除文件） | 已实现 | .design/architecture-adr-convergence/evidence/task10-s10.3-rollback-window-evidence.md | commit 3f7351e8，8 测试全绿；本模块纯只读判定，不暂停窗口内任务写入 |
| CP-23 增量导回往返属性测试（100 迭代 LCG 固定 seed、摘要一致/workspaces 投影一致/FK 空/原主键保留/排除表隔离）及 delta_export 多重集份数缺陷修复 | 已实现 | .design/architecture-adr-convergence/evidence/task10-s10.4-delta-roundtrip-props-evidence.md | commit c7423906，1 passed（100 迭代 77s）；修复 compare_table 多重集超出份数未记 inserted 的缺陷并新增单测钉住 |
| 阶段 2 迁移运维手册 docs/design/migration-stage2-runbook.md（正向九步 M1-M9、Req 15.4 验收清单、回滚九步 R1-R9、Req 18.11 证据模板、13 个错误码速查） | 已实现 | .design/architecture-adr-convergence/evidence/task10-s10.5-runbook-evidence.md | commit 7a3c23fa，文档型步骤无代码改动；手册语义与 10.1/10.2/10.3/8.4/8.5 已交付代码逐一对照 |
