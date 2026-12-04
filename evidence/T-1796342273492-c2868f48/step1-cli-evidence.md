# Step 1 Executor Evidence — `cw graph-model migration` CLI 薄适配

- 任务：`T-1796342273492-c2868f48`
- 步骤：`S-1796342273502-c31db6fc`（step#1 implement，目标文件 `cli/graph_model_commands.py`）
- 规格：`.kiro/specs/architecture-adr-convergence/remediation-A/spec.md` §2/§3

## 交付内容

`cli/graph_model_commands.py` 新增 `migration` 子命令组（仍是纯薄适配：argparse → `call_daemon` → 输出格式化）：

| CLI | RPC | OP 分类 |
| --- | --- | --- |
| `cw graph-model migration status --legacy L --graph G [--governance V]` | `graph_model.migration.status` | READ_ONLY |
| `cw graph-model migration plan --legacy L --graph G [--governance V] [--tolerance T]` | `graph_model.migration.plan` | READ_ONLY |
| `cw graph-model migration execute --legacy L --graph G`（别名 `migrate`） | `graph_model.migration.execute` | PROTECTED_MUTATION |
| `cw graph-model migration compare --legacy L --graph G --governance V [--tolerance T]`（别名 `reindex-compare`） | `graph_model.migration.compare` | READ_ONLY |
| `cw graph-model migration switch --config daemon.json --graph G` | `graph_model.migration.switch` | PROTECTED_MUTATION |
| `cw graph-model migration rollback --config daemon.json` | `graph_model.migration.rollback` | PROTECTED_MUTATION |

- 顶层快捷写法 `cw graph-model migrate|reindex-compare|switch|rollback ...` 在入口处等价重写为
  `migration` 组（`_TOP_LEVEL_SHORTCUTS`），不改变 RPC 映射；
- 别名 `migrate`/`reindex-compare` 通过 argparse `aliases` 提供，解析后归一为 `execute`/`compare`
  （`_ACTION_ALIASES`），OP 分类按归一后 action 判定；
- 路径参数**原样透传**，客户端不做 `resolve()/realpath()/canonicalize`，也不推导任何默认生产路径；
- `tolerance` 仅在显式给出时透传，未给时由 daemon 使用默认 1%。

## 冒烟结果（离线，monkeypatch `call_daemon`）

```
0 ('graph_model.migration.status', {'legacy_path': 'L.db', 'graph_path': 'G.db'}, 'READ_ONLY')
0 ('graph_model.migration.plan', {..., 'tolerance': 0.02}, 'READ_ONLY')
0 ('graph_model.migration.execute', {'legacy_path': 'L.db', 'graph_path': 'G.db'}, 'PROTECTED_MUTATION')
0 ('graph_model.migration.execute', {...}, 'PROTECTED_MUTATION')          # migrate 别名
0 ('graph_model.migration.compare', {..., 'governance_path': 'V.db'}, 'READ_ONLY')
0 ('graph_model.migration.compare', {...}, 'READ_ONLY')                   # reindex-compare 别名
0 ('graph_model.migration.switch', {'config_path': 'd.json', 'graph_path': 'G.db'}, 'PROTECTED_MUTATION')
0 ('graph_model.migration.rollback', {'config_path': 'd.json'}, 'PROTECTED_MUTATION')
0 ('graph_model.migration.execute', {...}, 'PROTECTED_MUTATION')          # 顶层 migrate 快捷
0 ('graph_model.migration.compare', {...}, 'READ_ONLY')                   # 顶层 reindex-compare 快捷
```

daemon 不可用时 `call_daemon` 抛 `DaemonUnavailableError`（既有行为，未降级本地 SQLite）；
本步骤未修改该路径。
