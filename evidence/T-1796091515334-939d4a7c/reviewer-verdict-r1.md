# 独立评审 verdict — T-1796091515334-939d4a7c（R1）

- dispatch_id：`DSP-REV-T1796091515334-R1-20261201`
- 代码版本：canonical HEAD `03f068a42d456c358288c5b7a152c0e9540f26af`（父 `c40d709c1632703f97a29df3b53bfd7557425e15`）
- 唯一 diff 面：`git diff c40d709..03f068a`（8 文件 / 370 insertions / 5 deletions）
- task contract：`TC-T-1796091515334-939d4a7c` rev=1 `sha256:7c2c0beb427551261a16566ee5f7bef207c25ed1e6ca704f855fb10e2aae8797`
- role contract：`rcl-T-1796091515334-939d4a7c-reviewer` rev=1 `sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b`
- snapshot：`1b8518e892e04b96`（evidence path `.design/lease-role-canonical/end-to-end-evidence.md`）
- step：`S-1796091515390-96f56ec0`
- 评审身份（全新注册，独立于 executor 与所有既有 reviewer）：
  - agent_id `callwarden-alm-reviewer-t1796091515334-r1`
  - agent_instance_id `inst-reviewer-t1796091515334-r1-a7f3c2`
  - session_id `sess-reviewer-t1796091515334-r1-b9d4e6`
  - model_id `hunyuan-hy`，role `reviewer`
- 独立性：上述 instance/session 均不同于 executor（`callwarden-alm-executor-20261201-01-inst` / `sess-exec-20261201-01`）。

## 结论：BLOCKED

实现代码的检测逻辑与错误传播经逐点核验**正确**（12 个取行点全部在查询前调用共享检测，workspace_id/role 传参与各自查询一致，`E_LEASE_AMBIGUOUS_ACTIVE` 经三种错误包装原样到达 RPC，未误映射为 FENCING_STALE）。但**验收证据不足**：must 级 AC-1 明确要求对 acquire/report/release/extend/adjudicate 五个入口逐一构造双 active 行验证返回该错误码且无写入，实际只有 `validate_lease_for_mutation` 一条路径做了行为级断言；task_loop 领域路径、report_handoff、apply/close reviewer holder 仅有编译+回归覆盖。且 brief §三 冻结范围列出的 `rust_ext/src/daemon/task_loop/lifecycle_lease_test.rs`（领域路径测试补充）未在提交中修改。证据文档 §3.1 把单条 validate 测试标注为整条 AC-1 覆盖，§5.3 亦自认 apply/close holder 无行为级取证。

## 开工能力预检与证据方法

- L0：读文件 / 写文件 / shell 均齐备；L1：CLI 通道（`python cw.py --help` + task governance-projection / next-action 只读探针可达）。本轮全程使用 CLI，未混用 MCP。
- 开工投影：`review / review_pending`，`decision=READY`，`action=REVIEW`，`required_role=reviewer`，verdicts=[]，无漂移。
- 图证据：本轮以源码逐点调用链核验替代图谱选靶（仓库 `callwarden` 代码图谱未对本次未提交改动刷新，且改动为单点内联插入、无跨模块符号新增；图谱作为辅助不作门禁依据）。调用链以 `grep` 出的 12 处 `active_lease_is_ambiguous` 调用点 + 各函数体 `query_row` 前缀核验。
- 独立复算哈希（与证据文档声明一致）：
  - `end-to-end-evidence.md` = `71ab52da...bccd4` ✓
  - `requirements-brief.md` = `1c5f34ae...a698` ✓
  - `root-cause-investigation.md` = `105f7015...9a48` ✓
  - `cargo-test-lease-module.log` = `a11c1d1c...5846` ✓
  - `cargo-test-task-loop-module.log` = `5597f64c...2c8` ✓
- 独立重跑（canonical 根 `C:/git_work/callwarden/rust_ext`，本轮原始输出）：
  - `cargo test --lib daemon::task_collab::tests::lease` → **52 passed / 0 failed / 0 ignored**（RC=0，其中 4 条新测试均 `... ok`）
  - `cargo test --lib daemon::task_loop` → **262 passed / 0 failed / 0 ignored**（RC=0）
- 范围核对：commit 仅含 8 文件；canonical 工作树另有未提交 `rust_ext/src/daemon/task_collab_contract.rs` 与 `deliverables/software-company/server_authority_residue_audit.json`（属其他会话，与本案无关），本评审未计入 diff、未修改、未暂存、未提交。

## 覆盖矩阵（改动点 × 调用方 × 测试覆盖 × 缺口）

