# CG-G2：daemon 只读 git 探针切到进程内 `git_repo`（gix）—— 交付证据

- 任务：`T-1796397355504-8a4c48e8`
- 前置：CG-G1（`T-1796383494628-4db27cd8`，引入 gix + `git_repo` 零调用点）、CG-R1（`T-1796390706256-64385a3c`，rustc 1.96.0 + 解 MSRV pin）
- 规格：`.design/architecture-adr-convergence/codegraph-cutover-plan.md` 的 CG-G 系列；CG-G1 证据 §5.3 要求“gix 首次接线后的体积/RSS 单独取证”
- 目标：把 daemon 侧**元数据类**只读 git 探测从「起 `git` 子进程」换成进程内 gix API，消除 Windows 控制台宿主派生、去掉对 git 可执行文件的部分硬依赖

## 1. 调用点清点与归属（先划边界，再动手）

对 `rust_ext/src/daemon/**` 全量清点只读 git 调用点，按能力分档：

| # | 位置 | 旧调用 | 能力档 | 本卡处理 |
| - | ---- | ------ | ------ | -------- |
| 1 | `identity/git_probe.rs::probe_git` | `rev-parse`（5 个 flag）+ `rev-parse --verify HEAD` + `symbolic-ref` + `config --get` | 元数据 | **替换** |
| 2 | `diagnostics/workspace_distribution.rs::probe_repo` | `rev-parse --show-toplevel --git-common-dir` | 元数据 | **替换** |
| 3 | `query_compat_handlers.rs::handle_bootstrap_status`（旧客户端回退） | `rev-parse HEAD` | 元数据 | **替换** |
| 4 | `query_compat_handlers.rs::dash_overview_git` | `rev-parse -C <root> HEAD` | 元数据 | **替换** |
| 5 | `http_server.rs::current_git_commit` | `rev-parse HEAD`（进程 cwd） | 元数据 | **替换** |
| 6 | `graph_store/snapshot_git.rs` | `rev-parse ^{tree}`、`--show-object-format`、`ls-tree`、`cat-file --batch` | **对象内容** | 留 CG-G3 |
| 7 | `job_runner.rs::exec_git_history` | `git log --format --name-status` | **历史** | 留 CG-G4 |
| 8 | `job_runner.rs` blame（逐文件） | `git log -1 --format -- <path>` | **历史** | 留 CG-G4 |
| 9 | `semgrep_handlers.rs::git_diff_changed` | `git diff --name-only base...head` | **diff** | 留 CG-G4 |

> 6–9 需要对象/提交图/diff 能力，gix 侧要新增 feature（`blob-diff`/`revision-walk` 等）并重做体积评估，属于独立 ownership，本卡不碰。
>
> 其余 `Command::new("git")` 命中（`git_repo.rs`、`identity/register_workspace.rs`、`graph_store/{overlay,view_api,workspace_view,snapshot_git}.rs`、`workspace.rs`）全部位于 `#[cfg(test)]` 夹具，生产路径不派生 git；本卡未改动它们。

## 2. `git_repo` 能力扩展（`rust_ext/src/daemon/git_repo.rs`）

`GitRepoInfo` 由 CG-G1 的 4 字段扩到 9 字段，一次 `gix::discover` 取齐：

| 字段 | 来源 | 对应旧 git 命令 |
| ---- | ---- | --------------- |
| `shape` / `toplevel` / `common_dir` / `head_oid` | CG-G1 既有 | `--show-toplevel` / `--git-common-dir` / `rev-parse HEAD` |
| `git_dir` | `repo.git_dir()` | `rev-parse --absolute-git-dir` |
| `head_ref` | `head.referent_name()` | `symbolic-ref -q HEAD` |
| `object_format` | `repo.object_hash()` | `rev-parse --show-object-format` |
| `origin_url` | `config_snapshot().string("remote.origin.url")` | `config --get remote.origin.url` |
| `superproject` | gitdir 布局推导 + 父仓 `submodule.<name>.url` 校验 | `rev-parse --show-superproject-working-tree` |

### 2.1 `superproject` 为什么不能直接调 API

gix 0.90 的 `Repository` **没有** superproject/submodule 访问面（`gix-submodule` 不在依赖图）。本卡按 git 的 gitdir 布局规则自己推导，不读 `.gitmodules`：

1. 子模块 gitdir 形如 `<super>/.git/modules/<name>`，嵌套为 `<super>/.git/modules/<a>/modules/<b>`；
2. `worktree_of_git_dir()` 递归还原：`.../.git` → 父目录；`.../.git/modules/<name>` → 父仓工作树 + `<name>`；`.git/worktrees/<name>`（linked worktree）**不匹配** ⇒ `None`；
3. 父工作树必须存在，且父仓 config 中登记 `submodule.<name>.url`（对齐 git 的“已登记才算 superproject”语义）。

等价性由真实子模块夹具对照 `git rev-parse --show-superproject-working-tree` 验证（见 §4 `submodule_reports_superproject_like_git`）。

### 2.2 Cargo feature 变更

`rust_ext/Cargo.toml`：`gix` 增加 `sha256` 特性。

