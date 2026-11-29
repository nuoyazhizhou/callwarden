# wshang step#1 —— D+ 最小修复与验收（T-1795956932379-8a5cda68）

- **step**: #1 `fix`，契约 C3（AC-v2.6）
- **执行**: `callwarden-alm-executor` / `cwalm-exec-inst-wshang-s0-01` / `cwalm-exec-sess-wshang-s0-01`
- **租约**: `L-b6e76cb4f274f878`（fencing=2）
- **白名单**: 仅 `rust_ext/src/daemon/workspace.rs`（`dispatch.rs` / `snapshot_state.rs` / `Cargo.toml` 未动）

---

## 1 改了什么（D+：`#[cfg(test)]` 构造函数兜底，测试侧 0 次哈希）

### 1.1 新增私有辅助 `base_for_test_or_prod()`

位置：`impl WorkspaceDaemonState` 内（`new()` 之前），非 `mod tests` 内。

```rust
#[inline]
fn base_for_test_or_prod() -> DaemonState {
    #[cfg(test)]
    {
        DaemonState {
            start_time: Instant::now(),
            schema_version: super::SCHEMA_VERSION,   // 注意：impl 内用一层 super
            pid: std::process::id(),
            task_collab_store: None,
            authority_id: "test-authority".to_string(),   // 必须非空
            transport: "named-pipe".to_string(),
            task_db_fingerprint: String::new(),
            task_loop_control: None,
            build_flights: Arc::default(),
        }
    }
    #[cfg(not(test))]
    {
        DaemonState::default()   // 生产路径完全不变
    }
}
```

### 1.2 两个构造函数各改一行

| 函数 | 原 | 现 |
|---|---|---|
| `WorkspaceDaemonState::new` | `base: DaemonState::default()` | `base: Self::base_for_test_or_prod()` |
| `WorkspaceDaemonState::with_data_root` | `base: DaemonState::default()` | `base: Self::base_for_test_or_prod()` |

**覆盖范围**：两条入口合计 83 处测试夹具
（`make_state()` 27 走 `new`，`_with_data_root()` 50 + `_with_file_registry()` 6 走 `with_data_root`），
外加 `snapshot_state.rs` 经 `with_data_root` 间接构造的测试 —— **`cfg(test)` 对整个 lib crate 的 test 构建生效，故一处改动全覆盖**。

### 1.3 为什么改构造函数而不是改夹具

只改 `workspace.rs` 的 `mod tests` 夹具，**覆盖不到** `snapshot_state.rs` 的
`make_cold_load_fixture`（它直接调生产构造函数）。A/B 实测该测试同样付 2 次哈希
（默认 env 74.45 s vs `CW_DAEMON_AUTHORITY_ID=probe` 34.69 s，比值 0.466 ∈ [0.4,0.6]），
故必须落在构造函数内部。见 step#0 证据 §11.1。

---

## 2 AC-1-9：占位值声明（MASKING 警告）

**测试构建下**（`cfg(test)`），`WorkspaceDaemonState::new` / `with_data_root` 不再走
`DaemonState::default()`，因此这两个字段为固定占位值：

| 字段 | 占位值 | 说明 |
|---|---|---|
| `authority_id` | `"test-authority"` | **必须非空**：`task_loop/preflight.rs` 与 `promotion.rs` 有 `authority_id.is_empty()` 的 fail-closed 检查，空串会改变测试路径 |
| `transport` | `"named-pipe"` | 与 `dispatch.rs` 的 `mod tests::make_state()` 先例一致 |
| `task_db_fingerprint` | `String::new()`（空串） | 与 `dispatch.rs` / `http_server.rs` 先例一致 |

> ⚠️ **依赖这两个字段真实值的测试，必须显式构造，或走 AC-1-7 的契约测试。**
> 否则会出现「测试通过但没测到真实指纹逻辑」的静默失效。

**AC-1-7（防 MASKING 的补偿）**：因为 83 处夹具不再覆盖指纹路径，
新增 `task_db_fingerprint_is_nonempty_hex_when_env_set` 直接调 `DaemonState::default()` 守住契约。

---

## 3 AC-1-7：指纹契约测试（三层）

位置：`workspace.rs` 的 `mod tests` 内（白名单内）。

