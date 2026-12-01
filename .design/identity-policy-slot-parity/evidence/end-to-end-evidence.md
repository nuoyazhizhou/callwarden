# end-to-end-evidence.md · T-1796143096089-fd12897d（REQ-IDENTITY-SLOT-PARITY）AC 证据索引

- 实施开工登记 HEAD（open-03）：`ad990d672c8e699f244ec9d8f8776b5c71fd0997`（2026-12-02 ~00:5x 本地）
- 实施身份：executor-rg205 / sess-executor-rg205-slot-parity / workbuddy-executor-rg205 / role=executor
- 提交链（每 step 一个 commit，逐 step report + lease 配对释放）：

| step | step_id | commit | 交付 |
|---|---|---|---|
| #0 | S-1796143591795-9296f9c0 | `594206b` | role_worker.rs 共享 helper `extract_identity_policy_slot`，read 侧判定矩阵对齐 parse 侧 |
| #1 | S-1796143591796-92a120f8 | `f12abc6` | role_worker.rs 单测矩阵 4 测（reject 9 行 / 单元素数组接受 / parity / unknown→Declared(unknown)） |
| #2 | S-1796143591796-92a23ee8 | `b966d49` | 集成测试 3 测（projection ×2 / governance ×1） |
| #3 | S-1796143591796-92a2d100 | `12e0520` | 既有库只读审计 db-audit-array-slot-tasks.md |
| #4 | S-1796143591796-92a344a0 | （本文件） | 回归对账与 AC 索引收尾 |

## AC-1：read 侧数组槽位可解析

- 证据：step#0 重构 + step#1 单测。
- 验证：`cargo test --lib daemon::task_loop::role_worker` → **19 passed; 0 failed**（step#1，独立 CARGO_TARGET_DIR=/c/git_work/cw-tgt-rg205，log：cw-tgt-rg205-step1-test.log）。
- 硬断言：既有 :963-1013（重构后行号偏移）4 个 P0-L 单测**零修改**全绿（`identity_policy_accepts_only_canonical_enum` / `identity_policy_zero_malformed_multiple_are_required_errors` / `identity_policy_unknown_value_is_mismatch_error` / `policy_from_envelope_payload_roundtrip_and_absence`）。
- 新增 `policy_from_envelope_payload_accepts_single_element_array`：`identity_policies:["legacy_identity_v1"]` → Some；trim 对齐；元素空白/非串/null → None。

## AC-2：一致拒绝（fail-closed 方向对齐）

- 证据：step#1 `policy_from_envelope_payload_reject_matrix_matches_parse_direction`（9 行：无槽位/空白/非串数字/非串对象/0 元素/≥2 元素/双槽位/非法 JSON/非 object → None）与 `policy_read_and_parse_parity_on_shared_slot_matrix`（同输入 Ok↔Some 同值、Err↔None，共享 helper 结构性同源）。
- 无新增错误码；两函数签名不变，全量调用点（task_collab.rs:1128/:1273/:1310/:3500、task_collab_contract.rs:559 及 lease/query/prompt 消费方）零改动（diff 核对：594206b 仅 role_worker.rs 内部重构）。

## AC-3：端到端路由恢复

- 证据：step#2 集成测试。
- 验证：`cargo test --lib array_slot` → **3 passed; 0 failed**（log：cw-tgt-rg205-step2-test2.log）。
  - `test_contract_revise_array_slot_recovers_policy_state_and_rejects_malformed_arrays`：r1 无槽位 Unresolved → r2 数组槽位落库 → `Declared(legacy_identity_v1)`；0/2 元素 revise 被门禁臂 parse 段拒绝（`E_TASK_IDENTITY_POLICY_REQUIRED`，注：非 `E_CONTRACT_IDENTITY_POLICY_MISSING`——后者仅 envelope 完全无槽位时触发，与单 B gate-card「值非法 → parse 既有 fail-closed 不变」口径一致）；r3/r4 健康链数组+字符串槽位续接（revision 链 [1,2,3,4]）。
  - `test_task_create_array_slot_envelope_persists_policy_without_readback_misreject`：create 数组槽位 envelope → 回读臂不再误拒（修复前 E_TASK_IDENTITY_POLICY_MISMATCH），governance_projection 回显 policy，payload 原样保留数组槽位，state=Declared。
  - `test_contract_bootstrap_array_slot_envelope_resolves_declared_policy_state`：显式 bootstrap 数组槽位 → Declared；0/2 元素 bootstrap 拒绝且 revision 链零污染。
