# REQ-15 · rev2 任务映射

两张根卡各三步。原 task_id、step_id 不变。所有步骤归各卡同一 Executor，按序执行。R2 依赖由主理人核实，非 daemon 自动阻塞。

## R1 · T-1797389495976-3eb50af4

初始 assignment A-88d9d1dd608acf8653e445c3，以领取前实时投影为准。

- S-1797389496050-43200954 · rust_ext/src/daemon/task_collab_lifecycle_apply.rs · handle_task_apply · AC-R1-1/2/4/5 · 确定当前链、共享证据校验、兼容与豁免，apply 持久化来源。
- S-1797389496051-43274fd4 · rust_ext/src/daemon/task_collab_lifecycle_apply.rs · handle_task_close · AC-R1-3/4/5 · 覆盖两条 close 路径、重试与存量恢复。
- S-1797389496051-4327f704 · rust_ext/src/daemon/task_collab_tests_verdict_gate.rs · test_task_apply_requires_reviewer_pass_handoff · AC-R1-1 至 6 · 按现行语义补正既有夹具和新增门禁测试，保留原风险覆盖。

来源 T-1797329735638-34f331e8；审计已关单。无实施前置卡。R1 必须先行，R2 在其固定基线上接入；两卡不得单独切生产。

## R2 · T-1797389569363-54e74f60

初始 assignment A-8eb08745a9602fd538f2c14c，以领取前实时投影为准。

- S-1797389569377-55bcbb50 · rust_ext/src/daemon/task_collab_lifecycle.rs · handle_task_handoff · AC-R2-1/2 · 在原目标文件中统一 report 和 handoff 证据输入及持久对象。
- S-1797389569377-55be1310 · rust_ext/src/daemon/task_collab_lifecycle.rs · handle_task_handoff · AC-R2-2/3/4 · 改版、审计、漂移拒绝、幂等重放和 R1 消费端接线。
- S-1797389569377-55be8fac · rust_ext/src/daemon/task_collab_tests_core.rs · test_handoff_evidence_drift_rejected · AC-R2-1 至 6 · 补充同域测试、实际组合复演及隔离回收验证。

blocked-by: T-1797389495976-3eb50af4。原主理人书面放行前不得 claim 或建树。须 R1 已 closed/completed、已核验及串行合入，以原主理人确认且包含 R1 的主线 SHA 建候选。
