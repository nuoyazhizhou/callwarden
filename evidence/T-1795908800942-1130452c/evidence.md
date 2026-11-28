# 证据：孪生 cutover 测试 lease 期望对齐嵌套 identity（T-1795908800942-1130452c）

- 任务：T-1795908800942-1130452c（adjacent 单，blocked-by T-1795907559955-209aa40c 已满足）
- Step：`S-1795908800954-11eb1c6c`（#0 implement，target_file `tests/test_http_unsupported_error_cutover.py`）
- Assignment：A-74f57e340c7233ab7d377c39
- 执行者：agent_id `executor-leasefix-01` / agent_instance_id `inst-leasefix-20261129-01`
- session_id `sess-leasefix-20261129-01`；model_id `deepseek-v4-flash`；role executor
- 仓库：`C:\git_work\callwarden`（master）

## 1. 背景（为什么这张单存在）

T1 `T-1795907559955-209aa40c`（commit `0eabd72`）把 `lease_acquire`/`lease_renew`/
`lease_release` 的 `_route` params 从**顶层扁平字段**改为**嵌套 `identity`** 对象。
`tests/test_http_governance_error_cutover.py` 已同步，但其孪生文件
`tests/test_http_unsupported_error_cutover.py` 的 `LEASE_ROUTE_CASES`（:362-386）
仍硬断言扁平形状，因此 3 条用例变红。该文件不在 T1 的 step target_file 白名单，
故另立本单承接（T1 的 KNOWN-RED REGISTRY 已登记，现回填本单号）。

## 2. 改动（仅 1 个文件，不改源码）

commit：**1883ebca5799c11a5a3500175bb8cd7c73bd8602**
`test(mcp): 孪生 cutover 测试 lease 期望改为嵌套 identity 并补扁平键否定断言 (T-1795908800942-1130452c step#0)`

`git diff --stat`（验收 C）：

```
 tests/test_http_unsupported_error_cutover.py | 52 +++++++++++++++++++++++++---
 1 file changed, 48 insertions(+), 4 deletions(-)
```

### 2.1 三条 expect_params 改嵌套 identity

| 用例 | 改前 expect_params（扁平） | 改后 expect_params（嵌套） |
| --- | --- | --- |
| `lease_acquire` | `{task_id, role, agent_id:"agent-1", session_id:"sess-1", model_id:"model-1", ttl_seconds:3600.0}` | `{task_id, role, identity:{agent_id:"agent-1", session_id:"sess-1", model_id:"model-1", role:"implementer"}, ttl_seconds:3600.0}` |
| `lease_renew` | `{task_id, role, token:"token-abc", agent_id:"", session_id:"", model_id:"", ttl_seconds:3600.0}` | `{task_id, role, token:"token-abc", identity:{agent_id:"", session_id:"", model_id:"", role:"implementer"}, ttl_seconds:3600.0}` |
| `lease_release` | `{task_id, role, token:"token-abc", agent_id:"", session_id:"", model_id:""}` | `{task_id, role, token:"token-abc", identity:{agent_id:"", session_id:"", model_id:"", role:"implementer"}}`（**无 ttl_seconds**） |

约束遵守说明：
- **args 元组未改**（`("T-001","implementer","agent-1","sess-1","model-1")` 等）。因
  `tools_lease.py` 的 `agent_instance_id` 默认空串、`_lease_holder_identity` 空串不并入，
  identity 恰为 `agent_id/session_id/model_id/role` **四键**，**未加** `agent_instance_id`。
- `identity.role` 恒为 `"implementer"`（= role 参数值，与 `cli/main.py:16597` 的
  `{**identity, "role": role}` 同源），未写空串。
- `rpc_method`（lease.acquire / lease.renew / lease.release）与 `op_class`
  （PROTECTED_MUTATION）三条全部未变。
- **未动** `lease_status`（:378-381）/`lease_list_events`（:382-385）两条 READ_ONLY 用例。
- **未动** `test_lease_tool_fail_closed_no_local_fallback` 的逻辑（复用同一参数化、
  不比对 expect_params），改键集后仍 passed。

### 2.2 新增镜像否定断言（check_items ⑥）

`TestToolsP4LeaseRoute::test_lease_write_params_have_no_flat_identity_keys`
（3 条参数化，参数集从 `LEASE_ROUTE_CASES` 过滤出 acquire/renew/release）：
- 复用本文件既有 helper（`_import_tool_module` / `_route_recorder` / `_register_tools`），
  **未自造第二套 recorder**；
- 逐键断言 params 顶层**不含** `agent_id`/`session_id`/`model_id`（带断言消息，
  说明这些键应仅存在于 `identity` 嵌套对象）；
- 断言 `"identity" in params and isinstance(params["identity"], dict)`；
- 另加 `len(calls) == 1` 前置断言（保证断言目标就是唯一一次下发）。

## 3. 验收（命令原文 + 结果）

### A) 目标类 `TestToolsP4LeaseRoute`

说明：`check_items` 写「13 passed」对应**本类**（5 条用例 × 2 参数化 = 10，其中 3 条
修复前失败；+3 条新增否定断言 = 13）；文件级因还有 4 个其他测试类，共 56 条。两者都给出。

