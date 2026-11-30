# Round-trip Audit Evidence: T-1795584884984-81944550 / S-1795584885021-83c02b78

部署新二进制后补验构建回执 daemon round-trip 三点（step#1 audit）。
- Role: executor / RuntimeRole: evidence / Skill: none
- workspace_instance_id: 4baea3ff12c2ea5c（workspace_id=1，root=//?/C:/git_work/callwarden）
- 父任务: T-1795466935294-3433ca6c
- 前置：step#0 部署完成（exe sha256=80b628906e84329237c0cb3f108bcb0c0ff2327a93fd4ecef1cbd5c021deb897，
  daemon PID 12204 运行中）；本轮全程该 exe 未漂移（audit 时复核前 16 位一致）。
- 已知治理缺口（延续记录）：`cw task prompt` 返回 E_TASK_PROMPT_TEMPLATE_ID_REQUIRED
  （current Role Contract has no prompt_template_id）。权威依据=daemon `task next-action --json`
  投影（READY/CLAIM、step_id=S-1795584885021-83c02b78、blocking_reasons=[]）+ 任务卡原文。
- 数据事实澄清：`remote_write_events` 非独立表，为 `audit_chain` 表中
  `table_name='remote_write_events'` 的链记录；回执本体在 `write_audit_events`（detail_json），
  经 `audit_record_id` 与 audit_chain.id 关联（fs_handlers.rs:3576/3709）。
- 只读查询声明：本轮对 `C:\Users\wanpi\.callwarden\callwarden.db` 仅以 `?mode=ro` URI
  只读连接取证，无任何写操作（Forbidden 为"直连 SQLite 改治理状态"，只读取证不属之）。

## 基线（触发前）
- write_audit_events: 10 条（max event_id=10，kind=build_receipt，build_seq=1，recorded_at=1796031209）
- audit_chain(table_name=remote_write_events): 10 条（max record_id=10）
- event 1-10 全部产生于部署前旧 daemon（时间 13:31~17:33 分布）；event 6-10 为旧进程构建。

## 补验点 1：build_graph 真实触发 → 回执落库 12 字段完整 ✅

触发方式迭代（如实记录）：
1. `cw.py refresh AGENTS.md`（单文件）→ `Refreshed: AGENTS.md` RC=0，**回执 +0**
   （单文件刷新不走 run_build_graph，无回执，符合源码路径）。
2. `cw.py refresh --all`（增量，全 unchanged）→ RC=0，**回执 +0**（同上，无构建发生）。
3. `cw.py refresh --all --force`（强制全量重建）→ **回执 +2**（见下）。

命令原文与输出：
```
C:\Python314\python.exe cw.py refresh --all --force
  → Building code graph (force rebuild)...
    [Auto Sync] AGENTS.md synced, 3 rules applied (actor: mcp_server_startup)
  RC=0
```

新落回执（部署后新 daemon PID 12204 产生，detail_json 实测展开）：

| 字段 | event 11 | event 12 |
|---|---|---|
| kind | build_receipt | build_receipt |
| build_seq | 1 | 2 |
| root | //?/C:/git_work/callwarden | //?/C:/git_work/callwarden |
| scanned | 1276 | 1276 |
| inserted | 17 | 0 |
| unchanged | 1259 | 1276 |
| deleted | 0 | 0 |
| elapsed_ms | 25187 | 464 |
| ok | True | True |
| error | None | None |
| message | None | None |
| completed_at | 1796043486 | 1796043496 |

**12 字段完整（field_count=12，无缺失项）**；字段清单与任务卡列举一致
（kind/build_seq/root/scanned/inserted/unchanged/deleted/耗时 elapsed_ms/ok/error，
另有 message/completed_at，与 fs_handlers.rs:3841 注释吻合）。
关联完整性：event 11→audit_chain.id=42633（record_id=11）、event 12→42634（record_id=12），
record_id 与 event_id 一一对应。

注：一次 `--force` 产生两条回执（25.2s 全量 + 10s 后 0.46s 增量复扫），
属 Auto Sync 触发的第二次增量构建，两条均正常落库。

## 补验点 2：audit_verify_chain(table_name=remote_write_events) broken_count=0 ✅

