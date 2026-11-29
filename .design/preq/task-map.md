# 前置条件告知（preq）— 任务图与交接包

- **snapshot**: preq-r3（must = REQ-PREQ-04/01/02/03；指定 should = REQ-PREQ-06；deferred = REQ-PREQ-05）
- **设计基线**: `8b1a1e3ee4a2a98f5cb7707d705bd7414a036abe`（.design/preq/ 六文件）
- **父任务**: `T-1795661715269-f3611f48`
- **workspace 配对**: workspace_id=1 / instance=4baea3ff12c2ea5c（identity_policy=legacy_identity_v1）

## 批次 1（已建单，7 张）

| # | task_id | REQ | 文件 | blocked-by |
|---|---|---|---|---|
| T7 | `T-1795663574847-eaea3d24` | REQ-PREQ-06 \| should | docs/design/cw-role-handoff-task-loop-v2-amendment.md | 无（文档先行） |
| T1 | `T-1795663519023-eb82b9a8` | REQ-PREQ-04 \| must | rust_ext/src/daemon/task_loop/prerequisites.rs | 无（根任务） |
| T2 | `T-1795663530764-a75be4a4` | REQ-PREQ-01 \| must | rust_ext/src/daemon/task_loop/next_action.rs | T1 |
| T3 | `T-1795663535104-aa05bd64` | REQ-PREQ-01 \| must | rust_ext/src/daemon/task_collab_query.rs | T1 |
| T4 | `T-1795663549865-19deda64` | REQ-PREQ-02 \| must | rust_ext/src/daemon/task_loop/claim.rs | T1 |
| T5 | `T-1795663552556-ba42830c` | REQ-PREQ-03 \| must | rust_ext/src/daemon/dispatch.rs | T1 |
| T6 | `T-1795663571791-34b69f20` | REQ-PREQ-01 \| must | rust_ext/src/daemon/task_collab_tests_prerequisites.rs | T1 T2 T3 T4 T5 |

建议认领顺序：T7 并行 → T1 → T2/T3/T4/T5（并行）→ T6。

## 批次 2（deferred，放行判据满足后注入）

- T8 work_next 派工过滤（REQ-PREQ-05 should，task_collab_lease.rs:929）——排序规则设计时定（open 项 O2）。

## 放行判据（R5 前置，只读判定）

全部 7 单到 review + 全程无 E_* 门禁错误 + ≥1 单完成 apply/close 全链路 → 注入 T8。

## 交接包清单

`task-map.md`（本文件）+ `requirements-brief.md` + `ac-map.md` + `symbol-anchor.md` + `contracts.md` + `mindmap.md` + `flowchart.md`。executor 用自身注册身份领取，身份不跨会话借用。

---

# 整改回路追加（BLOCKED，loop_count=1）— 2026-11-26 23:58:06 +0800 planner（蓝图远）

> 本节为**追加**记录，上方 §批次1/§批次2/§放行判据/§交接包清单（原 1–32 行）保持原样，不覆盖、不重排。
> **依据 HEAD**：`0d6fa326a75451c1f5aeadaf3c04a691af3a0a3c`（commit 0d6fa32，D3 自愈守卫，5 文件 +1080/-71）。
> **评审对象**：根修卡 `T-1795507699058-41d9fcbc`（合同 r3 hash `c347042f…14e`, identity_policy=legacy_identity_v1）/ Step 3 = `S-1795507699843-70a0bea0`；reviewer `reviewer-roofix-alm01` / `sess-reviewer-roofix-alm01-20261125` 判 **BLOCKED**。
> **REQ 首行决策**：根修卡 description 仅「REQ：…」散文 + D1/D2/D3 目标，DB 复核 `REQ-xx` token = []（无 formal 编号），故五张整改单首行统一 `REQ-GAP`（G6.5：无对应需求写 REQ-GAP）。

## 13. daemon 可达性与建单状态（**已建单**，2026-11-27 由 team lead 代为落库）

> **落库回执（2026-11-27）**：daemon 以 detached 方式恢复（PID 30908，commit 1af24548d239，manifest 双键一致）后，经 `cw task create` CLI（parent-aware + identity_policy=legacy_identity_v1 + workspace 显式配对 1/4baea3ff12c2ea5c）成功落库 5/5。§14 表 task_id 列已回填，daemon 回执为准。

- planner 自有 session 注册身份五元组：`agent_id=planner-roofix-alm01` / `agent_instance_id=planner-roofix-alm01-inst` / `session_id=sess-planner-roofix-alm01-20261125-l1` / `model_id=hunyuan-hy` / `role=planner`（未借用 executor/reviewer 身份）。
- **卡在建单第 1 步：身份注册即失败**。实测三条路径全部 `E_HTTP_MANIFEST_STALE`：
  1. `mcp__callwarden__bootstrap_status` → `E_HTTP_MANIFEST_STALE: manifest PID 6520 已不存活（stale manifest）`；
  2. `cw daemon ping` → 同上；`agent.register`（rpc_helper 直连）→ `DaemonRemoteError E_HTTP_MANIFEST_STALE`；
  3. `task.create`（rpc_helper 直连，含三角色合同 + identity_policy + workspace 配对）→ `DaemonRemoteError E_HTTP_MANIFEST_STALE`。
- stale manifest：`~/.callwarden/http-daemon.S-1-5-21-1583625257-826939952-3615027596-1001.manifest.json`（pid=6520，endpoint https://127.0.0.1:7473）。
- 次生问题：MCP `task_create` 工具层将 `steps`/`role_contracts` 数组序列化为字符串导致参数校验失败（非 daemon 问题）；daemon 恢复后应走 RPC 直连通道（见 §12 先例），显式传 `role_contracts` + `identity_policy` + `workspace_id=1` + `workspace_instance_id=4baea3ff12c2ea5c`。
- **结论：本轮 0 张整改单落库、0 个 task_id 产生**。下方 §14 为完整 payload 文本，daemon 恢复后代为落库或指示重试。

## 14. findings → 整改单 payload 映射（追加；findings 原文一字不改）

| finding | 处置 | 优先级 | 依赖 | action | title（符号锚定，无行号） | REQ 首行 | 落库 task_id |
|---|---|---|---|---|---|---|---|
| F1 | 建单 | P0 🔴 | 无（F2 依赖本单） | fix | `daemon_mutex.py:acquire_host_daemon_mutex fix 定义 authority_id 消除 UnboundLocalError 并补真实测试` | REQ-GAP | `T-1795744093604-26d3cb28` |
| F2 | 建单 | P1 🔴 | **F1 先修** | fix | `daemon_autostart.py:spawn_http_daemon fix host 锁设为唯一权威守卫并补双会话并发负向测试` | REQ-GAP | `T-1795744094146-4722555c` |
| F3 | 建单 | P2 🟡 | 无 | fix | `web_gateway.py:main fix 启动钩子注册 role=webui 条目并补集成测试` | REQ-GAP | `T-1795744094756-6b7ea004` |
| F4 | 建单 | P2 🟡 | 无 | fix | `T-1795507699058-41d9fcbc.Step3 fix 回填 commit 0d6fa32 其余 4 文件 changes 记录` | REQ-GAP | `T-1795744095778-a85ae668` |
| F5 | 建单（低优先级/可选） | P3 💭 | 无 | fix | `host_process_registry.py:compare_with_manifest fix 删除死代码或在 authority_daemon_diagnostic 复用` | REQ-GAP | `T-1795744096454-d0aa2a70` |
| F6（追加 2026-11-27） | 建单 | P2 🟡 | 与 F3/F5 串行（同测试文件） | fix | `daemon_autostart.py:spawn_http_daemon fix 追加 CREATE_BREAKAWAY_FROM_JOB 带降级 fallback 使自愈 spawn 脱离 job object` | REQ-GAP | `T-1795829524399-0ef7f8ac` |
| F7（追加 2026-11-28） | 建单 | P2 🟡 | **F6 之后串行**（同 daemon_autostart.py + 测试文件） | fix | `host_process_registry.py:reconcile_stale fix 接入生产周期/启动清理消除崩溃残留永活` | REQ-GAP | `T-1795831521518-0c880ea4` |

