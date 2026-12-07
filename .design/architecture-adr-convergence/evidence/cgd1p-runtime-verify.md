# CG-D1P-RUNTIME test：重启不丢卡与能力冒烟

- 任务：`T-1796686653832-0e661544`「[ADR-S3] CG-D1P-RUNTIME：任务库权威统一 + 部署含 C1/C2/D2 的 runtime」
- 步骤：`S-1796686653858-0feea5c0`（test，序号 2）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 脚本：`cgd1p_runtime_restart.py`、`cgd1p_runtime_smoke.py`
- 前提：`daemon.json.task_db_path` 已指向 `callwarden.db`；每次重启前**显式清除**
  `CW_DAEMON_TASK_DB` / `CW_CODEGRAPH_SOURCE`（即完全按配置启动）

## 1. 连续重启（配置持久生效）

| 轮次 | 重启前 pid | 重启后 pid | ping | 结论 |
| --- | --- | --- | --- | --- |
| 部署启动 | 27584（旧 exe） | 17828 | ok | 新 exe 首次按配置启动 |
| restart#2 | 17828 | 31368 | ok | 任务卡全部可见 |
| restart#3 | 31368 | 24168 | ok | 任务卡仍全部可见 |

`restart#2` / `restart#3` 输出一致：

```text
D1: Status: in_progress
D2: Status: closed
D3: Status: in_progress
D1P-RUNTIME: Status: in_progress
D1P-FTS: Status: open
own governance: lifecycle_status: in_progress
status: ok
codegraph_source: legacy (configured=default, commands=all, workspaces=all, graph_db=ok)
```

## 2. 任务卡可见性（重启后逐卡查询，非缓存）

| 卡 | 任务 ID | 期望 | 实测 |
| --- | --- | --- | --- |
| CG-D1 | `T-1796655786003-145dc7b4` | in_progress | in_progress |
| CG-D2 | `T-1796655786359-29a34824` | closed | closed |
| CG-D3 | `T-1796654835333-bc0f8c10` | in_progress | in_progress |
| CG-D1P-RUNTIME（本卡） | `T-1796686653832-0e661544` | in_progress | in_progress |
| CG-D1P-FTS | `T-1796686658959-3ffdd30c` | open | open |

⇒ 缺口 G-D2-ENV-1 的场景（按配置重启 → D 组卡不可见）**不再复现**。

## 3. workspace binding（无 `E_TASK_WORKSPACE_UNBOUND`）

```text
D1 next-action --workspace-instance-id 4baea3ff12c2ea5c:
{"lifecycle_status": "in_progress", "workflow_status": "execution_in_progress",
 "current_role": "executor", "next_role": "executor",
 "next_action": "claim_current_step", "matches_current_routing": null}
```

- 返回为**正常任务投影**，未出现 `E_TASK_NOT_FOUND_OR_UNAUTHORIZED` / `E_TASK_WORKSPACE_UNBOUND`；
- `matches_current_routing=null` 与 `claim_current_step` 是**既有的 handoff 投影缺口**
  （`executor_blocked_to_user` 不持久阻塞，见 `cgd1-precheck.md` §8 注），本卡不修复、不作为失败项。

## 4. 租约跨重启存活

执行本步 claim 时（已连续重启两次）返回：

```text
=== Claim Next Step ===
  Step ID: S-1796686653858-0feea5c0
  Step index: 2
  Action: test
  Status: in_progress
```

⇒ executor lease（`L-fdae09e750f810ee`，fencing=1）在 daemon 重启后仍有效，任务库切换未破坏租约/步骤状态机。

## 5. C1 / C2 能力冒烟（新二进制，按配置重启后）

| 能力 | RPC | 结果 |
| --- | --- | --- |
| D2 观测面 | `query.status` | `codegraph_source.source=legacy`、`configured_source=null`、`graph_capable_commands=[symbol,file,search,stats]`、`gray_levels=4 级`、`graph_db_path=~/.callwarden/graph.db`、`graph_db_exists=true` |
| C1 正文三级回源 | `workspace.file.symbol_content` | 返回字段 `content/content_source/qualified_name/start_line/end_line`；正文 2,190 字符，首行 `pub fn query_graph_search(` |
| C2 符号检索 | `mcp.daemon_client.sql_fallback_search_symbols` | `query_graph_search` 命中 1 条：`rust_ext/src/daemon/services/search.query_graph_search` @ `search.rs:52-117` |

说明：默认 `legacy` 下 C2 走 legacy `symbols_fts` 主路径；graph.db 的 trigram FTS 生产生效验证归
`T-1796686658959-3ffdd30c`（本卡只证 runtime 已含 C2 代码路径）。

## 6. 不变性

| 对象 | 值 | 判定 |
| --- | --- | --- |
| `runtime/current/cw-daemon.exe` | `89CC0D8B55072BBF…BBB33433`（55,747,072 B） | 部署后 3 次重启未变 |
| `graph.db` | `38304578568EAC78…F172ADC`（17,408,000 B） | 部署前后一致 |
| `cas.db` | `5A571FC8FA76015D…E7EC355A`（126,443,520 B） | 部署前后一致 |
| `daemon.json` | `EE02040F1C6D0FA1…F906D22E` | 3 次重启未被改写 |

## 7. 结论

- **通过**：任务库权威统一（配置驱动，连续 3 次重启）；D 组与前置卡零丢失；
  workspace binding 正常；C1/C2/D2 能力冒烟通过；库文件不变。
- **披露**：D1 投影中 `claim_current_step` / `matches_current_routing=null` 为既有 handoff 投影缺口，
  与本卡无关；C2 的 FTS 生产生效需 FTS 前置卡。
