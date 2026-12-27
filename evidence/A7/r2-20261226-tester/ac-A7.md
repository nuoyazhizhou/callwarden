# AC-A7 · 新增 CLI 分类表逐名一致性门禁（Tester r2 独立复验）

- 结论：PASS
- AC / REQ：AC-A7 · REQ-01（contracts.md CT-01 A7 · `tests/test_architecture_doc.py` · 前置 A6 已关闭）
- task_id：T-1798280087759-9ebb7489（ac-map.md REQ-01|A7|A6 预分配；executor 提交 36775447e819e90c2d45949a9ca30640d2884c8b，status=isolated_candidate_not_in_master）
- 派工号：DISP-A7-20261226-R1-TST1
- run_revision：`e7ec7bc6cf00311d7d3535dd1c2174ab4e546f84`（候选树 detached HEAD，本棒实测 `git rev-parse HEAD`）
- code_revision：`e7ec7bc6cf00311d7d3535dd1c2174ab4e546f84`（冻结候选提交；= run_revision）
- code_baseline：`020d8a49`（父提交 / 派工卡代码基线）
- branch：detached HEAD（只读复用已登记候选树；未新建 worktree、未切分支、未清理）
- 时间：2026-12-26（r2 复验；执行原件落盘于 16:21–16:24，本棒续写 16:2x 补最终文件）

## 第 2 段 · 环境指纹

- OS/arch：Windows 11（win32 x64）· CPython 3.14.3（`C:/Python314/python.exe`）· pytest 9.0.2 · tokenslim 0.6.0（透传）· rustc/cargo 未涉及（不触 Rust）
- 环境变量：`CW_TEST_MODE=1` · `PYTHONPATH=C:/git_work/cw-a7-iso`（隔离 checkout 父目录）· `PYTHONDONTWRITEBYTECODE=1`（避免向只读候选树写 `__pycache__`）· 独立 HOME/USERPROFILE/CALLWARDEN_HOME、树外 scratch（证据落盘点 `C:/git_work/callwarden/evidence/A7/r2-20261226-tester/`，候选树零写入）
- 执行工作区：`C:/git_work/cw-a7-iso/callwarden`（相对 canonical 治理根 `C:/git_work/callwarden`；只读复用的已登记候选 worktree，运行前后 `git status --porcelain` 均为空，未新建 worktree、未切分支、未清理）
- 工作区 HEAD：`e7ec7bc6cf00311d7d3535dd1c2174ab4e546f84`（`git status --porcelain` 运行前后均为空，无未跟踪文件）
- 抑制副作用的无害开关：`-p no:cacheprovider`（不写 `.pytest_cache`）；测试选择、断言与统计不受影响
- 治理通道（L1）：只读核对；本棒零治理 mutation（未注册身份、未取 lease、未写 verdict/handoff/apply/close，未落盘任何 token）

## 第 3 段 · 命令原文

```bash
# 1) collect-only（同版同参数）
cd C:/git_work/cw-a7-iso/callwarden && CW_TEST_MODE=1 PYTHONPATH=C:/git_work/cw-a7-iso PYTHONDONTWRITEBYTECODE=1 \
  tokenslim run C:/Python314/python.exe -m pytest tests/test_architecture_doc.py tests/test_category_source.py \
  --import-mode=importlib -p no:cacheprovider --collect-only -q
# rc=0；46 collected（29 + 17）；明细见 collect_only.log

# 2) 验证集全量（contracts.md CT-01 A7 第 4 条冻结命令，带 junit 原件）
cd C:/git_work/cw-a7-iso/callwarden && CW_TEST_MODE=1 PYTHONPATH=C:/git_work/cw-a7-iso PYTHONDONTWRITEBYTECODE=1 \
  tokenslim run C:/Python314/python.exe -m pytest tests/test_architecture_doc.py tests/test_category_source.py \
  --import-mode=importlib -p no:cacheprovider -v \
  --junitxml=C:/git_work/callwarden/evidence/A7/r2-20261226-tester/junit.xml
# rc=0；46 passed in 4.71s（原 42 + 新增 4）

# 3) 冒烟集补充批（test-cw 冻结 smoke 6 文件）
cd C:/git_work/cw-a7-iso/callwarden && CW_TEST_MODE=1 PYTHONPATH=C:/git_work/cw-a7-iso PYTHONDONTWRITEBYTECODE=1 \
  tokenslim run C:/Python314/python.exe -m pytest tests/test_abi_contract.py tests/test_i18n_key_existence.py \
  tests/test_i18n_placeholder_consistency.py tests/test_cli_reference_sections.py tests/test_external_import_scope.py \
  tests/convergence/test_db_retire_prod_purity.py --import-mode=importlib -p no:cacheprovider -v \
  --junitxml=C:/git_work/callwarden/evidence/A7/r2-20261226-tester/smoke_junit.xml
# rc=0；167 passed in 28.73s

# 4) 七类负例注入复核（内存变异脚本，独立解析文档主分类表）
cd C:/git_work/callwarden/evidence/A7/r2-20261226-tester
C:/Python314/python.exe a7_negative_recheck.py
# rc=0；positive_anchor_passed=true；M1–M7 全部 rejected，拦截来源正确；结果 a7_negative_recheck.json
```

