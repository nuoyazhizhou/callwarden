# [ADR-S2] 任务 8 step 8.3 证据：B2 增量基线备份（tasks.md 8.3）

- 任务：T-1796109724132-2490eaa8
- step：#2 / S-1796109724148-25814cf0（tasks.md 8.3，依赖 8.2 已交付）
- 交付提交：5e318a2bbf186ea6a7d008d66b342d98f20ef57c（master）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 触碰文件

| 文件 | 性质 |
| --- | --- |
| rust_ext/src/daemon/migration/b2_backup.rs | 新增（step 白名单目标文件） |
| rust_ext/src/daemon/migration/mod.rs | 追加 `pub mod b2_backup;`（声明接线，机械必要） |

## 验收对照（Requirement 18.1 / design §8.6）

1. **时机**：迁移校验（8.2）通过后、daemon 以新配置启动前——函数文档写明前提，
   由 8.4 CLI 编排保证顺序。
2. **在线备份 API**：`VACUUM INTO`（S1 `baseline_backup` 阶段 0 同款先例——rusqlite
   `backup` 模块需 `backup` feature 而 Cargo.toml 不在冻结白名单；SQLite 官方视
   `VACUUM INTO` 为备份 API 等价物：读事务一致快照、不持写锁、产出完整可打开库）。
   在只读源连接上执行（目标文件不能被其他连接打开——初版在 dest 连接上执行触发
   database is locked，已修正）。
3. **integrity_check = ok**：备份后核验，失败删除部分生成的 B2 文件。
4. **G 层摘要基线可用性**：B2 与 governance.db 逐 G 表摘要一致（含治理身份特判表
   authority_meta）；不一致即失败并清理 B2。
5. **SHA-256 记录**（Req 18.1）：B2 文件字节 SHA-256 小写 hex + 字节数，随 report
   返回，供阶段 2 检查点证据与任务 10 保留规则。
6. **基线不可变**：B2 已存在拒绝覆盖（E_B2_TARGET_EXISTS）；治理库缺失拒绝
   （E_B2_BACKUP_FAILED）。
7. **增量语义可达成**：测试模拟窗口内治理写入后，B2 与当前 governance.db 在 tasks
   表摘要出现差异——为 Req 18.4 主键比较导出增量提供了基线前提。

## 测试证据

命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features
sqlite-bundled --lib daemon::migration::b2_backup`

```
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 2496 filtered out
```

（B2 创建+SHA-256+integrity+不含 K 层；已存在拒绝；治理库缺失拒绝；窗口写入后基线差异可检。）

## 披露

- `mod.rs` 声明接线（机械必要，S1 先例）。
- `VACUUM INTO` 替代 rusqlite `backup` 模块的偏差与理由同 S1 baseline_backup 模块
  文档，保持仓库内备份实现手法一致。
