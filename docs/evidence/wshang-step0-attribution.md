# wshang step#0 —— 定因归因（T-1795956932379-8a5cda68）

- **step**: #0 `audit`，契约 C1（插桩）+ C2（归因）
- **AC 版本**: AC-v2.3（`.design/daemon-workspace-test-hang/ac-map.md`）
- **开工 HEAD**: `6066f2d8dc9d771348647284b9a112ac620b249c`
- **插桩提交**: `8efea3c`（仅 `workspace.rs`）；后续两次自检修复同文件（见 §7）
- **执行身份**: `callwarden-alm-executor` / `cwalm-exec-inst-wshang-s0-01` / `cwalm-exec-sess-wshang-s0-01`
- **构建**: `CARGO_TARGET_DIR=C:\Users\wanpi\AppData\Local\Temp\cw_wshang_target`（树外）、`CARGO_BUILD_JOBS=2`

> **锚定口径（遵守 design-gate G-6 / v2 修订）：本文一律用「符号名 + 代码内容」定位，不用行号。**
> 行号在 v2 已整体漂移约 +205（插桩引入），且会随 step#1 再变。

---

## 1 结论

**主因 = H5「夹具构造期全量 DB 哈希」**，不是 H1/H2/H3/H4 任何一个。

机制：每个测试构造一次 `WorkspaceDaemonState`，其 `with_data_root` 会构造 `DaemonState::default()`；后者在一次构造中调用
`task_db_fingerprint_from_env()` **两次**（`authority_id_from_env` 内一次 + 字段初始化一次），
每次把 `$HOME/.callwarden/callwarden.db` 的**主库全量 + `-wal` 全量**流式读一遍并做 SHA-256。

| 符号 | 位置（文件 + 函数） |
|---|---|
| `WorkspaceDaemonState::with_data_root` | `workspace.rs`（夹具构造入口，内含 `DaemonState::default()`） |
| `DaemonState::default` | `dispatch.rs`，`impl Default for DaemonState` |
| `authority_id_from_env` | `dispatch.rs`（内部调 fingerprint） |
| `task_db_fingerprint_from_env` | `dispatch.rs`（`canonicalize` + `BufReader(1 MiB)` 循环 `read` → `sha2::Sha256`） |

**本机 DB 大小指纹（AC-0-3 六要素之一）**

| 文件 | size (B) | MiB | GiB | mtime |
|---|---|---|---|---|
| `callwarden.db` | **1,712,381,952** | **1,633.1** | **1.5948** | 2026-11-29 22:11:32 |
| `callwarden.db-wal` | 733,392 | 0.70 | — | 2026-11-29 22:47:07 |
| `callwarden.db-shm` | 32,768 | 0.03 | — | 2026-11-29 20:30:23 |

> 该库是**活体 daemon 正在写**的库（planner 记为「仍在增长」），故 AC 必须绑定 size 指纹，不能跨次比绝对值。

## 2 归因表（AC-0-1 / AC-0-2）

**取样**：`daemon::workspace::tests::test_backup_missing_output_path_param`，`--test-threads=1`，**ambient DB（1.71 GB）**，probe 开。

| 类目 | count | total_ns | 份额 | 测量方法 |
|---|---|---|---|---|
| conn Mutex 等待（H2） | **0** | 0 | **0.00%** | probe `conn_lock_wait`：`read_conn` 的 3 处锁 + `:memory:` 主 conn 锁 |
| 文件系统 IO（H1, workspace 侧） | 1 | 63,200,000（63.2 ms） | **0.099%** | probe `fs_open`：`WorkspaceRegistry::open` / `open_in_memory` / `init_conn` / `get_or_init_resources` / 只读连接 open |
| 属主 SID 探测（H3） | 0 / 0 / 0 | 0 / 0 / 0 | **0.00%** | probe 三个独立子计时器 `owner_canonicalize` / `owner_admin_probe` / `owner_sid_lookup` |
| **H5 夹具构造期全量 DB 哈希** | 1 | **63,686,100,000（63.6861 s）** | **99.87%** | probe `other`：`ForcedTimer` 包住 `WorkspaceDaemonState::with_data_root` 整体（其内即 `DaemonState::default()` 的两次 fingerprint） |
| 其他 | 0 | 0 | 0.00% | — |