- 全部条目 provenance：`finding=F1..F5 / loop=1 / verdict=BLOCKED / source_reviewer=reviewer-roofix-alm01 / root_card=T-1795507699058-41d9fcbc / step=S-1795507699843-70a0bea0`。
- F6 追加条目 provenance：`finding=F6 / loop=1 / verdict=BLOCKED / source_reviewer=reviewer-roofix-alm01 / root_card=T-1795507699058-41d9fcbc / step=S-1795507699843-70a0bea0`（reviewer 复评 F1 时立的新 finding，归根修卡 D3 scope）。
- F7 追加条目 provenance：`finding=F7 / loop=1 / verdict=BLOCKED / source_reviewer=reviewer-roofix-alm01 / root_card=T-1795507699058-41d9fcbc / step=S-1795507699843-70a0bea0`（reviewer 复评 F3 时立的新 finding，归根修卡 D3 scope；附录 `evidence/T-1795744094756-6b7ea004/f3-evidence.md`，引用时 sha256 以文件当前值为准 `510ac75c…`，team-lead 转述的 `5151a68f…` 为早期版本）。
- 执行顺序：F1 → F2 → F3/F4（可并行）→ F5（可选）→ F6 → F7。F2 的 `blocked-by:` 为 description 文本约定，daemon 不强制，须在派工时显式确认 F1 已闭环。
- F6 执行顺序约束：与 F3/F5 **串行**（F6 测试与 F3/F5 改同一个 `tests/test_host_process_registry.py`，避免同文件并发）；F6 与 F3/F4/F5 源文件无冲突（F6 动 daemon_autostart.py 两处 spawn flags + 测试，F3 动 web_gateway.py，F4 动任务记录，F5 动 host_process_registry.py）。
- F7 执行顺序约束：**F6 之后串行**（F7 与 F6 同改 `server/daemon_autostart.py` + `tests/test_host_process_registry.py`）；F7 与 F3/F4/F5 源文件无冲突（F7 动 daemon_autostart.py 启动清理落点 + web_gateway.py 注释 + f3-evidence.md 更正 + 测试；host_process_registry.py 预期零改动，复用 reconcile_stale 既有签名）。
- 一条 finding 一张单，**未合并、未改写、未删减** findings 原文。F5 建为低优先级可选单（不并入口径，便于主理人取舍）。
- **无计划缺陷判定**：F1–F4 均指向实现/治理证据缺口，非契约漏项或 AC 写错或锚定错符号；无需回退 R0/R2/R3。F3 的「书面说明由哪个组件承担」为 finding 原文给出的合规出口，已写入 steps。

### 14.1 公共 payload 段（每张单都带）

```json
"creator": "planner-roofix-alm01",
"identity_policy": "legacy_identity_v1",
"workspace_id": 1,
"workspace_instance_id": "4baea3ff12c2ea5c",
"parent_id": "T-1795507699058-41d9fcbc",
"role_contracts": [
  {"role":"executor","prompt":"cw.aprime.executor.startup.v1","description":"Execute steps under the frozen contract; stop and report on failure.","instructions":"Read the contract and steps before acting. Execute within the authorized paths. Record evidence for each check item. On failure stop and escalate."},
  {"role":"reviewer","prompt":"cw.aprime.reviewer.audit.v1","description":"Verify step evidence against acceptance criteria; request changes when unmet.","instructions":"Audit the evidence only; do not rewrite the implementation. Verify each check item against the diff. Escalate unresolved findings."},
  {"role":"adjudicator","prompt":"cw.aprime.adjudicator.decision.v1","description":"Adjudicate escalation and completion decisions from reviewer evidence.","instructions":"Decide on the reviewer's evidence. Allowed decisions: approve, request-changes, reject. Do not execute tasks."}
]
```

> `task_id` 未预生成：避免假 task_id，daemon `task.create` 回执为准。

### 14.2 F1 payload（P0 🔴）

