# REQ-15 → CLIENT-CLASS → T-1797728137302-a94ff5c0

AC-1 先在同一基线独立 data_class=test 环境重现显式测试客户端在 task.prompt.compile 返回 E_TASK_PROMPT_TASK_ID_REQUIRED（未知 client_class）。保留原失败和正常客户端对照。不得改客户身份、删传输标志、关闭守卫或用假成功代替。

AC-2 仅支持精确字符串 test 的既有元数据，不赋予身份、权限、路由或业务参数语义。缺标记保持原行为。其他未知键、拼写/大小写变化、非字符串、伪造 production、空 task_id、错工作区仍按原门禁拒绝。业务 parse_request 的两字段契约不扩张。分类在 guard 前完整可见。

AC-3 真实 CW_TEST_MODE=1、PYTEST_CURRENT_TEST 和普通客户端分别验证同一候选。相同业务状态下 prompt_kind、角色、模板 ID/hash 和 manifest_hash 等价。测试客户端对模拟生产级数据根的写入仍 E_TEST_CLIENT_ON_PRODUCTION，零副作用，禁止接触真实生产根。只读编译不写治理事件。

AC-4 使用非空有效步骤经 CLI、MCP、task.split 两子项分别建隔离夹具，四任务共 12 个三角色 v5 合同 ID/hash 对照实物和四个 Executor 工作态 bundle，父项单列。另验无步骤 blocked_recovery、旧版 v1/v4 重放和错 hash 拒绝。不得用系统恢复模板代替工作态。

AC-5 逐名覆盖既有 task_prompt RPC、guard、所有新增正负例及全库基线对照。证明两文件外无变化。基线与候选各自新建 target 和隔离数据根，分别留真实 PID、实际 exe、客户端源码、状态及请求错误码。

AC-G1 单卡单树，单写入者、每步一文件，严禁越界。旧卡只读，禁直连治理库、改历史、改锁/MCP 写路径/权威规则、合并、回收、刷新或发布。

AC-G2 四个独立实例和会话。正式交审 → verdict PASS → 对应 reviewer_pass → 独立 Tester 同版实跑 → adjudicator_accepted 回读 → apply → applied_pending_close → close。两段本人租约分别释放。缺失即停，禁止倒签或只核摘要。

AC-G3 每轮树外不可变证据、逐件 SHA256 与机生测试结果。租约令牌和前缀只留内存。无新增失败，必测逐名全过。交还原主理人串行集成、验证、回收。

证据位置 req15-r2-compat-alm-20261219/evidence/T-1797728137302-a94ff5c0/<role>/<round>/<AC-id>.md。逐次记录输入、命令、版本、完整哈希、机器输出和回执索引。缺证失败。
