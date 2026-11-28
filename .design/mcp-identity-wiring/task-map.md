# MCP 工具 identity 装配缺失 — 任务图与建单回执（R4）

- **feature**: mcp-identity-wiring
- **阶段**: R4（建单回执；本文件是**唯一** REQ↔卡片↔task_id 映射表，其他工件只引用不复制）
- **生成时间**: 2026-11-29 07:12 +0800
- **依据 HEAD**: `dbc9994`（`cw daemon health` 回执 `git_commit: dbc9994c845857…`）
- **workspace 配对**: workspace_id=1（daemon 权威）/ 源码树 instance=`4baea3ff12c2ea5c` / 源目录注册 id=1193
- **建单通道**: `cw task create` CLI（daemon 存活；MCP `task_create` 对 steps 数组有序列化先例问题，沿用 preq §13 与 daemon-resource-governance 的做法）
- **需求编号**: REQ-GAP（详见 requirements-brief.md §0）

---

## 1. 批次与任务表（2 张，4 steps）

| # | task_id | REQ | 卡片（符号锚定 title） | steps | blocked-by | 批次 |
|---|---|---|---|---|---|---|
| T1 | `T-1795907559955-209aa40c` | REQ-GAP | `server/tools/tools_lease.py:lease_acquire fix 组装 identity 嵌套对象并补 agent_instance_id 参数（消除 E_IDENTITY_INCOMPLETE）` | 2 | 无（根单，P0 解阻塞） | 1 |
| T2 | `T-1795907562857-cd8df6dc` | REQ-GAP | `server/tools/tools_collab.py:append_evidence fix 组装 identity 嵌套对象并移除 identity_* 扁平键（消除 E_IDENTITY_REQUIRED 并恢复 holder 校验）` | 2 | **T1** | 2 |

**认领顺序**：T1 先（解除 executor 空转）→ T2 后。

> **R4.1 追加（2026-11-29 07:33）**：另有 1 张 adjacent 单 `T-1795908800942-1130452c`（T1 的连带失效：unsupported 侧孪生测试文件），未并入上表以保全原计划历史，回执与扫描留痕见 **§8**。

`blocked-by:` 只是 description 内的文本约定，daemon **不强制**；派工时须显式确认 T1 已闭环再放 T2。强制串行的真实理由是**同文件冲突**：两单的 test step 都改 `tests/test_http_governance_error_cutover.py`（T1 新增 lease 用例、T2 改 `append_evidence` 的 expect_params）。

---

## 2. REQ ↔ AC ↔ 任务覆盖

| REQ | AC（ac-map.md） | 承载任务 |
|---|---|---|
| REQ-GAP（lease 家族） | AC-01-1、AC-01-2、AC-01-3、AC-01-4、AC-01-5、AC-01-6、AC-01-7 | T1 |
| REQ-GAP（collab 家族同型面） | AC-02-1、AC-02-2、AC-02-3、AC-02-4 | T2 |
| REQ-GAP（全局回归） | AC-03-1、AC-03-2、AC-03-3 | T1（step1）+ T2（step1）共同承载 |

14 条 AC 全部有承载任务与证据方式，无遗漏。

---

## 3. 建单回执（daemon 原文抽录）

### T1 — `T-1795907559955-209aa40c`

```
=== Task Created ===
  Task ID: T-1795907559955-209aa40c
  Steps: 2
  [workspace provenance]:
    workspace_id: 1
    workspace_instance_id: 4baea3ff12c2ea5c
    workspace_binding_id: tb-T-1795907559955-209aa40c-4baea3ff12c2ea5c
    workspace_capture_id: wc-4baea3ff12c2ea5c-554658852
    assignment_id: A-9db23b837ddeafcc49b128a4
    step_count: 2
  [Step List]:
    1. [implement] server/tools/tools_lease.py,docs/mcp_tools.md
    2. [test] tests/test_http_governance_error_cutover.py,tests/test_mcp_tools_lease_identity.py
```

