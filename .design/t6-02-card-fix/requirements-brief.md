# requirements-brief.md — T6-02 修正卡设计（R0 / R2 / R3）

- **feature**：`t6-02-card-fix`
- **R 阶段**：R0（澄清与分叉）+ R2（符号锚定）+ R3（契约与门禁）；**R4 未执行——未建单**
- **生成时间**：2026-11-29（本地时间，本轮会话）
- **依据 HEAD**：`ff7314abd28b1dbd6fb41d2a63b9dc144c7ee06e`（`C:/git_work/callwarden`）
- **规划对象**：`T-1795894872707-25b337dc`（被规划的卡，非本轮执行任务）
- **追溯**：REQ ↔ 卡片 ↔ task_id 的唯一映射在 `task-map.md`，本文件不重复维护，只引用。

---

## 1. 目的与硬边界

产出**一张修正卡的设计**，为将来在"安全内存窗口"下重跑 T6 泄漏定位做准备。

本轮**不做**以下任何动作（铁律）：

| 禁止项 | 本轮状态 |
|---|---|
| 实测 / 跑 `cargo test` | 未执行（0 次） |
| 改生产代码 | 未执行（0 行） |
| supersede 旧单 `T-1795894872707-25b337dc` | 未执行（前置条件见 `task-map.md` §3） |
| apply / close / 改旧单状态 | 未执行（属主理人/裁决链动作） |
| 工作树写操作（除本 feature 设计工件外） | 未执行 |

分叉判定：**存量仓迭代 → 精简链**。不是新项目，不建 mindmap / flowchart；只出 R0 brief、R2 锚定、R3 门禁、R4 卡设计。

---

## 2. 证据分级（静态推断 vs 已实测）

本文件所有结论严格分三类。**不可把"静态核验"或"静态推断"写成"已实测"。**

### 2.1 已实测（有日志 / sha256 证据在案）

| 结论 | 数值 | 证据源 |
|---|---|---|
| T10 修复后 snapshot_state 测试期无泄漏贡献 | RSS ≈ **0.12GB**（精确 PID 树）；含编译期树内峰值 2.08GB | `docs/evidence/t10-step2-verification-manifest.md` §实测数字 |
| T10 病灶 solo 可复现爆炸 | **19.2GB / 22.4GB**（看门狗采样，2/2）；邻居对照 1.8GB PASS 但 109.79s | `docs/evidence/t10-01-localization-manifest.md` §4 |
| T6 全量间歇病态 | attempt1 `STATUS_STACK_OVERFLOW`@1151ok；attempt2 ~14.1GB（**外部观察值，非看门狗权威值**）；attempt3 **18.6GB**（看门狗，@1137ok） | `docs/evidence/prerequisite_rerun_manifest.md` §4.3 + §9 勘误-2 |
| T6 snapshot_state 模块隔离爆炸 | **21.1GB**，16 测试挂起 >60s | 同上 §4.3.2 |
| T6 flaky 单测 `test_rpc_multipart_refresh_returns_202_async` 单独重跑 | **1 passed / RC=0 / 2.50s**（两轮均绿，未复现 flaky） | 同上 §4.4 |
| 旧看门狗存在跨进程采样污染 | run1 报告 9.40GB 峰值系被并行 T6 进程污染 | `docs/evidence/t10-step2-verification-manifest.md` §21–25 |

### 2.2 静态核验（结构事实，非运行实测，本轮已独立复核）

