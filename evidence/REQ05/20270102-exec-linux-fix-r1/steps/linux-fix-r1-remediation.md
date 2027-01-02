# REQ-05 fix_defect — Linux cw-daemon E0425 missing import remediation

- dispatch_id: `D-REQ05-3DF94E58-EXEC-LINUX-001`；task_id: `T-1798817233287-3df94e58`；fix_defect step_id: `S-98865927a2f6cd150d98acc3`
- source outcome: `adjudicator_returned`；source verdict: `V-f2019a427f2daf1970461c68`；source handoff event: `he-bb7a828e972f91c365f12188`（事件行 id `27836`）
- 基线 HEAD: `820575b1d1fd0d9c763082b71853ebd773a704d9`；分支 `alm/req05-T-1798817233287-3df94e58`；本人全新身份 `agent_id=dsh-req05-exec-3df94e58-lxfix`，`agent_instance_id=dsh-req05-exec-3df94e58-lxfix-inst-e38da2ec61`，`session_id=sess-dsh-req05-exec-3df94e58-lxfix-efb2ce40e8a540ca`。
- 代码改动文件（已裁决显式白名单，仅此一个代码文件）：`rust_ext/src/bin/cw_daemon.rs`。
  - 裁决原话依据：`evidence/REQ05/20270102-adj-r3-return/adjudicator-return-r3.md` §根因与最小修复「显式允许本次整改白名单包含 `rust_ext/src/bin/cw_daemon.rs`……`release.yml` 本棒无需改动」。
- `.github/workflows/release.yml`、`ci.yml`、`pyproject.toml` 及其余所有代码/配置文件零改动。

## 根因与最小修复

- 顶层私有函数 `fn resources_reload_diff_message` 定义于 `cw_daemon.rs` 第 247 行（brace depth=0）。
- `#[cfg(unix)] mod unix` 范围第 1286–3513 行（Rust 注释/字符串掩码后花括号配对定位）；原 `use super::{...}`（第 1308 行起）漏导入该函数，导致 Unix-only `handle_reload` 调用处（第 2355 行）在 Linux 编译报 `error[E0425]: cannot find function resources_reload_diff_message in this scope`。
- 修复：`mod unix` 的 `use super::{...}` 列表中加入 `resources_reload_diff_message`（单行 8 空格缩进、总长 70 字符，rustfmt 多行导入打包风格；文件保持纯 LF，行数不变）。子模块经 `super::` 访问父模块私有项合法（文件第 697 行测试模块已有同类导入先例）。
- 修复前/后文件 SHA-256：`0b9354b579a22a26a89649c6344fb63bc66f37c5bac53d7d2c9edccb0ccb473e` → `d9c921fc75185240298a361e1598d6a027a35195d3158ea05e21d4644272218c`。

## 验证（真实、不夸大）

1. `git diff` 核验：`numstat` = `1 1`，仅 1 个 hunk 且位于 `#[cfg(unix)] mod unix` 区间内（`mod unix` 外零改动），纯 LF 保留。完整 diff 见 `logs/cw_daemon_rs-fix.diff` 与 `logs/static-verification.json`。
2. 静态符号解析自检脚本 `scripts/verify_static_import.py` PASS：确认顶层 `fn` 定义、`use super` 导入项包含目标符号、调用行位于 `mod unix` 开闭大括号区间内且在 import 之后；结果 JSON 见 `logs/static-verification.json`。
3. 根因对照 CI 日志：`evidence/REQ05/20270102-ci-run-1-820575b1/job-164990312182-linux-amd64-daemon.log` 含 `E0425` 与 `resources_reload_diff_message`（摘录见 `static-verification.json` 的 `ci_log_reference`）。
4. `rustfmt --check` 隔离导入片段检查结果（非阻断）：`returncode=None`（详情见 `static-verification.json`）。

## 同会话恢复留痕（不可变证据）

- 首次尝试 r1 在改码前的锚点唯一性断言处 fail-closed 停止（`use super::{...}` 块在 `startup_recover_tests` L461、`mod unix` L1308、`mod windows` L3536 共出现 3 次，脚本未写产品文件），租约已正常 release（`lease_id=L-dd1ef7744ab1afc6`，fencing=12）。
- 本轮续跑先按原字节归档 r1 全部 `logs/` 原件至 `failed-attempts/r1-anchor-nonunique/logs/`（不覆盖、不丢弃），编辑逻辑改为以 `#[cfg(unix)]
mod unix {` 起点之后的 `use super::{...}` 切片精确锚定（仅替换 `mod unix` 内块，不动 tests/windows 同名块）。
- 按规程同任务恢复规则复用本人 r1 已注册的完全相同五字段身份重新 `agent.register` 并 `lease.acquire`，`task.claim` 幂等恢复确认。

## 未验证项与限制（如实披露）

- 本轮未做完整 Windows 本地重编，也未做 Linux 本地/交叉重编（遵守不装工具链、不强跑跨平台交叉编译约束）。
- 因改动严格位于 `#[cfg(unix)] mod unix` 内部，Windows 编译单元不包含该 `use` 块，Windows 编译行为按 cfg 构造不受影响。
- Linux 真编译验证依赖独立 Reviewer 复审 PASS 后由主理人统一推送并触发 GitHub Actions ubuntu runners 复跑（Executor 未推送、未打 tag、未触发 workflow、未发布）。
- 证据分版：`manifest.json` 对提交前文件分类 `committed` / `gitignored-on-disk`；report/commit/handoff/release 后产生的回执不改写 `manifest.json`，其 SHA-256 记录于 `manifest_post_commit.json` 与 `manifest_post_handoff.json`，并全量镜像到 canonical `C:/git_work/callwarden/evidence/REQ05/20270102-exec-linux-fix-r1`。
