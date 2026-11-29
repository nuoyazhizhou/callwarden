# 函数级 Contract 卡片 —— daemon-workspace-test-hang

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R3（契约与基线）
- **生成时间**: 2026-11-29 21:30 +0800
- **依据 HEAD**: `e0c1f3` 的前一提交链见 `design-gate.md` §4；本文件基线 = `e0c1ff3`
- **符号锚定**: 见 [`symbol-anchor.md`](./symbol-anchor.md)（本文件只引用锚点编号 A1–A13）
- **AC 映射**: 见 [`ac-map.md`](./ac-map.md)
- **追溯唯一落点**: [`task-map.md`](./task-map.md)

> 一张卡片 = 一个可独立验收的单元。C1/C2 同属 step#0（插桩与定因），C3 属 step#1，C4/C5 属 step#2，C6 属 step#3。

---

## C1 —— 三锚点计时插桩（step#0）

- **锚点**：A2 `WorkspaceRegistry::read_conn` + A3 `init_conn` + A4 `open` + A11 `get_or_init_resources` + A8/A9/A10 属主探测链

### C1 优先级声明（主理人指令，不可降级）

**H3（属主 SID 探测链）与 H1（文件系统 IO）的插桩优先级同级，必须同时插、同时跑、同时进归因表。**

禁止只测文件 IO。理由：H3 的 `CheckTokenMembership` 若走 LSA 侧序列化，产生的正是**与测试数同阶的全局串行点** —— 这与「94/185 测试无差别地都 ≥60s」的形态高度吻合（不是个别慢，是**全部排同一队**）。而 H1（每测试几次文件 open）在形态上更可能产生「个别测试特别慢」而非「全员慢」。**两项必须都有独立读数，否则无法排除。**

具体到插桩点，H3 需要**三个分开的计时器**，不能合并成一个「属主探测」：
| 计时器 | 覆盖范围 | 为什么必须分开 |
|---|---|---|
| `owner_canonicalize` | `check_path_owner` 内的 `std::fs::canonicalize`（`validate_owned_path:1358` 另有一次） | 这是 IO，不是 Win32 调用；混进 `owner_sid_probe` 会虚高 H3、虚低 H1 |
| `owner_admin_probe` | `probe_admin_membership`（`AllocateAndInitializeSid` + `CheckTokenMembership` + `FreeSid`） | LSA 假设的**唯一**证伪点 |
| `owner_sid_lookup` | `get_file_owner_sid`（`GetNamedSecurityInfo`） | 与上者机理不同（安全描述符查询 vs 令牌组成员解析） |

若三者合计仍不足以解释 H3 份额，但「三个计时器都显示单次极短、调用次数极多」→ 结论应写成「H3 是**高频低价**，不是低频高价」，这个区分直接决定修复方向（降次数 vs 降单次成本）。
- **改动形态**：`extend`（不新增生产符号，只在既有函数体内加条件编译/env 门控的计时）
- **入参**
  - `CALLWARDEN_WSHANG_PROBE`（env，`0`/未设 = 关闭；`1` = 启用）。默认关闭。
  - 计时器身份：`probe_kind: &'static str` ∈ `{"conn_lock_wait", "fs_open", "owner_sid_probe", "other"}`
- **出参**
  - 进程退出前（或 libtest 结束时）把每类的 `{count, total_ns, max_ns}` 以单行 JSON 写到 `CALLWARDEN_WSHANG_PROBE_OUT` 指定文件；未设该 env 则写 stderr。
  - 累加器语义：per-thread `Cell<u64>`/thread-local 累加 → 线程结束时 `fetch_add` 进 `AtomicU64`。**热路径不得出现 `Mutex`、不得 `println!`、不得 `format!`。**
- **异常路径**
  1. `CALLWARDEN_WSHANG_PROBE=1` 但输出路径不可写 → 降级写 stderr，不得 `panic`（插桩绝不能改变被测行为）。
  2. 计时器嵌套（`get_or_init_resources` 内部调 `CasStore::open`）→ 只记**最外层**类目，避免同一耗时重复计入两个类目。**这是归因表份额合计能否 ≤100% 的前提。**
  3. 插桩被 `cfg!(test)` 边界挡住 → 必须确认 lib 测试编译单元里插桩代码可见（`workspace.rs` 生产代码本身在该编译单元内，无障碍）。
- **校验归属**
  - 归属「插桩正确性」由 executor 自检 + AC-0-5 实测；归属「插桩开销」由 AC-0-5 的 ≤10% 判据硬性校验，**不通过则 C1 视为未完成**。
  - 归属「归因份额」不由 C1 保证，由 C2 保证。
