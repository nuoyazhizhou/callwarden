# O-06 验证期技术债收口 — 验收证据

| 项 | 值 |
|---|---|
| task_id | T-1795994945584-2df14b8c |
| 设计工件 | `.design/o06-tech-debt/`（requirements-brief.md R0 / task-map.md R4） |
| 开工 HEAD | `d028e60bb94d3aaaf960b7976f3bab955a52f58b`（与 task-map 基线一致，`git rev-parse HEAD` 实读） |
| workspace | id=1（callwarden），instance `4baea3ff12c2ea5c`，daemon 权威 snapshot_id `41d0c644f6146662`（`workspace.list` 实时投影） |
| 执行身份 | callwarden-alm-executor-hang / cwalm-exec-inst-hang-s0-01 / cwalm-exec-sess-hang-s0-01 / Sage-S2.1-Flash / executor |

## 开工工作树对账（2026-11-30）

`git status --short` 开工实读：已跟踪文件仅一处非本卡改动——

```
 M deliverables/software-company/server_authority_residue_audit.json
```

`git diff` 实读：`scanned_files: 58 → 60`（scanner 产物计数刷新），归属其他会话/流程，**本卡不覆盖、不暂存、不提交**。本卡各步只按白名单精确 `git add -f` 自身文件。

其余均为 untracked（`.design/`、`evidence/` 等），与本卡无关。

## 执行顺序说明

派工建议顺序 #2→#0→#1→#3→#4→#5→#6（daemon 0-based step 索引）。daemon `task.next_step` 权威路由只放行当前步骤（首个 pending），实际领取顺序为 step#0→#1→#2→…。两种顺序均满足 task-map 依赖：step#2（F9 锁）先于 step#3（指纹去重，需共享锁）与 step#4（workspace.rs 串行）完成。

---

## step#0 — C-O6-1 多文件 target_file 白名单分隔符（'+' 并入）

**daemon step_id**：`S-1795994945594-2e8fad40`（step_index 0，fix，handle_task_report）

### 改动

文件：`rust_ext/src/daemon/task_collab_lifecycle.rs`（+3/−3）

```diff
@@ -260,8 +260,8 @@ impl TaskCollabStore {
         // task-owned attribution：report 只能把显式白名单步骤目标写入
         // change_audit。禁止把共享工作树中未声明的 dirty/untracked 文件
         // 静默吸入任务证据；路径必须是相对路径且精确匹配 target_file 的
-        // 逗号或分号分隔白名单（兼容既有 task step 投影格式）。所有记录与
-        // 步骤状态在同一事务提交。
+        // 逗号、分号或加号分隔白名单（兼容既有 task step 投影格式与历史
+        // '+' 连写声明）。所有记录与步骤状态在同一事务提交。
@@ -283,7 +283,7 @@ impl TaskCollabStore
             let allowed: Vec<String> = target_file
-                .split([',', ';'])
+                .split([',', ';', '+'])
```

- `:286`（原行号）split 集合 `[',', ';']` → `[',', ';', '+']`——缺陷修复本体。
- `:263-264` 注释同步（注释描述分隔符集合，与实现保持一致，避免新文档债）。
- `:311`（原行号）`!allowed.iter().any(|item| item == &file_path)` 精确相等**语义未动**——只扩展分隔符集合，不引入前缀/通配。
- `E_CHANGE_PATH_NOT_ALLOWED` 错误码未动。

文件：`rust_ext/src/daemon/task_collab_tests_core.rs`（+208，测试）

新增共用夹具 `plus_sep_fixture(target_file, task_id, session)`（建单 step 任务 + register + claim，`_dir` 保活临时库）与 `plus_sep_change(file_path)` helper，5 个测试：

