# REQ-15 · 同版验收

每卡在写前反查 AC、符号、变更文件及必测集。A 固定 baseline-nodeids.txt 共 51 项（模块内 50 项和 sqlite_query 域同名匹配的既有用例 1 项，后者只运行不修改），记录拆分前后完整名称的一一对应。B 固定 A 清单和增量。对旧断言 test_n1_waiver_apply_then_close_roundtrip，保留相同 BLOCKED 输入但验证拒绝，另用合法夹具验证原往返目的。保留缺事件、错误依据、旧 PASS、重开及跨工作区覆盖。

各角色用工作树外独立 CARGO_TARGET_DIR、临时数据根、临时归档根、配置、端口和凭据。候选及对照均只运行隔离进程。不得改共享实例、数据库、守卫或服务配置。未能证明隔离时不得启动或发写请求。

```powershell
tokenslim run git diff --check
tokenslim run cargo test --manifest-path rust_ext/Cargo.toml --locked --lib -- --list
tokenslim run cargo test --manifest-path rust_ext/Cargo.toml --locked --lib verdict_gate
tokenslim run cargo test --manifest-path rust_ext/Cargo.toml --locked --lib daemon::task_collab
tokenslim run cargo test --manifest-path rust_ext/Cargo.toml --locked --lib
tokenslim run cargo build --manifest-path rust_ext/Cargo.toml --locked --bin cw-daemon
```

- 冻结 required 完整 nodeid。保留原始输出及机生 JUnit 或等价逐例解析。revision 相同、全部 required 通过、required 无 skip 或 xfail、无计划内漏选、rc=0、实际 collected 等于所需数量。大范围基线红项单列，不能当通过。以 05388b1d 的同环境实跑确认原六项失败和一项跳过的归属。隔离对照可用固定 SHA 的树外源码快照，登记路径与哈希，不额外创建可写工作树。
- A 对照 ce1d8290ff6a09d960408050e800d26dc5223e9d 和 A 最终版本。验证每个相关文件物理行数，保留 R2 原模块路径和 hook-contract-r3.md。隔离 RPC 前后核等价，记录已知 N2 仅作对照。B 对照 A 原版和 B 最终版，原 rev2/test-plan.md 与 AC-R1-1 至 6 全覆盖。
- B 必测最新两种无效投影 × review 两入口 × 有无普通 waiver，加入更早完整 PASS、伪造授权、存量豁免、未完成退回及错租约反例。复查受影响的 applied 恢复路径。合法完整三段链、法定历史豁免、允许范围内的显式 waiver 各自核入账和恢复。保留 OBS-001 与 P3-C 复演。证明负例无部分业务写和正例单次落账。
- 保留运行进程 PID、路径、哈希、端口及数据路由、请求响应、前后状态、事件和 assignment、隔离重启、旧合同重放与三个既有入口绑定。只读 MCP 可核投影，MCP 入口绑定用既有隔离测试，不改写入策略。校验 evidence 来源、脱敏、哈希和原件。故障不刷绿，缺条件保留阻塞。
- 证据根在树外 r1-recovery-20261217/evidence/<task_id>/<role>/<round>/，每个 AC 附独立索引、输入/输出版本及证据 SHA256。身份和 lease 仅用当班本人，原始 token 禁止落盘。正式交接由 daemon 持久化，Tester 独立复验与交接回执分开。
