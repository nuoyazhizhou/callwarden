# CLIENT-CLASS · 实施与验收

普通客户端保持业务参数不变，显式测试客户端在 params 注入 client_class。原 parse_request 仍拒绝额外业务键。对照必须走真实客户端和专用隔离根，模拟生产分类也只能用临时根。保留两个环境信号各自独立的运行结果。普通模式不能替代显式模式。冻结 76 名、task_prompt、test_client_guard 相关选集，新增单测与实际 RPC 分列。

基线和候选分别固定版本与输出。按符号、AC 和源码测试反查，执行前冻结必测集。必测 collected=required、逐名全过、无失败/忽略/xfail、rc=0，禁止遮蔽、重试刷绿或重写原件。全库另列既有失败和忽略，逐名对照。

使用固定工具链、全新 CARGO_TARGET_DIR、CARGO_INCREMENTAL=0，tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib -- --list，--exact 逐名分批，保存实际 libtest 日志及完整 nodeid 机生 XML。全库 --lib -- --test-threads=1，2872/6/1 仅供参照。独立构建同版 --bin cw-daemon，核路径、PID、SHA256 和路由。临时 HOME、registry、PKI、data_class=test 根。不能复用固定路径或真实端点。三入口为 CLI task create、MCP task_create、task.split 两子项，带步骤和无步骤分开。错开两套全库和磁盘高峰。R2 只验常规客户端，显式 test 兼容性归另一张卡，组合再全验。

## 异常矩阵

- X1 未知键或伪装 role 拒绝
- X2 标记类型错误拒绝
- X3 错误 workspace 拒绝
- X4 空 task_id 拒绝
- X5 普通与显式 test 测试根等价
- X6 模拟生产根测试写拒绝
- X7 错模板哈希拒绝
- X8 无步骤仅系统恢复
- X9 第二子项缺绑定不通过