| # | 测试名 | 断言 |
|---|---|---|
| 1 | `test_task_report_target_file_comma_separated_whitelist` | 逗号声明 `src/a.rs,src/b.rs`，一次 report 带两文件 changes → `review`，change_audit 2 行 |
| 2 | `test_task_report_target_file_plus_separated_whitelist` | **缺陷修复本体**：`'+'` 声明 `src/a.rs+src/b.rs`，两文件 changes → `review`，change_audit 2 行（修复前 allowed 仅整串，必拒） |
| 3 | `test_task_report_target_file_single_regular_name` | 单文件常规名 `src/lib.rs` → `review`（无回归） |
| 4 | `test_task_report_target_file_plus_in_filename_known_limitation` | **已知限制钉**：文件名本身含 `+`（`src/c++.rs`）被拆成 `src/c` 与 `.rs` → `E_CHANGE_PATH_NOT_ALLOWED` |
| 5 | `test_task_report_target_file_plus_whitelist_still_exact_match` | **精确相等负向钉**：`'+'` 声明拆分后，白名单外文件 `src/c.rs` 仍拒（不放宽为前缀/通配） |

### 测试原文

命令（MSVC 隔离构建，`CARGO_TARGET_DIR=%TEMP%/cw_o06_s0_target`）：

```
cargo test --lib daemon::task_collab
```

结果（模块级全绿）：

```
test result: ok. 207 passed; 0 failed; 0 ignored; 0 measured; 2063 filtered out; finished in 47.90s
```

新测试单独复跑（编译缓存命中，2.47s + 1.24s）：

```
running 5 tests
test daemon::task_collab::tests::core::test_task_report_target_file_comma_separated_whitelist ... ok
test daemon::task_collab::tests::core::test_task_report_target_file_plus_in_filename_known_limitation ... ok
test daemon::task_collab::tests::core::test_task_report_target_file_plus_whitelist_still_exact_match ... ok
test daemon::task_collab::tests::core::test_task_report_target_file_single_regular_name ... ok
test daemon::task_collab::tests::core::test_task_report_target_file_plus_separated_whitelist ... ok

test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 2265 filtered out; finished in 1.24s
```

### 已知限制（方案 A 既定代价，测试 #4 钉住）

- 单文件名本身含 `+` 的声明（如 `c++.rs`）会被 split 拆分导致精确匹配失败 → 拒绝。
- 影响面实测（task DB 只读直查 + `git ls-files`，planner R0 复核）：37 行 `+` 声明均为分隔符用法（属 22 个 closed 任务）、0 行单文件名含 `+`、0 行混用分隔符、仓内 0 个 `+` 文件名 → 当前零实际影响。
- 失效模式：未来若出现大量 `+` 文件名，本方案退化 → 届时改显式报错方案（task-map §3.1 step#1 方案对比）。

### 禁区自查

- 未改 `:311` 精确相等匹配语义（测试 #5 钉住）。
- 未动其他校验分支（`file_path` 空值/绝对路径/`..`/盘符检查原样）。
- 未改 `E_CHANGE_PATH_NOT_ALLOWED` 错误码。

### 方案对比（详见 task-map §3.1）

- **方案 A：split 加入 `'+'`（采纳）**——向后兼容 37 行历史声明，四重证据零文件名冲突。
- 方案 B（逗号唯一 + `'+'` 报错）——否决：存量 37 行被永久判死，收益纯理论。

---

## step#1 — C-O6-2 applied_pending_close 死锁诱导豁免

**daemon step_id**：`S-1795994945595-2e969920`（step_index 1，fix，evaluate_next_action_inner）

### 机制（实读）

`next_action.rs` 规则 11 分支（`task_status == "applied"`）内规则 6 先于规则 11：`wait_if_active_lease` 对**任何** active 未过期 lease 返回 WAITING/WAIT。而 applied→close 的 close 动作恰恰要求 adjudicator 持有该 lease——adjudicator 被 next_action 引导去等待自己持有的 lease，永远循环（直接 close RPC 可绕过，上一卡即手工 close 收口）。

### 改动

文件：`rust_ext/src/daemon/task_loop/next_action.rs`（+12/−4，规则 11 分支内）

