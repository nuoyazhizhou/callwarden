# 三项并行任务

设计快照 021d0a0b6811a5624aec7b125de47ffe56675430，产品提交 570d805a22c6d1e588c60d88c66de47f076996f2。登记回执为当时状态，启动前核当前投影、租约与实际输入。以下三张单可同时启动，每个独立窗口只领一张。

|任务|ID|已关前置|产品写入范围|
|---|---|---|---|
|EV-INT|T-1798817113103-8861e2ca|T-1798797677383-9bd1bdb7|scripts/verify_frozen_evidence.py|
|B6-HIST|T-1798817113104-fa7f8bb8|T-1798472673248-e0d39df1、T-1798797677384-33ee4a33、T-1798381093990-377ace9d、T-1798224762221-d28a77dc|docs/reports/b6-historical-evidence.md|
|EV-ARCH|T-1798817113105-6b93d102|T-1797761922369-afb011f7、T-1798776425488-54e166b1、T-1798680458707-caa095a6|scripts/archive_evidence_run.py|

## EV-INT REQ-01

`$cw-task-run T-1798817113103-8861e2ca`

- AC-EV-INT.1 → S-1798817448233-49b92308 · pending
- AC-EV-INT.2 → S-1798817448233-49bb79dc · pending
- AC-EV-INT.3 → S-1798817448233-49bc6568 · pending

证据 evidence/EVB6/EV-INT/<run>/manifest.json

## B6-HIST REQ-02

`$cw-task-run T-1798817113104-fa7f8bb8`

- AC-B6-HIST.1 → S-1798817450056-b662bed8 · pending
- AC-B6-HIST.2 → S-1798817450056-b664e85c · pending
- AC-B6-HIST.3 → S-1798817450056-b6658adc · pending

证据 evidence/EVB6/B6-HIST/<run>/manifest.json

## EV-ARCH REQ-03

`$cw-task-run T-1798817113105-6b93d102`

- AC-EV-ARCH.1 → S-1798817451576-1100f440 · pending
- AC-EV-ARCH.2 → S-1798817451576-11033340 · pending
- AC-EV-ARCH.3 → S-1798817451576-1103f30c · pending

证据 evidence/EVB6/EV-ARCH/<run>/manifest.json

G3 T-1798776425490-2a423aad 与 E2E T-1798680458709-3c8cf6e6 按既有合同使用各自审定链，不重建或重复领取。E06 T-1798619982000-19165e88 原窗口继续。EV-INT 不修改本地主干。B6-HIST 不代表验收通过。EV-ARCH 不修改 daemon 与共享证据目录。三卡各自独立交付，后续采纳或发布另行决定。
