# REQ-GATE-HOLDER-REPORT 需求简要

**缺陷**：`review` 状态任务只要存在 active lease（哪怕持有者是调用方本人），投影 `workflow_status`
就被判成 `governance_blocked`，CLI `_governance_gate` 随即拒绝 `task report`，标准
`claim → 做 → report → handoff` 链路被自锁。

**发现场景**：T-1796047147842-77046404 整改轮实测。executor 取租约后 `cw task report` 返回
`E_TASK_GOVERNANCE_BLOCKED`，`blocking_reason` 为「task 存在 active 未过期 lease（持有角色 executor），
等待其释放」，并把该在途状态当成裸卡引导用户走 `supersede` / `cascade_close`。
当时 `task_leases` 表里 active 的唯一租约就是调用方自己的 `L-21dc49e9f461b5a9`。

## 1. 根因（已核实到行）

`rust_ext/src/daemon/task_loop/next_action.rs:972` `workflow_status_for()`：

```rust
match task_status {
    "open" if action == "WAIT" => "execution_in_progress",   // open 分支显式处理 WAIT
    "open" => "queued",
    ...
    "review" => match action {
        "REVIEW" => "review_pending",
        "ADJUDICATE" => "adjudication_pending",
        "REVISE" => "remediation_pending",
        _ => "governance_blocked",                            // ← action=="WAIT" 落到这里
    },
```

`review` 状态 + 任一 active lease → `next_action=evaluate` 走 `wait_outcome()`
（`next_action.rs:1236`）产出 `decision=WAITING / action=WAIT / next_action=wait_for_current_lease`
→ 命中 `_ => "governance_blocked"`。

对比 `open` 分支显式写了 `WAIT => execution_in_progress`，可见 **review 分支是漏项**，
不是设计意图：`WAIT` 表示"租约在途"，属于正常生命周期，不应等于治理阻塞。

放大链路：`cli/main.py:16029 _governance_gate()` 读 `task.governance_projection.get` 的
`workflow_status`，`== "governance_blocked"` 即返 `E_TASK_GOVERNANCE_BLOCKED`，
对 `task report` 与 `role != reviewer` 的 `lease acquire` 生效。

## 2. 影响面

1. **标准链路被自锁**：review 状态下 executor 持租约无法 report；只能先 release 再 report，
   中间窗口他人可抢租约。T-1796047147842-77046404 本轮就是这样绕过去的（release → report → 再 acquire）。
2. **租约互斥被架空**：绕行方案让 report 发生在无 lease 状态，fencing 语义失效。
3. **误导性处置建议**：报错把在途状态说成"缺 Task/Role Contract 的裸卡"，引导用户 `supersede` / `cascade_close`。
4. **MCP / 其他消费方同错**：投影本身错，不只 CLI。任何按 `workflow_status` 判"是否可写"的客户端都会误判。

## 3. 方案对比

| 方案 | 做法 | 取舍 |
| --- | --- | --- |
| **A（推荐）** | `review` 分支显式 `"WAIT" => "review_pending"` | 单点改动、复用既有枚举值、消费方零改动；语义上"评审中/评审在途"与 `review_pending` 一致 |
| B | 新增 `review_in_progress` 枚举值 | 语义最精确，但要同步 CLI / MCP / 前端 / 报表所有消费方，扩散风险与收益不匹配 |
| C | 只改 `_governance_gate`：`action==WAIT` 且阻塞原因含租约时放行 | **否决**。只治 CLI，daemon 投影仍错，MCP 与其它客户端继续误判；且在客户端硬编码 daemon 文案，属反向依赖 |

**否决 B 的理由**：新增枚举会让既有消费者进入 `_ => unknown` 的兜底分支，收益仅是命名更准，
风险是跨端同步遗漏。**否决 C 的理由**：把权威判定下移到客户端，违背"投影唯一权威"。

## 4. 验收条款

- **AC-1 映射修复**：review 状态 + active lease → `workflow_status` 不是 `governance_blocked`，
  且 `next_action` 仍为 `wait_for_current_lease`、`decision` 仍为 `WAITING`（只改状态命名，不改路由）。
- **AC-2 回归锁定**：新增单测覆盖 `review + lease → review_pending`；`open + WAIT`、`applied`、
  `in_progress`、终态短路等既有断言零变化。
- **AC-3 端到端**：真实 review 卡持本人租约时 `cw task show` 不再显示 `governance_blocked`，
  `cw task report` 通过（无需 release 绕行）。
- **AC-4 反向不放松**：无合同的裸卡仍必须 `governance_blocked`（`action=="NONE" && next_action=="none"`
  分支不受影响）；他人持租约时仍不可写（租约互斥语义不变）。

## 5. 异常场景矩阵

| 场景 | 期望 |
| --- | --- |
| review + 本人 lease | `review_pending`，可 report |
| review + 他人 lease | `review_pending` 投影，但写入仍被租约互斥拒绝（不因本修复放宽） |
| review + 无 lease | 原行为（REVIEW / ADJUDICATE / REVISE 分支）不变 |
| open + lease | 原 `execution_in_progress` 不变 |
| 裸卡（无合同、无步骤） | 仍 `governance_blocked`，不被本修复洗白 |
| 终态（closed/reverted） | terminal 短路优先，不被覆盖 |

## 6. 不做

- 不改租约互斥语义（`validate_lease_for_mutation` 一字不动）。
- 不改 `_governance_gate` 的判定口径（仍只认投影）。
- 不动 `wait_outcome()` 的 decision/action 输出。
- 不引入新枚举值（方案 B 已否决）。
