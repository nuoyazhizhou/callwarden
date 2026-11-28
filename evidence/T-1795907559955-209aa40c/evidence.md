# 证据：MCP lease 工具 identity 嵌套组装（T-1795907559955-209aa40c）

- 任务：T-1795907559955-209aa40c（open/queued → review）
- Assignment：A-9db23b837ddeafcc49b128a4
- 执行角色：executor（租约 role=executor）
- 执行者：agent_id `executor-leasefix-01` / agent_instance_id `inst-leasefix-20261129-01`
- session_id：`sess-leasefix-20261129-01`；model_id：`deepseek-v4-flash`
- 仓库：`C:\git_work\callwarden`（master）

## 1. 缺陷根因（代码级复核）

| 位置 | 事实 |
| --- | --- |
| `server/tools/tools_lease.py`（修复前 :30-60 / :63-91 / :94-120） | `lease_acquire`/`lease_renew`/`lease_release` 直接透传**扁平字段** `{task_id, role, agent_id, session_id, model_id[, ttl_seconds]}`，从不组装 `identity`；签名无 `agent_instance_id` |
| `rust_ext/src/daemon/task_collab_shared.rs:108-112` | `parse_action_identity(params)` 只读 `params.get("identity")`，None/空即 `return Ok(None)`，**无扁平回退** |
| `rust_ext/src/daemon/task_collab_lease.rs:1295-1301` | identity 为 None → `E_IDENTITY_INCOMPLETE`（`acquire lease 需要 identity（agent_id/session_id/model_id/role）`） |
| `cli/main.py:16597` | CLI 正常路径：`_daemon_identity = {**identity, "role": opts.role}`，payload 为 `{task_id, role, identity, ttl_seconds}` |
| `server/daemon_client.py` `route_rpc` | 只做 workspace 注入/幂等 request_id，**不注入 identity**，缺失只能由工具壳补 |

即：MCP `lease_acquire` 恒失败，而 CLI `cw lease acquire` 正常——本次修复让工具壳与 CLI 同口径。

## 2. step0 交付（实现）

step_id：`S-1795907559964-21199d20`（[implement]，target_file `server/tools/tools_lease.py,docs/mcp_tools.md`）

commit：**0eabd72cf7cb8dfb3f538b08058deba8270db81c**
`fix(mcp): lease_acquire 组装 identity 嵌套对象并补 agent_instance_id (T-1795907559955-209aa40c step#0)`

改动摘要：

1. `server/tools/tools_lease.py` 新增**模块级私有** `_lease_holder_identity(agent_id, session_id, model_id, role, agent_instance_id="") -> Dict[str, str]`：
   - 返回 `{agent_id, session_id, model_id, role}`；
   - `agent_instance_id` 非空才并入该键，空串不并入；
   - **不为任何缺失字段填默认值**（无 `or "unknown"` / hostname / `"mcp"`），空值原样空串；
   - 供 acquire/renew/release 三个工具共用。
2. 三个工具签名各增 `agent_instance_id: str = ""`（其余参数名与默认值不变）。
3. `_route` params 改为：
   - acquire：`{task_id, role, identity, ttl_seconds}`
   - renew：`{task_id, role, token, identity, ttl_seconds}`
   - release：`{task_id, role, token, identity}`（**无 ttl_seconds**）
   - 顶层**彻底移除** `agent_id`/`session_id`/`model_id`。
4. `identity.role` 取 `role` 参数值（与 `cli/main.py:16597` `{**identity, "role": role}` 同口径）。
5. 工具壳**不做**本地 `E_IDENTITY_INCOMPLETE` 短路（deny 归 daemon）。
6. `docs/mcp_tools.md:1974-1976` 三行参数列补 `agent_instance_id?`，并在表后新增「holder identity 组装」说明：嵌套 identity、空串不并入、不填默认值、daemon fail-closed。

文件 sha256（step0 提交后工作树内容）：

```
66d1df0f34e37464b39169285c995e7c6ec578318fa5d81032ffc6e890d5ad73  server/tools/tools_lease.py
5a37d0434c37c7834622c9769be754aae927476dda5c69a3156701356af80d55  docs/mcp_tools.md
```

### step0 自检（真跑，stub `_route`）

