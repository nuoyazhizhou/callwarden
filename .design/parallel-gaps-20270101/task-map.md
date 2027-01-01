# 并行执行清单

设计基线 1f09b2b24f6dbb0ef9c1f2a5864f8edc19cb83a5。产品基线 85031a9b1408962e7d30a417c39ad3a5e48376bb。三个新任务与 G2、WIRE 无依赖关系。各自仅使用一个独立执行窗口。先查当前精确绑定和租约，已有持有人则由原窗口继续。E06 不在本批。

|任务|ID|前置|写入文件|
|---|---|---|---|
|DEP|T-1798797677382-87ace90f|T-1795663571791-34b69f20|docs/reports/task-prerequisite-binding.md|
|EV|T-1798797677383-9bd1bdb7|T-1798680458707-caa095a6、T-1798776425488-54e166b1、T-1798776425487-b5c4f190|scripts/verify_frozen_evidence.py|
|B6-BIN|T-1798797677384-33ee4a33|T-1798472673248-e0d39df1|docs/reports/b6-binary-retest.md|

## DEP REQ-01

`$cw-task-run T-1798797677382-87ace90f`

- AC-DEP.1 → S-1798797957837-53a1cf80 · pending
- AC-DEP.2 → S-1798797957838-53a47be0 · pending
- AC-DEP.3 → S-1798797957838-53a54890 · pending

证据 evidence/ParallelGaps/DEP/<run>/manifest.json

## EV REQ-02

`$cw-task-run T-1798797677383-9bd1bdb7`

- AC-EV.1 → S-1798797959651-bfbae79c · pending
- AC-EV.2 → S-1798797959651-bfbc3340 · pending
- AC-EV.3 → S-1798797959651-bfbcaa64 · pending

证据 evidence/ParallelGaps/EV/<run>/manifest.json

## B6-BIN REQ-03

`$cw-task-run T-1798797677384-33ee4a33`

- AC-B6-BIN.1 → S-1798797961332-23efe08c · pending
- AC-B6-BIN.2 → S-1798797961332-23f0e644 · pending
- AC-B6-BIN.3 → S-1798797961332-23f147ec · pending

证据 evidence/ParallelGaps/B6-BIN/<run>/manifest.json

G2 T-1798776425489-d709bb7d 与 WIRE T-1798680458708-6337dfa3 使用既有合同，避免重复领取。G3 和 E2E 各自等待 G2 和 WIRE 关闭并核验，G4 等 G3。可同时启动规划和隔离准备，构建和 D2 时延采样须检查资源。登记回执只代表登记时状态，未验收产品、未合并、未发布。
