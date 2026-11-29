# daemon 反复被回收 — 任务图与建单回执（R0）

- **feature**: daemon-liveness
- **阶段**: R0（建单回执；本文件是**唯一** REQ↔卡片↔task_id 映射表，其他工件只引用不复制）
- **生成时间**: 2026-11-29 08:30 +0800
- **依据 HEAD**: `d5eef90`
- **workspace 配对**: workspace_id=1193（`c:/git_work/callwarden`，active）
- **建单通道**: `cw task create` CLI（daemon 存活；沿用 mcp-identity-wiring/preq 的 CLI 建单先例）
- **需求编号**: REQ-GAP（详见 requirements-brief.md §0）
- **与上一张卡关系**: **续卡/补强，非 supersede**——T-1795507699058-41d9fcbc 已 closed，不重开；本卡承接其 F6 子卡明示接受的残留风险 O-R6。

---

## 1. 批次与任务表（1 张，4 steps）

| # | task_id | REQ | 卡片（符号锚定 title） | steps | blocked-by | 批次 |
|---|---|---|---|---|---|---|
| T1 | `T-1795912295988-d2241a30` | REQ-GAP | `daemon_autostart.py:_popen_detached_win32 fix job 拒绝 breakaway 时静默降级改为中介启动并补 daemon 死亡可观测（续 F6，根修卡 T-1795507699058-41d9fcbc 残留 O-R6）` | 9（4 步骤组） | 无 | 1 |

> 建单回执见 §4。soft warning：9 steps / 7 files 提示可用 task_split 拆父子卡，不阻断；本卡保持单卡（步骤严格串行、同文件为主，拆卡反而增加协调面），是否拆分由 executor/主理人在 step#0 定论后决定。

## 2. Steps ↔ 契约 ↔ AC ↔ target_file 白名单

| step | action | 契约（contracts.md） | AC（ac-map.md） | target_file 白名单（精确，逐条） |
|---|---|---|---|---|
| #0 | audit | —（E1/E3 实验，无生产代码） | AC-03-1、AC-01-4 | `.design/daemon-liveness/experiment-results.md`（新建；E1 哑进程实验 3 轮 JSON + E3 pid 33172 被动观察记录；实验脚本在 `payloads/`，不修改任何生产文件） |
| #1 | instrument | C1 + C4 | AC-01-1、AC-01-3 | `server/daemon_autostart.py`（C1 降级事件持久化 + 两处 spawn 点 stderr 重定向持久日志）；`server/host_process_registry.py`（C4 stale 回填补死亡口径）；`tests/test_host_process_registry.py`（C1/C4 用例） |
| #2 | fix | C2 + C3 | AC-02-1、AC-02-2、AC-02-3、AC-02-4 | `server/daemon_autostart.py`（C2 中介 spawn + C3 降级分支改造）；`scripts/refresh_shared_runtime.ps1`（C5 同款修复 + LogPath 接线）；`tests/test_daemon_autostart_windows.py`（中介分支/801 兼容/5 显式失败用例） |
| #3 | test | E2 实验 + 回归 | AC-02-2、AC-03-2、AC-03-3、AC-03-4 | `tests/test_daemon_liveness_experiment.py`（新建；E2 隔离 daemon 生命周期实验的自动化壳）；`.design/daemon-liveness/experiment-results.md`（追加 E2 结果 + 24h 跨会话观察） |

**串行理由**：#0 的实验结论决定 #2 的方案细节（若 H1 被证伪、H2 升级主假设，#2 改为「外部杀对抗」方案，需重新过门禁）；#1 的观测先于 #2 的修复（无观测则修复效果不可验）；#2 与 #1 同文件（daemon_autostart.py）必须串行。

## 3. 明确不做（防扩卡）

- 不重开/supersede T-1795507699058-41d9fcbc（closed）。
- 不动 `server/daemon_mutex.py`、`cli/daemon_commands.py`、rust_ext 治理面（task_collab*）、schema、role_prompts。
- 不碰共享 daemon（6374）：不重启、不杀、不写其 manifest/registry/DB；实验走 USERPROFILE+DB+endpoint 三重隔离。
- 07:22 部署线刷新失败的**其他**构建/发布问题不并入（仅其 spawn 段随 step#2 覆盖）；如需另立 adjacent 单，由 main 决策。

## 4. 建单回执

- **task_id**: `T-1795912295988-d2241a30`
- **建单时间**: 2026-11-29 08:40 +0800
- **通道**: `cw task create`（daemon 存活；workspace_id=1 / instance=`4baea3ff12c2ea5c` / binding=`tb-T-1795912295988-d2241a30-4baea3ff12c2ea5c` / capture=`wc-4baea3ff12c2ea5c-3531624660` / assignment=`A-90a30e2724959cdac3416aa0`）
- **steps**: 9（audit×1 / instrument×3 / fix×3 / test×2），target_file 白名单 7 文件，与 §2 表一致
- **soft warning**: 「9 steps and involves 7 files. Consider using task_split」——不阻断；单卡保留理由见 §1 注
- **建单工具留痕**: `payloads/_create_card.py`（subprocess 传参，规避 PowerShell 5.1 多行参数拆断缺陷；`--workspace-id` 必须用 daemon 权威 id=1，1193 为源目录注册 id，传 1193 报 E_WORKSPACE_PROJECT_MISMATCH）

## 5. 认领与验收流程

- executor 认领 #0 → 产 experiment-results.md（E1+evidence）→ reviewer 确认 H1 结论 → 依次 #1 → #2 → #3。
- 每个 step 完成后 `task.report` + evidence 落 `evidence/<task_id>/`；最终 `task.apply` + `task.close` 按 governance 流程。
- AC-03-3 的 24h 观察可在卡 close 后以补充 evidence 形式续记（卡内先记 PARTIAL + 续观察约定）。
