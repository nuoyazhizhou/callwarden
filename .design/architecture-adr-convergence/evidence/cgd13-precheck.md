# CG-D1-3 precheck：全量重索引前只读基线（G-D1-3）

- 任务：`T-1796779655930-cb5fc214`「[ADR-S3] CG-D1-3：全量重索引（真实 commit SHA）+ 覆盖校验」
- 步骤：`S-1796779655956-ccea2174`（precheck，序号 0）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1`
- 日期：2026-12-09
- 性质：**只读核验**（graph.db 与 legacy 均 `mode=ro` + `PRAGMA query_only=ON`；git 只读命令）
- 探针：`evidence/cgd13_precheck_probe.py`（可重复执行，输出同结构 JSON）

## 1. 三源基数（2026-12-09 09:28 实测）

### 1.1 K 层 `~/.callwarden/graph.db`

| 指标 | 值 |
| --- | --- |
| 体积 / sha256 | 27.8 MB / `660b87040f266bf084db7fa89ebc80b7e130232e2ec4bf74b83ba29b129c611a` |
| 表数 | 30（K 12 + H 11 + FTS 6 + sqlite_sequence） |
| `snapshots` | **1 行**：`snapshot_id=1, repo_id=1, commit_sha='HEAD'(字面), tree_sha=139c7cec…`，created_at ≈ 2026-12-06 |
| `paths` / `snapshot_entries` / `overlay_entries` | 1479 / 1473 / 6（可见路径 1479） |
| `blob_parses(status='ok')` | 1476 |
| `blob_symbols` / `blob_raw_calls` | 25166 / 189744 |
| `blob_symbols_fts` 行数 | **25166**（与 `blob_symbols` 一致，触发器同步生效） |
| `resolved_edges` / H 层 `file_versions` | 0 / 0 |
| `file_instance_map` | **不存在** |

### 1.2 legacy 权威 `~/.callwarden/callwarden.db`

| 指标 | 值 |
| --- | --- |
| 体积 / sha256 前 16 | 1633.1 MB / `da2191140ad96751…` |
| `file_instances`（workspace_id=1） | 非 archived **2302**（parsed 2252 / active 31 / pending 19；archived 169） |
| 绝对路径前缀行 | **979**（`c:/git_work/callwarden/...` 形式，与相对路径行**重复**，`duplicate_rel_paths=979`） |
| 去重后 live rel_path | 1323（其中 16 语言扩展名 **1304**） |
| 非源码扩展名 | `.md` 15 / `.toml` 2 / `.lock` 1 / `.ps1` 1 |
| `symbols`（live） | 38961（含 979 重复行的符号，**不能直接当分母**） |
| `last_parsed` 最新 | **2026-12-09 01:53:56**（legacy 索引较新） |
| mtime 与磁盘一致 | 1563 行；不一致/缺失 739 行 |

### 1.3 git（HEAD）

| 指标 | 值 |
| --- | --- |
| HEAD | `8a87e2a048c62a3d649d0f66a0d3baeac506c1c3` |
| HEAD tree | `d459549813ea4cbc7562232595ee68b50cdf1205` |
| tracked 总数 / 16 语言 | 4151 / **1464** |

## 2. 同口径集合差（本次重建的判定基准）

> 口径：`git ls-tree -r HEAD` 中 16 语言扩展名集合 `T`（1464）为**唯一可比分母**；
> legacy 侧因含 979 条绝对路径重复行与历史已删除文件，只作披露，不作分母。

| 指标 | 值 | 说明 |
| --- | --- | --- |
| `T`（git tracked ∩ 16 语言） | 1464 | 重建后目标全覆盖 |
| 当前 graph 可见路径 `G` | 1479 | 旧 snapshot（12-06 tree） |
| `G ∩ T` | 1335 | 覆盖率 **91.19%** |
| `T \ G`（重建后应补齐） | **129** | 全部为 12-06 之后新增的 `.design/.../evidence/*.py` 等 |
| `G \ T`（重建后自然消失） | 144 | 12-06 之后被删除/迁移的路径 |
| legacy 在 `T` 上的符号数 | 22560 | A3 比对参考（legacy 侧含陈旧行，见 §3） |

- 与 `cgd1-precheck.md` §3.3「64.3% / 64.8%」的差异原因：旧口径用 legacy 全量 2300/38848 作分母
  （含 979 条绝对路径重复行、非源码 19 个、已删除文件），**分母不可比**。本卡改用 `T` 口径，
  重建前真实覆盖率为 **91.19%（文件）**，缺口 129 个新增文件。
- `snapshots.commit_sha` 为字面 `'HEAD'`：`graph_model.snapshot.build` 的 `commit` 参数被
  `INSERT INTO snapshots` 原样落库（`snapshot_git.rs:357-368`），而线上调用方传 `"HEAD"`
  （`evidence/t18_graph_rebuild.py:65`）。重建时必须传 40 hex 真实 SHA。

## 3. legacy 侧数据质量（A3 比对的归因前提）

1. **979 条绝对路径重复行**：同一文件在 `file_instances` 同时存在相对路径与
   `c:/git_work/callwarden/...` 绝对路径两行，且各自持有 symbols。legacy `symbols` 总量 38961
   因此被放大，不能直接与 graph 比较。
2. **legacy 索引较新**（last_parsed 2026-12-09 01:53），但 **739 行 mtime 与磁盘不一致**
   （多为 git 操作触发的 mtime 变化），说明部分文件内容版本与当前 HEAD 不完全一致。
3. 结论：A3 使用 `graph_model.migration.compare`（只比较**共有路径**，`tolerance=0.01`），
   超阈值时按上述两点归因，**不得调整阈值**。

## 4. 运行态事实

| 项 | 值 |
| --- | --- |
| `runtime/current/cw-daemon.exe` | 53.2 MB，mtime **2026-12-08 00:20:38**，sha256 `89cc0d8b55072bbf79d0b95dcb98d6f2f4050e984c186c3b8be8299dbbb33433` |
| 该二进制是否含 B0/B1/B2/B3/C3 | **否**（B0 提交 2026-12-08 14:46、B1 18:47、B2 00:52、B3 01:21、C3 01:52 均晚于构建时间） |
| 是否含 `snapshot.build` / FTS5 | 是（`graph_model.snapshot.build` 与 `ensure_graph_schema` + FTS DDL 均早于该构建） |
| 解析语义是否受影响 | **否**：`graph_store/blob_store.rs` 自 `d199dcc`(12-03) 未变；B0..C3 只改读路径与 schema |

- 因此本卡用当前 runtime 重建 snapshot 的**解析产物语义**与用最新源码重建一致，
  不需要先重编译 runtime；`file_instance_map` 缺失属部署/迁移缺口（§6），不在本卡范围。

## 5. 本步结论

- 前置条件满足：`graph_model.snapshot.build` 可用、FTS 触发器可用、备份可做（27.8 MB）。
- 重建路径确定：备份 → 停 daemon → 删除 `graph.db` → 重启（`ensure_graph_schema` 自动建 30 表）
  → `snapshot.build(commit=8a87e2a…)` → `refresh_overlay` → 覆盖校验。
- 预期结果：`snapshots` 1 行且 `commit_sha=40 hex`；路径集合 ≈ `T`（1464）；符号数 ≈ legacy 在
  `T` 上的 22560 上下浮动，A3 偏差 ≤1%。
- 不进入 backup/rebuild 的条件：本步未发现阻塞（无 legacy 写入需求、无 schema 不兼容）。

## 6. 相邻缺口登记（owner_route=planner，本卡不实施）

| 编号 | 缺口 | 影响 | 建议 |
| --- | --- | --- | --- |
| G-D1-3-ADJ-1 | 生产 runtime 构建早于 B0/B1/B2/B3/C3，`graph.db` 无 `file_instance_map` | B 组读路径（版本化符号/调用、impact/evolution/tests、orphan/heatmap）在生产不可用；H 层迁移外键解析无桥接表 | 独立「runtime 重新部署 + file_instance_map 建表回填」卡 |
| G-D1-3-ADJ-2 | `resolved_edges=0`、H 层 `file_versions=0` | 解析态调用与版本化查询无数据面 | 属 B 组/H 层迁移卡 |
| G-D1-3-ADJ-3 | legacy `file_instances` 存在 979 条绝对路径重复行 | legacy 符号计数被放大，D1 对拍分母需按 `T` 口径过滤 | 独立 legacy 数据清理卡（写库，需单独授权） |

## 7. 本步未执行的动作

- 未停 daemon、未备份/删除/重建 `graph.db`、未写任何生产库。
- 未修改 runtime 二进制、未改源码、未创建子任务卡。