| 层 | 设计 | 作用 |
|---|---|---|
| **L1** | `TempTaskDbEnv` RAII 守卫设 `CW_DAEMON_TASK_DB` → `tempfile::NamedTempFile`（1 字节级），drop 时恢复原值 | 若指向 ambient 真实库，本测试自己要哈希 1.6 GiB（30–60 s），**反而会撞 libtest 的 60 s watchdog** |
| **L2** | 指纹为空串 → `eprintln!` 说明原因后 `return`，**不 assert** | 并行套件里 `config.rs::IsolatedDaemonEnv` 会 `remove_var("CW_DAEMON_TASK_DB")` 并清 `HOME`/`USERPROFILE`，导致解析回退到不存在的路径。**并行运行永不 FAIL** |
| **L3** | 断言 `len() == 64` 且全 `is_ascii_hexdigit()` | **验收必跑项**：`--exact --test-threads=1` 时必须走此分支 |

**L3 实跑证据（本轮实测，命令与输出原文）**

```bash
# 经 cargo（推荐，team-lead 指定形态）：
cargo test --lib -- --exact \
  daemon::workspace::tests::task_db_fingerprint_is_nonempty_hex_when_env_set \
  --test-threads=1
```

```
running 1 test
test daemon::workspace::tests::task_db_fingerprint_is_nonempty_hex_when_env_set ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2264 filtered out; finished in 0.00s
```

**`--nocapture` 下无 `[AC-1-7] skipped` 行** ⇒ 走的是 L3 严格断言（真 assert），不是 grace-skip ✔

> **如果这里出现 `skipped: env raced`**，说明 L2 生效 ⇒ 要排查串行时为何仍拿到空串
> （最可能是 `CW_DAEMON_TASK_DB` 没设成功）。本轮未出现该行。

---

## 4 AC-1-8：`#[cfg(test)]` 隔离验证（三条机器判据）

### ① `cargo build --lib` 成功
```
warning: `callwarden-core` (lib) generated 188 warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 16s
```

### ② 非 test 产物**不得**含占位字面量

**实际执行的完整命令原文**（无通配、含实际路径；本机该 rlib 文件名**不带 hash 后缀**，如实登记）：

```bash
# ① 目标判据：应为 0
grep -ac "test-authority" \
  /c/Users/wanpi/AppData/Local/Temp/cw_wshang_target/debug/libcallwarden_core.rlib
# → 0

# ② 若 ① 非 0，用下面这条看具体匹配了什么（相邻上下文）
grep -ao "test-authority[^\"]*" \
  /c/Users/wanpi/AppData/Local/Temp/cw_wshang_target/debug/libcallwarden_core.rlib | head
# → （无输出，因为 ① 为 0）
```

结果：**`0`** ✔

> **路径形态差异（如实登记）**：team-lead 预期路径形如
> `libcallwarden_core-<hash>.rlib`，但本机实测为 `libcallwarden_core.rlib`（**无 hash 后缀**）。
> `ls` 实测全目录只有这一个 `.rlib`。故命令里写的是实际路径，不是通配。

**正向对照（防「0 命中 = grep 坏了」）**：

| 搜索串 | `grep -ac` | 来源 |
|---|---|---|
| `callwarden` | **110410** | 符号名，遍地都是 ⇒ grep 能检出 |
| `cli-bridge` | **1** | 生产 doc comment（`dispatch.rs:196`） |
| `named-pipe` | **1** | **同一处 doc comment**（非占位块） |
| **`test-authority`** | **0** | 只在 `#[cfg(test)]` 块里 |

**差异对照的意义**：`cli-bridge` 与 `named-pipe` 同在 `dispatch.rs:196` 的 doc comment 中，
二者均命中 1，而 `test-authority` 为 0 —— 证明 `named-pipe` 的 1 次命中来自**doc 元数据**，
**不是** `cfg(test)` 占位块漏编。⇒ ② 真通过。

> **一处如实登记**：本轮 `grep -c`（无 `-a`）在该 rlib 上返回 `496769`（未出现
> `Binary file matches`），但 team-lead 警告的两种假通过形态在其它 `.rlib` 上仍可能发生。
> **纪律不变：AC-1-8 ② 一律用 `grep -ac`。**

### ③ test 分支编译通过 + 目标模块全绿

**按 team-lead 补充口径**（step#1 不要求重跑全量，那是 step#3 的事）：

```bash
# ③a test 分支必须编译 —— cargo build 抓不到 #[cfg(test)] 内的语法错
cargo test --lib --no-run
# → Finished `test` profile [unoptimized + debuginfo] target(s) in 0.58s
#   Executable unittests src\lib.rs (...callwarden_core-16f1a904f00db96a.exe)

# ③b 目标模块全绿
cargo test --lib daemon::workspace -- --test-threads=16
# → running 186 tests
#   test result: ok. 186 passed; 0 failed; 0 ignored; 0 measured; 2079 filtered out; finished in 8.88s
```

