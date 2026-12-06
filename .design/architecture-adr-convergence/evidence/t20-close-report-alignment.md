# 任务 20 报告归属修正记录（Executor 自证）

- 任务：T-1796110768178-3a8e23cc（阶段 4，20.1–20.8）
- 执行者：trae-executor / inst-1793414579172-exec / sess-1793414579172 / DeepSeek-V4.1-Flash
- 日期：2026-12-06
- 性质：append-only 修正（未改写/覆盖任何历史 report；只追加正确归属的报告）

## 一、问题

`task_steps.check_items` 与 `step_index` 的真实映射为：

| step_index | step_id | tasks.md 编号 |
| --- | --- | --- |
| 3 | S-1796110768207-3c3e57f0 | 20.4 |
| 5 | S-1796110768207-3c402b84 | 20.6 |
| 6 | S-1796110768207-3c41c5ac | 20.7 |
| 7 | S-1796110768207-3c427894 | 20.8 |

历史会话把 **20.6** 的完成报告写到了 20.4 的 step（3），把本次 **20.7** 的报告第一次写到了
20.6 的 step（5），导致：

- `step 3`（20.4）result 显示 20.6 内容；
- `step 5`（20.6）result 显示 20.7 内容；
- `step 6`（20.7）仍为 `pending`，任务无法进入 review。

## 二、修正动作（全部为追加）

| 顺序 | RPC | step_id | 内容 | request_id |
| --- | --- | --- | --- | --- |
| 1 | `task.report` | S-…-3c41c5ac（20.7） | 20.7 移除 pyo3 证据与验收 | `req-report-dd1b653603784dd8b51344925f3be4b9` |
| 2 | `task.report` | S-…-3c3e57f0（20.4） | 重发 20.4 server 调用点报告（对齐 check_items） | `req-report-46d1ce5508864ca7b615eefbf099b609` |
| 3 | `task.report` | S-…-3c402b84（20.6） | 重发 20.6 本地直连退役报告（对齐 check_items） | `req-report-56a913a5479b4a26bf43a5c150ff937e` |

修正脚本：`.design/architecture-adr-convergence/evidence/t20_report_alignment.py`（三种模式 20.4/20.6/20.7，
各自携带对应 evidence path/hash 与各自 step_id）。历史 report 事件保留在 `task_events`，可完整追溯。

## 三、修正后权威状态（`governance.db` 只读查询）

```
0 S-1796110768206-3c3982d4 done | 20.1 ...
1 S-1796110768207-3c3cff68 done | 20.2 ...
2 S-1796110768207-3c3dced4 done | 20.3 ...
3 S-1796110768207-3c3e57f0 done | 20.4 完成（报告归属修正重发）...
4 S-1796110768207-3c3ed61c done | 20.5 ...
5 S-1796110768207-3c402b84 done | 20.6 完成（报告归属修正重发）...
6 S-1796110768207-3c41c5ac done | 20.7 完成：移除 cdylib、pyo3、numpy 与扩展部署步骤...
7 S-1796110768207-3c427894 done | 20.8 完成：迁移引用 callwarden_core 的测试...
task status: review
```

## 四、交接

`task.handoff` 已提交：`executor_ready_for_review` → reviewer，
`request_id=req-handoff-20-20261206-2`，`event_id=22634`，
report provenance 三元组 = (`S-1796110768207-3c427894`,
`.design/architecture-adr-convergence/evidence/t20-8-tests-migration.md`,
`sha256:094e8496…`)。

> 备注：第一次 handoff 尝试因 `report_request_id=unavailable` 被 daemon
> fail-closed 拒绝（`E_HANDOFF_REPORT_NOT_FOUND`），第二次因复用 request_id
> 被 `E_REQUEST_ID_REUSE_MISMATCH` 拒绝，均未产生状态变更；第三次使用新的
> request_id 并引用真实 report provenance 后成功。
