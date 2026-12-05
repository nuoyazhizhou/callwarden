# REQ-GATE-OBS-2A · requirements-brief.md

- feature：cli-gate-direct-tests ｜ R 阶段：R0 精简链（存量仓迭代，免可视化 R1） ｜ 生成时间：2026-12-01 13:25 +0800 ｜ 依据 HEAD：2e8d991a67d56cd183947b2f1e19dface4a0ed08（2e8d991）

## 需求原话（主理人派工）

T-1796090376982-888a4f2c（REQ-SUPERSEDE-TERMINAL，已关单）的 AC-6 CLI gate 修复（提交 2e8d991）在 cli/main.py `_governance_gate`（:16029-16085）新增 superseded 拒绝臂 `E_TASK_SUPERSEDED_WRITE_FORBIDDEN`，且 reviewer 角色放行在投影查询之前；但当时 tests/test_cli_governance_gate.py 在原 contract scope 外，未补直接单测，成为关单遗留。

## 只读核实结论（本角色 2026-12-01 复读）

- 生产代码 `cli/main.py`：
  - `_governance_gate` def 在 **:16029**，docstring 明示 superseded 拒绝臂为「附加防线（非单点，daemon claim 权威防线为主）」；
  - superseded 臂实现于 **:16080-16085**（`workflow_status == "superseded"` → 返回 `code=E_TASK_SUPERSEDED_WRITE_FORBIDDEN` 的 reason dict）；
  - reviewer/independent_reviewer 放行短路在 **:16045-16047**（投影查询之前，本地返回 None）；
  - 调用点：**:4982**（task report）、**:16655**（lease acquire，role=reviewer 放行注释 :16654）。
- 测试现状 `tests/test_cli_governance_gate.py`（本角色只读核实，11 个 test 函数）：
  - **缺口①**：无任何用例构造 `workflow_status=superseded` 投影，`E_TASK_SUPERSEDED_WRITE_FORBIDDEN` 拒绝臂零覆盖；
  - **缺口②**：reviewer 放行仅有 `test_gate_reviewer_exemption_does_not_need_daemon`（:173，daemon down 场景），缺「superseded 投影下 reviewer 放行先于投影查询」的直接断言（未证明投影查询未被调用）；
  - **缺口③**：非 superseded 卡回归（governance_blocked 拦截 / 非阻断放行 / local mode noop / fail-open）已有既有用例覆盖，须保持不修改且全绿。
- 测试基建可复用：文件内 `_stub_daemon_client`（:31-61）已完成 daemon 客户端与本模块替身化，`cli_main._governance_gate` 可直接 import 调用——满足「不依赖 daemon 端到端」的验收口径。

## 验收口径（派工原文）

1. 用例直接命中 gate 逻辑（可 import 或构造 CLI 调用），不依赖 daemon 端到端；
2. 全量测试回归绿。

## 范围声明

- 纯测试补充：**不改 cli/main.py 生产代码**，不改既有 11 个用例的断言语义。
- 本派工只建单、不实施；设计材料落 `.design/cli-gate-direct-tests/`。
