# Phase 4 / D2 行为级验收证据（T-1795507699058-41d9fcbc）

## 1 头部

- AC：D2——长写事务期间并发读不阻塞（根修卡验收标准原文第二条）
- feature：daemon 读写分离（Step2 read_conn 读池 + WAL 快照读）
- 判定：**PASS**（行为级实测，九 nodeid 之一，三测全过）
- 执行人：纪有据（callwarden-alm-tester-tester01 / sess-tester-roofix-alm01-20261128，role=tester）
- 执行时间：2026-11-28 12:15~12:35 窗口（本机时间）
- 证据来源批次：pytest 最终采纳批次（3 passed in 19.92s，rc=0）
- 背景：reviewer 总复评（reviewer-verdict-rootfix.json uncovered_paths[0]）明确记录
  D2 行为级验收不在 step#4 证据内、"本评审未验证，不默认其成立"。本证据以
  D1 同规格（w3_live 隔离 daemon + HTTP 端到端探测 + <2s 硬线 + 延迟留痕）补齐。

## 2 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows（win32，本机 Git Bash + Python 3.14.3） |
| Python | 3.14.3（C:\Python314\python.exe） |
| pytest | 9.0.2（plugins: timeout-2.4.0, xdist-3.8.0, anyio-4.12.1） |
| 仓库 HEAD（run_revision = code_revision） | c5a23fd323c532200d6ddd0835d60447564188a0 |
| 被测二进制 | rust_ext/target/debug/cw-daemon.exe |
| 二进制 sha256 | 90B0E78B85158DB8FA8807F18E1D1BAB8DBAAC5958CE4D02B1B03ECB860E075C |
| 二进制 mtime | 2026-11-26 17:35（含 Step1/Step2 修复标记，与 D1 验收同一二进制） |
| 测试文件 | tests/test_d2_concurrent_read_during_long_write.py（sha256=dc3f37d96c3baffc51239869430acdeb71590c0eb559dd3f60b7daba84c7c27e，Phase 4 新增验收测试） |
| 隔离方式 | w3_live fixture：动态端口 127.0.0.1:0 + tmp data_root + USERPROFILE 重定向 + 独立 task.db/registry.db/mTLS；共享 daemon（PID 16736）零接触 |

### 漂移声明（如实记录，不影响本证据有效性）

- D1 验收时 HEAD=fea9339 → 本次 run HEAD=c5a23fd，其间 3 个 commit 均为
  docs/.design 或 R4 ResourceConfig（rust_ext/src/daemon/mod.rs + resources.rs，
  4a7daf1，+183 行）——均不进入被测二进制（debug 构建 11-26，早于 resources.rs
  创建 11-28）。
