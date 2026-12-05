# REQ-REVISE-IDENTITY-POLICY · contracts.md（contract 卡片）

- feature：contract-revise-identity-gate ｜ R 阶段：R3 ｜ 生成时间：2026-12-01 13:25 +0800 ｜ 依据 HEAD：2e8d991
- 卡片数：3（daemon 权威门禁 / CLI 预检 / 测试与证据）

## 设计决策：legacy 链处理策略（写明理由）

**采用「槽位硬门禁 + 显式 legacy 重锚豁免」**：

1. 任何新 revision envelope **必须含可解析 identity_policy 槽位**（缺槽位 → `E_CONTRACT_IDENTITY_POLICY_MISSING`）。理由：claim 侧（task_collab.rs:1276-1316）只看最新 revision 的可解析性，缺槽位 revision 落库即制造 Unresolved → claim fail-closed，这是 r2 失误的精确路径；「无槽位按 legacy 原路径继续」的 revise 侧旧注释（task_collab.rs:822-824 语义）在 create 侧已被 resolve_task_create_identity_policy 的 fail-closed 取代，revise 侧必须对齐。
2. `current=Declared(X)` + `new=Some(X≠X)`：X=role_worker 时沿用既有 `ERR_POLICY_MISMATCH` 降级拒绝（:1198-1201 不动）；X=legacy 时若显式声明 role_worker_v1 → 走既有 worker 升级路径（凭据门禁全开，现状行为保留）。
3. `current=Unresolved`（broken 链，含历史无槽位 revision）：**显式声明 `legacy_identity_v1` 允许重锚**（豁免）；显式声明 `role_worker_v1` 允许（既有 worker 升级路径，凭据门禁强制）；缺槽位拒绝。
   - **为什么不是全量 fail-closed**：全量拒绝会让 broken legacy 链永久冻结，直接违反「不破坏既有 legacy 任务的 contract-revise 能力」。显式声明 = 写入者主动担责，非静默默认；先例：T-1796 r3 envelope 正是以显式恢复 `identity_policy: legacy_identity_v1` 修复 r2 失误（source_provenance 自述）。
   - **为什么不是无条件豁免**：缺槽位静默放行 = 洗白无效 envelope，r2 失误即此路径。
4. `current=NoContractRevision`：contract-revise 本就要求既有 Task Contract，该态由既有参数校验拒绝，本单不新增行为。

## 卡片 C1：daemon 写入点门禁 `handle_task_contract_revise`（fix）

- **req**：REQ-REVISE-IDENTITY-POLICY ｜ **action**：fix
- **target_file**：`rust_ext/src/daemon/task_collab_contract.rs`
- **符号锚定**：`extend`（`handle_task_contract_revise` :1033 起的既有函数，在 :1181-1201 policy 路由块内**追加**拒绝臂，不改 :1198-1201 既有 role_worker 降级臂）
- **入参**：既有 `params.envelope`（object）；无新增参数。
- **出参/行为**：
  - `new_policy = None`（`envelope_has_policy_slot` 为 false）→ 一律 `reject!("E_CONTRACT_IDENTITY_POLICY_MISSING", ...)`，错误消息须含处置指引（补 `identity_policy` 槽位；broken 链可显式声明 legacy_identity_v1 重锚）；
  - `new_policy = Some(合法值)`：按上文设计决策第 2/3 条路由（role_worker 降级臂原样保留）；
  - 拒绝发生在 dedupe 之后、envelope append **之前**的同事务内，失败整事务回滚（append-only 链零污染，与既有负矩阵 :1479-1491 断言口径一致）。
- **异常路径**：`get_current_task_contract_policy` 查询失败 → 既有 internal_error 上抛语义不变（不降级放行）；`parse_identity_policy` 对空串/未知值 fail-closed 语义不变。
- **校验归属**：daemon 权威写点（唯一不可绕过层）。
- **测试要点**：卡片 C3；负矩阵 4 臂 + 正向 2 臂（见 ac-map AC-1/2/3/5）。
- **兼容声明**：既有「健康 legacy 链（Declared legacy_identity_v1）」的未来 revise 须显式带 `identity_policy: legacy_identity_v1` 槽位——这是有意的收紧（与 create 侧 :4617-4618 口径对齐），能力仍在，不视为破坏。

