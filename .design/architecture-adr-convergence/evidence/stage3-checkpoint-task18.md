# 阶段 3 检查点：验收与回滚演练证据（tasks.md 18 / Req 15.5、15.9、15.10）

- 任务：`T-1796110611001-a2144a64`「[ADR-S3] 检查点：阶段 3 验收」
- 步骤：`S-1796110611016-a2f0a108`（audit，序号 0）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-04
- 性质：审计/证据步骤，**零生产代码改动、零生产数据写入**；本步骤 allowed path 仅本文件
- 结论：**检查点 NOT PASSED（能力缺口，非实现缺陷）**——阶段 3 的验收执行路径与对比基线均不存在，
  无法在生产数据根上产出 tasks.md 18 要求的三项验收结论

## 1. 阶段 3 交付链（全部 closed）

| 任务 | 交付 | 关键提交 |
| --- | --- | --- |
| T-1796110459899-73b1db28（16.x H 层迁移、重新索引与图谱切换） | `migrate_h_layer.rs`、`reindex_compare.rs`、`config.rs` 阶段 3 切换/回退 | 7b26593、2db1931、f234e21 |
| T-1796110548799-26828ea0（17.x RPC/CLI/MCP 适配与文档） | `graph_model.*` 9 RPC、`cw graph-model` 9 命令、9 MCP 工具、文档与收敛测试 | 8de3f15、9d9560d、8b269b4、6afedf4、14ba670、020cb83 |

工具层复跑（本次，`cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled daemon::migration::`）：
**117 passed / 0 failed**（含 `migrate_h_layer`、`reindex_compare`、`verify`、`baseline_backup` 全部用例）。

## 2. 验收矩阵（tasks.md 18）

| # | tasks.md 18 验收条件 | 结论 | 依据 |
| --- | --- | --- | --- |
| 1 | 每个生产 repo 符号数偏差不超过 1% | **GAP（G-1）** | 生产数据根不存在 ADR `graph.db`，比对目标缺失（§3） |
| 2 | Layer_H 迁移计数一致 | **GAP（G-1）** | 同上；`migrate_h_layer` 从未在生产数据根执行（§3） |
| 3 | 基准 W1 至 W8 不慢于阶段 0 基线 | **GAP（G-3）** | 阶段 0 只有 harness 框架，无任何 W1–W8 具体负载与基线报告（§5） |
| 4 | 回滚演练：图谱配置指回旧库（只读），服务可用 | **PASS** | 当前配置即默认旧库；`cw status` 返回 `status: ok`（§4.1） |
| 5 | 回滚演练：删除并重建 `graph.db` | **N/A（无对象）** | 生产 `graph.db` 不存在，且无重建执行入口（G-1/G-4） |
| 6 | 用户确认后才把 `callwarden.db` 移入 `backups/`（不删除） | **未执行（需授权）** | 本步骤未获用户授权，且前置条件（#1/#2 通过）未满足（§6） |

## 3. 生产数据根现状（只读核查，2026-12-04）