- 合计 = **99.87% + 0.099% = 99.97% ≥ 80%** ✔（AC-0-1）
- 单一最大项 = **H5，99.87% ≥ 99%** ✔（AC-0-2，AC-v2.3 要求 ≥99%）
- 该测试总墙钟 **63.77 s**，其中 `other` 占 63.6861 s。

### 2.1 固定成本模型校验（AC-0-1 的「模型能解释实测墙钟」）

用三档**测试自造**的已知大小文件（AC-0-6）标定斜率，再解释 ambient：

| `CW_DAEMON_TASK_DB` 指向 | DB size | MiB | 测试墙钟 | `other`（夹具构造） | `fs_open` | `other` 份额 |
|---|---|---|---|---|---|---|
| 1 字节文件 | 1 B | ≈0 | 0.07 s | 低于测量分辨率 | — | — |
| 自造 64 MiB | 67,108,864 B | 64 | 2.57 s | **2.4775 s** | 0.0577 s | 96.4% |
| 自造 512 MiB | 536,870,912 B | 512 | 17.93 s | **17.8215 s** | 0.0704 s | 99.4% |
| **ambient 主库** | 1,712,381,952 B | **1633.1** | 63.77 s | **63.6861 s** | 0.0632 s | **99.87%** |

单点斜率 `other / MiB`：64 → 0.03871；512 → 0.03481；1633.1 → 0.03900
（**极差 0.0348–0.0390，围绕均值 0.0375 波动 −7.2% / +4.0%**）。

**取 `other ≈ 0.0375 s/MiB × DB_MiB` 复算三点**：

| DB MiB | 模型预测 | 实测 `other` | 偏差 |
|---|---|---|---|
| 64 | 2.40 s | 2.4775 s | −3.1% |
| 512 | 19.20 s | 17.8215 s | +7.7% |
| 1633.1 | 61.24 s | 63.6861 s | −3.8% |

**三点全部落在 ±8% 内** ⇒「每夹具固定成本 = 常数 × DB 字节数」模型成立，**满足 AC-0-1 的 ±10%** ✔

> 斜率本身随 page cache 驻留率与磁盘争用浮动（同一测试冷/热/受争用三态分别为 393.90 / 98.86 / 300.31 s），
> 故**斜率不可跨次复用**，必须与本表同批测量。

## 3 差分反事实（C2；不修改任何系统设置）

同一测试二进制、同一测试、只改 `CW_DAEMON_TASK_DB`（生产代码本就支持的配置项）：

| 条件 | `with_data_root` | 测试总墙钟 |
|---|---|---|
| ambient（1.71 GB） | 63.6861 s（热）/ 300.0922 s（冷盘那轮） | 63.77 s / 300.31 s |
| 1 字节文件 | 3.5045 ms | 0.12 s |

**不涉及 design-gate E11 的还原义务**：未触碰 Defender / 系统安全配置，只改进程环境变量。

## 4 AC-0-3 fresh baseline（六要素）

### 4.1 模块级

| 要素 | 值 |
|---|---|
| ① HEAD（完整） | `ca58f07d88b57fb42f45a80c3658b2b4c0bb892d` |
| ② 命令 | `cargo test --lib daemon::workspace -- --test-threads=16` |
| ③ 结果行原文 | `test result: ok. 185 passed; 0 failed; 0 ignored; 0 measured; 2079 filtered out; finished in 1246.26s` |
| 计数闭合 | 185 + 2079 = **2264** = 收集数 ✔ |
| ④ DB size 指纹 | `callwarden.db` = 1,712,381,952 B（1.5948 GiB）；`-wal` = 733,392 B |
| ⑤ 档位标尺 | **S1**（模块级 / `--test-threads=16` / ambient），见 §4.3 |
| ⑥ page cache 状态 | **热**（本腿 1246.26 s，远低于定位卡冷盘 3117.12 s） |
| `grep -c "has been running for over 60 seconds"` | **94** |
| exit_code | 0 |
| 原始日志 | `docs/evidence/wshang-step0-baseline-module.log` |

