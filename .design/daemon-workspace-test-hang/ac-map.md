# 验收条件映射（AC-Map）—— daemon-workspace-test-hang

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R0 初版 / R2 复核 / R3 修订（AC-v2）/ **AC-v2.2 终版（本轮冻结，不再改）**
- **生成时间**: 2026-11-30 02:20 +0800（AC-v2.6）；**v2.7 勘误** 2026-11-30 15:19 +0800
- **依据 HEAD**: `633fca6`（step#0 完整提交链）
- **追溯唯一落点**: [`task-map.md`](./task-map.md)
- **AC 版本**: ~~v1~~ ~~v2~~ ~~v2.1~~ ~~v2.2~~ ~~v2.4~~ ~~v2.5~~ ~~v2.6~~ → **`AC-v2.7`（当前有效）**
- **v2.6 修的两处**：①`h₂` 不可辨识（撤回「便宜 27%」，M1 收益改区间 **1.73×~2.46×**，用同轮墙钟配对）②夹具数 **83 恒定**（撤回「83/85 双口径」，85 是注释行误计）
- **v2.7 修的一处**：AC-1-7 冻结名勘误——`test_task_db_fingerprint_contract` 从未存在，实读 `workspace.rs`（AC-1-7 契约测试）实际测试名为 `task_db_fingerprint_is_nonempty_hex_when_env_set`，两处引用更正（详见 §0septies 末勘误节；判据强度不变）

> **AC-v1 → v2 → v2.1 → v2.2 → v2.3 变更摘要**（**v2.3 为终版**）
> | AC | v1 | v2.2（终版） |
> |---|---|---|
> | AC-0-2 | H1–H4 之一，≥60% | **H5 夹具全量哈希，≥99%** |
> | AC-0-3 | 三要素 | **六要素**（+DB size 指纹 +S1/S2 档位标尺 +page cache 状态） |
> | AC-0-4 | 缩放实验三模型 | **取消（N/A）** |
> | AC-0-6 | — | **新增**：不得依赖 ambient DB 大小 |
> | AC-1-1 | 触及 H5 两个修复点 | **收窄为仅 `workspace.rs` 构造函数**（`dispatch.rs` 不可达） |
> | AC-1-4 | — | **新增**：禁止构建剖面逃逸（四条机械检查） |
> | **AC-1-6** | 键化缓存两条判据 | **N/A（v2.5 作废）**：D+ 不引入缓存，要求移交 O-06 |
> | **AC-1-7** | — | **新增（v2.5）**：防 MASKING，须留指纹契约测试，**L3 串行为验收必跑**（§0septies） |
> | **AC-1-8** | — | **新增（v2.5）**：`#[cfg(test)]` 隔离验证（产物 `grep -ac`，`-a` 必须） |
> | AC-2-1 | 计数 == 0 | **升为唯一 PASS/FAIL 判据**（档位无关） |
> | AC-2-2 | ≥10× | **降为参考值，不参与判决**（v2 曾 ≥50×、v2.1 曾 ≥2.5×，均因**档位依赖**作废） |
> | AC-3-4 | ≥10× | **降为参考值，不参与判决** |

---

## 0ter. 为什么降幅不能当硬判据（AC-v2.2 的核心裁决）

**一句话：单夹具哈希成本本身随宿主状态变化 3–4.6 倍，所以「降幅」不是修复的函数，是「修复 × 档位」的函数。**

实测到的档位（同一份 1.5948 GiB 库、同一测试）：

| 档位 | 单夹具墙钟 | 隐含吞吐 | 环境 |
|---|---|---|---|
| 慢档 | 393.90s / 403.21s | 8.1–8.3 MiB/s | 有并发 cargo/rustc 争内存带宽 |
| 快档 | 120.79s / 126.96s / 140.80s | 23–27 MiB/s | 宿主较空闲 |
| 第三档（`cas.db` 120.6 MiB，无 wal） | 6.39s | 38.4 MiB/s | 小文件 + page cache 驻留 |

代入修复后的可达比值：

| baseline 落在 | 哈希折墙钟(/16) | 修后下界 | **实际可测比值** |
|---|---|---|---|
| 慢档 | ≈2,093s（占基线 67%） | ≈1,025s | **≈3.0×** |
| 快档 | ≈642s（占基线 21%） | ≈2,475s | **≈1.26×** |

→ **反直觉陷阱：越干净的验收环境，降幅越难看。** 若 tester 在空闲机器取 baseline，即使修复完全正确也只能测到 ≈1.26×，撞不达任何 ≥2.5× 之类的阈值 → **误判 FAIL**。

**因此终版裁决**：
- **AC-2-1（`over 60 seconds` 计数 == 0）是唯一 PASS/FAIL 依据** —— 它**档位无关**：哈希移除后每个夹具降到亚秒级（实测小 DB 下 0.20 / 0.53 / 0.26s），60s 点名必然清零。
- **降幅只作参考**：报告须写「本次档位 + 实测比值 + 是否落在理论区间」，**不参与判决**。
- 若要恢复降幅为硬判，**必须按 §0quater 的档位标尺归一化**，缺一步都不可比。

---

## 0bis. 夹具调用点数的规范计数口径 —— **83 恒定**

> **v2.6 更正**：v2.5 曾写「83（成本口径）/ 85（对账口径）」双口径。**85 是我和另一位 executor 的脚本把注释行误当调用点的结果，已作废。** 主理人三 revision 实查 + 我独立复算，结论一致：

**三 revision 逐个核（我实跑 `git show <rev>:workspace.rs` 逐行分类）**：

| revision | `make_state` 净调用 | `_with_data_root` | `_with_file_registry` | **合计** |
|---|---|---|---|---|
| `8efea3c^`（插桩前） | 27 | 50 | 6 | **83** |
| `8efea3c`（插桩后） | 27 | 50 | 6 | **83** |
| HEAD | 27 | 50 | 6 | **83** |

**`8efea3c` 只多了一行注释（`make_state` 的注释数 1→2），没多调用点 ⇒ 净调用恒为 83。**

**单一权威口径 = 83。** 不再有 85。

**为什么 85 是错的**：`make_state` 有 2 行注释（`:796`、`:4289`）含 `make_state()` 字样。把注释当调用点会得 30−1+50+6=85。**注释不执行、不付哈希钱**，故 83 才是「谁真的付钱」的口径。

