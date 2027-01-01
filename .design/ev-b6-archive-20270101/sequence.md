# EV-ARCH 数据流

```mermaid
sequenceDiagram
 participant A as 写者 A
 participant B as 写者 B
 participant S as 私有工作根
 participant V as 只读复核者
 A->>S: reserve 固定轮次
 B->>S: reserve 同轮
 S-->>B: 已占用，不复用身份
 A->>S: put 已登记附件
 A->>S: seal 验证后独占发布
 S-->>A: 快照 ID 和外置摘要
 B->>S: 尝试晚写
 S-->>B: 拒绝并保持原字节
 V->>S: verify 使用外部可信摘要
 S-->>V: 一致或逐项错误
```

以上为一种获胜顺序。真实竞争要求任一进程可获胜，至多一个发布。
