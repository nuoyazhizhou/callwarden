# Stage1 提取：G2-wb-mem-rest

处理文件数：11

## 已处理文件
- .workbuddy/memory/2026-12-01.md
- .workbuddy/memory/2026-12-02.md
- .workbuddy/memory/2026-12-03.md
- .workbuddy/memory/adjudicator_loop_final_20260829.md
- .workbuddy/memory/adjudicator_round_20260829.md
- .workbuddy/memory/adjudicator_verify_0993d120_20260829.md
- .workbuddy/memory/adjudicator_verify_R4_20260829.md
- .workbuddy/memory/adjudicator_verify_cascade_20260829.md
- .workbuddy/memory/adjudicator_verify_final_20260829.md
- .workbuddy/memory/MEMORY.md
- .workbuddy/memory/wt-1130-cognition.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| 合同修订作者字段 S1+S2（T-1796038862042-46d87d8c） | 已实现 | .workbuddy/memory/2026-12-01.md | closed/completed，3 提交均在 master，tests/test_cli_task_contract_show.py 11 passed |
| 前置条件告知设计伞形卡（T-1795661715269-f3611f48） | 已实现 | .workbuddy/memory/2026-12-01.md | 7/7 子卡全 closed，cascade-close 收口，终态 closed/completed |
| 补 created_by/created_at Rust 断言（T-1796047147842-77046404） | 已实现 | .workbuddy/memory/2026-12-01.md | 4 findings 整改后 post_reveal_amendment 复评 PASS，裁决关单 |
| REQ-GATE-HOLDER-REPORT：review+WAIT 投影 review_pending 修复（T-1796082531996-faf3cc84） | 已实现 | .workbuddy/memory/2026-12-01.md | closed/completed，next_action.rs 单点修复 + 2 新测试，模块回归 43 passed，端到端 AC-1/3/4 取证 |
| REQ-LEASE-AMBIGUOUS-ACTIVE：模糊 active 租约 fail-closed 检测（T-1796091515334-939d4a7c） | 部分实现 | .workbuddy/memory/2026-12-01.md | 4/4 步上报完成（E_LEASE_AMBIGUOUS_ACTIVE + 全取行点检测，52/262 测试过），但卡 review_pending 待独立 reviewer 冷审；取证边界：未重建 daemon、未清历史数据 |
| RG2-05 REQ-IDENTITY-SLOT-PARITY（T-1796143096089-fd12897d） | 已实现 | .workbuddy/memory/2026-12-02.md | closed+completed，复评 PASS，tester AC-1..6 全 PASS，cargo 264 绿，部署附条件同窗达成 |
| 单 C REQ-PYTEST-BASELINE（T-1796112148603） | 已实现 | .workbuddy/memory/2026-12-02.md | closed+completed，654 文件 12 分批全量收口，复评 PASS |
| GAP 收口单：GAP#1 journal 持久层搬出 cli/ + GAP#2 facade/矩阵登记 + GAP#3-i18n t() 化（T-1796187953825-70595ac9） | 已实现 | .workbuddy/memory/2026-12-02.md | closed+completed，复评 PASS，gates-close 双 gate rc=0，T==M==mirror==245 幂等 |
| GAP#3-rust：handle_query_write_audit_events 裸 prepare 修复（T-1796201799946-e2c41a07） | 已实现 | .workbuddy/memory/2026-12-02.md | closed+completed，读臂 fail-soft 返空，全量 lib 2455P/0F，复评 PASS |
| 维护窗口部署 + T2 附条件收口（test_client_guard 测试侧修复 db12813） | 已实现 | .workbuddy/memory/2026-12-02.md | T2 三次运行红→红→绿后收口全绿；RG2-05 部署附条件同窗达成，两单附条件闭环 |
| ADR-S1 检查点（T-1796109581653-f8252ce8） | 已实现 | .workbuddy/memory/2026-12-02.md | closed+completed（并行会话全链自主关单）；含 G-1..G-5 五项非阻塞缺口登记，需后续单承接 |
| ADR EPIC S2 五卡（治理库 schema→迁移执行→双库语义→回滚窗口→S2 检查点） | 未开发 | .workbuddy/memory/2026-12-02.md | 文档明示「S2 五卡全部 queued」，由并行工作流接续 |
| 旧 runtime 备份目录清理（versions/20261202-…core-backup） | 未开发 | .workbuddy/memory/2026-12-02.md | 挂账后置项，用户明示后面处理（pyd 被占用删不掉） |
| task_steps.target_file 治理修订路径（无 amend RPC） | 未开发 | .workbuddy/memory/2026-12-02.md | 文档标记「新发现产品缺口：创建后无治理修订路径（无 amend RPC）」，仅登记未建单 |
| LoopForge 卡：schema v62 + manual_gate 关口暂停/gate_approve/gate_reject/retry_from + Rust 权威路径 + MCP 工具 245→248（T-1795466678317-5f23dbcc） | 已实现 | .workbuddy/memory/2026-12-03.md | closed+completed，双端 29 例 + 隔离 daemon round-trip 全绿，BLOCKED 回路完整走通 |
| i18n install.py 4 个 cli.messages.install_* key 缺失修复 | 已实现 | .workbuddy/memory/2026-12-03.md | 提交 2852516 双 catalog 各 +4，门禁 13 passed |
| w3_live 家族 E_TEST_CLIENT_ON_PRODUCTION 欠账修复（共享 _w3_harness spawn） | 已实现 | .workbuddy/memory/2026-12-03.md | 提交 c49ffaa：spawn 剥 PYTEST_CURRENT_TEST/CW_TEST_MODE + 隔离根写 data_class=test，纯测试基建无部署影响 |
| 16 文件 guard 欠账批量收口（各自内联 daemon spawn 未对齐 test_client_guard） | 已实现 | .workbuddy/memory/2026-12-03.md | 提交 44d300e，16 文件逐文件 +13 行同口径修复，py_compile 通过、分批验证绿 |
| worktree 认知回归 master + 交接文档 docs/handoff-2026-12-03.md | 已实现 | .workbuddy/memory/2026-12-03.md | 提交 e0cc510（121 行），覆盖状态总览/追溯矩阵/门禁状态/遗留/下一步 |
| LoopForge 遗留登记项（event 20807：F4 Python TOCTOU / F5 多关口重置 / F3 wire 候选口径 /「13 全绿」陈旧断言） | 未开发 | .workbuddy/memory/2026-12-03.md | 仅登记未建单（其中 install.py i18n key 一项已由 2852516 修复） |
| route matrix 单行 ToolRoute 正则失效（cargo fmt 批量格式化致 mirror=0） | 未开发 | .workbuddy/memory/2026-12-03.md | 并行会话 S15 工序遗留（150 个 M 文件），本会话未插手 |
| T-1787203937193-0993d120 治理闭环（legacy workspace binding attestation + contract bootstrap + 三角色 Role Contract） | 已实现 | .workbuddy/memory/adjudicator_verify_0993d120_20260829.md | binding + contract(rev1) + 三角色 role contracts 齐备，lease 零泄漏，下游 verdict.submit 门禁已满足 |
| validate_reviewer_lease_for_adjudication 职责分离门禁 | 已实现 | .workbuddy/memory/adjudicator_verify_0993d120_20260829.md | commit 844a54f 已存在并生效：reviewer lease 必须由独立注册 reviewer 持有（agent/session/instance 三分离） |
| task.cascade_close 聚合节点自动级联收尾卡（T-1787973726845-a85ebacc） | 已实现 | .workbuddy/memory/adjudicator_verify_cascade_20260829.md | 受保护 apply/close（lease fencing 2）→ COMPLETE |
| c14b1e44 子树全量收口 | 已实现 | .workbuddy/memory/adjudicator_verify_cascade_20260829.md | 191/191 节点全部 closed，无残留 review/open/in_progress |
| T-1787969202767-50521f0c 专项任务受保护收尾 | 已实现 | .workbuddy/memory/adjudicator_verify_final_20260829.md | apply→close→COMPLETE，lease 用后释放 |
| R4 verdict normalization 修复落库实证 | 已实现 | .workbuddy/memory/adjudicator_verify_final_20260829.md | normalization_version=verdict-normalization/v1 + rules_hash 均已落库，UNVERIFIED 已消除，overall=pass |
| c14b1e44 190 张后代子任务收口 | 已实现 | .workbuddy/memory/adjudicator_verify_final_20260829.md | 100% COMPLETE（权威递归清点，0 残留） |
| Adjudicator 循环批量受保护收尾 c14b1e44 子任务 | 已实现 | .workbuddy/memory/adjudicator_loop_final_20260829.md | 职责范围内 187/189 收口；修正 gate 判据（required_role=adjudicator + workflow 就绪，不依赖 decision） |
| 2 张残留卡：T-1787322799418-ce4698f0（executor 补步骤）、T-1787323461802-077bee78（Role Contract binding + identity_policy 缺口） | 已实现 | .workbuddy/memory/adjudicator_loop_final_20260829.md | 本文件记录时未关闭；后续同日 verify_final/cascade 报告确认 c14b1e44 全量 closed |
| git push 57eb9ba（--force 重审 + release 修复 + 验证脚本） | 待核验 | .workbuddy/memory/adjudicator_loop_final_20260829.md | 待用户终端执行 push（非交互环境凭据卡住），文档无后续状态 |
| R4 verdict normalization 修复（路径 A：reviewer 工具链回填 normalization/canonicalization 元数据专用列） | 已实现 | .workbuddy/memory/adjudicator_verify_R4_20260829.md | 本文件记录时 420/420 verdict UNVERIFIED fail-closed、修复路径待用户决策；后续 verify_final 确认已落库修复 |
| P0-L：181 张合同 revision 缺 identity_policy 批量修复 | 已实现 | .workbuddy/memory/adjudicator_round_20260829.md | 本文件记录时 181 张 fail-closed、0 可裁决；后续同日 cascade/final 报告显示 c14b1e44 全量 closed，间接佐证已解决 |
| 残留 active reviewer lease（T-1787322794470-a75de064） | 已实现 | .workbuddy/memory/adjudicator_round_20260829.md | R3 复扫确认消失，属瞬时投影现象，非持久卡死 |
| HTTP dedup 失败重试语义（G-2-FIX，commit c8a7425：status 列 in_flight/done/failed + ReArmed） | 已实现 | .workbuddy/memory/MEMORY.md | 文档明示「已修」：失败可真实重试，旧版「失败也缓存」病灶已消除 |
| G-3 lease.status 惰性过期投影（commit b4b3d5e） | 已实现 | .workbuddy/memory/MEMORY.md | 文档明示「已修」：DB active 且过期 → 只读投影 expired |
| Windows 属主 #63+F-OWNER-02 双闭环 | 已实现 | .workbuddy/memory/MEMORY.md | 19 笔提交 closed；生产政策 放行⟺SelfOwned||admin（workspace.rs:1067） |
| CI-DEBT CD-1：CI wheel 无 db/ + 无法装包 → PYTHONPATH 软链注入（8cd5f43） | 已实现 | .workbuddy/memory/MEMORY.md | 文档归入「已交付」 |
| 残留 R1：db/ 三处 from i18n 裸导制成 double-copy | 未开发 | .workbuddy/memory/MEMORY.md | 文档明示「未修」 |
| CI-DEBT CD-2：ruff 0.17 默认集扩张 → pin select + 行级 noqa | 已实现 | .workbuddy/memory/MEMORY.md | 已交付；1521 真实修复项外化待办（未开发） |
| CI-DEBT CD-3：bandit 阻断集 10 Medium + B105×9 误报 nosec 注册 | 已实现 | .workbuddy/memory/MEMORY.md | 已交付 |
| CI-DEBT CD-4（semgrep 133 分级）/CD-5（run 层三类：FK 约束、G10/G20 源门、daemon 硬编码 Windows 路径） | 部分实现 | .workbuddy/memory/MEMORY.md | 文档明示「进行中」 |
| 全栈审查 2026-10-24 门禁整改（6 条复评条件） | 部分实现 | .workbuddy/memory/MEMORY.md | 门禁结论不通过；三类失效模式 M1 恒红/M2 零执行/M3 名实不符；共同根因为门禁脚本零单测 + 豁免无日落机制（KR-C nightly 全红、Gate 1/2 永真等诊断均在此报告内） |
| KR-A：83 findings 迁移收口（79 项 Rust 已 1:1 接管 + 4 项 migrate.py 活命令无 Rust 等价） | 部分实现 | .workbuddy/memory/MEMORY.md | 关闭走第二类过渡声明+冻结基线守卫（何序-2 裁决 6 条件），4 项无 Rust 等价仍开放 |
| 安全缺口：写路径遍历 PoC（db/db_edit.py:113-126 无 workspace 根约束）+ bandit 范围外 75 条（含 B602 HIGH） | 未开发 | .workbuddy/memory/MEMORY.md | 文档标记为 2 项严重缺口，无修复记录 |
| T-1796043628048 会话卡死恢复与关单（gate-holder 接线 r3：lease 恢复链 + 三入口接线） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | closed+completed，复评 pass V-123487792487cf8e89eea457，tester A1-A6 全 PASS |
| T-1796043628048 关单后遗留五项（①接线③ map_err 吞错+ORDER BY id ASC 取首个；③bootstrap_review_bridge.rs:384 直插 lease；④identity_policy_repair 凭证面；⑤部署脚本互斥） | 未开发 | .workbuddy/memory/wt-1130-cognition.md | 文档明示「未建单」遗留（②M 文件归属对账已在 12-01 处置闭环） |
| governance_blocked 卡清点对账 + supersede 双身份接力执行（SUP-cf3f8ece66eb8a70、SUP-c2f060e9a44cd1a4） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | 执行完成，evidence=reconciliation-20261201.json，lease 配对释放 |
| REQ-SUPERSEDE-TERMINAL：supersede 关系感知投影修复（T-1796090376982-888a4f2c） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | closed+completed，复评 PASS，tester AC-1..6 PASS，E_TASK_SUPERSEDED_CLAIM_FORBIDDEN 守卫生产首拦 |
| REQ-GATE-OBS-2A：governance gate 直接用例补齐（T-1796102750284-57abfb81） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | closed+completed，单文件 15 passed，复评 PASS，tester 六条件全满足 |
| REQ-REVISE-IDENTITY-POLICY：contract-revise identity_policy 槽位硬门禁 + legacy 重锚豁免（T-1796102753284-fb28ec7c） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | closed+completed，daemon 拒绝臂 E_CONTRACT_IDENTITY_POLICY_MISSING + CLI 预检，live round-trip 双向实证 |
| 单 C REQ-PYTEST-BASELINE（T-1796112148603） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | 本文件记录 in_progress 0/6（基线 83→实测 46 项稳定红）；后续 12-02 文档确认 closed+completed |
| RG2-03 ledger 补登（单 B step#1-4 五笔提交，cc02869） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | 补登完成，JSON 校验过（225 entries） |
| RG2-05 REQ-IDENTITY-SLOT-PARITY 建单（T-1796143096089-fd12897d） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | 本文件记录 open 待派；后续 12-02 文档确认 closed+completed |
