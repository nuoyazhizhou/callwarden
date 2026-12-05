# Phase 4 / D3 行为级验收证据（T-1795507699058-41d9fcbc）

## 1 头部

- AC：D3——同一台机只存在一个 daemon 实例，探活失败不产生第二实例，
  无参启动被拒（根修卡验收标准原文第三条）
- feature：单实例守卫（Python host 锁 spawn 守卫 + Rust single-instance 进程锁）
- 判定：**PASS**（真实进程级验证，四测全过）
- 执行人：纪有据（callwarden-alm-tester-tester01 / sess-tester-roofix-alm01-20261128，role=tester）
- 执行时间：2026-11-28 12:30~12:40 窗口（本机时间）
- 背景：reviewer 总复评（reviewer-verdict-rootfix.json uncovered_paths[1]）记录
  "D3（自愈守卫）验收不在本次总复评证据包内"。既有
  tests/test_host_process_registry.py 覆盖守卫逻辑但 Popen/diagnostic 多为
  mock；本证据补齐**真实进程级**验证（真实子进程并发 + 真实 OS 锁 + 真实
  第二 daemon 进程 + 真实 manifest 读取路径）。

## 2 环境指纹

| 项 | 值 |
|---|---|
| OS | Windows（win32，本机 Git Bash + Python 3.14.3） |
| Python | 3.14.3（C:\Python314\python.exe） |
| pytest | 9.0.2（plugins: timeout-2.4.0, xdist-3.8.0, anyio-4.12.1） |
| 仓库 HEAD（run_revision = code_revision） | c5a23fd323c532200d6ddd0835d60447564188a0 |
| 被测二进制 | rust_ext/target/debug/cw-daemon.exe |
| 二进制 sha256 | 90B0E78B85158DB8FA8807F18E1D1BAB8DBAAC5958CE4D02B1B03ECB860E075C（与 D1/D2 同一二进制） |
| 测试文件 | tests/test_d3_real_process_spawn_guard.py（sha256=a00cc1c44adb36a48274039de17576c0feccd25e5edc3a86478dcad13e1f5773，Phase 4 新增验收测试） |
| 隔离方式 | 场景 2/3 用 w3_live 隔离 daemon（动态端口 6945 + tmp data_root）；场景 1/4 的 host 锁环境经 USERPROFILE 重定向全量隔离到 tmp；共享 daemon（PID 16736）零接触 |

### 漂移声明（与 phase4-d2-evidence.md §2 同）：HEAD c5a23fd vs D1 验收
fea9339 的 3 个 commit 均不进入被测二进制；工作区在途改动仅
rust_ext/src/daemon/resources.rs（R4 线 Rust 源码），不在被测路径上。

## 3 命令原文（可直接复制）

```
cd /c/git_work/callwarden && /c/Python314/python.exe -m pytest -s tests/test_d3_real_process_spawn_guard.py -v --junit-xml=evidence/T-1795507699058-41d9fcbc/phase4-d3-junit.xml > evidence/T-1795507699058-41d9fcbc/phase4-d3-run.log 2>&1
```

## 4 统计

| 项 | 值 |
|---|---|
| collected | 4 |
| passed | 4 |
| failed | 0 |
| errors | 0 |
| skipped | 0 |
| deselected | 0（无 deselect 参数） |
| collection_errors | 0 |
| rc | 0 |
| 用时 | 11.52s |

## 5 必需 nodeid 完成表（脚本生成，非手工编辑）

| nodeid | 状态 | 覆盖验收点 |
|---|---|---|
| tests.test_d3_real_process_spawn_guard::test_concurrent_spawn_two_real_processes_only_one_popen | passed | host 锁唯一权威（并发双 spawn 只起一个） |
| tests.test_d3_real_process_spawn_guard::test_live_daemon_blocks_second_spawn_real_probe | passed | 探活失败不产生第二实例（真实 manifest 判活） |
| tests.test_d3_real_process_spawn_guard::test_second_daemon_process_rejected_when_alive | passed | 无参启动被拒 + 同机只存在一个实例（真实第二进程） |
| tests.test_d3_real_process_spawn_guard::test_spawn_fail_closed_without_authoritative_bind_real_path | passed | 无参 spawn fail-closed（真实读取路径） |

collected(4) == len(required)(4)。

## 6 关键输出（原文摘自 run.log）