| 结论 | 本轮核验方式 |
|---|---|
| 原卡三个 step 的 target `task_collab_tests_prerequisites` **不是函数符号** | `cw search_symbols("task_collab_tests_prerequisites")` 返回 0 个同名符号，只返回 module_path 下 12 个真符号（8 helper + 4 test）；`cw get_callers(...)` 空输出 |
| 注册链为 `#[path]` 模块挂载 | 源码 `task_collab.rs:4010-4012` `#[cfg(test)] #[path="task_collab_tests.rs"] mod tests;` → `task_collab_tests.rs:17-18` `#[path="task_collab_tests_prerequisites.rs"] mod prerequisites;` |
| 该文件 4 个 `#[test]` + 8 个 helper 全走 `temp_db()` / `TaskCollabStore::new` / `seed_workspace` | 逐行读源码 1–413 行；无 `fs::read`、无 `static`、无 `OnceLock`、无批量分配 |
| `job_runner.rs` 的 `global_runner` 持 `static RUNNER: OnceLock`，`submit` 有 `jobs.insert` 且**全文件无 `jobs.remove` / `retain` / `clear`** | cw `search_symbols("global_runner")` 锚到 `job_runner.global_runner`；源码 84–90、199–217；`grep remove` 仅命中 1269 行测试用 `std::fs::remove_dir_all` |
| `fs_handlers.rs:2403` 为无上限整文件读 | 源码 2392–2416：`std::fs::read(&f.abs_path)` → sha256 + 行数；有 `drop(bytes)`，单文件有界但无大小上限 |
| `query_compat_handlers.rs:7228` 为无上限整文件读 | 源码 7227–7242：`summary_read_file_normalized` 内 `std::fs::read(path).ok()?`；cw 锚到同名 fn（索引有新旧两条，行号 6515 / 7227，属索引双写，不影响结论） |

### 2.3 静态推断（**未实测**，禁止当结论引用）

| 推断 | 状态 |
|---|---|
| `global_runner` / `fs_handlers:2403` / `summary_read_file_normalized` 三处候选与 15.88GB 递增有因果关联 | `assumption` — 需修正卡 S2/S3/S4 验证 |
| "936MB→7.6GB→15.88GB" 为**单进程内**递增 | `assumption` — 原始采样人未确认口径，且旧看门狗已被证实有跨进程污染 |
| `task_collab_tests_prerequisites.rs` 静态排除为 GB 级泄漏源 | 静态排除成立，但"不是泄漏源"≠"修正卡目标必然是上述三候选" |
| 需要挂起抓栈（procdump/cdb）才能定位到代码层分配点 | 沿用 T10 manifest §7.2 判断，本轮未验证 |

---

## 3. R2 符号锚定结论（reuse / extend / new）

| 设计元素 | 判定 | 依据（cw + 源码） |
|---|---|---|
| 原卡 target `task_collab_tests_prerequisites` | **误锚定：对象不存在**（既非 reuse 也非 extend） | cw 0 同名符号 / 0 callers；实为 `#[path]` 模块名与文件名 |
| `task_collab_tests_prerequisites.rs` 内 4 test + 8 helper | **reuse**（只读核对，不改） | 源码 1–413；cw 返回 12 个真符号 |
| `snapshot_state` 注册路径 | **reuse**（作为"已修复已排除源"对照，不重复定位） | T10 step#2 实测 0.12GB |
| `job_runner::global_runner` / `RUNNER` | **new candidate**（静态候选，未实测） | cw `search_symbols("global_runner")`；源码 84–90 / 199–217；无 remove |
| `fs_handlers` 读线程 `std::fs::read(&f.abs_path)` | **new candidate**（静态候选，未实测） | 源码 2392–2416 |
| `query_compat_handlers::summary_read_file_normalized` | **new candidate**（静态候选，未实测） | cw 锚定 + 源码 7227–7242 |

**锚定推翻 R0 验收设计的位置**：原卡以模块名当函数符号 → AC 必须从"跑该符号的测试"改为"先证伪锚定、再按候选排序安全实测"。已在 `task-map.md` 的 AC-1/AC-2/AC-3 中当场改写，未留到 R4。

---

## 4. 验收清单（AC）与证据采集方式

