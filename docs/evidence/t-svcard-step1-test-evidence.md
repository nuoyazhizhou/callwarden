# T-1795922837228-250a8a00 step#1 测试证据（submit_verdict legacy→v1 枚举映射）

- 卡片：`T-1795922837228-250a8a00`（fix 单，工具壳 Python 侧，零 Rust 改动）
- 日期：2026-11-29
- 缺陷：`server/tools/tools_collab.py` submit_verdict docstring 承诺 legacy→v1 映射但工具体原样透传，legacy 枚举（PRE_VERDICT/approved）被 daemon `E_VERDICT_PHASE_INVALID` / `E_VERDICT_OVERALL_INVALID` 拒绝。

## 修复内容

1. **常量修正**（server/tools/tools_collab.py:57-95）：`_VERDICT_OVERALL_V1` 按冻结基准修正——新增 `request_changes→block`、移除与冻结规则相悖的 `unclear→block`；新增 `_VERDICT_OVERALL_UNVERIFIABLE = ("abstain", "unclear")`。
2. **归一函数** `_normalize_verdict_enum`：空值原样透传（缺参由 daemon required() 拒绝）；legacy 拼写 trim 后精确映射；已是 v1 原样通过；abstain/unclear 与未知值本地 `DaemonRemoteError` 结构化拒绝（错误码与 daemon 写路径一致），不触达 daemon。
3. **决策点裁定**（abstain/unclear）：**本地拒绝**而非映射 block——UNVERIFIED 是 gate 投影态（非写枚举），把「未定」静默伪造成「否决」会篡改评审语义；reviewer 必须显式裁定 pass/block。已在代码注释与 docstring 写明。
4. **i18n**：两条错误消息走 `mcp.messages.collab_verdict_overall_unverifiable` / `collab_verdict_enum_invalid`（zh_CN + en_US 双语新增）。

## 权威映射基准（daemon 冻结 rule row，sqlite_query.rs:368 RULES_PAYLOAD，schema v57 播种）

- phase_map：`PRE_VERDICT→blind_first_pass`、`POST_VERDICT→post_reveal_amendment`
- overall_map：`approved→pass`、`rejected/needs_changes/request_changes→block`、`abstain/unclear→UNVERIFIED`
- 写枚举（task_collab_verdict.rs:56-65）：phase ∈ {blind_first_pass, post_reveal_amendment}、overall ∈ {pass, block}

## 测试结果（全部真实执行，非口头宣告）

| 范围 | 命令 | 结果 |
|---|---|---|
| 目标文件 | `pytest tests/test_http_governance_error_cutover.py -q` | **115 passed / 0 failed** |
| 直接受关 4 文件 | `pytest tests/test_task_verdict_mcp.py tests/test_mcp_collab_identity_wiring.py tests/test_http_combined_worker_cutover.py tests/test_http_unsupported_error_cutover.py -q` | **127 passed / 0 failed** |
| 受影响全（13 文件） | 上两批 + test_collab_direct_read + test_i18n_placeholder_consistency + 4 个只读 http_rpc + test_mcp_i18n_messages + test_mcp_response_budget + test_srv_019 | **426 passed / 0 failed** |

环境：`PYTHONPATH=C:/git_work CW_TEST_MODE=1`，`C:/Python314/python.exe`。原始日志：`docs/evidence/t-svcard-step1-pytest-final.log`（426 全绿那轮）。

新增用例（`TestSubmitVerdictEnumNormalization`，14 个参数化/独立用例）：

- legacy→v1 全枚举映射：phase 2 条（PRE_VERDICT/POST_VERDICT）、overall 4 条（approved/rejected/needs_changes/request_changes）
- v1 原样通过：phase 2 条、overall 2 条
- 空值透传 1 条、trim 归一 1 条
- abstain/unclear 本地拒绝 2 条（断言 `E_VERDICT_OVERALL_INVALID` + message 含 UNVERIFIED + `_route` 未触达）
- unknown phase/overall 本地拒绝 2 条（断言错误码 + 未触达）
- phase/overall 独立归一 1 条

## 孪生件声明（约定 C-1，mcp-identity-wiring task-map.md §250）

本卡变更 `_route` params 形状（phase/overall 归一后下发）。unsupported 侧孪生文件 `tests/test_http_unsupported_error_cutover.py` **无 tools_collab 家族用例**——T2 已核实，本卡独立复核 `grep submit_verdict|append_evidence|tools_collab` 零命中。按 C-1 显式声明无覆盖，无需成对断言；该文件已在 426 全绿轮次中一并回归。

## Adjacent finding（不阻断本卡）

- `tests/test_mcp_i18n_messages.py::test_converted_module_has_no_runtime_chinese_literals[server/mcp_server.py]` 先在红：`mcp_server.py:127` 中文字面量由 commit `ae78373`（D3 自愈守卫，他线）引入，与本卡无关，未修。

## 改动文件

- `server/tools/tools_collab.py`（常量修正 + 归一函数 + submit_verdict 接线 + docstring）
- `tests/test_http_governance_error_cutover.py`（参数化用例期望值同步 + 新增 14 用例）
- `i18n/zh_CN.json` / `i18n/en_US.json`（各 +2 key）
