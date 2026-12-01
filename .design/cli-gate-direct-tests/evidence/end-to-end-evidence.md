# T-1796102750284-57abfb81 · REQ-GATE-OBS-2A · 端到端验收证据

- 执行者：executor-gate-tests（callwarden-alm-executor / instance executor-gate-tests-s1）
- 实施基线：HEAD `2e8d991a67d56cd183947b2f1e19dface4a0ed08`（2e8d991）
- 交付 commit：`84fc7a13e912e43342ccfce81e3322ba9521fe3e`（仅 `tests/test_cli_governance_gate.py`，+90 行）
- Contract：TC-T-1796102750284-57abfb81 r1（卡 C1）；AC 对照：`.design/cli-gate-direct-tests/ac-map.md`
- 生成时间：2026-12-01 15:05 +0800

## AC-1：superseded 拒绝臂直接单测（executor 语义 × 两写通道）

- 用例：`test_gate_blocks_executor_on_superseded_task`（parametrize `action_label ∈ {lease acquire, task report}`；循环覆盖 `role ∈ {None, "executor"}`，共 4 组合）+ `test_gate_superseded_rejection_reads_blocking_reasons_list`（blocking_reasons 复数变体透传）。
- 构造：`_stub_daemon_client(projection={"workflow_status": "superseded", "blocking_reason": ...})`，直接 `import callwarden.cli.main` 调 `cli_main._governance_gate(...)`，无 daemon 端到端。
- 断言：`reason is not None`；`reason["code"] == "E_TASK_SUPERSEDED_WRITE_FORBIDDEN"`；`reason["workflow_status"] == "superseded"`；`action_label in reason["message"]`；`reason["blocking_reason"]` 透传单/复数两种形态。

【验证】`py -3 -m pytest tests/test_cli_governance_gate.py -q` → 全部 15 项 passed（退出码 0），对应源码锚 `cli/main.py` `_governance_gate` :16080-16085 superseded 臂。原始输出：本目录 `pytest-full-run1.txt`（全量环境内该文件零失败）+ 证据记录时点的目标文件单跑 15 passed。

## AC-2：reviewer / independent_reviewer 放行先于投影查询

- 用例：`test_gate_allows_reviewer_on_superseded_before_projection_query`。
- 哨兵：替身客户端 `call`/`call_with_autostart` 一旦被调用即 `queried.append(method)` 并返回 superseded 投影；stub 挂载于 `callwarden.server.daemon_client.HttpDaemonRpcClient`（与生产 gate 的 import 位置一致，`monkeypatch` 生效）。
- 断言：`role ∈ {reviewer, independent_reviewer}` × `action_label ∈ {lease acquire, task report}` 四组合全部返回 None，且 `queried == []`——证明 :16055-16057 的 role 本地短路先于 `task.governance_projection.get` RPC（若哨兵被触发，双重断言均失败）。

【验证】包含于上述 15 passed。

## AC-3：非 superseded 回归零变化 + 全量回归对账

- 既有 11 用例零修改（`git show 84fc7a1` 仅 +90 行新增，无既有行改动），单文件 15 passed 全绿。
- 全量 `py -3 -m pytest tests/ -q`（后台，1h16m）：**83 项 FAILED/ERROR**，分布于 28 个文件；**`tests/test_cli_governance_gate.py` 零失败**。完整清单见 `pytest-full-run1.txt`。

### 基线对账（失败与本次改动无关的论证）

1. 本次 diff 零生产代码改动（AC-4），生产代码与基线 2e8d991 完全一致；新增仅测试函数，其他测试文件的收集与执行不受影响（monkeypatch 为 function-scoped fixture，测试后自动还原）。
2. 独立复跑佐证：`pytest-standalone-repro.txt` —— 在不含本次用例的独立进程中，`test_task_close_gate.py` / `test_daemon_autostart_windows.py` 等失败同样复现。
3. 失败成因分类（抽样核实）：
   - `E_REPORT_EVIDENCE_REQUIRED`（test_task_close_gate / test_lease_gate_empirical / test_cli_task_lease_parity 等大头）：daemon task.report 现强制 evidence_path/evidence_hash（后继治理工作引入），历史用例未同步更新——daemon 策略演进导致的基线漂移；
   - `E_WORKSPACE_ROOT_REQUIRED`（test_task_create_parent_governance / test_task_create_workspace_binding 等）：cw CLI 收紧 workspace 根判定后的同类漂移；
   - 内容漂移：`test_daemon_autostart_windows`（refresh 脚本缺 `cmd.exe /c` 包装断言）、`test_coverage_manifest`、`test_http_governance_error_cutover`、MCP i18n / purity / convergence 系列（环境与清单漂移）。
4. 结论：83 项红均为已知历史基线红，与 REQ-GATE-OBS-2A 改动无关；本单不修别人用例（contract C1 校验归属明确禁止）。

## AC-4：生产代码零改动 + 基线对账

- `git rev-parse HEAD`（开工时）= `2e8d991a67d56cd183947b2f1e19dface4a0ed08` ✓
- `git diff --stat`（实施中）触及 3 文件：`tests/test_cli_governance_gate.py`（本单，+90）；`rust_ext/src/daemon/task_collab_contract.rs` 与 `deliverables/software-company/server_authority_residue_audit.json` 为派工已登记的历史遗留并行改动，本单未触碰、未提交。
- `git show --stat 84fc7a1`：仅 `tests/test_cli_governance_gate.py | 90 +++...` 1 file changed。
- 证据文件本身位于 `.design/cli-gate-direct-tests/evidence/`（contract 基线声明允许的目录）。

## 产物核验

纯测试补充，无二进制产物。代码级核验：`py -3 -m pytest tests/test_cli_governance_gate.py -q --co` 收集 15 项（11 既有 + 4 新增测试项）。

## 遗留风险（供 reviewer 重点复核）

1. 83 项历史红的归类为"与本次改动无关"基于论证 + 抽样独立复跑（3 文件），未逐个复跑全部 83 项（全量重跑成本 ~76 分钟）；如需更强基线，建议 daemon 侧单独立单修订 E_REPORT_EVIDENCE_REQUIRED/E_WORKSPACE_ROOT_REQUIRED 相关历史用例。
2. 全量回归日志尾部缺 pytest 统计汇总行（沙箱退出守卫 atexit 截断），失败计数以 short test summary 的 FAILED/ERROR 行数（83）为准，log 中 3900-4118 行可见失败断言原文。
3. AC-2 哨兵挂载点为 `HttpDaemonRpcClient` 类属性 monkeypatch——与 gate 实际 import 位置（函数内 `from callwarden.server.daemon_client import ...`）一致，但若未来 gate 改为模块级持有实例，哨兵需同步调整（当前实现下有效）。
