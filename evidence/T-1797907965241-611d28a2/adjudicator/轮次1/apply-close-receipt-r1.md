# G4-STREAM-BARRIER · Adjudicator 第二段 apply/close 回执（轮次 1 · 脱敏）

- task_id: T-1797907965241-611d28a2
- dispatch_id: REQ15-G4-STREAM-BARRIER-611d28a2
- 裁决官（五字段）: wb-adj-g4-611d28a2 / inst-wb-adj-g4-611d28a2-20261222 / sess-wb-adj-g4-611d28a2-20261222-c8fe6ca5 / workbuddy / adjudicator
- lease 作用域: 外层 role=reviewer（apply/close 受保护写），identity.role=adjudicator（本人注册身份）
- raw token: 未落盘、未输出（仅本进程内使用）；lease_id=L-9d650d1d35d30ccb，fencing_counter=4

## 步骤回执（daemon 实读）

```json
{
  "generated_at": "2026-12-22T00:31:33",
  "steps": [
    {
      "step": "0-preflight",
      "projection": {
        "lifecycle_status": "review",
        "workflow_status": "adjudication_pending",
        "decision": "READY",
        "action": "ADJUDICATE",
        "current_role": "adjudicator",
        "next_action": "adjudicate_current_verdict",
        "blocking_reasons": [],
        "review_state": "passed"
      },
      "reviewer_lease": {
        "status": "released",
        "lease_id": "L-8202b661a744c463",
        "task_id": "T-1797907965241-611d28a2",
        "role": "reviewer",
        "agent_id": "wb-reviewer-g4-611d28a2",
        "session_id": "sess-wb-reviewer-g4-611d28a2-20261222",
        "model_id": "sage-2.1-flash",
        "token_hash": "7f8e937e251a1a31c8a215b05dbdb453e8e6f1fc4014c71f188288b09b0a15be",
        "fencing_counter": 3,
        "acquired_at": 1797918067.0,
        "expires_at": 1797925267.0,
        "released_at": 1797918067.0
      }
    },
    {
      "step": "1-lease.acquire",
      "ok": true,
      "lease_id": "L-9d650d1d35d30ccb",
      "role": "reviewer",
      "fencing_counter": 4,
      "acquired_at": 1797928293.0,
      "expires_at": 1797930093.0,
      "holder_identity": {
        "agent_id": "wb-adj-g4-611d28a2",
        "agent_instance_id": "inst-wb-adj-g4-611d28a2-20261222",
        "session_id": "sess-wb-adj-g4-611d28a2-20261222-c8fe6ca5",
        "model_id": "workbuddy",
        "role": "adjudicator"
      },
      "raw_token": "<in-process only, not logged>"
    },
    {
      "step": "1b-lease.status",
      "status": "active",
      "lease_id": "L-9d650d1d35d30ccb",
      "task_id": "T-1797907965241-611d28a2",
      "role": "reviewer",
      "agent_id": "wb-adj-g4-611d28a2",
      "session_id": "sess-wb-adj-g4-611d28a2-20261222-c8fe6ca5",
      "model_id": "workbuddy",
      "token_hash": "d8b604142d7aaa1f6fa1872ead1ad51b451dbea68482134dcd1f5c1b35a78342",
      "fencing_counter": 4,
      "acquired_at": 1797928293.0,
      "expires_at": 1797930093.0
    },
    {
      "step": "2-task.apply",
      "task_id": "T-1797907965241-611d28a2",
      "status": "applied",
      "applied_at": 1797928294.0827494,
      "reviewer": "reviewer"
    },
    {
      "step": "2b-projection(after apply)",
      "lifecycle_status": "applied",
      "workflow_status": "applied_pending_close",
      "decision": "WAITING",
      "action": "WAIT",
      "current_role": "reviewer",
      "next_action": "wait_for_current_lease",
      "blocking_reasons": [
        "task 存在 active 未过期 lease（持有角色 reviewer），等待其释放"
      ],
      "review_state": "not_in_review"
    },
    {
      "step": "3-task.close",
      "task_id": "T-1797907965241-611d28a2",
      "status": "closed",
      "closed_at": 1797928294.2915916,
      "reviewer": "reviewer",
      "completed_assignments": [
        "A-ca28d739fe60418942e5b44c"
      ]
    },
    {
      "step": "3b-projection(after close)",
      "lifecycle_status": "closed",
      "workflow_status": "completed",
      "decision": "COMPLETE",
      "action": "NONE",
      "current_role": null,
      "next_action": "finalize",
      "blocking_reasons": [],
      "review_state": "not_in_review"
    },
    {
      "step": "4-lease.release",
      "lease_id": "L-9d650d1d35d30ccb",
      "task_id": "T-1797907965241-611d28a2",
      "role": "reviewer",
      "fencing_counter": 4,
      "released_at": 1797928294.0,
      "status": "released"
    },
    {
      "step": "4b-lease.status(after release)",
      "status": "released",
      "lease_id": "L-9d650d1d35d30ccb",
      "task_id": "T-1797907965241-611d28a2",
      "role": "reviewer",
      "agent_id": "wb-adj-g4-611d28a2",
      "session_id": "sess-wb-adj-g4-611d28a2-20261222-c8fe6ca5",
      "model_id": "workbuddy",
      "token_hash": "d8b604142d7aaa1f6fa1872ead1ad51b451dbea68482134dcd1f5c1b35a78342",
      "fencing_counter": 4,
      "acquired_at": 1797928293.0,
      "expires_at": 1797930093.0,
      "released_at": 1797928294.0
    },
    {
      "step": "5-assertions",
      "apply -> applied_pending_close": true,
      "close -> lifecycle closed": true,
      "close -> workflow completed": true,
      "close -> decision COMPLETE": true,
      "close -> no blocking": true,
      "lease released (no active)": true
    }
  ]
}
```

## 终态断言

```json
{
  "apply -> applied_pending_close": true,
  "close -> lifecycle closed": true,
  "close -> workflow completed": true,
  "close -> decision COMPLETE": true,
  "close -> no blocking": true,
  "lease released (no active)": true
}
```

- 全部断言通过: True
