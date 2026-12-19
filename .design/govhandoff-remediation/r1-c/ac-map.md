# REQ-15 · R1-C 整改验收

T-1797639473372-73c5d757，仅修正既有 AC 的执行及覆盖。

AC-1 保留 test_task_close_from_review_requires_verdict_or_waiver 及原 BLOCKED 夹具，分别验证无 waiver、有显式 waiver 均 E_VERDICT_REQUIRED，失败后状态仍 review，assignment、业务事件、审计和豁免记录无部分成功。另用独立合法夹具证明允许的直达 close 正例并核单次落账，不能只反转旧断言。

AC-2 在候选独立收集并运行原 51 映射及 B 新增 10 和本卡增量。required.txt 为 61 项下限。逐名全过、零漏收、失败、忽略、xfail，rc=0，机生 JUnit。不得删例、改名遮蔽、过滤、登记 known-red 或放宽生产门禁。全库与同环境对照逐名解释原 6 失败和 1 忽略，不得新增失败。

AC-3 补齐原 AC-B1 至 B4 和 AC-R1-1 至 6。同夹具隔离实跑 R1/A/B/本候选，独立构建输出和临时数据根，核 PID、路径、哈希、路由、输入输出、状态、事件、assignment、重启和重放。旧合同重放及 CLI、MCP、split 三入口绑定各自留直接证据，不能用 S8 close 或 marker 替代。缺实证不可通过。

AC-4 独立 Executor、Reviewer、Tester、Adjudicator 四个独立实例及会话，同一最终 SHA；Team Lead 不兼任。核正式 executor_ready_for_review → 有效 PASS → 对应 reviewer_pass → adjudicator_accepted → apply → close，双终态及租约释放。BLOCKED 走正式 reviewer_blocked 和实际整改步骤。Tester 在裁决前独立构建复跑，未过不得放行，不捏造原生 Tester 站。

AC-5 单卡单树、仅指定测试文件，每文件 ≤1500 行，原生产文件与 B 字节一致；不改历史卡、基线证据、锁、MCP 写路径、权威规则及共享 runtime。证据树外独立归档脱敏。关单交原主理人，禁止自行合并、回收、推送和部署。

证据按 r1-c-followup-20261218/evidence/T-1797639473372-73c5d757/<role>/<round>/ 分版。每条 AC 附可复核输入、命令、机器输出、哈希与结论，留存旧版本。
