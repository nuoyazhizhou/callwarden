# CG-D3-1b audit：R1 与错误码契约收口

- 任务：`T-1796780999200-8c893220`
- 步骤：`S-1796780999213-8d506638`（audit，序号 3）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 结论：R1（缺失路径被 `Connection::open` 自动建库）闭合；冷加载错误码契约落盘

## 1. 硬门禁

| 门禁 | 结论 | 证据 |
| --- | --- | --- |
| C1 缺失路径报错且不建库 | PASS | `wal_checkpoint_missing_db_errors_without_creating_file`（wal_checkpoint 4 passed） |
| C2 已存在库语义不变 | PASS | 既有 3 个 checkpoint 用例通过；打开方式无 CREATE 标志 |
| C3 契约含错误码与语义脚注 | PASS | `docs/design/abi-error-code-contract.md` §4.1.1（+12 行） |
| C4 测试计数 | PASS | wal_checkpoint 4 passed / snapshot 206 passed，0 failed |

## 2. 与 D3-1a 的边界（无重叠 ownership）

| 卡 | 文件 | 机制 |
| --- | --- | --- |
| D3-1a `T-1796780928827-29fc00d4` | `rust_ext/src/daemon/snapshot_state.rs` | 冷加载前置判据与 `codegraph_db_unavailable` 错误码（+65/-0） |
| **本卡** | `rust_ext/src/snapshot.rs`（+31/-5）、`docs/design/abi-error-code-contract.md`（+12/-0） | 打开方式不建库 + 错误码契约 |

- 两卡同一次修复的两个根因（R1/R2），各自独立评审、独立提交；无文件交集，无重复验收。
- 合起来的行为：主库缺失 → `wal_checkpoint_passive` 不建库 → `get_store_or_load` 返回
  `codegraph_db_unavailable` 并 fail-closed（不进入 build）。

## 3. 相邻缺口（owner_route=planner）

| 编号 | 缺口 | 影响 |
| --- | --- | --- |
| G-D3-1-K | K-native 冷加载装载器未实现 | 冷加载数据面仍依赖 legacy 主库 |
| G-D3-1-W | 其它 codegraph 打开点（refresh/build/remove/replicator）建库语义 | 属 G-D3-3 停写拦截卡 |

## 4. 红线核对

- 未写任何生产库；未启停 daemon；未改配置；
- 未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1/CG-D3 其它卡；
- 未吸收 3 个无关 untracked；未执行 `cw refresh --all`（会写 legacy 库，与本批红线冲突）。
