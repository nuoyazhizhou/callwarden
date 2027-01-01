# R2 符号与影响

MCP get_file_symbols 返回的候选符号见下表。以 inputs.json 固定源码复读校验。图谱负责定位，提交对象决定实际版本。

- rust_ext/src/daemon/task_loop/task_contract_bootstrap.rs — task_contract_payload、bootstrap_task_governance_contracts、bind_step_to_executor_role_contract
- rust_ext/src/daemon/task_loop/task_contract_revise.rs — ContractReviseInput、append_task_contract_revision
- rust_ext/src/daemon/task_collab_verdict.rs — handle_verdict_submit
- rust_ext/src/daemon/task_collab_lifecycle_apply.rs — require_verdict_or_waiver、record_verdict_waiver_event、handle_task_apply、handle_task_close、handle_task_cascade_close
- rust_ext/src/daemon/task_collab_tests_cascade.rs — test_cascade_close_waives_pending_steps_for_superseded_leaf、test_cascade_close_still_blocks_pending_steps_without_supersede、test_cascade_close_reports_blocked_for_open_children
- rust_ext/src/daemon/task_collab_contract.rs — handle_task_contract_set、handle_task_contract_bootstrap、handle_task_contract_revise、handle_task_contract_get、handle_task_contract_body_get、handle_task_step_bind_role_contract

ADOPT 取 inputs.json 的原文件，cw-task-loop 为唯一已有目标。G1 新建模板，G2 新建子模块，由 G3 在 task_contract_bootstrap 内按 Rust 模块规则声明并限制 crate 内可见。G3 创建，G4 修订，G5 提交任务 verdict，G6 测试身份，G7 终态。handle_task_contract_set 写角色表，不能作为任务 envelope 的唯一入口。handle_task_contract_bootstrap / revise 是上游调用，保持接口。无 DB 迁移，不改 task_collab.rs、CLI 及模板资产。测试覆盖调度及直接 handler 两种调用。

task_collab_verdict.rs、task_collab_lifecycle_apply.rs 已超过 800 行。抽取共享判定至 G2，两个 handler 仅保留事务内调用、受控错误和局部验证，避免复制判定与跨文件重构。后者约 1280 行，新增逻辑收敛于共享模块，预计超 1500 行须先返回规划评估。
