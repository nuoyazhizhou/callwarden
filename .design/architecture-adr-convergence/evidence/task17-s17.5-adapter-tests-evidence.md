# 任务 17.5 交付证据：图模型适配层收敛测试

- 任务：T-1796110548799-26828ea0（[ADR-S3] 阶段 3：RPC、CLI、MCP 适配与文档）
- 步骤：S-1796110548835-28ae6780（17.5 适配层单元测试，可选）
- 提交：14ba6703f92ac47d5f349b23958eaf60f05d1157
- 日期：2026-12-04
- 需求：Req 1.3、1.5

## 交付物

- `tests/convergence/test_graph_model_adapters.py`（新增，307 行，28 用例）

## 覆盖矩阵

| 测试类 | 断言 |
| --- | --- |
| `TestClientPurity` | CLI/MCP 模块 import 白名单（禁 sqlite3/subprocess/pathlib/hashlib/fnmatch/os/shutil/git）；源码不含 `resolve()`/`realpath(`/`canonicalize`/`git rev-parse`（Req 5.3 路径规范化只在 daemon） |
| `TestCliAdapters` | 9 条 `cw graph-model` 命令 → `(method, params, op_class)` 精确匹配（写类 PROTECTED_MUTATION，读类 READ_ONLY）；daemon 不可用时 `DaemonUnavailableError` 直接上抛，不降级 SQLite |
| `TestMcpAdapters` | 通过 FastMCP 实际注册后取 `tool.fn`，9 个 `graph_model_*` 工具 → 同一 9 个 RPC 与参数/OP；工具数恰为 9 |
| `TestOutputFormat` | JSON 输出可往返解析；列表输出为表格 + 条数摘要；标量 dict 输出 `key: value` |
| `test_rpc_method_set_matches_client_surface` | CLI 集合 == MCP 集合 == daemon 9 方法集合（客户端漂移拦截） |

## 设计要点

- **离线可跑**：monkeypatch `call_daemon` / `_route`，不依赖运行中的 daemon，
  不写数据库；
- **purity 用 AST**：解析 import 而非字符串搜索，避免注释误判；
- **MCP 真注册**：用 FastMCP 实例真实执行 `register()` 再取工具函数，验证装饰器
  包装后的调用链仍只透传参数。

## 验收

- `python -m pytest tests/convergence/test_graph_model_adapters.py -q`
  → 28 passed（离线、无 daemon 依赖）；
- 提交 1 文件（+307）。