- step_id：`S-1795907559964-21199d20`（#0 implement）、`S-1795907559964-211b1b28`（#1 test）
- `task.status` 抽检：两 step `check_items` 均为 **str**（长度分别 ~700 / ~800 字符），非数组、非转义 JSON
- 状态：`lifecycle=open` / `workflow=queued` / `next_action=claim_current_step` / `current_role=executor`

### T2 — `T-1795907562857-cd8df6dc`

```
  Steps: 2
  [workspace provenance]:
    workspace_id: 1
    workspace_instance_id: 4baea3ff12c2ea5c
    workspace_binding_id: tb-T-1795907562857-cd8df6dc-4baea3ff12c2ea5c
    workspace_capture_id: wc-4baea3ff12c2ea5c-3457900152
    assignment_id: A-b78a0edba9bd01a9b5a9bcdf
    step_count: 2
  [Step List]:
    1. [implement] server/tools/tools_collab.py
    2. [test] tests/test_http_governance_error_cutover.py,tests/test_mcp_collab_identity_wiring.py
```

- step_id：`S-1795907562867-ce225f0c`（#0 implement，check_items str 805）、`S-1795907562867-ce23ab14`（#1 test，check_items str 681）
- 状态：`open / queued`

---

## 4. G6 建单形状自查

| 约束 | T1 | T2 | 备注 |
|---|---|---|---|
| title 用符号名、无行号 | ✅ `server/tools/tools_lease.py:lease_acquire` | ✅ `server/tools/tools_collab.py:append_evidence` | 全仓无行号依赖 |
| description 首行 `REQ-xx` 或 `REQ-GAP` | ✅ `REQ-GAP \| non-blocking` | ✅ 同 | 第二行已注明"non-blocking 指不阻塞需求追溯，本身为 BLOCKER"，避免误读 |
| `check_items` 为字符串 | ✅ 抽检 str | ✅ 抽检 str | 未传数组 |
| `action` ∈ implement/fix/test/audit | ✅ implement + test | ✅ implement + test | ⚠ 见 §5 偏差 D1 |
| `steps` 非空 | ✅ 2 | ✅ 2 | 每步可独立 commit+report |
| `target_file` 申报该步全部改动文件 | ✅ #0 两文件逗号分隔；#1 两文件 | ✅ #0 单文件；#1 两文件 | 含单测文件；预防 changes-json 白名单未命中 fail-closed |
| 不改源码 / 不 apply / 不 close / 不 supersede / 不写 SQLite / 不重启 daemon | ✅ | ✅ | 全程只读源码 + `cw` 读接口 + 建单 |

---

## 5. 偏差与观察（必须回报主理人）

| ID | 类型 | 内容 | 处置 |
|---|---|---|---|
| **D1** | 指令偏差（我造成的） | 主理人要求 `action` 用 `fix`；我把代码步写成 `action=implement`（合法 G6 值，语义为"重写参数装配"）。daemon 无"更新已建单 step action"的 RPC（`grep "task.update\|task.patch\|task.amend" dispatch.rs` 零命中），重建会留下无法关闭的重复开放单（我无权 supersede/close），风险更大 | 保留现状并显式披露。若主理人坚持 `fix` 标签，请在派工前决定：由主理人 close 旧单后我重建，或接受 `implement` |
| **D2** | 环境观察 | 复核期间 daemon 实例被他人重启：首次 `cw daemon health` pid=**21948**，建单时 pid=**22548**（`git_commit` 由 `unknown` 变为 `dbc9994`）。非我操作 | 已知悉；两单 provenance capture id 基于新实例，无跨实例错配 |
| **D3** | 事实修正（相对主理人原始结论） | ① `agent_instance_id` **不是** lease 路径的必填项，也不落 `task_leases`（表无该列，`db/schema.py:1653-1671`）；真正要求非空 instance 的是 `task.contract_revise` / `reviewer_pass`，二者未暴露为 MCP 工具。② 同型面比预估更具体：硬失败 2 个（`lease_acquire`、`append_evidence`），静默弱化 4 个（`lease_renew`、`lease_release`、`task_remediation_create`、`task_step_resolve`） | 已写入 requirements-brief §2.1、symbol-anchor §4、ac-map AC-01-3 已改口径 |
| **D4** | 图谱精度观察 | `cw callers parse_action_identity` 报 `task_collab_lease.rs:1236 -> handle_lease_acquire`，源码实测解析在 `1295`、报错在 `1296-1301`（滞后 59 行）；`cw symbol lease_acquire`（MCP 面嵌套函数）查不到，仅 `cw file` 可列。锚定一律用符号名 | 已在 symbol-anchor §1/§2 留痕，供后续审计说明"为何某些结论不依赖图谱行号" |

