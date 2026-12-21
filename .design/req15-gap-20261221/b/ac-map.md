# REQ-15 · GATE-B-STALE · 补齐 STALE 全局原因及反证

来源 T-1797831688180-30be2142，候选基线 661b714d0fb4e3aac34194018f8400bdfae81980。旧卡只读。新卡 step 顺序如下，Owner 均为 Executor。

1. tools/gate_observer.py · main · AC-B1 只在整批 STALE 时补顶层 reason，复用已有 BINDING_MISMATCH 常量。保持每项、数量、顺序、摘要、诊断、退出语义和其他状态。
2. tests/test_gate_observer.py · _assert_vector_outcome · AC-B2 星号向量按全局断言，不用缺省值补缺键。覆盖 review_round 漂移、plan_sha256 不一致、重复键优先、按项缺件、正常正例。删掉全局 reason 后相关断言必须失败。

## 逐条验收

- B 使用真实命令、单独检查 12 组冻结向量、误删全局键变异反证。旧 50 项逐名保留并通过、增量单列。隔离离线 Rust 工具链。全套与包检查，预存失败逐名对照。
- AC-X 两个终版锁 SHA 后由主理人协调交叉，裁决前独立 Tester 核对 12 冻结向量 + 10 历史样本。每例状态、理由作用域、schema 联合 22/22，正例严格相等。任一侧更新均重验。
- 原标准不放宽。仅白名单，单步单文件，反证须到目标断言。独立 Reviewer、Tester、Adjudicator 同版四棒，原始结果和不可变清单分轮，缺项或冲突不得进裁决。
- 不部署、不联网、不安装、不碰共享数据做实验。治理仅 canonical，令牌只在内存。交回原主理人串行集成回收。

逐项保存命令、版本、完整输入标识、实际结果、目标分支、失败对照、原件路径和散列。证据不足写 GAP。
