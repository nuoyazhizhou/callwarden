# task-map.md — T6-02 修正卡设计与追溯（R3 / R4-设计）

- **feature**：`t6-02-card-fix`
- **R 阶段**：R3（契约与门禁）+ R4 **设计**（非执行）
- **生成时间**：2026-11-29（本地时间，本轮会话）
- **依据 HEAD**：`ff7314abd28b1dbd6fb41d2a63b9dc144c7ee06e`
- **关联工件**：`requirements-brief.md`（证据分级、AC、门禁四件套、同族不同源判据）

> **状态声明（重要）**：本卡为**设计稿**。本轮 **未建单（R4 未执行）**、**未 supersede**、**未实测**、**未改生产代码**。`task_id` 一列为空是刻意设计，不是遗漏。supersede 属主理人/裁决链动作，规划方不执行。

---

## 1. 追溯表（本工件唯一维护，其他文件只引用）

| REQ | finding | 原卡（被规划对象） | 修正卡（设计，未建） | 契约 / 设计工件 | 状态 |
|---|---|---|---|---|---|
| `REQ-GAP` | `T6-02` | `T-1795894872707-25b337dc`（3 个 step 同 target） | 无 task_id（未建单） | `requirements-brief.md` + 本文件 §2 | `open`：待 supersede 前置条件全部满足 |
| `REQ-GAP` | `T10-01` | `T-1795847624350-48202e98`（已修，`a592e29`） | 不建卡（对照源） | `requirements-brief.md` §6 | `confirmed`：不同源，禁止与本卡合并 |

**合并关系**：无 finding 合并。T6-02 与 T10-01 为同族不同源，明确**不合并**（判据见 `requirements-brief.md` §6 / 本文件 §4）。

**批次与前提**（`blocked-by:` 在 daemon 里只是 description 文本，不强制，故在此显式写明）：

- 批次 1（S1/S2，audit，零内存风险）：可先行。
- 批次 2（S3/S4，test，内存敏感）：**必须**等 §3 前置条件 P-01、P-02、P-03、P-05 全部满足才允许开工。
- S4 另需 S3 产出"单进程递增确认"作为触发条件；未触发则跳过并登记 `open`。

---

## 2. 修正卡设计（字段原样，供将来建单照抄）

### 2.1 title

```
rust_ext/src/daemon/task_collab_tests_prerequisites.rs test T6 泄漏定位重锚定与安全实测（修正模块名误锚定）
```

用路径 + 符号定位，**无行号**（行号会漂）。

### 2.2 description（首行严格按约定）

```
REQ-GAP | finding=T6-02 | 修正卡 | supersedes=T-1795894872707-25b337dc
```

正文：

```
原卡缺陷：T-1795894872707-25b337dc 的三个 step 均把
rust_ext/src/daemon/task_collab_tests_prerequisites.rs 的
task_collab_tests_prerequisites 当作可测函数符号。实测证据：
cw search_symbols("task_collab_tests_prerequisites") 返回 0 个同名符号，
cw get_callers(...) 返回空；该名字实为 #[path] 挂载的测试子模块名
（task_collab.rs:4011-4012 → task_collab_tests.rs:17-18 →
#[path="task_collab_tests_prerequisites.rs"] mod prerequisites;）。
该文件仅 4 个 #[test] + 8 个 helper，全部走 temp_db() /
TaskCollabStore::new / seed_workspace，无 process-global 状态、无 fs::read、
无批量分配，静态已排除为 GB 级泄漏源。以模块名当函数符号建 step，
会导致执行期 target 解析失败或空跑，无法产出可验收证据。

修正理由：把"直接跑误锚定符号"改为"先静态排除、再按候选排序安全实测"。
T6 全量 --skip snapshot_state 下 936MB→7.6GB→15.88GB 的递增口径
（单进程内 or 跨进程采样）尚未核实，旧看门狗 tasklist 全局求和已被证实
会污染峰值（T10 run1 9.40GB）。因此实测必须在精确 PID 树采样 + 2GB 护栏下
进行，且结论只认测试运行期分段值。

基线 commit：ff7314abd28b1dbd6fb41d2a63b9dc144c7ee06e
冻结 scope：仅 rust_ext/src/daemon/ 下只读核验与过滤跑；不改任何生产代码。
身份独立：独立 worktree + 树外 CARGO_TARGET_DIR + 独立身份五元组，
不与 executor / T10 线共用工作树或身份。
scope 修订：若实测证据指向白名单外文件，必须停步并回主理人批准，
执行方不得自行扩大 target_file 白名单。
```

