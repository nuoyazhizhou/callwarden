# CG-D1P-GOV-1 决策：治理 schema 与任务库统一（仅决策文档）

- 任务：`T-1796783095330-9798f850`
- 步骤：`S-1796783095349-98b47f84`（decision，序号 1）
- 决策角色：Executor 代拟（`owner_route=planner`），**最终批准权在用户**
- 日期：2026-12-09
- 状态：**建议方案 B，待用户批准**（本卡不实施迁移）
- 事实基线：[cgd1p-gov1-precheck.md](cgd1p-gov1-precheck.md) §2-§5（2026-12-09 只读实查）

## 1. 决策问题

治理 schema（`repos` / `workspaces` 扩展列 / `workspace_aliases`）与任务卡分别在两个库：

- `governance.db`：完整治理 schema（ADR-004 归属），但运行期不再是 `task_db_path`；
- `callwarden.db`：当前 `task_db_path`，legacy codegraph 旧库，**缺治理扩展列**，且按 CG-D3 计划要移入
  `backups/` 退休。

需要决定：**唯一治理权威放在哪个库**，以及如何收敛两库已双向漂移的任务数据（仅 A 20 张 / 仅 B 56 张）。

## 2. 候选方案

### 方案 A：`callwarden.db` 升为唯一「治理 + 任务」库

- 做法：把 `repos`、`workspaces` 扩展列、`workspace_aliases` 等治理对象迁入 `callwarden.db`；
  `governance.db` 降级为备份。
- 优点：不动 `task_db_path`，无第二次切库部署；当前 20 张在库新卡零迁移。
- 否决理由：
  1. **违背 ADR-004（已决策 D-S1）**：治理数据与 workspace 身份归 `governance.db`，图谱库只以整数键引用；
  2. **阻塞 CG-D3 退役**：`callwarden.db` 是 D3 观察期结束要移入 `backups/` 的 legacy 库，
     让它成为长期治理权威会使 D3 目标自相矛盾；
  3. **备份语义倒置**：图谱库可整体重建，治理数据不可再生；把不可再生数据放进 `callwarden.db`
     会让「治理备份」再次被图谱体积拖慢（正是 ADR-004 要消除的问题）。

### 方案 B（推荐）：治理权威回到 `governance.db`，`callwarden.db` 按 D3 退休

- 做法：
  1. **并集合并**：把仅在 `callwarden.db` 的 20 张卡（含 steps / events / verdict / lease / contract 关联行）
     按 id 幂等 upsert 进 `governance.db`；反向 56 张卡已存在，不覆盖、不删除；
  2. 合并完成并核对计数后，把 `daemon.json.task_db_path` 切回 `governance.db` 并受控重启；
  3. 验收 `graph_model.*` RPC、`cw status files` K 层计数、`cw task show` 卡片可见性；
  4. `callwarden.db` 不再承接新任务，按 CG-D3 观察期路径退休（`backups/` 保留 30 天，不删除）。
- 优点：与 ADR-004 一致；治理/图谱职责回到设计态；D3 退役计划不被阻塞；`repos/workspaces` 无需搬迁。
- 风险与缓解：
  - 再次切库（`cgd2` 已演练过同型回滚）：切换前对两库各做快照；回滚 = 把 `task_db_path` 切回
    `callwarden.db` 并重启，两库均保留（只增量导回，不覆盖）；
  - 并集合并可能冲突（同 id 不同内容）：以 `created_at` 较新侧为准，冲突逐条列出并在迁移报告中披露；
  - 20 张新卡状态含 `closed`/`review`，合并必须保留 `task_verdict_events` / lease 历史，禁止重算状态。

### 方案 C：双库并存 + 只读路由

- 做法：保留两库，按 RPC 类型分别路由（任务读 A、治理读 B）。
- 否决理由：漂移会持续（本次已双向 20/56）；违反单一权威；任何跨库一致性都只能靠人工核对，
  与 ADR-004「禁止跨库事务」的约束叠加后没有可验证的正确性边界。

## 3. 推荐结论

**推荐方案 B。** 理由收敛为三条：

1. 表归属已有权威决策（ADR-004），本卡不应以部署偏差反向改写架构；
2. `callwarden.db` 的可退役性是 CG-D3 的前置目标，方案 A 会让 D3 无法收口；
3. 并集合并 + 受控切库是已验证过的操作型路径（`cgd2` 同型回滚演练），风险可控且可回滚。

## 4. 实施前置条件（不在本卡执行）

| # | 前置 | 说明 |
| --- | --- | --- |
| P1 | **用户批准方案 B** | 本卡只输出决策；未批准前不得建迁移/切库卡 |
| P2 | 两库快照 | 迁移前对 `governance.db` 与 `callwarden.db` 各做文件级备份并记录 hash |
| P3 | 并集迁移脚本（独立卡） | 按 id 幂等 upsert tasks/steps/events/verdict/lease/contract；只增不删；输出逐表计数报告 |
| P4 | 冲突裁定规则 | 同 id 内容不一致时以 `created_at` 较新侧为准，逐条披露 |
| P5 | 切库与回滚卡（独立卡） | 改 `task_db_path` → 受控重启 → 验收；回滚=切回并重启 |
| P6 | CG-D3 交接 | 确认 `callwarden.db` 不再有写入后，才进入观察期起算 |

## 5. 验收判据（未来实施卡使用，本卡不执行）

- `cw task show <id>` 对两库差集内的全部卡片可用（20 + 56 全部可见）；
- `graph_model.*` RPC 不再返回 `E_GOVERNANCE_DB_UNAVAILABLE`；
- `cw status files` 能切 K 层计数（不再 fail-soft 回落 2301）；
- 迁移报告逐表行数可对账，且源库零删除；
- 回滚演练通过（切回 `callwarden.db` 后卡片仍全部可见）。

## 6. 影响与不变量

- 本卡**不修改**任何库、配置或运行进程；决策生效需 P1-P6 全部满足；
- 不变量：治理操作正确性不依赖图谱库存在（ADR-004 §后果）；
- 未决项：`governance_db_path` 是否显式写入 `daemon.json`（当前为默认解析），交由切库卡一并决定。

## 7. 相邻缺口

| 编号 | 缺口 | 归属 |
| --- | --- | --- |
| G-D1P-GOV-1-M1 | 并集迁移脚本与冲突裁定实现 | 独立实施卡（需批准） |
| G-D1P-GOV-1-M2 | 切库 + 重启 + 回滚演练 | 独立实施卡（需批准） |
| G-D1P-GOV-1-M3 | CG-D3 观察期起算条件复核（依赖本决策落地） | D3 收口卡 |
