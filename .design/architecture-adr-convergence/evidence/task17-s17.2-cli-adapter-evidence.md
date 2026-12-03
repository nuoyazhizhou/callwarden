# 任务 17.2 交付证据：`cw graph-model` CLI 薄适配

- 任务：T-1796110548799-26828ea0（[ADR-S3] 阶段 3：RPC、CLI、MCP 适配与文档）
- 步骤：S-1796110548834-28a37014（17.2 实现 CLI 薄适配）
- 提交：9d9560d59438eb0f09434e89455a9e9d14818183
- 日期：2026-12-04
- 需求：Req 1.3、1.5；设计：design §3.3 CLI 薄适配

## 交付物

- `cli/graph_model_commands.py`（新增，204 行）
- `cli/main.py`（+7/-1：`_SUBCOMMANDS` 增加 `graph-model`、单点 dispatch 分支）

## 命令面（与 `graph_model.*` RPC 一一对应）

```
cw graph-model repo identify <path> [--json]
cw graph-model repo list [--data-class C] [--limit N] [--json]
cw graph-model workspace register <root> [--allow-external] [--json]
cw graph-model workspace resolve <workspace_id> [--json]
cw graph-model workspace list [--repo-id N] [--include-inactive] [--limit N] [--json]
cw graph-model project create <name> [--json]
cw graph-model project list [--json]
cw graph-model snapshot build <repo_root> --repo-id N [--commit REF] [--json]
cw graph-model snapshot refresh-overlay <root> --workspace-id N [--json]
```

## 设计要点

1. **薄适配（Req 1.3）**：`_collect()` 只做 argparse → `(method, params)` 映射；
   `_format()` 只做展示（JSON 透传 / 列表表格 / 键值对）。无路径规范化、去重、
   忽略规则等业务逻辑。
2. **RPC 路由（Req 1.5）**：统一经 `cli.dispatcher.call_daemon` → daemon
   `graph_model.*`；daemon 不可用抛 `DaemonUnavailableError` 由 `main.py`
   统一转 rc=1，**不降级本地 SQLite**。
3. **OP 分类**：四个写命令（workspace.register / project.create / snapshot.build /
   snapshot.refresh-overlay）以 `PROTECTED_MUTATION` 调用，与 daemon
   Protected_Mutation 清单一致；其余 `READ_ONLY`。
4. **单点挂接**：`cli/main.py` 仅两处改动——`_SUBCOMMANDS` 注册关键字、
   `elif cmd == "graph-model"` 导入并调用 `run_graph_model_command(argv)`。

## 验收

- `python cw.py graph-model --help` / `... snapshot build --help` → 输出正确，
  子命令与参数齐全；
- 参数映射脚本验证（monkeypatch `call_daemon`）：
  - `repo list --data-class production` → `("graph_model.repo.list", {limit:200, data_class:"production"}, "READ_ONLY")`
  - `workspace register <root>` → `("graph_model.workspace.register", {root, allow_external:false}, "PROTECTED_MUTATION")`
  - `snapshot build . --repo-id 7` → `("graph_model.snapshot.build", {repo_root:".", repo_id:7, commit:"HEAD"}, "PROTECTED_MUTATION")`
  - `workspace resolve 3` → `("graph_model.workspace.resolve", {workspace_id:3}, "READ_ONLY")`
- 提交 2 文件（+211/-1），`git diff --numstat` 核验无其他改动。
