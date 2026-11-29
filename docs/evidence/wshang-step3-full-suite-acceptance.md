# wshang step#3 —— 全量验收 + 下游解锁证据（T-1795956932379-8a5cda68）

- **step**: #3 `test`，契约 C6
- **执行**: `callwarden-alm-executor` / `cwalm-exec-inst-wshang-s0-01` / `cwalm-exec-sess-wshang-s0-01`
- **租约**: fencing=4
- **验收 HEAD（完整）**: `bdd51b1ac68aeeea55ea4a6737f67ed4c5d06d49`
- **目标**: 全量 `cargo test --lib` 跑到 `0 filtered out`，产出可被 T6-02 泄漏复验卡直接引用的前置放行证据

> **红线遵守（卡 DB 原文）**
> - 本步**不复验内存泄漏、不对泄漏下任何结论**。本文件不出现任何泄漏相关推断。
> - 本步**未被超时 kill**（`rc=0`，见段 2），故证据标注为**完整**、可作 AC 判据。
> - 全量与模块级（step#2）**独立判定**，不互相替代。

---

## 段 1 · 判据

### 1.1 五项必达（卡 DB 原文）

| AC | 判据 |
|---|---|
| **AC-3-1** | `cargo test --lib` 完整跑完，结果行 `filtered out == 0`，shell `exit 0` |
| **AC-3-2** | 计数闭合 `passed + failed + ignored == 收集数`，`failed == 0`，`collected >= 2253` |
| **AC-3-3** | 全量 `grep -c "has been running for over 60 seconds"` 记录实测值（目标 0） |
| **AC-3-4** | 全量墙钟相对 step#0 全量 fresh baseline 降幅 `>= 10×` |
| **AC-3-5** | 解锁证据三要素写在一处、自包含无悬空引用 |

### 1.2 ⚠️ 关键纪律：本步**禁止任何 `--skip` / 过滤器**

`filtered out` 在 libtest 中有两种来源：

| 来源 | 计入 | 对 AC-3-1 的影响 |
|---|---|---|
| **命令行过滤**（`cargo test --lib <pattern>` 或 `--skip X`） | `filtered out` | **违反 AC-3-1**（要求 == 0） |
| `#[ignore]` 属性 | **`ignored`** | 不影响 `filtered out`，但会进 AC-3-2 的闭合式 |

**T6-02 那轮用的是 `cargo test --lib -- --skip snapshot_state`，收集 2188 —— `filtered` 非 0，本步不得沿用该命令。**

**本步实际命令：`cargo test --lib`（无任何额外参数、无 `--skip`、无模块过滤）。**

---

## 段 2 · 命令原文 + 日志绝对路径

```bash
cd /c/git_work/callwarden/rust_ext
CARGO_TARGET_DIR=/c/Users/wanpi/AppData/Local/Temp/cw_wshang_target \
CARGO_BUILD_JOBS=2 \
  cargo test --lib
```

| 项 | 值 |
|---|---|
| **日志绝对路径** | `/c/git_work/callwarden/docs/evidence/wshang-step3-full-current-head.log` |
| 日志大小 / sha256 前缀 | 235,055 B / `53fa5790c76f07d1…` |
| 起 | `2026-11-30T00:48:51+08:00` |
| 止 | `2026-11-30T00:49:48+08:00`（**整体 57 s**） |
| `rc` | **0** |
| HEAD（完整） | `bdd51b1ac68aeeea55ea4a6737f67ed4c5d06d49` |
| 是否被 kill | **否**（`rc=0` 且产出完整 `test result` 行） |
| `--skip` / 过滤器 | **NONE**（日志头部 `# skip_filter : NONE` 可核） |

**宿主负载**（日志头部同刻 `tasklist` 快照）：`cargo.exe` / `rustc.exe` 过滤后**无其他进程行**；
构建树外（`cw_wshang_target`）、`CARGO_BUILD_JOBS=2`。

---

## 段 3 · 三条件逐条核对（贴原文行）

### AC-3-1：`filtered out == 0` + `exit 0`

```bash
$ grep -o "0 filtered out" docs/evidence/wshang-step3-full-current-head.log
0 filtered out

$ grep -E "^rc=" docs/evidence/wshang-step3-full-current-head.log
rc=0
```
**判定：`filtered out == 0` ✔，`exit 0` ✔ ⇒ AC-3-1 成立**

### AC-3-2：计数闭合 + `failed == 0` + `collected >= 2253`

**结果行原文（整行摘录，不转述）**

```
running 2265 tests
test result: ok. 2264 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 55.81s
```

