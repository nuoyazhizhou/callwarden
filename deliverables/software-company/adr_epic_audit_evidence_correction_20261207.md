# ADR EPIC 收口核对证据源纠错记录（2026-12-07）

- task_id: `T-1796108999469-6b442af4`（[EPIC] architecture-adr-convergence）
- 步骤: `S-1796108999491-6c94076c`（audit）
- 性质: **纠错记录（append-only）**，用于撤销同目录 `adr_epic_closure_audit_evidence_20261207.md`（sha256 `d6fec033…`）的错误结论

## 1. 错误内容

首轮 audit 使用只读查询读取 `C:\Users\wanpi\.callwarden\governance.db`，得到「29 个直接子任务全部 closed、130 个 step 全部 done」，据此判定 EPIC 收口条件满足，并以该结论提交 reviewer PASS verdict `V-7618239a44753e619989ccb3` 与 `task.apply`。

## 2. 根因

`governance.db` **不是 daemon 当前权威 task DB**：

| 库 | EPIC 直接子任务 | 状态分布 |
| --- | --- | --- |
| `governance.db`（误用） | 29 | closed 29 |
| `callwarden.db`（daemon 权威） | 26 | closed 19 / in_progress 1 / open 6 |

daemon `task.close` 正确拒绝了关闭请求：`E_CHILD_TASKS_NOT_CLOSED: 存在 7 个未关闭子任务`。该拒绝是唯一阻止错误关单的门禁。

## 3. 权威库真实状态（`callwarden.db`，`tasks.parent_id = T-1796108999469-6b442af4`）

未关闭 7 个：

| task_id | 状态 | 步骤进度 | 标题 |
| --- | --- | --- | --- |
| `T-1796110611001-a2144a64` | in_progress | 5/6 | [ADR-S3] 检查点：阶段 3 验收 |
| `T-1796110677931-37641a54` | open | 0/5 | [ADR-S4] 阶段 4：删除 Rust CLI 与半成品二进制 |
| `T-1796110768178-3a8e23cc` | open | 0/8 | [ADR-S4] 阶段 4：PyO3 替代与 Python 薄客户端收敛 |
| `T-1796110856410-c592f59c` | open | 0/4 | [ADR-S4] 阶段 4：门禁收紧、发布物检查与文档 |
| `T-1796110936789-7c82c8c4` | open | 0/1 | [ADR-S4] 检查点：阶段 4 验收 |
| `T-1796111007683-fe225e48` | open | 0/6 | [ADR-S5] 阶段 5：存储引擎评估 |
| `T-1796111112868-7bae3a2c` | open | 0/1 | [ADR-S5] 检查点：阶段 5 验收 |

## 4. 已执行的纠正

1. 释放 reviewer lease；
2. `cw task reopen T-1796108999469-6b442af4`，applied → in_progress，reason 记录证据源错误全文；
3. 复核后 EPIC 投影：`lifecycle_status=in_progress`、`workflow_status=governance_blocked`、`blocking_reason=[任务无 pending 步骤且无待处理 remediation]`；`lease acquire` 被 daemon 硬门禁拒绝（`E_TASK_GOVERNANCE_BLOCKED`），错误状态不会继续推进关单。

## 5. 结论

- **EPIC 收口条件不满足**：ADR 阶段 4（3 个任务 + 检查点）与阶段 5（2 个任务）尚未实施，阶段 3 检查点尚差 1 个 step。
- 首轮 audit 证据 `adr_epic_closure_audit_evidence_20261207.md` 的 §1–§4 结论作废，仅保留为事故留痕，不得作为收口依据。
- 后续收口需先完成上述 7 个任务；EPIC 卡片当前 governance_blocked，需合同重建（`task contract-bootstrap`）或治理 supersede 后才能继续标准 claim→report→verdict→close 链。

## 6. 教训

daemon 的权威 task DB 是 `callwarden.db`；`governance.db` 为历史/旁路库，不得用于治理判定。凡涉及任务状态判定，必须用 daemon 投影（`cw task status-tree` / `cw task next-action`）或权威库核对，不能仅凭旁路库只读查询得出结论。