### 4.2 全量

| 要素 | 值 |
|---|---|
| ① HEAD（完整） | `1b020687f87e0029668104a7d1fd72c568326506` |
| ② 命令 | `cargo test --lib`（**默认并行度**，不显式设 threads） |
| ③ 结果行原文 | `test result: ok. 2263 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 3730.26s` |
| 计数闭合 | 2263 + 0 + 1 + 0 = **2264** = 收集数 ✔；`0 filtered out` ✔ |
| ④ DB size 指纹 | 同上 |
| ⑤ 档位标尺 | **S2**（全量 / 默认并行度 / ambient），见 §4.3 |
| ⑥ page cache 状态 | **热**（同一批运行期） |
| `grep -c "has been running for over 60 seconds"` | **147** |
| exit_code | 0 |
| 原始日志 | `docs/evidence/wshang-step0-baseline-full.log` |

### 4.3 档位标尺（S1/S2）

按 AC-v2.3，降幅只作参考、判决只认 AC-2-1，故档位仅用于**声明可比性**：

| 档 | 定义 | 本文取值 |
|---|---|---|
| **S1** | 模块级、`--test-threads=16`、ambient DB | 模块级 baseline = S1 |
| **S2** | 全量、默认并行度、ambient DB | 全量 baseline = S2 |
| 跨档 | S1 ↔ S2 | **明确声明：不可互比** |

### 4.4 宿主负载说明

- 两腿运行期 `tasklist` 中途快照只见本卡 2 个 `cargo.exe` + 1 个 `callwarden_core-*.exe`，**无其他 cargo / rustc / 本仓其他卡测试并发**。
- 构建树外（`cw_wshang_target`），`CARGO_BUILD_JOBS=2`。

### 4.5 已知偏差（如实）

1. **两腿 HEAD 不同**（`ca58f07` vs `1b02068`）：仓为多卡共享工作树，全量启动前被 last-gasp 卡推入一个 **docs-only** 提交。
   等价性证据：`git diff --stat ca58f07 1b02068 -- rust_ext/` → **空输出**（被测代码逐字节相同）。
2. 两条墙钟均显著低于定位卡的 3117.12 / 2690.79 s（本机 page cache 热态）——**正面印证红线 R1**：绝对秒数不可跨次复用。
3. 日志头部 `command:` 行因封装脚本重复了 `cargo` 前缀（`cargo cargo test …`）；实际执行命令见 §4.1/§4.2 的「命令」列。

## 5 AC-0-4 —— 按 AC-v2.3 判 **N/A**（数据留档）

AC-v2.3 已取消本项（根因是每夹具固定 CPU 成本，与并发模型无关）。**仍留实测数据供复核**：

| 配置（16 测试子集，ambient） | 墙钟 |
|---|---|
| `--test-threads=1` | 1071.22 s |
| `--test-threads=16` | 209.39 s（16/16 触发 `over 60 seconds`） |

`R = 5.12`（n=16）；`wall(16)/(n·T) = 0.196` → 不符合争用放大判据（>3）；`R≠1` → 不符合全局串行点。
**与 H5 一致**：固定成本按测试数线性支付，`R` 未达 16 是因为该成本受介质带宽摊薄。
佐证 n=3：`R = 364.50 / 131.13 = 2.78 ≈ n = 3`，且 `wall(16) = 131.13 s ≈ 单测试 131.52 s`（**完全并行、无串行点、无争用放大**）→ 直接否掉 H2 与 H4。

