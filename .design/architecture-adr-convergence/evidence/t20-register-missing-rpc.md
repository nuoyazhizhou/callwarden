# 任务 20.1 证据：登记缺失 RPC 独立任务

- 任务：T-1796110768178-3a8e23cc（tasks.md 20.1）
- 步骤：S-1796110768206-3c3982d4
- 日期：2026-12-06
- 变更文件：`docs/design/pyo3-callsite-inventory.md`（+82 行左右）
- 文档 sha256：131ed042fda6dae03c241732fefae4083f104dcde04c8cea7d56eb9cd62dd1c9

## 做了什么

在 `docs/design/pyo3-callsite-inventory.md` 新增 §7「缺失 RPC 独立任务登记（任务 20.1，2026-12-06）」，
按领域把 76 个 A 类（无 drop-in RPC）调用点登记为独立 daemon 任务或明确归属：

- **§7.0 登记原则**（4 条）：先有 RPC（或明确删除路径）后移调用点；随 20.6 `db/` 生产路径删除的
  调用点不新增 RPC；纯计算原语不新增 RPC；删除文件优先于补 RPC。
- **§7.1 独立任务卡 D-INV-01 ~ D-INV-05**：
  - D-INV-01（P0）备份还原 RPC 族：backup_restore.py 7 处 RPC + 4 处纯计算改 Python；
  - D-INV-02（P0）staging log RPC 族：staging_log.py 9 处；
  - D-INV-03（P0）CAS/replicator RPC 族：replicator.py 9 处（含回放解析下沉 daemon）；
  - D-INV-04（P1）查询预算 ADR 二选一：query_budget.py 8 处；
  - D-INV-05（P1）watcher 原生替代：agent_watcher 2 + watcher 1。
  每卡含覆盖调用点（文件:行号）、实现路径、验收门禁、依赖关系。
- **§7.2 76 处归属对账**：A 组 11 + B 组 29 + C 组 28 + D 组 8 = 76，与 §4.1 A 类总数一致。
  C 组（28 处：解析原语 25 + manifest 1 + 审计签名 2）随 20.6 `db/` 生产路径删除，无需 RPC；
  D 组（8 处：daemon_protocol 5 + metrics 2 + cli stats 1）由 20.4/20.5 就地处理。
- **§7.3 与 20.2-20.5 的执行边界**：20.2-20.5 只替换 exists 类与 D 组；A/B 组调用点在 RPC 就绪前
  保留；`server/` 残余 `db/` 直连引用（job_handlers 6 处、job_executor、_mcp_common、tools_workspace）
  作为 20.6「不打开任何数据库文件」门禁的阻塞项一并清零。
- **§5 结论修订**：P0/P1 阻塞项逐条映射 D-INV 编号或 20.6/20.4 归属；解析原语与审计签名两条
  原判定按引用核实结果修订（无需 `parse.*` RPC / 随 `db/` 删除）。

## 核实记录（§7.4）

- `server/` 无 `callwarden.db` 顶层 import；残余 5 文件延迟 import（job_handlers 6、job_executor 1、
  _mcp_common 1、tools_workspace 1）；`cli/` 无 db 引用。
- `server/daemon_protocol.py` 生产 0 引用（仅 2 个测试文件）→ 删除方向确认。
- `db/db_audit_chain.py` 签名原语仅自身 + tests 引用 → 随 `db/` 删除方向确认。

## 验收对照（step 20.1 check_items）

1. `docs/design/pyo3-callsite-inventory.md` 已更新：§7 登记 76 处 missing 调用点的独立任务与归属。✅
2. 无替代 RPC 的调用点各登记为独立 daemon 任务（D-INV-01 ~ 05，按领域分组），并写明
   「实现并验证之后才允许移除对应调用点」（§7.0 原则 1、§7.3）。✅

## 边界说明

- 本步骤只做文档登记（登记 ≠ 派工）；D-INV-01 ~ 05 后续由 Planner 按 ownership 正式拆分、
  绑定 Contract 后才可执行（pre-cutover planner_governance_v1 未声明，不在本任务内创建 daemon 任务）。
- 76 处调用点本身未删除、未替换；20.2-20.5 按 §7.3 边界执行。