```diff
     // 规则 11：adjudicator 已接受（applied），可执行最终 close（仍需独立 instance + 真实 lease）。
     if task_status == "applied" {
         // 规则 6 优先于 11：仍有 active 未过期 lease → WAITING/WAIT。
-        if let Some(wait) =
-            wait_if_active_lease(conn, workspace_id, task_id, &task_status, prerequisites.clone())?
-        {
-            return Ok(wait);
+        // C-O6-2 豁免：applied→close 的 close 动作恰恰要求 adjudicator 持有该 lease；
+        // 若对 adjudicator 自己持有的 lease 也返回 WAITING，next_action 会引导其
+        // 等待自己的 lease，永远循环（直接 close RPC 可绕过）。豁免收窄为两条件
+        // 同时成立：task_status=="applied" 且 active lease holder 为 adjudicator；
+        // 非 applied 状态（本分支外）或非 adjudicator holder 时规则 6 原样生效。
+        let lease_holder = active_lease_role(conn, workspace_id, task_id)?;
+        if lease_holder.as_deref() != Some("adjudicator") {
+            if let Some(wait) =
+                wait_if_active_lease(conn, workspace_id, task_id, &task_status, prerequisites.clone())?
+            {
+                return Ok(wait);
+            }
         }
```

**豁免条件说明**：两条件同时成立才豁免——`task_status=="applied"`（分支本身）且 `active_lease_role` 返回的 holder role 为 `"adjudicator"`。此时跳过规则 6 的 WAITING，直接落规则 11 的 `adjudicate_outcome`（READY/ADJUDICATE，phase `applied_pending_close`）。

- `wait_outcome` / `active_lease_role` / lease 过期逻辑**语义未动**；`wait_if_active_lease` 函数本体未动（只在调用点前置 holder 检查）。
- 非 applied 状态的规则 6 等价路径（`resolve_or_block_step` 内 `active_lease_role` 检查）未动。

文件：`rust_ext/src/daemon/task_loop/next_action_test.rs`（+85，测试）

新增共用前置 `setup_applied_base`（task + implementer/adjudicator lineage + task contract + pending step + claim binding），4 个测试：

| # | 测试名 | 断言 |
|---|---|---|
| 1 | `applied_with_adjudicator_lease_yields_adjudicate_not_waiting` | **豁免本体**：applied + adjudicator lease → `READY`/`ADJUDICATE`/`required_role=adjudicator`/`workflow_status=applied_pending_close`，非 WAITING |
| 2 | `applied_with_non_adjudicator_lease_still_waiting` | 反例：applied + implementer lease → 仍 `WAITING`/`WAIT`/`required_role=implementer` |
| 3 | `in_progress_with_adjudicator_lease_still_waiting` | 反例：非 applied（in_progress）+ adjudicator lease → 仍 `WAITING`（规则 6 对非 applied 不变，走规则 7 step 路径） |
| 4 | `applied_without_lease_yields_adjudicate_original_path` | 反例：applied + 无 lease → `READY`/`ADJUDICATE`（原路径不变） |

### 既有测试行为核查

全仓既有测试**无**断言「applied+lease→WAITING」旧行为的用例（`applied` 状态在 next_action_test.rs 中原无 lease 组合覆盖）——无测试须改，无行为变更声明条目。

### 测试原文

命令（MSVC 隔离构建，同 step#0 的 `CARGO_TARGET_DIR=%TEMP%/cw_o06_s0_target`，增量编译）：

```
cargo test --lib daemon::task_loop
```

结果（模块级全绿）：

```
test result: ok. 249 passed; 0 failed; 0 ignored; 0 measured; 2025 filtered out; finished in 8.95s
```

### 禁区自查

- 豁免未放宽到非 applied（测试 3 钉住）。
- 未改 `wait_outcome` / `active_lease_role` 语义（函数本体零改动）。
- 未动 lease 过期逻辑（`active_lease_role` 的 `expires_at > now` 条件原样）。

---

## step#2 — C-O6-3 F9：DAEMON_ENV_LOCK 跨模块共享（test-only）

**daemon step_id**：`S-1795994945595-2e97016c`（step_index 2，fix，DAEMON_ENV_LOCK）

### 改动

文件：`rust_ext/src/daemon/config.rs`（+27/−4）

