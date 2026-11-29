# 符号锚定报告（R2）—— daemon-workspace-test-hang

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R2（符号锚定）
- **生成时间**: 2026-11-29 21:10 +0800
- **依据 HEAD**: `e0c1ff3`
- **锚定工具**: callwarden MCP `search_symbols` / `get_symbol` / `get_callers` / `file_symbol_content`；交叉核对手段 = 直接 `Read` 源码行 + `git log -S`
- **追溯映射唯一落点**: 见 [`task-map.md`](./task-map.md)

---

## 0. 锚定方法（本轮先踩坑再立规）

本仓已发生过一次**误锚定事故**：`T-1795911337314-9cb49918` 把 `#[path]` 挂载的**测试子模块名** `task_collab_tests_prerequisites` 当函数符号建 step，`cw symbol` 返回 `Symbol not found`，空跑一轮。本轮据此立三条硬规则，逐条给出本轮实测依据。

### 规则 M1 —— 每个锚点必须有非空 `search_symbols` 返回

本轮反例实测：测试夹具符号**不在代码图里**。

```
cw search_symbols("make_state")                  -> (No output)              # 空
cw search_symbols("probe_test_path_ownership")   -> (No output)              # 空
```

`make_state`（`workspace.rs:4698`）与 `probe_test_path_ownership`（`workspace.rs:4775`）都是 `#[cfg(test)] mod tests` 内的真实函数，**文件里有、图里没有**。

→ **结论：`mod tests` 内的夹具符号一律不得作为 step 的 `target_symbol`。** 需要指向它们时，`target_symbol` 只能写**生产符号**（如 `WorkspaceRegistry::read_conn`），夹具改动以 `target_file` + 文字定位承载。

### 规则 M2 —— 同名限定名可能有两族行号，必须用文件行核对

> **⚠️ 消歧（v2.7）**：本节的「规则 M2」是**锚定纪律编号**（M1/M2/M3 = 三条锚定规则），与 `scope-revision-e7.md` 里已作废的「方案 M2」**毫无关系**。方案的「M2」已统一更名为 **D+**。

本轮实测：`search_symbols("init_conn")` 与 `search_symbols("get_or_init_resources")` 都返回**两条同限定名、不同行号**的记录。

| 记录 | 限定名 | 图报行号 | 文件实读该行内容 | 判定 |
|---|---|---|---|---|
| id 352241 | `c:/git_work/callwarden/rust_ext/src/daemon/workspace.WorkspaceRegistry.init_conn` | 323–333 | `fn propagate_snapshot_to_siblings(` | **陈旧/错挂** |
| id 894734 | `rust_ext/src/daemon/workspace.WorkspaceRegistry.init_conn` | 677–687 | `fn init_conn(conn: &Connection) -> Result<(), rusqlite::Error> {` | **当前正确** |
| id 352279 | `c:/git_work/.../workspace.WorkspaceDaemonState.get_or_init_resources` | 1529–1626 | `fn check_path_owner(` 区域内容 | **陈旧/错挂** |
| id 894778 | `rust_ext/src/daemon/workspace.WorkspaceDaemonState.get_or_init_resources` | 2149–2264 | `pub fn get_or_init_resources(` | **当前正确** |

→ **结论：`c:/git_work/...` 前缀族是旧 revision 的残留行，行号不可信；`rust_ext/...` 前缀族与 HEAD 一致。** 建卡写行号前必须 `Read` 该行确认。本报告下文所有行号均已实读确认。

### 规则 M3 —— 锚定结论要能回指调用链

单点命中不够，必须 `get_callers` 拿到上游，证明这个符号**在待测路径上**。下文每个锚点都附调用者列表。

---

## 1. 锚定总表

