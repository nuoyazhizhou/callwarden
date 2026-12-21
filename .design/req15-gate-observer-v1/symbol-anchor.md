# 符号与归属
当前查询 get_stats、semantic_search 和 file_grep，未命中 gate_observer，隔离树图谱不作为覆盖保证。按固定基线复核新路径均不存在。B 只读参考 skills/test-cw/scripts/cargo_test_evidence.py 的 cmd_parse，不能以修改共享工具或挂载作为依赖。A 不编辑 daemon 的 task_collab_evidence、review_gate 或 lifecycle_apply。无相交大文件，均非 hotfix。新增 Python 单文件遵从工程行数约束，禁止越界拆分。
- GATE-A · new · docs/governance/gate-observer-v1.md · AC-A1 以冻结接口为准，定义计划、采集索引、判定输出、信任边界、旧文字 gate 迁移方式、版本变更与无权威副作用。说明如何还原脱敏案例。
- GATE-A · new · tests/fixtures/gate_observer_v1/schema.json · AC-A2 建立 Draft 2020-12 自包含 schema，$defs 下至少 plan、run、report、trace、receipt；判别五类检查，明确必填、非法结构与语义校验边界。
- GATE-A · new · tests/fixtures/gate_observer_v1/history.json · AC-A3 四张历史卡各含最小合成反例与对应正例，记录历史依据及预期原因。打包格式见 test-plan。禁止嵌入真实原件。
- GATE-A · new · tests/test_gate_observer_contract.py · AC-A4 用冻结正例及负例验证 schema、交叉引用和历史样本可复原性。四组正反对照，独立测试不调用 B，不另写判定引擎。
- GATE-B · new · tools/gate_observer_inputs.py · AC-B1 标准库离线读取、严格 JSON、受限路径、大小与哈希校验；加载 plan、run、原始 leaf。禁止导入受测项目或运行外部命令。
- GATE-B · new · tools/gate_observer_checks.py · AC-B2 实现 suite、new_ids、integrity、trace、receipt 五类通用判定，含 JUnit、libtest 原件，逐检查输出原因。
- GATE-B · new · tools/gate_observer.py · AC-B3 实现观察 CLI，稳定独立报告、聚合优先级、无覆盖与无网络/无数据库/无发布边界。不能依赖 A 或调用 daemon。
- GATE-B · new · tests/test_gate_observer.py · AC-B4 覆盖冻结向量、边界与真实产物适配、非硬编码变体、故障反证。用临时副本隔离输入，保留每次失败，输出分组 JUnit。
