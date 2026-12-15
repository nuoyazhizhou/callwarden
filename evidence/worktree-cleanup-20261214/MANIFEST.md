# Worktree 清理治理产物归档（2026-12-14）

来源：A-2～A-8 共 7 个已并入 master 的 run worktree。这些 untracked 治理证据从未 git add，不会随分支合并进 master，故归档至此以真正入库。

排除：构建产物（cw_t11_target/ 下 .o/.rlib/.rmeta/.d/.timestamp 及各类 .lock）、已在 master 出现的文件。

| 来源 | worktree | 分支 | HEAD | 归档文件数 |
|---|---|---|---|---|
| A-2 | `C:/git_work/callwarden-worker/runs/adr-fix-f1` | `run/adr-fix-f1` | `8aa3c613` | 1 |
| A-3 | `C:/git_work/callwarden-worker/runs/adr-fix-f2` | `run/adr-fix-f2` | `dc57b156` | 1 |
| A-4 | `C:/git_work/callwarden-worker/runs/adr-s0-task1` | `run/adr-s0-task1` | `aca96073` | 2 |
| A-5 | `C:/git_work/callwarden-worker/runs/adr-s1-task1` | `run/adr-s1-task1` | `bcb7b2b5` | 5 |
| A-6 | `C:/git_work/callwarden-worker/runs/impl-t3-status-43681c00` | `impl/t3-status-projection` | `68e57a41` | 0 |
| A-7 | `C:/git_work/callwarden-worker/runs/preq-t6-integration` | `run/preq-t6-integration` | `99cc7167` | 32 |
| A-8 | `C:/git_work/callwarden-worker/runs/t10fix-s1-48202e98` | `run/t10fix-s1-48202e98` | `c03f8934` | 0 |

**合计归档 41 个文件**。

归档文件均经 sha256 校验；原 worktree 删除后可从此处追溯。
