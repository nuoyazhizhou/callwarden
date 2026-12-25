# 独立 Reviewer 审查报告（OBS-003 R1 相邻观察后续）

- dispatch_id: `REQ15-OBS003-R1-FOLLOWUP-4ed6f6f4`
- task_id: `T-1797386768943-4ed6f6f4`
- step_id: 实施棒覆盖 #0 `S-1797386768955-4f9435d4` 与 #1 `S-1797386768955-4f9582a4`（当前 daemon 投影 `review_pending`，`step_id=null`，reviewer assignment `A-65eea48f4b1b90a16e5d45da`）
- 结论: **PASS**（无 🔴 blocker；🟡 suggestion 2 条、💭 nit 2 条，均非阻断）
- 治理交接: `reviewer_pass`（daemon 权威路由 `reviewer → adjudicator`）；按派工计划下一棒=**独立 Tester**（由主理人派工）

## 1. 独立性与版本核对

| 项 | 实测 | 判定 |
| --- | --- | --- |
| Executor 身份 | `wb-exec-obs003-4ed6f6f4` / `inst-wb-exec-obs003-4ed6f6f4-20261225` / `sess-wb-exec-obs003-4ed6f6f4-20261225-7f3a9c` | 基线 |
| 本人身份 | `wb-review-obs003-4ed6f6f4` / `inst-wb-review-obs003-4ed6f6f4-20261225` / `sess-wb-review-obs003-4ed6f6f4-20261225-9d3b71c2` / `Tencent Hunyuan Hy` / `reviewer` | 全新独立 instance + session，与 Executor 及已登记代理均不同，未参与实现 |
| 候选树 HEAD | `a03632162a3c15d58d62ff1aa026b27c4788c6ba` = 冻结 `code_revision` = `run_revision` | 一致 |
| 工作树状态 | `git status --porcelain=v1` 空 | 干净，只读复用未改动 |
| 改动范围 | `git diff --stat fc5c542de6a7ac4de0edff89e46ed5b4e96ac0dc HEAD` = `tests/test_architecture_doc.py | 220 +++...` (207+/13-) | 单文件白名单内，无越界 |
| 内容 SHA-256 | 工作树 CRLF `a75893c609cc110176973a73c81494fd035e569d108be80aa76aeafc095106f1`；LF `e65462953d5e1c99883b0e0c7b49f9bb07f55e8b578c264f892228594cb2fd1f` | 与冻结值逐字节一致 |
| 合同与快照 | Task `TC-T-1797386768943-4ed6f6f4` r1 `sha256:4f00667b...`；Role `rcr-T-...-reviewer-r1` `sha256:3e8debc9...`；`role_view.get` `view_manifest_hash=7f0c432516d73effd87188de53d9d1e3fd92b1f562d3ee00e238617e4b417af0`；现场 `cw daemon publish` → `e66fb017e64f6344` | 一致 |
| 证据清单 | daemon 绑定 `11_evidence_manifest_v2.json` SHA-256 `d381e883037a5101367949170e615ab732b7d8c4231518ab65c28a1ce56dd82d`（canonical 可读副本与主本一致）；最终增量 `15_evidence_manifest_v3.json` SHA-256 `afa3a58ebef98d95c82bacbcd0f3c66efb55a4793d60bc7498e6448fa4b51820`；v3 内 18 件逐一复算 size+SHA-256 全匹配 | 通过 |
| 白名单/凭据 | 无合并/推送/部署；树外证据与脚本扫描无真实租约 token 落盘，仅保留脱敏 `lease_id`/fencing；daemon `lease_status` 确认 Executor 租约 `L-32ca3f61f23b8ecc` 已 released | 通过 |

## 2. 核心裁决：结构化断言强度与「243 vs 257」口径冲突

### 独立核实的事实
- `server/mcp_server.py` 中 `@mcp.tool()` 字面计数 = **0**；`server/tools/*.py` AST 精确装饰函数计数 = **257**；`tests/test_category_source.py::test_mcp_tool_count_257` 独立复跑通过；`docs/mcp_tools.md` 正文声明 257（另有历史讨论小节仍含 243）。
- `docs/architecture.md` 5 处声明及 21 主分类表 MCP 列求和均为 **243**；段落声明 87 个顶层 CLI 命令，表格 CLI 列求和实为 **85**。
- 冻结 Task Contract r1 `allow_edit_scope.files` 仅含 `tests/test_architecture_doc.py`；`acceptance_clauses=[]`；基线与验收要求「新断言全过」。