原因：旧实现直接回传 `--show-object-format` 的字符串（`sha1`/`sha256`）；若只开 `sha1`，`objectFormat=sha256` 的仓库会打不开 ⇒ 被误判成 `E_GIT_REPO_CORRUPT`，从而 fail-closed 拒绝登记。开 `sha256` 保持旧语义。成本可忽略（见 §5）。

## 3. 逐点替换与语义保持

| # | 替换后 | 保留的语义 |
| - | ------ | ---------- |
| 1 | `git_repo::open_repo` → `GitProbe` | 非仓库仍返回全 `None`（唯一允许“全 NULL”的失败）；**裸仓库仍返回 `E_GIT_PROBE_FAILED`**（旧实现 `--show-toplevel` 退出码 128，实测确认）；所有路径仍过 `canonicalize_root` |
| 2 | `git_repo::open_repo` → `RepoProbe` | 诊断路径原有的“探测失败静默降级为全 `None`”不变 |
| 3 | `git_repo::head_oid` | 仍先判 `<root>/.git` 是否为目录；失败静默留空 |
| 4 | `git_repo::head_oid` | 失败 ⇒ `is_git=false`、`db_stale` 判定不变 |
| 5 | `git_repo::head_oid`（进程 cwd） | 失败 / 空仓库仍回落 `"unknown"` |

删除的代码：`subprocess::git()` 调用 5 处、`run_git`、`is_not_a_repository`、`canonicalize_opt`、`rev_parse_head_commit`、`symbolic_ref_head`、`remote_origin_url`、`canonical_join`，以及只服务于子进程 stderr 分档的 `NOT_A_REPOSITORY_MARKER` 与对应用例。

替换后 daemon 侧剩余 `subprocess::git()` 仅 5 处（表 6–9，其中 snapshot_git 两处），全部为已声明排除项。

## 4. 验收：单元测试

| 命令 | 结果 |
| ---- | ---- |
| `cargo test --no-default-features --features sqlite-bundled --lib daemon::git_repo` | **14 passed / 0 failed** |
| `... --lib daemon::identity` | **50 passed / 0 failed** |
| `... --lib daemon::identity::git_probe` | **7 passed / 0 failed** |
| `... --lib daemon::diagnostics::workspace_distribution` | **9 passed / 0 failed** |
| `... --lib daemon::query_compat_handlers` | **31 passed / 0 failed** |
| `cargo check --no-default-features --features sqlite-bundled --lib` | 通过（无 error） |

新增用例与验收项映射：

| 验收项 | 用例 |
| ------ | ---- |
| 七类元数据与 git 逐项相等（toplevel/common_dir/git_dir/HEAD/HEAD ref/format/origin） | `metadata_matches_git_plumbing` |
| detached HEAD 无 ref | `detached_head_has_no_ref` |
| 未出生分支仍返回 `refs/heads/*`（对齐 `symbolic-ref -q`） | `unborn_branch_still_reports_head_ref` |
| 无 remote ⇒ `origin_url = None` | `no_remote_means_no_origin_url` |
| 子模块 superproject 与 git 相等；父仓自身为 `None` | `submodule_reports_superproject_like_git` |
| 嵌套子模块 gitdir 逐层还原；linked worktree ⇒ `None` | `worktree_of_git_dir_handles_nested_submodules` |
| `probe_git` 全字段映射 + 非仓库/裸仓库分档 | `probe_temp_repo_maps_all_metadata_fields`、`probe_bare_repo_fails_closed`、`probe_non_git_dir_is_plain` |

### 4.1 全量 `--lib` 的既存失败（非本卡引入，如实记录）

`cargo test --lib` 全量跑未在本卡时限内结束（10 分钟超时后终止），已出现的失败逐项归因，**均与本卡改动的 5 个文件无调用关系**：

| 失败用例 | 实测差异 | 归因 |
| -------- | -------- | ---- |
| `daemon::route_matrix::tests::test_coverage_is_248`、`test_meta_tools_length` | `TOOL_ROUTES.len()` 实测 **257**，断言 248 | 工作树里他人未提交的路由新增漂移；本卡未改任何路由 |
| `daemon::config::tests::test_default_config_paths` | 单独运行 **通过** | 全量并发时进程级 env 被其它用例改写（测试隔离问题） |
| `daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance` | `within_tolerance` 期望 `false` 实得 `true` | 该文件无任何 git 探测标识符（`git_repo|git_probe|identify_repo|head_oid` 零命中） |
| `daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard` | 期望 `E_HANDOFF_STEP_REQUIRED` 但调用成功 | 治理 handoff 语义漂移，与 git 探测无关 |

## 5. 体积 / 内存 / 依赖去重

### 5.1 release 产物体积

命令（与本仓既有口径一致）：

```powershell
cd rust_ext
cargo build --release --no-default-features --features sqlite-bundled --bin cw-daemon
```

