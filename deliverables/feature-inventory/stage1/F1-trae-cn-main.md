# Stage1 提取：F1-trae-cn-main

处理文件数：34

## 已处理文件

- .trae-cn/w4_plan.md
- .trae-cn/specs/20261117-cert-expiry-heartbeat/spec.md
- .trae-cn/specs/20261117-cert-expiry-heartbeat/tasks.md
- .trae-cn/evidence/T8-cross-project-e2e-20261028.md
- .trae-cn/evidence/T6-tokenslim-authority-convergence-20261028.md
- .trae-cn/evidence/b-group-bayes-closure-20261028.md
- .trae-cn/evidence/b-group-t05-closure-20261028.md
- .trae-cn/evidence/b-group-t04-closure-20261028.md
- .trae-cn/evidence/b-group-t03-closure-20261028.md
- .trae-cn/evidence/b-group-t01-t02-closure-20261028.md
- .trae-cn/evidence/a-group-card-verify-20261028.md
- .trae-cn/evidence/residue-test-card-cleanup-20261028.md
- .trae-cn/evidence/T-1793156233169-f0d9e758-reviewer-review.md
- .trae-cn/evidence/T-1793156233169-f0d9e758-audit-fix-review.md
- .trae-cn/evidence/T-1793153470096-9cd55b2c-reviewer-review.md
- .trae-cn/evidence/T-1793153470096-9cd55b2c-pytest-baseline-review.md
- .trae-cn/evidence/T-1793098691536-7c39fbc4-reviewer-review.md
- .trae-cn/evidence/T-1793098691536-7c39fbc4-fk-orphan-governance.md
- .trae-cn/evidence/T-1793117574939-1ecb5e7c-reviewer-review.md
- .trae-cn/evidence/T-1793117574939-1ecb5e7c-dryrun-projection.md
- .trae-cn/evidence/h6fix-step4-verify.md
- .trae-cn/evidence/h6fix-step0-audit.md
- .trae-cn/evidence/h6-step0-audit-daemon-startup.md
- .trae-cn/evidence/B1-independent-review-2026-08-13.md
- .trae-cn/evidence/legacy-237-baseline-B1/B1-summary.md
- .trae-cn/evidence/T-1786437453328-review-handoff.md
- .trae-cn/evidence/T-1786437453328-focused-validation-summary.md
- .trae-cn/evidence/T-1786440663336-7e7d67e8-step4-m1-acceptance-2026-08-12.md
- .trae-cn/evidence/T-1786440663336-7e7d67e8-step3-identity-contract-2026-08-11.md
- .trae-cn/evidence/T-1786440663336-7e7d67e8-step2-task-state-2026-08-11.md
- .trae-cn/evidence/T-1786440663336-7e7d67e8-runtime-refresh-lease-2026-08-11.md
- .trae-cn/evidence/T-1786440663336-7e7d67e8-baseline-2026-08-11.md
- .trae-cn/evidence/T-1786438019310-e24474c0-e2e-rereview-2026-08-11.md
- .trae-cn/evidence/T-1786445017565-2fd1fc4f-cargo-test-failure-baseline.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| W4-1 git 读组 5 工具（get_file_history/get_git_commits/get_commit_changes/get_git_stats/get_commit_tasks）HTTP 迁移 rust_native | 待核验 | .trae-cn/w4_plan.md | 计划文档，无完成标记；参照 W3 批次（commit 8aede2b）流程 |
| W4-2 coverage/review 读组 3 工具（get_coverage_for_symbol/diff_to_symbol/review_readiness）迁移 rust_native | 待核验 | .trae-cn/w4_plan.md | 计划文档，无完成标记 |
| W4-3 defect 读组 5 面（defect_correlation/churn_analysis/defect_search/defect_suggest_fix/get_defect_correlation）迁移 + defect_learn 写面分类决策 | 待核验 | .trae-cn/w4_plan.md | 计划文档，无完成标记；defect_stats 已在 W2-3 完成 |
| W4-4 diff_branches 迁移 rust_native + import_git_history 写面通道决策 | 待核验 | .trae-cn/w4_plan.md | 计划文档，无完成标记 |
| 证书到期监控（pki_api server_cert_expires_in_days + /health 字段 + verify_health 到期告警） | 已实现 | .trae-cn/specs/20261117-cert-expiry-heartbeat/spec.md；tasks.md | T1-T3 勾选完成，测试 6/6 通过 |
| 长任务心跳 watchdog（slow RPC 期间 /health 探活，daemon 死亡快速失败） | 已实现 | .trae-cn/specs/20261117-cert-expiry-heartbeat/spec.md；tasks.md | T4-T5 勾选，11/11 通过；Windows 实测 socket 手术方案不可行已弃用，改 worker 线程方案 |
| daemon stop 优雅退出审计（report-only，结论固定进 spec §C 并落账本 §9.31） | 已实现 | .trae-cn/specs/20261117-cert-expiry-heartbeat/spec.md；tasks.md | T7 第一项勾选，报告已落账本 |
| 可选修复建议 P1 graceful shutdown / P2 InFlight 占位去重 / P3 cw daemon stop CLI | 未开发 | .trae-cn/specs/20261117-cert-expiry-heartbeat/spec.md；tasks.md | 明确"本轮不做，等用户拍板" |
| 测试账本重生（gen_test_cases） | 未开发 | .trae-cn/specs/20261117-cert-expiry-heartbeat/tasks.md | T7 第二项 [ ] pending（待 commit 后执行） |
| 跨项目任务单归属 fail-closed（task create 按调用方项目根归属，显式跨项目配对拒绝 + E_WORKSPACE_PROJECT_MISMATCH + 无落库） | 已实现 | .trae-cn/evidence/T8-cross-project-e2e-20261028.md | AC-1~AC-5 全 PASS（真实 daemon 独立项目 CLI/MCP 双通道） |
| CLI E_WORKSPACE_PROJECT_MISMATCH 退出码修复（SystemExit(2)） | 已实现 | .trae-cn/evidence/T8-cross-project-e2e-20261028.md | 首轮 AC-3 FAIL→修复后 PASS |
| MCP task_create 归属校验/补齐 | 已实现 | .trae-cn/evidence/T8-cross-project-e2e-20261028.md | AC-4 PASS |
| 治理环闭环（report → handoff → verdict → lease → apply → close → release 全链） | 已实现 | .trae-cn/evidence/T8-cross-project-e2e-20261028.md | 独立项目全链闭环 PASS（关闭/重开/独立复核均通过） |
| registry 重复 TokenSlim 行清理（workspace delete 1288） | 已实现 | .trae-cn/evidence/T8-cross-project-e2e-20261028.md | 用户批准后执行；承接 T6 遗留残差 |
| TokenSlim 权威绑定收敛（daemon 有界再认证 legacy ws-<digits> → canonical instance adoption） | 已实现 | .trae-cn/evidence/T6-tokenslim-authority-convergence-20261028.md | 7/7 验收 + 164 tests 通过，部署 passed，AC-6 resolver 唯一配对达成 |
| capture revision 起点缺陷修复（adoption 时固定 capture_revision=1 起连续链） | 已实现 | .trae-cn/evidence/T6-tokenslim-authority-convergence-20261028.md | 已修复并复验 |
| registry 重复 TokenSlim 行 1288 残差自动处置 | 未开发 | .trae-cn/evidence/T6-tokenslim-authority-convergence-20261028.md | 未自动处置，交用户确认（后续 T8 已批准执行清理） |
| TokenSlim 自研极简多分类朴素贝叶斯分类器（T-A） | 已实现 | .trae-cn/evidence/b-group-bayes-closure-20261028.md | 功能已在主干交付，46/5/31 测试全绿 |
| 贝叶斯语义分类优化压缩路由（bayesian_fallback 置信度门限 0.40 + 确定性锚点前置 + 候选插件提权） | 已实现 | .trae-cn/evidence/b-group-bayes-closure-20261028.md | 已验证 |
| 「默认关闭 + 配置灰度开关」 | 未开发 | .trae-cn/evidence/b-group-bayes-closure-20261028.md | 范围披露：本轮未新增，卡片未要求 |
| TokenSlim T05 压缩产物字典 sidecar 契约（dict.json + 行内声明双载体校验，`«Mn»` token 可还原） | 已实现 | .trae-cn/evidence/b-group-t05-closure-20261028.md | 修复已落地，1181 cases fail=0/unverifiable=0 |
| G5 LLM 语义复核 | 未开发 | .trae-cn/evidence/b-group-t05-closure-20261028.md | 环境阻塞：无 OPENAI_API_KEY |
| TokenSlim T04 vcs_* 关键结果/引用方向保留（12 P0 + 2 P1 缺陷修复） | 已实现 | .trae-cn/evidence/b-group-t04-closure-20261028.md | 提交 52fa58d7，9 插件测试 0 failed |
| vcs_hg case_086_graft(SAP-0881) / case_087_histedit(SAP-0882) P1 缺陷修复 | 未开发 | .trae-cn/evidence/b-group-t04-closure-20261028.md | 仍在 backlog |
| TokenSlim T03 terraform_plugin 属性/决策值语义保留（8 P0：SAP-0644~0653） | 已实现 | .trae-cn/evidence/b-group-t03-closure-20261028.md | 提交 8c69e9ae，12 passed |
| TokenSlim T01 sql_plugin 诊断元数据保留（错误码/SQLSTATE/关键字面量不再误脱敏，SAP-0596~0607） | 已实现 | .trae-cn/evidence/b-group-t01-t02-closure-20261028.md | 19/19 测试通过 |
| TokenSlim T02 ci_log_plugin 失败证据与终态一致性（SAP-0073/0079/0083/0091/0095） | 已实现 | .trae-cn/evidence/b-group-t01-t02-closure-20261028.md | 25/25 测试通过，审计全绿 |
| G5 LLM 语义复核 | 未开发 | .trae-cn/evidence/b-group-t01-t02-closure-20261028.md | 环境阻塞：无 OPENAI_API_KEY |
| CLI workspace 解析 resolve_local_workspace_id（cwd 逐级向上匹配 → 唯一 active 回退 → fail-closed） | 已实现 | .trae-cn/evidence/a-group-card-verify-20261028.md | AC-01~06 全过 |
| T10 bootstrap 推荐命令文案（cw refresh --all） | 已实现 | .trae-cn/evidence/a-group-card-verify-20261028.md | 已落地并部署 |
| A 类 8 裸名（gc_status/gc_restore/gc_purge/get_fts_status/build_defect_knowledge/list_destructive_operations/get_rollback_config/is_feature_rolled_back）迁 daemon 原生 + toolchain 写面 + get_function_issues→find_issues 映射 | 已实现 | .trae-cn/evidence/a-group-card-verify-20261028.md | 已落地并部署，method_not_found 清零 |
| 10 CLI 命令 method_not_found 解除 | 已实现 | .trae-cn/evidence/a-group-card-verify-20261028.md | 已解除 |
| test_impact_selection SQL 绑定补 workspace_id | 已实现 | .trae-cn/evidence/a-group-card-verify-20261028.md | 已落地并部署 |
| cw refresh --all FK constraint failed（parse_and_store_symbols 重建时 clone_pairs/call_versions 无级联） | 未开发 | .trae-cn/evidence/a-group-card-verify-20261028.md | 根因已定位，明确超出 5 卡收口范围；后续 T-1793098691536 治理了版本表级联 |
| （执行/验证记录，无独立功能点） | - | .trae-cn/evidence/residue-test-card-cleanup-20261028.md | 测试残留工单治理清理（0 步骤卡级联关闭；pending 步骤卡先替代后关闭） |
| 20261009 审计修复 14 项（8 CLI 接线 + 1 重分类 + 5 MCP handler）+ D 脏行清理 | 已实现 | .trae-cn/evidence/T-1793156233169-f0d9e758-reviewer-review.md；T-1793156233169-f0d9e758-audit-fix-review.md | reviewer_pass：HEAD 落地、32 passed、CI success；DEFECT-1(cli:test --help) 与 DEFECT-4(daemon metrics uptime) 不在本卡范围未复核 |
| pytest 基线 4 失败族修复（A AttributeError、B _MAIN_HELP_GROUPS、C KeyError detect_cycle、D daemon manifest fixture） | 已实现 | .trae-cn/evidence/T-1793153470096-9cd55b2c-reviewer-review.md；T-1793153470096-9cd55b2c-pytest-baseline-review.md | 4 族均由后续修复覆盖，本地/CI 复跑通过（CI 覆盖 Python 3.10-3.14） |
| 本地真 daemon 用例并行执行 | 未开发 | .trae-cn/evidence/T-1793153470096-9cd55b2c-pytest-baseline-review.md | 环境限制（daemon 单实例锁），由 CI 覆盖，非代码缺陷 |
| DB 外键孤儿治理（9 表 ON DELETE CASCADE + gc_reap_orphans 受控清理 + GC 子表→内容表删除顺序 + delete_workspace 补齐 + CI 断言钉基线） | 已实现 | .trae-cn/evidence/T-1793098691536-7c39fbc4-fk-orphan-governance.md；T-1793098691536-7c39fbc4-reviewer-review.md | 5 项目标全部达成；线上实删 716,829 行；6 passed；CI success（219cb4a/111b2e5） |
| 内容表 UPSERT 修正（修 INSERT OR REPLACE 级联误删版本历史） | 已实现 | .trae-cn/evidence/T-1793098691536-7c39fbc4-fk-orphan-governance.md | commit f697fdb，CI success |
| SCHEMA_VERSION bump（老库自动获得 CASCADE） | 未开发 | .trae-cn/evidence/T-1793098691536-7c39fbc4-fk-orphan-governance.md | 有意决策：未 bump，老库走 gc_reap_orphans 受控清理维持零孤儿 |
| 879 条治理/权威账本孤儿清理 | 未开发 | .trae-cn/evidence/T-1793098691536-7c39fbc4-fk-orphan-governance.md；T-1793117574939-1ecb5e7c-dryrun-projection.md | spec §3.4 明确 out_of_scope，只报告不删 |
| GC dry-run 收敛模拟（_delete_scoped 最多 10 轮收敛删除 + projected_deleted 投影，dry-run 与 apply 共用路径） | 已实现 | .trae-cn/evidence/T-1793117574939-1ecb5e7c-dryrun-projection.md；T-1793117574939-1ecb5e7c-reviewer-review.md | 线上副本投影==实删 716,829 逐表一致；12/12 验收 PASS，reviewer PASS |
| db/db_gc.py 2,021 行超 1,500 行硬阈值拆分 | 未开发 | .trae-cn/evidence/T-1793117574939-1ecb5e7c-reviewer-review.md | 既有技术债，non-blocking finding，建议独立任务拆分 |
| HTTP request_id 去重语义修复（CLI 短进程 envelope id 改 uuid + params.request_id 优先，消除 E_REQUEST_ID_REUSE_MISMATCH） | 已实现 | .trae-cn/evidence/h6fix-step4-verify.md；h6fix-step0-audit.md | 验收 5 项全过，18 passed；step0 为根因审计记录 |
| daemon 启动链路去重（防同 named pipe 双实例 seq 冲突） | 待核验 | .trae-cn/evidence/h6-step0-audit-daemon-startup.md | Step#0 审计完成并给出修复建议（ping 探活复用/统一判定）；修复落地未在本文档体现 |
| B1 runtime 与工具清单冻结（237 工具矩阵基线：Python/Git/daemon/binary/MCP 注册数核验） | 已实现 | .trae-cn/evidence/legacy-237-baseline-B1/B1-summary.md；B1-independent-review-2026-08-13.md | 首轮 BLOCKED 6 阻断问题→修复后第二轮 PASS；矩阵 237 条、ledger §9.4、测试 6/6 passed |
| B1 发现问题交接（snapshot_workspace_count=0、get_uncommented_symbols、bootstrap_status workspace 隔离、build_graph 同步阻塞、binary 早于 HEAD 等） | 未开发 | .trae-cn/evidence/legacy-237-baseline-B1/B1-summary.md | 交接后续批次（B2/B4/B5），本文档内未落地 |
| 237 MCP 工具真实可用性盘点（函数级矩阵：daemon_routed 18 / mixed_fallback 25 / python_local 190 / unknown 4） | 已实现 | .trae-cn/evidence/T-1786437453328-review-handoff.md；T-1786437453328-focused-validation-summary.md | 5 步骤 done，16 passed / 4 skipped，review PASS |
| 迁移账本 M0-M8 切片定义与切换门禁（7 条门禁 + 7 条 fallback 删除条件） | 已实现 | .trae-cn/evidence/T-1786437453328-review-handoff.md | 账本已交付 |
| M1-M8 迁移执行（各 slice 迁移） | 未开发 | .trae-cn/evidence/T-1786437453328-review-handoff.md | 待迁移（规划与门禁已就绪） |
| 进程级 / 跨边界（Windows/WSL）E2E 验证 | 未开发 | .trae-cn/evidence/T-1786437453328-focused-validation-summary.md | 进程级 4 skipped；跨边界 BLOCKED 留待 M2+ |
| 任务状态迁移（daemon task.claim 领取后步骤 pending→in_progress + 并发 claim 冲突拒绝 + 同 session 恢复语义） | 已实现 | .trae-cn/evidence/T-1786440663336-7e7d67e8-step2-task-state-2026-08-11.md | 27 passed cargo + 10 passed pytest E2E |
| 身份与合同（schema v50：agent_registrations 9 身份列 + role_contracts 表；10 字段 Agent Identity；claim/report/handoff 身份与合同门禁；Task Envelope） | 已实现 | .trae-cn/evidence/T-1786440663336-7e7d67e8-step3-identity-contract-2026-08-11.md | 9/9 E2E PASS（E_IDENTITY_UNREGISTERED/E_CONTRACT_SKILL_MISMATCH/E_ROLE_INDEPENDENCE_VIOLATION 等） |
| m1_acceptance（schema_version 编译期常量 49→50 对齐 + release binary 重建部署 + 管道级全链路 E2E + stale-stamp v50 列级防护） | 已实现 | .trae-cn/evidence/T-1786440663336-7e7d67e8-step4-m1-acceptance-2026-08-12.md | 3 个 Reviewer 关注点全解决；E2E 19/19 断言 PASS；10 passed storage 单测 |
| daemon::workspace tests 25 个失败（mount/backup/restore/gc_cas ACL permission_denied） | 未开发 | .trae-cn/evidence/T-1786440663336-7e7d67e8-step2-task-state-2026-08-11.md；T-1786440663336-7e7d67e8-step4-m1-acceptance-2026-08-12.md | 基线既有失败（pre-existing，stash 复跑确认与改动无关），明确不在任务范围 |
| 运行时刷新 + 租约闭环验证（runtime 至 HEAD c000adb、handle_ping timestamp、task_claim 步骤详情、lease acquire/status/release 闭环） | 已实现 | .trae-cn/evidence/T-1786440663336-7e7d67e8-runtime-refresh-lease-2026-08-11.md | 验证通过；磁盘 I/O error 为瞬时锁竞争已收敛，非缺陷 |
| （执行/验证记录，无独立功能点） | - | .trae-cn/evidence/T-1786440663336-7e7d67e8-baseline-2026-08-11.md | A0 冻结与基线：cargo 147 failed/789 passed、pytest 149 failed/3153 passed、二进制漂移已修复、租约存量 4 条待清理、MCP 237、workspace 14（canonical 1） |
| 4 个真实 daemon E2E 复核（task_create_subtask 步骤持久化 / claim 步骤详情 / CLI task show / MCP roundtrip） | 已实现 | .trae-cn/evidence/T-1786438019310-e24474c0-e2e-rereview-2026-08-11.md | 10 passed（45.94s）；reopen 契约断言修复 + tools_workspace 补 import os（c000adb） |
| handle_ping authoritative clock timestamp | 已实现 | .trae-cn/evidence/T-1786445017565-2fd1fc4f-cargo-test-failure-baseline.md | focused test 通过（0ad8397），真实管道验证生效 |
| health uptime<5 断言 flaky（大 DB fingerprint 构造慢 13.8s） | 未开发 | .trae-cn/evidence/T-1786445017565-2fd1fc4f-cargo-test-failure-baseline.md | 既有环境依赖 flaky，待决策：接受为 known-failure 或独立任务修复测试隔离 |
