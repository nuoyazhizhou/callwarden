# T-1795907562857-cd8df6dc 交付证据

- **任务**: server/tools/tools_collab.py 三工具 MCP identity 装配缺陷修复（C5/C6/C7）
- **契约源**: `.design/mcp-identity-wiring/contracts.md` C5/C6/C7 卡片
- **执行身份**: agent_id=executor-t2-collabid / session_id=sess-t2-20261129-01 / model_id=Sage-S2.1-Flash / agent_instance_id=inst-t2-20261129-01 / role=implementer（五元组全新，未借用任何已有身份）
- **依据 HEAD**: e6a5f5f（开工时）
- **交付 HEAD**: d5eef90

## 1. 提交

| step | commit | 内容 |
|---|---|---|
| 0 | `cdd1fd8` | fix(mcp): collab 三工具 identity 扁平键改嵌套装配（append_evidence / task_remediation_create / task_step_resolve） |
| 1 | `d5eef90` | test(mcp): collab 三工具 identity 嵌套装配锁定测试 |

## 2. 实现内容（step#0）

对 `server/tools/tools_collab.py` 三个工具做同一变换（样板 = 同文件 `submit_verdict` :236-243）：

1. **签名**：保留原 4 个扁平 `identity_role/identity_agent_id/identity_session_id/identity_model_id` 参数名与默认值（MCP 调用方兼容），新增 `identity_agent_instance_id: str = ""`（与 submit_verdict:174 命名一致）。
2. **wire**：`_route` payload 移除 4 个扁平 `identity_*` 键，改为组装嵌套 identity（真 dict，非 JSON 字符串），`agent_instance_id` 键恒在。
3. **docstring**：补 `identity_agent_instance_id` 参数说明。
4. **硬约束遵守**：不为缺失字段填任何默认值（无 `or "unknown"`/hostname/`"mcp"`）；工具壳不做本地 `E_IDENTITY_INCOMPLETE`/`E_IDENTITY_REQUIRED` 短路（deny 归 daemon）；`identity.role` 恒等于 `identity_role` 参数。

### wire 形状前后对照（append_evidence 为例）

改前（扁平键透传，daemon 侧零引用 = dead param）：

```python
return _route('evidence.append', {..., "identity_role": identity_role,
    "identity_agent_id": identity_agent_id, "identity_session_id": identity_session_id,
    "identity_model_id": identity_model_id, ...}, 'GOVERNANCE_WRITE')
```

改后（嵌套 identity，submit_verdict 同形）：

```python
identity = {
    "agent_id": identity_agent_id,
    "agent_instance_id": identity_agent_instance_id,
    "session_id": identity_session_id,
    "model_id": identity_model_id,
    "role": identity_role,
}
return _route('evidence.append', {..., "identity": identity, ...}, 'GOVERNANCE_WRITE')
```

`task_remediation_create`（→ `task.remediation.create`，PROTECTED_MUTATION）与 `task_step_resolve`（→ `task.step.resolve`，PROTECTED_MUTATION）同变换。

## 3. 幂等指纹复核（C6 关键约束）

`rust_ext/src/daemon/task_collab_lifecycle.rs:678-690` 的 `request_fingerprint` 输入仅含：

```rust
serde_json::json!({
    "task_id": task_id,
    "source_step_id": source_step_id,
    "source_outcome": source_outcome,
    "source_verdict_id": requested_verdict_id,
    "source_findings": requested_findings,
})
```

`parse_action_identity(params)` 在指纹计算**之后**调用且不进入 sha256 输入 → **identity 不参与指纹**，改形状不影响幂等重放/去重（X7）。与契约 C6 结论一致，无需回退。

## 4. O3 未决项结论（已关闭）

**结论：不存在依赖"空 identity 蒙过校验"的外部调用方，T2 可合并。**

排查方法与证据（grep 全仓，排除 tools_collab.py 本身）：