---

## 6. 未决项（三态，单源在 contracts.md §3）

| ID | 状态 | 内容 | 阻塞 |
|---|---|---|---|
| O1 | confirmed | 工具壳组装 identity，`identity.role` = `role` 参数（对齐 cli/main.py:16597） | — |
| O2 | assumption | `agent_instance_id` 仅前向兼容透传，lease 路径不校验不落库（表无该列）；若要求"lease 绑定实例"属 Req 11.2 契约变更，需另立项 | T1 step0（接受假设即可动工） |
| O3 | open | T2 修复后 holder 校验转生效，是否存在依赖"空 identity 蒙过校验"的现网/测试调用方 | T2 定稿"可合并" |
| O4 | assumption | 无第三方 MCP 客户端固化扁平形状（方案 B 被否决前提） | 若有反例需重开方案对比 |

---

## 7. 交付工件清单

`.design/mcp-identity-wiring/`：
- `requirements-brief.md`（R0：复核结论 + 同型面 + 方案对比 A/B/C + 被否决理由 + 非目标）
- `ac-map.md`（AC-01-1…AC-03-3，含证据采集方式与降级声明）
- `symbol-anchor.md`（E1-E15 reuse/extend/new + cw 留痕 + R2 对 R0 的修订）
- `contracts.md`（C1-C7 契约 + 8 类异常矩阵 + 未决项三态 + 门禁四件套核对）
- `flowchart.md`（现状缺陷路径 / 目标流程含 8 类异常分支 / 未受影响对照组）
- `task-map.md`（本文件）
- `payloads/`：`t1-steps.json`、`t2-steps.json`、`t1-desc.txt`、`t2-desc.txt`（建单原文存档，可复现建单）

---

# §8 R4.1 追加轮：T1 连带失效的 adjacent 单（2026-11-29 07:33 +0800，依据 HEAD `4b92acf`）

> 本节为**追加**内容，§1-§7 为原计划历史，未重写、未重排。

## 8.1 触发事实（主理人派发 + 本轮独立复核）

T1（`T-1795907559955-209aa40c`）step#0 `0eabd72` 把 `lease_acquire/renew/release` 的 `_route` params 改为嵌套 `identity`；T1 step#1 `4b92acf` 只改两个文件（`tests/test_http_governance_error_cutover.py`、`tests/test_mcp_tools_lease_identity.py`）。**漏扫 governance 侧孪生件的对称件** `tests/test_http_unsupported_error_cutover.py`。

本轮实跑复核（Python 3.14.3 / pytest 9.0.2，HEAD `4b92acf`）：

```
pytest tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute -v
→ 3 failed, 7 passed in 2.01s
FAILED ...::test_lease_tool_routes_native_rpc[lease_acquire]
FAILED ...::test_lease_tool_routes_native_rpc[lease_renew]
FAILED ...::test_lease_tool_routes_native_rpc[lease_release]
```

失败原文（acquire 一条，另两条同型）：

