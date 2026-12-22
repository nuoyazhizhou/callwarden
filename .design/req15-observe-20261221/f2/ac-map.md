# F2-VERDICT-TIME · T-1797907965241-71ab526a

F2-1 复现 100.75 界线、同秒稍后提交被记为 100 的旧缺陷。以实际界线来源为准；同秒界线前仍 grace，等值与界线后必须验，秒尾和下一秒不误判。禁止把界线向下取整或仅改为毫秒截断。

F2-2 真实 verdict 写入、事件时间、有效投影和 gate 读取一致，先获得写事务再取时间。覆盖排队跨界、旧数据兼容、不改豁免及重放，旧秒级歧义保留风险记录。

F2-3 同秒界线后缺失或换件必须在目标门禁拒绝且无状态推进，完整证据正常 apply 和 close。删掉等待，真实执行 17 项隔离测试，旧代码对照必须命中截断缺陷。

C1 单树单步一文件，独立四棒，旧用例逐名全保留。冻结前锁预期，首个失败原件及所有轮次排他留档，原子封存，令牌只在内存。

C2 按 test-plan 逐条签字，机报与原件不一致或前置拒绝不得当作命中。观察器仅离线，不能替代语义验证或签发授权。

Executor 第1步 rust_ext/src/daemon/task_collab_verdict.rs · handle_verdict_submit。在获得写事务后按界线同一权威时间口径取未截断秒值，只采一次。保留原有 clock 可用性及身份、租约门禁。verdict 与摘要事件同值，历史行不重写。

Executor 第2步 rust_ext/src/daemon/task_collab_tests_gate_evidence.rs · test_evidence_gate_grace_before_boundary。增加可确定复现的同秒前、等、后三种时序及跨秒对照，包含真实提交路径精度断言和 gate 副作用，禁止仅伪造时间字段验证比较式。

Executor 第3步 tests/test_req15_receipt_isolated.py · _wait_past_boundary_second。移除专为避开同秒截断而设的等待和调用。隔离验证真实 verdict、handoff、apply、close 两窗口和正常链。保留旧断言，记录界线及实际时间。