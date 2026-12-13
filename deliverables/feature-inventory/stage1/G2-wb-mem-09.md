# Stage1 提取：G2-wb-mem-09

处理文件数：25

## 已处理文件

- .workbuddy/memory/2026-09-01.md
- .workbuddy/memory/2026-09-02.md
- .workbuddy/memory/2026-09-03.md
- .workbuddy/memory/2026-09-06.md
- .workbuddy/memory/2026-09-07.md
- .workbuddy/memory/2026-09-08.md
- .workbuddy/memory/2026-09-09.md
- .workbuddy/memory/2026-09-10.md
- .workbuddy/memory/2026-09-11.md
- .workbuddy/memory/2026-09-14.md
- .workbuddy/memory/2026-09-15.md
- .workbuddy/memory/2026-09-16.md
- .workbuddy/memory/2026-09-17.md
- .workbuddy/memory/2026-09-18.md
- .workbuddy/memory/2026-09-19.md
- .workbuddy/memory/2026-09-20.md
- .workbuddy/memory/2026-09-21.md
- .workbuddy/memory/2026-09-22.md
- .workbuddy/memory/2026-09-23.md
- .workbuddy/memory/2026-09-24.md
- .workbuddy/memory/2026-09-25.md
- .workbuddy/memory/2026-09-26.md
- .workbuddy/memory/2026-09-27.md
- .workbuddy/memory/2026-09-28.md
- .workbuddy/memory/2026-09-29.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| Role Prompt v1 Gate manifest 三轮评审（v1→v2→v3 收敛） | 已实现 | .workbuddy/memory/2026-09-01.md | 三轮评审收敛出 v3 定稿；后续 GATE-0/GATE-1A 全部通过（09-02 佐证） |
| BR-01 前置门禁拦截（strict workspace binding） | 已实现 | .workbuddy/memory/2026-09-01.md | 本体于 09-02 提交 9e06fcd 并 closed |
| claim-recover（租约恢复） | 待核验 | .workbuddy/memory/2026-09-01.md | 仅记录能力名，无实现/完成状态标记 |
| daemon 写路径楔死根因诊断（外部进程持锁）与 kill-before-write 恢复配方 | 待核验 | .workbuddy/memory/2026-09-01.md | 诊断/运维配方，非产品功能，无状态标记 |
| compat_worker 崩溃修复 | 已实现 | .workbuddy/memory/2026-09-01.md | 修复完成记录 |
| 漂移#1/#2 修复 | 已实现 | .workbuddy/memory/2026-09-01.md | 修复完成记录 |
| BR-01 daemon strict workspace binding | 已实现 | .workbuddy/memory/2026-09-02.md | commit 9e06fcd，closed |
| BR-02 Python CLI parity | 已实现 | .workbuddy/memory/2026-09-02.md | commit ca8c2fb |
| BR-03 Rust CLI parity | 已实现 | .workbuddy/memory/2026-09-02.md | commit 0dadb0c |
| BR-04 v2 review vehicle | 已实现 | .workbuddy/memory/2026-09-02.md | commit f4fe6e5 |
| GATE-0（治理 Gate 基线） | 已实现 | .workbuddy/memory/2026-09-02.md | commit 9855da6 |
| GATE-1A（父任务 Role Contract 门禁） | 已实现 | .workbuddy/memory/2026-09-02.md | commit fd3ed037，closed |
| bootstrap recovery 冻结卡 | 未开发 | .workbuddy/memory/2026-09-02.md | 仅冻结建卡，未见实施/闭环记录 |
| Workspace Authority Reconciliation | 已实现 | .workbuddy/memory/2026-09-02.md | commit b91b4c43，closed |
| reconciliation post-closure 修复 | 已实现 | .workbuddy/memory/2026-09-03.md | commit cc799b0/f6fdafd |
| remediation 数字键修复 | 已实现 | .workbuddy/memory/2026-09-03.md | commit fdead51 |
| live-tuple v3 写路径修复 | 已实现 | .workbuddy/memory/2026-09-03.md | commit 09e4915 |
| mcp 包损坏环境修复（CW_COMPAT_PYTHON） | 已实现 | .workbuddy/memory/2026-09-03.md | 环境修复完成 |
| GATE-1B fix_defect CLI 退出码 | 已实现 | .workbuddy/memory/2026-09-06.md | commit 2039a039 |
| bridge 等价证明 | 已实现 | .workbuddy/memory/2026-09-06.md | commit aa09454a/d101974 |
| RP-00 spec validator | 已实现 | .workbuddy/memory/2026-09-06.md | commit ce17c936 |
| RP-01 build.rs+validator | 已实现 | .workbuddy/memory/2026-09-06.md | commit 89860ded |
| SR-01 / SR-02 | 已实现 | .workbuddy/memory/2026-09-06.md | commit 37dfa370 / bcc60158 |
| RP-02~RP-08（Role Prompt 编译链批次） | 已实现 | .workbuddy/memory/2026-09-06.md | commit ef7cccf7/3e9e578b/10b879aa/72cc0476/b4d5bff8/db040312/c0184b5e，全部 closed |
| RP-06-cli（CLI 侧 Role Prompt 接入） | 已实现 | .workbuddy/memory/2026-09-07.md | commit 025c1533 |
| RP-09 Skill/docs cutover | 已实现 | .workbuddy/memory/2026-09-07.md | commit 7a6564a |
| RP-10（双 reviewer verdict 收口） | 已实现 | .workbuddy/memory/2026-09-07.md | closed，双 reviewer verdict |
| ADJ-RP10-01 remediation 卡 | 未开发 | .workbuddy/memory/2026-09-07.md | 开卡（open），无闭环记录 |
| RP umbrella + RP-01 twin 级联收尾（task.cascade_close 一次调用关闭 twin 与 umbrella） | 已实现 | .workbuddy/memory/2026-09-08.md | COMPLETE；Epic 未动；cascade_close 能力得到应用验证 |
| Role Prompt v1 全链闭环 | 已实现 | .workbuddy/memory/2026-09-08.md | closed_completed |
| 收敛 Code Review（client_convergence_codereview_20260909 报告） | 已实现 | .workbuddy/memory/2026-09-09.md | 报告产出并驱动 P0-CR1~16 修复 |
| P0-CR1/CR2/CR3 修复 | 已实现 | .workbuddy/memory/2026-09-09.md | commit 79d3c83 |
| CR4~CR16 批量修复 | 已实现 | .workbuddy/memory/2026-09-09.md | commit bbeb2cc/78c7b9a/26be5a4/dea6f4a |
| CR9（http-security-profile-v2） | 部分实现 | .workbuddy/memory/2026-09-09.md | design-only（d65fb46，仅交付 http-security-profile-v2-design.md，实现未落地） |
| G1 影子 server 下线 | 已实现 | .workbuddy/memory/2026-09-09.md | commit 4a780f3 |
| P0-COMPAT-v3 58/58 compat 方法迁移（首批 6 卡开卡→全量完成） | 已实现 | .workbuddy/memory/2026-09-09.md | 首批 6 卡 v3 重开；09-10 证实 58/58 全 closed（tools_task 3347050/tools_semantic 1b8a755/tools_security 9c7ff4b/tools_summary b203ed8） |
| identity-lease-small 首卡迁移闭环 | 已实现 | .workbuddy/memory/2026-09-09.md | commit 8b6fdc1 |
| tools_query 8 方法闭环 | 已实现 | .workbuddy/memory/2026-09-09.md | commit b797131 |
| P0-COMPAT-v3 58/58 完成（含 tools_task/tools_semantic/tools_security/tools_summary 全 closed） | 已实现 | .workbuddy/memory/2026-09-10.md | 58/58 全部 closed |
| 路由矩阵三向漂移修复（31 条目） | 已实现 | .workbuddy/memory/2026-09-10.md | 修复完成 |
| G4（治理 Gate 第 4 批） | 已实现 | .workbuddy/memory/2026-09-10.md | commit 97becdd，closed |
| GOV-FIX-01（空 role 覆写漂移、_governance_gate、identity_discovery） | 已实现 | .workbuddy/memory/2026-09-10.md | commit d817a4d，closed |
| GOV-FIX-03（cascade_close 被替代卡豁免） | 已实现 | .workbuddy/memory/2026-09-10.md | commit 67b5c8e，7/7 closed |
| GOV-FIX-03/04 治理卡闭环 | 已实现 | .workbuddy/memory/2026-09-11.md | T-1789078476262-2ce6dfc8 / T-1789083808963-caacecc4 |
| GOV-FIX-04 终态投影短路 | 已实现 | .workbuddy/memory/2026-09-11.md | commit 031355e |
| 23 张探针/backlog 卡核验（A 组 14 cascade_close、B 组 7 supersede、C 组 2 贝叶斯承接卡） | 已实现 | .workbuddy/memory/2026-09-11.md | 核验完成；贝叶斯承接卡 a1632a68/e7138e40 已建卡 |
| 贝叶斯承接卡（a1632a68/e7138e40 承接的功能） | 未开发 | .workbuddy/memory/2026-09-11.md | 仅建卡承接，无实施/闭环记录 |
| GOV-FIX-05 批次 1（121 张卡核验，114 真闭合；发现 cascade-close RC=0 假成功缺陷） | 已实现 | .workbuddy/memory/2026-09-11.md | 批次完成；假成功缺陷转 GOV-FIX-06 修复 |
| GOV-FIX-06（cascade_close 拒绝语义修复） | 已实现 | .workbuddy/memory/2026-09-11.md | commit eadfdfec |
| git 对象库灾难恢复 | 已实现 | .workbuddy/memory/2026-09-11.md | commit 53b2958（后 09-18/09-21 再发事故，均有恢复记录） |
| GOV-FIX-05 批次 2（无合同非终态卡 231→1） | 已实现 | .workbuddy/memory/2026-09-11.md | 批次完成 |
| GOV-FIX-07（DaemonRemoteError→sys.exit(2)） | 已实现 | .workbuddy/memory/2026-09-11.md | commit cedadf0 |
| GOV-FIX-08（14 处分支巡检） | 已实现 | .workbuddy/memory/2026-09-11.md | commit c981026 |
| PYT-回归卡（step0 done、step3 fail 派生 fix_defect 补救步） | 已实现 | .workbuddy/memory/2026-09-11.md | 09-11 时点部分实现；09-20 证实 A′ 全环闭环 closed（跨文档互证） |
| C-16（handle_assignment_show 走 task_bound_workspace_id） | 已实现 | .workbuddy/memory/2026-09-14.md | commit 5cfb158，closed |
| C-17（admin 路由块 21 方法代理 ROWID 缺陷，路由层单点 open_codegraph_db_write） | 已实现 | .workbuddy/memory/2026-09-14.md | commit 186582e，closed |
| C-18（MCP-015 陈旧断言） | 已实现 | .workbuddy/memory/2026-09-14.md | commit 2a6918e，closed |
| C-19（gc_audit 坏列） | 已实现 | .workbuddy/memory/2026-09-14.md | commit e2a2853，closed |
| C-20/C-21/C-22（当日建卡） | 已实现 | .workbuddy/memory/2026-09-14.md | 建卡时 open；09-15 证实三卡全闭环（跨文档互证） |
| C-20（action_id/revocation_id 补齐） | 已实现 | .workbuddy/memory/2026-09-15.md | commit 878e924，closed（verdict V-0c82595367c1f79caa180eb8） |
| C-21（第二路由块 19 方法代理 ROWID 缺陷） | 已实现 | .workbuddy/memory/2026-09-15.md | commit b7fa16f，closed（verdict V-ae6e85b13bfe707d0b9adb3e） |
| C-22（模板 target_file 文件级化） | 已实现 | .workbuddy/memory/2026-09-15.md | commit 6986826，closed；C 桶 12 卡至此全部闭环 |
| NF1（gate.resolve_findings 坏列） | 已实现 | .workbuddy/memory/2026-09-15.md | commit 5c9806b，closed |
| NF2（summary.generate 版本化事务重写） | 已实现 | .workbuddy/memory/2026-09-15.md | commit 00ca39b，closed |
| pyt_remaining_handoff 交接文档 | - | .workbuddy/memory/2026-09-15.md | 执行/交接记录，无独立功能点（b4c5756） |
| §W3 windows E2E（38P/1S/0F）、WSL 4 类陈旧断言修复、lease_gate 16P→20P | 已实现 | .workbuddy/memory/2026-09-16.md | 测试修复落地；§W3 rev2 于 09-17 A′ 全链闭环 closed |
| C-23 产品缺陷修复（tools_task.py task_create 缺 workspace 参数 + ->str 注解失配） | 已实现 | .workbuddy/memory/2026-09-16.md | commit e4b335d + f91b8d9，A′ 全链闭环 closed |
| 收敛架构核查（业务/DB/第三方解析器全量下沉 Rust；COMPAT_ROUTE_WHITELIST=0；PyO3 仅服务 Python 侧 CLI 构建路径；文件入库 4 档降级链；Linux 多用户三层部署模型） | 已实现 | .workbuddy/memory/2026-09-17.md | 两轮实证扫描核查结论（架构现状确认，非新功能） |
| C-24（runtime role variants / role_in_match 租约角色归一化） | 已实现 | .workbuddy/memory/2026-09-17.md | T-1789572547537-1bc143b4 终态 closed/completed/COMPLETE（verdict V-8ef91a55） |
| §W3 rev2 全链闭环 | 已实现 | .workbuddy/memory/2026-09-17.md | T-1789529126780-6cf84728 终态 closed/completed/COMPLETE |
| P0-CR 收编卡（79d3c83 代码内容在 HEAD 保全） | 已实现 | .workbuddy/memory/2026-09-17.md | T-1789046208235-309d2008 closed；披露：79d3c83 因灾难恢复不在历史，代码内容在 HEAD |
| 台账完整性审计（60 唯一 commit 中 26 dangling） | - | .workbuddy/memory/2026-09-17.md | 审计/核查记录，无独立功能点 |
| Q7/Q8/Q9 落地（call_with_fd 能力守卫、probe_vcs_info 客户端 git 探测、job runner 消费上报 VCS + ensure_git_repo 守卫） | 已实现 | .workbuddy/memory/2026-09-17.md | commit fb3fe65/8e1525f/23242ac |
| Q9 遗留清理（第二套 Rust agent cw_agent.rs 死代码清理；gzip 压缩传输：canonical_bytes_gz_b64 + decompress_gz_bounded 防 bomb + MAX_BODY_BYTES 8MiB→64MiB） | 已实现 | .workbuddy/memory/2026-09-17.md | commit 7a70ed9 等 |
| Q10（raw-gz-body multipart + 异步受理 + 部署闭环；4 个 MCP 工具 ->str→dict 修复） | 已实现 | .workbuddy/memory/2026-09-17.md | commit a9f8bde/efee889/a1440c9/6798ff3 |
| CR8 实质闭合 | 已实现 | .workbuddy/memory/2026-09-17.md | 实质闭合确认 |
| build/ 跳过移除 | 已实现 | .workbuddy/memory/2026-09-18.md | commit e5f94b0；09-22 证实内容在 master，被 0bea95e 吸收 |
| git stash 事故与 72 提交恢复 | - | .workbuddy/memory/2026-09-18.md | 灾难恢复记录，无独立功能点 |
| task.split hotfix（workflow 字段透传 + E_TASK_STATUS_INVALID 语义修正） | 已实现 | .workbuddy/memory/2026-09-18.md | commit aeeaf3f |
| review-21 全量整改（21 卡） | 已实现 | .workbuddy/memory/2026-09-18.md | review-21 21/21；09-19 证实 21/21 closed（跨文档互证） |
| 桶 A 补装 14 个 tree-sitter 语法包 | 已实现 | .workbuddy/memory/2026-09-18.md | 语法包补装完成 |
| S2 compat 收口（report→close 闭环） | 已实现 | .workbuddy/memory/2026-09-19.md | commit d730881，closed |
| 11 项 KNOWN_DRIFT 归零（矩阵登记同步） | 已实现 | .workbuddy/memory/2026-09-19.md | commit 4135fdb |
| compat 死代码清理（tools_query 8 + p3 5 + p4 1 退役块） | 已实现 | .workbuddy/memory/2026-09-19.md | commit 4135fdb + edb8302 |
| 38 张探针卡关闭 | 已实现 | .workbuddy/memory/2026-09-19.md | 38/38 closed |
| task.split 治理修复（reviewer 环卡点） | 已实现 | .workbuddy/memory/2026-09-19.md | 09-19 时点部分实现（reviewer 环卡点）；09-20 证实 A′ 全环闭环 closed（跨文档互证） |
| task.split 治理卡 A′ 全环闭环（T-1789778288712-f5708a8c） | 已实现 | .workbuddy/memory/2026-09-20.md | 终态 closed/completed/COMPLETE |
| P2 卡修复（handle_task_create_subtask title fail-closed） | 已实现 | .workbuddy/memory/2026-09-20.md | commit ab551bf，closed/COMPLETE |
| PYT-回归 step#6 推进 + C-14 修复（lease 查询 role 变体集匹配） | 已实现 | .workbuddy/memory/2026-09-20.md | commit 8a5f83c，两卡 A′ 全环闭环 closed |
| C-13 修复（db/db_stdlib.py 符号导入先父后子） | 已实现 | .workbuddy/memory/2026-09-20.md | commit c238cd7，closed |
| #36 workspace-authority-snapshot-binding 验证 | 已实现 | .workbuddy/memory/2026-09-20.md | commit c849f418，6/6 PASS，closed |
| BR-03 三卡 e2e 探针任务关闭（4 卡解链） | 已实现 | .workbuddy/memory/2026-09-20.md | 全部关闭 |
| 4 张死锁卡解链（allowlist 扩展 1f8fce9 + steps.bootstrap_legacy + step.bind_role_contract） | 已实现 | .workbuddy/memory/2026-09-20.md | 4 卡全 closed |
| db/ 退休 phase-3（4 个生产文件断开 callwarden.db） | 已实现 | .workbuddy/memory/2026-09-20.md | commit f46c984→26ffad8 |
| tests/ db 引用清理 A 类改指（9 文件） | 已实现 | .workbuddy/memory/2026-09-20.md | commit 64cda51，166 passed |
| #35 父卡治理解链（allowlist fa58b35） | 已实现 | .workbuddy/memory/2026-09-20.md | 部署当时待用户执行；09-21 证实 run7 全链通过、closed/COMPLETE（跨文档互证） |
| #35 父卡治理链修复（bootstrap 事务半提交孤儿修复 + precondition_role_sources 前移 + allowlist 扩展） | 已实现 | .workbuddy/memory/2026-09-21.md | commit a645fbe；run7 全链通过，closed/COMPLETE，24 子任务全 closed |
| db/ 退休验收③ 路线 B（P0 摘 __init__.py db 导入；P1 生产 23 文件懒加载；P2 purity 守卫 + db/ 降级测试支持层） | 已实现 | .workbuddy/memory/2026-09-21.md | commit fcdc2f5 |
| task.split hotfix 收尾（Rust fixture 补 description） | 已实现 | .workbuddy/memory/2026-09-21.md | commit 2224c29 |
| SAP 三卡治理关闭（SAP-0058 SARIF 空结果修复；SAP-0071 确认早已修复；SAP-placeholder 不成立/已修复 + SAP-0573 补测试） | 已实现 | .workbuddy/memory/2026-09-21.md | commit dff685997/972eac1a9/d221c09f1 |
| KNOWN_DRIFT 漂移修正（both_missing 冻结集改空集） | 已实现 | .workbuddy/memory/2026-09-21.md | commit a4ff9e5 |
| git 灾难与恢复（bare clone 重建） | - | .workbuddy/memory/2026-09-21.md | 灾难恢复记录，无独立功能点 |
| E2E 残留任务清理（34 张，supersede→cascade_close 清零） | 已实现 | .workbuddy/memory/2026-09-21.md | 34 张全部闭环 |
| 「真实修改是否丢失」专项诊断（对象集合差集方法） | - | .workbuddy/memory/2026-09-22.md | 诊断/核查记录，无独立功能点 |
| P0 cw-daemon 单实例实现（single_instance.rs 跨进程锁 + UDS socket 抢座防护 + manifest 覆盖保护） | 已实现 | .workbuddy/memory/2026-09-22.md | 09-22 时点代码+测试完成待部署；09-27 证实 P0 单实例守卫卡 closed/COMPLETE（wave0/wave1 E2E）（跨文档互证） |
| Windows LockFileEx 排他锁阻止读取的真实 bug 修复 | 已实现 | .workbuddy/memory/2026-09-22.md | locked_file_read_platform_contract 回归钉住 |
| P1 route-matrix current_backend 回填 | 已实现 | .workbuddy/memory/2026-09-22.md | commit 8ca94e9 |
| 17 项 KNOWN_DRIFT（RP-07 清单）确认全部解决 | 已实现 | .workbuddy/memory/2026-09-22.md | 核验完成 |
| C:/git_work 下 cw 副本盘点与批 1/2/3 清理 | - | .workbuddy/memory/2026-09-22.md | 运维清理记录，无独立功能点 |
| P2 CLI-link 审计（Rust 59 顶层 ⊂ Python 65；19 命令正确接线；35 个 query_local 完全无 daemon 路径；6 个 local_only 治理命令双侧行为差异） | 已实现 | .workbuddy/memory/2026-09-23.md | 审计报告 deliverables/p2-cli-link-audit-20260923.md 产出 |
| P2-1~P2-4 治理建议卡（35 个 query_local 补 enterprise/fail-closed；local_only 双侧对齐；Rust 补 5 治理命令；coupled-fns 双侧无 daemon 方法） | 未开发 | .workbuddy/memory/2026-09-23.md | 仅建议成卡，无实施记录 |
| daemon 启动机制三问取证（启动三路径 / 双 daemon authority split 危害 / flock 内核级释放） | - | .workbuddy/memory/2026-09-23.md | 核查记录，无独立功能点（P0 单实例守卫设计依据） |
| P0 部署 + E2E 测试矩阵方案（L0/L1/L2 分级 + 独立 authority 隔离） | 已实现 | .workbuddy/memory/2026-09-23.md | 方案成稿 p0-deploy-and-e2e-matrix-plan-20260923.md；CLI/MCP E2E 于 09-23/24 执行 |
| Wave 0.5 离线 RPC 名对账（MISSING_IN_DISPATCH 0 / TRUE_ORPHAN_RPC 0；79 compat 键转迁移 backlog） | 已实现 | .workbuddy/memory/2026-09-23.md | e2e_rpc_name_reconcile.py 可复现脚本 |
| P0 部署溯源卡创建（T-1790136923625-2803e218） | 已实现 | .workbuddy/memory/2026-09-23.md | 建卡完成；卡本身于 09-27 closed/COMPLETE |
| CLI E2E 全量冒烟 Wave 1（146 叶子命令全量；确认 F-001~F-007 缺陷） | 已实现 | .workbuddy/memory/2026-09-23.md | cli_e2e_runner v3；产物 cli-e2e-findings.md + cli_e2e_matrix.json |
| F-006 修复（task.* 族 rpc_params 缺 workspace_id，task.list 注入显式 workspace_id） | 已实现 | .workbuddy/memory/2026-09-23.md | commit a3dfa9f，closed（live verification 4/4） |
| F-003 推进（daemon 侧数字主键回退 lookup_workspace_by_identifier） | 已实现 | .workbuddy/memory/2026-09-23.md | commit 54a7b07；09-23 时点 step3 待部署验证，09-24 证实完整闭环 closed（跨文档互证） |
| 5 张 CLI 修复卡创建（F-003/F-004/F-005/F-006/F-007） | 已实现 | .workbuddy/memory/2026-09-23.md | 自举建卡（走 Python daemon RPC 路径） |
| F-003 完整闭环（live verification 6/6，closed） | 已实现 | .workbuddy/memory/2026-09-24.md | 部署证据 git_head 54a7b0777fd4 |
| F-007/F-004/F-005 三卡代码完成 + 治理闭环（全部 closed） | 已实现 | .workbuddy/memory/2026-09-24.md | commit 2e931e9 + dadbcce；CLI 全量回归 146 命令 PASS 无回归 |
| F-004 LIVE 缺陷修复（Windows 生产入口 state_factory 补 with_toolchain_store 注入） | 已实现 | .workbuddy/memory/2026-09-24.md | commit dadbcce，验证 4/4 |
| 部署脚本乱码修复（UTF-8 输出编码临时切换） | 已实现 | .workbuddy/memory/2026-09-24.md | refresh_shared_runtime.ps1 L283 修复 |
| daemon HTTP transport 未启用根因修复（Start-Process 传入 --http-bind） | 已实现 | .workbuddy/memory/2026-09-24.md | 部署脚本修复并验证 manifest 刷新 |
| MCP 243 工具全量测试（OK 108/OK_EMPTY 37/MCP_ERR 31/WRITE_SKIP 67） | 已实现 | .workbuddy/memory/2026-09-24.md | commit fbc3ae6 + 201cb37；测试 harness 2 缺陷修复 |
| F-010 修复（complexity_hotspots/largest_functions SQL LIMIT 参数错配） | 已实现 | .workbuddy/memory/2026-09-24.md | commit 2497600，live verification PASS |
| 偶发超时真根因定性（build_graph 129.6s 慢操作 + 30s 短超时，非 daemon 缺陷） | - | .workbuddy/memory/2026-09-24.md | 核查结论，无独立功能点（后续 09-25 慢方法超时分级承接） |
| F-012 候选（register_workspace 输出模型 int→dict 误报错误） | 已实现 | .workbuddy/memory/2026-09-24.md | 09-24 时点为候选；09-25 证实 F-012 修复（commit 7179b8c）（跨文档互证） |
| 67 个写工具补测 | 未开发 | .workbuddy/memory/2026-09-24.md | 待办（受 build_graph 慢查询与 F-012 阻塞；价值/风险比待确认） |
| 慢方法超时分级（HTTP_SLOW_METHOD_TIMEOUT=300.0 + 分级前缀 + http_method_timeout/_rpc_timeout_for） | 已实现 | .workbuddy/memory/2026-09-25.md | commit f1ca923，25/25 PASS |
| F-012 写工具输出模型修正（register_workspace/set_active_workspace/delete_workspace/remove_file 四工具 bool/int→dict） | 已实现 | .workbuddy/memory/2026-09-25.md | commit 7179b8c（FastMCP structured_output 机制） |
| F-013 修复（route_rpc workspace_id_or_name 显式解析 fail-closed、None 数组归一、build_graph 定向） | 已实现 | .workbuddy/memory/2026-09-25.md | commit eb747d5；MCP 写工具矩阵 OK 12→31 |
| F-014 修复（init_codegraph_schema 补 4 张 canonical 新表 CREATE TABLE IF NOT EXISTS） | 已实现 | .workbuddy/memory/2026-09-25.md | commit 199882d |
| cw.py 被外部规则覆写事故（git checkout 恢复） | - | .workbuddy/memory/2026-09-25.md | 事故恢复记录，无独立功能点 |
| F-014 部署后回归（MCP 矩阵 110 OK/35 OK_EMPTY/31 MCP_ERR/67 WRITE_SKIP） | 已实现 | .workbuddy/memory/2026-09-26.md | 回归验证完成；快照 db_path 634MB/293K 符号 |
| B1/B2 SQL 绑定缺陷修复（get_edit_history i64 映射、rule_list AR-seed-* 固定 id） | 已实现 | .workbuddy/memory/2026-09-26.md | commit 5f9d9fd + 803ab10 |
| NULL id 清理 + guardrail_list_rules 只读化 | 已实现 | .workbuddy/memory/2026-09-26.md | commit c004d17 |
| daemon 持久化 | 已实现 | .workbuddy/memory/2026-09-26.md | commit 25becfc |
| guardrail 修复部署实测通过（B1/B2/C 全闭环） | 已实现 | .workbuddy/memory/2026-09-27.md | 部署实测通过 |
| guardrail_scan 卡闭环（detect-only 实现，14342 findings） | 已实现 | .workbuddy/memory/2026-09-27.md | T-1790476445100-28ed77c4 全环 closed（f8669e6） |
| P0 单实例守卫（daemon-instance 锁 + 双启拒绝 + wave0/wave1 E2E） | 已实现 | .workbuddy/memory/2026-09-27.md | T-1790136923625-2803e218 closed/COMPLETE |
| task.list offset 分页修复（LIMIT ? OFFSET ?） | 已实现 | .workbuddy/memory/2026-09-27.md | T-1790517973322-33d59c58 closed（5fb6f3f；total=755 证伪「398 万」） |
| workspace 1193↔1 双命名空间归一（require_bound_workspace_id 反查归一） | 部分实现 | .workbuddy/memory/2026-09-27.md | T-1790522526627-59fdcdec 开工（e6d1253，55/55 PASS，step0/1 report；step2/3 未完） |
| workspace 1193↔1 双命名空间归一收口（5 工具脱离 MCP_ERR + 治理闭环） | 已实现 | .workbuddy/memory/2026-09-28.md | T-1790522526627-59fdcdec 终态 closed/COMPLETE（09-27 时点部分实现，09-28 收口） |
| 治理缺口：verdict 前置门禁（review 态 apply/close 必须有 pass verdict 或显式 verdict_waiver） | 已实现 | .workbuddy/memory/2026-09-28.md | T-1790563271814-14566fa4 closed/completed（4ee8f8d；负例 E_VERDICT_REQUIRED、正例 verdicts=[pass 入账]） |
| E_ROLE_CONTRACT_HASH_MISMATCH 报错回显期望 hash + governance projection 补 role_contract_hash | 已实现 | .workbuddy/memory/2026-09-28.md | 随 T-1790563271814-14566fa4 落地（verdict 绑定一次成功） |
| 慢查询治理（uncommented_symbols V3 GROUP BY MAX(id) 改写；project_brief 合并单遍 + 正则 OnceLock 预编译） | 已实现 | .workbuddy/memory/2026-09-28.md | T-1790567800125-68b64e1c closed/completed（d1c7c03/32e526f/b4f2baf；uncommented 152~183s→0.13s，project_brief 26.4s→1.77~2.2s） |
| 全矩阵新缺陷扫描→修复（get_gate_decision NULL 崩溃 Option 化；hotspot_evolution 超 8MB 消息上限加 limit） | 已实现 | .workbuddy/memory/2026-09-28.md | T-1790585462302-b48af3cc closed/COMPLETE（4377fac；修复后 243 工具 ERR_OTHER 5→3，残余全为已知参数面差异，真缺陷清零） |
| 重复卡技术性关闭（supersede 单用户环境不可用） | 已实现 | .workbuddy/memory/2026-09-28.md | T-1790585429992-2eaf96c4 走 4 步 report + verdict 技术性关闭 |
| CLI workspace 解析链路修复（resolve_local_workspace_id cwd→root_path 逐级匹配；security.rs/task.rs 两套 active_workspace() 统一 cwd 优先；grep 15 分钟挂起修复：IGNORED_DIRECTORIES 补 build + 回退预算截断） | 已实现 | .workbuddy/memory/2026-09-28.md | T-1790611160320-fdbfb0d4-sub-1 closed/completed（c21f1fd/92af5d0/f70fc96/3e968fa；44/44 rc=0） |
| auto 模式 enterprise 解析 registry 消歧（match_candidates_by_root + select_instance 两级信号：快照就绪 + owner 归属） | 已实现 | .workbuddy/memory/2026-09-29.md | commit 996ebeb；44/44 rc=0，warning 22→2 |
| build-context/toolchain/resolved_edges 三空间 id 修复（daemon resolve_legacy_workspace_id + CLI workspace_rpc_params） | 已实现 | .workbuddy/memory/2026-09-29.md | commit 3870220；两轮部署 passed，活验证 5 用例通过，残余 warning 2→1 |
| function-issues 架构性无 daemon RPC（残余已知限制） | 未开发 | .workbuddy/memory/2026-09-29.md | 09-29 明示为「独立已知限制，非 bug」，无 daemon RPC，未下沉 |
