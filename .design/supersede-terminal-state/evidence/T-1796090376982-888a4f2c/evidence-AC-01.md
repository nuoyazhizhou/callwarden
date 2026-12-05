# AC-01 · supersede 指针终态投影（live + 单测）

## 头部

- AC：`AC-1`（contract r3 `TC-T-1796090376982-888a4f2c` rev 3，envelope sha256:f0d31ca4b803f396079aeb0d92e1c9c91d4351ab1c7bc2590b42e2504833c3ce 口径为任务派工登记值；envelope 文件实测 sha256=3ceffe56632ec1db170ceb58351299e3b8d4dd7e401b4121c1e2904fb731cf94）
- REQ：`REQ-SUPERSEDE-TERMINAL`（must，rev 2）
- 承接任务：`T-1796090376982-888a4f2c`（Phase 4 验收取证，tester 角色）
- `run_revision` / `code_revision`：`2e8d991a67d56cd183947b2f1e19dface4a0ed08`（干净 worktree `/c/git_work/cw-wt-888a4f2c`，`git status --short` 0 行）
- 执行时间：2026-12-01 04:47 +0800 前后（live 投影 1796099506/1796099508 epoch）
- 执行者：tester-supersede-accept-01（session `sess-tester-888a4f2c-7514b525`）

## 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows 11 Home China / AMD64 |
| Python | 3.14.3（`py -3`，CLI=callwarden 仓库 cw.py） |
| daemon（live 投影时） | PID 2872，版本 20261201-112556-**1e9c11d**（修复后、claim 守卫部署前；投影修复 7971fdb 已含） |
| Rust | cargo/rustc 1.93.1（单测通道） |
| 治理 DB | `C:/Users/wanpi/.callwarden/callwarden.db`（只读查询） |

## 命令原文（live 侧，daemon RPC）

```bash
cd /c/git_work/callwarden
py -3 cw.py task next-action --json T-1795513182788-09a23f38
py -3 cw.py task next-action --json T-1795451985855-842b3b64
py -3 cw.py task superseded T-1795513182788-09a23f38
py -3 cw.py task superseded T-1795451985855-842b3b64
py -3 cw.py task governance-projection T-1795513182788-09a23f38
py -3 cw.py task next-action T-1795513182788-09a23f38   # 摘要视图：Routing: superseded / finalize
```

## 统计（单测侧，cargo test --lib next_action，HEAD 2e8d991）

| collected(本集) | passed | failed | ignored | rc |
|---|---|---|---|---|
| 51 | 51 | 0 | 0 | 0 |

（全库 collected 2319 = 51 + 2268 filtered；deselect 0）

## 必需证明点完成表

| 证明点 | 来源 | outcome |
|---|---|---|
| 指针命中 → COMPLETE/superseded/finalize/[]/[] | live：两旧卡 `next-action --json`（见附件 ac1-next-action-*.json） | PASS |
| `routing.reason` 含 `superseding_task_id` | live：`"已被 T-1795513761767-d77a6c10 替代（终态）"` / `"已被 T-1795466935294-3433ca6c 替代（终态）"` | PASS |
| 投影与 `task superseded` 查询对照一致 | live：SUP-cf3f8ece66eb8a70 / SUP-c2f060e9a44cd1a4，reason_code=governance_supersede，evidence_hash=2428b36d…7925c | PASS |
| 单测 `supersede_pointer_yields_superseded_terminal_projection` | cargo（AC-1/2/4 共集） | passed |
| 单测 `supersede_pointer_takes_precedence_over_binding_and_contract` | cargo | passed |
| 权威指针行核对（DB 只读） | `task_supersede_relations` 两行，actor=callwarden-alm-adjudicator，lease_id L-18a18ddaa2c4eb5b / L-bfadd31d04eb3408 | PASS |

## 关键输出（live 原文节选）

卡 1 `T-1795513182788-09a23f38`（任务附件 `ac1-next-action-T-1795513182788-09a23f38.json`）：

```json
"lifecycle_status": "superseded",
"workflow_status": "superseded",
"decision": "COMPLETE",
"action": "NONE",
"next_action": "finalize",
"blocking_conditions": [],
"blocking_reasons": [],
"prerequisites": [],
"routing": { "origin_kind": "system_evaluator", "next_role": "superseded",
             "next_action": "finalize",
             "reason": ["已被 T-1795513761767-d77a6c10 替代（终态）"] }
```

卡 2 `T-1795451985855-842b3b64`：同构，reason=`已被 T-1795466935294-3433ca6c 替代（终态）`；注意该卡尚有 queued assignment A-d58eca1c763eb7989c81965f（投影未误导，写入侧由 AC-6 防线兜底）。

`task superseded` 对照（卡 1 原文）：

```
Task T-1795513182788-09a23f38 is superseded by T-1795513761767-d77a6c10
  supersedence_id: SUP-cf3f8ece66eb8a70  reason_code: governance_supersede
  evidence_hash: 2428b36d6df8b2591b65553b1c14e8e251e97ede20cbde2ee6f37c316fe7925c
```

## 判读

**PASS** —— AC-1 全部条款满足：两笔 12-01 实例 live 投影 decision=COMPLETE、action=NONE、next_action=finalize、workflow_status=superseded、blocking_conditions=[]、prerequisites=[]、routing.reason 含 superseding_task_id；与权威指针查询对照一致；对应单测在 2e8d991 全绿。

## 附件

- `ac1-next-action-T-1795513182788-09a23f38.json`（sha256 见汇总）
- `ac1-next-action-T-1795451985855-842b3b64.json`
- `ac1-superseded-query-T-1795513182788-09a23f38.txt`
- `ac1-superseded-query-T-1795451985855-842b3b64.txt`
- `test-next_action-2e8d991.log`
