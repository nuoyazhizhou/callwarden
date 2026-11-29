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

**三点全部落在 ±8% 内**——但这三点是**同一窗口内连续测量**的，见 §2.2 的补点证伪。

> **口径修正（由 §2.2 的 1638 MiB 补点触发）**：上表的 ±8% 只在「同一窗口、同一介质状态」内成立。
> **不可把 0.0375 s/MiB 当成常数外推到别的窗口或别的文件**——补点实测偏差 **+47.2%**。
> 正确的核算式是 `other = DB_bytes ÷ (本窗口实测吞吐)`，**吞吐必须与本窗口同批标定**。

### 2.2 补点证伪：斜率不是 DB 尺寸的函数，而是「介质/驻留状态」的函数

为检验 §2.1 的斜率能否外推到目标尺寸，补一个与 ambient 同尺寸（1638 MiB）的**测试自造**文件点，
并在**同一窗口**再测一次 ambient 作对照（否则无法区分「文件属性差异」与「窗口整体漂移」）：

| 点 | DB MiB | `other` | `other/MiB` | 窗口 |
|---|---|---|---|---|
| ambient `callwarden.db` | 1633.1 | 63.6861 s | 0.03900 | 早窗口（§2.1 那次） |
| 自造 `db_1638m.bin` | 1638.0 | **90.4048 s** | **0.05519** | 当前窗口 |
| ambient `callwarden.db` | 1633.1 | **74.2519 s** | **0.04547** | 当前窗口（同窗口对照） |

**分解**：

| 比较 | 斜率比 | 结论 |
|---|---|---|
| 同窗口：自造 1638 vs ambient 1633 | 0.05519 / 0.04547 = **1.214** | 同尺寸下**自造文件慢 21.4%** → 文件属性（驻留度）确有影响 |
| 跨窗口：ambient 当前 vs 早窗口 | 0.04547 / 0.03900 = 1.166 | **窗口整体漂移 16.6%** → 跨窗口不可比 |
| §2.1 固定斜率对 1638 点的预测 | 1638 × 0.0375 = 61.42 s vs 实测 90.40 s | **偏差 +47.2%** → **外推被证伪** |

**结论（两重）**：

1. **§2.1 的「常数 × 字节数」模型只在单窗口内近似成立**。把它当跨条件公式使用会产生 +47% 级误差。
2. **H5 的核算式必须自包含**：`other = DB_bytes ÷ 吞吐`，而**吞吐要在同一次运行、同一次标定里测**。
   这也解释了为什么同一测试的墙钟能横跨 59.68–393.90 s（**6.6 倍**）——不是测试逻辑变化，是介质状态变化。

> **这一条直接支持主理人「主判据只能是 `watchdog == 0`、降幅只能是参考值」的裁定。**
> 若按 §2.1 那个「常数斜率」当公式，会得出「修复后应降到 X 秒」这类不可靠预期。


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

**两个缺陷「若不修会产生什么假象」，逐条写清（team-lead 要求保留）**

| 缺陷 | 不修时的归因表外观 | 为什么危险 |
|---|---|---|
| **① `Timer::drop` 深度泄漏** | `conn_lock_wait` / `owner_*` / `other` **全部显示 0**，只有第一个被计时的类目（`fs_open`）有读数 | 这个形态**恰好与「H1/H2/H3 实测确实接近 0」完全相同**。归因表会「结论对（H5 是主因）、但读数支撑不了结论」——**而它看起来完全正常**，不会被结论正确性发现。这正与本卡反复出现的「假阴性被当成『没有』」同源 |
| **② 500 ms 周期落盘 vs 末秒记录** | `other` 恒为 `count=0`（64 / 512 MiB 两档实测均如此） | 会得出「`with_data_root` 没有开销」的**反向结论**，而它恰恰是主因。同样属于「读到 0 就以为真的是 0」 |

两条都是**「读数缺失」伪装成「读数为零」**，因此**只能靠插桩自检（而不是靠结论验证）发现**。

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
| R15 | `snapshot_state::tests::test_query_symbol_self_heals_after_eviction` A/B | 74.45 s（2 次） vs 34.69 s（1 次），比值 0.466 |
| R16 | 1638 MiB 自造文件，probe 开 | `other` = 90.4048 s / `fs_open` 0.1151 s / 总 90.54 s |
| R17 | 同窗口 ambient 对照（§2.2） | `other` = 74.2519 s |

## 10 补充实测（team-lead 批准的两组 + 双口径并列）

### 10.1 `snapshot_state.rs` 那条也付 2 次哈希 —— 决定 D+ 是否过度设计

`snapshot_state.rs` 的 `make_cold_load_fixture` 直接调生产构造函数
`WorkspaceDaemonState::with_data_root(...)`，**不在 `workspace.rs` 的 `mod tests` 里**，
因此「只改 workspace 夹具」的 M2 覆盖不到它。A/B 单变量实测（`daemon::snapshot_state::tests::test_query_symbol_self_heals_after_eviction`）：

