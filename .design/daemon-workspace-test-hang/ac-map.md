# 验收条件映射（AC-Map）—— daemon-workspace-test-hang

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R0 初版 / R2 复核 / **R3 修订（E7 触发后重写为 AC-v2）**
- **生成时间**: 2026-11-29 23:00 +0800（AC-v2）
- **依据 HEAD**: `3707243` + 工作树未提交改动
- **追溯唯一落点**: [`task-map.md`](./task-map.md)
- **AC 版本**: ~~`AC-v1`~~ **作废** → **`AC-v2`**（以本文件为准；变更明细见 [`scope-revision-e7.md`](./scope-revision-e7.md) §4）

> **AC-v1 → AC-v2 → AC-v2.1 变更摘要**（**v2.1 为当前有效版本**）
> | AC | v1 | v2 |
> |---|---|---|
> | AC-0-2 | H1–H4 之一，≥60% | **H5 夹具全量哈希，≥99%** |
> | AC-0-3 | 三要素 | **四要素**（+DB size 指纹） |
> | AC-0-4 | 缩放实验三模型 | **取消（N/A）** |
> | AC-0-6 | — | **新增**：不得依赖 ambient DB 大小 |
> | AC-1-4 | — | **新增**：禁止构建剖面逃逸 |
> | AC-2-2 | ≥10× | **≥2.5×**（v2.1；曾误写 ≥50×，构造上不可达，见 §1.1bis） |
> | AC-3-4 | ≥10× | **≥2×**（v2.1；曾误写 ≥10×，构造上不可达，见 §1.1bis） |

---

## 0bis. 夹具调用点数的规范计数口径（主理人要求固化）

**问题**：同一个文件，用不同 `grep` 会得到 88 / 84 / 83 三个数，看起来像「误差」，其实分别对应「全部文本提及 / 含定义行 / 真实调用点」。AC 要的是**付这笔钱的地方有几处**，必须是**真实调用点**。

**三个数的差异已完全交代清楚（当前 HEAD `8efea3c` 实测）**：

| 口径 | 数 | 构成 |
|---|---|---|
| 全部文本提及 | **88** | 83 调用 + 3 定义行 + 2 注释提及 |
| 去掉定义行（含注释） | 85 | 83 调用 + 2 注释 |
| **真实调用点** | **83** | 27 `make_state()` + 50 `make_state_with_data_root()` + 6 `make_state_with_file_registry()` |

**规范命令（复算必须用这一条，三行都要跑）**：

```bash
# ① 各夹具的文本命中（含定义与注释，仅用于对账）
grep -oE 'make_state(_with_data_root|_with_file_registry)?\(' src/daemon/workspace.rs | sort | uniq -c
# ② 定义行行号（用于剔除）
grep -nE 'fn +(make_state|make_state_with_data_root|make_state_with_file_registry)\s*\(' src/daemon/workspace.rs
# ③ 真实调用点 = ①的总数 − ②的条数 − 注释行数
grep -nE '(make_state|make_state_with_data_root|make_state_with_file_registry)\(' src/daemon/workspace.rs \
  | grep -vE 'fn +\w+\(' | grep -vE '^\s*[0-9]+:\s*//' | wc -l
```

**⚠️ 这个数是会变的，必须当场重测，不得沿用本文档写的 83**：
- 其他卡会新增测试（新增测试就会新增夹具调用）；
- 插桩 commit `8efea3c` 已让 `make_state()` 的文本命中里多出 1 条注释提及（`// WSHANG_PROBE：测试夹具 make_state() 走这条路…`）。

→ **AC-0-1 的算式必须写「夹具调用点数 = N（命令 ③ 输出，重测时间/HEAD）」，N 由 executor 当场得出。** 本文档的 83 只作量级校验用（用于确认「N 应在 80–90 区间，而不是 200 或 20」）。

**历史留痕**：planner 曾在 `scope-revision-e7.md` §1.2 写 84、主理人 `grep -c` 得 88、executor 得一列表写 88 —— **三个数都不是真实调用点**。已在本节统一，旧的 84 已在本轮全量替换。

