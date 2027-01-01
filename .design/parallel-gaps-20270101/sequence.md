# DEP 实验边界

```mermaid
sequenceDiagram
 participant F as 私有合成夹具
 participant D as 隔离 daemon
 participant V as 独立复核
 F->>D: 记录版本和能力，以不同载体建单
 D-->>F: 合同、投影和声明可见性
 F->>D: 同版合法身份尝试领取
 D-->>F: 结果或拒绝码及前后状态
 F->>V: 隔离测试对照、原始输出和差异
 V-->>F: 复现一致或阻塞
```
