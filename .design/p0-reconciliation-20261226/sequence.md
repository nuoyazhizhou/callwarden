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