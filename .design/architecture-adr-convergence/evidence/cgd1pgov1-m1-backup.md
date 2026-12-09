# CG-D1P-GOV-1-M1 backup：迁移前整库备份

- 任务：`T-1796784039310-6131fba4`
- 步骤：`S-1796784039325-621cb004`（backup，序号 1）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 方式：Python `sqlite3.Connection.backup()`（SQLite 在线备份 API，与运行中 daemon 并发安全，含 WAL 内容）

## 1. 备份位置

```
C:\Users\wanpi\.callwarden\backups\m1-20261209_104119\
├── governance.db
└── callwarden.db
```

## 2. 文件与校验

| 文件 | 源大小 (bytes) | 备份大小 (bytes) | 备份 sha256 | 备份可读校验 |
| --- | --- | --- | --- | --- |
| `governance.db` | 78,401,536 | 78,405,632 | `43b774c37ee4a3186ff019f38b579cf806e3704f4e0da5d1f02b300d5257aba1` | `tasks=2008`、`task_steps=5873` |
| `callwarden.db` | 1,712,381,952 | 1,712,381,952 | `6573082bb69db0153480660fd6ae409aa0fe909dd26dc60f176e1b6d65c87777` | `tasks=1974`、`task_steps=5767` |

`callwarden.db` 的 `tasks` 比 `governance.db` 的 precheck 时点（1973）多 1 张：备份发生在 M1 卡创建之后
（M1 卡本身写入 `callwarden.db`，属预期）。

## 3. 迁移前健康基线

- `governance.db` 迁移前 `PRAGMA foreign_key_check` = **433 行**（历史遗留，迁移前即存在，非本卡引入）；
- 备份时两库均可通过 `mode=ro` 打开并执行计数查询，无损坏。

## 4. 回滚口径

- 迁移失败或验收不通过时：停止 daemon 依赖（本卡未切库，无需停止）→ 用本目录 `governance.db`
  覆盖 `~/.callwarden/governance.db` → 重新校验 sha256 与行数；
- `callwarden.db` 全程只读，未备份回滚需求（保留完整副本仅作用于整库灾难恢复）。