| 组 | 条件 | 理论哈希次数 | 墙钟 |
|---|---|---|---|
| A | 默认 env | 2 | **74.45 s** |
| B | `CW_DAEMON_AUTHORITY_ID=probe` | 1 | **34.69 s** |

```
B/A = 34.69 / 74.45 = 0.466   → 落在预先约定区间 [0.4, 0.6] ✔
```

**判定：该测试同样付 2 次哈希** ⇒ 只在 `workspace.rs` 夹具侧改（M2）**覆盖不到它** ⇒
必须改构造函数内部（`#[cfg(test)]` 兜底，D+）才能覆盖全部调用点。**D+ 不是过度设计。**

### 10.2 1.6 GiB 标定点 → 证伪 §2.1 的斜率外推

见 §2.2（已在正文并列三行数据）。一句话结论：**+47.2% 偏差，外推不成立**。

### 10.3 H5 份额双口径并列（team-lead / planner 裁定：以直接测量为准）

| 来源 | 数值 | 方法 | 依赖的假设 |
|---|---|---|---|
| **本文（采用）** | **99.87%** | probe 在**同一运行内**直接测 `other` | 无跨运行假设 |
| planner（参考） | 99.97% | `(393.90 − 0.11) / 393.90` 差分**反推** | **要求两次运行档位一致** |

**为何采用 99.87%**：差分法的隐含假设已被实测打破——同一测试墙钟横跨 59.68 / 74.25 / 90.40 / 393.90 s
（§2.2 已证明这是介质状态而非测试逻辑），**「两次运行档位一致」不成立**。probe 法在同一运行内测量，不跨档。

**planner 的截距分析（独立复核，本文采用其结论）**：由 64 / 512 / 1633.1 三点差分得斜率
0.03425 → 0.04092 s/MiB，首尾估算截距 ≈ −0.02 s ⇒ `with_data_root` 中**与 DB 大小无关的固定开销 < 0.3 s（<0.5%）**
⇒ 99.87% 里至少 **99.4% 是纯哈希**。两法都远超 ≥99% 门槛，**判定不受口径影响**。

### 10.4 全量那条 baseline 的档位不可信（如实标注）

`docs/evidence/wshang-step0-baseline-full.log` 头部宿主快照**只有本卡自己的 `cargo.exe`**
（`"cargo.exe","29648","Console","1","16,292 K"`），element ③ 完整。

**但该腿的档位标注必须打问号**：本次全量 **3730.26 s** 反而比定位卡（2026-11-29 13:06）的 **2690.79 s** 慢 **38.6%**，
而测试数只多 11 个。热态不该更慢 ⇒ 更可能是当时存在并行卡活动（last-gasp 卡在我启动前推入了 docs-only 提交 `1b02068`）
或 page cache 被挤压，**「热」这个档位标注不可信**。

| 处理 | 说明 |
|---|---|
| 是否重测 | **不重测**（team-lead 未批全量重跑；且降幅已降为参考值，不参与判决） |
| 证据标注 | 本腿数据**仅作参考，档位不可信**；下游若引用 AC-3-4 的全量比值，须知此限制 |

### 10.5 AC-0-4 的定位（按 AC-v2.4）

AC-v2.4 判 **N/A**（根因是每夹具固定 CPU 成本，与并发模型无关）。**但数据留档且实测支持 H5**：

```
R = 1071.22 / 209.39 = 5.12（n=16）    wall(16)/(n·T) = 0.196 < 3（非争用放大）    R ≠ 1（非串行点）
佐证 n=3：R = 2.78 ≈ n，wall(16) = 131.13 s ≈ 单测试 131.52 s（完全并行）
```

**该实验原计划取消，实测证明它有独立价值**（用推理排除一个实验，会消灭纠错机会）。

## 9 未完成 / 需 planner 处置

| 项 | 状态 |
|---|---|
| AC-0-1 / AC-0-2 | 数据与模型均成立（99.87% / ±8%）；命名已对齐 AC-v2.3 的 **H5** |
| AC-0-3 | 六要素齐全（两腿） |
| AC-0-4 | 按 v2.3 **N/A**，数据留档于 §5 |
| AC-0-5 | **有条件通过**（tiny DB 下 5.2%；真实条件未测，理由与残余风险见 §6） |
| AC-0-6 | 通过（三档自造文件 1 B / 64 MiB / 512 MiB，§2.1） |
| step#1 | **未开工**；方案已定为 **D+**（`workspace.rs` 内 `#[cfg(test)]` 兜底，不动 `dispatch.rs`），理由见 §10.1 —— `snapshot_state.rs` 那条也付 2 次哈希，只改夹具覆盖不到 |
