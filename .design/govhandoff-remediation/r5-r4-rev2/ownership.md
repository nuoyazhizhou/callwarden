# 文件所有权与放行

| 阶段 | 可写范围（均在 rust_ext/src/daemon/） | 开始与结束 |
|---|---|---|
| R5 实施 | task_collab_verdict.rs、task_collab_query.rs，第三步独占 task_collab_tests_core.rs | 先确认未被占用，按原步骤实施。候选冻结后至合入仍须保留归属。 |
| R4 并行设计 | 无可写仓库文件 | 只读固定版本，不占用工作树。向仓库外单独交付，不领取任何实施步骤。 |
| R2 实施 | task_collab_lifecycle.rs、task_collab_tests_core.rs | 原 rev2 前置 R1 已合入且经主理人放行；本批调度再等 R5 主线验证及文件交还。 |
| R4 实施 | assignment_queue.rs、task_collab_lifecycle.rs、task_collab_tests_core.rs | 先核 R5 和 R2 均关单、合入，设计已采纳且取得原主理人放行。 |

原卡步骤白名单不迁移，不能把新文件当作测试目标。每轮由原主理人留 task_id、完整候选 SHA、主线 SHA、共享文件 Git blob 与 SHA256、交接时间、相关用例名和下一 owner。下一棒从放行后的主线重新建立候选，核对文件哈希与合入可达性，保留所有前序断言。R5、R2、R4 分别使用 test_r5_、test_r2_、test_r4_ 前缀区分新增辅助用例，原卡已指定的测试名及已有名称不改。不共用可写夹具、临时库或构建输出。若已有人持有文件，暂停冲突工作，回原主理人对账。READY 不能解除这项排程条件。

起点行数为 verdict 721、query 1459、assignment_queue 1196、lifecycle 2292、tests_core 3680。按规则 47，query 只做接线，禁止跨越 1500 行；两个已超线文件仅做原位最小变更，报告前后行数，按测试域及交接职责提交可执行拆分方案，整体拆分另行安排。未经变更程序不移动模块。
