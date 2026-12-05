# [ADR-S2] 任务 7 step 7.2 证据：表分类与迁移阻断检查（tasks.md 7.2）

- 任务：T-1796109655764-397e91c8
- step：#1 / S-1796109655777-3a448658（tasks.md 7.2）
- 交付提交：516fd90acefd4ca5a2cd81db99b130fcec9533a3（master）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 触碰文件

| 文件 | 性质 |
| --- | --- |
| rust_ext/src/daemon/migration/table_classification.rs | 新增（step 白名单目标文件） |
| rust_ext/src/daemon/migration/mod.rs | 追加 `pub mod table_classification;`（声明接线，机械必要） |

## 验收对照（Requirements 4.3、4.4、4.10）

1. **Req 4.3 从 sqlite_master 生成清单**：`list_tables(conn)` 从实际库
   `sqlite_master`（type='table'，排除 `sqlite_%` 内部表）生成用户表清单；
   `classify_database(conn)` 逐表与 design §4.1 分组常量对照。
2. **Req 4.4 未分类表阻断**：`ClassificationReport.unclassified` 非空 ⇒
   `is_migration_allowed() = false`；`blocking_summary()` 输出逐表阻断说明供迁移计划
   与证据上报。fail-closed：宁可阻断也不猜测归属。
3. **Req 4.10 固定归属**：`defect_patterns` / `defect_fixes` 归 H（LAYER_H），
   `token_savings_ledger` 归 O（LAYER_O）——design §4.1 与 §12 U-05 待确认项的最终
   归属随本模块固化为单源常量。
4. **完整性**：design §4.1 四层 8+4+1+1 个分组合并为分类单源；单测
   `test_design_4_1_groups_have_no_duplicates` 保证清单互斥且无重复（同名表重复归类
   会掩盖冲突）。
5. **声明缺席信息项**：`declared_but_absent` 收录 §4.1 已收录但实际库不存在的表
   （信息项，不阻断）——迁移工具 8.x 用它对照 G 层摘要范围。

## 测试证据

命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features
sqlite-bundled --lib daemon::migration::table_classification`

```
running 7 tests
test daemon::migration::table_classification::tests::test_classify_requirement_4_10_fixed_layers ... ok
test daemon::migration::table_classification::tests::test_classify_unknown_and_degenerate ... ok
test daemon::migration::table_classification::tests::test_design_4_1_groups_have_no_duplicates ... ok
test daemon::migration::table_classification::tests::test_empty_database_report_is_allowed ... ok
test daemon::migration::table_classification::tests::test_list_tables_excludes_sqlite_internal ... ok
test daemon::migration::table_classification::tests::test_classify_database_allows_known_tables_and_reports_absent ... ok
test daemon::migration::table_classification::tests::test_classify_database_blocks_unclassified ... ok

test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 2463 filtered out
```

## 披露

- `migration/mod.rs` 声明接线不在 step 白名单内，属新模块编译的机械必要（S1 任务
  4.1/4.7 先例）。
- 只读性：模块只执行 SELECT/PRAGMA，不写任何表（读不锁原则）。
