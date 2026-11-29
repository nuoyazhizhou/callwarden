# 设计门禁四件套 —— daemon-workspace-test-hang

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R3（设计门禁）
- **生成时间**: 2026-11-29 21:25 +0800
- **依据 HEAD**: `e0c1ff3`（复核：`git log --oneline -5` 实读，见 §4）
- **追溯唯一落点**: [`task-map.md`](./task-map.md)

---

## 1. 方案对比（≥2，含优缺点与失效模式）

### 方案 N1 —— 插桩优先（先定因，后按数据最小修复）✅ **采纳**

- **做法**：先在 `WorkspaceRegistry::read_conn`（conn Mutex 等待）、`init_conn`/`open`/`get_or_init_resources`（文件系统 IO）、`check_path_owner`→`probe_admin_membership`/`get_file_owner_sid`（属主 SID 探测）三个锚点加**默认关闭的计时插桩**，配合缩放实验与反事实实验，产出定量归因；再按份额 ≥60% 的主因做**单点最小改动**。
- **优点**：
  - 结论可证伪。AC-0-4 的 `R` 比值与三模型判定规则**预先冻结**，不允许事后拟合。
  - 改动面最小。只动主因那一个锚点，不顺手重构，review 面可控。
  - 与定位卡的要求一致（原文「三者需代码级插桩区分」），保持证据链连续。
  - 若主因是环境侧（Defender），插桩会直接把它暴露为「IO 等待高、CPU 低」，避免在代码里空转改锁。
- **缺点 / 失效模式**：
  - 观察者效应：插桩本身可能引入串行化（如全局计数器用 `Mutex`）。**缓解**：累加器必须是 per-thread thread-local + `AtomicU64`，热路径无锁；AC-0-5 用「开/关插桩墙钟差 ≤10%」实测验证，超标即判插桩设计失败并重做。
  - 耗时：定因阶段要跑多轮长测。**缓解**：AC-0-4 用 16 测试子集（约 5–10 分钟/轮），不用全量。

### 方案 N2 —— 直接改锁结构（`std::sync::Mutex` → `parking_lot::Mutex` / `RwLock` / 缩小临界区）❌ **否决**

- **做法**：不做测量，直接把 `WorkspaceRegistry` 的连接锁换掉或缩小临界区。
- **否决理由（三条，逐条有证据）**：
  1. **与既有证据冲突**：`D2 读写分离`（`3f56282`，2026-11-26）已经做过一轮「消除写连接 Mutex 排队」的同类改动，而 hang 在她之后三天（2026-11-29）依然复现（`symbol-anchor.md` §2.2）。**同一个方向再改一次，没有理由相信会不同。**
  2. **会毁掉归因能力**：改完若墙钟下降，无法区分是锁结构改善、还是别的副作用；若墙钟不降，也不知道该往哪走。本卡的核心价值是「第一次拿到定量归因」，N2 直接放弃这个产出。
  3. **正确性风险不对称**：`rusqlite::Connection` 非 `Sync`，`read_conn` 的 `Primary` 回退分支（`:702–705`）对 `:memory:` 是**故意的语义保持**（注释写明「回退保持既有测试语义」）。盲改锁类型/临界区会直接打到 `test_restore_rejects_in_memory_db` 这类护栏测试。
- **失效模式**：改完在 16 线程满压时墙钟下降 30%，看起来「有效」，实际主因是 SID 探测或 IO，下一轮换个机器或换个并发度又复发。

### 方案 N3 —— 测试改用内存 DB / `file::memory:?cache=shared` ❌ **否决**

- **做法**：把所有 workspace 测试的 registry 从文件型换内存型，绕开文件 IO。
- **否决理由**：
  1. **直接与既有验收语义冲突**：仓里明确存在**必须**用文件型 DB 的测试——`test_restore_rejects_in_memory_db`（字面就是「restore 拒绝内存库」）、`test_session_view_recovered_from_log_after_restart`（注释写明「registry 用文件型 DB：进程内 registry 不持久，真实重启后 registry.db 仍在」，`:7932–7934`）。换成内存库等于删掉这些测试要覆盖的分支。
  2. `file::memory:?cache=shared` 让**所有连接共享同一内存库**，是比现状更严重的跨测试共享——正好是本卡要消除的东西的反面。
  3. 掩盖而非修复：如果主因是 AV 扫描临时文件，换内存库只是把这个测试套件从生产语义里剥离出去，生产路径（daemon 真的开文件 DB）的 hang 风险一点没变。

### 方案 N4 —— 环境规避（Defender 排除项 / RAM disk / 全局提 `RUST_TEST_THREADS`）❌ **否决（作为修复）**，✅ **保留（作为定因手段）**

