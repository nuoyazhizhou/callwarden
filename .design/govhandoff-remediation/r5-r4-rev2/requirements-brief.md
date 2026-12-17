# REQ-15 · GOV-HANDOFF · CR-20261216-02

Role=planner / RuntimeRole=design-only / Task=T-1797389630341-877efb54、T-1797389661962-e4366da8 / Skill=requirements-cw、cw-planner-architect、callwarden-alm / Allowed=设计、协调修订 / Forbidden=代领实施、代审关单、切生产 / Handoff=R5 执行、R4 只读设计。

已有 Rust daemon 存量迭代，沿用两张独立根卡，用户已确认先实施 R5、同步只读设计 R4。canonical workspace 1 / 4baea3ff12c2ea5c，代码基线 05388b1db36b046c8d254bbd40a5e3d41c31f4a7。历史依据见 evidence/T-1797329735638-34f331e8/tester/r1/verification-report.md 和 docs/reports/REQ-15-handoff-evidence-audit.md。仅在本次 Task Contract 生效后按本目录执行。原步骤不变。R1/R2 合同及其他任务均不改。

风险集中在历史合成事件、错误执行者归属、多个任务并发修改同一文件。变更不涉及锁策略、MCP 写路径、权威优先级、生产提示模板或部署。R4 在本轮只交付设计意见，原实现步骤及验收待后续单独放行。
