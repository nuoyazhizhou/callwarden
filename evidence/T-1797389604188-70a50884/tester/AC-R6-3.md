# AC-R6-3 · registry 一致性测试通过：MCP 工具命名/类别清单测试（test_mcp_tools_naming.py 或同域）不破

- AC-id: AC-R6-3 / REQ-id: REQ15-GOVHANDOFF-R6（REQ-15）
- task_id: T-1797389604188-70a50884（dispatch REQ15-GOVHANDOFF-R6-IMPLEMENT-70a50884）
- 合同: TC-T-1797389604188-70a50884 rev1 sha256:9c3c01be899b4c75ee46fe7703c23d9ff29c3f21a82b14b83e9ceefa432b3eef
- run_revision: `52c7073c63842886839e4a545ad5461aec7354ab`（冻结 HEAD）
- code_revision: `fc5c542de6a7ac4de0edff89e46ed5b4e96ac0dc`（基线）
- branch: detached HEAD（tester 一次性例外树）
- 证据时间: 2026-12-25 06:55 – 07:00 -0800

## 2. 环境指纹

- OS: Microsoft Windows 11 家庭中文版 x64（LINKPLAY-SCM）
- Python: CPython 3.14.3（C:/Python314/python.exe）；pytest 9.0.2（plugins: timeout-2.4.0, xdist-3.8.0, anyio-4.12.1）
- CW_TEST_MODE=1；PYTHONPATH=C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester;C:/git_work
- 执行工作区：C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester/callwarden
- 工作区 HEAD：`52c7073c63842886839e4a545ad5461aec7354ab`（= run_revision，git status --porcelain 为空）
- 漂移核对：`git diff --stat fc5c542d..52c7073c` 改动文件 = 合同 allowed_edit_scope（server/tools/_categories.py、server/tools/tools_task.py、tests/test_mcp_tools_naming.py）+ 本卡步骤内生成物同步（rust_ext/src/daemon/route_matrix.rs、scripts/gen_route_matrix.py、四个同域测试文件、deliverables/software-company/tool_migration_matrix.json）；无 scope 外改动。

## 3. 命令原文

```text
PYTHONPATH="C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester;C:/git_work" CW_TEST_MODE=1 \
C:/Python314/python.exe -m pytest --import-mode=importlib \
  tests/test_mcp_tools_naming.py tests/test_category_source.py tests/test_mcp_alwaysload_meta.py \
  tests/test_route_matrix_generation.py tests/convergence/test_m1_route_matrix.py \
  tests/test_coverage_manifest_script.py \
  --junitxml=<evidence_root>/reports/junit-batch1-canonical.xml -v

C:/Python314/python.exe scripts/gen_route_matrix.py --check    # cwd=tester 树根
```

## 4. 统计

- collected=74 passed=73 failed=0 error=0 skipped=1 xfail=0 deselected=0；rc=0
- gen_route_matrix.py --check：rc=0，输出「CHECK OK: 矩阵 JSON（258 工具）与 Rust mirror 条目段均与内存生成一致」

## 5. 必需 nodeid 完成表（由 junit 解析脚本生成；全列，含非通过项）

| nodeid | outcome |
|---|---|
| `tests.test_mcp_tools_naming::test_all_mcp_tools_have_docstring` | passed |
| `tests.test_mcp_tools_naming::test_no_duplicate_tool_names` | passed |
| `tests.test_mcp_tools_naming::test_tool_count_at_least_100` | passed |
| `tests.test_mcp_tools_naming::test_naming_prefix_conventions` | passed |
| `tests.test_mcp_tools_naming::test_category_comments_exist` | passed |
| `tests.test_mcp_tools_naming::test_cli_to_mcp_mapping_table_in_docs` | passed |
| `tests.test_mcp_tools_naming::test_python_syntax_ok` | passed |
| `tests.test_mcp_tools_naming::test_mcp_audit_report_exists` | skipped（环境性，见判读） |
| `tests.test_mcp_tools_naming::test_task_handoff_category_and_cli_mapping` | passed |
| `tests.test_mcp_tools_naming::test_task_handoff_rpc_isomorphism_and_registration` | passed |
| `tests.test_category_source.py` 全部 17 例 | passed |
| `tests/test_mcp_alwaysload_meta.py` 全部 4 例 | passed |
| `tests/test_route_matrix_generation.py` 全部 16 例 | passed |
| `tests/convergence/test_m1_route_matrix.py` 全部 7 例 | passed |
| `tests/test_coverage_manifest_script.py` 全部 20 例 | passed |

（逐条全表见 reports/batch1_nodeid_table.txt，共 74 行。）

## 6. 关键输出

- 基线已知红 `test_naming_prefix_conventions` 本轮 **passed**（R6 改动向 `_ALLOWED_PREFIXES` 增补 `graph_`/`query_` 前缀后转绿；该 known-red 不再存在，无 masking）。
- 唯一 skip：`test_mcp_audit_report_exists`，skip 原因「审计报告不存在，跳过: …\.mcp_audit.md」。`.mcp_audit.md` 非 git 跟踪文件（`git ls-files .mcp_audit.md` 为空，生成物），任何全新 worktree/clone 均无此文件；该节点**不在任何 AC 的 required 集**，属环境性 skip，非本次改动引入的失败。
- 与基线相比零新增失败：failed=0、error=0、collection_errors=0、deselected=0。

## 7. 判读

- 结论：**PASS**
- 理由：六条件逐条——① run_revision==HEAD（52c7073c）且工作树干净、code_revision 存在且改动文件与合同 scope 一致；② required 节点（本表 10 条 test_mcp_tools_naming + 4 个同域文件全量）全部 passed；③ failures=0/errors=0/collection_errors=0；④ required 集上 skipped=0/xfail=0（唯一 skip 不在 required 集）；⑤ deselected=0；⑥ rc=0 且 collected=74>0。gen_route_matrix --check 亦 rc=0。

## 8. 附件指针

- reports/junit-batch1-canonical.xml（sha256 见 manifest）
- reports/batch1_nodeid_table.txt（junit 解析脚本产物）
- logs/batch1_raw.log（原始 stdout）、logs/route_matrix_check.log
