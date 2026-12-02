# REQ-PYTEST-BASELINE · contracts.md（contract 卡片）

- feature：pytest-baseline-reconciliation ｜ R 阶段：R3 ｜ 生成时间：2026-12-01 16:45 +0800 ｜ 依据 HEAD：3788feb（规划基线；实施以开工时点实际 HEAD 为准登记）
- 卡片数：1 ｜ 动作类型：test + fix（纯测试对账，生产代码零改动）

## 卡片 C1：`tests/` pytest 全量历史基线红对账（83 项逐类处置）

- **req**：REQ-PYTEST-BASELINE
- **类型**：test ｜ **target_file**：`tests/`（28 个失败文件，逐 step 白名单见 envelope `allowed_edit_scope` 与 task-map.md）
- **符号锚定**：`reuse`（既有测试用例与脚手架为主体，修复=适配）+ `new`（failure-ledger / exemptions.md / baseline_exempt marker 注册为新增测试基建）。两策略 enforcement 点为生产代码，本单只读引用：`task_collab_lifecycle.rs` 的 evidence 门禁段（E_REPORT_EVIDENCE_REQUIRED）、`cli/main.py` 的 workspace root 校验段（E_WORKSPACE_ROOT_REQUIRED）——**均 `reuse` 且不可改**。

### 入参（对账输入）

| 输入 | 来源 | 用途 |
|---|---|---|
| 83 项失败清单（28 文件） | `.design/cli-gate-direct-tests/evidence/pytest-full-run1.txt`（HEAD 3788feb 全量输出） | step#0 与开工实采对账的规划基线 |
| 开工时点全量实采 | `py -3 -m pytest tests/ -q`（原始输出存 evidence/pytest-baseline-open.txt） | failure-ledger 的权威输入（HEAD 可能前移、项数可能漂移） |
| 错误分类 A-F | requirements-brief.md 失败全景表 | step#1-#4 的批次划分依据 |

### 出参（对账产物）

1. `failure-ledger.md`：逐项 test_id / 错误码 / 类别 / 处置结论（修复|豁免|删除）/ 一句话理由，覆盖全部 FAILED/ERROR 无遗漏。
2. `exemptions.md`：豁免清单（test_id、理由、日期），与 `baseline_exempt` marker 集合一致。
3. `tests/conftest.py`：`baseline_exempt` marker 注册 + collection 阶段按 reason 跳过（测试基建）。
4. `end-to-end-evidence.md`：AC-1..AC-5 证据归档（开工/收尾双 HEAD、全量前后输出、diff 对账、豁免一致性）。
5. 修复后的测试文件（按类分批），最终全量 `py -3 -m pytest tests/ -q` rc=0 或仅剩显式豁免。

### 异常路径（对账须覆盖的分支）

- **修复类（A/B/E/F 多数）**：脚手架适配新策略（A 补 evidence_path/evidence_hash；B 显式 --workspace/--root 或注册临时 root；E 替身/显式构造）。负向用例（断言拒绝行为）保持拒绝断言不变——构造缺 evidence / 越界 root 的输入仍应被拒。
- **豁免类（C/D 环境性为主）**：`@pytest.mark.baseline_exempt(reason="...")` + exemptions.md 同步登记；禁止裸 `pytest.mark.skip`（不可检索）。
- **删除类**：仅限确属废弃场景的用例，ledger 记删除理由。
- **升级路径**：发现策略本身错（生产代码与需求矛盾）或疑似生产缺陷 → 停手上报主理人另立单，本单不修不洗白。

### 校验归属

- 断言与处置理由全部在测试/ledger 内完成；**不改生产代码**——若实施中发现必须改生产代码才能对账，即触发升级路径。
- 单 B 交叉甄别：B 类适配不得依赖单 B 未落地行为；发现 cli/main.py 行为漂移影响适配，停手上报。

### 测试要点

- 每文件修完单跑转绿（`py -3 -m pytest <file> -q`）；每 step 收尾跑该 step 涉及文件全集。
- 收尾全量 `py -3 -m pytest tests/ -q`：rc=0 或仅剩显式豁免；`pytest -m baseline_exempt --collect-only -q` 与 exemptions.md 集合一致。

### 基线声明

- **规划基线 HEAD 3788feb（当前 master）；实施时 HEAD 可能已前移，以开工时点实际 HEAD 为准登记**（step#0 登记、step#5 收尾对账，AC-5）。
- git diff 仅允许触及 `tests/` 与 `.design/pytest-baseline-reconciliation/`；`pyproject.toml` 等仓库配置零改动（marker 走 conftest.py）。
- 与单 B（T-1796102753284-fb28ec7c）并行，文件不相交；工作树历史遗留 M 文件不纳入本单对账。
