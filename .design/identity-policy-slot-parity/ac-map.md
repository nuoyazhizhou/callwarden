# ac-map.md · identity-policy-slot-parity

- feature：identity-policy-slot-parity ｜ R 阶段：R3（验收基线，随基线冻结）
- 生成时间：2026-12-01 16:30 +0800 ｜ 依据 HEAD：dcc461b987b77fae029eb5b5b36291ce51044d31
- 证据采集方式逐条写明；证据指针统一落 `.design/identity-policy-slot-parity/evidence/end-to-end-evidence.md`（AC 索引）与 `db-audit-array-slot-tasks.md`（AC-6）。

| AC | 陈述 | 验证方法 | 判据（pass 条件） |
|---|---|---|---|
| AC-1 | read 侧数组槽位可解析：`policy_from_envelope_payload` 对 `identity_policies:["p"]`（p ∈ 合法枚举）返回 `Some(p)`，与 `parse_identity_policy` 同输入同结论 | cargo test 单测矩阵（卡 C2，role_worker.rs #[cfg(test)]） | 判定矩阵 8 行断言全绿；既有 :1007-1013 断言零修改通过 |
| AC-2 | 一致拒绝：0/≥2 元素数组、双槽位、非法元素 → read 侧 None（Unresolved fail-closed），与门禁侧 Err 方向一致 | cargo test 单测矩阵 + helper parity 断言 | 断言全绿；无新增错误码、调用点零改动（diff 核对） |
| AC-3 | 端到端路由恢复：revise 数组槽位 envelope → 门禁放行落库 → `get_current_task_contract_policy_state` = `Declared(声明 policy)`；create 数组槽位 envelope → 回读臂（task_collab.rs :3499-3509）不再误拒 | cargo test 集成测试（卡 C3，task_collab_tests_projection.rs / task_collab_tests_governance.rs） | 新增集成断言全绿；既有 policy-state 断言（:1704/:1775 域）零修改通过 |
| AC-4 | 双层一致性：CLI 预检（cli/main.py :6359-6383，本就接受数组）与 daemon read 侧修复后语义一致，CLI 零改动 | 既有 tests/test_cli_contract_revise_preflight.py 回归 + evidence 记录"CLI 无需改动"的依据 | 既有预检测试全绿；git diff 不含 cli/main.py |
| AC-5 | 回归与基线对账：cargo test -p cw_daemon（task_collab/task_loop/policy 域）全绿；pytest 对账 REQ-PYTEST-BASELINE failure-ledger 无新增红项 | cargo 全量相关域 + 与基线 ledger 逐项比对（放行前提 open-02） | cargo 全绿；ledger 比对无本单引入新增失败；证据落 end-to-end-evidence.md |
| AC-6 | 既有落库数组槽位任务处置明确：只读审计枚举最新 revision payload 含 `identity_policies` 键的任务，逐条记录修复后 claim 行为（自愈 Declared / 无迁移） | 只读 SQL 审计（卡 C3），产出 db-audit-array-slot-tasks.md | 审计清单完整（含"0 条"结论亦须记录）；每条给出修复后 policy state 预期 |

## AC 反推锚定一致性（R2 复核结论）

- AC-1/2 的目标函数与判定矩阵：role_worker.rs :114-124（read）与 :54-93（parse），已逐行复核。
- AC-3 的集成路径：revise 门禁臂 task_collab_contract.rs :1190-1215、落库 task_contract_revise.rs :130-155、回读臂 task_collab.rs :3499-3509、三态读取 task_collab.rs :1292-1316——均已只读核实，无锚定推翻 R0 验收设计的情形。
- AC-5/6 依赖 open-02 / open-01，分别阻塞/证真路径已在 gate-card.md 登记。
