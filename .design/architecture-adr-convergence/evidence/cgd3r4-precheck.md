# CG-D3-R4 Precheck Evidence（precheck 步骤）

- task_id: T-1797186538480-854078f0
- 分支（run worktree）: nuoyazhizhou-cg-d3-r4-enforce-deploy
- 主 checkout: C:/git_work/callwarden（bound workspace 4baea3ff12c2ea5c / workspace_id 36）
- Executor identity: agent_id=copilot-executor-cgd3r4 session_id=45c18b41-4c2a-4bf7-b8a9-eb7b1955644e model_id=5f9e3477-f26a-4c10-bf8c-d9d32e949b46/xing4.1-preview role=executor
- lease: L-3eda442e69d44301（fencing_counter=1，claim 前已持有）
- 日期: 2026-12-13

## 1. 分支与提交 SHA 核验（PASS）

| 项 | 期望值 | 实测 | 结论 |
|---|---|---|---|
| R2 分支 | nuoyazhizhou-cg-d3-r2-guard-mode-receipt @ 65d1bfc5 | 65d1bfc5（链 289dfa92→e3c79920→65d1bfc5） | PASS |
| R3 分支 | nuoyazhizhou-cg-d3-r3-pause-refresh @ eccd6023 | eccd6023（链 289dfa92→35f2529d→9b051f96→eccd6023） | PASS |
| master | 58787776 | 58787776，merge-base(R2,master)=merge-base(R3,master)=289dfa92 | PASS |

## 2. 主 checkout 状态（PASS）

- `git status --porcelain` 空（tracked 干净，无未跟踪构建输入）。
- 当前分支 master，HEAD 58787776d34265fb81333b39b6381c5e9979336e。
- 无 daemon.json 文件（不存在路径，未触碰）。

## 3. 文件不相交性（PASS，replan §5）

- R2 改动面: rust_ext/src/daemon/metrics_handlers.rs + scripts/cli_reference.md + evidence/cgd3r2-*.md
- R3 改动面: install.py + AGENTS.md + docs/agent-lessons.md + tests/test_install_hooks_unified.py + evidence/cgd3r3-*.md
- 交集为空（两分支共同祖先 289dfa92 之上无同名文件改动）→ 顺序合入 master 无冲突预期。

## 4. 部署脚本门禁与回滚路径（PASS）

- scripts/refresh_shared_runtime.ps1 存在（66464 字节）。
- 构建门禁: Get-WorkTreeDirtyStatus —— tracked 改动 + 构建输入目录内未跟踪文件计 blocking；blocking>0 且无豁免即 throw DIRTY_WORKTREE（阻断构建）。豁免需 -AllowDirtyWorkTree -DirtyWorkTreeReason '<原因>'（可追溯）。
- 回滚路径: 脚本内置 runtime/current 替换失败回滚语义（失败/异常进入 catch 触发回滚；ADR-S3 事故后加固）。

## 5. enforce 语义与回执字段（PASS，R2 已交付）

- 环境变量: CW_LEGACY_WRITE_GUARD（daemon 进程级）。
- 取值口径: off / observe / enforce；未设置或未知值缺省 observe（与 legacy_write_guard::current_mode() 同口径）。
- 回执字段: query.status.legacy_write_guard = {mode, telemetry_path}（R2 分支 metrics_handlers.rs:129-150，line 1221 挂载）。
- 负向验证口径（verify 步骤用）: enforce 下 cw refresh --all 返回 legacy_write_blocked（错误形态按 tests/test_install_hooks_unified.py hook 测试口径）；telemetry 文件仅新增 deny 事件。

## 6. 旧库部署前基线（verify 步骤对照用）

- 真实旧库路径: C:/Users/wanpi/.callwarden/callwarden.db（主 checkout 内 callwarden.db 为 0 字节占位，非目标库）
- size: 1712381952
- mtime: 2026-12-11T23:48:01.4864892-08:00
- SHA-256: 8069AF98D2CC1F4D929FF6893E790BFD5F2A8E5DC013A5AB8CD0F87D3A3E6E0A

## 7. assignment.create 阻塞根因（§14.9 整改后定性：daemon 路由缺陷，非绑定缺失）

- 现象（原文）: `cw assignment create --task-id T-1797186538480-854078f0 --role executor ...` → E_TASK_WORKSPACE_UNBOUND: task=T-1797186538480-854078f0 未绑定不可变 workspace（task_workspace_bindings 缺失），拒绝操作。`cw task next` 同样 → E_IDENTITY_UNREGISTERED（注册依赖 assignment.create 前置）。
- Planner §14.9 裁定: workspace 注册表 id 36 与任务库 id 1 为同一工作区两面，绑定 (1, 4baea3ff12c2ea5c) 有效，无需 supersede。
- 直读治理库证据（只读）: governance.db（daemon.json task_db_path）task_workspace_bindings 存在 R4v4 行（workspace_id=1, binding=tb-T-1797186538480-854078f0-4baea3ff12c2ea5c, capture=wc-4baea3ff12c2ea5c-2243054392）；tasks 行 status=in_progress。
- 根因（代码级定位，worktree master 源码）: admin.assignment_create 路由经 `open_codegraph_db_write`（snapshot_state.rs:4903）→ `resolve_codegraph_db_path` 模板缺省落主机级单库 `~/.callwarden/callwarden.db`（即旧库本体）；`handle_assignment_create`（admin_handlers.rs:736）在该连接上调用 `task_bound_workspace_id` 查 task_workspace_bindings——但任务表权威库是 governance.db。旧库 callwarden.db 的 task_workspace_bindings 表存在（2175 行，历史遗留）且无 R4v4 行 → 精确命中 E_TASK_WORKSPACE_UNBOUND fail-closed。
- 双库对照: R4v4 绑定仅存在于 governance.db；callwarden.db 无该行 → 读错库即报错，与现象完全吻合。
- 定性: daemon 缺陷（admin 任务写路由把任务表解析到 codegraph/旧库而非 task_db_path=governance.db），非治理绑定缺失。按 Planner §14.9 指令回传原文与根因，交 daemon 缺陷升级，Executor 不自改 daemon 代码。
- 影响半径: 本任务 4 步 claim/report 闭环被阻断；precheck 1-6 项已完成并留痕（本节为整改留痕）。
- lease: L-ecce852ffdb72a0a（fencing_counter=2）持有中，等待升级期间不释放、不 claim 其他任务。
