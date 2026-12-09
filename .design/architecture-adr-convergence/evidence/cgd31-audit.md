# CG-D3-1 audit：冷加载 fail-closed 收口（R2）

- 任务：`T-1796780928827-29fc00d4`
- 步骤：`S-1796780928848-2b2575a8`（audit，序号 3）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 结论：R2（冷加载错误码不可区分 + 失败后进 build）已闭合；R1（`Connection::open` 建空库）与
  错误码契约由同批卡 `T-1796780999200-8c893220`（D3-1b）交付，两卡同一次评审轮

## 1. 硬门禁

| 门禁 | 结论 | 证据 |
| --- | --- | --- |
| B1 主库缺失 → `codegraph_db_unavailable` 且不建库 | PASS | `test_cold_load_missing_db_fails_closed_without_creating_file`（cold_load_ 3 passed） |
| B2 checkpoint 缺失路径不建库 | PASS（跨卡，D3-1b 交付） | `wal_checkpoint_missing_db_errors_without_creating_file`（wal_checkpoint 4 passed） |
| B3 既有语义不回归 | PASS | `snapshot_not_ready` 路径与单飞/自愈用例通过；`snapshot` 过滤器 206 passed |
| B4 错误码进 abi 契约 | PASS（跨卡，D3-1b 交付） | `docs/design/abi-error-code-contract.md` §4.1.1 |
| B5 测试计数 | PASS | cold_load_ 3 / wal_checkpoint 4 / snapshot 206，0 failed |

## 2. 代码变更（本卡范围）

| 文件 | 变更 | 行数 |
| --- | --- | --- |
| `rust_ext/src/daemon/snapshot_state.rs` | `ensure_codegraph_db_present()`（新）；`get_store_or_load` 解析路径后立即 fail-closed；新增回归单测 | +65 / -0 |
| `rust_ext/src/snapshot.rs` | `wal_checkpoint_passive` 缺失即 `Err("db_missing: …")`、改 `SQLITE_OPEN_READ_WRITE`（无 CREATE）+ 单测 | +31 / -5（D3-1b 归属） |
| `docs/design/abi-error-code-contract.md` | §4.1.1 冷加载稳定错误码 | +12（D3-1b 归属） |

- 语义：`codegraph_db_unavailable`（主库文件不存在，fail-closed）与 `snapshot_not_ready`
  （未发布/重建失败，可重试）严格区分；错误消息附 K 层可用性诊断，便于区分
  「K 层就绪但装载器未实现」与「两层皆不可用」。

## 3. 相邻缺口（owner_route=planner）

| 编号 | 缺口 | 影响 |
| --- | --- | --- |
| G-D3-1-K | K-native 冷加载装载器（GraphStore 由 graph.db 装载）未实现 | 冷加载数据面仍依赖 legacy 主库；需 `file_instance_map` 回填（G-D1-3-ADJ-1）后另行设计 |
| G-D3-1-W | 其它 codegraph 打开点（refresh/build/remove/replicator）仍可能建空库 | 属 G-D3-3 停写拦截范围 |

## 4. 红线核对

- 零生产库写入：未写 `graph.db` / `callwarden.db` codegraph 面 / `governance.db`；未启停 daemon；未改配置；
- 未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1/CG-D3 其它卡；
- 未吸收 3 个无关 untracked `deliverables/software-company/*.md`。

## 5. 披露

- 实现改动在任务卡建立前已存在于工作树（同一会话），precheck 已披露；自 precheck 起按四角色流程重走。
- 母卡冻结 `allowed_edit_scope` 仅含 4 个文件，故 R1 与契约文档拆到 D3-1b，**不在本卡越界提交**。
- 未执行 `cw refresh --all`：本卡不改 codegraph 数据面，且该命令会写 legacy 库（与本批红线冲突）。
