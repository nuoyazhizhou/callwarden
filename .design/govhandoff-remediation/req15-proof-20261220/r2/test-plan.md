# R2-RECEIPT

先读 ac-map.md 和 gates.json。每个编号的全部断言、输入、失败对照、输出、版本、命令、独立 Tester 证据路径和 SHA256 单列。零缺行、零替代。收集集合按新旧同口径计算，新增与原集交集为空。禁止到裁决阶段再补必测。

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
