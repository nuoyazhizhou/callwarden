# REQ-15 · GOV-HANDOFF · CR-20261216-01

Role=planner / RuntimeRole=design-only / Task=T-1797389495976-3eb50af4、T-1797389569363-54e74f60 / Skill=requirements-cw、cw-planner-architect、callwarden-alm / Allowed=设计和修订协调 / Forbidden=代领、代审、关单、部署 / Handoff=独立双人办理修订后由用户指派执行。

2026-12-16。已有 Rust daemon 存量迭代，精简链。用户已确认上版架构复核方案和两卡实施次序。主线输入 a65abb47435a4f8f3b72eeb0fe5b1cdaf233ead7。workspace 1 / 4baea3ff12c2ea5c。范围只含 R1、R2，保留原根卡、步骤、角色合同及历史。GOV-HANDOFF 另外五卡不随本变更修订。

目标是让已退回或陈旧的裁决、被替换的证据在状态变更前可识别。P3-G 清单追加、R-F1 评审附件哈希差异及 OBS-001、P3-D 作为回归模型，不得改历史记录。主风险是跨轮次放行、归档竞态和恢复误拒。R1 先实现消费端，R2 后接生产端，两卡合并测试前禁止单独发布。这里的生产端指产生证据引用的 report / handoff，验证只在隔离环境进行。

上层原目录为初始设计。针对本两卡，rev2 生效后以本目录合同、验收及任务映射为准。不得用派工文本替代 daemon 回读。若修订未成功或有人抢领，停在协调阶段。
