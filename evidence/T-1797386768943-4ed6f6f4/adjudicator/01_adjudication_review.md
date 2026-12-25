# Adjudicator 独立裁决核验清单（OBS-003 R1 后续）

- dispatch_id: `REQ15-OBS003-R1-FOLLOWUP-4ed6f6f4`
- task_id: `T-1797386768943-4ed6f6f4`
- 角色: adjudicator（独立于 Executor 与 Reviewer 的全新空会话）
- 裁决时间: 2026-12-25（本机时钟）
- daemon 投影（写前复读）: `lifecycle_status=review`、`workflow_status=adjudication_pending`、`action=ADJUDICATE`、`required_role=adjudicator`、`authorization.lease_role=reviewer`、`review.state=passed`、`verdict_id=V-f3e104729f8169e45bf0227d`、`step_id=null`、`assignment=A-0265fb6a4434747ee35856ee(queued)`、`must_be_new_session=true`

## 1. 开工能力预检

- L0 宿主工具：读/写/shell 可用（本文件即写入产物，Bash/Python 可执行）。
- L1 治理通道：CLI `cw`（canonical 根 C:/git_work/callwarden）+ daemon RPC `HttpDaemonRpcClient`（与前三棒同一权威面）。
- Role Prompt Bundle：`cw task prompt T-1797386768943-4ed6f6f4 --format llm` 逐字读取，模板 `cw.aprime.adjudicator.startup.v1`，role_contract_hash `sha256:3a0004bb...`，task_contract_hash `sha256:4f00667b...`，与派工单一致。
- mutation recheck：`mutation_recheck_required=true`；所有治理动作前经 daemon 实时复读（`task.next_action` / `task.status`），不沿用旧投影。

## 2. 候选树与冻结版本核验

| 项 | 实测 | 判定 |
| --- | --- | --- |
| 候选树 | `C:/Users/wanpi/.codex/worktrees/obs003-4ed6f6f4/callwarden` | 与派工单一致 |
| 分支 | `codex/obs003-4ed6f6f4` | 一致 |
| HEAD | `a03632162a3c15d58d62ff1aa026b27c4788c6ba` | = 冻结 code_revision ✓ |
| 工作树 | `git status --porcelain` 空 | 干净 ✓ |
| 基线 | `fc5c542de6a7ac4de0edff89e46ed5b4e96ac0dc` | 一致 |
| 单文件 diff | `git diff --stat fc5c542d..HEAD` → `tests/test_architecture_doc.py \| 220 +++...---`，1 file changed, 207 insertions(+), 13 deletions(-) | 白名单内 ✓ |
| 内容 SHA（CRLF 工作树） | `a75893c609cc110176973a73c81494fd035e569d108be80aa76aeafc095106f1` | 与冻结值逐字节一致 ✓ |
| 内容 SHA（LF git blob） | `e65462953d5e1c99883b0e0c7b49f9bb07f55e8b578c264f892228594cb2fd1f` | 与冻结值逐字节一致 ✓ |
| 源码抽查 | 旧弱断言 `str(actual_count)` 0 命中；`_MAIN_TOOL_DECL_RE`(L452)、`_CATEGORY_ROW_RE`(L459)、`len(rows)==heading_categories`(L519)、`declared_mcp==mcp_sum`(L533)、`_assert_doc_mcp_tool_count_consistent`(L545) 全部在位 | 结构化声明比对真实落地 ✓ |

说明：核验过程中 Bash 会话 cwd 曾漂移至 canonical 根（其 HEAD=基线 fc5c542d），导致中间一次比对误用 canonical 树文件；已改用 `git -C <候选树>` 与绝对路径重算，上表全部数值以候选树原件为准。Tester 证据 AC-2 §2 亦如实记录同类 cwd 偏差并将其批次转化为基线对照（18 passed），判定方法不受影响。

## 3. 同版 PASS 与 verdict 复核

- Reviewer 身份：`wb-review-obs003-4ed6f6f4` / `inst-wb-review-obs003-4ed6f6f4-20261225` / `sess-wb-review-obs003-4ed6f6f4-20261225-9d3b71c2` / model `Tencent Hunyuan Hy` / role `reviewer` —— 与 Executor（`wb-exec-obs003-4ed6f6f4` / ...-7f3a9c）及 Tester（`wb-tester-obs003-4ed6f6f4` / ...-a28eb2fe）身份字段全部不同，独立性成立。
- Verdict：`V-f3e104729f8169e45bf0227d`，overall=pass，phase=blind_first_pass，findings_count=4（F1 planner / F2 executor / F3 executor / F4 planner，均非阻断且 subject 带 owner_route 标记），request_id `req-obs003-4ed6f6f4-review-verdict-34de6fdccb7b`，event_id 1402。
- reviewer_pass handoff：`he-8c8558b4c266641e431c82f3`，request_id `req-obs003-4ed6f6f4-review-handoff-598c0ab2fc0b`，event_id 25360，`matches_current_routing=true`（daemon `task.next_action.inbound_handoff` 原文回读）。
- daemon `task governance-projection`：`Verdicts: 1 - V-f3e104729f8169e45bf0227d overall=pass state=verdict-normalization/v1` —— verdict 已持久化 ✓。
- Reviewer 证据清单：`evidence/T-1797386768943-4ed6f6f4/reviewer/05_reviewer_evidence_manifest.json`，实测 SHA-256 `dad3b7dbb8606316846373ade3afd458eefd405e5e0e2876201188cd211842d` = 派工单绑定值 ✓；其内 `candidate_head=a0363216...`、`target_sha256_crlf/lf` 与冻结值一致。
- Reviewer 治理回执 `07_reviewer_governance_receipt.json`：verdict event 1402、handoff event 25360、lease `L-a4146f6efc38bf8e` 已 released、无 token 落盘 ✓。

