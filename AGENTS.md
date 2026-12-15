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

## 定位

Call Warden 为 AI Agent 提供符号、调用链、影响分析和任务治理：Python CLI/MCP 是客户端，Rust `cw-daemon` 持有图谱与治理 authority。生产路径为客户端 → Rust daemon → SQLite；Python 3.10+，图谱在 `rust_ext/`。符号级 callers/callees/call-chain/impact 用 cw，文件全文与编辑可用 IDE；参数与规范见 [TOOLS.md](TOOLS.md)、[工程规范](docs/agent-lessons.md#engineering-conventions)、[质量门禁 §6.8](docs/agent-lessons.md#68-代码质量与测试规范)。

## 身份、绑定与角色边界

只读咨询可直接解释规则；无精确任务绑定时按[共享协议](.agents/skills/cw-task-loop/references/role-protocol.md#governed-entry)区分咨询、未冻结设计与派工。进入治理任务前从 daemon 回读精确 `task_id`、workspace、Contract、步骤；首条工作记录写 `Role`/`RuntimeRole`/`Task`/`Skill`/`Allowed`/`Forbidden`/`Handoff`。缺绑定、skill、真实身份或租约时按协议留痕，走内部修复或明确授权；标题、口头声明、聊天通知不能替代绑定或正式交接。

角色边界（§1）：

| 角色 | 职责及路由 |
|---|---|
| Planner | 冻结 scope/步骤/合同/验收/证据/回滚与任务树，交 Executor；`planner_governance_v1` 未声明前 design-only，无原生派工。 |
| Executor | 按冻结范围实施/修复，报告后交独立 Reviewer；越权或相交走重规划。 |
| Reviewer | 独立于 Executor 核提交/证据/影响，只交 PASS/BLOCKED，PASS 交独立 Adjudicator。 |
| Adjudicator | 独立于 Executor/Reviewer，核同版 verdict/门禁，独立 apply/close 或凭理由/证据退回。 |

Reviewer、Adjudicator 须新独立 instance/session 与独立租约作用域。

## 启动、Prompt 来源与版本

只读当班指南 `docs/roles/<role>.md` 与协议原节。production prompt 唯一来源是 daemon 编译的 Role Prompt Bundle（RPC `task.prompt.compile`，capability `role_prompt_compiler_v1`）；首选 `cw task prompt <task_id> --format llm` 或 `task_get_role_prompt(task_id)`，逐字输出 `prompt.text`。capability 未声明时，仅凭 daemon 返回的 exact workspace instance ID 回落只读 `cw task next-action <task_id> --workspace-instance-id <instance-id> --json`，否则 fail closed；禁止客户端 derive workspace（`derive_workspace_instance_id`）、本地渲染/拼装 production prompt 或回落 Python Prompt Compiler/SQLite/PyO3 authority。

模板按 Role Contract `prompt_template_id`/`prompt_hash` 精确绑定，以 bundle 的 `contract.role_contract_prompt_template_id`、`template.body_template_id`/`body_template_hash`/`manifest_hash` 为准，不从本文件/指南名/提交历史推断。`role_prompts/v1/legacy/` 由 manifest `content_sha256` 逐字节钉死，仅供历史 Contract 重放，不可编辑/移动/删除；仅 `current/`、`system/` 可演进，改动同步 `manifest.json` hash、`render_tests.rs` hash 并重跑 golden；资产根禁未声明文件。

## Skill 选择与治理操作索引

Skill：G0 Recovery/Batch Creator/Independent Reviewer/盲审用 `g0-experiment`（先读 docs/design/g0-experiment-protocol-v1.md）；需求/设计/拆分/重规划用 `cw-planner-architect`（核 binding/合同/ownership）；已规划实现/整改/回归用 `cw-executor-senior-engineer`，无适用 skill 按合同选 `none`，禁套 G0；独立只读审查用 Reviewer 入口。skill 只补流程，权限与受保护动作仍遵守本文件。

| 动作 | 必读原节（[共享协议](.agents/skills/cw-task-loop/references/role-protocol.md)） |
|---|---|
| 绑定、状态、等待 | §1–§2；`READY` 仅可执行。 |
| 规划及整改 | §3 双轨/退回事务；`atomic_hotfix` design-only。 |
| 审查与裁决退回 | §4 Finding/退回来源。 |
| 正式交接与决策升级 | §5–§6；完整 envelope；`task.report` 独立上报；普通咨询/状态显示事实。 |
| 命令与关单 | §7、常规关单门禁；历史 verdict/证据/步骤只追加。 |

## 默认工作规则（强制遵守）

1. **报告、提交与刷新**：`task.report` 成功后在白名单 add、含 task_id 的 commit、rev-parse、commit ledger、refresh；禁止 `git add .`、未获准全量刷新或 SQL/旧 CLI 伪造；刷新失败/暂缓留痕。
2. **只读/写入纪律与锁策略**：客户端经 daemon 访问生产数据，并发仍有锁竞争/超时风险，不宣称零锁冲突；`busy_timeout=5000` 仅缓解。写操作（`cw task` 编排、refresh 等）走 CLI；只读查询 MCP 激活后走 MCP，否则走 CLI（含 `cw grep`、`cw rule applicable`）；MCP 激活以能否调用 `file_grep` 判断，映射见 TOOLS.md。
3. **治理任务必须登记**：用 `cw task create`/`cw task split` 建单并核对 daemon 绑定；仅独立 ownership/scope 挂子任务（`cw task split --plan ... <parent_task_id>` / `cw task create --parent-id <task_id>`），禁止直连 `CodeGraphDB.task_create(parent_id=...)`。
4. **大任务先拆步骤**：涉及 ≥3 文件或 ≥5 步骤先核验收步骤与白名单；禁用子任务代替同任务 `fix_defect`。
5. **开发监控**：长时开发在获准刷新区用 `cw --watch`。
6. **读不锁，写才锁**：只读命令不得写库（`_is_readonly_command()`/`_is_readonly_args()` 跳过 workspace 激活，`set_active_workspace` 已激活短路）；写命令 `busy_timeout=5000`，超时提示数据库正忙、退出码 2。
7. **任务关闭与受保护动作**：按共享协议 §7 常规关单门禁逐卡读回 daemon；`pending`/`blocked` 及无有效 `step_resolved` 的失败步骤阻塞关单，`result` 说明不能解除；无步骤任务须核客观交付证据，父任务须确认子任务均 `closed`。仅独立 Adjudicator 凭真实身份、有效 verdict、证据、租约、fencing 可执行 `apply/close`；禁止 SQL/脚本改状态或覆盖历史 verdict/证据/步骤。

## 真相源与工作约束

真相源优先级：AGENTS.md → 代码本身 → docs/ → 当前对话上下文。

- 工作区/数据源见[读回规则](docs/agent-lessons.md#workspace-source-readback)；Windows 命令见 docs/agent-lessons.md §6.3；[扩展指南](docs/architecture.md#扩展指南)按 Rust handler/解析器与 Python 客户端分工，新功能同步文档测试；reopen 见[按入口区分](docs/architecture.md#task-reopen-paths)并回读状态。
- [经验教训 §6](docs/agent-lessons.md#重要注意事项)保留规则 1–49 及原编号引用；先读[项目基础 §6.1](docs/agent-lessons.md#61-项目基础)，按动作查[阅读索引](docs/agent-lessons.md#operation-reading-index)。
- **候选验收与共享发布**：固定提交与产物的构建/隔离测试/Reviewer 审查即验收；安装、重启、切换共享 runtime 须另行授权及维护窗口，验收/治理卡不授权发布；发布前后核对产物、进程、回滚、数据路由、守卫回执（见 TOOLS.md）。

## 文档索引

### 治理与角色协议（任务系统权威，改动前先读）

- 当班指南：[Planner](docs/roles/planner.md)、[Executor](docs/roles/executor.md)、[Reviewer](docs/roles/reviewer.md)、[Adjudicator](docs/roles/adjudicator.md)；旧 `docs/role-loop-templates/` 仅留 README 跳转。
- [共享角色协议](.agents/skills/cw-task-loop/references/role-protocol.md)按动作定位，单独维护状态/信封/finding/退回/租约；`callwarden-alm` 只加载当班角色与共享派工规程（§1）。[历史追溯](docs/roles/history.md)存 Req 15 父任务、旧哈希与恢复出处。
- 使用与开发：[README](README.md) · [架构](docs/architecture.md)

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
