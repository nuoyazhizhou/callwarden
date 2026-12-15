# F-1 执行证据：baseline_backup verify_integrity FTS5 只读校验误判修复

任务：T-1796184267022-0300b0fc（S0 检查点 finding F-1 整改，parent=EPIC T-1796108999469-6b442af4）
执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202 / DeepSeek-V4.1-Flash
worktree：C:\git_work\callwarden-worker\runs\adr-fix-f1（分支 run/adr-fix-f1，基线 run/adr-s0-task1 @ 7ab9f76）

## 根因

`verify_integrity` 用 `open_readonly` 打开备份副本执行 `PRAGMA integrity_check`。
SQLite 对含 FTS5 影子表的库做完整性校验时需验证倒排索引，该路径需要写权限，
只读连接必然失败，消息为：
`unable to validate the inverted index for FTS5 table main.<t>: attempt to write a readonly database`
→ 健康库被误判为 `IntegrityFailed`（复现确认）。

## 修复（白名单：rust_ext/src/daemon/migration/baseline_backup.rs + rust_ext/tests/baseline_backup.rs）

1. `verify_integrity` 改用 `Connection::open`（读写连接）：备份副本是备份流程
   自产私有快照，读写安全；fail-closed 语义不变（真实损坏仍返回非 ok 消息，
   由 `backup_database` 判 `IntegrityFailed`）。
2. `backup_database` 中 `backup_sha256` 移到完整性校验**之后**计算：FTS5 校验
   可能写入副本（倒排索引验证），保证记录哈希与最终文件一致。

## 验证

- 新增回归 `fts5_database_backup_and_integrity_ok`（先红后绿）：
  红：`IntegrityFailed { messages: ["unable to validate the inverted index for FTS5 table main.docs_fts: attempt to write a readonly database"] }`
  绿：修复后 ok。
- 全套 `cargo test --no-default-features --features sqlite-bundled --test baseline_backup`：**7 passed; 0 failed**
  （含既有 `corrupted_backup_fails_closed` fail-closed 用例仍通过）。
- 全量 `cargo test --no-default-features --features sqlite-bundled`：**exit 0（全绿）**——
  cargo test 任一测试目标失败即非零退出；全部 lib 单测 + 集成测试 + doc-tests 编译并执行通过
  （运行目录 rust_ext/，2026-12-02，后台执行约 25 分钟）。
- 变更范围核验：`git status` 仅白名单 2 文件（+50/-3）。

## 相邻缺陷归属

finding F-1 为已 closed 任务 T-1796109168740-d49b904c 的 adjacent_defect
（introduced_by_change=false），本修复不改动该任务的原始交付语义（备份本体验收
「读写连接复核无损」与本修复一致）。