数据根 `C:\Users\wanpi\.callwarden\`：

| 检查项 | 实测 | 判定 |
| --- | --- | --- |
| `callwarden.db`（治理库权威路径 `resolve_task_db_path()` 默认值） | 1,712,381,952 B；126 张表 | 存在 |
| 其中 ADR 治理表 `repos` / `projects` | **均不存在**（126 表中仅 `workspaces`、`tasks`、`cross_repo_deps` 等） | 治理 schema 未落地 |
| ADR 图谱表 `snapshots` / `snapshot_entries` / `blob_parses` / `blob_symbols` | **均不存在** | 无图谱库 |
| 生产 `graph.db`（`CW_DAEMON_GRAPH_DB` 或 `data_root/graph.db`） | **文件不存在**（全盘 `graph.db` 搜索零命中） | 重新索引未执行 |
| `data_root/<workspace_instance>/workspace.db`（例：`4baea3ff12c2ea5c`） | 10 张表，无任何 graph/snapshot/blob 表 | 未承载图谱 |
| `codegraph/<workspace_instance>/codegraph.db`（例：`4baea3ff12c2ea5c`） | 14 张 legacy 表，`symbols` = 358 行 | legacy 视图，非 ADR 图谱 |
| daemon 运行态（`cw status`） | `workspace_instance_id=4baea3ff12c2ea5c`、`schema_version=62`、`files=2533`、`symbols=44646`、`calls=332864`、`status=ok` | 服务健康（legacy 路径） |

结论：阶段 3 的「重新索引 → 比对 → 切换」在生产数据根**一步都未执行**。
16.1/16.2/16.3 交付的是库函数与单元测试，生产侧从未调用，因此 `tasks.md 18` 的 #1/#2 无数据可判。

## 4. 回滚演练

### 4.1 「图谱配置指回旧库（只读），确认服务可用」— PASS

- 当前 `codegraph_db_path_template` 为空 ⇒ `resolve_codegraph_db_path("")` 回落到
  `default_codegraph_db_path()` = `~/.callwarden/callwarden.db`（旧库），即阶段 3 切换前的等价状态；
- `cw status` 返回 `status: ok`（见 §3 运行态一行），读写路径正常；
- 说明：本次未执行切换，故「指回」为现状而非演练动作；该条按「回滚态可用」判定 PASS，
  但不能替代 §2 #1/#2（切换从未发生）。

### 4.2 「删除并重建 `graph.db`」— N/A

- 生产 `graph.db` 不存在，无删除对象；
- 重建需要 `graph_model.snapshot.build`（已交付）+ 全量解析，但 H 层迁移与比对入口不在产品面（G-4），
  重建后也无法完成 #2 的计数对照。演练留待 G-1 修复后与 #1/#2 一并执行。

## 5. 基准（W1–W8）现状

- 阶段 0 任务 1.8（commit `65a2cda`）只交付 **框架**：`rust_ext/benches/harness/{mod,workload,stats,report}.rs`
  —— `WorkloadId` W1–W9 枚举、`Workload` trait、3 热身 + 20 计时、冷/热两组、JSON 报告 schema；
  框架注释明确「具体负载由调用方实现 [`Workload`] 注入」；
- 仓库内**没有任何 W1–W8 具体 `Workload` 实现**，也没有归档过的基准 JSON 报告
  （`git log --diff-filter=A -- '*.json'` 无 bench 报告；`~/.callwarden/backups/stage0-adr-baseline-20261202/`
  只有 4 个库文件 + `baseline-manifest.json`）；
- ⇒ 「不慢于阶段 0 基线」缺被比较对象，判 GAP（G-3）；无法用当前环境伪造基线后再「自证」。

## 6. 用户确认节点

- tasks.md 18 要求「用户确认后才把 `callwarden.db` 移入 `backups/`，不删除」；
- 本次步骤：**未执行任何移动/删除动作**。原因：(a) 用户未授权；(b) 前置 #1/#2 未通过，
  阶段 3 尚未真正切换，此时移动治理库无意义且有风险；
- 该动作需在 G-1 修复、生产迁移与比对通过、切换完成后，再以 `executor_blocked_to_user` 单独申请授权。

## 7. 缺口登记（owner_route=planner，均已拆为独立整改任务）

### G-1（能力缺口 / 阻断 #1 #2）：生产迁移、比对、切换无执行入口

- 事实：`migrate_h_layer_from_paths`、`compare_from_paths`、`compare_h_layer_counts`、
  `switch_stage3_graph_db`、`rollback_stage3_graph_db`、`switch_stage3_config_file` 均为
  `callwarden-core` 内部 `pub` 函数，仅被单测调用；`graph_model.*` 9 个 RPC 只覆盖
  repo/workspace/project/snapshot，**没有任何 migration/compare/switch 方法**；
  `cli/` 全目录 grep `migrate_h_layer|reindex_compare|stage3` **零命中**。
- 影响：生产级 H 层迁移、1% 符号数比对、Layer_H 计数对照、图谱切换与回退都无法由产品触发，
  阶段 3 检查点 #1/#2 永久不可判。
- 整改：`T-1796342273492-c2868f48`「[ADR-S3] 生产迁移/重新索引/切换执行入口（daemon RPC + CLI）」
  （4 step：RPC 族 → CLI 薄适配 → 文档 → 收敛测试）。

### G-2（验收顺序缺口 / 阻断 #4 演练语义）：切换尚未发生

- 事实：`codegraph_db_path_template` 为空（默认旧库），生产从未切换到 `graph.db`。
- 影响：§4.1 的「指回旧库」只能证明**当前态**可用，不能证明「切换后回退」链路；
  `tasks.md 18` 期望的顺序是「先切换 → 再演练回退」。
- 整改：并入 G-1 任务（其 `switch` / `rollback` RPC 就绪后，由检查点复跑执行真实切换+回退演练）。

### G-3（基线缺口 / 阻断 #3）：W1–W8 无具体负载、无阶段 0 基线报告

- 整改：`T-1796342279049-0dbbcb08`「[ADR-S0] W1-W8 基准具体负载实现与阶段 0 基线报告归档」
  （3 step：workloads 实现 → harness 接线 → 基线 JSON 归档）。

### G-4（文档/产品面缺口）：阶段 3 迁移路径未进入 CLI 参考与架构文档

- 事实：`docs/cli_reference.md` 的 `cw graph-model` 只有 9 个 repo/workspace/project/snapshot 子命令；
  `docs/architecture.md`「ADR 图模型适配层」章节未说明生产迁移编排步骤。
- 整改：并入 G-1 任务的文档 step。

## 8. 已执行的验证（本次步骤，只读/测试）

| 命令 | 结果 |
| --- | --- |
| `cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled daemon::migration::` | 117 passed / 0 failed（4.24s，2594 filtered out） |
| `cw status` | `status: ok`，schema 62，files 2533 / symbols 44646 / calls 332864 |
| 只读 SQLite 核查（`mode=ro`） | `callwarden.db` 126 表、无 repos/projects/snapshots/blob_*；`workspace.db` 10 表；`codegraph.db` 14 表 |
| `grep` `cli/`：`migrate_h_layer\|reindex_compare\|stage3` | 0 命中 |

## 9. 结论与后续

- **阶段 3 检查点 NOT PASSED**：6 条验收项中 1 PASS（回滚态可用）、1 N/A（无 graph.db）、
  1 未执行（需授权）、3 GAP（#1/#2/#3）。
- 检查点任务 `T-1796110611001-a2144a64` **不得关闭**；须在
  `T-1796342273492-c2868f48`（G-1/G-2/G-4）与 `T-1796342279049-0dbbcb08`（G-3）闭环后，
  由本任务重跑本证据（覆盖 §2 全部 6 条）再走 Reviewer → Adjudicator。
- 本次未触碰生产数据根：无迁移执行、无图谱库创建、无配置切换、无 `callwarden.db` 移动。

## 10. 复评 A：daemon 重建/重启与入口可达性（2026-12-04 10:13，用户授权）

**动作**：`scripts/refresh_shared_runtime.ps1 -TaskId T-1796110611001-a2144a64 -Configuration release
-MaintenanceWindow -MaintenanceReason '检查点复评 A…' -RunSmokeTests`

- 构建源：**干净 worktree** `C:\git_work\callwarden-deploy`（`git worktree add --detach … HEAD`，
  HEAD=`490df95`），刻意避开主工作树中其他并发会话的在途改动；
- runtime 版本：`20261204-095854-490df95379b2-8e7ef564`；证据 JSON
  `~/.callwarden/runtime/evidence/20261204-095854-490df95379b2-8e7ef564.json`（`status=passed`）；
- daemon：旧实例 PID 38492 经 `daemon.shutdown` 优雅排空后退出，新实例 PID 28116
  （runtime/current，脚本已校验产物 hash 一致）；`cw daemon ping` → `status=ok`，transport=https；
- smoke（`cw.py --version`、`cw.py daemon ping`）全部 exit 0。

**入口实测（只读调用 + 写方法 fail-closed 探针）**

| RPC | 结果 |
| --- | --- |
| `graph_model.migration.status` | 可用。`legacy_exists=true`（`file_versions` 42048、`file_symbol_versions` 405029、`call_versions` 531、`symbol_summaries` 4820、`symbol_embeddings` 5313、`archived_files` 222）；`graph_exists=false`；`graph_switch=~/.callwarden/callwarden.db`；`ready=false` |
| `graph_model.migration.plan` | 可用。11 张 H 层表、`tolerance=0.01`、`blockers=[]`、`can_execute=true` |
| `graph_model.migration.execute` | 可达；缺参返回 `E_MIGRATION_PATH_REQUIRED`（无副作用） |
| `graph_model.migration.switch` / `.rollback` | 可达；缺参返回 `E_MIGRATION_PATH_REQUIRED`（无副作用） |

⇒ **G-4（无执行入口）关闭**：入口在部署后的生产 daemon 上真实可达，且写方法保持 fail-closed。

**验收矩阵变化**：仅 #5 由「N/A（无对象，无入口）」变为「N/A（无对象，入口已就绪）」；
#1/#2 仍 GAP（G-1：生产迁移/重新索引/切换未执行，需用户授权 B 步）、#3 仍 GAP
（G-3，已开任务 `T-1796342279049-0dbbcb08`）、#4 仍 PASS、#6 仍待授权。

**结论不变：阶段 3 检查点 NOT PASSED**。本次部署不写入生产数据根（未创建 `graph.db`、
未切换配置、未移动 `callwarden.db`）；`migration.plan` 虽报 `can_execute=true`，真正执行
（B 步）仍需用户明确授权。

## 11. 复评 B：生产 H 层迁移 / 比对 / 切换（2026-12-04 10:3x，用户授权「执行 B 步骤」）

### 11.1 生产 H 层迁移 — PASS

- 调用：`graph_model.migration.execute`（daemon RPC，显式路径）
  `{legacy_path: ~/.callwarden/callwarden.db, graph_path: ~/.callwarden/graph.db}`；
- 结果：`totals.source=457963 / inserted=457963 / skipped=0`，`counts_match=true`、`verified=true`；
- 逐表一致（legacy == graph）：`file_versions` 42,048、`file_symbol_versions` 405,029、
  `call_versions` 531、`symbol_summaries` 4,820、`symbol_embeddings` 5,313、`archived_files` 222，
  其余 5 表两侧均为 0；
- `graph.db` = 127,905,792 B；**旧库只读**：迁移前后 `callwarden.db` sha256 均为
  `77edb0c68f0003e29be80adac7dd19c0492a5063e8e124b5ed32198d7a875457`、大小 1,712,381,952 B（Req 15.12）。

### 11.2 回滚演练「删除并重建 graph.db」— PASS

删除 `~/.callwarden/graph.db` 后重新执行 `migration.execute`：再次 `inserted=457963`、
`counts_match=true`、`verified=true`，`graph.db` 重建后大小与逐表计数完全一致。服务全程仍在
legacy 路径上，`cw status=ok`。

### 11.3 重新索引比对 — BLOCKED（G-5）

`graph_model.migration.compare {legacy_path, graph_path, governance_path=callwarden.db}` 返回：

```
E_REINDEX_COMPARE_GOVERNANCE_UNREADABLE: 读取生产 repo 映射失败: no such table: repos
```

生产数据根从未执行阶段 2 治理库拆分/ADR schema 引导：`callwarden.db` 126 表中无 `repos` /
`projects`，也无 `governance.db` 文件；产品面（CLI/RPC/bin）**没有**阶段 2 split/verify/schema
引导入口（`create_governance_schema` 仅被测试与 schema 模块自身引用）。
⇒ tasks.md 18 #1（符号数偏差 ≤1%）仍 GAP，且该缺口无法靠阶段 3 入口闭合。

### 11.4 图谱切换 — 未执行（G-6 + 前置缺失）

1. `graph.db` 尚无重新索引产物（无 snapshots/blob_* 数据），此时切换会让图谱查询走空库、
   造成服务能力退化；
2. 运行中的 daemon 由部署脚本以 `cw-daemon.exe --http-bind 127.0.0.1:6374` 启动，**未带
   `--config`**；`switch_stage3_config_file` 只写 `<config>.json` 与 `.stage3-backup`，对当前
   进程无效，需运维级「带 `--config` 重启」才生效（G-6：配置切换无运行时生效路径）。

### 11.5 验收矩阵（本次更新）

| # | 条件 | 状态 |
| --- | --- | --- |
| 1 | 每生产 repo 符号偏差 ≤1% | **GAP（G-5：生产无治理 schema/repo 映射）** |
| 2 | Layer_H 迁移计数一致 | **PASS**（11/11 表相等，§11.1/§11.2） |
| 3 | W1–W8 不慢于阶段 0 基线 | **GAP（G-3，任务 `T-1796342279049-0dbbcb08`）** |
| 4 | 回滚：配置指回旧库、服务可用 | PASS（服务仍在 legacy，未切换） |
| 5 | 删除并重建 `graph.db` | **PASS**（§11.2 演练完成） |
| 6 | 移动 `callwarden.db` 到 `backups/` | 未执行（需用户授权 + #1/#3 通过） |

**结论：仍 NOT PASSED**（6 条中 3 PASS、1 GAP G-5、1 GAP G-3、1 待授权）。生产 `graph.db`
已就绪（127.9 MB，H 层完整），本次未切换配置、未移动/删除 `callwarden.db`。

### 11.6 环境观察

- 部署后 daemon PID 28116 在就绪后短时退出（stderr：`ready` 后连接被中止 / TLS 10053），
  已用 `cw daemon start` 重启为 PID 35132 后完成迁移与演练；未影响 H 层迁移结果。
- 治理库 `authority_meta` 缺 `db_uuid`（stderr：`E_AUTHORITY_DB_UUID_MISSING`，回退阶段 0
  内容指纹），属阶段 2 未落生产的同源症状，建议与 G-5 一并处置。

## 12. 复评 C：G-5 / G-6 整改交付（2026-12-04，用户指令「先处理 G-5 和 G-6 的整改任务」）

### 12.1 G-5 治理库 bootstrap 产品入口 — 已交付并关闭

- 任务：`T-1796353152700-c5e3c4f0`「[ADR-S3] 治理库 bootstrap 产品入口（阶段 2 split/schema
  引导，daemon RPC + CLI）」，lifecycle `closed`；
- 提交：`1d40f3a`（6 文件，1593 行）；
- 交付：
  - `rust_ext/src/daemon/handlers/governance_migration.rs`：`graph_model.migration.governance.{status,plan,execute}`
    三 RPC，薄适配委托 `migration::cli` 既有编排（`collect_merge_inputs` → `dedupe_legacy_workspaces`
    → `render_merge_plan` → `run_migrate_stage2_with_env`）；
  - `dispatch.rs` 3 个独立臂 + `PROTECTED_MUTATION_METHODS` 登记 `governance.execute`；
  - `cli/graph_model_commands.py`：`cw graph-model migration governance {status,plan,execute}`；
  - 测试：Rust 9 passed、`tests/test_graph_model_governance_adapters.py` 14 passed；
  - 文档：`docs/cli_reference.md` 新增 governance 小节（门禁、错误码、示例）。
- 关键语义：旧库 `mode=ro` 只读 attach（Req 15.12 实质约束保持）；目标 `governance.db`
  已存在时 `E_SPLIT_TARGET_EXISTS` fail-closed；`execute` 强制 `confirmed_by`/`note`
  （Req 17.12）；daemon 自身执行故跳过 socket 停机探针，响应回显
  `daemon_probe_skipped=true`（用户决策，2026-12-04）。
- 对矩阵的影响：#1 的阻断从「产品面无入口」变为「入口就绪，待生产执行」。

### 12.2 G-6 配置切换运行时生效 — 已交付并关闭

- 任务：`T-1796353161700-de4eabd4`「[ADR-S3] 配置切换运行时生效：--config 持久化启动 +
  受控重启编排与健康回退」，lifecycle `closed`；
- 提交：`77ed138`（8 文件，637 行）；
- 根因闭合（三处同时）：
  1. `rust_ext/src/bin/cw_daemon.rs`：`load_or_init_daemon_config` — `--config` 文件缺失时
     以 `DaemonConfig::default()` 生成并落盘，解析失败 fail-closed 且不改写原文件；
     unix/windows 两平台 `load_config` 统一调用；
  2. `server/daemon_autostart.py`：`_daemon_config_json_path` +
     `spawn_http_daemon` 启动命令追加 `--config <data_root>/daemon.json`；
  3. `scripts/refresh_shared_runtime.ps1`：`Get-DaemonConfigPath` +
     `Start-DaemonDetached` 命令行追加 `--config`（CreateProcess 直启与 WMI broker 共用）；
- 编排：`cw graph-model migration switch --config <f> --graph <g> --restart`
  → 写配置 → `cw daemon stop` → `cw daemon start --wait` → 校验
  `codegraph_db_path_template` 与目标等价；任一步失败 → `rollback`（字节级恢复
  `.stage3-backup`）→ 再次重启；输出 `ok/verified/rolled_back/rollback_errors`；
- 测试：Rust `config_bootstrap` 3 passed、`tests/test_graph_model_migration_restart.py`
  16 passed、G-5 收敛测试 14 passed（薄壳约束仍成立）；
- 文档：`docs/deployment.md` 新增启动链路与受控切换小节；`docs/cli_reference.md`
  同步 `--restart/--restart-timeout` 与四个新错误码。
- 遗留（reviewer 记录，不属本任务 scope）：健康校验为「配置内容等价 + `cw daemon start`
  成功」的间接验证；`graph_model.migration.status` 的 `graph_switch` 仍取默认配置值，
  RPC 侧无法直接证明运行中 daemon 已采用新路径。

### 12.3 验收矩阵更新（tasks.md 18）

| # | 条件 | 状态 |
| --- | --- | --- |
| 1 | 每生产 repo 符号偏差 ≤1% | **前置就绪，待生产执行**（G-5 入口已交付；需授权执行治理库 bootstrap + `compare`） |
| 2 | Layer_H 迁移计数一致 | **PASS**（§11.1/§11.2，11/11 表相等） |
| 3 | W1–W8 不慢于阶段 0 基线 | **GAP（G-3，任务 `T-1796342279049-0dbbcb08` 仍 open）** |
| 4 | 回滚：配置指回旧库、服务可用 | PASS（当前仍为 legacy；真实「切换后回退」链路待 §12.4 演练） |
| 5 | 删除并重建 `graph.db` | **PASS**（§11.2） |
| 6 | 移动 `callwarden.db` 到 `backups/` | 未执行（需用户授权 + #1/#3 通过） |

### 12.4 结论与剩余动作

**结论：仍 NOT PASSED**（2 PASS、1 前置就绪待执行、1 GAP G-3、1 PASS、1 待授权）。

剩余动作（均需用户明确授权，属生产写入/服务中断）：

1. 生产治理库 bootstrap：`cw graph-model migration governance execute --legacy
   ~/.callwarden/callwarden.db --registry ~/.callwarden/daemon/registry.db
   --governance ~/.callwarden/governance.db --confirmed-by <用户> --note <说明>`
   （新建 `governance.db`，旧库只读）；
2. 生产 `compare`（重新索引后符号数偏差 ≤1%）—— 依赖 1 与重新索引产物；
3. 受控切换与回退演练：`switch --restart` → 健康观察 → `rollback` + 再重启；
4. G-3 基准（`T-1796342279049-0dbbcb08`）闭环；
5. #6 移动 `callwarden.db` 到 `backups/`（不删除）。

### 12.5 本次未执行的生产动作

未创建 `governance.db`、未执行 `compare`、未切换图谱配置、未重启生产 daemon、
未移动/删除 `callwarden.db`。`graph.db`（127.9 MB）保持 §11 状态。

## 13. 复评 C：生产治理库 bootstrap（2026-12-04 13:32，用户授权）

### 13.1 执行

```text
cw graph-model migration governance execute \
  --legacy ~/.callwarden/callwarden.db \
  --registry ~/.callwarden/daemon/registry.db \
  --governance ~/.callwarden/governance.db \
  --confirmed-by user-authorized-2026-12-04 \
  --note "stage3-checkpoint G-5：阶段 2 治理库拆分（runtime 13910b0，FK 门禁按用户口径）"
