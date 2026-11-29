# T8-R-01 step#2 定位结论——workspace 模块并行测试 hang 病灶

## 表征复现数据

| 指标 | 模块级（step#0） | 全量（step#1） |
|---|---|---|
| 命令 | `cargo test --lib daemon::workspace -- --test-threads=16` | `cargo test --lib`（默认并行） |
| 结果 | 185 passed / 0 failed | 2252 passed / 0 failed / 1 ignored |
| 耗时 | **3117.12s（52 分钟）** | **2690.79s（44.8 分钟）** |
| 慢测试 | 94/185 曾 ≥60s（88 个 `workspace::tests` + 6 个 `migrate_handler_tests`） | 同类分布（workspace 模块为主） |
| 崩溃 | 无 | 无（0 failed，无 panic/abort） |

对照卡片记载：T8 全量回归两次复现「停于输出 1968/1846 行」（hang 后崩溃/中止）。本次全量 2252 测试**零失败零崩溃**——**崩溃已不复现**。

## 定位结论

1. **崩溃成分已闭合（大概率被并行线顺带修复）**：master @ `82935bf` 相对 T8 复现时（272d37c 时代）新增 REQ-RG 资源治理线 9 提交（`c33be11`/`10aa74d`/`0cd5812`/`4b9a9f8`/`e6a5f5f`/`17e8fb3`/`3766ca7`/`eecb31a`/`26da8eb`：MemoryGovernor 迟滞状态机、Pressure 路径、build 内存门禁、线程优先级注入）与 T10-01 修复（`a592e29`）。本次全量峰值内存仅 **552.2MB**、测试执行期稳态 **63MB**——历史崩溃的内存压力条件已不存在。
2. **hang 成分仍在（未根治）**：全量 44.8 分钟远超正常（同规模套件正常分钟级）；平均每测试占用 ~19 线程秒，而测试本身为毫秒级 CPU——**主体时间是锁/同步等待，非 CPU、非内存**。
3. **内存压力型假设排除**：测试执行期 63MB 稳态（编译期 592MB 与测试期分离）。
4. **竞争点候选（修复单范围）**：workspace.rs 以 `std::sync::Mutex` 保护 rusqlite 连接（`conn`/`read_conn`，:585/:595），`busy_timeout=5000`（:678）；候选 = 测试间共享 conn mutex 排队 / 临时 DB 的 Windows 文件锁与 Defender 实时扫描 IO / 测试 fixture 全局串行点。三者需代码级插桩区分，修复单另立。

## 修复建议（单独立卡）

- 对 workspace 测试加锁等待插桩（`wait_time` 统计）区分 mutex 排队 vs IO 等待；
- 若为 Defender 扫描：测试临时目录加排除项或改用内存 DB（`file::memory:?cache=shared` 需谨慎）；
- 若为 conn mutex：拆分测试 fixture 为每测试独立 store（已部分如此）或缩小临界区。

## 证据清单

- `t8r01-step0-parallel-repro-run1.log`（1587 行，模块级）
- `t8r01-step0-parallel-repro-summary.md`（模块级分析）
- `t8r01-step1-full-parallel-run1.log`（3706 行，全量）
- `t8r01-step1-memsample-run1.jsonl`（242 个采样，10s 粒度）
- `t8r01-step1-crash-scene-run1.json`（exit 0，无崩溃现场）