- **测试要点**
  - `AC-0-5`：同 16 测试子集，probe 关 vs 开，墙钟差 ≤10%。
  - 静态读：`grep` 确认插桩块内无 `Mutex` / `println!` / `format!`。
  - 默认路径：不设 env 跑任意一个测试，输出文件不存在、stderr 无插桩行。
- **排除**
  - 不改 `read_conn` 的返回语义（`:703–705` 的 `Primary` 回退必须原样保留）。
  - 不改 `init_conn` 的 PRAGMA（`:678–679`）。
  - 不改 `rust_ext/Cargo.toml`（U-04）。

---

## C2 —— 定量归因与缩放/反事实实验（step#0 产出）

- **锚点**：无源码符号；产出物 A12 `docs/evidence/wshang-step0-attribution.md`
- **入参**：C1 的 probe 输出 + 三次运行日志（baseline 模块级 / baseline 全量 / 反事实运行日志）
- **出参**（必须同时具备，缺一即 C2 未完成）

  > **C2 v2 重写说明（2026-11-29 23:20，executor 报 E7 后）**
  > v1 的「四类份额合计 ≥80%」在 H5 主因下**无法达成**：executor 的 probe_1 实测 `conn_lock_wait=0`、`owner_*=0`、`other=0`、`fs_open=1 次 88.2ms`（占 ~0.02%）。这不是插桩失败，是**三个原候选在实测中确实接近 0**。
  > → 判据改为 **H5 单点核算 + 三原候选「已排除」记录**，不再要求「合计 ≥80%」这种会被一个 99.97% 的项直接撑爆的口径。

  1. **H5 核算（主判据）**：给出 `夹具调用点数 × 2 × (主库字节数 + -wal 字节数) ÷ 实测吞吐` 的算式与结果，并与实测单测试墙钟比对，误差 **≤10%**。夹具调用点数**必须按 `ac-map.md` §0bis 的规范命令当场重测**（口径：真实调用点，排除定义行与注释行；本文档与 `scope-revision-e7.md` 里的 83 只作量级校验，不得直接采用——该数会随其他卡新增测试而变化）。
  2. **主因判定**：**H5「夹具构造期把真实 task DB（含 WAL）全量哈希两次」**，份额 **≥99%**。允许别名 **P1**（executor 的命名），二者等同。
  3. **三原候选的「已排除」记录（必须逐项写，不得省略）**：H1（workspace 侧文件 IO）/ H2（conn Mutex）/ H3（属主 SID 探测）各自的实测 `count` 与 `total_ns`。**即使为 0 也必须写出 0**——这是「四假设全否」的证据，是 `design-gate.md` **G13** 的实证材料，不能因为「不是主因」就省略。
  4. **反事实对照（替代原缩放实验）**：同一测试、唯一变量 `CW_DAEMON_TASK_DB`，给出**三档**目标文件的「字节数 → 墙钟」（executor 已测：193 B → 0.11s；126,443,520 B → 6.39s；1,712,381,952 B → 393.90s）。**这是判别 H5 的决定性实验**，且天然满足 AC-0-6（不依赖 ambient 库）。
  5. **IO 非瓶颈的定量排除**：给出纯读同一文件的吞吐（我方实测 1701 MB/s，1.01s 读完 1.595 GiB）vs 读+哈希（707 MB/s）。用于证明「不是磁盘慢」。
  6. **fresh baseline**：本 revision 上的模块级与全量各一条完整结果行，**须含 AC-0-3 第 4 要素（DB size 指纹）**，附宿主负载说明。
- **异常路径**
  1. H5 核算与实测误差 >10% → **C2 判未完成**。处置：排查是否还有第三个未识别因子（如 thrash 波动、并发争内存带宽），不得靠调宽误差口径凑过。
  2. 主因份额 <99% → **C2 判 FAIL**，回 planner 说明是否有未知因子。
  3. 反事实对照三档墙钟**不随文件字节数单调增长** → 说明 H5 不成立，须重开归因（届时 H1–H4 也全部已否，属重大转向，回 planner）。
  4. ~~缩放实验比值不稳定~~ **作废**（AC-0-4 已取消）。
  5. ~~反事实实验（Defender 排除项）~~ **降级为可选**：H5 已由 `CW_DAEMON_TASK_DB` 三档对照决定性证明，环境实验不再是必要路径。若仍做，**E11 还原义务照旧**（实验前后快照 + 恢复 + 复读确认）；不做则记 `N/A` 且不影响 C2 完成度。
- **校验归属**
  - 「H5 核算误差 ≤10%」「主因 ≥99%」是**可算术校验**的硬判据，由 tester 复核，不由 executor 自评。
  - 「三原候选已排除记录完整」由 reviewer 核（这是 G13 的实证材料，缺项会被判证据不足）。