```
C:\Python314\python.exe cw.py audit verify --table remote_write_events
  === Audit Chain Verification ===
    Scope: remote_write_events
    Max records to verify: 1000
    Security level: hmac
    Total: 13, Verified: 13, Broken: 0
  ✓ Audit chain integrity verified
  RC=0
```
Total=13 覆盖含新增 11/12/13 的全链；**broken_count=0**。

## 补验点 3：build_seq 单调递增 + accepted 响应与落库回执对账一致 ✅

触发方式：经 daemon HTTP RPC 直调（CLI 输出不含 seq）：
```
client.call("workspace.build_graph", {"workspace_instance_id": "4baea3ff12c2ea5c"})
```
方法名考证：MCP 工具 `build_graph` → route_matrix.rs:307 `rpc_method="workspace.build_graph"`
（直接调 "build_graph" 得 E_PRINCIPAL_WORKSPACE_REQUIRED / method_not_found，
为定位过程如实记录）。

accepted 响应原文（超时转后台单飞分支，fs_handlers.rs:2984-2999）：
```json
{"accepted": true, "workspace_instance_id": "4baea3ff12c2ea5c", "estimatedFiles": 1276,
 "build_seq": 3, "inProgress": true,
 "note": "构建已转后台单飞执行；用 dry_run=true 轮询进度与结果"}
```

落库回执（后台完成）：
```
event=13 seq=3 ok=True kind=build_receipt scanned=1276 inserted=0 unchanged=1276
elapsed_ms=557 field_count=12（关联 audit_chain id=42635, record_id=13）
```

对账结论：**accepted_resp_seq=3 == receipt_seq=3，MATCH=True**；
seq 单调：event 11(seq=1) → event 12(seq=2) → event 13(seq=3)。

### build_seq 语义澄清（重要，非缺陷）
全部 12+1 条回执的 seq 时间线显示 build_seq 为 **per-daemon-process 单调计数器**：
daemon 每次重启后从 1 重置（历史：event 1-4 seq=3..6；event 5/6/9/10 各自进程 seq=1 起），
进程内单调递增。源码注释（build_flight.rs:79/104）明确其用途为"供轮询方与 accepted
响应对账"（同 daemon 会话内），非跨进程全局单调。部署后新 daemon 进程 seq 从 1 起
属预期行为。

## 混合状态（新 exe + 旧 pyd）影响实证 ✅ 无影响
step#0 遗留的混合状态（daemon exe=16f93eb6 构建 / callwarden_core.pyd=回滚旧版 095964e2）
下：build_graph 真实触发成功、回执 12 字段完整落库、审计链 broken_count=0、
accepted↔落库 seq 对账一致——**回执链路端到端正常，混合状态对本卡三点验证无影响**。

## 二进制验证（Check item 4，引用 step#0 数据 + 本轮复核）
- 本轮 audit 全程 current/cw-daemon.exe sha256 前缀复核一致（80b628906e843292…）。
- 字符串字节计数（Python 读字节，step#0 实测）：`kind=build_receipt` 等号形态 0 次
  （serde JSON 序列化下 kind 与值为独立常量，二进制无等号拼接字面量）；
  裸词 build_receipt 2 次、build_receipt_ok 1 次、remote_write_events 1 次、build_seq 1 次。
- 运行时判据（本轮）：detail_json.kind == "build_receipt" 实际落库可展开，不受二进制
  字符串形态影响——以落库 JSON 为准（任务卡同款判据）。

## 结论
三点补验全部通过：① 回执 12 字段完整落库（3 条新增，kind=build_receipt）；
② audit_verify_chain(remote_write_events) Total=13 / Broken=0；③ build_seq 同进程单调
（1→2→3）且 accepted 响应 seq=3 与落库回执 seq=3 对账一致。
混合状态无影响。可交 reviewer 独立复核。

## 遗留登记（不修，交 reviewer/planner）
1. 部署脚本陪跑验证 fail-closed 误报（step#0 gap，未在本轮范围）。
2. 单文件 refresh 与增量 refresh（全 unchanged）不落 build_receipt 回执——符合源码
   路径设计（仅 run_build_graph 落回执），如需覆盖需明确验收语义，属任务卡判据细化。
3. `cw task prompt` E_TASK_PROMPT_TEMPLATE_ID_REQUIRED 缺口（旧卡 Role Contract
   无 prompt_template_id）待补登记。
