# wshang step#2 —— 模块级验收报告（T-1795956932379-8a5cda68）

- **step**: #2 `test`，契约 C4（护栏回归）+ C5（模块级验收）
- **AC 版本**: AC-v2.6
- **执行**: `callwarden-alm-executor` / `cwalm-exec-inst-wshang-s0-01` / `cwalm-exec-sess-wshang-s0-01`
- **租约**: `L-6c2a1e8a…`（fencing=3，见 daemon 记录）
- **验收 HEAD（完整）**: `ca0fd05b0811b36536379c761ee6743a0900e72b`
- **原始日志**: `docs/evidence/wshang-step2-module-current-head.log`（**本步在验收 HEAD 上重跑**，非复用 step#1 日志）

---

## 段 1 · 判据（AC-v2.6 / AC-2-1 + AC-2-3）

**PASS 当且仅当同时满足：**

```
① grep -c "has been running for over 60 seconds" == 0
② grep -c "^test result:" >= 1
③ passed + failed + ignored + filtered_out == 收集数   且   failed == 0
```

### ⚠️ 一处判据口径必须显式澄清（否则本 AC 永远 FAIL）

派工文把 ③ 写成「`filtered_out == 0`」。**该条只适用于全量（AC-3-1），模块级不适用。**

| AC | 原文判据 | `filtered_out` 要求 |
|---|---|---|
| **AC-2-3**（本步） | `passed+failed+ignored+filtered_out == 收集数` 且 `failed==0` | **不要求为 0**（只要求闭合） |
| AC-3-1（step#3，全量） | `filtered out == 0` 且 exit 0 | 要求为 0 |

**理由**：本步命令是 `cargo test --lib daemon::workspace`，是**模块过滤器**。libtest 必然把
非 `daemon::workspace` 的测试计入 `filtered out`（本步 2079 个）。若强求 `filtered==0`，
模块级验收在**任何**实现下都不可能通过。

**本报告按 daemon `check_items` 原文（AC-2-3：只要求闭合 + failed==0）判定**，
并另行给出「无额外漏跑」的证明（见段 3 ③）。

---

## 段 2 · 命令原文 + 原始日志

```bash
# 验收运行（当前 HEAD 重跑，非复用 step#1 日志）
cd /c/git_work/callwarden/rust_ext
CARGO_TARGET_DIR=/c/Users/wanpi/AppData/Local/Temp/cw_wshang_target \
CARGO_BUILD_JOBS=2 \
  cargo test --lib daemon::workspace -- --test-threads=16
```

| 项 | 值 |
|---|---|
| 日志路径 | `docs/evidence/wshang-step2-module-current-head.log` |
| 起 | `2026-11-30T00:44:48+08:00` |
| 止 | `2026-11-30T00:44:58+08:00`（**整体 10 s**，其中编译 0.65 s） |
| `rc` | **0** |
| HEAD（完整） | `ca0fd05b0811b36536379c761ee6743a0900e72b` |

**为什么必须重跑**（team-lead 要求）：step#1 的 after 日志跑在 `0f68cd4` 上，此后有
`1155258` / `139c5aa` / `ca0fd05` 三个 docs commit。虽然 docs 不改代码，
但只有**当前 HEAD** 上的运行才能证明「验收时刻代码仍达标」，否则那只是「某个历史 commit 的一次观测」。

---

## 段 3 · 三条件逐条核对

### ① watchdog 计数 == 0

```bash
$ grep -c "has been running for over 60 seconds" \
    docs/evidence/wshang-step2-module-current-head.log
0
```
**判定：0 == 0 ✔**

### ② 结果行存在 ≥1

```bash
$ grep -c "^test result:" docs/evidence/wshang-step2-module-current-head.log
1
```
**判定：1 >= 1 ✔**

### ③ 计数闭合 + failed == 0

**结果行原文（整行摘录，不转述）**

```
running 186 tests
test result: ok. 186 passed; 0 failed; 0 ignored; 0 measured; 2079 filtered out; finished in 8.80s
```

**闭合算术**

