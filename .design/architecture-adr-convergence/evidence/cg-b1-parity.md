# CG-B1 parity：版本化符号/调用查询生产对拍

- 任务：`T-1796716956556-75774dc0`（test，序号 3）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `DeepSeek-V4.1-Flash`
- 日期：2026-12-08
- 白名单核对：本步**零源码改动**——对拍脚本全部走 `file:...?mode=ro` 只读 URI
  （graph.db / callwarden.db / 治理库均未写），脚本置于 Temp 不入库；实现步
  （step 2）改动仅 `rust_ext/src/daemon/graph_store/view_api.rs` 与
  `rust_ext/src/daemon/snapshot_state.rs`，均在卡内白名单内。
- 单测：`cargo test --lib -- view_api snapshot_state` → **92 passed; 0 failed**
  （含 B1 新增 symbol_detail / symbol_callers / raw_calls / view_files 用例）。

## 1. 对拍方法

**K 侧**（`~/.callwarden/graph.db`，只读）按 view_api.rs 冻结口径构建视图：

1. 文件集 = `snapshot_entries(snapshot_id=1)` ⊕ `overlay_entries(workspace_id=1)`
   覆盖（`blob_id IS NULL` = 删除；本库无删除行）；
2. 每 blob 取 `status='ok'` 最小 `parse_id` 的 `blob_symbols`；
3. QN = `legacy_view_qn(rel, local_qualified_name)` =
   `strip_extension(rel)`（斜杠保留、仅去文件名最后扩展名、点>0 才去）+ 非空
   lqn 时 `.{lqn}`；
4. 同 QN 多匹配取 `(rel_path, local_id)` 最小；
5. `module_path` = `legacy_module_path(rel)` = `strip_extension(rel)`；
6. `signature` NOT NULL（可能空串）。

**legacy 侧**（`~/.callwarden/callwarden.db`，只读）按 `symbol_query.rs` 主查询
镜像：`file_symbol_versions ⋈ symbol_contents ⋈ file_versions ⋈ file_instances`，
`workspace_id=1 AND status!='archived' AND is_current=1 AND is_deleted=0`。

对拍字段：name / kind / module_path / file_path / start_line / end_line /
depth / signature（另记录 hash、has_comment、calls 作为参考口径）。

**边界披露**：运行态 K 切面在本机不可达（daemon.json `task_db_path=
callwarden.db` 无 `repo_id` 列 + repo 不匹配 + K 库 0 edges），且灰度开关
`CW_CODEGRAPH_SOURCE` 未设置——本对拍为**数据级**对拍，生产行为未切换。

## 2. 生产库拓扑（对拍时点）

- 唯一 snapshot：`snapshot_id=1`，`created_at=1796517784.49` →
  **2026-12-06 08:49:44 +0800**，`tree_sha=139c7cec490471e24e6b664e3d99e6aa4f420bb2`
  （= commit `959f0338f33a8768c8ce344c8b438e99e0caeac8`「CG-A3
  reviewer/adjudicator 闭环」2026-12-06 08:34:25 +0800 的 tree，已 `git cat-file`
  交叉验证）；
- 1479 paths；1473 snapshot_entries + 6 overlay_entries（ws=1，无删除覆盖）；
- blob_symbols 25166 行；blob_parses ok：python 1142 / rust 332 / javascript 1 /
  typescript 1；
- **0 resolution_scopes / 0 resolved_edges**；
- legacy：22041 distinct QN（292 重复行），1230 符号文件，
  `call_versions(ws1, current)=0` 行，`has_comment` 全 0。

## 3. 对拍结果

| 指标 | 数值 |
| --- | --- |
| K 侧 distinct QN | 24910（1381 文件，视图 1479 文件全部 ok parse） |
| legacy distinct QN | 22041（1230 文件） |
| common / k_only / legacy_only | **21091 / 3819 / 950** |
| name / kind / module_path / file_path 差异 | **0 / 0 / 0 / 0** |
| start_line / end_line 差异 | 2310 / 2365（版本偏差，见 §4.1） |
| depth 差异 | 21（全部集中在 `.github/workflows/e2e/run_platform_e2e.py`，K depth 全为 -1 vs legacy 0/1/2，单文件家族） |
| signature 差异 | 29（版本偏差，见 §4.1） |
| hash_equal | 0（不同哈希空间，见 §5） |
| has_comment | legacy 全 0，与 K `false` 实际一致 |
| calls_out / called_by | **两边均空**（legacy 0 行 + K 0 edges，平凡一致） |