**规范命令（复算必须用这一条）**：

```bash
F=rust_ext/src/daemon/workspace.rs
# 文本命中（含定义与注释，仅用于对账，不等于调用点）
grep -oE 'make_state(_with_data_root|_with_file_registry)?\(' $F | sort | uniq -c
# 定义行（剔除）
grep -nE 'fn +(make_state|make_state_with_data_root|make_state_with_file_registry)\s*\(' $F
# 真实调用点 = 文本命中 − 定义行 − 注释行
grep -nE '(make_state|make_state_with_data_root|make_state_with_file_registry)\(' $F \
  | grep -vE 'fn +\w+\(' | grep -vE '^[0-9]+:\s*//' | wc -l
```

**⚠️ 仍要求当场重测，不得直接引用 83**：其他卡新增测试会新增夹具调用。AC-0-1 的算式必须写「N（命令③输出，重测时间/HEAD:____）」。文档的 83 只作量级校验（落在 80–90）。

**历史留痕（四版）**：planner 84 → 主理人 `grep -c` 88 → 两位 executor 85 → **逐行分类定 83（恒定）**。**故终版钉命令不钉数字。**

---

## 0quater. 档位标尺（若要使用降幅，本节为强制前置）

**核心问题（executor 发现，我复核确认）**：修复后单测试只付 **1** 次哈希，不是 2 次。键化缓存是**进程级**的，`--exact --test-threads=1` 是冷进程 → 第 1 次调用仍全量算、第 2 次才命中。

```
修复前 T_fixture  = 2h
修复后 T_fixture' = 1h        ⇒ T_fixture' ≈ T_fixture / 2
```

→ 用「慢档 ≥300s / 快档 ≤150s」这种**原始秒数**判档会失效：慢档修复后 ≈197s 落进 150–300s 的**未分类空档**，根本判不出档。

### 规范做法（推荐，两侧都归一成「1 次哈希」）

**baseline 与验收两侧都用同一标尺命令，且强制 `CW_DAEMON_AUTHORITY_ID` 非空**：

```bash
CW_DAEMON_AUTHORITY_ID=probe \
CARGO_TARGET_DIR=<树外> \
  cargo test --lib \
    --exact daemon::workspace::tests::test_backup_missing_output_path_param \
    -- --test-threads=1 --nocapture
```

**为什么两侧可比**：`authority_id_from_env()`（`dispatch.rs:3056-3060`）在 `CW_DAEMON_AUTHORITY_ID` 非空时**提前 return**，跳过它那次 `task_db_fingerprint_from_env()` 调用 ⇒ `default()` 只付 **1 次哈希**。我已实读确认该早返回存在。

| 时刻 | 未设 env | **设 env（规范做法）** |
|---|---|---|
| 修复前 | 2h | **1h** |
| 修复后 | 1h（第 2 次命中缓存） | **1h** |

→ **两侧都是 1h，直接相除即可，不需除以 2、也不需猜档。**

**安全性标注**：`test_backup_missing_output_path_param` 只断言 `error.code == "invalid_params"`，不读 `authority_id` ⇒ 设该 env 不改变断言结果。**须 executor 实跑确认后写入证据**（登记 `assumption`；若被推翻改用归一化除法：`h = T/2`（前）、`h' = T'`（后），判 `|h'−h|/h ≤ 20%`）。

### 档位判定：S1/S2 双跑（主理人设计，我采纳并核实）

**为什么必须双跑**：单跑只能得到「当前档 + 当前哈希次数」的混合结果，无法区分「档位变了」与「修复生效了」。双跑可以**把「每夹具 2 次哈希」从「读代码推出」变成「实测钉死」**，零额外成本。

```
【baseline 时刻，同一窗口内，顺序固定】
  S1: <bin> --exact --test-threads=1 daemon::workspace::tests::test_backup_missing_output_path_param
      → T_2x   （默认 env，付 2 次哈希）
  S2: CW_DAEMON_AUTHORITY_ID=probe <bin> --exact --test-threads=1 <同一个 test>
      → T_1x   （authority_id_from_env 提前 return，跳过它那次 fingerprint ⇒ 只付 1 次）

【因子自检】0.4 ≤ T_1x / T_2x ≤ 0.6（理论 0.5）
  不成立 ⇒ 「每夹具 2 次哈希」模型被证伪，降幅一律不可用（且 C2 的 H5 核算需重做）

【档位判定用 T_1x = h】慢档 h ≥ 150s ／ 快档 h ≤ 80s
【修复后同窗口跑 S2 得 h'】同档判据 |h' − h| / h ≤ 20%
```

**为什么判档用 `T_1x` 而不是 `T_2x`（这条是本设计的关键）**：键化缓存是**进程级**的，修复后单测试只付 **1** 次哈希 ⇒ `T_2x' ≈ T_2x / 2`。若用 `T_2x` 判档，慢档 393.90s 在修复后会变成 ≈197s，**落进 150–300s 的分类空档，判不出档**。用 `T_1x`（单次哈希成本）则两侧天然同量纲。

我已实读确认 `authority_id_from_env()`（`dispatch.rs:3056-3060`）在 `CW_DAEMON_AUTHORITY_ID` 非空时提前 return，确实跳过那次 `task_db_fingerprint_from_env()` 调用。

### 降幅使用规则

| 步骤 | 规则 |
|---|---|
| ① 两侧 S1+S2 都跑 | 必须**与各自 baseline / 验收 run 同一窗口**（档位来自内存压力与 page cache，事后补测无意义） |
| ② 因子自检 | `0.4 ≤ T_1x/T_2x ≤ 0.6`，不成立则降幅**一律不可用** |
| ③ 判档 | 用 `h = T_1x` 与 §0ter 三档表比对，落档写入证据 |
| ④ 同档 | 降幅**可用**作参考值；慢档理论 ≈3.0×、快档 ≈1.26× |
| ⑤ 跨档 | 降幅**不可比**，报告只写「跨档，仅认 AC-2-1」 |
| ⑥ 无标尺 | 降幅**一律不可用**，不得拿来当证据 |

**⚠️ 即使同档，降幅也不恢复 PASS/FAIL 地位**。判决只认 AC-2-1 / AC-3-1 / AC-3-2 / AC-3-3。