| # | 元素 | 判定 | 图 id | 限定名 / 行号（实读确认） | 依据 |
|---|---|---|---|---|---|
| A1 | `WorkspaceRegistry`（含 `conn` / `read_conn` 两把 Mutex） | **reuse** | 894735（其方法命中） | `rust_ext/src/daemon/workspace.WorkspaceRegistry`；结构体 `:584`，`conn: Mutex<Connection>` `:585`，`read_conn: Mutex<Option<Connection>>` `:595` | 已存在，不改结构；只在其中加计时与临界区调整 |
| A2 | `WorkspaceRegistry::read_conn` | **extend** | 894735 | `:702–721` | 图报行号与实读一致 |
| A3 | `WorkspaceRegistry::init_conn` | **reuse** | 894734 | `:677–687`（`busy_timeout=5000` 在 `:678`，`journal_mode=WAL` 在 `:679`） | 候选 H2/H1 的观测点 |
| A4 | `WorkspaceRegistry::open` | **reuse** | — | `:600–614` | 文件型 DB 打开，H1 观测点 |
| A5 | `WorkspaceRegistry::open_in_memory` | **reuse** | 894731 | `:617–625` | 图 id 894731 报 617–625，与实读一致（352238 是陈旧行 268–275） |
| A6 | `validate_owned_path` | **reuse** | 894752 | `:1347` 起；内部 `std::fs::canonicalize` 在 `:1358` | 见 §3 调用链 |
| A7 | `validate_owned_path_any` | **reuse** | 894753 | `:1393` 起；`check_path_owner` 调用点在 `:1406` | `get_callers` 确认 |
| A8 | `check_path_owner` | **reuse** | 894755 | `:1450–1542` | 图报 1450–1542，与实读一致 |
| A9 | `probe_admin_membership` | **extend** | 894757 | `:1652–1699` | 图报行号与实读一致；**这是本轮新发现的候选，定位卡未列** |
| A10 | `get_file_owner_sid` | **reuse** | 894756 | `:1548` 起 | `get_callers` 确认两个调用点 |
| A11 | `WorkspaceDaemonState::get_or_init_resources` | **reuse** | 894778 | `:2149–2264` | 每次 init 打开 5 个文件型 store（见 §4） |
| A12 | 归因证据文件 `docs/evidence/wshang-step0-attribution.md` | **new** | — | 待建 | 本轮新增，不动 `t8r01-*` 原件 |
| A13 | 插桩开关 feature `wshang-probe` | **new** | — | `rust_ext/Cargo.toml` + `workspace.rs` | 见 `contracts.md` C1；**本卡不预先改 Cargo.toml**，若需新增 feature 由 step#0 在 `workspace.rs` 内以 `cfg!(debug_assertions)`/env 开关替代，避免扩白名单 |

> A13 说明：`rust_ext/Cargo.toml` **不在**本卡 target_file 白名单内。若 executor 判断必须新增 cargo feature，**停步回 planner 修订**（见 `contracts.md` 未决项 U-04）。step#0 的默认实现路径是「环境变量开关 + 原子计数，默认零开销」，无需改 Cargo.toml。

---

## 2. 候选 H2 锚点：conn Mutex 排队

### 2.1 关键结构事实（`Read` 实读 `:557–721`）

```
:565  enum ReadGuard<'a> {
:566      Readonly(MutexGuard<'a, Option<Connection>>),
:567      Primary(MutexGuard<'a, Connection>),
:568  }
:702  fn read_conn(&self) -> Result<ReadGuard<'_>, rusqlite::Error> {
:703      if self.db_path == ":memory:" {
:704          return Ok(ReadGuard::Primary(self.conn.lock().unwrap()));   // ← 回退主写连接
:705      }
```

**这条 `:703–705` 是本候选的关键**：`D2 读写分离` 只对**文件型** DB 生效。对 `:memory:` DB，`read_conn()` 直接返回 `Primary(self.conn.lock())`，**读路径仍然排到写连接 Mutex 后面**。

而测试夹具 `make_state()`（`:4698`）用的是 `WorkspaceRegistry::open_in_memory()`（`:4699`）——**即绝大多数 `daemon::workspace::tests` 走的是回退路径**。实测统计：文件内 `open_in_memory()` 出现 59 次、`tempdir()` 出现 77 次、`with_data_root` 56 次，两种模式并存。

### 2.2 D2 读写分离的时间线（这条推翻了定位卡的一部分表述）