### 代码强度复核
新实现以 `_MAIN_CATEGORY_HEADING_RE`、`_MAIN_TOOL_DECL_RE`、`_CATEGORY_ROW_RE`、`_OTHER_TOOL_DECL_RES` 定位声明行与 21 行主分类表，强制核对：
1. 标题/声明行/表格表头存在（缺失即 `AssertionError`，无静默跳过）；
2. 主分类数三处一致（段落 `declared_categories` == 标题 `heading_categories` == 表格行数）；
3. 行号严格等于 `1..heading_categories` 连续且无重复；
4. 主段落 `declared_mcp == mcp_sum`；
5. 其余 4 处声明每处 `matches` 非空且 `all(int(v) == declared_mcp)`；
6. `declared_mcp > 0`，表格求和复查。

未发现 `if is_err` 式 MASKING、`pytest.skip`、try/except 吞错或放宽断言；负向测试内 `pytest.raises(AssertionError)` 仅用于断言「必须失败」，不是掩盖生产断言。

### 口径冲突裁决（PASS）
卡片描述中的「与实际计数精确比对」与代码事实 257 存在字面张力，但在**冻结单文件白名单 + 新断言全绿 + 负向样例针对文档突变**三重约束下，Executor 选择的「文档结构化声明自洽比对」是唯一既严格又不越界的实现：
- 若按 AST 257 做跨层精确比对，当前 `docs/architecture.md` 243 必红，而文档与 `server/` 均在排除路径内，唯一能通过的办法是放宽/跳过断言——那将直接复辟弱检查，违背本卡目标；
- 本卡目标明确包含「补负向样例证明**文档突变**时断言必定报错」，指向文档内声明与结构化表格的精确一致性；
- Executor 未把 243 当作「通过证据」掩盖，而是在代码注释、v2 清单和最终摘要中如实登记 243 vs 257（14 个工具）与 CLI 87 vs 85 的历史漂移，建议另立文档对齐卡。

因此**不构成阻塞缺陷**，本棒判 PASS；漂移按非阻断相邻事项登记为 `owner_route=planner` 建议，由主理人/Planner 另立文档对齐卡闭环（见 findings F1）。

## 3. 独立重跑与突变转红

| 验证 | 命令 | 原始结果 | 证据 |
| --- | --- | --- | --- |
| 正向独立复跑 | `PYTHONPATH=C:/git_work CW_TEST_MODE=1 C:/Python314/python.exe -m pytest tests/test_architecture_doc.py -q --import-mode=importlib`（在候选树 HEAD `a036321...`） | `..................... [100%]`，`EXIT_CODE: 0`；`-v` 显示 `collected 21 items` / `21 passed in 0.62s` | `03_independent_pytest.log` |
| 真实 nodeid | `pytest --collect-only -q --import-mode=importlib` | `tests/test_architecture_doc.py: 21`（含 3 条新增负向测试） | 现场输出 |
| `importlib` 参数核实 | 不带该参数复跑 | 失败发生在 `ImportError while loading conftest ... KeyError: 'callwarden.conftest'`，早于任何测试收集；该参数仅改变 conftest/测试导入模式，不影响断言语义 | 现场输出 |
| 独立负向转红 | `PYTHONIOENCODING=utf-8 C:/Python314/python.exe reviewer/01_independent_red_probe.py`（自编探针，未复用 Executor 脚本） | 6/6 突变转红（R1 主声明 +1、R2 审计声明 +1、R3 表格 MCP 单元格 +1、R4 删表行、R5 仅裸数字、R6 删除第 5 处声明）；最后 R1 不捕获冒泡，真实 traceback 指向 `tests/test_architecture_doc.py:533 assert declared_mcp == mcp_sum`，`EXIT_CODE: 1` | `01_independent_red_probe.py`、`02_independent_red_probe.log` |
| 相邻测试 | `pytest tests/test_category_source.py::test_mcp_tool_count_257 -q --import-mode=importlib` | 1 passed | 现场输出 |

## 4. 覆盖矩阵（改动点 × 调用方 × 测试覆盖 × 缺口）