### ⚠️ 禁跨文件大小折算（主理人补充推论，我核实成立）

实测吞吐随**文件大小**变化（`cas.db` 120.6 MiB → **38.4 MiB/s**，vs 1.59 GiB → 8.3–27 MiB/s），因为 page cache 驻留率不同。

⇒ **任何「按比例把 A 文件的吞吐折算到 B 文件」的推算都无效。** 只能**同文件、同档**比较。C2 的 H5 核算里，吞吐必须取自**与目标同尺寸**的测量（即 1.59 GiB 库的实测值），不得用 `cas.db` 的 38.4 MiB/s。

### 物理核约束（主理人补充；我核过：本机 16 物理 / 22 逻辑，2.5 GHz）

- 模块级 `--test-threads=16` = **物理核数**，完美匹配 → 「折墙钟 /16」成立
- 全量默认并行度 22 = 逻辑核，**超订到 16 物理核**（22/16 = 1.375）→ 「/22」偏乐观

**通则（已入 `design-gate.md` G14）**：**算并行天花板时分母用物理核，不用线程数。** 线程超订时 `wall × threads` 会高估可用 CPU 总量。

---

## 0sexies. AC-0-2 份额的两种口径（v2.4，executor 提出，我裁决）

同一个 H5，有**两个都正确但定义不同**的份额。必须并列，不得只报一个。

| 口径 | 数值 | 定义 | 优点 | 缺点 |
|---|---|---|---|---|
| **probe 法（主判据）** | **99.87%** | `other` / 测试墙钟 = 63.6861 / 63.77。`other` 是 `ForcedTimer` 包 `WorkspaceDaemonState::with_data_root` **整体** | **同一运行内直接测量**，不依赖跨运行假设 | 严格说是「**`with_data_root` 占比**」，含其中非哈希开销 |
| **差分法（交叉验证）** | **99.97%** | `(冷态总 − 微文件总) / 冷态总` = (393.90 − 0.11) / 393.90 | 更接近「**与 DB 大小相关的部分**」占比 | 依赖「两次运行档位一致」的隐含假设（而实测档位差 3.3 倍，该假设不成立） |

**裁决：主判据用 probe 法 99.87%**，理由：executor 的冷/热实测证明**档位差 3.3 倍**，差分法的隐含假设不成立；probe 法在同一次运行内测量，不跨档。

**但 99.87% 含多少非哈希开销？我用 executor 的三档数据反解**（`AC-0-6` 自造文件数据，可自行复算）：

| DB MiB | `other` | 差分斜率 |
|---|---|---|
| 64 | 2.4775 s | — |
| 512 | 17.8215 s | (17.8215−2.4775)/448 = **0.03425 s/MiB** |
| 1633.1 | 63.6861 s | (63.6861−17.8215)/1121.1 = **0.04092 s/MiB** |

斜率随文件增大而增大（0.0343 → 0.0409，**+19%**）⇒ **不是完美线性**，与 executor 观察到的「斜率随 page cache/争用浮动」一致。

用首尾两点估截距：`2.4775 − 64 × 0.03901 ≈ −0.02 s`（近 0，略负）。⇒ **`with_data_root` 里与 DB 大小无关的固定开销 < 0.3 s（< 0.5%）**，即 **99.87% 中至少 99.4% 是纯哈希**。

**结论**：两法都远超 AC-0-2 的 ≥99% 门槛，且截距分析证明 probe 法未被非哈希开销显著污染。**判定不受口径选择影响**。证据文件须并列两法 + 本段截距分析，让 reviewer 能自行复算。

---

## 0quinquies. AC-0-3 ① 的例外规则（v2.4，我 AC 设计的漏洞，executor 撞上后修）

**问题**：我原写「两腿 HEAD **逐字符相等**」。但本卡在**共享工作树**上执行，其他卡（last-gasp）会持续提交 docs-only commit。executor 实测两腿分别是 `ca58f07` 与 `1b02068`——中间插进了一个 last-gasp 的证据提交。

**若按字面判**：AC-0-3 判 FAIL → 但被测代码完全没变 → **AC 在共享工作树下永远无法通过**。这是我的 AC 设计漏洞。

**例外规则（最小修订）**：

```
若 HEAD1 ≠ HEAD2：
  git diff --stat <HEAD1> <HEAD2> -- rust_ext/   ← 被测路径
  输出为空  ⇒ AC-0-3 ① 判 PASS（同一被测版本）
  输出非空  ⇒ 判 FAIL（被测代码确实变了，baseline 作废）
证据要求：两个完整 hash + 上面那条命令的原样输出，一起写入 baseline 日志头
```

**⚠️ 例外**：diff 必须限定**被测路径**（`rust_ext/`），不得用全仓 diff——否则 docs/evidence 的改动会让 diff 非空而误判 FAIL。同理不得用 `-- .` 或省略路径。

**这条例外的代价（如实登记）**：例外放宽了「同一 revision」的严格性，理论上存在「两腿之间插入了影响测试行为的非 `rust_ext/` 改动」的漏网可能（如 `.cargo/config.toml`、环境脚本）。**缓解**：AC-0-3 要素③（宿主负载/环境说明）+ 要素⑥（档位）已覆盖环境态；若 reviewer 认为不充分，可要求追加 `git diff --stat <HEAD1> <HEAD2>` 全量输出备查。

---

## 0. 本 AC 集的四条设计红线

**红线 R1 —— 不用 3117s 作绝对锚。**
`requirements-brief.md` §2.1 事实 F3：模块级每测试吞吐比全量低 14 倍，说明模块级墙钟受**争用放大**支配，不是稳定的可复现常量。任何「从 3117s 降到 300s」式的绝对锚都会在 executor 静默宿主上直接失效或假通过。**所有性能类 AC 一律用「相对同 revision fresh baseline 的降幅」表述。**

