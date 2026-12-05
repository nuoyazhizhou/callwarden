# T-1796109870881-4f757208 / S-1796109870896-505eef78（10.2 delta_import.rs）执行证据

- Executor: executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202
- Commit: 9a36fcaa1888bc497e464cd5d8f2035f46ddd809
- 白名单: rust_ext/src/daemon/migration/delta_import.rs（新增）、rust_ext/src/daemon/migration/mod.rs（接线一行）

## 合同对照（tasks.md 10.2 / design §8.6.1 / Req 18.5-18.9、18.11）

| 合同要求 | 实现 |
| --- | --- |
| 18.5 旧库哈希==阶段 0 备份 | sha256_of_file 比对，不一致 → `E_DELTA_IMPORT_STAGE0_HASH_MISMATCH`（旧库被写入即拒绝） |
| 18.5 复制导入前备份 | std::fs::copy → pre_import_backup_path（已存在拒绝覆盖），记录其 SHA-256 入报告 |
| 18.6 单事务 | `BEGIN IMMEDIATE` 包裹全部应用与校验；FK 强制显式 OFF，一致性由 foreign_key_check 把关 |
| 18.6 外键拓扑顺序 | 旧库 `foreign_key_list` 建依赖图，Kahn 被引用表先处理，环 → `E_DELTA_IMPORT_FK_CYCLE` |
| 18.6 删→改→插、保留原主键 | 每表按 deleted → updated → inserted 应用；INSERT 显式写全列含主键 |
| 18.6 sqlite_sequence 同步 | cur 有记录的受影响表 UPDATE 旧库 seq；缺失且旧表 AUTOINCREMENT 时补插 |
| 18.7 摘要校验（除 workspaces） | 事务内 governance_table_digest(old) vs (cur) 实时重算 |
| 18.7 workspaces 七旧列 | id + `WORKSPACES_LEGACY_COLUMNS` 投影多重集比较（编码同 digest 语义），cur 侧排除 `kind='tombstone'` |
| 18.7 foreign_key_check 为空 | 违规行数入报告；>0 即整体失败 |
| 18.8 失败回滚不报部分成功 | 任一校验失败 → ROLLBACK、`report.passed=false` + failure_reason 逐表差异；应用 SQL 错误 → Err（已回滚） |
| 18.9 排除表不导回、列行数 | 增量混入排除表 → `E_DELTA_IMPORT_EXCLUDED_TABLE`；报告 `excluded_table_counts` 列出 cur 侧行数 |
| 18.11 逐表行数与摘要 | DeltaImportTableReport：inserted/updated/deleted + old_digest/cur_digest/digest_match |

## 关键实现决策与披露

- **多重集逐份删除**：`DELETE WHERE` 会删全部匹配行（份数语义错误），改为
  `DELETE … WHERE rowid IN (SELECT rowid … LIMIT 1)` 逐份限删；WITHOUT ROWID
  多重集表 fail-closed（`E_DELTA_IMPORT_WITHOUT_ROWID`，G 层无此形态，披露交 Planner 备案）。
- **WHERE NULL 安全**：全部 WHERE 用 `IS ?`（主键 NULL 重复是 SQLite 合法形态）。
- **workspaces tombstone**：窗口内新增 tombstone 行跳过写入（旧模型无 tombstone 概念），
  跳过数入 `workspaces_check.tombstone_skipped`；窗口内更新为 tombstone 的行仍按七旧列投影应用
  （超出合同范围的边缘情形，如实投影，摘要/投影校验兜底）。
- **配置不动**：本模块从不写配置；「回滚后配置指回旧库」由调用方/10.3 编排负责。

## 验收命令与结果

1. `cargo test ... --lib delta_import` → **11 passed / 0 failed**
2. `cargo test ... --lib migration` → **115 passed / 0 failed**
3. 全量 `cargo test ... -j 2` → **2544 passed / 5 failed**（5 个失败全部为已披露外部归属：
   stepless adjudicator 1 项 + role_worker schema 61/62 4 项；与本步零交集）

## 测试覆盖映射

| 测试 | 覆盖点 |
| --- | --- |
| import_applies_pk_delta_and_verifies | 主键表三类增量导回 + 摘要一致 + FK 空 |
| stage0_hash_mismatch_blocks_import | 18.5 哈希门禁 |
| pre_import_backup_created | 18.5 备份创建 + 哈希记录 + 覆盖拒绝 |
| import_applies_multiset_delta | 多重集份数差导回（逐份限删） |
| workspaces_import_projects_seven_columns_and_skips_tombstone | 七旧列投影 + tombstone 跳过 + 投影校验 |
| sqlite_sequence_is_synced | seq 同步 |
| digest_mismatch_rolls_back_entirely | 18.8 整体失败 + 回滚 + 旧库零写入 |
| foreign_key_violation_rolls_back | 18.7 FK 检查 + 回滚 |
| excluded_tables_counted_and_rejected_from_delta | 18.9 行数列出 + 排除表混入拒绝 |
| schema_mismatch_and_daemon_probe_fail_closed | schema 漂移 + daemon 停机门禁 |
| foreign_key_cycle_fails_closed | 拓扑环 fail-closed |