| 项 | 值 |
|---|---|
| `passed` | 2264 |
| `failed` | **0** |
| `ignored` | 1 |
| `filtered out` | 0 |
| **闭合和** | 2264 + 0 + 1 = **2265** |
| **收集数**（`running` + `filtered`） | 2265 + 0 = **2265** |

- 闭合：2265 == 2265 ✔
- `failed == 0` ✔
- `collected = 2265 >= 2253` ✔

**判定：AC-3-2 成立**

**与 step#0 baseline 的分量对照（增强证明，防「偷偷少跑」）**

| 运行 | passed | failed | ignored | filtered | collected |
|---|---|---|---|---|---|
| step#0 baseline（`1b02068`） | 2263 | 0 | 1 | **0** | 2264 |
| **本步 after（`bdd51b1`）** | **2264** | 0 | **1** | **0** | **2265** |

`ignored` 两次均为 **1**（同一个既有 `#[ignore]`）、`filtered` 两次均为 **0**、
唯一变化是 `passed +1` —— 对应 step#1 刻意新增的 AC-1-7 契约测试。

> **这比「闭合成立」更强**：闭合只证明本次运行自洽；分量逐项比对能证明
> **「没有通过 `#[ignore]` 或过滤偷偷少跑」**（否则 `ignored` 或 `filtered` 会变）。

### AC-3-3：watchdog 计数

```bash
$ grep -c "has been running for over 60 seconds" \
    docs/evidence/wshang-step3-full-current-head.log
0
```
**判定：实测值 `0`（目标 0）✔，无残余项，无需残余清单 ⇒ AC-3-3 达成**
（对比 step#0 baseline 全量为 **147**）

### AC-3-4：降幅

```
step#0 全量 baseline : 3730.26 s
本步 after           :   55.81 s
降幅 = 3730.26 / 55.81 = 66.84×  ≥ 10×  ✔
```

> ⚠️ **但该降幅仅供参考，不作 PASS/FAIL 的独立依据**（见段 6 已知边界 ①）：
> step#0 那条全量 baseline 已被判定「档位不可信」（热态却慢于定位卡冷态 38.6%），
> 且本卡自 AC-v2.5 起已把降幅降为描述性记录。**本步判决依据是 AC-3-1 + AC-3-2 + AC-3-3。**

---

## 段 4 · baseline vs after 对照

| 指标 | step#0 baseline | **本步 after** | 变化 |
|---|---|---|---|
| watchdog `over 60 seconds` | **147** | **0** | **清零** |
| 墙钟 | 3730.26 s | **55.81 s** | 66.84×（仅参考） |
| `passed` | 2263 | **2264** | +1（AC-1-7） |
| `failed` | 0 | 0 | — |
| `ignored` | 1 | 1 | 不变 |
| `filtered out` | 0 | **0** | 不变 |
| `collected` | 2264 | **2265** | +1 |
| 闭合 | 2264/2264 | **2265/2265** | ✔ |
| `rc` | 0 | **0** | — |

---

## 段 5 · 偏差登记

### 5.1 本步 changes 口径（第三次撞同一 daemon 限制）

step#3 的 `target_file` 是 `docs/evidence/wshang-step3-full-suite-acceptance.md`（单文件，无 `+`），
但**本步另提交了一份原始日志** `docs/evidence/wshang-step3-full-current-head.log`，
后者不在 `target_file` 内。

```
性质：原始证据随验收报告提交（非夹带无关改动）
     且 .log 不参与 changes 记账（daemon 只校验 changes[].file_path）
判定：不构成违规；按 step#1 的同样口径登记（team-lead 已裁定「证据随实现提交」合理）
```

> 如团队要求 `.log` 也必须进 `target_file`，需 planner 修卡 —— 但卡 DB 无法改（已穷举路径）。

### 5.2 step#1 的 AC-1-3 偏差（沿用登记，不重复计入本步）

`0f68cd4` 含 3 个不在 step#1 `target_file` 内的文件（`fix-note.md` + 两份 `.log`），
已由 team-lead 裁定为「证据随实现提交」，**登记为已知偏差、不 FAIL**。详见 step#2 报告段 5。

---

## 段 6 · 已知边界（不作 FAIL 依据）

### ① step#0 全量 baseline 的档位不可信

```
step#0 全量 baseline 3730.26 s
定位卡（2026-11-29 13:06）2690.79 s
```
**「热态」却比「冷态」慢 38.6%，而测试只多 11 个** ⇒ 档位标注不可信
（疑当时有并行卡活动 / page cache 被挤压）。

**处置**：该 baseline **仅作「修复前原始日志」存档，不作任何比较用途**；
AC-3-4 的 66.84× 因此**仅供参考，不作判决依据**。

### ② 模块级与全量两项独立判定

本步（全量）与 step#2（模块级）各自独立判定，**不得互相替代**。

### ③ 降幅不外推、不跨档比较

