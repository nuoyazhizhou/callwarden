# E7 Scope 修订 —— 主因越出白名单（H5 夹具全量哈希）

> ## 🚫 第一优先：本卡 `dispatch.rs` **不可达**，白名单只是「理论范围」
> **⚠️ 卡 DB 的 `step#1.target_file` 只有 `rust_ext/src/daemon/workspace.rs`。**
> **⚠️ daemon 的 `changes.file_path` 校验是 `==` 完全相等（`task_collab_lifecycle.rs:302-310`：`!allowed.iter().any(|item| item == &file_path)`）。**
> **⚠️ 因此 `dispatch.rs` 改动无法 report 到 step#1，即使本文档 §2.1 把它列为白名单。**
> **⚠️ 已穷举的改卡路径（`reopen` / `split` / `step-resolve` / `contract-revise`）均不能修改 `step.target_file`**（详见 §2.1bis）。
> **⚠️ 结论：M1（改 `dispatch.rs`）本卡不可达 → 走 **D+**（`workspace.rs` 内**改构造函数** + `#[cfg(test)]` 兜底）。§3 的 M1/M3 仅为 O-06 的设计参考，不是本卡执行方案。**
> **✅ D+ 覆盖 `snapshot_state.rs:9402`**：`cfg(test)` 对整个 lib crate 的 test 构建生效，`:9402` 调的正是 `with_data_root` ⇒ 自动命中分支（§2.1bis）。**这是 D+ 优于「只改三夹具」的关键。**

> ## ⚠️ 本文件 §2.1 是「理论范围」，**可执行范围见 §2.1bis**
> ## ⚠️ 只读卡 DB 判「越界」的结论一律无效；只读本文档 §2.1 判「可达」的结论同样无效。

> **行号来源说明（G-6）**：本文件行号基于 commit `1f22079` 的 HEAD 实读。其后插桩 commit `8efea3c`（+229 行）已使行号整体漂移约 +205。→ **任何角色使用本文件时，一律以「符号名 + 代码内容」重新定位，不得直接引用行号。**

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R3 修订（E7）→ **R4 二次修订（target_file 不可达 → D+ 定案）**
- **生成时间**: 2026-11-30 01:40 +0800（§2.1bis 与 D+ 定案加入；命名于 v2.7 统一为 D+，原称 M2）
- **依据 HEAD**: `633fca6`（含 executor step#0 全部提交）
- **触发**: `design-gate.md` **E7** —— step#0 归因指向 `dispatch.rs`，不在原白名单（原白名单只有 `rust_ext/src/daemon/workspace.rs`）
- **追溯唯一落点**: [`task-map.md`](./task-map.md)
- **AC 版本**: `AC-v1`（作废）→ **`AC-v2`**（本文件 §4 冻结）

---

## 1. 我自己复核的结论（不采信转述）

按 `design-gate.md` **E10** 的硬规则，主理人给的链路我逐环实读代码 + 独立测量，不只看结论。

### 1.1 代码链路（全部实读确认）

```
workspace.rs 三夹具（无嵌套，各自独立构造）
  make_state()                  :4903 → WorkspaceDaemonState::new()        :2253
  make_state_with_data_root()   :7223 → WorkspaceDaemonState::with_data_root() :2269
  make_state_with_file_registry():9572 → WorkspaceDaemonState::with_data_root() :2269
                                                    ↓
                                    base: DaemonState::default()   dispatch.rs:213
                                                    ↓
                    authority_id_from_env()        dispatch.rs:217  ──┐ 第 1 次全量哈希
                    task_db_fingerprint_from_env() dispatch.rs:218  ──┤ 第 2 次全量哈希
                                                                      │
                    authority_id_from_env 内部 :3072 也调 ────────────┘
                    → 确认：**authority_id 的派生本身就复用 fingerprint**，
                      所以 memoize 一处即可同时消掉两次
                                                    ↓
                    task_db_fingerprint_from_env() dispatch.rs:3093
                    → canonicalize + 打开主库与 -wal
                    → BufReader(1 MiB) 流式 read → hasher.update(chunk)
                    → **无任何缓存、无 size 上限、无 mtime 短路**
```

**我额外查到的、主理人报告里没有的一条**：`task_db_fingerprint_from_env()` 在整个仓里只有 **2 个调用者**（`dispatch.rs:218`、`:3070`），且都在 `authority_id_from_env` / `default()` 这条链上。→ **在这一个函数内部加缓存，即可覆盖全部 83 处夹具**，不需要逐个改夹具。这是选项 A 的结构性优势。

### 1.2 夹具计数（我的口径与主理人略有差异，不影响结论）

`grep -c` 计的是**行数**（含定义行），我按「调用点数」重算：

| 夹具 | 定义 | 行数命中 | **调用点数（真实）** |
|---|---|---|---|
| `make_state()` | `:4903` | 30 | **27** |
| `make_state_with_data_root()` | `:7223` | 51 | **50** |
| `make_state_with_file_registry()` | `:9572` | 7 | **6** |
| 合计 | 3 | 88 | **83** |

