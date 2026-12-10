# MCP 工具面收敛实施计划（执行记录）

> **状态**：P0/P1 已完成并推送；**P2 经用户决策跳过**。
> **执行日期**：2026-12-10
> **创建日期**：2026-12-10
> **基线 HEAD**：`81a10dbf`（工作区另有 6 个未提交账本改动 + 1 个未跟踪文件，本计划不触碰）
> **触发来源**：AOCI-CODE 对比分析（2026-12-10）+ `docs/reports/testcode-11-repo-analysis-2026-11-23.md` 借鉴 40/41/42
> **关联阻塞**：P1 账本脚本崩溃（连续 4 天未修），本计划 P0 阶段先解阻塞

## 一、背景与现状（已核实，非推测）

### 1.1 工具面现状

| 指标 | 实测值 | 来源 |
|---|---:|---|
| MCP 工具总数 | **257** | `tool_migration_matrix.json:total_tools` |
| 17 分类权威清单 | **257**（无重复无遗漏） | `server/tools/_categories.py` + `tests/test_category_source.py` |
| 工具模块数 | 13 | `server/tools/tools_*.py` |
| `get_` 前缀工具 | 77 | 工具名前缀统计 |
| `task_` 前缀工具 | 27 | 同上 |
| READ_ONLY / PROTECTED_MUTATION / GOVERNANCE_WRITE | 166 / 86 / 5 | matrix `op_class` |
| rust_native / task_rpc backend | 214 / 43 | matrix `current_backend` |

### 1.2 已存在但未生效的治理机制

- `CALLWARDEN_MCP_TOOL_PROFILE` 已实现（`server/tools/__init__.py:37-45`），四档 profile：
  `core` 91 / `graph` 101 / `task` 83 / `security` 45 / `all` 257。
- **两个硬伤**：
  1. `active_profile()` 默认返回 **`all`**（`__init__.py:52`），绝大多数会话仍暴露 257 工具，profile 形同虚设。
  2. 白名单是**模块级**（`_PROFILE_MODULES`），最细的 `security` 档仍有 45 工具，`core` 档 91 工具——相对 AOCI 全量 9 工具，粒度太粗。
- `docs/reports/testcode-11-repo-analysis-2026-11-23.md` 借鉴 40（2026-11-23）提出"补 3 个 alwaysLoad 工具"、借鉴 41 提出"审计只读工具隐式修复分支"——**至今未落地**（全仓 `server/` 无 `alwaysLoad`/`readOnlyHint` 字样）。

### 1.3 P1 阻塞（P0 阶段处理）

`python docs/testing/gen_test_cases.py --check` 抛 `ValueError: tool count fields disagree`（`gen_test_cases.py:167`）：

| 来源 | 工具数 |
|---|---:|
| `docs/testing/manifests/mcp/mcp_tools.json` | **248** |
| `tool_migration_matrix.json` / 源码注册 | **257** |

缺失 9 个工具（由提交 `8b269b4f` 于 12-04 加入源码与矩阵，fixture 最后冻结于 12-03 未同步）：

```
graph_model_project_create          graph_model_project_list
graph_model_repo_identify           graph_model_repo_list
graph_model_snapshot_build          graph_model_snapshot_refresh_overlay
graph_model_workspace_list          graph_model_workspace_register
graph_model_workspace_resolve
```

### 1.4 明确不做的方案：拆成多个 MCP server

理由（基于现状取证）：

- 257 工具中 214 个 `rust_native` + 43 个 `task_rpc` 共享**同一个 daemon** 与 workspace/lease/identity 状态；拆 4 个 MCP 就要起 4 个 server 进程，把单轨 fail-closed 变成跨进程一致性问题。
- 核心链路 `work_next_job → 查符号/影响面 → propose_patch → task_report_step → apply` 横跨 query/task/security 三域，拆开后 Agent 要手动传状态。
- AOCI 的 9 工具是**一个 server** 暴露 9 工具，优势来自工具本身少，不是 server 数量。

## 二、目标与非目标

### 目标
1. 解除 P1 账本阻塞，使 `--check` 通过（账本与当前 HEAD 自洽）。
2. 将 Agent 侧常驻工具面从 257 降到 3 个 alwaysLoad 工具 + 按需检索。
3. 在不改变 daemon 单轨、lease/identity/审计链的前提下收敛工具面。

