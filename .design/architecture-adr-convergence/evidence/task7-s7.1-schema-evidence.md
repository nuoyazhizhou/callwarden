# [ADR-S2] 任务 7 step 7.1 证据：governance.db schema（tasks.md 7.1）

- 任务：T-1796109655764-397e91c8（[ADR-S2] 阶段 2：治理库 schema 与迁移规划）
- step：#0 / S-1796109655777-3a4245c8（tasks.md 7.1）
- 交付提交：ebcd3b77b577adc21c4ac05ed39fa77ec5a3f452（master）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 触碰文件

| 文件 | 性质 |
| --- | --- |
| rust_ext/src/daemon/governance_store/schema.rs | 新增（step 白名单目标文件） |
| rust_ext/src/daemon/governance_store/mod.rs | 新增（模块声明接线，机械必要） |
| rust_ext/src/daemon/mod.rs | 追加 `pub mod governance_store;`（接线，S1 任务 4.1/4.7 同类先例） |

## 验收对照（check_items / Requirements 4.5、5.2、5.7、10.9、16.5、16.8）

1. **五张新增表**（Requirement 16.5 白名单）：`repos`（含 `UNIQUE(owner_key, identity_key)`、
   `identity_key UNIQUE`、kind/data_class/status CHECK）、`workspace_aliases`
   （`UNIQUE(legacy_source, legacy_key)`、reason 七值 CHECK、FK→workspaces）、`projects`
   （name UNIQUE）、`project_members`（PK(project_id, repo_id)、双 FK）、`authority_meta`
   （key TEXT PRIMARY KEY）——全部按 design §5.1 结构定义，且 `GOVERNANCE_ADDED_TABLES`
   常量固化为后续迁移校验（8.2 新增表白名单检查）的单源。
2. **workspaces 追加列并保留旧列**（§8.2 / Requirement 16.3）：旧七列
   `name/root_path/created_at/is_active/description/active_task_id/runtime_policy`
   原样保留；§5.1 十二个新字段以追加列实现。两条路径：
   - 全新建库：`create_governance_schema` 一次性建表 + 索引 + schema_version；
   - 迁移路径：`append_workspaces_columns`（幂等，PRAGMA table_info 去重，12 列逐条
     ALTER TABLE ADD COLUMN）。
3. **active 行部分唯一索引**（Requirement 10.9）：`idx_workspaces_active_root_scope`
   `UNIQUE(canonical_root, scope_prefix) WHERE status = 'active'`；tombstone 行不受约束
   （别名行规范化后相同可共存，§8.2）。
4. **唯一性收窄记录**（Requirement 16.8）：`schema_version(version, note, applied_at)` 表 +
   `record_uniqueness_narrowing()`，note 全文见 `UNIQUENESS_NARROWING_NOTE` 常量。
5. **instance id 唯一性**：`idx_workspaces_instance_id` 部分唯一索引
   （`WHERE workspace_instance_id IS NOT NULL`），覆盖迁移路径 ALTER 无法带 UNIQUE 的
   SQLite 约束（已在模块文档披露，迁移工具 8.1 校验兜底）。

## 测试证据

命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features
sqlite-bundled --lib daemon::governance_store`

```
running 7 tests
test daemon::governance_store::schema::tests::test_record_uniqueness_narrowing ... ok
test daemon::governance_store::schema::tests::test_create_governance_schema_idempotent ... ok
test daemon::governance_store::schema::tests::test_repos_unique_owner_identity ... ok
test daemon::governance_store::schema::tests::test_active_partial_unique_index ... ok
test daemon::governance_store::schema::tests::test_create_governance_schema_creates_all_tables ... ok
test daemon::governance_store::schema::tests::test_workspace_aliases_reason_check ... ok
test daemon::governance_store::schema::tests::test_append_workspaces_columns_migration_path ... ok

test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 2456 filtered out
```

用例覆盖：建表齐全 + schema_version 写入（Requirement 16.8）、幂等二建、active 部分唯一
索引（active 拒重 / tombstone 共存）、repos UNIQUE(owner_key, identity_key)、
workspace_aliases reason CHECK 七合法值 + 非法拒绝、迁移路径追加列（12 列计数 + 幂等
0 列 + 旧列值不变 §8.2 + 追加列可写 + 索引建立）。

## 披露

- `governance_store/mod.rs` 与 `daemon/mod.rs` 的声明接线不在 step 白名单内，属新模块
  编译的机械必要（S1 任务 4.1 e36fee6 / 4.7 218e495 同类先例，reviewer 已接受）。
- 迁移路径 ALTER ADD COLUMN 不支持 UNIQUE/CHECK：kind/status 枚举在迁移路径由 DDL 默认
  值 + 迁移工具写入前校验兜底（tasks.md 8.1 范围），全新建库路径完整表达。
