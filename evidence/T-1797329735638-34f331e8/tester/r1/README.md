# tester/r1 收录说明（Executor R3 第二阶段）

- 治理卡：T-1797389700468-db582ca4（REQ15-GOVHANDOFF-R3）
- 收录身份：workbuddy-r3-executor-20261215 / sess-r3-executor-20261215-01 / Sage-S2.1-Flash / implementer
- 收录日期：2026-12-15
- 隔离树基线：4dc2d3a256e830ec4225e8ef73c9bae6fe587e3e（detached，干净）

## 来源（树外原件）

Tester 站原件目录（树外，未入库）：

`C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/govhandoff-20261215-r3-rf1/evidence/T-1797389700468-db582ca4/tester/r1/`

原件共 27 文件：三个案目目录（obs-001/、p3-d/、p3-c/）各 7 文件（re-verification-receipt.md、events-raw.json、projection-raw.json、assignment-raw.json、lease-events-raw.json、contract-body-raw.json、sha256sums.txt），顶层 6 文件（verification-report.md、identity-register.json、lease-acquire.json、lease-release.json、query_readonly_tester.py、register_identity_tester.py）。

## 脱敏项（仅此一处）

- `lease-acquire.json`：`result.token` 与 `result.lease_token` 两个字段值替换为 `"[REDACTED]"`，其余内容原样。
- 其余 26 个文件一律原样复制，一字未改。原始导出中的 daemon 权威数据（含 C:/Users/wanpi 路径、session 字符串）保持原样——那是账本事实，与已入库的审计报告口径一致。

## 原件 → 副本映射

| 树外原件 | 树内副本 | 处理 |
| --- | --- | --- |
| verification-report.md | verification-report.md | 原样 |
| identity-register.json | identity-register.json | 原样 |
| lease-acquire.json | lease-acquire.json | 脱敏（token/lease_token → [REDACTED]） |
| lease-release.json | lease-release.json | 原样 |
| query_readonly_tester.py | query_readonly_tester.py | 原样 |
| register_identity_tester.py | register_identity_tester.py | 原样 |
| obs-001/（7 文件） | obs-001/（7 文件） | 原样 |
| p3-d/（7 文件） | p3-d/（7 文件） | 原样 |
| p3-c/（7 文件） | p3-c/（7 文件） | 原样 |

## 校验记录

- 树外原件：三案 `sha256sum -c sha256sums.txt` 全 OK（18 数据文件）；顶层 6 文件 + 3 案 manifest 共 9 件逐一 sha256 记录于树外 executor/r1/collection-receipt.md。
- 树内副本：三案 `sha256sum -c sha256sums.txt` 全 OK，与树外原件逐字节一致；顶层 5 个原样件 SHA256 与原件一致。
- 树内最终清单：`sha256sums.txt`（本目录全部文件，含本 README 与脱敏件）由 executor 重新生成。