- 既有 policy-state 断言域（:1704/:1775）零修改通过（含在 AC-5 全域回归内）。
- 第一轮 governance 负向因测试闭包 request_id 复用失败（E_REQUEST_ID_REUSE_MISMATCH，测试夹具问题非生产缺陷），修为显式唯一 request_id 后复跑全绿（log：cw-tgt-rg205-step2-test.log 失败样本）。

## AC-4：CLI 预检零改动双层一致

- git 核对：`git diff ad990d6..HEAD -- cli/main.py` → **空**（零 diff）。本单 4 个 commit 逐 commit `--stat` 核对仅触碰 role_worker.rs / 两测试文件 / evidence 文档。
- `py -3 -m pytest tests/test_cli_contract_revise_preflight.py -v` → **7 passed**（EXIT=0；含单 B 固化的 `test_identity_policies_array_slot_passes_preflight`）。CLI 预检本就同 parse 语义，daemon read 侧修复后两侧一致，CLI 无需改动。

## AC-5：回归与基线对账

- cargo 相关域（task_collab / task_loop / role_worker / identity_policy 过滤）：
  `cargo test --lib -- task_collab task_loop role_worker identity_policy` → **503 passed; 0 failed**（EXIT=0，log：cw-tgt-rg205-step4-cargo.log，含全部既有 policy-state / role-worker 负矩阵断言）。
- pytest 对账：**open-02 未放行，记 pending**。放行前提为 T-1796112148603-2a733bcc（REQ-PYTEST-BASELINE 基线采集，report 时点仍 in_progress，progress 2/6）完成或主理人协调窗口——该任务 failure-ledger（46 项基线红）与 exemptions 在途更新中（工作树 M 状态，另一会话持有，本单未触碰）。本单可提供的补充靶向证据：AC-4 靶向 pytest 7/7 全绿（policy 预检域零新增红）。本单生产改动仅 role_worker.rs read 侧纯函数与两个 Rust 测试文件，不触 Python 面，预期对 pytest 基线零影响；待 open-02 放行后由 step#5 收尾（该任务）统一判定。
- 环境备注：cargo 全程使用独立 CARGO_TARGET_DIR=/c/git_work/cw-tgt-rg205，与并行会话零锁竞争。

## AC-6：既有落库数组槽位任务处置

- 证据：`db-audit-array-slot-tasks.md`（step#3，commit 12e0520）。
- 结论：权威库 732 个含 revision 任务中，最新/任意 revision 含 `identity_policies` 键均为 **0 条**；open-01 证真；无自愈对象、无迁移需求；查询原文与连接方式（mode=ro 只读）已登记，可复现。

## 遗留与移交 reviewer 关注点

1. open-02 pytest 全量对账 pending（见 AC-5），由 REQ-PYTEST-BASELINE step#5 收尾统一判定。
2. 0/2 元素数组 revise/bootstrap 拒绝码实际为 `E_TASK_IDENTITY_POLICY_REQUIRED`（parse 臂），与 task#0 check item 字面的 `E_CONTRACT_IDENTITY_POLICY_MISSING` 不同臂触发——实现未改门禁臂结构（冻结约束），请求 reviewer 对此口径差异裁决是否需在 check item 层面勘误。
3. `policy_from_envelope_payload` 修复后对**双槽位 payload** 行为从「读字符串槽位」变为 None（None fail-closed 与门禁 Err(multiple) 对齐，gate-card 异常场景 6 明确要求）——严格说是字符串槽位任务的相邻行为收紧，但双槽位 envelope 无法通过任何门禁落库，库内不可能存在该形态（AC-6 Q2 已证 0 条数组键 revision；双槽位含 identity_policy 键的历史 revision 即使存在也仅影响只读投影，已 fail-closed）。
