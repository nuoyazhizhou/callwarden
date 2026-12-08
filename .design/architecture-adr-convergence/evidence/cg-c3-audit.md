# CG-C3 audit：符号身份口径

- 任务：`T-1796750942074-54392e28`
- 合同：`TC-T-1796750942074-54392e28` r1 `sha256:4dec467b78b08e178e7fc243feb4d832a2114461bad6094ee5f4f90d3725a102`
- 依据：cutover-plan §5 C3 行 + §9 决策 4

## 1. 白名单核对

`git diff --name-only` + `git status --short`：

| 文件 | 类型 | 在合同 `allowed_edit_scope` |
| --- | --- | --- |
| `rust_ext/src/daemon/graph_store/view_api.rs` | 修改 | ✅ |
| `rust_ext/src/daemon/snapshot_state.rs` | 修改 | ✅ |
| `docs/design/abi-error-code-contract.md` | 修改 | ✅ |
| `.design/architecture-adr-convergence/evidence/cg-c3-precheck.md` | 新增 | ✅ |
| `.design/architecture-adr-convergence/evidence/cg-c3-test.md` | 新增 | ✅ |
| `.design/architecture-adr-convergence/evidence/cg-c3-audit.md` | 新增（本文件） | ✅ |

无越界文件；Python 层（`server/*`、`cli/*`）零改动（precheck 已证明这两层无本地身份拼装）。

## 2. 证据 provenance

| 证据 | sha256 |
| --- | --- |
| `cg-c3-precheck.md` | `daea4ec8b2b48900dde027f9eb7146602efe25715893014a3ef2ddc975c1478c` |
| `cg-c3-test.md` | `e3ff07119cbc21322d74a492edf47e7091517517887648bba1f028b5ef7e9984` |
| `view_api.rs`（改动后） | `1647732aeacda8cc816cac00fa952f200ed7c78a037e26e1c80e538cbeb22e4e` |
| `snapshot_state.rs`（改动后） | `421227f4c01f701ce34eed135f8645854ac37f6d38ea9862ca62a37982f48a19` |
| `abi-error-code-contract.md`（改动后） | `ef8f9f55c9ccc7d91e9a12086f851fba545e015acd87d68d45112c224c129dfd` |

diff 规模：3 文件 `+657 / -38`。

## 3. 红线核验

| 红线 | 结果 |
| --- | --- |
| 生产库写入 | 无。所有探针 `mode=ro` + `PRAGMA query_only=ON`，探测窗口内两库 `(size, mtime)` 不变（`zero_write_unchanged: true`）；无 `cw refresh` / 无 SQL 写语句 |
| EPIC `T-1796108999469-6b442af4` | 未触碰（本卡为独立 `T-1796750942074-54392e28`，无父子关联） |
| D1 / D3 卡 | 未触碰 |
| 3 个无关 untracked `deliverables/software-company/*.md` | 未加入、未修改、未删除（提交时按白名单 `git add` 指定路径） |

## 4. 决策 4 符合性核对

| 决策 4 条款 | 实现 | 证据 |
| --- | --- | --- |
| 对外稳定身份 = `symbol_hash` + `locator{path,start_line,end_line}` | `SymbolIdentity`/`SymbolLocator` + 唯一序列化点 `to_json` | `view_api.rs`；单测 `symbol_identity_json_has_no_internal_identity` |
| 字段名保留 `symbol_id`（值 = `symbol_hash`），1 版本 deprecation | 所有 K 符号载荷追加 `symbol_id` 且恒等于同载荷 `symbol_hash` | `view_api.rs` / `snapshot_state.rs`；单测 5 例 |
| 兼容层读旧值按 `locator` 反查 | `resolve_symbol_hash_by_locator`（精确行范围；多候选 `local_id` 最小；无命中 `None`） | 单测 `resolve_symbol_hash_by_locator_round_trips_with_file_symbols`；探针「同 parse 同行范围重复分组 0」 |
| 内部 `(parse_id, local_id)` 不外泄 | `file_symbols` 载荷 `id` → `null`；`SymbolRow`/`SymbolIdentity` 不上送内部键 | 单测 `view_symbol_json_exposes_decision4_identity` |

## 5. 范围外事项处置

| 事项 | 处置 |
| --- | --- |
| legacy-only 3 处 int `symbol_id`（`get_clone_group_detail` 成员、`semgrep findings`、`edit.propose` 回显） | 不在本卡。这三处读 legacy 表且无 K 哈希来源，改值会破坏既有 legacy ABI 与对拍；已登记为 **legacy ABI 后续卡**（precheck §7 / test §5） |
| `top_callers` / `call_heatmap` 分组聚合 | 无逐符号身份字段，不新增（新增需改造 legacy 行模型） |
| `query.tests` / `query.churn_analysis` | 空结构 / 文件级聚合，无符号载荷 |
| G-B3-3 解析期注释列（`has_comment`/`comment_content`） | schema 扩展**另卡**（本卡只承接符号 id 口径） |
| 生产态 K 实机载荷观测 | 需重启 daemon 注入 `CW_CODEGRAPH_SOURCE=graph`，超出只读探针边界；归灰度切流任务 |
| 真实边集下 locator 多候选歧义 | 生产 `resolved_edges=0`；归 G-D1-3 重索引后复核 |

## 6. 回滚方式

纯增量改动，`git checkout -- rust_ext/src/daemon/graph_store/view_api.rs rust_ext/src/daemon/snapshot_state.rs docs/design/abi-error-code-contract.md`
即回到基线；新增证据文件单独删除即可。无 schema 变更、无数据迁移、无运行时配置变更，
因此不需要回滚脚本或数据修复。

## 7. 结论

白名单内、证据齐全、红线未破、决策 4 四条全落地，范围外事项均已披露并指定归属。
提交 Executor → Reviewer。