```
git log -S "read_conn: Mutex<Option<Connection>>" -- rust_ext/src/daemon/workspace.rs
  -> 3f56282  wip: 保全主仓工作树在途工作（分叉处理前置步骤）  2026-11-26 07:35

git merge-base --is-ancestor 3f56282 HEAD && echo YES   -> YES
```

`docs/evidence/t8r01-*` 的 mtime 是 **2026-11-29 13:06**，晚于 `3f56282`（**2026-11-26 07:35**）三天。

→ **结论：hang 复现时 D2 读写分离已经生效。** 因此定位卡把「测试间共享 conn mutex 排队」列为首要候选，必须以**修正后的形态**成立：不是「D2 没做」，而是 **`D2 对 `:memory:` 分支没有覆盖，回退路径仍串行`**。这是可直接观测的窄命题，不是泛泛的「共享锁排队」。

### 2.3 `read_conn` 的实际调用面（`get_callers` 实测，6 个调用者）

| 调用者 | 限定名 | 调用行 |
|---|---|---|
| `find_adoptable_instance` | `...WorkspaceRegistry.find_adoptable_instance` | 921 |
| `list_workspaces` | `...WorkspaceRegistry.list_workspaces` | 950 |
| `get_workspace_status` | `...WorkspaceRegistry.get_workspace_status` | 985 |
| `get_workspace_by_numeric_id` | `...WorkspaceRegistry.get_workspace_by_numeric_id` | 1009 |
| `count_workspaces` | `...WorkspaceRegistry.count_workspaces` | 1103 |
| `list_mount_mappings` | `...WorkspaceRegistry.list_mount_mappings` | 1160 |

六条与文件内 `grep -n "self.read_conn()"` 的结果（921/950/985/1009/1103/1160）**逐行吻合**，无图外调用者。

---

## 3. 候选 H3 锚点：属主探测的 Windows 调用链（**定位卡未列，本轮新发现**）

### 3.1 完整调用链（`get_callers` 实测，两条独立链路汇于 `check_path_owner`）

```
handle_workspace_register_preferred :2281 ┐
handle_workspace_file_refresh       :2989 ┤
                                          ├→ validate_owned_path :1347 ─(call :1383)┐
                     validate_owned_path_any :1393 ─(call :1406)───────────────────┤
                                                                                    ↓
                                                          check_path_owner :1450–1542
                                                                                    │
                                          ┌─────────────────────────────────────────┤
                                          ↓                                         ↓
                       probe_admin_membership :1487            get_file_owner_sid :1503
                       (CheckTokenMembership)                  (GetNamedSecurityInfo)
```

- `get_callers("check_path_owner")` → `validate_owned_path`（call_line 1383）、`validate_owned_path_any`（call_line 1406）
- `get_callers("probe_admin_membership")` → `check_path_owner`（call_line 1487）**唯一生产调用者**
- `get_callers("get_file_owner_sid")` → `check_path_owner`（call_line 1503）、`probe_path_ownership`（call_line 1730）
- `get_callers("validate_owned_path")` → `handle_workspace_register_preferred`（2281）、`handle_workspace_file_refresh`（2989）

### 3.2 为什么这是强候选

1. **位置对得上**：94 个慢测试里 88 个在 `daemon::workspace::tests`，而这批测试的公共前置动作就是 `register_ws(...)` → `handle_workspace_register_preferred` → `validate_owned_path` → `check_path_owner`。
2. **6 个 `migrate_handler_tests` 也对得上**：`handle_workspace_migrate`（`:2309`）走同一套路径校验。
3. **`check_path_owner` 在 Windows 分支无条件调用两个 Win32 探测，且没有任何缓存**：`probe_admin_membership()` 每次 `AllocateAndInitializeSid` + `CheckTokenMembership` + `FreeSid`；`get_file_owner_sid` 每次 `GetNamedSecurityInfo`。`CheckTokenMembership` 在令牌需要解析组成员时可能触发 LSA 查询，是 Windows 上已知的可观耗时点；LSA 侧若走进程/系统级序列化，正好产生**与测试数同阶的全局串行点**。
4. **`validate_owned_path` 自身还有一次 `std::fs::canonicalize`（`:1358`）**，也是 H1（文件系统 IO）的共同入口。