```
lease.acquire {'task_id': 'T-1', 'role': 'implementer', 'identity': {'agent_id': 'a-1', 'session_id': 's-1', 'model_id': 'm-1', 'role': 'implementer', 'agent_instance_id': 'inst-x'}, 'ttl_seconds': 3600.0}
lease.acquire {'task_id': 'T-1', 'role': 'implementer', 'identity': {'agent_id': '', 'session_id': '', 'model_id': '', 'role': 'implementer'}, 'ttl_seconds': 3600.0}
lease.renew   {'task_id': 'T-1', 'role': 'implementer', 'token': 'tok', 'identity': {'agent_id': 'a-1', 'session_id': 's-1', 'model_id': 'm-1', 'role': 'implementer'}, 'ttl_seconds': 3600.0}
lease.release {'task_id': 'T-1', 'role': 'implementer', 'token': 'tok', 'identity': {'agent_id': '', 'session_id': '', 'model_id': '', 'role': 'implementer'}}
helper empty model: {'agent_id': 'a', 'session_id': 's', 'model_id': '', 'role': 'implementer'}
```

## 3. step1 交付（测试）

step_id：`S-1795907559964-211b1b28`（[test]，target_file `tests/test_http_governance_error_cutover.py,tests/test_mcp_tools_lease_identity.py`）

commit：**4b92acf9e05a09f3c6bfc5f912cfbffaa400136e**
`test(mcp): lease 工具 identity 嵌套契约与 agent_instance_id 覆盖 (T-1795907559955-209aa40c step#1)`

改动摘要：

- `tests/test_http_governance_error_cutover.py`
  - `WRITE_ROUTE_CASES` 新增 `('tools_lease','lease_acquire')`、`lease_renew`、`lease_release` 三条，`expect_params` 用严格 `==`（renew 含 token、release 不含 `ttl_seconds`）；
  - `LEASE_ROUTE_CASES` 由扁平改为嵌套 identity 口径；
  - 新增 `test_lease_write_params_have_no_flat_identity_keys`：显式断言 params 顶层**不含** `agent_id`/`session_id`/`model_id`，且存在 dict 型 `identity`。
- `tests/test_mcp_tools_lease_identity.py`（新建，42 条）
  - helper 单元：`agent_instance_id` 并入 / `""` 与 `None` 不并入；空字段不填默认值；
  - 工具级：三工具传 `agent_instance_id="inst-x"` → `identity["agent_instance_id"]=="inst-x"`；不传 → 键不存在或空串；
  - params 严格 `==`（含 unttl/release 无 ttl）；顶层无扁平四键；
  - 空 `agent_id`/`session_id`/`model_id` 参数化 → 对应 identity 字段为空串且未填默认值；
  - 四字段全空 → 工具壳不抛本地异常、照常下发（fail-closed 归 daemon）；
  - `identity.role` 恒等于 `role` 参数（默认 implementer、显式 reviewer/tester）。
  - 全部经 stub `_route` 捕获 params，**不真连 daemon**。

文件 sha256（step1 提交后工作树内容）：

```
54c03e69074ea0c3e6b99295a0d37bd4fadf3b73da5a54bb35814cf66b872f23  tests/test_http_governance_error_cutover.py
0642107229f08740422334747bfcf0c504ab2d7369ac27719d6741df41e35b5e  tests/test_mcp_tools_lease_identity.py
```

### 测试命令与输出（真实执行）

```
$ python -m pytest tests/test_mcp_tools_lease_identity.py tests/test_http_governance_error_cutover.py -v
============================= test session starts =============================
platform win32 -- Python 3.14.3, pytest-9.0.2, pluggy-1.6.0
rootdir: C:\git_work\callwarden
configfile: pyproject.toml
plugins: timeout-2.4.0, xdist-3.8.0, anyio-4.12.1
collected 133 items

tests\test_mcp_tools_lease_identity.py ................................. [ 24%]
.........                                                                [ 31%]
tests\test_http_governance_error_cutover.py ............................ [ 52%]
...............................................................          [100%]

============================= 133 passed in 8.25s =============================
```

兼容性：`tests/test_mcp_compat_identity-lease-small_http_rpc.py` 未引用 lease 工具签名（仅断言 `assignment_show not in _P4_READ_ONLY_METHODS`），单独与合并运行均 10 passed，无需改动。

## 4. 附注：白名单外孪生测试（已完成裁决跟踪）

`tests/test_http_unsupported_error_cutover.py` 是 `test_http_governance_error_cutover.py` 的孪生文件，其 `TestToolsP4LeaseRoute::LEASE_ROUTE_CASES` 同样断言扁平 params，修复后 3 条失败：

```
FAILED tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute::test_lease_tool_routes_native_rpc[lease_acquire]
FAILED tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute::test_lease_tool_routes_native_rpc[lease_renew]
FAILED tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute::test_lease_tool_routes_native_rpc[lease_release]
```

该文件不在 step1 target_file 白名单，未在本 step 提交；已上报 team-lead 裁决（扩白名单同修 / 另开后续步骤）。

## 5. 租约

- lease_id：`L-ede3d1b441cb3cc9`；fencing_counter：`1`
- role：executor；ttl 3600s
- 收尾释放：见执行回报（`cw lease release`）
