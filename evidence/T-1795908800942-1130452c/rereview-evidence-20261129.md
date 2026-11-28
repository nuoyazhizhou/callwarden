# 复评证据（独立 Reviewer blind_first_pass）：T-1795908800942-1130452c

- 任务：`T-1795908800942-1130452c`（adjacent 单：孪生 cutover 测试 lease 期望改嵌套 identity）
- 角色：reviewer（runtime_role=independent_reviewer）
- 评审者：`reviewer-leasefix-01` / `inst-leasefix-review-20261129-01` / `sess-leasefix-review-20261129-01` / model `deepseek-v4-flash`
- 独立性：全新身份，未复用 executor `executor-leasefix-01` / `inst-leasefix-20261129-01` / `sess-leasefix-20261129-01`
- 评审阶段：`blind_first_pass`
- 结论：**PASS** → handoff `reviewer_pass` → adjudicator
- verdict_id：`V-acf63494df32dd58064972cd`（event 950）
- lease：`L-8cbe95f9ca92d20f`，fencing_counter=1（**经修复后的 MCP 工具壳 `lease_acquire` 真实领取**，评审后已释放）
- 被评步骤：`S-1795908800954-11eb1c6c`（#0 implement，target_file 仅 `tests/test_http_unsupported_error_cutover.py`）
- T1 上下文：本单是 `T-1795907559955-209aa40c`（commit `0eabd72`/`4b92acf`，已由我 blind_first_pass PASS，verdict `V-393e2cf0b7ccb24083c988b1`）的必要配套
- 复审快照：`snapshot_id=d409c8fc9f5f8d6e`（取自本任务 report 事件 18640）
- view_manifest_hash：`ec12eab3e1aeaea2c48d9c17997fbad3d1adf8139470ad3a85f2ac7aef23dac5`

可复算载荷（canonical JSON，sort_keys、无空格）：

```json
{"base_commit":"7d2576a","blind_commits":["1883ebca5799c11a5a3500175bb8cd7c73bd8602"],"files":{"server/tools/tools_lease.py":"66d1df0f34e37464b39169285c995e7c6ec578318fa5d81032ffc6e890d5ad73","tests/test_http_governance_error_cutover.py":"54c03e69074ea0c3e6b99295a0d37bd4fadf3b73da5a54bb35814cf66b872f23","tests/test_http_unsupported_error_cutover.py":"51c7036f831a0c1989c10ea8b01eb342940b7e9c65b69a49b54dfc901cebfd27","tests/test_mcp_tools_lease_identity.py":"0642107229f08740422334747bfcf0c504ab2d7369ac27719d6741df41e35b5e"},"task_id":"T-1795908800942-1130452c","test_evidence":{"errors":0,"failed":0,"files":3,"tests":189}}
```

## 1. 改动范围（`git show --numstat 1883ebc`）

```
48  4  tests/test_http_unsupported_error_cutover.py
```

**单文件**，零源码改动，符合本单 target_file 白名单。

## 2. 逐条独立核验

| # | 要点 | 判定 | 我的验证方式 |
| --- | --- | --- | --- |
| 1 | 三条 `expect_params` 嵌套 identity 且与 T1 工具壳真实输出严格一致 | pass | 不信测试绿：我独立导出三条真实 params（见 §3），逐键比对 |
| 2 | `identity` 恰 4 键、无 `agent_instance_id` | pass | 导出实测 `['agent_id','model_id','role','session_id']`（args 元组未传该参数，helper 空串不并入） |
| 3 | release 无 `ttl_seconds`；renew 含 `token`+`ttl_seconds` | pass | 导出实测：release `ttl in params: False`；renew 两者齐全 |
| 4 | `args` 元组未改 | pass | `git show 1883ebc^:` vs `1883ebc:` 提取 5 条用例首行，逐字相同；diff 无 args 行增删 |
| 5 | `lease_status` / `lease_list_events` READ_ONLY 用例未改 | pass | 同上对比，两行完全一致；diff hunk 未触及 |
| 6 | `test_lease_tool_fail_closed_no_local_fallback` 逻辑未改且 passed | pass | diff 未触及该函数；类级实跑 5 条参数化全 PASS（见 §4） |
| 7 | 新增否定断言镜像 governance 侧、复用既有 helper、未自造 recorder | pass | 两处方法体对比（参数化元组/断言/helper 调用同构，仅 docstring 多一句「镜像」）；文件内仍只有 1 个 `_route_recorder`（:76） |
| 8 | 只有 1 个文件 | pass | §1 |
| 9 | 三文件合并 0 failed / 0 error | pass | 189 tests（见 §4） |
| 10 | 验收口径（非「13 passed」） | pass | 13 是**类级**（`TestToolsP4LeaseRoute`）计数：5 用例×2 参数化 + 3 新否定 = 13；文件级 56 = 53 原有 + 3 新增。按 planner 订正口径「0 failed/0 error」判定 |
| 11 | 证据完整性 | pass | evidence.md 实算 `c61fc2b5…` 与 task_events 18640/18643 一致；文件哈希 `51c7036f…` 与 commit 内容一致 |