> **为什么 ③a 不可省**：`cargo build --lib` 只编 `#[cfg(not(test))]` 分支；
> 若 `#[cfg(test)]` 分支有语法错，只跑 build 发现不了，会拖到 step#2 才炸。

**另附全量实跑**（已执行，超出本 step 要求，供 step#3 直接引用）：

```
test result: ok. 2264 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 72.81s
rc=0
```

---

## 5 D+ 效果实测（AC-2-1 预演，非本 step 验收项）

### 5.1 模块级（`cargo test --lib daemon::workspace -- --test-threads=16`）

| 指标 | step#0 baseline | **step#1 D+ 后** | 变化 |
|---|---|---|---|
| 墙钟 | 1246.26 s | **8.88 s** | **140×** |
| `over 60 seconds` 计数 | **94** | **0** | **清零** ✔ |
| passed | 185 | 186（+AC-1-7） | — |
| 闭合 | 185+2079=2264 | 186+2079=**2265** | ✔ |
| failed | 0 | 0 | — |

日志：`docs/evidence/wshang-step1-module-after.log`

### 5.2 全量（`cargo test --lib`）

| 指标 | step#0 baseline | **step#1 D+ 后** | 变化 |
|---|---|---|---|
| 墙钟 | 3730.26 s | **72.81 s** | **51×** |
| `over 60 seconds` 计数 | **147** | **0** | **清零** ✔ |
| passed / ignored / filtered | 2263 / 1 / 0 | 2264 / 1 / **0** | ✔ |
| 闭合 vs collected | 2264 / 2264 | **2265 / 2265** | ✔ |
| rc | 0 | 0 | — |

日志：`docs/evidence/wshang-step1-full-after.log`

### 5.3 AC-v2.5 三条件合取（逐条）

| 条件 | 模块级 | 全量 |
|---|---|---|
| ① `grep -c "over 60 seconds"` == 0 | **0** ✔ | **0** ✔ |
| ② `grep -c "^test result:"` ≥ 1 | 1 ✔ | 1 ✔ |
| ③ `passed+failed+ignored+filtered == collected` 且 `filtered==0` | 2265==2265，filtered 2079（模块级过滤属正常）✔ | 2265==2265，**filtered 0** ✔ |

> 模块级的 `filtered 2079` 是**模块过滤**（只跑 `daemon::workspace`），不是 skip；
> 全量 `filtered 0` 才是 AC-3-1 的判据。

### 5.4 单测级对照（4 个原慢测试）

| 测试 | step#0（ambient） | **D+ 后** | 倍率 |
|---|---|---|---|
| `test_backup_missing_output_path_param` | 393.90 s | **0.09 s** | **4377×** |
| `test_backup_creates_valid_db_file` | 131.52 s | **0.14 s** | 939× |
| `test_connect_assigns_increasing_epoch` | 119.65 s | **0.40 s** | 299× |
| `test_migrate_dry_run_returns_report_without_writes` | 113.33 s | **0.00 s** | — |

> 单测倍率（数百至数千倍）**不能外推到套件**：套件里还有 100+ 个不做哈希的测试在稀释。
> 套件级实测 140×（模块）/ 51×（全量），已远超 AC-2-2 的参考阈值，但**降幅不参与判决**。

---

## 6 AC-1-1 / AC-1-2 / AC-1-3 自查

| AC | 判据 | 结果 |
|---|---|---|
| **AC-1-1** 改动与主因对应 | 主因 H5（夹具构造期全量哈希）→ 允许锚点：`workspace.rs` 的 `new` / `with_data_root` | ✔ 只改这两行 + 新增一个私有辅助 |
| **AC-1-2** 不减小覆盖面 | 不删测试、不加 `#[ignore]`、模块级 passed ≥ 185 | ✔ **新增 1 个测试**（186），`#[ignore]` 数不变，passed 185→186 |
| **AC-1-3** 白名单干净度 | 仅白名单文件被改 | ✔ 代码仅 `workspace.rs`；`dispatch.rs`/`snapshot_state.rs`/`Cargo.toml` 零改动 |

---

## 7 残余与设计说明

### 7.1 真实残余（3 条）

1. **生产启动未改善**：D+ 只让测试免付哈希；生产 daemon 启动仍付 2 次（本机 1.6 GiB ≈ 60–75 s）。
   该收益需改指纹算法（O(size)→O(1)），已登记 **O-06**，本卡不做。

2. **`#[cfg(test)]` 分支的排除只能靠 AC-1-8 ② 间接证明**，无编译期断言。
   **判定（team-lead）：可接受。** Rust 无「断言某代码未编入」的原生机制；
   而 AC-1-8 ② 附带了**正向对照**（见 §4.2），比单纯 0 命中强得多。