| 指标 | 值 |
| ---- | -- |
| 卡前本机构建产物（`target/release/cw-daemon.exe`，未含本卡改动） | 51,247,104 字节 |
| CG-R1 记录的 1.96.0 产物 | 51,237,888 字节 |
| 本卡产物 | **52,512,768 字节**（构建耗时 9m40s，2 warnings） |
| 净增（对比卡前本机产物） | **+1,265,664 字节 ≈ +1.21 MiB（+2.47%）** |
| 净增（对比 CG-R1 记录） | +1,274,880 字节 ≈ +1.22 MiB（+2.49%） |

结论：落在 CG-G1 §5.2 的边际估算（+1.47 MiB）附近且**略低**，通过“净增 ≤ +3 MB”门禁。

口径披露（重要）：本次构建使用的是**含他人未提交漂移的工作树**（如 `route_matrix` 实测 257 条路由、`http_server.rs`/`query_compat_handlers.rs` 有第三方改动）。因此这 +1.21 MiB 不是“纯粹 gix 接线”的边际，而是“漂移 + 本卡改动”的合计；纯 gix 边际仍以 CG-G1 §5.2 的独立探针（+1.47 MiB）为准。本卡提交只包含自己的 hunk（见 §7），不吸收漂移。

### 5.2 gix 真正接线后的依赖去重（CG-R1 遗留疑点的实测结论）

CG-R1 证据 §2.2 担心“接线后 `parking_lot 0.13` 与 `0.12.5` 两套并存、重复付体积”。实测：

```text
cargo tree --no-default-features --features sqlite-bundled -e normal -i parking_lot@0.13.0
→ warning: nothing to print.
```

即 **`parking_lot 0.13` 链未参与本 feature 组合的构建**（`gix-parallel` 的 `parallel` 特性未开，仍复用 `parking_lot 0.12.5`）。该疑点在本卡接线后**未兑现**，无需为此改本 crate 的 `parking_lot` 版本。

### 5.3 内存与 Windows 控制台

- 本卡**不部署 runtime**（原因见 §6），因此“部署后 daemon 稳态 RSS 前后对比”与“conhost/OpenConsole 进程集合差集”两项实测留给部署卡；
- 构造性结论（非抽样）：替换只是把 5 处 `CreateProcess` 换成同进程内的库调用，不新增常驻线程/连接；常驻内存增量仅为 gix 代码页的按需载入，CG-G1 §5.2 的独立探针测得边际峰值 RSS **+3.85 MB**、边际体积 **+1.47 MiB**；
- 单位收益：每替换一次探测即少一次 `git.exe`（Windows 上通常还伴随 `conhost.exe`/`OpenConsole.exe`）的创建、加载与杀软扫描。

## 6. 未部署说明（为什么本卡不切 runtime）

| 阻塞项 | 事实 |
| ------ | ---- |
| `CG-R1-D`（`T-1796393867020-50704040`）仍在 `review` | 1.96.0 构建曾成功部署，但新二进制开始生效 `daemon.json` 的 `task_db_path=governance.db`，触发 ADR-S3 在途切库（workspace #1→#36），`cw task` 读面全挂，已按用户裁决回滚；现 runtime 为 1.93.1 构建 |
| 工作树漂移 | 全仓 433 项已跟踪/未跟踪漂移；`scripts/refresh_shared_runtime.ps1` 的脏树门禁会 fail-closed 拦截部署 |
| 结论 | 本卡只交付“代码 + 单测 + 体积”，部署与运行时窗口/RSS 取证挂在 CG-R1-D 之后 |

## 7. 提交卫生（只提交本卡 hunk）

工作树存在大量他人未提交漂移，其中 `http_server.rs`、`query_compat_handlers.rs`、
`diagnostics/workspace_distribution.rs` 与本卡改动**同文件**。因此禁止整文件 `git add`：

1. `workspace_distribution.rs` / `query_compat_handlers.rs` / `http_server.rs` 用 `git diff` 生成补丁后，
   按“旧文件行号白名单”只保留本卡 hunk，再 `git apply --cached`（索引基线 = HEAD，hunk 干净落地）；
2. `git_repo.rs`、`identity/git_probe.rs`、`rust_ext/Cargo.toml` 的全部 hunk 均属本卡，直接 `git add`；
3. 提交前用 `git diff --cached --stat` 复核：只应出现本卡 6 个文件 + 本文档。

## 8. 回滚

纯代码回滚，无数据/状态迁移：`git revert <本卡提交>` 即回到 CG-G1 的“零调用点”状态（`git_repo` 仍在，只是没人调用）。

## 9. 遗留与后续

1. **CG-G3**：`graph_store/snapshot_git.rs` 的 `ls-tree` / `cat-file --batch` 迁到 gix 对象读取（需评估 `gix-odb` 暴露面与 feature 增量，单独做体积评估）；
2. **CG-G4**：`job_runner` 的 `git log`/blame 与 `semgrep_handlers` 的 `git diff`（提交图 + diff 能力）；
3. **部署与运行时取证**：随 CG-R1-D 重做（1.96 + 本次改动一起上线），届时补 conhost 差集与 RSS 前后对比；
4. `daemon/subprocess::*` 模块保留：仍服务 CLI 侧与兜底路径（非本仓 daemon 读路径）。
