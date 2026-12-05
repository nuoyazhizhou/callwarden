# T-1796109870881-4f757208 / S-1796109870896-505c838c（10.1 delta_export.rs）执行证据

- Executor: executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202
- Commit: ec493b796ca404ecf38b0c1a24fba0747a904a99
- 白名单: rust_ext/src/daemon/migration/delta_export.rs（新增）、rust_ext/src/daemon/migration/mod.rs（接线一行）

## 合同对照（tasks.md 10.1 / design §8.6.1 / Req 18.3、18.4）

| 合同要求 | 实现 |
| --- | --- |
| daemon 已停机门禁 | 入口先调用 daemon_probe（注入），失败 → `E_DAEMON_RUNNING` |
| wal_checkpoint(TRUNCATE) | `checkpoint_truncate`：rw 打开 cur 执行 PRAGMA wal_checkpoint(TRUNCATE)，busy!=0 → `E_DELTA_CHECKPOINT_FAILED` |
| 以 B2 为基线按主键比较 | `pragma_table_info` 取 pk>0 列（pk 序）；无声明主键 → 全部列多重集键，份数差即插入/删除、updated 恒空 |
| inserted/updated/deleted | `compare_table` 三集合：键不在 base → inserted；键仅在 base → deleted；键在两侧但整行规范编码不同 → updated |
| 排除五表 | `DELTA_EXCLUDED_TABLES`（repos/workspace_aliases/projects/project_members/authority_meta）从默认清单剔除；workspaces 保留在清单内 |
| 表清单来源 | 8 组 `LAYER_G_*` 常量 + `GOVERNANCE_IDENTITY_EXTRA_TABLES` − 排除集，排序去重 |

## 关键实现语义

- 更新判定使用与 `digest.rs` 同一套类型标签规范编码（同标签/字节序/长度前缀），保证「digest 相等 ⇔ 增量为空」等价关系（`identical_tables_yield_empty_delta_and_equal_digest` 测试钉住）。
- `DeltaValue` 无损可序列化：REAL 存 IEEE754 位模式、BLOB 存小写 hex、TEXT 必须 UTF-8（否则 `E_DELTA_TEXT_NOT_UTF8`）。
- 每表附当前治理库 `TableDigest`（`governance_table_digest`），供 10.2 导回校验（Req 18.7）与回滚证据（Req 18.11）。
- fail-closed：表缺失 `E_DELTA_TABLE_MISSING`（不静默当空表）、schema 漂移 `E_DELTA_SCHEMA_MISMATCH`、重复主键 `E_DELTA_DUPLICATE_KEY`（SQLite 非 INTEGER 主键允许 NULL 重复）、行集合守恒 `E_DELTA_INVARIANT`（base−删 == cur−插）。
- 输出确定性：inserted/updated/deleted 按编码排序。

## 验收命令与结果

1. `cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features sqlite-bundled -j 2 --lib delta_export` → **16 passed / 0 failed**
2. `cargo test ... --lib migration` → **104 passed / 0 failed**
3. 全量回归 `cargo test ... -j 2` → **2533 passed / 5 failed**（基线 2507/5 + 本步新增 16 + 既有新增；5 个失败全部为已披露外部归属：
   - `task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard`（HEAD 3ca07c9 引入，任务 T-1796180848061-f90a0cfc）
   - `role_worker` 4 项（并行会话未提交脏改动 sqlite_query.rs 将 RUST_SCHEMA_VERSION 提到 62，断言硬编码 61）
   与本步零交集。）

## 测试覆盖映射

| 测试 | 覆盖点 |
| --- | --- |
| pk_table_detects_insert_update_delete | 主键表三类增量（键 2 为更新非删除） |
| no_pk_table_uses_multiset_key | 多重集份数差；updated 恒空 |
| type_change_is_detected_as_update | INTEGER 1 vs TEXT '1' |
| real_change_is_update_and_encoding_distinguishes_zero_sign | REAL 变化 + 编码层 ±0.0 区分（SQLite 存储会归一化 -0.0，DB 层不可构造） |
| blob_and_null_roundtrip | BLOB hex / NULL 无损 + digest 独立证实差异 |
| identical_tables_yield_empty_delta_and_equal_digest | 换序重插：增量空 ⇔ 摘要相等 |
| daemon_running_probe_blocks_export | Req 18.3 停机门禁 |
| missing_db_file_fails_closed / missing_table_fails_closed | 文件/表缺失 fail-closed |
| schema_mismatch_fails_closed | 列集合漂移 |
| duplicate_pk_fails_closed | NULL 主键重复 |
| wal_mode_cur_exports_cleanly | WAL 模式 + checkpoint 路径 |
| excluded_tables_are_not_compared | repos 窗口内变化不进报告 |
| default_entry_compares_all_g_tables_present | 默认清单缺表 fail-closed（不静默） |
| delta_table_names_excludes_identity_tables | 清单排除集 + workspaces 在列 + 排序去重 |
| digest_reflects_delta | 摘要行数/内容随增量变化 |

## 披露（交 Planner 侧）

- `updated` 的 count 循环用 `cur.count.min(base.count)`，主键模式恒为 1；多重集模式键即整行走不到该分支——语义冗余但无害。
- 默认清单缺表即 fail-closed（`default_entry_compares_all_g_tables_present` 证实）：生产数据根若尚未建齐全部 G 层表，导出会显式失败——符合「不静默」纪律，runbook（10.5）需写明。
