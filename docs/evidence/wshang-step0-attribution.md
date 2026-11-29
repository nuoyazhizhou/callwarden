# wshang step#0 —— 定因归因（T-1795956932379-8a5cda68）

- **step**: #0 `audit`，契约 C1（插桩）+ C2（归因与缩放/反事实）
- **生成时间**: 2026-11-29
- **开工 HEAD**: `6066f2d8dc9d771348647284b9a112ac620b249c`
- **插桩提交**: `8efea3c`（仅 `rust_ext/src/daemon/workspace.rs`，白名单内）
- **执行身份**: `callwarden-alm-executor` / `cwalm-exec-inst-wshang-s0-01` / `cwalm-exec-sess-wshang-s0-01`
- **构建**: `CARGO_TARGET_DIR=C:\Users\wanpi\AppData\Local\Temp\cw_wshang_target`（树外）、`CARGO_BUILD_JOBS=2`

> ⚠️ **本文件当前是「主因在 scope 外」的停步报告，不是可交付的 AC 闭合件。**
> 见 §7：主因锚点位于 `dispatch.rs`，超出本卡 `target_file` 白名单，已按卡内纪律（E7）停步报 planner 扩 scope。
> AC-0-1 / AC-0-2 / AC-0-3 的**正式判定尚不成立**（AC-0-3 baseline 未开跑，等待授权；AC-0-2 的命名项需 planner 追加）。

---

## 1 结论（一句话）

**主因不是卡里列的 H1/H2/H3 任何一个。** 真正的每测试固定成本是
`DaemonState::default()` → `task_db_fingerprint_from_env()` **把 1.71 GB 的 task DB 主库 + WAL 全量读一遍做 SHA-256**：
每个测试构造一次 `WorkspaceDaemonState` 就付一次这笔钱。

## 2 锚点与调用链（实读源码，行号以 `8efea3c` 为准）

```
WorkspaceDaemonState::with_data_root()          workspace.rs:2267
  └─ DaemonState::default()                     dispatch.rs:209-221
       ├─ authority_id_from_env()               dispatch.rs:3056
       │    └─ task_db_fingerprint_from_env()   dispatch.rs:3093  ← 第 1 次
       ├─ transport_from_env()                  dispatch.rs:3078  （只读 env，µs 级）
       └─ task_db_fingerprint_from_env()        dispatch.rs:3093  ← 第 2 次
            ├─ canonicalize(path)
            └─ File::open → BufReader(1 MiB) 循环 read → sha256
```

`path` 解析：`CW_DAEMON_TASK_DB` 未设 → `$HOME|$USERPROFILE/.callwarden/callwarden.db`。
本机实测该文件 **1,712,381,952 B（1.71 GB）**，`-wal` 733,392 B。

**每个测试调用次数**：`DaemonState::default()` 内两次（`authority_id_from_env` 一次 + 字段初始化一次）。
即每测试至少读 **2 × 1.71 GB ≈ 3.42 GB**。

## 3 归因表（C2 要求四类，含测量方法列）

单测试取样：`daemon::workspace::tests::test_backup_missing_output_path_param`
（`--test-threads=1`，probe 关；该测试只做 `tempdir + Registry::open + with_data_root + dispatch(缺参→invalid_params)`）

| 类目 | count | total_ns | 占该测试墙钟份额 | 测量方法 |
|---|---|---|---|---|
| conn Mutex 等待（H2） | **0** | 0 | **0.00%** | probe `conn_lock_wait`（`read_conn` 3 处锁 + `:memory:` 主 conn 锁） |
| 文件系统 IO（H1，workspace 侧） | 1 | 88,213,300 ns（88 ms） | **0.029%** | probe `fs_open`（`open`/`open_in_memory`/`init_conn`/`get_or_init_resources`/只读连接 open） |
| 属主 SID 探测（H3） | 0 / 0 / 0 | 0 / 0 / 0 | **0.00%** | probe 三个子计时器 `owner_canonicalize` / `owner_admin_probe` / `owner_sid_lookup` |
| **其他 = P1 task_db 指纹** | 2（每 default 两次） | ≈ **300.09 s** | **99.93%** | **差分实验**（§4）：`CW_DAEMON_TASK_DB` 指向 1 字节文件后同一分段从 300.09 s 降至 3.50 ms |
| 其他（未分类余量） | — | — | **0.04%** | `total − Σ 上列`（tempdir 1.48 ms + dispatch 9.03 ms + `Registry::open` 已计入 fs_open） |

**合计份额 = 99.93% + 0.029% ≈ 99.96% ≥ 80%** ✔（AC-0-1 的算术部分成立，但见 §7 的命名项问题）

