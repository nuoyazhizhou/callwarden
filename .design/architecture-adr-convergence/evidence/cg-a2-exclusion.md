# CG-A2 剔除决策留痕（G-D1-6）

- 任务：`T-1796779122173-85041184`
- 决策人：用户（2026-12-09），方案 2「从矩阵剔除」
- 影响面：`codegraph-cutover-plan.md` §5 A2 行、`evidence/cgd1-precheck.md` G-D1-6 行
- 性质：文档口径变更；**零源码改动、零数据变更、零生产库写入**

## 1. 事实清单（可复核）

| 事实 | 证据 |
| --- | --- |
| K 层未解析调用读路径已存在 | `rust_ext/src/daemon/graph_store/view_api.rs` 中 `pub fn raw_calls(path)` 与其 5 个单测，随提交 `40cae55`（EPIC sub-1）落地 |
| 该读路径的规划事实错误已被记载 | 同文件 `ViewRawCall` 上方注释：「daemon dispatch / MCP / Python 全链路均无该路由——属规划事实错误……供后续 RPC/E 组接线复用（无既有 RPC 对拍要求，验收为单测全绿）」 |
| `query.raw_calls` RPC 不存在 | `dispatch.rs` 路由表无该键（`query.file` / `query.symbol` / `query.callers` 等均存在，独无 `query.raw_calls`）；`snapshot_state.rs` 无对应 `*_via_graph` 门控；`server/daemon_client.py`、`server/tools/*`、`cli/*` 全仓 grep `raw_calls` 仅命中 `view_api` 与一处文档字符串 |
| 计划原验收无对拍对象 | 计划 §5 A2 行验收为「caller 归属 + callee_text + 行号差异 0」，其前提是一条既有 `query.raw_calls` 旧读路径；该路径不存在 ⇒ 差异无法定义 |

## 2. 选项与成本

| 选项 | 内容 | 成本 / 风险 |
| --- | --- | --- |
| 1 补 RPC 接线 | 新造公开契约（入参、ACL/root 匹配、dispatch 前置校验、legacy `calls` 兜底、K 门控、单测、ABI 文档），白名单 1 → 4 文件 | 新增零消费方公开面；验收无对拍基线，需自造基线，治理成本高 |
| **2 从矩阵剔除（采纳）** | A2 行移出 D1 对拍矩阵；保留 `view_api::raw_calls` 读路径与单测 | 无新增代码面；能力不丢（E 组可直接复用），仅推迟契约冻结 |

## 3. 决策

采纳选项 2。A2 不再计入 D1 对拍矩阵；G-D1-6 状态标记为「已剔除」。

## 4. 复开条件

满足任一条件时新建 `CG-A2-RPC` 卡：

1. E 组（MCP/CLI 接线）需要在 `cw` 或 MCP 侧暴露「某文件的未解析调用」；
2. 灰度切流后出现需要按未解析态取调用的外部消费方；
3. D1 矩阵的后续版本要求覆盖「未解析调用」这一行。

届时该卡一次性冻结：入参粒度（按 `path`）、ACL 与 workspace 解析、legacy 兜底口径、对拍基线构造方式。

## 5. 验证

- `git diff --name-only`：仅 2 个既有文档 + 1 个新增证据文件。
- 源码目录（`rust_ext/`、`server/`、`cli/`、`docs/`）零改动。
- 生产库零写入（本卡未执行任何探针写操作）。
- 回滚：`git checkout -- .design/architecture-adr-convergence/codegraph-cutover-plan.md .design/architecture-adr-convergence/evidence/cgd1-precheck.md` + 删除本文件。
