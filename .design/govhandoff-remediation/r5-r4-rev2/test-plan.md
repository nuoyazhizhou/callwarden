# 同版验证与证据计划

R4 此轮只设计预期和测试矩阵，不跑测试、不生成验收结论。以下适用于各卡经放行后的实施。

1. 对照 AC、现有用例及实际影响范围冻结 required 清单和负例，明确每条 AC 的断言、证据原件与程序生成的逐例结果。独立 Tester 单独反查。使用真实的隔离数据根、端口和临时构建目录，不对共享 daemon 写入测试夹具。
2. 从候选根以独立 CARGO_TARGET_DIR 执行。下面的测试名占位必须替换为真实完整限定名；批量运行须逐项比对计划集合。

```powershell
tokenslim run cargo test --manifest-path rust_ext/Cargo.toml --locked --lib -- --list
tokenslim run cargo test --manifest-path rust_ext/Cargo.toml --locked --lib <完整测试名> -- --exact
tokenslim run cargo build --manifest-path rust_ext/Cargo.toml --locked --bin cw-daemon
tokenslim run git diff --check
```

3. R5 验证 verdict 提交断点、读写一致性、原有事件消费者和既有导出行为。R4 另含 assignment、handoff、lease、S6 和 R2/R5 回归。提供新旧版本同夹具真实 RPC 正负对照、事件前后数、原始输出、隔离进程与二进制路径、SHA256 及标记字符串。验证账本不可变和两表回滚使用隔离测试断言，不访问生产数据库。
4. required 实收集合和数量一致，逐例通过、失败及跳过为零。保留 Rust 原始日志与机器解析结果，涉及 pytest 时保留原始 JUnit 和 test-cw 六条件证据。空过滤结果与字符串命中不能代替行为验收。
5. 树外 evidence/<task_id>/<role>/<round>/<AC-id>/ 保留原件、复算、命令与脱敏清单，后续回执另存。正式三棒事件与 Tester 复验须全部核对。主理人按授权在收口时将可归档索引映射到本目录 evidence/，不修改早期清单或历史记录。