3. **`TempTaskDbEnv` 不持 `DAEMON_ENV_LOCK`，可能污染 `config.rs` 的 env 测试**（真实竞态）

   **机制**：`TempTaskDbEnv::set` 用 `std::env::set_var`（**进程级**），而 libtest 默认
   **多线程同进程**跑测试。`config.rs` 的 `test_apply_env_overrides_task_db` 在自己的
   `env.set("CW_DAEMON_TASK_DB", …)` 与 `assert_eq!(cfg.task_db_path, …)` 之间
   **假设该 env 不被他人改动**：

   ```rust
   // config.rs::tests::test_apply_env_overrides_task_db
   let env = IsolatedDaemonEnv::new();                    // ← 拿 DAEMON_ENV_LOCK
   env.set("CW_DAEMON_TASK_DB", "/home/user/.callwarden/callwarden.db");
   let mut cfg = DaemonConfig::default();
   cfg.apply_env_overrides().unwrap();
   assert_eq!(cfg.task_db_path, PathBuf::from("/home/user/…/callwarden.db"));  // ← 窗口终点
   ```

   而本卡的 AC-1-7 测试：

   ```rust
   let _env = TempTaskDbEnv::set(tmp.path());   // ← 不拿 DAEMON_ENV_LOCK！
   let state = DaemonState::default();
   // _env drop 时恢复
   ```

   **若本测试的 `set` 落进 config.rs 的 `set` 与 `assert` 之间 ⇒ config.rs 断言读到临时路径 ⇒ FAIL。**

   | 项 | 说明 |
   |---|---|
   | 方向 | **我们污染别人**（不是别人清空我们 —— 后者由 L2 grace-skip 自保） |
   | 概率 | 低（要求两测试在毫秒级窗口重叠；16 线程 / 2265 测试） |
   | 检测签名 | step#3 全量跑若出现 `config.rs` env 测试**间歇性**失败，即此签名 |
   | 为何不能修 | `DAEMON_ENV_LOCK` 是 `config.rs` 的 `mod tests` **私有项**，且 `config.rs` 不在本卡任何 step 的 `target_file` 内 |
   | 缓解 | **只有「降低概率」，无消除手段**。L2 只保本测试自身不 FAIL，阻止不了它污染他人 |

   > **本卡的存在意义就是消灭这类跨测试污染，故必须登记为真实残余，不能写成「设计正确」。**
   > （本条由 team-lead 顺着我「`std::env` 是进程级」的纠正进一步查出 —— 比我最初的判断更具体。）

### 7.2 已澄清：不是残余

4. **L2 grace-skip 本轮未被触发 ⇒ 这恰好说明 L1 工作正常。**
   L1 的 `TempTaskDbEnv` 成功把 `CW_DAEMON_TASK_DB` 指向临时文件，因此
   `task_db_fingerprint_from_env()` 走 `CW_DAEMON_TASK_DB` 分支并返回了 64 位 hex，
   L2 的「空串则跳过」分支自然不被进入。
   **（原写法「仅有代码可读证据」低估了这条证据的价值。）**

5. **`TempTaskDbEnv` 不读 `HOME`/`USERPROFILE` ⇒ 这是设计正确。**
   本测试主动 `set("CW_DAEMON_TASK_DB", tempfile)`，故 `task_db_fingerprint_from_env()`
   走 `CW_DAEMON_TASK_DB` 分支，**根本不到 HOME 派生路径**。
   隔离范围收窄到实际需要，不是遗漏。

   > ⚠️ **措辞纪律**：本条**不得**写成「只在那个测试里生效」——
   > 该说法在 Rust 里不成立（`std::env` 是进程级，见 §7.1 第 3 条）。
   > 成立的理由只有：「本测试主动 set 该 env ⇒ 不落 HOME 派生路径；RAII 在 drop 时恢复原值」。

### 7.3 发现（非本卡范围）：O-06 的第 5 处证据

`dispatch.rs:199` 的字段 doc comment 写：

```rust
/// task 数据库指纹（sha256 of task_db realpath + size），用于客户端校验 authority 一致性。
pub task_db_fingerprint: String,
```

**注释说 `realpath + size`（O(1)），实现是全量内容哈希（O(size)）。**

这是 **O-06 根因的第 5 处证据**（前 4 处：契约 `:357` / `:350` / 实现 `:3093-3148` / 代码注释 `:3113-3115`）。
**本卡不改**（`dispatch.rs` 不在 `step#1.target_file`、且整体不可达），**登记入 O-06**。