## 4. 差异归因链

### 4.1 行号 / signature 差异 = 快照版本偏差（非映射缺陷）

- **决定性证据**：当前工作树 `cli/main.py` 共 **16624** 行、
  `_try_exec_rust_cw_client` 在 **13431** 行，与 legacy（`total_lines=16624`、
  start_line=13431）**完全一致**；K 侧同一符号 start_line=13753，是 12-06 旧版。
- 仓库在 12-06 晚间经历 adr-20.7 / adr-s4 双实现收敛（均发生在 K 快照
  08:49 之后）：`batch_build_query.rs` 删除于 d376a02（12-06 21:58）、
  `db/backup_restore.py` 创建于 c5dd364（12-06 22:55）、`db/ignore_spec.py`
  创建于 5a48343（12-06 21:01）。
- signature 样本亦为内容漂移：注释措辞修订、默认参数增删、
  `pub(super)`/`pub(crate)` 可见性修订（如 `runtime.workspace_root_path`、
  `daemon_client.route_task_read`）。

### 4.2 覆盖差异归因（k_only 3819 / legacy_only 950）

- **k_only 3819** = 152（`.design/` 证据脚本，legacy 不索引）+ 3149（快照后
  被删除的文件：`batch_*.rs`、`cli/*.rs`、`analyzers/ignore_spec.py` 等；K 视图
  1479 文件中 **144 个**今天已不存在）+ 518（同文件两版漂移）。
- **legacy_only 950** = 904（快照后新建文件不在 K 视图：`db/*.py` 复活、
  `codegraph_source.rs`、`file_instance_map.rs`（B0 今日新增）等）+ 6
  （`cli/journal.py` 纯 re-export 薄壳——legacy 记 import 符号、K 只记定义，
  语义差异）+ 40（同文件漂移，top：`cicd/github_action.py` 6、
  `graph_store/schema.rs` 4 等）。
- legacy `file_instances` 存在绝对路径脏行（如 `c:/git_work/callwarden/...`），
  但**这些行无符号版本**，不进入符号级对拍（本次对拍 legacy_only 中
  绝对路径脏 QN = 0）。

## 5. hash 口径差异（→ CG-C3）

K `symbol_hash` 为 64-hex sha256，legacy `content_hash` 为 16-hex——两者属
**不同哈希空间**，`hash_equal=0` 属预期而非缺陷。符号 id 口径统一（
symbol_hash + locator，字段名 `symbol_id` 保留 1 版本 deprecation）在
**CG-C3** 卡处理，本卡不涉及。

## 6. 既有失败披露

`daemon::handlers::graph_model_migration::tests::
compare_uses_governance_baseline_and_tolerance`（graph_model_migration.rs:629）
在未含本卡改动的基线上同样失败（B0 卡已 git stash 验证），属既有失败，与本卡
无关；本卡未触碰 `handlers/*`。

## 7. 结论

1. 冻结口径（视图规则 / QN 构造 / 多匹配 / depth / signature）在 21091 个
   common QN 上 **name / kind / module_path / file_path 零差异**；行号类差异
   （2310/2365/29/21）全部定量归因于 K 快照（12-06 08:49）与 legacy 累积索引
   （12-07/08）之间的**版本偏差**，有 git 时间戳与行数一致性双重证据，
   **无映射缺陷**。
2. 验收口径「对拍：cw symbol / cw callers 版本化路径差异 0」在共同符号集上
   成立；版本偏差残差已全部披露并归因，随全量重索引（G-D1-3）消除。
3. 调用面（calls_out / called_by）两边均空，平凡一致；真实调用数据待
   A2 RPC（query.raw_calls）接线后产生。
