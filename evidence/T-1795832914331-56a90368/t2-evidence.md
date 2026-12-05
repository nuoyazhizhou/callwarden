# T2 证据清单 — REQ-RG-01 启动接线（T-1795832914331-56a90368）

日期：2026-11-28
执行者：callwarden-alm-executor-zhengdx（sess-executor-zhengdx-t1-20261128）

## 交付提交链

| step | commit | 内容 |
|------|--------|------|
| #0 | f820a9e | resources.rs: WriteOutcome + write_resources_section_once + 7 单测（C1.5） |
| #1 | afdb38e | cw_daemon.rs:main 启动接线：ResourcesAssembly/assemble_resources_at 装配链（load→detect→apply_profile→write-once）+ unix/windows 双 serve 接线 + 启动日志（C6）+ snapshot_cache_capacity 取值改 ResourceConfig + handle_reload [resources] 变更 WARN（E8） |
| #2 | 0b7061b | cw_daemon.rs: 平台无关 mod resources_assembly_tests 4 测试（AC-RG-01-1/01-5/01-2 + E8） |

支撑性改动（随 #1 提交 afdb38e）：resources.rs `write_resources_section_at` 由私有改 pub
（bin 跨 crate 注入所需；diff 仅可见性 + doc 注释，无行为变化）。

## 测试结果（本机 Windows，CARGO_BUILD_JOBS=2）

| 命令 | 结果 |
|------|------|
| cargo check --bin cw-daemon | 零错误 |
| cargo test --bin cw-daemon | 11 passed / 0 failed（150.34s）：T6 startup_recover_tests 7（回归锁无损）+ T2 resources_assembly_tests 4 |
| cargo test --lib daemon::resources | 31 passed / 0 failed（0.06s）：T1 24 + T2 step#0 7 |

## AC 覆盖

- **AC-RG-01-1**：`ac_rg_01_1_assembly_writes_tier1_resources_to_daemon_toml`——16GB 档 mock
  HostProfile（total_ram=16GB/8 核/SSD）首次启动 → daemon.toml 出现 `[resources]`，
  cache_max_bytes=536870912、build_parse_threads=2，effective 与档位一致，file_config=默认。
- **AC-RG-01-5**：`ac_rg_01_5_second_start_skips_rewrite`——连续二次启动 → 第二次
  SkippedExisting，内容与 mtime 均不变（write-once：用户值神圣）。
- **AC-RG-01-2**（端到端）：`ac_rg_01_2_explicit_1g_preserved_and_effective`——显式预置
  cache_max_bytes="1G" → SkippedExisting、文件保持 1G 不被改写、生效值=1G（显式键神圣），
  非显式键仍被档位映射（covered_keys 非空）。
- **E8**（SIGHUP）：`resources_reload_diff_warns_only_on_change`——相等 → None；变更 →
  Some 含 `[WARN]` 与「需重启生效」。生产路径：handle_reload 重读 daemon.toml
  [resources] 与启动快照 file_config 对比（与 snapshot_cache_capacity 同口径）；
  「配置无变更」判定纳入 [resources] 相等。

## 设计契约对齐

- **C1.5**：写回失败（含 HOME 未设置、读错误、解析失败、IO 异常）全部降级 WARN 不阻断启动。
- **C6**：启动日志输出 RAM/核数/磁盘类型/映射后生效值/write 结果（unix/windows 双副本同源）。
- **A5**：接入点 = DaemonConfig 加载后、SnapshotCache 构造前；CLI --cache-capacity 显式覆盖优先。
- T6 startup_recover 行为与双副本同步性未改动（回归锁 7 测试全过）。

## 偏差登记

1. **handle_reload 4 个单测在 cfg(unix) mod 内**：Windows 本机不编译、不可执行；签名与
   4 处调用点已逐处目检一致（3 参数），且新增平台无关
   resources_reload_diff_warns_only_on_change 覆盖 E8 核心逻辑。
2. **check item「集成测试用临时 HOME 注入」**：实现为路径注入（assemble_resources_at
   接收临时路径），不依赖 HOME 环境变量——与 resources.rs step#0 测试同口径，避免并行
   测试环境变量竞态；断言目标（daemon.toml 出现 [resources] 且数值正确）不变。
3. **build worker 取值点在 fs_handlers（白名单外）**：本单只改 snapshot_cache_capacity，
   build_parse_threads 的消费侧接线 gap 登记待后续工单。
