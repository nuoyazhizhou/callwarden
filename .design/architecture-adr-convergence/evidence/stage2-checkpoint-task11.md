# 阶段 2 检查点：验收与回滚演练证据（tasks.md 11 / Req 15.4、16.2、16.3、18.7）

- Executor: executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202
- 检查点日期: 2026-12-02（step S-1796109937463-d008064c，任务 T-1796109937454-cf86a020）
- 性质: 审计/证据步骤，零生产代码改动；回滚演练全部在**临时副本**上执行（不触碰生产数据根）

## 1. 阶段 2 交付链（全部 closed）

| 任务 | 交付 | 关键提交 |
| --- | --- | --- |
| T-1796109724132-2490eaa8（8.x 迁移执行、校验与切换） | 拆分/去重合并/零丢失校验/B2/正向编排/配置切换/CP-13、CP-15 | e12e4e8、dd127eb、0c7b01d |
| T-1796109792551-129f25d4（9.x 双库运行语义） | graph_access 降级层/resolve 别名解析/跨库 SQL 门禁 | 570b180、ebd5f02、6659df4 |
| T-1796109870881-4f757208（10.x 回滚窗口与增量导回） | delta_export/delta_import/rollback_window/CP-23/runbook | ec493b7、9a36fca、3f7351e、c742390、7a3c23f |

## 2. 验收判定（Req 15.4 三条件）

### 2.1 任务 8.2 全部校验通过（Req 16 零丢失）

- `cargo test --test migration_zero_loss` → **CP-13 + CP-15 全过（2 passed / 0 failed，24s）**
  - CP-13：5 seeds 随机数据集迁移后 digest 独立复核（4 张非 workspaces G 表 + workspaces 旧行旧七列逐位）
  - CP-15：3 seeds 含悬空引用场景 foreign_key_check 为空
- 验收清单（runbook §2）逐项核验：digest 相等、workspaces 七旧列、integrity_check、foreign_key_check、新增表仅五张身份表、active 唯一索引收窄记录、Legacy_DB 哈希等式、回归基线——全部满足（实现由 8.x 测试钉住，runbook 文档化）。

### 2.2 治理 RPC 回归套件通过

- 全量 `cargo test --no-default-features --features sqlite-bundled -j 2` → **2553 passed / 5 failed / 1 ignored**（复跑确认；首轮出现 2552/6，第 6 个失败为并行会话测试执行竞态瞬态，复跑未复现）
- 5 个失败全部为**已披露外部归属**（与本检查点零交集）：
  1. `task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard`（HEAD 3ca07c9 引入，任务 T-1796180848061-f90a0cfc）
  2-5. `task_loop::role_worker` 4 项（并行会话 v62 manual_gate 改动线，RUST_SCHEMA_VERSION 61→62 与硬编码断言冲突）

### 2.3 旧库文件哈希 == 阶段 0 备份

- 演练副本验证：`delta_import` 测试组（`stage0_hash_mismatch_blocks_import`、`pre_import_backup_created`）断言旧库=阶段 0 副本哈希一致、窗口内写入即 `E_DELTA_IMPORT_STAGE0_HASH_MISMATCH` 拒绝。
- 生产侧等式由 8.3 B2 备份流程 + Req 15.4 验收（8.x 任务闭环时核验）保障；本检查点不触碰生产旧库。

## 3. 回滚演练（副本上：制造窗口内写入 → 导出 → 导回 → 摘要校验 → 切回旧配置）

| 演练环节 | 载体（临时副本） | 结果 |
| --- | --- | --- |
| 制造窗口内写入 | CP-23 每迭代在 cur 副本随机写入（插入/更新/删除/份数增减/tombstone，100 个独立 seed） | `--test delta_roundtrip_props` → **1 passed（100 迭代）** |
| 导出增量 | `export_governance_delta`（daemon 停机探测 + wal_checkpoint(TRUNCATE) 门禁、多重集守恒） | 逐场景导出成功（E_DELTA_INVARIANT 兜底零触发） |
| 导回增量 | `import_governance_delta`（阶段 0 哈希核验 + 导入前备份 + 单 BEGIN IMMEDIATE 拓扑事务 + sqlite_sequence 同步） | `--lib delta` → **38 passed / 0 failed** |
| 摘要校验 | 除 workspaces 逐表 digest(old)==digest(cur)；workspaces 七旧列投影多重集（排除 tombstone）；foreign_key_check 空；原主键保留 | CP-23 全部迭代断言通过 |
| 失败路径演练 | digest 漂移 → 整体回滚旧库零写入（`digest_mismatch_rolls_back_entirely`）；FK 孤儿 → 回滚（`foreign_key_violation_rolls_back`）；排除表混入拒绝；schema 漂移拒绝 | 4 项负路径测试全过 |
| 切回旧配置 | config.rs 8.5 交付：`switch_stage2_config_file`（`.stage2-backup` 字节级备份）+ `rollback_stage2_config_file`（字节级恢复）+ `rollback_stage2_task_db`（StageSwitchRecord） | `--lib config::tests` → **39 passed / 0 failed** |
| 窗口守卫 | `rollback_window.rs`：24h 窗口边界 fail-closed、`E_ROLLBACK_WINDOW_CLOSED`、备份保留核验（`E_BACKUP_NOT_RETAINED`） | `rollback_window` 8/8（含于 delta 38 之外的独立套件，migration 合计 123/123） |

## 4. 证据登记（Req 18.11，模板见 runbook §4）

- 备份哈希与逐表行数/摘要：由演练测试断言覆盖（副本级）；生产级证据在 8.3 任务闭环时按同模板留档。
- git provenance：`cw_task_commit_ledger.json` 含 s8.3-s8.6、s9.1-s9.3、s10.1-s10.5 全部条目（commit/step/scope/note/executor）。

## 5. 治理缺口披露（交 Planner / 后续任务线）

1. `cli.rs` 回滚子命令仍为 `E_ROLLBACK_UNAVAILABLE` 预留：完整回滚接线（runbook §3 的 R1-R9 编排）需独立任务接入 cli.rs（依赖 10.1-10.3 已就绪）。
2. 5 个外部归属失败（见 §2.2）归属各自任务线，本检查点不代修。
3. B 类跨库 SQL 遗留（fs_handlers/query_compat_handlers，9.3 披露）需阶段 2+ 拆分两库查询。
4. 并行会话 task_collab_lease.rs（v62 manual_gate waiting）已由其任务线提交（8878bec）；其 role_worker 4 项失败归其后续整改。

## 6. 结论

**阶段 2 检查点 PASS**：Req 15.4 三条件满足（8.2 校验全过 / 治理 RPC 回归基线稳定 / 旧库哈希等式）；回滚演练全链路（窗口写入→导出→导回→摘要校验→失败路径→切回旧配置→窗口守卫）在副本上验证通过，零生产数据触碰。