| 项 | 值 |
|---|---|
| `passed` | 186 |
| `failed` | **0** |
| `ignored` | 0 |
| `filtered_out` | 2079 |
| **合计** | **2265** |

**收集数口径（关键，防误判）**：libtest 的 `running N tests` 中的 `N` 是**过滤后实际运行数**（186），
**不是**收集数。收集数 = `running` + `filtered_out` = 186 + 2079 = **2265**。

- 闭合：2265 == 2265 ✔
- `failed == 0` ✔

**额外证明「无额外漏跑 / 无 skip」**（比单纯闭合更强）：

| 运行 | passed | ignored | filtered | 合计 | 说明 |
|---|---|---|---|---|---|
| step#0 baseline（`ca58f07`） | 185 | 0 | 2079 | **2264** | 修复前 |
| 本步 after（`ca0fd05`） | **186** | 0 | 2079 | **2265** | **+1 = 新增的 AC-1-7 测试** |

`filtered_out` 两次**完全相同（2079）**，`ignored` 两次都是 0 ⇒
**没有测试被新增的 skip 或 filter 藏起来**；唯一的 +1 来自刻意新增的契约测试。
若有人加了 `#[ignore]` 或 `--skip`，`ignored` 或 `filtered` 会变，此处均未变。

**判定：③ 成立 ✔**

---

## 段 4 · baseline vs after 对照

| 指标 | baseline（step#0） | after（本步） | 变化 |
|---|---|---|---|
| watchdog `over 60 seconds` | **94** | **0** | **清零** |
| 墙钟 | 1246.26 s | **8.80 s** | **141.62×** |
| passed | 185 | 186 | +1（AC-1-7） |
| failed | 0 | 0 | — |
| 合计 vs 收集数 | 2264 / 2264 | 2265 / 2265 | ✔ |

**AC-2-2（降幅 ≥10×）：`1246.26 / 8.80 = 141.62 ≥ 10` ✔**
（按 AC-v2.6，降幅仅作描述性记录、不参与判决；此处列出以满足 AC-2-2 的记录要求。）

### 4.1 宿主负载说明（AC-2-2 要求两次都在证据里）

| 运行 | HEAD | 起止 | 同刻 cargo/rustc 进程 |
|---|---|---|---|
| baseline | `ca58f07d88b57fb42f45a80c3658b2b4c0bb892d` | 2026-11-29 22:23:49 → 22:44:39 | `tasklist` 过滤后**无其他 cargo/rustc 行**（仅本卡自身进程），见 `wshang-step0-baseline-module.log` 头部 |
| after | `ca0fd05b0811b36536379c761ee6743a0900e72b` | 2026-11-30 00:44:48 → 00:44:58 | 同上，**无其他 cargo/rustc 行**，见 `wshang-step2-module-current-head.log` 头部 |

两次均使用树外 target（`cw_wshang_target`）、`CARGO_BUILD_JOBS=2`、显式 `--test-threads=16`。

> **如实登记**：两次日志头部的 host_load 段落**实际为空行**（`tasklist //FI` 过滤后无匹配行），
> 即「当时无其他 cargo/rustc 进程」。这是**空集**，不是「未记录」——命令与过滤器写在同一日志头部可复核。

### 4.2 关于 baseline 数量级（AC-2-2 的附加条件）

AC-2-2 有一句：「若 baseline 数量级与定位卡 3117s 不同阶则重测 baseline」。
本步 **不重测**，理由与证据：

```
step#0 baseline（本机 ca58f07）    : 1246.26 s，watchdog 94
定位卡（2026-11-29 13:06，另一批负载）: 3117.12 s，watchdog 94
```

**两者 watchdog 完全相同（94），墙钟差 2.50×** ⇒ 同阶（同一失效形态、同一批测试），
差异由 page cache 档位解释（已在 `wshang-step0-attribution.md` §5.1 论证）。
且本判决**只用 watchdog 计数（档位无关）**，不用墙钟 ⇒ 降幅口径不影响 PASS/FAIL。

---

## 段 5 · AC-1-3 偏差登记（step#1 提交范围）

