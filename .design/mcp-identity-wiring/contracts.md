# MCP 工具 identity 装配缺失 — 函数级契约（R3）

- **feature**: mcp-identity-wiring
- **阶段**: R3（契约 + 门禁）
- **生成时间**: 2026-11-29 +0800
- **依据 HEAD**: `dbc9994`
- **契约单源**: 本文件是 C1-C7 的唯一契约来源；`task-map.md` 只做卡片↔task 映射，不重复契约正文。

---

## 1. 契约卡片

### C1 — `_lease_identity` / `_identity_wire`（新增私有 helper）

| 项 | 内容 |
|---|---|
| 签名 | `def _lease_identity(agent_id: str, session_id: str, model_id: str, role: str, agent_instance_id: str = "") -> dict`（名称与落点由实现者定，语义不得变） |
| 入参 | `agent_id/session_id/model_id/role` 均为调用方原值，**不得做任何默认值填充或推导**（禁 `or "unknown"`、禁 hostname 兜底） |
| 出参 | `{"agent_id": <原值>, "session_id": <原值>, "model_id": <原值>, "role": <原值>}`；`agent_instance_id` 非空时并入 `agent_instance_id` 键，空串时**不并入**（与 CLI `_collect_lease_identity` 的 `if instance_id:` 同语义，`cli/main.py:16337-16339`） |
| 异常路径 | 不抛异常。空值原样返回空串，交给 daemon `parse_action_identity`（`task_collab_shared.rs:149-156`）fail-closed |
| 校验归属 | **归属 daemon**。工具壳不预校验、不改写、不填默认值——这是 AC-01-4 的核心，也是"不得因组装而放松校验"的唯一落实方式 |
| 复用/新建 | new（`server/tools/` 现无 identity 组装 helper，见 symbol-anchor E4 反证） |
| 测试要点 | ①四字段齐全→键集恰为 4；②带 instance→键集 5；③空串字段仍出现且值为 `""`（不得被省略）；④instance 为空串→该键不存在 |

### C2 — `lease_acquire`（extend）

| 项 | 内容 |
|---|---|
| 现状 | `lease_acquire(task_id, role="implementer", agent_id="", session_id="", model_id="", ttl_seconds=3600.0)`，params 扁平透传（`server/tools/tools_lease.py:30-60`） |
| 目标签名 | 增 `agent_instance_id: str = ""`，其余参数名/默认值**保持不变**（避免破坏已有 MCP 调用方） |
| 目标 params | `{"task_id": task_id, "role": role, "identity": C1(agent_id, session_id, model_id, role, agent_instance_id), "ttl_seconds": ttl_seconds}` |
| 与 CLI 一致性 | 键集必须等于 `cli/main.py:16598-16603` 的 payload 键集 `{task_id, role, identity, ttl_seconds}`；`identity.role` 必须等于 `role` 参数（CLI `{**identity, "role": opts.role}`） |
| 异常路径 | 透传 daemon 结构化拒绝：`E_IDENTITY_INCOMPLETE`（四字段任一空）、`E_LEASE_ACTIVE_EXISTS`、`E_LEASE_ALREADY_ACTIVE`、`E_LEASE_CLOCK_UNAVAILABLE`、`E_LEASE_TOKEN_*`。工具壳**不得**吞异常或改写 code |
| 成功返回 | `{lease_id, token, fencing_counter, acquired_at, expires_at, ...}`（`task_collab_lease.rs:1483-1500`）；raw `token` 仅此一次返回 |
| 校验归属 | 身份完整性/lease 状态/时钟 → daemon；工具壳只负责"形状正确" |
| 测试要点 | AC-01-1/2/3/4/6；特别覆盖"空 model_id 时 `params["identity"]["model_id"] == ""` 且无默认值" |

### C3 — `lease_renew`（extend）

| 项 | 内容 |
|---|---|
| 目标签名 | 增 `agent_instance_id: str = ""` |
| 目标 params | `{"task_id","role","token","identity": C1(...), "ttl_seconds"}` |
| 行为变更 | 修复后 daemon 走 `if let Some(id)` 分支（`task_collab_lease.rs:1616-1626`），holder(agent/session/model) 不匹配 → `E_LEASE_HOLDER_MISMATCH`。**此前被静默跳过**，属恢复契约本意，须在交付说明中标注 |
| 校验归属 | holder 匹配 → daemon；工具壳不比对 |
| 测试要点 | AC-01-5；负向 holder 不匹配用例（能跑则 RPC，跑不了则 N/A 留证） |

