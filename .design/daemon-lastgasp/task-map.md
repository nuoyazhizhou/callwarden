# daemon last-gasp 退出记录 — 任务图与建单回执（R0）

- **feature**: daemon-lastgasp
- **阶段**: R0（建单回执；本文件是**唯一** REQ↔卡片↔task_id 映射表，其他工件只引用不复制）
- **生成时间**: 2026-11-29 17:35 +0800
- **依据 HEAD**: `fb212dc`
- **workspace 配对**: workspace_id=1（daemon 权威 id；1193 是源目录注册 id，传 1193 报 E_WORKSPACE_PROJECT_MISMATCH）
- **建单通道**: `cw task create` CLI（daemon 存活；沿用 daemon-liveness/payloads/_create_card.py 的 subprocess 传参先例，规避 PowerShell 5.1 多行参数拆断）
- **需求编号**: REQ-GAP（详见 requirements-brief.md §0）
- **承接关系**: daemon-liveness 卡 `T-1795912295988-d2241a30`（closed/completed，终审 PASS V-30fefc75）终审 F-1 的续办单——承接其 AC-01-2 的 last-gasp 半边；**续卡/补强，非 supersede**，不重开原卡。

---

## 1. 批次与任务表（1 张，5 steps）

| # | task_id | REQ | 卡片（符号锚定 title） | steps | blocked-by | 批次 |
|---|---|---|---|---|---|---|
| T1 | `T-1795945067436-04adf1c4` | REQ-GAP | `rust_ext/src/daemon/last_gasp new daemon panic hook与优雅退出埋点写runtime last-gasp.jsonl结构化记录（承接daemon-liveness终审F-1，AC-01-2 last-gasp半边，续卡非supersede）` | 5（fix×2 / test×3） | 无 | 1 |

> 建单回执见 §4。steps / 白名单文件数均小于 soft warning 阈值，无拆卡提示；本卡保持单卡（改动面小、严格串行，拆卡增加协调面）。

## 2. Steps ↔ 契约 ↔ AC ↔ target_file 白名单

| step | action | 契约（contracts.md） | AC（ac-map.md） | target_file 白名单（精确，逐条） |
|---|---|---|---|---|
| #0 | fix | C1 | AC-1-1、AC-1-3 | `rust_ext/src/daemon/last_gasp.rs`（new：last-gasp 模块——install_panic_hook / record_exit / last_gasp_path / append_record）；`rust_ext/src/daemon/mod.rs`（+1 行 `pub mod last_gasp;`） |
| #1 | fix | C2 + C3 | AC-1-1、AC-1-2、AC-2-3 | `rust_ext/src/bin/cw_daemon.rs`（main 首行装 hook + windows/unix serve 断点埋点 + hidden `lastgasp-panic-selftest` 子命令） |
| #2 | test | C4 | AC-2-1 | `rust_ext/src/daemon/last_gasp.rs`（#[cfg(test)] 单测：schema/env 隔离/best-effort/hook 端到端） |
| #3 | test | C5 | AC-2-2、AC-3-2 | `.design/daemon-lastgasp/payloads/e2_lastgasp.py`（new：E2 三场景实验壳；三重隔离，不碰共享实例） |
| #4 | test | C5 | AC-2-2、AC-3-1 | `.design/daemon-lastgasp/experiment-results.md`（new：E2 JSON 结果 + 结论 + cargo check/测试回归结论） |

**串行理由**：#0 模块先行（#1 的接线依赖其公开符号）；#1 与 #0 同 crate 且 #1 依赖 #0 的 API 形状；#2 单测随模块落地（与 #0 同文件，必须串行）；#3/#4 依赖 #0/#1 构建出的新二进制（selftest 子命令）才能跑 E2。

## 3. 明确不做（防扩卡）

- 不重开/supersede daemon-liveness 卡 `T-1795912295988-d2241a30`（closed）。
- 不动 stderr 重定向（C1 已落地）：`server/daemon_autostart.py`、`scripts/refresh_shared_runtime.ps1` 均不改。
- 不动 registry 死亡口径（C4 已落地）：`server/host_process_registry.py` 不改；强杀场景由其兜底。
- 不动 `server/daemon_mutex.py`、`cli/daemon_commands.py`、rust_ext 治理面（task_collab*）、schema、role_prompts。
- 不碰共享 daemon（当前 pid 3120 / 127.0.0.1:12690）：不重启、不杀、不写其 manifest/registry/DB；实验走 USERPROFILE+DB+endpoint 三重隔离。
- 启动期早期失败（`return 1`）不写 last-gasp（边界由 daemon-stderr.log 承载，见 requirements-brief §2）。
- cw_daemon.rs 工作树并行线（T8 整改未提交）不由本卡处理；executor 开工前与主理人确认落地顺序（requirements-brief §5 未决项）。

## 4. 建单回执

- **task_id**: `T-1795945067436-04adf1c4`
- **建单时间**: 2026-11-29 17:45 +0800
- **通道**: `cw task create`（daemon 存活；workspace_id=1 / instance=`4baea3ff12c2ea5c` / binding=`tb-T-1795945067436-04adf1c4-4baea3ff12c2ea5c` / capture=`wc-4baea3ff12c2ea5c-86570884` / assignment=`A-1c7f1e98ef923f746e1f8f77`）
- **steps**: 5（fix×2 / test×3），target_file 白名单 5 文件（last_gasp.rs / mod.rs / cw_daemon.rs / e2_lastgasp.py / experiment-results.md；其中 mod.rs 为 last_gasp.rs 同步 1 行声明，已在 step#0 的 target_symbol 中载明），与 §2 表一致
- **soft warning**: 「5 steps and involves 4 files. Consider using task_split」——不阻断；单卡保留理由见 §1 注
- **建单工具留痕**: `payloads/_create_card.py`（subprocess 传参，规避 PowerShell 5.1 多行参数拆断缺陷；`--workspace-id` 用 daemon 权威 id=1）

## 5. 认领与验收流程

- executor 认领 #0 → last_gasp 模块 + 单测（#0/#2 同文件串行）→ #1 接线 → 构建 `cargo check` + `cargo test` → #3 E2 三场景（隔离环境）→ #4 experiment-results.md 收口。
- 每个 step 完成后 `task.report` + evidence 落 `evidence/<task_id>/`；最终 `task.apply` + `task.close` 按 governance 流程。
- 沙箱拦截 E2 时记 N/A 留证并回报主理人裁定补跑环境（requirements-brief §5 未决项）。