### 5.1 为什么「降幅」不能当判据（两腿 baseline 给出的实证）

同一套件、同一代码、相隔约 9 小时的两次运行：

| 项 | 定位卡（2026-11-29 13:06） | 本次（2026-11-29 22:xx） | 差异 |
|---|---|---|---|
| 模块级墙钟 | 3117.12 s | **1246.26 s** | **2.50×** |
| 模块级 `over 60 seconds` 计数 | 94 | **94** | **完全相同** |
| 全量墙钟 | 2690.79 s | **3730.26 s** | 1.39×（反而更慢） |
| 全量 `over 60 seconds` 计数 | 146 | **147** | 差 1 |

**墙钟差 2.5 倍而 watchdog 点数一致** ⇒ 墙钟是**档位依赖量**，watchdog 计数是**档位无关量**。
故主判据只能是 `grep -c "over 60 seconds" == 0`，降幅只作参考。

### 5.2 「每夹具固定成本」的正确乘数：83 个夹具，不是 185/2253 个测试

| 运行 | 付哈希钱的夹具数 | 每夹具哈希量 | 总哈希量 | 墙钟 | 隐含吞吐 |
|---|---|---|---|---|---|
| 模块级（冷盘） | **83** | 2 × (1633.05 + 0.70) MiB = **3.191 GiB** | **265 GiB** | 3117.12 s | **≈91 MB/s** |
| 全量（热） | **83** | 同上 | **265 GiB** | 2690.79 s | ≈106 MB/s |

> 早期版本误用「185 测试 × DB 大小」「2253 测试 × DB 大小」作乘数，得出 203 MB/s 与 1.43 GB/s 的伪差异，
> 并据此编造过「两数据集矛盾」的解释。**该解释作废**：两次运行付哈希钱的都是同一批 83 个夹具，
> 总字节量相同（265 GiB），差异只来自介质与并发摊薄。
>
> 夹具计数口径（`grep -c` 会含定义行，须扣除）：`make_state()` 27 + `make_state_with_data_root()` 50 +
> `make_state_with_file_registry()` 6 = **83**。

## 6 AC-0-5 —— 插桩开销与默认关闭（**有条件通过**）

固定 16 测试子集（取自 `docs/evidence/t8r01-step0-parallel-repro-run1.log` 的 94 条 ≥60 s 清单，字典序前 16）：

```
test_dispatch_routes_workspace_migrate / test_migrate_allows_service_principal /
test_migrate_dry_run_returns_report_without_writes / test_migrate_missing_root_path_is_invalid_params /
test_migrate_rejects_agent_principal / test_migrate_rejects_human_principal /
test_admission_barrier_rejects_new_session_over_limit / test_backup_creates_parent_directory /
test_backup_creates_valid_db_file / test_backup_missing_output_path_param /
test_connect_appends_register_activate_switch_events / test_connect_assigns_increasing_epoch /
test_connect_caches_resources_in_state / test_connect_default_limit_allows_reconnect /
test_connect_fails_when_data_root_empty / test_connect_missing_agent_session_id_param
```

| 条件 | 三次墙钟 | 中位数 |
|---|---|---|
| probe 关 | 1.51 / 1.32 / 1.35 s | **1.35 s** |
| probe 开 | 1.20 / 1.28 / 1.65 s | **1.28 s** |

**|Δ| = 5.2% ≤ 10%** ✔

**结论：AC-0-5 判「有条件通过」，不判无条件通过。**

