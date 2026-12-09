# CG-D3-3b test：模块注册与冷加载写收敛点接入的回归验证

- 任务：`T-1796781745123-38fdf09c`（D3-3 拆批，与 `T-1796781683310-d4aa2858` 文件零交集）
- 步骤：`S-1796781745134-39a7c338`（test，序号 2）
- Executor：`executor-adr-s3`
- 时间：2026-12-09
- 命令目录：`c:\git_work\callwarden\rust_ext`

## 1. 本卡改动范围（仅两处）

| 文件 | 改动 |
| --- | --- |
| `rust_ext/src/daemon/mod.rs` | 新增 `pub mod legacy_write_guard;` 声明（含 G-D3-3 说明注释） |
| `rust_ext/src/daemon/snapshot_state.rs` | `open_codegraph_db_write` 中 `resolve_codegraph_db_path` 之后、`Connection::open_with_flags` 之前插入 `guard_legacy_write("snapshot.open_codegraph_db_write", resolved.as_path())?` |

与 D3-3a（`legacy_write_guard.rs` / `fs_handlers.rs` / `abi-error-code-contract.md` / `cgd33-*.md`）**文件零交集**，满足拆批的最小所有权原则。

## 2. 结果（2026-12-09 复跑）

| 命令 | 结果 | 覆盖 |
| --- | --- | --- |
| `cargo test --lib legacy_write_guard` | **4 passed / 0 failed / 2778 filtered out** | 守卫三模式语义与事件计数（D3-3a 交付模块，本卡仅注册使其参与编译） |
| `cargo test --lib snapshot_state` | **71 passed / 0 failed / 2711 filtered out** | 冷加载/写收敛点在接入守卫后不回归（缺省 observe 放行） |

原始输出（节选）：

```text
running 4 tests
test daemon::legacy_write_guard::tests::parse_mode_defaults_to_observe ... ok
test daemon::legacy_write_guard::tests::off_mode_does_not_record_and_allows ... ok
test daemon::legacy_write_guard::tests::enforce_mode_blocks_with_stable_code ... ok
test daemon::legacy_write_guard::tests::observe_mode_allows_and_counts ... ok
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 2778 filtered out; finished in 0.02s

running 71 tests
test result: ok. 71 passed; 0 failed; 0 ignored; 0 measured; 2711 filtered out; finished in 1.95s
```

## 3. 接入点正确性

- 守卫位于 `resolve_codegraph_db_path` 之后：此时路径已确定，事件里的 `db_path` 是真实目标；
- 守卫位于 `Connection::open_with_flags` 之前：enforce 模式下不会先打开（甚至创建）旧库文件再拒绝；
- 该函数是 daemon 侧 `snapshot.*` 写路径的唯一收敛点，`entry` 固定为 `snapshot.open_codegraph_db_write`，
  与 D3-3a 的 `fs.open_codegraph_write` 条目在 telemetry 中可区分。

## 4. 测试隔离

- `legacy_write_guard::telemetry_path()` 在 `cfg(test)` 下改写到系统临时目录，
  `snapshot_state` 的 71 个用例即使触发 observe 事件也不会污染真实 `<data_root>/telemetry`；
- 本卡未新增用例：守卫逻辑的用例归 D3-3a（`legacy_write_guard.rs`），本卡职责是注册与接入，
  用既有用例集验证「接入不回归」即可。

## 5. 未运行项与遗留

- 未启用 `CW_LEGACY_WRITE_GUARD=enforce` 做 daemon 端到端演练：本卡红线为不启停 daemon，
  演练归属 D3-4 之后的观察期收口；
- Python local 模式直连写路径不在本卡覆盖范围（G-D3-3-P）。
