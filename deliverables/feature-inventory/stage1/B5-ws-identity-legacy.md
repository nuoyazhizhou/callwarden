# Stage1 提取：B5-ws-identity-legacy

处理文件数：19

## 已处理文件

- .design/ws-identity/task-map.md
- .design/ws-identity/requirements-brief.md
- .design/ws-identity/ac-map.md
- .design/ws-identity/contracts.md
- .design/ws-identity/symbol-anchor.md
- .design/ws-identity/flowchart.md
- .design/ws-identity/mindmap.md
- .design/ws-identity/evidence/AC-01.md
- .design/ws-identity/evidence/AC-02.md
- .design/ws-identity/evidence/AC-03.md
- .design/ws-identity/evidence/AC-04.md
- .design/ws-identity/evidence/AC-05.md
- .design/legacy-drift-production-fix/task-map.md
- .design/legacy-drift-production-fix/requirements-brief.md
- .design/legacy-drift-production-fix/ac-map.md
- .design/legacy-drift-production-fix/contracts.md
- .design/legacy-drift-production-fix/gate-card.md
- .design/legacy-drift-production-fix/end-to-end-evidence.md
- .design/legacy-drift-production-fix/evidence/closure-evidence.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| 仓库级 workspace 身份派生（三级：remote 归一优先 → 主仓 root 兜底 → 自身路径 fail-open；Python/Rust 双侧同语义） | 已实现 | .design/ws-identity/task-map.md（C-01/C-03）；.design/ws-identity/requirements-brief.md（REQ-01） | AC-03 PASS（Python 28 passed + Rust 16 passed）；AC-01 端到端 7 passed |
| remote URL 归一化（https/ssh 形式、`.git` 后缀、大小写、尾斜杠、剥离嵌入凭据且不进身份键/日志） | 已实现 | .design/ws-identity/contracts.md（C-01）；.design/ws-identity/requirements-brief.md（REQ-01、NFR 安全行） | AC-03：`test_normalize_remote_url_matrix`、`test_normalize_remote_url_strips_credentials`、Python `test_credentials_stripped` 等全绿 |
| worktree 主仓识别与注册链路对齐（`.git` 指针文件解析主仓 root，register/reconciliation/授权面按新身份工作） | 已实现 | .design/ws-identity/requirements-brief.md（REQ-02） | AC-01 PASS：主仓 + 2 worktree 三客户端注册收敛同一 instance_id |
| workspace.register 消费 git_remote_url/git_main_root 新入参（daemon 侧权威计算，旧客户端缺省字段兼容回退） | 已实现 | .design/ws-identity/contracts.md（C-02） | AC-01 PASS（含旧客户端回退、重复注册幂等用例） |
| Python derive_workspace_instance_id 三级派生同语义 + _workspace_snapshot_metadata 增 git_main_root | 已实现 | .design/ws-identity/contracts.md（C-03） | AC-03 PASS：Python 矩阵含 tier1/2/3 跨语言锚固定向量 |
| 存量 workspace 一次性迁移（同 repo 多 workspace 行合并为一条 active；任务/证据/lease/grants/role_runtime_provenance rewire 不合并任务；旧 id 追加 capture 重定向；append-only 三表保护；备份/幂等/dry-run） | 已实现（task-DB 侧） | .design/ws-identity/contracts.md（C-04）；.design/ws-identity/ac-map.md（AC-04） | AC-04 PASS：cargo `workspace_migration` 4 passed（合并/幂等/dry-run/不同 remote 隔离）；registry 侧合并不在 migrate 内，靠下次自然 register 收敛（随 C-09 端到端验证） |
| workspace.migrate RPC 薄壳 + dispatch 路由接线（service/本地放行、mTLS agent fail-closed、参数校验） | 已实现 | .design/ws-identity/contracts.md（C-05/C-06） | AC-04：`migrate_handler_tests` 6 passed（agent/human 拒绝、service 放行、缺 root_path → invalid_params、dispatch 路由、dry-run 无写入） |
| cw workspace migrate CLI 子命令（--dry-run、daemon 不可用 fail-closed 禁止本地直连写库） | 已实现 | .design/ws-identity/contracts.md（C-07） | AC-04 绑定卡片；dry-run/daemon 停止用例列入测试要点 |
| grants 迁移同 principal 多角色冲突保最高权限（owner > governance > agent > readonly，冲突明细入报告） | 已实现 | .design/ws-identity/requirements-brief.md（A-03） | AC-04：grant 冲突 `principal=pr_x keep=owner drop=agent` 断言通过 |
| PL-06 `\\?\` 重复注册行清理（并入迁移） | 已实现 | .design/ws-identity/requirements-brief.md（REQ-03） | AC-04：`pl06_cleaned=1`，同组 `\\?\` 变体行自然合并 |
| 归一化矩阵单测（Python 28 用例 + Rust 16 用例，跨语言锚固定输入向量三 tier） | 已实现 | .design/ws-identity/contracts.md（C-08） | AC-03 PASS：28 passed + 16 passed；锚 `b85559eb88383d60`/`a7ebc654ca6a7d8b`/`3bde7a047470a6ef` 双侧一致 |
| 三 worktree 端到端验收（同 remote clone 收敛、跨 worktree 任务可见、lease 互斥、非 git fail-open 注册） | 已实现 | .design/ws-identity/contracts.md（C-09，REQ-05 should） | AC-01/AC-02 均 PASS：`tests/test_worktree_identity_e2e.py` 7 passed；回归 35 passed |
| fail-open 回退（非 git 目录/悬空 worktree 注册成功，回退自身路径哈希 + warning 日志可见） | 已实现 | .design/ws-identity/evidence/AC-05.md | PASS：单测覆盖三类场景，`register_workspace_preferred` 显式 eprintln! warning |
| 跨 worktree 任务库/REQ 双向追溯/ac-map/验收证据/lease 全仓共享 | 已实现 | .design/ws-identity/mindmap.md；.design/ws-identity/requirements-brief.md | AC-02 PASS：跨 worktree 任务可见 + lease 互斥（单 winner，loser E_LEASE_ACTIVE_EXISTS/E_LEASE_HOLDER_MISMATCH） |
| R5 审查整改（task_workspace_bindings 迁移改写修复、模块文档口径修正、MigrationReport 增 total_groups、权限矩阵补 human/service 用例与 pub(crate) 收窄） | 已实现 | .design/ws-identity/task-map.md（R5 段） | 文档明确「全部已修复并转 review」；AC-04 记录修复后复跑通过（blocker 单 T-1795339793129-9c9d0788） |
| 生产库存量迁移实际执行与真实对账报告留存 | 未开发 | .design/ws-identity/evidence/AC-04.md（范围说明） | 「生产库真实对账报告需在首次执行 cw workspace migrate 时留存」，文档内无执行记录 |
| test-cw 验收执行的 worktree 隔离（PL-08，本轮不做） | 未开发 | .design/ws-identity/requirements-brief.md（停车场动作） | 归属 test-cw 验收隔离；关闭条件为 test-cw 强制在干净 worktree/独立分支执行验收 |
| GAP#1 cli/journal.py sqlite3 纯净度收口（持久层搬出 cli/ 新模块 journal_store.py，cli 薄壳转发，门禁「只减不加」不破坏，journal 行为/并发零回归） | 已实现 | .design/legacy-drift-production-fix/evidence/closure-evidence.md（§2/§4）；.design/legacy-drift-production-fix/end-to-end-evidence.md（step#0） | step#0 14192a7；check_client_purity rc=0（0 违例）；test_check_client_purity_script_exit_zero 转绿；test_cli_journal 10 passed |
| GAP#2 query_write_audit_events python facade（tools_task.py）+ gen_route_matrix.py 登记 + tool_migration_matrix.json 重生成 | 已实现 | .design/legacy-drift-production-fix/evidence/closure-evidence.md（§2/§3/§4）；.design/legacy-drift-production-fix/contracts.md（C1-S1） | step#1 8e0b70a/06e7b39；verify_route_matrix rc=0，names(T)==names(M)==mirror=245 三向一致；4 测转绿；--emit-json 幂等成立 |
| RP-08 N+1 全局收口（工具数 244→245，inventory/docs/CI 机械件同步） | 已实现 | .design/legacy-drift-production-fix/end-to-end-evidence.md（step#1）；.design/legacy-drift-production-fix/evidence/closure-evidence.md（§6） | 主理人裁决方案 A 授权扩展；收口套件 57 passed 含相关门禁测试 |
| GAP#3 i18n 回潮 t() 化 + 双 catalog 补 key（mcp.messages.daemon_spawn_not_ready_no_alive_daemon，21→22）+ 撤豁免 #7 | 已实现 | .design/legacy-drift-production-fix/evidence/closure-evidence.md（§2/§5） | step#2 6228b37；9/9 绿；exemptions.md 无 #7；baseline_exempt collect-only 6 项与清单集合相等 |
| GAP#3（rust 域）fresh 库 query_write_audit_events 返回 internal_error（no such table: write_audit_events）的修复 | 未开发（红已解释，绑后续单） | .design/legacy-drift-production-fix/evidence/closure-evidence.md（§2）；.design/legacy-drift-production-fix/end-to-end-evidence.md | 主理人裁决保持红不修（envelope rust_ext 零改动）；已登记 failure-ledger.md；修复候选：① prepare 失败返空数组 ② 注册时 ensure_write_governance_tables；rust 修复单待建 |
| journal 改走 daemon RPC 写（方案 b，journal.db 由 daemon 权威持有，ADR-002 单轨终态） | 未开发（parking lot） | .design/legacy-drift-production-fix/gate-card.md（方案对比/范围冻结）；.design/legacy-drift-production-fix/requirements-brief.md（assumption-01） | 正确终态但超最小修复范围，留 parking lot 由主理人裁决是否另立单 |
| （执行/验证记录，无独立功能点） | - | .design/ws-identity/symbol-anchor.md | R2 符号锚定记录：10 个设计元素锚定与「remote 由 provenance 反转为身份主键」决策记录，功能点已并入上表 |
| （执行/验证记录，无独立功能点） | - | .design/ws-identity/flowchart.md | 端到端数据流图（含 X1 fail-open/迁移/并发注册异常分支），功能点已并入上表 |
| （执行/验证记录，无独立功能点） | - | .design/ws-identity/mindmap.md | 领域概念图（身份派生/消费方/存量迁移/一致性约束），功能点已并入上表 |
| （执行/验证记录，无独立功能点） | - | .design/ws-identity/evidence/AC-01.md | AC-01 验证记录：三 worktree 注册同一 instance_id，7 passed，PASS |
| （执行/验证记录，无独立功能点） | - | .design/ws-identity/evidence/AC-02.md | AC-02 验证记录：跨 worktree 任务可见 + lease 互斥，7 passed，PASS |
| （执行/验证记录，无独立功能点） | - | .design/ws-identity/evidence/AC-03.md | AC-03 验证记录：归一化矩阵单测 Python 28 + Rust 16 全绿，PASS |
| （执行/验证记录，无独立功能点） | - | .design/ws-identity/evidence/AC-04.md | AC-04 验证记录：迁移 rewire/幂等/dry-run/备份 + R5 修复复跑，PASS（task-DB 侧） |
| （执行/验证记录，无独立功能点） | - | .design/ws-identity/evidence/AC-05.md | AC-05 验证记录：fail-open 三类场景单测 + warning 日志，PASS |
| （执行/验证记录，无独立功能点） | - | .design/legacy-drift-production-fix/task-map.md | 任务派工映射（T-1796187953825-70595ac9，4 steps 串行），功能点已并入上表 |
| （执行/验证记录，无独立功能点） | - | .design/legacy-drift-production-fix/requirements-brief.md | 三项 GAP 缺陷溯源与方案取舍（a/b/b'），功能点已并入上表 |
| （执行/验证记录，无独立功能点） | - | .design/legacy-drift-production-fix/ac-map.md | AC-1..AC-5 判据定义，验证结论见 closure-evidence |
| （执行/验证记录，无独立功能点） | - | .design/legacy-drift-production-fix/contracts.md | C1-S0..S3 契约卡片，功能点已并入上表 |
| （执行/验证记录，无独立功能点） | - | .design/legacy-drift-production-fix/gate-card.md | 门禁四件套（方案对比/否决理由/异常矩阵/未决项），功能点已并入上表 |
| （执行/验证记录，无独立功能点） | - | .design/legacy-drift-production-fix/end-to-end-evidence.md | 端到端链路记录：GAP 溯源→建单→4 step 收口，GAP 孤儿化防线闭环 |
| （执行/验证记录，无独立功能点） | - | .design/legacy-drift-production-fix/evidence/closure-evidence.md | 收口证据：AC-1..AC-5 全 ✓，双 gate rc=0，57 passed，豁免一致性 6==6 |
