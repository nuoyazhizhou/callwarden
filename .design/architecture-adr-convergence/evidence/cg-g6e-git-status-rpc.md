# CG-G6E：daemon `git.status` RPC（gix 进程内工作区状态）

- 任务：`T-1796453071147-d961ac00`
- 前置：CG-G6D（`T-1796449205970-eae4499c`，已 closed，提供
  `daemon::graph_store::overlay::worktree_status`）。
- 边界：只新增只读 RPC 与路由；**不切换**任何 Python 消费方（属 CG-G6F），
  不新增 gix feature，不改 `git_repo.rs`，不动 `TOOL_ROUTES`/MCP 工具表，不改 schema。
- 允许路径：`rust_ext/src/daemon/snapshot_state.rs`、`rust_ext/src/daemon/dispatch.rs`、本证据文件。

## 1. 路由与 ACL

| 项 | 内容 |
| --- | --- |
| 分发表 | `dispatch.rs`：`"git.status" => state.handle_git_status(peer, params)`，紧邻 CG-G6B 的 `git.numstat` / `git.changed_lines` |
| trait 默认 | `DaemonHandler::handle_git_status` 默认返回 `method_not_found("git.status")`（fail-closed；未装配的实现类不会静默成功） |
| ACL | 复用 `git_workspace_root(&registry, peer, params)`：`require_str_param(workspace_instance_id)` → `owned_workspace(peer.uid, instance)` → 读 `client_view_root`（空则 500） |
| 未注册位置 | `git.*` 为 daemon 内部 RPC，不进 `TOOL_ROUTES`，`route_matrix` 计数不变（既有 `test_coverage_is_248` 失败与本卡无关） |

## 2. 返回 schema

```json
{
  "entries": [
    {"path": "a.txt", "xy": " M", "index": null, "worktree": "M", "untracked": false},
    {"path": "b.txt", "xy": "??", "index": null, "worktree": null, "untracked": true}
  ],
  "porcelain_lines": [" M a.txt", "?? b.txt"],
  "count": 2
}
```

- `entries`：结构化条目；`xy` 为 porcelain v1 的 `X`/`Y` 两字符（未跟踪恒 `??`），
  `index`/`worktree` 单字符或 `null`；
- `porcelain_lines`：`XY <path>` 文本，供消费方按现有 porcelain v1 口径做 hash；
- `count`：条目数；
- 顺序：`worktree_status` 的路径字典序（`BTreeMap`），同一工作区状态下字节稳定。

## 3. 失败映射（fail-closed，不降级为空列表）

| 场景 | 错误码 | 来源 |
| --- | --- | --- |
| 目标路径不是 git 仓库 | `E_GIT_REPO_NOT_FOUND` | `git_repo::open_repo` → `GitRepoError::NotFound` |
| 仓库存在但不可解析 | `E_GIT_REPO_CORRUPT` | `GitRepoError::Corrupt` |
| bare 仓库（无工作树） | `invalid_params` | handler 防御分支（正常不可达，见披露 3） |
| gix status / IO 失败 | `E_OVERLAY_FAILED` | `overlay_error_to_rpc`（保留 `OverlayError.code` 与 message） |
| 缺 `workspace_instance_id` | `invalid_params` | 既有 `require_str_param` |
| workspace 不属于调用方 | `workspace_forbidden` | 既有 `owned_workspace` |
| workspace 不存在 | `workspace_not_found` | 既有 `owned_workspace` |

## 4. 语义对齐

- 状态集合语义由 CG-G6D 的 `worktree_status` 定义，已与
  `git status --porcelain=v1 -z --untracked-files=all` 逐行对拍（见
  [cg-g6d-gix-status.md](cg-g6d-gix-status.md) §4）；
- 本卡只做投影，不新增状态判定逻辑：`handle_git_status` = ACL 解析 + 形态归类 +
  `worktree_status` + JSON 投影。

## 5. 验收命令与结果

| 命令 | 结果 |
| --- | --- |
| `cargo test --no-default-features --features sqlite-bundled --lib git_status` | ✅ 3 passed |
| `cargo test --no-default-features --features sqlite-bundled --lib daemon::` | ✅ 2294 passed / 4 failed（与本卡前基线同集）/ 1 ignored |
| `cargo build --release --bin cw-daemon` | 见 §6 |

新增单测：

1. `test_git_status_returns_sorted_entries_and_porcelain_lines`
   —— 真实 git 仓库（init + 提交 + 改一个已跟踪文件 + 新增未跟踪文件）注册后调用
   `git.status`，断言 `count=2`、`porcelain_lines=[" M a.txt","?? b.txt"]`、
   `entries[0].xy=" M"`（`index=null`、`worktree="M"`）、`entries[1].untracked=true`；
2. `test_git_status_non_git_root_fails_closed` —— 普通目录注册后返回
   `E_GIT_REPO_NOT_FOUND`；
3. `test_git_status_bare_repo_rejected_upstream` —— bare 仓库在 `workspace.register`
   前置探测即被拒（`E_GIT_PROBE_FAILED`）。

4 项既有失败（与本卡无关，基线同集）：
`graph_model_migration::compare_uses_governance_baseline_and_tolerance`、
`route_matrix::test_coverage_is_248`、`route_matrix::test_meta_tools_length`、
`task_collab::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard`。

## 6. 体积

| 阶段 | 基线二进制 | 被测二进制 | 增量 | 门禁 |
| --- | --- | --- | --- | --- |
| CG-G6E（同命令 `cargo build --release --bin cw-daemon`） | 55,939,072 B（CG-G6D 产物） | 55,950,848 B | **+11,776 B（+0.021%）** | ≤ +3MB ✅ |

无依赖变更（`Cargo.toml`/`Cargo.lock` 未改），增量全部来自 handler/路由/测试代码本身；
构建耗时 12m32s（LTO 全量链接），2 个既有 warning。

## 7. 披露与遗留

1. **Python 尚未切换**：`db/db_bootstrap.py::_compute_git_status_hash` 与
   `_get_git_status_porcelain` 仍起 `git status` 子进程；本卡只提供 RPC，
   切换与 hash 口径决策属 CG-G6F。
2. **`porcelain_lines` 与 git 原文的非等价点**：重命名场景 git 原文为
   `R  old -> new`，本 RPC 只给新路径；`core.quotePath` 对非 ASCII 路径的引号转义
   也不复刻。若 G6F 直接对 `porcelain_lines` 做 hash，需接受这些场景的 hash 变化，
   或改为对 `entries` 结构化字段做规范序列化后再 hash。
3. **bare 分支为防御**：`workspace.register` 的前置探测已拒绝裸仓库
   （`E_GIT_PROBE_FAILED: 裸仓库没有工作树`），handler 内的 `invalid_params`
   仅覆盖 registry 中残留过期绑定/根目录事后变为 bare 的情况。
4. **单次调用两次打开仓库**：`git_repo::open_repo`（形态归类 + 错误码保真）与
   `worktree_status` 内部的 `gix::discover` 各一次；均为进程内只读，无子进程，
   相较原 `git status` 子进程成本可忽略。若后续追求极限，可让 `worktree_status`
   接受已打开的 `Repository`。
