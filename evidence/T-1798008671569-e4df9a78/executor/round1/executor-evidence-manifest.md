# Executor Evidence Manifest — REQ15-BLOBSTORE-RECHECK T-1798008671569-e4df9a78（round1）

- Role: executor（RuntimeRole: implementer，只读 audit，无任何代码改动）
- dispatch_id=DSP-REQ15BL-e4df9a78-20261223 | step_id=S-1798008722994-45203c60 | assignment_id=A-6642c2020aa095305b478e94
- 执行身份：agent_id=wb-exec-blobstore-e4df9a78-r1 / session_id=sess-wb-exec-blobstore-e4df9a78-r1 / model_id=sage-2.1-flash / role=executor
- Task Contract rev1 sha256:d66ef0aedf626a42202df3baa44d04254e33544037c7157db98b26f17f2d7ab7

## 候选与同版核验

- 候选树：`C:/Users/wanpi/.codex/worktrees/blobstore-concurrency-159889d8/callwarden`（分支 codex/blobstore-concurrency-159889d8）
- HEAD：`073f888f546c8b6ce83d6a1c266556de18839dea`（审计前后一致）
- 基线：`e0e3d9f834d773bec296520f28530a54acc4f642`；diff=单文件 159 insertions（blob_store.rs），0 deletions
- 受验文件 sha256：`532a06b48897de216270f01858157cbdd3e9b9f8556ccbc6a0830d4173bafb77`（rust_ext/src/daemon/graph_store/blob_store.rs）
- 基线导出 sha256：`026daf4f9cab45f0a98af1f89615148d512ce3e25f889e1599a271d850fb132c`（树外一次性副本用）
- git status --porcelain：审计全程为空（候选树干净，零改动、零提交）
- 工具链：rustc/cargo 1.96.0（rust-toolchain.toml channel="1.96.0"）

## 构建命令（全部在候选树内执行、输出重定向树外日志、独立临时 HOME/TEMP、空 CARGO_TARGET_DIR、CARGO_INCREMENTAL=0、--locked、CW_TEST_MODE/PYTEST_CURRENT_TEST 清除）

1. 测试构建：`cargo test --locked --manifest-path rust_ext/Cargo.toml --lib --no-run`（target_candidate，RC=0，candidate_test_build.log）
2. 普通构建：`cargo build --locked --manifest-path rust_ext/Cargo.toml --bin cw-daemon`（target_daemon 全新空目录，RC=0，B4_daemon_build.log）
3. 基线探针构建/运行：树外 `C:/Users/wanpi/.codex/blobstore_recheck_e4df9a78/baseline_probe`（target_baseline，与候选树隔离）

## 产物

| 产物 | 绝对路径 | SHA256 |
|---|---|---|
| 普通 cw-daemon（v0.3.23） | `C:/Users/wanpi/.codex/blobstore_recheck_e4df9a78/tmp/target_daemon/debug/cw-daemon.exe` | `7941e65237b04c35fc0ef451fd743596617ce3a08cc48b64767c605004d63933` |
| 测试构建（lib test） | `C:/Users/wanpi/.codex/blobstore_recheck_e4df9a78/tmp/target_candidate/debug/deps/callwarden_core-09cac94711ebeeb5.exe` | `1261de2a0e1ae21bc719ce1db7d47ab035c0e750a8be498ccd08b5f7a448f691` |

## cfg(test) 隔离对照

- 源码隔离点：blob_store.rs :292-294（wait 调用）、:608-650（mod conflict_readback_probe）、:656（mod tests），全部 `#[cfg(test)]`
- 机制对照：普通构建 `cargo build --bin`（无 cfg(test)）vs 测试构建 `cargo test --lib`（rustc --test 启用 cfg(test)）
- 产物检索：`conflict_readback_probe` 0（daemon）vs 2（testexe）；`ten_rounds` 0 vs 1 —— 多符号对照可辨识，不以单次搜不到符号作证明

## 探针正对照（B1）

- 树外基线副本（clone --shared + checkout e0e3d9f8 + cfg(test) 等价屏障/探针）：双连接、屏障会合（双方查空后同时放行）、`recv_timeout(15s)` 有界
- 结果：`unique constraint hit` 命中 → `loser about to readback (conn lock still held)` → 落败线程 15s `RecvTimeoutError::Timeout`（死锁），胜者有界返回 Parsed；构建已完成（1.98s Finished），排除构建慢假因
- 详见 B1.md、B1_baseline_probe_run.log

