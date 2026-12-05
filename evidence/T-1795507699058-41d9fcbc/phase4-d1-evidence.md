# Phase 4 / D1 证据复核（T-1795507699058-41d9fcbc）

## 1 头部

- AC：D1——全仓构建期间 /api/health 与只读 RPC <2s（根修卡验收标准原文第一条）
- feature：daemon 可用性（Step1 后台构建 + Step2 读池）
- 判定：**PASS（复核通过，可重现）**
- 执行人：纪有据（callwarden-alm-tester-tester01 / sess-tester-roofix-alm01-20261128，role=tester）
- 执行时间：2026-11-28 12:35~12:40 窗口（本机时间）
- 复核对象：executor step4 证据（step4-evidence.md，sha256=05d3a186…，
  commit fea9339）+ reviewer 独立复跑（reviewer-verdict-rootfix.json
  verification[4]，最坏 0.454s）。本批次为 Phase 4 抽样复跑，确认 D1 可重现。

## 2 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows（win32，本机 Git Bash + Python 3.14.3） |
| Python | 3.14.3（C:\Python314\python.exe） |
| pytest | 9.0.2（plugins: timeout-2.4.0, xdist-3.8.0, anyio-4.12.1） |
| 仓库 HEAD（run_revision = code_revision） | c5a23fd323c532200d6ddd0835d60447564188a0 |
| 被测二进制 | rust_ext/target/debug/cw-daemon.exe |
| 二进制 sha256 | 90B0E78B85158DB8FA8807F18E1D1BAB8DBAAC5958CE4D02B1B03ECB860E075C（与 executor/reviewer 复核批次同一二进制，日志两次打印确认） |
| 测试文件 | tests/test_refresh_build_availability.py（executor commit fea9339，未改动） |
| 隔离方式 | w3_live fixture（动态端口 + tmp data_root + USERPROFILE 重定向）；共享 daemon（PID 16736）零接触 |

漂移声明同 phase4-d2-evidence.md §2（HEAD 前进 3 commit 均不进入被测二进制；
在途 resources.rs 不在被测路径）。

## 3 命令原文（可直接复制）

```
cd /c/git_work/callwarden && /c/Python314/python.exe -m pytest -s tests/test_refresh_build_availability.py -v --junit-xml=evidence/T-1795507699058-41d9fcbc/phase4-d1-junit.xml > evidence/T-1795507699058-41d9fcbc/phase4-d1-run.log 2>&1
```

## 4 统计

| 项 | 值 |
|---|---|
| collected | 2 |
| passed | 2 |
| failed | 0 |
| errors | 0 |
| skipped | 0 |
| deselected | 0（无 deselect 参数） |
| collection_errors | 0 |
| rc | 0 |
| 用时 | 61.25s |

## 5 必需 nodeid 完成表（脚本生成，非手工编辑）

| nodeid | 状态 |
|---|---|
| tests.test_refresh_build_availability::test_refresh_large_repo_probes_stay_alive | passed |
| tests.test_refresh_build_availability::test_build_graph_timeout_background_probes_stay_alive | passed |

collected(2) == len(required)(2)。

## 6 关键输出（本批次实测，原文摘自 run.log）

```
[D1 实测/refresh] /health max=0.209s /v1/rpc max=0.215s (health_ok=10 rpc_ok=10)
[D1 实测/build] /health max=0.208s /v1/rpc max=0.033s (health_ok=155 rpc_ok=155)
======================== 2 passed in 61.25s (0:01:01) =========================
```

与历史实测对比（最坏值）：
| 批次 | refresh 最坏 | build 最坏 | 结论 |
|---|---|---|---|
| executor（step4-evidence.md） | 0.557s | 0.119s | << 2s |
| reviewer 复跑 | 0.454s | 0.155s | << 2s |
| **本批次（Phase 4 抽样复跑）** | **0.215s** | **0.208s** | **<< 2s，可重现** |

三批次同量级，最坏 0.557s（余量 ~3.6x），D1 可重现性确认。

## 7 判读（六条件逐条）

| # | 条件 | 结论 |
|---|---|---|
| 1 | run_revision 与 code_revision 一致，且改动文件零漂移 | **PASS（附声明）**：run 与 HEAD 同为 c5a23fd；测试文件未被改动（fea9339 原样）；在途 resources.rs 不在被测路径（见 phase4-d2-evidence.md §2） |
| 2 | required nodeid 全部 passed | **PASS**：2/2 passed |
| 3 | failures / errors / collection_errors 均为 0 | **PASS**：0 / 0 / 0 |
| 4 | required 集内 skipped / xfail 为 0 | **PASS**：0 |
| 5 | deselect ∩ required = ∅ | **PASS**：无 deselect |
| 6 | rc==0 且 collected>0 且 collected==len(required) | **PASS**：rc=0，collected=2=2 |

D1 复核结论：**PASS——D1 在隔离环境可重现**，最坏 0.215s（本批次）/
0.557s（历史最坏），均 << 2s 硬线。残留已知限制沿用 reviewer 风险①裁决：
实证对象是 D1/D2 修复版二进制（debug 90B0E78B…）而非 HEAD 全量源码构建，
"HEAD 重编 + 可用性重跑"已建议并入 R4 resource-governance 验收项。

## 8 附件指针

- junit 原件：evidence/T-1795507699058-41d9fcbc/phase4-d1-junit.xml
  （sha256=0e150e1856d519133226f5fe5d27985c6b79ae4f912aff305e77a24eb802bd22）
- 运行日志：evidence/T-1795507699058-41d9fcbc/phase4-d1-run.log
  （sha256=5cc424b9e5e1769fb444697c39764b8e96471c6b08d6c9cacd51a57132d9b56c）
- 原始证据（复核对象）：evidence/T-1795507699058-41d9fcbc/step4-evidence.md
  （sha256=05d3a186fcaaf9d319ce01e43e06312430854f27839d1e5b836ff50d20b40c50）
- reviewer 总复评：evidence/T-1795507699058-41d9fcbc/reviewer-verdict-rootfix.json
  （sha256=5e5b948e…573d）