### 非目标
- 不拆多个 MCP server，不改传输协议（stdio/HTTP 保持）。
- 不删除或重命名任何现有工具（合并阶段保留 alias）。
- 不改 87 个 CLI 命令的行为。
- 不引入 AOCI-CODE 作为运行时依赖（本计划只借鉴设计）。

## 三、阶段任务

---

### P0：解除 P1 账本阻塞（前置，必须先完成）

#### P0.1 准备隔离环境

- **阻塞项**：本机缺 `mcp` 包（`from mcp.server.fastmcp import FastMCP` 失败），`extract_mcp_tools.py` 依赖 `mcp` 官方客户端。
- **动作**：在隔离环境安装项目依赖（`pip install -e .` 或至少 `pip install "mcp[rich]>=1.28,<2"`）；核对 `requirements.txt:12`。
- **注意**：`extract_mcp_tools.py` 硬编码了旧机器的路径（`C:/Users/wanpi/AppData/Local/Temp/cw-acceptance/TP-06/...`）和 daemon sha256 pin；本机（`/c/Users/wiimu`）需通过 `CW_TP08M_RUN_ROOT` / `CW_TP06_DAEMON_EXE` 环境变量覆盖，**不得直接改脚本中的硬编码值**（那是冻结证据的一部分）。
- **验收标准**：`python -c "from mcp import ClientSession"` 成功。

#### P0.2 重冻结 `mcp_tools.json` 到 257

- **target_file**：`docs/testing/manifests/mcp/mcp_tools.json`
- **工具**：`tests/acceptance/inventory/mcp/extract_mcp_tools.py`（真实子进程 wire，非进程内 manager）
- **动作**：用 `extract_mcp_tools.py` 从当前源码重新提取 257 工具的 stdio wire 清单，覆盖 fixture；校验 9 个 `graph_model_*` 工具已包含、`tool_count=257`、`duplicate_names=[]`。
- **验收标准**：
  - `mcp_tools.json` 的 `tool_count` == 257
  - 9 个缺失工具全部在 `tools[].name` 中
  - `source_revision` 更新为当前 HEAD
- **禁止**：手工往 JSON 里补 9 条条目（会丢失真实 wire 的 description/inputSchema，且不可复现）。

#### P0.3 按当前 HEAD 重生三账本并复验

- **target_files**：`docs/testing/TEST_CASES.md`、`docs/testing/STATIC_AUDIT.json`、`docs/testing/SKIP_SITES.json`
- **工具**：`python docs/testing/gen_test_cases.py`（不带 `--check`）
- **验收标准**：
  - `python docs/testing/gen_test_cases.py --check` 退出码 **0**，无 "Generated content differs"
  - 账本 `supplied_source_revision` == 当前 HEAD（8 位短哈希）
  - 顺带修正 `docs/testing/TESTING_PLAN.md:129` 的 `7656` → `7658`（笔误，其余文档与账本均为 7658）
- **注意**：工作区已有 6 个旧账本改动（基于 `25bc3779`）；重生前先备份到 `/e/tmp/`，重生后确认旧改动被新内容正确覆盖，不丢历史证据。

---

### P1：alwaysLoad 元数据 + 只读路径审计（极小改动）

> 对应借鉴 40/41，团队 11 月已提出未落地。

#### P1.1 给 3 个核心工具加 alwaysLoad

- **target_files**：
  - `server/tools/tools_task.py:286` `work_next_job`
  - `server/tools/tools_query.py:55` `search_symbols`（或 `get_symbol`）
  - `server/tools/tools_summary.py:222` `blast_radius`
- **动作**：给这 3 个 `@mcp.tool()` 注册加 `_meta["anthropic/alwaysLoad"] = true`（FastMCP 写法需在实际改动时确认具体参数位置；若 FastMCP 版本不支持，则改为在 `register_all()` 后对 `mcp._tool_manager` 的 tool 对象补 `_meta`，并加测试锁定）。
- **验收标准**：
  - `list_tools` 响应中这 3 个工具带 `_meta.anthropic/alwaysLoad = true`
  - 其余 254 个工具不带该标记
  - 新增测试 `tests/test_mcp_alwaysload_meta.py` 覆盖