> 负例脚本（`a7_negative_recheck.py`）以路径独立加载 `cli/categories.py` 的 `COMMAND_CATEGORIES` 为唯一期望源，对文档主分类表做七类内存突变并逐类断言被明确拒绝；M1（同总数错行）突变下 MCP 门禁仍通过，证明 CLI 门禁按分类名逐名绑定，非 MCP/总数换皮。

## 第 4 段 · 统计

- AC-A7 验证批（required 集）：collected=46 · passed=46 · failed=0 · error=0 · skipped=0 · xfail=0 · deselected=0 · collection_errors=0 · rc=0
- 冒烟补充批：collected=167 · passed=167 · failed=0 · error=0 · skipped=0 · xfail=0 · rc=0
- 正向锚点（负例脚本独立解析）：21 行 · 声明 87 · workspace_database=7 · identity=2 · 独立 CLI 解析 ok
- 负例 M1 同总数错行：rejected，逐名≠COMMAND_CATEGORIES（第 1 行 8≠7）；MCP 门禁仍通过
- 负例 M2 缺行：rejected，行数 20≠21；M3 重复：rejected（'GC' 重复）；M4 未知分类：rejected（'NoSuchCategory' 不存在）
- 负例 M5 声明突变：rejected，三方不一致（声明 86 / 表格求和 87 / 代码实测 87）；M6 非数字：rejected，数据行数 20≠声明 21；M7 历史 85 表：rejected（第 1 行 6≠7）
- MCP 列相对基线未变（21 行）；`cli/categories.py`、`docs/architecture.md` 及白名单外文件零改动

## 第 5 段 · 必需 nodeid 完成表

> 下表由脚本从 `junit.xml` 机械生成（源 `nodeid_table.md`，统计源 `junit_stats.json`），未手写。

