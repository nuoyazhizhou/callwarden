# REQ-GATE-OBS-2A · ac-map.md

- feature：cli-gate-direct-tests ｜ R 阶段：R3 ｜ 生成时间：2026-12-01 13:25 +0800 ｜ 依据 HEAD：2e8d991
- 追溯：REQ-GATE-OBS-2A ↔ 卡片 C1（contracts.md）↔ task_id（task-map.md）↔ AC（本文件）↔ 证据（evidence/）

| AC | 陈述（Given/When/Then） | 证据采集方式 |
|---|---|---|
| AC-1 | Given 替身投影 `workflow_status=superseded`，When 以 executor 语义（role=None 或 role="executor"）分别对 `"lease acquire"` 与 `"task report"` 调 `cli_main._governance_gate`，Then 返回 reason 非 None、`code=E_TASK_SUPERSEDED_WRITE_FORBIDDEN`、`workflow_status=superseded`（直接 import，无 daemon 端到端） | pytest 通过记录 + 用例源码 diff，写 evidence/end-to-end-evidence.md §AC-1 |
| AC-2 | Given 替身投影 superseded 且投影查询内置哨兵，When `role="reviewer"` 与 `role="independent_reviewer"` 调 gate，Then 返回 None 且哨兵未触发（本地短路先于 `task.governance_projection.get`） | 同上，§AC-2 |
| AC-3 | 非 superseded 回归零变化：既有 11 用例不修改、全绿；全量 `py -3 -m pytest tests/ -q` 回归绿（先对账 open-01 基线） | 全量 pytest 输出记录，§AC-3 |
| AC-4 | 实施基于 HEAD 2e8d991，生产代码零改动：git diff 仅触及 tests/test_cli_governance_gate.py 与 .design/cli-gate-direct-tests/ | `git rev-parse HEAD` + `git diff --stat` 对账，§AC-4 |

人工 AC 判据：AC-1/2 以断言通过 + 用例覆盖矩阵（2 通道标签 × 2 role 组合）为准；AC-3 以 pytest 退出码 0 且既有用例 diff 为空为准；AC-4 以 git 对账输出为准。