> **⚠️ 本节数字已二次更正（权威口径见 `ac-map.md` §0bis）**
> 我最初写「84」，主理人 `grep -c` 得 88，executor 也得 88。三个数**都不是真实调用点**。差异已完全交代：
> **88（全部文本提及）= 83（真实调用点）+ 3（定义行）+ 2（注释提及）**。
> `make_state()` 的 30 行里有 2 行是注释（其中 1 条由插桩 commit `8efea3c` 加入），所以调用点是 27 不是 29。
> **AC 要的是「付这笔钱的地方」，故用 83。** 但该数会随其他卡新增测试变化 → **executor 必须用 `ac-map.md` §0bis 的命令当场重测，不得直接引用 83。**

主理人报「51 / 7 / 30 = 88」。**差额 5 处 = 3 定义行 + 2 注释提及，量级结论不受影响**，但 AC 里要用可复算口径，避免又出现 E12 式分歧（见 `ac-map.md` §0bis）。

**三夹具无嵌套**（各自独立 `WorkspaceRegistry::open_in_memory()` / `open()` 后直接调构造函数），所以调用点数即哈希次数，不存在重复计数。

### 1.3 我独立测的量级（这是全案最重要的证据）

```
D:\ 本机实测（我自己跑，非转述）：
  目标文件  C:\Users\wanpi\.callwarden\callwarden.db
  大小      1,712,381,952 B = 1.595 GiB   (+ callwarden.db-wal 733,392 B)

  纯读取      1.595 GiB in 1.01s = 1701 MB/s      ← IO 完全不是瓶颈
  读+sha256   1.595 GiB in 2.42s =  707 MB/s      ← 用优化 C 实现，哈希本身只加 1.4s
```

→ **H1（文件 IO / AV 扫描）被彻底排除**。IO 快到可以忽略；时间全在 **debug 构建下 `sha2` 的 CPU**。

### 1.4 我从量级反推出的、比原诊断更要紧的一条

debug 构建的 `sha2` 实测约 **8.7 MB/s**（主理人反推，与实测 393.90s 自洽）。对照我测的优化 C 实现 **707 MB/s**：

> **debug / release 的哈希速度差约 81 倍。**

这意味着 root cause 是**两个因子相乘**，不是单一的：

| 因子 | 内容 | 性质 |
|---|---|---|
| **F-a** | 每次夹具构造都全量哈希整个 DB（O(DB size) 进测试热路径） | **设计缺陷** —— 本卡要修 |
| **F-b** | debug 构建下 sha2 比优化实现慢 ~81× | **构建剖面放大** —— 不能当修复手段 |

推论（必须写进验收，否则 executor 可能走偏）：
- 用 `--release` 跑测试会「让问题消失」（4.8s vs 375s），**但这是掩盖不是修复**，属 `design-gate.md` N4/N5 同类禁区。
- 真正的判据是「**测试路径不再做 O(DB size) 工作**」，而不是「墙钟变快」。

### 1.5 我推翻自己上一轮的 F3 解释（诚实更正）

`requirements-brief.md` §2.1 事实 F3 我写过「两数据集吞吐相差 14 倍 → 支持争用放大」。**这个解释是错的。**

用现在的根因重算：83 夹具 × 375s ≈ **31,500 线程秒**，是**两次运行都要付的同一笔固定成本**。

| 运行 | 固定成本 | 线程 | 理论墙钟 | 实测 | 比值 |
|---|---|---|---|---|---|
| 模块级 | 31,500 ts | 16 | ~1969s | 3117.12s | 1.58 |
| 全量 | 31,500 ts | 22 | ~1432s | 2690.79s | 1.88 |

→ 两次墙钟**相近（3117 vs 2690）不是因为争用放大，而是因为同一笔固定成本主导了两次运行**，测试数多 12 倍几乎不影响墙钟。

**F3 的数字是对的，我的解释是错的。** 正确的解释是「固定成本主导」，这也解释了为什么 12 倍测试数只带来 14% 的墙钟差异。

**后果**：`design-gate.md` U-01（争用放大假设）**判 refuted**；`AC-0-4` 缩放实验的设计前提消失（见 §4）。

---

## 2. 范围修订

### 2.1 权威白名单（v2.5 —— **只有 `workspace.rs`**）

| 文件 | 状态 | 说明 |
|---|---|---|
| `rust_ext/src/daemon/workspace.rs` | **✅ 唯一白名单** | 卡 DB `step#1.target_file` 就是它；D+ 方案全部改动落在此文件 |
| `rust_ext/Cargo.toml` | ❌ 禁止 | AC-1-4 禁止构建剖面逃逸 |
| `peercred.rs` / `replicator.rs` / `cas.rs` / `dispatch.rs` / `snapshot_state.rs` | ❌ 不在白名单 | 后者两者**技术上不可达**（见 §2.1bis），前三个与本主因无关 |

> **为什么这里不再列 `dispatch.rs`**：主理人 2026-11-30 明确要求「白名单保持 `workspace.rs`，**不列 dispatch.rs**，因为不可达」。v2.4 及更早版本把它列为「理论白名单」，实践证明**会造成误导**（读到的人以为可以改）。↓ 历史记录保留在 §2.1bis 的不可达说明里。