- `DAEMON_ENV_LOCK` 从 `mod tests` 内私有 static 上移为**模块级 `#[cfg(test)] pub(crate) mod test_env_lock` 内的 `pub(crate) static`**——`IsolatedDaemonEnv`（config tests）与 `TempTaskDbEnv`（workspace tests）共用同一把锁。
- `mod tests` 的 `use std::sync::{Mutex, MutexGuard}` 收敛为 `MutexGuard`（Mutex 移至 mod 内完整路径）。
- 两处 doc comment 写明**不可嵌套获取**约束（Mutex 非重入，嵌套死锁）。

文件：`rust_ext/src/daemon/workspace.rs`（+45/−7，全部在 `mod tests` 内）

- `TempTaskDbEnv` 增加 `_lock: std::sync::MutexGuard<'static, ()>` 字段，`set()` 获取 `config::test_env_lock::DAEMON_ENV_LOCK`，RAII 覆盖 guard 全生命周期。
- doc comment 更新：锁所有权 + 不可嵌套获取约束 + 保留「不用 IsolatedDaemonEnv 本体」的原因说明。
- 新增单测 `temp_task_db_env_and_isolated_env_lock_sequential_no_deadlock`：双向验证两 guard **顺序（非嵌套）**获取不死锁——① TempTaskDbEnv 持锁→drop→直接 lock（模拟 IsolatedDaemonEnv::new）；② 直接 lock→drop→TempTaskDbEnv::set。锁未共享或未释放时对应 lock 永久阻塞（测试超时即 FAIL）。

### 锁所有权说明

| 持有者 | 模块 | 获取点 | 释放点 |
|---|---|---|---|
| `IsolatedDaemonEnv` | config.rs `mod tests` | `new()` | `Drop`（随 guard） |
| `TempTaskDbEnv` | workspace.rs `mod tests` | `set()` | `Drop`（随 guard） |

两 guard 生命周期不重叠（互斥串行）；**均不嵌套获取**（嵌套 = 永久死锁，doc 双向写明）。

### rlib 零残留验证（含一次方案修正）

初版把锁做成**模块级裸 `#[cfg(test)] pub(crate) static`**，`cargo build --lib` 后 rlib `grep -a DAEMON_ENV_LOCK` 出现 **1 次命中**。对照实验定位根因：rustc 的 rmeta 符号名表会记录**模块级 `#[cfg(test)] pub(crate) static` 的名字**（对照 marker `ZZZ_CFG_TEST_MARKER` 同样命中 1 次），而 **`#[cfg(test)] mod` 内部的项不记录**（既有 `IsolatedDaemonEnv` / `TempTaskDbEnv` 结构体名均 0 命中）。据此把锁包进 `#[cfg(test)] pub(crate) mod test_env_lock`，重建后归零。

最终证据（MSVC 隔离构建 `%TEMP%/cw_o06_s0_target`，`cargo build --lib` 后实测）：

```
rlib DAEMON_ENV_LOCK count: 0
debug\callwarden_core.dll DAEMON_ENV_LOCK count: 0
```

（cdylib 即生产 Python 加载单元，同样零残留。）

### 测试原文

```
cargo test --lib daemon::config
test result: ok. 27 passed; 0 failed; 0 ignored; 0 measured; 2248 filtered out; finished in 0.03s

cargo test --lib daemon::workspace
test result: ok. 187 passed; 0 failed; 0 ignored; 0 measured; 2088 filtered out; finished in 8.74s
```

（含既有 `test_apply_env_overrides_task_db` 全绿；workspace 187 ≥ 上一卡基线 185。）

### 禁区自查

- 未改 `IsolatedDaemonEnv` 语义（仅锁来源路径变为共享 mod；save/remove/set 行为原样）。
- 未引入生产可见的锁（`#[cfg(test)]` 双层门控 + mod 内包裹，rlib/cdylib 实测零残留）。
- 未引入 OnceLock 指纹缓存（U-08 否决面，未触碰）。

---

## step#3（S-1795994945595-2e973948 / C-O6-4）：DaemonState::default() 指纹 2→1 去重 + :198 注释订正

### diff（hunk 级，仅 dispatch.rs）

