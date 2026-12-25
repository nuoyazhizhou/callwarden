# Executor 最终交付摘要（OBS003-R1 后续）

- dispatch_id: REQ15-OBS003-R1-FOLLOWUP-4ed6f6f4
- task_id: T-1797386768943-4ed6f6f4
- 步骤: #0 `S-1797386768955-4f9435d4` (fix)、#1 `S-1797386768955-4f9582a4` (test)，均 done
- 本人五字段身份: agent_id=`wb-exec-obs003-4ed6f6f4`, agent_instance_id=`inst-wb-exec-obs003-4ed6f6f4-20261225`, session_id=`sess-wb-exec-obs003-4ed6f6f4-20261225-7f3a9c`, model_id=`Tencent Hunyuan Hy`, role=`executor`

## 改动
- 唯一白名单文件：`tests/test_architecture_doc.py`（684 行，净增 196 行，未跨 800 软阈值）
- 替换 `test_doc_mcp_tool_count_consistent` 弱存在性断言为结构化声明比对：
  - `_category_table_lines` / `_parse_mcp_tool_count_declarations` / `_assert_doc_mcp_tool_count_consistent`
  - 定位 `### N 主分类设计` 标题、主分类段落 `Call Warden 把 87 个顶层 CLI 命令和 243 个 MCP 工具按功能聚合为 21 个主分类` 声明行、21 行分类表；严格核对主分类数（段落/标题/行数）、行号连续性 1..21、MCP 工具数声明 ↔ 表格 MCP 列逐行求和、全部 5 处 MCP 工具数声明互相一致；任何缺失/矛盾/单元格突变一律 AssertionError，无静默跳过。
  - 新增 3 条负向测试：`test_doc_mcp_tool_count_rejects_bare_digit_only`、`test_doc_mcp_tool_count_rejects_declaration_mutation`、`test_doc_mcp_tool_count_rejects_table_cell_mutation`。
- 候选树 HEAD: `a03632162a3c15d58d62ff1aa026b27c4788c6ba`（基线 `fc5c542de6a7ac4de0edff89e46ed5b4e96ac0dc`）
- 提交内容 SHA-256（LF 规范化）: `e65462953d5e1c99883b0e0c7b49f9bb07f55e8b578c264f892228594cb2fd1f`；工作树字节 SHA-256（CRLF）: `a75893c609cc110176973a73c81494fd035e569d108be80aa76aeafc095106f1`

## 验证
- 基线（落地前）：18 passed，`02_baseline_pytest.log`
- 正向（落地后）：`PYTHONPATH=C:/git_work CW_TEST_MODE=1 C:/Python314/python.exe -m pytest tests/test_architecture_doc.py -q --import-mode=importlib` = `21 passed`（18 既有 + 3 新增，零新增失败），`06_positive_pytest.log`；提交后复跑 `13_final_commit_verification.log` 同结果。
- 说明：候选树需 `--import-mode=importlib`，否则 `conftest.py` 的 `_editable_rebind` 会删除 pytest 刚写入的 `sys.modules['callwarden.conftest']` 导致 `KeyError: 'callwarden.conftest'`（见 `01_preflight_notes.md`）。
- 负向真实转红：`05b_negative_red_probe.py` 直接调用断言函数对真实文档内存突变，5/5 报 AssertionError 并以未捕获 traceback 退出 rc=1（`07_negative_mutation_red.log`）：
  - M1 主声明行 +1 → `主分类段落声明 244 个 MCP 工具，与表格逐行求和 243 不一致`
  - M2 审计声明行 +1 → `文档第 2 处 MCP 工具数声明 ['244'] 与主声明 243 不一致`
  - M3 表格 MCP 单元格 +1 → `主分类段落声明 243 个 MCP 工具，与表格逐行求和 244 不一致`
  - M4 删除表格一行 → `主分类表数据行数 20 与标题声明 21 个主分类不一致`
  - M5 仅裸数字 243 → `文档未找到 '### N 主分类设计' 标题`

## 治理回执
- 现场快照（每次 report 前 `cw daemon publish 4baea3ff12c2ea5c C:/Users/wanpi/.callwarden/callwarden.db`）: `e66fb017e64f6344`
- 步骤#0 report request_id: `req-obs003-4ed6f6f4-s0-799052587d6a`
- 步骤#1 首次 attempt 因绝对路径证据被 R1 读约定拒绝 `E_REVIEW_EVIDENCE_PATH_INVALID`（零状态推进、零钉扎），按证据分版不可变新建 v2 清单，将树外主本逐字节复制到可信根相对路径 `evidence/T-1797386768943-4ed6f6f4/executor/11_evidence_manifest_v2.json` 后恢复。
- 步骤#1 report request_id: `req-obs003-4ed6f6f4-s1-940c4cce8f52`；daemon 绑定证据清单 SHA-256 `d381e883037a5101367949170e615ab732b7d8c4231518ab65c28a1ce56dd82d`
- lease: `L-b5ca193df88f419f`（fencing 1）、`L-32ca3f61f23b8ecc`（fencing 2），均已以同身份 `lease.release` 释放；token 仅驻进程内存，未落盘/回显。
- daemon 最终投影：`lifecycle_status=review`, `workflow_status=review_pending`, `current_role=reviewer`, `next_role=reviewer`, `next_action=review_current_step`, `review.state=pending`, reviewer assignment `A-65eea48f4b1b90a16e5d45da` queued（source_request_id=步骤#1 report request_id）。下一棒=独立 Reviewer。

## 已知观察（未越界修复，建议另立文档卡）
1. `docs/architecture.md` 5 处与 21 主分类表均声明 243 个 MCP 工具，而 `server/tools/*.py` AST 精确计数 257（`server/mcp_server.py` 为 0），存在 **14 个工具历史漂移**；`docs/mcp_tools.md` 与 `tests/test_category_source.py` 已为 257。
2. `docs/architecture.md` 主分类段落声明 87 个顶层 CLI 命令，21 主分类表 CLI 列逐行求和为 **85**（2 个命令漂移）。本卡目标仅 MCP 工具数，CLI 未作门禁，仅如实记录。
