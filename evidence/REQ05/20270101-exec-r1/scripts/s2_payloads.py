# -*- coding: utf-8 -*-
"""Frozen S2 payloads for T-1798817233287-3df94e58 (D-REQ05-3DF94E58-EXEC-002).

Only two product-file payloads are defined here:
  1. .github/workflows/release.yml (minimal additive transformation of baseline)
  2. docs/daemon-release-assets.md (new installation guidance doc)
The controlled governance driver applies them AFTER S2 claim.
"""
from __future__ import annotations

from pathlib import Path

DAEMON_ASSETS_JOB = """\
  # 受支持平台 daemon 二进制资产（REQ-05 / AC-05）。
  # macOS 已按 81852a62 收口：.github/workflows/ci.yml 的 no-macos-artifacts-guard
  # 禁止本目录出现 macOS runner，故不设 macOS 矩阵；替代渠道声明见
  # docs/daemon-release-assets.md 与 docs/testing/ci_malformed_bisect_evidence.md 十三/十四节。
  build-daemon-assets:
    name: Build daemon asset on ${{ matrix.platform }}
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        include:
          - os: windows-latest
            platform: windows-amd64
            asset: cw-daemon-windows-amd64.exe
          - os: ubuntu-latest
            platform: linux-amd64
            asset: cw-daemon-linux-amd64
          - os: ubuntu-24.04-arm
            platform: linux-arm64
            asset: cw-daemon-linux-arm64
    steps:
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262  # v4

      - name: Set up Python
        uses: actions/setup-python@a26af69be951a213d495a4c3e4e4022e16d87065  # v5
        with:
          python-version: '3.11'

      - name: Set up Rust
        uses: dtolnay/rust-toolchain@b725eda525362e7cf34af9a7243cac1e3f01a7ec  # stable

      - name: Build Rust daemon binary
        # 复用统一构建入口（darwin 上 fail-closed，勿改为直接 cargo 绕过收口）。
        shell: bash
        run: |
          set -euo pipefail
          python release/build.py --rust
          src="rust_ext/target/release/cw-daemon"
          if [ "${{ runner.os }}" = "Windows" ]; then
            src="rust_ext/target/release/cw-daemon.exe"
          fi
          mkdir -p release-assets
          cp "$src" "release-assets/${{ matrix.asset }}"
          test -s "release-assets/${{ matrix.asset }}"
          ls -l "release-assets/${{ matrix.asset }}"

      - name: Generate per-asset SHA-256
        shell: bash
        run: |
          set -euo pipefail
          cd release-assets
          sha256sum "${{ matrix.asset }}" > "${{ matrix.asset }}.sha256"
          cat "${{ matrix.asset }}.sha256"

      - name: Upload daemon asset
        uses: actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02  # v4
        with:
          name: daemon-${{ matrix.platform }}
          path: release-assets/*

"""

DOWNLOAD_DAEMON_STEP = """\
      - name: Download daemon assets
        uses: actions/download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093  # v4
        with:
          pattern: daemon-*
          path: release-assets/
          merge-multiple: true

"""

VERIFY_DAEMON_STEP = """\
      - name: Verify daemon assets and write SHA-256SUMS
        # fail-closed：缺任一受支持平台资产、空文件或 sha256 不匹配即中止发布。
        shell: bash
        run: |
          set -euo pipefail
          python - <<'PY'
          import hashlib, sys
          from pathlib import Path

          required = (
              "cw-daemon-windows-amd64.exe",
              "cw-daemon-linux-amd64",
              "cw-daemon-linux-arm64",
          )
          base = Path("release-assets")
          errors = []
          sums = []
          for name in required:
              asset = base / name
              sidecar = base / (name + ".sha256")
              if not asset.is_file() or asset.stat().st_size == 0:
                  errors.append(f"missing or empty asset: {asset}")
                  continue
              if not sidecar.is_file():
                  errors.append(f"missing sidecar: {sidecar}")
                  continue
              actual = hashlib.sha256(asset.read_bytes()).hexdigest()
              parts = sidecar.read_text(encoding="utf-8").strip().split()
              expected = parts[0] if parts else ""
              if len(parts) < 2 or parts[-1].split("/")[-1] != name or expected.lower() != actual:
                  errors.append(f"checksum mismatch for {name}: sidecar={expected} actual={actual}")
                  continue
              sums.append(f"{actual}  {name}")
              print(f"OK {name} {actual}")
          if errors:
              for e in errors:
                  print("::error::" + e, file=sys.stderr)
              sys.exit(1)
          (base / "SHA-256SUMS").write_text("\\n".join(sums) + "\\n", encoding="utf-8")
          print("Wrote release-assets/SHA-256SUMS")
          PY
          (cd release-assets && sha256sum -c SHA-256SUMS --status)
          echo "SHA-256SUMS verified"

"""

