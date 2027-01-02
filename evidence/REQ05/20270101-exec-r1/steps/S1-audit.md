# S1 Audit — REQ-05 / AC-05 daemon 资产分发渠道

- dispatch_id: `D-REQ05-3DF94E58-EXEC-002`
- task_id: `T-1798817233287-3df94e58`；step_id: `S-1798817233349-41ab12c0`（action=audit，只读）
- 基线：`555dd1daed04ce47016c28ef14fa450edbecebf2`；候选树：`C:/Users/wanpi/cw-build/req05-T-1798817233287-3df94e58/callwarden`（分支 `alm/req05-T-1798817233287-3df94e58`）
- 生成时间（UTC）：2027-01-02T02:46:14.112552+00:00
- 需求原件：`C:/git_work/cw-alm/.design/dsh-plugin-release/requirements-brief.md` F9；`ac-map.md` AC-05

## 1. 现有产物矩阵（check_items #1）

| 渠道 / 产物 | 现状 | 证据 |
|---|---|---|
| PyPI wheel / sdist | `release.yml` `build-wheels` 矩阵仅 `ubuntu-latest` + `windows-latest`；Linux 构建 sdist + wheel，Windows 仅 wheel；`python -m build` | `.github/workflows/release.yml:10-95` |
| npm | `release.yml` `build-npm`（ubuntu-latest，依赖 `publish-pypi`） | `.github/workflows/release.yml:200-217` |
| GitHub Release assets | `github-release` job 仅 `files: dist/*`（wheel + sdist），**不含任何 daemon 二进制或 sha256 清单** | `.github/workflows/release.yml:219-260` |
| PyInstaller 离线包 | `pyinstaller-build.yml` 有 windows-amd64/windows-arm64/linux-amd64/linux-arm64 矩阵；Linux bundle 会在 job 内临时 `cargo build --release --bin cw-daemon` 放进 bundle，但不作为独立 GitHub Release 资产发布 | `.github/workflows/pyinstaller-build.yml:15-56,107-179` |
| 独立 `cw-daemon` 二进制资产 | **缺失**。仓库没有 PyInstaller spec 或专用三平台 daemon 二进制发布 job；`release/build.py --rust` 能构建 `rust_ext/target/release/cw-daemon(.exe)`，但 release.yml 未把该产物上传至 GitHub Release | `release/build.py:107-125`；`rust_ext/Cargo.toml:30-42` |
| macOS 发布物 | 已收口（见 §3） | commit `81852a62`；`.github/workflows/ci.yml:510-542` |

### 关键行号锚点

| 锚点 | 项目 | 文件 | 行号 |
|---|---|---|---|
| release.yml | matrix os | `.github/workflows/release.yml` | 15 |
| release.yml | wheel build | `.github/workflows/release.yml` | 48, 50 |
| release.yml | GitHub Release | `.github/workflows/release.yml` | 235 |
| release.yml | release files | `.github/workflows/release.yml` | 62, 75, 95, 131, 146, 160, 175, 188 (+1 more) |
| ci.yml | no-macos-artifacts-guard job | `.github/workflows/ci.yml` | 528 |
| ci.yml | guard needle | `.github/workflows/ci.yml` | 535 |
| ci.yml | guard grep | `.github/workflows/ci.yml` | 536 |
| pyinstaller-build.yml | bundle matrix | `.github/workflows/pyinstaller-build.yml` | 21 |
| pyinstaller-build.yml | linux daemon build | `.github/workflows/pyinstaller-build.yml` | 56 |
| build.py | macOS reject | `release/build.py` | 89 |
| build.py | cw-daemon build | `release/build.py` | 117 |
| version.toml | platforms | `release/version.toml` | 37, 46 |
| version.toml | macOS retired | `release/version.toml` | 34 |
| cli/main.py | run_daemon_mode | `cli/main.py` | 13858 |
| cli/main.py | _find_cw_daemon_binary | `cli/main.py` | 13927 |
| daemon_autostart.py | _find_daemon_binary | `server/daemon_autostart.py` | 826 |
| daemon_autostart.py | runtime/current | `server/daemon_autostart.py` | 852 |
| deployment.md | macOS retired note | `docs/deployment.md` | 405 |
| bisect evidence | §13 | `docs/testing/ci_malformed_bisect_evidence.md` | 503 |
| bisect evidence | §14 | `docs/testing/ci_malformed_bisect_evidence.md` | 616 |

