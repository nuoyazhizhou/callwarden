# daemon::workspace 并行测试 hang —— 需求简报（R0）

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R0（需求澄清与现状固定）
- **生成时间**: 2026-11-29 21:05 +0800
- **依据 HEAD**: `e0c1ff3`（`git log --oneline -1` 实读；本文件所有行号与结论以该 commit 为准）
- **上游定位卡**: `T-1795895017560-df957d88`（已 closed，3 个 audit step 全 done）
- **需求编号**: `REQ-GAP`（无既有 REQ 覆盖；关联治理线 REQ-RG 只覆盖资源治理，不含测试 hang）
- **追溯映射唯一落点**: 见 [`task-map.md`](./task-map.md)。本文件不重复映射表。

---

## 1. 问题陈述

`rust_ext` 的 lib 测试套件存在一个**非 CPU、非内存**的并行执行 hang 表征：单个测试普遍挂上 60 秒以上，导致上层（CI / 自动化）在超时后 kill 进程，**测试无法跑完**。

本卡要消除的是这个 hang 表征。**不是死锁**——两次复现最终都 `exit 0` 正常完成，但耗时到了不可用的量级。术语约定见 §6。

## 2. 现状数据（全部由本轮实读原始日志复核，非转述）

| 指标 | 模块级 | 全量 |
|---|---|---|
| 命令 | `cargo test --lib daemon::workspace -- --test-threads=16` | `cargo test --lib`（默认并行，本机 22 逻辑核） |
| 结果行（原文） | `test result: ok. 185 passed; 0 failed; 0 ignored; 0 measured; 2068 filtered out; finished in 3117.12s` | `test result: ok. 2252 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 2690.79s` |
| 收集数 | 2253（185 + 2068 filtered） | 2253（2252 + 1 ignored） |
| 墙钟 | **3117.12s（51.95 min）** | **2690.79s（44.85 min）** |
| libtest「over 60 seconds」行数（实读 grep -c） | **94** | **146** |
| 慢测试分布 | 88 个 `daemon::workspace::tests` + 6 个 `daemon::workspace::migrate_handler_tests` | 同类分布（workspace 模块为主） |
| 崩溃 | 无（0 failed，无 panic/abort，`CARGO_EXIT=0`） | 无 |
| 峰值 / 测试期稳态内存 | — | 552.2MB / 63MB（定位卡实测） |

复核命令与输出（本轮实跑）：

```
grep -c "has been running for over 60 seconds" docs/evidence/t8r01-step0-parallel-repro-run1.log  -> 94
grep -c "has been running for over 60 seconds" docs/evidence/t8r01-step1-full-parallel-run1.log  -> 146
grep -n "test result:" docs/evidence/t8r01-step1-full-parallel-run1.log -> 3705: ok. 2252 passed ... 2690.79s
```

### 2.1 三个必须写进结论的量化事实

**事实 F1 —— 等待，不是计算。**
每测试平均占用 ~19 线程秒（3117.12 × 16 ÷ 185 ≈ 269.6 线程秒/测试，按 16 worker 均摊 19.4 线程秒/测试），而测试本体是毫秒级 CPU 工作。主体墙钟在锁/同步/IO 等待，不在 CPU、不在内存。

**事实 F2 —— 慢的不是个别测试，是整个模块的并行度。**
94/185 = **50.8%** 的模块内测试单测 ≥60s，且覆盖 `tests` 与 `migrate_handler_tests` 两个子模块。这不是「几个慢测试拖后腿」，而是模块级共享串行点。

**事实 F3 —— 两个数据集互相不吻合，模块级运行被额外放大。**
- 模块级：185 测试 / 16 threads → 3117.12s ≈ **0.059 测试/秒**
- 全量：2253 测试 / 22 threads → 2690.79s ≈ **0.837 测试/秒**

全量套件的**每测试吞吐比模块级高 14 倍**，而全量测试数多 12 倍、并行度更高。两次运行相隔约 50 分钟、同一宿主、同一时段（`docs/evidence/t8r01-*` mtime 13:06 与 13:54），因此不是宿主噪声。