### 2.3 steps（4 个原子 step，每步可独立 commit + 独立 report）

| step | action | 一句话动作 | target_file 白名单（只读） | 预估 |
|---|---|---|---|---|
| S1 | `audit` | 静态锚定复核：证伪原卡 target，固化 cw + 源码证据 | `task_collab.rs`、`task_collab_tests.rs`、`task_collab_tests_prerequisites.rs` | <15 min |
| S2 | `audit` | 静态候选排序与可达性判定（三候选） | `job_runner.rs`、`fs_handlers.rs`、`query_compat_handlers.rs` | <30 min |
| S3 | `test` | 安全实测：精确 PID 树采样判定递增口径 | 无生产代码写入；日志仅落 `docs/evidence/t6-02-card-fix/` | 内存敏感，上限 900s |
| S4 | `test` | 条件步：对 S2 排名第一候选做定向过滤跑 | 同 S3 | 内存敏感，上限 900s |

**S1（audit）**

- 动作：`cw search_symbols("task_collab_tests_prerequisites")` + `cw get_callers(...)`；逐行核对 `task_collab.rs` / `task_collab_tests.rs` 的 `#[path]` 注册链与该文件的 4 test / 8 helper。
- 验收证据：cw 输出（0 同名符号 / 0 callers）+ 注册链两处源码 + "无 static / 无 fs::read / 无批量分配"核对表。
- 独立判定：原卡 target 是否成立（成立/不成立二选一，附证据）。

**S2（audit）**

- 动作：对三候选逐一判定"是否从 T6 测试集（`--skip snapshot_state`）可达"与"有界/无界"，出排序表：
  - `job_runner::global_runner`：`static RUNNER: OnceLock` 持有 `jobs: Mutex<HashMap<..>>`，`submit` 有 `jobs.insert`，全文件无 `jobs.remove/retain/clear` → 无界增长候选（静态推断）。
  - `fs_handlers.rs` 读线程：`std::fs::read(&f.abs_path)` 整文件读，有 `drop(bytes)`，单文件有界但无大小上限。
  - `query_compat_handlers::summary_read_file_normalized`：`std::fs::read(path).ok()?` 无上限，且后续可产生 raw + text 多份分配。
- 验收证据：候选表（候选 / 可达路径 / 有界性 / 排序理由）+ `grep remove` 证据 + cw 锚定输出。
- 独立判定：给出 S4 的 top-1 候选与对应过滤式（若三候选均判定不可达，则 S4 不执行，登记 `open`）。

**S3（test）— 内存护栏为硬要求，缺一不可**

- 命令骨架（过滤式与环境变量以 S1/S2 结论和 §3 前置条件为准）：
  ```
  CARGO_BUILD_JOBS=2 \
  CARGO_TARGET_DIR=<独立TEMP>/cw_t6_02_target \
  cargo test --lib -- --skip snapshot_state
  ```