## 测试计数（B3）

- libtest --list：blob_store 14 名 = 冻结 13（diff exact）+ `concurrent_conflict_readback_ten_rounds`；graph_store 关联 132 名 = 冻结 131（diff exact）+ 新增 1；无重复/遗漏
- 全量：`cargo test --locked ... --lib -- daemon::graph_store --test-threads=1` → **132 passed; 0 failed; 0 ignored; 0 measured**，rc=0（269.15s）；JUnit 132 cases 全 passed（B3_graph_store_junit.xml）
- 新增独跑：`--exact --test-threads=1` → 1 passed，rc=0（21.02s，十轮独立受控竞争全过，每轮 recv_timeout(30s) 有界）

## B1-B4 结论

- B1 通过（根因成立：基线冲突回读持 conn 锁调 find_parse → std Mutex 同线程死锁，15s 有界超时实证）
- B2 通过（drop(tx)→drop(conn)→回读；Existing/Err 双语义保留；同一三元组恰一行、ID 一致、符号/调用无重复；语言/指纹隔离）
- B3 通过（14/132 逐名核验、132/132 全量 rc=0、十轮独跑 rc=0）
- B4 通过（daemon 0.3.23 构建在案、cfg 隔离可辨识、旧卡 T-1797982714322-159889d8 stale（closed/completed/COMPLETE）与到期租约 L-e6b2fbcc0f3c6fd0（reviewer，expired，fencing 4）仅登记披露）

## 文件 SHA256 清单（本目录，两处归档同字节）

```
4219fbee9e90468f98d479b498d99f9aebe216df29d3fe52b02c6687b2fd9004  B1.md
ffb8136f20ffba4b696e205fecec384f37b05d7bdc71e2127bb18eb1a22e3925  B2.md
24f939af02c97d3611c0b410bc8fddce071865a3fc14a8f9106c90d1e9d1a721  B3.md
58f9be30b1fe75829895c98b263c84acdb624e28b8b85b390c68237f820eecbb  B4.md
2d30e1a51ab92e818b695f7cb1f2a43fec0d0b2ae29565108ba35e47e58d1e54  B1_baseline_probe_run.log
11c55dd9d39e2ed921800ce5150db518683d15b65c491565c224f8126271476f  B3_full_regression.log
178c6ee6ed7e056e0337b5092e9bfe442ba5500a86f7c0e421362bc7af806007  B3_graph_store_junit.xml
5f9dc7bd4aab6481486fd6c86c6905df03e4af01a0a3a9dd0f44046577305d0c  B3_new_test_solo_10rounds.log
d0b1d048c3894d4f84c2e6eb616622e31e1a820d7de1ee84404b91f6de782114  B4_daemon_build.log
9ed887489285d72b38aead110ce9b6382843f79198e740222efe304372941698  candidate_test_build.log
d2dea410a85be13440fbb41af469ff63b48835732d2cd88e9c2f77390d0b1c20  list_graph_store.txt
0341549d0ce20e43c0e3f48607bc4b380159f2086ea45a9059b6b10c6121271c  graphstore132_actual.txt
91f22cf80a0e9fb4febffc3497f8681e9af6d86075893b48026b8f0079eb2cc6  graphstore131_from_actual.txt
91f22cf80a0e9fb4febffc3497f8681e9af6d86075893b48026b8f0079eb2cc6  graphstore131_sorted.txt
5c7a750a272266974d5edc3854000a9b1ea1066f67ba6e17f1c486393bbe9e5f  blob14_actual.txt
cc9fccac042835d828ce63c715cae96ca799420e8ef1506a622ccadac6d960ca  blob13_from_actual.txt
cc9fccac042835d828ce63c715cae96ca799420e8ef1506a622ccadac6d960ca  blob13_sorted.txt
```

## 审计结论

候选 073f888f546c8b6ce83d6a1c266556de18839dea 的 ensure_parsed 并发修复（冲突分支释放连接锁后回读）经 B1-B4 只读审计全部通过：基线根因实证、修复路径安全、冻结 13+131+新增回归全绿、普通构建与 cfg 隔离可辨识。正式交审 Reviewer（executor_ready_for_review）。
