# Step 3 Executor Evidence — 收敛测试

- 任务：`T-1796342273492-c2868f48`
- 步骤：`S-1796342273502-c31e60e8`（step#3 test，目标文件
  `tests/convergence/test_graph_model_migration_adapters.py`）

## 新增测试（16 passed）

`tests/convergence/test_graph_model_migration_adapters.py`

| 类 | 覆盖点 |
| --- | --- |
| `TestClientPurity` | CLI 不 import `sqlite3/subprocess/pathlib/hashlib/os/shutil/git`；无 `resolve()/realpath(/canonicalize/git rev-parse` |
| `TestCliMigrationAdapters` | 8 条（6 命令 + `migrate`/`reindex-compare` 别名 + 顶层 `migrate` 快捷）→ (RPC 方法, 参数, OP 分类) 全等断言；daemon 不可用抛 `DaemonUnavailableError` |
| `TestDaemonWiringConsistency` | Rust 方法常量 == CLI 方法集；6 个独立 `dispatch.rs` match 臂；`PROTECTED_MUTATION_METHODS` 恰为 3 个写方法；处理器委托 5 个既有服务函数 + `SQLITE_OPEN_READ_ONLY` |

## 执行结果

```
python -m pytest tests/convergence/test_graph_model_migration_adapters.py -q
................                                                         [100%]
16 passed
```

```
python scripts/verify_route_matrix.py
D - rpc_method(M[rust_native|task_rpc]) 超集计数 = 171（门禁 6 允许非空）
compat 域核对: python_compat 工具 = 0，KNOWN_DRIFT = 0
核对通过: names(T)==names(M)==mirror 语义，dispatch/白名单/compat 三向一致，无本地隐式路径
```

```
python -m pytest tests/test_category_source.py tests/convergence/test_graph_model_adapters.py -q
.............................................                            [100%]
45 passed
```

原始日志：
- `evidence/T-1796342273492-c2868f48/step3-pytest.log`
- `evidence/T-1796342273492-c2868f48/step3-route-matrix.log`
- `evidence/T-1796342273492-c2868f48/step3-regression.log`

## 说明

- 测试全部离线（monkeypatch `call_daemon` + 静态源码断言），不启动 daemon、不触达任何数据库；
- 路由矩阵 257 工具不变（本任务不新增 MCP 工具），`D - rpc_method(M)` 由 165 增至 171
  （新增 6 个 dispatch 臂，门禁 6 明确允许超集）。
