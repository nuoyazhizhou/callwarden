执行者与 Tester 各自在独立临时 HOME/TEMP 和空 CARGO_TARGET_DIR 内验证候选，Rust 1.96.0，关闭增量、清除 CW_TEST_MODE/PYTEST_CURRENT_TEST。按仓规包装 cargo build --locked --manifest-path rust_ext/Cargo.toml --bin cw-daemon 及 cargo test --locked --manifest-path rust_ext/Cargo.toml --lib --no-run。记录候选、构建命令、rustc cfg 对照、源码隔离点、测试及普通产物哈希和探针正对照。
使用 libtest --list 和 --exact --test-threads=1。冻结源卡 blob13.txt 和 graph-store.txt，分别加 concurrent_conflict_readback_ten_rounds，逐名验证 14、132，新增一项独跑，保留十轮证明。静态屏障仅限测试，外部看门狗有界，单独进程，禁止误伤并行会话。基线 e0e3d9f8 仅在临时导出副本加等价观测，确认命中冲突并超时，排除构建慢等假因。若发现全局屏障串扰，保留反例交回，不扩改代码。

每棒显式工作目录。按 AC 与实际列举、依赖、源卡清单三源反查。逐名逐数核 required=collected=passed、rc=0、无重复、遗漏或跳过。负例核命中原因。JUnit、原始命令和 SHA256 必须可复核。首败保留，缺证不通行。