```
登记项：0f68cd4 含 3 个不在 step#1 target_file 内的文件

step#1 target_file（daemon 实测）: rust_ext/src/daemon/workspace.rs   ← 只有 1 个
0f68cd4 实际内容：
  rust_ext/src/daemon/workspace.rs            +112/-2   ✅ 白名单内
  docs/evidence/wshang-step1-fix-note.md      +210      ⚠️ 不在
  docs/evidence/wshang-step1-full-after.log   +3581     ⚠️ 不在
  docs/evidence/wshang-step1-module-after.log +1503     ⚠️ 不在

性质：新增证据文件随实现一并提交，非「夹带无关改动」。
  - fix-note.md 是 AC-1-9 明确要求的交付物（要求「在 fix-note 里声明占位值」）
  - 两份 .log 是 AC-1-8③ 的原始证据（结果行的来源）
  - 三者均为**新增**文件，未修改任何已有文件
changes 只记 workspace.rs（daemon 校验通过，无 E_CHANGE_PATH_NOT_ALLOWED）

判定：不构成 AC-1-3 违规，登记为已知偏差（team-lead 裁定：「证据随实现提交」合理形态）
```

**另需更正我此前一处误报**：我曾声称「卡片级白名单涵盖 fix-note」——**该说法错误**。
我看的是卡片 `description` 的「范围白名单」段（跨 step 的汇总清单），
而非 daemon `task_steps.target_file`（**逐 step 生效，step#1 只有 `workspace.rs`**）。
**daemon 校验用的是后者。** 谢谢 team-lead 实测纠正。

---

## 段 6 · 已知边界（不作 FAIL 依据）

| 边界 | 说明 |
|---|---|
| 模块级并行加速未实测 | 185 测试/16 线程规模下未做 `--test-threads=1` 对照（约 3.5 h）。故**模块级 H5 份额只能给区间 [27.9%, 100%]**，不得给具体值；任何「天花板倍数」属外推，不得引用 |
| 降幅 140×–141.62× | **仅描述性记录**，不参与判决。单测级 4377× 不可外推到套件（套件被 100+ 个不做哈希的测试稀释） |
| Linux CI | 本卡 AC 全部在 Windows 本机采集；`#[cfg(unix)]` 分支无 SID 探测，未覆盖 |
| `filtered_out = 2079` | 模块过滤器的正常结果（只跑 `daemon::workspace`），**非 skip**；已用「两次 filtered 完全相同 + ignored 均为 0」证明无额外漏跑 |

---

## 段 7 · 残余风险

1. **生产启动未改善**：D+ 只让测试免付哈希；生产 daemon 启动仍付 2 次（本机 1.6 GiB ≈ 60–75 s）。
   需改指纹算法（O(size)→O(1)）→ **O-06**，本卡不做。
2. **`#[cfg(test)]` 的排除靠 AC-1-8② 的产物 grep 间接证明**，无编译期断言（Rust 无此机制）。
   已附正向对照（`test-authority`=0 vs `named-pipe`=1、`cli-bridge`=1，后两者同源于 `dispatch.rs:196` doc comment）。
