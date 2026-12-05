# contract r2→r3 evidence（T-1796090376982-888a4f2c）

## 修订理由（BLOCKED 回路）
- executor-supersede-term-01 claim step#0 被拒：`E_TASK_IDENTITY_POLICY_MISMATCH: 合同 revision 缺少可解析 identity_policy，禁止 claim（禁止隐式降级为 legacy）`
- DB 实证：r1 envelope_payload 含 identity_policy='legacy_identity_v1'；r2 缺该字段（planner 备料遗漏、adjudicator 入库未察觉），daemon get_current_task_contract_policy_state 只读最新 revision → Unresolved → task_collab_lease.rs:163-170 fail-closed。
- r3 内容：r2 条款原样继承 + identity_policy 显式恢复 legacy_identity_v1 + AC-5 锚点更新 1f3efd9e→03f068a（漂移由相邻单 T-1796091515334 提交 03f068a 引入，与本单 claim 检查不同代码区）。

## 附带发现（建议 follow-up，另立单）
- daemon 门禁缺口：handle_task_contract_revise 仅在 current policy=role_worker_v1 时强制新 envelope 声明 policy；对 legacy 任务允许追加完全缺 identity_policy 槽位的 envelope（envelope_has_policy_slot=false → new_policy=None 无校验），追加后任务永久 Unresolved 不可 claim。本次 r2 即由此写入。建议门禁：legacy 任务新 revision 必须解析出合法 policy 或显式继承当前 policy。

## 修订主体
- adjudicator（注册实时身份）持独立 reviewer lease（holder=callwarden-alm-reviewer，三元组分离）提交 contract_revise。
- expected_previous_hash=sha256:129a6feccd1a11fd6483c5895681a249985600e87c6e495ef7199eb8964f7bf4（r2）。
- request_id：全新自造 uuid。