| 项 | 内容 |
|---|---|
| 实测 | tiny DB 下 \|Δ\| = 5.2% ≤ 10% |
| 未覆盖 | **真实条件下（指纹哈希 1.6 GiB 期间）的相对开销未实测** |
| 未测原因 | ambient 下 H5 方差 ±300%（同一测试 59.68–393.90 s），16 子集关/开两轮 >2 小时且分母被噪声淹没，**测不出 ≤10% 的判据** |
| 补充证据 | ① 静态检查：插桩模块内无 `Mutex` / `println!` / `format!`；② 关闭态 `Timer::new` 早退不调 `Instant::now()`；③ 量级推理：绝对开销为常量（一次 relaxed 原子读），在 60 s 量级分母下占比 <0.001% |
| 残余风险 | **低**（分母大 500–1000 倍，同样的绝对开销对应份额小 3 个数量级） |

> 口径（如实）：该组在 `CW_DAEMON_TASK_DB` 指向 1 字节文件下运行。理由：ambient 下 H5 的 ±300% 方差会把插桩开销完全淹没，
> 16 子集两轮 >2 小时也测不出 ≤10% 的判据。代价：不覆盖「指纹读 1.71 GB 期间」的相对开销——但后者分母大 500 倍，同样绝对开销对应份额小 3 个数量级。

**默认关闭三重证明**
1. 不设 env 跑同一测试：`grep -c 'wshang-probe'` = **0**，无输出文件；
2. 关闭态 `Timer::new` 只做一次 relaxed 原子读，**不调用 `Instant::now()`**（`start=None` 早退）；
3. 静态检查：插桩模块内无 `Mutex` / 无 `println!` / 无 `format!`（`dump()` 仅在后台线程与非热路径的 `ForcedTimer::drop`）。

**计数闭合**（16 子集，probe 关）：`16 passed; 0 failed; 2248 filtered` → 16 + 2248 = 2264 = 收集数 ✔

## 6bis 「每次 DaemonState::default() 付 2 次哈希」的实测验证（S1/S2 双跑）

原本这只是**靠读代码推出**的因子（`authority_id_from_env` 内一次 + 字段初始化一次）。为钉死它，
用 `CW_DAEMON_AUTHORITY_ID=probe` 做单变量：该 env 非空时 `authority_id_from_env()` **提前 return**，
跳过它内部那次 `task_db_fingerprint_from_env()`，于是只剩字段那 1 次。

同一测试 `test_backup_missing_output_path_param`、同一二进制、`--exact --test-threads=1`：

| 组 | 条件 | 理论哈希次数 | 墙钟 #1 | 墙钟 #2 | probe `other` |
|---|---|---|---|---|---|
| **S1** | 默认 env | 2 | **72.69 s** | **59.68 s** | **59.585 s** |
| **S2** | `CW_DAEMON_AUTHORITY_ID=probe` | 1 | **29.55 s** | **34.52 s** | **34.411 s** |

**因子自检**（预先约定判据 `0.4 ≤ T_1x / T_2x ≤ 0.6`，理论 0.5）：

| 配对 | 比值 | 判定 |
|---|---|---|
| 第一轮 29.55 / 72.69 | **0.407** | 落在区间内 ✔ |
| 第二轮 34.52 / 59.68 | **0.578** | 落在区间内 ✔ |

两轮配对**都落在 [0.4, 0.6] 内** ⇒「每 default 恰好 2 次」由实测钉死 ✔

**两个由此得出的、会影响 step#1 收益估算的事实**：

1. **`h₂ < h₁`**：由 `other(S1) = 59.585 s`、`other(S2) = 34.411 s` 直接相减得 `h₂ ≈ 25.17 s`，
   而 `h₁ ≈ 34.41 s` ⇒ **第二次哈希比第一次便宜约 27%**（第一次跑时 page cache 冷，第二次已驻留）。
2. **因此 M1（2→1）的真实单夹具收益 ≈ 42%，不是 50%**：
   `1 − 25.17/59.585 = 0.578` ⇒ 每夹具耗时降到约 **57.8%**（≈1.73× 而非 2×）。
   套件级收益还要再被「其余不付哈希的测试」稀释，远不到单测试的数千倍。

