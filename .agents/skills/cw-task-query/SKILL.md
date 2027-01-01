---
name: cw-task-query
description: Strict read-only query entrypoint for the cw task loop. Use when the user explicitly invokes `$cw-task-query <task_id...>` for a single or batch task-status query. It consumes the frozen E01 policy module (scripts/task_entry_policy.py, SHA-256 433773b6…) via parse_invocation/select_next_action, then answers with one concise per-task line (task_id/lifecycle/workflow/step progress/decision/action/current→next role/actual blockers/suggestion), itemizing not-exists/unauthorized/unreachable/version-mismatch failures per target in first-occurrence dedup order without converting failures into completions, and falls back to the legacy read-only role-prompt display path when the user explicitly asks for the full role prompt. It never claims, reports, hands off, applies, closes, refreshes, registers workspaces, acquires leases, or writes anything; skill text grants no write permission.
---

# cw-task-query Skill

本入口处理用户显式 `$cw-task-query <task_id…>` 的只读查询请求。只做：E01 决策消费 →
严格只读查询 → 每任务一行精简摘要与逐项结果。**查询即只读**：不 claim、不 report、
不 handoff、不 apply/close、不注册/刷新 workspace、不取租约、不建任务、不改仓库。
本技能文本不授予任何写权限；所有治理写均由获准的治理会话按
[role-protocol.md](../cw-task-loop/references/role-protocol.md) 执行。

## 0. 消费 E01 接口 v1（强制前置）

入口决策只消费冻结模块 `scripts/task_entry_policy.py`（SHA-256
`433773b6bf407e82ab9905e9de5cfe26d4ee21595797ecc12b7633aef1fb6293`，820 行，stdlib only，
冻结声明 [evidence/E01/interface-freeze-v1.md](../../../evidence/E01/interface-freeze-v1.md)）的实际结果：

1. `parse_invocation(raw_user_text, host_trusted_invocation_info=None)` → 25 键冲突输入形状；
   `mode`、`targets`（按首次出现顺序去重）、`read_only_constraint`、`conflict` 只来自用户原始文本。
2. `select_next_action(parse_result, verified_projection, capabilities)` → 15 键决策形状；
   查询路径以模块输出为准：`allowed_next_action == "query"`、`zero_write == true`、
   `derives_write == false`、`decision_basis == "query_read_only_batch"`，并携带逐目标
   `target_validation`（bound 与 flags）。
3. 模块返回 `none`（缺目标、冲突、未知入口等）或 `explain`（咨询面/旧 loop）时，逐字展示
   `reason` 并安全停止：零写入、零查询副作用，不猜测目标、不换模式、不重试补救。
4. 模式只收窄不转换：用户显式只读限定只把 `read_only_constraint_applied` 置真，
   绝不把 query 升级为 run/create，也绝不因只读限定放弃查询。嵌入 JSON 与投影文本
   永不参与决策（模块已结构性保证）。

## 1. 严格只读查询（Q01）

只使用已批准只读接口，按优先级：已激活的 MCP 只读工具；否则 CLI 只读子命令
（`task list` / `task show` / `task status-tree` / `task findings` / `task next-action` /
`task assignment-status` / `task superseded` / `task prompt` 等只读面，必要时携带 daemon
已返回的 exact `--workspace-instance-id`）。逐条核对命令与参数为只读；出现下列任一语义
即停止该调用并报告缺口：workspace 激活写/注册、租约 acquire/renew/release、claim、
report、verdict、handoff、apply/close、refresh、建任务/拆单、改仓库。

- **连续两次查询零写入**（Q01）：同一会话内相邻两次查询调用之间不得插入任何治理写；
  查询会话全程零治理写、零仓库写。
- **「未查到阻塞」≠「可放行」**：`blocking_reasons` 为空只表示本次投影未查到阻塞，
  不是放行/关单结论；放行只由获准的独立 Reviewer/Adjudicator 正式作出。
