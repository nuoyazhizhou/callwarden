# Call Warden daemon 二进制资产分发与安装引导

> REQ-05 / AC-05；配套 `.github/workflows/release.yml` 的 `build-daemon-assets` 与
> `github-release` job。与 REQ-02 launcher 的 daemon 资产下载引导对齐：
> launcher 可按本文的资产名、`.sha256` 旁车文件与 `SHA-256SUMS` 清单解析下载与校验。

## 1. 支持平台与 macOS 收口声明

| 平台 | GitHub Release 资产名 | 状态 |
|---|---|---|
| Windows x64 | `cw-daemon-windows-amd64.exe` | 支持 |
| Linux x86_64 | `cw-daemon-linux-amd64` | 支持 |
| Linux arm64 | `cw-daemon-linux-arm64` | 支持 |
| macOS（任意架构） | 无 | **已收口，不发布资产** |

**macOS 替代渠道声明（AC-05「或声明的替代渠道」路径）**：
2026-10-23 产品裁决选项 B（commit `81852a62`）收口 macOS 发布物：macOS 上 Python
静态编译的 `_sqlite3` 与 Rust bundled SQLite 同进程双实例共享 `-wal/-shm` 导致
`database disk image is malformed`，CI run `39923719831` 实证坐实；切系统库路径被
F1/F3 取证证明结构性不可行。`.github/workflows/ci.yml` 的 `no-macos-artifacts-guard`
禁止 workflows 目录再出现 macOS runner，`release/build.py::_reject_macos_build()`
在 darwin 上 fail-closed，`release/version.toml` 的 `platforms` 仅含 windows/linux。
详见 `docs/testing/ci_malformed_bisect_evidence.md` §十三/§十四。

因此本 release **不提供 macOS daemon 二进制资产**，也不声称 macOS 三平台全绿；
macOS 的 AC-05 走「声明的替代渠道」路径，对应 REQ-04 spike / assumption A1
降级与用户待裁决。任何恢复 macOS 的方案都必须先解除上述数据损坏根因并修订守卫、
构建平台门与产品裁决，不在本卡执行范围。

## 2. 资产与校验清单

每个 tag release 附带：

- 三个 daemon 二进制资产（见 §1 表，与 wheel/sdist 并存）；
- 每个资产的 `<asset>.sha256` 旁车文件（格式 `<sha256>  <asset>`）；
- 汇总清单 `SHA-256SUMS`（三行，格式与 `sha256sum -c` 兼容）。

发布 job 在上传前运行 fail-closed 校验：缺任一受支持平台资产、空文件、旁车文件
缺失或 sha256 不匹配都会导致发布中止，不产生部分发布的资产集。

## 3. 下载与校验

以版本 `v0.3.23` 为例（替换为实际 tag）：

### Windows (PowerShell)

```powershell
$tag = "v0.3.23"
$asset = "cw-daemon-windows-amd64.exe"
$base = "https://github.com/<owner>/<repo>/releases/download/$tag"
Invoke-WebRequest -Uri "$base/$asset" -OutFile $asset
Invoke-WebRequest -Uri "$base/$asset.sha256" -OutFile "$asset.sha256"
$expected = (Get-Content "$asset.sha256" -Raw).Trim().Split()[0]
$actual = (Get-FileHash $asset -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actual -ne $expected.ToLowerInvariant()) { throw "SHA-256 mismatch: $asset" }
```

### Linux (bash)

```bash
tag="v0.3.23"
asset="cw-daemon-linux-amd64"   # 或 cw-daemon-linux-arm64
base="https://github.com/<owner>/<repo>/releases/download/$tag"
curl -fL "$base/$asset" -o "$asset"
curl -fL "$base/$asset.sha256" -o "$asset.sha256"
sha256sum -c "$asset.sha256"    # 或下载 SHA-256SUMS 后 sha256sum -c SHA-256SUMS
chmod +x "$asset"
```

校验失败即停止，不要放置或执行未通过校验的二进制。

## 4. 放置与发现顺序

两个入口函数的查找顺序不同（与 launchd/systemd 激活互补），分别说明：

`server/daemon_autostart.py::_find_daemon_binary()`（`server/daemon_autostart.py:826-884`）：

