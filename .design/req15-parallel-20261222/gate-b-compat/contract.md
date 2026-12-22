# GATE-B-COMPAT · 兼容 Rust junction 插行和 pytest 类级 JUnit

来源 T-1797864828702-ee2b584a / G6 original-report.json。任务 T-1797982714327-01e1e257，冻结代码 e74e4e8127dff975ec05ab3b9d8013b9663cd9e3，治理根 C:/git_work/cw-alm。唯一新树 C:/Users/wanpi/.codex/worktrees/gate-b-compat-01e1e257/cw-alm。只允许 steps.json 的目标文件。公共协议、生产部署、其他卡、锁策略、MCP 写路径与权限边界均在范围外。失败保留隔离树和所有轮次原件，撤回候选集成，不改历史。验收以 gates.json、ac-map.md、test-plan.md 与 ../sequence.md 为准。

## 方案取舍
采用观察器内受限解析，按冻结 required 集唯一反查。拒绝外部预洗、宽松吞行和全局替换点号，防止误收失败证据。

## 异常矩阵
- 有效断行唯一解析
- 独立诊断保留状态
- 截断拒绝
- 多候选拒绝
- 类名冲突拒绝
- 重复条目拒绝
- 错误或跳过不得变绿
- 输入散列变化拒绝
- 历史 STALE 保留顶层原因

## 决策
已定为本卡白名单和签字顺序。待核为基线对照、候选实测和正式回执。阻塞为身份或合同不符、越界、证据缺口及新增回归。内部问题按原卡退回，扩权交原主理人。
