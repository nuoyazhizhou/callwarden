# 任务 21.3 证据：更新 migration-manifest（删除双实现条目、消除 Rust CLI 矛盾）

- 任务：`T-1796110856410-c592f59c`（step 2 / `S-1796110856428-c69f2258`）
- 日期：2026-12-06
- Requirements：2.10

## 1. 变更内容（`docs/design/migration-manifest.md`）

1. **文件头新增「阶段 4 收敛状态」段**：唯一 Rust 二进制 `cw-daemon`
   （`autobins=false`、`[[bin]]=cw-daemon`、`crate-type=["rlib"]`）；`cw`/`cw-client`/
   `cw_agent` 与 PyO3 `callwarden_core`（cdylib + 全部 pyfunction/pyclass）已删除且
   由三道门禁防回流；`db/` 降级为仅测试支持层；§1/§2.1/§3 的"迁移中/待迁移/PyO3
   暴露"行明确标注为历史盘点。
2. **§1.1 CLI 层**：`cli/main.py` 由"迁移中"改为"薄客户端（仅参数解析 + daemon RPC）"；
   `agent.py`/`client.py` 标注 Rust `cw_agent`/`cw-client` 已删除、由 daemon RPC 承接；
   `daemon.py` 入口改为唯一二进制 `cw-daemon`。
3. **§1.2 `db/` 层**：新增阶段 4 注记——`db/` 不进生产 wheel、生产代码零导入
   （`test_db_retire_prod_purity.py` 锁定），Mixin 表仅历史盘点；
   `db/rust_parser_facade.py` 行改为"已退役（20.7）"。
4. **§1.3 Server 层**：MCP 工具数由过期的 237 改为权威口径 257（`docs/mcp_tools.md`）；
   保留 21.1 的迁移注记（watcher 删除、8 模块迁入 `db/`）。
5. **§2.1 PyO3 暴露 API**：整表改写为"阶段 4 已全部删除"的历史清单 + 现状说明，
   消除"已通过 PyO3 暴露"与现网无扩展的矛盾。
6. **§3 服务矩阵与实现状态矩阵**：`CliService`/`ClientService` 与 Phase 5 两行
   Rust CLI / client-agent 由"🟡 迁移中 / 🔴 未开始"改为"⛔ 已退役（19.2/19.3/19.4）"，
   统一为"Rust CLI 已删除、`cw` 为 Python 薄客户端"的表述。

## 2. 验证

```
python -m pytest tests/test_migration_manifest.py -q
........... [100%]  11 passed
```

- `test_manifest_server_modules_exist`：§1.3 现有 server 模块集合与文件系统一致；
- 其余 Rust 模块存在性 / Python 入口存在性 / manifest 内容完整性断言全部通过。

## 3. 回滚条件

`git revert` 本 step 提交即可恢复上一版 manifest（纯文档，无运行时影响）。
