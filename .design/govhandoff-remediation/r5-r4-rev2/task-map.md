# REQ-15 · 任务映射

保留两张根卡和六个步骤，按原卡绑定执行。R4 的设计是内部只读准备，无原生步骤；其三步只对应未来实施。

## R5 · T-1797389630341-877efb54

首次 assignment A-8f59dab7ae898958ef3cce79。实施归本卡 Executor，正式角色按实时队列。

- S-1797389630354-884477f8 · rust_ext/src/daemon/task_collab_verdict.rs · verdict.submit handler · AC-R5-1/2/3 · 在 verdict 域实现同事务最小事件与只读摘要查询助手，保留既有提交校验、回滚和重放行为。
- S-1797389630354-8845cf54 · rust_ext/src/daemon/task_collab_query.rs · handle_task_events · AC-R5-3/4/5 · 接入 task.events 同一读视图，保留原始事件，返回有明确来源的判决摘要。
- S-1797389630354-88464b28 · rust_ext/src/daemon/task_collab_tests_core.rs · test_verdict_submission_visible_in_task_events · AC-R5-1 至 6 · 在共享文件内仅增 R5 用例及局部夹具，执行同版隔离回归并冻结交接。

blocked-by: none（仅限本卡实施）。执行前确认共享文件无人占用。R1 可独立推进，R4 此时仅设计。R5 关单并由原主理人合入核验后，才向 R2 交接测试文件。

## R4 · T-1797389661962-e4366da8

首次 assignment A-2bb44b0eefee26ce645cad92。实施归本卡 Executor，正式角色按实时队列。

- S-1797389661974-e4ed3894 · rust_ext/src/daemon/assignment_queue.rs · complete_assignments · AC-R4-1/2/3 · 放行后在 assignment 域实现向后兼容的来源记录与投影，保留历史和 S6 语义。
- S-1797389661974-e4ee5b34 · rust_ext/src/daemon/task_collab_lifecycle.rs · handle_task_handoff · AC-R4-2/3/4 · 放行后只在 handoff 事务接线，保留 R2 的证据校验和回滚。
- S-1797389661975-e4fd2650 · rust_ext/src/daemon/task_collab_tests_core.rs · test_assignment_reflects_actual_lease_holder · AC-R4-1 至 6 · 放行后只添加 R4 独立夹具和回归，复跑 R5/R2 相关测试并核交接。

本次仅允许树外设计，先通过原主理人复核。禁止领取、报告、创建工作树、修改仓库与历史状态。
blocked-by: T-1797389630341-877efb54 与 T-1797389569363-54e74f60。R5、R2 均 closed/completed、合入复核、交还共享文件且原主理人书面放行后才开始实施。R2 仍须另满足 R1 条件。
