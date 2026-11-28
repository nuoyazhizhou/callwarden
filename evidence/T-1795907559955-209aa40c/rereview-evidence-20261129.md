# 复评证据（独立 Reviewer blind_first_pass）：T-1795907559955-209aa40c

- 任务：`T-1795907559955-209aa40c`（MCP lease 工具 identity 嵌套组装）
- 角色：reviewer（runtime_role=independent_reviewer）
- 评审者：`reviewer-leasefix-01` / `inst-leasefix-review-20261129-01` / `sess-leasefix-review-20261129-01` / model `deepseek-v4-flash`
- 独立性：**全新身份**，未复用 executor `executor-leasefix-01` / `inst-leasefix-20261129-01` / `sess-leasefix-20261129-01`
- 评审阶段：`blind_first_pass`（未看 reveal；仅基于 commit、测试、daemon 事实）
- 结论：**PASS** → handoff `reviewer_pass` → adjudicator
- verdict_id：`V-393e2cf0b7ccb24083c988b1`（event 949）
- lease：`L-6abc56d524c28285`，fencing_counter=1（评审后已释放）
- 被评步骤：`S-1795907559964-211b1b28`（step#1 test；step#0 `S-1795907559964-21199d20` 一并核验）
- 复审快照：`snapshot_id=348b84d06b850197`（取自本任务 report 事件 18632 的权威快照）
- view_manifest_hash：`af4a15f9fd63a96a60dc9602a8a34c5ca0fad939adc1bd251036468357149183`

view_manifest_hash 的可复算载荷（canonical JSON，sort_keys、无空格）：

```json
{"base_commit":"7d2576a","blind_commits":["0eabd72cf7cb8dfb3f538b08058deba8270db81c","4b92acf9e05a09f3c6bfc5f912cfbffaa400136e"],"files":{"docs/mcp_tools.md":"5a37d0434c37c7834622c9769be754aae927476dda5c69a3156701356af80d55","server/tools/tools_lease.py":"66d1df0f34e37464b39169285c995e7c6ec578318fa5d81032ffc6e890d5ad73","tests/test_http_governance_error_cutover.py":"54c03e69074ea0c3e6b99295a0d37bd4fadf3b73da5a54bb35814cf66b872f23","tests/test_mcp_tools_lease_identity.py":"0642107229f08740422334747bfcf0c504ab2d7369ac27719d6741df41e35b5e"},"task_id":"T-1795907559955-209aa40c","test_evidence":{"errors":0,"failed":0,"files":2,"tests":133}}
```

## 1. 交付物范围（`git show --numstat`）

```
0eabd72  docs/mcp_tools.md                     5   3
         server/tools/tools_lease.py          72   3
4b92acf  tests/test_http_governance_error_cutover.py   67   4
         tests/test_mcp_tools_lease_identity.py       331   0
```

白名单校验通过：step#0 仅源码 + 文档，step#1 仅 2 个测试文件；**未**改 daemon Rust、
`db/schema.py`、`cli/main.py`（三处均无出现在任一 commit 的 stat 中）。

## 2. 逐条独立核验

| # | 要点 | 判定 | 我的验证方式 |
| --- | --- | --- | --- |
| 1 | `_lease_holder_identity` 不为缺失字段填默认值 | pass | 读 `server/tools/tools_lease.py:28-61`，四字段原样赋值，无 `or "unknown"`/hostname/`"mcp"` |
| 2 | `agent_instance_id` 仅非空并入 | pass | `if agent_instance_id: identity["agent_instance_id"]=...`（:58-59）；测试 `test_helper_omits_agent_instance_id_when_empty` 覆盖 `""`/`None`/省略 |
| 3 | params 键集 | pass | acquire `{task_id,role,identity,ttl_seconds}`；renew 另含 `token`；release 无 `ttl_seconds`；顶层扁平三键已移除 |
| 4 | 无本地 E_IDENTITY_INCOMPLETE 短路 | pass | 三工具体均为单条 `return _route(...)`；`grep E_IDENTITY_INCOMPLETE` 仅命中文档字符串 |
| 5 | `identity.role` 恒等于 `role` | pass | 同一 `role` 变量写入两处；与 `cli/main.py:16597` `{**identity,"role":opts.role}` 同口径 |
| 6 | 未越界改文件 | pass | 见 §1 |
| 7 | step1 测试真断住 wire 形状 | pass | 严格 `==`；新增 3 参数化否定断言；敏感性自检见 §3 |
| 8 | 测试全绿 | pass | 133 / 189 见 §4 |
| 9 | 真实 daemon 对照探针 | pass | 我独立复现，文案差异见 §5 |
| 10 | 证据完整性 | pass | 实算 sha256 见 §6，与 report/handoff 三元组一致 |
| 11 | 文档一致性（AC-01-7） | pass | `docs/mcp_tools.md:1971-1980` 参数列含 `agent_instance_id?`，新增「holder identity 组装」段与实现一致 |

## 3. 断言敏感性自检（证明「扁平回归」会被拦下）

在**不改源码**前提下，用 stub 把工具壳输出人为还原成旧扁平形状，再套用本单新增断言：

```
模拟扁平 wire: {'task_id': 'T-1', 'role': 'implementer', 'ttl_seconds': 3600.0,
                'agent_id': 'agent-1', 'session_id': 'sess-1', 'model_id': 'model-1'}
断言敏感命中: ['strict_eq', 'flat_agent_id', 'flat_session_id', 'flat_model_id', 'identity_missing']
→ 扁平回归会被拦下
```