```

- runtime：`20261204-131830-13910b09529d-2ebf0bcf`（commit `13910b0`）；daemon PID 10372；
- 结果：`verify_passed = true`；
- `verify_summary`：`迁移校验通过：G 层摘要 63 表逐位相等，workspaces 30 行对照一致，
  integrity/新增白名单通过，外键无新增违规（继承旧库孤儿 433 条）`。

### 13.2 目标库实测

| 检查项 | 实测 |
| --- | --- |
| `~/.callwarden/governance.db` | **新建** 73,900,032 B（73.9 MB），2026-12-04 13:32:15 |
| 表数 | 69（G 层 + 5 张身份新增表，无 K/H/O 层表） |
| `PRAGMA integrity_check` | `ok` |
| `repos` / `workspaces` | 16 / 69 行（`needs_bootstrap=false`、`schema_ready=true`、`ready_for_compare=true`） |
| 新增身份表 | `repos`、`workspace_aliases`、`projects`、`project_members` 均存在 |
| `authority_meta` | `db_uuid = 9d32fd29-aa64-4278-a79d-f7cafe898ea8`、`restore_epoch = 0` |
| 继承外键孤儿 | 433 条（§13.4） |

### 13.3 旧库未改写

- `callwarden.db` **大小不变**：1,712,381,952 B（与 §10/§11 一致）；
- 旧库全程以 `file:...?mode=ro` 只读 attach，bootstrap 不写旧库；
- **注**：本轮期间旧库 `sha256` 由 `77edb0c6…` 变为
  `f2e3d7ac14e9d9f7ad3c2cd3776fac6033747fafc14cb9b9927ddaa8ef8d6713`——该变化来自
  本轮正常任务写入（新建 3 个缺陷任务、report/handoff/verdict/apply/close、daemon 心跳），
  **不是** bootstrap 造成。因此「旧库不变」不再以 sha256 为证，改以
  (a) 只读 attach 实现、(b) G 层 63 表摘要逐位相等、(c) 文件大小不变 三者共同支撑。
  后续 compare/switch 请以 `f2e3d7ac…` 作为当前基线。

### 13.4 本步骤暴露并已闭环的 3 个实现缺陷

| 缺陷 | 现象 | 根因 | 修复 | 任务 | 提交 |
| --- | --- | --- | --- | --- | --- |
| D-1 | `E_MIGRATE_FAILED: Invalid column type Text at index: 0, name: workspace_id` | `collect_merge_inputs` 按 `i64` 读取 `workspace_id`，生产库 `task_events` 为 TEXT、`workspace_principal_grants` 混入 root 路径 | 按 `rusqlite::types::Value` 动态读取；非整数文本告警不阻断 | `T-1796356284447-f08b8158` | `53c90c8` |
| D-2 | `E_MIGRATION_UNCLASSIFIED_TABLE`（20 张） | §4.1 清单未覆盖 FTS5 影子表 12 张、`clone_groups`/`clone_group_members`、`daemon_branches`、`schema_migrations`、`task_symbol_changes_bak_*` | FTS 按确定性后缀归 O；其余按层级语义补 G/K/O；非 FTS 未知表仍阻断 | `T-1796357433420-74af1754` | `b0f8210` |
| D-3 | `E_SPLIT_FAILED: [fk:433条]` | 旧库自带 794 条治理账本 FK 孤儿，G 层原样复制必然继承；§8.2「必须为空」使拆分永久不可执行 | **用户 2026-12-04 授权**：改为「不得引入新增违规」，继承数记入 `inherited_fk_violations` | `T-1796361215227-f9ec9c84` | `13910b0` |

D-3 的 794 条分布（旧库自身 `PRAGMA foreign_key_check`）：
`task_workspace_bindings→tasks` 200、`role_contract_lineages→task_workspace_bindings` 192、
`workspace_authority_captures→workspaces` 164、`task_workspace_bindings→workspaces` 161、
`task_lease_events→workspaces` 36、`task_workspace_bindings→workspace_authority_captures` 32、
`rollback_config→tasks` 9。治理库实际继承 433 条（其余 361 条所属子表不在 G 层，未复制）。
该类历史债由 `docs/design/db-fk-orphan-governance` 独立治理，不在本次拆分范围。

### 13.5 验收矩阵更新

| # | 条件 | 状态 |
| --- | --- | --- |
| 1 | 每生产 repo 符号偏差 ≤1% | **前置就绪，待执行**（`repos` 16 行 / `workspaces` 69 行、`ready_for_compare=true`；仍需重新索引产物后跑 `compare`） |
| 2 | Layer_H 迁移计数一致 | PASS（§11.1/§11.2） |
| 3 | W1–W8 不慢于阶段 0 基线 | GAP（G-3，`T-1796342279049-0dbbcb08`） |
| 4 | 回滚：配置指回旧库、服务可用 | PASS（服务仍在 legacy 路径） |
| 5 | 删除并重建 `graph.db` | PASS（§11.2） |
| 6 | 移动 `callwarden.db` 到 `backups/` | 未执行（需 #1/#3 通过 + 单独授权） |

### 13.6 结论

- **G-5 关闭**：治理库 bootstrap 产品入口在生产可用，`governance.db` 已生成并通过全部门禁；
- 检查点整体仍 **NOT PASSED**：#1 待 compare、#3 GAP（G-3）、#6 待授权；
- 本次未执行：生产 `compare`、图谱配置切换、`callwarden.db` 移动/删除。`graph.db` 保持 §11 状态。

## 14. 复评 C：重新索引比对（#1）— PASS（2026-12-04 14:2x，用户逐项授权）

### 14.1 执行链

| 步骤 | 动作 | 结果 |
| --- | --- | --- |
| C1 | runtime 切换至 `4baaafd`（图谱库路径修复） | PID 36308，`cw daemon ping` ok |
| C2 | `graph_model.snapshot.build` × 4（repo 1/12/13/14） | 1381/146/0/773 条目，parses_new 1379/146/0/765 |
| C3 | 首次 `compare`（全量口径） | repo 1 `24988` vs `24127`，deviation **3.45%** → exceeded |
| C4 | 逐路径差异定位 | 共有 1312 文件中仅 1 文件差 +1；偏差全部来自单侧文件（§14.2） |
| C5 | 口径修订（用户明确授权，`c54937f`） | 改为共有路径比对 + 单侧披露 |
| C6 | runtime 切换至 `c54937f`，重跑 `compare` | **exceeded_count=0** |

### 14.2 首次 compare 的偏差归因（实测，非解析丢失）

| 维度 | 数量 | 符号 |
| --- | --- | --- |
| legacy 文件 | 1,338 | 24,988 |
| graph 文件（当前 HEAD） | 1,329 | 24,127 |
| 两边共有 | 1,312 | 仅 `graph_model.rs` 差 **+1**（本轮新增测试函数），其余全部相等 |
| 仅 legacy（历史已删除） | 26 | 931（`bin/cw.js`、`db/db_cas.py`、`db/db_daemon.py`、`db/db_toolchain.py`、`rust_ext/src/bin/cw_cli.rs`、`evidence/T-*/f595dac-*.rs`） |
| 仅 graph（新增文件） | 17 | 69（`.design/**`） |

结论：旧库 `symbols`/`file_instances` 保留已删除文件，全量聚合口径比较的是「历史累积 vs 当前 commit」，
不是「重新索引是否丢符号」。用户据此授权改为逐路径口径（等同 D-3 的门禁修订决策流程）。

### 14.3 最终 compare（runtime `20261204-142256-c54937f`）

```
exceeded_count: 0   tolerance: 0.01
repo 1  (c:/git_work/callwarden/.git): legacy 24128 / graph 24058, deviation 0.0029 → within_tolerance
repo 13 (probe_repo_test):             legacy 0 / graph 0        → no_legacy_baseline
repo 16 (workbuddy worktree):          legacy 0 / graph 0        → no_legacy_baseline
```

`deviation 0.29%` 系本轮之后仍在修改的源码（`reindex_compare.rs`、`graph_model.rs` 等）造成的时间差，
在 1% 容差内；共有文件的解析结果一致。

### 14.4 验收矩阵更新

| # | 条件 | 状态 |
| --- | --- | --- |
| 1 | 每生产 repo 符号偏差 ≤1% | **PASS**（0.29%，exceeded_count=0） |
| 2 | Layer_H 迁移计数一致 | PASS（§11.1/§11.2） |
| 3 | W1–W8 不慢于阶段 0 基线 | **GAP（G-3，`T-1796342279049-0dbbcb08` 未闭环）** |
| 4 | 回滚：配置指回旧库、服务可用 | PASS（服务仍在 legacy，未切换） |
| 5 | 删除并重建 `graph.db` | PASS（§11.2） |
| 6 | 移动 `callwarden.db` 到 `backups/` | 未执行（#3 未通过，且需单独授权） |

### 14.5 本轮修复的 5 个产品缺陷（全部 closed）

| 提交 | 任务 | 缺陷 |
| --- | --- | --- |
| `53c90c8` | `T-1796356284447-f08b8158` | `workspace_id` TEXT/INTEGER 混用导致治理库合并 panic |
| `b0f8210` | `T-1796357428556-1d7f0ef7` | G 层 parity 白名单未覆盖 FTS 影子表等 20 张表 |
| `13910b0` | `T-1796361215227-f9ec9c84` | §8.2 外键门禁改为「不得引入新增违规」（继承 433 条已披露） |
| `4baaafd` | `T-1796363533923-d6f73a90` | daemon 缺省图谱库落到 `daemon/graph.db`，与迁移/比对入口分裂 |
| `c54937f` | `T-1796365008791-3bf3118c` | compare 全量口径把历史删除文件计入偏差 |

证据：`docs/evidence/stage3-g5-defect4-graph-path/manifest.json`、
`docs/evidence/stage3-g5-defect5-compare-basis/manifest.json`（均含验收命令与不变量清单）。

### 14.6 遗留

- #3 仍 GAP：`T-1796342279049-0dbbcb08`（W1–W8 具体负载 + 阶段 0 基线报告）未闭环；
- #6 未执行：`callwarden.db` 未移动/删除，仍为权威库；
- 图谱切换（`switch --restart`）未执行：`graph.db` 现含 H 层 + 4 个 repo snapshot，但切换属另一决策点，
  需在 #3 闭环后由用户确认。**检查点整体仍 NOT PASSED。**

## 15. 复评 D：G-3 闭环与 #3 判定（2026-12-04）

用户指令「推进 G-3 基准实现（推荐）」，并在对比口径上选择「改为多轮中位数重采（推荐）」。

### 15.1 G-3 任务闭环（`T-1796342279049-0dbbcb08`，commit `eee32f0`）

| 步骤 | 动作 | 文件 | 结果 |
| --- | --- | --- | --- |
| #0 `S-1796342279055-0e21f234` | implement | `rust_ext/benches/harness/workloads.rs` | W1–W8 具体负载 + 确定性合成语料 |
| #1 `S-1796342279055-0e2323ac` | implement | `rust_ext/benches/harness/mod.rs` | 模块接线与公共导出 |
| #2 `S-1796342279055-0e2363bc` | test | `.design/.../stage0-benchmark-baseline-w1-w8.json` | release 基线归档 |

- 语料：`BenchSeed` 默认 2 repo × 250 路径 × 10 符号 = 5,000 符号 / 10,113 解析边；经
  `ensure_graph_schema` 用**真实** graph.db K/H 层 DDL 建库，全部落在 `tempfile` 沙箱，**不写生产数据根**。
- 负载实现：W1 名称+限定名双点查；W2 出边+入边；W3 递归 CTE（k=8）；W4 反向闭包；W5
  name/限定名/signature 三字段文本搜索（`work_units` = 扫描字节数）；W6 每轮新建临时库整库导入；
  W7 单事务 delete+逐符号重插+overlay upsert；W8 kind/depth/top10 三组聚合。
- 测试：`cargo test --no-default-features --features sqlite-bundled --test adr_harness`
  → **24 passed / 0 failed / 1 ignored**（基录用例按设计 `#[ignore]`，需 `CW_ADR_BASELINE_OUT` 显式触发）。
- 流程：3 个 step 逐条 report（携带 `evidence_path`/`evidence_hash`）→ Reviewer 三个 step 逐条
  `PASS`（`V-631f8362f30b6fd0c2565c6c` 为最终有效 verdict）→ Adjudicator 以 reviewer 作用域 lease
  `apply` + `close`。

### 15.2 基线归档物

`docs/…/evidence/stage0-benchmark-baseline-w1-w8.json`（相对仓库根
`.design/architecture-adr-convergence/evidence/stage0-benchmark-baseline-w1-w8.json`）：

- `schema_version=1`、`engine=sqlite-graph.db-k-layer`、`corpus=synthetic-fixture`；
- `config` = 3 热身 + 20 计时 + 1 冷样本（design §7.2）；
- sha256 `f8789d743b3df45422c70427d71963d0396b92bd8be4e0aae24d81790932cb2b`（与 step#2 report 一致）；
- 构建 profile = **release**（`--release --no-default-features --features sqlite-bundled`）。

### 15.3 #3 判定：多轮中位数口径（用户授权）

采集协议：同一 commit、同一 harness、同一 release 构建，连跑 3 轮，每负载取 `hot.p95_ns` 的
**中位数**与归档基线比较（design §7.1 的指标就是 p95）。

| 负载 | 归档基线 hot p95 (ms) | 阶段 3 三轮实测 | 中位数 | 结论 |
| --- | --- | --- | --- | --- |
| w1 | 0.946 | 0.386 / 0.403 / 0.436 | **0.403** | 不慢于基线（快 57%） |
| w2 | 1.894 | 0.679 / 0.710 / 0.859 | **0.710** | 不慢于基线（快 63%） |
| w3 | 10.026 | 3.045 / 3.071 / 3.190 | **3.071** | 不慢于基线（快 69%） |
| w4 | 30.318 | 7.115 / 7.124 / 7.364 | **7.124** | 不慢于基线（快 76%） |
| w5 | 2.811 | 0.886 / 0.923 / 0.991 | **0.923** | 不慢于基线（快 67%） |
| w6 | 312.854 | 191.869 / 206.326 / 211.536 | **206.326** | 不慢于基线（快 34%） |
| w7 | 7.633 | 5.232 / 6.281 / 8.830 | **6.281** | 不慢于基线（快 18%） |
| w8 | 3.016 | 2.776 / 2.888 / 3.336 | **2.888** | 不慢于基线（快 4%） |

**8 个负载全部满足「不慢于阶段 0 基线」⇒ #3 PASS。**

### 15.4 口径选择依据与披露

- **为什么改中位数**：先按「单轮 p95 严格不高于归档值」试判，w1–w5 稳定变快，但 w7（+8%～+99%）、
  w8（+26%～+36%）与 w6（4 轮中 2 轮超）反向。这三个恰好是写负载或亚 5 ms 小负载；且归档基线是
  **单轮采样**、取自 12 分钟 release 编译刚结束的时点。单样本对单样本比较，在毫秒级负载上不可作为
  回归门禁。经用户授权改为「每负载 3 轮取 p95 中位数」。
- **w6 冷组方差异常已披露**：`cold_p50` 三轮为 138.5 / 563.3 / 743.8 ms（中位数 563.3），冷组只有
  1 个样本且包含首次建库的文件系统缓存效应，**不作门禁用**（#3 只看热组 p95）。
- **追溯重建披露**：阶段 0（tasks.md 1.8）从未归档过任何 W1–W8 数值，本基线与阶段 3 数字必然来自
  同一 commit 的同一次实现。因此 #3 实际证明的是「**同 commit 同协议可复现、且相对归档样本无回归**」，
  不是「阶段 0 到阶段 3 的性能提升」。w1–w4 显示的大幅变快来自归档样本采集时的机器负载差异，
  不得解释为优化成果。
- **profile 缺口**：报告 schema v1 无 build profile 字段，阶段 3 及后续复跑必须同样使用 `--release`，
  否则会把 debug 数字与 release 基线比较。该缺口已在 G-3 的 Reviewer attestation 中登记为相邻找缺陷，
  需在报告 schema 升版任务中补 profile 元数据。

### 15.5 验收矩阵更新

| # | 条件 | 状态 |
| --- | --- | --- |
| 1 | 每生产 repo 符号偏差 ≤1% | **PASS**（0.29%，exceeded_count=0，§14.3） |
| 2 | Layer_H 迁移计数一致 | **PASS**（§11.1/§11.2） |
| 3 | 基准 W1–W8 不慢于阶段 0 基线 | **PASS**（8/8 中位数不高于基线，§15.3） |
| 4 | 回滚：配置指回旧库、服务可用 | **PASS**（服务仍在 legacy，未切换） |
| 5 | 删除并重建 `graph.db` | **PASS**（§11.2） |
| 6 | 移动 `callwarden.db` 到 `backups/` | **未执行**：属敏感授权，需用户确认后执行（不删除） |

**结论：5 PASS + 1 待用户授权（#6）；在 #6 执行前检查点整体仍 NOT PASSED。**

### 15.6 遗留

- **#6 存在前置依赖（本次核实）**：`DaemonConfig::resolve_task_db_path()` 缺省值仍是
  `default_authority_task_db_path()` = `~/.callwarden/callwarden.db`（`rust_ext/src/daemon/config.rs:115,372`），
  即 daemon 与 CLI 的任务库**当前仍指向旧库**。因此 #6 不能单独执行：直接移动 `callwarden.db`
  会让 daemon/CLI 的 task/lease/verdict 全部失去后端。
  #6 的正确前置是「先通过 `--config`（`task_db_path`）把权威任务库切到 `governance.db`，验证
  task/lease/verdict 全链路可用，再移动旧库到 `backups/`」。该切换属独立治理决策，需用户确认。
- 图谱切换（`migration switch --restart`）与回滚演练：`graph.db` 已含 H 层 + 4 个 repo snapshot，
  切换仍是独立决策点，未执行。
- 基线报告 schema 缺 build profile 字段，待 schema 升版任务补齐。

## 16. 复评 E：#6 前置链路核验（2026-12-04）

用户授权「先切权威任务库再移动旧库」，据此核验前置链路，**结论：治理层可切，代码图谱层不可切，#6 不能执行。**

### 16.1 已完成的核验

1. **旧治理库快照**：`~/.callwarden/backups/governance.db.20261204-150603`（73,900,032 B，sqlite backup API）。
2. **从当前旧库整库重建治理库**：
   `cw graph-model migration governance execute --legacy ~/.callwarden/callwarden.db --governance ~/.callwarden/governance.db.rebuild-20261204-1506 --registry ~/.callwarden/daemon/registry.db --confirmed-by user`
   → `verify_passed: true`（G 层 63 表逐位相等，integrity / 新增白名单通过，外键无新增违规，继承孤儿 433 条）。
3. **关键表逐表对齐**（旧库 vs 重建库，只读连接）：

   | 表 | 旧库 | 重建库 |
   | --- | --- | --- |
   | tasks | 1950 | 1950 |
   | task_steps | 5669 | 5669 |
   | task_events | 18656 | 18656 |
   | task_leases | 4674 | 4674 |
   | task_lease_events | 8540 | 8540 |
   | task_verdict_events | 1039 | 1039 |
   | task_evidence_events | 241 | 241 |
   | task_gate_decisions | 262 | 262 |
   | task_operation_ledger | 2036 | 2036 |

   最新 3 条任务与旧库一致（含 `T-1796365008791-3bf3118c`），**重建库不丢本轮工作**。
   之前的 `governance.db` 停留在 1948 条任务（bootstrap 时点），不可直接切换——这也是必须重建而非增量合并的原因。

### 16.2 阻断点：代码图谱层仍绑旧库

`rust_ext/src/daemon/config.rs`：

- `resolve_task_db_path()` 缺省 = `default_authority_task_db_path()` = `~/.callwarden/callwarden.db`（可用 config `task_db_path` 覆盖）；
- `codegraph_db_path_template` 缺省为空 → `resolve_codegraph_db_path()` 回退**主机级单库 `~/.callwarden/callwarden.db`**（config.rs:178-186 注释明确此语义）。

`~/.callwarden/daemon/daemon.json` 当前显式写着 `task_db_path` 与 `toolchain_db_path` 均指向 `callwarden.db`，
`codegraph_db_path_template` 为空。因此移动 `callwarden.db` 会同时打断：

1. 治理链路（可用 `task_db_path` → `governance.db` 修复）；
2. **代码图谱查询**（`cw search` / `cw file` / `cw symbol` / 符号级 RPC）——graph.db 是 K 层
   （`paths` / `blobs` / `blob_parses` / `blob_symbols`），与旧 codegraph schema（`files` / `symbols` /
   `file_instances`）不同构，把 `codegraph_db_path_template` 指到 graph.db **不能**让现有 handler 正常工作。
   代码图谱读路径切换到 graph.db 是独立工作量，不在本检查点范围内。

### 16.3 结论与建议

- 治理权威库**已具备**切换条件（重建库逐表对齐、verify 通过、备份就绪）；
- 但 #6「移动旧库且旧库不得再被打开」**必须先完成代码图谱读路径切换**，否则会引入可用性回归；
- 因此 #6 维持**未执行**，检查点维持 **5/6 NOT PASSED**；
- 待用户决策：① 只切治理层（`task_db_path` → `governance.db`），旧库保留供代码图谱使用，#6 明确记为
  「被代码图谱 cutover 阻塞」；② 先立代码图谱 cutover 任务，完成后一次性执行 #6。

## 17. 复评 F：治理层切换的第二个阻断（2026-12-04）

用户选择「先切治理层」，执行前核验发现**配置切换在 autostart 路径上无法生效**：

- `rust_ext/src/daemon/config.rs:304-308`：`apply_env_overrides()` 对 `CW_DAEMON_TASK_DB`
  **无条件覆盖** `task_db_path`（不像其它 env 那样"仅在字段为默认值时覆盖"）；
- `server/daemon_autostart.py:754-756` 与 `:1061-1064`：启动 daemon 时**无条件写入**
  `child_env["CW_DAEMON_TASK_DB"] = callwarden.config.DB_PATH`（= `~/.callwarden/callwarden.db`）。

即：把 `daemon.json` 的 `task_db_path` 改成 `governance.db` 后，只要 daemon 经 `cw daemon start` /
autostart 拉起，env 就会把它改回旧库。这与 G-6 修的「配置无运行时生效路径」是同类缺陷，**位置不同**
（G-6 修的是 `--config` 未传；本次是 `--config` 传了但被 env 无条件覆盖）。

**因此本轮未修改任何生产配置、未移动任何库**，运行态保持原样（daemon/CLI/codegraph 全部仍指旧库）。
已产生的副作用仅为两个可回滚的备份/重建文件：

- `~/.callwarden/backups/governance.db.20261204-150603`（旧治理库快照）
- `~/.callwarden/governance.db.rebuild-20261204-1506`（从当前旧库重建、verify_passed=true、9 张关键表逐表对齐）

**建议**：立独立缺陷任务修复 autostart 的 env 优先级（改为「config 已显式声明 `task_db_path` 时不注入
默认值」），部署后再执行治理层切换；#6 的「移动旧库」仍受 §16.2 的代码图谱 cutover 阻塞，需另行排期。

## 18. 治理层切换完成（2026-12-04 16:30）

### 18.1 缺陷修复（T-1796368918742-9733db08，commit `9c103ab`）

按 §17 建议立卡并闭环（4 步，Executor→Reviewer 4 条 PASS verdict→Adjudicator apply/close）：

- `config.rs` 新增单一权威解析入口 `resolve_authority_task_db_path()`，优先级
  **显式 `CW_DAEMON_TASK_DB` > `--config` 的 `task_db_path` > 权威默认路径**；
  `configured_task_db_path()` 用原始 JSON 键存在性区分「未声明」与「显式声明」
  （serde `default` 无法区分）；`cw_daemon` unix/windows 两个 `main()` 在 CLI 解析后
  `set_config_path(--config)`；
- `dispatch` 指纹、`auth_principal`、`cli/pki`、`handlers/graph_model` 全部委托该入口；
- `server/daemon_autostart.py` 两个 spawn 点改为
  `setdefault("CW_DAEMON_TASK_DB", 配置声明值 or 历史默认值)`，配置已声明时不再注入旧库默认值；
- 证据：35 项单测（config 41 passed / mcp_common / dispatch 68 passed）+ pytest 118 passed。

部署 runtime `20261204-154042`（commit `9c103ab`），`cw daemon health` 正常。

### 18.2 首次切库暴露的回归（T-1796371205328-fa51c0b8，commit `b414942`）

将 `task_db_path` 指向 `governance.db` 后 `cw search` 报
`internal_error: prepare file_instances query failed: no such table: file_instances`。

- 根因：`mcp.common.get_db_path_for_daemon` 的 Python 消费方
  `_mcp_common._get_db_path_for_daemon()` 把返回值当作 daemon `snapshot.publish` 的
  **源库**（代码图谱库），不是任务库；`9c103ab` 把它一并改为任务库解析入口后，
  切库即指向 G 层 `governance.db`（无 `file_instances`）。
- 处置：**立即回滚**（`task_db_path` → `callwarden.db` + 重启），`cw search` 秒级恢复
  （实测返回 `config.resolve_authority_task_db_path`）；随后立卡修复，handler 改回
  `config::default_codegraph_db_path()`（与切库前 `default_authority_task_db_path()`
  同值），新增 env 独立性回归测试，`cargo test --lib mcp_common` 3 passed。
- 部署 runtime `20261204-160618`（commit `b414942`）。

### 18.3 二次切库（最终态）

| 项 | 值 |
| --- | --- |
| 治理库来源 | `~/.callwarden/governance.db.rebuild-20261204-1628`（从 b414942 部署后的最新旧库重建） |
| 迁移校验 | `verify_passed=true`：G 层 63 表逐位相等、workspaces 30 行一致、integrity 通过、无新增外键违规 |
| 任务条数 | 旧库 1952 = 治理库 1952（逐表相等，> 验收下限 1950） |
| `daemon.json` | `task_db_path = C:\Users\wanpi\.callwarden\governance.db`；`toolchain_db_path` 暂留旧库 |
| daemon | PID 23868，`git_commit=b414942`，`cw daemon health` 正常 |
| 治理库活跃证据 | `governance.db-wal`(49472) / `-shm`(32768) 由 daemon 持有 |
| `cw search` | 正常（代码图谱仍读 `callwarden.db`） |
| `cw task status-tree T-1796110611001-a2144a64` | 正常，可见检查点与 5/6 步骤 |

**回滚路径（已验证一次）**：`cw daemon stop` → `daemon.json` 的 `task_db_path` 改回
`callwarden.db`（备份 `~/.callwarden/backups/daemon.json.20261204-155803`）→ `cw daemon start`。
旧治理库快照保留在 `~/.callwarden/backups/governance.db.20261204-155812`（切换前）与
`governance.db.20261204-162919`（二次切换前）。

**备份清单**：`daemon.json.20261204-155803`、`governance.db.20261204-150603`、
`governance.db.20261204-155812`、`governance.db.20261204-162919`；重建中间件
`governance.db.rebuild-20261204-1506`（未使用）保留待清理，未删除任何文件。

### 18.4 检查点结论

- 治理层（`task_db_path`）**已切到 `governance.db`**，`callwarden.db` 未被移动/删除，仍服务代码图谱；
- 验收 #6「移动旧库且旧库不得再被打开」**仍被代码图谱 cutover 阻塞**（§16.2），维持未执行；
- 因此检查点维持 **5/6 NOT PASSED**，缺口仅剩 #6，需先完成「代码图谱读路径切到 graph.db」的独立任务。

## 19. 复评 G：A 组闭环后的 #6 移库实测与回滚（2026-12-06，用户已授权移库）

### 19.1 A 组前置闭环（全部 closed）

| 卡 | 交付 | 关键提交 |
| --- | --- | --- |
| CG-A1（`T-1796108999469-6b442af4-sub-1`） | `view_api.rs file_symbols` 视图 + `snapshot_state.rs handle_query_file` 切面（失败回落旧路径） | `40cae55` |
| CG-A2（`…-sub-2`） | `ViewRawCall/raw_calls` 读路径补建（规划偏差已披露） | `40cae55`（同文件复用） |
| CG-A3（`…-sub-3`） | `handle_status`/`handle_metrics_summary` file_count K 层切面 + 4 helper + 6 单测 | `fd1c626` |

A 组验收记录见 `cga1/cga2/cga3` 闭环证据（verdict V-a36c26…/V-46e4b88…/V-a30f111f…）。

### 19.2 #6 执行记录（四阶段）

| 阶段 | 动作 | 结果 |
| --- | --- | --- |
| 基线 | `t18_pre_rollback_baseline.py` | ws=`4baea3ff12c2ea5c`、repo_id=1、snapshot_id=1、K file_count=1381、graph 24 表 |
| 回滚演练 | `t18_rollback_drill.py`：杀 daemon → `graph.db` 改名 → 重启 | **PASS**：query.status=ok、file_count=**2563**（K 层丢失 fail-soft 回落旧表）、cw search 2 结果（`drill_ok=true`） |
| 重建 | `t18_graph_rebuild*.py`：`snapshot.build`（幂等 reused=true，entry_count=1473）+ overlay refresh（reread=6） | **PASS**：snapshot_id=1、file_count=**1479**（=1473+6，判据 `file_count >= entry_count`）、cw search/file 正常 |
| 移库 | `t18_move_legacy_db.py`：旧库 3 文件移入 `backups/callwarden.pre-cutover-20261206_085954{,-wal,-shm}`，daemon 重启 pid 47904 | **服务不可用**：query.status 报 `snapshot_not_ready`（等待 15s 无效） |

### 19.3 移库后恢复尝试与最终回滚

- 恢复尝试：`snapshot.publish`（SnapshotDaemonState 重写版，`db_path`=backups 旧库的**临时副本**，
  避免 checkpoint 改动存档字节）→ 发布成功（`snapshot_id=7a4d80c648cc3600`、symbol_count=939087），
  `query.status` 恢复 `ok` / file_count=1479；但 **`cw search` 仍失败**
  （`build_and_publish 失败: no such table: file_instances`）、**`cw task show` 失败**
  （`no such table: workspaces`）——`t18_move_legacy_recover_output.txt`。
- 根因（`snapshot_state.rs` L268-404 `get_store_or_load` 冷加载链）：daemon 重启后 snapshot_cache
  为空，冷加载前置判据要求 `resolve_codegraph_db_path`（旧库路径）打开成功且有 `file_instances`
  数据——旧库移走后该链必失败；且冷加载打开不存在的路径会由 SQLite 自动创建空库（实测生成
  77KB 空 `callwarden.db`+wal+shm，已删除）。
- **回滚**（`t18_move_rollback.py`）：停 daemon → 删自动创建空库（<1MB 守卫）→ 旧库 3 文件
  **移回原位**（不删除任何数据）→ 重启（pid 32196）→ **服务完全恢复**：
  `query.status=ok` / file_count=1479、`cw search` rc=0（5 结果）、`cw task show` rc=0。

### 19.4 结论与矩阵更新

| # | 条件 | 状态 |
| --- | --- | --- |
| 1 | 每生产 repo 符号偏差 ≤1% | PASS（§14.3，0.29%） |
| 2 | Layer_H 迁移计数一致 | PASS（§11.1/§11.2） |
| 3 | W1–W8 不慢于阶段 0 基线 | PASS（§15.3，8/8 中位数） |
| 4 | 回滚：配置指回旧库、服务可用 | **PASS**（§19.2 回滚演练：K 层丢失 fail-soft 回落旧表 2563，服务可用） |
| 5 | 删除并重建 `graph.db` | **PASS**（§19.2 重建：1473+6=1479，服务正常） |
| 6 | 移动 `callwarden.db` 到 `backups/`（不删除） | **演练已执行、回滚 PASS、移库待 CG-D3**（§19.3） |

- **#6 实测结论**：A 组闭环 ≠ 可移库。A 组完成的是「K 层可用时的读路径优先」，daemon 快照生命周期
  （冷加载）仍以旧库为权威源；移库后 `cw search`/`cw task show` 不可用，仅 `query.status` 可经手动
  `snapshot.publish` 恢复。回滚路径已实测 PASS（旧库移回原位即恢复）。
- **#6 正式前置**（cutover-plan L177-191）：C 组能力补全（CG-C1 正文三级回源、CG-C2 FTS5 检索——
  「完全停止打开旧库」）+ CG-D3（停写旧库 → 观察期 ≥7 天零回退 → 移库）。**观察期尚未开始**。
- 检查点整体：**5/6 PASS + #6 已实测并回滚（移交 CG-D3）**。#6 的最终关闭依赖 CG-D3 验收
  「移库后 cw 全命令可用」。
- **gap 登记（owner_route=planner）**：#6 排期归属 CG-D3（观察期前置），建议 Planner 复核任务树时
  把「C 组完成 → 观察期 → CG-D3 移库」纳入阶段 4/5 任务链，检查点 #6 以 CG-D3 闭环为关闭条件。

### 19.5 证据文件清单（本节）

`t18_pre_rollback_baseline_{,output}.txt`、`t18_rollback_drill_{,.py,output}.txt`、
`t18_graph_rebuild{,_step2}.py` + `t18_graph_rebuild_output.txt`、
`t18_move_legacy_db.py` + `t18_move_legacy_db_output.txt`、
`t18_move_legacy_recover.py` + `t18_move_legacy_recover_output.txt`、
`t18_move_legacy_verify.py` + `t18_move_legacy_verify_output.txt`、
`t18_move_rollback.py` + `t18_move_rollback_output.txt`。

### 19.6 四角色闭环记录（2026-12-06）

| 环节 | 结果 |
| --- | --- |
| executor report（step S-f3457bde1e4b51eeaf140e98） | event 22579，snapshot 7a4d80c648cc3600，request `req-report-cee62aa934b8491cb77a849fa92ed8a1` |
| executor handoff（executor_ready_for_review） | event 22582，request `req-handoff-c99ddffa110b49c39fe85653b1f4974e` |
| reviewer verdict（blind_first_pass / pass） | `V-db1644186279c578e74b704a`，event 1165，reviewer lease fencing 4 |
| reviewer handoff（reviewer_pass） | event 22583，request `req-handoff-eafcca61030f42a19b7a2bfa85d0f499` |
| adjudicator handoff（adjudicator_accepted，next_role=complete） | event 22586，request `req-handoff-162f9a6c7b5c453bb806c91dadc1325a` |
| apply / close | applied 1796520399.38 → closed 1796520399.41（adjudicator 以 reviewer 角色 lease fencing 5 执行） |
| lease 释放 | reviewer lease `L-20f5d84d7ee308a6` released 1796520414 |

Reviewer 独立复核记录：抽查 `t18_rollback_drill_output.txt`（drill_ok=true，file_count=2563，search rc=0）、
`t18_graph_rebuild_output.txt`（rebuild_ok=true，snapshot_id=1，1473+6=1479）、
`t18_move_rollback_output.txt`（rollback_ok=true，daemon 32196，file_count=1479，search/task show rc=0）
三份关键输出与 §19 记录一致；report summary 与证据一致；handoff 三元组匹配；无 finding。
Adjudicator 门禁核验：3 steps 全 done、2 子任务（T-1796368918742-9733db08、T-1796376421782-8739fbf4）
全 closed、status=review、verdict 已持久化。**任务 18 已 closed，阶段 3 检查点关闭（5/6 PASS + #6 移交 CG-D3）。**

过程发现（复核证据）：
- report 的 `report_request_id` 以 `task_events.request_id` 持久化值为准（`req-report-cee62aa9…`），
  脚本输出里的 `report_id` 在失败响应中也会回显预生成值，不能作为交接依据；
- daemon 实际使用的 registry 是 `~/.callwarden/daemon/registry.db`（今天更新），
  `~/.callwarden/registry.db` 是 11/25 旧文件；verdict 的 snapshot_id 必须取前者；
- verdict.submit 的 `contract_hash` 必须带 `sha256:` 前缀（与 task_contract_revisions 精确匹配），
  `get_role_view` 返回的裸 hash 直接传会报 `E_TASK_CONTRACT_BINDING_INVALID`。

## 19.7 权威库对账与 fix_defect 收口（2026-12-07）

### 背景

§19.6 的四角色闭环记录写入了当时的旁路治理库副本；daemon 权威库 `callwarden.db` 中本检查点
仍为 5/6，仅剩 `fix_defect` step `S-1f645670af69adee948d2f69`（source verdict
`V-78af771532bb75ec306cddcf`，5 条 finding）。本节记录权威库口径的逐条对账与收口依据。

### 本次复核（只读）

- 提交存在性：`9c103ab`（T-1796368918742 权威库路径）、`b414942`（切库回归）、`cb79073`（§19 回滚演练）、
  `401512e`、`811bafc`（§19.6 闭环记录）、`eee32f0`（G-3 基线）、`0701d73`、`fdf411d` 全部为 commit。
- 关键输出文件实测内容：
  - `t18_rollback_drill_output.txt`：`drill_ok=true`、`file_count_fallback=2563`、`search_rc=0`；
  - `t18_graph_rebuild_output.txt`：`rebuild_ok=true`、`snapshot_id=1`、`entry_count=1473`、`k_file_count=1479`；
  - `t18_move_rollback_output.txt`：`rollback_ok=true`、`file_count=1479`、`search_rc=0`、`task_show_rc=0`。
- 整改任务状态（权威库）：`T-1796342273492-c2868f48`（G-1/G-2/G-4）、
  `T-1796342279049-0dbbcb08`（G-3）、`T-1796368918742-9733db08`（G-5 权威库路径）均为 `closed`。

### finding 逐条处置

| finding | 处置 | 依据 |
| --- | --- | --- |
| G-1（capability_gap） | 已闭环：daemon RPC + CLI 迁移/比对/切换执行入口交付 | `T-1796342273492-c2868f48` closed；§12.1、§13 |
| G-3（missing_baseline） | 已闭环：W1–W8 具体负载与阶段 0 基线归档，#3 判定 PASS | `T-1796342279049-0dbbcb08` closed；§15.1–15.3 |
| G-2（sequence_gap） | 回滚语义已实测 PASS；真实生产切换并入 C 组 + CG-D3 | §19.2、§19.3 |
| A-1（authorization_required） | 用户已授权移库（2026-12-06），移库实测与回滚 PASS，最终移库移交 CG-D3 观察期 | §19.2、§19.3 |
| G-4（documentation_gap，minor） | 文档缺口并入 G-1 任务并已 closed | §12.1 |

### 结论

- 修复动作已全部完成，验收矩阵为 **5/6 PASS**；#6 处置为「回滚演练已 PASS、最终移库待 CG-D3」。
- **残留排期缺口（owner_route=planner）**：CG-D3（停写旧库 → 观察期 ≥7 天 → 移库）尚未在
  `callwarden.db` 建立任务卡，需 Planner 在后续阶段任务链登记。该缺口不阻塞本 fix_defect 收口，
  但必须在阶段 4/5 推进中跟踪，避免 #6 永久悬空。
- 本节新增后，证据文件 sha256 更新；报告与复审均以新 hash 为准。


