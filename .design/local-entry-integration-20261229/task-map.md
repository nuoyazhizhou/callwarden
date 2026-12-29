# 并行派工

| 需求 | 集成卡 | 任务 ID | 步骤 |
|---|---|---|---|
| REQ-01 | E01-E02-I | T-1798553981273-e291ca7b | 4 |
| REQ-04 | E04-I | T-1798553981274-bf7076f5 | 3 |
| REQ-15 | P3-B-I | T-1798553981275-7c84e811 | 3 |
| REQ-03 | E03-T | T-1798498670419-0b603cdc | 1 |

E03-T 由独立新树从 d92766269cef3907be46d0ef42fd2a11b5567e69 执行，只允许新增 tests/test_task_entry_query.py。保持原卡 Q01–Q05 和旧入口回归要求。其他三组从固定 master 起步，执行方以 daemon 投影中的 ID、角色和步骤为准。


## 派工回读

完整合同哈希与工作区绑定见 [issued.json](issued.json)。四卡均回读 READY / CLAIM，独立窗口各领一张。

| 任务 | 步骤 | 目标 |
|---|---|---|
| T-1798553981273-e291ca7b | S-1798554122487-fc27e174 | scripts/task_entry_policy.py · parse_invocation |
| T-1798553981273-e291ca7b | S-1798554122487-fc2fa7b0 | tests/test_task_entry_policy.py · TestModuleFrozenInterface |
| T-1798553981273-e291ca7b | S-1798554122487-fc306d58 | .agents/skills/cw-task-create/SKILL.md · cw-task-create |
| T-1798553981273-e291ca7b | S-1798554122487-fc30de3c | tests/test_task_entry_create.py · test_c01_first_create_stops_after_readback |
| T-1798553981274-bf7076f5 | S-1798554124384-6d3e12ac | scripts/task_entry_run_guard.py · verify_role_independence |
| T-1798553981274-bf7076f5 | S-1798554124384-6d3ef7f8 | .agents/skills/cw-task-run/SKILL.md · cw-task-run |
| T-1798553981274-bf7076f5 | S-1798554124384-6d3f46e0 | tests/test_task_entry_run.py · test_r15_independence_pass |
| T-1798553981275-7c84e811 | S-1798554126209-da080118 | scripts/cw_context.py · status |
| T-1798553981275-7c84e811 | S-1798554126210-da11f5ec | .agents/skills/cw-task-loop/SKILL.md · Fixed Procedure |
| T-1798553981275-7c84e811 | S-1798554126210-da12e434 | tests/test_cw_context.py · test_nested_step_and_event_sources |
| T-1798498670419-0b603cdc | S-1798498670430-0c09b924 | tests/test_task_entry_query.py · test_task_entry_query |

主工作区切换前两版台账已归档。主干追加两条候选历史记录，409 → 411，保留原状态。交付时只提交各自的台账增量到独立证据目录，串行采用时按键去重。