**这条链路定位卡完全没提**，只列了「conn mutex / Defender 文件锁 / fixture 全局串行点」。补充它是本轮 R2 的实质增量。

---

## 4. 候选 H1 锚点：临时 DB 的文件创建/打开

`get_or_init_resources`（`:2149–2264`，图 id 894778）每次初始化打开 **5 个文件型 store**：

| store | 路径 | 行 |
|---|---|---|
| `SessionStore` | `{data_root}/{ws}/workspace.db` | ~2180 |
| `CasStore`（local） | `{data_root}/{ws}/cas.db` | ~2190 |
| `CasStore`（global） | `{data_root}/global-cas.db` | ~2195 |
| `StagingLog` | `{data_root}/{ws}/staging.log` | ~2215 |
| `ParseRetryLog` | `{data_root}/{ws}/parse_retry.log` | ~2235 |
| `SessionEventLog` | `{data_root}/{ws}/session_events.log` | ~2245 |

每次新开 SQLite 文件还会带 `-wal` / `-shm` 两个伴随文件（`journal_mode=WAL`，`:679`）。→ **单个测试若走 1 次 `get_or_init_resources`，就产生 ≥6 个新文件、≥18 个文件系统对象。**

### 4.1 静态排除：本文件内没有 `static Mutex`

```
grep -n "static \|OnceLock\|OnceCell\|lazy_static\|thread_local" rust_ext/src/daemon/workspace.rs
  -> (无输出)
```

→ **定位卡的候选三「测试 fixture 全局串行点」，在 `workspace.rs` 文件层面被静态排除**。这是 H4 `{confirmed 排除 / 保留为跨文件 open}` 的依据（见 `contracts.md` U-03）。

同时确认测试隔离性：`make_state_with_data_root(tmp.path())`（`:7018–7020`）中 `tmp` 是每个测试各自的 `tempfile::tempdir()`，56 处调用均如此 → **data_root 不跨测试共享**，`global-cas.db` 也就不是跨测试共享文件。

**唯一例外**（须在 step#0 复核，不预设为因）：文件内三处 `std::env::temp_dir()` 使用——`:6386`（属主诊断断言）、`:10284`、`:10360`（`cw-mig-handler-{pid}-{nanos}.db`，含纳秒后缀故路径唯一）。前两者不在 `daemon::workspace::tests` 热路径上，第三者靠纳秒后缀去重。→ 记账为 `open`，不列为候选主因。

---

## 5. 与既有卡的锚定关系（防重复建单）

| 卡 | 状态 | 与本卡关系 |
|---|---|---|
| `T-1795895017560-df957d88`（T8-R-01 定位） | closed | **上游**：产出 `docs/evidence/t8r01-*`，原文写「修复单另立」→ 本卡即该「另立」单 |
| `T-1795911337314-9cb49918`（T6-02 泄漏定位） | closed | **下游、被本卡解锁**：其「未复现」受本 hang 挡住；本卡只产出解锁前提，不复验泄漏（§3 of brief） |
| `T-1795945067436-04adf1c4`（last-gasp） | 进行中 | **并发、文件不相交**：其改动在 `cw_daemon.rs` / `last_gasp.rs` / `mod.rs`；本卡主战场 `workspace.rs`。但**同 worktree**，故 executor 必须 pin baseline + 独立 worktree（`design-gate.md` 异常场景 E5） |

---

## 6. 锚定未完成项

| 编号 | 内容 | 状态 | 阻塞 |
|---|---|---|---|
| U-A1 | 94 个慢测试中，各自走 `:memory:` 回退路径 vs 文件型 DB 的实际条数比例 | `open`（需 step#0 实测，静态统计不可靠，因为同一测试可能两条路径都走） | 阻塞 step#1 的修复形态选择 |
| U-A2 | 本机 `CheckTokenMembership` 单次耗时量级 | `open`（需实测） | 阻塞 H3 判定 |
| U-A3 | `rust_ext/Cargo.toml` 是否需要扩白名单以承载插桩 feature | `assumption: 不需要`（用 env 开关替代）；如需则停步回 planner | 阻塞 step#0 开工 |
