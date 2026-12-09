# CG-D3-3b audit：模块注册与 `snapshot.open_codegraph_db_write` 接入收口

- 任务：`T-1796781745123-38fdf09c`（D3-3 拆批 B）
- 步骤：`S-1796781745134-39a82f6c`（audit，序号 3）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 结论：E1–E4 全部 PASS；本卡只做注册与单点接入，守卫语义与 fs 侧收敛点归 D3-3a（`T-1796781683310-d4aa2858`）

## 1. 门禁核对

| 门禁 | 结论 | 证据 |
| --- | --- | --- |
| E1 模块注册完整 | PASS | `mod.rs` 新增 `pub mod legacy_write_guard;`（+2/−1，仅空行换注释行）；`cargo test --lib legacy_write_guard` **4 passed** 证明模块参与编译且用例可执行 |
| E2 接入位置正确 | PASS | `snapshot_state.rs` 守卫位于 `resolve_codegraph_db_path` 之后、`Connection::open_with_flags`（`SQLITE_OPEN_READ_WRITE`）之前；enforce 下不建连接、不触发 schema 初始化 |
| E3 与 D3-3a 边界清晰 | PASS | 本卡仅 `mod.rs`、`snapshot_state.rs`；D3-3a 为 `legacy_write_guard.rs`、`fs_handlers.rs`、`abi-error-code-contract.md`、`cgd33-*.md`，**文件零交集**；telemetry `entry` 分别 `snapshot.open_codegraph_db_write` 与 `fs.open_codegraph_write`，可区分归因 |
| E4 红线合规 | PASS | 未写任何生产库（未打开旧库写连接、未执行 migration）；未改 `daemon.json`；未启停 daemon；未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1 其它卡；未吸收 3 个无关 untracked；未执行 `cw refresh --all` |

## 2. 实际改动（`git diff --numstat`）

```text
2	1	rust_ext/src/daemon/mod.rs
5	0	rust_ext/src/daemon/snapshot_state.rs
```

- `mod.rs`：在 `pub mod snapshot_state;` 之后新增带注释的模块声明；
- `snapshot_state.rs`：5 行守卫调用（含 2 行说明注释），返回 `Result`，以 `?` 上抛
  `DaemonRpcError`（`legacy_write_blocked`），错误路径与既有 `resolve_codegraph_db_path` 一致。

## 3. 回归

| 命令 | 结果 |
| --- | --- |
| `cargo test --lib legacy_write_guard` | 4 passed / 0 failed |
| `cargo test --lib snapshot_state` | 71 passed / 0 failed |

缺省 `observe` 下守卫放行且只记事件，因此 `snapshot_state` 既有 71 个用例行为不变；
telemetry 在 `cfg(test)` 下改写到系统临时目录，不污染真实数据根。

## 4. 遗留（不在本卡范围）

- enforce 端到端演练（需重启 daemon）归 D3-4 之后的观察期收口；
- Python local 模式直连写路径未接入（G-D3-3-P，已在 D3-3a 审计登记，owner_route=planner）；
- 无独立计数 RPC（G-D3-3-API，观察期看板需要时再补）。

## 5. 提交计划

本卡与 D3-3a 分别提交（白名单互不重叠）：

- D3-3b：`rust_ext/src/daemon/mod.rs`、`rust_ext/src/daemon/snapshot_state.rs`、`cgd33b-test.md`、`cgd33b-audit.md`；
- D3-3a：`rust_ext/src/daemon/legacy_write_guard.rs`、`rust_ext/src/daemon/fs_handlers.rs`、
  `docs/design/abi-error-code-contract.md`、`cgd33-precheck.md`、`cgd33-test.md`、`cgd33-audit.md`。
