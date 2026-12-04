# 交付证据：切库规划 §9 五项决策定稿回写 + G2 更正

- 任务：T-1796379863864-f34fdca4（[ADR-S0] 切库规划 §9 五项决策定稿回写 + G2 更正）
- 提交：4307529dd62db43946e478bb37afa339c908fa1d
- 日期：2026-12-04
- 需求：REQ-ADR-14.2 / 14.3 / 15.5（spec=architecture-adr-convergence）
- 范围：仅文档（`.design/architecture-adr-convergence/codegraph-cutover-plan.md`），零生产代码改动

## 1. 决策定稿内容（§9 由"待决项"改为"已定稿"）

| # | 决策 | 定稿口径 |
| --- | --- | --- |
| 1 | G1 落点 | 新增 `file_instance_map(file_instance_id PK, workspace_id, path_id, archived, UNIQUE(workspace_id,path_id))` + `idx_fim_ws_path`；**不扩** `file_versions` |
| 2 | 正文 | 不加 `content` 列；三级回源 磁盘 → `git show <commit>:<path>` → CAS；符号正文按文件正文 + 行范围重切 |
| 3 | 检索 | graph.db 建 FTS5 external-content（`content='blob_symbols'`）`tokenize='trigram'`；CJK/短查询走 LIKE 回退 |
| 4 | 符号 id | 对外 `symbol_hash` + `locator{path,start_line,end_line}`；字段名保留 `symbol_id`，1 个版本 deprecation；内部仍 `(parse_id, local_id)` |
| 5 | 灰度 | 默认 `CW_CODEGRAPH_SOURCE=legacy`；顺序 symbol/file → callers/callees → impact/evolution/tests → search/stats → 全量；每级 ≥3 天零回退；移库前观察 ≥7 天；旧库 `backups/` 保留 30 天 |

## 2. G2 更正（降级为非缺口）

原文 §3 映射矩阵把 `file_contents` 对应行判为「**缺列**」、§3.1 列 G2 为硬缺口。实测事实：

- legacy `file_contents` 只有 `content_hash / language / total_lines / first_seen_at`
  （`db/schema.py:26-31`），**从不存文件正文**；
- `symbol_contents.content`（`db/schema.py:116-125`）才是符号级正文；
- `cas.db` 仅 `cas_file_cache` 2403 / `cas_symbol_contents` 25218，是增量缓存而非权威全文库。

⇒ K 层 `blobs` 无正文列**与现状一致**，已改为「可覆盖（同一口径）」+ G2「已降级为非缺口」，
并同步修正 §2.2、§4 第 3 条、§5 CG-B0/C1/C2/C3 与 §8 的引用口径。

## 3. 决策 1 的依据（实测数字）

- 525 个 `rel_path` 跨多 workspace，同一路径最多 9 个 `file_instance` ⇒ 需 `(workspace_id, path_id)` 维度；
- `paths.path_id` 仅按 `rel_path` 全局唯一（`rust_ext/src/daemon/graph_store/schema.rs:120-123`）；
- `file_versions` 42052 行 / 42037 个 `file_instance` ⇒ 1:1 映射，主键即够；
- H 层「列与旧库逐列一致」是冻结约束（`schema.rs` 决策披露 1 + `migrate_h_layer` 不漂移单测），扩列破坏该不变量。

## 4. 验收

- 文档一致性检索：`需决策|二选一|缺列` 已无残留（`缺列` 仅作为"原表述已更正"的说明出现）；
- §5/§8 对 §9 的引用编号与定稿小节标题逐一对应（决策 1..5）；
- `git show --stat 4307529` = 单文件文档改动，无生产代码。

## 5. 回滚

- 纯文档提交，回滚 = `git revert 4307529`；不涉及数据库、不涉及 `callwarden.db`。