即：`expect_params` 严格全等、三条扁平键否定、`identity` 为 dict，共 5 个独立触发点。

## 4. 测试实跑（环境：`C:\Python314\python.exe`，pytest 9.0.2 + defusedxml + mcp）

```
$ python -m pytest tests/test_mcp_tools_lease_identity.py tests/test_http_governance_error_cutover.py -q
133 tests, 0 failed, 0 error, 0 skipped        （junitxml 解析）

$ python -m pytest tests/test_http_governance_error_cutover.py \
                   tests/test_mcp_tools_lease_identity.py \
                   tests/test_http_unsupported_error_cutover.py -q
189 tests, 0 failed, 0 error, 0 skipped        （91 + 42 + 56）

$ python -m pytest <相邻 lease 面 6 文件> --junitxml=.t1compat.xml -q
90 tests, 0 failed, 0 error, 0 skipped
（test_http_combined_worker_cutover / test_http_daemon_capability_matrix /
  test_mcp_assignment_show_http_rpc / test_mcp_compat_identity-lease-small_http_rpc /
  test_mcp_response_budget / test_srv_019）
```

注：本仓 `addopts = "-q --tb=short"`，pytest 9 在本机不打印末行 summary，故计数取自
`--junitxml` 解析（`tests` / `failures` / `errors` / `skipped` 属性）。

## 5. daemon identity 解析对照探针（我独立复现，零 mutation）

```
NESTED_INCOMPLETE | E_IDENTITY_INCOMPLETE | identity 必须同时包含 agent_id/session_id/model_id/role
FLAT_CONTROL      | E_IDENTITY_INCOMPLETE | acquire lease 需要 identity（agent_id/session_id/model_id/role）
```

- 嵌套（identity 存在但 model_id 空）→ 命中 `task_collab_shared.rs:149-156` 四字段校验；
- 扁平（无 identity 键）→ 命中 `task_collab_lease.rs:1295-1301` 的 `identity is None` 分支。
两条文案的差异即「daemon 是否解析到嵌套 identity」的可观测判据，与 executor 记录一致。
探针后 `cw lease status` 复核未产生新 lease（两次均在 identity 校验阶段失败，未进入 insert）。

## 6. AC-01-5 加强证据：holder 校验确已生效

持真 token 但用错误 `agent_id` 调 `lease.renew`：

```
WRONG-HOLDER -> E_LEASE_HOLDER_MISMATCH | holder Identity 与 lease (L-6abc56d524c28285) 不一致
```

修复前扁平透传导致 `identity=None`，该 holder 校验被跳过；现证嵌套 identity 已贯通到
lease holder 校验路径。

## 7. 证据哈希（我实算）

```
9acc90be54c339cafb67e2dea12960ae0b46eb9dd10fb3bf9361db99abee9cf4  evidence/T-1795907559955-209aa40c/evidence.md
e6a4484f2f8e6ffe6861ccdd609604079e0224a877cd0afc5926a264070cf858  evidence/T-1795907559955-209aa40c/handoff-receipt.md
66d1df0f34e37464b39169285c995e7c6ec578318fa5d81032ffc6e890d5ad73  server/tools/tools_lease.py（0eabd72 与工作树一致）
5a37d0434c37c7834622c9769be754aae927476dda5c69a3156701356af80d55  docs/mcp_tools.md（同上）
```

- evidence.md 哈希与 verdict 报告/handoff 记录（task_events 18632、18635）**一致**；
- `evidence.md` 未被 known-red 登记污染（executor 将登记写入 `handoff-receipt.md`，处置正确）。

## 8. 非阻断观察（不构成本单 BLOCKED 理由）

1. **`admin.assignment_create` 仍下发扁平三键**（`tools_lease.py:250`）。daemon
   `admin_handlers.rs:719-724` 用 `require_str_param` 直读扁平键，属另一契约面，
   不在本单 lease 家族范围，不构成不一致。
2. **KNOWN-RED 承接**：孪生文件 3 条红由 adjacent 单 `T-1795908800942-1130452c`
   （commit `1883ebc`）承接；本单 handoff-receipt 已登记，未改 evidence.md。
   该承接的正确性与闭合由 T3 复评独立判定。
3. 测试 `test_agent_instance_id_absent_when_not_passed` 允许「键不存在**或**为空串」两种
   形态（略宽），但同文件 `test_lease_acquire_params_exact` 等严格 `==` 用例已强制四键，
   实际未放松。

## 9. 复评命令清单（可重放）

```bash
cd /c/git_work/callwarden
git show --stat 0eabd72; git show --stat 4b92acf
git show 0eabd72 -- server/tools/tools_lease.py docs/mcp_tools.md
git show 4b92acf -- tests/test_http_governance_error_cutover.py
sha256sum evidence/T-1795907559955-209aa40c/evidence.md
C:/Python314/python.exe -m pytest tests/test_mcp_tools_lease_identity.py \
    tests/test_http_governance_error_cutover.py --junitxml=.t1_junit.xml -q
C:/Python314/python.exe -m pytest tests/test_http_governance_error_cutover.py \
    tests/test_mcp_tools_lease_identity.py tests/test_http_unsupported_error_cutover.py \
    --junitxml=.t13_junit.xml -q
```
