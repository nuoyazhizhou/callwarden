# CG-D1P-FTS implement：生产 graph.db 建 FTS5 并回填

- 任务：`T-1796686658959-3ffdd30c`「[ADR-S3] CG-D1P-FTS：生产 graph.db 建 FTS5」
- 步骤：`S-1796686658981-414c9fa4`（implement，序号 1）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 脚本：`cgd1p_fts_build.py`

## 1. 备份（写操作前）

| 项 | 值 |
| --- | --- |
| 备份路径 | `C:\Users\wanpi\.callwarden\backups\graph.db.pre-fts-20261208_074632` |
| 备份大小 | 17,408,000 B |
| 备份 SHA-256 | `38304578568EAC7841176B87A70D4D2B85F1E3E20833FF5BD688F596BF172ADC` |
| 与写前 hash 比对 | **一致**（脚本内校验通过，失败即中止） |

备份在 daemon 停止、`journal_mode=delete` 且无 `-wal/-shm` 的状态下复制，为一致快照。

## 2. 执行序列（脚本输出）

```text
=== before ===
graph.db size=17408000 sha256=38304578568eac7841176b87a70d4d2b85f1e3e20833ff5bd688f596bf172adc
daemon pid: 24168
daemon stopped
backup: ...\backups\graph.db.pre-fts-20261208_074632 size=17408000 sha256=3830457856...
autostart: True
ping ok: True pid=13136
graph-model repo list rc: 1
✗ Subcommand 'graph-model' failed: E_GOVERNANCE_DB_UNAVAILABLE: 治理库读写失败: no such table: repos
=== after ===
graph.db size=29122560 sha256=660b87040f266bf084db7fa89ebc80b7e130232e2ec4bf74b83ba29b129c611a
```

## 3. 触发路径与结果

- 使用 `cw graph-model repo list` 触发 daemon 的**可写** `Connection::open(graph.db)` →
  `BlobStore::open_with_schema()` → `ensure_graph_schema()`；
- `graph_fts_state` 无标记 ⇒ 自动执行 `rebuild_blob_symbols_fts()`；
- graph.db 体积 17,408,000 → 29,122,560 B、SHA-256 变更，证明 schema/索引已写入；
- **RPC 最终返回 rc=1**：`graph_model.repo.list` 随后查治理库 `repos` 表，而当前任务库
  （`callwarden.db`，本卡前置决定）是 legacy schema，无 `repos` 表 ⇒ 该 RPC 在**图谱写入完成之后**
  才失败。失败不影响已完成的 FTS 建表/回填（见 §4 实测）。

## 4. 建表结果（`mode=ro` 实测）

| 检查 | 结果 |
| --- | --- |
| 表总数 | 24 → **30** |
| 新增表 | `blob_symbols_fts`、`blob_symbols_fts_config`、`blob_symbols_fts_data`、`blob_symbols_fts_docsize`、`blob_symbols_fts_idx`、`graph_fts_state` |
| 新增触发器 | `blob_symbols_fts_ai`、`blob_symbols_fts_ad`、`blob_symbols_fts_au` |
| `graph_fts_state` | `('blob_symbols_fts', 25166, 1796687198.783196)` |
| `blob_symbols` 行数 | 25,166（未变） |
| `SELECT COUNT(*) FROM blob_symbols_fts` | **25,166**（与源表一致） |

## 5. 只读幂等验证（关键机制）

对 graph.db 以 `mode=ro` 重放 `ensure_graph_schema` 的两条 DDL：

```text
readonly ensure-schema idempotent: OK
marked: (25166,)
```

⇒ 之后只读读路径（`metrics_handlers` / C2 search / 符号正文）调用 `ensure_graph_schema`
不再因 `CREATE VIRTUAL TABLE` 失败而 fail-soft / 回落；`graph_fts_state` 有标记时也不会重复回填。

## 6. 不变性

| 对象 | 值 | 判定 |
| --- | --- | --- |
| `cas.db` | `5A571FC8FA76…E7EC355A` | 未变 |
| 备份 `graph.db.pre-fts-20261208_074632` | `38304578568E…F172ADC` | 与写前一致 |
| `blob_symbols` / `snapshots` / `paths` | 25,166 / 1 / 1,479 | 未变（仅新增 FTS 对象） |

## 7. 披露（重要）

`graph_model.*` RPC 在本卡前置（`task_db_path=callwarden.db`）下不可用：
治理 schema（`repos`、`workspaces.repo_id/scope_prefix`）只在 `governance.db` 中，
而 `resolve_authority_task_db_path()` 现指向 legacy `callwarden.db`。

- 这是**任务库/治理库 schema 分裂**的既有问题，不是本卡引入：
  本卡前置部署前，运行中的 daemon 同样以 `CW_DAEMON_TASK_DB=callwarden.db` 启动（D2 回滚脚本），
  同一 RPC 同样失败；
- 影响：`cw graph-model snapshot build`（全量重建索引，G-D1-3）无法执行，需先解决 schema 归属；
- 本卡只负责 FTS 生产落地，已在 §4/§5 证明目标达成；
- 建议登记 **G-D1P-GOV-1**（owner_route=planner）：治理 schema 与任务库统一方案（迁移 `repos/workspaces` 扩展列进
  `callwarden.db`，或把任务卡迁移进 `governance.db`），避免「卡片可见」与「治理 RPC 可用」二选一。

## 8. 红线核对

- 写前已备份且 hash 复核；未删除任何库文件（备份保留）；
- 未改 legacy `callwarden.db` / `cas.db`；
- 未触碰 EPIC；未 claim D1/D3。
