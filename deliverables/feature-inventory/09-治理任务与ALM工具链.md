# 09-治理任务与ALM工具链

> 来源批次：G2-wb-mem-1011（2026-11 月行）、G2-wb-mem-rest（adjudicator_*/wt-1130/2026-12/MEMORY.md 行）。
> 范围：ALM 技能链建设（requirements-cw / test-cw / skillpkg-guard / callwarden-alm / cw-alm 独立仓）、治理修复与 preq 批次、adjudicator 收尾批次、wt-1130 认知会话治理收尾、12 月收口与部署、MEMORY.md 汇总登记。TP 验收卡/CI 权威终验/发布 → [08-专项战役与发布.md](08-专项战役与发布.md)；daemon A3 缺陷修复、Windows 属主、CD-3、安全 PoC → [07-安全与专项修复.md](07-安全与专项修复.md)；daemon 基础面 → [04-daemon与运行时.md](04-daemon与运行时.md)。

## 状态统计

| 状态 | 数量 |
|---|---|
| 已实现 | 75 |
| 部分实现 | 8 |
| 未开发 | 13 |
| 废弃 | 0 |
| 待核验 | 3 |

## 9.1 ALM 技能链建设（11-22~11-24）

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| requirements-cw 设计评审 + DESIGN.md v2.5 分发包实现（skills/requirements-cw/，1054 行） | 已实现 | .workbuddy/memory/2026-11-22.md | 已落地 |
| ALM 覆盖度审计 + 路线 A ①②③（_shared/cw-gates.md 单一门禁源、code-review-cw REQ 接入、skills/README.md） | 已实现 | .workbuddy/memory/2026-11-22.md | 完成 |
| g0 去重 + ALM 收口入库 | 已实现 | .workbuddy/memory/2026-11-22.md | 9711442、91b4729 |
| test-cw 立项（DESIGN v0.1→v0.4）+ 试跑（backlog-46）+ 实现落地 | 已实现 | .workbuddy/memory/2026-11-22.md | 1a9e2f7 |
| skillpkg-guard 端到首跑（check_skill_packages.py 272 行 + 18 测试） | 已实现 | .workbuddy/memory/2026-11-22.md | R0→R5 |
| verdict.submit 六项必填入 cw-gates.md §G2.1 | 已实现 | .workbuddy/memory/2026-11-22.md | 完成 |
| 冒烟集 r2（6 项 167 例） | 已实现 | .workbuddy/memory/2026-11-22.md | 完成 |
| ALM 三件套装到 WorkBuddy 用户级（install_skill_to_workbuddy.py） | 已实现 | .workbuddy/memory/2026-11-22.md | d1df8dd |
| PL-06/PL-07 断言、PL-01/PL-02 关闭 | 已实现 | .workbuddy/memory/2026-11-22.md | 5469d90 |
| callwarden-alm 专家团建成并注册（6 成员） | 已实现 | .workbuddy/memory/2026-11-24.md | 已实现 |
| 老专家降级标注（code-review-cw v1.0.3 legacy） | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| 团 BLOCKED 回路五要素补全 | 部分实现 | .workbuddy/memory/2026-11-24.md | 文本层闭合，行为级未验证 |
| 团 tester 补「环境与身份双重隔离」 | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| test-cw 补工作区隔离条款（PL-08 收口） | 部分实现 | .workbuddy/memory/2026-11-24.md | 1e10cc7；规范层闭合，行为级未验证 |
| ALM 交付层抽出为独立仓 C:\git_work\cw-alm | 已实现 | .workbuddy/memory/2026-11-24.md | 1fbcd9b 删除 21 文件；b656bc7/a4ff41c 迁入 |
| executor worker run-7f55（3 步完成进 review） | 已实现 | .workbuddy/memory/2026-11-24.md | 执行记录 |
| 三个专家仓 git 化 + 推送 GitHub | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| novel-architect 升级为标准 WorkBuddy team 专家包 | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| 三仓 CI 全部绿 | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| cw-alm AGENTS.md 注入段收敛 | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| novel-architect 注册表防护与 settings 自愈 | 已实现 | .workbuddy/memory/2026-11-24.md | bbfb8f5 |
| durable session log + admission barrier | 已实现 | .workbuddy/memory/2026-11-24.md | b2000c0 + 6e574d9 |