```
assert calls == [(rpc_method, expect_params, op_class)]
At index 0 diff:
  ('lease.acquire', {'task_id': 'T-001', 'role': 'implementer',
                     'identity': {'agent_id': 'agent-1', 'session_id': 'sess-1',
                                  'model_id': 'model-1', 'role': 'implementer'},
                     'ttl_seconds': 3600.0}, 'PROTECTED_MUTATION')
!=
  ('lease.acquire', {'task_id': 'T-001', 'role': 'implementer',
                     'agent_id': 'agent-1', 'session_id': 'sess-1',
                     'model_id': 'model-1', 'ttl_seconds': 3600.0},
   'PROTECTED_MUTATION')
```

T1 范围两文件实测绿：`pytest tests/test_http_governance_error_cutover.py tests/test_mcp_tools_lease_identity.py -q → 133 passed`。

## 8.2 同型盲区扫描（防第三次遗漏）

扫描口径：**patch 模块级 `_route` 并比对 params 的测试**（这才是能锁定 wire 形状的测试形态）。

| 步骤 | 命令 | 结果 |
|---|---|---|
| S1 | `grep -rn "def .*recorder" tests/ --include=*.py` | `_route_recorder` helper 仅 4 个文件：`test_http_governance_error_cutover.py:82`、`test_http_unsupported_error_cutover.py:76`、`test_http_native_read_cutover.py:68`、`test_workspace_write_rpc_http.py:252` |
| S2 | 后两者 lease 命中计数 | 均为 0（`test_workspace_write_rpc_http.py` 的 2 处 lease 匹配是文档串里的 "release" 字样） |
| S3 | `grep -rln "tools_lease" tests/ --include=*.py` | 10 个文件；除上述 2 个 cutover 文件外，其余只做模块导入/成员集断言/文件清单/响应预算，不比 params |
| S4 | `grep -rn "lease\.acquire\|lease\.status\|lease\.list_events" tests/ --include=*.py` | 另有 CLI 侧（`_route_lease_write`）、convergence/e2e、governance harness 真 daemon 调用；均非 `tools_lease._route` params 快照 |

**结论：仅 2 处，无第三处。**

已逐项排除的候选：
- `tests/test_http_daemon_capability_matrix.py:64-68` —— 仅 tool→rpc 名映射，不含 params。
- `tests/test_mcp_compat_identity-lease-small_http_rpc.py:144-147` —— 仅校验 `_P4_READ_ONLY_METHODS` 成员，不含 params。
- `tests/test_http_governance_error_cutover.py:901-919`（`POSITIVE_RPCS`）—— 真实 daemon 对齐门，只断言"非 method_not_found"，不比 params，故 `lease.renew` 条目缺 `identity` 也不影响。
- `tests/test_cli_094_http_rpc.py`、`tests/test_cli_011_http_rpc.py` 等 CLI 侧 —— 断言的是 `cli/main.py` 的 `_route_lease_write` 自己的装配，与 MCP 工具壳 `tools_lease._route` 是两条独立路径，不在本 feature 范围。
- `tests/test_c14_c15_assignment_contract.py:181` —— 正则断言 `assignment_create` 签名，与 lease 家族无关。

**顺带结论（对 T2 有用）**：`tests/test_http_unsupported_error_cutover.py` **不含任何 collab 工具用例**（`grep append_evidence|remediation_create|step_resolve` 零命中），故 T2 修改 `tools_collab.py` 不会在该文件产生同类连带失效——T2 的孪生风险面为零。

## 8.3 本轮追加任务（1 张，1 step）

| task_id | REQ | title（符号锚定，无行号） | action | blocked-by | 合并关系 |
|---|---|---|---|---|---|
| `T-1795908800942-1130452c` | REQ-GAP | `tests/test_http_unsupported_error_cutover.py:LEASE_ROUTE_CASES fix 断言改嵌套 identity 形状（T1 连带失效）` | implement（1 step） | `T-1795907559955-209aa40c`（**名义**：T1 两步已入 master，前置实际已满足，可立即动工） | 无合并（单一文件单根因） |

