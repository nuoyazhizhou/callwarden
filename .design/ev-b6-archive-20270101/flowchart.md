# R1 执行顺序

```mermaid
flowchart LR
 EV --> I[EV-INT]
 B6P --> H[B6-HIST]
 B6BIN --> H
 B4 --> H
 F401 --> H
 R2 --> A[EV-ARCH]
 CLI --> A
 G1 --> A
 I --> Q{每卡独立验收}
 H --> Q
 A --> Q
 Q -->|缺证或冲突| B[本卡保全现场和阻塞]
 Q -->|同版达标| R[本卡独立评审和裁决]
```

三卡无互相前置。图中 Q 分别执行，无需全体等待。
