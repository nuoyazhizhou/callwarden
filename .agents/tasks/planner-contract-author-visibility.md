# 合同作者可见性与 adjudicator 独立性：规划报告

- 任务：T-1795947803585-13de2d74（Task Contract r2，hash sha256:1cb61be28ed812df224196929fa0c9bc10ce7fa3f99d0d77e71941634a39900b）
- 角色：callwarden-alm-planner。只读规划；未写生产代码；未创建或修改任务、lease、verdict；未调用 apply/close。
- 依据 HEAD：7f8138e（工作树有 68 个未提交条目，本报告未改动它们）
- 检索方式：`rg` 在本机不可用，改用 Select-String 只读检索。

## 1. 问题定义与证据

问题有三点：(a) 无只读入口能核实 r2 的提交者；(b) adjudicator 身份曾以 executor 身份持有本任务 lease，独立性不成立；(c) PASS 裁决 V-7dbee7e50aa17eb27e1b1ad5 的 `review_input_snapshot.evidence_path` 为空。

| 项 | 观测值 | 来源（命令或 file:line） |
| --- | --- | --- |
| r2 合同正文 | contract_id、revision=2、hash、acceptance、scope 可见；无 author 字段 | `python cw.py task contract-show T-1795947803585-13de2d74`；输出仅含 contract_id/revision/hash/envelope |
| contract-show 打印逻辑 | 非 `--json` 时只打印 header 和 envelope | cli/main.py:6519-6521 |
| 正文 RPC 响应 | 返回 task_id、contract_id、revision、contract_hash、envelope，无 created_by | rust_ext/src/daemon/task_collab_contract.rs:1467-1473 |
| 正文 RPC 查询列 | SELECT 只取 contract_id、revision、contract_hash、envelope_payload | task_collab_contract.rs:1421-1422、1436-1438 |
| 治理投影 contract 对象 | 含 contract_id、revision、hash、normalization_version、normalization_rules_hash；无作者 | task_collab_contract.rs:1509-1523 |
| 投影 CLI 打印 | 打印 Task Contract 的 id/revision/hash，无作者 | cli/main.py:6553-6554 |
| 作者写入点 | revise 时 `created_by = actor_agent_id` | task_collab_contract.rs:1286-1291（1290 行） |
| 作者落库 | revision 插入语句含 created_by | db/db_task_contracts.py:975-987 |
| 作者 Python 读取 | `get_current_envelope` 与 `get_envelope_revisions` 返回 created_by，但只在 Python 库内，daemon 路径不用 | db/db_task_contracts.py:754-774、1093-1112 |
| created_by 与 hash | 展示字段，不参与 hash，增加输出不改变 contract_hash | db/db_task_contracts.py:64-65、408、437 |
| 当前治理投影 | lifecycle=review，workflow=adjudication_pending，next=adjudicator，verdict V-7dbee7e5…=pass，findings=2 | `python cw.py task governance-projection T-1795947803585-13de2d74` |
| 最新 lease | reviewer，agent_id=callwarden-alm-reviewer-r2recheck，session=sess-reviewer-r2recheck-13de2d74，status=released，fencing=4 | `python cw.py lease status T-1795947803585-13de2d74`（只显示最新一条） |
| 独立性提示源 | task_recent_holders 从 task_leases 取 DISTINCT agent_id/role，仅供 prompt 展示 | rust_ext/src/daemon/task_prompt/context.rs:258-274、299 |
| lease 获取检查 | 同 task+role 只检查未过期的 active lease，并取单调 fencing；不检查该 agent 的历史角色 | rust_ext/src/daemon/task_loop/lifecycle_lease.rs:1040-1099 |
| reviewer 独立性校验 | 只禁止 reviewer 与 task creator 相同 | rust_ext/src/cli/task.rs:3219-3234 |
| verdict 门禁 | 校验 acting role 与 reviewer lease；不校验与 executor 历史的独立性 | rust_ext/src/daemon/task_loop/verdict_evidence_gate.rs:448-456 |
| 投影快照来源 | 取 task_events 中最近一条带 snapshot_id 的行，evidence_path 取同一行 | task_collab_contract.rs:1659-1673 |
| verdict 快照来源 | verdict 行存 snapshot_id，未见 evidence_path 列 | verdict_evidence_gate.rs:602-617 |

未直接核实的两点：
- adjudicator 曾以 executor 身份持有 lease，依据是 adjudicator 的报告。`cw lease status` 只显示最新一条，本轮未取得历史 lease 行。
- PASS 快照 evidence_path 为空的具体 task_events 行。当前 CLI 无只读入口列出 task_events。

## 2. 解决方案候选

**S1：contract-show 返回修订作者与提交时间（只读展示字段）**
- 改动文件：`rust_ext/src/daemon/task_collab_contract.rs`（两条 SELECT 加 created_by、created_at；响应加两个字段）；`cli/main.py` 6519-6521 行（打印 author 行）；对应测试（需定位，当前未找到 contract-show 的测试文件）。
- 影响：只读。contract_hash 不变。Python 改动无需重建；Rust 改动需 cargo 重建并重启 daemon，属运行时动作，需主理人批准。
- 风险：修订行只存 `actor_agent_id`，没有 session、model、instance 字段。输出只能证明 agent_id 层级的作者，不能证明完整身份。输出字段名应写成 `created_by`（agent_id）并注明语义。

