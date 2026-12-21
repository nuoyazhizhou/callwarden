# GATE-A-REPORT 测试计划

原合同 T-1797831688180-2903f7c0 的 test-plan 和原验收标准继续有效。代码基线以 origin.json 为准。当前增量以本目录 ac-map、gates、steps 为准。交棒按 ../sequence.md。实施前锁工具链、双基线清单和预期，最终固定测试 SHA，独立执行。保留逐名原始机报、命令、版本和独立 JUnit。新增差集逐名单跑，旧用例按名保留。必测 collected 与 required 完全相等，逐名通过，无 skip、xfail、忽略、重复、非零退出、过滤遮蔽。全量基线另列，禁止刷绿或事后补签。

跨仓验收前两边分别将候选完整 SHA 排他发布至证据根 peer.json，格式为 task_id、repo、sha、tree、review_verdict。对方只从固定 git 对象提取测试材料，不写对方树。以 B 的真实入口运行冻结向量及 A 的 history.json 全部 5 对，读取原始报告。逐项独立验证状态、scope、reason、checks、schema、返回码、输入未变。POS 与原 expected.json 一致。BAD、STALE 均须直接读取全局 reason，不能回退为逐项值或 OK。保留机器矩阵和 22 份结果。另跑原卡规定回归和反证，真实原件独立判断，不能用观察器自证。
