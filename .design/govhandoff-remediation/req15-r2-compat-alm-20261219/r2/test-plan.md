# R2-ADAPT · 实施与验收

当前主线迁移，复用 design-02 的 P1–P5 语义，证据归档相对路径必须能被 R1 evidence_versions 消费。原件与受控归档分别核实，区分提交前缺件与合规删除候选副本。以真实 report/handoff 生成的记录进入 apply、恢复 close，禁止仅靠 seed。区分 HTTP 外层与业务层重放，不新增 reported、handoff、pin、归属或 assignment 完成。保留旧门禁边界与兼容规则，先校验权限。

8 MiB 单件、64 MiB 每 workspace+task 累计是本轮工程取值。1 MiB 为 1048576 字节。R1-C、R1-D、R1/R2 三批顶层报告 JSON/XML/TXT/MD 样本最大 2502400 字节。仅约束新归档，不扩大可读根，旧合法件仍可流式验证，不按目录扫描算账。严禁修改 schema。

lifecycle 2942 行，移出 R2 后目标至多 2352 行（原 2292 + 薄接线 60）。tests_core 5309 行，只移出尾段，原 4414 行含 R5 必须保留。task_collab.rs 4052 行仅加声明。三份既有超线只豁免存量，报告前后行数和残余拆分建议。新文件不得超过 1500 行，超过 800 说明取舍。见 nodeid-map.json、original-ac.json。九例旧名不再收集，新名逐一 --exact，原 67 项不变。增量不混入 76。

基线和候选分别固定版本与输出。按符号、AC 和源码测试反查，执行前冻结必测集。必测 collected=required、逐名全过、无失败/忽略/xfail、rc=0，禁止遮蔽、重试刷绿或重写原件。全库另列既有失败和忽略，逐名对照。

使用固定工具链、全新 CARGO_TARGET_DIR、CARGO_INCREMENTAL=0，tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib -- --list，--exact 逐名分批，保存实际 libtest 日志及完整 nodeid 机生 XML。全库 --lib -- --test-threads=1，2872/6/1 仅供参照。独立构建同版 --bin cw-daemon，核路径、PID、SHA256 和路由。临时 HOME、registry、PKI、data_class=test 根。不能复用固定路径或真实端点。三入口为 CLI task create、MCP task_create、task.split 两子项，带步骤和无步骤分开。错开两套全库和磁盘高峰。R2 只验常规客户端，显式 test 兼容性归另一张卡，组合再全验。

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
