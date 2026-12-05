# CG-G6J-2：`worktree_diff` 相似度重命名 + gix/git 分值对拍

- 任务：`T-1796469580795-cd1c05cc`
- 执行者：`trae-executor / inst-1793414579172-exec / sess-cg-g6j-20261205`
- 代码提交：`27e4832`
- 部署 runtime：`20261205-202934-27e48328efd9-93e588fe`
- 二进制：`cw-daemon.exe sha256 = 8ffdda05f20db160604788346ead3d798f5e15bce8f5e897d0b39ac1e892feea`
  （daemon PID 28580；上一 runtime `20261205-192553` 为 `b78d84ae…`）

## 1. 背景

CG-G6I 的 `worktree_diff` 只做**精确重命名**配对（删除项与新增项内容逐字节一致，
`R100`）。已暂存（`git add`）但内容有改动的重命名会退化为 `D` + `A` 两行，与
`git diff HEAD -M` 的 `R<score>` 不一致。CG-G6J-2 补上相似度配对与分值输出。

## 2. 契约变化

| 位置 | 变化 | 兼容性 |
| --- | --- | --- |
| `git_repo::WorktreeDiffEntry` | 新增 `score: Option<u32>`（仅 `R`；精确 100、相似 50-99） | Rust 内部结构 |
| `git.worktree_diff` RPC | `R` 条目在 `old_path` 之后追加可选 `score`；非重命名条目字节不变 | 向后兼容（新增可选字段） |
| `hash` 指纹 | **不变**：仍只序列化 `path/status/old_oid/new_sha256`（R 追加 `old_path`），`score` 不入指纹 | 指纹口径零漂移 |

## 3. 算法（与 gix rewrite tracker 同族）

1. 先做精确配对（内容逐字节相等，空文件跳过），记 `R100`；
2. 对剩余 `D`/`A` 候选计算行级相似度：

   ```
   input   = InternedInput::new(old_bytes, new_bytes)   // 按 \n 切行
   diff    = Diff::compute(Algorithm::Histogram, &input)
   removed = Σ hunk 删除侧行字节数
   score   = round((old_len - removed) / max(old_len, new_len) * 100)
   ```

   该公式与算法直接复刻本地依赖 `gix-diff 0.70 src/rewrites/tracker.rs`
   （`diff::removed_bytes` + `similarity`），并核对 `gix-diff 0.70` 的
   `Rewrites::default() = { percentage: 0.5, limit: 1000, track_empty: false }`。
3. 过滤：空内容 / 二进制（NUL）候选跳过；候选对数 `D×A > 1000` 时整体跳过
   （与 git `diff.renameLimit` 超限退化为 `D+A` 一致）；
4. 配对顺序：全局按 `score` 降序贪心，同分按 `(新路径, 旧路径)` 升序，
   同一输入多次调用结果字节稳定；
5. `git.status` 仍保持 `--no-renames`，本卡不改 status 指纹口径。

## 4. 验证

### 4.1 单测（真实 git 子进程对拍）

```
cargo test --no-default-features --features sqlite-bundled --lib git_
→ 68 passed（基线 66 + 新增 2）

全量 lib → 2801 passed / 4 failed
（4 项为 CG-G6J 之前既有失败，0.76s 内定点复现：
  daemon::route_matrix::tests::test_coverage_is_248、
  daemon::route_matrix::tests::test_meta_tools_length、
  daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard、
  daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance）
```

新增用例：

- `worktree_diff_detects_similar_staged_rename_with_score`：`git mv` + 改 2/20 行 +
  `git add -A` → 单条 `R`、`old_path` 正确、`score ∈ [50,99)`；与
  `git diff --name-status HEAD -M` 配对一致且 git 侧不是 `R100`；两次调用 hash 稳定。
- `worktree_diff_similar_rename_multi_candidate_is_deterministic`：两个候选共享 18/20 行、
  同时过阈值 → 全局贪心选相似度更高者，两次调用条目完全相等。

### 4.2 部署后真实工作区对拍