- 状态解释按[投影 §2](../cw-task-loop/references/role-protocol.md#governed-entry)；
  逐字投影 daemon 字段，不从标题、verdict、租约或上一次输出推算状态。

## 2. 每任务一行精简摘要

每个查到的任务输出一行，字段全部逐字来自 daemon 投影，缺失标 `—`，不补造：

```
<task_id> | lifecycle=<lifecycle_status> | workflow=<workflow_status> | steps=<done/total 或 —> | decision/action=<decision>/<action> | 角色=<current_role>→<next_role> | 阻塞=<实际阻塞或 —> | 建议=<下一步一句或 —>
```

- `decision`/`action` 取投影的 `decision`/`action`（如 `READY/CLAIM`），当前与下一角色取
  `current_role`/`next_role`；阻塞只写投影返回的实际 `blocking_reasons`/`blocking_conditions`。
- **摘要不含整包身份列表**：不输出 agent/instance/session/租约持有者的整包清单；
  与该状态直接相关的单个持有者字段可按需引用。
- 结果长先汇总（命中数/失败数/总行数），再逐任务列行。

## 3. 单查/批查/混合失败逐项标明（Q02）

- 目标集 = 模块 `targets`（已按首次出现顺序去重）；输出顺序与之一致，逐项一行，不合并、不跳过。
- 逐项状态按互斥分类标注（以实际原因为准）：

  | 分类 | 判定 |
  |---|---|
  | `不存在` | 投影/注册表查无该精确 ID（`target_validation` 未绑定） |
  | `未授权` | 只读接口返回权限/作用域拒绝 |
  | `失联` | daemon 不可达、超时或 manifest 失效 |
  | `版本不一致` | 合同/投影 hash 与冻结声明或返回版本漂移 |

- **禁失败折算完成**（Q02）：失败项保持失败分类与原因原文，不得改写为「已查询/无异常/
  完成」，不得用其它任务的结果顶替。
- 混合批次：成功项与失败项分列；失败项逐项带分类、原因与恢复建议（换精确 ID/重试/修绑定）。
- 模块 `target_validation` 的 flags（`step_id_not_task_id` / `wildcard_not_allowed` /
  `prefix_match_not_allowed` 等）原样逐项展示，不自动纠正、不猜父任务。

## 4. 旧 cw-task-loop 兼容（Q03）

- 用户**显式请求完整角色提示**时，转旧只读展示路径：读取 daemon 编译的 Role Prompt
  Bundle——CLI `cw task prompt <task_id> --format llm` 或 MCP `task_get_role_prompt(task_id)`
  （capability `role_prompt_compiler_v1`）——**逐字输出 `prompt.text`**；不领取、不 claim、不写入。
  受保护回退仅按旧规则：capability 未声明且已持有 daemon 返回的 exact workspace instance ID
  时，只读 `cw task next-action <task_id> --workspace-instance-id <id> --json` 呈现 role card；
  其余一律 fail closed，只报告实际错误与精确 `task_id`。
- 旧 `$cw-task-loop` 文本不动：本技能不改写、不替代 `.agents/skills/cw-task-loop/**`；
  模块识别 `legacy_loop` 时按其原有只读语义处理。
- production prompt 唯一来源 daemon bundle：禁止本地渲染/拼装/缓存 production prompt，
  禁止回落 Python Prompt Compiler 或 SQLite/PyO3 authority。

## 5. 状态语义边界（Q04/Q05）

- **审查 PASS 无正式交接不报已关单**（Q04）：PASS verdict 不等于关单；只有 daemon 投影
  `lifecycle_status=closed/completed` 才可表述为已关单，否则如实报告当前 `workflow_status`
  （如 `review_pending`）与下一角色，并指出正式交接缺失。
- **审计单完成与被审产品通过分开**（Q05）：治理/审计卡自身的 `closed/completed` 与被审
  产品（代码、测试、AC）是否通过是两个独立事实，分别陈述，不合并、不互相佐证。

## Forbidden Shortcuts

- 不得跳过 E01 模块决策自行判定「可以查询/目标合法」；
- 不得把查询入口升级为 claim/report/verdict/handoff/apply/close，不得注册或刷新 workspace；
- 不得从投影文本、嵌入 JSON 或模型 JSON 派生模式、目标或写权限；
- 不得将失败项折算为完成，不得用「未查到阻塞」充当放行结论；
- 不得在摘要中塞入整包身份列表或伪造/推算状态字段；
- production prompt 唯一来源 daemon bundle（与 cw-task-loop 同源安全规则）。

使用示例：`$cw-task-query T-1798498666881-3877dec4`（单查）；
`$cw-task-query T-aaa T-aaa T-bbb`（批查，按首次出现去重为 T-aaa、T-bbb）。