- step_id：`S-1795908800954-11eb1c6c`（#0 implement，`check_items` 为 **str**，长度 2602）
- assignment_id：`A-74f57e340c7233ab7d377c39`
- workspace provenance：`workspace_id=1` / `instance=4baea3ff12c2ea5c` / `binding=tb-T-1795908800942-1130452c-4baea3ff12c2ea5c` / `capture=wc-4baea3ff12c2ea5c-299522008`
- `target_file`：`tests/test_http_unsupported_error_cutover.py`（单文件；§8.2 已证无第三处需一并申报）
- 状态：`open / queued / current_role=executor / next_action=claim_current_step`；`task_status` 回执 `blocking_reasons=[]`、`prerequisites=[]`（实证 daemon **不强制** `blocked-by:` 文本）
- 状态核对：`check_items` 类型 `str`、`action=implement`（合法 G6 值）、`steps` 非空、`title` 用符号名 `LEASE_ROUTE_CASES` 无行号
- payload 存档：`payloads/t3-desc.txt`、`payloads/t3-steps.json`（**建单原文，按"追加不重写"原则保留原样**；其中验收项 A 的计数有误，正确口径见 **§8.6.1**，不在此回改）

## 8.4 计划缺陷登记（不是实现缺陷）

| ID | 类型 | 内容 | 处置 |
|---|---|---|---|
| **P1** | 计划缺陷（已修） | `ac-map.md` AC-03-3 的证据集只列 `test_http_governance_error_cutover.py` + `test_mcp_compat_identity-lease-small_http_rpc.py`，未成对收录 `tests/test_http_unsupported_error_cutover.py`。这是本次连带失效的**根因**，与 executor 执行无关 | 已在 ac-map AC-03-3 就地修订（R4.1）：证据集补入该文件，并写入新规则「凡改 `_route` params 形状，证据集必须成对收录 governance / unsupported 两个 cutover 文件」 |
| **P2** | open | 新规则只能约束**本 feature 后续**轮次；`T2`（`T-1795907562857-cd8df6dc`）已建的 step `check_items` 是按旧口径写的，不回改。风险已由 §8.2 末尾结论消解（unsupported 孪生件无 collab 用例），故不阻塞 T2 派工 | 无需动作；若 T2 落地后仍有孪生件红，按本轮同一方法补 adjacent 单 |

## 8.5 未决项增补（三态）

| ID | 状态 | 内容 | 阻塞 |
|---|---|---|---|
| O5 | confirmed | 本单只需改 `expect_params` 键集 + 镜像 governance 侧否定断言；`args` 元组不变（`agent_instance_id` 默认空串，`_lease_holder_identity` 空串不并入 → identity 恰 4 键） | — |
| O6 | confirmed | `lease_status`/`lease_list_events` 两条 READ_ONLY 用例不传 identity，实测已绿，本单不改 | — |
| O7 | assumption | 计数口径已订正：文件级基线 53 条（3 failed / 50 passed），修复后按是否新增否定断言为 53 或 56 passed。**验收判据改为「0 failed / 0 error」，不断言条数** —— 见 §8.6.1 | 仅影响验收计数口径，不阻塞动工 |

## 8.6 建单后订正与本 feature 的预防性约定（R4.1-b，2026-11-29 07:5x +0800，依据 HEAD `4b92acf`）

### 8.6.1 验收计数订正（check_items 已不可改，本节为准）

`T-1795908800942-1130452c` step#0 的 `check_items` 验收项 A 原文写「13 passed（当前基线 3 failed / 7 passed）」，**该数字错误**：我把 `::TestToolsP4LeaseRoute` **类级**计数（3 failed / 7 passed）误当作**文件级**计数写进了验收。实测文件级基线：

```
pytest tests/test_http_unsupported_error_cutover.py -q
→ 3 failed, 50 passed in 2.23s        # 文件共 53 条
```

