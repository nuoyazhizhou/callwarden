# REQ-PYTEST-BASELINE · ac-map.md

- feature：pytest-baseline-reconciliation ｜ R 阶段：R3 ｜ 生成时间：2026-12-01 16:45 +0800 ｜ 依据 HEAD：3788feb（规划基线）
- 追溯：REQ-PYTEST-BASELINE ↔ 卡片 C1（contracts.md）↔ task_id（task-map.md）↔ AC（本文件）↔ 证据（evidence/）

| AC | 陈述（Given/When/Then） | 证据采集方式 |
|---|---|---|
| AC-1 | Given failure-ledger.md 与开工实采失败全集，When 逐项核对，Then 每项有且仅有一种处置结论（修复/豁免/删除）且附一句话理由（为什么现在这样是对的）；清单覆盖全部 FAILED/ERROR 无遗漏 | failure-ledger.md 全表 + 与 pytest-baseline-open.txt 对账，§AC-1 |
| AC-2 | Given 豁免项，When 检索，Then 统一 marker `baseline_exempt`（tests/conftest.py 注册，reason 入 marker）+ exemptions.md 清单（test_id、理由、日期），且 `pytest -m baseline_exempt --collect-only -q` 与清单集合一致 | marker 注册 diff + collect-only 输出 + exemptions.md 三方对账，§AC-2 |
| AC-3 | Given 全量 `py -3 -m pytest tests/ -q`，When 收尾验证，Then rc=0 或仅剩显式豁免（skip 且 marker=baseline_exempt）；不存在未解释的 FAILED/ERROR；豁免清单与逐项结论一致 | pytest-baseline-close.txt 原始输出 + 退出码，§AC-3 |
| AC-4 | Given git diff，When 对账，Then 仅触及 `tests/` 与 `.design/pytest-baseline-reconciliation/`（零生产代码改动；pyproject.toml 等仓库配置零改动）；如有生产代码例外须单列说明（预期无） | `git rev-parse HEAD` + `git diff --stat` 对账，§AC-4 |
| AC-5 | Given 开工与收尾时点，When HEAD 对账，Then 两时点 HEAD 均登记于 end-to-end-evidence.md；与规划基线 HEAD 3788feb 的 83 项差异逐项甄别（新增失败标注来源，含并行单 B 甄别）；不得覆盖并行提交 | 双 HEAD 登记 + 83 项基线对账表，§AC-5 |

人工 AC 判据：AC-1 以 ledger 全表逐行有结论+理由为准；AC-2 以 marker/清单/collect-only 三方集合相等为准；AC-3 以全量退出码与剩余失败全为 baseline_exempt skip 为准；AC-4 以 git diff 文件清单白名单比对为准；AC-5 以双 HEAD 登记 + 漂移项逐条甄别为准。
