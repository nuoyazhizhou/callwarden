# T-1796109870881-4f757208 / S-1796109870896-506095bc（10.5 runbook）执行证据

- Executor: executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202
- Commit: 7a3c23fa3424d38fcdac790ae64a2900c615a967
- 白名单: docs/design/migration-stage2-runbook.md（新增）

## 合同对照（tasks.md 10.5 / Req 15.4、15.9、18.11）

| 合同要求 | 手册落点 |
| --- | --- |
| 15.4（阶段 2 验收：Req 16 全过 + RPC 回归 + Legacy_DB 哈希等式） | §2 校验清单八项（含 `Legacy_DB SHA-256 == 阶段 0 备份`、治理 RPC 回归、全量测试基线） |
| 15.9（验收失败回滚=恢复先前配置路径并重启） | §3 回滚步骤 R6（配置保持治理库）→ R8（`rollback_stage2_task_db` + `.stage2-backup` 字节级恢复 + 重启） |
| 18.11（逐表行数+摘要入证据） | §4 证据模板：逐表 inserted/updated/deleted + old/cur_digest + workspaces 投影 + 排除表行数 + 备份哈希 + switched_at |
| 依赖 8.5、10.2 | 引用 config.rs `StageSwitchRecord`/`rollback_stage2_task_db`、delta_export/delta_import 交付物与错误码 |

## 手册结构

1. §0 适用范围与不变量（停机操作、只读旧库、fail-closed、备份保留承诺）
2. §1 正向迁移九步（M1-M9，含 24h 窗口开启与 15.4 验收）
3. §2 验收校验清单（Req 16 逐项 + 15.4 哈希等式）
4. §3 回滚九步（R1-R9：窗口守卫 → checkpoint → 导出 → 哈希核验+导入前备份 → 单事务导回 → 六项校验整体回滚 → 排除表存档 → 配置切回 → 备份保留核验）
5. §4 Req 18.11 证据模板
6. §5 错误码速查（13 个：迁移侧 7 + 导入侧 5 + 窗口/备份 2 + 配置接线指引）

## 与交付物的一致性核验

- 窗口语义、错误码、步骤编排均取自本任务已交付代码（rollback_window.rs / delta_export.rs / delta_import.rs）与 8.4/8.5 的 cli.rs/config.rs 预留（E_ROLLBACK_UNAVAILABLE 接线归后续任务，手册 §5 注明）。
- workspaces 七旧列、排除五表、tombstone 跳过等语义与 10.1/10.2 实现逐一对照。

## 本步骤无代码改动

文档型步骤：无测试影响；全量基线沿用 s10.4 结果（2553 passed / 5 failed，失败全部为已披露外部归属）。
