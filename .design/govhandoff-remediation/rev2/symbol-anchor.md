# 代码锚点

在 canonical 根用 cw MCP search_symbols 按名查询，限定本轮文件复核。语义搜索没有可用结果，按精确符号检索及当前文件核对。未重建图谱。未命中的一项按源码降级。新建的测试名按原卡，不能当成已有覆盖。

- extend · rust_ext/src/daemon/task_collab_lifecycle_apply.TaskCollabStore.handle_task_apply
- extend · rust_ext/src/daemon/task_collab_lifecycle_apply.TaskCollabStore.handle_task_close
- extend · rust_ext/src/daemon/task_collab_lifecycle.TaskCollabStore.handle_task_handoff
- extend · rust_ext/src/daemon/task_collab_lifecycle.TaskCollabStore.handle_task_report
- reuse · rust_ext/src/daemon/task_loop/next_action.rs::pass_verdict_has_completed_remediation（源码降级，图谱未命中）
- reuse · rust_ext/src/daemon/task_loop/verdict_evidence_gate.read_effective_verdicts
- extend · rust_ext/src/daemon/task_collab_lifecycle_apply.require_verdict_or_waiver
- extend · rust_ext/src/daemon/task_collab_tests_verdict_gate.test_task_apply_from_review_requires_verdict_or_waiver
- extend · rust_ext/src/daemon/task_collab_tests_core.test_task_level_reviewer_blocked_handoff_creates_fix_defect

按职责约束实现。R1 仅在 apply 文件内增加最小复核助手，调用可见的既有投影与整改判定，不另起一套 verdict 规则。R2 在原生命周期文件复用受控校验，补齐本轮交接引用。测试分别落在各自原测试文件。