### C4 — `lease_release`（extend）

| 项 | 内容 |
|---|---|
| 目标签名 | 增 `agent_instance_id: str = ""` |
| 目标 params | `{"task_id","role","token","identity": C1(...)}` |
| 行为变更 | 同 C3，holder 校验转生效（`task_collab_lease.rs:1798-1808`）；注意 daemon 事件 actor 仍取 lease holder（`holder_identity`，`:1240-1258` 显式清空 instance），本卡**不改**该行为 |
| 测试要点 | AC-01-5 |

### C5 — `append_evidence`（extend）

| 项 | 内容 |
|---|---|
| 现状 | 14+ 参数，其中 `identity_role/identity_agent_id/identity_session_id/identity_model_id` 四个扁平键在 daemon 侧**零引用**（symbol-anchor §2 反证：`grep identity_agent_id rust_ext/src/daemon/*.rs` 零命中） |
| 目标 params | 移除上述 4 个扁平键，改为 `"identity": {"agent_id": identity_agent_id, "agent_instance_id": <新增可选入参>, "session_id": identity_session_id, "model_id": identity_model_id, "role": identity_role}` |
| 签名兼容 | 保留原 4 个 `identity_*` 参数名与默认值（否则破坏既有 MCP 调用方），并新增 `identity_agent_instance_id: str = ""`（与 `submit_verdict` 的命名习惯一致，`tools_collab.py:174`） |
| 异常路径 | `E_IDENTITY_REQUIRED`（`task_collab_evidence.rs:77-83`）此前必然触发，修复后仅在四字段空时触发；`E_LEASE_*`、`E_EVIDENCE_MANIFEST_PATH_INVALID` 保持不变 |
| 测试要点 | AC-02-1/4；`WRITE_ROUTE_CASES` 中 `append_evidence` 的 `expect_params` 必须更新（否则测试会锁死旧错误形状） |

### C6 — `task_remediation_create`（extend）

| 项 | 内容 |
|---|---|
| 目标 params | 扁平 `identity_role/identity_agent_id/identity_session_id/identity_model_id` → 嵌套 `identity`（含可选 instance） |
| 关键约束 | 这些参数在 source_findings/request_id 重放指纹算法之外（`task_collab_lifecycle.rs:678-690` 只对 task_id/source_step_id/source_outcome/source_verdict_id/source_findings 做 sha256）→ 改形状不影响幂等指纹。**实现者须复核该结论**，若发现 identity 参与指纹须立即回退到本卡（open） |
| 行为变更 | `validate_lease_for_mutation` 第 6 步 holder 校验转生效（`task_collab_lifecycle_ops.rs:264-272`）→ 可能新增 `E_LEASE_HOLDER_MISMATCH` |
| 测试要点 | AC-02-2/3/4 |

### C7 — `task_step_resolve`（extend）

| 项 | 内容 |
|---|---|
| 目标 params | 同 C6 |
| 行为变更 | 同上；另：resolution 事件 actor 归属将携带真实身份（此前 identity=None，归属信息不可信） |
| 测试要点 | AC-02-2/3/4 |

---

## 2. 异常场景矩阵（8 类，G6 门禁要求）

| # | 类别 | 触发方式 | 期望行为 | 承载 AC |
|---|---|---|---|---|
| X1 | 输入缺失/非法 | `agent_id=""` 或 `model_id=""`；`ttl_seconds<=0` | daemon fail-closed `E_IDENTITY_INCOMPLETE` / `invalid_params("ttl_seconds 必须大于 0")`；工具壳不填默认值、不本地短路 | AC-01-4 |
| X2 | 身份不一致 | identity 的 agent/session/model 与 lease holder 不符（renew/release/remediation/step_resolve） | 修复后 `E_LEASE_HOLDER_MISMATCH`（此前静默通过 = 漏洞） | AC-01-5 / AC-02-3 |
| X3 | 状态冲突 | 已有未过期 active lease 且 holder 心跳新鲜 | `E_LEASE_ACTIVE_EXISTS`（`task_collab_lease.rs:1394-1404`），不覆盖 | AC-01-1（不变） |
| X4 | 并发/双活 | 两方同时 acquire，唯一索引冲突 | `E_LEASE_ALREADY_ACTIVE`（`:1457-1472` 唯一索引兜底） | 回归 |
| X5 | 依赖不可用 | daemon 未起 / transport 不可用 | `route_rpc` 抛 `DaemonUnavailableError`（`daemon_client.py:4124-4131`），MCP 层不下沉本地 SQLite | 回归 |
| X6 | 时钟不可用 | daemon 未注入权威时钟 | `E_LEASE_CLOCK_UNAVAILABLE`（`task_collab_lease.rs:1303-1306`），不降级到客户端时间 | 回归 |
| X7 | 幂等重放 | 同 `request_id` 重复写 | `route_rpc` 注入 `request_id`（`daemon_client.py:4136-4139`）+ daemon `check_dedup` → 返回缓存结果；**identity 变化不得绕过 dedup** | AC-02-2（C6 指纹复核） |
| X8 | 语义降级/形状漂移 | 工具壳再次发出扁平字段 / 漏 `identity.role` | daemon 双保险：无 `identity` 键 → `E_IDENTITY_INCOMPLETE`；有 identity 但 role 空 → 同错误（`task_collab_shared.rs:149-156`） | AC-01-2/4 |