- **否决为「修复」的理由**：
  1. 环境改动**不是仓库可复现的证据**。CI runner、其他人的开发机、干净容器都不会有这条排除项，AC 无法在 CI 上复现，等于「在我机器上好了」。
  2. 提 `RUST_TEST_THREADS` 是把信号抹掉：并行度越高争用放大越严重（事实 F3），提线程数只会更慢或更不可预测。
- **但作为定因手段必须保留**：`把临时目录放到不被实时扫描的位置` 是判定 H1 的**反事实实验**——若墙钟塌掉 ≥50%，H1 确认；若不变，H1 排除。这条已写进 `contracts.md` C2 的 step#0 实验里，**只用于测，不用于修**。

### 方案 N5 —— 屏蔽慢测试（`#[ignore]` / `--skip` / 拆 test binary）❌ **否决**

- **否决理由**：直接违反 AC-1-2（不减小覆盖面）。而且会重演 T6-02 的悲剧：**测试没跑 ≠ 问题不存在**。本卡存在的全部理由就是「让测试真的跑完」。

### 方案 N6 —— 本卡只做定因，修复另立第二张卡 ⚠️ **降级为备选（未采纳）**

- **优点**：修复合同不必在「主因未知」时瞎写，每张卡只有一个目标。
- **不采纳理由**：
  1. 定位卡已经明确「修复单另立」，而这张「另立的修复单」至今不存在。若再拆成「定因单 + 修复单」，等于把缺口往后推一格，**这正是本轮要关闭的欠账**。
  2. 定因与修复共用同一批长测（52 分钟级），拆卡会让每张卡各自重跑一遍 baseline，成本翻倍。
- **保留条件**：若 AC-0-2 判 FAIL（最大项份额 <60%，主因分散），**自动切换到 N6** —— 届时 step#1 不得开工，回 planner 拆卡。这个切换点写在 `ac-map.md` §2 AC-0-2 的判据里，已冻结。

---

## 2. 异常场景矩阵（8 类）

| # | 场景 | 触发条件 | 检出方式 | 处置 | 归属 |
|---|---|---|---|---|---|
| **E1** | **观察者效应**：插桩本身把测试串行化 | 累加器误用全局 `Mutex`；或插桩打印到 stdout（libtest stdout 是全局锁） | AC-0-5：开/关插桩同一 16 测试子集墙钟差 >10% | 判插桩设计失败，改为 thread-local + `AtomicU64`，禁止热路径 println；重跑 AC-0-5 | executor |
| **E2** | **环境依赖不可复现**：主因是 Defender/AV 实时扫描 | 反事实实验（临时目录移出扫描范围）墙钟塌 ≥50% | AC-0-2 指认 H1 且反事实成立 | 修复**不得**依赖环境排除项（N4 已否决）。转向「减少每测试的文件创建/打开次数」（仍是 `workspace.rs` 内改动）。若无法在 `workspace.rs` 内降下来，**停步回 planner** | executor → planner |
| **E3** | **平台漂移**：修复只在 Windows 有效，或在 Linux 回归 | `check_path_owner` 的 `#[cfg(unix)]` 分支无 SID 探测（`:1452–1469`）；若为 H3 加缓存，Windows 专属 | reviewer 读 diff 的 `cfg` 边界；Linux CI（非本卡 AC 范围） | 修复必须 `cfg` 分治：Windows 专属优化放 `#[cfg(not(unix))]` 或 `#[cfg(windows)]` 内，unix 行为逐字节不变。residual risk 记入 reviewer 意见 | executor / reviewer |
| **E4** | **测试集漂移**：其他卡在建单与执行之间新增/删除测试 | 并行卡（如 last-gasp）持续提交 | `git status` + `git log` 显示非本卡改动进 baseline；模块级 passed 数 ≠ 冻结时的 185 | AC 已用「passed ≥ 185」而非「== 185」容纳增量（`ac-map.md` AC-1-2）。若**减少**则判 FAIL。执行前必须 pin 具体 commit 并写进证据 | executor |
| **E5** | **并发卡文件争用**：与本卡同 worktree 的 last-gasp 在途改动混入 commit | 当前 `git log` 显示 `e0c1ff3`/`86c8d66`/`8bf91ca` 是 last-gasp 卡提交 | `git status --short` 在 baseline 与验收两处快照比对 | executor 必须：① pin baseline commit；② 用独立 worktree 或树外 `CARGO_TARGET_DIR`；③ `git add` 只精确加白名单文件，**禁 `git add .` / `-A` / `stash`**；④ 不碰 last-gasp 的在途文件 | executor |
| **E6** | **长测超时中断**：单次运行 >45 分钟被工具/会话超时打断 | 全量 44.8 分钟 baseline 已接近边界；修复未生效时更久 | 运行中无结果行；进程被 kill | 后台运行 + 原始日志实时落盘；**每 15 分钟报告检查点**；中断时保留已跑部分并标注「不完整证据，不得用作 AC 判据」；恢复后重跑 | executor |
| **E7** | **修复越界 / 主因指向白名单外文件** | AC-0-2 指认的主因锚点在 `workspace.rs` 之外（如 `peercred.rs::get_current_user_sid`、`replicator.rs::SessionStore::init_conn`、`cas.rs::CasStore::init_conn`） | AC-1-1 的锚点集合比对 | **停步回 planner 修订 scope**，不得自行扩 target_file 白名单（沿用 T6-02 卡的 scope 纪律）。保留已产出的归因证据与旧合同 | executor → planner |
| **E8** | **假绿 / 计数不闭合**：进程 exit 0 但测试没跑完（T6-02 的原始病灶） | 结果行缺 `0 filtered out`；`passed + ignored < collected`；或用 `--skip` 让慢测试静默消失 | AC-2-3 / AC-3-1 / AC-3-2 的算术闭合校验 | 一律判 FAIL，不论墙钟多好看。**墙钟改善 + 计数不闭合 = 最危险的假绿**，必须单独记录该组合 | tester / reviewer |
| **E9**（补充） | **护栏测试被顺手改绿**：为了让 AC-2-2 达标而放宽 `:memory:` 或属主断言 | diff 中出现对断言、`#[ignore]`、测试数量的修改 | AC-1-2 + AC-G1 + AC-G2 三项交叉；reviewer 逐行看 `#[cfg(test)]` 区块 diff | 判 FAIL 并退回。护栏测试的改动只能由 planner 显式修订合同后执行 | reviewer |

