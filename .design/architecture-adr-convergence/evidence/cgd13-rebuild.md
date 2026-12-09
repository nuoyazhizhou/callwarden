# CG-D1-3 rebuild：graph.db 全量重建（真实 commit SHA）

- 任务：`T-1796779655930-cb5fc214`
- 步骤：`S-1796779655957-ccfc6be0`（rebuild，序号 2）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1`
- 时间：2026-12-09 09:30:30 → 09:32:41（build 130.4s）
- 脚本：`evidence/cgd13_rebuild.py`
- 授权写入：仅 `~/.callwarden/graph.db`（备份见 `cgd13-backup.md`）；legacy / 治理库 / runtime 二进制未写

## 1. 执行序列

| 步骤 | 结果 |
| --- | --- |
| `git rev-parse HEAD` | `8a87e2a048c62a3d649d0f66a0d3baeac506c1c3` |
| `git rev-parse HEAD^{tree}` | `d459549813ea4cbc7562232595ee68b50cdf1205` |
| 停 daemon（pid 44052） | 成功（`tasklist` 无残留） |
| 删除 `~/.callwarden/graph.db` | 成功（无 `-wal`/`-shm` 附属文件） |
| 重启 daemon（pid 36564） | 成功（`ensure_graph_schema` 自动建 30 表 + FTS5） |
| `graph_model.snapshot.build(repo_root=<root>, repo_id=1, commit=8a87e2a…)` | snapshot_id=1，tree_sha=d4595498…，manifest_hash=`99c3dbef90a1bb70…`，entry_count=**1462** |
| `graph_model.snapshot.refresh_overlay(root=<root>, workspace_id=1)` | reread=3，skipped=0，deleted=0，pruned=0，overlay_hash=`510c0b28…` |

## 2. RPC 响应与实际落库的差异（如实披露）

`snapshot.build` 响应体为：

```json
{"snapshot_id":1,"tree_sha":"d459549813ea4cbc7562232595ee68b50cdf1205",
 "manifest_hash":"99c3dbef90a1bb7073fe02a57fdbaf5039ead5046700bb313aa40bf33a9e9e3e",
 "entry_count":1462,"blobs_ingested":0,"git_oid_cache_hits":0,"parses_new":0,"reused":true}
```

- `reused=true` / `blobs_ingested=0` / `parses_new=0` **与库内事实不符**：重建后的 graph.db
  实际为 `snapshot_entries=1462`、`blob_parses(status='ok')=1462`、`blob_symbols=22661`。
- 归因（只陈述可验证路径）：`snapshot_git.rs:349-368` 在**解析完成后**才 `INSERT INTO snapshots`；
  只有 `INSERT` 撞 `(repo_id, tree_sha, ignore_rules_hash)` 唯一约束的回读分支才会返回
  `reused=true` 与零增量。新库首次构建必然走插入分支，因此该响应只能来自**同一快照的第二次调用**
  （客户端/自动重启重试）命中 Req 7.1 复用。
- 判定：以库内事实为准（覆盖率与符号数在 `cgd13-coverage.md` 逐项复核），响应字段仅作披露。
- 附带缺口：`graph_model.repo.list` 报 `E_GOVERNANCE_DB_UNAVAILABLE: no such table: repos`——
  当前 `daemon.json.task_db_path` 指向 `callwarden.db`，而 `repos` 表在 `governance.db`；
  `graph_model.migration.compare` 需显式 `--governance governance.db` 才能取到 repo 身份（见 coverage 步骤）。

## 3. overlay 刷新

- `reread=3`：工作树中 3 个未提交的本次证据脚本（`cgd13_precheck_probe.py`、`cgd13_backup.py`、
  `cgd13_rebuild.py`）被 overlay 纳管；提交后它们进入下一轮 snapshot，属预期差异，
  在 A2 中按「overlay 未提交文件」归因。

## 4. 本步结论

- K 层已从空库全量重建，`snapshots` 仅 1 行且 `commit_sha` 为 40 hex 真实 SHA（不再有字面 `HEAD`）。
- 数据结构完整：30 表、FTS5 与触发器就绪、`resolved_edges`/H 层空表属 B 组与迁移卡范围。