| 改动点（取行点） | 调用方 / 入口 | 行为级测试覆盖 | 缺口 |
| --- | --- | --- | --- |
| `task_collab_shared.rs::active_lease_is_ambiguous` + `ERR_LEASE_AMBIGUOUS_ACTIVE` | 全部 12 处调用方 | `ambiguous_active_lease_rejected_by_helper_directly`（真/假两态）、`cross_role_active_leases_are_not_ambiguous` | 无（共享原语本身覆盖充分） |
| `task_collab_lifecycle_ops.rs::validate_lease_for_mutation` | legacy RPC：contract/evidence/lifecycle/apply/verdict | `ambiguous_active_lease_rejected_by_validate_for_mutation`（旧 token+旧 counter、新 token+新 counter 均拒；两行 counter/status 未变）；`no_active_lease_still_reports_not_found`；单行 implementer 仍通过 | 无（本案唯一被行为级验证的真实入口） |
| `task_collab_lease.rs` acquire 双活检查(:1325) | lease.acquire | 仅编译 + 回归 | 无双 active 行下该入口的独立断言（AC-1 入口之一） |
| `task_collab_lease.rs` release(:1599) / extend(:1799) | lease.release / lease.extend | 仅编译 + 既有 52 单测回归 | 无双 active 行独立断言；AC-2「单行过期/token 不符/counter 过期仍走原码」无针对性新增断言 |
| `task_loop/lifecycle_lease.rs` validate(:356)/recover(:536)/write_acquire(:1101)/write_renew(:1332)/write_release(:1508) | task_loop 领域写路径 | 仅编译 + 既有 262 单测回归 | 5 处均无双 active 行行为级断言；冻结范围 `task_loop/lifecycle_lease_test.rs` 未修改 |
| `task_loop/report_handoff.rs::check_lease`(:696) | task.report / handoff | 仅编译 + 回归 | 无双 active 行行为级断言（AC-1 "report" 入口） |
| `task_collab_lifecycle_apply.rs` reviewer holder(:136)/close holder(:277) | 合约 bootstrap/revise、apply/close 的 adjudicator 门禁 | 仅编译 + 回归 | 无双 active 行行为级断言；证据文档 §5.3 自认「未做行为级端到端取证」（AC-1 "adjudicate" 入口） |
| 错误码传播 `task_collab_contract.rs` / `task_supersede.rs` FENCING_STALE 映射 | bootstrap/revise/supersede/legacy-bind | 源码核验（committed 版本仅 `e.code=="E_LEASE_FENCING_STALE"` 时重映射；AMBIGUOUS 走 else 原样传播）+ 回归 | 无行为级新码端到端断言（scope §6 已冻结 E2E，可接受） |
| 租约列表 `handle_lease_list_events`（root-cause §三 2115/2121） | lease.status | 源码核验：查 append-only `task_lease_events`，`ORDER BY id ASC` 无 LIMIT 1、返回全量事件，非单行取行点 | 无；「未改」正确，非缺陷 |

## Findings

- 🔴 **[owner_route=executor][in_scope][AC-1] 五入口行为级取证不完整 + 冻结范围测试文件遗漏。** 在哪：新增 4 条测试全部位于 `rust_ext/src/daemon/task_collab_tests_lease.rs`，仅行为级覆盖 `TaskCollabStore::validate_lease_for_mutation` 与共享 helper；`task_collab_lease.rs`(acquire/release/extend)、`task_loop/lifecycle_lease.rs`(validate/recover/write_acquire/write_renew/write_release)、`task_loop/report_handoff.rs::check_lease`、`task_collab_lifecycle_apply.rs`(reviewer/close holder) 共 11 处取行点只有编译+回归覆盖；brief §三 冻结的 `rust_ext/src/daemon/task_loop/lifecycle_lease_test.rs` 未改。为什么是问题：AC-1 为 must 级且明确「对 acquire/report/release/extend/adjudicate 五个入口逐一调用，均返回 E_LEASE_AMBIGUOUS_ACTIVE，且无任何写入」，本卡为 fail-closed 安全修复，验收门槛高；当前证据在 1 个入口上成立，其余入口的 fail-closed 只由共享 helper 单测 + 代码审读推断，未被测试锁住；证据文档 §3.1 将单条 validate 测试标注为「AC-1」属覆盖标注失实，§5.3 自认 apply/close 无行为取证。满足什么才算修好：在冻结范围 `task_loop/lifecycle_lease_test.rs`（及必要的 `task_collab_tests_lease.rs`）补充行为级测试，对每一入口以 temp_db 构造同 task `executor`(fencing=N)+`implementer`(fencing=N+1) 双 active 行，断言返回 `E_LEASE_AMBIGUOUS_ACTIVE` 且两行 token_hash/counter/status 无变化（acquire 另断言不新增第三行；report/extend/release/adjudicate 各断言目标行未被写入）；并更正证据文档 §3.1 的覆盖标注。修法为纯测试补充，实现代码无需改动。

