# Stage1 提取：F2-trae-cn-memory

处理文件数：25

## 已处理文件

- .trae-cn/memory/a_prime_39_card_governance_recovery_implementation_backlog.md
- .trae-cn/memory/a_prime_unverified_verdict_planner_preflight.md
- .trae-cn/memory/a_prime_unverified_verdict_recovery_plan.md
- .trae-cn/memory/a_prime_task_issue_register.md
- .trae-cn/memory/epic_role_contract_impact_audit.md
- .trae-cn/memory/cw_task_create_role_contract_root_cause.md
- .trae-cn/memory/T-1787721165244-93dff614.contract.bootstrap.evidence.md
- .trae-cn/memory/work_record_T-1787721165244-93dff614.md
- .trae-cn/memory/reviewer_work_record_T-1787322971676-e9aae4d4.md
- .trae-cn/memory/reviewer_work_record_T-1787323460404-b425b074.md
- .trae-cn/memory/CLI083_task_quality_schema_root_cause.md
- .trae-cn/memory/reviewer_work_record_T-1787322799648-dc001930.md
- .trae-cn/memory/work_record_T-1787322799418-ce4698f0.md
- .trae-cn/memory/work_record_T-1787322799648-dc001930.md
- .trae-cn/memory/work_record_T-1787293451688-c14b1e44.md
- .trae-cn/memory/tool_errors.archive.md
- .trae-cn/memory/enterprise_daemon_vertical_slice_plan.md
- .trae-cn/memory/graphstore_shared_symbols_results.md
- .trae-cn/memory/graphstore_shared_symbols_plan.md
- .trae-cn/memory/graphstore_staged_loading_plan.md
- .trae-cn/memory/graphstore_backward_positions_plan.md
- .trae-cn/memory/gc_ignore_walk_optimization_plan.md
- .trae-cn/memory/p7_1m_x3_results.md
- .trae-cn/memory/p7_recheck_graphstore_memory_plan.md
- .trae-cn/memory/p7_callee_id_plan.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| R0 孤儿 claim 一次性恢复（释放 39 张 UNVERIFIED 卡的 stale Executor claim） | 未开发 | .trae-cn/memory/a_prime_39_card_governance_recovery_implementation_backlog.md | backlog 任务书，无完成标记；计划用 `cw task claim-recover T-... --role executor` 逐卡释放，未执行 |
| G1 `task.claim.recover` 正式命令面（Rust handler→dispatch/capability→Python thin client→CLI） | 部分实现 | .trae-cn/memory/a_prime_39_card_governance_recovery_implementation_backlog.md | 文档自述 "Rust 中已有 handle_task_claim_recover"，但 dispatch.rs/cli/main.py/Python thin client 均未发布 |
| G2 `cw task create`/`task.split` 原子三角色合同初始化 + daemon-only 路由 | 未开发 | .trae-cn/memory/a_prime_39_card_governance_recovery_implementation_backlog.md | backlog 规划项；现行 AGENTS.md 仍记载 CLI 仅 --title/--desc/--steps，佐证未落地 |
| G3 current governance projection 只读接口（`task.governance_projection.get`） | 未开发 | .trae-cn/memory/a_prime_39_card_governance_recovery_implementation_backlog.md | backlog 规划项，仅出现 RPC/CLI 伪代码，无实现痕迹 |
| G4 normalization registry/runtime 收敛（单一权威 + 兼容读取） | 未开发 | .trae-cn/memory/a_prime_39_card_governance_recovery_implementation_backlog.md | backlog 规划项 |
| G5 task-bound reviewer verdict 校验脚本/集成测试 | 未开发 | .trae-cn/memory/a_prime_39_card_governance_recovery_implementation_backlog.md | backlog 规划项 |
| G6 CLI-004 daemon handler HTTP thin client 修复 | 未开发 | .trae-cn/memory/a_prime_39_card_governance_recovery_implementation_backlog.md | backlog 规划项（P0 阻断） |
| R1/R2/R3 39 张 UNVERIFIED 卡分波次逐卡独立复审恢复 | 未开发 | .trae-cn/memory/a_prime_39_card_governance_recovery_implementation_backlog.md | 恢复队列（波次 1-3），无执行标记 |
| A/B/C 分支归因恢复方案（阶段 0-4、串行队列） | 未开发 | .trae-cn/memory/a_prime_unverified_verdict_recovery_plan.md | 方案文档，各阶段无完成标记 |
| runtime authority 收敛：canonical migration 幂等播种 verdict-normalization/v1 rule（`seed_verdict_normalization_rule`） | 已实现 | .trae-cn/memory/a_prime_unverified_verdict_recovery_plan.md | 文档引用 [3]：Rust storage storage.rs 1417-1477 已有该 migration（compat schema + canonical schema 同事务播种） |
| verdict.submit 同事务重校验（workspace/step/contract/normalization binding + reviewer lease 重检） | 已实现 | .trae-cn/memory/a_prime_unverified_verdict_recovery_plan.md | 文档引用 [2]：verdict_evidence_gate.rs 536-792 已有 |
| task-bound `verdict.submit` 入口（CLI→daemon，携带 task/step/contract triples） | 部分实现 | .trae-cn/memory/a_prime_unverified_verdict_recovery_plan.md | "现有 T-1787721165244-93dff614 虽已有未提交的入口实现"，且被 UNVERIFIED Gate 阻断 |
| `task.contract_revise` handler/dispatch/CLI 路由 | 部分实现 | .trae-cn/memory/a_prime_unverified_verdict_recovery_plan.md | domain 已存在于 task_contract_revise.rs，但 dispatch.rs/cli/main.py 无路由（只读检索确认） |
| A′ 186 张任务卡逐卡只读审计（CLI-01—96、MCP-001—070、INT-001、SRV-001—019） | 已实现 | .trae-cn/memory/a_prime_task_issue_register.md | 执行完成：186 卡全部唯一映射并取得 authority 状态（30 closed/17 in_progress/139 review），0 映射缺口 |
| cw CLI 子命令 → Rust daemon HTTP thin client 迁移（96 卡） | 部分实现 | .trae-cn/memory/a_prime_task_issue_register.md | 多数卡 review 待独立 verdict；39 张 BLOCKED（UNVERIFIED）；CLI-083 P0 缺陷复现 |
| cw MCP 工具 → Rust daemon native 迁移（70 卡） | 部分实现 | .trae-cn/memory/a_prime_task_issue_register.md | 多数 review 待审，5 张 BLOCKED（MCP-002/003/005/006/017/023/024/025/026 中若干） |
| server 模块 → Rust daemon 迁移（SRV-001—019） | 部分实现 | .trae-cn/memory/a_prime_task_issue_register.md | SRV-003~019 in_progress 交付中；SRV-002 BLOCKED（治理投影篡改风险，P2） |
| INT-001 `stats_top_files` → Rust daemon native 迁移 | 未开发 | .trae-cn/memory/a_prime_task_issue_register.md | P0：Python authority `_stats_top_files` 残留 defect 已复现，待修复 |
| Epic 200 后代 role_contract 完整性只读审计 | 已实现 | .trae-cn/memory/epic_role_contract_impact_audit.md | 执行完成：196/200 完整，4 缺失（2.0%），1 个 open blocker（T-1787209948470-a59bcf9c BLOCKED） |
| 4 个缺失 legacy role_contract 任务的恢复流程（legacy-contract restoration） | 未开发 | .trae-cn/memory/epic_role_contract_impact_audit.md | 仅"推荐修复顺序"，无完成标记 |
| `cw task create` 根因分析（task_contracts 写入但 role_contracts 未写入 → bootstrap 断裂） | 已实现 | .trae-cn/memory/cw_task_create_role_contract_root_cause.md | 分析完成：CLI `cmd_create_task` 未传 role_contracts，daemon `bootstrap_task_contracts` 原子事务只补已有契约 |
| `cw task create` 最小修复（受控 role contract input、同事务写入、fail-closed、端到端测试） | 未开发 | .trae-cn/memory/cw_task_create_role_contract_root_cause.md | 修复方向建议，无完成标记；与 G2 同源 |
| task.contract_bootstrap 一次性裁决者引导（补齐缺失 Task/Role/step 治理投影） | 已实现 | .trae-cn/memory/T-1787721165244-93dff614.contract.bootstrap.evidence.md | 该引导已实际执行并留有证据：新增/确认 1 task contract、3 role contracts、1 step binding |
| task-bound reviewer verdict 创建 CLI（T-1787721165244-93dff614，trace_verdict_contract 步骤） | 部分实现 | .trae-cn/memory/work_record_T-1787721165244-93dff614.md | 工作记录启动时步骤 in_progress；后续文档证实有未提交实现，任务卡因孤儿 claim/UNVERIFIED 阻断 |
| cw local-close → Rust daemon HTTP thin client（CLI-079）+ 无本地 DB 回退核验 | 部分实现 | .trae-cn/memory/work_record_T-1787322799418-ce4698f0.md | 实现步骤已落地；复检确认 `_local_close` 现抛 SharedTaskWriterRequiredError（fail-closed），但治理链 BLOCKED 待新 verdict |
| CLI-083 根因分析（task_quality_findings 严重度列 runtime 缺失诊断） | 已实现 | .trae-cn/memory/CLI083_task_quality_schema_root_cause.md | 分析完成：权威 schema 与 authority DB 均含 severity，runtime daemon 打开了不同 DB 或缺列级迁移 |
| CLI-083 幂等列级 compatibility migration（ALTER TABLE ADD COLUMN severity/details） | 未开发 | .trae-cn/memory/CLI083_task_quality_schema_root_cause.md | 修复建议，无完成标记；register 复检 P0 缺陷仍复现（`no such column: details`） |
| 企业 daemon 最小可部署纵切片（共享 snapshot 查询闭环、UDS 协议+SO_PEERCRED+ACL、客户端与 `cw daemon` 命令面、Linux 双 UID 验收） | 已实现 | .trae-cn/memory/enterprise_daemon_vertical_slice_plan.md | 计划本身无状态标记；经后续 D0 跨平台 daemon 化落地——implementation-status.md D0 表 UDS/命名管道传输、Peer_Credential、CLI daemon 命令面均 ✅，cli/daemon_commands.py `serve` 已存在 |
| Enterprise SnapshotManager 共享 SymbolTable（`Arc<SymbolTable>`，消除阶段/全量双副本） | 已实现 | .trae-cn/memory/graphstore_shared_symbols_plan.md | 配套 results 文档证实：Rust 50 单元测试 + Python 19 回归通过，RSS 峰值降 27% |
| GraphStore 共享 SymbolTable 验收与 RSS 基准（snapshot v2 round-trip、stage/full 隔离、1M/3M 基准） | 已实现 | .trae-cn/memory/graphstore_shared_symbols_results.md | 验收结果文档：全部通过；1M 双副本 1546MB→1138MB（-27%）；PySnapshotCache 查询 API（get_symbol/callers/callees）已暴露 |
| GraphStore 分级加载（symbols 先行、后台全量发布、calls 查询等待/降级） | 已实现 | .trae-cn/memory/graphstore_staged_loading_plan.md | 代码落地：server/abi_contract_service.py `LOAD_STATE_SYMBOLS_READY`、db/db_base.py `_wait_for_calls_ready`（后台加载时轮询等待）；shared_symbols_results 验收 stage/full 隔离与 snapshot v2 round-trip 通过 |
| 反向调用边 CSR 压缩（backward_positions/backward_offsets u32 置换，替代 full Vec<(u32,u32)>） | 已实现 | .trae-cn/memory/graphstore_backward_positions_plan.md | 代码落地：rust_ext/src/graph.rs 存在 `backward_positions: Vec<u32>` + `backward_offsets: Vec<usize>` CSR，与计划设计逐字段一致 |
| GC IgnoreMatcher 遍历优化（逐目录 .gitignore 索引 + 目录剪枝 + 祖先链规则应用） | 已实现 | .trae-cn/memory/gc_ignore_walk_optimization_plan.md | 代码落地：db/ignore_spec.py `load_workspace_ignores` 递归扫描子目录 .gitignore 建 dir_rules 索引、skip_dirs 剪枝、`is_ignored` 祖先链应用（含 A15 修复注记） |
| P7 三次复测（1M × 3 统一基准 + 与 P7 前基线对比） | 已实现 | .trae-cn/memory/p7_1m_x3_results.md | 3 轮完成：整数部分索引中位数 10.65s vs 旧 TEXT 索引 13.85s，快 23.1% |
| GraphStore 紧凑索引内存优化（删除高基数 HashMap、字符串池 u32 下标、u32 CSR callee positions） | 已实现 | .trae-cn/memory/p7_1m_x3_results.md | 优化验证完成：1M SQLite RSS 727.3MB→373.5MB（-48.6%），1M/2M 阶梯验证 + 10M 外推 3.7GB < 5GB 门槛 |
| 首次构建加载回归优化（2M SQLite 热加载 27.5s 高于旧中位数 18.74s） | 未开发 | .trae-cn/memory/p7_1m_x3_results.md | 文档明确"首次构建加载回归保留为后续优化项"；企业 daemon 冷启动走 snapshot（4.46s）规避 |
| P7 复测与 GraphStore 内存优化计划（复测/归因/优化三子任务） | 已实现 | .trae-cn/memory/p7_recheck_graphstore_memory_plan.md | 三个子任务全部由 p7_1m_x3_results.md 证实完成：3 轮复测、容量分解归因（allocator 保留仅 1.4MB）、优化+验证与门槛结论 |
| P7 反向调用整数索引迁移（calls.callee_id 部分整数索引 + 幂等迁移 + 查询路径改造） | 已实现 | .trae-cn/memory/p7_callee_id_plan.md | p7_1m_x3_results 证实 `idx_calls_callee_id_resolved` 已落地并完成性能验证（快 23.1%） |
| （执行/验证记录，无独立功能点） | - | .trae-cn/memory/a_prime_unverified_verdict_planner_preflight.md | 39 卡只读 preflight 已执行完毕（0 调用错误），结论：全部卡共享同一 verdict normalization UNVERIFIED fail-closed 阻断 |
| （执行/验证记录，无独立功能点） | - | .trae-cn/memory/reviewer_work_record_T-1787322971676-e9aae4d4.md | INT-001 Reviewer 工作记录（stats_top_files → Rust native 迁移的复审记录） |
| （执行/验证记录，无独立功能点） | - | .trae-cn/memory/reviewer_work_record_T-1787323460404-b425b074.md | SRV-002 Reviewer 工作记录（server 模块迁移的复审记录） |
| （执行/验证记录，无独立功能点） | - | .trae-cn/memory/reviewer_work_record_T-1787322799648-dc001930.md | CLI-083 Reviewer 工作记录（task findings 严重度问题的复审记录） |
| （执行/验证记录，无独立功能点） | - | .trae-cn/memory/work_record_T-1787322799648-dc001930.md | CLI-083 Executor 工作记录头（仅 identity/lease/task 信息） |
| （执行/验证记录，无独立功能点） | - | .trae-cn/memory/work_record_T-1787293451688-c14b1e44.md | A′ 恢复父任务 Executor 工作记录头（仅 identity/lease/task 信息） |
| （执行/验证记录，无独立功能点） | - | .trae-cn/memory/tool_errors.archive.md | 工具错误日志归档（199 条历史错误记录，按时间戳归档，无独立功能点） |

## 统计

- 功能点总数：38（另有 7 条执行/验证记录）
- 已实现：17
- 部分实现：8
- 未开发：13
- 废弃：0
- 待核验：0

## 备注

- 本批次文档分三簇：① A′ 治理恢复（39 张 UNVERIFIED 卡、186 卡问题台账、role_contract 审计与根因分析）——多数为规划/审计/记录类，治理恢复动作（R0、G1-G6、逐卡重审）均未执行，属当前最集中的未开发缺口；② GraphStore/P7 性能优化（共享 SymbolTable、分级加载、backward CSR、GC ignore 遍历、callee_id 索引、紧凑索引）——全部已实现，均有配套验收结果或代码落地佐证；③ 企业 daemon 纵切片——经后续 D0 跨平台 daemon 化实现。
- 状态判定优先文档内部标记；无标记的计划类文档以同批次配套 results 文档、只读代码核验（graph.rs、ignore_spec.py、abi_contract_service.py、db_base.py、daemon_commands.py）及 docs/design/implementation-status.md（D0 表）辅助判定，未做过度推断。