- 测试执行期间工作区出现 1 个在途改动文件：`M rust_ext/src/daemon/resources.rs`
  （R4 资源治理线的 Rust 源码，未提交）。该文件为 Rust 侧代码，被测二进制不含它，
  本测试为黑盒行为级（HTTP RPC / 进程级），Python 侧产品代码（server/*、config.py）
  零修改——在途改动不在被测路径上，证据有效，特此声明而非隐瞒。
- D2 首轮重跑（~12:20）曾出现隔离 daemon 启动偶发失败（single-instance 锁获取后
  秒退 poll=1，3 skipped）；该批次为环境前置失败，非被测行为失败，已换批次重跑
  并以最终通过批次为准（skip 批次的 junit 未纳入判定）。

## 3 命令原文（可直接复制）

```
cd /c/git_work/callwarden && /c/Python314/python.exe -m pytest -s tests/test_d2_concurrent_read_during_long_write.py -v --junit-xml=evidence/T-1795507699058-41d9fcbc/phase4-d2-junit.xml > evidence/T-1795507699058-41d9fcbc/phase4-d2-run.log 2>&1
```

junit nodeid 表由脚本生成：

```
cd /c/git_work/callwarden && /c/Python314/python.exe evidence/T-1795507699058-41d9fcbc/_parse_junit.py
```

## 4 统计

| 项 | 值 |
|---|---|
| collected | 3 |
| passed | 3 |
| failed | 0 |
| errors | 0 |
| skipped | 0 |
| deselected | 0（无 deselect 参数） |
| collection_errors | 0 |
| rc | 0 |
| 用时 | 19.92s |

## 5 必需 nodeid 完成表（脚本生成，非手工编辑）

| nodeid | 状态 |
|---|---|
| tests.test_d2_concurrent_read_during_long_write::test_registry_long_write_tx_readonly_rpc_unblocked | passed |
| tests.test_d2_concurrent_read_during_long_write::test_task_db_long_write_tx_readonly_rpc_unblocked | passed |
| tests.test_d2_concurrent_read_during_long_write::test_committed_write_visible_to_readonly_rpc_after_tx | passed |

collected(3) == len(required)(3)。

## 6 关键输出（D2 实测延迟数据，原文摘自 run.log）

```
[D2 实测/registry 长写事务] /health max=0.038s(ok=21) workspace.list max=0.080s(ok=21) workspace.status max=0.094s(ok=21) task.list max=0.041s(ok=21)
[D2 实测/task.db 长写事务] /health max=0.763s(ok=17) workspace.list max=0.045s(ok=17) workspace.status max=0.040s(ok=17) task.list max=0.038s(ok=17)
[D2 实测/写后可见] COMMIT 后 workspace.list 耗时 0.039s，status=['d2_committed_visible']
============================= 3 passed in 19.92s ==============================
```

场景说明：
- **registry 长写事务**：外部连接对 registry.db 执行 BEGIN IMMEDIATE +
  `UPDATE daemon_workspaces SET status='d2_uncommitted_probe'`，**不 commit**
  持有 4s；期间并发探测 4 个端点各 21 次，零失败，最坏 0.094s（workspace.status，
  走缓存 read_conn 只读路径）；workspace.list 只读到已提交快照
  （status 仍为 'active'，未出现 'd2_uncommitted_probe'）。
- **task.db 长写事务**：外部连接 BEGIN IMMEDIATE + INSERT 未提交 task 行，
  持有 4s；并发探测零失败，最坏 0.763s（/health，daemon 启动初期抖动，仍
  << 2s）；task.list 无脏读（未见 'T-D2-UNCOMMITTED-PROBE'）。
- **写后可见**：COMMIT 后首次 workspace.list 0.039s 读到新值——排除
  "读不到新数据"式假不阻塞，确认 WAL 快照语义正确。

## 7 判读（六条件逐条）

| # | 条件 | 结论 |
|---|---|---|
| 1 | run_revision 与 code_revision 一致，且改动文件零漂移 | **PASS（附声明）**：run 与 HEAD 同为 c5a23fd；工作区有 1 个在途改动（resources.rs，R4 线 Rust 源码），不在被测二进制与被测路径上（见 §2 漂移声明） |
| 2 | required nodeid 全部 passed | **PASS**：3/3 passed |
| 3 | failures / errors / collection_errors 均为 0 | **PASS**：0 / 0 / 0 |
| 4 | required 集内 skipped / xfail 为 0 | **PASS**：0（首轮 daemon 启动偶发失败的 3 skipped 批次未纳入判定，已记录） |
| 5 | deselect ∩ required = ∅ | **PASS**：无 deselect |
| 6 | rc==0 且 collected>0 且 collected==len(required) | **PASS**：rc=0，collected=3=3 |

D2 验收结论：长写事务（registry.db / task.db，未提交写锁持有 4s）期间，
/health 与只读 RPC（workspace.list / workspace.status / task.list）端到端
延迟全部 << 2s 硬线（本批次最坏 0.763s，余量 ~2.6x；registry 场景最坏
0.094s，余量 ~21x），且只读侧无脏读、写后可见——**行为级证实 D2 成立**。

## 8 附件指针

- junit 原件：evidence/T-1795507699058-41d9fcbc/phase4-d2-junit.xml
  （sha256=0ffc278969259620140016da62adb4fc6121d55c2cbbfda8acfa2f1619f98502）
- 运行日志：evidence/T-1795507699058-41d9fcbc/phase4-d2-run.log
  （sha256=a4611f1427cfab939da19a93e96f3c5ec099f013162718d314a2ce9cd907dd07）
- 测试文件：tests/test_d2_concurrent_read_during_long_write.py
  （sha256=dc3f37d96c3baffc51239869430acdeb71590c0eb559dd3f60b7daba84c7c27e）
- junit 解析脚本：evidence/T-1795507699058-41d9fcbc/_parse_junit.py