> 说明：E1–E8 为要求的 8 类。E9–E13 为本仓/本卡实际踩出或差点踩出的形态，故额外列出：
> **E9** 把用例改绿（流程域判定为 MASKING，见 `workspace.rs:4748–4750` 注释）；**E10** 证据路径推断错误（建设阶段已实际发生一次，见 §3.1a）；**E11** 定因实验环境未还原；**E12** 跨运行口径混用（U-06 形态，两份日志都真但收集数不同）；**E7** 已在本次实际触发（主因越出白名单，已出 scope 修订）；**E13** 修错了前提（定性错误 → 全部假设方向错，本次四个假设全否）。

---

## 2bis. 门禁教训 G13（本卡最重要的一条，建议上升为流程规则）

**「MECE 穷举 4 个假设」不等于「真相在 4 个里面」。**

本卡实际轨迹：
- R0–R3 围绕「**等待**」设计 H1（IO/AV）、H2（conn Mutex）、H3（Win32 SID 探测）、H4（跨文件串行点）；
- **H1/H2/H3/H4 全部被否**；
- 真相在**第 5 个位置**（H5 夹具全量哈希），而且 **`dispatch.rs:4020-4025` 早就有一段注释写明过这个坑**——只是没人把注释和现象连起来。

**两条可执行规则**：

1. **定因阶段必须先做一次仓内全文检索**：用现象关键词（「慢」「hang」「全量哈希」「thrash」「超时」「over 60」）扫 `src/**` 的注释与 doc，再列假设。仓内注释是**最便宜的证据源**——本次它直接给出了答案，成本约 1 条 `grep`。
2. **假设集必须包含「环境放大因子」这一维**：本次真相 = 设计缺陷（O(DB size) 进测试热路径）× 构建剖面（debug sha2 比优化实现慢 **81×**）。**只查代码不查构建剖面/环境放大，就会把 CPU 密集误判成 IO 慢。**

**第三条（我自己的教训，同样重要）**：
3. **先验「排除」某模型，可能把正确答案排掉**。我在 AC-v1 里用事实 F3 的**错解释**预先排除了「每测试固定开销」模型——而 H5 恰恰就是那个形态。**如果当时真做了 AC-0-4 的缩放实验，`R≈16` 会直接指向正确答案；是我用推理把它排除了。**

### G13 续：主理人补的两条（v2.2 加入，比上面三条更可操作）

**主理人补的（第 4 条）**：
> **AC 阈值必须在写进 AC 之前先算天花板，而不是写完再回头改。**
> 若在定 AC-v2 时先问「修复后理论最快能到多少」，3581× 当场就露馅——因为**套件里还有 100+ 个不付哈希钱的测试要跑，它们的时间不会因修复消失**。

