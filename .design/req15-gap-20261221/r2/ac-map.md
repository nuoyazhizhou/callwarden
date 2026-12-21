# REQ-15 · R2-PROOF · 补齐回执、限额和两窗口隔离实证

来源 T-1797816825572-c8ffa128，候选基线 c138daa6087b07b0be47aa7087cca65556c2da0f。旧卡只读。新卡 step 顺序如下，Owner 均为 Executor。

1. rust_ext/src/daemon/task_collab_tests_receipt_proof.rs · 新增 · AC-R1 新增独立 Rust 测试。真实状态推进后按原键复读，真实读中增长、限额边界及并发，固定屏障与完整前后差集。仅测试代码。
2. rust_ext/src/daemon/task_collab_tests.rs · 新增 · AC-R2 仅挂接 receipt_proof 测试模块。逐名核对注册、旧测保留与新增集合，禁修改旧测试。
3. tests/test_req15_receipt_isolated.py · 新增 · AC-R3 新增显式隔离测试驱动。实际 report/handoff HTTP 业务重放、两个窗口四反例与正例、版本兼容。没有隔离配置时绝不访问真实端点，正式验收不得跳过。

## 逐条验收

- 先锁定失败反例。在同一合法作用域内保持业务 request_id 不变，单独翻转 success、更改 changes 明细或其他影响写入的字段，均须拒绝。规范等价输入复用原结果。权限、身份、步骤和版本先校验，凭据及外层 HTTP id 不进业务载荷。
- 执行真实整改退回，首次 status 必须是 in_progress。推进任务再重放，核原 event_id、status、request_id、remediation_step_id、assignment_id、completed_assignment_ids，报告另核 change_ids 等。除明确的 replayed 标记外原业务结果一致。失败、重试不多写事件、整改、归属、pin、assignment。旧歧义拒绝。有效租约与 fencing 校验不放宽。
- 隔离 HTTP 外层 ID 同与异、业务键同与异、缓存冷热、重启、实际越过外层去重窗口分别留原始请求标识和回执。证明进入业务去重，不能凭相同 event_id 推断。覆盖事务失败、错身份、跨轮及拒绝后零增量。
- AC-2 存在且哈希正确的裸名、./裸名、重解析点、别名、越界及跨轮拒绝。AC-4 用同步屏障证明开始读后追加、8 MiB 和累计 64 MiB 等值与 +1 字节，两个各自合法的并发写合计超额只提交一个。预先创建大文件不能替代读中增长。
- 最后交接至 apply、apply 至恢复 close，两窗口各做缺失与替换，保留正常、合法删除候选、缺交接、漂移对照。最后 SHA 真实 CLI、MCP、split、旧 v1/v4 重放、错误模板哈希、普通和显式 test 实跑。证据哈希错例不能替代错误模板哈希。
- 隔离分别构建基线 b7b4c4d4、原候选 1eac7dc8 及新候选，独立 target，冻结 76、关联测试、真实新增差集和 task_collab 单列。至少主线与最终候选同机同环境全库串行对照，失败及忽略逐名比较。机报与签字不一致禁止放行。
- 原标准不放宽。仅白名单，单步单文件，反证须到目标断言。独立 Reviewer、Tester、Adjudicator 同版四棒，原始结果和不可变清单分轮，缺项或冲突不得进裁决。
- 不部署、不联网、不安装、不碰共享数据做实验。治理仅 canonical，令牌只在内存。交回原主理人串行集成回收。

逐项保存命令、版本、完整输入标识、实际结果、目标分支、失败对照、原件路径和散列。证据不足写 GAP。
