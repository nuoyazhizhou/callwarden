# CG-D3-3 audit：停写拦截收口（守卫 + 事件计数）

- 任务：`T-1796781683310-d4aa2858`
- 步骤：`S-1796781683324-d582bda8`（audit，序号 5）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 结论：D1/D4/D5 在本卡闭合；D2/D3 的 snapshot_state 写收敛点由同批卡 `T-1796781745123-38fdf09c`（D3-3b）交付

## 1. 硬门禁

| 门禁 | 结论 | 证据 |
| --- | --- | --- |
| D1 三模式语义与计数 | PASS | `legacy_write_guard` 4 passed（off 零事件 / observe allow 计数 / enforce deny + 稳定错误码） |
| D2 拦截位置在打开连接之前 | PASS（fs 侧本卡；snapshot 侧 D3-3b） | `fs_handlers.rs` 守卫置于 `initialize_or_migrate` 与 `Connection::open` 之前 |
| D3 两个收敛点均接入 | PASS（跨卡） | fs 侧本卡；`snapshot.open_codegraph_db_write` 由 D3-3b 交付 |
| D4 abi 契约含 `legacy_write_blocked` | PASS | `abi-error-code-contract.md` §4.1.1 + 语义脚注 |
| D5 测试计数 | PASS | `legacy_write_guard` 4 passed；`snapshot_state` 71 passed |

## 2. 设计要点（供观察期使用）

- **缺省 observe**：不改变现有写行为，仅记录事件 → 观察期可直接取证「谁还在写旧库」；
- **enforce**：返回 `legacy_write_blocked`，且拦截点在 schema 初始化之前 → 不会因初始化创建/修改旧库；
- **op 归因**：`#[track_caller]` 记录 `caller=file:line`，无需改 21 个调用点签名即可区分具体写命令；
- **可观测**：`count_events()` 以 `entry|decision` 聚合；事件文件
  `<data_root>/telemetry/legacy_write_events.jsonl`；
- **无单点**：telemetry IO/序列化失败静默降级，绝不影响请求。

## 3. 运维切换

```powershell
# 观察期（默认，无需设置）
$env:CW_LEGACY_WRITE_GUARD = "observe"
# 真停写（需重启 daemon 使进程环境生效）
$env:CW_LEGACY_WRITE_GUARD = "enforce"
# 紧急回退
$env:CW_LEGACY_WRITE_GUARD = "off"
```

## 4. 相邻缺口（owner_route=planner）

| 编号 | 缺口 | 说明 |
| --- | --- | --- |
| G-D3-3-P | Python local 模式直连写路径未接入 | 仅 daemon 权威模式外命中；是否保留 local 写能力待决策 |
| G-D3-3-API | 无独立计数 RPC | 观察期看板需要时可加 `observability.*`；本卡用 JSONL + `count_events()` |

## 5. 红线核对

- 未写任何生产库数据面；未改 `daemon.json`；未启停 daemon；
- 未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1 其它卡；未吸收 3 个无关 untracked；
- 未执行 `cw refresh --all`（会写 legacy 库，与本批红线冲突）。
