# CG-C3 precheck：符号身份口径（symbol_hash + locator）

- 任务：`T-1796750942074-54392e28`
- 合同：`TC-T-1796750942074-54392e28` r1
- 依据：`.design/architecture-adr-convergence/codegraph-cutover-plan.md` §5 C3 行 + §9 决策 4（2026-12-04 定稿）
- 口径：只读探针一律 `file:...?mode=ro` + `PRAGMA query_only=ON`，零生产库写入

## 1. 零写入核验

探测脚本：`~/.callwarden/callwarden.db`（legacy）+ `~/.callwarden/graph.db`（K 层）

| 库 | 探测前 (size, mtime) | 探测后 (size, mtime) | 结论 |
| --- | --- | --- | --- |
| `callwarden.db` | `1712381952, 1796750655` | `1712381952, 1796750655` | 未变 |
| `graph.db` | `29122560, 1796687198` | `29122560, 1796687198` | 未变 |

`git status --short` 仅 3 个无关 untracked `deliverables/software-company/*.md`（不吸收）。

## 2. 哈希口径实测

| 对象 | 行数 / 取值 | 长度分布 |
| --- | --- | --- |
| K `blob_symbols.symbol_hash` | 25166 行 / **23605 distinct** | 25166/25166 = 64-hex |
| K `blob_parses`（status=ok） | 1476 | — |
| K `paths` | 1479 | — |
| K `resolved_edges` | 0 | — |
| legacy `symbols.symbol_hash` | 432309 / 380330 distinct | 16-hex 405294 + 64-hex 87 + 11~15-hex 26919 |
| legacy `symbol_contents.content_hash` | 430443 | 16-hex 361924 + 64-hex 44440 + 11~15-hex 24070 |

- K 哈希生成口径：`cas::compute_symbol_content_hash`（`cas.rs:268-274`）
  = `sha256(content).hexdigest()`，`blob_store.rs:383` 落库；与 legacy `symbol_contents.content_hash`
  的 64-hex 子集同口径。
- 交叉验证（抽样）：
  - legacy 16-hex 500 行：`sha256(content)` 命中 K `symbol_hash` **419 行（83.8%）** ⇒
    K 哈希可由内容重算，16-hex legacy 值本身不可等值比较。
  - legacy 64-hex 2000 行 ∩ K 2000 行 = **47** ⇒ 64-hex legacy 行与 K 非同源
    （不同提取/规范化批次），只能按 locator 反查，不能按 hash 直接 join。

## 3. 关键结论：身份 = (symbol_id, locator)，不是单一 id

`symbol_hash` 是**内容寻址**：K 层 25166 行只有 23605 个 distinct 值
（同一段符号正文出现在多文件/多快照即同 hash）。因此

- 同一 snapshot 内 `symbol_id` **稳定且确定**，但**不保证唯一**（同正文不同位置会重值）；
- 唯一身份 = `(symbol_id, locator{path,start_line,end_line})`；
- 跨 snapshot 语义：正文不变 ⇒ `symbol_id` 不变；正文变更 ⇒ `symbol_id` 变更；
  `locator` 随文件移动/行号漂移变化。这是决策 4「按 locator 反查」的直接依据。

## 4. 对外符号载荷站点清单（区分已输出 hash / 仍输出 legacy int）

### 4.1 K 层（`*_via_graph`，12 个 helper，`snapshot_state.rs`）

| helper | 载荷 | 当前身份字段 | 本卡动作 |
| --- | --- | --- | --- |
| `query_file_symbols_via_graph:5836` | `view_symbol_json:5988` | `id`=`local_id`（外泄内部身份）、`symbol_hash` | `id`→null，加 `symbol_id`+`locator` |
| `query_symbol_detail_via_graph:6114` | 17 键 | `content_hash`（=K hash）、无 locator | 加 `symbol_id`+`locator`（保留 `content_hash`） |
| `query_callers_via_graph:6189` | 8 字段 | `caller_id`/`callee_id` 恒 0，无 hash | 加 `caller_symbol_id`+`caller_locator` |
| `query_impact_via_graph:6237` | 6 键 + layer `SymbolMetadata` 7 键 | `symbol_hash`（K 口径经 legacy 索引映射） | 加 `symbol_id`+`locator` |
| `query_tests_via_graph:6271` | 空结构（K 无 test 表） | — | 无符号载荷，不改 |
| `query_defect_correlation_via_graph:6298` | `symbol_hash` 回显 | `symbol_hash` | 加 `symbol_id`（同值）；无路径来源，`locator` 输出 null 并披露 |
| `query_churn_via_graph:6323` | 按文件聚合 | — | 无符号载荷，不改 |
| `query_top_callers_via_graph:6355` | 分组聚合 | 仅 `qualified_name` | 聚合无符号身份，不改（披露） |
| `query_call_heatmap_via_graph:6461` | 分组聚合 | 仅 `group` | 同上 |
| `query_comment_coverage_via_graph:6443` | 恒 `Ok(None)` | — | 不改（G-B3-3 另卡） |
| `query_orphan_symbols_via_graph:6382` | 逐符号行 | `qualified_name`/`module_path`/`name`/`kind` | 加 `symbol_id`+`locator`（DISTINCT 折叠口径不变，取确定性代表） |
| `query_deepest_functions_via_graph:6411` | 逐符号行 | 同上 + `depth` | 同上 |

### 4.2 legacy 兼容层（`query_compat_handlers.rs` / `edit_handlers.rs`）

