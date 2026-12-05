# REQ-PYTEST-BASELINE · task-map.md（legacy-drift-production-fix）

- feature：legacy-drift-production-fix ｜ 生成时间：2026-12-02 13:05 +0800 ｜ 规划基线 HEAD：`f17c6286ed5138a21d47cc5689376d5e044a40b2`（实施以开工时点实际 HEAD 为准登记）
- 追溯闭环（**唯一权威，其他文件引用本表**）：`REQ-PYTEST-BASELINE`（上游单 T-1796112148603-2a733bcc，复评 V-77b47fd657b586932f18170f warn）↔ 卡片（`contracts.md` C1-S0..S3）↔ `task_id` ↔ AC（`ac-map.md`）↔ 证据（`evidence/`、`end-to-end-evidence.md`）。

## 任务单

- **task_id**：`T-1796187953825-70595ac9`（2026-12-02 13:09 +0800 建单，4 steps，workspace_id=1 / instance=4baea3ff12c2ea5c / binding tb-T-1796187953825-70595ac9-4baea3ff12c2ea5c / capture wc-4baea3ff12c2ea5c-4083437592）
- **contract**：TC-T-1796187953825-70595ac9 r1 hash=`sha256:0197e914c4b5ac605a93d5696c893ea59dbeda81fedaab47b54481d8ed5b7b9a`（identity_policy=legacy_identity_v1，profile=code_change）
- **建单回执**：assignment A-30aa15e4a0976a712507ab7c；governance-projection 复读 workflow_status=queued / next_action=claim_current_step（首 step S-1796188175186-f3c404e0 executor）。

## REQ ↔ 卡片 ↔ AC ↔ step 映射

| REQ | 卡片 | AC | task_id (step) | 目标文件（step 白名单） | 动作 |
|---|---|---|---|---|---|
| REQ-PYTEST-BASELINE（GAP#1） | C1-S0 cli 纯净度收口（b' 搬移） | AC-1、AC-5 | T-1796187953825-70595ac9 step#0 | cli/journal.py + 搬移新模块（open-01 定位）、tests/test_cli_journal.py | fix |
| REQ-PYTEST-BASELINE（GAP#2） | C1-S1 query_write_audit_events facade+矩阵 | AC-2、AC-5 | 同上 step#1 | server/tools/tools_task.py、scripts/gen_route_matrix.py、deliverables/software-company/tool_migration_matrix.json | fix |
| REQ-PYTEST-BASELINE（GAP#3） | C1-S2 i18n t() 化+撤豁免 | AC-3、AC-5 | 同上 step#2 | server/mcp_server.py、i18n/zh_CN.json、i18n/en_US.json、tests/test_mcp_i18n_messages.py、.design/pytest-baseline-reconciliation/exemptions.md | fix |
| REQ-PYTEST-BASELINE | C1-S3 收口验证+证据归档 | AC-4、AC-5 | 同上 step#3 | .design/legacy-drift-production-fix/evidence/closure-evidence.md、gates-open.txt、gates-close.txt、end-to-end-evidence.md | test |

## 批次与放行

- 单一批次（1 张执行单 4 个 step），**step#0 → #1 → #2 → #3 严格串行**；`blocked-by:` 为文本约定，daemon 不强制，主理人派工前须核对前序 step 实际状态与回执。
- 放行前置：step#0 开工前须实跑 `py -3 scripts/check_client_purity.py` 落 gates-open.txt（open-01）；核对 task list 无 tools_task.py/mcp_server.py 并行在途单。
- 文件所有权：写入仅限 envelope `allowed_edit_scope`（14 文件）；**rust_ext/**、db/db_audit_chain.py、check_client_purity.py、三个门禁测试断言本体为禁区（G6 禁改面）。
- 关闭判据 = AC-1..AC-5 全绿 + 证据归档 + 豁免一致性成立。
- 后续演进（parking lot，不阻塞）：GAP#1 方案 b（journal 改 daemon RPC 写）由主理人裁决是否另立单。