1. `CW_DAEMON_BIN` 或 `CW_DAEMON_BINARY` 显式环境变量（按此顺序，指向文件须存在）；
2. 权威 runtime 部署位（home 根依次取非空 `CALLWARDEN_HOME` → `USERPROFILE` → `HOME` → `~`）：
   `<home>/.callwarden/runtime/current/cw-daemon.exe`（Windows）或 `cw-daemon`（Linux）；
3. PATH 查找：Windows 依次 `cw_daemon.exe`、`cw-daemon.exe`；Linux 依次 `cw_daemon`、`cw-daemon`；
4. 项目开发树 `rust_ext/target/{release,debug}/`（release 优先于 debug）。

`cli/main.py::_find_cw_daemon_binary()`（`cli/main.py:13927-13981`）：

1. `CW_DAEMON_BIN`（不读取 `CW_DAEMON_BINARY`）；
2. PATH 查找：Windows 依次 `cw-daemon.exe`、`cw_daemon.exe`；非 Windows 依次 `cw-daemon`、`cw_daemon`；
3. PyInstaller 冻结包（`sys.frozen`）内的 `_MEIPASS` 与可执行文件所在目录；
4. 项目开发树 `rust_ext/target/{release,debug}/`（不查 `runtime/current`）。

推荐放置（Windows PowerShell）：

```powershell
$dest = Join-Path $env:USERPROFILE ".callwarden\runtime\current"
New-Item -ItemType Directory -Force -Path $dest | Out-Null
Copy-Item .\cw-daemon-windows-amd64.exe (Join-Path $dest "cw-daemon.exe") -Force
```

推荐放置（Linux bash）：

```bash
mkdir -p "$HOME/.callwarden/runtime/current"
install -m 755 ./cw-daemon-linux-amd64 "$HOME/.callwarden/runtime/current/cw-daemon"
```

也可显式指定：`$env:CW_DAEMON_BIN = <绝对路径>`（Windows）或
`export CW_DAEMON_BIN=<绝对路径>`（Linux）。若放在 PATH 或
`rust_ext/target/release/`，无需额外配置；注意 `cw-daemon` 这个命令名也可能由 pip
包提供 Python console script，优先用上述 runtime 部署位或 `CW_DAEMON_BIN` 避免自递归
（`cli/main.py::run_daemon_mode` 的 `CW_DAEMON_EXEC_DEPTH` 守卫）。

## 5. 验证 daemon ping

```powershell
cw daemon ping
```

期望输出包含 `"status": "ok"`、`peer_uid`、`pid`、`authority_id`、`transport`: `"https"`。
`cw daemon ping` 走 HTTP RPC 客户端；若返回不可达，检查 daemon 是否已由
`server/daemon_autostart.py` 拉起（Windows 分离进程 / Linux systemd 用户服务），
以及 `CW_DAEMON_BIN` 指向的文件是否存在且为对应平台的可执行文件。
REQ-02 launcher 应在启动前使用上述资产名 + `.sha256` 引导下载与校验，
并在缺失或校验失败时输出结构化 stderr 诊断，不静默降级。

## 6. 边界说明

- 本渠道只分发 Rust `cw-daemon` 二进制；Python CLI/MCP 仍由 `pip install callwarden` 提供。
- Linux systemd 用户单元 `callwarden-daemon.service` 与 macOS launchd 代码属于源码保留能力；
  macOS 平台已收口，不代表受支持。
- 不得用未通过 sha256 校验的资产覆盖 `~/.callwarden/runtime/current/` 中的既有 daemon。
- 手动触发 `workflow_dispatch` 支持两个输入参数：`release_tag`（可选 string，指定 GitHub Release 使用的 tag，留空回退 `github.ref_name`；tag push 忽略此项）与
  `publish_registries`（可选 boolean，默认 `false`）。默认 `publish_registries=false` 时，`Publish to PyPI` 与 `Publish to npm` 上传步骤跳过（两个 job 本身仍成功，`github-release` 正常执行，`dist/*` 仍来自 `build-wheels` 构建产物），仅发布 GitHub Release；设为 `true` 时同时发布注册表。tag push（`refs/tags/v*`）始终发布 PyPI/npm 并创建 GitHub Release。
