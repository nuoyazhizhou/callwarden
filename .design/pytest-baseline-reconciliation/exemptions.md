# REQ-PYTEST-BASELINE · exemptions.md（baseline_exempt 豁免清单）

- task：T-1796112148603-2a733bcc ｜ 依据 HEAD：d775832（开工时点实采）
- 约定：本清单与 `tests/conftest.py` 注册的 `baseline_exempt` marker 一一对应；
  `py -3 -m pytest tests/ -m baseline_exempt --collect-only -q` 输出必须与本清单
  test_id 集合相等（AC-2）。禁止裸 `pytest.mark.skip`（不可检索）。
- 状态：骨架（step#0 建档）——豁免项由 step#1-#4 逐类对账后回填。

| # | test_id | 类别 | 豁免理由 | 日期 |
|---|---|---|---|---|
| （暂无——待逐类对账回填） | | | | |