| nodeid | outcome |
|---|---|
| `tests.test_architecture_doc::test_doc_archived_files_documented` | passed |
| `tests.test_architecture_doc::test_doc_audit_chain_documented` | passed |
| `tests.test_architecture_doc::test_doc_cli_category_counts_consistent` | passed |
| `tests.test_architecture_doc::test_doc_cli_category_counts_rejects_declaration_and_bad_cells` | passed |
| `tests.test_architecture_doc::test_doc_cli_category_counts_rejects_missing_duplicate_unknown` | passed |
| `tests.test_architecture_doc::test_doc_cli_category_counts_rejects_same_total_wrong_row` | passed |
| `tests.test_architecture_doc::test_doc_covers_v14_to_v25_versions` | passed |
| `tests.test_architecture_doc::test_doc_external_symbols_documented` | passed |
| `tests.test_architecture_doc::test_doc_gc_tables_documented` | passed |
| `tests.test_architecture_doc::test_doc_has_all_table_group_sections` | passed |
| `tests.test_architecture_doc::test_doc_lists_all_mixins` | passed |
| `tests.test_architecture_doc::test_doc_lists_all_mixins_rejects_count_mismatch` | passed |
| `tests.test_architecture_doc::test_doc_lists_all_mixins_rejects_duplicate_rows` | passed |
| `tests.test_architecture_doc::test_doc_lists_all_mixins_rejects_missing_section` | passed |
| `tests.test_architecture_doc::test_doc_lists_all_mixins_rejects_same_count_wrong_name` | passed |
| `tests.test_architecture_doc::test_doc_lists_all_mixins_rejects_stale_assembly_example` | passed |
| `tests.test_architecture_doc::test_doc_lists_all_mixins_rejects_wrong_file` | passed |
| `tests.test_architecture_doc::test_doc_mcp_tool_count_consistent` | passed |
| `tests.test_architecture_doc::test_doc_mcp_tool_count_matches_code_actual` | passed |
| `tests.test_architecture_doc::test_doc_mcp_tool_count_rejects_ast_drift` | passed |
| `tests.test_architecture_doc::test_doc_mcp_tool_count_rejects_bare_digit_only` | passed |
| `tests.test_architecture_doc::test_doc_mcp_tool_count_rejects_category_cell_mutation` | passed |
| `tests.test_architecture_doc::test_doc_mcp_tool_count_rejects_category_drift` | passed |
| `tests.test_architecture_doc::test_doc_mcp_tool_count_rejects_declaration_mutation` | passed |
| `tests.test_architecture_doc::test_doc_mcp_tool_count_rejects_table_cell_mutation` | passed |
| `tests.test_architecture_doc::test_doc_schema_version_gate_rejects_stale_doc` | passed |
| `tests.test_architecture_doc::test_doc_schema_version_matches_code` | passed |
| `tests.test_architecture_doc::test_doc_task_quality_findings_documented` | passed |
| `tests.test_architecture_doc::test_doc_task_symbol_changes_documented` | passed |
| `tests.test_category_source.TestToolCliMapping::test_cli_only_in_shared_categories_valid` | passed |
| `tests.test_category_source.TestToolCliMapping::test_extraction_covers_core_domains` | passed |
| `tests.test_category_source.TestToolCliMapping::test_mapping_keys_exactly_cover_all_tools` | passed |
| `tests.test_category_source.TestToolCliMapping::test_mapping_subcommands_exist_static` | passed |
| `tests.test_category_source.TestToolCliMapping::test_mapping_top_level_commands_exist` | passed |
| `tests.test_category_source.TestToolCliMapping::test_mapping_value_shape` | passed |
| `tests.test_category_source::test_cli_categories_command_count` | passed |
| `tests.test_category_source::test_cli_categories_cover_all_top_level_commands` | passed |
| `tests.test_category_source::test_cli_categories_desc_key_no_placeholder_risk` | passed |
| `tests.test_category_source::test_cli_categories_metadata_complete` | passed |
| `tests.test_category_source::test_cli_categories_no_duplicate` | passed |
| `tests.test_category_source::test_cli_only_categories_flagged` | passed |
| `tests.test_category_source::test_mcp_categories_exactly_partition_registered_tools` | passed |
| `tests.test_category_source::test_mcp_category_count_17` | passed |
| `tests.test_category_source::test_mcp_category_keys_subset_of_cli` | passed |
| `tests.test_category_source::test_mcp_cli_category_refs_exist` | passed |
| `tests.test_category_source::test_mcp_tool_count_258` | passed |

（46/46 passed，与 `nodeid_table.md` 逐行一致。）

## 第 6 段 · 关键输出

```
# pytest_run.log（尾行）
collected 46 items
tests\test_architecture_doc.py .............................             [ 63%]
tests\test_category_source.py .................                          [100%]
============================= 46 passed in 4.71s ==============================

# collect_only.log
tests/test_architecture_doc.py: 29
tests/test_category_source.py: 17

# smoke_run.log（尾行）
collected 167 items
tests\test_abi_contract.py ...........................                   [ 16%]
tests\test_i18n_key_existence.py .............                           [ 23%]
tests\test_i18n_placeholder_consistency.py ............................. [ 41%]
........................................................................ [ 84%]
........
tests\test_cli_reference_sections.py ........                            [ 94%]
tests\test_external_import_scope.py .......                              [ 98%]
tests\convergence\test_db_retire_prod_purity.py ...                      [100%]
============================ 167 passed in 28.73s =============================

# a7_negative_recheck.json（节选）
positive_anchor_passed: true（declared_cli=87, expectation_categories=21, workspace_database_cli=7, identity_cli=2）
M1_same_total_wrong_row: rejected（≠ COMMAND_CATEGORIES：第 1 行 8 ≠ 实测 7）
M2_missing_row: rejected（行数：20 ≠ 21）  M3_duplicate_category: rejected（重复：'GC'）
M4_unknown_category: rejected（不存在：'NoSuchCategory'）  M5_declaration_mutation: rejected（三方不一致：86/87/87）
M6_non_numeric_cell: rejected（数据行数：20 ≠ 声明 21）  M7_historical_85_table: rejected（≠ COMMAND_CATEGORIES：第 1 行 6 ≠ 7）
mcp_gate_still_passes_on_m1_mutation: true  independent_cli_parse_ok: true  mcp_column_unchanged_vs_baseline: true
```