这条事实是本卡最重要的方法论输入：
- 它**排除**「每测试固定开销模型」（该模型要求模块级 ~269s/测试、全量 ~26s/测试，两个数据集相差 10 倍，互相矛盾）；
- 它**支持**「共享资源争用模型 + 争用放大」：模块级运行时 16 个 worker 全是 workspace 测试，共享点被持续压满 → 排队/护航（convoy）放大；全量运行时 workspace 测试被 2253 个测试稀释，同一时刻并发压共享点的 worker 少 → 放大减弱。
- 直接推论：**AC 不能用 3117s 作绝对锚**，必须现场重测同 revision 的 fresh baseline（见 `ac-map.md` AC-2 的 self-baseline 规则）。

## 3. 与 `T-1795911337314-9cb49918`（T6-02 泄漏定位卡）的依赖关系

T6-02 的结论文本是「15.88GB 泄漏**未复现**」。该结论**不是**「泄漏不存在」，而是「**被 hang 挡住，看不到**」：该卡的全量运行只执行了 1863 / 2188 个测试，324 个测试在撞上一批 workspace 挂起测试后随进程超时被 kill 而**从未执行**。

> **状态：`confirmed`（原 `assumption` U-05 已结清）**。原件 `docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt`（215,566 B）+ `step2-summary.json`；本轮实跑六条命令一次复现全部四数（详见 `design-gate.md` §3.1a）。比计数更强的铁证：该日志 `grep -c '^test result:'` → **0**（从未产出结果行），`step2-summary.json` 记 `"killed": true` / `"returncode": 1` / `"kill_reason": "test 阶段墙钟 901.3s > 900.0s 上限"`。
>
> 口径陷阱：该轮命令是 `cargo test --lib -- --skip snapshot_state`（收集 **2188**），与本卡要求的全量 `0 filtered out`（收集 **2253**）**差 65 个 snapshot_state 测试**。下游引用时不得混用这两个数。

因此本卡的验收必须显式承载两件事：

1. **不越界**：本卡**不**重新验证泄漏，也**不**对泄漏下任何结论。泄漏复验需另立卡。
2. **产出解锁前提**：本卡必须留下「全量套件跑到 `0 filtered out` 且 `passed == collected`」的完整日志，作为泄漏复验卡的**前置放行证据**。缺这条证据，泄漏卡不得开工。

## 4. 范围

### 4.1 允许范围

- `rust_ext/src/daemon/workspace.rs`（主战场：conn Mutex / 属主探测 / 临时 DB 打开三候选都在此文件）
- `.design/daemon-workspace-test-hang/`（本设计工件）
- `docs/evidence/wshang-step*.md`（本轮新增证据，**不得**修改 `docs/evidence/t8r01-*` 任何原件）

### 4.2 明确排除

- 不改 `docs/evidence/t8r01-*` 原件（已 closed 卡的证据，只读引用）。
- 不动 `server/tools/tools_collab.py`、`tests/test_http_governance_error_cutover.py`、`rust_ext/src/bin/cw_daemon.rs` 等 last-gasp 卡（`T-1795945067436-04adf1c4`）在途改动。
- 不重启 daemon（活体 PID 见派工；`workspace_id=1` / instance `4baea3ff12c2ea5c`）。
- 不做环境级改动作为「修复」（Defender 排除项、RAM disk、`RUST_TEST_THREADS` 全局提档、`#[ignore]` 屏蔽慢测试）——理由见 `design-gate.md` 被否决方案 N4/N5。
- 不重新验证内存泄漏。
- 不改测试断言语义、不减少测试数量、不改测试所覆盖的分支。

## 5. 目标产出

一份**由数据指认主因、再按主因做最小修复**的改动，使得：

- 模块级 185 测试全部通过，**0 个测试单测 ≥60s**；
- 全量 `cargo test --lib` 完整跑完（`0 filtered out`，`passed + ignored == collected`），耗时落到可用量级；
- 无任何测试语义变化（同一测试集、同 0 failed）。

## 6. 术语约定

| 术语 | 本卡定义 | 反面（不是本卡要修的） |
|---|---|---|
| hang | 单测试长时间无进展（≥60s）导致上层超时 kill；进程最终仍可退出 | 死锁、永久阻塞（本卡不修，因为不存在：两次复现均 `exit 0`） |
| 串行点 | 被多个测试线程竞争、且持有时间与测试数同阶的共享资源 | 单纯 CPU 密集、单纯 O(n) 慢算法 |
| 主因 | 归因表中份额 ≥60% 的单一项 | 「三者可能都有」这种不可验收的结论 |

## 7. 未决项

见 `contracts.md` §4（三态登记，唯一落点）。
