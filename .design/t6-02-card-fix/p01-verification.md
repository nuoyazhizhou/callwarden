# P-01 核验记录：15.88GB 递增口径（主理人门禁取证）

- 核验人: 钟守一（主理人）
- 核验对象: planner 在 `task-map.md` 标出的最大风险 P-01 —— 「15.88GB 递增到底是单进程内增长还是跨进程采样污染」
- 核验方式: 只读取证，不 spawn worker、不跑测试、不建单、不 supersede
- 证据源: 本会话 transcript 原文（s2-b 三条原始回报）+ T10 worktree 落盘 manifest + 主理人当时独立 tasklist 取证
- 依据 HEAD: ff7314abd28b1dbd6fb41d2a63b9dc144c7ee06e

## 结论先行

**P-01 是伪风险，可关闭。** planner 把两个不同来源的数字混为一谈：

| 数字 | 真实来源 | 口径 | 是否被污染 |
|------|---------|------|-----------|
| 9.40GB | 旧看门狗 `tmp_watchdog_runner.py` 峰值 | tasklist **全局求和**（系统内所有 cargo/rustc/callwarden_core RSS 相加） | ✅ 是 —— 被并行 T6 进程污染 |
| 15.88GB | T6 测试二进制 **单个 PID** 的 Working Set | PID 定向查询（非全局求和） | ❌ 否 —— 是单进程真实递增 |

planner 担心「若 15.88GB 是跨进程采样污染，则『T6 另有独立未修病灶』前提动摇」——这个前提不成立，因为 15.88GB 从来就不是全局求和口径。

## 原始证据（transcript 原文摘录，逐条可复核）

### 证据 1 —— s2-b 第 1 条回报（transcript line 607，2026-11-29 凌晨）
> 「看门狗脚本 tmp_watchdog_runner.py 统计的是【全局】所有 cargo/rustc/callwarden_core 进程 RSS 总和（tasklist 采样）。运行期间系统里有并行的 T6 线测试进程：**PID 32540** = .../cw_t6_target/debug/deps/callwarden_core-*.exe --skip snapshot_state，其 **RSS 从 936MB 涨至 7.6GB 且仍在增长**。9.40GB 峰值大部分应是它贡献的。」

→ 明确区分：9.40GB = 全局求和；936MB→7.6GB = **PID 32540 单进程** RSS。

### 证据 2 —— s2-b 第 2 条回报（transcript line 666）
> 「T6 测试进程（cw_t6_target，--skip snapshot_state）已涨到 **15.3GB**……当前系统进程：仅剩 T6 线进程树（cargo 30068→cargo 17552→**callwarden_core PID 18964，RSS 15.3GB 仍在增长**）。」

→ 15.3GB 明确挂在**单个 PID 18964** 名下，是进程树里测试二进制自身的 RSS。

### 证据 3 —— s2-b 最终回报（transcript line 738/739）
> 「旧看门狗脚本全局采样（统计系统所有 cargo/rustc/callwarden_core RSS 总和）会被并行任务污染——本轮实测 T6 线测试进程（cw_t6_target, --skip snapshot_state）**独立泄漏 936MB→15.88GB 后退出**，我第一次跑报的 9.40GB 峰值即被其污染。」

→ 同一条消息里**并列陈述两个口径**：9.40GB 被污染 vs 936MB→15.88GB 独立泄漏。二者不是一回事。

### 证据 4 —— 主理人当时独立取证（tasklist //FI "PID eq 32540"，本会话原文）
- PID 32540 内存从 **7.6GB 涨到 10.6GB**（同一 PID，多次采样）→ 单进程内递增的直接铁证。
- 后续 T6 进程树：callwarden_core PID 18964（9.1GB）+ 父 cargo ×2，终止前持续增长 → 主理人据此判定环境灾害并终止（有父进程取证链，符合新纪律三态判定）。

## 判定

1. **单进程内递增：坐实。** PID 32540 同一进程 7.6GB→10.6GB 由主理人独立取证（证据 4），s2-b 的 PID 32540（936MB→7.6GB）与 PID 18964（9.1→15.3GB）与之互相印证。不是「多个进程轮流被加总」。
2. **跨进程采样污染：仅存在于 9.40GB / 21.1GB 这类全局求和数字**，不影响 15.88GB 的单进程口径。
3. **诚实边界（不掩盖）**：15.88GB 这个确切峰值数字是 s2-b 单方在进程退出前报的；主理人独立取证覆盖到 9.1–10.6GB 区间，未独立复核到 15.88GB 这一具体值。但「单进程真递增」这一定性有独立证据支撑，不依赖 15.88 的精确值。

## 对修正卡与 supersede 的影响

- ✅ 「T6 另有独立未修病灶」的前提**成立**：T10 修复（a592e29）后其测试期 RSS 仅 0.12GB（精确 PID 树采样），而 T6 在 `--skip snapshot_state` 下仍有单进程递增——已修之源不能解释仍在的泄漏。
- ✅ supersede 的九条前置中，**P-01（口径核实）可标记为 resolved**，理由与 S3 判读无需重写。
- ⚠️ 保留 planner 的正确部分：S3 实测必须继续用**精确 PID 树采样、禁全局求和**——本核验恰好证明全局口径会制造 9.40GB 这种假峰值，污染 reviewer 判读。
- 前置条件现状（本次顺带只读体检）：P-04 旧卡 `in_progress / 0/3` 未变 ✓；P-05 a592e29 已在主仓 HEAD 祖先链 ✓；P-09 daemon ping ok ✓；P-02 两个 cargo 进程内存仅 15/26MB（编译早期，非灾害）；P-03/P-06/P-07/P-08 待建单/实测时落实。

## 待用户拍板

P-01 已关。是否进入下一步（建修正卡 + supersede 旧单），由主理人在用户确认后按治理链执行；本核验不建单、不 supersede、不实测。