> 附：**X2 是本卡最容易被忽略的一类**——修复前它不是"未处理异常"，而是"异常永不发生"，因此既有测试不会失败，必须新增负向用例才能锁住。

---

## 3. 未决项（三态）

| ID | 状态 | 内容 | 阻塞哪一步 | 谁来解 |
|---|---|---|---|---|
| O1 | **confirmed** | 工具壳负责组装 `identity`，`identity.role` 取 `role` 参数值（对齐 `cli/main.py:16597`） | — | 已定 |
| O2 | **assumption** | `agent_instance_id` 仅前向兼容透传：`task_leases` 无该列（`db/schema.py:1653-1671`），lease 路径不校验、不落库。若用户要求"lease 绑定实例"，那是 Req 11.2 契约变更，需另立项 | T1 step0（接受该假设即可动工） | 用户确认 |
| O3 | **open** | T2 修复后 holder 校验转生效，是否存在依赖"空 identity 蒙过校验"的现网/测试调用方（如某些脚本直接调 MCP `append_evidence` 不传 identity_*） | 阻塞 T2 判定"可合并"；不阻塞 T1 | executor 实施时 grep + 跑相关测试确认，结果回填本行 |
| O4 | **assumption** | 无第三方 MCP 客户端固化扁平形状（方案 B 被否决的前提） | 若有反例需重开方案对比 | 用户确认 |

---

## 4. 设计门禁四件套核对

| 门禁项 | 要求 | 状态 | 证据 |
|---|---|---|---|
| ① 方案对比 ≥2（含优缺点与失效模式） | ≥2 且有失效模式 | **齐** | requirements-brief §4：A（含 F1/F2/F3 失效模式与缓解）、B（3 条否决理由 + 保留意见）、C（否决理由） |
| ② 被否决方案的理由 | 逐条写明 | **齐** | 同上 |
| ③ 异常场景矩阵 8 类 | ≥8 类 | **齐** | 本文件 §2（X1-X8） |
| ④ 未决项三态 | confirmed/assumption/open 全覆盖 | **齐** | 本文件 §3（O1 confirmed / O2、O4 assumption / O3 open），并写明各自阻塞步骤 |

**门禁结论：齐。可进 R4 建单。**

补充说明（不作第 5 项）：R2 出现一次需求层修订（AC-01-3 口径不可验收），已按规程回改 `ac-map.md` 并在此留痕（symbol-anchor §4），不属于门禁缺项。

---

## 5. 实现者须知（不进代码，只作约束）

1. `identity` 必须是**真 dict**，不得传 JSON 字符串——虽然 `parse_action_identity` 支持字符串（`task_collab_shared.rs:113-123`），但 CLI 走 dict，工具壳走字符串会造成第二条漂移路径。
2. 四个 `identity_*` 参数不得同时保留在 payload 里（哪怕 daemon 忽略）——AC-02-1 明确要求移除，否则下次有人看 payload 又会照抄扁平键。
3. 任何"为了兼容而补默认值"的改动都视为违反 AC-01-4。
4. 不要在工具壳里做 `if not agent_id: return {"ok": False, "code": "E_IDENTITY_INCOMPLETE"}` 之类的本地短路——deny 决策归属 daemon，本地短路会让 error shape 与 daemon 不一致（本仓已有 fail-closed 契约：工具壳只做形状适配）。
