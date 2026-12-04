# CG-G1：引入 gix（纯 Rust）并封装 daemon `git_repo` 探针 —— 交付证据

- 任务：`T-1796383494628-4db27cd8`
- 规格：`.design/architecture-adr-convergence/codegraph-cutover-plan.md` §5 G 组首卡（决策 §9 已定稿）
- 目标：把 daemon 的只读 git 探测从「起 `git` 子进程」下沉到进程内 API，消除 Windows `conhost` 派生、
  去掉对 git 可执行文件的硬依赖、降低安装包体积与常驻内存。
- 本卡边界：**只加依赖 + 新增模块，零调用点替换**（替换按 CG-G2..G5 分卡推进）。

## 1. 依赖决策（rust_ext/Cargo.toml）

```toml
gix = { version = "0.90", default-features = false, features = [
    "revision",
    "sha1",
] }
```

决策依据：

| 事项 | 选择 | 理由 |
| ---- | ---- | ---- |
| 实现库 | `gix`（gitoxide） | 纯 Rust，无 libgit2 C 工具链；`git2` 会引入 C 依赖与额外二进制体积 |
| `default-features` | `false` | 默认集包含 `max-performance / extras / status / diff / transport / credentials / command / encoding-*`，对只读探针是纯粹的体积与内存税 |
| `revision` | 开 | 解析 HEAD/引用并 peel 到对象 id（隐式带 `index`） |
| `sha1` | 开 | 关掉默认集后必须显式开启 `gix-hash/sha1`，否则 SHA-1 对象 ID 不可用 |
| `worktree-*` / `transport-*` / `credentials` / `status` / `diff` | **不开** | 本卡不写工作树、不联网、不算状态/差异 |

### 1.1 版本选择与 MSRV pin（重要）

- `gix = "0.91"` 在本机 registry 上**无法完成解析**：`gix 0.91.0` 要求
  `gix-worktree-stream = "^0.40.0"`，而可用索引只到 `0.39.0`（`cargo info` 能看到 0.40，但
  resolver 取不到）。降级到 `gix 0.90.0` 后解析通过。
- 工程默认工具链为 **rustc 1.93.1**；`gix 0.90` 的若干新版本传递依赖已把 MSRV 抬到 1.95。
  为**不改动全仓 MSRV**（这是产品/发布决策，不在本卡 scope），在 `Cargo.lock` 中把三项
  钉到兼容版本，并随锁文件一起提交：

  | crate | 索引最新（需 rustc 1.95） | 钉住版本 |
  | ----- | ------------------------- | -------- |
  | `gix-packetline` | 0.24.2 | 0.24.1 |
  | `gix-parallel` | 0.50.2 | 0.50.1 |
  | `faster-hex` | 2.1.0 | 移除（仅保留 0.10.1） |

  > 复现要求：构建必须使用仓库内 `Cargo.lock`（`--locked`）。若有人重生成锁文件，会重新拉到
  > 1.95 MSRV 的版本并编译失败——这是**已知约束**，后续如需解除，应作为独立任务决定是否抬 MSRV。

### 1.2 锁文件里的两处被动 patch 升级（须知情）

用最小改动方式重新解析（`git checkout -- Cargo.lock` 后仅 `cargo metadata` 触发解析）可复现同样的
两处升级，说明它们**由新依赖图强制要求，不是手工升级**：

| crate | 变动 | 定性 |
| ----- | ---- | ---- |
| `libc` | 0.2.186 → 0.2.191 | 新增依赖链要求的 semver 兼容 patch 升级 |
| `syn` | 3.0.3 → 3.0.10 | 同上（proc-macro 链） |

两处均仍兼容 rustc 1.93.1（已用默认工具链完整编译 release 产物验证）。其余 revision/sha1 未开启
的能力（status/diff/transport/credentials/command/worktree-*）均未进入依赖图。


依赖规模：`Cargo.lock` 新增 `gix*` 前缀条目 **45** 个（全部为只读探针链路上必需，无网络/凭据分支）。

## 2. 新增模块（rust_ext/src/daemon/git_repo.rs）

四个只读能力，全部 fail-closed：

| API | 语义 | 失败 |
| --- | ---- | ---- |
| `open_repo(&Path) -> Result<GitRepoInfo, GitRepoError>` | 向上发现并打开仓库，一次取齐形态 / toplevel / common dir / HEAD | `NotFound` / `Corrupt` |
| `toplevel(&Path) -> Result<Option<PathBuf>, _>` | 工作树根（bare 为 `None`） | 同上 |
| `common_dir(&Path) -> Result<PathBuf, _>` | git common dir（worktree 与主仓共享） | 同上 |
| `head_oid(&Path) -> Result<Option<String>, _>` | HEAD 对象 id（空仓库 / unborn 为 `None`） | 同上 |

稳定错误码（RPC 契约）：

- `E_GIT_REPO_NOT_FOUND`：目标路径及其所有祖先都不是 git 仓库（普通目录 / 不存在）；
- `E_GIT_REPO_CORRUPT`：确实存在 `.git` 或 bare 布局，但无法打开 / HEAD 不可解析。

错误分档实现要点：**不依赖 gix 内部错误类型**（gix 0.90 起统一为 `gix_error::Error` 消息图，
无稳定变体可匹配），改用「失败后回看布局」的确定性判定
（`looks_like_git_dir_at_or_above`：祖先链上任一 `.git` 目录/文件，或 `HEAD`+`objects/` 的 bare 布局）。
该判定只在失败路径使用，不参与成功路径，因此不会产生第二套发现语义。