executor 独立复现一致（`3 failed, 50 passed in 2.36s`）。红集合仍是且仅是那 3 条 lease 用例——**无隐藏第 4 条红**。

**订正后的验收口径（本节为权威，与 check_items 冲突时以本节为准）**：

| 项 | 订正后 |
|---|---|
| A | `pytest tests/test_http_unsupported_error_cutover.py -q` → **0 failed**。若按 ⑥ 新增 3 条否定断言，则 **56 passed**；若 executor 选择内联断言（未新增用例），则 **53 passed**。**判据为「0 failed / 0 error」，不断言具体条数** |
| B | 三文件联合（governance + lease_identity + unsupported）→ 0 failed / 0 error（此项原文无误） |
| C | `git diff --stat` 仅 `tests/test_http_unsupported_error_cutover.py`（原文无误） |
| D | 改前/改后失败—通过原文对照（原文无误） |

**为何不能改 check_items**：`grep -rn "task.step_\|task.update\|task.patch\|task.amend" rust_ext/src/daemon/dispatch.rs` → **零命中**；daemon 无更新已建 step 字段的 RPC。重建需先 close/supersede，而本角色禁做（且会留无法关闭的重复开放单）。故采取「订正登记在 task-map + 主理人向 executor 转达以 §8.6.1 为准」——与 T1 的 D1 同一处置口径。

**引用锚点（勿引错文件）**：本单的 known-red 登记在 `evidence/T-1795907559955-209aa40c/handoff-receipt.md` 的「已知红登记（KNOWN-RED REGISTRY）」节（已核实存在，含 3 条精确 node id + 实测 diff 原文 + 文件级复跑命令）。**不要引用 `evidence.md`**——该文件 sha256 `9acc90be…ee9cf4` 已被 report/handoff 三元组绑定，改动会导致 reviewer 复核哈希失配、provenance 被判破坏。executor 把登记写进未参与绑定的 `handoff-receipt.md` 是正确取舍：证据链完整性优先于记录便利性。


### 8.6.2 预防性约定（**本 feature 及后续同类单的强制要求**）

> **约定 C-1（孪生测试文件成对申报）**
> 凡涉及 MCP 工具 `_route` params **形状变更**（增删键、扁平↔嵌套迁移、改名）的建单，
> 其 step 的 `target_file` **必须同时申报** governance 侧与 unsupported 侧孪生测试文件：
> - `tests/test_http_governance_error_cutover.py`
> - `tests/test_http_unsupported_error_cutover.py`
>
> 若某工具只在其中一侧有覆盖，须在建单 `check_items` 中显式写明「另一侧无该工具用例」，
> 不得省略不写（省略与"无覆盖"在形态上无法区分，正是本次漏扫的成因）。

**这条约定不是为了一次偶然**。两次建单（T1、T2）独立犯了同一错：

| 单 | 涉及工具 | step#1 申报的 target_file | 是否含 unsupported 孪生件 | 后果 |
|---|---|---|---|---|
| T1 | `lease_acquire/renew/release` | `tests/test_http_governance_error_cutover.py` + `tests/test_mcp_tools_lease_identity.py` | **否** | unsupported 侧 3 条断言在 `0eabd72` 后必红 → 本 adjacent 单 |
| T2 | `append_evidence` 等 3 个 collab 工具 | `tests/test_http_governance_error_cutover.py` + `tests/test_mcp_collab_identity_wiring.py` | **否** | 本次**无实害**（该文件不含 collab 覆盖，见 §8.6.3），但**同一漏扫模式复发** |

**根因判定**：建单时的验收证据集（ac-map AC-03-3）按「工具家族」而非「测试文件孪生对」组织，孪生关系不在任何工件里登记过 → planner 每次都只想到被点名的那个文件。已在 AC-03-3 就地补规则（R4.1）**并**在此立可执行约定 C-1（R4.1-b）。主理人将把 C-1 提升为主仓通用防线，本文件为其 feature 级出处。

