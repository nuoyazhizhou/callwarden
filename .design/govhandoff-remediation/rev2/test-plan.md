# 测试与证据计划

本文件给出执行范围，不声明已通过。先从本卡 AC、现有 Rust 测试和实际影响文件反查，按测试名冻结 required 清单和负例。构建与测试在隔离候选根运行。每棒用独立临时目录、CARGO_TARGET_DIR、归档根、端口和测试数据。禁止连接共享 daemon 做写入复演。

```powershell
tokenslim run cargo test --manifest-path rust_ext/Cargo.toml --locked --lib -- --list
tokenslim run cargo test --manifest-path rust_ext/Cargo.toml --locked --lib <已冻结的测试名> -- --exact
tokenslim run cargo build --manifest-path rust_ext/Cargo.toml --locked --bin cw-daemon
tokenslim run git diff --check
```

用实际完整测试名逐个替换占位符，或按同域过滤器批跑并证明所收集的集合完全相同。检索测试前先列明要求覆盖的场景。Rust 原始清单与输出须完整留存，机读解析或 JUnit 按用例逐项核结果，缺失、少收、跳过、失败、无断言、退化到字符串检查均不合格。工具链有 pytest 时保留原始 JUnit，按 test-cw 六条件核。不能用空集作通过。

- R1 先实跑原 verdict_gate 全域与相关 next_action、apply、close、回滚和重放用例。隔离构造受控证据对象，区分法定缺项豁免与越权。保存新旧 daemon 在同一组独立夹具的差异。
- R2 叠加 R1 全部相关回归、report、handoff、幂等、受控归档、回收后复算以及完整 CLI → 隔离 daemon 行为。覆盖 P3-D 两版、P3-G 追加一行与 R-F1 哈希不符。只用模拟副本，不得修改原件。
- 对同一候选保留编译命令、产物哈希、标记、运行进程与路由、RPC 输入及结果、前后事件和状态。测试旧合同精确重放及新合同的 CLI、MCP、split 既有绑定，仅使用隔离测试设施，不增加 MCP 写入口。未取得隔离条件则保留阻塞。
- Reviewer 的审查输入、Tester 的实测与终审均固定同一 code_revision。非同一 run_revision 必须有预先批准且可复核的目标零漂移依据。Tester 输出单独冻结，Reviewer 和裁决回执另存，不向已签收的 manifest 追加。每个 AC 有自己的判断和原始证据指针。执行目录位于工作树外，收口后由原主理人统一归档索引。

部署独立排期。两卡均关闭并串行集成后，在组合 SHA 上核验回滚二进制与新记录兼容、数据路由、旧库守卫实际模式、存量任务及活动租约。先验证支持 v5 的 daemon，再确认三个入口的默认切换和旧合同重放。演练失败保留现场，不回写旧库或撤销历史事件。
