# 符号与责任

用 cw MCP search_symbols 命中下列限定名，并按本地源码核实所有权。只读引用不扩展白名单。

- 扩展 · rust_ext/src/daemon/assignment_queue.complete_assignments
- 保持收敛 · rust_ext/src/daemon/assignment_queue.finalize_task_assignments
- 只读调用方 · rust_ext/src/daemon/task_collab_lease.TaskCollabStore.handle_task_assignment_status
- 扩展 · rust_ext/src/daemon/task_collab_query.TaskCollabStore.handle_task_events
- 扩展 · rust_ext/src/daemon/task_collab_lifecycle.TaskCollabStore.handle_task_handoff
- 扩展 · rust_ext/src/daemon/task_collab_verdict.TaskCollabStore.handle_verdict_submit
- 扩展 · rust_ext/src/daemon/assignment_queue.project_task_assignments
- 复用样例 · rust_ext/src/daemon/task_collab_tests_core.test_reviewer_pass_requires_task_bound_verdict_before_handoff

R5 在原 verdict 域新增受控查询助手，task_collab_query.rs 中只接入。核 task_collab_evidence.rs 的既有消费行为，不改该文件。R4 只读设计先追踪 assignment_completed 的既有 reason 和 as_value，再比对正常与退回两种 complete_assignments 调用及 S6。测试新增名见任务映射。
