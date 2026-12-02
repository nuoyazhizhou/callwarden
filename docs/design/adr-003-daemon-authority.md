# ADR-003: Rust daemon 唯一 authority + Python 薄客户端

> 任务：T-1796109168740-d49b904c Step #10（tasks.md 1.11）
> 状态：已决策（D-A1、D-A2、D-P1）
> 日期：2026-12-01
> 来源：`.kiro/specs/architecture-adr-convergence/design.md` §2 ADR-003（需求 ADR-001）

## 背景

- 现状链路：Python CLI（`cw.py` → `cli/main.py`，17,002 行）与 Python MCP Server（`server/`，244 个工具）经 HTTPS + mTLS 调用 Rust daemon（`cw-daemon.exe`），daemon 读写 SQLite。
- 旁路仍在：PyO3 扩展 `callwarden_core` 被多个 Python 生产文件直接 import（F-11），其中 `db/db_build.py`、`db/db_base.py`、`server/snapshot_manager.py` 等在 Python 进程内打开数据库或构建 `GraphStore`；`cli/main.py` 仍存在 `local` / `enterprise` / `auto` 三种模式，`local` 模式下 Python 直连 SQLite。
- 半成品：Rust `cw` CLI（约 3 万行，manifest 口径矛盾，F-14）、Rust `cw-client`、隐式 bin `cw_agent`（F-09）。
- 已知慢点（F-01 启动指纹、M-10 聚合、`cw grep` 超时）都不在 Python 层。

## 决策

1. Rust daemon 是唯一的业务逻辑与存储 authority。所有读写数据库、解析、图计算、治理状态机只在 daemon 内实现一份。
2. Python 只保留薄客户端：参数解析、调用 daemon RPC、格式化输出。Python 生产代码不得 import `callwarden_core`，不得打开任何 Call Warden 数据库文件。
3. 只保留一条传输链路：HTTPS + mTLS（沿用 ADR-002）。
4. 删除（或至少在发布物中禁用）Rust `cw` bin、`cw-client` bin、`cw_agent` bin 与 PyO3 cdylib。daemon 复用的 `rust_ext/src/cli/` 库模块迁入 daemon 的服务命名空间后保留。
5. 迁移冻结：本 ADR 生效前后，不再新增任何 Rust/Python 双实现；新功能一律为「daemon 一份 + Python 薄包装」。

## 被否决方案

| 方案 | 内容 | 否决理由 |
| --- | --- | --- |
| B：全 Rust 单二进制 | CLI 与 MCP 都改用 Rust（MCP 可用官方 Rust SDK rmcp） | 技术上可行，但需重写 244 个 MCP 工具与 87 个 CLI 命令的参数、输出与 i18n；已知慢点都不在 Python 层，重写换不来性能。单二进制分发是打包问题，可日后用独立 ADR 评估（PyInstaller 或嵌入式解释器），不需要改变 authority 边界。 |
| C：回到 Python + 嵌入式 SQLite，去掉 daemon | 每个 CLI/MCP 进程直接打开 SQLite | 多 agent 并发写入会重新引入跨进程锁冲突（AGENTS.md 规则 2 记录的 `database is locked` 与 5% 撞锁）；治理门禁（lease、identity、Role Contract、Evidence Gate）依赖单一写者在一个事务里校验，分散到多个客户端进程后无法保证；mTLS principal 与 workspace grant 也失去执行点。 |

## 后果

- 正面：每个能力只有一份实现，缺陷只修一次；性能问题只需在 daemon 内诊断；客户端启动只剩 Python 解释器与参数解析成本。
- 负面：所有命令依赖 daemon 可用，daemon 不可用时 CLI 只能报错（现有 `DaemonUnavailableError` fail-closed 行为保持）；Python `db/` 包（49 个文件，51,125 行）在生产路径上变成死代码，需要分阶段删除并迁移其测试（§8.5）。
- 约束：任何 PR 若在 Python 中新增对 `callwarden_core` 或 `sqlite3.connect` 的生产引用，CI 门禁拒绝（§10.4）。

## 实施映射

- 阶段 4（tasks.md 19–22）：删除 Rust CLI 与半成品二进制、PyO3 替代与 Python 薄客户端收敛、门禁收紧与发布物检查。
- 调用点清单见 [pyo3-callsite-inventory.md](pyo3-callsite-inventory.md)。
