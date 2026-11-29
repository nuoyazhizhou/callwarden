# 验收条件映射（AC-Map）—— daemon-workspace-test-hang

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R0 初版 / R2 复核后定稿（R2 的 D2 时间线复核未推翻验收设计，只收紧了 AC-2-2 的口径）
- **生成时间**: 2026-11-29 21:15 +0800
- **依据 HEAD**: `e0c1ff3`
- **追溯唯一落点**: [`task-map.md`](./task-map.md)
- **AC 版本**: `AC-v1`（冻结于建单时；任何修订须由 planner 追加最小修订并保留本版）

---

## 0. 本 AC 集的三条设计红线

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

**红线 R3 —— 本卡不产任何泄漏结论。**
本卡只产出「全量跑完」的日志作为下游前置证据。任何「泄漏不存在」的表述都不属于本卡的验收范围。

---

## 1. AC 列表

### 1.1 阶段 0：定因（step#0）

| AC | 条件（原子、可判） | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-0-1** | 归因表存在，且四类等待份额（conn Mutex / 文件系统 IO / 属主 SID 探测 / 其他）数值合计 **≥80%** 的实测测试墙钟 | 人工读 `docs/evidence/wshang-step0-attribution.md`，把四类份额数值相加 | 求和 ≥80%；表内每格有「测量方法 + 原始计数」两列，无空值 | `wshang-step0-attribution.md` |
| **AC-0-2** | 指认**单一**主因，其份额 **≥60%** | 同上，读表 | 主因唯一；份额 ≥60%；成因为 `H1 / H2 / H3 / H4` 之一或明确的其他命名项（不得写「三者共同作用」） | 同上 |
| **AC-0-3** | 在本 revision、本执行环境上产出 **fresh baseline**：模块级与全量各一次，且**三要素齐全**（①开工 HEAD 完整 hash 写死并逐字符校验；②命令显式含 `--test-threads=16`；③宿主负载说明——是否有其他 cargo/编译/测试在跑及记录方式） | `cargo test --lib daemon::workspace -- --test-threads=16` 与 `cargo test --lib` 的原始日志 + 结果行 | 两条结果行齐全 **且**三要素逐项在日志头部可查；**缺任一要素即 AC-0-3 判 FAIL**（该 baseline 不得用于 AC-2-2 / AC-3-4 的分母） | `docs/evidence/wshang-step0-baseline-module.log`、`...-full.log` |
| **AC-0-4** | 缩放实验：取**同一固定 16 个**来自 `≥60s` 清单的测试，分别在 `--test-threads=1` 与 `--test-threads=16` 下跑，记录墙钟比 `R = wall(1) / wall(16)`，并给出与三模型的判定 | 两次运行的原始日志 + 结果行；`R` 由结果行算出 | `R` 有数值；判定写清属于哪一模型：`R≈1` → 全局串行点；`R≫1` → 争用放大；`R≈16` → 每测试固定开销。**判定必须与实验数据一致** | `wshang-step0-attribution.md` §缩放 |
| **AC-0-5** | 插桩默认关闭且不污染被测路径：同一 16 测试子集，插桩开启 vs 关闭的墙钟差 **≤10%**；`cargo test` 默认路径不进入插桩分支 | 两次运行的墙钟 + `grep` 确认插桩受 env 开关/其它默认关闭条件控制 | 墙钟差 ≤10%；默认路径无插桩调用（代码可读证明） | 同上 |

> AC-0-4 的三模型判定规则（预先冻结，防止事后拟合）：
> 设单测试关键区时长 `T`、测试数 `n=16`、线程数 `w`。
> - **全局串行点**（共享资源被独占、无放大）：`wall(1)=wall(16)=nT` → `R≈1`
> - **争用放大**（Windows SRWLOCK 护航、SQLite busy 重试放大）：`wall(16) ≫ nT` 且 `wall(1) ≈ nT` → `R ≪ 1`，且 `wall(16)/nT > 3`
> - **每测试固定开销**（无争用，如每测试一次 AV 扫描）：`wall(1)=nC`、`wall(16)≈C` → `R≈16`
>
> 注：`requirements-brief.md` 事实 F3 已**排除**「每测试固定开销」模型（两数据集互相矛盾）。本实验是独立复核，不是重复论证。

### 1.2 阶段 1：修复（step#1）

| AC | 条件 | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-1-1** | 改动与 AC-0-2 的主因**一一对应**：diff 触及的锚点必须是主因对应的锚点（`H1→init_conn/open/get_or_init_resources`；`H2→read_conn`；`H3→check_path_owner/probe_admin_membership/get_file_owner_sid`） | 人工核对 `git show <commit>` 的 diff vs AC-0-2 结论 | 锚点匹配；若 diff 含主因之外的改动，须在报告中逐条说明理由 | `docs/evidence/wshang-step1-fix-note.md` |
| **AC-1-2** | 不减小覆盖面：不删测试、不加 `#[ignore]`、不放宽断言；模块级 `passed` ≥ 185（其他卡新增可使其变大，不可变小） | `git diff` 检查 `#[ignore]` / `#[test]` 数量差；模块级结果行的 passed 数 | `#[test]` 计数不减；新增 `#[ignore]` 数 = 0；passed ≥ 185 | 同上 |
| **AC-1-3** | `git status` 干净度：仅本卡白名单文件被改；不夹带 last-gasp 卡在途改动 | `git status --short` + 逐个文件归属确认 | 白名单外文件零改动 | 同上 |