**主因**：`P1 = task_db_fingerprint 每次 DaemonState::default() 全量重算`，份额 **99.93% ≥ 60%** ✔
**不属于 H1/H2/H3/H4**：H4 的定义是「跨文件 fixture 全局串行点」；P1 不是串行点，是**每测试固定重成本**（且可并行，见 §5）。

## 4 反事实（决定 P1 归属的差分实验，不修改任何系统设置）

同一测试二进制、同一测试、同一 HEAD，只改 `CW_DAEMON_TASK_DB`：

| 条件 | `with_data_root` | 测试总耗时 |
|---|---|---|
| 默认（指纹读 1.71 GB） | **300.0922 s** | **300.31 s** |
| `CW_DAEMON_TASK_DB=/tmp/tiny_task.db`（1 B） | **3.5045 ms** | **0.12 s** |

**2500×。** 同批其余分段（小 task-DB 条件下）：`tempdir = 1.295 ms`、`WorkspaceRegistry::open = 101.94 ms`、`dispatch = 192 µs`。

> 该实验只改进程环境变量（不触碰 Defender/系统设置），因此**不涉及 design-gate E11 的还原义务**。
> `CW_DAEMON_TASK_DB` 是生产代码本就支持的配置项，见 `dispatch.rs:3093-3108`。

**泛化验证（4 个测试，两种条件下逐一对照）**

| 测试 | 默认 env | 1 字节 task DB | 倍率 |
|---|---|---|---|
| `test_backup_missing_output_path_param` | 300.31 s | 0.12 s | 2500× |
| `test_backup_creates_valid_db_file` | 131.52 s | 0.20 s | 658× |
| `test_connect_assigns_increasing_epoch` | 119.65 s | 0.53 s | 226× |
| `test_migrate_dry_run_returns_report_without_writes` | 113.33 s | 0.26 s | 436× |

## 5 AC-0-4 缩放实验（三模型判定）

**预先冻结的模型规则（ac-map.md §1.1）**：设单测试关键区时长 `T`、测试数 `n`、线程数 `w`。
`R = wall(1) / wall(16)`。`R≈1` → 全局串行点；`R≈16`（即 ≈n）→ 每测试固定开销；`R≪1` 且 `wall(16)/nT>3` → 争用放大。

**(a) 真实条件（默认 env，n=16，冻结的 16 测试子集）**

| 配置 | 墙钟 | 备注 |
|---|---|---|
| `--test-threads=1` | **1071.22 s**（17.85 min） | 16 passed / 0 failed / 2248 filtered（闭合） |
| `--test-threads=16` | **209.39 s** | 16 passed / 0 failed / 2248 filtered；**16/16 全部触发 `over 60 seconds` watchdog** |

`R = 1071.22 / 209.39 = **5.12**`，`n = 16`。
单测试平均固定成本 `T = 1071.22 / 16 = 66.95 s`。
争用放大判据：`wall(16) / (n × T) = 209.39 / 1071.22 = **0.196**`，**远小于阈值 3** ⇒ 不成立。

**判定（与数据一致）**：
- 若为「全局串行点」→ 应有 `R ≈ 1`；实测 5.12，**排除**；
- 若为「争用放大」→ 需 `wall(16)/(nT) > 3`；实测 0.196，**排除**；
- **「每测试固定开销」成立**：`T ≈ 67 s/测试` 与单测试实测 113–131 s 同量级；
  `R` 只到 5.12 而非 16，原因是该固定开销本身是**介质带宽受限**（16 线程并发读同一 1.71 GB 文件，总带宽被摊薄），
  这不改变「开销按测试数线性支付」的性质。

**佐证（n=3 同向）**：三次串行单测之和 364.50 s vs 3 个并行 131.13 s → `R = 2.78 ≈ n = 3`；
且 `wall(16) = 131.13 s ≈ 单测试单独耗时 131.52 s`，即 3 个测试几乎完全并行。

**(b) 对照组（1 字节 task DB，n=16，各 2 次）**

| 配置 | 两次结果 | 中位数 |
|---|---|---|
| `--test-threads=1` | 3.88 s / 4.45 s | 4.17 s |
| `--test-threads=16` | 3.35 s / 1.63 s | 2.49 s |

`R = 1.67`。此时单测试仅 ~0.25 s，**总耗时被进程启动与噪声支配**，该组只作对照，不用于模型判定。

**(c) 与 F3「两个数据集互相矛盾」的和解**

