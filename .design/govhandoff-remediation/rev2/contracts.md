# REQ-15 · rev2 合同

完整机读正文见同目录 R1-envelope.json 与 R2-envelope.json，修订以 daemon 读回为准。按合同及对应 task-map.md 步骤执行，AC 细节见 ac-map.md。

## R1 · T-1797389495976-3eb50af4

REQ-15 Must · 同轮 PASS、正式评审与裁决接受三者绑定，apply 前核实，close 复用同一裁决依据，恢复、存量豁免和受控证据复核均可审计。

- task.apply / TaskCollabStore.handle_task_apply；沿用 task、角色合同、租约、fencing 和状态机。同事务校验本轮交接来源，写 applied 时固定引用。
- task.close / TaskCollabStore.handle_task_close；受支持的 review 直达与 applied 恢复均须核验。与 R2 共享受控归档对象读取及字节复核约定。
- rust_ext/src/daemon/task_collab_lifecycle_apply.rs
- rust_ext/src/daemon/task_collab_tests_verdict_gate.rs
- 来源 T-1797329735638-34f331e8；审计已关单。无实施前置卡。R1 必须先行，R2 在其固定基线上接入；两卡不得单独切生产。
- 旧 verdict 或跨轮交接放行、豁免越界、恢复误关及锁内长 I/O。
- 仅 R1 不具备生产归档写入链，禁止单独发布。

校验归属为 daemon；拒绝走结构化错误、无部分状态推进。回滚条款以 envelope 为准。

## R2 · T-1797389569363-54e74f60

REQ-15 Must · 证据先冻结后交接，统一 report 与 handoff 的持久引用、字节复核和显式改版。沿用 R1 实现的 apply/close 校验，使工作树回收后证据仍可验证。

- task.report / handle_task_report 与 task.handoff / handle_task_handoff，沿用既有 RPC 和 evidence_path、evidence_hash、report_request_id；受控归档版由 daemon 校验和绑定。
- 接 R1 的消费端。用稳定对象、受信根和追加式版本记录，不改生产路由、MCP 或客户端协议。
- rust_ext/src/daemon/task_collab_lifecycle.rs
- rust_ext/src/daemon/task_collab_tests_core.rs
- blocked-by: T-1797389495976-3eb50af4。原主理人书面放行前不得 claim 或建树。须 R1 已 closed/completed、已核验及串行合入，以原主理人确认且包含 R1 的主线 SHA 建候选。
- 绝对路径随树消失、声明哈希与实际内容不一致、重放破坏或归档竞态。
- 依赖 R1 真实校验实现。与 R4/R5 共用源或测试文件，须串行。

校验归属为 daemon；拒绝走结构化错误、无部分状态推进。回滚条款以 envelope 为准。
