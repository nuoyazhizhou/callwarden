# AC4 证据（人工核验，level=manual）：apply/close 门禁旧 PASS 放行风险 — 冻结分支核对

## 1 头部

| 项 | 值 |
|---|---|
| AC-id | AC4（work order 原文冻结） |
| feature | 隔离环境核对「接受与 apply/close 不会依据旧 PASS 放行」；若需改动其他门禁，保留证据、阻断并单独重规划 |
| 判定 | **PASS（按 AC4 预设分支完成验收动作）** — 见第 7 段判读的风险转出说明 |
| 核验时间 | 2026-12-15T10:21Z |
| dispatch_id | DISP-T-1797288387879-2e7ae880-test-r1 |
| task_id / step | T-1797288387879-2e7ae880 / S-1797288387893-2f573434 |
| 代码版本 | commit `42d09f394e306e482e7add1ed1e3f7fd1851c859`（基线 `499d19cdcabf8f5929d6db39b62f2ed3e9376a8b`） |
| 核验方式 | **执行前冻结的人工方式**：静态读码（本 worktree 42d09f39 版本）+ 与 executor 证据文档逐项核对；不修改被核对象（该文件不在本卡白名单） |

**AC 原文**：在隔离环境核对接受与 apply/close 不会依据旧 PASS 放行。若需改动其他门禁，保留证据、阻断并单独重规划。禁止在原单试写、重复退回或改变角色授权。

## 2 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows 11（MINGW64_NT-10.0-26300 x86_64） |
| rustc / cargo | 1.96.0（工具链由 worktree 根 `rust-toolchain.toml` 钉定） |
| 仓库 HEAD | `42d09f394e306e482e7add1ed1e3f7fd1851c859`（= run_revision） |
| 核验对象 | `rust_ext/src/daemon/task_collab_lifecycle_apply.rs`（994 行，**白名单外、本卡未改动**——`git status` 零漂移复核见 AC1 条件 1） |

## 3 命令原文（可复现的只读核验）

```bash
# 定位门禁函数与调用点
grep -n "require_verdict_or_waiver" C:/git_work/cw-test-t1797288387879/rust_ext/src/daemon/task_collab_lifecycle_apply.rs
# 输出：
# 18:fn require_verdict_or_waiver(
# 183:            require_verdict_or_waiver(&tx, task_id, &current_status, params)?;
# 388:            require_verdict_or_waiver(&tx, task_id, &current_status, params)?;
```

静态读码（Read 工具，42d09f39 版本）核对 `require_verdict_or_waiver` 函数体（18-58 行）与两个调用点上下文；并与 executor 证据文档 `C:/git_work/cw-t1797288387879/evidence/T-1797288387879-2e7ae880/ac4-apply-close-old-pass-risk.md` 逐项比对。

## 4 统计（人工核验项）

| 核对项 | 结果 |
|---|---|
| 函数位置（文档主张 18-58 行） | 一致 |
| 门禁逻辑（文档主张：仅 `COUNT(*) … overall='pass'`，>0 即 `Ok(None)` 放行） | 一致（实读 27-39 行：`SELECT COUNT(*) FROM task_verdict_events WHERE task_id = ?1 AND overall = 'pass'`；37-39 行 `if pass_verdicts > 0 { return Ok(None); }`） |
| 调用点（文档主张 183/388） | 一致（grep 复核：183=apply 路径、388=close 路径） |
| 文档主张「不校验 verdict 轮次 / 不对齐 read_effective_verdicts / 不区分已消费 PASS」 | 一致（函数体无任何 provenance/轮次/整改闭环判断） |
| 该文件本卡零改动 | 一致（`git status --porcelain` 无该文件条目；diff 499d19cd..42d09f39 仅 next_action.rs/next_action_test.rs） |

## 5 必需 nodeid 完成表

不适用——AC4 为冻结的人工核验（level=manual），无自动化 nodeid。本卡相关自动化证据见 AC1–AC3（`next_action` 投影侧：闭环完整旧 PASS → READY/REVIEW；新独立 PASS → ADJUDICATE，均有用例覆盖）。

## 6 关键输出

静态读码关键片段（42d09f39，`task_collab_lifecycle_apply.rs:27-39`，与 executor 文档引用逐字一致）：