**R1 附则（硬要求）—— fresh baseline 必须六要素齐全（AC-v2.3）**
1. **同一 revision**：`git rev-parse HEAD` 的完整 commit hash **写死**在 baseline 日志头部，与验收运行的 HEAD **逐字符相等**。
2. **同一命令**：`cargo test --lib daemon::workspace -- --test-threads=16`，**`--test-threads=16` 显式指定**（= 本机物理核数 16；不得依赖默认并行度）。
3. **同一宿主状态说明**：跑前 `Get-Process` 快照，说明有无其他 `cargo`/`rustc`/本仓其他卡的测试在跑。
4. **DB size 指纹**：解析路径 + **主库字节数（主决定项）** + `-wal` 字节数（辅助） + 两文件 mtime。
5. **档位标尺 S1+S2**：按 §0quater 双跑（`T_2x` / `T_1x`），**与 baseline 同一窗口**，并做因子自检 `0.4 ≤ T_1x/T_2x ≤ 0.6`。
6. **page cache 状态**：跑前该库是否已驻留内存（用同窗口 S1 的 `T_2x` 反推吞吐落档作代理，或直接记「首次 / 非首次」）。

**关于第 4 要素的主/辅划分（v2.2 明确）**：
- **主决定项 = 主库字节数**（现 1,594.8 MiB）。哈希量 `2 × (db + wal)`，WAL 现仅 0.70 MiB，**占 0.04%** ⇒ 无论 WAL 怎么变，1.59 GiB 主库这一项逃不掉。
- **⚠️ 但不能写「WAL 一定是小量」**：executor 反算出**双解** —— 393.90s 既可解释为「WAL 1.63 MiB + 慢吞吐 8.3 MiB/s」，也可解释为「WAL 3.60 GiB + 快吞吐 27 MiB/s」，两者数值上都自洽，**事后无法排除后者**（WAL 已被 checkpoint 截断，21:59 抓到的 733 KB 只代表那一刻）。
- ⇒ **WAL 记录的价值不是「判可比性」，而是「事后能反解出那轮的真实吞吐档」**。缺它，跨天重测时无法判断差异来自修复还是档位。
- 实操结论：**WAL 变了不判「不可比」**（它只占 0.04%），但**必须记录**，因为它承载了档位反解信息。

缺任一要素的 baseline **不得**用于计算降幅。**尤其禁止把定位卡的 3117.12s 直接拿来当分母**——那是 2026-11-29 13:06 的读数，五要素都无法保证与 executor 开工时相同。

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

## 0septies. AC-1-7 的三层设计（防 MASKING，同时防 flaky）

**主理人要求的核心**：固定占位后，`task_db_fingerprint_from_env()` 若坏掉，没有任何测试能发现 ⇒ 必须留一个测试直接走 `DaemonState::default()` 校验指纹格式。

**但我实测到一个会让这个测试变 flaky 的竞态（主理人的方案未覆盖）**：

`daemon/config.rs` 的 `IsolatedDaemonEnv::new()` 除了清 `DAEMON_ENV_KEYS`，**还 `remove_var` 掉 `HOME` 与 `USERPROFILE`**（`HOME_ENV_KEYS`）。

而 `task_db_fingerprint_from_env()` 的路径是：
```
CW_DAEMON_TASK_DB 有值 → 用它
否则取 HOME / USERPROFILE → 拼 ~/.callwarden/callwarden.db
两者都无 → return String::new()      ← 空串
```

⇒ **并行套件里，若 config.rs 的测试恰好在「我们 set env」与「我们读」之间清空 env**，我们会拿到**空串**，严格断言「非空 64 hex」**FAIL** → 新造一个 flaky 测试。这正是本卡一直在消灭的东西。

### 三层设计（缺一不可）

| 层 | 内容 | 作用 |
|---|---|---|
| **L1 测试自身设 env** | 测试内先 `set_var("CW_DAEMON_TASK_DB", <自造 tempfile>)`，**再**调 `DaemonState::default()` | 让常见路径确定（不 hash ambient 1.6 GiB，**否则本测试自己就会 >60s，直接撞 AC-2-1**） |
| **L2 grace-skip（防 flaky）** | 若拿到的 fingerprint **为空串** ⇒ 打印 `skipped: env raced (HOME cleared); run serially` 并 **return（不 assert）** | 并行套件内**永不 FAIL**；把不确定性降级为「跳过」而非「失败」 |
| **L3 串行严格断言（验收证据）** | 验收用 `--exact --test-threads=1` 单独跑该测试；此模式下无并发清 env ⇒ 必走非空分支 ⇒ 严格断言 `len==64 && all hex` | **这才是 AC-1-7 的真正证据**，且它是确定性的 |

### 判据落法

```
验收命令（AC-1-7 证据）（v2.7 勘误：测试名以 workspace.rs 实际名为准）：
  cargo test --lib daemon::workspace::tests::task_db_fingerprint_is_nonempty_hex_when_env_set \
    -- --exact --test-threads=1 --nocapture
必须 PASS，且 stdout 含：fingerprint_len=64  all_hex=true

并行套件（AC-2-1 的 2264 个测试里）：
  该测试允许打印 skipped 但不得 FAIL
```

**为什么 L2 不算「降低标准」**：MASKING 的风险是「指纹逻辑坏掉没人发现」。L3 的串行运行**必然执行**严格断言（它是验收必跑项，不是可选），所以覆盖没有丢失；L2 只是把「并行竞态」这个**与被测逻辑无关的外部干扰**降级，避免它伪装成「指纹坏了」。

**⚠️ 若 executor 认为 L2 的 grace-skip 不可接受**（例如 reviewer 要求并行也严格），则必须改为**给 workspace.rs 加一个 `#[cfg(test)] static ENV_LOCK`** 并与 config.rs 共用 —— 但 config.rs 的 `DAEMON_ENV_LOCK` 是模块私有，共用需改动不可达的 `config.rs`。⇒ **L2 是白名单内唯一可行解**。

### v2.7 勘误（2026-11-30 15:19 +0800）：AC-1-7 冻结名更正

- **原冻结名（原值引用）**：`test_task_db_fingerprint_contract`——出现在本文件 §0septies 判据落法的验收命令与 §1.3 AC-1-7 行的 L3 串行命令中。
- **更正理由**：该名字**从未存在**于任何提交。实读 `rust_ext/src/daemon/workspace.rs` 中 AC-1-7 契约测试的实际名称为 `task_db_fingerprint_is_nonempty_hex_when_env_set`（L1 自设 env + L2 grace-skip + L3 严格断言的三层设计与本节描述一致）。冻结名系 v2.5 新增 AC-1-7 时的笔误，从未被任何测试实现匹配过。
- **更正内容**：上述两处测试名改为实际名；**判据强度不变**（L3 串行必跑、缺 L3 判 FAIL、输出断言文字均原样保留）。
- **勘误人/时间**：executor-hang（O-06 step#5 / C-O6-6），2026-11-30 15:19 +0800。