## 4. 逐 AC 证据复核（Tester 独立取证）

Tester 身份：`wb-tester-obs003-4ed6f6f4` / `inst-wb-tester-obs003-4ed6f6f4-20261225` / `sess-wb-tester-obs003-4ed6f6f4-20261225-a28eb2fe`（只读取证，未取租约）。证据清单 `evidence/T-1797386768943-4ed6f6f4/tester/99_evidence_manifest.json` 实测 SHA-256 `a5fe21718e1f761197b9e3a53f568840648ec217df5403a14ca50195d6eb0654` = 派工单绑定值 ✓。

| AC | 判据要点 | 证据原件 | 复核结论 |
| --- | --- | --- | --- |
| AC-1 | 弱存在性断言升级为结构化声明比对，无静默跳过/MASKING | `AC-1.md`（SHA 见清单） | PASS：旧断言 0 命中；标题/声明行/21 行表/行号连续/求和/5 处声明一致均为独立 assert；MASKING 扫描仅 L301 历史注释 |
| AC-2 | 新断言全过、既有测试零新增失败（18 既有 + 3 新增 = 21） | `AC-2.md`、`03_positive_pytest_candidate.log`、`junit_candidate.xml`、`04_junit_nodeid_table_candidate.txt` | PASS：junit 原件实测 `tests=21 errors=0 failures=0 skipped=0`，rc=0；21 条 nodeid 全 passed（脚本解析非手抄） |
| AC-3 | 文档突变时断言必定报错（未捕获 AssertionError 真实转红） | `AC-3.md`、`05_negative_red_probe.py`、`06_probe_*.log`、`06_probe_summary.txt` | PASS：control rc=0；A/B/C/D/E 五类突变 rc=1 未捕获 AssertionError，traceback 指向被测断言行；树内零写入 |
| AC-4 | 单文件白名单、无合并/推送/部署、无 token 落盘 | `AC-4.md` | PASS：diffstat 207+/13- 单文件；merges 0 条；分支无 upstream；token 扫描仅注释命中 |

## 5. 常规关单六条件复核

1. `run_revision(a0363216) == code_revision(a0363216)`，工作树干净，无漂移 ✓
2. required nodeid 全部 passed（21/21，junit 脚本解析）✓
3. failures = errors = collection_errors = 0 ✓
4. required 集 skip = xfail = 0 ✓
5. 无 deselect / 无 -k / 无 collect-only 过滤 ✓
6. rc=0 且 collected=21 = len(required) > 0 ✓

无步骤任务（step_id=null）以客观交付与验收证据核实：junit 原件、AC-1~4、独立负向探针、Reviewer 独立复跑与 6/6 转红、源码静态抽查均一致。

## 6. 白名单与凭据纪律复核

- 改动仅 `tests/test_architecture_doc.py`（+207/−13），无越界文件、无 merge、未推送、未部署 ✓
- 三棒证据目录扫描无真实租约 token 落盘；仅脱敏 lease_id/fencing（Reviewer `L-a4146f6efc38bf8e`、Executor `L-32ca3f61f23b8ecc` 均已 released）✓
- 本棒租约凭据仅驻单一受控进程内存，回执只记脱敏 lease_id/fencing_counter ✓

## 7. 裁决结论

**ACCEPT**。同版 Reviewer PASS、四条 AC 证据、六条件、白名单、租约/fencing 纪律全部核验通过，无阻断项。

遗留（非阻断，均不阻止本卡关单）：
- F1（planner）：docs/architecture.md MCP 243 vs AST 257、CLI 87 vs 85 历史漂移，建议另立文档对齐卡；
- F2/F3（executor）：负例硬编码「17 分类」与括号分类数未交叉核对，待文档对齐卡一并处理；
- F4（planner）：Executor 证据 01_preflight_notes.md L29 CLI 求和笔误（87 应为 85），原件按分版不可变保留。

后续动作：按 `authorization.lease_role=reviewer` 取本人 reviewer 作用域租约执行 `task.apply` → 复读 `applied_pending_close` → `task.close` → 复读 `lifecycle_status=closed` + `workflow_status=completed`。已关单后停在主理人收尾，不合并、不推送、不部署。
