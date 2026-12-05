# AC-06 · 防重领双防线（daemon claim 权威 + CLI 附加，live 复验）

## 头部

- AC：`AC-6`（contract r3，r2 新增防重领条款）
- REQ：`REQ-SUPERSEDE-TERMINAL`
- 承接任务：`T-1796090376982-888a4f2c`（Phase 4 tester，本证据闭合 executor §8-1 遗留的「daemon claim live 复验待部署」）
- `run_revision` / `code_revision`：daemon 运行版本 `20261201-123424-2e8d991a67d5-b9005203`（git_head `2e8d991a67d56cd183947b2f1e19dface4a0ed08`，含 e513e5b claim 守卫与 2e8d991 CLI gate）
- 执行时间：2026-12-01 12:47–12:50 +0800（epoch 1796100520–1796100560）
- 执行者：tester-supersede-accept-01（role=tester；reviewer 放行测试时临时注册 reviewer 会话，测试后恢复 tester 注册）

## 环境指纹

| 项 | 值 |
|---|---|
| daemon | PID 36704，`https://127.0.0.1:6374`，mTLS，schema 61 |
| 部署回执 | `~/.callwarden/runtime/evidence/20261201-123424-2e8d991a67d5-b9005203.json`（status=passed，repository=干净 worktree `/c/git_work/cw-wt-888a4f2c`，cw-daemon.exe sha256=24801136…d30ca） |
| 部署预检 | 无在途部署进程、上一维护窗口已闭（ended_at 2026-12-01T03:41:10Z）、0 条未过期 active lease |
| 治理身份 | `tester-supersede-accept-01`（agent.register RPC 新注册，session 全新） |

## 命令原文

```bash
# 部署（维护窗口授权，reason 内嵌 task_id）
C:\git_work\cw-wt-888a4f2c\scripts\refresh_shared_runtime.ps1 \
  -TaskId T-1796090376982-888a4f2c -Configuration release \
  -MaintenanceWindow -MaintenanceReason "T-1796090376982-888a4f2c Phase4 tester 验收取证：..."

# A 组：executor 双防线拒绝（两笔旧卡）
py -3 cw.py lease acquire --role executor --agent-id tester-supersede-accept-01 \
  --session-id sess-tester-888a4f2c-ac6a1 --model-id glm-5.3-flash <old_task_id>
py -3 cw.py task next --agent-id tester-supersede-accept-01 \
  --session-id sess-tester-888a4f2c-ac6a2 --role implementer \
  --model-id glm-5.3-flash <old_task_id>

# B 组：reviewer 前置票放行 + 立即释放
py -3 cw.py lease acquire --role reviewer ... T-1795513182788-09a23f38 --json
py -3 cw.py lease release --role reviewer ... --token <token> T-1795513182788-09a23f38
```

## 统计（单测侧 + live 侧）

单测（cargo test --lib lease，2e8d991）：123 passed / 0 failed / 0 ignored / rc=0，其中守卫用例：

| nodeid（`daemon::task_collab::task_collab_lease::supersede_claim_guard_tests::`） | outcome |
|---|---|
| `claim_rejected_when_supersede_pointer_present` | passed |
| `claim_unaffected_for_card_without_pointer` | passed |

live 侧判定表：

| # | 动作 | 对象 | 身份 | 预期 | 实测 |
|---|---|---|---|---|---|
| A1 | `lease.acquire` | 卡1 09a23f38 | executor | 拒 | **[REJECTED] E_TASK_SUPERSEDED_WRITE_FORBIDDEN** |
| A2 | `task next`（daemon task.claim） | 卡1 09a23f38 | implementer | 拒 | **E_TASK_SUPERSEDED_CLAIM_FORBIDDEN** |
| A1' | `lease.acquire` | 卡2 842b3b64 | executor | 拒 | **[REJECTED] E_TASK_SUPERSEDED_WRITE_FORBIDDEN** |
| A2' | `task next`（daemon task.claim） | 卡2 842b3b64 | implementer | 拒 | **E_TASK_SUPERSEDED_CLAIM_FORBIDDEN** |
| B | `lease.acquire` | 卡1 09a23f38 | **reviewer** | 放行 | **ok: true**，L-f6f21a1fa04d8c25，fencing 4 |
| B' | `lease release` | 卡1 09a23f38 | reviewer | 释放 | Lease released @1796100560（持锁 21s） |

