# REQ-REVISE-IDENTITY-POLICY · requirements-brief.md

- feature：contract-revise-identity-gate ｜ R 阶段：R0 精简链（存量仓迭代，免可视化 R1） ｜ 生成时间：2026-12-01 13:25 +0800 ｜ 依据 HEAD：2e8d991

## 需求原话（主理人派工）

T-1796090376982 的 r2 编排失误根因（executor 上报）：contract-revise 接受缺 identity_policy 槽位的 envelope 直接落库（append-only revision 链，无法回滚），直到 claim 阶段才 fail-closed（E_TASK_IDENTITY_POLICY_MISMATCH），浪费一轮编排。

## 只读核实结论（本角色 2026-12-01 复读源码）

### 失败面机制（已核实）

1. **claim 侧权威判定**：`rust_ext/src/daemon/task_collab.rs:1276-1316` `get_current_task_contract_policy_state` 读**最新 revision** envelope，`policy_from_envelope_payload` 解析不出 policy → `TaskContractPolicyState::Unresolved` → claim fail-closed（绝不静默按 legacy 放行）。
2. **revise 侧现状门禁（缺口所在）**：`rust_ext/src/daemon/task_collab_contract.rs:1033` `handle_task_contract_revise` 内 "P0-L step2：revise 的 policy 路由" 块 **:1181-1201**：
   - `current_policy = get_current_task_contract_policy(&tx, task_id)`（:1183 附近）；
   - `new_policy`：envelope 有槽位则 `parse_identity_policy` fail-closed 解析（:1188-1194），**无槽位 = None**；
   - 唯一拒绝臂 **:1198-1201**：`current_is_role_worker && new != role_worker` → `ERR_POLICY_MISMATCH`（即 E_TASK_IDENTITY_POLICY_MISMATCH）。
3. **缺口两条臂**（均直接落库）：
   - `current=Some(legacy_identity_v1)` + `new=None`（缺槽位）→ 放行 → latest revision 变 Unresolved → claim fail-closed。**这正是 r2 失误的精确路径**——r3 envelope 的 `source_provenance` 自述印证：「r2 envelope 缺槽位导致 TaskContractPolicyState::Unresolved、claim fail-closed（E_TASK_IDENTITY_POLICY_MISMATCH）的编排失误」；
   - `current=None`（Unresolved 链）+ `new=None` → 放行 → broken 链被继续污染且永远无法自愈。
4. **既有负矩阵回归锚**：`rust_ext/src/daemon/task_collab_tests_projection.rs:1460-1477`（role_worker revise：显式 legacy 降级、隐式缺槽位均已拒）；`:1479-1491` 拒绝后 revision 链不受污染。
5. **CLI 入口**：`cli/main.py` contract-revise 分支 **:6335-6394**：envelope 读取与 JSON object 校验 **:6349-6355**，随后经 `route_task_write("task.contract_revise", ...)`（**:6385**）送 daemon 权威写点；本地 SQLite fallback 被显式禁止（:6372-6379）。CLI 侧目前无任何 identity_policy 预检。
6. **create 侧对照（左移先例）**：`cli/main.py:4617-4618` task create 缺 envelope 时显式注入 `identity_policy: legacy_identity_v1`；`task_collab.rs:726-800` `resolve_task_create_identity_policy` 在 create 时已 fail-closed——create 有门禁、revise 没有不对称。

## 需求（派工原文 + 本角色设计决策）

- contract-revise **写入前**校验 envelope 含可解析 identity_policy，fail-closed 左移到写入时；
- 新错误码 `E_CONTRACT_IDENTITY_POLICY_MISSING`；
- legacy 任务（contract 无 policy 槽位 / 历史 revision 无该字段）处理策略需设计并写明理由（方向：显式 legacy 标记豁免 vs 全量 fail-closed）；
- 约束：不破坏既有 legacy 任务的 contract-revise 能力，且不洗白无效 envelope；
- 有单测；验收：缺 policy 的 envelope 在 revise 时被拒；合法 envelope 与 legacy 已有链不受影响。

## 范围声明

- 本派工只建单、不实施；设计材料落 `.design/contract-revise-identity-gate/`。
- **注意**：`rust_ext/src/daemon/task_collab_contract.rs` 当前有并行在途修改（git status M），实施放行前须主理人对账（见 gate-card open-02）。
