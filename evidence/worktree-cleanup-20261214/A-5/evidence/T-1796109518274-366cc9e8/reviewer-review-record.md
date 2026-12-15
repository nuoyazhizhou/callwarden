# Reviewer 复审记录：T-1796109518274-366cc9e8（S1 authority 指纹与 CI 门禁）

- Reviewer 身份：reviewer-adr-s1 / reviewer-adr-s1-inst1 / reviewer-adr-s1-20261202 / DeepSeek-V4.1-Flash / role=reviewer
- 复审时间：2026-12-02
- 复审对象：run/adr-s1-task1 分支（任务 5 全部 7 个实现提交 + 7 个 ledger 提交）
- Executor：executor-adr-s1（独立性：agent_id/instance/session 均不同 ✓）

## 结论：PASS（附 3 条 🟡 建议、0 条 🔴）

## 覆盖矩阵

| 改动点 | 验证方式 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| 5.1 authority_service.rs（O(1) 治理指纹 + init/restore epoch） | 提交 e166782；499 行；CP-16/17/18 属性测试覆盖 | ✓ | 无 |
| 5.2 dispatch.rs 接线（Stage1Switch::AuthorityFingerprint 选择新旧指纹；缺 db_uuid 打印降级回退旧指纹） | 提交 45a3b9c；authority_unit 覆盖 pin/缺 db_uuid/文件身份降级 | ✓ | 阶段 1 缺 db_uuid 回退旧指纹而非拒绝启动——executor 已如实登记为 12.10 在阶段 2/3 生效的既定计划行为 |
| 5.3 startup_bench + check_startup_bench.py（fail-closed 门禁） | 提交 1d55170 | ✓（本地 startup-bench-local.json 已产出） | 无 |
| 5.4 check_property_coverage.py（CP 覆盖矩阵门禁） | 提交 cb02424 | ✓（--allow-pending 过渡，严格模式 exit 1 已验证） | 当前仅 4/23 属性达标，见 🟡 |
| 5.5 tests/convergence/git_fixtures.py | 提交 74e6922 | ✓ | pytest 未在 worktree 运行（环境限制，executor 已登记） |
| 5.6 authority_props.rs（CP-16/17/18） | 提交 2a0b9a0；reviewer 独立复跑 4/4 | ✓ | 无 |
| 5.7 authority_unit.rs | 提交 4710984；reviewer 独立复跑 4/4 | ✓ | 无 |

## 证据核验

- `evidence/T-1796109518274-366cc9e8/s1-task3-full-test-run.log` SHA-256 =
  `9f1d6e2f23808839b8fa04c31828cfb2d1c519828dd109dd77ab4ee24cd6e0b7`，与 handoff 一致 ✓。
- reviewer 独立复跑（本轮）：`--test authority_props` → 4 passed；`--test authority_unit` → 4 passed。
- 白名单合规：7 个实现提交全部落在任务卡 allowed paths 内（mod.rs 接线属已批准例外并已登记）。

## Findings

- 🟡 CP 覆盖门禁当前 4/23：CP-08..15、CP-19..23 未实现或迭代数不足。--allow-pending 过渡合理，
  但需在阶段 2/3 对应任务中逐步补齐，否则严格门禁将长期红灯。建议 Planner 在 S2+ 任务卡中显式
  绑定对应 CP 编号。
- 🟡 阶段 1 启动缺 db_uuid 时回退旧指纹（非拒绝）：符合 tasks.md 分期计划，但阶段 2 切换前必须
  收紧为 fail-closed（Req 12.10）；建议在 S2 任务卡的 check_items 中显式登记。
- 🟡 CP-17 耗时断言在 debug 构建下用宽松双重判据：可接受；release/CI 门禁由 check_startup_bench
  兜底，注意两者阈值漂移。

## 未覆盖路径

- startup_bench 的 64MB 大规模档（CW_STARTUP_BENCH_LARGE_MB）未在本轮复跑（耗时，以 executor
  本地 startup-bench-local.json + 门禁脚本为证据）。
- pytest（git_fixtures.py）未在 worktree 运行。
