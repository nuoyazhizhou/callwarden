# Executor 开工预检记录（OBS003-R1 后续）

- dispatch_id: REQ15-OBS003-R1-FOLLOWUP-4ed6f6f4
- task_id: T-1797386768943-4ed6f6f4
- step_id: S-1797386768955-4f9435d4（步骤 #0 fix）
- canonical 治理根: C:/git_work/callwarden（HEAD fc5c542de6a7ac4de0edff89e46ed5b4e96ac0dc，git status 干净）
- 候选工作树: C:/Users/wanpi/.codex/worktrees/obs003-4ed6f6f4/callwarden（分支 codex/obs003-4ed6f6f4，HEAD fc5c542d，git status 干净）
- 工作区绑定: workspace_id=1, workspace_instance_id=4baea3ff12c2ea5c
- cw 版本: callwarden 0.3.23
- L0 宿主工具: Read/Edit/Write/Bash 读写与 shell 齐备
- L1 治理通道: CLI `cw` + daemon HTTP RPC（HttpDaemonRpcClient，经 mTLS 本地 manifest 解析 endpoint）
- daemon Role Prompt Bundle: `cw task prompt T-1797386768943-4ed6f6f4 --format llm`
  - task_contract: TC-T-1797386768943-4ed6f6f4 r1 sha256:4f00667b1c469730bac28c39d77535d4682d6fc20fc2ac836d0e994d86ebdf01
  - role_contract: rcr-T-1797386768943-4ed6f6f4-executor-r1 sha256:2ea2a4c431caacf14557b3fff0e391320ce1275324bacf08ba4a4eb4012f12ac
  - prompt_template_id: cw.aprime.executor.startup.v1, prompt_hash: 59A459F7786097C671D48FBEEC6E361C12D7A95BDEC4E3722169D68D5D6A73F6
  - routing: READY / CLAIM / claim_current_step, identity_policy=legacy_identity_v1
  - authorization.lease_role: implementer, lease_required=true, fencing_required=true
- 现场快照: `cw daemon publish 4baea3ff12c2ea5c C:/Users/wanpi/.callwarden/callwarden.db` → snapshot_id=e66fb017e64f6344（与 Phase 0 一致）

## 磁盘原件独立复核（关键事实）
1. `server/mcp_server.py` 中 `@mcp.tool()` 正则计数 = 0（工具已迁移到 `server/tools/*.py`）。
2. `server/tools/*.py` AST 精确统计 decorated `@mcp.tool()` 函数 = 257（与 `tests/test_category_source.py::test_mcp_tool_count_257`、`docs/mcp_tools.md` 声明 257 一致）。
3. `docs/architecture.md` 5 处声明 243：
   - L968 主分类段落：`Call Warden 把 87 个顶层 CLI 命令和 243 个 MCP 工具按功能聚合为 21 个主分类`
   - L1015：`243 个 @mcp.tool() 全量审计`
   - L1046：`**决策**：243 个 MCP 工具的命名保持不变`
   - L1053：`（17 分类，243 工具）`
   - L1573：`- [MCP 工具参考](mcp_tools.md)：243 个工具详情`
   - L970-992 的 21 主分类表：MCP 工具数逐行求和 243、CLI 命令数逐行求和 87，内部自洽。
4. 漂移观察：**docs/architecture.md 243 vs 代码 257（14 个工具历史漂移）**；因本卡硬线白名单只允许修改 `tests/test_architecture_doc.py`，不得改文档或 server/*，故本棒把该漂移作为事实记录，不通过放宽断言掩盖，也不越界修复；建议主理人另立文档对齐卡。

## 测试环境发现
- 候选树中直接按 `PYTHONPATH=C:/git_work CW_TEST_MODE=1 C:/Python314/python.exe -m pytest tests/test_architecture_doc.py -q` 会在 conftest 阶段报 `ImportError while loading conftest ... KeyError: 'callwarden.conftest'`。
- 根因：`conftest.py` 调 `_editable_rebind.rebind_callwarden_mapping()`，因 editable MAPPING 指向 `C:\git_work\callwarden` 与候选树不同，清除了 `sys.modules` 中所有 `callwarden.*` 项（含 pytest 刚写入的 `callwarden.conftest`）；pytest 9 随后 `sys.modules[importspec]` 触发 KeyError。
- 解决：加 `--import-mode=importlib`（仅测试调用参数，不改任何仓库文件），收集与执行正常，基线 18 passed。

## 范围与复杂度预检
- 单文件白名单 `tests/test_architecture_doc.py`，单步骤 fix，无 ownership 相交、无跨层改动、无 Contract 缺失；复杂度未超计划。
