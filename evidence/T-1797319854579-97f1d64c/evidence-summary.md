# OBS-001 · Executor 证据摘要

- task_id `T-1797319854579-97f1d64c` · step_id `S-1797319854589-98961ef0` · assignment `A-6d4b63617f8050699576951a`
- 基线 `902e040c5ca385e3917d1ba1c3f006dc8fd66399`；冻结说明 SHA256 `8f7c0686fbda8169b1d4320e79c4af8cb5a65b3accb85245653c1ff6cd62f6b3`（实测一致）
- 独立工作树 `C:/Users/wanpi/WorkBuddy/Worktrees/callwarden/obs-001-1797319854579`（baseline checkout，仅两文件改动）
- 身份 `workbuddy-obs001-executor-20261214` / instance `workbuddy-obs001-executor-inst-20261214` / session `sess-20261214-obs001-executor-01` / model `tencent-hunyuan-hy` / role `executor`
- 权威 workspace 1 / `4baea3ff12c2ea5c`；report snapshot `0112b5ba221694a1`（daemon registry 实读，非推导）

## 【改动】文件:符号 —— 一句话说明

- `TOOLS.md:脚本与报告` —— 去掉指向 gitignored `tests/_bench_cw_vs_grep_report.md` 的“最新报告”链接，改为链接受跟踪的 `_bench_cw_vs_grep_report_raw.json` 与已链接的生成脚本，并说明 Markdown 报告仅为可选本地生成物。
- `docs/architecture.md:Daemon 架构/实现` —— 将已删除的 `transport.rs` / `UnixTransport` / `NamedPipeTransport` 主通路描述替换为源码实证的单轨 HTTPS+mTLS：`http_server.rs::run_http_transport` + `server.rs::spawn_http_transport[_prebound]`，并注明 UDS/命名管道不再是主通路。
- 未改生成工具、测试、治理规则、运行时、生产模板、入口绑定或其他任务文件；`git status --short` 仅上述两文件。

## 【验证】命令原文 + 关键输出

冻结 required 集先行写入 `reports/required-set.txt`，SHA256 `4bd20683b9af5c12086806e914daf9e85ffb51abb3a4ac60509edcc5be63a279`，运行期间未增删。

| 门禁 | 结果 |
|---|---|
| R1 `git ls-files --error-unmatch`（7 文件） | 7/7 受跟踪；`git check-ignore -v` 命中 `.gitignore:169`；`transport.rs` ABSENT |
| R2 链接校验（两棵仅含跟踪文件的干净导出） | baseline 恰有 2 处 `E_LINK_BROKEN`（TOOLS.md:397、architecture.md:1091）；candidate 两文件均 `[]`，无新增 |
| R3 `validate_template_compliance.py` | 结构化合规检查通过 |
| R3 `validate_template_compliance.py --self-test` | 32 通过 / 0 失败 |
| R4 `pytest tests/test_p3c_governance_docs.py tests/test_role_prompt_skill.py` | 69 passed in 3.85s；JUnit 69 passed / 0 failed / 0 error / 0 skipped |
| R5 冻结冒烟 `smoke.txt` r2（6 文件） | 167 passed in 43.84s；JUnit 167 passed / 0 failed / 0 error / 0 skipped；nodeid 前缀逐项匹配 6 个冻结文件 |
| R6 `git diff --check` | rc=0，无输出；`git status --short` 仅两白名单文件 |

JUnit 逐 nodeid 完成表：`reports/junit-governance-nodeids.md`、`reports/junit-smoke-nodeids.md`；机器判读 `reports/junit-summary.json`（两项 `ok=true`）。无跳过、无漏选、无重跑刷绿。

## 【风险】遗留问题 / 未覆盖路径 / 下一步依赖

1. `docs/architecture.md` 更早的“跨平台端点设计 / HTTP MVP Transport Profile v1（开发 overlay）”段仍把 UDS/命名管道写成主体、把 HTTP 写成 dev overlay，与当前单轨 HTTPS+mTLS 源码不一致；按冻结说明“只改两段、不改历史设计和策略”本次未动，作为相邻事实差异留待 Planner/后续卡处理。
2. 本卡为隔离候选，未安装、未重启、未部署、未推送、未合并；集成发布延期。
3. Executor 不兼任 Reviewer/Tester/Adjudicator；同版 verdict、验收与裁决需独立会话与独立租约，本摘要不含这些事件。
4. 报告/验收/裁决必须固定到同一候选 commit；commit 后需回读 daemon 投影确认 `review_pending` 后再交接。

## 证据哈希

完整清单见 `reports/manifest.sha256`（含 required 集、候选 patch、JUnit XML、nodeid 表、原始日志、候选与基线文件哈希）。禁止凭据入证据目录。