1. **:198-199 字段注释订正**——「sha256 of task_db realpath + size」O(1) 表述删去，改为与实现一致的 O(size) 全量内容哈希：

```diff
-    /// task 数据库指纹（sha256 of task_db realpath + size），用于客户端校验 authority 一致性。
+    /// task 数据库指纹：sha256(主库与 -wal 的规范路径、存在标志、长度与全文件
+    /// 内容)，O(size) 全量内容哈希（C-O6-4 注释订正，与
+    /// `task_db_fingerprint_from_env` 实现一致），用于客户端校验 authority 一致性。
```

2. **default() 去重**——指纹恰好算一次，authority 从算出的指纹构造：

```diff
 impl Default for DaemonState {
     fn default() -> Self {
+        // C-O6-4：O(size) 全量指纹在此**恰好计算一次**，authority 从算出的
+        // 指纹构造（pin 短路语义见 `authority_id_from_fingerprint`），
+        // 消除 unpinned 态下 authority 派生内 + 字段各哈希一次的
+        // 2×O(size) 启动成本（1.6 GiB 库实测单次 30–60 s）。
+        let (authority_id, task_db_fingerprint) = authority_and_fingerprint_from_env();
         Self {
             ...
-            authority_id: authority_id_from_env(),
+            authority_id,
             transport: transport_from_env(),
-            task_db_fingerprint: task_db_fingerprint_from_env(),
+            task_db_fingerprint,
```

3. **辅助函数拆分**（pin 短路逻辑单份化，`authority_id_from_env` 保留为薄委托）：

```rust
pub fn authority_id_from_env() -> String {
    let fingerprint = task_db_fingerprint_from_env();
    authority_id_from_fingerprint(&fingerprint)
}

fn authority_id_from_fingerprint(fingerprint: &str) -> String {
    // pin 短路 + <host>/<platform>/<user>/<fp> 派生，逐位同原实现
}

fn authority_and_fingerprint_from_env() -> (String, String) {
    let fingerprint = task_db_fingerprint_from_env();  // 恰好 1 次
    let authority = authority_id_from_fingerprint(&fingerprint);
    (authority, fingerprint)
}
```

结构证据：`default()` 体内对指纹的获取恰好一次（经 `authority_and_fingerprint_from_env`），该辅助内部 `task_db_fingerprint_from_env()` 恰好 1 次调用——由新增结构断言测试 `default_fingerprint_source_appears_exactly_once_structurally` 用 `include_str!` 源码级固定。

### 行为等价测试原文（新增 3 个，持共享 env 锁）

```
cargo test --lib daemon::dispatch::tests::default_ -- --test-threads=1
test daemon::dispatch::tests::default_authority_and_fingerprint_match_env_derived_pinned ... ok
test daemon::dispatch::tests::default_authority_and_fingerprint_match_env_derived_unpinned ... ok
test daemon::dispatch::tests::default_fingerprint_source_appears_exactly_once_structurally ... ok
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 2275 filtered out; finished in 0.01s
```

- `default_authority_and_fingerprint_match_env_derived_unpinned`：无 pin 时 `default()` 两字段与 `task_db_fingerprint_from_env()` / `authority_id_from_env()` 逐位一致，且 authority 以指纹结尾（派生格式不变）。
- `default_authority_and_fingerprint_match_env_derived_pinned`：pin 态 authority 用 pin 值（短路语义不变），fingerprint 字段仍与独立派生一致。
- 测试环境：临时小 task DB（`TempTaskDbEnvGuard`）+ 共享 `DAEMON_ENV_LOCK`（C-O6-3 锁），防 60s watchdog 与跨模块 env 竞态。

### 模块全绿

```
cargo test --lib daemon::dispatch
test result: ok. 101 passed; 0 failed; 0 ignored; 0 measured; 2177 filtered out; finished in 0.70s
```

（既有 98 个测试不降，新增 3 个等价/结构测试；契约「dispatch 62 测试不降」满足。）

### 禁区自查

