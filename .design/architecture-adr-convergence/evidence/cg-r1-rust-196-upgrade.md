# CG-R1：Rust 工具链升至 1.96.0 + 落地 rust-toolchain.toml + 解开 gix MSRV pin —— 交付证据

- 任务：`T-1796390706256-64385a3c`
- 前置：CG-G1（`T-1796383494628-4db27cd8`）为迁就 rustc 1.93.1，在 `Cargo.lock` 里钉住了
  `gix-packetline 0.24.1` / `gix-parallel 0.50.1`（0.24.2 / 0.50.2 要求 rustc ≥ 1.95），
  构成一处**必须随仓提交、且一旦重生成锁文件就编译失败**的隐性约束。
- 本卡目标：把工具链从「本机默认为 stable（当时 1.93.1）」升级为仓库内显式、可审计的
  **1.96.0**，并解除上述全部 MSRV 回退，使锁文件回到「按最新兼容版本解析」的正常状态。
- 本卡边界：只动工具链声明与锁文件解析，**不改任何生产源码**。

## 1. 工具链声明

### 1.1 新增仓库根 `rust-toolchain.toml`

```toml
[toolchain]
channel = "1.96.0"
```

只写 `channel` 是刻意的：

| 可选字段 | 是否写 | 理由 |
| -------- | ------ | ---- |
| `components` | **不写** | 写 `clippy` / `rustfmt` 会让 rustup 在启用本文件的目录里**强制联网补装**；离线或组件尚未发布的窗口期会让所有 `cargo` 调用直接失败 |
| `profile` | **不写** | `profile` 只在 rustup **安装**该工具链时生效；本机与 CI 均已安装，写 `minimal` 反而会在尚未安装的机器上裁掉 `rustfmt` 等常用组件 |
| `targets` | **不写** | 交叉编译目标由具体发布流水线按需安装，不应由仓库级文件强制所有开发者下载 |

生效验证（命令在 `rust_ext/` 下执行）：

```text
rustc 1.96.0 (ac68faa20 2026-05-25)
cargo 1.96.0 (30a34c682 2026-05-25)
1.96.0-x86_64-pc-windows-msvc (overridden by 'C:\git_work\callwarden\rust-toolchain.toml')
```

升级前同命令输出为默认 `stable-x86_64-pc-windows-msvc`（= 1.93.1），即此前工具链只由
「本机 rustup 默认值」决定，跨机器 / CI runner 不可审计。

### 1.2 `rust_ext/Cargo.toml` 增加 `rust-version`

```toml
rust-version = "1.96"
```

作用：让 **cargo 的 MSRV 感知解析器**与下游使用者在版本不足时拿到明确报错，而不是编译中途的
晦涩语法/库错误；同时把「本仓库需要 1.96」变成 Cargo 元数据事实，与 `rust-toolchain.toml` 对齐。

## 2. 锁文件：MSRV pin 全部解除

命令（在 1.96.0 生效下执行）：

```powershell
cd rust_ext
cargo update -p gix-packetline -p gix-parallel
```

| crate | 解除前（CG-G1 为 1.93.1 钉住） | 解除后 | 说明 |
| ----- | ------------------------------ | ------ | ---- |
| `gix-packetline` | 0.24.1 | **0.24.2** | 0.24.2 要求 rustc 1.95，1.96 下可用 |
| `gix-parallel` | 0.50.1 | **0.50.2** | 同上 |

`Cargo.lock` diff 规模：**+66 / -16 行**，除下列连带条目外**没有任何其它 crate 版本变动**。

### 2.1 连带引入的重复版本（新依赖图强制，非手工升级）

由 `gix-packetline 0.24.2` / `gix-parallel 0.50.2` 的新依赖图决定，cargo 自动加入：

| crate | 新版本 | 被谁拉入 | 既有并存版本 |
| ----- | ------ | -------- | ------------ |
| `faster-hex` | 2.1.0 | `gix-packetline 0.24.2` | 0.10.1（`gix-hash 0.28.1`） |
| `parking_lot` | 0.13.0 | `gix-parallel 0.50.2` | 0.12.5（本 crate 直接依赖 + 多个 gix crate） |
| `lock_api` | 0.5.0 | `parking_lot 0.13.0` | 0.4.14 |
| `parking_lot_core` | 0.10.0 | `parking_lot 0.13.0` | 0.9.12 |
| `redox_syscall` | 0.9.5 | `parking_lot_core 0.10.0` | 0.5.18（unix-only，不进入 Windows 产物） |

> 这是「解除手工 pin」的真实代价，必须记录：CG-G1 时代的锁文件之所以干净，是因为旧版
> `gix-parallel` 恰好用 `parking_lot 0.12`。两套 `parking_lot` 一旦同时被链接会重复付体积与
> 内存，见 §6 遗留项 1。

## 3. 验收：release 构建

命令（与 CG-G1 §5.1 完全同口径）：

```powershell
cd rust_ext
cargo build --release --no-default-features --features sqlite-bundled --bin cw-daemon
```

| 指标 | 基线（rustc 1.93.1，CG-G1） | 本卡（rustc 1.96.0） | 变化 |
| ---- | --------------------------- | -------------------- | ---- |
| `cw-daemon` 体积 | 51,427,840 字节 | **51,237,888 字节** | **-189,952 字节（-185.5 KiB，-0.37%）** |
| 完整 release 构建耗时 | 13m09s | **09m55s** | **-3m14s** |
| 传入 `--locked` 之外的依赖解析 | 依赖 CG-G1 的三条手工 pin | 无 pin，全部按最新兼容版本解析 | — |

说明与保留意见：

