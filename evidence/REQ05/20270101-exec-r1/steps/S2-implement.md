# S2 Implement — REQ-05 / AC-05 daemon 资产分发渠道

- dispatch_id: `D-REQ05-3DF94E58-EXEC-002`；task_id: `T-1798817233287-3df94e58`；step_id: `S-1798817233351-41bdb254`
- 候选树分支 `alm/req05-T-1798817233287-3df94e58`；claim 后仅写入白名单产品路径 2 个：
  `.github/workflows/release.yml`、新文档 `docs/daemon-release-assets.md`（另写本证据目录）。
- 产品改动摘要（新 release.yml sha256 `28b57bf8be9867ffcf22e62b0b7d710a5515721f69f564c63ee99895f1fafc9b`）：
  - 新增 `build-daemon-assets` job：windows-amd64 / linux-amd64 / linux-arm64 矩阵，复用
    `python release/build.py --rust` 生成 `cw-daemon(.exe)`，重命名资产并生成 `<asset>.sha256`；
    所有 `uses:` 沿用既有 40-hex SHA pin（0 mutable tag）。
  - `github-release`：`needs` 加 `build-daemon-assets`、`permissions: contents: write`、
    下载 `daemon-*` artifact、fail-closed 校验资产齐全与 sha256 匹配并写 `SHA-256SUMS`、
    上传 daemon 资产与清单（与 `dist/*` wheel/sdist 并存），release body 增加安装指引与 macOS 收口声明。
  - 新文档 `docs/daemon-release-assets.md`：下载 → 校验 sha256 → 放置
    `~/.callwarden/runtime/current/` / PATH / `rust_ext/target/release/` / `CW_DAEMON_BIN` →
    `cw daemon ping` 验证，与 REQ-02 launcher 引导对齐。

## 验证（真实命令与输出见 `logs/s2-validation-console.log`、`logs/s2-validation.json`）

- YAML 解析：`yaml.safe_load` PASS；结构断言（5 jobs、3 平台矩阵、pinned actions、release files/body）PASS。
- CI 守卫复刻：`.github/workflows/` 全域 needle 命中 0；负例注入 `macos-latest` 检出 1（守卫有效）。
- 精确内联脚本提取：`scripts/extracted_verify_daemon_assets.py` sha256 `10d411ab1c581381b3ccf97894987b0fd4bcf3a53e24afb60739e445829e6372`，compile PASS。
- 正例：三平台模拟资产打包 + sha256 旁车 + 生成 `SHA-256SUMS`，rc=0，3/3 复算匹配。
- 负例 3 项全 PASS（fail-closed）：缺 linux-arm64 资产、windows-amd64 校验和不匹配、linux-amd64 空文件。
- 本地放置 + daemon ping：`_find_daemon_binary(CW_DAEMON_BIN=...)` 解析命中模拟放置文件；
  `cw.exe daemon ping` rc=0、status=ok（对既有本机活 daemon 的 HTTP RPC；未执行放置的 64 KiB 样本文件本身）。

## 未验证项与限制（如实披露）

- 远端 GitHub Actions 真机干跑未触发（无远端 CI 派发授权）；本轮为「本地结构 + 精确内联脚本仿真干跑」，
  不声称真机通过；macOS 资产不存在且不得假称已发布。
- 模拟 Windows 资产取本机已安装 runtime daemon 二进制前 64 KiB 样本，非 CI 新编译产物。

## 驱动失败恢复与分版说明（不可变证据纪律）

- r2a（cwd 注入候选树 fail-closed）、r2b（lease.status instance 断言）、r2c（租约持有期 READY 断言 +
  release 固定 request_id）、r2d（S2 claim 后日志 str+list TypeError）四次失败原件分别保存在
  `logs/failed-r2a`、`logs/failed-r2b`、`logs/failed-r2c` 及当前证据目录归档副本，均未被覆盖。
- S1 已由 r2d 正式 claim+report 为 `done`（report request_id=`req-req05-r2-T-1798817233287-3df94e58-S1-report`，
  snapshot_id=`49e4fbefbe248568`，manifest_S1.json sha256=
  `sha256:578729ca64199dd273df87b55dd37c003a628dfc10b2845127c5cfa237d49385`），本轮未重领/重报 S1。
- S2 原 claim assignment=`A-c61c1b38454728b8196403a6`（session `sess-dsh-req05-exec-3df94e58-r2-f579a843afc94234`），本轮按同身份同会话恢复收尾。

## 结构化 finding（owner_route=planner, blocking）

见 `steps/REQ05-scope-conflict-finding.json`（sha256 `d8be75ca81713b5571cce1c6ed50d6bdc66fc519fc6031be208c5ba733efd2da`）：卡片三平台字面要求与
commit `81852a62` macOS 收口裁决及 `ci.yml` 防回归守卫冲突；Executor 实现受支持平台
（Windows + Linux）并在文档声明 macOS 收口 / AC-05 替代渠道路径，升级 Reviewer 与主理人裁决。
