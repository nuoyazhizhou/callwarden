# 白名单偏差登记 —— T-1795912295988-d2241a30（daemon-liveness）

登记本卡执行过程中发生的 3 处超出卡单步白名单的改动。每处含：文件 / 所属 step / 超出范围 / 理由 / 影响评估 / 主理人裁决。

| # | 文件 | 所属 step | 超出范围 | 理由 | 影响评估 | 主理人裁决 |
|---|---|---|---|---|---|---|
| 1 | `tests/test_host_process_registry.py` | step#2（commit 019c5c6） | 不在卡 #4-#6 单步白名单，但在 7 文件并集内 | C3 语义变更（winerror=5 降级 → WMI 中介）致 step#1 的 F6 用例必红，被迫最小对齐（winerror=5 断言改走 broker、801 保留降级断言） | 纯测试对齐，不动生产代码；已在该步 commit message + evidence 显式声明 | 接受，终审 reviewer 独立裁定 |
| 2 | `.design/daemon-liveness/payloads/e2-results.json` | step#3（commit c3d1fc7） | 不在卡 #7/#8 白名单亦不在 7 文件并集 | 为已提交 experiment-results.md §8 引用的实验结果数据（schema `cw.e2.daemon-lifecycle.v1`），属证据保全而非扩卡 | 纯数据文件，无代码影响 | 接受 |
| 3 | `tests/test_daemon_autostart.py` | 本次收尾 | 不在 7 文件并集 | C3 语义变更（winerror=5 走 WMI 中介 >1s）致该测试真实 spawn 链超 1.0s 窗口必失败；修法为同文件既有 mock 模式（:44/:88/:124/:135/:145/:152 共 6 处先例）1 行解耦 | 纯测试解耦，保留原全部断言；主理人已独立复现失败并批准 | 接受 |

登记人：executor-daemonlive-3（2026-11-29 收尾）
