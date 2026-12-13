# Stage1 提取：B3-preq-root
处理文件数：23

## 已处理文件
- .design/preq/review-t1795466680015-ua-r1.md
- .design/preq/review-t1795466681663-goodbuddy-r2.md
- .design/preq/findings-ledger.md
- .design/preq/task-map.md
- .design/preq/review-t8.md
- .design/preq/commit-b86e87b-attribution-note.md
- .design/preq/review-t11.md
- .design/preq/review-t10.md
- .design/preq/contracts-appendix.md
- .design/preq/resume-plan.md
- .design/preq/review-t1.md
- .design/preq/review-t2.md
- .design/preq/review-t3.md
- .design/preq/review-t4.md
- .design/preq/review-t5.md
- .design/preq/review-t6.md
- .design/preq/review-t7.md
- .design/preq/ac-map.md
- .design/preq/contracts.md
- .design/preq/flowchart.md
- .design/preq/mindmap.md
- .design/preq/requirements-brief.md
- .design/preq/symbol-anchor.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| 深读 Understand-Anything（UA）多 agent 代码理解插件分析报告 | 部分实现 | .design/preq/review-t1795466680015-ua-r1.md | 评审结论 BLOCKED（2🔴/7🟡：UA-01-01 动作矩阵与 change-classifier.ts 相反、UA-01-02 虚构 >10% symbol loss 阈值、UA-02-01 报告继承错误不可采信）；整改闭环未见记录 |
| 深读 goodbuddy：Electron 桌面 agent 实现分析报告 | 已实现 | .design/preq/review-t1795466681663-goodbuddy-r2.md | 评审 PASS（0🔴/2🟡/1💭）；报告回填 docs/reports/testcode-11-repo-analysis-2026-11-23.md；11 条借鉴点（可落地 6/需改造 3/不适用 2）；22 处锚点 19 逐字精确 |
| preq 治理 findings 记账台账（append-only） | 已实现 | .design/preq/findings-ledger.md | 30 条 findings 全程追加记账；批次落定：T8/T11/T10 三单闭环、T10-01 修复、G-2/G-3 双闭环、O-2 merge master |
| T10-01 snapshot_state 内存泄漏修复 | 已实现 | .design/preq/findings-ledger.md | 修复单 T-1795847624350-48202e98 已修并 merge 272d37c |
| G-2 http_dedup 对 mutation 失败响应误缓存修复（status 列） | 已实现 | .design/preq/findings-ledger.md | G-2-FIX 单 T-1795947698420-bedcbfb3，commit c8a7425；G-2 原定性推翻（真凶为 http_server.rs store_result） |
| G-3 handle_lease_status 无过期判定修复（惰性过期投影） | 已实现 | .design/preq/findings-ledger.md | G-3-FIX 单 T-1795947698505-ed0f98c7，commit b4b3d5e；双闭环 + 部署活体验证 PASS |
| submit_verdict 枚举映射修复 | 已实现 | .design/preq/findings-ledger.md | 单 T-1795922837228-250a8a00 closed，commit 9a2d8fe |
| preq 线 merge master + daemon 部署刷新（O-2 合并策略） | 已实现 | .design/preq/findings-ledger.md | merge dbc9994 + daemon 部署刷新完成 |
| T6-02 泄漏病灶 audit 卡（批次 4） | 部分实现 | .design/preq/findings-ledger.md | 单 T-1795894872707-25b337dc 用户放行执行中，step#1 已落 master 82935bf |
| preq 批次 1 七单（T1-T7）建单、派工与放行判据 | 已实现 | .design/preq/task-map.md | 七单全部闭环（findings-ledger 记录⑥确认批次 1 七单全部 closed） |
| daemon 整改回路 F1-F7（daemon_mutex/autostart 锁、web_gateway role=webui 注册、changes 回填、host_process_registry 死代码、CREATE_BREAKAWAY_FROM_JOB、reconcile_stale） | 部分实现 | .design/preq/task-map.md | §22 记载 F1-F5 已执行；F6/F7 仅记建单，闭环状态未见文档记录（F6 相关修复经 daemon-liveness 线 G-4 部署生效） |
| ADJ-EVIDAPP 独立单（handle_evidence_append lease 角色区分） | 待核验 | .design/preq/task-map.md | §28 建单 T-1795835014164-3e755900，闭环状态未记录 |
| web-observer-mvp（Web 观测面只读看板） | 已实现 | .design/preq/task-map.md | §29 单 T-1795469778065-1686c8a0：BLOCKED→整改→PASS→closed |
| MCP identity 装配 T1/T2/T3 三单 + C-1 孪生测试防线 | 已实现 | .design/preq/task-map.md | §31-32 记载三单闭环 |
| daemon-liveness 根因卡（9 steps） | 部分实现 | .design/preq/task-map.md | §33 立项 T-1795912295988-d2241a30，执行中，step#1/2 已落 master |
| F-3 后续单 pyproject package-data | 已实现 | .design/preq/task-map.md | §30 单 T-1795872106380-72d3c4ec closed |
| §30 登记的五缺口（MCP lease_acquire identity 缺陷等） | 未开发 | .design/preq/task-map.md | 仅登记为缺口，未见建单闭环记录 |
| work_next 派工过滤（REQ-PREQ-05 / AC-13） | 已实现 | .design/preq/review-t8.md | 评审 PASS（0 blocker/1 major/2 nit），commit 99cc716；红绿链语义精确，全量 2110 passed 对账闭合；findings-ledger 记录⑪确认关单 closed |
| work_next 之 provider 卡推荐与排序规则 | 未开发 | .design/preq/review-t8.md | deferred（brief 未决项 O4 open），T8 评审明确「不在本单验收范围」 |
| （执行/验证记录，无独立功能点） | - | .design/preq/commit-b86e87b-attribution-note.md | commit b86e87b 归属异常补记：7 个 preq T11/T10 证据文件被误带入提交，内容完整零丢失，不回滚历史、以补记留痕 |
| 投影测试补强（终态短路/多硬依赖/unbound fail-closed 四类回归防线，test-only） | 已实现 | .design/preq/review-t11.md | 评审 PASS（0 blocker/0 major/2 nit），commit 0dc8992（+189 行纯测试）；红绿链语义精确，独立复跑 10 passed |
| tester 独立复跑取证（关闭 F-1/T3-04/T6-02 三条 findings） | 已实现 | .design/preq/review-t10.md | 评审 PASS；复跑① capability 17 passed、复跑② 全量 2164 passed、复跑④ flaky 单测复绿未复现 |
| T10-01 snapshot_state 资源病态登记与隔离（skip 62 测试） | 已实现 | .design/preq/review-t10.md | finding 完整登记（可重放/局域化/不刷绿）并立后续修复单；根因后续已修复（见 findings-ledger，merge 272d37c） |
| task.status 治理投影 prerequisites 字段（REQ-PREQ-01 / AC-06 三处同构） | 已实现 | .design/preq/review-t3.md | 评审 PASS，commit 68e57a4（+194）；reviewer 独立复跑 3 + task_collab 190 全绿 |
| claim 硬依赖门禁 E_PREREQUISITE_NOT_MET（REQ-PREQ-02 / AC-07/08/09/10） | 已实现 | .design/preq/review-t4.md | 评审 PASS（+393/-21）；fail-closed 零副作用、DROP TABLE 注入回滚全绿；RPC 出口 message 收敛属 foundation 既有约束（governance 🟡） |
| capability 聚合接线（handle_health 暴露 prerequisite_gate_v1 三键，REQ-PREQ-03 / AC-11） | 已实现 | .design/preq/review-t5.md | 评审 PASS，commit e7164da（+48）；16 测试全绿，RP-05 回归不受影响 |
| preq 端到端集成测试（批次 1 五单集成闭环） | 已实现 | .design/preq/review-t6.md | 评审 PASS，commit 521514b（+412 行，4 个集成测试）；定向 27 passed，全量 2163 passed / 1 flaky（OS 资源瞬时，单独重跑绿，裁定不阻断） |
| v2 amendment 追加 prerequisite gate 设计章节 §8（REQ-PREQ-06 / AC-12） | 已实现 | .design/preq/review-t7.md | 评审 PASS，commit 147742e（+84 行）；🟡 孤儿提交归位由主理人处理（已留痕） |
| 分层前置满足判定引擎 evaluate_task_prerequisites（REQ-PREQ-04 / AC-01~03） | 已实现 | .design/preq/review-t1.md | 评审 PASS，commit e133f34（prerequisites.rs 651 行）；18 单测全绿；1🟡（契约数据源偏差，由 contracts-appendix.md 附录 C 固化） |
| capability 三常量声明（prerequisite_gate_v1，REQ-PREQ-03 声明半） | 已实现 | .design/preq/review-t1.md | commit e133f34；三键 name/schema_version/enabled 与 T5 接线逐字一致 |
| next_action 投影 prerequisites 字段（REQ-PREQ-01 / AC-04/05） | 已实现 | .design/preq/review-t2.md | 评审 PASS，权威交付 40a21d4；双实现裁决 O-1：平行实现 b950e36 落选退出（实现分支废弃，非功能废弃） |
| AC 验收映射表（AC-01~AC-13） | 已实现 | .design/preq/ac-map.md | 设计工件（R3 冻结）；AC-01~12 经批次 1 各单 PASS + T10 复跑验证，AC-13 经 T8 PASS 验证 |
| 六张契约卡（卡 1 判定引擎 / 卡 2 capability / 卡 3 next_action / 卡 4 status 投影 / 卡 5 claim 门禁 / 卡 6 work_next） | 已实现 | .design/preq/contracts.md | 设计基线（冻结）；逐条核验通过；数据源等措辞偏差由 contracts-appendix.md 固化权威口径 |
| preq 端到端数据流设计（判定引擎流/claim 门禁流/投影层流/work_next 派工流） | 已实现 | .design/preq/flowchart.md | R1 设计工件（含异常分支）；对应实现均已落地 |
| preq 六阶段设计流程思维导图（R0 澄清→R5 续开发） | 已实现 | .design/preq/mindmap.md | 设计工件；R0-R5 各阶段全部走完 |
| preq 需求基线（六条 REQ-PREQ-04/01/02/03/06/05、方案 A 选定、8 类异常矩阵、未决项） | 已实现 | .design/preq/requirements-brief.md | R3 已用户确认冻结（基线提交 8b1a1e3e，2026-11-26）；六条 REQ 全部落地（见各单评审）；2 个 open 未决项中 schema_version 已由 T1 闭环，work_next 排序规则仍 open |
| 15 条符号锚定表（数据层 5 项复用、判定引擎/capability/错误码新增、投影/claim/work_next/接线扩展、MCP 透传复用） | 已实现 | .design/preq/symbol-anchor.md | R2 设计工件；T1-T8 均按锚点落地（T1 与 T5 同文件串行约束已按 daemon 实际单调整） |
| preq 续开发计划（T3 僵尸 lease 恢复路径 + 三条链 + 未决项 O-1..O-8） | 已实现 | .design/preq/resume-plan.md | design-only 复核计划已交付并按计划执行闭环：T3 恢复、T4/T5 认领实现、T6 集成测试均 PASS |
| 契约附录（聚合投影键值映射口径 / binding 缺失 fail-closed / 数据源 task_dependencies / is_informational 词汇对照） | 已实现 | .design/preq/contracts-appendix.md | append-only 设计工件（批次落定裁定交付，2026-11-28）；覆盖 F-2/F-3/T2-05/T1-01/T7-03 五条 findings，与 findings-ledger 对账一致 |