- **测试要点**：证据文件的每个数值都能追到一份原始日志的某一行；无孤值。

---

## C3 —— 最小修复：D+（`workspace.rs` 构造函数 `#[cfg(test)]` 分支）（step#1，v2.5 定案）

> **v2.5 重写**：主因 H5 的决定性锚点在 `dispatch.rs`，但**卡 DB `step.target_file` 只含 `workspace.rs`**，且 daemon 的 `changes.file_path` 校验是 `==` 完全相等（`task_collab_lifecycle.rs:302-310`）。改卡路径（`reopen`/`split`/`step-resolve`/`contract-revise`）均已穷举，**都不能修改 `step.target_file`**（`scope-revision-e7.md` §2.1bis）。
> ⇒ **M1（`dispatch.rs`）本卡不可达，方案定为 D+（主理人 2026-11-30 裁决）。**

- **允许触及的锚点（唯一集合）**：`workspace.rs` 内 `impl WorkspaceDaemonState` 的
  - `new`（`base: DaemonState::default()` 那一行）
  - `with_data_root`（同上）
  - **新增** 私有辅助 `default_base_for_test_or_prod()`（`#[cfg(test)]` / `#[cfg(not(test))]` 双分支）
  - `mod tests` 内新增一个指纹契约测试（AC-1-7），以及必要时的既有夹具调整
- **禁止触及**：`dispatch.rs`（不可达，改动报不进 step#1）、`snapshot_state.rs`（不需要）、`Cargo.toml`（AC-1-4）、`:memory:` 回退语义、`init_conn` 的 PRAGMA、属主判定方向、任何断言放宽
- **入参**：C2 的主因结论（H5，probe 法 99.87%）+ `other` 类目读数（step#2 复测时应降到 ~0）
- **出参**：
  1. `new` / `with_data_root` 在 test 构建下**不再调用** `DaemonState::default()`
  2. 生产构建行为**逐字节等价**（由 AC-1-8 机器验证）
  3. `snapshot_state.rs:9402` 路径**自动被覆盖**（同一 test 构建）—— 这是 D+ 必须改构造函数而非夹具的原因
- **语义保持的边界（必须守住）**
  - `#[cfg(not(test))]` 分支必须**原样** `DaemonState::default()`，不得加任何额外逻辑
  - 占位字段清单必须与 `DaemonState` 当前定义**逐字段对齐**；将来加字段时该函数会编译失败 → **这是期望行为**（编译期提醒同步），须在 fix-note 写明
  - `authority_id` 占位用 **`"test-authority"`（非空）**：`task_loop/preflight.rs:183`、`promotion.rs:375` 有 `authority_id.is_empty()` 的 fail-closed 检查；若给空串可能改变测试路径
  - `task_db_fingerprint` 占位用 `String::new()`（与 `dispatch.rs:4019`、`http_server.rs:6247/7141` 既有先例一致；无消费方断言其非空）
- **异常路径**
  1. 改动落到断言/测试语义 → 禁止（AC-G1 否决面）
  2. 需要改 `dispatch.rs` 才能达标 → **停步回 planner**（不可达，不是越界；是结构性阻塞）
  3. 修复后墙钟下降但 `grep -c "over 60 seconds"` 不为 0 → C3 **部分完成**，须定位残留长尾（可能是别的测试，也可能是 `snapshot_state` 路径未被 cfg 覆盖 → 回查）
  4. 需要新增依赖 → 停步回 planner
  5. **AC-1-7 的测试在并行套件内偶发拿到空指纹** → 这是 `config.rs` 的 `IsolatedDaemonEnv` 连 `HOME`/`USERPROFILE` 一起 remove 造成的跨模块竞态（我实测确认），**按 `ac-map.md` §0septies 的 grace-skip 处理，不得硬断言**；严格断言只在串行命令里执行
- **校验归属**：
  - 「语义保持」← reviewer 判（重点看 `cfg(not(test))` 分支是否原样）
  - 「cfg 隔离」← AC-1-8 的产物 grep（**机器可判，不靠人眼**）
  - 「防 MASKING」← AC-1-7 的串行命令输出
  - 「长尾消掉」← AC-2-1，不由 executor 声明
- **测试要点**：AC-1-1 / 1-2 / 1-3 / **1-7** / **1-8** / **1-9** + AC-G1 / G2 / G3 / G4。**AC-1-5 与 AC-1-6 均判 N/A**（`dispatch.rs` 不可达；本卡不引入缓存），要求已移交 O-06。

---

## C4 —— 护栏回归（step#2 前半）