- 未改指纹算法与 authority_id 派生格式（`<host>/<platform>/<user>/<fingerprint>` 逐位不变，等价测试断言）。
- 未改 pin 短路语义（pin 态哈希 1 次供字段 + authority 用 pin 值，与改前一致；unpinned 2→1）。
- 未动 `task_db_fingerprint_from_env` 实现（:3093-3148 原样）。
- 未引入 OnceLock/全局缓存（U-08 否决面，未触碰）。

---

## step#4（S-1795994945595-2e9760bc / C-O6-5）：wshang_probe 整体移除

### 删除清单（workspace.rs，共 -292 行）

1. **模块体**（原 :580-836）：`WSHANG_PROBE` 注释块 + `pub mod wshang_probe` 全部代码——
   6 类目常量（CONN_LOCK/FS_OPEN/OWNER_CANON/OWNER_ADMIN/OWNER_SID/OTHER）、
   STATE/CNT/TOT/MAX/DUMPER/NESTED_AT_ENTRY 静态量、DEPTH thread_local、
   `enabled()`（含 `CALLWARDEN_WSHANG_PROBE` env 读取）、`start_dumper()`
   （后台输出线程）、`dump()`（JSON 落盘/stderr）、`depth()`、`ForcedTimer`、`Timer`。
2. **14 个调用点及其专用注释**（原行号）：
   :859-860（open）、:878-879（open_in_memory）、:940-941（init_conn）、
   :968-969（read_conn 内存库分支）、:973-974+976+978（read_conn 锁计时/drop/fs_open）、
   :990（read_conn _t_relock）、:1629-1630（validate_owned_path）、
   :1670-1671（validate_owned_path_any）、:1828-1829（get_file_owner_sid）、
   :1934-1935（probe_admin_membership）、:2370-2373（WorkspaceDaemonState::new）、
   :2390-2394（with_data_root）、:2481-2484（get_or_init_resources）。

### 保留确认

- **D+ 修复本体 `base_for_test_or_prod`（现 :2053-2088）原样保留**——#[cfg(test)]
  占位分支 + #[cfg(not(test))] 走 `DaemonState::default()`，hang 修复语义零改动。
- docs/evidence/ 历史证据（探针归因表等）只读未删。

### 源码零残留

```
grep -rn wshang_probe rust_ext/src/   → 0 命中
grep -rn CALLWARDEN_WSHANG rust_ext/src/  → 0 命中
```

### 产物核验（MSVC 隔离构建 `%TEMP%/cw_o06_s0_target`）

```
$ cargo build --lib    # Finished dev profile（重建时间戳 2026-11-30 15:17:50）
$ grep -a -o wshang_probe .../debug/libcallwarden_core.rlib | wc -l
0                       # 基线实测 143（OPEN-3「143 存疑」就此闭合）
$ grep -a -o wshang_probe .../debug/callwarden_core.dll | wc -l
0
```

### 模块全绿

```
cargo test --lib daemon::workspace
test result: ok. 187 passed; 0 failed; 0 ignored; 0 measured; 2091 filtered out; finished in 7.45s
```

（≥ 上一卡基线 185，无新增 #[ignore]。）

### 禁区自查

- 只删插桩行与模块本体；read_conn / init_conn / 属主探测业务语义零改动
  （canonicalize、Connection::open_with_flags、CheckTokenMembership 等调用原样）。
- D+ 分支未动；docs/evidence 未改（本文件为各 step 追加，不改历史段落）。

---

## step#5（S-1795994945595-2e978768 / C-O6-6）：ac-map.md 冻结名勘误（v2.7）

### 勘误 diff（纯文档，零源码变更）

`.design/daemon-workspace-test-hang/ac-map.md` 三处：

1. **头部元数据**：AC 版本链追加 ~~v2.6~~ → **AC-v2.7（当前有效）**；新增
   「v2.7 修的一处」摘要行；生成时间行补勘误时间戳 2026-11-30 15:19 +0800。
2. **§0septies 判据落法（原 :294）**：验收命令测试名
   `test_task_db_fingerprint_contract` → `task_db_fingerprint_is_nonempty_hex_when_env_set`。
