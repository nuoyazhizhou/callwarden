# REQ-15 · GATE-A-REPORT · 修复全局报告结构并补互操作断言

来源 T-1797831688180-2903f7c0，候选基线 85a2b5e9cff2eb98013425515d2f64f797233162。旧卡只读。新卡 step 顺序如下，Owner 均为 Executor。

1. tests/fixtures/gate_observer_v1/schema.json · $defs.report · AC-A1 条件化全局 reason。无效输入须 INCOMPLETE、空 checks、INVALID_INPUT。整批 STALE 须顶层及已知项 BINDING_MISMATCH。其余按项结果保持原格式，未知键仍拒绝。
2. tests/test_gate_observer_contract.py · TestSchemaRejection · AC-A2 增加两种全局合法报告与缺失、互换、额外字段、错误状态、错误项原因、普通按项 INCOMPLETE 的正反对照。先用旧 schema 复现，再验证新 schema。

## 逐条验收

- A 读原接口及正例，独立构造符合统一解释的目标报告。复现 BAD 被旧版拒绝，确认修后通过，旧 STALE 缺键须拒绝。旧 56 项逐名保留并通过、增量单列。A 原签名偏差单独登记，清单不可自引或事后覆盖。
- AC-X 两个终版锁 SHA 后由主理人协调交叉，裁决前独立 Tester 核对 12 冻结向量 + 10 历史样本。每例状态、理由作用域、schema 联合 22/22，正例严格相等。任一侧更新均重验。
- 原标准不放宽。仅白名单，单步单文件，反证须到目标断言。独立 Reviewer、Tester、Adjudicator 同版四棒，原始结果和不可变清单分轮，缺项或冲突不得进裁决。
- 不部署、不联网、不安装、不碰共享数据做实验。治理仅 canonical，令牌只在内存。交回原主理人串行集成回收。

逐项保存命令、版本、完整输入标识、实际结果、目标分支、失败对照、原件路径和散列。证据不足写 GAP。
