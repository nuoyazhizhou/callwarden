# T-1795907562857-cd8df6dc 复评证据（blind first pass）

- **复评人**: agent_id=reviewer-t2-r1 / session_id=sess-t2rev-20261129-01 / model_id=Sage-S2.1-Flash / agent_instance_id=inst-t2rev-20261129-01 / role=reviewer（五元组全新，未借用任何已有身份）
- **复评时间**: 2026-11-29
- **复评对象**: 交付提交 `cdd1fd8`（step#0，server/tools/tools_collab.py，+36/-3）与 `d5eef90`（step#1，两个测试文件）
- **复评时 HEAD**: 53fd4cd（master 已被 planner 后续提交推进；`git log -- server/tools/tools_collab.py` 确认该文件最新提交仍为 cdd1fd8，测试文件同理，复评在无漂移的工作区执行）
- **契约源**: `.design/mcp-identity-wiring/contracts.md` C5/C6/C7 + `.design/mcp-identity-wiring/ac-map.md` AC-02-1~4 / AC-03-1~3
- **原则**: 不采信 executor 自报，全部独立取证。

## 1. 契约符合性（逐条）

| 契约条目 | 核查方式 | 结果 |
|---|---|---|
| C5/C6/C7 签名兼容：原 4 个 `identity_*` 参数名与默认值保留 | 读 cdd1fd8 diff + 当前源码（tools_collab.py:259-263/324-328/381-385） | **PASS**：`identity_role: str = "implementer"`、`identity_agent_id/identity_session_id/identity_model_id: str = ""` 原样保留；各新增 `identity_agent_instance_id: str = ""` |
| wire 嵌套 identity 5 键、`agent_instance_id` 恒在 | 读 diff + grep 复核 | **PASS**：三工具 `_route` payload 均组装 `identity = {"agent_id", "agent_instance_id", "session_id", "model_id", "role"}`，5 键恒在 |
| `identity.role` 恒等 `identity_role` 参数 | 读源码（:310/:367/:422） | **PASS**：`"role": identity_role` 直取参数值 |
| 无默认值填充（禁 `or "unknown"`/hostname/`"mcp"`） | grep 源码 + 测试断言 | **PASS**：组装处无任何 `or` 兜底；`test_forbidden_default_fillers_not_used` 显式锁定 |
| 无本地短路（deny 归属 daemon） | 读源码 + 测试 | **PASS**：无 `E_IDENTITY_INCOMPLETE`/`E_IDENTITY_REQUIRED` 本地返回；`test_all_identity_fields_empty_does_not_short_circuit` 锁定 |
| identity 是真 dict（非 JSON 字符串） | 读源码 + 测试 | **PASS**：字面 dict 构造；`test_identity_is_real_dict_not_json_string` 锁定 |
| `_route` 调用再无扁平 `identity_*` 键 | grep 全文件 | **PASS**：扁平键仅出现在函数签名（保留参数）、docstring、identity dict 取值处；所有 `_route(...)` payload 零扁平键 |
| C6 幂等指纹不受影响 | 独立读 `rust_ext/src/daemon/task_collab_lifecycle.rs:676-686` | **PASS**：`request_fingerprint` 的 sha256 输入仅含 task_id/source_step_id/source_outcome/source_verdict_id/source_findings，identity 不参与，改形状不影响幂等重放（X7） |

## 2. 测试独立性

独立执行（`C:/Python314/python.exe -m pytest`）：

```
pytest tests/test_http_governance_error_cutover.py tests/test_mcp_collab_identity_wiring.py tests/test_http_unsupported_error_cutover.py
→ 205 passed in 5.87s, 0 failed 0 error
```

分文件计数：governance cutover 98 + collab identity wiring 51 + unsupported cutover（孪生）56 = 205。

- executor 自报「149 passed（两文件合计）」= 98 + 51，**复核一致**。
- 孪生文件 `tests/test_http_unsupported_error_cutover.py`：`git log` 确认 executor 未改（不在 d5eef90 中），56 条保持绿色（T3 修复后状态），无孪生回归。
- 否定断言 `TestCollabWriteParamsHaveNoFlatIdentityKeys` 复核为**非恒真**：断言 `"identity" in params and isinstance(params["identity"], dict)` 且五个扁平键（含 `identity_agent_instance_id`）全不在顶层——若实现回退扁平透传或残留扁平键，两条断言分别会红。
- `WRITE_ROUTE_CASES` 断言为整体严格相等（`calls == [(rpc_method, expect_params, op_class)]`），非子集比较，append_evidence 的 expect_params 已更新为嵌套形状。