### 8.6.3 T2 对本文件的影响：**零**（独立核实，不依赖 docstring 转述）

主理人问「T2 落地后 `tests/test_http_unsupported_error_cutover.py` 是否完全不受影响」。四条独立证据，均为本轮亲跑，**未采信 executor 的 docstring 转述**：

| # | 核查方式 | 结果 |
|---|---|---|
| 1 | `grep -n -i "collab" tests/test_http_unsupported_error_cutover.py` | **0 命中**（exit 1）。注意：连 docstring 里都不含 "collab" 字样——主理人转述的「docstring 声明只含 dependency_graph/identity/lease」实际是**正向列举**得出的结论，不是文件里写了"不含 collab" |
| 2 | `grep -n "append_evidence\|remediation\|step_resolve\|submit_verdict\|tools_collab"` | **0 命中**（exit 1） |
| 3 | `grep -oE "tools_[a-z_]+" \| sort -u` 全量枚举 | 仅 `tools_dependency_graph` / `tools_identity` / `tools_lease`，外加一个假阳性 `tools_route_via_route_rpc`（是测试方法名 `test_all_tools_route_via_route_rpc` 的子串，**不是模块**） |
| 4 | case 表 `module_name` 字面量逐项计数 | `tools_dependency_graph` ×10、`tools_identity` ×7、`tools_lease` ×3，**无 `tools_collab`**；连同 `_import_tool_module("tools_lease")` 两处字面调用（:405/:425）全部落在 3 个声明模块内 |

**结论：T2 落地后本文件不新增任何红，无需第三单。**（`submit_verdict` 属 `tools_collab`，本文件亦未覆盖——`grep submit_verdict` 0 命中，故即使 T2 动 `submit_verdict` 的相邻代码也无影响。）

**给 T2 派工的提醒**（不改 T2 单，仅登记）：T2 落地后若 `tests/test_mcp_collab_identity_wiring.py` 是新文件，则「孪生对」概念对它暂不适用（无对称件）。**文件冲突判定**：本单（T3）只改 `tests/test_http_unsupported_error_cutover.py`，T2 只改 `tests/test_http_governance_error_cutover.py` + 新 collab 文件 → 两单**无文件重叠，可并行**；无需串行。（原 §1 记录的「T1/T2 串行」理由是同改 governance 文件，对 T3 不成立。）

### 8.6.4 executor 实现的本轮只读复核（2026-11-29，基线 HEAD `4b92acf` → executor 提交 `1883ebc`）

本轮核对工件时发现 `tests/test_http_unsupported_error_cutover.py` 处于 **M 状态**（`git diff --stat` = +48/−4）；随后该改动被 executor 提交为 **`1883ebc`**（`test(mcp): 孪生 cutover 测试 lease 期望改为嵌套 identity 并补扁平键否定断言 (T-1795908800942-1130452c step#0)`）。**非本角色所为**：本轮开工时该文件为 clean，全程未 Edit 该文件、未 commit、未 stage。核对 diff 内容，与 check_items 逐项吻合：

| check_items 要求 | 在途 diff 事实 | 判定 |
|---|---|---|
| ① acquire 改嵌套 identity + 保留 ttl_seconds | 一致（identity 4 键，`role: implementer`） | ✅ |
| ② renew 顶层保留 token + ttl_seconds，identity 三字段空串 | 一致 | ✅ |
| ③ release 不含 ttl_seconds | 一致 | ✅ |
| ④ identity.role 恒为 role 参数 | 一致（三条均 `"role": "implementer"`） | ✅ |
| ⑤ args 元组 / rpc_method / op_class 不变，未删用例 | 一致（args 元组与 rpc/op_class 全未动） | ✅ |
| ⑥ 镜像 governance 侧否定断言，复用本文件 helper | 已新增 `test_lease_write_params_have_no_flat_identity_keys`，复用 `_import_tool_module` / `_route_recorder` / `_register_tools`，无第二套 recorder | ✅ |
| ⑦ READ_ONLY 两条与 fail_closed 逻辑未动 | 一致 | ✅ |
| ⑧ 未改源码/未碰 `snapshot_state.rs` | 提交仅含该 1 个测试文件；`snapshot_state.rs` 全程无改动 | ✅ |