## 9.2 治理修复与 preq 批次（11-25~11-30）

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| FTS5 session 搜索闭合（中文子串 LIKE 分流、文档+契约测试、幂等迁移） | 部分实现 | .workbuddy/memory/2026-11-25.md | 73461df/ec08583/1782b51；任务 review 中 |
| 前序 FTS5 任务 P3 搜索 RPC 未接线 / P2 schema 版本号未 bump | 未开发 | .workbuddy/memory/2026-11-25.md | P3 待 planner 建单；P2 待设计裁定（待核验） |
| pytest 基线修复第二轮部分推进 | 部分实现 | .workbuddy/memory/2026-11-25.md | cbe13e5、3fc3687；i18n key 缺陷与 install --check 超时未闭环（次日修复） |
| i18n key 补齐（11 个 cli_journal_* key）+ install --check 超时修复（find_spec） | 已实现 | .workbuddy/memory/2026-11-26.md | d096e8f，验证通过 |
| daemon 部署（refresh_shared_runtime.ps1 从干净 worktree 构建） | 已实现 | .workbuddy/memory/2026-11-26.md | 完成 |
| preq T4（claim 错误域）：claim.rs +146/-21，cargo test claim 57 passed | 部分实现 | .workbuddy/memory/2026-11-27.md | 代码完成，未 commit/lease/report（daemon 不可用） |
| preq T3 僵尸 lease 判定 | 部分实现 | .workbuddy/memory/2026-11-27.md | 恢复路径未执行 |
| preq T2 双实现 O-1 未裁决（40a21d4 vs b950e36） | 待核验 | .workbuddy/memory/2026-11-27.md | 待裁决 |
| D3 自愈守卫（属另一功能线） | 已实现 | .workbuddy/memory/2026-11-27.md | 0d6fa32 |
| preq T5 capability 接线 / T6 集成测试 | 未开发 | .workbuddy/memory/2026-11-27.md | 待推进 |
| preq 批次 1 七单全部 closed、放行判据满足 | 已实现 | .workbuddy/memory/2026-11-28.md | 收口 |
| T8 立单（work_next 派工过滤，provider 推荐排序 deferred） | 未开发 | .workbuddy/memory/2026-11-28.md | blocked-by T11 |
| T10 立单（tester 三项复跑） | 未开发 | .workbuddy/memory/2026-11-28.md | 仅立单 |
| T11 立单（executor test-only 三项补强） | 未开发 | .workbuddy/memory/2026-11-28.md | 仅立单 |
| T9 契约附录（.design/preq/contracts-appendix.md） | 已实现 | .workbuddy/memory/2026-11-28.md | 完成 |
| 批次 1 治理工件入库（30 文件/3685 行） | 已实现 | .workbuddy/memory/2026-11-28.md | 82dc608 |
| （执行/验证记录，无独立功能点） | - | .workbuddy/memory/2026-11-28.md | tester 污染处置（自主换 worktree） |
| T10-01 snapshot_state 内存爆炸修复（流式哈希） | 已实现 | .workbuddy/memory/2026-11-29.md | a592e29，closed/completed |
| T6-02 独立泄漏病灶修复（supersede 旧卡，实测 900s 未复现） | 已实现 | .workbuddy/memory/2026-11-29.md | closed/completed |
| cw-alm 专家包短任务模式固化 | 已实现 | .workbuddy/memory/2026-11-29.md | 6ef38cb |
| T8-R-01 preq work_next 派工过滤 | 已实现 | .workbuddy/memory/2026-11-29.md | 8de0e80，closed/completed |
| submit_verdict fix 卡 | 已实现 | .workbuddy/memory/2026-11-29.md | 9a2d8fe，closed/completed |
| G-2/G-3 audit 卡（G-2 定性推翻、G-3 成立） | 已实现 | .workbuddy/memory/2026-11-29.md | 3236f56，closed/completed |
| G-2-FIX http_dedup 加 status 列（cargo test 2259 passed） | 已实现 | .workbuddy/memory/2026-11-29.md | c8a7425，closed/completed |
| G-3-FIX handle_lease_status 惰性过期投影 | 已实现 | .workbuddy/memory/2026-11-29.md | b4b3d5e，closed/completed |
| daemon 部署刷新 + 活体验证 PASS | 已实现 | .workbuddy/memory/2026-11-29.md | 完成 |
| 系统性发现：租约表从不清理过期行（510 笔过期 active） | 未开发 | .workbuddy/memory/2026-11-29.md | 登记遗留项 A3 |
| daemon 独立计算文件哈希缺失（evidence_hash 只是 caller-asserted） | 待核验 | .workbuddy/memory/2026-11-29.md | 缺口，未核实修复 |
| cw-alm mount.py「文件在但界面看不到」修复：per-uid 安装清单 experts.json | 已实现 | .workbuddy/memory/2026-11-30.md | 0778b2a，111 tests passed |
| 全 host 检查 + 重灌（23 落点全 OK） | 已实现 | .workbuddy/memory/2026-11-30.md | 完成 |
| gitignore 收尾 | 已实现 | .workbuddy/memory/2026-11-30.md | 900d582 |

