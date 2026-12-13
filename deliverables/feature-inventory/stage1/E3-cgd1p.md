# Stage1 提取：E3-cgd1p

处理文件数：21

## 已处理文件

- .design/architecture-adr-convergence/evidence/cgd1p-fts-precheck.md
- .design/architecture-adr-convergence/evidence/cgd1p-fts-build.md
- .design/architecture-adr-convergence/evidence/cgd1p-fts-verify.md
- .design/architecture-adr-convergence/evidence/cgd1p-fts-checkpoint.md
- .design/architecture-adr-convergence/evidence/cgd1p-runtime-precheck.md
- .design/architecture-adr-convergence/evidence/cgd1p-runtime-deploy.md
- .design/architecture-adr-convergence/evidence/cgd1p-runtime-verify.md
- .design/architecture-adr-convergence/evidence/cgd1p-runtime-checkpoint.md
- .design/architecture-adr-convergence/evidence/cgd1p-gov1-precheck.md
- .design/architecture-adr-convergence/evidence/cgd1p-gov1-decision.md
- .design/architecture-adr-convergence/evidence/cgd1p-gov1-audit.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m1-precheck.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m1-backup.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m1-migrate.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m1-verify.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m1-audit.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m2-precheck.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m2-switch.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m2-verify.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m2-rollback.md
- .design/architecture-adr-convergence/evidence/cgd1pgov1-m2-audit.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
| --- | --- | --- | --- |
| 生产 graph.db 建 FTS5（`blob_symbols_fts` 虚表 + FTS 影子表 + `graph_fts_state` + ai/ad/au 三触发器）并回填 25,166 行 | 已实现 | cgd1p-fts-build.md；cgd1p-fts-verify.md；cgd1p-fts-checkpoint.md | verify §6「FTS5 建表、回填（25,166 行）、三触发器、只读幂等：全部达成」；表 24→30，audit 各项 PASS |
| FTS trigram 图谱检索路径（ASCII ≥3 字符词 MATCH 与 LIKE 集合等价） | 已实现 | cgd1p-fts-verify.md | graph/query/search/handler 分别 575/575、726/726、143/143、239/239，集合完全一致 |
| CJK / <3 字符短词查询由 `query_graph_search` 内部 LIKE 回退承接 | 已实现 | cgd1p-fts-verify.md | `fn` match=0 / like=6,043，属设计回退（search.rs:91-116），判定 PASS |
| 只读路径 `ensure_graph_schema` 幂等（只读读路径不再因建虚表失败而 fail-soft） | 已实现 | cgd1p-fts-build.md | readonly ensure-schema idempotent: OK，`graph_fts_state` 标记 25,166 |
| `cw status files` 切 K 层计数（legacy 2301 → ~1479） | 部分实现 | cgd1p-fts-verify.md §4；cgd1p-fts-checkpoint.md §3 | FTS 卡标记「未达成（外部依赖 G-D1P-GOV-1）」不计入 PASS；GOV-1-M2 切库后治理 RPC 恢复，但 K 层计数仍需 `CW_CODEGRAPH_SOURCE=graph`（m2-verify 实测 files=2302、legacy），归 G-D3-GRAY |
| `graph_model.*` 治理 RPC 可用（消除 `E_GOVERNANCE_DB_UNAVAILABLE`） | 已实现 | cgd1p-fts-build.md §7（披露缺口）；cgd1pgov1-m2-verify.md | FTS 卡时因治理 schema 只在 governance.db 而不可用，后由 GOV-1-M2 切库修复（workspace/repo list 恢复） |
| CLI search 灰度限制修复（CLI 不传 `workspace_instance_id`，search 恒走 legacy 回退） | 未开发 | cgd1p-fts-verify.md §1/§6 | 披露为既有灰度限制，未修复；FTS graph 路径只能靠直接 SQL 验证 |
| 任务库权威统一（`daemon.json.task_db_path` 与真实任务权威一致） | 已实现 | cgd1p-runtime-checkpoint.md §2 | PASS：task_db_path 切至 callwarden.db，3 次重启卡片全可见 |
| 部署含 C1/C2/D2 能力的 runtime 二进制 | 已实现 | cgd1p-runtime-deploy.md；cgd1p-runtime-checkpoint.md §2 | PASS：新 exe SHA-256 `89CC0D8B…`（12-08），旧 `E6744F6D…` 已备份 |
| 重启不丢卡（配置驱动，连续 3 次重启零丢失） | 已实现 | cgd1p-runtime-verify.md §1/§2 | PASS：pid 17828→31368→24168，D1/D2/D3/本卡/FTS 卡全部可见 |
| workspace binding 有效且租约跨重启存活 | 已实现 | cgd1p-runtime-verify.md §3/§4 | 无 `E_TASK_WORKSPACE_UNBOUND`；executor lease 在两次重启后仍有效 |
| C1 正文三级回源（`workspace.file.symbol_content`） | 已实现 | cgd1p-runtime-verify.md §5 | 冒烟 PASS：返回 `content_source` + 2,190 字符正文，首行 `pub fn query_graph_search(` |
| C2 符号检索（`sql_fallback_search_symbols`，runtime 含 FTS5 trigram 代码路径） | 已实现 | cgd1p-runtime-verify.md §5 | 冒烟命中 `search.rs:52-117`；FTS 生产生效归 FTS 卡 |
| D2 观测面 `codegraph_source`（`query.status`，4 级灰度） | 已实现 | cgd1p-runtime-verify.md §5 | PASS：source=legacy、`graph_capable_commands=[symbol,file,search,stats]` |
| 环境级缺口修复：G-D2-ENV-1（task_db_path 不一致）、G-D2-ENV-2（新二进制上线前置）、G-D1-5（daemon 早于 C1/C2 提交） | 已实现 | cgd1p-runtime-checkpoint.md §3 | 三项均标记「已修复/已解除（本卡）」 |
| G-D2-ENV-3：A3 K 层计数对治理 schema/图库的隐式依赖 | 部分实现 | cgd1p-runtime-checkpoint.md §3 | 「部分」：任务库已统一；files 仍 legacy 计数，FTS 后仍受 graph source 灰度限制 |
| G-D1-4：生产 graph.db 无 FTS5 | 已实现 | cgd1p-runtime-checkpoint.md §3（「未修，归 T-1796686658959-3ffdd30c」）；cgd1p-fts-checkpoint.md | 后续由 FTS 卡落地达成 |
| `claim_current_step` / `matches_current_routing=null` handoff 投影缺口修复 | 未开发 | cgd1p-runtime-verify.md §3；cgd1p-runtime-checkpoint.md §3 | 既有缺口，本卡明确「不修复、不作为失败项」 |
| 默认 `CW_CODEGRAPH_SOURCE=legacy` 切至 graph 灰度放量 | 未开发 | cgd1p-runtime-checkpoint.md §4；cgd1pgov1-m2-audit.md §5（G-D3-GRAY） | 属 D2 决策/CG-D2-D3 灰度，未开启；K 层计数依赖此开关 |
| 治理 schema 与任务库统一方案决策（A/B/C 三方案比较，推荐方案 B） | 已实现 | cgd1p-gov1-decision.md；cgd1p-gov1-audit.md | 决策文档交付，audit 四门禁 PASS；决策时「待用户批准」，实施由后续 M1/M2 完成 |
| GOV-1-M1：两库任务数据并集迁移（只增不删） | 已实现 | cgd1pgov1-m1-verify.md；cgd1pgov1-m1-audit.md | 1,763 行插入 + 36 行定向更新，二次运行 0/0，B 零删除，验收 PASS |
| GOV-1-M2：任务库切回 governance.db + 回滚演练 | 已实现 | cgd1pgov1-m2-audit.md | 终态 task_db_path=governance.db；回滚 7.0s 恢复、前向 3.2s，B 侧数据零丢失，五门禁 PASS |
| GOV-1-M3：CG-D3 观察期起算条件复核 | 未开发 | cgd1p-gov1-decision.md §7；cgd1pgov1-m2-audit.md §6 | 依赖决策落地；audit 建议「观察期可正式起算（需停写拦截观察 + 零回退事件）」，未执行 |
| GOV-1-CFG：`governance_db_path` 是否显式写入 daemon.json | 未开发 | cgd1p-gov1-audit.md §5 | 未决项，原定交 M2 一并决定；M2 终态该键仍为默认解析 |
| GOV-1-M1-FK：governance.db 历史 FK 违例 433 条清理 | 未开发 | cgd1pgov1-m1-audit.md §3；cgd1pgov1-m2-audit.md §5 | 迁移前既有（433→433 新增 0），需独立治理卡（owner_route=planner） |
| GOV-1-M2-TC：`toolchain_db_path` 仍指向 callwarden.db 的迁移评估 | 未开发 | cgd1pgov1-m2-audit.md §5 | D3 退休前必须评估，否则退休后 toolchain RPC 失效 |
| GOV-1-M2-API：独立 RPC 报告当前任务库路径（`daemon.info.task_db`） | 未开发 | cgd1pgov1-m2-audit.md §5 | 建议项，本次以 daemon.json + 判别探针取证 |
| 幂等并集迁移脚本 `cgd1pgov1_m1_union.py`（`--dry-run`/`--report`） | 已实现 | cgd1pgov1-m1-migrate.md | 单事务失败整体回滚；自增主键碰撞、capture 语义重复、FK 顺序等踩坑均已处置 |
| 冲突裁定规则（同键以 `created_at`/`updated_at` 较新侧胜出并逐条披露） | 已实现 | cgd1pgov1-m1-migrate.md §4；cgd1pgov1-m1-audit.md | tasks 9 / task_steps 27 采纳 A 较新状态；task_assignments 26 条保留 B，P4 PASS |
| 两库迁移前快照备份（`m1-20261209_104119/`） | 已实现 | cgd1pgov1-m1-backup.md | SQLite 在线备份 API，sha256 留痕，可整库还原 |
| 切库脚本 `cgd1pgov1_m2_switch.py`（失败自动还原配置并重启） | 已实现 | cgd1pgov1-m2-switch.md §5 | 内置回滚：异常时覆盖还原 daemon.json 并重启；本次未触发 |
| 切库后治理 RPC 恢复 + callwarden.db 冻结为只读历史库 | 已实现 | cgd1pgov1-m2-verify.md；cgd1pgov1-m2-rollback.md | workspace/repo list 恢复；A 库切库后无新增（第三次同步 0/0） |
