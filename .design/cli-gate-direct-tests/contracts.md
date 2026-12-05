# REQ-GATE-OBS-2A · contracts.md（contract 卡片）

- feature：cli-gate-direct-tests ｜ R 阶段：R3 ｜ 生成时间：2026-12-01 13:25 +0800 ｜ 依据 HEAD：2e8d991
- 卡片数：1 ｜ 动作类型：test（纯测试补充）

## 卡片 C1：`tests/test_cli_governance_gate.py` superseded 拒绝臂直接单测（新增用例组）

- **req**：REQ-GATE-OBS-2A
- **类型**：test ｜ **target_file**：`tests/test_cli_governance_gate.py`
- **符号锚定**：`new`（测试文件新增用例；复用文件内既有 `_stub_daemon_client` 替身基建与 `cli_main` fixture，均 `reuse`）

### 入参（测试输入构造）

| 用例 | 构造 | 期望 |
|---|---|---|
| ① superseded 拒绝臂 | `_stub_daemon_client(projection={"workflow_status": "superseded", "blocking_reason": ...})`；分别以 `role=None` 与 `role="executor"`、`action_label` 取 `"lease acquire"` 与 `"task report"` 调 `cli_main._governance_gate("T-superseded", label, role=...)` | 返回 reason dict 非 None，`reason["code"] == "E_TASK_SUPERSEDED_WRITE_FORBIDDEN"`，且 `reason["workflow_status"] == "superseded"` |
| ② reviewer 放行先于投影查询 | stub 投影返回 superseded，且替身 `call`/`call_with_autostart` 内置哨兵（被调用即置位标记或直接抛断言异常）；`role="reviewer"` 与 `role="independent_reviewer"` 各调一次 | 返回 None，且哨兵未被触发（证明 :16045-16047 本地短路先于 `task.governance_projection.get` RPC） |
| ③ 非 superseded 回归 | 不新增重复用例，以既有 `test_gate_blocks_on_governance_blocked` / `test_gate_passes_on_non_blocked_task` / `test_gate_is_noop_in_local_mode` / `test_gate_fails_open_on_daemon_unreachable` / `test_gate_tolerates_non_dict_projection` / `test_gate_reads_blocking_reasons_list` 全绿为回归锚 | 既有用例零修改、全部通过 |

### 出参

- 新增 ≥3 个 test 函数（① 至少 2 个参数组合可拆分为多函数或参数化；② 1 个；合计建议 3-4 个），全部直接 import `callwarden.cli.main` 命中 gate 逻辑，无 daemon 端到端依赖。

### 异常路径（测试须覆盖的分支）

- superseded + `action_label="task report"` 与 `"lease acquire"` 两种写通道标签均拒绝；
- superseded 投影下 `blocking_reason`/`blocking_reasons` 透传进 `reason["blocking_reason"]`（与既有 `test_gate_reads_blocking_reasons_list` 风格一致，可选）；
- 不测 daemon claim 权威防线（Rust 侧，超出本卡 scope，T-1796 AC-6 已由 daemon 单测覆盖）。

### 校验归属

- 断言全部在 Python 测试内完成；**不改生产代码**——若实现用例过程中发现 gate 行为与 :16080-16085 源码不符，停手上报 planner（bug 另立单，不在本单洗白）。

### 测试要点

- 运行方式：`py -3 -m pytest tests/test_cli_governance_gate.py -q` 全绿；再跑全量 `py -3 -m pytest tests/ -q` 回归绿（关单遗留验收口径 2）。
- 替身风格与文件内既有用例保持一致（monkeypatch + `_stub_daemon_client`），不引入新依赖。

### 基线声明

- **实施须基于 HEAD 2e8d991a67d56cd183947b2f1e19dface4a0ed08，不得覆盖并行提交**；`git diff` 仅允许触及 `tests/test_cli_governance_gate.py` 与 `.design/cli-gate-direct-tests/`。
