# CG-G4F：选择性暂存缺陷导致 HEAD 编译失败的修复

- 任务：`T-1796405799412-8a763c38`
- 关联：CG-G4（`T-1796401970624-14dbbd78`，提交 `4de8a1f`）、CG-D1（`T-1796405071065-f58c3608`，部署）
- 严重度：**P0**（HEAD 在 default features 下不可编译；`cargo test --no-default-features --features sqlite-bundled --lib` 与工作树构建都能通过，因此本地测试未暴露）

## 1. 缺陷

CG-G4 提交 `4de8a1f` 时，工作树含他人未提交漂移，按 hunk 白名单选择性暂存。白名单区间
（`751..805`、`837..860`）漏掉了 `@@ -819,0 +909,5 @@` 这一 hunk——它携带
`exec_git_blame` 的 `let now` / `let rel_paths` / `let owners` 绑定；同时该段被错误地落到了
`exec_codeowners` 尾部。结果：

| 位置 | 现象 |
| ---- | ---- |
| `exec_git_blame` | `E0425: cannot find value owners` / `E0425: cannot find value now` |
| `exec_codeowners` | `E0382: borrow of moved value: files`（`files.iter()` 在 `for ... in files` 之后） |

## 2. 暴露路径

`CG-D1` 部署在**干净 worktree**（`0f83d9a`）用脚本默认 feature 集构建，3 个编译错误直接中断部署：

```
[runtime-refresh] cargo build 失败，exit=101
evidence/20261205-012446-0f83d9ab8ce7-21593b11-build.log
```

干净 worktree 正是 CG-R1-S 脏树门禁要求的正确路径——它把「提交态不可编译」暴露出来，
而不是把 145 项未提交漂移编进生产。

## 3. 修复方式

以 HEAD blob 为基线，只做两处最小文本修补，再用 `git update-index --cacheinfo` 落到 index
（**不触碰工作树**，避免把他人漂移吸进提交）：

1. `exec_git_blame`：`let mut attributed = 0usize;` 之后补回 5 行
   （`let now` + CG-G4 注释 + `rel_paths` + `owners` + `.map_err`）；
2. `exec_codeowners`：删除误插的 4 行同名块。

提交：`49ca6d6`（`[CG-G4F]`），净 +5 / -4 行，不含任何 drift。

## 4. 验收

| 检查 | 结果 |
| ---- | ---- |
| index diff 形状 | `+5`（blame）/ `-4`（codeowners），无其他 hunk |
| 修复后干净 worktree 状态 | `git status --porcelain` = 0 项 |
| 默认 feature 集构建 | 由 CG-D1 重新部署验证（见 `cg-d1-runtime-deploy.md`） |
| 工作树（含漂移）版本 | 不修改，仍为他人负责的在途状态 |

## 5. 教训（待沉淀为规则候选）

按 hunk 白名单暂存时，**必须以「提交后 HEAD 能编译」为门禁**，而不是「工作树能编译」。
具体做法：暂存完成后在临时干净 worktree 执行一次默认 feature 构建/检查，再 push/部署。
本系列 CG-G3/G4/G5 的单测与 release 体积测量都基于工作树，无法发现该类缺陷。