候选 diff（`git diff 020d8a49..HEAD --stat`）：`tests/test_architecture_doc.py` +196（877→1073，规则 47 不拆分保留同一解析边界；`_cli_category_expectation` 以路径独立加载 `cli/categories.py` COMMAND_CATEGORIES 为唯一期望源；新增逐名绑定门禁：21 行、行序、唯一性、键集合、每行 CLI 数与总声明 87==表格求和==代码实测三方一致；正向锚点 workspace_database=7、identity=2；3 个负向用例覆盖七类突变；原 MCP 258 门禁与既有用例零改动）。另 `cw_task_commit_ledger.json` 为 executor 提交后任务登记（task_id↔commit_id，治理台账非产品代码，不属 AC-A7 代码净差异——代码净差异仅 `tests/test_architecture_doc.py` +196）。

## 第 7 段 · 判读

**PASS** — 六条件逐条成立：
① run_revision == HEAD == code_revision（`e7ec7bc6`，本棒实测 `git rev-parse HEAD`）；`git status --porcelain` 为空、无未跟踪文件（无未提交漂移）；基线→候选代码净差异仅 `tests/test_architecture_doc.py` +196，与派工 scope 一致 → 成立。
② required nodeids（第 5 段 46 条）⊆ junit 结果，且 46/46 == passed → 成立。
③ 验证批 failures=0、errors=0、collection_errors=0（collect-only rc=0、collected 46）→ 成立。
④ required 集 skipped=0、xfail=0（junit skipped=0）→ 成立。
⑤ 未使用 `-k` / `--deselect` / known-red，deselected=0，collected=46 == required=46 → 成立。
⑥ command_rc=0、collected=46>0、collected == len(required)=46 → 成立。

补充：冻结冒烟批 167 passed rc=0；七类负例注入复核全部 rejected 且拦截来源正确（逐名≠COMMAND_CATEGORIES / 行数 / 重复 / 未知分类 / 三方不一致 / 数据行数 / 历史 85 表），M1 同总数错行下 MCP 门禁仍通过，证明门禁按分类名逐名绑定、禁止用总数或自身解析结果自证——满足合同第 3 条。GAP：无。环境/漂移风险：无。本棒只读复验，未改任何测试或生产代码，候选树未被改动（运行前后 `git status --porcelain` 均空）。上一轮会话在产出本两件最终文件前被 502 DNS 故障终止（getaddrinfo ENOTFOUND api-maas.teleai.com.cn），全部执行原件已在档并复算 SHA-256，本棒未重跑任何测试。

## 第 8 段 · 附件指针

- `evidence/A7/r2-20261226-tester/manifest.json`（本卡证据清单，schema cw.evidence.manifest.v1）
- `evidence/A7/r2-20261226-tester/junit.xml`、`pytest_run.log`（AC 验证批 junit 原件与原始输出）
- `evidence/A7/r2-20261226-tester/collect_only.log`（collect-only 原件）
- `evidence/A7/r2-20261226-tester/nodeid_table.md`、`junit_stats.json`（脚本生成骨架）
- `evidence/A7/r2-20261226-tester/smoke_junit.xml`、`smoke_run.log`、`smoke_junit_stats.json`（冒烟批）
- `evidence/A7/r2-20261226-tester/a7_negative_recheck.py`、`a7_negative_recheck.json`（七类负例注入复核）
