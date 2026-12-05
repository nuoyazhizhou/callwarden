# T-1796033483311-f180e2cc 执行证据（步骤 #0–#4）

执行身份：agent_id=callwarden-alm-executor，agent_instance_id=callwarden-alm-executor-inst，session_id=sess_3417aa15-520f-4825-8c36-f42d51f033b3，model_id=claude-haiku-5.5，role=implementer。解释器：C:\Python314\python.exe（3.14.3）。

## 提交

| 步骤 | 文件 | 提交 | 说明 |
| --- | --- | --- | --- |
| #0 | rust_ext/src/daemon/task_collab_contract.rs | 0bb56ebb1d61192ac9b7147087fe51b899b1007a | 新增 handle_task_contract_body_get（+85 行，纯新增） |
| #1 | rust_ext/src/daemon/dispatch.rs | f809e43ca61bb6443b15b9d4452968851c8e0fd8 | wrapper 与 match 分支 task.contract_body.get（+13 行） |
| #2 | cli/main.py | 8c78c0810e178717735b645e7e71963cd361a131 | contract-show 解析器与分发分支（+36 行） |
| #3 | rust_ext/src/daemon/task_collab_tests_governance.rs | a3e15a40fbcf9dd05e74c3aa0d600d8d5d929f4a | test_contract_body_get_returns_envelope_by_revision（+75 行） |
| #4 | tests/test_cli_task_contract_show.py | 7f8138e4f21ee64225b4f2fe91cb1925e549a984 | 7 项 CLI 测试（+94 行） |

## 命令与退出码

- `cargo check --manifest-path rust_ext/Cargo.toml`：EXIT=0，0 个 error（日志 .agents/tasks/cargo-check-step1.log）。
- `cargo test --manifest-path rust_ext/Cargo.toml contract_body`：EXIT=0；`test daemon::task_collab::tests::governance::test_contract_body_get_returns_envelope_by_revision ... ok`；`1 passed; 0 failed`。
- `cargo test --manifest-path rust_ext/Cargo.toml test_governance_projection_returns_diagnosis_without_lease_token`：EXIT=0；`... ok`；`1 passed; 0 failed`。
- `python -m py_compile cli/main.py`：EXIT=0。
- `python cw.py task contract-show --help`：EXIT=0。
- `python -m pytest -q tests/test_cli_task_contract_show.py`：EXIT=0，7 项通过。
- `python -m pytest -q tests/test_cli_task_contract_show.py tests/test_cli_reference_sections.py`：EXIT=0，15 项通过。
- `python -m pytest -q tests/convergence`：EXIT=1。失败项为环境既有问题：隔离 codegraph 库缺失（RuntimeError）、cli/journal.py:18 禁止 import sqlite3（client purity 软门禁）、LLM 工具选对率 MCP HTTP 错误。日志中无 contract_body / contract-show 引用。未在基线提交上复跑对照。

## 未覆盖范围

- docs/cli_reference.md、tests/convergence/fixtures/cli_full_params.json 未同步，不在本卡 5 个步骤白名单内。
- 跨 UID 越权用例未加入（owner ACL 测试的 registry 辅助函数为模块私有，不在步骤 #3 白名单）。
- `cw` 只读分类列表（_READONLY_TASK_ACTIONS）未加入 contract-show，白名单仅允许解析器与分发分支。
