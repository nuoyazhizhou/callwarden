# M2-API 部署：新 exe 构建 + runtime 切换 + daemon 重启（CG-D3 前置缺口）

- 卡：`T-1796787491999-45783a50`
- 步骤：step 3 `S-1796787492018-4699ac7f`
- 执行时间：2026-12-09 12:05–12:23（Asia/Shanghai）
- 部署方式：`scripts/refresh_shared_runtime.ps1`（规则 43 权威部署路径）
- refresh ID：`20261209-120550-c11c3778a931-57241dd2`

## 执行摘要

| 项目 | 值 |
| --- | --- |
| 构建产物 | `rust_ext/target/stage-refresh/release/cw-daemon.exe`（56,171,008 bytes，12:22:15） |
| 部署 exe | `~/.callwarden/runtime/current/cw-daemon.exe`，sha256 `499bfc047d9ba1c686f9ba14bba90a235c6f5f23c997307590cf5e4ca79a8447` |
| 旧 exe 备份 | `~/.callwarden/runtime/previous-20261209-122219/`（整体目录备份） |
| daemon PID | before 9192（M2-TC 后）→ after 25868（WMI 直接派生，无 shell 包装） |
| 关闭方式 | `daemon.shutdown` 受理 + drain 等待（E2：RPC 不可达 ≠ 进程退出） |
| MCP | 停止 3 个旧实例（PID 23032/32848/34896），由 IDE supervisor 重连 |
| 维护窗口 | 已授权 + 通告写入/删除留痕（maintenance.json） |
| 脏工作树豁免 | reason 登记本卡 step 3；1 项（metrics_handlers.rs）进入构建输入 |
| 脚本证据 | `~/.callwarden/runtime/evidence/20261209-120550-c11c3778a931-57241dd2.json` |

## 构建输入核验

- 构建时 git head：`c11c377`（G-D1P-GOV-1-M2 台账提交，refresh ID 内嵌）。
- 祖先核验（merge-base --is-ancestor，exit 0 = 是祖先）：
  - G-D3-3 停写守卫 `47653fd` ✅
  - G-D3-3b 停写守卫注册 + snapshot 写收敛点接入 `caa7a77` ✅
  - G-D3-4 回退事件埋点与日聚合 `fd39f3b` ✅
- 结论：**新 exe 同时包含 G-D3-3/3b/4 停写拦截与回退埋点 + 本卡 M2-API 观测字段**，
  满足 M3 观察期起算前置条件（见 `cgd3gap-precheck.md` §2.3）。

## 部署后验证（query.status RPC 实测）

```
declared_task_db_path        = C:\Users\wanpi\.callwarden\governance.db
declared_toolchain_db_path   = C:\Users\wanpi\.callwarden\toolchain.db
status_task_db_path          = C:\Users\wanpi\.callwarden\governance.db   ✅ 一致
status_toolchain_db_path     = C:\Users\wanpi\.callwarden\toolchain.db    ✅ 一致
legacy_fields_intact         = true（workspace_instance_id/status/schema_version/
                               symbol_count/call_count/file_count/codegraph_source）
all_passed                   = true
```

新字段 `task_db_path` / `toolchain_db_path` 与 daemon.json 声明完全一致，
向后兼容（既有 7 字段 + codegraph_source 无变化）。

## 验收核对（check items）

1. ✅ `cargo test --lib metrics_handlers` 17 passed 0 failed（step 2 已验，
   构建前门禁）。
2. ✅ 旧 exe 备份至 `previous-20261209-122219/`，失败可回滚（恢复目录 +
   重启即可）。
3. ✅ daemon 就绪（新 PID 25868），runtime 切换 hash 校验通过。
4. ✅ 新字段与 daemon.json 一致（实测 RPC）。
5. ✅ exe sha256/PID/refresh ID 全部留痕。

## 红线核对

- 未删除任何库/数据行；未改任何配置路径字段（daemon.json 零改动，
  task_db_path 仍为 governance.db、toolchain_db_path 为 M2-TC 已切的
  toolchain.db）；未执行 `cw refresh --all`；未触碰 EPIC 与 CG-D1/D2 卡；
  3 个无关 untracked deliverables/*.md 未吸收（脚本仅告警不阻断）。

## 回滚路径

若新 exe 异常：停 daemon → 将 `previous-20261209-122219/` 内容恢复到
`current/` → 重启 daemon（旧 exe sha256 `89cc0d8b…`，G-D3-3/3b/4 与
M2-API 均不在其中，属回退语义）。
