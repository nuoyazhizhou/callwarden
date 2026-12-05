# [ADR-S2] 任务 9 执行证据清单（executor → reviewer 交接载体）

- 任务：T-1796109792551-129f25d4（[ADR-S2] 阶段 2：双库运行语义）
- 交接：executor_ready_for_review → reviewer（independence=required）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 三步交付一览（全部 commit 落 master）

| step | tasks.md | 交付 | commit | evidence 文件 |
| --- | --- | --- | --- | --- |
| #0 S-1796109792563-13530c20 | 9.1 | graph_access.rs 图谱库访问降级层（probe/require_graph 门 E_GRAPH_UNAVAILABLE/禁外键守卫/无跨库事务测试） | 570b180a… | task9-s9.1-graph-access-evidence.md |
| #1 S-1796109792563-1355573c | 9.2 | resolve.rs 别名与 tombstone 解析及来源标记（Live/AliasResolved/终局 Tombstoned/Missing + test_residue marker + check_symbol_refs） | ebd5f02e… | task9-s9.2-resolve-evidence.md |
| #2 S-1796109792563-1355c94c | 9.3 | check_cross_db_sql.py 跨库 SQL 静态扫描门禁（分类动态提取/字面量状态机/豁免登记/exit 1） | 6659df47… | task9-s9.3-cross-db-gate-evidence.md |

精确 commit hash 以 `cw_task_commit_ledger.json` s9.1–s9.3 条目为准。

## 全量验证

- `cargo test --lib daemon::governance_store` 17/17 全绿（9.1 新增 6 + 9.2 新增 4
  + 既有 schema 7）；
- `python scripts/ci/check_cross_db_sql.py --self-test` OK；门禁扫描 3164 字面量/
  豁免 32/未登记违例 0/exit 0；
- `cw refresh`：graph_access.rs / mod.rs / resolve.rs / check_cross_db_sql.py
  逐文件成功。

## 披露（reviewer 关注项）

1. 9.3 B 类豁免（fs_handlers.rs / query_compat_handlers.rs）为**单库时代运行时
   查询遗留**——阶段 2+ 须拆分为两库查询并经 9.2 resolve 归并，登记追踪待办
   交 Planner（Req 4.7 收敛目标，超出 9.3 门禁 scope）；
2. 9.1 禁外键守卫采用 `LAYER_G_*` 静态聚合清单（图谱库无治理表，动态读取会使
   守卫失效）；K/H 同库外键合法不在禁止目标内；
3. 9.2 终局 tombstone reason 依赖 `workspace_aliases` 唯一落点（8.4 应用语义）。

## 交接锚点（provenance）

- step_id：S-1796109792563-1355c94c（末步 9.3）
- report_request_id：req-257fb8b4155b
- evidence-path：`.design/architecture-adr-convergence/evidence/task9-s9.3-cross-db-gate-evidence.md`
