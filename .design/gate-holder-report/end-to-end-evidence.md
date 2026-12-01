# REQ-GATE-HOLDER-REPORT · 端到端取证（AC-3）

**任务**：`T-1796082531996-faf3cc84`
**步骤**：step#2（test · `.design/gate-holder-report/end-to-end-evidence.md`）
**执行时间**：2026-12-01 09:36–09:53（GMT+8）
**验证方式**：真实 daemon 重建后，在同一张 review 卡上重放此前失败的同一调用。

---

## 1. 运行时来源（先证明"跑的是修复后的代码"）

| 项 | 值 |
| --- | --- |
| runtime_version | `20261201-093601-1f3efd9e1551-d8b6314b` |
| git_head | `1f3efd9e155155c15efbcdad320035c75f2756f6`（= 含修复的提交，干净树无未提交改动） |
| 部署仓库 | `C:\git_work\callwarden-deploy`（detached 干净树，规避 canonical 在途改动） |
| daemon PID | `28372` |
| daemon sha256 | `275d2574bdcfb8975179f778355ad4561f4172d0f168e93d0ed499d70e6337fd`（与构建产物一致） |
| 停止旧实例 | `shutdown_rpc`（drain + 退出确认，优雅排空） |
| rollback / error | `false` / `null`（status=`passed`） |
| maintenance | `authorized=true`，带 task_id 与原因，`started_at`/`ended_at` 成对 |
| 部署证据原件 | `~/.callwarden/runtime/evidence/20261201-093601-1f3efd9e1551-d8b6314b.json` |

推断链：`runtime_version` 的 commit 段 = `1f3efd9` → 该提交含 `"WAIT" => "review_pending"` 一臂 →
daemon sha256 与构建产物逐字节一致 → 被验证的进程就是含修复的进程。

---

## 2. AC-1 投影修复（真实 daemon）

场景：**review 状态的任务上，由本人（非 reviewer 角色）持有一个 active executor 租约**——
这正是修复前被判 `governance_blocked` 的原始条件。

```text
lease_id = L-6622489e4ac6a201  role = executor  fencing_counter = 6

── Governance ──
  lifecycle_status: review
  workflow_status: review_pending          ← 修复前为 governance_blocked
  current_role: executor
  next_role: None
  next_action: wait_for_current_lease      ← 路由未变
  blocking_reason: task 存在 active 未过期 lease（持有角色 executor），等待其释放
```

要点：

- `workflow_status` 从 `governance_blocked` → `review_pending`，**阻塞原因文案保持原样**
  （说明只换了状态命名，没有粉饰真正在等租约释放这件事）。
- `next_action` 仍为 `wait_for_current_lease`，`decision/action` 仍是 `WAITING/WAIT`，
  与 AC-1 要求的"只改状态命名、不改路由"一致。

---

## 3. AC-3 端到端（此前失败的同一调用，现通过）

同一张卡 `T-1796047147842-77046404`、同一个 step `S-1796047147867-7879d5f8`、
同一角色与身份，**在持租约的前提下直接 report，不先 release**：

```text
=== Step Report Done ===
  Task ID: T-1796047147842-77046404
  Step ID: S-1796047147867-7879d5f8
  Result: success
report_request_id: req-f79a2e78af9d
```

对照：修复前同一调用返回

```text
[task-report] E_TASK_GOVERNANCE_BLOCKED: ...（硬门禁与 daemon prompt 权威一致）
blocking_reason: task 存在 active 未过期 lease（持有角色 executor），等待其释放
处置：该卡缺少可验证的 Task/Role Contract ...
```

处置建议把"在途等租约"误说成"缺合同的裸卡"，诱导 `supersede` / `cascade_close`——本次未出现。
**绕行链路（release → report → 再 acquire）已不再必要，租约空窗消失。**

本轮共三次成功回执：`req-9debb7d0c475`、`req-e52f3ec46e7f`、`req-f79a2e78af9d`（幂等重报，卡状态与步骤状态均未改变）。

---

## 4. AC-4 反向不放松（真实数据）

无 Task Contract 的裸卡 `T-1795922510703-1e95366c`：

```text
  lifecycle_status: open
  workflow_status: governance_blocked
  next_action: none
  blocking_reason: Task Contract 缺失、多版本冲突或 revision 链不连续（无法验证 hash）
```

裸卡没有被本修复洗白：`blocked()` 仍产出 `action=NONE` / `next_action=none`，
被 `workflow_status_for()` 首行的早退守卫接住，与本改动无关。

---

## 5. 本轮实测到的两个租约语义事实（如实记录，未纳入本卡范围）

1. **租约是「按角色分槽」而非全卡独占**：executor 槽被占用时，另一身份仍可以 `reviewer`
   角色在同一张卡上取得租约（实测 `L-3385b523a98de4c1`）。双租约并存时投影取先到者
   （本例仍是 executor 槽 → `WAITING`）。
2. **`task.report` 路径未对 fencing 抢占做校验**：B 以 `fencing_counter=5` 取得 executor 槽后，
   A 用已被抢占的 `fencing_counter=4` token 仍可 report 成功（`req-e52f3ec46e7f`）。
   这与"fencing 语义"的预期不符，属独立缺陷面，**不在 REQ-GATE-HOLDER-REPORT 范围**，
   且本次改动未触碰 `validate_lease_for_mutation` 与 report 校验路径。
   建议单独立卡核查（见 §7）。

以上两点是实测观察，不作为本卡 AC 的通过依据，也不被本卡修复掩盖。

---

## 6. 复现命令

```bash
# 1) 确认运行时（当前 daemon 是否为修复版本）
cw daemon manifest | grep daemon_binary_sha256   # 期望 275d2574...
python cw.py daemon ping                          # 期望 status=ok, pid 与 manifest 一致

# 2) 在任意 review 状态卡上取本人 executor 租约，然后看投影
python /c/Users/wanpi/.callwarden/adj_tmp/exec_rpc.py lease <review_task_id>
python cw.py task show <review_task_id> | tail -9   # 期望 workflow_status: review_pending

# 3) 同状态下直接 report（不 release）——修复前会返回 E_TASK_GOVERNANCE_BLOCKED
python cw.py task report <review_task_id> <step_id> --result "..." \
  --evidence-path <path> --evidence-hash <sha256> \
  --changes-json '[{"file_path":"<in-scope file>"}]' \
  --role implementer --lease-token <token> --fencing-counter <n> \
  --agent-id <id> --agent-instance-id <inst> --session-id <sess> --model-id <model>

# 4) 反向：裸卡必须仍为 governance_blocked
python cw.py task show T-1795922510703-1e95366c | tail -9
```

原始输出见 `evidence/T-1796082531996-faf3cc84/ac1-projection.log`
（sha256 `7a97f98fe134c3c7eae0bd58a5ca54c73603ffe2936b3e787753ce3db99925aa`，2649 字节，73 行）。

---

## 7. 未闭环项 / 后续建议

| 项 | 状态 |
| --- | --- |
| AC-1 / AC-2 / AC-3 / AC-4 | 全部取证通过（AC-2 见 `evidence/.../step0-step1-evidence.md`） |
| `task.report` 未校验 fencing 抢占 | **新发现，未修，建议单独立卡** |
| 租约按角色分槽（executor+reviewer 可并存） | **现状语义，非缺陷，但文档未载明，建议补文档** |
| 部署脚本无跨进程互斥 | 既有已知限制（见 `docs/evidence/deploy-20261201-real-run.md` §6） |
