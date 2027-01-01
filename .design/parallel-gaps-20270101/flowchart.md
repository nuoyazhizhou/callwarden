# 五窗口并行

```mermaid
flowchart LR
 G1 --> G2
 RPC --> G2
 CLI --> WIRE
 PREQ --> DEP
 CLI --> EV
 G1 --> EV
 ADOPT --> EV
 B6P --> B6BIN
 DEP --> Q{按各自合同独立核验}
 EV --> Q
 B6BIN --> Q
 Q -->|有缺口| R[同单阻塞留证]
 Q -->|达到本卡目标| S[本卡独立评审和裁决]
```

图中 Q 是每卡独立检查，不要求互等。E06 保留原窗口。G3、E2E、G4 的原依赖不变。