- **内存护栏（逐条必须落实并在 report 中给出证据）**：
  1. **进程树 PID 精确采样**：以被测 `cargo` 为根，psutil `children(recursive=True)` 递归取后代，逐 PID 记 RSS + 命令行指纹；**禁止全局 `tasklist` 求和**（旧口径已被证实污染）。
  2. **RSS > 2GB（2097152 KB）即主动终止**：`taskkill /PID <root_pid> /F /T`；同时设墙钟上限 900s，超时同样终止。
  3. **终止记为"捕获到病态"（STEP PASS），不得静默丢弃**；report 必须含 `killed` 标志、终止时 RSS 峰值、PID 树快照。
  4. **分段采样**：编译期（`rustc/cargo`）与测试运行期分开记账，判读以测试运行期为准（参 T10 run4：树内 2.08GB vs 运行期 0.12GB）。
  5. **环境隔离**：独立 worktree + 树外 `CARGO_TARGET_DIR` + `CARGO_BUILD_JOBS=2` + 独立身份五元组；开工前 `git status --porcelain` 须为空。
  6. **有效性检查**：确认非 `0 measured` / 非全 filtered out，否则判 STEP 无效重跑。
- 验收证据：runner 脚本原文 + PID 树清单 + RSS 时序曲线 + killed 标志 + 峰值表 + 递增口径判定（单进程内 / 跨进程 / 未复现，三选一）。

**S4（test）— 条件步**

- 触发条件：S3 判定为"单进程内递增"。未触发则不执行，登记 `open` 并回传主理人。
- 动作：按 S2 的 top-1 候选做模块过滤跑（过滤式在 S2 固化），**沿用 S3 全部 6 条护栏**。
- 验收证据：定向 RSS 曲线 + 与 S3 增长段的对应关系 + 是否支持/推翻 S2 静态推断的明确结论（不预设"肯定能定位"）。

### 2.4 check_items（**字符串**，daemon G6 要求）

> 以下整块作为**一个字符串**传入（保留换行），**不要传数组**——传数组会被 daemon 转成带转义的 JSON 字符串，人眼与校验都对不上。

```
S1 PASS: cw search_symbols 返回 0 个同名符号 + get_callers 空输出 + #[path] 注册链两处源码 + 4test/8helper 无 static/fs::read/批量分配核对表齐备。
S2 PASS: 三候选各有可达路径与有界性标注，job_runner 无 jobs.remove/retain/clear 的 grep 证据在案，top-1 候选与 S4 过滤式已固化。
S3 PASS: PID 树精确采样脚本在案且全程无 tasklist 全局求和；RSS 曲线含编译期/测试运行期分段；RSS>2GB 或 900s 超时已主动终止且 killed 标志与终止时 PID 树快照在案；CARGO_BUILD_JOBS=2 + 独立 worktree + 树外 CARGO_TARGET_DIR + 独立身份五元组齐全；非 0 measured；递增口径判定已给出（单进程内/跨进程/未复现三选一）。
S4 PASS（仅当 S3 判定单进程内递增）: 定向过滤跑沿用 S3 全部护栏，RSS 曲线与 S3 增长段对应关系在案，对 S2 静态推断给出支持/推翻/证据不足三选一结论；若 S3 未触发则本项记 N/A + open 登记。
G6 PASS: title 无行号；description 首行为 REQ-GAP | finding=T6-02 | 修正卡 | supersedes=T-1795894872707-25b337dc；check_items 为字符串；action ∈ {test, audit}；steps 非空且每步可独立 commit + report。
边界 PASS: 未改生产代码；未 supplant 旧单；未自行扩大 target_file 白名单；scope 需修订时已停步回主理人。
```

### 2.5 action

卡级 `action = test`（定位重跑以实测为主导）；逐 step 的 action 见 §2.3 表：S1/S2 = `audit`，S3/S4 = `test`。**不使用** `fix_defect` 等部门保留值。

---

## 3. supersede 前置条件清单（全部满足前，旧单不得 supersede）

