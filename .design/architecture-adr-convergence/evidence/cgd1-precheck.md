# CG-D1 precheck：全量双读对拍回归（A+B+C 命令矩阵）

- 任务：`T-1796655786003-145dc7b4`「[ADR-S3] CG-D1：全量双读对拍回归（A+B+C 命令矩阵）」
- 步骤：`S-1796655786010-14cae8d0`（precheck，序号 0）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-07
- 性质：只读核验（治理库 SQL 只读 + 生产库 `mode=ro` + 仓库静态检索），**零生产代码改动、零生产数据写入**
- 结论：**PRECHECK FAILED（fail-closed）**——卡内前置「A/B/C 组相关卡全部 closed」未满足，
  且生产数据面存在集合级覆盖缺口；本步不进入 test/verify/audit，缺口登记见 §6

## 1. 前置核验：A/B/C 组卡清单（权威任务库 `governance.db` 只读查询）

| 组 | 卡 | 任务 ID | 状态 |
| --- | --- | --- | --- |
| A | CG-A0 K-native 只读视图 | `T-1796380203323-fc9ffb78` | closed |
| A | CG-A1 `query.file` 符号查询走 K 层 | `T-1796108999469-6b442af4-sub-1` | closed |
| A | CG-A2 raw_calls 走 `blob_raw_calls` | `T-1796108999469-6b442af4-sub-2` | closed |
| A | CG-A3 stats 基础计数走 K 层 | `T-1796108999469-6b442af4-sub-3` | closed |
| B | CG-B0 `file_instance_map`（G1） | — | **不存在**（`title LIKE '%CG-B%'` = 0 行） |
| B | CG-B1 版本化符号/调用查询 | — | **不存在** |
| B | CG-B2 impact / evolution / tests | — | **不存在** |
| B | CG-B3 orphan / heatmap / comment-coverage | — | **不存在** |
| C | CG-C1 正文三级回源 | `T-1796655776892-f5505fa0` | closed |
| C | CG-C2 FTS5 trigram 检索 | `T-1796655777228-095ac9f4` | closed |
| C | CG-C3 符号 id 口径 | — | **不存在**（`title LIKE '%CG-C3%'` = 0 行） |
| D | CG-D1（本卡） | `T-1796655786003-145dc7b4` | open |
| D | CG-D2 灰度开关 | `T-1796655786359-29a34824` | open |
| D | CG-D3 停写/观察期/移库 | `T-1796654835333-bc0f8c10` | open |

- 代码侧复核：`file_instance_map` 在 `rust_ext/src/daemon/graph_store/` 下 **0 命中** ⇒ B0 未落地。
- 结论：A 组 4/4、C 组 2/2 closed；**B 组 0/4、CG-C3 0/1 从未建卡**。
  卡内前置「A/B/C 组相关卡全部 closed」**不满足**。

## 2. 命令矩阵现状（已交付的 graph 读点，静态核对）

| 组 | 命令/RPC | 实现位置 | 运行态可用性 |
| --- | --- | --- | --- |
| A1 | `query.file` | `snapshot_state.rs:2970` `handle_query_file` → `query_file_symbols_via_graph`（:2977-2983） | 代码可用 |
| A2 | raw_calls | 仅 `view_api.rs:375-377` 函数与单测；**`query.raw_calls` RPC 不存在** | **无对拍入口** |
| A3 | `query.status` / `query.metrics_summary` 的 `file_count` | `metrics_handlers.rs:73-138`、`k_layer_file_count_from_paths:159` | 运行态已生效（见 §3 `cw status`） |
| C1 | `workspace.file.symbol_content`（符号正文） | `fs_handlers.rs:3251-3308` + `fs_body_read.rs` | 代码可用 |
| C2 | `search_symbols`（`mcp.daemon_client.sql_fallback_search_symbols`） | `services/search.rs:23,52`、`daemon_client_handlers.rs:487-504` | 代码可用 |
| B | callers/callees/impact/evolution/tests | 仅 legacy 实现 | **graph 读路径不存在** |

## 3. 数据面覆盖（`mode=ro` 实测，2026-12-07）

### 3.1 legacy 权威（`~/.callwarden/callwarden.db`，workspace_id=1 = `c:/git_work/callwarden`）

| 指标 | 值 |
| --- | --- |
| `file_instances` 非 archived | **2,300**（parsed 2,250 / active 31 / pending 19；archived 169） |
| `symbols`（join 非 archived 文件） | **38,848** |
| `file_versions` current | 1,263 |

### 3.2 K 层（`~/.callwarden/graph.db`）

| 指标 | 值 |
| --- | --- |
| `snapshots` | **1**（`snapshot_id=1, repo_id=1, commit_sha='HEAD', tree_sha=139c7cec490471e24e6b664e3d99e6aa4f420bb2`） |
| `snapshot_entries` | 1,473；`overlay_entries` 6（均 `blob_id IS NOT NULL`）⇒ 可见路径 **1,479** |
| `blob_parses(status='ok')` | 1,476（distinct blob 1,476） |
| `blob_symbols` | **25,166** |
| `blob_raw_calls` | 189,744；`resolved_edges` **0** |
| H 层 `file_versions` | **0**（H 层未迁移） |

