# CG-D1P-GOV-1-M2 verify：切库后验收

- 任务：`T-1796784656200-02ad6114`
- 步骤：`S-1796784656220-03e07b70`（verify，序号 2）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 环境：daemon PID 13356，`task_db_path=C:\Users\wanpi\.callwarden\governance.db`

## 1. 验收矩阵

| 判据 | 结果 | 证据 |
| --- | --- | --- |
| D2 治理库观测面恢复 | **PASS** | `cw graph-model workspace list --json` 成功返回 42 条 workspace；`graph-model repo list --json` 成功返回 repos |
| D1 任务库确为 governance.db | **PASS** | B-only 卡 `T-1796108999469-6b442af4-sub-1` 经 daemon 可见（该卡在 `callwarden.db` 中不存在） |
| M2 卡与步骤可见 | **PASS** | B：steps = `done / done / in_progress / pending / pending`；A：`done / in_progress / pending / pending / pending` |
| `cw status` 正常 | **PASS** | `status: ok`、`files: 2302`、`symbols: 38961`、`calls: 291398` |
| D4 数据完整 | **PASS** | `governance.db` tasks=2031、`foreign_key_check`=433（与基线一致）；`callwarden.db` tasks 停留 1975（切库后未被写入） |

## 2. 关键证据

### 2.1 治理库 RPC

```
$ cw graph-model workspace list --json
{ "workspaces": [ { "canonical_root": "", "display_root": "", "is_active": true,
                    "kind": "tombstone", "name": "dangling#0", "repo_id": null, ...
```

切换前同一命令返回 `E_GOVERNANCE_DB_UNAVAILABLE: no such column: canonical_root`。

### 2.2 任务库判别（同一时刻两库对照）

| 对象 | governance.db（daemon 当前） | callwarden.db |
| --- | --- | --- |
| `tasks` 计数 | 2,031 | 1,975（切库后无新增） |
| M2 步骤状态 | `[done, done, in_progress, pending, pending]` | `[done, in_progress, pending, pending, pending]` |
| B-only 卡 `…sub-1` | 存在 | **0**（不存在） |

A 侧 M2 的 `switch` 仍为 `in_progress`，B 侧已 `done` —— 说明切换后的步骤回报确实写入了
`governance.db`，且 `callwarden.db` 已停止接收新任务写入。

### 2.3 daemon 配置

```
task_db_path = C:\Users\wanpi\.callwarden\governance.db
```

## 3. 未纳入本卡的判据

- `cw status` 的 K 层文件计数需要 `CW_CODEGRAPH_SOURCE=graph`（CG-D2/D3 灰度），
  当前 `codegraph_source: legacy` 属预期；本卡只验证治理库可用性与任务库切换。

## 4. 结论

切库后治理 RPC 恢复、任务卡读写落在 `governance.db`、`callwarden.db` 已冻结为只读历史库，
进入回滚演练（下一步）。