| AC | 内容 | 证据采集方式 |
|---|---|---|
| AC-1 | 原卡 target 误锚定被独立复核并固化 | cw `search_symbols` 输出（0 同名）+ `get_callers` 空输出 + 两处 `#[path]` 源码 |
| AC-2 | 该测试文件被静态排除为 GB 级泄漏源 | 4 test / 8 helper 清单；`temp_db` / `TaskCollabStore::new` / `seed_workspace` 三项核对表 |
| AC-3 | 三处静态候选各有可达性判定与"有界/无界"标注 | 候选表 + `grep remove` 证据（job_runner 无 remove） |
| AC-4 | 实测全程用精确 PID 树采样，**禁止**全局 `tasklist` 求和 | runner 脚本原文 + PID 树清单 + 树外进程排除说明 |
| AC-5 | 护栏生效：RSS>2GB 或超时即主动终止，且记为"捕获"而非静默失败 | watchdog 日志、`killed` 标志、终止时 RSS 峰值与 PID 快照 |
| AC-6 | `CARGO_BUILD_JOBS=2` + 独立 worktree + 树外 `CARGO_TARGET_DIR` + 独立身份五元组 | 命令原文、`git status --porcelain` 空、身份注册记录 |
| AC-7 | 修正卡字段满足 G6（title 无行号 / description 首行 REQ-GAP / check_items 字符串 / action∈{test,audit} / steps 非空） | `task-map.md` §2 字段块 +（将来）建单回执 |
| AC-8 | T6-02 与 T10-01 不同源判据写入工件并同步 reviewer | 本文 §6 + `task-map.md` §4 + 回传消息 |
| AC-9 | 明确"未建单、未 supersede、未实测"；supersede 前置条件清单齐全 | `task-map.md` 状态声明 + §3 |

---

## 5. 门禁四件套（R3）

### 5.1 方案对比（≥2）

| 方案 | 做法 | 优点 | 失效模式 |
|---|---|---|---|
| **A（推荐）** | 两阶段：S1/S2 静态排除与候选排序（audit）→ S3/S4 精确 PID 树安全实测（test），4 个原子 step，护栏内置 | 口径自证；单进程 vs 跨进程可区分；每步独立可验收；2GB 阈值可控 | 若单进程 RSS 始终 <2GB 且无递增，则"泄漏"前提被推翻，需转系统层/跨进程假设 → 登记 `open` |
| **B（否决）** | 复用旧看门狗（`tasklist` 全局求和）跑全量 `--lib`，8GB 阈值 | 脚本现成、改动最小 | 已被实测污染（run1 9.40GB 假峰值）；无法区分单进程/跨进程；会把 T6 与 T10 混为一谈 |
| **C（本卡不纳入）** | 挂起抓栈（procdump/cdb attach）定位分配点 | 可定位到代码/OS 层具体分配点 | 超 tester 工具能力；需等内存爆炸到可 attach 的窗口，与"安全内存窗口"目标冲突 → 登记 `open`，另立后续单 |

### 5.2 被否决方案理由

- **B 否决**：采样口径缺陷是已实测事实（`t10-step2-verification-manifest.md` §21–25），在此口径上建卡等于把污染数据当证据，违反 AC-4。
- **C 不纳入本卡**：非"不成立"，而是资源/能力窗口不匹配；保留为 `open`，供主理人决定是否另立单。

### 5.3 异常场景矩阵（8 类）