明确不做（保持本卡最小）：任何写操作、对象读写、diff、引用遍历统计、ignore/excludes 求值、
路径 canonicalize（规范化唯一入口仍是 `daemon::identity::path_canon::canonicalize_root`）。

## 3. 注册（rust_ext/src/daemon/mod.rs）

```rust
/// CG-G1：只读 git 仓库探针（gix / gitoxide，纯 Rust，零子进程）
pub mod git_repo;
```

## 4. 验收：单元测试

命令：

```powershell
cd rust_ext
cargo test --no-default-features --features sqlite-bundled --lib daemon::git_repo
```

结果（8 passed / 0 failed，`2746 filtered out`）：

```text
test daemon::git_repo::tests::error_codes_are_stable ... ok
test daemon::git_repo::tests::missing_path_is_not_found ... ok
test daemon::git_repo::tests::plain_directory_is_not_found ... ok
test daemon::git_repo::tests::broken_git_dir_is_corrupt ... ok
test daemon::git_repo::tests::empty_repo_has_no_head_oid ... ok
test daemon::git_repo::tests::bare_repo_is_recognized ... ok
test daemon::git_repo::tests::worktree_reports_shape_toplevel_and_common_dir ... ok
test daemon::git_repo::tests::head_oid_matches_git_rev_parse ... ok
```

覆盖映射（对照任务卡验收项）：

| 验收项 | 测试 |
| ------ | ---- |
| ① 正常 worktree 的 toplevel/common_dir（含子目录向上发现） | `worktree_reports_shape_toplevel_and_common_dir` |
| ② `head_oid` 与 `git rev-parse HEAD` 一致 | `head_oid_matches_git_rev_parse` |
| ③ 空仓库 `head_oid = None` | `empty_repo_has_no_head_oid` |
| ④ 非仓库路径 `E_GIT_REPO_NOT_FOUND` | `plain_directory_is_not_found`、`missing_path_is_not_found` |
| ⑤ bare 仓库识别 | `bare_repo_is_recognized` |
| 附加：损坏仓库分档 + 错误码稳定性 | `broken_git_dir_is_corrupt`、`error_codes_are_stable` |

> 注：测试内部用 `git` 建夹具（fixture）并取 `rev-parse HEAD` 作为对照基线，这是**测试代码**的
> 需要；`git_repo.rs` 的生产路径不派生任何子进程。

## 5. 体积 / 内存 / 构建耗时基准

### 5.1 cw-daemon release 产物体积（本卡主门禁）

```powershell
cd rust_ext
cargo build --release --no-default-features --features sqlite-bundled --bin cw-daemon
```

| 指标 | 值 |
| ---- | -- |
| 基线（CG-A0 部署产物） | 51,427,840 字节 |
| 本卡构建产物 | **51,427,840 字节** |
| 净增 | **0 字节** |
| 构建耗时 | 13m09s（基线 12m01s，+1m08s 来自 gix 依赖 release 编译） |

净增为 0 是**预期且必须解释清楚**的：本卡是零调用点替换，`gix` 没有任何调用者，
`lto = true` + `strip = "symbols"` 把整条未引用依赖链完全消除。

因此「引入 gix 到底要付多少体积」不能用本产物衡量，改用 5.2 的独立探针。

### 5.2 gix 边际体积探针（独立临时 crate，不进入仓库）

探针位于 `%TEMP%\cg-g1-gix-probe`（**不属于仓库代码**），features / profile 与
`rust_ext` 完全一致（`default-features = false`、`revision` + `sha1`、
`opt-level=3`、`lto=true`、`codegen-units=1`、`strip="symbols"`），代码只调用
`gix::discover` + `work_dir` + `is_bare` + `common_dir` + `head().try_into_peeled_id()`
——即 `git_repo.rs` 实际用到的同一组 API。构建复用 `rust_ext/target` 以共享已编译依赖。

| 变体 | 二进制体积 | 进程峰值 RSS |
| ---- | ---------- | ------------ |
| 基线（不链接 gix） | 124,928 字节 | 3.83 MB |
| 链接 gix（同上 API） | 1,663,488 字节 | 7.68 MB |
| **边际** | **+1,538,560 字节 ≈ +1.47 MiB** | **+3.85 MB** |

结论：

- 体积门禁「净增 ≤ +3 MB」**通过**：实测边际 1.47 MiB，余量约 1.5 MiB；
- 替换掉一次 `git rev-parse` 子进程（Windows 一个 `git.exe` + `conhost.exe`）本身就是
  MB 级、且是**跨平台一致**的常驻成本，边际内存增量与之同量级但可预测、无进程派生；
- 该内存只有在真正调用时按页载入（本卡零调用点 ⇒ daemon 行为与 RSS 完全不变）。

### 5.3 daemon 运行时影响（本卡）

- 未重新部署 daemon（无调用点、二进制与已部署版本同尺寸同内容），daemon 冷启动 RSS
  增量 **0**（构造性成立，非抽样结论）；
- 部署前实测 daemon 稳态 RSS：**576.2 MB**（pid 45272），作为 CG-G2 首次接入调用点时的对照基线；
- gix 首次真正载入时的 RSS/冷启动影响，随 CG-G2（只读探针替换）单独取证。

### 5.4 版本一致性交叉验证

探针在真仓库上运行，输出 `head=900dde5658dcb9848d4b1d31addc6edf8890cee5`，
与 `git rev-parse --short HEAD`（`900dde5`）一致，说明 gix 与本机 git 对同一仓库的 HEAD
解析结果相同（跨实现一致性抽样验证）。

