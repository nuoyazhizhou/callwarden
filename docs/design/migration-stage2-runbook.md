# 阶段 2 迁移与回滚运行手册（Runbook）

> tasks.md 10.5；Requirements 15.4、15.9、18.11。依赖任务 8.5（config 切换/回滚）与
> 10.2（增量导回）已交付。目标形态：单库 `callwarden.db` → `governance.db` +
> `graph.db`（阶段 2 只拆治理库，图谱库为阶段 3 范围）。
>
> 本手册是**过程纪律与操作步骤**的唯一下沉文档；命令与错误码以 daemon 交付物为准
> （migration/cli.rs、delta_export.rs、delta_import.rs、rollback_window.rs、config.rs）。

## 0. 适用范围与不变量

- 所有迁移/回滚操作**只在 daemon 停机时执行**（Req 15.12、18.3）；
- 迁移工具对 Legacy_DB 只读（Req 15.12）；写目标只允许新建的 `governance.db`；
- 任何校验失败 → fail-closed 中止，**不切换配置、不报部分成功**（Req 16.7、18.8）；
- 备份保留承诺：B2 与阶段 0 备份保留至下一阶段验收通过（Req 15.11、18.10），任何工具
  从不删除备份文件。

## 1. 迁移步骤（正向：单库 → 治理库）

| 步骤 | 操作 | 依据 |
| --- | --- | --- |
| M1 | 确认 daemon 已停机（进程/socket 探测），未停机即中止（`E_DAEMON_RUNNING`） | 18.3 |
| M2 | 阶段 0 备份：`callwarden.db`、`registry.db`、`cas.db`、`global-cas.db` 经 SQLite online backup 复制，逐文件记录 SHA-256，`PRAGMA integrity_check` 必须为 `ok`，生成治理表摘要清单与 workspace 分布表 | 15.1 |
| M3 | 拆分治理表到新 `governance.db`（Layer_G 全部表 + 身份特判表），`workspaces` 只复制 id + 七旧列（name/root_path/created_at/is_active/description/active_task_id/runtime_policy） | 16.1-16.6 |
| M4 | 遗留 workspace 去重合并（bucket 分配 → 别名/终局 tombstone/悬空补建），注册表来源行顺延新 id | 17.x |
| M5 | 零丢失校验（见 §2 清单）；任一项失败 → 删除半成品 `governance.db` 及产物、不切换配置、输出逐表差异 | 16.7 |
| M6 | 校验全过、daemon 未启动前，对 `governance.db` 做 B2 在线备份（增量对比基线） | 18.4 |
| M7 | 切换配置到新库：写 `StageSwitchRecord`（含 switched_at=切换时刻），阶段 0 备份配置文件为 `.stage2-backup`；**不写旧库文件**（Req 15.8） | 15.8 |
| M8 | 启动 daemon，进入 **24 小时回滚窗口**（自 switched_at 起）；窗口内不暂停任务写入 | 18.2 |
| M9 | 治理 RPC 回归套件 + 全量测试通过；`Legacy_DB` 文件哈希仍等于阶段 0 备份哈希 | 15.4 |

## 2. 校验清单（阶段 2 验收，Req 16 / 15.4）

- [ ] 每张 Layer_G 表（除 `workspaces`）摘要：旧库 == 治理库（`governance_table_digest`）
- [ ] `workspaces` 旧行逐位存在（id + 七旧列不变，tombstone 只增不改）
- [ ] `PRAGMA integrity_check` == `ok`（`governance.db`）
- [ ] `PRAGMA foreign_key_check` 为空（`governance.db`）
- [ ] `governance.db` 新增表仅：repos / workspace_aliases / projects / project_members / authority_meta
- [ ] active 行部分唯一索引与唯一性收窄已记录（Req 16.8）
- [ ] `Legacy_DB` 文件 SHA-256 == 阶段 0 备份哈希
- [ ] 治理 RPC 回归套件通过；全量 `cargo test` 无新增失败

## 3. 回滚步骤（24 小时窗口内）

前置：`RollbackWindow::ensure_rollback_allowed_at` 放行（窗口关闭即
`E_ROLLBACK_WINDOW_CLOSED`，不再提供回滚路径——Req 18.10）。