**我按他这条继续追问后得到的（第 5 条，本次 AC 第三次修正的直接教训）**：
> **算天花板之前，先确认「你拿来算的那个测量值本身是否稳定」。**
>
> 我算天花板用的是 393.90s，但**它是个档位相关的数**（同库同测试实测 120.79–403.21s，跨度 3.3 倍）。所以算出的 3.0× 是**「慢档专属天花板」**，而验收可能在任何档位发生 → 快档下真实天花板只有 1.26×。
>
> **三步顺序不可跳**：①确认测量稳定（档位/介质/负载）→ ②算天花板 → ③定阈值。
> 我跳了第 ① 步，所以 ACL 连改三版（50× → 2.5× → 降为参考）。

**通则（G14，主理人提，我核实过）**：
> **算并行天花板时，分母用物理核，不用线程数。** 本机 16 物理 / 22 逻辑。模块级 `--test-threads=16` 恰好等于物理核（假设成立）；全量默认 22 线程**超订到 16 物理核**，此时 `wall × threads` 会**高估**可用 CPU 总量。

**第 6 条（主理人补，本轮最具普适性）**：
> **排除性结论（「这不是 X」）比肯定性结论更需要证据**，因为排除会**关掉一整条调查路径**。若两个独立方都主张排除同一假设，该假设应被**优先重测**而非加倍确信。

本卡的实证：主理人的派工说明与我的 AC-v1 都写「全量吞吐高 14 倍 → 排除每测试固定开销模型」。**两个独立角色、同一错误推理**，而真相（H5）恰恰就是那个模型。→ 数据本身有诱导性，独立重复不构成证据。

**第 7 条（本卡新增，源于 AC 连改四版）**：
> **验收判据不得依赖「会随环境变化的测量值」作为硬阈值。** 本卡 AC 从 ≥50× → ≥2.5× → 降为参考，根因是拿「档位相关的实测值（393.90s）」当常量算阈值。
> 正确形态：**判决用档位无关的离散量**（如「60s watchdog 点名数 == 0」），连续量（墙钟降幅）只作参考并要求同档标尺。**离散量不会因为机器变快而失效。** → 冻结实验规则的价值在于**让数据说话**，不能用推理替代实验后就把实验取消。

**第 8 条（主理人补，本卡实证最惨痛的一条）**：
> **把「取消某个实验」当成结论之前，先确认该实验要验证的假设是否已被独立证据排除。**
>
> 本卡实证：AC-0-4（缩放实验）被 v2.2/v2.3 **两版取消**，理由是「根因是固定成本，与并发模型无关，实验只确认已知」。但 executor **实跑后 `R=5.12` 与 `R≈n(2.78)` 恰恰是 H5 的最强证据** —— 而且它是**唯一能证伪「每测试固定开销」模型**的路径。
> **取消实验的成本不是 0：它消灭了唯一能证伪模型的路径。** 与第 6 条（排除性结论需更强证据）叠加后，本卡共犯了两次同类错误。