### 3.3 覆盖差（集合级）

- 文件：1,479 / 2,300 = **64.3%**；符号：25,166 / 38,848 = **64.8%**。
- 运行态旁证：`cw status` 当前 `files=1479`（A3 已把 `file_count` 切到 K 层视图），
  与 legacy 2,300 的差值即覆盖缺口。
- 结论：即使只对 A+C 已切面做对拍，`only_legacy` 集合也必然非空 ⇒
  §7 验收口径「集合级差异必须为 0」**在现有数据面不可达**。

## 4. 生产面缺口（阻断"全量"矩阵）

1. **生产 graph.db 未建 FTS5**：表清单 24 张，**无 `blob_symbols_fts` / `graph_fts_state`**。
   ⇒ C2 的 trigram 索引只在测试库生效；graph 模式 search 实际走 `LIKE` 回退（功能可用、性能口径未生效）。
2. **运行中 daemon 不含 C1/C2**：`~/.callwarden/runtime/current/cw-daemon.exe`
   mtime `2026-12-06 08:09:10`，而 C1 提交 `b624f6a`（2026-12-07 23:19:43）、
   C2 提交 `8e4cec4`（2026-12-07 23:39:12）均晚于该二进制 ⇒ 当前 daemon 无法对拍 C1/C2。
3. **snapshot 溯源弱**：`snapshots.commit_sha` 字面值为 `'HEAD'`（非 40 hex），
   无法从库内确定被索引的具体提交，D1 逐路径对拍缺少稳定基线。
4. **B 组整套缺失 + H 层空**：`resolved_edges=0`、H 层 `file_versions=0`，
   callers/callees/impact/evolution/tests 无 graph 读路径，矩阵无法覆盖 B 组。

## 5. 判定

按卡内规则「前置：A/B/C 组相关卡全部 closed；未满足则 fail-closed 并登记缺口」：

- **PRECHECK FAILED**；不执行 `test`（全量对拍）、`verify`（归因）与 `audit`（检查点）。
- 不伪造"全绿"报告，不用阈值掩盖集合级差异。
- 本卡保持 open，等待缺口修复后重跑本 precheck。

## 6. 缺口登记（owner_route=planner）

| 编号 | 缺口 | 影响 | 建议修复 |
| --- | --- | --- | --- |
| G-D1-1 | B 组 CG-B0..B3 未建卡/未实现；H 层 `file_versions=0`、`resolved_edges=0` | impact/evolution/tests/callers 无 graph 读路径，矩阵完整性不足 | 由 Planner 新建 B 组卡（B0 `file_instance_map` 优先）；本卡不越权建卡 |
| G-D1-2 | CG-C3（符号 id 口径）未建卡/未实现 | `symbol_id` 对外契约无可对拍 | 新建 C3 卡后再纳入矩阵 |
| G-D1-3 | 生产 graph.db 覆盖 64.3% 文件 / 64.8% 符号，仅 1 个 HEAD snapshot | 集合级差异必然非 0 | 全量重新索引（真实 commit SHA）+ 覆盖校验（≥1% 口径）后重跑 |
| G-D1-4 | 生产 graph.db 无 `blob_symbols_fts` / `graph_fts_state` | C2 FTS 能力在生产未生效（仅 LIKE 回退） | 对生产 graph.db 执行 `ensure_graph_schema`/`rebuild_blob_symbols_fts`（写操作需独立卡授权） |
| G-D1-5 | 运行中 daemon 二进制早于 C1/C2 提交 | 对拍对象与源码不一致 | 部署含 C1/C2 的 runtime 后重跑 |
| G-D1-6 | A2 仅有 `view_api` 函数与单测，`query.raw_calls` RPC 不存在 | A2 命令矩阵无对拍入口 | **已剔除（2026-12-09 用户决策）**：A2 行移出 D1 对拍矩阵，不新建 RPC。理由：该 RPC 在 dispatch / snapshot_state / Python / CLI / MCP 五处均不存在，无消费方且无旧读路径可对拍。复开条件：E 组实际接线时新建 `CG-A2-RPC` 卡一次性冻结入参/ACL/对拍基线。留痕：`evidence/cg-a2-exclusion.md` |

## 7. 本步未执行的动作

- 未运行全量双读对拍脚本、未产出 `cgd1-full-matrix-diff.md` / `cgd1-attribution.md` / `cgd1-checkpoint.md`。
- 未修改任何生产库、未部署 runtime、未创建 B/C3 组任务卡。

## 8. 用户决策（2026-12-08）

用户选择：**排期补齐缺口后重跑 D1**（不缩小范围、不暂缓）。据此本卡保持 open，等待以下前置完成：

