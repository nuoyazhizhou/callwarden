# CG-C3 test：符号身份契约验证

- 任务：`T-1796750942074-54392e28`
- 合同：`TC-T-1796750942074-54392e28` r1
- 代码口径：见 `cg-c3-precheck.md` §6；文档契约：`docs/design/abi-error-code-contract.md` §2.6

## 1. 单元测试（K 层契约）

命令：`cargo test --lib -- view_api snapshot_state`

```text
test result: ok. 111 passed; 0 failed; 0 ignored; 0 measured; 2665 filtered out; finished in 19.73s
```

既有 105 例全绿（无回归）+ 新增 6 例：

| 用例 | 覆盖验收点 |
| --- | --- |
| `view_api::tests::symbol_identity_json_has_no_internal_identity` | 序列化只出 `symbol_id`/`symbol_hash`/`locator`；`symbol_id == symbol_hash`；载荷无 `local_id`/`parse_id`/`id` |
| `view_api::tests::resolve_symbol_hash_by_locator_round_trips_with_file_symbols` | `locator → symbol_id` 往返一致；行范围无命中 → `None`；路径不存在 → `None` |
| `view_api::tests::symbol_id_stable_in_snapshot_and_semantics_across_snapshots` | 同 snapshot 重复查询同 id；跨 snapshot：正文不变 ⇒ id 不变，正文变更 ⇒ id 变更；`locator` 指向本文件行范围 |
| `view_api::tests::callers_and_b3_rows_carry_symbol_identity` | `query.callers` 每条边带 `caller_symbol_id`+`caller_locator`（id==hash、path==caller_file）；`get_orphan_symbols` / `get_deepest_functions` 逐行带 `symbol_id`/`symbol_hash`/`locator` |
| `view_api::tests::impact_layers_carry_symbol_identity` | impact layer 成员 `symbol_id` == 本载荷 `symbol_hash`（可往返）+ `locator` 路径/行号正确 |
| `snapshot_state::tests::view_symbol_json_exposes_decision4_identity` | `file_symbols` 载荷 `id` 恒 `null`、`file_instance_id` 保持 0、`symbol_id`/`locator` 正确、无 `local_id`/`parse_id` 外泄 |

## 2. 静态检查

命令：`cargo check --lib`

```text
Finished `dev` profile [unoptimized + debuginfo] target(s) in 18.75s
```

0 error（warning 为仓库既有项，与本卡无关）。

`rustfmt --check`：两文件存在 75 处**既有**格式偏差（如 `view_api.rs:422`、`snapshot_state.rs:25`，
均非本卡改动行）。本卡未对全文件执行 `rustfmt`，避免把无关行纳入 diff；新增代码按周边风格书写。

## 3. 生产只读探针（零写入）

脚本：`PRAGMA query_only=ON` + `file:...?mode=ro`；探测前后两库 `(size, mtime)` 不变
（`zero_write_unchanged: true`）。

| 指标 | 实测 | 结论 |
| --- | --- | --- |
| `blob_symbols` 行数 | 25166 | — |
| distinct `symbol_hash` | 23605 | 内容寻址：同 snapshot 内 `symbol_id` **不唯一**，唯一身份 = `(symbol_id, locator)` |
| 非 64-hex `symbol_hash` | 0 | K 层身份全部是 64-hex sha256 |
| 非法行范围（`start_line<1` 或 `end_line<start_line`） | 0 | `locator` 行号始终可构造 |
| 同一 parse 内相同 `(start_line,end_line)` 分组数 | 0 | `resolve_symbol_hash_by_locator` 在当前数据上**零歧义**（多候选分支为防御性 tiebreak） |
| 单 hash 最高重值次数 | 43 | 实证「按 `symbol_id` 单独 join 不安全」 |
| `paths` 行数 | 1479 | `locator.path` 来源齐备 |
| legacy `symbol_contents` | 430443（16-hex 361924 / 64-hex 44440） | 两套哈希空间并存 ⇒ 旧值只能按 locator 反查 |

## 4. 生产行为不回归

- `GRAPH_CAPABLE_COMMANDS = ["symbol","file","search","stats"]`（`codegraph_source.rs:46`），
  且 `CW_CODEGRAPH_SOURCE` 默认 `legacy` ⇒ 本机生产路径仍走 legacy，K 切面由
  `level_allows` 门控（恒 false 时不执行）。
- 实测 `cw file rust_ext/src/daemon/codegraph_source.rs`（只读 RPC）正常返回 27 个符号，
  说明 legacy 输出路径未被本卡改动破坏。
- 对拍口径字段（`name`/`kind`/`start_line`/`end_line`/`content_hash`）与 `Ok(None)` 回落契约
  在所有 `*_via_graph` 中保持原样，新增字段均为纯追加。

## 5. 未覆盖项与归属

| 未覆盖 | 原因 | 归属 |
| --- | --- | --- |
| 生产态 K 载荷实机观测（`CW_CODEGRAPH_SOURCE=graph` 下的 RPC 输出） | 需要重启 daemon 注入环境变量，超出「只读、零写入」探针边界；K 载荷形状由 6 个 temp store 单测覆盖 | 灰度切流任务（C/D 组） |
| 真实边集下多候选 locator 歧义验证 | 生产 `resolved_edges=0`，同 parse 同行范围分组实测为 0 | G-D1-3 全量重索引后复核 |
| legacy 64-hex 与 K 同源化 | 抽样交集 47/2000，属提取批次差异 | G-D1-3 |
| 解析期注释列（G-B3-3） | schema 扩展另卡 | 注释列 schema 扩展卡 |
| legacy-only 3 处 int `symbol_id` 站点 | 见 precheck §7（改动会破坏 legacy 对拍） | legacy ABI 后续卡 |