**D+ 方案在本文件内的改动点（全部在 `workspace.rs`）**：
1. `impl WorkspaceDaemonState` 的 `new` —— `base:` 一行改为调私有辅助
2. `impl WorkspaceDaemonState` 的 `with_data_root` —— 同上
3. **新增** 私有辅助 `default_base_for_test_or_prod()`（`#[cfg(test)]` / `#[cfg(not(test))]` 双分支）
4. `mod tests` 内新增 **AC-1-7 的指纹契约测试**（含 §0septies 三层设计）

### 2.1bis 可执行范围（**这才是本卡能动的文件**）

| 文件 | 理论范围（§2.1） | **可执行？** | 说明 |
|---|---|---|---|
| `rust_ext/src/daemon/workspace.rs` | ✅ | **✅ 唯一可达** | 卡 DB `target_file` 就是它 |
| `rust_ext/src/daemon/dispatch.rs` | ✅ | **🚫 不可达** | 改动无法 report 到 step#1（`==` 校验） |
| `rust_ext/src/daemon/snapshot_state.rs` | ⚠️ 可选 | **🚫 不可达** | 同上；且**不需要改**（见 §3 D+，`cfg(test)` 分支自动覆盖） |
| `rust_ext/Cargo.toml` | ❌ | ❌ | AC-1-4 禁止构建剖面逃逸 |

**为什么 D+ 改 `workspace.rs` 的构造函数就能覆盖 `snapshot_state.rs:9402`**：

`cargo test --lib` 编译整个 crate 时 `cfg(test)` 生效，**所有模块**（含 `snapshot_state.rs`）都在同一 test 构建里。`snapshot_state.rs:9402` 调的是 `WorkspaceDaemonState::with_data_root(...)` —— 只要该函数体内有 `#[cfg(test)]` 分支，**它就自动被覆盖**，无需改 `snapshot_state.rs`。

**⇒ M1 的「一次覆盖全部调用点」优势被 D+ 以另一种方式实现了**（M1 靠缓存覆盖，D+ 靠 cfg 分支覆盖），**而 D+ 不需要出白名单**。这是 D+ 优于 M1 的关键点，也是本卡不再需要 `dispatch.rs` 的原因。

**D+ 的唯一代价（如实登记）**：M1 顺带把**生产** daemon 启动的哈希次数从 2 降到 1（187s → ~98s）；**D+ 对生产零改善**。→ 生产启动成本**只能靠 O-06 解决**，本卡放弃该收益。

`snapshot_state.rs:113`（`SnapshotStateDaemon::new`）与 `:123` 是**生产构造函数**，测试 `:9402` 经它们间接调 `WorkspaceDaemonState::with_data_root`。若走选项 A（在 `dispatch.rs` 内缓存），**无需改本文件**；若只走选项 B（改夹具），则 `:9402` 仍会慢。→ **这是选 A 的第二个结构性理由**。

> **⚠️ 上面这段已被 §2.1bis 取代**：A（`dispatch.rs`）**不可达**；而 D+（改 `workspace.rs` 构造函数 + `cfg(test)`）**同样能覆盖 `:9402`**（cfg 分支对整个 test 构建生效）。故本段只保留作推理留痕。

---

## 2.1ter 为什么 D+ 必须改**构造函数**而不是**夹具**

| 做法 | 能否覆盖 `snapshot_state.rs:9402` | 结论 |
|---|---|---|
| 只改 `workspace.rs` 的三个测试夹具（`make_state` / `make_state_with_data_root` / `make_state_with_file_registry`） | ❌ `:9402` 不经过它们，直接调生产构造函数 | **不够** |
| 改 `WorkspaceDaemonState::new` / `with_data_root` 的函数体，加 `#[cfg(test)]` 分支 | ✅ 所有调用点（含 `:9402`）在 test 构建下都走分支 | **必须这样才能达标 AC-2-1** |

**这也是为什么不能只做「夹具改造」** —— 主理人 2026-11-29 已确认「M1 必需」，现在 D+ 以构造函数形态承担了同一职责。

---

## 3. 修复方案修订（原 N1–N6 → 新 M1–M3）

主理人给了三个选项，我按现有门禁规则重排并补两条他没覆盖的风险。

### 🚫 M1 —— `dispatch.rs` 内缓存（**本卡不可达，仅 O-06 参考**）

> **不可执行**：`dispatch.rs` 改动无法 report 到 step#1（§2.1bis）。以下仅保留作 O-06 设计参考。

~~按解析后路径键化缓存~~（原设计：`Mutex<Option<(PathBuf, String)>>`，按 canonical path 命中；**不得用裸 `OnceLock`**，因 `config.rs` 的 `IsolatedDaemonEnv` 会临时改/清 env，裸 OnceLock 会永久缓存错值）。

**保留价值**：若 O-06 选「丙（保持 O(size) + 只做缓存）」，这段设计与两条判据（键含路径、键不含 size/mtime）可直接复用。

### ✅ D+（= 原 M2 的构造函数形态）—— `workspace.rs` 加 `#[cfg(test)]` 分支（**主理人裁决，本卡唯一执行方案**）

**改哪里**（全部在 `workspace.rs`，卡 DB 白名单内）：

