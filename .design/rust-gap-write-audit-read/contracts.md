# contracts.md — GAP#3-rust 契约与设计门禁

- feature: rust-gap-write-audit-read
- R 阶段: R3
- 生成时间: 2026-12-02（蓝图远）
- 依据 HEAD: 0dbcd7e6ae5c906c3e195ec71209df27ec78e0a8

## 契约卡片 C-1：读臂 fail-soft（缺表→空集）

- 目标文件: `rust_ext/src/daemon/query_compat_handlers.rs`
- 目标符号: `handle_query_write_audit_events`（prepare 段，现 :2191-2193）
- 入参: 不变（`conn: &Connection, workspace_id: i64, params: &Value`）
- 出参: `Result<Value, DaemonRpcError>` —— 缺表时 `Ok(Value::Array(empty))`
- 异常路径:
  - prepare 失败且为 SQLite "no such table: write_audit_events"（精确匹配该表名）→ 返 `Ok([])`（读语义：无记录=空集）
  - prepare 其他失败 → 保持 `internal_error`（现状不变，fail-closed）
  - query_map/收集失败 → 保持 internal_error（:2243-2245 现状不变）
- 校验归属: limit<0 invalid_params、limit==0 空结果（:2159-2166 现状不变）
- 测试要点: 新增 fresh 内存库（不建表）→ unwrap Ok 且 == []；既有 4 组单测（basic/time_bounds/workspace_filter/limit_semantics/readonly_idempotent）零回归

## 契约卡片 C-2：收口验证（daemon 重建 + T2 全绿）

- 目标: daemon binary 重建（按仓库既有构建流程）→ 重启 → T2 `test_all_mcp_tools_no_defect` 全绿
- 证据: evidence/t2-green.txt + closure-evidence.md（双 HEAD、diff 触面对账）

## 门禁四件套

### 1) 方案对比（≥2）

**方案 a（采纳）：读 handler prepare 失败识别缺表返空数组**
- 优点：读语义自洽（无表=无记录=空集）；改动一处（读臂内）；对一切缺表来源鲁棒（fresh 库、存量旧库、baseline_backup 旁路恢复库）；读路径零副作用，不改写路径
- 缺点：错误分类上"表缺失"并入"空集"，理论上可能掩盖建表逻辑回归——以精确匹配表名缓解
- 失效模式：若表存在但其他原因 prepare 失败，仍走 internal_error（正确行为，不失效）

**方案 b（否决）：workspace 注册/打开时 ensure 预建治理表**
- 优点：根治缺表状态，读面天然可查
- 缺点：触面大于缺陷本身（动注册/打开路径）；对注册已发生的存量库不生效，需补迁移或 ensure-on-open；baseline_backup 旁路恢复库仍可能缺表（问题重现）；违反最小修复原则
- 失效模式：注册时序/旁路恢复漏建场景，缺陷以另一形态重现
- 否决理由：改写路径+注册路径换一个读面体验缺陷，风险收益不成立；主理人倾向 a 且与实测影响面一致

### 2) 被否决方案理由

见上，方案 b 否决理由已列。另否决"宽匹配任意 no such table 返空"——会吞掉其他表的缺表缺陷，精确匹配表名是硬约束。

### 3) 异常场景矩阵（8 类）

| 场景 | 行为 |
|---|---|
| fresh 库（无表） | 返空集（本单修复目标） |
| 表存在、有数据 | 现状查询行为零变化 |
| 表存在、无匹配行 | 返空集（现状） |
| prepare 其他错误（磁盘/损坏） | internal_error（fail-closed 保持） |
| limit<0 | invalid_params（保持） |
| limit==0 | 空数组（保持） |
| 并行写事务中读 | SQLite 默认锁语义（保持，零改动） |
| 旁路恢复库缺表（baseline_backup） | 返空集（同 fresh 库，方案 a 覆盖） |

### 4) 未决项三态

| # | 项 | 状态 | 说明 |
|---|---|---|---|
| open-01 | rusqlite 缺表判别 API（错误码 vs 消息匹配） | open（阻塞 S1） | 实施者按依赖版本实测定；契约只约束行为；验证：新单测+既有单测零回归 |
| a-01 | 方案 a 为最终取舍 | confirmed | 主理人倾向 + planner 影响面实测一致 |
| a-02 | daemon 重建+重启为 AC-2 前置 | confirmed | 主理人派工明确，部署窗口主理人统筹 |
| a-03 | 实施时 HEAD 可能前移，锚点按符号名定位 | confirmed | 沿先例登记约定 |

## 允许与排除范围

- 允许：rust_ext/src/daemon/query_compat_handlers.rs（读臂 + tests 模块）、.design/rust-gap-write-audit-read/**（证据）
- 排除：rust_ext/src/daemon/fs_handlers.rs 及一切写路径；dispatch.rs / http_server.rs / route_matrix.rs / snapshot_state.rs（注册分发面）；python 侧任何文件；权威审计链

## 回滚

单文件级 git revert/checkout 即回退；无 schema 迁移、无数据变更；daemon 回退到旧 binary 即恢复现状（含原缺陷）。

## 后续 owner

实施：executor（主理人派工）；评审/裁决：reviewer / adjudicator（A' 标准三角色模板）。