## 关键输出（回执原文）

A2（daemon 权威防线，卡1）：

```
✗ Subcommand 'task' failed: E_TASK_SUPERSEDED_CLAIM_FORBIDDEN: Task T-1795513182788-09a23f38
  已被 T-1795513761767-d77a6c10 supersede（权威终态），禁止 claim
```

A2'（卡2）：

```
✗ Subcommand 'task' failed: E_TASK_SUPERSEDED_CLAIM_FORBIDDEN: Task T-1795451985855-842b3b64
  已被 T-1795466935294-3433ca6c supersede（权威终态），禁止 claim
```

A1（CLI 附加防线，卡1；卡2 同构）：

```
[REJECTED] E_TASK_SUPERSEDED_WRITE_FORBIDDEN
Lease validation failed
blocking_reason: []. 处置：该卡已被后继卡收编（task_supersede_relations 指针存在），应在后继卡上推进工作；
治理修复（supersede/contract-bootstrap/contract-revise/attest-legacy-workspace-binding）仍可用 reviewer lease 前置票。
```

B（reviewer 前置票放行原文）：

```json
{
  "ok": true,
  "lease_id": "L-f6f21a1fa04d8c25",
  "task_id": "T-1795513182788-09a23f38",
  "role": "reviewer",
  "fencing_counter": 4,
  "acquired_at": 1796100539.0,
  "expires_at": 1796104139.0
}
```

释放核对（`lease status` 原文）：`status: released ... fencing_counter: 4, released_at 1796100560.0`。

## 条款逐项判定

| 条款 | 结论 |
|---|---|
| ① daemon claim 权威防线：status 检查后查指针，命中即专用错误码 | **PASS**（A2/A2'，部署后 daemon live 复验，闭合 executor §8-1） |
| ② CLI `_governance_gate` superseded 拒绝 executor 写 | **PASS**（A1/A1' live + 2e8d991 源码在位；CLI gate 单测文件不在 r3 scope，偏差沿用 executor §8-2 以 live 原文替代） |
| reviewer lease.acquire 放行（不自锁） | **PASS**（B，acquire→release 21s，fencing 3→4） |
| 无指针裸卡 fail-closed 零变化 | **PASS**（单测 `claim_unaffected_for_card_without_pointer` + `no_pointer_missing_task_contract_still_governance_blocked`） |
| 不真正 claim 成功任何旧卡 | **PASS**（四次尝试全拒，零意外成功；无状态残留：两卡 lease 均 released） |

## 判读

**PASS** —— 防重领双防线（daemon 权威 + CLI 附加）在部署版本 2e8d991 上 live 复验全部通过；reviewer 前置票回归守卫通过；无意外成功、无状态残留。

## 附件

- 部署回执：`~/.callwarden/runtime/evidence/20261201-123424-2e8d991a67d5-b9005203.json`（sha256 见汇总）
- `test-lease-2e8d991.log`（sha256=78954b51…b43e0）
- 过程留痕：E_IDENTITY_SESSION_MISMATCH（两次，直接 RPC peer 会话与注册会话不一致导致，属取证脚本自身修正，非防线缺陷——重注册后由 CLI 路由正常到达守卫）；E_ASSIGNMENT_INCOMPLETE / E_LEASE_NOT_FOUND（release 首两次缺 --model-id / --role 参数修正）。均为本 tester 会话内自纠，未触碰他人数据。