---

## 0. 本 AC 集的四条设计红线

**红线 R1 —— 不用 3117s 作绝对锚。**
`requirements-brief.md` §2.1 事实 F3：模块级每测试吞吐比全量低 14 倍，说明模块级墙钟受**争用放大**支配，不是稳定的可复现常量。任何「从 3117s 降到 300s」式的绝对锚都会在 executor 静默宿主上直接失效或假通过。**所有性能类 AC 一律用「相对同 revision fresh baseline 的降幅」表述。**

**R1 附则（硬要求）—— fresh baseline 必须三要素齐全，缺一即不得用于计算降幅。**
1. **同一 revision**：`git rev-parse HEAD` 的完整 commit hash **写死**在 baseline 日志头部，且与验收运行的 HEAD **逐字符相等**（不是「差不多」「同一天」）。
2. **同一命令**：`cargo test --lib daemon::workspace -- --test-threads=16`，**`--test-threads=16` 显式指定**（不得依赖默认并行度；本机默认随逻辑核数变化）。
3. **同一宿主状态说明**：运行时刻的负载说明——当时是否有其他 `cargo` / 编译 / 构建在跑、是否有本仓其他卡的测试在跑、记录方式（如 `tasklist` 快照或等价的同期进程清单）。

缺任一要素的 baseline **不得**作为 AC-2-2 / AC-3-4 的分母。**尤其禁止把本次定位卡的 3117.12s 直接拿来当分母**——那是 2026-11-29 13:06 的 `cargo test --lib daemon::workspace` 在另一批并行负载下的读数，revision、命令、宿主三要素都无法保证与 executor 开工时相同。baseline 必须在 executor 自己的工作机上、以自己开工的 HEAD、按上述三条现场重测。

**红线 R2 —— 「跑完」必须用计数闭合证明，不能用「没报错」代替。**
T6-02 的教训已升级为 `confirmed` 事实（`design-gate.md` C-13）：其原件 `docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt` 收集 2188、ok 1863、ignored 1、**从未产出 `test result:` 行**，`step2-summary.json` 记 `killed: true` / `returncode: 1` / `kill_reason: 900s 上限` → **324 个测试未执行**。因此凡涉及「跑完」的 AC，判据是 libtest 结果行的**算术闭合**：`passed + failed + ignored + filtered_out == 收集数`，且全量场景要求 `filtered_out == 0`。

⚠️ 口径陷阱（`design-gate.md` **E12** 的实例）：T6-02 那轮是 `cargo test --lib -- --skip snapshot_state`，收集 **2188**；本卡全量要求 `0 filtered out`，收集 **2253**。**两者差 65 个 snapshot_state 测试，AC-3-2 的 2253 基线不得用 2188 顶替。**

**E12 执行规则（任何跨运行计数比较都适用）**：必须同时确认两个字段一致 —— ①`running N tests`（收集数）②末尾 `filtered out` 数。**只看 `passed` 数会漏**，因为两次运行的 `passed` 都可能"看起来正常"。收集数不等即判**不可比**，不得用于计算降幅或闭合校验。

危险之处在于**两份日志都是真的、都无篡改**——所以无法靠「查日志有没有问题」发现，只能靠「比对前先核可比性」预防。

**红线 R4（v2 新增）—— 不得依赖 ambient 环境态证明修复。**
本 hang 的墙钟**正比于 `$HOME/.callwarden/callwarden.db` 的大小**（现 1.595 GiB，且是活体 daemon 正在写的库）。干净 CI 上该文件不存在或很小 → **hang 完全不发生**。这是它长期未被发现的原因，也意味着**跑一次现有套件无法证明修好了**。→ AC-0-6 强制要求一个不依赖 ambient 的验证手段（详见 §1.1 AC-0-6）。

**红线 R3 —— 本卡不产任何泄漏结论。**
本卡只产出「全量跑完」的日志作为下游前置证据。任何「泄漏不存在」的表述都不属于本卡的验收范围。

