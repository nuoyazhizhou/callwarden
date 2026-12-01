# contracts.md · identity-policy-slot-parity

- feature：identity-policy-slot-parity ｜ R 阶段：R3（契约与基线）
- 生成时间：2026-12-01 16:30 +0800 ｜ 依据 HEAD：dcc461b987b77fae029eb5b5b36291ce51044d31
- 追溯权威在 `task-map.md`（REQ ↔ 卡片 ↔ task_id ↔ AC ↔ 证据）；本文件只定义卡片。

## 卡 C1：read 侧槽位解析对齐（唯一生产代码改动卡）

**符号锚定**：`policy_from_envelope_payload`（rust_ext/src/daemon/task_loop/role_worker.rs :114-124，pub fn）｜ reuse/extend/new 判定：**extend**（函数签名与调用点不变，内部解析扩展）｜ 依据：全量调用点清单（requirements-brief.md 消费点清单）均为 `&str -> Option<String>` 签名消费，扩展内部实现零调用点改动。

**契约**：

- 入参：`payload_json: &str`（已落库 canonical envelope JSON 字符串）。
- 出参：`Option<String>` —— 语义扩展为「与 `parse_identity_policy` 等价的可解析 policy，或 None」。
- 判定矩阵（与 parse 侧逐行对齐）：
  | payload 形态 | parse_identity_policy（门禁侧） | policy_from_envelope_payload（read 侧，改后） |
  |---|---|---|
  | 无槽位 `{}` | Err(POLICY_REQUIRED) | None（现状不变） |
  | `identity_policy` 非空字符串 | Ok(policy) | Some(policy)（现状不变，trim 后非空） |
  | `identity_policy` 空/全空白 | Err | None（现状不变） |
  | `identity_policies` 恰 1 元素非空字符串 | Ok(policy) | **Some(policy)（本单新增）** |
  | `identity_policies` 0 或 ≥2 元素 | Err | **None（Unresolved fail-closed，方向与门禁拒绝一致）** |
  | 数组元素非字符串/空 | Err | **None** |
  | 双槽位同现 | Err(multiple) | **None（Unresolved）** |
  | 非 object / 非法 JSON | Err | None（现状不变） |
- 异常路径：本函数无 Err 通道（签名不变）；一切不可解析形态统一 None，由调用方按既有三态（Unresolved）fail-closed，**不新增错误码、不改任何调用方**。
- 校验归属：read 侧不做 policy 枚举合法性校验（未知值 → `Declared(unknown)`，由调用方按既有口径 fail-closed）——与字符串槽位现状一致，不在本单扩展。
- 实现约束：**槽位提取逻辑抽为单一共享 helper**（纯函数：`&Value -> 提取结果`），`parse_identity_policy` 与 `policy_from_envelope_payload` 共同消费，结构性杜绝两侧再漂移；`parse_identity_policy` 的 Err 语义与错误信息**逐字不变**（单元测试 :963-1013 零修改全绿为硬断言）。

**既有落库数组槽位任务处置（裁决）**：方案 A 下自动自愈——已落库数组槽位 revision 经修复后 read 侧解析为其声明 policy（`Declared(policy)`），claim 按声明路由（role_worker_v1 数组链走既有 worker 凭据门禁；legacy 数组链走 legacy 原路径）。**无需迁移、无需显式重锚**：P0-L repair 路径（task_collab.rs :1128 / task_collab_contract.rs :559）对修复后的此类任务判 Already-Resolved 拒绝重复修复，语义正确。实证责任在卡 C3 审计（若审计发现 0 条则记录为假设证伪/证真）。

## 卡 C2：read 侧单元测试矩阵（role_worker.rs #[cfg(test)]）

- 入参：无（测试）｜ 出参：断言矩阵全绿。
- 覆盖：上表判定矩阵逐行 + read/gate 双侧同输入同结论的 parity 断言（共享 helper 后以直接断言 helper 输出固化）+ 既有 :1007-1013 断言零修改回归。
- 目标文件：rust_ext/src/daemon/task_loop/role_worker.rs（与 C1 同文件，串行内聚）。

## 卡 C3：端到端集成测试 + 既有库审计（task_collab_tests_projection.rs / task_collab_tests_governance.rs + evidence）

- 集成断言（落在 task_collab_tests_projection.rs，既有 policy-state 测试 :1704/:1775 同域）：
  1. revise envelope 带 `identity_policies:["legacy_identity_v1"]` → 门禁放行落库 → `get_current_task_contract_policy_state` = `Declared(legacy_identity_v1)`；
  2. create envelope 带数组槽位 → 回读臂（task_collab.rs :3499-3509）不再误拒（修复后 Some==Some）→ bootstrap 成功且 claim 路由正确；
  3. 0/2 元素数组 revise 被门禁臂拒绝（既有行为回归锚定，:1203-1215）；
  4. 字符串槽位既有回归：task_collab_tests_projection.rs 既有断言零修改全绿。
- 既有库审计（只读）：对任务库 `task_contract_revisions` 枚举最新 revision envelope_payload 含 `identity_policies` 键的任务清单，逐条记录修复后 claim 行为（Declared(policy) 自愈），产出 `.design/identity-policy-slot-parity/evidence/db-audit-array-slot-tasks.md`；0 条亦须记录（证真 open-01 假设）。

## 卡 C4：回归与证据闭环（audit）

- cargo 回归：`cargo test -p cw_daemon task_collab` + role_worker/policy 全量单测绿。
- pytest 基线对账：与 T-1796112148603-2a733bcc（REQ-PYTEST-BASELINE）failure-ledger 对账，本单改动不得引入新增红项；**放行前提：基线采集完成**（open-02）。
- 产出 `.design/identity-policy-slot-parity/evidence/end-to-end-evidence.md`（AC-1..AC-6 逐条证据指针）。

## 设计门禁四件套（gate-card.md 摘要，详见该文件）

1. 方案对比 ≥2：A（read 对齐，采用）/ B（门禁收紧，否决）/ C（落库归一化，否决）。
2. 被否决理由：B 违背 P0-L 已固化的数组等价设计+单元测试；C 改写 contract_hash 链语义，侵入两条落库路径，风险最高。
3. 异常场景矩阵 8 类：contracts.md 卡 C1 判定矩阵 8 行全覆盖（missing/空串/非串/0 元素/≥2 元素/双槽位/未知值/非法 JSON）。
4. 未决项三态：open-01（assumption）/ open-02（open，阻塞 C4 step#5）/ open-03（confirmed，开工时点重登记 HEAD）。