---

## 1. AC 列表

### 1.1 阶段 0：定因（step#0）

| AC | 条件（原子、可判） | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-0-1** | 归因核算存在，且**固定成本模型**能解释实测墙钟（±10%） | 人工读 `docs/evidence/wshang-step0-attribution.md`，复算 `夹具调用点数 × 2 × (主库字节 + wal 字节) ÷ 实测吞吐` vs 实测墙钟；**夹具调用点数必须用 §0bis 的规范命令当场重测**，不得沿用本文档的数字 | \|理论 − 实测\| / 实测 ≤ 10%；且算式里每个因数都附「来源：命令输出 / 实测」标注 | `wshang-step0-attribution.md` |
| **AC-0-2** | 指认**单一**主因 = **H5「夹具构造期全量 DB 哈希」**（别名 P1），份额 **≥99%** | **主判据用热态 probe 直接测量**：`other`（`ForcedTimer` 包 `with_data_root` 整体）/ 测试墙钟 = 63.6861 / 63.77 = **99.87%**。<br>**交叉验证用冷态差分法**：(393.90 − 0.11) / 393.90 = **99.97%**。<br>**口径定义见 §0sexies**（两法必须并列，不得只报一个） | 主因唯一且为 H5；**主判据 ≥99%**；须同时给出①probe 法数值与定义②差分法数值与定义③二者差异的解释 | 同上 |
| **AC-0-3** | 在本 revision、本执行环境上产出 **fresh baseline**：模块级一次（全量见 AC-3 说明），且**六要素齐全**：①开工 HEAD 完整 hash **逐字符校验**（**v2.4 例外规则**：两腿 HEAD 不同时，若 `git diff --stat <HEAD1> <HEAD2> -- rust_ext/` 输出为空 ⇒ 视为同一被测版本，本要素判 PASS，但必须把两个 hash 与该 diff 命令的**原样输出**写入证据；见 §0quinquies）；②命令显式含 `--test-threads=16`；③宿主负载说明（**含跑前 `Get-Process` 查有无其他 cargo/rustc**）；④**DB size 指纹**：解析路径 + **主库字节数（主决定项）** + `-wal` 字节数（辅助） + 主库与 wal 的 mtime；⑤**档位标尺 S1+S2**（按 §0quater，须**同一窗口**跑，含 `T_2x`/`T_1x` 与因子自检）；⑥**page cache 状态**（跑前该库文件是否已驻留内存——用同窗口 S1 的 `T_2x` 反推吞吐落档即为其代理指标；也可直接记「首次运行 / 非首次」） | `cargo test --lib daemon::workspace -- --test-threads=16` 的原始日志 + 结果行 + S1/S2 结果 | 结果行齐全 **且六要素逐项在日志头部可查**；**缺任一要素即 AC-0-3 判 FAIL** | `docs/evidence/wshang-step0-baseline-module.log` |
| **AC-0-4** | **非判决项（N/A），但数据留档且支持 H5**（v2.5：v2.3 判「作废」是错的） | executor 实跑两组：`n=16` → `threads=1` 1071.22s / `threads=16` 209.39s，`R=5.12`、`wall(16)/(nT)=0.196`（<3 ⇒ 排除争用放大）；`n=3` → 364.50/131.13，`R=2.78 ≈ n`（⇒ 每测试固定开销）。见 `scope-revision-e7.md` §4.3 | **不作 PASS/FAIL**；但证据文件必须收录这两组读数，并写明「`R=5.12` 与 `R≈n(2.78)` 共同指向每测试固定开销，支持 H5」 | `wshang-step0-attribution.md` §缩放 |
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

### 1.1bis 套件级降幅天花板（v2.6 —— **h₂ 不可辨识，S1 总值不拆**）

> **本节只作参考。判决只认 AC-2-1（`over 60 seconds` == 0）。**

#### ⚠️ 必读：`h₂` 不可辨识，`S1` 总值**不得拆分**

**v2.5 曾写「h₂ < h₁，第二次哈希便宜 27%（page cache 预热）」—— 该结论已撤回。** 撤回依据（executor 按轮配对反解 + 我复核）：

```
第1轮: h₂ = 72.69 − 29.55 = 43.14 s   → h₂ 比 h₁ **贵** 46%
第2轮: h₂ = 59.68 − 34.52 = 25.16 s   → h₂ 比 h₁ **便宜** 27%
两轮 h₂ 摆动 1.71 倍，相对大小相反 ⇒ 减法反解不可靠
```

**不依赖减法的独立判据**（我复核过）：
```
S1: other 59.585s / 2 次 = 29.793 s/次
S2: other 34.411s / 1 次 = 34.411 s/次
每次成本差 ≈15%  ⇒ S1 与 S2 本身就不在同一吞吐条件
```
⇒ 「page cache 预热使第二次更便宜」这个机理**被第一轮直接否掉**。

**因此本文档的规则**：
- ✅ **可以**用 `S1 总值 = 59.585s`（这是直接测量值，代表「一个夹具付 2 次哈希」的总成本）
- 🚫 **不得**把它拆成 `h₁` / `h₂` 再做任何推断
- 🚫 不得用 `h₂` 论证「便宜/贵」的机理

#### D+ 的天花板（只依赖 `S1` 总值，不拆 h₂）

**⚠️ 本表为模块级**（`cargo test --lib daemon::workspace -- --test-threads=16`，185 测试）。
**不得与全量 baseline（2263 测试，3730.26s）混用** —— 两者测试集合不同，属 `design-gate.md` **E12**。

| 档位 | 单夹具总成本 | 哈希 CPU 总量 | 折墙钟(/16) | 修后墙钟 | **天花板** |
|---|---|---|---|---|---|
| 热档（baseline 1246.26s） | 59.585s（S1 实测） | 83×59.585 = **4,946s** | 309s（占 25%） | 937s | **≈1.33×** |
| 冷档（baseline 3117.12s） | 393.90s | 83×393.90 = **32,694s** | 2,043s（占 66%） | 1,074s | **≈2.90×** |