- **不声明 outputSchema**：输出随 `format` 多变，静态 schema 不真实；声明后遵守规范的客户端会把 `structuredContent` 当权威结果（团队分析已记此坑）。

#### P1.2 只读工具隐式修复分支审计

- **范围**：matrix 中 166 个 `READ_ONLY` 工具。
- **动作**：审计是否存在隐式重建/修复/quarantine 分支；若存在，`readOnlyHint` 不成立。
- **验收标准**：产出审计报告（`docs/reports/readonly-tools-audit-2026-12-10.md`），列出有隐式写副作用的工具清单；不强行给这些工具标 `readOnlyHint=true`。

---

### P2：profile 从模块级升级到工具级白名单（注册层改动，不动工具实现）

#### P2.1 复用 17 分类清单定义新 profile

- **target_file**：`server/tools/__init__.py`
- **动作**：保留 `_PROFILE_MODULES` 作为兼容映射，新增 `_PROFILE_TOOLS` 工具级白名单，数据直接引用 `server/tools/_categories.py:TOOL_CATEGORIES`（17 类 257 工具，已有测试保证无重复无遗漏）。

| 新 profile | 组成（按 17 分类 key） | 预计工具数 |
|---|---|---:|
| `recon`（新默认） | `query_search`(24) + `call_chain`(14) + `workspace_database` 只读子集 + `code_health`(12) | ~55 |
| `build` | `recon` + `task`(39) + edit safety（`audit_bootstrap` 子集）+ `collab`(6) | ~105 |
| `audit` | `recon` + `semgrep_defects`(18) + `coverage_ownership`(19) + `git`(6) + `security` 子集 | ~100 |
| `govern` | `task`(39) + `assignment_lease`(8) + `identity`(7) + `audit_bootstrap`(11) | ~65 |
| `all` | 全部 257（显式 opt-in） | 257 |

- **约束**：profile 只控制**注册面**，不得改变 daemon 侧任何门禁；`task`/lease/identity 的 fail-closed 校验与 profile 无关。

#### P2.2 默认 profile 从 `all` 改为 `recon`

- **target_file**：`server/tools/__init__.py:52` `active_profile()`
- **动作**：`raw = environ.get(..., "").strip().lower() or "recon"`。
- **兼容性**：保留 `all` 作为显式值；更新 `docs/mcp_tools.md`、`docs/agent-usage-guide.md`、`AGENTS.md` 中的 profile 说明。
- **验收标准**：
  - 不设环境变量时 `list_tools` 返回 ~55 个工具（recon）
  - `CALLWARDEN_MCP_TOOL_PROFILE=all` 时仍返回 257（不破坏旧契约）
  - 非法值仍 fail-closed（`tests/test_mcp_response_budget.py:161` 已有测试）
  - `tests/test_mcp_response_budget.py` 中 `test_active_profile_default_all` 相应改为 `recon`，并新增各档工具数断言

#### P2.3 集成产物验收

- 校验 24 平台集成产物引用的工具名在**默认 profile 下仍可见**：`work_next_job`、`file_symbol_content`、`propose_symbol_patch`、`task_report_step`。若不在 `recon` 档，需调整 profile 组成或明确要求 `build` 档。
- **验收标准**：`docs/reports/testcode-11-repo-analysis-2026-11-23.md` 借鉴 93 列出的集成产物清单在选定 profile 下全部可调用。

---

### P3：合并同类工具（成本最高，单独审批后才做）

> 本阶段改动面大，**不在本次审批范围**，仅列出方案供后续决策。

- `get_*` 77 个按资源合并为带 `action` 枚举的工具：
  - `symbol(action: info|location|content|history|list, ...)`
  - `call_graph(action: callers|callees|impact|chain|cycles|heatmap, ...)`
  - `guardrail(action: scan|check|list|add)`
- 预计 257 → 80~120 工具。
- **强制约束**：所有旧工具名保留为 alias，避免 CLI 与 24 平台产物失效；每合并一组跑一次集成产物验收。
- **风险**：参数 schema 变宽，LLM 选择难度可能上升；必须先做 A/B 验证再全量合并。

## 四、执行顺序与审批点

