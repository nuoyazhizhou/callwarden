# REQ-GATE-OBS-2A · task-map.md

- 生成时间：2026-12-01 13:30 +0800 ｜ HEAD：2e8d991 ｜ feature：cli-gate-direct-tests
- 追溯闭环（唯一权威，其他文件引用本表）：`REQ-GATE-OBS-2A` ↔ 卡片（`contracts.md` 卡 C1）↔ `task_id` ↔ AC（`ac-map.md`）↔ 证据（`evidence/end-to-end-evidence.md` §AC-1..4）。

## 任务单

- **task_id**：`T-1796102750284-57abfb81`（2026-12-01 13:28 建单，Status open，2 steps，workspace_id=1 / instance=4baea3ff12c2ea5c / binding tb-T-1796102750284-57abfb81-4baea3ff12c2ea5c）
- **contract**：TC-T-1796102750284-57abfb81 r1 hash=`sha256:ca6e58d2d58e7ca2eb80e77e300ab38bd238eee43b756258d73c46010af6d91f`（identity_policy=legacy_identity_v1，claim 兼容已验证）
- **建单回执**：assignment A-4fe1aa5a47003e1075300c88；governance-projection 复读 workflow_status=queued / next_action=claim_current_step。

| REQ | 卡片 | AC | task_id (step) | 目标文件 | 动作 |
|---|---|---|---|---|---|
| REQ-GATE-OBS-2A | C1 superseded 拒绝臂直接单测 | AC-1/2/3 | T-1796102750284-57abfb81 step#1 | tests/test_cli_governance_gate.py | test |
| REQ-GATE-OBS-2A | C1（证据） | AC-3/4 | T-1796102750284-57abfb81 step#2 | .design/cli-gate-direct-tests/evidence/end-to-end-evidence.md | audit |

## 批次与放行

- 单一批次（1 张执行单 2 个 step），无 `blocked-by`；与 T-1796102753284-fb28ec7c 互相独立无阻塞。
- 放行判据：step#1 全绿 + step#2 证据齐备；关闭判据 = AC-1..AC-4 全绿且证据已提交。
- 文件所有权：写入仅限上表目标文件 + 设计目录；本派工不写任何源码（cli/main.py 生产代码零改动）。
- 实施基线 HEAD 2e8d991，不得覆盖并行提交。