| # | 异常场景 | 判读证据 | 处置 |
|---|---|---|---|
| 1 | RSS 超 2GB 触发主动终止 | watchdog 日志 + `killed=True` + 终止时 PID 树 | 记为**捕获到病态**（STEP PASS），非失败 |
| 2 | 超时（如 420s/670s）被杀但 RSS 未超阈值 | 耗时 + 峰值 RSS | 判为"慢"非"泄漏"，登记 `open` |
| 3 | 进程崩溃（`STATUS_STACK_OVERFLOW` / rc≠0） | rc + 崩溃码 + 崩溃时 ok 计数 | 登记 `open`，不直接归因于候选 |
| 4 | 编译期 `rustc/cargo` 推高树内峰值 | 分段采样（编译期 vs 测试运行期） | 以测试运行期为准（参 T10 run4：树内 2.08GB vs 运行期 0.12GB） |
| 5 | 并行进程污染 / 跨进程采样口径污染 | PID 白名单 + 命令行指纹；树外进程不计入 | 剔除；若因此无有效样本 → `open` 并回采样人核口径 |
| 6 | 过滤失效导致 `0 tests run` | `0 measured; N filtered out` | STEP 无效，修正过滤式后重跑 |
| 7 | daemon 死亡 / lease 过期 | daemon PID + `lease.status` | report 不依赖 lease；但 supersede 必须 daemon 在案时做 |
| 8 | 实测指向白名单外文件，需扩 scope | PID 树 / 分配点证据 | **停步**，回主理人批准 scope，执行方不得自行扩白名单 |

### 5.4 未决项三态

| 状态 | 项 |
|---|---|
| `confirmed` | 原卡 target 误锚定；T10 修复后 snapshot_state 无泄漏贡献（0.12GB 实测）；依据 HEAD `ff7314a` |
| `assumption` | 三处静态候选与 15.88GB 递增有因果关联；15.88GB 为单进程内递增 |
| `open` | ① 递增口径未核实（阻塞 supersede + S3 判读）；② deploy-o2 编译是否结束 / 内存窗口是否可用（阻塞 S3 执行）；③ 旧卡当前状态（阻塞 supersede）；④ 判据是否已同步 reviewer（阻塞 reviewer 验收）；⑤ 是否另立挂起抓栈单（阻塞代码层根因定位，非本卡范围） |

---

## 6. T6-02 与 T10-01：同族不同源判据

**同族（表征）**：均在 `cargo test --lib` 全量下间歇出现；均表现为系统 commit 空间耗尽（T6 flaky `os error 10055/1450`；T10 `psutil WinError 1455` 页面文件太小）；历史峰值均被同一全局采样口径污染过。

**不同源（病灶）——四条判据，前两条为决定性**：

1. **触发条件可逆性（决定性）**：T10 病灶在 `snapshot_state` 内，`cargo test snapshot_state --lib` 单独跑可复现（19.2/22.4/21.1GB）；而 T6 在 **`--skip snapshot_state`** 条件下仍观测到 936MB→7.6GB→15.88GB。→ 若 skip 后仍复现，必不是 T10 病灶。
2. **修复前后（决定性）**：T10 step#1 修复（`a592e29`）后测试期 RSS ≈ **0.12GB**；T6 递增在其后仍被观测。→ 已被修掉的源不能解释仍在的泄漏。
3. **代码层位置**：T10 = `snapshot_state::tests::test_query_*` → `register_workspace_for_test`（tempdir + workspace.register + `validate_owned_path_any`，OS/分配器交互层）；T6 静态候选 = `job_runner::global_runner` / `fs_handlers:2403` / `summary_read_file_normalized`。
4. **采样口径**：T10 的 21.1GB / 9.40GB 与 T6 的 15.88GB 均须以精确 PID 树复核；**数字相近不构成同源证据**。

**防误合并要求**：任何 reviewer 以"同为 commit 耗尽 / 同为内存爆炸"为由合并两单，必须先回答判据 1 与 2；否则按不同源分别立案。

---

## 7. 工作树状态说明（如实）

本轮设计时 `git status --short` 显示工作树**非干净**（含 `.design/preq/`、`evidence/`、多个临时 json 等未跟踪文件，以及 `server_authority_residue_audit.json` 的修改）。本轮**只新增** `.design/t6-02-card-fix/` 下两份工件，未触碰上述任何文件。将来执行修正卡的实测 step 时，须另起独立 worktree 并确认 `git status --porcelain` 为空（AC-6）。
