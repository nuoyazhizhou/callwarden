# REQ-REVISE-IDENTITY-POLICY · task-map.md

- 生成时间：2026-12-01 13:30 +0800 ｜ HEAD：2e8d991 ｜ feature：contract-revise-identity-gate
- 追溯闭环（唯一权威，其他文件引用本表）：`REQ-REVISE-IDENTITY-POLICY` ↔ 卡片（`contracts.md` 卡 C1/C2/C3）↔ `task_id` ↔ AC（`ac-map.md`）↔ 证据（`evidence/end-to-end-evidence.md` §AC-1..6）。

## 任务单

- **task_id**：`T-1796102753284-fb28ec7c`（2026-12-01 13:29 建单，Status open，5 steps，workspace_id=1 / instance=4baea3ff12c2ea5c / binding tb-T-1796102753284-fb28ec7c-4baea3ff12c2ea5c）
- **contract**：TC-T-1796102753284-fb28ec7c r1 hash=`sha256:0530f4dc4c099345c200150968d979520b34645f37c03f7f9ecc169558b1aac9`（identity_policy=legacy_identity_v1，claim 兼容已验证）
- **建单回执**：assignment A-f74a54c535d5361debdeac42；建单器 soft warning（5 steps/5 files 建议拆父子树）——已评估：5 step 同目标同依赖链、串行内聚，不拆。

| REQ | 卡片 | AC | task_id (step) | 目标文件 | 动作 |
|---|---|---|---|---|---|
| REQ-REVISE-IDENTITY-POLICY | C1 daemon 写入点门禁 | AC-1/2 | T-1796102753284-fb28ec7c step#1 | rust_ext/src/daemon/task_collab_contract.rs | fix |
| REQ-REVISE-IDENTITY-POLICY | C3 Rust 负矩阵 | AC-1/2/3/5 | T-1796102753284-fb28ec7c step#2 | rust_ext/src/daemon/task_collab_tests_projection.rs | test |
| REQ-REVISE-IDENTITY-POLICY | C2 CLI 预检 | AC-4 | T-1796102753284-fb28ec7c step#3 | cli/main.py | fix |
| REQ-REVISE-IDENTITY-POLICY | C3 Python 预检单测 | AC-4 | T-1796102753284-fb28ec7c step#4 | tests/test_cli_contract_revise_preflight.py | test |
| REQ-REVISE-IDENTITY-POLICY | C3 证据 | AC-3/5/6 | T-1796102753284-fb28ec7c step#5 | .design/contract-revise-identity-gate/evidence/end-to-end-evidence.md | audit |

## 批次与放行

- 单一批次（1 张执行单 5 个 step），step 内部建议顺序 #1→#2→#3→#4→#5（daemon 门禁先行，测试随后，CLI 预检独立可并行于 #1/#2）。
- 与 T-1796102750284-57abfb81（单 A）互相独立无阻塞；文件仅 cli/main.py 相交且分支不相交（A 不改生产代码）。
- **放行前置条件（blocking）**：open-02——`rust_ext/src/daemon/task_collab_contract.rs` 当前有并行在途修改（git status M，非本派工所为），实施放行前须主理人确认已合并或与本单无冲突。
- 放行判据：step#1..#4 到 review + 无 `E_*` 门禁错误 + step#5 证据齐备；关闭判据 = AC-1..AC-6 全绿且证据已提交。
- 文件所有权：写入仅限上表目标文件 + 设计目录；本派工不写任何源码。
- 实施基线 HEAD 2e8d991，不得覆盖并行提交。