---

## 1. AC 列表

### 1.1 阶段 0：定因（step#0）

| AC | 条件（原子、可判） | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-0-1** | 归因核算存在，且**固定成本模型**能解释实测墙钟（±10%） | 人工读 `docs/evidence/wshang-step0-attribution.md`，复算 `夹具调用点数 × 2 × (主库字节 + wal 字节) ÷ 实测吞吐` vs 实测墙钟；**夹具调用点数必须用 §0bis 的规范命令当场重测**，不得沿用本文档的数字 | \|理论 − 实测\| / 实测 ≤ 10%；且算式里每个因数都附「来源：命令输出 / 实测」标注 | `wshang-step0-attribution.md` |
| **AC-0-2** | 指认**单一**主因 = **H5「夹具构造期全量 DB 哈希」**，份额 **≥99%** | 同上；份额 = (393.90 − 0.11) / 393.90 = **99.97%** | 主因唯一且为 H5；份额 ≥99%；须给出「夹具数 × 2 × DB 字节数」的实算 | 同上 |
| **AC-0-3** | 在本 revision、本执行环境上产出 **fresh baseline**：模块级与全量各一次，且**四要素齐全**（①开工 HEAD 完整 hash 逐字符校验；②命令显式含 `--test-threads=16`；③宿主负载说明；④**DB size 指纹：解析路径 + 主库字节数 + `-wal` 字节数 + 两文件 mtime**） | `cargo test --lib daemon::workspace -- --test-threads=16` 与 `cargo test --lib` 的原始日志 + 结果行 | 两条结果行齐全 **且四要素逐项在日志头部可查**；**缺任一要素即 AC-0-3 判 FAIL** | `docs/evidence/wshang-step0-baseline-module.log`、`...-full.log` |
| **AC-0-4** | ~~缩放实验三模型判定~~ | — | **N/A 作废**（理由见 `scope-revision-e7.md` §4.3：根因是每夹具固定 CPU 成本，与并发模型无关；结论可由公式直接得出，实验需 15 分钟且只确认已知） | — |
| **AC-0-5** | 插桩不污染被测路径（若保留插桩） | 同 16 子集开/关墙钟差 | ≤10%；**若插桩已按 §5 移除，本 AC 判 N/A** | — |
| **AC-0-6** | **验证手段不依赖 ambient DB 大小**：给出可复现脚本/命令，用**测试自造的已知大小文件**（如 512 MiB）验证 `DaemonState::default()` 耗时**不随文件增大而线性增长**（缓存生效）或 ≤ 常数上界 | 脚本 + 两次不同大小文件的实测耗时对比 | 大文件耗时 ≤ 小文件耗时 × 常数（不呈线性）；**且该验证在干净环境可独立跑，不要求预先存在 1.6 GiB 库** | `wshang-step0-attribution.md` §可复现验证 |

> ~~AC-0-4 的三模型判定规则（预先冻结，防止事后拟合）~~ —— **作废（AC-v2）**
>
> 原文三模型：`R≈1` 全局串行点 / `R≪1` 争用放大 / `R≈16` 每测试固定开销。
>
> **作废理由（诚实的自我更正）**：
> - 我当时注「事实 F3 已**排除**每测试固定开销模型」——**这条排除是错的**。而现在确认的 H5 恰恰就是「每测试固定开销」形态（每夹具一笔固定 CPU 哈希）。也就是说：**如果当时真做了这个实验，`R≈16` 会直接指向正确答案；是我用 F3 的错解释把它预先排除了。**
> - 现在根因已由直接测量确立（393.90s ≈ 理论 375.4s，差 5%），实验只能复核已知结论，且要花 15 分钟以上（随 DB 增大而恶化）。
> - 主理人已要求 executor 停止 baseline 作业，继续做缩放实验是浪费预算。
>
> **方法论教训（已入 `design-gate.md` G13）**：先验地「排除」某个模型，可能把正确答案排掉。**冻结实验规则的价值在于让数据说话，而不是用它替代实验。

