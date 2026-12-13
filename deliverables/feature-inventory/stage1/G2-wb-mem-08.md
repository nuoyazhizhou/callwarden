# Stage1 提取：G2-wb-mem-08

处理文件数：15

## 已处理文件

- .workbuddy/memory/2026-08-13.md
- .workbuddy/memory/2026-08-14.md
- .workbuddy/memory/2026-08-19.md
- .workbuddy/memory/2026-08-20.md
- .workbuddy/memory/2026-08-21.md
- .workbuddy/memory/2026-08-22.md
- .workbuddy/memory/2026-08-23.md
- .workbuddy/memory/2026-08-24.md
- .workbuddy/memory/2026-08-25.md
- .workbuddy/memory/2026-08-26.md
- .workbuddy/memory/2026-08-27.md
- .workbuddy/memory/2026-08-28.md
- .workbuddy/memory/2026-08-29.md
- .workbuddy/memory/2026-08-30.md
- .workbuddy/memory/2026-08-31.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| Rust HTTP daemon server（H1：HTTP 适配器、loopback-only 冻结契约、/health /capabilities /v1/rpc 等端点、JSON-RPC 2.0 envelope 翻译） | 已实现 | .workbuddy/memory/2026-08-13.md | 08-13 派发实现（当时 in_progress）；08-20~22 日志显示 daemon HTTP transport 已上线（live HTTP pytest 通过、239 工具走 daemon HTTP） |
| Python daemon 薄客户端 / CLI 并行改造（H2：server/daemon_client.py、cli/daemon_commands.py、config.py、test_http_*） | 已实现 | .workbuddy/memory/2026-08-13.md | 08-13 与 H1 并行派发；08-21 CLI-01/02/03 与 daemon_client 已落地 |
| CLI `cw task next`/`report` 构造 contract_claim（修复 E_CONTRACT_SKILL_MISMATCH） | 已实现 | .workbuddy/memory/2026-08-14.md | py_compile + 实测领取成功 |
| （执行/验证记录，无独立功能点） | - | .workbuddy/memory/2026-08-19.md | 竞品分析交付物：定位 MCP 原生代码知识层，以治理与多 Agent 协作为差异化护城河 |
| MCP `task_remediation_create`/`task_step_resolve` 薄壳工具 | 已实现 | .workbuddy/memory/2026-08-20.md | tools_collab.py 注册验证通过 |
| Python 纯 client 化 + Rust daemon 下沉（239 MCP 工具薄壳化） | 部分实现 | .workbuddy/memory/2026-08-20.md | MCP 工具层已完成（全走 daemon HTTP）；db/ 55.9K 行 + cli 296 处直连仍在 Python，79 工具仍由 Python worker 执行；QA 收敛套件 51/51 |
| workspace authority 隔离（task binding fail-closed 修复） | 已实现 | .workbuddy/memory/2026-08-20.md | Rust task_collab.rs + db_base.py + _mcp_common.py + daemon_client.py；cargo check/测试通过，部分 cargo test 需 CI 补跑 |
| task.supersede 治理机制（关系表 + RPC + CLI + 测试 + 部署验证） | 已实现 | .workbuddy/memory/2026-08-20.md | 子任务 sub-1 交付 |
| 函数级资源锁 registry（锁函数级资源） | 未开发 | .workbuddy/memory/2026-08-20.md | 仅设计确认（依赖 agent 注册表），无实现 |
| agent 注册表（能力路由/控制平面） | 未开发 | .workbuddy/memory/2026-08-20.md | 记为明确缺口清单，未实现 |
| SCHEMA_VERSION 一致性修复（v57 漂移 → v58 迁移） | 已实现 | .workbuddy/memory/2026-08-20.md | 实库迁移 v58 全绿 |
| MSVC 构建环境脚本（scripts/msvc-env.sh） | 已实现 | .workbuddy/memory/2026-08-20.md | 新建，前置真 MSVC link.exe |
| refresh_shared_runtime.ps1 部署脚本修复（Replace 失败） | 已实现 | .workbuddy/memory/2026-08-20.md | 部署脚本修复 |
| task.supersede governance hardening（schema v59、ledger durability、lease+fencing、promotion gate） | 已实现 | .workbuddy/memory/2026-08-21.md | 评审 PASS + apply/close + release 部署 |
| workspace capture 链修复（verify_capture per-instance、resolve_workspace_id_by_instance） | 已实现 | .workbuddy/memory/2026-08-21.md | commit 4cfef76 / b345b9a |
| A′ 流水线自动循环运行时（rolling-window gate、自动循环 driver） | 部分实现 | .workbuddy/memory/2026-08-21.md | 设计就绪；派工内核（task next_action）已实现，自动循环 driver 未落地 |
| CLI-01 health/manifest/capability daemon 化 | 已实现 | .workbuddy/memory/2026-08-21.md | 实现+测试完成 |
| CLI-02 cw search daemon-only | 已实现 | .workbuddy/memory/2026-08-21.md | 迁移完成 |
| CLI-03 task show/list/status-tree 只读 authority | 已实现 | .workbuddy/memory/2026-08-21.md | 迁移完成 |
| MCP-001 get_role_view Rust native | 已实现 | .workbuddy/memory/2026-08-21.md | 迁移完成 |
| P0-J role_worker 身份体系（enroll/revoke/status、credential_hash、schema v60） | 已实现 | .workbuddy/memory/2026-08-22.md | Reviewer 源级+存活态验证通过；缺口：task.apply/close handler 无 require_role_worker 强制（端点级未验证） |
| P0-J-D 受控刷新 remediation | 部分实现 | .workbuddy/memory/2026-08-22.md | reviewer_blocked：refresh 早于独立 Reviewer PASS（时序违例），remediation 未独立处置 |
| MCP-026~028（get_symbol_commit_history、parse_codeowners、get_project_dependencies）Rust 原生迁移 | 已实现 | .workbuddy/memory/2026-08-22.md | commit 7d337e9/87e790e/3f02f37，live 测试 115/115 |
| MCP-033~053 共 21 张工具卡 Rust 原生迁移（who_to_ask、get_ownership_map、guardrail_scan/check_edit/list_rules、blast_radius、ask_codebase、get_token_savings_report、get_vulnerability_blast_radius、get_clone_aware_impact、review_readiness、cross_layer_impact、evolution_frequency、hotspot_evolution、defect_learn、list_branches、merge_preview、get_edit_history、find_shared_symbols、cross_repo_impact/summary 等） | 已实现 | .workbuddy/memory/2026-08-22.md | 逐卡 review + commit + live HTTP 测试；期间修复 COMPAT_ROUTE_WHITELIST 残留与 MutexGuard 死锁 |
| MCP 工具整体迁移进度（H4C 批次） | 部分实现 | .workbuddy/memory/2026-08-22.md | 08-22 时点累计约 43 张完成、剩余 open 约 125 张；08-26 核验 MCP-001~070 已全部 both 双在 |
| INT-001 stats_top_files Rust 原生迁移 | 已实现 | .workbuddy/memory/2026-08-23.md | Rust handler 真实现、COMPAT_ROUTE_WHITELIST 残留修复（a5ff6a3）；08-26 提交 ef6582d 并登台账；E2E 部署验证未见完成记录 |
| `cw task create` 三角色 role_contracts 写入（修复 E_TASK_CONTRACT_BOOTSTRAP_ROLE_SOURCE） | 已实现 | .workbuddy/memory/2026-08-23.md | 诊断实证 contract_count=3；08-26 b9546a3 完整修复（--role-contracts + _build_role_contracts + cw_cli.rs 注入）并 E2E 验证 |
| 为已存在 task 注入 role_contracts 的受支持 RPC/CLI | 未开发 | .workbuddy/memory/2026-08-23.md | 缺口提示，建议补 |
| `cw task delete` | 未开发 | .workbuddy/memory/2026-08-23.md | 缺口提示（孤儿任务无清理手段），建议补 |
| SRV-001：mcp.common.get_db_path_for_daemon Rust handler + Python 薄客户端化 | 已实现 | .workbuddy/memory/2026-08-24.md | commit 837515e，no-ff merge master 38072bf；Rust 单测 2/2、Python 测试 7/7 |
| SRV 批次模式（SRV-002..019 逐卡 Rust daemon 化） | 部分实现 | .workbuddy/memory/2026-08-24.md | SRV-002（audit_log）已合并 03f8b8c；SRV-003..019 待推进 |
| SRV-003：backup/restore Rust daemon 化（backup_restore_handlers.rs + Python 薄客户端） | 部分实现 | .workbuddy/memory/2026-08-25.md | 工程 e4fc663 交付但治理门禁未闭环；对象被 prune 后 08-26 抢救入库 master 901cc3c（handler+测试+mod 声明），RPC 路由接线为后续动作 |
| 客户端 schema v60 对齐 + Windows Named Pipe daemon 可用性探测（router.rs WaitNamedPipeW） | 已实现 | .workbuddy/memory/2026-08-25.md | commit 469d381，6 处 schema 常量对齐 v60 |
| （执行/验证记录，无独立功能点） | - | .workbuddy/memory/2026-08-25.md | git 对象库损坏诊断与恢复（全量备份、update-ref、重建 index） |
| `cw task create` 三角色 role_contracts 原子初始化 | 已实现 | .workbuddy/memory/2026-08-26.md | commit b9546a3；E2E 验证 contract_count=3，bootstrap 推进到 WORKSPACE_REQUIRED |
| P0-G task.claim.recover 跨角色 reviewer lease 校验补丁 + `cw task claim-recover` CLI + daemon_client 薄壳 + 9 E2E | 已实现 | .workbuddy/memory/2026-08-26.md | 部署后 R0 执行成功（claim_status=released，recovery_event_id=3907） |
| CLI-079 `_local_close` fail-closed 修复（去除直连 db.task_close） | 已实现 | .workbuddy/memory/2026-08-26.md | commit 5e53440，test_cli_079 3 passed |
| CLI/MCP agent_instance_id 透传（7 个 task parser + lease + _collect_identity 第 5 字段） | 已实现 | .workbuddy/memory/2026-08-26.md | commit e04c0e2，6 例单测过 |
| 三份启动模板 v3（写命令带身份、lease acquire→release 生命周期、session 互异） | 已实现 | .workbuddy/memory/2026-08-26.md | commit 847d6ae |
| cw_task_commit_ledger.json 任务↔提交台账（task_id↔commit_id 关联纪律） | 已实现 | .workbuddy/memory/2026-08-26.md | master 594c3a8，1366 行 119 条 |
| 203 子任务缺口清单与链路核实（cw_203_gap_report.md、cw_chain_verify_report.md、cw_mcp_int_p0_verify_report.md、函数归因 batch_01~06） | 已实现 | .workbuddy/memory/2026-08-26.md | 四系列 242 任务 0 真缺失；签名级比对 0 真实丢失 |
| （执行/验证记录，无独立功能点） | - | .workbuddy/memory/2026-08-26.md | 回收站 364 个 git 对象恢复、pilot 分支缺口判定、未跟踪文件 426 个分批入库、仓库备份/push/bundle/gc |
| refresh_shared_runtime.ps1 MSVC 环境注入（Set-MsvcBuildEnv） | 已实现 | .workbuddy/memory/2026-08-26.md | commit 952e476，修复干净会话缺 LIB/INCLUDE 的部署失败 |
| compat_worker tools_collab.py 模块级崩溃修复（空只读方法表死调用） | 已实现 | .workbuddy/memory/2026-08-26.md | import 验证 OK |
| `cw collab verdict` CLI 全字段透传重写（reviewer 结构化 verdict 正式落库出口） | 已实现 | .workbuddy/memory/2026-08-26.md | py_compile + --help 字段齐全；端到端待 daemon 重建后验证 |
| H5A-2 selector 性能优化（Rust 侧缓存/mmap） | 已实现 | .workbuddy/memory/2026-08-27.md | 复审 PASS（correctness 7/7、内存 RSS 降 227MB）；遗留 db_file 数据残留为独立缺陷 |
| legacy_compat.py 旧任务 Role Contract shim 绑定（X-legacy-contract，217 行） | 已实现 | .workbuddy/memory/2026-08-27.md | 为无 binding 的 24 个 CWW-LOOM-* 旧任务克隆三角色合同 |
| EPC-A 数据迁移脚本（legacy 任务 evidence 迁移） | 已实现 | .workbuddy/memory/2026-08-27.md | 修复 400 个 legacy 任务 E_DATAMIGRATION_REQUIRED |
| session_worker 全链路 step 状态跟踪 | 已实现 | .workbuddy/memory/2026-08-28.md | claim_test_004/006/007/009 全链路通过 |
| claim 身份诊断修复（禁用全局默认身份、--identity 优先） | 已实现 | .workbuddy/memory/2026-08-28.md | 修复 E_IDENTITY_REQUIRED 误报 |
| task_evidence_events schema v60 数据迁移（EPC-A 脚本完善 + execute_data_migration.py + E2E） | 已实现 | .workbuddy/memory/2026-08-28.md | 迁移修复 + E2E 通过 |
| legacy 任务 Role Contract binding 修复（手动 UPDATE + session_worker manual binding repair mode） | 已实现 | .workbuddy/memory/2026-08-28.md | 20 个 08-22 老任务补 binding |
| loop-prompt v2（fix_defect 整改流程 + claim-recover 完整命令） | 已实现 | .workbuddy/memory/2026-08-28.md | 交付 |
| 数据迁移工具 C 级缺陷修复（外部 schema 校验、backup 不覆盖、XML 报告、无锁分块扫描、rollback manifest sha256 校验等 12 项） | 已实现 | .workbuddy/memory/2026-08-29.md | 强制补齐后评审 PASS |
| 无锁分块扫描（10 万行 <1s） | 部分实现 | .workbuddy/memory/2026-08-29.md | 100 万行场景 BLOCKED：64-bit fingerprint collision 风险未修复 |
| EXCLUDED 任务批量迁移（33 任务 49 条 evidence 记录） | 已实现 | .workbuddy/memory/2026-08-29.md | Test 1/3 + 全部迁移完成，任务全部 closed |
| 治理 verdict 合法性 fail-closed 校验（review-time traceability gate） | 已实现 | .workbuddy/memory/2026-08-30.md | 345 任务全部 fail-closed UNVERIFIED（verdict 合法性优先级高于 review-time traceability） |
| per-task 真实验证流程（替代批量 re-verdict） | 部分实现 | .workbuddy/memory/2026-08-30.md | 首日 3/140；08-31 达 75/140 PASS |
| 数据迁移 resumability（manifest 分块恢复） | 部分实现 | .workbuddy/memory/2026-08-30.md | 88 分钟中断后部分恢复；incomplete manifest 测试 1/7 通过，未完成 |
| 本地 RAG（qwen3 8B / glm-4.5-air 本地模型） | 废弃 | .workbuddy/memory/2026-08-30.md | 多模型不可用/低速低质，放弃本地 RAG，接受缓存外文本查询 |
| fallback tokens 修复（A′ checkpoint c511716） | 已实现 | .workbuddy/memory/2026-08-30.md | commit c511716 |
| per-task 验证 day3-5（140 任务） | 部分实现 | .workbuddy/memory/2026-08-31.md | 75/140 PASS（66 closed / 9 review）；29 任务被多租户 fail-closed 中断后恢复 |
| 多租户 fail-closed 解锁 EPC-D（schema v60→v62 迁移、655 evidence 条目、session→agent 实体规范化、672 行新增） | 已实现 | .workbuddy/memory/2026-08-31.md | E2E 测试通过，解除多租户访问阻塞 |
| CLI 桥 workspace binding fail-closed | 已实现 | .workbuddy/memory/2026-08-31.md | E2E 6/6 通过 |
| CLI 桥身份分类（--identity 桥接 / 无 bridge 直连 / 兼容身份注册等 4 类 case） | 已实现 | .workbuddy/memory/2026-08-31.md | 修复 cw client 无 --identity |
| 44 个 08-22 claim 任务恢复（EPC-D + task_claim_recover） | 已实现 | .workbuddy/memory/2026-08-31.md | 28 任务 claim 释放成功，executor 领取继续闭环 |
| legacy 任务 X-legacy-contract 绑定批量关闭（12 个 legacy 任务，53 task_events） | 已实现 | .workbuddy/memory/2026-08-31.md | Plan A 执行完成 |
| 295 任务批处理诊断 + P3 修复计划（3 阶段、7 天窗口） | 部分实现 | .workbuddy/memory/2026-08-31.md | 129 PASS、65 evidence 缺失等分类；修复计划批准执行中 |