脚本：`$TEMP/cg_g6j_worktree_real.py`（对 `docs/agent-lessons.md` 做临时
`git mv` + 追加约 10% 字节内容 + `git add -A`，finally 中 reset/checkout/删探针并
断言工作区干净）。

| 检查 | 结果 |
| --- | --- |
| worktree_diff 识别重命名 | 是（单条 `R`，无残留 D/A） |
| `old_path` | `docs/agent-lessons.md` |
| `score` | `91`（git `git diff HEAD --name-status -M` = `R090`，差 +1） |
| hash 稳定 | 是（两次调用同值） |
| 工作区恢复 | `git status --porcelain -uall` 为空 |
| 干净工作区基线 | `git.worktree_diff {base:HEAD}` → `count=0`，hash `sha256:4f53cda1…` |

### 4.3 gix 与 git 的分值/配对差异量化

**配对决策**（真实仓库历史，见 `cg-g6j-log-porcelain.md` §4.2）：callwarden 全 ref
2,281 提交中 8 个重命名提交、51 个重命名对，gix `name_status` 与
`git diff --name-status -M` 的配对数 **100% 一致**，全量 name-status **100% 一致**。

**分值差异**：

| 样本 | 数量 | 完全相同 | 差 ≤1 | 最大绝对差 |
| --- | --- | --- | --- | --- |
| name_status（历史提交） | 51 对 | 50（98.04%） | 51（100%） | 1 |
| worktree_diff（真实工作区探针） | 1 对 | 0 | 1 | 1 |

根因：gix（含本实现）对 `similarity * 100` 做 **四舍五入**，git `diffcore` 对
分值做**截断**；两者对同一对文件最多差 1 分。因此存在边界个例：git 判 49% 的配对
在 callwarden 侧可能为 50（按 R 处理），反之 99.6% 的配对两侧都可能报 100。
本卡刻意选择与 gix / `git.name_status` 同族口径，保证同一仓库内两个 RPC 的分值
语义一致；不以逐分对齐 git 为目标。

**多候选差异**：git 逐目标选最高分并用文件名提示打破平局；本实现是全局高分优先
贪心（同分按路径序）。两者在「两个候选同分且都能过阈值」时可能选择不同源路径。
该场景已用真实 git 夹具验证确定性（同输入同输出），但未承诺与 git 的选择完全相同。

## 5. 已知偏差与边界

1. **不做 textconv / attributes**：相似度直接基于 blob 原始字节；git 会按
   `.gitattributes` 应用 textconv 后再比。带 textconv 的二进制/文档重命名可能
   在本实现中因 binary 跳过而退化为 `D+A`。
2. **二进制 / 空文件不参与相似配对**：与 gix `track_empty=false` 一致；二进制仅
   精确配对（git 对二进制同样只按 oid 精确识别）。
3. **rename limit**：候选对数 > 1000 时整体跳过相似配对（git 同行为），此时
   重命名退化为 `D+A`。
4. **仅覆盖已跟踪文件**：纯工作树 `mv`（新路径 untracked）不参与配对，与
   `git diff HEAD` 一致。
5. **score 不进 hash**：指纹只覆盖路径/状态/oid/内容 sha；分值调整不会引起
   `task_snapshot` 的 dirty 指纹变化（预期行为）。
6. **round vs truncate**：见 §4.3，最多 1 分差与 49/50 边界个例。

## 6. 行数门禁说明

`rust_ext/src/daemon/git_repo.rs` 本卡完成后 **3099 行**（CG-G6J-1 后 2921，
本卡 +178），已越过 `docs/agent-lessons.md` §6.8 的 **3000 行灾难线**。
按规则「>3000 行必须立独立技术债任务」，已创建
`T-1796474504501-30dd8620`（技术债：git_repo.rs 拆分 history / worktree-diff / tests，
白名单含 `git_repo_history.rs`、`git_repo_diff.rs`、`mod.rs`，验收要求单文件 <1500 行、
RPC 响应字节不变）。本卡不夹带大范围移动，避免语义改动与结构重排混在一起。
