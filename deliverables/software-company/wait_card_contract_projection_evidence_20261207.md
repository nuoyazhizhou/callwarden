# WAIT 卡契约投影修复证据（T-1796601613381-087cb50c）

- 任务：`T-1796601613381-087cb50c`「[daemon] next_action WAIT 卡置空 task_contract/role_contract 导致客户端误判合同缺失（REQ-GAP）」
- 合同：`TC-T-1796601613381-087cb50c` rev1（hash `sha256:13cc178576f45e2a5f2db085b0025c2f19415fb64aaa29dee88805dadc1df76f`）
- Step：`S-1796601613386-08c61b48`
- 执行身份：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172` / `deepseek-v4.1-flash`
- 基线：HEAD `295c5d1`

## 变更内容

文件（均在合同 allowed 范围 `rust_ext/src/daemon/task_loop/` 内）：

1. `rust_ext/src/daemon/task_loop/next_action.rs`
   - 新增 `resolve_wait_role_contract(conn, workspace_id, task_id, holder_role)`：WAIT 卡持有角色的 Role Contract 解析。候选顺序为「治理角色（runtime_role 映射）→ 原始持有角色 → 同一治理角色的其余 runtime 别名（executor 对应 implementer/tester/evidence）」，复用既有 `resolve_lineage_role_contract`，全部未命中时返回 `None`（不伪造）。
   - `wait_outcome` 签名扩展：接收 `conn`/`workspace_id`/`tc`，内部解析持有角色的 Role Contract 投影：
     - `task_contract: Some(tc)`（与 review/adjudication 卡一致）；
     - `role_contract` 为解析结果，`None` 时保留 `null` 并向 `blocking_conditions` 追加 `projection_truncated: role_contract（持有角色 {holder_role} 无唯一可验证的 Role Contract lineage，WAIT 卡仅投影 Task Contract）`；
     - WAIT 结论、`wait_for_current_lease` 路由 reason 与既有文案不变。
   - `wait_if_active_lease` 增加 `tc` 参数并透传；5 个调用点（规则 7 remediation、review 非 reviewer holder、规则 11 applied、通用 remediation、普通 claim）全部同步更新。
2. `rust_ext/src/daemon/task_loop/next_action_test.rs` 新增两个回归用例：
   - `review_wait_card_carries_contract_projection`：review 态 + 非 reviewer 角色 active lease（lineage 以治理角色 `executor` 登记、lease 用 runtime 角色 `implementer`，固化历史两种口径并存的真实形态）。断言 WAITING/WAIT/`wait_for_current_lease`/`review_pending` 不变，且 `task_contract.id == "tc-t-1"`、`revision == 1`、`role_contract.revision_id` 与 lineage revision 一致；`blocking_reasons` 长度 1（合同可解析时不追加截断标记）；无 token 泄露。
   - `review_wait_card_marks_truncated_projection_when_role_contract_missing`：fail-closed 例外分支。lineage 仅登记 `reviewer`、lease 为 `implementer`（不匹配），断言 `task_contract` 仍投影、`role_contract` 为 null、`blocking_reasons` 含 `projection_truncated: role_contract`。

## 验收对照（合同 acceptance_clauses）

| 条款 | 结果 |
| --- | --- |
| 复现并固化用例：WAIT 卡 contract 字段为 null 而治理库齐全；断言当前行为失败 | 用例 `review_wait_card_carries_contract_projection` 固化修复前失败形态（修复前 `task_contract`/`role_contract` 均为 null，断言非空即失败）；修复后通过 |
| wait_outcome/WAIT 分支补齐投影（或 projection_truncated 标记写入 blocking_reasons），WAIT 语义、wait_for_current_lease 结论与现有 reason 文案不变 | 已实现；两个用例均断言 WAITING/WAIT/`wait_for_current_lease` 与 reason 文案不变 |
| `cargo test -p callwarden-core --lib` 全绿 | 见下「测试结果」；新增用例通过，仅 5 个预存失败（基线 `295c5d1` 上同样失败，与本修复无关） |

## 测试结果

- 定向：`cargo test -p callwarden-core --lib review_wait_card` → **2 passed; 0 failed**。
- 全量：`cargo test -p callwarden-core --lib` → **test result: FAILED. 2708 passed; 5 failed; 1 ignored; 0 measured; 0 filtered out; finished in 99.13s**。5 个失败均为基线 `295c5d1` 预存（见下表）；本修复新增用例全部通过。
- 说明：基线核查时曾出现第 6 个失败 `cli::router::tests::test_d3_5_https_unreachable_endpoint_false`（连接 `https://127.0.0.1:1` 的网络探测断言，结果受本机网络栈/代理环境影响，在基线上也随机失败），本轮复跑该用例通过，故最终为 5 个失败；该用例与本修复无关。

### 预存失败基线核查（与本修复无关）

以下失败在基线 `295c5d1`（`git checkout --` 后的干净工作树）上同样复现，属预存问题：

1. `daemon::dispatch::tests::test_task_create_strict_field_registration_is_thin_and_frozen`（`client_class` 字段断言漂移）
2. `daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance`
3. `daemon::route_matrix::tests::test_coverage_is_248`（257 vs 248，路由矩阵已扩张未同步常量）
4. `daemon::route_matrix::tests::test_meta_tools_length`（Some(257) vs Some(248)，同上）
5. `daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard`（unwrap_err on Ok）

## 影响半径

- 仅 `task.next_action` 只读 evaluator 的 WAIT 分支投影补齐；claim/review/adjudication 判定路径零变化（新增 `resolve_wait_role_contract` 只被 `wait_outcome` 调用）。
- 无 schema、RPC 签名、CLI、MCP、Skill 变更。
