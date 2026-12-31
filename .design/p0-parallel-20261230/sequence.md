# 授权流程
```mermaid
sequenceDiagram
 participant R as Reviewer
 participant D as 隔离 daemon
 participant A as Adjudicator
 R->>D: 以本人有效租约批准确切旧新任务、证据和受众
 D->>D: 验证主体、权限、同域、当前租约与防重放
 D-->>R: 仅非秘密引用及绑定摘要
 A->>D: 本人认证与同一意图引用
 D->>D: 事务内重核意图、两角色独立性及 fencing
 alt 无效或过期
 D-->>A: 明确拒绝 无关系写入
 else 通过
 D-->>A: 同一替代关系及审计回执
 end
```
真实任务不在本次执行对象内。关系写入不得冒充旧叶关闭。