### 1.1bis 降幅天花板推导（v2.1 修正，我 AC-v2 的错在此）

**我 AC-v2 曾写「模块级 ≥50×、全量 ≥10×」，两个都不可达。** 错因：我用了**单个测试**的比值 3581×（393.90s → 0.11s）外推整个套件，忽略了套件里还有 100+ 个**不做哈希**的测试在干活，比值必然被稀释。

修正后的上界推导（保守，假设 16/22 线程完美并行）：

| 项 | 模块级 | 全量 |
|---|---|---|
| 基线墙钟 | 3117.12s | 2690.79s |
| 夹具调用点数（口径见 §0bis） | 83 | 83（同一批） |
| 单夹具哈希 CPU | 393.90s（实测 `test_backup_missing_output_path_param`） | 同 |
| 哈希 CPU 总量 | 83 × 393.90 = **32,694 s** | 同 32,694 s |
| 折成墙钟（完美并行） | /16 = **2,043s**（占总 66%） | /22 = **1,486s**（占总 55%） |
| **修后墙钟下界** | ≈ **1,074s** | ≈ **1,205s** |
| **降幅天花板** | **≈2.9×** | **≈2.2×** |

→ **阈值定为 2.5× / 2×**，均低于天花板留余量。

**⚠️ 给 tester / reviewer 的明确预期**：**不要指望看到 50× 或 3581×。** 套件级的物理天花板就是 3.0× / 2.3×。看到 2.5× 就是成功，不是失败。

**真正的主判据仍然是 AC-2-1 / AC-3-3（`grep -c "over 60 seconds" == 0`）**，因为：
- 它**直接对应原始病灶**（libtest 60s watchdog 点名 94/146 个测试）；
- 它**不受天花板限制**——哈希移除后那些测试各自降到亚秒级（executor 实测小 DB 下 0.20s / 0.53s / 0.26s），60s 点名必然清零；
- 墙钟降幅只是辅助 sanity check。

**这也修正了我 §1.5 对 F3 的解释口径**：墙钟降幅天花板低，恰恰因为**非哈希部分占了 1/3~1/2**，而不是因为「争用放大」。

### 1.2 阶段 1：修复（step#1）
| AC | 条件 | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-1-1** | 改动与 AC-0-2 的主因**一一对应**：diff 必须触及 **H5 的两个修复点** —— ①`dispatch.rs` 的 `task_db_fingerprint_from_env` / `authority_id_from_env`（缓存）；②`workspace.rs` 的三夹具（`#[cfg(test)]` 专用构造） | 人工核对 `git show <commit>` 的 diff vs AC-0-2 结论 | 两个修复点都触及；主因之外的改动须逐条说明理由 | `docs/evidence/wshang-step1-fix-note.md` |
| **AC-1-2** | 不减小覆盖面：不删测试、不加 `#[ignore]`、不放宽断言；模块级 `passed` ≥ 185 | `git diff` 检查 `#[ignore]` / `#[test]` 数量差；模块级结果行的 passed 数 | `#[test]` 计数不减；新增 `#[ignore]` 数 = 0；passed ≥ 185 | 同上 |
| **AC-1-3** | `git status` 干净度：仅白名单文件被改；**step#0 的 +229 行插桩不得夹带进 fix 提交** | `git status --short` + `git show --stat` | 白名单外零改动；fix 提交不含插桩代码 | 同上 |
| **AC-1-4**（v2.1 增补机械检查式） | **禁止用构建剖面逃逸** | **四条机械检查，全部要过**：①`git show <commit> -- rust_ext/Cargo.toml` 输出为空；②验收命令文本中不含 `--release` 与 `--profile`；③环境无 `RUSTFLAGS` 含 `-C opt-level`（记录 `echo "$RUSTFLAGS"` 原值）；④**baseline 与验收两次运行的日志头部都记录 `rustc -V` 与「debug 剖面」标识**（如 `cargo test` 未加 `--release` 的完整命令行原文） | 4/4 过；任一失败判 FAIL。**理由**：debug sha2 ≈8.7 MB/s vs 优化实现 ≈707 MB/s（差 81×），用 release 会让 375s→4.8s「问题消失」，属掩盖非修复 | 同上 |
| **AC-1-5**（v2 新增） | **修正仓内错误注释**：`dispatch.rs:4020-4025` 把成因写成「磁盘 thrash 会拖到 100+s」，实测 IO 仅 1.01s、真实成因是 debug sha2 CPU 且量级 393s。须改为正确成因与量级 | 读 diff 中该注释段 | 注释不再归因于磁盘 thrash；量级不再写「数百 MB / 100+s」 | 同上 |
| **AC-1-6**（v2 新增） | **缓存必须键化（按 canonical path），不得用进程级一次性 `OnceLock`** | 读 diff 实现 | 缓存值必须与前一次解析出的路径绑定；`CW_DAEMON_TASK_DB` 变更后必须重算（理由：`config.rs:695` 的测试会在 `DAEMON_ENV_LOCK` 内改该 env，裸 OnceLock 会让 `default()` 返回值依赖测试执行顺序） | 同上 |