`impl WorkspaceDaemonState` 的 **`new`** 与 **`with_data_root`** 两处 `base: DaemonState::default()` → 改为 `base: Self::default_base_for_test_or_prod()`，并新增私有辅助：

```rust
impl WorkspaceDaemonState {
    /// 测试构建下不触碰真实 task DB；生产构建完全走 DaemonState::default()。
    #[inline]
    fn default_base_for_test_or_prod() -> DaemonState {
        #[cfg(test)]
        {
            // 照抄 dispatch.rs 既有先例（mod tests::make_state）：
            // 手动构造 + 固定占位值，避免全量哈希用户库
            DaemonState {
                start_time: std::time::Instant::now(),
                schema_version: super::SCHEMA_VERSION,
                pid: std::process::id(),
                task_collab_store: None,
                authority_id: "test-authority".to_string(),
                transport: "named-pipe".to_string(),
                task_db_fingerprint: String::new(),
                task_loop_control: None,
                build_flights: std::sync::Arc::default(),
            }
        }
        #[cfg(not(test))]
        {
            DaemonState::default()
        }
    }
}
```

**四条好处**
1. 全在 `workspace.rs` 内 → **不触 target_file 卡点**
2. `#[cfg(test)]` 只影响测试构建 → **生产语义零变化**（由 AC-1-8 机器验证）
3. `snapshot_state.rs:9402` 也被覆盖（调同一函数，见 §2.1bis）
4. 83 处夹具 + snapshot_state 那条**全部免付哈希**

**为什么不能只改夹具**：见 §2.1ter（`:9402` 不经夹具）。

#### ✅ 实测实证：D+ 从「更彻底」变成「实测必需」（executor 2026-11-30，我复核）

executor 对 `snapshot_state.rs` 的 `make_cold_load_fixture` 做了 A/B —— **该 fixture 不进 `workspace.rs` 的 `mod tests`**：

| 组 | 条件 | 墙钟 |
|---|---|---|
| A | 默认 env（付 2 次哈希） | **74.45 s** |
| B | `CW_DAEMON_AUTHORITY_ID=probe`（付 1 次） | **34.69 s** |

```
B/A = 34.69 / 74.45 = 0.466  ∈ [0.4, 0.6]   ✔ 因子自检通过
⇒ 该路径同样付 2 次哈希
```

**⇒ 若只改 `workspace.rs` 三夹具，`snapshot_state` 这条仍付全量哈希，`over 60 seconds` 可能仍 >0，AC-2-1 会 FAIL。**

**这条与 §2.1bis 的推理互为印证**：
- **推理说「能覆盖」**：`cfg(test)` 对整个 lib crate 的 test 构建生效，`:9402` 调的正是 `with_data_root` → 自动命中分支
- **实测说「必须覆盖」**：它确实付 2 次哈希，且不在夹具覆盖范围内

⇒ **D+（改构造函数）不是「更彻底的选择」，是「唯一能达标的选择」。** 主理人 2026-11-30 采纳此结论。

**必须同时做的两件事**
- **AC-1-7（防 MASKING）**：留一个测 `DaemonState::default()` 校验指纹格式 —— 否则指纹逻辑再无覆盖。三层设计见 `ac-map.md` §0septies（含我实测到的 `HOME` 竞态与 grace-skip 解法）。
- **AC-1-8（cfg 隔离）**：`cargo build --lib` 成功 **且** 非 test 产物 grep `test-authority` == 0。

**⚠️ 字段清单必须与 `DaemonState` 当前定义逐字段对齐**（`dispatch.rs` 的 `impl Default`）。若将来加字段，`default_base_for_test_or_prod` 会编译失败 —— 这实际是**好事**（编译期提醒同步），但要在 fix-note 里写明这点。

**⚠️ 部署观察**：这是**在 `pub` 函数体内**加 `#[cfg(test)]`，与 `dispatch.rs:4019` 那个「测试模块内私有辅助」风险不同 —— 前者一旦 `cfg` 失效会污染生产。故 AC-1-8 的项②（产物 grep）是**必需**而非可选。

### ⏸ M3 —— 让指纹本身变便宜（O(size) → O(1)）**不在本卡，属 O-06**

见 §8bis.3 四方案（甲/乙/丙/丁）。


### 3.1 定案：**D+ 单独执行**（v2.5，主理人裁决 —— 原「M1+M2」与「M2 只改夹具」两版均作废）

> **原结论「M1+M2」的依据是「M2（夹具改造）覆盖不到 `snapshot_state.rs:9402`」。该依据只对「改夹具」形态成立；D+（改构造函数 + `cfg(test)`）**覆盖全部调用点**，故 M1 的必要性消失。**

| | M1（`dispatch.rs` 缓存） | **D+（构造函数 `cfg(test)`）** |
|---|---|---|
| 卡 DB 可达 | 🚫 不可达 | ✅ 可达 |
| 覆盖 83 处夹具 | ✅ | ✅ |
| 覆盖 `snapshot_state.rs:9402` | ✅ | ✅（同一 test 构建内） |
| 生产语义变化 | 有（缓存语义，需 reviewer 判） | **零**（`cfg(not(test))` 原样走 `default()`） |
| 引入新语义风险 | 需键化，防跨模块竞态 | 无缓存 ⇒ 无缓存风险 |
| 生产启动改善 | 2 次→1 次（187s→98s） | **无改善** |
| AC-1-6（键化缓存） | 适用 | **N/A（本卡无缓存）** |

