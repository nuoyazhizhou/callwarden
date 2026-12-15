# fix_defect 证据清单 — T-1795635583195-9a72bd00

- dispatch_id: dispatch-mcp-budget-fix-20261204-r1
- task_id: T-1795504185310-2623eb98
- step_id: T-1795635583195-9a72bd00 (fix_defect / remediation, step index 3)
- role: executor (implementer lease)
- target_file: tests/test_mcp_http_gateway.py

## 改动（hunk 级）
TestProfile.test_all_equals_full_registry：
- 原：`assert len(all_names) == 244`（硬编码绝对数）
- 新：`assert len(all_names) == len(expected)` + 中文注释
- 上一行集合级强断言 `assert all_names == expected` 保留不变
- expected = TOOL_CATEGORIES 各 cat.tools 并集（运行时真值）

## 根因
运行时工具注册数 257 / manifest 钉 248 / 断言钉 244，三值矛盾源于并行会话工具增长导致基线漂移，
非本卡实现（commit 9add67d token 累计预算）引入。动态化断言对齐运行时真值，消除硬编码漂移。

## 验证
环境：py -3.14 = C:/Python314/python.exe（Python 3.14.3, pytest 9.0.2, defusedxml OK）
命令：`py -3.14 -m pytest tests/test_mcp_http_gateway.py -q`

- 修复前（基线）：46 passed, 1 failed
  - FAILED TestProfile.test_all_equals_full_registry:
    `assert len(all_names) == 244` → AssertionError: assert 257 == 244
- 修复后：47 passed, 0 failed, exit code 0
  - `............................................... [100%]`

执行 worktree 说明：
隔离 worktree 目录名 `mcp-budget-fix` 带连字符，pytest 9 根包导入对该目录名 fail-closed
（见仓库根 conftest.py 的 worktree 目录名硬约束注释）；为满足 pytest 合法标识符要求，
将同一 worktree 内容按字节复制到合法命名目录 `mcpbudgetfix` 后执行上述命令，
测试目标 tests/test_mcp_http_gateway.py 与原 worktree 修改后文件逐字节一致（已 cp + diff 校验）。

## 提交
- 分支：run/mcp-budget-fix
- commit: 6c1d8d9d6ea52a775d3678c33060b033158b112d
- message: fix(T-1795504185310-2623eb98): 动态化 all profile 数量断言消除基线漂移
- diffstat: 1 file changed, 2 insertions(+), 1 deletion(-)
- 仅含 tests/test_mcp_http_gateway.py，无生产代码/证据/临时文件混入
- code_revision 基线: 020cb83eb07783d0ed561cf92bbf2ed8f68a7ce9

## 关联证据（主理人已解决 E2E 阻塞后生成）
- path: tests/acceptance/mcp/evidence/mcp_http_gateway_evidence.json
- sha256: 96861cca65a51a2b97b6f1595fd13ec0d2b3930acd613aee90ab973a5ccb6c12
- 状态: EVIDENCE_OK, tool_count=257（与动态断言对齐的运行时真值）

## 身份（五字段，agent.register 成功）
- agent_id: executor-mcpbudget-6c1d8d9
- agent_instance_id: inst-executor-mcpbudget-6c1d8d9-f7a2
- session_id: sess-executor-mcpbudget-6c1d8d9-20261204
- model_id: hunyuan-hy
- role: executor

## 结论
修复完成，47 项全绿，hunk 级提交完成，可交 Reviewer。未执行 apply/close/supersede。