## 9.3 收尾批次与汇总登记（08-29 adjudicator / wt-1130 / 12 月 / MEMORY.md）

### 9.3.1 adjudicator 收尾批次（08-29）

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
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

### 9.3.2 wt-1130 认知会话治理收尾

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| T-1796043628048 会话卡死恢复与关单（gate-holder 接线 r3：lease 恢复链 + 三入口接线） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | closed+completed，复评 pass V-123487792487cf8e89eea457，tester A1-A6 全 PASS |
| T-1796043628048 关单后遗留五项（①接线③ map_err 吞错+ORDER BY id ASC 取首个；③bootstrap_review_bridge.rs:384 直插 lease；④identity_policy_repair 凭证面；⑤部署脚本互斥） | 未开发 | .workbuddy/memory/wt-1130-cognition.md | 文档明示「未建单」遗留（②M 文件归属对账已在 12-01 处置闭环） |
| governance_blocked 卡清点对账 + supersede 双身份接力执行（SUP-cf3f8ece66eb8a70、SUP-c2f060e9a44cd1a4） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | 执行完成，evidence=reconciliation-20261201.json，lease 配对释放 |
| REQ-SUPERSEDE-TERMINAL：supersede 关系感知投影修复（T-1796090376982-888a4f2c） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | closed+completed，复评 PASS，tester AC-1..6 PASS，E_TASK_SUPERSEDED_CLAIM_FORBIDDEN 守卫生产首拦 |
| REQ-GATE-OBS-2A：governance gate 直接用例补齐（T-1796102750284-57abfb81） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | closed+completed，单文件 15 passed，复评 PASS，tester 六条件全满足 |
| REQ-REVISE-IDENTITY-POLICY：contract-revise identity_policy 槽位硬门禁 + legacy 重锚豁免（T-1796102753284-fb28ec7c） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | closed+completed，daemon 拒绝臂 E_CONTRACT_IDENTITY_POLICY_MISSING + CLI 预检，live round-trip 双向实证 |
| 单 C REQ-PYTEST-BASELINE（T-1796112148603） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | 本文件记录 in_progress 0/6（基线 83→实测 46 项稳定红）；后续 12-02 文档确认 closed+completed |
| RG2-03 ledger 补登（单 B step#1-4 五笔提交，cc02869） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | 补登完成，JSON 校验过（225 entries） |
| RG2-05 REQ-IDENTITY-SLOT-PARITY 建单（T-1796143096089-fd12897d） | 已实现 | .workbuddy/memory/wt-1130-cognition.md | 本文件记录 open 待派；后续 12-02 文档确认 closed+completed |

### 9.3.3 12 月收口与部署（12-01~12-03）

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

