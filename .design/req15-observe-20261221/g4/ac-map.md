# G4-STREAM-BARRIER · T-1797907965241-611d28a2

G4-1 机器序列证明预检长度=8 MiB → 首个非空块完成 → 追加 1 字节并 flush → 释放读者 → 实际读到限额+1 → 流内拒绝。单次运行，不以 sleep、重试或仅错误码代替顺序。

G4-2 三组实证。等值且不追加返回正确内容；预存 +1 只在 metadata 拒绝且无首块事件；读中增长只在流中拒绝。两个拒绝均 E_EVIDENCE_SIZE_LIMIT。去掉同步或冒用预检时验收必须转红。

G4-3 线程及路径隔离，有界等待、异常释放、无死锁。并行不串扰，串行和并行各预定一次，旧 6 项和新增差集全部跑，正常构建不含测试钩子，生产函数非测试逻辑与签名不变。

C1 单树单步一文件，独立四棒，旧用例逐名全保留。冻结前锁预期，首个失败原件及所有轮次排他留档，原子封存，令牌只在内存。

C2 按 test-plan 逐条签字，机报与原件不一致或前置拒绝不得当作命中。观察器仅离线，不能替代语义验证或签发授权。

Executor 第1步 rust_ext/src/daemon/task_collab_review_evidence.rs · read_evidence_bytes。仅 cfg(test) 提供单次读取、指定目标的同步观测点。首个非空块读取后暂停，确认追加完成再继续。记录预检与流内拒绝分支，正常构建无钩子、无新增生产接口。

Executor 第2步 rust_ext/src/daemon/task_collab_tests_receipt_proof.rs · r2proof_evidence_grow_during_streaming_read_rejected。替换延时及最多 32 次碰撞。等值文件首块已读后仅追加 1 字节，单次断言流内拒绝。另证静态超限只触发预检及正常等值完整读取。