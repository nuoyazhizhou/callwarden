# REQ-15 · rev2 合同

每卡完整机读正文与 daemon 本次修订核对，派工说明不能替代合同。接口与异常详见下文及 ac-map.md，变更判据见 change-log.md。

## R5 · T-1797389630341-877efb54

REQ-15 Must · R5 在现有 verdict.submit 与 task.events 上提供可核验的评审时间线。task_verdict_events 继续是唯一判决事实源，新提交只追加最小事件引用，历史只读兼容。不得扩展放行权限。

- TaskCollabStore.handle_verdict_submit：保留合同、Evidence Gate、身份、租约和既有请求幂等语义。仅真实新提交在同一事务追加 verdict_submitted。
- TaskCollabStore.handle_task_events：保留原 events、字段与顺序，返回独立的只读 verdict 摘要集合和来源。复用同一连接的一致读，禁止每条再查一次。
- blocked-by: none（仅限本卡实施）。执行前确认共享文件无人占用。R1 可独立推进，R4 此时仅设计。R5 关单并由原主理人合入核验后，才向 R2 交接测试文件。
- 写入与事件分裂、历史合成事件误充审计、重复计入、身份泄露。
- task_collab_query.rs 距 1500 行硬线很近。读模型助手放在本卡第一步 verdict 域，第二步仅接线。
- 隔离失败停止放行，保留现场与证据。合同修正仅追加新 revision，不覆盖历史。
- 主线回退需核对依赖后独立处置，不删除任何既有事件。未获发布授权不可推送、安装、重启或切生产。

## R4 · T-1797389661962-e4366da8

REQ-15 Must · R4 区分 assignment 的认领者、经租约实际执行者与最终收尾者。当前只读设计，不领取、不实施。未来收到原主理人放行后才按原三步实现、独立复核与裁决。

- assignment_queue::complete_assignments、project_task_assignments 和 AssignmentProjection::as_value：追加可证归属，不改旧字段含义；finalize_task_assignments 保留收敛行为。
- TaskCollabStore.handle_task_handoff 在授权验证后提供执行者来源。同一事务完成归属记录与队列变化；沿既有 task.assignment.status 读取，不改变 claim、heartbeat、lease、fencing 或鉴权。
- 本次仅允许树外设计，先通过原主理人复核。禁止领取、报告、创建工作树、修改仓库与历史状态。
- blocked-by: T-1797389630341-877efb54 与 T-1797389569363-54e74f60。R5、R2 均 closed/completed、合入复核、交还共享文件且原主理人书面放行后才开始实施。R2 仍须另满足 R1 条件。
- 将 close 或退回操作者误当实际执行者，导致伪造归属；把 lease 当 claim 改变调度。
- R2 与本卡同改 handoff 事务，R5/R2/R4 共用测试文件。禁止并发写入。
- 隔离失败停止放行，保留现场与证据。合同修正仅追加新 revision，不覆盖历史。
- 主线回退需核对依赖后独立处置，不删除任何既有事件。未获发布授权不可推送、安装、重启或切生产。
