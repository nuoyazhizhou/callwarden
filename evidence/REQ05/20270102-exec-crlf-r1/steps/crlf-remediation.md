# REQ-05 Adjudicator R1 退回整改 — Finding ADJ-R1-1 (SHA-256SUMS LF 硬化)

- dispatch_id: `D-REQ05-3DF94E58-EXEC-CRLF-001`；task_id: `T-1798817233287-3df94e58`；fix_defect step_id: `S-12c2653d7b96b119ba4cc528`
- source_outcome: `adjudicator_returned`；source verdict: `V-3e2325866c53650c1b582c7b`；source handoff event: `he-16680bbdfcc9dd6790aa44c8`（event_id 27756）
- 基线 HEAD: `7a3223dab7d1cd5945b8784a7b173b93374bb1fe`；分支 `alm/req05-T-1798817233287-3df94e58`；本人全新身份 `agent_id=dsh-req05-exec-3df94e58-crlf`，`agent_instance_id=dsh-req05-exec-3df94e58-crlf-inst-e06f9b0f35fa`，`session_id=sess-dsh-req05-exec-3df94e58-crlf-e06f9b0f35fa4a0d`。
- 唯一产品文件改动：`.github/workflows/release.yml` 第 341 行（`git diff --numstat` = `1  1`；CRLF=391、bare LF=0 保持纯 CRLF）。`docs/daemon-release-assets.md` 与 `ci.yml` 零改动。

## 修改内容（用户裁决路线 A）

- 原：`(base / "SHA-256SUMS").write_text("\n".join(sums) + "\n", encoding="utf-8")`
- 改：`(base / "SHA-256SUMS").write_text("\n".join(sums) + "\n", encoding="utf-8", newline="\n")`

显式 `newline="\n"`（Python 3.10+ 支持，CI 为 3.11）使 Windows/Linux 均写出 LF 清单，消除 Windows 下 GNU `sha256sum -c` 把 `\r` 计入文件名导致误报失败。

## 验证结果（真实 Git Bash + Windows 本机原样执行，未做任何 LF 后处理）

1. **修改后脚本 Windows 本机原样跑**：`python` rc=0；`SHA-256SUMS` 原始字节 **CR=0 / LF=3**，三行哈希精确匹配；紧接真实 Git Bash `sha256sum -c SHA-256SUMS` rc=0、`sha256sum -c SHA-256SUMS --status` rc=0。`lf_postprocessing_applied=False`。
2. **完整 Verify workflow run 块原样在 Git Bash 跑**：`bash.exe -c <verify_run_block>` 整体 rc=0（含脚本末尾 `(cd release-assets && sha256sum -c SHA-256SUMS --status)` 原样执行），stdout 含 `SHA-256SUMS verified`。
3. **修复前对照（`7a3223da` 脚本）**：Windows 本机原样跑 python rc=0，但 `SHA-256SUMS` 原始字节 **CR=3 / LF=3**（CRLF），紧接着 Git Bash `sha256sum -c SHA-256SUMS` rc=**1**、`--status` rc=**1**（复现 Tester T4 / ADJ-R1-1 的 CRLF 失败；原始 CRLF 字节保留于 `artifacts/control_before_crlf/SHA-256SUMS`）。
4. **既有 `*` 旁车归一正例**：原始 Git Bash 默认 `*` Windows 旁车上新脚本 rc=0、`sha256sum -c` rc=0（r1 成果不回退）。
5. **负例 11/11**：缺 3 平台资产逐个、空资产、旁车哈希篡改（含 `*` 前缀）、资产字节篡改、空旁车、纯换行旁车、缺旁车、错文件名 —— 全部 rc=1 且无 Traceback。
6. **YAML / 结构 / pin / 守卫**：`yaml.safe_load` PASS；除 Verify run 块外结构与基线完全相等；全部 actions 为 40-hex SHA pin；`macos-latest|macos-1[0-9]` 在 `.github/workflows/` 真实 grep 与 Python re 均 0 命中，注入负探针检出 2 处。未加回 macOS runner。

## 范围与未验证边界（如实披露）

- Finding `ADJ-R1-2`（卡片 description / check_items 的 macOS 字面措辞）`owner_route=planner` 且非阻断：本棒只复查不改，macOS 继续走 AC-05 已声明的替代渠道，绝不加回 macOS runner。
- 远端 GitHub Actions 未触发（无发布/触发授权）；本地为 YAML 结构 + 真实 Git Bash 旁车与原样脚本 dry-run（资产为确定性仿真测试字节，非 CI 编译二进制），未在独立 Linux 主机上重跑（CI `github-release` 运行于 `ubuntu-latest`）。
- T1 真实远端 GitHub Release 发布与下载→校验→放置→`cw daemon ping` 未执行：发布需用户显式授权，Executor 严禁打 tag/推送/触发 workflow/发布 Release；留待授权后由 Tester 补验。未执行 apply/close/supersede/step.resolve。