## 卡片 C2：CLI 预检 fail-fast（fix）

- **req**：REQ-REVISE-IDENTITY-POLICY ｜ **action**：fix
- **target_file**：`cli/main.py`
- **符号锚定**：`extend`（contract-revise 分支 :6335-6394，预检插在 envelope JSON object 校验之后 **:6355**、`route_task_write` **:6385** 之前）
- **入参**：已读入的 `_revise_envelope` dict；无新增 CLI 参数。
- **出参/行为**：本地检查 envelope 含可解析 `identity_policy` 槽位（与 daemon `envelope_has_policy_slot` + `parse_identity_policy` 同语义：键存在且为合法非空字符串值）；缺失/非法 → 打印错误对象 `code=E_CONTRACT_IDENTITY_POLICY_MISSING` 并 `raise SystemExit(2)`（对齐 :6345 既有预检退出码口径），**不发 RPC、不落库**。
- **异常路径**：envelope 非 dict / 读取失败路径不变（:6349-6355）。
- **校验归属**：CLI 为 fail-fast UX 层；权威判定仍在 daemon（C1）。两层语义一致，不得出现 CLI 放行、daemon 拒绝之外的分裂（daemon 拒绝而 CLI 放行是允许的防御纵深；反向不允许）。
- **测试要点**：卡片 C3 Python 侧。
- **风险**：cli/main.py 同文件有 lease/report 调用点（:4982/:16655），改动必须局限在 contract-revise 分支内，不得触碰 `_governance_gate`（单 A 的被测对象，两单文件相交但分支不相交）。

## 卡片 C3：负矩阵单测 + 兼容回归 + 端到端证据（test + audit）

- **req**：REQ-REVISE-IDENTITY-POLICY ｜ **action**：test（Rust）+ test（Python）+ audit（证据）
- **target_file**：`rust_ext/src/daemon/task_collab_tests_projection.rs`（Rust，扩既有 revise policy 负矩阵区 :1460 起）；`tests/test_cli_contract_revise_preflight.py`（Python，新建）；`.design/contract-revise-identity-gate/evidence/end-to-end-evidence.md`（audit）
- **符号锚定**：Rust 测试 `extend`（既有负矩阵函数族）；Python 测试 `new`；证据 `new`
- **用例矩阵**：
  - Rust：① current=Some(legacy)+new 缺槽位 → E_CONTRACT_IDENTITY_POLICY_MISSING 且 revision 链不变；② current=Unresolved+new 缺槽位 → 同码拒绝；③ current=Unresolved+new=legacy 显式 → 成功落库且 claim 侧 policy state 转 Declared；④ 既有 role_worker 负矩阵（:1460-1477）回归全绿；⑤ current=Some(legacy)+new=legacy 显式 → 成功，contract_hash 链续接；
  - Python：缺槽位 envelope → RC=2 + E_CONTRACT_IDENTITY_POLICY_MISSING，且 daemon RPC 未被调用（route_task_write 前拦截）；含槽位 envelope → 预检放行（RPC 可被 stub）；
  - audit：全量 `cargo test -p cw_daemon task_collab` + `py -3 -m pytest tests/ -q` 回归绿记录 + git 对账。
- **基线声明**：**实施须基于 HEAD 2e8d991a67d56cd183947b2f1e19dface4a0ed08，不得覆盖并行提交**；`task_collab_contract.rs` 当前有并行在途修改（git status M），实施放行前置条件见 gate-card open-02。

## 依赖

- 无前序单；与单 A（cli-gate-direct-tests）互相独立，文件仅在 cli/main.py 相交且分支不相交（A 只加 tests/，B 改 contract-revise 分支），无阻塞关系。
- 既有：operation ledger（request_id 幂等）、reviewer lease/adjudicator 凭据门禁（本单不改）。