- 体积与耗时都更优，但**不把耗时差归因为 1.96 的性能改进**：两次构建虽同为 release + `lto = true` +
  `codegen-units = 1` + `strip = "symbols"`，机器负载与增量状态不可控；只能确认「1.96 下不存在回归」。
- 体积 -189,952 字节同样不能简单归因：rustc 版本变化会使**全量 fingerprint 失效并重编**，codegen
  细节也随之变化；本卡只主张「体积未增长，且仍在同一量级」。
- 本卡仍是**零调用点**状态：`gix` 无任何生产调用者，`lto = true` + `strip = "symbols"` 会把整条
  未引用依赖链消除，因此 §2.1 的重复版本**未**进入本次产物体积；它们只在 CG-G2 真正接线后才开始计价。

构建产物自检（确认二进制品不是空壳 / 未损坏）：

```text
> .\target\release\cw-daemon.exe --version
cw_daemon 0.3.23
RC=0
```

## 4. 验收：单元测试

```powershell
cd rust_ext
cargo test --no-default-features --features sqlite-bundled --lib daemon::git_repo
```

```text
running 8 tests
test daemon::git_repo::tests::error_codes_are_stable ... ok
test daemon::git_repo::tests::missing_path_is_not_found ... ok
test daemon::git_repo::tests::plain_directory_is_not_found ... ok
test daemon::git_repo::tests::broken_git_dir_is_corrupt ... ok
test daemon::git_repo::tests::bare_repo_is_recognized ... ok
test daemon::git_repo::tests::empty_repo_has_no_head_oid ... ok
test daemon::git_repo::tests::worktree_reports_shape_toplevel_and_common_dir ... ok
test daemon::git_repo::tests::head_oid_matches_git_rev_parse ... ok
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 2746 filtered out; finished in 0.37s
```

与 CG-G1 的 8 项用例集合完全一致，说明升级未改变 `git_repo` 的行为契约。

## 5. CI：不需要改任何 workflow

事实核对：全仓 **24 处** `uses: dtolnay/rust-toolchain@b725eda525362e7cf34af9a7243cac1e3f01a7ec`，
分布在 10 个 workflow（`ci.yml` 9、`enterprise-release.yml` 3、`acceptance-gates.yml` 3、
`e2e-verify-linux-x86_64.yml` 2、`e2e-verify-windows-amd64.yml` 2、`callwarden.yml` 1、
`e2e-verify-linux-aarch64.yml` 1、`e2e-verify-windows-arm64.yml` 1、`pyinstaller-build.yml` 1、
`release.yml` 1），**全部没有 `with: toolchain:`**，全仓也没有任何 `RUSTUP_TOOLCHAIN` 设置。

该 action 在该 commit 的 `action.yml`（主源，非推测）行为是：

1. `inputs.toolchain` 默认值 `stable`；
2. 执行 `rustup toolchain install <toolchain> --profile minimal --no-self-update --force-non-host`；
3. 执行 `rustup default <toolchain>`（`continue-on-error: true`）；
4. **不导出 `RUSTUP_TOOLCHAIN` 环境变量**。

rustup 的解析优先级为「`+toolchain` 命令行 > `RUSTUP_TOOLCHAIN` > 目录 override > 工具链文件 >
`rustup default`」。由于第 2、4 条不产生前两级，检出目录内的 `rust-toolchain.toml` **优先于**
action 设定的 `rustup default stable`，rustup 会在仓库内首次调用 `cargo` 时按需自动安装 1.96.0。

结论：`rust-toolchain.toml` 一处声明即可让 24 处 CI 用法统一跟随 1.96.0，**无需改 yml**（也避免
把版本号散落到 24 处重复维护）。副作用仅是一次性多下载一个工具链。

## 6. 遗留项与风险（不属本卡 scope，供后续决策）

1. **两套 `parking_lot` 并存**：`0.12.5`（本 crate 直接依赖）与 `0.13.0`（`gix-parallel 0.50.2`）。
   CG-G2 真正接线后两者会同时进入产物。可选解法是把本 crate 的 `parking_lot` 直接升到 `0.13`
   （需评估 `parking_lot` 0.13 的 API/MSRV），或确认 daemon 热路径是否根本不需要并行 gix 特性
   （若可关掉 `gix-parallel`，两套版本一并消失）。
2. **`faster-hex` 双版本不可合并**：`0.10.1` 与 `2.1.0` 跨大版本，cargo 无法统一，属上游现状。
3. **工具链升级是单点变更，但不等于全链验证**：本卡只验证了 `cw-daemon` release 构建 +
   `daemon::git_repo` 单测。其余测试与 PyO3 扩展（`callwarden_core` cdylib）在 1.96 下的行为
   依赖 CI 全量矩阵首次运行确认。
4. **本机环境侧（不进仓库）**：为缓解 crates.io 在国内的拉取延迟，本机 `~/.cargo/config.toml`
   重新启用了 tuna 稀疏索引替换（实测 `index.crates.io` 2618 ms / tuna 193 ms / rsproxy 423 ms，
   三家索引内容一致）。这是机器级配置，**不进入本仓提交**，也不影响 CI runner。

## 7. 变更清单（白名单）

| 文件 | 变更 |
| ---- | ---- |
| `rust-toolchain.toml` | 新增（`channel = "1.96.0"`） |
| `rust_ext/Cargo.toml` | +`rust-version = "1.96"`（含说明注释） |
| `rust_ext/Cargo.lock` | 解 pin：`gix-packetline 0.24.1 → 0.24.2`、`gix-parallel 0.50.1 → 0.50.2`；连带 5 个重复版本条目 |
| `.design/architecture-adr-convergence/evidence/cg-r1-rust-196-upgrade.md` | 本文件 |

未改动：任何 `.rs` 源码、任何 workflow yml、任何 Python 文件。