**⇒ 本卡只做 D+。** 唯一代价是放弃生产启动的 2→1 改善 —— 该收益移交 **O-06**（`scope-revision-e7.md` §8bis.3，四方案已备）。

**「M2（现名 D+）靠 env 逃逸 0.11s」的说法要更正**：那是把 `CW_DAEMON_TASK_DB` 指向小文件，属**环境逃逸**，不是修复（原 AC-0-6 已禁止用它充数）。D+ 生效后，同一测试在**默认 env** 下也应到亚秒级 —— 这才是 AC-2-1 要验的。

---

## 4. AC 重写（AC-v2）

### 4.1 变更摘要

| AC | v1 | **v2** |
|---|---|---|
| AC-0-2 主因 | H1–H4 之一，份额 ≥60% | **H5「夹具构造期全量 DB 哈希」**，份额 **≥99%**，且须给出「每夹具哈希字节数 = 夹具数 × 2 × DB 字节数」的实算 |
| AC-0-4 缩放实验 | 三模型判定 | **取消**（见 4.3） |
| AC-2-2 模块级降幅 | ≥10× | **降为参考值，不参与判决**（**v2.2 终裁**：曾写 ≥50× → ≥2.5×，均因**档位依赖**作废。同库实测 8.3–38.4 MiB/s，慢档天花板 ≈2.9×、快档仅 ≈1.26×） |
| AC-3-4 全量降幅 | ≥10× | **降为参考值，不参与判决** |
| AC-2-1 | 计数 == 0 | **升为唯一 PASS/FAIL 判据（档位无关）** |
| AC-0-3 baseline 三要素 | revision / 命令 / 宿主负载 | **保留并新增第 4 要素：DB size 指纹**（见 4.2） |
| 新增 AC-0-6 | — | **测试不得依赖 ambient DB 大小**（见 4.5） |
| 新增 AC-1-4 | — | **禁止用构建剖面逃逸**（见 4.6） |

### 4.2 AC-0-3 第 4 要素（本卡最关键的防伪点）

**问题的严重性**：基线墙钟正比于 `$HOME/.callwarden/callwarden.db` 的**大小**，而这是**用户环境态、会变**：

```
实测：1,712,381,952 B，mtime 2026-11-29 20:59（今天，且是活体 daemon 正在写的库）
```

→ 库还在长。**同一台机器隔一天跑 baseline，墙钟就会不同。**

**新增第 4 要素**：baseline 日志头部必须记录
1. 解析出的 DB 路径（`CW_DAEMON_TASK_DB` 或 `$HOME/.callwarden/callwarden.db`）
2. **主库字节数** + **`-wal` 字节数**
3. 两个文件的 mtime

验收运行时必须逐项比对。**DB 大小不同 → 判「不可比」，不得计算降幅**（这是 E12 的同类形态，载体从测试数换成 DB 大小）。

### 4.3 取消 AC-0-4 缩放实验（理由）

原设计是为了区分三个并发模型（`R≈1` 全局串行点 / `R≪1` 争用放大 / `R≈16` 每测试固定开销）。现在：

- 根因是**每夹具固定的 CPU 哈希成本**，与并发模型无关；
- 该实验要跑 2×16 测试 ≈ 2×375s+ ≈ 15 分钟起（且随 DB 增大而恶化），**它唯一能得出的结论（R≈16）已经被公式直接算出来了**：
  `83 × 375s` 与 `83 × 375s / threads` 的关系是恒等式，无需实验；
- 更关键：**主理人已要求 executor 停止 baseline 作业**，再做缩放实验是花 15 分钟确认已知结论。

→ **判 N/A 作废**，省下的时间转投 AC-0-6（见 4.5）。这是预算决策，已计入本修订。

### 4.4 降幅阈值重算

单测试实测 393.90s；D+ 后同一测试（按 env 逃逸实测）0.11s。

| 场景 | v1 基线 | 修复后合理预期 | 建议阈值 | 理由 |
|---|---|---|---|---|
| 模块级 | 3117.12s | ≈1,074s（下界，慢档） | **参考值，不判决** | 天花板 ≈**2.9×**（83 夹具 × 393.90s ÷ 16 线程 = 2,043s 可削，占 66%）。**不要用 3581× —— 那是单测试比值，套件里还有 100+ 个不做哈希的测试在稀释** |
| 全量 | 2690.79s | ≈1,205s（下界） | **参考值，不判决** | 天花板 ≈**2.2×**（同 32,694s ÷ 22 线程 = 1,486s，占 55%） |

> ⚠️ **本表初稿的两个阈值（≥50× / ≥10×）已被 AC-v2.1 推翻并下调**。原因是我把单测试比值 3581× 错误外推到套件级。完整天花板推导见 `ac-map.md` §1.1bis。**看到 2.5× / 2× 即达标，不得按 50× / 10× 判 FAIL。**

