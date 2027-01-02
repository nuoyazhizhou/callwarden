# REQ-05 fix_defect r1 remediation — Finding 1 (release sha256 sidecar `*` marker)

- dispatch_id: `D-REQ05-3DF94E58-EXEC-FIX-001`；task_id: `T-1798817233287-3df94e58`；fix_defect step_id: `S-5c88f552a863d064b61af4d0`
- source verdict: `V-150135a3affbdc6d7c1a19eb`（overall=block）；source handoff event: `he-5d49b2fc1dcadc2fc7c3380a`
- 基线 HEAD: `25d417fec1f77a184a716c1ab8d7e4c099a8ab9b`；分支 `alm/req05-T-1798817233287-3df94e58`；本人全新身份 `agent_id=dsh-req05-exec-3df94e58-fix1`，`agent_instance_id=dsh-req05-exec-3df94e58-fix1-inst-4c5a506626`。
- 改动文件（仅白名单）：`.github/workflows/release.yml`、`docs/daemon-release-assets.md`（仅 §4 info #3 顺手修正）及本证据目录。
- `release.yml` SHA-256：修复前 worktree `28b57bf8be9867ffcf22e62b0b7d710a5515721f69f564c63ee99895f1fafc9b` → 修复后 `cefe952aa8f57a94b0dab349ec24faf64f7a70ea4c80cf5c0fc265de980a850b`（纯 CRLF 保留，bare LF=0）。

## 阻断 Finding 1 修复（双保险）

1. 生成侧 `Generate per-asset SHA-256`：`sha256sum -t "${ matrix.asset }" > "${ matrix.asset }.sha256"`（强制文本模式，`<hash>  <name>` 双空格，无 `*`）。
2. 校验侧 `Verify daemon assets and write SHA-256SUMS` 内联 Python：
   `fname = parts[-1].lstrip("*").replace("\\", "/").split("/")[-1] if parts else ""` 后与 `name` 比对；
   保留 `len(parts) < 2`、哈希比对、缺资产/空资产/缺旁车 fail-closed，空旁车不抛 Traceback 而是干净报 `checksum mismatch` 退出 1。

## 验证结果（全部本地实测通过）

- YAML `yaml.safe_load` 与结构断言 PASS；actions 全部 40-hex SHA pin；CRLF 纯一。
- `ci.yml` `no-macos-artifacts-guard` needle `macos-latest|macos-1[0-9]` 在 `.github/workflows/` 真实 grep 命中 **0**，负探针注入 `macos-latest` 检出 1。未加回 macOS runner。
- 真实 Git Bash（`C:\Program Files\Git\bin\bash.exe`，GNU coreutils 8.32）：
  - 默认 `sha256sum` 实测原始旁车字节含 `*` 二进制标记（原始字节 repr 与 hex 见 `sidecars/raw-bytes.json`）。
  - 修复前旧内联脚本对真实 Git Bash 默认旁车运行 **rc=1**（复现 Reviewer Finding 1，stderr 报 `checksum mismatch`）。
  - 新内联脚本对「修复后 YAML `-t` 生成的真实 Git Bash Windows 旁车 + Linux 双空格旁车」运行 **rc=0**，`SHA-256SUMS` 三行与复算完全一致且 `sha256sum -c` 通过。
  - 防御归一化补充：新脚本对未加 `-t` 的原始 `*` 旁车同样 **rc=0**；旧脚本对 `-t` 旁车 rc=0。
- 新脚本负例 **9/9 全部 rc=1**：逐一覆盖缺 3 个平台任一资产、缺旁车文件、空资产、旁车哈希被篡改（含 `*` 前缀篡改）、资产字节篡改、旁车文件名错误、空旁车文件。
- Reviewer info #3：`docs/daemon-release-assets.md` §4 已按 `server/daemon_autostart.py:826-884` 与 `cli/main.py:13927-13981` 源码分别写明查找顺序。
- Reviewer info #4：`manifest.json` 对每个文件标注 `committed` / `gitignored-on-disk`，并单列 `post-report-receipts` 说明交接后回执锚点；post-commit / post-handoff 哈希另记于 `manifest_post_commit.json`、`manifest_post_handoff.json`，不改动 `manifest.json` 原件。

## 首次驱动尝试 r1a 失败与恢复留痕（不可变证据）

- r1a 在 `task.claim` 处被 daemon 拒绝：`task_conflict: Task ... 已被 agent sess-dsh-req05-exec-3df94e58-r2-f579a843afc94234 抢占且 owner 仍 active`。
- 根因：S2 上轮 `task.claim` 的 task-level claim 事件仍指向旧会话，旧会话 `agent_registrations.last_heartbeat` 停留在注册时刻 `1798858271.78`（无进程刷新）；r1a 执行时心跳年龄约 793s，未达 daemon `ORPHAN_CLAIM_STALE_SECS=900` 阈值（`task_collab_lease.rs:469-483`）。
- r1a 在 `finally` 中已正常 `lease.release`（`lease_id=L-73645b8c873c27a2`，fencing=5，status=released），`fix_defect` 步骤仍为 `pending`，未改产品文件。
- r1a 失败原件原字节归档于 `failed-attempts/r1a-claim-conflict/`（未删除、未覆盖内容）。
- 后续 r1b / r1c 尝试亦在 report 前因本地驱动/夹具断言失败而 fail-closed 停止且租约均正常 release，原件原字节归档于 `failed-attempts/r1b-indentation-fix/`（替换子串少匹配前导空格导致 `if` 缩进错位，后改为 CRLF 整行 14 空格锚定）与 `failed-attempts/r1c-sha256sums-crlf-assert/`（夹具误断言本地 Windows `write_text` 产 LF；已改为断言三行内容精确并说明 `ubuntu-latest` LF 与本机 Windows CRLF 差异）。三轮失败原件均不覆盖、不丢弃。
- 本轮最终成功运行沿用本人在同一会话刚注册的完全相同五字段，在旧 owner 心跳年龄超过 900s 后由 daemon 原生同角色 stale takeover / 同会话领取完成；未借用他人身份、未调 `claim-recover` 特权、未写库。

## 未验证项与限制（如实披露）

- 远端 GitHub Actions CI 未触发（无远端派发授权）；本轮为本地 YAML 结构断言 + 真实 Git Bash 旁车生成 + 原样提取内联脚本执行验证。
- 模拟资产为确定性测试字节，非 CI 新编译产物。
- macOS 字面口径（卡片 description / S2 check_items / task-map）属 Reviewer 裁定的 `owner_route=planner` 非阻断项，本修复不改动，由 Planner 对齐；macOS 仍走 AC-05「声明的替代渠道」。
