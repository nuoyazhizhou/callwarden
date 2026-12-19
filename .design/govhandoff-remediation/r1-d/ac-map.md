# REQ-15 → T-1797687893522-d0b512d9 → test_task_close_from_review_requires_verdict_or_waiver

AC-1 以 d850ed8d741113910ab3be53f5f2b77cd40949ee 为代码基线，单步仅引入 92b7bc6e5fa760f8ef22d28b3eed1956e30ec227 的 rust_ext/src/daemon/task_collab_tests_verdict_gate.rs，blob 6f6754dc626106dfef1f471791517c0f366ddfc2，1500 行，保留双拒绝、失败无副作用与合法正例。生产文件逐字不变，禁带旧 ledger。

AC-2 冻结 76 项逐名全过，含 R1 必测 62、R2 九项及 R5 五项。独立构建和收集，rc=0、无漏收/忽略/失败/xfail，机生 JUnit 与日志逐项一致。同环境对照当前基线和候选全库，旧冲突项必须转绿，其他已知六失败和一忽略逐名对照，不得新增、掩盖或放宽。

AC-3 按 R1-C AC-3 同夹具隔离复演 R1/A/B/本组合。每版全新构建目录和独立数据根，记录 PID、路径、二进制哈希、路由、重启、状态、事件、assignment。旧合同 v1/v4 实际 ID+hash 重放、错 hash 拒绝，逐角色列覆盖。CLI、MCP、split 两子项各核三角色模板 ID/hash 与 bundle，父任务显式绑定单列。禁对共享实例写测试数据。

AC-4 同一最终 SHA，四个独立实例和会话。真实 executor_ready_for_review → 有效 PASS → 绑定该 verdict 的 reviewer_pass → 独立 Tester 复验 → adjudicator_accepted 正式交接并回读事件 → apply → 核 applied_pending_close → close。两作用域按协议分领并释放，核 closed/completed、无阻塞、派工收敛。缺任一前置立即停，严禁事后补写或复用旧 PASS。

AC-5 单卡单树、树外脱敏分轮证据。命令、构建、JUnit、日志、快照、交接、证据 SHA256 均可核。冻结后不覆盖，回执用追加清单。禁止令牌落盘、直读治理库、改旧证据或历史卡。仅原主理人另行串行集成和回收。

证据根 r1-d-integration-20261219/evidence/T-1797687893522-d0b512d9/。AC-1 对应 executor 分轮 diff 和 blob。AC-2/3 对应 executor、tester 两套构建与逐项输出，AC-4 对应 reviewer、adjudicator 及 lead 事件读回，AC-5 对应各角色分轮清单与交接。