保留 v1 的**最强判据不变**：**模块级 `grep -c "has been running for over 60 seconds" == 0`**（AC-2-1）。降幅阈值只是辅助，长尾清零才是实质。

### 4.5 新增 AC-0-6：禁止依赖 ambient DB 大小（这条决定测试能不能进 CI）

**本 bug 在干净 CI 上不可见**：新环境没有 `$HOME/.callwarden/callwarden.db`（或只有几 MB）→ 哈希成本可忽略 → **hang 完全不发生**。这正是它活到今天没被发现的原因，也意味着**不能靠跑一次现有套件来证明修好了**。

**AC-0-6**：必须给出一个**不依赖 ambient 状态**的复现/验证手段。建议形态（executor 可选等效方案）：
- 用 `CW_DAEMON_TASK_DB` 指向**测试自造的已知大小文件**（如 512 MiB 稀疏/随机文件），断言 `DaemonState::default()` 的耗时随文件增长而**不增长**（缓存生效）或 ≤ 常数；
- 该验证必须能在干净环境独立跑，不要求任何人先攒 1.6 GiB 的库。

**没有这条 AC，修复无法被 CI 保护，回归必然复发。**

### 4.6 新增 AC-1-4：禁止用构建剖面逃逸

判据：`git show <commit>` 中**不得**出现 `rust_ext/Cargo.toml` 的 `[profile.test]` / `opt-level` 变更，也不得在测试命令里引入 `--release` 作为「修复」。理由见 §1.4（debug/release 差 81× 会掩盖问题）。

---

## 5. 合同修订（C 卡片）

| 卡片 | 变更 |
|---|---|
| C1（插桩） | **部分作废**。H3 三计时器与 IO 计时器已无价值（IO 已排除、属主探测已非主因）。保留的只有：确认 `default()` 调用次数与耗时。**工作树 +229 行插桩的去留由 executor 决定，但不得夹带进最终提交**（否则 AC-1-2/1-3 会判越界） |
| C2（归因） | 归因表四类 → **改为 H5 单点核算**：夹具数 × 2 × DB 字节 ÷ 实测吞吐 vs 实测墙钟，允许 ±10% 误差 |
| C3（修复） | **v2.5 定案：单一 C3（D+：`workspace.rs` 构造函数 `#[cfg(test)]` 分支）**。原「拆为 C3a(M1)+C3b(M2)」作废（M1 不可达） |
| C4（护栏） | **新增护栏**：`config.rs` 的 `IsolatedDaemonEnv` 相关测试必须全绿（证明键化缓存没有破坏 env 隔离） |
| C5 / C6 | 保留，阈值按 §4.4 |

---

## 6. 新增 gate 教训（G13）

**「MECE 穷举 4 个假设」不等于「真相在 4 个里面」。**

本卡实际轨迹：
- R0–R3 围绕「**等待**」（锁 / IO / 串行点）设计 H1–H4；
- H1/H2/H3/H4 **全部被否**；
- 真相在第 5 个位置，而且 **`dispatch.rs:4020-4025` 就有注释写明过这个坑**——只是没人把注释和现象连起来。

**两条可执行规则，建议进 `design-gate.md`**：

1. **定因阶段必须先做一次仓内全文检索**：用现象关键词（如「慢」「hang」「全量哈希」「thrash」「超时」）扫 `src/**` 的注释与 doc，再列假设。仓内注释是**最便宜的证据源**，本次它直接给出了答案。
2. **假设集必须包含「环境放大因子」这一维**：本卡真相 = 设计缺陷（全量哈希）× 构建剖面（debug 慢 81×）。只查代码不查剖面，就会得出「IO 慢」这种错解。

已写入 `design-gate.md`。

---

## 7. 两条必须先说的风险（我无法自行消除）

### 7.1 ✅ 已处理：+229 行插桩已作为**独立 commit** 提交（`8efea3c`）

```
当时：git status: M rust_ext/src/daemon/workspace.rs，+229 / −5（未提交）
现在：8efea3c feat(probe): T-1795956932379 step#0 C1 三锚点计时插桩（env 门控，默认关闭）
```

**处置结果**（符合主理人裁决）：插桩**单独提交**，未夹带进任何 fix 提交 → **AC-1-3 不会判越界**，且这份可复现观测设施得以保留（`CALLWARDEN_WSHANG_PROBE` 默认关闭、已验证无输出）。

**遗留影响**：行号从 `1f22079` 基准漂移约 +205 → 见文件头「行号来源说明」。**本文件与所有 AC 一律改用符号名 + 内容锚定。**

### 7.2 ⚠️ 主因的「量级」依赖活体 daemon 正在写的库

DB 现在 1.595 GiB、mtime 今天 20:59、WAL 733 KB。**库还在长**。所以：
- 393.90s / 3117s 这两个数**只对「1.595 GiB 的库」成立**；
- 所有 AC 必须绑定 §4.2 的第 4 要素（DB size 指纹），否则跨天重测必然不可比。

---

## 8bis. 🔍 O-06 的真正根因：契约文档 O(1) vs 实现 O(size)，为一个从未落地的保护付全额成本

