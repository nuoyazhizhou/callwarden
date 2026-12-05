# [ADR-S2] 任务 7 执行证据清单（executor → reviewer 交接载体）

- 任务：T-1796109655764-397e91c8（[ADR-S2] 阶段 2：治理库 schema 与迁移规划）
- 交接：executor_ready_for_review → reviewer（independence=required）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 六步交付一览（全部 commit 落 master）

| step | tasks.md | 交付 | commit | evidence 文件 |
| --- | --- | --- | --- | --- |
| #0 S-1796109655777-3a4245c8 | 7.1 | governance.db schema（五新增表/workspaces 追加列/active 部分唯一索引/唯一性收窄记录） | ebcd3b77b577adc21c4ac05ed39fa77ec5a3f452 | task7-s7.1-schema-evidence.md |
| #1 S-1796109655777-3a448658 | 7.2 | 表分类与迁移阻断检查（design §4.1 四层单源/sqlite_master 对照/fail-closed） | 516fd90acefd4ca5a2cd81db99b130fcec9533a3 | task7-s7.2-classification-evidence.md |
| #2 S-1796109655777-3a44de3c | 7.3 | dedupe_legacy_workspaces 纯函数（CP-20/CP-21） | 78f207911ec1daa301a6fd4d33da0980e5ac99b9 | task7-s7.3-merge-evidence.md |
| #3 S-1796109655777-3a451f78 | 7.4 | 迁移计划呈现与确认门（E_PLAN_NOT_CONFIRMED） | ceccae88697dfffcdcfa5232bebf6115532cb727 | task7-s7.4-plan-report-evidence.md |
| #4 S-1796109655777-3a45ae0c | 7.5 [可选] | 合并计划属性测试（64 场景/64×12 排列） | bd8ad7a7361bd1cc5cd5eea663b42c7ffc2f0081 | task7-s7.5-props-evidence.md |
| #5 S-1796109655777-3a45eafc | 7.6 [可选] | tombstone reason 定点用例 | 64f8de147e922406e21815fbff2cdcbe4ea69608 | task7-s7.6-reasons-evidence.md |

各 evidence 文件与其 report 请求的 evidence-hash 一致（daemon task_evidence_events 为准）。

## 全量验证

- `cargo test --no-default-features --features sqlite-bundled`：**2713 passed / 0 failed**
  （25 个 test target 含 doc-tests）。
- `python scripts/ci/check_migration_freeze.py --mode no-new`：PASS。
- `cw refresh --all`：完成（AGENTS.md 自动同步 3 条规则）。

## adjacent 变更披露（commit 内、changes-json 白名单外，机械接线）

- rust_ext/src/daemon/governance_store/mod.rs（新增，声明 schema）
- rust_ext/src/daemon/mod.rs（`pub mod governance_store;`）
- rust_ext/src/daemon/migration/mod.rs（三次追加 submodule 声明）
- 先例：S1 任务 4.1（e36fee6）/4.7（218e495）同类接线，reviewer 已接受。

## 7.4 用户确认节点状态

迁移计划确认门（Req 17.12）已实现为 `E_PLAN_NOT_CONFIRMED` fail-closed 常量；**真实
迁移执行（任务 8.1/任务 11 前置）仍须用户确认**，本任务只交付确认门本身，不触发迁移。

## 过程披露

- step#3 提交与 step#5 上报期间两次遇并行会话 git index.lock：第一次等待释放；第二次
  确认两遍无 git 进程（Win32_Process 复核）后清除陈旧锁。
- 全量刷新一次成功；AGENTS.md 由 refresh 自动同步（actor: mcp_server_startup）。
