# 任务 21.2 证据：发布物检查（禁止 cw.exe / cw-client.exe / callwarden_core 回流）

- 任务：`T-1796110856410-c592f59c`（step 1 / `S-1796110856428-c69e7b8c`）
- 日期：2026-12-06
- Requirements：15.6

## 1. 交付内容

### 1.1 新增门禁脚本

`scripts/ci/check_release_artifacts.py`：

- 递归扫描发布物目录（默认 `dist/`），命中以下任一即失败（exit 1）：
  - 文件名（大小写不敏感）：`cw.exe`、`cw-client.exe`、`cw-client`（POSIX）；
  - 模块名：`callwarden_core*` + `.pyd/.so/.dll/.dylib`；
  - 归档（`.whl` / `.zip` / `.tar.gz` / `.tgz` / `.tar`）内部条目同样按上述规则检查。
- 路径缺失或归档读取失败 → exit 2（fail-closed）。
- 通过输出 `✓ 发布物检查通过（… 无 cw.exe / cw-client.exe / callwarden_core）`。

### 1.2 发布链路收敛（必需前置）

原 wheel 构建仍把 `callwarden_core.pyd` 打进产物（实测
`callwarden-0.3.23-cp314-cp314-win_amd64.whl!callwarden_core.pyd`），
与 Requirement 15.6 直接冲突。为保证检查可通过，本 step 同步完成：

- `pyproject.toml`：删除 `ext-modules = [{ name = "callwarden_core" }]` 与相关注释；
- `setup.py`：删除（其唯一职责是 `BinaryDistribution` + `PrebuiltBuildExt` 打包预编译扩展）；
- `release/build.py`：
  - `build_rust_extension()`（`--rust`）改为构建唯一 Rust 二进制 `cw-daemon`
    （PyO3/cdylib 已随 20.7 移除，原实现必然失败）；
  - `build_python_wheel()` 删除扩展复制/存在性/轮子内含校验与平台 tag 推断，
    构建前清理旧 wheel，构建后调用 `check_release_artifacts.py` fail-closed；
  - 删除失效的 `_detect_wheel_platform_tag` / `_verify_wheel_contains_rust_extension`；
    `_use_system_sqlite` 仅保留历史说明（不再参与构建分支）。
- `.github/workflows/ci.yml`：`Build package` 之后新增
  `Check release artifacts (no retired binaries/extensions)` 步骤。

### 1.3 验证

```
# 1) 正/负路径自检（临时目录构造）
empty dir                      -> exit 0
cw.exe                         -> exit 1（命中 cw.exe）
wheel 内含 callwarden_core.pyd -> exit 1（命中 <wheel>!callwarden_core.pyd）
callwarden_core.cp314-*.pyd    -> exit 1
POSIX 无扩展 cw（允许）         -> exit 0
缺失路径                        -> exit 2

# 2) 真实构建
python -m build --wheel
  -> callwarden-0.3.23-py3-none-any.whl（纯 Python，平台 tag 收敛）
python scripts/ci/check_release_artifacts.py --path dist
  -> ✓ 发布物检查通过（dist：无 cw.exe / cw-client.exe / callwarden_core）exit 0

# 3) release 管线
python release/build.py --wheel
  -> [clean] removed stale wheel ×2
  -> 新 wheel 构建 + 发布物检查 exit 0
```

## 2. 相邻缺陷（如实登记，未静默忽略）

- **PyInstaller 产物链仍会生成 `cw` / `cw-client` / `cw-agent`**：
  `release/pyinstaller/callwarden.spec`、`release/build.py --pyinstaller`、
  `release/inspect_pyinstaller_bundle.py` 与多个 `e2e-verify-*.yml` /
  `enterprise-release.yml` 仍依赖 `callwarden_core` 并打包上述 EXE，
  属任务 19.3/19.4（删除 `cw-client`/`cw` 与部署步骤）与 20.7（扩展部署）
  的收尾缺口；本 step 未修改该链，建议由 Planner 归入 19.3/19.4 整改或独立任务。
- `release/build.py --rust` 的调用点（约 21 处 workflow）现构建 `cw-daemon`，
  不再产出扩展；语义已从“构建扩展”变为“构建 daemon”，workflow 注释仍为旧文案，
  属文档性遗留，不影响门禁。

## 3. 回滚条件

- 删除 `check_release_artifacts.py` 与 ci.yml 新增 step；恢复 `setup.py` 与
  `pyproject.toml` 的 `ext-modules` 声明；`git revert` `release/build.py` 变更。
