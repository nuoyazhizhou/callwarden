# 功能盘点批次计划与进度（cw 任务 T-1796809247954-b97d410c）

- 主清单：[00-文件清单.md](../00-文件清单.md)（10 个目录共 **636** 个 md 文件）
- 产出目录：`deliverables/feature-inventory/`
  - `stage1/` = 逐批提取中间产物（每个子代理只写自己的一个文件）
  - 最终按模块分文件（待产出，见文末步骤 3）
- 状态判定依据优先级：文档内部状态标记 > 文档结论性陈述 > `docs/design/implementation-status.md`（只读参考）
- 状态枚举：已实现 / 未开发 / 部分实现 / 废弃 / 待核验；纯执行/验证记录类文档写占位行

## 批次定义与状态（29 批）

| # | 批次名 | Glob 范围（相对 c:\git_work\callwarden） | 预期数 | 状态 |
|---|--------|------------------------------------------|--------|------|
| 1 | A-agents-claude-qoder-specs-trae | .agents/tasks/**；.claude/artifacts/designs/**；.claude/artifacts/plans/**；.qoder/plans/**；.specs/backlog-46-report-rc-semantics/**；.trae/documents/**；.trae/specs/** | 26 | ✅ 完成（26） |
| 2 | B1-design-misc | .design/parking-lot.md；.design/adjudicator-independence-gap/**；.design/gate-holder-report/**；.design/o06-tech-debt/**；.design/ws-migrate-bootstrap/**；.design/lease-role-canonical/**；.design/t6-02-card-fix/** | 15 | ✅ 完成（15） |
| 3 | B2-design-gates | .design/architecture-adr-convergence/*.md（仅根目录 3 个）；.design/cli-gate-direct-tests/**；.design/contract-revise-identity-gate/**；.design/identity-policy-slot-parity/**；.design/receipts-audit-T-1795466935294-3433ca6c/** | 31 | ✅ 完成（31） |
| 4 | B3-preq-root | .design/preq/*.md（仅根目录） | 23 | ✅ 完成（23） |
| 5 | B3-preq-evidence | .design/preq/evidence/** | 19 | ✅ 完成（19） |
| 6 | B4-skillpkg-rustgap | .design/skillpkg-guard/**；.design/rust-gap-write-audit-read/** | 25 | ✅ 完成（25） |
| 7 | B5-ws-identity-legacy | .design/ws-identity/**；.design/legacy-drift-production-fix/** | 19 | ✅ 完成（19） |
| 8 | B6-pytest-dryrun | .design/pytest-baseline-reconciliation/**；.design/test-cw-dryrun-20261122/** | 18 | ✅ 完成（18） |
| 9 | C1-daemon-core | .design/daemon-autostart-followups/**；.design/daemon-build-graph-jsonl-pipeline/**；.design/daemon-lastgasp/**；.design/daemon-liveness/** | 16 | ✅ 完成（16） |
| 10 | C2-daemon-resroot | .design/daemon-resource-governance/*.md（仅根目录） | 9 | ✅ 完成（9） |
| 11 | C2-daemon-resevidence | .design/daemon-resource-governance/evidence/** | 23 | ✅ 完成（23） |
| 12 | E1-cg-abc | .design/architecture-adr-convergence/evidence/cg-a*.md；cg-b*.md；cg-c*.md | 19 | ✅ 完成（19） |
| 13 | C3-daemon-hang-mcp | .design/daemon-workspace-test-hang/**；.design/mcp-identity-wiring/** | 16 | ✅ 重跑完成（16） |
| 14 | D-supersede | .design/supersede-terminal-state/**（含 evidence 及 T-1796090376982-888a4f2c 子目录） | 19 | ✅ 重跑完成（19） |
| 15 | E2-cg-rest | .design/architecture-adr-convergence/evidence/cg-*.md，排除 cg-a/cg-b/cg-c 开头 | ~30 | ✅ 重跑完成（36：cg-d1 15 / cg-g 18 / cg-r 3） |
| 16 | E3-cgd1p | .design/architecture-adr-convergence/evidence/cgd1p*.md | 21 | ✅ 完成（21） |
| 17 | E4-cgd-rest | .design/architecture-adr-convergence/evidence/ 下：cgd1-*.md；cgd2*.md；cgd3*.md；cgd13*.md；cgc*.md | ~35 | ✅ 完成（42） |
| 18 | E5-task-7-10 | 同目录 evidence/ 下：task7*.md；task8*.md；task9*.md；task10*.md | 23 | ✅ 完成（23） |
| 19 | E6-task-12-17 | 同目录 evidence/ 下：task12*.md ～ task17*.md | 28 | ✅ 完成（29） |
| 20 | E7-t19-25 | 同目录 evidence/ 下：t19*.md ～ t25*.md | 33 | ✅ 完成（33） |
| 21 | E8-misc-evidence | 同目录 evidence/ 下：stage*.md；supersede*.md；daemon*.md；runtime*.md；decision*.md；untracked*.md | 13 | ✅ 完成（13） |
| 22 | F1-trae-cn-main | .trae-cn/*.md；.trae-cn/specs/**；.trae-cn/evidence/** | 34 | ✅ 完成（34） |
| 23 | F2-trae-cn-memory | .trae-cn/memory/** | 25 | ✅ 完成（25） |
| 24 | G1-workbuddy-main | .workbuddy/*.md；.workbuddy/artifacts/**；.workbuddy/evidence/**；.workbuddy/output/**；.workbuddy/reports/**；.workbuddy/scripts/** | 28 | ✅ 完成（28） |
| 25 | G2-wb-mem-08 | .workbuddy/memory/2026-08*.md | 15 | ✅ 重跑完成（15） |
| 26 | G2-wb-mem-09 | .workbuddy/memory/2026-09*.md | 25 | ✅ 重跑完成（25） |
| 27 | G2-wb-mem-1011 | .workbuddy/memory/2026-10*.md；2026-11*.md | 23 | ✅ 重跑完成（23） |
| 28 | G2-wb-mem-rest | .workbuddy/memory/2026-12*.md；adjudicator*.md；MEMORY*.md；wt*.md | 11 | ✅ 完成（11） |

**覆盖率核验（2026-12-09）**：636/636，缺失 0，多余 0。全部 28 批完成。

## 子代理提示词模板（每批 = 模板 + 批次范围）

```text
你在为 Call Warden 项目（仓库根 c:\git_work\callwarden）做文档功能盘点（cw 任务 T-1796809247954-b97d410c）。目标是判断文档中提到的功能哪些已实现、未开发、部分实现、已废弃，供后续按模块整理。

你的批次：<批次名>

执行步骤：
1. 用 Glob 在 c:\git_work\callwarden 下枚举以下范围的全部 .md 文件：
   - <批次范围>
   先列出完整清单确认数量（预期约 N 个）。
2. 逐个 Read（不要跳过任何文件），从每个文件提取「功能点」：该文档描述/规划/修复/验证的功能或能力。一份文档可提取多个功能点，也可只有 1 个。
3. 对每个功能点判定状态：
   - 已实现：文档内有完成标记（closed/通过/已交付/已落地）或明确陈述已实现
   - 未开发：文档标记 pending/open/planned/未启动，或明确说"尚未实现/不存在"
   - 部分实现：in_progress/部分完成/有明确缺口
   - 废弃：标记 deprecated/superseded/已废弃/不再采用
   - 待核验：文档无状态信息且无法判断
   判定依据优先级：文档内部状态标记 > 文档结论性陈述。需要时可只读参考 c:\git_work\callwarden\docs\design\implementation-status.md（项目权威实现状态总览）辅助判断，但不要过度推断。
4. 将结果只写入这一个文件：c:\git_work\callwarden\deliverables\feature-inventory\stage1\<批次名>.md，格式：
   # Stage1 提取：<批次名>
   处理文件数：N
   ## 已处理文件
   - <相对路径>（逐文件列出，用于覆盖率核验）
   ## 功能点
   | 功能点 | 状态 | 来源文档 | 备注/证据 |
   纯执行/验证记录类文档若无独立功能点，写一行：| （执行/验证记录，无独立功能点）| - | <路径> | <一句话概括> |
5. 回报（≤200 字）：处理文件数、功能点数、状态分布、值得注意的发现。

硬性约束：
- 只读源文件，禁止修改/删除任何源文件
- 禁止运行 cw 命令、禁止读写任何数据库
- 除上述 stage1 输出文件外不得写任何文件
- 来源文档一律写相对 c:\git_work\callwarden 的路径
```

## 后续步骤

1. **派发剩余批次**（#13-#28，共 16 批；并发上限 5，每波 5 个），按上表范围与模板生成提示词；完成后更新本表状态。
2. **覆盖率核验**：PowerShell 提取 `stage1/*.md` 中「## 已处理文件」小节的相对路径并集，与 `00-文件清单.md` 的 636 个文件比对；缺失文件补派批次。
3. **统一筛选去重（用户要求的"再筛一次"）**：按模块方向派 consolidation 子代理，每个只读相关 stage1 文件，去重合并后产出最终模块文件到 `deliverables/feature-inventory/`（如 `01-治理与任务系统.md`、`02-图引擎与K层切库.md`、`03-CLI与MCP工具面.md`、`04-daemon与运行时.md`、`05-性能与资源治理.md`、`06-测试与质量.md`、`07-专项修复与安全.md`、`08-废弃与历史遗留.md`、`09-汇总统计.md`——可按实际内容调整，保持每个文件较小）。
4. **汇总回复用户**：各模块文件 computer:// 链接 + 总体统计（已实现/未开发/部分实现/废弃/待核验 数量）+ 主要发现。

## 红线（全程有效）

- callwarden.db 零写入（基线 sha256 `a03ba6c99b5cd5b606ae51f8c239f75953f26842a77a829d3e60d541821a9e56`，观察期至 2026-12-16）；不跑 `cw refresh --all`
- 子代理禁止运行 cw 命令、禁止读写数据库、禁止修改源文件
- 不吸收 3 个无关 untracked（deliverables/software-company/*.md）
