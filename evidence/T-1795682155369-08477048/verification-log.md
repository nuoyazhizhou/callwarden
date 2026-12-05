# T-1795682155369-08477048 验证日志（executor: callwarden-alm-executor-bg2026）

任务：build_graph 两阶段 jsonl 流水线 REQ-01~06
仓库：c:/git_work/callwarden　Rust 包：callwarden-core

## 环境与门禁
- daemon health: ok, schema_version=61, endpoint=https://127.0.0.1:7473, pid=6520
- 三元绑定：workspace_binding_id=tb-T-1795682155369-08477048-4baea3ff12c2ea5c, workspace_id=1, registry_instance_id=4baea3ff12c2ea5c
- Role Prompt Bundle: decision=READY, action=CLAIM, step=#0, watermark=17973, valid_for_claim=false, mutation_recheck_required=true
- 身份：agent_id=callwarden-alm-executor-bg2026, agent_instance_id=inst-executor-buildgraph-bg2026x7k9, session_id=sess-executor-buildgraph-bg2026x7k9-phase2, model_id=tencent-hunyuan-hy, role=executor
- lease: L-44fdec622b84025a, fencing_counter=1, ttl=7200s

## REQ-01/02/03/04（既有代码，本轮复核）
`cargo test --lib build_journal -- --nocapture`
- 初始基线：5 passed; 0 failed（filename_parse_roundtrip / cleanup_removes_only_expired / roundtrip_events / truncated_tail_is_dropped / corrupted_middle_line_fails）

## REQ-05 配置面（本轮实现）
- build_journal.rs 新增 BuildPipelineConfig（默认 4/256/200/5000），load() 读 ~/.callwarden/daemon.toml（USERPROFILE/HOME），顶层键 + [build] 表两种写法，缺文件/损坏/非法值回退默认。
- fs_handlers.rs 删除四个 const（BUILD_CHANNEL_DEPTH 200 → 配置默认 256），run_build_graph 运行时加载 cfg 并替换三处使用点。
- 新增 4 个配置单测。
`cargo test --lib build_journal -- --nocapture`（改后）：
- 9 passed; 0 failed（原 5 + pipeline_config_defaults / from_toml / build_table_and_partial / invalid_falls_back）

## REQ-06 批导入测试（本轮实现）
`cargo test --lib test_commit_batch -- --nocapture`
- 2 passed; 0 failed（test_commit_batch_normal_multi_file / test_commit_batch_error_event_pending_and_err）
`cargo test --lib test_import_shards -- --nocapture`
- 3 passed; 0 failed（test_import_shards_normal_and_missing_shard / batch_boundary / truncated_tail_dropped）

## 功能等价对账（本轮实现）
- test_pipeline_equivalence_old_vs_new：同一组源文件分别走旧路径（parse_and_store_symbols 逐文件）与新路径（parse_file_to_events → commit_batch），对账 symbols 数 / calls 数（resolved callee_id>0 / raw callee_id=0）/ file_instances status 分布逐项一致。
- 实际 SQL 数据（`cargo test --lib test_pipeline_equivalence_old_vs_new -- --nocapture`）：
  - OLD = (symbols=4, calls=3, resolved=3, raw=0, status=[("parsed",3)])
  - NEW = (symbols=4, calls=3, resolved=3, raw=0, status=[("parsed",3)])
  - 结论：逐项一致，1 passed。测试内 `assert_eq!` 保证三路径对账相等 + sanity(符号>0、resolved>0)。

## 最小充分集回归（用户决策：不跑 2143 全量）
- `cargo check --lib`：通过（仅既有 184 warnings，非本次改动）
- `cargo test --lib build_journal`：9 passed（5 原测试 + 4 config 测试）
- `cargo test --lib test_commit_batch`：2 passed
- `cargo test --lib test_import_shards`：3 passed
- fs_handlers 关键既有测试：test_classify 1 / mtime 1 / upsert 1 / resolve_raw_calls 3 / refresh_file 1 / reparse 1 = 8 passed
- 合计本任务相关 22 个测试通过，0 failed。
- 说明：上一轮 `cargo test --lib` 全量（2143）因 daemon 重启中断；本轮按用户决策改跑最小充分集，未执行全量。

## Python 侧
- tests/ 下无 build_graph/refresh 集成测试（grep 命中 0 文件），无对应 pytest 可跑。
