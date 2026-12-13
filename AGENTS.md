<!-- tokenslim-context-start -->
# TokenSlim Project AI Context Pointer (AUTO-GENERATED)
# DO NOT EDIT THIS BLOCK MANUALLY - run `tokenslim workspace --inject` to update

Full TokenSlim workspace context lives in `.tokenslim-context.md`.
Read that file before local command generation, environment debugging, or build/test/VCS work.

Command policy:
- Run `tokenslim workspace --format llm` before diagnosing this project on a new machine/session.
- Use the `Detected Project Commands` section in `.tokenslim-context.md` as the source of truth.
- If raw build/test/VCS commands appear elsewhere in this file, execute their `tokenslim run <command>` equivalent from `.tokenslim-context.md`.
- Keep this pointer small to avoid duplicate context when multiple AI instruction files are read together.

<!-- tokenslim-context-end -->


# Call Warden Agent 规则（项目权威）

## 身份

Call Warden 为 AI Agent 提供符号、调用链、影响分析和任务治理。Python CLI、MCP 和监控是客户端，Rust `cw-daemon` 持有图谱和治理 authority。版本化工具清单见 [MCP](docs/mcp_tools.md) 与 [CLI](docs/cli_reference.md)。

## Agent 身份与技能选择协议

只读咨询可直接解释规则或来源。没有精确任务绑定时，按[共享协议](.agents/skills/cw-task-loop/references/role-protocol.md#governed-entry)区分只读咨询、未冻结的内部设计和实际派工。进入治理任务前，从 daemon 回读精确 `task_id`、workspace、Contract 与步骤。将角色来源、边界及交付方式写入首条工作记录。

```text
Role: <planner|executor|reviewer|adjudicator>
RuntimeRole: <legacy daemon role, if required>
Task: <task_id>
Skill: <skill_name 或 none>
Allowed: <本轮允许的动作和路径>
Forbidden: <本轮禁止的动作>
Handoff: <完成后交给哪个角色>
```

缺少治理绑定、适用 skill、真实身份或要求的租约时，按协议留痕并走内部修复或明确所需授权。标题、角色口头声明与聊天通知均不能替代绑定或正式交接。

### 角色边界

| 角色 | 职责及路由 |
|---|---|
| Planner | 冻结 scope、步骤、合同、验收、证据及回滚，维护自有任务树，交 Executor。 |
| Executor | 按冻结范围实施及修复，报告及交独立 Reviewer，越权或范围相交时走重规划。 |
| Reviewer | 核固定提交、证据和影响，只提交 PASS 或 BLOCKED。PASS 交独立 Adjudicator。 |
| Adjudicator | 核同版 verdict 及门禁，独立 apply/close 或附真实理由和证据退回。 |

[角色边界 §1](.agents/skills/cw-task-loop/references/role-protocol.md#1-角色边界)说明独立性、兼容 runtime 值与角色禁区。

### 启动与版本

只读[当班启动指南](#治理与角色协议任务系统权威改动前先读)及对应协议小节。Planner v1 为 **design-only**，daemon 声明 `planner_governance_v1` 前不可派工。

版本口径：上述指南只承载过程纪律，文件名与标题中的版本号不代表任务实际使用的模板。实际模板由任务 Role Contract
钉定的 `prompt_template_id`/`prompt_hash` 精确选择，以 daemon bundle 返回的 `contract.role_contract_prompt_template_id`、
`template.body_template_id`、`template.body_template_hash` 与 `template.manifest_hash` 为准；不得从本文件、指南文件名或
提交历史推断当前部署版本。基线默认绑定（`289dfa92`；默认值变更须同步本句）：CLI `cw task create` 与 daemon
`task.split` 默认钉 legacy `cw.aprime.*.startup.v1`；MCP `task_create` 旧默认只写 `prompt` 字段、缺
`prompt_template_id`/`prompt_hash`，不构成有效模板绑定，bundle 无法按 exact ID + hash 选模板而 fail closed。

> **Production prompt 来源（RP-09 cutover）：** 各角色启动模板与 `$cw-task-loop` 的 production prompt
> 唯一来源是 daemon 编译的 Role Prompt Bundle（RPC `task.prompt.compile`，capability
> `role_prompt_compiler_v1`）；模板正文只保留过程纪律与只读回退骨架，字段必须逐字取自 daemon。
> 首选路径为 CLI `cw task prompt <task_id> --format llm` 或 MCP `task_get_role_prompt(task_id)`（逐字输出
> `prompt.text` 与 bundle 结构化字段，`--format` 只改本地展示）；capability 未声明时，只有已取得
> **daemon 返回的 exact workspace instance ID** 才允许回落到只读
> `cw task next-action <task_id> --workspace-instance-id <instance-id> --json`，否则 fail closed。
> 禁止客户端 derive workspace（如 `derive_workspace_instance_id`）、本地渲染 production prompt，或回落
> Python Prompt Compiler / SQLite / PyO3 authority。

> **Legacy 模板维护策略：** `role_prompts/v1/legacy/` 下的历史模板被 manifest `content_sha256` 逐字节钉死
> （唯一 alias 例外 `executor_planner_startup_v1`），不可编辑、移动或删除，只用于重放历史 Contract；
> 唯一演进面是 `current/` 与 `system/`。修改 `current/` 模板必须同步更新 `manifest.json` 的
> `content_sha256` 与 `render_tests.rs` 的冻结 hash，并按 `bundle_tests.rs` 的 golden 重冻结流程重跑
> `role_prompt_assets_golden` / `role_prompt_validator` 测试；`role_prompts/v1/` 资产根下禁止新增未在
> manifest 声明的文件（`role_prompt_assets_no_undeclared_files_in_tree` 守卫）。

### Skill 选择规则

- G0 Recovery、Batch Creator、Independent Reviewer 及盲审用 `g0-experiment`，先读[实验协议](docs/design/g0-experiment-protocol-v1.md)及对应 workflow。
- 需求、设计、任务拆分和重规划用 `cw-planner-architect`，先核 binding、合同及 ownership。
- 已规划实现、整改与回归用 `cw-executor-senior-engineer`；无适用专用 skill 时按冻结合同选 `none`，禁止套用 G0。
- 独立只读审查使用 Reviewer 入口。skill 补充流程，权限及受保护动作仍遵守项目规则。

### 治理操作索引

| 当前动作 | 必读原节 |
|---|---|
| 绑定、状态、等待 | [进入治理](.agents/skills/cw-task-loop/references/role-protocol.md#governed-entry)、[状态 §2](.agents/skills/cw-task-loop/references/role-protocol.md#2-双层状态与等待)。`READY` 只表示可执行。 |
| 规划及整改 | [计划与双轨 §3](.agents/skills/cw-task-loop/references/role-protocol.md#3-计划重规划与双轨整改状态机)、[退回事务](.agents/skills/cw-task-loop/references/role-protocol.md#return-transaction)。`atomic_hotfix` 为 design-only。 |
| 审查与裁决退回 | [Finding §4](.agents/skills/cw-task-loop/references/role-protocol.md#4-review-的完整范围与统一-finding-schema)、[退回来源](.agents/skills/cw-task-loop/references/role-protocol.md#adjudicator-return-provenance)。 |
| 正式交接与决策升级 | [Handoff §5](.agents/skills/cw-task-loop/references/role-protocol.md#5-结构化交接与人机分离)、[决策 §6](.agents/skills/cw-task-loop/references/role-protocol.md#6-决策请求显示规范)。交接、verdict 与裁决使用完整 envelope，`task.report` 独立上报。普通咨询和状态更新显示事实即可。 |
| 命令与关单 | [命令 §7](.agents/skills/cw-task-loop/references/role-protocol.md#7-命令与已知坑windowspowershell)、[常规关单门禁](.agents/skills/cw-task-loop/references/role-protocol.md#normal-close-gates)。历史 verdict、证据和步骤只追加。 |

### Req 15 历史追溯

v1 三角色实施树（父任务 `T-1786983366974-8811ccec`）及完整分期清单见 `git show 456278faceca6224c7eb0c911503d63a8a0525b5:AGENTS.md` 中原「Req 15（原三角色基线）治理实施任务树」，以及 [冻结 v1 设计 §7](docs/design/cw-role-handoff-task-loop.md#7-分期交付) 和 [任务基线](docs/design/tasks.md)。现行四角色模型见 [v2 修订](docs/design/cw-role-handoff-task-loop-v2-amendment.md) 与共享协议。

## 默认工作规则（强制遵守）

1. **报告、提交与刷新**：`task.report` 成功后按“白名单 add → 含 task_id 的 commit → rev-parse → commit ledger → refresh”执行。仅对获准刷新的环境执行全量刷新，失败或暂缓须留痕。禁止用 SQL/旧 CLI 伪造成功。
2. **代码读取工具按场景分工**（避免 SQLite 跨进程锁冲突）：

   | 操作类型                                     | 当前（MCP 未激活/开发期）                                                                                        | MCP 激活后                                                                                                               |
   | -------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
   | 任务编排（task create/next/report/rollback） | **CLI** `cw task ...`                                                                                            | **CLI**（保持，写操作避免与 MCP 长连接撞锁）                                                                             |
   | 刷新数据库（refresh --all / 单文件）         | **CLI** `cw refresh ...`                                                                                         | **CLI**（保持，写操作）                                                                                                  |
   | 读文件内容 / 搜索代码 / 浏览目录             | **CLI** `cw file <PATH>` / `cw search <Q>` / `cw query <NAME> <FILE>`；IDE 内置 Read/Grep/Glob 作为降级          | **MCP** `file_read` / `file_grep` / `file_list`（只读，WAL 模式下与 CLI 写并发安全）                                     |
   | 符号内容 / 符号查询                          | **CLI** `cw symbol <QN>` / `cw callers` / `cw callees`                                                           | **MCP** `file_symbol_content` / `get_symbol` / `get_callers` / `get_callees`（只读）                                     |
   | 符号静态检查                                 | **CLI** `cw issues <QN>`（整合 Semgrep + Guardrail findings，按符号聚合）                                        | **MCP** `get_symbol_issues`（只读）                                                                                      |
   | 符号测试 case                                | **CLI** `cw tests <QN>`（`--build` 重建关联 / `--import` 导入 JUnit XML 为写操作走 CLI）；`--history` 查稳定性   | **MCP** `get_test_cases` / `get_tested_functions` / `get_test_coverage_summary` / `get_test_stability`（只读，WAL 安全） |
   | 变更-缺陷关联                                | **CLI** `cw evolution <QN> --defects`                                                                            | **MCP** `get_defect_correlation`（只读）                                                                                 |
   | 带符号上下文的文本搜索                       | **CLI** `cw grep <pattern...> [--fixed] [--limit N] [--include-all]`（默认过滤无符号行，多关键词空格分隔为 AND） | **CLI 保持**（依赖 rg 二进制 + `find_symbols_at_lines` 组合，非纯 db 查询；通用文本搜索用 MCP `file_grep`）              |
   | 规则匹配查询（get_applicable_rules）         | **CLI** `cw rule applicable`                                                                                     | **MCP** `get_applicable_rules`（只读）                                                                                   |

   **背景**：MCP Server 是 stdio 长连接，与 CLI 新进程并发时会触发 SQLite `database is locked`。已通过 `PRAGMA journal_mode=WAL` + `busy_timeout=5000` 缓解，但**写操作仍有 5% 撞锁概率**，故写操作永久走 CLI；只读操作在 MCP 激活后走 MCP（吃狗粮），未激活时走 CLI。

   **MCP 激活状态判断**：会话开始时若无法调用 `file_grep` 等 MCP 工具，则视为 MCP 未激活，全部走 CLI。MCP 激活由用户手工配置，不在 AGENTS.md 中自动判断。
3. **治理任务必须登记**：通过 `cw task create` 或 `cw task split` 建单并核对 daemon 绑定后再开展受治理工作。纯只读咨询见[绑定分流](.agents/skills/cw-task-loop/references/role-protocol.md#governed-entry)。

   主任务是工作线程，交付、BLOCKED 与整改追加 step/event/reply。独立 ownership/scope 才挂子任务。通过 `cw task split --plan plan.md <parent_task_id>` 或 `cw task create --parent-id <task_id>` 挂载，禁止 Python 直连 `CodeGraphDB.task_create(parent_id=...)` 绕过治理。

4. **大任务先拆步骤**：涉及 3 个以上文件或 5 个以上步骤时先核可验收步骤和逐步白名单。禁止用子任务代替同一任务内的 `fix_defect`。
5. **开发监控**：长时间开发在已获准刷新数据的工作区使用 `cw --watch`。
6. **读不锁，写才锁**（CLI 锁优化原则）：所有只读命令（查询/搜索/统计/分析类）不得触发数据库写操作，只有写命令（refresh/task next/report/apply/close/rule sync 等）才允许持有写锁。

   - **只读命令跳过 workspace 激活**：CLI 启动时默认会执行 `register_workspace` + `set_active_workspace`（UPDATE workspaces 写操作）。只读命令通过 `_is_readonly_command()`（子命令模式）或 `_is_readonly_args()`（flag 模式）识别后跳过此写操作，避免被 MCP Server 写锁卡住。
   - **set_active_workspace 内部短路**：即使写命令进入此方法，若目标 workspace 已是 active，直接返回不写（`is_active == 1` 短路）。
   - **busy_timeout=5000**：写命令遇到锁时最多等 5 秒（非 30 秒），超时后抛 `sqlite3.OperationalError`，由上层捕获并打印 `errors.db_locked` 友好提示（"数据库正忙，请几秒后重试"），exit code 2。
   - **只读/写命令分类**：详见 [TOOLS.md](TOOLS.md) 的"只读/写命令分类"小节。

7. **任务关闭必须基于实际核实**（强制）。按 [常规关单门禁](.agents/skills/cw-task-loop/references/role-protocol.md#normal-close-gates) 逐卡读回 daemon：`pending`、`blocked` 和没有有效 `step_resolved` 的失败步骤阻塞常规关单，步骤的 `result` 说明不能解除阻塞。无步骤的任务仍须核验客观交付证据；父任务须确认子任务均已 `closed`。只有独立 Adjudicator 可凭真实身份、有效 verdict、证据、租约和 fencing 完成正式 `apply/close`。禁止直接用 SQL 或脚本改状态。

## 真相源优先级

1. **本文件（AGENTS.md）** — 所有 AI 工具的权威入口
2. **代码本身** — 实现即真相
3. **docs/** 目录下的文档
4. **当前对话上下文**

## 项目简介

生产路径为 Python CLI/MCP → Rust daemon → SQLite。Python 包要求 **3.10+**，Windows 本仓命令工具链见 [§6.3](docs/agent-lessons.md#63-windows--wsl--powershell-命令行约定)。tree-sitter 解析和图谱计算在 `rust_ext/`；`db/` 保留 Python 兼容、测试及 schema 源，默认生产 wheel 排除。活动图谱、治理库、工具链库与注册表分开读回，详见[工作区与数据源](docs/agent-lessons.md#workspace-source-readback)。

## 工具参考

符号级 callers/callees/call-chain/impact/symbol 用 cw。文件全文、目录浏览和编辑可使用 IDE。参数与工具选路见 [TOOLS.md](TOOLS.md)。

## 代码规范

按任务查阅[工程规范](docs/agent-lessons.md#engineering-conventions)和[质量门禁 §6.8](docs/agent-lessons.md#68-代码质量与测试规范)。

## 工作流程

[MCP、CLI 与语言扩展入口](docs/architecture.md#扩展指南)按现行 Rust handler/解析器与 Python 客户端分工。新增功能同步生成文档和测试。

### 任务 reopen 机制

当前 CLI 和 daemon 入口见[按入口区分的 reopen 行为](docs/architecture.md#task-reopen-paths)。挂载子任务与手动 reopen 后均应回读相关卡片的实际状态。

## 重要注意事项

**候选验收与共享发布**。构建、隔离测试和 Reviewer 审查固定提交及产物，即可验收候选；安装、重启和切换共享 runtime 需要另行明确授权及维护窗口。验收或治理卡片本身不授权发布。发布前后核对产物、运行进程、回滚、数据路由和守卫回执，见 [共享 Runtime 发布](TOOLS.md#shared-runtime-release)。

[经验教训 §6](docs/agent-lessons.md#重要注意事项)保留规则 1–49。每次开始先读[项目基础 §6.1](docs/agent-lessons.md#61-项目基础)，再按当前动作查[阅读索引](docs/agent-lessons.md#operation-reading-index)。原规则编号及引用始终适用。

## 文档索引

### 治理与角色协议（任务系统权威，改动前先读）

- [Planner v1](docs/role-loop-templates/Callwarden%20无人值守循环启动模板：Planner%20v1.md)（design-only）、[Executor v4](docs/role-loop-templates/Callwarden%20无人值守循环启动模板：Executor%20v4.md)、[Reviewer v4](docs/role-loop-templates/Callwarden%20无人值守循环启动模板：Reviewer%20v4.md)、[Adjudicator v4](docs/role-loop-templates/Callwarden%20无人值守循环启动模板：Adjudicator%20v4.md)
- [共享角色协议](.agents/skills/cw-task-loop/references/role-protocol.md)按动作定位。可移植 `callwarden-alm` 角色包只加载当班角色和共享派工规程，见[加载路径](.agents/skills/cw-task-loop/references/role-protocol.md#governed-entry)。
- [需求基线](docs/design/requirements.md)、[四角色修订](docs/design/cw-role-handoff-task-loop-v2-amendment.md)与[历史追溯](#req-15-历史追溯)按需查阅。

### 使用与开发文档

[README](README.md) · [快速开始](docs/quickstart.md) · [架构](docs/architecture.md) · [部署](docs/deployment.md)

## Call Warden 自动沉淀规则

<!-- CALLWARDEN_RULES_START -->
<!-- 自动同步区域，请通过 cw rule sync 更新，不要手改 -->
<!-- CALLWARDEN_RULES_END -->

<!-- cw-agent-rules:start -->
<!-- 由 cw rule sync-agents-md 自动维护，请勿手改 -->
- **no-bare-except**: 禁止裸 except（应捕获具体异常类型）
- **no-print-in-lib**: 库代码禁止 print 调试输出（应使用 logger）
- **no-todo-in-commit**: 代码提交不得包含 TODO/FIXME 占位（P0 质量门槛）
<!-- cw-agent-rules:end -->








