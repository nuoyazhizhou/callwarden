# CG-D3 前置缺口收口 — Precheck（fail-closed 只读核对）

- 任务：`T-1796787491999-45783a50`（M2-TC + M2-API + M3）
- 日期：2026-12-09
- 结论：**PASS**（无阻断，按 M2-TC → M2-API → 部署 → M3 顺序执行）

## 1. 范围与红线

本卡只做三件事：(1) toolchain 迁移独立库并切 `toolchain_db_path`；(2) `query.status`
增加任务库/toolchain 库路径观测字段；(3) 观察期起算条件复核与起算记录。

红线（继承 EPIC 红线 + 本卡 scope）：

- 不删除任何库/数据行（toolchain 迁移只复制，旧库 callwarden.db 字节级不动）
- 不改 `graph_db_path`（`codegraph_db_path_template`）/ `audit_db_path` / `data_root` /
  `registry_db_path` / `task_db_path`（task_db_path 已在 G-D1P-GOV-1-M2 切到
  governance.db，本卡不动）
- 本卡**允许**改 `toolchain_db_path`（即 M2-TC 缺口本身）
- 不执行 `cw refresh --all`；不触碰 EPIC `T-1796108999469-6b442af4`、CG-D1、CG-D2
- 不吸收 3 个无关 untracked `deliverables/software-company/*.md`

## 2. 事实核对

### 2.1 toolchain 现状（M2-TC 依据）

- `~/.callwarden/toolchain.db` **不存在**；toolchain 4 表目前寄生在 legacy
  `callwarden.db`（`toolchain_db_path` 历史默认值 = `default_authority_task_db_path()`，
  config.rs L99-104）。
- 实测行数：`toolchains=1`（唯一行 `s2-probe-gcc`，S2 batch2 验证用探针 fixture，
  fingerprint `fp-s2-probe`）、`workspace_toolchains=0`、`workspace_build_contexts=0`、
  `resolved_edges=0`（与 CG-B2 precheck 2026-12-08 记录一致）。
- `ToolchainStore::open`（toolchain.rs L128-140）：`Connection::open` + 幂等 DDL——
  **路径缺失时 SQLite 自动建空库**，toolchain.* RPC 将静默返回空集（fail-soft 丢数据）。
  D3-1b（wal_checkpoint 主库缺失不建空库）只覆盖主库冷加载链，**未覆盖 toolchain store**。
  若 D3 移库把 callwarden.db 移走而 toolchain_db_path 仍指旧路径，既断链又在仓库目录
  复活空 callwarden.db，破坏「移库后零残留」验收。
- 设计意图（toolchain.rs L18-27）：ToolchainStore 管理独立 `toolchain.db`，与
  CasStore / WorkspaceRegistry 对称；Python 侧 `toolchain_store.py` 默认值同样是
  代码图谱库同目录的独立 `toolchain.db`。故迁移目标定为
  `C:\Users\wanpi\.callwarden\toolchain.db`。

### 2.2 观测面现状（M2-API 依据）

- `mcp.common.get_db_path_for_daemon` 固定返回**代码图谱库**路径
  （`default_codegraph_db_path`，_mcp_common_handlers.rs L108-117），且被回归测试
  `test_does_not_follow_task_db_env` 钉死「不得跟随 CW_DAEMON_TASK_DB」——契约正确，
  但它不是任务库路径观测面，不能复用/修改。
- `query.status`（metrics_handlers.rs L89-118）现有字段：`workspace_instance_id`、
  `status`、`schema_version`、`symbol_count`、`call_count`、`file_count`、
  `codegraph_source`（configured/commands/workspaces/graph_db）。**无任务库/toolchain
  库路径字段**——M2 切库验证只能靠 B-only 卡判别探针（G-D1P-GOV-1-M2-API 缺口）。
- 方案：在 `query.status` 增加两个只读字段 `task_db_path`（经
  `config::resolve_authority_task_db_path()` 权威解析）与 `toolchain_db_path`
  （配置解析值），不开 SQLite、不改既有字段，向后兼容。

### 2.3 运行时基线（M3 依据）

- daemon.json sha256 `54d4f534…`（G-D1P-GOV-1-M2 终态）；`task_db_path` =
  governance.db；`toolchain_db_path` = callwarden.db。
- 运行 daemon：PID 49760，exe `~/.callwarden/runtime/current/cw-daemon.exe`，
  sha256 `89cc0d8b…`，**构建时间 2026-12-07**（mtime 1796660438）。
- 时间线核对（governance.db 只读）：G-D3-3 停写拦截 `T-1796781683310-d4aa2858`
  closed 1796782347、G-D3-3b 守卫注册 `T-1796781745123-38fdf09c` closed 1796782353、
  G-D3-4 回退事件 `T-1796782547813-1d1093b0` closed 1796782954——**全部晚于现行 exe
  构建时间**。即：停写拦截与回退埋点**尚未部署到运行进程**。
- 推论：观察期起算前置条件 = 部署包含 G-D3-3/3b/4（+ 本卡 M2-API）的新 exe。
  本卡 M2-API 部署步骤恰好完成该部署，M3 在其后复核。

## 3. allowed_edit_scope 声明

- 证据/脚本：`.design/architecture-adr-convergence/evidence/cgd3gap-precheck.md`、
  `cgd3gap_m2tc_migrate.py`、`cgd3gap-m2tc-switch.md`、`cgd3gap-m2api-impl.md`、
  `cgd3gap-m2api-deploy.md`、`cgd3gap-m3-observe.md`、`cgd3gap-audit.md`
- 源码：`rust_ext/src/daemon/metrics_handlers.rs`（M2-API 字段 + 单测）
- 运行时配置（不在 repo 白名单，经脚本改写）：`~/.callwarden/daemon/daemon.json` 的
  `toolchain_db_path` 一个键；新建 `~/.callwarden/toolchain.db`