**⚠️ 禁止跨档混算**：用「热档成本」除以「冷档基线」会得到假的 **1.11×**。这是 `design-gate.md` **E12** 的同类错误，载体从「测试集合」换成「档位」。**同一方案两档差 2.18 倍**，这正是降幅不能当判据的定量理由。

#### 独立实证：`snapshot_state` 路径同样付 2 次哈希 ⇒ 支持 D+（而非「只改夹具」）

executor 对 `snapshot_state.rs` 的 `make_cold_load_fixture` 做了 A/B 实测（该 fixture **不进 `workspace.rs` 的 `mod tests`**）：

| 组 | 条件 | 墙钟 |
|---|---|---|
| A | 默认 env（2 次哈希） | **74.45 s** |
| B | `CW_DAEMON_AUTHORITY_ID=probe`（1 次） | **34.69 s** |

`B/A = 0.466` ∈ [0.4, 0.6] ⇒ **它同样付 2 次哈希。**

**⇒ 这是「修复必须落在构造函数内部（D+），不能只改 workspace 夹具」的独立实证。** 若只改夹具，该测试仍付全量哈希，`over 60 seconds` 可能仍 >0，**AC-2-1 会 FAIL**。

这条与 §2.1bis 的推理（`cfg(test)` 对整个 lib crate 生效）互为印证：**推理说「能覆盖」，实测说「必须覆盖」。**

#### 附：M1（缓存形态）的收益区间 —— 用**同轮墙钟配对**，不用混口径

**正确算法（主理人 2026-11-30 指出，我核算确认）**：

```
第1轮: S1墙钟 / S2墙钟 = 72.69 / 29.55 = 2.460×
第2轮: S1墙钟 / S2墙钟 = 59.68 / 34.52 = 1.729×
⇒ M1 单夹具收益区间 = 1.73× ~ 2.46×
```

**为什么这是合法 A/B，且不依赖拆 `h₂`（结构性论证）**：

```
S2 组       = h₁ + 非哈希开销        （probe，只付 1 次）
M1 施行后   = h₁ + 非哈希开销        （缓存命中，省掉第 2 次）
⇒ M1 后墙钟 ≡ S2 墙钟 —— 这是**结构等价**，不依赖 h₂ 的具体值
```

恒等式自检（两轮误差 **0.0000s**）：
```
M1后 = S1墙钟 − h₂ ，而 h₂ ≡ S1墙钟 − S2墙钟 ⇒ M1后 = S2墙钟
第1轮: 72.69 − 43.14 = 29.55  vs S2=29.55  差 0.0000
第2轮: 59.68 − 25.16 = 34.52  vs S2=34.52  差 0.0000
```

**⇒ 「`h₂` 不可辨识」与「M1 收益可用 `S1/S2` 算」并不矛盾**：后者**不需要拆 h₂**，它是两个实测总墙钟的比值。

**planner 曾写 `1.73×~2.02×`，已作废 —— 那是混口径**：
```
错: other(S1) / S2墙钟 = 59.585 / 29.55 = 2.016×
   ↑ 分子是「纯哈希耗时」，分母是「含非哈希的总墙钟」，量纲不同；
     且 59.585（S1 other）与 29.55（第1轮 S2）属跨轮配对
```

**本文档采用 `1.73×~2.46×`。**

**该区间的标注（v2.7 更正 —— 原「未复现」标注的对象搞反了）**：

```
M1 收益 = S1墙钟 / S2墙钟   （同轮配对；恒等式保证 M1后墙钟 ≡ S2墙钟）
  第1轮 72.69/29.55 = 2.460×
  第2轮 59.68/34.52 = 1.729×
  ⇒ 区间 1.73×~2.46×   ← 可复现
```

- ✅ **`2.46×` 可复现**（同轮墙钟配对，有恒等式保证，两轮误差 0.0000s）
- ❌ **`2.02×` 才是复现不出来的那个**（混口径：`other(S1)/S2墙钟`，分子纯哈希、分母含非哈希，且跨轮配对）

**该区间受轮内吞吐漂移污染，方向为低估**（S1 快 54.84 MiB/s / S2 慢 47.48 MiB/s）；**真实值 > 实测值，但校正量无独立依据 ⇒ 只报实测区间，不做校正。**

#### 给 tester 的明确预期

> 套件级降幅受**两个稀释因子**压制：
> ① 只有 **83/185** 个测试付哈希钱（其余 102 个本来就不付）；
> ② 若走 M1 形态（免 1 次），收益为**区间 1.73×~2.46×**（同轮墙钟配对，见上方附段），**不可给点估计**。
>
> **本卡走 D+（免 2 次），不受 ② 限制，但 ① 仍成立。**
> **tester 不得以「套件降幅不达预期」为由判 FAIL —— 判决只认 `watchdog == 0`。**

**为什么 `watchdog == 0` 不受稀释影响**：它计**单测试**是否超 60s，而单测试从 59.585s（冷档 393.90s）降到**亚秒级**（实测 0.20 / 0.53 / 0.26s）—— 稀释作用在**套件总量**上，不作用在**单测试**上。这是离散量优于连续量的本质。