- **锚点**：A2 `read_conn` 的 `Primary` 回退、A8/A9 属主判定、A1 结构体不变式
- **入参**：C3 的改动 + 冻结的护栏测试清单
- **出参**：一份「护栏测试 → passed/failed」对照表
- **固定护栏清单**（不可增删；增删须 planner 修订）
  | 护栏 | 对应不变量 | 为什么它不能破 |
  |---|---|---|
  | `test_restore_rejects_in_memory_db` | restore 必须拒绝内存库 | 若 `:memory:` 判定被改，这条直接变红或变空 |
  | `test_registry_open_in_memory_initializes_schema` | 内存库 schema 初始化 | 若 `open_in_memory` 被改 |
  | `test_registry_open_in_memory_writes_schema_version` | schema_version 落库 | 同上 |
  | `test_session_view_recovered_from_log_after_restart` | 文件型 DB 的持久化语义（`:7932–7934` 注释明确要求） | 若为了「快」把该测试改成内存库，覆盖就消失了 |
  | `test_workspaces_share_global_cas_but_keep_local_cas_separate` | global CAS 与 local CAS 的隔离 | 若改 `get_or_init_resources` 的 store 打开方式，这是第一道红线 |
  | 属主相关全部测试（`ownership_allows` / `TestOwnershipProbe` 消费方） | admin 判定方向不得翻转 | H3 加缓存最易在此破面 |
- **异常路径**
  1. 护栏测试**本身**需要改才能过 → 判 FAIL，回 planner 修订合同，executor 不得自行改护栏。
  2. 护栏测试在 baseline 上本来就是红的 → 用 AC-0-3 的 baseline 结果行证明它此前是绿的；若此前已红，登记为既存缺陷，不归本卡。
- **校验归属**：executor 出对照表，tester 复核，reviewer 判「护栏选择是否充分」。
- **测试要点**：`--exact` 定向跑 + 全量结果行双向印证（定向绿但全量红也算 FAIL）。

---

## C5 —— 模块级验收（step#2 后半）

- **锚点**：无源码；产出 `docs/evidence/wshang-step2-module-acceptance.md`
- **入参**：`cargo test --lib daemon::workspace -- --test-threads=16` 的原始日志 + AC-0-3 的模块级 fresh baseline
- **出参**：AC-2-1 / AC-2-2 / AC-2-3 三项判定 + 原始结果行原文
- **异常路径**
  1. 墙钟降幅好看（如 ≥2.5×）但 `over 60 seconds` 计数 >0 → AC-2-1 FAIL（长尾未消），不得用 AC-2-2 通过来抵消。
  2. `over 60 seconds` 计数 ==0 但 `passed` 数远小于预期 → 说明测试被静默过滤，AC-2-3 FAIL（E8 假绿）。
  3. baseline 被宿主噪声污染（baseline 异常慢）→ 会使降幅虚高。**防范**：baseline 与验收两次运行的宿主负载说明必须都在证据里，且 baseline 结果行须与定位卡的数量级（3117s）同阶，否则重测 baseline。
- **校验归属**：tester 按六条件判据执行；executor 只提供日志，**不得自判 PASS**。
- **测试要点**：结果行原文必须整行摘录（不是转述），因为 AC 判据是算术闭合。

---

## C6 —— 全量验收 + 下游解锁证据（step#3）

- **锚点**：无源码；产出 `docs/evidence/wshang-step3-full-suite-acceptance.md` + 原始日志
- **入参**：`cargo test --lib`（默认并行）原始日志 + AC-0-3 的全量 fresh baseline
- **出参**：AC-3-1 / AC-3-2 / AC-3-3 / AC-3-4 / AC-3-5 五项判定；其中 AC-3-5 必须给出可直接被 T6-02 复验卡引用的三要素（日志绝对路径 / 结果行原文 / 收集数与 passed 数）
- **异常路径**
  1. 跑完但 `filtered out != 0` → AC-3-1 FAIL（有人加了 skip 或 filter）。
  2. 进程被超时 kill → 证据标「不完整」，**不得**用作 AC 判据；重跑（E6）。
  3. 全量通过但模块级不通过（或反之）→ 两项独立判定，不得互相替代。
  4. 墙钟达标但 146 → 仍存在若干 >60s → 记录残余清单与归属，AC-3-3 判「部分达成」，由 planner 决定是否另立尾项卡。
- **校验归属**：tester 执行判定；**本卡不对泄漏下任何结论**（红线 R3）。
- **测试要点**：AC-3-5 的三要素是本卡对下游的唯一交付物，务必自包含、无悬空引用。

---

## 契约 ↔ Step 对照（速查；映射表在 `task-map.md`）

| step | action | 契约 |
|---|---|---|
| #0 | audit | C1 + C2 |
| #1 | fix | C3 |
| #2 | test | C4 + C5 |
| #3 | test | C6 |