### 审计文件 SHA-256

| 文件 | 行数 | SHA-256 |
|---|---:|---|
| `.github/workflows/release.yml` | 260 | `6071f553777cb323be253a48987f8e2837caae0bde0a60e45caf4c9ad815f412` |
| `.github/workflows/ci.yml` | 967 | `2f6e4d71b0586cd4a761d14da7ff37b8b34d9ec6d214b5e54cb18610ce157456` |
| `.github/workflows/pyinstaller-build.yml` | 179 | `6537075601ca410c1311bce6ec7e3ad0252cc8ef264353b9b887c044d0157073` |
| `.github/workflows/enterprise-release.yml` | 862 | `791ec1201e15f2008158602fec02cf9e555a471f655d470713fc894f51de6630` |
| `release/build.py` | 669 | `516438ac0497fe8f44eb0960ad7c4474753ae02aaa2ee83eb0e9b8b25afa69b1` |
| `release/version.toml` | 54 | `1db134674ecb2b861659895d4be2b60efac7c5cb6111f75c5e687cac9e5e0c1d` |
| `release/pyinstaller/callwarden.spec` | 612 | `c22115396c603ec2a766491c6e6225a3b3ba9736e4f108744a0220d032e6384e` |
| `pyproject.toml` | 296 | `ffd991f04506ed2f235c8885cd8010e60c8ca57f837aca1aefdf16fe42388b46` |
| `cli/main.py` | 16624 | `d27e4a85648a61042db8291fbc0696b6819d739cb262db655988f670caeb51b4` |
| `server/daemon_autostart.py` | 1739 | `c2257613fb453deeb54860f46321efd644cd46c497ce2d473938b4974da3123e` |
| `docs/deployment.md` | 722 | `4db62b7bedacab721a4886e6fc8226c13dd6b06e505bd89daa27813fe6cb236e` |
| `docs/testing/ci_malformed_bisect_evidence.md` | 695 | `202b9faf089abcb6ba93867d74de0d6351674f655bee1099b5d2a9a1116f8515` |

## 2. F9 缺口与三平台扩展点（check_items #2）

`cli/main.py::run_daemon_mode`（13858-13907）与 `_find_cw_daemon_binary`（13927-13981）查找顺序：
`CW_DAEMON_BIN` → PATH → 冻结 one-dir 内 → `rust_ext/target/{release,debug}/`；找不到打印
`ERROR: cw_daemon binary not found` 并返回 2。`server/daemon_autostart.py::_find_daemon_binary`
（826-884）查找 `CW_DAEMON_BIN`/`CW_DAEMON_BINARY` → `~/.callwarden/runtime/current/cw-daemon(.exe)`
→ PATH → `rust_ext/target/`。开源用户通过 `pip install callwarden` 只能拿到 Python 包，
无独立 daemon 二进制渠道——即 F9。

**扩展点（release.yml）**：
1. `build-wheels`（10-95）之后新增 `build-daemon-assets` job：在受支持平台矩阵上执行
   `python release/build.py --rust`，将 `rust_ext/target/release/cw-daemon(.exe)` 重命名为平台资产名，
   生成 `.sha256` 并用 `actions/upload-artifact` 上传；保持既有 actions SHA pin。