- 🟡 **[owner_route=executor][in_scope][AC-2] 新触碰取行点缺「反向不放松」针对性断言。** 在哪：`task_collab_lease.rs` acquire/release/extend 三处与 task_loop 五处新增检测后，无「单行 active + 过期 / token 不匹配 / counter 过期」仍分别返回 `E_LEASE_EXPIRED` / `E_LEASE_TOKEN_MISMATCH` / `E_LEASE_FENCING_STALE` 且业务码映射不变的针对性新增断言。为什么是问题：AC-2 与异常矩阵要求反向语义逐项不变；目前靠既有回归测试兜底（52+262 全绿），但新增检测插入在取行前，若参数/顺序写错可能影响单行路径，缺显式锁。满足什么才算修好：至少为 acquire/release/extend 各补一条单行负向断言（沿用异常矩阵三行），证明新增检测不干扰既有码。

- 💭 **[owner_route=executor][in_scope] workspace_id=None 检测点的不变量应在证据中写明。** 在哪：`task_collab_lifecycle_ops.rs::validate_lease_for_mutation`、`report_handoff.rs::check_lease`、`task_collab_lifecycle_apply.rs` 两处 reviewer holder 均以 `workspace_id=None` 做歧义检测（不带 workspace 过滤）。核验结论：这四处各自后续查询也只按 task_id 定位，传参一致；task_id 为 `T-<时间戳>-<哈希>` 全局唯一，不构成跨任务/跨 workspace 误判。建议：在证据文档中显式记录「task_id 全局唯一」这一不变量，避免后续维护者误改。

- 💭 **[owner_route=executor][in_scope] 证据文档行数口径不一致。** 在哪：`end-to-end-evidence.md` §1 称「合计 292 insertions / 5 deletions」，而 `git diff --stat c40d709..03f068a` 为 8 文件 370 insertions（含证据文档自身 78 行）；292 实为 7 个代码/测试文件之和。建议标明「代码 292 行 + 证据文档 78 行」，不影响结论。

## 未覆盖路径（不留空）

1. 真实 daemon 端到端复现（新错误码经 RPC/CLI 可视）：brief §6 已冻结、证据文档 §5.1 自认当前 daemon 仍为旧二进制 `275d2574`，本卡不重建 —— 属已知可接受缺口，另立部署卡。
2. workspace #1 生产库 10 组历史双 active 行的清理：brief §6 明确不动数据，另立运维 —— 可接受。
3. AC-1 五入口中除 `validate_lease_for_mutation` 外的行为级取证（task_loop 全路径、report、acquire/release/extend、apply/close holder）—— 本案 🔴 阻塞项。
4. AC-2 在新增检测处的单行负向针对性断言（过期/token 不符/counter 过期原码不变）—— 🟡。
5. `task_supersede.rs`(:475/:817) 与 `next_action.rs::active_lease_role`(:753) 使用精确 `role='reviewer'` 或无 role 过滤的单行查询（非变体集）：本案未改、不在冻结范围；因唯一索引键为 raw role，精确 `'reviewer'` 查询最多命中一行，不受双变体歧义影响；`active_lease_role` 只读投影不参与写入门禁。作为相邻事项交主理人核对后续范围，非本案阻塞。

## 门禁复核

- 快照 revision 与代码 revision：task contract rev=1 / role contract rev=1 与 next-action 投影一致；snapshot `1b8518e892e04b96` 与投影一致。
- findings 为 JSON 数组（非 check_items 字符串）；`--view-manifest-hash` 非空。
- 本评审只读审查 + 治理 verdict；未修改生产代码、未替 executor 修 bug、未执行 apply/close/supersede、未调用 adjudicator。任务保持 `review`，本轮仅追加 verdict 与 findings。

## 必须先修（按优先级）

1. 补 AC-1 五入口行为级测试（含冻结范围 `task_loop/lifecycle_lease_test.rs`），更正证据文档 §3.1 覆盖标注 —— 关闭 🔴。
2. 补 AC-2 单行负向针对性断言 —— 关闭 🟡。
3. （可选）写明 workspace_id=None 不变量、修正行数口径 —— 关闭 💭。