## 3. O3 复核（外部调用方）

独立 grep 全仓（server/ scripts/ tests/ 排除 tools_collab.py 本身）三工具名，逐个核验引用性质：

| 文件 | 性质 | 依赖空 identity？ |
|---|---|---|
| `server/tools/_categories.py`（:122,240,425-426,555） | 工具名分类/CLI 映射元数据 | 否 |
| `server/degraded_mode.py:50` | RPC 方法名字符串列表 | 否 |
| `server/compat_worker.py:53` | import 注册只读 handler | 否 |
| `scripts/gen_route_matrix.py`（:154-156,417,423-424） | 路由矩阵元数据常量 | 否 |
| `tests/test_collab_direct_read.py:62-63` | `db.append_evidence` = CodeGraphDB 本地层同名方法（非 MCP 工具壳） | 否 |
| `tests/test_cli_exit_code_local_input.py:214` | CLI `step-resolve`，monkeypatch `route_task_write`，走 CLI 自有路径 | 否 |
| `tests/test_task_step_resolve_e2e.py`（:146-181） | wire 级直连 daemon，已构造**嵌套** identity dict | 否（本就符合新形状） |
| `tests/test_http_combined_worker_cutover.py:310` / `tests/test_mcp_tools_naming.py:111` | 工具名字符串清单 | 否 |
| `tests/convergence/fixtures/mcp_full_schema.json` | schema 快照（记录工具签名；签名本就保留 identity_* 参数，且新增参数已含 2 处 `identity_agent_instance_id`） | 否 |

**结论：无任何外部调用方依赖「空 identity 蒙过 holder 校验」，executor 的 O3 结论复核通过。**

附带发现（非阻断）：`tests/convergence/test_t2_mcp_full_invocation.py` 3 条在本环境 ERROR（setup 阶段「隔离 codegraph 库不存在」，daemon 侧环境依赖）。已用 `git worktree` 在改动前提交 cdd1fd8^ 上对照验证同样 ERROR，确认**预存环境问题，与本 diff 无因果**；该文件不在 AC-03-3 证据集内。

## 4. daemon 侧核验（只读）

| 项 | 期望 | 实测 |
|---|---|---|
| task 状态 | review / review_pending | `cw task show`：status=review，workflow_status=review_pending，2/2 steps done，current_role=reviewer ✓ |
| lease L-a38cfe62254b490d | 已释放，无 active 行 | task_leases 仅 1 行：role=executor，status=released，released_at=1795911432 ✓ |
| handoff event 18709 | 存在且绑定 evidence hash | task_events:18709 reason_code=handoff_structured，evidence_path=evidence/T-1795907562857-cd8df6dc/evidence.md，evidence_hash=5c1d0708…7889a ✓ |
| step report 落账 | req-e7816140fc91 / req-1ec000fa2ba0 | task_events:18694（step#0 S-…-ce225f0c，req-e7816140fc91）、18701（step#1 S-…-ce23ab14，req-1ec000fa2ba0，绑 evidence hash）✓ |
| evidence.md sha256 | 5c1d07086dca142c5a3a982e26d32805bb7c4b1d46cfc4270dbf3aa16cb7889a | 实算一致 ✓ |
| handoff-receipt.md | 与实际一致 | event_id 18709 / request_id / assignment_id A-b89e8d2c0682a21ef2b06f82 / lease / evidence hash 全部吻合 ✓ |
| 交付文件 hash | evidence.md §6 after 列 | tools_collab.py e7f141c2…、governance cutover cc5bb1a0…、wiring f96a2548… 实算一致 ✓ |

## 5. Findings

无阻断 findings。

观察项（不计入阻断）：
1. convergence test_t2 3 条 ERROR 为预存环境问题（§3 附带发现），建议另行环境修复，不影响本单判定。

## 6. 结论

**PASS** —— C5/C6/C7 契约条目全部满足，测试独立复核全绿（205 passed），O3 结论成立，daemon 落账完整自洽，evidence 文档与实际一致。