### 1.2 阶段 1：修复（step#1）
| AC | 条件 | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-1-1** | 改动与 AC-0-2 的主因**一一对应**（v2.5 已随 D+ 收窄）：diff **必须且只允许**触及 `workspace.rs` 内 `impl WorkspaceDaemonState` 的 `new` / `with_data_root` 及其新增私有辅助（`#[cfg(test)]` 分支）。**`dispatch.rs` 不可达**（卡 DB `target_file` 只含 `workspace.rs`，改卡路径已穷举见 `scope-revision-e7.md` §2.1bis） | 人工核对 `git show <commit>` vs `scope-revision-e7.md` §2.1bis 的可达文件集合 | 改动全部落在 `workspace.rs`；**零 `dispatch.rs` 改动**；主因之外的改动须逐条说明理由 | `docs/evidence/wshang-step1-fix-note.md` |
| **AC-1-2** | 不减小覆盖面：不删测试、不加 `#[ignore]`、不放宽断言；模块级 `passed` ≥ 185 | `git diff` 检查 `#[ignore]` / `#[test]` 数量差；模块级结果行的 passed 数 | `#[test]` 计数不减；新增 `#[ignore]` 数 = 0；passed ≥ 185 | 同上 |
| **AC-1-3**（v2.5 更新） | `git status` 干净度：仅 `workspace.rs` 被改；**step#0 的插桩已独立提交（`8efea3c` / `633fca6`），fix 提交不得再动它** | `git status --short` + `git show --stat` | 白名单外零改动（**`dispatch.rs` 必须零改动**）；fix 提交 diff 不含插桩块 | 同上 |
| **AC-1-4**（v2.1 增补机械检查式） | **禁止用构建剖面逃逸** | **四条机械检查，全部要过**：①`git show <commit> -- rust_ext/Cargo.toml` 输出为空；②验收命令文本中不含 `--release` 与 `--profile`；③环境无 `RUSTFLAGS` 含 `-C opt-level`（记录 `echo "$RUSTFLAGS"` 原值）；④**baseline 与验收两次运行的日志头部都记录 `rustc -V` 与「debug 剖面」标识**（如 `cargo test` 未加 `--release` 的完整命令行原文） | 4/4 过；任一失败判 FAIL。**理由**：debug sha2 ≈8.7 MB/s vs 优化实现 ≈707 MB/s（差 81×），用 release 会让 375s→4.8s「问题消失」，属掩盖非修复 | 同上 |
| **AC-1-5** | **N/A（v2.5 —— `dispatch.rs` 不可达）**：原要求修正 `dispatch.rs:4020-4025` 把成因写成「磁盘 thrash 拖到 100+s」的错误注释。因该文件改动报不进 step#1，**本卡无法执行** → **移交 O-06**（那里会改同一文件的指纹算法，一并修注释）。<br>**⚠️ 该错误注释在本卡结束后仍然存在**，是本卡明确遗留的文档缺陷 | — | **不作 PASS/FAIL**；证据文件须写明「错误注释未修，已移交 O-06」 | — |
| **AC-1-6** | **N/A（v2.5 作废 —— 本卡不引入任何缓存）**：D+ 走 `#[cfg(test)]` 固定占位，测试路径**完全不调用** `task_db_fingerprint_from_env()`，故无「缓存键」可验。原「必须键化、不得用裸 `OnceLock`」的要求**移交给 O-06（指纹算法/生产启动）**，在 M3 选型时按原两条判据（键含路径、键不含 size/mtime）执行 | — | **不作 PASS/FAIL**；证据文件须写明「本卡未引入缓存，AC-1-6 移交 O-06」 | — |
| **AC-1-6 论据更正（v2.3，务必读）** | 我原先写的理由「`authority_id` 是**身份 pin**，裸 OnceLock 会写坏身份判定」——**该论据的前提在执行层不存在，已作废** | 全仓实查（我自己跑，非转述）：`verify_authority` **0 处**、`E_AUTHORITY_MISMATCH` **0 处**（只有名字不同的 `E_WORKSPACE_AUTHORITY_MISMATCH`，是 workspace binding）、`tests/test_daemon_authority_handshake.py` **文件不存在**、`tests/test_windows_wsl_authority_e2e.py` **文件不存在**、`server/daemon_client.py` 4340 行内 `fingerprint` **仅 1 次**且是 `toolchain_fingerprint` 无关项、`.py` 中 `task_db_fingerprint` **0 次**。**`task_db_fingerprint` 的唯一消费点是 `dispatch.rs:420-421`（health/ping 响应输出），纯信息性。** | — | **正确理由（替代）**：裸 `OnceLock` 会在 `config.rs:694` 那个测试改写 env 的窗口内、被**其他模块**的线程落地为错误路径的指纹（`DAEMON_ENV_LOCK` 只约束 config.rs 模块内），此后**永久**污染 —— 这是**跨模块竞态**（不能靠固定顺序规避），且会被 `authority_id_from_env()` 拼进 `authority_id` 输出。**修复方向不变（键化缓存仍然正确），只是理由从「会被校验器拒绝」换成「会输出错误值且永久」** |
| **AC-1-6 前置假设（v2.3，必须写入证据）** | 本卡缓存正确性**依赖「当前无消费方校验 fingerprint 新鲜度」这一现状** | 若将来落地 client 侧 `verify_authority`，**必须重新评估缓存失效语义** | 证据文件须含此声明 | 同上 |

### 1.3 阶段 2：护栏回归 + 模块级验收（step#2）