### 1.3 阶段 2：护栏回归 + 模块级验收（step#2）

| AC | 条件 | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-G1** | `:memory:` 回退语义未被破坏：`test_restore_rejects_in_memory_db`、`test_registry_open_in_memory_initializes_schema`、`test_registry_open_in_memory_writes_schema_version` 全绿 | 定向运行 + `--exact` 结果 | 3/3 passed | `wshang-step2-module-acceptance.md` |
| **AC-G2** | 属主守卫语义未被破坏（**v2 降权**：H3 已非主因，本项由「主因护栏」降为「回归护栏」），既有测试全绿 | 定向运行属主相关测试集 | 全绿 | 同上 |
| **AC-G3**（v2 新增） | **env 隔离未被缓存破坏**：`config.rs` 的 `IsolatedDaemonEnv` 相关测试全绿（含 `test_apply_env_overrides_task_db`） | 定向运行 `cargo test --lib daemon::config` | 全绿；这是 AC-1-6 键化缓存的直接反证面 | 同上 |
| **AC-G4**（v2 新增） | **`authority_id` pin 语义未变**：`dispatch` 的 authority/fingerprint 相关测试全绿 | 定向运行 `cargo test --lib daemon::dispatch` | 全绿 | 同上 |
| **AC-2-1** | 模块级 `grep -c "has been running for over 60 seconds" == 0` | 原始日志 grep | 计数 = 0，且运行确实跑完了 185+ 测试 | 同上 |
| **AC-2-2** | 模块级墙钟相对 **AC-0-3 fresh baseline** 的降幅 **≥2.5×**（v2.1 修正，原 ≥50× 在构造上不可达，见 §1.1bis） | 两次结果行相除 + 第 4 要素（DB size）逐项比对 | `baseline_wall / new_wall ≥ 2.5` **且** DB size 指纹一致（不一致判不可比） | 同上 |
| **AC-2-3** | 模块级计数闭合且 0 failed：`passed + failed + ignored + filtered_out == 收集数`，failed == 0 | 结果行算术 | 闭合成立；failed = 0 | 同上 |

### 1.4 阶段 3：全量验收 + 解锁证据（step#3）