| 阶段 | 改动文件数 | 风险 | 审批要求 |
|---|---:|---|---|
| P0 解阻塞 | 3~5 | 低（账本重生成） | 本次审批 |
| P1 alwaysLoad + 审计 | 3~5 | 极低（加元数据） | 本次审批 |
| P2 profile 升级 | 2~4 + 文档 | 中（默认行为改变） | 本次审批，但需单独确认默认档选择 |
| P3 工具合并 | 20+ | 高 | **单独审批**，本计划不包含执行 |

**建议执行顺序**：P0 → P1 → P2 →（评估后决定是否 P3）。每阶段完成后跑一次 `--check` 与相关测试，全绿才进下一阶段。

## 五、全局约束与回滚

1. **全程不拆 MCP server**，daemon 单轨不变。
2. **P0 重冻结必须走真实 wire**，禁止手工编辑 JSON 补条目。
3. **P1/P2 改动前备份工作区**：当前有 6 个未提交账本改动和 1 个未跟踪文件，用 `git diff > /e/tmp/callwarden_tool_surface_backup_<ts>.patch` + 文件副本双备份。
4. **回滚点**：每阶段开始前打本地 tag 或记录 commit hash；P2 默认档改动若破坏集成产物，立即回退 `active_profile()` 默认值到 `all`。
5. **测试环境**：本机缺 `defusedxml`/`mcp`/`httpx`，P0.1 装依赖后才能跑 pytest；`cargo check --lib` 已可用（上次通过，273 警告）。
6. **不触碰** `.workbuddy/` 目录与既有 3 个历史 stash。

## 六、执行结果（2026-12-10）

### 已完成

- [x] **P0**（commit `a5035d2a`，已 push）：解账本阻塞。真实 stdio wire 重冻结
  `mcp_tools.json` 248→257（补 9 个 graph_model_*），修复 `tool count fields disagree` 崩溃；
  连带发现并修复第二层漂移——`cli_full_params.json` 残留已下线的 `graph build-from-c`
  （`3b7685c` 漏同步），233→232；按 HEAD `81a10dbf` 重生三账本，`--check` PASS，
  gate=STATIC_SETS_MATCH。
- [x] **P1**（commit `eca8d616`，已 push）：3 个核心工具
  （`work_next_job`/`search_symbols`/`blast_radius`）在 wire `_meta` 声明
  `anthropic/alwaysLoad`；新增 `tests/test_mcp_alwaysload_meta.py`（4 用例全过）；
  只读路径审计 166 个 READ_ONLY 工具本地写调用命中 0，报告见
  `docs/reports/readonly-tools-audit-2026-12-10.md`；账本随输入哈希变化重生。

### 用户决策跳过

- [ ] **P2**：**用户于 2026-12-10 决定跳过，不实现**。理由：
  1. P1 的 alwaysLoad 已解决核心上下文负担（3 工具常驻、254 延迟加载），
     正好对应团队分析"极小成本"建议；工具级 profile + 改默认收益递减、风险高。
  2. 核对发现原 `recon` 档设计有缺陷：集成产物依赖的 4 个工具分散在 5 个分类
     （`work_next_job`/`task_report_step`→task、`file_symbol_content`→query_search、
     `propose_symbol_patch`→diagnostics、`blast_radius`→semgrep_defects），
     原 recon 档不含 task/diagnostics/semgrep_defects，切换会破坏 24 平台 Agent 集成。
  无代码改动。

### 未纳入本次

- [ ] **P3**：工具合并，本次**不执行**，仅保留方案。

### 已知限制（非本次引入）

- TP-08M `test_startup_isolation_pins_daemon_binary` 断言旧机器 TP-06 daemon 路径；
  去 Rust 扩展后本机无该二进制，fixture 如实记录 `daemon_bin_sha256_expected=null`，
  该断言不再适用。已对比验证原 248 fixture 下另一条 `test_wire_count` 同样失败。
- daemon 侧 READ_ONLY RPC 无副作用未审计，暂不批量加 `readOnlyHint`。
- 原"顺带修正"的 `TESTING_PLAN.md` 笔误 `7656→7658` 在当前真值下不成立
  （去 Rust 扩展后 python 定义实际为 6536、skip 317），未改；整个当前态口径刷新
  属另一独立任务。