2. `github-release`（219-260）：`needs` 增加 `build-daemon-assets`；下载 daemon artifact；
   运行 fail-closed 校验（三平台资产齐全、逐个 SHA-256 匹配）并生成 `SHA-256SUMS`；
   `softprops/action-gh-release` `files` 增加 `release-assets/*`（与 `dist/*` 并存）。
3. 新增安装文档（如 `docs/daemon-release-assets.md`）：下载 → 校验 sha256 → 放置到
   `~/.callwarden/runtime/current/`、`PATH` 或 `rust_ext/target/release/`，或置 `CW_DAEMON_BIN`
   → `cw daemon ping` 验证，与 REQ-02 launcher 下载引导对齐。

## 3. BLOCKING 范围冲突：卡片「三平台」vs 仓库现行 macOS 收口

| 项 | 事实 |
|---|---|
| 产品裁决 | commit `81852a62`（2026-10-23，选项 B）收口 macOS：macOS Python `_sqlite3` 静态编译 + Rust bundled SQLite 同进程双实例共享 `-wal/-shm` ⇒ `database disk image is malformed`，CI run `39923719831` 实证坐实（malformed_hits=14）；切系统库路径由 F1/F3 证明结构性不可行 |
| CI 守卫 | `.github/workflows/ci.yml:510-542` `no-macos-artifacts-guard`（runs-on: ubuntu-latest）断言 `.github/workflows/` 全域不得出现 `macos-latest|macos-1[0-9]`（needle 字符串拼接防自匹配） |
| 构建 fail-closed | `release/build.py:70-104,593-594` `_reject_macos_build()` 在 darwin 拒绝全部构建动作；`release/version.toml:33-38` `platforms` 仅 windows/linux |
| 证据链 | `docs/testing/ci_malformed_bisect_evidence.md` §十三（503 起，坐实）/ §十四（616 起，收口裁决）；`docs/deployment.md:405-409` |
| 冲突判定 | 卡片 S2 字面要求「补 macOS 矩阵 + 三平台 daemon 资产」。若按字面在 `.github/workflows/release.yml` 加入 macOS runner，必触发 `no-macos-artifacts-guard` fail-closed；且在 macOS runner 上 `release/build.py --rust` 自身拒绝构建。属 **scope/架构冲突（owner_route=planner，blocking）**，不是实现缺陷 |
| AC-05 对齐 | `ac-map.md:13` 允许「GitHub release 含三平台 daemon 资产（**或声明的替代渠道**）」。按主理人 2026-12-31 预检要求，本卡 S2 在受支持平台（Windows + Linux x86_64/arm64）实现 daemon 资产与 sha256 清单，并在安装文档明确声明 macOS 按 `81852a62` 收口、AC-05 走「声明的替代渠道」路径（对应 REQ-04 spike / A1 降级与用户待裁决），**不假称 macOS 资产已发布** |

### 合法备选（仅登记，不实施）

若未来要在不违反 `no-macos-artifacts-guard` 的前提下提供 macOS 资产，可能渠道为：
(a) 独立非 `.github/workflows/` 的外部构建/签名流水线产出并手工上传 release asset（但需先解除
`release/build.py::_reject_macos_build` 与 SQLite 双实例根因，且守卫语义需产品复核）；
(b) 产品裁决撤销 `81852a62` 并同步修改 `ci.yml` 守卫、`version.toml`、`build.py` 与证据链。
两者均涉及范围/架构/产品裁决，超出本卡冻结范围，Executor 不得自行实施。

## 4. 结论

- S1 只读审计完成；未修改任何产品文件、CI 守卫或其他任务文件。
- S2 实现边界：Windows + Linux（x86_64/arm64）daemon 二进制资产 + SHA-256 清单 + 安装文档 + 本地结构/脚本仿真验证；
  同时以结构化 finding（`owner_route=planner`、`blocking`）把 macOS 范围冲突写入 S2 证据与 report result，
  供 Reviewer / 主理人升级内部 Planner 修订或用户裁决。