RELEASE_FILES = """\
          files: |
            dist/*
            release-assets/cw-daemon-windows-amd64.exe
            release-assets/cw-daemon-windows-amd64.exe.sha256
            release-assets/cw-daemon-linux-amd64
            release-assets/cw-daemon-linux-amd64.sha256
            release-assets/cw-daemon-linux-arm64
            release-assets/cw-daemon-linux-arm64.sha256
            release-assets/SHA-256SUMS
"""

RELEASE_BODY = """\
          body: |
            ## Call Warden ${{ github.ref_name }}

            ### 安装方式

            #### pip
            ```bash
            pip install callwarden
            ```

            #### npm
            ```bash
            npm install -g callwarden
            ```

            #### Rust daemon 二进制资产（受支持平台）
            Windows (x64): `cw-daemon-windows-amd64.exe`
            Linux (x86_64): `cw-daemon-linux-amd64`
            Linux (arm64): `cw-daemon-linux-arm64`
            校验清单：`SHA-256SUMS`（以及每个资产的 `.sha256` 旁车文件）。
            下载 → 校验 sha256 → 放置到 `~/.callwarden/runtime/current/` 或 PATH → `cw daemon ping` 验证；
            详见 `docs/daemon-release-assets.md`。
            macOS 发布物已按 2026-10-23 产品裁决收口（commit 81852a62），本 release 不含 macOS daemon 资产；
            替代渠道与待裁决事项见 `docs/daemon-release-assets.md`。

            ### 使用方式
            ```bash
            cw refresh --all
            cw search "login"
            cw server
            ```
"""

DAEMON_DOC = """\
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

`server/daemon_autostart.py::_find_daemon_binary()` 与
`cli/main.py::_find_cw_daemon_binary()` 的查找顺序（与 launchd/systemd 激活互补）：

1. `CW_DAEMON_BIN`（或 `CW_DAEMON_BINARY`）显式环境变量；
2. 权威 runtime 部署位（优先于 PATH 与开发构建产物）：
   - Windows：`%USERPROFILE%\\.callwarden\\runtime\\current\\cw-daemon.exe`
   - Linux：`$HOME/.callwarden/runtime/current/cw-daemon`
3. PATH 中的 `cw-daemon` / `cw_daemon`；
4. 项目开发树 `rust_ext/target/{release,debug}/`。

推荐放置（Windows PowerShell）：

```powershell
$dest = Join-Path $env:USERPROFILE ".callwarden\\runtime\\current"
New-Item -ItemType Directory -Force -Path $dest | Out-Null
Copy-Item .\\cw-daemon-windows-amd64.exe (Join-Path $dest "cw-daemon.exe") -Force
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
"""


def build_release_yml(root: Path) -> tuple[str, dict]:
    """Apply minimal additive transformation to baseline release.yml."""
    p = root / ".github" / "workflows" / "release.yml"
    base = p.read_text(encoding="utf-8")
    assert "build-daemon-assets" not in base, "baseline already modified"

    old_needle = "  publish-pypi:\n"
    assert base.count(old_needle) == 1
    out = base.replace(old_needle, DAEMON_ASSETS_JOB + old_needle, 1)

    old_needs = "    needs: [publish-pypi, build-npm]\n"
    assert out.count(old_needs) == 1
    new_needs = (
        "    needs: [publish-pypi, build-npm, build-daemon-assets]\n"
        "    permissions:\n"
        "      contents: write\n"
    )
    out = out.replace(old_needs, new_needs, 1)

    old_dl = "      - name: Create Release\n"
    assert out.count(old_dl) == 1
    out = out.replace(old_dl, DOWNLOAD_DAEMON_STEP + VERIFY_DAEMON_STEP + old_dl, 1)

    old_files = "          files: |\n            dist/*\n"
    assert out.count(old_files) == 1
    out = out.replace(old_files, RELEASE_FILES, 1)

    old_body_start = "          body: |\n"
    idx = out.index(old_body_start)
    assert out.rstrip().endswith('cw server\n            ```'), "unexpected release tail"
    out = out[:idx] + RELEASE_BODY

    return out, {"baseline_sha256": __import__("hashlib").sha256(base.encode("utf-8")).hexdigest(),
                 "baseline_bytes": len(base.encode("utf-8")),
                 "new_bytes": len(out.encode("utf-8"))}