> 本节由 executor-hang 发现、我逐条实查复核。**这是本轮最有价值的一条**，因为它把 O-06 从「实现跑偏」重新定性为「文档与实现分歧 + 消费方缺失」。

### 8bis.1 事实三层（我逐条实查）

**第一层 —— 契约文档写的是 O(1)**：
`docs/design/windows-wsl-daemon-coexistence-contract.md:357`：
> `task_db_fingerprint_from_env()`：sha256(`CW_DAEMON_TASK_DB` **realpath + size**)

**第二层 —— 实现是 O(size)，且有注释说明为什么必须**：
`dispatch.rs:3093-3148` 实际做 `sha256(realpath + 存在标志 + size + **全文件内容** + `-wal` 同样四项)`，1 MiB 分块流式读完。
`dispatch.rs:3113-3115` 注释：
> SQLite 的最新提交可能仅存在于 -wal；只 hash 主库路径+长度会让不同内容产生相同 fingerprint，**无法作为 authority pin**。

→ **实现是有意为之，不是跑偏。**

**第三层 —— 而那个「authority pin」的消费方从未实现**（本节最关键的实查）：

| 契约文档声称 | 全仓实查结果 |
|---|---|
| `verify_authority(expected_authority_id, expected_fingerprint)` | **0 处**（`.rs` / `.py` 均无） |
| `E_AUTHORITY_MISMATCH` | **0 处**（只有名字不同的 `E_WORKSPACE_AUTHORITY_MISMATCH`，是 workspace binding，与 DB 指纹无关） |
| `tests/test_daemon_authority_handshake.py` | **文件不存在** |
| `tests/test_windows_wsl_authority_e2e.py` | **文件不存在** |
| `server/daemon_client.py`（4340 行）内的指纹校验 | **无**（全文件 `fingerprint` 仅 1 次，是 `toolchain_fingerprint`） |
| `.py` 中 `task_db_fingerprint` | **0 次** |

而契约 `:350` 把这一整段标为「**实现状态（子任务1 已落地）**」。

**`task_db_fingerprint` 的唯一消费点**：`dispatch.rs:420-421`（health/ping 响应输出），**纯信息性**。

### 8bis.2 因果链

```
契约写 O(1) 方案（path + size）
  → 实现为了支撑 authority pin 改成 O(size)（合理，注释已说明）
    → 但 authority pin 的消费方（verify_authority）从未实现
      → 结果：为一个不存在的保护，每次 daemon 启动付 O(1.6 GiB)
```

⇒ **O-06 的 187s 不是「实现跑偏」，是「为一个从未落地的功能付了全额成本」。**

### 8bis.3 O-06 的三个方案（语义决策，planner 不定，交主理人 + reviewer）

| 方案 | 做法 | 收益 | 代价 |
|---|---|---|---|
| **甲** | 落地 `verify_authority`（实现契约承诺） | 保住 O(size) 的意义；启动成本换来真实保护 | 要改客户端 + 新增两侧测试；工作量最大 |
| **乙**（**主理人倾向，我也倾向**） | 实现退回 O(1)：`path + size + mtime` | 启动从 187s → 毫秒级 | 失去「区分同 size 不同内容」能力 —— **但该能力当前无人消费** |
| **丙** | 保持 O(size)，只做 M1 缓存 | 零语义风险 | 启动仍 187s（**不改善**），只把 2 次降到 1 次 |
| **丁**（补充） | `path + size + mtime + 前 N KB` | 折中 | `:3113-3115` 的注释恰恰否掉了 size-only 思路；mtime 对「备份还原同 mtime」场景不可靠 |

**我的判断（供参考，非结论）**：倾向**乙**，理由同主理人 —— 保护一个不存在的消费方没有意义。但**必须同时做两件事**：①改契约文档（否则下一个人会再次以为 verify_authority 存在）；②在卡里写明「若将来落地 verify_authority，需重新评估指纹算法」。**否则乙会把一个真实的安全缺口永久化**。

**⚠️ 范围声明（v2.7 补，防 reviewer 误判）**：**本节（§8bis）讨论的是「生产侧指纹算法」，与本卡方案无关。** 本卡**不碰** `dispatch.rs` / `snapshot_state.rs` / `Cargo.toml`。

**⚠️ 本条不进本卡**：本卡只做 **D+**（`workspace.rs` 构造函数 `#[cfg(test)]` 兜底，**测试侧 0 次哈希**），不动指纹算法。O-06 独立立卡。

### 8bis.4 给 reviewer 的防误判说明（主理人要求）

若 reviewer 照契约文档去核 `verify_authority` / `E_AUTHORITY_MISMATCH` / 那两个测试文件，**他会找不到**。这不是「executor 删了代码」也不是「本卡引入的回归」——**这三项从未实现，是契约文档过期**。证据就是 §8bis.1 那 6 行实查。**不得据此判 BLOCKED。**

---

### 8bis.5 O-06 应纳入的五件事（按主理人 2026-11-30 指示排序）

