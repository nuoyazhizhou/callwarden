# [ADR-S2] 任务 8 step 8.2 证据：verify_governance_migration（tasks.md 8.2）

- 任务：T-1796109724132-2490eaa8
- step：#1 / S-1796109724148-2580e314（tasks.md 8.2，依赖 8.1、1.6 已交付）
- 交付提交：7a6b6984dbfab9d14217237b0cdd717e3bafb4ff（master）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 触碰文件

| 文件 | 性质 |
| --- | --- |
| rust_ext/src/daemon/migration/verify.rs | 新增（step 白名单目标文件） |
| rust_ext/src/daemon/migration/mod.rs | 追加 `pub mod verify;`（声明接线，机械必要） |
| rust_ext/src/daemon/migration/split_governance.rs | `SplitError::new` 改 `pub(crate)`（verify.rs 构造错误的机械必要，adjacent 披露） |

## 验收对照（design §8.2 / Requirements 16.2、16.3、16.4、16.5、16.7）

1. **G 层摘要逐位相等**（§8.2 第 1 步 / Req 16.2 只读）：`governance_table_digest`
   逐表对照（除 workspaces）；`authority_meta` 例外——init 幂等补齐键不改写旧行，
   以「旧行 (key,value) 超集原样存在」校验替代摘要相等（防 init 新增键破坏平价，
   不重置 db_uuid/restore_epoch）。
2. **integrity_check = ok + foreign_key_check 为空**（§8.2 第 2-3 步）。
3. **新增表白名单**（Req 16.5）：非法新增 = 旧库没有 ∧ §4.1 未分类 ∧ 非五张新增表
   ∧ 非治理身份特判；`schema_version`（§4.1 收录的 G 层规则表，7.1 形态）合法。
4. **K/H/O 层表不得出现在新库**（Req 16.7/16.6）。
5. **workspaces 例外校验**（Req 16.3 / §8.2 尾注）：逐行同 id、旧七列值原样不变
   （类型标记渲染避免 NULL/整数/文本混排歧义）；`display_root` 应用后不得为空
   （初始值取自 root_path）。
6. **失败清理**（Req 16.4）：`verify_governance_migration_checked` 失败时关闭连接并
   删除部分生成的 governance.db/-wal/-shm，返回结构化失败清单。
7. **只读性**（Req 16.2）：两个连接均 READ_ONLY；测试实测旧库文件 SHA-256 前后不变。

## 测试证据

命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features
sqlite-bundled --lib daemon::migration`

```
test result: ok. 59 passed; 0 failed; 0 ignored; 0 measured; 2437 filtered out
```

（本 step 7 个新用例：split+merge 应用后 PASS；篡改治理行 → DigestMismatch；非法
新增表；悬空外键 → ForeignKeyViolations；workspaces 旧列漂移/display_root 空/缺失行；
失败删除部分文件；两库只读。）

## 披露

- `split_governance.rs` 的 `SplitError::new` 改 `pub(crate)` 为 verify.rs 构造错误的
  机械必要（同模块内类型共享），已在 changes-json 之外的 commit 中披露。
- 摘要平价的顺序契约：verify 在合并计划应用（display_root/canonical_root 已填写、
  workspace_aliases 已写入）之后调用；8.6 端到端测试将串起 split→apply→verify 全序。
