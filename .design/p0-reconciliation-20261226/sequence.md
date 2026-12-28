# 每批接续

```mermaid
sequenceDiagram
  participant P as 规划
  participant D as daemon
  participant E as 执行
  participant R as 独立审核
  participant T as 独立复验
  participant A as 独立裁决
  P->>D: 读任务树、合同、工作区与投影
  alt 可复用
    D-->>P: 精确任务及当前步骤
  else 已授权且无重复
    P->>D: CLI 建单并核正式回执
  end
  E->>D: 本人绑定、租约、报告与交审
  R->>D: 核同版证据并提交 verdict
  alt 退回
    D-->>E: 仅按投影处理同单整改
  else 通过
    T->>A: 同版独立复验
    A->>D: 核前置、证据、角色隔离与裁决
    P->>D: 确认上游终态后放行下游
  end
```
所有步骤需绑定实际 ID、request、lease、fencing、证据与日志，任何角色不得借用别人的身份。缺少能力或哈希无效停在前置处。

CT-01 · 读取精确 ID → 核合同及基线 → 本人领取 → 隔离执行与逐步报告 → 独立 Reviewer → 同版复验 → 独立 Adjudicator。交接前逐次核实清单文件和摘要，失败停止并回读。

CT-02 · 先 B5a 和 A3。B5b、B5c、B5d 独立树错峰构建，D1 只读可并行。各卡独立审查、同版复验和裁决。A4 等 A3，组合回归等四项修复落定。

## CT-04 · 2026-12-27 · 并行只读取证

~~~mermaid
sequenceDiagram
  par A9
    Planner->>ExecutorA: 固定版本，核静态差异
    ExecutorA->>ReviewerA: 提案及原始摘要
  and B4
    Planner->>ExecutorB: 固定版本，追溯原件
    ExecutorB->>ReviewerB: 来源、缺口及 JUnit
  end
  Note over ReviewerA,ReviewerB: 各自独立审查和裁决，保留 A4 与未解决的证据门禁
~~~

## CT-05 · 2026-12-27 · REQ-02 B5e

~~~mermaid
sequenceDiagram
 Planner->>Executor: B5e 四项来源与单步合同
 Executor->>Executor: 组装和逐目标验证
 Executor->>Reviewer: 候选 SHA 与清单摘要
 Reviewer->>Adjudicator: 同版通过后交接
 Note over Reviewer,Adjudicator: 失败保留证据，阻断下游
~~~

## CT-06 · REQ-01 · A8 · 2026-12-27

~~~mermaid
sequenceDiagram
 Planner->>Executor: A4 固定输入与单文件范围
 Executor->>Executor: 生成、核手写说明、检验反例和幂等
 Executor->>Reviewer: 交候选 SHA 和独立清单
 Reviewer->>Adjudicator: 同版通过后提交裁决
~~~

## CT-07 · 2026-12-28 · 合入后回归与独立命名审计开发

~~~mermaid
sequenceDiagram
  par A8R
    Planner->>Regression: 合并点与两套必测集
    Regression->>ReviewerR: 同版清单、日志与 JUnit
  and B4a
    Planner->>Developer: B4 调查与替代合同
    Developer->>ReviewerD: 候选提交、迁移表和负例
  end
  Note over ReviewerR,ReviewerD: 各自审查与裁决，未通过不得放行下游
~~~

## CT-08 · 2026-12-28 · 步骤绑定回归和复测集预检

~~~mermaid
sequenceDiagram
  par B5a-T
    Planner->>ExecutorT: 固定 Rust 已修复版本
    ExecutorT->>ReviewerT: 单文件测试与双版本结果
  and B6-P
    Planner->>ExecutorP: 命名审计候选与原始清单
    ExecutorP->>ReviewerP: 必测集合与差异
  end
~~~
