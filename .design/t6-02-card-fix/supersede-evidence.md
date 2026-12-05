# Supersede 证据：T-1795894872707-25b337dc → T-1795911337314-9cb49918

- 操作: task.supersede（旧单作废，新修正卡承接）
- old: T-1795894872707-25b337dc（T6 测试集独立内存泄漏病灶定位，in_progress / 0-3）
- new: T-1795911337314-9cb49918（T6 泄漏定位重锚定与安全实测，open / 0-4）
- 执行人: 钟守一（callwarden-alm-team-lead，主理人）
- 时间: 2026-11-29
- 依据 HEAD: cdd1fd841b69686f39d62a72084c17fda11ea23e（planner 建单时报；ff7314a 与 a592e29 均为其祖先）

## 为什么 supersede

### 1. 旧单存在结构性缺陷：target 误锚定
旧单三个 step 全部把 `rust_ext/src/daemon/task_collab_tests_prerequisites.rs` 的 `task_collab_tests_prerequisites` 当作可测函数符号。

实测证据（三重独立核验，executor step#0 产出 + planner 复核 + 主理人采信）：
- `cw search_symbols("task_collab_tests_prerequisites")` 返回 0 个同名符号（仅返回该 module_path 下 12 个真符号：8 helper + 4 test）
- `cw get_callers("task_collab_tests_prerequisites")` 空输出
- 源码注册链证明它是 `#[path]` 挂载的模块名，不是函数：
  - `rust_ext/src/daemon/task_collab.rs:4011-4012` → `#[path = "task_collab_tests.rs"] mod tests;`
  - `rust_ext/src/daemon/task_collab_tests.rs:17-18` → `#[path = "task_collab_tests_prerequisites.rs"] mod prerequisites;`

结果：以模块名当函数符号建 step，执行期 target 解析必然失败或空跑，无法产出可验收证据。

### 2. 旧单的 check_items 与实际可验证性冲突
旧单 check_items 要求「多轮 RSS 采样复现」，但被锚定的文件经逐行核对：
- 仅 4 个 `#[test]`（prerequisite_unmet_blocks_claim_and_three_projections_agree / prerequisite_satisfied_allows_claim_and_projection_empty / prerequisite_gate_disabled_keeps_claim_compatible / capability_projection_exposes_prerequisite_gate_v1）+ 8 个小 helper
- 全部走 `temp_db()`（TempDir 随测试结束 drop）/ `TaskCollabStore::new`（每实例独立 Connection + dedup_cache，随 store drop）/ `seed_workspace`（12 行任务绑定）
- 无 process-global 可变状态、无 `fs::read`/`read_to_end`、无大结构重复分配
- grep `task_db_fingerprint_from_env|fs::read|read_to_end|DaemonState` 在该文件生产路径命中 0 次

即：该文件静态已排除为 GB 级泄漏源，对它做「多轮 RSS 复现」不可能产出阳性结论。

### 3. 新卡如何承接
新卡把方法论改为「先静态排除 → 再按候选排序安全实测」，4 个原子 step：
- #0 audit：误锚定复核（本文件 + 注册链）
- #1 audit：三处静态候选可达性/有界性排序（job_runner.rs OnceLock jobs map / fs_handlers.rs:2403 无上限 fs::read / query_compat_handlers.rs:7228 无上限 fs::read）
- #2 test：精确 PID 树采样安全实测判递增口径（内存护栏 6 条）
- #3 test：条件步定向验证

### 4. supersede 前置条件核实（P-01 为关键风险，已关闭）
| 编号 | 前置 | 状态 |
|---|---|---|
| P-01 | 15.88GB 递增口径核实 | ✅ **已关闭**：15.88GB 是 T6 测试二进制**单 PID 的 Working Set 真实递增**（PID 定向查询）。被污染的是旧看门狗 `tmp_watchdog_runner.py` 的 9.40GB **全局求和**值。两者不同源，故「T6 另有独立未修病灶」前提成立。详见 `.design/t6-02-card-fix/p01-verification.md`（四证：transcript line607/666/738-739 + 主理人 tasklist 独立取证 PID 32540 7.6→10.6GB 同一 PID） |
| P-02 | 无其他编译任务占用 | ✅ 实测窗口体检：仅 cw-daemon（1GB + 29MB），无 cargo/rustc/callwarden_core，无 >500MB 其他进程 |
| P-03 | 内存窗口可用 | ✅ 同上 |
| P-04 | 旧卡状态未被改动 | ✅ `in_progress / 0-3 (0.00%)`，`cw task superseded` 返回 not superseded |
| P-05 | 修复 commit 已在被测树 | ✅ `a592e29` 与 `ff7314a` 均为当前主仓 HEAD `cdd1fd8` 祖先 |
| P-06 | 独立 worktree + 树外 target | ⏳ 由新卡 #2/#3 开工时落实（不阻塞 supersede） |
| P-07 | 独立身份五元组 | ⏳ 同上 |
| P-08 | 判据已同步 reviewer | ⏳ 同上（新卡 description 已写入 P-01 结论与护栏口径） |
| P-09 | daemon 在案 | ✅ ping ok，三元绑定 1193 / 4baea3ff12c2ea5c / task_db=1 active |

## 结论
旧单因 target 误锚定不可执行、不可验收，新卡以正确方法论承接同一 finding（T6-02）。P-01 关键风险已由主理人只读取证关闭。建议执行 supersede。

## 附：本证据不含任何 cargo test 执行记录
截至本文件生成，本轮 0 次 cargo test / 0 次 cargo build；step#2 实测尚未开始。
