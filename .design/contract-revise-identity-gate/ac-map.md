# REQ-REVISE-IDENTITY-POLICY · ac-map.md

- feature：contract-revise-identity-gate ｜ R 阶段：R3 ｜ 生成时间：2026-12-01 13:25 +0800 ｜ 依据 HEAD：2e8d991
- 追溯：REQ-REVISE-IDENTITY-POLICY ↔ 卡片 C1/C2/C3（contracts.md）↔ task_id（task-map.md）↔ AC（本文件）↔ 证据（evidence/）

| AC | 陈述（Given/When/Then） | 证据采集方式 |
|---|---|---|
| AC-1 | Given 当前链 latest revision 已声明 legacy_identity_v1，When revise envelope 缺 identity_policy 槽位，Then 事务内拒绝 `E_CONTRACT_IDENTITY_POLICY_MISSING`，且 `task_contract_revisions` 链 revision 列表不变（append-only 零污染） | Rust 单测（扩 task_collab_tests_projection.rs 负矩阵区），断言错误码 + revisions 列表，写 evidence/end-to-end-evidence.md §AC-1 |
| AC-2 | Given 当前链 Unresolved（latest 无可解析 policy），When revise envelope 缺槽位，Then 同码拒绝；When envelope 显式 `identity_policy=legacy_identity_v1`，Then 允许落库且 claim 侧 `get_current_task_contract_policy_state` 转 `Declared(legacy_identity_v1)`；When 显式 `role_worker_v1`，Then 走既有 worker 凭据门禁升级路径（现状保留） | Rust 单测（重锚臂 + 升级臂），§AC-2 |
| AC-3 | 既有负矩阵回归：role_worker revise 的显式 legacy 降级 / 隐式缺槽位拒绝（task_collab_tests_projection.rs:1460-1477）与拒绝后链不污染（:1479-1491）断言零修改、全绿 | `cargo test -p cw_daemon task_collab` 全绿记录，§AC-3 |
| AC-4 | CLI 预检：Given 缺槽位 envelope，When `cw.py task contract-revise`（或直接调用分支逻辑），Then 在 `route_task_write` 前以 RC=2 输出 `E_CONTRACT_IDENTITY_POLICY_MISSING` 且 daemon RPC 未被调用；Given 含可解析槽位 envelope，Then 预检放行 | Python 新建 tests/test_cli_contract_revise_preflight.py（stub route_task_write/daemon client），§AC-4 |
| AC-5 | 合法回归：current=Some(legacy)+new=legacy 显式 revise 成功，contract_hash 链续接；全量 `cargo test -p cw_daemon task_collab` + `py -3 -m pytest tests/ -q` 回归绿 | 全量测试输出记录，§AC-5 |
| AC-6 | 实施基于 HEAD 2e8d991，不得覆盖并行提交；git diff 仅触及 contract 卡 C1/C2/C3 的 target_file 白名单 | `git rev-parse HEAD` + `git diff --stat` 对账，§AC-6 |

人工 AC 判据：AC-1/2 以 Rust 断言（错误码 + revision 链不变 + policy state 转换）为准；AC-4 以 RC 与 stub 调用计数为准；AC-3/5 以测试退出码 0 为准；AC-6 以 git 对账输出为准。评审注意点（主理人派工明示）：本单是 CLI 门禁新增校验，评审须专项复核对既有 revise 流程的兼容（健康 legacy 链 envelope 需带槽位的输入变更已在卡 C1 声明）。
