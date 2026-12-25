# OBS003-R1-FOLLOWUP 治理链修复轮（R2）独立 Reviewer 评审记录

- 日期：2026-12-25
- 身份：wb-review2-obs003-4ed6f6f4 / inst-wb-review2-obs003-4ed6f6f4-20261225 / sess-wb-review2-obs003-4ed6f6f4-20261225-f5a95645 / custom-local:Sage-S2.1-Flash / reviewer
- 任务：T-1797386768943-4ed6f6f4；步骤：S-1797386768955-4f9582a4；派工：REQ15-OBS003-R1-FOLLOWUP-4ed6f6f4
- 背景：首轮 Reviewer PASS（V-f3e104729f8169e45bf0227d）后 Adjudicator 关单失败——reviewer_pass 之后并存两条 adjudicator_accepted（首条 step_id=null 触发 E_REVIEW_CHAIN_STEP_MISMATCH，补交对齐条后两条并存触发 E_REVIEW_CHAIN_AMBIGUOUS）。经主理人批准按方案 A 追加式修复：本 R2 对同一冻结代码独立重评，提交新 verdict + 新 reviewer_pass（step_id 对齐），旧事件全部保留。

## 1. 规则读取

- 候选树 AGENTS.md（角色边界 §1：Reviewer 独立核提交、只交 PASS/BLOCKED、PASS 交独立 Adjudicator；真相源优先级；关单门禁仅独立 Adjudicator 可 apply/close）。
- docs/roles/reviewer.md（prompt 来源、按动作加载、verdict 提交、§5 交接、禁止改实现/计划/历史证据/apply-close）。
- .agents/skills/cw-task-loop/references/role-protocol.md §4（统一 finding schema、owner_route 必填、daemon 3 字段契约）与 §5（reviewer_pass 路由三元组 reviewer→adjudicator→required）。

## 2. 冻结核验（全部通过）

- HEAD = a03632162a3c15d58d62ff1aa026b27c4788c6ba（等于派工单冻结值）；父提交 fc5c542d。
- git status --porcelain 干净（零输出）。
- git diff fc5c542d..HEAD --stat 仅 tests/test_architecture_doc.py，+207/-13。
- 文件 SHA-256：CRLF a75893c609cc110176973a73c81494fd035e569d108be80aa76aeafc095106f1、LF e65462953d5e1c99883b0e0c7b49f9bb07f55e8b578c264f892228594cb2fd1f，与派工单逐字节一致。
- 详见 00_frozen_verification_r2.log。

## 3. diff 独立判断（git show a0363216 全文已读）

- 结构化声明比对严格：定位「### 21 主分类设计」标题（_MAIN_CATEGORY_HEADING_RE）；主声明行解析 CLI/MCP/分类三数字（_MAIN_TOOL_DECL_RE）；21 行分类表逐行解析（_CATEGORY_ROW_RE，「—」按 0 计）；断言链=行数==标题分类数、行号 1..N 连续、三处主分类数一致、MCP 列求和==声明、另 4 处旁证声明（编号 2–5）全部==主声明、declared_mcp>0。缺失/矛盾/格式异常一律 AssertionError，无静默跳过。
- MASKING 判据：改绿后同一缺陷可再红——断言显式（精确相等）、独立（不依赖旧弱断言的 str in text）、单向（声明↔表格逐项求和，任何单侧篡改即失配）。负向测试（裸数字/5 种声明突变+删行/4 种表格突变）用 pytest.raises 验证 AssertionError 抛出，突变值从结构化解析动态取得，文档对齐后仍适用。
- 3 条负向测试真实覆盖文档突变：bare digit（无结构文本）、declaration mutation（主声明+4 旁证+删行）、table cell mutation（MCP 单元格+1/非法文本/删行/行号重复）。
- 已知刻意边界（与首轮 F1/F3 一致）：declared_cli(87) 不与 cli_sum(85) 比对、_OTHER_TOOL_DECL_RES[2] 括号内分类数不交叉核对——代码注释明示「本用例只门禁 MCP 工具数声明；CLI 漂移另作观察记录」，属范围刻意收窄，非断言缺陷。

## 4. 独立复跑（通过）

- 命令：候选树目录下 PYTHONPATH=C:/git_work CW_TEST_MODE=1 C:/Python314/python.exe -m pytest tests/test_architecture_doc.py --import-mode=importlib
- 结果：**21 passed in 0.65s**（Exit=0）。日志：02_pytest_r2.log。

## 5. 独立负向探针（通过）

- 自编脚本 03_independent_red_probe_r2.py（importlib 直载冻结测试模块，不经 pytest.raises 包裹），6 例自主设计突变：
  1. R2_1 裸数字无结构 → AssertionError（缺标题）
  2. R2_2 主声明 MCP 数 243→242 → AssertionError（声明与求和失配）
  3. R2_3 表格首行 MCP 单元格改「—」 → AssertionError（求和 227）
  4. R2_4 旁证声明第 5 处 243→250 → AssertionError（第 5 处与主声明失配）
  5. R2_5 表格第 2 行行号跳号 → AssertionError（行号不连续）
  6. R2_6 删除主分类标题 → AssertionError（缺标题）
- 结果 **6/6 真实转红**；末尾对 R2_2 不捕获，真实 traceback 冒泡（Exit=1）。日志：04_negative_mutation_red_r2.log。

## 6. F1–F4 逐条独立复核（全部沿用，非阻断）

- F1（warn, planner）：独立复数 server/tools/*.py @mcp.tool() AST=257 ✓；docs/architecture.md 5 处声明 243（L968/1015/1046/1053/1573）✓；21 行表 MCP 求和=243、CLI 求和=85、主声明 CLI=87 ✓。漂移 14 个工具属实；单文件白名单下非阻断，结论沿用。
- F2（warn, executor）：第 4 个 mutation 硬编码「17 分类」属实（tests/test_architecture_doc.py 负向样例）；未来文档对齐时该负例会因 assert old in real 构造失败而误报，失败方向保守不放行缺陷，非阻断，结论沿用。
- F3（info, executor）：_OTHER_TOOL_DECL_RES[2] 仅捕获工具数、declared_cli 与 cli_sum 未比对属实，系代码注释明示的刻意收窄，非阻断 nit，结论沿用。
- F4（info, planner）：executor/01_preflight_notes.md L29 确写「CLI 命令数逐行求和 87」，本人独立复算表格 CLI 求和=85，笔误属实；未影响代码/断言/回执，非阻断，结论沿用。

## 7. 结论

**PASS**——冻结产物核验、结构化断言严格性、独立复跑 21 passed、独立负向探针 6/6 真红、F1–F4 复核非阻断，全部独立完成。提交新 verdict（overall=pass）与 reviewer_pass 交接（step_id=S-1797386768955-4f9582a4 对齐），交独立 Adjudicator 最终裁决（由主理人派工）。
