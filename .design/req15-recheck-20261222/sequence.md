# 交接检查表

每张卡只接管指定的现有候选树。现场主理人先核代码版本、Git 状态、合同、首步、assignment 和 daemon 编译 prompt。四棒为互不相同的真实会话和身份，禁止主理人兼任。每棒使用当班 bundle。写治理走对应 canonical 的 CLI，租约仅本人、正确角色和 fencing。令牌只在同一进程内存使用，不进入命令行、环境、磁盘或输出。停机或超时先核状态、租约和事件，按真实回执恢复，不重复提交。
1. Executor 正常领取并取得执行租约，树外归档该卡 AC 证据，报告真实快照并提交 executor_ready_for_review。只读 audit 不修改代码、提交空变更或发布快照。处理本人执行租约。
2. 现场主理人从 task.events 核同卡、步骤、轮次、来源 report request、证据摘要、身份和路由后才派 Reviewer。只见 report 或有 assignment 均不足。Reviewer 独立盲审，提交同版 verdict。BLOCKED 正式退回同卡，修复后新轮次重新取证。仅 PASS 时提交 reviewer_pass，核 source_verdict_id 和证据。
3. 主理人独立回读 PASS 与正式交接后才派独立 Tester。同 SHA 复验，树外签字并封存命令、JUnit、差集、失败原件和 SHA256 清单。无原生 Tester 站不虚构 assignment。现场主理人逐项核实，再派 Adjudicator。
4. 裁决凭本人 adjudicator 作用域租约写 adjudicator_accepted。现场主理人核该事件、实际 step、同轮请求链、身份、证据和 assignment 后书面放行第二段。使用本人 reviewer 作用域租约和新 fencing 完成 apply → 复读 applied_pending_close → close → 释放。角色租约按实际入口分开，release 参数 lease_token，不能把过期写成已释放。
5. 双状态 closed/completed、COMPLETE、无阻塞、无 active、全部派工 completed，正式事件按序可回放。历史 stale 单列，不改原卡。若缺链不放行。每次交棒写明 task_id、step_id、dispatch_id、assignment_id、SHA、请求及事件编号、证据绝对路径和摘要、本棒及下一棒和动作。最终交回原主理人串行复核集成归档回收，现场不做。