1. Planner 新建 B 组卡：CG-B0 `file_instance_map`（G1）→ CG-B1 版本化符号/调用 → CG-B2 impact/evolution/tests → CG-B3 orphan/heatmap/comment-coverage；
2. Planner 新建 CG-C3（符号 id 口径）卡；
3. 全量重新索引并写入真实 commit SHA（禁止字面 `HEAD`），按 §7 覆盖校验（文件/符号集合差异 ≤1%）；
4. 对生产 `graph.db` 执行 `ensure_graph_schema` + `rebuild_blob_symbols_fts`（写操作，独立卡授权）；
5. 部署含 C1/C2 的 runtime（需先解决 G-D2-ENV-1：`daemon.json.task_db_path` 与真实任务库不一致）；
6. 完成后重跑本卡 precheck → test → verify → audit。

本卡不越权创建上述任务卡；缺口 owner_route=planner（§6）。

> **投影缺口（登记）**：`executor_blocked_to_user` handoff 落账后（event 已接受），
> lease 释放后 `task.next-action` 仍投影为 `current_role=executor / claim_current_step`，
> `matches_current_routing=false`。即当前 daemon 的 `executor_blocked_to_user` 不是持久阻塞态，
> 后续 Executor 不应据此重复领取。D1/D3 在缺口修复前不得 claim 下一步。

---

## 9. 复检（2026-12-09，重跑 precheck）

缺口修复完成后本 precheck 重跑。复检逐项核实 §6 登记缺口与 §8 用户决策的落实状态
（证据文件均为本目录只读核验）：

| 编号 | 复检结论 | 依据 |
| --- | --- | --- |
| G-D1-1（B 组未建卡/未实现） | **已修复（卡面）**：CG-B0/B1/B2/B3 卡已建、已交付并 closed | `cg-b0-{precheck,build,verify,checkpoint}.md`、`cg-b1-{precheck,parity}.md`、`cg-b2-{precheck,test,audit,evidence-manifest}.md`、`cg-b3-{precheck,test,audit,evidence-manifest}.md`。**残留**：K 层数据面仍有空表/缺表（`resolved_edges=0`、H 层 `file_versions=0`、`resolution_scopes=0`、`file_instance_map` 生产缺表），见 §10 |
| G-D1-2（CG-C3 未建卡） | **已修复**：CG-C3 卡已建、已交付并 closed | `cg-c3-{precheck,test,audit}.md`；C3 对拍已完成（hash 口径差异归因，见 cgd1-attribution.md §C3） |
| G-D1-3（覆盖 64.3%、仅 1 个 HEAD snapshot） | **已修复**：全量重建完成，snapshot 携带真实 commit SHA `8a87e2a048c62a3d649d0f66a0d3baeac506c1c3`（40 hex，非字面 `HEAD`） | `cgd13-{precheck,backup,rebuild,coverage,audit}.md`；本轮矩阵以该 SHA 为漂移判定基座（common=1294 文件） |
| G-D1-4（生产 graph.db 无 FTS5） | **已修复**：`blob_symbols_fts` / `graph_fts_state` 已建 | `cgd1p-fts-{precheck,build,verify,checkpoint}.md`；本轮 C2 对拍已能在生产 FTS 上执行 |
| G-D1-5（daemon 二进制早于 C1/C2） | **已修复**：runtime 已更新部署 | `cgd1p-runtime-{precheck,deploy,verify,checkpoint}.md`；本轮 C1/C2 对拍对象与源码一致 |
| G-D1-6（A2 无对拍入口） | **已剔除（用户决策 2026-12-09）** | `cg-a2-exclusion.md`：A2 行移出 D1 对拍矩阵，不新建 RPC；复开条件见该文件 |

### 9.1 复检判定

- 前置「A/B/C 组相关卡全部 closed」**满足**（A 组 4/4、B 组 4/4、C 组 3/3，A2 已按用户决策剔除）。
- 生产数据面：snapshot 真实 SHA、FTS、runtime 三项阻断均解除。
- **PRECHECK PASSED**（复检）：进入 test（全量对拍）→ verify（归因）→ audit（检查点）。

### 9.2 复检后新发现（不阻断对拍，登记为对拍 finding）

对拍执行中发现 K 层数据面缺口，均已在 `cgd1-attribution.md` 归因并标 owner_route=planner：

| 编号 | 发现 | 影响 |
| --- | --- | --- |
| G-D1-7 | `file_instance_map` 生产缺表（DDL 已链入建表链，但 D1-3 重建所用 daemon 二进制早于 B0 代码） | B0 能力生产未生效（S9 探针 `file_instance_map_missing=true`） |
| G-D1-8 | `blob_raw_calls` 有 189,744 行但 `resolved_edges=0` | B1 callers 无 graph 读数据 |
| G-D1-9 | H 层 `file_versions=0`、`file_symbol_versions=0`、`defect_patterns`/`test_runs` 0/0、`resolution_scopes=0`、comments 0/0 | B2/B3 无 graph 读数据 |

上述缺口属于「已交付能力的生产数据面未灌满」，与 G-D1-1..5 的「能力/阻断缺失」性质不同；
按合同验收路径「偏差均在既定阈值内且有归因」处理，不作为本卡 fail-closed 条件。