| # | 前置条件 | 核实方式 | 阻塞什么 |
|---|---|---|---|
| **P-01** | **原始采样人确认递增口径**：936MB→7.6GB→15.88GB 是单进程内递增，还是跨进程/全局采样污染 | 向原始采样人取原始日志与采样脚本；对照 `t10-step2-verification-manifest.md` §21–25 的污染先例 | 阻塞 supersede 的**理由成立性**；若口径为跨进程，"泄漏"前提本身要改写；同时阻塞 S3 判读 |
| **P-02** | **deploy-o2 编译已结束**：机器上无并行编译/测试进程抢占内存 | 进程枚举确认无 `deploy-o2` 相关 cargo/rustc 与测试二进制存活（仓库内无该关键词记录，属外部进程名，须外部核实） | 阻塞 S3 执行；参考 T10 step#2 run2 因并行 T6 压力 420s 超时被杀 |
| **P-03** | **内存窗口可用**：系统可用内存 + 页面文件余量足以让 2GB 护栏有意义（基线 RSS 未逼近阈值） | 采样前记录可用内存/提交空间；若基线已 >2GB 则先与主理人重定阈值 | 阻塞 S3/S4 执行 |
| **P-04** | 旧卡 `T-1795894872707-25b337dc` 当前 status / steps 未被他人 apply / close / 修改 | daemon 只读查询旧卡状态 | 阻塞 supersede 本身 |
| **P-05** | T10 修复基线 `a592e29` 已合入被测树（否则 `--skip snapshot_state` 对比无意义） | `git merge-base --is-ancestor a592e29 HEAD` | 阻塞 S3 执行与同族不同源判据 2 |
| **P-06** | 独立 worktree 与树外 `CARGO_TARGET_DIR` 已就绪，`git status --porcelain` 为空 | 建树并核对（历史发生基线树被并行 executor 污染 5 文件） | 阻塞 S3/S4 执行（AC-6） |
| **P-07** | 独立 tester 身份五元组注册完成，不与 executor / T10 线共身份 | 身份注册记录 | 阻塞 S3/S4 report 采信 |
| **P-08** | T6-02 与 T10-01 不同源判据已同步 reviewer | 回传消息 + reviewer 确认 | 阻塞 reviewer 验收，防止误合并 |
| **P-09** | daemon 治理通道在案（历史有 daemon 死亡 + lease 过期） | daemon PID + `lease.status` | 阻塞 supersede 落账（report 本身不依赖 lease） |

> **注意**：即使 P-01~P-09 全部满足，supersede 仍由主理人/裁决链执行；规划方只提供本清单与卡片设计。

---

## 4. T6-02 vs T10-01 防误合并判据（摘要，完整版见 `requirements-brief.md` §6）

- **同族**：`cargo test --lib` 间歇病态；系统 commit 空间耗尽（os error 10055/1450 ↔ WinError 1455）；峰值均被全局采样口径污染过。
- **不同源（决定性两条）**：
  1. T10 在 `snapshot_state` 内、模块隔离可单独复现；T6 在 **`--skip snapshot_state`** 下仍递增 → skip 后仍复现即非 T10 病灶。
  2. T10 修复（`a592e29`）后测试期 RSS ≈ 0.12GB；T6 递增在其后仍被观测 → 已修之源不能解释仍在的泄漏。
- **辅助两条**：代码位置不同（注册/ACL 层 vs 全局 HashMap / 无上限 fs::read）；数字相近（21.1/18.6/15.88GB）不构成同源证据。
- **操作要求**：reviewer 若以"同为内存爆炸"合并，必须先回答上述两条决定性判据；否则分别立案。

---

## 5. 本轮结论与最大风险

- **设计结论**：原卡 target 确为模块名误锚定（cw 0 符号 + 0 callers + `#[path]` 源码三重证据）；修正卡按"2 audit + 2 test"四原子 step 设计，实测护栏内置；**未建单、未 supersede、未实测**。
- **最大风险点**：**P-01 递增口径未核实**。若 15.88GB 是跨进程采样污染，则"T6 仍有独立泄漏病灶"这一前提动摇，本卡的修正理由与 supersede 依据都必须重写；且旧看门狗恰有同类污染前例（T10 run1 9.40GB）。次要风险：P-02/P-03 内存窗口不可用会导致 S3/S4 无法安全执行，只能停在 audit 阶段。
- **证据边界**：三处候选的因果关联全部是**静态推断（assumption）**，本轮一次未测；不得在后续 report 中把它们写成已定位根因。
