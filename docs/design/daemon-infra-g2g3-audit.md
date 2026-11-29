# daemon 基础设施 G-2/G-3 病灶定位审计

- 卡片：`T-1795922748200-6a86a970`（audit 单，只定位 + 产出修复方案，修复单另立）
- 日期：2026-11-29
- 结论先行：**G-2 原始定性（WAL 陈旧读）被复现实验推翻，真凶是 HTTP dedup 层缓存失败响应；G-3 定性成立（读路径缺过期判定），已活体复现。**

---

## G-2「verdict 写事务读主文件旧状态」→ 定性推翻，真凶：HTTP dedup 失败缓存

### 原始实证（T10 主卡 T-1795837042787-91db8edc，ledger 记录 ⑨）

- verdict.submit 三度报 `E_VERDICT_TASK_NOT_IN_REVIEW`（任务 in_progress），同期 task.status_tree（同一 daemon 同一 store）返回 review、DB 只读连接与 Python IMMEDIATE 事务均读 review。
- 当时定性：tester 收尾报（event 18415）落 WAL 未 checkpoint，verdict 写事务读主文件旧页，autocommit 读路径可见 WAL 新帧——「同 daemon 两读路径相悖」。
- 当时处置：`PRAGMA wal_checkpoint(PASSIVE)`（693/693 帧合并）+ 换新 request_id（…-02）+ 新租约（fencing=2）重提成功。

### 复现实验（本卡执行，`.design/preq/_g2_repro.py`）

模拟 daemon 单连接（WAL + busy_timeout）+ 独立 writer 连接（落 WAL 不 checkpoint），四场景：

| 场景 | daemon 前置状态 | autocommit 读 | BEGIN IMMEDIATE 读 | 相悖？ |
|---|---|---|---|---|
| s1 | 无前置读，writer 已提交 | review | review | 否 |
| s2 | 先读一次，writer 再提交 | review | review | 否 |
| s3 | 挂起未消费游标，writer 提交 | — | review | 否 |
| s4 | 显式读事务挂起（快照钉死） | in_progress（挂起事务内） | review（新事务） | 挂起事务读旧，但新事务正常 |

**结论：单连接 WAL 模式下 autocommit 读与 BEGIN IMMEDIATE 读从不相悖**（s1–s3 全一致）。唯一读旧路径是「显式挂起读事务固定旧快照」（s4），verdict handler 不属该形态（`Transaction::new_unchecked(Immediate)` 每次新事务）。

### 源码定位

verdict handler（`task_collab_verdict.rs`）：`self.conn.lock()` 单连接（`Arc<Mutex<Connection>>`，task_collab.rs `TaskCollabStore::new`）→ `begin_immediate_with_retry`（标准 `BEGIN IMMEDIATE`，task_collab.rs）→ 事务内 `SELECT status FROM tasks`。**单连接 + 新事务，机制上不可能读到「主文件旧状态」。**

真凶在 HTTP dedup 层（`http_server.rs`）：

1. `verdict.submit` / `task.apply` / `task.close` / `lease.acquire` / `task.report` 均在 `PROTECTED_MUTATION_METHODS`（dispatch.rs）。
2. mutation 请求 dispatch 后：`let _ = app.dedup.store_result(&ws, &method, &id, &result);`（http_server.rs）——**无论成功失败都调用**。
3. `store_result` 把 result（含 RPC error 响应）序列化后 `UPDATE http_dedup SET response_json = ?1`——**失败响应被持久化缓存**。
4. 后续同 `request_id` 同 `params_hash` 重试 → `check_and_reserve` 命中 `DedupCheck::Replay(resp)` → **重放缓存的失败响应，不真实执行**；同 request_id 改参数 → `DedupCheck::Mismatch` → `E_REQUEST_ID_REUSE_MISMATCH`。

### 时间线证据（task_events + task_leases 只读核查）

- event 18415（in_progress→review，tester 收尾报提交）：`authoritative_timestamp = 1795849732.81`
- reviewer lease #1（L-9883582c4592adb7，fencing=1）：acquired 1795848351，released 1795852445
- reviewer lease #2（L-d4ad981d74034339，fencing=2）：acquired 1795852449，released 1795852522（verdict #2 成功后）
- verdict #1 失败窗口 ∈ [1795848351, 1795852445]（失败不落 task_events，精确时刻不可锁定）

verdict #2（换新 request_id）在 1795849732 之后立即成功——证明**不存在持久陈旧读**：任务 review 态早已可见，只是 #2/#3 被 dedup 层拦截/重放，未真实执行。

### G-2 定性修正