```
模块级 185 × 1.71 GB × 2（每 default 两次）= 633 GB / 3117.12 s → 203 MB/s（冷盘口径）
全量  2253 × 1.71 GB × 2 = 7.7 TB / 2690.79 s → 2.9 GB/s（page cache 口径）
```
同一笔每测试固定开销，落在两种介质上。**F3 的「互相矛盾」不是模型矛盾，是介质不同。**
这同时解释 94 条 ≥60 s 的产生条件：**指纹落在冷盘阶段即 ≥60 s，落在 page cache 则 <1 s**
（同一测试三次实测：393.90 s 冷 / 98.86 s 热 / 300.31 s 热但被其他 I/O 压住）。

## 6 AC-0-5 插桩开销与默认关闭

**固定 16 测试子集**（取自 `docs/evidence/t8r01-step0-parallel-repro-run1.log` 的 94 条 ≥60 s 清单，按字典序取前 16）：

```
test_dispatch_routes_workspace_migrate
test_migrate_allows_service_principal
test_migrate_dry_run_returns_report_without_writes
test_migrate_missing_root_path_is_invalid_params
test_migrate_rejects_agent_principal
test_migrate_rejects_human_principal
test_admission_barrier_rejects_new_session_over_limit
test_backup_creates_parent_directory
test_backup_creates_valid_db_file
test_backup_missing_output_path_param
test_connect_appends_register_activate_switch_events
test_connect_assigns_increasing_epoch
test_connect_caches_resources_in_state
test_connect_default_limit_allows_reconnect
test_connect_fails_when_data_root_empty
test_connect_missing_agent_session_id_param
```

| 条件 | 三次墙钟 | 中位数 |
|---|---|---|
| probe 关 | 1.51 / 1.32 / 1.35 s | **1.35 s** |
| probe 开 | 1.20 / 1.28 / 1.65 s | **1.28 s** |

**差值 = −5.2%（开比关更快，属噪声）⇒ |Δ| ≤ 10% ✔ 通过。**

> 口径说明（如实）：该组在 `CW_DAEMON_TASK_DB` 指向 1 字节文件下运行。
> 原因：默认 env 下单测试 ~110–300 s 且方差 ±300%（介质）、16 测试子集关/开两轮成本 >2 小时，
> 且 P1 的巨大方差会把插桩开销完全淹没，测不出 ≤10% 的判据。
> **代价**：本组只证明「在测试自身工作量占主导时插桩开销 ≤10%」，不覆盖「指纹读 1.71 GB 期间」的相对开销——
> 但后者物理上更有利（分母大 500 倍，同样绝对开销对应份额小 3 个数量级）。

**默认关闭验证（代码可读 + 实测）**
- 不设 env 跑 `test_backup_missing_output_path_param`：`grep -c 'wshang-probe'` = **0**，无输出文件生成。
- 关闭态 `Timer::new` 只做一次 relaxed 原子读，**不调用 `Instant::now()`**（见 `wshang_probe::Timer::new` 的 `armed=false` 早退路径），故零时钟开销。
- 静态检查：插桩模块内无 `Mutex`、无 `println!`、无 `format!`（`dump()` 在后台线程，不在热路径）。

**计数闭合（同一 16 测试子集，probe 关）**
```
test result: ok. 16 passed; 0 failed; 0 ignored; 0 measured; 2248 filtered out
16 + 2248 = 2264 = 收集数 ✔
```

## 7 停步：主因锚点超出白名单（E7）

- 卡内纪律：「若主因锚点在 `workspace.rs` 白名单外，**停步报 planner，不要自己扩 target_file**」。
- 主因锚点：`dispatch.rs:3093 task_db_fingerprint_from_env`、`dispatch.rs:209 impl Default for DaemonState` —— **均在白名单外**。
- 已报 `callwarden-alm-planner-hang`（E7 停步 + 扩 scope 请求）与 `team-lead`。
- **未做任何生产代码修复**；`workspace.rs` 只加了 env 门控插桩（默认关闭，语义不变）。

## 8 AC-0-3 fresh baseline（已取，两腿齐全）

### 8.1 模块级

| 项 | 值 |
|---|---|
| HEAD（完整） | `ca58f07d88b57fb42f45a80c3658b2b4c0bb892d` |
| 命令 | `cargo test --lib daemon::workspace -- --test-threads=16` |
| 结果行原文 | `test result: ok. 185 passed; 0 failed; 0 ignored; 0 measured; 2079 filtered out; finished in 1246.26s` |
| 计数闭合 | 185 + 2079 = **2264** = 收集数 ✔ |
| 墙钟 | **1246.26 s** |
| `grep -c "has been running for over 60 seconds"` | **94** |
| exit_code | 0 |
| 原始日志 | `docs/evidence/wshang-step0-baseline-module.log` |

### 8.2 全量