单测级倍率（4377× 等）不可外推到套件；套件级 66.84× 仅描述性记录。
跨档（不同 page cache 状态 / 不同并行度）不可比。

### ④ Linux CI 未覆盖

本卡 AC 全部在 Windows 本机采集；`#[cfg(unix)]` 分支无 SID 探测，未覆盖。

---

## 段 7 · 残余风险

1. **生产启动未改善**：D+ 只让测试免付哈希；生产 daemon 启动仍付 2 次（本机 1.6 GiB ≈ 60–75 s）
   → 需改指纹算法 `O(size)→O(1)`，已登记 **O-06**，本卡不做。
   （`dispatch.rs:199` 字段注释写 `realpath + size`，与实现不一致 —— O-06 第 5 处证据）

2. **`#[cfg(test)]` 分支的排除靠产物 grep 间接证明**（AC-1-8②），无编译期断言。
   已附正向对照：`test-authority`=0 vs `named-pipe`=1 / `cli-bridge`=1（后两者同源于 `dispatch.rs:196` doc comment）。

3. **`TempTaskDbEnv` 不持 `DAEMON_ENV_LOCK`，可能污染 `config.rs` 的 env 测试**（真实竞态）
   - 机制：`config.rs::apply_env_overrides`（`:289`）在 `std::env::var("CW_DAEMON_TASK_DB")` 读 env，
     位置恰在 `test_apply_env_overrides_task_db` 的 `set`（`:700`）与 `assert`（`:703`）**之间**；
     若 AC-1-7 测试的 `set` 落进该窗口 ⇒ 其断言读到临时路径 ⇒ FAIL
   - **本步全量实跑未见该签名**（2264 passed / 0 failed），但**一次运行不构成「不存在」的证明**
   - 概率低、无消除手段（`DAEMON_ENV_LOCK` 是 `config.rs` `mod tests` 私有项，`config.rs` 不可达）

---

## 段 8 · 结论 + AC-3-5 解锁证据

### 8.1 结论

**PASS。**

五项必达逐条：

| AC | 结果 |
|---|---|
| AC-3-1 | ✔ `0 filtered out`，`rc=0`，未被 kill |
| AC-3-2 | ✔ 2264+0+1 = 2265 = collected；`failed=0`；`2265 >= 2253` |
| AC-3-3 | ✔ watchdog 实测 **0**（baseline 147） |
| AC-3-4 | ✔ 66.84× ≥ 10×（**仅参考**，baseline 档位不可信） |
| AC-3-5 | ✔ 见 8.2 |

**一句话理由**：全量 `cargo test --lib`（**无任何 `--skip`**）在验收 HEAD `bdd51b1` 上完整跑完，
`filtered out == 0`、`failed == 0`、watchdog **147 → 0**、计数闭合 2265/2265，
**未复验泄漏、未对泄漏下任何结论**，符合卡内红线。

### 8.2 AC-3-5 · 下游解锁证据（三要素，自包含）

> **本节供 T6-02 泄漏复验卡直接引用作前置放行证据，无需回溯本文其它段落。**

#### ① 原始日志绝对路径

```
/c/git_work/callwarden/docs/evidence/wshang-step3-full-current-head.log
```
（Windows 形式：`C:\git_work\callwarden\docs\evidence\wshang-step3-full-current-head.log`）
- 大小 235,055 B，sha256 前缀 `53fa5790c76f07d1`
- 已随 commit 入库（`.gitignore` 有 `*.log`，故用 `git add -f`）

#### ② 结果行原文（整行，不转述）

```
running 2265 tests
test result: ok. 2264 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 55.81s
```

#### ③ 收集数与 passed 数

| 项 | 值 |
|---|---|
| **收集数（collected）** | **2265**（= `running 2265` + `filtered out 0`） |
| **passed** | **2264** |
| failed | 0 |
| ignored | 1 |
| filtered out | **0** |
| 闭合校验 | 2264 + 0 + 1 = 2265 ✔ |
| shell 退出码 | **0**（未被 kill，证据完整） |
| 命令 | `cargo test --lib`（**无 `--skip`、无过滤器**） |
| HEAD | `bdd51b1ac68aeeea55ea4a6737f67ed4c5d06d49` |
| watchdog 计数 | **0** |

**对下游（T6-02 复验卡）的可用性声明**：
- 本证据证明「全量测试跑到 `0 filtered out` 且 `passed + ignored == 收集数`」
  ⇒ **不再有测试因 hang 而随进程超时被 kill 而从未执行**（这正是 T6-02 当时「被 hang 挡住看不到」的成因）。
- **本证据不包含任何泄漏结论** —— 泄漏是否存在，须由 T6-02 复验卡自行测量。