```
$ python -m pytest "tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute" -v
collected 13 items
tests\test_http_unsupported_error_cutover.py .............               [100%]
============================= 13 passed in 1.68s ==============================
```

文件级：

```
$ python -m pytest tests/test_http_unsupported_error_cutover.py -v
collected 56 items
tests\test_http_unsupported_error_cutover.py ........................... [ 48%]
.............................                                            [100%]
============================= 56 passed in 2.38s ==============================
```

### B) 三文件合并（T1 两步 + 本单）

```
$ python -m pytest tests/test_http_governance_error_cutover.py tests/test_mcp_tools_lease_identity.py tests/test_http_unsupported_error_cutover.py -v
collected 189 items
tests\test_http_governance_error_cutover.py ............................ [ 14%]
...............................................................          [ 48%]
tests\test_mcp_tools_lease_identity.py ................................. [ 65%]
.........                                                                [ 70%]
tests\test_http_unsupported_error_cutover.py ........................... [ 84%]
.............................                                            [100%]
============================= 189 passed in 8.94s =============================
```

零 failed、零 error（91 + 42 + 56 = 189）。两个 cutover 孪生件同形，无残留扁平断言。

### C) 改动范围

```
$ git diff --stat
 tests/test_http_unsupported_error_cutover.py | 52 +++++++++++++++++++++++++---
 1 file changed, 48 insertions(+), 4 deletions(-)
```

### D) 改前失败原文 vs 改后 passed

改前（基线，`TestToolsP4LeaseRoute`：**3 failed, 7 passed in 1.62s**）：

```
FAILED tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute::test_lease_tool_routes_native_rpc[lease_acquire]
FAILED tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute::test_lease_tool_routes_native_rpc[lease_renew]
FAILED tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute::test_lease_tool_routes_native_rpc[lease_release]
```

三条 diff 原文（左=实际、右=改前期望）：

```
E  At index 0 diff: ('lease.acquire', {'task_id': 'T-001', 'role': 'implementer', 'identity': {'agent_id': 'agent-1', 'session_id': 'sess-1', 'model_id': 'model-1', 'role': 'implementer'}, 'ttl_seconds': 3600.0}, 'PROTECTED_MUTATION') != ('lease.acquire', {'task_id': 'T-001', 'role': 'implementer', 'agent_id': 'agent-1', 'session_id': 'sess-1', 'model_id': 'model-1', 'ttl_seconds': 3600.0}, 'PROTECTED_MUTATION')

E  At index 0 diff: ('lease.renew', {'task_id': 'T-001', 'role': 'implementer', 'token': 'token-abc', 'identity': {'agent_id': '', 'session_id': '', 'model_id': '', 'role': 'implementer'}, 'ttl_seconds': 3600.0}, 'PROTECTED_MUTATION') != ('lease.renew', {'task_id': 'T-001', 'role': 'implementer', 'token': 'token-abc', 'agent_id': '', 'session_id': '', 'model_id': '', 'ttl_seconds': 3600.0}, 'PROTECTED_MUTATION')

E  At index 0 diff: ('lease.release', {'task_id': 'T-001', 'role': 'implementer', 'token': 'token-abc', 'identity': {'agent_id': '', 'session_id': '', 'model_id': '', 'role': 'implementer'}}, 'PROTECTED_MUTATION') != ('lease.release', {'task_id': 'T-001', 'role': 'implementer', 'token': 'token-abc', 'agent_id': '', 'session_id': '', 'model_id': ''}, 'PROTECTED_MUTATION')
```

改后（`TestToolsP4LeaseRoute`：**13 passed in 1.68s**，含 3 条原用例 + 3 条新增否定断言）：

```
tests\test_http_unsupported_error_cutover.py .............               [100%]
============================= 13 passed in 1.68s ==============================
```

## 4. 文件哈希

```
51c7036f831a0c1989c10ea8b01eb342940b7e9c65b69a49b54dfc901cebfd27  tests/test_http_unsupported_error_cutover.py
```

## 5. KNOWN-RED 回填

T1 证据 `evidence/T-1795907559955-209aa40c/handoff-receipt.md` 的「已知红登记」节中
`<待 team-lead 回填>` 已替换为本单号 **T-1795908800942-1130452c**。
`evidence/T-1795907559955-209aa40c/evidence.md` **未改动**，其 sha256 仍为
`9acc90be54c339cafb67e2dea12960ae0b46eb9dd10fb3bf9361db99abee9cf4`（T1 的 report/handoff
证据哈希持续有效）。

## 6. 禁区遵守

仅动 `tests/test_http_unsupported_error_cutover.py` + 本单证据 + T1 handoff-receipt 回填。
未改源码（`tools_lease.py` 未触碰）、未改 `docs/mcp_tools.md`、未改 daemon Rust、未碰
`db/schema.py`、未改 `cli/main.py`、未碰并行线 `rust_ext/src/daemon/snapshot_state.rs`、
未 apply/close/supersede、未直写 SQLite。