**本轮只读实跑（按 §8.6.1 订正口径）**：

```
pytest tests/test_http_unsupported_error_cutover.py -q      → 56 passed in 2.24s   (A: 0 failed ✅)
pytest <governance> <lease_identity> <unsupported> -q       → 189 passed in 8.60s  (B: 0 failed / 0 error ✅)
```

与 §8.6.1 预判一致（选 ⑥ 新增 3 条 → 53 + 3 = **56**）。此结果为**只读复核**，不构成对 executor 的验收裁决——裁决权归 reviewer。C/D 两项（`git diff --stat` 单文件、改前改后原文对照）属 executor 回传职责，本角色不代做。

**本条订正的历史价值**：§8.6.1 把验收从"13 passed"改为"0 failed 且条数为 53 或 56"是在 executor 提交前完成的，避免了 executor 因目标数字不可能达成而自判失败或按错误数字凑测试。

### 8.6.5 主理人裁决回执（2026-11-29，R4.1-c）

| # | 裁决 | 我的处置 |
|---|---|---|
| D-1 | ⑥ 镜像否定断言**认可必做**，判定为「补齐同形，不是范围扩张」 | 无需动作；`check_items` ⑥ 原文即必做口径，executor `1883ebc` 已实现 |
| D-2 | `action` **保留 `implement`**，不重建 | 无需动作。`implement` 为合法 G6 值；重建需 close 后重建，成本不成比例 |
| D-3 | P1 规则**认可不回滚**，将写进主仓 task-map 作跨 feature 通用防线，来源标注为本次 P1 | 无需动作；规则原文在 §8.6.2 约定 C-1，主仓可直接引用 |

**⚠ 对 D-1 附带表述的一处事实澄清（重要，防止误用）**：主理人在 D-1 末尾写「验收计数按 13 走」。**「13」是我 §8.6.1 已订正的错误数字，不应作为验收依据。** 事实是：

- 文件级基线 = **53 条**（`3 failed / 50 passed`）
- ⑥ 实施后（新增 3 条参数化否定断言）= **56 条，56 passed**
- 实测确认（HEAD `1883ebc`，executor 已提交）：`pytest tests/test_http_unsupported_error_cutover.py` → **56 passed in 2.33s**

「13」的来源是我把**类级** `TestToolsP4LeaseRoute`（3 failed / 7 passed = 10 条）加 3 条新用例得到的，属**基数错用**。D-1 的**结论**（⑥ 必做）不受影响，但**计数必须按 §8.6.1**：判据为「0 failed / 0 error」，实测条数 56。此项已向主理人明确回报。

### 8.6.6 环境观察：daemon 实例一日内多次漂移（非本单阻塞）

| 时点 | pid | git_commit |
|---|---|---|
| 主理人初始派发时 | 22548 | （据主理人转述） |
| 本轮首次 `cw daemon health` | **18820** | `4b92acf9e0…` |
| 本轮末次 `cw daemon health` | **33172** | `unknown` |

三次实例，`git_commit` 由哈希退化为 `unknown`，说明新实例未能解析自身版本。**本角色全程未重启 daemon**（禁区遵守）。主理人判定为「本机 detached daemon 反复被回收/重拉」，与 `T-1795507699058-41d9fcbc`（job object 生命周期）同源，已由主理人累积登记。

**对本 feature 的影响**：无。本单及 T1 的验证全部为**测试层 stub `_route`**，不依赖 daemon 实例；建单通道（`cw task create`）在 pid 18820 与 33172 两个实例下均成功，provenance 取自 daemon 权威字段，无跨实例错配。