| 站点 | 身份字段 | 处置 |
| --- | --- | --- |
| `query_compat_handlers.rs:2643` `get_clone_group_detail` members | `symbol_id` = legacy int `symbols.id` | **不在本卡**（见 §7） |
| `snapshot_state.rs:7497` `semgrep findings` | `symbol_id` = legacy int / NULL | **不在本卡**（见 §7） |
| `edit_handlers.rs:85/98` `edit.propose` 回显 | 入参 `symbol_id`（int） | **不在本卡**（见 §7） |
| `query_compat_handlers.rs:816` 等 evolution/impact/search 面 | `symbol_hash`（legacy 16-hex） | 已输出 hash，属 legacy ABI，本卡不改 |

### 4.3 Python / CLI

- `server/daemon_client.py:2738-2786`、`server/tools/tools_*.py`：透明转发 daemon JSON，无本地身份拼装
  ⇒ 本卡不需要改 Python 层。
- `rust_ext/src/cli/*`：无 `symbol_hash`/`symbol_id` 拼装点（grep 0 命中），CLI 原样打印 RPC JSON。

## 5. 映射缺口登记

| 缺口 | 事实 | 归属 |
| --- | --- | --- |
| G-C3-1 legacy 16-hex `content_hash` ≠ K 64-hex `symbol_hash` | 两套哈希空间并存（16-hex 361924 / 64-hex 44440）；`sha256(content)` 可重算但需正文 | 本卡：按 locator 反查，不做等值比较 |
| G-C3-2 legacy 64-hex 行与 K 非同源 | 抽样交集 47/2000 | 本卡：反查只走 locator；同源化归 G-D1-3 重索引 |
| G-C3-3 同 snapshot 内 hash 重值 | 25166 行 / 23605 distinct | 本卡：身份对外为 (symbol_id, locator)；契约测试按此断言 |
| G-C3-4 `resolved_edges`/`resolution_scopes` 未物化 | 边集 0 行 ⇒ 多候选反查的跨文件歧义在当前生产态不发生 | 反查实现需确定性 tiebreak；真实歧义验证随 G-D1-3 |
| G-B3-3 K 无解析期注释列 | `blob_symbols` 无 `has_comment`/`comment_content` | 注释列 schema 扩展另卡，不在本卡 |

## 6. 本卡实现口径（落地细节）

1. `view_api.rs` 新增：
   - `pub struct SymbolLocator { path, start_line, end_line }`
   - `pub struct SymbolIdentity { symbol_id, symbol_hash, locator }`（`symbol_id` 恒等于 `symbol_hash`）
   - `pub fn symbol_identity(symbol_hash, path, start_line, end_line) -> SymbolIdentity` 与
     `pub fn symbol_identity_json(..) -> Value`（唯一序列化点，输出 `symbol_id`/`symbol_hash`/`locator`）
   - `pub fn resolve_symbol_hash_by_locator(store, ws, base_snapshot, scope_prefix, rel_path, start_line, end_line) -> Result<Option<String>, ViewApiError>`
     ：在 scope 内 `file_symbols` 命中行按 `(start_line, end_line)` 精确匹配；多候选取
     `(start_line, local_id)` 最小者（确定性），无匹配 `None`。
2. `snapshot_state.rs`：
   - `view_symbol_json`：`id` = null（不再外泄 `local_id`），追加 `symbol_id` + `locator`，
     `symbol_hash` 保持；`file_instance_id` 保持 0。
   - `query_symbol_detail_via_graph`：追加 `symbol_id` + `locator`（`file_path` 即 locator.path）。
   - `query_callers_via_graph`：`ViewCallerEdge` 扩充 `caller_symbol_hash`/`caller_start_line`/`caller_end_line`，
     输出 `caller_symbol_id` + `caller_locator`（`caller_id`/`callee_id` 保持 0，legacy 对拍不变）。
   - `query_defect_correlation_via_graph`：追加 `symbol_id`（= `symbol_hash`）+ `locator: null`（无路径来源，披露）。
3. `view_api.rs` 内部载荷：
   - `ViewSymbolDetail` 增加 `symbol_id`/`locator`（由其 `file_path`+行号生成）。
   - `impact_report` 的 `LegacySymbolRow` 增选 `s.start_line`/`s.end_line`，layer 成员追加 `symbol_id`+`locator`。
   - `orphan_symbols` / `deepest_functions`：逐符号行追加 `symbol_id`+`locator`；DISTINCT 折叠键保持 legacy 口径，
     代表元按 `(parse_id, local_id)` 最小确定性选取（行数/排序不变）。
4. `docs/design/abi-error-code-contract.md` 增「符号身份契约」小节：值口径变更、1 版本 deprecation、
   locator 反查规则、跨 snapshot 语义、`symbol_id` 内容寻址不唯一（需与 locator 配合）。

## 7. 范围边界与披露

| 事项 | 处置与理由 |
| --- | --- |
| 3 处 legacy-only int 站点（clone_group_detail / semgrep findings / edit.propose 回显） | 不在本卡。这三处读的是 legacy 表且无 K 哈希来源；改值会破坏 legacy 对拍与既有 ABI，登记为 legacy ABI 后续卡（本卡 audit 披露）。 |
| B3 聚合族（top_callers / call_heatmap / comment_coverage） | 输出为分组聚合，无逐符号身份字段；不新增（新增需改造 legacy 行模型）。 |
| `query_tests_via_graph` / `query_churn_via_graph` | 空结构 / 文件级聚合，无符号载荷，不新增。 |
| G-B3-3 解析期注释列 | schema 扩展另卡。 |
| EPIC `T-1796108999469-6b442af4`、D1/D3 卡、生产库写入 | 全程禁触碰/禁写。 |

## 8. 回落契约（不变）

所有 `*_via_graph` 在 K 层不可用/不可等价产出时仍返回 `Ok(None)`，调用侧回落既有 legacy 路径；
本卡只**追加**身份字段，不改任何既有对拍口径字段（`name`/`kind`/`start_line`/`end_line`/`content_hash`）
与 `level_allows` 门控。
