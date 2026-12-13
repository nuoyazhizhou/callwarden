# Stage1 提取：G1-workbuddy-main

处理文件数：28

## 已处理文件

- .workbuddy/report_all_blockers_cleared_20260906.md
- .workbuddy/report_gate1b_fixdefect_closed_20260906.md
- .workbuddy/overview_role_prompt_gate_check_20260906.md
- .workbuddy/adjudication_triage.md
- .workbuddy/reviewer_aprime_cli01_review.md
- .workbuddy/adjudicator_aprime_v1_dryrun_checklist.md
- .workbuddy/reviewer_aprime_v1_cycle2.md
- .workbuddy/reviewer_aprime_v1_cycle1.md
- .workbuddy/artifacts/overview_step8_driftfix_20260901.md
- .workbuddy/artifacts/git_triage_20260828.md
- .workbuddy/artifacts/srv-002_governance_handoff.md
- .workbuddy/artifacts/recovered_python_rust_redundancy.md
- .workbuddy/artifacts/T-1787203926824-9f873bfc-sub-1-supersede-report.md
- .workbuddy/evidence/gov_closeout_2026-09-19.md
- .workbuddy/evidence/pyt_step6_sweep_diff.md
- .workbuddy/output/task_contract_backfill_scan_proposal.md
- .workbuddy/output/cw-186-loop-prompt.md
- .workbuddy/output/cli02_linktest_evidence.md
- .workbuddy/output/aprime_loop_commit_overview.md
- .workbuddy/output/overview.md
- .workbuddy/reports/p0l_resume_exception_20260828.md
- .workbuddy/reports/p0l_step4_blocked_evidence_20260827.md
- .workbuddy/reports/p0l_step3_evidence_20260827.md
- .workbuddy/reports/p0l_step2_evidence_20260828.md
- .workbuddy/reports/p0l_step1_evidence_20260827.md
- .workbuddy/reports/2026-08-20-T-1786983366974-8811ccec-closure.md
- .workbuddy/scripts/mem_append_cards.md
- .workbuddy/scripts/mem_append_cli_e2e.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| legacy Epic parent→canonical child 权威兼容 bridge（validate_parent_for_child_create + prove_parent_canonical_equivalence） | 已实现 | .workbuddy/report_all_blockers_cleared_20260906.md | PASS V-f3aa7efb；6 个新 bridge 测试；部署 receipt 20260906-110736；活体验证正向创建 canonical child T-1788664683905 |
| verdict.submit pre-snapshot 时代有界兼容（空 snapshot 仅当任务全历史零非空 snapshot 行时接受，fail-closed） | 已实现 | .workbuddy/report_all_blockers_cleared_20260906.md | PASS V-304517ae；2 个新测试；task_collab 144 passed；bootstrap verdict 由 invalid_params → 成功接受 |
| 冻结输入 Git 固化收尾（bootstrap 任务） | 已实现 | .workbuddy/report_all_blockers_cleared_20260906.md | PASS V-f97d42b9（1 warn）；3 个冻结输入磁盘 hash 字节精确匹配且 Git-tracked |
| Role Prompt Compiler 正式开发解锁（GATE-1B→bridge→compat→bootstrap 链清零） | 部分 | .workbuddy/report_all_blockers_cleared_20260906.md | 全部已知阻塞已清除、order5 已解锁；feature parent + RP-00 尚待 Planner 创建（后续源码已存在 task.prompt.compile，只读核验 dispatch.rs:3983） |
| governed task create 失败退出码 fail-closed（daemon 拒绝 → CLI 退出码 2 而非 0） | 已实现 | .workbuddy/report_gate1b_fixdefect_closed_20260906.md | PASS V-f9d9ff64426539f0e128b634；GATE-1B COMPLETE_CONFIRMED closed；43 passed；live 负路径探针 exit=2 |
| TTL 过期 reviewer lease 抢占回收 | 已实现 | .workbuddy/report_gate1b_fixdefect_closed_20260906.md | 过程要点：过期 lease 可直接被新 acquire 抢占回收，无需人工改库 |
| apply/close 前任意 active lease 释放门禁（next-action 压成 WAITING） | 已实现 | .workbuddy/report_gate1b_fixdefect_closed_20260906.md | 新增语义记录：须全部释放 lease 后 apply/close 才可推进 |
| Role Prompt Compiler GATE 链（release_order 0→5）进度核查 | 部分 | .workbuddy/overview_role_prompt_gate_check_20260906.md | 时点快照（09-06 早）：order0-3 完成，GATE-1B BLOCKED（V-155c02fc），order5 forbidden；后续报告（同日）显示已全部闭环 |
| legacy parent（ws-1 幻影 capture）→ canonical child bridge 任务 | 部分 | .workbuddy/overview_role_prompt_gate_check_20260906.md | 时点：bridge 任务 T-1788595874892 open 0/3 无人认领；后续已闭环（见 report_all_blockers_cleared） |
| unknown-parent governed create CLI 退出码 0 缺陷 | 部分 | .workbuddy/overview_role_prompt_gate_check_20260906.md | 时点：fix_defect pending 未实现；后续已修复闭环（见 report_gate1b_fixdefect_closed） |
| A′ 子任务树分诊（38 可 apply / 10 review 无 PASS / 113 open / 27 closed） | - | .workbuddy/adjudication_triage.md | 只读分诊记录；P1 证据缺口：38 个可 apply 候选中 37 个 ev=0 |
| CLI-01 daemon health/manifest/capability 诊断链路（Rust 权威 + Python thin client） | 部分 | .workbuddy/reviewer_aprime_cli01_review.md | 复审时实现仅存于未提交工作树、无落库证据，reviewer BLOCKED（F1 证据缺失 + F2 capture 新鲜度）；后续 commit dc46db4 落库（见 aprime_loop_commit_overview） |
| A′ adjudicator 裁决核对流程（F1/F2/F3 门禁 + 受保护收尾） | 待核验 | .workbuddy/adjudicator_aprime_v1_dryrun_checklist.md | DRY-RUN 排练文档；真实裁决未执行（本窗口独立性不可证，IDLE_NO_ELIGIBLE_ADJUDICATION） |
| Reviewer 循环周期 1/2（fail-closed 无候选、独立性门禁未满足） | - | .workbuddy/reviewer_aprime_v1_cycle1.md；.workbuddy/reviewer_aprime_v1_cycle2.md | 执行记录：无 eligible review 候选，未出具 verdict，按协议 fail-closed |
| task.claim 同事务回写 task_assignments（漂移 #1 fail-open 修复） | 已实现 | .workbuddy/artifacts/overview_step8_driftfix_20260901.md | 部署 PID 9564；现场验证 active 行出现；208 测试全绿 |
| next_action step in_progress → WAIT（漂移 #2 无限重 claim 修复） | 已实现 | .workbuddy/artifacts/overview_step8_driftfix_20260901.md | 打破 AFK 自循环；无法映射时仍 fail-closed |
| step6「3 failed test」复查 | 已实现 | .workbuddy/artifacts/overview_step8_driftfix_20260901.md | 不可复现，已被 P0-B~F 收尾连带修正；task_collab 114 passed/0 failed |
| task_collab.rs 拆分瘦身（≤2000 行技术债） | 未开发 | .workbuddy/artifacts/overview_step8_driftfix_20260901.md | 仍 2739 行，本轮未处理；建议另立技术债任务 |
| 工作区 86 项变更分诊与分批提交（gitignore 归档 + 8 批提交） | 已实现 | .workbuddy/artifacts/git_triage_20260828.md | 执行结果记录：未跟踪 63→0，工作区收敛为 23 个 P0-L 生产代码 M |
| P0-L 生产代码提交前置门禁（daemon 端到端验证 + 部署闭环后才提交） | 部分 | .workbuddy/artifacts/git_triage_20260828.md | 23 个 M 按用户决策保持未提交，待验证 + 部署闭环后再提交 |
| SRV-002 治理收口（executor report 身份补全 + verdict→apply→close 脚本包） | 部分 | .workbuddy/artifacts/srv-002_governance_handoff.md | 步骤 1 no-ff 合并完成（tag srv-002-checkpoint，5d3fd4b）；步骤 2/3 脚本备齐，待用户在真实角色会话执行 |
| Python↔Rust 冗余对照与退休建议（server/ Python 被 Rust daemon 取代映射表） | 待核验 | .workbuddy/artifacts/recovered_python_rust_redundancy.md | 分析建议文档；架构事实已核实（Rust daemon=生产权威，Python=fallback/compat）；退休动作待用户拍板 |
| task.supersede 治理机制（RPC/CLI + 独立关系表 + append-only event） | 已实现 | .workbuddy/artifacts/T-1787203926824-9f873bfc-sub-1-supersede-report.md | 5 step 完成→review；cargo 1367 passed；权威库实证 supersede 5/5；源码 dispatch.rs:4008 在位 |
| creates_cycle 全出边 BFS 环检测修复（C→OLD 必须拒绝） | 已实现 | .workbuddy/artifacts/T-1787203926824-9f873bfc-sub-1-supersede-report.md | Adjudicator 退回后修复；6/6 + 5/5 测试；权威库 E-SUPERCYC-002 实证拒绝 |
| 部署基线 refresh_shared_runtime.ps1 兼容修复（PS 5.1 EAP + stale manifest 清理） | 已实现 | .workbuddy/artifacts/T-1787203926824-9f873bfc-sub-1-supersede-report.md | 部署 validation.status=passed |
| sub-1 fix_defect step 追加（reviewer BLOCKED 整改步骤） | 部分 | .workbuddy/artifacts/T-1787203926824-9f873bfc-sub-1-supersede-report.md | 被治理门禁阻塞（E_TASK_WORKSPACE_UNBOUND + 无 verdict 事件），需 Coordinator/Reviewer 或用户裁决 |
| S2 compat 治理闭环（snapshot authority 链 + report→verdict→apply→close 全链路 daemon RPC） | 已实现 | .workbuddy/evidence/gov_closeout_2026-09-19.md | 21/21 链路经 daemon RPC；status=closed；closed_at=2026-09-19T22:59 |
| review-21 verdict 复核（空 snapshot_id 属 pre-snapshot 时代设计内兼容） | 已实现 | .workbuddy/evidence/gov_closeout_2026-09-19.md | 21/21 closed；16 条空 snapshot 定性为设计内兼容，不作 P0 缺陷 |
| PYT step6 治理卡（T-1789293736662-649f0c98） | 未开发 | .workbuddy/evidence/gov_closeout_2026-09-19.md | 治理卡从未落盘于任何库（confirmed_gone）；实质工作已以 PYT-3/5/6 交付 |
| PYT v2→v3 全量 sweep 比对与 41 个 rc!=0 根因归因 | 已实现 | .workbuddy/evidence/pyt_step6_sweep_diff.md | 证据文档：380 failed 中 368 为缺语法包；无产品真实功能回归 |
| 桶 A：.venv_test 补装 14 个 tree-sitter 语法包 | 已实现 | .workbuddy/evidence/pyt_step6_sweep_diff.md | 63+517 项验证全绿；368 failed 归零 |
| 桶 E-1：dashboard max_complexity=0 真缺陷修复 | 已实现 | .workbuddy/evidence/pyt_step6_sweep_diff.md | 根因 batch_build_query.rs 写空 content；修复 commit ccbb72b；71 项回归绿 |
| 桶 E-2：grep 120s 超时（缺 rg + 慢回退扫全仓） | 部分 | .workbuddy/evidence/pyt_step6_sweep_diff.md | 已定位环境类根因；处置待决策（补装 rg 或对齐 .callwardenignore 跳过目录） |
| 桶 F：Windows symlink 越界拒绝行为（可能真实安全缺口） | 待核验 | .workbuddy/evidence/pyt_step6_sweep_diff.md | 需真实环境复核确认是否为安全缺陷 |
| sweep 基建修复（文件清单排除非测试文件、管道死锁） | 未开发 | .workbuddy/evidence/pyt_step6_sweep_diff.md | P3 建议，未执行 |
| task.contract_backfill_scan 治理补齐扫描 RPC（169 张无 legacy 卡自动推导补齐） | 未开发 | .workbuddy/output/task_contract_backfill_scan_proposal.md | 提案文档；只读核验 dispatch.rs/task_collab.rs 无该实现 |
| 路线 A contract_backfill.py 脚本（188 张有 legacy 缺投影卡） | 部分 | .workbuddy/output/task_contract_backfill_scan_proposal.md | 已交付脚本+manifest，待 daemon auto 模式授权后执行 |
| 建卡流程根治（planner 建卡即写三投影，杜绝一次性补齐） | 未开发 | .workbuddy/output/task_contract_backfill_scan_proposal.md | 建议层级，未执行 |
| A′ 186 卡逐卡循环执行协议（pre-flight 4 项门禁 + 单卡 commit + 回滚保障） | 已实现 | .workbuddy/output/cw-186-loop-prompt.md | 提示词层面已落地（§2.1b/§2.1c/§2.4），按 2026-08-21 执行总结重建 |
| review→apply 死锁（186 张卡合同信封全空，§7 已知阻塞） | 未开发 | .workbuddy/output/cw-186-loop-prompt.md | 死锁未解决；需 adjudicator+reviewer lease 按官方门禁补齐 verdict |
| cw search daemon-only 读取链路（CLI-02，无 SQLite fallback） | 已实现 | .workbuddy/output/cli02_linktest_evidence.md；.workbuddy/output/overview.md | 7 passed；commit a32ff56；v2=true daemon_only_sweep 链路验证 |
| cw task show/list/status-tree 只读 authority 诊断（CLI-03） | 已实现 | .workbuddy/output/overview.md | 9 passed；route_task_read→daemon RPC；瘦壳 426 行 |
| get_role_view → Rust daemon native（MCP-001，含 golden parity） | 已实现 | .workbuddy/output/overview.md | 7 passed；view_manifest_hash 与 Python 版一致；源码 dispatch.rs:2396 在位 |
| CLI-01 health/manifest/capability thin shell | 已实现 | .workbuddy/output/overview.md | 8 passed（上会话完成） |
| A′ 4 任务状态推进（CLI-02/03 + MCP-001 等 review→close） | 部分 | .workbuddy/output/overview.md | 实现完成但推进被 Task Contract bootstrap 门禁阻断（需 adjudicator 签核 + role worker lease） |
| A′ 流水线逐卡 git 提交（5 commits） | 已实现 | .workbuddy/output/aprime_loop_commit_overview.md | 707152e/dc46db4/a32ff56/cd004d2/6e9b239；232 个未跟踪文件刻意排除在提交外 |
| cw --refresh-all 损坏（build_full_graph method_not_found） | 未开发 | .workbuddy/output/aprime_loop_commit_overview.md | 已确认工具缺陷；修复待办 |
| P0-L step1：task.create canonical identity_policy 校验与原子持久化（fail-closed 决策矩阵） | 已实现 | .workbuddy/reports/p0l_step1_evidence_20260827.md | commit 91f557b；4 个负矩阵回滚验证；rust_ext 1524 passed/15 pre-existing failed |
| legacy_identity_v1 显式兼容通道 | 已实现 | .workbuddy/reports/p0l_step1_evidence_20260827.md | envelope 缺失 + 顶层显式声明 → generic envelope 注入；双请求验证 |
| role_worker 模块接线 + getrandom 0.3 依赖 | 已实现 | .workbuddy/reports/p0l_step1_evidence_20260827.md | 孤儿模块 mod.rs 接线（白名单偏离已在报告中披露） |
| P0-L step2：role_worker_v1 bootstrap/revise 分支 + hash-linked revision 升级 + 降级禁止 | 已实现 | .workbuddy/reports/p0l_step2_evidence_20260828.md | commits 1f9feba+af52d46；1530 passed/11 pre-existing failed |
| P0-L step3：next_action/claim identity policy enforcement（三态 policy + claim 同事务门禁 + claim_requirements 投影） | 已实现 | .workbuddy/reports/p0l_step3_evidence_20260827.md | commit 5b3e6f5；4 个新测试绿；并行会话用独立 worktree 隔离提交 |
| P0-L step4 负矩阵 + step5 review packet | 未开发 | .workbuddy/reports/p0l_step4_blocked_evidence_20260827.md | 被治理门禁阻塞（任务合同缺 identity_policy，claim fail-closed E_TASK_IDENTITY_POLICY_MISMATCH） |
| P0-L 一次性 resume exception（治理例外记录） | - | .workbuddy/reports/p0l_resume_exception_20260828.md | 治理例外记录；claim 门禁保持生效，不要求改库或重 claim |
| Req 15 三角色治理实施收口（41 子任务 100% closed） | 已实现 | .workbuddy/reports/2026-08-20-T-1786983366974-8811ccec-closure.md | 父任务 closed；blocking_findings=0；审计链 500/500 |
| MCP task_remediation_create + task_step_resolve 薄壳方法 | 已实现 | .workbuddy/reports/2026-08-20-T-1786983366974-8811ccec-closure.md | 注册验证通过；fail-closed daemon 权威写 |
| 连接器 MCP 工具索引刷新后新方法可用 | 待核验 | .workbuddy/reports/2026-08-20-T-1786983366974-8811ccec-closure.md | 受会话级缓存限制，需重连或信任 cw 才可用 |
| 5 张 CLI E2E 修复卡创建（F-003~F-007） | 部分 | .workbuddy/scripts/mem_append_cards.md | 5 卡全部创建为 open，尚未修复 |
| MCP 交叉验证（3 个 P0 均为 Rust CLI 专属，MCP 不受影响） | 已实现 | .workbuddy/scripts/mem_append_cards.md | 分析结论：MCP 走 Python route_rpc 已正确处理 |
| CLI E2E 全量冒烟（146 命令 local/enterprise 双跑） | 已实现 | .workbuddy/scripts/mem_append_cli_e2e.md | Wave 1 完成；verdict 分布 47 WRITE/24 DUAL_RPC/45 SUSPECT/30 NO_CONNECTOR 等 |
| F-003 workspace 标识符契约错配 | 未开发 | .workbuddy/scripts/mem_append_cli_e2e.md | P0 缺陷已确认未修复（修复卡 open） |
| F-005 external.rs 33+ 命令无 enterprise 路径 | 未开发 | .workbuddy/scripts/mem_append_cli_e2e.md | P0 缺陷已确认未修复（修复卡 open） |
| F-006 task.* 族 rpc_params 缺 workspace_id | 未开发 | .workbuddy/scripts/mem_append_cli_e2e.md | P0 缺陷已确认未修复（修复卡 open） |
| F-004 ToolchainStore 未注入（34 个 capability 查询空指针） | 未开发 | .workbuddy/scripts/mem_append_cli_e2e.md | P1 已知缺口未修复 |
| F-007 错误条件 rc=0（6/26 负路径误报成功） | 未开发 | .workbuddy/scripts/mem_append_cli_e2e.md | P2 缺陷未修复 |