### 9.3.4 MEMORY.md 汇总登记（与 07/08 已收行的去重后剩余）

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| CI-DEBT CD-1：CI wheel 无 db/ + 无法装包 → PYTHONPATH 软链注入（8cd5f43） | 已实现 | .workbuddy/memory/MEMORY.md | 文档归入「已交付」 |
| 残留 R1：db/ 三处 from i18n 裸导制成 double-copy | 未开发 | .workbuddy/memory/MEMORY.md | 文档明示「未修」 |
| CI-DEBT CD-2：ruff 0.17 默认集扩张 → pin select + 行级 noqa | 已实现 | .workbuddy/memory/MEMORY.md | 已交付；1521 真实修复项外化待办（未开发） |
| CI-DEBT CD-4（semgrep 133 分级）/CD-5（run 层三类：FK 约束、G10/G20 源门、daemon 硬编码 Windows 路径） | 部分实现 | .workbuddy/memory/MEMORY.md | 文档明示「进行中」 |

## 9.4 交叉引用

- daemon A3 缺陷修复（check_role_independence SQL 空 instance 假阳性）→ [07-安全与专项修复.md](07-安全与专项修复.md) §7.8。
- Windows 属主 #63+F-OWNER-02 双闭环（MEMORY.md 行）→ [07-安全与专项修复.md](07-安全与专项修复.md) §7.4；CD-3 bandit → 07 §7.5；安全 PoC 缺口 → 07 §7.5。
- HTTP dedup 失败重试（G-2-FIX）与 lease.status 惰性过期投影（G-3）与本模块 9.2 的 G-2-FIX/G-3-FIX 为同事件，本模块不重复收录。
- CI-DEBT 战役整体（CI 权威终验、CI-DEBT 修复批次）→ [08-专项战役与发布.md](08-专项战役与发布.md) §8.8；全栈审查 21 类、KR-A/KR-B/KR-C 修复与全栈审查门禁整改 → 08 §8.9（本模块 9.3.4 不重复收录）。

## 9.5 主要发现

1. ALM 技能链是 11 月的主线建设：requirements-cw（DESIGN v2.5，1054 行）→ test-cw（立项到落地 1a9e2f7）→ skillpkg-guard（272 行 + 18 测试）→ callwarden-alm 专家团（6 成员）→ cw-alm 独立仓（三仓 git 化 + CI 全绿），链条完整且大多带 commit 证据。
2. ALM 层仍有两处「文本层闭合、行为级未验证」的部分实现：团 BLOCKED 回路五要素与 test-cw PL-08 工作区隔离条款，均缺行为级验证。
3. preq 批次（11-27~11-29）呈现「批次 1 七单收口、后续批次仅立单」的形态：T8/T10/T11 立单后部分由 T10-01/T8-R-01 等修复卡承接闭环，但 T5/T6 等仍标记未开发。
4. 治理面系统性缺口集中在租约与证据：租约表从不清理过期行（510 笔过期 active，遗留项 A3 未开发）、evidence_hash 只是 caller-asserted（daemon 不独立计算哈希，待核验）。
5. adjudicator 收尾批次（08-29）以 5 份 verify/loop 报告完成 c14b1e44 子树 191/191 全量收口，含 P0-L 181 张合同 identity_policy 批量修复与 R4 verdict normalization 落库；唯一待核验项是 git push 57eb9ba（凭据卡住，无后续状态）。
6. 12 月收口批次（12-01~12-03）治理任务闭环密度高（LoopForge schema v62、GAP 收口单、REQ-PYTEST-BASELINE 654 文件全量收口），但同期登记了 5 项未建单遗留（S2 五卡全 queued、target_file 无 amend RPC、LoopForge F3/F4/F5 遗留、route matrix mirror=0、旧 runtime 备份清理），是治理债的主要存量。
7. wt-1130 认知会话显示治理产品在真实故障中完成自证：会话卡死恢复（gate-holder 接线 r3）、supersede 关系感知投影修复、identity_policy 槽位硬门禁均 closed+completed 且带 tester 六条件证据，但关单后仍有五项「未建单」遗留。