| 改动点（符号） | 调用方 / 上游 | 测试覆盖 | 缺口 / 未验证项 |
| --- | --- | --- | --- |
| `_category_table_lines` | `_parse_mcp_tool_count_declarations`、负向样例 | 3 条新增负例 + 独立 R4/R5 突变均触发 `AssertionError`（标题/表头缺失、行数变化） | 仅覆盖该章节第一张表；文档后续若出现第二张同名标题属未覆盖路径 |
| `_parse_mcp_tool_count_declarations` | `_assert_doc_mcp_tool_count_consistent`、3 条负向测试 | 5 处声明、主分类数三处、行号 1..21、MCP 声明↔表格求和；独立 R1–R6 全转红 | `declared_cli` 与 `cli_sum` 故意不比对（87 vs 85 漂移）；`_OTHER_TOOL_DECL_RES[2]` 的「17 分类」未交叉核对（F3） |
| `_assert_doc_mcp_tool_count_consistent` | `test_doc_mcp_tool_count_consistent` 及 3 条负向测试 | 正向全过；M5 裸数字 243 与 R5 均转红，证明弱存在性缺陷已消除 | 不校验文档声明与 AST 257 的一致性（受冻结白名单约束，F1） |
| `test_doc_mcp_tool_count_consistent` + 3 条负向测试 | pytest 收集器（图查询 `get_callers`/`get_impact` 返回 0 上游，属纯测试函数预期） | 21 passed（18 既有 + 3 新增） | 图证据局限：纯测试文件改动无生产符号，替代证据为完整 pytest 收集与执行、独立负向探针、`git diff --stat`；合同未要求图证据，不阻断 |

## 5. 全量 findings（非阻断；daemon 载荷逐条带 owner_route）

- **F1** 🟡 `owner_route=planner`｜相邻观察：docs/architecture.md MCP 工具数 243 vs server/tools/*.py AST 257（14 个工具历史漂移）；另 CLI 声明 87 vs 表格求和 85。事实：`server/mcp_server.py` 字面 0、AST 257、`test_mcp_tool_count_257` 通过、`docs/mcp_tools.md` 声明 257、`docs/architecture.md` 5 处及表格求和 243。根因：历史文档未随工具迁移更新。影响：本测试只能保证文档自洽，无法发现代码/文档跨层漂移。不阻断依据：冻结白名单仅 `tests/test_architecture_doc.py`，`acceptance_clauses=[]`，本卡负向目标为文档突变；若强求 257 必然改写排除路径或放宽断言。建议/关闭条件：主理人/Planner 另立文档对齐卡，扩展白名单至 `docs/architecture.md` 将 5 处声明与表格对齐 257（并厘清 CLI 87/85），在新卡中恢复「文档声明 vs AST 精确比对」门禁。
- **F2** 🟡 `owner_route=executor`｜建议：`test_doc_mcp_tool_count_rejects_declaration_mutation` 中第 4 个负例硬编码 `（17 分类，{declared_mcp} 工具）` 的「17 分类」。事实：源码 `re.search` 段硬编码字面量 17，当前 `docs/architecture.md` L1053 为「（17 分类，243 工具）」故全过；若未来文档对齐卡将分类数改写，该负例会因 `assert old in real` 构造失败而误报断言缺陷。影响：未来文档对齐时的脆弱负例。不阻断依据：当前冻结版本全过，且失败方向是保守报错而非静默放行。建议/关闭条件：在后续文档对齐卡中从 `_OTHER_TOOL_DECL_RES[2]` 动态提取分类数构造该负例，并复跑 21/21。
- **F3** 💭 `owner_route=executor`｜nit：`_OTHER_TOOL_DECL_RES[2]` 仅捕获工具数，未交叉核对该括号内的分类数与 21；`declared_cli` 已解析但当前未与 `cli_sum` 比对（属刻意设计，F1 记录 87 vs 85）。关闭条件：文档对齐卡解决 CLI/分类漂移后，按需加入这两项一致性断言。
- **F4** 💭 `owner_route=planner`｜nit：Executor 证据 `01_preflight_notes.md` L29 写「21 主分类表 MCP 工具数逐行求和 243、CLI 命令数逐行求和 87」，与独立复算及 v2 清单/负向探针实测 CLI 求和 **85** 冲突；属报告文字笔误，未影响代码与断言。关闭条件：后续归档/报告中以 85 为准（原件按分版不可变纪律保留，不覆盖前版）。

## 6. 治理投影与交接

- 写前 `cw task next-action` / `cw task governance-projection`：`lifecycle_status=review`、`workflow_status=review_pending`、`decision=READY`、`action=REVIEW`、`required_role=reviewer`、`step_id=null`、`review.state=pending`、`assignment=A-65eea48f4b1b90a16e5d45da (queued)`、`source_request_id=req-obs003-4ed6f6f4-s1-940c4cce8f52`；`review_input_snapshot.snapshot_id=e66fb017e64f6344`、`evidence_path=evidence/T-1797386768943-4ed6f6f4/executor/11_evidence_manifest_v2.json`。
- 租约凭据仅驻单一受控进程内存，用毕同身份 `lease.release`，脱敏登记 `lease_id`/fencing_counter。