## 3. T3 期望值 vs T1 工具壳真实输出（关键：同形性）

用修复后的 `server/tools/tools_lease.py` + stub `_route`，按 T3 的 `args` 元组逐条导出：

```
lease_acquire -> {"task_id": "T-001", "role": "implementer",
                  "identity": {"agent_id": "agent-1", "session_id": "sess-1",
                               "model_id": "model-1", "role": "implementer"},
                  "ttl_seconds": 3600.0}
lease_renew   -> {"task_id": "T-001", "role": "implementer", "token": "token-abc",
                  "identity": {"agent_id": "", "session_id": "", "model_id": "",
                               "role": "implementer"}, "ttl_seconds": 3600.0}
lease_release -> {"task_id": "T-001", "role": "implementer", "token": "token-abc",
                  "identity": {"agent_id": "", "session_id": "", "model_id": "",
                               "role": "implementer"}}
```

与 T3 文件中的 `expect_params` **逐键逐值相等**（identity 4 键、无 agent_instance_id、
release 无 ttl、renew 含 token+ttl）。因该文件用 `assert calls == [(...)]` 严格全等，
且我另行导出实际值比对，故不存在「期望值写错但仍通过」的可能。

## 4. 测试实跑（`C:\Python314\python.exe`，pytest 9.0.2）

```
$ pytest tests/test_http_unsupported_error_cutover.py --junitxml=.t3_junit.xml -q
56 tests, 0 failed, 0 error, 0 skipped

$ pytest "tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute" --junitxml=.t3b.xml -q
13 tests, 0 failed（逐条：routes_native_rpc ×5、write_params_have_no_flat_identity_keys ×3、
             fail_closed_no_local_fallback ×5，全部 PASS）

$ pytest tests/test_http_governance_error_cutover.py tests/test_mcp_tools_lease_identity.py \
         tests/test_http_unsupported_error_cutover.py --junitxml=.t13_junit.xml -q
189 tests, 0 failed, 0 error, 0 skipped（91 + 42 + 56）
```

## 5. AC-01-1 端到端补强（T1 契约的活体验证，本单评审顺带取得）

T3 的评审租约**不是**用 CLI 领的，而是直接调用修复后的 MCP 工具壳
`tools_lease.lease_acquire(task_id=T-1795908800942-1130452c, role=reviewer, agent_id/session_id/model_id/agent_instance_id 全填)`
经 `route_rpc → daemon` 真实领取，返回：

```
{"lease_id": "L-8cbe95f9ca92d20f", "role": "reviewer", "fencing_counter": 1,
 "acquired_at": 1795909617.0, "expires_at": 1795913217.0, "token": "<raw>"}
```

即：修复后的工具壳在真实 daemon 上**不再**返回 `E_IDENTITY_INCOMPLETE`，直接证明
T1 的契约变更在生产路径生效（不是仅靠 stub 单测）。评审结束已释放该租约。

## 6. 无残留扁平断言

```
$ grep -rn "lease" tests/test_http_unsupported_error_cutover.py（expect_params 区）
→ 仅 identity 嵌套；顶层再无 agent_id/session_id/model_id 期望键
```

## 7. 证据哈希（我实算）

```
c61fc2b517f0ecb5de3cedab2395fed0f9f607cd9db4182b9da7b65c558afa12  evidence/T-1795908800942-1130452c/evidence.md
51c7036f831a0c1989c10ea8b01eb342940b7e9c65b69a49b54dfc901cebfd27  tests/test_http_unsupported_error_cutover.py（工作树与 1883ebc 一致）
9acc90be54c339cafb67e2dea12960ae0b46eb9dd10fb3bf9361db99abee9cf4  evidence/T-1795907559955-209aa40c/evidence.md（T1，未被本单改动，仍有效）
```

## 8. 结论与遗留

- T1 + T3 合并构成**完整且同形**的契约变更：governance 侧
  （`test_http_governance_error_cutover.py`）与 unsupported 侧
  （`test_http_unsupported_error_cutover.py`）两个孪生件都以严格 `==` 锁定嵌套
  `identity{agent_id,session_id,model_id,role}` 形状，且各自带「顶层无扁平三键」否定
  断言；全仓 lease 相关测试无残留扁平期望。
- 遗留：无。本单为纯测试对齐，未引入新契约面。
- 复评命令可完整重放，见 §4 / §3。

**verdict_id**：`V-acf63494df32dd58064972cd`（daemon 返回，event 950）
