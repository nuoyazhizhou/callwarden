# REQ-15 · 两卡独立整改

Role Team Lead，RuntimeRole 内部 Planner，Task 见 ownership.json，Skill requirements-cw 与 cw-planner-architect。Allowed 规划、建卡、只读核验。Forbidden 代领、裁决、历史回填与部署。Handoff 各现场主理人 → 独立 Executor。
存量精简链。用户仅接受独立补验及回归通过的卡。CLIENT 已单独集成。R2、ALM 分别沿用冻结 AC，补足缺口，均为 P1 must。历史只读。R4 HOLD。共享规则及模板、锁策略、MCP 写路径、权限、数据库 schema 不动。
## 决策与未决项
采用同一修订版本重走独立四棒及故障注入。否决直接接收关单摘要，无法覆盖未跑路径。否决修改已关单版本，破坏可追溯性。R2 选排他发布与同事务持久回执，否决 rename 覆盖与单缓存。ALM 选与规程绑定的模拟及真实失败对照，否决只删关键词。各卡异常矩阵见 test-plan。已定为原合同语义与单写入者。待核为现场磁盘、候选产物与测试集。阻断为现有存储或受保护调用无法满足授权、原子性或证据条件，此时停交内部 Planner。回滚为隔离不合入，集成后由原主理人按提交逆向回退。
历史依据 C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/req15-r2-compat-alm-20261219/integration 下各卡 hold.md 及 readback.json。设计沿用 044b048b 中原 AC，当前范围以本次文件为准。