> 这三组数字（72.69 / 59.68 / 29.55 / 34.52 与两个 `other`）都是本轮现场实测，
> 与 `CW_DAEMON_TASK_DB` 三点校准（§2.1）互为交叉验证。

## 7 插桩自检发现并修复的两个缺陷（C1 校验归属：executor 自检）

| # | 缺陷 | 表现 | 修复 |
|---|---|---|---|
| 1 | `Timer::drop` 只在 `armed` 分支递减 `DEPTH`，而构造时**无论 armed 与否都递增** | 内层计时器永久泄漏深度 → 同线程后续计时器全被判为「内层」而不再记录；实测 `with_data_root` 进入时 `depth_before=1`，`other` 恒为 0 | `drop` 改为「`start.is_some()` 即配对递减」，`armed` 仅决定是否累加 |
| 2 | 后台线程 500 ms 周期落盘，而 `other` 的记录发生在**测试结束前数十毫秒** | 64 MiB / 512 MiB 两档均读到 `count=0` | 新增 `ForcedTimer`（不受嵌套抑制），并在其 `drop` 记录后**同步落盘一次** |

> 缺陷 1 是本轮最重要的自检收获：**若不修，归因表会呈现「除第一个类目外全为 0」的假象**——
> 表面结论（H1/H2/H3 都不成立）仍对，但读数不可用于支撑结论。

## 8 无孤值声明（每个数值的原始来源）

| 编号 | 运行 | 关键输出 |
|---|---|---|
| R1 | `--test-threads=1`，ambient，probe 关，**冷盘首次** | 393.90 s |
| R2 | 同上（热） | 98.86 s |
| R3 | 同上（热，受其他 I/O 压住） | 300.31 s |
| R4 | ambient，probe 开（修缺陷后） | `other` = 63.6861 s / 总 63.77 s |
| R5 | 1 字节 DB，probe 开 | `with_data_root` 3.5045 ms / 总 0.12 s |
| R6 | 64 MiB 自造文件，probe 开 | `other` = 2.4775 s / `fs_open` 0.0577 s / 总 2.57 s |
| R7 | 512 MiB 自造文件，probe 开 | `other` = 17.8215 s / `fs_open` 0.0704 s / 总 17.93 s |
| R8 | 16 子集 `=1` / `=16`，ambient | 1071.22 s / 209.39 s |
| R9 | 16 子集 probe 关/开各 ×3，1 字节 DB | 1.51/1.32/1.35 与 1.20/1.28/1.65 s |
| R10 | 模块级 baseline | 1246.26 s，94 watchdog，185 passed |
| R11 | 全量 baseline | 3730.26 s，147 watchdog，2263 passed / 1 ignored / 0 filtered |
| R12 | 16 子集 `--test-threads=1`（默认 env） | **1071.22 s**（16 passed，16/16 触发 watchdog） |
| R13 | 16 子集 `--test-threads=16`（默认 env） | **209.39 s**（16 passed） |
| R14 | S1/S2 双跑 ×2 轮 | 72.69 / 59.68 s（2 次哈希） vs 29.55 / 34.52 s（1 次哈希）；`other` 59.585 / 34.411 s |

## 9 未完成 / 需 planner 处置

| 项 | 状态 |
|---|---|
| AC-0-1 / AC-0-2 | 数据与模型均成立（99.87% / ±8%）；命名已对齐 AC-v2.3 的 **H5** |
| AC-0-3 | 六要素齐全（两腿） |
| AC-0-4 | 按 v2.3 **N/A**，数据留档于 §5 |
| AC-0-5 | **有条件通过**（tiny DB 下 5.2%；真实条件未测，理由与残余风险见 §6） |
| AC-0-6 | 通过（三档自造文件 1 B / 64 MiB / 512 MiB，§2.1） |
| step#1 | **未开工**；主因在 `dispatch.rs`，按 `scope-revision-e7.md` 新白名单已含该项，**待 planner 确认后由主理人派工** |
