# R2-REPAIR

基线为 master 6b11df7b 与 759dc00b 的隔离合并，只用于整改。先锁定修改前行为，不能将旧实现的错误放行当基准通过。另对 6b11df7b 主线做回归差异对照。旧迁移已完成，按 expected76、nodeid-map 复核，不重复搬迁。不要编辑 tests_core 或 task_collab.rs。新子模块由 lifecycle 局部 path 引入。现有能力无法满足则先停，禁止隐性扩权。新增模块 ≤1500 行。
独立 Tester 对最终 SHA 自建二进制和独占 target，逐次验 cwd、哈希、隔离根和端点。区分 HTTP 外层去重和业务 request_id，覆盖同/异外层、冷热、超窗和重启，对账事件及状态增量。普通与显式 test 的提示词编译分列，三入口及旧版合同重放独立实跑。路径含 ./裸名、重解析及根内别名，读中增长和双写竞争测精确 +1 字节。先冻结所有场景 ID，真实 daemon 走 report/handoff/apply/恢复 close，禁止只用进程内 store 或仅读上游报告。

基线和候选分别固定版本与输出。按符号、AC 和源码测试反查，执行前冻结必测集。必测 collected=required、逐名全过、无失败/忽略/xfail、rc=0，禁止遮蔽、重试刷绿或重写原件。全库另列既有失败和忽略，逐名对照。

使用固定工具链、全新 CARGO_TARGET_DIR、CARGO_INCREMENTAL=0，tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib -- --list，--exact 逐名分批，保存实际 libtest 日志及完整 nodeid 机生 XML。全库 --lib -- --test-threads=1，2872/6/1 仅供参照。独立构建同版 --bin cw-daemon，核路径、PID、SHA256 和路由。临时 HOME、registry、PKI、data_class=test 根。不能复用固定路径或真实端点。三入口为 CLI task create、MCP task_create、task.split 两子项，带步骤和无步骤分开。错开两套全库和磁盘高峰。CLIENT 已在隔离基线中，必须覆盖常规和显式 test。

## 异常矩阵

- X1 裸名和 ./裸名即使存在且哈希正确也拒绝
- X2 越界、重解析点、别名拒绝
- X3 孤儿、并发冲突不覆盖
- X4 前版缺失或过期拒绝
- X5 同请求异载荷拒绝
- X6 读中增长或合计超限回滚
- X7 重启同载荷复用原回执
- X8 换件及归档损坏阻断 apply/close
- X9 跨轮跨身份拒绝