```
[D3 实测/并发双 spawn] 2 个真实子进程并发竞争 host 锁，Popen 次数=1（期望恰为 1），results=[{'result': None, 'popen': 1}, {'result': None, 'popen': 0}]
[D3 实测/探活拒第二实例] 真实 manifest 判活 pid=35192 endpoint=https://127.0.0.1:6945，spawn 返回 None，Popen=0 次
[D3 实测/第二实例被拒] 无参第二 daemon 在 0.04s 内 rc=1 被拒（E_DAEMON_ALREADY_RUNNING），原 daemon pid=35192 仍存活且 health 正常
[D3 实测/无参 fail-closed] 无 manifest、无显式 endpoint，真实读取路径下 spawn 返回 None，Popen=0 次（未落默认端口）
============================= 4 passed in 11.52s ==============================
```

场景说明（真实进程级要素）：
- **并发双 spawn**：两个**独立 Python 子进程**（各自完成 import 后经
  ready/go 文件对齐同时起跑）并发调用 `spawn_http_daemon`；host 锁是真实
  OS 命名互斥体（Global\CallWarden_Daemon_<sha256(authority|task_db)[:16]>，
  两子进程 USERPROFILE 相同 → 同一 authority+task_db → 同一把锁）；manifest
  判活与 bind 解析为真实读取路径；仅 Popen 计数拦截（被测对象是"只允许一个
  spawn"，不是 Popen 之后的 daemon 进程）。结果：一个 popen=1、一个 popen=0
  ——恰好一个真正走到启动。
- **探活拒第二实例**：真实隔离 daemon（pid=35192）存活，manifest 为其真实
  写出（pid + process_start_time 双键）；`authority_daemon_diagnostic` 真实
  读取判活 → alive=True → spawn 返回 None，Popen=0。
- **第二实例被拒**：以与隔离 daemon 完全相同的存储环境（同 authority →
  同一把 single-instance 锁）**真实无参启动第二个 cw-daemon 进程**；第二进程
  在 0.04s 内以 rc=1 退出，stderr 含 E_DAEMON_ALREADY_RUNNING（Rust
  single_instance.rs 在 HTTP 预绑定之前获取 authority-scoped 文件锁失败 →
  return 1）；原 daemon 存活且 health 正常——同机只存在一个 daemon 实例。
- **无参 fail-closed**：无 manifest、无 CW_DAEMON_HTTP_ENDPOINT 的干净环境，
  `spawn_http_daemon` 走真实读取路径（不 mock diagnostic / bind 解析）→
  无权威 bind → fail-closed 返回 None，Popen=0（未落默认端口产生孤儿绑定）。

## 7 判读（六条件逐条）

| # | 条件 | 结论 |
|---|---|---|
| 1 | run_revision 与 code_revision 一致，且改动文件零漂移 | **PASS（附声明）**：run 与 HEAD 同为 c5a23fd；在途改动 resources.rs 不在被测路径（见 §2） |
| 2 | required nodeid 全部 passed | **PASS**：4/4 passed |
| 3 | failures / errors / collection_errors 均为 0 | **PASS**：0 / 0 / 0 |
| 4 | required 集内 skipped / xfail 为 0 | **PASS**：0 |
| 5 | deselect ∩ required = ∅ | **PASS**：无 deselect |
| 6 | rc==0 且 collected>0 且 collected==len(required) | **PASS**：rc=0，collected=4=4 |

D3 验收结论：**行为级证实 D3 成立**——
① 并发双 spawn（真实进程 + 真实 OS host 锁）只允许一个真正启动；
② 真实活 daemon 的 manifest 判活使 spawn 拒绝第二实例（Popen=0）；
③ 真实第二 daemon 进程（无参）在 single-instance 锁处 0.04s 内被拒
   （rc=1 + E_DAEMON_ALREADY_RUNNING），原实例不受影响；
④ 无权威 bind 时 spawn fail-closed，不落默认端口。

## 8 附件指针

- junit 原件：evidence/T-1795507699058-41d9fcbc/phase4-d3-junit.xml
  （sha256=9adee6bcdd97313fe2b841b32ade28ed7ccd85bfef6b6ff7a3fbfe8781edcc44）
- 运行日志：evidence/T-1795507699058-41d9fcbc/phase4-d3-run.log
  （sha256=fac5893e8d59d1759c8af85f615af1dbf648df89049d9e3858913ff11f86524d）
- 测试文件：tests/test_d3_real_process_spawn_guard.py
  （sha256=a00cc1c44adb36a48274039de17576c0feccd25e5edc3a86478dcad13e1f5773）
- 复用既有测试：tests/test_host_process_registry.py（F1/F2/F7 逻辑级复核，
  89 passed 基线见 step4-evidence.md 回归段）