| 序 | 事项 | 说明 |
|---|---|---|
| **0（最高）** | **治理机制缺陷：`target_file` 完全相等校验 ⇒ 「定位后发现主因在 scope 外」时无合法扩 scope 路径** | **不是本卡特有**。本卡为此走了 A/B/C/D 四选项、绕了一整轮。根因是 daemon 的 `!allowed.iter().any(\|item\| item == &file_path)` 精确匹配 + **无任何合法更新 `task_steps.target_file` 的子命令**（`reopen`/`split`/`step-resolve`/`contract-revise` 已穷举）。**任何「定位后根因在别处」的卡都会撞上。**建议：给 `contract-revise` 增加改 `step.target_file` 的能力，或新增 `task step-retarget` 子命令（需 adjudicator + lease） |
| 1 | 生产 daemon 启动 187s（D+ 不改善） | 改指纹算法 O(size)→O(1)，四方案见 §8bis.3（甲/乙/丙/丁） |
| 2 | `dispatch.rs:4020` 错误注释（写成「磁盘 thrash 拖到 100+s」，实测 IO 仅 1.01s） | 本卡不可达 ⇒ 遗留，与 #1 同文件一并修 |
| 3 | 键化缓存（若 #1 选丙） | 判据已在 `ac-map.md` AC-1-6 定义并移交（键含路径 / 键不含 size·mtime） |
| 4 | 契约文档 vs 实现分歧（`:350` 标「子任务1 已落地」但 `verify_authority` 全仓 0 处） | **必须改契约文档**，否则下一个人仍会以为校验存在，重演本次 U-07 论据失效 |

> **第 0 项应排在 O-06 第一位**（主理人指示）：它会影响**任何**「定位后发现根因在别处」的卡，是**治理机制**问题而非本项目性能问题。

---

## 9. 未决项更新

| 编号 | 状态 |
|---|---|
| U-01（争用放大） | **`refuted`** —— 见 §1.5。实测落在「固定成本主导」模型 |
| O-01（主因为何） | **`confirmed` → H5**（夹具构造期全量哈希），份额 ≥99% |
| O-02（`:memory:` 回退占比） | **作废**（与主轴无关；H2 已非主因） |
| O-03（Win32 探测耗时） | **降级为 open、不阻塞**（H3 非主因；`check_path_owner` 的实际开销可在 D+ 后再评估） |
| **O-04（已结清）** | **阈值已二次修正（AC-v2.1）**：原写「≥50× / ≥10×」是**我用单测试比值 3581× 外推套件**的错误，套件级天花板实为 **≈2.9× / ≈2.2×**。→ 阈值定为 **≥2.5× / ≥2×**，推导见 `ac-map.md` §1.1bis。**主判据改为 AC-2-1/AC-3-3（`over 60 seconds` 清零）**，它不受天花板限制 |
| O-05（Linux CI） | 保留 open（DB 哈希是**跨平台**的，故 hang 同样存在；本卡不在 Linux 取证） |
| **O-06（新，主理人已裁「立卡但不在本卡」）** | **生产 daemon 启动仍付 O(DB size) 哈希**（1.6 GiB ≈ 187s CPU）。M1 只让 2 次→1 次。主理人裁决：**单独立卡**，理由①M3 改 `authority_id` 碰撞面是语义决策②本卡目标单一（解锁 T6-02）③修 M1 后 187s 仍在但不再 ×2。**等本卡 step#0/1 收敛后派 planner** |
| **U-07（v2.3 前提已更正 —— 原论据作废）** | ~~M1 键化缓存是否影响 `authority_id` 的 pin 语义~~ **原论据的前提在执行层不存在**：我原写「authority_id 是身份 pin（`dispatch.rs:3088` 注释）」，据此担心缓存写坏身份判定。**实查：`verify_authority` 0 处、`E_AUTHORITY_MISMATCH` 0 处、两个声称的测试文件都不存在**（详见 §8bis.1）。`task_db_fingerprint` 唯一消费点是 `dispatch.rs:420-421` 的 health 响应输出，**纯信息性**。<br>⇒ **U-07 的问题改写为**：「键化缓存是否引入了影响具体消费方（health 投影）的不一致？」—— 答案是：唯一消费方只输出当前值，无新鲜度依赖 ⇒ **不影响**。<br>**但 reviewer 仍须独立判**，且须同时确认 §8bis 的「消费方缺失」判断无误。**若将来落地 `verify_authority`，本结论失效，须重新评估。** |
| **U-08（v2.3 论证已更正）** | **裸 `OnceLock` 会造跨模块竞态污染**：`daemon/config.rs:694` 的 `test_apply_env_overrides_task_db` 在 `IsolatedDaemonEnv` 里 `set("CW_DAEMON_TASK_DB", "/home/user/.callwarden/callwarden.db")`（**不存在的假路径**）；`DAEMON_ENV_LOCK`（`config.rs:536`）**只约束 config.rs 模块内的测试**，挡不住别的模块并发读该 env。libtest 并行下，workspace 的 83 处夹具可能在该窗口内构造 `DaemonState`，裸 `OnceLock` 一旦落地就**永久**持有错路径指纹。<br>⇒ **理由从「会被校验器拒绝」改为「会输出错误值且永久」**（因为校验器不存在，见 U-07）。键化缓存方案不变。已固化为 **AC-1-6**（两条可验证判据）+ **AC-G3** 反证面 |