1. verdict #1 首次拒绝：时序竞争（verdict 到达早于 report 事务提交）或瞬时窗口，读 in_progress 属正确语义；「持久陈旧读」机制不存在（复现实验排除）。
2. 「三度被拒」表象：#2/#3 是 HTTP dedup 重放缓存失败 / MISMATCH 拦截，非真实执行——这正是 T10 披露的「checkpoint 修复一度未被公平测试」的根因。
3. `wal_checkpoint(PASSIVE)` 是安慰剂处置：对单连接读路径无实际作用；verdict #2 成功的真实原因是换了新 request_id。

### G-2 修复方案

| 方案 | 内容 | 风险评估 |
|---|---|---|
| **A（推荐）** | `store_result` 只缓存成功响应：dispatch result 为 RPC error 时不写 `response_json`（保留 First 记录与 params_hash，允许同 request_id 真实重试） | 低。幂等语义变为「成功幂等重放 + 失败可重试」，符合常规幂等重试契约；任务状态在重试间隔内变化后，重试真实执行并得到当下结果。注意 `http_dedup` 表已有 24h 过期清理，无泄漏风险 |
| B | 失败响应也缓存但加短 TTL | 中。需改表结构与清理逻辑，复杂度高收益低 |
| C | mutation 完全不缓存响应，仅保留 InFlight 防并发 | 高。丢失成功重放，客户端超时重试会重复执行 mutation（违背幂等门控初衷） |

建议修复单：**G-2-FIX**（http_server.rs `store_result` 失败不缓存 + 回归测试：mutation 失败后同 request_id 重试真实执行）。

---

## G-3「lease 过期但 lease.status 仍 active」

### 源码定位（task_collab_lease.rs:1915 `handle_lease_status`）

- SQL（:1937-1954）：`SELECT status, ..., expires_at, ... FROM task_leases WHERE workspace_id=?1 AND task_id=?2 [AND role] ORDER BY (status='active') DESC, id DESC LIMIT 1`——按 status 列排序取行。
- 返回（:1991）：`res.insert("status", status)`——**直接返回 DB 行 status 列，无 `expires_at` 与当前时间的比较**。
- 写路径对照：`validate_lease_for_mutation`（task_collab_lifecycle_ops.rs）用权威时钟判 `now > expires_at → E_LEASE_EXPIRED`（fail-closed）。**写路径有过期判定，读路径没有——语义分裂。**

### 活体复现（本卡执行，真实任务库）

`lease.status(task_id=T-1795837042787-91db8edc, role=executor)`：

```
now = 1795945869.70
返回 status = "active"
lease_id = L-f842b6c828c0c343（tester-t10-x4n9q）
expires_at = 1795844589.0  → 已过期 101280 秒（≈28.1 小时）
```

与 ledger 记录 ⑨「tester 的 executor lease 已过期（1795844589）但 lease.status 仍显示 active」完全吻合（同一 lease 同一时刻）——**G-3 定性成立，且当前 daemon 仍在持续复现**。

### G-3 修复方案

| 方案 | 内容 | 风险评估 |
|---|---|---|
| **A（推荐）** | 读路径惰性过期判定：`handle_lease_status` 返回前比较 `expires_at` vs 权威时钟 now，过期则投影 `status="expired"`（只读投影，不改 DB），同时保留 `expires_at`/`released_at` 原始字段供调用方判断 | 低。只读投影变更；写路径（validate_lease_for_mutation）有独立校验不受影响；需核查 lease.status 调用方无「active 即持有」依赖（现有调用方仅观测用途） |
| B | 后台清理任务定期把过期 active lease 置 expired | 中。需后台线程 + 写锁竞争，与单连接 Mutex 架构冲突 |
| C | acquire/release 时顺带清理同 task 过期 lease | 低但覆盖不全（无人 acquire 时永不清理） |

建议修复单：**G-3-FIX**（task_collab_lease.rs `handle_lease_status` 惰性过期投影 + 测试：过期 lease 查询返回 expired 且 DB 行不变）。

---

## 证据文件清单

- 复现脚本：`.design/preq/_g2_repro.py`（G-2 四场景）
- 本文档：`docs/design/daemon-infra-g2g3-audit.md`
- 源码定位：`rust_ext/src/daemon/http_server.rs`（store_result / check_and_reserve）、`dispatch.rs`（PROTECTED_MUTATION_METHODS）、`task_collab_verdict.rs`（写事务读路径）、`task_collab_lease.rs:1915`（G-3）、`task_collab_lifecycle_ops.rs`（写路径过期判定对照）
- 时间线核查：任务库 `task_events`（event 18415/18420/18421）+ `task_leases`（L-9883582c4592adb7 / L-d4ad981d74034339）只读查询

## 修复单建议（入 findings-ledger）

1. **G-2-FIX**：http_server.rs `store_result` 失败响应不缓存（方案 A），附回归测试。
2. **G-3-FIX**：task_collab_lease.rs `handle_lease_status` 惰性过期投影（方案 A），附测试。
