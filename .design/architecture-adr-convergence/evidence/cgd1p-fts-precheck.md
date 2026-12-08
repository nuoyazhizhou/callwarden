# CG-D1P-FTS precheck：生产 graph.db 建 FTS5 基线

- 任务：`T-1796686658959-3ffdd30c`「[ADR-S3] CG-D1P-FTS：生产 graph.db 建 FTS5」
- 步骤：`S-1796686658981-4149e020`（precheck，序号 0）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 性质：**只读核验 + 备份准备**（`mode=ro` 查询 + 文件清点），本步尚未建 FTS、未写 graph.db

## 1. 库文件基线

| 项 | 实测 |
| --- | --- |
| 路径 | `C:\Users\wanpi\.callwarden\graph.db` |
| 大小 | 17,408,000 B |
| SHA-256 | `38304578568EAC7841176B87A70D4D2B85F1E3E20833FF5BD688F596BF172ADC` |
| journal_mode | `delete`（**无 `-wal` / `-shm` 旁文件** ⇒ 直文件拷贝即一致快照，前提是 daemon 停止写入） |
| mtime | 2026-12-06 08:43:27 |

## 2. Schema 现状（24 张表，无 FTS）

```text
archived_files, blob_imports, blob_parses, blob_raw_calls, blob_symbols, blobs,
call_versions, comments, defect_fixes, defect_patterns, file_symbol_versions,
file_versions, git_oid_cache, overlay_entries, paths, resolution_scopes,
resolved_edges, snapshot_entries, snapshots, sqlite_sequence,
symbol_embeddings, symbol_rationale, symbol_summaries, test_runs
```

- `blob_symbols_fts`：**不存在**
- `graph_fts_state`：**不存在**
- `blob_symbols_fts_ai/ad/au` 触发器：**不存在**

## 3. 数据量基线（决定回填成本与验收口径）

| 表 | 行数 |
| --- | --- |
| `snapshots` | 1 |
| `paths` | 1,479 |
| `snapshot_entries` | 1,473 |
| `overlay_entries` | 6 |
| `blobs` | 1,476 |
| `blob_parses` | 1,476 |
| **`blob_symbols`** | **25,166** |
| `blob_raw_calls` | 189,744 |
| `resolved_edges` | 0 |

⇒ FTS 回填源行数应为 **25,166**（`graph_fts_state.source_rows` 期望值）。

## 4. 目标 schema（源码口径，`graph_store/schema.rs:393-440`）

```sql
CREATE VIRTUAL TABLE blob_symbols_fts USING fts5(
    name, local_qualified_name, signature,
    content='blob_symbols', content_rowid='rowid', tokenize='trigram'
);
CREATE TRIGGER blob_symbols_fts_ai AFTER INSERT ON blob_symbols ...;
CREATE TRIGGER blob_symbols_fts_ad AFTER DELETE ON blob_symbols ...;
CREATE TRIGGER blob_symbols_fts_au AFTER UPDATE ON blob_symbols ...;
CREATE TABLE graph_fts_state(index_name TEXT PRIMARY KEY, source_rows INTEGER NOT NULL, rebuilt_at REAL NOT NULL);
```

- `ensure_graph_schema()` 在 `graph_fts_state` 无标记时自动调用 `rebuild_blob_symbols_fts()`；
- 该函数写 `graph_fts_state(blob_symbols_fts, rows, now)`，后续写入由三触发器同步；
- **触发路径**：daemon `graph_model.*` RPC 以可写 `Connection::open` 打开 graph.db 后调用
  `BlobStore::open_with_schema()`（`handlers/graph_model.rs:147-171`），首次即可完成建表 + 回填；
- 只读路径（`metrics_handlers.rs:259` 的 `SQLITE_OPEN_READ_ONLY`）在建表完成且 `graph_fts_state`
  有标记后，`IF NOT EXISTS` 全部短路，`ensure_graph_schema` 将幂等通过 —— 这是 A3 K 层计数
  不再 fail-soft 的前提。

## 5. 实施与备份计划（下一步）

1. 停 daemon（`journal_mode=delete`，停写后文件即一致）；
2. 复制 `graph.db` → `~/.callwarden/backups/graph.db.pre-fts-20261208_<ts>`，复核 SHA-256；
3. 重新启动 daemon（配置驱动，`task_db_path=callwarden.db`）；
4. `cw graph-model repo list` 触发可写 `ensure_graph_schema` + `rebuild_blob_symbols_fts`；
5. 若失败：停 daemon → 用备份覆盖回 `graph.db`（不删除）→ 重启 → 记录失败原因。

## 6. 验收口径（test 步）

| 检查 | 期望 |
| --- | --- |
| `sqlite_master` 新表 | `blob_symbols_fts`（虚表）+ 5 张 FTS 影子表 + `graph_fts_state` |
| 触发器 | `blob_symbols_fts_ai/ad/au` 三个 |
| `graph_fts_state` | 1 行：`index_name=blob_symbols_fts`、`source_rows=25166` |
| FTS 行数 | `SELECT COUNT(*) FROM blob_symbols_fts` = 25,166（external-content 读源表） |
| ASCII MATCH | `WHERE blob_symbols_fts MATCH 'query_graph_search'` > 0，且与 `LIKE '%query_graph_search%'` 集合一致 |
| CJK / 短词 | <3 字符或 CJK 由 `query_graph_search` 内部 LIKE 回退承接，结果非空 |
| 只读路径 | `cw status` 的 `files` 由 legacy 2301 切到 K 层计数（预期 1479 量级） |
| 不变性 | `blob_symbols` / `snapshots` / `paths` 行数不变；`cas.db` hash 不变 |

## 7. 红线

- 写操作前必须有 `backups/` 备份且 hash 复核；
- 禁止删除任何库文件（含备份）；
- 不改动 legacy `callwarden.db` / `cas.db`；
- 不触碰 EPIC `T-1796108999469-6b442af4`；D1/D3 不 claim。