| 步骤 | 操作 | 依据 / 工具 |
| --- | --- | --- |
| R1 | 确认 daemon 已停机（窗口内回滚同样要求停机） | 18.3 |
| R2 | 当前 `governance.db` 执行 `wal_checkpoint(TRUNCATE)`（busy 即中止） | delta_export |
| R3 | 导出治理增量：B2 为基线 vs 当前 `governance.db`，排除 repos/workspace_aliases/projects/project_members/authority_meta；记录逐表 inserted/updated/deleted 与 cur_digest | 18.4；`export_governance_delta` |
| R4 | 核验旧库哈希 == 阶段 0 备份哈希（窗口内旧库未被写入的证明），复制**导入前备份** | 18.5；`import_governance_delta` 前置 |
| R5 | 导回增量到旧库（单 BEGIN IMMEDIATE 事务；外键拓扑序；原主键保留；sqlite_sequence 同步；workspaces 只投影七旧列、窗口内新增 tombstone 跳过） | 18.6；`import_governance_delta` |
| R6 | 导回校验：除 workspaces 外逐表 digest(旧库) == digest(治理库)；workspaces 七旧列投影多重集一致（排除 tombstone）；`foreign_key_check` 为空；任一失败 → 整体回滚、`report.passed=false` 携带逐表差异，**不报部分成功**，配置保持指向治理库 | 18.7、18.8 |
| R7 | 排除表行数写入证据（内容随 `governance.db` 文件存档，不导回） | 18.9 |
| R8 | 配置切回旧库（`rollback_stage2_task_db` + `.stage2-backup` 字节级恢复），重启 daemon | 15.9 |
| R9 | 备份保留核验（B2 + 阶段 0 + 导入前备份在位，`E_BACKUP_NOT_RETAINED` 缺失即暴露）；窗口结束/验收通过后备份继续保留 | 18.10、15.11 |

## 4. 证据模板（Req 18.11）

每次迁移/回滚在 `.design/architecture-adr-convergence/evidence/` 留档，至少包含：

```markdown
# 阶段 2 迁移/回滚证据 <日期>
- 执行者 identity：<agent-id>/<instance>/<session>
- 阶段 0 备份 SHA-256：<callwarden.db/registry.db/cas.db/global-cas.db 各自>
- B2 SHA-256：<...>；导入前备份 SHA-256：<...>（回滚时）
- 阶段 2 切换记录：switched_at=<unix secs>（24h 窗口截止 = switched_at + 86400）
- 逐表增量（回滚）/逐表摘要（迁移）：
  | 表 | inserted | updated | deleted | old_digest | cur_digest | match |
  | --- | --- | --- | --- | --- | --- | --- |
- workspaces：投影行数（old/cur）、tombstone 跳过数、是否一致
- 排除表行数（repos/workspace_aliases/projects/project_members/authority_meta）
- integrity_check / foreign_key_check 结果
- git 提交哈希与步骤 provenance（见 cw_task_commit_ledger.json）
```

## 5. 错误码速查

| 错误码 | 触发 | 处置 |
| --- | --- | --- |
| `E_DAEMON_RUNNING` | daemon 未停机 | 停机后重试 |
| `E_DELTA_DB_MISSING` | B2/治理库/旧库缺失 | 核对备份路径 |
| `E_DELTA_CHECKPOINT_FAILED` | checkpoint busy | 确认无残留连接 |
| `E_DELTA_TABLE_MISSING` / `E_DELTA_SCHEMA_MISMATCH` | 缺表/schema 漂移 | fail-closed，联系 Planner |
| `E_DELTA_DUPLICATE_KEY` | 重复主键（NULL 主键重复） | fail-closed |
| `E_DELTA_INVARIANT` | 行集合守恒破坏 | 内部缺陷，禁止带病继续 |
| `E_DELTA_IMPORT_STAGE0_HASH_MISMATCH` | 窗口内旧库被写入 | 核查写入来源后重置基线 |
| `E_DELTA_IMPORT_BACKUP_TARGET_EXISTS` | 导入前备份已存在 | 换新路径，拒绝覆盖 |
| `E_DELTA_IMPORT_EXCLUDED_TABLE` | 增量混入身份表 | 防御失败，禁止导回 |
| `E_DELTA_IMPORT_FK_CYCLE` / `E_DELTA_IMPORT_WITHOUT_ROWID` | 拓扑环 / WITHOUT ROWID 多重集表 | fail-closed |
| `E_ROLLBACK_WINDOW_CLOSED` | 24h 窗口已结束 | 不再提供回滚路径（备份保留） |
| `E_BACKUP_NOT_RETAINED` | 必需备份缺失 | 保留承诺被破坏，立即上报 |
| `E_STAGE_SWITCH_*` / `E_ROLLBACK_UNAVAILABLE` | 配置切换/回滚接线 | 见 config.rs 与 cli.rs 预留说明 |