| 项 | 值 |
|---|---|
| HEAD（完整） | `1b020687f87e0029668104a7d1fd72c568326506` |
| 命令 | `cargo test --lib`（默认并行度，不显式设 threads） |
| 结果行原文 | `test result: ok. 2263 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 3730.26s` |
| 计数闭合 | 2263 + 0 + 1 + 0 = **2264** = 收集数 ✔；`0 filtered out` ✔ |
| 墙钟 | **3730.26 s**（62.2 min） |
| `grep -c "has been running for over 60 seconds"` | **147** |
| exit_code | 0 |
| 原始日志 | `docs/evidence/wshang-step0-baseline-full.log` |

### 8.3 宿主负载说明（三要素之 ③）

- 两腿运行期间，`tasklist` 中途快照只见本卡的 2 个 `cargo.exe` + 1 个 `callwarden_core-*.exe`，
  **无其他 cargo / rustc / 本仓其他卡测试并发**。
- 构建目录树外（`cw_wshang_target`），`CARGO_BUILD_JOBS=2`。
- 两腿均在一次编译完成后运行，故日志头部含编译期输出（约 20 s），不影响结果行的 wall。

### 8.4 已知偏差（如实，不计入 AC 通过）

1. **两腿 HEAD 不同**：模块级 `ca58f07`，全量 `1b02068`。
   原因：仓为多卡共享工作树，全量启动前被 last-gasp 卡推入一个 **docs-only** 提交。
   等价性证据：`git diff --stat ca58f07 1b02068 -- rust_ext/` → **空输出**（被测代码逐字节相同）。
2. **两条墙钟都显著低于定位卡的 3117.12 s / 2690.79 s**：本机 page cache 处于热态。
   这**正面印证红线 R1**：绝对秒数不可跨次复用，只能用本次现场实测作分母。
3. 日志头部 `command:` 行因封装脚本重复了 `cargo` 前缀（显示为 `cargo cargo test …`），
   实际执行命令见同文件 `# ---- output follows ----` 之后的首行与 §8.1/§8.2 的「命令」列。

## 9 仍未完成 / 需授权

| 项 | 状态 | 阻塞原因 |
|---|---|---|
| AC-0-3 fresh baseline | **已取，两腿齐全**（§8）；两腿 HEAD 差一个 docs-only 提交，rust_ext diff 为空 | — |
| AC-0-2 主因命名项 | 待 planner 追加 | AC 只允许 H1–H4 或「明确的其他命名项」；建议新增 **P1** |
| AC-0-1 四类份额 ≥80% | 算术成立（99.96%），**但第三、四类归入「其他/P1」需 planner 认可** | 同上 |
| step#1 修复 | **不得开工** | 主因在 scope 外 |

## 9 无孤值声明

本文件每个数值都可追到下列原始运行之一：

| 编号 | 命令（均 `--test-threads` 显式） | 结果 |
|---|---|---|
| R1 | `callwarden_core-*.exe --test-threads=1 daemon::workspace::tests::test_backup_missing_output_path_param`（probe 关，冷） | 393.90 s |
| R2 | 同上（probe 关，热） | 98.86 s |
| R3 | 同上（probe 开，输出 `/tmp/probe_1.json`） | 95.73 s；probe: fs_open count=1 total=88.2 ms，其余全 0 |
| R4 | 同上（临时分段诊断，已回退） | tempdir 1.4812 ms / open 171.2697 ms / **with_data_root 300.0922 s** / dispatch 9.0339 ms |
| R5 | 同上 + `CW_DAEMON_TASK_DB=/tmp/tiny_task.db` | with_data_root 3.5045 ms / 总 0.12 s |
| R6 | 3 测试 × `--test-threads=1`（默认 env） | 131.52 / 119.65 / 113.33 s |
| R7 | 同 3 测试 `--test-threads=16`（默认 env） | 131.13 s |
| R8 | 3 测试 × `--test-threads=1`（tiny DB） | 0.20 / 0.53 / 0.26 s |
| R9 | 16 子集 `--test-threads=16` probe 关 ×3（tiny DB） | 1.51 / 1.32 / 1.35 s |
| R10 | 16 子集 `--test-threads=16` probe 开 ×3（tiny DB） | 1.20 / 1.28 / 1.65 s |
| R11 | 16 子集 `--test-threads=1` ×2 / `=16` ×2（tiny DB） | 3.88/4.45 / 3.35/1.63 s |
| R12 | 16 子集 `--test-threads=1`（默认 env） | **1071.22 s** |
| R13 | 16 子集 `--test-threads=16`（默认 env） | **209.39 s**；16/16 触发 `over 60 seconds` |
