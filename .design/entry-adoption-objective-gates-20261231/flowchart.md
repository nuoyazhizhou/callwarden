# R1 并行顺序

```mermaid
flowchart LR
 INT --> ADOPT
 MASTER --> ADOPT
 AUDIT --> G1 --> G2 --> G3 --> G4 --> G5 --> G6 --> G7
 RPC --> G2
 RPC --> CLI --> WIRE --> E2E
 E06[原窗 E06 保持独立]
```

ADOPT、G1、CLI 可同时预检。后续每条边表示前卡正式关闭且实物复核通过。G2 消费 RPC 的不可变对象，无须等待 CLI。E06 不借用任何新链证据。
