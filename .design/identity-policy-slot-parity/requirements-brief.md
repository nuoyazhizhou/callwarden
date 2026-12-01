# requirements-brief.md · identity-policy-slot-parity

- feature：identity-policy-slot-parity ｜ R 阶段：R0-R3（planner 只读核实 + 契约设计 + 建单，不派实施）
- 生成时间：2026-12-01 16:30 +0800 ｜ 依据 HEAD：dcc461b987b77fae029eb5b5b36291ce51044d31
- 来源：单 B 评审 verdict V-444fd55f9f9d4acc3baa71d7 finding RG2-05（REQ-REVISE-IDENTITY-POLICY 相邻缺陷）
- REQ-ID：REQ-IDENTITY-SLOT-PARITY ｜ slug：identity-policy-slot-parity

## 缺陷陈述（reviewer 原始 finding + 本角色只读复核）

**parse/read 两侧 identity policy 槽位语义不一致**：

- **parse/门禁侧**（接受数组槽位）：`parse_identity_policy`（rust_ext/src/daemon/task_loop/role_worker.rs :54-93）显式接受 `identity_policies` 单元素数组并等价单 policy（:76-89，"保持单 policy 语义"，属 P0-L 有意设计，单元测试 :963-1013 固化）；`envelope_has_policy_slot`（task_collab.rs :826-833）两键均判存在；CLI 预检（cli/main.py :6359-6383）同语义镜像。revise 门禁臂（task_collab_contract.rs :1190-1215，单 B 新增）经 `parse_identity_policy` 判定"任一可解析 policy 存在"即放行落库。
- **read/claim 侧**（只认字符串键）：`policy_from_envelope_payload`（role_worker.rs :114-124）**只读 `identity_policy` 字符串键**，数组槽位返回 None。消费点：`get_current_task_contract_policy_state`（task_collab.rs :1292-1316，claim/next_action/prompt 路由）→ 数组槽位 revision 落库后 policy state = **Unresolved → fail-closed**。
- **落库路径无归一化**：bootstrap（task_contract_bootstrap.rs :157-180 + :255）与 revise（task_contract_revise.rs :130-155）均把 canonical envelope **原样序列化落库**，不改写数组槽位。

**症状差异（两侧路径不对称）**：

- **revise 侧（主缺陷）**：数组槽位 envelope 通过 daemon+CLI 双层门禁 → 落库 → claim 侧 Unresolved fail-closed。append-only 链无法回滚，浪费一轮编排（同 T-1796 r2 失误根因模式）。**方向是 fail-closed，不是绕过**。
- **create 侧（reviewer 判断"同样存在"，复核确认）**：task_collab.rs :3499-3509 有事务内回读 exact-match 臂（`policy_from_envelope_payload(persisted) != Some(policy)` 即拒），数组槽位 envelope 在此被**误拒**——caller 语义声明与落库一致却报 E_TASK_IDENTITY_POLICY_MISMATCH"与 caller 声明不一致"（误导性错误信息 + 浪费编排），同样 fail-closed 非绕过。

**消费点全量清单（read 侧受影响面）**：task_collab.rs :1128（P0-L bootstrap repair Already-Resolved 判定）、:1273/:1292-1316（policy 路由/三态）、:3500（create 回读臂）、task_collab_contract.rs :559（P0-L policy repair 判定）、task_collab_lease.rs :104（claim）、task_collab_query.rs :1083、task_prompt/context.rs :190。

## 目标（二选一的方向裁决由 planner 设计，见 gate-card.md 方案对比）

对齐 parse/read 两侧槽位语义：数组槽位要么 read 侧也能解析（方案 A），要么门禁侧拒绝（方案 B）。**裁决：方案 A（read 侧对齐）**，理由与被否决方案见 gate-card.md。

## 兼容约束（用户既定）

1. 不破坏既有 `legacy_identity_v1` 字符串槽位任务（字符串路径行为零变更）。
2. 既有已落库数组槽位任务（链 Unresolved）的处置策略需设计——裁决见 contracts.md 卡 C1 处置段与 task-map 放行条件。
3. P0-L 显式 legacy 重锚豁免路径（单 B 设计，task_collab.rs :1128 / task_collab_contract.rs :559）语义不变。

## 澄清记录

无需澄清（≤3 轮封顶，未触发）：派工单已给全目标、锚点、AC 建议与兼容约束；锚点全部只读复核一致，无互斥 AC，走**精简链**（存量仓缺陷修复迭代，参照单 B 模式）。