**第 9 条（本卡 executor 自检发现，我建议升为通则）**：
> **插桩自检必须包含「每个类目都有非零读数」的断言，不能只看主因结论对不对。**
>
> 本卡实证：`Timer::drop` 只在 `armed` 分支递减 `DEPTH`，但构造时**无条件递增** → 内层计时器永久泄漏深度 → 同线程后续计时器全被抑制（实测：`with_data_root` 进入时 `depth_before=1`、`other` 恒为 0）。另有「后台 500ms 落盘 vs 记录发生在结束前数十毫秒」→ 读到 `count=0`。
> **危险在于：归因表会呈现「除第一个类目外全 0」的假象，而主因结论（H5）仍然正确** —— 「数据假象 + 结论碰巧对」不会被结论验证发现，只能靠**逐类目非零断言**发现。executor 没选「反正结论对就不修」，这个判断是对的。
| **E10** | **证据引用路径推断错误**：按目录惯例（`evidence/<id>/` 或 `.design/<feature>/`）推断证据存在性，得出「原件不存在」的错误结论 | 本仓证据目录**两套并存**：`evidence/<task_id>/` 与 `docs/evidence/<feature>/`；同一 feature 在 `.design/` 与 `docs/evidence/` 下常有同名目录 | **建设阶段即发生一次**：本卡 U-05 一度被判「引用不自洽」，实际原件在 `docs/evidence/t6-02-card-fix/`（我已查的两个目录都不是） | **硬规则：引用外部证据前，必须按「来源卡里出现过的文件路径字符串」实查存在性，不得按目录惯例推断**；`ls` 命中后再 `grep` 复算数值，不得采信转述。发现推断错误时，把原件路径 + 复算命令写进证据，而非只改结论 | planner / reviewer |
| **E11** | **定因实验的环境设置未还原**：反事实实验（临时目录移出 Defender 实时扫描）为做出结论而改了系统安全配置，实验后忘记/未证实还原 | 该实验属「只测不修」（N4 已否决环境改动为修复手段），但实验本身需临时改设置 | 实验前后的设置状态快照对比（如 `Get-MpPreference` 的 `ExclusionPath` 原值 vs 现值） | 实验前存原值快照 → 实验后立即恢复 → **复读确认已恢复**，三步都进证据。未留还原证据 → C2 判未完成（`contracts.md` C2 异常路径 3a）。**不得为做实验而永久放宽系统安全配置** | executor / reviewer |
| **E12** | **口径混用（跨运行测试集合差异）**：同一套件的两次运行因 `--skip`/filter 参数不同而收集数不同，**两份日志都是真的**，但拿错作分母 | 本仓已有实例：T6-02 是 `cargo test --lib -- --skip snapshot_state`（`running 2188 tests`），本卡全量是 `cargo test --lib`（`running 2253 tests`），**差 65 个 snapshot_state 测试**。两份日志都真实、都无篡改 | **任何跨运行的计数比较，必须同时确认两个字段一致**：①`running N tests`（收集数）②末尾 `filtered out` 数。**只看 `passed` 数会漏**——因为 `passed` 在两次运行里都可能"看起来正常" | 比对前先并列写出两次运行的完整结果行；收集数不等即判「不可比」，不得用于计算降幅或闭合校验。本形态**无任何证据是伪造的**，故不能靠"查日志有没有问题"发现，只能靠"先核可比性"预防 | tester / reviewer |
| **E7「已触发」实例** | **主因锚点在白名单外** | step#0 归因指认 **H5 = 夹具构造期对 task DB 全量 SHA-256**，锚点在 `dispatch.rs`（`task_db_fingerprint_from_env` / `authority_id_from_env` / `Default`），**不在原白名单**（原白名单只有 `workspace.rs`） | AC-0-2 的锚点集合比对 | **已按纪律停住 step#1**：未自行扩 target_file。<br>处置：planner 出 scope 修订（[`scope-revision-e7.md`](./scope-revision-e7.md)），白名单扩为 `workspace.rs + dispatch.rs`（+可选 `snapshot_state.rs`），AC 重写为 **AC-v2**，保留旧合同与全部已产出证据 | planner（已完成） |
| **E13**（v2 新增） | **修错了前提**：问题定性错误，导致全部假设围绕错方向设计 | 本卡实际发生：`requirements-brief.md` v1 写「非 CPU、非内存」，实测是 **CPU 100% 满转**。因该错前提，H1–H4 全部按「等待」设计，**四个全被否**，真相在第 5 位 | 定因阶段是否有 CPU 样本？（本卡 step#0 只采了 memsample，**没采 CPU**） | **定因阶段必须同时采 CPU 与内存两类样本**，缺 CPU 样本不得下「非 CPU」结论。前提被推翻时，须在 `requirements-brief.md` 显式更正并注明理由（已做，见其 §1 更正块） | planner / executor |

---

## 3. 未决项三态

### 3.1 `confirmed`（已定，可直接执行）

| 编号 | 内容 | 依据 |
|---|---|---|
| C-01 | 模块级 185 passed / 0 failed / 2068 filtered / 3117.12s | 原始日志结果行实读 |
| C-02 | 全量 2252 passed / 0 failed / 1 ignored / 0 filtered / 2690.79s | 原始日志结果行实读 |
| C-03 | 模块级 94 条 ≥60s（88 `tests` + 6 `migrate_handler_tests`） | `grep -c` + 分布统计实跑 |
| C-04 | 全量 146 条 ≥60s | `grep -c` 实跑 |
| C-05 | 崩溃成分已闭合（0 failed，`CARGO_EXIT=0`） | 两份结果行 + 日志尾 |
| C-06 | `D2 读写分离` 于 `3f56282`（2026-11-26 07:35）落地，早于 hang 复现（2026-11-29 13:06）三天 | `git log -S` + `git merge-base --is-ancestor` |
| C-07 | `:memory:` DB 的读路径回退主写连接（`read_conn` `:703–705` 返回 `Primary`） | `Read` 实读 |
| C-08 | `workspace.rs` 内无 `static` / `OnceLock` / `lazy_static` / `thread_local` | `grep` 空输出 |
| C-09 | 测试 data_root 隔离（`make_state_with_data_root(tmp.path())`，`tmp` 为每测试独立 tempdir，56 处） | `Read` + `grep` |
| C-10 | 属主探测链路：`validate_owned_path`/`_any` → `check_path_owner` → `probe_admin_membership`(1487) + `get_file_owner_sid`(1503) | `get_callers` 实测，四处调用行全部吻合 |
| C-11 | `mod tests` 内夹具符号（`make_state` / `probe_test_path_ownership`）不在代码图 | `search_symbols` 空返回 |
| C-12 | 代码图存在陈旧同名行（`c:/git_work/...` 前缀族），行号不可信 | `init_conn` / `get_or_init_resources` 两处双记录 + 文件实读比对 |
| **C-13** | **T6-02 的 `1863 / 2188 / 324 / 47` 四数是可复现的实测值，且该轮运行被超时 kill、从未产出结果行** | 原件 `docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt`（215,566 B，mtime 2026-11-29 11:45）+ `step2-summary.json`。本轮实跑六条命令见 §3.1a，四数全部一次复现；`grep -c "^test result:" → 0`（无结果行）；`step2-summary.json` 记 `killed: true` / `returncode: 1` / `kill_reason: "test 阶段墙钟 901.3s > 900.0s 上限"` / `test_duration_s: 905.187` |

