# CG-D1P-GOV-1 audit：决策文档收口核对

- 任务：`T-1796783095330-9798f850`
- 步骤：`S-1796783095349-98bb8c98`（audit，序号 2）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 结论：决策与事实基线、ADR-004 引用一致；本卡只交付决策文档，**迁移/切库未执行**，状态如实标注「待用户批准」。

## 1. 硬门禁

| 门禁 | 结论 | 证据 |
| --- | --- | --- |
| D1 事实可复核 | PASS | `cgd1p-gov1-precheck.md` §2 表/行数、§3 双向差集（20/56）、§4 `task_db_path` 现值均来自 `mode=ro` 查询 |
| D2 决策要素完整 | PASS | `cgd1p-gov1-decision.md` §2 三方案 + 否决理由、§3 推荐、§4 P1-P6 前置、§5 验收判据、回滚条件 |
| D3 与既有权威一致 | PASS | 引用 ADR-004 §决策 1/4 与 §后果；说明 CG-D1P-RUNTIME 造成的部署偏差来源 |
| D4 不越权 | PASS | `git diff` 仅三份证据文档；无生产代码、无库写入、无配置改动、未启停 daemon |

## 2. 决策状态（如实披露）

- 状态：**建议方案 B，待用户批准**；`P1` 是硬门，未批准前不得创建迁移/切库实施卡；
- 本卡不构成「已实施」：`task_db_path` 仍为 `callwarden.db`，`graph_model.*` RPC 仍不可用，
  `cw status files` 仍 fail-soft 回落 legacy 口径；
- 两库仍双向漂移（20/56），任何单侧覆盖都会丢卡——这是方案 B 必须先做并集合并的原因。

## 3. 后续实施卡拆分建议（本卡不创建）

| 建议卡 | 范围 | 依赖 |
| --- | --- | --- |
| GOV-1-M1 并集迁移 | 按 id 幂等 upsert tasks/steps/events/verdict/lease/contract；只增不删；逐表计数报告；冲突按 `created_at` 较新侧并逐条披露 | P1 用户批准 + P2 两库快照 |
| GOV-1-M2 切库与回滚 | 改 `task_db_path` → 受控重启 → `graph_model.*` / `status files` / 卡片可见性验收；回滚=切回并重启 | M1 计数对账通过 |
| GOV-1-M3 D3 起算复核 | 确认 `callwarden.db` 零写入后，把本决策结果并入 D3 观察期起算条件 | M2 完成 |

拆分理由：M1 是数据迁移（可独立取证与回滚），M2 是部署变更（涉及 daemon 重启与配置），
二者验收目标不同，且 M2 失败需在不影响 M1 产物的情况下回滚，不能合并为一张卡。

## 4. 红线核对

- 零库写入：全程 `sqlite3 mode=ro`；未建表、未迁移、未删除任何数据；
- 未改 `daemon.json`、未启停 daemon、未执行 `cw refresh --all`；
- 未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1 其它卡；
- 未吸收 3 个无关 untracked（`deliverables/software-company/*.md`）；
- 白名单核对：仅 `cgd1p-gov1-precheck.md` / `cgd1p-gov1-decision.md` / `cgd1p-gov1-audit.md` 三份文档。

## 5. 相邻缺口

| 编号 | 缺口 | 说明 |
| --- | --- | --- |
| G-D1P-GOV-1-M1 | 并集迁移实现 | 需用户批准方案 B 后建卡 |
| G-D1P-GOV-1-M2 | 切库 + 回滚演练 | 同上 |
| G-D1P-GOV-1-M3 | CG-D3 观察期起算条件复核 | 依赖 M2 |
| G-D1P-GOV-1-CFG | `governance_db_path` 是否显式写入 `daemon.json` | 当前默认解析；交 M2 一并决定 |