**S2：governance projection 的 contract 对象加入作者**
- 改动文件：`rust_ext/src/daemon/task_collab_contract.rs`（1509-1523 加 created_by）；`cli/main.py` 6553-6554 打印。
- 影响：adjudicator 从一个读面就能看到作者。同样需要 Rust 重建与 daemon 重启。
- 风险：与 S1 字段重复；投影字段清单若在 role-protocol 中有单源，需同步修改（位置未核，待定）。

**S3：Python 直接读 SQLite 取 created_by**：拒绝。违反 AGENTS.md 的 daemon 单写原则，也不满足主理人已批准的只读 RPC 边界。

**S4：在本任务内顺带修 independence 门禁**：拒绝。这是另一条治理缺口，不属于 r2 的作者可见性问题，见第 5 节单独处理。

## 3. 推荐方案

推荐 S1。它只在一个只读 RPC 响应和一行 CLI 输出里增加字段，不改投影字段、不改 hash，就能直接回答"r2 由谁提交"。如主理人希望 adjudicator 只看一个读面，再追加 S2。

## 4. 建议实现任务草案（待主理人批准，本轮未创建）

- 标题：`task.contract_body.get` 返回修订 created_by 与 created_at（只读展示）
- 类型：implement
- 白名单：
  - `rust_ext/src/daemon/task_collab_contract.rs`
  - `cli/main.py`（仅 contract-show 分支，约 6498-6522 行）
  - 待定位的 contract-show 测试文件（Python 与 Rust 各一）
- 排除：contract hash 计算、governance projection、verdict、lease、identity policy、legacy 模板。
- 验收命令：
  - `cargo test <待确认过滤名>`：body.get 响应含 created_by 与 created_at，且 contract_hash 与 r2 一致
  - `python -m pytest <待定位测试> -q`
  - `python cw.py task contract-show T-1795947803585-13de2d74 --json`：created_by 非空，contract_hash 仍为 sha256:1cb61be2…
  - 重建并重启 daemon 后重跑上两条（需主理人批准）
- 证据：命令输出保存为 evidence 文件，附 hash。
- 回滚：revert 单个提交。字段为增量，旧客户端不受影响。

## 5. 独立性问题根因分析

现象：adjudicator 身份（callwarden-alm-adjudicator）曾在本任务以 executor 身份持有 lease。主理人在消息 7 中要求 adjudicator 与 executor、reviewer 身份互不相同。

根因（代码证据）：
1. reviewer 独立性只覆盖 reviewer 与 creator（cli/task.rs:3219-3234）。
2. lease 获取只禁止同 task+role 双活（lifecycle_lease.rs:1040-1099），不查该 agent_id 在本任务的历史角色。
3. verdict 门禁只校验 acting role 与 lease（verdict_evidence_gate.rs:448-456），不校验与 executor 历史的独立性。
4. task_recent_holders 只用于 prompt 展示（context.rs:256-299），不是门禁。
5. identity_policy 为 legacy_identity_v1。本轮未核 agent_registrations 是否允许同一 agent_id 注册多个角色，待核。

结论：这是 daemon 门禁设计缺口，不是单次操作失误。需要单独立项，不能由 S1 替代。该任务应定义"同一 task 内，已持有 executor（或其它 implementer 类）lease 的 agent_id/session 不得持有 reviewer 或 adjudicator lease"，并决定已发生的 PASS 与 r2 是否作废或复评。

## 6. 需主理人决定

1. 批准第 4 节实现任务（含 Rust 重建与 daemon 重启，运行时动作）。
2. 选 S1，或 S1 加 S2。
3. adjudication 是否暂停到独立性复核完成。建议暂停：当前 V-7dbee7e5 PASS 的独立性和快照均有缺口。
4. 独立性缺口是否立为单独的顶层治理任务。建议立项，不挂到已关闭的父任务下（与消息 9 的决定一致）。
5. PASS 快照缺 evidence_path：是要求 reviewer 对当前版本复评，还是接受现有 PASS。
6. r2 的提交者是 adjudicator，还是 callwarden-alm-reviewer-r2recheck（最新 reviewer lease 持有者）。S1 上线前无法从数据核实，只能依赖提交者自报。

## 7. 本轮执行的只读命令

- `python cw.py task contract-show T-1795947803585-13de2d74`
- `python cw.py task governance-projection T-1795947803585-13de2d74`
- `python cw.py lease status T-1795947803585-13de2d74`
- `python cw.py task findings T-1795947803585-13de2d74`、`python cw.py task show T-1795947803585-13de2d74`
- 代码只读检索（Select-String），未运行任何 SQLite 写入，未调用 daemon 写接口。