### 3.2 `assumption`（假设，需实测确认才转 confirmed）

| 编号 | 假设 | 若被推翻的后果 | 验证办法 | 阻塞 |
|---|---|---|---|---|
| U-01 | ~~F3 的争用放大解释~~ **→ `refuted`（v2）**。正确解释：同一笔固定成本（83 夹具 × 375s ≈ 31,500 线程秒）主导了两次运行，故测试数多 12 倍而墙钟只差 14% | — | 已由 H5 的核算替代（`scope-revision-e7.md` §1.5） | **已不阻塞** |
| U-02 | ~~主因落在 `workspace.rs` 内（三候选锚点覆盖）~~ **→ `refuted`（v2）**：主因在 `dispatch.rs` | 已实际发生 → 触发 **E7**，已出 scope 修订（`scope-revision-e7.md`） | step#0 归因表 | **已解除（scope 已扩为 workspace.rs + dispatch.rs）** |
| U-03 | ~~无跨文件全局串行点~~ **→ `refuted`（v2）**：真正的问题是跨文件的**每次调用都重算**（`default()` → 2 次全量哈希），不是串行点 | 已解除；不涉及锁 | `grep` 已做（C-08）+ H5 核算 | **已解除** |
| U-04 | 插桩无需改 `rust_ext/Cargo.toml`（用 env 开关 + `AtomicU64` 实现） | 需扩白名单，停步回 planner | step#0 开工时确认 | 阻塞 step#0 |
| U-05 | ~~T6-02 全量只跑了 1863/2188、324 未执行、47 个挂起测试被 kill（来自派工说明）~~ | **已结清，转 C-13（`confirmed`）** | 见 §3.1a 的六条命令与原件路径 | ~~不阻塞本卡~~ **已不阻塞** |
| U-06 | T6-02 那轮用的是 `cargo test --lib -- --skip snapshot_state`（收集 2188），与本卡全量（`0 filtered out`，收集 2253）**差 65 个 snapshot_state 测试** | 无（仅口径澄清） | 已在 C-13 记录命令原文；AC-3-2 的 2253 基线**不得**用 2188 顶替 | 不阻塞 |

#### 3.1a U-05 结清过程（路径纠错留痕）

team-lead 指出我的查找路径漏了一个目录，本轮**自行实跑复现，非采信转述**：

```
F=docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt
grep -c  '^running 2188 tests'                     $F  -> 1      # 收集数 2188
grep -cE '\.\.\. ok$'                              $F  -> 1863
grep -cE '\.\.\. FAILED$'                          $F  -> 0
grep -cE '\.\.\. ignored$'                         $F  -> 1
grep -c  'has been running for over 60 seconds'    $F  -> 47
2188 - 1863 - 0 - 1                                -> 324     # 未执行
grep -c  '^test result:'                           $F  -> 0       # 从未产出结果行
```

补充铁证（比计数更强）：`docs/evidence/t6-02-card-fix/step2-summary.json` 原文含
`"cmd": "cargo test --lib -- --skip snapshot_state"`、
`"killed": true`、`"returncode": 1`、
`"kill_reason": "test 阶段墙钟 901.3s > 900.0s 上限"`、`"test_duration_s": 905.187`。

→ **「T6-02 未跑完」从「派工转述」升级为「原件可复现的 confirmed 事实」**。AC-3-2 的计数闭合判据因此有了明确基线对象。

**我的错误定性**：我按「目录名像证据的地方」去找（查了 `evidence/<task_id>/`、`.design/t6-02-card-fix/`），漏了 `docs/evidence/t6-02-card-fix/`。本仓证据目录**两套并存**（`evidence/<task_id>/` 与 `docs/evidence/<feature>/`），且同一 feature 在 `.design/` 与 `docs/evidence/` 下都有同名目录。→ 已立为异常矩阵 **E10**，并写成硬规则：**引用外部证据必须先按卡里出现过的文件路径实查，不得按目录惯例推断存在性**。