| 候选 | 性质 | 结论 |
|---|---|---|
| `server/tools/_categories.py:122,240,425-426,555` | 工具名分类/元数据表 | 非调用 |
| `server/degraded_mode.py:50` | degraded 语义方法名列表 | 非调用 |
| `scripts/gen_route_matrix.py:154-156,417,423-424` | 路由矩阵元数据 | 非调用 |
| `tests/test_collab_direct_read.py:62-63` | `db.append_evidence(...)` = CodeGraphDB 本地 SQLite 层方法（同名不同物，参数为 contract_hash/snapshot 等，无 identity_*） | 非调用 |
| `tests/test_cli_exit_code_local_input.py:214` | CLI `step-resolve` 子命令，monkeypatch `route_task_write`，走 CLI 路径（CLI 自身经 `_collect_lease_identity` 组嵌套 identity，cli/main.py:16337-16339） | 非调用 |
| `tests/test_task_step_resolve_e2e.py:164-181,218,240` | wire 级测试直接构造**嵌套** `identity` dict 调 daemon RPC（`_resolve_params` → `"identity": _implementer_identity(tag)`），本就符合 daemon native wire；且带 skipif（需 Windows 隔离 daemon） | 无扁平依赖 |
| `tests/test_http_combined_worker_cutover.py:310` / `tests/test_mcp_tools_naming.py:111` | 工具名字符串列表/注释 | 非调用 |
| `.workbuddy/` `.trae-cn/` `Temp/` 历史脚本 | 仅注释、记忆文档、Rust 补丁字符串引用（如 `apply_p0l_*.py` 是历史 dispatch.rs 补丁脚本） | 非调用 |
| `server/compat_worker.py:53` | 仅注册 collab 只读 handler（`_collab_direct_read`），不触三写工具 | 非调用 |

Rust daemon 侧复核：`grep -rn "identity_agent_id\|identity_session_id\|identity_model_id\|identity_role" rust_ext/src/daemon/*.rs` 仅命中 `error.identity_role_mismatch` 字符串与测试函数名，**对扁平键零引用**，symbol-anchor §2 结论复核通过。

## 5. 测试（step#1）

1. `tests/test_http_governance_error_cutover.py`：
   - `WRITE_ROUTE_CASES` 中 `append_evidence` 用例 expect_params 更新为嵌套 identity 形状（扁平键移除）；
   - 新增 `task_remediation_create` / `task_step_resolve` 两用例（断言 identity.role 与 identity.agent_instance_id 透传）；
   - 新增 `TestCollabWriteParamsHaveNoFlatIdentityKeys` 否定断言组（参照 :616 lease 同款）：断言 wire params 含 dict 型 `"identity"` 且顶层无任何 `identity_*` 扁平键。
2. 新建 `tests/test_mcp_collab_identity_wiring.py`（仿 T1 `test_mcp_tools_lease_identity.py` 的 stub `_route` 方式，不连 daemon）：
   - identity 键集恰 5 键（`agent_instance_id` 恒在，空串原样保留，不省略）；
   - `identity_agent_instance_id` 透传（含显式空串）；
   - wire 顶层无扁平键 + RPC 真名/op_class 不变；
   - 空值参数化：空 agent_id/session_id/model_id → 对应字段为空串、不填默认值（禁 unknown/hostname/mcp/localhost）；
   - `identity.role` 恒等 `identity_role` 参数（默认 implementer，显式 reviewer/tester 覆盖）；
   - 四字段全空不本地短路（仍透传 `_route` 由 daemon 拒绝）。
3. 孪生文件 `tests/test_http_unsupported_error_cutover.py`：grep `append_evidence|task_remediation_create|task_step_resolve|tools_collab|submit_verdict` **零命中**（planner 核实一致），零孪生风险，**未修改**（不在白名单）。

### 测试计数

```
C:/Python314/python.exe -m pytest tests/test_http_governance_error_cutover.py tests/test_mcp_collab_identity_wiring.py
→ 149 passed in 10.56s（0 failed / 0 error）
```

## 6. 变更文件与 hash（sha256）

| 文件 | before | after |
|---|---|---|
| `server/tools/tools_collab.py` | `1ca2653ee8669cc1efc116f4818e186b14666a1c3c4ee1576d63c5395a6a190c` | `e7f141c20649e96ac06ca920dd0e9073c9465a3412d74c4038f3200ad94b60ab` |
| `tests/test_http_governance_error_cutover.py` | `54c03e69074ea0c3e6b99295a0d37bd4fadf3b73da5a54bb35814cf66b872f23` | `cc5bb1a0cfba3fad7c61fed6e2ee7327bdbdbd9d4eaea1f4afa7964db4c9a74a` |
| `tests/test_mcp_collab_identity_wiring.py` | （新建） | `f96a254839861f85279f7290a12125a4a8bbf5ccb61b48ce41cf67058026fa8f` |

## 7. 范围合规

- 未改 Rust daemon、未改 `db/schema.py`、未改 `cli/main.py`、未重启共享 daemon；
- 未使用 task.apply/close/supersede（adjudicator 职权）；
- 提交均按 hunk 级 `git add -f <精确路径>` + `git commit -- <路径>`，未携带他人文件。

## 8. 落账记录

- step#0 report：request_id `req-e7816140fc91`（step S-1795907562867-ce225f0c，success）
- step#1 report：见 daemon 返回（step S-1795907562867-ce23ab14）
- lease：lease_id `L-a38cfe62254b490d`，fencing_counter 1