| AC | 条件 | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-1-7**（v2.6：**L3 为验收必跑，缺 L3 判 FAIL**；v2.7 勘误测试名） | 固定占位后，**必须保留至少一个测试直接走 `DaemonState::default()` 并校验指纹格式**，否则 `task_db_fingerprint_from_env()` 再无任何测试覆盖 —— 等于「用测试盲区换性能」 | 三层设计见 §0septies。**L3 串行命令为验收必跑项**：`cargo test --lib daemon::workspace::tests::task_db_fingerprint_is_nonempty_hex_when_env_set -- --exact --test-threads=1 --nocapture` | ①该命令 **must PASS**，输出含 `fingerprint_len=64` / `all_hex=true`；②**L3 证据缺失即判 FAIL**（不得以「并行套件跑过了」替代）；③并行套件内允许 skipped，**不得 FAIL** | `wshang-step1-fix-note.md` |
| **AC-1-8**（v2.6 补 `grep -a` 口径） | 证明 `#[cfg(test)]` 分支**不进生产构建** | ①`cargo build --lib` 成功；②`grep -ac "test-authority" <target-dir>/debug/lib*.rlib` == **0**；③`cargo test --lib` 通过 | 三条全过。<br>**⚠️ `-a` 必须**：不加时 grep 把 `.rlib` 当二进制，可能返回 `Binary file matches` 或 0 命中 —— **两种都造成假通过**。验收证据须含**命令原文**（可见 `-a`）<br>**② 是关键**：分支被移除本身需证据，只跑 build 成功不能证明 | `wshang-step1-fix-note.md` |
| **AC-1-9**（v2.5 新增，**防测试与生产行为分叉**） | 必须显式声明「测试构建下 `with_data_root` / `new` 不再走 `DaemonState::default()`，故 `task_db_fingerprint` / `authority_id` 为**固定占位值**」，并列出这些占位值 | 读证据文件该声明段 | 声明必须含：①两个字段的占位值原文（`task_db_fingerprint: String::new()` / `authority_id: "test-authority"`）②**明确警告**「任何依赖这两个字段真实值的测试，必须显式构造，或走 AC-1-7 的契约测试」③写明 `authority_id` 非空是**硬要求**（`task_loop/preflight.rs:183`、`promotion.rs:375` 有 `is_empty()` fail-closed） | `wshang-step1-fix-note.md` |
| **AC-G1** | `:memory:` 回退语义未被破坏：`test_restore_rejects_in_memory_db`、`test_registry_open_in_memory_initializes_schema`、`test_registry_open_in_memory_writes_schema_version` 全绿 | 定向运行 + `--exact` 结果 | 3/3 passed | `wshang-step2-module-acceptance.md` |
| **AC-G2** | 属主守卫语义未被破坏（**v2 降权**：H3 已非主因，本项由「主因护栏」降为「回归护栏」），既有测试全绿 | 定向运行属主相关测试集 | 全绿 | 同上 |
| **AC-G3**（v2 新增） | **env 隔离未被缓存破坏**：`config.rs` 的 `IsolatedDaemonEnv` 相关测试全绿（含 `test_apply_env_overrides_task_db`） | 定向运行 `cargo test --lib daemon::config` | 全绿；这是 AC-1-6 键化缓存的直接反证面 | 同上 |
| **AC-G4**（v2 新增） | **`authority_id` pin 语义未变**：`dispatch` 的 authority/fingerprint 相关测试全绿 | 定向运行 `cargo test --lib daemon::dispatch` | 全绿 | 同上 |
| **AC-2-1** | **【v2.2 升为唯一 PASS/FAIL 判据 —— 档位无关】** 模块级 `grep -c "has been running for over 60 seconds" == 0` | 原始日志 grep + 确认跑完 85+ 测试 | **计数 = 0 即 PASS，>0 即 FAIL**。这是本卡唯一判决性性能判据：哈希移除后每个夹具降到亚秒级（实测小 DB 下 0.20 / 0.53 / 0.26s），60s 点名必然清零，**与宿主档位无关** | 同上 |
| **AC-2-2** | **【v2.2 降为参考值，不参与判决】** 模块级墙钟降幅（`baseline_wall / new_wall`） | 两次结果行相除 + DB size 指纹比对 + **§0quater 档位标尺归一化** | **不判 PASS/FAIL**。报告须写明：本次档位（用归一化 h 落档）、实测比值、是否落在该档理论区间（慢档 ≈3.0× / 快档 ≈1.26×）。**跨档或无标尺 → 比值不可用，只写「仅认 AC-2-1」** | 同上 |
| **AC-2-3** | 模块级计数闭合且 0 failed：`passed + failed + ignored + filtered_out == 收集数`，failed == 0 | 结果行算术 | 闭合成立；failed = 0 | 同上 |

### 1.4 阶段 3：全量验收 + 解锁证据（step#3）

| AC | 条件 | 证据采集方式 | 判据 | 落盘 |
|---|---|---|---|---|
| **AC-3-1** | `cargo test --lib` 完整跑完：`filtered out == 0`，进程 `exit 0` | 结果行 + shell 退出码 | `0 filtered out`；exit 0 | `docs/evidence/wshang-step3-full-suite-acceptance.md` + 原始日志 |
| **AC-3-2** | 全量计数闭合且 0 failed：`passed + failed + ignored == 收集数` | 结果行算术 | 闭合成立；failed = 0；collected ≥ 2253 | 同上 |
| **AC-3-3** | 全量 `grep -c "has been running for over 60 seconds"` 显著下降并记录数值（目标 0，若不为 0 须给出残余项清单） | 原始日志 grep | 记录实测值；>0 时附残余清单与归属判定 | 同上 |
| **AC-3-4** | **【v2.2 降为参考值，不参与判决】** 全量墙钟降幅 | 两次结果行相除 + DB size 指纹 + 档位标尺 | **不判 PASS/FAIL**。全量天花本身不确定（按逻辑核 /22 ≈2.2×、按物理核 /16 ≈4.2×），故只记录、不判定。**这条最不该当硬判据** | 同上 |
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
| G-1 | ~~F3 揭示模块级墙钟受争用放大支配~~ **v2 更正**：墙钟正比于 **ambient DB 大小**（1.595 GiB 且还在长）+ **档位**（同库实测 8.3–38.4 MiB/s，跨度 4.6 倍） | **本卡最危险的 flaky 源**。→ 已用三重防御：①AC-0-3 五要素（含 DB size + 档位标尺）；②降幅**降为参考、不参与判决**；③判决只认档位无关的 AC-2-1 |
| G-2 | 「over 60 seconds」是 libtest 的内建 watchdog，阈值不可配置 | AC-2-1 / AC-3-3 只能用它作观测口径；已在契约中注明该口径不可调到更细粒度 |
| G-3 | ~~T6-02 的 1863/2188/324 具体数字仓内无可解析原件~~ **已结清**：原件在 `docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt`，本轮六条命令一次复现，转 `confirmed`（`design-gate.md` C-13） | 不影响本卡 AC；口径陷阱（2188 vs 2253 差 65 个 snapshot_state）已写进红线 R2 |
| G-4 | 本卡不覆盖 Linux CI 的**执行** | but **v2 更正**：DB 全量哈希是**跨平台**的（`task_db_fingerprint_from_env` 无 `cfg` 分支），所以 hang 在 Linux 同样存在——只是本卡不在 Linux 上取证。→ 记 residual risk，不属 Tester 的 FAIL 依据 |
| **G-5**（v2 新增） | **本 hang 在干净 CI 上不复现**（无 `~/.callwarden/callwarden.db` → 哈希成本可忽略） | 这是「活到今天没被发现」的原因。→ AC-0-6 强制要求 ambient 无关的验证手段，否则修复无法被 CI 保护 |
| **G-6**（v2.5 更新） | executor 的插桩**已提交**（`8efea3c` / `633fca6`，+229 行），我此前发布的所有行号**已永久偏移约 +205** | AC 一律用符号名 + 代码内容锚定，**不得用行号**；AC-1-3 要求 fix 提交不再动插桩 |