**顺带确认「不重复劳动」**：T6-02 的 `step1-candidate-ranking.md` 三个候选（`summary_read_file_normalized` / `fs_handlers` 读线程 / `job_runner` 全局 map）**全部是内存（RSS 增长）假设**，与本卡 H1/H2/H3（延迟/串行假设）**零重叠**，不构成重复建单。
（该文件另记了两条独立缺陷线索：`job_runner` 的 `jobs` map 对长跑 daemon 无界增长、`query_compat_handlers.rs:7228` 的 `fs::read` 在超大文件下可吃 3~4× 文件大小 —— 均属 T6 范围，**不在本卡白名单**，此处只记录不认领。）

### 3.3 `open`（未解，阻塞具体步骤）

| 编号 | 未决内容 | 阻塞哪一步 | 谁解 |
|---|---|---|---|
| O-01 | ~~H1/H2/H3/H4 何者为主因~~ **→ `confirmed`：H5「夹具构造期全量 DB 哈希」**，份额 ≥99% | 已解除 | step#0 归因（H5 核算）+ 我方独立复核 | planner 已认定 |
| O-02 | ~~94 个慢测试中走 `:memory:` 回退 vs 文件型 DB 的条数~~ **作废**：与主轴无关（H2 已非主因，且该条数不影响哈希成本） | 已解除 | — | 作废 |
| O-03 | 本机 `CheckTokenMembership` / `GetNamedSecurityInfo` 单次耗时量级 | **降级：不阻塞**（H3 非主因）。M1/M2 落地后若仍有残余长尾再评估 | step#2 后残余分析 | executor（可选） |
| O-04 | 修复后墙钟量级 | **已结清（AC-v2.1）**：单测试 393.90s → 0.11s（env 逃逸实测）；套件级阈值定为 **≥2.5× / ≥2×**（天花板 ≈2.9× / ≈2.2×，推导见 `ac-map.md` §1.1bis）。原「10×/50×」已作废 | 已不影响卡片 | — |
| O-05 | Linux CI 上是否存在同类 hang | 不在本卡 AC 范围。**v2 判断：存在**（`task_db_fingerprint_from_env` 无 `cfg` 分支，DB 哈希跨平台） | residual risk | reviewer 意见（不阻塞） |
| **O-06**（v2 新增，**根因已于 v2.3 查明**） | **生产 daemon 启动仍付 O(DB size) 哈希**：1.6 GiB 库 ≈ **187s CPU**（M1 只把 2 次降到 1 次）。**真正根因不是「实现跑偏」**：契约 `:357` 写 O(1)（`realpath + size`），实现 `:3093-3148` 是 O(size)（有 `:3113-3115` 注释说明为何必须），而**那个保护的消费方 `verify_authority` 从未实现** ⇒ **为一个不存在的保护付全额启动成本**。详见 [`scope-revision-e7.md`](./scope-revision-e7.md) **§8bis**（含甲/乙/丙/丁 四方案对比） | **不阻塞本卡**，但**必须立独立卡** | 方案选择是语义决策（改 `authority_id` 碰撞面），**须主理人 + reviewer 裁决**；planner 倾向**乙**（退回 O(1)）但要求同时改契约文档，否则会把安全缺口永久化 | 主理人决定是否立卡 |
| **U-07**（**v2.3 论证已更正**） | M1 的键化缓存是否影响 fingerprint 语义。**原论证「身份 pin 会被写坏」已作废** —— `verify_authority` / `E_AUTHORITY_MISMATCH` 全仓 **0 处**，契约声称的两个测试文件不存在，`task_db_fingerprint` 唯一消费点是 `dispatch.rs:420-421` health 投影（纯信息性）。**改写后的问题**：「键化缓存是否引入影响该唯一消费方的不一致？」→ 否（它只输出当前值，无新鲜度依赖） | 若被 reviewer 推翻，M1 需改形态（如加 TTL / 手动失效） | **reviewer 判；验证面是「缓存键是否随 env 变」，不是「身份 pin 是否被破坏」** | reviewer |
| **U-07 前置假设（v2.3）** | 本卡缓存正确性**依赖「当前无消费方校验 fingerprint 新鲜度」这一现状** | 若将来落地 client 侧 `verify_authority`，**必须重新评估缓存失效语义** | 须写入证据文件 | planner / reviewer |

---

## 4. 基线提交

