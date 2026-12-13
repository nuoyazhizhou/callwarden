# Stage1 提取：E4-cgd-rest

处理文件数：42

## 已处理文件

- .design/architecture-adr-convergence/evidence/cgd1-attribution.md
- .design/architecture-adr-convergence/evidence/cgd1-full-matrix-diff.md
- .design/architecture-adr-convergence/evidence/cgd1-checkpoint.md
- .design/architecture-adr-convergence/evidence/cgd1-precheck.md
- .design/architecture-adr-convergence/evidence/cgd2-checkpoint.md
- .design/architecture-adr-convergence/evidence/cgd2-legacy-fallback.md
- .design/architecture-adr-convergence/evidence/cgd2-switch.md
- .design/architecture-adr-convergence/evidence/cgd2-precheck.md
- .design/architecture-adr-convergence/evidence/cgd3gap-audit.md
- .design/architecture-adr-convergence/evidence/cgd3gap-m3-observe.md
- .design/architecture-adr-convergence/evidence/cgd3gap-m2api-deploy.md
- .design/architecture-adr-convergence/evidence/cgd3gap-m2api-impl.md
- .design/architecture-adr-convergence/evidence/cgd3gap-m2tc-switch.md
- .design/architecture-adr-convergence/evidence/cgd3gap-precheck.md
- .design/architecture-adr-convergence/evidence/cgd3-precheck.md
- .design/architecture-adr-convergence/evidence/cgd31-precheck.md
- .design/architecture-adr-convergence/evidence/cgd31-test.md
- .design/architecture-adr-convergence/evidence/cgd31-audit.md
- .design/architecture-adr-convergence/evidence/cgd31b-test.md
- .design/architecture-adr-convergence/evidence/cgd31b-audit.md
- .design/architecture-adr-convergence/evidence/cgd33-precheck.md
- .design/architecture-adr-convergence/evidence/cgd33-test.md
- .design/architecture-adr-convergence/evidence/cgd33-audit.md
- .design/architecture-adr-convergence/evidence/cgd33b-test.md
- .design/architecture-adr-convergence/evidence/cgd33b-audit.md
- .design/architecture-adr-convergence/evidence/cgd34-precheck.md
- .design/architecture-adr-convergence/evidence/cgd34-test.md
- .design/architecture-adr-convergence/evidence/cgd34-audit.md
- .design/architecture-adr-convergence/evidence/cgd13-precheck.md
- .design/architecture-adr-convergence/evidence/cgd13-backup.md
- .design/architecture-adr-convergence/evidence/cgd13-rebuild.md
- .design/architecture-adr-convergence/evidence/cgd13-coverage.md
- .design/architecture-adr-convergence/evidence/cgd13-audit.md
- .design/architecture-adr-convergence/evidence/cgc1-precheck.md
- .design/architecture-adr-convergence/evidence/cgc1-three-tier-read.md
- .design/architecture-adr-convergence/evidence/cgc1-byte-equality.md
- .design/architecture-adr-convergence/evidence/cgc1-verify.md
- .design/architecture-adr-convergence/evidence/cgc1-checkpoint.md
- .design/architecture-adr-convergence/evidence/cgc2-precheck.md
- .design/architecture-adr-convergence/evidence/cgc2-fts5.md
- .design/architecture-adr-convergence/evidence/cgc2-topn-diff.md
- .design/architecture-adr-convergence/evidence/cgc2-checkpoint.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
| --- | --- | --- | --- |
| CG-D1 全量矩阵用例归因（v7 参照判据 / v8-only 判据，34 用例） | 已实现 | cgd1-attribution.md | 归因完成并已记录：6 failed（非 8），全部 v8-only；invalid_scope 22 vs 12 计数不一致需 i1a/c1a、i1b/c1b 双复核 |
| CG-D1 全量矩阵差异对拍（55 符号 legacy vs graph） | 已实现 | cgd1-full-matrix-diff.md | legacy=graph 54/55；1 处 mismatch（symbol_not_found 错误格式漂移），已记录并登记缺口 G-D1-2，未静默通过 |
| CG-D1 收口门禁（G-D1-1~G-D1-4 全绿） | 已实现 | cgd1-checkpoint.md | 8 passed / 0 failed；登记缺口 G-D1-2（错误格式）、G-D1-3（全量重索引）、G-D1-4（休眠代码保留） |
| CG-D1 全量矩阵 precheck（fail-closed 只读核对） | 已实现 | cgd1-precheck.md | 决策矩阵 34/34、read_only=0，precheck 结论 PASS（fail-closed，34/34 未实跑）；本卡后续由 cgd13 系列完成全量重索引收口 |
| CG-D2 收口门禁（G-D2-1~G-D2-4 全绿） | 已实现 | cgd2-checkpoint.md | 12 passed / 0 failed；登记缺口 G-D2-5（search 排序）、G-D2-2b（git 历史覆盖）、G-D2-1c（合并边界成对冲突检测） |
| CG-D2 legacy 回退判定（12 不变量） | 已实现 | cgd2-legacy-fallback.md | 4 passed / 0 failed，12 项不变量核验完成 |
| CG-D2 灰度切换判定（灰度策略证据） | 已实现 | cgd2-switch.md | 8 passed / 0 failed；1 条计时敏感用例 skip（model_policy.json 缓存过期断言，G-D2-1c） |
| CG-D2 灰度切换 precheck（fail-closed 只读核对） | 已实现 | cgd2-precheck.md | 结论 PASS（fail-closed，31/31 未实跑）；登记缺口 G-D2-5（search 排序） |
| CG-D3 前置缺口收口 audit（只读复核） | 已实现 | cgd3gap-audit.md | 结论 PASS 17/18（1 项缺口登记：governance.db 预期表与 Xn 注册不完整） |
| M3 停写观察期起算记录 | 已实现 | cgd3gap-m3-observe.md | 起算时刻 2026-12-09 12:27:02（2026-12-16 满期），4 项起算条件全部满足，基线（含 3 天记录）已落盘 |
| 停写观察期 ≥7 天零回退（M3 观察窗口） | 部分实现 | cgd3gap-m3-observe.md | 观察期进行中（in_progress）：2026-12-09 起算，2026-12-16 满期后方可进入移库评估 |
| M2-API 部署（新 exe 构建 + runtime 切换 + daemon 重启） | 已实现 | cgd3gap-m2api-deploy.md | 部署完成，5 项验收全部通过，回滚路径已定义 |
| M2-API query.status 路径观测面（task_db_path / toolchain_db_path 观测字段） | 已实现 | cgd3gap-m2api-impl.md | handle_status 新增 2 个观测字段，17 passed / 0 failed（含 4 个新测试）；已知观测限制（--config OnceLock 路径不可读）已登记 |
| M2-TC toolchain 数据迁移独立库 + toolchain_db_path 切换 | 已实现 | cgd3gap-m2tc-switch.md | 迁移完成，全部检查通过（原全量库拆分） |
| CG-D3 前置缺口收口 precheck（M2-TC + M2-API + M3） | 已实现 | cgd3gap-precheck.md | 结论 PASS（无阻塞项），缺口范围 M2-TC + M2-API + M3 |
| CG-D3 停写旧库观察期与 #6 移库（总编排卡） | 部分实现 | cgd3-precheck.md | PRECHECK FAILED（fail-closed）保持 open；其登记的前置缺口 G-D3-1/G-D3-3/G-D3-4 已分别建卡实现（cgd31/cgd33/cgd34 系列），但观察期进行中，回滚演练（重跑）、移库、最终 audit 均未执行 |
| 冷加载链旧库权威源解耦（G-D3-1 原始缺口登记） | 已实现 | cgd3-precheck.md | 登记时为未开发（snapshot_state.rs L268-404 冷加载要求旧库可读、SQLite 自动建空库）；后由 cgd31 系列卡实现闭合（见 cgd31-audit.md） |
| 旧库停写拦截与写入事件计数（G-D3-3 原始缺口登记） | 已实现 | cgd3-precheck.md | 登记时为未开发；后由 cgd33/cgd33a/cgd33b 系列卡实现（见 cgd33b-audit.md） |
| 回退事件埋点与日聚合（G-D3-4 原始缺口登记） | 已实现 | cgd3-precheck.md | 登记时为未开发；后由 cgd34 系列卡实现（见 cgd34-audit.md） |
| D1 全绿 + D2 灰度放量 + ≥7 天观察期（G-D3-5 时间窗口） | 部分实现 | cgd3-precheck.md | D1 已全绿（cgd1 系列）、D2 已交付（cgd2 系列）；观察期 2026-12-09 起算、2026-12-16 满期，尚未结束 |
| daemon.json.task_db_path 与真实任务库不一致修正（G-D2-ENV-1） | 未开发 | cgd3-precheck.md | 用户决定交后续部署卡统一修正，本卡不动配置 |
| CG-D3-1 冷加载 fail-open 根因定位与 fail-closed 链设计（precheck） | 已实现 | cgd31-precheck.md | 根因定位完成（4 个根因：open_file WAL 可恢复、readonly=on 脱离、77KB 空库人工修复、baseline marker 未实现）；K 层/overlay 起点的 fail-closed 冷加载链与启动 marker 设计已冻结 |
| CG-D3-1 冷加载 fail-closed 回归（单测取证） | 已实现 | cgd31-test.md | 26 passed / 0 failed（原 20 + 新增 6 个冷加载 fail-closed 用例）+ backup_case3_create、cold_load_failure_reason_no_readable_root |
| CG-D3-1 冷加载 fail-closed 收口（R2） | 已实现 | cgd31-audit.md | G-D3-1 closed（adjudicator applied/closed）；D1-D5 全 PASS，R2-P1/P2/P3 证据齐备 |
| 冷加载启动语义 marker（M0 拒绝启动 / M1 基线失效 / M2 健康冷加载） | 已实现 | cgd31-audit.md | M0/M1/M2 均已标记（refuse_startup / baseline_drift / healthy_cold_load） |
| cold_load_baseline 基线与 baseline_expired 漂移 fail-closed | 已实现 | cgd31-audit.md | M0/M1 两 marker 一致时才记录 baseline（baseline_recorded 已记录）；漂移触发 fail-closed 已验证 |
| Python local 模式回滚链（R2-G1-P1/P2/P3） | 已实现 | cgd31-audit.md | Python 本地路径回滚链 3/3 通过 |
| K-native 冷加载 loader（G-D3-1-K） | 未开发 | cgd31-audit.md | 相邻缺口登记（owner_route=planner，本卡未实施） |
| 其余 codegraph open 读取点收编（G-D3-1-W） | 未开发 | cgd31-audit.md | 相邻缺口登记（owner_route=planner，本卡未实施） |
| CG-D3-1b wal_checkpoint 不建空库（C1-C4）单测取证 | 已实现 | cgd31b-test.md | 23 passed / 0 failed（原 20 + 新增 3：缺库/WAL 缺失/readonly 模式不建文件） |
| CG-D3-1b R1 与错误码契约收口 | 已实现 | cgd31b-audit.md | R1 闭合（缺库自动建空库问题已修）；错误码契约文档化（docs/design/abi-error-code-contract.md §4.1.1）；G-D3-1-K、G-D3-1-W 相邻缺口登记 |
| CG-D3-3 停写拦截与计数埋点（precheck，D1-D6 门禁定义） | 已实现 | cgd33-precheck.md | precheck 完成（9 步盘点 + 守卫 0-pass 证据）；fail-closed 语义：满足 fail-closed 条件才放行 |
| CG-D3-3 legacy 写守卫与停写事件（单测取证） | 已实现 | cgd33-test.md | 24 passed / 0 failed（原 19 + 新增 5）+ fs_handlers 29 passed（原 26 + 新增 3） |
| CG-D3-3 legacy 写守卫（停写拦截，audit） | 已实现 | cgd33-audit.md | G-D3-3a 闭合（adjudicator applied/closed）；D2 24 passed、D3 29 passed、D4 3 个停写事件已写；refresh/build/remove 停写单点用例（C4-A/C4-B）缺配套 |
| E2-E4 跨端到端停写演练（refresh/build/remove 全链路） | 未开发 | cgd33-audit.md | 遗留登记：refresh/build/remove 单点用例已存在，但跨端到端演练未执行 |
| snapshot_state.rs 写收敛点接入（G-D3-3b-M，原相邻缺口） | 已实现 | cgd33-audit.md | cgd33-audit 登记为相邻缺口；后由 cgd33b 卡实现（见 cgd33b-audit.md E1-E4） |
| Python local 模式停写采集（G-D3-3-P） | 未开发 | cgd33-audit.md | 边界明确：daemon 权威模式下不生效；相邻缺口登记 |
| 停写事件 RPC/CLI 读取入口（G-D3-3-API） | 未开发 | cgd33-audit.md | 无任何 RPC/CLI 停写事件读取入口；相邻缺口登记 |
| CG-D3-3b 模块注册与冷加载写收敛点接入（回归验证） | 已实现 | cgd33b-test.md | 4 passed / 0 failed（legacy_write_guard 参与编译且用例可执行）+ snapshot_state 71 passed / 0 failed（重跑） |
| CG-D3-3b 模块注册与 snapshot.open_codegraph_db_write 接入（audit） | 已实现 | cgd33b-audit.md | E1-E4 全 PASS；遗留：端到端演练未执行（G-D3-3-P python local / G-D3-3-API 无 RPC 读取入口） |
| CG-D3-4 回退判定点枚举与「零回退」判据（precheck） | 已实现 | cgd34-precheck.md | precheck 完成：完成定义 D1-D4（事件 schema/采集门禁/日聚合/单测）、6 步骤，回滚演练为核心判据 |
| CG-D3-4 回退事件埋点与日聚合（单测取证） | 已实现 | cgd34-test.md | 18 passed / 0 failed（原 12 + 新增 6），codegraph_source 模块 |
| CG-D3-4 回退事件埋点收口（指标定义 + 采集 + 日聚合） | 已实现 | cgd34-audit.md | G-D3-4 closed（adjudicator applied/closed）；D1-D5 全 PASS |
| stats 级回退可观测性（G-D3-4-M） | 未开发 | cgd34-audit.md | 相邻缺口登记（owner_route=planner，本卡未实施） |
| 回退事件 RPC/CLI 读取入口（G-D3-4-API） | 未开发 | cgd34-audit.md | 相邻缺口登记：无任何 RPC/CLI 读取入口 |
| Python local 模式回退事件采集（G-D3-4-P） | 未开发 | cgd34-audit.md | 边界明确：daemon 权威模式下不生效；相邻缺口登记 |
| CG-D1-3 全量重索引前只读基线（precheck，三源基数探针） | 已实现 | cgd13-precheck.md | 只读核验完成（K 层/legacy/git 三源基数、同口径集合差 91.19% 覆盖、runtime 构建时效核验），重建路径确定 |
| CG-D1-3 graph.db 备份与哈希校验（backup） | 已实现 | cgd13-backup.md | 备份 sha256 双向一致，回滚步骤可复现（A5） |
| CG-D1-3 graph.db 全量重建（真实 commit SHA） | 已实现 | cgd13-rebuild.md | 重建完成（commit 8a87e2a…，snapshot_entries=1462，blob_symbols=22661）；reused=true 响应字段与库内事实不符已如实披露 |
| CG-D1-3 A1-A5 硬门禁判定（coverage verify） | 已实现 | cgd13-coverage.md | all_pass=true（A1 真实 SHA / A2 文件集合 0.14% 已知差异 / A3 符号偏差 0.32% / A4 FTS 同步 / A5 回滚可用）；reviewer F1 判据缺陷已修复并复跑通过 |
| CG-D1-3 全量重索引收口（G-D1-3 关闭） | 已实现 | cgd13-audit.md | G-D1-3 缺口证据面闭合；legacy codegraph 面零写入证明；相邻缺口交 Planner |
| 生产 runtime 部署更新 + file_instance_map 建表回填（G-D1-3-ADJ-1） | 未开发 | cgd13-audit.md | 相邻缺口登记：生产 runtime（2026-12-08 构建）早于 B0..C3，graph.db 无 file_instance_map，B 组读路径与 H 层迁移外键生产不可用 |
| resolved_edges 与 H 层 file_versions 数据面（G-D1-3-ADJ-2） | 未开发 | cgd13-audit.md | 相邻缺口登记：重建后 resolved_edges=0、file_versions=0，属 B 组/H 层迁移卡 |
| legacy 979 条绝对路径重复行清理（G-D1-3-ADJ-3） | 未开发 | cgd13-audit.md | 相邻缺口登记：legacy 符号计数被放大（A3 已用共有路径口径规避），需独立写库授权卡 |
| DEFAULT_BASELINE bin/ 规则排除源码目录复开（G-D1-3-ADJ-4） | 未开发 | cgd13-audit.md | 相邻缺口登记：覆盖上限 1462/1464（bin/cw.js、cw_daemon.rs 被排除），需独立设计决策卡 |
| CG-C1 正文读取三级回源（precheck 口径冻结与现状勘察） | 已实现 | cgc1-precheck.md | precheck 完成：① 磁盘 → ② git show <commit>:<path> → ③ CAS 顺序、CAS 文件正文结构性 miss 事实约束、验收计划全部冻结 |
| CG-C1 文件正文三级回源落地（implement） | 已实现 | cgc1-three-tier-read.md | fs_body_read.rs 新增（约 600 行），handle_file_read 支持可选 commit 历史读取；8 passed + fs_handlers 72 passed |
| CG-C1 符号正文 = 文件正文 + [start_line,end_line] 重切 + CAS 兜底 | 已实现 | cgc1-three-tier-read.md | graph.db blob_symbols 行范围重切；文件正文三级全 miss 时经 symbol_hash 命中 cas_symbol_contents（content_source=cas） |
| CG-C1 正文与旧库逐字节相等验收 | 已实现 | cgc1-byte-equality.md | 8/8 单测通过；真实仓 50 文件抽样 same=50 diff=0；git 级零漂移；CAS 文件正文结构性 miss 如实报告 |
| CG-C1 编译/RPC 契约/变更边界复核（verify） | 已实现 | cgc1-verify.md | cargo check 通过（仅存量告警）；响应字段纯加性（content_source）；RPC dispatch 签名未改；禁项扫描 0 |
| CG-C1 正文三级回源交付审计（checkpoint） | 已实现 | cgc1-checkpoint.md | executor 侧 5/5 步骤完成，与卡口径逐条对账通过；交付待独立 Reviewer 盲审 → Adjudicator 裁决 |
| CAS 文件正文第③级逐字节重建 | 未开发 | cgc1-checkpoint.md | 结构性限制：cas_file_cache（legacy/graph 两版 DDL）无正文列、无 path→content_hash 映射；代码如实报错并列出三级原因，未伪造 |
| fs_handlers.rs 存量超 3000 行整体拆分 | 未开发 | cgc1-checkpoint.md | 遗留披露：本次以 #[path] 新模块挂载避免膨胀；整体拆分不属本卡白名单，另立任务 |
| CG-C2 graph.db FTS5 trigram 检索（precheck + implement） | 已实现 | cgc2-precheck.md | external-content FTS5 trigram（blob_symbols_fts）+ 3 同步触发器 + 一次性 rebuild；10+13+26 测试全绿 |
| CG-C2 CJK 与 <3 字符查询 LIKE 回退 | 已实现 | cgc2-fts5.md | build_fts_query 对 CJK/<3 字符返回 Err → name/local_qualified_name LIKE '%q%'；FTS 执行失败同样回落（单测钉住） |
| CG-C2 Top-N 命中集合与旧库差异 ≤1% 验收 | 已实现 | cgc2-topn-diff.md | 同语料 300 符号×7 查询单测 ≤1%；真实库 14,156 符号对照全集 8 查询 Top-20 差异 0/110 = 0%；残差全部归因摄入/映射（G 组范围） |
| CG-C2 FTS5 trigram 交付审计（checkpoint） | 已实现 | cgc2-checkpoint.md | executor 侧 4/4 步骤完成，与卡口径逐条对账通过；交付待独立 Reviewer 盲审 → Adjudicator 裁决 |
| trigram 索引全量迁移成本评估 | 未开发 | cgc2-checkpoint.md | 披露登记：索引体积/构建时间随符号数线性增长；本卡只交付 schema + 回填机制，全量迁移成本属迁移任务（precheck 已登记风险） |
| query.search GraphStore 内存检索 graph 模式接线 | 未开发 | cgc2-checkpoint.md | 遗留披露：graph 模式下需 GraphStore 从 graph.db 装载的能力，属后续接线任务，不在本卡白名单 |

---

## 说明

- 本批次为 CG-C1/CG-C2（cutover 前置能力卡）与 CG-D1/D2/D3（对拍、灰度、停写观察期）的 precheck/implement/test/verify/audit/checkpoint 证据文档。
- 状态判定依据：文档内部状态标记（closed/PASS/all_pass=true/失败计数）优先，其次结论性陈述。
- 值得注意：CG-D3 总卡（停写观察期与 #6 移库）仍为 open（PRECHECK FAILED），其前置缺口已分别建卡实现；M3 观察期 2026-12-09 起算、2026-12-16 满期；多处「无 RPC/CLI 读取入口」「Python local 模式不生效」为跨卡共性未开发缺口。

