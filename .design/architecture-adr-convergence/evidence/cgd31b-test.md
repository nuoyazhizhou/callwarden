# CG-D3-1b test：wal_checkpoint 不建空库（C1-C4）

- 任务：`T-1796780999200-8c893220`
- 步骤：`S-1796780999213-8d502b3c`（test，序号 2）
- Executor：`executor-adr-s3`
- 时间：2026-12-09
- 命令目录：`c:\git_work\callwarden\rust_ext`

## 1. 用例与结果

| 命令 | 结果 | 覆盖 |
| --- | --- | --- |
| `cargo test --lib wal_checkpoint` | **4 passed / 0 failed** | C1 新增 `wal_checkpoint_missing_db_errors_without_creating_file`；C2 既有 3 个 checkpoint 用例（`current_query_db_path_tracks_published_snapshot` 等）不回归 |
| `cargo test --lib snapshot` | **206 passed / 0 failed** | 编译期 0 error；`snapshot_state` 冷加载用例一并通过（与 D3-1a 共用一次构建） |

## 2. C1 断言要点

```text
tempdir/absent.db（不存在）
  → wal_checkpoint_passive(path)
  → Err 且 starts_with("db_missing")
  → assert!(!path.exists())   // SQLite 未被触发建库
```

- 修复前该路径会 `Connection::open` 建出 0 字节文件（阶段 3 §19.3 实测长成 ~77KB 空 schema 库）；
  修复后**不打开任何连接**，直接返回错误，由 `get_store_or_load` 的
  `ensure_codegraph_db_present` 转换为 `codegraph_db_unavailable` 并 fail-closed。

## 3. C2 不回归

- 文件存在时 `wal_checkpoint_passive` 行为不变：`PRAGMA wal_checkpoint(PASSIVE)` 后返回 Ok，
  失败仍只向上返回错误字符串、由调用方 `let _ =` 忽略（仅 WARN），不改变发布语义。
- 打开方式改为 `SQLITE_OPEN_READ_WRITE | SQLITE_OPEN_NO_MUTEX`（无 `SQLITE_OPEN_CREATE`），
  对已存在库的 checkpoint 结果无差异。

## 4. 未运行项

- 未对生产 `graph.db` / `callwarden.db` 执行任何 checkpoint 或写入（红线）；
- 未做端到端「移走生产旧库」演练（属 D3-3 停写拦截卡）。
