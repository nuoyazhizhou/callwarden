# AC-R6-2 · CLI 指引：工具描述含 CLI 等价命令（cw task handoff）与 workspace 解析注意项（R8 观察项缓解）

- AC-id: AC-R6-2 / REQ-id: REQ15-GOVHANDOFF-R6（REQ-15）
- task_id: T-1797389604188-70a50884（dispatch REQ15-GOVHANDOFF-R6-IMPLEMENT-70a50884）
- 合同: TC-T-1797389604188-70a50884 rev1 sha256:9c3c01be899b4c75ee46fe7703c23d9ff29c3f21a82b14b83e9ceefa432b3eef
- run_revision: `52c7073c63842886839e4a545ad5461aec7354ab`（冻结 HEAD）
- code_revision: `fc5c542de6a7ac4de0edff89e46ed5b4e96ac0dc`（基线）
- branch: detached HEAD（tester 一次性例外树）
- 证据时间: 2026-12-25 06:55 – 07:00 -0800

## 2. 环境指纹

- OS: Microsoft Windows 11 家庭中文版 x64（LINKPLAY-SCM）
- Python: CPython 3.14.3（C:/Python314/python.exe）；pytest 9.0.2
- CW_TEST_MODE=1；PYTHONPATH=C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester;C:/git_work
- 执行工作区：C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester/callwarden
- 工作区 HEAD：`52c7073c63842886839e4a545ad5461aec7354ab`（= run_revision，git status --porcelain 为空）

## 3. 命令原文

```text
PYTHONPATH="C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester;C:/git_work" CW_TEST_MODE=1 \
C:/Python314/python.exe -m pytest --import-mode=importlib tests/test_mcp_tools_naming.py \
  --junitxml=<evidence_root>/reports/junit-batch1-canonical.xml -v
```

工具描述文本断言位于 `tests/test_mcp_tools_naming.py::test_task_handoff_rpc_isomorphism_and_registration`：

```python
doc = tools["task_handoff"]          # AST 解析 server/tools/tools_task.py 的 @mcp.tool() docstring
assert "cw task handoff" in doc
assert "workspace" in doc.lower() and "R8" in doc
```

## 4. 统计

- 批次 1（junit-batch1-canonical.xml）：collected=74 passed=73 failed=0 error=0 skipped=1 xfail=0；rc=0
- 本 AC required 节点 1/1 passed

## 5. 必需 nodeid 完成表（由 junit 解析脚本生成）

| nodeid | outcome |
|---|---|
| `tests.test_mcp_tools_naming::test_task_handoff_rpc_isomorphism_and_registration` | passed |

## 6. 关键输出

被测 docstring 原文（server/tools/tools_task.py @ 52c7073c，`task_handoff` 工具）：

```text
结构化交接：透传 daemon RPC task.handoff（append-only 治理账本）

CLI 等价命令：cw task handoff <task_id> --from-role <role> --outcome <outcome>
    --next-role <role> --next-action <action> --reason <reason>
    --independence-requirement <req> --request-id <uuid> --step-id <step_id>
    --report-request-id <req_id> --evidence-path <path> --evidence-hash <sha256>
    --agent-id <id> --agent-instance-id <inst> --session-id <sid>
    --model-id <model> --role <role> --lease-token <token> --fencing-counter <n>

Workspace 解析注意项（R8 观察项缓解）：MCP 经 daemon 权威路由直连
    task.handoff，由 daemon 按 task_id 的不可变 workspace binding
    （workspace_instance_id）定位任务，不依赖 CLI cwd 的 workspace
    解析，避免多项目共用 daemon 时的 workspace 误解析。
```

断言实测：`"cw task handoff" in doc` ✓；`"workspace" in doc.lower() and "R8" in doc` ✓（junit passed，无 failure/error 文本）。

## 7. 判读

- 结论：**PASS**
- 理由：工具描述同时包含 CLI 等价命令全文（`cw task handoff` 及参数序列）与 Workspace 解析注意项（含 R8 观察项编号与缓解说明），由 required 节点断言证实（判据 ②），批次零失败（判据 ③⑥）。

## 8. 附件指针

- reports/junit-batch1-canonical.xml（sha256 见 manifest）
- 原始日志 logs/batch1_raw.log
