# AC-RG-03-3 验收证据

## 1 头部

| 项 | 值 |
|---|---|
| AC | AC-RG-03-3 |
| 所属 REQ | REQ-RG-03 |
| feature | daemon-resource-governance |
| 判定 | **PASS**（人工审阅类） |
| 采集时间 | 2026-11-30 07:40:29+0800 |
| 承接任务 | T6 |
| AC 断言 | 盘点证据文档存在且覆盖「启动路径无全量加载点」结论与代码位置（文档审阅 / manual） |

## 2 环境指纹

| 仓库 HEAD（code_revision） | `d028e60bb94d3aaaf960b7976f3bab955a52f58b` |
| 证据 worktree | `C:/git_work/callwarden-wt-tester`（未提交改动 0 个） |
| OS | Windows-11（见 revision.json） |

## 3 验收方式（ac-map 冻结）

文档审阅（audit）：无自动化 nodeid，不产生 junit/统计；按冻结判据人工实读复核。

## 4 统计

不适用（无自动化批次）。

## 5 必需 nodeid 完成表

不适用（无自动化 nodeid）。

## 6 关键输出

不适用（无自动化批次）；审阅对象与实读记录见第 7 段。

## 7 判读

### 覆盖依据

本 AC 的证据采集方式在 ac-map 中冻结为「文档审阅（audit）」，不产生自动化 nodeid，故不走六条件门，按人工审阅流程取证：审阅对象 + 判据 + 实读复核结论 + 发现均见下方审阅记录。

### 六条件逐条结论

| # | 条件 | 结论 | 依据 |
|---|---|---|---|
| 1 | run_revision == code_revision 且改动文件零漂移 | N/A | 本 AC 为文档审阅类（无自动化 nodeid），六条件不适用；判定依据见第 7 段「人工审阅判据」 |
| 2 | required nodeid 全部 passed | N/A | 同条件 1：无自动化批次，不适用 |
| 3 | failures / errors / collection_errors 均为 0 | N/A | 同条件 1：无自动化批次，不适用 |
| 4 | required 集合内 skipped / xfail 为 0 | N/A | 同条件 1：无自动化批次，不适用 |
| 5 | deselected ∩ required = ∅ | N/A | 同条件 1：无自动化批次，不适用 |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | N/A | 同条件 1：无自动化批次，不适用 |

### 覆盖缺口

- 本 AC 无自动化 nodeid（ac-map 冻结为文档审阅），因此六条件门**不适用**；本 PASS 来自人工审阅 + HEAD 实读复核，可被第三方按上述行号/函数名独立复现，但不产生 junit 记录（junit 段落为空是预期形态，不是漏采）。

### 人工审阅记录

**审阅对象**：`.design/daemon-resource-governance/evidence/startup-load-inventory.md`（4976B 量级，5 章 + 逐项代码位置索引表）。

**审阅判据（3 条，全部要求成立）**：
1. 文档存在且给出明确结论句（不是只罗列材料）；
2. 结论覆盖「启动路径无全量加载点」，且有可核验的代码位置支撑；
3. 代码位置在当前 HEAD 上能被独立复核（函数/分支真实存在且语义与文档一致）。

**实读复核（在证据 worktree d028e60 上逐项核对）**：
- 判据 1 ✔ §「结论（先行）」首句即「daemon 启动路径不存在『把已有索引全量载入内存』的加载点」。
- 判据 2 ✔ 五项 check_item 均给出代码位置（①遍历 dispatch ②pending==0 跳过 ③parse_retry 有序才 publish ④结论 ⑤启动日志现状，附 contracts.md L135 对照）。
- 判据 3 ✔（结论层）实读确认关键分支仍如文档所述：`src/daemon/workspace.rs:4442` `if pending_for_workspace == 0 { ReplicationResult{success:true, ..Default::default()} }` ——0-pending 直接返回空成功结果，不进入 Replicator、不触碰 snapshot publisher，随后 `else if workspace_id_num != 0 && !db_path.is_empty() && self.snapshot_publisher.is_some()` 才走构建分支；`src/snapshot.rs:320 gc_generations` 与 `:492 evict_idle` 存在性一致。启动入口两个平台副本实读存在：`src/bin/cw_daemon.rs:2373`（unix）/ `:4207`（windows），生产调用点 `:1577`（serve@1314）/ `:3803`（serve@3557）。

**审阅发现（不推翻结论，但必须记录）**：
1. **行号漂移**：文档基准为「commit 64dc1f2 之后」，HEAD d028e60 上多项行号已失效——文档 ①`cw_daemon.rs L1170-1237 / L2847-2914 / 调用点 L442-448` 实为 `L2373 / L4207 / L1577、L3803`；文档 ②`workspace.rs L4105-4109 / L4110-4115` 实为 `L4437 / L4442-4448`。原因：T6 step#1 补日志与其他提交使文件增长。**函数名锚点仍全部有效**，结论不受影响。
2. **§⑤ 已过期**：文档称「启动路径无逐 ws 日志、无三类计数（gap）」，该 gap 已由 T6 step#1 补齐（HEAD 上 `classify_startup_recover` L119 / `format_startup_recover_ws_line` L138 / `format_startup_recover_summary_line` L153，由 AC-RG-03-2 的用例断言）。
3. 两处编号笔误：§②正文写「L4105-4109」，同文索引表写「L4105-4109」但结论段引用「workspace.rs L4126-4137」deferred 分支，HEAD 上 deferred 分支实际在 L4452 之后。

**审阅结论**：判据 1/2/3 全部成立 → PASS。行号漂移属文档维护问题，不构成结论失效；建议后续把行号锚改为「函数名 + grep 锚点」以抗漂移（已记入建议，不影响本 AC 判定）。

## 8 附件指针

- 审阅对象：`.design/daemon-resource-governance/evidence/startup-load-inventory.md`
- 渲染配置：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\ac-judgments.json`
- 修订记录：`C:\git_work\callwarden\.design\daemon-resource-governance\evidence\revision.json`
