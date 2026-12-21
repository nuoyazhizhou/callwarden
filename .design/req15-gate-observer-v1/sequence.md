# 每卡交接次序

1. canonical 目录独立进程回读工作区、合同、步骤、assignment、next_action、当班 prompt。缺失或已转棒即停。仅现场主理人登记一棵候选树。治理身份逐人注册，角色 prompt 只取 daemon。当班 Executor 唯一写入，按实际步骤逐次 report、定向 add/commit、含完整 task_id，树外分步 ledger。合并、共享 ledger 和刷新留给原主理人。
2. 独立 Executor 正式 executor_ready_for_review，回读并释放持有的执行租约。独立 Reviewer 盲审后提交正式 verdict，另写绑定同一 verdict 的 reviewer_pass 或 reviewer_blocked，核验事件后释放。退回沿用真实 remediation step，整改后整轮重验。超范围先停，禁止借技术问题升级业务用户。
3. 独立 Tester 必须在裁决前在同一最终 SHA 实跑冻结范围，包含指定隔离场景，禁止以核摘要替代。没有原生 Tester 站用树外签名清单，不伪造 assignment。现场主理人核验通过才派裁决。
4. 独立 Adjudicator 本人先持 adjudicator 作用域 lease，正式 adjudicator_accepted，读回事件、证据和引用后释放。现场主理人独立回读事件再放行。本人另取 reviewer 作用域 lease，apply → applied_pending_close → close，释放，复读 closed/completed、COMPLETE、无阻塞、无悬挂。裁决退回逐项 reason 绑定证据，禁止代补 finding 或继续关单。
5. 每棒注明 task_id、step_id、dispatch_id、assignment、本人和下一棒、具体动作、event_id/request_id、SHA 和证据路径/哈希。证据每轮另建，提交后每个回执追加新件。严格本人租约，同进程取用释放，不落盘、不传原始 token 或片段。无法安全执行则停在该动作前。下一棒为原主理人，禁止现场自行合并、推送、回收、安装或重启。

6. 仅在初始绑定核实、预留路径与分支均可用后，现场主理人从冻结起点开一棵树。各角色关闭自动开树，独立会话共用这一树和固定 SHA。旧候选、并行卡、共享 ledger、宿主和发布配置不动。每次运行含失败与中断都新建文件，关流后封存。本人凭据及前缀只在同一受控进程内，禁止落盘、argv、环境传递或打印。
7. 真实任务治理仍在各自 canonical，观察器只用隔离数据。按本卡 acceptance-checklist.json 逐项核真实原件，不得用待交付的程序为本卡自行签发通过。变更已冻结接口必须由原主理人重新核定，两卡均不得自行改版。
