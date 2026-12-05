# [ADR-S2] 任务 8 step 8.1 证据：split_governance（tasks.md 8.1）

- 任务：T-1796109724132-2490eaa8（[ADR-S2] 阶段 2：迁移执行、校验与切换）
- step：#0 / S-1796109724148-257f3690（tasks.md 8.1，依赖 7.1/7.2/7.4 已交付）
- 交付提交：a96507c0055a8a973785615ddc24b8f77ec9077f（master）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 触碰文件

| 文件 | 性质 |
| --- | --- |
| rust_ext/src/daemon/migration/split_governance.rs | 新增（step 白名单目标文件） |
| rust_ext/src/daemon/migration/mod.rs | 追加 `pub mod split_governance;`（声明接线，机械必要） |

## 验收对照（Requirements 4.1、4.2、12.8、15.12、16.6）

1. **旧库只读**（Req 4.1）：以 `ATTACH ... mode=ro` 打开旧库，物理不可写；
   测试实测迁移前后旧库文件字节 SHA-256 相等。
2. **workspaces 保留治理库**（Req 4.2）：workspaces 按「同 id + 旧七列」显式复制进
   governance.db（id 是复制列集首位，缺失即 fail-closed），随后追加 §5.1 十二列
   （幂等）；七列形态漂移（缺列）直接拒绝迁移。
3. **G 层复制、不改写任何治理行**（Req 12.8 前提 + §8.1）：一般 G 表按旧库
   `sqlite_master` 原 DDL 重建 + `SELECT *` 整行复制（列形态一致 → 8.2 摘要平价）；
   PK/rowid 保留。daemon 停机前提由 CLI 入口（8.4）门禁，本模块文档注明。
4. **O 层不迁移**（Req 16.6）：K/H/O 层表逐表记入 `skipped_tables`，不复制；
   测试断言新库无 symbols/defect_patterns/token_savings_ledger。
5. **未分类表 fail-closed**（Req 4.4）：阻断并列出表名；失败路径删除部分生成的
   `governance.db`/`-wal`/`-shm`（Windows 下先关连接再删文件）。
6. **init_authority_meta**：先原样复制旧 `authority_meta` 行（保留 db_uuid /
   restore_epoch，不重置恢复纪元），commit 后调 `AuthorityService::init_authority_meta`
   （幂等补齐）；旧库无该表时生成全新 CSPRNG db_uuid。
7. **schema_version 摘要平价特判**：旧库有该表时按旧库 DDL 重建并原样复制
   （legacy 形态 version INTEGER/applied_at/description 与 7.1 TEXT 形态不同；
   平价优先），唯一性收窄说明（Req 16.8）改由迁移证据承载
   `UNIQUENESS_NARROWING_NOTE`（`uniqueness_note_recorded=false`）；旧库无该表时
   保留 7.1 形态并记录收窄说明（=true）。

## 实现决策与披露（交 Planner 复核）

1. **authority_meta 层级缺口**：design §4.1 主库清单编制于该表落库前（阶段 1 才写入
   主库），7.2 分类常量未收录；本模块以 `GOVERNANCE_IDENTITY_EXTRA_TABLES` 特判归 G
   （依据 design §5.1 STRUCTURE AuthorityMeta/§6.6 与 tasks.md 8.1「调用
   init_authority_meta」的复制+初始化语义），并实测摘要平价。**建议 Planner 修订
   7.2 分类常量（把 authority_meta 补入 G 身份组）并在 8.2 verify 复用同一处理。**
2. **active 部分唯一索引延后**：spec 阶段 2 顺序为「复制 → 执行 §8.3 workspace 合并
   → 校验 §8.2」。合并计划应用（8.4 CLI 编排，经 7.4 确认门）填写 canonical_root/
   kind/status 后才可建索引（否则旧行 canonical_root 全空 + status 默认 active 必然
   冲突）。split 内 `DROP INDEX IF EXISTS idx_workspaces_active_root_scope`，8.4
   应用合并计划后经 `create_workspaces_active_unique_index` 重建。
3. `create_workspaces_active_unique_index` / `classify`/`list_tables` 复用 7.1/7.2
   产物；未编辑其文件。

## 测试证据

命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features
sqlite-bundled --lib daemon::migration`

```
test result: ok. 52 passed; 0 failed; 0 ignored; 0 measured; 2437 filtered out
```

（本 step 5 个新用例：happy path 含摘要平价逐表对照 + 旧库字节不变 + workspaces
同 id 同七列 + 追加列 + authority_meta 键值保留 + K/H/O 不迁移；未分类表清理；
目标已存在拒绝；无 schema_version/authority_meta 分支；id 与 FK 行完整。）