> **v2 更新（2026-11-29 23:00）**：本文件 v1 依据 `e0c1ff3`。**v2 依据 `3707243`，且工作树含 executor step#0 的 +229 行未提交插桩**。后果：**所有行号已漂移约 +205**（例：`make_state` 从 `:4698` → `:4903`）。→ **AC 一律改用符号名 + 代码内容锚定，禁用行号**（G-6）。executor 提交 fix 前必须把插桩完整移除或独立提交（AC-1-3）。
> 另见 `scope-revision-e7.md` §7.2：DB 现 1.595 GiB 且**仍在增长**，AC 必须绑定 DB size 指纹。

- **本设计工件 v1 依据的 HEAD**：`e0c1ff3`
- **实读命令**：`git log --oneline -5` → `e0c1ff3 / 86c8d66 / 8bf91ca / 26f419f / b4b3d5e`
- **基线的成分判定**：
  - `e0c1ff3`、`86c8d66`、`8bf91ca` 是 last-gasp 卡（`T-1795945067436-04adf1c4`）的 step#2/#1/#0 —— **与本卡文件不相交**（`cw_daemon.rs` / `last_gasp.rs` / `mod.rs`），故不污染本卡基线。
  - `26f419f`、`b4b3d5e`、`c8a7425` 是文档/lease/HTTP dedup，与本卡无关。
- **工作树未提交改动**：`git status --short` 实读，仅 `M deliverables/software-company/server_authority_residue_audit.json` 一处 modified，加上若干未跟踪的 `.design/` 与 `evidence/` 目录。**last-gasp 卡的源码改动已全部提交（见上面三个 commit），工作树无其在途源码改动** —— 这与派工说明里「`cw_daemon.rs` / `tools_collab.py` / `test_http_governance_error_cutover.py` 有在途改动」不一致，以 `git status` 实读为准。
  - **会话中途复读更新**：`M rust_ext/src/bin/cw_daemon.rs` 在我建卡后**重新出现**（last-gasp 线仍在推进）→ **E5 是活的，不是历史问题**。executor 必须每步开工前重读 `git status`，不得以本文件的快照为准。
  - 我全程未 `add` / `stash` / 提交这两个文件。
- **executor 开工要求**：不得直接沿用本文件的 `e0c1ff3` 作为执行基线。开工第一步必须 `git rev-parse HEAD` 实读，把**开工时刻的 HEAD** 写进 AC-0-3 的 baseline 证据，之后所有 AC 以该 commit 为准（E4/E5 的处置要求）。

---

## 5. 门禁结论

| 门禁项 | 状态 | 说明 |
|---|---|---|
| 方案对比 ≥2（含优缺点与失效模式） | ✅ 齐（v2 已重排） | **v1 的 N1–N6 全部作废**（它们都在「等待」框架内）。v2 改为 **M1/M2/M3**：M1 `dispatch.rs` 键化缓存（主修）/ M2 夹具 `#[cfg(test)]` 改造（次修）/ M3 改指纹算法（**出本卡，另立**）。采用 **M1+M2**，含「为什么裸 `OnceLock` 会制造跨测试污染」的实证（`config.rs:695` 在 env 锁内改 `CW_DAEMON_TASK_DB`）。详见 [`scope-revision-e7.md`](./scope-revision-e7.md) §3 |
| 被否决方案的理由 | ✅ 齐 | M3 出本卡的理由（改语义 / 影响 `authority_id` 碰撞面 / 须独立裁决）；`--release` 逃逸（debug 慢 81×，掩盖非修复）；环境逃逸（`CW_DAEMON_TASK_DB` 指向小文件只是 env 逃逸，不算修复） |
| 异常场景矩阵 8 类 | ✅ 齐 | E1–E8（要求的 8 类）+ E9（护栏改绿）+ E10（证据路径推断）+ E11（实验未还原）+ E12（口径混用）+ **E13（修错前提）** = 13 类；**E7 已于本次实际触发并已出修订** |
| 未决项三态 | ✅ 齐（v2 已清账） | confirmed **13+**（含 C-13、O-01 O-02 O-04 结清）/ assumption **2 有效**（U-04、U-07；U-01/U-02/U-03 已 refuted，U-05 已结清）/ open **3 有效**（O-03 降级、O-05、O-06 新增） |
| 基线提交存在 | ✅ 齐 | v1 依据 `e0c1ff3`；**v2 依据 `3707243` + 工作树 +229 行未提交插桩**。⚠️ **工作树有未提交改动 → 行号已漂移 +205，AC 一律改用符号名 + 代码内容锚定**（G-6） |
| **门禁教训 G13** | ✅ 新增 | 「MECE 穷举 4 个假设」≠「真相在 4 个里面」。三条规则见 §2bis |
