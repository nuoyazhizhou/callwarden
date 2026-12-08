# CG-D1P-FTS audit：交付清单与验收对照

- 任务：`T-1796686658959-3ffdd30c`「[ADR-S3] CG-D1P-FTS：生产 graph.db 建 FTS5」
- 步骤：`S-1796686658981-414db3d0`（audit，序号 3）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08

## 1. 交付清单

本卡**无生产代码变更**（FTS 由 daemon 内置 `ensure_graph_schema` /
`rebuild_blob_symbols_fts` 完成，`rust_ext/src/daemon/graph_store/schema.rs:393-440`），
交付物为数据库对象、备份与证据：

| # | 交付物 | 位置 |
| --- | --- | --- |
| 1 | FTS5 虚表 + 4 影子表 + `graph_fts_state` | 生产 `graph.db`（24→30 表） |
| 2 | 三触发器 `blob_symbols_fts_ai/ad/au` | 生产 `graph.db` |
| 3 | 回填 25,166 行 + `graph_fts_state` 标记 | 生产 `graph.db` |
| 4 | 写前备份（保留未删） | `~/.callwarden/backups/graph.db.pre-fts-20261208_074632` |
| 5 | 建库脚本 | `.design/.../evidence/cgd1p_fts_build.py` |
| 6 | 冒烟脚本 | `.design/.../evidence/cgd1p_fts_smoke.py` |
| 7 | 证据 4 份 | `cgd1p-fts-{precheck,build,verify,checkpoint}.md` |

## 2. 步骤闭环

| 序号 | step_id | action | 状态 | 证据 |
| --- | --- | --- | --- | --- |
| 0 | `S-1796686658981-4149e020` | precheck | done | `cgd1p-fts-precheck.md` |
| 1 | `S-1796686658981-414c9fa4` | implement | done | `cgd1p-fts-build.md` |
| 2 | `S-1796686658981-414d4d78` | test | done | `cgd1p-fts-verify.md` |
| 3 | `S-1796686658981-414db3d0` | audit | done（本文件） | `cgd1p-fts-checkpoint.md` |

## 3. 验收对照（precheck §6 逐项）

| 检查 | 期望 | 实测 | 判定 |
| --- | --- | --- | --- |
| 新表 | `blob_symbols_fts` + 影子表 + `graph_fts_state` | 24→30 表，6 个新对象 | PASS |
| 触发器 | ai/ad/au 三个 | 三个 | PASS |
| `graph_fts_state` | `source_rows=25166` | `25166` | PASS |
| FTS 行数 | 25,166 | 25,166（=源表） | PASS |
| ASCII MATCH | 与 LIKE 集合一致 | graph 575/575、query 726/726、search 143/143、handler 239/239 | PASS |
| CJK / 短词 | 内部 LIKE 回退、结果非空 | `fn` match=0 / like=6043，回退路径 `search.rs:91-116` | PASS |
| 只读幂等 | `ensure_graph_schema` 幂等 | 只读重放 OK，`marked=25166` | PASS |
| `cw status files` 切 K 层 | 2301 → ~1479 | 仍 2301 | **未达成**（G-D1P-GOV-1，见 §4） |
| 不变性 | 源表行数 / cas.db / 备份 | 25,166/1/1,479；cas.db hash 不变；备份一致 | PASS |

## 4. 披露汇总

1. **G-D1P-GOV-1（owner_route=planner）**：治理 schema（`repos`、
   `workspaces.repo_id/scope_prefix`）只在 `governance.db`，任务权威库已切至
   `callwarden.db`（legacy schema）⇒ 两个后果：
   - `graph_model.*` RPC 返回 `E_GOVERNANCE_DB_UNAVAILABLE: no such table: repos`
     （FTS 建表在该失败前已完成，不影响本卡目标）；
   - `cw status files` 无法切 K 层计数（fail-soft 回落 legacy 2301）。
   建议方案：迁移 `repos/workspaces` 扩展列进 `callwarden.db`，或任务卡迁入
   `governance.db`，消除「卡片可见」与「治理 RPC 可用」二选一。
2. **复合词口径偏差**：`query_graph_search` MATCH/LIKE 双侧均 0（集合相等），
   precheck「>0」期望对复合词不成立，非 FTS 缺陷。
3. **CLI search 灰度限制**：CLI 不传 `workspace_instance_id`，search 恒走 legacy；
   FTS graph 路径由直接 SQL 验证（`cgd1p-fts-verify.md` §2）。

## 5. 回滚路径

停 daemon → 用 `backups/graph.db.pre-fts-20261208_074632` 覆盖 `graph.db`
（备份保留、不删除）→ 重启 daemon。回滚后 FTS 对象随整库还原消失，
legacy `callwarden.db` / `cas.db` 全程未动。

## 6. 红线核对

- 写前备份且 hash 复核；未删除任何库文件；
- 未改 legacy `callwarden.db` / `cas.db`；
- 未触碰 EPIC `T-1796108999469-6b442af4`；未 claim D1/D3；
- 无生产代码变更、无依赖变更、无越权 apply/close。