### 1.3 阶段 2：护栏回归 + 模块级验收（step#2）

| AC | 条件 | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-G1** | `:memory:` 回退语义未被破坏：`test_restore_rejects_in_memory_db`、`test_registry_open_in_memory_initializes_schema`、`test_registry_open_in_memory_writes_schema_version` 全绿 | 定向运行 + `--exact` 结果 | 3/3 passed | `wshang-step2-module-acceptance.md` |
| **AC-G2** | 属主守卫语义未被破坏：`ownership_allows` / `TestOwnershipProbe` / `probe_admin_membership` 消费方的既有测试全绿；admin 判定不得因缓存而改变方向 | 定向运行属主相关测试集 + 人工核对缓存键（若加缓存，键必须是「进程令牌」而非「路径」） | 全绿；缓存语义证明写在证据文件里 | 同上 |
| **AC-2-1** | 模块级 `grep -c "has been running for over 60 seconds" == 0` | 原始日志 grep | 计数 = 0（注意：0 也意味着日志里**不应**再有 libtest watchdog 行；需同时确认运行确实跑完了 185+ 测试） | 同上 |
| **AC-2-2** | 模块级墙钟相对 **AC-0-3 fresh baseline** 的降幅 **≥10×** | 两次结果行相除 | `baseline_wall / new_wall ≥ 10` | 同上 |
| **AC-2-3** | 模块级计数闭合且 0 failed：`passed + failed + ignored + filtered_out == 收集数`，failed == 0 | 结果行算术 | 闭合成立；failed = 0 | 同上 |

### 1.4 阶段 3：全量验收 + 解锁证据（step#3）

| AC | 条件 | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-3-1** | `cargo test --lib` 完整跑完：`filtered out == 0`，进程 `exit 0` | 结果行 + shell 退出码 | `0 filtered out`；exit 0 | `docs/evidence/wshang-step3-full-suite-acceptance.md` + 原始日志 |
| **AC-3-2** | 全量计数闭合且 0 failed：`passed + failed + ignored == 收集数` | 结果行算术 | 闭合成立；failed = 0；collected ≥ 2253 | 同上 |
| **AC-3-3** | 全量 `grep -c "has been running for over 60 seconds"` 显著下降并记录数值（目标 0，若不为 0 须给出残余项清单） | 原始日志 grep | 记录实测值；>0 时附残余清单与归属判定 | 同上 |
| **AC-3-4** | 全量墙钟相对 **AC-0-3 fresh baseline（全量）** 的降幅 **≥10×** | 两次结果行相除 | `baseline_wall / new_wall ≥ 10` | 同上 |
| **AC-3-5** | 解锁证据可被下游直接引用：日志绝对路径 + 结果行原文 + 收集数，写在一处，供 T6-02 复验卡作前置放行证据 | 人工读证据文件 | 三要素齐全，无「见上」「同前」这类悬空引用 | 同上 |

---

## 2. 人工 AC 说明（怎么测、判据是什么）

本卡 AC 全部可自动化采集（grep / 算术 / 定向 cargo test），**无需人工判断型 AC**。唯一带主观性的是 **AC-0-2（主因指认）** 与 **AC-1-1（diff 与主因对应）**，二者的执行方式在冻结时已写明：

- **AC-0-2**：不做人工裁量。判据是「归因表里份额最大的单项，且该数值 ≥60%」。若最大项 <60%，则该 AC **判 FAIL**，executor 不得改写口径凑过，须回 planner 修订（届时说明主因分散，需拆分卡片）。
- **AC-1-1**：判据是「diff 触及的锚点 ∈ 主因对应的锚点集合」，锚点集合已在 `symbol-anchor.md` 表中固定。集合外改动逐条说明，由 reviewer 判是否越界。

## 3. 缺口与已知边界

| 编号 | 缺口 | 影响 |
|---|---|---|
| G-1 | F3 揭示模块级墙钟受争用放大支配，fresh baseline 仍会有 ±30% 波动 | AC-2-2 / AC-3-4 用 10× 阈值留足余量；不设更严阈值，避免 flaky 判决 |
| G-2 | 「over 60 seconds」是 libtest 的内建 watchdog，阈值不可配置 | AC-2-1 / AC-3-3 只能用它作观测口径；已在契约中注明该口径不可调到更细粒度 |
| G-3 | ~~T6-02 的 1863/2188/324 具体数字仓内无可解析原件~~ **已结清**：原件在 `docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt`，本轮六条命令一次复现，转 `confirmed`（`design-gate.md` C-13） | 不影响本卡 AC；口径陷阱（2188 vs 2253 差 65 个 snapshot_state）已写进红线 R2 |
| G-4 | 本卡不覆盖 Linux CI | AC 全部在 Windows 本机采集；Linux 分支（`#[cfg(unix)]` 没有 SID 探测）未被本卡 AC 覆盖，须在 reviewer 意见里作为残余风险评估，不属于 Tester 的 FAIL 依据 |
