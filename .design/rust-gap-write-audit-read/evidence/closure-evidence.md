# closure-evidence.md — GAP#3-rust（T-1796201799946-e2c41a07）收口证据

- 执行身份: executor-rustgap / executor-rustgap / executor-rustgap（role=executor，legacy_identity_v1）
- 执行日期: 2026-12-02
- 契约: TC-T-1796201799946-e2c41a07 r1，hash sha256:b1ebe0c911e36b9fa470fad101c5987aeb3a416d629c85ccb4047cd5503e27d4（与派工一致）
- 工作区绑定: tb-T-1796201799946-e2c41a07-4baea3ff12c2ea5c（workspace_id=1，instance 4baea3ff12c2ea5c）

## 1. 双 HEAD 登记

| 时点 | HEAD | 说明 |
|---|---|---|
| 开工（claim S0 前） | `0dbcd7e6ae5c906c3e195ec71209df27ec78e0a8` | 与规划依据 HEAD 完全一致，零漂移开工 |
| S0 交付 | `f470662` | step#0 fix 提交 |
| S1 交付 | `70e42d1` | step#1 证据归档提交（全披露绕行，白名单外 evidence 文件，report changes 不列示） |
| S2 收尾 | 本文件入库提交 | closure-evidence.md + ledger 登记（全披露绕行） |

0dbcd7e..70e42d1 区间无第三方并行提交交错（git log --oneline 0dbcd7e..HEAD 仅本单两笔）。

## 2. diff 触面对账（AC-4）

`git diff --stat 0dbcd7e 70e42d1`：

```
 .../evidence/cargo-test-s1.txt                     | 3770 ++++++++++++++++++++
 rust_ext/src/daemon/query_compat_handlers.rs       |   73 +-
 2 files changed, 3840 insertions(+), 3 deletions(-)
```

- 改动仅限 envelope allowed_edit_scope：`rust_ext/src/daemon/query_compat_handlers.rs`（读臂+tests）+ `.design/rust-gap-write-audit-read/**`（证据）。
- `git diff 0dbcd7e 70e42d1 -- rust_ext/src/daemon/fs_handlers.rs` = 0 字节（AC-3 写路径零改动确认）。
- 注册分发面（dispatch.rs / http_server.rs / route_matrix.rs / snapshot_state.rs）零出现；python 侧零出现。
- 工作树内他人 M 文件（AGENTS.md、deliverables/software-company/server_authority_residue_audit.json、rust_ext/src/daemon/task_collab_lifecycle.rs 等）未触碰、未提交。

## 3. S0 实施与验证（AC-1）

- 改动：
  - `is_missing_write_audit_events_table`（:2158）：SqliteFailure base code 粗筛 + 错误消息中表名精确比对（提取 token == `write_audit_events`），不宽匹配任意 no such table。
  - `handle_query_write_audit_events`（:2182，锚点自 :2151 顺移 +31 行，符号名定位无漂移）：prepare 失败分支化——缺表 → `Ok(Value::Array(vec![]))`；其他 prepare 失败 → internal_error 原语义；query_map/收集路径与 limit 校验零改动。
  - 负向单测 `test_query_write_audit_events_missing_table_returns_empty`（:10138）：fresh 内存库不建表，断言 Ok 空集。
- open-01 判别 API 实测定案：rusqlite 0.31 / libsqlite3-sys 0.28（bundled SQLite 3.45.0）对缺表无专用扩展错误码，base code SQLITE_ERROR 映射为 `ErrorCode::Unknown`——错误码只做粗筛，精确判别依赖错误消息表名比对。
- 验证（命令原文）：
  - `CARGO_TARGET_DIR=/c/git_work/cw-tgt-rustgap cargo test --lib write_audit_query_tests` → `test result: ok. 6 passed; 0 failed`（新增 1 + 既有 5 组 basic_and_receipt_expansion / time_bounds / workspace_filter / limit_semantics / readonly_idempotent 全绿）。
  - 家族回归：`cargo test --lib fs_handler` → 64 passed / 0 failed / 1 ignored；`cargo test --lib task_collab` → 229 passed / 0 failed；`cargo test --lib query` → 154 passed / 0 failed。
  - 全量：`cargo test --lib` → **2455 passed / 0 failed / 1 ignored**，exit=0，归档 `evidence/cargo-test-s1.txt`（sha256 = 1fd8ccdc1863fd8564938d1f9e4cf242bd0fb27e4dfd4b3b276d38bd373f326b）。
- step report：S0 req-34df81479915（changes 仅 query_compat_handlers.rs）；S1 req-c92723eeea3a（changes 空数组，源码零改动）。

## 4. 锚点漂移甄别（双 HEAD）

| 符号 | 规划锚点（0dbcd7e） | 收尾实测（70e42d1） | 判定 |
|---|---|---|---|
| handle_query_write_audit_events | :2151 | :2182 | 顺移 +31（前置插入 helper），extend 语义不变 |
| is_missing_write_audit_events_table | —（new） | :2158 | new |
| test_query_write_audit_events_missing_table_returns_empty | —（new） | :10138 | new |
| mod write_audit_query_tests | :9936 | :9977 | 顺移，夹具风格对齐保持 |
| fs_handlers::ensure_write_governance_tables | :3581 | :3581 | 零改动 |
| fs_handlers CREATE TABLE IF NOT EXISTS write_audit_events | :3615 | :3615 | 零改动 |
| fs_handlers 懒建调用点 | :4208/:4475 | :4208/:4475 | 零改动 |

## 5. T2 待放行运维项（AC-2 不豁免）

- **状态：待放行，未执行。** 主理人裁定部署窗口维持冻结（第三方并行会话仍活跃提交，重建/重启权威 daemon 会激活未复评的第三方生产改动），故本 executor **未重建、未重启**权威 daemon。
- 待放行后须补跑（不得由本证据替代或豁免）：
  1. daemon binary 按仓库既有构建流程重建并重启（stale runtime 会产生 method_not_found 伪影）；
  2. `pytest tests/convergence/test_t2_mcp_full_invocation.py::test_all_mcp_tools_no_defect` 全绿，输出归档 `evidence/t2-green.txt`。
- ledger 已如实登记本状态；任务保持 in_progress，等主理人放行部署窗口后补跑 T2 收口。
- 佐证说明：本单改动仅涉读臂行为（缺表→空集），daemon 运行时生效依赖新 binary 部署；未部署前权威 daemon 行为仍是旧 binary（含原缺陷），与 AC-2 的"新构建 binary 并重启"前置完全一致，不存在可提前验证的替代路径。

## 6. 遗留与风险（供 reviewer 重点甄别）

1. open-01 判别依赖错误消息文本（`no such table: write_audit_events` 精确表名比对）——SQLite 消息格式自 SQLite 3.x 长期稳定，但若未来 rusqlite 升级改变错误包装（如 base code 不再是 Unknown / 消息本地化），判别会退回 internal_error（fail-closed，行为安全但修复失效）；建议 reviewer 关注该脆弱面是否接受。
2. `ErrorCode::Unknown` 语义较泛（= base SQLITE_ERROR），粗筛层面不区分缺表与其他 SQL 错误——最终精确性完全落在表名比对，单测已覆盖正向（缺表→空集）与既有错误路径（非缺表 prepare 在全量回归中未触发改动路径）。
3. T2 与 daemon 部署为本单唯一未收口项（见 §5），任务保持 in_progress。
