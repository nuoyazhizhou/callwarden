# M3：CG-D3 停写观察期起算复核与起算记录

- 卡：`T-1796787491999-45783a50`
- 步骤：step 4 `S-1796787492018-469b34f0`
- 起算时刻：2026-12-09 12:27:02（Asia/Shanghai，epoch 1796790422.7）
- 预计满期：**2026-12-16 12:27:02**（≥7 天）
- 决策依据：`cgd1p-gov1-decision.md` 方案 B P6 + `cgd3gap-precheck.md` §2.3

## 1. 起算条件复核（4 项全部满足）

| # | 条件 | 证据 | 结论 |
| --- | --- | --- | --- |
| 1 | 任务库已切离 callwarden.db | M2 卡 `T-1796784656200-02ad6114` closed；daemon.json `task_db_path=governance.db`；query.status 实测一致 | ✅ |
| 2 | toolchain 数据已迁出 callwarden.db | M2-TC（本卡 step 1）：`toolchain_db_path=toolchain.db`，daemon 重启后 `cw toolchain list` 读新库；callwarden.db 的 4 张 toolchain 表不再被任何运行进程打开 | ✅ |
| 3 | 停写拦截 + 守卫 + 回退埋点已部署到运行进程 | 新 exe sha256 `499bfc04…`（构建 head c11c377），G-D3-3 `47653fd` / G-D3-3b `caa7a77` / G-D3-4 `fd39f3b` 经 merge-base 核验均为祖先；运行 daemon PID 25868 即该 exe | ✅ |
| 4 | 运行中进程对 callwarden.db 零写入 | 部署（12:22-12:23）与部署后（12:27:02）两次基线采集 sha256/mtime 完全一致（见 §2）；G-D3-3 守卫在 snapshot 写收敛点拦截 legacy codegraph 写入 | ✅ |

## 2. callwarden.db 起算基线（留痕）

| 字段 | 值 |
| --- | --- |
| 路径 | `C:\Users\wanpi\.callwarden\callwarden.db` |
| sha256 | `a03ba6c99b5cd5b606ae51f8c239f75953f26842a77a829d3e60d541821a9e56` |
| size | 1,712,381,952 bytes |
| mtime | 2026-12-09 11:46:58（M2-TC 迁移时刻，此后零变化） |
| 采集时刻 | 12:10:04（部署前）与 12:27:02（部署后）两次，结果一致 |
| 库内 toolchain 4 表 | toolchains=1（旧数据保留，只增不删红线），其余 3 表=0 |
| 旁证 | toolchain.db `toolchains=1`（新库已接管）；governance.db tasks=2032（任务库正常） |

## 3. 观察期定义

- **起算日**：2026-12-09（本卡 M3 步骤完成日，新 exe 部署后）
- **满期日**：2026-12-16（≥7 天）
- **零写入判据**（不执行真实写探针，避免污染生产库）：
  - callwarden.db 的 sha256 与 §2 基线一致（mtime 不变 = 零写入的充分信号）；
  - G-D3-4 回退埋点无 callwarden.db 写入事件（含日聚合）。
- **复核方式**：观察期内每日取 sha256/mtime 与基线比对；任何漂移按 G-D3-4
  埋点定位写入来源并触发回退评估（不静默接受）。
- **满期后的 D3 移库前置**：观察期零回退 + 回滚演练 + D1 全绿 + D2 放量
  每级 ≥3 天（详见 `cgd3-precheck.md` D3 验收 8 条）。

## 4. 观察期内预期行为

- `cw status` / `query.status` 的 `task_db_path` = governance.db、
  `toolchain_db_path` = toolchain.db（M2-API 观测面持续可见）。
- callwarden.db 仅作为历史归档保留（toolchains 表 1 行旧数据只读留存），
  任何进程（daemon/CLI/MCP）都不再打开它做写操作。
- 期间不允许的例外（需显式审批并记录）：全量刷新 `cw refresh --all`、
  任何直连 callwarden.db 的写操作。

## 5. 红线核对

- 未删除任何库/数据行；未改任何配置路径字段；未执行 `cw refresh --all`；
  未执行真实写探针；未触碰 EPIC 与 CG-D1/D2 卡。
