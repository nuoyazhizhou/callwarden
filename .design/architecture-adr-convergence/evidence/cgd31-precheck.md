# CG-D3-1 precheck：冷加载 fail-open 根因定位（只读）

- 任务：`T-1796780928827-29fc00d4`
- 步骤：`S-1796780928846-2b1aaf74`（precheck，序号 0）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1`
- 日期：2026-12-09
- 性质：只读定位（源码静态检索 + cgd3-precheck 历史实测复核），**零生产库写入、零配置改动**
- 时序披露：本卡的实现改动在同一次工作会话中**先于任务卡建立**完成于工作树（未提交、未评审）。
  卡建立后自本步起按四角色流程重走：precheck → implement（以工作树 diff 为准）→ test → audit → 独立评审 → 裁决。

## 1. 根因（两处，缺一不成立）

| # | 位置 | 机制 |
| --- | --- | --- |
| R1 | `rust_ext/src/snapshot.rs::wal_checkpoint_passive`（原 L577-589） | 用 `Connection::open(db_path)`（读写、含 CREATE 语义）打开主库做 `PRAGMA wal_checkpoint(PASSIVE)`。主库文件被移走时，SQLite 在缺失路径**自动创建 0 字节库**，随后 schema 引导把它长成 ~77KB 空库（`cgd3-precheck.md` §2 实测） |
| R2 | `rust_ext/src/daemon/snapshot_state.rs::get_store_or_load`（L287-457） | 冷加载链只校验「主库可读 + `workspaces` 有匹配行 + `file_instances` 非 archived 行数 > 0」，主库缺失时该严格判据失败 → 返回 `snapshot_not_ready`；错误码与「未发布 snapshot」不可区分，且 R1 已在失败前把空库造出来，使下一次重试误判为「可重建」 |

- `cgd3-precheck.md` §2/§19.3 实测链：（移走旧库）→ `query.status=snapshot_not_ready`（15s 重试无效）→
  `build_and_publish 失败: no such table: file_instances` / `cw task show: no such table: workspaces` →
  自动创建空库（<1MB 守卫拦回滚）→ 回滚成功。R1 是「空库」的直接来源，R2 是「错误码不可区分」的来源。

## 2. 既有可复用面（不新造机制）

| 机制 | 位置 | 本卡用法 |
| --- | --- | --- |
| `resolve_codegraph_db_path` | `snapshot_state.rs` 底部 | 解析主库路径后紧接存在性判据，不改变解析口径 |
| `super::codegraph_source::graph_db_path()` | `daemon/codegraph_source.rs:263` | 仅用于错误消息附 K 层可用性诊断（不改变错误码） |
| 冷加载单飞/自愈 | `snapshot_state.rs` `test_cold_load_*` | 保持不动，作为「不回归」基线 |
| `DaemonRpcError::new(code, message)` | `daemon/dispatch.rs:258` | 新增稳定错误码 `codegraph_db_unavailable` |

## 3. 改动前的工作树状态（本卡白名单）

| 文件 | 状态 | 说明 |
| --- | --- | --- |
| `rust_ext/src/snapshot.rs` | M | `wal_checkpoint_passive` 缺失即 `Err("db_missing: …")`，改用 `SQLITE_OPEN_READ_WRITE`（无 CREATE）打开；新增单测 |
| `rust_ext/src/daemon/snapshot_state.rs` | M | 新增 `ensure_codegraph_db_present`；冷加载前置 fail-closed；新增回归单测 |
| `docs/design/abi-error-code-contract.md` | M | 新增 §4.1.1 daemon 冷加载稳定错误码表 |
| `.design/.../evidence/cgd31-*.md` | ?? | 本卡证据（本步起逐步生成） |

- 无关 untracked（3 个 `deliverables/software-company/*.md`）**不吸收**。
- 未改 daemon 配置、未启停 daemon、未写任何库。

## 4. 判定

- R1/R2 均可在源码层定位，且修复点收敛在 2 个文件 + 1 份契约文档，具备单卡闭环条件。
- 允许进入 implement。

## 5. 相邻缺口（owner_route=planner）

| 编号 | 缺口 | 说明 |
| --- | --- | --- |
| G-D3-1-K | K-native 冷加载装载器未实现 | 冷加载的数据面仍来自 legacy 主库；本卡只做 fail-closed 与可观测性，不做 GraphStore 由 graph.db 装载的改造（需 `file_instance_map` 回填，依赖 G-D1-3-ADJ-1） |
| G-D3-1-W | 其它 codegraph 打开点仍可能建空库 | `file.refresh/build/remove`、`replicator` 等写路径的建库语义属 G-D3-3（停写拦截）范围 |
