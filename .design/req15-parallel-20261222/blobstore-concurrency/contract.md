# BLOBSTORE-CONCURRENCY · 消除唯一约束冲突回读时的重复加锁

来源 G6 base-normal / e0e3d9f8 / concurrent_ensure_parsed_single_row。任务 T-1797982714322-159889d8，冻结代码 e0e3d9f834d773bec296520f28530a54acc4f642，治理根 C:/git_work/callwarden。唯一新树 C:/Users/wanpi/.codex/worktrees/blobstore-concurrency-159889d8/callwarden。只允许 steps.json 的目标文件。公共协议、生产部署、其他卡、锁策略、MCP 写路径与权限边界均在范围外。失败保留隔离树和所有轮次原件，撤回候选集成，不改历史。验收以 gates.json、ac-map.md、test-plan.md 与 ../sequence.md 为准。

## 方案取舍
选择在冲突分支明确释放本地连接锁再回读，或复用同一连接的内层查询。拒绝全局串行和改 SQLite 等待参数。只修局部锁生命周期。生产策略、schema、API 均维持现状。

## 异常矩阵
- 查空后争用必须命中
- 胜者提交后准确回读
- 已存在直接返回
- 无目标行报错
- 异语言或指纹分列
- 其他 SQL 错误透传
- 超时封存进程证据
- 测试辅助逻辑不得进入生产构建

## 决策
已定为本卡白名单和签字顺序。待核为基线对照、候选实测和正式回执。阻塞为身份或合同不符、越界、证据缺口及新增回归。内部问题按原卡退回，扩权交原主理人。