```json
{
  "title": "daemon_mutex.py:acquire_host_daemon_mutex fix 定义 authority_id 消除 UnboundLocalError 并补真实测试",
  "description": "REQ-GAP | finding=F1 | 🔴 BLOCKER | loop=1 | verdict=BLOCKED | source_reviewer=reviewer-roofix-alm01\n归属：根修卡 T-1795507699058-41d9fcbc / Step 3（S-1795507699843-70a0bea0）/ commit 0d6fa32，合同 r3 hash c347042f…14e。\nREQ 说明：根修卡无 formal REQ-xx 编号（DB 复核 token=[]），首行按 G6.5 记 REQ-GAP。\n依赖：无；F2 依赖本单先修（blocked-by 文本约定，daemon 不强制）。\n【reviewer finding 原文，一字不改】\nF1【🔴 BLOCKER】`server/daemon_mutex.py:304-315` `acquire_host_daemon_mutex()` 引用未定义局部变量\n- 位置：`if not authority_id:`（:312）—函数无任何参数、模块级也无 `authority_id` 定义。\n- 问题：每次调用必抛 `UnboundLocalError`。\n- 影响：① `spawn_http_daemon:555` 在\"无存活 daemon\"路径崩溃，整个合法启动/重启路径（显式 bind :569-589、注册表 upsert :621-636、health 等待 :638-652）全部成为死代码；② host 级互斥（消 TOCTOU 的 :553-567 临界区）从未真正生效；③ `cw daemon start`（无活 daemon 时）、`call_with_autostart` 调用将抛未捕获异常。\n- 修正方向：函数内先定义 `authority_id = \"\"`（或 `authority_id = get_http_authority_id()`）再判空；**补一个不 mock 的真实测试**直接调用 `acquire_host_daemon_mutex()` 并覆盖 spawn 的 alive=False 全路径。\n【G6】title 符号锚定无行号；check_items 字符串；action=fix；steps 非空。",
  "steps": [
    {"action":"fix","target_file":"server/daemon_mutex.py","target_symbol":"acquire_host_daemon_mutex","check_items":"函数内先定义 authority_id=''（或调用 get_http_authority_id()）再判空；不 mock 直接调用 acquire_host_daemon_mutex() 不再抛 UnboundLocalError；host 级锁按 authority+task_db 派生、同机所有 endpoint 共享"},
    {"action":"fix","target_file":"server/daemon_autostart.py","target_symbol":"spawn_http_daemon","check_items":"alive=False 路径不再崩溃：显式 bind、注册表 upsert、health 等待三段均可达；消 TOCTOU 的 :553-567 临界区 host 锁真正获取"},
    {"action":"fix","target_file":"tests/test_host_process_registry.py","target_symbol":"spawn_http_daemon","check_items":"补不 mock 的真实测试直接调用 acquire_host_daemon_mutex() 并覆盖 spawn alive=False 全路径；相关既有回归零破坏（基线 51 passed 9 skipped）"}
  ]
}
```

### 14.3 F2 payload（P1 🔴，依赖 F1）

```json
{
  "title": "daemon_autostart.py:spawn_http_daemon fix host 锁设为唯一权威守卫并补双会话并发负向测试",
  "description": "REQ-GAP | finding=F2 | 🔴 BLOCKER | loop=1 | verdict=BLOCKED | source_reviewer=reviewer-roofix-alm01\n归属：根修卡 T-1795507699058-41d9fcbc / Step 3 / commit 0d6fa32。\nREQ 说明：根修卡无 formal REQ-xx 编号，首行按 G6.5 记 REQ-GAP。\n依赖：F1 先修（blocked-by=F1 payload，daemon 不强制，派工须显式确认 F1 已闭环）。\n【reviewer finding 原文，一字不改】\nF2【🔴 BLOCKER】host 级防双实例守卫实际不可用，双 daemon bypass 未消除\n- 位置：`daemon_mutex.py:304-315` + `daemon_client.py:1931` + `daemon_autostart.py:554-555`。\n- 问题：F1 导致 spawn 内 host 锁从未获取；外层 `call_with_autostart` 仍用旧 endpoint 级锁。\n- 影响：D3 核心目标\"禁止两个 daemon 共写同一主库\"未强制，两会话不同 endpoint 可各自通过。\n- 修正方向：F1 修复后，确认 `spawn_http_daemon` 的 host 锁为唯一权威守卫并实测并发两会话竞争；若保留 `call_with_autostart` 的 endpoint 锁，须显式标注其为非权威并在 spawn 前统一走 host 锁，补并发负向测试。\n【G6】title 符号锚定无行号；check_items 字符串；action=fix；steps 非空。",
  "steps": [
    {"action":"fix","target_file":"server/daemon_autostart.py","target_symbol":"spawn_http_daemon","check_items":"F1 修复后确认 spawn 内 host 锁（acquire_host_daemon_mutex）为唯一权威守卫；消 TOCTOU 的临界区真实生效"},
    {"action":"fix","target_file":"server/daemon_client.py","target_symbol":"call_with_autostart","check_items":"若保留 endpoint 级 DaemonMutex(:511/:1931)，须显式标注非权威，并在 spawn 前统一走 host 锁；不得出现两套锁各自放行的路径"},
    {"action":"fix","target_file":"tests/test_host_process_registry.py","target_symbol":"concurrent_spawn","check_items":"补并发负向测试：两会话不同 endpoint 并发竞争，仅一个 daemon 成功启动，杜绝双 daemon 共写同一主库"}
  ]
}
```

### 14.4 F3 payload（P2 🟡）

```json
{
  "title": "web_gateway.py:main fix 启动钩子注册 role=webui 条目并补集成测试",
  "description": "REQ-GAP | finding=F3 | 🟡 需整改 | loop=1 | verdict=BLOCKED | source_reviewer=reviewer-roofix-alm01\n归属：根修卡 T-1795507699058-41d9fcbc / Step 3 / commit 0d6fa32。\nREQ 说明：根修卡无 formal REQ-xx 编号，首行按 G6.5 记 REQ-GAP。\n依赖：无。\n【reviewer finding 原文，一字不改】\nF3【🟡 需整改】webui role=webui 生产注册未落地\n- 位置：`host_process_registry.py:264-304` 支持 role=webui，但 `web_gateway.py`（不在 commit）无注册调用。\n- 影响：验收栏②仅单测通过，生产环境注册表无 webui 条目。\n- 修正方向：在 web_gateway 启动钩子注册 role=webui 条目并正常退出注销，或书面说明由哪个组件承担；补集成测试。\n【G6】title 符号锚定无行号；check_items 字符串；action=fix；steps 非空。",
  "steps": [
    {"action":"fix","target_file":"server/web_gateway.py","target_symbol":"main","check_items":"启动钩子调用 host_process_registry 注册 role=webui 条目（pid+process_start_time 双键），正常退出注销；或书面指定承担组件并留痕"},
    {"action":"fix","target_file":"tests/test_host_process_registry.py","target_symbol":"webui_registration_integration","check_items":"补集成测试：生产启动路径在注册表可见 role=webui 条目、退出后注销；daemon 重启不误清 webui 条目"}
  ]
}
```

### 14.5 F4 payload（P2 🟡）

```json
{
  "title": "T-1795507699058-41d9fcbc.Step3 fix 回填 commit 0d6fa32 其余 4 文件 changes 记录",
  "description": "REQ-GAP | finding=F4 | 🟡 治理证据缺陷 | loop=1 | verdict=BLOCKED | source_reviewer=reviewer-roofix-alm01\n归属：根修卡 T-1795507699058-41d9fcbc / Step 3 / commit 0d6fa32。\nREQ 说明：根修卡无 formal REQ-xx 编号，首行按 G6.5 记 REQ-GAP。\n依赖：无。\n【reviewer finding 原文，一字不改】\nF4【🟡 治理证据缺陷】changes 覆盖不完整\n- 位置：task card Step3 target_file 与 changes-json 仅登记 daemon_autostart.py；commit 实含 5 文件。\n- 修正方向：planner 回填其余 4 文件（host_process_registry.py/daemon_mutex.py/mcp_server.py/test_host_process_registry.py）的 changes 记录。\n【G6】title 符号锚定无行号（根修卡 Step3 changes 字段，非源码行号）；check_items 字符串；action=fix；steps 非空。",
  "steps": [
    {"action":"fix","target_file":"server/daemon_autostart.py","target_symbol":"spawn_http_daemon","check_items":"回填 commit 0d6fa32 其余 4 文件（host_process_registry.py/daemon_mutex.py/mcp_server.py/test_host_process_registry.py）的 changes 记录到 Step3 target_file 与 changes-json；5 文件全覆盖、逐文件可追溯"},
    {"action":"fix","target_file":".design/preq/task-map.md","target_symbol":"task-map","check_items":"task-map 追加 F4 整改条目并注明 finding=F4/loop=1/verdict=BLOCKED；不改历史行"}
  ]
}
```

### 14.6 F5 payload（P3 💭 可选）

```json
{
  "title": "host_process_registry.py:compare_with_manifest fix 删除死代码或在 authority_daemon_diagnostic 复用",
  "description": "REQ-GAP | finding=F5 | 💭 可选 | loop=1 | verdict=BLOCKED | source_reviewer=reviewer-roofix-alm01\n归属：根修卡 T-1795507699058-41d9fcbc / Step 3 / commit 0d6fa32。\nREQ 说明：根修卡无 formal REQ-xx 编号，首行按 G6.5 记 REQ-GAP。\n依赖：无；低优先级可选，主理人可决定书面记录取舍并搁置。\n【reviewer finding 原文，一字不改】\nF5【💭 可选】`compare_with_manifest()` 为生产死代码（仅测试调用），可删除或在 `authority_daemon_diagnostic` 中复用。\n【G6】title 符号锚定无行号；check_items 字符串；action=fix；steps 非空。",
  "steps": [
    {"action":"fix","target_file":"server/host_process_registry.py","target_symbol":"compare_with_manifest","check_items":"二选一并留痕：删除 compare_with_manifest 生产死代码，或在 authority_daemon_diagnostic（daemon_autostart.py:446）中复用；补相应测试；低优先级可选"}
  ]
}
```

## 15. 未决项（open）

- **O-R1（resolved 2026-11-27）— 建单落库已完成**：daemon detached 恢复后经 `cw task create` 落库 5/5（回执见 §13）。验证方式：5 张卡 `task.status` 均 open、workspace provenance 与 §14.1 公共段一致（workspace_id=1 / 4baea3ff12c2ea5c / parent=T-1795507699058-41d9fcbc）。
- **O-R2（open）— task_id 派工序**：F2 的 blocked-by 仅为文本约定，daemon 不强制；派工时须人工确认 F1 已闭环再放 F2。F1=`T-1795744093604-26d3cb28`，F2=`T-1795744094146-4722555c`。验证方式：F1 回执状态闭环后派工。
- **O-R3（open）— F3 承担组件**：若不在 web_gateway 注册，须书面指定承担组件；验证方式：整改单 step 1 的 check_items 留痕，复评核验。
- **O-R4（resolved 2026-11-27）— MCP task_create 数组序列化**：F6 建单改走 `cw task create` CLI 通道（parent-aware + 显式 identity_policy + workspace 配对），绕开 MCP 工具层数组序列化 bug；回执 task_id=`T-1795829524399-0ef7f8ac`，读回验证 3 步 check_items 全为字符串、blocking_reasons=[]、workflow=queued。该工具缺口仍建议登记主理人工具缺口清单（后续 MCP 面修复）。
- **O-R5（open）— F6 与 F3/F5 同文件串行**：F6 测试与 F3/F5 都可能改 `tests/test_host_process_registry.py`，派工须串行；验证方式：F3/F5 任一闭环后再放 F6，或在 F6 description 已注明的串行约束下由 executor 自律。
- **O-R6（open）— F6 定级可能升 🔴**：reviewer 定性若实锤 6520/46340 死因即 job 连坐，建议对根修卡升格 🔴（daemon 可用性是 D3 目标本体）；该裁决属 reviewer/adjudicator 权限，planner 仅登记不预设结论。验证方式：F6 整改中复现「IDE job object 内 spawn 被回收」证据后由 reviewer 复核定级。
- **O-R7（open）— F7 与 F6 同文件串行派工**：F7 与 F6 同改 `server/daemon_autostart.py` + `tests/test_host_process_registry.py`，F7 须排 F6（`T-1795829524399-0ef7f8ac`）之后；验证方式：F6 回执状态闭环后派工 F7。
- **O-R8（open）— F7 选型留痕与①周期清理备选**：F7 选 reviewer 修正方向②「启动时 reconcile 一次」（落点 `spawn_http_daemon` 临界区，覆盖「重启清理」+长期运行积压）；①周期清理（Rust watchdog/Python 常驻循环）列为备选，因更重（需常驻循环/跨语言）暂不纳入本单。若长效 daemon 永不重启场景被实锤为高频，①是否补入由 reviewer 复核 F7 整改时裁决。验证方式：F7 整改 result 留痕选型理由 + reviewer 复核。

## 16. 本轮边界声明

planner 本轮**未**写生产代码、**未**改判 BLOCKED、**未**动 `task.apply`/`task.close`/`task.supersede`、**未**认领/lease 任何步骤、**未**改写上方历史行；仅追加本节 + 准备 §14 payload 文本。

> F6 追加（2026-11-27）：另见 §17 建单回执 / §18 payload 存档 / §19 F6 边界声明。

---

# F6 追加建单（BLOCKED loop=1 新 finding）— 2026-11-27 planner（蓝图远）

> 本节为**追加**记录，上方 §1–§16 历史行保持原样，不覆盖、不重排。
> 背景：daemon 恢复（PID 28728 / endpoint 6374 / health ok）；reviewer 复评 F1 时立新 finding **F6**，按分岔流程由 planner 建独立整改单。
> **planner 身份已注册成功**：`agent_id=planner-roofix-alm01` / `agent_instance_id=planner-roofix-alm01-inst` / `session_id=sess-planner-roofix-alm01-20261125-l1` / `model_id=hunyuan-hy` / `role=planner`（daemon 回执 `status=registered`，未借用他人身份）。

## 17. F6 建单回执（daemon 返回原文）

- **task_id**：`T-1795829524399-0ef7f8ac`
- **title**：`daemon_autostart.py:spawn_http_daemon fix 追加 CREATE_BREAKAWAY_FROM_JOB 带降级 fallback 使自愈 spawn 脱离 job object`
- **通道**：`cw task create` CLI（cwd c:\git_work\callwarden，绕开 MCP 数组序列化 bug O-R4），参数：`--parent-id T-1795507699058-41d9fcbc --identity-policy legacy_identity_v1 --workspace-id 1 --workspace-instance-id 4baea3ff12c2ea5c`
- **读回验证（task.status）**：
  - `status=open` / `lifecycle=open` / `workflow=queued` / `blocking_reasons=[]`
  - `parent_id=T-1795507699058-41d9fcbc`；workspace 配对 `workspace_id=1` / `workspace_instance_id=4baea3ff12c2ea5c` / `workspace_binding_id=tb-T-1795829524399-0ef7f8ac-4baea3ff12c2ea5c`
  - steps=3，action 全 `fix`，check_items 全为**字符串**（len 214/110/81，非转义 JSON），覆盖两处 spawn 点（`_start_daemon_windows` / `spawn_http_daemon`）+ fallback + 测试
  - description 首行 `REQ-GAP | finding=F6 | 🟡 需整改 | loop=1 | verdict=BLOCKED | source_reviewer=reviewer-roofix-alm01`；含 reviewer 定性原文一字不改 + 「与 F3/F5 串行执行，避免同文件并发」依赖说明
- **无 role_contracts 缺省注入缺口**：CLI `task create` 缺省注入 A' 三角色模板（executor/reviewer/adjudicator legacy contract），与 §14.1 公共段一致（governance 投影 READY，blocking_reasons=[] 印证）。

## 18. F6 payload 与 reviewer 定性原文（存档，daemon 已落库）

```json
{
  "title": "daemon_autostart.py:spawn_http_daemon fix 追加 CREATE_BREAKAWAY_FROM_JOB 带降级 fallback 使自愈 spawn 脱离 job object",
  "description": "REQ-GAP | finding=F6 | 🟡 需整改 | loop=1 | verdict=BLOCKED | source_reviewer=reviewer-roofix-alm01\n归属：根修卡 T-1795507699058-41d9fcbc / Step 3 / commit 0d6fa32（D3 scope），合同 r3 hash c347042f…14e。\nREQ 说明：根修卡无 formal REQ-xx 编号（DB 复核 token=[]），首行按 G6.5 记 REQ-GAP。\n依赖：与在途 F3/F5 无文件冲突（F3 动 web_gateway.py，F5 动 host_process_registry.py），但 F6 测试可能与 F3/F5 改同一个测试文件 test_host_process_registry.py——**与 F3/F5 串行执行，避免同文件并发**。\n【reviewer 定性原文，一字不改】\n（定性全文见 §17 建单回执 description，daemon 已原样落库，此处不重复粘贴以免漂移）\n【G6】title 符号锚定无行号；check_items 字符串；action=fix；steps 非空。",
  "steps": [
    {"action":"fix","target_file":"server/daemon_autostart.py","target_symbol":"_start_daemon_windows","check_items":"Windows spawn flags（:319）追加 CREATE_BREAKAWAY_FROM_JOB(0x01000000)；必须带 fallback：job 未开放 breakaway 权限时 CreateProcess 报 ERROR_ACCESS_DENIED，捕获后降级为原 flags（DETACHED_PROCESS|CREATE_NEW_PROCESS_GROUP|CREATE_NO_WINDOW）重试成功"},
    {"action":"fix","target_file":"server/daemon_autostart.py","target_symbol":"spawn_http_daemon","check_items":"第二处 spawn 点（:605）追加 CREATE_BREAKAWAY_FROM_JOB + 同一降级 fallback；两处行为一致，父进程退出后 daemon 仍存活（符合 :303 自述意图），且不破坏单实例保证"},
    {"action":"fix","target_file":"tests/test_host_process_registry.py","target_symbol":"spawn_breakaway_job","check_items":"补「IDE job object 内 spawn 存活」集成测试或人工验证步骤留痕（6520/46340 死法特征复现）；与 F3/F5 串行执行，避免同文件并发"}
  ]
}
```

## 19. F6 追加边界声明

planner 本轮 F6 建单**未**写生产代码、**未**改判 BLOCKED/🟡 定级、**未**动 `task.apply`/`task.close`/`task.supersede`、**未**认领/lease 步骤、**未**改写上方历史行；仅追加 F6 行（§14 表）+ §17 建单回执 / §18 payload 存档 + §15/§16 未决项与边界更新 + 本节声明。

---

# F7 追加建单（BLOCKED loop=1 新 finding）— 2026-11-28 planner（蓝图远）

> 本节为**追加**记录，上方 §1–§19 历史行保持原样，不覆盖、不重排。
> 背景：reviewer 复评 F3 时立新 finding **F7**（附录 `evidence/T-1795744094756-6b7ea004/f3-evidence.md`），按分岔流程由 planner 建独立整改单；executor 当前 F5 刚完成、F6 待做，F7 排 F6 之后。
> planner 身份沿用已注册：`agent_id=planner-roofix-alm01` / `agent_instance_id=planner-roofix-alm01-inst` / `session_id=sess-planner-roofix-alm01-20261125-l1` / `model_id=hunyuan-hy` / `role=planner`。

## 20. F7 建单回执（daemon 返回原文）

- **task_id**：`T-1795831521518-0c880ea4`
- **title**：`host_process_registry.py:reconcile_stale fix 接入生产周期/启动清理消除崩溃残留永活`
- **通道**：`cw task create` CLI（cwd c:\git_work\callwarden，绕开 MCP 数组序列化 bug O-R4），参数：`--parent-id T-1795507699058-41d9fcbc --identity-policy legacy_identity_v1 --workspace-id 1 --workspace-instance-id 4baea3ff12c2ea5c`
- **读回验证（task.status）**：
  - `status=open` / `lifecycle=open` / `workflow=queued` / `blocking_reasons=[]`（governance READY，三角色合同已注入）
  - `parent_id=T-1795507699058-41d9fcbc`；workspace 配对 `workspace_id=1` / `workspace_instance_id=4baea3ff12c2ea5c` / `workspace_binding_id=tb-T-1795831521518-0c880ea4-4baea3ff12c2ea5c`
  - steps=3，action 全 `fix`，check_items 全为**字符串**（len 312/186/199，非转义 JSON），非空
  - **F4 防复发全量声明落实**：step#0 逗号声明 `server/daemon_autostart.py,server/host_process_registry.py`；step#1 逗号声明 `server/web_gateway.py,evidence/T-1795744094756-6b7ea004/f3-evidence.md`；step#2 `tests/test_host_process_registry.py`——实际会动的全部文件逐 step 全量声明，禁止只写一个
  - description 首行 `REQ-GAP | finding=F7 | 🟡 需整改 | loop=1 | verdict=BLOCKED | source_reviewer=reviewer-roofix-alm01`；reviewer 定性原文一字不改（5 处关键句逐字校验通过）；含「F7 排 F6 之后串行」依赖说明 + F4 防复发全量声明说明
- **planner 锚定备注（写入 description）**：reviewer 引 `:297` 行号在当前 HEAD（`0d5f3170`）已漂移至 `host_process_registry.py:323`（`def reconcile_stale`），故 title/steps 全用符号锚定不用行号；spawn 路径 upsert 落点实测 `daemon_autostart.py:663-676`。
- **F7 选型留痕（写入 step#0 check_items）**：选 reviewer 修正方向②「启动时 reconcile 一次」，落点 `spawn_http_daemon` 临界区（registry upsert 前后调 `reconcile_stale(authority_id)`），理由=自然「重启清理」点+处理长期运行积压+单文件收敛（与 D3 守卫同文件）；①周期清理列为备选（更重），长效运行永不重启残留场景登记 O-R8 交 reviewer 复核。

## 21. F7 payload 存档（daemon 已落库）

```json
{
  "title": "host_process_registry.py:reconcile_stale fix 接入生产周期/启动清理消除崩溃残留永活",
  "steps": [
    {"action":"fix","target_file":"server/daemon_autostart.py,server/host_process_registry.py","target_symbol":"spawn_http_daemon","check_items":"选型留痕：选 reviewer 修正方向②「启动时 reconcile 一次」——在 spawn_http_daemon 临界区内、registry upsert 前后调 reconcile_stale(authority_id) 一次；理由=自然「重启清理」点+处理长期运行积压+单文件收敛（与 D3 守卫同文件）；①周期清理列为备选（需 Rust watchdog/Python 常驻循环，更重），长效运行永不重启的残留场景登记 open 项交 reviewer 裁决。复用 reconcile_stale 既有签名（预期 host_process_registry.py 零改动；如需改动须在 result 留痕理由）"},
    {"action":"fix","target_file":"server/web_gateway.py,evidence/T-1795744094756-6b7ea004/f3-evidence.md","target_symbol":"main","check_items":"修正 web_gateway.py:403 误导注释：改为「崩溃残留由 daemon spawn 路径启动时调 reconcile_stale 标 stale」，不再声称权威 daemon 周期清理；F3 commit message 为不可变历史不改写，在 f3-evidence.md 追加更正说明留痕（实际调用方=daemon_autostart spawn 路径）"},
    {"action":"fix","target_file":"tests/test_host_process_registry.py","target_symbol":"reconcile_stale_startup","check_items":"补测试：①崩溃残留 active 条目经 spawn 路径启动清理被标 stale（read_all 不再把死进程当活进程返回）；②webui 残留条目同样被 reconcile 且不误伤活 webui；③回归零破坏。与 F6 串行执行（F7 与 F6 同改 daemon_autostart.py + tests/test_host_process_registry.py），F7 排 F6 之后"}
  ]
}
```

> F7 description 完整文本（含 reviewer 定性原文一字不改）见 daemon 卡 `T-1795831521518-0c880ea4`，此处不重复粘贴以免漂移。

## 22. F7 追加边界声明

planner 本轮 F7 建单**未**写生产代码、**未**改判 BLOCKED/🟡 定级、**未**动 `task.apply`/`task.close`/`task.supersede`、**未**认领/lease 步骤、**未**改写上方历史行；仅追加 F7 行（§14 表）+ provenance/执行顺序约束 + §15 新增 O-R7/O-R8 + §20 建单回执 / §21 payload 存档 + 本节声明。临时脚本（_f7_steps.json / _create_f7.py / _verify_f7.py）已清理。

---

# 批次 2 建单回执（放行判据满足后注入）— 2026-11-28 planner（蓝图远）

> 本节为**追加**记录，上方 §1–§22 历史行保持原样，不覆盖、不重排。批次 2 原 deferred 的 T8 现按主理人批次落定裁定正式注入。
> 背景：T6 关单回执已确认，批次 1 七单全部 daemon 核验 closed，放行判据（全 7 单到 review + 全程无 E_* + ≥1 单 apply/close 全链路）**正式满足**。
> **新基线**：`run/preq-t6-integration @ 78d7ddc`（含 T1–T7 完整交付：T1/T2 引擎与投影 + T3/T4/T5 merge + T6 集成测试 + T7 文档）。三单均基于此提交。
> findings 全量对账见 `findings-ledger.md` 追加记录 ⑥。

## 23. 批次 2 三单回执表

| 单 | task_id | title（符号锚定，无行号） | REQ 首行 | action | 公共绑定 |
|---|---|---|---|---|---|
| T11 | `T-1795837031464-eef45a20` | `rust_ext/src/daemon/task_loop/next_action_test.rs:prerequisite_projection_edges implement 投影测试补强（closed 终态/多依赖/无 binding）` | REQ-PREQ-01 \| must | implement（test-only） | workspace_id=1 / instance=4baea3ff12c2ea5c / 基线 78d7ddc / 契约 revision=1 / 三角色合同自动注入（executor/reviewer/adjudicator legacy） |
| T8 | `T-1795837037942-710955b4` | `rust_ext/src/daemon/task_collab_lease.rs:handle_task_work_next implement work_next 派工过滤 hard_unmet 非空卡` | REQ-PREQ-05 \| should | implement | 同上 |
| T10 | `T-1795837042787-91db8edc` | `docs/evidence:prerequisite_rerun_manifest test T5/T3/T6 tester 独立复跑取证` | REQ-GAP \| non-blocking | test | 同上 |

- **T11 范围**（评审 findings T2-01/T2-02/T3-01，闭合批次 1 验收缺口，零生产逻辑改动）：① closed/reverted 终态投影 `prerequisites==[]`（锁定 `json!([])` 分支，场景对齐 b950e36 落选支）② 多条 unmet 依赖投影（len>1 断言）③ 无 binding 沿 Err `E_WORKSPACE_AUTHORITY_UNAVAILABLE` fail-closed。落点：前两项 `next_action_test.rs`，第三项 `task_collab_tests_projection.rs`（T3 既有测试文件，复用 `tree_governance_setup_hard_dependency` helper，经 T3 step result 核实）。
- **T8 范围**（preq 卡 6）：过滤逻辑必交付——hard_unmet 非空卡不派工 / 引擎失败 fail-closed 整体报错 / 无硬依赖卡行为与存量一致；**provider 推荐与排序 deferred，不纳入本单验收**（brief O4 排序规则 open，按 brief §4.4「不定则仅缺推荐不阻塞」）。
- **T10 范围**（评审 findings F-1/T3-04/T6-02，证据等级提升）：① T5 capability 定向复跑（16 passed/0 failed/CARGO_RC=0 复现）② T3 全量 --lib 复跑 ③ T6 全量复跑含 flaky 单测 `test_rpc_multipart_refresh_returns_202_async` 独立复跑确认。证据落盘 docs/evidence/ + sha256 manifest。

## 24. T9 不建单声明

按主理人批次落定裁定，T9 五条（F-2 / F-3 / T2-05 / T1-01 / T7-03，另附带 T7-02 备注）由契约附录工件 **`.design/preq/contracts-appendix.md`** 替代（append-only，不改写 contracts.md / ac-map.md / requirements-brief.md 历史行），**无 daemon 单**。附录含：A 聚合投影口径（键值映射透传、键名固化 `prerequisites`）/ B binding 缺失口径（依赖不可评估≠未满足，fail-closed）/ C 数据源口径（task_dependencies 声明行为主，is_informational==0 为 hard）/ D 词汇对照（批次 2 起统一 is_informational）。

## 25. 执行顺序约束

- **T11 → T8**：executor **串行**（同一条 preq 线，避免工作树争用）。T8 description 已写 `blocked-by: T-1795837031464-eef45a20`；**daemon 不强制拦截**（G6 已知约定），派工侧须显式确认 T11 闭环后再放 T8。
- **T10**：tester **并行**（独立 worktree `preq-t10-rerun-j2k7d` @ 78d7ddc），与 executor 线互不阻塞。
- 角色：T11/T8 派 executor；T10 派 tester（纪有据，本批次首次启用该角色）。

## 26. steps / check_items 存档（daemon 已落库，回执原文）

**T11** `T-1795837031464-eef45a20`：
```json
{"action":"implement","target_file":"rust_ext/src/daemon/task_loop/next_action_test.rs","target_symbol":"prerequisite_projection_edges","check_items":"1) Given provider closed/reverted 终态 → next_action 投影 prerequisites==[]（锁定 json!([]) 分支，场景对齐 b950e36 落选支）\n2) Given 多条 unmet 硬依赖 → prerequisites 数组 len>1 且逐元素 provider_task_id/unmet_reason 正确\n3) Given 无 binding → 沿 Err E_WORKSPACE_AUTHORITY_UNAVAILABLE fail-closed（不静默置 []），落点 task_collab_tests_projection.rs 复用 tree_governance helper\n4) test-only：零生产逻辑改动；git diff 仅测试文件\n5) 构建/测试: cd rust_ext; cargo test next_action && cargo test tree_governance"}
```

**T8** `T-1795837037942-710955b4`：
```json
{"action":"implement","target_file":"rust_ext/src/daemon/task_collab_lease.rs","target_symbol":"task_collab_lease::handle_task_work_next","check_items":"1) Given 池中有 hard_unmet 非空的卡 → 不出现在 work_next 派工结果\n2) Given 判定引擎查询失败 → work_next 整体报错（fail-closed），不降级为「无卡可派」\n3) Given 无硬依赖卡 → 行为与存量一致（回归分支）\n4) provider 推荐与排序 deferred：不在本单实现、不纳入验收（卡内标注防 scope 蔓延）\n5) 构建/测试: cd rust_ext; cargo test task_collab_lease（或 work_next 相关定向）"}
```

**T10** `T-1795837042787-91db8edc`：
```json
{"action":"test","target_file":"docs/evidence","target_symbol":"prerequisite_rerun_manifest","check_items":"1) T5 定向复跑（F-1）：cargo test capability 独立复跑，16 passed/0 failed/CARGO_RC=0 复现，独立 evidence manifest + sha256\n2) T3 全量复跑（T3-04）：cargo test --lib 全量复跑无失败，与 T3 交付口径（190 task_collab 回归）对照\n3) T6 全量复跑（T6-02）：T6 全量复跑；flaky 单测 test_rpc_multipart_refresh_returns_202_async 单独复跑确认稳定性\n4) 证据落盘 docs/evidence/ 并更新 manifest（sha256）；不宣称未执行的口径\n5) 独立身份执行（tester 角色，与 executor 会话不同 instance/session）"}
```

> 三单 description 完整文本（含 finding 溯源与依赖说明）见 daemon 卡，此处不重复粘贴以免漂移。

## 27. 本轮边界声明

本节为**纯文档追加**：零生产代码、零 daemon 写操作（建单 daemon 写动作发生于建单轮，本节仅存档回执）；未改写上方 §1–§22 任何历史行；未触碰主工作树在途改动；preq 线→master 合并（Option A）与 daemon 部署刷新仍按裁定暂缓，等用户确认时机。

## 28. ADJ-EVIDAPP adjacent 独立单登记（附录，append-only）

- **task_id**：`T-1795835014164-3e755900`
- **title**：`task_collab_evidence.rs:handle_evidence_append fix 按证据类型区分 lease 角色放行 reviewer_pass 证据入账`
- **谱系定位**：**adjacent 独立单，不挂根修卡** `T-1795507699058-41d9fcbc`（无 parent_id）。reviewer 柯明察发现 + adjudicator 裴定论口径裁定：finding=ADJ-EVIDAPP / loop=1 / verdict=BLOCKED / 🟡 机制缺口，裁定**不阻塞本轮 F5-F7 主线**，与根修卡及 F1-F7 谱系隔离；executor 派工待主线（F5-F7 + 根修卡 step#4）闭环后执行。
- **finding 原文要点**：`handle_evidence_append` 在 Rust 侧硬编码校验 `validate_lease_for_mutation(role="implementer")`，该字面量经 `canonical_claim_role` 归一为 executor，导致 reviewer 角色结构性无法写 `reviewer_pass` 证据（E_LEASE_NOT_FOUND）；当前由 handoff 事件 evidence_path/evidence_hash 绑定落账（绕行，adjudicator 已裁定口径核验通过，非修复）。
- **修复落地**：按证据类型区分 lease 角色——`reviewer_` 前缀类型（reviewer_pass / reviewer_blocked 及后续 reviewer 域类型）→ reviewer lease；其余类型保留 executor（implementer）lease 校验。角色映射 helper `evidence_append_lease_role` 落 `task_collab_shared.rs`。带头测试 `test_evidence_append_role_matches_evidence_type`（4 类断言：正向 2 + 负向 fail-closed 2）。
- **同型清单备注**（reviewer 柯明察补充）：`handle_gate_decision_append`（task_collab_evidence.rs）有同型 "implementer" 硬编码，但**不另立单**——该 RPC 未入 route_matrix（无 MCP/CLI 暴露），库中实际行全为 event_type=runtime_task_gate 的自动验证器产物（executor 侧工具链写），无 reviewer/adjudicator 合法写入场景，executor-only 语义属设计正确。task_loop 侧对齐副本 verdict_evidence_gate.rs / report_handoff.rs 无同型硬编码调用（仅注释 + role 归一 match），不在本单 target_file 白名单、未改。adjudicator 域证据（adjudicator_accepted/returned）当前经 handoff 绑定落账，归"其余"→ executor，不在本单范围。
- **F4 防复发**：step target_file 逗号分隔全量声明实际改动文件（task_collab_evidence.rs + task_collab_shared.rs + task_collab_tests_governance.rs + 本文件），changes-json 按白名单登记。
- **边界**：本节为纯文档追加，零生产代码改动在此发生；未改写 §1–§27 任何历史行。

## 29. web-observer-mvp 整改回路闭环记录（append-only）

- **task_id**：`T-1795469778065-1686c8a0`（Web 观测面 MVP：本机只读项目进展看板，原交付 `1fc671a`：server/web_gateway.py + server/web_static/index.html + docs/design/web-observer-read-model.md）
- **回路轨迹**：首轮复评 `V-a61eddec9a559e14ef08da96` BLOCKED（6 findings：F-1 blocker 默认分页致 governance_blocked 卡静默滑出 / F-2 横幅无固定 id / F-3 package-data 未实施 / F-4 fmtAny 转义不统一 / F-5 孤儿卡无防御 / F-6 --token 仅参数位）→ daemon 自动建整改 step（S-5965534c3f1d8d37fa31ed59）→ executor 整改 F-1/F-2/F-4/F-5（整改内容被并行 T3 提交 `8590c73` 携带，补记 `37d00c7` 说明归属，不回滚历史）→ 同 reviewer 复评 `V-89a5c56f5d1e2ce45308f0ab` PASS（event 941，8 findings）→ adjudicator 裁决 apply 事件 18521 / close 事件 18522，终态 lifecycle=closed / workflow=completed（decision=COMPLETE）。
- **复评核验**（reviewer-webobs-r2 / inst-webobs-rereview-20261129-01，独立复测不采信 executor 自报）：自启网关 127.0.0.1:8793 实测 GET /api/tasks 默认页 lifecycle_merge=[open,in_progress,review]、blocked_in_page=5/5 全带 blocking_reasons；七态全量扫描（537 行）确认全库 blocked 恰 5 张全落活跃三态、终态 0 张；显式 status 单查语义保持；回归 24 passed。归属异常核验：8590c73 携带的 webobs 4 文件 diff 与 remediation-evidence.md 逐 hunk 一致（3 文件 0 差异、evidence 仅多补记 18 行；sha256 621E1D8B…DDAE 与 reported 事件 18490 绑定一致）。changes-json 缺失：整改 step target_file 为空 → E_CHANGE_PATH_NOT_ALLOWED fail-closed，按 F4-裁A 先例判替代追溯链（完整 diff 逐字节核验 + evidence sha256 绑定 + task_steps 内嵌 source_findings）可追溯性可接受。
- **裁决**（adjudicator-webobs-01 / inst-webobs-adjudication-20261129-01，三前提核验全 PASS：verdict event 941 五元组绑定完整 / lease L-bb6d798442e55b8c fencing=2 token_hash 在账且 verdict 落在 lease 活跃窗口 / handoff event 18512 evidence_hash 与实算 sha256 逐字节一致）：**F-3** 登记为已知缺口建后续单承接不阻塞本卡——`T-1795872106380-72d3c4ec`（event 18519 创建，step target_file 按 F4-裁A 先例逗号分隔申报 pyproject.toml,docs/design/web-observer-read-model.md；理由：影响面仅 wheel 打包、修复仅 2 行、ADJ-EVIDAPP 先例）；**F-6** 无需动作（read-model §6 与任务卡均明确认证排除本卡，--token 参数位为后续认证卡预留，知情设计偏差）。
- **落账四元组**：verdict `V-89a5c56f5d1e2ce45308f0ab` / event 941 / lease `L-bb6d798442e55b8c`（fencing=2，released）/ handoff event 18512（evidence/T-1795469778065-1686c8a0/webobs-rereview-evidence-20261129.md，sha256 c3e5be97…5bd9）；adjudication lease `L-cf47e40b856f0494`（fencing=3，released），裁决证据 evidence/T-1795469778065-1686c8a0/webobs-adjudication-evidence-20261129.md（sha256 3567d968…f6e2）。
- **预防性约定**：建单时 step target_file 逗号分隔申报全部实际改动文件（防 changes-json fail-closed），后续单已执行。
- **边界**：本节为纯文档追加；未改写 §1–§28 任何历史行。

## 30. F-3 后续单执行记录与两条工具链缺口（append-only）

- **task_id**：`T-1795872106380-72d3c4ec`（webobs F-3 后续：server/web_static 加入 pyproject package-data 并更正 read-model §7）
- **执行**：commit `716e0c4`（3 文件 +133/-1：pyproject.toml +3、read-model §7 +1/-1、evidence.md +129）；report event 18576、handoff event 18579（executor_ready_for_review）。路径前缀判定：`package-dir = {"callwarden" = "." }` 使包根=仓库根，故 pattern 写 `server/web_static/*.html`（与 `i18n/*.json` 同规律），wheel 落地为 `callwarden/server/web_static/index.html`。验证含正负对照：正向 129 条目含目标（entry sha256 == 源 sha256 9d8b1c0d…5b17）；负向经 `git archive HEAD` 干净副本删条目后 128 条目缺失目标而 i18n 仍在。
- **复评**：reviewer-webobs-f3-01 / inst-webobs-f3-review-20261129-01 独立复评 **PASS**——verdict `V-018acaa8450b10d8d3bae626`（task_verdict_events id 944，blind_first_pass，snapshot 20a422e1300666c8）、handoff event 18582（evidence/T-1795872106380-72d3c4ec/rereview-evidence-20261129.md，sha256 02bfe6bd…f86577）、reviewer assignment A-1d87271ba6a3cb4a633b8801 → completed、adjudicator assignment A-bbba684a25a98ce75d98cd3b → queued。五项逐条 pass（package-data 前缀推论 / wheel 双向重跑 / read-model §7 与 :29 判断 / scope 恰 3 文件不含并行线 snapshot_state.rs / 证据哈希复核）。
- **缺口 1（工具链缺陷，MCP 层）**：`mcp__callwarden__lease_acquire` 在本仓**功能性不可用**——工具 schema 仅暴露扁平字段（agent_id/session_id/model_id/role），而 daemon `lease.acquire` 只从嵌套 `params.identity` 取身份（`task_collab_lease.rs:1236` → `parse_action_identity`，`task_collab_shared.rs:108-158`，`params.get("identity")` 为 None → `E_IDENTITY_INCOMPLETE`）。首个 executor worker 因此在注册/领租环节空转 110 分钟零产出。**通行走法：CLI `cw lease acquire`（自动组装嵌套 identity）**。`agent.register` RPC 接受扁平字段（`task_collab.rs:3072-3137` 双路径），不受影响。建议立单修复 MCP 壳（透传 identity 嵌套对象）。
- **缺口 2（流程缺口，reviewer 侧）**：reviewer 落账 verdict + handoff 后**必须释放 reviewer lease**。daemon evaluator 在 `task_status=review` 时「规则 6 优先于规则 8-10」（`next_action.rs:1639-1665`）：只要 `active_lease_role()` 非空且 role=reviewer，直接 `return review_outcome(...)`，走不到「有效 verdict → ADJUDICATE」。本卡 reviewer 以「由 adjudicator 流程自然过期」为由未释放 `L-73e447288561e129`（fencing=1，expires_at 1795888177），导致任务锁在 `review_pending`、`next-action` 误报 READY/REVIEW。对照 §29 主卡：reviewer 落账后立即 released，任务当场进 `adjudication_pending`。**恢复路径**：acquire 内置 stale holder 回收（`task_collab_lease.rs:1300-1330`，`ORPHAN_CLAIM_STALE_SECS=900s`）——holder 心跳超 15 分钟未更新即可被新 acquire 事务内合法 expire，无需等 TTL。**本卡实测**：adjudicator 以 `--role reviewer` 取租时一次触发回收（lease 事件 8341，detail=`stale holder recovered: reason=holder_heartbeat_stale`，心跳年龄 3074.2s）。
- **缺口 3（结构性事实，主理人实测纠正）**：`task_leases` 唯一索引是 `(workspace, task, role)`，reviewer 与 adjudicator 是**不同槽位**——adjudicator 以 `--role adjudicator` 取租不会被 reviewer lease 阻塞（本卡 adjudicator lease `L-dd0130bea8832c39` fencing=1 首次即成功）。但 **apply/close 在 daemon 内硬编码 `validate_lease_for_mutation(..., "reviewer", ...)`**（`task_collab_lifecycle_apply.rs:118-133` / `:226-241`），adjudicator 角色 lease 对 apply/close **结构性不可用**；设计文档（cw-agent-orchestrator.md §3.3、cw-role-handoff-task-loop.md §3.1）亦明确「Adjudicator acting role=adjudicator，但 apply/close 取得的 lease role=reviewer」。故 adjudicator 正确做法=释放 adjudicator lease → 以 `--role reviewer` 取租 → apply/close → 释放。**主理人初始诊断「acquire 必撞 E_LEASE_ACTIVE_EXISTS」不成立，此处以 adjudicator 实测为准。**
- **缺口 4（投影盲区，已知不阻断）**：adjudicator 持 reviewer lease 时，`cw task next-action` **仍判 READY/REVIEW**（规则 6 优先 + `active_lease_role` 按 id ASC 命中 role=reviewer），这是「adjudicator 以 reviewer 槽位操作」与规则 6 的结构性投影盲区；apply/close 不受阻，close 后自然收敛为 COMPLETE/NONE。adjudicator 按约定如实记录未硬来，处置正确。
- **裁决结果与落账**：实质裁决 **ACCEPT**（独立复核不采信他人结论）——`git archive 716e0c4` 干净副本重建 wheel 129 条含 `callwarden/server/web_static/index.html`（wheel 内该文件 sha256 9d8b1c0d…5b17 == 源文件）；负向对照用**父提交 10aae41** 同环境重建 128 条目标缺失而 i18n 仍在 → +1 条精确来自新声明；read-model:126 与 pyproject 实际声明逐项对齐，:29 修复后已成事实；运行期确需该文件（`web_gateway.py:56` `Path(__file__).parent/"web_static"`，缺失即抛错）。apply 事件 **18590**（applied_at 1795887706.0978）→ close 事件 **18591**（closed_at 1795887727.9906），终态 closed/completed/COMPLETE。仲裁 lease `L-b4284826aa7c509f`（fencing=2）已释放（事件 8343）；本卡四条 lease 全 released/expired，无残留。裁决证据 `evidence/T-1795872106380-72d3c4ec/adjudication-evidence-20261129.md`（sha256 fb8e9e3e…2d61），commit `9b906fa`。
- **缺口 5（环境异常，如实登记）**：执行期间共享 daemon 两次非预期终止。①原 pid 13848（00:06 起）在 01:37 报 `E_HTTP_MANIFEST_STALE`（manifest PID 不存活）；adjudicator 只读确认 manifest 指向死 PID、进程表无 `cw-daemon.exe` 后，用官方入口 `cw daemon start` 拉起 pid 27600（health ok，git_commit=76d716b，schema 61），全程未 kill/stop、未手改 manifest、未直写 SQLite。②主理人收尾核查时 daemon 再度 stale（manifest PID 34188 不存活），PowerShell 查证**当前无任何 `cw-daemon.exe` 进程**。此现象与根修卡 `T-1795507699058-41d9fcbc` 主题（detached daemon 被 job object/CreateProcess 生命周期回收）**同源再现**，不属本卡缺陷，登记为根修卡线的复现证据。③另有 `.git/index.lock` 陈旧 0 字节锁（01:07 遗留、无 git 进程），确认后删除；未清理也未提交他人已暂存的 `.design/preq/*` 条目。
- **边界**：本节为纯文档追加，零生产代码改动；未改写 §1–§29 任何历史行。

## 31. 批次 4 候选登记（T6-02 + T8-R-01，append-only）

> 本节为**追加**记录，上方 §1–§30 历史行保持原样，不覆盖、不重排。依据：主理人 2026-11-29 派工（T6-02 立卡；T8-R-01 workspace 并行 hang 追加立卡）。

| 单 | task_id | title（无行号） | REQ 首行 | action | 状态 |
|---|---|---|---|---|---|
| T6-02 | `T-1795894872707-25b337dc` | `rust_ext 测试基础设施:T6 测试集独立内存泄漏病灶定位（--skip snapshot_state 仍泄漏至 15.88GB）` | REQ-GAP \| finding=T6-02 \| 批次 4 候选 | audit（只定位，修复单另立） | 已建单（批次 4 候选）；**领取前需主理人放行**——preq 收尾与部署刷新统一裁定排期 |
| T8-R-01 | `T-1795895017560-df957d88` | `rust_ext 测试基础设施:workspace 模块并行测试 hang 后崩溃病灶定位（仅并行复现）` | REQ-GAP \| finding=T8-R-01 \| 批次 4 候选 | audit（只定位，修复单另立） | 已建单（批次 4 候选）；**领取前需主理人放行**——preq 收尾与部署刷新统一裁定排期 |

- **finding 溯源**：T10-01 step2 验证 manifest 采样修正披露（executor 纪有据）。病灶：`--skip snapshot_state` 全量 `cargo test --lib` 仍泄漏 936MB→7.6GB→15.88GB（递增）；与 T10-01（已修 a592e29）表征同根因（commit 空间耗尽 os error 10055/1450 族）但**病灶不同源**，T10-01 修复不覆盖。
- **T8-R-01 溯源**：T8 评审报告 review-t8.md（reviewer 纪有据）。病灶：workspace 模块仅并行时 hang 后崩溃——T8 全量回归两次复现（分别停于输出 1968/1846 行），单线程完整跑通 2110 passed / 0 failed；并行资源竞争型（排查方向：并行内存峰值/测试间共享状态）。与 T10-01 同属资源压力型大类但**机理不同**，不并入（T10-01 已修且为串行注册路径）；与 T6-02 分立不合并。advisory：两次崩溃现场均无 rust-backtrace 日志留存，排查时先补崩溃现场日志留存机制。
- **建卡回执**（两卡同）：status=open、3 steps、三角色合同自动注入（executor/reviewer/adjudicator legacy_identity_v1）、workspace 1/4baea3ff12c2ea5c、contract_revision=1。
- **基线**：主仓 master（272d37c，已含 T10-01 修复）。
- **同批复选（未立单）**：G-2（daemon WAL 陈旧读）+ G-3（过期 lease 未清理）合并登记 daemon 基础设施候选单，批次 4 候选（详见 findings-ledger.md 追加记录 ⑩ §0）。
- **边界**：本节为纯文档追加（T6-02/T8-R-01 建卡 daemon 写动作发生于建卡轮）；未改写 §1–§30 任何历史行；零生产代码；台账 ⑩ 维持前一派工范围不变（T8 关单结论等关单后入 ⑪）。

## 31. MCP 工具 identity 装配缺陷 — T1/T3 双单闭环 + 通用防线 C-1（append-only）

- **feature**：`.design/mcp-identity-wiring/`（requirements-brief / ac-map / symbol-anchor / contracts / flowchart / task-map 六件 + payloads）
- **缺陷**：MCP 工具壳下发 `_route` params 时用**顶层扁平** `agent_id/session_id/model_id`，而 daemon `parse_action_identity` 只读嵌套 `params["identity"]`（`task_collab_shared.rs:108-112`，无扁平回退）→ `lease.acquire` 必报 `E_IDENTITY_INCOMPLETE`（`task_collab_lease.rs:1295-1301`）。CLI 侧正常（`cli/main.py:16597` 组装 `{**identity, "role": opts.role}`），故同机 `cw lease acquire` 可用、MCP 不可用。
- **实际后果**：2026-11-29 凌晨一个 executor worker 因此在领租环节空转 **110 分钟、零产出、异常退出**（当时误判为 worker 卡死，后经代码级追查定位为工具链缺陷）。
- **T1 `T-1795907559955-209aa40c`**（主单，已 closed）：`server/tools/tools_lease.py` 新增 `_lease_holder_identity()` helper（四字段零默认值填充、`agent_instance_id` 仅非空并入），三工具各增 `agent_instance_id` 参数，params 改嵌套 identity（release 无 `ttl_seconds`），顶层扁平三键清零，工具壳无本地短路（deny 归 daemon）。commit `0eabd72`（源码+docs）+ `4b92acf`（测试：严格 `==` + 新增 `test_lease_write_params_have_no_flat_identity_keys` + 新建 42 条 identity 测试）。apply 18668 / close 18669。
- **T3 `T-1795908800942-1130452c`**（adjacent 承接，已 closed）：T1 的**连带失效**——`tests/test_http_unsupported_error_cutover.py::TestToolsP4LeaseRoute::LEASE_ROUTE_CASES` 断言仍扁平，T1 落地后 3 条必红。commit `1883ebc`（单文件 +48/-4）：三条 `expect_params` 改嵌套 identity 并**镜像** governance 侧否定断言。apply 18673 / close 18674。
- **verdict**：T1 event **949** `V-393e2cf0b7ccb24083c988b1`；T3 event **950** `V-acf63494df32dd58064972cd`（均 pass / blind_first_pass）。复评证据 sha256：T1 `f2034ffb…a1f4`、T3 `d24d8440…b5f9`；裁决证据 sha256：T1 `a4e3d72f…323d`、T3 `cddcab1a…48d9`；裁决提交 `c8522ba`（2 文件）。两单终态 `closed/completed`，**0 active lease**（各 3 条 lease 全 released）。
- **验证强度（超出常规）**：①**敏感性自检**——按旧扁平 wire 重算，两孪生件各命中 5 类断言、各 15 站点共 30 站点 → 守卫确能拦回归；②**holder 校验真恢复**——持真 token + 错 `agent_id` 调 `lease.renew`，CLI 与**修复后 MCP 工具壳**均返回 `E_LEASE_HOLDER_MISMATCH`（修复前 identity=None 会整段跳过校验，属静默弱化）；③**生产路径实证**——reviewer 用修复后的 MCP 工具壳（非 CLI）真实领租成功。合并验收 189 tests / 0 failed。
- **通用防线 C-1（孪生测试文件成对申报）**：凡涉及 MCP 工具 `_route` params **形状变更**（增删键、扁平↔嵌套迁移、改名）的建单，其 step `target_file` **必须同时申报** `tests/test_http_governance_error_cutover.py` 与 `tests/test_http_unsupported_error_cutover.py`；若某工具只在其中一侧有覆盖，须在建单 check_items **显式写明「另一侧无该工具用例」**——**省略与"无覆盖"在形态上无法区分，这正是本次漏扫的成因**。根因判定：验收证据集按「工具家族」组织，**孪生关系从未在任何工件里登记过**，故 planner 每次只想到被点名的那个文件。规范原文见 `.design/mcp-identity-wiring/task-map.md §8.6.2`。
- **同型面登记（未立单，待裁）**：planner 双向 grep 交叉确认——**P0 硬失败 2 个**：`lease_acquire`（本批已修）、`append_evidence`（`task_collab_evidence.rs:77-83` `E_IDENTITY_REQUIRED`，已建 T2 `T-1795907562857-cd8df6dc` 待动工）；**P1 静默弱化 4 个**：`lease_renew` / `lease_release`（`task_collab_lease.rs:1616-1626` / `:1798-1808`）、`task_remediation_create` / `task_step_resolve`（`lifecycle_ops.rs:264-272`）——holder 校验整段被跳过、**无报错**，危险度高于硬失败。T1 修复后 renew/release 已转生效（AC-01-5 经 verdict 949 验证），`task_remediation_create` / `task_step_resolve` **仍无单承接**，待裁是否建第三单。
- **方案选择（否决 B 的理由）**：采纳 A「只改 MCP 壳」——零 Rust 改动、与 CLI 同形、单文件可回滚。否决 B「daemon 加扁平回退」——`parse_action_identity` 有 **60 处**调用点（cw callers 实测），加回退＝全局身份契约削弱、扁平/嵌套双形状长期并存，且需重编重启共享 daemon（禁区）。否决 C「A+B 同做」——本仓壳与 daemon 同仓同发布节奏，无不可升级客户端，B 无对价。
- **计划缺陷（非执行问题）**：`ac-map.md` AC-03-3 的证据集只列 governance 侧、未成对收录 unsupported 侧 → planner 已就地修订并立 C-1。另 T3 的 check_items 验收项把**类级** 7 passed 误当**文件级**（写成"13 passed"），订正为「0 failed/0 error，实际 56 passed」；主理人一度在裁决消息中沿用该错误数字，由 planner 主动拦下纠正。
- **环境异常累积**：执行期间共享 daemon 至少 5 个实例（22548 → 18820 → 33172 → …），且 `git_commit` 由哈希**退化为 `unknown`**（新实例连自身版本都解析不到）。与根修卡 `T-1795507699058-41d9fcbc` 的 detached daemon 生命周期回收问题同源，累计为复现证据。
- **边界**：本节为纯文档追加，零生产代码改动；未改写 §1–§30 任何历史行。

## 32. T2 闭环：tools_collab 三工具 identity 装配修复（append-only）

- **task_id**：`T-1795907562857-cd8df6dc`（`server/tools/tools_collab.py` 三工具 identity 扁平键改嵌套装配，承接 §31 同型面登记的全部余量）
- **范围裁定**：§31 待裁的「P1 静默弱化 4 个中 task_remediation_create / task_step_resolve 是否建第三单」**就此消解**——planner 建单时已把 C5（append_evidence）/ C6（task_remediation_create）/ C7（task_step_resolve）三工具全部纳入本单范围，T2 闭环后 6 个 identity 装配缺陷（T1 lease 家族 3 + T2 collab 家族 3）全部清零，**无第三单**。
- **交付**：commit `cdd1fd8`（impl，单文件 +36/-3：三工具签名各增 `identity_agent_instance_id`、原 4 个扁平参数名保留兼容、wire 移除 4 个扁平 identity_* 键改嵌套 identity dict（5 键恒在、与 submit_verdict 样板同形）、不填默认值不本地短路）+ `d5eef90`（tests，2 文件 +395/-2：WRITE_ROUTE_CASES append_evidence 改嵌套并新增 remediation/step_resolve 两用例 + `TestCollabWriteParamsHaveNoFlatIdentityKeys` 否定断言 + 新建 `test_mcp_collab_identity_wiring.py` 51 条）。
- **C-1 防线首次按「显式声明无覆盖」路径验证**：planner-twin 建单时核实孪生件 `test_http_unsupported_error_cutover.py` 无 collab 工具用例 → 零孪生风险（未改该文件）；reviewer 独立 grep 复核一致，且三文件合跑 205 passed（governance 98 + wiring 51 + 孪生 unsupported 56）——C-1 约定的「显式写明另一侧无用例」分支按设计工作。
- **O3 未决项闭环**：executor 全仓 grep + reviewer 独立复核——无任何外部调用方依赖「空 identity 蒙过校验」（`test_collab_direct_read.py` 的 db 层同名方法不同物、`test_task_step_resolve_e2e.py` 本就构造嵌套 native wire、其余命中为元数据/注释）；幂等指纹独立复核 `task_collab_lifecycle.rs:676-686` 不含 identity 字段，改形状不影响重放。
- **复评**：reviewer-t2-r1 / inst-t2rev-20261129-01 独立复评 **PASS**——verdict `V-b9982527b0592a8bfd757d5c`（event **953**，blind_first_pass，clause_results 10 条全 pass）、handoff event **18735**（rereview-evidence-20261129.md，sha256 `44ef05bc…2521c`）、reviewer lease `L-420be409e23ee258`（fencing=1）落账后立即释放。1 条 observation（`tests/convergence/test_t2_mcp_full_invocation.py` 3 条 ERROR 为预存环境问题，git worktree 对照父提交同样 ERROR，与本 diff 无因果）。
- **裁决**：adjudicator-t2 / 独立身份三前提全 PASS（verdict event 953 五元组+contract 溯源 / reviewer lease 身份一致+时序闭环 / handoff 18735 evidence_hash 逐字节一致）→ 以 `--role reviewer` 取租 `L-289b72383dd93133`（fencing=2）→ apply 事件 **18738** / close 事件 **18739** → 终态 `closed/completed`，本卡 3 条 lease 全 released、0 active。裁决证据 sha256 `232a10a1…40d7`，commit `b24f36d`。
- **新登记同型面缺陷（本批复评发现，未立单）**：`mcp__callwarden__submit_verdict` 工具壳的 phase/overall **legacy→v1 枚举映射未生效**——传 legacy 枚举（PRE_VERDICT/approved 等）被 daemon 以 `E_VERDICT_PHASE_INVALID` / `E_VERDICT_OVERALL_INVALID` 拒绝，须直接传 v1 枚举（blind_first_pass/pass）。与 §31 identity 缺陷同属「工具壳形状/映射与 daemon 契约漂移」类，待裁是否立单。
- **daemon 漂移对照（环境记录）**：T2 全程（08:10-08:40）共享 daemon pid 33172（07:27 起，二进制 98c2c663）**零漂移**——对照 §31 记录的 T1/T3 期间至少 5 个实例。该二进制构建自 worker 仓 dbc9994（落后 master），存活改善归因（新二进制 vs 观察窗口无 worker 退出）待 daemon-liveness 卡实验定论。
- **边界**：本节为纯文档追加，零生产代码改动；未改写 §1–§31 任何历史行。

## 33. [ROOT FIX 2] daemon 存活性根因卡立项记录（append-only）

- **task_id**：`T-1795912295988-d2241a30`（`[ROOT FIX 2] daemon_autostart.py:_popen_detached_win32 fix job 拒绝 breakaway 时静默降级改为中介启动并补 daemon 死亡可观测（续 F6，根修卡 T-1795507699058-41d9fcbc 残留 O-R6）`）
- **立项依据（主理人独立取证）**：`~/.callwarden/runtime/host-process-registry.json` 全史 98 条（93 daemon + 5 webui），11-29 单日 45 实例、相邻启动间隔中位 44.0s、31/44 间隔 <120s；死亡簇与多 worker 活动强相关。planner 独立复核数字完全吻合，并补实锤：07:22 部署失败 JSON 的 `error="CreateProcess 失败 Win32Error=5"` 正是「job 无 BREAKAWAY_OK 时带 breakaway 的 CreateProcess」返回码——H1（静默降级 → daemon 留在 kill-on-close job 被连坐）前置条件本机成立。上卡 F6 子任务 T-1795829524399 的 reviewer 自认「死因是否 job object 连坐未实证」，本卡承接该残留风险 O-R6（续卡补强，非 supersede）。
- **工件**：`.design/daemon-liveness/` 六件套 + payloads（E1/E2/E3 实验脚本），commit `53fd4cd`（12 文件 1068 行）。方案 A（已入卡）：winerror=5 不再静默降级，改 job 无关启动中介（首选 WMI Win32_Process.Create，备选 schtasks），中介不可用则结构化显式失败；F6 breakaway 位保留。9 steps（audit→instrument×3→fix×3→test×2），7 target_file 白名单。
- **派工**：executor-daemonlive 执行 step#0（E1 哑进程 job 机制实验 + E3 pid 33172 被动观察），结论回填后由 reviewer 确认 H1 再放行后续步骤。
- **边界**：本节为纯文档追加；未改写 §1–§32 任何历史行。
