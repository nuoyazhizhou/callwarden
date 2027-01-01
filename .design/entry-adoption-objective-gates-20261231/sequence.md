# 结果卡示意

```mermaid
sequenceDiagram
 participant E as Executor
 participant D as daemon
 participant R as Reviewer
 participant A as Adjudicator
 E->>D: 绑定合同并逐步提交同版证据
 R->>D: 提交任务裁决
 alt 结果未达
 D-->>R: 拒绝 PASS，允许真实 BLOCKED
 R-->>E: 原任务整改或按理由回规划
 else 条件满足
 D-->>A: 正式交接后独立裁决
 A->>D: apply 事务再查
 A->>D: close 事务再查
 D-->>A: 回读关闭事件与终态，漂移则阻塞
 end
```

级联在每一节点验证独立资格，不继承调用方对另一个任务的授权。
