# T10 step#2 验证 manifest（snapshot_state 模块隔离回归）

- task: T-1795847624350-48202e98 step#2 (S-1795847624370-494dad04, action=test)
- worktree: C:/git_work/callwarden-worker/runs/t10fix-s1-48202e98, branch run/t10fix-s1-48202e98, HEAD=a592e29
- 命令: `CARGO_BUILD_JOBS=2 cargo test snapshot_state --lib -- --nocapture`（精确 PID 树采样监控）

## 判定

**PASS**：62 passed; 0 failed; 0 ignored（2156 filtered out）；无栈溢出；无挂起；killed=False。

## 实测数字（修复前基线：make_state 冷读 86.7s、RSS +1.6GB；T10-01 定位时 19–22GB 爆炸）

| run | 采样方式 | 树内 RSS 峰值 | 结果 |
|-----|---------|--------------|------|
| run2 | 精确 PID 树（psutil children 递归） | **0.12GB**（124MB，3 进程，测试运行期） | 420s 超时被杀（系统 T6 并行任务内存压力拖慢，非病灶复发） |
| run4 | 精确 PID 树 | **2.08GB**（4 进程，含编译期 cargo+rustc；测试运行期同 run2 仅 ~0.12GB） | **62/62 PASS，670s 完成（测试本体 620.4s）** |

- run4 树内峰值 2.08GB 主要来自编译期 rustc/cargo 常规占用（CARGO_BUILD_JOBS=2）；测试进程树运行期 RSS 峰值以 run2 精确采样为准 ≈ 0.12GB，远低于修复前的 19–22GB。
- 修复前首挂/爆炸点 `test_query_call_chain_down_returns_snapshot_not_ready_when_no_snapshot` 本轮直接 ok（run1/run4 均通过）。

## 采样方法修正（重要，影响 T10-01 历史证据解读）

- 旧看门狗 tmp_watchdog_runner.py 用 tasklist 全局采样，统计**系统内所有** cargo/rustc/callwarden_core 进程 RSS 总和。
- 本轮观测到并行 T6 线测试（`C:/Users/wanpi/AppData/Local/Temp/cw_t6_target`，`cargo test --lib -- --skip snapshot_state`）的测试二进制独立泄漏：936MB→7.6GB→15.88GB，直至退出。
- run1（旧脚本）报告 9.40GB 峰值即被该 T6 进程污染；T10-01 历史证据中"模块隔离 21.1GB 爆炸"的峰值数字建议 reviewer 结合此采样方法缺陷复核。

## 与 T6-02 同根因结论

- 表征同族：T6-02 flaky（os error 10055/1450）与本轮 psutil WinError 1455「页面文件太小」均为系统 commit 空间耗尽。
- T10 修复后其注册路径已无泄漏贡献（测试期 0.12GB）。但 T6 测试集在 `--skip snapshot_state` 条件下仍泄漏至 15.88GB，说明 T6-02 的资源耗尽**另有独立未修病灶**（不在本任务 scope）。
- 结论：两缺陷表征同根因（系统 commit 耗尽），病灶不同源——T10 病灶已由 step#1 修复（a592e29），T6 病灶建议单独立案。

## 证据文件

| 文件 | sha256 |
|------|--------|
| docs/evidence/t10-step2-snapshot-state-isolated-precise-run4.log | a625c546ea0921ad90ba7bc6083216cfcb1ba647ee315fdaa345f7a0fb218a3d |
| docs/evidence/t10-step2-snapshot-state-isolated-precise-run2.log | 8f74cb02774d8936607b9c2371f27b56284716360c6cd55237ec05eb0a75e385 |
| docs/evidence/t10-step2-precise-runner-script.py.txt | e2ab49ec10d15db6176ae93e1a8d98d61e73749d2fa334bde41977af88ae5837 |