3. **§1.3 AC-1-7 行（原 :463）**：L3 串行命令测试名同上更正，判据文字
   （must PASS / L3 缺失判 FAIL / 并行允许 skipped）原样保留。
4. **新增「v2.7 勘误」节**（§0septies 末）：原冻结名原值引用 + 更正理由
   （该名从未存在于任何提交，实读 workspace.rs 实际测试名）+ 更正时间与执行者。

### 验证

```
$ grep -n 'test_task_db_fingerprint_contract' .design/daemon-workspace-test-hang/ac-map.md
10:- **v2.7 修的一处**：... `test_task_db_fingerprint_contract` 从未存在 ...
309:- **原冻结名（原值引用）**：`test_task_db_fingerprint_contract`——...
（仅出现在勘误「原值引用」语境，符合验收③）

$ git status --short   # 仅 ac-map.md 被改（另一 M 为其他会话在途文件，未触碰）
 M .design/daemon-workspace-test-hang/ac-map.md
```

历史版本（v1-v2.6 变更摘要、v2.4/v2.5/v2.6 各节原文）零改动。

---

## step#6（S-1795994945595-2e97b1fc / C-O6-7）：全量回归收口

### 全量结果（完整日志：`%TEMP%/wshang/o06_s6_full_suite.log`）

```
$ cargo test --lib
running 2278 tests
...
test result: ok. 2277 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 76.84s
exit=0
```

- **filtered out == 0** ✓（结果行原文：`0 filtered out`）
- **failed == 0** ✓
- **计数闭合**：passed 2277 + failed 0 + ignored 1 == collected 2278（`running 2278 tests`）✓
- **exit 0** ✓

### 60s watchdog 计数

```
$ grep -c 'has been running for over 60 seconds' %TEMP%/wshang/o06_s6_full_suite.log
0
```

（上一卡已清零，本卡未回退。）

### 宿主负载说明与墙钟对比

- 跑前采样：无 cargo/rustc 进程在跑；内存 8.63 GB 可用 / 31.37 GB 总量（Get-CimInstance Win32_OperatingSystem）。
- 本卡全量墙钟 **76.84s**（默认 test-threads），上一卡 closed 基线（HEAD 0594d07 时代）**209.39s**（`--test-threads=16`）——**同阶或更优**。收益来源：wshang_probe 关闭态开销移除、default() 指纹 2→1（生产/部分测试路径）、宿主档位（无争用窗口）。

### 六步验收结论汇总

| step | AC | 结论 | 提交 | 证据指针 |
|---|---|---|---|---|
| #0 | C-O6-1 target_file 白名单 `+` 分隔符 | **PASS** | `1a1c2b6` | 本文件 step#0 段（5 测试，daemon::task_collab 207 passed） |
| #1 | C-O6-2 applied_pending_close 豁免 | **PASS** | `4844632` | 本文件 step#1 段（4 测试，daemon::task_loop 249 passed） |
| #2 | C-O6-3 F9 锁共享 | **PASS** | `c4845e0` | 本文件 step#2 段（config 27 + workspace 187 passed；rlib/cdylib DAEMON_ENV_LOCK == 0） |
| #3 | C-O6-4 default() 指纹 2→1 + 注释订正 | **PASS** | `145d0a9` | 本文件 step#3 段（等价测试 3 个；dispatch 101 passed） |
| #4 | C-O6-5 wshang_probe 移除 | **PASS** | `8dec861` | 本文件 step#4 段（源码/rlib/cdylib == 0，基线 143；workspace 187 passed） |
| #5 | C-O6-6 ac-map 冻结名勘误 v2.7 | **PASS** | `f32ff90` | 本文件 step#5 段（旧名仅存于勘误原值引用） |
| #6 | C-O6-7 全量收口 | **PASS** | 本提交 | 本段（2277/0/1，filtered 0，watchdog 0，76.84s） |

### 红线自查

- 未做指纹算法语义变更（step#3 仅去重调用，字段值逐位不变，等价测试固定）。
- 未重验内存泄漏、未对 T6-02 泄漏下任何结论。
- 全量无新 fail（0 failed），无「与本项目无关」豁免情形。