3. **`TempTaskDbEnv` 不持 `DAEMON_ENV_LOCK`，可能污染 `config.rs` 的 env 测试**（真实竞态）

   `TempTaskDbEnv::set` 用 `std::env::set_var`（**进程级**），libtest 默认多线程同进程。
   `config.rs::tests::test_apply_env_overrides_task_db` 在 `env.set("CW_DAEMON_TASK_DB", …)`
   与 `assert_eq!(cfg.task_db_path, …)` 之间**假设该 env 不被他人改动**；若本卡 AC-1-7 测试的
   `set` 落进该窗口 ⇒ 它的断言读到临时路径 ⇒ FAIL。

   | 项 | 说明 |
   |---|---|
   | 方向 | **我们污染别人**（L2 grace-skip 只保本测试自身，保不了别人） |
   | 概率 | 低（毫秒级窗口重叠；16 线程 / 2265 测试） |
   | 检测签名 | 本步全量若出现 `config.rs` env 测试间歇性失败，即此签名 |
   | 无法修复 | `DAEMON_ENV_LOCK` 是 `config.rs` 的 `mod tests` 私有项，且 `config.rs` 不在本卡任何 step 的 `target_file` |

   **缓解：只有「降低概率」，无消除手段。**

   | 曾以为能缓解 | 实际是否成立 |
   |---|---|
   | RAII 在 drop 立即恢复 | 仅缩短暴露窗口，不消除 |
   | 其它测试多走 `IsolatedDaemonEnv`（`remove_var` 同一 key） | 仅对本卡之外的测试有效；`config.rs` 自己就在锁内 |
   | 「依赖真实值的测试按 AC-1-9 显式构造」 | **不成立**。`config.rs:289` 在 `apply_env_overrides()` 内用 `std::env::var("CW_DAEMON_TASK_DB")` 读 env，位置恰在 `set`（`:700`）与 `assert`（`:703`）**之间**；显式构造无法阻止那一步读到本测试的临时路径 |

   **残余风险真实、概率低、无消除手段。**

   > **本步全量实跑未见该签名**（2264 passed / 0 failed / 1 ignored，见 `wshang-step1-full-after.log`），
   > 但这只是一次运行，不构成「该竞态不存在」的证明。

---

## 段 8 · C4 护栏回归（12 项，双向印证）

**固定护栏 5 项 + 属主相关 7 项**，各做 `--exact --test-threads=1` 定向跑，
并在段 3 的模块级全量日志中逐项核对——**定向绿 + 全量绿，双向印证**（定向绿但全量红亦算 FAIL）。

| # | 护栏测试 | `--exact` 定向 | 模块级全量日志 |
|---|---|---|---|
| 1 | `test_restore_rejects_in_memory_db` | ok / 1 passed | **ok** |
| 2 | `test_registry_open_in_memory_initializes_schema` | ok / 1 passed | **ok** |
| 3 | `test_registry_open_in_memory_writes_schema_version` | ok / 1 passed | **ok** |
| 4 | `test_session_view_recovered_from_log_after_restart` | ok / 1 passed | **ok** |
| 5 | `test_workspaces_share_global_cas_but_keep_local_cas_separate` | ok / 1 passed | **ok** |
| 6 | `test_validate_owned_path_accepts_dir_owned_by_peer_sid` | ok / 1 passed | **ok** |
| 7 | `test_validate_owned_path_accepts_existing_directory` | ok / 1 passed | **ok** |
| 8 | `test_validate_owned_path_accepts_file_when_file_required` | ok / 1 passed | **ok** |
| 9 | `test_validate_owned_path_rejects_dir_owned_by_other_principal` | ok / 1 passed | **ok** |
| 10 | `test_validate_owned_path_rejects_file_when_dir_required` | ok / 1 passed | **ok** |
| 11 | `test_validate_owned_path_rejects_nonexistent` | ok / 1 passed | **ok** |
| 12 | `test_windows_probe_admin_membership_returns_diagnosable_result` | ok / 1 passed | **ok** |

**12/12 双向绿 ⇒ C4 通过。** 护栏测试本身**未做任何修改**
（`git diff` 对 `mod tests` 内这些函数零改动，AC-1-2 已核）。

> 第 6 项「属主相关全部测试」的枚举口径：`--list` 里匹配
> `ownership|own.*probe|validate_owned|check_path_owner|admin_membership` 的全部 7 条
> （`ownership_allows` 本身无独立 `#[test]`，其消费方即上述 `validate_owned_path_*` 与
> `test_windows_probe_admin_membership_*`）。

---

## 段 9 · 结论

**PASS。**

一句话理由：**在验收 HEAD `ca0fd05` 上重跑，watchdog 计数 0（baseline 94）、
三条件合取全满足、12 项护栏双向绿；唯一判据偏离是派工文把 AC-3-1 的
`filtered_out==0` 误用于模块级，按 daemon `check_items`（AC-2-3：只要求闭合）判定成立。**