```rust
let pass_verdicts: i64 = tx
    .query_row(
        "SELECT COUNT(*) FROM task_verdict_events \
         WHERE task_id = ?1 AND overall = 'pass'",
        params![task_id],
        |r| r.get(0),
    )?;
if pass_verdicts > 0 {
    return Ok(None);   // 有任意历史 pass 即放行，不区分已被裁决退回消费的旧 PASS
}
```

核对结论：**executor 证据文档与 42d09f39 代码现状一致**；风险机理成立——REQ-15 链（旧 PASS 24169 → 24172 裁决退回 → 24180 整改上报 → 24183 交回 reviewer）之后，旧 PASS 行仍以 `overall='pass'` 留在 `task_verdict_events`，任务因整改上报回到 review 态时 `require_verdict_or_waiver` 计数 >0 并放行 apply/close，与 `next_action` 投影侧（READY/REVIEW，要求新一轮评审）**不一致**。

## 7 判读

**两层结论，边界必须分清：**

1. **投影侧（本卡交付）**：`next_action.rs` 的 `pass_verdict_has_completed_remediation` 已保证派工投影不被旧 PASS 遮蔽——闭环完整 → READY/REVIEW；新独立 PASS → ADJUDICATE。自动化证据见 AC1–AC3（全绿）。**「接受（adjudicate）不依据旧 PASS 放行」在投影侧成立。**
2. **门禁侧（本卡不改）**：`task_collab_lifecycle_apply.rs::require_verdict_or_waiver`（apply/close 门禁）确认仍会依据旧 PASS 放行。该风险为 **pre-existing、非本卡引入**（基线 499d19cd 即存在，本卡 diff 未触碰该文件）。按 AC4 明文预设分支「保留证据、阻断并单独重规划」处理：
   - 保留证据：executor 文档 `ac4-apply-close-old-pass-risk.md`（本验收已独立复核其与代码现状一致）+ 本文件第 4/6 段静态核验记录；
   - 阻断并单独重规划：🟡 相邻缺陷转主理人开新治理卡（最小修复方向：计数时排除已被 adjudicator_returned 整改闭环消费的 PASS，可复用本卡同型检测，或改认 `read_effective_verdicts` 当前有效投影）；
   - 不阻断本卡验收（reviewer verdict `V-40f56c9a8b4770fe1322157c` 已按同一分支裁定，findings_count=1 与此对应）。

**六条件（对本人工核验的适用判读）**：

| # | 条件 | 结论 |
|---|---|---|
| 1 | 版本与零漂移 | 满足：核验对象为 worktree 42d09f39 版本，被核文件零漂移，合同/verdict 同版 |
| 2 | required 全部 passed | 不适用（无自动化 required）；人工核对项 5/5 一致（第 4 段） |
| 3 | failures/errors=0 | 不适用；核对无冲突发现 |
| 4 | skipped/xfail=0 | 不适用；核对项无跳过 |
| 5 | deselect 交集 | 不适用（无选集） |
| 6 | rc/collected | 不适用（人工核验）；静态核验命令 rc=0 且可复现 |

**AC4 判定：PASS（按预设分支）**——「核对」动作完成、证据文档与代码现状一致、风险已按冻结分支保留证据并转出单独重规划。**该 PASS 不表示 apply/close 门禁的旧 PASS 放行风险已被修复**：该风险为确认存在的 pre-existing 相邻缺陷（🟡），已转主理人开新治理卡，属转出项而非本卡通过的一部分。

## 8 附件指针

| 附件 | 路径 |
|---|---|
| executor AC4 证据文档（已独立复核） | `C:/git_work/cw-t1797288387879/evidence/T-1797288387879-2e7ae880/ac4-apply-close-old-pass-risk.md` |
| 被核代码（只读参考） | `C:/git_work/cw-test-t1797288387879/rust_ext/src/daemon/task_collab_lifecycle_apply.rs`（18-58 行、183/388 调用点） |
| reviewer verdict 引用（daemon 只读探针） | `V-40f56c9a8b4770fe1322157c`（overall=pass，findings_count=1；inbound_handoff `he-a45f4fadfa49491f08d9c930`） |