| AC | 条件 | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-3-1** | `cargo test --lib` 完整跑完：`filtered out == 0`，进程 `exit 0` | 结果行 + shell 退出码 | `0 filtered out`；exit 0 | `docs/evidence/wshang-step3-full-suite-acceptance.md` + 原始日志 |
| **AC-3-2** | 全量计数闭合且 0 failed：`passed + failed + ignored == 收集数` | 结果行算术 | 闭合成立；failed = 0；collected ≥ 2253 | 同上 |
| **AC-3-3** | 全量 `grep -c "has been running for over 60 seconds"` 显著下降并记录数值（目标 0，若不为 0 须给出残余项清单） | 原始日志 grep | 记录实测值；>0 时附残余清单与归属判定 | 同上 |
| **AC-3-4** | 全量墙钟相对 **AC-0-3 fresh baseline（全量）** 的降幅 **≥2×**（v2.1 修正，原 ≥10× 在构造上不可达，见 §1.1bis） | 两次结果行相除 + DB size 指纹比对 | `baseline_wall / new_wall ≥ 2` **且** DB size 一致 | 同上 |
| **AC-3-5** | 解锁证据可被下游直接引用：日志绝对路径 + 结果行原文 + 收集数，写在一处，供 T6-02 复验卡作前置放行证据 | 人工读证据文件 | 三要素齐全，无「见上」「同前」这类悬空引用 | 同上 |

---

## 2. 人工 AC 说明（怎么测、判据是什么）

本卡 AC 全部可自动化采集（grep / 算术 / 定向 cargo test），**无人工判断型 AC**。下列两项带主观性，执行方式在冻结时已写明：

- **AC-0-2（v2）**：不做人工裁量。判据是「主因 = H5，且份额 ≥99%，且给出夹具数 × 2 × DB 字节的实算」。若份额 <99%，判 FAIL，executor 不得改写口径凑过——须回 planner 说明是否有第三个未知因子。
- **AC-1-1（v2）**：判据是「diff 触及 H5 的两个修复点」。集合外改动逐条说明，由 reviewer 判是否越界。
- **AC-0-6（v2 新增，唯一需要设计的一项）**：executor 自选验证形态，但必须满足两条硬性——①用**测试自造的已知大小文件**，不依赖 ambient 库；②对比**至少两个不同大小**的输入，证明耗时**不呈线性增长**。「0.11s 因为 env 指向小文件」这个观察**不能**单独充当 AC-0-6 的证据（那是环境逃逸，不是修复生效）。

## 3. 缺口与已知边界

| 编号 | 缺口 | 影响 |
|---|---|---|
| G-1 | ~~F3 揭示模块级墙钟受争用放大支配~~ **v2 更正**：墙钟主要正比于 **ambient DB 大小**（1.595 GiB 且还在长），不是争用。同机隔天重测会不同 | 这是**本卡最危险的 flaky 源**。→ AC-0-3 第 4 要素（DB size 指纹）+ AC-2-2/3-4 的「指纹不一致判不可比」是硬性防伪，不靠放宽阈值 |
| G-2 | 「over 60 seconds」是 libtest 的内建 watchdog，阈值不可配置 | AC-2-1 / AC-3-3 只能用它作观测口径；已在契约中注明该口径不可调到更细粒度 |
| G-3 | ~~T6-02 的 1863/2188/324 具体数字仓内无可解析原件~~ **已结清**：原件在 `docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt`，本轮六条命令一次复现，转 `confirmed`（`design-gate.md` C-13） | 不影响本卡 AC；口径陷阱（2188 vs 2253 差 65 个 snapshot_state）已写进红线 R2 |
| G-4 | 本卡不覆盖 Linux CI 的**执行** | but **v2 更正**：DB 全量哈希是**跨平台**的（`task_db_fingerprint_from_env` 无 `cfg` 分支），所以 hang 在 Linux 同样存在——只是本卡不在 Linux 上取证。→ 记 residual risk，不属 Tester 的 FAIL 依据 |
| **G-5**（v2 新增） | **本 hang 在干净 CI 上不复现**（无 `~/.callwarden/callwarden.db` → 哈希成本可忽略） | 这是「活到今天没被发现」的原因。→ AC-0-6 强制要求 ambient 无关的验证手段，否则修复无法被 CI 保护 |
| **G-6**（v2 新增） | 工作树有 executor 的 **+229 行未提交插桩**，我发布过的行号已偏移约 +205 | AC 一律用符号名 + 代码内容锚定，**不得用行号**；AC-1-3 要求 fix 提交不得夹带插桩 |
