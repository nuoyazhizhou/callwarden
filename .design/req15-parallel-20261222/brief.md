# REQ-15 · 三卡并行
Role Team Lead · RuntimeRole Planner design-only · Skill requirements-cw / cw-planner-architect · Allowed 冻结、建卡、只读核对 · Forbidden 代领、生产变更 · Handoff 现场主理人。

用户确认三张独立 P1 卡，分别解决文件超线、并发等待和观察器误报。范围以 cards.json 与各自 steps.json 为限。Rust 统一从已归档隔离组合 e0e3d9f834d773bec296520f28530a54acc4f642 新建工作树，cw-alm 使用 e74e4e8127dff975ec05ab3b9d8013b9663cd9e3。不依赖另两卡的未提交成果。各自执行相关回归，关单交回原主理人按 R2-SPLIT → BLOBSTORE-CONCURRENCY → GATE-B-COMPAT 串行复核与集成，保留原始证据后回收。G3 由原主理人独立观察。R4、部署和共享刷新暂停。
