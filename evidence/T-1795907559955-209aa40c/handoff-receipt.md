# Handoff 收据：T-1795907559955-209aa40c

- handoff 时间（daemon 权威时钟）：1795908567 附近
- outcome：executor_ready_for_review
- from_role：executor → next_role：reviewer
- request_id：`ho-leasefix-20261129-01`
- event_id：18635
- replayed：false
- task status：review
- 新 assignment：`A-8df1e71c7f1a6f0806578435`（reviewer）
- report_request_id：`req-7ba923981998`（step1 带证据 report）
- evidence_path：`evidence/T-1795907559955-209aa40c/evidence.md`
- evidence_hash（sha256）：`9acc90be54c339cafb67e2dea12960ae0b46eb9dd10fb3bf9361db99abee9cf4`
- independence_requirement：required
- step_id：`S-1795907559964-211b1b28`

## Lease 收尾

- lease_id：`L-ede3d1b441cb3cc9`
- fencing_counter：1
- 释放结果：`{"ok": true, "status": "released", "released_at": 1795908567.0}`
- 未遗留 active lease（已用 raw token 释放，避免 review_pending 锁卡）

## 提交

| step | commit | 说明 |
| --- | --- | --- |
| step#0 | `0eabd72cf7cb8dfb3f538b08058deba8270db81c` | `fix(mcp): lease_acquire 组装 identity 嵌套对象并补 agent_instance_id (... step#0)` |
| step#1 | `4b92acf9e05a09f3c6bfc5f912cfbffaa400136e` | `test(mcp): lease 工具 identity 嵌套契约与 agent_instance_id 覆盖 (... step#1)` |

## 未纳入本单的白名单外连带项

`tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute` 3 条
lease 用例仍断言扁平 params，因本单 step1 target_file 白名单不含该文件，未提交修改。
复现命令：

```
python -m pytest tests/test_http_unsupported_error_cutover.py -q
# 3 failed（lease_acquire / lease_renew / lease_release）
```

建议以独立后续步骤（target_file 含该文件）同步为嵌套 identity 口径。

## 真实 daemon 对照探针（零 mutation，2026-11-29 11:29 本地）

任务 `T-1795907559955-209aa40c`（有 canonical binding），两探针均在 identity 校验阶段
失败、未进入 insert，`cw lease status` 复核仍为 `released`、无新 lease。

1. 新工具壳（嵌套 identity，故意把 `model_id` 置空）：

```
MCP-TOOL-NESTED-INCOMPLETE: E_IDENTITY_INCOMPLETE | identity 必须同时包含 agent_id/session_id/model_id/role
```

→ 命中 `task_collab_shared.rs` 四字段校验，证明 daemon **已解析到嵌套 identity**。

2. 旧壳形状对照（扁平字段直打 `route_rpc('lease.acquire', {..., 'agent_id':..., 'session_id':..., 'model_id':...})`）：

```
FLAT-CONTROL: E_IDENTITY_INCOMPLETE | acquire lease 需要 identity（agent_id/session_id/model_id/role）
```

→ 命中 `task_collab_lease.rs:1296-1301` 的 `identity is None` 分支，证明扁平透传在修复前
必然失败、修复后才进入四字段校验。两条错误文案的差异即为「identity 是否组装到嵌套键」
的可观测判据。

