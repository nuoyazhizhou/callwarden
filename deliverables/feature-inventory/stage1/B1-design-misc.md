# Stage1 提取：B1-design-misc

处理文件数：15

## 已处理文件

- .design/parking-lot.md
- .design/adjudicator-independence-gap/task-map.md
- .design/gate-holder-report/corrections-after-close.md
- .design/gate-holder-report/end-to-end-evidence.md
- .design/gate-holder-report/requirements-brief.md
- .design/o06-tech-debt/task-map.md
- .design/o06-tech-debt/requirements-brief.md
- .design/ws-migrate-bootstrap/evidence-manifest.md
- .design/lease-role-canonical/end-to-end-evidence.md
- .design/lease-role-canonical/requirements-brief.md
- .design/lease-role-canonical/root-cause-investigation.md
- .design/t6-02-card-fix/supersede-evidence.md
- .design/t6-02-card-fix/p01-verification.md
- .design/t6-02-card-fix/task-map.md
- .design/t6-02-card-fix/requirements-brief.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| PL-01 技能包 install.ps1 删除 `$localGates` 包内副本回退死分支 | 已实现 | .design/parking-lot.md | 关闭记录（2026-11-22）：已删除并提交（refactor(skills)） |
| PL-02 test-cw smoke.txt 第 5 项注释修正 + purity 守卫纳入冒烟集 | 已实现 | .design/parking-lot.md | 关闭记录：CL-03 完成，提交 27f13ef，167 例全绿 |
| PL-03 daemon 任务依赖结构化（depends_on 字段 + task_next 拦截抢跑） | 未开发 | .design/parking-lot.md | 未关闭：daemon 治理面能力缺失 |
| PL-04 check_skill_packages.py 接入 CI 门禁汇总 | 未开发 | .design/parking-lot.md | 未关闭：尚未接入 CI job |
| PL-05 技能包自检器语义校验（注入目标目录正确性） | 废弃 | .design/parking-lot.md | 评估后主动放弃：静态标记检查足够，语义校验不做 |
| PL-06 workspace 身份归一化（`\\?\` 前缀、大小写、分隔符规范化） | 未开发 | .design/parking-lot.md | 未关闭（仅定性收敛）；存量身份迁移部分已由 ws-identity 实现（见 .design/ws-migrate-bootstrap/evidence-manifest.md） |
| PL-07 daemon principal 授权面 status/publish 参数域与 grant 键域对齐 | 未开发 | .design/parking-lot.md | 未关闭：仅记录调用矩阵，未改代码 |
| PL-08 test-cw 验收执行 worktree 隔离 | 未开发 | .design/parking-lot.md | 表内未关闭 |
| 跨角色独立性门禁三入口（lease acquire / verdict submit / reviewer holder）+ `E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE` fail-closed | 未开发 | .design/adjudicator-independence-gap/task-map.md | step#0 open/queued（R4 建单阶段，未实施） |
| handle_task_step_resolve lease scope implementer→planner 语义化 | 未开发 | .design/adjudicator-independence-gap/task-map.md | step#1 open/queued |
| 独立性门禁负向/正向/回归测试与证据 | 未开发 | .design/adjudicator-independence-gap/task-map.md | step#2 open/queued |
| review+active lease 投影修复（`review+WAIT` => `review_pending`，只改状态命名不改路由） | 已实现 | .design/gate-holder-report/requirements-brief.md；.design/gate-holder-report/end-to-end-evidence.md | 方案 A 采纳落地，任务 T-1796082531996-faf3cc84 closed/completed；真实 daemon 实测通过 |
| gate-holder 回归锁定（43 项模块回归全绿 + 2 条新增） | 已实现 | .design/gate-holder-report/end-to-end-evidence.md | §AC-2：43/43 通过，新增回归各 3 用例 |
| 持租约直接 task.report 端到端（无需 release 绕行、消除租约空窗） | 已实现 | .design/gate-holder-report/end-to-end-evidence.md | §AC-3 真实 daemon 实测：修前 blocked、修后通过 |
| 裸卡仍 governance_blocked（AC-4 前半，反向不放松） | 已实现 | .design/gate-holder-report/end-to-end-evidence.md | 真实裸卡实测通过 |
| AC-4 后半「他人持租约仍不可写」独立验证 | 待核验 | .design/gate-holder-report/corrections-after-close.md | 文档明确「未独立验证」，实测暴露的变体双行缺陷说明该语义曾有漏洞 |
| 同义角色变体双 active 租约行致 fencing 校验取旧行（原「task.report 未校验 fencing 抢占」表述已作废） | 已实现 | .design/gate-holder-report/corrections-after-close.md；.design/gate-holder-report/end-to-end-evidence.md | corrections-after-close 建议立卡，由 lease-role-canonical 承接实现（E_LEASE_AMBIGUOUS_ACTIVE fail-closed） |
| 租约按角色分槽（executor+reviewer 并存）语义文档化 | 未开发 | .design/gate-holder-report/end-to-end-evidence.md | §7 建议补文档，未见落地 |
| 部署脚本跨进程互斥 | 未开发 | .design/gate-holder-report/end-to-end-evidence.md | §7 既有已知限制，未列入修复 |
| gate-holder 方案 B（新增 `review_in_progress` 投影枚举） | 废弃 | .design/gate-holder-report/requirements-brief.md | §6 方案对比否决：投影状态由 daemon 派生，客户端不可造状态 |
| gate-holder 方案 C（仅改 CLI `_governance_gate` 放行） | 废弃 | .design/gate-holder-report/requirements-brief.md | 否决：客户端硬编码违背投影唯一权威 |
| C-O6-1 target_file 白名单 `+` 分隔符支持 | 已实现 | .design/o06-tech-debt/task-map.md；.design/o06-tech-debt/requirements-brief.md | 验收证据 docs/evidence/o06-acceptance.md step#0 PASS，提交 1a1c2b6（5 个新测试） |
| C-O6-2 applied_pending_close 死锁诱导豁免（规则 6 对 applied+adjudicator） | 已实现 | .design/o06-tech-debt/task-map.md；.design/o06-tech-debt/requirements-brief.md | step#1 PASS，提交 4844632（4 个新测试） |
| C-O6-3 F9：DAEMON_ENV_LOCK 跨模块共享（test-only） | 已实现 | .design/o06-tech-debt/task-map.md；.design/o06-tech-debt/requirements-brief.md | step#2 PASS，提交 c4845e0 |
| C-O6-4 DaemonState::default 指纹 2→1 去重 + :198 注释订正 | 已实现 | .design/o06-tech-debt/task-map.md；.design/o06-tech-debt/requirements-brief.md | step#3 PASS，提交 145d0a9（等价测试 3 个） |
| C-O6-5 wshang_probe 模块整体移除 | 已实现 | .design/o06-tech-debt/task-map.md；.design/o06-tech-debt/requirements-brief.md | step#4 PASS，提交 8dec861（源码/rlib/cdylib 0 命中，基线 143 归因确认） |
| C-O6-6 ac-map.md 冻结名勘误（v2.7） | 已实现 | .design/o06-tech-debt/task-map.md；.design/o06-tech-debt/requirements-brief.md | step#5 PASS，提交 f32ff90 |
| C-O6-7 全量回归收口（2277/0/1，filtered 0，watchdog 0） | 已实现 | .design/o06-tech-debt/task-map.md；.design/o06-tech-debt/requirements-brief.md | step#6 PASS（76.84s，优于基线 209.39s） |
| OPEN-1 指纹算法 O(size)→O(1) 选型 | 未开发 | .design/o06-tech-debt/requirements-brief.md | 明确标 open，留后续独立卡 |
| OPEN-2 契约文档 windows-wsl-daemon-coexistence-contract.md（:357/:350）订正 | 未开发 | .design/o06-tech-debt/requirements-brief.md | 明确标 open，建议后续文档债卡 |
| `cw workspace migrate` 子命令（历史 checkout 身份收敛为仓库级身份；--dry-run/--root/--json/fail-closed/对账表/备份） | 已实现 | .design/ws-migrate-bootstrap/evidence-manifest.md | 提交 dc6d060，AC-1..4 全部有实现证据；daemon 侧 workspace_migration.rs 4 项单测（幂等、dry-run 无副作用、备份） |
| E_LEASE_AMBIGUOUS_ACTIVE fail-closed（同 task 变体集 >1 条 active 即拒绝，覆盖 10+ 取行点） | 部分实现 | .design/lease-role-canonical/end-to-end-evidence.md；.design/lease-role-canonical/requirements-brief.md | 代码+单测完成（R2 整改后 58/273 passed，370 insertions）；真实 daemon 尚未部署包含该改动 |
| 租约五入口（acquire/report/release/extend/adjudicate）行为级测试覆盖 | 已实现 | .design/lease-role-canonical/end-to-end-evidence.md | R1 缺口经 R2 整改补齐（12 条新增测试） |
| 历史 10 组双 active 行数据清理 | 未开发 | .design/lease-role-canonical/end-to-end-evidence.md；.design/lease-role-canonical/requirements-brief.md | 不做清单：需单独授权，未执行 |
| lease 方案 B（ORDER BY fencing_counter DESC 取最新行） | 废弃 | .design/lease-role-canonical/requirements-brief.md；.design/lease-role-canonical/root-cause-investigation.md | 用户拍板方案 A；调查证明不可用于审计追溯 |
| 写库统一归一化 / 唯一索引键改 canonical_claim_role（两个否决方案） | 废弃 | .design/lease-role-canonical/root-cause-investigation.md | 调查证伪：归一化会改写既有身份；SQLite 部分唯一索引不允许 |
| supersede：旧卡 T-1795894872707-25b337dc 作废、新卡 T-1795911337314-9cb49918 承接 | 已实现 | .design/t6-02-card-fix/supersede-evidence.md | 记录执行（2026-11-29），P-01..P-09 多项已关闭 |
| P-01 15.88GB 递增口径核实 | 已实现 | .design/t6-02-card-fix/p01-verification.md | 核验结论：单进程内真实递增，P-01 伪风险已关闭 |
| T6-02 修正卡设计（4 原子 step + 6 条内存护栏 + AC/门禁四件套） | 已实现 | .design/t6-02-card-fix/task-map.md；.design/t6-02-card-fix/requirements-brief.md | 设计已交付并落地建单（新卡已建） |
| T6 泄漏定位实测（S3 PID 树精确采样 + S4 定向过滤跑） | 未开发 | .design/t6-02-card-fix/supersede-evidence.md；.design/t6-02-card-fix/task-map.md | 新卡 T-1795911337314-9cb49918 open / 0-4，step 未开始 |
| T6-02 vs T10-01 同族不同源防误合并判据 | 已实现 | .design/t6-02-card-fix/requirements-brief.md；.design/t6-02-card-fix/task-map.md | 判据已写入工件（requirements-brief §6 / task-map §4），要求 reviewer 遵守 |
| T6 泄漏挂起抓栈定位（procdump/cdb，方案 C） | 未开发 | .design/t6-02-card-fix/requirements-brief.md | 登记 open，另立后续单 |
| （执行/验证记录，无独立功能点） | - | .design/lease-role-canonical/root-cause-investigation.md | 只读根因调查：证实双 active 行由任务名→角色名动态映射的历史切换产生；结论导向 fail-closed 方案（该修复已实现，见 lease-role-canonical 条目） |
